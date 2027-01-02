// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Auto Pan: a rhythmic analog-style stereo auto-panner with a curve of eight draggable points, groove offset,
//! swing and an envelope-triggered restart. With Sync it goes round with the song: a cycle is a part of a bar, and while
//! the song plays the curve begins where the bar does.
//!
//! The panning law is the constant-power balance curve of an analog pan potentiometer, with the slew of a lamp and
//! photocell pair: `gL = sqrt(2) cos((p+1) pi/4)`, `gR = sqrt(2) sin((p+1) pi/4)`. The timing and shape ideas follow
//! U. Zölzer (ed.), "DAFX: Digital Audio Effects", Wiley, 2nd edition, 2011 (modulation and amplitude panning), and
//! the swing subdivision is the usual 2:1 long-short pair from drum-machine and groove-box practice.
//!
//! The picture is the panning curve itself: drag any of its eight points, double-click one to put it back, and the
//! ball follows the pan the DSP really applies. The orbit on the right shows the same pan on the stereo field.

use std::f32::consts::{FRAC_PI_4, SQRT_2};

use aq_suite::core::{AqEffect, ParamView, ProcessCtx, readout};
use aq_suite::{machine, picture};
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::{TEXT, TEXT_AXIS, TEXT_SECONDARY};
use aq_ui::control::{percent, switch};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqMouse, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Font, Rect};

const P_RATE: usize = 1;
const P_SYNC: usize = 2;
const P_DEPTH: usize = 3;
const P_OFFSET: usize = 4;
const P_SWING: usize = 5;
const P_RETRIG: usize = 6;
/// Beats in a cycle for each choice of Sync; 0 runs at Rate.
const CYCLE: [f64; 7] = [0.0, 4.0, 2.0, 1.0, 2.0 / 3.0, 0.5, 0.25];

pub const PARAMS: [Param; 7] = [
    power("bypass"),
    // 0.05–20 Hz in 0.05 Hz steps with two decimals: every step has a distinct, lossless readout ("5.00 Hz").
    Param { id: "rate", name: "Rate", scale: aq_ui::Scale::Even { min: 0.05, max: 20.0, steps: 399, digits: 2, unit: " Hz", low: "" }, start: 99 },
    aq_ui::control::names("sync", "Sync", &["Free", "1/1", "1/2", "1/4", "1/4T", "1/8", "1/16"], 0),
    percent("depth", "Depth", 0, 100, 70),
    percent("offset", "Offset", -50, 50, 0),
    percent("swing", "Swing", 0, 100, 0),
    switch("retrigger", "Retrigger", false),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("PAN CURVE AND ORBIT")
    .with_columns(5)
    .with_readouts(&[Readout::OutLevel, Readout::Correlation])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Auto Pan",
    short: "Auto Pan",
    about: "Rhythmic analog auto-panner with custom curves, groove offset, swing and envelope-triggered movement",
    category: "Modulation",
    family: Modulation,
    size: Compact,
    params: PARAMS,
    layout: LAYOUT,
    macros: &[],
    tabs: &[],
    hq: None,
    power: Some("bypass"),
    keyboard: false,
    diagnostics: &[],
}

pub const PRESETS: PresetTable = &[
    ("Slow Orbit", &[("rate", "0.50"), ("depth", "55")]),
    ("Classic Pan", &[("rate", "1.20"), ("depth", "100")]),
    ("Eighth Pan", &[("rate", "2.00"), ("sync", "1/4"), ("depth", "100")]),
    ("Quarter Swell", &[("rate", "1.00"), ("sync", "1/2"), ("depth", "85"), ("offset", "10")]),
    ("Swung Eighths", &[("rate", "2.00"), ("sync", "1/4"), ("depth", "100"), ("offset", "20"), ("swing", "50")]),
    ("Fast Shimmer", &[("rate", "8.00"), ("depth", "100")]),
    ("Offbeat", &[("rate", "2.00"), ("sync", "1/4"), ("depth", "90"), ("offset", "25")]),
    ("Triplet Sway", &[("rate", "3.00"), ("sync", "1/4T"), ("depth", "80"), ("offset", "-15")]),
    ("Slow Drift", &[("rate", "0.25"), ("depth", "90")]),
    ("Subtle Motion", &[("rate", "0.80"), ("depth", "28")]),
    ("Wide Swing", &[("rate", "2.00"), ("depth", "100"), ("offset", "10"), ("swing", "70")]),
    ("Trigger Burst", &[("rate", "1.50"), ("depth", "100"), ("swing", "20"), ("retrigger", "On")]),
    ("Trigger Slow", &[("rate", "0.60"), ("depth", "90"), ("offset", "5"), ("retrigger", "On")]),
    ("Tight Shake", &[("rate", "10.00"), ("depth", "100")]),
];

// ------------------------------------------------------------------------------------------------------- the window

const POINTS: usize = 8;
const DEFAULT_CURVE: [f32; POINTS] = [0.0, 0.707_106_77, 1.0, 0.707_106_77, 0.0, -0.707_106_77, -1.0, -0.707_106_77];
const MAGIC: [u8; 4] = *b"APC1";

fn decode(tail: &[u8]) -> [f32; POINTS] {
    if tail.len() < 4 + POINTS * 2 || tail[..4] != MAGIC {
        return DEFAULT_CURVE;
    }
    let mut out = DEFAULT_CURVE;
    for (k, slot) in out.iter_mut().enumerate() {
        let at = 4 + k * 2;
        let raw = i16::from_le_bytes([tail[at], tail[at + 1]]);
        *slot = (f32::from(raw) / 1000.0).clamp(-1.0, 1.0);
    }
    out
}

