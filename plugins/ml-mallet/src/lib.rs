// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! ML Mallet: struck bars, tongues, tubes, bells, bowls and gongs. The mallet's push goes to every mode of the bar as
//! much as its spectrum and the place of the blow give it; tubes under the bar bring the note out, and discs that turn
//! in their mouths shut and open them.

mod bars;
mod look;
mod room;
#[cfg(test)]
mod tests;
mod tone;

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use aquila_synths::control::{Scale, decibels, names, percent, time};
use aquila_synths::env::{BEATS, Glide, Lfo, Slow};
use aquila_synths::osc::sine;
use aquila_synths::panel::{EDGE, MUTED, Panel, TEXT, WELL};
use aquila_synths::player::hertz;
use aquila_synths::{Instrument, Param, Player, Song, Spec, Synth, semitones};
use lemon_small_fx::view::{Hit, Target};
use nih_plug::prelude::*;
use os_ui::{Color, Font, Rect};

use bars::{ALL, MODES};
use room::Room;
use tone::{Patch, ROWS, Tone, gain};

/// The most bars that ring at a time.
const MOST: usize = 32;

/// A setting in turns, strokes or semitones with one digit.
const fn tenths(id: &'static str, name: &'static str, min: f32, max: f32, unit: &'static str, start: i32) -> Param {
    Param { id, name, scale: Scale::Even { min, max, steps: ((max - min) * 10.0 + 0.5) as i32, digits: 1, unit, low: "" }, start }
}

const PARAMS: [Param; 28] = [
    names("bars", "Bars", bars::NAMES, 0),
    percent("hardness", "Hardness", -100, 100, 0),
    percent("place", "Place", 0, 100, 20),
    percent("knock", "Knock", 0, 100, 40),
    percent("vary", "Vary", 0, 100, 25),
    tenths("roll", "Roll", 3.0, 24.0, "/s", 0).low("Off"),
    percent("touch", "Touch", 0, 100, 50),
    percent("velocity", "Velocity", 0, 100, 75),
    tenths("fall", "Fall", -12.0, 12.0, " st", 120),
    semitones("bend", "Bend", 0, 24, 2),
    semitones("tune", "Tune", -24, 24, 0),
    percent("stiffness", "Stiffness", -100, 100, 0),
    percent("overtones", "Overtones", -100, 100, 0),
    percent("shine", "Shine", -100, 100, 0),
    percent("buzz", "Buzz", 0, 100, 0),
    percent("decay", "Decay", 10, 400, 100),
    time("release", "Release", 20.0, 10_000.0, 600).high("Let ring"),
    percent("beating", "Beating", 0, 100, 30),
    tenths("beat", "Beat rate", 0.1, 12.0, " Hz", 19),
    percent("tubes", "Tubes", 0, 100, 50),
    tenths("rate", "Disc rate", 0.1, 12.0, " Hz", 44),
    names("song", "Song time", &TIMES, 0),
    percent("depth", "Depth", 0, 100, 0),
    percent("sides", "Sides", 0, 100, 50),
    percent("width", "Width", 0, 100, 60),
    percent("tone", "Tone", -100, 100, 0),
    percent("room", "Room", 0, 100, 18),
    decibels("output", "Output", -24, 12, 0),
];

const TIMES: [&str; BEATS.len() + 1] = {
    let mut all = ["Free"; BEATS.len() + 1];
    let mut k = 0;
    while k < BEATS.len() { all[k + 1] = BEATS[k].0; k += 1; }
    all
};

aquila_fx::describe!("ML Mallet", "Marimba, vibraphone, bells, gongs and other struck bars, with mallets from yarn to brass", (980, 572), PARAMS);

pub struct Mallet {
    rate: f32,
    steps: Vec<i32>,
    patch: Patch,
    player: Player<Tone>,
    song: Song,
    discs: Lfo,
    hz: f32,
    beat: usize,
    depth: f32,
    sides: f32,
    /// The lows on both sides, and how much of them and of the highs is let through.
    lows: [f32; 2],
    tilt: [Glide; 2],
    tilts: [f32; 2],
    room: Room,
    wet: Glide,
    much: f32,
    output: Glide,
    level: f32,
}

