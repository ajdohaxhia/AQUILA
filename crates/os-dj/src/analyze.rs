// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA
//
// Track analysis for the DJ decks: a beat grid (tempo and first beat) and a three-band waveform
// envelope for drawing the overview. Everything is computed in one pass, is deterministic, and
// uses only this crate's filters.
//
// Sources: M. Müller, "Fundamentals of Music Processing" (Springer 2015), chapter 3 (onset
// detection, tempo estimation by autocorrelation and beat phase by a comb search); the three-band
// split follows the low / mid / high layout of the equaliser (R. Bristow-Johnson, "Cookbook formulae
// for audio EQ biquad filter coefficients").

use crate::filter::BiquadCoeffs;
use crate::math::{MAX_BPM, MIN_BPM};
use crate::track::{Grid, Track};

/// Default number of waveform columns per second when drawing.
pub const DEFAULT_COLUMNS_PER_SECOND: f64 = 200.0;
/// Largest number of waveform columns for a very long track.
pub const MAX_COLUMNS: usize = 16384;
/// Low band edge: below this is the bass.
pub const LOW_HZ: f64 = 150.0;
/// High band edge: above this are the highs.
pub const HIGH_HZ: f64 = 2500.0;

/// Result of [`analyze`]: the detected beat grid and the three-band waveform.
#[derive(Clone, Debug, PartialEq)]
pub struct Analysis {
    /// Detected beat grid: `first` is the frame of the first beat at `rate` Hz, `bpm` the tempo.
    pub grid: Grid,
    /// Three envelopes, low / mid / high, each `columns` values in 0..1 for drawing.
    pub bands: [Vec<f32>; 3],
    /// Number of drawing columns (the length of every band).
    pub columns: usize,
    /// Columns per second used for `bands`.
    pub columns_per_second: f64,
    /// Sample rate of the analysed audio, in Hz.
    pub rate: u32,
}

impl Analysis {
    /// One band's envelope: 0 = low, 1 = mid, 2 = high.
    pub fn band(&self, band: usize) -> &[f32] {
        self.bands.get(band).map_or(&[], |b| b.as_slice())
    }

    /// Length of the waveform in seconds.
    pub fn seconds(&self) -> f64 {
        if self.columns_per_second > 0.0 { self.columns as f64 / self.columns_per_second } else { 0.0 }
    }
}

/// Analyzes a whole [`Track`] at its own rate.
pub fn analyze(track: &Track) -> Analysis {
    analyze_audio(&track.audio[0], &track.audio[1], track.rate)
}

/// Analyzes stereo audio (planar channels) at `rate` Hz, with [`DEFAULT_COLUMNS_PER_SECOND`]
/// waveform columns per second.
pub fn analyze_audio(left: &[f32], right: &[f32], rate: u32) -> Analysis {
    let rate = rate.max(1);
    let n = left.len().min(right.len());
    let grid = detect_grid(left, right, n, rate);
    let bands = band_waveform(left, right, n, rate, DEFAULT_COLUMNS_PER_SECOND);
    let columns = bands[0].len();
    Analysis { grid, bands, columns, columns_per_second: DEFAULT_COLUMNS_PER_SECOND, rate }
}

/// Analyzes a mono signal at `rate` Hz.
pub fn analyze_mono(audio: &[f32], rate: u32) -> Analysis {
    analyze_audio(audio, audio, rate)
}

/// Detects the tempo and the first beat from the onset envelope.
fn detect_grid(left: &[f32], right: &[f32], n: usize, rate: u32) -> Grid {
    let rough = rough_grid(left, right, n, rate);
    refine(left, right, n, rate, rough).unwrap_or(rough)
}

/// How hard the sound sets in, every three milliseconds: two followers that rise at once and fall slowly, one for what is
/// below 150 Hz and one for the rest, so that the waves of a bass are not taken for beats.
fn onsets(left: &[f32], right: &[f32], n: usize, hop: usize, rate: f64) -> Vec<f32> {
    let low = 1.0 - (-std::f64::consts::TAU * 150.0 / rate).exp();
    let fall = (-1.0 / (0.06 * rate)).exp();
    let (mut a, mut b, mut lows, mut highs) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let mut before = [0.0f64; 2];
    let mut out = Vec::with_capacity(n / hop + 1);
    for part in 0..n / hop {
        for i in part * hop..(part + 1) * hop {
            let m = 0.5 * (left[i] as f64 + right[i] as f64);
            let m = if m.is_finite() { m } else { 0.0 };
            a += low * (m - a);
            b += low * (a - b);
            lows = (lows * fall).max(b.abs());
            highs = (highs * fall).max((m - b).abs());
        }
        let now = [lows.sqrt(), highs.sqrt()];
        out.push((1.5 * (now[0] - before[0]).max(0.0) + 0.6 * (now[1] - before[1]).max(0.0)) as f32);
        before = now;
    }
    out
}

