// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Oscillators and modulation sources: PolyBLEP band-limited saw/square, integrated-square
//! triangle, sine, mip-mapped wavetable morph, supersaw/unison, LFO shapes, tempo sync,
//! ADSR envelopes, slew/glide and pitch bend.
//!
//! # Anti-aliasing
//!
//! Saw and square edges use the PolyBLEP residual (E. Brandt, "Hard Sync Without Aliasing", 2001):
//! a two-sample polynomial correction placed at each discontinuity. Triangle is the leaky
//! integral of the band-limited square. Wavetables are built per mip level from additive
//! harmonics, so the highest harmonic always stays below 0.45 × sample rate.
//!
//! # Envelopes
//!
//! [`Adsr`] supports linear and exponential stages; retriggering starts from the current level,
//! so note-on/off during a release never produces a step discontinuity.

use std::f32::consts::TAU;

use crate::math::{clamp, flush, note_to_hz, sanitize, Rng, Smoother, SmoothMode};

/// Basic oscillator waveform.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Waveform {
    Sine,
    #[default]
    Saw,
    Square,
    Triangle,
}

impl Waveform {
    pub const ALL: [Waveform; 4] = [Waveform::Sine, Waveform::Saw, Waveform::Square, Waveform::Triangle];

    pub fn name(self) -> &'static str {
        match self {
            Waveform::Sine => "Sine",
            Waveform::Saw => "Saw",
            Waveform::Square => "Square",
            Waveform::Triangle => "Triangle",
        }
    }

    pub fn from_index(index: i32) -> Self {
        Self::ALL[index.rem_euclid(4) as usize]
    }
}

const TAU64: f64 = std::f64::consts::TAU;

/// PolyBLEP residual at phase `t` (0..1) for phase increment `dt`.
#[inline]
fn poly_blep(t: f64, dt: f64) -> f64 {
    if dt <= 0.0 {
        return 0.0;
    }
    if t < dt {
        let x = t / dt;
        x + x - x * x - 1.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt;
        x * x + x + x + 1.0
    } else {
        0.0
    }
}

#[inline]
fn square_blep(phase: f64, dt: f64, pulse_width: f64) -> f64 {
    let pw = pulse_width.clamp(0.02, 0.98);
    // A narrow pulse stays centred, like one that left a synthesizer through a capacitor.
    let mut v = if phase < pw { 2.0 - 2.0 * pw } else { -2.0 * pw };
    v += poly_blep(phase, dt);
    let falling = (phase - pw).rem_euclid(1.0);
    v -= poly_blep(falling, dt);
    v
}

/// Integral of the PolyBLEP residual from phase 0 to `phase`, adjusted so its mean over a
/// cycle is zero. Units: cycles (phase). Used for the band-limited triangle corners.
#[inline]
fn poly_blamp(phase: f64, dt: f64) -> f64 {
    if dt <= 0.0 {
        return 0.0;
    }
    let t = phase.rem_euclid(1.0);
    let raw = if t < dt {
        let u = t / dt;
        dt * (u * u - u * u * u / 3.0 - u)
    } else if t > 1.0 - dt {
        let u = (t - 1.0) / dt;
        dt * (-1.0 / 3.0 + (u + 1.0) * (u + 1.0) * (u + 1.0) / 3.0)
    } else {
        -dt / 3.0
    };
    // Mean of the raw cumulative integral over one cycle is -dt/3 + dt^2/6.
    raw + dt / 3.0 - dt * dt / 6.0
}

/// Band-limited triangle: naive triangle plus PolyBLAMP corner corrections at phase 0 and 0.5.
#[inline]
fn triangle_blep(phase: f64, dt: f64) -> f64 {
    let naive = 1.0 - 4.0 * (phase - 0.5).abs();
    let b0 = poly_blamp(phase, dt);
    let b1 = poly_blamp(phase + 0.5, dt);
    naive + 4.0 * b0 - 4.0 * b1
}

#[inline]
fn wave_value(waveform: Waveform, phase: f64, dt: f64, pulse_width: f32) -> f64 {
    match waveform {
        Waveform::Sine => (TAU64 * phase).sin(),
        Waveform::Saw => 2.0 * phase - 1.0 - poly_blep(phase, dt),
        Waveform::Square => square_blep(phase, dt, pulse_width as f64),
        Waveform::Triangle => triangle_blep(phase, dt),
    }
}

/// Band-limited single oscillator (PolyBLEP saw/square, integrated-square triangle, sine).
#[derive(Clone, Copy, Debug)]
pub struct Oscillator {
    phase: f64,
    sample_rate: f32,
    frequency: f32,
    waveform: Waveform,
    pulse_width: f32,
}

impl Oscillator {
    pub fn new(sample_rate: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        Self { phase: 0.0, sample_rate: fs, frequency: 440.0, waveform: Waveform::Sine, pulse_width: 0.5 }
    }

    pub fn new_with(sample_rate: f32, waveform: Waveform, frequency_hz: f32) -> Self {
        let mut o = Self::new(sample_rate);
        o.set_waveform(waveform);
        o.set_frequency(frequency_hz);
        o
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn set_waveform(&mut self, waveform: Waveform) {
        self.waveform = waveform;
    }

    pub fn waveform(&self) -> Waveform {
        self.waveform
    }

    /// Set frequency in Hz (clamped to 0 .. 0.49 fs).
    pub fn set_frequency(&mut self, hz: f32) {
        self.frequency = clamp(hz, 0.0, 0.49 * self.sample_rate);
    }

    pub fn frequency(&self) -> f32 {
        self.frequency
    }

    /// Square/pulse duty cycle (0.02..0.98).
    pub fn set_pulse_width(&mut self, width: f32) {
        self.pulse_width = clamp(width, 0.02, 0.98);
    }

    pub fn pulse_width(&self) -> f32 {
        self.pulse_width
    }

    /// Set phase in cycles (0..1); useful for deterministic starts and stereo phase offsets.
    pub fn set_phase(&mut self, phase: f32) {
        self.phase = if phase.is_finite() { (phase as f64).rem_euclid(1.0) } else { 0.0 };
    }

    pub fn phase(&self) -> f32 {
        self.phase as f32
    }

    pub fn reset(&mut self) {
        self.phase = 0.0;
    }

    /// Next sample at the stored frequency.
    #[inline]
    pub fn next(&mut self) -> f32 {
        self.next_at(self.frequency)
    }

    /// Next sample at an explicitly supplied frequency (for glide / FM without a separate setter).
    #[inline]
    pub fn next_at(&mut self, frequency_hz: f32) -> f32 {
        let f = clamp(frequency_hz, 0.0, 0.49 * self.sample_rate);
        let dt = (f / self.sample_rate) as f64;
        let out = wave_value(self.waveform, self.phase, dt, self.pulse_width);
        self.phase += dt;
        if self.phase >= 1.0 {
            self.phase -= self.phase.floor();
        }
        flush(out as f32)
    }
}

/// A single-cycle wavetable built by additive synthesis, with mip levels down to one harmonic
/// so every table is band-limited at its selected frequency.
#[derive(Clone, Debug)]
pub struct WaveTable {
    size: usize,
    levels: Vec<Vec<f32>>,
    harmonic_limits: Vec<usize>,
}

const WAVETABLE_SIZE: usize = 1024;
const MIP_LIMITS: [usize; 9] = [256, 128, 64, 32, 16, 8, 4, 2, 1];

impl WaveTable {
    /// Build a table from harmonic amplitudes `h[0]` = fundamental, `h[1]` = 2nd harmonic, etc.
    /// Each mip level is normalized to a peak of 1.0.
    pub fn from_harmonics(harmonics: &[f32]) -> Self {
        Self::from_harmonics_sized(harmonics, WAVETABLE_SIZE)
    }

