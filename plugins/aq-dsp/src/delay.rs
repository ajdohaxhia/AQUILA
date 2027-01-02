// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Delay lines and space primitives: fractional delay line with linear/cubic interpolation,
//! modulated delay/chorus/vibrato, feedback comb, Schroeder all-pass diffuser, multi-tap early
//! reflections, 8/16-line Hadamard FDN, plate/room/spring reverbs and granular pitch shifting.
//!
//! # FDN
//!
//! An FDN of `N` delay lines stores a feedback vector `b_i = g_i * lp_i(d_i)`. Every sample it is
//! mixed by a normalized Sylvester–Hadamard matrix `H` (`H H^T = I`), so the lossless part is
//! energy-preserving:
//!
//! ```text
//! y_i = damp_i(D_i(delay_i + mod_i(t)))
//! v_j = g_j * y_j                       g_j = 10^(-3 * delay_j / rt60)
//! x_i = input_i + sum_j H_ij v_j
//! out  = sum_i s_i y_i / sqrt(N)
//! ```
//!
//! `g_j` gives a 60 dB decay in `rt60` seconds; the one-pole damping filter makes highs decay
//! faster. The modulation depth is in milliseconds and the read pointers use cubic interpolation.
//!
//! # Latency
//!
//! Delay/chorus/reverb blocks have no fixed latency compensation: their first output is the
//! direct/early response. The granular [`PitchShifter`] has an inherent delay of roughly
//! `base + window / 2`; it is a building block, not a PDC-compensated insert.

use std::f32::consts::{PI, TAU};

use crate::math::{clamp, clamp_cutoff, equal_power_pan, flush, ms_to_samples, sanitize, soft_limit, DcBlocker};

/// Fractional delay line with a power-of-two ring buffer.
///
/// `write` stores the newest sample; `read_cubic(delay)` returns the signal `delay` samples ago.
/// `delay = 0` is the newest sample (i.e. the sample just written if `process` is used).
/// Memory: `(max_delay + 4).next_power_of_two()` floats, allocated once.
#[derive(Clone, Debug)]
pub struct DelayLine {
    buf: Vec<f32>,
    write: usize,
    max_delay: usize,
}

impl DelayLine {
    /// Allocate room for delays up to `max_delay_samples` (at least 4).
    pub fn new(max_delay_samples: usize) -> Self {
        let max_delay = max_delay_samples.max(4);
        let len = (max_delay + 4).next_power_of_two().max(8);
        Self { buf: vec![0.0; len], write: 0, max_delay }
    }

    /// Allocate by milliseconds at a sample rate.
    pub fn from_ms(sample_rate: f32, max_delay_ms: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 0.0 { sample_rate } else { 48_000.0 };
        let samples = ms_to_samples(max_delay_ms.max(0.0), fs).ceil() as usize;
        Self::new(samples + 4)
    }

    pub fn max_delay(&self) -> usize {
        self.max_delay
    }

    pub fn capacity(&self) -> usize {
        self.buf.len()
    }

    /// Clear all samples. Does not change the write pointer.
    pub fn reset(&mut self) {
        self.buf.fill(0.0);
    }

    /// Store a new sample (non-finite input becomes zero).
    #[inline]
    pub fn write(&mut self, x: f32) {
        let len = self.buf.len();
        self.write = (self.write + 1) & (len - 1);
        self.buf[self.write] = sanitize(x);
    }

    /// Whole-sample tap: `delay` = 0 is the newest sample, 1 the previous one, etc.
    /// Returns zero for delays beyond the allocated buffer.
    #[inline]
    pub fn tap(&self, delay: usize) -> f32 {
        let len = self.buf.len();
        if delay >= len {
            return 0.0;
        }
        self.buf[self.write.wrapping_sub(delay) & (len - 1)]
    }

    fn valid_delay(&self, delay: f32) -> f32 {
        if delay.is_finite() { delay.clamp(0.0, self.max_delay as f32) } else { 0.0 }
    }

    /// Read with first-order (linear) interpolation between adjacent samples.
    #[inline]
    pub fn read_linear(&self, delay: f32) -> f32 {
        let d = self.valid_delay(delay);
        let i = d.floor() as usize;
        let f = d - i as f32;
        let a = self.tap(i);
        let b = self.tap(i + 1);
        a + (b - a) * f
    }

    /// Read with 4-point cubic (Catmull–Rom) interpolation. Accurate fractional tuning for
    /// strings, flangers and modulated reverbs; needs `max_delay + 2` taps of headroom.
    #[inline]
    pub fn read_cubic(&self, delay: f32) -> f32 {
        let d = self.valid_delay(delay);
        let i = d.floor() as usize;
        let t = d - i as f32;
        let p1 = self.tap(i);
        let p2 = self.tap(i + 1);
        let p0 = if i == 0 { 2.0 * p1 - p2 } else { self.tap(i - 1) };
        let p3 = self.tap(i + 2);
        let a = -p0 + 3.0 * p1 - 3.0 * p2 + p3;
        let b = 2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3;
        let c = -p0 + p2;
        ((a * t + b) * t + c) * (0.5 * t) + p1
    }

    /// Write `x` and read the delayed result (cubic interpolation).
    #[inline]
    pub fn process(&mut self, x: f32, delay: f32) -> f32 {
        self.write(x);
        self.read_cubic(delay)
    }

    /// Write `x` and read with linear interpolation.
    #[inline]
    pub fn process_linear(&mut self, x: f32, delay: f32) -> f32 {
        self.write(x);
        self.read_linear(delay)
    }
}

/// A delay line whose read tap is modulated by an LFO. Used by [`Chorus`] and [`Vibrato`].
/// `phase_offset` is a fraction of a cycle (0..1).
#[derive(Clone, Debug)]
pub struct ModDelay {
    line: DelayLine,
    sample_rate: f32,
    max_delay_ms: f32,
    phase: f64,
}

impl ModDelay {
    /// `max_delay_ms` should cover base + depth + modulation feedback margin.
    pub fn new(sample_rate: f32, max_delay_ms: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 0.0 { sample_rate } else { 48_000.0 };
        let max_ms = max_delay_ms.max(2.0);
        Self { line: DelayLine::from_ms(fs, max_ms + 4.0), sample_rate: fs, max_delay_ms: max_ms, phase: 0.0 }
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    /// Push `x` (plus optional feedback of the previous wet sample) and return the modulated tap.
    /// `rate_hz` is the LFO rate, `base_ms` the centre delay, `depth_ms` the excursion in ms.
    pub fn process(
        &mut self,
        x: f32,
        rate_hz: f32,
        base_ms: f32,
        depth_ms: f32,
        phase_offset: f32,
        feedback: f32,
    ) -> f32 {
        let fs = self.sample_rate;
        let rate = clamp(rate_hz, 0.0, 40.0);
        let base = clamp(base_ms, 0.1, self.max_delay_ms);
        let depth = clamp(depth_ms, 0.0, (self.max_delay_ms - base).max(0.0));
        let fb = clamp(feedback, -0.95, 0.95);
        self.phase += TAU as f64 * rate as f64 / fs as f64;
        if self.phase >= TAU as f64 {
            self.phase -= TAU as f64;
        }
        let lfo = (self.phase as f32 + phase_offset * TAU).sin();
        let delay = ms_to_samples(base + depth * lfo, fs).clamp(1.0, self.max_delay_ms * fs * 0.001);
        let wet = self.line.read_cubic(delay);
        self.line.write(sanitize(x) + fb * wet);
        flush(wet)
    }

    pub fn reset(&mut self) {
        self.line.reset();
        self.phase = 0.0;
    }
}

/// Stereo chorus: two modulated delays with quadrature LFOs and optional feedback.
/// Allocation-free per sample after construction. Wet/dry mix is linear (`mix = 0` dry, `1` wet).
#[derive(Clone, Debug)]
pub struct Chorus {
    left: DelayLine,
    right: DelayLine,
    sample_rate: f32,
    phase: f64,
    rate_hz: f32,
    base_ms: f32,
    depth_ms: f32,
    mix: f32,
    feedback: f32,
    fb_l: f32,
    fb_r: f32,
}

impl Chorus {
    /// Defaults: 0.6 Hz, 14 ms centre, 4 ms depth, 50 % mix, no feedback.
    pub fn new(sample_rate: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 0.0 { sample_rate } else { 48_000.0 };
        let max_ms = 80.0;
        Self {
            left: DelayLine::from_ms(fs, max_ms),
            right: DelayLine::from_ms(fs, max_ms),
            sample_rate: fs,
            phase: 0.0,
            rate_hz: 0.6,
            base_ms: 14.0,
            depth_ms: 4.0,
            mix: 0.5,
            feedback: 0.0,
            fb_l: 0.0,
            fb_r: 0.0,
        }
    }

