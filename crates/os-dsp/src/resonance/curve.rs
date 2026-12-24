// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Frequency-domain resonance detection shared by ML EQ and the causal mixer Tame filters.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Soft,
    Hard,
}

#[derive(Clone, Debug)]
pub struct Curve {
    frequency: Vec<f64>,
    resolution: f64,
    history_weight: f64,
    history: Vec<f64>,
    envelope: Vec<f64>,
    detail: Vec<f64>,
    peak_coefficient: Vec<f64>,
    background_coefficient: Vec<f64>,
    tilt: Vec<f64>,
    last: Option<(Mode, f64, f64)>,
}

impl Curve {
    /// Frequencies are ascending, from low to high. Resolution controls the
    /// width of the bidirectional smoothing on the analysis grid.
    pub fn new(frequency: Vec<f64>, resolution: usize, hop_seconds: f64) -> Self {
        let n = frequency.len();
        let tilt = frequency
            .iter()
            .map(|hz| (0.56 + 0.22 * (hz / 24000.).sqrt()).min(0.9))
            .collect();
        Self {
            frequency,
            resolution: resolution as f64,
            history_weight: 0.1_f64.powf(hop_seconds / 0.050),
            history: vec![0.; n],
            envelope: vec![0.; n],
            detail: vec![0.; n],
            peak_coefficient: vec![0.; n],
            background_coefficient: vec![0.; n],
            tilt,
            last: None,
        }
    }

    pub fn reset(&mut self) {
        self.history.fill(0.);
    }

    fn prepare(&mut self, mode: Mode, sharpness: f64, selectivity: f64) {
        if self.last == Some((mode, sharpness, selectivity)) {
            return;
        }
        self.last = Some((mode, sharpness, selectivity));
        let shape = sharpness.clamp(0., 1.).powf(0.7);
        let limit: f64 = if mode == Mode::Soft { 800. } else { 1200. };
        let peak = 15. * (limit / 15.).powf(shape);
        let background = 9. * 20_f64.powf(selectivity.clamp(0., 1.).powi(2));
        let exponent = 1. - 0.01 * 100_f64.powf(shape);
        for (i, &hz) in self.frequency.iter().enumerate() {
            let ratio = 1000. / hz.max(1.);
            let scale = if ratio < 1. {
                ratio.powf(exponent)
            } else {
                ratio
            };
            let coefficient = |corner: f64, cap: f64| {
                let f = scale * corner;
                (-std::f64::consts::TAU * f / (1. + f / cap) / self.resolution).exp()
            };
            self.peak_coefficient[i] = coefficient(peak, limit * 2.);
            self.background_coefficient[i] = coefficient(background, 360.);
        }
    }

    /// Returns linear gain from peak-normalized magnitudes and a per-bin
    /// sensitivity curve. Depth is the detector drive, independent of any cut limit.
    pub fn gain(
        &mut self,
        magnitude: &[f64],
        sensitivity: &[f64],
        mode: Mode,
        depth: f64,
        sharpness: f64,
        selectivity: f64,
    ) -> &[f64] {
        self.evaluate(magnitude, sensitivity, mode, depth, sharpness, selectivity, false)
    }

    /// The FFT EQ has its own output cut limit and can use the full Hard
    /// detector range. The causal mixer has a smaller, bounded filter bank.
    pub fn spectral_hard_gain(
        &mut self,
        magnitude: &[f64],
        sensitivity: &[f64],
        depth: f64,
        sharpness: f64,
        selectivity: f64,
    ) -> &[f64] {
        self.evaluate(magnitude, sensitivity, Mode::Hard, depth, sharpness, selectivity, true)
    }

    #[allow(clippy::too_many_arguments)]
    fn evaluate(
        &mut self,
        magnitude: &[f64],
        sensitivity: &[f64],
        mode: Mode,
        depth: f64,
        sharpness: f64,
        selectivity: f64,
        full_range: bool,
    ) -> &[f64] {
        self.prepare(mode, sharpness, selectivity);
        let peak = magnitude.iter().copied().fold(0., f64::max);
        let floor = peak * 10_f64.powf((30. * selectivity - 90.) / 20.);
        let input_scale = 0.212 * 10_f64.powf((49. + 4.5 * depth) / 20.);
        let soft = mode == Mode::Soft;
        for (i, &amp) in magnitude.iter().enumerate() {
            self.history[i] =
                self.history[i] * self.history_weight + amp.max(floor) * (1. - self.history_weight);
            let x = self.history[i] * input_scale;
            self.detail[i] = if soft { x.ln_1p() } else { x };
        }
        self.envelope.copy_from_slice(&self.detail);
        smooth(&mut self.envelope, &self.background_coefficient);
        if soft {
            smooth(&mut self.envelope, &self.background_coefficient);
        }
        for (peak, base) in self.detail.iter_mut().zip(&self.envelope) {
            *peak -= *base;
        }
        smooth(&mut self.detail, &self.peak_coefficient);
        for (i, peak) in self.detail.iter_mut().enumerate() {
            // The bound keeps control changes and non-musical input from
            // overflowing the exponential before the downstream depth limit.
            let v = peak.clamp(0., if full_range { 1e9 } else { 32. });
            *peak = if soft {
                ((v * self.tilt[i]).exp_m1() * sensitivity[i]).ln_1p()
            } else {
                let contrast = if full_range {
                    // Taper small excesses over the local contour. This limits
                    // reduction on texture without a second per-bin gate.
                    v / (v + 0.35 * self.envelope[i] + 1e-12)
                } else {
                    1.
                };
                v.powf(self.tilt[i]) * sensitivity[i] * contrast
            };
        }
        smooth(&mut self.detail, &self.peak_coefficient);
        smooth(&mut self.detail, &self.peak_coefficient);
        for x in &mut self.detail {
            *x = if soft {
                (-0.7 * *x).exp()
            } else {
                (1. + *x).sqrt().recip()
            };
        }
        &self.detail
    }
}

fn smooth(values: &mut [f64], coefficients: &[f64]) {
    let mut state = 0.;
    for (x, &a) in values.iter_mut().zip(coefficients) {
        state = state * a + *x * (1. - a);
        *x = state;
    }
    for i in (1..values.len().saturating_sub(1)).rev() {
        let a = coefficients[i];
        state = state * a + values[i] * (1. - a);
        values[i] = state;
    }
}
