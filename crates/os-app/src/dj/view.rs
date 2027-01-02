// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! What a DJ sees: both songs running to the same line, the two records with what belongs to each, the mixer between them, and
//! the shelf. The first record is blue and the second orange, wherever they are.

use os_ui::tabler::{self, TablerIcon};
use os_ui::{Color, Font, Rect};

use super::{carried, console::Lesson, shown_as, tr, Act, Dj, Page, Record, Tap, EFFECTS, KEYS, PAGES, PARTS, TURNS};
use crate::app::{Action, State, Ui};
use crate::views::{glyphs, FrameInfo};

const WHITE: Color = Color::rgb(0xffffff);
const INKS: [Color; 2] = [Color::rgb(0x45c8ff), Color::rgb(0xff9a3d)];
const MINT: Color = Color::rgb(0x6fe3a5);
const DARK: Color = Color::rgb(0x0b0c0f);
/// How high a song is on the shelf.
pub(super) const ROW: f32 = 32.0;

fn act(what: Act) -> Action { Action::Dj(what) }
fn font(px: f32) -> Font { Font::new(px.round().max(9.0) as u16) }
fn clock(seconds: f64) -> String { let s = seconds.max(0.0).round() as u64; format!("{}:{:02}", s / 60, s % 60) }

/// A button with words: lit in its colour while it is on.
fn pill(ui: &mut Ui, r: Rect, what: Act, words: &str, on: bool, ink: Color, hint: &str) {
    let hot = ui.hit(r, act(what), hint.to_owned());
    ui.c.fill_rrect(r, 0.5 * r.h, if on { ink.with_alpha(if hot { 255 } else { 232 }) } else { WHITE.with_alpha(if hot { 40 } else { 18 }) });
    let size = (0.46 * r.h).clamp(11.0, 15.0);
    let f = ui.c.fit_font(font(size).bold(), words, r.w - 12.0);
    ui.c.text_center(f, r, if on { Color::rgb(0x0e1014) } else { WHITE.with_alpha(215) }, words);
}

fn round(ui: &mut Ui, r: Rect, what: Act, icon: &TablerIcon, on: bool, ink: Color, hint: &str) {
    let hot = ui.hit(r, act(what), hint.to_owned());
    let (x, y, d) = (r.cx(), r.cy(), 0.5 * r.w);
    ui.c.fill_circle(x, y, d, if on { ink.with_alpha(if hot { 255 } else { 235 }) } else { WHITE.with_alpha(if hot { 44 } else { 22 }) });
    glyphs::draw(ui, icon, r, 0.46 * r.w, if on { Color::rgb(0x0e1014) } else { WHITE.with_alpha(225) });
}

fn ear(ui: &mut Ui, r: Rect, what: Act, on: bool, ink: Color, hint: &str) {
    let hot = ui.hit(r, act(what), hint.to_owned());
    ui.c.fill_circle(r.cx(), r.cy(), 0.5 * r.w, if on { ink.with_alpha(if hot { 255 } else { 235 }) } else { WHITE.with_alpha(if hot { 44 } else { 22 }) });
    crate::views::mixer::studio::headphones_at(ui, r, r.w / 23.0, if on { Color::rgb(0x0e1014) } else { WHITE.with_alpha(225) });
}

/// A knob whose middle is nothing. `dead`: what it turns is not heard at all.
fn knob(ui: &mut Ui, x: f32, y: f32, d: f32, v: f32, what: Act, ink: Color, dead: bool, hint: &str) {
    let r = Rect::new(x - 0.5 * d, y - 0.5 * d, d, d);
    let hot = ui.hit(r.outset(3.0), act(what), hint.to_owned());
    let (top, half) = (-std::f32::consts::FRAC_PI_2, 0.5 * d - 2.0);
    let sweep = 2.35 * v;
    ui.c.arc(x, y, half, top - 2.35, 4.7, 2.6, WHITE.with_alpha(26));
    if !dead && v != 0.0 { ui.c.arc(x, y, half, top + sweep.min(0.0), sweep.abs(), 2.6, ink); }
    ui.c.fill_circle(x, y + 1.0, half - 4.0, Color::rgb(0).with_alpha(110));
    ui.c.fill_circle(x, y, half - 4.5, Color::rgb(if dead { 0x3a2020 } else if hot { 0x3b3f48 } else { 0x2b2e35 }));
    let (sin, cos) = (top + sweep).sin_cos();
    let (a, b) = (0.34 * half, half - 7.0);
    ui.c.line(x + cos * a, y + sin * a, x + cos * b, y + sin * b, 2.0, if dead { Color::rgb(0xff6a5a) } else { WHITE.with_alpha(230) });
}

fn panel(ui: &mut Ui, r: Rect, ink: Option<Color>) {
    ui.c.fill_rect_gradient(r, Color::rgb(0x1b1d23), Color::rgb(0x131419), 14.0);
    ui.c.stroke_rrect(r, 14.0, 1.0, ink.map_or(WHITE.with_alpha(16), |i| i.with_alpha(90)));
}

