// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A table full of things to strike. Each of them shines when it is heard, and can be played where it lies: from left to
//! right its different sounds, lower down harder. Under the table stands what it is that was struck last, or that the
//! pointer is on, with a key for each of its sounds.
//!
//! The pictures are photographs on black, as those of [`super::stand`], and some of them can be chosen: then they are what
//! the upper keys play.

use aq_ui::{AqAct, AqMouse, AqPaint};
use os_ui::{Canvas, Font, Rect};

use super::scene::{self, clear, rgb};
use super::stand::{add, foot};

/// One thing on the table.
pub struct Thing {
    pub name: &'static str,
    pub photo: &'static [u8],
    /// Where its middle is, from 0 to 1 across and down, and how large it is for the height of the table.
    pub at: (f32, f32, f32),
    /// Its sounds from left to right, each with the key that plays it.
    pub sounds: &'static [(u8, &'static str)],
    /// The step of the setting `chosen` that puts it under the upper keys.
    pub choice: Option<i32>,
}

pub struct Table {
    pub things: &'static [Thing],
    /// The setting that says which of those that can be chosen is.
    pub chosen: Option<&'static str>,
    /// The colours of the room above and of the table.
    pub colors: (u32, u32),
}

/// How high the strip under the table is.
const STRIP: f32 = 34.0;

fn font() -> Font { Font::new(13).bold() }

impl Table {
    fn place(&self, r: Rect, k: usize) -> Rect {
        let (x, y, size) = self.things[k].at;
        let (w, h) = (r.w, r.h - STRIP);
        Rect::new(r.x + x * w - 0.5 * size * h, r.y + y * h - 0.5 * size * h, size * h, size * h)
    }

    /// What lies at a place: of two that overlap, the one whose middle is nearer.
    fn at(&self, r: Rect, x: f32, y: f32) -> Option<usize> {
        let off = |k: usize| { let q = self.place(r, k); ((x - q.cx()) / q.w).hypot((y - q.cy()) / q.h) };
        (0..self.things.len()).filter(|k| off(*k) < 0.5).min_by(|a, b| off(*a).total_cmp(&off(*b)))
    }

    /// Where the sounds of a thing are written.
    fn chips(&self, r: Rect, k: usize, mut wide: impl FnMut(&str) -> f32) -> Vec<Rect> {
        let width: Vec<f32> = self.things[k].sounds.iter().map(|s| wide(s.1) + 26.0).collect();
        let mut x = r.right() - 16.0 - width.iter().map(|w| w + 6.0).sum::<f32>();
        width.into_iter().map(|w| { x += w + 6.0; Rect::new(x - w, r.bottom() - STRIP + 5.0, w, 24.0) }).collect()
    }

    fn chosen(&self, step: impl Fn(&str) -> f32) -> Option<usize> {
        let step = step(self.chosen?).round() as i32;
        self.things.iter().position(|t| t.choice == Some(step))
    }
}

/// What was struck last.
fn last(show: &[f32], t: &Table) -> usize { (show.get(2).copied().unwrap_or(0.0).max(0.0) as usize).min(t.things.len() - 1) }

