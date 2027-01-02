// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! How loud the last three seconds were, for a badge: the short-term loudness of ITU-R BS.1770, without allocating.

use aq_dsp::loudness::KWeightingFilter;

const TENTHS: usize = 30;

pub struct ShortTerm {
    ears: [KWeightingFilter; 2],
    tenth: usize,
    at: usize,
    sum: f64,
    past: [f64; TENTHS],
    next: usize,
    known: usize,
}

impl ShortTerm {
    pub fn new(rate: f32) -> Self {
        Self { ears: std::array::from_fn(|_| KWeightingFilter::new(rate)), tenth: (rate * 0.1) as usize, at: 0, sum: 0.0, past: [0.0; TENTHS], next: 0, known: 0 }
    }

    pub fn reset(&mut self) {
        self.ears.iter_mut().for_each(KWeightingFilter::reset);
        (self.at, self.sum, self.next, self.known) = (0, 0.0, 0, 0);
    }

    #[inline]
    pub fn push(&mut self, left: f32, right: f32) {
        let (l, r) = (self.ears[0].process_f64(f64::from(left)), self.ears[1].process_f64(f64::from(right)));
        self.sum += l * l + r * r;
        self.at += 1;
        if self.at == self.tenth {
            self.past[self.next] = self.sum / self.tenth as f64;
            self.next = (self.next + 1) % TENTHS;
            self.known = (self.known + 1).min(TENTHS);
            (self.at, self.sum) = (0, 0.0);
        }
    }

    /// In LUFS; not a number before the first half second and in silence.
    pub fn lufs(&self) -> f32 {
        if self.known < 5 { return f32::NAN; }
        let mean = self.past[..self.known].iter().sum::<f64>() / self.known as f64;
        let lufs = -0.691 + 10.0 * mean.log10();
        if lufs > -70.0 { lufs as f32 } else { f32::NAN }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_reads_as_the_recommendation_says() {
        // BS.1770: a 997 Hz sine at 0 dBFS in one channel is -3.01 LUFS.
        for rate in [44_100.0, 48_000.0, 96_000.0] {
            let mut m = ShortTerm::new(rate);
            for i in 0..(rate * 4.0) as usize { m.push((i as f64 * 997.0 / f64::from(rate) * std::f64::consts::TAU).sin() as f32, 0.0); }
            assert!((m.lufs() + 3.01).abs() < 0.1, "{rate}: {}", m.lufs());
            m.reset();
            assert!(m.lufs().is_nan());
        }
    }
}
