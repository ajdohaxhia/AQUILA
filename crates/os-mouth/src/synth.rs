// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! Synthetic signals for tests and measurements only: mouth drums, room noise, takes and vowels. Nothing here reads a
//! file, opens a device or uses the network; the same seed always gives the same samples.
//!
//! The drum model follows the acoustics of beatbox sounds: a low thump with a falling pitch for "p/b", a short tonal
//! body with a noisy burst for "k/ts", sharp high noise for "tss", and the same noise with a long tail for "tsss"
//! (O. Gillet and G. Richard, "Transcription and separation of drum signals from polyphonic music", IEEE Trans. Audio
//! Speech Lang. Process. 16(3), 2008; M. Müller, "Fundamentals of Music Processing", Springer, 2015). The vowels are
//! harmonic glides through formant resonances (G. Fant, "Acoustic Theory of Speech Production", 1960), with a smooth
//! attack and a smooth release, as speech is.

use std::f64::consts::TAU;

use crate::Kind;

/// SplitMix64: small, fast and the same on every machine (G. Vigna, "An experimental exploration of Marsaglia's
/// xorshift generators, scrambled", ACM TOMS 42(4), 2016).
#[derive(Debug, Clone)]
pub struct Rng {
    state: u64,
    spare: Option<f64>,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng { state: seed.wrapping_add(0x9E37_79B9_7F4A_7C15), spare: None }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number in [0, 1).
    pub fn unit(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) * (1.0 / 9_007_199_254_740_992.0)
    }

    /// A number in [a, b).
    pub fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.unit()
    }

    /// Standard normal, Box-Muller with a saved second value.
    pub fn gauss(&mut self) -> f64 {
        if let Some(v) = self.spare.take() {
            return v;
        }
        let u1 = self.unit().max(1e-12);
        let u2 = self.unit();
        let r = (-2.0 * u1.ln()).sqrt();
        let (s, c) = (TAU * u2).sin_cos();
        self.spare = Some(r * s);
        r * c
    }

    pub fn pick(&mut self, options: &[Kind]) -> Kind {
        options[(self.unit() * options.len() as f64) as usize % options.len()]
    }
}

fn white(rng: &mut Rng, n: usize) -> Vec<f64> {
    (0..n).map(|_| rng.gauss()).collect()
}

fn biquad(x: &[f64], b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) -> Vec<f64> {
    let mut y = vec![0.0; x.len()];
    let (mut x1, mut x2, mut y1, mut y2) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for (i, &xi) in x.iter().enumerate() {
        let yi = (b0 * xi + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2) / a0;
        x2 = x1;
        x1 = xi;
        y2 = y1;
        y1 = yi;
        y[i] = yi;
    }
    y
}

fn lowpass(x: &[f64], fc: f64, rate: f64) -> Vec<f64> {
    let fc = fc.clamp(10.0, 0.45 * rate);
    let w = TAU * fc / rate;
    let (s, c) = w.sin_cos();
    let alpha = s / (2.0 * 0.707_106_78);
    let b0 = (1.0 - c) * 0.5;
    let b1 = 1.0 - c;
    let b2 = b0;
    biquad(x, b0, b1, b2, 1.0 + alpha, -2.0 * c, 1.0 - alpha)
}

fn highpass(x: &[f64], fc: f64, rate: f64) -> Vec<f64> {
    let fc = fc.clamp(10.0, 0.45 * rate);
    let w = TAU * fc / rate;
    let (s, c) = w.sin_cos();
    let alpha = s / (2.0 * 0.707_106_78);
    let b0 = (1.0 + c) * 0.5;
    let b1 = -(1.0 + c);
    let b2 = b0;
    biquad(x, b0, b1, b2, 1.0 + alpha, -2.0 * c, 1.0 - alpha)
}

/// Band pass with 0 dB peak gain (R. Bristow-Johnson's "Audio EQ Cookbook" biquads).
fn bandpass(x: &[f64], fc: f64, rate: f64, q: f64) -> Vec<f64> {
    let fc = fc.clamp(20.0, 0.42 * rate);
    let w = TAU * fc / rate;
    let (s, c) = w.sin_cos();
    let alpha = s / (2.0 * q.max(0.1));
    biquad(x, alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * c, 1.0 - alpha)
}

fn normalize_rms(x: &mut [f64]) {
    let r = rms(x);
    if r > 1e-12 {
        let k = 1.0 / r;
        for v in x.iter_mut() {
            *v *= k;
        }
    }
}

