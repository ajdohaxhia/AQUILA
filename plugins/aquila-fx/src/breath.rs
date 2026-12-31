// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! ML Breath: reduces vocal inhalations cleanly by comparing voiced low-mid energy (100–950 Hz) against breathy
//! high-frequency energy (1.8–9.5 kHz), with a brief lookahead so breaths are caught smoothly without dulling vowels or
//! short consonant attacks.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use lemon_small_fx::Spec;
use lemon_small_fx::editor::Extension;
use lemon_small_fx::view::{Hit, Model, ViewState};
use nih_plug::prelude::{ClapFeature, GuiContext, Vst3SubCategory};
use os_ui::{Canvas, Color, Font, Rect};

use crate::Effect;
use crate::control::{Param, decibels, names, percent, switch, time};
use crate::filter::{Delay, Svf, Tuning};
use crate::panel::{History, MUTED, Panel, TEXT, Trace};

const PARAMS: [Param; 9] = [
    decibels("threshold", "Threshold", -60, -10, -30),
    decibels("reduction", "Reduction", 0, 24, 10),
    percent("sensitivity", "Sensitivity", 0, 100, 55),
    time("attack", "Attack", 1.0, 50.0, 213),
    time("release", "Release", 20.0, 400.0, 322),
    decibels("floor", "Floor", -72, -36, -60),
    names("mode", "Mode", &["Breaths", "Gentle"], 0),
    switch("listen", "Listen", false),
    percent("mix", "Mix", 0, 100, 100),
];

crate::describe!("ML Breath", "Reduces vocal inhalations smoothly while keeping sung vowels intact", (660, 404), PARAMS);

const ACCENT: Color = Color::rgb(0xf27d8b);
const COLUMN_SEC: f64 = 0.014;
const LOWEST_DB: f32 = -66.0;

pub struct Breath {
    rate: f64,
    steps: Vec<i32>,
    threshold: f64,
    reduction: f64,
    min_ratio_db: f64,
    attack_c: f64,
    release_c: f64,
    floor: f64,
    gentle: bool,
    listen: bool,
    mix: f64,
    look_len: usize,
    late: [Delay; 2],
    voiced_hp: Svf,
    voiced_lp: Svf,
    breath_hp: Svf,
    breath_lp: Svf,
    vt_hp: Tuning,
    vt_lp: Tuning,
    bt_hp: Tuning,
    bt_lp: Tuning,
    env_c: f64,
    voiced_e: f64,
    breath_e: f64,
    total_e: f64,
    confirm_sec: f64,
    cut_db: f64,
    column: (usize, f32, f32),
}

fn coef(ms: f64, rate: f64) -> f64 { 1.0 - (-1000.0 / (ms * rate)).exp() }

impl Breath {
    fn tune(&mut self) {
        let v = |k: usize| f64::from(PARAMS[k].value(self.steps[k]));
        self.threshold = v(0);
        self.reduction = v(1);
        // Sensitivity maps 0% -> +8 dB (needs much more highs than lows) to 100% -> -6 dB.
        self.min_ratio_db = 8.0 - 0.14 * v(2);
        self.attack_c = coef(v(3).max(1.0), self.rate);
        self.release_c = coef(v(4).max(20.0), self.rate);
        self.floor = v(5);
        self.gentle = self.steps[6] == 1;
        self.mix = v(8) / 100.0;
    }
}

