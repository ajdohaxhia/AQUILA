// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA
//! Sources: see the crate docs (`src/lib.rs`) and `find.rs` (Glasberg and Moore, 1990; Moore, 2012;
//! Zwicker and Fastl, 1990; Allen and Rabiner, 1977; Bristow-Johnson, 2005).

//! Measured proofs for `os-clash`.
//!
//! Every test builds its own signals (a synthetic kick with an attack and a tail, a bass with a fundamental
//! and harmonics, single tones, deterministic noise and chords), measures frequency, band, time and `much`
//! from the public API, and states the number it expects. A test that cannot fail would prove nothing, so
//! each one also checks the opposite case where that makes sense (a far octave or a gap in time must give
//! no clash, a cut must leave the other band alone) and prints the measured values so they can be read
//! with `--nocapture`.

use std::f64::consts::PI;
use std::time::Instant;

use crate::{apply, bands, ease, eased, erb_bandwidth, erb_number, find, only, Clash, Move, FLOOR_DB, MASK_DB};

const TAU: f64 = std::f64::consts::TAU;

/// Number of samples for `secs` seconds at `rate`.
fn samples(rate: u32, secs: f64) -> usize {
    (rate as f64 * secs).round() as usize
}

/// Adds a note: a sum of harmonics `(multiple, gain)` with a raised-cosine attack and release.
///
/// Signal amplitudes are chosen so the sum stays below full scale; the envelope is zero at both ends, so
/// notes never click.
fn add_note(
    out: &mut [f32],
    rate: u32,
    at: f64,
    dur: f64,
    hz: f64,
    amp: f32,
    attack: f64,
    release: f64,
    harmonics: &[(f64, f32)],
) {
    let sr = rate as f64;
    let i0 = (at * sr).round() as usize;
    let n = (dur * sr).round() as usize;
    let attack = attack.min(dur * 0.45).max(1e-4);
    let release = release.min(dur * 0.45).max(1e-4);
    for i in 0..n {
        let idx = i0 + i;
        if idx >= out.len() {
            break;
        }
        let t = i as f64 / sr;
        let env = if t < attack {
            0.5 - 0.5 * (PI * t / attack).cos()
        } else if t > dur - release {
            0.5 - 0.5 * (PI * (dur - t) / release).cos()
        } else {
            1.0
        };
        let mut s = 0.0f64;
        for &(m, g) in harmonics {
            s += g as f64 * (TAU * hz * m * t).sin();
        }
        out[idx] += (amp as f64 * env * s) as f32;
    }
}

/// A synthetic kick: a sine that drops from 1.5 times the note to the note in about 18 ms, with a 3 ms
/// linear attack and an exponential tail (`decay` is the time to fall by 1/e; the tail runs for 8 of
/// them, down to -70 dB).
fn add_kick(out: &mut [f32], rate: u32, at: f64, note: f64, amp: f32, decay: f64) {
    let sr = rate as f64;
    let i0 = (at * sr).round() as usize;
    let n = ((decay * 8.0 * sr).round() as usize).max(1);
    let mut phase = 0.0f64;
    for i in 0..n {
        let idx = i0 + i;
        if idx >= out.len() {
            break;
        }
        let t = i as f64 / sr;
        let f = note * (1.0 + 0.5 * (-t / 0.018).exp());
        phase += TAU * f / sr;
        let attack = (t / 0.003).min(1.0);
        let env = attack * (-t / decay).exp();
        out[idx] += (amp as f64 * env * phase.sin()) as f32;
    }
}

/// Deterministic noise (linear congruential generator, uniform in -amp..amp) on a stretch of `out`.
fn add_noise(out: &mut [f32], rate: u32, at: f64, dur: f64, amp: f32, seed: u32) {
    let sr = rate as f64;
    let i0 = (at * sr).round() as usize;
    let n = (dur * sr).round() as usize;
    let mut state = seed.wrapping_mul(2_654_435_761).wrapping_add(1);
    for i in 0..n {
        let idx = i0 + i;
        if idx >= out.len() {
            break;
        }
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let v = ((state >> 8) as f64 / 16_777_216.0) * 2.0 - 1.0;
        out[idx] += (amp as f64 * v) as f32;
    }
}

/// Sum of two slices over their common length.
fn mix(a: &[f32], b: &[f32]) -> Vec<f32> {
    a.iter().zip(b).map(|(&x, &y)| x + y).collect()
}

/// Sum of squares (energy) of a slice, ignoring non-finite values.
fn energy(x: &[f32]) -> f64 {
    x.iter()
        .map(|&v| {
            let v = if v.is_finite() { v as f64 } else { 0.0 };
            v * v
        })
        .sum()
}

/// Squared amplitude of the component at `hz` in `x`, by correlation with a sine and cosine:
/// `x(t) = A sin(2 pi hz t + p)` gives about `A^2`.
fn tone_power(x: &[f32], rate: u32, hz: f64) -> f64 {
    if x.is_empty() {
        return 0.0;
    }
    let w = TAU * hz / rate as f64;
    let (mut s, mut c) = (0.0f64, 0.0f64);
    for (i, &v) in x.iter().enumerate() {
        let v = if v.is_finite() { v as f64 } else { 0.0 };
        let (sn, cs) = (w * i as f64).sin_cos();
        s += v * sn;
        c += v * cs;
    }
    let n = x.len() as f64;
    let a = 2.0 * s / n;
    let b = 2.0 * c / n;
    a * a + b * b
}

/// Total `much` of the clashes that overlap `region` in time and frequency.
fn overlap_much(clashes: &[Clash], region: &Clash) -> f64 {
    clashes
        .iter()
        .filter(|c| c.from < region.to && c.to > region.from && c.low_hz < region.high_hz && c.high_hz > region.low_hz)
        .map(|c| c.much as f64)
        .sum()
}

/// Total `much` of the clashes whose time overlaps `region` (any band).
fn time_much(clashes: &[Clash], region: &Clash) -> f64 {
    clashes.iter().filter(|c| c.from < region.to && c.to > region.from).map(|c| c.much as f64).sum()
}