    /// Same as [`WaveTable::from_harmonics`] with an explicit power-of-two table size (64..8192).
    pub fn from_harmonics_sized(harmonics: &[f32], size: usize) -> Self {
        let size = if size.is_power_of_two() { size.clamp(64, 8192) } else { WAVETABLE_SIZE };
        let available = harmonics.len().min(size / 2 - 1).min(512);
        let mut harmonic_limits = Vec::new();
        let mut levels = Vec::new();
        for &wanted in &MIP_LIMITS {
            let limit = wanted.min(available.max(1));
            if harmonic_limits.last() == Some(&limit) {
                continue;
            }
            let mut table = vec![0.0f32; size];
            for k in 1..=limit {
                let amp = harmonics.get(k - 1).copied().unwrap_or(0.0);
                if amp == 0.0 || !amp.is_finite() {
                    continue;
                }
                let step = TAU * k as f32 / size as f32;
                for (n, slot) in table.iter_mut().enumerate() {
                    *slot += amp * (step * n as f32).sin();
                }
            }
            let peak = table.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            if peak > 1e-12 {
                for v in &mut table {
                    *v /= peak;
                }
            }
            harmonic_limits.push(limit);
            levels.push(table);
        }
        Self { size, levels, harmonic_limits }
    }

    /// Saw: harmonics 1/k on every harmonic.
    pub fn saw() -> Self {
        let h: Vec<f32> = (1..=256).map(|k| 1.0 / k as f32).collect();
        Self::from_harmonics(&h)
    }

    /// Square: odd harmonics 1/k.
    pub fn square() -> Self {
        let h: Vec<f32> = (1..=256).map(|k| if k % 2 == 1 { 1.0 / k as f32 } else { 0.0 }).collect();
        Self::from_harmonics(&h)
    }

    /// Triangle: odd harmonics 1/k² with alternating sign.
    pub fn triangle() -> Self {
        let h: Vec<f32> = (1..=256)
            .map(|k| {
                if k % 2 == 1 {
                    let sign = if ((k - 1) / 2) % 2 == 0 { 1.0 } else { -1.0 };
                    sign / (k * k) as f32
                } else {
                    0.0
                }
            })
            .collect();
        Self::from_harmonics(&h)
    }

    /// Pure sine table (all mip levels identical).
    pub fn sine() -> Self {
        Self::from_harmonics(&[1.0])
    }

    /// Build from a closure returning the waveform value at phase `p` in `[0, 1)`, then remove
    /// aliasing by keeping only the harmonics that fit under Nyquist for the chosen mip levels.
    /// The closure is sampled at the table size; DC is removed and the table is normalized.
    pub fn from_fn(mut f: impl FnMut(f32) -> f32) -> Self {
        let size = WAVETABLE_SIZE;
        let mut raw: Vec<f32> = (0..size).map(|n| f(n as f32 / size as f32)).collect();
        let mean = raw.iter().sum::<f32>() / size as f32;
        for v in &mut raw {
            *v -= mean;
        }
        // Naive DFT to recover harmonic amplitudes up to size/2 - 1.
        let max_h = (size / 2 - 1).min(256);
        let mut harmonics = vec![0.0f32; max_h];
        for (k, h) in harmonics.iter_mut().enumerate() {
            let kf = (k + 1) as f32;
            let mut re = 0.0f32;
            let mut im = 0.0f32;
            for (n, v) in raw.iter().enumerate() {
                let ang = TAU * kf * n as f32 / size as f32;
                re += v * ang.cos();
                im += v * ang.sin();
            }
            *h = (2.0 / size as f32) * re.hypot(im);
        }
        Self::from_harmonics_sized(&harmonics, size)
    }

    pub fn size(&self) -> usize {
        self.size
    }

    pub fn levels(&self) -> usize {
        self.levels.len()
    }

    fn level_index(&self, max_harmonics: usize) -> usize {
        for (i, &limit) in self.harmonic_limits.iter().enumerate() {
            if limit <= max_harmonics.max(1) {
                return i;
            }
        }
        self.levels.len() - 1
    }

    #[inline]
    fn sample(&self, level: usize, phase: f64) -> f32 {
        let table = &self.levels[level];
        let size = self.size;
        let pos = phase.rem_euclid(1.0) * size as f64;
        let i0 = pos as usize % size;
        let i1 = (i0 + 1) % size;
        let frac = (pos - pos.floor()) as f32;
        let a = table[i0];
        a + (table[i1] - a) * frac
    }
}

/// Morphing wavetable oscillator: blends table A and table B (0 = A, 1 = B), choosing a
/// band-limited mip level for the current frequency.
#[derive(Clone, Debug)]
pub struct WavetableOsc {
    sample_rate: f32,
    frequency: f32,
    phase: f64,
    table_a: WaveTable,
    table_b: WaveTable,
    morph: f32,
}

impl WavetableOsc {
    /// Build from two harmonic tables. Common pairs: `WaveTable::sine()` → `WaveTable::saw()`.
    pub fn new(sample_rate: f32, table_a: WaveTable, table_b: WaveTable) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        Self { sample_rate: fs, frequency: 440.0, phase: 0.0, table_a, table_b, morph: 0.0 }
    }

    /// Convenience: morph between two classic waveforms.
    pub fn preset(sample_rate: f32, from: Waveform, to: Waveform) -> Self {
        Self::new(sample_rate, wave_table(from), wave_table(to))
    }

    pub fn set_frequency(&mut self, hz: f32) {
        self.frequency = clamp(hz, 0.0, 0.49 * self.sample_rate);
    }

    pub fn frequency(&self) -> f32 {
        self.frequency
    }

    /// Morph position 0..1.
    pub fn set_morph(&mut self, morph: f32) {
        self.morph = clamp(morph, 0.0, 1.0);
    }

    pub fn morph(&self) -> f32 {
        self.morph
    }

    pub fn reset(&mut self) {
        self.phase = 0.0;
    }

    #[inline]
    pub fn next(&mut self) -> f32 {
        let max_h =
            if self.frequency > 0.0 { (0.45 * self.sample_rate / self.frequency).floor() as usize } else { 256 };
        let la = self.table_a.level_index(max_h);
        let lb = self.table_b.level_index(max_h);
        let a = self.table_a.sample(la, self.phase);
        let b = self.table_b.sample(lb, self.phase);
        let out = a + (b - a) * self.morph;
        let dt = (self.frequency / self.sample_rate) as f64;
        self.phase += dt;
        if self.phase >= 1.0 {
            self.phase -= self.phase.floor();
        }
        flush(out)
    }
}

fn wave_table(waveform: Waveform) -> WaveTable {
    match waveform {
        Waveform::Sine => WaveTable::sine(),
        Waveform::Saw => WaveTable::saw(),
        Waveform::Square => WaveTable::square(),
        Waveform::Triangle => WaveTable::triangle(),
    }
}

/// One voice of a [`Supersaw`].
#[derive(Clone, Copy, Debug)]
struct UnisonVoice {
    phase: f64,
    detune_cents: f32,
    pan: f32,
}

/// Unison / supersaw helper: `voices` detuned copies with PolyBLEP band-limiting, equal-power
/// stereo spread and per-voice deterministic start phases. Allocation happens at construction only.
#[derive(Clone, Debug)]
pub struct Supersaw {
    sample_rate: f32,
    voices: Vec<UnisonVoice>,
    detune_cents: f32,
    stereo_width: f32,
    gain: f32,
    waveform: Waveform,
    pulse_width: f32,
}

/// Alias for [`Supersaw`].
pub type Unison = Supersaw;

