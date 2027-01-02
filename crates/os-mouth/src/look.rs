// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! A drum sample described in 24 numbers, and similarity between two descriptions.
//!
//! The numbers say what one hears: the attack (how fast it rises and how peaky it is), the tail (how long it rings, how
//! much is left late and how much is held), the level, nine band shares from sub to air, pitch and pitch strength,
//! spectral centroid, bandwidth and rolloff, two spectral flatnesses and the zero-crossing rate. Two descriptions are
//! compared on a fixed scale, so a kick is close to another kick and far from a hiss. The descriptors follow
//! G. Peeters, "A large set of audio features for sound description (similarity and classification) in the CUIDADO
//! project", 2004, and the band layout draws on the ERB scale of B. C. J. Moore and B. R. Glasberg, "Suggested formulae
//! for calculating auditory-filter bandwidths and excitation patterns", J. Acoust. Soc. Am. 74, 1983 (Glasberg &
//! Moore, "Derivation of auditory filter shapes from notched-noise data", Hearing Research 47, 1990).

use crate::detect;
use crate::features::{noise_floor, power_spectrum, pitch_estimate, rms_window};

/// How many numbers describe a sample.
pub const LOOK_LEN: usize = 24;

/// Band edges for the nine shares in a [`Look`]: 30 Hz to 20 kHz.
pub const LOOK_BAND_EDGES: [f64; 10] = [30.0, 100.0, 200.0, 400.0, 800.0, 1600.0, 3200.0, 6400.0, 12800.0, 20000.0];

/// 24 numbers that describe a drum sample. All of them are finite.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// The 24 numbers; their order is documented on [`Look::of`].
    pub values: [f32; LOOK_LEN],
}

impl Default for Look {
    fn default() -> Self {
        Look { values: [0.0; LOOK_LEN] }
    }
}

