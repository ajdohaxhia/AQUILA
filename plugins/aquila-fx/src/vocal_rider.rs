// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! ML Vocal Rider: rides vocal level toward a target loudness before compression, keeping phrases even without pumping
//! or pulling up room tone between words. Zero latency, stereo-linked RMS detector, floor relaxation.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use lemon_small_fx::Spec;
use lemon_small_fx::editor::Extension;
use lemon_small_fx::view::{Hit, Model, ViewState};
use nih_plug::prelude::{ClapFeature, GuiContext, Vst3SubCategory};
use os_ui::{Canvas, Color, Font, Rect};

use crate::Effect;
use crate::control::{Param, decibels, names, percent};
use crate::filter::Smooth;
use crate::panel::{History, MUTED, Panel, TEXT, Trace};

const PARAMS: [Param; 8] = [
    decibels("target", "Target", -36, -6, -18),
    decibels("max_boost", "Max boost", 0, 12, 6),
    decibels("max_cut", "Max cut", -12, 0, -6),
    decibels("floor", "Floor", -72, -24, -48),
    names("speed", "Speed", &["Slow", "Med", "Fast"], 1),
    names("mode", "Vocal", &["Lead", "Smooth"], 0),
    decibels("output", "Output", -12, 12, 0),
    percent("mix", "Mix", 0, 100, 100),
];

crate::describe!("ML Vocal Rider", "Rides vocal level smoothly toward a target loudness before compression", (660, 404), PARAMS);

const ACCENT: Color = Color::rgb(0x46c8f5);
const CUT_AMBER: Color = Color::rgb(0xf4a853);
const COLUMN_SEC: f64 = 0.014;
const LOWEST_DB: f32 = -60.0;
const RANGE_DB: f32 = 12.0;

pub struct VocalRider {
    rate: f64,
    steps: Vec<i32>,
    target: f64,
    max_boost: f64,
    max_cut: f64,
    floor: f64,
    rms_coef: f64,
    attack_coef: f64,
    release_coef: f64,
    rest_coef: f64,
    energy: f64,
    ride_db: f64,
    output: Smooth,
    mix: Smooth,
    column: (usize, f32, f32),
}

fn coeff(ms: f64, rate: f64) -> f64 { 1.0 - (-1000.0 / (ms * rate)).exp() }

impl VocalRider {
    fn tune(&mut self) {
        let v = |k: usize| f64::from(PARAMS[k].value(self.steps[k]));
        self.target = v(0);
        self.max_boost = v(1);
        self.max_cut = v(2);
        self.floor = v(3);
        let speed = self.steps[4].clamp(0, 2) as usize;
        let smooth_mode = self.steps[5] == 1;
        let mult = if smooth_mode { 1.55 } else { 1.0 };
        let rms_ms = [220.0, 110.0, 45.0][speed] * mult;
        let atk_ms = [90.0, 40.0, 16.0][speed] * mult;
        let rel_ms = [240.0, 115.0, 50.0][speed] * mult;
        self.rms_coef = coeff(rms_ms, self.rate);
        self.attack_coef = coeff(atk_ms, self.rate);
        self.release_coef = coeff(rel_ms, self.rate);
        self.rest_coef = coeff(350.0, self.rate);
    }
}

