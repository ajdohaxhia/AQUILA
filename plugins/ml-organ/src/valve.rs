// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The preamplifier: a valve that is bent off its middle, so that it adds even harmonics as well as odd ones, at twice
//! the rate; a tone control after it; and what the wood and the horn of the cabinet do to the sound before it turns.

use aquila_fx::shape::{Bend, Lean, Shape};
use aquila_synths::filter::{Svf, Tuning};
use aquila_synths::half::Half;

use crate::along;

/// The sample in the middle between two, from the six on either side of it.
const BETWEEN: [f32; 6] = [0.622_43, -0.172_8, 0.070_81, -0.027_25, 0.008_23, -0.001_42];
const SIDE: usize = BETWEEN.len();

/// How loud a usual chord is, against what the valve can take: knowing it, more drive is not simply louder.
const USUAL: f32 = 0.144;

/// How narrow the horn's own middle is.
const HORN: f64 = 0.8;

/// The part of a sound that lies under a corner; over it, it fades by 6 dB an octave.
#[derive(Clone, Copy, Debug)]
struct Gentle { part: f32, low: f32 }

impl Gentle {
    fn new(hz: f32, rate: f32) -> Gentle { Gentle { part: 1.0 - (-std::f32::consts::TAU * hz / rate).exp(), low: 0.0 } }
    fn low(&mut self, x: f32) -> f32 {
        self.low += self.part * (x - self.low);
        if self.low.abs() < 1e-15 { self.low = 0.0; }
        self.low
    }
}

pub struct Valve {
    past: [f32; 2 * SIDE],
    lean: Lean,
    bend: Bend,
    half: Half,
    /// Bass that is held back before the valve, which it would choke, and given back after it.
    held: Gentle,
    given: Gentle,
    /// What stands still, as the valve leans to one side.
    still: [Gentle; 2],
    /// Where the tone control parts the lows from the highs.
    split: Gentle,
    /// The drum's box ends in the bass, the horn is loudest in the middle, and neither gives the highest.
    cabinet: [(Svf, Tuning); 3],
}

impl Valve {
    pub fn new(rate: f32) -> Valve {
        Valve {
            past: [0.0; 2 * SIDE], lean: Lean::new(Shape::Soft, 0.0), bend: Bend::default(), half: Half::default(),
            held: Gentle::new(120.0, rate), given: Gentle::new(60.0, rate), still: [Gentle::new(14.0, rate); 2], split: Gentle::new(650.0, rate),
            cabinet: [(36.0, 0.8), (2200.0, HORN), (5600.0, 0.9)].map(|(hz, q)| (Svf::default(), Tuning::new(hz, q, f64::from(rate)))),
        }
    }

    pub fn reset(&mut self) {
        (self.past, self.bend, self.half) = ([0.0; 2 * SIDE], Bend::default(), Half::default());
        for (filter, _) in &mut self.cabinet { *filter = Svf::default(); }
        for part in [&mut self.held, &mut self.given, &mut self.split].into_iter().chain(&mut self.still) { part.low = 0.0; }
    }

    /// `drive`: 0 to 1, before and after these frames. `tone`: what the lows and the highs are multiplied with.
    pub fn run(&mut self, x: &mut [f32], drive: [f32; 2], tone: [[f32; 2]; 2]) {
        let frames = x.len();
        self.lean.to(Shape::Soft, f64::from(0.04 + 0.24 * drive[1]));
        let into = drive.map(|drive| 10f32.powf(1.8 * drive));
        let out = into.map(|into| ((1.0 + (USUAL * into).powi(2)) / (1.0 + USUAL * USUAL)).sqrt() / into);
        let ways = along(into, frames).zip(along(out, frames)).zip(along(tone[0], frames).zip(along(tone[1], frames)));
        for (x, ((into, out), (low, high))) in x.iter_mut().zip(ways) {
            self.past.copy_within(..2 * SIDE - 1, 1);
            self.past[0] = *x - 0.5 * self.held.low(*x);
            let middle: f32 = (0..SIDE).map(|k| BETWEEN[k] * (self.past[SIDE - 1 - k] + self.past[SIDE + k])).sum();
            let [first, second] = [self.past[SIDE], middle].map(|v| self.bend.lean(&self.lean, f64::from(v * into)) as f32);
            let mut y = self.half.down(first, second) * out;
            for still in &mut self.still { y -= still.low(y); }
            y += self.given.low(y);
            let lows = self.split.low(y);
            *x = low * lows + high * (y - lows);
        }
    }

    /// The cabinet's own voice, `share` of it.
    pub fn cabinet(&mut self, x: &mut [f32], share: [f32; 2]) {
        let frames = x.len();
        let [(drum, bass), (horn, middle), (both, top)] = &mut self.cabinet;
        for (x, share) in x.iter_mut().zip(along(share, frames)) {
            let v = drum.high(bass, f64::from(*x));
            // 3 dB more in the horn's middle, and 3 dB in all, which the speaker takes away as it turns.
            let v = v + 0.42 / HORN * horn.run(middle, v)[1];
            *x += share * (1.4 * both.low(top, v) as f32 - *x);
        }
    }
}