pub(crate) fn paint(ui: &mut Ui, s: &State, _f: &FrameInfo) {
    let Some(dj) = s.dj.as_deref() else { return };
    let (w, h) = ui.c.size();
    let all = Rect::new(0.0, 0.0, w, h);
    ui.hit(all, Action::Swallow, "");
    ui.c.fill_rect_gradient(all, Color::rgb(0x14151a), Color::rgb(0x08090b), 0.0);
    // Everything grows and shrinks with the window.
    let k = (w / 1440.0).min(h / 900.0).clamp(0.6, 1.3);
    let edge = 20.0 * k;
    let y = if cfg!(target_os = "macos") && s.studio { 30.0 } else { 16.0 };
    let high = 34.0 * k.max(0.86);
    round(ui, Rect::new(edge, y, high, high), Act::Open, &glyphs::CLOSE, false, WHITE, tr("Close"));
    round(ui, Rect::new(edge + high + 10.0, y, high, high), Act::Letters, &tabler::KEYBOARD, dj.letters, WHITE, tr("Shows which key does what"));
    if let Some(said) = dj.said() { ui.c.text_center(font(15.0 * k), Rect::new(0.2 * w, y, 0.6 * w, high), WHITE.with_alpha(220), tr(said)); }
    let wide = 150.0 * k.max(0.86);
    let mut right = w - edge;
    if dj.something() {
        let words = if dj.keeping().is_some() { "Stop" } else { "Keep the set" };
        let r = Rect::new(right - wide, y, wide, high);
        right = r.x - 10.0;
        pill(ui, r, Act::Keep, tr(words), true, WHITE, tr("Everything you played goes into the Playlist, each record where you played it"));
        if let Some(v) = dj.keeping() { ui.c.fill_rrect(Rect::new(r.x + 14.0, r.bottom() + 5.0, (r.w - 28.0) * v.clamp(0.02, 1.0), 3.0), 1.5, WHITE); }
    }
    // The console that plays it, or one that nobody knows yet.
    let (console, what) = match &dj.console { Some(c) => (c.map.name.as_str(), Act::Console), None => (tr("Set up your console"), Act::Lesson) };
    if dj.lesson.is_none() && (dj.console.is_some() || !dj.ports.is_empty()) {
        let f = font(13.5);
        let words = ui.c.text_width(f, console).min(240.0);
        let long = words + if dj.console.is_some() { 46.0 } else { 32.0 };
        let r = Rect::new(right - long, y, long, high);
        let hot = ui.hit(r, act(what), if dj.console.is_some() { "" } else { tr("Any MIDI console: touch each control once as it lights up here") });
        ui.c.fill_rrect(r, 0.5 * high, WHITE.with_alpha(if hot { 36 } else { 14 }));
        if dj.console.is_some() { ui.c.fill_circle(r.x + 18.0, r.cy(), 4.0, MINT); }
        ui.c.text_clip(f, r.right() - 16.0 - words, r.cy() - 8.5, 240.0, WHITE.with_alpha(210), console);
    }
    // Both songs run to the line in the middle.
    let lane = (76.0 * k).max(44.0);
    let waves = Rect::new(edge, y + high + 14.0 * k, w - 2.0 * edge, 2.0 * lane + 2.0);
    dj.wide.set(110.0 * k);
    for d in 0..2 { wave(ui, dj, d, Rect::new(waves.x, waves.y + d as f32 * (lane + 2.0), waves.w, lane)); }
    ui.c.fill_rect(Rect::new(waves.cx() - 1.0, waves.y - 5.0, 2.0, waves.h + 10.0), WHITE.with_alpha(235));
    // The records with the mixer between them.
    let (top, tall) = (waves.bottom() + 14.0 * k, 306.0 * k);
    let middle = 312.0 * k;
    let side = 0.5 * (w - middle) - edge - 12.0 * k;
    let at = [Rect::new(edge, top, side, tall), Rect::new(w - edge - side, top, side, tall)];
    dj.decks.set(at);
    let held = carried(dj).is_some();
    for d in 0..2 { deck(ui, dj, d, at[d], k, held); }
    mixer(ui, dj, Rect::new(0.5 * (w - middle), top, middle, tall), k);
    shelf(ui, dj, Rect::new(edge, top + tall + 12.0 * k, w - 2.0 * edge, h - top - tall - 12.0 * k - 12.0), k);
    if let Some(song) = carried(dj) {
        let (x, y) = ui.mouse;
        let f = font(14.0).bold();
        let long = ui.c.text_width(f, &song.name).min(320.0) + 28.0;
        let r = Rect::new(x + 10.0, y + 8.0, long, 32.0);
        ui.c.fill_rrect(r, 16.0, WHITE.with_alpha(236));
        ui.c.text_clip(f, r.x + 14.0, r.y + 8.0, r.w - 28.0, Color::rgb(0x0e1014), &song.name);
    }
    if dj.letters && dj.lesson.is_none() { letters(ui, k); }
    if let Some(lesson) = &dj.lesson { teach(ui, lesson, w, h, k); }
}

/// The keys of the keyboard, each in the corner of what it does.
fn letters(ui: &mut Ui, k: f32) {
    let size = (17.0 * k).max(14.0);
    let mut put = |ui: &mut Ui, at: (f32, f32), words: &str| {
        let wide = (ui.c.text_width(font(0.66 * size).bold(), words) + 8.0).max(size);
        let r = Rect::new(at.0 - 3.0, at.1 - 3.0, wide, size);
        ui.c.fill_rrect(Rect::new(r.x, r.y + 1.0, r.w, r.h), 4.0, Color::rgb(0).with_alpha(150));
        ui.c.fill_rrect(r, 4.0, WHITE.with_alpha(245));
        ui.c.text_center(font(0.66 * size).bold(), r, Color::rgb(0x0e1014), words);
    };
    for (d, side) in KEYS.iter().enumerate() {
        let corner = |ui: &Ui, what: Act| ui.place_of(&act(what)).map(|r| (r.x, r.y));
        for (key, what) in side {
            let (at, words) = match what {
                Tap::Is(what) => (corner(ui, *what), key.to_uppercase()),
                Tap::Page => (corner(ui, Act::Page(d, Page::Marks)).map(|(x, y)| (x, y + 2.0)), key.to_uppercase()),
                Tap::Loop => (corner(ui, Act::Page(d, Page::Turns)).map(|(x, y)| (x, y + 2.0)), key.to_uppercase()),
                Tap::Lean(by) => (ui.place_of(&act(Act::Dish(d))).map(|r| (if *by < 0.0 { r.x } else { r.right() - size }, r.y)), key.to_uppercase()),
            };
            if let Some(at) = at { put(ui, at, &words); }
        }
    }
    for (what, words) in [(Act::Blend, "Enter"), (Act::Cross, "← →"), (Act::Row(0), "↑ ↓")] { if let Some(r) = ui.place_of(&act(what)) { put(ui, (r.x, r.y), words); } }
}

