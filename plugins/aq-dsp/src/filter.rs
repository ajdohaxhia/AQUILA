// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Filters: TPT/ZDF state-variable filter, bilinear (TPT-derived) biquads, one-pole LP/HP,
//! four-pole ladder, tilt EQ, three-band tone stack and 1/3-octave graphic EQ bands.
//!
//! # Trapezoidal SVF
//!
//! The state-variable filter uses trapezoidal integration of the continuous prototype
//! (Andrew Simper, Cytomic, "Linear Trapezoidal Integrated State Variable Filter", 2011):
//!
//! ```text
//! g  = tan(pi * fc / fs)          k = 1 / Q
//! a1 = 1 / (1 + g (g + k))        a2 = g * a1        a3 = g * a2
//! v3 = x - ic2eq
//! v1 = a1 ic1eq + a2 v3
//! v2 = ic2eq + a2 ic1eq + a3 v3
//! ic1eq = 2 v1 - ic1eq            ic2eq = 2 v2 - ic2eq
//! low = v2   band = v1   high = x - k v1 - v2
//! notch = high + low   peak = high - low   allpass = x - 2 k v1
//! bell  = x + (A - 1) k band       A = 10^(gain_db / 20)
//! ```
//!
//! `band` has a resonant gain of `Q` at the cutoff. `bell` is a true unity-gain peaking EQ
//! (0 dB at DC and Nyquist, `gain_db` at the corner, bandwidth set by Q). The state is held
//! in `f64` and the coefficients stay bounded for a cutoff anywhere in `[0.5 Hz, 0.49 fs]`
//! and Q in `[0.025, 1000]`, so per-sample cutoff/Q modulation stays stable.
//!
//! # Biquads
//!
//! [`TptBiquad`] uses the bilinear transform with frequency pre-warping (Robert Bristow-Johnson's
//! cookbook formulas) and a transposed direct-form-II state update with `f64` state. Use it for
//! shelves, peaking bands, notches and other fixed EQ shapes; use [`Svf`] when parameters are
//! modulated at audio rate.

use std::f64::consts::PI;

use crate::math::{clamp, clamp_cutoff, clamp_q, db_to_lin, flush_f64, sanitize, Complex};

/// Frequency-response selector for [`SvfParams::response`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SvfOutput {
    Low,
    Band,
    High,
    Notch,
    Peak,
    AllPass,
}

/// Precomputed trapezoidal SVF coefficients. Cheap to construct, `Copy`, safe to store.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SvfParams {
    /// `tan(pi fc / fs)`.
    pub g: f64,
    /// `1 / Q`.
    pub k: f64,
    a1: f64,
    a2: f64,
    a3: f64,
}

impl SvfParams {
    /// Build stable coefficients for a cutoff and Q. Non-finite values are replaced safely.
    pub fn new(sample_rate: f32, cutoff_hz: f32, q: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate as f64 } else { 48_000.0 };
        let fc = clamp_cutoff(cutoff_hz, fs as f32) as f64;
        let q = clamp_q(q) as f64;
        let g = (PI * fc / fs).tan();
        let k = 1.0 / q;
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        Self { g, k, a1, a2, a3 }
    }

    /// Analytic frequency response at `freq_hz` (0..Nyquist), evaluated from the same
    /// bilinear-transformed transfer function the difference equations implement.
    pub fn response(&self, sample_rate: f32, freq_hz: f32, output: SvfOutput) -> Complex {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate as f64 } else { 48_000.0 };
        let f = if freq_hz.is_finite() { (freq_hz.abs() as f64).clamp(0.0, 0.5 * fs) } else { 0.0 };
        let w = 2.0 * PI * f / fs;
        let z1 = Complex::new(w.cos(), -w.sin());
        let z2 = z1.mul(z1);
        let (g, k) = (self.g, self.k);
        let a0 = 1.0 + g * g + g * k;
        let a1 = 2.0 * (g * g - 1.0);
        let a2 = 1.0 + g * g - g * k;
        let den = Complex::new(a0, 0.0).add(z1.scale(a1)).add(z2.scale(a2));
        let num = match output {
            SvfOutput::Low => z2.scale(g * g).add(z1.scale(2.0 * g * g)).add(Complex::new(g * g, 0.0)),
            SvfOutput::Band => Complex::new(g, 0.0).sub(z2.scale(g)),
            SvfOutput::High => z2.sub(z1.scale(2.0)).add(Complex::new(1.0, 0.0)),
            SvfOutput::Notch => {
                z2.scale(1.0 + g * g).add(z1.scale(2.0 * (g * g - 1.0))).add(Complex::new(1.0 + g * g, 0.0))
            }
            SvfOutput::Peak => {
                z2.scale(1.0 - g * g).add(z1.scale(-2.0 * (1.0 + g * g))).add(Complex::new(1.0 - g * g, 0.0))
            }
            SvfOutput::AllPass => z2
                .scale(1.0 + g * g + g * k)
                .add(z1.scale(2.0 * (g * g - 1.0)))
                .add(Complex::new(1.0 + g * g - g * k, 0.0)),
        };
        num.div(den)
    }

    /// Analytic response of the peaking-EQ (`bell`) output for `gain_db`.
    pub fn bell_response(&self, sample_rate: f32, freq_hz: f32, gain_db: f32) -> Complex {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate as f64 } else { 48_000.0 };
        let f = if freq_hz.is_finite() { (freq_hz.abs() as f64).clamp(0.0, 0.5 * fs) } else { 0.0 };
        let w = 2.0 * PI * f / fs;
        let z1 = Complex::new(w.cos(), -w.sin());
        let z2 = z1.mul(z1);
        let (g, k) = (self.g, self.k);
        let a = db_to_lin_f64_local(clamp(gain_db, -120.0, 120.0));
        let a0 = 1.0 + g * g + a * g * k;
        let a1 = 2.0 * (g * g - 1.0);
        let a2 = 1.0 + g * g - a * g * k;
        let num = Complex::new(a0, 0.0).add(z1.scale(a1)).add(z2.scale(a2));
        let d0 = 1.0 + g * g + g * k;
        let den = Complex::new(d0, 0.0).add(z1.scale(a1)).add(z2.scale(1.0 + g * g - g * k));
        num.div(den)
    }
}

fn db_to_lin_f64_local(db: f32) -> f64 {
    if !db.is_finite() { 0.0 } else { 10.0f64.powf(db as f64 / 20.0) }
}

/// All standard state-variable outputs for one input sample.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SvfOutputs {
    /// 12 dB/octave low-pass.
    pub low: f32,
    /// Band-pass, resonant gain = Q at the cutoff.
    pub band: f32,
    /// 12 dB/octave high-pass.
    pub high: f32,
    /// Band-reject (`high + low`).
    pub notch: f32,
    /// `high - low` (equal to `x - k band - 2 low`). For an EQ bell use [`Svf::bell`].
    pub peak: f32,
    /// Unity-gain all-pass.
    pub allpass: f32,
}

/// Zero-delay-feedback trapezoidal state-variable filter.
///
/// State is `f64`; the cutoff and Q can be changed on every sample. Implements only `f32` audio I/O.
#[derive(Clone, Copy, Debug, Default)]
pub struct Svf {
    ic1eq: f64,
    ic2eq: f64,
}

impl Svf {
    pub fn new() -> Self {
        Self::default()
    }

