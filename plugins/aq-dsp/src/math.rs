// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Math, unit conversions, smoothing, deterministic random numbers, noise, DC blocking and safety.
//!
//! Conventions:
//! - dB values are amplitude dB (`20 log10`), except loudness which is handled in [`crate::loudness`].
//! - Note numbers are MIDI notes (A4 = 69 = 440 Hz, fractional allowed).
//! - `time_ms` in smoothers and followers is the 63 % time constant unless a linear ramp is selected.

use std::f32::consts::TAU;

/// A tiny, dependency-free complex number used by frequency-response helpers and tests.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Complex {
    pub re: f64,
    pub im: f64,
}

impl Complex {
    pub const fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }

    pub fn magnitude(&self) -> f64 {
        self.re.hypot(self.im)
    }

    pub fn magnitude_db(&self) -> f64 {
        20.0 * self.magnitude().max(1e-30).log10()
    }

    pub fn phase_rad(&self) -> f64 {
        self.im.atan2(self.re)
    }

    pub fn mul(self, other: Self) -> Self {
        Self { re: self.re * other.re - self.im * other.im, im: self.re * other.im + self.im * other.re }
    }

    pub fn div(self, other: Self) -> Self {
        let d = other.re * other.re + other.im * other.im;
        if d < 1e-300 {
            return Self::default();
        }
        Self { re: (self.re * other.re + self.im * other.im) / d, im: (self.im * other.re - self.re * other.im) / d }
    }

    pub fn add(self, other: Self) -> Self {
        Self { re: self.re + other.re, im: self.im + other.im }
    }

    pub fn sub(self, other: Self) -> Self {
        Self { re: self.re - other.re, im: self.im - other.im }
    }

    pub fn scale(self, k: f64) -> Self {
        Self { re: self.re * k, im: self.im * k }
    }
}

/// Replace non-finite samples with silence. Every DSP entry point should pass audio through this.
#[inline]
pub fn sanitize(x: f32) -> f32 {
    if x.is_finite() { x } else { 0.0 }
}

/// `f64` version of [`sanitize`].
#[inline]
pub fn sanitize_f64(x: f64) -> f64 {
    if x.is_finite() { x } else { 0.0 }
}

/// Flush very small numbers (denormal range in f32 and near-audible tails) to zero.
#[inline]
pub fn flush(x: f32) -> f32 {
    if x.is_finite() && x.abs() > 1e-20 { x } else { 0.0 }
}

/// `f64` denormal flush (`|x| < 1e-30` becomes zero; -600 dBFS in audio terms).
#[inline]
pub fn flush_f64(x: f64) -> f64 {
    if x.is_finite() && x.abs() > 1e-30 { x } else { 0.0 }
}

/// Convert amplitude dB to linear gain. Non-finite input -> 0.
#[inline]
pub fn db_to_lin(db: f32) -> f32 {
    if !db.is_finite() {
        return 0.0;
    }
    10.0f32.powf(db / 20.0)
}

/// Convert linear gain to amplitude dB. Zero or non-finite -> `-inf`.
#[inline]
pub fn lin_to_db(lin: f32) -> f32 {
    if !lin.is_finite() || lin <= 0.0 { f32::NEG_INFINITY } else { 20.0 * lin.log10() }
}

/// `f64` dB-to-linear conversion.
#[inline]
pub fn db_to_lin_f64(db: f64) -> f64 {
    if !db.is_finite() {
        return 0.0;
    }
    10.0f64.powf(db / 20.0)
}

/// `f64` linear-to-dB conversion.
#[inline]
pub fn lin_to_db_f64(lin: f64) -> f64 {
    if !lin.is_finite() || lin <= 0.0 { f64::NEG_INFINITY } else { 20.0 * lin.log10() }
}

