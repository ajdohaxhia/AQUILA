// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! ML Bus Comp: holds a drum or a mix bus together. One detector for both sides, looking ahead of nothing; the knee
//! widens as the ratio falls, and the automatic release lets go of a hit at once and of a loud passage slowly. The
//! curve and its smoothing in decibels follow Giannoulis, Massberg and Reiss, "Digital Dynamic Range Compressor Design"
//! (JAES 60, 2012).

use std::sync::Arc;

use lemon_small_fx::Spec;
use lemon_small_fx::editor::Extension;
use lemon_small_fx::view::{Hit, Model, ViewState};
use nih_plug::prelude::{ClapFeature, GuiContext, Vst3SubCategory};
use os_ui::{Canvas, Color, Rect};

use crate::Effect;
use crate::control::{Param, decibels, hertz, names, percent, switch};
use crate::filter::{Smooth, Svf, Tuning};
use crate::panel::{History, Panel, db};
use crate::shape::{Bend, Shape};

const RATIOS: [f64; 3] = [2.0, 4.0, 10.0];
/// The width of the knee at each ratio, in dB.
const KNEES: [f64; 3] = [12.0, 6.0, 3.0];
const ATTACKS: [f64; 6] = [0.1, 0.3, 1.0, 3.0, 10.0, 30.0];
const RELEASES: [f64; 4] = [100.0, 300.0, 600.0, 1200.0];
/// The automatic release: how fast it lets go of a hit, and how slowly it takes and leaves a passage, in ms.
const AUTO: (f64, f64, f64) = (100.0, 800.0, 2500.0);

const PARAMS: [Param; 10] = [
    decibels("threshold", "Threshold", -40, 0, -18),
    names("ratio", "Ratio", &["2:1", "4:1", "10:1"], 0),
    names("attack", "Attack ms", &["0.1", "0.3", "1", "3", "10", "30"], 4),
    names("release", "Release s", &["0.1", "0.3", "0.6", "1.2", "Auto"], 4),
    decibels("makeup", "Makeup", -6, 18, 0),
    decibels("range", "Range", 0, 40, 40),
    hertz("low_cut", "Low cut", 30.0, 300.0, 181).low("Off"),
    percent("mix", "Mix", 0, 100, 100),
    switch("clip", "Clip", false),
    switch("side_chain", "Side chain", true),
];

crate::describe!("ML Bus Comp", "Holds a drum or a mix bus together", (640, 404), PARAMS);

pub struct BusComp {
    rate: f64,
    steps: Vec<i32>,
    threshold: f64,
    ratio: usize,
    range: f64,
    low_cut: Option<Tuning>,
    clip: bool,
    side_chain: bool,
    key: [Svf; 2],
    /// The reduction in dB, and the slower one the automatic release adds.
    held: f64,
    slow: f64,
    attack: f64,
    release: f64,
    auto: Option<(f64, f64)>,
    makeup: Smooth,
    mix: Smooth,
    /// How far Clip is in, so that switching it does not click.
    clipped: Smooth,
    bend: [Bend; 2],
    column: (usize, f32, f64),
}

fn toward(ms: f64, rate: f64) -> f64 { (-1000.0 / (ms * rate)).exp() }

impl BusComp {
    fn tune(&mut self) {
        let v = |k: usize| f64::from(PARAMS[k].value(self.steps[k]));
        (self.threshold, self.ratio, self.range) = (v(0), self.steps[1].clamp(0, 2) as usize, v(5));
        self.attack = toward(ATTACKS[self.steps[2].clamp(0, 5) as usize], self.rate);
        let release = RELEASES.get(self.steps[3].max(0) as usize);
        self.release = toward(*release.unwrap_or(&AUTO.0), self.rate);
        self.auto = release.is_none().then(|| (toward(AUTO.1, self.rate), toward(AUTO.2, self.rate)));
        self.low_cut = (self.steps[6] > 0).then(|| Tuning::flat(v(6), self.rate));
        (self.clip, self.side_chain) = (self.steps[8] == 1, self.steps[9] == 1);
    }