/// Ratio `a / b` in the log domain, for tolerances written in octaves.
fn octaves(found: f64, want: f64) -> f64 {
    (found / want).log2().abs()
}

fn assert_sane(clashes: &[Clash]) {
    for c in clashes {
        assert!(c.from.is_finite() && c.to.is_finite() && c.to > c.from, "bad time: {c:?}");
        assert!(c.low_hz.is_finite() && c.high_hz.is_finite(), "bad band: {c:?}");
        assert!(c.low_hz > 0.0 && c.high_hz > c.low_hz, "bad band: {c:?}");
        assert!(c.much.is_finite() && c.much > 0.0, "bad much: {c:?}");
        let ratio = (c.high_hz as f64) / (c.low_hz as f64);
        assert!((ratio - 2f64.powf(1.0 / 3.0)).abs() < 1e-3, "not a third-octave band: {c:?}");
    }
}

// ---------------------------------------------------------------------------------------------------
// ERB bands
// ---------------------------------------------------------------------------------------------------

#[test]
fn erb_bands_follow_glasberg_and_moore() {
    // ERB(1000 Hz) = 24.7 * (4.37 + 1) = 132.6 Hz.
    assert!((erb_bandwidth(1000.0) - 132.6).abs() < 0.05);
    assert!((erb_bandwidth(0.0) - 24.7).abs() < 1e-9);
    // Between 1 and 2 kHz there are about 5.5 ERBs.
    let octave = erb_number(2000.0) - erb_number(1000.0);
    assert!((octave - 5.54).abs() < 0.05, "ERB number difference over an octave at 1 kHz: {octave}");

    let b48 = bands(48_000);
    assert!(b48.len() >= 35, "too few bands: {}", b48.len());
    assert_eq!(bands(44_100).len(), b48.len());
    assert_eq!(bands(96_000).len(), b48.len());
    assert_eq!(bands(192_000).len(), b48.len());
    // Band 2: one ERB centred on 54.9 Hz, from 40.1 to 70.6 Hz.
    let b2 = b48[1];
    assert!((b2.low_hz - 40.06).abs() < 0.1, "band 2 low: {}", b2.low_hz);
    assert!((b2.high_hz - 70.63).abs() < 0.1, "band 2 high: {}", b2.high_hz);
    assert!((b2.center_hz - 54.90).abs() < 0.1, "band 2 centre: {}", b2.center_hz);
    // Every band is one ERB wide at its centre (within rounding of the ERB formula).
    for b in &b48 {
        let width = (b.high_hz - b.low_hz) as f64;
        let erb = erb_bandwidth(b.center_hz as f64);
        assert!((width / erb - 1.0).abs() < 0.02, "band {b:?}: width {width} vs ERB {erb}");
    }
    // The bands are contiguous and cover about 13 Hz to 19.6 kHz.
    for pair in b48.windows(2) {
        assert!((pair[0].high_hz - pair[1].low_hz).abs() < 0.05, "gap between {:?} and {:?}", pair[0], pair[1]);
    }
    assert!(b48.first().unwrap().low_hz < 14.0);
    assert!(b48.last().unwrap().high_hz > 19_000.0 && b48.last().unwrap().high_hz < 20_000.0);
    println!(
        "ERB bands: {} bands, band 2 = {:.1}..{:.1} Hz (centre {:.1}), top {:.0} Hz",
        b48.len(),
        b2.low_hz,
        b2.high_hz,
        b2.center_hz,
        b48.last().unwrap().high_hz
    );
}

// ---------------------------------------------------------------------------------------------------
// Same note: kick and bass
// ---------------------------------------------------------------------------------------------------

fn kick_and_bass_pair(
    rate: u32,
    note: f64,
    onset: f64,
    secs: f64,
    kick_amp: f32,
    bass_amp: f32,
) -> (Vec<f32>, Vec<f32>) {
    let len = samples(rate, secs);
    let mut kick = vec![0.0f32; len];
    let mut bass = vec![0.0f32; len];
    add_kick(&mut kick, rate, onset, note, kick_amp, 0.09);
    add_note(
        &mut bass,
        rate,
        onset,
        0.50,
        note,
        bass_amp,
        0.008,
        0.03,
        &[(1.0, 1.0), (2.0, 0.30), (3.0, 0.16), (4.0, 0.08)],
    );
    (kick, bass)
}

#[test]
fn kick_and_bass_on_the_same_note_clash_within_a_third_octave_and_20_ms() {
    let note = 55.0f64;
    let onset = 0.5f64;
    for &rate in &[44_100u32, 48_000, 96_000, 192_000] {
        let (kick, bass) = kick_and_bass_pair(rate, note, onset, 1.3, 0.80, 0.35);
        let clashes = find(&kick, &bass, rate);
        assert_sane(&clashes);
        assert!(!clashes.is_empty(), "rate {rate}: no clash found between kick and bass on {note} Hz");
        let top = clashes[0];
        let centre = top.center_hz() as f64;
        let off_oct = octaves(centre, note);
        assert!(
            off_oct <= 1.0 / 3.0,
            "rate {rate}: clash centre {centre:.1} Hz is {off_oct:.3} octaves from {note} Hz (band {:.1}..{:.1})",
            top.low_hz,
            top.high_hz
        );
        assert!(
            top.low_hz as f64 <= note && note <= top.high_hz as f64,
            "rate {rate}: note {note} Hz is not inside the reported band {:.1}..{:.1}",
            top.low_hz,
            top.high_hz
        );
        let from_err_ms = (top.from - onset) * 1000.0;
        assert!(from_err_ms.abs() <= 20.0, "rate {rate}: from is {from_err_ms:+.1} ms from the onset");
        assert!(top.to > onset + 0.10, "rate {rate}: clash ends too soon: from {:.3} to {:.3}", top.from, top.to);
        // The band-passed envelope decides the edges: no more than one analysis hop past the note.
        assert!(top.to < onset + 0.50, "rate {rate}: clash runs past the notes: to {:.3}", top.to);
        // The kick alone and the bass alone must not clash: both parts are needed.
        assert!(find(&kick, &vec![0.0f32; kick.len()], rate).is_empty(), "rate {rate}: kick alone clashed");
        assert!(find(&vec![0.0f32; bass.len()], &bass, rate).is_empty(), "rate {rate}: bass alone clashed");
        println!(
            "same note {note} Hz, {rate} Hz: clash {:.3}..{:.3} s (onset error {:+.1} ms), band {:.1}..{:.1} Hz \
             (centre {:.1}, {:.2} oct off), much {:.4}",
            top.from, top.to, from_err_ms, top.low_hz, top.high_hz, centre, off_oct, top.much
        );
    }
}

