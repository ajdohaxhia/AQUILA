// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Clean Modern: flat rounded strips, ring knobs, light fader caps and segmented level meters.
//! In the Studio skin the surfaces come from the theme; elsewhere they are fixed neutral greys.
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
<<<<<<< HEAD
    let (gap, face) = (gap(ui), face(ui));
    let face = if ui.t.style.lemon() { face } else { face.mix(base, 0.18) };
    ui.c.fill_rect(r, gap);
    let card = Rect::new(r.x + 1., r.y, r.w - 2., r.h);
    ui.c.fill_rrect(card, 5., if selected { face.mix(WHITE, 0.07) } else { face });
||||||| 1e1823b5
    ui.c.fill_rect(r, LINE);
    ui.c.fill_rect(r.inset(1.), FACE.mix(base, 0.18));
    if selected {
        ui.c.stroke_rrect(r.inset(1.), 0., 1., ACCENT);
    }
}
pub(super) fn well(ui: &mut Ui, r: Rect) {
    ui.c.fill_rect(r, FACE);
=======
    if ui.c.fl_aero {
        return os_ui::aero::panel(ui.c,r,if selected {ui.t.accent_dim} else {base},6.);
    }
    if ui.t.style.neon_3036 || ui.c.ml_clear {
        let t = ui.t;
        ui.c.fill_rect(r, t.mixer_strip.mix(base, 0.08));
        ui.c.stroke_rrect(r.inset(0.5), 1., 1., if selected { t.accent } else { t.button_border });
        return;
    }
    ui.c.fill_rect(r, LINE);
    ui.c.fill_rect(r.inset(1.), FACE.mix(base, 0.18));
    if selected {
        ui.c.stroke_rrect(r.inset(1.), 0., 1., ACCENT);
    }
}
pub(super) fn well(ui: &mut Ui, r: Rect) {
    if ui.c.fl_aero {
        return os_ui::aero::well(ui.c,r);
    }
    if ui.t.style.neon_3036 || ui.c.ml_clear {
        ui.c.fill_rect(r, ui.t.mixer_strip_dark);
        return;
    }
    ui.c.fill_rect(r, FACE);
>>>>>>> ml-new
}
/// Groups of controls sit directly on the strip.
pub(super) fn well(_ui: &mut Ui, _r: Rect) {}
pub(super) fn plate(ui: &mut Ui, r: Rect) {
<<<<<<< HEAD
    let face = control(ui);
    ui.c.fill_rrect(r, 4., face);
||||||| 1e1823b5
    ui.c.fill_rect(r, LINE);
    ui.c.fill_rect(r.inset(1.), Color::rgb(0x303030));
=======
    if ui.c.fl_aero {
        return os_ui::aero::glass(ui.c,r,ui.t.button,4.);
    }
    if ui.t.style.neon_3036 || ui.c.ml_clear {
        ui.c.fill_rect(r, ui.t.mixer_panel);
        return;
    }
    ui.c.fill_rect(r, LINE);
    ui.c.fill_rect(r.inset(1.), Color::rgb(0x303030));
>>>>>>> ml-new
}
<<<<<<< HEAD
pub(super) fn separator(ui: &mut Ui, r: Rect) {
    let gap = gap(ui);
    ui.c.fill_rect(r, gap);
}
||||||| 1e1823b5
pub(super) fn separator(ui: &mut Ui, r: Rect) {
    ui.c.fill_rect(r, LINE);
}
=======
>>>>>>> ml-new
pub(super) fn lamp(ui: &mut Ui, x: f32, y: f32, on: bool, col: Color, r: f32) {
    if ui.c.fl_aero {
        return os_ui::aero::orb(ui.c,x,y,r,if on {col} else {ui.t.button_border});
    }
    if ui.c.ml_clear {
        ui.c.fill_cell(Rect::new(x-r,y-r,r*2.,r*2.), if on { col } else { ui.t.button });
        return;
    }
    if ui.t.style.neon_3036 {
        let ink = if on { ui.t.meter_low.mix(col, 0.20) } else { ui.t.grid_bar };
        if on { ui.c.fill_circle(x,y,r+1.8,ink.with_alpha(ui.c.neon_glow_alpha(46))); }
        ui.c.fill_circle(x,y,r,ink);
        return;
    }
    ui.c.fill_circle(x, y, r, if on { col } else { Color::rgb(0x55555a) });
}
/// A ring knob: the value as an arc around a dark cap, from the centre when `bipolar`.
#[allow(clippy::too_many_arguments)]
pub(super) fn knob(ui: &mut Ui, x: f32, y: f32, r: f32, value: f32, bipolar: bool, hover: bool, body_only: bool) {
    if ui.c.fl_aero {
        return os_ui::aero::dial(ui.c,x,y,r,value,hover,false);
    }
    let value = value.clamp(0., 1.);
    if ui.c.ml_clear { return os_ui::kit::clear_dial(ui.c,ui.t,x,y,r,value,false,hover); }
    if ui.t.style.ml_smooth {
        let start = -1.25 * PI;
        let sweep = 1.5 * PI;
        let a = start + sweep * value;
        ui.c.fill_circle(x, y, r, ui.t.knob_track);
        ui.c.fill_circle(x, y, r - 1.4, if hover { ui.t.button_hi } else { ui.t.button });
        ui.c.line(x + 0.25*r*a.cos(), y + 0.25*r*a.sin(), x + 0.74*r*a.cos(), y + 0.74*r*a.sin(), 1.5, ui.t.knob_pointer);
        return;
    }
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
<<<<<<< HEAD
pub(super) fn fader(ui: &mut Ui, x: f32, y: f32, selected: bool, hover: bool) {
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
||||||| 1e1823b5
pub(super) fn fader(ui: &mut Ui, x: f32, y: f32, _selected: bool, hover: bool) {
    let cap = Rect::new(x - 8., y - 13., 16., 26.);
    ui.c.fill_rrect(cap, 2., LINE);
    ui.c.fill_rrect(
        cap.inset(1.),
        1.5,
        Color::rgb(if hover { 0xc3c3c3 } else { 0xa3a3a3 }),
    );
    ui.c.line(cap.x + 1., y, cap.right() - 1., y, 1., FACE);
=======
// Both passes must cover exactly the same device columns at fractional DPI.
pub(super) fn clear_rail(ui: &mut Ui, x: f32, top: f32, bottom: f32, color: Color) {
    if bottom <= top { return; }
    let scale = ui.c.scale;
    let width = (3. * scale).round().max(1.);
    let left = (x * scale - width * 0.5).round();
    ui.c.fill_cell(Rect::new(left / scale, top, width / scale, bottom - top), color);
}

pub(super) fn clear_fader(ui: &mut Ui, x: f32, y: f32, selected: bool, hover: bool) {
    let edge=1./ui.c.scale;
    let y=(y*ui.c.scale).round()/ui.c.scale;
    let ink=if hover {ui.t.text} else if selected {ui.t.accent} else {ui.t.fader_handle};
    ui.c.fill_polygon(&[(x-8.,y-6.),(x+2.,y),(x-8.,y+6.)],ui.t.window_border);
    ui.c.fill_polygon(&[(x-7.,y-4.5),(x+0.5,y),(x-7.,y+4.5)],ink);
    ui.c.fill_cell(Rect::new(x+1.,y,7.,edge),ink);
}

pub(super) fn fader(ui: &mut Ui, x: f32, y: f32, _selected: bool, hover: bool) {
    if ui.c.fl_aero {
        return os_ui::aero::fader(ui.c,Rect::new(x-8.,y-10.,16.,20.),_selected || hover);
    }
    if ui.c.ml_clear { return clear_fader(ui,x,y,_selected,hover); }
    if ui.t.style.neon_3036 {
        os_ui::kit::neon_fader(ui.c, ui.t, Rect::new(x-8.,y-13.,16.,26.), _selected, hover);
        return;
    }
    let cap = Rect::new(x - 8., y - 13., 16., 26.);
    ui.c.fill_rrect(cap, 2., LINE);
    ui.c.fill_rrect(
        cap.inset(1.),
        1.5,
        Color::rgb(if hover { 0xc3c3c3 } else { 0xa3a3a3 }),
    );
    ui.c.line(cap.x + 1., y, cap.right() - 1., y, 1., FACE);
>>>>>>> ml-new
}
pub(super) fn button(ui: &mut Ui, r: Rect, on: bool, hover: bool, col: Color) -> Color {
    if ui.c.fl_aero {
        let face=if on {col} else if hover {ui.t.button_hi} else {ui.t.button};
        os_ui::aero::glass(ui.c,r,face,4.);
        return os_ui::kit::lemon::ink_on(face);
    }
    if ui.c.ml_clear {
        let face = if on { col } else if hover { ui.t.button_hi } else { ui.t.button };
        ui.c.fill_cell(r,ui.t.window_border);
        ui.c.fill_cell(r.inset(1./ui.c.scale),face);
        return os_ui::kit::lemon::ink_on(face);
    }
    if ui.t.style.neon_3036 {
        let rim = if on { ui.t.accent } else if hover { ui.t.note_top } else { ui.t.grid_bar };
        ui.c.fill_rrect(r,2.,ui.t.mixer_strip.mix(rim, if on { 0.28 } else { 0.07 }));
        ui.c.stroke_rrect(r.inset(0.5),2.,1.,rim);
        return if on { ui.t.accent } else { ui.t.text };
    }
    let (rest, ink) = (control(ui), ink(ui));
    let face = if on { col } else { rest };
    let face = if hover { face.mix(WHITE, 0.1) } else { face };
    lk::raised_face(ui.c, r, 4.0_f32.min(r.h / 3.), face);
    if on { os_theme::design::ink_on(col) } else { ink }
}
/// Polarity and swap: bare glyphs until they are used.
pub(super) fn signal_switch(ui: &mut Ui, r: Rect, on: bool, hover: bool, swap: bool) {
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
    let ink = if ui.t.style.neon_3036 { if on { ui.t.accent } else { ui.t.button_border } } else if on { ui.t.main() } else { quiet_ink(ui) };
    let ink = if hover { ink.mix(WHITE, 0.3) } else { ink };
    let (x, y, k) = (r.cx(), r.cy() + 0.5, (r.w.min(r.h) * 0.26).max(3.));
    ui.c.arc(x, y, k, -0.28 * PI, 1.56 * PI, 1.5, ink);
    ui.c.line(x, y - k - 1.4, x, y - 0.6, 1.5, ink);
}
/// Machined silver cap with a recessed index line, centered on the true gain position.
pub(super) fn smooth_fader(ui: &mut Ui, x: f32, y: f32, hover: bool) {
    let edge = 1.0 / ui.c.scale;
    let cap = super::snap_rect_edges(Rect::new(x - 9., y - 6.5, 18., 13.), ui.c.scale);
    let face = cap.inset(edge);
    let silver = ui.t.fader_handle.shade(if hover { 0.18 } else { 0.0 });
    ui.c.fill_rrect_matched(cap, 2.8, ui.t.window_border);
    ui.c.fill_rect_gradient(face, silver.shade(0.25), silver.shade(-0.25), 2.);
    let line = Rect::new(face.x + 1.5, (y * ui.c.scale).round() / ui.c.scale, face.w - 3., edge);
    ui.c.fill_cell(line, ui.t.sunken_dark);
    ui.c.fill_cell(Rect::new(line.x, line.y + edge, line.w, edge), silver.shade(0.27));
}

/// The same enabled, bypassed and empty insert faces in the console and Playlist inspector.
pub(super) fn smooth_slot(ui: &mut Ui, row: Rect, occupied: bool, enabled: bool, hover: bool) {
    let base = if occupied && enabled { Color::rgb(0x28598e) }
        else if occupied { ui.t.button } else { ui.t.slot };
    let face = if hover { base.shade(0.12) } else { base };
    ui.c.fill_rrect_matched(row.inset(1.), 3., face);
}

pub(super) fn preview_fader(ui: &mut Ui, x: f32, y: f32, selected: bool, hover: bool) {
    if ui.c.ml_clear {return clear_fader(ui,x,y,selected,hover);}
    let edge = 1.0 / ui.c.scale;
    let cap = super::snap_rect_edges(Rect::new(x - 9.0, y - 7.0, 18.0, 14.0), ui.c.scale);
    let face = cap.inset(edge);
    let base = ui.t.fader_handle.shade(if hover { 0.18 } else { 0.0 });
    ui.c.fill_rrect_matched(cap, 2.0, ui.t.splitter_dark);
    ui.c.fill_rect_gradient(face, base.shade(0.13), base.shade(-0.15), (2.0 - edge).max(0.0));
    ui.c.fill_cell(Rect::new(face.x + edge, face.y, face.w - 2.0 * edge, edge), base.shade(0.27));
    let center = ((y * ui.c.scale).round()) / ui.c.scale;
    let ink = if selected { ui.t.accent } else { ui.t.glyph };
    ui.c.fill_cell(Rect::new(face.x + 2.0 * edge, center, face.w - 4.0 * edge, edge), ink);
}

pub(super) fn meter_face(ui: &mut Ui, r: Rect, polished: bool) -> Rect {
    if ui.c.fl_aero {
        os_ui::aero::well(ui.c,r); return r.inset(2.);
    }
<<<<<<< HEAD
    ui.c.fill_rrect(r, 5., Color::rgb(0x121214));
    let face = r.inset(2.);
    ui.c.push_clip(face);
    let (scale, red) = (Color::rgb(0xb9b9be), Color::rgb(0xe5433a));
    let (cx, cy, x, y) = super::analog::meter_scale(ui, face, levels, scale, red);
    ui.c.line(cx, cy, x, y, 1.3, WHITE);
    ui.c.fill_circle(cx, cy, 2., WHITE);
||||||| 1e1823b5
    ui.c.fill_rect(r, LINE);
    let face = r.inset(1.5);
    ui.c.fill_rect(face, Color::rgb(0xd6d6d1));
    ui.c.push_clip(face);
    let (cx, cy, x, y) = super::analog::meter_scale(ui, face, levels, LINE, Color::rgb(0xb4453a));
    ui.c.line(cx, cy, x, y, 1.1, LINE);
    ui.c.fill_circle(cx, cy, 1.6, LINE);
=======
    if polished {
        let outer = super::snap_rect_edges(r, ui.c.scale);
        let face = outer.inset(1.0 / ui.c.scale);
        ui.c.fill_cell(outer, ui.t.splitter_dark);
        ui.c.fill_cell(face, if ui.c.ml_clear { ui.t.sunken_dark } else if ui.t.style.ml_smooth { ui.t.time_panel } else { Color::rgb(0xd6d6d1) });
        face
    } else if ui.t.style.neon_3036 || ui.c.ml_clear {
        ui.c.fill_rect(r, ui.t.mixer_strip_dark);
        ui.c.stroke_rrect(r.inset(0.5), 1., 1., ui.t.button_border);
        r.inset(2.)
    } else {
        ui.c.fill_rect(r, LINE);
        let face = r.inset(1.5);
        ui.c.fill_rect(face, if ui.t.style.ml_smooth { ui.t.time_panel } else { Color::rgb(0xd6d6d1) });
        face
    }
}

pub(super) fn meter_clip(ui: &mut Ui, face: Rect, clipped: bool) {
>>>>>>> ml-new
    if clipped {
<<<<<<< HEAD
        ui.c.fill_circle(face.right() - 5., face.bottom() - 5., 2., red);
||||||| 1e1823b5
        ui.c.fill_circle(
            face.right() - 4.,
            face.bottom() - 4.,
            1.7,
            Color::rgb(0xc94d45),
        );
=======
        let ink = if ui.t.style.neon_3036 { ui.t.meter_clip } else { Color::rgb(0xc94d45) };
        ui.c.fill_circle(face.right() - 4., face.bottom() - 4., 1.7, ink);
>>>>>>> ml-new
    }
}

pub(super) fn vu(ui: &mut Ui, r: Rect, levels: [f32; 2], clipped: bool, _selected: bool, polished: bool) {
    if !ui.c.visible(r.outset(1.)) { return; }
    let face = meter_face(ui, r, polished);
    ui.c.push_clip(face);
    if ui.c.fl_aero {
        let pad=(face.w*0.16).min(3.);
        let area=face.inset(pad);
        super::aero::vu_leds(ui.c,area,levels,ui.t);
        let y=area.bottom()-crate::meters::vu_fraction(0.)*area.h;
        for x in [face.x,face.right()-pad] {
            ui.c.fill_cell(Rect::new(x,y,pad,1./ui.c.scale),os_ui::aero::WHITE.with_alpha(156));
        }
    } else if ui.t.style.neon_3036 || ui.c.ml_clear {
        let t = ui.t;
        let (cx,cy,x,y) = super::analog::meter_scale(ui,face,levels,if ui.c.ml_clear { t.text } else { t.text_dim },t.meter_clip);
        ui.c.line(cx,cy,x,y,3.,t.accent.with_alpha(ui.c.neon_glow_alpha(60)));
        ui.c.line(cx,cy,x,y,1.15,t.accent);
        ui.c.fill_circle(cx,cy,1.6,t.note_top);
    } else {
        let (ink, hot) = if ui.t.style.ml_smooth { (ui.t.text_dim, ui.t.meter_clip) }
            else { (LINE, Color::rgb(0xb4453a)) };
        let (cx, cy, x, y) = super::analog::meter_scale(ui, face, levels, ink, hot);
        ui.c.line(cx, cy, x, y, 1.1, ink);
        ui.c.fill_circle(cx, cy, 1.6, ink);
    }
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
