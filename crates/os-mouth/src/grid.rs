// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! Putting heard hits on a swing grid.
//!
//! One step is `1 / steps` of a beat: `steps = 4` is sixteenth notes in 4/4, `steps = 3` triplets and `steps = 2`
//! eighths. Swing delays every second step of a pair: `swing` runs from 0 (straight) to 1, where the second step comes
//! 75 % of the way through the pair (a dotted feel); `swing = 2/3` gives the usual triplet swing of 2/3 + 1/3. A hit
//! lands on the nearest step and `off` records how early or late it was; the hit is not thrown away for being late.

use crate::{Hit, Kind};

/// One hit placed on the grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Step {
    /// Step number from the start of the take, 0 is the first step.
    pub step: u32,
    /// Time of the step the hit was placed on, in seconds.
    pub at: f64,
    /// The kind of the hit.
    pub kind: Kind,
    /// How loud the hit was, 0..=1 (as in [`Hit::loud`]).
    pub loud: f32,
    /// How sure the kind is, 0..=1 (as in [`Hit::sure`]).
    pub sure: f32,
    /// Heard time minus step time, in seconds; negative when the hit was early, positive when it was late.
    pub off: f64,
}

/// Where step `k` sits on the swung grid, in seconds.
pub fn step_time(k: u32, step_s: f64, swing: f64) -> f64 {
    let base = k as f64 * step_s;
    if k % 2 == 1 { base + swing * step_s * 0.5 } else { base }
}