/// What the sound tells the window: of the bars struck last the pitch and loudness of each mode, the seconds since the
/// last blow, how hard and where it was, and how far the discs have turned.
pub struct Picture { modes: [AtomicU32; 2 * ROWS * MODES], stroke: [AtomicU32; 3], discs: [AtomicU32; 2] }

impl Default for Picture {
    fn default() -> Self { Picture { modes: std::array::from_fn(|_| AtomicU32::new(0)), stroke: Default::default(), discs: Default::default() } }
}

impl Mallet {
    fn take(&mut self, steps: &[i32]) {
        self.steps.copy_from_slice(steps);
        let v = |id: &str| { let k = PARAMS.iter().position(|p| p.id == id).unwrap_or(0); PARAMS[k].value(steps[k]) };
        let part = |id: &str| v(id) / 100.0;
        let patch = &mut self.patch;
        patch.version = patch.version.wrapping_add(1).max(1);
        patch.bars = v("bars") as usize;
        (patch.hardness, patch.place, patch.knock, patch.vary) = (part("hardness"), part("place"), part("knock"), part("vary"));
        patch.roll = if v("roll") <= 3.0 { 0.0 } else { v("roll") };
        (patch.touch, patch.velocity, patch.fall) = (part("touch"), part("velocity"), v("fall"));
        (patch.tune, patch.stiff, patch.shine) = (v("tune"), part("stiffness"), part("shine"));
        patch.overtones = overtones(part("overtones"));
        (patch.buzz, patch.decay, patch.tubes) = (part("buzz"), part("decay"), part("tubes"));
        patch.release = if v("release") >= 9999.0 { None } else { Some(v("release") / 1000.0) };
        (patch.pairs, patch.beat, patch.width) = (part("beating"), v("beat"), part("width"));
        self.player.bends = v("bend");
        (self.hz, self.beat, self.depth, self.sides) = (v("rate"), v("song") as usize, part("depth"), part("sides"));
        let tone = part("tone");
        self.tilts = if tone > 0.0 { [gain(-4.0 * tone), gain(9.0 * tone)] } else { [gain(-2.0 * tone), gain(20.0 * tone)] };
        self.much = 0.9 * part("room") * part("room").sqrt();
        self.room.set(part("room"));
        self.level = gain(v("output"));
    }
}

fn overtones(part: f32) -> f32 { gain(if part > 0.0 { 14.0 } else { 30.0 } * part) }

impl Synth for Mallet {
    const SPEC: &'static Spec = &SPEC;
    const PARAMS: &'static [Param] = &PARAMS;
    const ACCENT: Color = Color::rgb(0x7aa7e8);
    const CLAP_ID: &'static str = "org.aquila.ml-mallet";
    const VST3_ID: [u8; 16] = *b"AquilaMlMallet01";
    type Voice = Tone;
    type Picture = Picture;

    fn new(rate: f32) -> Mallet {
        let steps: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        let mut synth = Mallet {
            rate, steps: steps.clone(), patch: Patch::default(), player: Player::new(rate, MOST), song: Song::default(), discs: Lfo::new(1), hz: 1.0, beat: 0, depth: 0.0, sides: 0.0,
            lows: [0.0; 2], tilt: [Glide::new(1.0); 2], tilts: [1.0; 2], room: Room::new(rate), wet: Glide::new(0.0), much: 0.0, output: Glide::new(1.0), level: 1.0,
        };
        synth.take(&steps);
        synth.reset();
        synth
    }

    fn reset(&mut self) {
        self.player.reset();
        self.room.reset();
        self.patch.last.iter().for_each(|last| last.set(0));
        self.patch.blows.set(0);
        (self.discs, self.lows) = (Lfo::new(1), [0.0; 2]);
        self.tilt = self.tilts.map(Glide::new);
        (self.wet, self.output) = (Glide::new(self.much), Glide::new(self.level));
    }

    fn set(&mut self, steps: &[i32], song: &Song) {
        self.song = *song;
        if self.steps != steps { self.take(steps); }
    }

    fn player(&mut self) -> (&mut Player<Tone>, &Patch) { (&mut self.player, &self.patch) }

    fn ringing(&self) -> bool { self.much > 0.0 && self.room.level > 1e-5 }

