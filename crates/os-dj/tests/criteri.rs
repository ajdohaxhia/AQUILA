// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA
//
// The measured criteria of compiti/ds-motori.md section 1:
//  - two tracks at 120 and 128 BPM stay in phase within 1 ms for five minutes;
//  - loop and cue are click-free (the sample-to-sample step at the seam is far under -60 dB);
//  - key lock holds the pitch within three cents at plus and minus 8 %;
//  - a deck with pitch 0 and a centred EQ is bit-for-bit transparent;
//  - replaying a Take gives the same audio within -90 dB.

mod common;

use common::*;
use os_dj::{Command, CrossfaderCurve, Deck, DeckCommand, EqBand, Mixer, MixerCommand, PitchRange, Take, Track, analyze};

#[test]
fn sync_120_and_128_stay_within_one_millisecond_for_five_minutes() {
    let rate = 48_000u32;
    // Whole 16-beat tracks: 8 s at 120 BPM (384000 frames) and 7.5 s at 128 BPM (360000 frames).
    // Looping the whole 16 beats lets both decks run for five minutes.
    let master = sine_track(220.0, 8.0, rate, 120.0, 0.2);
    let slave = sine_track(330.0, 7.5, rate, 128.0, 0.2);
    assert_eq!(master.frames(), 384_000);
    assert_eq!(slave.frames(), 360_000);
    let mut mixer = Mixer::with_tracks(rate, &[master, slave]);
    assert!(mixer.deck_mut(0).unwrap().loop_set(16.0));
    assert!(mixer.deck_mut(1).unwrap().loop_set(16.0));
    assert!(mixer.sync(0, 1));
    assert!((mixer.deck(1).unwrap().effective_bpm() - 120.0).abs() < 1e-9);
    assert_eq!(mixer.deck(1).unwrap().pitch_percent(), -6.25);
    assert_eq!(mixer.deck(0).unwrap().effective_bpm(), 120.0);
    mixer.deck_mut(0).unwrap().play();
    mixer.deck_mut(1).unwrap().play();

    let total = 5 * 60 * rate as usize;
    let block = 1024usize;
    let mut master_buf = vec![0.0f32; block * 2];
    let mut cue_buf = vec![0.0f32; block * 2];
    let mut worst = 0.0f64;
    let mut checks = 0usize;
    let mut done = 0usize;
    let mut next_check = 0usize;
    while done < total {
        let n = block.min(total - done);
        mixer.process(&mut master_buf[..n * 2], &mut cue_buf[..n * 2]);
        done += n;
        if done >= next_check {
            let error = mixer.phase_error_seconds(0, 1).expect("both tracks loaded").abs();
            worst = worst.max(error);
            checks += 1;
            next_check += rate as usize; // once a second
        }
    }
    let final_error = mixer.phase_error_seconds(0, 1).unwrap().abs();
    eprintln!(
        "sync 120/128: checks={checks}, worst_phase_error={:.6} ms, final={:.6} ms, elapsed={:.3} s",
        worst * 1000.0,
        final_error * 1000.0,
        done as f64 / rate as f64
    );
    assert!(checks >= 300, "only {checks} checks");
    assert!(worst < 0.001, "worst phase error {:.4} ms", worst * 1000.0);
    assert!(final_error < 0.001, "final phase error {:.4} ms", final_error * 1000.0);
    assert!(mixer.deck(0).unwrap().is_playing());
    assert!(mixer.deck(1).unwrap().is_playing());
    assert!(left_of(&master_buf).iter().any(|&v| v != 0.0));
}

#[test]
fn sync_aligns_the_phase_from_different_positions() {
    let rate = 48_000u32;
    let master = sine_track(220.0, 8.0, rate, 120.0, 0.2);
    let slave = sine_track(330.0, 8.0, rate, 128.0, 0.2);
    let mut mixer = Mixer::with_tracks(rate, &[master, slave]);
    // Start at different places inside the beat.
    mixer.deck_mut(0).unwrap().seek_beat(3.3);
    mixer.deck_mut(1).unwrap().seek_beat(7.7);
    assert!(mixer.sync_tempo(0, 1));
    // Tempo only: the phases are still apart.
    let before = mixer.phase_error_seconds(0, 1).unwrap().abs();
    assert!(before > 0.01, "phases already equal before phase sync: {before}");
    assert!(mixer.sync_phase(0, 1));
    let after = mixer.phase_error_seconds(0, 1).unwrap().abs();
    assert!(after < 1e-6, "phase error after sync_phase: {after}");
    mixer.deck_mut(0).unwrap().play();
    mixer.deck_mut(1).unwrap().play();
    let (_, _) = render_mixer(&mut mixer, rate as usize * 3, 512);
    let final_error = mixer.phase_error_seconds(0, 1).unwrap().abs();
    assert!(final_error < 0.001, "phase error after 3 s: {:.4} ms", final_error * 1000.0);
}