    /// Clear filter memory to silence.
    pub fn reset(&mut self) {
        self.ic1eq = 0.0;
        self.ic2eq = 0.0;
    }

    #[inline]
    fn tick(&mut self, x: f64, p: &SvfParams) -> SvfOutputs {
        let v3 = x - self.ic2eq;
        let v1 = p.a1 * self.ic1eq + p.a2 * v3;
        let v2 = self.ic2eq + p.a2 * self.ic1eq + p.a3 * v3;
        self.ic1eq = flush_f64(2.0 * v1 - self.ic1eq);
        self.ic2eq = flush_f64(2.0 * v2 - self.ic2eq);
        let low = v2;
        let band = v1;
        let high = x - p.k * v1 - v2;
        let notch = high + low;
        let peak = high - low;
        let allpass = x - 2.0 * p.k * v1;
        SvfOutputs {
            low: low as f32,
            band: band as f32,
            high: high as f32,
            notch: notch as f32,
            peak: peak as f32,
            allpass: allpass as f32,
        }
    }

    /// Process one sample with precomputed coefficients.
    #[inline]
    pub fn process_with(&mut self, x: f32, params: &SvfParams) -> SvfOutputs {
        self.tick(sanitize(x) as f64, params)
    }

    /// Process one sample, computing coefficients from `cutoff_hz` and `q`.
    #[inline]
    pub fn process(&mut self, x: f32, cutoff_hz: f32, q: f32, sample_rate: f32) -> SvfOutputs {
        let p = SvfParams::new(sample_rate, cutoff_hz, q);
        self.process_with(x, &p)
    }

    /// Process a peaking EQ band using precomputed SVF parameters and a gain in dB.
    ///
    /// Unity at DC and Nyquist, `gain_db` at the cutoff, bandwidth set by Q.
    #[inline]
    pub fn bell_with(&mut self, x: f32, params: &SvfParams, gain_db: f32) -> f32 {
        let x = sanitize(x) as f64;
        let o = self.tick(x, params);
        let a = db_to_lin_f64_local(clamp(gain_db, -120.0, 120.0));
        flush_f64(x + (a - 1.0) * params.k * o.band as f64) as f32
    }

    /// Convenience [`Svf::bell_with`] that builds the parameters from cutoff and Q.
    #[inline]
    pub fn bell(&mut self, x: f32, cutoff_hz: f32, q: f32, gain_db: f32, sample_rate: f32) -> f32 {
        let p = SvfParams::new(sample_rate, cutoff_hz, q);
        self.bell_with(x, &p, gain_db)
    }

    /// Low-pass only (still updates the full SVF state, so switching outputs is consistent).
    #[inline]
    pub fn low(&mut self, x: f32, cutoff_hz: f32, q: f32, sample_rate: f32) -> f32 {
        self.process(x, cutoff_hz, q, sample_rate).low
    }

    /// High-pass only.
    #[inline]
    pub fn high(&mut self, x: f32, cutoff_hz: f32, q: f32, sample_rate: f32) -> f32 {
        self.process(x, cutoff_hz, q, sample_rate).high
    }
}

/// Biquad response shapes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BiquadKind {
    LowShelf,
    HighShelf,
    #[default]
    Peak,
    LowPass,
    HighPass,
    BandPass,
    Notch,
    AllPass,
}

/// Normalized biquad coefficients (`a0 = 1`): `H(z) = (b0 + b1 z^-1 + b2 z^-2) / (1 + a1 z^-1 + a2 z^-2)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BiquadCoeffs {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

impl Default for BiquadCoeffs {
    fn default() -> Self {
        Self::identity()
    }
}

impl BiquadCoeffs {
    pub const fn identity() -> Self {
        Self { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 }
    }

    /// Design a biquad with the bilinear transform (frequency pre-warped); `q` is the Q for
    /// peak/pass/band/notch and the shelf slope for shelves; `gain_db` is ignored by pass/notch.
    pub fn design(kind: BiquadKind, sample_rate: f32, freq_hz: f32, q: f32, gain_db: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate as f64 } else { 48_000.0 };
        let fc = clamp_cutoff(freq_hz, fs as f32) as f64;
        // Pre-warped frequency, clamped below pi/2.
        let w0 = 2.0 * PI * fc / fs;
        let (sin_w, cos_w) = w0.sin_cos();
        let q = clamp_q(q) as f64;
        let alpha = sin_w / (2.0 * q);
        // RBJ convention: A = sqrt(linear gain) = 10^(gain_db / 40); sqrt(A) appears in the shelves.
        let gain = if gain_db.is_finite() { clamp(gain_db, -60.0, 60.0) } else { 0.0 };
        let a_lin = 10.0f64.powf(gain as f64 / 40.0);
        let sqrt_a = a_lin.sqrt();

