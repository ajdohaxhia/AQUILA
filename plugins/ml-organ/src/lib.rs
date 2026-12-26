// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! ML Organ: the electric organ of 91 tone wheels. Nine drawbars mix each key's tones from wheels that never stop, with
//! percussion, a scanner for vibrato and chorus, a valve to drive, and the speaker whose horn and drum turn.

mod face;
mod key;
mod room;
mod scanner;
#[cfg(test)]
mod tests;
mod valve;
mod wheels;

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use aquila_fx::Effect;
use aquila_fx::rotor::Rotor;
use aquila_synths::control::{Scale, decibels, names, percent};
use aquila_synths::panel::Panel;
use aquila_synths::{Instrument, Param, Player, STRETCH, Song, Spec, Synth, semitones};
use key::{Key, PAIR, Patch, STRUCK};
use nih_plug::prelude::*;
use os_ui::Color;
use room::Room;
use scanner::Scanner;
use valve::Valve;
use wheels::{BARS, Wheels, needed};

/// As many keys as the instrument has can sound at a time.
const MOST: usize = 61;

const fn bar(id: &'static str, name: &'static str, start: i32) -> Param {
    Param { id, name, scale: Scale::Even { min: 0.0, max: 8.0, steps: 8, digits: 0, unit: "", low: "" }, start }
}

const PARAMS: [Param; 26] = [
    bar("bar_16", "Drawbar 16'", 8),
    bar("bar_5_1_3", "Drawbar 5 1/3'", 8),
    bar("bar_8", "Drawbar 8'", 8),
    bar("bar_4", "Drawbar 4'", 0),
    bar("bar_2_2_3", "Drawbar 2 2/3'", 0),
    bar("bar_2", "Drawbar 2'", 0),
    bar("bar_1_3_5", "Drawbar 1 3/5'", 0),
    bar("bar_1_1_3", "Drawbar 1 1/3'", 0),
    bar("bar_1", "Drawbar 1'", 0),
    names("percussion", "Percussion", &["Off", "Second", "Third"], 2),
    names("strike", "Percussion level", &["Soft", "Loud"], 0),
    names("fade", "Percussion decay", &["Fast", "Slow"], 0),
    names("vibrato", "Vibrato", scanner::NAMES, 6),
    percent("click", "Click", 0, 100, 40),
    percent("age", "Age", 0, 100, 20),
    semitones("bend", "Bend", 0, 12, 2),
    percent("drive", "Drive", 0, 100, 15),
    percent("tone", "Tone", -100, 100, 0),
    percent("swell", "Swell", 0, 100, 75),
    names("speaker", "Speaker", &["Off", "Stop", "Slow", "Fast"], 2),
    percent("weight", "Weight", 0, 200, 100),
    percent("balance", "Drum to horn", -100, 100, 0),
    percent("depth", "Depth", 0, 100, 60),
    percent("spread", "Microphones", 0, 100, 80),
    percent("room", "Room", 0, 100, 15),
    decibels("output", "Output", -24, 12, 0),
];

aquila_fx::describe!("ML Organ", "An organ of 91 tone wheels, nine drawbars and a turning speaker", (960, 540), PARAMS);

/// How loud a wheel is behind a drawbar that is all the way out.
const FULL: f32 = 0.08;
/// Seconds until percussion is 60 dB down, fast and slow.
const FADES: [f32; 2] = [1.0, 4.0];
/// What each further key takes from the others, as they share one amplifier's input.
const SHARED: f32 = 0.11;
/// What goes into the speaker's own valve, which rounds the loudest chords; the speaker gives the rest back.
const SPARED: f32 = 0.8;
/// Turns in a second of the horn and the drum, slow and fast, and the seconds that a change takes (63 %).
const TURNS: [([f32; 3], f32); 2] = [([0.0, 0.8, 6.7], 0.55), ([0.0, 0.68, 5.8], 1.7)];

/// The settings as the organ needs them, or where it is on the way to them.
#[derive(Clone, Copy, Debug, Default)]
struct Set { bars: [f32; BARS], taps: [f32; 2], age: f32, drive: f32, tone: [f32; 2], swell: [f32; 2], cabinet: f32, room: f32, output: f32 }

/// Brings `now` nearer to `goal`: before and after the next frames.
fn near(now: &mut f32, goal: f32, share: f32) -> [f32; 2] {
    let from = *now;
    *now = if (goal - from).abs() < 1e-5 { goal } else { from + (goal - from) * share };
    [from, *now]
}

