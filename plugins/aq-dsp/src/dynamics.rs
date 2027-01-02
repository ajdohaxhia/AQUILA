// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Dynamics and detection: peak/RMS/true-peak detectors, attack/release ballistics,
//! look-ahead delay with exact latency compensation, feed-forward compressor, downward
//! expander, gate and true-peak-safe look-ahead limiter.
//!
//! # Ballistics and curves
//!
//! Detector levels are converted to dB and compared against a static gain curve with an
//! optional soft knee. Gain reduction is smoothed in dB with one-pole attack/release
//! coefficients (`1 - exp(-1 / (tau fs))`, 63 % in `tau`). For the compressor, "attack" is the
//! time for reduction to increase; for the expander/gate, attack is the time for attenuation
//! to increase (gate: closing), release is recovery (gate: opening — see [`GateParams`]).
//!
//! ```text
//! compressor: over = L - T
//!   over <= -K/2 : 0
//!   over >=  K/2 : over * (1 - 1/R)
//!   otherwise    : (1 - 1/R) * (over + K/2)^2 / (2K)
//! downward expander: over = L - T   (attenuation below threshold)
//!   over >=  K/2 : 0
//!   over <= -K/2 : -over * (R - 1)
//!   otherwise    : (R - 1) * (K/2 - over)^2 / (2K)
//! ```
//!
//! Look-ahead delays the audio by exactly `round(ms * fs / 1000)` samples while the detector
//! sees the input immediately; the gain is applied to the delayed audio, so the reported
//! latency equals the delay line length. The [`Limiter`] additionally holds a rolling minimum
//! of the required gain over the look-ahead window, which guarantees that the sample peak at
//! the output never exceeds the ceiling.

use crate::color::{between, Recent};
use crate::delay::DelayLine;
use crate::filter::OnePole;
use crate::math::{clamp, db_to_lin, flush, sanitize, seconds_to_samples_round};

/// Detector law used by the dynamics processors.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DetectorKind {
    /// Instantaneous absolute sample value.
    #[default]
    Peak,
    /// One-pole mean-square RMS detector.
    Rms,
}

/// One-pole attack/release coefficients.
///
/// `process(current, target)` uses attack when `target > current`, release otherwise;
/// `process_down` uses attack when `target < current` (for negative-domain quantities).
#[derive(Clone, Copy, Debug)]
pub struct Ballistics {
    sample_rate: f32,
    attack_ms: f32,
    release_ms: f32,
    attack_coeff: f32,
    release_coeff: f32,
}

fn time_coeff(ms: f32, fs: f32) -> f32 {
    if !ms.is_finite() || ms <= 0.0 {
        1.0
    } else {
        let samples = (ms as f64 * 0.001 * fs as f64).max(1.0);
        (1.0 - (-1.0 / samples).exp()) as f32
    }
}

fn sanitize_fs(sample_rate: f32) -> f32 {
    if sample_rate.is_finite() && sample_rate > 1.0 { sample_rate } else { 48_000.0 }
}

impl Ballistics {
    pub fn new(sample_rate: f32, attack_ms: f32, release_ms: f32) -> Self {
        let fs = sanitize_fs(sample_rate);
        let a = clamp(attack_ms, 0.0, 5000.0);
        let r = clamp(release_ms, 0.0, 5000.0);
        Self {
            sample_rate: fs,
            attack_ms: a,
            release_ms: r,
            attack_coeff: time_coeff(a, fs),
            release_coeff: time_coeff(r, fs),
        }
    }

    pub fn set_times(&mut self, attack_ms: f32, release_ms: f32) {
        self.attack_ms = clamp(attack_ms, 0.0, 5000.0);
        self.release_ms = clamp(release_ms, 0.0, 5000.0);
        self.attack_coeff = time_coeff(self.attack_ms, self.sample_rate);
        self.release_coeff = time_coeff(self.release_ms, self.sample_rate);
    }

    pub fn attack_coeff(&self) -> f32 {
        self.attack_coeff
    }

    pub fn release_coeff(&self) -> f32 {
        self.release_coeff
    }

    pub fn attack_ms(&self) -> f32 {
        self.attack_ms
    }

    pub fn release_ms(&self) -> f32 {
        self.release_ms
    }

    /// Move `current` toward `target`: attack when rising, release when falling.
    #[inline]
    pub fn process(&self, current: f32, target: f32) -> f32 {
        let coeff = if target > current { self.attack_coeff } else { self.release_coeff };
        current + (target - current) * coeff
    }

    /// Move `current` toward `target`: attack when falling, release when rising.
    #[inline]
    pub fn process_down(&self, current: f32, target: f32) -> f32 {
        let coeff = if target < current { self.attack_coeff } else { self.release_coeff };
        current + (target - current) * coeff
    }
}

/// Instantaneous peak detector with a held peak value.
#[derive(Clone, Copy, Debug, Default)]
pub struct PeakDetector {
    peak: f32,
}

impl PeakDetector {
    pub fn new() -> Self {
        Self::default()
    }

    /// Absolute value of the current sample (for chaining / instantaneous use).
    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let a = sanitize(x).abs();
        if a > self.peak {
            self.peak = a;
        }
        a
    }

    pub fn held_peak(&self) -> f32 {
        self.peak
    }

    pub fn reset(&mut self) {
        self.peak = 0.0;
    }
}

/// One-pole RMS detector. `process` returns the current RMS level.
#[derive(Clone, Copy, Debug)]
pub struct RmsDetector {
    coeff: f32,
    mean_square: f32,
}

impl RmsDetector {
    /// `window_ms` is the 63 % time constant of the mean-square average.
    pub fn new(sample_rate: f32, window_ms: f32) -> Self {
        let fs = sanitize_fs(sample_rate);
        let ms = clamp(window_ms, 0.1, 10_000.0);
        Self { coeff: time_coeff(ms, fs), mean_square: 0.0 }
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let x = sanitize(x);
        self.mean_square = flush(self.mean_square + self.coeff * (x * x - self.mean_square)).max(0.0);
        flush(self.mean_square.sqrt())
    }

    pub fn mean_square(&self) -> f32 {
        self.mean_square
    }

    pub fn reset(&mut self) {
        self.mean_square = 0.0;
    }
}

/// True-peak detector using 4× polyphase windowed-sinc interpolation (same FIR design as the
/// oversampler, 32 half-taps). Detects inter-sample peaks and always includes the sample peak.
/// Causal; call [`finish`](Self::finish) at the end of a clip to flush the interpolation delay.
#[derive(Clone, Debug)]
pub struct TruePeakDetector {
    between: Vec<Vec<f32>>,
    half_taps: usize,
    recent: Recent,
    peak: f32,
}

const TP_FACTOR: usize = 4;
const TP_HALF_TAPS: usize = 32;

impl TruePeakDetector {
    pub fn new() -> Self {
        Self { between: between(TP_FACTOR, TP_HALF_TAPS), half_taps: TP_HALF_TAPS, recent: Recent::new(TP_HALF_TAPS + 1), peak: 0.0 }
    }

    /// Feed one sample; returns the maximum absolute value observed at this step
    /// (sample plus interpolated phases).
    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let x = sanitize(x);
        self.recent.push(x);
        let local = self.between.iter().fold(x.abs(), |top, weights| top.max(self.recent.weighed(weights, 0).abs()));
        self.peak = self.peak.max(local);
        local
    }

    /// Feed trailing zero samples so the interpolation filter sees the end of the clip.
    pub fn finish(&mut self) {
        for _ in 0..(self.half_taps + 2) {
            self.process(0.0);
        }
    }

    /// Peak since reset in linear amplitude.
    pub fn peak(&self) -> f32 {
        self.peak
    }

    /// Peak since reset in dBTP (`-inf` for digital silence).
    pub fn peak_db(&self) -> f32 {
        if self.peak <= 0.0 { f32::NEG_INFINITY } else { 20.0 * self.peak.log10() }
    }

    /// Approximate causal latency of the interpolation window in samples (for meter alignment).
    pub fn latency_samples(&self) -> usize {
        self.half_taps / 2
    }

    pub fn reset(&mut self) {
        self.recent.clear();
        self.peak = 0.0;
    }
}

impl Default for TruePeakDetector {
    fn default() -> Self {
        Self::new()
    }
}

/// Peak or RMS envelope follower with attack/release ballistics.
#[derive(Clone, Copy, Debug)]
pub struct EnvelopeFollower {
    detector: DetectorKind,
    rms: RmsDetector,
    ballistics: Ballistics,
    level: f32,
}

impl EnvelopeFollower {
    pub fn new(sample_rate: f32, detector: DetectorKind, attack_ms: f32, release_ms: f32, rms_ms: f32) -> Self {
        Self {
            detector,
            rms: RmsDetector::new(sample_rate, rms_ms),
            ballistics: Ballistics::new(sample_rate, attack_ms, release_ms),
            level: 0.0,
        }
    }

    pub fn set_times(&mut self, attack_ms: f32, release_ms: f32) {
        self.ballistics.set_times(attack_ms, release_ms);
    }

    pub fn set_detector(&mut self, detector: DetectorKind) {
        self.detector = detector;
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let x = sanitize(x);
        let target = match self.detector {
            DetectorKind::Peak => x.abs(),
            DetectorKind::Rms => self.rms.process(x),
        };
        self.level = flush(self.ballistics.process(self.level, target).max(0.0));
        self.level
    }

    pub fn level(&self) -> f32 {
        self.level
    }

    pub fn reset(&mut self) {
        self.rms.reset();
        self.level = 0.0;
    }
}

/// Look-ahead delay with an exact, integer number of samples.
/// `process(x)` returns the input delayed by [`latency_samples`](Self::latency_samples).
#[derive(Clone, Debug)]
pub struct Lookahead {
    line: DelayLine,
    sample_rate: f32,
    max_ms: f32,
    samples: usize,
}

impl Lookahead {
    /// `max_ms` bounds later [`set_ms`](Self::set_ms) changes.
    pub fn new(sample_rate: f32, max_ms: f32) -> Self {
        let fs = sanitize_fs(sample_rate);
        let max_ms = clamp(max_ms, 0.0, 500.0);
        Self { line: DelayLine::from_ms(fs, max_ms + 2.0), sample_rate: fs, max_ms, samples: 0 }
    }