/// Place `hits` on the grid.
///
/// `bpm` is the tempo, `steps` how many steps fit in one beat, `swing` from 0 to 1 (see the module notes; values
/// outside are clamped, a non-finite value is treated as straight). An invalid tempo or zero steps gives no steps.
/// The result is in grid order; hits on the same step keep their heard order.
pub fn grid(hits: &[Hit], bpm: f64, steps: u32, swing: f32) -> Vec<Step> {
    if hits.is_empty() || !(bpm > 0.0) || !bpm.is_finite() || steps == 0 {
        return Vec::new();
    }
    let step_s = 60.0 / (bpm * steps as f64);
    if !(step_s > 0.0) || !step_s.is_finite() {
        return Vec::new();
    }
    let swing = if swing.is_finite() { swing.clamp(0.0, 1.0) as f64 } else { 0.0 };
    let mut out: Vec<(u32, f64, usize, Step)> = Vec::with_capacity(hits.len());
    for (order, h) in hits.iter().enumerate() {
        let t = if h.at.is_finite() { h.at.max(0.0) } else { 0.0 };
        // Step indices near the rough position; swing moves an odd step at most half a step later.
        let guess = (t / step_s).floor().max(0.0);
        let base = guess.min(1.0e9) as u32;
        let lo = base.saturating_sub(2);
        let hi = base.saturating_add(2);
        let mut best_k = lo;
        let mut best_d = f64::INFINITY;
        for k in lo..=hi {
            let g = step_time(k, step_s, swing);
            let d = (t - g).abs();
            if d < best_d - 1e-15 {
                best_d = d;
                best_k = k;
            }
        }
        let g = step_time(best_k, step_s, swing);
        let off = t - g;
        let sure = if h.sure.is_finite() { h.sure.clamp(0.0, 1.0) } else { 0.0 };
        let loud = if h.loud.is_finite() { h.loud.clamp(0.0, 1.0) } else { 0.0 };
        out.push((
            best_k,
            g,
            order,
            Step { step: best_k, at: g, kind: h.kind, loud, sure, off },
        ));
    }
    out.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(a.1.total_cmp(&b.1))
            .then(a.2.cmp(&b.2))
    });
    out.into_iter().map(|(_, _, _, s)| s).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(at: f64, kind: Kind) -> Hit {
        Hit { at, kind, loud: 0.5, sure: 0.8 }
    }

    #[test]
    fn straight_sixteenths_land_on_the_right_step() {
        // 120 bpm, 4 steps per beat: one step is 0.125 s.
        let hits = [hit(0.128, Kind::Hat), hit(0.252, Kind::Snare), hit(0.501, Kind::Kick), hit(0.0, Kind::Kick)];
        let steps = grid(&hits, 120.0, 4, 0.0);
        assert_eq!(steps.len(), 4);
        let got: Vec<(u32, f64)> = steps.iter().map(|s| (s.step, s.at)).collect();
        assert_eq!(got, vec![(0, 0.0), (1, 0.125), (2, 0.25), (4, 0.5)]);
        for s in &steps {
            assert!(s.off.abs() <= 0.0625 + 1e-9, "off {}", s.off);
        }
        // The heard time is the step time plus the offset.
        let snare = steps.iter().find(|s| s.kind == Kind::Snare).unwrap();
        assert!((snare.at + snare.off - 0.252).abs() < 1e-12);
    }

    #[test]
    fn swing_delays_only_the_second_step_of_each_pair() {
        // 120 bpm, 2 steps per beat: one step 0.25 s. swing 0.5 delays each odd step by 0.25 * 0.5 * 0.5 = 0.0625 s.
        let hits = [hit(0.0, Kind::Kick), hit(0.3125, Kind::Hat), hit(0.5, Kind::Kick), hit(0.8125, Kind::Hat)];
        let steps = grid(&hits, 120.0, 2, 0.5);
        let got: Vec<(u32, f64, f64)> = steps.iter().map(|s| (s.step, s.at, s.off)).collect();
        assert_eq!(got, vec![(0, 0.0, 0.0), (1, 0.3125, 0.0), (2, 0.5, 0.0), (3, 0.8125, 0.0)]);
        // With full swing (1.0) the odd step moves half a step later: 0.375 s and 0.875 s.
        let full: Vec<f64> = grid(&hits, 120.0, 2, 1.0).iter().map(|s| s.at).collect();
        assert_eq!(full, vec![0.0, 0.375, 0.5, 0.875]);
        // Triplet swing is 2/3: 0.25 + (2/3) * 0.125 = 1/3 s.
        let trip: Vec<f64> = grid(&hits, 120.0, 2, 2.0 / 3.0).iter().map(|s| s.at).collect();
        assert!((trip[1] - 1.0 / 3.0).abs() < 1e-6, "{trip:?}");
    }

    #[test]
    fn late_hits_go_to_later_steps_and_off_records_them() {
        // 60 bpm, 1 step per beat: steps every second.
        let hits = [hit(0.42, Kind::Snare), hit(1.49, Kind::Kick)];
        let steps = grid(&hits, 60.0, 1, 0.0);
        assert_eq!(steps[0].step, 0);
        assert!((steps[0].off - 0.42).abs() < 1e-12);
        assert_eq!(steps[1].step, 1);
        assert!((steps[1].off - 0.49).abs() < 1e-12);
    }

    #[test]
    fn a_triplet_grid_uses_three_steps_per_beat() {
        // 120 bpm, 3 steps per beat: steps every 1/6 s.
        let hits = [hit(1.0 / 6.0, Kind::Kick), hit(2.0 / 6.0, Kind::Hat), hit(3.0 / 6.0, Kind::Open)];
        let steps = grid(&hits, 120.0, 3, 0.0);
        let got: Vec<u32> = steps.iter().map(|s| s.step).collect();
        assert_eq!(got, vec![1, 2, 3]);
        assert!(steps.iter().all(|s| s.off.abs() < 1e-9));
    }

    #[test]
    fn bad_input_gives_nothing_and_never_panics() {
        let h = [hit(0.3, Kind::Kick)];
        assert!(grid(&[], 120.0, 4, 0.0).is_empty());
        assert!(grid(&h, 0.0, 4, 0.0).is_empty());
        assert!(grid(&h, -5.0, 4, 0.0).is_empty());
        assert!(grid(&h, f64::NAN, 4, 0.0).is_empty());
        assert!(grid(&h, 120.0, 0, 0.0).is_empty());
        // Bad swing is treated as straight; huge times do not shake.
        let a = grid(&[hit(0.25, Kind::Kick)], 120.0, 2, f32::NAN);
        assert_eq!(a.len(), 1);
        assert_eq!(a[0].step, 1);
        let b = grid(&[hit(1e12, Kind::Kick)], 120.0, 4, 0.5);
        assert_eq!(b.len(), 1);
        assert!(b[0].step > 0);
    }

    #[test]
    fn the_same_hits_give_the_same_steps() {
        let hits = [hit(0.31, Kind::Kick), hit(0.44, Kind::Hat), hit(0.63, Kind::Snare)];
        assert_eq!(grid(&hits, 126.0, 4, 0.35), grid(&hits, 126.0, 4, 0.35));
    }
}