    pub fn set(&mut self, rate_hz: f32, base_ms: f32, depth_ms: f32, mix: f32, feedback: f32) {
        self.rate_hz = clamp(rate_hz, 0.0, 20.0);
        self.base_ms = clamp(base_ms, 1.0, 60.0);
        self.depth_ms = clamp(depth_ms, 0.0, 20.0).min((70.0 - self.base_ms).max(0.0));
        self.mix = clamp(mix, 0.0, 1.0);
        self.feedback = clamp(feedback, -0.9, 0.9);
    }

    pub fn set_mix(&mut self, mix: f32) {
        self.mix = clamp(mix, 0.0, 1.0);
    }

    pub fn reset(&mut self) {
        self.left.reset();
        self.right.reset();
        self.phase = 0.0;
        self.fb_l = 0.0;
        self.fb_r = 0.0;
    }

    #[inline]
    fn taps(&mut self, l: f32, r: f32) -> (f32, f32) {
        let fs = self.sample_rate;
        self.phase += TAU as f64 * self.rate_hz as f64 / fs as f64;
        if self.phase >= TAU as f64 {
            self.phase -= TAU as f64;
        }
        let phase = self.phase as f32;
        let depth = ms_to_samples(self.depth_ms, fs);
        let base = ms_to_samples(self.base_ms, fs);
        let dl = (base + depth * phase.sin()).clamp(1.0, 60.0 * fs * 0.001);
        let dr = (base + depth * (phase + 0.5 * PI).sin()).clamp(1.0, 60.0 * fs * 0.001);
        let wet_l = self.left.read_cubic(dl);
        let wet_r = self.right.read_cubic(dr);
        self.left.write(sanitize(l) + self.feedback * wet_l);
        self.right.write(sanitize(r) + self.feedback * wet_r);
        (wet_l, wet_r)
    }

    /// Stereo in, stereo out (dry/wet mixed).
    #[inline]
    pub fn process_stereo(&mut self, l: f32, r: f32) -> (f32, f32) {
        let (wl, wr) = self.taps(sanitize(l), sanitize(r));
        let dry = 1.0 - self.mix;
        (flush(dry * l + self.mix * wl), flush(dry * r + self.mix * wr))
    }

    /// Mono convenience: the two LFO taps are summed for a wide mono chorus.
    #[inline]
    pub fn process_mono(&mut self, x: f32) -> f32 {
        let (l, r) = self.process_stereo(x, x);
        0.5 * (l + r)
    }
}

/// Pure vibrato: a single modulated delay, 100 % wet.
#[derive(Clone, Debug)]
pub struct Vibrato {
    line: DelayLine,
    sample_rate: f32,
    phase: f64,
    rate_hz: f32,
    center_ms: f32,
    depth_ms: f32,
}

impl Vibrato {
    /// Defaults: 5 Hz, 5 ms centre, 2 ms depth.
    pub fn new(sample_rate: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 0.0 { sample_rate } else { 48_000.0 };
        Self {
            line: DelayLine::from_ms(fs, 40.0),
            sample_rate: fs,
            phase: 0.0,
            rate_hz: 5.0,
            center_ms: 5.0,
            depth_ms: 2.0,
        }
    }

    pub fn set(&mut self, rate_hz: f32, center_ms: f32, depth_ms: f32) {
        self.rate_hz = clamp(rate_hz, 0.0, 30.0);
        self.center_ms = clamp(center_ms, 1.0, 30.0);
        self.depth_ms = clamp(depth_ms, 0.0, 10.0).min(self.center_ms - 1.0);
    }

    pub fn reset(&mut self) {
        self.line.reset();
        self.phase = 0.0;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let fs = self.sample_rate;
        self.phase += TAU as f64 * self.rate_hz as f64 / fs as f64;
        if self.phase >= TAU as f64 {
            self.phase -= TAU as f64;
        }
        let delay = ms_to_samples(self.center_ms + self.depth_ms * (self.phase as f32).sin(), fs);
        self.line.write(x);
        flush(self.line.read_cubic(delay))
    }
}

/// Feedback comb with a one-pole low-pass in the loop.
/// `damping` 0 = bright loop, 1 = dark loop.
#[derive(Clone, Debug)]
pub struct Comb {
    line: DelayLine,
    sample_rate: f32,
    delay_samples: f32,
    feedback: f32,
    damping: f32,
    lp: f32,
}

impl Comb {
    /// `max_delay_ms` sets the allocated line length.
    pub fn new(sample_rate: f32, max_delay_ms: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 0.0 { sample_rate } else { 48_000.0 };
        Self {
            line: DelayLine::from_ms(fs, max_delay_ms.max(2.0)),
            sample_rate: fs,
            delay_samples: ms_to_samples(10.0, fs),
            feedback: 0.5,
            damping: 0.2,
            lp: 0.0,
        }
    }

    /// Delay in ms, feedback in `-0.99..0.99`, damping `0..1`.
    pub fn set(&mut self, delay_ms: f32, feedback: f32, damping: f32) {
        let max_ms = self.line.max_delay() as f32 * 1000.0 / self.sample_rate;
        self.delay_samples = ms_to_samples(clamp(delay_ms, 0.05, max_ms - 1.0), self.sample_rate).max(1.0);
        self.feedback = clamp(feedback, -0.99, 0.99);
        self.damping = clamp(damping, 0.0, 1.0);
    }

    pub fn reset(&mut self) {
        self.line.reset();
        self.lp = 0.0;
    }

    /// Process `x`, returning `x + feedback * damp(delayed)`. Feedback can be negative.
    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        // Reading before writing sees the previous sample as tap(0), so use delay - 1.
        let d = self.line.read_cubic((self.delay_samples - 1.0).max(0.0));
        let a = 1.0 - self.damping;
        self.lp = flush(self.lp + a * (d - self.lp));
        let y = sanitize(x) + self.feedback * self.lp;
        self.line.write(y);
        flush(y)
    }

    /// Feed-forward comb (the classic FIR comb for pick-position / static coloration).
    #[inline]
    pub fn process_feedforward(&mut self, x: f32, delay_samples: f32) -> f32 {
        self.line.write(x);
        let d = self.line.read_cubic(delay_samples.max(1.0));
        flush(sanitize(x) + self.feedback * d)
    }

    /// Last delayed tap (without writing).
    pub fn last_tap(&self) -> f32 {
        self.line.read_cubic(self.delay_samples)
    }
}

/// Schroeder all-pass diffuser: `y = -g * v + v[n-M]`, `v = x + g * v[n-M]`.
/// Unity magnitude response at every frequency; used to build early-reflection density.
#[derive(Clone, Debug)]
pub struct AllpassDiffuser {
    line: DelayLine,
    sample_rate: f32,
    delay_samples: f32,
    gain: f32,
}

impl AllpassDiffuser {
    pub fn new(sample_rate: f32, delay_ms: f32, gain: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 0.0 { sample_rate } else { 48_000.0 };
        let max_ms = (delay_ms.abs() * 2.0 + 10.0).max(20.0);
        let mut a = Self {
            line: DelayLine::from_ms(fs, max_ms),
            sample_rate: fs,
            delay_samples: ms_to_samples(delay_ms.max(0.05), fs),
            gain: clamp(gain, 0.0, 0.95),
        };
        a.delay_samples = a.delay_samples.max(1.0).min(a.line.max_delay() as f32 - 2.0);
        a
    }

    pub fn set(&mut self, delay_ms: f32, gain: f32) {
        let max_ms = self.line.max_delay() as f32 * 1000.0 / self.sample_rate;
        self.delay_samples = ms_to_samples(clamp(delay_ms, 0.05, max_ms - 1.0), self.sample_rate).max(1.0);
        self.gain = clamp(gain, 0.0, 0.95);
    }

