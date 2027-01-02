// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Partials that ring down. A string, a bar, a tine or a skin that is let go is the sum of its modes, each with a pitch,
//! a strength and a time of its own, so this is exact where a delay loop only comes close: any stiffness, any damping,
//! the same sound at every sample rate (J. O. Smith III, *Physical Audio Signal Processing*, CCRMA; N. Fletcher and
//! T. D. Rossing, *The Physics of Musical Instruments*). Each mode is a number that turns and shrinks; eight turn at a
//! time.

use std::f32::consts::{FRAC_PI_4, TAU};

pub(super) const LANE: usize = 8;
pub(super) type Lane = [f32; LANE];
/// The longest stretch that is asked for at once.
pub const LONGEST: usize = 64;
/// ln(1000): 60 dB.
const SIXTY: f32 = 6.907_755;
/// Under this a mode is over (-120 dB).
const QUIET: f32 = 1e-6;

/// What a mode keeps from one sample to the next when it is 60 dB softer after `seconds`.
pub fn keep(seconds: f32, rate: f32) -> f32 {
    (-SIXTY / (seconds.max(1e-4) * rate)).exp()
}

/// Left and right of a place from -1 to 1, as loud everywhere; 1 and 1 in the middle.
pub fn sides(pan: f32) -> (f32, f32) {
    let (r, l) = ((pan.clamp(-1.0, 1.0) + 1.0) * FRAC_PI_4).sin_cos();
    (l * std::f32::consts::SQRT_2, r * std::f32::consts::SQRT_2)
}

#[derive(Clone, Copy, Default)]
struct Eight {
    re: Lane,
    im: Lane,
    cos: Lane,
    sin: Lane,
    left: Lane,
    right: Lane,
    hz: Lane,
    keep: Lane,
}

#[derive(Clone)]
pub struct Modes {
    rate: f32,
    eights: Vec<Eight>,
    count: usize,
    /// The eights that still sound; the last ones, with the highest partials, go first.
    live: usize,
    bent: f32,
    loud: f32,
}

impl Modes {
    /// Room for `most` of them, for good: nothing here asks for memory later.
    pub fn new(rate: f32, most: usize) -> Modes {
        Modes { rate, eights: vec![Eight::default(); most.div_ceil(LANE)], count: 0, live: 0, bent: 1.0, loud: 0.0 }
    }

    /// How far its strongest mode swings now.
    pub fn loud(&self) -> f32 {
        self.loud
    }

    pub fn clear(&mut self) {
        (self.count, self.live, self.bent, self.loud) = (0, 0, 1.0, 0.0);
    }

    pub fn count(&self) -> usize {
        self.count
    }

    /// One more, from its first swing on: `seconds` until it is 60 dB softer, `pan` from -1 to 1. Those that nobody can
    /// hear are left out.
    pub fn add(&mut self, hz: f32, seconds: f32, level: f32, pan: f32) {
        if !(hz > 8.0 && hz < 0.46 * self.rate && hz < 21_000.0) || !(level.abs() > 1e-6) || self.count >= self.eights.len() * LANE {
            return;
        }
        let (e, k) = (&mut self.eights[self.count / LANE], self.count % LANE);
        if k == 0 { *e = Eight::default(); }
        let keep = keep(seconds, self.rate);
        let (sin, cos) = (TAU * hz / self.rate).sin_cos();
        (e.re[k], e.im[k], e.cos[k], e.sin[k], e.hz[k], e.keep[k]) = (level, 0.0, cos * keep, sin * keep, hz, keep);
        (e.left[k], e.right[k]) = sides(pan);
        self.count += 1;
        self.live = self.count.div_ceil(LANE);
    }

    /// One that swells before it rings: it takes about `rise` seconds to its loudest.
    pub fn bloom(&mut self, hz: f32, seconds: f32, rise: f32, level: f32, pan: f32) {
        self.add(hz, seconds, level, pan);
        self.add(hz, rise.min(0.5 * seconds), -level, pan);
    }

    /// All of them so much higher or lower than they were struck.
    pub fn bend(&mut self, ratio: f32) {
        if (ratio - self.bent).abs() < 2e-6 * self.bent { return; }
        self.bent = ratio;
        for e in &mut self.eights[..self.live] {
            for k in 0..LANE {
                let hz = e.hz[k] * ratio;
                let keep = if hz < 0.49 * self.rate { e.keep[k] } else { 0.0 };
                let (sin, cos) = (TAU * hz / self.rate).sin_cos();
                (e.cos[k], e.sin[k]) = (cos * keep, sin * keep);
            }
        }
    }

    /// Something touches it: each partial also loses 60 dB in the seconds that `of` its pitch says.
    pub fn damp(&mut self, of: impl Fn(f32) -> f32) {
        for e in &mut self.eights[..self.live] {
            for k in 0..LANE {
                let more = if e.hz[k] > 0.0 { keep(of(e.hz[k]), self.rate) } else { 0.0 };
                (e.cos[k], e.sin[k], e.keep[k]) = (e.cos[k] * more, e.sin[k] * more, e.keep[k] * more);
            }
        }
    }

