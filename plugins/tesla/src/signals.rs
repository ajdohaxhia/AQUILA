// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Test signals, the same on every run: a synthetic voice and generated music, both with their peak at 0 dB.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use crate::tools::Rng;

/// Even noise from −1 to 1.
fn noise(r: &mut Rng) -> f64 {
    (r.next_u64() >> 11) as f64 / (1u64 << 52) as f64 - 1.0
}

fn normalized(x: &[f64]) -> Vec<f32> {
    let peak = x.iter().fold(0f64, |m, v| m.max(v.abs()));
    x.iter().map(|v| (v / peak) as f32).collect()
}

/// A voice: glottal pulses with vibrato and breath through five moving formants, in syllables, some with an unvoiced
/// end.
pub fn voice(seconds: f64, rate: u32) -> Vec<f32> {
    const VOWELS: [[f64; 5]; 5] = [
        [730.0, 1090.0, 2440.0, 3400.0, 4500.0],
        [530.0, 1840.0, 2480.0, 3500.0, 4500.0],
        [270.0, 2290.0, 3010.0, 3600.0, 4600.0],
        [570.0, 840.0, 2410.0, 3300.0, 4400.0],
        [300.0, 870.0, 2240.0, 3300.0, 4400.0],
    ];
    const WIDTH: [f64; 5] = [80.0, 90.0, 120.0, 150.0, 200.0];
    const LOUD: [f64; 5] = [1.0, 0.6, 0.35, 0.2, 0.1];
    const ACCENT: [f64; 7] = [1.0, 0.55, 0.8, 0.4, 0.9, 0.65, 0.75];
    let r = f64::from(rate);
    let mut rng = Rng::new(7);
    let mut hz = VOWELS[0];
    let mut held = [(0.0, 0.0); 5];
    let (mut phase, mut last, mut low) = (0.0f64, 0.0, 0.0);
    let out: Vec<f64> = (0..(seconds * r) as usize)
        .map(|i| {
            let t = i as f64 / r;
            let (k, u) = ((t * 3.3) as usize, (t * 3.3).fract());
            let env = if k % 9 == 8 { 0.0 } else { (u / 0.12).min(1.0) * ((1.0 - u) / 0.35).min(1.0) };
            phase = (phase + 135.0 * (1.0 + 0.18 * (t * 0.9).sin() + 0.02 * (TAU * 5.3 * t).sin()) / r).fract();
            // Rosenberg's pulse, and its slope as the source.
            let pulse = match phase {
                p if p < 0.4 => 0.5 * (1.0 - (PI * p / 0.4).cos()),
                p if p < 0.56 => (FRAC_PI_2 * (p - 0.4) / 0.16).cos(),
                _ => 0.0,
            };
            let slope = (pulse - last) * r / 4000.0;
            last = pulse;
            let air = noise(&mut rng);
            let source = env * (slope * ACCENT[k % 7] + air * 0.02);
            let mut y = 0.0;
            for j in 0..5 {
                hz[j] += (VOWELS[(k * 3 + k / 4) % 5][j] - hz[j]) * (40.0 / r).min(1.0);
                let (p, w) = ((-PI * WIDTH[j] / r).exp(), TAU * hz[j] / r);
                let level = (1.0 - p) * (1.0 - 2.0 * p * (2.0 * w).cos() + p * p).sqrt();
                let new = level * source + 2.0 * p * w.cos() * held[j].0 - p * p * held[j].1;
                held[j] = (new, held[j].0);
                y += LOUD[j] * new * 4.0;
            }
            let hiss =
                if k % 3 == 1 && u > 0.8 { ((u - 0.8) / 0.05).min(1.0) * ((1.0 - u) / 0.05).min(1.0) } else { 0.0 };
            low += (air - low) * 0.6;
            y + (air - low) * 0.06 * hiss
        })
        .collect();
    normalized(&out)
}

