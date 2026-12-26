// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Up to two strings side by side, each swinging in two directions: four waves. A wave goes round a delay line as long
//! as its pitch (D. A. Jaffe and J. O. Smith, "Extensions of the Karplus-Strong Plucked-String Algorithm", 1983;
//! M. Karjalainen, V. Välimäki and T. Tolonen, "Plucked-String Models", 1998), and one pole takes what the string and
//! the air take in a turn. A row of all-passes lets the high partials of a stiff string run ahead (J. Rauhala and
//! V. Välimäki, "Tunable Dispersion Filter Design for Piano Synthesis", 2006). Where a string comes down on its bridge
//! it is shorter for as long as it lies there: a second row of all-passes, turned by the wave itself, which can neither
//! add nor take away anything (J. R. Pierce and S. A. Van Duyne, "A passive nonlinear digital filter design", 1997).
//! What all of them are late by at the pitch is worked out and taken from the line, so that the string stays in tune.

use std::f64::consts::{PI, TAU};

pub const WAVES: usize = 4;
pub type Four = [f32; WAVES];

/// The all-passes of a stiff string, and those of its place on the bridge.
const ROW: usize = 8;
const LIE: usize = 6;
/// The lowest pitch there is room for, in Hz.
const LOWEST: f64 = 15.0;
/// Seconds from one length to another when a finger comes down elsewhere.
const JUMP: f32 = 0.004;
/// How much of the second direction is heard beside the first.
pub const ASIDE: f32 = 0.4;

fn settled(v: f32) -> f32 { if v.abs() < 1e-15 { 0.0 } else { v } }

/// What a wave shall be.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Want {
    pub hz: f32,
    /// Seconds in which the lowest partial falls by 60 dB.
    pub decay: f32,
    /// What a partial at 1 kHz loses on top of that, in sixties of dB a second. It grows with the frequency's square.
    pub damp: f32,
    /// Partial n lies at n sqrt(1 + stiff n²).
    pub stiff: f32,
    /// How much shorter the string gets on its bridge, as a share of its length.
    pub lie: f32,
}

/// What runs in the loop of the waves, one value each.
#[derive(Clone, Copy, Debug, Default)]
struct Loop { back: Four, long: Four, share: Four, pole: Four, turn: Four, drain: Four, range: Four }

impl Loop {
    fn parts(&mut self) -> [&mut Four; 7] {
        [&mut self.back, &mut self.long, &mut self.share, &mut self.pole, &mut self.turn, &mut self.drain, &mut self.range]
    }
}

// ---- What each part of the loop is late by at the angle `w`, in samples ---------------------------------------------

fn late_pole(pole: f64, w: f64) -> f64 { (pole * w.sin()).atan2(1.0 - pole * w.cos()) / w }

/// One all-pass (-a + z⁻¹) / (1 - a z⁻¹).
fn late_pass(a: f64, w: f64) -> f64 { 1.0 + 2.0 * late_pole(a, w) }

/// What takes the standing part out: how late, and how much it lets through.
fn late_drain(k: f64, w: f64) -> (f64, f64) {
    let q = 1.0 - k;
    let size = (1.0 - 2.0 * q * w.cos() + q * q).sqrt();
    (0.5 - PI / (2.0 * w) + late_pole(q, w), 2.0 * (w / 2.0).sin() / size)
}

/// The weights of four samples in a row for a place `t` after the second one.
fn between(t: f32) -> [f32; 4] {
    let (a, b, c) = (t + 1.0, t - 1.0, t - 2.0);
    [-t * b * c / 6.0, a * b * c / 2.0, -a * t * c / 2.0, a * t * b / 6.0]
}

fn late_between(back: f64, w: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (k, c) in between(back.fract() as f32).into_iter().enumerate() {
        let (s, x) = (w * (k as f64 - 1.0)).sin_cos();
        (re, im) = (re + f64::from(c) * x, im + f64::from(c) * s);
    }
    back.floor() + im.atan2(re) / w
}

