// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! One key: what the hammer strikes, and what the pickup makes of it.
//!
//! A rod or a reed moves almost as a pure sine; over it lie two overtones that are no harmonics and soon die. How strong
//! they are follows from the hammer: a short push reaches far up, a long one hardly over the key's own pitch. All else
//! comes from the pickup. The rod's end passes a magnet, whose flux it changes by 1 / (1 + u²)^1.5, and what is heard is
//! the change in time (T. Shear and M. Wright, NIME 2011; M. Muenster and F. Pfeifle, ISMA 2014; F. Pfeifle, DAFx 2017;
//! L. Gabrielli et al., JASA 2020). The reed swings between the edges of a charged plate, whose capacity grows with
//! 1 / (1 - x) towards the nearer one; the current that loads it leaves out the lows. The third model, a string, has a
//! file of its own (`wire`).

use std::cell::Cell;
use std::f64::consts::{LN_10, TAU};

use aquila_synths::env::Glide;
use aquila_synths::filter::{Svf, Tuning};
use aquila_synths::osc::Noise;
use aquila_synths::player::hertz;
use aquila_synths::{Note, Start, Voice};

use crate::wire::Wire;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Kind { #[default] Tine, Reed, Clav }

impl Kind {
    pub const NAMES: &'static [&'static str] = &["Tine", "Reed", "Clav"];
    pub fn of(k: i32) -> Kind { [Kind::Tine, Kind::Reed, Kind::Clav][k.clamp(0, 2) as usize] }
}

/// The settings as the voices need them.
#[derive(Default)]
pub struct Patch {
    pub kind: Kind,
    /// 0 to 1, as most of the others.
    pub hardness: f64,
    pub bell: f64,
    /// The power that the velocity is taken to.
    pub touch: f32,
    pub noise: f64,
    pub place: f64,
    pub distance: f64,
    /// How much each pickup of the string gives.
    pub pickups: [f64; 2],
    pub mute: f64,
    /// Times what the instrument has.
    pub decay: f64,
    /// Seconds to 60 dB less, once the felt is down.
    pub release: f64,
    pub stretch: f32,
    pub wear: f32,
    pub stage: Stage,
}

/// Where the loudest voice leaves what the window shows, while that asks for it.
#[derive(Default)]
pub struct Stage { pub asks: bool, pub level: Cell<f32>, pub shown: Cell<Shown> }

/// How many places of a turn the window shows.
pub const TURN: usize = 128;

#[derive(Clone, Copy)]
pub struct Shown {
    pub kind: Kind,
    /// How far the rod or the reed goes, against the width of its pickup.
    pub swing: f32,
    /// Seconds since the key went down.
    pub age: f32,
    /// One turn of the sound, and what runs along the string.
    pub wave: [f32; TURN],
    pub string: [f32; TURN],
}

impl Default for Shown {
    fn default() -> Self { Shown { kind: Kind::Tine, swing: 0.0, age: 0.0, wave: [0.0; TURN], string: [0.0; TURN] } }
}

/// What sets the rod and the reed apart. Seconds are those to 60 dB less.
struct Make {
    /// How long the lowest keys last, and the pitch at which it is half of that.
    long: f64,
    half: f64,
    /// A part of the first swing goes to the bar beside the rod: so much of it, gone in this part of the time.
    share: f64,
    short: f64,
    /// The two overtones: times the pitch, how that moves in an octave, how strong, and seconds at C4.
    over: [[f64; 4]; 2],
    /// Milliseconds the hammer stays, at a middle strength and hardness, at C3.
    push: f64,
    /// What the coil and the cable let through, in Hz.
    cable: f64,
}

const TINE: Make = Make { long: 13.4, half: 400.0, share: 0.22, short: 0.2, over: [[7.05, -0.15, 3.3, 0.42], [19.6, -0.6, 4.6, 0.18]], push: 1.3, cable: 6500.0 };
const REED: Make = Make { long: 8.4, half: 300.0, share: 0.14, short: 0.25, over: [[6.27, 0.0, 2.0, 0.28], [17.5, 0.0, 2.8, 0.10]], push: 1.3, cable: 4800.0 };

