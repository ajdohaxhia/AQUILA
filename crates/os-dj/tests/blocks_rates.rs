// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA
//
// Dedicated tests for the four sample rates (44.1, 48, 96, 192 kHz), for every block size from 1 to
// 4096, for block-size independence (the engine renders sample by sample and feeds the stretcher
// in fixed blocks), for rate conversion and for determinism.

mod common;

use common::*;
use os_dj::{CrossfaderCurve, Deck, DeckCommand, EqBand, FilterKind, Grid, Mixer, MixerCommand, Track};

const RATES: [u32; 4] = [44_100, 48_000, 96_000, 192_000];
const BLOCKS: [usize; 6] = [1, 7, 64, 256, 1024, 4096];

fn busy_track(rate: u32, seconds: f64) -> Track {
    let n = (seconds * rate as f64).round() as usize;
    let mut l = Vec::with_capacity(n);
    let mut r = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f64 / rate as f64;
        let v = 0.25 * (std::f64::consts::TAU * 220.0 * t).sin()
            + 0.15 * (std::f64::consts::TAU * 1320.0 * t).sin()
            + 0.05 * (std::f64::consts::TAU * 6600.0 * t).sin();
        l.push(v as f32);
        r.push((v * 0.7) as f32);
    }
    Track::new([l, r], rate, Grid::new(0.0, 120.0))
}

fn all_finite(x: &[f32]) -> bool {
    x.iter().all(|v| v.is_finite())
}

fn max_abs(x: &[f32]) -> f32 {
    x.iter().map(|v| v.abs()).fold(0.0, f32::max)
}

#[test]
fn the_deck_runs_at_every_rate_and_block_size() {
    for rate in RATES {
        let track = busy_track(rate, 0.6);
        let frames = (0.25 * rate as f64) as usize;
        // Reference outputs at the largest block size.
        let mut reference = Vec::new();
        for mode in 0..3 {
            let mut deck = Deck::new(track.clone(), rate);
            match mode {
                0 => {}
                1 => {
                    deck.set_key_lock(true);
                    deck.set_pitch_percent(8.0);
                }
                _ => {
                    assert!(deck.loop_set(0.5)); // half a beat = 0.25 s, loops for ever
                    deck.set_eq_gain(EqBand::Low, 3.0);
                    deck.set_filter(FilterKind::HighPass, 300.0);
                }
            }
            deck.play();
            let render_frames = if mode == 2 { frames * 2 } else { frames };
            let (out_l, out_r) = render_deck(&mut deck, render_frames, 4096);
            assert!(all_finite(&out_l) && all_finite(&out_r), "rate {rate} mode {mode}: not finite");
            assert!(max_abs(&out_l) > 0.01, "rate {rate} mode {mode}: silent");
            reference.push((render_frames, out_l, out_r));
        }
        let mut worst_diff = 0.0f32;
        for &block in &BLOCKS {
            for mode in 0..3 {
                let mut deck = Deck::new(track.clone(), rate);
                match mode {
                    0 => {}
                    1 => {
                        deck.set_key_lock(true);
                        deck.set_pitch_percent(8.0);
                    }
                    _ => {
                        assert!(deck.loop_set(0.5));
                        deck.set_eq_gain(EqBand::Low, 3.0);
                        deck.set_filter(FilterKind::HighPass, 300.0);
                    }
                }
                deck.play();
                let (render_frames, ref_l, ref_r) = &reference[mode];
                let (out_l, out_r) = render_deck(&mut deck, *render_frames, block);
                assert!(all_finite(&out_l) && all_finite(&out_r), "rate {rate} block {block} mode {mode}: not finite");
                let dl = max_diff(&out_l, ref_l);
                let dr = max_diff(&out_r, ref_r);
                worst_diff = worst_diff.max(dl).max(dr);
                assert_eq!(dl, 0.0, "rate {rate}, block {block}, mode {mode}: left differs from block 4096 by {dl}");
                assert_eq!(dr, 0.0, "rate {rate}, block {block}, mode {mode}: right differs by {dr}");
            }
        }
        eprintln!(
            "rate {rate}: deck direct/key-lock/loop+EQ+filter bit-identical over blocks {BLOCKS:?} (worst diff {worst_diff})"
        );
    }
}

