// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! What one drum hit looks like in numbers: seven band shares, spectral centroid, spectral flatness, pitch and pitch
//! strength, decay time, tail energy, crest factor and zero-crossing rate. The same numbers describe a taught example
//! and a heard hit, so they can be compared directly.
//!
//! Feature choices follow the drum-transcription and audio-description literature: band energies and spectral shape
//! (O. Gillet and G. Richard, "Transcription and separation of drum signals from polyphonic music", IEEE Trans. Audio
//! Speech Lang. Process. 16(3), 2008); spectral flatness (J. D. Johnston, "Transform coding of audio signals using
//! perceptual noise criteria", IEEE J. Sel. Areas Commun. 6(2), 1988; G. Peeters, "A large set of audio features for
//! sound description", CUIDADO report, 2004); pitch and periodicity by autocorrelation (A. de Cheveigné and
//! H. Kawahara, "YIN, a fundamental frequency estimator for speech and music", J. Acoust. Soc. Am. 111(4), 2002);
//! logarithmic time-frequency analysis as in M. Müller, "Fundamentals of Music Processing", Springer, 2015.

use std::f64::consts::TAU;

use crate::fft::{self, next_pow2};

/// How many numbers a hit has for the classifier.
pub const D: usize = 16;

/// Band edges in Hz: sub/low (kick), low-mid (snare body), mid, upper-mid (snare noise), presence, high, air (hats).
pub const BAND_EDGES: [f64; 8] = [30.0, 150.0, 400.0, 1200.0, 4500.0, 8000.0, 15000.0, 20000.0];

/// One hit in numbers.
#[derive(Debug, Clone, Copy, Default)]
pub struct Features {
    pub v: [f32; D],
}

fn finite(v: f64, fallback: f64) -> f64 {
    if v.is_finite() { v } else { fallback }
}

pub(crate) fn rms_window(x: &[f32], a: usize, b: usize) -> f64 {
    let b = b.min(x.len());
    if b <= a {
        return 0.0;
    }
    let sum: f64 = x[a..b].iter().map(|&v| { let v = v as f64; v * v }).sum();
    (sum / (b - a) as f64).sqrt()
}

/// Power spectrum of the first 82 ms after `onset` (2 ms before it included), Hann windowed, zero-padded to a power
/// of two. Returns the power bins and the frequency step in Hz.
pub(crate) fn power_spectrum(x: &[f32], rate: f64, onset: f64, nlim: usize) -> Option<(Vec<f64>, f64)> {
    let n = x.len();
    if n < 8 || !(rate > 0.0) || !rate.is_finite() || !onset.is_finite() {
        return None;
    }
    let o = ((onset * rate).round() as isize).clamp(0, n as isize - 1) as usize;
    let a = o.saturating_sub((0.002 * rate) as usize);
    let b = (o + (0.080 * rate) as usize).min(nlim).min(n);
    let l = b.saturating_sub(a);
    if l < 4 {
        return None;
    }
    let nfft = next_pow2(l.max(64));
    let mut re = vec![0.0f64; nfft];
    let mut im = vec![0.0f64; nfft];
    for (i, slot) in re.iter_mut().take(l).enumerate() {
        let w = 0.5 - 0.5 * (TAU * i as f64 / (l - 1) as f64).cos();
        *slot = x[a + i] as f64 * w;
    }
    fft::forward(&mut re, &mut im);
    let half = nfft / 2;
    let power: Vec<f64> = (0..=half).map(|k| re[k] * re[k] + im[k] * im[k]).collect();
    Some((power, rate / nfft as f64))
}

