// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA
//! Sources: see the crate docs (`src/lib.rs`) and `find.rs` (Glasberg and Moore, 1990; Moore, 2012;
//! Zwicker and Fastl, 1990; Allen and Rabiner, 1977; Bristow-Johnson, 2005).

//! `misure`: prints the measured numbers for `os-clash`.
//!
//! Run from the workspace root:
//! `cargo run -p os-clash --example misure --offline -j 3`
//!
//! Every signal is generated here; nothing is read from disk. The numbers printed are the same ones the
//! tests assert.

use std::f64::consts::PI;
use std::time::Instant;

use os_clash::{apply, bands, ease, find, only, Clash};

const TAU: f64 = std::f64::consts::TAU;

fn samples(rate: u32, secs: f64) -> usize {
    (rate as f64 * secs).round() as usize
}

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

fn kick_and_bass(rate: u32, note: f64, onset: f64, secs: f64, kick_amp: f32, bass_amp: f32) -> (Vec<f32>, Vec<f32>) {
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

fn energy(x: &[f32]) -> f64 {
    x.iter().map(|&v| (v as f64) * (v as f64)).sum()
}

fn tone_power(x: &[f32], rate: u32, hz: f64) -> f64 {
    if x.is_empty() {
        return 0.0;
    }
    let w = TAU * hz / rate as f64;
    let (mut s, mut c) = (0.0f64, 0.0f64);
    for (i, &v) in x.iter().enumerate() {
        let (sn, cs) = (w * i as f64).sin_cos();
        s += v as f64 * sn;
        c += v as f64 * cs;
    }
    let n = x.len() as f64;
    let a = 2.0 * s / n;
    let b = 2.0 * c / n;
    a * a + b * b
}

fn overlap_much(clashes: &[Clash], region: &Clash) -> f64 {
    clashes
        .iter()
        .filter(|c| c.from < region.to && c.to > region.from && c.low_hz < region.high_hz && c.high_hz > region.low_hz)
        .map(|c| c.much as f64)
        .sum()
}

fn octaves(found: f64, want: f64) -> f64 {
    (found / want).log2().abs()
}

fn three_minutes(rate: u32) -> (Vec<f32>, Vec<f32>) {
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

fn main() {
    println!("os-clash: measured numbers");
    println!("==========================");

    // 1. ERB bands.
    let bs = bands(48_000);
    println!("\n1) ERB bands at 48 kHz (Glasberg & Moore 1990): {} bands", bs.len());
    for k in [1usize, 2, 3, 4, 15, 16, 31] {
        if let Some(b) = bs.get(k) {
            println!(
                "   band {:>2}: {:>8.2} .. {:>8.2} Hz  centre {:>8.2} Hz  (ERB at centre {:.1} Hz)",
                k + 1,
                b.low_hz,
                b.high_hz,
                b.center_hz,
                os_clash::erb_bandwidth(b.center_hz as f64)
            );
        }
    }

    // 2. Kick and bass on the same note, at every rate.
    println!("\n2) kick + bass on the same note (55 Hz, onset 0.500 s): clash found within 1/3 octave and 20 ms");
    let note = 55.0f64;
    let onset = 0.5f64;
    for &rate in &[44_100u32, 48_000, 96_000, 192_000] {
        let (kick, bass) = kick_and_bass(rate, note, onset, 1.3, 0.80, 0.35);
        let clashes = find(&kick, &bass, rate);
        match clashes.first() {
            Some(top) => {
                let centre = top.center_hz() as f64;
                println!(
                    "   {:>6} Hz: clash {:.3}..{:.3} s, onset error {:+.1} ms, band {:.1}..{:.1} Hz (centre {:.1} Hz, {:.2} oct off), much {:.4}",
                    rate,
                    top.from,
                    top.to,
                    (top.from - onset) * 1000.0,
                    top.low_hz,
                    top.high_hz,
                    centre,
                    octaves(centre, note),
                    top.much
                );
            }
            None => println!("   {rate} Hz: NO CLASH FOUND"),
        }
    }

    // 3. Far octaves: nothing.
    println!("\n3) far octaves: 55 Hz kick against bass on 220, 440 and 880 Hz (same time)");
    for &rate in &[44_100u32, 48_000] {
        let len = samples(rate, 1.2);
        let mut found = Vec::new();
        for &bass_note in &[220.0f64, 440.0, 880.0] {
            let mut kick = vec![0.0f32; len];
            let mut bass = vec![0.0f32; len];
            add_kick(&mut kick, rate, 0.5, 55.0, 0.80, 0.09);
            add_note(&mut bass, rate, 0.5, 0.5, bass_note, 0.40, 0.008, 0.03, &[(1.0, 1.0), (2.0, 0.30), (3.0, 0.15)]);
            found.push(find(&kick, &bass, rate).len());
        }
        println!("   {rate} Hz: clashes for 220/440/880 Hz bass = {found:?} (0 = none)");
    }

    // 4. Ease: much before and after.
    println!("\n4) ease(1.0) on the 55 Hz kick+bass clash at 48 kHz");
    let rate = 48_000u32;
    let (kick, bass) = kick_and_bass(rate, note, onset, 1.3, 0.80, 0.35);
    let before = find(&kick, &bass, rate);
    let clash = before[0];
    for amount in [1.0f32, 0.5] {
        let moves = ease(&clash, amount);
        let (ek, eb) = apply(&kick, &bass, &moves, rate);
        let after = find(&ek, &eb, rate);
        let much_after = overlap_much(&after, &clash);
        println!(
            "   amount {:.1}: {} moves (db {:.1}, hz {:.1} Hz, q {:.2}, tracks 0 and 1); much {:.5} -> {:.5} (ratio {:.3})",
            amount,
            moves.len(),
            moves.first().map(|m| m.db).unwrap_or(0.0),
            moves.first().map(|m| m.hz).unwrap_or(0.0),
            moves.first().map(|m| m.q).unwrap_or(0.0),
            clash.much,
            much_after,
            much_after / clash.much as f64
        );
    }

    // 5. Ordering by much.
    println!("\n5) ordering: loud long 80 Hz clash vs quiet short 440 Hz clash at 48 kHz");
    let len = samples(rate, 1.8);
    let mut a = vec![0.0f32; len];
    let mut b = vec![0.0f32; len];
    add_kick(&mut a, rate, 0.7, 80.0, 0.7, 0.12);
    add_note(&mut b, rate, 0.7, 0.6, 80.0, 0.49, 0.008, 0.03, &[(1.0, 1.0), (2.0, 0.25)]);
    add_note(&mut a, rate, 0.2, 0.12, 440.0, 0.07, 0.005, 0.02, &[(1.0, 1.0)]);
    add_note(&mut b, rate, 0.2, 0.12, 440.0, 0.06, 0.005, 0.02, &[(1.0, 1.0)]);
    let clashes = find(&a, &b, rate);
    for (i, c) in clashes.iter().enumerate().take(4) {
        println!(
            "   #{}: centre {:.1} Hz, {:.3}..{:.3} s, band {:.1}..{:.1} Hz, much {:.5}",
            i + 1,
            c.center_hz(),
            c.from,
            c.to,
            c.low_hz,
            c.high_hz,
            c.much
        );
    }
    let sorted = clashes.windows(2).all(|w| w[0].much >= w[1].much);
    println!("   sorted by much descending: {sorted}");

    // 6. only: hear just the clash band and time.
    println!("\n6) only: 55 Hz clash at 0.5 s plus a 880 Hz tone on track 0 only and a later 55 Hz tone at 1.4 s");
    let len = samples(rate, 2.0);
    let mut a = vec![0.0f32; len];
    let mut b = vec![0.0f32; len];
    add_kick(&mut a, rate, 0.5, 55.0, 0.80, 0.09);
    add_note(&mut b, rate, 0.5, 0.5, 55.0, 0.35, 0.008, 0.03, &[(1.0, 1.0), (2.0, 0.30), (3.0, 0.16), (4.0, 0.08)]);
    add_note(&mut a, rate, 0.5, 0.5, 880.0, 0.30, 0.01, 0.03, &[(1.0, 1.0)]);
    add_note(&mut a, rate, 1.4, 0.4, 55.0, 0.50, 0.01, 0.03, &[(1.0, 1.0)]);
    let only_clash = find(&a, &b, rate)[0];
    let piece = only(&a, &b, &only_clash, rate);
    let i0 = (only_clash.from * rate as f64).round() as usize;
    let i1 = (only_clash.to * rate as f64).round() as usize;
    let inner = energy(&piece[i0..i1]);
    let outer = energy(&piece[..i0]) + energy(&piece[i1..]);
    let mixed: Vec<f32> = a.iter().zip(&b).map(|(&x, &y)| x + y).collect();
    let keep55 = tone_power(&piece[i0..i1], rate, 55.0) / tone_power(&mixed[i0..i1], rate, 55.0);
    let reject880 =
        10.0 * (tone_power(&piece[i0..i1], rate, 880.0) / tone_power(&mixed[i0..i1], rate, 880.0)).max(1e-30).log10();
    let reject110 =
        10.0 * (tone_power(&piece[i0..i1], rate, 110.0) / tone_power(&mixed[i0..i1], rate, 110.0)).max(1e-30).log10();
    println!(
        "   piece {:.3}..{:.3} s, band {:.1}..{:.1} Hz; energy outside the time window: {:.2e} (inside {:.4e}); 55 Hz kept {:.2}; 110 Hz harmonic rejected by {:.1} dB; 880 Hz rejected by {:.1} dB",
        only_clash.from,
        only_clash.to,
        only_clash.low_hz,
        only_clash.high_hz,
        outer,
        inner,
        keep55,
        reject110,
        reject880
    );

    // 7. Chords and noise.
    println!("\n7) chords sharing C3 (130.81 Hz) plus deterministic noise at 48 kHz");
    let len = samples(rate, 1.2);
    let mut a = vec![0.0f32; len];
    let mut b = vec![0.0f32; len];
    add_note(&mut a, rate, 0.3, 0.6, 130.81, 0.35, 0.01, 0.04, &[(1.0, 1.0), (2.0, 0.30), (3.0, 0.12)]);
    add_note(&mut a, rate, 0.3, 0.6, 164.81, 0.15, 0.01, 0.04, &[(1.0, 1.0)]);
    add_note(&mut b, rate, 0.3, 0.6, 130.81, 0.25, 0.01, 0.04, &[(1.0, 1.0), (2.0, 0.20)]);
    add_note(&mut b, rate, 0.3, 0.6, 196.00, 0.15, 0.01, 0.04, &[(1.0, 1.0)]);
    add_noise(&mut a, rate, 0.0, 1.2, 0.035, 7);
    add_noise(&mut b, rate, 0.0, 1.2, 0.035, 99);
    let cs = find(&a, &b, rate);
    let top = cs[0];
    let (ea, eb) = os_clash::eased(&a, &b, &top, 1.0, rate);
    let after = overlap_much(&find(&ea, &eb, rate), &top);
    println!(
        "   {} clashes; worst centre {:.1} Hz, {:.3}..{:.3} s, much {:.5}; after ease(1.0) {:.5} (ratio {:.3})",
        cs.len(),
        top.center_hz(),
        top.from,
        top.to,
        top.much,
        after,
        after / top.much as f64
    );

    // 8. Three minutes.
    println!("\n8) three minutes (360 kick+bass collisions), find only");
    for &rate in &[44_100u32, 48_000] {
        let (kick, bass) = three_minutes(rate);
        let start = Instant::now();
        let cs = find(&kick, &bass, rate);
        let elapsed = start.elapsed().as_secs_f64();
        println!(
            "   {rate} Hz: {:.3} s, {} clashes ({:.1}x real time) - limit 3.0 s: {}",
            elapsed,
            cs.len(),
            180.0 / elapsed.max(1e-9),
            if elapsed < 3.0 { "pass" } else { "FAIL" }
        );
    }

    println!("\ndone.");
}
