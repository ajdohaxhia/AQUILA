// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The window: what is struck and the pickup that hears it, swinging so slowly that the eye can follow, and beside it
//! one turn of the sound that comes of it. While nothing sounds, the turn is the one a key of middle strength would give.

use std::f32::consts::{PI, TAU};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use aquila_synths::Synth;
use aquila_synths::panel::{EDGE, Panel};
use os_ui::{Canvas, Color, Rect};

use crate::Keys;
use crate::sound::{self, Kind, Shown, TURN};
use crate::wire;

/// What the sound tells the window.
pub struct Picture { kind: AtomicU32, level: AtomicU32, swing: AtomicU32, age: AtomicU32, turn: AtomicU32, wave: [AtomicU32; TURN], string: [AtomicU32; TURN] }

impl Default for Picture {
    fn default() -> Self {
        let nothing = || AtomicU32::new(0);
        Picture { kind: nothing(), level: nothing(), swing: nothing(), age: nothing(), turn: nothing(), wave: std::array::from_fn(|_| nothing()), string: std::array::from_fn(|_| nothing()) }
    }
}

impl Picture {
    pub fn take(&self, level: f32, shown: &Shown, turn: f32) {
        self.level.store(level.to_bits(), Relaxed);
        self.turn.store(turn.to_bits(), Relaxed);
        if level <= 0.0 { return; }
        self.kind.store(shown.kind as u32, Relaxed);
        self.swing.store(shown.swing.to_bits(), Relaxed);
        self.age.store(shown.age.to_bits(), Relaxed);
        for (to, v) in self.wave.iter().zip(shown.wave).chain(self.string.iter().zip(shown.string)) { to.store(v.to_bits(), Relaxed); }
    }

    /// How loud it is, where the slow turn stands, and what the loudest voice shows.
    fn read(&self) -> (f32, f32, Shown) {
        let v = |of: &AtomicU32| f32::from_bits(of.load(Relaxed));
        let of = |all: &[AtomicU32; TURN]| std::array::from_fn(|k| v(&all[k]));
        (v(&self.level), v(&self.turn), Shown { kind: Kind::of(self.kind.load(Relaxed) as i32), swing: v(&self.swing), age: v(&self.age), wave: of(&self.wave), string: of(&self.string) })
    }
}

const STEEL: Color = Color::rgb(0xc6ccd6);
const DARK: Color = Color::rgb(0x6d7480);
const BLOCK: Color = Color::rgb(0x343841);
const COPPER: Color = Color::rgb(0xb07a55);
const ACCENT: Color = Keys::ACCENT;
/// A width of the magnet's field, in the picture.
const WIDTH: f32 = 25.0;

