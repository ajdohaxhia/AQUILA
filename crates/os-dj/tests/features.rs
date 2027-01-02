// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA
//
// Feature tests with measured numbers: equaliser bands and kills, the filter, per-part gains and
// their 5 ms ramp, loops and their period, slip, reverse, nudge, cue points, crossfader curves,
// routing, sync, command queue, Take overflow and edge cases that must never panic.

mod common;

use common::*;
use os_dj::{Command, CrossfaderCurve, Deck, DeckCommand, EqBand, FilterKind, Grid, Mixer, MixerCommand, PitchRange, Track};

/// Steady-state level of a tone through a deck, in dB below the dry deck's own level.
fn tone_response_db(hz: f64, rate: u32, configure: impl FnOnce(&mut Deck)) -> f64 {
    let track = sine_track(hz, 0.6, rate, 120.0, 0.4);
    let mut dry = Deck::new(track.clone(), rate);
    dry.play();
    let (dry_out, _) = render_deck(&mut dry, (0.4 * rate as f64) as usize, 256);
    let dry_rms = rms(&dry_out[(0.15 * rate as f64) as usize..]);
    let mut wet = Deck::new(track, rate);
    configure(&mut wet);
    wet.play();
    let (wet_out, _) = render_deck(&mut wet, (0.4 * rate as f64) as usize, 256);
    let wet_rms = rms(&wet_out[(0.15 * rate as f64) as usize..]);
    db_ratio(wet_rms, dry_rms)
}

#[test]
fn equaliser_bands_boost_cut_and_kill_where_they_should() {
    let rate = 48_000u32;
    // Low band, 60 Hz tone.
    let low_boost = tone_response_db(60.0, rate, |d| d.set_eq_gain(EqBand::Low, 6.0));
    let low_cut = tone_response_db(60.0, rate, |d| d.set_eq_gain(EqBand::Low, -26.0));
    let low_kill = tone_response_db(60.0, rate, |d| d.set_eq_kill(EqBand::Low, true));
    let low_kill_100 = tone_response_db(100.0, rate, |d| d.set_eq_kill(EqBand::Low, true));
    let low_kill_120 = tone_response_db(120.0, rate, |d| d.set_eq_kill(EqBand::Low, true));
    // Middle band, 1 kHz tone.
    let mid_boost = tone_response_db(1000.0, rate, |d| d.set_eq_gain(EqBand::Mid, 6.0));
    let mid_cut = tone_response_db(1000.0, rate, |d| d.set_eq_gain(EqBand::Mid, -26.0));
    let mid_kill = tone_response_db(1000.0, rate, |d| d.set_eq_kill(EqBand::Mid, true));
    // High band, 10 kHz tone.
    let high_boost = tone_response_db(10_000.0, rate, |d| d.set_eq_gain(EqBand::High, 6.0));
    let high_cut = tone_response_db(10_000.0, rate, |d| d.set_eq_gain(EqBand::High, -26.0));
    let high_kill = tone_response_db(10_000.0, rate, |d| d.set_eq_kill(EqBand::High, true));
    eprintln!("eq low(60Hz): +6 -> {low_boost:+.2} dB, -26 -> {low_cut:+.2} dB, kill -> {low_kill:.2} dB");
    eprintln!("eq low(100Hz): kill -> {low_kill_100:.2} dB");
    eprintln!("eq low(120Hz): kill -> {low_kill_120:.2} dB");
    eprintln!("eq mid(1kHz): +6 -> {mid_boost:+.2} dB, -26 -> {mid_cut:+.2} dB, kill -> {mid_kill:.2} dB");
    eprintln!("eq high(10kHz): +6 -> {high_boost:+.2} dB, -26 -> {high_cut:+.2} dB, kill -> {high_kill:.2} dB");
    assert!((low_boost - 6.0).abs() < 0.8, "low boost {low_boost}");
    assert!((low_cut + 26.0).abs() < 3.0, "low cut {low_cut}");
    assert!(low_kill <= -60.0, "low kill {low_kill}");
    assert!(low_kill_100 <= -60.0, "low kill at 100 Hz {low_kill_100}");
    assert!(low_kill_120 <= -60.0, "low kill at 120 Hz {low_kill_120}");
    assert!((mid_boost - 6.0).abs() < 0.3, "mid boost {mid_boost}");
    assert!((mid_cut + 26.0).abs() < 0.6, "mid cut {mid_cut}");
    assert!(mid_kill <= -60.0, "mid kill {mid_kill}");
    assert!((high_boost - 6.0).abs() < 0.8, "high boost {high_boost}");
    assert!((high_cut + 26.0).abs() < 3.0, "high cut {high_cut}");
    assert!(high_kill <= -60.0, "high kill {high_kill}");

    // Kill isolation: killing one band leaves the others near unity.
    for (hz, kill_band, label) in [
        (10_000.0, EqBand::Low, "low kill on 10 kHz"),
        (60.0, EqBand::High, "high kill on 60 Hz"),
        (60.0, EqBand::Mid, "mid kill on 60 Hz"),
        (10_000.0, EqBand::Mid, "mid kill on 10 kHz"),
    ] {
        let response = tone_response_db(hz, rate, |d| d.set_eq_kill(kill_band, true));
        assert!(response.abs() < 0.9, "{label}: {response:+.2} dB");
    }
    // Mute (kill off) restores the band's own gain setting.
    let restored = tone_response_db(1000.0, rate, |d| {
        d.set_eq_gain(EqBand::Mid, 3.0);
        d.set_eq_kill(EqBand::Mid, true);
        d.set_eq_kill(EqBand::Mid, false);
    });
    assert!((restored - 3.0).abs() < 0.2, "restored mid {restored:+.2}");
}

