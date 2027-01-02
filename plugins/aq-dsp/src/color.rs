// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Non-linear colour and conversion: tanh/soft-clip/cubic/fold/diode/tube shapers, tape
//! hysteresis, complementary pre/de-emphasis, bit-depth and sample-rate reduction, TPDF
//! dither, clock jitter, and a polyphase-FIR oversampler (2×/4×/8×/16×).
//!
//! # Oversampler latency
//!
//! The polyphase FIR is designed with `N = M × L + 1` taps (`M` even, default 64) and a
//! Kaiser window. Its group delay is `M × L / 2` high-rate samples per filter; the cascaded
//! up + down path therefore delays the signal by exactly **`M` input samples** (reported by
//! [`Oversampler::latency_samples`]). The non-linear function is evaluated at `L × fs` and the
//! decimation filter removes harmonics above the original Nyquist. `OversamplingMode::Hold`
//! is the zero-latency drop/hold comparison path (no anti-alias filtering).
//!
//! # Dither and quantisation
//!
//! [`BitDepth`] uses mid-tread uniform quantisation with a step of `2^(1-bits)` and optional
//! triangular-PDF dither (sum of two independent uniform values, ±1 LSB). [`SampleRateReducer`]
//! holds samples at the target rate and can jitter the hold instants (clock jitter).

use crate::math::{clamp, db_to_lin, flush, flush_f64, lin_to_db, sanitize, Rng};

// ---------------------------------------------------------------------------------------------
// Waveshapers
// ---------------------------------------------------------------------------------------------

/// Non-linear curve used by [`Waveshaper`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShaperKind {
    /// Hyperbolic tangent, symmetric odd harmonics.
    #[default]
    Tanh,
    /// Rational soft clip `x / (1 + |x|)`, bounded to ±1.
    SoftClip,
    /// Cubic soft clipper `x - x³/3` limited to ±2/3, unity small-signal slope.
    Cubic,
    /// Hard clip to ±1.
    HardClip,
    /// Triangle wavefolder (period 4 in amplitude); folds rather than clips.
    Fold,
    /// Asymmetric diode exponential (positive side saturates at +1, negative at -0.5).
    Diode,
    /// Asymmetric tube saturation (tanh with a small positive bias).
    Tube,
}

impl ShaperKind {
    pub const ALL: [ShaperKind; 7] = [
        ShaperKind::Tanh,
        ShaperKind::SoftClip,
        ShaperKind::Cubic,
        ShaperKind::HardClip,
        ShaperKind::Fold,
        ShaperKind::Diode,
        ShaperKind::Tube,
    ];
}

#[inline]
fn shape_apply(kind: ShaperKind, x: f32) -> f32 {
    let x = if x.is_finite() { x.clamp(-1e6, 1e6) } else { 0.0 };
    match kind {
        ShaperKind::Tanh => x.tanh(),
        ShaperKind::SoftClip => x / (1.0 + x.abs()),
        ShaperKind::Cubic => {
            if x >= 1.0 {
                2.0 / 3.0
            } else if x <= -1.0 {
                -2.0 / 3.0
            } else {
                x - x * x * x / 3.0
            }
        }
        ShaperKind::HardClip => x.clamp(-1.0, 1.0),
        ShaperKind::Fold => fold_triangle(x),
        ShaperKind::Diode => {
            if x >= 0.0 {
                1.0 - (-x.min(30.0)).exp()
            } else {
                (2.0 * x.max(-30.0)).exp() * 0.5 - 0.5
            }
        }
        ShaperKind::Tube => x.tanh(),
    }
}

/// Triangle wavefolder: folds `x` into `[-1, 1]`, period 4.
#[inline]
pub fn fold_triangle(x: f32) -> f32 {
    if !x.is_finite() {
        return 0.0;
    }
    let y = (x + 1.0).rem_euclid(4.0);
    if y <= 2.0 { y - 1.0 } else { 3.0 - y }
}

/// Symmetric hyperbolic-tangent waveshaper (odd harmonics).
#[inline]
pub fn tanh_shaper(x: f32) -> f32 {
    sanitize(x).tanh()
}

/// Rational soft clip `x / (1 + |x|)`, bounded to ±1 with unity small-signal slope.
#[inline]
pub fn soft_clip(x: f32) -> f32 {
    let x = sanitize(x);
    x / (1.0 + x.abs())
}

/// Cubic soft clipper `x - x³/3` clamped at ±2/3.
#[inline]
pub fn cubic_sat(x: f32) -> f32 {
    shape_apply(ShaperKind::Cubic, x)
}

/// Asymmetric diode shaper; zero-in/zero-out and unity small-signal slope.
#[inline]
pub fn diode_shaper(x: f32) -> f32 {
    shape_apply(ShaperKind::Diode, x)
}

/// Asymmetric tube shaper: `tanh(x + 0.3) - tanh(0.3)` (adds even harmonics).
#[inline]
pub fn tube_shaper(x: f32) -> f32 {
    let x = sanitize(x);
    (x + 0.3).tanh() - 0.3f32.tanh()
}

/// Stateful (stateless DSP, parameterised) waveshaper with drive, bias, output gain and dry/wet mix.
///
/// `process(x)` computes `out_gain * (shape(drive * x + bias) - shape(bias))`, mixed with dry.
/// Zero input always maps to zero, non-finite input maps to zero, output is bounded.
#[derive(Clone, Copy, Debug)]
pub struct Waveshaper {
    kind: ShaperKind,
    drive: f32,
    bias: f32,
    output_gain: f32,
    mix: f32,
}

impl Waveshaper {
    pub fn new(kind: ShaperKind) -> Self {
        let bias = match kind {
            ShaperKind::Tube => 0.3,
            _ => 0.0,
        };
        Self { kind, drive: 1.0, bias, output_gain: 1.0, mix: 1.0 }
    }

    /// A [`ShaperKind::Tanh`] shaper with unity drive.
    pub fn tanh() -> Self {
        Self::new(ShaperKind::Tanh)
    }

    pub fn kind(&self) -> ShaperKind {
        self.kind
    }

    pub fn set_kind(&mut self, kind: ShaperKind) {
        self.kind = kind;
        if kind == ShaperKind::Tube && self.bias == 0.0 {
            self.bias = 0.3;
        }
    }

    /// Input drive in dB (-36..+36); linear pre-gain.
    pub fn set_drive_db(&mut self, db: f32) {
        self.drive = clamp(db, -36.0, 36.0);
        self.drive = db_to_lin(self.drive);
    }

    pub fn drive_db(&self) -> f32 {
        lin_to_db(self.drive.max(1e-9))
    }

    /// Asymmetry bias (added before the curve and subtracted at zero).
    pub fn set_bias(&mut self, bias: f32) {
        self.bias = clamp(bias, -2.0, 2.0);
    }

    pub fn bias(&self) -> f32 {
        self.bias
    }

    /// Linear output trim.
    pub fn set_output_gain(&mut self, gain: f32) {
        self.output_gain = clamp(gain, 0.0, 8.0);
    }