#[test]
fn other_notes_are_located_too() {
    let rate = 48_000u32;
    let onset = 0.4f64;
    for &note in &[60.0f64, 80.0, 110.0, 220.0, 440.0] {
        let (kick, bass) = kick_and_bass_pair(rate, note, onset, 1.2, 0.75, 0.35);
        let clashes = find(&kick, &bass, rate);
        assert_sane(&clashes);
        assert!(!clashes.is_empty(), "note {note}: no clash");
        let top = clashes[0];
        let centre = top.center_hz() as f64;
        let off_oct = octaves(centre, note);
        assert!(off_oct <= 1.0 / 3.0, "note {note}: centre {centre:.1} Hz is {off_oct:.3} oct off");
        assert!(
            top.low_hz as f64 <= note && note <= top.high_hz as f64,
            "note {note}: not inside {:.1}..{:.1}",
            top.low_hz,
            top.high_hz
        );
        let from_err_ms = (top.from - onset) * 1000.0;
        assert!(from_err_ms.abs() <= 20.0, "note {note}: from is {from_err_ms:+.1} ms from onset");
        println!(
            "note {note:>6.1} Hz: clash {:.3}..{:.3} s ({:+.1} ms), band {:.1}..{:.1} Hz (centre {:.1}), much {:.4}",
            top.from, top.to, from_err_ms, top.low_hz, top.high_hz, centre, top.much
        );
    }
}

// ---------------------------------------------------------------------------------------------------
// Far octaves and separated cases: nothing
// ---------------------------------------------------------------------------------------------------

#[test]
fn far_octaves_do_not_clash() {
    for &rate in &[44_100u32, 48_000] {
        let len = samples(rate, 1.2);
        for &bass_note in &[220.0f64, 440.0, 880.0] {
            let mut kick = vec![0.0f32; len];
            let mut bass = vec![0.0f32; len];
            add_kick(&mut kick, rate, 0.5, 55.0, 0.80, 0.09);
            add_note(&mut bass, rate, 0.5, 0.5, bass_note, 0.40, 0.008, 0.03, &[(1.0, 1.0), (2.0, 0.30), (3.0, 0.15)]);
            let clashes = find(&kick, &bass, rate);
            assert_sane(&clashes);
            assert!(clashes.is_empty(), "rate {rate}: kick 55 Hz and bass {bass_note} Hz gave {clashes:?}");
            // Control: the same kick and a bass on the same 55 Hz note must be found, so this silence
            // is not a broken analysis.
            let mut same = vec![0.0f32; len];
            add_note(&mut same, rate, 0.5, 0.5, 55.0, 0.40, 0.008, 0.03, &[(1.0, 1.0), (2.0, 0.30), (3.0, 0.15)]);
            assert!(!find(&kick, &same, rate).is_empty(), "rate {rate}: control at 55 Hz was not found");
        }
        println!(
            "far octaves at {rate} Hz: 55 Hz kick against 220, 440 and 880 Hz bass gave 0 clashes (control 55 Hz found)"
        );
    }
}

#[test]
fn separate_times_and_unrelated_notes_do_not_clash() {
    let rate = 48_000u32;
    let len = samples(rate, 1.8);

    // The kick sounds at 0.2 s and has died away before the bass note at 1.1 s.
    let mut kick = vec![0.0f32; len];
    let mut bass = vec![0.0f32; len];
    add_kick(&mut kick, rate, 0.2, 55.0, 0.8, 0.09);
    add_note(&mut bass, rate, 1.1, 0.4, 55.0, 0.35, 0.008, 0.03, &[(1.0, 1.0), (2.0, 0.30)]);
    let clashes = find(&kick, &bass, rate);
    assert!(clashes.is_empty(), "kick at 0.2 s and bass at 1.1 s clashed: {clashes:?}");

    // Control: move the bass under the kick; the same pair now clashes.
    let mut near = vec![0.0f32; len];
    add_note(&mut near, rate, 0.25, 0.4, 55.0, 0.35, 0.008, 0.03, &[(1.0, 1.0), (2.0, 0.30)]);
    assert!(!find(&kick, &near, rate).is_empty(), "control with the bass under the kick found nothing");

    // Different notes at the same moment: 55 Hz kick against a 300 Hz bass, no shared ERB band.
    let mut other = vec![0.0f32; len];
    add_note(&mut other, rate, 0.2, 0.5, 300.0, 0.4, 0.008, 0.03, &[(1.0, 1.0), (2.0, 0.30)]);
    let none = find(&kick, &other, rate);
    assert!(none.is_empty(), "55 Hz kick and 300 Hz bass clashed: {none:?}");
    println!("separated in time: 0 clashes (control found); 55 Hz against 300 Hz: 0 clashes");
}

// ---------------------------------------------------------------------------------------------------
// Easing
// ---------------------------------------------------------------------------------------------------