impl Effect for VocalRider {
    const SPEC: &'static Spec = &SPEC;
    const CLAP_ID: &'static str = "com.aquila.studio.ml-vocal-rider";
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Compressor, ClapFeature::Stereo];
    const VST3_ID: [u8; 16] = *b"AquilaMlVocRid01";
    const VST3_KIND: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
    type Window = Window;

    fn new(rate: f32) -> VocalRider {
        let rate = f64::from(rate);
        let mut made = VocalRider {
            rate,
            steps: PARAMS.iter().map(|p| p.start).collect(),
            target: -18.0,
            max_boost: 6.0,
            max_cut: -6.0,
            floor: -48.0,
            rms_coef: 0.0,
            attack_coef: 0.0,
            release_coef: 0.0,
            rest_coef: 0.0,
            energy: 0.0,
            ride_db: 0.0,
            output: Smooth::new(1.0, 20.0, rate),
            mix: Smooth::new(1.0, 20.0, rate),
            column: (0, LOWEST_DB, 0.0),
        };
        made.tune();
        made
    }

    fn reset(&mut self) {
        self.energy = 0.0;
        self.ride_db = 0.0;
        self.column = (0, LOWEST_DB, 0.0);
        self.output.jump(10f64.powf(f64::from(PARAMS[6].value(self.steps[6])) / 20.0));
        self.mix.jump(f64::from(PARAMS[7].value(self.steps[7])) / 100.0);
    }

    fn set(&mut self, steps: &[i32], _: bool) {
        if self.steps != steps {
            self.steps.copy_from_slice(steps);
            self.tune();
        }
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], _: Option<(&[f32], &[f32])>, window: Option<&Window>) {
        let out_goal = 10f64.powf(f64::from(PARAMS[6].value(self.steps[6])) / 20.0);
        let mix_goal = f64::from(PARAMS[7].value(self.steps[7])) / 100.0;
        let col_len = (self.rate * COLUMN_SEC).max(1.0) as usize;
        for i in 0..left.len() {
            let (l, r) = (f64::from(left[i]), f64::from(right[i]));
            let power = 0.5 * (l * l + r * r);
            self.energy += (power - self.energy) * self.rms_coef;
            if self.energy < 1e-20 { self.energy = 0.0; }
            let rms_db = if self.energy > 0.0 { 10.0 * self.energy.log10() } else { -120.0 };
            // Smoothly stop riding near the noise floor so room tone is never lifted.
            let active = ((rms_db - self.floor) / 8.0).clamp(0.0, 1.0);
            let want_db = (self.target - rms_db).clamp(self.max_cut, self.max_boost) * active;
            let c = if active < 0.05 {
                self.rest_coef
            } else if want_db < self.ride_db {
                self.attack_coef
            } else {
                self.release_coef
            };
            self.ride_db += (want_db - self.ride_db) * c;
            if self.ride_db.abs() < 1e-6 && want_db == 0.0 { self.ride_db = 0.0; }
            let out = self.output.to(out_goal);
            let mix = self.mix.to(mix_goal);
            let wet = 10f64.powf(self.ride_db / 20.0);
            let gain = out * (1.0 + mix * (wet - 1.0));
            left[i] = (l * gain) as f32;
            right[i] = (r * gain) as f32;
            if let Some(window) = window {
                let (n, peak_db, ride_peak) = &mut self.column;
                *n += 1;
                *peak_db = peak_db.max(rms_db as f32);
                if self.ride_db.abs() > ride_peak.abs() as f64 { *ride_peak = self.ride_db as f32; }
                if *n >= col_len {
                    window.trace.push_db(*peak_db, *ride_peak);
                    window.live_db.store((*ride_peak * 100.0).round() as i32 as u32, Relaxed);
                    self.column = (0, LOWEST_DB, 0.0);
                }
            }
        }
    }
}

pub struct Window {
    trace: Trace,
    live_db: AtomicU32,
}

impl Default for Window {
    fn default() -> Self { Window { trace: Trace::default(), live_db: AtomicU32::new(0) } }
}

