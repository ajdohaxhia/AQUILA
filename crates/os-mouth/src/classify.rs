// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! Telling the four mouth drums apart: built-in voices for "p/b", "k/ts", "tss" and "tsss", and voices learned from
//! three examples of the person using the app.
//!
//! Every hit is standardized against a fixed reference spread, then compared with four prototypes by a weighted
//! normalized distance: nearest-prototype (Gaussian) classification as taught in R. O. Duda, P. E. Hart and
//! D. G. Stork, *Pattern Classification*, 2nd ed., Wiley, 2001; the same template idea for drum classes is used by
//! Gillet and Richard (2008). A taught voice replaces the centre and spread of its class with the mean and standard
//! deviation of the examples, then [`regularize`] pulls the centre a quarter back towards the built-in voice and keeps
//! the spread at least [`TAUGHT_FLOOR`] wide, so three clean examples still know the same sound in a noisy room.

use crate::features::{self, D};
use crate::Kind;

/// Feature weights. Bands, flatness and the tail carry the most weight; level is not used for the class.
pub const WEIGHTS: [f32; D] = [2.0, 2.0, 2.0, 2.0, 2.0, 2.0, 2.0, 1.0, 2.0, 0.5, 1.5, 1.5, 2.0, 1.5, 1.0, 4.0];

/// Reference mean of every feature over the built-in sounds (from the synthetic mouth drums in [`crate::synth`]).
pub const MEAN: [f32; D] = [
    0.2310, 0.1732, 0.0325, 0.0893, 0.1325, 0.2416, 0.0999, 0.6965, -0.9762, 0.7210, 0.3641, 1.6568, -1.7298,
    1.2181, 2.2978, -1.0827,
];

/// Reference spread of every feature (same source).
pub const SPREAD: [f32; D] = [
    0.3956, 0.2709, 0.0484, 0.1057, 0.1155, 0.2328, 0.0979, 0.3149, 0.7141, 0.1657, 0.2986, 0.2490, 0.7084,
    0.5453, 0.5075, 0.6296,
];

/// No spread used in a distance is smaller than this (in standardized units).
pub const SIG_FLOOR: f32 = 0.55;

/// Largest distance accepted as a drum at all. Speech that slips through the attack guards lands far beyond this.
pub const ACCEPT: f32 = 2.8;

/// A class in standardized feature space: where it sits and how wide it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Prototype {
    pub center: [f32; D],
    pub spread: [f32; D],
}

/// The built-in voices: one per kind, in [`Kind::ALL`] order (Kick, Snare, Hat, Open).
pub fn builtin() -> [Prototype; 4] {
    [
        Prototype {
            center: [1.635, -0.240, -0.555, -0.823, -1.134, -1.026, -1.001, -1.378, -1.460, -0.911, 1.206, -0.026, -0.202, -1.172, -1.258, -0.417],
            spread: [0.359, 0.506, 0.245, 0.030, 0.009, 0.007, 0.011, 0.172, 0.569, 0.529, 0.202, 0.410, 0.592, 0.142, 0.469, 0.255],
        },
        Prototype {
            center: [-0.581, 1.246, 1.612, 1.889, -0.650, -0.926, -0.968, -0.253, -0.136, 0.508, 0.465, 0.187, 0.137, 0.081, -0.323, 1.092],
            spread: [0.002, 0.744, 1.062, 1.369, 0.263, 0.054, 0.017, 0.234, 0.302, 0.561, 0.578, 0.343, 0.411, 0.353, 0.205, 0.193],
        },
        Prototype {
            center: [-0.540, -0.582, -0.236, -0.127, 0.797, 0.876, 1.021, 0.904, 0.945, 0.491, -0.946, -1.546, -1.454, 1.503, 0.902, -1.457],
            spread: [0.027, 0.036, 0.234, 0.149, 0.236, 0.197, 0.154, 0.019, 0.037, 0.827, 0.043, 0.346, 0.071, 0.575, 0.020, 0.549],
        },
        Prototype {
            center: [-0.583, -0.639, -0.652, -0.337, 0.983, 1.119, 0.990, 0.928, 0.761, -0.137, -0.941, 0.977, 1.008, -0.183, 0.933, 0.744],
            spread: [0.000, 0.000, 0.005, 0.119, 0.301, 0.163, 0.174, 0.016, 0.034, 1.043, 0.039, 0.341, 0.317, 0.331, 0.023, 0.098],
        },
    ]
}

