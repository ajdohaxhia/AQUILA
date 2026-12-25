// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use realfft::{ComplexToReal, RealFftPlanner, RealToComplex, num_complex::Complex32};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU32, Ordering::*},
};

pub(crate) const BANDS: usize = 32;
pub(crate) const MAX_CUT_DB: f32 = 18.0;
pub(crate) const KEY_FLOOR: f32 = 0.00006;
const KEY_KNEE: f32 = 0.008;
const MIN_CUT_DB: f32 = 0.0002;

#[derive(Clone, Copy)]
pub(crate) struct Settings {
    pub amount: f32,
    pub low_hz: f32,
    pub high_hz: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub pan: f32,
    pub mid_side: bool,
    pub audition: bool,
    pub freeze: bool,
}

pub(crate) fn band_frequency(position: f32) -> f32 {
    20.0 * 1000_f32.powf(position)
}

pub(crate) fn band_position(hz: f32) -> f32 {
    ((hz / 20.0).log10() / 3.0).clamp(0.0, 1.0)
}

#[derive(Clone, Copy)]
pub(crate) struct HeldCurve {
    pub range: [f32; 2],
    pub cuts: [f32; BANDS],
}

impl HeldCurve {
    pub fn from_values(values: [f32; BANDS + 2]) -> Option<Self> {
        let [low, high, cuts @ ..] = values;
        if !(20.0..=20_000.0).contains(&low)
            || !(20.0..=20_000.0).contains(&high)
            || cuts.iter().any(|v| !(0.0..=MAX_CUT_DB).contains(v))
        {
            return None;
        }
        Some(Self {
            range: [low, high],
            cuts,
        })
    }

    pub fn values(&self) -> impl Iterator<Item = f32> + '_ {
        self.range.into_iter().chain(self.cuts.iter().copied())
    }
}

/// A held curve also survives host latency resets, transport restarts and project reloads.
pub(crate) struct Freeze {
    ready: AtomicBool,
    values: [AtomicU32; BANDS + 2],
}

impl Default for Freeze {
    fn default() -> Self {
        Self {
            ready: AtomicBool::new(false),
            values: std::array::from_fn(|_| AtomicU32::new(0)),
        }
    }
}

impl Freeze {
    pub fn clear(&self) {
        self.ready.store(false, Release);
    }

    pub fn write(&self, curve: HeldCurve) {
        self.clear();
        for (dst, src) in self.values.iter().zip(curve.values()) {
            dst.store(src.to_bits(), Relaxed);
        }
        self.ready.store(true, Release);
    }

    pub fn read(&self) -> Option<HeldCurve> {
        self.ready
            .load(Acquire)
            .then(|| std::array::from_fn(|i| f32::from_bits(self.values[i].load(Relaxed))))
            .and_then(HeldCurve::from_values)
    }
}

#[derive(Clone, Copy)]
struct Interpolation {
    left: usize,
    right: usize,
    fraction: f32,
}

impl Interpolation {
    fn new(index: f32) -> Self {
        Self {
            left: index.floor() as usize,
            right: index.ceil() as usize,
            fraction: index.fract(),
        }
    }

    fn at(self, values: &[f32]) -> f32 {
        values[self.left] + self.fraction * (values[self.right] - values[self.left])
    }
}

pub(crate) struct Processor {
    rate: f32,
    size: usize,
    hop: usize,
    position: usize,
    key_hold: usize,
    window: Vec<f32>,
    amplitude_scale: f32,
    input: [Vec<f32>; 2],
    key: [Vec<f32>; 2],
    correction: [Vec<f32>; 2],
    monitor_correction: [Vec<f32>; 2],
    audition_mix: f32,
    forward: Arc<dyn RealToComplex<f32>>,
    inverse: Arc<dyn ComplexToReal<f32>>,
    frame: Vec<f32>,
    spectrum: Vec<Complex32>,
    scratch: Vec<Complex32>,
    key_power: Vec<f32>,
    bin_bands: Vec<Interpolation>,
    detectors: [Option<(Interpolation, std::ops::Range<usize>)>; BANDS],
    range_weights: Vec<f32>,
    pub key_levels: [f32; BANDS],
    pub cuts: [f32; BANDS],
    pub range: [f32; 2],
    pub key_peak: f32,
    frozen: bool,
}

