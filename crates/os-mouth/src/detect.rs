// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! Finding attacks: when a mouth drum starts, how sharp it was, how quickly it dies away and how loud it is.
//!
//! A beatbox hit begins with a jump in energy far faster than a syllable does. The detector compares the RMS of the
//! 3 ms that start at a point with the RMS of the 8 ms just before it, ignores jumps not clearly above the room's
//! floor, and keeps local maxima. The start itself is then refined against a 1.5 ms RMS envelope. Two guards separate
//! drums from speech: the attack must reach its peak within 12.5 ms (a vowel takes tens of milliseconds), and the sound
//! must have died away 120 ms later (a vowel is held). The idea of a short-time energy flux, an adaptive floor and
//! peak picking is the classic one: J. P. Bello, C. Duxbury, M. Davies and M. Sandler, "A tutorial on onset detection
//! in music signals", IEEE Trans. Speech Audio Process. 13(5), 2005; S. Dixon, "Onset Detection Revisited", Proc.
//! DAFx-06, 2006; S. Böck and G. Widmer, "Maximum Filter Vibrato Suppression for Onset Detection", Proc. DAFx-13, 2013.

/// A candidate attack, after refining.
#[derive(Debug, Clone, Copy)]
pub struct Candidate {
    /// Start of the attack, seconds from the beginning of the audio.
    pub time: f64,
    /// RMS in the 3 ms after the attack over the RMS just before it.
    pub ratio: f64,
    /// Time from the refined start to the peak of the 1 ms envelope, milliseconds.
    pub rise_ms: f64,
    /// RMS at 120 ms after the start over the peak RMS: near zero for a drum, high for a held vowel.
    pub sustain: f64,
    /// Peak amplitude in the first 80 ms, 0..=1.
    pub loud: f32,
}

/// A jump must be at least this many times the RMS just before it.
pub const RATIO_MIN: f64 = 6.0;
/// ... and at least this many times the room's floor.
pub const FLOOR_MULT: f64 = 4.0;
/// No jump is believed below this RMS (about -66 dBFS).
pub const ABS_MIN: f64 = 5e-4;
/// Longest attack accepted as a drum, milliseconds.
pub const RISE_MAX_MS: f64 = 12.5;
/// Largest share of the peak still sounding 120 ms later; above this it is held, not hit.
pub const SUSTAIN_MAX: f64 = 0.15;
/// Candidates closer than this are the same attack.
pub const MERGE_S: f64 = 0.025;

fn rms(x: &[f32], a: usize, b: usize) -> f64 {
    let b = b.min(x.len());
    if b <= a {
        return 0.0;
    }
    let sum: f64 = x[a..b].iter().map(|&v| { let v = v as f64; v * v }).sum();
    (sum / (b - a) as f64).sqrt()
}

/// Find and refine every candidate attack in `x`, in time order. `floor_rms` is the room's RMS.
pub fn find(x: &[f32], rate: f64, floor_rms: f64) -> Vec<Candidate> {
    let n = x.len();
    if n < 8 || !(rate > 0.0) || !rate.is_finite() {
        return Vec::new();
    }
    let floor = floor_rms.max(1e-5);
    let blk = ((rate * 0.001).round() as usize).max(1);
    let nb = n / blk;
    if nb < 4 {
        return Vec::new();
    }
    // Mean square of every 1 ms block.
    let mut e = vec![0.0f64; nb];
    for (i, slot) in e.iter_mut().enumerate() {
        let s = i * blk;
        *slot = x[s..s + blk].iter().map(|&v| { let v = v as f64; v * v }).sum::<f64>() / blk as f64;
    }
    let fwd = |k: usize| -> f64 {
        if k + 3 > nb {
            return 0.0;
        }
        ((e[k] + e[k + 1] + e[k + 2]) / 3.0).sqrt()
    };
    let bwd = |k: usize| -> f64 {
        if k < 2 {
            return 1e-6;
        }
        let a = k.saturating_sub(10);
        let b = k - 2;
        if b <= a {
            return 1e-6;
        }
        let sum: f64 = e[a..b].iter().sum();
        (sum / (b - a) as f64).sqrt().max(1e-6)
    };
    let level_min = (floor * FLOOR_MULT).max(ABS_MIN);
    let mut ratio = vec![0.0f64; nb];
    let mut level = vec![0.0f64; nb];
    for k in 0..nb.saturating_sub(2) {
        let f = fwd(k);
        level[k] = f;
        let denom = bwd(k).max(floor * 0.6).max(1e-6);
        ratio[k] = f / denom;
    }
    // Cluster frames above the threshold and keep the strongest frame of each cluster.
    let mut coarse: Vec<(f64, f64)> = Vec::new();
    let mut k = 0usize;
    let nframes = nb.saturating_sub(2);
    while k < nframes {
        let first = ratio[k];
        let first_level = level[k];
        if first >= RATIO_MIN && first_level >= level_min {
            let mut j = k;
            let mut best = k;
            while j + 1 < nframes && (ratio[j + 1] >= RATIO_MIN * 0.8 || j - k < 2) {
                j += 1;
                if ratio[j] > ratio[best] {
                    best = j;
                }
            }
            if ratio[best] >= RATIO_MIN && level[best] >= level_min {
                let t = best as f64 * blk as f64 / rate;
                coarse.push((t, ratio[best]));
            }
            k = j + 1;
        } else {
            k += 1;
        }
    }
    // Merge candidates that are too close, keeping the stronger jump.
    let mut merged: Vec<(f64, f64)> = Vec::new();
    for c in coarse {
        match merged.last_mut() {
            Some(last) if c.0 - last.0 < MERGE_S => {
                if c.1 > last.1 {
                    *last = c;
                }
            }
            _ => merged.push(c),
        }
    }
    merged.into_iter().map(|(t, r)| refine(x, rate, t, r, floor)).collect()
}

