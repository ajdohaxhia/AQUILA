// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Stereo-linked vocal compressor with a progressively rising ratio and program-dependent release.
const CEILING: f32 = 0.98969; // -0.09 dBFS, sample peak.
const SILENT: f32 = 1e-12;

fn coefficient(rate: f32, seconds: f32) -> f32 {
    -(-1. / (rate * seconds)).exp_m1()
}

#[derive(Clone, Debug)]
pub struct VocalCompressor {
    rate: f32,
    inv_rate: f32,
    hold_frames: u32,
    max_sustain: u32,
    fast: f32,
    slow: f32,
    hold: u32,
    sustained: u32,
    drive: f32,
    makeup: f32,
    target_drive: f32,
    target_makeup: f32,
    makeup_db: f32,
    strength: f32,
    smooth: f32,
    fast_short: f32,
    fast_long: f32,
    slow_release: f32,
}

impl VocalCompressor {
    pub fn new(rate: u32) -> Self {
        let rate = rate.max(1) as f32;
        Self {
            rate,
            inv_rate: rate.recip(),
            hold_frames: (0.004 * rate).ceil() as u32,
            max_sustain: (rate * 1.5) as u32,
            fast: 0.,
            slow: 0.,
            hold: 0,
            sustained: 0,
            drive: 1.,
            makeup: 1.,
            target_drive: 1.,
            target_makeup: 1.,
            makeup_db: 0.,
            strength: 0.,
            smooth: coefficient(rate, 0.012),
            fast_short: coefficient(rate, 0.008),
            fast_long: coefficient(rate, 0.090),
            slow_release: coefficient(rate, 0.360),
        }
    }

    pub fn reset(&mut self) {
        self.fast = 0.;
        self.slow = 0.;
        self.hold = 0;
        self.sustained = 0;
        self.drive = 1.;
        self.makeup = 1.;
    }

    /// The drive sets both the knee and the effective ratio. Makeup may be trimmed by the caller.
    pub fn configure(&mut self, amount_db: f32, makeup_db: f32) {
        let strength = amount_db.clamp(0., 36.) / 36.;
        if self.strength != strength {
            self.strength = strength;
            self.target_drive = 10_f32.powf(1.8 * strength);
            self.fast_short = coefficient(self.rate, 0.004 + 0.021 * strength);
            self.fast_long = coefficient(self.rate, 0.088 + 0.044 * strength);
            self.slow_release = coefficient(self.rate, 0.465 - 0.175 * strength);
        }
        let makeup_db = if strength == 0. { 0. } else { makeup_db.clamp(0., 36.) };
        if makeup_db != self.makeup_db {
            self.makeup_db = makeup_db;
            self.target_makeup = 10_f32.powf(makeup_db * 0.05);
        }
    }

    /// Returns one gain for both channels. The detector and ceiling add no buffering or lookahead.
    pub fn gain(&mut self, peak: f32) -> f32 {
        self.gain_keyed(peak, peak)
    }

    /// The detector can listen before a tone stage while the ceiling follows the resulting peak.
    pub fn gain_keyed(&mut self, output_peak: f32, detector_peak: f32) -> f32 {
        self.gain_keyed_with_reduction(output_peak, detector_peak).0
    }

