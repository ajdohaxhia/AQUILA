// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! FFT and spectral building blocks: `realfft` wrapper, window functions, streaming STFT with
//! overlap-add and per-frame spectral modification, windowed-sinc linear-phase FIR design,
//! direct FIR filtering, FFT block convolution and a constant-Q filter bank.
//!
//! # STFT latency
//!
//! [`SpectralProcessor`] analyses the most recent `fft_size` samples whenever a new hop is
//! complete, applies the user closure to the complex spectrum, inverse-transforms, windows,
//! overlap-adds and normalizes by the exact per-position sum of squared windows (`COLA`).
//! The analysis is pre-rolled in whole hops so all overlapping frames cover the first emitted
//! block (this works for any hop up to `fft_size / 2`); the output is delayed by exactly
//! `fft_size - 1` samples (uniform for any block size). Identity processing reconstructs the
//! input to floating-point precision.
//!
//! # FIR
//!
//! Designed FIRs always have an odd number of taps, symmetric impulse response and integer
//! latency `(taps - 1) / 2`. [`FftConvolver`] buffers blocks of `block_size` samples and has
//! exact latency `block_size`; it is intended for longer impulse responses (cabinet IRs,
//! reverb) where direct FIR convolution is too slow.

use std::collections::VecDeque;
use std::f64::consts::PI as PI64;
use std::sync::Arc;

use realfft::num_complex::Complex;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

use crate::filter::{Svf, SvfParams};
use crate::math::{clamp, flush, sanitize, Complex as Response};

/// Complex spectrum sample used by the FFT wrappers and spectral processors.
pub type Complex32 = Complex<f32>;

/// Window function shapes. `window()` returns a periodic (DFT) window; `symmetric_window()`
/// returns the symmetric version used for FIR design.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WindowKind {
    Rectangular,
    Hann,
    Hamming,
    Blackman,
    /// 4-term Blackman-Harris (-92 dB sidelobes).
    BlackmanHarris,
    FlatTop,
    Kaiser(f32),
}

impl Default for WindowKind {
    fn default() -> Self {
        WindowKind::Hann
    }
}

fn bessel_i0_f64(x: f64) -> f64 {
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

fn window_impl(kind: WindowKind, len: usize, periodic: bool) -> Vec<f32> {
    if len == 0 {
        return Vec::new();
    }
    if len == 1 {
        return vec![1.0];
    }
    let denom = if periodic { len as f64 } else { (len - 1) as f64 };
    (0..len)
        .map(|n| {
            let x = n as f64 / denom;
            let p = 2.0 * PI64 * x;
            let w = match kind {
                WindowKind::Rectangular => 1.0,
                WindowKind::Hann => 0.5 - 0.5 * p.cos(),
                WindowKind::Hamming => 0.54 - 0.46 * p.cos(),
                WindowKind::Blackman => 0.42 - 0.5 * p.cos() + 0.08 * (2.0 * p).cos(),
                WindowKind::BlackmanHarris => {
                    0.358_75 - 0.488_29 * p.cos() + 0.141_28 * (2.0 * p).cos() - 0.011_68 * (3.0 * p).cos()
                }
                WindowKind::FlatTop => {
                    0.215_578_95 - 0.416_631_58 * p.cos() + 0.277_263_158 * (2.0 * p).cos()
                        - 0.083_578_947 * (3.0 * p).cos()
                        + 0.006_947_368 * (4.0 * p).cos()
                }
                WindowKind::Kaiser(beta) => {
                    let b = if beta.is_finite() { beta.abs().clamp(0.0, 30.0) as f64 } else { 8.6 };
                    let t = if periodic { 2.0 * x - 1.0 } else { 2.0 * n as f64 / denom - 1.0 };
                    let arg = 1.0 - t * t;
                    bessel_i0_f64(b * arg.max(0.0).sqrt()) / bessel_i0_f64(b)
                }
            };
            w as f32
        })
        .collect()
}

/// Periodic window for spectral analysis / STFT (denominator `len`).
pub fn window(kind: WindowKind, len: usize) -> Vec<f32> {
    window_impl(kind, len, true)
}

/// Symmetric window for FIR design and time-domain use (denominator `len - 1`).
pub fn symmetric_window(kind: WindowKind, len: usize) -> Vec<f32> {
    window_impl(kind, len, false)
}

pub fn hann(len: usize) -> Vec<f32> {
    window(WindowKind::Hann, len)
}

pub fn blackman_harris(len: usize) -> Vec<f32> {
    window(WindowKind::BlackmanHarris, len)
}

pub fn hamming(len: usize) -> Vec<f32> {
    window(WindowKind::Hamming, len)
}

pub fn blackman(len: usize) -> Vec<f32> {
    window(WindowKind::Blackman, len)
}

pub fn flat_top(len: usize) -> Vec<f32> {
    window(WindowKind::FlatTop, len)
}

/// Coherent gain of a window: `sum(w) / N` (the amplitude scaling of a bin-centred tone).
pub fn coherent_gain(w: &[f32]) -> f32 {
    if w.is_empty() {
        return 0.0;
    }
    w.iter().sum::<f32>() / w.len() as f32
}

/// Equivalent noise bandwidth in bins: `N * sum(w^2) / (sum(w))^2`.
pub fn enbw_bins(w: &[f32]) -> f32 {
    let sum: f64 = w.iter().map(|v| *v as f64).sum();
    let sq: f64 = w.iter().map(|v| (*v as f64) * (*v as f64)).sum();
    if sum.abs() < 1e-30 || w.is_empty() { 0.0 } else { (w.len() as f64 * sq / (sum * sum)) as f32 }
}

/// Equivalent noise bandwidth in Hz.
pub fn enbw_hz(w: &[f32], sample_rate: f32) -> f32 {
    if w.is_empty() {
        return 0.0;
    }
    enbw_bins(w) * sample_rate / w.len() as f32
}

// ---------------------------------------------------------------------------------------------
// Real FFT wrapper
// ---------------------------------------------------------------------------------------------

/// Preallocated `realfft` wrapper for real-valued signals.
///
/// Forward transforms are unnormalized (standard DFT scaling); [`inverse`](Self::inverse)
/// divides by the FFT length, so `inverse(forward(x)) == x`. `forward` and `inverse` never
/// allocate after construction.
pub struct RealFft {
    size: usize,
    r2c: Arc<dyn RealToComplex<f32>>,
    c2r: Arc<dyn ComplexToReal<f32>>,
    scratch: Vec<Complex32>,
    time: Vec<f32>,
    freq: Vec<Complex32>,
}

impl std::fmt::Debug for RealFft {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RealFft").field("size", &self.size).finish()
    }
}

impl Clone for RealFft {
    fn clone(&self) -> Self {
        Self {
            size: self.size,
            r2c: Arc::clone(&self.r2c),
            c2r: Arc::clone(&self.c2r),
            scratch: self.scratch.clone(),
            time: self.time.clone(),
            freq: self.freq.clone(),
        }
    }
}

