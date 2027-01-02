// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! ITU-R BS.1770-5 / EBU R128 loudness metering: K-weighting, momentary (400 ms),
//! short-term (3 s), gated integrated loudness, Loudness Range (EBU Tech 3342), true peak
//! (4× oversampled) and PLR.
//!
//! # K-weighting
//!
//! The two stages are derived from the analog prototype published in the ITU reference
//! implementation (and used by libebur128): a +4 dB high shelf at 1681.974450955533 Hz
//! (`G = 3.999843853973347 dB`, `Q = 0.7071752369554196`) followed by an RLB high-pass at
//! 38.13547087602444 Hz (`Q = 0.5003270373238773`), both bilinear-transformed with frequency
//! pre-warping `K = tan(pi f0 / fs)`. At 48 kHz the result reproduces the BS.1770-5 Annex 1
//! coefficient table to floating-point precision; other sample rates use the same prototype
//! (44.1–192 kHz are tested), which is the approach recommended by BS.1770 and libebur128.
//!
//! ```text
//! L_K = -0.691 + 10 log10( sum_i G_i * mean_square(K(x_i)) )     [LKFS / LUFS]
//! ```
//!
//! Channel weights default to 1.0; set 1.41 for surround channels (BS.1770 5.1 table).
//!
//! # Windows and gating
//!
//! The meter advances in 100 ms sub-blocks. Momentary loudness averages the last 4 sub-blocks
//! (400 ms); short-term the last 30 (3 s). Integrated loudness uses every 400 ms block
//! (75 % overlap) and applies the BS.1770 two-stage gate: absolute -70 LKFS, then relative
//! -10 LU below the absolute-gated mean. Loudness Range follows EBU Tech 3342: 3 s short-term
//! values at 100 ms steps, absolute gate -70 LUFS, relative gate -20 LU below the absolute-gated
//! mean, and the difference between the 95th and 10th percentiles (MATLAB reference indexing).
//! PLR = true peak (dBTP) - integrated loudness (LUFS).
//!
//! # True peak
//!
//! Each channel runs a 4× polyphase windowed-sinc interpolator ([`crate::dynamics::TruePeakDetector`])
//! and reports the maximum absolute interpolated value. Call [`LoudnessMeter::finish`] after the
//! last sample of a clip to flush the interpolation tail before reading the final true peak.

use crate::dynamics::TruePeakDetector;
use crate::filter::BiquadCoeffs;
use crate::math::{flush_f64, lin_to_db_f64, sanitize, Complex};

/// Absolute gate for integrated loudness (LKFS).
pub const ABSOLUTE_GATE_LUFS: f64 = -70.0;
/// Relative gate for integrated loudness (LU below the absolute-gated mean).
pub const RELATIVE_GATE_LU: f64 = -10.0;
/// Absolute gate for Loudness Range (LUFS).
pub const LRA_ABSOLUTE_GATE_LUFS: f64 = -70.0;
/// Relative gate for Loudness Range (LU below the absolute-gated short-term mean).
pub const LRA_RELATIVE_GATE_LU: f64 = -20.0;

/// Biquad coefficients for the two K-weighting stages.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KWeightingCoeffs {
    /// Stage 1: high-shelf pre-filter (head acoustic effect compensation).
    pub pre: BiquadCoeffs,
    /// Stage 2: RLB high-pass.
    pub rlb: BiquadCoeffs,
}

impl Default for KWeightingCoeffs {
    fn default() -> Self {
        Self::new(48_000.0)
    }
}

impl KWeightingCoeffs {
    /// Derive the K-weighting coefficients for any sample rate.
    pub fn new(sample_rate: f32) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate as f64 } else { 48_000.0 };
        // Stage 1: high shelf.
        let f0 = 1681.974_450_955_533_f64;
        let gain_db = 3.999_843_853_973_347_f64;
        let q = 0.707_175_236_955_419_6_f64;
        let k = (std::f64::consts::PI * f0 / fs).tan();
        let vh = 10.0f64.powf(gain_db / 20.0);
        let vb = vh.powf(0.499_666_774_154_541_6);
        let a0 = 1.0 + k / q + k * k;
        let pre = BiquadCoeffs {
            b0: (vh + vb * k / q + k * k) / a0,
            b1: 2.0 * (k * k - vh) / a0,
            b2: (vh - vb * k / q + k * k) / a0,
            a1: 2.0 * (k * k - 1.0) / a0,
            a2: (1.0 - k / q + k * k) / a0,
        };
        // Stage 2: RLB high-pass. The BS.1770 table keeps the numerator as [1, -2, 1]
        // (high-frequency gain a0 ≈ 1.004995 at 48 kHz); use the same convention at all rates.
        let f0 = 38.135_470_876_024_44_f64;
        let q = 0.500_327_037_323_877_3_f64;
        let k = (std::f64::consts::PI * f0 / fs).tan();
        let a0 = 1.0 + k / q + k * k;
        let rlb =
            BiquadCoeffs { b0: 1.0, b1: -2.0, b2: 1.0, a1: 2.0 * (k * k - 1.0) / a0, a2: (1.0 - k / q + k * k) / a0 };
        Self { pre, rlb }
    }

    /// Frequency response of the cascaded K-weighting filters at `freq_hz`.
    pub fn response(&self, sample_rate: f32, freq_hz: f32) -> Complex {
        self.pre.response(freq_hz, sample_rate).mul(self.rlb.response(freq_hz, sample_rate))
    }

    /// K-weighting gain in dB at `freq_hz`.
    pub fn gain_db(&self, sample_rate: f32, freq_hz: f32) -> f64 {
        self.response(sample_rate, freq_hz).magnitude_db()
    }
}

/// Stateful stereo/mono-capable K-weighting filter (two cascaded biquads, `f64` state).
#[derive(Clone, Copy, Debug)]
pub struct KWeightingFilter {
    coeffs: KWeightingCoeffs,
    pre_s1: f64,
    pre_s2: f64,
    rlb_s1: f64,
    rlb_s2: f64,
}

impl KWeightingFilter {
    pub fn new(sample_rate: f32) -> Self {
        Self { coeffs: KWeightingCoeffs::new(sample_rate), pre_s1: 0.0, pre_s2: 0.0, rlb_s1: 0.0, rlb_s2: 0.0 }
    }