/// The pole and the gain of a filter that leaves `first` of a wave at the angle `w` and `high` at the angle `up`. It never
/// gives back more than it got, whatever that means for the highs.
fn loss(w: f64, up: f64, first: f64, high: f64) -> (f64, f64) {
    let pole = |near: f64, far: f64, r: f64| {
        if r >= 1.0 - 1e-12 { return 0.0; }
        let q = (near - r * r * far) / (1.0 - r * r);
        1.0 / (q + (q * q - 1.0).max(0.0).sqrt())
    };
    let c = w.cos();
    let p = pole(c, up.cos(), high / first).min(pole(1.0, c, first)).clamp(0.0, 0.995);
    (p, first * (1.0 - 2.0 * p * c + p * p).sqrt() / (1.0 - p))
}

pub struct Strings {
    rate: f64,
    line: Vec<Four>,
    at: usize,
    /// How many of the waves there are: two, or four with a second string.
    waves: usize,
    now: Loop,
    step: Loop,
    goal: Loop,
    /// The pitch each wave was last tuned to.
    hz: Four,
    /// Where they were read before a finger came down elsewhere, and how much of that is still heard.
    old: Four,
    jump: f32,
    low: Four,
    row: [Four; ROW],
    stages: usize,
    lie: [Four; LIE],
    lies: usize,
    still: Four,
    /// Means over a turn, for what a string on its bridge is shorter by on the whole.
    sums: [Four; 2],
    rest: Four,
}

impl Strings {
    pub fn new(rate: f32) -> Strings {
        let (zero, room) = ([0.0; WAVES], (f64::from(rate) / LOWEST) as usize + 8);
        Strings {
            rate: f64::from(rate), line: vec![zero; room.next_power_of_two()], at: 0, waves: 2, now: Loop::default(), step: Loop::default(), goal: Loop::default(),
            hz: zero, old: zero, jump: 0.0, low: zero, row: [zero; ROW], stages: 0, lie: [zero; LIE], lies: 0, still: zero, sums: [zero; 2], rest: zero,
        }
    }

    /// Still strings, `hz` high: the shorter they are the fewer stages have room in them. Every pitch up to C7 is within
    /// reach of them from there on.
    pub fn clear(&mut self, hz: f32) {
        self.line.fill([0.0; WAVES]);
        let zero = [0.0; WAVES];
        (self.low, self.row, self.lie, self.still, self.sums, self.rest, self.jump) = (zero, [zero; ROW], [zero; LIE], zero, [zero; 2], zero, 0.0);
        let shortest = (self.rate / f64::from(hz).max(LOWEST)).min(2.2 * self.rate / 2093.0);
        self.waves = 2;
        (self.stages, self.lies) = match shortest { 80.0.. => (ROW, LIE), 24.0.. => (4, LIE), _ => (0, 0) };
    }

    /// There is a second string from now on.
    pub fn double(&mut self) { self.waves = WAVES; }
    pub fn waves(&self) -> usize { self.waves }

    /// Bends the waves to what they shall be at the end of the next `frames`, or at once.
    pub fn tune(&mut self, want: &[Want; WAVES], frames: usize, at_once: bool) {
        let mut far = false;
        for (l, want) in want.iter().enumerate().take(self.waves) {
            let hz = f64::from(want.hz).clamp(LOWEST, self.rate / 6.5);
            far |= !(0.92..1.09).contains(&(hz as f32 / self.hz[l].max(1.0)));
            self.hz[l] = hz as f32;
            let (w, long) = (TAU * hz / self.rate, self.rate / hz);
            let range = if self.lies > 0 { f64::from(want.lie) * long / self.lies as f64 } else { 0.0 };
            // Slowly: what it is late by at the pitch it is not at the partials.
            let drain = 0.0015 * w;
            let (early, through) = late_drain(drain, w);
            let up = (6.0 * hz).max(3000.0).min(0.22 * self.rate);
            let left = |rate: f64| 10f64.powf(-3.0 * rate / hz);
            let slow = 1.0 / f64::from(want.decay).max(0.01);
            let (pole, gain) = loss(w, TAU * up / self.rate, left(slow), left(slow + f64::from(want.damp) * (up / 1000.0).powi(2)));
            let rest = long - early - late_pole(pole, w) - self.lies as f64 * late_pass(range / (2.0 + range), w);
            // The all-passes bend as the string does where its partials begin: D (D² - 1) = 3 N³ B / (2 π² stages), as far
            // as there is room for them.
            let mut a = 0.0;
            if self.stages > 0 && want.stiff > 0.0 {
                let bent = 1.5 * long.powi(3) * f64::from(want.stiff) / (PI * PI * self.stages as f64);
                let mut d = 1.0 + bent.min(bent.cbrt());
                for _ in 0..4 { d -= (d * (d * d - 1.0) - bent) / (3.0 * d * d - 1.0); }
                let d = d.clamp(1.0, ((rest - 3.0).min(0.6 * long) / self.stages as f64).max(1.0));
                a = (d - 1.0) / (d + 1.0);
            }
            let rest = rest - self.stages as f64 * late_pass(a, w);
            let mut back = rest;
            for _ in 0..2 { back = (back + rest - late_between(back.max(2.0), w)).max(2.0); }
            let made = [back, long, gain / through * (1.0 - pole), pole, a, drain, range];
            for (part, v) in self.goal.parts().into_iter().zip(made) { part[l] = v as f32; }
        }
        if at_once {
            (self.now, self.step) = (self.goal, Loop::default());
        } else {
            if far {
                // No slide: the string is heard at both lengths for a moment.
                (self.old, self.jump) = (self.now.back, 1.0);
                self.now.back = self.goal.back;
            }
            let share = 1.0 / frames.max(1) as f32;
            for ((step, now), goal) in self.step.parts().into_iter().zip(self.now.parts()).zip(self.goal.parts()) {
                for l in 0..WAVES { step[l] = (goal[l] - now[l]) * share; }
            }
        }
    }