        let (b0, b1, b2, a0, a1, a2) = match kind {
            BiquadKind::LowPass => {
                let b0 = (1.0 - cos_w) * 0.5;
                let b1 = 1.0 - cos_w;
                let b2 = b0;
                let a0 = 1.0 + alpha;
                let a1 = -2.0 * cos_w;
                let a2 = 1.0 - alpha;
                (b0, b1, b2, a0, a1, a2)
            }
            BiquadKind::HighPass => {
                let b0 = (1.0 + cos_w) * 0.5;
                let b1 = -(1.0 + cos_w);
                let b2 = b0;
                let a0 = 1.0 + alpha;
                let a1 = -2.0 * cos_w;
                let a2 = 1.0 - alpha;
                (b0, b1, b2, a0, a1, a2)
            }
            BiquadKind::BandPass => {
                let b0 = alpha;
                let b1 = 0.0;
                let b2 = -alpha;
                let a0 = 1.0 + alpha;
                let a1 = -2.0 * cos_w;
                let a2 = 1.0 - alpha;
                (b0, b1, b2, a0, a1, a2)
            }
            BiquadKind::Notch => {
                let b0 = 1.0;
                let b1 = -2.0 * cos_w;
                let b2 = 1.0;
                let a0 = 1.0 + alpha;
                let a1 = -2.0 * cos_w;
                let a2 = 1.0 - alpha;
                (b0, b1, b2, a0, a1, a2)
            }
            BiquadKind::AllPass => {
                let b0 = 1.0 - alpha;
                let b1 = -2.0 * cos_w;
                let b2 = 1.0 + alpha;
                let a0 = 1.0 + alpha;
                let a1 = -2.0 * cos_w;
                let a2 = 1.0 - alpha;
                (b0, b1, b2, a0, a1, a2)
            }
            BiquadKind::Peak => {
                let b0 = 1.0 + alpha * a_lin;
                let b1 = -2.0 * cos_w;
                let b2 = 1.0 - alpha * a_lin;
                let a0 = 1.0 + alpha / a_lin;
                let a1 = -2.0 * cos_w;
                let a2 = 1.0 - alpha / a_lin;
                (b0, b1, b2, a0, a1, a2)
            }
            BiquadKind::LowShelf => {
                let b0 = a_lin * ((a_lin + 1.0) - (a_lin - 1.0) * cos_w + 2.0 * sqrt_a * alpha);
                let b1 = 2.0 * a_lin * ((a_lin - 1.0) - (a_lin + 1.0) * cos_w);
                let b2 = a_lin * ((a_lin + 1.0) - (a_lin - 1.0) * cos_w - 2.0 * sqrt_a * alpha);
                let a0 = (a_lin + 1.0) + (a_lin - 1.0) * cos_w + 2.0 * sqrt_a * alpha;
                let a1 = -2.0 * ((a_lin - 1.0) + (a_lin + 1.0) * cos_w);
                let a2 = (a_lin + 1.0) + (a_lin - 1.0) * cos_w - 2.0 * sqrt_a * alpha;
                (b0, b1, b2, a0, a1, a2)
            }
            BiquadKind::HighShelf => {
                let b0 = a_lin * ((a_lin + 1.0) + (a_lin - 1.0) * cos_w + 2.0 * sqrt_a * alpha);
                let b1 = -2.0 * a_lin * ((a_lin - 1.0) + (a_lin + 1.0) * cos_w);
                let b2 = a_lin * ((a_lin + 1.0) + (a_lin - 1.0) * cos_w - 2.0 * sqrt_a * alpha);
                let a0 = (a_lin + 1.0) - (a_lin - 1.0) * cos_w + 2.0 * sqrt_a * alpha;
                let a1 = 2.0 * ((a_lin - 1.0) - (a_lin + 1.0) * cos_w);
                let a2 = (a_lin + 1.0) - (a_lin - 1.0) * cos_w - 2.0 * sqrt_a * alpha;
                (b0, b1, b2, a0, a1, a2)
            }
        };
        if !a0.is_finite() || a0.abs() < 1e-30 {
            return Self::identity();
        }
        let inv = 1.0 / a0;
        let c = Self { b0: b0 * inv, b1: b1 * inv, b2: b2 * inv, a1: a1 * inv, a2: a2 * inv };
        if [c.b0, c.b1, c.b2, c.a1, c.a2].iter().all(|v| v.is_finite()) { c } else { Self::identity() }
    }

    /// Analytic frequency response at `freq_hz` for the sample rate the coefficients were designed for.
    pub fn response(&self, freq_hz: f32, sample_rate: f32) -> Complex {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate as f64 } else { 48_000.0 };
        let f = if freq_hz.is_finite() { (freq_hz.abs() as f64).clamp(0.0, 0.5 * fs) } else { 0.0 };
        let w = 2.0 * PI * f / fs;
        let z1 = Complex::new(w.cos(), -w.sin());
        let z2 = z1.mul(z1);
        let num = Complex::new(self.b0, 0.0).add(z1.scale(self.b1)).add(z2.scale(self.b2));
        let den = Complex::new(1.0, 0.0).add(z1.scale(self.a1)).add(z2.scale(self.a2));
        num.div(den)
    }

    /// True when all coefficients are finite and the poles are inside the unit circle.
    pub fn is_stable(&self) -> bool {
        let ok = [self.b0, self.b1, self.b2, self.a1, self.a2].iter().all(|v| v.is_finite());
        // Jury criterion for a quadratic with a0 = 1.
        ok && self.a2.abs() < 1.0 && (self.a1.abs() < 1.0 + self.a2)
    }
}

/// Bilinear-designed biquad with transposed direct-form-II state in `f64`.
///
/// Fixed-coefficient EQ block. For audio-rate modulation use [`Svf`] (the SVF stays stable
/// while its coefficients change every sample). `TptBiquad` has zero latency.
#[derive(Clone, Copy, Debug)]
pub struct TptBiquad {
    coeffs: BiquadCoeffs,
    s1: f64,
    s2: f64,
    sample_rate: f32,
    kind: BiquadKind,
}

impl Default for TptBiquad {
    fn default() -> Self {
        Self::new(BiquadKind::Peak, 48_000.0, 1000.0, 0.7071, 0.0)
    }
}

impl TptBiquad {
    pub fn new(kind: BiquadKind, sample_rate: f32, freq_hz: f32, q: f32, gain_db: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 0.0 { sample_rate } else { 48_000.0 };
        let c = BiquadCoeffs::design(kind, fs, freq_hz, q, gain_db);
        Self { coeffs: c, s1: 0.0, s2: 0.0, sample_rate: fs, kind }
    }

    pub fn low_shelf(sample_rate: f32, freq_hz: f32, gain_db: f32) -> Self {
        Self::new(BiquadKind::LowShelf, sample_rate, freq_hz, std::f32::consts::FRAC_1_SQRT_2, gain_db)
    }

    pub fn high_shelf(sample_rate: f32, freq_hz: f32, gain_db: f32) -> Self {
        Self::new(BiquadKind::HighShelf, sample_rate, freq_hz, std::f32::consts::FRAC_1_SQRT_2, gain_db)
    }

    pub fn peak(sample_rate: f32, freq_hz: f32, q: f32, gain_db: f32) -> Self {
        Self::new(BiquadKind::Peak, sample_rate, freq_hz, q, gain_db)
    }

    pub fn low_pass(sample_rate: f32, freq_hz: f32, q: f32) -> Self {
        Self::new(BiquadKind::LowPass, sample_rate, freq_hz, q, 0.0)
    }

    pub fn high_pass(sample_rate: f32, freq_hz: f32, q: f32) -> Self {
        Self::new(BiquadKind::HighPass, sample_rate, freq_hz, q, 0.0)
    }

    pub fn band_pass(sample_rate: f32, freq_hz: f32, q: f32) -> Self {
        Self::new(BiquadKind::BandPass, sample_rate, freq_hz, q, 0.0)
    }

    pub fn notch(sample_rate: f32, freq_hz: f32, q: f32) -> Self {
        Self::new(BiquadKind::Notch, sample_rate, freq_hz, q, 0.0)
    }

    pub fn all_pass(sample_rate: f32, freq_hz: f32, q: f32) -> Self {
        Self::new(BiquadKind::AllPass, sample_rate, freq_hz, q, 0.0)
    }

    /// Redesign the filter in place; filter memory is preserved (coefficients change smoothly
    /// only if the caller ramps them; otherwise reset when changing shape drastically).
    pub fn set(&mut self, kind: BiquadKind, sample_rate: f32, freq_hz: f32, q: f32, gain_db: f32) {
        let fs = if sample_rate.is_finite() && sample_rate > 0.0 { sample_rate } else { self.sample_rate };
        self.kind = kind;
        self.sample_rate = fs;
        self.coeffs = BiquadCoeffs::design(kind, fs, freq_hz, q, gain_db);
    }

    pub fn set_freq_gain(&mut self, freq_hz: f32, q: f32, gain_db: f32) {
        self.coeffs = BiquadCoeffs::design(self.kind, self.sample_rate, freq_hz, q, gain_db);
    }

    pub fn coeffs(&self) -> BiquadCoeffs {
        self.coeffs
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn reset(&mut self) {
        self.s1 = 0.0;
        self.s2 = 0.0;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let x = sanitize(x) as f64;
        let c = &self.coeffs;
        let y = c.b0 * x + self.s1;
        self.s1 = flush_f64(c.b1 * x - c.a1 * y + self.s2);
        self.s2 = flush_f64(c.b2 * x - c.a2 * y);
        flush_f64(y) as f32
    }

    pub fn response(&self, freq_hz: f32) -> Complex {
        self.coeffs.response(freq_hz, self.sample_rate)
    }
}

/// One-pole trapezoidal low-pass / high-pass (6 dB/octave).
#[derive(Clone, Copy, Debug, Default)]
pub struct OnePole {
    s: f64,
}

/// Both outputs of a [`OnePole`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OnePoleOutputs {
    pub low: f32,
    pub high: f32,
}