#[test]
fn easing_fully_halves_the_collision_and_keeps_the_rest() {
    let rate = 48_000u32;
    let onset = 0.5f64;
    // (kick, bass) amplitudes: kick louder, bass louder, equal. The clash must be eased whichever part is
    // the louder one and whichever order the two tracks are passed in.
    for &(kick_amp, bass_amp) in &[(0.80f32, 0.35f32), (0.35, 0.80), (0.5, 0.5)] {
        let (kick, bass) = kick_and_bass_pair(rate, 55.0, onset, 1.3, kick_amp, bass_amp);
        let before = find(&kick, &bass, rate);
        assert!(!before.is_empty());
        let clash = before[0];
        let moves = ease(&clash, 1.0);
        assert!(!moves.is_empty(), "ease(1.0) gave no moves");
        assert!(moves.iter().any(|m| m.track == 0) && moves.iter().any(|m| m.track == 1), "ease must move both tracks");
        for m in &moves {
            assert!((m.db - 6.0).abs() < 1e-5, "move at amount 1 must be 6 dB: {m:?}");
            assert!(m.db > 0.0 && m.db <= 6.0);
            assert!(m.track <= 1);
            assert!(
                (m.at as f64 - clash.from).abs() <= 1e-9 || (m.at >= clash.from - 1e-9 && m.at <= clash.to + 1e-9),
                "{m:?}"
            );
            assert!(
                (m.hz - clash.center_hz()).abs() < 0.01,
                "bell centre {:.1} vs clash centre {:.1}",
                m.hz,
                clash.center_hz()
            );
            assert!((m.q - crate::EASE_Q).abs() < 1e-6, "bell Q should be EASE_Q: {}", m.q);
        }
        assert!(ease(&clash, 0.0).is_empty(), "amount 0 must give no moves");
        let half = ease(&clash, 0.5);
        assert!(!half.is_empty() && half.iter().all(|m| (m.db - 3.0).abs() < 1e-5), "amount 0.5 must be 3 dB");
        assert_eq!(ease(&clash, 2.0), moves, "amount above 1 must clamp to 1");

        let (eased_kick, eased_bass) = apply(&kick, &bass, &moves, rate);
        // Outside the move windows the samples are untouched, bit for bit.
        let touched_from = ((clash.from - 0.061) * rate as f64).max(0.0) as usize;
        let touched_to = ((clash.to + 0.061) * rate as f64).min(kick.len() as f64) as usize;
        assert!(eased_kick[..touched_from].iter().zip(&kick[..touched_from]).all(|(x, y)| x == y));
        assert!(eased_kick[touched_to..].iter().zip(&kick[touched_to..]).all(|(x, y)| x == y));
        assert!(eased_bass[..touched_from].iter().zip(&bass[..touched_from]).all(|(x, y)| x == y));
        assert!(eased_bass[touched_to..].iter().zip(&bass[touched_to..]).all(|(x, y)| x == y));

        let after = find(&eased_kick, &eased_bass, rate);
        assert_sane(&after);
        assert!(!after.is_empty(), "after easing the clash should still be measurable, not invented");
        let top_after = after[0];
        // The collision energy left in the same stretch of time must be at most half; the worst single
        // remaining clash must also be at most about half. After the cut the strongest colliding band can
        // move to the neighbour where the kick glides (for a weak kick under a loud bass), so the centre
        // is not required to stay put, but the total in time is.
        let much_after = time_much(&after, &clash);
        let ratio = much_after / clash.much as f64;
        assert!(
            ratio <= 0.5,
            "kick {kick_amp} / bass {bass_amp}: much went from {:.5} to {:.5} (ratio {ratio:.3}), not at least halved",
            clash.much,
            much_after
        );
        assert!(
            top_after.much as f64 <= 0.55 * clash.much as f64,
            "kick {kick_amp} / bass {bass_amp}: worst remaining clash {:.5} is too close to the old {:.5}",
            top_after.much,
            clash.much
        );
        println!(
            "ease(1.0) kick {kick_amp:.2} / bass {bass_amp:.2}: much {:.5} -> {:.5} (ratio {ratio:.3}); worst remaining {:.5} at {:.1} Hz; {} moves; band {:.1}..{:.1} Hz; time {:.3}..{:.3} s",
            clash.much,
            much_after,
            top_after.much,
            top_after.center_hz(),
            moves.len(),
            clash.low_hz,
            clash.high_hz,
            clash.from,
            clash.to
        );

        // Half the amount takes about half the power out per track: less reduction than the full amount.
        let (half_kick, half_bass) = apply(&kick, &bass, &half, rate);
        let after_half = time_much(&find(&half_kick, &half_bass, rate), &clash);
        let ratio_half = after_half / clash.much as f64;
        assert!(ratio_half < 0.85, "amount 0.5 left {ratio_half:.3} of the collision (expected about 0.5)");
        assert!(
            after_half > much_after,
            "amount 0.5 ({after_half:.5}) should leave more than amount 1 ({much_after:.5})"
        );

        // The reverse order (bass first, kick second) must ease just as well.
        let before_swapped = find(&bass, &kick, rate);
        assert!(!before_swapped.is_empty());
        let swapped = before_swapped[0];
        let (sb, sk) = eased(&bass, &kick, &swapped, 1.0, rate);
        let after_swapped = time_much(&find(&sb, &sk, rate), &swapped);
        assert!(
            after_swapped <= 0.5 * swapped.much as f64,
            "swapped order: much {:.5} -> {:.5}",
            swapped.much,
            after_swapped
        );
    }
}

