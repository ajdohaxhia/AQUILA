// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The strings nobody plucks: one for each tone of an octave. They take up what agrees with them, slowly, and go on when
//! the plucked one has stopped, as the open strings of a harp or a guitar do.

use std::f64::consts::TAU;

const STRINGS: usize = 12;
/// The lowest of them.
const FIRST: f64 = 48.0;

pub struct Open {
    rate: f32,
    line: Vec<[f32; STRINGS]>,
    at: usize,
    /// Whole samples from one turn to the next, and the all-pass that makes the rest of one.
    back: [usize; STRINGS],
    part: [f32; STRINGS],
    held: [f32; STRINGS],
    low: [f32; STRINGS],
    share: [f32; STRINGS],
    pole: f32,
    side: [[f32; STRINGS]; 2],
    /// How much of them is heard, now and at the end of the next stretch.
    amount: [f32; 2],
    loud: f32,
}

impl Open {
    pub fn new(rate: f32) -> Open {
        let zero = [0.0; STRINGS];
        let longest = (rate as f64 / 125.0) as usize + 4;
        let side = std::array::from_fn(|side| std::array::from_fn(|k| {
            // By turns to the left and to the right.
            let place = 0.7 * (k as f32 / 5.5 - 1.0) * if k % 2 == 0 { 1.0 } else { -1.0 };
            1.0 + if side == 0 { -place } else { place }
        }));
        let mut open = Open { rate, line: vec![zero; longest.next_power_of_two()], at: 0, back: [2; STRINGS], part: zero, held: zero, low: zero, share: zero, pole: 0.0, side, amount: [0.0; 2], loud: 0.0 };
        open.tune(3.5, 0.03);
        open
    }

    /// `decay`: seconds to -60 dB; `damp`: what the highs lose on top, as for the strings that are plucked.
    pub fn tune(&mut self, decay: f32, damp: f32) {
        let rate = f64::from(self.rate);
        // One pole for all: what a partial at 3 kHz loses in a turn of the middle one of them.
        let (hz, up) = (185.0, TAU * (3000.0 / rate).min(0.3));
        let r = 10f64.powf(-3.0 * f64::from(damp) * 9.0 / hz);
        let q = (1.0 - r * r * up.cos()) / (1.0 - r * r).max(1e-9);
        let pole = 1.0 / (q + (q * q - 1.0).max(0.0).sqrt());
        self.pole = pole as f32;
        for k in 0..STRINGS {
            let hz = 440.0 * ((FIRST + k as f64 - 69.0) / 12.0).exp2();
            let w = TAU * hz / rate;
            let through = (1.0 - pole) / (1.0 - 2.0 * pole * w.cos() + pole * pole).sqrt();
            let keep = (10f64.powf(-3.0 / (hz * f64::from(decay.max(0.05)))) / through).min(0.99999);
            self.share[k] = (keep * (1.0 - pole)) as f32;
            let rest = rate / hz - (pole * w.sin()).atan2(1.0 - pole * w.cos()) / w;
            let whole = (rest - 0.4).floor();
            // An all-pass that is late by `rest - whole` at the pitch itself.
            let late = (rest - whole) * w;
            self.part[k] = ((w - late) * 0.5).sin() as f32 / ((w + late) * 0.5).sin() as f32;
            self.back[k] = (whole as usize).clamp(1, self.line.len() - 1);
        }
    }

    pub fn reset(&mut self) {
        self.line.fill([0.0; STRINGS]);
        (self.held, self.low, self.loud, self.amount[0]) = ([0.0; STRINGS], [0.0; STRINGS], 0.0, self.amount[1]);
    }

    pub fn set(&mut self, amount: f32) { self.amount[1] = amount; }
    pub fn ringing(&self) -> bool { self.loud > 2e-6 }

    /// Adds them to what the plucked strings play.
    pub fn run(&mut self, left: &mut [f32], right: &mut [f32]) {
        if self.amount == [0.0; 2] { self.loud = 0.0; return; }
        let mask = self.line.len() - 1;
        let step = (self.amount[1] - self.amount[0]) / left.len().max(1) as f32;
        let mut most = 0.0f32;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let x = 0.5 * (*l + *r);
            let mut y: [f32; STRINGS] = std::array::from_fn(|k| self.line[self.at.wrapping_sub(self.back[k]) & mask][k]);
            let (mut a, mut b) = (0.0, 0.0);
            for k in 0..STRINGS {
                let v = self.part[k] * y[k] + self.held[k];
                self.held[k] = y[k] - self.part[k] * v;
                self.low[k] = v * self.share[k] + self.low[k] * self.pole;
                // As loud as what drives it, once it has had the time.
                y[k] = self.low[k] + x * (1.0 - self.share[k] - self.pole).max(0.0);
                if y[k].abs() < 1e-15 { y[k] = 0.0; }
                a += y[k] * self.side[0][k];
                b += y[k] * self.side[1][k];
            }
            self.line[self.at & mask] = y;
            self.at = self.at.wrapping_add(1);
            self.amount[0] += step;
            (*l, *r) = (*l + a * self.amount[0], *r + b * self.amount[0]);
            most = most.max(a.abs()).max(b.abs());
        }
        for v in self.held.iter_mut().chain(&mut self.low) { if v.abs() < 1e-15 { *v = 0.0; } }
        self.loud = most;
        self.amount[0] = self.amount[1];
    }
}
