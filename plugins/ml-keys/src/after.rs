// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! What stands between the pickups and the ear: tone controls into an amplifier that bends the one side of a wave sooner
//! than the other, a phaser of four stages, a chorus, a tremolo and a small loudspeaker in its box.

use std::f64::consts::PI;

use aquila_fx::filter::{Centre, Delay, Smooth, Svf, Tuning};
use aquila_fx::shape::{Bend, Lean, Shape};
use aquila_synths::osc::sine;

/// A filter of one pole that is right up to the top.
#[derive(Clone, Copy, Debug, Default)]
struct One(f64);

impl One {
    /// `g`: the tangent of half the corner's angle, over itself and one.
    fn low(&mut self, x: f64, g: f64) -> f64 {
        let v = (x - self.0) * g;
        let y = v + self.0;
        let held = y + v;
        self.0 = if held.abs() < 1e-15 { 0.0 } else { held };
        y
    }
}

fn corner(hz: f64, rate: f64) -> f64 { let g = (PI * (hz / rate).min(0.45)).tan(); g / (1.0 + g) }

fn gain(db: f32) -> f64 { 10f64.powf(f64::from(db) / 20.0) }

/// How far off its middle the amplifier works.
const LEAN: f64 = 0.28;

/// The tone controls and the amplifier, at twice the rate.
pub struct Amp { shelves: [[One; 2]; 2], corners: [f64; 2], bend: [Bend; 2], lean: Lean, still: [Centre; 2], glide: [Smooth; 4], goal: [f64; 4], rate: f64 }

impl Amp {
    pub fn new(rate: f64) -> Amp {
        Amp {
            shelves: Default::default(), corners: [corner(210.0, rate), corner(1300.0, rate)], bend: Default::default(), lean: Lean::new(Shape::Soft, LEAN), still: Default::default(),
            glide: [Smooth::new(1.0, 12.0, rate); 4], goal: [1.0; 4], rate,
        }
    }

    pub fn reset(&mut self) {
        (self.shelves, self.bend, self.still) = Default::default();
        // It rests off its middle, and has to be there before the first sample comes.
        for bend in &mut self.bend { bend.lean(&self.lean, 0.0); }
        for (glide, goal) in self.glide.iter_mut().zip(self.goal) { glide.jump(goal); }
    }

    /// `drive`: 0 to 1.
    pub fn set(&mut self, bass: f32, treble: f32, drive: f32) {
        let into = 0.45 * (4.8 * f64::from(drive)).exp2();
        // As loud as before: a little goes through as it is, much ends in a wave of one height.
        self.goal = [gain(bass), gain(treble), into, into.recip().hypot(0.15)];
    }

    pub fn run(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let mut now = [0.0; 4];
            for ((now, glide), goal) in now.iter_mut().zip(&mut self.glide).zip(self.goal) { *now = glide.to(goal); }
            let [bass, treble, into, back] = now;
            for (k, v) in [l, r].into_iter().enumerate() {
                let x = f64::from(*v);
                let x = x + (bass - 1.0) * self.shelves[k][0].low(x, self.corners[0]);
                let dull = self.shelves[k][1].low(x, self.corners[1]);
                let x = dull + treble * (x - dull);
                *v = (self.still[k].run(self.bend[k].lean(&self.lean, x * into), self.rate) * back) as f32;
            }
        }
    }
}

/// Four all-pass filters one after the other, whose corner goes up and down: beside the plain sound they cut two notches
/// that wander.
pub struct Phaser { stages: [[One; 4]; 2], last: [f64; 2], turn: f32, amount: Smooth, rate: f32 }

impl Phaser {
    pub fn new(rate: f32) -> Phaser { Phaser { stages: Default::default(), last: [0.0; 2], turn: 0.0, amount: Smooth::new(0.0, 25.0, f64::from(rate)), rate } }

    pub fn run(&mut self, amount: f32, hz: f32, left: &mut [f32], right: &mut [f32]) {
        if amount <= 0.0 && self.amount.now() == 0.0 { return; }
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let amount = self.amount.to(f64::from(amount));
            self.turn = (self.turn + hz / self.rate).fract();
            for (k, v) in [l, r].into_iter().enumerate() {
                // The right side runs a little ahead.
                let up = 0.5 + 0.5 * sine(self.turn + 0.14 * k as f32);
                let x = PI * f64::from(230.0 * (3.4 * up).exp2() / self.rate);
                // The tangent, near enough so far down.
                let g = x * (1.0 + x * x / 3.0);
                let g = g / (1.0 + g);
                let dry = f64::from(*v);
                let mut y = dry + 0.5 * amount * self.last[k];
                for stage in &mut self.stages[k] { y = 2.0 * stage.low(y, g) - y; }
                self.last[k] = if y.abs() < 1e-15 { 0.0 } else { y };
                // With what goes back in, six tenths of it cancel the plain sound.
                *v = ((dry + 0.6 * amount.powf(0.7) * (y - dry)) * (1.0 + 0.25 * amount)) as f32;
            }
        }
    }
}