/// The tempo to a hundredth of a beat a minute and the beat to a few milliseconds. The onsets of the whole song are counted
/// against a steady clock: only the right one still goes with them after four minutes. `None` for what has no beat.
fn refine(left: &[f32], right: &[f32], n: usize, rate: u32, rough: Grid) -> Option<Grid> {
    let hop = (rate as usize * 3 / 1000).max(1);
    let hz = rate as f64 / hop as f64;
    // Six minutes say as much as an hour.
    let n = n.min(rate as usize * 360);
    let env = onsets(left, right, n, hop, rate as f64);
    if env.len() < (8.0 * hz) as usize { return None; }
    let mean = env.iter().map(|v| *v as f64).sum::<f64>() / env.len() as f64;
    if mean <= 1.0e-9 { return None; }
    // How much of the onsets goes with a clock of `bpm`, its halves and its quarters.
    let with = |bpm: f64| -> f64 {
        [(1.0, 1.0), (2.0, 0.8), (4.0, 0.4)].into_iter().map(|(times, weight)| {
            let (sin, cos) = (std::f64::consts::TAU * bpm / 60.0 * times / hz).sin_cos();
            let (mut c, mut s, mut re, mut im) = (1.0f64, 0.0f64, 0.0f64, 0.0f64);
            for (k, v) in env.iter().enumerate() {
                let v = *v as f64 - mean;
                re += v * c;
                im += v * s;
                (c, s) = (c * cos - s * sin, c * sin + s * cos);
                // The turning number stays as long as it was.
                if k & 1023 == 1023 { let l = 1.0 / (c * c + s * s).sqrt(); c *= l; s *= l; }
            }
            weight * (re * re + im * im).sqrt()
        }).sum()
    };
    let seconds = env.len() as f64 / hz;
    let middle = rough.sanitized().bpm;
    let step = (3.0 / seconds).clamp(0.008, 0.2);
    let wide = 0.03 * middle;
    let many = (2.0 * wide / step).ceil() as usize;
    let scores: Vec<f64> = (0..=many).map(|k| with(middle - wide + k as f64 * step)).collect();
    let best = (0..scores.len()).max_by(|a, b| scores[*a].total_cmp(&scores[*b]))?;
    let (a, b, c) = (scores[best.saturating_sub(1)], scores[best], scores[(best + 1).min(many)]);
    let lean = if a + c < 2.0 * b { (0.5 * (a - c) / (a - 2.0 * b + c)).clamp(-0.5, 0.5) } else { 0.0 };
    let mut bpm = middle - wide + (best as f64 + lean) * step;
    // Songs are made at whole numbers, and some at halves: one of those, if it goes with them as well as any.
    let top = with(bpm);
    for unit in [1.0, 2.0] {
        let whole = (bpm * unit).round() / unit;
        if (whole - bpm).abs() < (1.0 / seconds).clamp(0.01, 0.2) && with(whole) > 0.985 * top { bpm = whole; break; }
    }
    let bpm = bpm.clamp(MIN_BPM, MAX_BPM);
    // All beats laid over each other: where they set in together is the beat.
    const PARTS: usize = 240;
    let lay = |bpm: f64| {
        let (long, mut fold) = (60.0 / bpm * hz, [0.0f64; PARTS]);
        for (k, v) in env.iter().enumerate() {
            let at = ((k as f64 + 0.5) / long).fract() * PARTS as f64;
            fold[(at as usize).min(PARTS - 1)] += *v as f64;
        }
        let near: Vec<f64> = (0..PARTS).map(|k| (-3i32..=3).map(|d| fold[(k as i32 + d).rem_euclid(PARTS as i32) as usize]).sum()).collect();
        let peak = (0..PARTS).max_by(|a, b| near[*a].total_cmp(&near[*b])).unwrap_or(0);
        (long, fold, peak, near[(peak + PARTS / 2) % PARTS] / near[peak].max(1.0e-12))
    };
    let (mut bpm, mut laid) = (bpm, lay(bpm));
    // What is as strong between the beats as on them goes twice as fast.
    if laid.3 > 0.8 && 2.0 * bpm <= 190.0 { bpm *= 2.0; laid = lay(bpm); }
    let (long, fold, peak, _) = laid;
    let (mut sum, mut all) = (0.0, 0.0);
    for d in -4i32..=4 { let v = fold[(peak as i32 + d).rem_euclid(PARTS as i32) as usize]; sum += v * d as f64; all += v; }
    let at = (peak as f64 + 0.5 + if all > 0.0 { sum / all } else { 0.0 }) / PARTS as f64 * long * hop as f64;
    // A sound is heard to set in a moment after it begins.
    let beat = long * hop as f64;
    let first = (at - 0.002 * rate as f64).rem_euclid(beat);
    // One that begins with the song does not begin a beat later.
    let first = if first > beat - 0.012 * rate as f64 { 0.0 } else { first };
    Some(Grid::new(first, bpm))
}

