// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Vibrato: a pure pitch vibrato, 100 % wet, with analog drift, tempo sync, a ramp envelope and quadrature stereo.
//!
//! The pitch is modulated directly, in cents: the playback ratio of a fractional delay line is
//! `r(t) = 2^(cents(t)/1200)`, normalised so its mean over a cycle is one, and the delay is integrated from
//! `d'(t) = 1 - r(t)`. That gives an exact symmetric deviation in cents instead of the approximate sinusoid of a
//! sinusoidally modulated delay. The ideas follow U. Zölzer (ed.), "DAFX: Digital Audio Effects", Wiley, 2nd edition,
//! 2011, chapter 5 (modulated delay lines and vibrato), and the analog-drift and stereo-quadrature practice of
//! studio chorus/vibrato units; the delay line itself is `aq_dsp::delay::DelayLine` with cubic interpolation.
//!
//! The picture shows the real applied pitch deviation in cents for the left and right sides, the slow drift wave, and
//! handles for depth and rate. The ball sits where the modulation really is now.

use std::f64::consts::{LN_2, TAU};

use aq_dsp::delay::DelayLine;
use aq_suite::core::{AqEffect, ParamView, ProcessCtx, readout};
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::TEXT_AXIS;
use aq_ui::control::{percent, time};
use aq_ui::lemon_small_fx::view::{Hit, Target};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqMouse, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Font, Rect};

const P_MODE: usize = 1;
const P_RATE: usize = 2;
const P_DEPTH: usize = 3;
const P_DRIFT: usize = 4;
const P_RAMP: usize = 5;
const P_STEREO: usize = 6;

pub const PARAMS: [Param; 7] = [
    power("bypass"),
    aq_ui::control::names("mode", "Sync", &["Free", "1/4", "1/8", "1/8D", "1/8T", "1/16"], 0),
    // 0.5–12 Hz in 0.1 Hz steps, two significant digits: every step has a distinct, lossless readout ("5.0 Hz").
    Param { id: "rate", name: "Rate", scale: aq_ui::Scale::Even { min: 0.5, max: 12.0, steps: 115, digits: 1, unit: " Hz", low: "" }, start: 45 },
    Param { id: "depth", name: "Depth", scale: aq_ui::Scale::Even { min: 0.0, max: 80.0, steps: 80, digits: 0, unit: " ct", low: "" }, start: 25 },
    percent("drift", "Drift", 0, 100, 20),
    time("ramp", "Ramp", 1.0, 2_000.0, 436).low("Off"),
    aq_ui::control::names("stereo", "Stereo", &["Mono", "90°"], 1),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("PITCH AND DRIFT")
    .with_columns(8)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Vibrato",
    short: "Vibrato",
    about: "Pure pitch vibrato with analog drift, tempo sync, ramp envelope and quadrature stereo phase",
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
    ("Gentle Vibrato", &[("rate", "5.0"), ("depth", "18"), ("drift", "25"), ("ramp", "180 ms"), ("stereo", "90°")]),
    ("Classic Singer", &[("rate", "5.5"), ("depth", "30"), ("drift", "15"), ("ramp", "220 ms"), ("stereo", "90°")]),
    ("Slow Ballad", &[("rate", "4.5"), ("depth", "45"), ("drift", "20"), ("ramp", "300 ms"), ("stereo", "90°")]),
    ("Fast Shake", &[("rate", "6.5"), ("depth", "25"), ("drift", "10"), ("ramp", "100 ms"), ("stereo", "90°")]),
    ("Deep Opera", &[("rate", "5.0"), ("depth", "65"), ("drift", "20"), ("ramp", "350 ms"), ("stereo", "90°")]),
    ("Monophonic", &[("rate", "5.2"), ("depth", "35"), ("drift", "15"), ("ramp", "200 ms"), ("stereo", "Mono")]),
    ("Wide Drift", &[("rate", "4.0"), ("depth", "40"), ("drift", "75"), ("ramp", "250 ms"), ("stereo", "90°")]),
    ("Tape Waver", &[("rate", "2.0"), ("depth", "55"), ("drift", "85"), ("ramp", "500 ms"), ("stereo", "Mono")]),
    ("Quarter Note", &[("mode", "1/4"), ("depth", "30"), ("drift", "15"), ("ramp", "150 ms"), ("stereo", "90°")]),
    ("Eighth Note", &[("mode", "1/8"), ("depth", "22"), ("drift", "20"), ("ramp", "120 ms"), ("stereo", "90°")]),
    ("Dotted Eighth", &[("mode", "1/8D"), ("depth", "35"), ("drift", "25"), ("ramp", "200 ms"), ("stereo", "90°")]),
    ("Triplet Shimmer", &[("mode", "1/8T"), ("depth", "18"), ("drift", "30"), ("ramp", "80 ms"), ("stereo", "90°")]),
    ("Sixteenth Tremble", &[("mode", "1/16"), ("depth", "12"), ("drift", "15"), ("ramp", "60 ms"), ("stereo", "90°")]),
    ("Instant Pop", &[("rate", "6.0"), ("depth", "28"), ("drift", "0"), ("ramp", "Off"), ("stereo", "90°")]),
    ("Analog Ensemble", &[("rate", "5.8"), ("depth", "38"), ("drift", "65"), ("ramp", "280 ms"), ("stereo", "90°")]),
];

// ------------------------------------------------------------------------------------------------------- the window

const FULL_SCALE_CT: f32 = 80.0;

#[derive(Clone, Copy)]
struct Geo {
    chart: Rect,
    cy: f32,
    amp: f32,
    depth_handle: (f32, f32),
    rate_track: Rect,
    rate_x: f32,
}