/// C3, from which the octaves count, in Hz.
const LOW: f64 = 130.81;
/// Under this the current through the plate falls with the pitch, in Hz.
const PLATE: f64 = 1400.0;

/// The flux through the magnet's coil when the rod's end is `u` of its width off the axis.
fn flux(u: f64) -> f64 { let far = 1.0 + u * u; 1.0 / (far * far.sqrt()) }

/// The capacity of the plate when the reed is at `x` of the way to its edge: a part that is the same to both sides and
/// one that is not, `ways` of each.
fn capacity(x: f64, ways: [f64; 2]) -> f64 {
    // Near the edge it is held back.
    let far = x.abs();
    let x = if far > 0.75 { x.signum() * (0.75 + 0.18 * (1.0 - ((0.75 - far) / 0.18).exp())) } else { x };
    (ways[0] * x * x + ways[1] * x) / (1.0 - x * x)
}

/// How far the rod's end rests off the magnet's axis.
fn aside(place: f64) -> f64 { 0.05 + 0.8 * place }

/// How the reed rests between the edges: in their middle both do the same to it.
fn ways(place: f64) -> [f64; 2] {
    let (s, c) = ((0.06 + 0.88 * place.powf(0.8)) * TAU / 4.0).sin_cos();
    [1.41 * c, 1.41 * s]
}

/// One turn of what the pickup gives, against the speed of the turn, at `N` places.
pub fn turn<const N: usize>(kind: Kind, swing: f64, place: f64, hz: f64) -> [f64; N] {
    let at = |k: usize| (TAU * k as f64 / N as f64).sin_cos();
    if kind == Kind::Reed {
        let (ways, g) = (ways(place), std::f64::consts::PI * PLATE / (hz * N as f64));
        let (mut out, mut held) = ([0.0; N], 0.0);
        for k in 0..3 * N {
            let now = capacity(swing * at(k).0, ways);
            let half = (now - held) * g / (1.0 + g);
            out[k % N] = now - held - half;
            held += 2.0 * half;
        }
        return out;
    }
    let aside = aside(place);
    std::array::from_fn(|k| {
        let (s, c) = at(k);
        let u = swing * s - aside;
        -3.0 * u * flux(u) / (1.0 + u * u) * swing * c
    })
}

/// How much the ear makes of a tone.
pub fn ear(hz: f64) -> f64 {
    let x = hz * hz;
    x / (x + 2000.0) * (1.0 + x / 6.25e6).sqrt() / (1.0 + x / 6.4e7)
}

/// How loud a turn is heard at `hz`.
fn loudness(turn: &[f64; 64], hz: f64) -> f64 {
    let mut sum = 0.0;
    for n in 1..=20 {
        let own = hz * f64::from(n);
        if n > 1 && own > 12_000.0 { break; }
        let (s, c) = (TAU * f64::from(n) / 64.0).sin_cos();
        let (mut at, mut part) = ((1.0, 0.0), (0.0, 0.0));
        for v in turn {
            part = (part.0 + v * at.0, part.1 + v * at.1);
            at = (at.0 * c - at.1 * s, at.0 * s + at.1 * c);
        }
        sum += (part.0 * part.0 + part.1 * part.1) * (ear(own) / 32.0).powi(2);
    }
    (sum / 2.0).sqrt()
}

/// The hammer's push: it rises at once and dies away, as half a sine of `ms` but without that one's gaps higher up.
#[derive(Clone, Copy, Debug, Default)]
pub struct Push { rising: f64, now: f64, keep: f64 }

impl Push {
    /// `strength`: the sum of all it gives.
    pub fn new(ms: f64, strength: f64, rate: f64) -> Push {
        let keep = (-1000.0 * std::f64::consts::PI / (ms.max(0.02) * rate)).exp();
        Push { rising: strength * (1.0 - keep).powi(2) / keep.max(1e-9), now: 0.0, keep }
    }

    pub fn next(&mut self) -> f64 {
        self.now = (self.now + self.rising) * self.keep;
        self.rising *= self.keep;
        if self.now.abs() < 1e-15 { (self.now, self.rising) = (0.0, 0.0); }
        self.now
    }