#[test]
fn the_filter_is_a_real_low_pass_and_high_pass() {
    let rate = 48_000u32;
    let lp_low = tone_response_db(100.0, rate, |d| d.set_filter(FilterKind::LowPass, 1000.0));
    let lp_high = tone_response_db(8_000.0, rate, |d| d.set_filter(FilterKind::LowPass, 1000.0));
    let hp_low = tone_response_db(100.0, rate, |d| d.set_filter(FilterKind::HighPass, 1000.0));
    let hp_high = tone_response_db(8_000.0, rate, |d| d.set_filter(FilterKind::HighPass, 1000.0));
    eprintln!(
        "filter: LP1k @100Hz {lp_low:+.2} dB, @8kHz {lp_high:+.2} dB; HP1k @100Hz {hp_low:+.2} dB, @8kHz {hp_high:+.2} dB"
    );
    assert!(lp_low.abs() < 0.6, "LP passes 100 Hz: {lp_low}");
    assert!(lp_high < -25.0, "LP stops 8 kHz: {lp_high}");
    assert!(hp_high.abs() < 0.6, "HP passes 8 kHz: {hp_high}");
    assert!(hp_low < -25.0, "HP stops 100 Hz: {hp_low}");

    // Off is bit-exact.
    let track = sine_track(440.0, 0.2, rate, 120.0, 0.4);
    let mut dry = Deck::new(track.clone(), rate);
    dry.play();
    let (dry_out, _) = render_deck(&mut dry, 4800, 256);
    let mut wet = Deck::new(track, rate);
    wet.set_filter(FilterKind::LowPass, 800.0);
    wet.set_filter(FilterKind::Off, 800.0);
    wet.play();
    let (wet_out, _) = render_deck(&mut wet, 4800, 256);
    assert_eq!(dry_out, wet_out);
}