impl Effect for Breath {
    const SPEC: &'static Spec = &SPEC;
    const CLAP_ID: &'static str = "com.aquila.studio.ml-breath";
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Gate, ClapFeature::Stereo];
    const VST3_ID: [u8; 16] = *b"AquilaMlBreath01";
    const VST3_KIND: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
    type Window = Window;

    fn new(rate: f32) -> Breath {
        let rate = f64::from(rate);
        let look_len = (0.004 * rate).round().max(1.0) as usize;
        let mut made = Breath {
            rate,
            steps: PARAMS.iter().map(|p| p.start).collect(),
            threshold: -30.0,
            reduction: 10.0,
            min_ratio_db: 0.3,
            attack_c: coef(4.0, rate),
            release_c: coef(100.0, rate),
            floor: -60.0,
            gentle: false,
            listen: false,
            mix: 1.0,
            look_len,
            late: [Delay::new(look_len + 2), Delay::new(look_len + 2)],
            voiced_hp: Svf::default(),
            voiced_lp: Svf::default(),
            breath_hp: Svf::default(),
            breath_lp: Svf::default(),
            vt_hp: Tuning::flat((100.0f64).min(rate * 0.30), rate),
            vt_lp: Tuning::flat((950.0f64).min(rate * 0.38), rate),
            bt_hp: Tuning::flat((1800.0f64).min(rate * 0.38), rate),
            bt_lp: Tuning::flat((9500.0f64).min(rate * 0.43), rate),
            env_c: coef(12.0, rate),
            voiced_e: 0.0,
            breath_e: 0.0,
            total_e: 0.0,
            confirm_sec: 0.0,
            cut_db: 0.0,
            column: (0, LOWEST_DB, 0.0),
        };
        made.tune();
        made
    }

    fn reset(&mut self) {
        self.late.iter_mut().for_each(Delay::clear);
        self.voiced_hp = Svf::default();
        self.voiced_lp = Svf::default();
        self.breath_hp = Svf::default();
        self.breath_lp = Svf::default();
        self.voiced_e = 0.0;
        self.breath_e = 0.0;
        self.total_e = 0.0;
        self.confirm_sec = 0.0;
        self.cut_db = 0.0;
        self.column = (0, LOWEST_DB, 0.0);
    }

    fn set(&mut self, steps: &[i32], listen: bool) {
        if self.steps != steps {
            self.steps.copy_from_slice(steps);
            self.tune();
        }
        self.listen = listen && steps[7] == 1;
    }

    fn latency(&self) -> u32 { self.look_len as u32 }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], _: Option<(&[f32], &[f32])>, window: Option<&Window>) {
        let col_len = (self.rate * COLUMN_SEC).max(1.0) as usize;
        let dt = 1.0 / self.rate;
        let confirm_need = if self.gentle { 0.028 } else { 0.016 };
        let ceiling_headroom = if self.gentle { 6.0 } else { 16.0 };
        for i in 0..left.len() {
            let mono = 0.5 * (f64::from(left[i]) + f64::from(right[i]));
            let v_sig = self.voiced_lp.low(&self.vt_lp, self.voiced_hp.high(&self.vt_hp, mono));
            let b_sig = self.breath_lp.low(&self.bt_lp, self.breath_hp.high(&self.bt_hp, mono));
            self.voiced_e += (v_sig * v_sig - self.voiced_e) * self.env_c;
            self.breath_e += (b_sig * b_sig - self.breath_e) * self.env_c;
            self.total_e += (mono * mono - self.total_e) * self.env_c;
            if self.voiced_e < 1e-20 { self.voiced_e = 0.0; }
            if self.breath_e < 1e-20 { self.breath_e = 0.0; }
            if self.total_e < 1e-20 { self.total_e = 0.0; }
            let voiced_db = if self.voiced_e > 0.0 { 10.0 * self.voiced_e.log10() } else { -120.0 };
            let breath_db = if self.breath_e > 0.0 { 10.0 * self.breath_e.log10() } else { -120.0 };
            let total_db = if self.total_e > 0.0 { 10.0 * self.total_e.log10() } else { -120.0 };
            let ratio_db = breath_db - voiced_db;
            let in_window = total_db >= self.floor && total_db <= self.threshold + ceiling_headroom;
            let breath_like = in_window && ratio_db >= self.min_ratio_db && self.reduction > 0.0;
            if breath_like {
                self.confirm_sec = (self.confirm_sec + dt).min(confirm_need * 2.0);
            } else {
                self.confirm_sec = (self.confirm_sec - 2.5 * dt).max(0.0);
            }
            let strength = if self.confirm_sec >= confirm_need {
                ((ratio_db - self.min_ratio_db) / 6.0).clamp(0.35, 1.0)
            } else {
                0.0
            };
            let target_cut = -self.reduction * strength;
            let c = if target_cut < self.cut_db { self.attack_c } else { self.release_c };
            self.cut_db += (target_cut - self.cut_db) * c;
            if self.cut_db.abs() < 1e-5 && target_cut == 0.0 { self.cut_db = 0.0; }
            let gain = 10f64.powf(self.cut_db / 20.0);
            for (slot, delay) in [&mut left[i], &mut right[i]].into_iter().zip(&mut self.late) {
                delay.push(*slot);
                let dry = f64::from(delay.tap(self.look_len));
                let wet = dry * gain;
                let mixed = dry + self.mix * (wet - dry);
                *slot = (if self.listen { dry - mixed } else { mixed }) as f32;
            }
            if let Some(window) = window {
                let (n, peak_db, max_cut) = &mut self.column;
                *n += 1;
                *peak_db = peak_db.max(total_db as f32);
                *max_cut = max_cut.min(self.cut_db as f32);
                if *n >= col_len {
                    window.trace.push_db(*peak_db, *max_cut);
                    window.live_cut.store((*max_cut * 100.0).round() as i32 as u32, Relaxed);
                    self.column = (0, LOWEST_DB, 0.0);
                }
            }
        }
    }
}

