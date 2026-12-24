// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::Voicing;
use super::filter::Ladder;
use super::voice::{alpha, poly_blep};
use std::f32::consts::TAU;

pub(super) struct VoiceColor {
    phase: f32,
    accented_decay: bool,
    accent_charge: f32,
    accent_sweep: f32,
    filter_envelope: f32,
    envelope_attack: f32,
    accent_fall: f32,
    accent_slew: f32,
    sr: f32,
    cutoff_slew: f32,
    drive_target: f32,
    drive: f32,
    drive_slew: f32,
    feedback_hp: f32,
    tone_slew: f32,
    output_hp: f32,
    tone: f32,
    dc: f32,
    history: [f32; 19],
    write: usize,
    pulse_width: f32,
    sub_wave: u8,
    sub_ratio: f32,
    sub_gain: Option<f32>,
    bass: f32,
    bass_state: f32,
    bass_slew: f32,
    dist_type: u8,
    dist_mix: Option<f32>,
}

impl VoiceColor {
    pub(super) fn new(sr: f32) -> Self {
        let double_rate = 2.0 * sr;
        Self {
            phase: 0.0,
            accented_decay: false,
            accent_charge: 0.0,
            accent_sweep: 0.0,
            filter_envelope: 0.0,
            envelope_attack: alpha(sr, 0.00135),
            accent_fall: alpha(sr, 0.067),
            accent_slew: 0.0,
            sr,
            cutoff_slew: alpha(sr / 8.0, 0.00055),
            drive_target: 0.0,
            drive: 0.0,
            drive_slew: alpha(sr, 0.003),
            feedback_hp: alpha(double_rate, 1.0 / (TAU * 135.0)),
            tone_slew: alpha(double_rate, 1.0 / (TAU * 4100.0)),
            output_hp: alpha(double_rate, 1.0 / (TAU * 17.0)),
            tone: 0.0,
            dc: 0.0,
            history: [0.0; 19],
            write: 0,
            pulse_width: 0.41,
            sub_wave: 0,
            sub_ratio: 0.5,
            sub_gain: None,
            bass: 0.0,
            bass_state: 0.0,
            bass_slew: alpha(double_rate, 1.0 / (TAU * 160.0)),
            dist_type: 3,
            dist_mix: None,
        }
    }

    pub(super) fn configure(&mut self, resonance: f32, drive: f32, voicing: Option<&Voicing>) {
        let normalized = |value| f32::from(value) / 255.0;
        self.accent_slew = alpha(
            self.sr,
            0.003
                + 0.028 * resonance * resonance
                + voicing.map_or(0.0, |v| 0.075 * normalized(v.accent_attack)),
        );
        self.drive_target = drive;
        self.pulse_width = voicing.map_or(0.41, |v| 0.23 + 0.36 * normalized(v.width));
        self.sub_wave = voicing.map_or(0, |v| v.sub_wave);
        self.sub_ratio = voicing.map_or(0.5, |v| [0.25, 0.5, 1.0][v.sub_octave as usize]);
        self.sub_gain = voicing.map(|v| 0.40 * normalized(v.sub_level));
        self.bass = voicing.map_or(0.0, |v| 0.60 * (normalized(v.bass) - 0.5));
        self.dist_type = voicing.map_or(3, |v| v.dist_type);
        self.dist_mix = voicing.map(|v| normalized(v.dist_mix));
    }

    pub(super) fn retrigger(&mut self, accent: bool) {
        self.accented_decay = accent;
    }

    pub(super) fn accent(&mut self) {
        // Consecutive accents can reinforce a sweep while the previous one discharges.
        self.accent_charge = (self.accent_charge + 1.12).min(1.70);
    }

    pub(super) fn envelope(&mut self) -> (f32, bool) {
        self.accent_sweep += self.accent_slew * (self.accent_charge - self.accent_sweep);
        self.accent_charge *= 1.0 - self.accent_fall;
        (self.accent_sweep, self.accented_decay)
    }

    pub(super) fn cutoff_slew(&self) -> f32 {
        self.cutoff_slew
    }

    pub(super) fn filter_envelope(&mut self, target: f32) -> f32 {
        self.filter_envelope += self.envelope_attack * (target - self.filter_envelope);
        self.filter_envelope
    }

