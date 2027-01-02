// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA
//
// Small numbers shared by the DJ engine: decibels, limits, smooth ramps and the crossfader curves.
// Sources: R. Bristow-Johnson, "Cookbook formulae for audio EQ biquad filter coefficients" (the
// Audio EQ Cookbook); standard DJ mixer crossfader practice (a smooth blend, a constant-power blend
// and a quick "cut" curve).

/// Part-gain ramp: 5 ms, linear, as asked for the per-part gains.
pub const GAIN_RAMP_MS: f64 = 5.0;
/// Declick time for cue, seek and mode jumps: the output fades to zero, the playhead jumps at zero
/// and the output fades back in.
pub const DECLICK_MS: f64 = 4.0;
/// Shortest fade used at a loop wrap, before it is shortened further for very short loops.
pub const LOOP_FADE_MS: f64 = 3.0;
/// Nudge range: a full nudge is 2 % faster or slower than the pitch fader.
pub const NUDGE_SPAN: f64 = 0.02;
/// Continuous sync corrects the phase when it is farther than this from lock.
pub const SYNC_PHASE_TOLERANCE_SECONDS: f64 = 0.00025;
/// Lowest and highest part of the musical pitch scale we allow as a tempo.
pub const MIN_BPM: f64 = 40.0;
/// Highest tempo we allow as a tempo.
pub const MAX_BPM: f64 = 300.0;

/// Effective EQ gain when a band is killed: -96 dB, comfortably under the -60 dB the task asks,
/// even in the transition skirts of the low and high shelves.
pub const KILL_DB: f32 = -96.0;
/// Lowest EQ gain a band can be set to.
pub const EQ_MIN_DB: f32 = -26.0;
/// Highest EQ gain a band can be set to.
pub const EQ_MAX_DB: f32 = 12.0;

/// Decibels (amplitude) to a linear gain.
#[inline]
pub fn db_to_gain(db: f32) -> f32 {
    10.0f32.powf(db / 20.0)
}

/// Linear gain to amplitude decibels; silence is reported as -240 dB.
#[inline]
pub fn gain_to_db(gain: f32) -> f32 {
    let g = if gain.is_finite() { gain.abs() } else { 0.0 };
    20.0 * g.max(1.0e-12).log10()
}

/// A finite control value, or `fallback` when the input is NaN or infinite.
#[inline]
pub fn finite_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

/// A finite control value clipped into `[lo, hi]`.
#[inline]
pub fn clamp_finite(value: f32, lo: f32, hi: f32, fallback: f32) -> f32 {
    finite_or(value, fallback).clamp(lo, hi)
}

/// A finite `f64` value, or `fallback`.
#[inline]
pub fn finite_or64(value: f64, fallback: f64) -> f64 {
    if value.is_finite() { value } else { fallback }
}

/// A finite and finite-range sample: non-finite values become silence.
#[inline]
pub fn sample_or_zero(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

/// Raised-cosine fade-out gain at step `index` of `total` steps: 1 at the first step, 0 at the last.
#[inline]
pub fn fade_out_gain(index: u32, total: u32) -> f32 {
    if total <= 1 {
        return 0.0;
    }
    if index + 1 >= total {
        return 0.0;
    }
    let u = index as f32 / (total - 1) as f32;
    (0.5 + 0.5 * (std::f32::consts::PI * u).cos()).clamp(0.0, 1.0)
}

/// Raised-cosine fade-in gain at step `index` of `total` steps: 0 at the first step, 1 at the last.
#[inline]
pub fn fade_in_gain(index: u32, total: u32) -> f32 {
    if total <= 1 {
        return 0.0;
    }
    if index + 1 >= total {
        return 1.0;
    }
    let u = index as f32 / (total - 1) as f32;
    (0.5 - 0.5 * (std::f32::consts::PI * u).cos()).clamp(0.0, 1.0)
}

/// The two crossfader gain curves. `position` is 0 for deck A alone and 1 for deck B alone.
///
/// - [`CrossfaderCurve::Smooth`]: a soft S-curve, `gA + gB = 1`, both at 0.5 in the middle.
/// - [`CrossfaderCurve::Constant`]: constant power, `gA^2 + gB^2 = 1`, both at 0.7071 in the middle.
/// - [`CrossfaderCurve::Cut`]: a quick cut at the ends; both decks are at full gain across the
///   middle half of the travel and each cuts to zero within the last half of its side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CrossfaderCurve {
    /// Soft S-curve: `gA = cos^2(pi x / 2)`-like blend, sum of gains is one.
    Smooth,
    /// Constant power: `gA = cos(pi x / 2)`, `gB = sin(pi x / 2)`.
    Constant,
    /// Quick cut: `gA = clamp(2 (1 - x))`, `gB = clamp(2 x)`; both full in the middle.
    Cut,
}

impl CrossfaderCurve {
    /// The gains `(deck A, deck B)` at `position` (0 = A, 1 = B).
    pub fn gains(self, position: f32) -> (f32, f32) {
        let x = clamp_finite(position, 0.0, 1.0, 0.0);
        if x <= 0.0 {
            return (1.0, 0.0);
        }
        if x >= 1.0 {
            return (0.0, 1.0);
        }
        match self {
            CrossfaderCurve::Smooth => {
                let s = 0.5 - 0.5 * (std::f32::consts::PI * x).cos();
                (1.0 - s, s)
            }
            CrossfaderCurve::Constant => {
                let (s, c) = (0.5 * std::f32::consts::PI * x).sin_cos();
                (c, s)
            }
            CrossfaderCurve::Cut => ((2.0 * (1.0 - x)).clamp(0.0, 1.0), (2.0 * x).clamp(0.0, 1.0)),
        }
    }
}

