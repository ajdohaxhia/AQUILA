// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::{Engine, Pattern, RATES, filter::Ladder};
use crate::controls;
use nih_plug::prelude::NoteEvent;

#[derive(Clone, Copy, Default)]
pub(crate) struct Trigger {
    pub(crate) note: u8,
    pub(crate) channel: u8,
    pub(crate) id: Option<i32>,
}

pub(crate) struct Voice {
    sr: f32,
    pattern: Pattern,
    held: [Option<Trigger>; 64],
    audition: bool,
    was_running: bool,
    position: f64,
    advance: f64,
    step: Option<usize>,
    previous_slide: bool,
    gate: bool,
    transpose: i16,
    pitch: f32,
    target: f32,
    phase: f32,
    amp: f32,
    envelope: f32,
    accent: f32,
    cutoff: f32,
    filter: Ladder,
    square_dc: f32,
    downsample: [f32; 7],
    write: usize,
    cutoff_lp: f32,
    filter_mix: f32,
    counter: usize,
    parameters: Controls,
    enhanced: super::enhanced::VoiceColor,
    vibrato_phase: f32,
}

#[derive(Default)]
struct Controls {
    base_cutoff: f32,
    resonance: f32,
    envelope_depth: f32,
    decay: f32,
    accented_decay: f32,
    accent_depth: f32,
    glide: f32,
    drive: f32,
    cents: f32,
    vibrato_depth: f32,
    vibrato_rate: f32,
    gate_fraction: f64,
    swing: f64,
    dynamics: [f32; 6],
}

pub(super) fn alpha(rate: f32, time: f32) -> f32 {
    1.0 - (-1.0 / (rate * time)).exp()
}

pub(super) fn poly_blep(phase: f32, delta: f32) -> f32 {
    if phase < delta {
        let t = phase / delta;
        (2.0 - t) * t - 1.0
    } else if phase > 1.0 - delta {
        let t = (phase - 1.0) / delta;
        (t + 2.0) * t + 1.0
    } else {
        0.0
    }
}

impl Voice {
    pub(crate) fn new(sr: f32) -> Self {
        Self {
            sr,
            pattern: Pattern::default(),
            held: [None; 64],
            audition: false,
            was_running: false,
            position: 0.0,
            advance: 0.0,
            step: None,
            previous_slide: false,
            gate: false,
            transpose: 0,
            pitch: 0.0,
            target: 0.0,
            phase: 0.0,
            amp: 0.0,
            envelope: 0.0,
            accent: 0.0,
            cutoff: 0.0,
            filter: Ladder::default(),
            square_dc: 0.0,
            downsample: [0.0; 7],
            write: 0,
            cutoff_lp: 0.0,
            filter_mix: 1.0,
            counter: 0,
            enhanced: super::enhanced::VoiceColor::new(sr),
            vibrato_phase: 0.0,
            parameters: Controls {
                // Attack, release, accent smoothing, feedback HP, voice HP, filter switch.
                dynamics: [
                    alpha(sr, 0.0025),
                    alpha(sr, 0.006),
                    alpha(sr, 0.025),
                    alpha(2.0 * sr, 1.0 / (std::f32::consts::TAU * 135.0)),
                    alpha(2.0 * sr, 1.0 / (std::f32::consts::TAU * 19.0)),
                    alpha(sr, 0.003),
                ],
                ..Controls::default()
            },
        }
    }

    pub(crate) fn reset(&mut self) {
        *self = Self::new(self.sr);
    }

    pub(crate) fn enabled(&self) -> bool {
        self.pattern.enabled
    }

    pub(crate) fn has_extra_voicing(&self) -> bool {
        self.pattern.voicing.is_some()
    }

