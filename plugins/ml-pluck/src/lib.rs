// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! ML Pluck: strings that are plucked. A finger, a nail or a pick lets go of a string at a place along it; what runs in
//! the string from there on is heard at its bridge, through the body it stands on, or by a pickup under it. Every pluck is
//! a little different, as no hand does the same thing twice.

mod body;
mod open;
#[cfg(test)]
mod presets;
mod string;
#[cfg(test)]
mod tests;

use std::f32::consts::TAU;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use aquila_synths::control::{decibels, names, percent, time};
use aquila_synths::env::{Glide, Lfo, Slow};
use aquila_synths::filter::{Svf, Tuning};
use aquila_synths::half::Half;
use aquila_synths::osc::Noise;
use aquila_synths::panel::{EDGE, MUTED, Panel, TEXT};
use aquila_synths::player::hertz as pitch_hertz;
use aquila_synths::{Instrument, Mode, Note, Param, Player, STRETCH, Song, Spec, Start, Synth, Voice, cents, semitones};
use body::{Body, Curve};
use nih_plug::prelude::*;
use open::Open;
use os_ui::{Color, Rect};
use string::{ASIDE, Strings, WAVES, Want};

/// The most voices at a time.
const MOST: usize = 24;
/// The longest stretch of a voice, in frames of its own rate.
const LONGEST: usize = 4 * STRETCH;
/// What brings the strings to the level of the other instruments.
const LEVEL: f32 = 0.156;

const PARAMS: [Param; 32] = [
    percent("place", "Pluck place", 2, 50, 15),
    percent("hard", "Hardness", 0, 100, 58),
    percent("noise", "Noise", 0, 100, 25),
    percent("velocity", "Velocity", 0, 100, 70),
    percent("touch", "Touch", 0, 100, 50),
    time("decay", "Decay", 100.0, 30_000.0, 400),
    percent("damp", "Damping", 0, 100, 32),
    percent("stiff", "Stiffness", 0, 100, 14),
    percent("sway", "Sway", 0, 100, 40),
    percent("mute", "Palm mute", 0, 100, 0),
    percent("buzz", "Buzz", 0, 100, 0),
    percent("stretch", "Stretch", 0, 100, 10),
    percent("sympathy", "Sympathy", 0, 100, 15),
    names("course", "Second string", &["Off", "Unison", "Octave", "Twelve"], 0),
    percent("second", "Second level", 0, 100, 80),
    cents("detune", "Detune", 0, 50, 6),
    percent("pickup", "Pickup", 0, 100, 0),
    percent("pickup_at", "Pickup place", 2, 50, 18),
    percent("tone", "Tone", -100, 100, 0),
    names("body", "Body", &body::NAMES, 2),
    percent("amount", "Body amount", 0, 100, 100),
    percent("size", "Body size", 50, 200, 100),
    percent("knock", "Knock", 0, 100, 50),
    time("release", "Release", 20.0, 10_000.0, 244).high("Ring"),
    percent("finger", "Finger noise", 0, 100, 25),
    percent("width", "Width", 0, 100, 30),
    semitones("tune", "Tune", -24, 24, 0),
    names("mode", "Mode", &["Poly", "Mono", "Legato"], 0),
    time("glide", "Glide", 4.0, 3000.0, 0).low("Off"),
    semitones("bend", "Bend", 0, 24, 2),
    percent("vibrato", "Vibrato", 0, 100, 40),
    decibels("output", "Output", -24, 12, 0),
];

aquila_fx::describe!("ML Pluck", "Guitars, basses, harps and other plucked strings", (980, 548), PARAMS);

/// The settings as the voices need them.
#[derive(Clone, Debug, Default)]
pub struct Patch {
    place: f32,
    hard: f32,
    noise: f32,
    velocity: f32,
    touch: f32,
    decay: f32,
    damp: f32,
    stiff: f32,
    sway: f32,
    mute: f32,
    buzz: f32,
    stretch: f32,
    course: usize,
    second: f32,
    /// Semitones between the two strings of a course.
    detune: f32,
    pickup: f32,
    pickup_at: f32,
    coil: Option<Tuning>,
    /// How much of the pull on the bridge the body feels when the string is let go of.
    knock: f32,
    /// Seconds, or none when the strings ring on.
    release: Option<f32>,
    finger: f32,
    width: f32,
    tune: f32,
    /// The wheel's slow wave, in semitones.
    vibrato: f32,
}