fn normalize_peak(x: &mut [f64]) {
    let p = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    if p > 1e-12 {
        let k = 1.0 / p;
        for v in x.iter_mut() {
            *v *= k;
        }
    }
}

fn rms(x: &[f64]) -> f64 {
    if x.is_empty() {
        return 0.0;
    }
    (x.iter().map(|v| v * v).sum::<f64>() / x.len() as f64).sqrt()
}

fn envelope(n: usize, attack_ms: f64, rate: f64, cosine: bool) -> Vec<f64> {
    let m = ((attack_ms * 0.001 * rate) as usize).max(1).min(n.max(1));
    let mut env = vec![1.0; n];
    for (i, e) in env.iter_mut().take(m).enumerate() {
        let t = i as f64 / m as f64;
        *e = if cosine { 0.5 - 0.5 * (std::f64::consts::PI * t).cos() } else { t };
    }
    env
}

fn room_colour(rng: &mut Rng, n: usize, rate: f64) -> Vec<f64> {
    if n == 0 || rate <= 0.0 {
        return Vec::new();
    }
    let w = white(rng, n);
    let l1 = lowpass(&w, 80.0, rate);
    let l2 = lowpass(&w, 300.0, rate);
    let l3 = lowpass(&w, 1200.0, rate);
    let mut out: Vec<f64> = (0..n).map(|i| 0.6 * w[i] + 0.8 * l1[i] + 0.7 * l2[i] + 0.5 * l3[i]).collect();
    normalize_rms(&mut out);
    out
}

fn room_noise(rng: &mut Rng, n: usize, rate: f64) -> Vec<f64> {
    if n == 0 || rate <= 0.0 {
        return Vec::new();
    }
    let pink = room_colour(rng, n, rate);
    let mut hiss = white(rng, n);
    hiss = lowpass(&hiss, 9000.0, rate);
    normalize_rms(&mut hiss);
    let phase = rng.range(0.0, TAU);
    let mut out: Vec<f64> = (0..n)
        .map(|i| pink[i] + 0.15 * hiss[i] + 0.08 * (TAU * 100.0 * i as f64 / rate + phase).sin())
        .collect();
    normalize_rms(&mut out);
    out
}

/// One mouth drum: "p/b" (Kick), "k/ts" (Snare), "tss" (Hat) or "tsss" (Open). The length is the natural length of the
/// sound; the peak is between 0.25 and 0.9.
pub fn hit(kind: Kind, rate: f64, rng: &mut Rng) -> Vec<f32> {
    if rate <= 0.0 || !rate.is_finite() {
        return Vec::new();
    }
    let out: Vec<f64> = match kind {
        Kind::Kick => kick(rate, rng),
        Kind::Snare => snare(rate, rng),
        Kind::Hat => hat(rate, rng, false),
        Kind::Open => hat(rate, rng, true),
    };
    out.into_iter().map(|v| v as f32).collect()
}

fn kick(rate: f64, rng: &mut Rng) -> Vec<f64> {
    let dur = rng.range(0.22, 0.42);
    let n = (dur * rate) as usize;
    let t: Vec<f64> = (0..n).map(|i| i as f64 / rate).collect();
    let f0 = rng.range(58.0, 110.0);
    let drop = rng.range(1.3, 2.2);
    let drop_t = rng.range(0.012, 0.035);
    let mut phase = Vec::with_capacity(n);
    let mut p = 0.0f64;
    for ti in &t {
        let freq = f0 * (1.0 + (drop - 1.0) * (-*ti / drop_t).exp());
        p += TAU * freq / rate;
        phase.push(p);
    }
    let h2 = rng.range(0.1, 0.3);
    let mut body: Vec<f64> = phase.iter().map(|&ph| ph.sin() + h2 * (2.0 * ph + 0.3).sin()).collect();
    let t60 = rng.range(0.075, 0.17);
    let attack = envelope(n, rng.range(1.2, 3.5), rate, false);
    for (i, v) in body.iter_mut().enumerate() {
        *v *= (-6.907_755 * t[i] / t60).exp() * attack[i];
    }
    let mut nz = bandpass(&white(rng, n), rng.range(180.0, 500.0), rate, 1.2);
    normalize_rms(&mut nz);
    let nz_decay = rng.range(0.006, 0.02);
    let nz_attack = envelope(n, rng.range(0.8, 2.0), rate, false);
    for (i, v) in nz.iter_mut().enumerate() {
        *v *= (-t[i] / nz_decay).exp() * nz_attack[i];
    }
    let nz_mix = rng.range(0.03, 0.12);
    let mut sig: Vec<f64> = body.iter().zip(&nz).map(|(b, z)| b + nz_mix * z).collect();
    let drive = rng.range(0.8, 1.8);
    let peak = sig.iter().fold(0.0f64, |m, v| m.max(v.abs())).max(1e-9);
    for v in sig.iter_mut() {
        *v = (*v / peak * drive).tanh() / drive;
    }
    normalize_peak(&mut sig);
    let loud = rng.range(0.35, 0.9);
    for v in sig.iter_mut() {
        *v *= loud;
    }
    sig
}

