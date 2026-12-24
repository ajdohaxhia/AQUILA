// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Clean Modern: flat rounded strips, ring knobs, light fader caps and segmented level meters.
//! In the Studio skin the surfaces come from the theme; elsewhere they are fixed neutral greys. The featured looks
//! draw their own (`flat`).
use super::flat;
use crate::app::Ui;
use os_ui::kit::{self, lemon as lk};
use os_ui::{Color, Rect};
use std::f32::consts::PI;

const WHITE: Color = Color::rgb(0xffffff);
const BLACK: Color = Color::rgb(0x000000);

/// The colour between strips.
pub(super) fn gap(ui: &Ui) -> Color {
    if ui.t.style.lemon() { ui.t.mixer_bg } else { Color::rgb(0x161616) }
}
fn face(ui: &Ui) -> Color {
    if ui.t.style.lemon() { ui.t.mixer_strip } else { Color::rgb(0x292929) }
}
fn control(ui: &Ui) -> Color {
    if ui.t.style.lemon() { ui.t.button } else { Color::rgb(0x3c3c3e) }
}
fn ink(ui: &Ui) -> Color {
    if ui.t.style.lemon() { ui.t.text } else { Color::rgb(0xe2e2df) }
}
fn quiet_ink(ui: &Ui) -> Color {
    if ui.t.style.lemon() { ui.t.text_dim } else { Color::rgb(0xa0a0a4) }
}