/// The share of the way to a new value that a filter of one pole at `hz` goes in a frame.
fn pole(hz: f32, rate: f32) -> f32 { 1.0 - (-TAU * hz / rate).exp() }

/// A string let go of: the corner in it runs to both ends, so its edge comes to the bridge twice, the second time upside
/// down. A little of the skin's or the pick's own noise goes with it.
#[derive(Clone, Copy, Debug)]
struct Corner {
    /// Frames until the two edges.
    when: [f32; 2],
    soft: [[f32; 2]; 2],
    speed: f32,
    edge: f32,
    keep: f32,
    /// The slowest part of the edges, which stays out of the string.
    slow: f32,
    level: f32,
    noise: [Noise; 2],
    loud: [f32; 2],
    fade: f32,
    colour: [f32; 2],
    through: [f32; 2],
}

impl Default for Corner {
    fn default() -> Self {
        Corner { when: [-9.0; 2], soft: [[0.0; 2]; 2], speed: 1.0, edge: 0.0, keep: 0.0, slow: 0.0, level: 0.0, noise: [Noise::new(1); 2], loud: [0.0; 2], fade: 0.0, colour: [1.0; 2], through: [0.0; 2] }
    }
}

impl Corner {
    /// What goes into the string, and the first edge alone.
    fn next(&mut self) -> (f32, f32) {
        let mut hiss = [0.0; 2];
        for k in 0..2 {
            let x = (1.0 - self.when[k].abs()).max(0.0);
            self.when[k] -= 1.0;
            let [first, second] = &mut self.soft[k];
            *first += (x - *first) * self.speed;
            *second += (*first - *second) * self.speed;
            if self.when[k] < 0.0 {
                hiss[k] = self.noise[k].next() * self.loud[k];
                self.loud[k] *= self.fade;
            }
        }
        self.edge = self.edge * self.keep + self.soft[0][1] - self.soft[1][1];
        self.slow += (self.edge - self.slow) * (1.0 - self.keep);
        let [low, mid] = &mut self.through;
        *low += (hiss[0] - hiss[1] - *low) * self.colour[0];
        *mid += (*low - *mid) * self.colour[1];
        (self.level * (self.edge - self.slow) + *low - *mid, self.level * self.soft[0][1])
    }

    fn over(&self) -> bool { self.when[1] < -1.0 && self.edge.abs() + self.slow.abs() + self.soft[1][1] + self.loud[1] + self.through[0].abs() + self.through[1].abs() < 1e-6 }
}

/// One key: its strings and the hand that plays them.
pub struct Course {
    rate: f32,
    strings: Strings,
    corners: [Corner; 2],
    plucking: bool,
    /// What is left of the pull on the bridge.
    pull: f32,
    /// The finger that comes back to the string.
    rub: Corner,
    coils: [Svf; 2],
    flux: [f32; 2],
    /// Semitones a hard pluck still stretches the string by.
    sharp: f32,
    /// How many times it was plucked.
    count: u32,
    /// Semitones from the first string to the second one.
    apart: f32,
    /// Up or down: by turns, so that the strings of a chord do not all pull the bridge the same way.
    stroke: f32,
    /// The direction it was plucked in, as an angle off the one that the bridge gives way to.
    lean: f32,
    fresh: bool,
    want: [Want; WAVES],
    up: bool,
    fade: f32,
    loud: f32,
    mix: [Glide; 2],
    /// The share of a turn it is in since it was plucked, for the window.
    turned: f32,
    hz: f32,
}

