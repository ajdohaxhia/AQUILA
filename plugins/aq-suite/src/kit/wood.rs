// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What stands around a string: the box, the board and the air in it, as modes that the string drives. One for the whole
//! instrument, since what it adds doesn't depend on how many strings sound. Its two sides hear the modes differently, as
//! two microphones do.

use std::f32::consts::{PI, TAU};

use aq_dsp::math::Rng;

use super::modes::{LANE, LONGEST, Lane, sides};

#[derive(Clone, Copy, Default)]
struct Eight {
    re: Lane,
    im: Lane,
    cos: Lane,
    sin: Lane,
    takes: Lane,
    left: Lane,
    right: Lane,
}

/// One mode: pitch, how sharp it is, its gain at its own pitch, and its place from -1 to 1.
pub type Plank = (f32, f32, f32, f32);

#[derive(Clone)]
pub struct Wood {
    rate: f32,
    eights: Vec<Eight>,
    count: usize,
}

impl Wood {
    pub fn new(rate: f32, planks: &[Plank]) -> Wood {
        let mut w = Wood { rate, eights: Vec::new(), count: 0 };
        planks.iter().for_each(|p| w.add(*p));
        w
    }

    /// Above the modes one can name there are so many that only their number counts: `count` of them between two pitches,
    /// scattered by `seed`, `gain` at the lowest and `fall` dB less an octave.
    pub fn grain(mut self, from: f32, to: f32, count: usize, q: f32, gain: f32, fall: f32, seed: u64) -> Wood {
        let mut rng = Rng::new(seed);
        for k in 0..count {
            let at = (k as f32 + 0.5 + 0.8 * (rng.next_unit() - 0.5)) / count as f32;
            let hz = from * (to / from).powf(at);
            let sign = if rng.next_unit() < 0.5 { -1.0 } else { 1.0 };
            let gain = gain * 10f32.powf(-fall * (hz / from).log2() / 20.0) * (0.6 + 0.8 * rng.next_unit());
            self.add((hz, q * (0.7 + 0.6 * rng.next_unit()), sign * gain, rng.next_bipolar() * 0.9));
        }
        self
    }

    fn add(&mut self, (hz, q, gain, pan): Plank) {
        if hz >= 0.45 * self.rate { return; }
        if self.count % LANE == 0 { self.eights.push(Eight::default()); }
        let (k, e) = (self.count % LANE, self.eights.last_mut().expect("just made"));
        let keep = (-PI * hz / (q * self.rate)).exp();
        let (sin, cos) = (TAU * hz / self.rate).sin_cos();
        // At its own pitch it grows until it loses as much as it gets.
        (e.cos[k], e.sin[k], e.takes[k]) = (cos * keep, sin * keep, gain * 2.0 * (1.0 - keep));
        (e.left[k], e.right[k]) = sides(pan);
        self.count += 1;
    }

    pub fn reset(&mut self) {
        for e in &mut self.eights { (e.re, e.im) = ([0.0; LANE], [0.0; LANE]); }
    }

    /// Adds what it makes of `x` to both sides.
    pub fn run(&mut self, x: &[f32], left: &mut [f32], right: &mut [f32]) {
        let frames = x.len().min(left.len()).min(right.len()).min(LONGEST);
        let mut sums = [[[0f32; LANE]; 2]; LONGEST];
        for e in &mut self.eights {
            let (mut re, mut im) = (e.re, e.im);
            for (x, [l, r]) in x[..frames].iter().zip(&mut sums) {
                for k in 0..LANE {
                    let a = re[k] * e.cos[k] - im[k] * e.sin[k] + x * e.takes[k];
                    let b = re[k] * e.sin[k] + im[k] * e.cos[k];
                    (re[k], im[k]) = (a, b);
                    l[k] += b * e.left[k];
                    r[k] += b * e.right[k];
                }
            }
            for k in 0..LANE {
                let here = (re[k].abs() + im[k].abs()) > 1e-15;
                (e.re[k], e.im[k]) = if here { (re[k], im[k]) } else { (0.0, 0.0) };
            }
        }
        for (i, [l, r]) in sums[..frames].iter().enumerate() {
            left[i] += l.iter().sum::<f32>();
            right[i] += r.iter().sum::<f32>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::{level_at, sine};

    #[test]
    fn a_plank_answers_at_its_own_pitch_with_its_gain() {
        for rate in [44_100.0, 96_000.0] {
            let heard = |hz: f64| {
                let mut w = Wood::new(rate, &[(200.0, 20.0, 0.7, 0.0)]);
                let x = sine(hz, 0.5, rate as usize, rate);
                let (mut l, mut r) = (vec![0.0; x.len()], vec![0.0; x.len()]);
                for ((x, l), r) in x.chunks(64).zip(l.chunks_mut(64)).zip(r.chunks_mut(64)) { w.run(x, l, r); }
                level_at(&l[rate as usize / 2..], hz, rate) / 0.5
            };
            let own = heard(200.0);
            assert!((own - 0.7).abs() < 0.02, "{rate}: {own}");
            assert!(heard(400.0) < 0.05 && heard(100.0) < 0.05);
        }
    }

    #[test]
    fn grain_is_wide_and_rings_out() {
        let mut w = Wood::new(48_000.0, &[]).grain(500.0, 5_000.0, 40, 20.0, 0.5, 3.0, 7);
        let mut x = vec![0.0; 9_600];
        x[0] = 1.0;
        let (mut l, mut r) = (vec![0.0; x.len()], vec![0.0; x.len()]);
        for ((x, l), r) in x.chunks(64).zip(l.chunks_mut(64)).zip(r.chunks_mut(64)) { w.run(x, l, r); }
        let size = |v: &[f32]| v.iter().map(|x| x * x).sum::<f32>();
        let same = l.iter().zip(&r).map(|(a, b)| a * b).sum::<f32>() / (size(&l) * size(&r)).sqrt();
        assert!((-0.2..0.9).contains(&same), "{same}");
        assert!(size(&l[4_800..]) < 1e-6 * size(&l));
        w.reset();
        let (mut a, mut b) = ([0.0; 64], [0.0; 64]);
        w.run(&[0.0; 64], &mut a, &mut b);
        assert_eq!((a, b), ([0.0; 64], [0.0; 64]));
    }
}