pub fn draw(p: &mut Panel, picture: &Picture) {
    let kind = Kind::of(p.value("model") as i32);
    let (place, distance) = (p.value("place") / 100.0, p.value("distance") / 100.0);
    let (level, at, shown) = picture.read();
    let sounds = level > 1e-4 && shown.kind == kind;
    p.choice("model", Rect::new(116.0, 12.0, 258.0, 26.0));
    p.switch("cabinet", Rect::new(808.0, 12.0, 76.0, 26.0));
    let (left, right) = (p.well(Rect::new(16.0, 52.0, 560.0, 182.0)), p.well(Rect::new(588.0, 52.0, 296.0, 182.0)));
    // What the hammer does, how long it lasts, and the pickup, about where each of them is in the picture.
    for (id, x) in [("touch", 50.0), ("hardness", 120.0), ("bell", 190.0), ("noise", 260.0), ("decay", 344.0), ("release", 414.0), ("stretch", 710.0), ("wear", 780.0), ("bend", 850.0)] { p.knob(id, x, 290.0, 18.0); }
    if kind == Kind::Clav {
        p.knob("mute", 498.0, 290.0, 18.0);
        p.choice("pickups", Rect::new(354.0, 60.0, 214.0, 24.0));
    } else {
        for (id, x) in [("place", 498.0), ("distance", 568.0)] { p.knob(id, x, 290.0, 18.0); }
    }
    // The way of the sound from there on.
    for (id, name, x) in [("bass", "Bass", 50.0), ("treble", "Treble", 120.0), ("drive", "Drive", 190.0), ("phaser", "Phaser", 274.0), ("speed", "Rate", 344.0), ("chorus", "Chorus", 428.0), ("tremolo", "Tremolo", 512.0), ("rate", "Rate", 582.0), ("beat", "Song time", 652.0), ("output", "Output", 850.0)] {
        p.knob_as(id, name, x, 396.0, 18.0);
    }
    p.choice("way", Rect::new(696.0, 383.0, 100.0, 26.0));

    let (heard, mute) = (now_heard(p.value("pickups")), p.value("mute") / 100.0);
    let c = &mut *p.c;
    let near = (2.2 * (0.5 - distance)).exp2();
    let middle = match kind { Kind::Tine => 0.9 * near, _ => 0.9 * (1.0 - (-1.9 * near).exp()) };
    let (swing, turn) = if sounds { (shown.swing, at) } else { (0.0, 0.0) };
    // The hammer is up when a key goes down, and falls back.
    let up = if sounds { (-shown.age / 0.07).exp() } else { 0.0 };
    c.push_clip(left);
    match kind {
        Kind::Tine => rod(c, left, place, distance, swing / near, turn, up),
        Kind::Reed => reed(c, left, place, distance, swing, turn, up),
        Kind::Clav => string(c, left, heard, sounds.then_some(&shown.string), turn, mute),
    }
    c.pop_clip();
    c.push_clip(right);
    let quiet;
    let (wave, high) = if sounds {
        (&shown.wave, (shown.wave.iter().fold(0.0f32, |m, v| m.max(v.abs())) / 0.5).min(1.0).powf(0.35))
    } else {
        quiet = if kind == Kind::Clav { wire::sketch(heard) } else { sound::turn::<TURN>(kind, f64::from(middle), f64::from(place), 220.0).map(|v| v as f32) };
        (&quiet, 0.8)
    };
    graph(c, right, wave, high, sounds.then_some(turn));
    c.pop_clip();
}

/// Which of the string's pickups are heard, and whether against each other.
fn now_heard(choice: f32) -> [f32; 2] { [[1.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, -1.0]][(choice as usize).min(3)] }

/// One turn of the sound; `at`: where the picture beside it stands.
fn graph(c: &mut Canvas, r: Rect, wave: &[f32; TURN], high: f32, at: Option<f32>) {
    let middle = r.cy();
    for k in 1..4 { let x = r.x + r.w * k as f32 / 4.0; c.line(x, r.y, x, r.bottom(), 1.0, EDGE.with_alpha(70)); }
    c.line(r.x, middle, r.right(), middle, 1.0, EDGE.with_alpha(150));
    let most = wave.iter().fold(1e-9f32, |m, v| m.max(v.abs()));
    let place = |turn: f32| {
        let k = turn * TURN as f32;
        let (a, b) = (wave[k as usize % TURN], wave[(k as usize + 1) % TURN]);
        (r.x + r.w * turn, middle - (a + (b - a) * k.fract()) / most * high * r.h * 0.42)
    };
    let line: Vec<(f32, f32)> = (0..=TURN).map(|k| place(k as f32 / TURN as f32)).collect();
    let color = if at.is_some() { ACCENT } else { ACCENT.mix(DARK, 0.55) };
    let mut face = line.clone();
    face.extend([(r.right(), middle), (r.x, middle)]);
    c.fill_polygon(&face, color.with_alpha(30));
    c.rounded_polyline(&line, 2.0, color);
    if let Some((x, y)) = at.map(place) {
        c.fill_circle(x, y, 7.0, ACCENT.with_alpha(60));
        c.fill_circle(x, y, 3.6, Color::rgb(0xf4f7f6));
    }
}