impl RealFft {
    /// Plan an FFT of `size` samples (`size >= 2`). Realfft supports non-power-of-two sizes;
    /// STFT and the convolver work with any size, but power-of-two is recommended.
    pub fn new(size: usize) -> Self {
        let size = size.max(2);
        let mut planner = RealFftPlanner::<f32>::new();
        let r2c = planner.plan_fft_forward(size);
        let c2r = planner.plan_fft_inverse(size);
        let scratch_len = r2c.get_scratch_len().max(c2r.get_scratch_len());
        let complex_len = r2c.complex_len();
        Self {
            size,
            r2c,
            c2r,
            scratch: vec![Complex32::new(0.0, 0.0); scratch_len.max(1)],
            time: vec![0.0; size],
            freq: vec![Complex32::new(0.0, 0.0); complex_len],
        }
    }

    pub fn size(&self) -> usize {
        self.size
    }

    /// Number of complex bins (`size / 2 + 1`).
    pub fn spectrum_len(&self) -> usize {
        self.size / 2 + 1
    }

    /// Forward real FFT. Copies `input` into internal scratch (zero-padded or truncated to
    /// `size`), so the caller's slice is left untouched. `spectrum` should have
    /// [`spectrum_len`](Self::spectrum_len) elements (extra elements are left untouched).
    pub fn forward(&mut self, input: &[f32], spectrum: &mut [Complex32]) {
        let n = self.size;
        let k = self.spectrum_len();
        let m = input.len().min(n);
        for (dst, src) in self.time.iter_mut().zip(input.iter()).take(m) {
            *dst = sanitize(*src);
        }
        self.time[m..].fill(0.0);
        let plan = Arc::clone(&self.r2c);
        let _ = plan.process_with_scratch(&mut self.time, &mut self.freq, &mut self.scratch);
        let out = spectrum.len().min(k);
        spectrum[..out].copy_from_slice(&self.freq[..out]);
    }

    /// Inverse real FFT with `1 / size` normalization. `spectrum` is copied internally, so the
    /// caller's spectrum is left untouched. `output` receives `min(output.len(), size)` samples.
    pub fn inverse(&mut self, spectrum: &[Complex32], output: &mut [f32]) {
        let n = self.size;
        let k = self.spectrum_len();
        let m = spectrum.len().min(k);
        self.freq[..m].copy_from_slice(&spectrum[..m]);
        for slot in &mut self.freq[m..] {
            *slot = Complex32::new(0.0, 0.0);
        }
        // The DC and last bins must be real for a real inverse transform.
        self.freq[0].im = 0.0;
        if k >= 2 {
            self.freq[k - 1].im = 0.0;
        }
        let plan = Arc::clone(&self.c2r);
        let _ = plan.process_with_scratch(&mut self.freq, &mut self.time, &mut self.scratch);
        let scale = 1.0 / n as f32;
        for (dst, src) in output.iter_mut().zip(self.time.iter()).take(n) {
            *dst = *src * scale;
        }
    }

    /// Forward transform returning magnitude per bin into `out` (`out.len()` may be shorter).
    pub fn forward_magnitude(&mut self, input: &[f32], spectrum: &mut [Complex32], out: &mut [f32]) {
        self.forward(input, spectrum);
        for (o, c) in out.iter_mut().zip(spectrum.iter()) {
            *o = c.norm();
        }
    }
}

/// Magnitude of every bin `|X[k]|`.
pub fn magnitude_spectrum(spectrum: &[Complex32]) -> Vec<f32> {
    spectrum.iter().map(|c| c.norm()).collect()
}

/// Magnitude in dB (`20 log10 |X|`) with a floor (e.g. -120 dB).
pub fn magnitude_db(spectrum: &[Complex32], floor_db: f32) -> Vec<f32> {
    let floor = clamp(floor_db, -300.0, 0.0);
    spectrum.iter().map(|c| (20.0 * c.norm().max(1e-12).log10()).max(floor)).collect()
}

/// Frequency of FFT bin `bin` for transform size `fft_size` and sample rate.
pub fn bin_hz(bin: usize, fft_size: usize, sample_rate: f32) -> f32 {
    if fft_size == 0 { 0.0 } else { bin as f32 * sample_rate / fft_size as f32 }
}

/// Nearest FFT bin for a frequency (fractional).
pub fn frequency_bin(freq_hz: f32, fft_size: usize, sample_rate: f32) -> f32 {
    if sample_rate <= 0.0 || fft_size == 0 { 0.0 } else { freq_hz * fft_size as f32 / sample_rate }
}

// ---------------------------------------------------------------------------------------------
// Streaming STFT
// ---------------------------------------------------------------------------------------------

/// Streaming STFT processor with overlap-add and a per-frame spectral modification closure.
///
/// * `fft_size`: power of two >= 16.
/// * `hop_size`: clamped to `1..=fft_size/2`.
/// * `window`: periodic window of length `fft_size`.
///
/// Output latency is exactly `fft_size - 1` samples for any block size. The closure receives
/// the mutable complex spectrum (`fft_size / 2 + 1` bins) at the oversampled analysis rate;
/// typical operations are multiplying bins by gains, zeroing bands, or modifying magnitudes.
/// No allocation happens per sample or per frame after construction.
pub struct SpectralProcessor {
    size: usize,
    hop: usize,
    latency: usize,
    window: Vec<f32>,
    inv_cola: Vec<f32>,
    fft: RealFft,
    ring: Vec<f32>,
    write: usize,
    total: u64,
    pre_roll: usize,
    accum: Vec<f32>,
    frame_in: Vec<f32>,
    frame_out: Vec<f32>,
    spectrum: Vec<Complex32>,
    fifo: VecDeque<f32>,
}

impl std::fmt::Debug for SpectralProcessor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpectralProcessor")
            .field("size", &self.size)
            .field("hop", &self.hop)
            .field("latency", &self.latency)
            .finish()
    }
}

