// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the pictures of the instruments are made of: light, wood, metal, and strings that swing. Everything is drawn
//! here, in lines and shades; no photograph, and nothing moves that does not sound.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use aq_dsp::math::Rng;
use os_ui::{Canvas, Color, Rect};

static TICK: AtomicU32 = AtomicU32::new(0);
static HELD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A number that grows with every picture, for what swings too fast to be followed.
pub fn tick() -> f32 { (if HELD.load(Relaxed) { TICK.load(Relaxed) } else { TICK.fetch_add(1, Relaxed) } % 1_000) as f32 }

/// Two pictures of the same moment are compared only while this holds the moment.
#[doc(hidden)]
pub fn hold(on: bool) { HELD.store(on, Relaxed); }

pub(crate) fn held() -> bool { HELD.load(Relaxed) }

pub fn rgb(hex: u32) -> Color { Color::rgb(hex) }
pub fn clear(hex: u32, alpha: f32) -> Color { Color::rgb(hex).with_alpha((alpha.clamp(0.0, 1.0) * 255.0) as u8) }

/// A dark room with one lamp over `x`, `y`.
pub fn room(c: &mut Canvas, r: Rect, top: u32, bottom: u32, lamp: (f32, f32, f32, Color)) {
    c.fill_rect_gradient(r, rgb(top), rgb(bottom), 0.0);
    glow(c, lamp.0, lamp.1, lamp.2, lamp.3);
}

/// Light that fades to nothing at `radius`.
pub fn glow(c: &mut Canvas, x: f32, y: f32, radius: f32, color: Color) {
    c.fill_radial(Rect::new(x - radius, y - radius, 2.0 * radius, 2.0 * radius), color, color.with_alpha(0));
}

/// The edges of a picture fall into the dark.
pub fn vignette(c: &mut Canvas, r: Rect, much: f32) {
    c.fill_radial(Rect::new(r.x - 0.16 * r.w, r.y - 0.42 * r.h, 1.32 * r.w, 1.84 * r.h), clear(0x000000, 0.0), clear(0x000000, much));
}

/// Wood whose grain runs from left to right: `lines` of it, a little darker or lighter than what is there.
pub fn grain(c: &mut Canvas, r: Rect, lines: usize, dark: Color, light: Color, seed: u64) { grain_from(c, r, lines, dark, light, seed, |_| r.x); }

/// The same where the wood begins at another place for every height.
pub fn grain_from(c: &mut Canvas, r: Rect, lines: usize, dark: Color, light: Color, seed: u64, from: impl Fn(f32) -> f32) {
    let mut rng = Rng::new(seed);
    for _ in 0..lines {
        let y = r.y + r.h * rng.next_unit();
        let (rise, wave, at) = (3.0 * rng.next_bipolar(), 1.0 + 2.5 * rng.next_unit(), 6.28 * rng.next_unit());
        let ink = if rng.next_unit() < 0.7 { dark } else { light };
        let ink = ink.with_alpha((f32::from(ink.a) * (0.3 + 0.7 * rng.next_unit())) as u8);
        let pts: Vec<(f32, f32)> = (0..=14).map(|k| { let t = k as f32 / 14.0; (r.x + r.w * t, y + rise * t + wave * (at + 5.0 * t).sin()) }).map(|q| (q.0.max(from(q.1)), q.1)).collect();
        c.polyline(&pts, 0.6 + 0.9 * rng.next_unit(), ink);
    }
}

/// A soft shadow under something round at the corners.
pub fn shadow(c: &mut Canvas, r: Rect, radius: f32, drop: f32, much: f32) {
    for k in 0..5 {
        let d = drop * (k as f32 + 1.0) / 5.0;
        c.fill_rrect(Rect::new(r.x - 0.5 * d, r.y + 0.5 * drop - 0.3 * d, r.w + d, r.h + d), radius + 0.5 * d, clear(0x000000, much / 5.0));
    }
}

/// Round metal, lit from above.
pub fn rod(c: &mut Canvas, r: Rect, color: Color) {
    let v = r.h.min(r.w) * 0.5;
    c.fill_rect_gradient(r, color.shade(0.35), color.shade(-0.45), v);
    let shine = Rect::new(r.x + v * 0.5, r.y + r.h * 0.18, (r.w - v).max(1.0), (r.h * 0.16).max(0.8));
    c.fill_rrect(shine, 0.5 * shine.h, clear(0xffffff, 0.35));
}

/// A string from one point to another that swings `wide` pixels: where it has been is a haze, where it is a line.
pub fn string(c: &mut Canvas, from: (f32, f32), to: (f32, f32), thick: f32, color: Color, wide: f32, tick: f32) {
    c.line(from.0, from.1 + 2.2 + thick, to.0, to.1 + 2.2 + thick, thick + 0.6, clear(0x000000, 0.32));
    if wide < 0.25 {
        c.line(from.0, from.1, to.0, to.1, thick, color);
        c.line(from.0, from.1 - 0.28 * thick, to.0, to.1 - 0.28 * thick, 0.35 * thick, clear(0xffffff, 0.34));
        return;
    }
    let n = 28;
    let at = |k: usize, side: f32| {
        let t = k as f32 / n as f32;
        (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t + side * wide * (std::f32::consts::PI * t).sin())
    };
    let haze: Vec<(f32, f32)> = (0..=n).map(|k| at(k, 1.0)).chain((0..=n).rev().map(|k| at(k, -1.0))).collect();
    c.fill_polygon(&haze, color.with_alpha((90.0 / (1.0 + 0.22 * wide)) as u8));
    for side in [1.0, -1.0] {
        let edge: Vec<(f32, f32)> = (0..=n).map(|k| at(k, side)).collect();
        c.polyline(&edge, 0.5 + 0.4 * thick, color.with_alpha(110));
    }
    let now: Vec<(f32, f32)> = (0..=n).map(|k| at(k, (2.1 * tick).cos())).collect();
    c.polyline(&now, thick, color.with_alpha(210));
}

/// How far something swings on the screen for how strong it sounds: what is faint can still be seen.
pub fn swing(loud: f32, most: f32) -> f32 {
    if loud < 1e-4 { return 0.0; }
    most * ((20.0 * loud.log10() + 62.0) / 50.0).clamp(0.0, 1.0).powf(1.4)
}

/// A handle one can take: brighter under the mouse or in the hand.
pub fn handle(c: &mut Canvas, x: f32, y: f32, r: f32, color: Color, hot: bool) {
    glow(c, x, y, r * if hot { 3.4 } else { 2.5 }, color.with_alpha(if hot { 110 } else { 60 }));
    c.fill_circle(x, y + 1.5, r + 0.5, clear(0x000000, 0.5));
    c.fill_circle(x, y, r, color);
    c.fill_circle(x, y - 0.3 * r, 0.62 * r, clear(0xffffff, if hot { 0.42 } else { 0.26 }));
    c.stroke_circle(x, y, r, 1.2, clear(0xffffff, if hot { 0.9 } else { 0.55 }));
}

/// The step of a percentage that runs from `low` to `high` on the screen.
pub fn percent(at: f32, low: f32, high: f32) -> i32 { (100.0 * ((at - low) / (high - low)).clamp(0.0, 1.0)).round() as i32 }