impl Course {
    /// `much` of a pluck: a whole one, or the little that a finger does which comes down on the string.
    fn pluck(&mut self, note: &Note, patch: &Patch, much: f32) {
        self.count = self.count.wrapping_add(1);
        // Numbers of its own for every pluck.
        let count = self.count.wrapping_mul(32);
        let chance = |of: u32| note.chance(count.wrapping_add(of));
        let pitch = f32::from(note.key) + patch.tune;
        let octaves = (pitch - 60.0) / 12.0;
        self.apart = if patch.course == 2 || (patch.course == 3 && pitch < 59.0) { 12.0 } else { 0.0 };
        let velocity = note.velocity.max(0.0);
        let strong = much * (1.0 - patch.velocity * (1.0 - velocity * velocity.sqrt()));
        self.lean = (patch.sway * (0.9 + 0.25 * chance(1))).clamp(0.0, 1.1);
        self.sharp = 0.8 * patch.stretch * patch.stretch.sqrt() * strong * strong;
        let long = self.rate / pitch_hertz(pitch);
        for (k, corner) in self.corners.iter_mut().enumerate() {
            let own = 8 * k as u32;
            let long = if k == 1 && self.apart > 0.0 { 0.5 * long } else { long };
            let place = (patch.place * (1.0 + 0.07 * chance(2 + own))).clamp(0.01, 0.5);
            let hard = patch.hard + 0.7 * patch.touch * (velocity - 0.75) + 0.03 * chance(3 + own) + 0.4 * (note.brightness.max(0.0) - 0.5);
            let hard = (hard * if much < 1.0 { 0.7 } else { 1.0 }).clamp(-0.2, 1.1);
            // As loud wherever it is plucked, and nearly so with a softer finger.
            let even = (0.127 / (place * (1.0 - place))).powf(0.3) * (1.0 + 2.0 * (1.0 - hard).powi(2));
            let was = corner.level;
            corner.level = strong * even * (1.0 + 0.06 * chance(4 + own));
            let same = was / corner.level.max(1e-6);
            (corner.edge, corner.slow) = (corner.edge * same, corner.slow * same);
            // The hand reaches the second string a moment later.
            let late = if k == 0 { 0.0 } else { (0.0022 + 0.0012 * chance(5)) * self.rate };
            corner.when = [late, late + place * long];
            corner.speed = pole(300.0 * (5.2 * hard + 0.35 * octaves).exp2(), self.rate);
            corner.keep = 1.0 - (TAU / long / 6.0).min(0.5);
            let seed = note.seed.wrapping_add(self.count.wrapping_mul(0x9e37_79b9)).wrapping_add(own);
            corner.noise = [Noise::new(seed); 2];
            corner.loud = [1.2 * patch.noise * patch.noise.sqrt() * corner.level * (self.rate / 96_000.0).sqrt(); 2];
            corner.fade = (-1.0 / ((0.0125 - 0.0105 * hard.clamp(0.0, 1.0)) * self.rate)).exp();
            let colour = 900.0 * (3.0 * hard).exp2();
            corner.colour = [pole(colour, self.rate), pole(0.25 * colour, self.rate)];
        }
        self.plucking = true;
        (self.up, self.turned) = (false, 0.0);
    }

    /// What the four waves shall be at `pitch`.
    fn wants(&self, patch: &Patch, pitch: f32) -> [Want; WAVES] {
        let octaves = (pitch - 60.0) / 12.0;
        // The palm on the strings leaves them a tenth of a second or so, and takes the highs first.
        let palm = |open: f32, muted: f32| if patch.mute > 0.0 { open.powf(1.0 - patch.mute) * muted.powf(patch.mute) } else { open };
        let mut decay = palm(patch.decay * (-0.55 * octaves).exp2(), 0.16 * (-0.4 * octaves).exp2());
        let mut damp = palm(patch.damp * (-1.2 * octaves).exp2(), 7.0 * (-0.8 * octaves).exp2());
        if let Some(release) = patch.release.filter(|_| self.up) {
            decay = decay.min(2.0 * release);
            damp += 0.15 / release;
        }
        let (s, c) = self.lean.sin_cos();
        // A note is quick at first and slow later, and down by 60 dB when it should be.
        let share = (ASIDE * s / (c + ASIDE * s)).max(1e-3);
        let slow = decay * 3.0 / (3.0 + share.log10()).max(1.0);
        let quick = decay * (1.0 - 0.6 * patch.sway);
        std::array::from_fn(|l| {
            let hz = pitch_hertz(if l < 2 { pitch } else { pitch + self.apart + patch.detune });
            Want {
                hz: if l % 2 == 0 { hz } else { hz + patch.sway * (0.25 + 0.0006 * hz).min(0.0025 * hz) },
                decay: if patch.sway <= 0.0 { decay } else if l % 2 == 0 { quick } else { slow },
                damp,
                stiff: (patch.stiff * (1.5 * octaves.max(0.0)).exp2()).min(0.02),
                lie: 0.012 * patch.buzz * (130.0 / hz).min(1.0).powf(0.7),
            }
        })
    }
}

impl Voice for Course {
    type Patch = Patch;

    /// The finger that plucks a string again stops it first.
    fn silences(new: u8, old: u8) -> bool { new == old }

    fn new(rate: f32) -> Course {
        Course {
            rate, strings: Strings::new(rate), corners: Default::default(), plucking: false, pull: 0.0, rub: Corner::default(), coils: Default::default(), flux: [0.0; 2], sharp: 0.0, count: 0,
            apart: 0.0, stroke: 1.0, lean: 0.0, fresh: true, want: Default::default(), up: false, fade: 1.0, loud: 0.0, mix: [Glide::new(0.0); 2], turned: 0.0, hz: 100.0,
        }
    }

