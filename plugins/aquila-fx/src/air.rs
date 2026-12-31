// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! ML Air: silky high-frequency sheen, vocal presence, subtle analog body, and dynamic harshness smoothing. The parallel
//! air exciter runs at 4× oversampling so added sparkle stays clean and alias-free, while the main path delays by the
//! same 32 samples for exact phase alignment.

use std::f64::consts::PI;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use lemon_small_fx::Spec;
use lemon_small_fx::editor::Extension;
use lemon_small_fx::view::{Hit, Model, ViewState};
use nih_plug::prelude::{ClapFeature, GuiContext, Vst3SubCategory};
use os_ui::{Canvas, Color, Font, Rect};

use crate::Effect;
use crate::control::{Param, decibels, names, percent};
use crate::filter::{LATE, Oversampler, Smooth, Svf, Tuning};
use crate::panel::{MUTED, Panel, TEXT};

const BANDS_HZ: [f64; 4] = [10_000.0, 14_500.0, 17_500.0, 22_000.0];
const PRESENCE_HZ: f64 = 3800.0;
const WARMTH_HZ: f64 = 180.0;
const SMOOTH_HZ: f64 = 5600.0;

const PARAMS: [Param; 7] = [
    names("band", "Air band", &["10 kHz", "16 kHz", "20 kHz", "40 kHz"], 1),
    percent("air", "Air", 0, 100, 30),
    percent("presence", "Presence", 0, 100, 20),
    percent("warmth", "Warmth", 0, 100, 0),
    percent("smooth", "Smooth", 0, 100, 35),
    decibels("output", "Output", -12, 12, 0),
    percent("mix", "Mix", 0, 100, 100),
];

crate::describe!("ML Air", "Silky high-frequency sheen, presence, warmth, and dynamic harshness smoothing", (660, 404), PARAMS);

const ACCENT: Color = Color::rgb(0x7ad7ff);
const SMOOTH_ROSE: Color = Color::rgb(0xf48b94);

#[derive(Clone, Copy, Debug, PartialEq)]
struct BiquadCoeffs { b0: f64, b1: f64, b2: f64, a1: f64, a2: f64 }

impl Default for BiquadCoeffs {
    fn default() -> Self { BiquadCoeffs { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 } }
}

impl BiquadCoeffs {
    fn peak(hz: f64, q: f64, db: f64, rate: f64) -> Self {
        if db.abs() < 1e-4 { return Self::default(); }
        let a = 10f64.powf(db / 40.0);
        let w = 2.0 * PI * (hz / rate).clamp(1e-4, 0.45);
        let alpha = w.sin() / (2.0 * q);
        let cw = w.cos();
        let a0 = 1.0 + alpha / a;
        Self { b0: (1.0 + alpha * a) / a0, b1: (-2.0 * cw) / a0, b2: (1.0 - alpha * a) / a0, a1: (-2.0 * cw) / a0, a2: (1.0 - alpha / a) / a0 }
    }

    fn low_shelf(hz: f64, q: f64, db: f64, rate: f64) -> Self {
        if db.abs() < 1e-4 { return Self::default(); }
        let a = 10f64.powf(db / 40.0);
        let w = 2.0 * PI * (hz / rate).clamp(1e-4, 0.45);
        let cw = w.cos();
        let sq = 2.0 * a.sqrt() * (w.sin() / (2.0 * q));
        let a0 = (a + 1.0) + (a - 1.0) * cw + sq;
        Self {
            b0: a * ((a + 1.0) - (a - 1.0) * cw + sq) / a0,
            b1: 2.0 * a * ((a - 1.0) - (a + 1.0) * cw) / a0,
            b2: a * ((a + 1.0) - (a - 1.0) * cw - sq) / a0,
            a1: -2.0 * ((a - 1.0) + (a + 1.0) * cw) / a0,
            a2: ((a + 1.0) + (a - 1.0) * cw - sq) / a0,
        }
    }

    fn high_shelf(hz: f64, q: f64, db: f64, rate: f64) -> Self {
        if db.abs() < 1e-4 { return Self::default(); }
        let a = 10f64.powf(db / 40.0);
        let w = 2.0 * PI * (hz / rate).clamp(1e-4, 0.45);
        let cw = w.cos();
        let sq = 2.0 * a.sqrt() * (w.sin() / (2.0 * q));
        let a0 = (a + 1.0) - (a - 1.0) * cw + sq;
        Self {
            b0: a * ((a + 1.0) + (a - 1.0) * cw + sq) / a0,
            b1: -2.0 * a * ((a - 1.0) + (a + 1.0) * cw) / a0,
            b2: a * ((a + 1.0) + (a - 1.0) * cw - sq) / a0,
            a1: 2.0 * ((a - 1.0) - (a + 1.0) * cw) / a0,
            a2: ((a + 1.0) - (a - 1.0) * cw - sq) / a0,
        }
    }