    pub fn pushes(&self) -> bool { self.rising != 0.0 }

    /// What it gives a part that turns by `angle` a sample.
    pub fn reach(&self, angle: f64) -> f64 { (1.0 - self.keep).powi(2) / (1.0 - 2.0 * self.keep * angle.cos() + self.keep * self.keep) }
}

/// A part of the swing: two numbers that turn, and fade.
#[derive(Clone, Copy, Debug, Default)]
struct Part { at: [f64; 2], by: [f64; 2], takes: f64 }

impl Part {
    fn tune(&mut self, hz: f64, seconds: f64, rate: f64) {
        let (s, c) = (TAU * hz / rate).sin_cos();
        let keep = (-3.0 * LN_10 / (seconds * rate)).exp();
        self.by = [c * keep, s * keep];
    }

    fn next(&mut self, push: f64) -> f64 {
        let (a, b) = (self.at[0] + push * self.takes, self.at[1]);
        self.at = [a * self.by[0] - b * self.by[1], a * self.by[1] + b * self.by[0]];
        self.at[1]
    }

    fn size(&self) -> f64 { self.at[0].hypot(self.at[1]) }
}

/// The wood and the felt around a key: a breath of noise through two dull resonances.
struct Knock { noise: Noise, breath: Push, parts: [(Svf, Tuning, f64); 2], left: usize }

impl Knock {
    fn new() -> Knock { Knock { noise: Noise::new(1), breath: Push::default(), parts: [(Svf::default(), Tuning::flat(200.0, 48_000.0), 0.0); 2], left: 0 } }

    fn still(&mut self, seed: u32) {
        (self.noise, self.left) = (Noise::new(seed), 0);
        for (filter, ..) in &mut self.parts { *filter = Svf::default(); }
    }

    /// `parts`: the pitch of each resonance and how much it gives.
    fn strike(&mut self, loud: f64, ms: f64, parts: [(f64, f64); 2], rate: f64) {
        // The noise is spread over the band, of which a resonance takes its part only.
        for ((_, tuning, share), (hz, gives)) in self.parts.iter_mut().zip(parts) { (*tuning, *share) = (Tuning::new(hz, 2.2, rate), 0.6 * gives * (rate / hz).sqrt()); }
        // So that it is `loud` at its loudest.
        self.breath = Push::new(ms, loud * std::f64::consts::E * ms * rate / (1000.0 * std::f64::consts::PI), rate);
        self.left = (0.16 * rate) as usize;
    }

    fn next(&mut self) -> f64 {
        if self.left == 0 { return 0.0; }
        self.left -= 1;
        let x = f64::from(self.noise.next()) * self.breath.next();
        self.parts.iter_mut().map(|(filter, tuning, share)| filter.low(tuning, x) * *share).sum()
    }
}

/// Where one middle key at a velocity of 0.8 comes to.
const LEVEL: f64 = 0.09;
/// Under this nothing is heard any more.
const NOTHING: f64 = 1.5e-5;

pub struct Tone {
    rate: f64,
    kind: Kind,
    /// Octaves over C3, and what is odd about this key: tuning, strength, place, decay, and the overtones' strength and
    /// pitch.
    octave: f64,
    odd: [f64; 6],
    push: Push,
    parts: [Part; 4],
    knock: Knock,
    wire: Wire,
    /// How strongly it was struck, as the swing goes by it, and what makes it as loud as it should be.
    struck: f64,
    gain: f64,
    swing: Glide,
    place: Glide,
    before: f64,
    low: f64,
    cable: f64,
    /// How far the felt is down.
    felt: f64,
    age: f64,
    quiet: f64,
}

impl Tone {
    /// How far the rod or the reed swings against the width of its pickup, for a `size` that begins at 1.
    fn swing(&self, note: &Note, patch: &Patch, size: f64) -> f64 {
        let near = (2.2 * (0.5 - patch.distance) + 2.0 * (f64::from(note.brightness) - 0.5)).exp2();
        // The reed never touches the plate: the farther it goes, the less more strength gets it.
        if self.kind != Kind::Reed { return self.struck * near; }
        let (size, most) = (size.max(1e-3), 0.85 - 0.05 * (self.octave - 3.0).max(0.0));
        most * (1.0 - (-self.struck * near * size).exp()) / size
    }