    fn start(&mut self, note: &Note, patch: &Patch, how: Start) {
        if how == Start::New {
            self.strings.clear(pitch_hertz(note.pitch + patch.tune));
            (self.corners, self.rub, self.coils, self.flux) = (Default::default(), Corner::default(), Default::default(), [0.0; 2]);
            (self.pull, self.count, self.fresh, self.loud, self.fade) = (0.0, 0, true, 0.0, 1.0);
            self.mix = [Glide::new(patch.pickup), Glide::new(patch.second)];
            self.stroke = if note.seed & 1 == 0 { 1.0 } else { -1.0 };
            self.hz = pitch_hertz(f32::from(note.key) + patch.tune);
        }
        if patch.course > 0 && self.strings.waves() < WAVES { self.strings.double(); }
        if how == Start::Again { self.strings.hush(0.15); }
        self.pluck(note, patch, if how == Start::Tied { 0.3 } else { 1.0 });
    }

    fn stop(&mut self, note: &Note, patch: &Patch) {
        let Some(release) = patch.release else { return };
        self.up = true;
        // The skin lands on a string that still swings.
        let hard = patch.finger * patch.finger.sqrt() * (0.05 + 1.2 * self.loud.min(1.0)) * (self.rate / 96_000.0).sqrt();
        let hz = 1400.0 * (0.4 * (f32::from(note.key) - 60.0) / 12.0).exp2();
        self.rub = Corner {
            when: [0.0, -9.0], noise: [Noise::new(note.seed ^ 0x55aa_1234); 2], loud: [hard, 0.0], fade: (-1.0 / ((0.004 + 0.1 * release).min(0.02) * self.rate)).exp(),
            colour: [pole(hz, self.rate), pole(0.2 * hz, self.rate)], ..Corner::default()
        };
        self.plucking = true;
    }

    fn render(&mut self, note: &Note, patch: &Patch, left: &mut [f32], right: &mut [f32]) -> bool {
        let frames = left.len().min(LONGEST);
        let seconds = frames as f32 / self.rate;
        let pitch = note.pitch + patch.tune + self.sharp + patch.vibrato * note.wheel.max(note.pressure);
        // Whatever the host may call a pitch.
        let pitch = if pitch.is_finite() { pitch.clamp(-24.0, 160.0) } else { f32::from(note.key) };
        self.sharp *= (-seconds / 0.16).exp();
        if self.sharp < 1e-5 { self.sharp = 0.0; }
        let want = self.wants(patch, pitch);
        if self.fresh || want != self.want { self.strings.tune(&want, frames, self.fresh); }
        (self.want, self.fresh) = (want, false);
        let (mut feed, mut bridge, mut coil, mut pulls) = ([[0.0; 2]; LONGEST], [[0.0; 2]; LONGEST], [[0.0; 2]; LONGEST], [0.0; LONGEST]);
        let strings = self.strings.waves() / 2;
        if self.plucking {
            let let_go = (-1.0 / (0.008 * self.rate)).exp();
            for (feed, pull) in feed.iter_mut().zip(&mut pulls).take(frames) {
                let rub = self.rub.next().0;
                for (corner, feed) in self.corners.iter_mut().zip(feed).take(strings) {
                    let (wave, first) = corner.next();
                    *feed = wave + rub;
                    self.pull += first;
                }
                self.pull *= let_go;
                *pull = self.pull;
            }
            self.plucking = self.pull > 1e-6 || !self.corners[..strings].iter().chain([&self.rub]).all(Corner::over);
        }
        let (s, c) = self.lean.sin_cos();
        let place = Some(patch.pickup_at).filter(|_| patch.pickup > 0.0 || self.mix[0].now > 0.0);
        let near = 1.0 - patch.buzz;
        self.strings.run(&feed[..frames], [c, s], place, [0.45 * near * near.sqrt(), 1.2 * (2.5 * patch.buzz).exp2()], &mut bridge, &mut coil);
        // Low keys to the left, high ones to the right, and the strings of a course a little apart.
        let side = ((f32::from(note.key) - 60.0) / 32.0).clamp(-1.0, 1.0);
        let sides = [-0.3, 0.3].map(|off| { let at = (patch.width * (side + if strings > 1 { off } else { 0.0 })).clamp(-1.0, 1.0); [(1.0 - at).min(1.0), (1.0 + at).min(1.0)] });
        // Half of what a finger takes is taken here, the other half in the strings. Plucked again it is all there at once,
        // but not within a frame.
        let (fall, rise) = match patch.release { Some(release) if self.up => ((-3.4539 / (release * self.rate)).exp(), 0.0), _ => (1.0, (1.0 / (0.0008 * self.rate)).min(1.0)) };
        self.mix[0].to(patch.pickup, frames);
        self.mix[1].to(patch.second, frames);
        let (swing, still) = (8.0 * self.hz / self.rate, 1.0 - 3.0 * self.hz / self.rate);
        // By the bridge a pickup has less to hear.
        let nearer = 0.8 * (0.18 / patch.pickup_at.max(0.02)).powf(0.35);
        let mut most = 0.0f32;
        for n in 0..frames {
            let (coils, second) = (self.mix[0].next(), self.mix[1].next());
            let mut heard = bridge[n];
            if let (Some(tuning), Some(_)) = (&patch.coil, place) {
                for k in 0..strings {
                    // The nearer the string is to the magnet, the more it moves its field.
                    let v = coil[n][k];
                    self.flux[k] = self.flux[k] * still + v * swing;
                    let v = self.coils[k].low(tuning, f64::from(v * (1.0 + 0.3 * self.flux[k].clamp(-1.5, 1.5)))) as f32;
                    heard[k] += coils * (nearer * v - heard[k]);
                }
            }
            let (one, two) = (heard[0] - pulls[n] * patch.knock, heard[1] * second);
            self.fade = self.fade * fall + (1.0 - self.fade) * rise;
            let loud = LEVEL * self.stroke * self.fade;
            most = most.max((one.abs() + two.abs()) * self.fade);
            left[n] += loud * (one * sides[0][0] + two * sides[1][0]);
            right[n] += loud * (one * sides[0][1] + two * sides[1][1]);
        }
        for flux in &mut self.flux { if flux.abs() < 1e-15 { *flux = 0.0; } }
        self.loud = most.max(self.loud * (-seconds / 0.05).exp());
        self.hz = pitch_hertz(pitch);
        self.turned = (self.turned + seconds * self.hz).fract();
        self.plucking || self.loud > 1.5e-5
    }
}