    fn mag_db(&self, hz: f64, rate: f64) -> f64 {
        let w = 2.0 * PI * (hz / rate).clamp(1e-5, 0.499);
        let (c1, s1) = (w.cos(), -w.sin());
        let (c2, s2) = ((2.0 * w).cos(), -(2.0 * w).sin());
        let nr = self.b0 + self.b1 * c1 + self.b2 * c2;
        let ni = self.b1 * s1 + self.b2 * s2;
        let dr = 1.0 + self.a1 * c1 + self.a2 * c2;
        let di = self.a1 * s1 + self.a2 * s2;
        let num = nr * nr + ni * ni;
        let den = (dr * dr + di * di).max(1e-24);
        10.0 * (num / den).max(1e-12).log10()
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Biquad { z1: f64, z2: f64 }

impl Biquad {
    fn run(&mut self, c: &BiquadCoeffs, x: f64) -> f64 {
        let y = c.b0 * x + self.z1;
        self.z1 = c.b1 * x - c.a1 * y + self.z2;
        self.z2 = c.b2 * x - c.a2 * y;
        if self.z1.abs() < 1e-20 { self.z1 = 0.0; }
        if self.z2.abs() < 1e-20 { self.z2 = 0.0; }
        y
    }
}

#[derive(Clone, Debug)]
struct Side {
    warmth: Biquad,
    presence: Biquad,
    air: Biquad,
    smooth_eq: Biquad,
    excite_hp: Svf,
    excite_os: Oversampler,
    det_hp: Svf,
    det_lp: Svf,
    dry: [f32; LATE + 1],
}

impl Side {
    fn new() -> Self {
        Side {
            warmth: Biquad::default(),
            presence: Biquad::default(),
            air: Biquad::default(),
            smooth_eq: Biquad::default(),
            excite_hp: Svf::default(),
            excite_os: Oversampler::default(),
            det_hp: Svf::default(),
            det_lp: Svf::default(),
            dry: [0.0; LATE + 1],
        }
    }
}

pub struct Air {
    rate: f64,
    steps: Vec<i32>,
    warmth_c: BiquadCoeffs,
    presence_c: BiquadCoeffs,
    air_c: BiquadCoeffs,
    excite_t: Tuning,
    det_hp_t: Tuning,
    det_lp_t: Tuning,
    air_amt: Smooth,
    warm_amt: Smooth,
    smooth_amt: f64,
    output: Smooth,
    mix: Smooth,
    det_env: f64,
    dyn_cut_db: f64,
    dyn_counter: usize,
    smooth_c: BiquadCoeffs,
    sides: [Side; 2],
    dry_at: usize,
    attack_c: f64,
    release_c: f64,
}

fn band_shelf_hz(band: usize, rate: f64) -> (f64, f64) {
    let target = BANDS_HZ[band.clamp(0, 3)];
    // For "40 kHz" at 44.1/48 kHz, use a very broad gentle high tilt starting open in the air band.
    let q = if band == 3 { 0.34 } else { 0.62 };
    let effective = if band == 3 && rate < 88_200.0 { 16_500.0 } else { target };
    (effective.min(rate * 0.43), q)
}

impl Air {
    fn tune(&mut self) {
        let v = |k: usize| f64::from(PARAMS[k].value(self.steps[k]));
        let band = self.steps[0].clamp(0, 3) as usize;
        let (air_f, air_q) = band_shelf_hz(band, self.rate);
        let air = v(1) / 100.0;
        let pres = v(2) / 100.0;
        let warm = v(3) / 100.0;
        self.smooth_amt = v(4) / 100.0;
        self.warmth_c = BiquadCoeffs::low_shelf(WARMTH_HZ.min(self.rate * 0.42), 0.65, warm * 4.5, self.rate);
        self.presence_c = BiquadCoeffs::peak(PRESENCE_HZ.min(self.rate * 0.42), 0.72, pres * 4.0, self.rate);
        self.air_c = BiquadCoeffs::high_shelf(air_f, air_q, air * 6.5, self.rate);
        self.excite_t = Tuning::flat((4800.0f64).min(self.rate * 0.40), self.rate);
        self.det_hp_t = Tuning::flat((3200.0f64).min(self.rate * 0.38), self.rate);
        self.det_lp_t = Tuning::flat((9500.0f64).min(self.rate * 0.44), self.rate);
    }
}

impl Effect for Air {
    const SPEC: &'static Spec = &SPEC;
    const CLAP_ID: &'static str = "com.aquila.studio.ml-air";
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Equalizer, ClapFeature::Stereo];
    const VST3_ID: [u8; 16] = *b"AquilaMlAir00001";
    const VST3_KIND: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Eq];
    type Window = Window;