fn rough_grid(left: &[f32], right: &[f32], n: usize, rate: u32) -> Grid {
    let hop = (rate as usize / 100).max(1);
    let frames = if n >= hop { n / hop } else { 0 };
    if frames < 8 {
        return Grid::default();
    }
    // Onset strength: half-wave rectified rise of the short-time RMS level.
    let mut raw = vec![0.0f32; frames];
    let mut previous = 0.0f32;
    let mut total = 0.0f64;
    for (k, slot) in raw.iter_mut().enumerate() {
        let start = k * hop;
        let end = (start + hop).min(n);
        let mut sum = 0.0f64;
        for i in start..end {
            let m = 0.5 * (left[i] as f64 + right[i] as f64);
            if m.is_finite() {
                sum += m * m;
            }
        }
        let rms = (sum / (end - start).max(1) as f64).sqrt() as f32;
        let rise = (rms - previous).max(0.0);
        *slot = rise;
        previous = rms;
        total += rise as f64;
    }
    if total <= 1.0e-9 {
        return Grid::default();
    }
    // Mean-removed copy for the autocorrelation.
    let mean = raw.iter().map(|&v| v as f64).sum::<f64>() / frames as f64;
    let envelope: Vec<f32> = raw.iter().map(|&v| (v as f64 - mean) as f32).collect();
    let hop_seconds = hop as f64 / rate as f64;
    let lag_min = ((60.0 / 185.0) / hop_seconds).floor().max(1.0) as usize;
    let lag_max = ((60.0 / 65.0) / hop_seconds).ceil() as usize;
    let lag_max = lag_max.min(frames.saturating_sub(2)).max(lag_min);
    if lag_max <= lag_min {
        return Grid::default();
    }
    let mut scores = vec![0.0f64; lag_max + 1];
    for lag in lag_min..=lag_max {
        let mut sum = 0.0f64;
        let count = frames - lag;
        for k in 0..count {
            sum += envelope[k] as f64 * envelope[k + lag] as f64;
        }
        let bpm = 60.0 / (lag as f64 * hop_seconds);
        let prior = (-0.5 * ((bpm / 120.0).log2() / 0.9).powi(2)).exp();
        scores[lag] = sum / count.max(1) as f64 * prior;
    }
    let mut best_lag = lag_min;
    for lag in lag_min..=lag_max {
        if scores[lag] > scores[best_lag] {
            best_lag = lag;
        }
    }
    // Refine the period at fractional lags around the best integer lag.
    let coarse = 60.0 / (best_lag as f64 * hop_seconds);
    let mut bpm = coarse;
    let mut best_score = f64::NEG_INFINITY;
    let steps = 81;
    for step in 0..steps {
        let candidate = coarse * (0.97 + 0.06 * step as f64 / (steps - 1) as f64);
        let lag = 60.0 / candidate / hop_seconds;
        if lag < 1.0 || lag >= (frames - 1) as f64 {
            continue;
        }
        let mut sum = 0.0f64;
        let last = (frames as f64 - lag - 1.0).floor() as usize;
        for k in 0..last {
            let pos = k as f64 + lag;
            let i = pos.floor() as usize;
            let t = (pos - i as f64) as f32;
            let v = envelope[i] * (1.0 - t) + envelope[i + 1] * t;
            sum += envelope[k] as f64 * v as f64;
        }
        let score = sum / last.max(1) as f64;
        if score > best_score {
            best_score = score;
            bpm = candidate;
        }
    }
    bpm = bpm.clamp(MIN_BPM, MAX_BPM);
    // Beat phase: the offset in one beat period where a pulse train collects the most onset.
    let period_hops = 60.0 / bpm / hop_seconds;
    let mut best_phase = 0.0f64;
    let mut best_phase_score = f64::NEG_INFINITY;
    let candidates = 192usize;
    for j in 0..candidates {
        let offset = period_hops * j as f64 / candidates as f64;
        let mut sum = 0.0f64;
        let mut pos = offset;
        while pos < (frames - 1) as f64 {
            let i = pos.floor() as usize;
            let t = (pos - i as f64) as f32;
            sum += (raw[i] * (1.0 - t) + raw[i + 1] * t) as f64;
            pos += period_hops;
        }
        if sum > best_phase_score {
            best_phase_score = sum;
            best_phase = offset;
        }
    }
    // Refine tempo and first beat by fitting a line through the onset peaks: each peak p is
    // assigned to a beat k, p = first + k * period. Works when the track has clear onsets; falls
    // back to the comb estimate otherwise.
    let peak_floor = 0.08 * raw.iter().cloned().fold(0.0f32, f32::max) as f64;
    let mut peaks: Vec<f64> = Vec::new();
    for i in 0..frames {
        let a = if i > 0 { raw[i - 1] as f64 } else { 0.0 };
        let b = raw[i] as f64;
        let c = if i + 1 < frames { raw[i + 1] as f64 } else { 0.0 };
        if b > peak_floor && b >= a && b >= c {
            let denom = a - 2.0 * b + c;
            let delta = if denom.abs() > 1e-12 { 0.5 * (a - c) / denom } else { 0.0 };
            peaks.push(i as f64 + delta.clamp(-0.5, 0.5));
        }
    }
    let mut sum_k = 0.0f64;
    let mut sum_p = 0.0f64;
    let mut sum_kk = 0.0f64;
    let mut sum_kp = 0.0f64;
    let mut count = 0usize;
    let mut k_min = i64::MAX;
    let mut k_max = i64::MIN;
    for &p in &peaks {
        let k = ((p - best_phase) / period_hops).round() as i64;
        let residual = p - (best_phase + k as f64 * period_hops);
        if residual.abs() <= 0.25 * period_hops {
            sum_k += k as f64;
            sum_p += p;
            sum_kk += (k * k) as f64;
            sum_kp += k as f64 * p;
            count += 1;
            k_min = k_min.min(k);
            k_max = k_max.max(k);
        }
    }
    let mut first = best_phase;
    if count >= 3 && k_max > k_min {
        let count_f = count as f64;
        let denom = sum_kk - sum_k * sum_k / count_f;
        if denom.abs() > 1e-9 {
            let slope = (sum_kp - sum_k * sum_p / count_f) / denom;
            if slope > 0.0 && (60.0 / (slope * hop_seconds)).is_finite() {
                let intercept = sum_p / count_f - slope * (sum_k / count_f);
                let fitted_bpm = (60.0 / (slope * hop_seconds)).clamp(MIN_BPM, MAX_BPM);
                if (fitted_bpm - bpm).abs() < 0.1 * bpm {
                    bpm = fitted_bpm;
                    let fitted_period = 60.0 / bpm / hop_seconds;
                    let mut f = intercept;
                    if f < -0.25 {
                        f = f.rem_euclid(fitted_period);
                    } else if f < 0.0 {
                        f = 0.0;
                    }
                    if f >= fitted_period {
                        f = f.rem_euclid(fitted_period);
                    }
                    if f <= 0.0 || f < fitted_period {
                        first = f;
                    }
                }
            }
        }
    }
    Grid::new(first * hop as f64, bpm)
}