impl Supersaw {
    /// `voices` is clamped to 1..=16; default detune ±12 cents, full width, gain 0.8.
    pub fn new(sample_rate: f32, voices: usize) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        let n = voices.clamp(1, 16);
        let mut s = Self {
            sample_rate: fs,
            voices: Vec::with_capacity(n),
            detune_cents: 12.0,
            stereo_width: 1.0,
            gain: 0.8,
            waveform: Waveform::Saw,
            pulse_width: 0.5,
        };
        s.rebuild_voices(n);
        s
    }

    fn rebuild_voices(&mut self, count: usize) {
        let n = count.clamp(1, 16);
        self.voices.clear();
        for i in 0..n {
            let t = if n == 1 { 0.0 } else { (i as f32 / (n - 1) as f32) * 2.0 - 1.0 };
            self.voices.push(UnisonVoice {
                phase: (i as f64 + 0.5) / n as f64 * 0.7,
                detune_cents: t * self.detune_cents,
                pan: t * self.stereo_width,
            });
        }
    }

    pub fn set_detune_cents(&mut self, cents: f32) {
        self.detune_cents = clamp(cents, 0.0, 100.0);
        let n = self.voices.len();
        for (i, v) in self.voices.iter_mut().enumerate() {
            let t = if n <= 1 { 0.0 } else { (i as f32 / (n - 1) as f32) * 2.0 - 1.0 };
            v.detune_cents = t * self.detune_cents;
        }
    }

    pub fn set_stereo_width(&mut self, width: f32) {
        self.stereo_width = clamp(width, 0.0, 1.0);
        let n = self.voices.len();
        for (i, v) in self.voices.iter_mut().enumerate() {
            let t = if n <= 1 { 0.0 } else { (i as f32 / (n - 1) as f32) * 2.0 - 1.0 };
            v.pan = t * self.stereo_width;
        }
    }

    pub fn set_gain(&mut self, gain: f32) {
        self.gain = clamp(gain, 0.0, 4.0);
    }

    pub fn set_waveform(&mut self, waveform: Waveform) {
        self.waveform = waveform;
    }

    pub fn voice_count(&self) -> usize {
        self.voices.len()
    }

    pub fn set_pulse_width(&mut self, width: f32) {
        self.pulse_width = clamp(width, 0.02, 0.98);
    }

    pub fn reset(&mut self) {
        let n = self.voices.len().max(1);
        for (i, v) in self.voices.iter_mut().enumerate() {
            v.phase = (i as f64 + 0.5) / n as f64 * 0.7;
        }
    }

    /// Process one stereo frame for base frequency `freq_hz`.
    pub fn process(&mut self, freq_hz: f32) -> (f32, f32) {
        let base = clamp(freq_hz, 0.0, 0.45 * self.sample_rate);
        let n = self.voices.len().max(1) as f32;
        let norm = self.gain / n.sqrt();
        let (mut l, mut r) = (0.0f32, 0.0f32);
        for v in &mut self.voices {
            let f = clamp(base * 2.0f32.powf(v.detune_cents / 1200.0), 0.0, 0.49 * self.sample_rate);
            let dt = (f / self.sample_rate) as f64;
            let s = wave_value(self.waveform, v.phase, dt, self.pulse_width);
            v.phase += dt;
            if v.phase >= 1.0 {
                v.phase -= v.phase.floor();
            }
            let (gl, gr) = crate::math::equal_power_pan(v.pan);
            l += (s as f32) * gl;
            r += (s as f32) * gr;
        }
        (flush(l * norm), flush(r * norm))
    }
}

/// LFO shapes. `SampleHold` steps to a new random value once per cycle; `SmoothRandom`
/// interpolates between held values with a one-pole smoother.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LfoShape {
    #[default]
    Sine,
    Triangle,
    Saw,
    Square,
    SampleHold,
    SmoothRandom,
}

impl LfoShape {
    pub const ALL: [LfoShape; 6] = [
        LfoShape::Sine,
        LfoShape::Triangle,
        LfoShape::Saw,
        LfoShape::Square,
        LfoShape::SampleHold,
        LfoShape::SmoothRandom,
    ];
}

/// Low-frequency oscillator returning bipolar values in `[-1, 1]`.
#[derive(Clone, Debug)]
pub struct Lfo {
    sample_rate: f32,
    rate_hz: f32,
    phase: f64,
    shape: LfoShape,
    rng: Rng,
    seed: u64,
    held: f32,
    smooth: f32,
    smooth_coeff: f32,
}

impl Lfo {
    pub fn new(sample_rate: f32, rate_hz: f32, shape: LfoShape, seed: u64) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        let mut rng = Rng::new(seed ^ 0xa5a5_5a5a_1234_5678);
        let held = rng.next_bipolar();
        Self {
            sample_rate: fs,
            rate_hz: clamp(rate_hz, 0.0, 100.0),
            phase: 0.0,
            shape,
            rng,
            seed,
            held,
            smooth: held,
            smooth_coeff: 1.0 - (-1.0 / (0.02 * fs)).exp(),
        }
    }

    pub fn set_rate(&mut self, rate_hz: f32) {
        self.rate_hz = clamp(rate_hz, 0.0, 100.0);
    }

    pub fn rate(&self) -> f32 {
        self.rate_hz
    }

    pub fn set_shape(&mut self, shape: LfoShape) {
        self.shape = shape;
    }

    pub fn shape(&self) -> LfoShape {
        self.shape
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        if sample_rate.is_finite() && sample_rate > 1.0 {
            self.sample_rate = sample_rate;
            self.smooth_coeff = 1.0 - (-1.0 / (0.02 * sample_rate)).exp();
        }
    }

    pub fn reset(&mut self) {
        self.phase = 0.0;
        self.rng = Rng::new(self.seed ^ 0xa5a5_5a5a_1234_5678);
        self.held = self.rng.next_bipolar();
        self.smooth = self.held;
    }

    /// Advance one sample (sample-rate aware) and return the bipolar value.
    #[inline]
    pub fn next(&mut self) -> f32 {
        let dt = (self.rate_hz / self.sample_rate) as f64;
        self.phase += dt;
        let wrapped = self.phase >= 1.0;
        if wrapped {
            self.phase -= self.phase.floor();
            if matches!(self.shape, LfoShape::SampleHold | LfoShape::SmoothRandom) {
                self.held = self.rng.next_bipolar();
            }
        }
        let p = self.phase as f32;
        let value = match self.shape {
            LfoShape::Sine => (TAU * p).sin(),
            LfoShape::Triangle => {
                if p < 0.25 {
                    4.0 * p
                } else if p < 0.75 {
                    2.0 - 4.0 * p
                } else {
                    4.0 * p - 4.0
                }
            }
            LfoShape::Saw => 2.0 * p - 1.0,
            LfoShape::Square => {
                if p < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            LfoShape::SampleHold => self.held,
            LfoShape::SmoothRandom => {
                self.smooth += (self.held - self.smooth) * self.smooth_coeff;
                flush(self.smooth)
            }
        };
        flush(value)
    }

    /// Advance one sample and map the bipolar value to `[lo, hi]`.
    #[inline]
    pub fn next_mapped(&mut self, lo: f32, hi: f32) -> f32 {
        let v = self.next();
        lo + (hi - lo) * (v * 0.5 + 0.5)
    }
}

/// Musical note divisions expressed in quarter-note beats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteDivision {
    Whole,
    Half,
    Quarter,
    Eighth,
    Sixteenth,
    ThirtySecond,
    /// Dotted quarter (1.5 beats).
    DottedQuarter,
    /// Dotted eighth (0.75 beats).
    DottedEighth,
    /// Quarter-note triplet (2/3 beat).
    QuarterTriplet,
    /// Eighth-note triplet (1/3 beat).
    EighthTriplet,
}

impl NoteDivision {
    /// Length in quarter-note beats.
    pub fn beats(self) -> f32 {
        match self {
            NoteDivision::Whole => 4.0,
            NoteDivision::Half => 2.0,
            NoteDivision::Quarter => 1.0,
            NoteDivision::Eighth => 0.5,
            NoteDivision::Sixteenth => 0.25,
            NoteDivision::ThirtySecond => 0.125,
            NoteDivision::DottedQuarter => 1.5,
            NoteDivision::DottedEighth => 0.75,
            NoteDivision::QuarterTriplet => 2.0 / 3.0,
            NoteDivision::EighthTriplet => 1.0 / 3.0,
        }
    }
}