impl Processor {
    pub fn new(rate: f32) -> Self {
        let size = ((rate / 48.0).ceil() as usize).next_power_of_two();
        let mut planner = RealFftPlanner::<f32>::new();
        let forward = planner.plan_fft_forward(size);
        let inverse = planner.plan_fft_inverse(size);
        let scratch_len = forward.get_scratch_len().max(inverse.get_scratch_len());
        let window: Vec<_> = (0..size)
            .map(|i| (std::f32::consts::PI * i as f32 / size as f32).sin())
            .collect();
        let amplitude_scale = 2.0 / window.iter().sum::<f32>();
        let bins = size / 2 + 1;
        let bin_hz = rate / size as f32;
        let band_ratio = 1000_f32.powf(1.0 / (BANDS - 1) as f32);
        Self {
            rate,
            size,
            hop: size / 4,
            position: 0,
            key_hold: 0,
            window,
            amplitude_scale,
            input: std::array::from_fn(|_| vec![0.0; size]),
            key: std::array::from_fn(|_| vec![0.0; size]),
            correction: std::array::from_fn(|_| vec![0.0; size]),
            monitor_correction: std::array::from_fn(|_| vec![0.0; size]),
            audition_mix: 0.0,
            forward,
            inverse,
            frame: vec![0.0; size],
            spectrum: vec![Complex32::default(); bins],
            scratch: vec![Complex32::default(); scratch_len],
            key_power: vec![0.0; bins],
            bin_bands: (0..bins)
                .map(|i| Interpolation::new(band_position(i as f32 * bin_hz) * (BANDS - 1) as f32))
                .collect(),
            detectors: std::array::from_fn(|i| {
                let center = band_frequency(i as f32 / (BANDS - 1) as f32) / bin_hz;
                (center <= (bins - 1) as f32).then(|| {
                    let start = (center / band_ratio).ceil() as usize;
                    let end = (center * band_ratio).floor() as usize + 1;
                    (Interpolation::new(center), start..end.min(bins))
                })
            }),
            range_weights: vec![0.0; bins],
            key_levels: [0.0; BANDS],
            cuts: [0.0; BANDS],
            range: [0.0; 2],
            key_peak: 0.0,
            frozen: false,
        }
    }

    pub fn latency(&self) -> usize {
        self.size
    }

    pub fn plot_cut(&self, index: usize) -> f32 {
        self.detectors[index].as_ref().map_or(0.0, |(center, _)| {
            self.cuts[index] * center.at(&self.range_weights)
        })
    }

    pub fn reset(&mut self) {
        for channel in self
            .input
            .iter_mut()
            .chain(&mut self.key)
            .chain(&mut self.correction)
            .chain(&mut self.monitor_correction)
        {
            channel.fill(0.0);
        }
        self.position = 0;
        self.key_hold = 0;
        self.audition_mix = 0.0;
        self.key_peak = 0.0;
        self.key_levels.fill(0.0);
        self.cuts.fill(0.0);
        self.frozen = false;
    }