/// Computes the three-band waveform envelope for drawing.
fn band_waveform(left: &[f32], right: &[f32], n: usize, rate: u32, columns_per_second: f64) -> [Vec<f32>; 3] {
    let duration = n as f64 / rate as f64;
    let columns = ((duration * columns_per_second).round() as usize).clamp(1, MAX_COLUMNS);
    let mut bands = [vec![0.0f32; columns], vec![0.0f32; columns], vec![0.0f32; columns]];
    if n == 0 {
        return bands;
    }
    let rate_f = rate as f64;
    let lp_low = BiquadCoeffs::low_pass(LOW_HZ, 0.7071, rate_f);
    let hp_low = BiquadCoeffs::high_pass(LOW_HZ, 0.7071, rate_f);
    let lp_high = BiquadCoeffs::low_pass(HIGH_HZ, 0.7071, rate_f);
    let hp_high = BiquadCoeffs::high_pass(HIGH_HZ, 0.7071, rate_f);
    // Two cascaded sections per edge give a 24 dB/octave split, so a pure tone stays mostly in its
    // own band.
    let state = |c: BiquadCoeffs| BiquadState::new(c);
    let mut low_a = state(lp_low);
    let mut low_b = state(lp_low);
    let mut mid_hp_a = state(hp_low);
    let mut mid_hp_b = state(hp_low);
    let mut mid_lp_a = state(lp_high);
    let mut mid_lp_b = state(lp_high);
    let mut high_a = state(hp_high);
    let mut high_b = state(hp_high);
    for i in 0..n {
        let m = 0.5 * (left[i] as f64 + right[i] as f64);
        let x = if m.is_finite() { m } else { 0.0 };
        let low = low_b.run(low_a.run(x));
        let mid = mid_lp_b.run(mid_lp_a.run(mid_hp_b.run(mid_hp_a.run(x))));
        let high = high_b.run(high_a.run(x));
        let col = ((i as u128 * columns as u128) / n.max(1) as u128) as usize;
        let col = col.min(columns - 1);
        bands[0][col] = bands[0][col].max(low.abs() as f32);
        bands[1][col] = bands[1][col].max(mid.abs() as f32);
        bands[2][col] = bands[2][col].max(high.abs() as f32);
    }
    // Normalise all three bands together so their relative level is kept in the drawing.
    let mut peak = 0.0f32;
    for band in &bands {
        for &v in band {
            if v.is_finite() {
                peak = peak.max(v);
            }
        }
    }
    if peak > 1.0e-12 {
        for band in &mut bands {
            for v in band.iter_mut() {
                *v = (*v / peak).clamp(0.0, 1.0);
            }
        }
    }
    bands
}