#[test]
fn apply_lowers_one_band_of_the_chosen_track_only() {
    let rate = 48_000u32;
    let len = samples(rate, 1.2);
    let mut a = vec![0.0f32; len];
    let mut b = vec![0.0f32; len];
    // A 55 Hz tone and an 880 Hz tone on track 0; track 1 has another 55 Hz tone.
    add_note(&mut a, rate, 0.3, 0.6, 55.0, 0.40, 0.01, 0.03, &[(1.0, 1.0)]);
    add_note(&mut a, rate, 0.3, 0.6, 880.0, 0.40, 0.01, 0.03, &[(1.0, 1.0)]);
    add_note(&mut b, rate, 0.3, 0.6, 55.0, 0.30, 0.01, 0.03, &[(1.0, 1.0)]);
    let moves = [Move { at: 0.6, hz: 55.0, q: 4.32, db: 6.0, track: 0 }];
    let (ea, eb) = apply(&a, &b, &moves, rate);
    assert_eq!(ea.len(), len);
    assert!(eb.iter().zip(&b).all(|(x, y)| x == y), "track 1 must not change when only track 0 is moved");
    // Inside the open window (0.6 +/- 0.01 s the envelope is above 0.97): 55 Hz down by about 6 dB, 880 Hz
    // untouched.
    let i0 = samples(rate, 0.59);
    let i1 = samples(rate, 0.61);
    let p55_before = tone_power(&a[i0..i1], rate, 55.0);
    let p55_after = tone_power(&ea[i0..i1], rate, 55.0);
    let p880_before = tone_power(&a[i0..i1], rate, 880.0);
    let p880_after = tone_power(&ea[i0..i1], rate, 880.0);
    let cut_db = 10.0 * (p55_before / p55_after).log10();
    let other_db = 10.0 * (p880_before / p880_after).log10();
    assert!((cut_db - 6.0).abs() < 0.8, "55 Hz was cut by {cut_db:.2} dB, expected 6");
    assert!(other_db.abs() < 0.2, "880 Hz changed by {other_db:.2} dB, expected 0");
    // A second, louder 55 Hz part in track 1 stays as it was, so the cut is per track.
    assert!(eb.iter().zip(&b).all(|(x, y)| x == y));
    println!("apply one move: 55 Hz cut {cut_db:.2} dB, 880 Hz changed {other_db:+.2} dB, track 1 untouched");
}

// ---------------------------------------------------------------------------------------------------
// Ordering by much
// ---------------------------------------------------------------------------------------------------

#[test]
fn clashes_are_ordered_by_much_worst_first() {
    let rate = 48_000u32;
    let len = samples(rate, 1.8);

    // A loud, long clash at 80 Hz and a quiet, short one at 440 Hz.
    let build = |loud_80: f32, quiet_440: f32| -> (Vec<f32>, Vec<f32>) {
        let mut a = vec![0.0f32; len];
        let mut b = vec![0.0f32; len];
        add_kick(&mut a, rate, 0.7, 80.0, loud_80, 0.12);
        add_note(&mut b, rate, 0.7, 0.6, 80.0, loud_80 * 0.7, 0.008, 0.03, &[(1.0, 1.0), (2.0, 0.25)]);
        add_note(&mut a, rate, 0.2, 0.12, 440.0, quiet_440, 0.005, 0.02, &[(1.0, 1.0)]);
        add_note(&mut b, rate, 0.2, 0.12, 440.0, quiet_440 * 0.85, 0.005, 0.02, &[(1.0, 1.0)]);
        (a, b)
    };

    let (a, b) = build(0.7, 0.07);
    let clashes = find(&a, &b, rate);
    assert_sane(&clashes);
    assert!(clashes.len() >= 2, "expected at least two clashes, got {}", clashes.len());
    assert!(clashes.windows(2).all(|w| w[0].much >= w[1].much), "clashes are not sorted by much: {clashes:?}");
    let top = clashes[0];
    let low = clashes.iter().find(|c| octaves(c.center_hz() as f64, 440.0) <= 1.0 / 3.0).copied();
    assert!(octaves(top.center_hz() as f64, 80.0) <= 1.0 / 3.0, "worst clash is not at 80 Hz: {top:?}");
    let low = low.expect("no clash around 440 Hz");
    assert!(top.much > 5.0 * low.much, "80 Hz clash ({}) should be much bigger than 440 Hz ({})", top.much, low.much);
    println!(
        "ordering: worst at {:.1} Hz much {:.5} ({:.2}..{:.2} s), second at {:.1} Hz much {:.5} ({} clashes)",
        top.center_hz(),
        top.much,
        top.from,
        top.to,
        low.center_hz(),
        low.much,
        clashes.len()
    );

    // Make the 440 Hz pair the loud, long one and the 80 Hz pair the quiet, short one: the order swaps.
    let mut a2 = vec![0.0f32; len];
    let mut b2 = vec![0.0f32; len];
    add_note(&mut a2, rate, 0.2, 0.6, 440.0, 0.7, 0.008, 0.03, &[(1.0, 1.0), (2.0, 0.25)]);
    add_note(&mut b2, rate, 0.2, 0.6, 440.0, 0.5, 0.008, 0.03, &[(1.0, 1.0), (2.0, 0.25)]);
    add_note(&mut a2, rate, 0.7, 0.10, 80.0, 0.06, 0.005, 0.02, &[(1.0, 1.0)]);
    add_note(&mut b2, rate, 0.7, 0.10, 80.0, 0.05, 0.005, 0.02, &[(1.0, 1.0)]);
    let swapped = find(&a2, &b2, rate);
    assert_sane(&swapped);
    assert!(swapped.len() >= 2);
    assert!(swapped.windows(2).all(|w| w[0].much >= w[1].much));
    assert!(
        octaves(swapped[0].center_hz() as f64, 440.0) <= 1.0 / 3.0,
        "worst clash should now be at 440 Hz: {:?}",
        swapped[0]
    );
    println!("ordering after swap: worst at {:.1} Hz much {:.5}", swapped[0].center_hz(), swapped[0].much);
}

// ---------------------------------------------------------------------------------------------------
// only: hear just that piece
// ---------------------------------------------------------------------------------------------------