/// A console is set up: everything steps back but the control that is to be touched on it.
fn teach(ui: &mut Ui, lesson: &Lesson, w: f32, h: f32, k: f32) {
    let Some(job) = lesson.asks() else { return };
    let what = act(shown_as(job));
    let at = ui.place_of(&what).map(|r| r.outset(9.0));
    let dark = Color::rgb(0).with_alpha(168);
    if let Some(r) = at {
        for q in [Rect::new(0.0, 0.0, w, r.y), Rect::new(0.0, r.bottom(), w, h - r.bottom()), Rect::new(0.0, r.y, r.x, r.h), Rect::new(r.right(), r.y, w - r.right(), r.h)] { ui.c.fill_rect(q, dark); }
        let beat = (lesson.begun.elapsed().as_secs_f32() * 3.2).sin() * 0.5 + 0.5;
        ui.c.stroke_rrect(r.outset(3.0 * beat), 14.0, 3.0, MINT.with_alpha((150.0 + 105.0 * beat) as u8));
    } else { ui.c.fill_rect(Rect::new(0.0, 0.0, w, h), dark); }
    ui.hit(Rect::new(0.0, 0.0, w, h), Action::Swallow, "");
    let (wide, high) = ((560.0 * k).max(420.0), 112.0);
    let r = Rect::new(0.5 * (w - wide), h - high - 26.0, wide, high);
    ui.c.fill_rrect(r, 18.0, Color::rgb(0x23262d));
    ui.c.stroke_rrect(r, 18.0, 1.0, WHITE.with_alpha(40));
    let words = if job.rolls() { "Turn this wheel on your console" } else if job.slides() { "Move this on your console, from one end to the other" } else { "Press this on your console" };
    let f = ui.c.fit_font(font(18.0).bold(), tr(words), r.w - 40.0);
    ui.c.text_center(f, Rect::new(r.x, r.y + 14.0, r.w, 28.0), WHITE, tr(words));
    pill(ui, Rect::new(r.cx() - 134.0, r.y + 54.0, 128.0, 34.0), Act::Skip, tr("It has none"), false, WHITE, "");
    pill(ui, Rect::new(r.cx() + 6.0, r.y + 54.0, 128.0, 34.0), Act::Done, tr("Done"), true, WHITE, "");
    ui.c.fill_rrect(Rect::new(r.x + 20.0, r.bottom() - 11.0, (r.w - 40.0) * lesson.done().max(0.02), 3.0), 1.5, MINT);
}

/// A song as it runs by: its lows in the record's own colour, what is above them lighter, its bars, loop and marks.
fn wave(ui: &mut Ui, dj: &Dj, d: usize, r: Rect) {
    ui.c.fill_rrect(r, 6.0, DARK);
    let ink = INKS[d];
    let Some(rec) = &dj.sides[d].record else { return };
    ui.hit(r, act(Act::Wave(d)), "");
    let (told, at, wide) = (dj.told(d), dj.needle(d), f64::from(dj.wide.get()));
    // Two songs of different tempo are as wide as they sound, so their beats stand under each other.
    let speed = if told.bpm > 0.0 { told.bpm / rec.song.bpm.max(1.0) } else { 1.0 };
    let wide = wide / speed;
    let x = |seconds: f64| r.cx() + ((seconds - at) * wide) as f32;
    ui.c.push_clip(r);
    if told.turning {
        let (a, b) = (x(told.turn.0), x(told.turn.1));
        ui.c.fill_rect(Rect::new(a, r.y, b - a, r.h), ink.with_alpha(46));
    }
    let (from, to) = (at - f64::from(r.w) * 0.5 / wide, at + f64::from(r.w) * 0.5 / wide);
    let beat = 60.0 / rec.song.bpm.max(1.0);
    let mut b = ((from.max(0.0) - rec.song.first) / beat).ceil() as i64;
    while rec.song.first + b as f64 * beat <= to.min(rec.song.seconds) {
        let (px, one) = (x(rec.song.first + b as f64 * beat), b.rem_euclid(4) == 0);
        ui.c.fill_rect(Rect::new(px, r.y, 1.0, r.h), WHITE.with_alpha(if one { 92 } else { 30 }));
        b += 1;
    }
    let per = rec.look.columns_per_second;
    let step = 1.0 / ui.c.scale().max(1.0);
    let many = (r.w / step) as usize;
    let (mid, half) = (r.cy(), 0.47 * r.h);
    let bands = [(0usize, ink.mix(Color::rgb(0), 0.28), 1.0f32), (1, ink.mix(WHITE, 0.22), 0.78), (2, ink.mix(WHITE, 0.78), 0.52)];
    let gone = |px: f32| px < r.cx();
    for (band, color, tall) in bands {
        let heights = rec.look.band(band);
        let bar = |n: usize| {
            let px = r.x + n as f32 * step;
            let sec = at + f64::from(px - r.cx()) / wide;
            if sec < 0.0 { return None; }
            let (a, z) = ((sec * per) as usize, ((sec + f64::from(step) / wide) * per) as usize);
            let v = heights.get(a..(z + 1).min(heights.len()))?.iter().fold(0.0f32, |m, v| m.max(*v)).min(1.0);
            let up = half * tall * v.powf(0.85);
            (up > 0.4).then(|| (Rect::new(px, mid - up, step, 2.0 * up), if gone(px) { color.with_alpha(150) } else { color }))
        };
        ui.c.fill_rect_runs((0..many).filter_map(bar));
    }
    for (n, m) in told.marks.iter().enumerate() {
        if let Some(m) = m { flag(ui, x(*m), r.y, r.h, &(n + 1).to_string(), ink); }
    }
    let cue = x(told.cue);
    ui.c.fill_polygon(&[(cue - 6.0, r.bottom()), (cue + 6.0, r.bottom()), (cue, r.bottom() - 8.0)], WHITE);
    ui.c.pop_clip();
}