fn snare(rate: f64, rng: &mut Rng) -> Vec<f64> {
    let dur = rng.range(0.16, 0.30);
    let n = (dur * rate) as usize;
    let t: Vec<f64> = (0..n).map(|i| i as f64 / rate).collect();
    let fb = rng.range(165.0, 260.0);
    let mut body: Vec<f64> = t
        .iter()
        .map(|ti| {
            (TAU * fb * ti).sin() + 0.4 * (TAU * 2.0 * fb * ti + 0.4).sin()
        })
        .collect();
    let body_decay = rng.range(0.018, 0.040);
    let body_attack = envelope(n, rng.range(1.0, 3.0), rate, false);
    for (i, v) in body.iter_mut().enumerate() {
        *v *= (-t[i] / body_decay).exp() * body_attack[i];
    }
    normalize_peak(&mut body);
    let fc = rng.range(1400.0, 2800.0);
    let q = rng.range(0.8, 1.6);
    let mut nz = bandpass(&white(rng, n), fc, rate, q);
    normalize_rms(&mut nz);
    let mut low = bandpass(&white(rng, n), rng.range(500.0, 900.0), rate, 1.0);
    normalize_rms(&mut low);
    for (z, l) in nz.iter_mut().zip(&low) {
        *z += 0.5 * l;
    }
    normalize_rms(&mut nz);
    let t60 = rng.range(0.065, 0.14);
    let nz_attack = envelope(n, rng.range(0.6, 1.8), rate, false);
    for (i, v) in nz.iter_mut().enumerate() {
        *v *= (-6.907_755 * t[i] / t60).exp() * nz_attack[i];
    }
    let wb = rng.range(0.5, 1.0);
    let wn = rng.range(0.7, 1.3);
    let mut sig: Vec<f64> = body.iter().zip(&nz).map(|(b, z)| wb * b + wn * z).collect();
    normalize_peak(&mut sig);
    let loud = rng.range(0.35, 0.85);
    for v in sig.iter_mut() {
        *v *= loud;
    }
    sig
}

fn hat(rate: f64, rng: &mut Rng, open: bool) -> Vec<f64> {
    let dur = if open { rng.range(0.35, 0.65) } else { rng.range(0.10, 0.20) };
    let n = (dur * rate) as usize;
    let t: Vec<f64> = (0..n).map(|i| i as f64 / rate).collect();
    let fc = rng.range(6500.0, 9500.0);
    let mut nz = highpass(&white(rng, n), rng.range(4500.0, 6500.0), rate);
    normalize_rms(&mut nz);
    let mut band = bandpass(&white(rng, n), fc, rate, 0.8);
    normalize_rms(&mut band);
    for (z, b) in nz.iter_mut().zip(&band) {
        *z = 0.6 * *z + 0.6 * b;
    }
    normalize_rms(&mut nz);
    let t60 = if open { rng.range(0.16, 0.32) } else { rng.range(0.030, 0.060) };
    let attack = envelope(n, rng.range(0.6, 2.0), rate, false);
    for (i, v) in nz.iter_mut().enumerate() {
        *v *= (-6.907_755 * t[i] / t60).exp() * attack[i];
    }
    normalize_peak(&mut nz);
    let loud = rng.range(0.25, 0.7);
    for v in nz.iter_mut() {
        *v *= loud;
    }
    nz
}

/// A take of beatbox hits as it might be recorded: hits with random gaps, the room noise of `snr_db` decibels below
/// the take's RMS. `onsets` are the true starting times in seconds and line up with `kinds`.
#[derive(Debug, Clone)]
pub struct Take {
    pub audio: Vec<f32>,
    pub clean: Vec<f32>,
    pub onsets: Vec<f64>,
    pub kinds: Vec<Kind>,
}