fn encode(curve: &[f32; POINTS]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + POINTS * 2);
    out.extend_from_slice(&MAGIC);
    for v in curve {
        let scaled = (v.clamp(-1.0, 1.0) * 1000.0).round() as i16;
        out.extend_from_slice(&scaled.to_le_bytes());
    }
    out
}

/// Periodic Catmull-Rom through the eight points: a smooth curve that meets itself without a corner.
fn curve_at(c: &[f32; POINTS], phase: f32) -> f32 {
    let x = phase.rem_euclid(1.0) * POINTS as f32;
    let i = (x.floor() as usize) % POINTS;
    let t = x - x.floor();
    let (p0, p1, p2, p3) = (c[(i + POINTS - 1) % POINTS], c[i], c[(i + 1) % POINTS], c[(i + 2) % POINTS]);
    let v = 0.5 * ((2.0 * p1) + (-p0 + p2) * t + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t * t + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t * t * t);
    v.clamp(-1.0, 1.0)
}

/// Swing warps time so the first half of the cycle takes `a` of the period and the second takes `1 - a`.
fn swing_warp(u: f32, swing: f32) -> f32 {
    let u = u.rem_euclid(1.0);
    let a = 0.5 + swing.clamp(0.0, 1.0) / 6.0;
    if u < a { 0.5 * u / a } else { 0.5 + 0.5 * (u - a) / (1.0 - a) }
}

#[derive(Clone, Copy)]
struct Geo {
    chart: Rect,
    cy: f32,
    amp: f32,
    orbit: (f32, f32, f32),
}

fn geo(r: Rect) -> Geo {
    let chart = Rect::new(r.x + 24.0, r.y + 6.0, (r.w - 24.0 - 112.0).max(120.0), (r.h - 22.0).max(40.0));
    Geo { chart, cy: chart.cy(), amp: (chart.h * 0.5 - 4.0).max(6.0), orbit: (r.right() - 52.0, chart.cy(), 32.0f32) }
}

impl Geo {
    fn x(&self, phase: f32) -> f32 { self.chart.x + phase.clamp(0.0, 1.0) * self.chart.w }
    fn y(&self, pan: f32) -> f32 { self.cy - pan.clamp(-1.0, 1.0) * self.amp }
}

fn act(a: &mut AqAct) {
    let g = geo(a.plot);
    let mut curve = decode(a.tail);
    let before = curve;
    let chart = g.chart;
    let inside = Rect::new(chart.x - 8.0, chart.y - 8.0, chart.w + 16.0, chart.h + 16.0).contains(a.x, a.y);
    let nearest = |x: f32| -> usize { (((x - chart.x) / chart.w * POINTS as f32).round() as i32).clamp(0, POINTS as i32 - 1) as usize };
    match a.mouse {
        AqMouse::Press { double } => {
            *a.hand = [-1; 4];
            if inside {
                let k = nearest(a.x);
                if double {
                    curve[k] = DEFAULT_CURVE[k];
                } else {
                    *a.hand = [k as i32, 0, 0, 0];
                }
            }
        }
        AqMouse::Drag => {
            if a.hand[0] >= 0 {
                let k = (a.hand[0] as usize).min(POINTS - 1);
                curve[k] = ((g.cy - a.y) / g.amp).clamp(-1.0, 1.0);
            }
        }
        AqMouse::Wheel(notches) => {
            if inside {
                let k = nearest(a.x);
                curve[k] = (curve[k] + 0.05 * notches).clamp(-1.0, 1.0);
            }
        }
        AqMouse::Release | AqMouse::Menu => {}
    }
    if curve != before {
        *a.tail = encode(&curve);
    }
}

