// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Vibrato and chorus: a line of coils and capacitors, along which a sound takes about a thousandth of a second, and a
//! wiper that runs along it and back 6.9 times a second (after K. J. Werner, W. R. Dunkel and F. G. Germain, DAFx-16).
//! What the wiper finds is later, then sooner, so the pitch sways, and the line takes a little off the highs. With the
//! plain sound beside it, it is the chorus.

use aquila_synths::osc::sine;

use crate::{along, near};

pub const NAMES: &[&str] = &["Off", "V1", "C1", "V2", "C2", "V3", "C3"];

const PARTS: usize = 24;
/// What one coil and its capacitor hold a sound up for, in seconds.
const EACH: f32 = 38e-6;
/// The share that is lost in each.
const LOSS: f32 = 0.0045;
const TURNS: f32 = 6.9;

pub struct Scanner {
    /// How many steps the line takes in a frame, and how far it gets in one.
    cuts: usize,
    pace: f32,
    rate: f32,
    /// The coils' currents, and the capacitors' voltages after the sound itself.
    coils: [f32; PARTS],
    line: [f32; PARTS + 1],
    turn: f32,
    /// How far along the line the wiper goes, how loud the plain sound is, and how loud what the wiper finds.
    now: [f32; 3],
}

/// The same for each of the seven settings.
fn setting(which: usize) -> [f32; 3] {
    let reach = [0.0, 0.44, 0.44, 0.67, 0.67, 1.0, 1.0][which.min(6)] * PARTS as f32;
    // In the chorus the plain sound is the stronger one: where the two meet against each other, something is left.
    if which == 0 { [0.0, 1.0, 0.0] } else if which.is_multiple_of(2) { [reach, 0.78, 0.55] } else { [reach, 0.0, 1.05] }
}

impl Scanner {
    pub fn new(rate: f32) -> Scanner {
        // Over a step of 1 the sum would run away.
        let cuts = (1.0 / (0.7 * EACH * rate)).ceil().max(1.0);
        Scanner { cuts: cuts as usize, pace: 1.0 / (cuts * EACH * rate), rate, coils: [0.0; PARTS], line: [0.0; PARTS + 1], turn: 0.0, now: setting(0) }
    }

    pub fn reset(&mut self, which: usize) { (self.coils, self.line, self.turn, self.now) = ([0.0; PARTS], [0.0; PARTS + 1], 0.0, setting(which)); }

    fn step(&mut self) {
        let (pace, coils, line) = (self.pace, &mut self.coils, &mut self.line);
        for k in 0..PARTS { coils[k] += pace * (line[k] - line[k + 1] - LOSS * coils[k]); }
        for k in 1..PARTS { line[k] += pace * (coils[k - 1] - coils[k] - LOSS * line[k]); }
        // The end: half a capacitor and a resistor that swallows what arrives, so that nothing comes back.
        line[PARTS] = (line[PARTS] * (1.0 - pace) + 2.0 * pace * coils[PARTS - 1]) / (1.0 + pace);
    }

    /// `speed`: the motor's, which turns the wiper too. `share`: how far the settings get towards a new one.
    pub fn run(&mut self, which: usize, speed: f32, share: f32, x: &mut [f32]) {
        let mut goal = setting(which);
        // The wiper's reach is a delay, and moving it bends the pitch: it is there before the wiper is heard, stays while
        // that fades out, and takes its time from one setting to another.
        if which == 0 { goal[0] = self.now[0]; } else if self.now[2] == 0.0 { self.now[0] = goal[0]; }
        let reach = near(&mut self.now[0], goal[0], 0.2 * share);
        let (plain, swayed) = (near(&mut self.now[1], goal[1], share), near(&mut self.now[2], goal[2], share));
        if swayed == [0.0; 2] {
            (self.coils, self.line) = ([0.0; PARTS], [0.0; PARTS + 1]);
            return;
        }
        let frames = x.len();
        for (x, (reach, (plain, swayed))) in x.iter_mut().zip(along(reach, frames).zip(along(plain, frames).zip(along(swayed, frames)))) {
            self.line[0] = *x;
            for _ in 0..self.cuts { self.step(); }
            self.turn += TURNS * speed / self.rate;
            if self.turn >= 1.0 { self.turn -= 1.0; }
            // Half a straight run there and back, half a round one: it does not turn on the spot.
            let run = 0.5 * (1.0 - (2.0 * self.turn - 1.0).abs()) + 0.25 * (1.0 - sine(self.turn + 0.25));
            let at = (reach * run).clamp(0.0, PARTS as f32);
            let k = (at as usize).min(PARTS - 1);
            let found = self.line[k] + (at - k as f32) * (self.line[k + 1] - self.line[k]);
            *x = plain * *x + swayed * found;
        }
        for v in self.coils.iter_mut().chain(&mut self.line) { if v.abs() < 1e-15 { *v = 0.0; } }
    }
}
