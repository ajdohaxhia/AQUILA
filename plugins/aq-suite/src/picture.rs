// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the windows of the effects are made of: machines seen from the front and lit from above, and handles the mouse
//! takes. A handle says its name and value while it is under the mouse or in the hand, and is silent otherwise: what has a
//! knob below is not written a second time. Everything is drawn here, in lines and shades; no photograph.

use aq_ui::control::Scale;
use aq_ui::lemon_small_fx::view::{Hit, Target};
use aq_ui::{AqAct, AqMouse, AqPaint, Param};
use os_ui::{Canvas, Color, Font, Rect};
use std::f32::consts::{PI, TAU};

pub use crate::kit::scene::{clear, glow, handle, rgb, shadow, tick};

/// What lies under a picture.
pub const INK: u32 = 0x0a0c10;
const CREAM: u32 = 0xf3e3bd;

// ------------------------------------------------------------------------------------------------------ the handles

fn most(p: &Param) -> i32 {
    match p.scale { Scale::Even { steps, .. } => steps as i32, Scale::Ratio { .. } => 600, Scale::Names(n) => n.len() as i32 - 1 }
}

/// The step of a setting that is closest to `value`.
pub fn step_of(p: &Param, value: f32) -> i32 {
    let at = match p.scale {
        Scale::Even { min, max, steps, .. } => (value - min) / (max - min) * steps as f32,
        Scale::Ratio { min, max, .. } => (value.max(1e-9) / min).ln() / (max / min).ln() * 600.0,
        Scale::Names(_) => value,
    };
    (at.round() as i32).clamp(0, most(p))
}

/// Reads a setting by its id, in its own unit.
pub type Value<'a> = &'a dyn Fn(&str) -> f32;

fn of<'a>(defs: &'static [Param], id: &str) -> &'a Param { defs.iter().find(|p| p.id == id).unwrap_or_else(|| panic!("no setting {id}")) }