    pub fn process(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        key: Option<(&[f32], &[f32])>,
        settings: Settings,
        freeze: &Freeze,
    ) {
        let mut range = [settings.low_hz, settings.high_hz];
        if settings.freeze {
            if let Some(held) = freeze.read() {
                self.cuts = held.cuts;
                range = held.range;
            } else {
                range = if self.range[0] > 0.0 {
                    self.range
                } else {
                    range
                };
                freeze.write(HeldCurve {
                    range,
                    cuts: self.cuts,
                });
            }
        } else if self.frozen || freeze.read().is_some() {
            freeze.clear();
        }
        self.frozen = settings.freeze;
        if self.range != range {
            self.range = range;
            self.prepare_range();
        }
        let coefficient = |ms: f32| 1.0 - (-1000.0 * self.hop as f32 / (self.rate * ms)).exp();
        let attack = coefficient(settings.attack_ms);
        let release = coefficient(settings.release_ms);
        let pan = [1.0 - settings.pan.max(0.0), 1.0 + settings.pan.min(0.0)];
        let mask = self.size - 1;
        let fade_step = (self.rate * 0.004).recip();
        let audition_target = if settings.audition { 1.0 } else { 0.0 };

        for (i, (left, right)) in left.iter_mut().zip(right).enumerate() {
            let at = self.position;
            let source_key = key
                .and_then(|(l, r)| Some([*l.get(i)?, *r.get(i)?]))
                .unwrap_or_default();
            if source_key.iter().any(|x| clean(*x) != 0.0) {
                self.key_hold = self.size;
            } else {
                self.key_hold = self.key_hold.saturating_sub(1);
            }
            self.audition_mix += (audition_target - self.audition_mix).clamp(-fade_step, fade_step);
            for (ch, sample) in [left, right].into_iter().enumerate() {
                let processed = self.input[ch][at] + self.correction[ch][at];
                let monitor = self.key[ch][at] + self.monitor_correction[ch][at];
                self.input[ch][at] = clean(*sample);
                self.key[ch][at] = clean(source_key[ch]).clamp(-32.0, 32.0);
                *sample = processed + (monitor - processed) * self.audition_mix;
                self.correction[ch][at] = 0.0;
                self.monitor_correction[ch][at] = 0.0;
            }
            self.position = (at + 1) & mask;
            if self.position % self.hop == 0 {
                let monitor = settings.audition || self.audition_mix > 0.0;
                self.analyze_key(monitor);
                if !settings.freeze {
                    self.update_curve(settings.amount, attack, release);
                }
                self.apply_curve(pan, settings.mid_side);
            }
        }
    }

    fn prepare_range(&mut self) {
        let [low, high] = self.range;
        let resolution = self.rate / self.size as f32;
        for (i, weight) in self.range_weights.iter_mut().enumerate() {
            let hz = i as f32 * resolution;
            let lower = if low <= 20.0 {
                1.0
            } else {
                ((hz - low) / resolution.max(low * 0.15) + 0.5).clamp(0.0, 1.0)
            };
            let upper = if high >= 20_000.0 {
                1.0
            } else {
                ((high - hz) / resolution.max(high * 0.15) + 0.5).clamp(0.0, 1.0)
            };
            *weight = if low < high { lower * upper } else { 0.0 };
        }
        if low > 20.0 {
            self.range_weights[0] = 0.0;
        }
    }

    fn analyze_key(&mut self, audition: bool) {
        self.key_power.fill(0.0);
        if self.key_hold > 0 {
            for (input, output) in self.key.iter().zip(&mut self.monitor_correction) {
                load_window(&mut self.frame, input, &self.window, self.position);
                self.forward
                    .process_with_scratch(&mut self.frame, &mut self.spectrum, &mut self.scratch)
                    .expect("fixed FFT buffer lengths");
                for (power, bin) in self.key_power.iter_mut().zip(&self.spectrum) {
                    *power += bin.norm_sqr() * 0.5;
                }
                if audition && self.range_weights.iter().any(|&value| value < 1.0) {
                    // The delayed dry key is already in the output path. Add only the filter difference.
                    for (bin, &weight) in self.spectrum.iter_mut().zip(&self.range_weights) {
                        *bin *= weight - 1.0;
                    }
                    self.inverse
                        .process_with_scratch(
                            &mut self.spectrum,
                            &mut self.frame,
                            &mut self.scratch,
                        )
                        .expect("spectrum from a real FFT");
                    add_window(output, &self.frame, &self.window, self.position, 1.0);
                }
            }
        }
        self.key_peak =
            self.key_power.iter().copied().fold(0.0, f32::max).sqrt() * self.amplitude_scale;
        for (level, detector) in self.key_levels.iter_mut().zip(&self.detectors) {
            *level = detector.as_ref().map_or(0.0, |(center, bins)| {
                let center = center.at(&self.key_power);
                let peak = bins
                    .clone()
                    .map(|bin| self.key_power[bin])
                    .fold(center, f32::max);
                peak.sqrt() * self.amplitude_scale
            });
        }
    }