impl SpectralProcessor {
    pub fn new(fft_size: usize, hop_size: usize, window_kind: WindowKind) -> Self {
        let size = fft_size.max(16).next_power_of_two();
        let hop = hop_size.clamp(1, size / 2);
        let w = window(window_kind, size);
        // Per-position COLA normalization: sites p = m*hop + j receive sum_k w[j + k*hop]^2.
        let mut inv_cola = vec![1.0f32; hop];
        for (j, slot) in inv_cola.iter_mut().enumerate() {
            let mut sum = 0.0f64;
            let mut idx = j;
            while idx < size {
                sum += (w[idx] as f64) * (w[idx] as f64);
                idx += hop;
            }
            *slot = if sum > 1e-12 { (1.0 / sum) as f32 } else { 0.0 };
        }
        let fft = RealFft::new(size);
        let spec_len = fft.spectrum_len();
        // Pre-roll the analysis by whole hops so the first emitted real block is covered by all
        // overlapping frames. The first real output appears at input sample fft_size - 1.
        let blocks = size.div_ceil(hop);
        let pre_roll = (blocks - 1) * hop;
        let latency = size - 1;
        Self {
            size,
            hop,
            latency,
            window: w,
            inv_cola,
            fft,
            ring: vec![0.0; size],
            write: pre_roll % size,
            total: pre_roll as u64,
            pre_roll,
            accum: vec![0.0; size],
            frame_in: vec![0.0; size],
            frame_out: vec![0.0; size],
            spectrum: vec![Complex32::new(0.0, 0.0); spec_len],
            fifo: VecDeque::with_capacity(hop + 2),
        }
    }

    pub fn fft_size(&self) -> usize {
        self.size
    }

    pub fn hop_size(&self) -> usize {
        self.hop
    }

    /// Exact latency in samples (`fft_size - 1`, independent of hop and block size).
    pub fn latency_samples(&self) -> usize {
        self.latency
    }

    pub fn spectrum_len(&self) -> usize {
        self.size / 2 + 1
    }

    pub fn reset(&mut self) {
        self.ring.fill(0.0);
        self.write = self.pre_roll % self.size;
        self.total = self.pre_roll as u64;
        self.accum.fill(0.0);
        self.frame_in.fill(0.0);
        self.frame_out.fill(0.0);
        for c in &mut self.spectrum {
            *c = Complex32::new(0.0, 0.0);
        }
        self.fifo.clear();
    }

    fn process_frame(&mut self, modify: &mut dyn FnMut(&mut [Complex32])) {
        let n = self.size;
        for i in 0..n {
            let idx = (self.write + i) % n;
            self.frame_in[i] = self.ring[idx] * self.window[i];
        }
        self.fft.forward(&self.frame_in, &mut self.spectrum);
        modify(&mut self.spectrum);
        self.fft.inverse(&self.spectrum, &mut self.frame_out);
        for i in 0..n {
            self.accum[i] += self.frame_out[i] * self.window[i];
        }
        let hop = self.hop;
        for j in 0..hop {
            let y = self.accum[j] * self.inv_cola[j];
            self.fifo.push_back(flush(y));
        }
        self.accum.copy_within(hop..n, 0);
        self.accum[n - hop..].fill(0.0);
    }

    #[inline]
    fn process_sample(&mut self, x: f32, modify: &mut dyn FnMut(&mut [Complex32])) -> f32 {
        let n = self.size;
        let x = sanitize(x);
        self.ring[self.write] = x;
        self.write = (self.write + 1) % n;
        self.total += 1;
        if self.total >= n as u64 && (self.total - n as u64) % self.hop as u64 == 0 {
            self.process_frame(modify);
        }
        flush(self.fifo.pop_front().unwrap_or(0.0))
    }

    /// Process `input` into `output` (shortest length wins). Output is delayed by
    /// [`latency_samples`](Self::latency_samples).
    pub fn process_block(&mut self, input: &[f32], output: &mut [f32], mut modify: impl FnMut(&mut [Complex32])) {
        let n = input.len().min(output.len());
        for i in 0..n {
            output[i] = self.process_sample(input[i], &mut modify);
        }
    }

    /// In-place processing: reads each input sample before overwriting it with the output.
    pub fn process_in_place(&mut self, buffer: &mut [f32], mut modify: impl FnMut(&mut [Complex32])) {
        for i in 0..buffer.len() {
            let x = buffer[i];
            buffer[i] = self.process_sample(x, &mut modify);
        }
    }
}

/// Process a whole signal offline with an STFT closure and return the aligned output
/// (latency removed, length equal to `input.len()`). This is a convenience wrapper around
/// [`SpectralProcessor::process_block`] that allocates; fine for offline analysis/rendering.
pub fn stft_process_offline(
    input: &[f32],
    fft_size: usize,
    hop_size: usize,
    window_kind: WindowKind,
    mut modify: impl FnMut(&mut [Complex32]),
) -> Vec<f32> {
    let mut processor = SpectralProcessor::new(fft_size, hop_size, window_kind);
    let latency = processor.latency_samples();
    let mut raw = vec![0.0f32; input.len() + latency];
    let mut padded = vec![0.0f32; input.len() + latency];
    padded[..input.len()].copy_from_slice(input);
    processor.process_block(&padded, &mut raw, &mut modify);
    raw[latency..latency + input.len()].to_vec()
}

// ---------------------------------------------------------------------------------------------
// Linear-phase FIR design and direct filtering
// ---------------------------------------------------------------------------------------------

#[inline]
fn sinc_f64(x: f64) -> f64 {
    if x.abs() < 1e-12 {
        1.0
    } else {
        let p = PI64 * x;
        p.sin() / p
    }
}

fn odd_taps(taps: usize) -> usize {
    let t = taps.max(3);
    if t % 2 == 0 { t + 1 } else { t }
}

fn lowpass_unity(taps: usize, cutoff_hz: f32, sample_rate: f32, window_kind: WindowKind) -> Vec<f32> {
    let taps = odd_taps(taps);
    let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
    let fc = clamp(cutoff_hz, 0.5, 0.49 * fs) as f64 / fs as f64;
    let m = (taps - 1) as f64 * 0.5;
    let w = symmetric_window(window_kind, taps);
    let mut h: Vec<f64> = (0..taps)
        .map(|n| {
            let x = n as f64 - m;
            2.0 * fc * sinc_f64(2.0 * fc * x) * w[n] as f64
        })
        .collect();
    let sum: f64 = h.iter().sum();
    if sum.abs() > 1e-12 {
        for v in &mut h {
            *v /= sum;
        }
    }
    h.into_iter().map(|v| v as f32).collect()
}

/// Windowed-sinc linear-phase low-pass. Returns an odd number of taps (even requests are
/// rounded up) with symmetric coefficients and unity DC gain.
pub fn design_lowpass(taps: usize, cutoff_hz: f32, sample_rate: f32, window_kind: WindowKind) -> Vec<f32> {
    lowpass_unity(taps, cutoff_hz, sample_rate, window_kind)
}

/// Kaiser-windowed low-pass convenience (`beta` typically 7..10 for 70–100 dB stopband).
pub fn design_lowpass_kaiser(taps: usize, cutoff_hz: f32, sample_rate: f32, beta: f32) -> Vec<f32> {
    design_lowpass(taps, cutoff_hz, sample_rate, WindowKind::Kaiser(beta))
}

/// Linear-phase high-pass via spectral inversion of the unity-gain low-pass.
pub fn design_highpass(taps: usize, cutoff_hz: f32, sample_rate: f32, window_kind: WindowKind) -> Vec<f32> {
    let mut h = lowpass_unity(taps, cutoff_hz, sample_rate, window_kind);
    for v in &mut h {
        *v = -*v;
    }
    let mid = h.len() / 2;
    h[mid] += 1.0;
    h
}