/// Tempo/beat-sync helper. All methods are pure arithmetic and sample-rate aware.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TempoSync {
    bpm: f32,
}

impl TempoSync {
    pub fn new(bpm: f32) -> Self {
        Self { bpm: clamp(bpm, 1.0, 1000.0) }
    }

    pub fn bpm(&self) -> f32 {
        self.bpm
    }

    pub fn set_bpm(&mut self, bpm: f32) {
        self.bpm = clamp(bpm, 1.0, 1000.0);
    }

    pub fn seconds_per_beat(&self) -> f32 {
        60.0 / self.bpm
    }

    pub fn seconds_for_beats(&self, beats: f32) -> f32 {
        beats.max(0.0) * self.seconds_per_beat()
    }

    pub fn ms_for_beats(&self, beats: f32) -> f32 {
        self.seconds_for_beats(beats) * 1000.0
    }

    /// Cycles per second of a periodic modulation whose period is `beats` quarter notes.
    pub fn rate_hz_for_beats(&self, beats: f32) -> f32 {
        if beats <= 0.0 { 0.0 } else { self.bpm / (60.0 * beats) }
    }

    /// LFO frequency for a note division.
    pub fn lfo_hz(&self, division: NoteDivision) -> f32 {
        self.rate_hz_for_beats(division.beats())
    }

    /// Delay time in milliseconds for a note division.
    pub fn delay_ms(&self, division: NoteDivision) -> f32 {
        self.ms_for_beats(division.beats())
    }

    pub fn samples_for_beats(&self, beats: f32, sample_rate: f32) -> usize {
        let s = self.seconds_for_beats(beats) * sample_rate.max(0.0);
        if s.is_finite() && s > 0.0 { s.round() as usize } else { 0 }
    }

    pub fn beats_for_seconds(&self, seconds: f32) -> f32 {
        seconds / self.seconds_per_beat()
    }
}

/// Free function: seconds for `beats` quarter notes at `bpm`.
pub fn beats_to_seconds(bpm: f32, beats: f32) -> f32 {
    TempoSync::new(bpm).seconds_for_beats(beats)
}

/// Free function: LFO/period rate in Hz for a cycle of `beats` quarter notes at `bpm`.
pub fn beats_to_hz(bpm: f32, beats: f32) -> f32 {
    TempoSync::new(bpm).rate_hz_for_beats(beats)
}

/// Free function: delay in milliseconds for `beats` quarter notes at `bpm`.
pub fn beats_to_ms(bpm: f32, beats: f32) -> f32 {
    TempoSync::new(bpm).ms_for_beats(beats)
}

/// Free function: delay in samples (rounded) for `beats` at `bpm`.
pub fn beats_to_samples(bpm: f32, beats: f32, sample_rate: f32) -> usize {
    TempoSync::new(bpm).samples_for_beats(beats, sample_rate)
}

/// ADSR segment shape.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AdsrCurve {
    /// One-pole exponential segments (musical, load/empty like a capacitor).
    #[default]
    Exponential,
    /// Constant-rate linear segments.
    Linear,
}

/// ADSR parameters: times in seconds, sustain level 0..1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AdsrParams {
    pub attack_s: f32,
    pub decay_s: f32,
    pub sustain: f32,
    pub release_s: f32,
    pub curve: AdsrCurve,
}

impl Default for AdsrParams {
    fn default() -> Self {
        Self { attack_s: 0.01, decay_s: 0.2, sustain: 0.7, release_s: 0.3, curve: AdsrCurve::Exponential }
    }
}

impl AdsrParams {
    pub fn new(attack_s: f32, decay_s: f32, sustain: f32, release_s: f32) -> Self {
        Self {
            attack_s: attack_s.max(0.0),
            decay_s: decay_s.max(0.0),
            sustain: clamp(sustain, 0.0, 1.0),
            release_s: release_s.max(0.0),
            curve: AdsrCurve::Exponential,
        }
    }

    pub fn linear(mut self) -> Self {
        self.curve = AdsrCurve::Linear;
        self
    }

    pub fn exponential(mut self) -> Self {
        self.curve = AdsrCurve::Exponential;
        self
    }
}

/// ADSR stage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AdsrStage {
    #[default]
    Idle,
    Attack,
    Decay,
    Sustain,
    Release,
}

/// Click-free ADSR envelope with exponential or linear segments.
///
/// Retriggering starts attack from the current level; releasing starts from the current level.
/// Exponential attack aims at 1.2 and stops at 1.0 (finite attack time); decay/release use a
/// 60 dB time constant and snap to the target. Zero allocation, NaN-safe.
#[derive(Clone, Copy, Debug)]
pub struct Adsr {
    sample_rate: f32,
    params: AdsrParams,
    stage: AdsrStage,
    level: f32,
    release_step: f32,
    release_coeff: f32,
}

impl Adsr {
    pub fn new(sample_rate: f32, params: AdsrParams) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        let clean = AdsrParams {
            attack_s: params.attack_s.max(0.0),
            decay_s: params.decay_s.max(0.0),
            sustain: clamp(params.sustain, 0.0, 1.0),
            release_s: params.release_s.max(0.0),
            curve: params.curve,
        };
        Self {
            sample_rate: fs,
            params: clean,
            stage: AdsrStage::Idle,
            level: 0.0,
            release_step: 0.0,
            release_coeff: 0.0,
        }
    }

    pub fn set_params(&mut self, params: AdsrParams) {
        self.params = AdsrParams {
            attack_s: params.attack_s.max(0.0),
            decay_s: params.decay_s.max(0.0),
            sustain: clamp(params.sustain, 0.0, 1.0),
            release_s: params.release_s.max(0.0),
            curve: params.curve,
        };
    }

    pub fn params(&self) -> AdsrParams {
        self.params
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn stage(&self) -> AdsrStage {
        self.stage
    }

    pub fn level(&self) -> f32 {
        self.level
    }

    pub fn is_active(&self) -> bool {
        self.stage != AdsrStage::Idle
    }

    pub fn is_releasing(&self) -> bool {
        self.stage == AdsrStage::Release
    }

    /// Gate on / note on. Starts attack from the current level (no click).
    pub fn gate_on(&mut self) {
        self.stage = AdsrStage::Attack;
    }

    /// Alias of [`Adsr::gate_on`].
    pub fn note_on(&mut self) {
        self.gate_on();
    }

    /// Gate off / note off. Starts release from the current level.
    pub fn gate_off(&mut self) {
        if self.stage == AdsrStage::Idle || self.stage == AdsrStage::Release {
            return;
        }
        self.start_release();
    }

    /// Alias of [`Adsr::gate_off`].
    pub fn note_off(&mut self) {
        self.gate_off();
    }

    fn start_release(&mut self) {
        let fs = self.sample_rate;
        let rel_s = self.params.release_s.max(1e-5);
        self.release_step = self.level / (rel_s * fs).max(1.0);
        // 60 dB decay: one-pole coefficient reaching ~1e-3 in release_s.
        self.release_coeff = if self.params.release_s <= 0.0 { 1.0 } else { 1.0 - (-6.907_755 / (rel_s * fs)).exp() };
        self.stage = AdsrStage::Release;
    }

    pub fn reset(&mut self) {
        self.stage = AdsrStage::Idle;
        self.level = 0.0;
    }

    /// Jump to silence immediately (alias of `reset`; use only when no audio is sounding).
    pub fn silence(&mut self) {
        self.reset();
    }

    /// Advance one sample and return the envelope level in `[0, 1]`.
    pub fn next(&mut self) -> f32 {
        let fs = self.sample_rate;
        let p = self.params;
        match self.stage {
            AdsrStage::Idle => {
                self.level = 0.0;
            }
            AdsrStage::Attack => {
                if p.attack_s <= 0.0 {
                    self.level = 1.0;
                } else if p.curve == AdsrCurve::Linear {
                    let step = 1.0 / (p.attack_s * fs).max(1.0);
                    self.level = (self.level + step).min(1.0);
                } else {
                    // Aim at 1.2; reaches 1.0 in attack_s.
                    let coeff = 1.0 - (-1.791_759 / (p.attack_s * fs).max(1.0)).exp();
                    self.level += (1.2 - self.level) * coeff;
                }
                if self.level >= 1.0 {
                    self.level = 1.0;
                    self.stage = if p.sustain >= 1.0 { AdsrStage::Sustain } else { AdsrStage::Decay };
                }
            }
            AdsrStage::Decay => {
                if p.decay_s <= 0.0 {
                    self.level = p.sustain;
                } else if p.curve == AdsrCurve::Linear {
                    let step = (1.0 - p.sustain) / (p.decay_s * fs).max(1.0);
                    self.level -= step;
                } else {
                    let coeff = 1.0 - (-6.907_755 / (p.decay_s * fs).max(1.0)).exp();
                    self.level += (p.sustain - self.level) * coeff;
                }
                if self.level <= p.sustain + 1e-4 {
                    self.level = p.sustain;
                    self.stage = if p.sustain <= 1e-5 { AdsrStage::Idle } else { AdsrStage::Sustain };
                    if self.stage == AdsrStage::Idle {
                        self.level = 0.0;
                    }
                }
            }
            AdsrStage::Sustain => {
                self.level = p.sustain;
                if p.sustain <= 1e-5 {
                    self.level = 0.0;
                    self.stage = AdsrStage::Idle;
                }
            }
            AdsrStage::Release => {
                if p.curve == AdsrCurve::Linear {
                    self.level = (self.level - self.release_step).max(0.0);
                } else {
                    self.level -= self.level * self.release_coeff;
                }
                if self.level < 1e-5 {
                    self.level = 0.0;
                    self.stage = AdsrStage::Idle;
                }
            }
        }
        self.level = self.level.clamp(0.0, 1.0);
        flush(self.level)
    }
}

