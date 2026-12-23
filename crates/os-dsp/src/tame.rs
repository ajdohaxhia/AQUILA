// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Original causal resonance suppressor. No FFT buffering, look-ahead or audio-thread allocation.
//! Detectors see the unprocessed stereo signal; linked, bounded dynamic notches run in series.
use crate::resonance::{Curve, Mode};

const BANDS: usize = 72;
const HOP: u32 = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Profile {
    Mixer,
    Vocal,
    Guitar,
}

#[derive(Clone, Debug)]
pub(crate) struct Tame {
    bands: [Band; BANDS],
    amount: f32,
    fast: f32,
    slow: f32,
    tick: u32,
    active: bool,
    contour: Curve,
    mode: Mode,
    detector: f32,
    fast_coeff: f32,
    slow_coeff: f32,
    knob_coeff: f32,
}

impl Tame {
    pub(crate) fn new(rate: u32) -> Self {
        Self::with_profile(rate, Profile::Mixer)
    }

    fn with_profile(rate: u32, profile: Profile) -> Self {
        let rate = rate.max(1) as f32;
        let coefficient = |seconds: f32| 1. - (-1. / (rate * seconds)).exp();
        let bands: [Band; BANDS] = std::array::from_fn(|i| Band::new(i, rate, profile));
        let contour = Curve::new(
            bands.iter().map(|b| f64::from(b.hz)).collect(),
            512,
            f64::from(HOP) / f64::from(rate),
        );
        Self {
            bands,
            amount: 0.,
            fast: 0.,
            slow: 0.,
            tick: 0,
            active: false,
            contour,
            mode: Mode::Soft,
            detector: coefficient(if profile == Profile::Vocal { 0.009 } else { 0.012 }),
            fast_coeff: coefficient(0.001),
            slow_coeff: coefficient(0.030),
            knob_coeff: coefficient(0.020),
        }
    }

    pub(crate) fn set_hard(&mut self, hard: bool) {
        self.mode = if hard { Mode::Hard } else { Mode::Soft };
    }

    fn engage(&mut self, amount: f32) -> bool {
        // Reset once after the bypass fade: no stale filter tails on reactivation.
        if amount == 0. && self.amount < 1e-5 {
            if self.active && self.bands.iter().any(|band| band.depth >= 1e-5) {
                return true;
            }
            if self.active {
                self.reset();
            }
            return false;
        }
        self.active = true;
        true
    }

    fn reset(&mut self) {
        for b in &mut self.bands {
            b.reset();
        }
        self.contour.reset();
        self.fast = 0.;
        self.slow = 0.;
        self.tick = 0;
        self.amount = 0.;
        self.active = false;
    }

    pub(crate) fn process(&mut self, buffer: &mut [f32], amount: f32) {
        if !self.engage(amount) {
            return;
        }
        for frame in buffer.chunks_exact_mut(2) {
            frame.copy_from_slice(&self.frame([frame[0], frame[1]], amount));
        }
    }

    fn frame(&mut self, input: [f32; 2], amount: f32) -> [f32; 2] {
        self.amount += (amount - self.amount) * self.knob_coeff;
        let power = (input[0] * input[0] + input[1] * input[1]) * 0.5;
        self.fast += (power - self.fast) * self.fast_coeff;
        self.slow += (power - self.slow) * self.slow_coeff;
        for b in &mut self.bands {
            let y = b.filter(input, false);
            let energy = (y[0] * y[0] + y[1] * y[1]) * 0.5;
            b.power += (energy - b.power) * self.detector;
        }
        if self.tick == 0 {
            self.detect();
        }
        self.tick = (self.tick + 1) % HOP;
        let mut output = input;
        for b in &mut self.bands {
            if b.goal == 0. && b.depth == 0. {
                continue;
            }
            b.depth += (b.goal - b.depth)
                * if b.goal > b.depth {
                    b.attack
                } else {
                    b.release
                };
            if b.goal == 0. && b.depth < 1e-5 {
                b.depth = 0.;
                b.audio = [[0.; 2]; 2];
                continue;
            }
            let band = b.filter(output, true);
            // Each notch is bounded. The cut budget also limits overlapping notches.
            for c in 0..2 {
                output[c] -= band[c] * b.depth;
            }
        }
        output
    }