    pub fn set_gain(&mut self, gain: f32) {
        self.gain = clamp(gain, 0.0, 0.95);
    }

    pub fn reset(&mut self) {
        self.line.reset();
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let d = self.line.read_cubic(self.delay_samples);
        let v = sanitize(x) + self.gain * d;
        let y = -self.gain * v + d;
        self.line.write(v);
        flush(y)
    }
}

/// One early-reflection tap with equal-power pan (`pan` -1 left .. +1 right).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tap {
    pub delay_ms: f32,
    pub gain: f32,
    pub pan: f32,
}

impl Tap {
    pub fn new(delay_ms: f32, gain: f32, pan: f32) -> Self {
        Self { delay_ms, gain, pan }
    }

    fn gains(&self) -> (f32, f32) {
        let (l, r) = equal_power_pan(self.pan);
        (self.gain * l * std::f32::consts::SQRT_2, self.gain * r * std::f32::consts::SQRT_2)
    }
}

/// Multi-tap delay used for early reflections / stereo spreading.
#[derive(Clone, Debug)]
pub struct MultiTapDelay {
    line: DelayLine,
    sample_rate: f32,
    taps: Vec<Tap>,
}

impl MultiTapDelay {
    pub fn new(sample_rate: f32, max_delay_ms: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 0.0 { sample_rate } else { 48_000.0 };
        Self { line: DelayLine::from_ms(fs, max_delay_ms.max(2.0)), sample_rate: fs, taps: Vec::new() }
    }

    /// A compact stereo room early-reflection pattern (7 taps, 7–38 ms).
    pub fn room(sample_rate: f32) -> Self {
        let mut m = Self::new(sample_rate, 120.0);
        m.set_taps(&[
            Tap::new(7.1, 0.72, -0.65),
            Tap::new(11.3, 0.60, 0.55),
            Tap::new(13.7, 0.52, -0.30),
            Tap::new(17.9, 0.44, 0.75),
            Tap::new(23.1, 0.36, -0.80),
            Tap::new(29.3, 0.29, 0.35),
            Tap::new(37.7, 0.22, -0.15),
        ]);
        m
    }

    /// A brighter, wider plate-like early pattern.
    pub fn plate(sample_rate: f32) -> Self {
        let mut m = Self::new(sample_rate, 120.0);
        m.set_taps(&[
            Tap::new(3.7, 0.60, -0.8),
            Tap::new(5.3, 0.56, 0.85),
            Tap::new(7.7, 0.50, -0.5),
            Tap::new(9.1, 0.46, 0.6),
            Tap::new(11.9, 0.40, -0.9),
            Tap::new(15.1, 0.34, 0.45),
            Tap::new(19.3, 0.28, -0.25),
            Tap::new(24.7, 0.22, 0.7),
        ]);
        m
    }

    pub fn set_taps(&mut self, taps: &[Tap]) {
        let max_ms = self.line.max_delay() as f32 * 1000.0 / self.sample_rate;
        self.taps.clear();
        self.taps.extend(taps.iter().map(|t| Tap {
            delay_ms: clamp(t.delay_ms, 0.0, max_ms - 1.0),
            gain: if t.gain.is_finite() { t.gain } else { 0.0 },
            pan: clamp(t.pan, -1.0, 1.0),
        }));
    }

    pub fn taps(&self) -> &[Tap] {
        &self.taps
    }

    pub fn reset(&mut self) {
        self.line.reset();
    }

    /// Write `x` and sum all taps into a stereo pair.
    #[inline]
    pub fn process_stereo(&mut self, x: f32) -> (f32, f32) {
        self.line.write(x);
        let fs = self.sample_rate;
        let (mut l, mut r) = (0.0f32, 0.0f32);
        for t in &self.taps {
            let d = self.line.read_linear(ms_to_samples(t.delay_ms, fs));
            let (gl, gr) = t.gains();
            l += gl * d;
            r += gr * d;
        }
        (flush(l), flush(r))
    }

    #[inline]
    pub fn process_mono(&mut self, x: f32) -> f32 {
        let (l, r) = self.process_stereo(x);
        0.5 * (l + r)
    }
}

/// Alias for [`MultiTapDelay`] communicating its reverb use.
pub type EarlyReflections = MultiTapDelay;

const BASE8_MS: [f32; 8] = [23.1, 29.7, 34.9, 37.3, 41.9, 47.1, 53.7, 59.9];
const BASE16_MS: [f32; 16] =
    [21.1, 25.3, 28.7, 31.9, 34.3, 37.1, 41.3, 44.9, 47.9, 51.7, 55.1, 58.3, 61.7, 65.3, 69.1, 73.9];
const BASE8_MAX: f32 = 59.9;
const BASE16_MAX: f32 = 73.9;

/// 8- or 16-line feedback delay network reverb with a normalized Hadamard matrix, per-line
/// damping, RT60 feedback gains, slow delay modulation and stereo output.
///
/// Supports `N = 8` (`Fdn8`) and `N = 16` (`Fdn16`). Construction allocates the delay lines;
/// processing is allocation-free.
#[derive(Clone, Debug)]
pub struct Fdn<const N: usize> {
    sample_rate: f32,
    lines: Vec<DelayLine>,
    base_delays: [f32; N],
    gains: [f32; N],
    lp: [f32; N],
    damp_coeff: f32,
    damping_hz: f32,
    mod_depth: f32,
    mod_ms: f32,
    mod_phase: [f32; N],
    mod_rate: [f32; N],
    mod_phase0: [f32; N],
    hadamard: [[f32; N]; N],
    in_sign: [f32; N],
    out_l: [f32; N],
    out_r: [f32; N],
    rt60: f32,
    size_ms: f32,
    max_size_ms: f32,
    norm: f32,
}

impl<const N: usize> Fdn<N> {
    /// `rt60_s` seconds, `size_ms` longest line delay, `damping_hz` low-pass corner of the loop,
    /// `modulation_ms` delay modulation depth.
    pub fn new(sample_rate: f32, rt60_s: f32, size_ms: f32, damping_hz: f32, modulation_ms: f32) -> Self {
        assert!(N == 8 || N == 16, "Fdn supports 8 or 16 lines");
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        let size = clamp(size_ms, 4.0, 400.0);
        let max_size = (size * 1.5).max(60.0).min(500.0);
        let mod_ms = clamp(modulation_ms, 0.0, 10.0);
        let norm = 1.0 / (N as f32).sqrt();
        let hadamard = std::array::from_fn(|i| {
            std::array::from_fn(|j| {
                let bits = (i & j).count_ones();
                if bits % 2 == 0 { norm } else { -norm }
            })
        });
        let in_sign = std::array::from_fn(|i| if i % 2 == 0 { 1.0 } else { -1.0 });
        let out_l = std::array::from_fn(|i| if i % 2 == 0 { 1.0 } else { -1.0 });
        let out_r = std::array::from_fn(|i| if (i / 2) % 2 == 0 { 1.0 } else { -1.0 });
        let mod_rate = std::array::from_fn(|i| 0.11 + 0.037 * i as f32);
        let mod_phase0 = std::array::from_fn(|i| (i as f32 * 2.399_963_2) % TAU);
        let mod_depth = ms_to_samples(mod_ms, fs);
        let max_delay_samples = ((max_size * 1.08 + mod_ms + 20.0) * fs / 1000.0).ceil() as usize + 8;
        let lines = (0..N).map(|_| DelayLine::new(max_delay_samples)).collect();
        let mut fdn = Self {
            sample_rate: fs,
            lines,
            base_delays: [0.0; N],
            gains: [0.0; N],
            lp: [0.0; N],
            damp_coeff: 0.5,
            damping_hz: 8000.0,
            mod_depth,
            mod_ms,
            mod_phase: mod_phase0,
            mod_rate,
            mod_phase0,
            hadamard,
            in_sign,
            out_l,
            out_r,
            rt60: clamp(rt60_s, 0.05, 120.0),
            size_ms: size,
            max_size_ms: max_size,
            norm,
        };
        fdn.rebuild_delays();
        fdn.set_damping(damping_hz);
        fdn.update_gains();
        fdn
    }