/// A block of metal with a screw in it.
fn block(c: &mut Canvas, r: Rect) {
    c.fill_rect_gradient(r, BLOCK.shade(0.10), BLOCK.shade(-0.08), 5.0);
    c.stroke_rrect(r.inset(0.5), 4.5, 1.0, EDGE.shade(0.08));
    let (x, y) = (r.cx(), r.cy());
    c.fill_circle(x, y, 7.0, DARK);
    c.line(x - 4.5, y - 3.0, x + 4.5, y + 3.0, 1.8, BLOCK.shade(-0.1));
}

/// What a held bar does along its length, when its end moves by one.
fn bent(at: f32) -> f32 { at * at * (3.0 - at) / 2.0 }

/// Never out of the picture.
fn within(v: f32, most: f32) -> f32 { most * (v / most).tanh() }

/// The hammer under the bar at `x`, whose top is at `y`.
fn hammer(c: &mut Canvas, x: f32, y: f32) {
    c.line(x - 1.0, y + 14.0, x - 46.0, y + 40.0, 4.0, Color::rgb(0x5b4a3b));
    c.fill_rect_gradient(Rect::new(x - 9.0, y + 5.0, 18.0, 17.0), Color::rgb(0x8d7257), Color::rgb(0x664f3c), 3.0);
    c.fill_rrect(Rect::new(x - 7.0, y, 14.0, 8.0), 3.0, Color::rgb(0xcfc6b8));
}

fn rod(c: &mut Canvas, r: Rect, place: f32, distance: f32, swing: f32, turn: f32, up: f32) {
    let (rest, from, tip) = (r.y + r.h * 0.54, r.x + 58.0, r.right() - 122.0);
    let to = tip - 5.0 - 26.0 * distance;
    let at = |k: f32, far: f32| (from + (to - from) * k, rest - far * bent(k));
    let line = |far: f32| (0..=24).map(|k| at(k as f32 / 24.0, far)).collect::<Vec<_>>();
    // The bar that swings with the rod, over it.
    c.fill_rect_gradient(Rect::new(from - 6.0, rest - 38.0, (to - from) * 0.74, 9.0), DARK.shade(0.12), DARK.shade(-0.16), 3.0);
    c.fill_rect(Rect::new(from - 6.0, rest - 30.0, 14.0, 26.0), DARK.shade(-0.2));
    // The magnet in its coil, as far off the rod's rest as it is set.
    let axis = rest - (0.05 + 0.8 * place) * WIDTH;
    for k in 1..4 { c.arc(tip, axis, 9.0 * k as f32 + 2.0, PI - 1.0, 2.0, 1.2, ACCENT.with_alpha(100 - 25 * k as u8)); }
    c.fill_polygon(&[(tip, axis - 2.5), (tip, axis + 2.5), (tip + 26.0, axis + 13.0), (tip + 26.0, axis - 13.0)], STEEL.shade(-0.08));
    let coil = Rect::new(tip + 24.0, axis - 27.0, 58.0, 54.0);
    c.fill_rect_gradient(coil, COPPER.shade(0.06), COPPER.shade(-0.18), 4.0);
    for k in 1..12 { let x = coil.x + coil.w * k as f32 / 12.0; c.line(x, coil.y + 2.0, x, coil.bottom() - 2.0, 1.0, COPPER.shade(-0.28)); }
    for x in [coil.x - 3.0, coil.right() - 3.0] { c.fill_rrect(Rect::new(x, coil.y - 5.0, 6.0, coil.h + 10.0), 2.0, BLOCK.shade(0.06)); }
    c.line(coil.right() + 3.0, axis, r.right(), axis, 5.0, DARK.shade(-0.2));
    hammer(c, from + (to - from) * 0.55, rest + 4.0 + 30.0 * (1.0 - up));
    // How far it swings, and where it is just now.
    let far = within(swing * WIDTH, 58.0);
    if far > 0.3 {
        let mut face = line(far);
        face.extend(line(-far).into_iter().rev());
        c.fill_polygon(&face, ACCENT.with_alpha(34));
    }
    let now = far * (TAU * turn).sin();
    c.rounded_polyline(&line(now), 3.6, STEEL);
    // The spring that tunes it.
    for k in 0..7 {
        let (x, y) = at(0.76 + 0.018 * k as f32, now);
        c.line(x - 1.6, y + 6.0, x + 1.6, y - 6.0, 2.0, Color::rgb(0xa79a7c));
    }
    block(c, Rect::new(r.x + 18.0, rest - 46.0, 40.0, 66.0));
}

