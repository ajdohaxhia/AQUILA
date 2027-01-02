// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Test utilities for plugin audits: deterministic signals, level/spectral metrics, click and
//! finite/denormal scans, and simple WAV/PCM writers for listening files.
//!
//! This module is compiled in normal builds (`pub mod testutil`, not `cfg(test)`) so every
//! plugin's integration tests can use it. All generators and analysers are deterministic and
//! pure (except the WAV writers, which touch only the requested path).

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use crate::fft::{window, Complex32, RealFft, WindowKind};
use crate::math::{db_to_lin, lin_to_db, Rng};

// ---------------------------------------------------------------------------------------------
// Signals
// ---------------------------------------------------------------------------------------------

/// Mono sine wave of `seconds` duration (truncated to whole samples).
pub fn sine(freq_hz: f32, amp: f32, sample_rate: f32, seconds: f32) -> Vec<f32> {
    let n = seconds_samples(seconds, sample_rate);
    let phase0 = 0.0f32;
    sine_n(freq_hz, amp, sample_rate, n, phase0)
}

/// Mono sine with an explicit initial phase in radians.
pub fn sine_with_phase(freq_hz: f32, amp: f32, sample_rate: f32, seconds: f32, phase_rad: f32) -> Vec<f32> {
    let n = seconds_samples(seconds, sample_rate);
    sine_n(freq_hz, amp, sample_rate, n, phase_rad)
}

/// Mono sine of `n` samples.
pub fn sine_n(freq_hz: f32, amp: f32, sample_rate: f32, n: usize, phase_rad: f32) -> Vec<f32> {
    let w = std::f32::consts::TAU * freq_hz / sample_rate.max(1.0);
    (0..n).map(|i| amp * (w * i as f32 + phase_rad).sin()).collect()
}

/// Stereo frames with the same sine in both channels.
pub fn sine_stereo(freq_hz: f32, amp: f32, sample_rate: f32, seconds: f32) -> Vec<[f32; 2]> {
    let n = seconds_samples(seconds, sample_rate);
    let mono = sine_n(freq_hz, amp, sample_rate, n, 0.0);
    mono.into_iter().map(|x| [x, x]).collect()
}

/// Stereo frames with independent left/right sine tones.
pub fn sine_stereo_lr(
    left_hz: f32,
    left_amp: f32,
    right_hz: f32,
    right_amp: f32,
    sample_rate: f32,
    seconds: f32,
) -> Vec<[f32; 2]> {
    let n = seconds_samples(seconds, sample_rate);
    let l = sine_n(left_hz, left_amp, sample_rate, n, 0.0);
    let r = sine_n(right_hz, right_amp, sample_rate, n, 0.0);
    l.into_iter().zip(r).map(|(a, b)| [a, b]).collect()
}

/// Naive square wave (`+amp` for the first half cycle, `-amp` for the second).
pub fn square(freq_hz: f32, amp: f32, sample_rate: f32, seconds: f32) -> Vec<f32> {
    let n = seconds_samples(seconds, sample_rate);
    let w = std::f32::consts::TAU * freq_hz / sample_rate.max(1.0);
    (0..n).map(|i| if (w * i as f32).sin() >= 0.0 { amp } else { -amp }).collect()
}

/// Unit impulse (or `amp`) at `index`, length `len`.
pub fn impulse(len: usize, index: usize, amp: f32) -> Vec<f32> {
    let mut v = vec![0.0f32; len];
    if index < len {
        v[index] = amp;
    }
    v
}

/// Constant DC level.
pub fn dc(level: f32, len: usize) -> Vec<f32> {
    vec![level; len]
}

/// Digital silence.
pub fn silence(len: usize) -> Vec<f32> {
    vec![0.0; len]
}

/// Linear ramp from `from` to `to` over `len` samples (inclusive endpoints).
pub fn ramp(len: usize, from: f32, to: f32) -> Vec<f32> {
    if len == 0 {
        return Vec::new();
    }
    if len == 1 {
        return vec![from];
    }
    (0..len).map(|i| from + (to - from) * i as f32 / (len - 1) as f32).collect()
}

/// White noise (uniform ±amp), deterministic for `seed`.
pub fn white_noise(len: usize, seed: u64, amp: f32) -> Vec<f32> {
    let mut rng = Rng::new(seed);
    (0..len).map(|_| rng.next_bipolar() * amp).collect()
}

/// Pink noise (Paul Kellet filter, roughly ±amp), deterministic for `seed`.
pub fn pink_noise(len: usize, seed: u64, amp: f32) -> Vec<f32> {
    let mut noise = crate::math::Noise::pink(seed);
    (0..len).map(|_| noise.sample() * amp).collect()
}

/// Brown noise, deterministic for `seed`.
pub fn brown_noise(len: usize, seed: u64, amp: f32) -> Vec<f32> {
    let mut noise = crate::math::Noise::brown(seed);
    (0..len).map(|_| noise.sample() * amp).collect()
}

