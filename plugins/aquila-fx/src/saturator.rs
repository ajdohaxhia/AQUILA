// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! ML Saturator: from warmth to dirt, on the whole sound or on three bands of it. It works at four times the rate, and
//! can give the sound back as loud as it came, so that what is heard is the colour and not the level.

use std::sync::Arc;

use lemon_small_fx::Spec;
use lemon_small_fx::editor::Extension;
use lemon_small_fx::view::{Hit, Model, ViewState};
use nih_plug::prelude::{ClapFeature, GuiContext, Vst3SubCategory};
use os_ui::{Canvas, Color, Font, Rect};

use crate::Effect;
use crate::control::{Param, decibels, hertz, names, percent, switch};
use crate::filter::{Centre, Crossover, LATE, Oversampler, Smooth, Tuning};
use crate::panel::{EDGE, MUTED, Panel};
use crate::shape::{Bend, Lean, Shape};

const SHAPES: [Shape; 4] = [Shape::Soft, Shape::Crisp, Shape::Diode, Shape::Fold];
/// Where Focus tips the sound over, in Hz.
const PIVOT: f64 = 700.0;
/// The level Auto level is worked out for: a sine of -18 dB.
const USUAL: f64 = 0.125_892_541;

const PARAMS: [Param; 16] = [
    decibels("drive", "Drive", 0, 36, 6),
    names("character", "Character", &["Soft", "Crisp", "Diode", "Fold"], 0),
    percent("even", "Even", 0, 100, 0),
    percent("focus", "Focus", -100, 100, 0),
    names("bands", "Bands", &["1 band", "3 bands"], 0),
    hertz("low_split", "Low split", 40.0, 1000.0, 300),
    hertz("high_split", "High split", 1000.0, 10_000.0, 286),
    decibels("low_drive", "Low drive", -12, 12, 0),
    decibels("mid_drive", "Mid drive", -12, 12, 0),
    decibels("high_drive", "High drive", -12, 12, 0),
    decibels("low_level", "Low level", -12, 12, 0),
    decibels("mid_level", "Mid level", -12, 12, 0),
    decibels("high_level", "High level", -12, 12, 0),
    switch("auto", "Auto level", true),
    percent("mix", "Mix", 0, 100, 100),
    decibels("output", "Output", -24, 24, 0),
];

crate::describe!("ML Saturator", "From warmth to dirt, on the whole sound or on three bands of it", (640, 470), PARAMS);

fn gain(db: f64) -> f64 { 10f64.powf(db / 20.0) }

fn value(steps: &[i32], id: &str) -> f64 {
    let k = PARAMS.iter().position(|p| p.id == id).expect("a setting");
    f64::from(PARAMS[k].value(steps[k]))
}

/// Tips a sound over around `PIVOT`: `k` is how much more of the highs there is. Tipped back by `1 / k` it is as before.
#[derive(Clone, Copy, Debug, Default)]
struct Tilt(f64);

impl Tilt {
    fn run(&mut self, x: f64, k: f64, pivot: f64) -> f64 {
        let g = k * pivot;
        let v = (x - self.0) * g / (1.0 + g);
        let low = v + self.0;
        self.0 = low + v;
        if self.0.abs() < 1e-20 { self.0 = 0.0; }
        k * (x - low) + low / k
    }
}

#[derive(Clone, Debug)]
struct Side {
    over: Oversampler,
    /// The low band and the rest, the rest's two bands, and the low band turned as the second split turns the others.
    split: [Crossover; 3],
    /// The three bands, and the sound as one.
    bend: [Bend; 4],
    tilt: [Tilt; 2],
    centre: Centre,
    dry: [f32; LATE + 1],
    /// The plain sound turned as the splits turn the bent one, to be mixed with it.
    turned: [Crossover; 2],
}