pub(super) fn panel(ui: &mut Ui, r: Rect, base: Color, selected: bool) {
    if flat::on(ui) { return flat::panel(ui, r, base, selected); }
    let (gap, face) = (gap(ui), face(ui));
    let face = if ui.t.style.lemon() { face } else { face.mix(base, 0.18) };
    ui.c.fill_rect(r, gap);
    let card = Rect::new(r.x + 1., r.y, r.w - 2., r.h);
    ui.c.fill_rrect(card, 5., if selected { face.mix(WHITE, 0.07) } else { face });
}
/// Groups of controls sit directly on the strip.
pub(super) fn well(ui: &mut Ui, r: Rect) {
    if flat::on(ui) { flat::well(ui, r); }
}
pub(super) fn plate(ui: &mut Ui, r: Rect) {
    if flat::on(ui) { return flat::plate(ui, r); }
    let face = control(ui);
    ui.c.fill_rrect(r, 4., face);
}
pub(super) fn lamp(ui: &mut Ui, x: f32, y: f32, on: bool, col: Color, r: f32) {
    if flat::on(ui) { return flat::lamp(ui, x, y, on, col, r); }
    ui.c.fill_circle(x, y, r, if on { col } else { Color::rgb(0x55555a) });
}
/// A ring knob: the value as an arc around a dark cap, from the centre when `bipolar`.
#[allow(clippy::too_many_arguments)]
pub(super) fn knob(ui: &mut Ui, x: f32, y: f32, r: f32, value: f32, bipolar: bool, hover: bool, body_only: bool) {
    let value = value.clamp(0., 1.);
    let (start, sweep) = (0.75 * PI, 1.5 * PI);
    let a = start + sweep * value;
    let width = (r * 0.2).clamp(1.4, 2.8);
    let ring = r - width / 2. + 0.8;
    if !body_only {
        ui.c.arc(x, y, ring, start, sweep, width, BLACK.with_alpha(110));
        let from = if bipolar { start + sweep / 2. } else { start };
        if (a - from).abs() > 0.01 {
            let main = ui.t.main();
            ui.c.arc(x, y, ring, a.min(from), (a - from).abs(), width, main);
        }
    }
    let disc = r - width - 0.9;
    lk::dial_disc(ui.c, x, y, disc, kit::State::hover(hover));
    let (p0, p1) = (disc * 0.4, (disc - 1.2).max(1.));
    ui.c.line(x + p0 * a.cos(), y + p0 * a.sin(), x + p1 * a.cos(), y + p1 * a.sin(), (disc * 0.2).clamp(1.2, 2.), Color::rgb(0xf0f0f2));
}
pub(super) fn fader(ui: &mut Ui, x: f32, y: f32, selected: bool, hover: bool) {
    if flat::on(ui) { return flat::fader(ui, x, y, selected, hover); }
    // A machined cap: it falls away from the finger's hollow in the middle, over a soft shadow.
    let cap = Rect::new(x - 9., y - 16., 18., 32.);
    for (grow, alpha) in [(2., 30), (1., 60)] {
        ui.c.fill_rrect(Rect::new(cap.x - grow, cap.y + 2. - grow, cap.w + 2. * grow, cap.h + 1. + 2. * grow), 4. + grow, BLACK.with_alpha(alpha));
    }
    let base = Color::rgb(if hover { 0xe6e6ea } else { 0xc9c9cf });
    ui.c.fill_rrect(cap, 4., base.shade(-0.30));
    let body = cap.inset(0.75);
    let half = body.h / 2.;
    ui.c.fill_rect_gradient(body, base.mix(WHITE, 0.75), base.shade(-0.10), 3.5);
    ui.c.fill_rect_gradient(Rect::new(body.x, y - half + 5., body.w, half - 5.), base.mix(WHITE, 0.30), base.shade(-0.20), 0.);
    ui.c.fill_rect_gradient(Rect::new(body.x, y, body.w, half - 5.), base.mix(WHITE, 0.55), base.mix(WHITE, 0.10), 0.);
    let mark = if selected { ui.t.main() } else { Color::rgb(0x2c2c2e) };
    ui.c.fill_rect(Rect::new(body.x, y - 1., body.w, 2.), mark);
}
pub(super) fn button(ui: &mut Ui, r: Rect, on: bool, hover: bool, col: Color) -> Color {
    if flat::on(ui) { return flat::button(ui, r, on, hover, col); }
    let (rest, ink) = (control(ui), ink(ui));
    let face = if on { col } else { rest };
    let face = if hover { face.mix(WHITE, 0.1) } else { face };
    lk::raised_face(ui.c, r, 4.0_f32.min(r.h / 3.), face);
    if on { os_theme::design::ink_on(col) } else { ink }
}
/// Polarity and swap: bare glyphs until they are used.
pub(super) fn signal_switch(ui: &mut Ui, r: Rect, on: bool, hover: bool, swap: bool) {
    if flat::on(ui) { return flat::signal_switch(ui, r, on, hover, swap); }
    let main = ui.t.main();
    let ink = if on || hover { button(ui, r, on, hover, main) } else { quiet_ink(ui) };
    let (x, y) = (r.cx(), r.cy());
    if swap {
        for s in [-1., 1.] {
            ui.c.line(x + s, y - 2.6, x + 4. * s, y, 1., ink);
            ui.c.line(x + 4. * s, y, x + s, y + 2.6, 1., ink);
        }
    } else {
        ui.c.stroke_circle(x, y, 2.9, 1., ink);
        ui.c.line(x - 3.6, y + 3.6, x + 3.6, y - 3.6, 1., ink);
    }
}
/// An upright switch: the thumb is up, on the accent, when on.
pub(super) fn rocker(ui: &mut Ui, r: Rect, on: bool, hover: bool) {
    if flat::on(ui) { return flat::rocker(ui, r, on, hover); }
    let track = if on { ui.t.main() } else { control(ui) };
    let width = r.w.min(14.).min(r.h * 0.6);
    let slot = Rect::new(r.cx() - width / 2., r.y + 1., width, r.h - 2.);
    ui.c.fill_rrect(slot, width / 2., if hover { track.mix(WHITE, 0.12) } else { track });
    let y = if on { slot.y + width / 2. } else { slot.bottom() - width / 2. };
    ui.c.fill_circle(slot.cx(), y + 0.5, width / 2. - 1.3, BLACK.with_alpha(70));
    ui.c.fill_circle(slot.cx(), y, width / 2. - 1.3, WHITE);
}
/// A power symbol, lit in the accent while on.
pub(super) fn power(ui: &mut Ui, r: Rect, on: bool, hover: bool) {
    let ink = if on { ui.t.main() } else { quiet_ink(ui) };
    let ink = if hover { ink.mix(WHITE, 0.3) } else { ink };
    let (x, y, k) = (r.cx(), r.cy() + 0.5, (r.w.min(r.h) * 0.26).max(3.));
    ui.c.arc(x, y, k, -0.28 * PI, 1.56 * PI, 1.5, ink);
    ui.c.line(x, y - k - 1.4, x, y - 0.6, 1.5, ink);
}
/// The dark face a meter is drawn on, and the ink of its scale.
pub(super) const METER_INK: Color = Color::rgb(0xb9b9be);
pub(super) fn meter_face(ui: &mut Ui, r: Rect, polished: bool) -> Rect {
    if polished || flat::on(ui) { return flat::meter_face(ui, r, polished); }
    ui.c.fill_rrect(r, 5., Color::rgb(0x121214));
    r.inset(2.)
}
pub(super) fn meter_clip(ui: &mut Ui, face: Rect, clipped: bool) {
    if flat::on(ui) { return flat::meter_clip(ui, face, clipped); }
    if clipped { ui.c.fill_circle(face.right() - 5., face.bottom() - 5., 2., METER_RED); }
}
const METER_RED: Color = Color::rgb(0xe5433a);
pub(super) fn vu(ui: &mut Ui, r: Rect, levels: [f32; 2], clipped: bool, selected: bool, polished: bool) {
    if polished || flat::on(ui) { return flat::vu(ui, r, levels, clipped, selected, polished); }
    if !ui.c.visible(r.outset(1.)) {
        return;
    }
    let face = meter_face(ui, r, false);
    ui.c.push_clip(face);
    let (cx, cy, x, y) = super::analog::meter_scale(ui, face, levels, METER_INK, METER_RED);
    ui.c.line(cx, cy, x, y, 1.3, WHITE);
    ui.c.fill_circle(cx, cy, 2., WHITE);
    meter_clip(ui, face, clipped);
    ui.c.pop_clip();
}