    pub fn coeffs(&self) -> KWeightingCoeffs {
        self.coeffs
    }

    pub fn reset(&mut self) {
        self.pre_s1 = 0.0;
        self.pre_s2 = 0.0;
        self.rlb_s1 = 0.0;
        self.rlb_s2 = 0.0;
    }

    /// Process one sample (`f64` internals, `f32` boundary).
    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.process_f64(sanitize(x) as f64) as f32
    }

    /// Process one `f64` sample; used by the meter for accumulated precision.
    #[inline]
    pub fn process_f64(&mut self, x: f64) -> f64 {
        let x = if x.is_finite() { x } else { 0.0 };
        let p = &self.coeffs.pre;
        let y = p.b0 * x + self.pre_s1;
        self.pre_s1 = flush_f64(p.b1 * x - p.a1 * y + self.pre_s2);
        self.pre_s2 = flush_f64(p.b2 * x - p.a2 * y);
        let r = &self.coeffs.rlb;
        let z = r.b0 * y + self.rlb_s1;
        self.rlb_s1 = flush_f64(r.b1 * y - r.a1 * z + self.rlb_s2);
        self.rlb_s2 = flush_f64(r.b2 * y - r.a2 * z);
        flush_f64(z)
    }
}

/// Convert a channel-weighted mean-square sum to loudness in LUFS/LKFS.
#[inline]
pub fn lufs_from_power(power: f64) -> f64 {
    if power.is_finite() && power > 0.0 { -0.691 + 10.0 * power.log10() } else { f64::NEG_INFINITY }
}

/// BS.1770 two-stage gated integrated loudness from 400 ms block powers (channel-weighted
/// mean-square sums, 100 ms hop). Returns `-inf` when no block passes the absolute gate.
pub fn integrated_from_block_powers(block_powers: &[f64]) -> f64 {
    let mut abs_sum = 0.0f64;
    let mut abs_count = 0usize;
    for &p in block_powers {
        let l = lufs_from_power(p);
        if l.is_finite() && l > ABSOLUTE_GATE_LUFS {
            abs_sum += p;
            abs_count += 1;
        }
    }
    if abs_count == 0 {
        return f64::NEG_INFINITY;
    }
    let abs_mean = abs_sum / abs_count as f64;
    let rel_threshold = lufs_from_power(abs_mean) + RELATIVE_GATE_LU;
    let mut sum = 0.0f64;
    let mut count = 0usize;
    for &p in block_powers {
        let l = lufs_from_power(p);
        if l.is_finite() && l > ABSOLUTE_GATE_LUFS && l > rel_threshold {
            sum += p;
            count += 1;
        }
    }
    if count == 0 { f64::NEG_INFINITY } else { lufs_from_power(sum / count as f64) }
}

fn percentile_sorted(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return f64::NAN;
    }
    let n = sorted.len();
    // EBU Tech 3342 MATLAB reference: round((n-1)*p/100 + 1), 1-based.
    let idx = (((n - 1) as f64 * p / 100.0 + 1.0).round() as isize).clamp(1, n as isize) as usize - 1;
    sorted[idx]
}

/// Loudness Range (LRA) from short-term loudness values (3 s windows at >= 10 Hz).
/// Absolute gate -70 LUFS, relative gate -20 LU below the absolute-gated mean; returns the
/// 95th minus 10th percentile in LU (0 when fewer than two values remain).
pub fn loudness_range_from_short_term(short_term_lufs: &[f64]) -> f64 {
    let abs: Vec<f64> =
        short_term_lufs.iter().copied().filter(|v| v.is_finite() && *v >= LRA_ABSOLUTE_GATE_LUFS).collect();
    if abs.is_empty() {
        return 0.0;
    }
    let mean_power = abs.iter().map(|v| 10.0f64.powf(v / 10.0)).sum::<f64>() / abs.len() as f64;
    let rel_threshold = 10.0 * mean_power.log10() + LRA_RELATIVE_GATE_LU;
    let mut gated: Vec<f64> = abs.into_iter().filter(|v| *v >= rel_threshold).collect();
    if gated.len() < 2 {
        return 0.0;
    }
    gated.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    percentile_sorted(&gated, 95.0) - percentile_sorted(&gated, 10.0)
}

/// PLR (Peak-to-Loudness Ratio) in LU: true peak (dBTP) minus integrated loudness (LUFS).
/// Returns 0 when either value is not finite (silence / insufficient material).
pub fn plr(true_peak_dbtp: f32, integrated_lufs: f32) -> f32 {
    if true_peak_dbtp.is_finite() && integrated_lufs.is_finite() { true_peak_dbtp - integrated_lufs } else { 0.0 }
}

/// Snapshot of all meter readings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoudnessReading {
    pub momentary_lufs: f32,
    pub short_term_lufs: f32,
    pub integrated_lufs: f32,
    /// Loudness Range in LU.
    pub lra_lu: f32,
    pub true_peak_dbtp: f32,
    /// Peak-to-loudness ratio in LU.
    pub plr_lu: f32,
}

/// ITU-R BS.1770-5 / EBU R128 meter engine.
///
/// Feed frames with [`process_frame`](Self::process_frame), interleaved blocks with
/// [`process_interleaved`](Self::process_interleaved) or planar blocks with
/// [`process_planar`](Self::process_planar). Allocation is limited to growth of the 10 Hz
/// statistics vectors (one value per 100 ms) and happens only at block boundaries; there is no
/// allocation inside per-sample processing.
#[derive(Clone, Debug)]
pub struct LoudnessMeter {
    sample_rate: f32,
    channels: usize,
    weights: Vec<f64>,
    filters: Vec<KWeightingFilter>,
    true_peak: Vec<TruePeakDetector>,
    block_len: usize,
    sub_pos: usize,
    sub_acc: f64,
    sub_powers: Vec<f64>,
    integrated_powers: Vec<f64>,
    short_term_values: Vec<f64>,
    integrated_cache: f64,
    lra_cache: f64,
    integrated_dirty: bool,
    lra_dirty: bool,
    samples_seen: u64,
}

