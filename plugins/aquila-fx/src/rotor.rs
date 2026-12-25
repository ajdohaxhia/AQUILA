// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! ML Rotor: the cabinet of an electric organ, whose horn and drum turn in front of two microphones. Each is heard
//! nearer and farther (a delay that swings, so the pitch does too), louder when it faces the microphone and duller when
//! it faces away, and once more from the back of the cabinet (Smith, Serafin, Abel and Berners, "Doppler Simulation and
//! the Leslie", DAFx-02). They take their time to change speed, the heavy drum more than the horn.

use std::f64::consts::{PI, TAU};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use lemon_small_fx::Spec;
use lemon_small_fx::editor::Extension;
use lemon_small_fx::view::{Hit, Model, ViewState};
use nih_plug::prelude::{ClapFeature, GuiContext, Vst3SubCategory};
use os_ui::{Canvas, Color, Rect};

use crate::Effect;
use crate::control::{Param, decibels, names, percent};
use crate::filter::{Crossover, Delay, Smooth, Tuning};
use crate::panel::{EDGE, Panel, WELL};
use crate::shape::{Bend, Shape};

const PARAMS: [Param; 8] = [
    names("speed", "Speed", &["Stop", "Slow", "Fast"], 1),
    percent("weight", "Weight", 0, 200, 100),
    decibels("drive", "Drive", 0, 24, 3),
    percent("balance", "Drum to horn", -100, 100, 0),
    percent("depth", "Depth", 0, 100, 70),
    percent("spread", "Microphones", 0, 100, 80),
    percent("mix", "Mix", 0, 100, 100),
    decibels("output", "Output", -18, 18, 0),
];

crate::describe!("ML Rotor", "The turning horn and drum of an organ's cabinet", (640, 404), PARAMS);

/// The horn takes what is over this, the drum the rest, in Hz.
const SPLIT: f64 = 800.0;
/// Turns in a second, slow and fast, and the seconds a change of speed takes (63 %).
const HORN: Body = Body { slow: 0.8, fast: 6.7, takes: 0.55, reach: 0.18 };
const DRUM: Body = Body { slow: 0.68, fast: 5.8, takes: 1.7, reach: 0.12 };
/// Metres that sound goes in a second.
const SOUND: f64 = 343.0;

#[derive(Clone, Copy)]
struct Body { slow: f64, fast: f64, takes: f64, /// How far its mouth is from the axis, in metres.
    reach: f64 }

impl Body {
    fn speed(&self, step: i32) -> f64 { match step { 0 => 0.0, 1 => self.slow, _ => self.fast } }
}

/// One of the two that turn: what it plays, where it is, and what the two microphones hear of it dulled.
struct Turning { body: Body, line: Delay, turn: f64, speed: f64, dull: [f64; 2] }

impl Turning {
    fn new(body: Body, rate: f64) -> Turning { Turning { body, line: Delay::new((0.012 * rate) as usize), turn: 0.0, speed: body.slow, dull: [0.0; 2] } }

    /// Moves on by one sample towards `goal` turns a second.
    fn go(&mut self, goal: f64, weight: f64, rate: f64) {
        self.speed += (goal - self.speed) * (1.0 - (-1.0 / (self.body.takes * weight.max(0.02) * rate)).exp());
        self.turn = (self.turn + self.speed / rate).fract();
    }

    /// What the microphone at `at` radians hears; `sense` is the way it turns.
    fn hear(&mut self, mic: usize, at: f64, sense: f64, depth: f64, dulled: f64, rate: f64) -> f64 {
        let angle = sense * self.turn * TAU - at;
        let mut heard = 0.0;
        // The mouth itself, and its sound off the back of the cabinet.
        for (angle, wait, loud) in [(angle, 0.0, 1.0), (angle + PI, 0.0023, 0.3)] {
            let near = angle.cos();
            let far = self.body.reach * depth * (1.0 - near) / SOUND + wait;
            let louder = 1.0 - 0.42 * depth * (1.0 - near);
            heard += loud * louder * f64::from(self.line.between((1.0 + far * rate) as f32));
        }
        // Facing away it loses its highs.
        let away = depth * (1.0 - angle.cos()) / 2.0;
        self.dull[mic] += (heard - self.dull[mic]) * dulled;
        heard + away * 0.7 * (self.dull[mic] - heard)
    }
}