fn geo(r: Rect, depth: f32, rate: f32) -> Geo {
    let chart = Rect::new(r.x + 46.0, r.y + 10.0, (r.w - 46.0 - 10.0).max(160.0), (r.h - 10.0 - 34.0).max(40.0));
    let cy = chart.cy();
    let amp = (chart.h * 0.5 - 3.0).max(8.0);
    let hx = chart.x + 15.0;
    let hy = cy - depth.clamp(0.0, FULL_SCALE_CT) / FULL_SCALE_CT * amp;
    let track = Rect::new(chart.x, r.bottom() - 12.0, chart.w.max(20.0), 1.0);
    let frac = ((rate.max(0.5) / 0.5).ln() / (12.0f32 / 0.5).ln()).clamp(0.0, 1.0);
    Geo { chart, cy, amp, depth_handle: (hx, hy), rate_track: track, rate_x: track.x + frac * track.w }
}

fn rate_step(hz: f32) -> i32 {
    ((hz.clamp(0.5, 12.0) - 0.5) / 0.1).round() as i32
}

const H_NONE: i32 = -1;
const H_DEPTH: i32 = 1;
const H_RATE: i32 = 2;

fn act(a: &mut AqAct) {
    let r = a.plot;
    let depth = a.model.plain("depth").round() as f32;
    let rate = a.model.plain("rate").round() as f32 * 0.1 + 0.5;
    let free = a.model.plain("mode").round() as i32 == 0;
    let g = geo(r, depth, rate);
    let (x, y) = (a.x, a.y);
    let near = |p: (f32, f32), by: f32| (p.0 - x).hypot(p.1 - y) <= by;
    let on_track = Rect::new(g.rate_track.x - 8.0, g.rate_track.y - 12.0, g.rate_track.w + 16.0, 24.0).contains(x, y);
    match a.mouse {
        AqMouse::Press { double } => {
            *a.hand = [H_NONE; 4];
            if near(g.depth_handle, 13.0) {
                if double {
                    a.set.push((PARAMS[P_DEPTH].id, PARAMS[P_DEPTH].start));
                } else {
                    *a.hand = [H_DEPTH, 0, 0, 0];
                }
            } else if free && (near((g.rate_x, g.rate_track.y), 13.0) || on_track) {
                if double {
                    a.set.push((PARAMS[P_RATE].id, PARAMS[P_RATE].start));
                } else {
                    *a.hand = [H_RATE, 0, 0, 0];
                    let f = ((x - g.chart.x) / g.chart.w).clamp(0.0, 1.0);
                    let hz = 0.5 * (12.0f32 / 0.5).powf(f);
                    a.set.push((PARAMS[P_RATE].id, rate_step(hz)));
                }
            }
        }
        AqMouse::Drag => match a.hand[0] {
            H_DEPTH => {
                let cents = ((g.cy - y) / g.amp * FULL_SCALE_CT).clamp(0.0, 80.0);
                a.set.push((PARAMS[P_DEPTH].id, cents.round() as i32));
            }
            H_RATE if free => {
                let f = ((x - g.chart.x) / g.chart.w).clamp(0.0, 1.0);
                let hz = 0.5 * (12.0f32 / 0.5).powf(f);
                a.set.push((PARAMS[P_RATE].id, rate_step(hz)));
            }
            _ => {}
        },
        AqMouse::Wheel(notches) => {
            if on_track && free {
                let cur = a.model.plain("rate").round() as i32;
                a.set.push((PARAMS[P_RATE].id, (cur as f32 + notches).round() as i32));
            } else if Rect::new(g.chart.x - 6.0, g.chart.y - 6.0, g.chart.w + 12.0, g.chart.h + 12.0).contains(x, y) {
                let cur = a.model.plain("depth").round() as i32;
                a.set.push((PARAMS[P_DEPTH].id, (cur as f32 + notches).round() as i32));
            }
        }
        AqMouse::Release | AqMouse::Menu => {}
    }
}

/// The modelled waves shown before any audio has arrived: 2.5 cycles of the commanded deviation.
fn model_wave(depth: f32, phase_off: f32, drift: f32, which: usize) -> [f32; 128] {
    std::array::from_fn(|i| {
        let t = i as f32 / 128.0 * 2.5;
        let c = depth * (TAU as f32 * (t + if which == 1 { phase_off } else { 0.0 })).sin();
        let d = 6.0 * drift * (0.55 * (TAU as f32 * 0.13 * t + 0.4).sin() + 0.30 * (TAU as f32 * 0.31 * t + 1.7).sin() + 0.15 * (TAU as f32 * 0.71 * t + 2.6).sin());
        c + d
    })
}