/// The way between the two, frame by frame.
fn along([from, till]: [f32; 2], frames: usize) -> impl Iterator<Item = f32> {
    let step = (till - from) / frames.max(1) as f32;
    (1..=frames).map(move |n| from + step * n as f32)
}

/// The speed the speaker is asked for, of three: the modulation wheel turns it up to fast.
fn asked(speaker: usize, wheel: f32) -> usize { if speaker == 0 { 0 } else if wheel >= 0.5 { 2 } else { (speaker - 1).min(2) } }

/// What the microphones give at most: untouched to 0.7, and with every bar out and both hands down never over the top.
fn held(x: f32) -> f32 { if x.abs() <= 0.7 { x } else { (0.7 + 0.28 * ((x.abs() - 0.7) / 0.28).tanh()).copysign(x) } }

/// How the horn or the drum turns, for the picture: the speaker itself keeps it to itself.
#[derive(Clone, Copy, Debug, Default)]
struct Turning { at: f32, speed: f32 }

impl Turning {
    fn go(&mut self, goal: f32, takes: f32, seconds: f32) {
        let left = (-seconds / takes).exp();
        self.at = (self.at + goal * seconds + (self.speed - goal) * takes * (1.0 - left)).fract();
        self.speed = goal + (self.speed - goal) * left;
    }
}

pub struct Organ {
    rate: f32,
    steps: Vec<i32>,
    patch: Patch,
    player: Player<Key>,
    wheels: Wheels,
    /// The motor's speed, against its own, and whether any key sounded in the last frames.
    speed: f64,
    played: bool,
    /// What the keys that are down leave each other.
    load: f32,
    goal: Set,
    now: Set,
    vibrato: usize,
    scanner: Scanner,
    /// How loud percussion is just now, whether it is on its way up, and what it keeps from frame to frame.
    hit: f32,
    rising: bool,
    fade: f32,
    /// What the swell leaves of the lows.
    low: f32,
    valve: Valve,
    speaker: usize,
    weight: f32,
    rotor: Rotor,
    /// The speaker's settings, as its own steps.
    turner: [i32; 8],
    turning: [Turning; 2],
    room: Room,
    pair: [Vec<f32>; 2],
    /// Seconds since something was heard.
    quiet: f32,
}

/// What the sound tells the window: where the horn and the drum are, how fast the horn turns, how loud the organ is, and
/// how much of percussion is left.
#[derive(Default)]
pub struct Picture([AtomicU32; 5]);

impl Organ {
    fn take(&mut self, steps: &[i32]) {
        self.steps.copy_from_slice(steps);
        let at = |id: &str| PARAMS.iter().position(|p| p.id == id).unwrap_or(0);
        let v = |id: &str| { let k = at(id); PARAMS[k].value(steps[k]) };
        let part = |id: &str| v(id) / 100.0;
        let decibels = |db: f32| 10f32.powf(db / 20.0);
        let (percussion, loud) = (v("percussion") as usize, v("strike") > 0.5);
        for (k, bar) in self.goal.bars.iter_mut().enumerate() {
            let out = PARAMS[k].value(steps[k]);
            // Percussion takes the last bar's contact, and what the others lose when it is loud.
            let left = if percussion > 0 && k == BARS - 1 || out < 0.5 { 0.0 } else if percussion > 0 && loud { decibels(-3.0) } else { 1.0 };
            *bar = left * FULL * decibels(3.0 * (out - 8.0));
        }
        let hit = FULL * if loud { 1.5 } else { 0.75 };
        self.goal.taps = [if percussion == 1 { hit } else { 0.0 }, if percussion == 2 { hit } else { 0.0 }];
        self.fade = 0.001f32.powf(1.0 / (FADES[usize::from(v("fade") > 0.5)] * self.rate));
        self.vibrato = v("vibrato") as usize;
        self.patch.click = part("click");
        self.player.bends = v("bend");
        let tone = v("tone") / 100.0;
        let shut = (1.0 - part("swell")).powf(1.5);
        (self.speaker, self.weight) = (v("speaker") as usize, part("weight").max(0.02));
        self.goal = Set {
            age: part("age"), drive: part("drive"), tone: [decibels(-4.0 * tone), decibels(if tone < 0.0 { 15.0 } else { 9.0 } * tone)],
            // Closed, it leaves more of the lows than of the rest.
            swell: [decibels(-40.0 * shut), decibels(-28.0 * shut)],
            cabinet: if self.speaker > 0 { 1.0 } else { 0.0 }, room: part("room"), output: decibels(v("output")), ..self.goal
        };
        let step = |id: &str| steps[at(id)];
        // The last one is its output: 1.9 dB, for what `SPARED` takes.
        self.turner = [0, step("weight"), 0, step("balance"), step("depth"), step("spread"), if self.speaker > 0 { 100 } else { 0 }, 199];
    }
}