impl Look {
    /// Describe a drum sample. Works on a trimmed sample or one with silence before it; an empty or silent sample
    /// gives all zeros (still finite, never a panic).
    ///
    /// The order of the 24 numbers:
    /// 0. attack, ms from the start to 90 % of the peak
    /// 1. crest factor (peak / RMS of the first 60 ms)
    /// 2. ring time, ms until the 5 ms energy falls to 1 % of its peak
    /// 3. late energy (40 to 200 ms) over early energy (0 to 40 ms)
    /// 4. sustain: RMS 120 ms after the start over the peak RMS
    /// 5. peak amplitude
    /// 6. RMS of the first 100 ms
    /// 7 to 15. nine band shares: 30-100, 100-200, 200-400, 400-800, 800-1600, 1600-3200, 3200-6400,
    ///    6400-12800, 12800-20000 Hz
    /// 16. pitch, Hz
    /// 17. pitch strength, 0..1
    /// 18. spectral centroid, Hz
    /// 19. spectral flatness, 100 Hz to 16 kHz
    /// 20. spectral flatness, 400 Hz to 4.5 kHz
    /// 21. zero-crossing rate, Hz
    /// 22. spectral bandwidth, Hz
    /// 23. spectral rolloff (95 % of the energy), Hz
    pub fn of(audio: &[f32], rate: f64) -> Look {
        if audio.len() < 8 || !(rate > 0.0) || !rate.is_finite() {
            return Look::default();
        }
        // Work on finite samples only.
        let x: Vec<f32> = audio.iter().map(|&v| if v.is_finite() { v } else { 0.0 }).collect();
        let floor = noise_floor(&x, rate);
        let n = x.len();
        let peak_all = x.iter().fold(0.0f64, |m, &v| m.max((v as f64).abs()));
        if peak_all < 1e-6 {
            return Look::default();
        }
        // Where does it start? The strongest attack the detector hears; if the sound swells too slowly for that, the
        // first moment it is clearly above silence.
        let mut onset = 0.0f64;
        let cands = detect::find(&x, rate, floor);
        if let Some(best) = cands.iter().max_by(|a, b| a.ratio.total_cmp(&b.ratio)) {
            onset = best.time;
        } else {
            for (i, &v) in x.iter().enumerate() {
                if (v as f64).abs() > 0.05 * peak_all {
                    onset = i as f64 / rate;
                    break;
                }
            }
        }
        let o = ((onset * rate).round() as isize).clamp(0, n as isize - 1) as usize;
        let mut v = [0.0f32; LOOK_LEN];

        // ---- spectrum ----
        let mut flat_all = 0.0f64;
        let mut flat_mid = 0.0f64;
        let mut centroid_out = 0.0f64;
        let mut bandwidth_out = 0.0f64;
        let mut rolloff_out = 0.0f64;
        if let Some((power, step)) = power_spectrum(&x, rate, onset, n) {
            // Take the room's expected share off every bin, so a noisy kick still looks like a kick.
            let a_w = o.saturating_sub((0.002 * rate) as usize);
            let b_w = (o + (0.080 * rate) as usize).min(n);
            let l_w = b_w.saturating_sub(a_w);
            let mut sum_w2 = 0.0f64;
            for i in 0..l_w {
                let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / (l_w.max(2) - 1) as f64).cos();
                sum_w2 += w * w;
            }
            let noise_bin = floor * floor * sum_w2;
            let power: Vec<f64> = power.iter().map(|&p| (p - noise_bin).max(0.0)).collect();
            let top = power.iter().fold(0.0f64, |m, &v| m.max(v));
            let f_eps = 1e-6 * top + 1e-20;
            let mut total = 0.0f64;
            let mut sums = [0.0f64; 9];
            for (k, &p) in power.iter().enumerate() {
                let f = k as f64 * step;
                if f >= LOOK_BAND_EDGES[0] && f < LOOK_BAND_EDGES[9] {
                    total += p;
                    for (bi, w) in sums.iter_mut().enumerate() {
                        if f >= LOOK_BAND_EDGES[bi] && f < LOOK_BAND_EDGES[bi + 1] {
                            *w += p;
                            break;
                        }
                    }
                }
            }
            let all: f64 = power.iter().sum();
            if all > 1e-30 {
                let centroid: f64 = power.iter().enumerate().map(|(k, &p)| k as f64 * step * p).sum::<f64>() / all;
                let var = power
                    .iter()
                    .enumerate()
                    .map(|(k, &p)| {
                        let d = k as f64 * step - centroid;
                        d * d * p
                    })
                    .sum::<f64>()
                    / all;
                let bandwidth = var.max(0.0).sqrt();
                let mut rolloff = 0.0f64;
                // 95 % spectral rolloff over the audible range.
                let audible: f64 = power
                    .iter()
                    .enumerate()
                    .filter(|(k, _)| *k as f64 * step < 20000.0)
                    .map(|(_, &p)| p)
                    .sum();
                let mut cum = 0.0f64;
                if audible > 1e-30 {
                    for (k, &p) in power.iter().enumerate() {
                        let f = k as f64 * step;
                        if f >= 20000.0 {
                            break;
                        }
                        cum += p;
                        if cum >= 0.95 * audible {
                            rolloff = f;
                            break;
                        }
                    }
                }
                centroid_out = centroid;
                bandwidth_out = bandwidth;
                rolloff_out = rolloff;
            }
            if total > 1e-30 {
                for (bi, s) in sums.iter().enumerate() {
                    v[7 + bi] = (s / total) as f32;
                }
            }
            flat_all = flatness(&power, step, 100.0, 16000.0f64.min(rate * 0.45), f_eps);
            flat_mid = flatness(&power, step, 400.0, 4500.0f64.min(rate * 0.45), f_eps);
        }

        // ---- pitch ----
        let (pitch, strength) = pitch_estimate(&x, rate, onset, n);

