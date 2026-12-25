// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! ML Gate: silences what lies between the notes. It opens on the loudness of its own track or, through the side chain,
//! of another one, which is filtered first; two levels, one to open and a lower one to close, keep it from chattering.
//! Turned round it ducks instead: the key pushes the sound down.

use std::f32::consts::PI;

use lemon_small_fx::Spec;
use lemon_small_fx::editor::Extension;
use lemon_small_fx::view::{Hit, Model, ViewState};
use nih_plug::prelude::{ClapFeature, GuiContext, Vst3SubCategory};
use os_ui::{Canvas, Color, Rect};
use std::sync::Arc;

use crate::Effect;
use crate::control::{Param, decibels, hertz, names, switch, time};
use crate::filter::{Delay, Highest, Svf, Tuning};
use crate::panel::{History, Panel, db};

/// The key's loudness is its highest peak of this long: half a turn of 40 Hz fits in, so a low note does not flutter.
/// A shorter Hold shortens it, as it holds the gate too.
const WINDOW_MS: f32 = 12.5;
/// The quietest a closed gate can be set to; there it is silent.
const DEEPEST: f32 = -80.0;

const PARAMS: [Param; 12] = [
    decibels("threshold", "Threshold", -80, 0, -40),
    decibels("hysteresis", "Hysteresis", 0, 20, 4),
    decibels("range", "Range", -80, 0, -40).low("Silent"),
    time("attack", "Attack", 0.02, 100.0, 227),
    time("hold", "Hold", 5.0, 1000.0, 235),
    time("release", "Release", 5.0, 2000.0, 318),
    names("look", "Look-ahead", &["Off", "1 ms", "5 ms"], 0),
    names("mode", "Mode", &["Gate", "Duck"], 0),
    hertz("low_cut", "Low cut", 20.0, 4000.0, 0).low("Off"),
    hertz("high_cut", "High cut", 200.0, 20_000.0, 600).high("Off"),
    switch("side_chain", "Side chain", true),
    switch("listen", "Listen", false),
];

crate::describe!("ML Gate", "Silences what lies between the notes, opened by its own track or another", (640, 418), PARAMS);

#[derive(Clone, Copy, Debug, PartialEq)]
struct Settings {
    open: f32,
    stay: f32,
    /// The gain of the closed gate, in dB (`DEEPEST`: silence).
    range: f32,
    attack: f32,
    hold: i64,
    window: usize,
    release: f32,
    look: usize,
    duck: bool,
    low_cut: Option<Tuning>,
    high_cut: Option<Tuning>,
    side_chain: bool,
    listen: bool,
}

/// Which way the gain goes.
#[derive(Clone, Copy, PartialEq)]
enum Way { Attack, Release }

pub struct Gate {
    rate: f32,
    steps: Vec<i32>,
    set: Settings,
    key: [[Svf; 2]; 2],
    highest: Highest,
    late: [Delay; 2],
    open: bool,
    left: i64,
    way: Way,
    /// How far the attack is, 0 to 1.
    x: f32,
    gain: f32,
    column: (usize, f32, f32),
}

fn gain(db: f32) -> f32 { 10f32.powf(db / 20.0) }

impl Gate {
    fn settings(rate: f32, steps: &[i32]) -> Settings {
        let v = |k: usize| PARAMS[k].value(steps[k]);
        let frames = |ms: f32| ms * rate / 1000.0;
        Settings {
            open: gain(v(0)),
            stay: gain(v(0) - v(1)),
            range: v(2),
            attack: frames(v(3)).max(1.0),
            hold: (frames(v(4)) - frames(WINDOW_MS)).max(0.0) as i64,
            window: frames(v(4).min(WINDOW_MS)).round() as usize,
            release: frames(v(5)).max(1.0),
            look: frames([0.0, 1.0, 5.0][steps[6].clamp(0, 2) as usize]).round() as usize,
            duck: steps[7] == 1,
            low_cut: (steps[8] > 0).then(|| Tuning::flat(f64::from(v(8)), f64::from(rate))),
            high_cut: (steps[9] < 600).then(|| Tuning::flat(f64::from(v(9)), f64::from(rate))),
            side_chain: steps[10] == 1,
            listen: steps[11] == 1,
        }
    }