/// Turn raw features into standardized numbers.
pub fn standardize(f: &[f32; D]) -> [f32; D] {
    let mut z = [0.0f32; D];
    for i in 0..D {
        let m = MEAN[i];
        let s = SPREAD[i].max(1e-6);
        let v = if f[i].is_finite() { f[i] } else { m };
        z[i] = ((v - m) / s).clamp(-40.0, 40.0);
    }
    z
}

/// Learn one voice from standardized examples: the mean is where it sits, the standard deviation how wide it is.
/// Returns `None` when there is no usable example.
pub fn learn(examples: &[[f32; D]]) -> Option<Prototype> {
    if examples.is_empty() {
        return None;
    }
    let n = examples.len() as f32;
    let mut center = [0.0f32; D];
    for ex in examples {
        for i in 0..D {
            center[i] += ex[i];
        }
    }
    for c in center.iter_mut() {
        *c /= n;
    }
    let mut spread = [0.0f32; D];
    for ex in examples {
        for i in 0..D {
            let d = ex[i] - center[i];
            spread[i] += d * d;
        }
    }
    for s in spread.iter_mut() {
        *s = (*s / n).sqrt();
    }
    Some(Prototype { center, spread })
}

/// How much of a taught voice's centre is pulled towards the built-in voice of the same kind.
pub const TAUGHT_BLEND: f32 = 0.25;
/// The smallest spread a taught voice keeps, in standardized units: wider than the built-in floor.
pub const TAUGHT_FLOOR: f32 = 0.85;

/// Keep a taught voice from becoming overconfident from only three examples. The mean of three clean examples can be
/// narrower than the same sound in a room with noise; so the learned centre is pulled a little towards the built-in
/// voice and the spread never goes below [`TAUGHT_FLOOR`]. Most of the voice (three quarters) is still the user's own.
pub fn regularize(learned: Prototype, builtin: &Prototype) -> Prototype {
    let mut p = Prototype { center: [0.0; D], spread: [0.0; D] };
    for i in 0..D {
        p.center[i] = (1.0 - TAUGHT_BLEND) * learned.center[i] + TAUGHT_BLEND * builtin.center[i];
        p.spread[i] = learned.spread[i].max(TAUGHT_FLOOR);
    }
    p
}

/// The result of comparing a hit with the four voices.
#[derive(Debug, Clone, Copy)]
pub struct Match {
    pub kind: Kind,
    /// Distance to the closest prototype.
    pub distance: f32,
    /// How sure the class is, 0..1, before any tempo bonus.
    pub sure: f32,
}

/// Compare standardized features with four prototypes and pick the closest.
pub fn classify(z: &[f32; D], protos: &[Prototype; 4]) -> Match {
    let mut best_i = 0usize;
    let mut best_d = f32::INFINITY;
    let mut second_d = f32::INFINITY;
    let wsum: f32 = WEIGHTS.iter().sum();
    for (ci, p) in protos.iter().enumerate() {
        let mut sum = 0.0f32;
        for i in 0..D {
            let s = p.spread[i].max(SIG_FLOOR);
            let d = (z[i] - p.center[i]) / s;
            sum += WEIGHTS[i] * d * d;
        }
        let dist = (sum / wsum.max(1e-6)).sqrt();
        if dist < best_d {
            second_d = best_d;
            best_d = dist;
            best_i = ci;
        } else if dist < second_d {
            second_d = dist;
        }
    }
    if !second_d.is_finite() {
        second_d = best_d + 10.0;
    }
    let closeness = (1.0 - best_d / ACCEPT).clamp(0.0, 1.0);
    let margin = ((second_d - best_d) / (second_d + 0.25)).clamp(0.0, 1.0);
    let sure = (0.25 + 0.75 * closeness) * (0.65 + 0.35 * margin);
    Match { kind: Kind::ALL[best_i], distance: best_d, sure: sure.clamp(0.0, 1.0) }
}

