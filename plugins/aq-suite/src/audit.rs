// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Measurements shared by the AQ Audit Gate 1 benches and the independent auditors.
//!
//! Everything is deterministic and allocation-light; tests can use the same signals and thresholds on every system.

use std::f64::consts::TAU;

/// A stereo buffer.
#[derive(Clone, Debug, Default)]
pub struct Stereo {
    pub l: Vec<f32>,
    pub r: Vec<f32>,
}

impl Stereo {
    pub fn silence(frames: usize) -> Self {
        Stereo { l: vec![0.0; frames], r: vec![0.0; frames] }
    }
    pub fn from_mono(v: Vec<f32>) -> Self {
        Stereo { r: v.clone(), l: v }
    }
    pub fn frames(&self) -> usize {
        self.l.len().min(self.r.len())
    }
    pub fn iter(&self) -> impl Iterator<Item = f32> + '_ {
        self.l.iter().chain(&self.r).copied()
    }
    pub fn extend(&mut self, other: Stereo) {
        self.l.extend(other.l);
        self.r.extend(other.r);
    }
    pub fn peak(&self) -> f32 {
        self.iter().fold(0.0f32, |m, v| m.max(v.abs()))
    }
    pub fn rms(&self) -> f64 {
        rms(&self.l).hypot(rms(&self.r)) / std::f64::consts::SQRT_2
    }
}

/// A sine wave at `hz`, amplitude `amp`, `frames` frames at `rate`.
pub fn sine(hz: f64, amp: f32, frames: usize, rate: f32) -> Vec<f32> {
    (0..frames).map(|n| amp * (TAU * hz * n as f64 / f64::from(rate)).sin() as f32).collect()
}

/// The same deterministic white noise on every run and platform.
pub fn white_noise(seed: u64, amp: f32, frames: usize) -> Vec<f32> {
    let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    (0..frames)
        .map(|_| {
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            amp * ((x.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 40) as f32 / (1u64 << 23) as f32 - 1.0)
        })
        .collect()
}

/// A unit impulse at `at` (zero-based frame).
pub fn impulse(frames: usize, at: usize, amp: f32) -> Vec<f32> {
    let mut v = vec![0.0; frames];
    if at < frames {
        v[at] = amp;
    }
    v
}

/// A band-limited-enough square (for stress tests; its aliasing is part of the input, not a defect of the effect).
pub fn square(hz: f64, amp: f32, frames: usize, rate: f32) -> Vec<f32> {
    (0..frames).map(|n| amp * if (hz * n as f64 / f64::from(rate)).fract() < 0.5 { 1.0 } else { -1.0 }).collect()
}

pub fn rms(v: &[f32]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    (v.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / v.len() as f64).sqrt()
}

pub fn db(v: f64) -> f64 {
    20.0 * v.max(1e-15).log10()
}

pub fn peak_db(v: &[f32]) -> f64 {
    db(v.iter().fold(0.0f32, |m, x| m.max(x.abs())) as f64)
}

/// Level of `a` relative to `b` in dB (`-inf`-ish when equal). Used for null tests.
pub fn null_db(a: &[f32], b: &[f32]) -> f64 {
    let n = a.len().min(b.len());
    let diff = (0..n).map(|k| (f64::from(a[k]) - f64::from(b[k])).powi(2)).sum::<f64>() / n.max(1) as f64;
    let reference = (0..n).map(|k| f64::from(b[k]).powi(2)).sum::<f64>() / n.max(1) as f64;
    db(diff.sqrt()) - db(reference.sqrt())
}

/// Largest difference between adjacent samples over both channels: a click detector. A bounded jump relative to the
/// local amplitude is expected for bright sources; a sudden jump at a parameter change is what audits look at.
pub fn max_step(v: &Stereo) -> f32 {
    let one = |c: &[f32]| c.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
    one(&v.l).max(one(&v.r))
}

/// `true` when every sample is finite and the peak is below `limit`.
pub fn finite_below(v: &Stereo, limit: f32) -> bool {
    v.iter().all(|x| x.is_finite()) && v.peak() <= limit
}

/// Any subnormal (denormal) sample: such values slow x87/ARM audio code and are a bug.
pub fn has_subnormal(v: &Stereo) -> bool {
    v.iter().any(|x| x.is_finite() && x != 0.0 && x.abs() < f32::MIN_POSITIVE)
}

/// Amplitude of a frequency component `hz` in `v`, Hann window, coherent-gain corrected.
pub fn level_at(v: &[f32], hz: f64, rate: f32) -> f64 {
    let n = v.len();
    if n == 0 {
        return 0.0;
    }
    let w = |k: usize| 0.5 - 0.5 * (TAU * k as f64 / (n - 1).max(1) as f64).cos();
    let (mut s, mut c, mut sum) = (0.0, 0.0, 0.0);
    for (k, x) in v.iter().enumerate() {
        let wk = w(k);
        let (a, b) = (TAU * hz * k as f64 / f64::from(rate)).sin_cos();
        s += f64::from(*x) * wk * a;
        c += f64::from(*x) * wk * b;
        sum += wk;
    }
    2.0 * s.hypot(c) / sum.max(1e-12)
}

