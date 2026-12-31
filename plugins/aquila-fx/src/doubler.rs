// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! ML Doubler: studio ADT / micro-pitch vocal spreader without swooshing chorus LFO. Dual-head Hann-crossfaded pitch
//! grains shift left and right doubles symmetrically around an anchored center lead, tucked inside configurable Haas
//! delays and band-limiting filters.

use std::f32::consts::PI;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use lemon_small_fx::Spec;
use lemon_small_fx::editor::Extension;
use lemon_small_fx::view::{Hit, Model, ViewState};
use nih_plug::prelude::{ClapFeature, GuiContext, Vst3SubCategory};
use os_ui::{Canvas, Color, Font, Rect};

use crate::Effect;
use crate::control::{Param, cents, decibels, hertz, names, percent, switch, time};
use crate::filter::{Delay, Smooth, Svf, Tuning};
use crate::panel::{MUTED, Panel, TEXT};

const PARAMS: [Param; 9] = [
    names("voices", "Voices", &["2 voices", "4 voices"], 0),
    time("delay", "Delay", 5.0, 40.0, 317),
    cents("detune", "Detune", 0, 25, 9),
    percent("width", "Width", 0, 150, 110),
    hertz("low_cut", "Low cut", 60.0, 600.0, 286),
    hertz("high_cut", "High cut", 2000.0, 18_000.0, 410),
    switch("dry", "Dry", true),
    percent("mix", "Mix", 0, 100, 32),
    decibels("output", "Output", -12, 12, 0),
];

crate::describe!("ML Doubler", "Studio micro-pitch vocal doubler with anchored center lead and zero chorus swoosh", (660, 404), PARAMS);

const ACCENT: Color = Color::rgb(0xa78bfa);
const DRY_CYAN: Color = Color::rgb(0x6bd4f5);
const GRAIN_MS: f64 = 38.0;
const DELAY_MULTS: [f64; 4] = [0.85, 1.15, 1.45, 1.85];
const DETUNE_MULTS: [f64; 4] = [-1.0, 1.0, 0.55, -0.55];

struct VoiceShifter {
    line: Delay,
    phase: f64,
    grain: f64,
    longest: f32,
}

impl VoiceShifter {
    fn new(rate: f64) -> Self {
        let grain = (GRAIN_MS * rate / 1000.0).max(64.0);
        let max_base = 0.045 * rate * 2.0;
        let longest = (max_base + grain + 16.0).ceil() as usize;
        VoiceShifter { line: Delay::new(longest), phase: 0.0, grain, longest: (longest - 3) as f32 }
    }

    fn reset(&mut self, start_phase: f64) {
        self.line.clear();
        self.phase = start_phase.fract();
    }

    fn run(&mut self, input: f32, base_samples: f64, detune_cents: f64, rate: f64) -> f32 {
        self.line.push(input);
        let ratio = 2f64.powf(detune_cents / 1200.0);
        // Positive shift consumes delay faster (phase decreases); negative shift grows delay.
        self.phase = (self.phase + (1.0 - ratio) / self.grain).rem_euclid(1.0);
        let p0 = self.phase;
        let p1 = (self.phase + 0.5).fract();
        let w0 = (PI * p0 as f32).sin().powi(2);
        let w1 = 1.0 - w0;
        let b0 = (base_samples + p0 * self.grain).clamp(2.0, f64::from(self.longest)) as f32;
        let b1 = (base_samples + p1 * self.grain).clamp(2.0, f64::from(self.longest)) as f32;
        let _ = rate;
        w0 * self.line.between(b0) + w1 * self.line.between(b1)
    }
}

pub struct Doubler {
    rate: f64,
    steps: Vec<i32>,
    voices: [VoiceShifter; 4],
    low_cut: [Svf; 2],
    high_cut: [Svf; 2],
    lc_t: Tuning,
    hc_t: Tuning,
    delay_ms: Smooth,
    detune: Smooth,
    width: Smooth,
    extra: Smooth,
    dry_on: Smooth,
    mix: Smooth,
    output: Smooth,
    meter_env: f32,
}

