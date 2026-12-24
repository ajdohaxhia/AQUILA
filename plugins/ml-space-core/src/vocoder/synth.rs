// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::{Readings, Settings, blep};
use nih_plug::prelude::*;
use os_plugkit::harmony::Harmony;
use std::sync::atomic::Ordering::Relaxed;

#[derive(Clone, Copy, Default)]
struct Key {
    note: u8,
    channel: u8,
    id: Option<i32>,
    velocity: f32,
    released: bool,
}
#[derive(Clone, Copy, Default)]
struct Voice {
    note: u8,
    phase: [f64; 5],
    sub: f64,
    level: f32,
    target: f32,
    hz: f32,
    goal: f32,
}

pub(super) struct Synth {
    held: [Key; 32],
    pedal: [bool; 16],
    voices: [Voice; 32],
    bend: f32,
    wheel: f32,
    seed: u32,
    rate: f32,
    pitch: Pitch,
    glide: f32,
    detune: [f64; 5],
    active: usize,
}
impl Default for Synth {
    fn default() -> Self {
        Self {
            held: [Key::default(); 32],
            pedal: [false; 16],
            voices: [Voice::default(); 32],
            bend: 0.,
            wheel: 0.,
            seed: 7343,
            rate: 48000.,
            pitch: Pitch::default(),
            glide: 1.,
            detune: [1.; 5],
            active: 0,
        }
    }
}
impl Synth {
    pub fn event(&mut self, ev: NoteEvent<()>) {
        match ev {
            NoteEvent::NoteOn {
                note,
                velocity,
                channel,
                voice_id,
                ..
            } if velocity > 0. => {
                let free = self
                    .held
                    .iter()
                    .rposition(|k| k.velocity == 0.)
                    .unwrap_or(self.held.len() - 1);
                self.held[..=free].rotate_right(1);
                self.held[0] = Key {
                    note,
                    channel,
                    id: voice_id,
                    velocity,
                    released: false,
                };
            }
            NoteEvent::NoteOff {
                note,
                channel,
                voice_id,
                ..
            }
            | NoteEvent::NoteOn {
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
                if let Some(key) = self.held.iter_mut().rev().find(|k| {
                    k.note == note
                        && k.channel == channel
                        && !k.released
                        && k.velocity > 0.
                        && (voice_id.is_none() || k.id == voice_id)
                }) {
                    key.released = true;
                    if !self.pedal[channel as usize] || matches!(ev, NoteEvent::Choke { .. }) {
                        key.velocity = 0.;
                    }
                }
            }
            NoteEvent::MidiCC {
                cc: 64,
                channel,
                value,
                ..
            } => {
                self.pedal[channel as usize] = value >= 0.5;
                if value < 0.5 {
                    for k in &mut self.held {
                        if k.channel == channel && k.released {
                            k.velocity = 0.;
                        }
                    }
                }
            }
            NoteEvent::MidiCC {
                cc: 120 | 123,
                channel,
                ..
            } => {
                for k in &mut self.held {
                    if k.channel == channel {
                        k.velocity = 0.;
                    }
                }
                self.pedal[channel as usize] = false;
            }
            NoteEvent::MidiPitchBend { value, .. } => self.bend = 4. * value - 2.,
            NoteEvent::MidiCC { cc: 1, value, .. } => self.wheel = value,
            _ => {}
        }
    }