/// Exponential sine chirp from `start_hz` to `end_hz` over `seconds`.
pub fn chirp(start_hz: f32, end_hz: f32, amp: f32, sample_rate: f32, seconds: f32) -> Vec<f32> {
    let n = seconds_samples(seconds, sample_rate);
    if n == 0 {
        return Vec::new();
    }
    let t_total = n as f64 / sample_rate.max(1.0) as f64;
    let ratio = if start_hz > 0.0 { (end_hz as f64 / start_hz as f64).max(1e-6) } else { 1.0 };
    let k = ratio.ln();
    let mut phase = 0.0f64;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f64 / sample_rate.max(1.0) as f64;
        let f = if k.abs() < 1e-12 { start_hz as f64 } else { start_hz as f64 * (k * t / t_total).exp() };
        phase += std::f64::consts::TAU * f / sample_rate.max(1.0) as f64;
        out.push(amp * phase.sin() as f32);
    }
    out
}

fn seconds_samples(seconds: f32, sample_rate: f32) -> usize {
    if !seconds.is_finite() || !sample_rate.is_finite() || seconds <= 0.0 || sample_rate <= 0.0 {
        0
    } else {
        (seconds * sample_rate).round() as usize
    }
}

/// Interleave stereo frames into `[L0, R0, L1, R1, ...]`.
pub fn interleave(frames: &[[f32; 2]]) -> Vec<f32> {
    let mut out = Vec::with_capacity(frames.len() * 2);
    for f in frames {
        out.push(f[0]);
        out.push(f[1]);
    }
    out
}

/// Split interleaved samples into planar channels (partial trailing frame ignored).
pub fn deinterleave(interleaved: &[f32], channels: usize) -> Vec<Vec<f32>> {
    let ch = channels.max(1);
    let mut out = vec![Vec::new(); ch];
    for frame in interleaved.chunks_exact(ch) {
        for (c, slot) in out.iter_mut().enumerate() {
            slot.push(frame[c]);
        }
    }
    out
}

/// Split interleaved samples into stereo frames (missing right becomes 0).
pub fn to_stereo_frames(interleaved: &[f32]) -> Vec<[f32; 2]> {
    interleaved.chunks(2).map(|c| [c[0], c.get(1).copied().unwrap_or(0.0)]).collect()
}

// ---------------------------------------------------------------------------------------------
// Level and safety metrics
// ---------------------------------------------------------------------------------------------

/// Peak absolute value.
pub fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0f32, |m, v| if v.is_finite() { m.max(v.abs()) } else { m })
}

/// Peak in dBFS (`-inf` for silence).
pub fn peak_db(samples: &[f32]) -> f32 {
    lin_to_db(peak(samples))
}

/// RMS level (non-finite treated as zero).
pub fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f64 = samples.iter().map(|v| if v.is_finite() { (*v as f64) * (*v as f64) } else { 0.0 }).sum();
    (sum / samples.len() as f64).sqrt() as f32
}

/// RMS in dBFS (`-inf` for silence).
pub fn rms_db(samples: &[f32]) -> f32 {
    lin_to_db(rms(samples))
}

/// Crest factor in dB (`peak_db - rms_db`).
pub fn crest_factor_db(samples: &[f32]) -> f32 {
    peak_db(samples) - rms_db(samples)
}

/// Linear amplitude to dBFS (`-inf` for zero/non-finite).
pub fn dbfs(amplitude: f32) -> f32 {
    lin_to_db(amplitude)
}

/// dBFS to linear amplitude.
pub fn lin_from_dbfs(db: f32) -> f32 {
    db_to_lin(db)
}

/// Null-difference in dB: `10 log10(sum((a-b)^2) / sum(a^2))` over the common length.
/// Identical signals give `-inf`; a silent reference with a non-silent difference gives `+inf`.
pub fn null_difference_db(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len().min(b.len());
    let mut ref_e = 0.0f64;
    let mut diff_e = 0.0f64;
    for i in 0..n {
        let x = if a[i].is_finite() { a[i] as f64 } else { 0.0 };
        let y = if b[i].is_finite() { b[i] as f64 } else { 0.0 };
        ref_e += x * x;
        let d = x - y;
        diff_e += d * d;
    }
    if diff_e <= 1e-30 {
        f32::NEG_INFINITY
    } else if ref_e <= 1e-30 {
        f32::INFINITY
    } else {
        (10.0 * (diff_e / ref_e).log10()) as f32
    }
}

/// True when every sample is finite.
pub fn is_finite(samples: &[f32]) -> bool {
    samples.iter().all(|v| v.is_finite())
}

/// Number of non-finite samples (NaN / ±inf).
pub fn count_nonfinite(samples: &[f32]) -> usize {
    samples.iter().filter(|v| !v.is_finite()).count()
}