fn draw(p: &mut AqPaint) {
    let r = p.plot;
    let depth = p.value("depth");
    let drift = p.value("drift") / 100.0;
    let rate = p.value("rate");
    let mode = p.plain("mode").round() as i32;
    let off = match p.plain("stereo").round() as i32 { 0 => 0.0, _ => 0.25 };
    let g = geo(r, depth, rate);
    let (accent, second, white) = (p.ink(p.accent), p.ink(p.secondary), p.ink(Color::rgb(0xffffff)));
    let chart = g.chart;
    p.c.fill_rrect(Rect::new(chart.x, chart.y, chart.w, chart.h), 6.0, Color::rgb(0x0a0c10).with_alpha(170));
    // Fixed vertical scale in cents: +80 at the top, -80 at the bottom.
    p.c.text_right(Font::new(9), chart.x - 6.0, chart.y - 1.0, TEXT_AXIS, "+80 ct");
    p.c.text_right(Font::new(9), chart.x - 6.0, chart.bottom() - 10.0, TEXT_AXIS, "-80 ct");
    p.c.line(chart.x, g.cy, chart.right(), g.cy, 1.0, white.with_alpha(28));
    p.c.line(chart.x, chart.y, chart.right(), chart.y, 1.0, white.with_alpha(12));
    p.c.line(chart.x, chart.bottom(), chart.right(), chart.bottom(), 1.0, white.with_alpha(12));
    // Which line is which.
    let legend_r = if off == 0.0 { "R 0°".to_string() } else { "R +90°".to_string() };
    let rw = p.c.text_width(Font::new(9).bold(), &legend_r);
    p.c.text_right(Font::new(9).bold(), chart.right(), r.y - 1.0, second, &legend_r);
    p.c.text_right(Font::new(9).bold(), chart.right() - rw - 10.0, r.y - 1.0, accent, "L");
    // Model guides at the current depth (what the handles set).
    for sign in [-1.0f32, 1.0] {
        let y = g.cy - sign * depth / FULL_SCALE_CT * g.amp;
        p.c.line(chart.x, y, chart.right(), y, 1.0, white.with_alpha(if depth > 0.5 { 22 } else { 0 }));
    }
    // The real applied deviation history from the DSP, or the model until audio has arrived.
    let live_l = p.telemetry.curve(0);
    let live_r = p.telemetry.curve(1);
    let first_l = live_l.iter().position(|v| v.is_finite());
    let first_r = live_r.iter().position(|v| v.is_finite());
    let (wl, wr): ([f32; 128], [f32; 128]) = if first_l.is_some() && first_r.is_some() {
        (live_l, live_r)
    } else {
        (model_wave(depth, off, drift, 0), model_wave(depth, off, drift, 1))
    };
    let start = first_l.unwrap_or(0).min(first_r.unwrap_or(0));
    let y_of = |cents: f32| g.cy - (cents / FULL_SCALE_CT).clamp(-1.08, 1.08) * g.amp;
    let pts = |wave: &[f32; 128]| -> Vec<(f32, f32)> {
        (start..128).map(|i| (chart.x + chart.w * i as f32 / 127.0, y_of(wave[i]))).collect()
    };
    let (pl, pr) = (pts(&wl), pts(&wr));
    if pl.len() > 1 {
        p.c.polyline(&pr, 3.6, second.with_alpha(if p.bypassed { 8 } else { 22 }));
        p.c.polyline(&pr, 1.5, second.with_alpha(if p.bypassed { 120 } else { 220 }));
        p.c.polyline(&pl, 4.6, accent.with_alpha(if p.bypassed { 8 } else { 24 }));
        p.c.polyline(&pl, 2.0, accent);
        // Live dots at the newest sample.
        for (wave, tone) in [(&wl, accent), (&wr, second)] {
            if wave[127].is_finite() {
                let x = chart.x + chart.w;
                let y = y_of(wave[127]);
                p.c.fill_circle(x - 2.0, y, 6.0, tone.with_alpha(50));
                p.c.fill_circle(x - 2.0, y, 3.4, tone);
                p.c.fill_circle(x - 2.0, y, 1.4, white);
            }
        }
    }
    // Depth handle on the +depth guide, at the left of the chart.
    let depth_hot = p.hand.is_some_and(|h| h[0] == H_DEPTH) || (p.hand.is_none() && p.mouse.is_some_and(|m| (m.0 - g.depth_handle.0).hypot(m.1 - g.depth_handle.1) <= 13.0));
    let hx = g.depth_handle.0;
    let hy = g.depth_handle.1;
    p.c.line(hx, g.cy, hx, hy, 1.2, accent.with_alpha(150));
    if depth_hot {
        p.c.fill_circle(hx, hy, 11.0, accent.with_alpha(55));
    }
    p.c.fill_circle(hx, hy, 6.0, accent);
    p.c.fill_circle(hx, hy, 2.6, Color::rgb(0x0b0d11));
    // Rate handle on the bottom rail.
    let ty = g.rate_track.y;
    let free = mode == 0;
    p.c.line(g.rate_track.x, ty, g.rate_track.right(), ty, 2.0, white.with_alpha(36));
    p.c.line(g.rate_track.x, ty, g.rate_x, ty, 2.4, if free { accent.with_alpha(200) } else { white.with_alpha(40) });
    let rate_hot = p.hand.is_some_and(|h| h[0] == H_RATE) || (p.hand.is_none() && p.mouse.is_some_and(|m| (m.0 - g.rate_x).hypot(m.1 - ty) <= 13.0));
    if rate_hot && free {
        p.c.fill_circle(g.rate_x, ty, 11.0, accent.with_alpha(55));
    }
    p.c.fill_circle(g.rate_x, ty, 5.8, if free { accent } else { white.with_alpha(90) });
    p.c.fill_circle(g.rate_x, ty, 2.4, Color::rgb(0x0b0d11));
    // Right-click parameter access on the handles.
    p.params.push(Hit { r: Rect::new(hx - 10.0, hy - 10.0, 20.0, 20.0), t: Target::Knob(PARAMS[P_DEPTH].id.to_string()) });
    p.params.push(Hit { r: Rect::new(g.rate_x - 10.0, ty - 10.0, 20.0, 20.0), t: Target::Knob(PARAMS[P_RATE].id.to_string()) });
}

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;
/// The centre delay of the modulation. 20 ms is a whole number of samples at every standard rate.
const BASE_MS: f32 = 20.0;
const MAX_DELAY_MS: f32 = 60.0;
const HIST: usize = 128;
/// Beats per cycle for each sync choice (`Free` = 0).
const BEATS: [f64; 6] = [0.0, 1.0, 0.5, 0.75, 1.0 / 3.0, 0.25];
/// The largest slow drift, in cents, at Drift = 100 %.
const DRIFT_CT: f64 = 6.0;

/// Modified Bessel function I0, for the mean of `2^(a sin)` over a cycle (series to x^6, ample for x < 0.05).
fn i0(x: f64) -> f64 {
    let x2 = x * x;
    1.0 + x2 / 4.0 + x2 * x2 / 64.0 + x2 * x2 * x2 / 2304.0
}

