// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The last stage of every AQ instrument: its level beside AQUILA's other instruments, nothing that pushes the speakers
//! off their centre, and never a sample over full scale.
//!
//! `tests/levels_and_silence.rs` plays every factory preset against the same marks.

use aq_dsp::math::{db_to_lin, flush, soft_limit, DcBlocker, Smoother};

/// Up to here (-3 dBFS) a sample passes as it is; louder ones bend and stay under -1 dBFS.
const KNEE: f32 = 0.7;
const TOP: f32 = 0.885;
/// The deepest 808 (25 Hz) keeps all but a third of a dB, and what an envelope leaves off centre is gone.
const CENTRE_HZ: f32 = 7.0;

pub struct Finish {
    trim: f32,
    output: Smoother,
    centre: [DcBlocker; 2],
}

impl Finish {
    /// `trim_db` brings the instrument as it opens to one note at about -23 dB (the loudest 100 ms at velocity 0.8).
    pub fn new(rate: f32, trim_db: f32) -> Self {
        Self { trim: db_to_lin(trim_db), output: Smoother::one_pole(rate, 15.0, 1.0), centre: [DcBlocker::new(rate, CENTRE_HZ); 2] }
    }

    /// The Output knob, for an instrument that has no gain of its own before this stage. Up it goes more slowly than down:
    /// with a louder preset the sound of the one before fades first, and is not pushed up on its way.
    pub fn set_output(&mut self, db: f32) {
        let to = db_to_lin(db);
        self.output.set_target_with_time(to, if to > self.output.value() { 45.0 } else { 15.0 });
    }

    /// At once where it is going: for when nothing sounds.
    pub fn settle(&mut self) { self.output.jump(self.output.target()); }

    pub fn reset(&mut self) {
        self.settle();
        self.centre.iter_mut().for_each(DcBlocker::reset);
    }

    #[inline]
    pub fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let gain = self.trim * self.output.next_value();
        let [l, r] = &mut self.centre;
        let side = |dc: &mut DcBlocker, x: f32| flush(soft_limit(dc.process(flush(x * gain)), KNEE, TOP));
        (side(l, left), side(r, right))
    }
}

/// What went into a [`Finish`] with its output at 0 dB, from what came out while nothing was loud enough to bend: for the
/// tests that look at the very samples an instrument makes.
pub fn undone(out: &[f32], rate: f32, trim_db: f32) -> Vec<f32> {
    let keep = 1.0 - std::f64::consts::TAU * f64::from(CENTRE_HZ) / f64::from(rate);
    let (mut before, mut was, mut held) = (0.0, 0.0, 0.0);
    out.iter()
        .map(|&y| {
            before += f64::from(y) - keep * was;
            was = f64::from(y);
            // A held sample comes back as one number.
            let x = (before / f64::from(db_to_lin(trim_db))) as f32;
            if (x - held).abs() > 1e-5 { held = x; }
            held
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_trims_centres_and_never_reaches_full_scale() {
        let mut f = Finish::new(48_000.0, -6.0);
        let mut last = (0.0, 0.0);
        // A quiet tone that stands off centre comes out centred and 6 dB softer.
        let tone = |i: usize| (i as f32 * 0.0288).sin() * 0.2;
        let (mut mean, mut top) = (0f64, 0f32);
        for i in 0..96_000 {
            last = f.process(tone(i) + 0.1, tone(i) + 0.1);
            if i >= 48_000 { mean += f64::from(last.0) / 48_000.0; top = top.max(last.0.abs()); }
        }
        assert!(mean.abs() < 1e-4 && (top - 0.1).abs() < 0.002, "{mean} {top}");
        assert_eq!(last.0, last.1);
        for x in [1.0, 30.0, -500.0, f32::NAN, f32::INFINITY] {
            let (l, r) = f.process(x, -x);
            assert!(l.abs() < 0.8913 && r.abs() < 0.8913, "{x}: {l} {r}");
        }
        f.reset();
        assert_eq!(f.process(0.0, 0.0), (0.0, 0.0));
        f.reset();
        let steps: Vec<f32> = (0..48_000).map(|i| ((i / 7 * 31) % 9) as f32 * 0.05).collect();
        let out: Vec<f32> = steps.iter().map(|x| f.process(*x, 0.0).0).collect();
        assert!(undone(&out, 48_000.0, -6.0).iter().zip(&steps).all(|(a, b)| (a - b).abs() < 2e-5));
    }
}