    /// The gains at rest and when the key is over the threshold, in dB.
    fn ends(&self) -> (f32, f32) { if self.set.duck { (0.0, self.set.range) } else { (self.set.range, 0.0) } }

    /// The next gain, once the key is as loud as `peak`.
    fn step(&mut self, peak: f32) -> f32 {
        if peak >= self.set.open || self.open && peak >= self.set.stay {
            (self.open, self.left) = (true, self.set.hold);
        } else if self.left > 0 {
            self.left -= 1;
        } else {
            self.open = false;
        }
        let (rest_db, act_db) = self.ends();
        let level = |db: f32| if db <= DEEPEST { 0.0 } else { gain(db) };
        let (rest, act) = (level(rest_db), level(act_db));
        let way = if self.open { Way::Attack } else { Way::Release };
        if way != self.way {
            self.way = way;
            // Turned halfway, it goes on from where it is.
            self.x = if way == Way::Attack && rest != act { (1.0 - 2.0 * (self.gain - rest) / (act - rest)).clamp(-1.0, 1.0).acos() / PI } else { 0.0 };
        }
        match way {
            Way::Attack => {
                self.x = (self.x + 1.0 / self.set.attack).min(1.0);
                self.gain = if self.x >= 1.0 { act } else { rest + (act - rest) * (1.0 - (PI * self.x).cos()) / 2.0 };
            }
            Way::Release if self.gain != rest => {
                // A straight line in decibels over the whole range.
                let (from, to) = (self.gain.max(gain(DEEPEST)), gain(rest_db.max(DEEPEST)));
                let next = from * gain((rest_db - act_db) / self.set.release);
                self.gain = if (rest_db < act_db && next <= to) || (rest_db > act_db && next >= to) || rest_db == act_db { rest } else { next };
            }
            Way::Release => {}
        }
        self.gain
    }
}

impl Effect for Gate {
    const SPEC: &'static Spec = &SPEC;
    const CLAP_ID: &'static str = "org.aquila.ml-gate";
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Gate, ClapFeature::Stereo];
    const VST3_ID: [u8; 16] = *b"AquilaMlGate0001";
    const VST3_KIND: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
    const KEYED: bool = true;
    type Window = Window;

    fn new(rate: f32) -> Gate {
        let steps: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        let longest = (0.005 * rate).ceil() as usize + 1;
        Gate {
            rate, set: Gate::settings(rate, &steps), steps, key: Default::default(), highest: Highest::new((WINDOW_MS * rate / 1000.0).round() as usize),
            late: [Delay::new(longest), Delay::new(longest)], open: false, left: 0, way: Way::Release, x: 0.0, gain: 0.0, column: (0, 0.0, 1.0),
        }
    }

    fn reset(&mut self) {
        self.key = Default::default();
        self.highest.clear();
        self.late.iter_mut().for_each(Delay::clear);
        (self.open, self.left, self.way, self.x) = (false, 0, Way::Release, 0.0);
        let rest = self.ends().0;
        self.gain = if rest <= DEEPEST { 0.0 } else { gain(rest) };
    }

    fn set(&mut self, steps: &[i32], listen: bool) {
        if self.steps != steps {
            self.steps.copy_from_slice(steps);
            self.set = Gate::settings(self.rate, steps);
            self.highest.over(self.set.window);
        }
        self.set.listen = listen && steps[11] == 1;
    }

    fn latency(&self) -> u32 { self.set.look as u32 }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], side: Option<(&[f32], &[f32])>, window: Option<&Window>) {
        let side = side.filter(|(l, r)| self.set.side_chain && l.len() >= left.len() && r.len() >= left.len());
        let column = (self.rate * COLUMN) as usize;
        for i in 0..left.len() {
            let mut key = side.map_or([left[i], right[i]], |(l, r)| [l[i], r[i]]);
            for (v, [low, high]) in key.iter_mut().zip(&mut self.key) {
                let mut x = if v.is_finite() { f64::from(*v) } else { 0.0 };
                if let Some(t) = &self.set.low_cut { x = low.high(t, x); }
                if let Some(t) = &self.set.high_cut { x = high.low(t, x); }
                *v = x as f32;
            }
            let peak = self.highest.push(key[0].abs().max(key[1].abs()));
            let gain = self.step(peak);
            for ((v, late), key) in [&mut left[i], &mut right[i]].into_iter().zip(&mut self.late).zip(key) {
                late.push(*v);
                let x = late.tap(self.set.look);
                *v = if self.set.listen { key } else if gain == 1.0 { x } else { x * gain };
            }
            if let Some(window) = window {
                let (count, highest, lowest) = &mut self.column;
                (*count, *highest, *lowest) = (*count + 1, highest.max(peak), lowest.min(gain));
                if *count >= column {
                    window.history.push(*highest, *lowest);
                    self.column = (0, 0.0, 1.0);
                }
            }
        }
    }
}