fn draw(p: &mut AqPaint) {
    let r = p.plot;
    let g = geo(r);
    let curve = decode(p.tail);
    let depth = (p.value("depth") / 100.0).clamp(0.0, 1.0);
    let (accent, second, white) = (p.ink(p.accent), p.ink(p.secondary), p.ink(Color::rgb(0xffffff)));
    let chart = g.chart;
    p.c.fill_rrect(Rect::new(chart.x, chart.y, chart.w, chart.h), 6.0, Color::rgb(0x0a0c10).with_alpha(170));
    // R/L guides and centre line.
    p.c.text(Font::new(10).bold(), chart.x - 17.0, chart.y - 1.0, accent, "R");
    p.c.text(Font::new(10).bold(), chart.x - 17.0, chart.bottom() - 12.0, second, "L");
    p.c.line(chart.x, g.cy, chart.right(), g.cy, 1.0, white.with_alpha(26));
    p.c.line(chart.x, g.y(1.0), chart.right(), g.y(1.0), 1.0, white.with_alpha(12));
    p.c.line(chart.x, g.y(-1.0), chart.right(), g.y(-1.0), 1.0, white.with_alpha(12));
    for k in 0..=POINTS {
        let x = g.x(k as f32 / POINTS as f32);
        p.c.line(x, chart.y, x, chart.bottom(), 1.0, white.with_alpha(if k == 0 || k == POINTS { 28 } else { 12 }));
    }
    for (k, label) in ["0", "1/4", "1/2", "3/4", "1"].iter().enumerate() {
        let x = g.x(k as f32 / 4.0);
        p.c.text_center(Font::new(9), Rect::new(x - 22.0, chart.bottom() + 2.0, 44.0, 12.0), TEXT_AXIS, label);
    }
    // The effective pan curve (what is heard) and the raw shape (what the handles set).
    const N: usize = 128;
    let mut heard: [(f32, f32); N + 1] = [(0.0, 0.0); N + 1];
    for (i, slot) in heard.iter_mut().enumerate() {
        let t = i as f32 / N as f32;
        let v = depth * curve_at(&curve, t);
        *slot = (g.x(t), g.y(v));
    }
    let mut body = heard.to_vec();
    body.push((chart.right(), g.cy));
    body.push((chart.x, g.cy));
    p.c.fill_polygon(&body, accent.with_alpha(if p.bypassed { 10 } else { 26 }));
    p.c.polyline(&heard, 4.5, accent.with_alpha(if p.bypassed { 10 } else { 26 }));
    for i in 0..N {
        let (a, b) = (heard[i], heard[i + 1]);
        let mid = 0.5 * (a.1 + b.1);
        let ink = if mid <= g.cy { accent } else { second };
        p.c.line(a.0, a.1, b.0, b.1, 2.0, ink);
    }
    if depth < 0.995 {
        let ghost: Vec<(f32, f32)> = (0..=N).map(|i| {
            let t = i as f32 / N as f32;
            (g.x(t), g.y(curve_at(&curve, t)))
        }).collect();
        p.c.polyline(&ghost, 1.0, white.with_alpha(50));
    }
    // The eight handles.
    for (k, v) in curve.iter().enumerate() {
        let x = g.x(k as f32 / POINTS as f32);
        let y = g.y(*v);
        let hot = p.hand.is_some_and(|h| h[0] == k as i32) || (p.hand.is_none() && p.mouse.is_some_and(|m| (m.0 - x).hypot(m.1 - y) < 11.0));
        let ink = if *v >= 0.0 { accent } else { second };
        if hot {
            p.c.fill_circle(x, y, 10.0, ink.with_alpha(60));
        }
        p.c.fill_circle(x, y, 4.6, ink);
        if hot {
            p.c.fill_circle(x, y, 2.0, Color::rgb(0x0b0d11));
            let tag = Rect::new(x - 20.0, y - 26.0, 40.0, 15.0);
            p.c.fill_rrect(tag, 7.0, Color::rgb(0x0b0d11).with_alpha(220));
            p.c.text_center(Font::new(9).bold(), tag, TEXT, &format!("{:+}", (*v * 100.0).round() as i32));
        } else {
            p.c.stroke_circle(x, y, 5.8, 1.0, white.with_alpha(if p.bypassed { 60 } else { 150 }));
        }
    }
    // Real pan and phase from the DSP.
    let phase = p.telemetry.extra_readout(1).filter(|v| v.is_finite());
    let pan = p.telemetry.extra_readout(0).filter(|v| v.is_finite()).map(|v| v.clamp(-1.0, 1.0));
    if let Some(ph) = phase {
        let x = g.x(ph.rem_euclid(1.0));
        p.c.line(x, chart.y, x, chart.bottom(), 1.0, white.with_alpha(90));
        if let Some(pa) = pan {
            let (bx, by) = (x, g.y(pa));
            let ink = if pa >= 0.0 { accent } else { second };
            p.c.fill_circle(bx, by, 9.5, ink.with_alpha(50));
            p.c.fill_circle(bx, by, 5.6, ink);
            p.c.fill_circle(bx, by, 2.4, white);
        }
    }
    // A loudspeaker that turns: it is heard from where its horn looks.
    let (ox, _, or) = g.orbit;
    let high = r.h + 2.0;
    let body = machine::ROTARY.within(Rect::new(ox - or - 18.0, r.y - 2.0, 2.0 * or + 36.0, high - 14.0), 0.0);
    machine::ROTARY.add(p.c, body, if p.bypassed { 0.35 } else { 0.95 });
    p.c.text(Font::new(10).bold(), body.x - 12.0, r.bottom() - 14.0, second, "L");
    p.c.text_right(Font::new(10).bold(), body.right() + 12.0, r.bottom() - 14.0, accent, "R");
    if let Some(pa) = pan {
        let ink = if pa >= 0.0 { accent } else { second };
        let (x, y) = (body.x + if pa >= 0.0 { 0.745 } else { 0.265 } * body.w, body.y + 0.40 * body.h);
        picture::glow(p.c, x, y, 0.30 * body.w, ink.with_alpha((235.0 * pa.abs()) as u8));
        p.c.text_center(Font::new(10).bold(), Rect::new(ox - 40.0, r.bottom() - 15.0, 80.0, 14.0), ink, &format!("{}{:.0}%", if pa >= 0.0 { "R " } else { "L " }, pa.abs() * 100.0));
    }
}

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;
const TRIGGER_DB: f32 = -30.0;
const HYSTERESIS: f32 = 0.5;

pub struct AutoPan {
    rate: f32,
    curve: [f32; POINTS],
    rate_now: f32,
    depth: f32,
    offset: f32,
    swing: f32,
    retrigger: bool,
    raw_phase: f32,
    shown_phase: f32,
    pan: f32,
    env: f32,
    armed: bool,
    fresh: bool,
    since: usize,
}

impl AutoPan {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = |tau: f32| if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (tau * self.rate)).exp() };
        let rate = p.f(P_RATE);
        self.rate_now += (rate - self.rate_now) * glide(0.02);
        self.depth += (p.f(P_DEPTH) / 100.0 - self.depth) * glide(0.012);
        self.offset += (p.f(P_OFFSET) / 100.0 - self.offset) * glide(0.025);
        self.swing += (p.f(P_SWING) / 100.0 - self.swing) * glide(0.025);
        self.retrigger = p.on(P_RETRIG);
        self.fresh = false;
    }
}