/// Slew limiter / ramp follower: moves toward the input at a bounded rate.
/// `rise_ms` is the time to travel 0→1 upward, `fall_ms` 1→0 downward.
#[derive(Clone, Copy, Debug)]
pub struct SlewLimiter {
    sample_rate: f32,
    rise_ms: f32,
    fall_ms: f32,
    value: f32,
}

/// Alias for [`SlewLimiter`] (ramp follower).
pub type RampFollower = SlewLimiter;

impl SlewLimiter {
    pub fn new(sample_rate: f32, rise_ms: f32, fall_ms: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        Self { sample_rate: fs, rise_ms: rise_ms.max(0.0), fall_ms: fall_ms.max(0.0), value: 0.0 }
    }

    pub fn set(&mut self, rise_ms: f32, fall_ms: f32) {
        self.rise_ms = rise_ms.max(0.0);
        self.fall_ms = fall_ms.max(0.0);
    }

    pub fn reset(&mut self, value: f32) {
        self.value = sanitize(value);
    }

    pub fn value(&self) -> f32 {
        self.value
    }

    /// Advance toward `target` by at most one rate-limited step.
    #[inline]
    pub fn process(&mut self, target: f32) -> f32 {
        let target = sanitize(target);
        let fs = self.sample_rate;
        let rise_step = if self.rise_ms <= 0.0 { f32::INFINITY } else { 1.0 / (self.rise_ms * 0.001 * fs).max(1.0) };
        let fall_step = if self.fall_ms <= 0.0 { f32::INFINITY } else { 1.0 / (self.fall_ms * 0.001 * fs).max(1.0) };
        let diff = target - self.value;
        if diff > 0.0 {
            self.value += diff.min(rise_step);
        } else {
            self.value -= (-diff).min(fall_step);
        }
        flush(self.value)
    }

    /// Map an arbitrary range input: rate is `range_per_second` (units/s) with separate rise/fall.
    pub fn process_scaled(&mut self, target: f32, rise_per_s: f32, fall_per_s: f32) -> f32 {
        let target = sanitize(target);
        let dt = 1.0 / self.sample_rate;
        let diff = target - self.value;
        if diff > 0.0 {
            self.value += diff.min(rise_per_s.max(0.0) * dt);
        } else {
            self.value -= (-diff).min(fall_per_s.max(0.0) * dt);
        }
        flush(self.value)
    }
}

/// Portamento / pitch glide: one-pole exponential glide in log-frequency (semitone) space.
#[derive(Clone, Copy, Debug)]
pub struct Glide {
    sample_rate: f32,
    time_ms: f32,
    current_note: f64,
    target_note: f64,
    coeff: f64,
}

impl Glide {
    /// `glide_ms` is the 63 % time constant. `initial_hz` sets the starting frequency.
    pub fn new(sample_rate: f32, glide_ms: f32, initial_hz: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        let note = if initial_hz.is_finite() && initial_hz > 0.0 {
            69.0 + 12.0 * (initial_hz as f64 / 440.0).log2()
        } else {
            69.0
        };
        let mut g =
            Self { sample_rate: fs, time_ms: glide_ms.max(0.0), current_note: note, target_note: note, coeff: 0.0 };
        g.update_coeff();
        g
    }

    fn update_coeff(&mut self) {
        let samples = (self.time_ms * 0.001 * self.sample_rate).max(1.0);
        self.coeff = if self.time_ms <= 0.0 { 1.0 } else { 1.0 - (-1.0 / samples as f64).exp() };
    }

    pub fn set_time_ms(&mut self, ms: f32) {
        self.time_ms = ms.max(0.0);
        self.update_coeff();
    }

    /// Target frequency in Hz (clamped to positive).
    pub fn set_target_hz(&mut self, hz: f32) {
        if hz.is_finite() && hz > 0.0 {
            self.target_note = 69.0 + 12.0 * (hz as f64 / 440.0).log2();
        }
    }

    /// Target MIDI note (fractional).
    pub fn set_target_note(&mut self, note: f32) {
        if note.is_finite() {
            self.target_note = note as f64;
        }
    }

    /// Jump immediately to a frequency (useful on note-on when glide is off).
    pub fn jump_hz(&mut self, hz: f32) {
        if hz.is_finite() && hz > 0.0 {
            let n = 69.0 + 12.0 * (hz as f64 / 440.0).log2();
            self.current_note = n;
            self.target_note = n;
        }
    }

    pub fn current_hz(&self) -> f32 {
        (440.0 * 2.0f64.powf((self.current_note - 69.0) / 12.0)) as f32
    }

    pub fn target_hz(&self) -> f32 {
        (440.0 * 2.0f64.powf((self.target_note - 69.0) / 12.0)) as f32
    }

    pub fn is_settled(&self) -> bool {
        (self.target_note - self.current_note).abs() < 1e-5
    }

    pub fn reset(&mut self, hz: f32) {
        self.jump_hz(hz);
    }

    /// Advance one sample and return the current glided frequency in Hz.
    #[inline]
    pub fn next(&mut self) -> f32 {
        self.current_note += (self.target_note - self.current_note) * self.coeff;
        if (self.target_note - self.current_note).abs() < 1e-9 {
            self.current_note = self.target_note;
        }
        flush((440.0 * 2.0f64.powf((self.current_note - 69.0) / 12.0)) as f32)
    }

    /// Advance one sample and return the frequency ratio relative to the target (for unison detune).
    pub fn next_hz(&mut self) -> f32 {
        self.next()
    }
}

/// Pitch bend with a configurable range and click-free smoothing, output in semitones or ratio.
#[derive(Clone, Copy, Debug)]
pub struct PitchBend {
    range_semitones: f32,
    smoother: Smoother,
}