    pub(super) fn sample(
        &mut self,
        filter: &mut Ladder,
        filter_mix: f32,
        square: bool,
        delta: f32,
        amp: f32,
        accent: f32,
    ) -> f32 {
        self.drive += self.drive_slew * (self.drive_target - self.drive);
        let drive = self.drive;
        let drive_squared = drive * drive;
        let input_gain = 0.68 + 0.42 * drive;
        let clip_gain = 1.35 + 6.2 * drive_squared;
        let sub_level = self.sub_gain.unwrap_or(0.15 + 0.14 * drive);
        let vca = amp * (0.81 + 0.45 * accent);
        for _ in 0..2 {
            let phase = self.phase.fract();
            let saw = (2.0 * phase - 1.0) - poly_blep(phase, delta);
            let oscillator = if square {
                // AC-balanced pulse with a sloped top, retaining some of the saw's harmonics.
                0.74 * pulse(phase, delta, self.pulse_width) - 0.16 * saw
            } else {
                saw
            };
            let sub_phase = (self.sub_ratio * self.phase).fract();
            let sub_delta = self.sub_ratio * delta;
            let sub = if sub_level == 0.0 {
                0.0
            } else {
                match self.sub_wave {
                    1 => 2.0 * sub_phase - 1.0 - poly_blep(sub_phase, sub_delta),
                    2 => pulse(sub_phase, sub_delta, 0.5),
                    _ => (TAU * sub_phase).sin(),
                }
            };
            self.phase = (self.phase + delta) % 4.0;

            // Keep some of the octave below in the drive path and retain a clean low end at
            // high resonance, where the cutoff sweep would otherwise dominate the signal.
            let input = oscillator + 0.40 * sub_level * sub;
            let driven = input_gain * input;
            let filter_input = driven / (1.0 + 0.32 * drive * driven.abs());
            let wet = filter.sample(filter_input, self.feedback_hp);
            let dry = 0.50 * input;
            let signal = dry + filter_mix * (wet - dry);
            self.bass_state += self.bass_slew * (signal - self.bass_state);
            let signal = signal + self.bass * self.bass_state;

            // The post-filter drive starts with a soft knee and compresses the two
            // polarities differently. Its tone filter tames the strongest settings.
            let clipped = distort(signal * clip_gain, self.dist_type, drive);
            self.tone += self.tone_slew * (clipped - self.tone);
            let driven = clipped + (0.50 * drive) * (self.tone - clipped);
            let mix = self.dist_mix.unwrap_or_else(|| drive.sqrt());
            let shaped = signal + mix * (0.68 * driven - signal);
            let output = vca * (shaped + sub_level * sub);
            // Leave headroom for resonant and accent peaks before decimation.
            let excess = (output.abs() - 0.74).max(0.0);
            let output = output - output.signum() * excess * excess / (0.17 + excess);
            self.dc += self.output_hp * (output - self.dc);
            self.history[self.write] = output - self.dc;
            self.write = (self.write + 1) % self.history.len();
        }

        // Symmetric half-band FIR at the 2x rate, Blackman-windowed with unity DC gain.
        let tap = |n| self.history[(self.write + n) % 19];
        let sample = 0.0011532764 * (tap(0) + tap(18)) - 0.007271649 * (tap(2) + tap(16))
            + 0.02638276 * (tap(4) + tap(14))
            - 0.07810086 * (tap(6) + tap(12))
            + 0.30783647 * (tap(8) + tap(10))
            + 0.5 * tap(9);
        (0.92 * sample).clamp(-0.98, 0.98)
    }
}

fn pulse(phase: f32, delta: f32, width: f32) -> f32 {
    let edge = (phase + 1.0 - width).fract();
    let polarity = if phase < width { 1.0 } else { -1.0 };
    polarity + poly_blep(phase, delta) - poly_blep(edge, delta) + (1.0 - 2.0 * width)
}

// Independent transfer curves for the flavors represented in imported patches.
fn distort(x: f32, flavor: u8, drive: f32) -> f32 {
    let rational = |value: f32, knee: f32| value / (1.0 + knee * value.abs());
    match flavor {
        0 => rational(x * 1.18, 0.96),
        1 => {
            let levels = 6.0 + (1.0 - drive) * 58.0;
            (x.clamp(-1.0, 1.0) * levels).round() / levels
        }
        2 => (x * 1.75).clamp(-0.78, 0.96),
        4 => (1.28 * x).tanh(),
        5 => rational(x, if x >= 0.0 { 0.71 } else { 1.66 }),
        6 => ((x * 1.40).tanh() + (x * 0.42).clamp(-0.3, 0.3)) * 0.74,
        7 => rational(x * 0.92, 0.74),
        8 => {
            let x = x.clamp(-1.0, 1.0);
            1.5 * x - 0.5 * x * x * x
        }
        9 => (x * 0.68).tanh(),
        10 => (0.78 * x + 0.22).tanh() - 0.21651806,
        11 => 1.0 - ((x + 1.0).rem_euclid(4.0) - 2.0).abs(),
        12 => rational(x * 1.25, if x >= 0.0 { 0.98 } else { 1.64 }),
        13 => 0.55 * rational(x, 0.64) + 0.45 * (x * 0.64).tanh(),
        _ => rational(x, if x >= 0.0 { 0.89 } else { 1.17 }),
    }
}