/// A tonal burst in the low mids with nothing above 4.5 kHz: a held vowel gliding through formants looks like this,
/// not like a mouth drum. Only used for built-in voices and for taught voices whose examples were not tonal either.
pub fn looks_tonal_mid(f: &features::Features) -> bool {
    let v = &f.v;
    let above = v[4] + v[5] + v[6];
    // Low mids or mids dominant (150-1200 Hz), no low thump, no burst above 1.2 kHz and nothing above 4.5 kHz; a very
    // tonal spectrum with a strong pitch. Snare noise and hats have energy in the upper bands; kicks have the low band.
    v[0] < 0.12
        && v[1] + v[2] > 0.62
        && v[3] < 0.20
        && above < 0.02
        && v[8] < -1.95
        && v[10] > 0.65
        && v[15] < -1.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_voices_are_finite_and_distinct() {
        for p in builtin() {
            assert!(p.center.iter().all(|v| v.is_finite()));
            assert!(p.spread.iter().all(|v| v.is_finite()));
        }
        let b = builtin();
        assert!(b[0].center[0] > 1.0 && b[2].center[5] > 0.4);
    }

    #[test]
    fn learning_three_examples_gives_their_mean() {
        let ex = [[0.0f32; D], [2.0; D], [4.0; D]];
        let p = learn(&ex).unwrap();
        assert!((p.center[0] - 2.0).abs() < 1e-6);
        assert!((p.spread[0] - 1.633).abs() < 0.01);
        assert!(learn(&[]).is_none());
    }

    #[test]
    fn regularizing_keeps_the_user_voice_but_not_too_narrow() {
        let built = builtin();
        let learned = Prototype { center: [4.0; D], spread: [0.05; D] };
        let p = regularize(learned, &built[0]);
        // Three quarters of the user's centre plus one quarter of the built-in one.
        assert!((p.center[0] - (0.75 * 4.0 + 0.25 * built[0].center[0])).abs() < 1e-5);
        assert!(p.spread.iter().all(|&s| s >= TAUGHT_FLOOR));
    }

    #[test]
    fn classifying_is_deterministic() {
        let protos = builtin();
        let f = features::Features { v: [1.8, -0.5, -0.6, -0.7, -1.0, -0.9, -0.9, -1.4, -1.1, -1.1, 1.1, 0.1, 0.0, -1.2, -1.4, -1.1], ..Default::default() };
        let z = standardize(&f.v);
        let a = classify(&z, &protos);
        let b = classify(&z, &protos);
        assert_eq!(a.kind, b.kind);
        assert_eq!(a.distance.to_bits(), b.distance.to_bits());
        assert!(a.sure.is_finite() && (0.0..=1.0).contains(&a.sure));
    }

    #[test]
    fn tonal_mid_voice_matches_the_shape_of_a_vowel() {
        // A held mid tone with no highs: flatness -2.6, no energy above 4.5 kHz.
        let f = features::Features { v: [0.04, 0.81, 0.02, 0.13, 0.0, 0.0, 0.0, 0.44, -2.6, 0.57, 0.82, 1.8, -0.8, 0.51, 1.6, -1.3], ..Default::default() };
        assert!(looks_tonal_mid(&f));
        // A snare with its noise burst: plenty above 1.2 kHz.
        let s = features::Features { v: [0.0, 0.53, 0.13, 0.32, 0.01, 0.0, 0.0, 0.53, -1.9, 0.84, 0.54, 1.7, -1.6, 1.13, 1.9, -0.55], ..Default::default() };
        assert!(!looks_tonal_mid(&s));
    }
}