/// A take with the usual spacing: 0.35 s of room before it, 0.7 s after it, at least 0.22 s between hits.
pub fn take(kinds: &[Kind], rate: f64, seed: u64, snr_db: f64) -> Take {
    take_with(kinds, rate, seed, snr_db, 0.35, 0.70, 0.22)
}

/// A take with chosen lead-in, tail and minimum gap, all in seconds.
pub fn take_with(kinds: &[Kind], rate: f64, seed: u64, snr_db: f64, lead: f64, tail: f64, gap: f64) -> Take {
    let mut rng = Rng::new(seed);
    if kinds.is_empty() || rate <= 0.0 || !rate.is_finite() {
        return Take { audio: Vec::new(), clean: Vec::new(), onsets: Vec::new(), kinds: Vec::new() };
    }
    let mut parts: Vec<(f64, Vec<f32>)> = Vec::new();
    let mut onsets = Vec::new();
    let mut t = lead.max(0.0);
    for &kind in kinds {
        let s = hit(kind, rate, &mut rng);
        let len = s.len() as f64 / rate;
        parts.push((t, s));
        onsets.push(t);
        t += gap.max(0.0).max(len * 0.9) + rng.range(0.0, 0.35);
    }
    let total = t + tail.max(0.0);
    let n = (total * rate) as usize;
    let mut clean = vec![0.0f64; n];
    for (on, s) in &parts {
        let i = (on * rate).round() as usize;
        for (k, &v) in s.iter().enumerate() {
            if i + k < n {
                clean[i + k] += v as f64;
            } else {
                break;
            }
        }
    }
    let sig_rms = rms(&clean);
    let mut noise = room_noise(&mut rng, n, rate);
    let target = sig_rms / 10.0f64.powf(snr_db / 20.0);
    for v in noise.iter_mut() {
        *v *= target;
    }
    let audio: Vec<f32> = clean.iter().zip(&noise).map(|(c, z)| (c + z) as f32).collect();
    let clean_f32: Vec<f32> = clean.into_iter().map(|v| v as f32).collect();
    Take { audio, clean: clean_f32, onsets, kinds: kinds.to_vec() }
}

/// A vowel: harmonics of a gliding f0 through formant resonances, with a smooth attack and release, peak 1.
pub fn vowel(rate: f64, rng: &mut Rng, dur: f64, f0s: f64, f0e: f64, formants: &[(f64, f64, f64)], attack: f64, release: f64) -> Vec<f64> {
    let n = (dur * rate) as usize;
    if n == 0 || rate <= 0.0 {
        return Vec::new();
    }
    let t: Vec<f64> = (0..n).map(|i| i as f64 / rate).collect();
    let vib_rate = rng.range(4.0, 6.0);
    let vib_phase = rng.range(0.0, TAU);
    let mut f0 = Vec::with_capacity(n);
    let mut phase = Vec::with_capacity(n);
    let mut p = 0.0f64;
    for ti in &t {
        let mut f = f0s + (f0e - f0s) * (*ti / dur.max(1e-6));
        f *= 1.0 + 0.008 * (TAU * vib_rate * ti + vib_phase).sin();
        p += TAU * f / rate;
        f0.push(f);
        phase.push(p);
    }
    let f0_min = f0s.min(f0e).max(20.0);
    let fmax = 4500.0f64.min(rate * 0.45);
    let mut sig = vec![0.0f64; n];
    for h in 1..40 {
        if f0_min * h as f64 > fmax {
            break;
        }
        let hf = h as f64;
        let scale = 1.0 / hf.sqrt();
        for (i, s) in sig.iter_mut().enumerate() {
            let fh = f0[i] * hf;
            let mut amp = 0.0;
            for &(fc, bw, gain) in formants {
                let d = (fh - fc) / bw;
                amp += gain / (1.0 + d * d);
            }
            *s += amp * scale * (hf * phase[i] + 0.3 * hf).sin();
        }
    }
    let std0 = rms(&sig);
    let breath = 0.01 * std0;
    let w = white(rng, n);
    for (s, z) in sig.iter_mut().zip(&w) {
        *s += breath * z;
    }
    let env = envelope(n, attack * 1000.0, rate, true);
    for (i, s) in sig.iter_mut().enumerate() {
        *s *= env[i];
    }
    let rel = (release * rate) as usize;
    if rel > 2 {
        let start = n.saturating_sub(rel);
        for j in 0..(n - start) {
            let k = j as f64 / rel as f64;
            sig[start + j] *= 0.5 + 0.5 * (std::f64::consts::PI * k).cos();
        }
    }
    normalize_peak(&mut sig);
    sig
}