    fn base_ms_array() -> [f32; N] {
        std::array::from_fn(|i| if N == 8 { BASE8_MS[i % 8] } else { BASE16_MS[i % 16] })
    }

    fn rebuild_delays(&mut self) {
        let base = Self::base_ms_array();
        let max_ref = if N == 8 { BASE8_MAX } else { BASE16_MAX };
        let scale = self.size_ms / max_ref;
        let fs = self.sample_rate;
        for i in 0..N {
            self.base_delays[i] = (base[i] * scale * fs / 1000.0).max(2.0);
        }
    }

    fn update_gains(&mut self) {
        let fs = self.sample_rate as f64;
        for i in 0..N {
            let delay_s = self.base_delays[i] as f64 / fs;
            let g = 10.0f64.powf(-3.0 * delay_s / self.rt60.max(0.01) as f64);
            self.gains[i] = g.clamp(0.0, 0.999_99) as f32;
        }
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    /// Set the RT60 decay time in seconds, recomputing every loop gain.
    pub fn set_rt60(&mut self, rt60_s: f32) {
        self.rt60 = clamp(rt60_s, 0.05, 120.0);
        self.update_gains();
    }

    /// Set the low-pass damping corner in Hz.
    pub fn set_damping(&mut self, damping_hz: f32) {
        let fs = self.sample_rate;
        let fc = clamp_cutoff(damping_hz, fs);
        self.damping_hz = fc;
        self.damp_coeff = if fc >= 0.49 * fs { 1.0 } else { 1.0 - (-TAU * fc / fs).exp() };
        self.damp_coeff = self.damp_coeff.clamp(0.000_1, 1.0);
    }

    /// Set delay modulation depth in milliseconds (clamped 0..10).
    pub fn set_modulation_ms(&mut self, ms: f32) {
        self.mod_ms = clamp(ms, 0.0, 10.0);
        self.mod_depth = ms_to_samples(self.mod_ms, self.sample_rate);
    }

    /// Scale all delay lengths so the longest line is `size_ms` (clamped to allocated memory).
    pub fn set_size_ms(&mut self, size_ms: f32) {
        self.size_ms = clamp(size_ms, 4.0, self.max_size_ms);
        self.rebuild_delays();
        self.update_gains();
    }

    pub fn rt60(&self) -> f32 {
        self.rt60
    }

    pub fn size_ms(&self) -> f32 {
        self.size_ms
    }

    pub fn max_size_ms(&self) -> f32 {
        self.max_size_ms
    }

    pub fn damping_hz(&self) -> f32 {
        self.damping_hz
    }

    pub fn reset(&mut self) {
        for line in &mut self.lines {
            line.reset();
        }
        self.lp = [0.0; N];
        self.mod_phase = self.mod_phase0;
    }

    /// Process a stereo input frame and return the wet stereo output (no dry signal).
    pub fn process_stereo(&mut self, input_l: f32, input_r: f32) -> (f32, f32) {
        let l = sanitize(input_l);
        let r = sanitize(input_r);
        let fs = self.sample_rate;
        let mut out = [0.0f32; N];
        let max_delay = self.lines[0].max_delay() as f32 - 2.0;
        for i in 0..N {
            self.mod_phase[i] += TAU * self.mod_rate[i] / fs;
            if self.mod_phase[i] >= TAU {
                self.mod_phase[i] -= TAU;
            }
            let mod_offset = self.mod_depth * self.mod_phase[i].sin();
            let delay = (self.base_delays[i] + mod_offset).clamp(2.0, max_delay);
            let d = self.lines[i].read_cubic(delay);
            self.lp[i] = flush(self.lp[i] + self.damp_coeff * (d - self.lp[i]));
            out[i] = self.lp[i];
        }
        let mut out_l = 0.0f32;
        let mut out_r = 0.0f32;
        for i in 0..N {
            out_l += out[i] * self.out_l[i];
            out_r += out[i] * self.out_r[i];
        }
        // Hadamard mix of the damped, gain-scaled outputs.
        let mut mixed = [0.0f32; N];
        for i in 0..N {
            let mut s = 0.0f32;
            for j in 0..N {
                s += self.hadamard[i][j] * (self.gains[j] * out[j]);
            }
            mixed[i] = s;
        }
        for i in 0..N {
            let inp = if i % 2 == 0 { l } else { r } * self.in_sign[i] * self.norm;
            self.lines[i].write(inp + mixed[i]);
        }
        (flush(out_l * self.norm), flush(out_r * self.norm))
    }

    /// Mono input, mono wet output (average of left and right).
    #[inline]
    pub fn process_mono(&mut self, x: f32) -> f32 {
        let (l, r) = self.process_stereo(x, x);
        0.5 * (l + r)
    }
}

/// 8-line FDN reverb.
pub type Fdn8 = Fdn<8>;
/// 16-line FDN reverb.
pub type Fdn16 = Fdn<16>;

/// Dense algorithmic plate reverb: pre-delay, four all-pass diffusers, 16-line FDN.
/// Returns wet stereo; apply dry/wet in the plugin. Construction allocates; no per-sample allocation.
#[derive(Clone, Debug)]
pub struct Plate {
    sample_rate: f32,
    predelay: DelayLine,
    diffusers: Vec<AllpassDiffuser>,
    fdn: Fdn16,
    predelay_ms: f32,
    size_ms: f32,
    output_gain: f32,
}

impl Plate {
    pub fn new(sample_rate: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        let mut plate = Self {
            sample_rate: fs,
            predelay: DelayLine::from_ms(fs, 120.0),
            diffusers: vec![
                AllpassDiffuser::new(fs, 4.7, 0.62),
                AllpassDiffuser::new(fs, 7.9, 0.60),
                AllpassDiffuser::new(fs, 11.3, 0.58),
                AllpassDiffuser::new(fs, 14.9, 0.56),
            ],
            fdn: Fdn16::new(fs, 1.9, 38.0, 9000.0, 0.35),
            predelay_ms: 8.0,
            size_ms: 38.0,
            output_gain: 1.0,
        };
        plate.set_output_gain(1.0);
        plate
    }

    /// Set decay, damping corner, pre-delay and FDN size.
    pub fn set(&mut self, rt60_s: f32, damping_hz: f32, predelay_ms: f32, size_ms: f32) {
        self.fdn.set_rt60(rt60_s);
        self.fdn.set_damping(damping_hz);
        self.predelay_ms = clamp(predelay_ms, 0.0, 100.0);
        self.size_ms = clamp(size_ms, 8.0, self.fdn.max_size_ms());
        self.fdn.set_size_ms(self.size_ms);
    }

    pub fn set_output_gain(&mut self, gain: f32) {
        self.output_gain = clamp(gain, 0.0, 4.0);
    }

    pub fn set_rt60(&mut self, rt60_s: f32) {
        self.fdn.set_rt60(rt60_s);
    }

    pub fn reset(&mut self) {
        self.predelay.reset();
        for d in &mut self.diffusers {
            d.reset();
        }
        self.fdn.reset();
    }

    /// Wet stereo output from a stereo input.
    pub fn process_stereo(&mut self, l: f32, r: f32) -> (f32, f32) {
        let fs = self.sample_rate;
        let mono = 0.5 * (sanitize(l) + sanitize(r));
        let pd = ms_to_samples(self.predelay_ms, fs);
        self.predelay.write(mono);
        let mut x = self.predelay.read_linear(pd);
        for d in &mut self.diffusers {
            x = d.process(x);
        }
        let (wl, wr) = self.fdn.process_stereo(x, x);
        (flush(wl * self.output_gain), flush(wr * self.output_gain))
    }

    pub fn process_mono(&mut self, x: f32) -> f32 {
        let (l, r) = self.process_stereo(x, x);
        0.5 * (l + r)
    }
}

/// Natural small/medium room: early reflections plus a short 8-line FDN tail.
#[derive(Clone, Debug)]
pub struct Room {
    sample_rate: f32,
    predelay: DelayLine,
    early: MultiTapDelay,
    fdn: Fdn8,
    predelay_ms: f32,
    early_mix: f32,
    late_mix: f32,
    output_gain: f32,
}

impl Room {
    pub fn new(sample_rate: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        Self {
            sample_rate: fs,
            predelay: DelayLine::from_ms(fs, 100.0),
            early: MultiTapDelay::room(fs),
            fdn: Fdn8::new(fs, 0.65, 22.0, 7500.0, 0.18),
            predelay_ms: 6.0,
            early_mix: 0.65,
            late_mix: 0.85,
            output_gain: 1.0,
        }
    }