/// MIDI note number (A4 = 69) to frequency in Hz.
#[inline]
pub fn note_to_hz(note: f32) -> f32 {
    if !note.is_finite() {
        return 0.0;
    }
    440.0 * 2.0f32.powf((note - 69.0) / 12.0)
}

/// Frequency in Hz to fractional MIDI note number (A4 = 69).
#[inline]
pub fn hz_to_note(hz: f32) -> f32 {
    if !hz.is_finite() || hz <= 0.0 {
        return f32::NEG_INFINITY;
    }
    69.0 + 12.0 * (hz / 440.0).log2()
}

/// Alias of [`note_to_hz`].
#[inline]
pub fn midi_to_hz(note: f32) -> f32 {
    note_to_hz(note)
}

/// Alias of [`hz_to_note`].
#[inline]
pub fn hz_to_midi(hz: f32) -> f32 {
    hz_to_note(hz)
}

/// Frequency ratio for a number of semitones (fractional allowed).
#[inline]
pub fn semitones_to_ratio(semitones: f32) -> f32 {
    2.0f32.powf(semitones / 12.0)
}

/// Frequency ratio for a number of cents.
#[inline]
pub fn cents_to_ratio(cents: f32) -> f32 {
    2.0f32.powf(cents / 1200.0)
}

/// Frequency ratio for a number of octaves.
#[inline]
pub fn octaves_to_ratio(octaves: f32) -> f32 {
    2.0f32.powf(octaves)
}

/// Clamp with NaN-safe ordering: a non-finite `x` becomes `lo`.
#[inline]
pub fn clamp(x: f32, lo: f32, hi: f32) -> f32 {
    let (lo, hi) = if lo <= hi { (lo, hi) } else { (hi, lo) };
    if x.is_nan() {
        return lo;
    }
    if x < lo {
        lo
    } else if x > hi {
        hi
    } else {
        x
    }
}

/// `f64` clamp, NaN-safe.
#[inline]
pub fn clamp_f64(x: f64, lo: f64, hi: f64) -> f64 {
    let (lo, hi) = if lo <= hi { (lo, hi) } else { (hi, lo) };
    if x.is_nan() {
        return lo;
    }
    if x < lo {
        lo
    } else if x > hi {
        hi
    } else {
        x
    }
}

/// Clamp a cutoff to the usable range `[min_hz, 0.49 * sample_rate]`.
#[inline]
pub fn clamp_cutoff(hz: f32, sample_rate: f32) -> f32 {
    let nyquist = 0.49 * if sample_rate.is_finite() && sample_rate > 0.0 { sample_rate } else { 48_000.0 };
    clamp(hz, 0.5, nyquist)
}

/// Clamp a Q factor to `[0.025, 1000]`.
#[inline]
pub fn clamp_q(q: f32) -> f32 {
    clamp(q, 0.025, 1000.0)
}

/// Linear interpolation (`t` not clamped; pass 0..1).
#[inline]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Inverse of [`lerp`]; returns 0 when `a == b`.
#[inline]
pub fn inverse_lerp(a: f32, b: f32, x: f32) -> f32 {
    if (b - a).abs() < 1e-30 { 0.0 } else { (x - a) / (b - a) }
}

/// Map `x` from `[in_lo, in_hi]` to `[out_lo, out_hi]` (not clamped).
#[inline]
pub fn map_range(x: f32, in_lo: f32, in_hi: f32, out_lo: f32, out_hi: f32) -> f32 {
    out_lo + (out_hi - out_lo) * inverse_lerp(in_lo, in_hi, x)
}