impl Side {
    fn new() -> Side { Side { over: Oversampler::default(), split: Default::default(), bend: Default::default(), tilt: Default::default(), centre: Centre::default(), dry: [0.0; LATE + 1], turned: Default::default() } }
}

/// What the curve does to a sample, for the sound and for the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Curve { shape: Shape, off: f64, drive: [f64; 3], level: [f64; 3], bands: usize }

impl Curve {
    fn of(steps: &[i32]) -> Curve {
        let bands = if steps[4] == 1 { 3 } else { 1 };
        let own = |id: [&str; 3]| if bands == 3 { id.map(|id| gain(value(steps, id))) } else { [1.0; 3] };
        let drive = gain(value(steps, "drive"));
        Curve {
            shape: SHAPES[steps[1].clamp(0, 3) as usize],
            off: value(steps, "even") / 200.0,
            drive: own(["low_drive", "mid_drive", "high_drive"]).map(|band| band * drive),
            level: own(["low_level", "mid_level", "high_level"]),
            bands,
        }
    }

    fn at(&self, x: f64, band: usize) -> f64 { self.shape.leaning(x * self.drive[band], self.off) * self.level[band] }

    /// How much louder its drive makes a usual sine in a band.
    fn louder(&self, band: usize) -> f64 {
        let bent: [f64; 64] = std::array::from_fn(|k| self.shape.leaning(USUAL * (std::f64::consts::TAU * k as f64 / 64.0).sin() * self.drive[band], self.off));
        let middle = bent.iter().sum::<f64>() / 64.0;
        (bent.iter().map(|v| (v - middle).powi(2)).sum::<f64>() / 32.0).sqrt() / USUAL
    }
}

pub struct Saturator {
    rate: f64,
    steps: Vec<i32>,
    curve: Curve,
    split: [Tuning; 2],
    /// The same splits at the sound's own rate.
    dry: [Tuning; 2],
    sides: [Side; 2],
    at: usize,
    /// Drive of each band, its level with the gain that evens the drive out, the lean, the tilt, the output, the mix, whether the plain sound is
    /// turned; then drive and level of the sound as one band, and how far the three bands are in.
    glide: [Smooth; 14],
    goal: [f64; 14],
    lean: Lean,
}

impl Saturator {
    fn tune(&mut self) {
        let v = |id: &str| value(&self.steps, id);
        self.curve = Curve::of(&self.steps);
        self.split = ["low_split", "high_split"].map(|id| Tuning::flat(v(id), 4.0 * self.rate));
        self.dry = [Tuning::flat(v("low_split"), self.rate), Tuning::flat(v("high_split"), self.rate)];
        let bands_turn = self.curve.bands == 3 && v("mix") > 0.0;
        let [a, b, c] = self.curve.drive;
        // Each band by itself, or the drive of one would turn the others down.
        let even = |curve: &Curve, band: usize| if self.steps[13] == 1 { 1.0 / curve.louder(band).max(1e-6) } else { 1.0 };
        let [d, e, f] = std::array::from_fn(|band| self.curve.level[band] * even(&self.curve, band));
        let one = Curve { drive: [gain(v("drive")); 3], level: [1.0; 3], bands: 1, ..self.curve };
        self.goal = [a, b, c, d, e, f, self.curve.off, 2f64.powf(v("focus") / 100.0), gain(v("output")), v("mix") / 100.0, if bands_turn { 1.0 } else { 0.0 },
            one.drive[0], even(&one, 0), if self.curve.bands == 3 { 1.0 } else { 0.0 }];
    }
}