/// A linear ramp of one gain value. The ramp takes `ramp_frames` samples, then holds the target.
/// It is allocation-free and sample-exact, so it behaves the same for every block size.
#[derive(Clone, Copy, Debug)]
pub struct GainRamp {
    current: f32,
    target: f32,
    step: f32,
    left: u32,
}

impl GainRamp {
    /// A ramp resting at `value`.
    pub fn new(value: f32) -> Self {
        let v = sample_or_zero(value);
        Self { current: v, target: v, step: 0.0, left: 0 }
    }

    /// Where the ramp is now.
    #[inline]
    pub fn current(&self) -> f32 {
        self.current
    }

    /// Where the ramp is going.
    #[inline]
    pub fn target(&self) -> f32 {
        self.target
    }

    /// True when the ramp is at rest on its target.
    #[inline]
    pub fn is_settled(&self) -> bool {
        self.left == 0 && self.current == self.target
    }

    /// Sets the target; the change is spread linearly over `ramp_frames` samples.
    pub fn set_target(&mut self, target: f32, ramp_frames: u32) {
        let t = sample_or_zero(target);
        if t == self.target && self.left == 0 {
            return;
        }
        self.target = t;
        if ramp_frames == 0 || self.current == t {
            self.current = t;
            self.left = 0;
            self.step = 0.0;
        } else {
            self.left = ramp_frames;
            self.step = (t - self.current) / ramp_frames as f32;
        }
    }

    /// Jumps to `value` at once (used when loading a track or resetting, never while sounding).
    pub fn set_now(&mut self, value: f32) {
        let v = sample_or_zero(value);
        self.current = v;
        self.target = v;
        self.step = 0.0;
        self.left = 0;
    }

    /// Advances one sample and returns the gain for it.
    #[inline]
    pub fn next(&mut self) -> f32 {
        if self.left > 0 {
            self.current += self.step;
            self.left -= 1;
            if self.left == 0 {
                self.current = self.target;
            }
        }
        self.current
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_have_the_documented_ends_and_middle() {
        for curve in [CrossfaderCurve::Smooth, CrossfaderCurve::Constant, CrossfaderCurve::Cut] {
            assert_eq!(curve.gains(0.0), (1.0, 0.0), "{curve:?}");
            assert_eq!(curve.gains(1.0), (0.0, 1.0), "{curve:?}");
            let (a, b) = curve.gains(0.5);
            assert!((a - b).abs() < 1e-6, "{curve:?} not symmetric");
            if curve == CrossfaderCurve::Cut {
                assert_eq!((a, b), (1.0, 1.0));
            } else {
                assert!(a > 0.0 && a < 1.0);
            }
        }
        assert!((CrossfaderCurve::Smooth.gains(0.5).0 - 0.5).abs() < 1e-6);
        assert!((CrossfaderCurve::Constant.gains(0.5).0 - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
        assert_eq!(CrossfaderCurve::Cut.gains(0.25), (1.0, 0.5));
        assert_eq!(CrossfaderCurve::Cut.gains(0.5), (1.0, 1.0));
        assert_eq!(CrossfaderCurve::Cut.gains(0.75), (0.5, 1.0));
    }

    #[test]
    fn curves_are_monotone_and_clamped() {
        for curve in [CrossfaderCurve::Smooth, CrossfaderCurve::Constant, CrossfaderCurve::Cut] {
            let mut last_a = 1.0f32;
            let mut last_b = 0.0f32;
            for i in 0..=1000 {
                let (a, b) = curve.gains(i as f32 / 1000.0);
                assert!(a <= last_a + 1e-6, "{curve:?} A rises at {i}");
                assert!(b >= last_b - 1e-6, "{curve:?} B falls at {i}");
                last_a = a;
                last_b = b;
            }
            assert_eq!(curve.gains(-2.0), (1.0, 0.0));
            assert_eq!(curve.gains(3.0), (0.0, 1.0));
            assert_eq!(curve.gains(f32::NAN), (1.0, 0.0));
        }
        for i in 0..=1000 {
            let x = i as f32 / 1000.0;
            let (a, b) = CrossfaderCurve::Constant.gains(x);
            assert!((a * a + b * b - 1.0).abs() < 1e-5, "constant power at {x}");
            let (a, b) = CrossfaderCurve::Smooth.gains(x);
            assert!((a + b - 1.0).abs() < 1e-5, "smooth sums to one at {x}");
        }
    }

    #[test]
    fn a_gain_ramp_takes_exactly_the_asked_samples_and_lands_on_the_target() {
        let mut ramp = GainRamp::new(1.0);
        ramp.set_target(0.0, 240);
        let mut values = Vec::new();
        for _ in 0..240 {
            values.push(ramp.next());
        }
        assert_eq!(values[0], 1.0 - 1.0 / 240.0);
        assert_eq!(*values.last().unwrap(), 0.0);
        assert!(ramp.is_settled());
        assert_eq!(ramp.next(), 0.0);
    }

    #[test]
    fn fades_are_continuous_with_normal_gain_and_have_zero_at_the_seam() {
        for total in [2u32, 3, 240, 960] {
            assert_eq!(fade_out_gain(0, total), 1.0);
            assert_eq!(fade_out_gain(total - 1, total), 0.0);
            assert_eq!(fade_in_gain(0, total), 0.0);
            assert_eq!(fade_in_gain(total - 1, total), 1.0);
            let mut prev = fade_out_gain(0, total);
            for i in 1..total {
                let g = fade_out_gain(i, total);
                assert!(g <= prev + 1e-7);
                prev = g;
            }
            let mut prev = fade_in_gain(0, total);
            for i in 1..total {
                let g = fade_in_gain(i, total);
                assert!(g >= prev - 1e-7);
                prev = g;
            }
        }
    }
}