fn flag(ui: &mut Ui, x: f32, y: f32, h: f32, words: &str, ink: Color) {
    ui.c.fill_rect(Rect::new(x, y, 1.5, h), ink);
    let r = Rect::new(x, y, 15.0, 14.0);
    ui.c.fill_rrect(r, 3.0, ink);
    ui.c.text_center(font(10.0).bold(), r, Color::rgb(0x0e1014), words);
}

/// The whole song, small: where one is, and where its marks are.
fn whole(ui: &mut Ui, dj: &Dj, d: usize, rec: &Record, r: Rect) {
    ui.hit(r, act(Act::Whole(d)), tr("Go to another place of the song"));
    let (ink, part) = (INKS[d], (dj.needle(d) / rec.song.seconds.max(0.1)).clamp(0.0, 1.0) as f32);
    let many = rec.song.look.len().max(1);
    let each = r.w / many as f32;
    let look = &rec.song.look;
    ui.c.fill_rect_runs(look.iter().enumerate().map(|(n, v)| {
        let up = (f32::from(*v) / 255.0 * 1.5).min(1.0) * 0.5 * r.h;
        (Rect::new(r.x + n as f32 * each, r.cy() - up.max(0.6), (each - 1.0).max(0.8), 2.0 * up.max(0.6)), if (n as f32 + 0.5) / (many as f32) < part { WHITE.with_alpha(60) } else { ink.with_alpha(190) })
    }));
    for m in dj.told(d).marks.iter().flatten() { ui.c.fill_rect(Rect::new(r.x + r.w * (m / rec.song.seconds.max(0.1)) as f32, r.y - 2.0, 2.0, r.h + 4.0), WHITE.with_alpha(210)); }
    ui.c.fill_rect(Rect::new(r.x + r.w * part - 1.0, r.y - 2.0, 2.0, r.h + 4.0), WHITE);
}

fn deck(ui: &mut Ui, dj: &Dj, d: usize, r: Rect, k: f32, held: bool) {
    let (side, told, ink) = (&dj.sides[d], dj.told(d), INKS[d]);
    let over = held && r.contains(ui.mouse.0, ui.mouse.1);
    panel(ui, r, (told.playing || over).then_some(ink));
    let pad = 16.0 * k;
    let rec = side.record.as_ref();
    let (x, right) = (r.x + pad, r.right() - pad);
    // The song: its name, how fast it goes now, its key, and what is left of it.
    let number = 108.0 * k;
    let name = match rec { _ if side.coming() => tr("Bringing the record…"), Some(rec) => rec.song.name.as_str(), None => tr("Drag a song here") };
    ui.c.text_clip(font(17.0 * k).bold(), x, r.y + 12.0 * k, right - x - number, WHITE.with_alpha(if rec.is_some() { 255 } else { 150 }), name);
    let own = rec.map_or(0.0, |r| r.song.bpm);
    let bpm = if told.bpm > 0.0 { told.bpm } else { own };
    let strip = Rect::new(x, r.y + 42.0 * k, right - x - number, 26.0 * k);
    if let Some(rec) = rec {
        let tempo = Rect::new(right - number + 6.0, r.y + 8.0 * k, number - 6.0, 30.0 * k);
        if ui.hit(tempo, act(Act::Tempo(d)), tr("Put its beats right")) { ui.c.fill_rrect(tempo, 8.0, WHITE.with_alpha(18)); }
        ui.c.text_right(font(23.0 * k).bold(), right - 2.0, r.y + 9.0 * k, ink, &format!("{bpm:.1}"));
        whole(ui, dj, d, rec, strip);
        let left = format!("-{}", clock(rec.song.seconds - dj.needle(d)));
        ui.c.text_right(font(14.0 * k), right - 2.0, r.y + 46.0 * k, WHITE.with_alpha(190), &left);
        if let Some(key) = rec.song.key() { ui.c.text(font(14.0 * k), right - number + 12.0, r.y + 46.0 * k, WHITE.with_alpha(190), &key.wheel()); }
    } else { ui.c.fill_rect(Rect::new(strip.x, strip.cy() - 0.5, strip.w, 1.0), WHITE.with_alpha(30)); }
    // The record itself, and what starts it.
    let top = r.y + 82.0 * k;
    let size = 148.0 * k;
    let (cx, cy) = (x + 0.5 * size, top + 0.5 * size);
    ui.hit(Rect::new(cx - 0.5 * size, cy - 0.5 * size, size, size), act(Act::Dish(d)), "");
    disc(ui, d, rec.is_none(), dj.needle(d), cx, cy, 0.5 * size, ink, rec.map_or(0.0, |r| (dj.needle(d) / r.song.seconds.max(0.1)) as f32));
    let (big, small) = (54.0 * k, 42.0 * k);
    let foot = r.bottom() - 12.0 * k - big;
    let py = foot + 0.5 * (big - small);
    round(ui, Rect::new(cx - 0.5 * big - 12.0 * k - small, py, small, small), Act::Cue(d), &glyphs::TO_START, false, ink, tr("Back to its beginning. While it stands still, this sets the place"));
    round(ui, Rect::new(cx - 0.5 * big, foot, big, big), Act::Play(d), if told.playing { &glyphs::PAUSE } else { &glyphs::PLAY }, true, ink, tr(if told.playing { "Pause" } else { "Play" }));
    ear(ui, Rect::new(cx + 0.5 * big + 12.0 * k, py, small, small), Act::Ear(d), side.ear, ink, tr("Hear it in the headphones first"));
    // What one plays it with.
    let rail = 30.0 * k;
    let (px, pw) = (x + size + 22.0 * k, right - rail - 14.0 * k - x - size - 22.0 * k);
    let gap = 7.0 * k;
    let tab = (pw - 3.0 * gap) / 4.0;
    for (n, (page, words)) in PAGES.into_iter().enumerate() {
        let q = Rect::new(px + n as f32 * (tab + gap), top, tab, 24.0 * k);
        let (on, hot) = (side.page == page, ui.hit(q, act(Act::Page(d, page)), ""));
        ui.c.text_center(font(13.0 * k).bold(), q, WHITE.with_alpha(if on { 240 } else if hot { 190 } else { 110 }), tr(words));
        if on { ui.c.fill_rrect(Rect::new(q.cx() - 11.0 * k, q.bottom() - 2.0, 22.0 * k, 2.5), 1.2, ink); }
    }
    let field = Rect::new(px, top + 32.0 * k, pw, 116.0 * k);
    pads(ui, dj, d, rec, field, gap, k);
    let low = Rect::new(px, foot + 0.5 * (big - 32.0 * k), 0.5 * (pw - gap), 32.0 * k);
    pill(ui, low, Act::Sync(d), tr("Sync"), side.sync, ink, tr("It starts in time with the other record, at the same tempo"));
    pill(ui, Rect::new(low.right() + gap, low.y, low.w, low.h), Act::Lock(d), tr("Keep the key"), side.lock, ink, tr("Its tempo changes and its key does not"));
    // How much faster or slower.
    let pitch = Rect::new(right - rail, top, rail, r.bottom() - 16.0 * k - top);
    ui.hit(pitch, act(Act::Pitch(d)), tr("Its tempo. Twice to put it back"));
    ui.c.fill_rrect(Rect::new(pitch.cx() - 2.0, pitch.y, 4.0, pitch.h), 2.0, WHITE.with_alpha(24));
    ui.c.fill_rect(Rect::new(pitch.x + 4.0, pitch.cy() - 0.5, pitch.w - 8.0, 1.0), WHITE.with_alpha(70));
    let is = if own > 0.0 { ((bpm / own - 1.0) * 100.0) as f32 } else { 0.0 };
    let most = (side.range.percent() as f32).max(if is.abs() > 16.0 { 50.0 } else if is.abs() > 8.0 { 16.0 } else { 8.0 });
    let py = pitch.cy() + 0.5 * (pitch.h - 22.0 * k) * (is / most).clamp(-1.0, 1.0);
    let cap = Rect::new(pitch.x, py - 10.0 * k, pitch.w, 20.0 * k);
    ui.c.fill_rrect(cap, 5.0, Color::rgb(0x3a3e47));
    ui.c.fill_rect(Rect::new(cap.x + 4.0, cap.cy() - 1.0, cap.w - 8.0, 2.0), if is.abs() > 0.05 { ink } else { WHITE.with_alpha(210) });
}