        // ---- time envelope ----
        let body = &x[o..];
        let peak = body.iter().fold(0.0f64, |m, &q| m.max((q as f64).abs())).max(1e-12);
        let hlen = body.len().min((0.060 * rate) as usize);
        let rms_head = rms_window(body, 0, hlen).max(1e-12);
        let crest = peak / rms_head;
        // Attack: first time a 2 ms RMS reaches 90 % of its maximum within 200 ms.
        let mut attack_ms = 0.0f64;
        let mut max_env = 0.0f64;
        let end_attack = body.len().min((0.200 * rate) as usize);
        let step_h = ((0.001 * rate).round() as usize).max(1);
        let mut u = 0usize;
        while u < end_attack {
            let e = rms_window(body, u, u + step_h * 2);
            if e > max_env {
                max_env = e;
            }
            u += step_h;
        }
        if max_env > 1e-12 {
            let mut t = 0usize;
            while t < end_attack {
                if rms_window(body, t, t + step_h * 2) >= 0.9 * max_env {
                    attack_ms = t as f64 / rate * 1000.0;
                    break;
                }
                t += step_h;
            }
        }
        // Noise-compensated 5 ms energy frames over up to 600 ms.
        let noise_p = floor * floor;
        let fw = ((0.005 * rate).round() as usize).max(1);
        let body_lim = body.len().min((0.600 * rate) as usize);
        let nf = body_lim / fw;
        let mut ring_ms = 600.0f64;
        let mut late_ratio = 0.0f64;
        if nf > 0 {
            let mut e = vec![0.0f64; nf];
            for (i, slot) in e.iter_mut().enumerate() {
                let start = i * fw;
                let mean_sq: f64 = body[start..start + fw].iter().map(|&q| { let q = q as f64; q * q }).sum::<f64>() / fw as f64;
                *slot = (mean_sq - noise_p).max(0.0);
            }
            let mut ip = 0usize;
            for (i, &q) in e.iter().enumerate() {
                if q > e[ip] {
                    ip = i;
                }
            }
            let pk = e[ip] + 1e-14;
            let mut drop = nf - ip;
            for (i, &q) in e.iter().enumerate().skip(ip) {
                if q < pk * 0.01 {
                    drop = i - ip;
                    break;
                }
            }
            ring_ms = drop as f64 * 5.0;
            let early: f64 = e[..nf.min(8)].iter().sum::<f64>() + 1e-14;
            let late: f64 = e[nf.min(8)..nf.min(40)].iter().sum::<f64>();
            late_ratio = (late / early).clamp(0.0, 4.0);
        }
        // Sustain at 120 ms.
        let mut pk2 = 0.0f64;
        let mut t0 = -0.001f64;
        while t0 <= 0.045 {
            let aa = (((onset + t0).max(0.0)) * rate) as usize;
            let bb = (((onset + t0 + 0.002).max(0.0)) * rate) as usize;
            let q = rms_window(&x, aa.min(n), bb.min(n));
            if q > pk2 {
                pk2 = q;
            }
            t0 += 0.001;
        }
        let mut sustain = 0.0f64;
        if pk2 > 1e-9 {
            let s0 = (((onset + 0.120) * rate) as usize).min(n);
            let s1 = (((onset + 0.122) * rate) as usize).min(n);
            sustain = (rms_window(&x, s0, s1) / pk2).clamp(0.0, 4.0);
        }
        let rms100 = rms_window(body, 0, body.len().min((0.100 * rate) as usize));
        // Zero crossings over the first 60 ms.
        let mut zcr = 0.0f64;
        let h = &body[..hlen];
        if h.len() > 1 {
            let mut changes = 0usize;
            for pair in h.windows(2) {
                if pair[0].is_sign_negative() != pair[1].is_sign_negative() {
                    changes += 1;
                }
            }
            zcr = changes as f64 / (h.len() - 1) as f64 * rate * 0.5;
        }

        v[0] = attack_ms as f32;
        v[1] = crest as f32;
        v[2] = ring_ms as f32;
        v[3] = late_ratio as f32;
        v[4] = sustain as f32;
        v[5] = peak.min(10.0) as f32;
        v[6] = rms100 as f32;
        v[16] = pitch as f32;
        v[17] = strength as f32;
        v[18] = centroid_out as f32;
        v[19] = flat_all as f32;
        v[20] = flat_mid as f32;
        v[21] = zcr as f32;
        v[22] = bandwidth_out as f32;
        v[23] = rolloff_out as f32;
        for slot in v.iter_mut() {
            if !slot.is_finite() {
                *slot = 0.0;
            }
        }
        Look { values: v }
    }

    /// The numbers as a slice.
    pub fn numbers(&self) -> &[f32; LOOK_LEN] {
        &self.values
    }
}

fn flatness(power: &[f64], step: f64, lo: f64, hi: f64, eps: f64) -> f64 {
    let mut sum = 0.0f64;
    let mut log_sum = 0.0f64;
    let mut count = 0usize;
    for (k, &p) in power.iter().enumerate() {
        let f = k as f64 * step;
        if f >= lo && f < hi {
            let q = p + eps;
            sum += q;
            log_sum += q.ln();
            count += 1;
        }
    }
    if count == 0 || sum <= 0.0 {
        return 0.0;
    }
    let arith = sum / count as f64;
    let geo = (log_sum / count as f64).exp();
    (geo / arith).clamp(0.0, 1.0)
}