impl LoudnessMeter {
    /// Create a meter for `channels` channels (clamped to 1..=16), all weights 1.0.
    pub fn new(sample_rate: f32, channels: usize) -> Self {
        let fs = if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 };
        let ch = channels.clamp(1, 16);
        let block_len = ((fs as f64 * 0.1).round() as usize).max(1);
        Self {
            sample_rate: fs,
            channels: ch,
            weights: vec![1.0; ch],
            filters: vec![KWeightingFilter::new(fs); ch],
            true_peak: vec![TruePeakDetector::new(); ch],
            block_len,
            sub_pos: 0,
            sub_acc: 0.0,
            sub_powers: Vec::new(),
            integrated_powers: Vec::new(),
            short_term_values: Vec::new(),
            integrated_cache: f64::NEG_INFINITY,
            lra_cache: 0.0,
            integrated_dirty: true,
            lra_dirty: true,
            samples_seen: 0,
        }
    }

    /// Build a meter with explicit channel weights (weights.len() = channels).
    pub fn with_weights(sample_rate: f32, weights: &[f32]) -> Self {
        let mut m = Self::new(sample_rate, weights.len());
        for (i, &w) in weights.iter().enumerate() {
            m.weights[i] = if w.is_finite() { w.max(0.0) as f64 } else { 1.0 };
        }
        m
    }

    /// BS.1770 5.1 channel weights for channel order L, R, C, LFE, Ls, Rs.
    /// (LFE is excluded; use 0.0 for the LFE channel.)
    pub fn surround_weights_5_1() -> [f32; 6] {
        [1.0, 1.0, 1.0, 0.0, 1.41, 1.41]
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    pub fn set_weight(&mut self, channel: usize, weight: f32) {
        if channel < self.channels && weight.is_finite() {
            self.weights[channel] = weight.max(0.0) as f64;
            self.integrated_dirty = true;
            self.lra_dirty = true;
        }
    }

    pub fn block_len_samples(&self) -> usize {
        self.block_len
    }

    pub fn samples_seen(&self) -> u64 {
        self.samples_seen
    }

    fn complete_sub_block(&mut self) {
        let power = self.sub_acc / self.block_len as f64;
        self.sub_acc = 0.0;
        self.sub_powers.push(power);
        let k = self.sub_powers.len();
        if k >= 4 {
            let block = self.sub_powers[k - 4..k].iter().sum::<f64>() / 4.0;
            self.integrated_powers.push(block);
            self.integrated_dirty = true;
        }
        if k >= 30 {
            let st_power = self.sub_powers[k - 30..k].iter().sum::<f64>() / 30.0;
            self.short_term_values.push(lufs_from_power(st_power));
            self.lra_dirty = true;
        }
    }

    /// Process one frame (one sample per channel). Missing channel values are treated as zero.
    #[inline]
    pub fn process_frame(&mut self, frame: &[f32]) {
        let mut weighted_power = 0.0f64;
        for c in 0..self.channels {
            let x = frame.get(c).copied().unwrap_or(0.0);
            let x = sanitize(x);
            self.true_peak[c].process(x);
            let y = self.filters[c].process_f64(x as f64);
            weighted_power += self.weights[c] * y * y;
        }
        self.sub_acc += weighted_power;
        self.sub_pos += 1;
        self.samples_seen = self.samples_seen.wrapping_add(1);
        if self.sub_pos >= self.block_len {
            self.sub_pos = 0;
            self.complete_sub_block();
        }
    }

    /// Process interleaved samples (length should be a multiple of the channel count; a partial
    /// final frame is ignored).
    pub fn process_interleaved(&mut self, interleaved: &[f32]) {
        let ch = self.channels;
        for frame in interleaved.chunks_exact(ch) {
            self.process_frame(frame);
        }
    }

    /// Process planar channel buffers. All channels run for the length of the longest slice;
    /// channels that end early contribute silence.
    pub fn process_planar(&mut self, channel_data: &[&[f32]]) {
        let len = channel_data.iter().map(|c| c.len()).max().unwrap_or(0);
        let mut frame = [0.0f32; 16];
        let ch = self.channels.min(16);
        for i in 0..len {
            for (c, slot) in frame.iter_mut().enumerate().take(ch) {
                *slot = channel_data.get(c).and_then(|d| d.get(i)).copied().unwrap_or(0.0);
            }
            self.process_frame(&frame[..ch]);
        }
    }

    /// Process mono samples through channel 0 of a mono meter (convenience).
    pub fn process_mono(&mut self, samples: &[f32]) {
        for &x in samples {
            self.process_frame(&[x]);
        }
    }

    /// Flush the true-peak interpolation tail (call once after the final sample of a clip).
    pub fn finish(&mut self) {
        for tp in &mut self.true_peak {
            tp.finish();
        }
    }

    /// Momentary loudness (400 ms window) in LUFS; `-inf` until 400 ms are available.
    pub fn momentary_lufs(&self) -> f32 {
        let k = self.sub_powers.len();
        if k < 4 {
            return f32::NEG_INFINITY;
        }
        let power = self.sub_powers[k - 4..k].iter().sum::<f64>() / 4.0;
        lufs_from_power(power) as f32
    }

    /// Short-term loudness (3 s window) in LUFS; `-inf` until 3 s are available.
    pub fn short_term_lufs(&self) -> f32 {
        let k = self.sub_powers.len();
        if k < 30 {
            return f32::NEG_INFINITY;
        }
        let power = self.sub_powers[k - 30..k].iter().sum::<f64>() / 30.0;
        lufs_from_power(power) as f32
    }

    /// Gated integrated loudness in LUFS; `-inf` when no block passes the gates.
    pub fn integrated_lufs(&mut self) -> f32 {
        if self.integrated_dirty {
            self.integrated_cache = integrated_from_block_powers(&self.integrated_powers);
            self.integrated_dirty = false;
        }
        self.integrated_cache as f32
    }

    /// Non-mutating access to the current integrated value (recomputes if dirty).
    pub fn current_integrated_lufs(&self) -> f32 {
        integrated_from_block_powers(&self.integrated_powers) as f32
    }

    /// Non-mutating LRA computation (recomputes from the short-term history each call).
    pub fn current_loudness_range(&self) -> f32 {
        loudness_range_from_short_term(&self.short_term_values) as f32
    }

    /// Non-mutating PLR computation (`true_peak_db - current integrated`).
    pub fn current_plr(&self) -> f32 {
        plr(self.true_peak_db(), self.current_integrated_lufs())
    }

    /// Loudness Range (LRA) in LU from the short-term distribution (EBU Tech 3342).
    pub fn loudness_range(&mut self) -> f32 {
        if self.lra_dirty {
            self.lra_cache = loudness_range_from_short_term(&self.short_term_values);
            self.lra_dirty = false;
        }
        self.lra_cache as f32
    }

    /// True peak in dBTP (max across channels, 4× oversampled). Call [`finish`](Self::finish)
    /// before reading the final value of a finite clip.
    pub fn true_peak_db(&self) -> f32 {
        let mut peak = 0.0f32;
        for tp in &self.true_peak {
            peak = peak.max(tp.peak());
        }
        if peak <= 0.0 { f32::NEG_INFINITY } else { 20.0 * peak.log10() }
    }

    /// True peak in linear amplitude.
    pub fn true_peak_linear(&self) -> f32 {
        self.true_peak.iter().fold(0.0f32, |m, tp| m.max(tp.peak()))
    }

    /// PLR = true peak (dBTP) - integrated loudness (LUFS); 0 when either is unavailable.
    pub fn plr(&mut self) -> f32 {
        plr(self.true_peak_db(), self.integrated_lufs())
    }

    /// Snapshot of all readings.
    pub fn reading(&mut self) -> LoudnessReading {
        let momentary = self.momentary_lufs();
        let short_term = self.short_term_lufs();
        let integrated = self.integrated_lufs();
        let lra = self.loudness_range();
        let tp = self.true_peak_db();
        LoudnessReading {
            momentary_lufs: momentary,
            short_term_lufs: short_term,
            integrated_lufs: integrated,
            lra_lu: lra,
            true_peak_dbtp: tp,
            plr_lu: plr(tp, integrated),
        }
    }

    /// Clear all audio state, statistics and true peak.
    pub fn reset(&mut self) {
        for f in &mut self.filters {
            f.reset();
        }
        for tp in &mut self.true_peak {
            tp.reset();
        }
        self.sub_pos = 0;
        self.sub_acc = 0.0;
        self.sub_powers.clear();
        self.integrated_powers.clear();
        self.short_term_values.clear();
        self.integrated_cache = f64::NEG_INFINITY;
        self.lra_cache = 0.0;
        self.integrated_dirty = true;
        self.lra_dirty = true;
        self.samples_seen = 0;
    }

    /// Number of completed 400 ms blocks (100 ms hop) used for integrated loudness.
    pub fn integrated_block_count(&self) -> usize {
        self.integrated_powers.len()
    }

    /// Number of completed 3 s short-term values.
    pub fn short_term_count(&self) -> usize {
        self.short_term_values.len()
    }
}