/// A record: black with a sheen that stands still, a label in its colour, and the line on it that goes round.
/// The vinyl of a deck as it was photographed from above, `n` device pixels wide: black while nothing lies there, else in its
/// own colour. The light on it stays where it is while the record goes round.
fn vinyl(ui: &mut Ui, which: usize, x: f32, y: f32, r: f32, light: f32) {
    const PHOTOS: [&[u8]; 3] = [include_bytes!("../../assets/dj/ice.jpg"), include_bytes!("../../assets/dj/amber.jpg"), include_bytes!("../../assets/dj/black.jpg")];
    type Kept = Vec<((usize, u32), tiny_skia::Pixmap)>;
    thread_local!(static KEPT: std::cell::RefCell<Kept> = const { std::cell::RefCell::new(Vec::new()) });
    let n = (2.0 * r * ui.c.scale).round().max(2.0) as u32;
    KEPT.with_borrow_mut(|kept| {
        if !kept.iter().any(|k| k.0 == (which, n)) {
            kept.retain(|k| k.0.1 == n);
            let Some(px) = os_journey::scene::cut(PHOTOS[which], n, n, 0.5) else { return };
            kept.push(((which, n), px));
        }
        if let Some((_, px)) = kept.iter().find(|k| k.0 == (which, n)) {
            let at = (((x - r) * ui.c.scale).round() as i32, ((y - r) * ui.c.scale).round() as i32);
            ui.c.add_opaque_pixmap(at, px, light);
        }
    });
}

fn disc(ui: &mut Ui, d: usize, dim: bool, at: f64, x: f32, y: f32, r: f32, ink: Color, part: f32) {
    use std::f32::consts::{PI, TAU};
    ui.c.fill_circle(x, y + 3.0, r, Color::rgb(0).with_alpha(120));
    ui.c.fill_circle(x, y, r, Color::rgb(0x08080a));
    if dim { vinyl(ui, 2, x, y, r, 0.55); } else { vinyl(ui, d, x, y, r, 0.92); }
    ui.c.arc(x, y, r - 1.5, -0.5 * PI, TAU, 2.5, WHITE.with_alpha(18));
    if part > 0.0 { ui.c.arc(x, y, r - 1.5, -0.5 * PI, TAU * part.clamp(0.0, 1.0), 2.5, ink); }
    ui.c.fill_circle(x, y, 0.425 * r, if dim { Color::rgb(0x1a1b1f) } else { ink.mix(Color::rgb(0), 0.12) });
    ui.c.stroke_circle(x, y, 0.375 * r, 1.0, Color::rgb(0).with_alpha(60));
    if !dim {
        // Thirty-three and a third turns a minute.
        let turn = (at / f64::from(super::TURN)).fract() as f32 * TAU - 0.5 * PI;
        let (sin, cos) = turn.sin_cos();
        ui.c.line(x + cos * 0.45 * r, y + sin * 0.45 * r, x + cos * 0.93 * r, y + sin * 0.93 * r, 5.0, Color::rgb(0).with_alpha(150));
        ui.c.line(x + cos * 0.45 * r, y + sin * 0.45 * r, x + cos * 0.93 * r, y + sin * 0.93 * r, 3.0, WHITE);
        ui.c.fill_circle(x + cos * 0.24 * r, y + sin * 0.24 * r, 0.045 * r, Color::rgb(0).with_alpha(150));
        ui.c.fill_circle(x - cos * 0.24 * r, y - sin * 0.24 * r, 0.02 * r, Color::rgb(0).with_alpha(120));
    }
    ui.c.fill_circle(x, y, 0.04 * r, Color::rgb(0xe8e8ea));
}