/// A small mono biquad used only by the analysis filter chain.
struct BiquadState {
    c: BiquadCoeffs,
    z1: f64,
    z2: f64,
}

impl BiquadState {
    fn new(c: BiquadCoeffs) -> Self {
        Self { c, z1: 0.0, z2: 0.0 }
    }

    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let y = self.c.b0 * x + self.z1;
        self.z1 = self.c.b1 * x - self.c.a1 * y + self.z2;
        self.z2 = self.c.b2 * x - self.c.a2 * y;
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::track::Track;

    fn click_track(bpm: f64, first_seconds: f64, seconds: f64, rate: u32) -> Track {
        let n = (seconds * rate as f64) as usize;
        let mut l = vec![0.0f32; n];
        let mut r = vec![0.0f32; n];
        let beat = 60.0 / bpm * rate as f64;
        let mut at = first_seconds * rate as f64;
        while at < n as f64 - 400.0 {
            let start = at.round() as usize;
            for k in 0..300 {
                let env = (-(k as f64) / 60.0).exp();
                let v = (0.8 * env * (std::f64::consts::TAU * 1000.0 * k as f64 / rate as f64).sin()) as f32;
                if start + k < n {
                    l[start + k] += v;
                    r[start + k] += v;
                }
            }
            at += beat;
        }
        Track::new([l, r], rate, Grid::new(0.0, bpm))
    }

    fn tone_track(hz: f64, seconds: f64, rate: u32) -> Track {
        let n = (seconds * rate as f64) as usize;
        let v: Vec<f32> =
            (0..n).map(|i| (0.5 * (std::f64::consts::TAU * hz * i as f64 / rate as f64).sin()) as f32).collect();
        Track::new([v.clone(), v], rate, Grid::new(0.0, 120.0))
    }

    #[test]
    fn a_click_track_gives_back_its_tempo_and_first_beat() {
        for (bpm, first, rate) in
            [(120.0, 0.25, 48000u32), (128.0, 0.1, 48000), (100.0, 0.0, 44100), (90.0, 0.3, 48000)]
        {
            let track = click_track(bpm, first, 8.0, rate);
            let analysis = analyze(&track);
            assert!((analysis.grid.bpm - bpm).abs() < 0.6, "bpm {} expected {bpm}", analysis.grid.bpm);
            let error_ms = (analysis.grid.first - first * rate as f64).abs() / rate as f64 * 1000.0;
            assert!(error_ms < 20.0, "first beat off by {error_ms} ms for {bpm} BPM");
            assert_eq!(analysis.columns, analysis.bands[0].len());
            assert_eq!(analysis.columns, analysis.bands[1].len());
            assert_eq!(analysis.columns, analysis.bands[2].len());
        }
    }