impl Extension for Window {
    fn render(&self, canvas: &mut Canvas, model: &dyn Model, state: &ViewState, _: &str) -> Option<Vec<Hit>> {
        let mut p = Panel::modern(canvas, model, state, &SPEC, &PARAMS, ACCENT, "Gain Rider");
        p.modern_choice("mode", Rect::new(374.0, 13.0, 122.0, 26.0));
        p.modern_choice("speed", Rect::new(506.0, 13.0, 136.0, 26.0));
        let card = p.glass_well(Rect::new(18.0, 52.0, 624.0, 214.0));
        // Clean dedicated top telemetry bar inside the card so badges never collide with traces or labels.
        let live_db = (self.live_db.load(Relaxed) as i32) as f32 / 100.0;
        let badge_val = if live_db >= 0.05 { format!("+{live_db:.1} dB") } else if live_db <= -0.05 { format!("{live_db:.1} dB") } else { "0.0 dB".into() };
        p.readout_badge(Rect::new(card.x + 12.0, card.y + 8.0, 98.0, 22.0), "RIDE", &badge_val, if live_db < -0.2 { CUT_AMBER } else { ACCENT });
        p.c.text_mid(Font::new(10), card.x + 118.0, card.y + 19.0, TEXT.with_alpha(120), "Zero latency");
        p.c.text_right(Font::new(10), card.right() - 14.0, card.y + 13.0, MUTED.with_alpha(145), "Boost (cyan) · Cut (amber)");
        p.c.line(card.x + 12.0, card.y + 36.0, card.right() - 12.0, card.y + 36.0, 1.0, Color::rgb(0xffffff).with_alpha(14));

        let graph = Rect::new(card.x + 10.0, card.y + 42.0, card.w - 66.0, card.h - 52.0);
        let y_lvl = |db: f32| graph.y + graph.h * (db.clamp(LOWEST_DB, 0.0) / LOWEST_DB);
        let y_ride = |db: f32| graph.cy() - (db / RANGE_DB).clamp(-1.0, 1.0) * (graph.h * 0.42);
        // Subtle shaded floor region so the user sees where riding relaxes.
        let floor_y = y_lvl(p.value("floor"));
        p.c.fill_rect(Rect::new(graph.x, floor_y, graph.w, (graph.bottom() - floor_y).max(0.0)), Color::rgb(0x64748b).with_alpha(20));
        for level in [-12.0, -24.0, -36.0, -48.0] {
            p.modern_grid(graph, y_lvl(level), &format!("{level:.0}"));
        }
        // Scrolling input RMS envelope + glowing rider gain curve.
        let mut env_pts = Vec::with_capacity(History::LEN + 2);
        let mut ride_pts = Vec::with_capacity(History::LEN);
        env_pts.push((graph.x, graph.bottom()));
        for (k, (lvl_db, ride_db)) in self.trace.read().enumerate() {
            let x = graph.x + graph.w * k as f32 / (History::LEN - 1) as f32;
            env_pts.push((x, y_lvl(lvl_db)));
            ride_pts.push((x, y_ride(ride_db)));
        }
        env_pts.push((graph.right(), graph.bottom()));
        p.c.fill_polygon(&env_pts, Color::rgb(0x526480).with_alpha(62));
        p.c.polyline(&env_pts[1..env_pts.len() - 1], 1.0, Color::rgb(0x88a2c4).with_alpha(120));
        // Target reference line.
        let ty = y_lvl(p.value("target"));
        p.c.line(graph.x, ty, graph.right(), ty, 1.4, Color::rgb(0xffffff).with_alpha(190));
        p.c.text(Font::new(10), graph.right() - 42.0, ty - 13.0, Color::rgb(0xffffff).with_alpha(200), "TARGET");
        // Center zero-gain guide for the rider curve.
        p.c.line(graph.x, graph.cy(), graph.right(), graph.cy(), 1.0, ACCENT.with_alpha(55));
        // Soft glow + bright rider curve.
        p.c.polyline(&ride_pts, 4.0, ACCENT.with_alpha(45));
        p.c.polyline_columns(&ride_pts, 2.0, &mut |x| {
            let idx = (((x - graph.x) / graph.w.max(1.0)) * (History::LEN - 1) as f32).round().clamp(0.0, (History::LEN - 1) as f32) as usize;
            let ry = ride_pts[idx].1;
            if ry > graph.cy() + 2.0 { CUT_AMBER } else { ACCENT }
        });
        // Right-side vertical ride meter.
        let meter = Rect::new(card.right() - 38.0, graph.y + 14.0, 12.0, graph.h - 28.0);
        p.c.fill_rrect(meter, 6.0, Color::rgb(0x191d27));
        p.c.stroke_rrect(meter.inset(0.5), 5.5, 1.0, Color::rgb(0xffffff).with_alpha(20));
        let my = meter.cy() - (live_db / RANGE_DB).clamp(-1.0, 1.0) * (meter.h * 0.48);
        let bar_top = my.min(meter.cy());
        let bar_h = (my - meter.cy()).abs().max(2.0);
        let bar_color = if live_db < -0.15 { CUT_AMBER } else { ACCENT };
        p.c.fill_rrect(Rect::new(meter.x + 2.0, bar_top, meter.w - 4.0, bar_h), 4.0, bar_color);
        p.c.line(meter.x - 4.0, meter.cy(), meter.right() + 4.0, meter.cy(), 1.0, Color::rgb(0xffffff).with_alpha(120));
        p.c.text_center(Font::new(10), Rect::new(meter.x - 16.0, meter.y - 15.0, 44.0, 12.0), MUTED, "+12");
        p.c.text_center(Font::new(10), Rect::new(meter.x - 16.0, meter.bottom() + 3.0, 44.0, 12.0), MUTED, "−12");
        p.modern_row(&["target", "max_boost", "max_cut", "floor", "output", "mix"], 18.0, 642.0, 326.0, 24.0);
        Some(p.hits)
    }

    fn paint(&self, _: &mut Canvas, _: &dyn Model) {}
    fn click(&self, _: f32, _: f32, _: Option<&Arc<dyn GuiContext>>) -> bool { false }
}