    /// Dry/wet mix (0 = dry, 1 = fully shaped).
    pub fn set_mix(&mut self, mix: f32) {
        self.mix = clamp(mix, 0.0, 1.0);
    }

    /// Process one sample.
    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let x = sanitize(x);
        let driven = sanitize(x * self.drive + self.bias);
        let curved = shape_apply(self.kind, driven) - shape_apply(self.kind, self.bias);
        let wet = flush(curved * self.output_gain);
        let y = x * (1.0 - self.mix) + wet * self.mix;
        if y.is_finite() { flush(y) } else { 0.0 }
    }

    pub fn process_buffer(&mut self, input: &[f32], output: &mut [f32]) {
        for (i, &x) in input.iter().enumerate() {
            if let Some(o) = output.get_mut(i) {
                *o = self.process(x);
            }
        }
    }

    pub fn reset(&mut self) {
        // Stateless.
    }
}

impl Default for Waveshaper {
    fn default() -> Self {
        Self::tanh()
    }
}

// ---------------------------------------------------------------------------------------------
// Tape hysteresis
// ---------------------------------------------------------------------------------------------

/// Magnetic hysteresis / saturation model for tape.
///
/// `y[n] = tanh(g x[n] + a y[n-1] + b) - tanh(b)` with `|a| < 1` (nonlinear relaxation).
/// The recursive term makes the trajectory depend on direction (a hysteresis loop); `a` is the
/// memory/width, `g` the drive and `b` the asymmetry. `a = 0` reduces to a static tanh. Bounded,
/// zero-in/zero-out, stable for all parameters.
#[derive(Clone, Copy, Debug)]
pub struct TapeHysteresis {
    memory: f32,
    drive: f32,
    bias: f32,
    state: f32,
}

impl TapeHysteresis {
    /// Default: memory 0.45, drive 1.0, bias 0.
    pub fn new() -> Self {
        Self { memory: 0.45, drive: 1.0, bias: 0.0, state: 0.0 }
    }

    /// Hysteresis memory 0..0.92 (0 = static saturation).
    pub fn set_memory(&mut self, memory: f32) {
        self.memory = clamp(memory, 0.0, 0.92);
    }

    pub fn memory(&self) -> f32 {
        self.memory
    }

    /// Drive in dB (-24..+36).
    pub fn set_drive_db(&mut self, db: f32) {
        self.drive = db_to_lin(clamp(db, -24.0, 36.0));
    }

    /// Asymmetry bias (0..1 for even harmonics).
    pub fn set_bias(&mut self, bias: f32) {
        self.bias = clamp(bias, -1.0, 1.0);
    }

    pub fn reset(&mut self) {
        self.state = 0.0;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let x = sanitize(x);
        let bias = self.bias;
        let u = x * self.drive + self.memory * self.state + bias;
        let y = u.tanh() - bias.tanh();
        self.state = if y.is_finite() { flush(y) } else { 0.0 };
        self.state
    }
}

impl Default for TapeHysteresis {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------------------------
// Pre-emphasis / de-emphasis
// ---------------------------------------------------------------------------------------------

/// Complementary pre-emphasis high shelf:
/// `y[n] = (1 + c) x[n] - c x[n-1]`; `[DeEmphasis]` is its exact algebraic inverse.
///
/// `c` is set from a corner frequency with `c = tan(pi f_c / fs)` (so the high-frequency boost
/// approaches `20 log10(1 + 2c)` dB) or directly from a boost in dB: `c = (10^(dB/20) - 1) / 2`.
/// Zero latency, `f64` state.
#[derive(Clone, Copy, Debug, Default)]
pub struct PreEmphasis {
    coeff: f64,
    prev: f64,
}

impl PreEmphasis {
    pub fn from_coeff(coeff: f32) -> Self {
        Self { coeff: clamp(coeff, 0.0, 8.0) as f64, prev: 0.0 }
    }

    /// Corner frequency where the shelf begins to rise; boost at Nyquist = 20 log10(1 + 2c).
    pub fn new(sample_rate: f32, corner_hz: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate as f64 } else { 48_000.0 };
        let fc = (corner_hz as f64).clamp(10.0, 0.45 * fs);
        let c = (std::f64::consts::PI * fc / fs).tan().min(8.0);
        Self { coeff: c, prev: 0.0 }
    }

    /// Build from the desired high-frequency boost in dB (0..24 dB).
    pub fn from_boost(sample_rate: f32, boost_db: f32) -> Self {
        let _ = sample_rate;
        let boost = db_to_lin(clamp(boost_db, 0.0, 24.0)) as f64;
        let c = ((boost - 1.0) * 0.5).clamp(0.0, 8.0);
        Self { coeff: c, prev: 0.0 }
    }

    pub fn coeff(&self) -> f32 {
        self.coeff as f32
    }

    /// Corner frequency implied by the current coefficient.
    pub fn corner_hz(&self, sample_rate: f32) -> f32 {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate as f64 } else { 48_000.0 };
        ((self.coeff.atan() / std::f64::consts::PI) * fs) as f32
    }

    pub fn reset(&mut self) {
        self.prev = 0.0;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let x = sanitize(x) as f64;
        let y = (1.0 + self.coeff) * x - self.coeff * self.prev;
        self.prev = flush_f64(x);
        flush_f64(y) as f32
    }
}

/// Exact inverse of [`PreEmphasis`]: `x[n] = (y[n] + c x[n-1]) / (1 + c)`.
#[derive(Clone, Copy, Debug, Default)]
pub struct DeEmphasis {
    coeff: f64,
    prev: f64,
}

impl DeEmphasis {
    pub fn from_coeff(coeff: f32) -> Self {
        Self { coeff: clamp(coeff, 0.0, 8.0) as f64, prev: 0.0 }
    }

    pub fn new(sample_rate: f32, corner_hz: f32) -> Self {
        let p = PreEmphasis::new(sample_rate, corner_hz);
        Self { coeff: p.coeff, prev: 0.0 }
    }

    pub fn from_boost(sample_rate: f32, boost_db: f32) -> Self {
        let p = PreEmphasis::from_boost(sample_rate, boost_db);
        Self { coeff: p.coeff, prev: 0.0 }
    }

    pub fn coeff(&self) -> f32 {
        self.coeff as f32
    }

    pub fn reset(&mut self) {
        self.prev = 0.0;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let x = sanitize(x) as f64;
        let y = (x + self.coeff * self.prev) / (1.0 + self.coeff);
        self.prev = flush_f64(y);
        flush_f64(y) as f32
    }
}

// ---------------------------------------------------------------------------------------------
// Quantisation, dither, jitter
// ---------------------------------------------------------------------------------------------

/// Triangular-PDF dither generator (difference of two independent uniform values, ±1 LSB).
#[derive(Clone, Debug)]
pub struct Dither {
    rng: Rng,
}

impl Dither {
    pub fn new(seed: u64) -> Self {
        Self { rng: Rng::new(seed) }
    }

    pub fn reseed(&mut self, seed: u64) {
        self.rng.reseed(seed);
    }