impl Synth for Organ {
    const SPEC: &'static Spec = &SPEC;
    const PARAMS: &'static [Param] = &PARAMS;
    const ACCENT: Color = Color::rgb(0xd9a441);
    const CLAP_ID: &'static str = "org.aquila.ml-organ";
    const VST3_ID: [u8; 16] = *b"AquilaMlOrgan001";
    type Voice = Key;
    type Picture = Picture;

    fn new(rate: f32) -> Organ {
        let steps: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        let mut organ = Organ {
            rate, steps: steps.clone(), patch: Patch::new(), player: Player::new(rate * PAIR as f32, MOST), wheels: Wheels::new(rate), speed: 1.0,
            played: false, load: 1.0, goal: Set::default(), now: Set::default(), vibrato: 0, scanner: Scanner::new(rate), hit: 0.0, rising: false, fade: 1.0, low: 0.0,
            valve: Valve::new(rate), speaker: 0, weight: 1.0, rotor: Rotor::new(rate), turner: [0; 8], turning: Default::default(), room: Room::new(rate),
            pair: [vec![0.0; PAIR * STRETCH], vec![0.0; PAIR * STRETCH]], quiet: 1.0,
        };
        organ.take(&steps);
        organ.now = organ.goal;
        organ
    }

    fn reset(&mut self) {
        self.player.reset();
        self.wheels.reset();
        (self.patch.sounding, self.patch.down, self.patch.struck) = Default::default();
        self.patch.bent.set((f32::MAX, f32::MIN));
        (self.now, self.speed, self.played, self.load) = (self.goal, 1.0, false, 1.0);
        (self.hit, self.rising, self.low, self.quiet) = (0.0, false, 0.0, 1.0);
        self.scanner.reset(self.vibrato);
        self.valve.reset();
        self.room.reset();
        // It is at its speed when a song starts.
        let asked = asked(self.speaker, 0.0);
        self.turner[0] = asked as i32;
        self.rotor.set(&self.turner, false);
        self.rotor.reset();
        for (turning, (speeds, _)) in self.turning.iter_mut().zip(TURNS) { *turning = Turning { at: 0.0, speed: speeds[asked] }; }
    }

    fn set(&mut self, steps: &[i32], _: &Song) { if self.steps != steps { self.take(steps); } }

    fn player(&mut self) -> (&mut Player<Key>, &Patch) { (&mut self.player, &self.patch) }