    pub(crate) fn configure(
        &mut self,
        pattern: Option<Pattern>,
        patch: &crate::dsp::Patch,
        tempo: f32,
        audition: bool,
    ) {
        if let Some(next) = pattern {
            if next.enabled != self.pattern.enabled {
                self.reset();
            } else if next.engine != self.pattern.engine {
                // A preset can change engines while a host note or Preview is held.
                let held = self.held;
                self.reset();
                self.held = held;
            }
            self.pattern = next;
            if self.position >= self.pattern.length() as f64 {
                self.position = 0.0;
                self.step = None;
                self.previous_slide = false;
            }
        }
        self.advance =
            (tempo as f64 / 60.0) / (self.sr as f64 * RATES[self.pattern.rate as usize].1);
        self.audition = audition;
        let p = &mut self.parameters;
        p.base_cutoff = controls::cutoff(patch[controls::ACID_CUTOFF]);
        p.resonance = (patch[controls::ACID_RESONANCE] * 0.000_92).clamp(0.0, 0.92);
        p.envelope_depth = patch[controls::ACID_ENV] * 0.0041;
        p.decay = alpha(self.sr, patch[controls::ACID_DECAY] * 0.001);
        p.accented_decay = alpha(self.sr, 0.105);
        p.accent_depth = patch[controls::ACID_ACCENT] * 0.001;
        p.glide = alpha(self.sr, 0.008 + patch[controls::ACID_SLIDE] * 0.000_105);
        p.drive = patch[controls::ACID_DRIVE] * 0.001;
        if let Some(v) = &self.pattern.voicing {
            p.cents = f32::from(v.cents) * 0.01;
            p.vibrato_depth = f32::from(v.vibrato_depth) / 255.0 * 0.65;
            p.vibrato_rate = (0.1 + f32::from(v.vibrato_rate) / 255.0 * 49.9) / self.sr;
            p.gate_fraction = f64::from(v.gate) / 255.0;
            p.swing = 0.38 * f64::from(v.swing) / 255.0;
        } else {
            p.cents = 0.0;
            p.vibrato_depth = 0.0;
            p.vibrato_rate = 0.0;
            p.gate_fraction = 0.62;
            p.swing = 0.0;
        }
        if self.pattern.engine == Engine::Enhanced {
            self.enhanced
                .configure(p.resonance, p.drive, self.pattern.voicing.as_ref());
        }
    }

    pub(crate) fn event(&mut self, ev: NoteEvent<()>, mut ended: impl FnMut(Trigger)) {
        match ev {
            NoteEvent::NoteOn {
                note,
                channel,
                voice_id,
                velocity,
                ..
            } if velocity > 0.0 => {
                // Keep arrival order even when a released note leaves a hole.
                let index = self.held.iter().position(Option::is_none).unwrap_or(0);
                if let Some(stolen) = self.held[index] {
                    ended(stolen);
                }
                self.held[index..].rotate_left(1);
                *self.held.last_mut().unwrap() = Some(Trigger {
                    note,
                    channel,
                    id: voice_id,
                });
            }
            NoteEvent::NoteOn {
                note,
                channel,
                voice_id,
                ..
            }
            | NoteEvent::NoteOff {
                note,
                channel,
                voice_id,
                ..
            }
            | NoteEvent::Choke {
                note,
                channel,
                voice_id,
                ..
            } => {
                for slot in &mut self.held {
                    if slot.is_some_and(|t| {
                        t.channel == channel
                            && t.note == note
                            && (voice_id.is_none() || t.id == voice_id)
                    }) {
                        ended(slot.take().unwrap());
                    }
                }
                if matches!(ev, NoteEvent::Choke { .. }) {
                    self.amp = 0.0;
                }
            }
            NoteEvent::MidiCC {
                channel,
                cc: 120 | 123,
                ..
            } => {
                for slot in &mut self.held {
                    if slot.is_some_and(|t| t.channel == channel) {
                        ended(slot.take().unwrap());
                    }
                }
                if matches!(ev, NoteEvent::MidiCC { cc: 120, .. }) {
                    self.amp = 0.0;
                }
            }
            _ => {}
        }
    }