    fn detect(&mut self) {
        let protection = (4. * self.slow / (self.fast + 1e-20)).min(1.);
        // On this coarse grid, a broad filter-bank ridge can look like several
        // narrow peaks. Require local contrast against the noise-normalized shoulders.
        let levels = self
            .bands
            .map(|b| 10. * (b.power * b.normalization + 1e-20).log10());
        let cuts: [f32; BANDS] = {
            let magnitude = self.bands.map(|b| f64::from((2. * b.power).sqrt()));
            let gain = self.contour.gain(
                &magnitude,
                &[2.8; BANDS],
                self.mode,
                f64::from(self.amount) * 11. - 3.6,
                0.46,
                0.36,
            );
            std::array::from_fn(|i| {
                if !(4..BANDS - 4).contains(&i) {
                    return 0.;
                }
                let db = (-20. * gain[i].max(1e-9).log10()).clamp(0., 18.) as f32;
                let shoulders =
                    (levels[i - 4] + levels[i - 3] + levels[i + 3] + levels[i + 4]) * 0.25;
                let contrast = levels[i] - shoulders;
                let prominence = ((contrast - 4.) / 8.).clamp(0., 1.);
                let ridge = (levels[i - 1].max(levels[i + 1]) - levels[i]).max(0.);
                db * prominence * protection * self.bands[i].focus / (1. + 0.12 * ridge)
            })
        };
        let depth = self.amount.sqrt();
        let budget = 12. + 12. * self.amount;
        for i in 0..BANDS {
            // Limit overlapping cuts to avoid hollowing out a cluster of harmonics.
            let total: f32 = cuts[i.saturating_sub(2)..(i + 3).min(BANDS)].iter().sum();
            let db = cuts[i] * depth * (budget / total.max(budget));
            self.bands[i].goal = 1. - 10f32.powf(-db / 20.);
        }
    }
    pub(crate) fn reduction(&self) -> f32 {
        if !self.active {
            return 0.;
        }
        let deepest = self.bands.iter().map(|band| band.depth).fold(0., f32::max);
        -20. * (1. - deepest).max(0.001).log10()
    }
}

/// Adaptive upper-mid and treble reduction with zero added delay.
pub struct StripDeharsh(Tame);

impl StripDeharsh {
    pub fn vocal(rate: u32) -> Self {
        Self(Tame::with_profile(rate, Profile::Vocal))
    }

    pub fn guitar(rate: u32) -> Self {
        Self(Tame::with_profile(rate, Profile::Guitar))
    }

    pub fn reduction(&self) -> f32 {
        self.0.reduction()
    }

    pub fn reset(&mut self) {
        self.0.reset();
    }