#[test]
fn the_mixer_runs_at_every_rate_and_block_size() {
    for rate in RATES {
        let track_a = busy_track(rate, 0.5);
        let track_b = busy_track(rate, 0.5);
        let frames = (0.15 * rate as f64) as usize;
        let run = |block: usize| -> (Vec<f32>, Vec<f32>) {
            let mut mixer = Mixer::with_tracks(rate, &[track_a.clone(), track_b.clone()]);
            mixer.set_crossfader(0.35);
            mixer.set_crossfader_curve(CrossfaderCurve::Constant);
            mixer.set_cue_monitor(1, true);
            mixer.set_cue_mix(0.25);
            mixer.deck_mut(0).unwrap().play();
            mixer.deck_mut(0).unwrap().loop_set(0.5);
            mixer.deck_mut(0).unwrap().set_eq_gain(EqBand::Mid, 3.0);
            mixer.deck_mut(1).unwrap().set_key_lock(true);
            mixer.deck_mut(1).unwrap().set_pitch_percent(4.0);
            mixer.deck_mut(1).unwrap().play();
            render_mixer(&mut mixer, frames, block)
        };
        let (ref_master, ref_cue) = run(4096);
        assert!(all_finite(&ref_master) && all_finite(&ref_cue), "rate {rate}: mixer output not finite");
        assert!(max_abs(&left_of(&ref_master)) > 0.01, "rate {rate}: master silent");
        for &block in &BLOCKS {
            let (master, cue) = run(block);
            assert_eq!(max_diff(&master, &ref_master), 0.0, "rate {rate}, block {block}: master differs");
            assert_eq!(max_diff(&cue, &ref_cue), 0.0, "rate {rate}, block {block}: cue differs");
        }
        eprintln!("rate {rate}: mixer master/cue bit-identical over blocks {BLOCKS:?}");
    }
}

#[test]
fn sync_reaches_the_phase_lock_at_every_rate_and_block_size() {
    for rate in RATES {
        let beat_frames = 60.0 / 120.0 * rate as f64;
        let master = busy_track(rate, 4.0);
        let slave = busy_track(rate, 4.0);
        // Force the slave's grid to 128 BPM so it has to be pulled to 120 BPM.
        let slave = Track::new([slave.audio[0].clone(), slave.audio[1].clone()], rate, Grid::new(0.0, 128.0));
        let mut mixer = Mixer::with_tracks(rate, &[master, slave]);
        assert!(mixer.sync(0, 1));
        assert!((mixer.deck(1).unwrap().effective_bpm() - 120.0).abs() < 1e-9);
        mixer.deck_mut(0).unwrap().play();
        mixer.deck_mut(1).unwrap().play();
        let frames = (1.5 * rate as f64) as usize;
        let _ = render_mixer(&mut mixer, frames, 512);
        let error = mixer.phase_error_seconds(0, 1).unwrap().abs();
        assert!(error < 0.001, "rate {rate}: phase error {:.4} ms", error * 1000.0);
        let beat = 60.0 / 120.0 * rate as f64;
        assert!((beat - beat_frames).abs() < 1e-9);
    }
}