    /// Set the delay in milliseconds (rounded to whole samples, clamped to `0..=max_ms`).
    pub fn set_ms(&mut self, ms: f32, sample_rate: f32) {
        let fs = sanitize_fs(sample_rate);
        let ms = clamp(ms, 0.0, self.max_ms);
        self.sample_rate = fs;
        let s = (ms * 0.001 * fs).round() as usize;
        self.samples = s.min(self.line.max_delay().saturating_sub(4));
    }

    /// Set the delay in whole samples.
    pub fn set_samples(&mut self, samples: usize) {
        self.samples = samples.min(self.line.max_delay().saturating_sub(4));
    }

    pub fn latency_samples(&self) -> usize {
        self.samples
    }

    pub fn max_ms(&self) -> f32 {
        self.max_ms
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn reset(&mut self) {
        self.line.reset();
    }

    /// Push `x` and return the sample delayed by `latency_samples`.
    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.line.write(x);
        self.line.read_linear(self.samples as f32)
    }
}

// ---------------------------------------------------------------------------------------------
// Compressor / expander core
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CurveKind {
    Compressor,
    Expander,
}

/// Compressor parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CompressorParams {
    /// Threshold in dBFS (-120..24).
    pub threshold_db: f32,
    /// Ratio >= 1 (1 = no compression).
    pub ratio: f32,
    /// Attack time in ms (reduction increasing).
    pub attack_ms: f32,
    /// Release time in ms (reduction recovering).
    pub release_ms: f32,
    /// Soft-knee width in dB (0 = hard knee).
    pub knee_db: f32,
    /// Output makeup gain in dB.
    pub makeup_db: f32,
    /// Look-ahead in ms; latency equals the rounded sample count.
    pub lookahead_ms: f32,
    /// Peak or RMS detector.
    pub detector: DetectorKind,
    /// RMS detector time constant in ms.
    pub rms_ms: f32,
    /// Link stereo gain reduction.
    pub stereo_link: bool,
    /// Sidechain high-pass in Hz (0 = no filter).
    pub sidechain_hpf_hz: f32,
}

impl Default for CompressorParams {
    fn default() -> Self {
        Self {
            threshold_db: -18.0,
            ratio: 4.0,
            attack_ms: 10.0,
            release_ms: 100.0,
            knee_db: 6.0,
            makeup_db: 0.0,
            lookahead_ms: 0.0,
            detector: DetectorKind::Peak,
            rms_ms: 10.0,
            stereo_link: true,
            sidechain_hpf_hz: 0.0,
        }
    }
}

/// Downward expander parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExpanderParams {
    pub threshold_db: f32,
    /// Expansion ratio below threshold (>= 1).
    pub ratio: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub knee_db: f32,
    /// Maximum attenuation in dB (0..120).
    pub range_db: f32,
    pub makeup_db: f32,
    pub lookahead_ms: f32,
    pub detector: DetectorKind,
    pub rms_ms: f32,
    pub stereo_link: bool,
    pub sidechain_hpf_hz: f32,
}

impl Default for ExpanderParams {
    fn default() -> Self {
        Self {
            threshold_db: -35.0,
            ratio: 2.0,
            attack_ms: 5.0,
            release_ms: 80.0,
            knee_db: 6.0,
            range_db: 60.0,
            makeup_db: 0.0,
            lookahead_ms: 0.0,
            detector: DetectorKind::Peak,
            rms_ms: 10.0,
            stereo_link: true,
            sidechain_hpf_hz: 0.0,
        }
    }
}

#[inline]
fn level_db_from_linear(level: f32) -> f32 {
    let l = level.max(1e-9);
    20.0 * l.log10()
}

/// Static reduction in dB (positive = attenuation).
fn curve_reduction(kind: CurveKind, level_db: f32, threshold: f32, ratio: f32, knee: f32, range: f32) -> f32 {
    let knee = knee.max(0.0);
    match kind {
        CurveKind::Compressor => {
            let slope = 1.0 - 1.0 / ratio.max(1.0);
            let over = level_db - threshold;
            let red = if knee <= 1e-4 {
                if over > 0.0 { over * slope } else { 0.0 }
            } else if over <= -0.5 * knee {
                0.0
            } else if over >= 0.5 * knee {
                over * slope
            } else {
                let t = over + 0.5 * knee;
                slope * t * t / (2.0 * knee)
            };
            red.clamp(0.0, 120.0)
        }
        CurveKind::Expander => {
            let k = ratio.max(1.0) - 1.0;
            let over = level_db - threshold;
            let red = if knee <= 1e-4 {
                if over < 0.0 { -over * k } else { 0.0 }
            } else if over >= 0.5 * knee {
                0.0
            } else if over <= -0.5 * knee {
                -over * k
            } else {
                let t = 0.5 * knee - over;
                k * t * t / (2.0 * knee)
            };
            red.clamp(0.0, range.max(0.0))
        }
    }
}

/// Monotonic max-queue over a sliding window (fixed capacity, allocation-free).
#[derive(Clone, Debug)]
struct MaxQueue {
    idx: Vec<u64>,
    val: Vec<f32>,
    head: usize,
    len: usize,
    cap: usize,
}

impl MaxQueue {
    fn new(cap: usize) -> Self {
        let cap = cap.max(2);
        Self { idx: vec![0; cap], val: vec![0.0; cap], head: 0, len: 0, cap }
    }

    fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }

    #[inline]
    fn push(&mut self, i: u64, v: f32) {
        while self.len > 0 {
            let back = (self.head + self.len - 1) % self.cap;
            if self.val[back] <= v {
                self.len -= 1;
            } else {
                break;
            }
        }
        let at = (self.head + self.len) % self.cap;
        self.idx[at] = i;
        self.val[at] = v;
        self.len += 1;
    }

    #[inline]
    fn expire(&mut self, min_idx: u64) {
        while self.len > 0 && self.idx[self.head] < min_idx {
            self.head = (self.head + 1) % self.cap;
            self.len -= 1;
        }
    }

    #[inline]
    fn max(&self) -> f32 {
        if self.len > 0 { self.val[self.head] } else { 0.0 }
    }
}

#[derive(Clone, Debug)]
struct CurveCore {
    fs: f32,
    kind: CurveKind,
    threshold_db: f32,
    ratio: f32,
    knee_db: f32,
    range_db: f32,
    makeup_db: f32,
    detector: DetectorKind,
    rms_ms: f32,
    rms_coeff: f32,
    stereo_link: bool,
    sidechain_hpf_hz: f32,
    attack_coeff: f32,
    release_coeff: f32,
    lookahead_ms: f32,
    look: [Lookahead; 2],
    rms: [f32; 2],
    hpf: [OnePole; 2],
    red_db: [f32; 2],
    queues: [MaxQueue; 2],
    counter: u64,
}

impl CurveCore {
    #[allow(clippy::too_many_arguments)]
    fn new(
        fs: f32,
        kind: CurveKind,
        threshold_db: f32,
        ratio: f32,
        attack_ms: f32,
        release_ms: f32,
        knee_db: f32,
        range_db: f32,
        makeup_db: f32,
        lookahead_ms: f32,
        detector: DetectorKind,
        rms_ms: f32,
        stereo_link: bool,
        sidechain_hpf_hz: f32,
    ) -> Self {
        let mut core = Self {
            fs: sanitize_fs(fs),
            kind,
            threshold_db: 0.0,
            ratio: 1.0,
            knee_db: 0.0,
            range_db: 60.0,
            makeup_db: 0.0,
            detector: DetectorKind::Peak,
            rms_ms: 10.0,
            rms_coeff: 0.5,
            stereo_link: true,
            sidechain_hpf_hz: 0.0,
            attack_coeff: 0.5,
            release_coeff: 0.5,
            lookahead_ms: 0.0,
            look: [Lookahead::new(fs, 200.0), Lookahead::new(fs, 200.0)],
            rms: [0.0; 2],
            hpf: [OnePole::new(), OnePole::new()],
            red_db: [0.0; 2],
            queues: [MaxQueue::new(2), MaxQueue::new(2)],
            counter: 0,
        };
        core.configure(
            threshold_db,
            ratio,
            attack_ms,
            release_ms,
            knee_db,
            range_db,
            makeup_db,
            lookahead_ms,
            detector,
            rms_ms,
            stereo_link,
            sidechain_hpf_hz,
        );
        core
    }

    #[allow(clippy::too_many_arguments)]
    fn configure(
        &mut self,
        threshold_db: f32,
        ratio: f32,
        attack_ms: f32,
        release_ms: f32,
        knee_db: f32,
        range_db: f32,
        makeup_db: f32,
        lookahead_ms: f32,
        detector: DetectorKind,
        rms_ms: f32,
        stereo_link: bool,
        sidechain_hpf_hz: f32,
    ) {
        self.threshold_db = clamp(threshold_db, -120.0, 24.0);
        self.ratio = match self.kind {
            CurveKind::Compressor => clamp(ratio, 1.0, 1000.0),
            CurveKind::Expander => clamp(ratio, 1.0, 100.0),
        };
        self.knee_db = clamp(knee_db, 0.0, 48.0);
        self.range_db = clamp(range_db, 0.0, 120.0);
        self.makeup_db = clamp(makeup_db, -60.0, 60.0);
        self.attack_coeff = time_coeff(clamp(attack_ms, 0.0, 2000.0), self.fs);
        self.release_coeff = time_coeff(clamp(release_ms, 0.0, 2000.0), self.fs);
        self.lookahead_ms = clamp(lookahead_ms, 0.0, 200.0);
        self.look[0].set_ms(self.lookahead_ms, self.fs);
        self.look[1].set_ms(self.lookahead_ms, self.fs);
        self.detector = detector;
        self.rms_ms = clamp(rms_ms, 1.0, 1000.0);
        self.rms_coeff = time_coeff(self.rms_ms, self.fs);
        self.stereo_link = stereo_link;
        self.sidechain_hpf_hz = clamp(sidechain_hpf_hz, 0.0, 1000.0);
        let la_samples = self.look[0].latency_samples();
        // Rebuild rolling-max queues when the look-ahead window changes.
        if self.queues[0].cap != la_samples + 2 || self.queues[1].cap != la_samples + 2 {
            self.queues = [MaxQueue::new(la_samples + 2), MaxQueue::new(la_samples + 2)];
        }
    }