#[test]
fn only_keeps_the_clash_band_and_time_and_rejects_the_rest() {
    let rate = 48_000u32;
    let len = samples(rate, 2.0);
    let mut a = vec![0.0f32; len];
    let mut b = vec![0.0f32; len];
    // The clash: a 55 Hz kick and a 55 Hz bass with harmonics, from 0.5 s.
    add_kick(&mut a, rate, 0.5, 55.0, 0.80, 0.09);
    add_note(&mut b, rate, 0.5, 0.5, 55.0, 0.35, 0.008, 0.03, &[(1.0, 1.0), (2.0, 0.30), (3.0, 0.16), (4.0, 0.08)]);
    // A loud 880 Hz tone on track 0 only: no clash there, and it must not leak into the piece.
    add_note(&mut a, rate, 0.5, 0.5, 880.0, 0.30, 0.01, 0.03, &[(1.0, 1.0)]);
    // A loud 55 Hz tone on track 0 only at 1.4 s: outside the clash time, must not be heard.
    add_note(&mut a, rate, 1.4, 0.4, 55.0, 0.50, 0.01, 0.03, &[(1.0, 1.0)]);

    let clashes = find(&a, &b, rate);
    assert_sane(&clashes);
    assert!(!clashes.is_empty());
    let clash = clashes[0];
    assert!(octaves(clash.center_hz() as f64, 55.0) <= 1.0 / 3.0, "top clash not at 55 Hz: {clash:?}");

    let out = only(&a, &b, &clash, rate);
    assert_eq!(out.len(), len);
    let i0 = ((clash.from * rate as f64).round() as usize).min(len);
    let i1 = ((clash.to * rate as f64).round() as usize).min(len);
    assert!(i1 > i0 + samples(rate, 0.08), "the clash piece is too short: {:.3}..{:.3}", clash.from, clash.to);
    // Time: exactly zero outside the reported piece.
    assert!(out[..i0].iter().all(|&v| v == 0.0), "sound before the clash time");
    assert!(out[i1..].iter().all(|&v| v == 0.0), "sound after the clash time");
    let out_energy = energy(&out);
    assert!(out_energy > 0.0, "only returned silence");
    let inside_energy = energy(&out[i0..i1]);
    let time_share = inside_energy / out_energy;
    assert!(time_share > 0.999, "energy inside the clash time is only {time_share:.4} of the output");

    // Frequency: the 55 Hz component of the piece is kept, the 880 Hz tone is pushed down.
    let mixed = mix(&a, &b);
    let t55_in = tone_power(&mixed[i0..i1], rate, 55.0);
    let t55_out = tone_power(&out[i0..i1], rate, 55.0);
    let keep_55 = t55_out / t55_in;
    assert!(keep_55 > 0.5, "the 55 Hz piece lost too much: kept {keep_55:.3} of its power");
    // The piece is the 55 Hz kick plus the bass fundamental: compare its level with a reference built
    // from just those two parts. It must not be missing and not be louder.
    let mut ref_a = vec![0.0f32; len];
    let mut ref_b = vec![0.0f32; len];
    add_kick(&mut ref_a, rate, 0.5, 55.0, 0.80, 0.09);
    add_note(&mut ref_b, rate, 0.5, 0.5, 55.0, 0.35, 0.008, 0.03, &[(1.0, 1.0)]);
    let reference = mix(&ref_a, &ref_b);
    let e_out = energy(&out[i0..i1]);
    let e_ref = energy(&reference[i0..i1]);
    let level_ratio = (e_out / e_ref).sqrt();
    assert!((0.75..=1.10).contains(&level_ratio), "only level vs the 55 Hz reference: {level_ratio:.3}");
    // Rejection of the 880 Hz tone, the bass harmonics (110 Hz and up) and of the late 55 Hz tone.
    let t110_in = tone_power(&mixed[i0..i1], rate, 110.0);
    let t110_out = tone_power(&out[i0..i1], rate, 110.0);
    let reject_110_db = 10.0 * (t110_out / t110_in).max(1e-30).log10();
    assert!(reject_110_db < -20.0, "110 Hz harmonic was only pushed down by {reject_110_db:.1} dB");
    let t880_in = tone_power(&mixed[i0..i1], rate, 880.0);
    let t880_out = tone_power(&out[i0..i1], rate, 880.0);
    let reject_880_db = 10.0 * (t880_out / t880_in).max(1e-30).log10();
    assert!(reject_880_db < -20.0, "880 Hz was only pushed down by {reject_880_db:.1} dB");
    let late = samples(rate, 1.4);
    assert!(out[late..].iter().all(|&v| v == 0.0), "the late 55 Hz tone outside the clash time is audible");

    // A clash with an empty or broken time range gives silence, not a panic.
    let broken = Clash { from: 0.8, to: 0.2, ..clash };
    assert!(only(&a, &b, &broken, rate).iter().all(|&v| v == 0.0));
    let bad_band = Clash { low_hz: 300.0, high_hz: 200.0, ..clash };
    assert!(only(&a, &b, &bad_band, rate).iter().all(|&v| v == 0.0));
    // Different lengths: the output is as long as the shorter track.
    assert_eq!(only(&a[..len / 2], &b, &clash, rate).len(), len / 2);

    println!(
        "only: time share {:.4}, 55 Hz kept {:.2}, level vs 55 Hz reference {:.2}, 110 Hz rejected by {:.1} dB, 880 Hz rejected by {:.1} dB",
        time_share, keep_55, level_ratio, reject_110_db, reject_880_db
    );
}

// ---------------------------------------------------------------------------------------------------
// Chords and noise
// ---------------------------------------------------------------------------------------------------