    fn new(rate: f32) -> Air {
        let rate = f64::from(rate);
        let mut made = Air {
            rate,
            steps: PARAMS.iter().map(|p| p.start).collect(),
            warmth_c: BiquadCoeffs::default(),
            presence_c: BiquadCoeffs::default(),
            air_c: BiquadCoeffs::default(),
            excite_t: Tuning::flat((4800.0f64).min(rate * 0.40), rate),
            det_hp_t: Tuning::flat((3200.0f64).min(rate * 0.38), rate),
            det_lp_t: Tuning::flat((9500.0f64).min(rate * 0.44), rate),
            air_amt: Smooth::new(0.3, 15.0, rate),
            warm_amt: Smooth::new(0.0, 15.0, rate),
            smooth_amt: 0.35,
            output: Smooth::new(1.0, 20.0, rate),
            mix: Smooth::new(1.0, 20.0, rate),
            det_env: 0.0,
            dyn_cut_db: 0.0,
            dyn_counter: 0,
            smooth_c: BiquadCoeffs::default(),
            sides: [Side::new(), Side::new()],
            dry_at: 0,
            attack_c: 1.0 - (-1000.0 / (5.0 * rate)).exp(),
            release_c: 1.0 - (-1000.0 / (75.0 * rate)).exp(),
        };
        made.tune();
        made
    }

    fn reset(&mut self) {
        self.sides = [Side::new(), Side::new()];
        self.dry_at = 0;
        self.det_env = 0.0;
        self.dyn_cut_db = 0.0;
        self.dyn_counter = 0;
        self.smooth_c = BiquadCoeffs::default();
        self.air_amt.jump(f64::from(PARAMS[1].value(self.steps[1])) / 100.0);
        self.warm_amt.jump(f64::from(PARAMS[3].value(self.steps[3])) / 100.0);
        self.output.jump(10f64.powf(f64::from(PARAMS[5].value(self.steps[5])) / 20.0));
        self.mix.jump(f64::from(PARAMS[6].value(self.steps[6])) / 100.0);
    }

    fn set(&mut self, steps: &[i32], _: bool) {
        if self.steps != steps {
            self.steps.copy_from_slice(steps);
            self.tune();
        }
    }