const VOWELS: [[(f64, f64, f64); 3]; 5] = [
    [(730.0, 90.0, 1.0), (1090.0, 110.0, 0.7), (2440.0, 170.0, 0.25)], // a
    [(270.0, 60.0, 1.0), (2290.0, 150.0, 0.5), (3010.0, 180.0, 0.3)],  // i
    [(300.0, 65.0, 1.0), (870.0, 90.0, 0.6), (2240.0, 160.0, 0.2)],   // u
    [(530.0, 80.0, 1.0), (1840.0, 130.0, 0.5), (2480.0, 170.0, 0.25)], // e
    [(570.0, 85.0, 1.0), (840.0, 95.0, 0.7), (2410.0, 170.0, 0.2)],   // o
];

/// Synthetic speech: words of gliding vowels separated by short gaps, peak 0.55. Voices like this one are what a
/// beatbox engine must leave alone.
pub fn speech(rate: f64, seconds: f64, seed: u64) -> Vec<f32> {
    speech_with(rate, seconds, seed, (0.022, 0.060), (0.16, 0.32))
}

/// Speech with chosen attack time and syllable length (both ranges in seconds): fast, short staccato syllables are the
/// hard case where a vowel starts to resemble a mouth drum.
pub fn speech_staccato(rate: f64, seconds: f64, seed: u64) -> Vec<f32> {
    speech_with(rate, seconds, seed, (0.008, 0.020), (0.10, 0.18))
}

fn speech_with(rate: f64, seconds: f64, seed: u64, attack_range: (f64, f64), syllable_range: (f64, f64)) -> Vec<f32> {
    if rate <= 0.0 || !rate.is_finite() || seconds <= 0.0 {
        return Vec::new();
    }
    let mut rng = Rng::new(seed);
    let n = (seconds * rate) as usize;
    let mut out = vec![0.0f64; n];
    let mut t = rng.range(0.15, 0.35);
    while t < seconds - 0.45 {
        let dur = rng.range(syllable_range.0, syllable_range.1);
        let f0s = rng.range(95.0, 150.0);
        let f0e = (f0s + rng.range(-25.0, 25.0)).max(70.0);
        let which = ((rng.unit() * VOWELS.len() as f64) as usize) % VOWELS.len();
        let scale = rng.range(0.92, 1.08);
        let formants: Vec<(f64, f64, f64)> = VOWELS[which].iter().map(|&(c, bw, g)| (c * scale, bw, g)).collect();
        let attack = rng.range(attack_range.0, attack_range.1);
        let release = rng.range(0.04, 0.10);
        let mut v = vowel(rate, &mut rng, dur, f0s, f0e, &formants, attack, release);
        let amp = rng.range(0.35, 0.8);
        for x in v.iter_mut() {
            *x *= amp;
        }
        let i = (t * rate).round() as usize;
        for (k, &x) in v.iter().enumerate() {
            if i + k < n {
                out[i + k] += x;
            } else {
                break;
            }
        }
        t += dur + rng.range(0.03, 0.14);
    }
    normalize_peak(&mut out);
    for x in out.iter_mut() {
        *x *= 0.55;
    }
    out.into_iter().map(|v| v as f32).collect()
}

/// A library of `count` synthetic drum samples, kinds in turn Kick, Snare, Hat, Open.
pub fn library(rate: f64, seed: u64, count: usize) -> Vec<(Kind, Vec<f32>)> {
    let mut rng = Rng::new(seed);
    let kinds = [Kind::Kick, Kind::Snare, Kind::Hat, Kind::Open];
    (0..count).map(|i| {
        let kind = kinds[i % kinds.len()];
        (kind, hit(kind, rate, &mut rng))
    }).collect()
}

/// Room tone alone, the same noise that lies under the takes, at RMS 0.02. It contains no drums and must give no hits.
pub fn room(seconds: f64, rate: f64, seed: u64) -> Vec<f32> {
    if seconds <= 0.0 || rate <= 0.0 || !rate.is_finite() {
        return Vec::new();
    }
    let n = (seconds * rate) as usize;
    let mut rng = Rng::new(seed);
    let mut noise = room_noise(&mut rng, n, rate);
    for v in noise.iter_mut() {
        *v *= 0.02;
    }
    noise.into_iter().map(|v| v as f32).collect()
}

