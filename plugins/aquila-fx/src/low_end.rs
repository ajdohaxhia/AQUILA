// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! ML Low End: for basses and kicks that play one note at a time. It adds the octave below, and harmonics that let a
//! small speaker tell the note. Both keep their share however loud the note is, as they are made of its shape and get
//! its loudness back afterwards (Larsen and Aarts, "Audio Bandwidth Extension", 2004).

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use lemon_small_fx::Spec;
use lemon_small_fx::editor::Extension;
use lemon_small_fx::view::{Hit, Model, ViewState};
use nih_plug::prelude::{ClapFeature, GuiContext, Vst3SubCategory};
use os_ui::{Canvas, Color, Font, Rect};

use crate::Effect;
use crate::control::{Param, decibels, hertz, percent, switch};
use crate::filter::{Crossover, Smooth, Steep, Svf, Tuning};
use crate::panel::{EDGE, MUTED, Panel, TEXT, db};

const PARAMS: [Param; 9] = [
    hertz("range", "Range", 40.0, 160.0, 397),
    decibels("sub", "Octave below", -48, 6, -12).low("Off"),
    percent("harmonics", "Harmonics", 0, 100, 30),
    percent("colour", "Even to odd", 0, 100, 50),
    decibels("lows", "Lows", -24, 6, 0),
    hertz("low_cut", "Low cut", 20.0, 60.0, 122).low("Off"),
    decibels("output", "Output", -24, 12, 0),
    percent("mix", "Mix", 0, 100, 100),
    switch("listen", "Added only", false),
];

crate::describe!("ML Low End", "Adds the octave below a bass, and harmonics that small speakers can play", (640, 404), PARAMS);

/// How long the loudness of the lows takes to rise and to fall, in ms, and the quietest it is told apart from nothing.
const FOLLOW: (f64, f64) = (0.5, 60.0);
const FLOOR: f64 = 1e-5;

/// How much there is of each harmonic from the second to the ninth: enough of the high ones that a phone, which plays
/// nothing under 250 Hz, tells the note of an 808.
const HARMONICS: [f64; 8] = [0.62, 0.62, 0.5, 0.5, 0.42, 0.42, 0.34, 0.34];

/// What is made of the lows of both sides together.
#[derive(Clone, Copy, Debug, Default)]
struct Maker { loud: f64, sign: f64, armed: bool, /** Samples since the last wave began, and the filter for its octave. */ count: f64, under: Option<Tuning>, hz: f64, sub: Steep, up: Steep, down: Steep }

pub struct LowEnd {
    rate: f64,
    steps: Vec<i32>,
    cross: Tuning,
    under: f64,
    over: Tuning,
    top: Tuning,
    low_cut: Option<Tuning>,
    follow: (f64, f64),
    listen: bool,
    split: [Crossover; 2],
    cut: [Svf; 2],
    maker: Maker,
    /// The octave, the harmonics, the colour, the lows, the output, the mix and how much of all this there is.
    glide: [Smooth; 7],
    goal: [f64; 7],
}

impl LowEnd {
    fn tune(&mut self) {
        let v = |k: usize| f64::from(PARAMS[k].value(self.steps[k]));
        let gain = |db: f64| 10f64.powf(db / 20.0);
        self.cross = Tuning::flat(v(0), self.rate);
        self.under = 0.6 * v(0);
        self.over = Tuning::flat(0.95 * v(0), self.rate);
        self.top = Tuning::flat(4.0 * v(0), self.rate);
        self.low_cut = (self.steps[5] > 0).then(|| Tuning::flat(v(5), self.rate));
        let sub = if self.steps[1] == 0 { 0.0 } else { gain(v(1)) };
        // With nothing to add or to change, the sound passes as it is: the split would turn its phase.
        let idle = sub == 0.0 && self.steps[2] == 0 && v(4) == 0.0 && self.low_cut.is_none();
        self.goal = [sub, v(2) / 100.0, v(3) / 100.0, gain(v(4)), gain(v(6)), v(7) / 100.0, if idle { 0.0 } else { 1.0 }];
    }