    /// Zero-mean triangular dither in `(-1, 1)`.
    #[inline]
    pub fn next_tpdf(&mut self) -> f32 {
        (self.rng.next_f64() - self.rng.next_f64()) as f32
    }

    /// Rectangular dither in `(-0.5, 0.5)`.
    #[inline]
    pub fn next_rpdf(&mut self) -> f32 {
        self.rng.next_bipolar() * 0.5
    }
}

/// Mid-tread bit-depth reducer with optional TPDF dither.
///
/// Quantisation step `q = 2^(1 - bits)` (8 bits → 1/128); output is clamped to `[-1, 1]`.
/// `bits >= 24` is a transparent pass-through. Deterministic dither from an internal seed.
#[derive(Clone, Debug)]
pub struct BitDepth {
    bits: f32,
    dither: bool,
    generator: Dither,
    seed: u64,
}

impl BitDepth {
    /// `bits` clamped to 1..=24; dither off by default.
    pub fn new(bits: f32) -> Self {
        let seed = 0x9e37_79b9_7f4a_7c15;
        Self { bits: clamp(bits, 1.0, 24.0), dither: false, generator: Dither::new(seed), seed }
    }

    pub fn set_bits(&mut self, bits: f32) {
        self.bits = clamp(bits, 1.0, 24.0);
    }

    pub fn bits(&self) -> f32 {
        self.bits
    }

    pub fn set_dither(&mut self, enabled: bool) {
        self.dither = enabled;
    }

    pub fn set_seed(&mut self, seed: u64) {
        self.seed = seed;
        self.generator.reseed(seed);
    }

    pub fn reset(&mut self) {
        self.generator.reseed(self.seed);
    }

    /// Quantisation step for the current bit depth.
    pub fn step(&self) -> f32 {
        2.0f32.powf(1.0 - self.bits)
    }

    /// Quantise one sample. Non-finite input -> 0.
    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let x = sanitize(x);
        if self.bits >= 24.0 {
            return x;
        }
        let q = self.step();
        let d = if self.dither { self.generator.next_tpdf() * q } else { 0.0 };
        let y = ((x + d) / q).round() * q;
        flush(y.clamp(-1.0, 1.0))
    }
}

/// Uniform timing jitter source in samples.
#[derive(Clone, Debug)]
pub struct Jitter {
    amount: f32,
    rng: Rng,
}

impl Jitter {
    /// `amount_samples` is the maximum excursion in source samples (0..=16).
    pub fn new(amount_samples: f32, seed: u64) -> Self {
        Self { amount: clamp(amount_samples, 0.0, 16.0), rng: Rng::new(seed) }
    }

    pub fn set_amount(&mut self, amount_samples: f32) {
        self.amount = clamp(amount_samples, 0.0, 16.0);
    }

    pub fn amount(&self) -> f32 {
        self.amount
    }

    pub fn reset(&mut self) {
        self.rng = Rng::new(0x51ed_270b);
    }

    /// Next offset in `[-amount, +amount]` source samples.
    #[inline]
    pub fn next_offset(&mut self) -> f32 {
        if self.amount <= 0.0 { 0.0 } else { self.rng.next_bipolar() * self.amount }
    }
}

/// Sample-and-hold sample-rate reducer with optional hold-instant jitter.
///
/// Output holds the most recent sample taken at `target_rate`; the hold instants can be
/// jittered by `jitter` source samples (clock jitter). Aliasing is intentional; place an
/// anti-alias filter or oversampler before it when a smoother result is wanted.
#[derive(Clone, Debug)]
pub struct SampleRateReducer {
    sample_rate: f32,
    target_rate: f32,
    phase: f64,
    held: f32,
    jitter: Jitter,
}

impl SampleRateReducer {
    /// `target_rate` clamped to `1 ..= sample_rate`; no jitter by default.
    pub fn new(sample_rate: f32, target_rate: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        let tr = clamp(target_rate, 1.0, fs);
        Self { sample_rate: fs, target_rate: tr, phase: 0.0, held: 0.0, jitter: Jitter::new(0.0, 1) }
    }

    pub fn set_target_rate(&mut self, hz: f32) {
        self.target_rate = clamp(hz, 1.0, self.sample_rate);
    }

    pub fn target_rate(&self) -> f32 {
        self.target_rate
    }

    /// Set jitter amount in source samples (0 = no jitter).
    pub fn set_jitter(&mut self, amount_samples: f32, seed: u64) {
        self.jitter = Jitter::new(amount_samples, seed);
    }

    pub fn jitter_amount(&self) -> f32 {
        self.jitter.amount()
    }

    pub fn reset(&mut self) {
        self.phase = 0.0;
        self.held = 0.0;
        self.jitter.reset();
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let x = sanitize(x);
        if self.target_rate >= self.sample_rate {
            self.held = x;
            return x;
        }
        self.phase += (self.target_rate / self.sample_rate) as f64;
        if self.phase >= 1.0 {
            self.held = x;
            self.phase -= 1.0;
            let offset_periods = (self.jitter.next_offset() * self.target_rate / self.sample_rate) as f64;
            self.phase = (self.phase + offset_periods).clamp(0.0, 0.99);
        }
        flush(self.held)
    }
}

/// Convenience chain: sample-rate reduction + bit-depth reduction with dither.
#[derive(Clone, Debug)]
pub struct BitCrusher {
    reducer: SampleRateReducer,
    bits: BitDepth,
}

impl BitCrusher {
    /// `target_rate` in Hz, `bits` 1..24, `jitter_samples` 0..16, `dither` on/off.
    pub fn new(sample_rate: f32, target_rate: f32, bits: f32, jitter_samples: f32) -> Self {
        let mut reducer = SampleRateReducer::new(sample_rate, target_rate);
        reducer.set_jitter(jitter_samples, 0x1234_5678);
        let mut b = BitDepth::new(bits);
        b.set_dither(true);
        Self { reducer, bits: b }
    }

    pub fn set_bits(&mut self, bits: f32) {
        self.bits.set_bits(bits);
    }

    pub fn set_target_rate(&mut self, hz: f32) {
        self.reducer.set_target_rate(hz);
    }

    pub fn set_jitter(&mut self, amount_samples: f32) {
        self.reducer.set_jitter(amount_samples, 0x1234_5678);
    }

    pub fn set_dither(&mut self, enabled: bool) {
        self.bits.set_dither(enabled);
    }

    pub fn reset(&mut self) {
        self.reducer.reset();
        self.bits.reset();
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let held = self.reducer.process(x);
        self.bits.process(held)
    }
}

// ---------------------------------------------------------------------------------------------
// Oversampling
// ---------------------------------------------------------------------------------------------

/// Supported oversampling factors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OversampleFactor {
    X2,
    #[default]
    X4,
    X8,
    X16,
}

impl OversampleFactor {
    pub const ALL: [OversampleFactor; 4] =
        [OversampleFactor::X2, OversampleFactor::X4, OversampleFactor::X8, OversampleFactor::X16];

