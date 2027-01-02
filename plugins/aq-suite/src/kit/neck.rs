// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The neck of a guitar or a bass as its pictures draw it, lying from left to right: where a fret or a string is, and
//! which note lies under the mouse.

use os_ui::{Canvas, Color, Rect};

use super::scene::{self, clear, rgb};

#[derive(Clone, Copy)]
pub struct Neck {
    pub nut: f32,
    pub bridge: f32,
    pub middle: f32,
    /// Between two strings, at the nut and at the bridge.
    pub gap: (f32, f32),
    pub open: &'static [u8],
    pub frets: u8,
}

impl Neck {
    pub fn fret(&self, n: f32) -> f32 { self.bridge - (self.bridge - self.nut) * (-n / 12.0).exp2() }

    /// The lowest string is the one closest to whoever plays: the last one on the screen.
    pub fn string(&self, s: usize, x: f32) -> f32 {
        let t = ((x - self.nut) / (self.bridge - self.nut)).clamp(-0.1, 1.1);
        let gap = self.gap.0 + (self.gap.1 - self.gap.0) * t;
        self.middle + ((self.open.len() - 1) as f32 * 0.5 - s as f32) * gap
    }

    fn half(&self, x: f32) -> f32 { (self.string(0, x) - self.middle).abs() + 0.62 * self.gap.0 }

    /// Where the board ends.
    pub fn end(&self) -> f32 { self.fret(f32::from(self.frets) + 0.55) }

    /// The string under the mouse and the fret a finger would press there; the open string past the board.
    pub fn at(&self, x: f32, y: f32) -> Option<(usize, u8)> {
        let s = (0..self.open.len()).min_by(|a, b| (self.string(*a, x) - y).abs().total_cmp(&(self.string(*b, x) - y).abs()))?;
        if (self.string(s, x) - y).abs() > 0.5 * self.gap.1 + 2.0 || x < self.nut - 30.0 { return None; }
        Some((s, if x >= self.end() { 0 } else { (0..self.frets).find(|n| x < self.fret(f32::from(*n))).unwrap_or(self.frets) }))
    }

    pub fn board(&self, c: &mut Canvas, left: f32, wood: u32, wire: u32, dots: u32, seed: u64) {
        let end = self.end();
        let (a, b) = (self.half(self.nut), self.half(end));
        scene::shadow(c, Rect::new(left, self.middle - a, end - left, 2.0 * a), 2.0, 16.0, 0.75);
        // The head falls away behind the nut.
        c.fill_rect_gradient(Rect::new(left, self.middle - a - 5.0, self.nut - left, 2.0 * a + 10.0), rgb(wood).shade(0.10), rgb(wood).shade(-0.35), 0.0);
        let pts = [(self.nut, self.middle - a), (end, self.middle - b), (end, self.middle + b), (self.nut, self.middle + a)];
        c.fill_polygon(&pts, rgb(wood));
        c.push_clip(Rect::new(self.nut, self.middle - b, end - self.nut, 2.0 * b));
        scene::grain(c, Rect::new(self.nut, self.middle - b, end - self.nut, 2.0 * b), 46, clear(0x000000, 0.34), clear(0xffffff, 0.06), seed);
        // Light runs along the upper edge and dies towards the lower.
        for k in 0..10 {
            let h = 2.0 * b / 10.0;
            let v = k as f32 / 9.0;
            c.fill_rect(Rect::new(self.nut, self.middle - b + k as f32 * h, end - self.nut, h + 0.5), if v < 0.5 { clear(0xffffff, 0.055 * (1.0 - 2.0 * v)) } else { clear(0x000000, 0.34 * (2.0 * v - 1.0)) });
        }
        c.pop_clip();
        c.line(self.nut, self.middle - a, end, self.middle - b, 1.0, clear(0xffffff, 0.16));
        c.line(self.nut, self.middle + a, end, self.middle + b, 1.2, clear(0x000000, 0.6));
        for n in [3u8, 5, 7, 9, 12, 15, 17, 19, 21] {
            if n > self.frets { break; }
            let x = 0.5 * (self.fret(f32::from(n) - 1.0) + self.fret(f32::from(n)));
            let ys: &[f32] = if n == 12 { &[-1.0, 1.0] } else { &[0.0] };
            for y in ys {
                let y = self.middle + y * self.gap.0 * 1.5;
                c.fill_circle(x, y + 0.6, 3.6, clear(0x000000, 0.5));
                c.fill_circle(x, y, 3.4, rgb(dots));
                c.fill_circle(x - 0.8, y - 0.9, 1.5, clear(0xffffff, 0.5));
            }
        }
        for n in 1..=self.frets {
            let (x, h) = (self.fret(f32::from(n)), self.half(self.fret(f32::from(n))));
            c.line(x + 1.5, self.middle - h, x + 1.5, self.middle + h, 1.6, clear(0x000000, 0.55));
            c.line(x, self.middle - h, x, self.middle + h, 2.2, rgb(wire).shade(-0.22));
            c.line(x - 0.4, self.middle - h, x - 0.4, self.middle + h, 0.8, rgb(wire).shade(0.45));
        }
        // The nut.
        c.fill_rect(Rect::new(self.nut - 5.0, self.middle - a - 1.0, 6.0, 2.0 * a + 2.0), rgb(0xe9e2d0));
        c.fill_rect(Rect::new(self.nut - 5.0, self.middle - a - 1.0, 1.4, 2.0 * a + 2.0), clear(0xffffff, 0.7));
        c.fill_rect(Rect::new(self.nut, self.middle - a - 1.0, 1.0, 2.0 * a + 2.0), clear(0x000000, 0.45));
    }