    /// The octave below and the harmonics of `b`, the lows.
    fn make(&mut self, b: f64, colour: f64) -> [f64; 2] {
        let m = &mut self.maker;
        let loud = b.abs().max(FLOOR);
        m.loud = loud + (m.loud - loud) * if loud > m.loud { self.follow.0 } else { self.follow.1 };
        // One turn of the sign for each wave, however wavy its bottom is.
        if b < -0.25 * m.loud { m.armed = true; }
        m.count += 1.0;
        if m.armed && b >= 0.0 {
            // Over the octave lies a fifth, at one and a half times the note: the filter goes between them, with the note.
            let hz = self.rate / m.count;
            m.hz = if m.hz > 0.0 && (0.7..1.4).contains(&(hz / m.hz)) { 0.6 * m.hz + 0.4 * hz } else { hz };
            m.under = Some(Tuning::flat((0.75 * m.hz).clamp(12.0, self.under), self.rate));
            (m.sign, m.armed, m.count) = (-m.sign, false, 0.0);
        }
        let sub = match &m.under { Some(t) => m.sub.low(t, b * m.sign), None => 0.0 };
        let u = (b / m.loud).clamp(-1.0, 1.0);
        // The harmonics of a sine one by one (Chebyshev's polynomials): the even ones, and the odd.
        let (mut one, mut two, mut parts) = (1.0, u, [0.0; 2]);
        for (k, share) in HARMONICS.into_iter().enumerate() {
            (one, two) = (two, 2.0 * u * two - one);
            parts[k % 2] += share * two;
        }
        let bent = m.loud * ((1.0 - colour) * parts[0] + colour * parts[1]);
        // Nothing of a silence but silence.
        let bent = if m.loud > 2.0 * FLOOR { bent } else { 0.0 };
        let up = m.up.high(&self.over, bent);
        [sub, m.down.low(&self.top, up)]
    }
}

impl Effect for LowEnd {
    const SPEC: &'static Spec = &SPEC;
    const CLAP_ID: &'static str = "org.aquila.ml-low-end";
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Equalizer, ClapFeature::Stereo];
    const VST3_ID: [u8; 16] = *b"AquilaMlLowEnd01";
    const VST3_KIND: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Eq];
    type Window = Window;

    fn new(rate: f32) -> LowEnd {
        let rate = f64::from(rate);
        let t = Tuning::flat(100.0, rate);
        let follow = |ms: f64| (-1000.0 / (ms * rate)).exp();
        let mut made = LowEnd {
            rate, steps: PARAMS.iter().map(|p| p.start).collect(), cross: t, under: 60.0, over: t, top: t, low_cut: None,
            follow: (follow(FOLLOW.0), follow(FOLLOW.1)), listen: false, split: Default::default(), cut: Default::default(),
            maker: Maker { sign: 1.0, ..Maker::default() }, glide: [Smooth::new(0.0, 20.0, rate); 7], goal: [0.0; 7],
        };
        made.tune();
        made
    }

    fn reset(&mut self) {
        (self.split, self.cut, self.maker) = (Default::default(), Default::default(), Maker { sign: 1.0, ..Maker::default() });
        for (glide, goal) in self.glide.iter_mut().zip(self.goal) { glide.jump(goal); }
    }

    fn set(&mut self, steps: &[i32], listen: bool) {
        if self.steps != steps {
            self.steps.copy_from_slice(steps);
            self.tune();
        }
        self.listen = listen && steps[8] == 1;
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], _: Option<(&[f32], &[f32])>, window: Option<&Window>) {
        let mut seen = [0f64; 3];
        for i in 0..left.len() {
            let mut now = [0.0; 7];
            for ((now, glide), goal) in now.iter_mut().zip(&mut self.glide).zip(self.goal) { *now = glide.to(goal); }
            let [sub, harmonics, colour, lows, out, mix, there] = now;
            let input = [f64::from(left[i]), f64::from(right[i])];
            let bands = [self.split[0].split(&self.cross, input[0]), self.split[1].split(&self.cross, input[1])];
            let b = (bands[0][0] + bands[1][0]) / 2.0;
            let [octave, bent] = self.make(b, colour);
            let added = octave * sub + bent * harmonics;
            for (seen, v) in seen.iter_mut().zip([octave * sub, b * lows, bent * harmonics]) { *seen = seen.max(v.abs()); }
            for ((v, input), ([low, high], cut)) in [&mut left[i], &mut right[i]].into_iter().zip(input).zip(bands.into_iter().zip(&mut self.cut)) {
                let mut y = if self.listen { added } else { lows * low + high + added };
                if let Some(t) = &self.low_cut { y = cut.high(t, y); }
                // Mixed with the plain sound turned as the split has turned the other, or the lows would cancel.
                let wet = if self.listen { y } else { input + there * (low + high - input + mix * (y - low - high)) };
                *v = (wet * out) as f32;
            }
        }
        if let Some(window) = window { window.tell(seen, left.len() as f64 / self.rate); }
    }
}