/// Similarity between two descriptions: 1 for the same numbers, falling towards 0 for far apart. Level and pitch are
/// compared on log scales so a slightly quieter or higher copy still matches.
pub fn similarity(a: &Look, b: &Look) -> f32 {
    const W: [f32; LOOK_LEN] = [
        0.8, 0.6, 1.2, 1.0, 0.8, 0.3, 0.3, // attack, crest, ring, late, sustain, peak, rms
        1.4, 1.4, 1.4, 1.4, 1.4, 1.4, 1.4, 1.4, 1.4, // nine bands
        0.8, 0.6, 1.4, 0.7, 0.7, 0.3, 0.7, 0.7, // pitch, strength, centroid, flat, flatmid, zcr, width, rolloff
    ];
    const S: [f32; LOOK_LEN] = [
        0.9, 0.9, 1.0, 0.8, 0.35, 0.3, 0.2, // attack, crest, ring, late, sustain, peak, rms
        0.18, 0.18, 0.18, 0.18, 0.18, 0.18, 0.18, 0.18, 0.18, // nine bands
        0.7, 0.25, 0.9, 0.9, 0.8, 0.8, 0.9, 0.9, // pitch, strength, centroid, flat, flatmid, zcr, width, rolloff
    ];
    let mut sum = 0.0f64;
    let mut wsum = 0.0f64;
    for i in 0..LOOK_LEN {
        let (ta, tb) = (transform(i, a.values[i]), transform(i, b.values[i]));
        let d = (ta - tb) as f64;
        let s = S[i].max(1e-6) as f64;
        let w = W[i] as f64;
        sum += w * (d / s) * (d / s);
        wsum += w;
    }
    if wsum <= 0.0 {
        return 0.0;
    }
    let d = (sum / wsum).sqrt();
    (-0.5 * d * d).exp() as f32
}

fn transform(i: usize, v: f32) -> f32 {
    let v = if v.is_finite() { v.max(0.0) } else { 0.0 };
    match i {
        0 => (1.0 + v / 5.0).ln(),
        1 => (1.0 + v).ln(),
        2 => (1.0 + v / 10.0).ln(),
        3 => (1.0 + v).ln(),
        16 => v.max(30.0).ln(),
        17 => v,
        18 => v.max(30.0).ln(),
        19 | 20 => (v + 0.002).ln(),
        21 => v.max(20.0).ln(),
        22 => v.max(30.0).ln(),
        23 => v.max(30.0).ln(),
        _ => v,
    }
}

/// Put a list of descriptions in order, most similar first. Each entry is the original index in `library` and a score
/// from 0 to 1 (1 = the same numbers).
pub fn like(query: &Look, library: &[Look]) -> Vec<(usize, f32)> {
    let mut out: Vec<(usize, f32)> = library.iter().enumerate().map(|(i, l)| (i, similarity(query, l))).collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_and_empty_are_finite() {
        for input in [&[][..], &[0.0f32; 4410][..]] {
            let l = Look::of(input, 44100.0);
            assert_eq!(l.values.len(), 24);
            assert!(l.values.iter().all(|v| v.is_finite()));
            assert_eq!(l, Look::default());
        }
    }

    #[test]
    fn a_kick_and_a_hiss_do_not_look_alike() {
        let mut rng = crate::synth::Rng::new(4);
        let k = crate::synth::hit(crate::Kind::Kick, 48000.0, &mut rng);
        let h = crate::synth::hit(crate::Kind::Hat, 48000.0, &mut rng);
        let lk = Look::of(&k, 48000.0);
        let lh = Look::of(&h, 48000.0);
        assert!(lk.values.iter().all(|v| v.is_finite()));
        assert!(lh.values.iter().all(|v| v.is_finite()));
        assert!(lk.values[18] < 2000.0, "kick centroid {}", lk.values[18]);
        assert!(lh.values[18] > 4000.0, "hat centroid {}", lh.values[18]);
        let kick_low = lk.values[7] + lk.values[8];
        assert!(kick_low > 0.6, "kick low bands {kick_low}");
        let hat_high = lh.values[13] + lh.values[14] + lh.values[15];
        assert!(hat_high > 0.4, "hat high bands {hat_high}");
        let same = similarity(&lk, &lk);
        let other = similarity(&lk, &lh);
        assert!((same - 1.0).abs() < 1e-6);
        assert!(other < 0.5, "kick vs hat {other}");
    }

    #[test]
    fn like_orders_and_handles_empty() {
        let mut rng = crate::synth::Rng::new(9);
        let a = Look::of(&crate::synth::hit(crate::Kind::Snare, 48000.0, &mut rng), 48000.0);
        let b = Look::of(&crate::synth::hit(crate::Kind::Hat, 48000.0, &mut rng), 48000.0);
        let c = Look::of(&crate::synth::hit(crate::Kind::Snare, 48000.0, &mut rng), 48000.0);
        let ranked = like(&a, &[b, c]);
        assert_eq!(ranked.len(), 2);
        assert_eq!(ranked[0].0, 1, "the other snare is closer than the hat");
        assert!(ranked[0].1 >= ranked[1].1);
        assert!(ranked.iter().all(|(_, s)| (0.0..=1.0).contains(s)));
        assert!(like(&a, &[]).is_empty());
        let bad = Look { values: [f32::NAN; LOOK_LEN] };
        let r = like(&bad, &[a]);
        assert!(r.len() == 1 && r[0].1.is_finite());
    }
}
