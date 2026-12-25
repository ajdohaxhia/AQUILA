// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Waves whose edges do not fold back as other notes: at every edge a short correction, worked out once, is laid over
//! the twelve samples around it, exactly where between two samples the edge falls (band-limited steps and ramps, after
//! E. Brandt, "Hard Sync Without Aliasing", 2001, and F. Esqueda, V. Välimäki and S. Bilbao, 2016). They are made to run
//! at twice the host's rate.

use std::f64::consts::PI;
use std::sync::OnceLock;

/// How many samples before and after an edge the correction reaches; the wave is late by it.
pub const HALF: usize = 6;
const PLACES: usize = 256;

type Table = Vec<[f32; 2 * HALF]>;

/// What a jump of 1, and a bend of 1 per sample, lack at the samples around them.
struct Tables { step: Table, ramp: Table }

fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(|| {
        const FINE: usize = 16;
        let (reach, each) = (HALF as f64, 1.0 / (PLACES * FINE) as f64);
        let all = 2 * HALF * PLACES * FINE;
        // A sound without what lies over the middle of the band, faded out at both ends after J. F. Kaiser: at twice
        // the host's rate, nothing that could fold back under 20 kHz is louder than -100 dB.
        let bessel = |x: f64| { let (mut sum, mut part) = (1.0, 1.0); for k in 1..40 { part *= (x / 2.0 / f64::from(k)).powi(2); sum += part; } sum };
        let pulse = |t: f64| {
            let x = PI * t;
            let sinc = if x.abs() < 1e-9 { 1.0 } else { x.sin() / x };
            sinc * bessel(10.0 * (1.0 - (t / reach).powi(2)).max(0.0).sqrt())
        };
        let (mut sum, mut steps) = (0.0, Vec::with_capacity(all + 1));
        for k in 0..=all {
            steps.push(sum);
            sum += pulse((k as f64 + 0.5) * each - reach) * each;
        }
        let total = steps[all];
        // Less the jump itself.
        for (k, v) in steps.iter_mut().enumerate() { *v = *v / total - if k >= all / 2 { 1.0 } else { 0.0 }; }
        let mut sum = 0.0;
        let ramps: Vec<f64> = steps.windows(2).map(|pair| { let v = sum; sum += (pair[0] + pair[1]) / 2.0 * each; v }).chain([0.0]).collect();
        // `late`: how long ago the edge was, 0 to 1. The jump belongs to the sample after it.
        let table = |of: &[f64]| (0..=PLACES).map(|late| std::array::from_fn(|k| {
            let at = (k * PLACES + late) * FINE;
            let v = of[at];
            // The first sample at or after the edge has it whole already.
            if k + 1 == HALF && late == PLACES { (v + if of[all / 2] < -0.4 { 1.0 } else { 0.0 }) as f32 } else { v as f32 }
        })).collect();
        Tables { step: table(&steps), ramp: table(&ramps) }
    })
}