    /// Adds the next frames to both sides. False once nothing of it can be heard.
    pub fn run(&mut self, left: &mut [f32], right: &mut [f32]) -> bool {
        let frames = left.len().min(right.len()).min(LONGEST);
        let mut sums = [[[0f32; LANE]; 2]; LONGEST];
        for e in &mut self.eights[..self.live] {
            let (mut re, mut im) = (e.re, e.im);
            for [l, r] in &mut sums[..frames] {
                for k in 0..LANE {
                    let x = re[k] * e.cos[k] - im[k] * e.sin[k];
                    let y = re[k] * e.sin[k] + im[k] * e.cos[k];
                    (re[k], im[k]) = (x, y);
                    l[k] += y * e.left[k];
                    r[k] += y * e.right[k];
                }
            }
            (e.re, e.im) = (re, im);
        }
        for (i, [l, r]) in sums[..frames].iter().enumerate() {
            left[i] += l.iter().sum::<f32>();
            right[i] += r.iter().sum::<f32>();
        }
        self.settle()
    }

    /// The same for one ear, for what goes on into something that bends it.
    pub fn run_mono(&mut self, out: &mut [f32]) -> bool {
        let frames = out.len().min(LONGEST);
        let mut sums = [[0f32; LANE]; LONGEST];
        for e in &mut self.eights[..self.live] {
            let (mut re, mut im) = (e.re, e.im);
            for sum in &mut sums[..frames] {
                for k in 0..LANE {
                    let x = re[k] * e.cos[k] - im[k] * e.sin[k];
                    let y = re[k] * e.sin[k] + im[k] * e.cos[k];
                    (re[k], im[k]) = (x, y);
                    sum[k] += y;
                }
            }
            (e.re, e.im) = (re, im);
        }
        for (o, sum) in out.iter_mut().zip(&sums[..frames]) { *o += sum.iter().sum::<f32>(); }
        self.settle()
    }

    /// Lets go of what has rung out.
    fn settle(&mut self) -> bool {
        let mut live = 0;
        self.loud = 0.0;
        for (i, e) in self.eights[..self.live].iter_mut().enumerate() {
            let mut loud = 0f32;
            for k in 0..LANE {
                let size = e.re[k].abs() + e.im[k].abs();
                // Too small for the processor to be quick about it.
                if size < 1e-15 { (e.re[k], e.im[k]) = (0.0, 0.0); }
                loud = loud.max(size);
            }
            if loud > QUIET { live = i + 1; }
            self.loud = self.loud.max(loud);
        }
        self.live = live;
        live > 0
    }
}

/// One string that can be struck again while it rings: the finger that does so ends what it did before.
pub struct Twin { pub now: Modes, before: Modes, ringing: bool }

impl Twin {
    pub fn new(rate: f32, most: usize) -> Twin { Twin { now: Modes::new(rate, most), before: Modes::new(rate, most), ringing: false } }

    /// An empty string to fill. What still rings of the last one goes within `seconds`.
    pub fn fresh(&mut self, seconds: f32) -> &mut Modes {
        std::mem::swap(&mut self.now, &mut self.before);
        self.before.damp(|_| seconds);
        self.ringing = true;
        self.now.clear();
        &mut self.now
    }

    pub fn clear(&mut self) {
        self.now.clear();
        self.before.clear();
        self.ringing = false;
    }

    pub fn run(&mut self, left: &mut [f32], right: &mut [f32]) -> bool {
        if self.ringing { self.ringing = self.before.run(left, right); }
        self.now.run(left, right) | self.ringing
    }

    /// How far it swings now.
    pub fn loud(&self) -> f32 { self.now.loud() }

    pub fn run_mono(&mut self, out: &mut [f32]) -> bool {
        if self.ringing { self.ringing = self.before.run_mono(out); }
        self.now.run_mono(out) | self.ringing
    }
}

/// What a string is, as the one who strikes or plucks it finds it.
#[derive(Clone, Copy, Debug)]
pub struct Strung {
    pub hz: f32,
    /// How much its stiffness raises the higher partials (the B of `n f sqrt(1 + B n^2)`).
    pub stiff: f32,
    /// Where it is struck or plucked, as a part of its length from the bridge; 0: its end itself moves, and every partial
    /// gets the same.
    pub at: f32,
    /// How wide that is: 0 a point, 0.1 a soft thumb. Evens out the partials that the place would leave out.
    pub wide: f32,
    /// Above this pitch the blow is softer than a hard one, by `steep` times 6 dB an octave.
    pub corner: f32,
    pub steep: f32,
    /// Seconds until the lowest partial is 60 dB softer.
    pub seconds: f32,
    /// How much sooner the high ones end: seconds at 1 kHz if nothing else took their strength.
    pub bright_seconds: f32,
}