fn pads(ui: &mut Ui, dj: &Dj, d: usize, rec: Option<&Record>, r: Rect, gap: f32, k: f32) {
    let (side, told, ink) = (&dj.sides[d], dj.told(d), INKS[d]);
    if side.page == Page::Parts {
        if rec.is_none_or(|r| r.parts.is_empty()) {
            // The song is not taken apart yet.
            let q = Rect::new(r.x, r.y, r.w, r.h);
            let hot = ui.hit(q, act(Act::Pad(d, 0)), tr("The voice, the drums, the bass and the rest, each with a button of its own"));
            ui.c.fill_rrect(q, 10.0, WHITE.with_alpha(if hot { 34 } else { 16 }));
            let going = side.splitting();
            let megabytes = crate::stem_engine::to_download(&PARTS.map(|p| p.0), false);
            let words = if going.is_some() { tr("Stop").to_owned() } else if megabytes == 0 { tr("Take the song apart").to_owned() } else { format!("{} ({} MB)", tr("Take the song apart"), megabytes) };
            let f = ui.c.fit_font(font(15.0 * k).bold(), &words, q.w - 24.0);
            ui.c.text_center(f, q, WHITE.with_alpha(225), &words);
            if let Some(v) = going { ui.c.fill_rrect(Rect::new(q.x + 18.0, q.bottom() - 16.0, (q.w - 36.0) * v.clamp(0.02, 1.0), 4.0), 2.0, ink); }
            return;
        }
        let (w, h) = (0.5 * (r.w - gap), 0.5 * (r.h - gap));
        for (n, (_, words)) in PARTS.iter().enumerate() {
            let q = Rect::new(r.x + (n % 2) as f32 * (w + gap), r.y + (n / 2) as f32 * (h + gap), w, h);
            pad(ui, q, Act::Pad(d, n), tr(words), side.parts[n], ink, tr("Take it out of the song, or bring it back"), k);
        }
        return;
    }
    let (w, h) = ((r.w - 3.0 * gap) / 4.0, 0.5 * (r.h - gap));
    for n in 0..8 {
        let q = Rect::new(r.x + (n % 4) as f32 * (w + gap), r.y + (n / 4) as f32 * (h + gap), w, h);
        match (side.page, n) {
            (Page::Turns, 0..6) => {
                let words = if TURNS[n] < 1.0 { "½".to_owned() } else { format!("{}", TURNS[n]) };
                pad(ui, q, Act::Pad(d, n), &words, told.turning && (told.beats - TURNS[n]).abs() < 1e-6, ink, tr("Goes round over so many beats. Once more to go on"), k);
            }
            (Page::Turns, _) => {
                let hot = ui.hit(q, act(Act::Pad(d, n)), tr(if n == 6 { "Four beats back" } else { "Four beats on" }));
                ui.c.fill_rrect(q, 9.0, WHITE.with_alpha(if hot { 42 } else { 16 }));
                glyphs::draw(ui, if n == 6 { &glyphs::LEFT } else { &glyphs::RIGHT }, q, 20.0 * k, WHITE.with_alpha(225));
            }
            (Page::Effects, _) => {
                let on = if n < 4 { side.effects[n] } else { side.roll == Some(n) };
                let hint = match n { 0..4 => "Stays on the record until you press it again", 4 | 5 => "Hold it: the song goes on underneath", 6 => "The record runs slower and slower until it stands", _ => "The record is thrown back, and stands" };
                pad(ui, q, Act::Pad(d, n), tr(EFFECTS[n]), on, ink, tr(hint), k);
            }
            _ => match told.marks[n] {
                Some(at) => pad(ui, q, Act::Pad(d, n), &clock(at), true, ink, tr("Plays from here. The other mouse button takes it away"), k),
                None => pad(ui, q, Act::Pad(d, n), &(n + 1).to_string(), false, ink, tr("Remembers this place of the song"), k),
            },
        }
    }
}

fn pad(ui: &mut Ui, r: Rect, what: Act, words: &str, on: bool, ink: Color, hint: &str, k: f32) {
    let hot = ui.hit(r, act(what), hint.to_owned());
    ui.c.fill_rrect(r, 9.0, if on { ink.with_alpha(if hot { 255 } else { 225 }) } else { WHITE.with_alpha(if hot { 42 } else { 16 }) });
    let f = ui.c.fit_font(font(15.0 * k).bold(), words, r.w - 10.0);
    ui.c.text_center(f, r, if on { Color::rgb(0x0e1014) } else { WHITE.with_alpha(hot.then_some(220).unwrap_or(150)) }, words);
}

