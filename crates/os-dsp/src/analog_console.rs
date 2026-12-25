// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Low-latency, original console coloration for mixer channels and the summed bus.
use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub drive: f32,
    pub mix: f32,
    pub variation: f32,
    pub width: f32,
    pub bus: bool,
}

#[derive(Clone, Debug)]
pub struct Console {
    target: Settings,
    mix: f32,
    drive: f32,
    width: f32,
    variation: f32,
    step: f32,
    tilt_step: f32,
    dc_step: f32,
    low: [f32; 2],
    dc: [f32; 2],
    activity: f32,
}

impl Default for Console {
    fn default() -> Self {
        Self::new(48000, None)
    }
}

impl Console {
    pub fn new(rate: u32, settings: Option<Settings>) -> Self {
        let rate = rate.max(1) as f32;
        let target = settings.unwrap_or(Settings {
            drive: 0.0,
            mix: 0.0,
            variation: 0.0,
            width: 1.0,
            bus: false,
        });
        Self {
            target,
            mix: target.mix,
            drive: target.drive,
            width: target.width,
            variation: target.variation,
            step: 1.0 - (-1.0 / (0.008 * rate)).exp(),
            tilt_step: 1.0 - (-TAU * 1150.0 / rate).exp(),
            dc_step: 1.0 - (-TAU * 9.0 / rate).exp(),
            low: [0.0; 2],
            dc: [0.0; 2],
            activity: 0.0,
        }
    }

    pub fn configure(&mut self, settings: Option<Settings>) {
        if let Some(settings) = settings {
            self.target = settings;
        } else {
            self.target.mix = 0.0;
        }
    }

    pub fn inherit(&mut self, old: &Self) {
        self.mix = old.mix;
        self.drive = old.drive;
        self.width = old.width;
        self.variation = old.variation;
        self.low = old.low;
        self.dc = old.dc;
    }

    pub fn reset(&mut self) {
        self.reset_filters();
        self.activity = 0.0;
    }

    fn reset_filters(&mut self) {
        self.mix = self.target.mix;
        self.drive = self.target.drive;
        self.width = self.target.width;
        self.variation = self.target.variation;
        self.low = [0.0; 2];
        self.dc = [0.0; 2];
    }

    pub fn process(&mut self, stereo: &mut [f32]) {
        self.process_inner::<false>(stereo);
    }

    /// Collect the peak difference introduced by this live console stage.
    pub fn process_monitored(&mut self, stereo: &mut [f32]) {
        self.process_inner::<true>(stereo);
    }

    pub fn take_activity(&mut self) -> f32 {
        std::mem::take(&mut self.activity)
    }

    fn process_inner<const MONITOR: bool>(&mut self, stereo: &mut [f32]) {
        if self.target.mix == 0.0 && self.mix < 0.00001 {
            if self.mix != 0.0 {
                self.reset_filters();
            }
            return;
        }
        if self.low.iter().chain(&self.dc).all(|s| s.abs() < 1e-10)
            && stereo.iter().all(|&sample| sample == 0.0)
        {
            self.reset_filters();
            return;
        }
        let (bias, tilt, strength) = if self.target.bus {
            (0.065, -0.024, 0.62)
        } else {
            (0.12, 0.022, 1.0)
        };
        let mut activity = 0.0_f32;
        for frame in stereo.chunks_exact_mut(2) {
            self.mix += (self.target.mix - self.mix) * self.step;
            self.drive += (self.target.drive - self.drive) * self.step;
            self.width += (self.target.width - self.width) * self.step;
            self.variation += (self.target.variation - self.variation) * self.step;
            let drive = self.drive * strength;
            let sensitivity = 0.65 + 2.8 * drive;
            let bend = bias + self.variation * 0.055;
            let coloration = tilt + self.variation * 0.035;
            let bias_output = soft(bend);
            let mid = (frame[0] + frame[1]) * 0.5;
            for (side, sample) in frame.iter_mut().enumerate() {
                let dry = *sample;
                let x = dry + (dry - mid) * (self.width - 1.0);
                self.low[side] += (x - self.low[side]) * self.tilt_step;
                let shaped = x + (x - self.low[side]) * coloration * drive;
                let gain = 1.0 + sensitivity * drive;
                let curved = (soft(shaped * gain + bend) - bias_output) / gain;
                let delta = (curved - shaped) * drive * 0.52;
                self.dc[side] += (delta - self.dc[side]) * self.dc_step;
                *sample = dry + (shaped - dry + delta - self.dc[side]) * self.mix;
                if MONITOR {
                    activity = activity.max((*sample - dry).abs());
                }
            }
        }
        if MONITOR {
            self.activity = self.activity.max(activity);
        }
    }
}

#[inline]
fn soft(input: f32) -> f32 {
    let x = input.clamp(-3.0, 3.0);
    let s = x * x;
    x * (27.0 + s) / (27.0 + 9.0 * s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitored_summing_measures_difference_without_changing_samples() {
        let settings = Settings { drive: 0.45, mix: 1.0, variation: 0.0, width: 1.0, bus: true };
        let mut monitored = Console::new(48000, Some(settings));
        let mut ordinary = monitored.clone();
        let dry: Vec<_> = (0..256).map(|i| (i as f32 * 0.14).sin() * 0.6).collect();
        let mut wet = dry.clone();
        let mut reference = dry.clone();
        monitored.process_monitored(&mut wet);
        ordinary.process(&mut reference);
        assert_eq!(wet, reference);
        let expected = wet.iter().zip(&dry).map(|(wet, dry)| (wet - dry).abs()).fold(0.0, f32::max);
        assert!(expected > 0.001);
        assert_eq!(monitored.take_activity(), expected);
        assert_eq!(monitored.take_activity(), 0.0);
        assert_eq!(ordinary.take_activity(), 0.0);

        let mut dry_only = Console::new(48000, Some(Settings { mix: 0.0, ..settings }));
        let mut uncolored = dry.clone();
        dry_only.process_monitored(&mut uncolored);
        assert_eq!(uncolored, dry);
        assert_eq!(dry_only.take_activity(), 0.0);
    }
}

/// Stable circuit tolerances by channel position, reproducible on reopen and export.
pub fn channel_tolerance(index: u16, seed: u32) -> f32 {
    let hash = (u32::from(index) ^ seed.wrapping_mul(0x9E37_79B9)).wrapping_mul(0x85EB_CA6B);
    let hash = (hash ^ (hash >> 13)).wrapping_mul(0xC2B2_AE35);
    (hash & 0xFFFF) as f32 / 32767.5 - 1.0
}
