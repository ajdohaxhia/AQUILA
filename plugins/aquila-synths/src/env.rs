// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! What moves a sound: envelopes that load and empty like a capacitor, a slow wave, and values that glide.

use crate::Song;
use crate::osc::{Noise, sine};

/// The times of an envelope, for a rate.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shape { attack: f32, decay: f32, sustain: f32, release: f32 }

/// The attack heads for this and turns at 1.
const OVER: f32 = 1.2;
/// Where an envelope has ended: 80 dB down.
const END: f32 = 1e-4;

fn share(seconds: f32, rate: f32, times: f32) -> f32 { 1.0 - (-times / (seconds.max(1e-4) * rate)).exp() }

impl Shape {
    /// Seconds to the top, seconds to 1 % of the way down, the level a held key stays on (0 to 1), and seconds to 1 %
    /// once it is up. `rate`: how often `next` is called in a second.
    pub fn new(attack: f32, decay: f32, sustain: f32, release: f32, rate: f32) -> Shape {
        Shape { attack: share(attack, rate, (OVER / (OVER - 1.0)).ln()), decay: share(decay, rate, 100f32.ln()), sustain, release: share(release, rate, 100f32.ln()) }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Stage { #[default] Off, Attack, Decay, Release }

#[derive(Clone, Copy, Debug, Default)]
pub struct Envelope { pub level: f32, stage: Stage }

impl Envelope {
    /// From where it is.
    pub fn start(&mut self) { self.stage = Stage::Attack; }
    pub fn stop(&mut self) { if self.stage != Stage::Off { self.stage = Stage::Release; } }
    pub fn reset(&mut self) { *self = Envelope::default(); }
    pub fn on(&self) -> bool { self.stage != Stage::Off }

    pub fn next(&mut self, shape: &Shape) -> f32 {
        match self.stage {
            Stage::Off => {}
            Stage::Attack => {
                self.level += (OVER - self.level) * shape.attack;
                if self.level >= 1.0 { (self.level, self.stage) = (1.0, Stage::Decay); }
            }
            Stage::Decay => self.level += (shape.sustain - self.level) * shape.decay,
            Stage::Release => {
                self.level -= self.level * shape.release;
                if self.level < END { (self.level, self.stage) = (0.0, Stage::Off); }
            }
        }
        // A held key at the bottom is over as well.
        if self.stage == Stage::Decay && shape.sustain <= 0.0 && self.level < END { (self.level, self.stage) = (0.0, Stage::Off); }
        self.level
    }
}

/// A slow wave.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Slow { Sine, Triangle, Saw, Square, Random }

impl Slow {
    pub const NAMES: &'static [&'static str] = &["Sine", "Triangle", "Saw", "Square", "Random"];
    pub fn of(k: i32) -> Slow { [Slow::Sine, Slow::Triangle, Slow::Saw, Slow::Square, Slow::Random][k.clamp(0, 4) as usize] }
}

/// The lengths a slow wave can have in the song's own time, in quarter notes.
pub const BEATS: [(&str, f32); 13] = [
    ("8 bars", 32.0), ("4 bars", 16.0), ("2 bars", 8.0), ("1 bar", 4.0), ("1/2", 2.0), ("1/4 dotted", 1.5), ("1/4", 1.0),
    ("1/4 triplet", 2.0 / 3.0), ("1/8 dotted", 0.75), ("1/8", 0.5), ("1/8 triplet", 1.0 / 3.0), ("1/16", 0.25), ("1/32", 0.125),
];

#[derive(Clone, Copy, Debug)]
pub struct Lfo { pub phase: f32, held: f32, noise: Noise }

impl Lfo {
    pub fn new(seed: u32) -> Lfo { let mut noise = Noise::new(seed.wrapping_mul(0x9e37_79b9) | 1); Lfo { phase: 0.0, held: noise.next(), noise } }

    /// `seconds` on at `hz`: -1 to 1.
    pub fn next(&mut self, wave: Slow, hz: f32, seconds: f32) -> f32 {
        self.phase += hz * seconds;
        if self.phase >= 1.0 {
            self.phase = self.phase.fract();
            self.held = self.noise.next();
        }
        self.at(wave)
    }

    /// Where the song has it: `beats` in quarter notes, `long` the length of a turn.
    pub fn follow(&mut self, wave: Slow, song: &Song, long: f32, seconds: f32) -> f32 {
        let Some(beats) = song.beats else { return self.next(wave, song.tempo / 60.0 / long, seconds) };
        let phase = (beats / f64::from(long)).rem_euclid(1.0) as f32;
        if phase < self.phase { self.held = self.noise.next(); }
        self.phase = phase;
        self.at(wave)
    }

    fn at(&self, wave: Slow) -> f32 {
        let p = self.phase;
        match wave {
            Slow::Sine => sine(p),
            Slow::Triangle => 1.0 - 4.0 * ((p + 0.25).fract() - 0.5).abs(),
            Slow::Saw => 1.0 - 2.0 * p,
            Slow::Square => if p < 0.5 { 1.0 } else { -1.0 },
            Slow::Random => self.held,
        }
    }
}

/// A value on its way to another, in a straight line over the frames of a stretch.
#[derive(Clone, Copy, Debug)]
pub struct Glide { pub now: f32, step: f32 }

impl Glide {
    pub fn new(value: f32) -> Glide { Glide { now: value, step: 0.0 } }
    pub fn to(&mut self, target: f32, frames: usize) { self.step = (target - self.now) / frames.max(1) as f32; }
    pub fn next(&mut self) -> f32 { self.now += self.step; self.now }
}