/// Count IEEE-754 subnormal samples (`0 < |x| < f32::MIN_POSITIVE`).
pub fn count_denormals(samples: &[f32]) -> usize {
    samples.iter().filter(|v| v.is_finite() && **v != 0.0 && v.abs() < f32::MIN_POSITIVE).count()
}

/// True when any IEEE subnormal is present.
pub fn has_denormals(samples: &[f32]) -> bool {
    count_denormals(samples) > 0
}

/// True when every sample is finite, none is subnormal and the peak is below `max_peak`.
pub fn passes_safety_scan(samples: &[f32], max_peak: f32) -> bool {
    is_finite(samples) && count_denormals(samples) == 0 && peak(samples) <= max_peak
}

/// Mean (DC offset) of the samples.
pub fn dc_offset(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|v| if v.is_finite() { *v as f64 } else { 0.0 }).sum::<f64>() / samples.len() as f64) as f32
}

/// Largest absolute sample-to-sample step.
pub fn max_sample_jump(samples: &[f32]) -> f32 {
    samples.windows(2).fold(
        0.0f32,
        |m, w| {
            if w[0].is_finite() && w[1].is_finite() { m.max((w[1] - w[0]).abs()) } else { m }
        },
    )
}

/// Largest absolute second difference (`|x[n] - 2x[n-1] + x[n-2]|`).
pub fn max_second_difference(samples: &[f32]) -> f32 {
    samples
        .windows(3)
        .fold(0.0f32, |m, w| if w.iter().all(|v| v.is_finite()) { m.max((w[2] - 2.0 * w[1] + w[0]).abs()) } else { m })
}

/// Click score in `0..1+`: largest adjacent sample jump divided by the peak absolute value.
/// A smooth sine at 1 kHz / 48 kHz scores ≈ 0.13; a full-scale step scores 1.0. A click
/// inserted mid-signal raises the score; compare against a threshold or the clean baseline.
pub fn click_detection(samples: &[f32]) -> f32 {
    let p = peak(samples);
    if p <= 1e-12 { 0.0 } else { max_sample_jump(samples) / p }
}

/// True when the click score exceeds `threshold` (e.g. 0.8 for a hard step).
pub fn has_clicks(samples: &[f32], threshold: f32) -> bool {
    click_detection(samples) > threshold
}

/// Stereo correlation in `-1..1` (1 = identical, 0 = uncorrelated, -1 = inverted).
/// Returns 0 if either channel is silent.
pub fn stereo_correlation(left: &[f32], right: &[f32]) -> f32 {
    let n = left.len().min(right.len());
    let (mut sl, mut sr, mut slr) = (0.0f64, 0.0f64, 0.0f64);
    for i in 0..n {
        let l = if left[i].is_finite() { left[i] as f64 } else { 0.0 };
        let r = if right[i].is_finite() { right[i] as f64 } else { 0.0 };
        sl += l * l;
        sr += r * r;
        slr += l * r;
    }
    if sl <= 1e-30 || sr <= 1e-30 { 0.0 } else { (slr / (sl * sr).sqrt()) as f32 }
}

/// RMS of the difference between two buffers (useful with latency-aligned comparisons).
pub fn difference_rms(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len().min(b.len());
    if n == 0 {
        return 0.0;
    }
    let sum: f64 = (0..n)
        .map(|i| {
            let x = if a[i].is_finite() { a[i] as f64 } else { 0.0 };
            let y = if b[i].is_finite() { b[i] as f64 } else { 0.0 };
            let d = x - y;
            d * d
        })
        .sum();
    (sum / n as f64).sqrt() as f32
}

/// Estimate the integer delay of `test` relative to `reference` (positive = test is late) by
/// cross-correlation over `max_lag` samples. Both buffers should be zero-mean-ish; returns 0 on
/// silent/empty input.
pub fn best_delay(reference: &[f32], test: &[f32], max_lag: usize) -> isize {
    let n = reference.len().min(test.len());
    if n < 8 {
        return 0;
    }
    let max_lag = max_lag.min(n / 2);
    let mut best_lag = 0isize;
    let mut best = f64::NEG_INFINITY;
    for lag in -(max_lag as isize)..=(max_lag as isize) {
        // Positive lag means `test` is late: test[i] aligns with reference[i - lag].
        let i0 = if lag > 0 { lag as usize } else { 0 };
        let i1 = if lag < 0 { n - (-lag) as usize } else { n };
        let mut sum = 0.0f64;
        let mut count = 0usize;
        for i in i0..i1 {
            let j = (i as isize - lag) as usize;
            let a = if reference[j].is_finite() { reference[j] as f64 } else { 0.0 };
            let b = if test[i].is_finite() { test[i] as f64 } else { 0.0 };
            sum += a * b;
            count += 1;
        }
        if count > 0 {
            let score = sum / count as f64;
            if score > best {
                best = score;
                best_lag = lag;
            }
        }
    }
    best_lag
}

// ---------------------------------------------------------------------------------------------
// Spectral metrics
// ---------------------------------------------------------------------------------------------