/// Pitch and its strength: the highest normalized autocorrelation for a period between 1/300 s and 1/40 s, over the
/// first 62 ms of the hit, with a parabolic fit around the peak.
pub(crate) fn pitch_estimate(x: &[f32], rate: f64, onset: f64, nlim: usize) -> (f64, f64) {
    let n = x.len();
    let mut pitch = 30.0f64;
    let mut strength = 0.0f64;
    if n < 32 || !(rate > 0.0) || !rate.is_finite() || !onset.is_finite() {
        return (pitch, strength);
    }
    let o = ((onset * rate).round() as isize).clamp(0, n as isize - 1) as usize;
    let pa = o.saturating_sub((0.002 * rate) as usize);
    let pb = (o + (0.060 * rate) as usize).min(nlim).min(n);
    let lp = pb.saturating_sub(pa);
    if lp < 24 {
        return (pitch, strength);
    }
    let mean: f64 = x[pa..pb].iter().map(|&v| v as f64).sum::<f64>() / lp as f64;
    let nfft = next_pow2(2 * lp);
    let mut re = vec![0.0f64; nfft];
    let mut im = vec![0.0f64; nfft];
    for i in 0..lp {
        let w = 0.5 - 0.5 * (TAU * i as f64 / (lp - 1) as f64).cos();
        re[i] = (x[pa + i] as f64 - mean) * w;
    }
    fft::forward(&mut re, &mut im);
    let half = nfft / 2;
    let mut full = vec![0.0f64; nfft];
    for k in 0..=half {
        let p = re[k] * re[k] + im[k] * im[k];
        full[k] = p;
        if k > 0 && k < half {
            full[nfft - k] = p;
        }
    }
    re.copy_from_slice(&full);
    for v in im.iter_mut() {
        *v = 0.0;
    }
    fft::inverse(&mut re, &mut im);
    let ac0 = re[0];
    if ac0 <= 1e-30 {
        return (pitch, strength);
    }
    let lag_lo = ((rate / 300.0) as usize).max(1);
    let lag_hi = ((rate / 40.0) as usize).min(lp.saturating_sub(2));
    if lag_hi <= lag_lo + 2 {
        return (pitch, strength);
    }
    let mut best = lag_lo;
    let mut best_v = f64::NEG_INFINITY;
    for k in lag_lo..lag_hi {
        let v = re[k] / ac0;
        if v > best_v {
            best_v = v;
            best = k;
        }
    }
    if best > 0 && best + 1 < lp {
        let y0 = re[best - 1] / ac0;
        let y1 = re[best] / ac0;
        let y2 = re[best + 1] / ac0;
        let den = y0 - 2.0 * y1 + y2;
        let delta = if den.abs() > 1e-12 { 0.5 * (y0 - y2) / den } else { 0.0 };
        let p = rate / (best as f64 + delta);
        if p.is_finite() && p > 20.0 && p < 500.0 {
            pitch = p;
            strength = y1.clamp(0.0, 1.0);
        }
    }
    (pitch, strength)
}

/// log10 of the spectral flatness (geometric mean over arithmetic mean of the power) between `lo` and `hi` Hz.
fn flatness(power: &[f64], step: f64, lo: f64, hi: f64) -> (f64, f64) {
    let mut sum = 0.0f64;
    let mut log_sum = 0.0f64;
    let mut count = 0usize;
    for (k, &p) in power.iter().enumerate() {
        let f = k as f64 * step;
        if f >= lo && f < hi {
            let q = p + 1e-20;
            sum += q;
            log_sum += q.ln();
            count += 1;
        }
    }
    if count == 0 || sum <= 0.0 {
        return (0.0, 0.001);
    }
    let arith = sum / count as f64;
    let geo = (log_sum / count as f64).exp();
    (arith, (geo / arith).max(0.0))
}