/// A line of samples to come, on which edges are laid.
#[derive(Clone, Debug)]
pub struct Line { v: [f32; 16], at: usize, tables: &'static Tables }

impl std::fmt::Debug for Tables {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { f.write_str("Tables") }
}

impl Default for Line {
    fn default() -> Self { Line { v: [0.0; 16], at: 0, tables: tables() } }
}

impl Line {
    fn lay(&mut self, table: impl Fn(&'static Tables) -> &'static Table, height: f32, late: f32) {
        let place = late.clamp(0.0, 1.0) * PLACES as f32;
        let (k, part) = ((place as usize).min(PLACES - 1), place - (place as usize).min(PLACES - 1) as f32);
        let table = table(self.tables);
        let (a, b) = (&table[k], &table[k + 1]);
        for n in 0..2 * HALF { self.v[(self.at + n) & 15] += height * (a[n] + part * (b[n] - a[n])); }
    }

    /// The wave jumped by `height`, `late` of a sample ago.
    pub fn step(&mut self, height: f32, late: f32) { self.lay(|t| &t.step, height, late); }
    /// Its slope changed by `bend` per sample.
    pub fn ramp(&mut self, bend: f32, late: f32) { self.lay(|t| &t.ramp, bend, late); }

    /// The plain wave's next value goes in, the finished one of [`HALF`] samples ago comes out.
    pub fn next(&mut self, plain: f32) -> f32 {
        self.v[(self.at + HALF) & 15] += plain;
        let out = std::mem::take(&mut self.v[self.at]);
        self.at = (self.at + 1) & 15;
        out
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Wave { Sine, Triangle, #[default] Saw, Pulse }

impl Wave {
    pub const NAMES: &'static [&'static str] = &["Sine", "Triangle", "Saw", "Pulse"];
    pub fn of(k: i32) -> Wave { [Wave::Sine, Wave::Triangle, Wave::Saw, Wave::Pulse][k.clamp(0, 3) as usize] }

    /// The plain wave at `phase` (0 to 1); `width`: the share of a turn a pulse is up.
    fn plain(self, phase: f32, width: f32) -> f32 {
        match self {
            Wave::Sine => sine(phase),
            Wave::Triangle => 1.0 - 4.0 * (phase - 0.5).abs(),
            Wave::Saw => 2.0 * phase - 1.0,
            Wave::Pulse => if phase < width { 1.0 } else { -1.0 },
        }
    }

    /// Its slope per turn.
    fn slope(self, phase: f32) -> f32 {
        match self {
            Wave::Sine => (std::f32::consts::TAU * phase).cos() * std::f32::consts::TAU,
            Wave::Triangle => if phase < 0.5 { 4.0 } else { -4.0 },
            Wave::Saw => 2.0,
            Wave::Pulse => 0.0,
        }
    }
}

/// The sine of a turn's share, as exact as its type: a polynomial, as it is needed for every sample.
pub fn sine(phase: f32) -> f32 {
    // To a quarter turn on either side of nothing.
    let x = phase - (phase + 0.5).floor();
    let x = if x > 0.25 { 0.5 - x } else if x < -0.25 { -0.5 - x } else { x };
    let y = x * x;
    x * (6.283_185_3 + y * (-41.341_702 + y * (81.605_25 + y * (-76.705_86 + y * (42.058_69 - y * 15.094_64)))))
}

/// One oscillator.
#[derive(Clone, Debug, Default)]
pub struct Osc {
    pub phase: f32,
    wave: Wave,
    /// A pulse is up. It goes down once in a turn, however its width moves.
    up: bool,
    line: Line,
}

impl Osc {
    pub fn reset(&mut self, phase: f32) { *self = Osc { phase: phase.rem_euclid(1.0), up: true, ..Osc::default() }; }

    fn plain(&self, wave: Wave) -> f32 {
        match wave {
            Wave::Pulse => if self.up { 1.0 } else { -1.0 },
            _ => wave.plain(self.phase, 0.5),
        }
    }

    /// The next sample, `step` turns on. `sync`: another oscillator came round so long ago (a share of a sample), which
    /// starts this one anew. Also how long ago this one came round, if it did.
    pub fn next(&mut self, wave: Wave, step: f32, width: f32, sync: Option<f32>) -> (f32, Option<f32>) {
        let step = step.clamp(0.0, 0.49);
        let mut round = None;
        if wave != self.wave {
            let was = self.plain(self.wave);
            self.wave = wave;
            self.line.step(self.plain(wave) - was, 0.0);
        }
        match sync {
            None => self.turn(wave, step, step, width, 0.0, &mut round),
            Some(late) => {
                self.turn(wave, step * (1.0 - late), step, width, late, &mut round);
                let (was, slope) = (self.plain(wave), wave.slope(self.phase));
                (self.phase, self.up) = (0.0, true);
                self.line.step(self.plain(wave) - was, late);
                if wave != Wave::Pulse { self.line.ramp((wave.slope(0.0) - slope) * step, late); }
                self.turn(wave, step * late, step, width, 0.0, &mut round);
            }
        }
        // A pulse without its standing part, which would move with the width.
        let still = if wave == Wave::Pulse { 2.0 * width - 1.0 } else { 0.0 };
        (self.line.next(self.plain(wave) - still), round)
    }

    /// Turns by `by`; `rest` of the sample comes after it.
    fn turn(&mut self, wave: Wave, by: f32, step: f32, width: f32, rest: f32, round: &mut Option<f32>) {
        let to = self.phase + by;
        // How long ago a place on the way was passed.
        let ago = |place: f32| if step > 0.0 { rest + (to - place) / step } else { rest };
        match wave {
            Wave::Pulse => {
                if self.up && to >= width { (self.up, _) = (false, self.line.step(-2.0, ago(width))); }
                if to >= 1.0 {
                    if !self.up { (self.up, _) = (true, self.line.step(2.0, ago(1.0))); }
                    if to - 1.0 >= width { (self.up, _) = (false, self.line.step(-2.0, ago(1.0 + width))); }
                }
            }
            Wave::Saw => if to >= 1.0 { self.line.step(-2.0, ago(1.0)); },
            Wave::Triangle => {
                if self.phase < 0.5 && to >= 0.5 { self.line.ramp(-8.0 * step, ago(0.5)); }
                if to >= 1.0 { self.line.ramp(8.0 * step, ago(1.0)); }
            }
            Wave::Sine => {}
        }
        if to >= 1.0 { *round = Some(ago(1.0).clamp(0.0, 1.0)); }
        self.phase = if to >= 1.0 { to - 1.0 } else { to };
    }
}

/// A square an octave below an oscillator, turned over each time that one comes round.
#[derive(Clone, Debug)]
pub struct Below { up: bool, line: Line }

impl Default for Below {
    fn default() -> Self { Below { up: true, line: Line::default() } }
}

impl Below {
    pub fn next(&mut self, round: Option<f32>) -> f32 {
        if let Some(late) = round {
            self.line.step(if self.up { -2.0 } else { 2.0 }, late);
            self.up = !self.up;
        }
        self.line.next(if self.up { 1.0 } else { -1.0 })
    }
}

/// White noise.
#[derive(Clone, Copy, Debug)]
pub struct Noise(u32);

impl Noise {
    pub fn new(seed: u32) -> Noise { Noise(seed | 1) }
    /// -1 to 1.
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / (1u32 << 31) as f32 - 1.0
    }
}