fn mixer(ui: &mut Ui, dj: &Dj, r: Rect, k: f32) {
    panel(ui, r, None);
    let (top, step, d) = (r.y + 32.0 * k, 43.0 * k, 36.0 * k);
    // One word for the knobs on both sides of it.
    for (n, words) in ["High", "Mid", "Low", "Filter"].into_iter().enumerate() {
        ui.c.text_center(font(12.0 * k), Rect::new(r.cx() - 40.0 * k, top + n as f32 * step - 9.0 * k, 80.0 * k, 18.0 * k), WHITE.with_alpha(135), tr(words));
    }
    for s in 0..2 {
        let (side, told, ink) = (&dj.sides[s], dj.told(s), INKS[s]);
        let way = if s == 0 { -1.0 } else { 1.0 };
        let x = r.cx() + way * 62.0 * k;
        for (n, band) in [2usize, 1, 0].into_iter().enumerate() {
            knob(ui, x, top + n as f32 * step, d, side.bands[band], Act::Band(s, band), ink, side.dead[band], tr("Twice to put it back, twice more to silence it"));
        }
        knob(ui, x, top + 3.0 * step, d, side.filter, Act::Filter(s), ink, false, tr("To the left only the lows are left, to the right only the highs"));
        // Its fader, and how loud it is beside it.
        let fader = Rect::new(r.cx() + way * 118.0 * k - 17.0 * k, r.y + 16.0 * k, 34.0 * k, 166.0 * k);
        ui.hit(fader, act(Act::Fader(s)), tr("How loud it is"));
        ui.c.fill_rrect(Rect::new(fader.cx() - 2.0, fader.y + 4.0, 4.0, fader.h - 8.0), 2.0, WHITE.with_alpha(26));
        let meter = Rect::new(fader.cx() + way * 20.0 * k - 2.0 * k, fader.y + 4.0, 4.0 * k, fader.h - 8.0);
        ui.c.fill_rrect(meter, 2.0, WHITE.with_alpha(20));
        let v = (told.level.max(1e-5).log10() * 20.0 / 48.0 + 1.0).clamp(0.0, 1.0);
        ui.c.fill_rrect(Rect::new(meter.x, meter.bottom() - meter.h * v, meter.w, meter.h * v), 2.0, if told.level > 0.99 { Color::rgb(0xff6a5a) } else { ink });
        let cap = Rect::new(fader.x, fader.y + 8.0 + (fader.h - 16.0) * (1.0 - side.fader) - 9.0 * k, fader.w, 18.0 * k);
        ui.c.fill_rrect(Rect::new(cap.x, cap.y + 2.0, cap.w, cap.h), 4.0, Color::rgb(0).with_alpha(120));
        ui.c.fill_rrect(cap, 4.0, Color::rgb(0x434852));
        ui.c.fill_rect(Rect::new(cap.x + 4.0, cap.cy() - 1.0, cap.w - 8.0, 2.0), ink);
    }
    // One button mixes the next song in.
    let y = r.y + 200.0 * k;
    let high = 38.0 * k;
    let going = dj.blend.as_ref();
    let words = match going { Some(b) if !b.begun => format!("{}", (b.start - dj.beat(b.from)).ceil().max(1.0)), Some(_) => tr("Stop").to_owned(), None => tr("Mix").to_owned() };
    let mix = Rect::new(r.cx() - 66.0 * k, y, 132.0 * k, high);
    pill(ui, mix, Act::Blend, &words, true, if going.is_some() { MINT } else { WHITE }, tr("Mixes the other record in, in time and at the right moment"));
    if let Some(b) = going.filter(|b| b.begun) { let v = ((dj.beat(b.from) - b.start) / b.long).clamp(0.0, 1.0) as f32; ui.c.fill_rrect(Rect::new(mix.x + 16.0, mix.bottom() + 4.0, (mix.w - 32.0) * v, 3.0), 1.5, MINT); }
    let small = high - 6.0 * k;
    ear(ui, Rect::new(r.x + 16.0 * k, y + 3.0 * k, small, small), Act::Phones, false, WHITE, tr("The output of the headphones"));
    let auto = Rect::new(mix.right() + 10.0 * k, y + 3.0 * k, r.right() - 14.0 * k - mix.right() - 10.0 * k, small);
    pill(ui, auto, Act::Auto, tr("Auto"), dj.auto, MINT, tr("Goes on by itself, one song into the next"));
    // From one record to the other.
    let cross = Rect::new(r.x + 16.0 * k, r.bottom() - 46.0 * k, r.w - 32.0 * k, 34.0 * k);
    ui.hit(cross, act(Act::Cross), tr("From one record to the other"));
    let line = Rect::new(cross.x + 16.0, cross.cy() - 2.0, cross.w - 32.0, 4.0);
    ui.c.fill_rrect(line, 2.0, WHITE.with_alpha(26));
    let x = line.x + line.w * dj.cross;
    if dj.cross < 0.5 { ui.c.fill_rrect(Rect::new(x, line.y, line.cx() - x, 4.0), 2.0, INKS[0]); } else { ui.c.fill_rrect(Rect::new(line.cx(), line.y, x - line.cx(), 4.0), 2.0, INKS[1]); }
    ui.c.fill_rect(Rect::new(line.cx() - 0.5, cross.y + 5.0, 1.0, cross.h - 10.0), WHITE.with_alpha(60));
    let cap = Rect::new(x - 11.0 * k, cross.y, 22.0 * k, cross.h);
    ui.c.fill_rrect(Rect::new(cap.x, cap.y + 2.0, cap.w, cap.h), 5.0, Color::rgb(0).with_alpha(130));
    ui.c.fill_rrect(cap, 5.0, Color::rgb(0x4a4f5a));
    ui.c.fill_rect(Rect::new(cap.cx() - 1.0, cap.y + 5.0, 2.0, cap.h - 10.0), WHITE);
}