/// The numbers for the hit whose attack starts at `onset` seconds. `floor_rms` is the room's RMS; `limit` is where the
/// next hit starts (features of the tail stop there, so the next hit is not counted twice).
pub fn extract(x: &[f32], rate: f64, onset: f64, floor_rms: f64, limit: Option<f64>) -> Features {
    let n = x.len();
    if n < 8 || !(rate > 0.0) || !rate.is_finite() || !onset.is_finite() {
        return Features::default();
    }
    let o = ((onset * rate).round() as isize).clamp(0, n as isize - 1) as usize;
    // Where the analysis may look: never past the next hit.
    let mut nlim = n;
    if let Some(t) = limit {
        if t.is_finite() {
            let want = ((t * rate).round() as isize).max(o as isize + (0.020 * rate) as isize) as usize;
            nlim = want.min(n);
        }
    }
    let nlim = nlim.max((o + 8).min(n));
    let floor_rms = if floor_rms.is_finite() { floor_rms.max(0.0) } else { 0.0 };

    // ---- spectrum ----
    let mut bands = [0.0f32; 7];
    let mut centroid = 0.0f64;
    let mut flat_log = 0.0f64;
    let mut flat_mid_log = 0.0f64;
    if let Some((power, step)) = power_spectrum(x, rate, onset, nlim) {
        // Mid-band flatness with the room's expected share taken off each bin, so silence in a band looks quiet and
        // not noisy. Window energy: sum of squared Hann weights over the same stretch.
        let a_w = o.saturating_sub((0.002 * rate) as usize);
        let b_w = (o + (0.080 * rate) as usize).min(nlim).min(n);
        let l_w = b_w.saturating_sub(a_w);
        let mut sum_w2 = 0.0f64;
        for i in 0..l_w {
            let w = 0.5 - 0.5 * (TAU * i as f64 / (l_w.max(2) - 1) as f64).cos();
            sum_w2 += w * w;
        }
        let noise_bin = floor_rms * floor_rms * sum_w2;
        let mid_hi = 4500.0f64.min(rate * 0.45);
        let mut sel: Vec<f64> = Vec::new();
        let mut all_corr = 0.0f64;
        let mut mid_corr = 0.0f64;
        for (k, &p) in power.iter().enumerate() {
            let f = k as f64 * step;
            let pc = (p - noise_bin).max(0.0);
            if f >= 30.0 && f < 20000.0 {
                all_corr += pc;
            }
            if f >= 400.0 && f < mid_hi {
                sel.push(pc);
                mid_corr += pc;
            }
        }
        // Mid-band flatness only says something when the low mids actually carry some of the sound. A kick, whose
        // energy is all below 400 Hz, would otherwise be judged by its click in a clean example and by the room's
        // noise residual in a noisy take, and look like two different drums. With no mid energy it gets a neutral
        // value that is the same in both worlds.
        let mid_share = if all_corr > 1e-30 { mid_corr / all_corr } else { 0.0 };
        if mid_share >= 0.01 && !sel.is_empty() {
            let top = sel.iter().fold(0.0f64, |m, &v| m.max(v));
            if top > 0.0 {
                let eps = 1e-6 * top + 1e-20;
                let n = sel.len() as f64;
                let mut sum = 0.0f64;
                let mut log_sum = 0.0f64;
                for &p in &sel {
                    let q = p + eps;
                    sum += q;
                    log_sum += q.ln();
                }
                let arith = sum / n;
                let geo = (log_sum / n).exp();
                let flat = (geo / arith).clamp(0.0, 1.0);
                flat_mid_log = (flat + 0.001).log10();
            }
        } else {
            flat_mid_log = -1.29;
        }
        let mut total = 0.0f64;
        let mut sums = [0.0f64; 7];
        for (k, &p) in power.iter().enumerate() {
            let f = k as f64 * step;
            if f >= BAND_EDGES[0] && f < BAND_EDGES[7] {
                total += p;
                for (bi, w) in sums.iter_mut().enumerate() {
                    if f >= BAND_EDGES[bi] && f < BAND_EDGES[bi + 1] {
                        *w += p;
                        break;
                    }
                }
            }
        }
        if total > 1e-30 {
            for (bi, s) in sums.iter().enumerate() {
                bands[bi] = (s / total) as f32;
            }
        }
        let all: f64 = power.iter().sum();
        if all > 1e-30 {
            let weighted: f64 = power.iter().enumerate().map(|(k, &p)| k as f64 * step * p).sum();
            centroid = weighted / all;
        }
        let (arith, flat) = flatness(&power, step, 100.0, 16000.0f64.min(rate * 0.45));
        if arith > 0.0 {
            flat_log = (flat + 0.001).log10();
        }
    }

    // ---- pitch ----
    let (pitch, pitch_strength) = pitch_estimate(x, rate, onset, nlim);

    // ---- time envelope: decay time, tail, crest, zero crossings ----
    let c = (o + (0.35 * rate) as usize).min(nlim);
    let body = &x[o..c.max(o)];
    let mut t20 = 300.0f64;
    let mut tail = 0.0f64;
    let mut crest = 0.0f64;
    let mut zcr = 0.0f64;
    if !body.is_empty() {
        let peak = body.iter().fold(0.0f64, |m, &v| m.max((v as f64).abs()));
        let hlen = body.len().min((0.060 * rate) as usize);
        let rms_head = rms_window(body, 0, hlen).max(1e-12);
        crest = peak / rms_head;
        let noise_p = floor_rms * floor_rms;
        let fw = ((0.005 * rate).round() as usize).max(1);
        let nf = body.len() / fw;
        if nf > 0 {
            let mut e = vec![0.0f64; nf];
            for (i, slot) in e.iter_mut().enumerate() {
                let start = i * fw;
                let mean_sq: f64 = body[start..start + fw].iter().map(|&v| { let v = v as f64; v * v }).sum::<f64>() / fw as f64;
                *slot = (mean_sq - noise_p).max(0.0);
            }
            let mut ip = 0usize;
            for (i, &v) in e.iter().enumerate() {
                if v > e[ip] {
                    ip = i;
                }
            }
            let pk = e[ip] + 1e-14;
            let mut drop = nf - ip;
            for (i, &v) in e.iter().enumerate().skip(ip) {
                if v < pk * 0.01 {
                    drop = i - ip;
                    break;
                }
            }
            t20 = drop as f64 * 5.0;
            let early: f64 = e[ip..e.len().min(ip + 8)].iter().sum::<f64>() + 1e-14;
            let late: f64 = e[e.len().min(ip + 8)..e.len().min(ip + 40)].iter().sum::<f64>();
            tail = late / early;
        }
        let h = &body[..hlen];
        if h.len() > 1 {
            let mut changes = 0usize;
            for pair in h.windows(2) {
                if pair[0].is_sign_negative() != pair[1].is_sign_negative() {
                    changes += 1;
                }
            }
            let zc = changes as f64 / (h.len() - 1) as f64;
            zcr = zc * rate * 0.5;
        }
    }

    let mut v = [0.0f32; D];
    v[0..7].copy_from_slice(&bands);
    v[7] = finite((centroid.max(30.0) / 50.0).log2() / 8.0, 0.0) as f32;
    v[8] = flat_log as f32;
    v[9] = finite((pitch.max(30.0) / 30.0).log10(), 0.0) as f32;
    v[10] = pitch_strength as f32;
    v[11] = (t20.max(1.0)).log10() as f32;
    v[12] = (tail + 0.001).log10() as f32;
    v[13] = (crest / 5.0) as f32;
    v[14] = finite((zcr.max(20.0) / 20.0).log10(), 0.0) as f32;
    v[15] = flat_mid_log as f32;
    Features { v }
}