    /// `rt60_s`, FDN size in ms, damping corner in Hz, early/late balance 0..1 (0 = only late).
    pub fn set(&mut self, rt60_s: f32, size_ms: f32, damping_hz: f32, early_mix: f32) {
        self.fdn.set_rt60(rt60_s);
        self.fdn.set_size_ms(size_ms);
        self.fdn.set_damping(damping_hz);
        self.early_mix = clamp(early_mix, 0.0, 1.0);
    }

    pub fn set_predelay_ms(&mut self, ms: f32) {
        self.predelay_ms = clamp(ms, 0.0, 90.0);
    }

    pub fn set_output_gain(&mut self, gain: f32) {
        self.output_gain = clamp(gain, 0.0, 4.0);
    }

    pub fn reset(&mut self) {
        self.predelay.reset();
        self.early.reset();
        self.fdn.reset();
    }

    pub fn process_stereo(&mut self, l: f32, r: f32) -> (f32, f32) {
        let fs = self.sample_rate;
        let mono = 0.5 * (sanitize(l) + sanitize(r));
        self.predelay.write(mono);
        let x = self.predelay.read_linear(ms_to_samples(self.predelay_ms, fs));
        let (el, er) = self.early.process_stereo(x);
        let (ll, lr) = self.fdn.process_stereo(x, x);
        let g = self.output_gain;
        (flush((self.early_mix * el + self.late_mix * ll) * g), flush((self.early_mix * er + self.late_mix * lr) * g))
    }

    pub fn process_mono(&mut self, x: f32) -> f32 {
        let (l, r) = self.process_stereo(x, x);
        0.5 * (l + r)
    }
}

#[derive(Clone, Debug)]
struct SpringLine {
    delay: DelayLine,
    delay_samples: f32,
    aps: Vec<AllpassDiffuser>,
    lp: f32,
    damp_coeff: f32,
    feedback: f32,
    input_gain: f32,
}

impl SpringLine {
    fn new(
        sample_rate: f32,
        delay_ms: f32,
        dispersion_gain: f32,
        decay_s: f32,
        damping_hz: f32,
        input_gain: f32,
    ) -> Self {
        let fs = sample_rate;
        let mut aps = Vec::with_capacity(3);
        for (i, base_ms) in [0.83f32, 1.37, 2.09].into_iter().enumerate() {
            aps.push(AllpassDiffuser::new(fs, delay_ms * 0.09 + base_ms + i as f32 * 0.41, dispersion_gain));
        }
        let delay_sec = delay_ms * 0.001;
        let fb = 10.0f32.powf(-3.0 * delay_sec / decay_s.max(0.02)).clamp(0.0, 0.9995);
        let fc = clamp_cutoff(damping_hz, fs);
        let damp_coeff = (1.0 - (-TAU * fc / fs).exp()).clamp(0.0005, 1.0);
        Self {
            delay: DelayLine::from_ms(fs, delay_ms * 2.0 + 40.0),
            delay_samples: ms_to_samples(delay_ms, fs),
            aps,
            lp: 0.0,
            damp_coeff,
            feedback: fb,
            input_gain,
        }
    }

    fn configure(&mut self, delay_ms: f32, dispersion_gain: f32, decay_s: f32, damping_hz: f32, sample_rate: f32) {
        let max_ms = self.delay.max_delay() as f32 * 1000.0 / sample_rate;
        self.delay_samples = ms_to_samples(clamp(delay_ms, 2.0, max_ms - 2.0), sample_rate).max(2.0);
        for (i, ap) in self.aps.iter_mut().enumerate() {
            let max_ap = ap.line.max_delay() as f32 * 1000.0 / sample_rate;
            ap.set(clamp(delay_ms * 0.09 + 0.83 + i as f32 * 0.62, 0.1, max_ap - 1.0), dispersion_gain);
        }
        let delay_sec = self.delay_samples / sample_rate;
        self.feedback = 10.0f32.powf(-3.0 * delay_sec / decay_s.max(0.02)).clamp(0.0, 0.9995);
        let fc = clamp_cutoff(damping_hz, sample_rate);
        self.damp_coeff = (1.0 - (-TAU * fc / sample_rate).exp()).clamp(0.0005, 1.0);
    }

    fn reset(&mut self) {
        self.delay.reset();
        for ap in &mut self.aps {
            ap.reset();
        }
        self.lp = 0.0;
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let d = self.delay.read_cubic(self.delay_samples);
        let mut y = d;
        for ap in &mut self.aps {
            y = ap.process(y);
        }
        self.lp = flush(self.lp + self.damp_coeff * (y - self.lp));
        let out = self.lp;
        self.delay.write(sanitize(x) * self.input_gain + self.feedback * out);
        flush(out)
    }
}

/// Electro-mechanical spring reverb model: three slightly detuned spring lines, each a delay
/// loop with a cascade of all-pass sections (dispersion/chirp), low-pass damping and decay.
/// Stereo output is a weighted blend of the springs.
#[derive(Clone, Debug)]
pub struct Spring {
    sample_rate: f32,
    lines: Vec<SpringLine>,
    decay_s: f32,
    damping_hz: f32,
    tension: f32,
    output_gain: f32,
}

impl Spring {
    pub fn new(sample_rate: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        let lines = vec![
            SpringLine::new(fs, 27.3, 0.62, 1.1, 5200.0, 0.6),
            SpringLine::new(fs, 31.9, 0.66, 1.25, 4600.0, 0.55),
            SpringLine::new(fs, 37.1, 0.58, 1.4, 5800.0, 0.5),
        ];
        Self { sample_rate: fs, lines, decay_s: 1.1, damping_hz: 5200.0, tension: 0.62, output_gain: 1.0 }
    }

    /// Decay in seconds, damping corner in Hz, tension 0..1 (controls all-pass dispersion and decay).
    pub fn set(&mut self, decay_s: f32, damping_hz: f32, tension: f32) {
        self.decay_s = clamp(decay_s, 0.05, 10.0);
        self.damping_hz = clamp_cutoff(damping_hz, self.sample_rate);
        self.tension = clamp(tension, 0.0, 1.0);
        let gain = 0.38 + 0.36 * self.tension;
        let base_delays = [27.3f32, 31.9, 37.1];
        for (i, line) in self.lines.iter_mut().enumerate() {
            let stretch = 0.72 + 0.55 * self.tension;
            line.configure(
                base_delays[i] * stretch,
                gain,
                self.decay_s * (0.85 + 0.12 * i as f32),
                self.damping_hz,
                self.sample_rate,
            );
        }
    }

    pub fn set_output_gain(&mut self, gain: f32) {
        self.output_gain = clamp(gain, 0.0, 4.0);
    }

    pub fn reset(&mut self) {
        for line in &mut self.lines {
            line.reset();
        }
    }

    pub fn process_stereo(&mut self, l: f32, r: f32) -> (f32, f32) {
        let x = 0.5 * (sanitize(l) + sanitize(r));
        let y0 = self.lines[0].process(x);
        let y1 = self.lines[1].process(x);
        let y2 = self.lines[2].process(x);
        let g = self.output_gain;
        (flush((0.85 * y0 - 0.35 * y1 + 0.45 * y2) * g), flush((0.35 * y0 + 0.85 * y1 - 0.45 * y2) * g))
    }

    pub fn process_mono(&mut self, x: f32) -> f32 {
        let (l, r) = self.process_stereo(x, x);
        0.5 * (l + r)
    }
}

/// Granular (two overlapping Hann-windowed taps) pitch shifter for shimmer and creative FX.
/// `ratio` is the playback rate: 2.0 is one octave up, 0.5 one octave down (clamped 0.25..4).
/// The output is 100 % wet. Inherent approximate latency is `base + window / 2` samples.
#[derive(Clone, Debug)]
pub struct PitchShifter {
    line: DelayLine,
    sample_rate: f32,
    window_samples: f32,
    base_samples: f32,
    phase: f64,
    ratio: f32,
}

impl PitchShifter {
    /// Default window 40 ms.
    pub fn new(sample_rate: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        Self {
            line: DelayLine::new((ms_to_samples(210.0, fs).ceil() as usize) + 8),
            sample_rate: fs,
            window_samples: ms_to_samples(40.0, fs),
            base_samples: 3.0,
            phase: 0.0,
            ratio: 1.0,
        }
    }

