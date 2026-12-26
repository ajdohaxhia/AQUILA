// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The room the instrument stands in: what goes in is scattered by four all-pass filters on each side (M. R. Schroeder,
//! "Natural sounding artificial reverberation", 1962) and then runs round in eight delays that feed each other, whose
//! losses are set by how long the room rings (J.-M. Jot and A. Chaigne, "Digital delay networks for designing
//! artificial reverberators", 1991). Two of the delays swing a little, so that no tone of its own stands out.

use aquila_synths::filter::Delay;
use aquila_synths::osc::sine;

/// Milliseconds of the scatterers on each side, and of the delays.
const SCATTER: [[f32; 4]; 2] = [[2.31, 3.83, 5.97, 9.13], [2.57, 3.49, 6.41, 8.71]];
const ROUND: [f32; 8] = [24.7, 28.9, 32.3, 36.1, 41.9, 46.3, 52.7, 59.3];
/// Milliseconds by which the two that swing do so.
const SWING: f32 = 0.25;

fn settled(v: f32) -> f32 { if v.abs() < 1e-15 { 0.0 } else { v } }

pub struct Room {
    rate: f32,
    scatter: [[(Delay, usize); 4]; 2],
    round: [(Delay, usize); 8],
    soft: [f32; 8],
    /// What is left after each delay, in all and of the highs.
    keeps: [f32; 8],
    dull: f32,
    turn: f32,
    /// The loudest it was of late.
    pub level: f32,
}

impl Room {
    pub fn new(rate: f32) -> Room {
        let line = |ms: f32| { let long = ((0.001 * ms * rate) as usize).max(2); (Delay::new(long + 8 + (0.002 * SWING * rate) as usize), long) };
        let mut room = Room { rate, scatter: SCATTER.map(|side| side.map(line)), round: ROUND.map(line), soft: [0.0; 8], keeps: [0.0; 8], dull: 1.0, turn: 0.0, level: 0.0 };
        room.set(0.2);
        room
    }

    pub fn reset(&mut self) {
        for (line, _) in self.scatter.iter_mut().flatten().chain(&mut self.round) { line.clear(); }
        (self.soft, self.turn, self.level) = ([0.0; 8], 0.0, 0.0);
    }

    /// More of the room is a larger one as well: `much` from 0 to 1.
    pub fn set(&mut self, much: f32) {
        let seconds = 0.7 + 1.5 * much;
        for (keeps, ms) in self.keeps.iter_mut().zip(ROUND) { *keeps = 10f32.powf(-0.003 * ms / seconds); }
        self.dull = 1.0 - (-std::f32::consts::TAU * (4200.0 / self.rate).min(0.45)).exp();
    }

    /// Adds `wet` of what the room makes of both sides.
    pub fn run(&mut self, left: &mut [f32], right: &mut [f32], mut wet: impl FnMut() -> f32) {
        // In a still room nothing has to be reckoned.
        if self.level < 1e-6 && left.iter().chain(&*right).all(|v| v.abs() < 1e-7) {
            for _ in 0..left.len() { wet(); }
            return;
        }
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let mut into = [*l, *r];
            for (v, side) in into.iter_mut().zip(&mut self.scatter) {
                for (line, long) in side {
                    let old = line.tap(*long - 1);
                    let new = settled(*v + 0.62 * old);
                    *v = old - 0.62 * new;
                    line.push(new);
                }
            }
            self.turn = (self.turn + 0.41 / self.rate).fract();
            let swing = [sine(self.turn), sine(self.turn + 0.31)].map(|s| (1.0 + s) * 0.0005 * SWING * self.rate);
            let mut out = [0.0; 8];
            for (k, (line, long)) in self.round.iter().enumerate() {
                let v = match k { 2 => line.between(*long as f32 - 1.0 + swing[0]), 5 => line.between(*long as f32 - 1.0 + swing[1]), _ => line.tap(*long - 1) };
                self.soft[k] = settled(self.soft[k] + (v - self.soft[k]) * self.dull);
                out[k] = self.soft[k] * self.keeps[k];
            }
            // Each is fed by all: what comes round again keeps its strength in all.
            let all = out.iter().sum::<f32>() * 0.25;
            for (k, (line, _)) in self.round.iter_mut().enumerate() { line.push(settled(out[k] - all + if k % 2 == 0 { into[0] } else { into[1] })); }
            let heard = [out[0] - out[2] + out[4] - out[6] + 0.5 * out[7], out[1] - out[3] + out[5] - out[7] - 0.5 * out[4]].map(|v| 0.42 * v);
            self.level = (self.level * (1.0 - 4.0 / self.rate)).max(heard[0].abs().max(heard[1].abs()));
            let wet = wet();
            (*l, *r) = (*l + wet * heard[0], *r + wet * heard[1]);
        }
    }
}