fn drift_at(t: f64) -> f64 {
    0.55 * (TAU * 0.13 * t + 0.4).sin() + 0.30 * (TAU * 0.31 * t + 1.7).sin() + 0.15 * (TAU * 0.71 * t + 2.6).sin()
}

pub struct Vibrato {
    rate: f32,
    lines: [DelayLine; 2],
    delay: [f64; 2],
    phase: f64,
    last_phase: f64,
    env: f32,
    time: f64,
    rate_now: f32,
    depth_now: f32,
    drift_now: f32,
    ramp_ms: f32,
    phase_off: f64,
    fresh: bool,
    since: usize,
    hist_l: [f32; HIST],
    hist_r: [f32; HIST],
    hist_count: usize,
    last_cents: [f32; 2],
}

impl Vibrato {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = |tau: f32| if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (tau * self.rate)).exp() };
        let ramp = if p.i(P_RAMP) == 0 { 0.0 } else { p.f(P_RAMP) };
        self.rate_now += (p.f(P_RATE) - self.rate_now) * glide(0.03);
        self.depth_now += (p.f(P_DEPTH) - self.depth_now) * glide(0.02);
        self.drift_now += (p.f(P_DRIFT) / 100.0 - self.drift_now) * glide(0.05);
        self.ramp_ms += (ramp - self.ramp_ms) * glide(0.02);
        self.phase_off = match p.i(P_STEREO) { 0 => 0.0, _ => 0.25 };
        self.fresh = false;
    }
}

impl AqEffect for Vibrato {
    fn new(rate: f32) -> Self {
        let base = f64::from(BASE_MS * 0.001 * rate);
        Vibrato {
            rate,
            lines: [DelayLine::from_ms(rate, MAX_DELAY_MS), DelayLine::from_ms(rate, MAX_DELAY_MS)],
            delay: [base, base],
            phase: 0.0,
            last_phase: 0.0,
            env: 0.0,
            time: 0.0,
            rate_now: 5.0,
            depth_now: 25.0,
            drift_now: 0.2,
            ramp_ms: 250.0,
            phase_off: 0.25,
            fresh: true,
            since: 0,
            hist_l: [f32::NAN; HIST],
            hist_r: [f32::NAN; HIST],
            hist_count: 0,
            last_cents: [0.0; 2],
        }
    }

    fn reset(&mut self) {
        self.lines.iter_mut().for_each(DelayLine::reset);
        let base = f64::from(BASE_MS * 0.001 * self.rate);
        self.delay = [base, base];
        self.phase = 0.0;
        self.last_phase = 0.0;
        self.env = 0.0;
        self.time = 0.0;
        self.fresh = true;
        self.since = 0;
        self.hist_l = [f32::NAN; HIST];
        self.hist_r = [f32::NAN; HIST];
        self.hist_count = 0;
        self.last_cents = [0.0; 2];
    }

    fn latency(&self) -> u32 { (BASE_MS * 0.001 * self.rate).round() as u32 }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        let mode = p.i(P_MODE).clamp(0, 5) as usize;
        let synced = mode != 0;
        let beats_per_cycle = BEATS[mode];
        let tempo = cx.tempo.clamp(20.0, 999.0);
        let tempo_bpm = f64::from(tempo);
        let use_beats = synced && cx.beats.is_some();
        let beats_start = cx.beats.unwrap_or(0.0);
        let beat_step = tempo_bpm / 60.0 / f64::from(self.rate);
        let hz_now = if synced { tempo_bpm / 60.0 / beats_per_cycle } else { f64::from(self.rate_now.max(0.05)) };
        let step = hz_now / f64::from(self.rate);
        let stride = ((f64::from(self.rate) / (hz_now.max(0.05) * 50.0)).round() as usize).clamp(1, 8192);
        let max_delay = f64::from(self.lines[0].max_delay() as f32 - 2.0);
        let release = 1.0 / (0.020 * self.rate);
        let mut last_phase = self.last_phase;
        let mut cents_now = self.last_cents;
        for i in 0..n {
            if self.since % STRIDE == 0 {
                self.follow(&p);
            }
            self.since = self.since.wrapping_add(1);
            let phase = if use_beats {
                ((beats_start + i as f64 * beat_step) / beats_per_cycle).rem_euclid(1.0)
            } else {
                (self.phase + i as f64 * step).rem_euclid(1.0)
            };
            last_phase = phase;
            let (xl, xr) = (left[i], right[i]);
            // Presence ramp: the vibrato is eased in while the sound is there and eases out in the pauses.
            let loud = xl.abs().max(xr.abs());
            if loud > 1e-5 {
                if self.ramp_ms > 0.5 {
                    self.env = (self.env + 1.0 / (self.ramp_ms * 0.001 * self.rate)).min(1.0);
                } else {
                    self.env = 1.0;
                }
            } else {
                self.env = (self.env - release).max(0.0);
            }
            let depth_eff = f64::from(self.depth_now * self.env);
            let norm = i0(depth_eff / 1200.0 * LN_2);
            let drift_cents = if self.drift_now > 1e-4 { DRIFT_CT * f64::from(self.drift_now) * drift_at(self.time) } else { 0.0 };
            self.time += 1.0 / f64::from(self.rate);
            let mut out = [0.0f32; 2];
            for c in 0..2 {
                let off = if c == 1 { self.phase_off } else { 0.0 };
                let lfo = (TAU * (phase + off)).sin();
                let cents = depth_eff * lfo + drift_cents;
                cents_now[c] = cents as f32;
                let ratio = 2f64.powf(cents / 1200.0) / norm;
                self.delay[c] += 1.0 - ratio;
                self.delay[c] = self.delay[c].clamp(1.5, max_delay);
                self.lines[c].write(if c == 0 { xl } else { xr });
                out[c] = self.lines[c].read_cubic(self.delay[c] as f32);
            }
            left[i] = if out[0].is_finite() { out[0] } else { 0.0 };
            right[i] = if out[1].is_finite() { out[1] } else { 0.0 };
            self.hist_count += 1;
            if self.hist_count >= stride {
                self.hist_count = 0;
                self.hist_l.copy_within(1.., 0);
                self.hist_r.copy_within(1.., 0);
                self.hist_l[HIST - 1] = cents_now[0];
                self.hist_r[HIST - 1] = cents_now[1];
            }
        }
        if use_beats {
            self.phase = last_phase;
        } else {
            self.phase = (self.phase + n as f64 * step).rem_euclid(1.0);
            self.last_phase = self.phase;
        }
        self.last_cents = cents_now;
        cx.telemetry.curve(0, &self.hist_l);
        cx.telemetry.curve(1, &self.hist_r);
        cx.telemetry.readout(readout::EXTRA_1, cents_now[0]);
        cx.telemetry.readout(readout::EXTRA_2, cents_now[1]);
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-vibrato";
    const VST3_ID: [u8; 16] = [0x79, 0x1d, 0xbe, 0x9e, 0x4e, 0x97, 0x0a, 0x5a, 0xb1, 0x15, 0xf5, 0x2c, 0xb5, 0xb2, 0xd9, 0x94];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::PitchShifter,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::PitchShift,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Modulation,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = Vibrato;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{max_step, null_db, sine, song, Stereo};
    use aq_suite::bench::{run_effect, run_effect_events};
    use aq_suite::core::NoTelemetry;
    use aq_suite::gate1::{FxProfile, audit_effect};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;
    const CARRIER: f32 = 300.0;

