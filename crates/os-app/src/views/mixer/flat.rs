// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The flat controls of the featured looks (3036, Graphite, Smooth, Clear, Aero), which bring their own mixer.
use crate::app::Ui;
use os_ui::{Color, Rect};
use std::f32::consts::PI;

const LINE: Color = Color::rgb(0x191919);
const FACE: Color = Color::rgb(0x292929);
const INK: Color = Color::rgb(0xe2e2df);
const ACCENT: Color = Color::rgb(0x2096f3);

/// Whether a featured look is in use: `clean` then leaves the drawing to it.
pub(super) fn on(ui: &Ui) -> bool {
    ui.c.graphite || ui.c.fl_aero || ui.c.ml_clear || ui.t.style.graphite || ui.t.style.ml_smooth || ui.t.style.neon_3036
}

pub(super) fn panel(ui: &mut Ui, r: Rect, base: Color, selected: bool) {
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
}
pub(super) fn plate(ui: &mut Ui, r: Rect) {
    if ui.c.fl_aero {
        return os_ui::aero::glass(ui.c,r,ui.t.button,4.);
    }
    if ui.t.style.neon_3036 || ui.c.ml_clear {
        ui.c.fill_rect(r, ui.t.mixer_panel);
        return;
    }
    ui.c.fill_rect(r, LINE);
    ui.c.fill_rect(r.inset(1.), Color::rgb(0x303030));
}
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
    ui.c.fill_circle(x, y, r, if on { col } else { Color::rgb(0x555555) });
}
pub(super) fn knob(ui: &mut Ui, x: f32, y: f32, r: f32, value: f32, _cap: Color, hover: bool) {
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
    let start = -1.25 * PI;
    let sweep = 1.5 * PI * value;
    let a = start + sweep;
    ui.c.fill_circle(x, y, r, Color::rgb(if hover { 0x555555 } else { 0x424242 }));
    ui.c.stroke_circle(x, y, r, 0.7, Color::rgb(0x5a5a5a));
    ui.c.line(
        x + r * 0.51 * a.cos(),
        y + r * 0.51 * a.sin(),
        x + r * 0.94 * a.cos(),
        y + r * 0.94 * a.sin(),
        1.35,
        INK,
    );
}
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
    let face = if on {
        col
    } else if hover {
        Color::rgb(0x505050)
    } else {
        Color::rgb(0x373737)
    };
    ui.c.fill_rrect(r, 2., LINE);
    ui.c.fill_rrect(r.inset(1.), 1., face);
    if on {
        LINE
    } else {
        INK
    }
}
pub(super) fn signal_switch(ui: &mut Ui, r: Rect, on: bool, hover: bool, swap: bool) {
    let ink = button(ui, r, on, hover, ACCENT);
    let (x, y) = (r.cx(), r.cy());
    if swap {
        for s in [-1., 1.] {
            ui.c.line(x + s, y - 2.6, x + 4. * s, y, 1., ink);
            ui.c.line(x + 4. * s, y, x + s, y + 2.6, 1., ink);
        }
    } else {
        ui.c.stroke_circle(x, y, 2.7, 1., ink);
        ui.c.line(x - 3.2, y + 3.2, x + 3.2, y - 3.2, 1., ink);
    }
}
pub(super) fn rocker(ui: &mut Ui, r: Rect, on: bool, hover: bool) {
    button(ui, r, false, hover, ACCENT);
    let half = Rect::new(
        r.x + 2.,
        if on { r.y + 2. } else { r.cy() },
        r.w - 4.,
        r.h * 0.5 - 2.,
    );
    ui.c.fill_rect(half, if ui.t.style.neon_3036 { if on { ui.t.accent } else { ui.t.button_border } } else if on { ACCENT } else { Color::rgb(0x888888) });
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
    if clipped {
        let ink = if ui.t.style.neon_3036 { ui.t.meter_clip } else { Color::rgb(0xc94d45) };
        ui.c.fill_circle(face.right() - 4., face.bottom() - 4., 1.7, ink);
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
