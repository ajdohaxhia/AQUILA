// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The window of the lens. On the left the pairs that get in each other's way, the worst first. Of the one that is chosen
//! the picture: who stays is blue, who makes room is orange, and where both are it is white. Below it, what can be done.

use std::cell::Cell;

use os_ui::{Color, Font, Rect};

use crate::{
    app::{Action, State, Ui},
    dialog::{DHit, Modal},
    mixer,
    prefs::language::Language,
    views::dialog,
};

use super::shown::{hertz, region, Shown, INKS};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hit {
    /// Listen to the song once more.
    Again,
    Pair(usize),
    Swap,
    Spot(usize),
    /// A press in the picture.
    Field,
    Room,
    Clash,
    /// The passage without the change, and with it.
    Mix(bool),
    Stop,
    Apply,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Phase {
    /// Every track is heard on its own.
    #[default]
    Listening,
    /// The passage is played once more with the change.
    Trying,
    Ready,
}

pub(crate) struct Form {
    pub(super) job: Option<u64>,
    /// The strips one asks about: if they clash, one begins with them.
    pub(super) wanted: Vec<u16>,
    pub(super) pairs: Vec<([u16; 2], f32)>,
    pub(super) shown: Option<Shown>,
    /// How far back the other track goes, from 0 to 1.
    pub(super) room: f32,
    pub(super) phase: Phase,
    pub(super) progress: f32,
    pub(super) status: String,
    /// What is heard just now.
    pub(super) playing: Option<Hit>,
    rail: Cell<Rect>,
    field: Cell<Rect>,
}

/// The most that is taken from a track, in dB.
pub(super) const MOST: f32 = 12.0;

impl Form {
    pub(super) fn new(wanted: Vec<u16>, job: Option<u64>) -> Self {
        Self {
            job,
            wanted,
            pairs: Vec::new(),
            shown: None,
            room: 0.5,
            phase: Phase::Listening,
            progress: 0.0,
            status: String::new(),
            playing: None,
            rail: Cell::default(),
            field: Cell::default(),
        }
    }

    pub(super) fn depth(&self) -> f32 { MOST * self.room }
    /// The room that a place on the slider stands for.
    pub(super) fn room_at(&self, x: f32) -> f32 { let r = self.rail.get(); ((x - r.x - 5.0) / (r.w - 10.0).max(1.0)).clamp(0.0, 1.0) }
    pub(super) fn field(&self) -> Rect { self.field.get() }
}

fn tr(text: &str) -> &str { Language::current().text(text) }
fn act(hit: Hit) -> Action { Action::Dlg(DHit::MixLens(hit)) }

fn button(ui: &mut Ui, rect: Rect, label: &'static str, hit: Hit, enabled: bool, primary: bool) {
    if !enabled {
        ui.c.fill_rrect(rect, 5.0, ui.t.button);
        ui.c.text_center(Font::new(13), rect, ui.t.text_dim, tr(label));
        return;
    }
    let down = ui.down(rect, &act(hit));
    let hover = ui.hit(rect, act(hit), "");
    dialog::button(ui, rect, label, primary, hover, down, false);
}

/// A dot in the colour of a track, and its name.
fn named(ui: &mut Ui, x: f32, y: f32, most: f32, ink: Color, name: &str, bold: bool) {
    ui.c.fill_circle(x + 4.0, y + 8.0, 4.0, ink);
    let font = if bold { Font::new(14).bold() } else { Font::new(13) };
    ui.c.text_clip(font, x + 14.0, y, most - 14.0, ui.t.text, name);
}

const WHITE: Color = Color::rgb(0xffffff);
const WIDE: f32 = 760.0;
const HIGH: f32 = 436.0;
const LIST: f32 = 196.0;

pub(crate) fn paint(ui: &mut Ui, state: &State, modal: &Modal, form: &Form) {
    let r = dialog::place(state, modal, (state.screen.0 - 24.0).clamp(560.0, WIDE), HIGH);
    dialog::frame(ui, r, "Mix Lens");
    let (x, top, right) = (r.x + 16.0, r.y + 42.0, r.right() - 16.0);
    let field = Rect::new(x + LIST + 16.0, top, right - x - LIST - 16.0, 208.0);
    form.field.set(field);
    let Some(shown) = &form.shown else {
        let middle = r.y + 0.5 * r.h;
        let words = if form.phase == Phase::Listening && form.status.is_empty() { "Listening to every track on its own…" } else if form.status.is_empty() { "Nothing gets in the way here. Every track has its own place." } else { &form.status };
        ui.c.text_center(Font::new(16), Rect::new(x, middle - 30.0, right - x, 24.0), ui.t.text, tr(words));
        if form.phase == Phase::Listening && form.status.is_empty() {
            let bar = Rect::new(r.x + 0.25 * r.w, middle + 8.0, 0.5 * r.w, 4.0);
            ui.c.fill_rrect(bar, 2.0, ui.t.button);
            ui.c.fill_rrect(Rect::new(bar.x, bar.y, bar.w * form.progress.clamp(0.0, 1.0), bar.h), 2.0, INKS[0]);
        } else {
            button(ui, Rect::new(r.cx() - 70.0, middle + 10.0, 140.0, 28.0), "Listen again", Hit::Again, true, false);
        }
        return;
    };
    // The pairs, each with how much of the quieter one is covered.
    for (k, (ids, much)) in form.pairs.iter().enumerate() {
        let q = Rect::new(x, top + k as f32 * 50.0, LIST, 46.0);
        let on = k == shown.pair;
        let over = ui.hit(q, act(Hit::Pair(k)), "");
        ui.c.fill_rrect(q, 7.0, if on { INKS[0].with_alpha(44) } else { WHITE.with_alpha(if over { 20 } else { 10 }) });
        if on { ui.c.stroke_rrect(q.inset(0.5), 6.5, 1.0, INKS[0].with_alpha(150)); }
        let ids = if on { shown.ids } else { *ids };
        for (i, id) in ids.into_iter().enumerate() { named(ui, q.x + 10.0, q.y + 4.0 + 18.0 * i as f32, q.w - 46.0, INKS[i], &mixer::name(state, id), false); }
        // As high as it is bad.
        let bar = Rect::new(q.right() - 18.0, q.y + 8.0, 6.0, q.h - 16.0);
        ui.c.fill_rrect(bar, 3.0, WHITE.with_alpha(22));
        let tall = bar.h * much.sqrt().clamp(0.08, 1.0);
        ui.c.fill_rrect(Rect::new(bar.x, bar.bottom() - tall, bar.w, tall), 3.0, if *much > 0.3 { Color::rgb(0xff5d4f) } else { Color::rgb(0xffc04d) });
    }
    // The picture, and where the chosen problem is in it.
    ui.hit(field, act(Hit::Field), "");
    let (w, h) = Shown::size();
    ui.c.image_rgba(field, w, h, &shown.rgba);
    ui.c.push_clip(field);
    for (hz, name) in [(60.0, "60"), (250.0, "250"), (1_000.0, "1k"), (4_000.0, "4k"), (12_000.0, "12k")] {
        let y = Shown::y(field, hz);
        ui.c.line(field.x, y, field.right(), y, 1.0, WHITE.with_alpha(16));
        ui.c.text(Font::new(10), field.x + 4.0, y - 13.0, WHITE.with_alpha(90), name);
    }
    for k in 0..shown.spots.len() {
        let on = k == shown.spot;
        for q in shown.places(field, k) {
            if on { ui.c.fill_rrect(q, 4.0, WHITE.with_alpha(26)); }
            ui.c.stroke_rrect(q, 4.0, if on { 1.6 } else { 1.0 }, WHITE.with_alpha(if on { 235 } else { 70 }));
        }
    }
    ui.c.pop_clip();
    ui.c.stroke_rrect(field.inset(0.5), 3.0, 1.0, WHITE.with_alpha(26));
    // What clashes, in a word and in Hz, each to be heard.
    let (mut chip, y) = (field.x, field.bottom() + 8.0);
    for (k, s) in shown.spots.iter().enumerate() {
        let words = format!("{} · {}", tr(region(s.center_hz())), hertz(s.center_hz()));
        let wide = ui.c.text_width(Font::new(13), &words) + 22.0;
        if chip + wide > right { break; }
        let q = Rect::new(chip, y, wide, 25.0);
        let on = k == shown.spot;
        let over = ui.hit(q, act(Hit::Spot(k)), "");
        ui.c.fill_rrect(q, 12.5, if on { WHITE.with_alpha(225) } else { WHITE.with_alpha(if over { 40 } else { 18 }) });
        ui.c.text_center(Font::new(13), q, if on { Color::rgb(0x101216) } else { ui.t.text }, &words);
        chip += wide + 6.0;
    }
    // Who stays, who makes room, and how much.
    let y = y + 42.0;
    let half = 0.5 * (field.w - 40.0);
    for (i, id) in shown.ids.into_iter().enumerate() {
        let left = field.x + i as f32 * (half + 40.0);
        named(ui, left, y, half, INKS[i], &mixer::name(state, id), true);
        ui.c.text_clip(Font::new(12), left + 14.0, y + 18.0, half - 14.0, ui.t.text_dim, tr(if i == 0 { "stays" } else { "makes room" }));
    }
    let swap = Rect::new(field.x + half - 2.0, y + 2.0, 30.0, 26.0);
    let over = ui.hit(swap, act(Hit::Swap), tr("The other way round").to_owned());
    ui.c.fill_rrect(swap, 6.0, WHITE.with_alpha(if over { 44 } else { 18 }));
    for (dy, way) in [(-4.0f32, 1.0f32), (4.0, -1.0)] {
        let (cx, cy) = (swap.cx(), swap.cy() + dy);
        ui.c.line(cx - 7.0, cy, cx + 7.0, cy, 1.5, ui.t.text);
        ui.c.polyline(&[(cx + way * 3.5, cy - 3.0), (cx + way * 7.0, cy), (cx + way * 3.5, cy + 3.0)], 1.5, ui.t.text);
    }
    let rail = Rect::new(field.x + half + 54.0, y + 38.0, half - 76.0, 18.0);
    form.rail.set(rail);
    crate::views::pane::slider(ui, rail, form.room, act(Hit::Room), "");
    ui.c.text_right(Font::new(13), right, y + 38.0, ui.t.text, &format!("{:.0} dB", form.depth()));
    // To hear it, and to keep it.
    let (y, quiet) = (r.bottom() - 42.0, form.phase != Phase::Trying);
    let mut at = field.x;
    for (label, hit, wide) in [("Hear the clash", Hit::Clash, 126.0), ("Before", Hit::Mix(false), 78.0), ("After", Hit::Mix(true), 78.0)] {
        // What is heard is stopped where it was begun.
        let (label, hit) = if form.playing == Some(hit) { ("Stop", Hit::Stop) } else { (label, hit) };
        button(ui, Rect::new(at, y, wide, 28.0), label, hit, quiet, hit == Hit::Stop);
        at += wide + 8.0;
    }
    button(ui, Rect::new(right - 96.0, y, 96.0, 28.0), "Apply", Hit::Apply, quiet && form.room > 0.005, true);
    if form.phase == Phase::Trying {
        let bar = Rect::new(at + 8.0, y + 12.0, right - 112.0 - at, 4.0);
        ui.c.fill_rrect(bar, 2.0, ui.t.button);
        ui.c.fill_rrect(Rect::new(bar.x, bar.y, bar.w * form.progress.clamp(0.0, 1.0), bar.h), 2.0, INKS[1]);
    }
    if !form.status.is_empty() { ui.c.text_clip(Font::new(12), x, y + 7.0, LIST, ui.t.text_dim, tr(&form.status)); }
}