impl OnePole {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.s = 0.0;
    }

    /// Both outputs from one update, with a modulatable cutoff in Hz.
    #[inline]
    pub fn process(&mut self, x: f32, cutoff_hz: f32, sample_rate: f32) -> OnePoleOutputs {
        self.process_with(x, Self::turn(cutoff_hz, sample_rate))
    }

    /// What [`process_with`](Self::process_with) needs of a cutoff: worth keeping, for it costs more than all the rest.
    #[inline]
    pub fn turn(cutoff_hz: f32, sample_rate: f32) -> f64 {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate as f64 } else { 48_000.0 };
        let fc = clamp_cutoff(cutoff_hz, fs as f32) as f64;
        let g = (PI * fc / fs).tan();
        g / (1.0 + g)
    }

    /// Both outputs from one update, at a cutoff that was worked out before.
    #[inline]
    pub fn process_with(&mut self, x: f32, turn: f64) -> OnePoleOutputs {
        let x = sanitize(x) as f64;
        let v = (x - self.s) * turn;
        let low = v + self.s;
        self.s = flush_f64(self.s + 2.0 * v);
        OnePoleOutputs { low: low as f32, high: (x - low) as f32 }
    }

    /// Low-pass only.
    #[inline]
    pub fn low(&mut self, x: f32, cutoff_hz: f32, sample_rate: f32) -> f32 {
        self.process(x, cutoff_hz, sample_rate).low
    }

    /// High-pass only.
    #[inline]
    pub fn high(&mut self, x: f32, cutoff_hz: f32, sample_rate: f32) -> f32 {
        self.process(x, cutoff_hz, sample_rate).high
    }

    /// Analytic 6 dB/oct low-pass response.
    pub fn low_response(cutoff_hz: f32, sample_rate: f32, freq_hz: f32) -> Complex {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate as f64 } else { 48_000.0 };
        let fc = clamp_cutoff(cutoff_hz, fs as f32) as f64;
        let f = if freq_hz.is_finite() { (freq_hz.abs() as f64).clamp(0.0, 0.5 * fs) } else { 0.0 };
        let g = (PI * fc / fs).tan();
        let big_g = g / (1.0 + g);
        let w = 2.0 * PI * f / fs;
        let z1 = Complex::new(w.cos(), -w.sin());
        // TPT one-pole: H(z) = G (1 + z^-1) / (1 - (1 - 2G) z^-1).
        let num = z1.add(Complex::new(1.0, 0.0)).scale(big_g);
        let den = Complex::new(1.0, 0.0).sub(z1.scale(1.0 - 2.0 * big_g));
        num.div(den)
    }
}

/// Four-pole Moog-style ladder low-pass with resonance and drive.
///
/// The four one-pole TPT stages are solved as one zero-delay-feedback loop; the input and
/// feedback saturate with `tanh`, and the nonlinear loop is solved with Newton iterations
/// (three iterations; the derivative is always `>= 1`, so it converges). Resonance is clamped
/// to `0..4.2`; at the top of the range the filter self-oscillates with bounded amplitude.
#[derive(Clone, Copy, Debug)]
pub struct Ladder {
    s: [f64; 4],
    last: f64,
    sample_rate: f32,
    cutoff_hz: f32,
    resonance: f32,
    drive_db: f32,
}

impl Ladder {
    pub fn new(sample_rate: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        Self { s: [0.0; 4], last: 0.0, sample_rate: fs, cutoff_hz: 1000.0, resonance: 0.0, drive_db: 0.0 }
    }

    pub fn set_cutoff(&mut self, hz: f32) {
        self.cutoff_hz = clamp_cutoff(hz, self.sample_rate);
    }

    pub fn set_resonance(&mut self, r: f32) {
        self.resonance = clamp(r, 0.0, 4.2);
    }

    pub fn set_drive(&mut self, drive_db: f32) {
        self.drive_db = clamp(drive_db, -24.0, 48.0);
    }

    pub fn set_params(&mut self, cutoff_hz: f32, resonance: f32, drive_db: f32) {
        self.set_cutoff(cutoff_hz);
        self.set_resonance(resonance);
        self.set_drive(drive_db);
    }

    pub fn reset(&mut self) {
        self.s = [0.0; 4];
        self.last = 0.0;
    }

    /// Process one sample with the stored cutoff/resonance/drive.
    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let (fc, res, drv) = (self.cutoff_hz, self.resonance, self.drive_db);
        self.process_with(x, fc, res, drv)
    }

    /// Process one sample with per-sample cutoff, resonance (`0..4.2`) and drive in dB.
    pub fn process_with(&mut self, x: f32, cutoff_hz: f32, resonance: f32, drive_db: f32) -> f32 {
        let x = sanitize(x) as f64;
        let fs = self.sample_rate as f64;
        let fc = clamp_cutoff(cutoff_hz, self.sample_rate) as f64;
        let g = (PI * fc / fs).tan();
        let big_g = g / (1.0 + g);
        let k = clamp(resonance, 0.0, 4.2) as f64;
        let drive = db_to_lin(clamp(drive_db, -24.0, 48.0)) as f64;
        // Unity small-signal input gain, saturating with increasing drive.
        let x_sat = if drive > 1e-6 && x.abs() > 1e-12 { (x * drive).tanh() / drive } else { x };
        let g4 = big_g * big_g * big_g * big_g;
        let one_minus_g = 1.0 - big_g;
        let state_sum = big_g * big_g * big_g * one_minus_g * self.s[0]
            + big_g * big_g * one_minus_g * self.s[1]
            + big_g * one_minus_g * self.s[2]
            + one_minus_g * self.s[3];
        // Solve y = g4 * (x_sat - k * tanh(y)) + state_sum with Newton iterations.
        let mut y = if self.last.is_finite() { clamp_f64_local(self.last, -8.0, 8.0) } else { 0.0 };
        for _ in 0..3 {
            let t = y.tanh();
            let f = y - g4 * (x_sat - k * t) - state_sum;
            let df = 1.0 + g4 * k * (1.0 - t * t);
            y -= f / df;
            if !y.is_finite() {
                y = 0.0;
                break;
            }
        }
        let u1 = x_sat - k * y.tanh();
        let mut u = u1;
        for i in 0..4 {
            let v = (u - self.s[i]) * big_g;
            let out = v + self.s[i];
            self.s[i] = flush_f64(self.s[i] + 2.0 * v);
            u = out;
        }
        let out = flush_f64(u);
        self.last = out;
        out as f32
    }

    /// Linear analytic response of the four-pole ladder (no saturation) at `freq_hz`.
    pub fn response(cutoff_hz: f32, resonance: f32, sample_rate: f32, freq_hz: f32) -> Complex {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate as f64 } else { 48_000.0 };
        let fc = clamp_cutoff(cutoff_hz, fs as f32) as f64;
        let g = (PI * fc / fs).tan();
        let big_g = g / (1.0 + g);
        let k = clamp(resonance, 0.0, 4.2) as f64;
        let f = if freq_hz.is_finite() { (freq_hz.abs() as f64).clamp(0.0, 0.5 * fs) } else { 0.0 };
        let w = 2.0 * PI * f / fs;
        let z1 = Complex::new(w.cos(), -w.sin());
        // One-pole TPT stage: H(z) = G (1 + z^-1) / (1 - (1 - 2G) z^-1).
        let h1 =
            z1.add(Complex::new(1.0, 0.0)).scale(big_g).div(Complex::new(1.0, 0.0).sub(z1.scale(1.0 - 2.0 * big_g)));
        let h = h1.mul(h1).mul(h1).mul(h1);
        let den = Complex::new(1.0, 0.0).add(h.scale(k));
        h.div(den)
    }
}