pub fn draw(p: &mut AqPaint, t: &'static Table) {
    let r = p.plot;
    let show = p.telemetry.curve(0);
    let chosen = t.chosen(|id| p.plain(id));
    let level = |k: usize| show.get(4 + k).map_or(0.0, |v| v.clamp(0.0, 1.2));
    p.still(chosen, |c, r| {
        let (room, top) = t.colors;
        scene::room(c, r, room, 0x050505, (r.cx(), r.y - 40.0, 0.70 * r.w, clear(0xffb56a, 0.20)));
        // The table: its far edge, and the light of the lamp on it.
        let edge = r.y + 0.34 * (r.h - STRIP);
        c.fill_rect_gradient(Rect::new(r.x, edge, r.w, r.bottom() - edge), clear(top, 0.55), clear(top, 0.10), 0.0);
        c.fill_radial(Rect::new(r.cx() - 0.46 * r.w, edge + 4.0, 0.92 * r.w, 1.1 * (r.h - STRIP)), clear(0xffc98a, 0.13), clear(0xffc98a, 0.0));
        scene::vignette(c, r, 0.62);
        for (k, thing) in t.things.iter().enumerate() {
            let q = t.place(r, k);
            // Its shadow lies where it touches the table.
            let (x, y, wide) = foot(thing.photo);
            let wide = (wide + 0.16) * q.w;
            c.fill_radial(Rect::new(q.x + x * q.w - 0.5 * wide, q.y + (y - 0.065) * q.h, wide, 0.13 * q.h), clear(0x000000, 0.72), clear(0x000000, 0.0));
            // What the upper keys do not play now stands in the dark.
            let light = if thing.choice.is_none() || chosen == Some(k) { 0.66 } else { 0.24 };
            add(c, q, thing.photo, light, false);
        }
        c.fill_rect_gradient(Rect::new(r.x, r.bottom() - STRIP, r.w, STRIP), clear(0x07080a, 0.60), clear(0x040506, 0.95), 0.0);
        c.line(r.x, r.bottom() - STRIP, r.right(), r.bottom() - STRIP, 1.0, clear(0xffffff, 0.07));
    });
    for (k, thing) in t.things.iter().enumerate() {
        let loud = level(k);
        if loud < 0.004 { continue; }
        let q = t.place(r, k);
        scene::glow(p.c, q.cx(), q.cy(), 0.66 * q.w, clear(0xffb868, 0.26 * loud.sqrt()));
        add(p.c, q, thing.photo, 0.62 * loud.sqrt().min(1.0), false);
    }
    let hot = p.mouse.and_then(|(x, y)| if y < r.bottom() - STRIP { t.at(r, x, y) } else { None });
    if let Some(k) = hot.filter(|k| level(*k) < 0.05) { let q = t.place(r, k); add(p.c, q, t.things[k].photo, 0.22, false); }
    // Of what is under the pointer, or was struck last.
    let k = hot.unwrap_or(last(&show, t));
    let white = p.ink(rgb(0xffffff));
    p.c.text(Font::new(19).bold(), r.x + 18.0, r.bottom() - STRIP + 6.0, white, t.things[k].name);
    let c = &mut *p.c;
    let chips = t.chips(r, k, |s| c.text_width(font(), s));
    for (q, (_, name)) in chips.into_iter().zip(t.things[k].sounds) {
        let over = p.mouse.is_some_and(|m| q.contains(m.0, m.1));
        c.fill_rrect(q, 12.0, white.with_alpha(if over { 34 } else { 14 }));
        let w = c.text_width(font(), name);
        c.text(font(), q.cx() - 0.5 * w, q.y + 4.0, white.with_alpha(if over { 255 } else { 180 }), name);
    }
}

pub fn act(a: &mut AqAct, t: &'static Table) {
    if !matches!(a.mouse, AqMouse::Press { .. }) { return; }
    let r = a.plot;
    if a.y >= r.bottom() - STRIP {
        let k = last(&a.telemetry.curve(0), t);
        let measure = Canvas::new(1, 1, 1.0).ok().map(std::cell::RefCell::new);
        let wide = |s: &str| measure.as_ref().map_or(7.0 * s.len() as f32, |c| c.borrow_mut().text_width(font(), s));
        if let Some(n) = t.chips(r, k, wide).iter().position(|q| q.contains(a.x, a.y)) { a.play = Some((t.things[k].sounds[n].0, 0.85)); }
        return;
    }
    let Some(k) = t.at(r, a.x, a.y) else { return };
    let thing = &t.things[k];
    if let (Some(id), Some(step)) = (t.chosen, thing.choice) { a.set.push((id, step)); }
    let q = t.place(r, k);
    let n = thing.sounds.len();
    if n == 0 { return; }
    let sound = (((a.x - q.x) / q.w).clamp(0.0, 0.999) * n as f32) as usize;
    a.play = Some((thing.sounds[sound].0, 0.45 + 0.55 * ((a.y - q.y) / q.h).clamp(0.0, 1.0)));
}