/// More of the highs or less, about 900 Hz, and nothing below what can be heard.
struct Tone { rate: f32, still: [f32; 2], low: [f32; 2], top: [f32; 2], gain: [Glide; 3], to: [f32; 3] }

impl Tone {
    fn new(rate: f32) -> Tone { Tone { rate, still: [0.0; 2], low: [0.0; 2], top: [0.0; 2], gain: [Glide::new(1.0); 3], to: [1.0; 3] } }

    /// `much`: -1 to 1.
    fn set(&mut self, much: f32) {
        let gain = |db: f32| 10f32.powf(db / 20.0);
        // Turned down it also closes from the top, as the knob of an electric guitar does.
        let end = if much < 0.0 { pole(20_000.0 * (4.6 * much).exp2(), self.rate) } else { 1.0 };
        self.to = [gain(much * if much < 0.0 { -3.0 } else { -5.0 }), gain(much * if much < 0.0 { 16.0 } else { 10.0 }), end];
    }

    fn reset(&mut self) { (self.still, self.low, self.top, self.gain) = ([0.0; 2], [0.0; 2], [0.0; 2], self.to.map(Glide::new)); }

    fn run(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (gain, to) in self.gain.iter_mut().zip(self.to) { gain.to(to, left.len()); }
        let (split, least) = (pole(900.0, self.rate), pole(12.0, self.rate));
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let [low, high, end] = self.gain.each_mut().map(Glide::next);
            for (k, v) in [l, r].into_iter().enumerate() {
                self.still[k] += (*v - self.still[k]) * least;
                let x = *v - self.still[k];
                self.low[k] += (x - self.low[k]) * split;
                let x = self.low[k] * low + (x - self.low[k]) * high;
                self.top[k] += (x - self.top[k]) * end;
                *v = self.top[k];
            }
        }
        for v in self.still.iter_mut().chain(&mut self.low).chain(&mut self.top) { if v.abs() < 1e-15 { *v = 0.0; } }
    }
}

pub struct Pluck {
    rate: f32,
    /// Frames of the voices for one of the host's.
    over: usize,
    steps: Vec<i32>,
    patch: Patch,
    player: Player<Course>,
    vibrato: Lfo,
    trembles: f32,
    down: [Half; 2],
    open: Open,
    body: Body,
    tone: Tone,
    output: Glide,
    level: f32,
    room: [Vec<f32>; 2],
    /// Where the window's slowed down picture of the string is.
    slow: f32,
}