fn reed(c: &mut Canvas, r: Rect, place: f32, distance: f32, swing: f32, turn: f32, up: f32) {
    let (rest, from, to) = (r.y + r.h * 0.54, r.x + 58.0, r.right() - 112.0);
    let gap = 26.0 + 20.0 * distance;
    let middle = rest - (gap - 9.0) * 0.6 * place;
    // The plate: a slot that the reed's end swings in.
    let back = Rect::new(to - 34.0, middle - gap - 26.0, 84.0, 2.0 * gap + 52.0);
    let inside = Rect::new(back.x - 1.0, middle - gap, 62.0, 2.0 * gap);
    c.fill_rect_gradient(back, BLOCK.shade(0.16), BLOCK.shade(0.02), 5.0);
    c.fill_rect(inside, aquila_synths::panel::WELL);
    hammer(c, from + (to - from) * 0.5, rest + 5.0 + 29.0 * (1.0 - up));
    let far = (gap - 7.0) * swing.min(1.0);
    let now = far * (TAU * turn).sin();
    // The nearer the reed, the more the edge is charged.
    for (y, gone) in [(inside.y, rest - now - inside.y), (inside.bottom(), inside.bottom() - rest + now)] {
        let close = (1.0 - gone / (2.0 * gap)).clamp(0.0, 1.0).powi(2);
        c.line(inside.x + 1.0, y, inside.right(), y, 2.5, ACCENT.with_alpha((70.0 + 180.0 * close) as u8));
        let long = if y == inside.y { 13.0 } else { -13.0 };
        for k in 0..5 { let x = inside.x + 8.0 + 11.0 * k as f32; c.line(x, y + 0.3 * long, x, y + long, 1.4, ACCENT.with_alpha((26.0 + 130.0 * close) as u8)); }
    }
    let bar = |far: f32, thick: f32| {
        let edge = |side: f32| (0..=20).map(move |k| { let k = k as f32 / 20.0; (from + (to - from) * k, rest - far * bent(k) + side * thick * (1.0 - 0.35 * k)) }).collect::<Vec<_>>();
        let mut all = edge(-1.0);
        all.extend(edge(1.0).into_iter().rev());
        all
    };
    if far > 0.3 {
        let mut face: Vec<(f32, f32)> = (0..=24).map(|k| { let k = k as f32 / 24.0; (from + (to - from) * k, rest - far * bent(k)) }).collect();
        face.extend((0..=24).rev().map(|k| { let k = k as f32 / 24.0; (from + (to - from) * k, rest + far * bent(k)) }));
        c.fill_polygon(&face, ACCENT.with_alpha(34));
    }
    c.fill_polygon(&bar(now, 3.4), STEEL);
    // The drop of solder that tunes it.
    c.fill_rect_gradient(Rect::new(to - 24.0, rest - now - 7.0, 24.0, 13.0), STEEL.shade(0.06), DARK, 6.0);
    block(c, Rect::new(r.x + 18.0, rest - 34.0, 40.0, 62.0));
}