    #[test]
    fn silence_gives_a_default_grid_and_zero_bands() {
        let track = Track::new([vec![0.0f32; 48000], vec![0.0f32; 48000]], 48000, Grid::default());
        let analysis = analyze(&track);
        assert_eq!(analysis.grid.bpm, 120.0);
        assert_eq!(analysis.grid.first, 0.0);
        assert!(analysis.bands.iter().all(|b| b.iter().all(|&v| v == 0.0)));
        let empty = analyze_mono(&[], 48000);
        assert_eq!(empty.columns, 1);
        assert_eq!(empty.bands[0].len(), 1);
    }

    #[test]
    fn each_tone_lands_in_its_own_band() {
        for (hz, band) in [(60.0, 0usize), (1000.0, 1), (8000.0, 2)] {
            let track = tone_track(hz, 1.0, 48000);
            let analysis = analyze(&track);
            let peak = |b: usize| analysis.bands[b].iter().cloned().fold(0.0f32, f32::max);
            let p = peak(band);
            assert!(p > 0.9, "{hz} Hz: band {band} peak {p}");
            for other in 0..3 {
                if other != band {
                    let q = peak(other);
                    assert!(q < 0.2 * p, "{hz} Hz: band {other} leaks with peak {q} (own {p})");
                }
            }
        }
    }

    #[test]
    fn analysis_is_deterministic_and_scales_its_columns() {
        let track = click_track(120.0, 0.0, 4.0, 48000);
        let a = analyze(&track);
        let b = analyze(&track);
        assert_eq!(a.grid, b.grid);
        assert_eq!(a.bands, b.bands);
        assert_eq!(a.columns, 800);
    }

    /// Kicks, and a bass between them, that begin after a while.
    fn kicks(bpm: f64, first: f64, seconds: f64, rate: u32) -> Vec<f32> {
        let r = f64::from(rate);
        let mut out = vec![0.0f32; (seconds * r) as usize];
        let beat = 60.0 / bpm;
        for b in 0.. {
            let at = first + f64::from(b) * beat;
            if at + 0.3 > seconds { break }
            let from = (at * r).round() as usize;
            for n in 0..(0.25 * r) as usize {
                let t = n as f64 / r;
                let kick = 0.7 * (-t * 15.0).exp() * (std::f64::consts::TAU * (48.0 * t + 1.9 * (1.0 - (-t * 38.0).exp()))).sin();
                let bass = 0.18 * (-t * 4.0).exp() * (std::f64::consts::TAU * 55.0 * t).sin();
                if let Some(v) = out.get_mut(from + n) { *v += kick as f32; }
                if let Some(v) = out.get_mut(from + (0.5 * beat * r) as usize + n) { *v += bass as f32; }
            }
        }
        out
    }

    #[test]
    fn the_tempo_is_right_to_a_hundredth_and_the_beat_to_a_few_milliseconds() {
        for (bpm, first, rate) in [(124.0, 0.35, 44_100), (120.0, 0.1, 48_000), (87.5, 1.2, 44_100), (92.0, 0.0, 48_000), (173.97, 0.4, 44_100), (140.0, 2.03, 96_000)] {
            let audio = kicks(bpm, first, 75.0, rate);
            let grid = analyze_mono(&audio, rate).grid;
            assert!((grid.bpm - bpm).abs() < 0.012, "{bpm}: {}", grid.bpm);
            let beat = 60.0 / bpm;
            let off = (grid.first / f64::from(rate) - first).rem_euclid(beat);
            assert!(off.min(beat - off) < 0.006, "{bpm}: the beat is {} ms off", 1_000.0 * off.min(beat - off));
        }
    }

    #[test]
    fn what_has_no_beat_is_left_alone() {
        let hum: Vec<f32> = (0..48_000 * 12).map(|n| 0.3 * (n as f32 * 0.02).sin()).collect();
        let grid = analyze_mono(&hum, 48_000).grid;
        assert!(grid.bpm.is_finite() && grid.first.is_finite() && grid.first >= 0.0);
        assert!(analyze_mono(&[], 48_000).grid.bpm > 0.0);
    }
}