    /// Applied gain and the remaining gain before makeup, for the gain-reduction meter.
    pub fn gain_keyed_with_reduction(&mut self, output_peak: f32, detector_peak: f32) -> (f32, f32) {
        if self.target_drive == 1. && self.drive < 1.0005 && self.makeup < 1.0005 {
            self.reset();
            return (1., 1.);
        }
        self.drive += (self.target_drive - self.drive) * self.smooth;
        self.makeup += (self.target_makeup - self.makeup) * self.smooth;

        let peak = if detector_peak.is_finite() && detector_peak > SILENT { detector_peak } else { 0. };
        if peak > 1.35 * self.fast.max(0.00001) {
            self.sustained = 0;
        }
        if peak >= self.fast * 0.99999 && peak > SILENT {
            self.hold = self.hold_frames;
        }
        if self.hold != 0 {
            self.hold -= 1;
            self.sustained = self.sustained.saturating_add(1).min(self.max_sustain);
            self.fast = self.fast.max(peak);
            self.slow = self.slow.max(peak);
        } else {
            // A short syllable releases through the fast detector. Sustained notes keep more slow memory.
            let duration = self.sustained as f32 * self.inv_rate;
            let long = (duration - 0.35).clamp(0., 1.);
            let release = self.fast_short + long * (self.fast_long - self.fast_short);
            self.fast = (self.fast + (peak - self.fast) * release).max(peak);
            self.slow = (self.slow + (peak - self.slow) * self.slow_release).max(peak);
            if self.slow < SILENT {
                self.fast = 0.;
                self.slow = 0.;
                self.sustained = 0;
            }
        }

        let long = (self.sustained as f32 * self.inv_rate - 0.35).clamp(0., 1.);
        let short_weight = 0.22 + 0.62 * self.strength;
        let fast_weight = short_weight + long * (0.38 - short_weight);
        let envelope = self.slow + fast_weight * (self.fast - self.slow);
        // A rational soft knee continuously increases ratio as the detector level rises.
        let active = ((self.drive - 1.) * 10.).min(1.);
        let limit = 1. + active * (CEILING - 1.);
        let gain = limit * self.makeup / (1. + (self.drive - 1.) * envelope);
        let applied = if output_peak * gain > limit { limit / output_peak } else { gain };
        (applied, (applied / self.makeup).min(1.))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    #[test]
    fn vocal_curve_matches_steady_reference_levels() {
        // Peak levels of stereo 750 Hz tones, captured through the installed reference at 48 kHz.
        for (drive, input_db, output_db) in [
            (3., -24., -21.31), (6., -12., -8.03), (12., -24., -13.58), (12., -6., -2.03),
            (18., -42., -24.55), (24., -18., -3.24), (24., -6., -0.62), (36., -12., -0.49),
        ] {
            let mut comp = VocalCompressor::new(48000);
            comp.configure(drive, drive);
            let amplitude = 10_f32.powf(input_db / 20.);
            let mut tail: f32 = 0.;
            for i in 0..48000 {
                let input = amplitude * (TAU * 750. * i as f32 / 48000.).sin();
                let sample = input * comp.gain(input.abs());
                if i >= 42000 { tail = tail.max(sample.abs()); }
            }
            let db = 20. * tail.log10();
            assert!((db - output_db).abs() <= 0.16, "{drive} dB drive at {input_db}: {db}");
        }
    }

    #[test]
    fn vocal_release_recovers_faster_after_short_peaks() {
        for rate in [44100, 48000, 96000] {
            let recover = |sustain: f32| {
                let mut comp = VocalCompressor::new(rate);
                comp.configure(24., 24.);
                for _ in 0..(sustain * rate as f32) as u32 { comp.gain(0.5); }
                for _ in 0..rate / 10 { comp.gain(0.01); }
                20. * comp.gain(0.01).log10()
            };
            let short = recover(0.35);
            let long = recover(1.5);
            assert!(short - long > 3.5, "{rate}: {short:.2} / {long:.2}");
            assert!(short > 12. && long < 10., "{rate}: {short:.2} / {long:.2}");
        }
    }

    #[test]
    fn vocal_zero_is_transparent_and_hot_peaks_stay_bounded() {
        let mut comp = VocalCompressor::new(48000);
        comp.configure(0., 28.);
        assert_eq!(comp.gain(2.), 1.);
        comp.configure(36., 36.);
        for peak in [2., 4., 1., 0.1] {
            let gain = comp.gain(peak);
            assert!(gain.is_finite() && peak * gain <= 1.000001);
        }
        comp.configure(0., 0.);
        for _ in 0..12000 { comp.gain(0.); }
        assert_eq!(comp.gain(2.), 1.);
    }
}