    fn latency_samples(&self) -> usize {
        self.look[0].latency_samples()
    }

    fn reset(&mut self) {
        self.look[0].reset();
        self.look[1].reset();
        self.rms = [0.0; 2];
        self.hpf = [OnePole::new(), OnePole::new()];
        self.red_db = [0.0; 2];
        self.queues[0].clear();
        self.queues[1].clear();
        self.counter = 0;
    }

    fn gain_reduction_db(&self) -> f32 {
        self.red_db[0].max(self.red_db[1])
    }

    #[inline]
    fn apply_gain(&mut self, x: f32, red_db: f32) -> f32 {
        let gain = db_to_lin(self.makeup_db - red_db);
        let y = x * gain;
        if y.is_finite() { flush(y) } else { 0.0 }
    }

    fn process(&mut self, x_in: [f32; 2], sc_in: [f32; 2], channels: usize) -> [f32; 2] {
        let channels = channels.clamp(1, 2);
        let x = [sanitize(x_in[0]), sanitize(x_in[1])];
        let sc = [sanitize(sc_in[0]), sanitize(sc_in[1])];
        let mut d = [0.0f32; 2];
        for c in 0..channels {
            d[c] = if self.sidechain_hpf_hz > 0.0 {
                self.hpf[c].high(sc[c], self.sidechain_hpf_hz, self.fs)
            } else {
                sc[c]
            };
            let sq = d[c] * d[c];
            self.rms[c] = flush(self.rms[c] + self.rms_coeff * (sq - self.rms[c])).max(0.0);
        }
        let mut out = [0.0f32; 2];
        let linked = channels == 2 && self.stereo_link;
        let i = self.counter;
        self.counter = self.counter.wrapping_add(1);
        let la = self.look[0].latency_samples();
        let min_idx = i.saturating_sub(la as u64);

        if linked {
            let level = match self.detector {
                DetectorKind::Peak => d[0].abs().max(d[1].abs()),
                DetectorKind::Rms => (0.5 * (self.rms[0] + self.rms[1])).max(0.0).sqrt(),
            };
            let level_db = level_db_from_linear(level);
            let target_now =
                curve_reduction(self.kind, level_db, self.threshold_db, self.ratio, self.knee_db, self.range_db);
            // Hold the largest reduction seen in the look-ahead window so a transient cannot
            // release before its delayed audio reaches the output.
            self.queues[0].push(i, target_now);
            self.queues[0].expire(min_idx);
            let target = self.queues[0].max();
            let coeff = if target > self.red_db[0] { self.attack_coeff } else { self.release_coeff };
            self.red_db[0] = flush((self.red_db[0] + (target - self.red_db[0]) * coeff).clamp(0.0, 150.0));
            if (target - self.red_db[0]).abs() < 1e-5 {
                self.red_db[0] = target;
            }
            let red = self.red_db[0];
            for c in 0..2 {
                let delayed = self.look[c].process(x[c]);
                out[c] = self.apply_gain(delayed, red);
            }
        } else {
            for c in 0..channels {
                let level = match self.detector {
                    DetectorKind::Peak => d[c].abs(),
                    DetectorKind::Rms => self.rms[c].max(0.0).sqrt(),
                };
                let level_db = level_db_from_linear(level);
                let target_now =
                    curve_reduction(self.kind, level_db, self.threshold_db, self.ratio, self.knee_db, self.range_db);
                self.queues[c].push(i, target_now);
                self.queues[c].expire(min_idx);
                let target = self.queues[c].max();
                let coeff = if target > self.red_db[c] { self.attack_coeff } else { self.release_coeff };
                self.red_db[c] = flush((self.red_db[c] + (target - self.red_db[c]) * coeff).clamp(0.0, 150.0));
                if (target - self.red_db[c]).abs() < 1e-5 {
                    self.red_db[c] = target;
                }
                let red = self.red_db[c];
                let delayed = self.look[c].process(x[c]);
                out[c] = self.apply_gain(delayed, red);
            }
            // Keep unused queue clean when switching from stereo to mono.
            if channels == 1 {
                self.queues[1].clear();
            }
        }
        out
    }
}

/// Feed-forward stereo/mono compressor with soft knee, attack/release, look-ahead, optional
/// external sidechain and stereo linking.
///
/// Monophonic use (`process_mono` / `process_mono_sc`) uses channel 0; stereo use
/// (`process_stereo` / `process_stereo_sc`) uses both. Reported latency equals the look-ahead
/// in rounded samples and is exact (a quiet signal passes delayed by exactly that many samples).
#[derive(Clone, Debug)]
pub struct Compressor {
    sample_rate: f32,
    params: CompressorParams,
    core: CurveCore,
}

impl Compressor {
    pub fn new(sample_rate: f32, params: CompressorParams) -> Self {
        let fs = sanitize_fs(sample_rate);
        let core = CurveCore::new(
            fs,
            CurveKind::Compressor,
            params.threshold_db,
            params.ratio,
            params.attack_ms,
            params.release_ms,
            params.knee_db,
            120.0,
            params.makeup_db,
            params.lookahead_ms,
            params.detector,
            params.rms_ms,
            params.stereo_link,
            params.sidechain_hpf_hz,
        );
        Self { sample_rate: fs, params, core }
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn set_params(&mut self, params: CompressorParams) {
        self.params = params;
        self.core.configure(
            params.threshold_db,
            params.ratio,
            params.attack_ms,
            params.release_ms,
            params.knee_db,
            120.0,
            params.makeup_db,
            params.lookahead_ms,
            params.detector,
            params.rms_ms,
            params.stereo_link,
            params.sidechain_hpf_hz,
        );
    }

    pub fn params(&self) -> CompressorParams {
        self.params
    }

    /// Exact latency in samples (`round(lookahead_ms * fs / 1000)`).
    pub fn latency_samples(&self) -> usize {
        self.core.latency_samples()
    }

    /// Current gain reduction in dB (positive = attenuating).
    pub fn gain_reduction_db(&self) -> f32 {
        self.core.gain_reduction_db()
    }

    pub fn reset(&mut self) {
        self.core.reset();
    }

    #[inline]
    pub fn process_mono(&mut self, x: f32) -> f32 {
        self.core.process([x, 0.0], [x, 0.0], 1)[0]
    }

    #[inline]
    pub fn process_mono_sc(&mut self, x: f32, sidechain: f32) -> f32 {
        self.core.process([x, 0.0], [sidechain, 0.0], 1)[0]
    }

    #[inline]
    pub fn process_stereo(&mut self, l: f32, r: f32) -> (f32, f32) {
        let o = self.core.process([l, r], [l, r], 2);
        (o[0], o[1])
    }

    #[inline]
    pub fn process_stereo_sc(&mut self, l: f32, r: f32, sc_l: f32, sc_r: f32) -> (f32, f32) {
        let o = self.core.process([l, r], [sc_l, sc_r], 2);
        (o[0], o[1])
    }
}

/// Downward expander with soft knee, attack/release, look-ahead, sidechain and stereo link.
#[derive(Clone, Debug)]
pub struct Expander {
    sample_rate: f32,
    params: ExpanderParams,
    core: CurveCore,
}

impl Expander {
    pub fn new(sample_rate: f32, params: ExpanderParams) -> Self {
        let fs = sanitize_fs(sample_rate);
        let core = CurveCore::new(
            fs,
            CurveKind::Expander,
            params.threshold_db,
            params.ratio,
            params.attack_ms,
            params.release_ms,
            params.knee_db,
            params.range_db,
            params.makeup_db,
            params.lookahead_ms,
            params.detector,
            params.rms_ms,
            params.stereo_link,
            params.sidechain_hpf_hz,
        );
        Self { sample_rate: fs, params, core }
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn set_params(&mut self, params: ExpanderParams) {
        self.params = params;
        self.core.configure(
            params.threshold_db,
            params.ratio,
            params.attack_ms,
            params.release_ms,
            params.knee_db,
            params.range_db,
            params.makeup_db,
            params.lookahead_ms,
            params.detector,
            params.rms_ms,
            params.stereo_link,
            params.sidechain_hpf_hz,
        );
    }

    pub fn params(&self) -> ExpanderParams {
        self.params
    }

    pub fn latency_samples(&self) -> usize {
        self.core.latency_samples()
    }

    /// Current attenuation in dB (positive).
    pub fn gain_reduction_db(&self) -> f32 {
        self.core.gain_reduction_db()
    }

    pub fn reset(&mut self) {
        self.core.reset();
    }

    #[inline]
    pub fn process_mono(&mut self, x: f32) -> f32 {
        self.core.process([x, 0.0], [x, 0.0], 1)[0]
    }

    #[inline]
    pub fn process_mono_sc(&mut self, x: f32, sidechain: f32) -> f32 {
        self.core.process([x, 0.0], [sidechain, 0.0], 1)[0]
    }

    #[inline]
    pub fn process_stereo(&mut self, l: f32, r: f32) -> (f32, f32) {
        let o = self.core.process([l, r], [l, r], 2);
        (o[0], o[1])
    }

    #[inline]
    pub fn process_stereo_sc(&mut self, l: f32, r: f32, sc_l: f32, sc_r: f32) -> (f32, f32) {
        let o = self.core.process([l, r], [sc_l, sc_r], 2);
        (o[0], o[1])
    }
}

/// Gate parameters.
///
/// `attack_ms` is the opening time (attenuation decreasing); `release_ms` is the closing time
/// (attenuation increasing). `hold_ms` keeps the gate open after the level falls below
/// `threshold - hysteresis / 2`; it opens when the level rises above `threshold + hysteresis / 2`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GateParams {
    pub threshold_db: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub hold_ms: f32,
    pub range_db: f32,
    pub hysteresis_db: f32,
    pub lookahead_ms: f32,
    pub detector: DetectorKind,
    pub rms_ms: f32,
    pub stereo_link: bool,
    pub sidechain_hpf_hz: f32,
}

impl Default for GateParams {
    fn default() -> Self {
        Self {
            threshold_db: -40.0,
            attack_ms: 1.0,
            release_ms: 100.0,
            hold_ms: 50.0,
            range_db: 60.0,
            hysteresis_db: 3.0,
            lookahead_ms: 0.0,
            detector: DetectorKind::Peak,
            rms_ms: 10.0,
            stereo_link: true,
            sidechain_hpf_hz: 0.0,
        }
    }
}

/// Level gate with hysteresis, hold, soft (smooth) opening/closing, look-ahead, sidechain and
/// stereo link. Starts with zero attenuation; closing follows `release_ms`.
#[derive(Clone, Debug)]
pub struct Gate {
    sample_rate: f32,
    params: GateParams,
    attack_ms: f32,
    release_ms: f32,
    attack_coeff: f32,
    release_coeff: f32,
    hold_samples: u32,
    threshold_db: f32,
    hysteresis_db: f32,
    range_db: f32,
    detector: DetectorKind,
    rms_ms: f32,
    rms_coeff: f32,
    stereo_link: bool,
    sidechain_hpf_hz: f32,
    look: [Lookahead; 2],
    rms: [f32; 2],
    hpf: [OnePole; 2],
    red_db: [f32; 2],
    open: [bool; 2],
    hold_left: [u32; 2],
}

impl Gate {
    pub fn new(sample_rate: f32, params: GateParams) -> Self {
        let fs = sanitize_fs(sample_rate);
        let mut gate = Self {
            sample_rate: fs,
            params,
            attack_ms: 1.0,
            release_ms: 100.0,
            attack_coeff: 0.5,
            release_coeff: 0.5,
            hold_samples: 0,
            threshold_db: -40.0,
            hysteresis_db: 3.0,
            range_db: 60.0,
            detector: DetectorKind::Peak,
            rms_ms: 10.0,
            rms_coeff: 0.5,
            stereo_link: true,
            sidechain_hpf_hz: 0.0,
            look: [Lookahead::new(fs, 200.0), Lookahead::new(fs, 200.0)],
            rms: [0.0; 2],
            hpf: [OnePole::new(), OnePole::new()],
            red_db: [0.0; 2],
            open: [false; 2],
            hold_left: [0; 2],
        };
        gate.configure(params);
        gate
    }