    fn render(&mut self, left: &mut [f32], right: &mut [f32], picture: Option<&Picture>) {
        let frames = left.len().min(right.len()).min(STRETCH);
        if frames == 0 { return; }
        let (left, right) = (&mut left[..frames], &mut right[..frames]);
        let seconds = frames as f32 / self.rate;
        let share = 1.0 - (-seconds / 0.012).exp();
        let (now, goal) = (&mut self.now, &self.goal);
        let keys = self.patch.sounding.take();
        // The motor follows the bend that all keys have in common.
        let (least, most) = self.patch.bent.replace((f32::MAX, f32::MIN));
        if least <= most {
            let bend = if least > 0.0 { least } else if most < 0.0 { most } else { 0.0 };
            self.speed += (f64::from(bend / 12.0).exp2() - self.speed) * if self.played { f64::from(share) } else { 1.0 };
        }
        self.played = keys != 0;
        for k in 0..BARS { self.patch.bars[k] = near(&mut now.bars[k], goal.bars[k], share); }
        for k in 0..2 { self.patch.taps[k] = near(&mut now.taps[k], goal.taps[k], share); }
        let out = std::array::from_fn(|k| self.patch.bars[k] != [0.0; 2] || self.patch.taps.get(k.wrapping_sub(STRUCK)).is_some_and(|tap| *tap != [0.0; 2]));
        self.wheels.run(needed(keys, &out), frames, self.speed, near(&mut now.age, goal.age, share)[1], &mut self.patch.tones);
        let [a, b] = &mut self.pair;
        let (a, b) = (&mut a[..PAIR * frames], &mut b[..PAIR * frames]);
        a.fill(0.0);
        b.fill(0.0);
        self.player.render(&self.patch, a, b);
        let lit = self.player.lit();
        self.patch.down.set(lit[0].count_ones() + lit[1].count_ones());
        // Percussion begins anew only after all keys were up.
        if self.patch.struck.take() { self.rising = true; }
        let load = near(&mut self.load, 1.0 / (1.0 + SHARED * keys.count_ones().saturating_sub(1) as f32), (4.0 * share).min(1.0));
        let mut struck = [0.0; STRETCH];
        let up = (900.0 / self.rate).min(0.5);
        for (((x, y), (a, b)), load) in left.iter_mut().zip(&mut struck).zip(a.chunks_exact(PAIR).zip(b.chunks_exact(PAIR))).zip(along(load, frames)) {
            if self.rising {
                self.hit += (1.05 - self.hit) * up;
                if self.hit >= 1.0 { (self.hit, self.rising) = (1.0, false); }
            } else { self.hit *= self.fade; }
            *x = 0.5 * (a[0] + b[0]) * load;
            *y = 0.5 * (a[1] + b[1]) * load * self.hit;
        }
        if self.hit < 1e-7 { self.hit = 0.0; }
        // The scanner does not hear percussion.
        self.scanner.run(self.vibrato, self.speed as f32, share, left);
        let swell = [near(&mut now.swell[0], goal.swell[0], share), near(&mut now.swell[1], goal.swell[1], share)];
        let part = (1300.0 / self.rate).min(1.0);
        for ((x, y), (all, lows)) in left.iter_mut().zip(&struck).zip(along(swell[0], frames).zip(along(swell[1], frames))) {
            let v = *x + y;
            self.low += part * (v - self.low);
            *x = all * v + (lows - all) * self.low;
        }
        if self.low.abs() < 1e-15 { self.low = 0.0; }
        let tone = [near(&mut now.tone[0], goal.tone[0], share), near(&mut now.tone[1], goal.tone[1], share)];
        self.valve.run(left, near(&mut now.drive, goal.drive, share), tone);
        self.valve.cabinet(left, near(&mut now.cabinet, goal.cabinet, share));
        for x in left.iter_mut() { *x *= SPARED; }
        right.copy_from_slice(left);
        let asked = asked(self.speaker, self.player.wheel());
        self.turner[0] = asked as i32;
        self.rotor.set(&self.turner, false);
        self.rotor.process(left, right, None, None);
        self.room.run(near(&mut now.room, goal.room, 0.3 * share)[1], left, right);
        let mut most = 0.0f32;
        for ((l, r), gain) in left.iter_mut().zip(right.iter_mut()).zip(along(near(&mut now.output, goal.output, share), frames)) {
            let (a, b) = (held(*l), held(*r));
            most = most.max(a.abs()).max(b.abs());
            (*l, *r) = (a * gain, b * gain);
        }
        self.quiet = if most > 1e-5 { 0.0 } else { self.quiet + seconds };
        for (turning, (speeds, takes)) in self.turning.iter_mut().zip(TURNS) { turning.go(speeds[asked], takes * self.weight, seconds); }
        if let Some(Picture(shown)) = picture {
            let was = f32::from_bits(shown[3].load(Relaxed));
            let [horn, drum] = self.turning;
            let level = most.max(was * (-seconds / 0.25).exp());
            for (to, v) in shown.iter().zip([horn.at, drum.at, horn.speed, level, if keys != 0 { self.hit } else { 0.0 }]) { to.store(v.to_bits(), Relaxed); }
        }
    }

    fn ringing(&self) -> bool { self.quiet < 0.2 }

    fn draw(p: &mut Panel, picture: &Picture) { face::draw(p, picture.0.each_ref().map(|v| f32::from_bits(v.load(Relaxed)))); }
}

pub type MlOrgan = Instrument<Organ>;

#[cfg(not(feature = "linked"))]
nih_export_clap!(MlOrgan);
#[cfg(not(feature = "linked"))]
nih_export_vst3!(MlOrgan);
os_plugkit::linked_clap_entry!(MlOrgan);