/// Linear-phase band-pass: difference of two unity-gain low-passes at `high_hz` and `low_hz`.
pub fn design_bandpass(taps: usize, low_hz: f32, high_hz: f32, sample_rate: f32, window_kind: WindowKind) -> Vec<f32> {
    let (lo, hi) = if low_hz <= high_hz { (low_hz, high_hz) } else { (high_hz, low_hz) };
    let lp_hi = lowpass_unity(taps, hi, sample_rate, window_kind);
    let lp_lo = lowpass_unity(taps, lo, sample_rate, window_kind);
    lp_hi.iter().zip(lp_lo.iter()).map(|(a, b)| a - b).collect()
}

/// Linear-phase band-stop (notch) built as the complement of a band-pass.
pub fn design_bandstop(taps: usize, low_hz: f32, high_hz: f32, sample_rate: f32, window_kind: WindowKind) -> Vec<f32> {
    let mut h = design_bandpass(taps, low_hz, high_hz, sample_rate, window_kind);
    for v in &mut h {
        *v = -*v;
    }
    let mid = h.len() / 2;
    h[mid] += 1.0;
    h
}

/// Direct-form FIR filter with a ring-buffer history. For odd-length symmetric (linear-phase)
/// taps the latency is `(taps.len() - 1) / 2`. Allocation happens once in [`new`](Self::new).
#[derive(Clone, Debug)]
pub struct FirFilter {
    taps: Vec<f32>,
    hist: Vec<f32>,
    write: usize,
}

impl FirFilter {
    /// Build from arbitrary taps (empty taps are treated as identity `[1.0]`).
    pub fn new(taps: &[f32]) -> Self {
        let taps: Vec<f32> = if taps.is_empty() { vec![1.0] } else { taps.iter().map(|v| sanitize(*v)).collect() };
        let len = taps.len();
        Self { taps, hist: vec![0.0; len], write: 0 }
    }

    pub fn lowpass(taps: usize, cutoff_hz: f32, sample_rate: f32, window_kind: WindowKind) -> Self {
        Self::new(&design_lowpass(taps, cutoff_hz, sample_rate, window_kind))
    }

    pub fn highpass(taps: usize, cutoff_hz: f32, sample_rate: f32, window_kind: WindowKind) -> Self {
        Self::new(&design_highpass(taps, cutoff_hz, sample_rate, window_kind))
    }

    pub fn taps(&self) -> &[f32] {
        &self.taps
    }

    pub fn len(&self) -> usize {
        self.taps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.taps.is_empty()
    }

    /// Group delay payload for odd-length symmetric (linear-phase) taps; callers using
    /// arbitrary non-symmetric taps should not rely on it for alignment.
    pub fn latency_samples(&self) -> usize {
        (self.taps.len() - 1) / 2
    }

    pub fn reset(&mut self) {
        self.hist.fill(0.0);
        self.write = 0;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let len = self.taps.len();
        // Advance and store the newest sample.
        self.write = (self.write + 1) % len;
        self.hist[self.write] = sanitize(x);
        let mut acc = 0.0f64;
        let mut idx = self.write;
        for &t in &self.taps {
            acc += t as f64 * self.hist[idx] as f64;
            idx = if idx == 0 { len - 1 } else { idx - 1 };
        }
        let y = acc as f32;
        if y.is_finite() { flush(y) } else { 0.0 }
    }

    pub fn process_block(&mut self, input: &[f32], output: &mut [f32]) {
        for (i, &x) in input.iter().enumerate() {
            if let Some(o) = output.get_mut(i) {
                *o = self.process(x);
            }
        }
    }

    pub fn process_in_place(&mut self, buffer: &mut [f32]) {
        for x in buffer.iter_mut() {
            *x = self.process(*x);
        }
    }

    /// Analytic frequency response (including the filter's linear phase delay).
    pub fn response(&self, freq_hz: f32, sample_rate: f32) -> Response {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate as f64 } else { 48_000.0 };
        let w = 2.0 * PI64 * if freq_hz.is_finite() { freq_hz as f64 } else { 0.0 } / fs;
        let mut re = 0.0f64;
        let mut im = 0.0f64;
        for (k, &t) in self.taps.iter().enumerate() {
            let ang = w * k as f64;
            re += t as f64 * ang.cos();
            im -= t as f64 * ang.sin();
        }
        Response::new(re, im)
    }
}

// ---------------------------------------------------------------------------------------------
// FFT block convolution
// ---------------------------------------------------------------------------------------------

/// Overlap-add FFT convolver for longer impulse responses.
///
/// The impulse response is transformed once at construction. Input is processed in blocks of
/// `block_size` samples (power of two, 16..=4096); the output is delayed by exactly
/// `block_size` samples. Arbitrary block lengths can be passed to [`process_block`](Self::process_block);
/// the streaming state is sample-accurate. Allocation-free per sample after construction.
#[derive(Clone, Debug)]
pub struct FftConvolver {
    block_size: usize,
    fft_size: usize,
    fft: RealFft,
    ir_fft: Vec<Complex32>,
    input_buf: Vec<f32>,
    pos: usize,
    accum: Vec<f32>,
    spectrum: Vec<Complex32>,
    time_out: Vec<f32>,
    fifo: VecDeque<f32>,
    last_out: f32,
    ir_len: usize,
}

impl FftConvolver {
    /// `block_size` is rounded to a power of two in `16..=4096`. An empty IR is treated as
    /// identity `[1.0]`.
    pub fn new(impulse_response: &[f32], block_size: usize) -> Self {
        let b = block_size.max(16).next_power_of_two().min(4096);
        let ir: Vec<f32> = if impulse_response.is_empty() {
            vec![1.0]
        } else {
            impulse_response.iter().map(|v| sanitize(*v)).collect()
        };
        let fft_size = (ir.len() + b - 1).next_power_of_two().max(b);
        let mut fft = RealFft::new(fft_size);
        let spec_len = fft.spectrum_len();
        let mut ir_padded = vec![0.0f32; fft_size];
        let copy_len = ir.len().min(fft_size);
        ir_padded[..copy_len].copy_from_slice(&ir[..copy_len]);
        let mut ir_fft = vec![Complex32::new(0.0, 0.0); spec_len];
        fft.forward(&ir_padded, &mut ir_fft);
        Self {
            block_size: b,
            fft_size,
            fft,
            ir_fft,
            input_buf: vec![0.0; b],
            pos: 0,
            accum: vec![0.0; fft_size],
            spectrum: vec![Complex32::new(0.0, 0.0); spec_len],
            time_out: vec![0.0; fft_size],
            fifo: VecDeque::with_capacity(b + 2),
            last_out: 0.0,
            ir_len: ir.len(),
        }
    }