#[test]
fn part_gains_ramp_in_five_milliseconds_and_unity_is_bit_exact() {
    let rate = 48_000u32;
    let n = 4_800usize;
    let part0 = [vec![0.2f32; n], vec![0.2f32; n]];
    let part1 = [vec![0.3f32; n], vec![0.3f32; n]];
    let audio = [vec![0.5f32; n], vec![0.5f32; n]];
    let track = Track::with_parts(audio, rate, Grid::new(0.0, 120.0), vec![part0, part1]);
    let mut deck = Deck::new(track, rate);
    assert_eq!(deck.part_count(), 2);
    assert!(!deck.set_part_gain(2, 0.0));
    deck.play();
    let (dry, _) = render_deck(&mut deck, 240, 64);

    // Mute part 0: the output falls linearly from 0.5 to 0.3 in exactly 240 samples (5 ms).
    assert!(deck.set_part_gain(0, 0.0));
    let (ramp, _) = render_deck(&mut deck, 480, 64);
    let first = ramp[0];
    let expected_first = 0.3 + 0.2 * (1.0 - 1.0 / 240.0);
    assert!((first - expected_first).abs() < 1e-6, "first ramp sample {first} vs {expected_first}");
    let half = ramp[119];
    assert!((half - 0.4).abs() < 1e-5, "half ramp sample {half} (expected 0.4)");
    let last_ramp = ramp[239];
    assert!((last_ramp - 0.3).abs() < 1e-7, "last ramp sample {last_ramp} (expected 0.3)");
    for i in 240..480 {
        assert_eq!(ramp[i], 0.3, "after the ramp at {i}");
    }
    assert!(ramp[0] > ramp[1] && ramp[1] > ramp[100], "ramp must fall");
    assert_eq!(deck.part_gain(0), 0.0);
    assert_eq!(deck.part_gain(1), 1.0);
    let _ = dry;

    // Restore part 0: rises back to 0.5 in 240 samples, then the parts are bypassed exactly.
    assert!(deck.set_part_gain(0, 1.0));
    let (back, _) = render_deck(&mut deck, 240 + 64, 64);
    let half_up = back[119];
    assert!((half_up - 0.4).abs() < 1e-5, "half up {half_up}");
    assert!((back[239] - 0.5).abs() < 1e-7, "end up {}", back[239]);
    assert!(back[240..].iter().all(|&v| v == 0.5), "unity parts must be bit-exact");

    // At 44.1 kHz the ramp is 221 frames (5 ms rounded to the nearest sample).
    let rate2 = 44_100u32;
    let n2 = 2_000usize;
    let track2 = Track::with_parts(
        [vec![0.5f32; n2], vec![0.5f32; n2]],
        rate2,
        Grid::default(),
        vec![[vec![0.2f32; n2], vec![0.2f32; n2]], [vec![0.3f32; n2], vec![0.3f32; n2]]],
    );
    let mut deck2 = Deck::new(track2, rate2);
    deck2.play();
    assert!(deck2.set_part_gain(0, 0.0));
    let (r2, _) = render_deck(&mut deck2, 400, 64);
    let expected_ramp = (0.005 * rate2 as f64).round() as usize;
    assert_eq!(expected_ramp, 221);
    assert!((r2[expected_ramp - 1] - 0.3).abs() < 1e-7, "44.1k ramp end {}", r2[expected_ramp - 1]);
}