    fn render(&mut self, left: &mut [f32], right: &mut [f32], picture: Option<&Picture>) {
        let frames = left.len();
        let seconds = frames as f32 / self.rate;
        match self.beat {
            0 => self.discs.next(Slow::Sine, self.hz, seconds),
            k => self.discs.follow(Slow::Sine, &self.song, BEATS[(k - 1).min(BEATS.len() - 1)].1, seconds),
        };
        if let Some(beats) = &mut self.song.beats { *beats += f64::from(seconds * self.song.tempo / 60.0); }
        // The wheel turns them on as well.
        let depth = self.depth + (1.0 - self.depth) * self.player.wheel();
        self.patch.shut = [0.0, 0.5 * self.sides].map(|late| depth * (0.5 - 0.5 * sine(self.discs.phase + 0.25 + late)));
        self.patch.watched = picture.is_some();
        if picture.is_some() {
            self.patch.board.iter().for_each(|place| place.set([0.0; 2]));
            let [age, hard, place] = self.patch.stroke.get();
            self.patch.stroke.set([age + seconds, hard, place]);
        }
        left.fill(0.0);
        right.fill(0.0);
        self.player.render(&self.patch, left, right);
        for (tilt, to) in self.tilt.iter_mut().zip(self.tilts) { tilt.to(to, frames); }
        let corner = 1.0 - (-std::f32::consts::TAU * (600.0 / self.rate).min(0.4)).exp();
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let [low, high] = [self.tilt[0].next(), self.tilt[1].next()];
            for (v, lows) in [l, r].into_iter().zip(&mut self.lows) {
                *lows += (*v - *lows) * corner;
                if lows.abs() < 1e-15 { *lows = 0.0; }
                *v = *lows * low + (*v - *lows) * high;
            }
        }
        self.wet.to(self.much, frames);
        let wet = &mut self.wet;
        self.room.run(left, right, || wet.next());
        self.output.to(self.level, frames);
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let gain = self.output.next();
            (*l, *r) = (*l * gain, *r * gain);
        }
        if let Some(picture) = picture {
            let board = self.patch.board.iter().flat_map(|place| place.get());
            for (to, v) in picture.modes.iter().zip(board) { to.store(v.to_bits(), Relaxed); }
            for (to, v) in picture.stroke.iter().zip(self.patch.stroke.get()) { to.store(v.to_bits(), Relaxed); }
            for (to, late) in picture.discs.iter().zip([0.0, 0.5 * self.sides]) { to.store((self.discs.phase + late).to_bits(), Relaxed); }
        }
    }

    fn draw(p: &mut Panel, picture: &Picture) {
        choose(p, Rect::new(140.0, 12.0, 824.0, 58.0));
        modes(p, Rect::new(16.0, 82.0, 948.0, 150.0), picture);
        scene(p, Rect::new(16.0, 244.0, 222.0, 256.0), picture);
        // Beside the mallet its own settings and the player's, beside the bar the bar's, beside the tube what is around.
        let rows = [
            (286.0, [("hardness", "Hardness"), ("place", "Place"), ("knock", "Knock"), ("vary", "Vary"), ("roll", "Roll"), ("touch", "Touch"), ("velocity", "Velocity"), ("fall", "Fall"), ("bend", "Bend")]),
            (371.0, [("tune", "Tune"), ("stiffness", "Stiffness"), ("overtones", "Overtones"), ("shine", "Shine"), ("buzz", "Buzz"), ("decay", "Decay"), ("release", "Release"), ("beating", "Beating"), ("beat", "Beat rate")]),
            (456.0, [("tubes", "Tubes"), ("rate", "Rate"), ("song", "Song time"), ("depth", "Depth"), ("sides", "Sides"), ("width", "Width"), ("tone", "Tone"), ("room", "Room"), ("output", "Output")]),
        ];
        for (y, row) in rows {
            for (k, (id, name)) in row.into_iter().enumerate() { p.knob_as(id, name, 290.0 + 76.0 * k as f32 + if k > 4 { 26.0 } else { 0.0 }, y, 17.0); }
        }
    }
}