fn string(c: &mut Canvas, r: Rect, heard: [f32; 2], runs: Option<&[f32; TURN]>, turn: f32, mute: f32) {
    let (rest, from, to) = (r.y + r.h * 0.54, r.x + 104.0, r.right() - 44.0);
    // The pickups under the string, lit when they are heard; the one that is turned over, at its foot.
    for (place, gives) in [0.27f32, 0.12].into_iter().zip(heard) {
        let body = Rect::new(to - (to - from) * place - 19.0, rest + 22.0, 38.0, 40.0);
        c.fill_rect_gradient(body, BLOCK.shade(0.12), BLOCK.shade(-0.06), 5.0);
        c.stroke_rrect(body.inset(0.5), 4.5, 1.0, EDGE.shade(0.08));
        let y = if gives < 0.0 { body.bottom() - 11.0 } else { body.y + 5.0 };
        if gives != 0.0 { c.fill_rrect(Rect::new(body.x + 2.0, y - 3.0, body.w - 4.0, 12.0), 5.0, ACCENT.with_alpha(50)); }
        c.fill_rrect(Rect::new(body.x + 5.0, y, body.w - 10.0, 6.0), 3.0, if gives == 0.0 { DARK.shade(-0.24) } else { ACCENT });
    }
    // The yarn at one end, the bridge at the other.
    let yarn = Rect::new(r.x + 18.0, rest - 12.0, 64.0, 24.0);
    c.fill_rrect(yarn, 6.0, Color::rgb(0x6f3d3a));
    for k in 0..8 { let x = yarn.x + 7.0 + 7.0 * k as f32; c.line(x - 2.5, yarn.bottom() - 2.0, x + 2.5, yarn.y + 2.0, 3.0, Color::rgb(0x93584f)); }
    c.fill_polygon(&[(to, rest - 1.0), (to + 12.0, rest + 62.0), (to - 12.0, rest + 62.0)], DARK.shade(-0.06));
    // The tip that struck it and holds its end.
    c.fill_rect_gradient(Rect::new(from - 7.0, rest + 8.0, 14.0, 54.0), Color::rgb(0x8d7257), Color::rgb(0x5b4a3b), 3.0);
    c.fill_rrect(Rect::new(from - 8.0, rest + 1.0, 16.0, 10.0), 4.0, Color::rgb(0xcfc6b8));
    c.line(yarn.right(), rest, from, rest, 2.4, STEEL.shade(-0.1));
    c.line(to, rest, r.right(), rest, 2.4, STEEL.shade(-0.1));
    let at = |at: f32, turn: f32| {
        let Some(runs) = runs else { return 0.0 };
        let read = |place: f32| {
            let k = place.rem_euclid(1.0) * TURN as f32;
            let (a, b) = (runs[k as usize % TURN], runs[(k as usize + 1) % TURN]);
            a + (b - a) * k.fract()
        };
        // Out along the string, and back turned over.
        let most = runs.iter().fold(1e-9f32, |m, v| m.max(v.abs()));
        (read(at / 2.0 - turn) - read(1.0 - at / 2.0 - turn)) / most * 30.0 * (most / 0.4).min(1.0).powf(0.35)
    };
    let line = |turn: f32| (0..=120).map(|k| { let k = k as f32 / 120.0; (from + (to - from) * k, rest - at(k, turn)) }).collect::<Vec<_>>();
    if runs.is_some() { for (ago, light) in [(0.10, 26), (0.05, 60)] { c.rounded_polyline(&line(turn - ago), 2.0, ACCENT.with_alpha(light)); } }
    c.rounded_polyline(&line(turn), 2.4, STEEL);
    // Foam comes down on it before the bridge.
    if mute > 0.0 { c.fill_rect_gradient(Rect::new(to - 36.0, rest - 25.0 - 9.0 * (1.0 - mute), 28.0, 24.0), Color::rgb(0x707884), Color::rgb(0x4d535e), 6.0); }
}