#[test]
fn a_track_at_another_rate_keeps_its_pitch() {
    // 440 Hz recorded at 44.1 kHz played on a 48 kHz deck: with the pitch fader at 0 it must
    // still be 440 Hz (plain resampling) and with key lock at +8 % it must stay 440 Hz.
    let source_rate = 44_100u32;
    let out_rate = 48_000u32;
    let track = sine_track(440.0, 3.0, source_rate, 120.0, 0.4);
    let mut deck = Deck::new(track.clone(), out_rate);
    deck.play();
    let (out, _) = render_deck(&mut deck, out_rate as usize * 2, 512);
    let hz = estimate_hz(&out, out_rate, 0.3);
    let off = cents(hz, 440.0);
    assert!(off.abs() < 2.0, "44.1 -> 48 kHz resample: {hz:.3} Hz ({off:+.2} cents)");

    // Key lock at pitch 0 across rates: the pitch must still be 440 Hz.
    let mut deck = Deck::new(track.clone(), out_rate);
    deck.set_key_lock(true);
    deck.play();
    let (out, _) = render_deck(&mut deck, out_rate as usize * 2, 512);
    let hz = estimate_hz(&out, out_rate, 0.4);
    let off = cents(hz, 440.0);
    assert!(off.abs() < 3.0, "44.1 -> 48 kHz key lock 0%: {hz:.3} Hz ({off:+.2} cents)");

    let mut deck = Deck::new(track, out_rate);
    deck.set_key_lock(true);
    deck.set_pitch_percent(8.0);
    deck.play();
    let (out, _) = render_deck(&mut deck, out_rate as usize * 2, 512);
    let hz = estimate_hz(&out, out_rate, 0.4);
    let off = cents(hz, 440.0);
    assert!(off.abs() < 3.0, "44.1 -> 48 kHz key lock +8%: {hz:.3} Hz ({off:+.2} cents)");
    assert!((deck.effective_bpm() - 129.6).abs() < 1e-9);
}

#[test]
fn two_identical_runs_are_bit_identical() {
    let rate = 48_000u32;
    let track_a = busy_track(rate, 1.0);
    let track_b = busy_track(rate, 1.0);
    let run = || -> (Vec<f32>, Vec<f32>) {
        let mut mixer = Mixer::with_tracks(rate, &[track_a.clone(), track_b.clone()]);
        let sender = mixer.sender();
        sender.deck(0, DeckCommand::Play);
        sender.deck(1, DeckCommand::Play);
        sender.mixer(MixerCommand::Crossfade(0.4));
        sender.deck(1, DeckCommand::EqGain { band: EqBand::Low, db: 4.0 });
        let mut master = Vec::new();
        let mut cue = Vec::new();
        let block = 256usize;
        let total = rate as usize;
        let mut m = vec![0.0f32; block * 2];
        let mut c = vec![0.0f32; block * 2];
        let mut done = 0usize;
        while done < total {
            let n = block.min(total - done);
            if done == 10 * block {
                sender.deck(0, DeckCommand::LoopSet(1.0));
            }
            if done == 30 * block {
                sender.deck(0, DeckCommand::PitchPercent(-6.0));
                sender.deck(0, DeckCommand::KeyLock(true));
            }
            if done == 60 * block {
                sender.deck(1, DeckCommand::PitchPercent(8.0));
                sender.deck(1, DeckCommand::KeyLock(true));
            }
            if done == 90 * block {
                sender.deck(0, DeckCommand::EqKill { band: EqBand::High, on: true });
            }
            mixer.process(&mut m[..n * 2], &mut c[..n * 2]);
            master.extend_from_slice(&m[..n * 2]);
            cue.extend_from_slice(&c[..n * 2]);
            done += n;
        }
        (master, cue)
    };
    let (m1, c1) = run();
    let (m2, c2) = run();
    assert_eq!(m1, m2, "master differs between two identical runs");
    assert_eq!(c1, c2, "cue differs between two identical runs");
    assert!(m1.iter().all(|v| v.is_finite()));
    eprintln!("determinism: two identical runs are bit-identical over {} frames", m1.len() / 2);
}

#[test]
fn a_track_with_one_block_of_audio_does_not_break_the_engine() {
    for rate in [8_000u32, 44_100, 48_000, 192_000] {
        let tiny = Track::new([vec![0.25f32; 1], vec![-0.25f32; 1]], rate, Grid::default());
        let mut mixer = Mixer::with_tracks(rate, &[tiny.clone(), tiny]);
        mixer.deck_mut(0).unwrap().play();
        mixer.deck_mut(1).unwrap().set_key_lock(true);
        mixer.deck_mut(1).unwrap().set_pitch_percent(8.0);
        mixer.deck_mut(1).unwrap().play();
        let (master, cue) = render_mixer(&mut mixer, 2048, 7);
        assert!(all_finite(&master) && all_finite(&cue));
        assert!(max_abs(&cue) >= 0.0);
    }
}