    fn steps(settings: &[(&'static str, &'static str)]) -> Vec<i32> {
        let owned: Vec<(&'static str, &'static str)> = settings.to_vec();
        let leaked: &'static [(&'static str, &'static str)] = Box::leak(owned.into_boxed_slice());
        resolve_params(&PARAMS, Box::leak(Box::new([("Test", leaked)]))).remove(0).steps
    }

    fn play(settings: &[(&'static str, &'static str)], input: &Stereo) -> Stereo {
        run_effect::<Vibrato>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    fn tone(frames: usize, amp: f32) -> Stereo {
        Stereo::from_mono(sine(f64::from(CARRIER), amp, frames, RATE))
    }

    /// Instantaneous pitch in cents, cycle by cycle, from the rising zero crossings of a sine.
    fn cents_curve(out: &[f32], rate: f32, carrier: f32) -> Vec<(f32, f32)> {
        let mut times = Vec::with_capacity(out.len() / 100);
        for i in 1..out.len() {
            let (a, b) = (out[i - 1], out[i]);
            if a <= 0.0 && b > 0.0 {
                let t = i as f64 - 1.0 + f64::from(-a) / f64::from(b - a);
                times.push(t);
            }
        }
        times.windows(2).map(|w| {
            let dt = (w[1] - w[0]) as f32;
            let hz = rate / dt;
            (((w[0] + w[1]) * 0.5 / f64::from(rate)) as f32, 1200.0 * (hz / carrier).log2())
        }).collect()
    }

    #[test]
    fn gate1_vibrato() {
        let profile = FxProfile { tail_s: 0.3, max_peak: 2.0, latency_48k: 960, wavers: true, click_limit: 1.5, presets: (12, 20), ..FxProfile::BASE };
        audit_effect::<Vibrato>("AQ Vibrato", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn depth_is_exact_cents() {
        for depth in [20.0f32, 40.0, 60.0, 80.0] {
            let text: &'static str = Box::leak(format!("{depth:.0}").into_boxed_str());
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("rate", "4.0"), ("depth", text), ("drift", "0"), ("ramp", "Off"), ("stereo", "Mono")]));
            let out = play(settings, &tone(96_000, 0.35));
            let cents: Vec<f32> = cents_curve(&out.l, RATE, CARRIER).into_iter().filter(|(t, _)| *t > 0.3 && *t < 1.8).map(|(_, c)| c).collect();
            let (mut lo, mut hi) = (f32::MAX, f32::MIN);
            for c in &cents { lo = lo.min(*c); hi = hi.max(*c); }
            assert!((hi - depth).abs() < 2.0, "depth {depth} ct: top +{hi:.2} ct");
            assert!((lo + depth).abs() < 2.0, "depth {depth} ct: bottom {lo:.2} ct");
        }
        // Zero depth is the untouched sound, only delayed by the declared latency.
        let out = play(&[("depth", "0"), ("drift", "0"), ("ramp", "Off"), ("stereo", "Mono")], &tone(24_000, 0.4));
        let base = (BASE_MS * 0.001 * RATE) as usize;
        let d = null_db(&out.l[base + 16..], &tone(24_000, 0.4).l[16..24_000 - base]);
        assert!(d < -100.0, "depth 0 must be only the delay: {d:.1} dB");
    }

