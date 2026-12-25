// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! ML Width: spreads a mono sound between the speakers, and leaves its sum as it was, so nothing goes missing where
//! both sides are played as one. What it adds to one side it takes from the other (Orban, "A Rational Technique for
//! Synthesizing Pseudo-Stereo from Monophonic Sources", JAES 18, 1970); a chain of short all-pass echoes makes it.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use lemon_small_fx::Spec;
use lemon_small_fx::editor::Extension;
use lemon_small_fx::view::{Hit, Model, ViewState};
use nih_plug::prelude::{ClapFeature, GuiContext, Vst3SubCategory};
use os_ui::{Canvas, Color, Rect};

use crate::Effect;
use crate::control::{Param, hertz, names, percent};
use crate::filter::{Delay, Smooth, Svf, Tuning};
use crate::panel::{EDGE, Panel};

const PARAMS: [Param; 5] = [
    percent("width", "Width", 0, 150, 70),
    percent("sides", "Sides", 0, 200, 100),
    hertz("mono_below", "Mono below", 80.0, 500.0, 300).low("Off"),
    percent("punch", "Punch", 0, 100, 30),
    names("size", "Size", &["Tight", "Wide"], 0),
];

crate::describe!("ML Width", "Spreads a mono sound without changing its sum", (640, 376), PARAMS);

/// The wait before the first echo and the echoes' lengths, in ms.
const WAIT: f64 = 1.5;
const ECHOES: [[f64; 4]; 2] = [[1.13, 2.29, 3.71, 5.93], [2.3, 4.1, 6.7, 10.7]];
/// The two loudnesses that tell an attack: the short one is over the long one.
const ATTACK: (f64, f64) = (1.0, 50.0);

#[derive(Clone, Debug)]
struct Chain { wait: Delay, echoes: [Delay; 4] }

impl Chain {
    fn new(rate: f64) -> Chain {
        let room = |ms: f64| Delay::new((ms * rate / 1000.0).ceil() as usize + 1);
        Chain { wait: room(WAIT), echoes: ECHOES[1].map(room) }
    }

    fn run(&mut self, x: f32, size: usize, rate: f64) -> f32 {
        let frames = |ms: f64| (ms * rate / 1000.0).round().max(1.0) as usize;
        self.wait.push(x);
        let mut v = self.wait.tap(frames(WAIT));
        for (line, ms) in self.echoes.iter_mut().zip(ECHOES[size]) {
            let back = line.tap(frames(ms) - 1);
            let into = v + 0.5 * back;
            line.push(if into.abs() < 1e-20 { 0.0 } else { into });
            v = back - 0.5 * into;
        }
        v
    }
}

pub struct Width {
    rate: f64,
    steps: Vec<i32>,
    below: Tuning,
    /// The sides' own lows go to the middle too.
    centred: bool,
    cut: [Svf; 2],
    chains: [Chain; 2],
    short: Smooth,
    long: Smooth,
    /// Width, the sides, the punch, and which of the sizes is heard.
    glide: [Smooth; 4],
    goal: [f64; 4],
}

impl Width {
    fn tune(&mut self) {
        let v = |k: usize| f64::from(PARAMS[k].value(self.steps[k]));
        self.goal = [v(0) / 100.0, v(1) / 100.0, v(3) / 100.0, v(4)];
        self.below = Tuning::flat(v(2), self.rate);
        self.centred = self.steps[2] > 0;
    }
}

impl Effect for Width {
    const SPEC: &'static Spec = &SPEC;
    const CLAP_ID: &'static str = "org.aquila.ml-width";
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Utility, ClapFeature::Stereo];
    const VST3_ID: [u8; 16] = *b"AquilaMlWidth001";
    const VST3_KIND: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Spatial];
    type Window = Window;

    fn new(rate: f32) -> Width {
        let rate = f64::from(rate);
        let mut made = Width {
            rate, steps: PARAMS.iter().map(|p| p.start).collect(), below: Tuning::flat(200.0, rate), centred: true, cut: Default::default(),
            chains: [Chain::new(rate), Chain::new(rate)], short: Smooth::new(0.0, ATTACK.0, rate), long: Smooth::new(0.0, ATTACK.1, rate),
            glide: [Smooth::new(0.0, 20.0, rate); 4], goal: [0.0; 4],
        };
        made.tune();
        made
    }

    fn reset(&mut self) {
        self.cut = Default::default();
        self.chains = [Chain::new(self.rate), Chain::new(self.rate)];
        (self.short, self.long) = (Smooth::new(0.0, ATTACK.0, self.rate), Smooth::new(0.0, ATTACK.1, self.rate));
        for (glide, goal) in self.glide.iter_mut().zip(self.goal) { glide.jump(goal); }
    }

    fn set(&mut self, steps: &[i32], _: bool) {
        if self.steps != steps {
            self.steps.copy_from_slice(steps);
            self.tune();
        }
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], _: Option<(&[f32], &[f32])>, window: Option<&Window>) {
        for i in 0..left.len() {
            let [width, sides, punch, size] = [0, 1, 2, 3].map(|k| self.glide[k].to(self.goal[k]));
            let (l, r) = (f64::from(left[i]), f64::from(right[i]));
            let (middle, side) = ((l + r) / 2.0, (l - r) / 2.0);
            let high = self.cut[0].high(&self.below, middle) as f32;
            let own = self.cut[1].high(&self.below, side);
            let side = if self.centred { own } else { side };
            // Both sizes run, for a change without a click.
            let made = [0, 1].map(|size| f64::from(self.chains[size].run(high, size, self.rate)));
            let loud = f64::from(high.abs());
            let (short, long) = (self.short.to(loud), self.long.to(loud));
            // An attack stays in the middle, as far as Punch says.
            let kept = 1.0 - punch * ((short - 1.5 * long) / short.max(1e-9)).clamp(0.0, 1.0);
            let side = sides * side + width * kept * (made[0] + size * (made[1] - made[0]));
            (left[i], right[i]) = ((middle + side) as f32, (middle - side) as f32);
            if let Some(window) = window { window.dot(left[i], right[i]); }
        }
    }
}