fn clamp_f64_local(x: f64, lo: f64, hi: f64) -> f64 {
    if !x.is_finite() {
        lo
    } else if x < lo {
        lo
    } else if x > hi {
        hi
    } else {
        x
    }
}

/// Tilt EQ: low shelf and high shelf at the same pivot, with opposite gains (`tilt_db / 2` each).
/// Gains in dB at DC and Nyquist are `+tilt_db/2` and `-tilt_db/2`; the pivot stays at 0 dB.
#[derive(Clone, Copy, Debug)]
pub struct TiltEq {
    low: TptBiquad,
    high: TptBiquad,
    sample_rate: f32,
    pivot_hz: f32,
    tilt_db: f32,
}

impl TiltEq {
    pub fn new(sample_rate: f32, pivot_hz: f32, tilt_db: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        let pivot = clamp(pivot_hz, 10.0, 0.45 * fs);
        let tilt = clamp(tilt_db, -24.0, 24.0);
        Self {
            low: TptBiquad::low_shelf(fs, pivot, tilt * 0.5),
            high: TptBiquad::high_shelf(fs, pivot, -tilt * 0.5),
            sample_rate: fs,
            pivot_hz: pivot,
            tilt_db: tilt,
        }
    }

    /// Set tilt in dB (positive = brighter) and pivot frequency.
    pub fn set(&mut self, pivot_hz: f32, tilt_db: f32) {
        let pivot = clamp(pivot_hz, 10.0, 0.45 * self.sample_rate);
        let tilt = clamp(tilt_db, -24.0, 24.0);
        self.pivot_hz = pivot;
        self.tilt_db = tilt;
        self.low = TptBiquad::low_shelf(self.sample_rate, pivot, tilt * 0.5);
        self.high = TptBiquad::high_shelf(self.sample_rate, pivot, -tilt * 0.5);
    }

    pub fn reset(&mut self) {
        self.low.reset();
        self.high.reset();
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let y = self.low.process(x);
        self.high.process(y)
    }

    pub fn response(&self, freq_hz: f32) -> Complex {
        self.low.response(freq_hz).mul(self.high.response(freq_hz))
    }
}

/// Three-band tone stack: low shelf, peaking mid, high shelf.
#[derive(Clone, Copy, Debug)]
pub struct ThreeBandEq {
    low: TptBiquad,
    mid: TptBiquad,
    high: TptBiquad,
    sample_rate: f32,
    low_hz: f32,
    mid_hz: f32,
    high_hz: f32,
}

impl ThreeBandEq {
    pub fn new(sample_rate: f32, low_hz: f32, mid_hz: f32, high_hz: f32, mid_q: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        let lo = clamp(low_hz, 20.0, 0.45 * fs);
        let mid = clamp(mid_hz, 30.0, 0.45 * fs);
        let hi = clamp(high_hz, 40.0, 0.45 * fs);
        Self {
            low: TptBiquad::low_shelf(fs, lo, 0.0),
            mid: TptBiquad::peak(fs, mid, clamp(mid_q, 0.1, 20.0), 0.0),
            high: TptBiquad::high_shelf(fs, hi, 0.0),
            sample_rate: fs,
            low_hz: lo,
            mid_hz: mid,
            high_hz: hi,
        }
    }

    /// Guitar-style default centers: 100 Hz, 750 Hz, 3 kHz.
    pub fn tone_stack(sample_rate: f32) -> Self {
        Self::new(sample_rate, 100.0, 750.0, 3000.0, 0.9)
    }

    pub fn set(&mut self, bass_db: f32, mid_db: f32, treble_db: f32) {
        self.low = TptBiquad::low_shelf(self.sample_rate, self.low_hz, clamp(bass_db, -24.0, 24.0));
        self.mid = TptBiquad::peak(self.sample_rate, self.mid_hz, 0.9, clamp(mid_db, -24.0, 24.0));
        self.high = TptBiquad::high_shelf(self.sample_rate, self.high_hz, clamp(treble_db, -24.0, 24.0));
    }

    pub fn reset(&mut self) {
        self.low.reset();
        self.mid.reset();
        self.high.reset();
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let y = self.low.process(x);
        let y = self.mid.process(y);
        self.high.process(y)
    }

    pub fn response(&self, freq_hz: f32) -> Complex {
        self.low.response(freq_hz).mul(self.mid.response(freq_hz)).mul(self.high.response(freq_hz))
    }

    pub fn centers(&self) -> (f32, f32, f32) {
        (self.low_hz, self.mid_hz, self.high_hz)
    }
}

/// Alias for the guitar-style three-band tone stack.
pub type ToneStack = ThreeBandEq;

/// Constant-Q (1/3 octave) peaking band for a graphic EQ.
/// Q = sqrt(2^(1/3)) / (2^(1/3) - 1) ≈ 4.3185, the usual constant-Q 1/3-octave value.
#[derive(Clone, Copy, Debug)]
pub struct GraphicEqBand {
    band: TptBiquad,
    center_hz: f32,
    gain_db: f32,
    sample_rate: f32,
    q: f32,
}

/// Constant-Q for 1/3-octave bands.
pub const CONSTANT_Q_THIRD_OCTAVE: f32 = 4.318_473_7;

/// ISO 1/3-octave centre frequencies from 20 Hz to 20 kHz (31 bands).
pub const ISO31_CENTERS: [f32; 31] = [
    20.0, 25.0, 31.5, 40.0, 50.0, 63.0, 80.0, 100.0, 125.0, 160.0, 200.0, 250.0, 315.0, 400.0, 500.0, 630.0, 800.0,
    1000.0, 1250.0, 1600.0, 2000.0, 2500.0, 3150.0, 4000.0, 5000.0, 6300.0, 8000.0, 10000.0, 12500.0, 16000.0, 20000.0,
];

impl GraphicEqBand {
    pub fn new(sample_rate: f32, center_hz: f32, gain_db: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        let center = clamp(center_hz, 10.0, 0.45 * fs);
        let gain = clamp(gain_db, -24.0, 24.0);
        Self {
            band: TptBiquad::peak(fs, center, CONSTANT_Q_THIRD_OCTAVE, gain),
            center_hz: center,
            gain_db: gain,
            sample_rate: fs,
            q: CONSTANT_Q_THIRD_OCTAVE,
        }
    }

    pub fn set_gain(&mut self, gain_db: f32) {
        self.gain_db = clamp(gain_db, -24.0, 24.0);
        self.band = TptBiquad::peak(self.sample_rate, self.center_hz, self.q, self.gain_db);
    }

    pub fn set_q(&mut self, q: f32) {
        self.q = clamp(q, 0.1, 30.0);
        self.band = TptBiquad::peak(self.sample_rate, self.center_hz, self.q, self.gain_db);
    }

    pub fn gain_db(&self) -> f32 {
        self.gain_db
    }

    pub fn center_hz(&self) -> f32 {
        self.center_hz
    }

    pub fn reset(&mut self) {
        self.band.reset();
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.band.process(x)
    }