#[test]
fn sync_aligns_beat_phases_with_offsets_in_the_grid() {
    let rate = 48_000u32;
    // Both grids start after frame 0: the nearest phase match for the slave is before frame 0, so
    // the aligner must take the next whole-beat match inside the track instead of clamping.
    let master = Track::new(
        sine_track(220.0, 8.0, rate, 120.0, 0.2).audio.as_ref().clone(),
        rate,
        os_dj::Grid::new(0.2 * rate as f64, 120.0),
    );
    let slave = Track::new(
        sine_track(330.0, 8.0, rate, 128.0, 0.2).audio.as_ref().clone(),
        rate,
        os_dj::Grid::new(0.1 * rate as f64, 128.0),
    );
    let mut mixer = Mixer::with_tracks(rate, &[master, slave]);
    assert!(mixer.sync(0, 1));
    let phase_error = mixer.phase_error_seconds(0, 1).unwrap().abs();
    assert!(phase_error < 0.001, "phase error after sync with offsets: {:.4} ms", phase_error * 1000.0);
    mixer.deck_mut(0).unwrap().play();
    mixer.deck_mut(1).unwrap().play();
    let _ = render_mixer(&mut mixer, rate as usize * 3, 512);
    let error = mixer.phase_error_seconds(0, 1).unwrap().abs();
    assert!(error < 0.001, "phase error after 3 s with offsets: {:.4} ms", error * 1000.0);
    eprintln!("sync with grid offsets: initial {:.6} ms, after 3 s {:.6} ms", phase_error * 1000.0, error * 1000.0);
}

#[test]
fn loop_and_cue_are_click_free() {
    let rate = 48_000u32;
    let track = sine_track(440.0, 4.0, rate, 120.0, 0.5);
    let rms_signal = rms(&track.audio[0][..9_600]) as f64;
    let natural_step = max_step(&track.audio[0][..9_600]);
    let jump_fade = (0.004 * rate as f64).round() as usize; // 4 ms
    let loop_fade = (0.003 * rate as f64).round() as usize; // 3 ms
    let loop_frames = 12_000usize; // half a beat at 120 BPM

    // Loop: three wraps.
    let mut deck = Deck::new(track.clone(), rate);
    assert!(deck.loop_set(0.5));
    deck.play();
    let (out, _) = render_deck(&mut deck, 3 * loop_frames + 1000, 128);
    let mut worst_seam_db = f64::NEG_INFINITY;
    let mut worst_window_ratio = 0.0f64;
    for wrap in 1..=3 {
        let seam = wrap * loop_frames;
        let step = (out[seam] - out[seam - 1]).abs() as f64;
        let step_db = db_ratio(step, rms_signal);
        worst_seam_db = worst_seam_db.max(step_db);
        assert_eq!(step, 0.0, "loop wrap {wrap}: seam step is not zero");
        assert!(step_db < -60.0);
        let window = &out[seam - loop_fade - 8..seam + jump_fade + 8];
        let window_step = max_step(window);
        let ratio = window_step / natural_step;
        worst_window_ratio = worst_window_ratio.max(ratio);
        assert!(
            ratio < 1.35,
            "loop wrap {wrap}: window step {window_step:.4} vs natural {natural_step:.4} ({ratio:.2}x)"
        );
        // After the fade-in the loop continues from loop_start + fade-in.
        for k in 0..200 {
            assert_eq!(out[seam + jump_fade + k], track.audio[0][jump_fade + k], "loop wrap {wrap} sample {k}");
        }
    }
    eprintln!(
        "loop: seams 3, seam_step=0.0 ({:.1} dB re signal RMS), worst window/natural step ratio={:.3}",
        worst_seam_db, worst_window_ratio
    );

    // Cue jump while playing, to a frame where the sine is not at zero.
    let mut deck = Deck::new(track.clone(), rate);
    deck.play();
    let (pre, _) = render_deck(&mut deck, 4_800, 128);
    let target = 12_345.0f64;
    deck.seek_frame(target);
    let (post, _) = render_deck(&mut deck, 2_000, 128);
    let mut out = pre;
    out.extend_from_slice(&post);
    let command_frame = 4_800usize;
    let seam = command_frame + jump_fade;
    let step = (out[seam] - out[seam - 1]).abs() as f64;
    assert_eq!(step, 0.0, "cue seam step is not zero");
    let step_db = db_ratio(step, rms_signal);
    assert!(step_db < -60.0);
    let window = &out[seam - jump_fade - 8..seam + jump_fade + 8];
    let window_step = max_step(window);
    let ratio = window_step / natural_step;
    assert!(ratio < 1.35, "cue window step {window_step:.4} vs natural {natural_step:.4} ({ratio:.2}x)");
    for k in 0..300 {
        assert_eq!(out[seam + jump_fade + k], track.audio[0][target as usize + jump_fade + k], "cue sample {k}");
    }
    eprintln!(
        "cue: seam_step=0.0 ({:.1} dB re signal RMS), window/natural step ratio={:.3}, jump lands at frame {:.0}",
        step_db, ratio, target
    );

    // The classic cue button while playing: fades out, goes to the cue point and pauses.
    let mut deck = Deck::new(track.clone(), rate);
    deck.set_cue_point_at(5_000.0);
    deck.play();
    let (_pre, _) = render_deck(&mut deck, 2_400, 128);
    deck.cue();
    let (post, _) = render_deck(&mut deck, 400, 128);
    assert!(!deck.is_playing());
    assert_eq!(deck.position(), 5_000.0);
    assert_eq!((post[jump_fade] - post[jump_fade - 1]).abs(), 0.0);
    assert!(post[jump_fade..].iter().all(|&v| v == 0.0), "cue left sound after pausing");
}