    /// A bar that holds all strings down at a fret.
    pub fn capo(&self, c: &mut Canvas, n: u8) {
        if n == 0 { return; }
        let x = self.fret(f32::from(n)) - 6.5;
        let h = self.half(x) + 7.0;
        let r = Rect::new(x - 5.5, self.middle - h, 11.0, 2.0 * h);
        scene::shadow(c, r, 5.5, 7.0, 0.7);
        c.fill_rect_gradient(r, rgb(0x5b616d), rgb(0x2a2d34), 5.5);
        c.fill_rrect(Rect::new(r.x + 2.0, r.y + 5.0, 2.0, r.h - 10.0), 1.0, clear(0xffffff, 0.35));
        c.stroke_rrect(r, 5.5, 1.0, clear(0x000000, 0.5));
    }

    /// A fingertip behind a fret, or a ring at the nut for an open string, in the colour of the instrument.
    pub fn finger(&self, c: &mut Canvas, s: usize, fret: u8, capo: u8, color: Color, loud: f32) {
        let low = f32::from(fret.max(1));
        let x = if fret <= capo { self.fret(f32::from(capo)) - if capo > 0 { 6.5 } else { 16.0 } } else { self.fret(low) - (0.34 * (self.fret(low) - self.fret(low - 1.0))).min(13.0) };
        let y = self.string(s, x);
        let lit = (0.35 + 0.65 * loud).min(1.0);
        if fret <= capo {
            c.stroke_circle(x, y, 4.2, 1.8, color.with_alpha((255.0 * lit) as u8));
            return;
        }
        scene::glow(c, x, y, 20.0, color.with_alpha((120.0 * lit) as u8));
        c.fill_circle(x + 0.8, y + 1.8, 7.4, clear(0x000000, 0.55));
        c.fill_circle(x, y, 7.0, color);
        c.fill_circle(x, y - 2.0, 4.4, clear(0xffffff, 0.28));
        c.stroke_circle(x, y, 7.0, 1.0, clear(0xffffff, 0.6));
    }
}

/// What plucks: three corners when it is hard, none when it is a thumb.
pub fn pick(c: &mut Canvas, x: f32, y: f32, hard: f32, color: Color, hot: bool) {
    let corner = |k: usize| { let a = 1.5708 + k as f32 * 2.0944; (x + 15.0 * a.cos(), y + 13.0 * a.sin()) };
    let shape = |grow: f32| -> Vec<(f32, f32)> {
        (0..48).map(|k| {
            let (side, t) = (k / 16, (k % 16) as f32 / 16.0);
            let (a, b) = (corner(side), corner((side + 1) % 3));
            let flat = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            let turn = 1.5708 + (side as f32 + t) * 2.0944;
            let round = (x + 11.5 * turn.cos(), y + 11.5 * turn.sin());
            let much = 0.30 + 0.62 * hard;
            let at = (round.0 + (flat.0 - round.0) * much, round.1 + (flat.1 - round.1) * much);
            (x + (at.0 - x) * grow, y + (at.1 - y) * grow)
        }).collect()
    };
    scene::glow(c, x, y, if hot { 46.0 } else { 34.0 }, color.with_alpha(if hot { 120 } else { 70 }));
    c.fill_polygon(&shape(1.0).iter().map(|q| (q.0 + 0.5, q.1 + 2.5)).collect::<Vec<_>>(), clear(0x000000, 0.5));
    c.fill_polygon(&shape(1.0), color.shade(-0.18));
    c.fill_polygon(&shape(0.86), color);
    c.fill_polygon(&shape(0.5).iter().map(|q| (q.0 - 1.0, q.1 - 2.5)).collect::<Vec<_>>(), clear(0xffffff, 0.22));
}

/// The name of the chord the hand holds: one of [`super::frets::CHORDS`] on a root, 1 for C; None without one.
pub fn chord_name(chord: usize, root: usize) -> Option<String> {
    if chord == 0 || root == 0 { return None; }
    let name = ["C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B"][(root - 1) % 12];
    Some(format!("{name}{}", ["", "", "m", "7", "m7", "maj7", "sus4", "add9", "5"][chord.min(8)]))
}