const CYAN: Color = Color::rgb(0x5bcbe0);

/// The two sides against each other, as a cloud: a line up is mono, a wide cloud is wide. Under it, how alike they are.
pub struct Window { next: AtomicU32, dots: [AtomicU32; Window::DOTS] }

impl Default for Window {
    fn default() -> Self { Window { next: AtomicU32::new(0), dots: std::array::from_fn(|_| AtomicU32::new(0)) } }
}

impl Window {
    const DOTS: usize = 1536;

    fn dot(&self, l: f32, r: f32) {
        let part = |v: f32| u32::from(((v.clamp(-1.0, 1.0) * 32767.0) as i16) as u16);
        let at = self.next.load(Relaxed);
        self.dots[at as usize % Self::DOTS].store(part(l) << 16 | part(r), Relaxed);
        self.next.store((at + 1) % Self::DOTS as u32, Relaxed);
    }

    fn read(&self) -> impl Iterator<Item = (f32, f32)> {
        self.dots.iter().map(|dot| { let v = dot.load(Relaxed); (f32::from((v >> 16) as u16 as i16) / 32767.0, f32::from(v as u16 as i16) / 32767.0) })
    }
}

impl Extension for Window {
    fn render(&self, canvas: &mut Canvas, model: &dyn Model, state: &ViewState, _: &str) -> Option<Vec<Hit>> {
        let mut p = Panel::new(canvas, model, state, &SPEC, &PARAMS, CYAN);
        p.choice("size", Rect::new(484.0, 12.0, 140.0, 26.0));
        let well = p.well(Rect::new(16.0, 52.0, 608.0, 190.0));
        let (x, y, reach) = (well.cx(), well.bottom() - 26.0, well.h - 38.0);
        // The arc that a sound at one side, in the middle, or everywhere reaches.
        let arc: Vec<_> = (0..=60).map(|k| { let a = std::f32::consts::PI * (k as f32 / 60.0); (x - reach * 1.5 * a.cos(), y - reach * a.sin()) }).collect();
        p.c.polyline(&arc, 1.0, EDGE);
        p.c.line(x, y, x, y - reach, 1.0, EDGE);
        p.c.line(x - reach * 1.5, y, x + reach * 1.5, y, 1.0, EDGE);
        let loudest = self.read().fold(0.05f32, |peak, (l, r)| peak.max(l.abs()).max(r.abs()));
        let (mut lr, mut ll, mut rr) = (0f32, 1e-12f32, 1e-12f32);
        for (l, r) in self.read() {
            (lr, ll, rr) = (lr + l * r, ll + l * l, rr + r * r);
            let (m, s) = ((l + r) / (2.0 * loudest), (l - r) / (2.0 * loudest));
            // Upwards only: the lower half would tell the same.
            let (m, s) = if m < 0.0 { (-m, -s) } else { (m, s) };
            p.c.fill_circle(x - s * reach * 1.5, y - m * reach, 1.2, CYAN.with_alpha(120));
        }
        let alike = (lr / (ll * rr).sqrt()).clamp(-1.0, 1.0);
        let bar = Rect::new(well.x + 40.0, well.bottom() - 14.0, well.w - 80.0, 5.0);
        p.c.fill_rrect(bar, 2.5, EDGE);
        let sounding = ll + rr > 1e-6;
        let at = bar.cx() + bar.w / 2.0 * if sounding { alike } else { 0.0 };
        let color = if alike < 0.0 { Color::rgb(0xf07a55) } else { CYAN };
        if sounding { p.c.fill_rrect(Rect::new(at.min(bar.cx()), bar.y, (at - bar.cx()).abs(), bar.h), 2.5, color); }
        for (text, x) in [("−1", bar.x - 22.0), ("+1", bar.right() + 6.0)] { p.c.text(os_ui::Font::new(10), x, bar.y - 4.0, crate::panel::MUTED, text); }
        p.row(&["width", "sides", "mono_below", "punch"], 60.0, 580.0, 304.0, 27.0);
        Some(p.hits)
    }

    fn paint(&self, _: &mut Canvas, _: &dyn Model) {}
    fn click(&self, _: f32, _: f32, _: Option<&Arc<dyn GuiContext>>) -> bool { false }
}