impl Doubler {
    fn tune(&mut self) {
        let v = |k: usize| f64::from(PARAMS[k].value(self.steps[k]));
        self.lc_t = Tuning::flat(v(4).min(self.rate * 0.40), self.rate);
        self.hc_t = Tuning::flat(v(5).min(self.rate * 0.44), self.rate);
    }

    fn goals(&self) -> (f64, f64, f64, f64, f64, f64, f64) {
        let v = |k: usize| f64::from(PARAMS[k].value(self.steps[k]));
        (f64::from(self.steps[0] == 1) * 1.0, v(1), v(2), v(3) / 100.0, if self.steps[6] == 1 { 1.0 } else { 0.0 }, v(7) / 100.0, 10f64.powf(v(8) / 20.0))
    }
}

impl Effect for Doubler {
    const SPEC: &'static Spec = &SPEC;
    const CLAP_ID: &'static str = "com.aquila.studio.ml-doubler";
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Chorus, ClapFeature::Stereo];
    const VST3_ID: [u8; 16] = *b"AquilaMlDoublr01";
    const VST3_KIND: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Spatial];
    type Window = Window;

    fn new(rate: f32) -> Doubler {
        let rate = f64::from(rate);
        let mut made = Doubler {
            rate,
            steps: PARAMS.iter().map(|p| p.start).collect(),
            voices: [VoiceShifter::new(rate), VoiceShifter::new(rate), VoiceShifter::new(rate), VoiceShifter::new(rate)],
            low_cut: Default::default(),
            high_cut: Default::default(),
            lc_t: Tuning::flat(180.0, rate),
            hc_t: Tuning::flat(9000.0, rate),
            delay_ms: Smooth::new(15.0, 25.0, rate),
            detune: Smooth::new(9.0, 20.0, rate),
            width: Smooth::new(1.1, 20.0, rate),
            extra: Smooth::new(0.0, 20.0, rate),
            dry_on: Smooth::new(1.0, 15.0, rate),
            mix: Smooth::new(0.32, 20.0, rate),
            output: Smooth::new(1.0, 20.0, rate),
            meter_env: 0.0,
        };
        made.tune();
        made.reset();
        made
    }

    fn reset(&mut self) {
        let starts = [0.0, 0.25, 0.5, 0.75];
        for (v, ph) in self.voices.iter_mut().zip(starts) { v.reset(ph); }
        self.low_cut = Default::default();
        self.high_cut = Default::default();
        self.meter_env = 0.0;
        let (four, delay, detune, width, dry, mix, out) = self.goals();
        self.extra.jump(four);
        self.delay_ms.jump(delay);
        self.detune.jump(detune);
        self.width.jump(width);
        self.dry_on.jump(dry);
        self.mix.jump(mix);
        self.output.jump(out);
    }

    fn set(&mut self, steps: &[i32], _: bool) {
        if self.steps != steps {
            self.steps.copy_from_slice(steps);
            self.tune();
        }
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], _: Option<(&[f32], &[f32])>, window: Option<&Window>) {
        let (four_g, delay_g, detune_g, width_g, dry_g, mix_g, out_g) = self.goals();
        for i in 0..left.len() {
            let extra = self.extra.to(four_g);
            let base_ms = self.delay_ms.to(delay_g);
            let det = self.detune.to(detune_g);
            let width = self.width.to(width_g);
            let dry_amt = self.dry_on.to(dry_g);
            let mix = self.mix.to(mix_g);
            let out = self.output.to(out_g);

            let (l_in, r_in) = (left[i], right[i]);
            let mono = 0.5 * (l_in + r_in);
            let ms_to_smp = self.rate / 1000.0;
            let v0 = self.voices[0].run(mono, base_ms * DELAY_MULTS[0] * ms_to_smp, det * DETUNE_MULTS[0], self.rate);
            let v1 = self.voices[1].run(mono, base_ms * DELAY_MULTS[1] * ms_to_smp, det * DETUNE_MULTS[1], self.rate);
            let v2 = self.voices[2].run(mono, base_ms * DELAY_MULTS[2] * ms_to_smp, det * DETUNE_MULTS[2], self.rate);
            let v3 = self.voices[3].run(mono, base_ms * DELAY_MULTS[3] * ms_to_smp, det * DETUNE_MULTS[3], self.rate);

            // Blend 4-voice pair smoothly with zero clicks.
            let norm = 1.0 / (1.0 + 0.5 * extra);
            let wl_raw = (f64::from(v0) + 0.72 * extra * f64::from(v2)) * norm;
            let wr_raw = (f64::from(v1) + 0.72 * extra * f64::from(v3)) * norm;

            let wl_f = self.high_cut[0].low(&self.hc_t, self.low_cut[0].high(&self.lc_t, wl_raw));
            let wr_f = self.high_cut[1].low(&self.hc_t, self.low_cut[1].high(&self.lc_t, wr_raw));
            let wm = 0.5 * (wl_f + wr_f);
            let ws = 0.5 * (wl_f - wr_f) * width;
            let (wl, wr) = (wm + ws, wm - ws);

            // When Dry is on, keep lead anchored and steady across the whole Mix sweep.
            let dry_gain = dry_amt * (1.0 - 0.20 * mix);
            let wet_gain = mix * if dry_amt > 0.5 { 0.85 } else { 1.0 };
            let ol = out * (f64::from(l_in) * dry_gain + wl * wet_gain);
            let or = out * (f64::from(r_in) * dry_gain + wr * wet_gain);
            left[i] = ol as f32;
            right[i] = or as f32;
            self.meter_env = (self.meter_env * 0.9985).max(mono.abs().max((wl as f32).abs()).max((wr as f32).abs()));
        }
        if let Some(window) = window {
            window.energy.store(self.meter_env.to_bits(), Relaxed);
        }
    }
}

