// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the windows of the synthesizers have in common: panes of dark glass in which a wave, a filter or an envelope is
//! drawn as it is set, with handles to move it, and as it sounds.

use aq_ui::AqPaint;
use os_ui::{Canvas, Color, Rect};

use crate::picture::{Grip, Value, Way};

use super::scene::{clear, glow, rgb};

/// A pane to draw in.
pub fn pane(c: &mut Canvas, r: Rect) {
    c.fill_rrect(Rect::new(r.x + 1.0, r.y + 4.0, r.w, r.h), 9.0, clear(0x000000, 0.45));
    c.fill_rect_gradient(r, rgb(0x0b1017), rgb(0x05070b), 9.0);
    c.stroke_rrect(r.inset(0.5), 8.5, 1.0, clear(0xffffff, 0.11));
    c.line(r.x + 10.0, r.y + 1.0, r.right() - 10.0, r.y + 1.0, 1.0, clear(0xffffff, 0.16));
}

/// How strong each key sounds, 0 to about 1 (`Player::strengths` in the first curve).
pub fn loud(p: &AqPaint, key: usize) -> f32 {
    let v = p.telemetry.curve(0).get(key).copied().unwrap_or(0.0);
    if v.is_finite() { (7.0 * v).clamp(0.0, 1.2) } else { 0.0 }
}

/// All of them together.
pub fn whole(p: &AqPaint) -> f32 {
    let sum: f32 = p.telemetry.curve(0).iter().filter(|v| v.is_finite()).map(|v| v * v).sum();
    (7.0 * sum.sqrt()).clamp(0.0, 1.4)
}