    fn configure(&mut self, params: GateParams) {
        self.params = params;
        self.attack_ms = clamp(params.attack_ms, 0.0, 2000.0);
        self.release_ms = clamp(params.release_ms, 0.0, 2000.0);
        self.attack_coeff = time_coeff(self.attack_ms, self.sample_rate);
        self.release_coeff = time_coeff(self.release_ms, self.sample_rate);
        self.hold_samples =
            seconds_to_samples_round(clamp(params.hold_ms, 0.0, 5000.0) * 0.001, self.sample_rate) as u32;
        if params.hold_ms <= 0.0 {
            self.hold_samples = 0;
        }
        self.threshold_db = clamp(params.threshold_db, -120.0, 24.0);
        self.hysteresis_db = clamp(params.hysteresis_db, 0.0, 24.0);
        self.range_db = clamp(params.range_db, 0.0, 120.0);
        self.detector = params.detector;
        self.rms_ms = clamp(params.rms_ms, 1.0, 1000.0);
        self.rms_coeff = time_coeff(self.rms_ms, self.sample_rate);
        self.stereo_link = params.stereo_link;
        self.sidechain_hpf_hz = clamp(params.sidechain_hpf_hz, 0.0, 1000.0);
        let la = clamp(params.lookahead_ms, 0.0, 200.0);
        self.look[0].set_ms(la, self.sample_rate);
        self.look[1].set_ms(la, self.sample_rate);
        // Keep the gate open at least for the look-ahead time so a transient cannot close
        // the gate before its delayed audio has left the delay line.
        let la_samples = self.look[0].latency_samples() as u32;
        if self.hold_samples < la_samples {
            self.hold_samples = la_samples;
        }
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn set_params(&mut self, params: GateParams) {
        self.configure(params);
    }

    pub fn params(&self) -> GateParams {
        self.params
    }

    pub fn latency_samples(&self) -> usize {
        self.look[0].latency_samples()
    }

    /// Current attenuation in dB (positive).
    pub fn gain_reduction_db(&self) -> f32 {
        self.red_db[0].max(self.red_db[1])
    }

    /// True when the gate is open. For unlinked stereo returns true if either channel is open.
    pub fn is_open(&self) -> bool {
        self.open[0] || (self.open[1] && !self.stereo_link)
    }

    pub fn reset(&mut self) {
        self.look[0].reset();
        self.look[1].reset();
        self.rms = [0.0; 2];
        self.hpf = [OnePole::new(), OnePole::new()];
        self.red_db = [0.0; 2];
        self.open = [false; 2];
        self.hold_left = [0; 2];
    }

    fn process(&mut self, x_in: [f32; 2], sc_in: [f32; 2], channels: usize) -> [f32; 2] {
        let channels = channels.clamp(1, 2);
        let x = [sanitize(x_in[0]), sanitize(x_in[1])];
        let sc = [sanitize(sc_in[0]), sanitize(sc_in[1])];
        let mut d = [0.0f32; 2];
        for c in 0..channels {
            d[c] = if self.sidechain_hpf_hz > 0.0 {
                self.hpf[c].high(sc[c], self.sidechain_hpf_hz, self.sample_rate)
            } else {
                sc[c]
            };
            let sq = d[c] * d[c];
            self.rms[c] = flush(self.rms[c] + self.rms_coeff * (sq - self.rms[c])).max(0.0);
        }
        let linked = channels == 2 && self.stereo_link;
        let open_thr = self.threshold_db + 0.5 * self.hysteresis_db;
        let close_thr = self.threshold_db - 0.5 * self.hysteresis_db;
        let hold_samples = self.hold_samples;
        let mut out = [0.0f32; 2];

        let update_state = |level_db: f32, open: &mut bool, hold: &mut u32| {
            if *open {
                if level_db < close_thr {
                    if *hold == 0 {
                        *open = false;
                    } else {
                        *hold -= 1;
                    }
                } else {
                    *hold = hold_samples;
                }
            } else if level_db > open_thr {
                *open = true;
                *hold = hold_samples;
            }
        };

        if linked {
            let level = match self.detector {
                DetectorKind::Peak => d[0].abs().max(d[1].abs()),
                DetectorKind::Rms => (0.5 * (self.rms[0] + self.rms[1])).max(0.0).sqrt(),
            };
            let level_db = level_db_from_linear(level);
            let mut open = self.open[0];
            let mut hold = self.hold_left[0];
            update_state(level_db, &mut open, &mut hold);
            self.open[0] = open;
            self.hold_left[0] = hold;
            let target = if open { 0.0 } else { self.range_db };
            let coeff = if target < self.red_db[0] { self.attack_coeff } else { self.release_coeff };
            self.red_db[0] = flush((self.red_db[0] + (target - self.red_db[0]) * coeff).clamp(0.0, 150.0));
            if (target - self.red_db[0]).abs() < 1e-5 {
                self.red_db[0] = target;
            }
            let red = self.red_db[0];
            let gain = db_to_lin(-red);
            for c in 0..2 {
                let delayed = self.look[c].process(x[c]);
                let y = delayed * gain;
                out[c] = if y.is_finite() { flush(y) } else { 0.0 };
            }
        } else {
            for c in 0..channels {
                let level = match self.detector {
                    DetectorKind::Peak => d[c].abs(),
                    DetectorKind::Rms => self.rms[c].max(0.0).sqrt(),
                };
                let level_db = level_db_from_linear(level);
                let mut open = self.open[c];
                let mut hold = self.hold_left[c];
                update_state(level_db, &mut open, &mut hold);
                self.open[c] = open;
                self.hold_left[c] = hold;
                let target = if open { 0.0 } else { self.range_db };
                let coeff = if target < self.red_db[c] { self.attack_coeff } else { self.release_coeff };
                self.red_db[c] = flush((self.red_db[c] + (target - self.red_db[c]) * coeff).clamp(0.0, 150.0));
                if (target - self.red_db[c]).abs() < 1e-5 {
                    self.red_db[c] = target;
                }
                let red = self.red_db[c];
                let delayed = self.look[c].process(x[c]);
                let y = delayed * db_to_lin(-red);
                out[c] = if y.is_finite() { flush(y) } else { 0.0 };
            }
        }
        out
    }

    #[inline]
    pub fn process_mono(&mut self, x: f32) -> f32 {
        self.process([x, 0.0], [x, 0.0], 1)[0]
    }

    #[inline]
    pub fn process_mono_sc(&mut self, x: f32, sidechain: f32) -> f32 {
        self.process([x, 0.0], [sidechain, 0.0], 1)[0]
    }

    #[inline]
    pub fn process_stereo(&mut self, l: f32, r: f32) -> (f32, f32) {
        let o = self.process([l, r], [l, r], 2);
        (o[0], o[1])
    }

    #[inline]
    pub fn process_stereo_sc(&mut self, l: f32, r: f32, sc_l: f32, sc_r: f32) -> (f32, f32) {
        let o = self.process([l, r], [sc_l, sc_r], 2);
        (o[0], o[1])
    }
}

// ---------------------------------------------------------------------------------------------
// Look-ahead limiter
// ---------------------------------------------------------------------------------------------

/// Limiter parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LimiterParams {
    /// Output ceiling in dBFS (-60..0).
    pub ceiling_db: f32,
    /// Gain recovery time in ms.
    pub release_ms: f32,
    /// Look-ahead in ms; exact output latency in rounded samples.
    pub lookahead_ms: f32,
    /// Link stereo gain reduction.
    pub stereo_link: bool,
}

impl Default for LimiterParams {
    fn default() -> Self {
        Self { ceiling_db: -0.1, release_ms: 80.0, lookahead_ms: 2.0, stereo_link: true }
    }
}

/// Monotonic min-queue over a sliding window, fixed capacity, allocation-free after construction.
#[derive(Clone, Debug)]
struct MinQueue {
    idx: Vec<u64>,
    val: Vec<f32>,
    head: usize,
    len: usize,
    cap: usize,
}

impl MinQueue {
    fn new(cap: usize) -> Self {
        let cap = cap.max(2);
        Self { idx: vec![0; cap], val: vec![0.0; cap], head: 0, len: 0, cap }
    }

    fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }

    #[inline]
    fn push(&mut self, i: u64, v: f32) {
        while self.len > 0 {
            let back = (self.head + self.len - 1) % self.cap;
            if self.val[back] >= v {
                self.len -= 1;
            } else {
                break;
            }
        }
        let at = (self.head + self.len) % self.cap;
        self.idx[at] = i;
        self.val[at] = v;
        self.len += 1;
    }

    #[inline]
    fn expire(&mut self, min_idx: u64) {
        while self.len > 0 && self.idx[self.head] < min_idx {
            self.head = (self.head + 1) % self.cap;
            self.len -= 1;
        }
    }

    #[inline]
    fn min(&self) -> f32 {
        if self.len > 0 { self.val[self.head] } else { 1.0 }
    }
}

/// Look-ahead brickwall limiter with exact latency compensation.
///
/// Guarantees that the sample peak at the output never exceeds the ceiling: the required gain
/// for each input sample is `min(1, ceiling / |x|)`; a rolling minimum over the look-ahead
/// window is applied to the delayed audio, with instantaneous attack and one-pole release.
/// Stereo linking uses the maximum absolute sample across channels. No allocation in the
/// per-sample path; latency equals the rounded look-ahead in samples.
#[derive(Clone, Debug)]
pub struct Limiter {
    sample_rate: f32,
    params: LimiterParams,
    ceiling: f32,
    release_coeff: f32,
    lookahead_samples: usize,
    look: [Lookahead; 2],
    queues: [MinQueue; 2],
    env: [f32; 2],
    counter: u64,
}

impl Limiter {
    pub fn new(sample_rate: f32, params: LimiterParams) -> Self {
        let fs = sanitize_fs(sample_rate);
        let ceiling_db = clamp(params.ceiling_db, -60.0, 0.0);
        let la_ms = clamp(params.lookahead_ms, 0.0, 200.0);
        let lookahead_samples = (la_ms * 0.001 * fs).round() as usize;
        let mut look0 = Lookahead::new(fs, 200.0);
        let mut look1 = Lookahead::new(fs, 200.0);
        look0.set_ms(la_ms, fs);
        look1.set_ms(la_ms, fs);
        Self {
            sample_rate: fs,
            params: LimiterParams { ceiling_db, lookahead_ms: la_ms, ..params },
            ceiling: db_to_lin(ceiling_db),
            release_coeff: time_coeff(clamp(params.release_ms, 0.0, 5000.0), fs),
            lookahead_samples,
            look: [look0, look1],
            queues: [MinQueue::new(lookahead_samples + 2), MinQueue::new(lookahead_samples + 2)],
            env: [1.0; 2],
            counter: 0,
        }
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn set_params(&mut self, params: LimiterParams) {
        let ceiling_db = clamp(params.ceiling_db, -60.0, 0.0);
        let la_ms = clamp(params.lookahead_ms, 0.0, 200.0);
        let la = (la_ms * 0.001 * self.sample_rate).round() as usize;
        if la != self.lookahead_samples {
            self.lookahead_samples = la;
            self.queues = [MinQueue::new(la + 2), MinQueue::new(la + 2)];
            self.look[0].set_ms(la_ms, self.sample_rate);
            self.look[1].set_ms(la_ms, self.sample_rate);
        }
        self.params = LimiterParams { ceiling_db, lookahead_ms: la_ms, ..params };
        self.ceiling = db_to_lin(ceiling_db);
        self.release_coeff = time_coeff(clamp(params.release_ms, 0.0, 5000.0), self.sample_rate);
    }

    pub fn params(&self) -> LimiterParams {
        self.params
    }

    pub fn latency_samples(&self) -> usize {
        self.lookahead_samples
    }

    pub fn ceiling(&self) -> f32 {
        self.ceiling
    }

    /// Current minimum gain (1 = no limiting).
    pub fn current_gain(&self) -> f32 {
        self.env[0].min(self.env[1])
    }

    /// Current gain reduction in dB (positive = attenuating).
    pub fn gain_reduction_db(&self) -> f32 {
        let g = self.current_gain().max(1e-9);
        -20.0 * g.log10()
    }

    pub fn reset(&mut self) {
        self.look[0].reset();
        self.look[1].reset();
        self.queues[0].clear();
        self.queues[1].clear();
        self.env = [1.0; 2];
        self.counter = 0;
    }

    #[inline]
    fn desired_gain(ceiling: f32, peak: f32) -> f32 {
        if peak > ceiling { (ceiling / peak).clamp(0.0, 1.0) } else { 1.0 }
    }

    #[inline]
    fn next_env(prev: f32, min_desired: f32, release_coeff: f32) -> f32 {
        if min_desired < prev {
            min_desired
        } else {
            let e = prev + (min_desired - prev) * release_coeff;
            e.min(min_desired).clamp(0.0, 1.0)
        }
    }

    /// Process one mono sample. Latency = `latency_samples()`.
    #[inline]
    pub fn process_mono(&mut self, x: f32) -> f32 {
        let x = sanitize(x);
        let i = self.counter;
        self.counter = self.counter.wrapping_add(1);
        let desired = Self::desired_gain(self.ceiling, x.abs());
        self.queues[0].push(i, desired);
        let min_idx = i.saturating_sub(self.lookahead_samples as u64);
        self.queues[0].expire(min_idx);
        let md = self.queues[0].min();
        self.env[0] = Self::next_env(self.env[0], md, self.release_coeff);
        let delayed = self.look[0].process(x);
        let y = delayed * self.env[0];
        if y.is_finite() { flush(y) } else { 0.0 }
    }

    /// Process one stereo frame with linked or unlinked gain reduction.
    #[inline]
    pub fn process_stereo(&mut self, l: f32, r: f32) -> (f32, f32) {
        let l = sanitize(l);
        let r = sanitize(r);
        let i = self.counter;
        self.counter = self.counter.wrapping_add(1);
        let min_idx = i.saturating_sub(self.lookahead_samples as u64);
        if self.params.stereo_link {
            let peak = l.abs().max(r.abs());
            let desired = Self::desired_gain(self.ceiling, peak);
            self.queues[0].push(i, desired);
            self.queues[0].expire(min_idx);
            let md = self.queues[0].min();
            self.env[0] = Self::next_env(self.env[0], md, self.release_coeff);
            let dl = self.look[0].process(l);
            let dr = self.look[1].process(r);
            let yl = dl * self.env[0];
            let yr = dr * self.env[0];
            (if yl.is_finite() { flush(yl) } else { 0.0 }, if yr.is_finite() { flush(yr) } else { 0.0 })
        } else {
            let dl_gain = Self::desired_gain(self.ceiling, l.abs());
            let dr_gain = Self::desired_gain(self.ceiling, r.abs());
            self.queues[0].push(i, dl_gain);
            self.queues[1].push(i, dr_gain);
            self.queues[0].expire(min_idx);
            self.queues[1].expire(min_idx);
            let m0 = self.queues[0].min();
            let m1 = self.queues[1].min();
            self.env[0] = Self::next_env(self.env[0], m0, self.release_coeff);
            self.env[1] = Self::next_env(self.env[1], m1, self.release_coeff);
            let dl = self.look[0].process(l);
            let dr = self.look[1].process(r);
            let yl = dl * self.env[0];
            let yr = dr * self.env[1];
            (if yl.is_finite() { flush(yl) } else { 0.0 }, if yr.is_finite() { flush(yr) } else { 0.0 })
        }
    }

    /// Mono convenience (same as `process_mono`).
    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        self.process_mono(x)
    }
}

/// A simple stereo-linked ducking helper: applies a gain derived from a sidechain envelope to
/// the audio with exact look-ahead alignment (useful for AQ Sidechain Duck).
#[derive(Clone, Debug)]
pub struct DuckFollower {
    sample_rate: f32,
    look: [Lookahead; 2],
    follower: EnvelopeFollower,
    depth_db: f32,
    threshold_db: f32,
    ratio: f32,
    knee_db: f32,
    reduction_db: f32,
    attack_coeff: f32,
    release_coeff: f32,
}

impl DuckFollower {
    pub fn new(sample_rate: f32, lookahead_ms: f32, attack_ms: f32, release_ms: f32) -> Self {
        let fs = sanitize_fs(sample_rate);
        let la = clamp(lookahead_ms, 0.0, 200.0);
        Self {
            sample_rate: fs,
            look: [Lookahead::new(fs, 200.0), Lookahead::new(fs, 200.0)],
            follower: EnvelopeFollower::new(fs, DetectorKind::Peak, attack_ms, release_ms, 10.0),
            depth_db: 12.0,
            threshold_db: -30.0,
            ratio: 4.0,
            knee_db: 3.0,
            reduction_db: 0.0,
            attack_coeff: time_coeff(attack_ms, fs),
            release_coeff: time_coeff(release_ms, fs),
        }
        .with_lookahead(la)
    }

    fn with_lookahead(mut self, la: f32) -> Self {
        self.look[0].set_ms(la, self.sample_rate);
        self.look[1].set_ms(la, self.sample_rate);
        self
    }

    pub fn set_params(
        &mut self,
        threshold_db: f32,
        ratio: f32,
        depth_db: f32,
        knee_db: f32,
        attack_ms: f32,
        release_ms: f32,
        lookahead_ms: f32,
    ) {
        self.threshold_db = clamp(threshold_db, -120.0, 24.0);
        self.ratio = clamp(ratio, 1.0, 100.0);
        self.depth_db = clamp(depth_db, 0.0, 60.0);
        self.knee_db = clamp(knee_db, 0.0, 48.0);
        self.attack_coeff = time_coeff(clamp(attack_ms, 0.0, 2000.0), self.sample_rate);
        self.release_coeff = time_coeff(clamp(release_ms, 0.0, 2000.0), self.sample_rate);
        self.follower.set_times(clamp(attack_ms, 0.0, 2000.0), clamp(release_ms, 0.0, 2000.0));
        self.look[0].set_ms(clamp(lookahead_ms, 0.0, 200.0), self.sample_rate);
        self.look[1].set_ms(clamp(lookahead_ms, 0.0, 200.0), self.sample_rate);
    }

    pub fn latency_samples(&self) -> usize {
        self.look[0].latency_samples()
    }

    pub fn gain_reduction_db(&self) -> f32 {
        self.reduction_db
    }

    pub fn reset(&mut self) {
        self.look[0].reset();
        self.look[1].reset();
        self.follower.reset();
        self.reduction_db = 0.0;
    }