    /// The reduction that a level of `level` dB asks for.
    fn curve(&self, level: f64) -> f64 {
        let (over, slope, knee) = (level - self.threshold, 1.0 - 1.0 / RATIOS[self.ratio], KNEES[self.ratio]);
        let cut = if 2.0 * over <= -knee { 0.0 } else if 2.0 * over < knee { slope * (over + knee / 2.0).powi(2) / (2.0 * knee) } else { slope * over };
        cut.min(self.range)
    }

    fn reduce(&mut self, level: f64) -> f64 {
        let cut = self.curve(level);
        let follow = |now: f64, to: f64, up: f64, down: f64| {
            let next = to + (now - to) * if to > now { up } else { down };
            if next < 1e-6 { 0.0 } else { next }
        };
        self.held = follow(self.held, cut, self.attack, self.release);
        self.slow = self.auto.map_or(0.0, |(up, down)| follow(self.slow, self.held, up, down));
        self.held.max(self.slow)
    }
}

impl Effect for BusComp {
    const SPEC: &'static Spec = &SPEC;
    const CLAP_ID: &'static str = "org.aquila.ml-bus-comp";
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Compressor, ClapFeature::Stereo];
    const VST3_ID: [u8; 16] = *b"AquilaMlBusCmp01";
    const VST3_KIND: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
    const KEYED: bool = true;
    type Window = Window;

    fn new(rate: f32) -> BusComp {
        let rate = f64::from(rate);
        let mut made = BusComp {
            rate, steps: PARAMS.iter().map(|p| p.start).collect(), threshold: 0.0, ratio: 0, range: 0.0, low_cut: None, clip: false, side_chain: true,
            key: Default::default(), held: 0.0, slow: 0.0, attack: 0.0, release: 0.0, auto: None, makeup: Smooth::new(1.0, 20.0, rate),
            mix: Smooth::new(1.0, 20.0, rate), clipped: Smooth::new(0.0, 10.0, rate), bend: Default::default(), column: (0, 0.0, 0.0),
        };
        made.tune();
        made
    }

    fn reset(&mut self) {
        (self.key, self.held, self.slow, self.bend) = (Default::default(), 0.0, 0.0, Default::default());
        self.makeup.jump(10f64.powf(f64::from(PARAMS[4].value(self.steps[4])) / 20.0));
        self.mix.jump(f64::from(PARAMS[7].value(self.steps[7])) / 100.0);
        self.clipped.jump(if self.clip { 1.0 } else { 0.0 });
    }

    fn set(&mut self, steps: &[i32], _: bool) {
        if self.steps != steps {
            self.steps.copy_from_slice(steps);
            self.tune();
        }
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], side: Option<(&[f32], &[f32])>, window: Option<&Window>) {
        let side = side.filter(|(l, r)| self.side_chain && l.len() >= left.len() && r.len() >= left.len());
        let makeup = 10f64.powf(f64::from(PARAMS[4].value(self.steps[4])) / 20.0);
        let mix = f64::from(PARAMS[7].value(self.steps[7])) / 100.0;
        let column = (self.rate * f64::from(COLUMN)) as usize;
        for i in 0..left.len() {
            let mut key = side.map_or([left[i], right[i]], |(l, r)| [l[i], r[i]]).map(|v| if v.is_finite() { f64::from(v) } else { 0.0 });
            if let Some(t) = &self.low_cut {
                for (v, filter) in key.iter_mut().zip(&mut self.key) { *v = filter.high(t, *v); }
            }
            let level = 20.0 * key[0].abs().max(key[1].abs()).max(1e-6).log10();
            let cut = self.reduce(level);
            let gain = 1.0 + self.mix.to(mix) * (self.makeup.to(makeup) * 10f64.powf(-cut / 20.0) - 1.0);
            let clipped = self.clipped.to(if self.clip { 1.0 } else { 0.0 });
            for (v, bend) in [&mut left[i], &mut right[i]].into_iter().zip(&mut self.bend) {
                let x = f64::from(*v) * gain;
                // It runs all the time, or its first sample would be drawn from an old one.
                let bent = bend.clear(Shape::Ceiling, x);
                *v = if clipped == 1.0 { bent } else { x + clipped * (bent - x) } as f32;
            }
            if let Some(window) = window {
                let (count, loudest, most) = &mut self.column;
                (*count, *loudest, *most) = (*count + 1, loudest.max(10f32.powf(level as f32 / 20.0)), most.max(cut));
                if *count >= column {
                    window.history.push(*loudest, 10f64.powf(-*most / 20.0) as f32);
                    self.column = (0, 0.0, 0.0);
                }
            }
        }
    }
}