    fn latency(&self) -> u32 { LATE as u32 }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], _: Option<(&[f32], &[f32])>, window: Option<&Window>) {
        let air_goal = f64::from(PARAMS[1].value(self.steps[1])) / 100.0;
        let warm_goal = f64::from(PARAMS[3].value(self.steps[3])) / 100.0;
        let out_goal = 10f64.powf(f64::from(PARAMS[5].value(self.steps[5])) / 20.0);
        let mix_goal = f64::from(PARAMS[6].value(self.steps[6])) / 100.0;
        let mut max_cut = 0.0f32;
        for i in 0..left.len() {
            let air = self.air_amt.to(air_goal);
            let warm = self.warm_amt.to(warm_goal);
            let out = self.output.to(out_goal);
            let mix = self.mix.to(mix_goal);
            let read_at = (self.dry_at + 1) % (LATE + 1);
            let inputs = [left[i], right[i]];
            let mut det_peak = 0.0f64;
            let mut dry_out = [0.0f64; 2];
            let mut eq_out = [0.0f64; 2];
            let mut exc_out = [0.0f64; 2];
            for ch in 0..2 {
                let s = &mut self.sides[ch];
                let x_in = inputs[ch];
                s.dry[self.dry_at] = x_in;
                let delayed = f64::from(s.dry[read_at]);
                dry_out[ch] = delayed;
                let x = f64::from(x_in);
                let hi_raw = s.excite_hp.high(&self.excite_t, x);
                // Parallel 4x-oversampled soft exciter adds silky even+odd sparkle with zero aliasing.
                let spark = s.excite_os.run(hi_raw, |v| {
                    let driven = v * 2.2 + 0.14 * v * v;
                    driven.tanh() / 2.2
                });
                exc_out[ch] = spark * (air * 0.28);
                // EQ runs once per sample on the delayed path, phase-aligned with the oversampled exciter.
                let eq = s.air.run(&self.air_c, s.presence.run(&self.presence_c, s.warmth.run(&self.warmth_c, delayed)));
                eq_out[ch] = eq;
                let det = s.det_lp.low(&self.det_lp_t, s.det_hp.high(&self.det_hp_t, eq));
                det_peak = det_peak.max(det.abs());
            }
            // Dynamic harshness smoothing envelope (tracks 3.2-9.5 kHz peaks).
            let c = if det_peak > self.det_env { self.attack_c } else { self.release_c };
            self.det_env += (det_peak - self.det_env) * c;
            if self.det_env < 1e-12 { self.det_env = 0.0; }
            let env_db = 20.0 * self.det_env.max(1e-6).log10();
            let over = (env_db + 24.0).clamp(0.0, 24.0) / 24.0;
            let want_cut = -6.5 * self.smooth_amt * over;
            self.dyn_cut_db += (want_cut - self.dyn_cut_db) * 0.04;
            if self.dyn_cut_db.abs() < 1e-4 && want_cut == 0.0 { self.dyn_cut_db = 0.0; }
            self.dyn_counter = self.dyn_counter.wrapping_add(1);
            if self.dyn_counter % 16 == 1 {
                self.smooth_c = BiquadCoeffs::peak(SMOOTH_HZ.min(self.rate * 0.43), 1.4, self.dyn_cut_db, self.rate);
            }
            max_cut = max_cut.min(self.dyn_cut_db as f32);
            for (ch, slot) in [&mut left[i], &mut right[i]].into_iter().enumerate() {
                let s = &mut self.sides[ch];
                let delayed = dry_out[ch];
                let smooth_y = s.smooth_eq.run(&self.smooth_c, eq_out[ch]);
                let warm_y = if warm > 0.0 {
                    let w = delayed * 1.4;
                    warm * 0.04 * (w * w / (1.0 + w * w))
                } else {
                    0.0
                };
                let wet = smooth_y + exc_out[ch] + warm_y;
                *slot = (out * (delayed + mix * (wet - delayed))) as f32;
            }
            self.dry_at = read_at;
        }
        if let Some(window) = window {
            window.smooth_cut_db.store((max_cut * 100.0).round() as i32 as u32, Relaxed);
        }
    }
}

pub struct Window {
    smooth_cut_db: AtomicU32,
}

impl Default for Window {
    fn default() -> Self { Window { smooth_cut_db: AtomicU32::new(0) } }
}