impl Strung {
    pub fn pitch(&self, n: f32) -> f32 {
        // The string as it is tuned: its first partial is at `hz`.
        self.hz * n * ((1.0 + self.stiff * n * n) / (1.0 + self.stiff)).sqrt()
    }

    /// Strength of partial `n` before anything hears it.
    pub fn level(&self, n: f32) -> f32 {
        let hz = self.pitch(n);
        let comb = if self.at > 0.0 { (std::f32::consts::PI * n * self.at).sin().abs() } else { 1.0 };
        let comb = comb + (0.35 * (n * self.wide).min(1.0)) * (1.0 - comb);
        comb * (1.0 + (hz / self.corner).powi(2)).powf(-0.5 * self.steep)
    }

    /// Seconds of a partial at this pitch: what the ends take is the same for all, air and the string's own friction
    /// take more the faster it moves (A. Chaigne and A. Askenfelt, JASA 95, 1994).
    pub fn seconds(&self, hz: f32) -> f32 {
        let low = (self.hz / 1_000.0).powi(2);
        1.0 / (1.0 / self.seconds + ((hz / 1_000.0).powi(2) - low).max(0.0) / self.bright_seconds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::{cents_over, exact_pitch, level_at};

    fn ring(rate: f32, seconds: f32, set: impl Fn(&mut Modes)) -> Vec<f32> {
        let mut m = Modes::new(rate, 64);
        set(&mut m);
        let (mut l, mut r) = (vec![0.0; (seconds * rate) as usize], vec![0.0; (seconds * rate) as usize]);
        for (l, r) in l.chunks_mut(64).zip(r.chunks_mut(64)) { m.run(l, r); }
        l
    }

    #[test]
    fn a_mode_has_the_pitch_the_level_and_the_time_it_was_given() {
        for rate in [44_100.0, 96_000.0, 192_000.0] {
            let v = ring(rate, 1.2, |m| m.add(440.0, 2.0, 0.5, 0.0));
            let off = cents_over(exact_pitch(&v[..(0.5 * rate) as usize], rate, 440.0), 440.0);
            assert!(off.abs() < 0.1, "{off} cents");
            let second = |at: f32| level_at(&v[(at * rate) as usize..((at + 0.1) * rate) as usize], 440.0, rate);
            let lost = 20.0 * (second(0.0) / second(1.0)).log10();
            assert!((lost - 30.0).abs() < 0.2, "{rate}: {lost} dB in a second");
            assert!((v.iter().fold(0f32, |a, x| a.max(x.abs())) - 0.5).abs() < 0.01);
        }
    }

    #[test]
    fn it_bends_without_a_step_and_ends() {
        let rate = 48_000.0;
        let mut m = Modes::new(rate, 16);
        m.add(200.0, 4.0, 0.5, 0.0);
        let (mut all, mut n) = (Vec::new(), 0);
        loop {
            let (mut l, mut r) = ([0.0; 64], [0.0; 64]);
            m.bend(1.0 + 0.5 * (n as f32 / 200.0).min(1.0));
            let more = m.run(&mut l, &mut r);
            all.extend(l);
            n += 1;
            if n == 400 { m.damp(|_| 0.1); }
            if !more { break; }
            assert!(n < 2_000, "it never ends");
        }
        let jump = all.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0f32, f32::max);
        assert!(jump < 0.5 * TAU * 300.0 / rate * 1.05, "{jump}");
        let off = cents_over(exact_pitch(&all[14_000..24_000], rate, 300.0), 300.0);
        assert!(off.abs() < 0.2, "{off} cents");
    }

    #[test]
    fn what_cannot_be_heard_is_left_out() {
        let mut m = Modes::new(48_000.0, 8);
        m.add(23_000.0, 1.0, 1.0, 0.0);
        m.add(f32::NAN, 1.0, 1.0, 0.0);
        m.add(100.0, 1.0, 0.0, 0.0);
        assert_eq!(m.count(), 0);
        for k in 0..20 { m.add(100.0 + k as f32, 1.0, 1.0, 0.0); }
        assert_eq!(m.count(), 8);
    }

    #[test]
    fn a_string_is_stiff_and_its_high_partials_end_first() {
        let s = Strung { hz: 100.0, stiff: 4e-4, at: 0.125, wide: 0.0, corner: 1_000.0, steep: 2.0, seconds: 8.0, bright_seconds: 2.0 };
        assert!((s.pitch(1.0) - 100.0).abs() < 1e-3);
        assert!((s.pitch(10.0) - 1_019.6).abs() < 0.5, "{}", s.pitch(10.0));
        assert!(s.level(8.0) < 1e-3, "the place where it is struck leaves the eighth out");
        assert!((s.seconds(100.0) - 8.0).abs() < 1e-3 && s.seconds(2_000.0) < 0.5);
    }
}