/// Dominant frequency in Hz using a Hann-windowed FFT with parabolic peak interpolation.
/// Uses at most the first 131072 samples, zero-padded to a power of two (minimum 4096).
/// Returns 0 for empty/silent input.
pub fn dominant_frequency(samples: &[f32], sample_rate: f32) -> f32 {
    dominant_frequency_in_band(samples, sample_rate, 0.0, 0.5 * sample_rate.max(1.0))
}

/// Dominant frequency restricted to `[min_hz, max_hz]`.
pub fn dominant_frequency_in_band(samples: &[f32], sample_rate: f32, min_hz: f32, max_hz: f32) -> f32 {
    let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
    let n = samples.len().min(131_072);
    if n < 16 {
        return 0.0;
    }
    let size = n.next_power_of_two().max(4096);
    let w = window(WindowKind::Hann, n);
    let mut input = vec![0.0f32; size];
    for i in 0..n {
        input[i] = if samples[i].is_finite() { samples[i] * w[i] } else { 0.0 };
    }
    let mut fft = RealFft::new(size);
    let mut spec = vec![Complex32::new(0.0, 0.0); size / 2 + 1];
    fft.forward(&input, &mut spec);
    let bin_hz = fs / size as f32;
    let lo = ((min_hz.max(0.0) / bin_hz).ceil() as usize).max(1);
    let hi = ((max_hz.clamp(0.0, 0.5 * fs) / bin_hz).floor() as usize).min(spec.len().saturating_sub(2));
    if hi <= lo {
        return 0.0;
    }
    let mags: Vec<f32> = (lo..=hi).map(|k| spec[k].norm()).collect();
    let (mut best_i, mut best) = (0usize, 0.0f32);
    for (i, &m) in mags.iter().enumerate() {
        if m > best {
            best = m;
            best_i = i;
        }
    }
    if best <= 1e-12 {
        return 0.0;
    }
    let k = lo + best_i;
    let mut refined = k as f32;
    if best_i > 0 && best_i + 1 < mags.len() {
        // Parabolic interpolation on log magnitudes.
        let a = mags[best_i - 1].max(1e-30).ln();
        let b = mags[best_i].max(1e-30).ln();
        let c = mags[best_i + 1].max(1e-30).ln();
        let denom = a - 2.0 * b + c;
        if denom.abs() > 1e-9 {
            let delta = 0.5 * (a - c) / denom;
            if delta.abs() < 1.0 {
                refined += delta;
            }
        }
    }
    refined * bin_hz
}

/// Spectral centroid in Hz (magnitude-weighted, Hann window, DC skipped). Returns 0 for silence.
pub fn spectral_centroid(samples: &[f32], sample_rate: f32) -> f32 {
    let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
    let n = samples.len().min(131_072);
    if n < 16 {
        return 0.0;
    }
    let size = n.next_power_of_two().max(4096);
    let w = window(WindowKind::Hann, n);
    let mut input = vec![0.0f32; size];
    for i in 0..n {
        input[i] = if samples[i].is_finite() { samples[i] * w[i] } else { 0.0 };
    }
    let mut fft = RealFft::new(size);
    let mut spec = vec![Complex32::new(0.0, 0.0); size / 2 + 1];
    fft.forward(&input, &mut spec);
    let bin_hz = fs / size as f32;
    let mut num = 0.0f64;
    let mut den = 0.0f64;
    for (k, c) in spec.iter().enumerate().skip(1) {
        let f = k as f64 * bin_hz as f64;
        if f < 15.0 {
            continue;
        }
        let m = c.norm() as f64;
        num += f * m;
        den += m;
    }
    if den <= 1e-12 { 0.0 } else { (num / den) as f32 }
}

/// Harmonic amplitudes `[A1, A2, ..., A_harmonics]` at exact multiples of `fundamental_hz`,
/// computed with a Hann window and normalized so a pure sine of amplitude 1 returns 1.0.
pub fn harmonic_amplitudes(samples: &[f32], fundamental_hz: f32, sample_rate: f32, harmonics: usize) -> Vec<f32> {
    let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
    let n = samples.len().min(131_072);
    let h = harmonics.min(64);
    if n < 16 || fundamental_hz <= 0.0 || !fundamental_hz.is_finite() || h == 0 {
        return vec![0.0; h];
    }
    let w = window(WindowKind::Hann, n);
    let wsum: f64 = w.iter().map(|v| *v as f64).sum();
    let mut out = Vec::with_capacity(h);
    for k in 1..=h {
        let f = fundamental_hz * k as f32;
        if f >= 0.5 * fs {
            out.push(0.0);
            continue;
        }
        let omega = std::f64::consts::TAU * f as f64 / fs as f64;
        let mut re = 0.0f64;
        let mut im = 0.0f64;
        for i in 0..n {
            let x = if samples[i].is_finite() { samples[i] as f64 } else { 0.0 };
            let v = x * w[i] as f64;
            let ang = omega * i as f64;
            re += v * ang.cos();
            im += v * ang.sin();
        }
        let amp = if wsum > 1e-12 { 2.0 * re.hypot(im) / wsum } else { 0.0 };
        out.push(amp as f32);
    }
    out
}