impl Effect for Saturator {
    const SPEC: &'static Spec = &SPEC;
    const CLAP_ID: &'static str = "org.aquila.ml-saturator";
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Distortion, ClapFeature::Stereo];
    const VST3_ID: [u8; 16] = *b"AquilaMlSatura01";
    const VST3_KIND: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Distortion];
    type Window = Window;

    fn new(rate: f32) -> Saturator {
        let rate = f64::from(rate);
        let steps: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        let mut made = Saturator {
            rate, lean: Lean::new(Shape::Soft, 0.0), curve: Curve::of(&steps), steps, split: [Tuning::flat(200.0, 4.0 * rate); 2], dry: [Tuning::flat(200.0, rate); 2], sides: [Side::new(), Side::new()], at: 0,
            glide: [Smooth::new(1.0, 20.0, rate); 14], goal: [1.0; 14],
        };
        made.tune();
        made
    }

    fn reset(&mut self) {
        self.sides = [Side::new(), Side::new()];
        for (glide, goal) in self.glide.iter_mut().zip(self.goal) { glide.jump(goal); }
    }

    fn set(&mut self, steps: &[i32], _: bool) {
        if self.steps != steps {
            self.steps.copy_from_slice(steps);
            self.tune();
        }
    }

    fn latency(&self) -> u32 { LATE as u32 }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], _: Option<(&[f32], &[f32])>, window: Option<&Window>) {
        let pivot = (std::f64::consts::PI * PIVOT / self.rate).tan();
        let mut loudest = 0f32;
        for i in 0..left.len() {
            let mut now = [0.0; 14];
            for ((now, glide), goal) in now.iter_mut().zip(&mut self.glide).zip(self.goal) { *now = glide.to(goal); }
            let [d0, d1, d2, l0, l1, l2, off, tilt, out, mix, turn, d, l, three] = now;
            self.at = (self.at + 1) % (LATE + 1);
            self.lean.to(self.curve.shape, off);
            for (v, side) in [&mut left[i], &mut right[i]].into_iter().zip(&mut self.sides) {
                loudest = loudest.max(v.abs());
                side.dry[self.at] = *v;
                let dry = f64::from(side.dry[(self.at + 1) % (LATE + 1)]);
                let turned = side.turned.iter_mut().zip(&self.dry).fold(dry, |v, (turned, t)| turned.whole(t, v));
                let dry = dry + turn * (turned - dry);
                let x = side.tilt[0].run(f64::from(*v), tilt, pivot);
                let (split, bend, lean, cuts) = (&mut side.split, &mut side.bend, &self.lean, &self.split);
                let y = side.over.run(x, |x| {
                    // Both run while one gives way to the other.
                    let one = if three < 1.0 { bend[3].lean(lean, x * d) * l } else { 0.0 };
                    if three == 0.0 { return one; }
                    let [low, rest] = split[0].split(&cuts[0], x);
                    let [mid, high] = split[1].split(&cuts[1], rest);
                    let low = split[2].whole(&cuts[1], low);
                    let bands = bend[0].lean(lean, low * d0) * l0 + bend[1].lean(lean, mid * d1) * l1 + bend[2].lean(lean, high * d2) * l2;
                    one + three * (bands - one)
                });
                let y = side.centre.run(side.tilt[1].run(y, 1.0 / tilt, pivot), self.rate);
                *v = ((dry + mix * (y - dry)) * out) as f32;
            }
        }
        if let Some(window) = window { window.level.push(loudest, 1.0); }
    }
}

const RED: Color = Color::rgb(0xf07a55);

/// The curve with the sound's own way over it, and the harmonics it gives a tone.
#[derive(Default)]
pub struct Window { level: crate::panel::History }