    fn place(&self, patch: &Patch) -> f64 { (patch.place + 0.14 * self.odd[2]).clamp(0.0, 1.0) }

    fn hertz(&self, note: &Note, patch: &Patch) -> f64 {
        // As it is tuned by ear: wider than the numbers at both ends.
        let far = (note.pitch - 60.0) / 36.0;
        let cents = patch.stretch * (5.0 * far + 13.0 * far * far * far) + self.odd[0] as f32;
        // A string goes up a little under a finger that presses on.
        let pressed = if self.kind == Kind::Clav { 0.4 * note.pressure } else { 0.0 };
        f64::from(hertz(note.pitch + cents / 100.0 + pressed)).clamp(8.0, 0.45 * self.rate)
    }

    /// How loud the overtones will be heard, for a swing of 1.
    fn strike_metal(&mut self, make: &Make, note: &Note, patch: &Patch, hard: f64, hz: f64) -> f64 {
        let own = TAU * hz / self.rate;
        let ms = make.push * (-0.5 * self.octave).exp2() * (1.0 - 1.4 * hard + 3.2 * (0.5 - patch.hardness)).exp2() * (1.0 + 0.06 * f64::from(note.chance(3)));
        // Over a turn it could not push any more: high keys have small, hard hammers.
        let long = ms / (1.0 + (hz * ms / 450.0).powi(2)).sqrt();
        self.push = Push::new(long, 1.0, self.rate);
        let whole = 1.0 / self.push.reach(own);
        self.parts[0].takes = whole * (1.0 - make.share);
        self.parts[1].takes = whole * make.share;
        let mut heard = 0.0;
        for (part, [times, moves, strong, _]) in self.parts[2..].iter_mut().zip(make.over) {
            let times = (times + moves * self.octave) * self.odd[5].exp2();
            if times * hz >= 0.45 * self.rate { continue; }
            part.takes = whole * strong * (0.35 * self.octave).exp2() / times * patch.bell * self.odd[4].exp2() * (1.0 + 0.12 * f64::from(note.chance(4)));
            // The magnet hears the speed, the plate all that is over its corner.
            let gives = if self.kind == Kind::Tine { 0.55 * times } else { 0.9 * times * hz / (times * hz).hypot(PLATE) };
            heard += (part.takes * self.push.reach(own * times) * gives * ear(times * hz)).powi(2);
        }
        // They are soon gone, and count for less.
        0.45 * heard.sqrt()
    }

    /// Pitch and decay of each part, for the next frames.
    fn tune_metal(&mut self, make: &Make, patch: &Patch, hz: f64) {
        let long = make.long / (1.0 + (LOW * self.octave.exp2() / make.half).powf(1.15)) * patch.decay * self.odd[3].exp2();
        // The felt takes the overtones first.
        let with = |seconds: f64, felt: f64| 1.0 / (1.0 / seconds + self.felt / (patch.release * felt));
        let beat = 0.05 + 0.0006 * hz;
        self.parts[0].tune(hz, with(long, 1.0), self.rate);
        self.parts[1].tune(hz + beat, with(long * make.short, 0.8), self.rate);
        for (part, [times, moves, _, seconds]) in self.parts[2..].iter_mut().zip(make.over) {
            let long = seconds * (-0.5 * (self.octave - 1.0)).exp2() * patch.decay.sqrt() * (0.7 + 0.3 * patch.bell);
            part.tune((times + moves * self.octave) * self.odd[5].exp2() * hz, with(long, 0.3), self.rate);
        }
    }