/// The seconds of a column of the window's picture.
const COLUMN: f32 = 0.012;
const GREEN: Color = Color::rgb(0x62d58c);
const LOWEST: f32 = -80.0;

/// The key's loudness as it goes by, the two levels of the gate in it, and what it lets through.
#[derive(Default)]
pub struct Window { history: History }

impl Extension for Window {
    fn render(&self, canvas: &mut Canvas, model: &dyn Model, state: &ViewState, _: &str) -> Option<Vec<Hit>> {
        let mut p = Panel::new(canvas, model, state, &SPEC, &PARAMS, GREEN);
        let well = p.well(Rect::new(16.0, 52.0, 608.0, 176.0));
        let y = |level: f32| well.y + well.h * (level.clamp(LOWEST, 0.0) / LOWEST);
        for level in [-20.0, -40.0, -60.0] { p.grid(well, y(level), &format!("{level:.0}")); }
        for (k, (key, gain)) in self.history.read().enumerate() {
            let (x, width) = p.column(well, k);
            // The key, bright where the gate lets the sound through.
            let through = ((db(gain) - LOWEST) / -LOWEST).clamp(0.0, 1.0);
            let top = y(db(key));
            p.c.fill_rect(Rect::new(x, top, width, well.bottom() - top), GREEN.with_alpha(28 + (150.0 * through) as u8));
        }
        let open = p.value("threshold");
        let stay = open - p.value("hysteresis");
        p.c.fill_rect(Rect::new(well.x, y(open), well.w, y(stay) - y(open)), Color::rgb(0xffffff).with_alpha(18));
        p.c.line(well.x, y(open), well.right(), y(open), 1.5, Color::rgb(0xf4f6fa));
        p.c.line(well.x, y(stay), well.right(), y(stay), 1.0, Color::rgb(0xf4f6fa).with_alpha(110));
        p.choice("mode", Rect::new(484.0, 12.0, 140.0, 26.0));
        p.row(&["threshold", "hysteresis", "range", "attack", "hold", "release"], 16.0, 624.0, 280.0, 23.0);
        // The key: whose it is, what is left out of it, and how it sounds.
        p.switch("side_chain", Rect::new(32.0, 362.0, 104.0, 28.0));
        p.row(&["low_cut", "high_cut"], 152.0, 352.0, 372.0, 15.0);
        p.switch("listen", Rect::new(368.0, 362.0, 74.0, 28.0));
        p.choice("look", Rect::new(464.0, 362.0, 160.0, 28.0));
        p.c.text_center(os_ui::Font::new(12), Rect::new(464.0, 343.0, 160.0, 15.0), crate::panel::MUTED, PARAMS[6].name);
        Some(p.hits)
    }

    fn paint(&self, _: &mut Canvas, _: &dyn Model) {}
    fn click(&self, _: f32, _: f32, _: Option<&Arc<dyn GuiContext>>) -> bool { false }
}