#[test]
fn chords_and_noise_clash_and_ease() {
    let rate = 48_000u32;
    let len = samples(rate, 1.2);
    let mut a = vec![0.0f32; len];
    let mut b = vec![0.0f32; len];
    // Two chords sharing the low note 130.81 Hz (C3); different upper notes.
    add_note(&mut a, rate, 0.3, 0.6, 130.81, 0.35, 0.01, 0.04, &[(1.0, 1.0), (2.0, 0.30), (3.0, 0.12)]);
    add_note(&mut a, rate, 0.3, 0.6, 164.81, 0.15, 0.01, 0.04, &[(1.0, 1.0)]);
    add_note(&mut b, rate, 0.3, 0.6, 130.81, 0.25, 0.01, 0.04, &[(1.0, 1.0), (2.0, 0.20)]);
    add_note(&mut b, rate, 0.3, 0.6, 196.00, 0.15, 0.01, 0.04, &[(1.0, 1.0)]);
    // Deterministic noise on both tracks at about -35 dBFS: many quiet collisions above the low notes.
    add_noise(&mut a, rate, 0.0, 1.2, 0.035, 7);
    add_noise(&mut b, rate, 0.0, 1.2, 0.035, 99);

    let clashes = find(&a, &b, rate);
    assert_sane(&clashes);
    assert!(clashes.len() >= 2, "chords plus noise should give several regions, got {}", clashes.len());
    assert!(clashes.windows(2).all(|w| w[0].much >= w[1].much), "not sorted by much");
    let top = clashes[0];
    let centre = top.center_hz() as f64;
    assert!(octaves(centre, 130.81) <= 1.0 / 3.0, "worst clash {centre:.1} Hz is not the shared C3: {clashes:?}");
    assert!(top.from <= 0.32 && top.to >= 0.85, "C3 clash time {:.3}..{:.3} should cover the chord", top.from, top.to);

    let moves = ease(&top, 1.0);
    let (ea, eb) = eased(&a, &b, &top, 1.0, rate);
    let after = find(&ea, &eb, rate);
    assert_sane(&after);
    let after_much = overlap_much(&after, &top);
    let ratio = after_much / top.much as f64;
    assert!(ratio <= 0.5, "C3 clash: much {:.5} -> {:.5} (ratio {ratio:.3})", top.much, after_much);
    println!(
        "chords + noise: {} clashes; worst {:.1} Hz, {:.3}..{:.3} s, much {:.5}; after ease(1.0) {:.5} (ratio {:.3}), {} moves",
        clashes.len(),
        centre,
        top.from,
        top.to,
        top.much,
        after_much,
        ratio,
        moves.len()
    );
}

// ---------------------------------------------------------------------------------------------------
// Speed: three minutes in under three seconds
// ---------------------------------------------------------------------------------------------------

/// Three minutes of a bass line with a kick every half second, at `rate`: 360 clean collisions.
fn three_minute_tracks(rate: u32) -> (Vec<f32>, Vec<f32>) {
    let block = samples(rate, 0.5);
    let total = block * 360;
    let mut bass = vec![0.0f32; total];
    let mut pattern = vec![0.0f32; block];
    add_note(
        &mut pattern,
        rate,
        0.0,
        0.5,
        55.0,
        0.35,
        0.008,
        0.03,
        &[(1.0, 1.0), (2.0, 0.30), (3.0, 0.16), (4.0, 0.08)],
    );
    for start in (0..total).step_by(block) {
        let end = (start + block).min(total);
        bass[start..end].copy_from_slice(&pattern[..end - start]);
    }
    let mut kick = vec![0.0f32; total];
    for k in 0..360 {
        add_kick(&mut kick, rate, k as f64 * 0.5, 55.0, 0.80, 0.09);
    }
    (kick, bass)
}

#[test]
fn three_minutes_are_analysed_in_under_three_seconds() {
    let rate = 48_000u32;
    let (kick, bass) = three_minute_tracks(rate);
    assert_eq!(kick.len(), 3 * 60 * rate as usize);
    let start = Instant::now();
    let clashes = find(&kick, &bass, rate);
    let elapsed = start.elapsed().as_secs_f64();
    assert_sane(&clashes);
    assert!(clashes.len() >= 300, "the three-minute signal should give hundreds of clashes, got {}", clashes.len());
    assert!(elapsed < 3.0, "3 minutes at {rate} Hz took {elapsed:.2} s, not under 3 s ({} clashes)", clashes.len());
    println!(
        "3 minutes at {rate} Hz: {:.3} s for {} clashes ({:.1}x real time)",
        elapsed,
        clashes.len(),
        180.0 / elapsed.max(1e-9)
    );
}

#[test]
fn masking_margin_and_floor_decide_whether_two_parts_compete() {
    let rate = 48_000u32;
    let len = samples(rate, 1.2);
    // Two 55 Hz tones, the same note and band, at different level gaps. Inside the masking margin
    // (15 dB) they clash; 15 dB or more and the quieter one is simply covered, so nothing is reported.
    for &(gap_db, want) in
        &[(0.0f64, true), (6.0, true), (12.0, true), (13.5, true), (15.5, false), (20.0, false), (30.0, false)]
    {
        let mut a = vec![0.0f32; len];
        let mut b = vec![0.0f32; len];
        let low = 0.5f32;
        let high = (0.5 * 10f64.powf(-gap_db / 20.0)) as f32;
        add_note(&mut a, rate, 0.3, 0.6, 55.0, low, 0.02, 0.03, &[(1.0, 1.0)]);
        add_note(&mut b, rate, 0.3, 0.6, 55.0, high, 0.02, 0.03, &[(1.0, 1.0)]);
        let clashes = find(&a, &b, rate);
        assert_sane(&clashes);
        assert_eq!(
            !clashes.is_empty(),
            want,
            "gap {gap_db} dB: expected {} clash(es), got {clashes:?}",
            if want { "a" } else { "no" }
        );
        println!("masking margin: gap {gap_db:>4.1} dB -> {} clashes", clashes.len());
    }
    // Below the floor (-60 dBFS in a band) even two equal tones are not reported.
    let mut a = vec![0.0f32; len];
    let mut b = vec![0.0f32; len];
    add_note(&mut a, rate, 0.3, 0.6, 55.0, 0.0003, 0.02, 0.03, &[(1.0, 1.0)]);
    add_note(&mut b, rate, 0.3, 0.6, 55.0, 0.0003, 0.02, 0.03, &[(1.0, 1.0)]);
    assert!(find(&a, &b, rate).is_empty(), "tones at -70 dBFS should be below the floor");
    // A loud pair is found, so the silence above is not a broken setup.
    let mut c = vec![0.0f32; len];
    let mut d = vec![0.0f32; len];
    add_note(&mut c, rate, 0.3, 0.6, 55.0, 0.3, 0.02, 0.03, &[(1.0, 1.0)]);
    add_note(&mut d, rate, 0.3, 0.6, 55.0, 0.3, 0.02, 0.03, &[(1.0, 1.0)]);
    assert!(!find(&c, &d, rate).is_empty());
}