    pub fn set_ratio(&mut self, ratio: f32) {
        self.ratio = clamp(ratio, 0.25, 4.0);
    }

    pub fn ratio(&self) -> f32 {
        self.ratio
    }

    /// Window length in milliseconds (clamped 5..180).
    pub fn set_window_ms(&mut self, ms: f32) {
        let ms = clamp(ms, 5.0, 180.0);
        self.window_samples = ms_to_samples(ms, self.sample_rate);
    }

    pub fn reset(&mut self) {
        self.line.reset();
        self.phase = 0.0;
    }

    /// Approximate inherent delay in samples.
    pub fn latency_samples(&self) -> usize {
        (self.base_samples + 0.5 * self.window_samples).round() as usize
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let x = sanitize(x);
        self.line.write(x);
        let w = self.window_samples;
        let delta = (1.0 - self.ratio as f64) / w as f64;
        self.phase += delta;
        self.phase = self.phase.rem_euclid(1.0);
        let p1 = self.phase as f32;
        let p2 = (p1 + 0.5).fract();
        let d1 = self.base_samples + p1 * w;
        let d2 = self.base_samples + p2 * w;
        let s1 = self.line.read_cubic(d1);
        let s2 = self.line.read_cubic(d2);
        let w1 = (PI * p1).sin().powi(2);
        let w2 = (PI * p2).sin().powi(2);
        flush(s1 * w1 + s2 * w2)
    }
}

/// Shimmer reverb block: 16-line FDN with an octave-shifted (or semitone-shifted) feedback path.
/// Wet-only stereo output. The pitch shifters are inside the feedback loop and in parallel.
#[derive(Clone, Debug)]
pub struct Shimmer {
    fdn: Fdn16,
    shift_l: PitchShifter,
    shift_r: PitchShifter,
    feedback: f32,
    shimmer_mix: f32,
    fb_l: f32,
    fb_r: f32,
    wet_gain: f32,
}

impl Shimmer {
    pub fn new(sample_rate: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        let mut shift_l = PitchShifter::new(fs);
        let mut shift_r = PitchShifter::new(fs);
        shift_l.set_ratio(2.0);
        shift_r.set_ratio(2.0);
        Self {
            fdn: Fdn16::new(fs, 3.2, 54.0, 7500.0, 0.45),
            shift_l,
            shift_r,
            feedback: 0.55,
            shimmer_mix: 0.45,
            fb_l: 0.0,
            fb_r: 0.0,
            wet_gain: 1.0,
        }
    }

    /// Feedback amount (0..0.85), shift in semitones (-24..24, usually +12), RT60, damping, size.
    pub fn set(&mut self, feedback: f32, semitones: f32, rt60_s: f32, damping_hz: f32, size_ms: f32) {
        self.feedback = clamp(feedback, 0.0, 0.85);
        let ratio = 2.0f32.powf(clamp(semitones, -24.0, 24.0) / 12.0);
        self.shift_l.set_ratio(ratio);
        self.shift_r.set_ratio(ratio);
        self.fdn.set_rt60(rt60_s);
        self.fdn.set_damping(damping_hz);
        self.fdn.set_size_ms(size_ms);
    }

    pub fn set_shimmer_mix(&mut self, mix: f32) {
        self.shimmer_mix = clamp(mix, 0.0, 1.0);
    }

    /// Set the wet output gain (default 1.0). Output is softly protected at +12 dBFS.
    pub fn set_output_gain(&mut self, gain: f32) {
        self.wet_gain = clamp(gain, 0.0, 4.0);
    }

    pub fn reset(&mut self) {
        self.fdn.reset();
        self.shift_l.reset();
        self.shift_r.reset();
        self.fb_l = 0.0;
        self.fb_r = 0.0;
    }

    pub fn process_stereo(&mut self, l: f32, r: f32) -> (f32, f32) {
        let in_l = sanitize(l) + self.feedback * self.fb_l;
        let in_r = sanitize(r) + self.feedback * self.fb_r;
        let (wl, wr) = self.fdn.process_stereo(in_l, in_r);
        let sl = self.shift_l.process(wl);
        let sr = self.shift_r.process(wr);
        // Soft-limit the shifted feedback so high-Q FDN resonances cannot run away.
        self.fb_l = soft_limit(sl, 1.0, 2.0);
        self.fb_r = soft_limit(sr, 1.0, 2.0);
        let g = self.wet_gain;
        (
            flush(soft_limit((wl + self.shimmer_mix * sl) * g, 4.0, 8.0)),
            flush(soft_limit((wr + self.shimmer_mix * sr) * g, 4.0, 8.0)),
        )
    }

    pub fn process_mono(&mut self, x: f32) -> f32 {
        let (l, r) = self.process_stereo(x, x);
        0.5 * (l + r)
    }
}

/// Small utility: removes DC from a delay/reverb feedback path without touching the direct sound.
/// Provided as a building block for tape/analog delay designs.
#[derive(Clone, Copy, Debug, Default)]
pub struct LoopDcBlocker(DcBlocker);

impl LoopDcBlocker {
    pub fn new(sample_rate: f32) -> Self {
        Self(DcBlocker::new(sample_rate, 12.0))
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.0.process(x)
    }