/// What of a bent tone folds back to where it is heard, against the tone itself, in dB: the harmonics above half the rate that
/// come down again below 18 kHz. What stands within 200 Hz of a real harmonic is left out: there are the harmonics
/// themselves and what a wow makes of them.
pub fn folded_db(v: &[f32], hz: f64, rate: f32) -> f64 {
    let rate64 = f64::from(rate);
    let lines: f64 = (2..40).map(|k| f64::from(k) * hz).filter(|f| *f > 0.5 * rate64).map(|f| {
        let m = f % rate64;
        let at = m.min(rate64 - m);
        if !(60.0..18_000.0).contains(&at) || (at / hz - (at / hz).round()).abs() * hz < 200.0 { 0.0 } else { level_at(v, at, rate).powi(2) }
    }).sum();
    20.0 * (lines.sqrt() / level_at(v, hz, rate).max(1e-9)).max(1e-10).log10()
}

/// The pitch of the partial closest to `near`, to a few hundredths of a cent: where the sound answers loudest.
pub fn exact_pitch(v: &[f32], rate: f32, near: f64) -> f64 {
    let mut best = near;
    for (span, steps) in [(60.0, 24), (4.0, 16), (0.4, 16), (0.04, 16)] {
        let from = best;
        let mut top = f64::NEG_INFINITY;
        for k in 0..=steps {
            let hz = from * ((2.0 * f64::from(k) / f64::from(steps) - 1.0) * span / 1_200.0).exp2();
            let level = level_at(v, hz, rate);
            if level > top { (top, best) = (level, hz); }
        }
    }
    best
}

/// How many cents `hz` is above `than`.
pub fn cents_over(hz: f64, than: f64) -> f64 {
    1_200.0 * (hz / than).log2()
}

/// In-place radix-2 FFT; `buf` length must be a power of two. Returns nothing; real/imag in `buf`.
pub fn fft(buf: &mut [(f64, f64)]) {
    let n = buf.len();
    assert!(n.is_power_of_two(), "FFT length must be a power of two");
    let bits = n.trailing_zeros();
    for k in 0..n {
        let j = k.reverse_bits() >> (usize::BITS - bits);
        if k < j {
            buf.swap(k, j);
        }
    }
    let mut size = 2;
    while size <= n {
        for start in (0..n).step_by(size) {
            for k in 0..size / 2 {
                let (s, c) = (-TAU * k as f64 / size as f64).sin_cos();
                let (p, q) = (buf[start + k], buf[start + k + size / 2]);
                let t = (q.0 * c - q.1 * s, q.0 * s + q.1 * c);
                buf[start + k] = (p.0 + t.0, p.1 + t.1);
                buf[start + k + size / 2] = (p.0 - t.0, p.1 - t.1);
            }
        }
        size *= 2;
    }
}

/// Magnitudes of the lowest `n/2` bins of a Hann-windowed real signal (coherent gain corrected). `v` is truncated to
/// the largest power of two that fits.
pub fn spectrum(v: &[f32]) -> Vec<f64> {
    let n = v.len().next_power_of_two() / 2;
    let n = n.max(2);
    if v.len() < n {
        return Vec::new();
    }
    let mut buf: Vec<(f64, f64)> = (0..n)
        .map(|k| {
            let w = 0.5 - 0.5 * (TAU * k as f64 / (n - 1) as f64).cos();
            (f64::from(v[k]) * w, 0.0)
        })
        .collect();
    fft(&mut buf);
    let norm = n as f64 * 0.5;
    buf[..n / 2].iter().map(|(x, y)| 2.0 * x.hypot(*y) / norm).collect()
}

/// Dominant spectral peak in `v` between `lo` and `hi` Hz.
pub fn peak_frequency(v: &[f32], rate: f32, lo: f64, hi: f64) -> Option<f64> {
    let bins = spectrum(v);
    if bins.is_empty() {
        return None;
    }
    let each = f64::from(rate) / (2.0 * bins.len() as f64);
    bins.iter()
        .enumerate()
        .filter(|(k, _)| {
            let f = *k as f64 * each;
            f >= lo && f <= hi
        })
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(k, _)| k as f64 * each)
}