    #[test]
    fn latency_is_what_it_declares_and_is_exact_at_depth_zero() {
        for rate in [44_100.0f32, 48_000.0, 96_000.0] {
            let base = (BASE_MS * 0.001 * rate).round() as usize;
            let mut dsp = Vibrato::new(rate);
            dsp.reset();
            assert_eq!(dsp.latency() as usize, base, "declared latency at {rate}");
            let frames = 4_000usize;
            let input = Stereo { l: aq_suite::audit::impulse(frames, 100, 0.9), r: aq_suite::audit::impulse(frames, 100, 0.9) };
            let st = steps(&[("depth", "0"), ("drift", "0"), ("ramp", "Off"), ("stereo", "Mono")]);
            let out = run_effect::<Vibrato>(rate, &PARAMS, &st, &input, 64, None);
            let top = (0..out.l.len()).max_by(|a, b| out.l[*a].abs().total_cmp(&out.l[*b].abs())).unwrap();
            assert_eq!(top, 100 + base, "impulse at {rate}: peak {top}, want {}", 100 + base);
            // At the default depth the impulse comes out within the modulation excursion around the centre.
            let def = steps(&[("drift", "0"), ("ramp", "Off")]);
            let out = run_effect::<Vibrato>(rate, &PARAMS, &def, &input, 64, None);
            let top = (0..out.l.len()).max_by(|a, b| out.l[*a].abs().total_cmp(&out.l[*b].abs())).unwrap();
            let amp = (2f64.powf(25.0 / 1200.0) - 1.0) / (TAU * 5.0) * f64::from(rate);
            assert!((top as f64 - (100 + base) as f64).abs() <= amp + 3.0, "default impulse at {top}, centre {}", 100 + base);
        }
    }

    fn measured_rate(out: &[f32], rate: f32, from: f32, to: f32) -> f32 {
        let cents = cents_curve(out, rate, CARRIER);
        let mut marks: Vec<f32> = Vec::new();
        for w in cents.windows(2) {
            let ((t0, a), (t1, b)) = (w[0], w[1]);
            if (a < 0.0 && b >= 0.0) || (a > 0.0 && b <= 0.0) {
                let t = t0 + (t1 - t0) * (-a) / (b - a);
                if t >= from && t <= to { marks.push(t); }
            }
        }
        assert!(marks.len() >= 3, "too few zero crossings to measure the rate: {marks:?}");
        (marks.len() - 1) as f32 / (2.0 * (marks[marks.len() - 1] - marks[0]))
    }

