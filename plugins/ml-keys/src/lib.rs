// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! ML Keys: three electric pianos. A hammer strikes a steel rod before a magnet, or a reed between the edges of a
//! charged plate, or a rubber tip strikes a string over two pickups. Nothing is recorded: how a key sounds follows from
//! how hard it is struck and where its pickup stands. Behind them are the tone controls, the amplifier and the effects
//! such pianos are played through.

mod after;
mod face;
#[cfg(test)]
mod measure;
#[cfg(test)]
mod presets;
mod sound;
#[cfg(test)]
mod tests;
mod wire;

use aquila_synths::control::{Scale, decibels, names, percent, switch, time};
use aquila_synths::env::{BEATS, Glide, Lfo, Slow};
use aquila_synths::half::Half;
use aquila_synths::panel::Panel;
use aquila_synths::{Instrument, Param, Player, STRETCH, Song, Spec, Synth, semitones};
use nih_plug::prelude::*;
use os_ui::Color;

use after::{Amp, Cabinet, Chorus, Phaser, Tremolo};
pub use face::Picture;
use sound::{Kind, Patch, Tone};

/// The voices and the amplifier run at twice the host's rate.
const OVER: usize = 2;
/// The most voices at a time.
const MOST: usize = 32;

const PARAMS: [Param; 26] = [
    names("model", "Model", Kind::NAMES, 0),
    percent("touch", "Touch", -100, 100, 0),
    percent("hardness", "Hardness", 0, 100, 50),
    percent("bell", "Bell", 0, 200, 100),
    percent("noise", "Noise", 0, 100, 30),
    percent("place", "Place", 0, 100, 35),
    percent("distance", "Distance", 0, 100, 50),
    names("pickups", "Pickups", &["Neck", "Bridge", "Both", "Thin"], 2),
    percent("mute", "Mute", 0, 100, 0),
    percent("decay", "Decay", 20, 300, 100),
    time("release", "Release", 20.0, 5000.0, 260),
    percent("stretch", "Stretch", 0, 100, 25),
    percent("wear", "Wear", 0, 100, 20),
    decibels("bass", "Bass", -12, 12, 0),
    decibels("treble", "Treble", -12, 12, 0),
    percent("drive", "Drive", 0, 100, 20),
    percent("tremolo", "Tremolo", 0, 100, 0),
    // In hertz with two digits.
    Param { id: "rate", name: "Tremolo rate", scale: Scale::Even { min: 0.5, max: 12.0, steps: 230, digits: 2, unit: " Hz", low: "" }, start: 90 },
    names("beat", "Song time", &TIMES, 0),
    names("way", "Tremolo way", &["Level", "Sides"], 1),
    percent("phaser", "Phaser", 0, 100, 0),
    Param { id: "speed", name: "Phaser rate", scale: Scale::Even { min: 0.05, max: 5.0, steps: 198, digits: 2, unit: " Hz", low: "" }, start: 14 },
    percent("chorus", "Chorus", 0, 100, 15),
    switch("cabinet", "Cabinet", false),
    semitones("bend", "Bend", 0, 12, 2),
    decibels("output", "Output", -24, 12, 0),
];

const TIMES: [&str; BEATS.len() + 1] = {
    let mut all = ["Free"; BEATS.len() + 1];
    let mut k = 0;
    while k < BEATS.len() { all[k + 1] = BEATS[k].0; k += 1; }
    all
};

aquila_fx::describe!("ML Keys", "Three electric pianos: struck rods, reeds and strings before their pickups", (900, 520), PARAMS);

pub struct Keys {
    rate: f32,
    steps: Vec<i32>,
    patch: Patch,
    /// Where place, distance, foam and the string's pickups go.
    goal: [f64; 5],
    player: Player<Tone>,
    song: Song,
    amp: Amp,
    down: [Half; 2],
    phaser: Phaser,
    chorus: Chorus,
    tremolo: Tremolo,
    cabinet: Cabinet,
    slow: Lfo,
    depth: f32,
    hz: f32,
    beat: usize,
    sides: bool,
    phase: [f32; 2],
    blend: f32,
    boxed: bool,
    output: Glide,
    level: f32,
    room: [Vec<f32>; 2],
    /// Frames since the window was last shown anything, and the slow swing it sees.
    since: usize,
    swing: f32,
}

impl Keys {
    fn take(&mut self, steps: &[i32]) {
        self.steps.copy_from_slice(steps);
        let v = |id: &str| { let k = PARAMS.iter().position(|p| p.id == id).unwrap_or(0); PARAMS[k].value(steps[k]) };
        let part = |id: &str| v(id) / 100.0;
        let patch = &mut self.patch;
        patch.kind = Kind::of(v("model") as i32);
        patch.touch = part("touch").exp2();
        patch.hardness = f64::from(part("hardness"));
        // Knobs that say how much go up slowly at first.
        patch.bell = f64::from(part("bell")).powf(1.8);
        patch.noise = f64::from(part("noise")).powf(1.6) * 3.0;
        let [neck, bridge] = [[1.0, 0.0], [0.0, 1.0], [0.8, 0.8], [0.8, -0.8]][(v("pickups") as usize).min(3)];
        self.goal = [part("place"), part("distance"), part("mute"), neck, bridge].map(f64::from);
        patch.decay = f64::from(part("decay"));
        patch.release = f64::from(v("release")) / 1000.0;
        (patch.stretch, patch.wear) = (part("stretch"), part("wear"));
        self.amp.set(v("bass"), v("treble"), part("drive"));
        (self.depth, self.hz, self.beat, self.sides) = (part("tremolo"), v("rate"), v("beat") as usize, v("way") > 0.5);
        (self.phase, self.blend, self.boxed) = ([part("phaser"), v("speed")], part("chorus"), v("cabinet") > 0.5);
        self.player.bends = v("bend");
        self.level = 10f32.powf(v("output") / 20.0);
    }