impl Extension for Window {
    fn render(&self, canvas: &mut Canvas, model: &dyn Model, state: &ViewState, _: &str) -> Option<Vec<Hit>> {
        let steps: Vec<i32> = PARAMS.iter().map(|p| model.plain(p.id).round() as i32).collect();
        let curve = Curve::of(&steps);
        let mut p = Panel::new(canvas, model, state, &SPEC, &PARAMS, RED);
        p.choice("bands", Rect::new(484.0, 12.0, 140.0, 26.0));
        // From -1 to 1 both ways; three bands have three curves.
        let well = p.well(Rect::new(16.0, 52.0, 196.0, 196.0));
        p.c.line(well.cx(), well.y, well.cx(), well.bottom(), 1.0, EDGE);
        p.c.line(well.x, well.cy(), well.right(), well.cy(), 1.0, EDGE);
        p.c.line(well.x, well.bottom(), well.right(), well.y, 1.0, EDGE.with_alpha(120));
        let loud = self.level.read().skip(crate::panel::History::LEN - 12).fold(0f32, |peak, (v, _)| peak.max(v)).min(1.0);
        let place = |x: f64, y: f64| (well.cx() + well.w / 2.0 * x as f32, well.cy() - well.h / 2.0 * y.clamp(-1.0, 1.0) as f32);
        for (band, color) in [RED, Color::rgb(0xf2c14e), Color::rgb(0x6fc3e8)].into_iter().enumerate().take(curve.bands) {
            let line = |reach: f64| (0..=80).map(|k| { let x = (f64::from(k) / 40.0 - 1.0) * reach; place(x, curve.at(x, band)) }).collect::<Vec<_>>();
            p.c.polyline(&line(1.0), 2.0, color.with_alpha(if loud > 0.001 { 110 } else { 255 }));
            if loud > 0.001 { p.c.polyline(&line(f64::from(loud)), 3.0, color); }
        }
        // The harmonics of a tone of -12 dB, from the first to the ninth, down to -80 dB.
        let well = p.well(Rect::new(226.0, 52.0, 398.0, 196.0));
        let bent: Vec<f64> = (0..256).map(|k| {
            let x = 0.25 * (std::f64::consts::TAU * f64::from(k) / 256.0).sin();
            (0..curve.bands).map(|band| curve.at(x, band)).sum::<f64>() / curve.bands as f64
        }).collect();
        let level = |n: u32| {
            let (s, c) = bent.iter().enumerate().fold((0.0, 0.0), |(s, c), (k, v)| { let (a, b) = (std::f64::consts::TAU * f64::from(n) * k as f64 / 256.0).sin_cos(); (s + v * a, c + v * b) });
            s.hypot(c)
        };
        let first = level(1).max(1e-9);
        let each = well.w / 9.0;
        for n in 1..=9u32 {
            let db = (20.0 * (level(n) / first).max(1e-6).log10()) as f32;
            let high = (well.h - 26.0) * ((db + 80.0) / 80.0).clamp(0.0, 1.0);
            let x = well.x + (n - 1) as f32 * each;
            let color = if n == 1 { MUTED } else if n % 2 == 0 { Color::rgb(0xf2c14e) } else { RED };
            p.c.fill_rrect(Rect::new(x + each * 0.24, well.bottom() - 20.0 - high, each * 0.52, high.max(1.5)), 3.0, color);
            p.c.text_center(Font::new(11), Rect::new(x, well.bottom() - 18.0, each, 14.0), MUTED, &n.to_string());
        }
        p.choice("character", Rect::new(16.0, 262.0, 304.0, 28.0));
        p.switch("auto", Rect::new(520.0, 262.0, 104.0, 28.0));
        if curve.bands == 1 {
            p.row(&["drive", "even", "focus", "mix", "output"], 16.0, 624.0, 384.0, 30.0);
        } else {
            p.row(&["drive", "even", "focus", "mix", "output"], 16.0, 330.0, 334.0, 15.0);
            p.row(&["low_split", "high_split"], 16.0, 330.0, 422.0, 15.0);
            p.row(&["low_drive", "mid_drive", "high_drive"], 340.0, 624.0, 334.0, 15.0);
            p.row(&["low_level", "mid_level", "high_level"], 340.0, 624.0, 422.0, 15.0);
        }
        Some(p.hits)
    }

    fn paint(&self, _: &mut Canvas, _: &dyn Model) {}
    fn click(&self, _: f32, _: f32, _: Option<&Arc<dyn GuiContext>>) -> bool { false }
}