    pub fn response(&self, freq_hz: f32) -> Complex {
        self.band.response(freq_hz)
    }
}

/// 31-band ISO graphic EQ built from constant-Q peaking bands.
#[derive(Clone, Debug)]
pub struct GraphicEq {
    bands: Vec<GraphicEqBand>,
    sample_rate: f32,
}

impl GraphicEq {
    /// Build with a custom list of centre frequencies (all gains initially 0 dB).
    pub fn new(sample_rate: f32, centers: &[f32]) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        Self { bands: centers.iter().map(|&c| GraphicEqBand::new(fs, c, 0.0)).collect(), sample_rate: fs }
    }

    /// 31 ISO 1/3-octave bands, 20 Hz..20 kHz.
    pub fn iso31(sample_rate: f32) -> Self {
        Self::new(sample_rate, &ISO31_CENTERS)
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn band_count(&self) -> usize {
        self.bands.len()
    }

    pub fn set_gain(&mut self, index: usize, gain_db: f32) {
        if let Some(b) = self.bands.get_mut(index) {
            b.set_gain(gain_db);
        }
    }

    pub fn set_gains(&mut self, gains_db: &[f32]) {
        for (i, g) in gains_db.iter().enumerate().take(self.bands.len()) {
            self.bands[i].set_gain(*g);
        }
    }

    pub fn gain(&self, index: usize) -> Option<f32> {
        self.bands.get(index).map(|b| b.gain_db())
    }

    pub fn reset(&mut self) {
        for b in &mut self.bands {
            b.reset();
        }
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let mut y = sanitize(x);
        for b in &mut self.bands {
            y = b.process(y);
        }
        y
    }

    pub fn response(&self, freq_hz: f32) -> Complex {
        let mut h = Complex::new(1.0, 0.0);
        for b in &self.bands {
            h = h.mul(b.response(freq_hz));
        }
        h
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{lin_to_db, note_to_hz};
    use std::f32::consts::TAU;

    #[test]
    fn svf_response_matches_simulation() {
        let fs = 48_000.0;
        let fc = 1000.0;
        for q in [0.5f32, 0.7071, 2.0, 8.0] {
            let p = SvfParams::new(fs, fc, q);
            for (freq, out) in [
                (100.0f32, SvfOutput::Low),
                (fc, SvfOutput::Low),
                (fc, SvfOutput::Band),
                (fc, SvfOutput::High),
                (fc, SvfOutput::Notch),
                (fc, SvfOutput::AllPass),
                (4000.0, SvfOutput::Low),
                (4000.0, SvfOutput::High),
            ] {
                let predicted = p.response(fs, freq, out).magnitude() as f32;
                let mut svf = Svf::new();
                let mut peak = 0.0f32;
                let n = 9600;
                for i in 0..n {
                    let x = (TAU * freq * i as f32 / fs).sin();
                    let o = svf.process_with(x, &p);
                    let y = match out {
                        SvfOutput::Low => o.low,
                        SvfOutput::Band => o.band,
                        SvfOutput::High => o.high,
                        SvfOutput::Notch => o.notch,
                        SvfOutput::Peak => o.peak,
                        SvfOutput::AllPass => o.allpass,
                    };
                    if i > n - 2400 {
                        peak = peak.max(y.abs());
                    }
                }
                assert!(
                    (peak - predicted).abs() < 0.02 + 0.02 * predicted,
                    "q={q} freq={freq} {out:?}: simulated {peak} vs response {predicted}"
                );
            }
        }
    }

    #[test]
    fn svf_cutoff_points() {
        let fs = 48_000.0;
        let p = SvfParams::new(fs, 1000.0, std::f32::consts::FRAC_1_SQRT_2);
        let lp = p.response(fs, 1000.0, SvfOutput::Low).magnitude_db();
        assert!((lp + 3.0103).abs() < 0.05, "LP at cutoff {lp}");
        let hp = p.response(fs, 1000.0, SvfOutput::High).magnitude_db();
        assert!((hp + 3.0103).abs() < 0.05, "HP at cutoff {hp}");
        let notch = p.response(fs, 1000.0, SvfOutput::Notch).magnitude_db();
        assert!(notch < -100.0);
        let ap = p.response(fs, 1000.0, SvfOutput::AllPass).magnitude();
        assert!((ap - 1.0).abs() < 1e-6);
        // 12 dB/octave slopes: one octave below cutoff for LP, above for HP.
        let l2 = p.response(fs, 500.0, SvfOutput::Low).magnitude_db();
        let h2 = p.response(fs, 2000.0, SvfOutput::High).magnitude_db();
        assert!(l2 > -1.0 && l2 < 0.0, "l2={l2}");
        assert!(h2 > -1.1 && h2 < 0.0, "h2={h2}");
        let l4 = p.response(fs, 4000.0, SvfOutput::Low).magnitude_db();
        assert!((l4 + 24.0).abs() < 1.5, "l4={l4}");
    }

    #[test]
    fn svf_bell_gain_exact_and_unity_far_away() {
        let fs = 44_100.0f32;
        let p = SvfParams::new(fs, 2000.0, 2.0);
        for gain in [-12.0f32, -6.0, -1.0, 1.0, 6.0, 12.0] {
            let h = p.bell_response(fs, 2000.0, gain).magnitude_db();
            assert!((h - gain as f64).abs() < 0.02, "gain {gain} -> {h}");
            let dc = p.bell_response(fs, 10.0, gain).magnitude_db();
            assert!(dc.abs() < 0.15, "dc {dc}");
            let nyq = p.bell_response(fs, 20_000.0, gain).magnitude_db();
            assert!(nyq.abs() < 0.6, "nyq {nyq}");
        }
        let mut svf = Svf::new();
        let mut peak = 0.0f32;
        for i in 0..44_100 {
            let x = (TAU * 2000.0 * i as f32 / fs).sin();
            let y = svf.bell(x, 2000.0, 2.0, 6.0, fs);
            if i > 30_000 {
                peak = peak.max(y.abs());
            }
        }
        assert!((lin_to_db(peak) - 6.0).abs() < 0.05, "peak gain {}", lin_to_db(peak));
    }

    #[test]
    fn svf_extreme_modulation_is_finite_and_stable() {
        let fs = 48_000.0;
        let mut svf = Svf::new();
        let mut max_out = 0.0f32;
        for i in 0..48_000 {
            let t = i as f32 / 48_000.0;
            // Audio-rate cutoff jumps and near-zero / near-Nyquist Q extremes.
            let fc = if i % 7 == 0 {
                20.0
            } else if i % 11 == 0 {
                23_000.0
            } else {
                1000.0 * (1.0 + 30.0 * (t * 40.0).sin())
            };
            let q = if i % 13 == 0 {
                0.03
            } else if i % 17 == 0 {
                900.0
            } else {
                4.0
            };
            let x = (TAU * 220.0 * t).sin() + 0.5 * (TAU * 3000.0 * t).sin();
            let o = svf.process(x, fc, q, fs);
            for v in [o.low, o.band, o.high, o.notch, o.peak, o.allpass] {
                assert!(v.is_finite(), "non-finite at {i}");
                max_out = max_out.max(v.abs());
            }
        }
        assert!(max_out < 2000.0, "runaway {max_out}");
        svf.reset();
        let z = svf.process(0.0, 1000.0, 0.7071, fs);
        assert_eq!(z, SvfOutputs::default());
        // NaN / inf inputs never poison the filter.
        let mut svf = Svf::new();
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let o = svf.process(bad, f32::NAN, f32::NAN, fs);
            assert!(o.low.is_finite() && o.high.is_finite() && o.band.is_finite());
        }
        let o = svf.process(1.0, 1000.0, 0.7071, fs);
        assert!(o.low.is_finite() && o.low.abs() < 10.0);
    }

    #[test]
    fn svf_allpass_magnitude_unity() {
        let fs = 96_000.0;
        let mut svf = Svf::new();
        for freq in [50.0f32, 440.0, 5000.0, 15_000.0] {
            let p = SvfParams::new(fs, 1000.0, 1.5);
            let mut peak = 0.0f32;
            for i in 0..48_000 {
                let x = (TAU * freq * i as f32 / fs).sin();
                let y = svf.process_with(x, &p).allpass;
                if i > 24_000 {
                    peak = peak.max(y.abs());
                }
            }
            assert!((peak - 1.0).abs() < 0.02, "allpass {freq}: {peak}");
        }
    }

    #[test]
    fn biquad_response_matches_shapes() {
        let fs = 48_000.0f32;
        // Peak: +6 dB at centre, 0 dB far away.
        let c = BiquadCoeffs::design(BiquadKind::Peak, fs, 1000.0, 2.0, 6.0);
        assert!(c.is_stable());
        assert!((c.response(1000.0, fs).magnitude_db() - 6.0).abs() < 0.02);
        assert!(c.response(20.0, fs).magnitude_db().abs() < 0.1);
        assert!(c.response(20_000.0, fs).magnitude_db().abs() < 0.5);
        // Low shelf: +6 dB at DC, 0 dB at Nyquist.
        let c = BiquadCoeffs::design(BiquadKind::LowShelf, fs, 200.0, 0.7071, 6.0);
        assert!(c.is_stable());
        assert!((c.response(20.0, fs).magnitude_db() - 6.0).abs() < 0.3);
        assert!(c.response(20_000.0, fs).magnitude_db().abs() < 0.4);
        // High shelf: +6 dB at high frequencies, 0 dB at DC.
        let c = BiquadCoeffs::design(BiquadKind::HighShelf, fs, 4000.0, 0.7071, 6.0);
        assert!(c.is_stable());
        assert!((c.response(18_000.0, fs).magnitude_db() - 6.0).abs() < 0.5);
        assert!(c.response(20.0, fs).magnitude_db().abs() < 0.3);
        // LP/HP/notch/bandpass.
        let lp = BiquadCoeffs::design(BiquadKind::LowPass, fs, 1000.0, 0.7071, 0.0);
        assert!((lp.response(1000.0, fs).magnitude_db() + 3.0103).abs() < 0.05);
        assert!(lp.response(10_000.0, fs).magnitude_db() < -35.0);
        let hp = BiquadCoeffs::design(BiquadKind::HighPass, fs, 1000.0, 0.7071, 0.0);
        assert!((hp.response(1000.0, fs).magnitude_db() + 3.0103).abs() < 0.05);
        assert!(hp.response(100.0, fs).magnitude_db() < -35.0);
        let notch = BiquadCoeffs::design(BiquadKind::Notch, fs, 1000.0, 4.0, 0.0);
        assert!(notch.response(1000.0, fs).magnitude_db() < -80.0);
        let bp = BiquadCoeffs::design(BiquadKind::BandPass, fs, 1000.0, 4.0, 0.0);
        assert!(bp.response(1000.0, fs).magnitude_db().abs() < 0.02);
        let ap = BiquadCoeffs::design(BiquadKind::AllPass, fs, 1000.0, 0.7071, 0.0);
        for f in [50.0f32, 500.0, 1000.0, 5000.0] {
            assert!((ap.response(f, fs).magnitude() - 1.0).abs() < 1e-6);
        }
    }

    #[test]
    fn biquad_time_domain_matches_response() {
        let fs = 48_000.0;
        for (kind, q, gain) in [
            (BiquadKind::LowPass, 0.7071, 0.0),
            (BiquadKind::HighPass, 1.2, 0.0),
            (BiquadKind::Peak, 2.0, -9.0),
            (BiquadKind::LowShelf, 0.7071, 9.0),
            (BiquadKind::HighShelf, 0.7071, -9.0),
            (BiquadKind::Notch, 3.0, 0.0),
            (BiquadKind::AllPass, 0.7071, 0.0),
            (BiquadKind::BandPass, 3.0, 0.0),
        ] {
            let mut bq = TptBiquad::new(kind, fs, 800.0, q, gain);
            let freq = 800.0f32;
            let expected = bq.response(freq).magnitude() as f32;
            let mut peak = 0.0f32;
            let n = 48_000;
            for i in 0..n {
                let x = (TAU * freq * i as f32 / fs).sin();
                let y = bq.process(x);
                if i > n - 9600 {
                    peak = peak.max(y.abs());
                }
            }
            assert!((peak - expected).abs() < 0.02 + 0.02 * expected, "{kind:?}: {peak} vs {expected}");
        }
    }

    #[test]
    fn biquad_extreme_and_reset() {
        let fs = 48_000.0f32;
        for kind in [
            BiquadKind::LowShelf,
            BiquadKind::HighShelf,
            BiquadKind::Peak,
            BiquadKind::LowPass,
            BiquadKind::HighPass,
            BiquadKind::BandPass,
            BiquadKind::Notch,
            BiquadKind::AllPass,
        ] {
            for (fc, q, g) in
                [(0.0, 0.0, 100.0), (1e9, 1e9, -100.0), (f32::NAN, f32::NAN, f32::NAN), (30_000.0, 1000.0, 48.0)]
            {
                let mut bq = TptBiquad::new(kind, fs, fc, q, g);
                assert!(bq.coeffs().is_stable(), "{kind:?} unstable at {fc}/{q}/{g}");
                for i in 0..1000 {
                    let x = if i == 0 { 1.0 } else { 0.0 };
                    let y = bq.process(x);
                    assert!(y.is_finite());
                    assert!(y.abs() < 1e4);
                }
                bq.process(f32::NAN);
                assert!(bq.process(0.0).is_finite());
            }
        }
        let mut bq = TptBiquad::peak(fs, 1000.0, 2.0, 6.0);
        bq.process(1.0);
        bq.reset();
        assert_eq!(bq.process(0.0), 0.0);
        assert_eq!(bq.process(0.0), 0.0);
    }

    #[test]
    fn one_pole_cutoff_and_slope() {
        let fs = 48_000.0f32;
        let h = OnePole::low_response(1000.0, fs, 1000.0).magnitude_db();
        assert!((h + 3.0103).abs() < 0.05, "one-pole at cutoff {h}");
        let h_low = OnePole::low_response(1000.0, fs, 100.0).magnitude_db();
        let h_hi = OnePole::low_response(1000.0, fs, 10_000.0).magnitude_db();
        assert!(h_low > -0.2 && h_hi < -18.0);
        // Simulated response matches analytic.
        for freq in [100.0f32, 1000.0, 8000.0] {
            let mut op = OnePole::new();
            let mut peak = 0.0f32;
            for i in 0..48_000 {
                let x = (TAU * freq * i as f32 / fs).sin();
                let o = op.process(x, 1000.0, fs);
                if i > 24_000 {
                    peak = peak.max(o.low.abs());
                }
            }
            let expected = OnePole::low_response(1000.0, fs, freq).magnitude() as f32;
            assert!((peak - expected).abs() < 0.02, "freq {freq}: {peak} vs {expected}");
        }
        // High-pass complement: low + high == input.
        let mut op = OnePole::new();
        let x = 0.37f32;
        let o = op.process(x, 500.0, fs);
        assert!((o.low + o.high - x).abs() < 1e-6);
        op.reset();
        assert_eq!(op.low(0.0, 500.0, fs), 0.0);
    }

    #[test]
    fn ladder_is_stable_at_every_resonance_and_drive() {
        let fs = 48_000.0f32;
        for fc in [80.0f32, 400.0, 2000.0, 12_000.0] {
            for res in [0.0f32, 1.0, 2.5, 3.9, 4.2] {
                for drive in [0.0f32, 12.0, 36.0, 48.0] {
                    let mut ladder = Ladder::new(fs);
                    let mut peak = 0.0f32;
                    for i in 0..24_000 {
                        let x = if i < 200 { (TAU * 200.0 * i as f32 / fs).sin() } else { 0.0 };
                        let y = ladder.process_with(x, fc, res, drive);
                        assert!(y.is_finite(), "ladder non-finite at {fc}/{res}/{drive}");
                        peak = peak.max(y.abs());
                    }
                    assert!(peak < 20.0, "ladder runaway {peak} at {fc}/{res}/{drive}");
                }
            }
        }
        let mut ladder = Ladder::new(fs);
        for bad in [f32::NAN, f32::INFINITY] {
            assert!(ladder.process_with(bad, 1000.0, 2.0, 6.0).is_finite());
        }
        ladder.reset();
        assert_eq!(ladder.process(0.0), 0.0);
    }

    #[test]
    fn ladder_lowpass_cutoff_and_slope() {
        let fs = 48_000.0f32;
        let mut ladder = Ladder::new(fs);
        // Measure gain at DC-ish (50 Hz), cutoff (1000 Hz), one octave up (2000 Hz), 2 kHz..8 kHz.
        let measure = |ladder: &mut Ladder, freq: f32| -> f32 {
            ladder.reset();
            let mut peak = 0.0f32;
            let n = 48_000;
            for i in 0..n {
                let x = 0.1 * (TAU * freq * i as f32 / fs).sin();
                let y = ladder.process_with(x, 1000.0, 0.0, 0.0);
                if i > n - 9600 {
                    peak = peak.max(y.abs());
                }
            }
            peak / 0.1
        };
        let a = measure(&mut ladder, 50.0);
        let b = measure(&mut ladder, 1000.0);
        let c = measure(&mut ladder, 4000.0);
        let d = measure(&mut ladder, 8000.0);
        assert!((a - 1.0).abs() < 0.05, "low gain {a}");
        assert!(b < 0.35 && b > 0.15, "cutoff gain {b}"); // ~ -12 dB at cutoff for 4 one-poles
        assert!(c < 0.03, "4 kHz gain {c}");
        assert!(d < c + 0.005, "8 kHz {d}");
        // Linear analytic response is consistent with the simulation.
        let analytic = Ladder::response(1000.0, 0.0, fs, 1000.0).magnitude() as f32;
        assert!((analytic - b).abs() < 0.03, "analytic {analytic} vs sim {b}");
    }

    #[test]
    fn ladder_resonance_boosts_cutoff() {
        let fs = 48_000.0f32;
        let measure = |res: f32| -> f32 {
            let mut ladder = Ladder::new(fs);
            let mut peak = 0.0f32;
            for i in 0..48_000 {
                let x = if i < 200 { (TAU * 1000.0 * i as f32 / fs).sin() } else { 0.0 };
                let y = ladder.process_with(x, 1000.0, res, 0.0);
                if i > 2000 && i < 20_000 {
                    peak = peak.max(y.abs());
                }
            }
            peak
        };
        let flat = measure(0.0);
        let resonant = measure(3.5);
        assert!(resonant > flat * 2.0, "resonant {resonant} flat {flat}");
    }

    #[test]
    fn tilt_eq_pivots_at_zero() {
        let fs = 48_000.0f32;
        let tilt = TiltEq::new(fs, 1000.0, 6.0);
        let lo = tilt.response(30.0).magnitude_db();
        let hi = tilt.response(16_000.0).magnitude_db();
        assert!((lo - 3.0).abs() < 0.5, "lo {lo}");
        assert!((hi + 3.0).abs() < 0.5, "hi {hi}");
        let pivot = tilt.response(1000.0).magnitude_db();
        assert!(pivot.abs() < 0.2, "pivot {pivot}");
        let mut t2 = TiltEq::new(fs, 1000.0, -6.0);
        assert!(t2.process(0.5).is_finite());
        t2.set(2000.0, 4.0);
        assert!(t2.response(2000.0).magnitude_db().abs() < 0.3);
        t2.reset();
        assert_eq!(t2.process(0.0), 0.0);
    }

    #[test]
    fn three_band_eq_responds_independently() {
        let fs = 48_000.0f32;
        let mut eq = ToneStack::tone_stack(fs);
        eq.set(6.0, 0.0, 0.0);
        assert!(eq.response(40.0).magnitude_db() > 4.5);
        assert!(eq.response(5000.0).magnitude_db().abs() < 0.5);
        eq.set(0.0, 6.0, 0.0);
        assert!((eq.response(750.0).magnitude_db() - 6.0).abs() < 0.3);
        assert!(eq.response(40.0).magnitude_db().abs() < 0.5);
        eq.set(0.0, 0.0, 6.0);
        assert!(eq.response(12_000.0).magnitude_db() > 4.5);
        assert!(eq.response(750.0).magnitude_db().abs() < 0.5);
        let mut peak = 0.0f32;
        for i in 0..4800 {
            let x = (TAU * 100.0 * i as f32 / fs).sin();
            peak = peak.max(eq.process(x).abs());
        }
        assert!(peak.is_finite());
        eq.reset();
        assert_eq!(eq.process(0.0), 0.0);
    }

    #[test]
    fn graphic_eq_has_31_bands_and_boosts_selected_band() {
        let fs = 48_000.0f32;
        let mut eq = GraphicEq::iso31(fs);
        assert_eq!(eq.band_count(), 31);
        assert_eq!(ISO31_CENTERS[17], 1000.0);
        eq.set_gain(17, 6.0);
        let at = eq.response(1000.0).magnitude_db();
        assert!((at - 6.0).abs() < 0.1, "1 kHz {at}");
        let away = eq.response(100.0).magnitude_db();
        assert!(away.abs() < 0.6, "100 Hz {away}");
        let mut peak = 0.0f32;
        for i in 0..4800 {
            let x = (TAU * 1000.0 * i as f32 / fs).sin();
            let y = eq.process(x);
            if i > 2400 {
                peak = peak.max(y.abs());
            }
        }
        assert!((lin_to_db(peak) - 6.0).abs() < 0.3, "sim {}", lin_to_db(peak));
        eq.set_gains(&[0.0; 31]);
        eq.reset();
        assert_eq!(eq.process(0.0), 0.0);
        let band = GraphicEqBand::new(fs, note_to_hz(69.0), -6.0);
        assert!((band.response(440.0).magnitude_db() + 6.0).abs() < 0.1);
    }
}