#[derive(Default)]
pub struct Window {
    energy: AtomicU32,
}

impl Extension for Window {
    fn render(&self, canvas: &mut Canvas, model: &dyn Model, state: &ViewState, _: &str) -> Option<Vec<Hit>> {
        let mut p = Panel::modern(canvas, model, state, &SPEC, &PARAMS, ACCENT, "Stereo Doubler");
        p.modern_choice("voices", Rect::new(406.0, 13.0, 154.0, 26.0));
        p.modern_switch("dry", Rect::new(568.0, 13.0, 74.0, 26.0));
        let card = p.glass_well(Rect::new(18.0, 52.0, 624.0, 214.0));
        let (cx, cy) = (card.cx(), card.bottom() - 36.0);
        let max_r = 148.0f32;

        // Concentric distance arcs representing delay depth.
        for frac in [0.35f32, 0.68, 1.0] {
            let r = max_r * frac;
            p.c.arc(cx, cy, r, PI, PI, 1.0, Color::rgb(0xffffff).with_alpha(18));
        }
        p.c.line(cx - max_r * 1.45, cy, cx + max_r * 1.45, cy, 1.0, Color::rgb(0xffffff).with_alpha(26));
        p.c.line(cx, cy, cx, cy - max_r, 1.0, Color::rgb(0xffffff).with_alpha(18));
        p.c.text_center(Font::new(10), Rect::new(cx - max_r * 1.56, cy - 8.0, 20.0, 14.0), MUTED.with_alpha(160), "L");
        p.c.text_center(Font::new(10), Rect::new(cx + max_r * 1.36, cy - 8.0, 20.0, 14.0), MUTED.with_alpha(160), "R");
        p.c.text_center(Font::new(10), Rect::new(cx - 16.0, cy - max_r - 17.0, 32.0, 13.0), MUTED.with_alpha(140), "40 ms");

        let energy = f32::from_bits(self.energy.load(Relaxed)).clamp(0.0, 1.0);
        let delay_norm = ((p.value("delay") - 5.0) / 35.0).clamp(0.0, 1.0);
        let width_norm = (p.value("width") / 150.0).clamp(0.0, 1.0);
        let detune = p.value("detune");
        let mix_norm = (p.value("mix") / 100.0).clamp(0.0, 1.0);
        let four = model.plain("voices") > 0.5;
        let dry_on = model.plain("dry") > 0.5;

        // Draw double nodes symmetrically in the soundstage.
        let voices: &[(f32, f32, f32, &str)] = if four {
            &[(-1.0, 0.72, -1.0, "L1"), (1.0, 0.85, 1.0, "R1"), (-0.52, 0.96, 0.55, "L2"), (0.52, 1.08, -0.55, "R2")]
        } else {
            &[(-1.0, 0.78, -1.0, "L"), (1.0, 0.92, 1.0, "R")]
        };
        for &(pan, depth_m, det_m, tag) in voices {
            let spread = pan * width_norm * (max_r * 1.15);
            let dist = (0.28 + 0.62 * delay_norm) * max_r * depth_m.min(1.0);
            let nx = cx + spread;
            let ny = (cy - dist).max(card.y + 30.0);
            let alpha = (95.0 + 150.0 * mix_norm) as u8;
            let glow_r = 12.0 + 16.0 * energy * mix_norm;
            p.c.line(cx, cy, nx, ny, 1.0, ACCENT.with_alpha(52));
            p.c.fill_circle(nx, ny, glow_r, ACCENT.with_alpha(38));
            p.c.fill_circle(nx, ny, 6.5, ACCENT.with_alpha(alpha));
            p.c.stroke_circle(nx, ny, 6.5, 1.2, Color::rgb(0xffffff).with_alpha(150));
            let ct = detune * det_m;
            let lbl = if ct >= 0.05 { format!("{tag} +{ct:.1}") } else if ct <= -0.05 { format!("{tag} {ct:.1}") } else { tag.into() };
            p.c.text_center(Font::new(10), Rect::new(nx - 34.0, ny - 22.0, 68.0, 13.0), TEXT.with_alpha(200), &lbl);
        }

        // Anchored center dry lead node.
        let lead_c = if dry_on { DRY_CYAN } else { MUTED.with_alpha(80) };
        p.c.fill_circle(cx, cy, 14.0 + 12.0 * energy, lead_c.with_alpha(if dry_on { 44 } else { 15 }));
        p.c.fill_circle(cx, cy, 7.5, lead_c);
        p.c.stroke_circle(cx, cy, 7.5, 1.5, Color::rgb(0xffffff).with_alpha(if dry_on { 220 } else { 70 }));
        p.c.text_center(Font::new(10).bold(), Rect::new(cx - 28.0, cy + 12.0, 56.0, 13.0), lead_c, if dry_on { "LEAD" } else { "WET ONLY" });

        // Filter passband strip showing low cut to high cut of the doubles.
        let strip = Rect::new(card.x + 18.0, card.bottom() - 12.0, 170.0, 4.0);
        let log_pos = |hz: f32| ((hz / 40.0).log10() / (20_000.0f32 / 40.0).log10()).clamp(0.0, 1.0);
        let x0 = strip.x + strip.w * log_pos(p.value("low_cut"));
        let x1 = strip.x + strip.w * log_pos(p.value("high_cut"));
        p.c.fill_rrect(strip, 2.0, Color::rgb(0x212530));
        p.c.fill_rrect(Rect::new(x0, strip.y, (x1 - x0).max(4.0), strip.h), 2.0, ACCENT.with_alpha(200));
        p.c.text(Font::new(10), strip.x, strip.y - 14.0, MUTED.with_alpha(165), &format!("{} – {}", model.text("low_cut"), model.text("high_cut")));

        let det_txt = format!("±{detune:.1} ct");
        p.readout_badge(Rect::new(card.x + 12.0, card.y + 10.0, 108.0, 22.0), "DETUNE", &det_txt, ACCENT);
        p.c.text_right(Font::new(10), card.right() - 12.0, card.y + 15.0, TEXT.with_alpha(115), "Dual-head ADT · zero LFO swoosh");
        p.modern_row(&["delay", "detune", "width", "low_cut", "high_cut", "mix", "output"], 14.0, 646.0, 326.0, 21.0);
        Some(p.hits)
    }

    fn paint(&self, _: &mut Canvas, _: &dyn Model) {}
    fn click(&self, _: f32, _: f32, _: Option<&Arc<dyn GuiContext>>) -> bool { false }
}