/// Smooth Hermite step on `[0, 1]`.
#[inline]
pub fn smoothstep(x: f32) -> f32 {
    let t = clamp(x, 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Equal-power stereo pan for `pan` in `[-1, 1]`; centre gives `(0.7071, 0.7071)`.
#[inline]
pub fn equal_power_pan(pan: f32) -> (f32, f32) {
    let p = (clamp(pan, -1.0, 1.0) + 1.0) * 0.25 * std::f32::consts::PI;
    (p.cos(), p.sin())
}

/// Milliseconds to samples (fractional).
#[inline]
pub fn ms_to_samples(ms: f32, sample_rate: f32) -> f32 {
    ms * 0.001 * sample_rate
}

/// Milliseconds to whole samples (rounded, at least 1).
#[inline]
pub fn ms_to_samples_round(ms: f32, sample_rate: f32) -> usize {
    let s = ms_to_samples(ms, sample_rate);
    if !s.is_finite() || s <= 1.0 { 1 } else { s.round() as usize }
}

/// Samples to milliseconds.
#[inline]
pub fn samples_to_ms(samples: f32, sample_rate: f32) -> f32 {
    if sample_rate <= 0.0 { 0.0 } else { samples * 1000.0 / sample_rate }
}

/// Seconds to samples, rounded to at least 1.
#[inline]
pub fn seconds_to_samples_round(seconds: f32, sample_rate: f32) -> usize {
    let s = seconds * sample_rate;
    if !s.is_finite() || s <= 1.0 { 1 } else { s.round() as usize }
}

/// Soft safety limiter: transparent below `threshold`, then a `tanh` knee that approaches
/// `ceiling` asymptotically, so the output never reaches the ceiling. Non-finite input -> 0.
#[inline]
pub fn soft_limit(x: f32, threshold: f32, ceiling: f32) -> f32 {
    let x = sanitize(x);
    let t = threshold.abs().max(0.0);
    let c = ceiling.abs().max(t + 1e-6);
    let a = x.abs();
    if a <= t {
        return x;
    }
    let y = t + (c - t) * ((a - t) / (c - t)).tanh();
    y.copysign(x)
}

/// Small stateful wrapper around [`soft_limit`] for end-of-chain protection.
#[derive(Clone, Copy, Debug)]
pub struct Safety {
    threshold: f32,
    ceiling: f32,
}

impl Safety {
    /// `threshold` and `ceiling` in linear amplitude (`ceiling > threshold > 0`).
    pub fn new(threshold: f32, ceiling: f32) -> Self {
        let t = threshold.abs().max(0.0);
        let c = ceiling.abs().max(t + 1e-6);
        Self { threshold: t, ceiling: c }
    }

    /// Default: transparent up to -0.1 dBFS, asymptotic ceiling at 0 dBFS.
    pub fn default_fs() -> Self {
        Self::new(0.988_553, 1.0)
    }

    #[inline]
    pub fn process(&self, x: f32) -> f32 {
        soft_limit(x, self.threshold, self.ceiling)
    }

    pub fn threshold(&self) -> f32 {
        self.threshold
    }

    pub fn ceiling(&self) -> f32 {
        self.ceiling
    }
}

/// How [`Smoother`] moves toward its target.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SmoothMode {
    /// One-pole exponential approach; `time_ms` is the 63 % time constant.
    #[default]
    OnePole,
    /// Constant-rate ramp that reaches the target in `time_ms`.
    Linear,
}

/// Parameter smoother: one-pole or linear, with instant [`jump`](Smoother::jump).
/// Allocation-free, NaN-safe; if the target is non-finite it is ignored.
#[derive(Clone, Copy, Debug)]
pub struct Smoother {
    current: f64,
    target: f64,
    sample_rate: f64,
    time_ms: f64,
    coeff: f64,
    step: f64,
    mode: SmoothMode,
}

impl Smoother {
    pub fn new(sample_rate: f32, time_ms: f32, initial: f32, mode: SmoothMode) -> Self {
        let sr = if sample_rate.is_finite() && sample_rate > 0.0 { sample_rate as f64 } else { 48_000.0 };
        let tm = if time_ms.is_finite() { time_ms.max(0.0) as f64 } else { 0.0 };
        let v = if initial.is_finite() { initial as f64 } else { 0.0 };
        let mut s = Self { current: v, target: v, sample_rate: sr, time_ms: tm, coeff: 0.0, step: 0.0, mode };
        s.update_coeff();
        s
    }

    pub fn one_pole(sample_rate: f32, time_ms: f32, initial: f32) -> Self {
        Self::new(sample_rate, time_ms, initial, SmoothMode::OnePole)
    }

    pub fn linear(sample_rate: f32, time_ms: f32, initial: f32) -> Self {
        Self::new(sample_rate, time_ms, initial, SmoothMode::Linear)
    }

    fn update_coeff(&mut self) {
        let samples = (self.time_ms * 0.001 * self.sample_rate).max(1.0);
        self.coeff = if self.time_ms <= 0.0 { 1.0 } else { 1.0 - (-1.0 / samples).exp() };
        let dist = self.target - self.current;
        self.step = if self.mode == SmoothMode::Linear { dist / samples } else { 0.0 };
    }

    /// Jump both current and target to `value` immediately (click-free only when used at silence).
    pub fn jump(&mut self, value: f32) {
        if !value.is_finite() {
            return;
        }
        self.current = value as f64;
        self.target = value as f64;
        self.update_coeff();
    }

    /// Set a new target; the ramp starts from the current value.
    pub fn set_target(&mut self, target: f32) {
        if !target.is_finite() {
            return;
        }
        self.target = target as f64;
        self.update_coeff();
    }

    /// Set the target and the ramp time together.
    pub fn set_target_with_time(&mut self, target: f32, time_ms: f32) {
        if time_ms.is_finite() {
            self.time_ms = time_ms.max(0.0) as f64;
        }
        self.set_target(target);
    }

    /// Change the ramp time without changing the target.
    pub fn set_time(&mut self, time_ms: f32) {
        if !time_ms.is_finite() {
            return;
        }
        self.time_ms = time_ms.max(0.0) as f64;
        self.update_coeff();
    }

    /// Advance one sample and return the new value.
    #[inline]
    pub fn next_value(&mut self) -> f32 {
        if self.mode == SmoothMode::OnePole {
            self.current += (self.target - self.current) * self.coeff;
        } else {
            let remaining = self.target - self.current;
            if self.step.abs() >= remaining.abs() || self.step == 0.0 {
                self.current = self.target;
            } else {
                self.current += self.step;
            }
        }
        if (self.target - self.current).abs() < 1e-9 {
            self.current = self.target;
        }
        self.current = flush_f64(self.current);
        self.current as f32
    }

    /// Current value without advancing.
    #[inline]
    pub fn value(&self) -> f32 {
        self.current as f32
    }

    pub fn target(&self) -> f32 {
        self.target as f32
    }

    pub fn is_settled(&self) -> bool {
        (self.target - self.current).abs() < 1e-9
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        if sample_rate.is_finite() && sample_rate > 0.0 {
            self.sample_rate = sample_rate as f64;
            self.update_coeff();
        }
    }
}

impl Default for Smoother {
    fn default() -> Self {
        Self::new(48_000.0, 10.0, 0.0, SmoothMode::OnePole)
    }
}

/// Deterministic PCG32 random number generator (O'Neill, 2014).
///
/// Each instance is fully determined by its seed; no global state, no allocation.
#[derive(Clone, Debug)]
pub struct Rng {
    state: u64,
    inc: u64,
    spare: Option<f32>,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        let mut r = Self { state: 0, inc: 0xda3e_39cb_94b9_5bdb, spare: None };
        r.state = 0;
        r.next_u32();
        r.state = r.state.wrapping_add(seed);
        r.next_u32();
        r
    }

    /// Restart the sequence for `seed` and clear cached Gaussian noise.
    pub fn reseed(&mut self, seed: u64) {
        *self = Self::new(seed);
    }

    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        let old = self.state;
        self.state = old.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(self.inc);
        let xorshifted = (((old >> 18) ^ old) >> 27) as u32;
        let rot = (old >> 59) as u32;
        xorshifted.rotate_right(rot)
    }

    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        ((self.next_u32() as u64) << 32) | self.next_u32() as u64
    }

    /// Uniform in `[0, 1)` as `f32`.
    #[inline]
    pub fn next_unit(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 * (1.0 / 16_777_216.0)
    }

    /// Uniform in `[-1, 1)` as `f32`.
    #[inline]
    pub fn next_bipolar(&mut self) -> f32 {
        self.next_unit() * 2.0 - 1.0
    }

    /// Uniform in `[0, 1)` as `f64`.
    #[inline]
    pub fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / 9_007_199_254_740_992.0)
    }

    /// Uniform in `[-1, 1)` as `f64`.
    #[inline]
    pub fn next_bipolar_f64(&mut self) -> f64 {
        self.next_f64() * 2.0 - 1.0
    }

    /// Standard normal sample via the Box-Muller transform.
    pub fn next_gaussian(&mut self) -> f32 {
        if let Some(s) = self.spare.take() {
            return s;
        }
        let mut u1 = self.next_f64();
        if u1 < 1e-300 {
            u1 = 1e-300;
        }
        let u2 = self.next_f64();
        let r = (-2.0 * u1.ln()).sqrt();
        let theta = TAU as f64 * u2;
        let z0 = (r * theta.cos()) as f32;
        let z1 = (r * theta.sin()) as f32;
        self.spare = Some(z1);
        z0
    }

    /// Uniform in `[lo, hi]`.
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.next_unit()
    }

    /// Raw state, for tests and preset serialization.
    pub fn state(&self) -> (u64, u64) {
        (self.state, self.inc)
    }

    /// Restore a saved raw state.
    pub fn from_state(state: u64, inc: u64) -> Self {
        Self { state, inc: inc | 1, spare: None }
    }
}