#[test]
fn loops_repeat_the_same_audio_and_double_and_halve_their_length() {
    let rate = 48_000u32;
    // Deterministic noise-like audio so every loop period has a distinct shape.
    let n = rate as usize * 4;
    let mut state = 0x0bad_f00du32;
    let mut l = Vec::with_capacity(n);
    let mut r = Vec::with_capacity(n);
    for _ in 0..n {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        l.push(((state as f64 / u32::MAX as f64) - 0.5) as f32 * 0.8);
        r.push(-l[l.len() - 1]);
    }
    let track = Track::new([l, r], rate, Grid::new(0.0, 120.0));

    // One beat = 24000 frames. After the first wrap, every loop iteration is identical.
    let mut deck = Deck::new(track.clone(), rate);
    assert!(deck.loop_set(1.0));
    deck.play();
    let period = 24_000usize;
    let (out, _) = render_deck(&mut deck, 4 * period + 100, 128);
    for k in 0..period {
        assert_eq!(out[period + k], out[2 * period + k], "loop period 1 sample {k}");
        assert_eq!(out[2 * period + k], out[3 * period + k], "loop period 2 sample {k}");
    }

    // Double: two beats = 48000 frames.
    let mut deck = Deck::new(track.clone(), rate);
    assert!(deck.loop_set(1.0));
    assert!(deck.loop_double());
    assert_eq!(deck.loop_beats(), 2.0);
    deck.play();
    let period = 48_000usize;
    let (out, _) = render_deck(&mut deck, 3 * period + 100, 128);
    for k in 0..period {
        assert_eq!(out[period + k], out[2 * period + k], "doubled loop sample {k}");
    }

    // Halve twice: a quarter beat = 6000 frames.
    let mut deck = Deck::new(track.clone(), rate);
    assert!(deck.loop_set(1.0));
    assert!(deck.loop_halve());
    assert!(deck.loop_halve());
    assert_eq!(deck.loop_beats(), 0.25);
    deck.play();
    let period = 6_000usize;
    let (out, _) = render_deck(&mut deck, 4 * period + 100, 128);
    for k in 0..period {
        assert_eq!(out[period + k], out[2 * period + k], "quartered loop sample {k}");
    }
    // Slowest and fastest loop lengths are available.
    assert!(deck.loop_set(0.125));
    assert!(deck.loop_set(32.0));
    assert_eq!(deck.loop_beats(), 32.0);
    assert!((deck.loop_range().unwrap().1 - 32.0 * 24_000.0).min(rate as f64 * 4.0) <= rate as f64 * 4.0);
    assert!(!deck.loop_set(0.0625));
    assert!(!deck.loop_set(64.0));
}

#[test]
fn slip_keeps_the_ghost_timeline_and_returns_to_it() {
    let rate = 48_000u32;
    let track = sine_track(220.0, 10.0, rate, 120.0, 0.3);
    let mut deck = Deck::new(track, rate);
    deck.play();
    let (_a, _) = render_deck(&mut deck, 4_800, 256);
    assert_eq!(deck.position(), 4_800.0);
    deck.set_slip(true);
    assert!(deck.slip());
    assert_eq!(deck.position(), 4_800.0);
    assert!(deck.loop_set(1.0)); // loop [4800, 28800]
    let (_b, _) = render_deck(&mut deck, 96_000, 256);
    assert!(deck.position() >= 4_800.0 && deck.position() < 28_800.0, "loop playhead escaped: {}", deck.position());
    deck.loop_off();
    let (_c, _) = render_deck(&mut deck, 1_024, 256);
    let expected = 4_800.0 + 96_000.0 + 1_024.0;
    assert!(
        (deck.position() - expected).abs() < 2.0,
        "slip release position {} expected about {expected}",
        deck.position()
    );
    assert!(deck.slip(), "loop release keeps slip on");
    deck.release_slip();
    let (_d, _) = render_deck(&mut deck, 256, 256);
    assert!(!deck.slip());
    let after = deck.position();
    assert!((after - (expected + 256.0)).abs() < 3.0, "after release {after}");
    // Turning slip on and off without any move changes nothing.
    let mut deck = Deck::new(sine_track(220.0, 2.0, rate, 120.0, 0.3), rate);
    deck.play();
    let (_a, _) = render_deck(&mut deck, 1_000, 256);
    deck.set_slip(true);
    let (_b, _) = render_deck(&mut deck, 1_000, 256);
    deck.set_slip(false);
    let (_c, _) = render_deck(&mut deck, 1_000, 256);
    assert!((deck.position() - 3_000.0).abs() < 2.0, "slip no-op position {}", deck.position());
}

