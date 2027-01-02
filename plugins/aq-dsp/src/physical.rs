// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Physical and instrument building blocks: Karplus–Strong / digital waveguide strings with
//! fractional tuning, damping, pick position and body resonators; struck modal banks with
//! inharmonicity and per-mode decay; drum models built from a two-mass membrane and modal/noise
//! primitives; tube/bore waveguide; formant banks for voice/choir; hammer/felt noise excitation;
//! resonator banks and a sympathetic-string bank.
//!
//! # String model
//!
//! [`KarplusStrong`] is a digital waveguide loop: a fractional delay line of `period - b`
//! samples plus a two-point loss filter with delay `b` (`b = (1 - brightness) / 2`), giving a
//! total loop delay of `fs / f0`. The loop gain is `10^(-3 / (t60 f0))` so the fundamental
//! decays 60 dB in `t60` seconds; the loss filter damps high harmonics faster. Pick position
//! comb-filters the initial noise burst (`y[n] = e[n] - e[n - pick·period]`), placing a null at
//! harmonics of `1 / pick`, and the optional [`BodyResonator`] adds fixed body modes.
//!
//! # Modal synthesis
//!
//! [`ModalBank`] sums exponentially decaying sinusoids triggered by [`strike`](ModalBank::strike):
//! `x(t) = Σ a_i e^{-6.9078 t / d_i} sin(2π f_i t + φ_i)`. Partial frequencies for a struck
//! string/plate follow `f_i = i f0 sqrt(1 + B i²)` (inharmonicity `B`), implemented by
//! [`partial_frequency`] and [`ModalBank::harmonic_modes`].

use std::f32::consts::TAU;

use crate::delay::DelayLine;
use crate::filter::{Svf, SvfParams};
use crate::math::{clamp, flush, note_to_hz, sanitize, Noise, Rng};

// ---------------------------------------------------------------------------------------------
// Body resonator
// ---------------------------------------------------------------------------------------------

/// Parallel bank of resonant body modes `(frequency_hz, q, gain)`. Uses normalized TPT SVF
/// band-passes (unity gain at each mode centre). Fixed modes; allocation in [`new`](Self::new).
#[derive(Clone, Debug)]
pub struct BodyResonator {
    sample_rate: f32,
    svfs: Vec<Svf>,
    params: Vec<SvfParams>,
    gains: Vec<f32>,
}

impl BodyResonator {
    pub fn new(sample_rate: f32, modes: &[(f32, f32, f32)]) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        let mut svfs = Vec::with_capacity(modes.len());
        let mut params = Vec::with_capacity(modes.len());
        let mut gains = Vec::with_capacity(modes.len());
        for &(freq, q, gain) in modes.iter().take(32) {
            let q = clamp(q, 0.2, 200.0);
            svfs.push(Svf::new());
            params.push(SvfParams::new(fs, clamp(freq, 20.0, 0.45 * fs), q));
            gains.push(if gain.is_finite() { gain / q } else { 0.0 });
        }
        Self { sample_rate: fs, svfs, params, gains }
    }

    pub fn guitar(sample_rate: f32) -> Self {
        Self::new(
            sample_rate,
            &[(100.0, 6.0, 0.9), (200.0, 7.0, 0.55), (400.0, 8.0, 0.35), (800.0, 9.0, 0.2), (1600.0, 10.0, 0.12)],
        )
    }

    pub fn violin(sample_rate: f32) -> Self {
        Self::new(
            sample_rate,
            &[(280.0, 7.0, 0.6), (460.0, 8.0, 0.5), (700.0, 8.0, 0.35), (1100.0, 9.0, 0.25), (1800.0, 10.0, 0.15)],
        )
    }

    pub fn piano(sample_rate: f32) -> Self {
        Self::new(
            sample_rate,
            &[(90.0, 6.0, 0.8), (180.0, 7.0, 0.55), (350.0, 8.0, 0.35), (700.0, 9.0, 0.2), (1400.0, 10.0, 0.12)],
        )
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn mode_count(&self) -> usize {
        self.svfs.len()
    }

    pub fn reset(&mut self) {
        for s in &mut self.svfs {
            s.reset();
        }
    }

    /// Process one sample through all body modes and sum their outputs.
    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let x = sanitize(x);
        let mut sum = 0.0f32;
        for i in 0..self.svfs.len() {
            let o = self.svfs[i].process_with(x, &self.params[i]);
            sum += o.band * self.gains[i];
        }
        flush(sum)
    }
}

// ---------------------------------------------------------------------------------------------
// Karplus-Strong / digital waveguide string
// ---------------------------------------------------------------------------------------------

/// Karplus–Strong plucked string / digital waveguide loop.
///
/// Features fractional delay tuning (cubic read), loop damping, T60 decay, pick-position
/// excitation comb, deterministic noise excitation, external excitation input and an optional
/// body resonator. Construction allocates the delay line and excitation buffer; note-on
/// (`pluck`) fills preallocated memory only.
#[derive(Clone, Debug)]
pub struct KarplusStrong {
    sample_rate: f32,
    line: DelayLine,
    frequency_hz: f32,
    t60: f32,
    brightness: f32,
    pick_position: f32,
    b: f32,
    period_samples: f32,
    delay_samples: f32,
    loop_gain: f32,
    lp_prev: f32,
    excitation: Vec<f32>,
    exc_pos: usize,
    exc_len: usize,
    body: BodyResonator,
    body_mix: f32,
    output_gain: f32,
    rng: Rng,
    seed: u64,
}

/// Alias emphasising the digital-waveguide interpretation of [`KarplusStrong`].
pub type DigitalWaveguideString = KarplusStrong;

impl KarplusStrong {
    /// Default pluck: A3 (220 Hz), T60 2.5 s, brightness 0.6, pick 0.3, light guitar body.
    pub fn new(sample_rate: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        let max_delay_ms = 60.0;
        let line = DelayLine::from_ms(fs, max_delay_ms + 4.0);
        let exc_cap = (max_delay_ms * 0.001 * fs).ceil() as usize + 8;
        let mut s = Self {
            sample_rate: fs,
            line,
            frequency_hz: 220.0,
            t60: 2.5,
            brightness: 0.6,
            pick_position: 0.3,
            b: 0.2,
            period_samples: 1.0,
            delay_samples: 1.0,
            loop_gain: 0.9,
            lp_prev: 0.0,
            excitation: vec![0.0; exc_cap],
            exc_pos: 0,
            exc_len: 0,
            body: BodyResonator::guitar(fs),
            body_mix: 0.15,
            output_gain: 1.0,
            rng: Rng::new(0x51a7_0f2d),
            seed: 0x51a7_0f2d,
        };
        s.set_frequency(220.0);
        s
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    fn update(&mut self) {
        let fs = self.sample_rate;
        let f = clamp(self.frequency_hz, 20.0, 0.45 * fs);
        self.frequency_hz = f;
        self.b = 0.5 * (1.0 - self.brightness);
        self.period_samples = fs / f;
        // Reading before writing adds one sample of loop delay; the loss filter adds ~b.
        self.delay_samples = (self.period_samples - 1.0 - self.b).max(1.5);
        let periods = (self.t60 * f).max(0.05);
        self.loop_gain = 10.0f32.powf(-3.0 / periods).clamp(0.0, 0.999_99);
    }

    /// Tune the string (Hz, clamped 20..0.45 fs).
    pub fn set_frequency(&mut self, hz: f32) {
        self.frequency_hz = if hz.is_finite() { hz } else { 220.0 };
        self.update();
    }

    /// Tune by MIDI note (A4 = 69).
    pub fn set_note(&mut self, note: f32) {
        self.set_frequency(note_to_hz(note));
    }

    pub fn frequency(&self) -> f32 {
        self.frequency_hz
    }

    /// T60 decay time in seconds (0.02..60).
    pub fn set_decay(&mut self, t60_s: f32) {
        self.t60 = clamp(t60_s, 0.02, 60.0);
        self.update();
    }

    pub fn decay(&self) -> f32 {
        self.t60
    }

    /// Brightness 0..1: 1 = bright loop (little HF damping), 0 = dark.
    pub fn set_brightness(&mut self, brightness: f32) {
        self.brightness = clamp(brightness, 0.0, 1.0);
        self.update();
    }

    /// Pick position 0.02..0.95 of the string length (0.5 suppresses even harmonics).
    pub fn set_pick_position(&mut self, position: f32) {
        self.pick_position = clamp(position, 0.02, 0.95);
    }

    /// Mix of the body resonator (0 = dry string, 1 = only body).
    pub fn set_body_mix(&mut self, mix: f32) {
        self.body_mix = clamp(mix, 0.0, 1.0);
    }

    /// Replace the body resonator presets (`guitar`, `violin`, `piano` or custom).
    pub fn set_body(&mut self, body: BodyResonator) {
        self.body = body;
    }

    pub fn set_output_gain(&mut self, gain: f32) {
        self.output_gain = clamp(gain, 0.0, 4.0);
    }

    pub fn set_seed(&mut self, seed: u64) {
        self.seed = seed;
        self.rng.reseed(seed);
    }

    /// Current effective loop delay in samples (read-before-write + loss filter) and loop gain.
    pub fn loop_delay_samples(&self) -> f32 {
        self.delay_samples + 1.0 + self.b
    }

    pub fn loop_gain(&self) -> f32 {
        self.loop_gain
    }

    pub fn is_ringing(&self) -> bool {
        self.exc_pos < self.exc_len || self.lp_prev.abs() > 1e-7
    }

    /// Clear string and body state (excitation in progress is cancelled).
    pub fn reset(&mut self) {
        self.line.reset();
        self.lp_prev = 0.0;
        self.exc_pos = 0;
        self.exc_len = 0;
        self.body.reset();
    }

    /// Excite the string with a velocity-scaled, pick-comb-filtered noise burst.
    /// Deterministic for a given seed and parameter set.
    pub fn pluck(&mut self, velocity: f32) {
        let velocity = clamp(velocity, 0.0, 2.0);
        self.line.reset();
        self.lp_prev = 0.0;
        self.body.reset();
        let n = ((self.delay_samples).ceil() as usize + 1).min(self.excitation.len()).max(4);
        let bright = 0.12 + 0.75 * self.brightness;
        let mut lp = 0.0f32;
        for slot in self.excitation.iter_mut().take(n) {
            let white = self.rng.next_bipolar();
            lp += bright * (white - lp);
            *slot = lp;
        }
        let pick_delay =
            ((self.pick_position * self.period_samples).round() as usize).clamp(1, n.saturating_sub(1).max(1));
        for i in (0..n).rev() {
            if i >= pick_delay {
                self.excitation[i] -= self.excitation[i - pick_delay];
            }
        }
        let scale = 0.9 * velocity;
        for slot in self.excitation.iter_mut().take(n) {
            *slot *= scale;
        }
        self.exc_pos = 0;
        self.exc_len = n;
    }

    /// Process one sample. External `excitation` is injected into the loop (use 0.0 when only
    /// [`pluck`](Self::pluck) drives the string).
    pub fn process(&mut self, excitation: f32) -> f32 {
        let s = self.line.read_cubic(self.delay_samples);
        let filtered = (1.0 - self.b) * s + self.b * self.lp_prev;
        self.lp_prev = s;
        let mut drive = sanitize(excitation);
        if self.exc_pos < self.exc_len {
            drive += self.excitation[self.exc_pos];
            self.exc_pos += 1;
        }
        let write = drive + self.loop_gain * filtered;
        self.line.write(write);
        let string = s * self.output_gain;
        let body = self.body.process(string) * self.body_mix;
        let y = string + body;
        if y.is_finite() { flush(y) } else { 0.0 }
    }

    /// Convenience: process with zero external excitation.
    pub fn next(&mut self) -> f32 {
        self.process(0.0)
    }
}

// ---------------------------------------------------------------------------------------------
// Modal bank
// ---------------------------------------------------------------------------------------------

/// One mode of a struck [`ModalBank`]: frequency, T60 decay, amplitude and initial phase.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModalMode {
    pub freq_hz: f32,
    pub decay_s: f32,
    pub gain: f32,
    pub phase_rad: f32,
}