/// EBU Tech 3341-style tone generator helper used by tests and calibration tools:
/// returns the expected loudness of a sine tone of amplitude `peak_amp` applied to `channels`
/// channels with K-weighting gain `k_gain_db` at the tone frequency. Useful for checks.
pub fn expected_tone_lufs(peak_amp: f32, channels: usize, k_gain_db: f64) -> f32 {
    if channels == 0 || peak_amp <= 0.0 {
        return f32::NEG_INFINITY;
    }
    let a = peak_amp as f64;
    let power = channels as f64 * 0.5 * a * a * 10.0f64.powf(k_gain_db / 10.0);
    lufs_from_power(power) as f32
}

/// Convert LUFS to linear power (inverse of [`lufs_from_power`]).
#[inline]
pub fn power_from_lufs(lufs: f64) -> f64 {
    if lufs.is_finite() { 10.0f64.powf((lufs + 0.691) / 10.0) } else { 0.0 }
}

/// Channel-weight helper for BS.1770 surround meters (see [`LoudnessMeter::surround_weights_5_1`]).
pub fn channel_gain_to_db(gain: f32) -> f32 {
    if gain.is_finite() && gain > 0.0 { (10.0 * gain.log10()) as f32 } else { f32::NEG_INFINITY }
}

/// Gain in dB of the K-weighting at `freq_hz` for a sample rate (convenience wrapper).
pub fn k_weighting_gain_db(sample_rate: f32, freq_hz: f32) -> f64 {
    KWeightingCoeffs::new(sample_rate).gain_db(sample_rate, freq_hz)
}

