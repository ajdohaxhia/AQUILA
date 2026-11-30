// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Bass-band overlap measurements for two aligned, post-fader stereo stems.
//! A report estimates shared energy, not perceptual masking.

use crate::tone::Fft;
use std::{f64::consts::TAU, ops::Range};

const EDGES_HZ: [f32; 10] = [35.0, 44.1, 55.6, 70.0, 88.2, 111.1, 140.0, 176.4, 222.2, 250.0];
const BAND_COUNT: usize = EDGES_HZ.len() - 1;
const FRAME_WINDOWS_PER_SECOND: usize = 8;
const MIN_ACTIVE_POWER: f64 = 1e-6;
const MIN_ACTIVE_SHARE: f64 = 0.02;
const MIN_SHARED_WINDOWS: u64 = 2;
const MIN_OVERLAP: f32 = 0.25;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BandOverlap {
    pub frequency_hz: f32,
    pub width_octaves: f32,
    /// Mean energy over the analysed window sequence, in dBFS RMS.
    pub source_dbfs: f32,
    /// Mean energy over the analysed window sequence, in dBFS RMS.
    pub target_dbfs: f32,
    /// Jointly active windows divided by the active windows of the more intermittent stem.
    pub overlap: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BandReport {
    /// Low to high, with a quiet floor of -120 dBFS for display and JSON.
    pub bands: Vec<BandOverlap>,
    /// The strongest sufficiently persistent shared band.
    pub candidate: Option<BandOverlap>,
}

pub struct BandAnalysis {
    window_frames: usize,
    source: Vec<f32>,
    target: Vec<f32>,
    spectrum: WindowSpectrum,
    bands: [BandEnergy; BAND_COUNT],
    window_count: u64,
}

impl BandAnalysis {
    pub fn new(rate: u32) -> Result<Self, String> {
        if !(8_000..=384_000).contains(&rate) {
            return Err("The Mix Lens sample rate is outside 8000–384000 Hz.".into());
        }
        let window_frames = rate as usize / FRAME_WINDOWS_PER_SECOND;
        Ok(Self {
            window_frames,
            source: Vec::with_capacity(2 * window_frames),
            target: Vec::with_capacity(2 * window_frames),
            spectrum: WindowSpectrum::new(rate, window_frames),
            bands: [BandEnergy::default(); BAND_COUNT],
            window_count: 0,
        })
    }

    /// Feed matching interleaved stereo frames, with arbitrary block boundaries.
    pub fn feed(&mut self, mut source: &[f32], mut target: &[f32]) -> Result<(), String> {
        if source.len() != target.len() || !source.len().is_multiple_of(2) {
            return Err("Mix Lens needs aligned stereo frames from both tracks.".into());
        }
        if source.iter().chain(target).any(|sample| !sample.is_finite()) {
            return Err("A selected Mix Lens track returned invalid audio.".into());
        }

        while !source.is_empty() {
            let take = (2 * self.window_frames - self.source.len()).min(source.len());
            self.source.extend_from_slice(&source[..take]);
            self.target.extend_from_slice(&target[..take]);
            source = &source[take..];
            target = &target[take..];
            if self.source.len() == 2 * self.window_frames {
                self.measure_window();
            }
        }
        Ok(())
    }

    pub fn finish(mut self) -> BandReport {
        let remaining_frames = self.source.len() / 2;
        if remaining_frames >= self.window_frames / 2 {
            self.spectrum.set_window(remaining_frames);
            self.measure_window();
        }

        let mut candidate = None;
        let mut best_score = 0.0;
        let bands = self
            .bands
            .into_iter()
            .enumerate()
            .map(|(index, energy)| {
                let band = energy.report(index, self.window_count);
                let score = energy.shared_power * f64::from(band.overlap);
                if energy.shared_windows >= MIN_SHARED_WINDOWS && band.overlap >= MIN_OVERLAP && score > best_score {
                    candidate = Some(band);
                    best_score = score;
                }
                band
            })
            .collect();

        BandReport { bands, candidate }
    }

    fn measure_window(&mut self) {
        let (source, source_floor) = self.spectrum.evaluate(&self.source);
        let (target, target_floor) = self.spectrum.evaluate(&self.target);
        for (index, band) in self.bands.iter_mut().enumerate() {
            let source_power = source[index];
            let target_power = target[index];
            let source_active = source_power >= source_floor;
            let target_active = target_power >= target_floor;
            band.source_power += source_power;
            band.target_power += target_power;
            band.source_windows += u64::from(source_active);
            band.target_windows += u64::from(target_active);
            if source_active && target_active {
                band.shared_windows += 1;
                band.shared_power += source_power.min(target_power);
            }
        }

        self.window_count += 1;
        self.source.clear();
        self.target.clear();
    }
}

#[derive(Clone, Copy, Default)]
struct BandEnergy {
    source_power: f64,
    target_power: f64,
    shared_power: f64,
    source_windows: u64,
    target_windows: u64,
    shared_windows: u64,
}

impl BandEnergy {
    fn report(self, index: usize, window_count: u64) -> BandOverlap {
        let low = EDGES_HZ[index];
        let high = EDGES_HZ[index + 1];
        let dbfs = |power: f64| (10.0 * (power / window_count.max(1) as f64).max(1e-12).log10()) as f32;
        BandOverlap {
            frequency_hz: (low * high).sqrt(),
            width_octaves: (high / low).log2(),
            source_dbfs: dbfs(self.source_power),
            target_dbfs: dbfs(self.target_power),
            overlap: self.shared_windows as f32 / self.source_windows.min(self.target_windows).max(1) as f32,
        }
    }
}

struct WindowSpectrum {
    fft: Fft,
    bins: [Range<usize>; BAND_COUNT],
    window: Vec<f32>,
    window_energy: f64,
    real: Vec<f32>,
    imag: Vec<f32>,
}

impl WindowSpectrum {
    fn new(rate: u32, frames: usize) -> Self {
        let size = frames.next_power_of_two();
        let first_bin = |edge: f32| (f64::from(edge) * size as f64 / f64::from(rate)).ceil() as usize;
        let mut spectrum = Self {
            fft: Fft::new(size),
            bins: std::array::from_fn(|index| first_bin(EDGES_HZ[index])..first_bin(EDGES_HZ[index + 1])),
            window: Vec::with_capacity(frames),
            window_energy: 0.0,
            real: vec![0.0; size],
            imag: vec![0.0; size],
        };
        spectrum.set_window(frames);
        spectrum
    }

    fn set_window(&mut self, frames: usize) {
        self.window.clear();
        // Scale the FFT input so even unusually large finite samples cannot overflow it.
        let scale = 0.25 / self.real.len() as f64;
        self.window.extend((0..frames).map(|frame| {
            let phase = TAU * (frame as f64 + 0.5) / frames as f64;
            (scale * (0.5 - 0.5 * phase.cos())) as f32
        }));
        self.window_energy = self.window.iter().map(|&sample| f64::from(sample).powi(2)).sum();
    }

    fn evaluate(&mut self, audio: &[f32]) -> ([f64; BAND_COUNT], f64) {
        let mut bands = [0.0; BAND_COUNT];
        let mut total = 0.0;
        let norm = 1.0 / (self.real.len() as f64 * self.window_energy);
        for channel in 0..2 {
            self.real.fill(0.0);
            self.imag.fill(0.0);
            for ((frame, &weight), value) in audio.chunks_exact(2).zip(&self.window).zip(&mut self.real) {
                *value = frame[channel] * weight;
                total += f64::from(*value).powi(2);
            }
            self.fft.run(&mut self.real, &mut self.imag);
            for (band, range) in bands.iter_mut().zip(&self.bins) {
                let power: f64 = range
                    .clone()
                    .map(|bin| f64::from(self.real[bin]).powi(2) + f64::from(self.imag[bin]).powi(2))
                    .sum();
                // The one-sided spectrum doubles positive bins; the stereo mean halves them.
                *band += power * norm;
            }
        }
        let total_power = 0.5 * total / self.window_energy;
        // Ignore leakage and low-level hum in an otherwise loud window.
        (bands, MIN_ACTIVE_POWER.max(total_power * MIN_ACTIVE_SHARE))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    const RATE: u32 = 48_000;

    fn tone(hz: f32, frames: usize, gain: impl Fn(usize) -> f32, right: f32) -> Vec<f32> {
        (0..frames)
            .flat_map(|frame| {
                let sample = gain(frame) * (TAU * hz * frame as f32 / RATE as f32).sin();
                [sample, right * sample]
            })
            .collect()
    }

    fn measure(source: &[f32], target: &[f32]) -> BandReport {
        let mut bands = BandAnalysis::new(RATE).unwrap();
        bands.feed(source, target).unwrap();
        bands.finish()
    }

    #[test]
    fn coincident_stereo_energy_identifies_the_shared_band() {
        let source = tone(80.0, RATE as usize, |_| 0.4, 1.0);
        let target = tone(80.0, RATE as usize, |_| 0.2, -1.0);
        let band = measure(&source, &target).candidate.unwrap();
        assert!((band.frequency_hz - 80.0).abs() < 8.0, "{band:?}");
        assert!((band.source_dbfs - (-11.0)).abs() < 2.0, "{band:?}");
        assert!((band.target_dbfs - (-17.0)).abs() < 2.0, "{band:?}");
        assert!((0.95..=1.0).contains(&band.overlap), "{band:?}");
    }

    #[test]
    fn separated_signals_do_not_suggest_a_band() {
        let half = RATE as usize / 2;
        let source = tone(80.0, RATE as usize, |frame| if frame < half { 0.5 } else { 0.0 }, 1.0);
        let target = tone(80.0, RATE as usize, |frame| if frame >= half { 0.5 } else { 0.0 }, 1.0);
        assert!(measure(&source, &target).candidate.is_none());
    }

    #[test]
    fn intermittent_kick_can_overlap_a_sustained_bass() {
        let source = tone(80.0, RATE as usize, |frame| if (frame % 12_000) < 2_400 { 0.5 } else { 0.0 }, 1.0);
        let target = tone(80.0, RATE as usize, |_| 0.5, 1.0);
        assert!(measure(&source, &target).candidate.is_some());
    }

    #[test]
    fn silence_and_energy_outside_the_search_do_not_suggest_a_band() {
        let silence = vec![0.0; RATE as usize * 2];
        let high = tone(880.0, RATE as usize, |_| 0.5, 1.0);
        let low = tone(80.0, RATE as usize, |_| 0.5, 1.0);
        assert!(measure(&silence, &low).candidate.is_none());
        assert!(measure(&high, &high).candidate.is_none());
        assert!(measure(&high, &low).candidate.is_none());
        assert!(measure(&low[..2_000], &low[..2_000]).candidate.is_none());
    }

    #[test]
    fn blocks_are_independent_of_the_callers_chunk_size() {
        let signal = tone(88.0, RATE as usize + 3_013, |_| 0.5, 1.0);
        let mut bands = BandAnalysis::new(RATE).unwrap();
        for chunk in signal.chunks(1_014) {
            bands.feed(chunk, chunk).unwrap();
        }
        assert_eq!(measure(&signal, &signal), bands.finish());
    }

    #[test]
    fn invalid_input_does_not_advance_analysis() {
        assert!(BandAnalysis::new(0).is_err());
        let signal = tone(80.0, RATE as usize, |_| 0.5, 1.0);
        let mut bands = BandAnalysis::new(RATE).unwrap();
        assert!(bands.feed(&[0.0], &[0.0]).is_err());
        assert!(bands.feed(&[0.0; 2], &[0.0; 4]).is_err());
        assert!(bands.feed(&[0.0, f32::NAN], &[0.0; 2]).is_err());
        assert!(bands.feed(&[0.0; 2], &[f32::INFINITY, 0.0]).is_err());
        bands.feed(&signal, &signal).unwrap();
        assert_eq!(measure(&signal, &signal), bands.finish());
    }
}