/// A setting along one way of a picture: where two of its values stand, `(pixel, value)`.
#[derive(Clone, Copy, Debug)]
pub struct Way { pub id: &'static str, from: (f32, f32), to: (f32, f32), ratio: bool }

impl Way {
    pub fn new(id: &'static str, from: (f32, f32), to: (f32, f32)) -> Self { Way { id, from, to, ratio: false } }
    /// Where equal ways are equal ratios, as for frequencies and times.
    pub fn ratio(id: &'static str, from: (f32, f32), to: (f32, f32)) -> Self { Way { id, from, to, ratio: true } }

    pub fn place(&self, value: f32) -> f32 {
        let ((a, low), (b, high)) = (self.from, self.to);
        let t = if self.ratio { (value.max(1e-9) / low).ln() / (high / low).ln() } else { (value - low) / (high - low) };
        a + (b - a) * t.clamp(0.0, 1.0)
    }

    pub fn value(&self, place: f32) -> f32 {
        let ((a, low), (b, high)) = (self.from, self.to);
        let t = ((place - a) / (b - a)).clamp(0.0, 1.0);
        if self.ratio { low * (high / low).powf(t) } else { low + (high - low) * t }
    }
}

/// What the mouse takes: a place, and the settings it moves from side to side and up and down.
#[derive(Clone, Copy, Debug)]
pub struct Grip { pub x: f32, pub y: f32, pub across: Option<Way>, pub up: Option<Way>, /// In the second colour of the window.
    pub second: bool }

impl Grip {
    pub fn across(way: Way, y: f32, v: Value) -> Self { Grip { x: way.place(v(way.id)), y, across: Some(way), up: None, second: false } }
    pub fn up(way: Way, x: f32, v: Value) -> Self { Grip { x, y: way.place(v(way.id)), across: None, up: Some(way), second: false } }
    pub fn both(across: Way, up: Way, v: Value) -> Self { Grip { x: across.place(v(across.id)), y: up.place(v(up.id)), across: Some(across), up: Some(up), second: false } }
    pub fn second(self) -> Self { Grip { second: true, ..self } }
    fn ways(&self) -> impl Iterator<Item = (bool, Way)> { [(true, self.across), (false, self.up)].into_iter().filter_map(|(a, w)| w.map(|w| (a, w))) }
}

const REACH: f32 = 17.0;

fn nearest(grips: &[Grip], x: f32, y: f32) -> Option<usize> {
    grips.iter().enumerate().map(|(k, g)| (k, (g.x - x).hypot(g.y - y))).filter(|g| g.1 < REACH).min_by(|a, b| a.1.total_cmp(&b.1)).map(|g| g.0)
}

/// What the mouse does with the handles of a window: drag, the wheel, and a double click that puts them back.
pub fn act(a: &mut AqAct, defs: &'static [Param], grips: impl Fn(Rect, Value) -> Vec<Grip>) {
    let model = a.model;
    let all = grips(a.plot, &|id| of(defs, id).value(model.plain(id).round() as i32));
    match a.mouse {
        AqMouse::Press { double } => {
            *a.hand = [0; 4];
            let Some(k) = nearest(&all, a.x, a.y) else { return };
            if double { for (_, w) in all[k].ways() { a.set.push((w.id, of(defs, w.id).start)); } }
            else { *a.hand = [k as i32 + 1, (16.0 * (a.x - all[k].x)) as i32, (16.0 * (a.y - all[k].y)) as i32, 0]; }
        }
        AqMouse::Drag if a.hand[0] > 0 => {
            let Some(g) = all.get(a.hand[0] as usize - 1) else { return };
            for (across, w) in g.ways() {
                let at = if across { a.x - a.hand[1] as f32 / 16.0 } else { a.y - a.hand[2] as f32 / 16.0 };
                a.set.push((w.id, step_of(of(defs, w.id), w.value(at))));
            }
        }
        AqMouse::Wheel(n) => {
            let Some(w) = nearest(&all, a.x, a.y).and_then(|k| all[k].up.or(all[k].across)) else { return };
            let (p, now) = (of(defs, w.id), model.plain(w.id).round() as i32);
            let by = (n * (most(p) as f32 / 40.0).max(1.0)).round() as i32;
            a.set.push((w.id, (now + by).clamp(0, most(p))));
        }
        _ => {}
    }
}

/// Steps that are on or off, kept as the bits of one number: a press turns one over, and a drag makes the others like it.
#[derive(Clone, Copy, Debug)]
pub struct Pads { pub id: &'static str, pub r: Rect, pub many: usize }

impl Pads {
    pub fn pad(&self, k: usize) -> Rect {
        let (w, beat) = ((self.r.w - 3.0 * ((self.many - 1) / 4) as f32) / self.many as f32, (k / 4) as f32 * 3.0);
        Rect::new(self.r.x + w * k as f32 + beat + 1.0, self.r.y, w - 2.0, self.r.h)
    }

    pub fn at(&self, x: f32, y: f32) -> Option<usize> { (0..self.many).find(|k| self.pad(*k).outset(1.0).contains(x, y)) }

    /// Whether the mouse was for them. `slot` tells several rows of a window apart.
    pub fn act(&self, a: &mut AqAct, slot: i32) -> bool {
        let bits = a.model.plain(self.id).round() as i32;
        match a.mouse {
            AqMouse::Press { .. } => {
                let Some(k) = self.at(a.x, a.y) else { return false };
                *a.hand = [-slot, 1 - (bits >> k & 1), 0, 0];
                a.set.push((self.id, bits ^ 1 << k));
                true
            }
            AqMouse::Drag if a.hand[0] == -slot => {
                if let Some(k) = self.at(a.x, self.r.cy()).filter(|k| bits >> k & 1 != a.hand[1]) { a.set.push((self.id, bits ^ 1 << k)); }
                true
            }
            _ => false,
        }
    }

    /// `now`: the step that sounds.
    pub fn draw(&self, p: &mut AqPaint, ink: Color, now: Option<usize>) {
        let bits = p.plain(self.id).round() as i32;
        let hot = p.mouse.and_then(|m| self.at(m.0, m.1));
        for k in 0..self.many {
            let (q, on, here) = (self.pad(k), bits >> k & 1 == 1, now == Some(k));
            if on && here { glow(p.c, q.cx(), q.cy(), 1.1 * q.w, ink.with_alpha(120)); }
            p.c.fill_rrect(q, 3.0, if on { ink.shade(if here { 0.45 } else { -0.18 }) } else { clear(0xffffff, if here { 0.24 } else if hot == Some(k) { 0.16 } else { 0.08 }) });
            if on { p.c.fill_rrect(Rect::new(q.x + 2.0, q.y + 1.5, q.w - 4.0, 2.0), 1.0, clear(0xffffff, 0.35)); }
        }
    }
}

/// Paints the handles, and beside the one that is under the mouse or in the hand what it is.
pub fn hold(p: &mut AqPaint, grips: &[Grip]) {
    let held = p.hand.map_or(0, |h| h[0]);
    let hot = if held > 0 { Some(held as usize - 1) } else { p.mouse.and_then(|m| nearest(grips, m.0, m.1)) };
    for (k, g) in grips.iter().enumerate() {
        let ink = p.ink(if g.second { p.secondary } else { p.accent });
        handle(p.c, g.x, g.y, 6.5, ink, hot == Some(k));
        for (_, w) in g.ways() { p.params.push(Hit { r: Rect::new(g.x - 13.0, g.y - 13.0, 26.0, 26.0), t: Target::Knob(w.id.to_string()) }); }
    }
    let Some(g) = hot.and_then(|k| grips.get(k)) else { return };
    let said: Vec<String> = g.ways().map(|(_, w)| format!("{} {}", of(p.spec.params, w.id).name, p.text(w.id))).collect();
    say(p, g.x, g.y, &said.join("   "));
}

/// A word over a place, inside the picture.
pub fn say(p: &mut AqPaint, x: f32, y: f32, words: &str) {
    let f = Font::new(11).bold();
    let (w, r) = (p.c.text_width(f, words) + 18.0, p.plot);
    let above = y - 34.0 >= r.y;
    let tag = Rect::new((x - 0.5 * w).clamp(r.x + 2.0, (r.right() - w - 2.0).max(r.x + 2.0)), if above { y - 34.0 } else { y + 14.0 }, w, 20.0);
    p.c.fill_rrect(tag, 10.0, clear(INK, 0.92));
    p.c.stroke_rrect(tag, 10.0, 1.0, clear(0xffffff, 0.22));
    p.c.text_center(f, tag, rgb(0xffffff), words);
}

/// A window that is switched off is dark.
pub fn asleep(p: &mut AqPaint) { if p.bypassed { let r = p.plot; p.c.fill_rrect(r, 8.0, clear(INK, 0.55)); } }

/// How loud it comes out, in dBFS, and how loud it went in.
pub fn levels(p: &AqPaint) -> (f32, f32) {
    let db = |(l, r): (f32, f32)| 20.0 * l.max(r).max(1e-6).log10();
    (db(p.telemetry.input_peaks()), db(p.telemetry.output_peaks()))
}

/// Time from left to right: how much of it is seen, and how long a beat of the song is, in ms.
#[derive(Clone, Copy)]
pub struct Line { pub r: Rect, pub whole: f32, pub beat: f32 }

impl Line {
    /// As long as `many` echoes, in whole beats: `sync` is how many beats one takes and `now` how long it is; without it a beat is
    /// half a second.
    pub fn beats(r: Rect, many: f32, sync: f64, now: f32) -> Self {
        let beat = if sync > 0.0 { (now / sync as f32).clamp(60.0, 3_000.0) } else { 500.0 };
        Line { r, whole: (many * now / beat - 0.01).ceil().clamp(2.0, 16.0) * beat, beat }
    }

    pub fn x(&self, ms: f32) -> f32 { self.r.x + self.r.w * (ms / self.whole).clamp(0.0, 1.0) }

    /// The ground, with the number of every beat where the echoes follow them.
    pub fn paper(&self, c: &mut Canvas, numbers: bool) {
        c.fill_rrect(self.r, 6.0, clear(INK, 0.6));
        for k in 0..(self.whole / self.beat).round() as usize {
            let x = self.x(k as f32 * self.beat);
            if k > 0 { c.line(x, self.r.y + 4.0, x, self.r.bottom() - 4.0, 1.0, clear(0xffffff, if k % 4 == 0 { 0.16 } else { 0.08 })); }
            if numbers { c.text(Font::new(10), x + 4.0, self.r.y + 3.0, clear(0xffffff, 0.35), &(k + 1).to_string()); }
        }
    }
}

/// What an effect says it is doing now, where it says anything; otherwise what its knob says.
pub fn now(p: &AqPaint, slot: usize, or: f32) -> f32 { p.telemetry.extra_readout(slot).filter(|v| v.is_finite() && *v > 1.0).unwrap_or(or) }

/// Numbers that are the same every time a picture is painted.
pub fn dice(seed: u64) -> aq_dsp::math::Rng { aq_dsp::math::Rng::new(seed) }

// ------------------------------------------------------------------------------------------------------ the machines

fn turned(x: f32, y: f32, r: f32, a: f32) -> (f32, f32) { (x + r * a.cos(), y + r * a.sin()) }

/// A plate of dark metal.
pub fn plate(c: &mut Canvas, r: Rect, color: u32) {
    shadow(c, r, 8.0, 5.0, 0.5);
    c.fill_rect_gradient(r, rgb(color).shade(0.16), rgb(color).shade(-0.35), 8.0);
    for k in 0..(r.h / 3.0) as usize { let y = r.y + 1.5 + 3.0 * k as f32; c.line(r.x + 4.0, y, r.right() - 4.0, y, 0.5, clear(if k % 2 == 0 { 0xffffff } else { 0x000000 }, 0.035)); }
    c.stroke_rrect(r, 8.0, 1.0, clear(0xffffff, 0.10));
    c.line(r.x + 8.0, r.y + 0.8, r.right() - 8.0, r.y + 0.8, 1.0, clear(0xffffff, 0.16));
}

pub fn screw(c: &mut Canvas, x: f32, y: f32, r: f32) {
    c.fill_circle(x, y + 0.8, r + 0.6, clear(0x000000, 0.55));
    c.fill_circle(x, y, r, rgb(0x8d949c));
    c.fill_circle(x, y - 0.25 * r, 0.7 * r, clear(0xffffff, 0.22));
    let (a, b) = (turned(x, y, 0.75 * r, 0.7), turned(x, y, 0.75 * r, 0.7 + PI));
    c.line(a.0, a.1, b.0, b.1, 0.28 * r, clear(0x000000, 0.65));
}

/// A tape head, its face upwards.
pub fn head(c: &mut Canvas, x: f32, y: f32, w: f32, h: f32, lit: Option<Color>) {
    let r = Rect::new(x - 0.5 * w, y, w, h);
    shadow(c, r, 3.0, 4.0, 0.6);
    c.fill_rect_gradient(r, rgb(0xd9dee4), rgb(0x59616a), 3.0);
    c.fill_rect(Rect::new(x - 0.5, y + 1.0, 1.0, h - 2.0), clear(0x000000, 0.55));
    c.fill_rrect(Rect::new(r.x + 1.5, r.y + 1.0, w - 3.0, 1.6), 0.8, clear(0xffffff, 0.7));
    if let Some(ink) = lit { glow(c, x, y, 1.1 * w, ink.with_alpha(120)); c.fill_circle(x, y + h - 4.0, 1.7, ink); }
}

/// A meter with a needle and a lamp behind its paper, `db` above or below the 0 of its scale.
pub fn vu(c: &mut Canvas, r: Rect, db: f32, name: &str) {
    shadow(c, r, 7.0, 6.0, 0.6);
    c.fill_rect_gradient(r, rgb(0x2b2f36), rgb(0x101216), 7.0);
    let face = Rect::new(r.x + 5.0, r.y + 5.0, r.w - 10.0, r.h - 10.0);
    c.fill_rect_gradient(face, rgb(0xe9cf96), rgb(0xf9ecc9), 4.0);
    c.push_clip(face);
    glow(c, face.cx(), face.bottom() + 0.1 * face.h, 0.95 * face.h, clear(0xffffff, 0.55));
    let (x, y) = (face.cx(), face.bottom() + 0.42 * face.h);
    let long = (1.14 * face.h).min(0.80 * face.w);
    let half = (0.37 * face.w / long).min(0.98).asin();
    // The scale is even in volts, as on a real one.
    let angle = |db: f32| { let t = (10f32.powf(db / 20.0) / 10f32.powf(3.0 / 20.0)).clamp(0.0, 1.06); -0.5 * PI - half + 2.0 * half * t };
    let (black, red) = (rgb(0x2a2018), rgb(0xb3261e));
    c.arc(x, y, long, angle(-60.0), angle(0.0) - angle(-60.0), 1.3, black);
    c.arc(x, y, long, angle(0.0), angle(3.0) - angle(0.0), 3.4, red);
    for (at, big) in [(-20.0, true), (-10.0, true), (-7.0, false), (-5.0, true), (-3.0, true), (-2.0, false), (-1.0, false), (0.0, true), (1.0, false), (2.0, false), (3.0, true)] {
        let (a, ink) = (angle(at), if at > -0.1 { red } else { black });
        let (p, q) = (turned(x, y, long, a), turned(x, y, long + if big { 6.0 } else { 3.5 }, a));
        c.line(p.0, p.1, q.0, q.1, if big { 1.3 } else { 0.9 }, ink);
        if big { let t = turned(x, y, long + 12.5, a); c.text_center(Font::new(8).bold(), Rect::new(t.0 - 12.0, t.1 - 5.0, 24.0, 10.0), ink, &if at > 0.1 { format!("+{at:.0}") } else { format!("{:.0}", f32::abs(at)) }); }
    }
    c.text_center(Font::new(10).bold(), Rect::new(face.x, face.y + 0.56 * face.h, face.w, 12.0), clear(0x2a2018, 0.75), name);
    let a = angle(db.clamp(-60.0, 4.5));
    let (from, to) = (turned(x, y, 0.35 * long, a), turned(x, y, long + 3.0, a));
    c.line(from.0 + 2.0, from.1 + 2.5, to.0 + 2.0, to.1 + 2.5, 1.6, clear(0x000000, 0.18));
    c.line(from.0, from.1, to.0, to.1, 1.5, rgb(0x16110d));
    c.pop_clip();
    // The glass.
    c.fill_polygon(&[(face.x, face.y), (face.x + 0.46 * face.w, face.y), (face.x + 0.22 * face.w, face.bottom()), (face.x, face.bottom())], clear(0xffffff, 0.09));
    c.stroke_rrect(face, 4.0, 1.2, clear(0x000000, 0.55));
    c.stroke_rrect(r, 7.0, 1.0, clear(0xffffff, 0.14));
}

fn white(n: i32) -> bool { !matches!(n.rem_euclid(12), 1 | 3 | 6 | 8 | 10) }
fn whites(from: i32, to: i32) -> i32 { (from..to).filter(|n| white(*n)).count() as i32 }

/// Where a key stands on a keyboard whose first and last keys are white, and whether it is a black one.
pub fn key_at(r: Rect, first: i32, last: i32, n: i32) -> (Rect, bool) {
    let each = r.w / whites(first, last + 1) as f32;
    let x = r.x + each * whites(first, n) as f32;
    if white(n) { (Rect::new(x, r.y, each, r.h), false) } else { (Rect::new(x - 0.30 * each, r.y, 0.60 * each, 0.60 * r.h), true) }
}

pub fn key_under(r: Rect, first: i32, last: i32, x: f32, y: f32) -> Option<i32> {
    if !r.contains(x, y) { return None; }
    let on = |black: bool| (first..=last).find(|n| white(*n) != black && key_at(r, first, last, *n).0.contains(x, y));
    on(true).or_else(|| on(false))
}

/// A keyboard, with a light on the keys that `lit` names.
pub fn keyboard(c: &mut Canvas, r: Rect, first: i32, last: i32, lit: &dyn Fn(i32) -> Option<Color>) {
    shadow(c, r, 3.0, 6.0, 0.6);
    for n in (first..=last).filter(|n| white(*n)) {
        let k = key_at(r, first, last, n).0;
        let k = Rect::new(k.x + 0.5, k.y, k.w - 1.0, k.h);
        c.fill_rect_gradient(k, rgb(0xd7d5cf), rgb(0xf6f4ee), 2.0);
        if let Some(ink) = lit(n) { c.fill_rect_gradient(k, ink.with_alpha(70), ink.with_alpha(215), 2.0); }
        c.fill_rect_gradient(Rect::new(k.x, k.y, k.w, 0.12 * k.h), clear(0x000000, 0.40), clear(0x000000, 0.0), 0.0);
    }
    for n in (first..=last).filter(|n| !white(*n)) {
        let k = key_at(r, first, last, n).0;
        c.fill_rrect(Rect::new(k.x + 1.0, k.y, k.w, k.h + 2.5), 2.0, clear(0x000000, 0.45));
        c.fill_rect_gradient(k, rgb(0x2c2f34), rgb(0x0c0d0f), 2.0);
        c.fill_rect_gradient(Rect::new(k.x + 1.5, k.y, k.w - 3.0, k.h - 5.0), clear(0xffffff, 0.04), clear(0xffffff, 0.17), 1.5);
        if let Some(ink) = lit(n) { c.fill_rect_gradient(k, ink.with_alpha(90), ink.with_alpha(230), 2.0); }
    }
}

/// A mouth: how far it is open and how broad it is, 0 to 1.
pub fn mouth(c: &mut Canvas, x: f32, y: f32, size: f32, open: f32, wide: f32, color: Color) {
    let (w, gap) = (size * (0.42 + 0.58 * wide), size * (0.03 + 0.50 * open));
    let (thick, n) = (size * (0.15 - 0.03 * wide), 28usize);
    let arch = |t: f32| (1.0 - (2.0 * t - 1.0).abs().powf(2.3)).max(0.0).powf(0.62);
    let line = |inner: bool, lower: bool, by: f32, from: f32, to: f32| (0..=n).map(move |k| {
        let t = from + (to - from) * k as f32 / n as f32;
        let (u, half) = (w * if inner { 0.80 } else { 1.0 }, 0.5 * gap);
        let bow = 1.0 - 0.26 * (-((t - 0.5) / 0.09).powi(2)).exp();
        let h = match (inner, lower) { (true, _) => half * arch(t), (false, false) => (half + thick * 0.85 * bow) * arch(t), (false, true) => (half + thick * 1.15) * arch(t) };
        (x + u * (t - 0.5), y + if lower { h } else { -h } + by)
    });
    let closed = |a: Vec<(f32, f32)>, b: Vec<(f32, f32)>| a.into_iter().chain(b.into_iter().rev()).collect::<Vec<_>>();
    c.fill_polygon(&closed(line(false, false, 0.05 * size, 0.0, 1.0).collect(), line(false, true, 0.07 * size, 0.0, 1.0).collect()), clear(0x000000, 0.45));
    c.fill_polygon(&closed(line(false, false, 0.0, 0.0, 1.0).collect(), line(false, true, 0.0, 0.0, 1.0).collect()), color.shade(-0.22));
    c.fill_polygon(&closed(line(true, true, 0.0, 0.0, 1.0).collect(), line(false, true, 0.0, 0.0, 1.0).collect()), color);
    c.fill_polygon(&closed(line(true, false, 0.0, 0.0, 1.0).collect(), line(true, true, 0.0, 0.0, 1.0).collect()), rgb(0x14090c));
    if gap > 0.10 * size {
        let (teeth, tongue) = ((0.24 * gap).min(0.07 * size), 0.34 * gap);
        c.fill_polygon(&closed(line(true, false, 0.0, 0.16, 0.84).collect(), line(true, false, teeth, 0.16, 0.84).collect()), clear(0xf4efe6, 0.92));
        c.fill_polygon(&closed(line(true, true, -tongue, 0.20, 0.80).collect(), line(true, true, 0.0, 0.20, 0.80).collect()), clear(0xb4545c, 0.9));
    }
    if size < 40.0 { return; }
    let shine: Vec<(f32, f32)> = (0..=10).map(|k| { let t = 0.34 + 0.32 * k as f32 / 10.0; (x + w * (t - 0.5), y + (0.5 * gap + 0.62 * thick) * arch(t)) }).collect();
    c.rounded_polyline(&shine, 0.14 * thick + 0.8, clear(0xffffff, 0.5));
}

/// Somebody who sings, from the front: the larger, the deeper they seem.
pub fn singer(c: &mut Canvas, x: f32, foot: f32, s: f32, open: f32, color: Color) {
    let oval = |u: f32, v: f32, a: f32, b: f32| (0..40).map(move |k| { let t = TAU * k as f32 / 40.0; (u + a * t.cos(), v + b * t.sin()) }).collect::<Vec<_>>();
    let head = foot - 0.74 * s;
    let body: Vec<(f32, f32)> = (0..=24).map(|k| { let t = k as f32 / 24.0; (x + s * (t - 0.5) * 1.06, foot - 0.36 * s * (PI * t).sin().max(0.0).powf(0.42)) }).chain([(x + 0.53 * s, foot), (x - 0.53 * s, foot)]).collect();
    glow(c, x, head, 0.95 * s, color.with_alpha((f32::from(color.a) * 0.18) as u8));
    c.fill_polygon(&body, color.shade(-0.55));
    c.polyline(&body[..25], 1.6, color.with_alpha(200));
    c.fill_rect(Rect::new(x - 0.095 * s, head + 0.16 * s, 0.19 * s, 0.26 * s), color.shade(-0.68));
    c.fill_polygon(&oval(x, head, 0.205 * s, 0.265 * s), color.shade(-0.5));
    c.polyline(&oval(x, head, 0.205 * s, 0.265 * s), 1.4, color.with_alpha(190));
    c.arc(x, head - 0.02 * s, 0.235 * s, PI + 0.25, PI - 0.5, 0.032 * s, color.shade(-0.1));
    for side in [-1.0f32, 1.0] { c.fill_rrect(Rect::new(x + side * 0.215 * s - 0.035 * s, head - 0.075 * s, 0.07 * s, 0.15 * s), 0.03 * s, color); }
    mouth(c, x, head + 0.125 * s, 0.17 * s, open, 0.5, color);
}

/// One window's past: whose it is, the newest row that came, and the rows, newest first, 128 to a row.
struct Past { of: usize, last: u64, rows: std::collections::VecDeque<Vec<u8>> }
static PASTS: std::sync::Mutex<Vec<Past>> = std::sync::Mutex::new(Vec::new());
const ROWS: usize = 96;

/// What has passed, newest on top: every picture with something new in it adds a row, 0 to 1 from left to right.
pub fn waterfall(p: &mut AqPaint, r: Rect, row: &[f32]) {
    let of = std::ptr::from_ref(p.telemetry) as usize;
    let print = row.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, v| (h ^ u64::from(v.to_bits())).wrapping_mul(0x0100_0000_01b3));
    let wide = row.len().max(1);
    let mut pasts = PASTS.lock().unwrap_or_else(|e| e.into_inner());
    if !pasts.iter().any(|q| q.of == of) {
        if pasts.len() >= 8 { pasts.remove(0); }
        pasts.push(Past { of, last: 0, rows: Default::default() });
    }
    let Some(past) = pasts.iter_mut().find(|q| q.of == of) else { return };
    past.rows.retain(|q| q.len() == wide);
    if past.last != print && !crate::kit::scene::held() {
        past.last = print;
        past.rows.push_front(row.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8).collect());
        past.rows.truncate(ROWS);
    }
    let (low, mid, high) = (rgb(INK), p.ink(p.accent), rgb(0xffffff));
    let shades: Vec<Color> = (0..256).map(|k| { let t = (k as f32 / 255.0).powf(1.25); if t < 0.62 { low.mix(mid, t / 0.62) } else { mid.mix(high, 0.85 * (t - 0.62) / 0.38) } }).collect();
    let mut px = vec![0u8; 4 * wide * ROWS];
    for (k, q) in px.chunks_exact_mut(4).enumerate() {
        let v = past.rows.get(k / wide).map_or(0, |row| row[k % wide]);
        let c = shades[usize::from(v)];
        // The oldest fade away.
        let c = low.mix(c, 1.0 - 0.75 * (k / wide) as f32 / ROWS as f32);
        q.copy_from_slice(&[c.r, c.g, c.b, 255]);
    }
    p.c.image_rgba(r, wide, ROWS, &px);
    p.c.stroke_rrect(r, 3.0, 1.0, clear(0xffffff, 0.10));
}

// ------------------------------------------------------------------------------------------------------- the proof

/// Every window with handles is looked at the same way: nothing overlaps, no control stands alone, and each handle moves
/// its settings in one gesture, forth and back.
#[doc(hidden)]
pub fn proof<P: crate::runtime::AqPluginMeta>(grips: impl Fn(Rect, Value) -> Vec<Grip>) {
    use aq_ui::lemon_small_fx::editor::{Btn, Extension, Mods};
    let defs = P::SPEC.params;
    let binding = aq_ui::AqBinding::new(P::SPEC, aq_ui::AqPresetBank::from_entries(P::SPEC, P::PRESETS));
    let _ = binding.editor.apply_preset(1);
    let (w, h) = binding.editor.spec.size.dims();
    for scale in [1.0f32, 1.5] {
        let mut c = Canvas::new((w as f32 * scale) as u32, (h as f32 * scale) as u32, scale).unwrap();
        let _ = binding.editor.render_view(&mut c, &binding.model());
        assert!(binding.editor.render_issues().is_empty(), "{scale}x: {:?}", binding.editor.render_issues());
    }
    let f = binding.editor.frame();
    assert!(f.issues.is_empty(), "{:?}", f.issues);
    let (rows, plot) = (f.widgets.iter().map(|w| w.row).max().unwrap_or(0) + 1, f.plot.expect("a picture"));
    for r in 0..rows { assert!(rows == 1 || f.widgets.iter().filter(|w| w.row == r).count() >= 2, "row {r} has a single control"); }
    let value = |id: &str| of(defs, id).value(binding.params.v(defs.iter().position(|p| p.id == id).unwrap()));
    let mods = Mods { ctrl: false, shift: false, alt: false };
    for k in 0..grips(plot, &value).len() {
        let g = grips(plot, &value)[k];
        assert!(plot.contains(g.x, g.y), "handle {k} is outside the picture: {g:?} {plot:?}");
        let before: Vec<f32> = g.ways().map(|(_, w)| value(w.id)).collect();
        // To the end that is further away.
        let far = |w: Way, at: f32| if (w.from.0 - at).abs() > (w.to.0 - at).abs() { w.from.0 } else { w.to.0 };
        let to = (g.across.map_or(g.x, |w| far(w, g.x)), g.up.map_or(g.y, |w| far(w, g.y)));
        let host = std::sync::Arc::new(Host::default());
        let context: std::sync::Arc<dyn crate::nih_plug::prelude::GuiContext> = host.clone();
        assert!(binding.editor.down(g.x, g.y, Btn::Left, mods, false, Some(&context)), "handle {k} is not taken");
        for n in 1..=8 { let t = n as f32 / 8.0; binding.editor.moved(g.x + (to.0 - g.x) * t, g.y + (to.1 - g.y) * t); }
        binding.editor.up(Btn::Left, Some(&context));
        for ((_, w), was) in g.ways().zip(&before) { assert!((value(w.id) - was).abs() > 1e-4, "handle {k} doesn't move {}: {was}", w.id); }
        let heard: Vec<usize> = host.0.iter().map(|n| n.load(std::sync::atomic::Ordering::Relaxed)).collect();
        assert_eq!((heard[0], heard[2]), (g.ways().count(), g.ways().count()), "handle {k}: one gesture for each setting");
        let now = grips(plot, &value)[k];
        assert!(binding.editor.down(now.x, now.y, Btn::Left, mods, true, Some(&context)));
        binding.editor.up(Btn::Left, Some(&context));
        for (_, w) in g.ways() { assert!((value(w.id) - of(defs, w.id).value(of(defs, w.id).start)).abs() < 1e-4, "a double click puts {} back", w.id); }
    }
}

/// Every tab of a window at every size: nothing overlaps, and all of its controls are there, in one row.
#[doc(hidden)]
pub fn every_tab<P: crate::runtime::AqPluginMeta>() {
    let (w, h) = P::SPEC.size.dims();
    for scale in [1.0f32, 1.25, 1.5, 2.0] {
        let binding = aq_ui::AqBinding::new(P::SPEC, aq_ui::AqPresetBank::from_entries(P::SPEC, P::PRESETS));
        let _ = binding.editor.apply_preset(0);
        let paint = || {
            let mut c = Canvas::new((w as f32 * scale).round() as u32, (h as f32 * scale).round() as u32, scale).unwrap();
            let _ = binding.editor.render_view(&mut c, &binding.model());
            binding.editor.frame()
        };
        let _ = paint();
        for (k, tab) in P::SPEC.tabs.iter().enumerate() {
            assert!(binding.editor.click_target(&aq_ui::AqTarget::Tab(k)), "{} does not open", tab.name);
            let f = paint();
            assert!(f.issues.is_empty(), "{} at {scale}x: {:#?}", tab.name, f.issues);
            let rows: Vec<_> = tab.params.iter().map(|id| f.widgets.iter().find(|w| w.id == *id).unwrap_or_else(|| panic!("{id} is not on {}", tab.name)).row).collect();
            assert!(rows.windows(2).all(|r| r[0] == r[1]), "{} at {scale}x has more than a row: {rows:?}", tab.name);
        }
    }
}

/// What a press on the picture of a window asks for: settings to move, and a key to play. The window is drawn before, at
/// both sizes, and nothing in it may overlap; `steps`: settings that are not as they are at the start.
#[doc(hidden)]
#[allow(clippy::type_complexity)]
pub fn pressed<P: crate::runtime::AqPluginMeta>(act: fn(&mut AqAct), steps: &[(&str, i32)], at: impl FnMut(Rect) -> (f32, f32)) -> (Vec<(&'static str, i32)>, Option<(u8, f32)>) {
    let mut at = at;
    let binding = aq_ui::AqBinding::new(P::SPEC, aq_ui::AqPresetBank::from_entries(P::SPEC, P::PRESETS));
    for (id, step) in steps {
        let k = P::SPEC.params.iter().position(|p| p.id == *id).unwrap_or_else(|| panic!("no setting {id}"));
        let p = &binding.params.p[k];
        let norm = crate::nih_plug::prelude::Param::preview_normalized(p, *step);
        binding.params.live.set(crate::nih_plug::prelude::Param::as_ptr(p), norm);
    }
    let (w, h) = binding.editor.spec.size.dims();
    for scale in [1.0f32, 1.5] {
        let mut c = Canvas::new((w as f32 * scale) as u32, (h as f32 * scale) as u32, scale).unwrap();
        let _ = binding.editor.render_view(&mut c, &binding.model());
        assert!(binding.editor.render_issues().is_empty(), "{scale}x: {:?}", binding.editor.render_issues());
    }
    let plot = binding.editor.frame().plot.expect("a picture");
    let ((x, y), model) = (at(plot), binding.model());
    assert!(plot.contains(x, y), "{x} {y} is outside {plot:?}");
    let (mut tail, mut hand) = (Vec::new(), [0; 4]);
    let mods = aq_ui::lemon_small_fx::editor::Mods { ctrl: false, shift: false, alt: false };
    let mut a = AqAct { mouse: aq_ui::AqMouse::Press { double: false }, x, y, mods, plot, model: &model, telemetry: &binding.telemetry, file: None, tail: &mut tail, hand: &mut hand, set: Vec::new(), tab: 0, play: None };
    act(&mut a);
    (a.set, a.play)
}

#[derive(Default)]
struct Host([std::sync::atomic::AtomicUsize; 3]);
impl crate::nih_plug::prelude::GuiContext for Host {
    fn plugin_api(&self) -> crate::nih_plug::prelude::PluginApi { crate::nih_plug::prelude::PluginApi::Clap }
    fn request_resize(&self) -> bool { true }
    unsafe fn raw_begin_set_parameter(&self, _: crate::nih_plug::prelude::ParamPtr) { self.0[0].fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
    unsafe fn raw_set_parameter_normalized(&self, _: crate::nih_plug::prelude::ParamPtr, _: f32) { self.0[1].fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
    unsafe fn raw_end_set_parameter(&self, _: crate::nih_plug::prelude::ParamPtr) { self.0[2].fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
    fn get_state(&self) -> crate::nih_plug::prelude::PluginState { crate::nih_plug::prelude::PluginState { version: String::new(), params: Default::default(), fields: Default::default() } }
    fn set_state(&self, _: crate::nih_plug::prelude::PluginState) {}
}