/// The settings as they are, to be read while the canvas is in use.
pub fn values(p: &AqPaint) -> impl Fn(&str) -> f32 + use<> {
    let known: Vec<(&'static str, f32)> = p.spec.params.iter().map(|q| (q.id, p.value(q.id))).collect();
    move |id| known.iter().find(|k| k.0 == id).map_or(0.0, |k| k.1)
}

/// A bright line, and its light on the glass.
pub fn lit(c: &mut Canvas, pts: &[(f32, f32)], fat: f32, ink: Color) {
    c.polyline(pts, 5.0 * fat, ink.with_alpha(30));
    c.polyline(pts, 2.6 * fat, ink.with_alpha(70));
    c.polyline(pts, fat, ink);
}

/// `turns` of a wave from -1 to 1 across a pane, filled towards its middle line.
pub fn wave(c: &mut Canvas, r: Rect, turns: f32, fat: f32, ink: Color, f: impl Fn(f32) -> f32) {
    let many = (r.w / 1.5) as usize;
    let pts: Vec<(f32, f32)> = (0..=many).map(|k| { let t = k as f32 / many as f32; (r.x + r.w * t, r.cy() - 0.5 * r.h * f(t * turns).clamp(-1.0, 1.0)) }).collect();
    let mut body = pts.clone();
    body.extend([(r.right(), r.cy()), (r.x, r.cy())]);
    c.fill_polygon(&body, ink.with_alpha(34));
    lit(c, &pts, fat, ink);
}

// ------------------------------------------------------------------------------------------------------- the filter

/// A low-pass over the audible range.
#[derive(Clone, Copy)]
pub struct Filter { pub r: Rect, /// Poles of 6 dB each.
    pub poles: f32, /// The most the corner rises, decibels.
    pub most: f32 }

const LOW: f32 = 30.0;
const HIGH: f32 = 20_000.0;

impl Filter {
    pub fn x(&self, hz: f32) -> f32 { self.r.x + self.r.w * (hz.max(1.0) / LOW).ln() / (HIGH / LOW).ln() }

    fn y(&self, db: f32) -> f32 { self.r.y + 0.46 * self.r.h - db * 0.40 * self.r.h / 24.0 }

    /// Side to side the corner from `low` to `high` hertz, up and down the resonance.
    pub fn grip(&self, cutoff: (&'static str, f32, f32), resonance: &'static str, v: Value) -> Grip {
        Grip::both(Way::ratio(cutoff.0, (self.x(cutoff.1), cutoff.1), (self.x(cutoff.2), cutoff.2)), Way::new(resonance, (self.y(-3.0), 0.0), (self.y(0.72 * self.most), 100.0)), v)
    }

    fn line(&self, corner: f32, q: f32) -> Vec<(f32, f32)> {
        let peak = 10f32.powf(self.most * q / 20.0);
        (0..=110).map(|k| {
            let hz = LOW * (HIGH / LOW).powf(k as f32 / 110.0);
            let w = hz / corner.max(1.0);
            // Two poles that ring, and the others that only fall.
            let ring = -10.0 * ((1.0 - w * w).powi(2) + (w / (0.66 * peak)).powi(2)).max(1e-9).log10();
            let fall = -10.0 * (self.poles - 2.0).max(0.0) * (1.0 + w * w).log10();
            (self.x(hz), self.y(ring + fall).clamp(self.r.y + 3.0, self.r.bottom() - 3.0))
        }).collect()
    }

    /// As it is set, and behind it as the newest note has it.
    pub fn draw(&self, c: &mut Canvas, corner: f32, q: f32, now: Option<f32>, ink: Color, second: Color) {
        pane(c, self.r);
        for hz in [100.0, 1_000.0, 10_000.0] { c.line(self.x(hz), self.r.y + 7.0, self.x(hz), self.r.bottom() - 7.0, 1.0, clear(0xffffff, 0.07)); }
        let fill = |c: &mut Canvas, line: &[(f32, f32)], ink: Color| { let mut b = line.to_vec(); b.extend([(self.r.right(), self.r.bottom() - 2.0), (self.r.x, self.r.bottom() - 2.0)]); c.fill_polygon(&b, ink); };
        if let Some(now) = now.filter(|hz| *hz > 20.0) {
            let line = self.line(now, q);
            fill(c, &line, second.with_alpha(44));
            c.polyline(&line, 1.4, second.with_alpha(190));
        }
        let line = self.line(corner, q);
        fill(c, &line, ink.with_alpha(30));
        lit(c, &line, 1.9, ink);
    }
}

// ----------------------------------------------------------------------------------------------------- the envelope

/// An envelope of four stages; the ids of its settings with the milliseconds they go from and to.
#[derive(Clone, Copy)]
pub struct Stages { pub r: Rect, pub attack: (&'static str, f32, f32), pub decay: (&'static str, f32, f32), pub sustain: &'static str, pub release: (&'static str, f32, f32) }

impl Stages {
    fn parts(&self) -> (f32, f32, f32) { (0.24 * self.r.w, 0.32 * self.r.w, 0.28 * self.r.w) }
    fn top(&self) -> f32 { self.r.y + 14.0 }
    fn floor(&self) -> f32 { self.r.bottom() - 10.0 }

    /// Where the attack ends, the decay ends, the key goes up and all is silent.
    fn corners(&self, v: Value) -> [(f32, f32); 4] {
        let (a, d, e) = self.parts();
        let t = |(id, low, high): (&str, f32, f32)| ((v(id).max(low) / low).ln() / (high / low).ln()).clamp(0.0, 1.0);
        let x = self.r.x + 9.0;
        let up = x + 2.0 + a * t(self.attack);
        let down = up + 3.0 + d * t(self.decay);
        let level = self.floor() - (self.floor() - self.top()) * (v(self.sustain) / 100.0).clamp(0.0, 1.0);
        let off = self.r.right() - 9.0 - e;
        [(up, self.top()), (down.min(off - 2.0), level), (off, level), (off + 2.0 + (e - 2.0) * t(self.release), self.floor())]
    }

    pub fn grips(&self, v: Value) -> [Grip; 3] {
        let (a, d, e) = self.parts();
        let at = self.corners(v);
        let x = self.r.x + 9.0;
        let way = |(id, low, high): (&'static str, f32, f32), from: f32, long: f32| Way::ratio(id, (from, low), (from + long, high));
        [Grip::across(way(self.attack, x + 2.0, a), self.top(), v),
         Grip::both(way(self.decay, at[0].0 + 3.0, d), Way::new(self.sustain, (self.floor(), 0.0), (self.top(), 100.0)), v),
         Grip::across(way(self.release, at[2].0 + 2.0, e - 2.0), self.floor(), v)]
    }

    /// The curve; `behind`: another one lies in the same pane.
    pub fn draw(&self, c: &mut Canvas, v: Value, ink: Color, fill: f32) {
        let at = self.corners(v);
        let bend = |from: (f32, f32), to: (f32, f32), c: f32| -> Vec<(f32, f32)> { (0..=18).map(|k| { let t = k as f32 / 18.0; let s = (1.0 - (-c * t).exp()) / (1.0 - (-c).exp()); (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * s) }).collect() };
        let mut line = bend((self.r.x + 9.0, self.floor()), at[0], 1.2);
        line.extend(bend(at[0], at[1], 3.4));
        line.push(at[2]);
        line.extend(bend(at[2], at[3], 3.4));
        let mut body = line.clone();
        body.push((self.r.x + 9.0, self.floor()));
        c.fill_polygon(&body, ink.with_alpha((255.0 * fill) as u8));
        lit(c, &line, 1.8, ink);
    }
}

/// A lamp that shines as strongly as something sounds.
pub fn lamp(c: &mut Canvas, x: f32, y: f32, r: f32, ink: Color, much: f32) {
    c.fill_circle(x, y, r + 1.6, rgb(0x050608));
    if much > 0.01 { glow(c, x, y, 5.0 * r, ink.with_alpha((120.0 * much.min(1.0)) as u8)); }
    c.fill_circle(x, y, r, rgb(0x1d2129).mix(ink.shade(0.3), much.clamp(0.0, 1.0)));
    c.fill_circle(x - 0.3 * r, y - 0.35 * r, 0.3 * r, clear(0xffffff, 0.28 + 0.4 * much.min(1.0)));
}