    pub(crate) fn active(&self) -> bool {
        self.enabled() && (self.was_running || self.amp > 0.00002)
    }

    pub(crate) fn step(&self) -> u8 {
        self.step.map_or(u8::MAX, |step| step as u8)
    }

    pub(crate) fn lit_keys(&self) -> [u64; 2] {
        let mut lights = [0; 2];
        if self.gate && self.pattern.oscillator {
            let note = self.target.round().clamp(0.0, 127.0) as usize;
            lights[note / 64] = 1u64 << (note % 64);
        }
        lights
    }

    pub(crate) fn render(&mut self, keyboard: u8, left: &mut [f32], right: &mut [f32]) {
        let midi = self
            .held
            .iter()
            .rev()
            .flatten()
            .next()
            .map(|trigger| trigger.note);
        let running = self.audition || keyboard < 128 || midi.is_some();
        let key = midi.or((keyboard < 128).then_some(keyboard)).unwrap_or(60);
        let transpose = i16::from(key) - 60;
        if running && !self.was_running {
            self.position = 0.0;
            self.step = None;
            self.previous_slide = false;
        } else if running && transpose != self.transpose && let Some(step) = self.step {
            let target = self.step_pitch(step, transpose);
            // Shift the current pitch and the slide destination together. Keep
            // the step clock, oscillator phase, gate and envelopes running.
            self.pitch = (self.pitch + (target - self.target)).clamp(0.0, 127.0);
            self.target = target;
        }
        self.transpose = transpose;
        self.was_running = running;
        for (left, right) in left.iter_mut().zip(right) {
            if running {
                self.tick_sequence();
            } else {
                self.gate = false;
                self.step = None;
            }
            if !running && self.amp < 0.00002 {
                self.amp = 0.0;
                continue;
            }
            let sample = self.sample();
            *left = sample;
            *right = sample;
        }
    }

    fn step_pitch(&self, index: usize, transpose: i16) -> f32 {
        let note = i16::from(self.pattern.pitch(self.pattern.step(index).offset));
        f32::from((note + transpose).clamp(0, 127))
    }

    fn tick_sequence(&mut self) {
        let index = self.position as usize;
        let fraction = self.position - index as f64;
        let length = self.pattern.length();
        let step = self.pattern.step(index);
        if self.step != Some(index) {
            self.target = self.step_pitch(index, self.transpose);
            let legato = step.gate && self.previous_slide && self.gate;
            if step.gate && !legato {
                self.pitch = self.target;
                self.envelope = 1.0;
                if self.pattern.engine == Engine::Enhanced {
                    self.enhanced.retrigger(step.accent);
                }
            }
            if step.gate && step.accent {
                if self.pattern.engine == Engine::Enhanced {
                    self.enhanced.accent();
                } else {
                    self.accent = (self.accent + 0.6).min(1.4);
                }
            }
            self.gate = step.gate;
            self.previous_slide =
                step.slide && step.gate && self.pattern.step((index + 1) % length).gate;
            self.step = Some(index);
        }
        if fraction >= self.parameters.gate_fraction && !self.previous_slide {
            self.gate = false;
        }
        let swing = self.parameters.swing;
        self.position += self.advance
            / if index % 2 == 0 {
                1.0 + swing
            } else {
                1.0 - swing
            };
        if self.position >= length as f64 {
            self.position -= length as f64;
            if length == 1 {
                self.step = None;
            }
        }
    }