/// Two short echoes whose times go up and down against each other, one for each side.
pub struct Chorus { line: Delay, soft: [Svf; 2], tuning: Tuning, turn: f32, amount: Smooth, rate: f32 }

impl Chorus {
    pub fn new(rate: f32) -> Chorus {
        Chorus { line: Delay::new((0.02 * rate) as usize), soft: Default::default(), tuning: Tuning::flat(8000.0, f64::from(rate)), turn: 0.0, amount: Smooth::new(0.0, 25.0, f64::from(rate)), rate }
    }

    pub fn reset(&mut self) { self.line.clear(); (self.soft, self.turn) = (Default::default(), 0.0); }

    pub fn run(&mut self, amount: f32, left: &mut [f32], right: &mut [f32]) {
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let amount = self.amount.to(f64::from(amount)) as f32;
            self.line.push(0.5 * (*l + *r));
            if amount <= 0.0 { continue; }
            self.turn = (self.turn + 0.62 / self.rate).fract();
            let move_by = (0.9 + 1.5 * amount) * sine(self.turn);
            for (k, v) in [l, r].into_iter().enumerate() {
                let ms = 7.5 + if k == 0 { move_by } else { -move_by };
                let wet = self.soft[k].low(&self.tuning, f64::from(self.line.between((0.001 * ms * self.rate).max(1.0)))) as f32;
                *v = *v * (1.0 - 0.3 * amount) + 0.75 * amount * wet;
            }
        }
    }
}

/// The loudness goes up and down, on both sides alike or from one to the other.
pub struct Tremolo { depth: [Smooth; 2] }

impl Tremolo {
    pub fn new(rate: f32) -> Tremolo { Tremolo { depth: [Smooth::new(0.0, 25.0, f64::from(rate)); 2] } }

    /// `turn` (0 to 1) at the start, and what each sample adds to it.
    pub fn run(&mut self, depth: f32, sides: bool, mut turn: f32, step: f32, left: &mut [f32], right: &mut [f32]) {
        let goal = if sides { [0.0, depth] } else { [depth, 0.0] };
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let [both, apart] = [0, 1].map(|k| self.depth[k].to(f64::from(goal[k])) as f32);
            turn += step;
            if both + apart <= 0.0 { continue; }
            // A little flatter at the top and the foot than a sine.
            let wave = sine(turn - turn.floor());
            let wave = wave * (1.25 - 0.25 * wave * wave);
            let through = |depth: f32, wave: f32| (1.0 - depth * (0.5 - 0.5 * wave)) * (1.0 + 0.25 * depth);
            let same = through(both, wave);
            (*l, *r) = (*l * same * through(apart, -wave), *r * same * through(apart, wave));
        }
    }
}

/// A loudspeaker of twelve inches in an open box: nothing far down or far up, a hollow and a voice of its own between.
pub struct Cabinet { parts: [[Svf; 6]; 2], tunings: [Tuning; 6], amount: Smooth }

/// Pitch, width and gain of what it lifts and lowers.
const CONE: [(f64, f64, f64); 3] = [(125.0, 1.3, 1.5), (430.0, 0.8, 0.66), (2500.0, 1.1, 1.75)];

impl Cabinet {
    pub fn new(rate: f32) -> Cabinet {
        let rate = f64::from(rate);
        let bell = |k: usize| Tuning::new(CONE[k].0, CONE[k].1, rate);
        // The two of the way down give 24 dB per octave without a bump.
        Cabinet { parts: Default::default(), tunings: [Tuning::new(78.0, 0.9, rate), bell(0), bell(1), bell(2), Tuning::new(4700.0, 0.54, rate), Tuning::new(4700.0, 1.31, rate)], amount: Smooth::new(0.0, 15.0, rate) }
    }

    pub fn reset(&mut self) { self.parts = Default::default(); }

    pub fn run(&mut self, on: bool, left: &mut [f32], right: &mut [f32]) {
        if !on && self.amount.now() == 0.0 { return; }
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let amount = self.amount.to(f64::from(u8::from(on)));
            for (v, parts) in [l, r].into_iter().zip(&mut self.parts) {
                let dry = f64::from(*v);
                let mut y = parts[0].high(&self.tunings[0], dry);
                for (k, (_, width, lift)) in CONE.into_iter().enumerate() { y += (lift - 1.0) / width * parts[k + 1].run(&self.tunings[k + 1], y)[1]; }
                for k in [4, 5] { y = parts[k].low(&self.tunings[k], y); }
                *v = (dry + amount * (0.9 * y - dry)) as f32;
            }
        }
        if !on && self.amount.now() == 0.0 { self.reset(); }
    }
}
