// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::f32::consts::{LN_2, PI};

pub(crate) const FREQUENCY: (f32, f32) = (30., 12_000.);
pub(crate) const WIDTH: (f32, f32) = (0.25, 3.);
pub(crate) const THRESHOLD: (f32, f32) = (-72., 0.);
pub(crate) const DEPTH: (f32, f32) = (0., 12.);
pub(crate) const ATTACK: (f32, f32) = (1., 100.);
pub(crate) const RELEASE: (f32, f32) = (10., 1000.);

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Settings {
    pub frequency: f32,
    pub width: f32,
    pub threshold: f32,
    pub depth: f32,
    pub attack: f32,
    pub release: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { frequency: 80., width: 1., threshold: -30., depth: 3., attack: 10., release: 120. }
    }
}

pub(crate) fn in_range(value: f32, (min, max): (f32, f32), default: f32) -> f32 {
    if value.is_finite() { value.clamp(min, max) } else { default }
}

#[derive(Clone, Copy)]
struct Coefficients {
    g: f32,
    damping: f32,
}

impl Coefficients {
    fn new(rate: f32, settings: Settings) -> Self {
        Self {
            g: (PI * (settings.frequency / rate).min(0.45)).tan(),
            damping: 2. * (settings.width * LN_2 * 0.5).sinh(),
        }
    }

    fn approach(&mut self, target: Self, step: f32) {
        self.g += (target.g - self.g) * step;
        self.damping += (target.damping - self.damping) * step;
    }
}

struct BandPass {
    a1: f32,
    a2: f32,
    a3: f32,
    damping: f32,
}

impl From<Coefficients> for BandPass {
    fn from(Coefficients { g, damping }: Coefficients) -> Self {
        let a1 = (1. + g * (g + damping)).recip();
        let a2 = g * a1;
        Self { a1, a2, a3: g * a2, damping }
    }
}

#[derive(Default)]
struct Integrators {
    band: f32,
    low: f32,
}

impl Integrators {
    /// Trapezoidal state-variable filter. Scaling the band output by damping gives unity at the center frequency.
    fn band(&mut self, input: f32, filter: &BandPass) -> f32 {
        let difference = input - self.low;
        let band = filter.a1 * self.band + filter.a2 * difference;
        let low = self.low + filter.a2 * self.band + filter.a3 * difference;
        self.band = 2. * band - self.band;
        self.low = 2. * low - self.low;
        band * filter.damping
    }
}

fn coefficient(rate: f32, ms: f32) -> f32 {
    -(-1000. / (rate * ms)).exp_m1()
}

pub(crate) struct Ducker {
    rate: f32,
    settings: Settings,
    target: Coefficients,
    filter: Coefficients,
    threshold_power: f32,
    depth: f32,
    attack: f32,
    release: f32,
    smoothing: f32,
    input: [Integrators; 2],
    sidechain: [Integrators; 2],
    envelope: f32,
    amount: f32,
}

impl Ducker {
    pub(crate) fn new(rate: f32, settings: Settings) -> Self {
        let filter = Coefficients::new(rate, settings);
        Self {
            rate,
            settings,
            target: filter,
            filter,
            threshold_power: 10_f32.powf(settings.threshold * 0.1),
            depth: 1. - 10_f32.powf(-settings.depth * 0.05),
            attack: coefficient(rate, settings.attack),
            release: coefficient(rate, settings.release),
            smoothing: coefficient(rate, 5.),
            input: Default::default(),
            sidechain: Default::default(),
            envelope: 0.,
            amount: 0.,
        }
    }

    pub(crate) fn reset(&mut self) {
        *self = Self::new(self.rate, self.settings);
    }

    pub(crate) fn configure(&mut self, settings: Settings) {
        if self.settings == settings {
            return;
        }
        self.settings = settings;
        self.target = Coefficients::new(self.rate, settings);
        self.threshold_power = 10_f32.powf(settings.threshold * 0.1);
        self.depth = 1. - 10_f32.powf(-settings.depth * 0.05);
        self.attack = coefficient(self.rate, settings.attack);
        self.release = coefficient(self.rate, settings.release);
    }

    fn detect(&mut self, left: f32, right: f32, filter: &BandPass) {
        let valid = |sample: f32| if sample.is_finite() { sample.clamp(-16., 16.) } else { 0. };
        let left = self.sidechain[0].band(valid(left), filter);
        let right = self.sidechain[1].band(valid(right), filter);
        let power = (left * left + right * right) * 0.5;
        let step = if power > self.envelope { self.attack } else { self.release };
        self.envelope += (power - self.envelope) * step;
        if self.envelope < 1e-20 {
            self.envelope = 0.;
        }
        // Full depth is reached 12 dB above threshold.
        let target = if self.envelope > self.threshold_power {
            let over = (self.envelope / self.threshold_power).log10();
            self.depth * (over / 1.2).min(1.)
        } else {
            0.
        };
        self.amount += (target - self.amount) * self.smoothing;
        if self.amount < 1e-7 {
            self.amount = 0.;
        }
    }

    pub(crate) fn process(&mut self, left: &mut [f32], right: &mut [f32], key: Option<(&[f32], &[f32])>) {
        let key = key.filter(|(a, b)| a.len() == left.len() && b.len() == left.len());
        if key.is_none() {
            self.sidechain = Default::default();
            self.envelope = 0.;
            self.amount = 0.;
        }
        for (frame, (left, right)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
            self.filter.approach(self.target, self.smoothing);
            let filter = BandPass::from(self.filter);
            if let Some((a, b)) = key {
                self.detect(a[frame], b[frame], &filter);
            }
            for (sample, state) in [left, right].into_iter().zip(&mut self.input) {
                if !sample.is_finite() {
                    *state = Integrators::default();
                    continue;
                }
                let band = state.band(*sample, &filter);
                if self.amount > 0. {
                    *sample -= self.amount * band;
                }
            }
        }
    }
}