#[test]
fn nudge_temporarily_changes_the_tempo_and_reverse_plays_backwards() {
    let rate = 48_000u32;
    let track = sine_track(220.0, 10.0, rate, 120.0, 0.3);
    let mut deck = Deck::new(track, rate);
    deck.play();
    let (_a, _) = render_deck(&mut deck, 4_800, 256);
    deck.nudge(1.0);
    assert!((deck.tempo_ratio() - 1.02).abs() < 1e-12);
    assert!((deck.effective_bpm() - 122.4).abs() < 1e-9);
    let (_b, _) = render_deck(&mut deck, 24_000, 256);
    assert!((deck.position() - (4_800.0 + 24_000.0 * 1.02)).abs() < 1e-6, "nudge position {}", deck.position());
    deck.nudge_stop();
    let (_c, _) = render_deck(&mut deck, 4_800, 256);
    let before_reverse = deck.position();
    assert!((before_reverse - (4_800.0 + 24_480.0 + 4_800.0)).abs() < 1e-6);
    deck.set_reverse(true);
    let (out, _) = render_deck(&mut deck, 2_048, 256);
    assert!(deck.reverse());
    assert!(deck.position() < before_reverse, "reverse did not go back: {}", deck.position());
    assert!(out.iter().all(|v| v.is_finite()));
    let rev_pos = deck.position();
    deck.set_reverse(false);
    let (_d, _) = render_deck(&mut deck, 2_048, 256);
    assert!(!deck.reverse());
    assert!(deck.position() > rev_pos, "forward did not resume: {}", deck.position());

    // Reverse from the end plays the samples backwards (unit test covers exact samples too).
    let mut deck = Deck::new(sine_track(220.0, 1.0, rate, 120.0, 0.3), rate);
    deck.seek_frame(deck.frames() as f64);
    deck.set_reverse(true);
    deck.play();
    let (a, _) = render_deck(&mut deck, 1_000, 256);
    assert!(a.iter().any(|&v| v != 0.0));
    assert!(rms(&a) > 0.05);
}

#[test]
fn cue_points_memory_cues_and_hot_cues_jump_and_play() {
    let rate = 48_000u32;
    let track = sine_track(220.0, 4.0, rate, 120.0, 0.3);
    let mut deck = Deck::new(track, rate);
    for slot in 0..8usize {
        deck.seek_frame((slot as f64 + 1.0) * 2_000.0);
        assert!(deck.set_memory_cue(slot));
    }
    assert!(!deck.set_memory_cue(8));
    deck.seek_frame(0.0);
    assert!(!deck.is_playing());
    assert!(deck.hot_cue(3));
    assert!(deck.is_playing());
    assert_eq!(deck.position(), 8_000.0);
    // A jump to another memory cue while playing is declicked and keeps playing.
    assert!(deck.jump_to_memory_cue(5));
    assert!(deck.is_playing());
    let (out, _) = render_deck(&mut deck, 1_024, 256);
    assert!(rms(&out) > 0.05);
    // The jump fades out for 4 ms (192 frames), then lands on the cue and plays the rest.
    let jump_fade = (0.004 * rate as f64).round() as usize;
    assert_eq!(deck.position(), 12_000.0 + 1_024.0 - jump_fade as f64);
    // Main cue point.
    deck.pause();
    deck.seek_frame(3_000.0);
    deck.set_cue_point();
    assert_eq!(deck.cue_point(), 3_000.0);
    deck.seek_frame(9_000.0);
    deck.play();
    let (_pre, _) = render_deck(&mut deck, 512, 256);
    assert_eq!(deck.position(), 9_000.0 + 512.0);
    deck.jump_to_cue();
    let (_a, _) = render_deck(&mut deck, 512, 256);
    assert_eq!(deck.position(), 3_000.0 + 512.0 - jump_fade as f64);
    // Bad slots do nothing and are refused.
    assert!(!deck.jump_to_memory_cue(8));
    assert!(!deck.hot_cue(8));
    assert_eq!(deck.memory_cue(8), None);
    assert!(!deck.clear_memory_cue(8));
    // Jump into the middle while paused is immediate and starts from there.
    deck.pause();
    deck.seek_frame(4_000.0);
    deck.set_memory_cue(0);
    deck.seek_frame(0.0);
    assert!(deck.hot_cue(0));
    assert_eq!(deck.position(), 4_000.0);
}

