// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Saw teeth that run beside each other, and the filter behind them: what the suite's synthesizers are made of.
//!
//! The corner of a wave that jumps is replaced by the one a cubic B-spline draws over four samples, at twice the host's
//! rate, and the way back down is [`Half`]: what folds back stays 70 dB under the note (V. Välimäki, J. Pekonen and
//! J. Nam, "Perceptually informed synthesis of bandlimited classical waveforms using integrated polynomial
//! interpolation", JASA 131(1), 2012). Eight of them cost little more than one.

use aq_dsp::filter::{Svf, SvfParams};
use aquila_synths::half::Half;

/// Eight waves side by side.
pub const LANES: usize = 8;

#[derive(Clone, Copy, Debug, Default)]
pub struct Saws { pub phase: [f32; LANES] }

/// The wave at `phase` that goes `step` further with every sample: up from -1 to 1, and down at once.
#[inline(always)]
fn tooth(phase: f32, step: f32, turn: f32) -> f32 {
    let (after, before) = (phase * turn, (1.0 - phase) * turn);
    let four = |v: f32| { let v = v.max(0.0); let q = v * v; q * q };
    let _ = step;
    2.0 * phase - 1.0 + (four(2.0 - after) - 4.0 * four(1.0 - after) - four(2.0 - before) + 4.0 * four(1.0 - before)) * (1.0 / 12.0)
}

/// One wave alone, for who needs the phase itself: a saw at 0, a pulse of half its length at 1.
#[inline]
pub fn wave(phase: f32, step: f32, square: f32) -> f32 {
    let turn = 1.0 / step.max(1e-7);
    let other = if phase >= 0.5 { phase - 0.5 } else { phase + 0.5 };
    tooth(phase, step, turn) - square * tooth(other, step, turn)
}

impl Saws {
    /// Where they begin: a number of its own for each, from 0 to 1.
    pub fn start(&mut self, chance: impl Fn(u32) -> f32) { for (k, p) in self.phase.iter_mut().enumerate() { *p = chance(k as u32 + 1).clamp(0.0, 0.999); } }

    /// All of them one sample on. `steps`: how much of its wave each goes in a sample; below a half.
    #[inline]
    pub fn next(&mut self, steps: &[f32; LANES], turns: &[f32; LANES], square: f32) -> [f32; LANES] {
        let mut out = [0.0f32; LANES];
        for k in 0..LANES {
            let p = self.phase[k] + steps[k];
            let p = p - if p >= 1.0 { 1.0 } else { 0.0 };
            self.phase[k] = p;
            out[k] = tooth(p, steps[k], turns[k]);
        }
        if square > 0.0 {
            for k in 0..LANES {
                let p = self.phase[k] + 0.5;
                let p = p - if p >= 1.0 { 1.0 } else { 0.0 };
                out[k] -= square * tooth(p, steps[k], turns[k]);
            }
        }
        out
    }
}

/// How far each of them goes in a sample at twice `rate`, and one over it, for their pitches in hertz.
pub fn steps(hertz: &[f32; LANES], rate: f32) -> ([f32; LANES], [f32; LANES]) {
    let steps = hertz.map(|hz| (hz / (2.0 * rate)).clamp(1e-7, 0.45));
    (steps, steps.map(|s| 1.0 / s))
}

/// A low-pass of 24 dB an octave for two sides: two of 12 dB, of which the second resonates. Linear, so that it can be
/// swept at every sample without anything folding back.
#[derive(Clone, Copy, Debug, Default)]
pub struct Steep { one: [Svf; 2], two: [Svf; 2] }

/// Where a [`Steep`] stands.
#[derive(Clone, Copy, Debug)]
pub struct At { one: SvfParams, two: SvfParams, level: f32 }

