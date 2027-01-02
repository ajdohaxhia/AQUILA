// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! A colour that is there only when somebody wants it. The sound bends at four times the rate of the song, so that the
//! harmonics do not fold back into the highs; that takes [`LATE`] samples, which the effect tells the host (`latency_of`)
//! only while the colour is on. Without it the sound passes untouched and at once.
//!
//! Oversampling around a nonlinearity: U. Zölzer (ed.), "DAFX: Digital Audio Effects", 2nd ed., Wiley, 2011, ch. 2.

use aq_dsp::color::{OversampleFactor, Oversampler};
use aq_dsp::math::DcBlocker;

/// What the bend takes, in samples: 0.42 ms at 48 kHz.
pub const LATE: usize = 20;
/// How long the colour takes to come and to go.
const COMES: f32 = 0.015;

pub struct Bend {
    over: Oversampler,
    centre: [DcBlocker; 2],
    on: f32,
    step: f32,
}

impl Bend {
    pub fn new(rate: f32) -> Self {
        Bend { over: Oversampler::with_half_taps(OversampleFactor::X4, 2, LATE), centre: [DcBlocker::new(rate, 2.0); 2], on: 0.0, step: 1.0 / (COMES * rate) }
    }

    /// Begins anew, with the colour there from the first sample or not at all.
    pub fn reset(&mut self, on: bool) {
        self.over.reset();
        self.centre.iter_mut().for_each(DcBlocker::reset);
        self.on = if on { 1.0 } else { 0.0 };
    }

    /// The host is told this much while the colour is wanted.
    pub const fn latency(wanted: bool) -> u32 {
        if wanted { LATE as u32 } else { 0 }
    }

    #[inline]
    pub fn process(&mut self, l: f32, r: f32, wanted: bool, curve: impl FnMut(f32) -> f32) -> (f32, f32) {
        if !wanted && self.on <= 0.0 { return (l, r); }
        if self.on <= 0.0 { self.reset(false); }
        self.on = (self.on + if wanted { self.step } else { -self.step }).clamp(0.0, 1.0);
        let (a, b) = self.over.process_stereo(l, r, curve);
        let (a, b) = (self.centre[0].process(a), self.centre[1].process(b));
        if self.on >= 1.0 { (a, b) } else { (l + (a - l) * self.on, r + (b - r) * self.on) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::{folded_db, level_at, sine};

    const RATE: f32 = 48_000.0;

    #[test]
    fn without_it_the_sound_is_the_same_and_with_it_late_and_clean() {
        let x = sine(7_001.0, 0.5, 72_000, RATE);
        let mut bend = Bend::new(RATE);
        bend.reset(false);
        assert!(x.iter().all(|v| bend.process(*v, -*v, false, |v| (8.0 * v).tanh()) == (*v, -*v)));
        bend.reset(true);
        let out: Vec<f32> = x.iter().map(|v| bend.process(*v, *v, true, |v| (8.0 * v).tanh() / 8.0).0).collect();
        assert!(folded_db(&out[24_000..], 7_001.0, RATE) < -60.0);
        let plain: Vec<f32> = x.iter().map(|v| (8.0 * v).tanh() / 8.0).collect();
        assert!(folded_db(&plain[24_000..], 7_001.0, RATE) > -30.0, "what this is for");
        bend.reset(true);
        let hit: Vec<f32> = (0..200).map(|k| bend.process(if k == 50 { 0.5 } else { 0.0 }, 0.0, true, |v| v).0).collect();
        assert_eq!(hit.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).unwrap().0, 50 + LATE);
    }

    #[test]
    fn it_comes_and_goes_without_a_click() {
        let x = sine(440.0, 0.5, 48_000, RATE);
        let mut bend = Bend::new(RATE);
        bend.reset(false);
        let out: Vec<f32> = x.iter().enumerate().map(|(k, v)| bend.process(*v, *v, (12_000..30_000).contains(&k), |v| (3.0 * v).tanh() / 3.0).0).collect();
        let step = |v: &[f32]| v.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        assert!(step(&out) < 1.2 * step(&x), "{} against {}", step(&out), step(&x));
        assert_eq!(out[40_000..], x[40_000..]);
        assert!(level_at(&out[16_000..28_000], 1_320.0, RATE) > 0.005);
    }
}