/// Total harmonic distortion: `sqrt(A2² + ... + A_harmonics²) / A1`, using Hann-windowed exact
/// harmonic analysis. Returns `+inf` when the fundamental is absent but harmonics are present,
/// and 0 for silence.
pub fn thd(samples: &[f32], fundamental_hz: f32, sample_rate: f32, harmonics: usize) -> f32 {
    let amps = harmonic_amplitudes(samples, fundamental_hz, sample_rate, harmonics.max(1));
    if amps.is_empty() {
        return 0.0;
    }
    let a1 = amps[0];
    let rest: f64 = amps.iter().skip(1).map(|a| (*a as f64) * (*a as f64)).sum();
    if a1 <= 1e-9 { if rest > 1e-18 { f32::INFINITY } else { 0.0 } } else { (rest.sqrt() / a1 as f64) as f32 }
}

/// THD in dB (`20 log10(thd)`), `-inf` for a pure fundamental, `+inf` for no fundamental.
pub fn thd_db(samples: &[f32], fundamental_hz: f32, sample_rate: f32, harmonics: usize) -> f32 {
    let t = thd(samples, fundamental_hz, sample_rate, harmonics);
    if t <= 0.0 { f32::NEG_INFINITY } else { 20.0 * t.log10() }
}

/// Frequency from positive-going zero crossings (simple, robust for near-sinusoids).
pub fn zero_crossing_frequency(samples: &[f32], sample_rate: f32) -> f32 {
    let mut crossings = Vec::new();
    for i in 1..samples.len() {
        let a = samples[i - 1];
        let b = samples[i];
        if a.is_finite() && b.is_finite() && a <= 0.0 && b > 0.0 {
            crossings.push(i as f32 - 1.0 + (-a) / (b - a));
        }
    }
    if crossings.len() < 2 {
        return 0.0;
    }
    (crossings.len() - 1) as f32 * sample_rate / (crossings[crossings.len() - 1] - crossings[0]).max(1e-6)
}

// ---------------------------------------------------------------------------------------------
// WAV writers
// ---------------------------------------------------------------------------------------------

fn write_wav_impl<W: Write>(
    mut w: W,
    interleaved: &[f32],
    sample_rate: u32,
    channels: u16,
    bits: u16,
    float: bool,
) -> std::io::Result<()> {
    let channels = channels.max(1);
    let bytes_per_sample = (bits / 8) as usize;
    let block_align = channels as usize * bytes_per_sample;
    let data_len = interleaved.len() * bytes_per_sample;
    let riff_len = 36u32.saturating_add(data_len as u32);
    w.write_all(b"RIFF")?;
    w.write_all(&riff_len.to_le_bytes())?;
    w.write_all(b"WAVE")?;
    w.write_all(b"fmt ")?;
    w.write_all(&16u32.to_le_bytes())?;
    let format_tag: u16 = if float { 3 } else { 1 };
    w.write_all(&format_tag.to_le_bytes())?;
    w.write_all(&channels.to_le_bytes())?;
    w.write_all(&sample_rate.to_le_bytes())?;
    let byte_rate = sample_rate.saturating_mul(block_align as u32);
    w.write_all(&byte_rate.to_le_bytes())?;
    w.write_all(&(block_align as u16).to_le_bytes())?;
    w.write_all(&bits.to_le_bytes())?;
    w.write_all(b"data")?;
    w.write_all(&(data_len as u32).to_le_bytes())?;
    match (float, bits) {
        (true, 32) => {
            for &s in interleaved {
                let v = if s.is_finite() { s } else { 0.0 };
                w.write_all(&v.to_le_bytes())?;
            }
        }
        (false, 16) => {
            for &s in interleaved {
                let v = if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 };
                let q = (v * 32767.0).round() as i16;
                w.write_all(&q.to_le_bytes())?;
            }
        }
        _ => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "unsupported WAV format (use f32 or i16)",
            ));
        }
    }
    w.flush()
}

/// Write 32-bit float WAV from interleaved samples.
pub fn write_wav_f32(
    path: impl AsRef<Path>,
    interleaved: &[f32],
    sample_rate: u32,
    channels: u16,
) -> std::io::Result<()> {
    let file = File::create(path)?;
    write_wav_impl(BufWriter::new(file), interleaved, sample_rate, channels, 32, true)
}

/// Write 16-bit PCM WAV from interleaved samples (clamped to ±1).
pub fn write_wav_i16(
    path: impl AsRef<Path>,
    interleaved: &[f32],
    sample_rate: u32,
    channels: u16,
) -> std::io::Result<()> {
    let file = File::create(path)?;
    write_wav_impl(BufWriter::new(file), interleaved, sample_rate, channels, 16, false)
}