    pub fn with_default_block(impulse_response: &[f32]) -> Self {
        Self::new(impulse_response, 256)
    }

    pub fn block_size(&self) -> usize {
        self.block_size
    }

    pub fn fft_size(&self) -> usize {
        self.fft_size
    }

    pub fn ir_len(&self) -> usize {
        self.ir_len
    }

    /// Exact latency in samples (equal to `block_size`).
    pub fn latency_samples(&self) -> usize {
        self.block_size
    }

    pub fn reset(&mut self) {
        self.input_buf.fill(0.0);
        self.pos = 0;
        self.accum.fill(0.0);
        for c in &mut self.spectrum {
            *c = Complex32::new(0.0, 0.0);
        }
        self.time_out.fill(0.0);
        self.fifo.clear();
        self.last_out = 0.0;
    }

    fn run_block(&mut self) {
        let n = self.fft_size;
        let b = self.block_size;
        self.fft.forward(&self.input_buf, &mut self.spectrum);
        for (s, h) in self.spectrum.iter_mut().zip(self.ir_fft.iter()) {
            let re = s.re * h.re - s.im * h.im;
            let im = s.re * h.im + s.im * h.re;
            s.re = re;
            s.im = im;
        }
        self.fft.inverse(&self.spectrum, &mut self.time_out);
        for i in 0..n {
            self.accum[i] += self.time_out[i];
        }
        for j in 0..b {
            self.fifo.push_back(flush(self.accum[j]));
        }
        self.accum.copy_within(b..n, 0);
        self.accum[n - b..].fill(0.0);
    }

    #[inline]
    pub fn process_sample(&mut self, x: f32) -> f32 {
        let x = sanitize(x);
        self.input_buf[self.pos] = x;
        self.pos += 1;
        if self.pos >= self.block_size {
            self.pos = 0;
            self.run_block();
        }
        let ready = self.fifo.pop_front().unwrap_or(0.0);
        let out = self.last_out;
        self.last_out = ready;
        if out.is_finite() { flush(out) } else { 0.0 }
    }

    /// Process `input` into `output` (shortest length wins); output is delayed by `block_size`.
    pub fn process_block(&mut self, input: &[f32], output: &mut [f32]) {
        let n = input.len().min(output.len());
        for i in 0..n {
            output[i] = self.process_sample(input[i]);
        }
    }

    pub fn process_in_place(&mut self, buffer: &mut [f32]) {
        for i in 0..buffer.len() {
            let x = buffer[i];
            buffer[i] = self.process_sample(x);
        }
    }

    /// Process the entire buffer offline and return the convolution delayed by
    /// `latency_samples()` (length `input.len() + latency`). Allocates; for tests/rendering.
    pub fn convolve_delayed(&mut self, input: &[f32]) -> Vec<f32> {
        let mut in_owned = vec![0.0f32; input.len() + self.block_size];
        in_owned[..input.len()].copy_from_slice(input);
        let mut out = vec![0.0f32; in_owned.len()];
        self.process_block(&in_owned, &mut out);
        out
    }
}

// ---------------------------------------------------------------------------------------------
// Constant-Q bank
// ---------------------------------------------------------------------------------------------

/// Constant-Q filter bank (TPT SVF band-pass resonators with `Q = 1 / (2^(1/B) - 1)`).
/// Levels are smoothed with a one-pole follower for stable spectral displays.
/// Construction allocates; processing `N` bands is `O(N)` per sample and allocation-free.
#[derive(Clone, Debug)]
pub struct ConstantQBank {
    sample_rate: f32,
    centers: Vec<f32>,
    svfs: Vec<Svf>,
    params: Vec<SvfParams>,
    gains: Vec<f32>,
    levels: Vec<f32>,
    smooth_coeff: f32,
}