/// Music at 118 BPM: kick, snare, hats, bass, chords and an arpeggio.
pub fn music(seconds: f64, rate: u32) -> Vec<f32> {
    const CHORDS: [[f64; 4]; 4] =
        [[57.0, 60.0, 64.0, 67.0], [53.0, 57.0, 60.0, 64.0], [48.0, 55.0, 60.0, 64.0], [55.0, 59.0, 62.0, 67.0]];
    let r = f64::from(rate);
    let mut out = vec![0f64; (seconds * r) as usize];
    let beat = 60.0 / 118.0;
    let hz = |note: f64| 440.0 * 2f64.powf((note - 69.0) / 12.0);
    let mut rng = Rng::new(1);
    let mut play = |at: f64, len: f64, f: &mut dyn FnMut(f64) -> f64| {
        let a = (at * r) as usize;
        for (i, v) in out.iter_mut().enumerate().take(((at + len) * r) as usize).skip(a) {
            *v += f((i - a) as f64 / r);
        }
    };
    for b in 0..(seconds / beat).ceil() as usize {
        let (at, chord) = (b as f64 * beat, CHORDS[(b / 4) % 4]);
        if b % 2 == 0 {
            play(at, 0.35, &mut |t| {
                let turn = 48.0 * t + 95.0 / 28.0 * (1.0 - (-28.0 * t).exp());
                (TAU * turn).sin() * (-9.0 * t).exp() * 0.9 * (t * 2000.0).min(1.0)
            });
        } else {
            let mut low = 0.0;
            play(at, 0.25, &mut |t| {
                low += (noise(&mut rng) - low) * 0.5;
                (low * 0.5 + (TAU * 190.0 * t).sin() * 0.35) * (-18.0 * t).exp()
            });
        }
        for h in 0..2 {
            let half = at + h as f64 * beat / 2.0;
            let mut last = 0.0;
            play(half, 0.06, &mut |t| {
                let new = noise(&mut rng);
                let y = new - last;
                last = new;
                y * 0.1 * (-70.0 * t).exp()
            });
            let (f, len) = (hz(chord[0] - if h == 1 && b % 4 == 3 { 0.0 } else { 12.0 }), beat * 0.48);
            play(half, len, &mut |t| {
                let string = |k: f64| (TAU * f * k * t).sin() / k * (-(1.5 + k * 1.2) * t).exp();
                let ends = (t * 400.0).min(1.0) * ((len - t) * 200.0).clamp(0.0, 1.0);
                (1..=9).map(|k| string(f64::from(k))).sum::<f64>() * 0.36 * ends
            });
        }
        if b % 4 == 0 {
            for (j, note) in chord.iter().enumerate() {
                for off in [-0.06, 0.05] {
                    let (f, len) = (hz(note + off), beat * 4.0);
                    play(at, len, &mut |t| {
                        let part = |k: f64| (TAU * f * k * t + j as f64 * k).sin() / k.powf(1.6);
                        let ends = (t * 8.0).min(1.0) * ((len - t) * 20.0).clamp(0.0, 1.0);
                        (1..=7).map(|k| part(f64::from(k))).sum::<f64>() * 0.055 * ends
                    });
                }
            }
        }
        for q in 0..4 {
            let f = hz(chord[(b * 4 + q * 3) % 4] + 12.0 * (1 + (q + b) % 2) as f64);
            play(at + q as f64 * beat / 4.0, beat * 0.9, &mut |t| {
                let bell = |k: f64| (TAU * f * k * (1.0 + 0.0002 * k * k) * t).sin() / k * (-(3.0 + 2.2 * k) * t).exp();
                (1..=10).map(|k| bell(f64::from(k))).sum::<f64>() * 0.13 * (t * 1500.0).min(1.0)
            });
        }
    }
    normalized(&out)
}

/// `x` cut at `db` (0 dB: 1.0), and that level.
pub fn cut(x: &[f32], db: f64) -> (Vec<f32>, f32) {
    let level = 10f64.powf(db / 20.0) as f32;
    (x.iter().map(|v| v.clamp(-level, level)).collect(), level)
}

/// How far `x` is from `clean`: the signal to error ratio in dB.
pub fn ser(clean: &[f32], x: &[f32]) -> f64 {
    let (signal, error) = clean
        .iter()
        .zip(x)
        .fold((0f64, 0f64), |(s, e), (a, b)| (s + f64::from(*a).powi(2), e + (f64::from(*a) - f64::from(*b)).powi(2)));
    10.0 * (signal / error.max(1e-30)).log10()
}
