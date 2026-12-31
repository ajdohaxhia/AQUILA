// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! What the windows of the effects are made of: a dark face with the name in a corner, one picture of what happens to
//! the sound, and the settings under it.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use lemon_small_fx::Spec;
use lemon_small_fx::view::{Hit, Model, Target, ViewState};
use os_ui::kit::{State, lemon};
use os_ui::{Canvas, Color, Font, Rect};

use crate::control::{Param, Scale};

pub const BACK: Color = Color::rgb(0x24262c);
pub const WELL: Color = Color::rgb(0x15161a);
pub const EDGE: Color = Color::rgb(0x3a3d46);
pub const TEXT: Color = Color::rgb(0xeef0f4);
pub const MUTED: Color = Color::rgb(0xa7acb8);
pub const OBSIDIAN_TOP: Color = Color::rgb(0x1d2027);
pub const OBSIDIAN_BOTTOM: Color = Color::rgb(0x111318);
pub const GLASS_WELL: Color = Color::rgb(0x0b0d11);
pub const GLASS_EDGE: Color = Color::rgb(0x2a2f3b);
const NAME: Font = Font::new(12);
const LABEL: Font = Font::new(11);

pub fn db(gain: f32) -> f32 { 20.0 * gain.max(1e-6).log10() }

pub struct Panel<'a> {
    pub c: &'a mut Canvas,
    model: &'a dyn Model,
    state: &'a ViewState,
    params: &'static [Param],
    accent: Color,
    pub hits: Vec<Hit>,
}