const COLUMN: f32 = 0.012;
const AMBER: Color = Color::rgb(0xf0a94a);
const LOWEST: f32 = -48.0;
/// The most the picture and the needle tell, in dB of reduction.
const MOST: f32 = 20.0;

/// The loudness as it goes by with the threshold in it, what is taken off hanging from the top, and a needle.
#[derive(Default)]
pub struct Window { history: History }

impl Extension for Window {
    fn render(&self, canvas: &mut Canvas, model: &dyn Model, state: &ViewState, _: &str) -> Option<Vec<Hit>> {
        let mut p = Panel::new(canvas, model, state, &SPEC, &PARAMS, AMBER);
        p.switch("side_chain", Rect::new(520.0, 12.0, 104.0, 26.0));
        let well = p.well(Rect::new(16.0, 52.0, 408.0, 164.0));
        let y = |level: f32| well.y + well.h * (level.clamp(LOWEST, 0.0) / LOWEST);
        for level in [-12.0, -24.0, -36.0] { p.grid(well, y(level), &format!("{level:.0}")); }
        let mut taken = vec![(well.x, well.y)];
        for (k, (level, gain)) in self.history.read().enumerate() {
            let (x, width) = p.column(well, k);
            let top = y(db(level));
            p.c.fill_rect(Rect::new(x, top, width, well.bottom() - top), Color::rgb(0x8f97a8).with_alpha(90));
            taken.push((x, well.y + well.h * (-db(gain) / MOST).clamp(0.0, 1.0)));
        }
        taken.push((well.right(), taken.last().unwrap().1));
        p.c.polyline(&taken[1..], 1.5, AMBER);
        taken.push((well.right(), well.y));
        p.c.fill_polygon(&taken, AMBER.with_alpha(70));
        let threshold = y(p.value("threshold"));
        p.c.line(well.x, threshold, well.right(), threshold, 1.5, Color::rgb(0xf4f6fa));
        // The needle follows the last eighth of a second.
        let recent = self.history.read().skip(History::LEN - 10).map(|(_, gain)| -db(gain)).sum::<f32>() / 10.0;
        p.needle(Rect::new(436.0, 52.0, 188.0, 164.0), &[0, 2, 4, 6, 10, 15, 20], recent);
        p.titled("ratio", Rect::new(16.0, 246.0, 132.0, 26.0));
        p.titled("attack", Rect::new(164.0, 246.0, 228.0, 26.0));
        p.titled("release", Rect::new(408.0, 246.0, 216.0, 26.0));
        p.row(&["threshold", "makeup", "range", "low_cut", "mix"], 16.0, 526.0, 340.0, 23.0);
        p.switch("clip", Rect::new(542.0, 326.0, 82.0, 28.0));
        Some(p.hits)
    }

    fn paint(&self, _: &mut Canvas, _: &dyn Model) {}
    fn click(&self, _: f32, _: f32, _: Option<&Arc<dyn GuiContext>>) -> bool { false }
}