impl Default for Rng {
    fn default() -> Self {
        Self::new(0x1234_5678_9abc_def0)
    }
}

/// Colour of [`Noise`] generator.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NoiseColor {
    /// Flat spectrum (-0 dB/octave).
    #[default]
    White,
    /// Pink spectrum (-3 dB/octave), Paul Kellet's seven-pole filter.
    Pink,
    /// Brown/red spectrum (-6 dB/octave), leaky integrated white noise.
    Brown,
}

/// Deterministic coloured-noise generator, roughly unit peak and zero mean.
#[derive(Clone, Debug)]
pub struct Noise {
    rng: Rng,
    color: NoiseColor,
    pink: [f32; 7],
    brown: f32,
    brown_x1: f32,
    brown_y1: f32,
}

impl Noise {
    pub fn new(seed: u64, color: NoiseColor) -> Self {
        Self { rng: Rng::new(seed), color, pink: [0.0; 7], brown: 0.0, brown_x1: 0.0, brown_y1: 0.0 }
    }

    pub fn white(seed: u64) -> Self {
        Self::new(seed, NoiseColor::White)
    }

    pub fn pink(seed: u64) -> Self {
        Self::new(seed, NoiseColor::Pink)
    }

    pub fn brown(seed: u64) -> Self {
        Self::new(seed, NoiseColor::Brown)
    }