#[test]
fn key_lock_keeps_the_pitch_within_three_cents_at_plus_minus_eight_percent() {
    let rate = 48_000u32;
    let track = sine_track(440.0, 4.0, rate, 120.0, 0.4);
    for (percent, range) in [
        (-8.0f32, PitchRange::Eight),
        (8.0, PitchRange::Eight),
        (-16.0, PitchRange::Sixteen),
        (16.0, PitchRange::Sixteen),
        (-50.0, PitchRange::Fifty),
        (50.0, PitchRange::Fifty),
    ] {
        let mut deck = Deck::new(track.clone(), rate);
        deck.set_pitch_range(range);
        deck.set_key_lock(true);
        deck.set_pitch_percent(percent);
        assert_eq!(deck.pitch_percent(), percent, "pitch clamped");
        let expected_bpm = 120.0 * (1.0 + percent as f64 / 100.0);
        assert!((deck.effective_bpm() - expected_bpm).abs() < 1e-9, "tempo at {percent}%");
        deck.play();
        let (out, _) = render_deck(&mut deck, 3 * rate as usize, 512);
        let hz = estimate_hz(&out, rate, 0.4);
        let off = cents(hz, 440.0);
        eprintln!("key lock {percent:+.0}%: {hz:.3} Hz ({off:+.2} cents), tempo {:.2} BPM", deck.effective_bpm());
        assert!(off.abs() < 3.0, "pitch {percent:+.0}%: {hz:.3} Hz = {off:+.2} cents");
        let level = rms(&out[rate as usize / 2..]);
        assert!(level > 0.1, "key lock level too low at {percent:+.0}%: {level}");
    }
}

