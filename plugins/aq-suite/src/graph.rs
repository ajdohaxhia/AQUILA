// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! A picture of the frequencies for the effects that work on them: the spectrum of what comes out, measured on the audio
//! thread, and the grid, curves and handles drawn over it.

use aq_dsp::fft::{Complex32, RealFft};
use aq_ui::aq_chrome::TEXT_AXIS;
use aq_ui::{AqPaint, CURVE_LEN};
use os_ui::{Color, Font, Rect};

use crate::core::TelemetrySink;

const LOW: f32 = 20.0;
const HIGH: f32 = 20_000.0;
const SIZE: usize = 4096;

/// The frequency of place `i` of a curve.
pub fn place_hz(i: usize) -> f32 {
    LOW * (HIGH / LOW).powf(i as f32 / (CURVE_LEN - 1) as f32)
}

/// Listens to a signal and publishes its spectrum thirty times a second, in dB with pink noise level.
pub struct Analyzer {
    fft: RealFft,
    window: Vec<f32>,
    heard: Vec<f32>,
    frame: Vec<f32>,
    bins: Vec<Complex32>,
    at: usize,
    since: usize,
    every: usize,
    /// For each place, the first bin and the one after the last of a sixth of an octave around it.
    spans: [(f32, f32); CURVE_LEN],
    shown: [f32; CURVE_LEN],
}

impl Analyzer {
    pub fn new(rate: f32) -> Self {
        let window: Vec<f32> = (0..SIZE).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / SIZE as f32).cos()).collect();
        let bin = rate / SIZE as f32;
        Self {
            fft: RealFft::new(SIZE),
            window,
            heard: vec![0.0; SIZE],
            frame: vec![0.0; SIZE],
            bins: vec![Complex32::default(); SIZE / 2 + 1],
            at: 0,
            since: 0,
            every: (rate / 30.0) as usize,
            spans: std::array::from_fn(|i| (place_hz(i) / 1.06 / bin, place_hz(i) * 1.06 / bin)),
            shown: [-120.0; CURVE_LEN],
        }
    }

    pub fn clear(&mut self) {
        self.heard.fill(0.0);
        self.shown = [-120.0; CURVE_LEN];
    }

    /// Adds a block and, when it is time, publishes the spectrum as curve 0.
    pub fn listen(&mut self, left: &[f32], right: &[f32], to: &dyn TelemetrySink) {
        for (l, r) in left.iter().zip(right) {
            self.heard[self.at] = 0.5 * (l + r);
            self.at = (self.at + 1) % SIZE;
        }
        self.since += left.len();
        if self.since < self.every { return; }
        self.since = 0;
        for (i, x) in self.frame.iter_mut().enumerate() {
            *x = self.heard[(self.at + i) % SIZE] * self.window[i];
        }
        self.fft.forward(&self.frame, &mut self.bins);
        let power = |k: usize| self.bins.get(k).map_or(0.0, |c| c.re * c.re + c.im * c.im);
        // A sine at full scale is 0 dB.
        let scale = 4.0 / (SIZE as f32 / 2.0).powi(2);
        for (i, (a, b)) in self.spans.iter().enumerate() {
            let (first, last) = (a.ceil() as usize, b.floor() as usize);
            let sum = if last > first {
                (first..=last).map(power).sum::<f32>()
            } else {
                // Between two bins: their levels, mixed.
                let mid = 0.5 * (a + b);
                let part = mid.fract();
                power(mid as usize) * (1.0 - part) + power(mid as usize + 1) * part
            };
            let db = 10.0 * (sum * scale + 1e-12).log10();
            let was = self.shown[i];
            self.shown[i] = if db > was { db } else { was + (db - was) * 0.22 };
        }
        to.curve(0, &self.shown);
    }
}

/// The frequencies from left to right, and levels up and down around the middle.
#[derive(Clone, Copy)]
pub struct Graph {
    pub r: Rect,
    /// What the top edge is, in dB; the bottom edge is as much below zero.
    pub top: f32,
}

impl Graph {
    pub fn x(&self, hz: f32) -> f32 {
        self.r.x + self.r.w * (hz.clamp(LOW, HIGH) / LOW).ln() / (HIGH / LOW).ln()
    }

    pub fn hz(&self, x: f32) -> f32 {
        LOW * (HIGH / LOW).powf(((x - self.r.x) / self.r.w).clamp(0.0, 1.0))
    }

    pub fn y(&self, db: f32) -> f32 {
        self.r.cy() - db.clamp(-self.top, self.top) / self.top * self.r.h * 0.5
    }

    pub fn db(&self, y: f32) -> f32 {
        ((self.r.cy() - y) / (self.r.h * 0.5) * self.top).clamp(-self.top, self.top)
    }