    pub fn set_color(&mut self, color: NoiseColor) {
        self.color = color;
        self.pink = [0.0; 7];
        self.brown = 0.0;
        self.brown_x1 = 0.0;
        self.brown_y1 = 0.0;
    }

    pub fn color(&self) -> NoiseColor {
        self.color
    }

    pub fn reset(&mut self, seed: u64) {
        *self = Self::new(seed, self.color);
    }

    /// Next sample. White: uniform in `[-1, 1)`. Pink/brown: scaled to about `[-1, 1]`.
    #[inline]
    pub fn sample(&mut self) -> f32 {
        let white = self.rng.next_bipolar();
        match self.color {
            NoiseColor::White => white,
            NoiseColor::Pink => {
                // Paul Kellet's economy pink filter, scaled for approximately unit peak.
                let p = &mut self.pink;
                p[0] = 0.99886 * p[0] + white * 0.0555179;
                p[1] = 0.99332 * p[1] + white * 0.0750759;
                p[2] = 0.96900 * p[2] + white * 0.1538520;
                p[3] = 0.86650 * p[3] + white * 0.3104856;
                p[4] = 0.55000 * p[4] + white * 0.5329522;
                p[5] = -0.7616 * p[5] - white * 0.0168980;
                let out = p[0] + p[1] + p[2] + p[3] + p[4] + p[5] + p[6] + white * 0.5362;
                p[6] = white * 0.115926;
                flush((out * 0.12).clamp(-4.0, 4.0))
            }
            NoiseColor::Brown => {
                // Leaky integrator (-6 dB/octave) followed by a DC blocker and a soft ceiling.
                self.brown = (self.brown + white * 0.02) * 0.997;
                let x = soft_limit(self.brown * 3.0, 0.75, 1.0);
                let y = (x - self.brown_x1 + 0.995 * self.brown_y1).clamp(-1.0, 1.0);
                self.brown_x1 = x;
                self.brown_y1 = flush(y);
                self.brown_y1
            }
        }
    }