    /// The whole voice's size and a turn of it, for the window.
    fn show(&self, stage: &Stage, level: f32, hz: f64) {
        if !stage.asks || level <= stage.level.get() { return; }
        stage.level.set(level);
        let mut shown = Shown { kind: self.kind, age: self.age as f32, ..Shown::default() };
        if self.kind == Kind::Clav {
            self.wire.show(&mut shown, self.gain as f32);
        } else {
            let swing = (self.parts[0].size() + self.parts[1].size()) * f64::from(self.swing.now);
            shown.swing = swing as f32;
            shown.wave = turn(self.kind, swing, f64::from(self.place.now), hz).map(|v| (v * self.gain) as f32);
        }
        stage.shown.set(shown);
    }
}

impl Voice for Tone {
    type Patch = Patch;

    fn new(rate: f32) -> Tone {
        let rate = f64::from(rate);
        Tone {
            rate, kind: Kind::Tine, octave: 0.0, odd: [0.0; 6], push: Push::default(), parts: Default::default(), knock: Knock::new(), wire: Wire::new(rate), struck: 0.0, gain: 0.0,
            swing: Glide::new(0.0), place: Glide::new(0.0), before: 0.0, low: 0.0, cable: 0.0, felt: 0.0, age: 0.0, quiet: 0.0,
        }
    }

    /// Every key has a voice of its own, which begins from silence.
    fn start(&mut self, note: &Note, patch: &Patch, _: Start) {
        self.kind = patch.kind;
        self.octave = (f64::from(note.key) - 48.0) / 12.0;
        // What is odd about a key stays so for as long as the instrument lives.
        let key = Note { seed: u32::from(note.key).wrapping_mul(0x9e37_79b1), ..*note };
        let odd = |k: u32, most: f64| most * f64::from(patch.wear * key.chance(k));
        self.odd = [odd(1, 9.0), odd(2, 0.5), odd(3, 1.0), odd(4, 0.7), odd(5, 1.6), odd(6, 0.05)];
        let hard = f64::from(note.velocity.max(0.004).powf(patch.touch));
        let hz = self.hertz(note, patch);
        (self.felt, self.age, self.quiet, self.before, self.low, self.cable) = Default::default();
        (self.push, self.parts) = Default::default();
        self.knock.still(note.seed);
        // Even over the keys; the lowest, all peaks, a little under the others.
        let mut loud = LEVEL * (self.odd[1] - 0.03 * (self.octave - 1.0) + 0.3 * (self.octave + 0.7).min(0.0)).exp2();
        let (sound, ms, parts) = match self.kind {
            Kind::Tine | Kind::Reed => {
                let make = if self.kind == Kind::Tine { &TINE } else { &REED };
                self.struck = match self.kind {
                    Kind::Tine => 1.45 * (-0.30 * self.octave.max(-1.5)).exp2() * (0.05 + 0.95 * hard.powf(1.35)),
                    _ => 2.9 * (-0.10 * self.octave.max(0.0)).exp2() * (0.12 + 0.88 * hard.powf(1.2)),
                };
                // A hard hammer gives the bar more of its speed.
                self.struck *= (self.odd[1] + 0.9 * (patch.hardness - 0.5)).exp2();
                let over = self.strike_metal(make, note, patch, hard, hz);
                loud *= if self.kind == Kind::Tine { 1.0 } else { 0.95 } * (0.06 + 1.31 * hard.powf(1.5));
                let (swing, place) = (self.swing(note, patch, 1.0), self.place(patch));
                (self.swing, self.place) = (Glide::new(swing as f32), Glide::new(place as f32));
                self.gain = loud / loudness(&turn(self.kind, swing, place, hz), hz).hypot(swing * over).max(1e-3);
                if self.kind == Kind::Tine { (0.8, 9.0, [(110.0, 1.0), (700.0, 0.45)]) } else { (1.1, 7.0, [(170.0, 0.8), (1150.0, 0.45)]) }
            }
            Kind::Clav => {
                loud *= (0.13 + 1.05 * hard.powf(1.25)) * (1.0 + 0.7 * patch.mute);
                let ms = 0.25 * (1.3 - 1.9 * hard + 2.4 * (0.5 - patch.hardness)).exp2() * (-0.12 * self.octave).exp2() * (1.0 + 0.05 * f64::from(note.chance(3)));
                self.gain = loud / self.wire.strike(hz, self.octave, ms, patch).max(1e-6);
                (1.0, 4.0, [(260.0, 0.6), (2300.0, 0.6)])
            }
        };
        self.knock.strike(1.2 * LEVEL * sound * patch.noise * (0.25 + 0.75 * hard), ms, parts, self.rate);
    }