fn refine(x: &[f32], rate: f64, coarse: f64, ratio: f64, floor: f64) -> Candidate {
    let n = x.len();
    let tp = (coarse * rate).round() as isize;
    let h = ((rate * 0.00025).round() as isize).max(1);
    let w = ((rate * 0.0015).round() as isize).max(2);
    let lo = (tp - (rate * 0.004).round() as isize).max(0);
    let hi = (tp + (rate * 0.030).round() as isize).min(n as isize - 1);
    // Centred 1.5 ms RMS envelope every 0.25 ms.
    let mut ts: Vec<isize> = Vec::new();
    let mut env: Vec<f64> = Vec::new();
    let mut t = lo;
    while t < hi {
        let a = (t - w).max(0) as usize;
        let b = ((t + w).max(0) as usize).min(n);
        ts.push(t);
        env.push(rms(x, a, b));
        t += h;
    }
    if env.is_empty() {
        return Candidate { time: coarse.max(0.0), ratio, rise_ms: 0.0, sustain: 0.0, loud: 0.0 };
    }
    let mut pi = 0usize;
    for (i, &v) in env.iter().enumerate() {
        if v > env[pi] {
            pi = i;
        }
    }
    let pk = env[pi];
    let thr = (floor * 2.6).max(pk * 0.18).max(0.0008);
    let mut i = pi;
    while i > 0 && env[i - 1] > thr {
        i -= 1;
    }
    let a0 = ts[i].max(0) as usize;
    let onset = a0 as f64 / rate;
    // Rise: from the start to the peak of the centred 1 ms envelope in the next 80 ms.
    let h2 = ((rate * 0.0005).round() as usize).max(1);
    let w2 = ((rate * 0.001).round() as usize).max(2);
    let end = (a0 + (0.080 * rate) as usize).min(n.saturating_sub(1));
    let mut peak_t = a0;
    let mut peak_v = 0.0f64;
    let mut u = a0;
    while u <= end {
        let aa = u.saturating_sub(w2);
        let bb = (u + w2).min(n);
        let v = rms(x, aa, bb);
        if v > peak_v {
            peak_v = v;
            peak_t = u;
        }
        u += h2;
    }
    let rise_ms = (peak_t.saturating_sub(a0)) as f64 / rate * 1000.0;
    // Sustain: RMS at 120 ms after the start over the highest 2 ms RMS around the attack.
    let mut pk2 = 0.0f64;
    let mut t0 = -0.001f64;
    while t0 <= 0.045 {
        let aa = ((onset + t0).max(0.0) * rate) as usize;
        let bb = ((onset + t0 + 0.002) * rate) as usize;
        let v = rms(x, aa.min(n), bb.min(n));
        if v > pk2 {
            pk2 = v;
        }
        t0 += 0.001;
    }
    let s0 = ((onset + 0.120) * rate) as usize;
    let s1 = ((onset + 0.122) * rate) as usize;
    let sustain = if pk2 > 1e-9 { rms(x, s0.min(n), s1.min(n)) / pk2 } else { 0.0 };
    // Loudness: peak amplitude in the first 80 ms, 0..=1.
    let end_body = (a0 + (0.080 * rate) as usize).min(n);
    let peak_amp = x[a0..end_body].iter().fold(0.0f64, |m, &v| m.max((v as f64).abs()));
    Candidate { time: onset, ratio, rise_ms, sustain, loud: peak_amp.clamp(0.0, 1.0) as f32 }
}

/// The numbers of a candidate: its features and the room's floor are not needed here.
pub fn passes(c: &Candidate) -> bool {
    c.ratio >= RATIO_MIN && c.rise_ms <= RISE_MAX_MS && c.sustain < SUSTAIN_MAX
}