impl ModalMode {
    pub fn new(freq_hz: f32, decay_s: f32, gain: f32) -> Self {
        Self { freq_hz, decay_s, gain, phase_rad: 0.0 }
    }
}

/// Inharmonic partial frequency for a struck string/plate:
/// `f_n = n * f0 * sqrt(1 + B n²)`.
pub fn partial_frequency(fundamental_hz: f32, partial: usize, inharmonicity: f32) -> f32 {
    let n = partial.max(1) as f32;
    let b = if inharmonicity.is_finite() { inharmonicity.max(0.0) } else { 0.0 };
    fundamental_hz * n * (1.0 + b * n * n).sqrt()
}

#[derive(Clone, Copy, Debug)]
struct ModalVoice {
    phase: f32,
    phase_inc: f32,
    env: f32,
    env_decay: f32,
    gain: f32,
    initial_phase: f32,
}

/// Struck modal resonator bank (bells, mallets, piano partials).
///
/// [`strike`](Self::strike) resets each mode to its gain × velocity and initial phase; each
/// sample advances the sinusoid and decays the amplitude exponentially to -60 dB in the mode's
/// decay time. Configuration allocates; processing is allocation-free.
#[derive(Clone, Debug)]
pub struct ModalBank {
    sample_rate: f32,
    modes: Vec<ModalVoice>,
    active: bool,
    output_gain: f32,
    velocity: f32,
}