pub struct Rotor {
    rate: f64,
    steps: Vec<i32>,
    split: Crossover,
    /// The plain sound turned as the split turns the other, to be mixed with it.
    turned: [Crossover; 2],
    tuning: Tuning,
    bend: Bend,
    horn: Turning,
    drum: Turning,
    /// Drive, the horn's and the drum's level, depth, the microphones' angle, mix, output, and whether there is any of it.
    glide: [Smooth; 8],
    goal: [f64; 8],
}

impl Rotor {
    fn tune(&mut self) {
        let v = |k: usize| f64::from(PARAMS[k].value(self.steps[k]));
        let gain = |db: f64| 10f64.powf(db / 20.0);
        let balance = v(3) / 100.0;
        self.goal = [gain(v(2)), (1.0 + balance).min(1.0), (1.0 - balance).min(1.0), v(4) / 100.0, v(5) / 100.0 * PI / 2.0, v(6) / 100.0, gain(v(7)), if self.steps[6] == 0 { 0.0 } else { 1.0 }];
    }
}

impl Effect for Rotor {
    const SPEC: &'static Spec = &SPEC;
    const CLAP_ID: &'static str = "org.aquila.ml-rotor";
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Tremolo, ClapFeature::Stereo];
    const VST3_ID: [u8; 16] = *b"AquilaMlRotor001";
    const VST3_KIND: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Modulation];
    type Window = Window;

    fn new(rate: f32) -> Rotor {
        let rate = f64::from(rate);
        let mut made = Rotor {
            rate, steps: PARAMS.iter().map(|p| p.start).collect(), split: Crossover::default(), turned: Default::default(), tuning: Tuning::flat(SPLIT, rate), bend: Bend::default(),
            horn: Turning::new(HORN, rate), drum: Turning::new(DRUM, rate), glide: [Smooth::new(1.0, 20.0, rate); 8], goal: [1.0; 8],
        };
        made.tune();
        made
    }

    fn reset(&mut self) {
        (self.split, self.turned, self.bend) = (Crossover::default(), Default::default(), Bend::default());
        (self.horn, self.drum) = (Turning::new(HORN, self.rate), Turning::new(DRUM, self.rate));
        // It is at its speed when a song starts.
        for turning in [&mut self.horn, &mut self.drum] { turning.speed = turning.body.speed(self.steps[0]); }
        for (glide, goal) in self.glide.iter_mut().zip(self.goal) { glide.jump(goal); }
    }

    fn set(&mut self, steps: &[i32], _: bool) {
        if self.steps != steps {
            self.steps.copy_from_slice(steps);
            self.tune();
        }
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], _: Option<(&[f32], &[f32])>, window: Option<&Window>) {
        let weight = f64::from(PARAMS[1].value(self.steps[1])) / 100.0;
        let goals = [HORN.speed(self.steps[0]), DRUM.speed(self.steps[0])];
        let dulled = 1.0 - (-TAU * 1800.0 / self.rate).exp();
        for i in 0..left.len() {
            let mut now = [0.0; 8];
            for ((now, glide), goal) in now.iter_mut().zip(&mut self.glide).zip(self.goal) { *now = glide.to(goal); }
            let [drive, horn, drum, depth, mics, mix, out, there] = now;
            let input = [f64::from(left[i]), f64::from(right[i])];
            // One valve before both of them, as loud at the usual level as it came.
            let x = self.bend.clear(Shape::Soft, (input[0] + input[1]) / 2.0 * drive) / drive.sqrt();
            let [low, high] = self.split.split(&self.tuning, x);
            self.horn.line.push(high as f32);
            self.drum.line.push(low as f32);
            self.horn.go(goals[0], weight, self.rate);
            self.drum.go(goals[1], weight, self.rate);
            for (mic, ((v, input), turned)) in [&mut left[i], &mut right[i]].into_iter().zip(input).zip(&mut self.turned).enumerate() {
                let input = input + there * (turned.whole(&self.tuning, input) - input);
                let at = if mic == 0 { -mics } else { mics };
                let wet = horn * self.horn.hear(mic, at, 1.0, depth, dulled, self.rate) + drum * self.drum.hear(mic, at, -1.0, depth, dulled, self.rate);
                *v = ((input + mix * (wet - input)) * out) as f32;
            }
        }
        if let Some(window) = window {
            window.horn.store((self.horn.turn as f32).to_bits(), Relaxed);
            window.drum.store((self.drum.turn as f32).to_bits(), Relaxed);
        }
    }
}