    fn sample(&mut self) -> f32 {
        let p = &self.parameters;
        let [
            attack,
            release,
            accent_slew,
            feedback_hp,
            voice_hp,
            filter_slew,
        ] = p.dynamics;
        let gate = self.gate && self.pattern.oscillator;
        self.amp += (gate as u8 as f32 - self.amp) * if gate { attack } else { release };
        self.pitch += (self.target - self.pitch) * p.glide;
        let enhanced = self.pattern.engine == Engine::Enhanced;
        let (accent_level, accented_decay) = if enhanced {
            let (accent, accented) = self.enhanced.envelope();
            (p.accent_depth * accent, accented && p.accent_depth > 0.0)
        } else {
            let accent_level = p.accent_depth * self.accent;
            self.accent *= 1.0 - accent_slew * 0.23;
            (accent_level, accent_level > 0.14)
        };
        self.envelope *= 1.0
            - if accented_decay {
                p.accented_decay
            } else {
                p.decay
            };
        self.filter_mix += (self.pattern.filter as u8 as f32 - self.filter_mix) * filter_slew;
        let filter_envelope = if enhanced {
            self.enhanced.filter_envelope(self.envelope)
        } else {
            self.envelope
        };
        let double_rate = self.sr * 2.0;
        if self.counter % 8 == 0 {
            let (sweep, slew) = if enhanced {
                (
                    p.envelope_depth * 1.13 * filter_envelope
                        + (1.68 + 0.50 * p.resonance) * accent_level,
                    self.enhanced.cutoff_slew(),
                )
            } else {
                (p.envelope_depth * self.envelope + 1.28 * accent_level, 0.31)
            };
            let cutoff = p.base_cutoff * sweep.exp2();
            if self.cutoff == 0.0 {
                self.cutoff = cutoff;
            }
            self.cutoff += slew * (cutoff - self.cutoff);
            self.filter.configure(self.cutoff, p.resonance, double_rate);
        }
        self.counter = self.counter.wrapping_add(1);
        let note = if let Some(v) = &self.pattern.voicing {
            self.vibrato_phase = (self.vibrato_phase + p.vibrato_rate).fract();
            let vibrato = self.step.is_some_and(|step| v.vibrato & (1 << step) != 0);
            self.pitch
                + p.cents
                + if vibrato {
                    (std::f32::consts::TAU * self.vibrato_phase).sin() * p.vibrato_depth
                } else {
                    0.0
                }
        } else {
            self.pitch
        };
        let delta = (440.0 * ((note - 69.0) / 12.0).exp2() / double_rate).min(0.25);
        if enhanced {
            return self.enhanced.sample(
                &mut self.filter,
                self.filter_mix,
                self.pattern.square,
                delta,
                self.amp,
                accent_level,
            );
        }
        for _ in 0..2 {
            let phase = self.phase;
            let saw = (2.0 * phase - 1.0) - poly_blep(phase, delta);
            // The square is shaped from the saw with an offset, as in the 303 oscillator.
            let square = ((saw + 0.19) * 4.3).tanh();
            self.square_dc += voice_hp * (square - self.square_dc);
            let osc = if self.pattern.square {
                (square - self.square_dc) * 0.78
            } else {
                saw
            };
            let wet = self.filter.sample(osc * 0.53, feedback_hp);
            let dry = osc * 0.37;
            let mixed = dry + self.filter_mix * (wet - dry);
            let drive = p.drive * p.drive;
            let saturated = (mixed * (1.5 + 12.0 * drive)).tanh() * 0.64;
            let shaped = mixed + p.drive.sqrt() * (saturated - mixed);
            let output = shaped * self.amp * (0.72 + 0.46 * accent_level);
            self.cutoff_lp += voice_hp * (output - self.cutoff_lp);
            self.downsample[self.write] = output - self.cutoff_lp;
            self.write = (self.write + 1) % 7;
            self.phase = (phase + delta).fract();
        }
        // A half-band FIR removes ultrasonic content before returning to the host rate.
        let x = &self.downsample;
        let i = self.write;
        let down = -0.0456 * (x[i] + x[(i + 6) % 7])
            + 0.2956 * (x[(i + 2) % 7] + x[(i + 4) % 7])
            + 0.5 * x[(i + 3) % 7];
        down.clamp(-0.98, 0.98)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(
        preset: &super::super::Factory,
        pattern: Pattern,
        rate: f32,
        block: usize,
    ) -> Vec<f32> {
        let mut voice = Voice::new(rate);
        let mut patch = crate::dsp::defaults();
        for (index, control) in preset.controls.into_iter().enumerate() {
            patch[controls::ACID_CUTOFF + index] = control as f32;
        }
        let len = rate as usize * 4;
        let mut left = vec![0.0; len];
        let mut right = left.clone();
        for (l, r) in left.chunks_mut(block).zip(right.chunks_mut(block)) {
            voice.configure(Some(pattern), &patch, 131.0, true);
            voice.render(255, l, r);
        }
        assert_eq!(left, right);
        left
    }

    #[test]
    fn factory_patches_are_bounded_distinct_and_block_independent() {
        let mut previous = Vec::new();
        assert_eq!(super::super::FACTORY.len(), 30);
        for preset in &super::super::FACTORY {
            let pattern = preset.pattern(true);
            assert_eq!(Pattern::decode(&pattern.encode()).unwrap(), pattern);
            assert!(pattern.steps.iter().all(|s| {
                !s.gate
                    || super::super::SCALES[pattern.scale as usize]
                        .1
                        .contains(&(s.offset % 12))
            }));
            let samples = render(preset, pattern, 48_000.0, 257);
            let rms = (samples.iter().map(|v| v * v).sum::<f32>() / samples.len() as f32).sqrt();
            let peak = samples.iter().fold(0.0_f32, |a, b| a.max(b.abs()));
            assert!(
                rms > 0.018 && rms < 0.48 && peak < 0.97,
                "{}: RMS {rms}, peak {peak}",
                preset.name
            );
            assert!(
                !previous.contains(&samples),
                "duplicate sound: {}",
                preset.name
            );
            previous.push(samples);
        }
        let preset = &super::super::FACTORY[0];
        let pattern = preset.pattern(true);
        assert_eq!(
            render(preset, pattern, 44_100.0, 64),
            render(preset, pattern, 44_100.0, 511)
        );
        for rate in [8000.0, 96_000.0, 192_000.0] {
            let preset = &super::super::FACTORY[26];
            let samples = render(preset, preset.pattern(true), rate, 193);
            assert!(samples.iter().all(|v| v.is_finite() && v.abs() < 0.97));
        }
    }

    #[test]
    fn enhanced_engine_adds_a_sub_octave_and_legacy_state_keeps_its_engine() {
        let preset = &super::super::FACTORY[0];
        let mut pattern = preset.pattern(true);
        pattern.key = 0;
        pattern.steps.fill(super::super::Step {
            offset: 0,
            gate: true,
            slide: true,
            accent: false,
        });
        let mut raw: serde_json::Value = serde_json::from_str(&pattern.encode()).unwrap();
        raw.as_object_mut().unwrap().remove("engine");
        let legacy = Pattern::decode(&raw.to_string()).unwrap();
        assert_eq!(legacy.engine, Engine::Legacy);
        assert_eq!(Pattern::decode(&legacy.encode()).unwrap(), legacy);
        let rate = 48_000.;
        let before = render(preset, legacy, rate, 257);
        let after = render(preset, pattern, rate, 257);
        let sub_amplitude = |signal: &[f32]| {
            let omega = std::f32::consts::TAU * 32.703_197 / rate;
            let (sin, cos) =
                signal[48_000..144_000]
                    .iter()
                    .enumerate()
                    .fold((0., 0.), |(s, c), (i, x)| {
                        let (a, b) = (omega * i as f32).sin_cos();
                        (s + a * x, c + b * x)
                    });
            (sin * sin + cos * cos).sqrt() * 2.0 / 96_000.
        };
        assert!(sub_amplitude(&before) < 0.01);
        assert!(sub_amplitude(&after) > 0.08);
    }
}