impl ModalBank {
    pub fn new(sample_rate: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        Self { sample_rate: fs, modes: Vec::new(), active: false, output_gain: 1.0, velocity: 0.0 }
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn set_output_gain(&mut self, gain: f32) {
        self.output_gain = clamp(gain, 0.0, 4.0);
    }

    /// Replace the modes (up to 256). Non-finite frequencies are clamped, gains zeroed.
    pub fn set_modes(&mut self, modes: &[ModalMode]) {
        let fs = self.sample_rate;
        self.modes.clear();
        for m in modes.iter().take(256) {
            let freq = if m.freq_hz.is_finite() { m.freq_hz.clamp(20.0, 0.46 * fs) } else { 440.0 };
            let decay = if m.decay_s.is_finite() { m.decay_s.clamp(0.005, 60.0) } else { 1.0 };
            let gain = if m.gain.is_finite() { m.gain } else { 0.0 };
            let decay_samples = decay * fs;
            let env_decay = (-6.907_755 / decay_samples.max(1.0)).exp();
            let initial_phase = if m.phase_rad.is_finite() { m.phase_rad } else { 0.0 };
            self.modes.push(ModalVoice {
                phase: initial_phase,
                phase_inc: TAU * freq / fs,
                env: 0.0,
                env_decay,
                gain,
                initial_phase,
            });
        }
        self.active = false;
    }

    /// Configure harmonic or inharmonic partials for a struck string/plate:
    /// `f_i = i f0 sqrt(1 + B i²)`, `amplitude_i ∝ 1 / i^p` with `p` from brightness (0 = dark,
    /// 1 = bright), and `decay_i = decay_s / (1 + damping (i-1))`.
    pub fn harmonic_modes(
        &mut self,
        fundamental_hz: f32,
        count: usize,
        inharmonicity: f32,
        decay_s: f32,
        brightness: f32,
        damping: f32,
    ) {
        let fs = self.sample_rate;
        let count = count.clamp(1, 128);
        let f0 = if fundamental_hz.is_finite() { fundamental_hz.clamp(20.0, 0.45 * fs) } else { 220.0 };
        let b = if inharmonicity.is_finite() { inharmonicity.max(0.0) } else { 0.0 };
        let bright = clamp(brightness, 0.0, 1.0);
        let p = 0.5 + 2.5 * (1.0 - bright);
        let damp = if damping.is_finite() { damping.max(0.0) } else { 0.0 };
        let decay = if decay_s.is_finite() { decay_s.clamp(0.005, 60.0) } else { 1.0 };
        let mut modes = Vec::with_capacity(count);
        let mut norm = 0.0f32;
        for i in 1..=count {
            let freq = partial_frequency(f0, i, b);
            if freq >= 0.46 * fs {
                break;
            }
            let gain = 1.0 / (i as f32).powf(p);
            norm += gain;
            let decay_i = decay / (1.0 + damp * (i - 1) as f32);
            modes.push(ModalMode::new(freq, decay_i, gain));
        }
        if norm > 0.0 {
            for m in &mut modes {
                m.gain /= norm;
            }
        }
        self.set_modes(&modes);
    }

    /// Strike with a velocity in `0..=2` (1 = nominal). Sets every mode's envelope and phase.
    pub fn strike(&mut self, velocity: f32) {
        let v = clamp(velocity, 0.0, 2.0);
        self.velocity = v;
        self.active = v > 0.0 && !self.modes.is_empty();
        for m in &mut self.modes {
            m.phase = m.initial_phase;
            m.env = m.gain * v;
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn mode_count(&self) -> usize {
        self.modes.len()
    }

    pub fn reset(&mut self) {
        self.active = false;
        self.velocity = 0.0;
        for m in &mut self.modes {
            m.env = 0.0;
            m.phase = m.initial_phase;
        }
    }

    /// Add a damped mode energy without resetting the others (soft re-excitation).
    pub fn add_strike(&mut self, velocity: f32) {
        let v = clamp(velocity, 0.0, 2.0);
        if v <= 0.0 || self.modes.is_empty() {
            return;
        }
        self.velocity = self.velocity + v;
        self.active = true;
        for m in &mut self.modes {
            m.env = (m.env + m.gain * v).min(4.0);
        }
    }

    /// Current amplitude envelope of mode `index` (status display for modes).
    pub fn mode_level(&self, index: usize) -> f32 {
        self.modes.get(index).map(|m| m.env).unwrap_or(0.0)
    }

    /// Next sample of the ringing modes.
    #[inline]
    pub fn process(&mut self) -> f32 {
        if !self.active {
            return 0.0;
        }
        let mut sum = 0.0f32;
        let mut any = false;
        for m in &mut self.modes {
            if m.env > 1e-8 {
                sum += m.env * m.phase.sin();
                m.phase += m.phase_inc;
                if m.phase >= TAU {
                    m.phase -= TAU;
                }
                m.env *= m.env_decay;
                any = true;
            } else {
                m.env = 0.0;
            }
        }
        if !any {
            self.active = false;
            return 0.0;
        }
        let y = sum * self.output_gain;
        if y.is_finite() { flush(y) } else { 0.0 }
    }

    /// Add an external excitation to all modes with a short convolution? (Not physically
    /// needed for the struck model; use [`ResonatorBank`] for continuous excitation.)
    pub fn process_with(&mut self, _excitation: f32) -> f32 {
        self.process()
    }
}

// ---------------------------------------------------------------------------------------------
// Drum models
// ---------------------------------------------------------------------------------------------

/// Two-mass membrane/load model: two coupled damped oscillators integrated semi-implicitly.
/// Useful for kick/tom membrane thump; [`DrumModel`] layers this idea with modal/noise
/// primitives for complete drums.
#[derive(Clone, Copy, Debug)]
pub struct TwoMassMembrane {
    sample_rate: f32,
    x1: f64,
    v1: f64,
    x2: f64,
    v2: f64,
    k1: f64,
    k2: f64,
    kc: f64,
    c1: f64,
    c2: f64,
    m1: f64,
    m2: f64,
}

impl TwoMassMembrane {
    /// `frequency_hz` sets the first mass natural frequency; `damping` 0..1 sets decay.
    pub fn new(sample_rate: f32, frequency_hz: f32, damping: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        let mut m = Self {
            sample_rate: fs,
            x1: 0.0,
            v1: 0.0,
            x2: 0.0,
            v2: 0.0,
            k1: 0.0,
            k2: 0.0,
            kc: 0.0,
            c1: 0.0,
            c2: 0.0,
            m1: 1.0,
            m2: 0.5,
        };
        m.configure(frequency_hz, damping);
        m
    }

    pub fn configure(&mut self, frequency_hz: f32, damping: f32) {
        let f = clamp(frequency_hz, 15.0, 0.08 * self.sample_rate);
        let w = TAU as f64 * f as f64;
        let zeta = clamp(damping, 0.01, 0.95) as f64 * 0.5 + 0.02;
        self.m1 = 1.0;
        self.m2 = 0.5;
        self.k1 = w * w * self.m1;
        self.k2 = 4.0 * w * w * self.m2;
        self.kc = 0.8 * w * w * self.m1;
        self.c1 = 2.0 * zeta * w * self.m1;
        self.c2 = 2.0 * zeta * 2.0 * w * self.m2;
    }

    /// Stamp the membrane: adds velocity to mass 1.
    pub fn strike(&mut self, force: f32) {
        let f = if force.is_finite() { force } else { 0.0 };
        self.v1 = (self.v1 + f as f64 * 80.0).clamp(-1.0e4, 1.0e4);
    }

    pub fn reset(&mut self) {
        self.x1 = 0.0;
        self.v1 = 0.0;
        self.x2 = 0.0;
        self.v2 = 0.0;
    }

    /// Advance one step and return the first mass displacement.
    pub fn process(&mut self) -> f32 {
        let dt = 1.0 / self.sample_rate as f64;
        let f1 = -self.k1 * self.x1 - self.kc * (self.x1 - self.x2) - self.c1 * self.v1;
        let f2 = -self.k2 * self.x2 - self.kc * (self.x2 - self.x1) - self.c2 * self.v2;
        self.v1 += dt * f1 / self.m1;
        self.v2 += dt * f2 / self.m2;
        self.x1 += dt * self.v1;
        self.x2 += dt * self.v2;
        if !self.x1.is_finite() || !self.v1.is_finite() || !self.x2.is_finite() || !self.v2.is_finite() {
            self.reset();
            return 0.0;
        }
        let y = self.x1 as f32;
        if y.is_finite() { flush(y) } else { 0.0 }
    }
}

/// Drum family for [`DrumModel`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DrumKind {
    #[default]
    Kick,
    Snare,
    Tom,
    HiHat,
    Clap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NoiseFilter {
    Band,
    High,
}

/// Physical-flavoured drum voice built from modal membrane partials (with pitch envelope),
/// filtered noise (wires/hats/beater) and soft saturation. All parameter changes and triggers
/// are allocation-free after construction.
#[derive(Clone, Debug)]
pub struct DrumModel {
    sample_rate: f32,
    kind: DrumKind,
    pitch_hz: f32,
    decay_s: f32,
    tone: f32,
    level: f32,
    drive: f32,
    mode_count: usize,
    mode_freq: [f32; 4],
    mode_gain: [f32; 4],
    mode_phase: [f32; 4],
    mode_env: [f32; 4],
    mode_decay: [f32; 4],
    pitch_ratio: f32,
    pitch_env: f32,
    pitch_coeff: f32,
    noise_gain: f32,
    noise_env: f32,
    noise_decay: f32,
    noise_kind: NoiseFilter,
    noise_filter: Svf,
    noise_params: SvfParams,
    noise: Noise,
    burst_count: u8,
    burst_timer: u32,
    burst_interval: u32,
    burst_gain: f32,
    velocity: f32,
    active: bool,
}

impl DrumModel {
    pub fn new(sample_rate: f32, kind: DrumKind) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        let mut d = Self {
            sample_rate: fs,
            kind,
            pitch_hz: match kind {
                DrumKind::Kick => 55.0,
                DrumKind::Snare => 190.0,
                DrumKind::Tom => 110.0,
                DrumKind::HiHat => 4200.0,
                DrumKind::Clap => 1000.0,
            },
            decay_s: match kind {
                DrumKind::Kick => 0.42,
                DrumKind::Snare => 0.22,
                DrumKind::Tom => 0.5,
                DrumKind::HiHat => 0.07,
                DrumKind::Clap => 0.22,
            },
            tone: 0.6,
            level: 0.85,
            drive: 1.4,
            mode_count: 0,
            mode_freq: [0.0; 4],
            mode_gain: [0.0; 4],
            mode_phase: [0.0; 4],
            mode_env: [0.0; 4],
            mode_decay: [1.0; 4],
            pitch_ratio: 1.0,
            pitch_env: 0.0,
            pitch_coeff: 1.0,
            noise_gain: 0.0,
            noise_env: 0.0,
            noise_decay: 1.0,
            noise_kind: NoiseFilter::High,
            noise_filter: Svf::new(),
            noise_params: SvfParams::new(fs, 2000.0, 0.7),
            noise: Noise::new(0xd2e1_0001, crate::math::NoiseColor::White),
            burst_count: 0,
            burst_timer: 0,
            burst_interval: 0,
            burst_gain: 0.0,
            velocity: 0.0,
            active: false,
        };
        d.configure();
        d
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn kind(&self) -> DrumKind {
        self.kind
    }

    pub fn set_kind(&mut self, kind: DrumKind) {
        if kind != self.kind {
            self.kind = kind;
            self.pitch_hz = match kind {
                DrumKind::Kick => 55.0,
                DrumKind::Snare => 190.0,
                DrumKind::Tom => 110.0,
                DrumKind::HiHat => 4200.0,
                DrumKind::Clap => 1000.0,
            };
            self.decay_s = match kind {
                DrumKind::Kick => 0.42,
                DrumKind::Snare => 0.22,
                DrumKind::Tom => 0.5,
                DrumKind::HiHat => 0.07,
                DrumKind::Clap => 0.22,
            };
            self.configure();
            self.active = false;
            self.reset_envs();
        }
    }

    /// Base pitch in Hz (body fundamental for kick/tom/snare; metallic base for hi-hat).
    pub fn set_pitch(&mut self, hz: f32) {
        self.pitch_hz = clamp(hz, 25.0, 9000.0);
        self.configure();
    }

    pub fn set_decay(&mut self, seconds: f32) {
        self.decay_s = clamp(seconds, 0.01, 4.0);
        self.configure();
    }

    /// Tone 0..1 (dark..bright): scales the noise filter cutoff.
    pub fn set_tone(&mut self, tone: f32) {
        self.tone = clamp(tone, 0.0, 1.0);
        self.configure();
    }

    pub fn set_level(&mut self, level: f32) {
        self.level = clamp(level, 0.0, 2.0);
    }

    pub fn set_drive(&mut self, drive: f32) {
        self.drive = clamp(drive, 0.1, 8.0);
    }

    fn configure(&mut self) {
        let fs = self.sample_rate;
        let f = self.pitch_hz;
        let d = self.decay_s;
        let tone = 0.55 + 0.9 * self.tone;
        self.mode_count = 0;
        self.noise_gain = 0.0;
        self.noise_kind = NoiseFilter::High;
        self.burst_count = 0;
        match self.kind {
            DrumKind::Kick => {
                let freqs = [f, 1.59 * f, 2.14 * f];
                let gains = [1.0, 0.35, 0.18];
                let decays = [d, d * 0.5, d * 0.35];
                self.set_modes(&freqs, &gains, &decays);
                self.pitch_ratio = 2.3;
                self.set_pitch_time(0.028);
                self.noise_gain = 0.12;
                self.noise_decay = decay_coeff(0.004, fs);
                self.noise_kind = NoiseFilter::High;
                self.set_noise_filter(1800.0 * tone, 0.7);
                self.drive = 1.6;
            }
            DrumKind::Tom => {
                let freqs = [f, 1.59 * f, 2.14 * f];
                let gains = [1.0, 0.4, 0.2];
                let decays = [d, d * 0.6, d * 0.4];
                self.set_modes(&freqs, &gains, &decays);
                self.pitch_ratio = 1.4;
                self.set_pitch_time(0.04);
                self.noise_gain = 0.06;
                self.noise_decay = decay_coeff(0.008, fs);
                self.noise_kind = NoiseFilter::High;
                self.set_noise_filter(900.0 * tone, 0.7);
                self.drive = 1.3;
            }
            DrumKind::Snare => {
                let freqs = [f, 1.55 * f, 2.3 * f];
                let gains = [0.55, 0.3, 0.18];
                let decays = [d * 0.7, d * 0.5, d * 0.4];
                self.set_modes(&freqs, &gains, &decays);
                self.pitch_ratio = 1.12;
                self.set_pitch_time(0.012);
                self.noise_gain = 0.8;
                self.noise_decay = decay_coeff(d * 0.8, fs);
                self.noise_kind = NoiseFilter::Band;
                self.set_noise_filter(2800.0 * tone, 0.65);
                self.drive = 1.25;
            }
            DrumKind::HiHat => {
                let freqs = [f, f * 1.37, f * 1.73, f * 2.11];
                let gains = [0.5, 0.4, 0.35, 0.3];
                let decays = [d * 0.8, d * 0.7, d * 0.6, d * 0.5];
                self.set_modes(&freqs, &gains, &decays);
                self.pitch_ratio = 1.0;
                self.set_pitch_time(0.001);
                self.noise_gain = 0.9;
                self.noise_decay = decay_coeff(d, fs);
                self.noise_kind = NoiseFilter::High;
                self.set_noise_filter(6500.0 * tone, 0.7);
                self.drive = 1.1;
            }
            DrumKind::Clap => {
                self.mode_count = 0;
                self.pitch_ratio = 1.0;
                self.set_pitch_time(0.001);
                self.noise_gain = 0.9;
                self.noise_decay = decay_coeff(d, fs);
                self.noise_kind = NoiseFilter::Band;
                self.set_noise_filter(1200.0 * tone, 0.9);
                self.burst_count = 0;
                self.burst_interval = (0.011 * fs).round().max(1.0) as u32;
                self.burst_gain = 0.85;
                self.drive = 1.2;
            }
        }
    }

    fn set_pitch_time(&mut self, seconds: f32) {
        self.pitch_coeff = (-6.907_755 / (seconds.max(0.0005) * self.sample_rate).max(1.0)).exp();
    }

    fn set_noise_filter(&mut self, freq: f32, q: f32) {
        let fc = clamp(freq, 60.0, 0.45 * self.sample_rate);
        self.noise_params = SvfParams::new(self.sample_rate, fc, clamp(q, 0.2, 8.0));
    }

    fn set_modes(&mut self, freqs: &[f32], gains: &[f32], decays: &[f32]) {
        let n = freqs.len().min(4);
        self.mode_count = n;
        for i in 0..n {
            self.mode_freq[i] = freqs[i];
            self.mode_gain[i] = gains[i];
            self.mode_decay[i] = decay_coeff(decays[i], self.sample_rate);
            self.mode_env[i] = 0.0;
            self.mode_phase[i] = 0.0;
        }
    }

    fn reset_envs(&mut self) {
        for i in 0..4 {
            self.mode_env[i] = 0.0;
            self.mode_phase[i] = 0.0;
        }
        self.noise_env = 0.0;
        self.pitch_env = 0.0;
        self.noise_filter.reset();
        self.burst_count = 0;
        self.burst_timer = 0;
    }

    /// Trigger the drum with a velocity in `0..=2` (1 = nominal).
    pub fn trigger(&mut self, velocity: f32) {
        let v = clamp(velocity, 0.0, 2.0);
        if v <= 0.0 {
            return;
        }
        self.reset_envs();
        self.active = true;
        self.velocity = v;
        for i in 0..self.mode_count {
            self.mode_env[i] = v * self.mode_gain[i];
            self.mode_phase[i] = 0.0;
        }
        self.pitch_env = 1.0;
        if self.burst_interval > 0 && self.kind == DrumKind::Clap {
            self.noise_env = 0.0;
            self.burst_count = 3;
            self.burst_timer = 0;
        } else {
            self.noise_env = v;
            self.burst_count = 0;
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn reset(&mut self) {
        self.active = false;
        self.reset_envs();
    }

    /// Next drum sample.
    #[inline]
    pub fn process(&mut self) -> f32 {
        if !self.active {
            return 0.0;
        }
        let fs = self.sample_rate;
        let mut sum = 0.0f32;
        let pitch_mult = 1.0 + (self.pitch_ratio - 1.0) * self.pitch_env;
        let mut any = false;
        for i in 0..self.mode_count {
            if self.mode_env[i] > 1e-8 {
                self.mode_phase[i] += TAU * (self.mode_freq[i] * pitch_mult).clamp(10.0, 0.45 * fs) / fs;
                if self.mode_phase[i] >= TAU {
                    self.mode_phase[i] -= TAU;
                }
                sum += self.mode_env[i] * self.mode_phase[i].sin();
                self.mode_env[i] *= self.mode_decay[i];
                any = true;
            }
        }
        self.pitch_env *= self.pitch_coeff;
        if self.noise_gain > 0.0 {
            if self.burst_count > 0 {
                if self.burst_timer == 0 {
                    self.noise_env = self.burst_gain * self.velocity;
                    self.burst_count -= 1;
                    self.burst_timer = self.burst_interval;
                } else {
                    self.burst_timer -= 1;
                }
            }
            if self.noise_env > 1e-7 {
                let white = self.noise.sample();
                let o = self.noise_filter.process_with(white, &self.noise_params);
                let n = match self.noise_kind {
                    NoiseFilter::Band => o.band * (1.0 / self.noise_params.k as f32),
                    NoiseFilter::High => o.high,
                };
                sum += n * self.noise_env * self.noise_gain;
                self.noise_env *= self.noise_decay;
                any = true;
            }
        }
        if !any {
            self.active = false;
            return 0.0;
        }
        let y = (sum * self.drive).tanh() * self.level;
        if y.is_finite() { flush(y) } else { 0.0 }
    }
}

fn decay_coeff(seconds: f32, sample_rate: f32) -> f32 {
    let s = (seconds.max(0.0002) * sample_rate).max(1.0);
    (-6.907_755 / s).exp()
}

// ---------------------------------------------------------------------------------------------
// Wind / brass bore waveguide
// ---------------------------------------------------------------------------------------------

/// Tube/bore waveguide for winds and brass: a fractional delay loop with a two-point loss
/// filter, T60 loop gain and saturating reflection (`tanh(drive · feedback) / drive`, which
/// preserves the small-signal loop gain while adding brass-like nonlinearity). Excite it with
/// lip/reed pulses or breath (the `excitation` input); the output is the bore pressure.
#[derive(Clone, Debug)]
pub struct WindBore {
    sample_rate: f32,
    line: DelayLine,
    frequency_hz: f32,
    t60: f32,
    brightness: f32,
    drive: f32,
    b: f32,
    delay_samples: f32,
    loop_gain: f32,
    lp_prev: f32,
    output_gain: f32,
}

impl WindBore {
    pub fn new(sample_rate: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        let mut w = Self {
            sample_rate: fs,
            line: DelayLine::from_ms(fs, 120.0),
            frequency_hz: 220.0,
            t60: 1.2,
            brightness: 0.65,
            drive: 1.5,
            b: 0.175,
            delay_samples: 1.0,
            loop_gain: 0.9,
            lp_prev: 0.0,
            output_gain: 1.0,
        };
        w.set_frequency(220.0);
        w
    }

    fn update(&mut self) {
        let fs = self.sample_rate;
        let f = clamp(self.frequency_hz, 25.0, 0.45 * fs);
        self.frequency_hz = f;
        self.b = 0.5 * (1.0 - self.brightness);
        self.delay_samples = (fs / f - 1.0 - self.b).max(1.5);
        self.loop_gain = 10.0f32.powf(-3.0 / (self.t60 * f).max(0.05)).clamp(0.0, 0.9995);
    }

    pub fn set_frequency(&mut self, hz: f32) {
        self.frequency_hz = if hz.is_finite() { hz } else { 220.0 };
        self.update();
    }

    pub fn set_note(&mut self, note: f32) {
        self.set_frequency(note_to_hz(note));
    }

    pub fn frequency(&self) -> f32 {
        self.frequency_hz
    }

    pub fn set_decay(&mut self, t60_s: f32) {
        self.t60 = clamp(t60_s, 0.02, 30.0);
        self.update();
    }

    pub fn set_brightness(&mut self, brightness: f32) {
        self.brightness = clamp(brightness, 0.0, 1.0);
        self.update();
    }

    /// Reflection drive: >= 0.1; larger values give stronger brass-like saturation.
    pub fn set_drive(&mut self, drive: f32) {
        self.drive = clamp(drive, 0.1, 16.0);
    }

    pub fn set_output_gain(&mut self, gain: f32) {
        self.output_gain = clamp(gain, 0.0, 4.0);
    }

    pub fn loop_delay_samples(&self) -> f32 {
        self.delay_samples + 1.0 + self.b
    }

    pub fn reset(&mut self) {
        self.line.reset();
        self.lp_prev = 0.0;
    }

    /// Process one sample with external excitation (lip/reed/breath).
    #[inline]
    pub fn process(&mut self, excitation: f32) -> f32 {
        let s = self.line.read_cubic(self.delay_samples);
        let filtered = (1.0 - self.b) * s + self.b * self.lp_prev;
        self.lp_prev = s;
        let drive = self.drive;
        let fb = (self.loop_gain * filtered * drive).tanh() / drive;
        self.line.write(sanitize(excitation) + fb);
        let y = s * self.output_gain;
        if y.is_finite() { flush(y) } else { 0.0 }
    }
}

// ---------------------------------------------------------------------------------------------
// Formant bank (voice / choir)
// ---------------------------------------------------------------------------------------------

/// Vowel preset for [`FormantBank`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Vowel {
    #[default]
    A,
    E,
    I,
    O,
    U,
}

/// Five formants `(frequency_hz, bandwidth_hz, gain)` for a vowel (adult voice table).
pub fn vowel_formants(vowel: Vowel) -> [(f32, f32, f32); 5] {
    let freqs: [f32; 5] = match vowel {
        Vowel::A => [730.0, 1090.0, 2440.0, 3400.0, 4500.0],
        Vowel::E => [530.0, 1840.0, 2480.0, 3500.0, 4500.0],
        Vowel::I => [270.0, 2290.0, 3010.0, 3500.0, 4500.0],
        Vowel::O => [570.0, 840.0, 2410.0, 3400.0, 4500.0],
        Vowel::U => [300.0, 870.0, 2240.0, 3400.0, 4500.0],
    };
    let bws = [90.0, 110.0, 170.0, 250.0, 350.0];
    let gains = [1.0, 0.6, 0.35, 0.2, 0.1];
    [
        (freqs[0], bws[0], gains[0]),
        (freqs[1], bws[1], gains[1]),
        (freqs[2], bws[2], gains[2]),
        (freqs[3], bws[3], gains[3]),
        (freqs[4], bws[4], gains[4]),
    ]
}

/// Five-band formant filter bank for vocal/choir synthesis; vowel targets are smoothed
/// per sample (default 8 ms) so vowel changes and morphs are click-free.
#[derive(Clone, Debug)]
pub struct FormantBank {
    sample_rate: f32,
    svfs: [Svf; 5],
    cur_f: [f32; 5],
    cur_bw: [f32; 5],
    cur_g: [f32; 5],
    tgt_f: [f32; 5],
    tgt_bw: [f32; 5],
    tgt_g: [f32; 5],
    smooth_coeff: f32,
    output_gain: f32,
}

impl FormantBank {
    /// Default vowel A, smoothing 8 ms.
    pub fn new(sample_rate: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        let table = vowel_formants(Vowel::A);
        let cur_f = std::array::from_fn(|i| table[i].0);
        let cur_bw = std::array::from_fn(|i| table[i].1);
        let cur_g = std::array::from_fn(|i| table[i].2);
        let smooth_ms = 8.0;
        let samples = (smooth_ms * 0.001 * fs).max(1.0);
        let smooth_coeff = (1.0 - (-1.0 / samples as f64).exp()) as f32;
        Self {
            sample_rate: fs,
            svfs: std::array::from_fn(|_| Svf::new()),
            cur_f,
            cur_bw,
            cur_g,
            tgt_f: cur_f,
            tgt_bw: cur_bw,
            tgt_g: cur_g,
            smooth_coeff,
            output_gain: 0.7,
        }
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn set_smoothing_ms(&mut self, ms: f32) {
        let ms = clamp(ms, 0.0, 500.0);
        let samples = (ms * 0.001 * self.sample_rate).max(1.0);
        self.smooth_coeff = if ms <= 0.0 { 1.0 } else { (1.0 - (-1.0 / samples as f64).exp()) as f32 };
    }

    pub fn set_output_gain(&mut self, gain: f32) {
        self.output_gain = clamp(gain, 0.0, 4.0);
    }

    fn set_target(&mut self, table: &[(f32, f32, f32); 5]) {
        for i in 0..5 {
            let f = clamp(table[i].0, 80.0, 0.45 * self.sample_rate);
            let bw = clamp(table[i].1, 20.0, 2000.0);
            let g = if table[i].2.is_finite() { table[i].2.max(0.0) } else { 0.0 };
            self.tgt_f[i] = f;
            self.tgt_bw[i] = bw;
            self.tgt_g[i] = g;
        }
    }

    /// Target a vowel preset.
    pub fn set_vowel(&mut self, vowel: Vowel) {
        self.set_target(&vowel_formants(vowel));
    }

    /// Morph between two vowels (`t` 0..1); smoothed internally.
    pub fn morph(&mut self, a: Vowel, b: Vowel, t: f32) {
        let t = clamp(t, 0.0, 1.0);
        let ta = vowel_formants(a);
        let tb = vowel_formants(b);
        let table: [(f32, f32, f32); 5] = std::array::from_fn(|i| {
            (ta[i].0 + (tb[i].0 - ta[i].0) * t, ta[i].1 + (tb[i].1 - ta[i].1) * t, ta[i].2 + (tb[i].2 - ta[i].2) * t)
        });
        self.set_target(&table);
    }

    /// Custom formant targets (up to five; missing bands are muted).
    pub fn set_formants(&mut self, formants: &[(f32, f32, f32)]) {
        let mut table = [(1000.0f32, 100.0f32, 0.0f32); 5];
        for (i, &(f, bw, g)) in formants.iter().take(5).enumerate() {
            table[i] = (f, bw, g);
        }
        self.set_target(&table);
    }

    /// Jump directly to the current target vowel (no smoothing) — for offline setup.
    pub fn snap_to_target(&mut self) {
        self.cur_f = self.tgt_f;
        self.cur_bw = self.tgt_bw;
        self.cur_g = self.tgt_g;
    }

    pub fn reset(&mut self) {
        for s in &mut self.svfs {
            s.reset();
        }
        self.snap_to_target();
    }

    /// Current formant frequencies/bandwidths/gains (after smoothing).
    pub fn current_formants(&self) -> [(f32, f32, f32); 5] {
        std::array::from_fn(|i| (self.cur_f[i], self.cur_bw[i], self.cur_g[i]))
    }

    /// Process one sample of the source signal through all five formants.
    pub fn process(&mut self, x: f32) -> f32 {
        let x = sanitize(x);
        let a = self.smooth_coeff;
        let mut sum = 0.0f32;
        for i in 0..5 {
            self.cur_f[i] += (self.tgt_f[i] - self.cur_f[i]) * a;
            self.cur_bw[i] += (self.tgt_bw[i] - self.cur_bw[i]) * a;
            self.cur_g[i] += (self.tgt_g[i] - self.cur_g[i]) * a;
            if self.cur_g[i] < 1e-5 {
                continue;
            }
            let f = self.cur_f[i].clamp(60.0, 0.45 * self.sample_rate);
            let bw = self.cur_bw[i].max(20.0);
            let q = (f / bw).clamp(1.0, 100.0);
            let p = SvfParams::new(self.sample_rate, f, q);
            let o = self.svfs[i].process_with(x, &p);
            sum += o.band * (1.0 / q) * self.cur_g[i];
        }
        let y = sum * self.output_gain;
        if y.is_finite() { flush(y) } else { 0.0 }
    }
}

// ---------------------------------------------------------------------------------------------
// Hammer / felt noise excitation
// ---------------------------------------------------------------------------------------------

/// Short filtered-noise burst modelling a hammer/felt strike (piano hammers, mallet mallets).
/// Trigger sets a one-pole low-passed noise burst with exponential decay controlled by
/// `decay_ms` and `brightness`. Allocation-free processing.
#[derive(Clone, Debug)]
pub struct HammerExcitation {
    sample_rate: f32,
    noise: Noise,
    env: f32,
    decay_coeff: f32,
    decay_ms: f32,
    brightness: f32,
    lp: f32,
    lp_coeff: f32,
    active: bool,
}

impl HammerExcitation {
    pub fn new(sample_rate: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        let mut h = Self {
            sample_rate: fs,
            noise: Noise::new(0x4a11_0e2b, crate::math::NoiseColor::White),
            env: 0.0,
            decay_coeff: 1.0,
            decay_ms: 12.0,
            brightness: 0.5,
            lp: 0.0,
            lp_coeff: 0.5,
            active: false,
        };
        h.set_decay_ms(12.0);
        h.set_brightness(0.5);
        h
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn set_decay_ms(&mut self, ms: f32) {
        self.decay_ms = clamp(ms, 0.5, 500.0);
        self.decay_coeff = decay_coeff(self.decay_ms * 0.001, self.sample_rate);
    }

    /// Brightness 0..1 → low-pass cutoff 400 Hz..10 kHz.
    pub fn set_brightness(&mut self, brightness: f32) {
        self.brightness = clamp(brightness, 0.0, 1.0);
        let fc = 400.0 * 25.0f32.powf(self.brightness);
        let fc = clamp(fc, 100.0, 0.45 * self.sample_rate);
        self.lp_coeff = (1.0 - (-TAU * fc / self.sample_rate).exp()).clamp(0.0001, 1.0);
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn reset(&mut self) {
        self.active = false;
        self.env = 0.0;
        self.lp = 0.0;
    }

    /// Trigger the burst with velocity 0..2.
    pub fn trigger(&mut self, velocity: f32) {
        let v = clamp(velocity, 0.0, 2.0);
        if v <= 0.0 {
            self.reset();
            return;
        }
        self.env = v;
        self.lp = 0.0;
        self.active = true;
    }

    /// Next noise excitation sample.
    #[inline]
    pub fn process(&mut self) -> f32 {
        if !self.active {
            return 0.0;
        }
        let white = self.noise.sample();
        self.lp += self.lp_coeff * (white - self.lp);
        let y = self.lp * self.env;
        self.env *= self.decay_coeff;
        if self.env < 1e-5 {
            self.env = 0.0;
            self.active = false;
        }
        if y.is_finite() { flush(y) } else { 0.0 }
    }
}

// ---------------------------------------------------------------------------------------------
// Resonator bank and sympathetic strings
// ---------------------------------------------------------------------------------------------

/// Generic parallel bank of resonant band-passes `(frequency_hz, q, gain)`, normalized to
/// unity gain at each centre; useful for tuned resonator effects and sympathetic strings.
#[derive(Clone, Debug)]
pub struct ResonatorBank {
    sample_rate: f32,
    svfs: Vec<Svf>,
    params: Vec<SvfParams>,
    gains: Vec<f32>,
    output_gain: f32,
}

impl ResonatorBank {
    pub fn new(sample_rate: f32, modes: &[(f32, f32, f32)]) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        let mut bank =
            Self { sample_rate: fs, svfs: Vec::new(), params: Vec::new(), gains: Vec::new(), output_gain: 1.0 };
        bank.set_modes(modes);
        bank
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn set_output_gain(&mut self, gain: f32) {
        self.output_gain = clamp(gain, 0.0, 4.0);
    }

    /// Replace the modes (up to 64); `(frequency_hz, q, gain)`.
    pub fn set_modes(&mut self, modes: &[(f32, f32, f32)]) {
        let fs = self.sample_rate;
        self.svfs.clear();
        self.params.clear();
        self.gains.clear();
        for &(freq, q, gain) in modes.iter().take(64) {
            let q = clamp(q, 0.2, 1000.0);
            let f = clamp(freq, 10.0, 0.45 * fs);
            self.svfs.push(Svf::new());
            self.params.push(SvfParams::new(fs, f, q));
            self.gains.push(if gain.is_finite() { gain / q } else { 0.0 });
        }
    }

    pub fn band_count(&self) -> usize {
        self.svfs.len()
    }

    pub fn reset(&mut self) {
        for s in &mut self.svfs {
            s.reset();
        }
    }

    pub fn process(&mut self, x: f32) -> f32 {
        let x = sanitize(x);
        let mut sum = 0.0f32;
        for i in 0..self.svfs.len() {
            let o = self.svfs[i].process_with(x, &self.params[i]);
            sum += o.band * self.gains[i];
        }
        let y = sum * self.output_gain;
        if y.is_finite() { flush(y) } else { 0.0 }
    }
}

/// Sympathetic resonance bank (piano pedal / sitar sympathetic strings): a harmonic series of
/// high-Q resonators tuned to `root * k * sqrt(1 + B k²)`, excited by the input scaled by
/// `pedal` (0..1).
#[derive(Clone, Debug)]
pub struct SympatheticBank {
    sample_rate: f32,
    root_hz: f32,
    count: usize,
    inharmonicity: f32,
    pedal: f32,
    bank: ResonatorBank,
}

impl SympatheticBank {
    /// `count` resonators (1..=32), Q ≈ 80, 1/k^0.7 gains normalized to sum 1.
    pub fn new(sample_rate: f32, root_hz: f32, count: usize) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        let mut s = Self {
            sample_rate: fs,
            root_hz: clamp(root_hz, 20.0, 4000.0),
            count: count.clamp(1, 32),
            inharmonicity: 0.0,
            pedal: 0.7,
            bank: ResonatorBank::new(fs, &[]),
        };
        s.rebuild();
        s
    }

    fn rebuild(&mut self) {
        let fs = self.sample_rate;
        let mut modes = Vec::new();
        let mut gains = Vec::new();
        for k in 1..=self.count {
            let f = partial_frequency(self.root_hz, k, self.inharmonicity);
            if f >= 0.45 * fs {
                break;
            }
            let g = 1.0 / (k as f32).powf(0.7);
            modes.push((f, 80.0, g));
            gains.push(g);
        }
        let norm: f32 = gains.iter().sum::<f32>().max(1e-6);
        for m in &mut modes {
            m.2 /= norm;
        }
        self.bank.set_modes(&modes);
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn set_root(&mut self, root_hz: f32) {
        self.root_hz = clamp(root_hz, 20.0, 4000.0);
        self.rebuild();
    }

    pub fn set_inharmonicity(&mut self, b: f32) {
        self.inharmonicity = if b.is_finite() { b.clamp(0.0, 0.05) } else { 0.0 };
        self.rebuild();
    }

    /// Pedal / coupling amount 0..1.
    pub fn set_pedal(&mut self, pedal: f32) {
        self.pedal = clamp(pedal, 0.0, 1.0);
    }

    pub fn band_count(&self) -> usize {
        self.bank.band_count()
    }

    pub fn reset(&mut self) {
        self.bank.reset();
    }

    /// Feed the source signal; returns the sympathetic resonance.
    pub fn process(&mut self, x: f32) -> f32 {
        self.bank.process(sanitize(x) * self.pedal)
    }
}

/// Convenience constructor: a physical "electric bass" string (lower default body, bright).
pub fn bass_string(sample_rate: f32) -> KarplusStrong {
    let mut s = KarplusStrong::new(sample_rate);
    s.set_frequency(55.0);
    s.set_decay(3.5);
    s.set_brightness(0.55);
    s.set_pick_position(0.22);
    s.set_body_mix(0.12);
    s.set_body(BodyResonator::new(sample_rate, &[(70.0, 5.0, 0.6), (140.0, 6.0, 0.4), (280.0, 8.0, 0.2)]));
    s
}

/// Convenience: an acoustic guitar string with the guitar body.
pub fn guitar_string(sample_rate: f32) -> KarplusStrong {
    let mut s = KarplusStrong::new(sample_rate);
    s.set_frequency(196.0);
    s.set_decay(2.8);
    s.set_body_mix(0.22);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn autocorr_frequency(buf: &[f32], fs: f32, min_hz: f32, max_hz: f32) -> f32 {
        let n = buf.len();
        if n < 64 {
            return 0.0;
        }
        let mean: f32 = buf.iter().sum::<f32>() / n as f32;
        let x: Vec<f32> = buf.iter().map(|v| v - mean).collect();
        let min_lag = (fs / max_hz).floor() as usize;
        let max_lag = ((fs / min_hz).ceil() as usize).min(n / 2);
        let energy: f64 = x.iter().map(|v| (*v as f64) * (*v as f64)).sum();
        if energy < 1e-12 || max_lag <= min_lag + 2 {
            return 0.0;
        }
        let mut best_lag = min_lag;
        let mut best = f64::NEG_INFINITY;
        let mut corrs = Vec::with_capacity(max_lag - min_lag + 1);
        for lag in min_lag..=max_lag {
            let mut c = 0.0f64;
            for i in 0..(n - lag) {
                c += x[i] as f64 * x[i + lag] as f64;
            }
            corrs.push((lag, c));
            if c > best {
                best = c;
                best_lag = lag;
            }
        }
        // Parabolic interpolation around the best lag.
        let idx = best_lag - min_lag;
        let mut refined = best_lag as f32;
        if idx > 0 && idx + 1 < corrs.len() {
            let (_, ym) = corrs[idx - 1];
            let (_, y0) = corrs[idx];
            let (_, yp) = corrs[idx + 1];
            let denom = ym - 2.0 * y0 + yp;
            if denom.abs() > 1e-12 {
                let delta = 0.5 * (ym - yp) / denom;
                if delta.abs() < 1.0 {
                    refined = best_lag as f32 + delta as f32;
                }
            }
        }
        if refined <= 0.0 { 0.0 } else { fs / refined }
    }

    fn rms(buf: &[f32]) -> f32 {
        (buf.iter().map(|v| (*v as f64) * (*v as f64)).sum::<f64>() / buf.len().max(1) as f64).sqrt() as f32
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
    fn body_resonator_is_bounded_and_colours_low_frequencies() {
        let fs = 48_000.0f32;
        let mut body = BodyResonator::guitar(fs);
        assert_eq!(body.mode_count(), 5);
        let mut low_peak = 0.0f32;
        let mut high_peak = 0.0f32;
        for i in 0..24_000 {
            let low = (TAU * 100.0 * i as f32 / fs).sin();
            let yl = body.process(low);
            assert!(yl.is_finite());
            if i > 12_000 {
                low_peak = low_peak.max(yl.abs());
            }
        }
        for i in 0..24_000 {
            let high = (TAU * 4000.0 * i as f32 / fs).sin();
            let yh = body.process(high);
            if i > 12_000 {
                high_peak = high_peak.max(yh.abs());
            }
        }
        assert!(low_peak > high_peak * 2.0, "body low {low_peak} high {high_peak}");
        body.reset();
        assert_eq!(body.process(0.0), 0.0);
        body.process(f32::NAN);
        assert!(body.process(0.0).is_finite());
        let v = BodyResonator::violin(fs);
        assert_eq!(v.mode_count(), 5);
        let p = BodyResonator::piano(fs);
        assert_eq!(p.mode_count(), 5);
    }

    #[test]
    fn karplus_strong_tuning_decay_and_stability() {
        let fs = 48_000.0f32;
        for target in [110.0f32, 220.0, 440.0, 880.0] {
            let mut ks = KarplusStrong::new(fs);
            ks.set_frequency(target);
            ks.set_decay(2.5);
            ks.set_brightness(0.8);
            ks.set_pick_position(0.28);
            ks.set_body_mix(0.0);
            ks.set_seed(123);
            ks.pluck(0.8);
            let mut buf = Vec::with_capacity(24_000);
            for _ in 0..24_000 {
                let y = ks.process(0.0);
                assert!(y.is_finite());
                buf.push(y);
            }
            let segment = &buf[2400..22_000];
            let f = autocorr_frequency(segment, fs, target * 0.8, target * 1.2);
            assert!((f - target).abs() / target < 0.01, "target {target}: measured {f}");
            let peak = buf.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(peak > 0.02 && peak < 4.0, "target {target} peak {peak}");
            let loop_delay = ks.loop_delay_samples();
            assert!((loop_delay - fs / target).abs() < 0.05, "loop delay {loop_delay} vs {}", fs / target);
            assert!(ks.loop_gain() > 0.9 && ks.loop_gain() < 1.0);
        }
        // Decay: bright loop (no HF damping) should drop ~40 dB in 1 s for T60 = 1.5 s.
        let mut ks = KarplusStrong::new(fs);
        ks.set_frequency(220.0);
        ks.set_decay(1.5);
        ks.set_brightness(1.0);
        ks.set_body_mix(0.0);
        ks.set_seed(7);
        ks.pluck(0.8);
        let mut buf = vec![0.0f32; 60_000];
        for v in &mut buf {
            *v = ks.process(0.0);
        }
        let early = rms(&buf[4800..9600]);
        let late = rms(&buf[52_800..57_600]);
        let decay_db = 20.0 * (late / early.max(1e-12)).log10();
        assert!(decay_db < -25.0 && decay_db > -55.0, "KS decay over 1s: {decay_db} dB");
        // Retrigger after long time still works; reset is silent.
        ks.pluck(0.9);
        let mut peak = 0.0f32;
        for _ in 0..4800 {
            peak = peak.max(ks.process(0.0).abs());
        }
        assert!(peak > 0.02);
        ks.reset();
        assert_eq!(ks.process(0.0), 0.0);
        // NaN safety and extreme parameters.
        let mut odd = KarplusStrong::new(fs);
        odd.set_frequency(f32::NAN);
        odd.set_decay(1e9);
        odd.set_brightness(f32::NAN);
        odd.pluck(f32::INFINITY);
        for _ in 0..1000 {
            assert!(odd.process(f32::NAN).is_finite());
        }
        let mut bass = bass_string(fs);
        bass.pluck(0.8);
        assert!(bass.process(0.0).is_finite());
        let mut gtr = guitar_string(fs);
        gtr.pluck(0.8);
        assert!(gtr.process(0.0).is_finite());
    }

    #[test]
    fn karplus_strong_pick_position_and_damping_colour() {
        let fs = 48_000.0f32;
        let render = |pick: f32, brightness: f32| -> Vec<f32> {
            let mut ks = KarplusStrong::new(fs);
            ks.set_frequency(220.0);
            ks.set_decay(4.0);
            ks.set_brightness(brightness);
            ks.set_pick_position(pick);
            ks.set_body_mix(0.0);
            ks.set_seed(321);
            ks.pluck(1.0);
            (0..24_000).map(|_| ks.process(0.0)).collect()
        };
        let center = render(0.5, 0.9);
        let bridge = render(0.15, 0.9);
        let seg = |b: &[f32]| b[2400..22_000].to_vec();
        let (c, b) = (seg(&center), seg(&bridge));
        let h1c = dft_mag(&c, 220.0, fs);
        let h2c = dft_mag(&c, 440.0, fs);
        let h1b = dft_mag(&b, 220.0, fs);
        let h2b = dft_mag(&b, 440.0, fs);
        let rc = h2c / h1c.max(1e-9);
        let rb = h2b / h1b.max(1e-9);
        assert!(rc < rb * 0.6, "pick 0.5 should suppress even harmonics: center {rc}, bridge {rb}");
        // Dark loop damps high harmonics over time more than the bright loop: measure the
        // 6th-to-fundamental ratio in an early and a late window of the same note.
        let bright = render(0.3, 0.95);
        let dark = render(0.3, 0.15);
        let ratio = |v: &[f32], start: usize, end: usize| {
            let seg = &v[start..end];
            dft_mag(seg, 1320.0, fs) / dft_mag(seg, 220.0, fs).max(1e-9)
        };
        let dark_early = ratio(&dark, 1200, 6000);
        let dark_late = ratio(&dark, 16_000, 22_000);
        let bright_early = ratio(&bright, 1200, 6000);
        let bright_late = ratio(&bright, 16_000, 22_000);
        assert!(dark_late < dark_early * 0.95, "dark HF ratio should fall: {dark_early} -> {dark_late}");
        let dark_change = dark_late / dark_early.max(1e-9);
        let bright_change = bright_late / bright_early.max(1e-9);
        assert!(
            dark_change < bright_change * 0.98,
            "dark loop should lose HF faster: dark change {dark_change}, bright {bright_change}"
        );
        assert!(bright_early.is_finite() && dark_early.is_finite());
        // Body mix changes output but stays finite.
        let mut body = KarplusStrong::new(fs);
        body.set_body_mix(1.0);
        body.pluck(0.8);
        for _ in 0..2000 {
            assert!(body.process(0.0).is_finite());
        }
    }

    #[test]
    fn modal_bank_pitch_harmonicity_and_decay() {
        let fs = 48_000.0f32;
        let mut bank = ModalBank::new(fs);
        bank.harmonic_modes(440.0, 8, 0.0, 1.0, 0.6, 0.2);
        assert_eq!(bank.mode_count(), 8);
        assert!((partial_frequency(440.0, 3, 0.0) - 1320.0).abs() < 1e-3);
        assert!((partial_frequency(440.0, 3, 0.0004) - 1320.0 * (1.0 + 0.0004 * 9.0f32).sqrt()).abs() < 1e-2);
        bank.strike(1.0);
        assert!(bank.is_active());
        let mut buf = Vec::with_capacity(48_000);
        for _ in 0..48_000 {
            let y = bank.process();
            assert!(y.is_finite());
            buf.push(y);
        }
        let f = autocorr_frequency(&buf[2400..22_000], fs, 400.0, 480.0);
        assert!((f - 440.0).abs() < 6.0, "modal fundamental {f}");
        // Harmonic spectrum: significant energy at 880 and 1320 Hz.
        let h1 = dft_mag(&buf[2400..22_000], 440.0, fs);
        let h2 = dft_mag(&buf[2400..22_000], 880.0, fs);
        let h3 = dft_mag(&buf[2400..22_000], 1320.0, fs);
        assert!(h1 > 0.02 && h2 > h1 * 0.1 && h3 > 0.001, "harmonics {h1} {h2} {h3}");
        // Decay: after one T60 (mode 1), level is ~60 dB down (most modes decayed faster).
        let early = rms(&buf[0..4800]);
        let late = rms(&buf[48_000 - 4800..]);
        assert!(late < early * 0.01, "modal decay early {early} late {late}");
        bank.reset();
        assert_eq!(bank.process(), 0.0);
        assert!(!bank.is_active());
        // Inharmonic partial: single mode at stretched frequency.
        let f_inh = partial_frequency(440.0, 8, 0.0005);
        let mut single = ModalBank::new(fs);
        single.set_modes(&[ModalMode::new(f_inh, 2.0, 1.0)]);
        single.strike(1.0);
        let mut b2 = Vec::new();
        for _ in 0..24_000 {
            b2.push(single.process());
        }
        let measured = autocorr_frequency(&b2[2400..22_000], fs, f_inh * 0.8, f_inh * 1.2);
        assert!((measured - f_inh).abs() / f_inh < 0.01, "inharmonic mode {measured} vs {f_inh}");
        // Bell-like custom modes, velocity scaling, add_strike, extreme config.
        let mut bell = ModalBank::new(fs);
        bell.set_modes(&[
            ModalMode::new(660.0, 2.0, 0.5),
            ModalMode::new(1320.0, 1.5, 0.3),
            ModalMode::new(2310.0, 1.0, 0.2),
            ModalMode::new(3520.0, 0.7, 0.1),
        ]);
        bell.strike(0.5);
        assert!(bell.mode_level(0) > 0.2);
        bell.add_strike(0.4);
        assert!(bell.mode_level(0) > 0.4);
        for _ in 0..4800 {
            assert!(bell.process().is_finite());
        }
        let mut weird = ModalBank::new(f32::NAN);
        awkward_modes(&mut weird);
        weird.strike(f32::NAN);
        for _ in 0..100 {
            assert!(weird.process().is_finite());
        }
        let _ = bank.process_with(0.1);
    }

    fn awkward_modes(bank: &mut ModalBank) {
        bank.set_modes(&[
            ModalMode::new(f32::NAN, f32::NAN, f32::NAN),
            ModalMode::new(1e9, 1e9, 1e9),
            ModalMode::new(-100.0, -1.0, -5.0),
        ]);
    }

    #[test]
    fn drums_produce_bounded_physical_outputs() {
        let fs = 48_000.0f32;
        for kind in [DrumKind::Kick, DrumKind::Snare, DrumKind::Tom, DrumKind::HiHat, DrumKind::Clap] {
            let mut drum = DrumModel::new(fs, kind);
            assert_eq!(drum.kind(), kind);
            drum.trigger(1.0);
            assert!(drum.is_active());
            let mut buf = Vec::with_capacity(48_000);
            let mut peak = 0.0f32;
            for _ in 0..48_000 {
                let y = drum.process();
                assert!(y.is_finite(), "{kind:?} non-finite");
                peak = peak.max(y.abs());
                buf.push(y);
            }
            assert!(peak > 0.05 && peak < 1.2, "{kind:?} peak {peak}");
            let early = rms(&buf[0..2400]);
            let late = rms(&buf[43_200..48_000]);
            assert!(late < early * 0.25, "{kind:?} should decay: early {early} late {late}");
            // Retrigger after decay and reset.
            drum.trigger(0.8);
            assert!(drum.is_active());
            let _ = drum.process();
            drum.reset();
            assert!(!drum.is_active());
            assert_eq!(drum.process(), 0.0);
            // Extreme parameters stay finite.
            drum.set_pitch(f32::NAN);
            drum.set_decay(1e9);
            drum.set_tone(f32::NAN);
            drum.trigger(2.0);
            for _ in 0..2000 {
                assert!(drum.process().is_finite());
            }
        }
        // Kick fundamental follows the pitch parameter.
        let mut kick = DrumModel::new(fs, DrumKind::Kick);
        kick.set_pitch(60.0);
        kick.set_decay(0.5);
        kick.trigger(1.0);
        let mut buf = Vec::new();
        for _ in 0..24_000 {
            buf.push(kick.process());
        }
        let f = autocorr_frequency(&buf[4800..20_000], fs, 40.0, 100.0);
        assert!((f - 60.0).abs() < 6.0, "kick fundamental {f}");
        // Snare contains noise above the body frequencies.
        let mut snare = DrumModel::new(fs, DrumKind::Snare);
        snare.trigger(1.0);
        let mut s = Vec::new();
        for _ in 0..24_000 {
            s.push(snare.process());
        }
        let seg = &s[2400..6496];
        assert!(rms(seg) > 0.002, "snare tail rms {}", rms(seg));
        // Broadband wires: average DFT magnitude over 3–6 kHz is substantial.
        let mut hf = 0.0f32;
        let mut n = 0;
        for k in 0..20 {
            hf += dft_mag(seg, 3000.0 + k as f32 * 150.0, fs);
            n += 1;
        }
        hf /= n as f32;
        assert!(hf > 0.00012, "snare high-frequency content {hf}");
        let low = dft_mag(&s[2400..20_000], 190.0, fs);
        assert!(low.is_finite());
        // Two-mass membrane is stable and oscillates around its tuning.
        let mut membrane = TwoMassMembrane::new(fs, 80.0, 0.3);
        membrane.strike(1.0);
        let mut mbuf = Vec::new();
        for _ in 0..24_000 {
            let y = membrane.process();
            assert!(y.is_finite() && y.abs() < 100.0);
            mbuf.push(y);
        }
        assert!(mbuf.iter().any(|v| v.abs() > 0.01));
        assert!(rms(&mbuf[19_200..]) < rms(&mbuf[2400..9600]));
        membrane.strike(f32::NAN);
        assert!(membrane.process().is_finite());
        membrane.reset();
        assert_eq!(membrane.process(), 0.0);
    }

    #[test]
    fn wind_bore_tunes_and_rings_stably() {
        let fs = 48_000.0f32;
        for target in [110.0f32, 220.0, 440.0] {
            let mut bore = WindBore::new(fs);
            bore.set_frequency(target);
            bore.set_decay(1.5);
            bore.set_brightness(0.8);
            bore.set_drive(1.5);
            let mut buf = Vec::new();
            let mut rng = Rng::new(17);
            for i in 0..24_000 {
                let x = if i < 30 { rng.next_bipolar() * 0.5 } else { 0.0 };
                let y = bore.process(x);
                assert!(y.is_finite());
                buf.push(y);
            }
            let f = autocorr_frequency(&buf[4800..22_000], fs, target * 0.8, target * 1.2);
            assert!((f - target).abs() / target < 0.02, "bore target {target}: {f}");
            let peak = buf.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(peak > 0.005 && peak < 10.0, "bore peak {peak}");
            assert!((bore.loop_delay_samples() - fs / target).abs() < 0.05);
        }
        // Sustained loud excitation with saturation remains bounded.
        let mut bore = WindBore::new(fs);
        bore.set_drive(12.0);
        bore.set_decay(8.0);
        let mut peak = 0.0f32;
        for i in 0..48_000 {
            let y = bore.process((TAU * 220.0 * i as f32 / fs).sin() * 4.0);
            assert!(y.is_finite());
            peak = peak.max(y.abs());
        }
        assert!(peak < 20.0, "bore saturated peak {peak}");
        bore.reset();
        assert_eq!(bore.process(0.0), 0.0);
        bore.process(f32::NAN);
        assert!(bore.process(0.0).is_finite());
        let mut nan_bore = WindBore::new(fs);
        nan_bore.set_frequency(f32::NAN);
        nan_bore.set_decay(f32::NAN);
        nan_bore.set_brightness(f32::NAN);
        nan_bore.set_drive(f32::NAN);
        assert!(nan_bore.process(f32::NAN).is_finite());
    }

    #[test]
    fn formant_bank_vowels_and_morphing() {
        let fs = 48_000.0f32;
        let render = |vowel: Vowel, freq: f32| -> f32 {
            let mut bank = FormantBank::new(fs);
            bank.set_vowel(vowel);
            bank.snap_to_target();
            let mut peak = 0.0f32;
            for i in 0..48_000 {
                let x = (TAU * freq * i as f32 / fs).sin();
                let y = bank.process(x);
                assert!(y.is_finite());
                if i > 36_000 {
                    peak = peak.max(y.abs());
                }
            }
            peak
        };
        let a730 = render(Vowel::A, 730.0);
        let i730 = render(Vowel::I, 730.0);
        let i2290 = render(Vowel::I, 2290.0);
        let a2290 = render(Vowel::A, 2290.0);
        assert!(a730 > i730 * 2.0, "A at 730 ({a730}) vs I ({i730})");
        assert!(i2290 > a2290 * 1.8, "I at 2290 ({i2290}) vs A ({a2290})");
        // Morph targets are continuous; smoothing changes current formants smoothly.
        let mut bank = FormantBank::new(fs);
        bank.set_vowel(Vowel::A);
        bank.reset();
        bank.morph(Vowel::A, Vowel::I, 0.0);
        for _ in 0..5000 {
            bank.process(0.1);
        }
        let near_a = bank.current_formants()[0].0;
        assert!((near_a - 730.0).abs() < 5.0, "morph 0 F1 {near_a}");
        bank.morph(Vowel::A, Vowel::I, 1.0);
        for _ in 0..12_000 {
            bank.process(0.1);
        }
        let near_i = bank.current_formants()[0].0;
        assert!((near_i - 270.0).abs() < 10.0, "morph 1 F1 {near_i}");
        bank.morph(Vowel::O, Vowel::U, 0.5);
        let mut peak = 0.0f32;
        for i in 0..24_000 {
            let y = bank.process((TAU * 600.0 * i as f32 / fs).sin());
            assert!(y.is_finite());
            peak = peak.max(y.abs());
        }
        assert!(peak > 0.05 && peak < 3.0, "formant peak {peak}");
        bank.set_formants(&[(500.0, 80.0, 1.0), (1500.0, 100.0, 0.5)]);
        for _ in 0..4800 {
            assert!(bank.process(0.2).is_finite());
        }
        bank.set_smoothing_ms(0.0);
        bank.set_output_gain(1.0);
        bank.reset();
        assert_eq!(bank.process(0.0), 0.0);
        assert_eq!(vowel_formants(Vowel::E).len(), 5);
        assert_eq!(vowel_formants(Vowel::O)[0].0, 570.0);
        assert_eq!(vowel_formants(Vowel::U)[0].0, 300.0);
        bank.process(f32::NAN);
        assert!(bank.process(0.0).is_finite());
        // Extreme custom formants stay stable.
        let mut weird = FormantBank::new(f32::NAN);
        weird.set_formants(&[(1e9, 0.0, 1e9), (f32::NAN, f32::NAN, f32::NAN)]);
        weird.set_smoothing_ms(f32::NAN);
        for _ in 0..1000 {
            assert!(weird.process(1.0).is_finite());
        }
    }

    #[test]
    fn hammer_noise_and_sympathetic_banks() {
        let fs = 48_000.0f32;
        let mut hammer = HammerExcitation::new(fs);
        assert!(!hammer.is_active());
        assert_eq!(hammer.process(), 0.0);
        hammer.set_decay_ms(15.0);
        hammer.set_brightness(0.6);
        hammer.trigger(1.0);
        assert!(hammer.is_active());
        let mut buf = Vec::new();
        let mut peak = 0.0f32;
        for i in 0..24_000 {
            let y = hammer.process();
            assert!(y.is_finite());
            if i < 2400 {
                peak = peak.max(y.abs());
            }
            buf.push(y);
        }
        assert!(peak > 0.02, "hammer peak {peak}");
        assert!(rms(&buf[4800..9600]) < peak * 0.05, "hammer should decay");
        assert!(!hammer.is_active() || rms(&buf[19_200..]) < 1e-4);
        // Retrigger and NaN velocity.
        hammer.trigger(0.5);
        assert!(hammer.process().is_finite());
        hammer.trigger(f32::NAN);
        assert!(!hammer.is_active());
        hammer.reset();
        assert_eq!(hammer.process(), 0.0);
        // Brightness changes HF content.
        let render = |bright: f32| -> Vec<f32> {
            let mut h = HammerExcitation::new(fs);
            h.set_brightness(bright);
            h.set_decay_ms(10.0);
            h.trigger(1.0);
            (0..4800).map(|_| h.process()).collect()
        };
        let bright = render(0.95);
        let dark = render(0.1);
        let seg_b = &bright[240..4800];
        let seg_d = &dark[240..4800];
        let hf = |v: &[f32]| -> f32 {
            let (mut re, mut im) = (0.0f64, 0.0f64);
            for (i, &x) in v.iter().enumerate() {
                let ang = std::f64::consts::TAU * 5000.0 * i as f64 / fs as f64;
                re += x as f64 * ang.cos();
                im += x as f64 * ang.sin();
            }
            re.hypot(im) as f32
        };
        assert!(hf(seg_b) > hf(seg_d) * 2.0, "hammer brightness HF {} vs {}", hf(seg_b), hf(seg_d));
        // Sympathetic bank.
        let mut symp = SympatheticBank::new(fs, 220.0, 8);
        assert_eq!(symp.band_count(), 8);
        symp.set_pedal(0.8);
        let mut out = Vec::new();
        for i in 0..48_000 {
            let x = if i == 0 { 1.0 } else { 0.0 };
            let y = symp.process(x);
            assert!(y.is_finite());
            out.push(y);
        }
        let peak = out.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak > 1e-4, "sympathetic peak {peak}");
        let f = autocorr_frequency(&out[4800..40_000], fs, 180.0, 260.0);
        assert!((f - 220.0).abs() < 15.0, "sympathetic pitch {f}");
        symp.set_pedal(0.0);
        symp.reset();
        assert_eq!(symp.process(1.0), 0.0);
        symp.set_root(330.0);
        symp.set_inharmonicity(0.001);
        symp.set_pedal(1.0);
        for i in 0..4800 {
            assert!(symp.process(if i == 0 { 1.0 } else { 0.0 }).is_finite());
        }
        let bank = ResonatorBank::new(fs, &[(440.0, 20.0, 1.0), (880.0, 20.0, 0.5)]);
        assert_eq!(bank.band_count(), 2);
        let mut bank = bank;
        for _ in 0..1000 {
            assert!(bank.process(0.1).is_finite());
        }
        bank.reset();
        assert_eq!(bank.process(0.0), 0.0);
    }
}