#[test]
fn clicky_kick_and_sharp_bass_far_apart_still_leave_no_clash() {
    // A kick with a noise click and a wide pitch sweep, a bass with a 3 ms attack and harmonics, three
    // octaves up: the two attacks splash broadband energy into the bands in between for a few tens of
    // milliseconds, which must not become a reported collision.
    let rate = 48_000u32;
    let len = samples(rate, 1.2);
    for &(kick_note, bass_note) in &[(55.0f64, 440.0f64), (60.0, 240.0), (60.0, 480.0), (100.0, 400.0)] {
        let mut kick = vec![0.0f32; len];
        let mut bass = vec![0.0f32; len];
        // A kick with a 1.5x pitch sweep and a noise click decaying in 4 ms.
        let sr = rate as f64;
        let i0 = (0.5 * sr).round() as usize;
        let n = ((0.09 * 8.0 * sr).round() as usize).max(1);
        let mut phase = 0.0f64;
        let mut state = 12345u32;
        for i in 0..n {
            let idx = i0 + i;
            if idx >= len {
                break;
            }
            let t = i as f64 / sr;
            let f = kick_note * (1.0 + 1.5 * (-t / 0.018).exp());
            phase += TAU * f / sr;
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = ((state >> 8) as f64 / 16_777_216.0) * 2.0 - 1.0;
            let env = (t / 0.003).min(1.0) * (-t / 0.09).exp();
            kick[idx] += (0.8 * env * phase.sin() + 0.4 * (-t / 0.004).exp() * noise) as f32;
        }
        add_note(&mut bass, rate, 0.5, 0.5, bass_note, 0.5, 0.003, 0.02, &[(1.0, 1.0), (2.0, 0.4), (3.0, 0.2)]);
        let clashes = find(&kick, &bass, rate);
        assert_sane(&clashes);
        assert!(clashes.is_empty(), "kick {kick_note} Hz vs bass {bass_note} Hz gave {clashes:?}");
    }
    println!("clicky kick vs sharp bass far apart: 0 clashes for 55/440, 60/240, 60/480, 100/400 Hz");
}

// ---------------------------------------------------------------------------------------------------
// Edge cases: nothing panics, everything is deterministic
// ---------------------------------------------------------------------------------------------------

#[test]
fn edge_cases_and_determinism() {
    // Empty, silent, short and odd lengths.
    assert!(find(&[], &[], 48_000).is_empty());
    assert!(find(&[0.0f32; 480], &[0.0f32; 480], 48_000).is_empty());
    let tiny = find(&[0.5f32; 10], &[0.5f32; 10], 48_000);
    assert_sane(&tiny);
    assert_sane(&find(&[0.2f32; 480], &[0.2f32; 480], 44_100));
    // A rate of zero or a very low rate gives nothing, never a panic.
    assert!(find(&[0.2f32; 480], &[0.2f32; 480], 0).is_empty());
    assert!(find(&[0.2f32; 480], &[0.2f32; 480], 1_000).is_empty());
    // Mismatched lengths compare the common part.
    let len = samples(48_000, 1.2);
    let (mut kick, mut bass) = kick_and_bass_pair(48_000, 55.0, 0.5, 1.2, 0.8, 0.35);
    let full = find(&kick, &bass, 48_000);
    assert!(!full.is_empty());
    let short = find(&kick, &bass[..len / 2], 48_000);
    assert_sane(&short);
    // Non-finite samples count as silence.
    kick[100] = f32::NAN;
    bass[200] = f32::INFINITY;
    let with_bad = find(&kick, &bass, 48_000);
    assert_sane(&with_bad);
    assert!(!with_bad.is_empty());
    // Determinism: the same input gives exactly the same clashes and the same audio.
    let (k2, b2) = kick_and_bass_pair(48_000, 55.0, 0.5, 1.2, 0.8, 0.35);
    assert_eq!(find(&k2, &b2, 48_000), find(&k2, &b2, 48_000));
    let clash = full[0];
    let moves = ease(&clash, 1.0);
    let (ea, eb) = apply(&k2, &b2, &moves, 48_000);
    let (fa, fb) = apply(&k2, &b2, &moves, 48_000);
    assert_eq!(ea, fa);
    assert_eq!(eb, fb);
    // apply with no moves returns exact copies; unknown tracks and invalid moves are skipped.
    let (ca, cb) = apply(&k2, &b2, &[], 48_000);
    assert_eq!(ca, k2);
    assert_eq!(cb, b2);
    let junk = [
        Move { at: 0.6, hz: 55.0, q: 4.32, db: 6.0, track: 9 },
        Move { at: f64::NAN, hz: 55.0, q: 4.32, db: 6.0, track: 0 },
        Move { at: 0.6, hz: 55.0, q: 4.32, db: f32::NAN, track: 0 },
    ];
    let (ja, jb) = apply(&k2, &b2, &junk, 48_000);
    assert_eq!(ja, k2);
    assert_eq!(jb, b2);
    // ease clamps and rejects silly amounts.
    assert!(ease(&clash, f32::NAN).is_empty());
    assert!(ease(&clash, -1.0).is_empty());
    assert_eq!(ease(&clash, 10.0), ease(&clash, 1.0));
    // A clash with no width or no time gives no moves.
    assert!(ease(&Clash { from: 0.6, to: 0.6, ..clash }, 1.0).is_empty());
    assert!(ease(&Clash { low_hz: 100.0, high_hz: 100.0, ..clash }, 1.0).is_empty());
    // only on empty or mismatched audio never panics.
    assert!(only(&[], &[], &clash, 48_000).is_empty());
    assert_eq!(only(&k2[..100], &b2, &clash, 48_000).len(), 100);
    // Constant values from the public constants make sense.
    assert!(MASK_DB > 8.0 && MASK_DB < 16.0);
    assert!(FLOOR_DB < -40.0);
    println!("edge cases and determinism: ok (MASK_DB = {MASK_DB} dB, FLOOR_DB = {FLOOR_DB} dBFS)");
}
