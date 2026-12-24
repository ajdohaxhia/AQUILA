// Copyright (C) 2026 audiohacking
// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: AGPL-3.0-only
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Rust port of nine50's S950 user LPF by audiohacking (AGPLv3).
//! Reference: https://github.com/audiohacking/nine50/blob/46117e6a630babb52bea260e0b369d7fad4725be/Source/BitCrushEmulation.cpp
//! The cutoff law, bypass and three Butterworth Q factors follow updateUserFilters.
const Q: [f64; 3] = [0.517638, 0.707107, 1.931852];
pub(super) const BYPASS: u8 = 99;

pub(super) fn cutoff_hz(position: u8) -> f64 {
    100.0 * 200.0_f64.powf(f64::from(position.min(BYPASS)) / f64::from(BYPASS))
}

#[derive(Clone, Copy, Default)]
struct Section {
    b0: f64,
    b1: f64,
    a1: f64,
    a2: f64,
    z1: f64,
    z2: f64,
}

impl Section {
    fn update(&mut self, n: f64, q: f64) {
        let n2 = n * n;
        let inv = (1.0 + n / q + n2).recip();
        self.b0 = inv;
        self.b1 = 2.0 * inv;
        self.a1 = 2.0 * (1.0 - n2) * inv;
        self.a2 = (1.0 - n / q + n2) * inv;
    }

    fn run(&mut self, input: f64) -> f64 {
        let out = self.b0 * input + self.z1;
        self.z1 = self.b1 * input - self.a1 * out + self.z2;
        self.z2 = self.b0 * input - self.a2 * out;
        out
    }
}

#[derive(Default)]
pub(super) struct Filter {
    stages: [Section; 3],
    stamp: Option<(f64, f32)>,
}

impl Filter {
    pub fn run(&mut self, x: f32, level: u8, sample_rate: f32) -> f32 {
        self.run_hz(x, (level < BYPASS).then(|| cutoff_hz(level)), sample_rate)
    }

    pub fn run_hz(&mut self, x: f32, cutoff: Option<f64>, sample_rate: f32) -> f32 {
        let Some(cutoff) = cutoff else {
            self.reset();
            return x;
        };
        let stamp = Some((cutoff, sample_rate));
        if self.stamp != stamp {
            let fs = f64::from(sample_rate);
            let fc = cutoff.min(fs * 0.475);
            let n = (std::f64::consts::PI * fc / fs).tan().recip();
            for (stage, q) in self.stages.iter_mut().zip(Q) {
                stage.update(n, q);
            }
            self.stamp = stamp;
        }
        self.stages
            .iter_mut()
            .fold(f64::from(x), |x, stage| stage.run(x)) as f32
    }

    pub fn reset(&mut self) {
        if self.stamp.is_some() {
            self.stages = Default::default();
            self.stamp = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nine50_cutoff_bypass_and_sixth_order_response() {
        assert_eq!(cutoff_hz(0), 100.0);
        assert_eq!(cutoff_hz(99), 20_000.0);
        let gain = |hz: f64| {
            let mut filter = Filter::default();
            let ratio: f64 = (0..48_000)
                .map(|n| {
                    let x = (std::f64::consts::TAU * hz * f64::from(n) / 48_000.0).sin() as f32;
                    let y = filter.run(x, 50, 48_000.0);
                    if n > 12_000 { f64::from(y * y) } else { 0.0 }
                })
                .sum();
            (ratio / (36_000.0 / 2.0)).sqrt()
        };
        let fc = cutoff_hz(50);
        assert!((gain(fc) - std::f64::consts::FRAC_1_SQRT_2).abs() < 0.02);
        assert!(gain(fc * 2.0) < 0.02);
        assert!(gain(fc * 0.3) > 0.99);
        assert_eq!(Filter::default().run(0.625, BYPASS, 48_000.0), 0.625);
    }
}