impl Extension for Window {
    fn render(&self, canvas: &mut Canvas, model: &dyn Model, state: &ViewState, _: &str) -> Option<Vec<Hit>> {
        let mut p = Panel::modern(canvas, model, state, &SPEC, &PARAMS, ACCENT, "Harmonic Sheen");
        p.modern_choice("band", Rect::new(414.0, 13.0, 228.0, 26.0));
        let card = p.glass_well(Rect::new(18.0, 52.0, 624.0, 214.0));
        let rate = 48_000.0f64;
        let band = model.plain("band").round().clamp(0.0, 3.0) as usize;
        let air = (p.value("air") / 100.0) as f64;
        let pres = (p.value("presence") / 100.0) as f64;
        let warm = (p.value("warmth") / 100.0) as f64;
        let (air_f, air_q) = band_shelf_hz(band, rate);
        let wc = BiquadCoeffs::low_shelf(WARMTH_HZ, 0.65, warm * 4.5, rate);
        let pc = BiquadCoeffs::peak(PRESENCE_HZ, 0.72, pres * 4.0, rate);
        let ac = BiquadCoeffs::high_shelf(air_f, air_q, air * 6.5, rate);
        let dyn_db = (self.smooth_cut_db.load(Relaxed) as i32) as f32 / 100.0;
        let sc = BiquadCoeffs::peak(SMOOTH_HZ, 1.4, f64::from(dyn_db), rate);

        // Clean top telemetry strip inside the card so pills never touch grid labels.
        let air_gain = ac.mag_db(air_f.min(20_000.0), rate) + air * 1.1;
        p.readout_badge(Rect::new(card.x + 12.0, card.y + 8.0, 98.0, 22.0), "AIR", &format!("+{air_gain:.1} dB"), ACCENT);
        if p.value("smooth") > 0.0 {
            let txt = if dyn_db < -0.05 { format!("{dyn_db:.1} dB") } else { "Ready".into() };
            p.readout_badge(Rect::new(card.x + 118.0, card.y + 8.0, 108.0, 22.0), "SMOOTH", &txt, SMOOTH_ROSE);
        }
        p.c.text_right(Font::new(10), card.right() - 14.0, card.y + 13.0, TEXT.with_alpha(120), "4× oversampled exciter");
        p.c.line(card.x + 12.0, card.y + 36.0, card.right() - 12.0, card.y + 36.0, 1.0, Color::rgb(0xffffff).with_alpha(14));

        let graph = Rect::new(card.x + 10.0, card.y + 44.0, card.w - 20.0, card.h - 62.0);
        let y_db = |db: f32| graph.cy() - (db.clamp(-9.0, 9.0) / 9.0) * (graph.h * 0.44);
        let x_hz = |hz: f64| graph.x + graph.w * ((hz / 30.0).log10() / (22_000.0f64 / 30.0).log10()) as f32;
        for db in [-6.0, -3.0, 0.0, 3.0, 6.0] {
            let lbl = if db == 0.0 { "0".to_owned() } else { format!("{db:+.0}") };
            p.modern_grid(graph, y_db(db), &lbl);
        }
        for (hz, lbl) in [(100.0, "100"), (500.0, "500"), (2000.0, "2k"), (5000.0, "5k"), (10_000.0, "10k"), (20_000.0, "20k")] {
            let x = x_hz(hz);
            p.c.line(x, graph.y + 4.0, x, graph.bottom() - 2.0, 1.0, Color::rgb(0xffffff).with_alpha(12));
            p.c.text_center(Font::new(10), Rect::new(x - 16.0, graph.bottom() + 2.0, 32.0, 12.0), MUTED.with_alpha(150), lbl);
        }
        let samples = 140usize;
        let mut pts = Vec::with_capacity(samples + 2);
        let mut smooth_pts = Vec::with_capacity(samples + 2);
        pts.push((graph.x, y_db(0.0)));
        smooth_pts.push((graph.x, y_db(0.0)));
        for k in 0..samples {
            let t = k as f64 / (samples - 1) as f64;
            let hz = 30.0 * (22_000.0f64 / 30.0).powf(t);
            let x = x_hz(hz);
            let base = wc.mag_db(hz, rate) + pc.mag_db(hz, rate) + ac.mag_db(hz, rate);
            let exc_visual = if hz > 4800.0 { air * 1.1 * ((hz - 4800.0) / 15_200.0).clamp(0.0, 1.0) } else { 0.0 };
            let total = (base + exc_visual) as f32;
            pts.push((x, y_db(total)));
            smooth_pts.push((x, y_db(total + sc.mag_db(hz, rate) as f32)));
        }
        pts.push((graph.right(), y_db(0.0)));
        smooth_pts.push((graph.right(), y_db(0.0)));
        // Glowing sky-ice fill and stroke for the Air EQ curve.
        p.c.fill_polygon(&pts, ACCENT.with_alpha(38));
        p.c.polyline(&pts[1..pts.len() - 1], 4.5, ACCENT.with_alpha(45));
        p.c.polyline(&pts[1..pts.len() - 1], 2.0, ACCENT);
        if dyn_db < -0.15 {
            p.c.polyline(&smooth_pts[1..smooth_pts.len() - 1], 1.8, SMOOTH_ROSE.with_alpha(210));
        }
        // Selected Air band anchor dot.
        let dot_x = x_hz(air_f.min(20_000.0));
        let dot_y = y_db((wc.mag_db(air_f.min(20_000.0), rate) + pc.mag_db(air_f.min(20_000.0), rate) + ac.mag_db(air_f.min(20_000.0), rate) + air * 1.1) as f32);
        p.c.fill_circle(dot_x, dot_y, 7.0, ACCENT.with_alpha(55));
        p.c.fill_circle(dot_x, dot_y, 3.5, Color::rgb(0xffffff));

        p.modern_row(&["air", "presence", "warmth", "smooth", "output", "mix"], 18.0, 642.0, 326.0, 24.0);
        Some(p.hits)
    }

    fn paint(&self, _: &mut Canvas, _: &dyn Model) {}
    fn click(&self, _: f32, _: f32, _: Option<&Arc<dyn GuiContext>>) -> bool { false }
}