    /// Process stereo audio with a mono sidechain trigger; returns the ducked stereo pair.
    #[inline]
    pub fn process_stereo_sc(&mut self, l: f32, r: f32, sidechain: f32) -> (f32, f32) {
        let level = self.follower.process(sidechain);
        let level_db = level_db_from_linear(level);
        let over = level_db - self.threshold_db;
        let slope = 1.0 - 1.0 / self.ratio.max(1.0);
        let knee = self.knee_db.max(0.0);
        let target = if over <= -0.5 * knee {
            0.0
        } else if over >= 0.5 * knee {
            (over * slope).min(self.depth_db)
        } else {
            let t = over + 0.5 * knee;
            (slope * t * t / (2.0 * knee)).min(self.depth_db)
        };
        let coeff = if target > self.reduction_db { self.attack_coeff } else { self.release_coeff };
        self.reduction_db = flush((self.reduction_db + (target - self.reduction_db) * coeff).clamp(0.0, 120.0));
        let gain = db_to_lin(-self.reduction_db);
        let dl = self.look[0].process(l);
        let dr = self.look[1].process(r);
        let yl = dl * gain;
        let yr = dr * gain;
        (if yl.is_finite() { flush(yl) } else { 0.0 }, if yr.is_finite() { flush(yr) } else { 0.0 })
    }
}

/// Convenience: equal-power stereo pan gain (kept here for ducking/pan helpers in dynamics FX).
pub fn stereo_balance_gains(balance: f32) -> (f32, f32) {
    let b = clamp(balance, -1.0, 1.0);
    let angle = (b + 1.0) * 0.25 * std::f32::consts::PI;
    (angle.cos(), angle.sin())
}

/// Apply a soft-knee static compressor curve to a level in dB, returning output level in dB.
/// Pure helper for meters/UI transfer curves. `level_db` below threshold is unchanged.
pub fn compressor_transfer_db(level_db: f32, threshold_db: f32, ratio: f32, knee_db: f32) -> f32 {
    let red = curve_reduction(
        CurveKind::Compressor,
        level_db,
        threshold_db,
        clamp(ratio, 1.0, 1000.0),
        clamp(knee_db, 0.0, 48.0),
        120.0,
    );
    level_db - red
}