impl PitchBend {
    /// `range_semitones`: bend at +1 = +range. Smoothing time 5 ms.
    pub fn new(sample_rate: f32, range_semitones: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        Self {
            range_semitones: clamp(range_semitones, 0.0, 48.0),
            smoother: Smoother::new(fs, 5.0, 0.0, SmoothMode::OnePole),
        }
    }

    pub fn set_range(&mut self, semitones: f32) {
        self.range_semitones = clamp(semitones, 0.0, 48.0);
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.smoother.set_sample_rate(sample_rate);
    }

    /// Set normalized bend -1..+1 (e.g. MIDI pitch wheel).
    pub fn set_bend(&mut self, bend: f32) {
        self.smoother.set_target(clamp(bend, -1.0, 1.0) * self.range_semitones);
    }

    /// Set the target bend directly in semitones.
    pub fn set_semitones(&mut self, semitones: f32) {
        self.smoother.set_target(clamp(semitones, -self.range_semitones, self.range_semitones));
    }

    pub fn jump_semitones(&mut self, semitones: f32) {
        let s = clamp(semitones, -self.range_semitones, self.range_semitones);
        self.smoother.jump(s);
    }

    /// Advance and return the smoothed bend in semitones.
    #[inline]
    pub fn next_semitones(&mut self) -> f32 {
        self.smoother.next_value()
    }

    /// Advance and return the frequency ratio (`2^(semitones/12)`).
    #[inline]
    pub fn next_ratio(&mut self) -> f32 {
        let s = self.smoother.next_value();
        2.0f32.powf(s / 12.0)
    }

    /// Return the current smoothed bend in semitones without advancing.
    pub fn semitones(&self) -> f32 {
        self.smoother.value()
    }

    /// Apply the current smoothed bend to `freq_hz` without advancing.
    pub fn apply(&self, freq_hz: f32) -> f32 {
        freq_hz * 2.0f32.powf(self.smoother.value() / 12.0)
    }

    pub fn reset(&mut self) {
        self.smoother.jump(0.0);
    }
}