impl<'a> Panel<'a> {
    pub fn new(c: &'a mut Canvas, model: &'a dyn Model, state: &'a ViewState, spec: &Spec, params: &'static [Param], accent: Color) -> Panel<'a> {
        let (w, h) = (spec.size.0 as f32, spec.size.1 as f32);
        c.begin_frame(None);
        c.clear(BACK);
        c.fill_rect_gradient(Rect::new(0.0, 0.0, w, h), BACK.shade(0.05), BACK.shade(-0.04), 0.0);
        let title = Font::new(19).bold();
        c.text(title, 18.0, 14.0, TEXT, spec.name);
        let name = Rect::new(18.0, 12.0, c.text_width(title, spec.name), 26.0);
        Panel { c, model, state, params, accent, hits: vec![Hit { r: name, t: Target::Logo }] }
    }

    /// An Apple-modern obsidian face with a hairline specular top edge and concise subtitle.
    pub fn modern(c: &'a mut Canvas, model: &'a dyn Model, state: &'a ViewState, spec: &Spec, params: &'static [Param], accent: Color, subtitle: &str) -> Panel<'a> {
        let (w, h) = (spec.size.0 as f32, spec.size.1 as f32);
        c.begin_frame(None);
        c.clear(OBSIDIAN_BOTTOM);
        c.fill_rect_gradient(Rect::new(0.0, 0.0, w, h), OBSIDIAN_TOP, OBSIDIAN_BOTTOM, 0.0);
        // Subtle machined top edge highlight and restrained accent underline beneath the header.
        c.line(0.0, 0.5, w, 0.5, 1.0, Color::rgb(0xffffff).with_alpha(24));
        c.fill_rect_gradient(Rect::new(20.0, 44.0, w - 40.0, 1.0), accent.with_alpha(64), accent.with_alpha(64), 0.0);
        let title = Font::new(18).bold();
        c.text(title, 20.0, 14.0, TEXT, spec.name);
        let title_w = c.text_width(title, spec.name);
        if !subtitle.is_empty() {
            c.text(Font::new(11), 20.0 + title_w + 10.0, 20.0, MUTED.with_alpha(180), subtitle);
        }
        let name = Rect::new(18.0, 11.0, title_w + 6.0, 28.0);
        Panel { c, model, state, params, accent, hits: vec![Hit { r: name, t: Target::Logo }] }
    }

    fn param(&self, id: &str) -> &'static Param { self.params.iter().find(|p| p.id == id).expect("a setting of the effect") }

    /// The value the setting `id` stands on.
    pub fn value(&self, id: &str) -> f32 { self.param(id).value(self.model.plain(id).round() as i32) }

    fn hover(&self, r: Rect) -> bool { self.state.pressed.is_none() && self.state.mouse.is_some_and(|(x, y)| r.contains(x, y)) }

    /// A dark field for a picture; the picture's own place in it.
    pub fn well(&mut self, r: Rect) -> Rect {
        self.c.fill_rrect(r, 8.0, WELL);
        self.c.stroke_rrect(r.inset(0.5), 7.5, 1.0, EDGE);
        r.inset(1.5)
    }

    /// A recessed obsidian glass card with a crisp hairline rim and soft inner top highlight.
    pub fn glass_well(&mut self, r: Rect) -> Rect {
        self.c.fill_rect_gradient(r, Color::rgb(0x101319), GLASS_WELL, 12.0);
        self.c.stroke_rrect(r.inset(0.5), 11.5, 1.0, GLASS_EDGE);
        self.c.line(r.x + 14.0, r.y + 1.0, r.right() - 14.0, r.y + 1.0, 1.0, Color::rgb(0xffffff).with_alpha(18));
        r.inset(2.0)
    }

    /// A subtle horizontal scale line across a modern glass card.
    pub fn modern_grid(&mut self, r: Rect, y: f32, label: &str) {
        self.c.line(r.x + 8.0, y, r.right() - 8.0, y, 1.0, Color::rgb(0xffffff).with_alpha(16));
        if !label.is_empty() {
            self.c.text(Font::new(10), r.x + 10.0, y - 13.0, MUTED.with_alpha(145), label);
        }
    }

    /// A compact floating readout pill inside a visualizer card.
    pub fn readout_badge(&mut self, r: Rect, label: &str, value: &str, tone: Color) {
        self.c.fill_rrect(r, r.h * 0.5, Color::rgb(0x151922).with_alpha(230));
        self.c.stroke_rrect(r.inset(0.5), (r.h * 0.5 - 0.5).max(1.0), 1.0, tone.with_alpha(105));
        let lbl = Font::new(10);
        let val = Font::new(11).bold();
        let lw = if label.is_empty() { 0.0 } else { self.c.text_width(lbl, label) + 6.0 };
        let vw = self.c.text_width(val, value);
        let start = r.cx() - (lw + vw) * 0.5;
        if !label.is_empty() {
            self.c.text_mid(lbl, start, r.cy(), MUTED.with_alpha(200), label);
        }
        self.c.text_mid(val, start + lw, r.cy(), tone, value);
    }

    /// Modern Apple-style rotary dial: glowing value arc, matte anodized cap, hairline rim, and crisp readouts.
    pub fn modern_knob(&mut self, id: &'static str, x: f32, y: f32, r: f32) {
        self.modern_knob_as(id, self.param(id).name, x, y, r);
    }

    /// `modern_knob` with a custom short caption above the dial.
    pub fn modern_knob_as(&mut self, id: &'static str, name: &str, x: f32, y: f32, r: f32) {
        use std::f32::consts::PI;
        let param = self.param(id);
        let norm = self.model.norm(id).clamp(0.0, 1.0);
        let area = Rect::new(x - r - 9.0, y - r - 20.0, 2.0 * r + 18.0, 2.0 * r + 39.0);
        let target = Target::Knob(id.into());
        let pressed = self.state.pressed.as_ref() == Some(&target);
        let hovered = self.hover(area);
        let arc_r = r + 3.0;
        let start = 0.75 * PI;
        let total = 1.5 * PI;
        // Recessed outer track.
        self.c.arc(x, y, arc_r, start, total, 3.0, Color::rgb(0x282d39));
        // Active arc (from center when bipolar, else from start).
        let (a0, sweep) = if param.halfway() {
            (start + total * 0.5, (norm - 0.5) * total)
        } else {
            (start, norm * total)
        };
        if sweep.abs() > 0.01 {
            self.c.arc(x, y, arc_r, a0, sweep, 6.0, self.accent.with_alpha(if pressed { 75 } else { 42 }));
            self.c.arc(x, y, arc_r, a0, sweep, 2.8, if hovered || pressed { self.accent.shade(0.12) } else { self.accent });
        }
        // Matte anodized machined aluminum cap (circular layers, no rectangular bounding bleed).
        let cap_r = r - 2.0;
        self.c.fill_circle(x, y + 1.8, cap_r + 0.5, Color::rgb(0x000000).with_alpha(135));
        self.c.fill_circle(x, y, cap_r, Color::rgb(0x1b1e26));
        let face = if pressed { Color::rgb(0x282d39) } else if hovered { Color::rgb(0x343a49) } else { Color::rgb(0x2b303c) };
        self.c.fill_circle(x, y - 0.5, cap_r - 1.5, face);
        self.c.fill_circle(x, y - cap_r * 0.18, cap_r * 0.72, Color::rgb(0xffffff).with_alpha(if hovered || pressed { 14 } else { 9 }));
        self.c.arc(x, y, cap_r - 1.2, 1.15 * PI, 0.70 * PI, 1.1, Color::rgb(0xffffff).with_alpha(if hovered || pressed { 65 } else { 36 }));
        self.c.stroke_circle(x, y, cap_r - 0.5, 1.0, Color::rgb(0xffffff).with_alpha(if hovered || pressed { 55 } else { 22 }));
        // Crisp indicator notch.
        let angle = start + norm * total;
        let (dx, dy) = (angle.cos(), angle.sin());
        let notch = if hovered || pressed { Color::rgb(0xffffff) } else { self.accent.shade(0.28) };
        self.c.line(x + dx * cap_r * 0.36, y + dy * cap_r * 0.36, x + dx * cap_r * 0.78, y + dy * cap_r * 0.78, 2.0, notch);
        let span = (r * 2.0 + 28.0).min(88.0);
        self.c.text_center(LABEL, Rect::new(x - span * 0.5, y - r - 22.0, span, 14.0), if hovered || pressed { TEXT } else { MUTED }, name);
        let value = self.model.text(id);
        self.c.text_center(NAME.bold(), Rect::new(x - span * 0.5, y + r + 7.0, span, 15.0), TEXT, &value);
        self.hits.push(Hit { r: area, t: target });
    }

    /// Modern dials distributed evenly between `from` and `to`.
    pub fn modern_row(&mut self, ids: &[&'static str], from: f32, to: f32, y: f32, r: f32) {
        let each = (to - from) / ids.len() as f32;
        for (k, id) in ids.iter().enumerate() {
            self.modern_knob(id, from + (k as f32 + 0.5) * each, y, r);
        }
    }

    /// Sleek Apple-style segmented capsule control.
    pub fn modern_choice(&mut self, id: &'static str, r: Rect) {
        let Scale::Names(names) = self.param(id).scale else { return };
        let now = self.model.plain(id).round() as usize;
        let rad = r.h * 0.5;
        self.c.fill_rrect(r, rad, GLASS_WELL);
        self.c.stroke_rrect(r.inset(0.5), (rad - 0.5).max(1.0), 1.0, GLASS_EDGE);
        let each = r.w / names.len() as f32;
        for (k, name) in names.iter().enumerate() {
            let part = Rect::new(r.x + k as f32 * each, r.y, each, r.h);
            let active = k == now;
            if active {
                let pill = part.inset(2.5);
                self.c.fill_rect_gradient(pill, self.accent.shade(0.1), self.accent.shade(-0.08), pill.h * 0.5);
                self.c.stroke_rrect(pill.inset(0.5), (pill.h * 0.5 - 0.5).max(1.0), 1.0, Color::rgb(0xffffff).with_alpha(55));
            }
            let color = if active { ink(self.accent) } else if self.hover(part) { TEXT } else { MUTED };
            self.c.text_center(if active { LABEL.bold() } else { LABEL }, part, color, name);
            self.hits.push(Hit { r: part, t: Target::Choice(id.into(), k as i32) });
        }
    }

    /// Sleek capsule toggle with a glowing status dot when active.
    pub fn modern_switch(&mut self, id: &'static str, r: Rect) {
        let on = self.model.plain(id) > 0.5;
        let hover = self.hover(r);
        let rad = r.h * 0.5;
        let bg = if on { self.accent.with_alpha(48) } else if hover { Color::rgb(0x232833) } else { GLASS_WELL };
        let edge = if on { self.accent.with_alpha(190) } else { GLASS_EDGE };
        self.c.fill_rrect(r, rad, bg);
        self.c.stroke_rrect(r.inset(0.5), (rad - 0.5).max(1.0), 1.0, edge);
        let dot_r = 3.2;
        let dot_x = r.x + 11.0;
        if on {
            self.c.fill_circle(dot_x, r.cy(), 5.5, self.accent.with_alpha(65));
        }
        self.c.fill_circle(dot_x, r.cy(), dot_r, if on { self.accent } else { MUTED.with_alpha(120) });
        let color = if on { TEXT } else if hover { TEXT } else { MUTED };
        let name = self.param(id).name;
        self.c.text_center(if on { LABEL.bold() } else { LABEL }, Rect::new(r.x + 14.0, r.y, (r.w - 18.0).max(1.0), r.h), color, name);
        self.hits.push(Hit { r, t: Target::Choice(id.into(), i32::from(!on)) });
    }

    /// Column `k` of a picture that shows a [`History`], on whole pixels.
    pub fn column(&self, r: Rect, k: usize) -> (f32, f32) {
        let edge = |k: usize| ((r.x + r.w * k as f32 / History::LEN as f32) * self.c.scale).round() / self.c.scale;
        (edge(k), edge(k + 1) - edge(k))
    }

    /// A level line across a picture, its number at the left.
    pub fn grid(&mut self, r: Rect, y: f32, label: &str) {
        self.c.line(r.x, y, r.right(), y, 1.0, EDGE.with_alpha(110));
        self.c.text(Font::new(10), r.x + 5.0, y - 13.0, MUTED.with_alpha(170), label);
    }

    /// The knob of setting `id` centred at (`x`, `y`): its name over it, its value under it.
    pub fn knob(&mut self, id: &'static str, x: f32, y: f32, r: f32) { self.knob_as(id, self.param(id).name, x, y, r); }

    /// `knob` under a shorter name, where its place says the rest.
    pub fn knob_as(&mut self, id: &'static str, name: &str, x: f32, y: f32, r: f32) {
        let param = self.param(id);
        let area = Rect::new(x - r - 12.0, y - r - 20.0, 2.0 * r + 24.0, 2.0 * r + 42.0);
        let target = Target::Knob(id.into());
        let pressed = self.state.pressed.as_ref() == Some(&target);
        let state = State { hover: self.hover(area), pressed, ..State::NORMAL };
        lemon::dial(self.c, x, y, r, (r / 7.0).max(2.5), self.model.norm(id), param.halfway(), self.accent, state);
        self.c.text_center(NAME, Rect::new(x - 52.0, y - r - 21.0, 104.0, 15.0), MUTED, name);
        let value = self.model.text(id);
        self.c.text_center(NAME.bold(), Rect::new(x - 52.0, y + r + 6.0, 104.0, 16.0), TEXT, &value);
        self.hits.push(Hit { r: area, t: target });
    }

    /// Knobs side by side between `from` and `to`.
    pub fn row(&mut self, ids: &[&'static str], from: f32, to: f32, y: f32, r: f32) {
        let each = (to - from) / ids.len() as f32;
        for (k, id) in ids.iter().enumerate() { self.knob(id, from + (k as f32 + 0.5) * each, y, r); }
    }

    /// The names of setting `id` side by side in `r`, the one it stands on lit.
    pub fn choice(&mut self, id: &'static str, r: Rect) {
        let Scale::Names(names) = self.param(id).scale else { return };
        let now = self.model.plain(id).round() as usize;
        self.c.fill_rrect(r, 6.0, WELL);
        let each = r.w / names.len() as f32;
        for (k, name) in names.iter().enumerate() {
            let part = Rect::new(r.x + k as f32 * each, r.y, each, r.h);
            if k == now { self.c.fill_rrect(part.inset(2.0), 4.5, self.accent); }
            let color = if k == now { ink(self.accent) } else if self.hover(part) { TEXT } else { MUTED };
            self.c.text_center(if k == now { NAME.bold() } else { NAME }, part, color, name);
            self.hits.push(Hit { r: part, t: Target::Choice(id.into(), k as i32) });
        }
    }

    /// `choice` with the setting's name over it.
    pub fn titled(&mut self, id: &'static str, r: Rect) {
        let name = self.param(id).name;
        self.c.text_center(NAME, Rect::new(r.x, r.y - 18.0, r.w, 15.0), MUTED, name);
        self.choice(id, r);
    }

    /// A needle over a scale of `marks`, the first at the left: small values get the most room.
    pub fn needle(&mut self, r: Rect, marks: &[i32], value: f32) {
        let most = *marks.last().unwrap_or(&1) as f32;
        self.c.fill_rect_gradient(r, Color::rgb(0xf6eedb), Color::rgb(0xe6d9bb), 8.0);
        self.c.stroke_rrect(r.inset(0.5), 7.5, 1.0, EDGE);
        let (x, y, long) = (r.cx(), r.bottom() + r.h * 0.12, r.h * 0.88);
        let at = |v: f32, far: f32| {
            let turn = ((v / most).clamp(0.0, 1.0).powf(0.62) - 0.5) * 1.14;
            (x + far * turn.sin(), y - far * turn.cos())
        };
        let black = Color::rgb(0x2a2620);
        let arc: Vec<_> = (0..=40).map(|k| at(most * (k as f32 / 40.0).powf(1.0 / 0.62), long * 0.86)).collect();
        self.c.polyline(&arc, 1.5, black);
        for mark in marks {
            let ((ax, ay), (bx, by), (tx, ty)) = (at(*mark as f32, long * 0.86), at(*mark as f32, long * 0.93), at(*mark as f32, long * 1.01));
            self.c.line(ax, ay, bx, by, 1.5, black);
            self.c.text_center(Font::new(10), Rect::new(tx - 14.0, ty - 7.0, 28.0, 13.0), black, &mark.to_string());
        }
        let (tip, foot) = (at(value, long * 0.92), at(value, r.h * 0.13));
        self.c.push_clip(r);
        self.c.line(foot.0, foot.1, tip.0, tip.1, 2.0, Color::rgb(0xb3322a));
        self.c.pop_clip();
    }

    /// Setting `id` as a button that is lit while it is on.
    pub fn switch(&mut self, id: &'static str, r: Rect) {
        let on = self.model.plain(id) > 0.5;
        let hover = self.hover(r);
        self.c.fill_rrect(r, 6.0, if on { self.accent } else if hover { EDGE } else { WELL });
        let color = if on { ink(self.accent) } else if hover { TEXT } else { MUTED };
        let name = self.param(id).name;
        self.c.text_center(if on { NAME.bold() } else { NAME }, r, color, name);
        self.hits.push(Hit { r, t: Target::Choice(id.into(), i32::from(!on)) });
    }
}

/// What can be read on `face`.
fn ink(face: Color) -> Color {
    if 3 * u32::from(face.r) + 6 * u32::from(face.g) + u32::from(face.b) > 1150 { Color::rgb(0x14161a) } else { Color::rgb(0xffffff) }
}

/// The last seconds of a level and a gain, a column at a time. The sound writes it without ever waiting.
pub struct History { next: AtomicU32, columns: [AtomicU32; History::LEN] }

impl Default for History {
    fn default() -> Self { History { next: AtomicU32::new(0), columns: std::array::from_fn(|_| AtomicU32::new(1 << 15)) } }
}

impl History {
    pub const LEN: usize = 304;

    /// A level up to 2, and a gain from 0 to 1.
    pub fn push(&self, level: f32, gain: f32) {
        let part = |v: f32| (v.clamp(0.0, 1.999) * 32768.0) as u32;
        let at = self.next.load(Relaxed);
        self.columns[at as usize % Self::LEN].store(part(level) << 16 | part(gain), Relaxed);
        self.next.store((at + 1) % Self::LEN as u32, Relaxed);
    }

    /// The columns, the oldest first.
    pub fn read(&self) -> impl Iterator<Item = (f32, f32)> {
        let from = self.next.load(Relaxed) as usize;
        (0..Self::LEN).map(move |k| {
            let v = self.columns[(from + k) % Self::LEN].load(Relaxed);
            ((v >> 16) as f32 / 32768.0, (v & 0xffff) as f32 / 32768.0)
        })
    }
}

/// Signed two-channel dB history for scrolling meters and curves (0.01 dB resolution, lock-free).
pub struct Trace { next: AtomicU32, columns: [AtomicU32; History::LEN] }

impl Default for Trace {
    fn default() -> Self {
        let zero = ((-9600i16 as u16) as u32) << 16;
        Trace { next: AtomicU32::new(0), columns: std::array::from_fn(|_| AtomicU32::new(zero)) }
    }
}

impl Trace {
    pub fn push_db(&self, a_db: f32, b_db: f32) {
        let pack = |v: f32| ((v.clamp(-120.0, 48.0) * 100.0).round() as i16) as u16 as u32;
        let at = self.next.load(Relaxed);
        self.columns[at as usize % History::LEN].store(pack(a_db) << 16 | pack(b_db), Relaxed);
        self.next.store((at + 1) % History::LEN as u32, Relaxed);
    }

    pub fn read(&self) -> impl Iterator<Item = (f32, f32)> {
        let from = self.next.load(Relaxed) as usize;
        (0..History::LEN).map(move |k| {
            let v = self.columns[(from + k) % History::LEN].load(Relaxed);
            (f32::from((v >> 16) as u16 as i16) / 100.0, f32::from(v as u16 as i16) / 100.0)
        })
    }
}