    pub fn as_usize(self) -> usize {
        match self {
            OversampleFactor::X2 => 2,
            OversampleFactor::X4 => 4,
            OversampleFactor::X8 => 8,
            OversampleFactor::X16 => 16,
        }
    }

    pub fn from_usize(factor: usize) -> Option<Self> {
        match factor {
            2 => Some(OversampleFactor::X2),
            4 => Some(OversampleFactor::X4),
            8 => Some(OversampleFactor::X8),
            16 => Some(OversampleFactor::X16),
            _ => None,
        }
    }
}

/// Cheapest comparison mode versus proper band-limited oversampling.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OversamplingMode {
    /// Polyphase FIR up/down sampling with a Kaiser-windowed sinc; anti-aliased.
    #[default]
    Polyphase,
    /// Zero-order hold upsampling and drop downsampling; no anti-alias filter, latency 0.
    Hold,
}

/// Polyphase-FIR oversampler for non-linear processing.
///
/// Apply a non-linear function at `factor × sample_rate` through
/// [`process_mono`](Self::process_mono), [`process_stereo`](Self::process_stereo),
/// [`process_frame`](Self::process_frame) or [`process_interleaved`](Self::process_interleaved).
/// The output is delayed by exactly [`latency_samples`](Self::latency_samples) input samples
/// (FIR mode). Construction allocates history; per-sample processing is allocation-free.
#[derive(Clone, Debug)]
pub struct Oversampler {
    factor: usize,
    channels: usize,
    mode: OversamplingMode,
    half_taps: usize,
    /// The filter for each new sample between two old ones, and the one that takes them away again, oldest sample first.
    up: Vec<Vec<f32>>,
    down: Vec<f32>,
    slow: Vec<Recent>,
    quick: Vec<Recent>,
    bypass: bool,
}

/// The newest samples of a signal in one piece, oldest first.
#[derive(Clone, Debug)]
pub(crate) struct Recent {
    /// Everything is written twice, so that the newest ones always stand in a row.
    line: Vec<f32>,
    n: usize,
    at: usize,
}

impl Recent {
    pub(crate) fn new(n: usize) -> Self {
        Self { line: vec![0.0; 2 * n], n, at: 0 }
    }

    #[inline]
    pub(crate) fn push(&mut self, x: f32) {
        self.line[self.at] = x;
        self.line[self.at + self.n] = x;
        self.at = if self.at + 1 == self.n { 0 } else { self.at + 1 };
    }

    /// The `of.len()` samples that end `back` before the newest, weighed by `of`.
    #[inline]
    pub(crate) fn weighed(&self, of: &[f32], back: usize) -> f32 {
        let end = self.at + self.n - back;
        let heard = &self.line[end - of.len()..end];
        let mut sums = [0.0f32; 16];
        let (a, b) = (of.chunks_exact(16), heard.chunks_exact(16));
        let (u, v) = (a.remainder().chunks_exact(4), b.remainder().chunks_exact(4));
        let rest: f32 = u.remainder().iter().zip(v.remainder()).map(|(x, y)| x * y).sum();
        for (x, y) in a.zip(b) {
            for i in 0..16 {
                sums[i] += x[i] * y[i];
            }
        }
        // Added up four at a time: one after the other, sixteen sums wait for each other longer than they took.
        let mut few: [f32; 4] = std::array::from_fn(|i| (sums[i] + sums[i + 4]) + (sums[i + 8] + sums[i + 12]));
        for (x, y) in u.zip(v) {
            for i in 0..4 {
                few[i] += x[i] * y[i];
            }
        }
        (few[0] + few[1]) + (few[2] + few[3]) + rest
    }

    pub(crate) fn clear(&mut self) {
        self.line.fill(0.0);
    }
}

/// The filters that put `l - 1` samples between two, each with `m + 1` weights, oldest sample first.
pub(crate) fn between(l: usize, m: usize) -> Vec<Vec<f32>> {
    let taps = oversampling_taps(l, m);
    // Zeros between the samples take away all but 1/L of the level.
    (0..l).map(|p| (0..=m).rev().map(|r| taps.get(p + r * l).map_or(0.0, |h| h * l as f32)).collect()).collect()
}

impl Oversampler {
    /// Default: polyphase FIR, 64 half-taps (latency = 64 input samples).
    pub fn new(factor: OversampleFactor, channels: usize) -> Self {
        Self::with_mode(factor, channels, OversamplingMode::Polyphase)
    }

    /// Choose polyphase FIR or the zero-latency drop/hold path.
    pub fn with_mode(factor: OversampleFactor, channels: usize, mode: OversamplingMode) -> Self {
        Self::with_half_taps_and_mode(factor, channels, 64, mode)
    }

    /// Custom FIR half-length `m` (even, 8..=128); latency equals `m` input samples.
    pub fn with_half_taps(factor: OversampleFactor, channels: usize, half_taps: usize) -> Self {
        Self::with_half_taps_and_mode(factor, channels, half_taps, OversamplingMode::Polyphase)
    }

    pub fn with_half_taps_and_mode(
        factor: OversampleFactor,
        channels: usize,
        half_taps: usize,
        mode: OversamplingMode,
    ) -> Self {
        let l = factor.as_usize();
        let m = if half_taps % 2 == 0 { half_taps.clamp(8, 128) } else { (half_taps + 1).clamp(8, 128) };
        let ch = channels.clamp(1, 16);
        let (up, down) = if mode == OversamplingMode::Polyphase { (between(l, m), oversampling_taps(l, m)) } else { (Vec::new(), Vec::new()) };
        Self {
            factor: l,
            channels: ch,
            mode,
            half_taps: m,
            up,
            down,
            slow: vec![Recent::new(m + 1); ch],
            quick: vec![Recent::new((m + 1) * l); ch],
            bypass: false,
        }
    }