impl ConstantQBank {
    /// Log-spaced bands from `fmin` to `fmax` at `bands_per_octave` (1..=48), with smoothed
    /// magnitude levels (`smoothing_ms` one-pole time constant).
    pub fn new(sample_rate: f32, fmin_hz: f32, fmax_hz: f32, bands_per_octave: usize, smoothing_ms: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        let fmin = clamp(fmin_hz, 10.0, 0.45 * fs);
        let fmax = clamp(fmax_hz.max(fmin), fmin, 0.45 * fs);
        let bpo = bands_per_octave.clamp(1, 48);
        let q = 1.0 / (2.0f32.powf(1.0 / bpo as f32) - 1.0);
        let k = 1.0 / q;
        let mut centers = Vec::new();
        let mut svfs = Vec::new();
        let mut params = Vec::new();
        let mut gains = Vec::new();
        let mut f = fmin;
        while f <= fmax * 1.0001 {
            centers.push(f);
            svfs.push(Svf::new());
            params.push(SvfParams::new(fs, f, q));
            gains.push(k);
            f *= 2.0f32.powf(1.0 / bpo as f32);
        }
        let sm = clamp(smoothing_ms, 0.0, 5000.0);
        let smooth_coeff = if sm <= 0.0 {
            1.0
        } else {
            let samples = (sm as f64 * 0.001 * fs as f64).max(1.0);
            (1.0 - (-1.0 / samples).exp()) as f32
        };
        let n = centers.len();
        Self { sample_rate: fs, centers, svfs, params, gains, levels: vec![0.0; n], smooth_coeff }
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn bands(&self) -> usize {
        self.centers.len()
    }

    pub fn frequencies(&self) -> &[f32] {
        &self.centers
    }

    pub fn smoothing_coeff(&self) -> f32 {
        self.smooth_coeff
    }

    /// Process one sample through every band.
    pub fn process(&mut self, x: f32) {
        let x = sanitize(x);
        for i in 0..self.centers.len() {
            let o = self.svfs[i].process_with(x, &self.params[i]);
            let mag = (o.band * self.gains[i]).abs();
            self.levels[i] = flush(self.levels[i] + self.smooth_coeff * (mag - self.levels[i]));
        }
    }

    /// Process a block of samples.
    pub fn process_block(&mut self, input: &[f32]) {
        for &x in input {
            self.process(x);
        }
    }

    /// Smoothed magnitude per band (linear; 0..~1 for a centred unit sine).
    pub fn levels(&self) -> &[f32] {
        &self.levels
    }

    /// Smoothed levels in dB with a floor (e.g. -120 dB).
    pub fn levels_db(&self, floor_db: f32) -> Vec<f32> {
        let floor = clamp(floor_db, -300.0, 0.0);
        self.levels.iter().map(|v| (20.0 * v.max(1e-12).log10()).max(floor)).collect()
    }

    pub fn reset(&mut self) {
        for s in &mut self.svfs {
            s.reset();
        }
        self.levels.fill(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::lin_to_db;
    use std::f32::consts::TAU;

    #[test]
    fn windows_have_expected_properties() {
        let n = 1024;
        let h = hann(n);
        assert_eq!(h.len(), n);
        assert!((h[0] - 0.0).abs() < 1e-6);
        assert!((h[n / 2] - 1.0).abs() < 1e-5);
        assert!((coherent_gain(&h) - 0.5).abs() < 0.005);
        assert!((enbw_bins(&h) - 1.5).abs() < 0.02, "hann enbw {}", enbw_bins(&h));
        let bh = blackman_harris(n);
        assert!((coherent_gain(&bh) - 0.35875).abs() < 0.002, "bh gain {}", coherent_gain(&bh));
        assert!(bh[0].abs() < 1e-4);
        let hamming = hamming(n);
        assert!((hamming[0] - 0.08).abs() < 1e-4);
        assert!((coherent_gain(&hamming) - 0.54).abs() < 0.005);
        let bh_periodic = window(WindowKind::BlackmanHarris, 4);
        assert_eq!(bh_periodic.len(), 4);
        // Symmetric windows are symmetric; periodic Hann does not mirror exactly (shifted).
        let hs = symmetric_window(WindowKind::Hann, 257);
        for i in 0..257 {
            assert!((hs[i] - hs[256 - i]).abs() < 1e-6);
        }
        let rect = window(WindowKind::Rectangular, 8);
        assert!(rect.iter().all(|v| *v == 1.0));
        let k = symmetric_window(WindowKind::Kaiser(8.6), 129);
        assert!((k[64] - 1.0).abs() < 1e-5);
        assert!(k[0] > 0.0 && k[0] < 0.01);
        assert_eq!(window(WindowKind::Hann, 0).len(), 0);
        assert_eq!(window(WindowKind::Hann, 1), vec![1.0]);
        let ft = flat_top(64);
        assert_eq!(ft.len(), 64);
        assert!(ft.iter().all(|v| v.is_finite()));
        let _ = enbw_hz(&h, 48_000.0);
        let _ = blackman(32);
        let _ = WindowKind::default();
    }

    #[test]
    fn realfft_roundtrip_and_magnitudes() {
        let mut fft = RealFft::new(1024);
        assert_eq!(fft.size(), 1024);
        assert_eq!(fft.spectrum_len(), 513);
        let fs = 48_000.0f32;
        let freq = 1500.0f32;
        let mut input = vec![0.0f32; 1024];
        for (i, x) in input.iter_mut().enumerate() {
            *x = (TAU * freq * i as f32 / fs).sin();
        }
        let mut spec = vec![Complex32::new(0.0, 0.0); 513];
        fft.forward(&input, &mut spec);
        // 1500 Hz is bin 32; single-sided sine amplitude -> |X| = N/2.
        let mag = magnitude_spectrum(&spec);
        assert!((mag[32] - 512.0).abs() < 2.0, "peak bin {}", mag[32]);
        let max_bin = mag.iter().enumerate().max_by(|a, b| a.1.partial_cmp(b.1).unwrap()).unwrap().0;
        assert_eq!(max_bin, 32);
        let db = magnitude_db(&spec, -120.0);
        assert!((db[32] - 54.185).abs() < 0.1, "peak dB {}", db[32]);
        assert!(db[33] < 20.0);
        let mut reconstructed = vec![0.0f32; 1024];
        fft.inverse(&spec, &mut reconstructed);
        let max_err = input.iter().zip(reconstructed.iter()).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert!(max_err < 1e-4, "roundtrip error {max_err}");
        // Forward leaves caller input untouched.
        assert_eq!(input[32], (TAU * freq * 32.0 / fs).sin());
        // Zero input gives zero spectrum / output; NaNs are sanitised.
        let bad = vec![f32::NAN; 1024];
        fft.forward(&bad, &mut spec);
        assert!(spec.iter().all(|c| c.re.is_finite() && c.im.is_finite()));
        // Non-power-of-two size works too.
        let mut odd = RealFft::new(100);
        let mut s2 = vec![Complex32::new(0.0, 0.0); odd.spectrum_len()];
        let mut o2 = vec![0.0f32; 100];
        let inp: Vec<f32> = (0..100).map(|i| i as f32 * 0.01).collect();
        odd.forward(&inp, &mut s2);
        odd.inverse(&s2, &mut o2);
        assert!(o2.iter().zip(inp.iter()).all(|(a, b)| (a - b).abs() < 1e-4));
        assert!((bin_hz(32, 1024, fs) - 1500.0).abs() < 1e-3);
        assert!((frequency_bin(1500.0, 1024, fs) - 32.0).abs() < 1e-4);
        let _ = fft.forward_magnitude(&inp, &mut vec![Complex32::new(0.0, 0.0); 51], &mut vec![0.0; 51]);
    }

    #[test]
    fn fir_design_is_linear_phase_and_shaped() {
        let fs = 48_000.0f32;
        let h = design_lowpass(129, 4000.0, fs, WindowKind::Kaiser(8.6));
        assert_eq!(h.len(), 129);
        // Symmetric -> linear phase.
        for i in 0..129 {
            assert!((h[i] - h[128 - i]).abs() < 1e-6, "tap symmetry at {i}");
        }
        let lp = FirFilter::new(&h);
        assert_eq!(lp.latency_samples(), 64);
        let g1 = lp.response(500.0, fs).magnitude_db();
        let gc = lp.response(4000.0, fs).magnitude_db();
        let gstop = lp.response(12_000.0, fs).magnitude_db();
        assert!(g1.abs() < 0.15, "passband {g1}");
        assert!((gc + 6.0).abs() < 1.2, "cutoff {gc}");
        assert!(gstop < -60.0, "stopband {gstop}");
        // Impulse response = taps; output delayed by latency for a symmetric FIR.
        let mut f = FirFilter::new(&h);
        let mut out = Vec::new();
        for i in 0..400 {
            let x = if i == 10 { 1.0 } else { 0.0 };
            out.push(f.process(x));
        }
        let mut max_err = 0.0f32;
        for k in 0..129 {
            max_err = max_err.max((out[10 + k] - h[k]).abs());
        }
        assert!(max_err < 1e-5, "impulse response error {max_err}");
        // High-pass and band-pass.
        let hp = FirFilter::new(&design_highpass(129, 4000.0, fs, WindowKind::Kaiser(8.6)));
        assert!(hp.response(300.0, fs).magnitude_db() < -60.0, "hp low {}", hp.response(300.0, fs).magnitude_db());
        assert!(hp.response(12_000.0, fs).magnitude_db().abs() < 0.3);
        let bp = FirFilter::new(&design_bandpass(161, 2000.0, 4000.0, fs, WindowKind::Kaiser(8.6)));
        assert!(
            bp.response(3000.0, fs).magnitude_db().abs() < 0.3,
            "bp pass {}",
            bp.response(3000.0, fs).magnitude_db()
        );
        assert!(bp.response(300.0, fs).magnitude_db() < -50.0);
        assert!(bp.response(12_000.0, fs).magnitude_db() < -50.0);
        let bs = FirFilter::new(&design_bandstop(161, 2000.0, 4000.0, fs, WindowKind::Kaiser(8.6)));
        assert!(bs.response(300.0, fs).magnitude_db().abs() < 0.3);
        assert!(bs.response(12_000.0, fs).magnitude_db().abs() < 0.3);
        assert!(bs.response(3000.0, fs).magnitude_db() < -50.0);
        // Even tap request rounds up to odd, non-finite samples sanitised, reset works.
        assert_eq!(design_lowpass(128, 1000.0, fs, WindowKind::Hann).len(), 129);
        let mut f = FirFilter::new(&[1.0, 0.5, 0.25]);
        f.process(f32::NAN);
        assert!(f.process(0.0).is_finite());
        f.reset();
        assert_eq!(f.process(0.0), 0.0);
        let empty = FirFilter::new(&[]);
        assert_eq!(empty.len(), 1);
        assert_eq!(empty.taps(), &[1.0]);
        let _ = design_lowpass_kaiser(65, 2000.0, fs, 7.0);
        // Time-domain low-pass attenuates highs (separate filter instances for each tone).
        let mut lp_low = FirFilter::new(&h);
        let mut lp_high = FirFilter::new(&h);
        let mut peak_low = 0.0f32;
        let mut peak_high = 0.0f32;
        for i in 0..4800 {
            let low = (TAU * 500.0 * i as f32 / fs).sin();
            let high = (TAU * 12_000.0 * i as f32 / fs).sin();
            let yl = lp_low.process(low);
            let yh = lp_high.process(high);
            if i > 1000 {
                peak_low = peak_low.max(yl.abs());
                peak_high = peak_high.max(yh.abs());
            }
        }
        assert!(peak_low > 0.9, "low {peak_low}");
        assert!(peak_high < 0.005, "high {peak_high}");
    }

    #[test]
    fn spectral_processor_identity_reconstructs_with_exact_latency() {
        let fs = 48_000.0f32;
        for (n, hop) in [(256usize, 64usize), (512, 128), (1024, 256)] {
            let mut sp = SpectralProcessor::new(n, hop, WindowKind::Hann);
            assert_eq!(sp.latency_samples(), n - 1);
            assert_eq!(sp.fft_size(), n);
            let input: Vec<f32> = (0..3000)
                .map(|i| 0.4 * (TAU * 440.0 * i as f32 / fs).sin() + 0.2 * (TAU * 3100.0 * i as f32 / fs).sin())
                .collect();
            let mut out = vec![0.0f32; input.len()];
            sp.process_block(&input, &mut out, |_spec| {});
            // First latency samples are zeros; after that out[i] == input[i - latency].
            for i in 0..(n - 1) {
                assert!(out[i].abs() < 1e-6, "startup nonzero at {i}: {}", out[i]);
            }
            let mut max_err = 0.0f32;
            for i in (n - 1)..input.len() {
                max_err = max_err.max((out[i] - input[i - (n - 1)]).abs());
            }
            assert!(max_err < 2e-4, "n={n} hop={hop} identity error {max_err}");
            // In-place gives identical results.
            let mut buf = input.clone();
            let mut sp2 = SpectralProcessor::new(n, hop, WindowKind::Hann);
            sp2.process_in_place(&mut buf, |_spec| {});
            let mut max_diff = 0.0f32;
            for i in 0..input.len() {
                max_diff = max_diff.max((buf[i] - out[i]).abs());
            }
            assert!(max_diff < 1e-7, "in-place diff {max_diff}");
        }
        // Arbitrary block sizes and exact impulse latency.
        let n = 256usize;
        let latency = n - 1;
        let mut sp = SpectralProcessor::new(n, 64, WindowKind::Hann);
        let input: Vec<f32> = (0..1500).map(|i| if i == 100 { 1.0 } else { 0.0 }).collect();
        let mut out = vec![0.0f32; input.len()];
        // Feed in odd chunk sizes 1, 7, 137.
        let chunks = [1usize, 7, 137];
        let mut pos = 0;
        let mut ci = 0;
        while pos < input.len() {
            let len = chunks[ci % chunks.len()].min(input.len() - pos);
            sp.process_block(&input[pos..pos + len], &mut out[pos..pos + len], |_| {});
            pos += len;
            ci += 1;
        }
        let peak_idx = out.iter().enumerate().max_by(|a, b| a.1.abs().partial_cmp(&b.1.abs()).unwrap()).unwrap().0;
        assert_eq!(peak_idx, 100 + latency, "impulse peak at {peak_idx}");
        assert!((out[peak_idx] - 1.0).abs() < 1e-3);
        sp.reset();
        let zeros = [0.0f32; 300];
        let mut zero_out = [0.0f32; 300];
        sp.process_block(&zeros, &mut zero_out, |_| {});
        assert!(zero_out.iter().all(|v| v.abs() < 1e-7));
        assert_eq!(sp.hop_size(), 64);
        assert_eq!(sp.spectrum_len(), 129);
        // Non-power-of-two FFT size rounds up to a power of two.
        assert_eq!(SpectralProcessor::new(300, 64, WindowKind::Hann).fft_size(), 512);
    }

    #[test]
    fn spectral_processor_modifies_bands_and_stays_finite() {
        let fs = 48_000.0f32;
        let n = 512usize;
        let hop = 128usize;
        let latency = n - 1;
        let mut sp = SpectralProcessor::new(n, hop, WindowKind::Hann);
        let cutoff_bin = 30; // 30 bins * 48000/512 ≈ 2812 Hz
        let mut buf: Vec<f32> = (0..8192).map(|i| (TAU * 6000.0 * i as f32 / fs).sin()).collect();
        sp.process_in_place(&mut buf, |spec| {
            for (k, c) in spec.iter_mut().enumerate() {
                if k > cutoff_bin {
                    c.re = 0.0;
                    c.im = 0.0;
                }
            }
        });
        let tail = &buf[latency + 1024..];
        let peak_high = tail.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak_high < 0.01, "6 kHz not removed: {peak_high}");
        // Low tone passes.
        let mut sp2 = SpectralProcessor::new(n, hop, WindowKind::Hann);
        let mut buf2: Vec<f32> = (0..8192).map(|i| (TAU * 1000.0 * i as f32 / fs).sin()).collect();
        sp2.process_in_place(&mut buf2, |spec| {
            for (k, c) in spec.iter_mut().enumerate() {
                if k > cutoff_bin {
                    c.re = 0.0;
                    c.im = 0.0;
                }
            }
        });
        let peak_low = buf2[latency + 1024..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak_low > 0.9, "1 kHz removed: {peak_low}");
        // Offline helper aligns latency away.
        let input: Vec<f32> = (0..2048).map(|i| (TAU * 500.0 * i as f32 / fs).sin()).collect();
        let out = stft_process_offline(&input, 256, 64, WindowKind::Hann, |_| {});
        assert_eq!(out.len(), input.len());
        let err = out[300..].iter().zip(input[300..].iter()).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert!(err < 2e-3, "offline error {err}");
        let _ = lin_to_db(0.5);
    }

    #[test]
    fn fft_convolver_matches_direct_convolution_with_exact_latency() {
        let ir = [1.0f32, 0.5, -0.25, 0.125, 0.0, 0.0625];
        let mut conv = FftConvolver::new(&ir, 16);
        let latency = conv.latency_samples();
        assert_eq!(latency, 16);
        // Impulse response appears at p + latency.
        let mut out = Vec::new();
        for i in 0..120 {
            let x = if i == 5 { 1.0 } else { 0.0 };
            out.push(conv.process_sample(x));
        }
        for (k, &tap) in ir.iter().enumerate() {
            assert!((out[5 + latency + k] - tap).abs() < 1e-5, "tap {k}: {} vs {tap}", out[5 + latency + k]);
        }
        assert!(out[..5 + latency].iter().all(|v| v.abs() < 1e-6));
        // Random signal vs direct convolution.
        let mut rng = crate::math::Rng::new(99);
        let input: Vec<f32> = (0..500).map(|_| rng.next_bipolar() * 0.5).collect();
        let mut fast = FftConvolver::new(&ir, 32);
        let mut fast_out = vec![0.0f32; input.len()];
        fast.process_block(&input, &mut fast_out);
        let lat = fast.latency_samples();
        let mut max_err = 0.0f32;
        for i in 0..input.len() {
            let n = i as isize - lat as isize;
            let mut direct = 0.0f32;
            for (k, &tap) in ir.iter().enumerate() {
                let idx = n - k as isize;
                if idx >= 0 && (idx as usize) < input.len() {
                    direct += input[idx as usize] * tap;
                }
            }
            max_err = max_err.max((fast_out[i] - direct).abs());
        }
        assert!(max_err < 2e-5, "fft convolver error {max_err}");
        // In-place, arbitrary block size and reset.
        let mut buf = input.clone();
        let mut c2 = FftConvolver::new(&ir, 16);
        for chunk in buf.chunks_mut(7) {
            c2.process_in_place(chunk);
        }
        let mut c3 = FftConvolver::new(&ir, 16);
        let mut out3 = vec![0.0f32; input.len()];
        for chunk_i in 0..(input.len() + 6) / 7 {
            let start = chunk_i * 7;
            let end = (start + 7).min(input.len());
            c3.process_block(&input[start..end], &mut out3[start..end]);
        }
        assert!(buf.iter().zip(out3.iter()).all(|(a, b)| (a - b).abs() < 1e-6));
        c2.reset();
        assert_eq!(c2.process_sample(0.0), 0.0);
        assert_eq!(c2.block_size(), 16);
        // Empty IR is identity; long IR works; block size rounds to power of two.
        let mut identity = FftConvolver::new(&[], 16);
        let mut o = vec![0.0f32; 40];
        for i in 0..40 {
            o[i] = identity.process_sample(if i == 3 { 0.75 } else { 0.0 });
        }
        assert!((o[3 + 16] - 0.75).abs() < 1e-6);
        assert_eq!(FftConvolver::new(&[1.0], 100).block_size(), 128);
        let long_ir: Vec<f32> = (0..1000).map(|i| if i == 0 { 1.0 } else { 0.0 }).collect();
        let mut lc = FftConvolver::new(&long_ir, 64);
        assert!(lc.fft_size() >= 1024);
        assert_eq!(lc.ir_len(), 1000);
        let _ = lc.convolve_delayed(&input[..20]);
    }

    #[test]
    fn constant_q_bank_peaks_at_band_center() {
        let fs = 48_000.0f32;
        let mut bank = ConstantQBank::new(fs, 100.0, 3200.0, 6, 20.0);
        assert!(bank.bands() >= 30);
        // 200 Hz is exactly band 6.
        let freqs = bank.frequencies().to_vec();
        let target = freqs
            .iter()
            .enumerate()
            .min_by(|a, b| (a.1 - 200.0).abs().partial_cmp(&(b.1 - 200.0).abs()).unwrap())
            .unwrap()
            .0;
        assert!((freqs[target] - 200.0).abs() < 0.01);
        for i in 0..48_000 {
            bank.process(0.5 * (TAU * 200.0 * i as f32 / fs).sin());
        }
        let levels = bank.levels().to_vec();
        let (max_idx, max_val) = levels.iter().enumerate().max_by(|a, b| a.1.partial_cmp(b.1).unwrap()).unwrap();
        assert_eq!(max_idx, target, "max band {max_idx} value {max_val} target {target}");
        assert!(*max_val > 0.3, "level {max_val}");
        // Adjacent bands (one 1/6-octave away) are lower.
        if target > 0 {
            assert!(levels[target - 1] < *max_val * 0.8, "neighbor {}", levels[target - 1]);
        }
        if target + 1 < levels.len() {
            assert!(levels[target + 1] < *max_val * 0.8, "neighbor {}", levels[target + 1]);
        }
        // Frequencies are log-spaced at the requested resolution.
        for i in 1..freqs.len() {
            let ratio = freqs[i] / freqs[i - 1];
            assert!((ratio - 2.0f32.powf(1.0 / 6.0)).abs() < 1e-4, "ratio {ratio}");
        }
        assert!(bank.levels_db(-120.0).iter().all(|v| v.is_finite()));
        // Reset clears levels; NaN input finite; dense bank stable.
        bank.reset();
        assert!(bank.levels().iter().all(|v| *v == 0.0));
        bank.process(f32::NAN);
        assert!(bank.levels().iter().all(|v| v.is_finite()));
        let mut dense = ConstantQBank::new(fs, 20.0, 20_000.0, 24, 10.0);
        assert!(dense.bands() > 200);
        let mut peak = 0.0f32;
        for i in 0..600 {
            dense.process(0.3 * (TAU * 440.0 * i as f32 / fs).sin());
            peak = peak.max(dense.levels().iter().fold(0.0f32, |m, v| m.max(*v)));
        }
        assert!(peak.is_finite() && peak < 2.0, "dense peak {peak}");
        dense.process_block(&[0.1, -0.1, 0.2]);
        assert!(dense.levels().iter().all(|v| v.is_finite()));
        // Invalid rates/frequencies are clamped safely.
        let odd = ConstantQBank::new(f32::NAN, f32::NAN, f32::NAN, 0, f32::NAN);
        assert!(odd.bands() >= 1);
        assert!(odd.sample_rate() == 48_000.0);
        assert!(odd.smoothing_coeff() >= 0.0);
    }
}