impl AqEffect for AutoPan {
    fn new(rate: f32) -> Self {
        AutoPan {
            rate,
            curve: DEFAULT_CURVE,
            rate_now: 5.0,
            depth: 0.7,
            offset: 0.0,
            swing: 0.0,
            retrigger: false,
            raw_phase: 0.0,
            shown_phase: 0.0,
            pan: 0.0,
            env: 0.0,
            armed: true,
            fresh: true,
            since: 0,
        }
    }

    fn reset(&mut self) {
        self.raw_phase = 0.0;
        self.shown_phase = 0.0;
        self.pan = 0.0;
        self.env = 0.0;
        self.armed = true;
        self.fresh = true;
        self.since = 0;
    }

    fn load(&mut self, drawn: &[u8]) {
        self.curve = decode(drawn);
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        let rate = self.rate;
        let atk = 1.0 - (-1.0 / (0.001 * rate)).exp();
        let rel = 1.0 - (-1.0 / (0.050 * rate)).exp();
        let slew = 1.0 - (-1.0 / (0.002 * rate)).exp();
        let thresh = 10f32.powf(TRIGGER_DB / 20.0);
        let rearm = thresh * HYSTERESIS;
        // With Sync: the speed of the song, and while it plays its place.
        let cycle = CYCLE[(p.i(P_SYNC).max(0) as usize).min(CYCLE.len() - 1)];
        let beat = f64::from(cx.tempo.clamp(20.0, 999.0)) / 60.0 / f64::from(rate);
        for i in 0..n {
            if self.since % STRIDE == 0 {
                self.follow(&p);
            }
            self.since = self.since.wrapping_add(1);
            let (xl, xr) = (left[i], right[i]);
            // Envelope follower: the movement can start again with every new sound.
            let loud = xl.abs().max(xr.abs());
            self.env += (loud - self.env) * if loud > self.env { atk } else { rel };
            if self.env < rearm {
                self.armed = true;
            }
            if self.armed && self.env >= thresh {
                self.armed = false;
                if self.retrigger {
                    self.raw_phase = 0.0;
                }
            }
            match (cycle > 0.0, cx.beats) {
                // A restart by the sound has its own place; the song's holds without it.
                (true, Some(at)) if !self.retrigger => self.raw_phase = ((at + beat * i as f64) / cycle).rem_euclid(1.0) as f32,
                (true, _) => self.raw_phase = (self.raw_phase + (beat / cycle) as f32).fract(),
                _ => self.raw_phase = (self.raw_phase + self.rate_now / rate).fract(),
            }
            let u = (self.raw_phase + self.offset).rem_euclid(1.0);
            let phase = swing_warp(u, self.swing);
            self.shown_phase = phase;
            let target = (self.depth * curve_at(&self.curve, phase)).clamp(-1.0, 1.0);
            self.pan += (target - self.pan) * slew;
            let theta = (self.pan + 1.0) * FRAC_PI_4;
            let (sin, cos) = theta.sin_cos();
            left[i] = xl * SQRT_2 * cos;
            right[i] = xr * SQRT_2 * sin;
        }
        cx.telemetry.readout(readout::EXTRA_1, self.pan);
        cx.telemetry.readout(readout::EXTRA_2, self.shown_phase);
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-auto-pan";
    const VST3_ID: [u8; 16] = [0x32, 0x32, 0xf7, 0xee, 0x07, 0x32, 0x1c, 0x13, 0x16, 0x55, 0xd7, 0x2e, 0x3e, 0x5f, 0xc8, 0xd1];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Tremolo,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Modulation,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = AutoPan;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{max_step, null_db, song, Stereo};
    use aq_suite::bench::{run_effect, run_effect_events};
    use aq_suite::core::NoTelemetry;
    use aq_suite::gate1::{FxProfile, audit_effect};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;

    fn steps(settings: &[(&'static str, &'static str)]) -> Vec<i32> {
        let owned: Vec<(&'static str, &'static str)> = settings.to_vec();
        let leaked: &'static [(&'static str, &'static str)] = Box::leak(owned.into_boxed_slice());
        resolve_params(&PARAMS, Box::leak(Box::new([("Test", leaked)]))).remove(0).steps
    }

    fn play(settings: &[(&'static str, &'static str)], input: &Stereo) -> Stereo {
        run_effect::<AutoPan>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    fn dc(frames: usize, amp: f32) -> Stereo {
        Stereo { l: vec![amp; frames], r: vec![amp; frames] }
    }

    /// The pan position the panner really applied, recovered from its two output gains on a steady input:
    /// with `L = a gL`, `R = a gR`, the normalized difference is `sin(p pi / 2)`.
    fn recovered_pan(out: &Stereo) -> Vec<f32> {
        out.l.iter().zip(&out.r).map(|(l, r)| {
            let (l2, r2) = (f64::from(*l).powi(2), f64::from(*r).powi(2));
            let s = ((r2 - l2) / (r2 + l2).max(1e-30)).clamp(-1.0, 1.0);
            (2.0 / std::f64::consts::PI * s.asin()) as f32
        }).collect()
    }

    fn crossings(pan: &[f32], from: usize, to: usize) -> Vec<(f32, bool)> {
        let mut out = Vec::new();
        for i in from.max(1)..to.min(pan.len()) {
            let (a, b) = (pan[i - 1], pan[i]);
            if (a < 0.0 && b >= 0.0) || (a > 0.0 && b <= 0.0) {
                let t = i as f32 - 1.0 + (-a) / (b - a);
                out.push((t, b > a));
            }
        }
        out
    }

    #[test]
    fn gate1_auto_pan() {
        let profile = FxProfile { tail_s: 0.3, max_peak: 2.5, latency_48k: 0, click_limit: 1.5, presets: (12, 20), ..FxProfile::BASE };
        audit_effect::<AutoPan>("AQ Auto Pan", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn rate_sets_the_cycles_and_depth_sets_how_far_it_swings() {
        for (rate, cycles) in [("0.50", 2.0f32), ("2.00", 8.0)] {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("rate", rate), ("depth", "100"), ("offset", "0"), ("swing", "0")]));
            let out = play(settings, &dc(4 * 48_000, 0.5));
            let pan = recovered_pan(&out);
            let cross = crossings(&pan, 48_000 / 20, pan.len());
            let got_cycles = cross.len() as f32 / 2.0;
            assert!((got_cycles - cycles).abs() <= 1.0, "rate {rate} Hz over 4 s: {got_cycles} cycles ({:?})", cross.iter().map(|c| c.0 / RATE).collect::<Vec<_>>());
        }
        for (depth, want) in [("100", 1.0f32), ("50", 0.5), ("25", 0.25)] {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("rate", "2.00"), ("depth", depth), ("offset", "0"), ("swing", "0")]));
            let out = play(settings, &dc(2 * 48_000, 0.5));
            let pan = recovered_pan(&out);
            let top = pan[48_000 / 10..].iter().fold(0f32, |m, v| m.max(v.abs()));
            assert!((top - want).abs() < 0.03, "depth {depth}% gave {top:.3} of full swing");
        }
        // At the far right the left side is silent and the right side is 3 dB up; in the middle both are unity.
        let out = play(&[("rate", "2.00"), ("depth", "100"), ("offset", "0")], &dc(48_000, 0.5));
        let right_at = (0.125 * RATE) as usize; // phase 0.25 after offset 0: pan = +1
        assert!(out.l[right_at].abs() < 0.02, "full right must silence the left: {}", out.l[right_at]);
        assert!((out.r[right_at] - 0.5 * SQRT_2).abs() < 0.02, "full right must lift the right to +3 dB: {}", out.r[right_at]);
        let centre = 0usize;
        assert!((out.l[centre] - 0.5).abs() < 0.01 && (out.r[centre] - 0.5).abs() < 0.01);
    }

    #[test]
    fn offset_moves_the_curve_in_time() {
        for (offset, sign) in [("25", 1.0f32), ("-25", -1.0f32)] {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("rate", "1.00"), ("depth", "100"), ("offset", offset), ("swing", "0")]));
            let out = play(settings, &dc(2 * 48_000, 0.5));
            let pan = recovered_pan(&out);
            let early = pan[(0.03 * RATE) as usize];
            let quarter = pan[(0.28 * RATE) as usize];
            assert!(early * sign > 0.8, "offset {offset}%: at 30 ms pan should be near {sign}: {early:.3}");
            assert!(quarter.abs() < 0.35, "offset {offset}%: a quarter cycle later it passes the middle: {quarter:.3}");
        }
    }

    #[test]
    fn swing_makes_the_first_half_longer() {
        let duration = |swing: &'static str| -> (f32, f32) {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("rate", "1.00"), ("depth", "100"), ("offset", "0"), ("swing", swing)]));
            let out = play(settings, &dc(4 * 48_000, 0.5));
            let pan = recovered_pan(&out);
            let cross = crossings(&pan, 48_000 / 20, pan.len());
            let mut pos = Vec::new();
            let mut neg = Vec::new();
            for w in cross.windows(2) {
                let dt = (w[1].0 - w[0].0) / RATE;
                if w[0].1 { pos.push(dt); } else { neg.push(dt); }
            }
            let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len().max(1) as f32;
            (mean(&pos), mean(&neg))
        };
        let (p0, n0) = duration("0");
        assert!((p0 - 0.5).abs() < 0.02 && (n0 - 0.5).abs() < 0.02, "no swing: {p0:.3} / {n0:.3} s");
        let (p1, n1) = duration("100");
        assert!((p1 - 2.0 / 3.0).abs() < 0.02, "swing 100: right half {p1:.3} s, want 0.667");
        assert!((n1 - 1.0 / 3.0).abs() < 0.02, "swing 100: left half {n1:.3} s, want 0.333");
        let (p5, n5) = duration("50");
        assert!(p5 > p0 + 0.03 && p5 < p1, "swing 50 sits between: {p5:.3}");
        assert!(n5 < n0 - 0.03 && n5 > n1, "swing 50 sits between: {n5:.3}");
    }

    #[test]
    fn retrigger_restarts_the_cycle_on_a_new_sound() {
        let frames = 62_000;
        let mut input = Stereo::silence(frames);
        for i in 0..7_200 { input.l[i] = 0.5; input.r[i] = 0.5; } // 0.15 s
        for i in 33_600..43_200 { input.l[i] = 0.5; input.r[i] = 0.5; } // 0.70 .. 0.90 s
        let run = |retrigger: &'static str| {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("rate", "1.00"), ("depth", "100"), ("offset", "0"), ("swing", "0"), ("retrigger", retrigger)]));
            recovered_pan(&play(settings, &input))
        };
        let (on, off) = (run("On"), run("Off"));
        let at = |v: &[f32], s: f32| v[(s * RATE) as usize];
        // Both start the first sound together.
        assert!((at(&on, 0.10) - at(&off, 0.10)).abs() < 0.04, "without a new sound both follow the same cycle: {:.3} vs {:.3}", at(&on, 0.10), at(&off, 0.10));
        // The second sound: Retrigger On starts from the beginning (centre, moving right), Off is wherever it was (left).
        let (a, b) = (at(&on, 0.73), at(&off, 0.73));
        assert!(a > 0.04 && a < 0.45, "with retrigger the second sound restarts near the centre moving right: {a:.3}");
        assert!(b < -0.5, "without retrigger the second sound is wherever the free cycle is (left): {b:.3}");
    }

    #[test]
    fn the_custom_curve_is_what_is_heard_and_output_scales() {
        // A curve pulled to the right at every point holds the sound on the right.
        let bytes = encode(&[1.0; POINTS]);
        let mut dsp = AutoPan::new(RATE);
        dsp.load(&bytes);
        dsp.reset();
        let input = dc(4_800, 0.5);
        let mut out = input.clone();
        let st = steps(&[("rate", "1.00"), ("depth", "100"), ("offset", "0")]);
        let mut at = 0usize;
        while at < out.l.len() {
            let to = (at + 128).min(out.l.len());
            let params = ParamView { steps: &st, defs: &PARAMS };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
            dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
            at = to;
        }
        assert!(out.l[4_000].abs() < 0.01, "curve all right: left must fall silent, got {}", out.l[4_000]);
        assert!((out.r[4_000] - 0.5 * SQRT_2).abs() < 0.01, "curve all right: right at +3 dB, got {}", out.r[4_000]);
        // Encoding round-trips every value to a thousandth.
        let c = [0.0, 0.25, -0.5, 1.0, -1.0, 0.123, -0.456, 0.789];
        let back = decode(&encode(&c));
        for (a, b) in c.iter().zip(&back) { assert!((a - b).abs() < 0.0011, "{a} vs {b}"); }
    }

    #[test]
    fn silence_in_is_silence_and_a_burst_leaves_nothing_behind() {
        let quiet = play(&[], &Stereo::silence(96_000));
        assert!(quiet.peak() == 0.0, "silence in must stay exactly silent: {}", quiet.peak());
        let mut input = dc(96_000, 0.4);
        for v in &mut input.l[8_000..] { *v = 0.0; }
        for v in &mut input.r[8_000..] { *v = 0.0; }
        let out = play(&[("rate", "2.00"), ("depth", "100")], &input);
        let tail = out.l[8_016..].iter().chain(&out.r[8_016..]).fold(0f32, |m, v| m.max(v.abs()));
        assert!(tail == 0.0, "after the sound stops nothing hangs on: {tail}");
    }

    /// A host that counts what the window tells it.
    #[derive(Default)]
    struct Host([std::sync::atomic::AtomicUsize; 3]);
    impl aq_suite::nih_plug::prelude::GuiContext for Host {
        fn plugin_api(&self) -> aq_suite::nih_plug::prelude::PluginApi { aq_suite::nih_plug::prelude::PluginApi::Clap }
        fn request_resize(&self) -> bool { true }
        unsafe fn raw_begin_set_parameter(&self, _: aq_suite::nih_plug::prelude::ParamPtr) { self.0[0].fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
        unsafe fn raw_set_parameter_normalized(&self, _: aq_suite::nih_plug::prelude::ParamPtr, _: f32) { self.0[1].fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
        unsafe fn raw_end_set_parameter(&self, _: aq_suite::nih_plug::prelude::ParamPtr) { self.0[2].fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
        fn get_state(&self) -> aq_suite::nih_plug::prelude::PluginState { aq_suite::nih_plug::prelude::PluginState { version: String::new(), params: Default::default(), fields: Default::default() } }
        fn set_state(&self, _: aq_suite::nih_plug::prelude::PluginState) {}
    }

    /// With Sync a cycle is a part of the bar, and begins where the bar does.
    #[test]
    fn sync_goes_round_with_the_song() {
        for (name, beats) in [("1/2", 2.0f64), ("1/4", 1.0), ("1/8", 0.5)] {
            let steps = steps(&[("sync", name), ("depth", "100")]);
            let mut fx = AutoPan::new(48_000.0);
            let (mut l, mut r) = (vec![0.5f32; 48_000], vec![0.5f32; 48_000]);
            // One second at 120 BPM: two beats, from the third beat of the song.
            for (k, (l, r)) in l.chunks_mut(480).zip(r.chunks_mut(480)).enumerate() {
                let params = ParamView { defs: &PARAMS, steps: &steps };
                let mut cx = ProcessCtx { params, rate: 48_000.0, tempo: 120.0, beats: Some(2.0 + k as f64 * 0.02), hq: false, sidechain: None, midi: &[], telemetry: &aq_suite::core::NoTelemetry, sample: k as u64 * 480 };
                fx.process(l, r, &mut cx);
            }
            // A quarter of a cycle in it is all on the right, at three quarters on the left.
            let at = |part: f64| (beats * part * 24_000.0) as usize;
            for turn in 0..(2.0 / beats) as usize {
                let (a, b) = (at(0.25 + turn as f64), at(0.75 + turn as f64));
                assert!(r[a] > 3.0 * l[a] && l[b] > 3.0 * r[b], "{name}, turn {turn}: {} {} and {} {}", l[a], r[a], l[b], r[b]);
            }
        }
    }

    #[test]
    fn layout_is_a_full_row_with_the_switch_under_it_and_a_real_plot() {
        use aq_ui::{AqBinding, AqPresetBank};
        let binding = AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS));
        let _ = binding.editor.apply_preset(0);
        let mut c = os_ui::Canvas::new(540, 360, 1.0).expect("canvas");
        let _ = binding.editor.render_view(&mut c, &binding.model());
        let f = binding.editor.frame();
        assert!(f.issues.is_empty(), "Auto Pan layout issues: {:?}", f.issues);
        assert_eq!(f.widgets.len(), 6, "six controls in the grid");
        assert!(f.widgets.iter().all(|w| (w.row == 1) == (w.id == "retrigger")), "the knobs on one row, the switch under them: {:?}", f.widgets.iter().map(|w| (w.id, w.row)).collect::<Vec<_>>());
        let units = f.widgets.iter().filter(|w| w.row == 0).map(|w| w.col + w.span).max().unwrap_or(0);
        assert_eq!(units, 5, "the row must fill the 5-column grid");
        let card = f.cards[0];
        assert!((card.bottom() - 340.0).abs() < 0.6, "control card must end on the bottom margin: {:?}", card);
        let plot = f.plot.expect("plot");
        assert!(plot.h >= 60.0, "the pan curve plot must be tall enough to drag: {plot:?}");
    }

    #[test]
    fn dragging_a_point_edits_the_stored_curve_and_the_sound() {
        use aq_ui::lemon_small_fx::editor::{Btn, Extension, Mods};
        use aq_ui::{AqBinding, AqPresetBank};
        let binding = AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS));
        let ed = &binding.editor;
        let _ = ed.apply_preset(0);
        let render = || {
            let mut c = os_ui::Canvas::new(540, 360, 1.0).unwrap();
            let _ = ed.render_view(&mut c, &binding.model());
            assert!(ed.render_issues().is_empty(), "{:?}", ed.render_issues());
        };
        render();
        // Before any edit the stored bytes are empty and the default curve is drawn.
        assert!(ed.tail().is_empty());
        let g = geo(ed.frame().plot.unwrap());
        let host = std::sync::Arc::new(Host::default());
        let context: std::sync::Arc<dyn aq_suite::nih_plug::prelude::GuiContext> = host.clone();
        let mods = Mods { ctrl: false, shift: false, alt: false };
        // Point 2 sits at phase 0.25 and pan +1; pull it down to -0.5.
        let (px, py) = (g.x(2.0 / 8.0), g.y(1.0));
        assert!(ed.down(px, py, Btn::Left, mods, false, Some(&context)));
        for k in 1..=10 { ed.moved(px, py + (g.y(-0.5) - py) * k as f32 / 10.0); }
        ed.up(Btn::Left, Some(&context));
        let curve = decode(&ed.tail());
        assert!((curve[2] + 0.5).abs() < 0.02, "point 2 should be at -0.5: {}", curve[2]);
        assert_eq!(curve[0], DEFAULT_CURVE[0], "the other points stay where they were");
        // The curve is state, not a parameter gesture: the host heard no parameter begin/end.
        let heard: Vec<usize> = host.0.iter().map(|n| n.load(std::sync::atomic::Ordering::Relaxed)).collect();
        assert!(heard[0] == 0 && heard[2] == 0, "curve edits are stored state, not parameter gestures: {heard:?}");
        // The changed curve is heard: a DC input now goes left when the phase reaches point 2.
        let frames = 24_000;
        let mut out = dc(frames, 0.5);
        let st = steps(&[("rate", "1.00"), ("depth", "100"), ("offset", "0")]);
        let mut dsp = AutoPan::new(RATE);
        dsp.load(&ed.tail());
        dsp.reset();
        let mut at = 0usize;
        while at < frames {
            let to = (at + 128).min(frames);
            let params = ParamView { steps: &st, defs: &PARAMS };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
            dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
            at = to;
        }
        let pan = recovered_pan(&out);
        let at_quarter = pan[(0.25 * RATE) as usize];
        assert!((at_quarter + 0.5).abs() < 0.08, "at the edited point the sound sits at -0.5: {at_quarter:.3}");
        // Double-click puts the point back.
        render();
        let g = geo(ed.frame().plot.unwrap());
        let (px, py) = (g.x(2.0 / 8.0), g.y(-0.5));
        assert!(ed.down(px, py, Btn::Left, mods, true, Some(&context)));
        ed.up(Btn::Left, Some(&context));
        assert!((decode(&ed.tail())[2] - 1.0).abs() < 0.001, "double-click restores the point");
    }

    #[test]
    fn the_ball_follows_the_real_pan_and_bypass_dims_the_figure() {
        use aq_ui::{AqBinding, AqPresetBank, AqTarget};
        let binding = AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS));
        let ed = &binding.editor;
        let _ = ed.apply_preset(0);
        let render = || {
            let mut c = os_ui::Canvas::new(540, 360, 1.0).unwrap();
            let _ = ed.render_view(&mut c, &binding.model());
            c
        };
        render();
        let plot = ed.frame().plot.unwrap();
        let g = geo(plot);
        let (ox, oy, or) = g.orbit;
        let orbit = Rect::new(ox - or - 8.0, oy - 26.0, 2.0 * or + 16.0, 52.0);
        let pixels = |c: &os_ui::Canvas, r: Rect| -> Vec<(u8, u8, u8, u8)> {
            let mut v = Vec::new();
            for y in r.y as u32..r.bottom() as u32 { for x in r.x as u32..r.right() as u32 { if let Some(px) = c.pixmap.pixel(x, y) { v.push((px.red(), px.green(), px.blue(), px.alpha())); } } }
            v
        };
        // Run the real DSP so the telemetry carries a real pan and phase.
        let st = steps(&[("rate", "1.00"), ("depth", "100")]);
        let out = run_effect_events::<AutoPan>(RATE, &PARAMS, &st, &dc(24_000, 0.5), 128, None, &[], binding.telemetry.as_ref());
        let pan = *recovered_pan(&out).last().unwrap();
        let shown = binding.telemetry.extra_readout(0).expect("pan published");
        assert!((shown - pan).abs() < 0.02, "published pan {shown} matches the audio {pan}");
        let a = render();
        // Place the ball at the other side and the picture must move.
        binding.telemetry.set_extra_readout(0, -pan.signum() * 0.9);
        binding.telemetry.set_extra_readout(1, 0.6);
        let b = render();
        let changed = pixels(&a, orbit).iter().zip(&pixels(&b, orbit)).filter(|(x, y)| x != y).count();
        assert!(changed > 60, "the orbit ball must follow the real pan ({changed} pixels changed)");
        // Bypass dims the drawing while labels stay readable.
        let luma = |c: &os_ui::Canvas| {
            let (mut sum, mut n) = (0u64, 0u64);
            for y in plot.y as u32..plot.bottom() as u32 { for x in plot.x as u32..plot.right() as u32 { if let Some(px) = c.pixmap.pixel(x, y) { sum += u64::from(px.red()) + u64::from(px.green()) + u64::from(px.blue()); n += 1; } } }
            sum as f64 / n.max(1) as f64
        };
        let active = luma(&render());
        assert!(ed.click_target(&AqTarget::Power));
        assert!(ed.is_bypassed());
        let dimmed = luma(&render());
        assert!(dimmed < active - 1.0, "bypass must dim the figure ({active:.1} -> {dimmed:.1})");
    }

    #[test]
    fn knobs_and_curve_changes_do_not_click() {
        let frames = 72_000;
        let input = Stereo::from_mono((0..frames).map(|i| {
            let t = i as f32 / RATE;
            0.42 * (std::f32::consts::TAU * 110.0 * t).sin() + 0.18 * (std::f32::consts::TAU * 330.0 * t + 0.7).sin() + 0.08 * (std::f32::consts::TAU * 997.0 * t + 1.3).sin()
        }).collect());
        let steady = play(&[("rate", "2.00"), ("depth", "70")], &input);
        let natural = max_step(&Stereo { l: steady.l[24_000..36_000].to_vec(), r: steady.r[24_000..36_000].to_vec() });
        let moves: &[(&'static str, &'static str, &'static str)] = &[
            ("rate", "0.50", "15.00"), ("depth", "100", "10"), ("offset", "-40", "40"), ("swing", "0", "100"),
        ];
        for (id, from, to) in moves {
            let mk = |val: &'static str| -> &'static [(&'static str, &'static str)] {
                let mut v: Vec<(&'static str, &'static str)> = vec![("rate", "2.00"), ("depth", "70")];
                match v.iter_mut().find(|p| p.0 == *id) {
                    Some(slot) => slot.1 = val,
                    None => v.push((id, val)),
                }
                Box::leak(v.into_boxed_slice())
            };
            let (a, b) = (steps(mk(from)), steps(mk(to)));
            let mut dsp = AutoPan::new(RATE);
            dsp.reset();
            let mut out = input.clone();
            let mut at = 0usize;
            while at < frames {
                let to = (at + 128).min(frames);
                let st = if at < 36_000 { &a } else { &b };
                let params = ParamView { steps: st, defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            let click = max_step(&Stereo { l: out.l[36_000..39_600].to_vec(), r: out.r[36_000..39_600].to_vec() });
            assert!(click <= natural * 1.8 + 0.02, "{id} {from}->{to} clicked: jump {click:.4} vs natural {natural:.4}");
        }
        // Moving the custom curve while the sound plays is one smooth pan move.
        let mut dsp = AutoPan::new(RATE);
        dsp.reset();
        let mut out = input.clone();
        let b = encode(&[1.0, 1.0, 1.0, 1.0, -1.0, -1.0, -1.0, -1.0]);
        let st = steps(&[("rate", "1.00"), ("depth", "100")]);
        let mut at = 0usize;
        while at < frames {
            if at == 36_000 { dsp.load(&b); }
            let to = (at + 128).min(frames);
            let params = ParamView { steps: &st, defs: &PARAMS };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
            dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
            at = to;
        }
        let click = max_step(&Stereo { l: out.l[36_000..39_600].to_vec(), r: out.r[36_000..39_600].to_vec() });
        assert!(click <= natural * 1.8 + 0.03, "changing the curve clicked: {click:.4} vs natural {natural:.4}");
    }

    #[test]
    fn presets_are_musical_and_distinct_on_a_song() {
        let song = song(RATE, 96_000);
        let mut outputs = Vec::new();
        for (name, changes) in PRESETS {
            let leaked: &'static [(&str, &str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let out = play(leaked, &song);
            assert!(out.l.iter().chain(&out.r).all(|x| x.is_finite()));
            assert!(out.peak() < 1.2, "{name}: peak {} on a -6 dBFS song", out.peak());
            outputs.push((name, out));
        }
        for i in 0..outputs.len() {
            for j in i + 1..outputs.len() {
                let d = null_db(&outputs[i].1.l, &outputs[j].1.l).max(null_db(&outputs[i].1.r, &outputs[j].1.r));
                assert!(d > -30.0, "{} and {} sound too alike ({d:.1} dB)", outputs[i].0, outputs[j].0);
            }
        }
    }
}