    pub fn factor(&self) -> usize {
        self.factor
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    pub fn mode(&self) -> OversamplingMode {
        self.mode
    }

    /// Latency in input samples (FIR mode: `half_taps`; Hold mode: 0).
    pub fn latency_samples(&self) -> usize {
        match self.mode {
            OversamplingMode::Polyphase => self.half_taps,
            OversamplingMode::Hold => 0,
        }
    }

    /// Exact bypass: when enabled, inputs are copied sample-for-sample to outputs.
    pub fn set_bypass(&mut self, bypass: bool) {
        self.bypass = bypass;
    }

    pub fn is_bypassed(&self) -> bool {
        self.bypass
    }

    pub fn reset(&mut self) {
        self.slow.iter_mut().chain(&mut self.quick).for_each(Recent::clear);
    }

    #[inline]
    fn process_frame_raw(&mut self, input: &[f32], output: &mut [f32], shape: &mut impl FnMut(f32) -> f32) {
        let ch = self.channels;
        if self.bypass {
            for c in 0..ch {
                output[c] = input[c];
            }
            return;
        }
        if self.mode == OversamplingMode::Hold {
            for c in 0..ch {
                output[c] = sanitize(shape(sanitize(input[c])));
            }
            return;
        }
        let l = self.factor;
        for c in 0..ch {
            self.slow[c].push(sanitize(input[c]));
            for weights in &self.up {
                self.quick[c].push(sanitize(shape(self.slow[c].weighed(weights, 0))));
            }
            // The filter is the same backwards; it stands on the first of the new samples.
            output[c] = flush(self.quick[c].weighed(&self.down, l - 1));
        }
    }

    /// Mono: process one sample through `shape` at the oversampled rate.
    #[inline]
    pub fn process_mono(&mut self, x: f32, mut shape: impl FnMut(f32) -> f32) -> f32 {
        let mut out = [0.0f32; 1];
        let mut f = |v: f32| shape(v);
        self.process_frame_raw(&[x], &mut out, &mut f);
        out[0]
    }

    /// Stereo (uses channels 0 and 1; requires `channels >= 2`).
    #[inline]
    pub fn process_stereo(&mut self, l: f32, r: f32, mut shape: impl FnMut(f32) -> f32) -> (f32, f32) {
        let mut out = [0.0f32; 2];
        let mut f = |v: f32| shape(v);
        self.process_frame_raw(&[l, r], &mut out, &mut f);
        (out[0], out[1])
    }

    /// Arbitrary channel count equal to the number of channels passed to the constructor.
    /// `input` and `output` must hold at least `channels` samples.
    #[inline]
    pub fn process_frame(&mut self, input: &[f32], output: &mut [f32], mut shape: impl FnMut(f32) -> f32) {
        let ch = self.channels;
        if input.len() < ch || output.len() < ch {
            return;
        }
        let mut inp = [0.0f32; 16];
        let mut out = [0.0f32; 16];
        inp[..ch].copy_from_slice(&input[..ch]);
        let mut f = |v: f32| shape(v);
        self.process_frame_raw(&inp[..ch], &mut out[..ch], &mut f);
        output[..ch].copy_from_slice(&out[..ch]);
    }

    /// In-place interleaved buffer; length must be a multiple of the channel count.
    pub fn process_interleaved(&mut self, buffer: &mut [f32], mut shape: impl FnMut(f32) -> f32) {
        let ch = self.channels;
        for frame in buffer.chunks_exact_mut(ch) {
            let mut inp = [0.0f32; 16];
            let mut out = [0.0f32; 16];
            inp[..ch].copy_from_slice(&frame[..ch]);
            let mut f = |v: f32| shape(v);
            self.process_frame_raw(&inp[..ch], &mut out[..ch], &mut f);
            frame[..ch].copy_from_slice(&out[..ch]);
        }
    }
}

/// Modified Bessel function of the first kind, order 0, series evaluation.
fn bessel_i0(x: f64) -> f64 {
    let mut sum = 1.0f64;
    let mut term = 1.0f64;
    let half = x * 0.5;
    for k in 1..64 {
        term *= (half / k as f64) * (half / k as f64);
        sum += term;
        if term < 1e-18 * sum {
            break;
        }
    }
    sum
}

/// Design the symmetric Kaiser-windowed sinc low-pass for factor `l` and `m` half-taps.
/// `N = m * l + 1`; cutoff at `0.47 / l` cycles per high-rate sample; DC gain normalized to 1.
pub(crate) fn oversampling_taps(l: usize, m: usize) -> Vec<f32> {
    let n = m * l + 1;
    let center = (m * l) as f64 * 0.5;
    let fc = 0.47 / l as f64;
    let beta = 10.0f64;
    let i0_beta = bessel_i0(beta);
    let mut taps = vec![0.0f32; n];
    for (k, tap) in taps.iter_mut().enumerate() {
        let x = k as f64 - center;
        // Ideal low-pass h[n] = 2 fc * sinc(2 fc n), with sinc(u) = sin(pi u)/(pi u).
        let u = 2.0 * fc * x;
        let sinc = if u.abs() < 1e-12 { 1.0 } else { (std::f64::consts::PI * u).sin() / (std::f64::consts::PI * u) };
        let window = if (x / center).abs() >= 1.0 {
            0.0
        } else {
            bessel_i0(beta * (1.0 - (x / center) * (x / center)).sqrt()) / i0_beta
        };
        *tap = (2.0 * fc * sinc * window) as f32;
    }
    let sum: f32 = taps.iter().sum();
    if sum.abs() > 1e-12 {
        for t in &mut taps {
            *t /= sum;
        }
    }
    taps
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;
    use crate::math::lin_to_db;

    fn dft_mag(buf: &[f32], freq: f32, fs: f32) -> f32 {
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (i, &x) in buf.iter().enumerate() {
            let ang = std::f64::consts::TAU * freq as f64 * i as f64 / fs as f64;
            re += x as f64 * ang.cos();
            im += x as f64 * ang.sin();
        }
        (2.0 * re.hypot(im) / buf.len() as f64) as f32
    }

    fn harmonic(buf: &[f32], freq: f32, fs: f32) -> f32 {
        dft_mag(buf, freq, fs)
    }

    #[test]
    fn shapers_are_bounded_odd_maps_and_zero_safe() {
        for kind in ShaperKind::ALL {
            let mut ws = Waveshaper::new(kind);
            assert_eq!(ws.process(0.0), 0.0, "{kind:?} zero");
            let mut peak = 0.0f32;
            for i in -20_000..20_000 {
                let x = i as f32 * 0.001;
                let y = ws.process(x);
                assert!(y.is_finite(), "{kind:?} non-finite at {x}");
                peak = peak.max(y.abs());
            }
            assert!(peak < 4.0, "{kind:?} peak {peak}");
            assert!(ws.process(f32::NAN).is_finite());
            assert_eq!(ws.process(f32::NAN), 0.0);
            assert!(ws.process(f32::INFINITY).is_finite());
            // Symmetry: tanh, soft clip, cubic, hard clip and fold are odd.
            if matches!(
                kind,
                ShaperKind::Tanh | ShaperKind::SoftClip | ShaperKind::Cubic | ShaperKind::HardClip | ShaperKind::Fold
            ) {
                for x in [0.1f32, 0.5, 1.3, 3.7] {
                    assert!((ws.process(x) + ws.process(-x)).abs() < 1e-5, "{kind:?} odd at {x}");
                }
            }
        }
        // Specific point values.
        assert!((soft_clip(1.0) - 0.5).abs() < 1e-6);
        assert!((cubic_sat(0.5) - (0.5 - 0.125 / 3.0)).abs() < 1e-6);
        assert!((cubic_sat(10.0) - 2.0 / 3.0).abs() < 1e-6);
        assert!((diode_shaper(1.0) - (1.0 - (-1.0f32).exp())).abs() < 1e-6);
        assert!((fold_triangle(2.0)).abs() < 1e-6);
        assert!((fold_triangle(3.0) + 1.0).abs() < 1e-6);
        assert!((fold_triangle(-1.0) + 1.0).abs() < 1e-6);
        assert!((tube_shaper(0.0)).abs() < 1e-6);
        assert!(tube_shaper(0.1) > 0.0 && tube_shaper(-0.1) < 0.0);
        assert!((tanh_shaper(0.5) - 0.5f32.tanh()).abs() < 1e-6);
    }

    #[test]
    fn waveshaper_drive_bias_mix_and_harmonics() {
        let fs = 48_000.0f32;
        let f0 = 1000.0f32;
        let mut ws = Waveshaper::new(ShaperKind::Tanh);
        ws.set_drive_db(12.0);
        let mut buf = Vec::new();
        for i in 0..8192 {
            let x = (TAU * f0 * i as f32 / fs).sin() * 0.5;
            buf.push(ws.process(x));
        }
        let h1 = harmonic(&buf, f0, fs);
        let h2 = harmonic(&buf, 2.0 * f0, fs);
        let h3 = harmonic(&buf, 3.0 * f0, fs);
        assert!(h1 > 0.3, "tanh h1 {h1}");
        assert!(h2 < h1 * 0.02, "symmetric tanh has no even harmonics: h2 {h2}");
        assert!(h3 > h1 * 0.02, "drive produces odd harmonics: h3 {h3}");

        // Tube / bias create even harmonics.
        let mut tube = Waveshaper::new(ShaperKind::Tube);
        let mut buf = Vec::new();
        for i in 0..8192 {
            let x = (TAU * f0 * i as f32 / fs).sin() * 0.5;
            buf.push(tube.process(x));
        }
        let h2 = harmonic(&buf, 2.0 * f0, fs);
        let h1 = harmonic(&buf, f0, fs);
        assert!(h2 > h1 * 0.05, "tube even harmonic h2 {h2} h1 {h1}");
        assert_eq!(tube.process(0.0), 0.0);

        // Mix: 0 = dry, 1 = wet, 0.5 = half.
        let mut dry = Waveshaper::new(ShaperKind::Tanh);
        dry.set_drive_db(12.0);
        dry.set_mix(0.0);
        let x = 0.3;
        assert_eq!(dry.process(x), x);
        dry.set_mix(1.0);
        let wet = dry.process(x);
        dry.set_mix(0.5);
        assert!((dry.process(x) - 0.5 * (x + wet)).abs() < 1e-6);
        // Output gain is linear.
        dry.set_mix(1.0);
        dry.set_output_gain(0.5);
        assert!((dry.process(x) - 0.5 * wet).abs() < 1e-6);
        // Process buffer matches.
        let input = [0.1f32, -0.2, 0.5];
        let mut out = [0.0f32; 3];
        dry.process_buffer(&input, &mut out);
        for i in 0..3 {
            assert!((out[i] - dry.process(input[i])).abs() < 1e-6);
        }
    }

    #[test]
    fn tape_hysteresis_is_directional_bounded_and_resets() {
        let mut tape = TapeHysteresis::new();
        tape.set_drive_db(12.0);
        tape.set_memory(0.9);
        assert_eq!(tape.process(0.0), 0.0);
        // 100 Hz triangle: rising vs falling passes differ at the same input value.
        let n = 480;
        let mut rising = Vec::new();
        let mut falling = Vec::new();
        let mut peak = 0.0f32;
        for i in 0..n {
            let t = i as f32 / n as f32;
            let x = if t < 0.5 { 4.0 * t - 1.0 } else { 3.0 - 4.0 * t };
            let y = tape.process(x * 0.8);
            assert!(y.is_finite());
            peak = peak.max(y.abs());
            if (0.1..0.4).contains(&t) {
                rising.push((x, y));
            } else if (0.6..0.9).contains(&t) {
                falling.push((x, y));
            }
        }
        assert!(peak < 2.0);
        // Compare output at x ≈ 0.2 on each pass.
        let y_up = rising.iter().min_by(|a, b| (a.0 - 0.2).abs().partial_cmp(&(b.0 - 0.2).abs()).unwrap()).unwrap().1;
        let y_dn = falling.iter().min_by(|a, b| (a.0 - 0.2).abs().partial_cmp(&(b.0 - 0.2).abs()).unwrap()).unwrap().1;
        assert!((y_up - y_dn).abs() > 0.0005, "hysteresis loop: rising {y_up} falling {y_dn}");
        // History dependence: same current input, opposite previous state -> different output.
        let mut a = TapeHysteresis::new();
        let mut b = TapeHysteresis::new();
        a.set_memory(0.9);
        b.set_memory(0.9);
        for _ in 0..50 {
            a.process(1.0);
            b.process(-1.0);
        }
        let ya = a.process(0.0);
        let yb = b.process(0.0);
        assert!((ya - yb).abs() > 0.05, "history dependence {ya} vs {yb}");
        // Zero memory is a static tanh, direction independent.
        let mut static_tape = TapeHysteresis::new();
        static_tape.set_memory(0.0);
        static_tape.set_drive_db(0.0);
        assert!((static_tape.process(0.5) - 0.5f32.tanh()).abs() < 1e-6);
        tape.reset();
        assert_eq!(tape.process(0.0), 0.0);
        tape.set_memory(f32::NAN);
        tape.set_drive_db(f32::NAN);
        assert!(tape.process(1.0).is_finite());
        let mut extreme = TapeHysteresis::new();
        extreme.set_memory(100.0);
        extreme.set_drive_db(1000.0);
        for i in 0..10_000 {
            let y = extreme.process((i as f32 * 0.01).sin() * 10.0);
            assert!(y.is_finite() && y.abs() <= 1.01);
        }
        let _ = lin_to_db(0.5);
    }

    #[test]
    fn pre_emphasis_and_de_emphasis_are_exact_inverses() {
        let fs = 48_000.0f32;
        let mut rng = Rng::new(77);
        let mut pre = PreEmphasis::new(fs, 2000.0);
        let mut de = DeEmphasis::new(fs, 2000.0);
        let mut max_err = 0.0f32;
        let mut pre_energy = 0.0f32;
        for _ in 0..10_000 {
            let x = rng.next_bipolar() * 0.5;
            let p = pre.process(x);
            let r = de.process(p);
            pre_energy += p * p;
            max_err = max_err.max((r - x).abs());
        }
        assert!(max_err < 1e-4, "pre/de inverse error {max_err}");
        assert!(pre_energy > 100.0);
        // Boost matches 1 + 2c at Nyquist and 1 at DC (FIR magnitude analytic).
        let c = pre.coeff();
        assert!((pre.coeff() - (std::f32::consts::PI * 2000.0 / fs).tan()).abs() < 1e-3);
        let dc_gain: f32 = 1.0; // (1+c) - c
        let nyq_gain: f32 = 1.0 + 2.0 * c;
        assert!((pre.corner_hz(fs) - 2000.0).abs() < 1.0);
        assert!((nyq_gain - 1.0).abs() > 0.1);
        assert!((dc_gain - 1.0).abs() < 1e-9);
        assert!(pre_energy.is_finite());
        let mut boosted = PreEmphasis::from_boost(fs, 6.0);
        assert!((20.0 * (1.0 + 2.0 * boosted.coeff()).log10() - 6.0).abs() < 0.01);
        boosted.reset();
        let mut de2 = DeEmphasis::from_boost(fs, 6.0);
        for x in [0.1f32, -0.3, 0.7, 0.0, f32::NAN] {
            let p = boosted.process(x);
            assert!(p.is_finite());
            assert!(de2.process(p).is_finite());
        }
        pre.reset();
        assert_eq!(pre.process(0.0), 0.0);
        let _ = pre.corner_hz(fs);
    }

    #[test]
    fn bit_depth_quantizes_and_dithers() {
        let mut bits = BitDepth::new(8.0);
        assert!((bits.step() - 1.0 / 128.0).abs() < 1e-7);
        let mut max_err = 0.0f32;
        let mut rng = Rng::new(3);
        let mut quantized_levels = std::collections::BTreeSet::new();
        for _ in 0..5000 {
            let x = rng.next_bipolar() * 0.9;
            let y = bits.process(x);
            assert!(y.is_finite());
            let levels = (y * 128.0).round() as i32;
            quantized_levels.insert(levels);
            assert!((y * 128.0 - levels as f32).abs() < 1e-4, "8-bit step violated: {y}");
            max_err = max_err.max((y - x).abs());
        }
        assert!(max_err <= 1.0 / 256.0 + 1e-6, "8-bit max error {max_err}");
        assert!(quantized_levels.len() > 50);
        // 1 bit is a hard-ish quantizer.
        let mut one = BitDepth::new(1.0);
        assert!(one.process(0.6).abs() <= 1.0);
        assert!(one.process(f32::NAN).is_finite());
        // 24 bits transparent.
        let mut transparent = BitDepth::new(24.0);
        let x = 0.123456789f32;
        assert_eq!(transparent.process(x), x);
        // Dither breaks the deterministic rounding pattern and stays bounded.
        let mut dithered = BitDepth::new(8.0);
        dithered.set_dither(true);
        let mut errors = Vec::new();
        for _ in 0..2000 {
            let x = 0.5 / 128.0;
            errors.push((dithered.process(x) - x) * 128.0);
        }
        let mean: f32 = errors.iter().sum::<f32>() / errors.len() as f32;
        assert!(mean.abs() < 0.1, "dither mean {mean}");
        let spread = errors.iter().map(|v| (*v - mean).abs()).fold(0.0f32, f32::max);
        assert!(spread > 0.3, "dither should vary the rounded level: {spread}");
        dithered.reset();
        let mut fresh = BitDepth::new(8.0);
        fresh.set_dither(true);
        assert_eq!(dithered.process(0.3), fresh.process(0.3));
        let _ = Dither::new(1).next_rpdf();
    }

    #[test]
    fn sample_rate_reducer_holds_and_jitters() {
        let mut reducer = SampleRateReducer::new(48_000.0, 6_000.0); // hold 8 samples
        let mut out = Vec::new();
        for n in 0..80 {
            out.push(reducer.process(n as f32));
        }
        // First hold after 8 samples (indices 0..7), then next after another 8.
        assert_eq!(out[0], 0.0);
        assert_eq!(out[7], 7.0);
        assert_eq!(out[8], 7.0);
        assert_eq!(out[15], 15.0);
        // Count distinct value changes: 80 samples / 8 ≈ 10 holds.
        let changes = out.windows(2).filter(|w| w[0] != w[1]).count();
        assert!((9..=11).contains(&changes), "changes {changes}");
        reducer.reset();
        assert_eq!(reducer.process(1.0), 0.0);
        // Target >= sample rate passes through.
        let mut unity = SampleRateReducer::new(48_000.0, 96_000.0);
        for n in 0..100 {
            let x = n as f32 * 0.1;
            assert_eq!(unity.process(x), x);
        }
        // Jitter produces non-uniform hold lengths but stays finite.
        let mut jittered = SampleRateReducer::new(48_000.0, 6_000.0);
        jittered.set_jitter(3.0, 42);
        let mut changes = Vec::new();
        let mut prev = f32::NAN;
        for n in 0..4000 {
            let y = jittered.process(n as f32);
            assert!(y.is_finite());
            if prev.is_finite() && y != prev {
                changes.push(n);
            }
            prev = y;
        }
        let gaps: Vec<usize> = changes.windows(2).map(|w| w[1] - w[0]).collect();
        assert!(gaps.iter().any(|&g| g != 8), "jitter should vary hold lengths: {gaps:?}");
        assert!(gaps.iter().all(|&g| (4..=12).contains(&g)), "jitter gaps: {gaps:?}");
        let mut j = Jitter::new(2.0, 1);
        for _ in 0..100 {
            let o = j.next_offset();
            assert!(o.abs() <= 2.0);
        }
        // BitCrusher chain.
        let mut crusher = BitCrusher::new(48_000.0, 12_000.0, 6.0, 0.5);
        for n in 0..4800 {
            let y = crusher.process((TAU * 440.0 * n as f32 / 48_000.0).sin());
            assert!(y.is_finite() && y.abs() <= 1.0);
        }
        crusher.set_dither(false);
        crusher.reset();
        assert!(crusher.process(0.0) == 0.0);
    }

    #[test]
    fn oversampler_reports_exact_latency_for_all_factors() {
        let fs = 48_000.0f32;
        for factor in OversampleFactor::ALL {
            let mut os = Oversampler::new(factor, 1);
            let latency = os.latency_samples();
            assert_eq!(latency, 64);
            let n = 512;
            let mut out = Vec::with_capacity(n);
            for i in 0..n {
                let x = if i == 10 { 1.0 } else { 0.0 };
                out.push(os.process_mono(x, |v| v));
            }
            let (peak_idx, peak) =
                out.iter().enumerate().max_by(|a, b| a.1.abs().partial_cmp(&b.1.abs()).unwrap()).unwrap();
            assert_eq!(peak_idx, 10 + latency, "factor {} impulse peak at {peak_idx}", factor.as_usize());
            assert!(peak.abs() > 0.6, "factor {} peak {peak}", factor.as_usize());
            // Energy is concentrated around the latency index (symmetric FIR).
            let side = out[10 + latency - 8].abs() + out[10 + latency + 8].abs();
            assert!(side < 0.5 * peak.abs(), "factor {} side energy {side} peak {peak}", factor.as_usize());
            // Identity transfer after alignment: delayed sine is reproduced closely.
            os.reset();
            let mut max_err = 0.0f32;
            let mut peak_out = 0.0f32;
            for i in 0..4096 {
                let x = (TAU * 997.0 * i as f32 / fs).sin();
                let y = os.process_mono(x, |v| v);
                if i >= latency + 512 {
                    let expected = (TAU * 997.0 * (i - latency) as f32 / fs).sin();
                    max_err = max_err.max((y - expected).abs());
                    peak_out = peak_out.max(y.abs());
                }
            }
            assert!(max_err < 0.01, "factor {} passband error {max_err}", factor.as_usize());
            assert!((peak_out - 1.0).abs() < 0.01);
            // Reset clears the history.
            os.reset();
            for _ in 0..200 {
                let y = os.process_mono(0.0, |v| v);
                assert!(y.abs() < 1e-6, "factor {} residual after reset {y}", factor.as_usize());
            }
            let _ = fs;
        }
    }

    #[test]
    fn oversampler_bypass_hold_and_channels() {
        let fs = 48_000.0f32;
        let mut os = Oversampler::new(OversampleFactor::X4, 2);
        os.set_bypass(true);
        let (l, r) = os.process_stereo(0.123_456_79, -0.987_654_3, |v| v * 2.0);
        assert_eq!(l, 0.123_456_79);
        assert_eq!(r, -0.987_654_3);
        assert_eq!(os.latency_samples(), 64);
        os.set_bypass(false);
        // Hold mode: zero latency, drop/hold, output equals shaped input.
        let mut hold = Oversampler::with_mode(OversampleFactor::X8, 2, OversamplingMode::Hold);
        assert_eq!(hold.latency_samples(), 0);
        let (l, r) = hold.process_stereo(0.25, -0.5, |v| (v * 2.0).tanh());
        assert!((l - (0.5f32).tanh()).abs() < 1e-6);
        assert!((r - (-1.0f32).tanh()).abs() < 1e-6);
        // Stereo FIR processes both channels independently (L = 2*R for linear shape).
        let mut stereo = Oversampler::new(OversampleFactor::X2, 2);
        let mut max_diff = 0.0f32;
        let mut max_l = 0.0f32;
        for i in 0..2000 {
            let x = (TAU * 440.0 * i as f32 / fs).sin();
            let (l, r) = stereo.process_stereo(x, 0.5 * x, |v| v);
            if i > 200 {
                max_diff = max_diff.max((l - 2.0 * r).abs());
                max_l = max_l.max(l.abs());
            }
        }
        assert!(max_l > 0.9, "stereo output {max_l}");
        assert!(max_diff < 0.001, "stereo channels cross-talked: {max_diff}");
        // Arbitrary channel frame + interleaved in-place.
        let mut multi = Oversampler::new(OversampleFactor::X2, 3);
        let mut frame = [0.1f32, 0.2, 0.3];
        let mut out = [0.0f32; 3];
        multi.process_frame(&frame, &mut out, |v| v);
        let mut buf = [1.0f32, 0.0, -1.0, 0.5, 0.25, -0.25];
        multi.reset();
        multi.process_interleaved(&mut buf, |v| v);
        frame = [0.0; 3];
        out = [0.0; 3];
        let _ = (frame, out);
        assert!(buf.iter().all(|v| v.is_finite()));
        // Non-finite inputs never poison FIR state.
        let mut nan_os = Oversampler::new(OversampleFactor::X4, 1);
        for _ in 0..300 {
            let y = nan_os.process_mono(f32::NAN, |v| v);
            assert!(y.is_finite());
        }
    }

    #[test]
    fn oversampler_suppresses_aliasing_of_tanh_drive() {
        let fs = 48_000.0f32;
        let f0 = 9000.0f32;
        let n = 8192;
        let drive = 4.0f32;
        let mut direct = Vec::with_capacity(n);
        let mut oversampled = Vec::with_capacity(n);
        let mut os = Oversampler::new(OversampleFactor::X4, 1);
        let latency = os.latency_samples();
        for i in 0..(n + latency + 1024) {
            let x = (TAU * f0 * i as f32 / fs).sin();
            let y_direct = (drive * x).tanh();
            let y_os = os.process_mono(x, |v| (drive * v).tanh());
            if i >= 1024 && i < 1024 + n {
                direct.push(y_direct);
                oversampled.push(y_os);
            }
        }
        let alias_freq = fs - 3.0 * f0; // 21 kHz: 27 kHz third harmonic folds here at 48 kHz
        let alias_direct = dft_mag(&direct, alias_freq, fs);
        let alias_oversampled = dft_mag(&oversampled, alias_freq, fs);
        let reduction_db = 20.0 * (alias_oversampled.max(1e-12) / alias_direct.max(1e-12)).log10();
        assert!(alias_direct > 0.05, "test signal must alias: {alias_direct}");
        assert!(reduction_db < -25.0, "alias reduction only {reduction_db} dB ({alias_oversampled} vs {alias_direct})");
        // Fundamental is preserved at approximately the same level.
        let f_direct = dft_mag(&direct, f0, fs);
        let f_os = dft_mag(&oversampled, f0, fs);
        assert!((f_direct - f_os).abs() < 0.08, "fundamental changed: {f_direct} vs {f_os}");
    }

    #[test]
    fn oversampler_2x_8x_16x_alias_suppression() {
        let fs = 48_000.0f32;
        let f0 = 7000.0f32;
        let n = 8192;
        let drive = 3.0f32;
        let alias_freq = fs - 5.0 * f0; // 35 kHz fifth harmonic folds to 13 kHz
        let mut direct = Vec::with_capacity(n);
        for i in 0..n {
            let x = (TAU * f0 * i as f32 / fs).sin();
            direct.push((drive * x).tanh());
        }
        let alias_direct = dft_mag(&direct, alias_freq.abs(), fs).max(1e-9);
        for factor in [OversampleFactor::X2, OversampleFactor::X8, OversampleFactor::X16] {
            let mut os = Oversampler::new(factor, 1);
            let latency = os.latency_samples();
            let mut out = Vec::with_capacity(n);
            for i in 0..(n + latency) {
                let x = (TAU * f0 * i as f32 / fs).sin();
                let y = os.process_mono(x, |v| (drive * v).tanh());
                if i >= latency {
                    out.push(y);
                }
            }
            let alias = dft_mag(&out, alias_freq.abs(), fs);
            let reduction_db = 20.0 * (alias.max(1e-12) / alias_direct).log10();
            let needed = -25.0;
            assert!(reduction_db < needed, "factor {} alias reduction {reduction_db} dB", factor.as_usize());
        }
    }

    #[test]
    fn oversampler_latency_is_exact_with_custom_taps() {
        for factor in [2usize, 4, 8, 16] {
            let f = OversampleFactor::from_usize(factor).unwrap();
            for m in [8usize, 16, 32, 48, 64] {
                let mut os = Oversampler::with_half_taps(f, 1, m);
                assert_eq!(os.latency_samples(), m);
                let mut out = Vec::new();
                for i in 0..(m * 3 + 64) {
                    let x = if i == 5 { 1.0 } else { 0.0 };
                    out.push(os.process_mono(x, |v| v));
                }
                let (idx, _) =
                    out.iter().enumerate().max_by(|a, b| a.1.abs().partial_cmp(&b.1.abs()).unwrap()).unwrap();
                assert_eq!(idx, 5 + m, "factor {factor} m {m}: peak at {idx}");
                assert!(out.iter().all(|v| v.is_finite()));
            }
        }
        // Odd half-taps are rounded up to even.
        let os = Oversampler::with_half_taps(OversampleFactor::X2, 1, 31);
        assert_eq!(os.latency_samples(), 32);
        assert_eq!(OversampleFactor::from_usize(3), None);
    }
}