    /// `part` of the way to where the knobs stand that a sounding key hears move.
    fn settle(&mut self, part: f64) {
        let Patch { place, distance, mute, pickups: [neck, bridge], .. } = &mut self.patch;
        for (v, goal) in [place, distance, mute, neck, bridge].into_iter().zip(self.goal) {
            *v += (goal - *v) * part;
            if (goal - *v).abs() < 1e-4 { *v = goal; }
        }
    }
}

impl Synth for Keys {
    const SPEC: &'static Spec = &SPEC;
    const PARAMS: &'static [Param] = &PARAMS;
    const ACCENT: Color = Color::rgb(0x5fb7a6);
    const CLAP_ID: &'static str = "org.aquila.ml-keys";
    const VST3_ID: [u8; 16] = *b"AquilaMlKeys0001";
    const VST3_KIND: &'static [Vst3SubCategory] = &[Vst3SubCategory::Instrument, Vst3SubCategory::Piano, Vst3SubCategory::Stereo];
    type Voice = Tone;
    type Picture = Picture;

    fn new(rate: f32) -> Keys {
        let steps: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        let twice = rate * OVER as f32;
        let mut synth = Keys {
            rate, steps: steps.clone(), patch: Patch::default(), goal: [0.0; 5], player: Player::new(twice, MOST), song: Song::default(), amp: Amp::new(f64::from(twice)), down: Default::default(),
            phaser: Phaser::new(rate), chorus: Chorus::new(rate), tremolo: Tremolo::new(rate), cabinet: Cabinet::new(rate), slow: Lfo::new(1), depth: 0.0, hz: 5.0, beat: 0, sides: true,
            phase: [0.0, 0.5], blend: 0.0, boxed: false, output: Glide::new(1.0), level: 1.0, room: [vec![0.0; OVER * STRETCH], vec![0.0; OVER * STRETCH]], since: 0, swing: 0.0,
        };
        synth.take(&steps);
        synth.reset();
        synth
    }

    fn reset(&mut self) {
        self.player.reset();
        self.settle(1.0);
        self.amp.reset();
        (self.down, self.slow, self.since, self.swing) = (Default::default(), Lfo::new(1), 0, 0.0);
        (self.phaser, self.tremolo) = (Phaser::new(self.rate), Tremolo::new(self.rate));
        self.chorus.reset();
        self.cabinet.reset();
        self.output = Glide::new(self.level);
    }

    fn set(&mut self, steps: &[i32], song: &Song) {
        self.song = *song;
        if self.steps != steps { self.take(steps); }
    }

    fn player(&mut self) -> (&mut Player<Tone>, &Patch) { (&mut self.player, &self.patch) }

    fn render(&mut self, left: &mut [f32], right: &mut [f32], picture: Option<&Picture>) {
        let frames = left.len();
        let seconds = frames as f32 / self.rate;
        let part = if self.player.playing() { 1.0 - (-seconds / 0.015).exp() } else { 1.0 };
        self.settle(f64::from(part));
        // A hundred pictures a second are enough.
        self.since += frames;
        let shows = picture.filter(|_| self.since as f32 >= 0.01 * self.rate);
        self.patch.stage.asks = shows.is_some();
        self.patch.stage.level.set(0.0);
        let [a, b] = &mut self.room;
        let (a, b) = (&mut a[..OVER * frames], &mut b[..OVER * frames]);
        a.fill(0.0);
        b.fill(0.0);
        self.player.render(&self.patch, a, b);
        self.amp.run(a, b);
        for ((out, two), half) in [(&mut *left, &*a), (&mut *right, &*b)].into_iter().zip(&mut self.down) {
            for (y, x) in out.iter_mut().zip(two.chunks_exact(OVER)) { *y = half.down(x[0], x[1]); }
        }
        self.phaser.run(self.phase[0], self.phase[1], left, right);
        self.chorus.run(self.blend, left, right);
        // The wheel brings the tremolo in.
        let depth = self.depth + self.player.wheel() * (1.0 - self.depth);
        let was = self.slow.phase;
        match self.beat {
            0 => self.slow.next(Slow::Sine, self.hz, seconds),
            k => self.slow.follow(Slow::Sine, &self.song, BEATS[(k - 1).min(BEATS.len() - 1)].1, seconds),
        };
        // The song goes on within a block, which tells where it is only once.
        if let Some(beats) = &mut self.song.beats { *beats += f64::from(seconds * self.song.tempo / 60.0); }
        let on = (self.slow.phase - was).rem_euclid(1.0);
        self.tremolo.run(depth, self.sides, was, on / frames.max(1) as f32, left, right);
        self.cabinet.run(self.boxed, left, right);
        self.output.to(self.level, frames);
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let gain = self.output.next();
            (*l, *r) = (*l * gain, *r * gain);
        }
        if let Some(picture) = shows {
            self.swing = (self.swing + 0.9 * self.since as f32 / self.rate).fract();
            self.since = 0;
            picture.take(self.patch.stage.level.get(), &self.patch.stage.shown.get(), self.swing);
        }
    }

    fn draw(p: &mut Panel, picture: &Picture) { face::draw(p, picture); }
}

pub type MlKeys = Instrument<Keys>;

#[cfg(not(feature = "linked"))]
nih_export_clap!(MlKeys);
#[cfg(not(feature = "linked"))]
nih_export_vst3!(MlKeys);
os_plugkit::linked_clap_entry!(MlKeys);