    /// Fill a buffer with consecutive samples.
    pub fn fill(&mut self, out: &mut [f32]) {
        for s in out.iter_mut() {
            *s = self.sample();
        }
    }
}

/// First-order DC blocker: `y[n] = x[n] - x[n-1] + R y[n-1]`.
/// Default corner 10 Hz. State in `f64` so it stays accurate at 192 kHz.
#[derive(Clone, Copy, Debug, Default)]
pub struct DcBlocker {
    x1: f64,
    y1: f64,
    r: f64,
}

impl DcBlocker {
    pub fn new(sample_rate: f32, cutoff_hz: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate as f64 } else { 48_000.0 };
        let fc = if cutoff_hz.is_finite() { (cutoff_hz.abs() as f64).clamp(0.1, 0.45 * fs) } else { 10.0 };
        let r = (1.0 - 2.0 * std::f64::consts::PI * fc / fs).clamp(0.0, 0.999_999);
        Self { x1: 0.0, y1: 0.0, r }
    }

    /// Default 10 Hz corner.
    pub fn for_rate(sample_rate: f32) -> Self {
        Self::new(sample_rate, 10.0)
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let x = sanitize(x) as f64;
        let y = x - self.x1 + self.r * self.y1;
        self.x1 = flush_f64(x);
        self.y1 = flush_f64(y);
        self.y1 as f32
    }

    pub fn reset(&mut self) {
        self.x1 = 0.0;
        self.y1 = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversions_round_trip() {
        assert!((note_to_hz(69.0) - 440.0).abs() < 1e-4);
        assert!((note_to_hz(57.0) - 220.0).abs() < 1e-4);
        assert!((note_to_hz(60.0) - 261.6256).abs() < 0.01);
        assert!((hz_to_note(440.0) - 69.0).abs() < 1e-4);
        for note in [12.0f32, 36.5, 69.0, 81.25, 108.0] {
            assert!((hz_to_note(note_to_hz(note)) - note).abs() < 1e-3);
        }
        assert!((semitones_to_ratio(12.0) - 2.0).abs() < 1e-6);
        assert!((cents_to_ratio(1200.0) - 2.0).abs() < 1e-6);
    }

    #[test]
    fn db_conversions() {
        assert!((db_to_lin(0.0) - 1.0).abs() < 1e-6);
        assert!((db_to_lin(-6.0206) - 0.5).abs() < 1e-4);
        assert!((lin_to_db(2.0) - 6.0206).abs() < 1e-3);
        assert_eq!(lin_to_db(0.0), f32::NEG_INFINITY);
        assert_eq!(lin_to_db(f32::NAN), f32::NEG_INFINITY);
        assert_eq!(db_to_lin(f32::NAN), 0.0);
        assert!((db_to_lin_f64(6.0) - 1.995_262).abs() < 1e-5);
        assert!(lin_to_db_f64(0.0).is_infinite());
    }

    #[test]
    fn clamps_are_nan_safe() {
        assert_eq!(clamp(f32::NAN, -1.0, 1.0), -1.0);
        assert_eq!(clamp(7.0, -1.0, 1.0), 1.0);
        assert_eq!(clamp(-7.0, 1.0, -1.0), -1.0);
        assert_eq!(clamp_cutoff(f32::NAN, 48_000.0), 0.5);
        assert_eq!(clamp_cutoff(100_000.0, 48_000.0), 0.49 * 48_000.0);
        assert_eq!(clamp_q(f32::INFINITY), 1000.0);
        assert!((equal_power_pan(0.0).0 - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
        assert!((equal_power_pan(-1.0).0 - 1.0).abs() < 1e-6);
        assert!((equal_power_pan(1.0).1 - 1.0).abs() < 1e-6);
    }

    #[test]
    fn smoother_one_pole_reaches_target() {
        let mut s = Smoother::one_pole(48_000.0, 10.0, 0.0);
        s.set_target(1.0);
        let mut last = 0.0;
        for _ in 0..12_000 {
            last = s.next_value();
            assert!(last >= 0.0 && last <= 1.0);
        }
        assert!((last - 1.0).abs() < 1e-5, "last={last}");
        assert!(s.is_settled());
        assert_eq!(s.value(), 1.0);
        // Non-finite targets are ignored and never poison state.
        s.set_target(f32::NAN);
        assert_eq!(s.target(), 1.0);
        s.set_target(f32::INFINITY);
        assert_eq!(s.next_value(), 1.0);
    }

    #[test]
    fn smoother_one_pole_time_constant() {
        let mut s = Smoother::one_pole(48_000.0, 100.0, 0.0);
        s.set_target(1.0);
        let n = 4800; // 100 ms at 48k
        for _ in 0..n {
            s.next_value();
        }
        assert!((s.value() - (1.0 - (-1.0f32).exp())).abs() < 0.01, "value={}", s.value());
    }

    #[test]
    fn smoother_linear_is_constant_rate_and_jumps() {
        let mut s = Smoother::linear(1000.0, 10.0, 0.0); // 10 samples
        s.set_target(1.0);
        let mut prev = 0.0;
        for i in 0..10 {
            let v = s.next_value();
            assert!((v - prev - 0.1).abs() < 1e-5, "step {i}: {v}");
            prev = v;
        }
        assert_eq!(s.value(), 1.0);
        s.jump(-0.5);
        assert_eq!(s.value(), -0.5);
        assert_eq!(s.next_value(), -0.5);
        // Zero time means immediate.
        let mut z = Smoother::linear(48_000.0, 0.0, 0.0);
        z.set_target(2.0);
        assert_eq!(z.next_value(), 2.0);
        // NaN jump ignored.
        z.jump(f32::NAN);
        assert_eq!(z.value(), 2.0);
    }

    #[test]
    fn rng_deterministic_and_bounded() {
        let mut a = Rng::new(42);
        let mut b = Rng::new(42);
        let mut sum = 0.0f64;
        for _ in 0..10_000 {
            let x = a.next_unit();
            assert_eq!(x, b.next_unit());
            assert!((0.0..1.0).contains(&x));
            sum += x as f64;
        }
        assert!((sum / 10_000.0 - 0.5).abs() < 0.02);
        assert_ne!(Rng::new(1).next_u32(), Rng::new(2).next_u32());
        // Gaussian sanity.
        let mut g = Rng::new(7);
        let mut sq = 0.0f64;
        let mut n = 0.0f64;
        for _ in 0..20_000 {
            let v = g.next_gaussian() as f64;
            assert!(v.abs() < 6.0);
            sq += v * v;
            n += 1.0;
        }
        assert!((sq / n - 1.0).abs() < 0.05);
        let (state, inc) = g.state();
        let mut restored = Rng::from_state(state, inc);
        assert_eq!(restored.next_u32(), g.next_u32());
    }

    #[test]
    fn noise_colors_are_finite_and_bounded() {
        for color in [NoiseColor::White, NoiseColor::Pink, NoiseColor::Brown] {
            let mut n = Noise::new(123, color);
            let mut sum = 0.0f64;
            let mut peak = 0.0f32;
            for _ in 0..48_000 {
                let v = n.sample();
                assert!(v.is_finite());
                sum += v as f64;
                peak = peak.max(v.abs());
            }
            assert!(peak <= 1.05, "{color:?} peak {peak}");
            assert!(sum.abs() / 48_000.0 < 0.1, "{color:?} has DC {}", sum / 48_000.0);
        }
        let mut a = Noise::pink(9);
        let mut b = Noise::pink(9);
        for _ in 0..100 {
            assert_eq!(a.sample(), b.sample());
        }
    }

    #[test]
    fn dc_blocker_removes_offset_and_stays_finite() {
        let mut dc = DcBlocker::for_rate(48_000.0);
        let mut last = 0.0;
        for _ in 0..48_000 {
            last = dc.process(0.5);
        }
        assert!(last.abs() < 1e-3, "last={last}");
        dc.reset();
        assert_eq!(dc.process(0.0), 0.0);
        assert!(dc.process(f32::NAN).is_finite());
        assert!(dc.process(f32::INFINITY).is_finite());
        // Passes a 1 kHz sine almost untouched after settling.
        let mut dc = DcBlocker::new(48_000.0, 10.0);
        let mut peak = 0.0f32;
        for n in 0..48_000 {
            let x = (TAU * 1000.0 * n as f32 / 48_000.0).sin();
            let y = dc.process(x);
            if n > 24_000 {
                peak = peak.max(y.abs());
            }
        }
        assert!(peak > 0.99 && peak < 1.001);
    }

    #[test]
    fn soft_safety_transparent_and_bounded() {
        let s = Safety::default_fs();
        for x in [-0.9f32, -0.1, 0.0, 0.25, 0.9] {
            assert_eq!(s.process(x), x);
        }
        let mut peak = 0.0f32;
        for i in 0..10_000 {
            let x = (i as f32 - 5000.0) * 0.01;
            let y = s.process(x);
            assert!(y.is_finite() && y.abs() <= 1.0);
            peak = peak.max(y.abs());
        }
        assert!(peak > 0.98);
        assert_eq!(s.process(f32::NAN), 0.0);
        assert_eq!(s.process(f32::INFINITY), 0.0);
        assert!(soft_limit(1e9, 0.9, 1.0) <= 1.0);
        assert!(soft_limit(1e9, 0.9, 1.0) > 0.99);
        // Odd symmetry.
        assert!((soft_limit(3.0, 0.8, 1.2) + soft_limit(-3.0, 0.8, 1.2)).abs() < 1e-6);
    }

    #[test]
    fn complex_arithmetic() {
        let a = Complex::new(1.0, 2.0);
        let b = Complex::new(3.0, -4.0);
        let p = a.mul(b);
        assert!((p.re - 11.0).abs() < 1e-9 && (p.im - 2.0).abs() < 1e-9);
        let q = p.div(b);
        assert!((q.re - a.re).abs() < 1e-9 && (q.im - a.im).abs() < 1e-9);
        assert!((Complex::new(3.0, 4.0).magnitude() - 5.0).abs() < 1e-9);
        assert!((Complex::new(0.0, 1.0).phase_rad() - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
    }
}