/// The lowest level `level_meter` shows, in dB.
pub(super) const METER_FLOOR: f32 = -60.;

/// The height of `db` on `level_meter` drawn in `r`.
pub(super) fn meter_y(r: Rect, db: f32) -> f32 {
    let top = r.y + 5.;
    top + (r.bottom() - top) * (db / METER_FLOOR).clamp(0., 1.)
}

/// The upright level meter beside a fader: two segmented columns with their peak marks and a clip light.
pub(super) fn level_meter(ui: &mut Ui, r: Rect, meter: Option<&crate::meters::Meter>) {
    if !ui.c.visible(r) {
        return;
    }
    let place = |db: f32| ((db - METER_FLOOR) / -METER_FLOOR).clamp(0., 1.);
    let width = (r.w - 1.) / 2.;
    let clip_h = 3.;
    let bar = Rect::new(r.x, r.y + clip_h + 2., r.w, (r.h - clip_h - 2.).max(1.));
    for side in 0..2 {
        let x = r.x + side as f32 * (width + 1.);
        let (db, hold) = meter.map_or((-120., -120.), |m| (m.db[side], m.hold[side]));
        ui.c.fill_rrect(Rect::new(x, r.y, width, clip_h), 1., if hold >= 0. { Color::rgb(0xff453a) } else { BLACK.with_alpha(110) });
        ui.c.fill_rect(Rect::new(x, bar.y, width, bar.h), BLACK.with_alpha(120));
        // One column of light, from green through yellow to orange.
        let y = |db: f32| bar.bottom() - place(db) * bar.h;
        for (from, to, low, high) in [(METER_FLOOR, -18., 0x2fa84f, 0x46c65a), (-18., -8., 0x46c65a, 0xe9cb3c), (-8., 0., 0xe9cb3c, 0xff5a36)] {
            if db <= from { break; }
            let (low, high) = (Color::rgb(low), Color::rgb(high));
            let top = db.min(to);
            let ink = low.mix(high, (top - from) / (to - from));
            ui.c.fill_rect_gradient(Rect::span(x, x + width, y(top), y(from)), ink, low, 0.);
        }
        if hold > METER_FLOOR {
            let ink = if hold > -3. { 0xff6b3d } else if hold > -12. { 0xf2c63c } else { 0x46c65a };
            ui.c.fill_rect(Rect::new(x, y(hold).round(), width, 1.), Color::rgb(ink));
        }
    }
}

/// An insert slot: solid accent with a plugin in it, a faint well while empty.
pub(super) fn insert(ui: &mut Ui, r: Rect, used: bool, on: bool, hover: bool) -> Color {
    let radius = 4.0_f32.min(r.h / 3.);
    if used {
        let face = if on { ui.t.main().shade(-0.22) } else { control(ui) };
        lk::raised_face(ui.c, r, radius, if hover { face.mix(WHITE, 0.12) } else { face });
        return if on { os_theme::design::ink_on(face) } else { quiet_ink(ui) };
    }
    // Black weighs far more on a light theme's strip than on a dark one.
    let weight = if face(ui).hsl().2 > 0.5 { 14 } else { 45 };
    ui.c.fill_rrect(r, radius, BLACK.with_alpha(if hover { 2 * weight } else { weight }));
    quiet_ink(ui)
}