/// Write a mono 16-bit PCM WAV (ready for listening / audio QA).
pub fn write_wav_mono(path: impl AsRef<Path>, samples: &[f32], sample_rate: u32) -> std::io::Result<()> {
    write_wav_i16(path, samples, sample_rate, 1)
}

/// Write a stereo 16-bit PCM WAV from frames.
pub fn write_wav_stereo(path: impl AsRef<Path>, frames: &[[f32; 2]], sample_rate: u32) -> std::io::Result<()> {
    let interleaved = interleave(frames);
    write_wav_i16(path, &interleaved, sample_rate, 2)
}

/// Write a mono 32-bit float WAV.
pub fn write_wav_mono_f32(path: impl AsRef<Path>, samples: &[f32], sample_rate: u32) -> std::io::Result<()> {
    write_wav_f32(path, samples, sample_rate, 1)
}

/// Write a stereo 32-bit float WAV from frames.
pub fn write_wav_stereo_f32(path: impl AsRef<Path>, frames: &[[f32; 2]], sample_rate: u32) -> std::io::Result<()> {
    let interleaved = interleave(frames);
    write_wav_f32(path, &interleaved, sample_rate, 2)
}

/// Absolute path of a temporary WAV file with a unique-ish name (for tests/listening exports).
pub fn temp_wav_path(name: &str) -> std::path::PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!("aq_dsp_{}_{}.wav", std::process::id(), name));
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    #[test]
    fn deterministic_signal_generators() {
        let fs = 48_000.0f32;
        let s = sine(1000.0, 0.5, fs, 0.1);
        assert_eq!(s.len(), 4800);
        assert!((peak(&s) - 0.5).abs() < 1e-4);
        assert!((rms(&s) - 0.5 / std::f32::consts::SQRT_2).abs() < 0.005);
        assert!((dominant_frequency(&s, fs) - 1000.0).abs() < 1.0);
        let s2 = sine_with_phase(1000.0, 0.5, fs, 0.1, std::f32::consts::FRAC_PI_2);
        assert!((s2[0] - 0.5).abs() < 1e-5);
        let q = square(500.0, 0.25, fs, 0.1);
        assert_eq!(q.len(), 4800);
        assert!((peak(&q) - 0.25).abs() < 1e-5);
        let imp = impulse(100, 37, 0.9);
        assert_eq!(imp[37], 0.9);
        assert_eq!(imp.iter().filter(|v| **v != 0.0).count(), 1);
        assert_eq!(impulse(10, 99, 1.0).iter().filter(|v| **v != 0.0).count(), 0);
        assert_eq!(dc(0.3, 50), vec![0.3; 50]);
        assert_eq!(silence(7), vec![0.0; 7]);
        let r = ramp(5, 0.0, 1.0);
        assert_eq!(r, vec![0.0, 0.25, 0.5, 0.75, 1.0]);
        // Noise determinism and bounds.
        let w1 = white_noise(1000, 55, 0.5);
        let w2 = white_noise(1000, 55, 0.5);
        assert_eq!(w1, w2);
        assert!(peak(&w1) <= 0.5 + 1e-6);
        assert!(dc_offset(&w1).abs() < 0.08);
        let pink = pink_noise(4800, 5, 0.5);
        assert_eq!(pink.len(), 4800);
        assert!(is_finite(&pink) && peak(&pink) <= 0.5 + 1e-6);
        let brown = brown_noise(4800, 5, 0.5);
        assert!(is_finite(&brown) && peak(&brown) <= 0.5 + 1e-6);
        // Stereo helpers.
        let frames = sine_stereo(440.0, 0.2, fs, 0.01);
        assert_eq!(frames.len(), 480);
        let inter = interleave(&frames);
        assert_eq!(inter.len(), 960);
        let planes = deinterleave(&inter, 2);
        assert_eq!(planes[0], planes[1]);
        assert_eq!(to_stereo_frames(&inter), frames);
        let lr = sine_stereo_lr(440.0, 0.2, 880.0, 0.1, fs, 0.01);
        assert_eq!(lr.len(), 480);
        let c = chirp(100.0, 1000.0, 0.5, fs, 0.2);
        assert_eq!(c.len(), 9600);
        assert!(is_finite(&c) && peak(&c) > 0.4);
        let f0 = zero_crossing_frequency(&s, fs);
        assert!((f0 - 1000.0).abs() < 2.0, "zero crossing {f0}");
    }

    #[test]
    fn level_metrics_and_null_difference() {
        let fs = 48_000.0f32;
        let a = sine(1000.0, 0.5, fs, 0.2);
        assert!((peak(&a) - 0.5).abs() < 1e-4);
        assert!((peak_db(&a) + 6.0206).abs() < 0.01);
        assert!((rms_db(&a) + 9.0309).abs() < 0.02);
        assert!((crest_factor_db(&a) - 3.0103).abs() < 0.02);
        assert_eq!(peak_db(&silence(10)), f32::NEG_INFINITY);
        assert_eq!(rms_db(&silence(10)), f32::NEG_INFINITY);
        assert!((lin_from_dbfs(-6.0206) - 0.5).abs() < 1e-3);
        assert!((dbfs(0.5) + 6.0206).abs() < 0.01);
        assert_eq!(null_difference_db(&a, &a), f32::NEG_INFINITY);
        let half: Vec<f32> = a.iter().map(|x| x * 0.5).collect();
        assert!((null_difference_db(&a, &half) + 6.0206).abs() < 0.01);
        let shifted: Vec<f32> = std::iter::once(0.0).chain(a.iter().copied()).take(a.len()).collect();
        let shifted_db = null_difference_db(&a, &shifted);
        assert!(shifted_db < -5.0 && shifted_db > -20.0, "1-sample shift null {shifted_db} dB");
        assert_eq!(null_difference_db(&silence(10), &a), f32::INFINITY);
        assert!((difference_rms(&a, &a)).abs() < 1e-6);
        assert!((dc_offset(&dc(0.25, 100)) - 0.25).abs() < 1e-6);
        assert!(stereo_correlation(&a, &a) > 0.999);
        let inv: Vec<f32> = a.iter().map(|x| -x).collect();
        assert!(stereo_correlation(&a, &inv) < -0.999);
        assert!(stereo_correlation(&a, &silence(a.len())).abs() < 1e-9);
        let fs_frames = sine_stereo(440.0, 0.3, fs, 0.1);
        let (l, r) =
            (deinterleave(&interleave(&fs_frames), 2)[0].clone(), deinterleave(&interleave(&fs_frames), 2)[1].clone());
        assert!(stereo_correlation(&l, &r) > 0.999);
    }

    #[test]
    fn click_and_safety_scans() {
        let fs = 48_000.0f32;
        let clean = sine(1000.0, 1.0, fs, 0.2);
        let c = click_detection(&clean);
        assert!(c > 0.1 && c < 0.2, "clean click score {c}");
        assert!(!has_clicks(&clean, 0.8));
        let mut clicked = clean.clone();
        clicked[2400] += 1.0;
        assert!(has_clicks(&clicked, 0.8));
        assert!(click_detection(&clicked) > 0.8);
        assert!(max_sample_jump(&clean) > 0.1);
        assert!(max_second_difference(&clean) > 0.01);
        assert_eq!(max_sample_jump(&silence(10)), 0.0);
        assert_eq!(click_detection(&silence(10)), 0.0);
        // Finite / denormal scans.
        let mut bad = vec![0.1f32, f32::NAN, f32::INFINITY, -f32::INFINITY];
        assert!(!is_finite(&bad));
        assert_eq!(count_nonfinite(&bad), 3);
        assert_eq!(count_denormals(&[0.0, 1e-40, -2e-42, 0.1]), 2);
        assert!(has_denormals(&[1e-40]));
        assert!(!has_denormals(&[0.0, 1e-20]));
        assert!(passes_safety_scan(&clean, 1.01));
        bad.push(0.1);
        assert!(!passes_safety_scan(&bad, 2.0));
        assert!(!passes_safety_scan(&clean, 0.5));
        // Delay detection.
        let mut late = vec![0.0f32; 200];
        late[50] = 1.0;
        let mut reference = vec![0.0f32; 200];
        reference[47] = 1.0;
        assert_eq!(best_delay(&reference, &late, 20), 3);
        assert_eq!(best_delay(&reference, &reference, 20), 0);
        assert_eq!(best_delay(&[], &[], 5), 0);
    }

    #[test]
    fn spectral_metrics_accuracy() {
        let fs = 48_000.0f32;
        let s1000 = sine(1000.0, 0.5, fs, 0.5);
        assert!((dominant_frequency(&s1000, fs) - 1000.0).abs() < 0.5);
        let s440 = sine(440.0, 0.5, fs, 0.5);
        assert!((dominant_frequency(&s440, fs) - 440.0).abs() < 0.5);
        let band = dominant_frequency_in_band(&s440, fs, 380.0, 500.0);
        assert!((band - 440.0).abs() < 0.5);
        assert_eq!(dominant_frequency(&silence(1000), fs), 0.0);
        assert_eq!(dominant_frequency(&[], fs), 0.0);
        // Spectral centroid of a 1 kHz sine ~ 1 kHz; of a two-tone mix lies in between.
        let c = spectral_centroid(&s1000, fs);
        assert!((c - 1000.0).abs() < 40.0, "centroid {c}");
        let mut mix = s1000.clone();
        let high = sine(5000.0, 0.5, fs, 0.5);
        for (a, b) in mix.iter_mut().zip(high.iter()) {
            *a += *b;
        }
        let cm = spectral_centroid(&mix, fs);
        assert!(cm > 1300.0 && cm < 4500.0, "mix centroid {cm}");
        // THD: sine has almost none; square has odd harmonics ≈ 0.45 with 9 harmonics.
        let thd_sine = thd(&s1000, 1000.0, fs, 9);
        assert!(thd_sine < 0.002, "sine THD {thd_sine}");
        assert!(thd_db(&s1000, 1000.0, fs, 9) < -50.0);
        let sq = square(500.0, 0.5, fs, 0.5);
        let thd_sq = thd(&sq, 500.0, fs, 9);
        assert!(thd_sq > 0.35 && thd_sq < 0.55, "square THD {thd_sq}");
        let amps = harmonic_amplitudes(&sq, 500.0, fs, 5);
        assert!(amps[0] > 0.5, "square fundamental {}", amps[0]);
        assert!(amps[1] < amps[0] * 0.1, "square even harmonic {}", amps[1]);
        assert!(amps[2] > amps[0] * 0.2, "square third harmonic {}", amps[2]);
        assert_eq!(thd(&silence(100), 1000.0, fs, 5), 0.0);
        assert_eq!(harmonic_amplitudes(&[], 1000.0, 44_100.0, 5).len(), 5);
        // A pure 500 Hz tone at 500 gives THD ~0 even with a long buffer.
        let tone = sine(500.0, 0.8, fs, 0.2);
        assert!(thd(&tone, 500.0, fs, 9) < 0.003, "tone THD {}", thd(&tone, 500.0, fs, 9));
        assert_eq!(zero_crossing_frequency(&silence(100), fs), 0.0);
    }

    #[test]
    fn wav_writers_produce_valid_headers_and_payloads() {
        let fs = 48_000u32;
        let mono = sine(440.0, 0.5, fs as f32, 0.05);
        let path = temp_wav_path("mono16");
        write_wav_mono(&path, &mono, fs).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        assert_eq!(&bytes[12..16], b"fmt ");
        assert_eq!(u16::from_le_bytes([bytes[20], bytes[21]]), 1); // PCM
        assert_eq!(u16::from_le_bytes([bytes[22], bytes[23]]), 1); // mono
        assert_eq!(u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]), fs);
        assert_eq!(u16::from_le_bytes([bytes[34], bytes[35]]), 16);
        assert_eq!(&bytes[36..40], b"data");
        let data_len = u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]) as usize;
        assert_eq!(data_len, mono.len() * 2);
        assert_eq!(bytes.len(), 44 + data_len);
        assert_eq!(u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize, 36 + data_len);
        // First samples round-trip approximately through i16.
        for i in 0..50 {
            let q = i16::from_le_bytes([bytes[44 + 2 * i], bytes[45 + 2 * i]]);
            let expect = (mono[i] * 32767.0).round() as i16;
            assert_eq!(q, expect);
        }
        std::fs::remove_file(&path).unwrap();

        let frames = sine_stereo(440.0, 0.4, fs as f32, 0.02);
        let path = temp_wav_path("stereo16");
        write_wav_stereo(&path, &frames, fs).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(u16::from_le_bytes([bytes[20], bytes[21]]), 1);
        assert_eq!(u16::from_le_bytes([bytes[22], bytes[23]]), 2);
        assert_eq!(u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]) as usize, frames.len() * 4);
        assert_eq!(bytes.len(), 44 + frames.len() * 4);
        std::fs::remove_file(&path).unwrap();

        let path = temp_wav_path("mono32");
        write_wav_mono_f32(&path, &mono, fs).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(u16::from_le_bytes([bytes[20], bytes[21]]), 3); // IEEE float
        assert_eq!(u16::from_le_bytes([bytes[34], bytes[35]]), 32);
        assert_eq!(bytes.len(), 44 + mono.len() * 4);
        let first = f32::from_le_bytes([bytes[44], bytes[45], bytes[46], bytes[47]]);
        assert_eq!(first, mono[0]);
        std::fs::remove_file(&path).unwrap();

        let path = temp_wav_path("stereo32");
        write_wav_stereo_f32(&path, &frames, fs).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(u16::from_le_bytes([bytes[22], bytes[23]]), 2);
        assert_eq!(bytes.len(), 44 + frames.len() * 8);
        std::fs::remove_file(&path).unwrap();
        // Non-finite samples are written as zero, out-of-range PCM is clamped.
        let path = temp_wav_path("bad");
        write_wav_i16(&path, &[f32::NAN, 2.0, -2.0], fs, 1).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(i16::from_le_bytes([bytes[44], bytes[45]]), 0);
        assert_eq!(i16::from_le_bytes([bytes[46], bytes[47]]), 32767);
        assert_eq!(i16::from_le_bytes([bytes[48], bytes[49]]), -32767);
        std::fs::remove_file(&path).unwrap();
        // Unsupported bit depth is an error, not a panic.
        let err = write_wav_impl(Vec::new(), &[0.0], 48_000, 1, 24, false);
        assert!(err.is_err());
        let _ = TAU;
    }
}