/// How many places of a turn the window gets.
const PLACES: usize = 128;

/// What the sound tells the window: a turn of the wave in the string plucked last, how loud it is, its pitch, and how far
/// the slowed down picture of it has come.
pub struct Picture { wave: [AtomicU32; PLACES], now: [AtomicU32; 3] }

impl Default for Picture {
    fn default() -> Self { Picture { wave: std::array::from_fn(|_| AtomicU32::new(0)), now: Default::default() } }
}

impl Pluck {
    fn take(&mut self, steps: &[i32]) {
        self.steps.copy_from_slice(steps);
        let v = |id: &str| { let k = PARAMS.iter().position(|p| p.id == id).unwrap_or(0); PARAMS[k].value(steps[k]) };
        let part = |id: &str| v(id) / 100.0;
        let body = v("body") as usize;
        let amount = if body == 0 { 0.0 } else { part("amount") };
        self.patch = Patch {
            place: part("place"),
            hard: part("hard"),
            noise: part("noise"),
            velocity: part("velocity"),
            touch: part("touch"),
            decay: v("decay") / 1000.0,
            damp: 0.003 * (10.0 * part("damp")).exp2(),
            stiff: 2e-5 * ((8.6 * part("stiff")).exp2() - 1.0),
            sway: part("sway"),
            mute: part("mute"),
            buzz: part("buzz"),
            stretch: part("stretch"),
            course: v("course") as usize,
            second: part("second"),
            detune: v("detune") / 100.0,
            pickup: part("pickup"),
            pickup_at: part("pickup_at"),
            // The coil and its cable ring a little where the highs end.
            coil: Some(Tuning::new(4600.0, 2.0, f64::from(self.rate) * self.over as f64)),
            knock: (2.0 * part("knock")).powf(1.5) * amount,
            release: Some(v("release") / 1000.0).filter(|s| *s < 9.99),
            finger: part("finger"),
            width: part("width"),
            tune: v("tune"),
            vibrato: self.patch.vibrato,
        };
        self.trembles = 0.6 * part("vibrato");
        self.body.set(body, part("size"), amount);
        self.open.set(0.6 * part("sympathy") * part("sympathy").sqrt() * (1.0 - self.patch.mute));
        self.tone.set(part("tone"));
        self.player.mode = [Mode::Poly, Mode::Mono, Mode::Legato][(v("mode") as usize).min(2)];
        self.player.glide = if v("glide") <= 4.0 { 0.0 } else { v("glide") / 1000.0 };
        self.player.bends = v("bend");
        self.level = 10f32.powf(v("output") / 20.0);
    }
}

impl Synth for Pluck {
    const SPEC: &'static Spec = &SPEC;
    const PARAMS: &'static [Param] = &PARAMS;
    const ACCENT: Color = Color::rgb(0xc7a35a);
    const CLAP_ID: &'static str = "org.aquila.ml-pluck";
    const VST3_ID: [u8; 16] = *b"AquilaMlPluck001";
    type Voice = Course;
    type Picture = Picture;

    fn new(rate: f32) -> Pluck {
        let steps: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        // Fast enough for the bends of a string that buzzes, and for the shortest strings.
        let over = if rate < 64_000.0 { 2 } else { 1 };
        let mut synth = Pluck {
            rate, over, steps: steps.clone(), patch: Patch::default(), player: Player::new(rate * over as f32, MOST), vibrato: Lfo::new(1), trembles: 0.0, down: Default::default(),
            open: Open::new(rate), body: Body::new(rate), tone: Tone::new(rate), output: Glide::new(1.0), level: 1.0, room: [vec![0.0; 2 * STRETCH], vec![0.0; 2 * STRETCH]], slow: 0.0,
        };
        synth.take(&steps);
        synth.reset();
        synth
    }

    fn reset(&mut self) {
        self.player.reset();
        self.open.reset();
        self.body.reset();
        self.tone.reset();
        (self.vibrato, self.down, self.output) = (Lfo::new(1), Default::default(), Glide::new(self.level));
    }

    fn set(&mut self, steps: &[i32], _: &Song) { if self.steps != steps { self.take(steps); } }

    fn player(&mut self) -> (&mut Player<Course>, &Patch) { (&mut self.player, &self.patch) }