/// Decibel value of a linear RMS level (helper for meters).
pub fn rms_to_db(rms: f32) -> f32 {
    if rms.is_finite() && rms > 0.0 { lin_to_db_f64(rms as f64) as f32 } else { f32::NEG_INFINITY }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::db_to_lin;
    use std::f32::consts::TAU;

    fn stereo_tone(
        freq: f32,
        peek_amp: f32,
        fs: f32,
        seconds: f32,
        apply_left: bool,
        apply_right: bool,
    ) -> Vec<[f32; 2]> {
        let n = (fs * seconds) as usize;
        (0..n)
            .map(|i| {
                let x = peek_amp * (TAU * freq * i as f32 / fs).sin();
                [if apply_left { x } else { 0.0 }, if apply_right { x } else { 0.0 }]
            })
            .collect()
    }

    fn feed(meter: &mut LoudnessMeter, frames: &[[f32; 2]]) {
        for f in frames {
            meter.process_frame(f);
        }
    }

    #[test]
    fn k_weighting_matches_itu_48khz_table() {
        let c = KWeightingCoeffs::new(48_000.0);
        // BS.1770-5 Annex 1, Table 1 (48 kHz).
        assert!((c.pre.b0 - 1.535_124_859_586_97).abs() < 1e-11);
        assert!((c.pre.b1 - -2.691_696_189_406_38).abs() < 1e-11);
        assert!((c.pre.b2 - 1.198_392_810_852_85).abs() < 1e-11);
        assert!((c.pre.a1 - -1.690_659_293_182_41).abs() < 1e-11);
        assert!((c.pre.a2 - 0.732_480_774_215_85).abs() < 1e-11);
        assert_eq!(c.rlb.b0, 1.0);
        assert_eq!(c.rlb.b1, -2.0);
        assert_eq!(c.rlb.b2, 1.0);
        assert!((c.rlb.a1 - -1.990_047_454_833_98).abs() < 1e-11);
        assert!((c.rlb.a2 - 0.990_072_250_366_21).abs() < 1e-11);
    }

    #[test]
    fn k_weighting_derivation_44k1_to_192k() {
        // Standard reference behavior: +0.691 dB at 997 Hz (48 kHz), +4 dB shelf at HF,
        // strong low-frequency roll-off. All rates must have finite, stable coefficients.
        for fs in [44_100.0f32, 48_000.0, 88_200.0, 96_000.0, 192_000.0] {
            let c = KWeightingCoeffs::new(fs);
            assert!(c.pre.is_stable(), "pre unstable at {fs}");
            assert!(c.rlb.is_stable(), "rlb unstable at {fs}");
            let at_997 = c.gain_db(fs, 997.0);
            assert!((at_997 - 0.691).abs() < 0.05, "997 Hz gain at {fs}: {at_997}");
            let at_1k = c.gain_db(fs, 1000.0);
            assert!((at_1k - 0.698).abs() < 0.06, "1 kHz gain at {fs}: {at_1k}");
            let at_20 = c.gain_db(fs, 20.0);
            assert!(at_20 < -10.0 && at_20 > -16.0, "20 Hz gain at {fs}: {at_20}");
            let at_10k = c.gain_db(fs, 10_000.0);
            assert!((at_10k - 4.04).abs() < 0.15, "10 kHz gain at {fs}: {at_10k}");
            let at_0 = c.gain_db(fs, 0.0);
            assert!(at_0 < -120.0, "DC gain at {fs}: {at_0}");
            // 997 Hz is -3.01 LKFS for a 0 dBFS mono sine (BS.1770 note).
            let mono = expected_tone_lufs(1.0, 1, at_997);
            assert!((mono + 3.01).abs() < 0.05, "mono 0 dBFS 997 at {fs}: {mono}");
            // Stereo -20 dBFS 997 Hz -> -20 LUFS.
            let stereo = expected_tone_lufs(db_to_lin(-20.0), 2, at_997);
            assert!((stereo + 20.0).abs() < 0.06, "stereo -20 dBFS 997 at {fs}: {stereo}");
        }
        // 48 kHz exact: 997 Hz stereo -20 dBFS is -20.0 LUFS.
        let g = k_weighting_gain_db(48_000.0, 997.0);
        assert!((expected_tone_lufs(db_to_lin(-20.0), 2, g) + 20.0).abs() < 0.01);
        // Default coefficients are 48 kHz.
        assert_eq!(KWeightingCoeffs::default(), KWeightingCoeffs::new(48_000.0));
    }

    #[test]
    fn k_weighting_filter_matches_response() {
        let fs = 48_000.0f32;
        let c = KWeightingCoeffs::new(fs);
        for freq in [20.0f32, 100.0, 997.0, 2000.0, 10_000.0] {
            let expected = c.response(fs, freq).magnitude() as f32;
            let mut filter = KWeightingFilter::new(fs);
            let n = 48_000;
            let mut peak = 0.0f32;
            for i in 0..n {
                let x = (TAU * freq * i as f32 / fs).sin();
                let y = filter.process(x);
                assert!(y.is_finite());
                if i > n - 9600 {
                    peak = peak.max(y.abs());
                }
            }
            assert!((peak - expected).abs() < 0.02 * expected + 0.002, "freq {freq}: {peak} vs {expected}");
        }
        let mut f = KWeightingFilter::new(fs);
        f.process(1.0);
        f.reset();
        assert_eq!(f.process(0.0), 0.0);
    }

    #[test]
    fn stereo_997hz_minus20_is_minus20_lufs() {
        let fs = 48_000.0f32;
        let mut meter = LoudnessMeter::new(fs, 2);
        let frames = stereo_tone(997.0, db_to_lin(-20.0), fs, 5.0, true, true);
        feed(&mut meter, &frames);
        meter.finish();
        let reading = meter.reading();
        assert!((reading.momentary_lufs + 20.0).abs() < 0.05, "momentary {}", reading.momentary_lufs);
        assert!((reading.short_term_lufs + 20.0).abs() < 0.05, "short-term {}", reading.short_term_lufs);
        assert!((reading.integrated_lufs + 20.0).abs() < 0.05, "integrated {}", reading.integrated_lufs);
        assert!((reading.true_peak_dbtp + 20.0).abs() < 0.15, "true peak {}", reading.true_peak_dbtp);
        assert!(reading.plr_lu.abs() < 0.2, "PLR {}", reading.plr_lu);
        assert!(reading.lra_lu < 0.2, "steady tone LRA {}", reading.lra_lu);
        // The raw expected relation: K-weighting gain at 997 Hz is +0.691 dB.
        assert!((k_weighting_gain_db(fs, 997.0) - 0.691).abs() < 0.005);

        // Mono 0 dBFS 997 Hz = -3.01 LKFS.
        let mut mono = LoudnessMeter::new(fs, 1);
        let frames = stereo_tone(997.0, 1.0, fs, 4.0, true, false);
        for f in &frames {
            mono.process_frame(&f[..1]);
        }
        mono.finish();
        assert!((mono.integrated_lufs() + 3.01).abs() < 0.05, "mono 0 dBFS {}", mono.integrated_lufs());
        assert!((mono.true_peak_db()).abs() < 0.15, "mono true peak {}", mono.true_peak_db());

        // Stereo 1 kHz -23 dBFS = -23.0 LUFS (EBU Tech 3341 case 1).
        let mut ebu = LoudnessMeter::new(fs, 2);
        let frames = stereo_tone(1000.0, db_to_lin(-23.0), fs, 20.0, true, true);
        feed(&mut ebu, &frames);
        assert!((ebu.integrated_lufs() + 23.0).abs() < 0.1, "EBU 3341 case 1: {}", ebu.integrated_lufs());
        // One channel only at -23 dBFS -> -26.0 LUFS (case 2).
        let mut left_only = LoudnessMeter::new(fs, 2);
        let frames = stereo_tone(1000.0, db_to_lin(-23.0), fs, 20.0, true, false);
        feed(&mut left_only, &frames);
        assert!((left_only.integrated_lufs() + 26.0).abs() < 0.1, "EBU 3341 case 2: {}", left_only.integrated_lufs());
        // -36 dBFS stereo -> -36.0 LUFS (case 3).
        let mut quiet = LoudnessMeter::new(fs, 2);
        let frames = stereo_tone(1000.0, db_to_lin(-36.0), fs, 20.0, true, true);
        feed(&mut quiet, &frames);
        assert!((quiet.integrated_lufs() + 36.0).abs() < 0.1, "EBU 3341 case 3: {}", quiet.integrated_lufs());
    }

    #[test]
    fn momentary_short_term_and_integrated_gating() {
        let fs = 48_000.0f32;
        // 10 s at -20 dBFS, then 10 s at -40 dBFS: the -40 dB blocks are gated out
        // (below -10 LU relative to the ungated loudness), so integrated = -20 LUFS.
        let mut meter = LoudnessMeter::new(fs, 2);
        let loud = stereo_tone(997.0, db_to_lin(-20.0), fs, 10.0, true, true);
        let quiet = stereo_tone(997.0, db_to_lin(-40.0), fs, 10.0, true, true);
        feed(&mut meter, &loud);
        let m1 = meter.momentary_lufs();
        assert!((m1 + 20.0).abs() < 0.05, "loud momentary {m1}");
        feed(&mut meter, &quiet);
        let m2 = meter.momentary_lufs();
        assert!((m2 + 40.0).abs() < 0.05, "quiet momentary {m2}");
        let integrated = meter.integrated_lufs();
        assert!((integrated + 20.0).abs() < 0.1, "gated integrated {integrated}");
        // Short-term after the quiet section is a blend of the last 3 s (all quiet) -> -40.
        let st = meter.short_term_lufs();
        assert!((st + 40.0).abs() < 0.1, "quiet short-term {st}");
        // Short-term right after 3 s of loud tone.
        let mut st_meter = LoudnessMeter::new(fs, 2);
        feed(&mut st_meter, &loud[..(fs as usize * 3)]);
        assert!((st_meter.short_term_lufs() + 20.0).abs() < 0.05);
        assert_eq!(st_meter.short_term_count(), 1);
        // Below the absolute gate: integrated = -inf, momentary still reads the level.
        let mut below = LoudnessMeter::new(fs, 2);
        let frames = stereo_tone(997.0, db_to_lin(-75.0), fs, 4.0, true, true);
        feed(&mut below, &frames);
        assert!(
            below.integrated_lufs().is_infinite() && below.integrated_lufs() < 0.0,
            "abs gate {}",
            below.integrated_lufs()
        );
        assert!((below.momentary_lufs() + 75.0).abs() < 0.1);
        // Silence: -inf momentary/integrated, 0 LRA, 0 PLR.
        let mut silent = LoudnessMeter::new(44_100.0, 2);
        for _ in 0..44_100 {
            silent.process_frame(&[0.0, 0.0]);
        }
        assert_eq!(silent.momentary_lufs(), f32::NEG_INFINITY);
        assert_eq!(silent.integrated_lufs(), f32::NEG_INFINITY);
        assert_eq!(silent.loudness_range(), 0.0);
        assert_eq!(silent.true_peak_db(), f32::NEG_INFINITY);
        assert_eq!(silent.plr(), 0.0);
    }

    #[test]
    fn loudness_range_ebu3342_case1() {
        let fs = 48_000.0f32;
        let mut meter = LoudnessMeter::new(fs, 2);
        // Test 1: 20 s at -20 dBFS + 20 s at -30 dBFS stereo 1 kHz -> LRA = 10 ± 1 LU.
        let loud = stereo_tone(1000.0, db_to_lin(-20.0), fs, 20.0, true, true);
        let quieter = stereo_tone(1000.0, db_to_lin(-30.0), fs, 20.0, true, true);
        feed(&mut meter, &loud);
        feed(&mut meter, &quieter);
        let lra = meter.loudness_range();
        assert!((lra - 10.0).abs() <= 1.0, "LRA {lra} (expected 10 ± 1)");
        assert!(meter.short_term_count() >= 300);
        // Direct EBU 3342 test cases with synthetic short-term distributions.
        let st_a: Vec<f64> = std::iter::repeat(-20.0).take(100).chain(std::iter::repeat(-30.0).take(100)).collect();
        assert!((loudness_range_from_short_term(&st_a) - 10.0).abs() < 0.01);
        let st_b: Vec<f64> = std::iter::repeat(-20.0).take(100).chain(std::iter::repeat(-15.0).take(100)).collect();
        assert!((loudness_range_from_short_term(&st_b) - 5.0).abs() < 0.01);
        let st_c: Vec<f64> = std::iter::repeat(-40.0).take(100).chain(std::iter::repeat(-20.0).take(100)).collect();
        assert!((loudness_range_from_short_term(&st_c) - 20.0).abs() < 0.01);
        // Relative gate -20 LU removes very low passages.
        let st_d: Vec<f64> = std::iter::repeat(-20.0).take(100).chain(std::iter::repeat(-50.0).take(100)).collect();
        assert!(
            loudness_range_from_short_term(&st_d).abs() < 0.01,
            "relative gate: {}",
            loudness_range_from_short_term(&st_d)
        );
        // Absolute gate removes silence below -70 LUFS.
        let st_e: Vec<f64> =
            std::iter::repeat(-20.0).take(100).chain(std::iter::repeat(f64::NEG_INFINITY).take(50)).collect();
        assert!(loudness_range_from_short_term(&st_e).abs() < 0.01);
        // Edge cases.
        assert_eq!(loudness_range_from_short_term(&[]), 0.0);
        assert_eq!(loudness_range_from_short_term(&[-20.0]), 0.0);
        assert_eq!(loudness_range_from_short_term(&[-80.0, -90.0]), 0.0);
    }

    #[test]
    fn integrated_gating_function_edges() {
        // Pure helper: 400 ms block powers. Two blocks at -20 dBFS-equivalent and one far below.
        let p = |lufs: f64| 10.0f64.powf((lufs + 0.691) / 10.0);
        let blocks = [p(-20.0), p(-20.0), p(-60.0)];
        assert!((integrated_from_block_powers(&blocks) + 20.0).abs() < 1e-6);
        // Relative gate: -20 and -35: ungated mean ≈ -22.4, relative threshold ≈ -32.4,
        // so the -35 blocks are excluded.
        let blocks = [p(-20.0), p(-35.0)];
        let got = integrated_from_block_powers(&blocks);
        let ungated = lufs_from_power((p(-20.0) + p(-35.0)) / 2.0);
        assert!((got + 20.0).abs() < 0.01, "got {got}, ungated {ungated}");
        // Absolute gate: all blocks below -70 -> -inf.
        assert!(integrated_from_block_powers(&[p(-71.0), p(-80.0)]).is_infinite());
        assert!(integrated_from_block_powers(&[]).is_infinite());
        assert_eq!(lufs_from_power(0.0), f64::NEG_INFINITY);
        assert!((power_from_lufs(-20.0) - p(-20.0)).abs() < 1e-15);
        assert!((lufs_from_power(power_from_lufs(-23.0)) + 23.0).abs() < 1e-12);
    }

    #[test]
    fn plr_and_true_peak_relations() {
        // Stereo tone at -20 dBFS per channel: -20 LUFS and -20 dBTP -> PLR 0.
        let fs = 48_000.0f32;
        let mut meter = LoudnessMeter::new(fs, 2);
        let frames = stereo_tone(997.0, db_to_lin(-20.0), fs, 4.0, true, true);
        feed(&mut meter, &frames);
        meter.finish();
        let tp = meter.true_peak_db();
        let il = meter.integrated_lufs();
        assert!((tp + 20.0).abs() < 0.15, "TP {tp}");
        assert!((il + 20.0).abs() < 0.05, "IL {il}");
        assert!((meter.plr() - (tp - il)).abs() < 1e-4);
        assert!(meter.plr().abs() < 0.25);
        // Single-channel tone at -20 dBFS: loudness -23.01, TP -20 -> PLR ≈ +3.01.
        let mut mono = LoudnessMeter::new(fs, 1);
        for f in &frames {
            mono.process_frame(&[f[0]]);
        }
        mono.finish();
        let mono_plr = mono.plr();
        assert!((mono_plr - 3.01).abs() < 0.2, "mono PLR {mono_plr}");
        assert!((plr(0.0, -20.0) - 20.0).abs() < 1e-6);
        assert_eq!(plr(f32::NEG_INFINITY, -20.0), 0.0);
        assert_eq!(plr(0.0, f32::NEG_INFINITY), 0.0);
        assert_eq!(plr(f32::NAN, -20.0), 0.0);
        // A full-scale 0 dBFS sine has true peak around 0 dBTP.
        let mut fs_meter = LoudnessMeter::new(fs, 1);
        for i in 0..48_000 {
            fs_meter.process_frame(&[(TAU * 997.0 * i as f32 / fs).sin()]);
        }
        fs_meter.finish();
        assert!(fs_meter.true_peak_db().abs() < 0.15, "0 dBFS 997 TP {}", fs_meter.true_peak_db());
        // A 45°-phase fs/4 sine: sample peak 0.7071, true peak 1.0 (0 dBTP).
        let mut isp = LoudnessMeter::new(fs, 1);
        for i in 0..4800 {
            let x = (TAU * (fs * 0.25) * i as f32 / fs + std::f32::consts::FRAC_PI_4).sin();
            isp.process_frame(&[x]);
        }
        isp.finish();
        assert!((isp.true_peak_db()).abs() < 0.3, "inter-sample peak TP {}", isp.true_peak_db());
    }

    #[test]
    fn channels_weights_planar_interleaved_and_reset() {
        let fs = 44_100.0f32;
        let n = (fs * 4.0) as usize;
        let left: Vec<f32> = (0..n).map(|i| 0.25 * (TAU * 1000.0 * i as f32 / fs).sin()).collect();
        let right: Vec<f32> = left.iter().map(|x| -0.5 * x).collect();
        // Planar vs interleaved give the same readings.
        let mut planar = LoudnessMeter::new(fs, 2);
        planar.process_planar(&[&left, &right]);
        planar.finish();
        let mut inter = LoudnessMeter::new(fs, 2);
        let mut interleaved = Vec::with_capacity(n * 2);
        for i in 0..n {
            interleaved.push(left[i]);
            interleaved.push(right[i]);
        }
        inter.process_interleaved(&interleaved);
        inter.finish();
        assert!((planar.integrated_lufs() - inter.integrated_lufs()).abs() < 1e-4);
        assert!((planar.momentary_lufs() - inter.momentary_lufs()).abs() < 1e-4);
        assert!((planar.true_peak_db() - inter.true_peak_db()).abs() < 1e-4);
        // Mono feed = channel 0 only; right is -6 dB, so stereo power increases by 6.02 dB
        // relative to left alone.
        let mut mono = LoudnessMeter::new(fs, 1);
        mono.process_mono(&left);
        mono.finish();
        let diff = inter.integrated_lufs() - mono.integrated_lufs();
        // Left power + (-0.5)^2 * left power = 1.25 * left power -> +0.97 dB.
        assert!((diff - 10.0 * 1.25f32.log10()).abs() < 0.1, "stereo vs mono {diff}");
        // Weights: setting right weight 0 gives mono left loudness.
        let mut weighted = LoudnessMeter::with_weights(fs, &[1.0, 0.0]);
        weighted.set_weight(1, 0.0);
        weighted.process_planar(&[&left, &right]);
        weighted.finish();
        assert!((weighted.integrated_lufs() - mono.integrated_lufs()).abs() < 0.05);
        // Surround weights default table.
        let w = LoudnessMeter::surround_weights_5_1();
        assert_eq!(w[0], 1.0);
        assert_eq!(w[3], 0.0);
        assert!((w[4] - 1.41).abs() < 1e-6);
        // No-LFE 5.1 meter: LFE weight 0.
        let mut surround = LoudnessMeter::with_weights(fs, &w);
        let lfe: Vec<f32> = (0..n).map(|i| 0.5 * (TAU * 60.0 * i as f32 / fs).sin()).collect();
        surround.process_planar(&[&left, &left, &left, &lfe, &left, &left]);
        surround.finish();
        let mut no_lfe = LoudnessMeter::with_weights(fs, &[1.0, 1.0, 1.0, 0.0, 1.41, 1.41]);
        no_lfe.process_planar(&[&left, &left, &left, &[], &left, &left]);
        no_lfe.finish();
        assert!((surround.integrated_lufs() - no_lfe.integrated_lufs()).abs() < 0.2);
        // Reset clears everything.
        inter.reset();
        assert_eq!(inter.integrated_lufs(), f32::NEG_INFINITY);
        assert_eq!(inter.momentary_lufs(), f32::NEG_INFINITY);
        assert_eq!(inter.true_peak_db(), f32::NEG_INFINITY);
        assert_eq!(inter.samples_seen(), 0);
        assert_eq!(inter.integrated_block_count(), 0);
        assert_eq!(inter.short_term_count(), 0);
        inter.process_frame(&[0.0, 0.0]);
        assert_eq!(inter.integrated_lufs(), f32::NEG_INFINITY);
        assert!(inter.momentary_lufs().is_infinite());
        // Non-finite inputs never poison the meter.
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            inter.process_frame(&[bad, bad]);
        }
        assert!(inter.current_integrated_lufs().is_finite() || inter.current_integrated_lufs().is_infinite());
        inter.process_frame(&[0.5, 0.25]);
        inter.finish();
        assert!(inter.true_peak_db().is_finite());
    }

    #[test]
    fn meter_handles_all_standard_sample_rates() {
        for fs in [44_100.0f32, 48_000.0, 88_200.0, 96_000.0, 192_000.0] {
            let mut meter = LoudnessMeter::new(fs, 2);
            let frames = stereo_tone(997.0, db_to_lin(-20.0), fs, 2.0, true, true);
            feed(&mut meter, &frames);
            meter.finish();
            let reading = meter.reading();
            assert!((reading.integrated_lufs + 20.0).abs() < 0.12, "fs {fs}: integrated {}", reading.integrated_lufs);
            assert!((reading.momentary_lufs + 20.0).abs() < 0.12, "fs {fs}: momentary {}", reading.momentary_lufs);
            assert!((reading.true_peak_dbtp + 20.0).abs() < 0.2, "fs {fs}: TP {}", reading.true_peak_dbtp);
            assert_eq!(meter.block_len_samples(), (fs * 0.1).round() as usize);
            assert_eq!(meter.channels(), 2);
            assert_eq!(meter.sample_rate(), fs);
            let _ = reading.lra_lu;
            let _ = reading.plr_lu;
            let _ = meter.integrated_block_count();
            let _ = meter.short_term_count();
            let _ = meter.true_peak_linear();
        }
        // Non-standard rate still works safely.
        let mut odd = LoudnessMeter::new(32_000.0, 1);
        for i in 0..16_000 {
            odd.process_frame(&[(TAU * 1000.0 * i as f32 / 32_000.0).sin() * 0.1]);
        }
        odd.finish();
        assert!(odd.integrated_lufs().is_finite());
    }

    #[test]
    fn small_buffers_and_partial_blocks() {
        let fs = 48_000.0f32;
        let mut meter = LoudnessMeter::new(fs, 2);
        // 1-sample frames for 1 s.
        for i in 0..48_000 {
            let x = 0.2 * (TAU * 997.0 * i as f32 / fs).sin();
            meter.process_frame(&[x, x]);
        }
        assert_eq!(meter.integrated_block_count(), 7); // blocks at 0.4,0.5,...,1.0 s
        assert!(meter.momentary_lufs().is_finite());
        assert_eq!(meter.short_term_lufs(), f32::NEG_INFINITY);
        // Missing channel treated as silence; empty frame safe.
        let mut m = LoudnessMeter::new(fs, 2);
        m.process_frame(&[]);
        m.process_frame(&[0.5]);
        m.process_interleaved(&[0.1, 0.2, 0.3]); // trailing partial frame ignored
        assert_eq!(m.samples_seen(), 3);
        // Block boundary: 400 ms exactly -> one 400 ms block.
        let mut b = LoudnessMeter::new(fs, 1);
        for _ in 0..19_200 {
            b.process_frame(&[0.5]);
        }
        assert_eq!(b.integrated_block_count(), 1);
        assert!(b.momentary_lufs().is_finite());
        // 3 s exactly -> one short-term value.
        for _ in 0..(30 * 4800 - 19_200) {
            b.process_frame(&[0.5]);
        }
        assert_eq!(b.short_term_count(), 1);
        assert!(b.short_term_lufs().is_finite());
        assert!(b.loudness_range() == 0.0);
        let _ = rms_to_db(0.5);
        let _ = channel_gain_to_db(1.41);
    }

    #[test]
    fn tone_at_1khz_and_low_frequency_k_weighting() {
        let fs = 48_000.0f32;
        // 100 Hz stereo -20 dBFS: K-weighting ≈ -1.13 dB -> about -21.1 LUFS.
        let mut low = LoudnessMeter::new(fs, 2);
        let frames = stereo_tone(100.0, db_to_lin(-20.0), fs, 4.0, true, true);
        feed(&mut low, &frames);
        let expected = expected_tone_lufs(db_to_lin(-20.0), 2, k_weighting_gain_db(fs, 100.0));
        assert!((low.integrated_lufs() - expected).abs() < 0.1, "100 Hz: {} vs {expected}", low.integrated_lufs());
        // 2 kHz stereo -20 dBFS: +3.07 dB K-weighting.
        let mut mid = LoudnessMeter::new(fs, 2);
        let frames = stereo_tone(2000.0, db_to_lin(-20.0), fs, 4.0, true, true);
        feed(&mut mid, &frames);
        let expected = expected_tone_lufs(db_to_lin(-20.0), 2, k_weighting_gain_db(fs, 2000.0));
        assert!((mid.integrated_lufs() - expected).abs() < 0.1, "2 kHz: {} vs {expected}", mid.integrated_lufs());
    }
}
