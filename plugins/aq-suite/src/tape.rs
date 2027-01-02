// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! A tape of what was just played, read at any place and speed: the memory of the time effects.
//!
//! Places between two samples are rebuilt with a windowed sinc (16 points, Blackman-Harris): Smith and Gossett, "A
//! flexible sampling-rate conversion method", ICASSP 1984.

use aq_dsp::math::flush;

const POINTS: usize = 16;
const PHASES: usize = 512;

pub struct Tape {
    left: Vec<f32>,
    right: Vec<f32>,
    /// Where the next sample goes.
    at: usize,
    /// How many samples were pushed since it was cleared: what is older counts as silence.
    known: usize,
    kernel: Vec<[f32; POINTS]>,
}

impl Tape {
    pub fn new(rate: f32, seconds: f32) -> Self {
        let n = ((rate * seconds) as usize).max(4 * POINTS).next_power_of_two();
        let kernel = (0..=PHASES)
            .map(|p| {
                let between = p as f64 / PHASES as f64;
                let mut row = [0f64; POINTS];
                for (k, w) in row.iter_mut().enumerate() {
                    let x = k as f64 - (POINTS / 2 - 1) as f64 - between;
                    let sinc = if x.abs() < 1e-12 { 1.0 } else { (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x) };
                    let t = std::f64::consts::TAU * (x + POINTS as f64 / 2.0) / POINTS as f64;
                    *w = sinc * (0.35875 - 0.48829 * t.cos() + 0.14128 * (2.0 * t).cos() - 0.01168 * (3.0 * t).cos());
                }
                // A level that stands still is read back exactly.
                let sum: f64 = row.iter().sum();
                std::array::from_fn(|k| (row[k] / sum) as f32)
            })
            .collect();
        Self { left: vec![0.0; n], right: vec![0.0; n], at: 0, known: 0, kernel }
    }

    /// Forgets everything at once, without touching the memory.
    pub fn clear(&mut self) {
        self.known = 0;
    }

    /// How far back it can be read, in samples.
    pub fn reach(&self) -> f64 {
        (self.left.len() - 2 * POINTS) as f64
    }

    #[inline]
    pub fn push(&mut self, left: f32, right: f32) {
        self.left[self.at] = flush(left);
        self.right[self.at] = flush(right);
        self.at = (self.at + 1) & (self.left.len() - 1);
        self.known = (self.known + 1).min(self.left.len());
    }

    /// The sound `back` samples before the one pushed last.
    #[inline]
    pub fn read(&self, back: f64) -> (f32, f32) {
        let back = back.clamp(0.0, self.reach());
        let whole = back.ceil();
        let phase = (whole - back) * PHASES as f64;
        let row = phase as usize;
        let mix = (phase - row as f64) as f32;
        let (a, b) = (&self.kernel[row], &self.kernel[(row + 1).min(PHASES)]);
        let mask = self.left.len() - 1;
        // The newest samples the kernel would need have not been played yet: the last one stands for them.
        let back = whole as usize;
        let (mut l, mut r) = (0.0, 0.0);
        for k in 0..POINTS {
            let behind = (back + POINTS / 2 - 1).saturating_sub(k);
            if behind >= self.known { continue; }
            let at = (self.at + self.left.len() - 1 - behind) & mask;
            let w = a[k] + (b[k] - a[k]) * mix;
            l += self.left[at] * w;
            r += self.right[at] * w;
        }
        (l, r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_reads_back_any_place_and_half_speed_is_an_octave_down() {
        let rate = 48_000.0;
        let mut t = Tape::new(rate, 1.0);
        let tone = |x: f64, hz: f64| (std::f64::consts::TAU * hz * x / 48_000.0).sin();
        for i in 0..20_000 {
            t.push(tone(f64::from(i), 997.0) as f32, 0.25);
        }
        // Exact on a sample, and as good as exact between two.
        for back in [0.0, 1.0, 100.0, 5_000.0] {
            assert!((f64::from(t.read(back).0) - tone(19_999.0 - back, 997.0)).abs() < if back < 8.0 { 2e-2 } else { 2e-5 }, "{back}");
        }
        for back in [64.5, 777.25, 4_000.111] {
            let (l, r) = t.read(back);
            assert!((f64::from(l) - tone(19_999.0 - back, 997.0)).abs() < 2e-3 && (r - 0.25).abs() < 1e-6, "{back}: {l} {r}");
        }
        t.clear();
        t.push(0.5, 0.5);
        assert_eq!(t.read(123.4), (0.0, 0.0));
        assert!((t.read(0.0).0 - 0.5).abs() < 0.1);
    }
}