    fn render(&mut self, left: &mut [f32], right: &mut [f32], picture: Option<&Picture>) {
        let frames = left.len();
        let seconds = frames as f32 / self.rate;
        self.patch.vibrato = self.trembles * self.vibrato.next(Slow::Sine, 5.3, seconds);
        if self.over == 2 {
            let [a, b] = &mut self.room;
            let (a, b) = (&mut a[..2 * frames], &mut b[..2 * frames]);
            a.fill(0.0);
            b.fill(0.0);
            self.player.render(&self.patch, a, b);
            for ((out, two), half) in [(&mut *left, &*a), (&mut *right, &*b)].into_iter().zip(&mut self.down) {
                for (y, x) in out.iter_mut().zip(two.chunks_exact(2)) { *y = half.down(x[0], x[1]); }
            }
        } else {
            left.fill(0.0);
            right.fill(0.0);
            self.player.render(&self.patch, left, right);
        }
        self.open.run(left, right);
        self.body.run(left, right);
        self.tone.run(left, right);
        self.output.to(self.level, frames);
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let gain = self.output.next();
            (*l, *r) = (*l * gain, *r * gain);
        }
        if let Some(Picture { wave, now }) = picture {
            self.slow = (self.slow + 0.45 * seconds).fract();
            let (mut loud, mut hz) = (0.0, 0.0);
            if let Some(course) = self.player.newest() {
                (loud, hz) = (course.loud, course.hz);
                // It begins in the middle of the pluck, where the string is bent the most.
                course.strings.look(PLACES, course.turned - 0.5 * self.patch.place, |k, v| wave[k].store(v.to_bits(), Relaxed));
            }
            for (to, v) in now.iter().zip([loud, hz, self.slow]) { to.store(v.to_bits(), Relaxed); }
        }
    }

    fn ringing(&self) -> bool { self.open.ringing() || self.body.ringing() }

    fn draw(p: &mut Panel, picture: &Picture) {
        p.choice("body", Rect::new(156.0, 12.0, 588.0, 26.0));
        p.choice("mode", Rect::new(764.0, 12.0, 200.0, 26.0));
        let well = p.well(Rect::new(16.0, 52.0, 728.0, 216.0));
        strings(p, well, picture);
        // Beside the bridge: what hears the string.
        for (id, name, x, y) in [("pickup", "Pickup", 798.0, 106.0), ("pickup_at", "Place", 864.0, 106.0), ("tone", "Tone", 930.0, 106.0), ("amount", "Amount", 798.0, 214.0), ("size", "Size", 864.0, 214.0), ("knock", "Knock", 930.0, 214.0)] {
            p.knob_as(id, name, x, y, 20.0);
        }
        let (one, two, r) = (330.0, 432.0, 19.0);
        // The hand, the string, the one beside it, and how it is played.
        for (id, name, x, y) in [("place", "Place", 50.0, one), ("hard", "Hardness", 116.0, one), ("noise", "Noise", 182.0, one), ("velocity", "Velocity", 83.0, two), ("touch", "Touch", 149.0, two)] { p.knob_as(id, name, x, y, r); }
        for (k, id) in ["decay", "damp", "stiff", "sway", "mute", "buzz", "stretch", "sympathy"].into_iter().enumerate() { p.knob(id, 262.0 + 66.0 * (k % 4) as f32, if k < 4 { one } else { two }, r); }
        p.titled("course", Rect::new(514.0, 322.0, 200.0, 26.0));
        p.knob_as("second", "Level", 581.0, two, r);
        p.knob("detune", 647.0, two, r);
        for (k, (id, name)) in [("release", "Release"), ("finger", "Finger"), ("glide", "Glide"), ("bend", "Bend"), ("vibrato", "Vibrato"), ("tune", "Tune"), ("width", "Width"), ("output", "Output")].into_iter().enumerate() {
            p.knob_as(id, name, 748.0 + 62.0 * (k % 4) as f32, if k < 4 { one } else { two }, r);
        }
    }
}