/// The instruments in two rows.
fn choose(p: &mut Panel, r: Rect) {
    let now = p.value("bars") as usize;
    let across = ALL.len().div_ceil(2);
    let (w, h) = (r.w / across as f32, r.h / 2.0);
    p.c.fill_rrect(r, 8.0, WELL);
    for (k, name) in bars::NAMES.iter().enumerate() {
        let part = Rect::new(r.x + (k % across) as f32 * w, r.y + (k / across) as f32 * h, w, h);
        if k == now { p.c.fill_rrect(part.inset(2.5), 6.0, Mallet::ACCENT); }
        let font = Font::new(12);
        p.c.text_center(if k == now { font.bold() } else { font }, part, if k == now { Color::rgb(0x14161a) } else { MUTED }, name);
        p.hits.push(Hit { r: part, t: Target::Choice("bars".into(), k as i32) });
    }
}

/// The modes as lines over their frequency, as high as they are loud. Behind them what a blow on middle C gives, and as
/// a face how far up the mallet reaches.
fn modes(p: &mut Panel, r: Rect, picture: &Picture) {
    let accent = Mallet::ACCENT;
    let well = p.well(r);
    let place = |hz: f32| well.x + well.w * (hz / 30.0).ln() / (16_000.0f32 / 30.0).ln();
    let high = |level: f32| well.bottom() - (well.h - 16.0) * (1.0 + level.max(1e-6).log10() / 3.5).clamp(0.0, 1.05);
    for (hz, name) in [(100.0, "100"), (1000.0, "1k"), (10_000.0, "10k")] {
        p.c.line(place(hz), well.y, place(hz), well.bottom(), 1.0, EDGE.with_alpha(90));
        p.c.text(Font::new(10), place(hz) + 4.0, well.y + 3.0, MUTED.with_alpha(150), name);
    }
    let bars = &ALL[(p.value("bars") as usize).min(ALL.len() - 1)];
    let part = |p: &Panel, id: &str| p.value(id) / 100.0;
    let pitch = 60.0 + p.value("tune");
    let seconds = tone::touch(bars, pitch, part(p, "hardness"), 0.8, 0.0);
    p.c.push_clip(well);
    let mut face: Vec<(f32, f32)> = (0..=120).map(|k| { let hz = 30.0 * (16_000.0f32 / 30.0).powf(k as f32 / 120.0); (place(hz), high(tone::passes(seconds, hz))) }).collect();
    p.c.polyline(&face, 1.0, accent.with_alpha(70));
    face.extend([(well.right(), well.bottom()), (well.x, well.bottom())]);
    p.c.fill_polygon(&face, accent.with_alpha(20));
    let (over, stiff, struck) = (overtones(part(p, "overtones")), part(p, "stiffness"), part(p, "place"));
    for (k, mode) in bars.modes.iter().enumerate() {
        let hz = hertz(pitch) * bars.at(k, pitch, stiff);
        let through = tone::passes(seconds, hz).powf(if mode.grow > 0.0 { 0.45 } else { 1.0 });
        let level = gain(mode.loud) * bars.takes(k, struck).abs() * through * if bars.over(k) { over } else { 1.0 };
        p.c.line(place(hz), high(level), place(hz), well.bottom(), 1.0, accent.with_alpha(90));
    }
    for mode in picture.modes.chunks_exact(2) {
        let [hz, level] = [0, 1].map(|k| f32::from_bits(mode[k].load(Relaxed)));
        if hz < 30.0 || level < 1e-5 { continue; }
        let (x, y) = (place(hz), high(level / 0.25));
        p.c.fill_rect_gradient(Rect::new(x - 1.25, y, 2.5, well.bottom() - y), accent, accent.with_alpha(40), 0.0);
        p.c.fill_circle(x, y, 3.0, accent.shade(0.25));
    }
    p.c.pop_clip();
}