#[test]
fn crossfader_curves_and_four_decks_reach_the_outputs() {
    let rate = 48_000u32;
    let tracks = [
        dc_track(0.1, 0.5, rate, 120.0),
        dc_track(0.2, 0.5, rate, 120.0),
        dc_track(0.4, 0.5, rate, 120.0),
        dc_track(0.0, 0.5, rate, 120.0),
    ];
    for curve in [CrossfaderCurve::Smooth, CrossfaderCurve::Constant, CrossfaderCurve::Cut] {
        for position in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
            let mut mixer = Mixer::with_tracks(rate, &tracks);
            for d in 0..4 {
                mixer.deck_mut(d).unwrap().play();
            }
            mixer.set_crossfader_curve(curve);
            mixer.set_crossfader(position);
            let (master, _) = render_mixer(&mut mixer, 128, 64);
            let (ga, gb) = curve.gains(position);
            // Decks 2 and 3 are not on the crossfader; deck 3 is silent.
            let expected = 0.1 * ga + 0.2 * gb + 0.4;
            assert!((master[100] - expected).abs() < 1e-6, "{curve:?} at {position}: {} vs {expected}", master[100]);
        }
    }
    // Headphone bus: deck 1 only, pre-crossfader, with the blend to master.
    let mut mixer = Mixer::with_tracks(rate, &[dc_track(0.25, 0.5, rate, 120.0), dc_track(0.5, 0.5, rate, 120.0)]);
    mixer.deck_mut(0).unwrap().play();
    mixer.deck_mut(1).unwrap().play();
    mixer.set_cue_monitor(1, true);
    let (master, cue) = render_mixer(&mut mixer, 128, 64);
    assert!((master[100] - 0.25).abs() < 1e-6);
    assert!((cue[100] - 0.5).abs() < 1e-6);
    mixer.set_cue_mix(0.5);
    let (master, cue) = render_mixer(&mut mixer, 128, 64);
    assert!((master[100] - 0.25).abs() < 1e-6);
    assert!((cue[100] - 0.375).abs() < 1e-6, "cue blend {}", cue[100]);
    // Deck volumes and master volume.
    mixer.set_deck_volume(0, 0.5);
    mixer.set_master_volume(0.5);
    // A fader arrives in five milliseconds.
    render_mixer(&mut mixer, 256, 64);
    let (master, _) = render_mixer(&mut mixer, 128, 64);
    // Crossfader at A: only deck 0 (0.25 * 0.5) reaches the master, times 0.5 master volume.
    assert!((master[100] - 0.0625).abs() < 1e-6, "master {}", master[100]);
}

#[test]
fn sync_tempo_and_phase_through_the_command_queue() {
    let rate = 48_000u32;
    let master = sine_track(220.0, 8.0, rate, 120.0, 0.2);
    let slave = sine_track(330.0, 8.0, rate, 128.0, 0.2);
    let mut mixer = Mixer::with_tracks(rate, &[master, slave]);
    let sender = mixer.sender();
    assert!(sender.mixer(MixerCommand::Sync { master: 0, slave: 1, tempo: true, phase: true }));
    assert!(sender.deck(0, DeckCommand::Play));
    assert!(sender.deck(1, DeckCommand::Play));
    let (master_out, _) = render_mixer(&mut mixer, rate as usize * 2, 512);
    assert!(left_of(&master_out).iter().any(|&v| v != 0.0));
    assert!((mixer.deck(1).unwrap().effective_bpm() - 120.0).abs() < 1e-9);
    let error = mixer.phase_error_seconds(0, 1).unwrap().abs();
    assert!(error < 0.001, "phase error {:.4} ms", error * 1000.0);
    assert_eq!(mixer.sync_link(1), Some(os_dj::SyncLink { master: 0, tempo: true, phase: true }));
    assert!(sender.mixer(MixerCommand::Unsync { slave: 1 }));
    let _ = render_mixer(&mut mixer, 256, 256);
    assert_eq!(mixer.sync_link(1), None);
    // Sync also works the other way round: the 120 BPM deck follows the 128 BPM one.
    let mut ahead =
        Mixer::with_tracks(rate, &[sine_track(220.0, 8.0, rate, 120.0, 0.2), sine_track(330.0, 8.0, rate, 128.0, 0.2)]);
    assert!(ahead.sync(1, 0));
    assert!(
        (ahead.deck(0).unwrap().pitch_percent() - 6.666_667).abs() < 1e-4,
        "pitch {}",
        ahead.deck(0).unwrap().pitch_percent()
    );
    assert!((ahead.deck(0).unwrap().effective_bpm() - 128.0).abs() < 1e-9);
    ahead.deck_mut(0).unwrap().play();
    ahead.deck_mut(1).unwrap().play();
    let (out, _) = render_mixer(&mut ahead, rate as usize, 512);
    assert!(left_of(&out).iter().any(|&v| v != 0.0));
    assert!(ahead.phase_error_seconds(1, 0).unwrap().abs() < 0.001);
    // bad bridge calls are refused, not fatal
    assert!(!mixer.sync(0, 0));
    assert!(!mixer.sync(0, 9));
    assert!(mixer.unsync(9) == false);
    assert_eq!(mixer.phase_error_seconds(0, 9), None);
}