fn shelf(ui: &mut Ui, dj: &Dj, r: Rect, k: f32) {
    if r.h < 70.0 { dj.list.set(Rect::default()); return; }
    panel(ui, r, None);
    let high = 30.0 * k.max(0.86);
    let (x, y) = (r.x + 14.0 * k, r.y + 10.0 * k);
    let find = Rect::new(x, y, (0.26 * r.w).clamp(170.0, 340.0), high);
    let hot = ui.hit(find, act(Act::Find), tr("Search"));
    ui.c.fill_rrect(find, 0.5 * high, WHITE.with_alpha(if dj.typing { 34 } else if hot { 26 } else { 14 }));
    glyphs::draw(ui, &glyphs::SEARCH, Rect::new(find.x + 8.0, find.y, high - 8.0, high), 14.0, WHITE.with_alpha(150));
    let f = font(13.5);
    let shown = if dj.find.is_empty() && !dj.typing { tr("Search").to_owned() } else { format!("{}{}", dj.find, if dj.typing { "|" } else { "" }) };
    ui.c.text_clip(f, find.x + high + 2.0, find.y + 0.5 * high - 8.5, find.w - high - 14.0, WHITE.with_alpha(if dj.find.is_empty() && !dj.typing { 120 } else { 230 }), &shown);
    let wide = ui.c.text_width(font(13.5).bold(), tr("Add songs")) + 34.0;
    pill(ui, Rect::new(find.right() + 10.0, y, wide, high), Act::Add, tr("Add songs"), false, WHITE, tr("Songs from your disk. You can drag whole folders here too"));
    let wide = ui.c.text_width(font(13.5).bold(), tr("Goes well first")) + 34.0;
    pill(ui, Rect::new(r.right() - 14.0 * k - wide, y, wide, high), Act::Match, tr("Goes well first"), dj.matching, MINT, tr("The songs whose tempo and key suit the one that plays come first"));
    let list = Rect::new(r.x + 6.0, y + high + 8.0 * k, r.w - 12.0, r.bottom() - y - high - 14.0 * k);
    dj.list.set(list);
    let rows = dj.rows();
    if rows.is_empty() {
        let words = if dj.shelf.songs.is_empty() { "Drag your songs here" } else { "No song is called that" };
        ui.c.text_center(font(16.0), list, WHITE.with_alpha(150), tr(words));
        return;
    }
    let most = (rows.len() as f32 * ROW - list.h).max(0.0);
    let scroll = dj.scroll.get().min(most);
    dj.scroll.set(scroll);
    let first = (scroll / ROW) as usize;
    let right = list.right() - 12.0;
    ui.c.push_clip(list);
    for (n, &song) in rows.iter().enumerate().skip(first).take((list.h / ROW) as usize + 2) {
        let (s, q) = (&dj.shelf.songs[song], Rect::new(list.x, list.y + n as f32 * ROW - scroll, list.w, ROW));
        let seen = q.intersect(&list);
        let hot = ui.hit(seen, act(Act::Row(n)), "") || [0usize, 1].iter().any(|d| ui.hovers(seen, &act(Act::On(n, *d))));
        if dj.console.is_some() && n == dj.picked { ui.c.stroke_rrect(q.inset(1.5), 7.0, 1.5, WHITE.with_alpha(150)); }
        if hot { ui.c.fill_rrect(q.inset(1.0), 7.0, WHITE.with_alpha(18)); } else if n % 2 == 1 { ui.c.fill_rrect(q.inset(1.0), 7.0, WHITE.with_alpha(6)); }
        let on = (0..2).find(|d| dj.sides[*d].record.as_ref().is_some_and(|r| r.song.path == s.path));
        let cy = q.cy();
        if let Some(d) = on { ui.c.fill_circle(q.x + 12.0, cy, 4.0, INKS[d]); } else if dj.goes(song) { ui.c.stroke_circle(q.x + 12.0, cy, 4.0, 2.0, MINT); }
        let words = WHITE.with_alpha(if s.broken { 70 } else if dj.played.contains(&s.path) && on.is_none() { 120 } else { 225 });
        // What it looks like, its tempo, its key and how long it is.
        let (look, wide) = (Rect::new(right - 410.0, cy - 9.0, 180.0, 18.0), list.w > 760.0);
        ui.c.text_clip(font(14.0), q.x + 26.0, cy - 9.0, (if wide { look.x } else { right - 220.0 }) - q.x - 40.0, words, &s.name);
        if s.heard() {
            if wide {
                let each = look.w / s.look.len().max(1) as f32;
                ui.c.fill_rect_runs(s.look.iter().enumerate().map(|(n, v)| { let up = (f32::from(*v) / 255.0 * 1.5).min(1.0) * 9.0; (Rect::new(look.x + n as f32 * each, cy - up.max(0.5), each.max(0.8) * 0.72, 2.0 * up.max(0.5)), on.map_or(WHITE.with_alpha(74), |d| INKS[d].with_alpha(170))) }));
            }
            ui.c.text_right(font(14.0), right - 150.0, cy - 9.0, words, &format!("{:.1}", s.bpm));
            if let Some(key) = s.key() { ui.c.text_right(font(14.0), right - 92.0, cy - 9.0, if dj.goes(song) { MINT } else { words }, &key.wheel()); }
            if !hot { ui.c.text_right(font(14.0), right - 8.0, cy - 9.0, words, &clock(s.seconds)); }
        } else if !s.broken { ui.c.text_right(font(13.0), right - 8.0, cy - 9.0, WHITE.with_alpha(100), tr("Listening…")); }
        if hot && !s.broken {
            for d in 0..2 {
                let b = Rect::new(right - 62.0 + d as f32 * 30.0, cy - 12.0, 26.0, 24.0);
                let over = ui.hit(b.intersect(&list), act(Act::On(n, d)), if d == 0 { tr("Put it on deck 1") } else { tr("Put it on deck 2") });
                ui.c.fill_rrect(b, 6.0, INKS[d].with_alpha(if over { 255 } else { 170 }));
                ui.c.text_center(font(13.0).bold(), b, Color::rgb(0x0e1014), if d == 0 { "1" } else { "2" });
            }
        }
    }
    ui.c.pop_clip();
    if most > 0.0 {
        let h = (list.h * list.h / (rows.len() as f32 * ROW)).max(28.0);
        ui.c.fill_rrect(Rect::new(list.right() - 4.0, list.y + (list.h - h) * scroll / most, 4.0, h), 2.0, WHITE.with_alpha(50));
    }
}