#[test]
fn deck_is_transparent_bit_for_bit_at_pitch_zero_and_centred_eq() {
    let rate = 48_000u32;
    let n = 48_000usize;
    let mut state = 0x1234_5678u32;
    let mut l = Vec::with_capacity(n);
    let mut r = Vec::with_capacity(n);
    for _ in 0..n {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        l.push(((state as f64 / u32::MAX as f64) - 0.5) as f32 * 0.8);
        state ^= state << 5;
        state ^= state >> 17;
        state ^= state << 13;
        r.push(((state as f64 / u32::MAX as f64) - 0.5) as f32 * 0.8);
    }
    let track = Track::new([l.clone(), r.clone()], rate, os_dj::Grid::new(0.0, 120.0));
    for block in [1usize, 7, 64, 256, 1024, 4096] {
        for key_lock in [false, true] {
            let mut deck = Deck::new(track.clone(), rate);
            deck.set_key_lock(key_lock);
            deck.play();
            let (out_l, out_r) = render_deck(&mut deck, n, block);
            assert_eq!(out_l, l, "left differs: block {block}, key_lock {key_lock}");
            assert_eq!(out_r, r, "right differs: block {block}, key_lock {key_lock}");
        }
    }
    // Through a neutral mixer: crossfader at deck A, all volumes 1, deck B silent.
    let mut mixer = Mixer::with_tracks(rate, &[track.clone(), track.clone()]);
    mixer.deck_mut(0).unwrap().play();
    let (master, _) = render_mixer(&mut mixer, 4_800, 256);
    let ml = left_of(&master);
    let mr = right_of(&master);
    assert_eq!(&ml[..], &l[..4_800]);
    assert_eq!(&mr[..], &r[..4_800]);
    // Parts at unity also bypass the part sum and read the main mix untouched.
    let parts = vec![[l.clone(), r.clone()], [vec![0.0; n], vec![0.0; n]]];
    let with_parts = Track::with_parts([l.clone(), r.clone()], rate, os_dj::Grid::new(0.0, 120.0), parts);
    let mut deck = Deck::new(with_parts, rate);
    deck.play();
    let (out_l, out_r) = render_deck(&mut deck, n, 256);
    assert_eq!(out_l, l);
    assert_eq!(out_r, r);
    eprintln!("transparency: bit-identical over {n} frames x 6 block sizes x key lock off/on, mixer and parts path");
}