pub struct Window {
    trace: Trace,
    live_cut: AtomicU32,
}

impl Default for Window {
    fn default() -> Self { Window { trace: Trace::default(), live_cut: AtomicU32::new(0) } }
}

impl Extension for Window {
    fn render(&self, canvas: &mut Canvas, model: &dyn Model, state: &ViewState, _: &str) -> Option<Vec<Hit>> {
        let mut p = Panel::modern(canvas, model, state, &SPEC, &PARAMS, ACCENT, "Breath Tamer");
        p.modern_choice("mode", Rect::new(412.0, 13.0, 146.0, 26.0));
        p.modern_switch("listen", Rect::new(566.0, 13.0, 76.0, 26.0));
        let card = p.glass_well(Rect::new(18.0, 52.0, 624.0, 214.0));
        // Clean dedicated top telemetry bar inside the card.
        let cut = (self.live_cut.load(Relaxed) as i32) as f32 / 100.0;
        let txt = if cut < -0.1 { format!("{cut:.1} dB") } else { "0.0 dB".into() };
        p.readout_badge(Rect::new(card.x + 12.0, card.y + 8.0, 98.0, 22.0), "CUT", &txt, ACCENT);
        p.c.text_mid(Font::new(10), card.x + 118.0, card.y + 19.0, TEXT.with_alpha(120), "4 ms look-ahead · split-band");
        if model.plain("listen") > 0.5 {
            p.c.text_right(Font::new(10).bold(), card.right() - 14.0, card.y + 13.0, ACCENT, "AUDITIONING REMOVED BREATH");
        } else {
            p.c.text_right(Font::new(10), card.right() - 14.0, card.y + 13.0, MUTED.with_alpha(150), "Voiced 100–950 Hz vs Breath 1.8–9.5 kHz");
        }
        p.c.line(card.x + 12.0, card.y + 36.0, card.right() - 12.0, card.y + 36.0, 1.0, Color::rgb(0xffffff).with_alpha(14));

        let graph = Rect::new(card.x + 10.0, card.y + 42.0, card.w - 20.0, card.h - 50.0);
        let y_lvl = |db: f32| graph.y + graph.h * (db.clamp(LOWEST_DB, 0.0) / LOWEST_DB);
        for level in [-12.0, -24.0, -36.0, -48.0] {
            p.modern_grid(graph, y_lvl(level), &format!("{level:.0}"));
        }
        let thresh_y = y_lvl(p.value("threshold"));
        p.c.line(graph.x, thresh_y, graph.right(), thresh_y, 1.2, Color::rgb(0xffffff).with_alpha(150));
        p.c.text(Font::new(10), graph.right() - 62.0, thresh_y - 13.0, Color::rgb(0xffffff).with_alpha(175), "THRESHOLD");

        let mut env_pts = Vec::with_capacity(History::LEN + 2);
        let mut cut_pts = Vec::with_capacity(History::LEN + 2);
        env_pts.push((graph.x, graph.bottom()));
        cut_pts.push((graph.x, graph.y));
        for (k, (lvl_db, cut_db)) in self.trace.read().enumerate() {
            let x = graph.x + graph.w * k as f32 / (History::LEN - 1) as f32;
            env_pts.push((x, y_lvl(lvl_db)));
            let cy = graph.y + (-cut_db / 24.0).clamp(0.0, 1.0) * (graph.h * 0.72);
            cut_pts.push((x, cy));
        }
        env_pts.push((graph.right(), graph.bottom()));
        cut_pts.push((graph.right(), graph.y));
        p.c.fill_polygon(&env_pts, Color::rgb(0x9ca7ba).with_alpha(62));
        p.c.polyline(&env_pts[1..env_pts.len() - 1], 1.1, Color::rgb(0xd4dce8).with_alpha(160));
        p.c.fill_polygon(&cut_pts, ACCENT.with_alpha(72));
        p.c.polyline(&cut_pts[1..cut_pts.len() - 1], 2.0, ACCENT);
        p.modern_row(&["threshold", "reduction", "sensitivity", "attack", "release", "floor", "mix"], 14.0, 646.0, 326.0, 21.0);
        Some(p.hits)
    }

    fn paint(&self, _: &mut Canvas, _: &dyn Model) {}
    fn click(&self, _: f32, _: f32, _: Option<&Arc<dyn GuiContext>>) -> bool { false }
}