const GOLD: Color = Color::rgb(0xd9b45b);

/// The cabinet from above: the horn over the drum, turning as they are heard, and the two microphones.
#[derive(Default)]
pub struct Window { horn: AtomicU32, drum: AtomicU32 }

impl Extension for Window {
    fn render(&self, canvas: &mut Canvas, model: &dyn Model, state: &ViewState, _: &str) -> Option<Vec<Hit>> {
        let mut p = Panel::new(canvas, model, state, &SPEC, &PARAMS, GOLD);
        p.choice("speed", Rect::new(420.0, 12.0, 204.0, 26.0));
        let well = p.well(Rect::new(16.0, 52.0, 608.0, 206.0));
        let turn = |at: &AtomicU32| f32::from_bits(at.load(Relaxed)) * std::f32::consts::TAU;
        let (horn, drum) = (turn(&self.horn), -turn(&self.drum));
        let (x, y) = (well.cx(), well.y + 82.0);
        // The drum: a disc with its scoop.
        p.c.fill_circle(x, y, 74.0, Color::rgb(0x3b3228));
        p.c.stroke_circle(x, y, 74.0, 1.5, Color::rgb(0x6d5b43));
        let sector = |from: f32, wide: f32, near: f32, far: f32| {
            let point = |a: f32, r: f32| (x + r * a.sin(), y + r * a.cos());
            (0..=16).map(|k| point(from + wide * (k as f32 / 16.0 - 0.5), far)).chain((0..=16).rev().map(|k| point(from + wide * (k as f32 / 16.0 - 0.5), near))).collect::<Vec<_>>()
        };
        p.c.fill_polygon(&sector(drum, 1.5, 28.0, 70.0), WELL);
        // The horn: two mouths, of which one plays.
        for (from, color) in [(horn + std::f32::consts::PI, Color::rgb(0x8a7340)), (horn, GOLD)] {
            let (s, c) = from.sin_cos();
            let at = |along: f32, off: f32| (x + along * s + off * c, y + along * c - off * s);
            p.c.fill_polygon(&[at(0.0, 5.0), at(32.0, 6.0), at(59.0, 19.0), at(59.0, -19.0), at(32.0, -6.0), at(0.0, -5.0)], color);
        }
        p.c.fill_circle(x, y, 11.0, Color::rgb(0x2a2620));
        // The microphones stand in front, as far apart as they are set.
        let mics = p.value("spread") / 100.0 * std::f32::consts::FRAC_PI_2;
        for side in [-1.0f32, 1.0] {
            let (s, c) = (side * mics).sin_cos();
            let (mx, my) = (x + 150.0 * s, y + 92.0 * c);
            p.c.line(mx, my, x + 174.0 * s, y + 112.0 * c, 5.0, EDGE.shade(0.2));
            p.c.fill_circle(mx, my, 7.0, Color::rgb(0xd6dae2));
        }
        p.row(&["drive", "balance", "depth", "spread", "weight", "mix", "output"], 16.0, 624.0, 324.0, 23.0);
        Some(p.hits)
    }

    fn paint(&self, _: &mut Canvas, _: &dyn Model) {}
    fn click(&self, _: f32, _: f32, _: Option<&Arc<dyn GuiContext>>) -> bool { false }
}