    fn stop(&mut self, note: &Note, patch: &Patch) {
        // The key falls back, and the felt comes down.
        let parts = match self.kind {
            Kind::Tine => [(85.0, 0.9), (420.0, 0.3)],
            Kind::Reed => [(130.0, 0.8), (760.0, 0.4)],
            Kind::Clav => {
                self.wire.let_go();
                [(210.0, 0.6), (1500.0, 0.6)]
            }
        };
        self.knock.strike(0.6 * LEVEL * patch.noise * (0.5 + 0.3 * f64::from(note.velocity)), 16.0, parts, self.rate);
    }

    fn render(&mut self, note: &Note, patch: &Patch, left: &mut [f32], right: &mut [f32]) -> bool {
        const PART: usize = 32;
        let hz = self.hertz(note, patch);
        let mut level = 0.0;
        for (left, right) in left.chunks_mut(PART).zip(right.chunks_mut(PART)) {
            let frames = left.len();
            let seconds = frames as f64 / self.rate;
            self.age += seconds;
            if !note.down { self.felt += (1.0 - self.felt) * (1.0 - (-seconds / 0.007).exp()); }
            if self.kind == Kind::Clav {
                self.wire.tune(hz, patch, self.felt, frames);
                level = 0.0;
                for (l, r) in left.iter_mut().zip(right.iter_mut()) {
                    let y = self.wire.next() * self.gain;
                    level = y.abs().max(level);
                    let y = (y + self.knock.next()) as f32;
                    (*l, *r) = (*l + y, *r + y);
                }
            } else {
                let make = if self.kind == Kind::Tine { &TINE } else { &REED };
                self.tune_metal(make, patch, hz);
                // Its size counts from when the hammer has left it.
                let size = if self.push.pushes() { 1.0 } else { self.parts[0].size() + self.parts[1].size() };
                self.swing.to(self.swing(note, patch, size) as f32, frames);
                let from = ways(f64::from(self.place.now));
                self.place.to(self.place(patch) as f32, frames);
                let to = ways(self.place(patch));
                let cable = 1.0 - (-TAU * make.cable / self.rate).exp();
                let (speed, tine) = (self.rate / (TAU * hz), self.kind == Kind::Tine);
                let plate = 1.0 - (-TAU * PLATE / self.rate).exp();
                for (k, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
                    let push = self.push.next();
                    let now = self.parts.iter_mut().map(|part| part.next(push)).sum::<f64>();
                    let (swing, place) = (f64::from(self.swing.next()), f64::from(self.place.next()));
                    let y = if tine {
                        // Both with the knobs where they stand now, or their own way would be heard.
                        let (aside, was) = (aside(place), std::mem::replace(&mut self.before, now));
                        (flux(now * swing - aside) - flux(was * swing - aside)) * speed
                    } else {
                        let part = (k + 1) as f64 / frames as f64;
                        let now = capacity(now * swing, [0, 1].map(|n| from[n] + (to[n] - from[n]) * part));
                        self.low += (now - self.low) * plate;
                        now - self.low
                    };
                    self.cable += (y * self.gain - self.cable) * cable;
                    let y = (self.cable + self.knock.next()) as f32;
                    (*l, *r) = (*l + y, *r + y);
                }
                level = self.parts.iter().map(Part::size).sum::<f64>() * f64::from(self.swing.now) * self.gain;
                for part in &mut self.parts { if part.size() < 1e-15 { part.at = [0.0; 2]; } }
            }
            self.quiet = if level < NOTHING && !self.push.pushes() { self.quiet + seconds } else { 0.0 };
        }
        self.show(&patch.stage, level as f32, hz);
        // A string's turn can be long, and what it gives between its peaks is little.
        self.quiet < 0.1 || self.knock.left > 0
    }
}