/// The string as it swings, slowed down, over what the body makes of its partials.
fn strings(p: &mut Panel, well: Rect, picture: &Picture) {
    let accent = Pluck::ACCENT;
    let [loud, hz, slow] = picture.now.each_ref().map(|v| f32::from_bits(v.load(Relaxed)));
    let mut wave = picture.wave.each_ref().map(|v| f32::from_bits(v.load(Relaxed)));
    let mean = wave.iter().sum::<f32>() / PLACES as f32;
    // The body's curve, and under it the partials that sound.
    let curve = Curve::new(p.value("body") as usize, p.value("size") / 100.0, p.value("amount") / 100.0);
    let (floor, high) = (well.bottom(), 92.0);
    let x = |hz: f32| well.x + well.w * (hz / 45.0).ln() / (12_000.0f32 / 45.0).ln();
    let y = |db: f32| floor - (high * (db + 26.0) / 52.0).clamp(0.0, high + 8.0);
    let db = |v: f32| 20.0 * v.max(1e-6).log10();
    let line: Vec<(f32, f32)> = (0..=240).map(|k| { let hz = 45.0 * (12_000.0f32 / 45.0).powf(k as f32 / 240.0); (x(hz), y(db(curve.at(hz)))) }).collect();
    let mut face = line.clone();
    face.extend([(well.right(), floor), (well.x, floor)]);
    p.c.push_clip(well);
    p.c.fill_polygon(&face, accent.with_alpha(34));
    p.c.polyline(&line, 1.5, accent.with_alpha(150));
    if loud > 1e-4 {
        let part = |n: usize| {
            let (s, c) = wave.iter().enumerate().fold((0.0, 0.0), |(s, c), (k, v)| { let (a, b) = (TAU * (n * k % PLACES) as f32 / PLACES as f32).sin_cos(); (s + v * a, c + v * b) });
            s.hypot(c)
        };
        let parts: Vec<f32> = (1..=48).take_while(|n| *n as f32 * hz < 11_000.0).map(part).collect();
        // The strongest reaches up to the curve, and all sink as the string comes to rest.
        let top = parts.iter().fold(1e-6f32, |m, v| m.max(*v));
        for (k, v) in parts.iter().enumerate() {
            let at = (k + 1) as f32 * hz;
            let up = y(db(curve.at(at)) + db(v / top) + 0.5 * db(loud.min(1.0)));
            if up < floor - 1.0 { p.c.line(x(at), floor, x(at), up, 1.5, accent.with_alpha(230)); }
        }
    }
    // The string from its nut to its bridge.
    let (nut, bridge, rest) = (well.x + 34.0, well.right() - 38.0, well.y + 62.0);
    let place = |share: f32| bridge - share * (bridge - nut);
    p.c.fill_rrect(Rect::new(nut - 5.0, rest - 12.0, 5.0, 24.0), 1.5, EDGE.shade(0.25));
    p.c.fill_polygon(&[(bridge, rest - 9.0), (bridge + 4.0, rest - 9.0), (bridge + 12.0, rest + 13.0), (bridge - 8.0, rest + 13.0)], EDGE.shade(0.25));
    let pickup = p.value("pickup") / 100.0;
    if pickup > 0.0 {
        let at = place(p.value("pickup_at") / 100.0);
        p.c.fill_rrect(Rect::new(at - 6.0, rest + 24.0, 12.0, 14.0), 2.5, MUTED.with_alpha((60.0 + 195.0 * pickup) as u8));
    }
    let hand = place(p.value("place") / 100.0);
    // The hand, and the string as it holds it.
    p.c.polyline(&[(nut, rest), (hand, rest - 33.0), (bridge, rest)], 1.0, accent.with_alpha(90));
    p.c.fill_polygon(&[(hand - 7.0, rest - 52.0), (hand + 7.0, rest - 52.0), (hand + 5.0, rest - 42.0), (hand, rest - 34.0), (hand - 5.0, rest - 42.0)], accent);
    // How far it is from its rest is what the wave sums up to on either side.
    let mut sum = 0.0;
    for v in &mut wave { sum += (*v - mean) / PLACES as f32; *v = sum; }
    let bent = |turn: f32| { let at = turn.rem_euclid(1.0) * PLACES as f32; let k = at as usize; wave[k % PLACES] + (wave[(k + 1) % PLACES] - wave[k % PLACES]) * at.fract() };
    let swing: Vec<(f32, f32)> = (0..=160).map(|k| {
        let share = k as f32 / 160.0;
        let v = if loud > 1e-4 { 460.0 * (bent(slow + 0.5 * share) - bent(slow - 0.5 * share)) } else { 0.0 };
        (place(share), rest - 46.0 * (v / 46.0).tanh())
    }).collect();
    p.c.polyline(&swing, 2.0, TEXT);
    p.c.pop_clip();
}

pub type MlPluck = Instrument<Pluck>;

#[cfg(not(feature = "linked"))]
nih_export_clap!(MlPluck);
#[cfg(not(feature = "linked"))]
nih_export_vst3!(MlPluck);
os_plugkit::linked_clap_entry!(MlPluck);