    /// The grid, its numbers, and the spectrum behind everything.
    pub fn paper(&self, p: &mut AqPaint) {
        let (r, white) = (self.r, Color::rgb(0xffffff));
        p.c.fill_rrect(r, 6.0, Color::rgb(0x0a0c10).with_alpha(150));
        let heard = p.telemetry.curve(0);
        if heard.iter().any(|v| v.is_finite()) {
            // The spectrum has the whole height for its 72 dB.
            let mut shape: Vec<(f32, f32)> = heard.iter().enumerate()
                .map(|(i, db)| (self.x(place_hz(i)), r.bottom() - ((db + 72.0) / 72.0).clamp(0.0, 1.0) * r.h))
                .collect();
            let ink = p.ink(p.secondary);
            p.c.polyline(&shape, 1.0, ink.with_alpha(90));
            shape.extend([(r.right(), r.bottom()), (r.x, r.bottom())]);
            p.c.fill_polygon(&shape, ink.with_alpha(28));
        }
        for hz in [50.0, 100.0, 200.0, 500.0, 1_000.0, 2_000.0, 5_000.0, 10_000.0f32] {
            let x = self.x(hz);
            p.c.line(x, r.y, x, r.bottom(), 1.0, white.with_alpha(12));
            let label = if hz >= 1_000.0 { format!("{:.0}k", hz / 1_000.0) } else { format!("{hz:.0}") };
            p.c.text_center(Font::new(10), Rect::new(x - 16.0, r.bottom() - 14.0, 32.0, 13.0), TEXT_AXIS, &label);
        }
        let step = if self.top > 20.0 { 12.0 } else if self.top > 10.0 { 6.0 } else { 3.0 };
        let mut db = -((self.top / step).ceil() - 1.0) * step;
        while db < self.top - 0.1 {
            let y = self.y(db);
            p.c.line(r.x, y, r.right(), y, 1.0, white.with_alpha(if db == 0.0 { 46 } else { 12 }));
            if db != 0.0 { p.c.text(Font::new(10), r.x + 5.0, y - 6.0, TEXT_AXIS, &format!("{db:+.0}")); }
            db += step;
        }
    }

    /// A curve over the frequencies; with `body` also the area between it and the zero line.
    pub fn curve(&self, p: &mut AqPaint, db: &dyn Fn(f32) -> f32, width: f32, color: Color, body: u8) {
        const N: usize = 240;
        let mut shape: Vec<(f32, f32)> = (0..=N)
            .map(|i| {
                let x = self.r.x + self.r.w * i as f32 / N as f32;
                (x, self.y(db(self.hz(x))))
            })
            .collect();
        if width > 0.0 { p.c.polyline(&shape, width, color); }
        if body > 0 {
            shape.extend([(self.r.right(), self.y(0.0)), (self.r.x, self.y(0.0))]);
            p.c.fill_polygon(&shape, color.with_alpha(body));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Curves(std::sync::Mutex<Vec<f32>>);
    impl TelemetrySink for Curves {
        fn meter(&self, _: f32, _: f32) {}
        fn curve(&self, which: usize, values: &[f32]) { if which == 0 { *self.0.lock().unwrap() = values.to_vec(); } }
    }

    #[test]
    fn a_tone_stands_at_its_place_with_its_level() {
        for (rate, hz) in [(48_000.0, 1_000.0f32), (44_100.0, 60.0), (96_000.0, 12_000.0)] {
            let seen = Curves(std::sync::Mutex::default());
            let mut a = Analyzer::new(rate);
            for b in 0..60 {
                let block: Vec<f32> = (0..512).map(|i| 0.5 * ((b * 512 + i) as f32 * hz / rate * std::f32::consts::TAU).sin()).collect();
                a.listen(&block, &block, &seen);
            }
            let heard = seen.0.lock().unwrap().clone();
            let top = (0..CURVE_LEN).max_by(|i, j| heard[*i].total_cmp(&heard[*j])).unwrap();
            assert!((place_hz(top) / hz).ln().abs() < 0.1, "{hz}: {}", place_hz(top));
            assert!((heard[top] + 6.0).abs() < 2.5, "{hz}: {}", heard[top]);
            let far = (0..CURVE_LEN).filter(|i| (place_hz(*i) / hz).log2().abs() > 2.5).map(|i| heard[i]).fold(-200.0, f32::max);
            assert!(far < -60.0, "{hz}: {far}");
        }
    }

    #[test]
    fn places_and_levels_go_there_and_back() {
        let g = Graph { r: Rect::new(10.0, 20.0, 600.0, 200.0), top: 18.0 };
        for hz in [20.0, 100.0, 997.0, 20_000.0] { assert!((g.hz(g.x(hz)) / hz - 1.0).abs() < 1e-3); }
        for db in [-18.0, 0.0, 5.5] { assert!((g.db(g.y(db)) - db).abs() < 1e-3); }
    }
}