/// Convenience: frequency in Hz for a MIDI note with optional pitch bend (semitones).
pub fn note_with_bend(note: f32, bend_semitones: f32) -> f32 {
    note_to_hz(note + if bend_semitones.is_finite() { bend_semitones } else { 0.0 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    fn rms(buf: &[f32]) -> f32 {
        (buf.iter().map(|x| (*x as f64) * (*x as f64)).sum::<f64>() / buf.len().max(1) as f64).sqrt() as f32
    }

    fn dominant_crossing(buf: &[f32], fs: f32) -> f32 {
        let mut crossings = Vec::new();
        for i in 1..buf.len() {
            let a = buf[i - 1];
            let b = buf[i];
            if a <= 0.0 && b > 0.0 {
                crossings.push(i as f32 - 1.0 + (-a) / (b - a));
            }
        }
        if crossings.len() < 3 {
            return 0.0;
        }
        (crossings.len() - 1) as f32 * fs / (crossings[crossings.len() - 1] - crossings[0])
    }

    fn dft_mag(buf: &[f32], freq: f32, fs: f32) -> f32 {
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (i, &x) in buf.iter().enumerate() {
            let ang = std::f64::consts::TAU * freq as f64 * i as f64 / fs as f64;
            re += x as f64 * ang.cos();
            im += x as f64 * ang.sin();
        }
        (2.0 * re.hypot(im) / buf.len() as f64) as f32
    }

    #[test]
    fn oscillator_waveforms_have_expected_shape_and_no_dc() {
        let fs = 48_000.0f32;
        for wave in Waveform::ALL {
            let mut osc = Oscillator::new_with(fs, wave, 200.0);
            let mut buf = Vec::new();
            for i in 0..24_000 {
                let y = osc.next();
                assert!(y.is_finite());
                if i >= 2400 {
                    buf.push(y);
                }
            }
            let mean = buf.iter().sum::<f32>() / buf.len() as f32;
            assert!(mean.abs() < 0.03, "{wave:?} mean {mean}");
            let f = dominant_crossing(&buf, fs);
            assert!((f - 200.0).abs() < 2.0, "{wave:?} pitch {f}");
            let r = rms(&buf);
            match wave {
                Waveform::Sine => assert!((r - 0.707).abs() < 0.03, "sine rms {r}"),
                Waveform::Saw => assert!((r - 0.577).abs() < 0.06, "saw rms {r}"),
                Waveform::Square => assert!((r - 1.0).abs() < 0.06, "square rms {r}"),
                Waveform::Triangle => assert!((r - 0.577).abs() < 0.12, "triangle rms {r}"),
            }
            osc.reset();
            let first = osc.next();
            assert!(first.is_finite(), "{wave:?} reset first sample");
            if !matches!(wave, Waveform::Triangle) {
                assert!(first.abs() < 1e-6, "{wave:?} first {first}");
            }
        }
    }

    #[test]
    fn oscillator_handles_extreme_frequencies_and_phase() {
        let fs = 44_100.0f32;
        for wave in Waveform::ALL {
            let mut osc = Oscillator::new_with(fs, wave, 1000.0);
            let mut peak = 0.0f32;
            for i in 0..20_000 {
                let f = match i % 4 {
                    0 => 0.0,
                    1 => 22_000.0,
                    2 => 1e9,
                    _ => 20.0,
                };
                let y = osc.next_at(f);
                assert!(y.is_finite());
                peak = peak.max(y.abs());
            }
            assert!(peak < 3.0, "{wave:?} peak {peak}");
            osc.set_frequency(f32::NAN);
            assert!(osc.next().is_finite());
            osc.set_phase(0.25);
            assert!((osc.phase() - 0.25).abs() < 1e-5);
        }
    }

    /// Sum of squared DFT magnitudes at probe frequencies away from the harmonics of `f0`.
    fn alias_energy(buf: &[f32], fs: f32, f0: f32) -> f32 {
        let bin = fs / buf.len() as f32;
        let mut total = 0.0f32;
        for i in 0..160 {
            let f = 90.0 + i as f32 * 43.0;
            if f >= 0.48 * fs {
                break;
            }
            let harmonic = (f / f0).round();
            let nearest = (harmonic * f0 - f).abs();
            if harmonic >= 1.0 && nearest > 2.0 * bin + 20.0 {
                let m = dft_mag(buf, f, fs);
                total += m * m;
            }
        }
        total
    }

    #[test]
    fn saw_and_square_blep_reduce_aliasing() {
        let fs = 48_000.0f32;
        let f0 = 2741.0f32;
        let n = 8192;
        // Reference: naive saw at the same frequency.
        let mut naive = Vec::with_capacity(n);
        let mut phase = 0.0f64;
        for _ in 0..n {
            naive.push((2.0 * phase - 1.0) as f32);
            phase = (phase + f0 as f64 / fs as f64).rem_euclid(1.0);
        }
        let mut osc = Oscillator::new_with(fs, Waveform::Saw, f0);
        let mut blep = Vec::with_capacity(n);
        for _ in 0..n {
            blep.push(osc.next());
        }
        let naive_alias = alias_energy(&naive, fs, f0);
        let blep_alias = alias_energy(&blep, fs, f0);
        assert!(blep_alias < naive_alias * 0.25, "saw alias: naive {naive_alias}, blep {blep_alias}");

        let mut naive_sq = Vec::with_capacity(n);
        let mut phase = 0.0f64;
        for _ in 0..n {
            naive_sq.push(if phase < 0.5 { 1.0 } else { -1.0 });
            phase = (phase + f0 as f64 / fs as f64).rem_euclid(1.0);
        }
        let mut osc = Oscillator::new_with(fs, Waveform::Square, f0);
        let mut blep_sq = Vec::with_capacity(n);
        for _ in 0..n {
            blep_sq.push(osc.next());
        }
        let naive_alias = alias_energy(&naive_sq, fs, f0);
        let blep_alias = alias_energy(&blep_sq, fs, f0);
        assert!(blep_alias < naive_alias * 0.35, "square alias: naive {naive_alias}, blep {blep_alias}");
    }

    #[test]
    fn pulse_width_changes_square_spectrum() {
        let fs = 48_000.0f32;
        let mut a = Oscillator::new_with(fs, Waveform::Square, 500.0);
        a.set_pulse_width(0.5);
        let mut b = Oscillator::new_with(fs, Waveform::Square, 500.0);
        b.set_pulse_width(0.25);
        let mut buf_a = Vec::new();
        let mut buf_b = Vec::new();
        for _ in 0..16_384 {
            buf_a.push(a.next());
            buf_b.push(b.next());
        }
        let h2_a = dft_mag(&buf_a, 1000.0, fs);
        let h2_b = dft_mag(&buf_b, 1000.0, fs);
        assert!(h2_a < 0.05, "50% square has no even harmonics: {h2_a}");
        assert!(h2_b > 0.3, "25% pulse has second harmonic: {h2_b}");
    }

    #[test]
    fn triangle_is_bandlimited_and_accurate() {
        let fs = 48_000.0f32;
        let f0 = 1000.0f32;
        let mut osc = Oscillator::new_with(fs, Waveform::Triangle, f0);
        let mut buf = Vec::with_capacity(8192);
        for i in 0..8192 {
            let y = osc.next();
            if i >= 2048 {
                buf.push(y);
            }
        }
        let h1 = dft_mag(&buf, f0, fs);
        let h3 = dft_mag(&buf, 3.0 * f0, fs);
        let h5 = dft_mag(&buf, 5.0 * f0, fs);
        assert!((h1 - 0.81).abs() < 0.12, "tri fundamental {h1}"); // 8/pi^2
        // Triangle harmonics fall as 1/n^2: third ≈ 1/9 of fundamental.
        let ratio = h3 / h1;
        assert!((ratio - 1.0 / 9.0).abs() < 0.05, "tri h3/h1 {ratio}");
        assert!(h5 / h1 < 0.06, "tri h5/h1 {}", h5 / h1);
        // Zero crossings follow f0.
        let f = dominant_crossing(&buf, fs);
        assert!((f - f0).abs() < 15.0, "tri pitch {f}");
    }

    #[test]
    fn wavetable_morph_and_band_limiting() {
        let fs = 48_000.0f32;
        let mut wt = WavetableOsc::new(fs, WaveTable::sine(), WaveTable::saw());
        wt.set_frequency(500.0);
        wt.set_morph(0.0);
        let mut sine_buf = Vec::new();
        for _ in 0..8192 {
            sine_buf.push(wt.next());
        }
        wt.reset();
        wt.set_morph(1.0);
        let mut saw_buf = Vec::new();
        for _ in 0..8192 {
            saw_buf.push(wt.next());
        }
        let h2_sine = dft_mag(&sine_buf, 1000.0, fs);
        let h2_saw = dft_mag(&saw_buf, 1000.0, fs);
        assert!(h2_sine < 0.01, "morph 0 is a pure sine: h2={h2_sine}");
        assert!(h2_saw > 0.2, "morph 1 is saw-like: h2={h2_saw}");
        // Morph halfway sits between the extremes.
        wt.reset();
        wt.set_morph(0.5);
        let mut mid = Vec::new();
        for _ in 0..8192 {
            mid.push(wt.next());
        }
        let h2_mid = dft_mag(&mid, 1000.0, fs);
        assert!(h2_mid > h2_sine + 0.01 && h2_mid < h2_saw, "morph mid h2={h2_mid}");
        // High-frequency table uses a sparse mip level: output remains finite and bounded.
        wt.set_frequency(11_000.0);
        wt.set_morph(1.0);
        for _ in 0..2000 {
            let y = wt.next();
            assert!(y.is_finite() && y.abs() <= 1.01);
        }
        // Custom table from a closure matches a sine.
        let t = WaveTable::from_fn(|p| (TAU * p).sin());
        let mut o = WavetableOsc::new(fs, t.clone(), t);
        o.set_frequency(1000.0);
        for _ in 0..1000 {
            let y = o.next();
            assert!(y.is_finite());
        }
        assert!(WaveTable::saw().levels() >= 5);
        assert!(WaveTable::square().levels() >= 5);
        assert!(WaveTable::triangle().levels() >= 5);
        let _ = WaveTable::from_harmonics_sized(&[1.0, 0.5, 0.25], 512);
        let _ = PI;
    }

    #[test]
    fn supersaw_is_stereo_finite_and_tunable() {
        let fs = 48_000.0f32;
        let mut ss = Supersaw::new(fs, 7);
        ss.set_detune_cents(18.0);
        ss.set_stereo_width(0.9);
        let mut peak = 0.0f32;
        let mut diff = 0.0f32;
        for i in 0..48_000 {
            let (l, r) = ss.process(220.0);
            assert!(l.is_finite() && r.is_finite());
            peak = peak.max(l.abs()).max(r.abs());
            if i > 1000 {
                diff += (l - r).abs();
            }
        }
        assert!(peak > 0.1 && peak < 4.0, "supersaw peak {peak}");
        assert!(diff > 10.0, "supersaw stereo diff {diff}");
        ss.reset();
        let (l, r) = ss.process(220.0);
        assert!(l.is_finite() && r.is_finite());
        // One voice, zero detune and zero width -> deterministic mono saw.
        let mut one = Supersaw::new(fs, 1);
        one.set_detune_cents(0.0);
        one.set_stereo_width(0.0);
        one.set_gain(1.0);
        let mut buf = Vec::new();
        for _ in 0..4096 {
            let (l, r) = one.process(440.0);
            assert!((l - r).abs() < 1e-6);
            buf.push(l);
        }
        let f = dominant_crossing(&buf, fs);
        assert!((f - 440.0).abs() < 3.0, "unison 1 pitch {f}");
        assert_eq!(SS_VOICES, ss.voice_count());
        ss.set_waveform(Waveform::Sine);
        assert!(ss.process(100.0).0.is_finite());
        let _ = SS_VOICES;
    }
    const SS_VOICES: usize = 7;

    #[test]
    fn lfo_shapes_and_sample_hold() {
        let fs = 48_000.0f32;
        for shape in LfoShape::ALL {
            let mut lfo = Lfo::new(fs, 4.0, shape, 42);
            let mut saw_change = false;
            let mut prev = lfo.next();
            let mut peak = 0.0f32;
            let mut steps = 0;
            for _ in 0..fs as usize {
                let v = lfo.next();
                assert!(v.is_finite() && v.abs() <= 1.01, "{shape:?}: {v}");
                peak = peak.max(v.abs());
                if (v - prev).abs() > 0.001 {
                    steps += 1;
                }
                if shape == LfoShape::SampleHold && (v - prev).abs() > 0.001 {
                    saw_change = true;
                }
                prev = v;
            }
            assert!(peak > 0.2, "{shape:?} peak {peak}");
            if shape == LfoShape::SampleHold || shape == LfoShape::SmoothRandom {
                assert!(saw_change || steps > 0, "{shape:?} should move");
            }
        }
        // S&H is piecewise constant at 2 Hz.
        let mut sh = Lfo::new(fs, 2.0, LfoShape::SampleHold, 7);
        let mut values = Vec::new();
        for _ in 0..48_000 {
            values.push(sh.next());
        }
        let changes: Vec<usize> =
            values.windows(2).enumerate().filter(|(_, w)| (w[1] - w[0]).abs() > 1e-6).map(|(i, _)| i).collect();
        assert!(changes.len() >= 1 && changes.len() <= 3, "S&H changes {changes:?}");
        // Deterministic for the same seed.
        let mut a = Lfo::new(fs, 3.0, LfoShape::SmoothRandom, 9);
        let mut b = Lfo::new(fs, 3.0, LfoShape::SmoothRandom, 9);
        for _ in 0..1000 {
            assert_eq!(a.next(), b.next());
        }
        // Sine starts at 0, peaks near 1.
        let mut sine = Lfo::new(fs, 1.0, LfoShape::Sine, 1);
        let quarter = (fs * 0.25) as usize;
        for _ in 0..quarter {
            sine.next();
        }
        assert!((sine.next() - 1.0).abs() < 0.01);
        sine.set_rate(f32::NAN);
        assert!(sine.next().is_finite());
        sine.reset();
        assert!(sine.next().abs() < 0.01);
    }

    #[test]
    fn tempo_sync_math() {
        let t = TempoSync::new(120.0);
        assert!((t.seconds_per_beat() - 0.5).abs() < 1e-6);
        assert!((t.seconds_for_beats(4.0) - 2.0).abs() < 1e-6);
        assert!((t.rate_hz_for_beats(4.0) - 0.5).abs() < 1e-6);
        assert!((t.lfo_hz(NoteDivision::Quarter) - 2.0).abs() < 1e-6);
        assert!((t.lfo_hz(NoteDivision::Half) - 1.0).abs() < 1e-6);
        assert!((t.delay_ms(NoteDivision::Eighth) - 250.0).abs() < 1e-4);
        assert_eq!(t.samples_for_beats(1.0, 48_000.0), 24_000);
        assert!((t.beats_for_seconds(0.75) - 1.5).abs() < 1e-6);
        assert!((t.lfo_hz(NoteDivision::DottedQuarter) - 1.0 / 0.75).abs() < 1e-5);
        assert!((t.lfo_hz(NoteDivision::EighthTriplet) - 6.0).abs() < 1e-5);
        assert_eq!(beats_to_samples(120.0, 1.0, 44_100.0), 22_050);
        assert!((beats_to_hz(140.0, 0.5) - 140.0 / 30.0).abs() < 1e-4);
        assert!((beats_to_seconds(90.0, 2.0) - 4.0 / 3.0).abs() < 1e-5);
        assert!((beats_to_ms(120.0, 0.25) - 125.0).abs() < 1e-4);
        assert_eq!(TempoSync::new(f32::NAN).bpm(), 1.0);
    }

    #[test]
    fn adsr_exponential_is_click_free_and_reaches_stages() {
        let fs = 48_000.0f32;
        let params = AdsrParams::new(0.02, 0.08, 0.6, 0.1);
        let mut env = Adsr::new(fs, params);
        assert_eq!(env.stage(), AdsrStage::Idle);
        assert_eq!(env.next(), 0.0);
        env.gate_on();
        let mut prev = 0.0f32;
        let mut max_jump = 0.0f32;
        let mut peak = 0.0f32;
        for _ in 0..((fs * 0.3) as usize) {
            let v = env.next();
            assert!(v.is_finite() && (0.0..=1.0).contains(&v));
            max_jump = max_jump.max((v - prev).abs());
            prev = v;
            peak = peak.max(v);
        }
        assert!(peak > 0.85, "attack peak {peak}");
        assert!((env.level() - 0.6).abs() < 0.02, "sustain {}", env.level());
        assert_eq!(env.stage(), AdsrStage::Sustain);
        assert!(max_jump < 0.25, "click-free attack step {max_jump}");
        env.gate_off();
        assert_eq!(env.stage(), AdsrStage::Release);
        let mut last = env.level();
        for _ in 0..((fs * 0.30) as usize) {
            let v = env.next();
            assert!(v <= last + 1e-5);
            last = v;
        }
        assert_eq!(env.level(), 0.0);
        assert_eq!(env.stage(), AdsrStage::Idle);
        assert_eq!(env.next(), 0.0);
        // Retrigger during release: starts from current level, no jump.
        env.reset();
        env.gate_on();
        for _ in 0..((fs * 0.02) as usize) {
            env.next();
        }
        env.gate_off();
        for _ in 0..((fs * 0.02) as usize) {
            env.next();
        }
        let before = env.level();
        env.gate_on();
        let after = env.next();
        assert!((after - before).abs() < 0.1, "retrigger jump {before} -> {after}");
        assert!(env.is_active());
    }

    #[test]
    fn adsr_linear_timing() {
        let fs = 48_000.0f32;
        let mut env = Adsr::new(fs, AdsrParams::new(0.01, 0.02, 0.5, 0.01).linear());
        env.gate_on();
        let mut t_attack = 0usize;
        for i in 0..2000 {
            let v = env.next();
            if v >= 1.0 {
                t_attack = i + 1;
                break;
            }
        }
        assert!((t_attack as f32 - 480.0).abs() < 3.0, "linear attack {t_attack}");
        for _ in 0..((fs * 0.03) as usize) {
            env.next();
        }
        assert!((env.level() - 0.5).abs() < 1e-3, "linear sustain {}", env.level());
        env.gate_off();
        let mut t_release = 0usize;
        for i in 0..2000 {
            if env.next() == 0.0 {
                t_release = i + 1;
                break;
            }
        }
        assert!((t_release as f32 - 480.0).abs() < 5.0, "linear release {t_release}");
        assert_eq!(env.stage(), AdsrStage::Idle);
        // Zero-length stages.
        let mut z = Adsr::new(fs, AdsrParams::new(0.0, 0.0, 0.0, 0.0));
        z.gate_on();
        for _ in 0..4 {
            let _ = z.next();
        }
        assert_eq!(z.level(), 0.0);
        assert_eq!(z.stage(), AdsrStage::Idle);
        // Extreme params remain finite.
        let mut ex = Adsr::new(fs, AdsrParams::new(f32::NAN, f32::INFINITY, f32::NAN, f32::NAN));
        ex.gate_on();
        for _ in 0..1000 {
            assert!(ex.next().is_finite());
        }
    }

    #[test]
    fn slew_glide_and_pitch_bend() {
        let fs = 48_000.0f32;
        let mut slew = SlewLimiter::new(fs, 10.0, 20.0);
        let mut v = 0.0f32;
        for _ in 0..480 {
            v = slew.process(1.0);
        }
        assert!((v - 1.0).abs() < 0.02, "slew rise {v}");
        let mut fell = 0.0;
        for _ in 0..960 {
            fell = slew.process(0.0);
        }
        assert!((fell - 0.0).abs() < 0.02, "slew fall {fell}");
        slew.set(f32::NAN, f32::NAN);
        assert!(slew.process(1.0).is_finite());
        slew.reset(0.5);
        assert!((slew.value() - 0.5).abs() < 1e-6);

        let mut glide = Glide::new(fs, 10.0, 220.0);
        assert!((glide.current_hz() - 220.0).abs() < 0.01);
        glide.set_target_hz(440.0);
        for _ in 0..480 {
            glide.next();
        }
        // 63 % of the log-frequency way after one time constant.
        let expected = 220.0 * 2.0f32.powf(0.632 / 1.0);
        assert!((glide.current_hz() - expected).abs() < 6.0, "glide {} vs {expected}", glide.current_hz());
        for _ in 0..12_000 {
            glide.next();
        }
        assert!(glide.is_settled());
        assert!((glide.current_hz() - 440.0).abs() < 0.1);

        let mut bend = PitchBend::new(fs, 2.0);
        bend.jump_semitones(0.0);
        bend.set_bend(1.0);
        let mut s = 0.0;
        for _ in 0..2400 {
            s = bend.next_semitones();
        }
        assert!((s - 2.0).abs() < 0.01, "bend {s}");
        assert!((bend.apply(440.0) - 440.0 * 2.0f32.powf(2.0 / 12.0)).abs() < 0.2);
        bend.set_bend(-1.0);
        for _ in 0..2400 {
            s = bend.next_semitones();
        }
        assert!((s + 2.0).abs() < 0.01);
        bend.reset();
        assert_eq!(bend.semitones(), 0.0);
        assert_eq!(note_with_bend(69.0, 0.0), 440.0);
    }
}