#[test]
fn replaying_a_take_gives_the_same_audio_within_minus_90_db() {
    let rate = 48_000u32;
    let track_a = sine_track(220.0, 3.0, rate, 120.0, 0.35);
    let track_b = sine_track(330.0, 3.0, rate, 128.0, 0.30);
    let total = 2 * rate as usize;

    let run_recorded = |mixer: &mut Mixer| -> (Vec<f32>, Vec<f32>, Take) {
        assert!(mixer.start_recording(256));
        // Direct calls (journaled) and queued commands mixed on purpose.
        mixer.set_cue_monitor(0, true);
        mixer.set_cue_mix(0.2);
        mixer.set_crossfader(0.4);
        mixer.set_crossfader_curve(CrossfaderCurve::Constant);
        mixer.deck_mut(0).unwrap().play();
        mixer.deck_mut(1).unwrap().set_pitch_percent(4.0);
        mixer.deck_mut(1).unwrap().set_key_lock(true);
        assert!(mixer.send_deck(1, DeckCommand::Play));
        assert!(mixer.send_deck(0, DeckCommand::SetMemoryCue(0)));
        let mut master = Vec::new();
        let mut cue = Vec::new();
        let block = 512usize;
        let mut m = vec![0.0f32; block * 2];
        let mut c = vec![0.0f32; block * 2];
        let mut done = 0usize;
        while done < total {
            let n = block.min(total - done);
            if done == 4 * block {
                assert!(mixer.send_deck(0, DeckCommand::LoopSet(1.0)));
            }
            if done == 40 * block {
                assert!(mixer.send_mixer(MixerCommand::Crossfade(0.8)));
            }
            if done == 80 * block {
                assert!(mixer.send_deck(0, DeckCommand::LoopOff));
                assert!(mixer.send_deck(0, DeckCommand::JumpToMemoryCue(0)));
            }
            if done == 120 * block {
                assert!(mixer.send_deck(1, DeckCommand::EqGain { band: EqBand::Low, db: 6.0 }));
            }
            if done == 140 * block {
                assert!(mixer.send_deck(1, DeckCommand::EqGain { band: EqBand::Low, db: 0.0 }));
            }
            mixer.process(&mut m[..n * 2], &mut c[..n * 2]);
            master.extend_from_slice(&m[..n * 2]);
            cue.extend_from_slice(&c[..n * 2]);
            done += n;
        }
        let take = mixer.stop_recording().expect("recording was active");
        (master, cue, take)
    };

    let mut mixer = Mixer::with_tracks(rate, &[track_a.clone(), track_b.clone()]);
    // Controls set *before* pressing record are part of the take's starting state.
    mixer.set_crossfader(0.25);
    mixer.deck_mut(0).unwrap().set_cue_point_at(5_000.0);
    mixer.deck_mut(0).unwrap().seek_frame(6_000.0);
    assert!(mixer.deck_mut(0).unwrap().set_memory_cue(2));
    mixer.deck_mut(0).unwrap().seek_frame(0.0);
    let (master1, cue1, take) = run_recorded(&mut mixer);
    assert!(!take.overflow(), "take overflowed");
    assert!(take.len() >= 12, "only {} events", take.len());
    assert!(take.events().windows(2).all(|w| w[0].at <= w[1].at), "times went backwards");
    for event in take.events() {
        assert_eq!(event.at % 512, 0, "event at {}", event.at);
        assert!((event.seconds - event.at as f64 / rate as f64).abs() < 1e-12);
    }
    assert!(take.events().iter().any(|e| matches!(e.command, Command::Deck { deck: 1, command: DeckCommand::Play })));
    assert!(
        take.events().iter().any(|e| matches!(e.command, Command::Deck { deck: 0, command: DeckCommand::LoopSet(_) }))
    );
    assert!(rms(&left_of(&cue1)) > 0.01, "cue bus was silent");

    // Play the take again from the top (reset + replay) with a different block size: events are
    // applied at their exact frames, so the output must not depend on the caller's block size.
    assert!(mixer.play_take(&take));
    assert_eq!(mixer.deck(0).unwrap().cue_point(), 5_000.0);
    assert_eq!(mixer.deck(0).unwrap().memory_cue(2), Some(6_000.0));
    let (master2, cue2) = render_mixer(&mut mixer, total, 256);
    let rms_m = rms(&left_of(&master1));
    let diff_m = max_diff(&left_of(&master1), &left_of(&master2));
    let db_m = db_ratio(diff_m as f64, rms_m);
    let rms_c = rms(&left_of(&cue1));
    let diff_c = max_diff(&left_of(&cue1), &left_of(&cue2));
    let db_c = db_ratio(diff_c as f64, rms_c);
    eprintln!(
        "take replay: {} events, master diff {:.3e} ({:.1} dB re RMS), cue diff {:.3e} ({:.1} dB re RMS), master RMS {:.4}",
        take.len(),
        diff_m,
        db_m,
        diff_c,
        db_c,
        rms_m
    );
    assert!(db_m < -90.0, "master replay {diff_m:.3e} = {db_m:.1} dB");
    assert!(db_c < -90.0, "cue replay {diff_c:.3e} = {db_c:.1} dB");

    // Determinism: a fresh mixer replaying the same take gives the same bits, and a fresh mixer
    // running the same actions gives the same bits again.
    let mut mixer3 = Mixer::with_tracks(rate, &[track_a.clone(), track_b.clone()]);
    assert!(mixer3.start_replay(&take));
    let (master3, cue3) = render_mixer(&mut mixer3, total, 512);
    assert_eq!(master2, master3);
    assert_eq!(cue2, cue3);
    // And the convenience one-call replay on the already used mixer.
    assert!(mixer.play_take(&take));
    let (master4, cue4) = render_mixer(&mut mixer, total, 128);
    assert_eq!(master2, master4);
    assert_eq!(cue2, cue4);
}

#[test]
fn analyze_finds_a_synthetic_grid_and_three_bands() {
    let rate = 48_000u32;
    let track = click_track(128.0, 0.125, 8.0, rate);
    let analysis = analyze(&track);
    let error_ms = (analysis.grid.first / rate as f64 - 0.125) * 1000.0;
    eprintln!(
        "analyze: bpm={:.3} (expected 128), first={:.2} ms (expected 125), columns={}",
        analysis.grid.bpm,
        analysis.grid.first / rate as f64 * 1000.0,
        analysis.columns
    );
    assert!((analysis.grid.bpm - 128.0).abs() < 0.6);
    assert!(error_ms.abs() < 15.0, "first beat error {error_ms:.2} ms");
    assert_eq!(analysis.columns, 1_600);
    assert_eq!(analysis.bands[0].len(), 1_600);
}