/// Static expander transfer curve in dB (output level for a given input level).
pub fn expander_transfer_db(level_db: f32, threshold_db: f32, ratio: f32, knee_db: f32, range_db: f32) -> f32 {
    let red = curve_reduction(
        CurveKind::Expander,
        level_db,
        threshold_db,
        clamp(ratio, 1.0, 100.0),
        clamp(knee_db, 0.0, 48.0),
        clamp(range_db, 0.0, 120.0),
    );
    level_db - red
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;
    use crate::math::lin_to_db;

    fn sine(freq: f32, amp: f32, fs: f32, n: usize) -> Vec<f32> {
        (0..n).map(|i| amp * (TAU * freq * i as f32 / fs).sin()).collect()
    }

    fn peak(buf: &[f32]) -> f32 {
        buf.iter().fold(0.0f32, |m, v| m.max(v.abs()))
    }

    #[test]
    fn ballistics_attack_and_release() {
        let b = Ballistics::new(48_000.0, 10.0, 100.0);
        assert!((b.attack_ms() - 10.0).abs() < 1e-6);
        let mut v = 0.0f32;
        for _ in 0..480 {
            v = b.process(v, 1.0);
        }
        assert!((v - (1.0 - (-1.0f32).exp())).abs() < 0.01, "attack {v}");
        let mut v = 1.0f32;
        for _ in 0..4800 {
            v = b.process(v, 0.0);
        }
        assert!((v - (-1.0f32).exp()).abs() < 0.01, "release {v}");
        // process_down uses attack when falling.
        let mut v = 1.0f32;
        for _ in 0..480 {
            v = b.process_down(v, 0.0);
        }
        assert!((v - (-1.0f32).exp()).abs() < 0.01, "down attack {v}");
        // Zero times are instantaneous.
        let fast = Ballistics::new(48_000.0, 0.0, 0.0);
        assert_eq!(fast.process(0.0, 1.0), 1.0);
        assert_eq!(fast.process(1.0, 0.0), 0.0);
    }

    #[test]
    fn peak_rms_followers_and_true_peak() {
        let mut peak = PeakDetector::new();
        assert_eq!(peak.process(0.5), 0.5);
        assert_eq!(peak.process(-0.8), 0.8);
        assert_eq!(peak.held_peak(), 0.8);
        peak.reset();
        assert_eq!(peak.held_peak(), 0.0);

        let mut rms = RmsDetector::new(48_000.0, 10.0);
        let mut level = 0.0;
        for i in 0..96_000 {
            let x = (TAU * 1000.0 * i as f32 / 48_000.0).sin();
            level = rms.process(x);
        }
        assert!((level - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.01, "rms level {level}");
        rms.reset();
        assert_eq!(rms.process(0.0), 0.0);

        let mut env = EnvelopeFollower::new(48_000.0, DetectorKind::Peak, 5.0, 50.0, 10.0);
        let mut e = 0.0;
        for _ in 0..2400 {
            e = env.process(0.5);
        }
        assert!((e - 0.5).abs() < 0.01);
        env.reset();
        assert_eq!(env.process(0.0), 0.0);

        // True peak: fs/4 sine at 45 degrees has sample peak 0.7071 and true peak 1.0.
        let fs = 48_000.0f32;
        let mut tp = TruePeakDetector::new();
        for i in 0..4800 {
            let x = (TAU * (fs * 0.25) * i as f32 / fs + std::f32::consts::FRAC_PI_4).sin();
            tp.process(x);
        }
        tp.finish();
        assert!((tp.peak() - 1.0).abs() < 0.03, "true peak {} ({:.2} dBTP)", tp.peak(), tp.peak_db());
        assert!(tp.peak() > 0.7071 + 0.2);
        assert!((tp.peak_db().abs()) < 0.3);
        // 997 Hz at -6 dBFS.
        let mut tp2 = TruePeakDetector::new();
        for i in 0..48_000 {
            tp2.process(0.5 * (TAU * 997.0 * i as f32 / fs).sin());
        }
        tp2.finish();
        assert!((tp2.peak_db() + 6.0206).abs() < 0.1, "997 true peak {:.3}", tp2.peak_db());
        tp.reset();
        assert_eq!(tp.peak(), 0.0);
        assert_eq!(tp.peak_db(), f32::NEG_INFINITY);
        tp.process(f32::NAN);
        assert!(tp.peak().is_finite());
    }

    #[test]
    fn lookahead_is_exact() {
        let mut la = Lookahead::new(48_000.0, 100.0);
        la.set_ms(5.0, 48_000.0);
        assert_eq!(la.latency_samples(), 240);
        let mut out = Vec::new();
        for i in 0..600 {
            let x = if i == 3 { 0.75 } else { 0.0 };
            out.push(la.process(x));
        }
        assert_eq!(out[3], 0.0);
        assert!((out[3 + 240] - 0.75).abs() < 1e-6);
        assert!(out.iter().filter(|v| v.abs() > 0.5).count() == 1);
        la.set_samples(0);
        assert_eq!(la.process(0.3), 0.3);
        la.reset();
        assert_eq!(la.process(0.0), 0.0);
        // NaNs are sanitised by the delay line.
        assert!(la.process(f32::NAN).is_finite());
    }

    #[test]
    fn compressor_static_curve_and_soft_knee() {
        // 0 dBFS peak, threshold -20, ratio 4, no knee -> 15 dB reduction, output -15 dBFS.
        let fs = 48_000.0f32;
        let params = CompressorParams {
            threshold_db: -20.0,
            ratio: 4.0,
            attack_ms: 0.0,
            release_ms: 0.0,
            knee_db: 0.0,
            makeup_db: 0.0,
            lookahead_ms: 0.0,
            detector: DetectorKind::Peak,
            ..Default::default()
        };
        let mut comp = Compressor::new(fs, params);
        let mut out = Vec::new();
        let mut max_gr = 0.0f32;
        for i in 0..4800 {
            out.push(comp.process_mono((TAU * 1000.0 * i as f32 / fs).sin()));
            max_gr = max_gr.max(comp.gain_reduction_db());
        }
        let p = peak(&out[2400..]);
        let p_db = lin_to_db(p);
        assert!((p_db + 15.0).abs() < 0.3, "compressed peak {p_db} dB (reduction {max_gr})");
        assert!((max_gr - 15.0).abs() < 0.2, "max reduction {max_gr}");
        assert_eq!(comp.latency_samples(), 0);

        // Soft knee: at the threshold, reduction = slope * knee / 8.
        assert!((compressor_transfer_db(-20.0, -20.0, 4.0, 6.0) - (-20.0 - 0.75 * 6.0 / 8.0)).abs() < 1e-4);
        // Curve matches hard knee well outside the knee.
        assert!((compressor_transfer_db(0.0, -20.0, 4.0, 6.0) - (-15.0)).abs() < 1e-4);
        assert!((compressor_transfer_db(-40.0, -20.0, 4.0, 6.0) + 40.0).abs() < 1e-4);
        // Continuity at the knee edges.
        let above = compressor_transfer_db(-17.0, -20.0, 4.0, 6.0);
        let below = compressor_transfer_db(-23.0, -20.0, 4.0, 6.0);
        assert!((below + 23.0).abs() < 1e-4);
        assert!((above - (-19.25)).abs() < 1e-3);
        // Ratio 1 is transparent.
        let mut unity = Compressor::new(
            fs,
            CompressorParams {
                threshold_db: -30.0,
                ratio: 1.0,
                attack_ms: 0.0,
                release_ms: 0.0,
                knee_db: 0.0,
                ..Default::default()
            },
        );
        for i in 0..1000 {
            let x = (TAU * 440.0 * i as f32 / fs).sin();
            assert!((unity.process_mono(x) - x).abs() < 1e-5);
        }
        // Makeup gain.
        let mut mk = Compressor::new(
            fs,
            CompressorParams {
                threshold_db: 0.0,
                ratio: 4.0,
                attack_ms: 0.0,
                release_ms: 0.0,
                knee_db: 0.0,
                makeup_db: 6.0,
                ..Default::default()
            },
        );
        let x = 0.1f32;
        assert!((mk.process_mono(x) - x * db_to_lin(6.0)).abs() < 1e-6);
        // Static helper.
        let _ = expander_transfer_db(-60.0, -40.0, 2.0, 0.0, 60.0);
    }

    #[test]
    fn compressor_attack_release_dynamics() {
        let fs = 48_000.0f32;
        // Step from quiet to loud: attack time controls how fast reduction arrives.
        let mut comp = Compressor::new(
            fs,
            CompressorParams {
                threshold_db: -20.0,
                ratio: 10.0,
                attack_ms: 20.0,
                release_ms: 200.0,
                knee_db: 0.0,
                lookahead_ms: 0.0,
                detector: DetectorKind::Peak,
                ..Default::default()
            },
        );
        for _ in 0..240 {
            comp.process_mono(0.01);
        }
        assert!(comp.gain_reduction_db() < 0.1);
        // One attack time constant (20 ms = 960 samples) reaches 63 % of 20 dB → ~12.6 dB.
        for _ in 0..960 {
            comp.process_mono(1.0);
        }
        let gr = comp.gain_reduction_db();
        assert!(gr > 9.0 && gr < 16.0, "attack reduction after 1 tau: {gr}");
        for _ in 0..9600 {
            comp.process_mono(1.0);
        }
        assert!((comp.gain_reduction_db() - 18.0).abs() < 0.2, "settled reduction {}", comp.gain_reduction_db());
        // Release: after one 200 ms time constant, reduction falls to ~37 % of 18 dB ≈ 6.6 dB.
        for _ in 0..9600 {
            comp.process_mono(0.0);
        }
        let gr = comp.gain_reduction_db();
        assert!(gr > 4.0 && gr < 9.0, "release after 1 tau: {gr}");
        comp.reset();
        assert_eq!(comp.gain_reduction_db(), 0.0);
        assert_eq!(comp.process_mono(0.0), 0.0);
    }

    #[test]
    fn compressor_stereo_link_sidechain_and_latency() {
        let fs = 48_000.0f32;
        let base = CompressorParams {
            threshold_db: -20.0,
            ratio: 4.0,
            attack_ms: 0.0,
            release_ms: 0.0,
            knee_db: 0.0,
            lookahead_ms: 0.0,
            detector: DetectorKind::Peak,
            stereo_link: true,
            ..Default::default()
        };
        // Linked: loud left, quiet right; both get the same gain.
        let mut linked = Compressor::new(fs, base);
        let mut l = Vec::new();
        let mut r = Vec::new();
        for i in 0..4800 {
            let x = (TAU * 1000.0 * i as f32 / fs).sin();
            let (yl, yr) = linked.process_stereo(x, 0.1 * x);
            l.push(yl);
            r.push(yr);
        }
        let ratio_out = peak(&r[2400..]) / peak(&l[2400..]).max(1e-9);
        assert!((ratio_out - 0.1).abs() < 0.01, "linked stereo should preserve balance: {ratio_out}");
        assert!(peak(&l[2400..]) < 0.3);
        // Unlinked: quiet right untouched, loud left compressed.
        let mut unlinked = Compressor::new(fs, CompressorParams { stereo_link: false, ..base });
        let mut l2 = Vec::new();
        let mut r2 = Vec::new();
        for i in 0..4800 {
            let x = (TAU * 1000.0 * i as f32 / fs).sin();
            let (yl, yr) = unlinked.process_stereo(x, 0.1 * x);
            l2.push(yl);
            r2.push(yr);
        }
        assert!(peak(&l2[2400..]) < 0.3, "unlinked left {}", peak(&l2[2400..]));
        assert!((peak(&r2[2400..]) - 0.1).abs() < 0.01, "unlinked right {}", peak(&r2[2400..]));
        // Sidechain: loud sidechain ducks quiet audio.
        let mut sc = Compressor::new(fs, CompressorParams { attack_ms: 0.0, release_ms: 0.0, ..base });
        let mut out = Vec::new();
        for i in 0..4800 {
            let sc_in = (TAU * 1000.0 * i as f32 / fs).sin();
            out.push(sc.process_mono_sc(0.1 * sc_in, sc_in));
        }
        assert!(peak(&out[2400..]) < 0.03, "sidechain output {}", peak(&out[2400..]));
        // Look-ahead latency is exact for a quiet signal with makeup gain.
        let mut la = Compressor::new(
            fs,
            CompressorParams {
                threshold_db: 0.0,
                ratio: 4.0,
                attack_ms: 0.0,
                release_ms: 0.0,
                knee_db: 0.0,
                makeup_db: 3.0,
                lookahead_ms: 2.0,
                detector: DetectorKind::Peak,
                ..Default::default()
            },
        );
        assert_eq!(la.latency_samples(), 96);
        let gain = db_to_lin(3.0);
        for i in 0..300 {
            let x = if i == 7 { 0.2 } else { 0.0 };
            let y = la.process_mono(x);
            if i == 7 + 96 {
                assert!((y - 0.2 * gain).abs() < 1e-5, "delayed output {y}");
            } else if i < 7 || i > 7 + 96 {
                assert!(y.abs() < 1e-5, "unexpected output at {i}: {y}");
            }
        }
        // RMS detector works and extreme/NaN inputs stay finite.
        let mut rms_comp = Compressor::new(
            fs,
            CompressorParams {
                threshold_db: -30.0,
                ratio: 4.0,
                attack_ms: 1.0,
                release_ms: 10.0,
                detector: DetectorKind::Rms,
                rms_ms: 5.0,
                sidechain_hpf_hz: 80.0,
                ..Default::default()
            },
        );
        let sig = sine(1000.0, 0.9, fs, 24_000);
        let mut peak_out = 0.0f32;
        for (i, &x) in sig.iter().enumerate() {
            let y = rms_comp.process_mono(x);
            assert!(y.is_finite());
            if i > 9600 {
                peak_out = peak_out.max(y.abs());
            }
        }
        assert!(peak_out < 0.5, "rms compressed peak {peak_out}");
        for bad in [f32::NAN, f32::INFINITY, -f32::INFINITY, 1e30] {
            let y = rms_comp.process_mono(bad);
            assert!(y.is_finite());
        }
        rms_comp.reset();
        assert_eq!(rms_comp.process_mono(0.0), 0.0);
        // Extreme parameters are clamped and never non-finite.
        let mut extreme = Compressor::new(
            fs,
            CompressorParams {
                threshold_db: f32::NAN,
                ratio: f32::INFINITY,
                attack_ms: -5.0,
                release_ms: 1e9,
                knee_db: f32::NAN,
                makeup_db: 500.0,
                lookahead_ms: 1e6,
                ..Default::default()
            },
        );
        for _ in 0..2000 {
            let y = extreme.process_mono(0.5);
            assert!(y.is_finite());
        }
        assert!(extreme.latency_samples() <= 9600);
    }

    #[test]
    fn expander_curve_and_behavior() {
        let fs = 48_000.0f32;
        // Analytic: at -40 dBFS with threshold -30, ratio 2 -> attenuation 10 dB.
        assert!((expander_transfer_db(-40.0, -30.0, 2.0, 0.0, 80.0) + 50.0).abs() < 1e-4);
        assert!((expander_transfer_db(-20.0, -30.0, 2.0, 0.0, 80.0) + 20.0).abs() < 1e-4);
        // Knee continuous at edges.
        let at_edge = expander_transfer_db(-33.0, -30.0, 2.0, 6.0, 80.0);
        assert!((at_edge + 36.0).abs() < 1e-4, "knee edge {at_edge}"); // -33 - 3 = -36
        // Range clamps maximum attenuation.
        assert!((expander_transfer_db(-100.0, -30.0, 4.0, 0.0, 24.0) + 124.0).abs() < 1e-4);
        let mut exp = Expander::new(
            fs,
            ExpanderParams {
                threshold_db: -30.0,
                ratio: 2.0,
                attack_ms: 0.0,
                release_ms: 0.0,
                knee_db: 0.0,
                range_db: 80.0,
                makeup_db: 0.0,
                lookahead_ms: 0.0,
                detector: DetectorKind::Peak,
                ..Default::default()
            },
        );
        let mut out = Vec::new();
        for i in 0..9600 {
            let x = 0.01 * (TAU * 1000.0 * i as f32 / fs).sin(); // -40 dBFS peak
            out.push(exp.process_mono(x));
        }
        // -40 dBFS peak above threshold by -10 dB -> attenuation 10 dB -> peak 0.00316.
        let p = peak(&out[4800..]);
        assert!(
            (lin_to_db(p) + 50.0).abs() < 0.3,
            "expanded peak {:.2} dBFS (gr {})",
            lin_to_db(p),
            exp.gain_reduction_db()
        );
        // Quiet input below threshold... louder signal passes unchanged.
        let mut exp2 = Expander::new(
            fs,
            ExpanderParams {
                threshold_db: -30.0,
                ratio: 2.0,
                attack_ms: 0.0,
                release_ms: 0.0,
                knee_db: 0.0,
                detector: DetectorKind::Peak,
                ..Default::default()
            },
        );
        let x = 0.5f32;
        assert!((exp2.process_mono(x) - x).abs() < 1e-5);
        // Sidechain ducks audio without touching the detector path.
        let mut exp3 = Expander::new(
            fs,
            ExpanderParams {
                threshold_db: -30.0,
                ratio: 2.0,
                attack_ms: 0.0,
                release_ms: 0.0,
                knee_db: 0.0,
                detector: DetectorKind::Peak,
                ..Default::default()
            },
        );
        let mut y = 0.0;
        for _ in 0..100 {
            y = exp3.process_mono_sc(0.5, 0.001);
        }
        assert!(y < 0.02, "sidechain expander y {y}");
        // Look-ahead latency and reset.
        let mut exp_la = Expander::new(
            fs,
            ExpanderParams {
                threshold_db: -60.0,
                ratio: 2.0,
                attack_ms: 0.0,
                release_ms: 0.0,
                knee_db: 0.0,
                lookahead_ms: 1.0,
                ..Default::default()
            },
        );
        assert_eq!(exp_la.latency_samples(), 48);
        for i in 0..400 {
            // Sustained tone above threshold so the look-ahead expander stays open.
            let x = if (5..300).contains(&i) { 0.25 } else { 0.0 };
            let y = exp_la.process_mono(x);
            if i == 5 + 48 {
                assert!((y - 0.25).abs() < 1e-5, "expander delayed {y}");
            }
            if i >= 150 && i < 300 {
                assert!((y - 0.25).abs() < 1e-4, "expander steady {y} at {i}");
            }
        }
        exp_la.reset();
        assert_eq!(exp_la.process_mono(0.0), 0.0);
    }

    #[test]
    fn gate_hysteresis_hold_and_closing() {
        let fs = 48_000.0f32;
        let mut gate = Gate::new(
            fs,
            GateParams {
                threshold_db: -30.0,
                attack_ms: 0.0,
                release_ms: 5.0,
                hold_ms: 20.0,
                range_db: 60.0,
                hysteresis_db: 3.0,
                lookahead_ms: 0.0,
                detector: DetectorKind::Peak,
                stereo_link: true,
                sidechain_hpf_hz: 0.0,
                rms_ms: 10.0,
            },
        );
        // Loud signal opens the gate and passes it.
        let mut peak_out = 0.0f32;
        for i in 0..4800 {
            let y = gate.process_mono(0.5 * (TAU * 1000.0 * i as f32 / fs).sin());
            peak_out = peak_out.max(y.abs());
        }
        assert!(gate.is_open());
        assert!(peak_out > 0.45, "gate open peak {peak_out}");
        // Quiet signal: stays open through hold (~20 ms), then closes. 500 ms later, muted.
        let hold_samples = (fs * 0.02) as usize;
        for _ in 0..hold_samples + 100 {
            gate.process_mono(0.001);
        }
        assert!(!gate.is_open(), "gate should close after hold");
        let mut silent_peak = 0.0f32;
        for i in 0..4800 {
            let y = gate.process_mono(0.001 * (TAU * 1000.0 * i as f32 / fs).sin());
            silent_peak = silent_peak.max(y.abs());
        }
        assert!(silent_peak < 0.001, "closed gate peak {silent_peak} (gr {})", gate.gain_reduction_db());
        // Above open threshold: reopens.
        for _ in 0..2000 {
            gate.process_mono(0.5);
        }
        assert!(gate.is_open());
        // Sidechain keeps gate closed while audio itself is loud.
        let mut gated_sc = Gate::new(
            fs,
            GateParams {
                threshold_db: -30.0,
                attack_ms: 0.0,
                release_ms: 1.0,
                hold_ms: 0.0,
                hysteresis_db: 0.0,
                ..Default::default()
            },
        );
        for _ in 0..100 {
            gated_sc.process_mono_sc(0.5, 0.0);
        }
        assert!(!gated_sc.is_open());
        let mut y = 0.0;
        for _ in 0..5000 {
            y = gated_sc.process_mono_sc(0.5, 0.0);
        }
        assert!(y.abs() < 0.01, "sidechain gate y {y}");
        // Linked stereo: quiet right is gated by loud left.
        let mut gl = Gate::new(
            fs,
            GateParams {
                threshold_db: -30.0,
                attack_ms: 0.0,
                release_ms: 0.0,
                hold_ms: 0.0,
                hysteresis_db: 0.0,
                range_db: 60.0,
                stereo_link: true,
                ..Default::default()
            },
        );
        for _ in 0..100 {
            gl.process_stereo(0.5, 0.001);
        }
        assert!(gl.is_open());
        // Unlinked right should close while left stays open.
        let mut gu = Gate::new(
            fs,
            GateParams {
                threshold_db: -30.0,
                attack_ms: 0.0,
                release_ms: 0.0,
                hold_ms: 0.0,
                hysteresis_db: 0.0,
                range_db: 60.0,
                stereo_link: false,
                ..Default::default()
            },
        );
        for _ in 0..200 {
            gu.process_stereo(0.5, 0.001);
        }
        let (_, gr) = gu.process_stereo(0.5, 0.001);
        assert!(gr.abs() < 0.002, "unlinked quiet right {gr}");
        // Latency exact, reset.
        let mut gla = Gate::new(
            fs,
            GateParams {
                threshold_db: -60.0,
                attack_ms: 0.0,
                release_ms: 0.0,
                hold_ms: 0.0,
                hysteresis_db: 0.0,
                lookahead_ms: 1.0,
                ..Default::default()
            },
        );
        assert_eq!(gla.latency_samples(), 48);
        for i in 0..200 {
            let x = if i == 5 { 0.25 } else { 0.0 };
            let y = gla.process_mono(x);
            if i == 5 + 48 {
                assert!((y - 0.25).abs() < 1e-4, "gate delayed {y}");
            }
        }
        gate.reset();
        assert!(!gate.is_open());
        assert_eq!(gate.gain_reduction_db(), 0.0);
        assert!(gate.process_mono(f32::NAN).is_finite());
    }

    #[test]
    fn limiter_guarantees_ceiling_and_exact_latency() {
        let fs = 48_000.0f32;
        let ceiling_db = -6.0f32;
        let ceiling = db_to_lin(ceiling_db);
        let mut lim =
            Limiter::new(fs, LimiterParams { ceiling_db, release_ms: 50.0, lookahead_ms: 3.0, stereo_link: true });
        let latency = lim.latency_samples();
        assert_eq!(latency, 144);
        // Quiet impulse passes delayed by exactly the latency with gain 1 (makeup none).
        for i in 0..(latency + 32) {
            let x = if i == 4 { 0.25 } else { 0.0 };
            let y = lim.process_mono(x);
            if i == 4 + latency {
                assert!((y - 0.25).abs() < 1e-6, "limiter impulse {y}");
            } else if i < 4 || i > 4 + latency {
                assert!(y.abs() < 1e-6, "limiter unexpected {y} at {i}");
            }
        }
        lim.reset();
        // Loud sine plus sudden burst: output sample peak never exceeds ceiling.
        let mut rng = crate::math::Rng::new(1234);
        let mut peak = 0.0f32;
        for i in 0..96_000 {
            let mut x = 1.5 * (TAU * 440.0 * i as f32 / fs).sin();
            if (20_000..21_000).contains(&i) {
                x += 0.8 * rng.next_bipolar();
            }
            if i == 50_000 {
                x = 10.0;
            }
            let y = lim.process_mono(x);
            assert!(y.is_finite(), "limiter non-finite");
            peak = peak.max(y.abs());
        }
        assert!(peak <= ceiling + 1e-4, "limiter peak {peak} > ceiling {ceiling} ({:.3} dBFS)", lin_to_db(peak));
        assert!(lim.gain_reduction_db() >= 0.0);
        assert!(lim.current_gain() <= 1.0 + 1e-6);
        // Stereo linked: loud left limits quiet right by the same gain.
        let mut stereo = Limiter::new(
            fs,
            LimiterParams { ceiling_db: -6.0, release_ms: 100.0, lookahead_ms: 1.0, stereo_link: true },
        );
        let mut max_l = 0.0f32;
        let mut max_r = 0.0f32;
        for i in 0..48_000 {
            let (l, r) = stereo.process_stereo(1.5 * (TAU * 1000.0 * i as f32 / fs).sin(), 0.05);
            assert!(l.is_finite() && r.is_finite());
            max_l = max_l.max(l.abs());
            max_r = max_r.max(r.abs());
        }
        assert!(max_l <= ceiling + 1e-4, "stereo left {max_l}");
        // Quiet right is scaled by the same linked gain when left peaks; never above ceiling.
        assert!(max_r <= 0.05 + 1e-4, "stereo right {max_r}");
        // Unlinked: quiet right stays at 0.05 while left is limited.
        let mut unlinked = Limiter::new(
            fs,
            LimiterParams { ceiling_db: -6.0, release_ms: 100.0, lookahead_ms: 1.0, stereo_link: false },
        );
        let mut r_peak = 0.0f32;
        for i in 0..48_000 {
            let (_, r) = unlinked.process_stereo(1.5 * (TAU * 1000.0 * i as f32 / fs).sin(), 0.05);
            r_peak = r_peak.max(r.abs());
        }
        assert!((r_peak - 0.05).abs() < 0.001, "unlinked steady right {r_peak}");
        // Release recovers gain toward 1 after the burst.
        let mut rel = Limiter::new(
            fs,
            LimiterParams { ceiling_db: -6.0, release_ms: 10.0, lookahead_ms: 0.0, stereo_link: true },
        );
        for _ in 0..1000 {
            rel.process_mono(4.0);
        }
        assert!(rel.current_gain() < 0.3);
        for _ in 0..48_000 {
            rel.process_mono(0.0);
        }
        assert!(rel.current_gain() > 0.99, "release gain {}", rel.current_gain());
        // NaN / inf: finite output, reset silent.
        assert!(rel.process_mono(f32::NAN).is_finite());
        assert!(rel.process_mono(f32::INFINITY).is_finite());
        rel.reset();
        assert_eq!(rel.current_gain(), 1.0);
        assert_eq!(rel.process_mono(0.0), 0.0);
        // Extreme params do not panic.
        let mut ex = Limiter::new(
            fs,
            LimiterParams { ceiling_db: -120.0, release_ms: -1.0, lookahead_ms: 100_000.0, stereo_link: true },
        );
        assert!(ex.latency_samples() <= 9600);
        for _ in 0..100 {
            assert!(ex.process_stereo(1.0, -1.0).0.is_finite());
        }
    }

    #[test]
    fn duck_follower_ducks_with_latency() {
        let fs = 48_000.0f32;
        let mut duck = DuckFollower::new(fs, 1.0, 0.0, 20.0);
        assert_eq!(duck.latency_samples(), 48);
        let mut reduced = 0.0f32;
        for i in 0..4800 {
            let sc = if i < 2000 { 0.8 } else { 0.0 };
            let (l, r) = duck.process_stereo_sc(0.5, 0.5, sc);
            assert!(l.is_finite() && r.is_finite());
            if i > 1000 && i < 2000 {
                reduced = reduced.max(l.abs());
            }
        }
        assert!(reduced < 0.2, "ducked level {reduced}");
        duck.reset();
        assert_eq!(duck.gain_reduction_db(), 0.0);
        let (l, _) = duck.process_stereo_sc(f32::NAN, f32::NAN, f32::NAN);
        assert!(l.is_finite());
        let _ = stereo_balance_gains(0.0);
        let _ = fs;
    }
}