    pub fn reset(&mut self) {
        self.0.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::flush;

    #[test]
    fn delay_line_integer_and_fractional_reads() {
        let mut line = DelayLine::new(64);
        assert_eq!(line.read_cubic(0.0), 0.0);
        line.write(1.0);
        line.write(2.0);
        line.write(3.0);
        assert_eq!(line.tap(0), 3.0);
        assert_eq!(line.tap(1), 2.0);
        assert_eq!(line.tap(2), 1.0);
        assert_eq!(line.tap(3), 0.0);
        assert_eq!(line.read_linear(0.0), 3.0);
        assert!((line.read_linear(0.5) - 2.5).abs() < 1e-6);
        // Constant signal is reproduced exactly at any fractional delay.
        let mut line = DelayLine::new(128);
        for _ in 0..100 {
            line.write(0.75);
        }
        for d in [0.0f32, 0.25, 0.5, 0.999, 1.0, 3.37, 10.5, 40.0] {
            assert!((line.read_linear(d) - 0.75).abs() < 1e-5, "linear d={d}");
            assert!((line.read_cubic(d) - 0.75).abs() < 1e-5, "cubic d={d}");
        }
        // Linear ramp: cubic interpolation is exact for polynomials up to degree 3.
        let mut line = DelayLine::new(128);
        for n in 0..80 {
            line.write(n as f32);
        }
        for d in [0.0f32, 0.5, 1.25, 2.75, 10.3] {
            let expected = 79.0 - d;
            assert!((line.read_cubic(d) - expected).abs() < 0.01, "ramp d={d}: {} vs {expected}", line.read_cubic(d));
        }
        // Out-of-range delays clamp instead of panicking.
        assert!(line.read_cubic(1e9).is_finite());
        assert!(line.read_linear(-5.0).is_finite());
        line.write(f32::NAN);
        assert_eq!(line.tap(0), 0.0);
        line.reset();
        assert_eq!(line.tap(0), 0.0);
    }

    #[test]
    fn delay_line_fractional_sine_accuracy() {
        let fs = 48_000.0f32;
        let freq = 1000.0f32;
        let mut line = DelayLine::new(256);
        let delay = 17.35f32;
        let mut max_err_cubic = 0.0f32;
        let mut max_err_linear = 0.0f32;
        for n in 0..2000 {
            let x = (TAU * freq * n as f32 / fs).sin();
            line.write(x);
            if n > 100 {
                let expected = (TAU * freq * (n as f32 - delay) / fs).sin();
                max_err_cubic = max_err_cubic.max((line.read_cubic(delay) - expected).abs());
                max_err_linear = max_err_linear.max((line.read_linear(delay) - expected).abs());
            }
        }
        assert!(max_err_cubic < 0.005, "cubic error {max_err_cubic}");
        assert!(max_err_cubic < max_err_linear, "cubic {max_err_cubic} linear {max_err_linear}");
    }

    #[test]
    fn delay_line_process_delay_zero_is_identity() {
        let mut line = DelayLine::new(16);
        for i in 0..50 {
            let x = (i as f32 * 0.13).sin();
            assert!((line.process(x, 0.0) - x).abs() < 1e-6);
        }
    }

    #[test]
    fn chorus_and_vibrato_produce_signal_and_stay_finite() {
        let fs = 48_000.0f32;
        let mut chorus = Chorus::new(fs);
        chorus.set(0.8, 12.0, 5.0, 0.6, 0.2);
        let (mut energy, mut diff) = (0.0f32, 0.0f32);
        let mut l_prev = 0.0f32;
        for i in 0..48_000 {
            let x = (TAU * 220.0 * i as f32 / fs).sin();
            let (l, r) = chorus.process_stereo(x, x);
            assert!(l.is_finite() && r.is_finite());
            energy += l * l;
            if i > 1000 {
                diff += (l - r).abs();
            }
            l_prev = l;
        }
        assert!(energy > 1000.0);
        assert!(diff > 10.0, "stereo chorus should decorrelate channels");
        assert!(l_prev.is_finite());
        chorus.reset();
        assert_eq!(chorus.process_stereo(0.0, 0.0), (0.0, 0.0));
        // NaN input never poisons the state.
        let _ = chorus.process_stereo(f32::NAN, f32::INFINITY);
        assert!(chorus.process_stereo(0.0, 0.0).0.is_finite());
        // Dry-only chorus is transparent.
        let mut clean = Chorus::new(fs);
        clean.set(0.8, 12.0, 5.0, 5.0, 0.0);
        clean.set_mix(0.0);
        for _ in 0..100 {
            let x = 0.37;
            assert_eq!(clean.process_stereo(x, -x), (x, -x));
        }

        let mut vib = Vibrato::new(fs);
        vib.set(5.0, 5.0, 2.0);
        let mut peak = 0.0f32;
        for i in 0..48_000 {
            let x = (TAU * 440.0 * i as f32 / fs).sin();
            let y = vib.process(x);
            assert!(y.is_finite());
            if i > 1000 {
                peak = peak.max(y.abs());
            }
        }
        assert!(peak > 0.5 && peak <= 1.05, "vibrato peak {peak}");
        vib.reset();
        assert_eq!(vib.process(0.0), 0.0);
    }

    #[test]
    fn comb_echo_timing_and_feedback() {
        let fs = 48_000.0f32;
        let mut comb = Comb::new(fs, 100.0);
        comb.set(10.0, 0.5, 0.0); // 480 samples
        let delay = ms_to_samples(10.0, fs).round() as usize;
        let mut out = Vec::new();
        for n in 0..2000 {
            let x = if n == 100 { 1.0 } else { 0.0 };
            out.push(comb.process(x));
        }
        assert!((out[100] - 1.0).abs() < 1e-5);
        let first_echo = 100 + delay;
        assert!((out[first_echo] - 0.5).abs() < 0.02, "echo {}", out[first_echo]);
        let second_echo = 100 + 2 * delay;
        assert!((out[second_echo] - 0.25).abs() < 0.02, "echo2 {}", out[second_echo]);
        // Stability at maximum feedback.
        let mut comb = Comb::new(fs, 50.0);
        comb.set(5.0, 0.99, 0.1);
        let mut peak = 0.0f32;
        for n in 0..96_000 {
            let x = if n == 0 { 1.0 } else { 0.0 };
            let y = comb.process(x);
            assert!(y.is_finite());
            peak = peak.max(y.abs());
        }
        assert!(peak < 30.0);
        comb.reset();
        assert_eq!(comb.process(0.0), 0.0);
        comb.set(f32::NAN, f32::NAN, f32::NAN);
        assert!(comb.process(1.0).is_finite());
    }

    #[test]
    fn allpass_is_energy_preserving_and_delays() {
        let fs = 48_000.0f32;
        let mut ap = AllpassDiffuser::new(fs, 5.0, 0.6);
        let mut out_energy = 0.0f64;
        let mut delayed_term = 0.0f32;
        let delay = ms_to_samples(5.0, fs).round() as usize;
        for n in 0..4800 {
            let x = if n == 0 { 1.0 } else { 0.0 };
            let y = ap.process(x);
            assert!(y.is_finite());
            out_energy += (y * y) as f64;
            // The all-pass delivers the delayed term at n = delay + 1 (read-before-write).
            if n == delay + 1 {
                delayed_term = y;
            }
        }
        // Schroeder all-pass is lossless: unit impulse energy and y[M+1] = 1 - g^2.
        assert!((out_energy - 1.0).abs() < 1e-3, "energy {out_energy}");
        assert!((delayed_term - (1.0 - 0.36)).abs() < 0.02, "delayed term {delayed_term}");
        // Sine in -> same amplitude out after settling.
        let mut ap = AllpassDiffuser::new(fs, 4.0, 0.65);
        let mut peak = 0.0f32;
        for n in 0..4800 {
            let x = (TAU * 500.0 * n as f32 / fs).sin();
            let y = ap.process(x);
            if n > 2400 {
                peak = peak.max(y.abs());
            }
        }
        assert!((peak - 1.0).abs() < 0.02, "allpass peak {peak}");
        ap.reset();
        assert_eq!(ap.process(0.0), 0.0);
    }

    #[test]
    fn multi_tap_reflections_arrive_on_time() {
        let fs = 48_000.0f32;
        let mut mt = MultiTapDelay::new(fs, 100.0);
        mt.set_taps(&[Tap::new(10.0, 1.0, -1.0), Tap::new(20.0, 1.0, 1.0)]);
        let d1 = ms_to_samples(10.0, fs).round() as usize;
        let d2 = ms_to_samples(20.0, fs).round() as usize;
        let mut left = Vec::new();
        let mut right = Vec::new();
        for n in 0..2000 {
            let x = if n == 0 { 1.0 } else { 0.0 };
            let (l, r) = mt.process_stereo(x);
            left.push(l);
            right.push(r);
        }
        // Pan -1: only left; pan +1: only right.
        assert!(left[d1] > 0.9 && right[d1].abs() < 0.1, "tap1 l={} r={}", left[d1], right[d1]);
        assert!(right[d2] > 0.9 && left[d2].abs() < 0.1, "tap2 l={} r={}", left[d2], right[d2]);
        mt.reset();
        assert_eq!(mt.process_stereo(0.0), (0.0, 0.0));
        let room = MultiTapDelay::room(fs);
        assert!(!room.taps().is_empty());
        let plate = MultiTapDelay::plate(fs);
        assert!(plate.taps().len() >= 6);
    }

    fn rms(buf: &[f32]) -> f32 {
        (buf.iter().map(|x| (*x as f64) * (*x as f64)).sum::<f64>() / buf.len().max(1) as f64).sqrt() as f32
    }

    #[test]
    fn fdn_decay_matches_rt60_and_is_stereo() {
        let fs = 48_000.0f32;
        let mut fdn = Fdn8::new(fs, 1.2, 40.0, 18_000.0, 0.0);
        let n = (fs * 2.5) as usize;
        let mut l = vec![0.0f32; n];
        let mut r = vec![0.0f32; n];
        for i in 0..n {
            let x = if i == 0 { 1.0 } else { 0.0 };
            let (a, b) = fdn.process_stereo(x, x);
            l[i] = a;
            r[i] = b;
        }
        assert!(rms(&l) > 1e-4);
        // Compare early (0.2..0.4 s) and late (1.2..1.4 s) energy: expected ~60 dB decay for RT60=1.2 s.
        let seg = |a: &[f32], start: f32, end: f32| -> f32 {
            let i0 = (start * fs) as usize;
            let i1 = (end * fs) as usize;
            rms(&a[i0..i1])
        };
        let early = seg(&l, 0.15, 0.35);
        let late = seg(&l, 1.15, 1.35);
        let decay_db = 20.0 * (late / early.max(1e-12)).log10();
        assert!(decay_db < -45.0 && decay_db > -85.0, "decay over 1s = {decay_db} dB (rt60 1.2)");
        // Stereo channels are different.
        let diff: f32 = l.iter().zip(r.iter()).map(|(a, b)| (a - b).abs()).sum();
        assert!(diff > 0.1, "stereo diff {diff}");
        fdn.reset();
        assert_eq!(fdn.process_stereo(0.0, 0.0), (0.0, 0.0));
    }

    #[test]
    fn fdn16_stable_at_extremes_and_with_modulation() {
        let fs = 48_000.0f32;
        let mut fdn = Fdn16::new(fs, 8.0, 90.0, 3000.0, 2.0);
        let mut peak = 0.0f32;
        for i in 0..48_000 {
            let x = if i < 100 { 1.0 } else { 0.0 };
            let (l, r) = fdn.process_stereo(x, x);
            assert!(l.is_finite() && r.is_finite());
            peak = peak.max(l.abs()).max(r.abs());
        }
        assert!(peak < 10.0, "fdn peak {peak}");
        fdn.set_rt60(0.05);
        fdn.set_size_ms(500.0);
        fdn.set_damping(20.0);
        fdn.set_modulation_ms(10.0);
        for i in 0..48_000 {
            let x = (TAU * 100.0 * i as f32 / fs).sin();
            let (l, r) = fdn.process_stereo(f32::NAN, x);
            assert!(l.is_finite() && r.is_finite());
        }
        fdn.set_size_ms(10.0);
        fdn.reset();
        let (l, r) = fdn.process_stereo(0.0, 0.0);
        assert!(l.abs() < 1e-6 && r.abs() < 1e-6);
        assert!(fdn.rt60() > 0.0);
        assert!(fdn.max_size_ms() >= 60.0);
    }

    #[test]
    fn plate_room_spring_impulse_responses_are_finite_and_decay() {
        let fs = 48_000.0f32;
        let mut plate = Plate::new(fs);
        plate.set(1.5, 9000.0, 5.0, 36.0);
        let mut pl = vec![0.0f32; 48_000];
        let mut pr = vec![0.0f32; 48_000];
        for i in 0..48_000 {
            let x = if i == 0 { 1.0 } else { 0.0 };
            let (l, r) = plate.process_stereo(x, x);
            assert!(l.is_finite() && r.is_finite());
            pl[i] = l;
            pr[i] = r;
        }
        let early = rms(&pl[1000..3000]);
        let late = rms(&pl[40_000..46_000]);
        assert!(early > 1e-4, "plate early {early}");
        assert!(late < early * 0.7, "plate should decay: {early} -> {late}");
        assert!(pl.iter().zip(pr.iter()).map(|(a, b)| (a - b).abs()).sum::<f32>() > 0.01);
        plate.reset();
        assert_eq!(plate.process_stereo(0.0, 0.0), (0.0, 0.0));

        let mut room = Room::new(fs);
        room.set(0.5, 20.0, 7000.0, 0.7);
        room.set_predelay_ms(4.0);
        let mut rl = vec![0.0f32; 24_000];
        for i in 0..24_000 {
            let x = if i == 0 { 1.0 } else { 0.0 };
            let (l, _r) = room.process_stereo(x, x);
            assert!(l.is_finite());
            rl[i] = l;
        }
        assert!(rms(&rl[100..2000]) > 1e-3);
        assert!(rms(&rl[20_000..23_000]) < rms(&rl[100..2000]));
        room.reset();
        assert_eq!(room.process_stereo(0.0, 0.0), (0.0, 0.0));

        let mut spring = Spring::new(fs);
        spring.set(0.9, 5000.0, 0.6);
        let mut sl = vec![0.0f32; 48_000];
        let mut sr = vec![0.0f32; 48_000];
        let mut peak = 0.0f32;
        for i in 0..48_000 {
            let x = if i == 0 { 1.0 } else { 0.0 };
            let (l, r) = spring.process_stereo(x, x);
            assert!(l.is_finite() && r.is_finite());
            peak = peak.max(l.abs()).max(r.abs());
            sl[i] = l;
            sr[i] = r;
        }
        assert!(peak < 2.0, "spring peak {peak}");
        assert!(rms(&sl[1000..5000]) > 1e-4);
        assert!(rms(&sl[40_000..48_000]) < rms(&sl[1000..5000]));
        assert!(sl.iter().zip(sr.iter()).map(|(a, b)| (a - b).abs()).sum::<f32>() > 0.001);
        spring.reset();
        assert_eq!(spring.process_stereo(0.0, 0.0), (0.0, 0.0));
        spring.set(f32::NAN, f32::NAN, f32::NAN);
        assert!(spring.process_stereo(1.0, 1.0).0.is_finite());
    }

    fn dominant_freq_by_crossings(buf: &[f32], fs: f32) -> f32 {
        let mid = buf.iter().take(20).sum::<f32>() / 20.0;
        let mut crossings = Vec::new();
        for i in 1..buf.len() {
            let a = buf[i - 1] - mid;
            let b = buf[i] - mid;
            if a <= 0.0 && b > 0.0 {
                let t = i as f32 - 1.0 + (-a) / (b - a);
                crossings.push(t);
            }
        }
        if crossings.len() < 3 {
            return 0.0;
        }
        let cycles = (crossings.len() - 1) as f32;
        let span = crossings[crossings.len() - 1] - crossings[0];
        cycles * fs / span
    }

    #[test]
    fn pitch_shifter_shifts_octave_up_and_down() {
        let fs = 48_000.0f32;
        let freq = 440.0f32;
        for (ratio, expected) in [(2.0f32, 880.0f32), (0.5, 220.0), (1.5, 660.0)] {
            let mut ps = PitchShifter::new(fs);
            ps.set_ratio(ratio);
            ps.set_window_ms(40.0);
            let mut buf = Vec::new();
            let n = 48_000;
            for i in 0..n {
                let x = (TAU * freq * i as f32 / fs).sin();
                let y = ps.process(x);
                assert!(y.is_finite());
                if i > 12_000 {
                    buf.push(y);
                }
            }
            let f = dominant_freq_by_crossings(&buf, fs);
            assert!((f - expected).abs() / expected < 0.04, "ratio {ratio}: measured {f}, expected {expected}");
            ps.reset();
            assert_eq!(ps.process(0.0), 0.0);
        }
        let mut ps = PitchShifter::new(fs);
        ps.set_window_ms(1e6);
        ps.set_ratio(1e9);
        for _ in 0..1000 {
            assert!(ps.process(1.0).is_finite());
        }
        assert!(ps.latency_samples() > 0);
    }

    #[test]
    fn shimmer_is_bounded_and_resets() {
        let fs = 48_000.0f32;
        let mut shimmer = Shimmer::new(fs);
        shimmer.set(0.6, 12.0, 2.0, 7000.0, 45.0);
        let mut peak = 0.0f32;
        let mut energy = 0.0f64;
        for i in 0..96_000 {
            let x = if i < 4800 { (TAU * 220.0 * i as f32 / fs).sin() } else { 0.0 };
            let (l, r) = shimmer.process_stereo(x, x);
            assert!(l.is_finite() && r.is_finite());
            peak = peak.max(l.abs()).max(r.abs());
            if i > 48_000 {
                energy += (l as f64) * (l as f64);
            }
        }
        assert!(peak < 20.0, "shimmer peak {peak}");
        assert!(energy > 1e-4, "shimmer tail {energy}");
        shimmer.reset();
        let (l, r) = shimmer.process_stereo(0.0, 0.0);
        assert!(l.abs() < 1e-5 && r.abs() < 1e-5);
        shimmer.set(f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN);
        assert!(shimmer.process_stereo(1.0, 1.0).0.is_finite());
    }

    #[test]
    fn mod_delay_struct_compiles_and_is_finite() {
        // `ModDelay` API is kept for workers that want a single raw modulated tap.
        let mut md = ModDelay::new(48_000.0, 40.0);
        let y = md.process(0.5, 1.0, 10.0, 2.0, 0.0, 0.0);
        assert!(y.is_finite());
        md.reset();
        let _ = flush(1.0);
    }
}
