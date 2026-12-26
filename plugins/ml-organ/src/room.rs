// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The room the speaker stands in: eight echoes of different lengths that feed each other and grow dense (after J.-M.
//! Jot and A. Chaigne, AES 1991), behind six short ones that smear what goes in (after M. R. Schroeder, JAES 1962). The
//! knob opens it from a small stage to a church.

use aquila_synths::filter::Delay;
use aquila_synths::osc::sine;

use crate::along;

/// In seconds; none a multiple of another.
const ECHOES: [f32; 8] = [0.0297, 0.0353, 0.0411, 0.0467, 0.0523, 0.0593, 0.0661, 0.0739];
const SMEARS: [f32; 6] = [0.0017, 0.0031, 0.0043, 0.0079, 0.0113, 0.0167];
/// Before the first of them arrives.
const WAY: f32 = 0.011;
/// How far the echoes wander, so that a long chord does not ring.
const SWAY: f32 = 0.000_25;

pub struct Room {
    rate: f32,
    way: Delay,
    smears: [Delay; 6],
    echoes: [Delay; 8],
    /// What is left of each echo once round, how fast it loses its highs, and what it had of them.
    back: [f32; 8],
    dull: f32,
    soft: [f32; 8],
    /// Bass that would boom.
    low: f32,
    turn: f32,
    sways: [f32; 4],
    /// How loud it was at the end of the last frames, and whether it holds any sound.
    wet: f32,
    full: bool,
    /// How far its door is open: a chord that is held already comes in softly.
    door: f32,
}

impl Room {
    pub fn new(rate: f32) -> Room {
        let line = |seconds: f32| Delay::new((seconds * rate) as usize + 8);
        Room {
            rate, way: line(WAY), smears: SMEARS.map(line), echoes: ECHOES.map(|long| line(long + 2.0 * SWAY)), back: [0.0; 8],
            dull: 1.0 - (-std::f32::consts::TAU * 4200.0 / rate).exp(), soft: [0.0; 8], low: 0.0, turn: 0.0,
            sways: [0.0; 4], wet: 0.0, full: false, door: 1.0,
        }
    }

    pub fn reset(&mut self) {
        self.way.clear();
        for line in self.smears.iter_mut().chain(&mut self.echoes) { line.clear(); }
        (self.soft, self.low, self.turn, self.sways) = ([0.0; 8], 0.0, 0.0, [0.0; 4]);
        (self.wet, self.full, self.door) = (0.0, false, 1.0);
    }

    /// Seconds until a sound is 60 dB down.
    pub fn seconds(size: f32) -> f32 { 0.5 * 9f32.powf(size) }

    /// `size`: the knob, 0 to 1, where it is on its way.
    pub fn run(&mut self, size: f32, left: &mut [f32], right: &mut [f32]) {
        if size <= 0.0 {
            if self.full { self.reset(); }
            self.door = 0.0;
            return;
        }
        let back = ECHOES.map(|long| 0.001f32.powf(long / Room::seconds(size)));
        // The longer a room rings, the more of a held chord gathers in it: that is taken off again.
        let wet = 0.4 * size.powf(1.2) * (1.0 - back[4] * back[4]).sqrt();
        if !self.full { (self.back, self.full) = (back, true); }
        let frames = left.len();
        // Once round in ten seconds.
        self.turn = (self.turn + 0.1 * frames as f32 / self.rate).fract();
        let goals: [f32; 4] = std::array::from_fn(|k| SWAY * self.rate * (1.0 + sine(self.turn * (k + 1) as f32 + 0.25 * k as f32)));
        let steps: [f32; 4] = std::array::from_fn(|k| (goals[k] - self.sways[k]) / frames.max(1) as f32);
        let less: [f32; 8] = std::array::from_fn(|k| (back[k] - self.back[k]) / frames.max(1) as f32);
        let at = |seconds: f32| (seconds * self.rate) as usize;
        for ((l, r), wet) in left.iter_mut().zip(right.iter_mut()).zip(along([self.wet, wet], frames)) {
            self.way.push(0.5 * self.door * (*l + *r));
            self.door = (self.door + 40.0 / self.rate).min(1.0);
            let mut x = self.way.tap(at(WAY));
            self.low += (x - self.low) * (700.0 / self.rate).min(1.0);
            x -= self.low;
            for (line, long) in self.smears.iter_mut().zip(SMEARS) {
                let was = line.tap(at(long) - 1);
                let into = x + 0.62 * was;
                line.push(into);
                x = was - 0.62 * into;
            }
            for (sway, step) in self.sways.iter_mut().zip(steps) { *sway += step; }
            let mut v: [f32; 8] = std::array::from_fn(|k| {
                let long = ECHOES[k] * self.rate + if k % 2 == 0 { self.sways[k / 2] } else { 0.0 };
                let heard = self.echoes[k].between(long.max(1.0));
                self.soft[k] += self.dull * (heard - self.soft[k]);
                self.soft[k]
            });
            let sides = [v[0] - v[2] + v[4] - v[6], v[1] - v[3] + v[5] - v[7]];
            for ((v, back), less) in v.iter_mut().zip(&mut self.back).zip(less) {
                *back += less;
                *v *= *back;
            }
            // Each into all: three rounds of sums and differences.
            for far in [1, 2, 4] {
                for k in (0..8).filter(|k| k & far == 0) { (v[k], v[k + far]) = (v[k] + v[k + far], v[k] - v[k + far]); }
            }
            for (k, line) in self.echoes.iter_mut().enumerate() {
                let into = v[k] * 0.353_553_4 + if k < 4 { x } else { -x };
                line.push(if into.abs() < 1e-15 { 0.0 } else { into });
            }
            (*l, *r) = (*l + wet * sides[0], *r + wet * sides[1]);
        }
        self.wet = wet;
        for v in self.soft.iter_mut().chain([&mut self.low]) { if v.abs() < 1e-15 { *v = 0.0; } }
    }
}