/// Gaussian white noise at RMS `rms_level`, the same every time from `seed`. White noise is the plainest room noise;
/// the tests use it to check that a voice taught from clean examples still works in a noisy take.
pub fn white_noise(len: usize, rms_level: f64, seed: u64) -> Vec<f32> {
    if len == 0 {
        return Vec::new();
    }
    let mut rng = Rng::new(seed);
    let mut v: Vec<f64> = (0..len).map(|_| rng.gauss()).collect();
    normalize_rms(&mut v);
    for x in v.iter_mut() {
        *x *= rms_level;
    }
    v.into_iter().map(|x| x as f32).collect()
}

/// A copy of `sample` with room noise at `snr_db` below its RMS.
pub fn noisy(sample: &[f32], rate: f64, snr_db: f64, seed: u64) -> Vec<f32> {
    if sample.is_empty() || rate <= 0.0 || !rate.is_finite() {
        return sample.to_vec();
    }
    let mut rng = Rng::new(seed);
    let clean: Vec<f64> = sample.iter().map(|&v| if v.is_finite() { v as f64 } else { 0.0 }).collect();
    let mut noise = room_noise(&mut rng, sample.len(), rate);
    let target = rms(&clean) / 10.0f64.powf(snr_db / 20.0);
    for v in noise.iter_mut() {
        *v *= target;
    }
    clean.iter().zip(&noise).map(|(c, z)| (c + z) as f32).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_seed_gives_the_same_hit() {
        let a = hit(Kind::Kick, 48_000.0, &mut Rng::new(7));
        let b = hit(Kind::Kick, 48_000.0, &mut Rng::new(7));
        let c = hit(Kind::Kick, 48_000.0, &mut Rng::new(8));
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert!(!a.is_empty());
        assert!(a.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn every_kind_is_loud_enough_and_end_starts_quiet() {
        let rate = 48_000.0;
        for kind in Kind::ALL {
            let mut rng = Rng::new(3);
            let s = hit(kind, rate, &mut rng);
            assert!(s.len() > (0.08 * rate) as usize);
            let peak = s.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(peak > 0.2 && peak < 1.0, "{kind:?} peak {peak}");
            assert!(s[0].abs() < 0.05, "{kind:?} starts abruptly at {}", s[0]);
        }
    }

    #[test]
    fn rng_is_deterministic_and_centered() {
        let mut a = Rng::new(42);
        let mut b = Rng::new(42);
        let xs: Vec<f64> = (0..1000).map(|_| a.unit()).collect();
        let ys: Vec<f64> = (0..1000).map(|_| b.unit()).collect();
        assert_eq!(xs, ys);
        assert!(xs.iter().all(|&v| (0.0..1.0).contains(&v)));
        let mut g = Rng::new(9);
        let mean = (0..10_000).map(|_| g.gauss()).sum::<f64>() / 10_000.0;
        assert!(mean.abs() < 0.05, "mean {mean}");
    }

    #[test]
    fn a_take_has_the_noise_twenty_decibels_below() {
        let kinds = [Kind::Kick, Kind::Snare, Kind::Hat, Kind::Open];
        let t = take(&kinds, 48_000.0, 5, 20.0);
        assert_eq!(t.onsets.len(), 4);
        assert_eq!(t.kinds, kinds);
        assert_eq!(t.audio.len(), t.clean.len());
        let noise: Vec<f64> = t.audio.iter().zip(&t.clean).map(|(a, c)| (*a - *c) as f64).collect();
        let snr = 20.0 * (rms(&t.clean.iter().map(|&v| v as f64).collect::<Vec<_>>()) / rms(&noise)).log10();
        assert!((snr - 20.0).abs() < 0.1, "snr {snr}");
    }

    #[test]
    fn speech_is_smooth_and_moves() {
        let s = speech(48_000.0, 2.0, 11);
        assert_eq!(s.len(), 96_000);
        let peak = s.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!((peak - 0.55).abs() < 0.01);
        // A smooth signal: the largest sample-to-sample jump is small.
        let jump = s.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        assert!(jump < 0.2, "jump {jump}");
    }
}