    fn update_curve(&mut self, amount: f32, attack: f32, release: f32) {
        let peak = self.key_levels.iter().copied().fold(KEY_KNEE, f32::max);
        for (cut, &level) in self.cuts.iter_mut().zip(&self.key_levels) {
            let level = (level - KEY_FLOOR).max(0.0);
            let prominence = (level / peak).min(1.0).sqrt();
            let drive = level / (level + KEY_KNEE);
            let target = MAX_CUT_DB * amount * drive * prominence;
            *cut += (target - *cut) * if target > *cut { attack } else { release };
            if *cut < MIN_CUT_DB {
                *cut = 0.0;
            }
        }
    }

    fn apply_curve(&mut self, pan: [f32; 2], mid_side: bool) {
        if self.cuts.iter().all(|&d| d == 0.0) || self.range[0] >= self.range[1] {
            return;
        }
        let mask = self.size - 1;
        for (side, weight) in pan.into_iter().enumerate() {
            if weight == 0.0 {
                continue;
            }
            if mid_side {
                let sign = if side == 0 { 1.0 } else { -1.0 };
                for (i, (sample, window)) in self.frame.iter_mut().zip(&self.window).enumerate() {
                    let from = (self.position + i) & mask;
                    *sample = (self.input[0][from] + sign * self.input[1][from]) * 0.5 * window;
                }
            } else {
                load_window(
                    &mut self.frame,
                    &self.input[side],
                    &self.window,
                    self.position,
                );
            }
            self.forward
                .process_with_scratch(&mut self.frame, &mut self.spectrum, &mut self.scratch)
                .expect("fixed FFT buffer lengths");
            for (i, bin) in self.spectrum.iter_mut().enumerate() {
                let db = self.bin_bands[i].at(&self.cuts) * self.range_weights[i] * weight;
                *bin *= 10_f32.powf(-db / 20.0) - 1.0;
            }
            self.inverse
                .process_with_scratch(&mut self.spectrum, &mut self.frame, &mut self.scratch)
                .expect("spectrum from a real FFT");
            if mid_side {
                let right_sign = if side == 0 { 1.0 } else { -1.0 };
                add_window(
                    &mut self.correction[0],
                    &self.frame,
                    &self.window,
                    self.position,
                    1.0,
                );
                add_window(
                    &mut self.correction[1],
                    &self.frame,
                    &self.window,
                    self.position,
                    right_sign,
                );
            } else {
                add_window(
                    &mut self.correction[side],
                    &self.frame,
                    &self.window,
                    self.position,
                    1.0,
                );
            }
        }
    }
}

fn load_window(frame: &mut [f32], input: &[f32], window: &[f32], position: usize) {
    let mask = frame.len() - 1;
    for (i, (dst, w)) in frame.iter_mut().zip(window).enumerate() {
        *dst = input[(position + i) & mask] * w;
    }
}

fn add_window(output: &mut [f32], frame: &[f32], window: &[f32], position: usize, sign: f32) {
    // Four overlapping sqrt-Hann hops sum to two. The real inverse also needs 1/N scaling.
    let normalization = sign * 0.5 / frame.len() as f32;
    let mask = frame.len() - 1;
    for (i, (&sample, &window)) in frame.iter().zip(window).enumerate() {
        output[(position + i) & mask] += sample * window * normalization;
    }
}

fn clean(sample: f32) -> f32 {
    if sample.is_finite() { sample } else { 0.0 }
}