    pub fn configure(&mut self, p: &Settings, ui: &Readings, rate: f32) {
        self.rate = rate;
        let harmony = Harmony {
            on: p[23] > 0,
            shape: p[23].saturating_sub(1).max(0) as usize,
            key: p[24] as i16,
            scale: p[25] as usize,
            inversion: p[26] as usize,
        };
        let mut targets = [0f32; 128];
        let mut add = |root: u8, velocity: f32| {
            let (notes, count) = harmony.tones(root.min(127));
            for &n in &notes[..count] {
                targets[n as usize] = targets[n as usize].max(velocity);
            }
        };
        let mouse = ui.mouse.load(Relaxed);
        if p[0] == 0 {
            if mouse < 128 {
                add(mouse as u8, 1.);
            }
            if p[10] == 1 {
                for k in &self.held {
                    if k.velocity > 0. {
                        add(k.note, k.velocity);
                    }
                }
            } else if mouse >= 128 {
                add(
                    if p[10] == 2 {
                        self.pitch.note
                    } else {
                        p[1] as u8
                    },
                    1.,
                );
            }
        }
        let mut keys = [0u64; 2];
        let mut count = 0;
        let last_hz = self
            .voices
            .iter()
            .filter(|v| v.level > 0.0001)
            .max_by(|a, b| a.level.total_cmp(&b.level))
            .map_or(0., |v| v.hz);
        for v in &mut self.voices {
            v.target = std::mem::take(&mut targets[v.note as usize]);
            if v.target > 0. {
                count += 1;
            }
        }
        for (i, &velocity) in targets.iter().enumerate() {
            if velocity == 0. {
                continue;
            }
            let Some(v) = self
                .voices
                .iter_mut()
                .filter(|v| v.target == 0.)
                .min_by(|a, b| a.level.total_cmp(&b.level))
            else {
                break;
            };
            let previous = last_hz;
            *v = Voice {
                note: i as u8,
                target: velocity,
                hz: previous,
                ..Voice::default()
            };
            count += 1;
        }
        self.glide = 1. - (-1000. / (rate * p[27].max(1) as f32)).exp();
        self.active = 0;
        let bend = self.bend + ui.bend.load(Relaxed) as f32 / 100.;
        for (i, v) in self.voices.iter_mut().enumerate() {
            if v.target > 0. {
                keys[v.note as usize / 64] |= 1 << (v.note % 64);
                v.target /= (count as f32).sqrt();
                v.goal = 440. * 2f32.powf((v.note as f32 + bend - 69.) / 12.);
                if v.hz == 0. || p[27] == 0 {
                    v.hz = v.goal;
                }
            }
            if v.level > 0.0001 || v.target > 0. {
                self.active = i + 1;
            }
        }
        for (dst, bits) in ui.keys.iter().zip(keys) {
            dst.store(bits, Relaxed);
        }
        for i in 0..p[19] {
            let spread = if p[19] == 1 {
                0.
            } else {
                2. * i as f64 / (p[19] - 1) as f64 - 1.
            };
            self.detune[i as usize] = 2f64.powf(spread * p[20] as f64 / 1200.);
        }
    }
    pub fn sample(&mut self, p: &Settings, voice: f32, ui: &Readings) -> [f32; 2] {
        if p[10] == 2 && p[0] == 0 {
            let before = self.pitch.note;
            self.pitch.tick(voice, self.rate);
            if self.pitch.note != before {
                self.configure(p, ui, self.rate);
            }
        }
        self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let noise = (self.seed as i32 as f32 / i32::MAX as f32) * p[22] as f32 * 0.01;
        let mut out = [0.; 2];
        let num = p[19] as usize;
        for v in &mut self.voices[..self.active] {
            v.level +=
                (v.target - v.level) * (if v.target > v.level { 500. } else { 120. } / self.rate);
            if v.level < 0.0001 {
                continue;
            }
            v.hz += (v.goal - v.hz) * self.glide;
            let step = (v.hz / self.rate).min(0.44) as f64;
            v.sub = (v.sub + step * 0.5).fract();
            let base = (v.sub * std::f64::consts::TAU).sin() as f32 * p[21] as f32 * 0.01 + noise;
            let mut pair = [base; 2];
            for i in 0..num {
                let t = v.phase[i];
                let dt = step * self.detune[i];
                let saw = (2. * t - 1.) - blep(t, dt);
                let pulse =
                    if t < 0.5 { 1. } else { -1. } + blep(t, dt) - blep((t + 0.5).fract(), dt);
                let wave = match p[18] {
                    1 => pulse,
                    2 => 4. * (t - 0.5).abs() - 1.,
                    3 => 0.7 * saw + 0.3 * pulse,
                    _ => saw,
                } as f32;
                v.phase[i] = (t + dt).fract();
                let pan = if num == 1 {
                    0.
                } else {
                    i as f32 / (num - 1) as f32 - 0.5
                };
                let amp = wave / (num as f32).sqrt();
                pair[0] += amp * (1. - pan);
                pair[1] += amp * (1. + pan);
            }
            for ch in 0..2 {
                out[ch] += pair[ch] * v.level * 0.3;
            }
        }
        out
    }
    pub fn active(&self) -> bool {
        self.active > 0
    }
    pub fn wheel(&self) -> f32 {
        self.wheel
    }
}

// Normalized autocorrelation at a reduced sample rate. Keep the last voiced pitch through consonants.
struct Pitch {
    buf: [f32; 256],
    at: usize,
    low: f32,
    decimate: usize,
    note: u8,
}
impl Default for Pitch {
    fn default() -> Self {
        Self {
            buf: [0.; 256],
            at: 0,
            low: 0.,
            decimate: 0,
            note: 48,
        }
    }
}
impl Pitch {
    fn tick(&mut self, x: f32, rate: f32) {
        let divider = (rate / 6000.).round().max(1.) as usize;
        self.low += (x - self.low) * (1. / divider as f32);
        self.decimate += 1;
        if self.decimate < divider {
            return;
        }
        self.decimate = 0;
        self.buf[self.at] = self.low;
        self.at = (self.at + 1) % 256;
        if self.at % 96 != 0 {
            return;
        }
        let sr = rate / divider as f32;
        let mut best = 0.55;
        for lag in (sr / 900.).ceil() as usize..=((sr / 65.) as usize).min(127) {
            let (mut xy, mut power) = (0., 1e-6);
            for i in 0..128 {
                let a = self.buf[(self.at + 128 + i) % 256];
                let b = self.buf[(self.at + 128 + i - lag) % 256];
                xy += a * b;
                power += a * a + b * b;
            }
            let score = 2. * xy / power;
            if score > best + 0.015 {
                best = score;
                self.note = (69. + 12. * (sr / lag as f32 / 440.).log2())
                    .round()
                    .clamp(0., 127.) as u8;
            }
        }
    }
}