    #[test]
    fn rate_runs_in_hz_and_tempo_sync_follows_the_song() {
        for (rate, want) in [("1.5", 1.5f32), ("4.0", 4.0), ("8.0", 8.0)] {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("rate", rate), ("depth", "40"), ("drift", "0"), ("ramp", "Off"), ("stereo", "Mono")]));
            let out = play(settings, &tone(2 * 48_000 + 24_000, 0.35));
            let got = measured_rate(&out.l, RATE, 0.25, 2.2);
            assert!((got - want).abs() < 0.12, "free rate {rate} Hz measured {got:.2} Hz");
        }
        // Tempo sync: at 120 BPM a quarter note is 0.5 s (2 Hz), an eighth 4 Hz, a sixteenth 8 Hz.
        let sync = |mode: &'static str| -> f32 {
            let st = steps(&[("mode", mode), ("depth", "40"), ("drift", "0"), ("ramp", "Off"), ("stereo", "Mono")]);
            let frames = 3 * 48_000;
            let input = Stereo::from_mono(sine(f64::from(CARRIER), 0.35, frames, RATE));
            let mut dsp = Vibrato::new(RATE);
            dsp.reset();
            let mut out = input.clone();
            let mut at = 0usize;
            while at < frames {
                let to = (at + 128).min(frames);
                let params = ParamView { steps: &st, defs: &PARAMS };
                let beats = Some(at as f64 * 2.0 / f64::from(RATE)); // 120 BPM = 2 beats per second
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            measured_rate(&out.l, RATE, 0.3, 2.8)
        };
        for (mode, want) in [("1/4", 2.0f32), ("1/8", 4.0), ("1/16", 8.0)] {
            let got = sync(mode);
            assert!((got - want).abs() < 0.12, "sync {mode} at 120 BPM measured {got:.2} Hz, want {want} Hz");
        }
    }

    #[test]
    fn stereo_phase_is_quadrature_or_mono_or_opposite() {
        let phase_difference = |mode: &'static str| -> f64 {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("rate", "4.0"), ("depth", "60"), ("drift", "0"), ("ramp", "Off"), ("stereo", mode)]));
            let out = play(settings, &tone(120_000, 0.35));
            let cl = cents_curve(&out.l, RATE, CARRIER);
            let cr = cents_curve(&out.r, RATE, CARRIER);
            let f = 4.0f64;
            let fit = |v: &[(f32, f32)]| -> f64 {
                let (mut re, mut im) = (0.0f64, 0.0f64);
                for (t, c) in v {
                    if *t < 0.4 || *t > 2.3 { continue; }
                    let ph = TAU * f * f64::from(*t);
                    re += f64::from(*c) * ph.cos();
                    im -= f64::from(*c) * ph.sin();
                }
                im.atan2(re)
            };
            let mut d = fit(&cr) - fit(&cl);
            while d > std::f64::consts::PI { d -= TAU; }
            while d < -std::f64::consts::PI { d += TAU; }
            d
        };
        let wrap = |d: f64, want: f64| -> f64 { let mut x = d - want; while x > std::f64::consts::PI { x -= TAU; } while x < -std::f64::consts::PI { x += TAU; } x.abs() };
        for (mode, want) in [("Mono", 0.0), ("90°", std::f64::consts::FRAC_PI_2)] {
            let d = phase_difference(mode);
            assert!(wrap(d, want) < 0.22, "stereo {mode}: measured phase difference {:.1}°, want {:.0}°", d.to_degrees(), want.to_degrees());
        }
    }

    #[test]
    fn ramp_eases_the_vibrato_in() {
        let settings: &'static [(&str, &str)] = &[("rate", "4.0"), ("depth", "60"), ("drift", "0"), ("ramp", "500 ms"), ("stereo", "Mono")];
        let out = play(settings, &tone(96_000, 0.35));
        let cents = cents_curve(&out.l, RATE, CARRIER);
        let peak = |from: f32, to: f32| -> f32 { cents.iter().filter(|(t, _)| *t >= from && *t <= to).fold(0f32, |m, (_, c)| m.max(c.abs())) };
        let early = peak(0.06, 0.18);
        let late = peak(0.80, 1.80);
        assert!(early < 26.0, "during the 500 ms ramp the first 0.18 s stay under half: {early:.1} ct");
        assert!((late - 60.0).abs() < 2.0, "after the ramp the vibrato reaches the depth: {late:.1} ct");
        // With the ramp off the vibrato is at full depth right away.
        let fast = play(&[("rate", "4.0"), ("depth", "60"), ("drift", "0"), ("ramp", "Off"), ("stereo", "Mono")], &tone(48_000, 0.35));
        let cents = cents_curve(&fast.l, RATE, CARRIER);
        let quick = cents.iter().filter(|(t, _)| *t >= 0.06 && *t <= 0.18).fold(0f32, |m, (_, c)| m.max(c.abs()));
        assert!(quick > 50.0, "with the ramp off the depth is there at once: {quick:.1} ct");
    }

    #[test]
    fn drift_wanders_slowly_and_is_silent_at_zero() {
        let measure = |drift: &'static str, depth: &'static str| -> Vec<(f32, f32)> {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("rate", "4.0"), ("depth", depth), ("drift", drift), ("ramp", "Off"), ("stereo", "Mono")]));
            let out = play(settings, &tone(8 * 48_000, 0.35));
            cents_curve(&out.l, RATE, CARRIER).into_iter().filter(|(t, _)| *t > 0.2 && *t < 7.7).collect()
        };
        let still = measure("0", "0");
        let top = still.iter().fold(0f32, |m, (_, c)| m.max(c.abs()));
        assert!(top < 0.15, "with no drift and no depth the pitch is steady: {top:.3} ct");
        let drifting = measure("100", "0");
        let window = |v: &[(f32, f32)], from: f32, to: f32| -> f32 {
            let s: Vec<f32> = v.iter().filter(|(t, _)| *t >= from && *t < to).map(|(_, c)| *c).collect();
            s.iter().sum::<f32>() / s.len().max(1) as f32
        };
        let means: Vec<f32> = (0..14).map(|k| window(&drifting, 0.4 + k as f32 * 0.45, 0.8 + k as f32 * 0.45)).collect();
        let (lo, hi) = means.iter().fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
        assert!(hi - lo > 1.5 && hi.abs().max(lo.abs()) < 8.0, "drift at 100% wanders slowly: {lo:.2} .. {hi:.2} ct");
        let max_jump = means.windows(2).fold(0f32, |m, w| m.max((w[1] - w[0]).abs()));
        assert!(max_jump < 3.5, "drift is slow, not a wobble: largest half-second jump {max_jump:.2} ct");
    }

    #[test]
    fn silence_in_is_silence_and_a_burst_leaves_nothing_behind() {
        let quiet = play(&[], &Stereo::silence(96_000));
        assert!(quiet.peak() == 0.0, "silence in must stay exactly silent: {}", quiet.peak());
        let mut input = tone(96_000, 0.4);
        for v in &mut input.l[9_600..] { *v = 0.0; }
        for v in &mut input.r[9_600..] { *v = 0.0; }
        let out = play(&[("ramp", "Off")], &input);
        let tail = out.l[9_600 + 4_000..].iter().chain(&out.r[9_600 + 4_000..]).fold(0f32, |m, v| m.max(v.abs()));
        assert!(tail < 1e-6, "after the delay line has drained nothing remains: {tail}");
    }

    #[test]
    fn knobs_do_not_click() {
        let frames = 72_000;
        let input = Stereo::from_mono((0..frames).map(|i| {
            let t = i as f32 / RATE;
            0.42 * (std::f32::consts::TAU * 110.0 * t).sin() + 0.18 * (std::f32::consts::TAU * 330.0 * t + 0.7).sin() + 0.08 * (std::f32::consts::TAU * 997.0 * t + 1.3).sin()
        }).collect());
        let steady = play(&[("ramp", "Off")], &input);
        let natural = max_step(&Stereo { l: steady.l[24_000..36_000].to_vec(), r: steady.r[24_000..36_000].to_vec() });
        let moves: &[(&'static str, &'static str, &'static str)] = &[
            ("depth", "2", "78"), ("rate", "1.0", "11.0"), ("drift", "0", "100"), ("ramp", "Off", "1.00 s"), ("stereo", "Mono", "90°"), ("mode", "Free", "1/16"),
        ];
        for (id, from, to) in moves {
            let mk = |val: &'static str| -> &'static [(&'static str, &'static str)] {
                let mut v: Vec<(&'static str, &'static str)> = vec![("ramp", "Off")];
                match v.iter_mut().find(|p| p.0 == *id) {
                    Some(slot) => slot.1 = val,
                    None => v.push((id, val)),
                }
                Box::leak(v.into_boxed_slice())
            };
            let (a, b) = (steps(mk(from)), steps(mk(to)));
            let mut dsp = Vibrato::new(RATE);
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
            assert!(click <= natural * 2.0 + 0.02, "{id} {from}->{to} clicked: jump {click:.4} vs natural {natural:.4}");
        }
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

    #[test]
    fn layout_is_one_full_row_with_a_tall_plot() {
        use aq_ui::{AqBinding, AqPresetBank};
        let binding = AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS));
        let _ = binding.editor.apply_preset(0);
        let mut c = os_ui::Canvas::new(540, 360, 1.0).expect("canvas");
        let _ = binding.editor.render_view(&mut c, &binding.model());
        let f = binding.editor.frame();
        assert!(f.issues.is_empty(), "Vibrato layout issues: {:?}", f.issues);
        assert_eq!(f.widgets.len(), 6, "six controls in the grid");
        assert!(f.widgets.iter().all(|w| w.row == 0), "all controls on one row: {:?}", f.widgets.iter().map(|w| (w.id, w.row)).collect::<Vec<_>>());
        let units = f.widgets.iter().map(|w| w.col + w.span).max().unwrap_or(0);
        assert_eq!(units, 6, "the row must fill the 6-column grid");
        let card = f.cards[0];
        assert!((card.bottom() - 340.0).abs() < 0.6, "control card must end on the bottom margin: {:?}", card);
        let plot = f.plot.expect("plot");
        assert!(plot.h >= 110.0, "the pitch plot must be tall: {plot:?}");
    }

    #[test]
    fn depth_and_rate_handles_drag_as_one_gesture_each() {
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
        let host = std::sync::Arc::new(Host::default());
        let context: std::sync::Arc<dyn aq_suite::nih_plug::prelude::GuiContext> = host.clone();
        let mods = Mods { ctrl: false, shift: false, alt: false };
        let now = |k: usize| PARAMS[k].value(binding.params.v(k));
        let plot = ed.frame().plot.unwrap();
        let g = geo(plot, now(P_DEPTH), now(P_RATE));
        // Drag the depth handle up to 70 cents on the fixed scale.
        let target_y = g.cy - 70.0 / 80.0 * g.amp;
        assert!(ed.down(g.depth_handle.0, g.depth_handle.1, Btn::Left, mods, false, Some(&context)));
        for k in 1..=10 { ed.moved(g.depth_handle.0, g.depth_handle.1 + (target_y - g.depth_handle.1) * k as f32 / 10.0); }
        ed.up(Btn::Left, Some(&context));
        assert!((now(P_DEPTH) - 70.0).abs() < 2.0, "depth handle should set the depth to 70 ct: {}", now(P_DEPTH));
        let heard: Vec<usize> = host.0.iter().map(|n| n.load(std::sync::atomic::Ordering::Relaxed)).collect();
        assert!(heard[0] == 1 && heard[2] == 1 && heard[1] >= 2, "depth drag must be one host gesture: {heard:?}");
        render();
        let g = geo(plot, now(P_DEPTH), now(P_RATE));
        // Drag the rate handle to the right.
        let rate0 = now(P_RATE);
        assert!(ed.down(g.rate_x, g.rate_track.y, Btn::Left, mods, false, Some(&context)));
        for k in 1..=8 { ed.moved(g.rate_x + 6.0 * k as f32, g.rate_track.y); }
        ed.up(Btn::Left, Some(&context));
        assert!(now(P_RATE) > rate0 + 1.0, "rate handle should raise the rate: {rate0} -> {}", now(P_RATE));
        // In sync mode the rate handle does not move the rate.
        let _ = ed.apply_preset(8);
        render();
        let g = geo(plot, now(P_DEPTH), now(P_RATE));
        let rate1 = now(P_RATE);
        assert!(ed.down(g.rate_x, g.rate_track.y, Btn::Left, mods, false, Some(&context)));
        for k in 1..=6 { ed.moved(g.rate_x - 8.0 * k as f32, g.rate_track.y); }
        ed.up(Btn::Left, Some(&context));
        assert_eq!(now(P_RATE), rate1, "a synced vibrato keeps its free rate while the song decides the speed");
    }

    #[test]
    fn the_waves_are_the_real_applied_modulation_and_bypass_dims_them() {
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
        let g = geo(plot, 18.0, 5.0);
        let chart = g.chart;
        let pixels = |c: &os_ui::Canvas, r: Rect| -> Vec<(u8, u8, u8, u8)> {
            let mut v = Vec::new();
            for y in r.y as u32..r.bottom() as u32 { for x in r.x as u32..r.right() as u32 { if let Some(px) = c.pixmap.pixel(x, y) { v.push((px.red(), px.green(), px.blue(), px.alpha())); } } }
            v
        };
        // Run the real DSP with the window's telemetry: the history curves carry the applied cents.
        let st = steps(&[("rate", "5.0"), ("depth", "60"), ("drift", "0"), ("ramp", "Off"), ("stereo", "90°")]);
        let _ = run_effect_events::<Vibrato>(RATE, &PARAMS, &st, &tone(24_000, 0.35), 128, None, &[], binding.telemetry.as_ref());
        let hl = binding.telemetry.curve(0);
        let hr = binding.telemetry.curve(1);
        assert!(hl.iter().filter(|v| v.is_finite()).count() > 60, "left history filled: {}", hl.iter().filter(|v| v.is_finite()).count());
        assert!(hr.iter().filter(|v| v.is_finite()).count() > 60);
        let peak = hl.iter().filter(|v| v.is_finite()).fold(0f32, |m, v| m.max(v.abs()));
        assert!((peak - 60.0).abs() < 2.5, "published pitch deviation reaches the depth: {peak:.1} ct");
        let a = render();
        // A silent signal gives a flat history; the picture must change.
        let flat = [0.0f32; 128];
        binding.telemetry.set_curve(0, &flat);
        binding.telemetry.set_curve(1, &flat);
        let b = render();
        let changed = pixels(&a, chart).iter().zip(&pixels(&b, chart)).filter(|(x, y)| x != y).count();
        assert!(changed > 150, "the waves must come from the real modulation ({changed} pixels changed)");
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
    fn presets_are_musical_and_distinct_on_a_song() {
        let song = song(RATE, 96_000);
        let mut outputs = Vec::new();
        for (name, changes) in PRESETS {
            let leaked: &'static [(&str, &str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let out = play(leaked, &song);
            assert!(out.l.iter().chain(&out.r).all(|x| x.is_finite()));
            assert!(out.peak() < 1.0, "{name}: peak {} on a -6 dBFS song", out.peak());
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