    pub fn process_frame(&mut self, frame: &mut [f32; 2], amount: f32) {
        if self.0.engage(amount) {
            *frame = self.0.frame(*frame, amount);
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Band {
    hz: f32,
    b0: f32,
    a1: f32,
    a2: f32,
    detector: [[f32; 2]; 2],
    audio: [[f32; 2]; 2],
    power: f32,
    normalization: f32,
    focus: f32,
    attack: f32,
    release: f32,
    depth: f32,
    goal: f32,
}
impl Band {
    fn new(i: usize, rate: f32, profile: Profile) -> Self {
        let (low, high, width): (f32, f32, f32) = match profile {
            Profile::Mixer => (100., 18000., 20.),
            Profile::Vocal => (700., 15000., 30.),
            Profile::Guitar => (360., 14000., 24.),
        };
        let high = high.min(rate * 0.40);
        let low = low.min(high / 4.);
        let hz = low * (high / low).powf(i as f32 / (BANDS - 1) as f32);
        let w = 2. * std::f32::consts::PI * hz / rate;
        let (sn, cs) = w.sin_cos();
        let alpha = sn / width;
        let time_scale = (3500. / hz).sqrt().clamp(0.55, 1.55);
        let coefficient = |seconds: f32| 1. - (-1. / (rate * seconds * time_scale)).exp();
        Self {
            hz,
            b0: alpha / (1. + alpha),
            a1: -2. * cs / (1. + alpha),
            a2: (1. - alpha) / (1. + alpha),
            // Exact integrated digital bandpass noise gain, not an analog Hz approximation.
            normalization: (1. + alpha) / alpha.max(1e-10),
            focus: match profile {
                Profile::Mixer => ((hz - 170.) / 155.).clamp(0., 1.),
                Profile::Vocal => ((hz - 1100.) / 850.).clamp(0., 1.) * ((12500. - hz) / 3000.).clamp(0., 1.),
                Profile::Guitar => ((hz - 650.) / 650.).clamp(0., 1.) * ((11000. - hz) / 3000.).clamp(0., 1.),
            },
            attack: coefficient(0.007),
            release: coefficient(0.090),
            detector: [[0.; 2]; 2],
            audio: [[0.; 2]; 2],
            power: 0.,
            depth: 0.,
            goal: 0.,
        }
    }
    fn reset(&mut self) {
        self.detector = [[0.; 2]; 2];
        self.audio = [[0.; 2]; 2];
        self.power = 0.;
        self.depth = 0.;
        self.goal = 0.;
    }
    fn filter(&mut self, input: [f32; 2], audio: bool) -> [f32; 2] {
        let states = if audio {
            &mut self.audio
        } else {
            &mut self.detector
        };
        std::array::from_fn(|c| {
            let z = &mut states[c];
            let y = self.b0 * input[c] + z[0];
            z[0] = -self.a1 * y + z[1];
            z[1] = -self.b0 * input[c] - self.a2 * y;
            // Suppress denormals when an active strip receives a long silent tail.
            for v in z {
                if v.abs() < 1e-20 {
                    *v = 0.;
                }
            }
            y
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn signal(rate: u32, seconds: f32, resonance: f32) -> Vec<f32> {
        let mut seed = 1234567u32;
        (0..(rate as f32 * seconds) as usize)
            .flat_map(|n| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let noise = (seed as f64 / u32::MAX as f64 * 2. - 1.) as f32 * 0.08;
                let x = noise
                    + 0.22 * (std::f32::consts::TAU * resonance * n as f32 / rate as f32).sin();
                [x, x]
            })
            .collect()
    }
    fn energy(x: &[f32]) -> f64 {
        x.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>() / x.len() as f64
    }
    fn amplitude(x: &[f32], hz: f32, rate: u32) -> f64 {
        let (mut re, mut im) = (0., 0.);
        for (i, f) in x.chunks_exact(2).enumerate() {
            let phase = std::f64::consts::TAU * hz as f64 * i as f64 / rate as f64;
            re += f[0] as f64 * phase.cos();
            im += f[0] as f64 * phase.sin();
        }
        (re * re + im * im).sqrt() / (x.len() / 2) as f64 * 2.
    }
    #[test]
    fn tame_selectivity_level_and_rates() {
        for rate in [44100, 48000, 96000] {
            for hz in [330., 777., 2300., 6100., 10500.] {
                let dry = signal(rate, 0.6, hz);
                let mut wet = dry.clone();
                Tame::new(rate).process(&mut wet, 1.);
                let start = rate as usize / 2;
                let ratio = amplitude(&wet[start..], hz, rate) / amplitude(&dry[start..], hz, rate);
                eprintln!(
                    "TAME {rate}Hz resonance {hz}Hz: {:.2} dB",
                    20. * ratio.log10()
                );
                assert!(ratio < 0.55, "missed resonance {hz} @ {rate}: {ratio}");
                assert!(ratio > 0.1, "excessive cut");
                assert!(wet.iter().all(|x| x.is_finite()));
                assert!(wet.chunks_exact(2).all(|f| f[0] == f[1]));
                let mut quiet: Vec<_> = dry.iter().map(|x| x * 0.01).collect();
                Tame::new(rate).process(&mut quiet, 1.);
                let quiet_ratio = amplitude(&quiet[start..], hz, rate)
                    / (0.01 * amplitude(&dry[start..], hz, rate));
                assert!(
                    quiet_ratio > ratio,
                    "quiet resonances should be cut less: {quiet_ratio} <= {ratio}"
                );
            }
        }
    }
    #[test]
    fn tame_noise_transients_stereo_and_bypass() {
        let dry = signal(48000, 1., 0.);
        let mut wet = dry.clone();
        Tame::new(48000).process(&mut wet, 1.);
        let db = 10. * (energy(&wet[48000..]) / energy(&dry[48000..])).log10();
        eprintln!("Broadband noise change: {db:.3} dB");
        assert!(db > -0.7, "broadband signal dulled");
        let mut impulse = vec![0.; 9600];
        impulse[0] = 1.;
        impulse[1] = -1.;
        let dry_impulse = impulse.clone();
        Tame::new(48000).process(&mut impulse, 1.);
        assert_eq!(impulse[0], 1.);
        assert_eq!(impulse[1], -1.);
        assert!(
            impulse
                .iter()
                .zip(&dry_impulse)
                .map(|(a, b)| (a - b).abs())
                .fold(0f32, f32::max)
                < 0.002
        );
        let mono = signal(48000, 0.5, 3000.);
        let mut stereo = mono.clone();
        for f in stereo.chunks_exact_mut(2) {
            f[1] = -f[0] * 0.3;
        }
        let mut processor = Tame::new(48000);
        processor.process(&mut stereo, 1.);
        assert!(
            stereo
                .chunks_exact(2)
                .all(|f| (f[1] + f[0] * 0.3).abs() < 2e-5)
        );
        let mut fading = signal(48000, 3., 3000.);
        processor.process(&mut fading, 0.);
        let mut bypass = mono.clone();
        processor.process(&mut bypass, 0.);
        assert_eq!(bypass, mono);
        let mut fresh = mono.clone();
        let mut restarted = mono.clone();
        Tame::new(48000).process(&mut fresh, 1.);
        processor.process(&mut restarted, 1.);
        assert_eq!(fresh, restarted, "bypass must discard old detector history");
    }
    #[test]
    fn tame_reduces_the_ridge_without_taking_the_bass_or_adjacent_tone() {
        let rate = 48000;
        let mut dry = signal(rate, 0.6, 3300.);
        for (i, frame) in dry.chunks_exact_mut(2).enumerate() {
            let phase = std::f64::consts::TAU * i as f64 / f64::from(rate);
            let bed = (0.09 * (180. * phase).sin() + 0.018 * (2760. * phase).sin()) as f32;
            frame[0] += bed;
            frame[1] += bed;
        }
        let mut wet = dry.clone();
        Tame::new(rate).process(&mut wet, 0.6);
        let start = rate as usize / 2;
        let ratio = |hz| amplitude(&wet[start..], hz, rate) / amplitude(&dry[start..], hz, rate);
        assert!(ratio(3300.) < 0.75, "resonance was missed");
        assert!(ratio(180.) > 0.90, "bass was dulled");
        assert!(ratio(2760.) > 0.85, "quieter adjacent tone was cut");
    }

    #[test]
    fn tame_mode_changes_reduction_with_no_added_delay() {
        let rate = 48000;
        let dry = signal(rate, 0.6, 3300.);
        let mut soft = dry.clone();
        let mut hard = dry.clone();
        let mut processor = Tame::new(rate);
        processor.process(&mut soft, 0.6);
        let mut processor = Tame::new(rate);
        processor.set_hard(true);
        processor.process(&mut hard, 0.6);
        let start = rate as usize / 2;
        let soft_level = amplitude(&soft[start..], 3300., rate);
        let hard_level = amplitude(&hard[start..], 3300., rate);
        assert!(
            hard_level < soft_level * 0.92,
            "Soft {soft_level}, Hard {hard_level}"
        );
        assert_eq!(&hard[..2], &dry[..2]);
    }

    #[test]
    fn tame_blocks_inherit_and_automation() {
        use crate::channel_strip::ChannelStrip;
        let dry = signal(48000, 0.8, 2800.);
        let mut whole = dry.clone();
        Tame::new(48000).process(&mut whole, 0.7);
        let mut chunks = dry.clone();
        let mut c = Tame::new(48000);
        for block in chunks.chunks_mut(254) {
            c.process(block, 0.7);
        }
        assert_eq!(whole, chunks, "host block size must not change detection");
        let mut c = ChannelStrip::new([0, 0, 0, 0, 45874, 0], 48000);
        let mut first = dry[..10000].to_vec();
        c.tame(&mut first);
        let mut replacement = ChannelStrip::new([0, 0, 0, 0, 45874, 0], 48000);
        replacement.inherit(&c);
        let mut a = dry[10000..].to_vec();
        let mut b = a.clone();
        c.tame(&mut a);
        replacement.tame(&mut b);
        assert_eq!(a, b);
        for (i, block) in a.chunks_mut(128).enumerate() {
            replacement.automate(4, if i % 2 == 0 { 0. } else { 1. });
            replacement.tame(block);
        }
        assert!(a.iter().all(|x| x.is_finite() && x.abs() < 1.));
    }
    #[test]
    #[ignore = "manual bounded CPU measurement"]
    fn tame_cpu_measurement() {
        let input = signal(48000, 1., 2700.);
        let start = std::time::Instant::now();
        for _ in 0..32 {
            let mut b = input.clone();
            Tame::new(48000).process(&mut b, 0.7);
            std::hint::black_box(b);
        }
        eprintln!(
            "32 active TAME strips x 1 second, serial CPU: {:?}",
            start.elapsed()
        );
    }
}