const VIOLET: Color = Color::rgb(0xb08cf5);

/// The lows as they are, the octave below them and the harmonics above, each as high as it is loud.
#[derive(Default)]
pub struct Window { levels: [AtomicU32; 3] }

impl Window {
    /// The loudest of a block that lasts `seconds`; the levels fall by half in a tenth of a second.
    fn tell(&self, seen: [f64; 3], seconds: f64) {
        for (level, seen) in self.levels.iter().zip(seen) {
            let held = f32::from_bits(level.load(Relaxed)) * 0.5f64.powf(seconds / 0.1) as f32;
            level.store(held.max(seen as f32).to_bits(), Relaxed);
        }
    }
}

impl Extension for Window {
    fn render(&self, canvas: &mut Canvas, model: &dyn Model, state: &ViewState, _: &str) -> Option<Vec<Hit>> {
        let mut p = Panel::new(canvas, model, state, &SPEC, &PARAMS, VIOLET);
        p.switch("listen", Rect::new(520.0, 12.0, 104.0, 26.0));
        let well = p.well(Rect::new(16.0, 52.0, 608.0, 150.0));
        // 16 Hz to 1 kHz.
        let x = |hz: f32| well.x + well.w * (hz / 16.0).log2() / 6.0;
        for (hz, name) in [(31.25, "31"), (62.5, "63"), (125.0, "125"), (250.0, "250"), (500.0, "500")] {
            p.c.line(x(hz), well.y, x(hz), well.bottom() - 18.0, 1.0, EDGE.with_alpha(110));
            p.c.text_center(Font::new(10), Rect::new(x(hz) - 20.0, well.bottom() - 16.0, 40.0, 13.0), MUTED, name);
        }
        let range = p.value("range");
        let level = |k: usize| ((db(f32::from_bits(self.levels[k].load(Relaxed))) + 54.0) / 54.0).clamp(0.02, 1.0);
        let floor = well.bottom() - 18.0;
        for (middle, spread, color, k) in [(range * 1.6, 1.05, VIOLET, 2), (range * 0.62, 0.8, Color::rgb(0x8f97a8), 1), (range * 0.31, 0.7, Color::rgb(0x6fc3e8), 0)] {
            let high = (floor - well.y - 8.0) * level(k);
            let hump: Vec<_> = (0..=48).map(|n| {
                let off = (n as f32 / 24.0 - 1.0) * 2.4;
                let hz = middle * 2f32.powf(off * spread);
                (x(hz).clamp(well.x, well.right()), floor - high * (-off * off * 1.6).exp())
            }).collect();
            let mut face = hump.clone();
            face.push((hump[48].0, floor));
            face.push((hump[0].0, floor));
            p.c.fill_polygon(&face, color.with_alpha(60));
            p.c.polyline(&hump, 2.0, color);
        }
        p.c.line(x(range), well.y, x(range), floor, 1.5, TEXT.with_alpha(150));
        p.row(&["sub", "harmonics", "colour", "lows"], 40.0, 600.0, 262.0, 27.0);
        p.row(&["range", "low_cut", "output", "mix"], 40.0, 600.0, 352.0, 17.0);
        Some(p.hits)
    }

    fn paint(&self, _: &mut Canvas, _: &dyn Model) {}
    fn click(&self, _: f32, _: f32, _: Option<&Arc<dyn GuiContext>>) -> bool { false }
}