impl At {
    /// `resonance` from 0 to 1. The more it resonates the less of the rest comes through, as in a real one, but not so
    /// much that a bass loses its weight.
    pub fn new(rate: f32, hz: f32, resonance: f32) -> At {
        let (hz, r) = (hz.clamp(16.0, 0.46 * rate), resonance.clamp(0.0, 1.0));
        At { one: SvfParams::new(rate, hz, 0.54 + 0.16 * r), two: SvfParams::new(rate, hz, 1.31 * (13.0f32 / 1.31).powf(r * r)), level: 1.0 / (1.0 + 1.1 * r * r) }
    }
}

impl Steep {
    pub fn reset(&mut self) { *self = Steep::default(); }

    #[inline]
    pub fn run(&mut self, side: usize, x: f32, at: &At) -> f32 {
        at.level * self.two[side].process_with(self.one[side].process_with(x, &at.one).low, &at.two).low
    }
}

/// From twice the rate to the host's, for two sides.
#[derive(Clone, Copy, Debug, Default)]
pub struct Down(Half, Half);

impl Down {
    #[inline]
    pub fn run(&mut self, first: (f32, f32), second: (f32, f32)) -> (f32, f32) { (self.0.down(first.0, second.0), self.1.down(first.1, second.1)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::folded_db;

    fn sound(hz: f32, rate: f32, square: f32) -> Vec<f32> {
        let (mut saws, mut down) = (Saws::default(), Down::default());
        let (steps, turns) = steps(&[hz; LANES], rate);
        (0..rate as usize).map(|_| { let (a, b) = (saws.next(&steps, &turns, square)[0], saws.next(&steps, &turns, square)[0]); down.run((a, a), (b, b)).0 }).collect()
    }

    #[test]
    fn nothing_folds_back() {
        for rate in [44_100.0, 48_000.0] {
            for hz in [110.3, 440.7, 1_760.9, 3_520.3, 5_001.7] {
                for square in [0.0, 1.0] {
                    let folded = folded_db(&sound(hz, rate, square)[4_096..], f64::from(hz), rate);
                    assert!(folded < -62.0, "{hz} Hz at {rate}, square {square}: {folded:.1} dB");
                }
            }
        }
    }

    #[test]
    fn a_saw_has_all_overtones_and_a_square_every_other() {
        let part = |v: &[f32], hz: f32| crate::audit::db(crate::audit::level_at(v, f64::from(hz), 48_000.0)) as f32;
        let (saw, square) = (sound(200.0, 48_000.0, 0.0), sound(200.0, 48_000.0, 1.0));
        for k in [2.0f32, 3.0, 10.0, 31.0] {
            let want = -20.0 * k.log10();
            let is = part(&saw[9_600..], 200.0 * k) - part(&saw[9_600..], 200.0);
            assert!((is - want).abs() < 0.8, "overtone {k}: {is:.1} dB, not {want:.1}");
        }
        assert!(part(&square[9_600..], 400.0) - part(&square[9_600..], 200.0) < -70.0);
    }

    #[test]
    fn the_filter_falls_by_24_db_and_keeps_the_bass_when_it_resonates() {
        let through = |hz: f32, resonance: f32| {
            let (mut f, at) = (Steep::default(), At::new(48_000.0, 1_000.0, resonance));
            let v: Vec<f32> = (0..48_000).map(|i| f.run(0, (std::f32::consts::TAU * hz * i as f32 / 48_000.0).sin(), &at)).collect();
            20.0 * v[24_000..].iter().fold(0.0f32, |a, x| a.max(x.abs())).log10()
        };
        assert!((through(2_000.0, 0.0) - through(4_000.0, 0.0) - 24.0).abs() < 2.0);
        assert!(through(60.0, 1.0) > -7.0 && through(1_000.0, 1.0) > 10.0, "{:.1} {:.1}", through(60.0, 1.0), through(1_000.0, 1.0));
        assert!((through(60.0, 0.0)).abs() < 0.3 && through(1_000.0, 0.0) > -7.0);
    }
}