/// Estimate the room's RMS from the quietest tenth of 10 ms frames.
pub fn noise_floor(x: &[f32], rate: f64) -> f64 {
    if x.is_empty() || !(rate > 0.0) || !rate.is_finite() {
        return 1e-5;
    }
    let fw = ((0.010 * rate).round() as usize).max(2);
    let mut vals: Vec<f64> = Vec::new();
    let mut i = 0usize;
    while i + fw <= x.len() {
        vals.push(rms_window(x, i, i + fw));
        i += fw;
    }
    if vals.is_empty() {
        let r = rms_window(x, 0, x.len());
        return (r * 0.25).max(1e-5);
    }
    vals.sort_by(|a, b| a.total_cmp(b));
    let idx = ((vals.len() as f64) * 0.10) as usize;
    vals[idx.min(vals.len() - 1)].max(1e-5)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_gives_finite_numbers() {
        let x = vec![0.0f32; 4800];
        let f = extract(&x, 48000.0, 0.0, 1e-5, None);
        assert!(f.v.iter().all(|v| v.is_finite()));
        assert_eq!(noise_floor(&[], 48000.0), 1e-5);
    }

    #[test]
    fn empty_audio_is_safe() {
        let f = extract(&[], 48000.0, 0.0, 0.0, None);
        assert!(f.v.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn a_low_tone_has_its_energy_in_the_first_band() {
        let rate = 48000.0;
        let x: Vec<f32> = (0..4800).map(|i| (TAU * 80.0 * i as f64 / rate).sin() as f32).collect();
        let f = extract(&x, rate, 0.0, 1e-5, None);
        assert!(f.v[0] > 0.9, "low band {}", f.v[0]);
        assert!(f.v[7] < 0.3);
    }

    #[test]
    fn a_high_hiss_has_its_energy_in_the_high_bands() {
        let rate = 48000.0;
        let mut rng = crate::synth::Rng::new(3);
        let x: Vec<f32> = (0..4800).map(|i| {
            let t = i as f64 / rate;
            (0.5 * (TAU * 9000.0 * t).sin() + 0.3 * rng.gauss()) as f32
        }).collect();
        let f = extract(&x, rate, 0.0, 1e-5, None);
        let high = f.v[4] + f.v[5] + f.v[6];
        assert!(high > 0.4, "high share {high}");
    }
}