    /// Most of what the strings still swing is taken away, as by a finger that comes back to them.
    pub fn hush(&mut self, keep: f32) {
        let mask = self.line.len() - 1;
        for l in 0..WAVES {
            let long = (self.now.back[l] as usize + 2).min(mask);
            // Without an edge where the wave closes on itself.
            let soft = (long as f32 / 6.0).min(0.0015 * self.rate as f32).max(1.0);
            for k in 1..=long {
                let near = (k.min(long + 1 - k) as f32 / soft).min(1.0);
                self.line[self.at.wrapping_sub(k) & mask][l] *= 1.0 - (1.0 - keep) * near;
            }
        }
    }

    /// The next samples. `feed`: what plucks the two strings; `lean`: how much of it goes into either direction. `place`:
    /// where a pickup is, as a share of the length from the bridge. `bridge` and `coil` get what is heard there.
    /// `touch`: from which height on, and how steeply, a string comes down on its bridge.
    pub fn run(&mut self, feed: &[[f32; 2]], lean: [f32; 2], place: Option<f32>, touch: [f32; 2], bridge: &mut [[f32; 2]], coil: &mut [[f32; 2]]) {
        let leave = (1.0 / (JUMP * self.rate as f32)).min(1.0);
        let on = self.goal.range.iter().chain(&self.now.range).any(|r| *r > 0.0) && self.lies > 0;
        let moves = self.step.parts().into_iter().flatten().any(|v| *v != 0.0);
        let mean: Four = std::array::from_fn(|l| (self.hz[l] / (1.5 * self.rate as f32)).min(1.0));
        let (height, steep, waves) = (touch[0], touch[1].max(1e-3), self.waves);
        // What a string is shorter by on the whole: the areas against the wave's own strength.
        let goal: Four = std::array::from_fn(|l| (1.3 * self.sums[0][l] / (self.sums[1][l] + 1e-9)).clamp(0.0, 1.0));
        let (mut lean_now, lean_step): (Four, Four) = (self.rest, std::array::from_fn(|l| (goal[l] - self.rest[l]) / feed.len().max(1) as f32));
        self.rest = goal;
        // All that the loop holds, close at hand.
        let (mut now, mut low, mut row, mut lie, mut still, mut sums, mut at) = (self.now, self.low, self.row, self.lie, self.still, self.sums, self.at);
        let (mut step, old, stages, lies, mut jump) = (self.step, self.old, self.stages, self.lies, self.jump);
        let (steps, mut turn) = (step.parts().map(|part| *part), lies.saturating_sub(1));
        let line = &mut self.line[..];
        let mask = line.len() - 1;
        for ((feed, bridge), coil) in feed.iter().zip(bridge.iter_mut()).zip(coil.iter_mut()) {
            let mut y = [0.0; WAVES];
            for l in 0..waves {
                let read = |back: f32| {
                    let k = back as usize;
                    let at = at.wrapping_sub(k);
                    let [a, b, c, d] = between(back - k as f32);
                    a * line[at.wrapping_add(1) & mask][l] + b * line[at & mask][l] + c * line[at.wrapping_sub(1) & mask][l] + d * line[at.wrapping_sub(2) & mask][l]
                };
                y[l] = read(now.back[l]);
                if jump > 0.0 { y[l] += jump * (read(old[l]) - y[l]); }
            }
            jump = (jump - leave).max(0.0);
            for l in 0..WAVES {
                low[l] = y[l] * now.share[l] + low[l] * now.pole[l];
                y[l] = low[l];
            }
            for held in &mut row[..stages] {
                for l in 0..WAVES {
                    let v = held[l] - now.turn[l] * y[l];
                    held[l] = y[l] + now.turn[l] * v;
                    y[l] = v;
                }
            }
            if on {
                let (mut s, mut c) = ([0.0; WAVES], [0.0; WAVES]);
                for l in 0..WAVES {
                    // How much of the way it lies there, and the area under that.
                    let deep = (y[l] - height) * steep;
                    let down = deep.clamp(0.0, 1.0);
                    let area = (0.5 * down * down + (deep - 1.0).max(0.0)) / steep;
                    sums[0][l] += (area * y[l] - sums[0][l]) * mean[l];
                    sums[1][l] += (y[l] * y[l] - sums[1][l]) * mean[l];
                    let late = 1.0 + now.range[l] * (1.0 - down + lean_now[l]);
                    let part = 1.0 / (1.0 + late);
                    (s[l], c[l]) = ((1.0 - late) * part, 2.0 * late.sqrt() * part);
                    lean_now[l] += lean_step[l];
                }
                for held in &mut lie[..lies] {
                    for l in 0..WAVES {
                        let v = s[l] * y[l] + c[l] * held[l];
                        held[l] = c[l] * y[l] - s[l] * held[l];
                        y[l] = v;
                    }
                }
            } else if lies > 0 {
                // Nothing but a sample of delay each: the oldest of them comes out.
                std::mem::swap(&mut lie[turn], &mut y);
                turn = if turn == 0 { lies - 1 } else { turn - 1 };
            }
            for l in 0..WAVES {
                y[l] -= still[l];
                still[l] += now.drain[l] * y[l];
                y[l] = settled(y[l] + feed[l / 2] * lean[l % 2]);
            }
            line[at & mask] = y;
            *bridge = [y[0] + ASIDE * y[1], y[2] + ASIDE * y[3]];
            if let Some(place) = place {
                // The wave passes the pickup on its way to the bridge and, upside down, on its way back.
                let mut heard = [0.0; WAVES];
                for l in 0..waves {
                    let back = place * now.long[l];
                    let k = back as usize;
                    let (a, b) = (line[at.wrapping_sub(k) & mask][l], line[at.wrapping_sub(k + 1) & mask][l]);
                    heard[l] = y[l] - (a + (b - a) * (back - k as f32));
                }
                *coil = [heard[0] + ASIDE * heard[1], heard[2] + ASIDE * heard[3]];
            }
            at = at.wrapping_add(1);
            if moves {
                for (now, step) in now.parts().into_iter().zip(steps) {
                    for l in 0..WAVES { now[l] += step[l]; }
                }
            }
        }
        // In the order of the row again: the newest first.
        if !on && lies > 0 { lie[..lies].rotate_left((turn + 1) % lies); }
        for held in row.iter_mut().chain(&mut lie).chain([&mut low, &mut still]).chain(&mut sums) {
            for v in held { *v = settled(*v); }
        }
        (self.low, self.row, self.lie, self.still, self.sums, self.at, self.jump) = (low, row, lie, still, sums, at, jump);
        // What the small steps have left over.
        (self.now, self.step) = (self.goal, Loop::default());
    }

    /// The first wave's last turn: `to` gets each of `count` places of it, 0 where the pluck began, when it is `turned` of a
    /// turn further now.
    pub fn look(&self, count: usize, turned: f32, mut to: impl FnMut(usize, f32)) {
        let mask = self.line.len() - 1;
        let long = self.rate as f32 / self.hz[0].max(LOWEST as f32);
        for k in 0..count {
            let back = (turned - k as f32 / count as f32).rem_euclid(1.0) * long;
            to(k, self.line[self.at.wrapping_sub(1 + back as usize) & mask][0]);
        }
    }
}