/// The mallet over the bar, and the tube under it with its disc: what the knobs beside each of them belong to.
fn scene(p: &mut Panel, r: Rect, picture: &Picture) {
    let accent = Mallet::ACCENT;
    let well = p.well(r);
    let bars = p.value("bars") as usize;
    let [age, hard, struck] = picture.stroke.each_ref().map(|v| f32::from_bits(v.load(Relaxed)));
    let loud = picture.modes.chunks_exact(2).map(|m| f32::from_bits(m[1].load(Relaxed))).fold(0.0, f32::max);
    let (x, y, unit) = (well.cx(), 366.0, 78.0);
    let far = 0.075 * (loud / 0.25).min(1.0).sqrt();
    let now = far * sine(4.7 * age);
    let drawing = look::drawing(bars);
    let at = |points: &[look::Point], far: f32, line: bool| -> Vec<(f32, f32)> { points.iter().map(|v| { let (a, b) = look::swung(bars, *v, far, line); (x + unit * a, y + unit * b) }).collect() };
    let shut = |mut line: Vec<(f32, f32)>| { line.extend(line.first().copied()); line };
    p.c.push_clip(well);
    // How far it swings, and where it is.
    for (far, alpha) in [(-far, 70), (far, 70), (now, 255)] {
        if alpha < 255 && loud < 1e-3 { continue; }
        for face in &drawing.faces {
            let face = at(face, far, false);
            if alpha == 255 { p.c.fill_polygon(&face, WELL.mix(accent, 0.26)); }
            p.c.polyline(&shut(face), 1.5, accent.with_alpha(alpha));
        }
        for line in &drawing.lines { p.c.polyline(&at(line, far, true), 1.25, accent.with_alpha((f32::from(alpha) * 0.7) as u8)); }
    }
    for (a, b) in &drawing.dots { let (a, b) = look::swung(bars, (*a, *b), now, false); p.c.fill_circle(x + unit * a, y + unit * b, 2.5, WELL); }
    // The tube, clearer the more there is of it, and the disc in its mouth.
    let tubes = tone::share(p.value("tubes") / 100.0, 0.5, ALL[bars.min(ALL.len() - 1)].tubes[0].max(0.15));
    let (top, foot, half) = (424.0, well.bottom() - 12.0, 21.0);
    let depth = p.value("depth") / 100.0;
    p.c.fill_rect_gradient(Rect::new(x - half, top, 2.0 * half, foot - top), accent.with_alpha((70.0 * tubes) as u8), accent.with_alpha(0), 0.0);
    p.c.polyline(&[(x - half, top), (x - half, foot), (x + half, foot), (x + half, top)], 1.5, accent.with_alpha((60.0 + 195.0 * tubes) as u8));
    let turn = f32::from_bits(picture.discs[0].load(Relaxed)) * std::f32::consts::PI;
    let (s, c) = turn.sin_cos();
    let disc = if depth > 0.0 { TEXT } else { MUTED.with_alpha(90) };
    p.c.line(x - 17.0 * s, top + 20.0 + 17.0 * c, x + 17.0 * s, top + 20.0 - 17.0 * c, 2.5, disc);
    p.c.fill_circle(x, top + 20.0, 2.5, disc);
    // The mallet: up again a moment after the blow, and the larger the softer it is.
    let place = if hard > 0.0 && age < 0.6 { struck } else { p.value("place") / 100.0 };
    let soft = 0.5 - 0.5 * p.value("hardness") / 100.0;
    let head = 6.5 + 7.0 * soft;
    let up = 26.0 * if hard > 0.0 { 1.0 - (-age / 0.07).exp() } else { 1.0 };
    let ((a, b), (to_x, to_y)) = look::contact(bars, place);
    let (mx, my) = (x + unit * a + (head + up) * to_x, y + unit * b + (head + up) * to_y);
    p.c.line(mx, my, mx + 150.0, my - 98.0, 3.0, Color::rgb(0x8d7a5e));
    if soft > 0.5 { p.c.fill_circle(mx, my, head + 1.5, TEXT.with_alpha((130.0 * (soft - 0.5)) as u8)); }
    p.c.fill_circle(mx, my, head, Color::rgb(0xaab4c8).mix(Color::rgb(0xf0f2f8), soft));
    p.c.pop_clip();
}

pub type MlMallet = Instrument<Mallet>;

#[cfg(not(feature = "linked"))]
nih_export_clap!(MlMallet);
#[cfg(not(feature = "linked"))]
nih_export_vst3!(MlMallet);
os_plugkit::linked_clap_entry!(MlMallet);