/// Total energy above `hz` relative to total energy, in dB.
pub fn high_band_db(v: &[f32], rate: f32, hz: f64) -> f64 {
    let bins = spectrum(v);
    if bins.is_empty() {
        return -120.0;
    }
    let each = f64::from(rate) / (2.0 * bins.len() as f64);
    let low: f64 = bins.iter().enumerate().filter(|(k, _)| (*k as f64 * each) < hz).map(|(_, a)| a * a).sum();
    let high: f64 = bins.iter().enumerate().filter(|(k, _)| (*k as f64 * each) >= hz).map(|(_, a)| a * a).sum();
    10.0 * (high.max(1e-30) / low.max(1e-30)).log10()
}

fn hiss(n: &mut u32) -> f32 {
    *n ^= *n << 13;
    *n ^= *n >> 17;
    *n ^= *n << 5;
    *n as f32 / u32::MAX as f32 * 2.0 - 1.0
}

/// A beat with bass and a chord at 120 BPM, and a voice that sings and breathes over it: peaks at -6 dBFS.
pub fn song(rate: f32, n: usize) -> Stereo {
    let (mut l, mut r) = (vec![0f32; n], vec![0f32; n]);
    let mut seed = 0x1234_5678;
    for i in 0..n {
        let t = i as f32 / rate;
        let beat = t * 2.0;
        let (into, number) = (beat.fract() / 2.0, beat as usize);
        let kick = (-into * 14.0).exp() * (std::f32::consts::TAU * (50.0 * into + 9.0 * (1.0 - (-into * 40.0).exp()))).sin();
        let snare = if number % 2 == 1 { (-into * 18.0).exp() * (hiss(&mut seed) * 0.6 + (into * 1_200.0).sin() * 0.4) } else { 0.0 };
        let hat = (-(beat * 2.0).fract() * 12.0).exp() * hiss(&mut seed) * 0.16;
        let saw = |hz: f32| (t * hz).fract() * 2.0 - 1.0;
        let bass = saw(55.0) * 0.16 + (std::f32::consts::TAU * 55.0 * t).sin() * 0.25;
        let chord = (saw(220.0) + saw(277.2) + saw(329.6)) * 0.05;
        // The voice: harmonics under three formants, four tenths of a second on and two off.
        let sung = if t % 0.6 < 0.4 { 1.0 } else { 0.0 };
        let voice: f32 = (1..24).map(|k| {
            let hz = 196.0 * k as f32 * (1.0 + 0.004 * (t * 34.0).sin());
            let formant = [(700.0, 110.0), (1_200.0, 140.0), (2_700.0, 220.0f32)].iter().map(|(f, w)| 1.0 / (1.0 + ((hz - f) / w).powi(2))).sum::<f32>();
            (std::f32::consts::TAU * 196.0 * k as f32 * t).sin() * formant
        }).sum::<f32>() * 0.16 * sung;
        let middle = kick * 0.5 + snare * 0.4 + bass * 0.5 + voice;
        l[i] = middle + chord + hat;
        r[i] = middle + chord * 0.6 - hat * 0.7;
    }
    let top = l.iter().chain(&r).fold(0f32, |a, x| a.max(x.abs()));
    l.iter_mut().chain(&mut r).for_each(|x| *x *= 0.501 / top);
    Stereo { l, r }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sine_measures_the_amplitude_and_frequency_it_was_built_with() {
        let rate = 48_000.0;
        let v = sine(1000.0, 0.5, 48_000, rate);
        assert!((rms(&v) - 0.5 / std::f64::consts::SQRT_2).abs() < 1e-6);
        assert!((level_at(&v, 1000.0, rate) - 0.5).abs() < 1e-3);
        assert!((peak_frequency(&v, rate, 100.0, 5000.0).unwrap() - 1000.0).abs() < 2.0);
        assert!(max_step(&Stereo::from_mono(v)) < 0.07);
        assert!(finite_below(&Stereo::from_mono(sine(440.0, 0.25, 1000, rate)), 1.0));
    }

    #[test]
    fn null_and_step_detectors_work() {
        let a = sine(440.0, 0.5, 4410, 44_100.0);
        assert!(null_db(&a, &a) < -200.0);
        let mut b = a.clone();
        b[10] += 1.0;
        assert!(null_db(&a, &b) > -30.0);
        let s = Stereo::from_mono(vec![0.0, 1.0, 0.0]);
        assert!((max_step(&s) - 1.0).abs() < 1e-6);
        let tiny = vec![1e-40f32];
        assert!(has_subnormal(&Stereo::from_mono(tiny)));
    }

    #[test]
    fn spectrum_finds_the_dominant_bin_and_rejects_non_power_inputs_gracefully() {
        let v = sine(2000.0, 0.8, 8192, 44_100.0);
        let peak = peak_frequency(&v, 44_100.0, 100.0, 8000.0).unwrap();
        assert!((peak - 2000.0).abs() < 12.0);
        assert!(high_band_db(&v, 44_100.0, 1000.0) > 20.0);
    }
}