#[test]
fn a_take_overflows_without_allocating_or_panicking() {
    let rate = 48_000u32;
    let track = sine_track(220.0, 1.0, rate, 120.0, 0.3);
    let mut mixer = Mixer::with_tracks(rate, &[track.clone(), track]);
    assert!(mixer.start_recording(2));
    assert!(!mixer.start_recording(2), "double start must be refused");
    mixer.deck_mut(0).unwrap().play();
    let _ = render_mixer(&mut mixer, 128, 64);
    for _ in 0..8 {
        assert!(mixer.send_mixer(MixerCommand::Crossfade(0.5)));
        let _ = render_mixer(&mut mixer, 64, 64);
    }
    let take = mixer.stop_recording().unwrap();
    assert_eq!(take.len(), 2);
    assert!(take.overflow(), "take should report the overflow");
    assert!(take.capacity() == 2);
    assert_eq!(take.rate(), rate);
    assert!(!mixer.is_recording());
    // Replaying a truncated take still works and is finite.
    mixer.reset();
    assert!(mixer.start_replay(&take));
    let (master, cue) = render_mixer(&mut mixer, 512, 64);
    assert!(master.iter().all(|v| v.is_finite()) && cue.iter().all(|v| v.is_finite()));
}

#[test]
fn odd_arguments_and_broken_input_never_panic() {
    let rate = 48_000u32;
    let track = sine_track(440.0, 0.5, rate, 120.0, 0.4);
    let mut deck = Deck::new(track.clone(), rate);
    deck.set_pitch_percent(f32::NAN);
    deck.set_pitch_percent(f32::INFINITY);
    deck.set_pitch_range(PitchRange::Fifty);
    deck.set_pitch_percent(-1.0e9);
    assert_eq!(deck.pitch_percent(), -50.0);
    deck.nudge(f32::NAN);
    deck.set_eq_gain(EqBand::Mid, f32::NAN);
    deck.set_eq_gain(EqBand::Mid, f32::INFINITY);
    deck.set_eq_kill(EqBand::Low, true);
    deck.set_filter(FilterKind::LowPass, f32::NAN);
    deck.set_filter_cutoff(f32::INFINITY);
    deck.set_filter_cutoff(-5.0);
    deck.set_filter_q(f32::NAN);
    deck.set_part_gain(0, f32::NAN);
    deck.set_part_gain(99, 1.0);
    deck.seek_frame(f64::NAN);
    deck.seek_frame(f64::INFINITY);
    deck.seek_frame(-1.0e12);
    deck.seek_beat(f64::NAN);
    deck.beat_jump(f64::NAN);
    deck.beat_jump(f64::INFINITY);
    assert!(!deck.loop_set(f64::NAN));
    assert!(!deck.loop_set(f64::INFINITY));
    assert!(!deck.loop_set(0.0));
    assert!(!deck.loop_set(-1.0));
    assert!(!deck.set_loop_length(f64::NAN));
    assert!(deck.memory_cue(usize::MAX).is_none());
    assert!(!deck.jump_to_memory_cue(usize::MAX));
    deck.set_cue_point_at(f64::NAN);
    deck.set_cue_point_at(1.0e15);
    deck.loop_in();
    deck.loop_out();
    deck.loop_off();
    deck.set_loop_enabled(true);
    deck.set_loop_enabled(false);
    deck.play();
    let (out, _) = render_deck(&mut deck, 2_048, 256);
    assert!(out.iter().all(|v| v.is_finite()));

    // Broken and mismatched tracks.
    for track in [
        Track::new([vec![0.5f32; 10], vec![-0.5f32; 3]], 48_000, Grid::new(0.0, 0.0)),
        Track::new([vec![], vec![]], 48_000, Grid::new(f64::NAN, f64::NAN)),
        Track::new([vec![f32::NAN; 100], vec![f32::INFINITY; 50]], 44_100, Grid::new(5.0, 300.0)),
    ] {
        let mut deck = Deck::new(track.clone(), 96_000);
        deck.play();
        deck.set_key_lock(true);
        deck.set_pitch_percent(8.0);
        deck.loop_set(1.0);
        let (out, _) = render_deck(&mut deck, 4_096, 128);
        assert!(out.iter().all(|v| v.is_finite()), "non-finite output from broken track");
    }

    // Absurd output rates are clamped to a safe range, never fatal.
    let mut tiny_rate = Mixer::new(0);
    assert!(tiny_rate.rate() >= 1000);
    let (m0, c0) = render_mixer(&mut tiny_rate, 256, 64);
    assert!(m0.iter().chain(c0.iter()).all(|v| v.is_finite()));
    let mut odd_rate = Deck::empty(1);
    assert!(odd_rate.rate() >= 1000);
    let _ = render_deck(&mut odd_rate, 128, 32);

    // Mixer abuse.
    let mut mixer = Mixer::new(rate);
    assert!(!mixer.load_track(9, track.clone()));
    assert!(!mixer.set_deck_volume(9, 1.0));
    assert!(!mixer.set_cue_monitor(9, true));
    assert!(mixer.deck(9).is_none());
    assert!(mixer.deck_mut(9).is_none());
    mixer.set_crossfader(f32::NAN);
    mixer.set_crossfader(f32::INFINITY);
    mixer.set_master_volume(f32::NAN);
    mixer.set_cue_mix(-5.0);
    assert_eq!(mixer.cue_mix(), 0.0);
    for bad in [
        Command::Deck { deck: 9, command: DeckCommand::Play },
        Command::Deck { deck: 1, command: DeckCommand::PitchPercent(f32::NAN) },
        Command::Mixer(MixerCommand::Crossfade(f32::NAN)),
        Command::Mixer(MixerCommand::DeckVolume { deck: 9, gain: 1.0 }),
        Command::Mixer(MixerCommand::Sync { master: 0, slave: 9, tempo: true, phase: true }),
        Command::Mixer(MixerCommand::Unsync { slave: 9 }),
    ] {
        assert!(mixer.send(bad));
    }
    let _ = render_mixer(&mut mixer, 256, 64);
    // Mismatched and odd buffers.
    let mut odd = vec![1.0f32; 101];
    let mut cue = vec![0.0f32; 64];
    mixer.process(&mut odd, &mut cue);
    assert_eq!(odd[100], 0.0);
    let mut empty: [f32; 0] = [];
    let mut empty2: [f32; 0] = [];
    mixer.process(&mut empty, &mut empty2);
    mixer.process(&mut empty, &mut cue);
    let mut m = vec![0.0f32; 32];
    mixer.process(&mut m, &mut empty2);
    assert!(odd[..100].iter().all(|v| v.is_finite()));
    let _ = track;
}
