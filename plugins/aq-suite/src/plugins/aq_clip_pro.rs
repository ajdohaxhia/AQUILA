// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Clip Pro: oversampled clipping from 1× to 16× with soft, hard, cubic and fold curves, a delta monitor and a
//! two-band low/high split.
//!
//! Curves, oversampling and hard/soft clipping: Udo Zölzer (ed.), "DAFX: Digital Audio Effects", 2nd ed., Wiley,
//! 2011, ch. 2 (oversampling) and ch. 5 (nonlinear processing, wave folding). The two-band split is the fourth-order
//! Linkwitz–Riley crossover of S. H. Linkwitz and R. Riley, "Active crossover networks for noncoincident drivers",
//! JAES 24(1), 1976, built on the trapezoidal state-variable filters of A. Simper, "Linear trapezoidal integrated
//! state variable filter", Cytomic, 2011.

use aq_dsp::color::{fold_triangle, OversampleFactor, Oversampler};
use aq_dsp::filter::{Svf, SvfParams};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx};
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::{TEXT, TEXT_AXIS, TEXT_SECONDARY};
use aq_ui::control::{decibels, hertz, names, percent, switch};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqMouse, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Font, Rect};

const P_CURVE: usize = 1;
const P_DRIVE: usize = 2;
const P_OVER: usize = 3;
const P_SPLIT: usize = 4;
const P_CROSS: usize = 5;
const P_LOW: usize = 6;
const P_HIGH: usize = 7;
const P_AUTO: usize = 8;
const P_MIX: usize = 9;
const P_OUTPUT: usize = 10;
const P_DELTA: usize = 11;

pub const PARAMS: [Param; 12] = [
    power("bypass"),
    names("curve", "Curve", &["Soft", "Hard", "Cubic", "Fold"], 0),
    decibels("drive", "Drive", 0, 24, 8),
    names("oversample", "Oversample", &["1×", "2×", "4×", "8×", "16×"], 2),
    switch("split", "Split", false),
    hertz("crossover", "Crossover", 60.0, 4_000.0, 140), // 160 Hz
    decibels("low_trim", "Low Trim", -12, 12, 0),
    decibels("high_trim", "High Trim", -12, 12, 0),
    switch("auto", "Auto Gain", true),
    percent("mix", "Mix", 0, 100, 100),
    decibels("output", "Output", -12, 12, 0),
    switch("delta", "Delta", false),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("TRANSFER")
    .with_columns(6)
    .with_readouts(&[Readout::InLevel, Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &["drive", "crossover"], act });

aq_ui::aq_spec! {
    name: "AQ Clip Pro",
    short: "Clip Pro",
    about: "Oversampled clipper from 1× to 16× with soft, hard, cubic and fold curves, delta monitor and a low/high split",
    category: "Dynamics",
    family: Dynamics,
    size: Standard,
    params: PARAMS,
    layout: LAYOUT,
    macros: &[],
    tabs: &[],
    hq: None,
    power: Some("bypass"),
    keyboard: false,
    diagnostics: &["delta"],
}

pub const PRESETS: PresetTable = &[
    ("Soft Touch", &[("drive", "4"), ("oversample", "2×")]),
    ("Tape Ceiling", &[("drive", "11"), ("mix", "80")]),
    ("Warm Bus", &[("drive", "12"), ("split", "On"), ("crossover", "140 Hz"), ("low_trim", "-4"), ("high_trim", "2")]),
    ("Round Bass", &[("drive", "10"), ("split", "On"), ("crossover", "90 Hz"), ("low_trim", "-9"), ("high_trim", "3")]),
    ("Crisp Drums", &[("curve", "Hard"), ("drive", "7"), ("split", "On"), ("crossover", "180 Hz"), ("low_trim", "-5"), ("high_trim", "3")]),
    ("Hard Knocks", &[("curve", "Hard"), ("drive", "12"), ("oversample", "16×")]),
    ("Glass Master", &[("curve", "Hard"), ("drive", "9"), ("oversample", "8×"), ("output", "-0.5")]),
    ("Cubic Lift", &[("curve", "Cubic"), ("drive", "12"), ("oversample", "2×"), ("mix", "45")]),
    ("Velvet Lead", &[("curve", "Cubic"), ("drive", "11"), ("mix", "85"), ("output", "-0.5")]),
    ("Folded Edge", &[("curve", "Fold"), ("drive", "4"), ("oversample", "8×")]),
    ("Broken Radio", &[("curve", "Fold"), ("drive", "12"), ("oversample", "16×"), ("mix", "80"), ("output", "-1")]),
    ("Low Split Punch", &[("drive", "8"), ("split", "On"), ("crossover", "120 Hz"), ("low_trim", "2"), ("high_trim", "-4")]),
    ("Drum Glue", &[("drive", "7"), ("oversample", "8×"), ("mix", "55")]),
    ("Air Softener", &[("drive", "2"), ("oversample", "16×"), ("mix", "75"), ("output", "1")]),
    ("Vocal Polish", &[("drive", "6"), ("split", "On"), ("crossover", "300 Hz"), ("low_trim", "-5"), ("high_trim", "1"), ("mix", "85")]),
    ("Crush Bus", &[("curve", "Hard"), ("drive", "18"), ("oversample", "8×"), ("mix", "65"), ("output", "-1.5")]),
];

// -------------------------------------------------------------------------------------------------------- the curves

/// The four static clipping curves. All pass zero and keep a small-signal slope of one or more; all are bounded by ±1.
#[inline]
fn shape(kind: i32, x: f32) -> f32 {
    let x = if x.is_finite() { x.clamp(-16.0, 16.0) } else { 0.0 };
    match kind {
        0 => x.tanh(),
        1 => x.clamp(-1.0, 1.0),
        2 => {
            let u = x.clamp(-1.0, 1.0);
            1.5 * (u - u * u * u / 3.0)
        }
        3 => fold_triangle(x),
        _ => x.tanh(),
    }
}

/// What the clipper gives back for a tone as loud as most music, so that drive changes the colour and not the level.
fn evened(kind: i32, gain: f32) -> f32 {
    const N: usize = 64;
    const LOUD: f32 = 0.22;
    let mut square = 0.0f32;
    for i in 0..N {
        let x = gain * LOUD * (std::f32::consts::TAU * i as f32 / N as f32).sin();
        let y = shape(kind, x);
        square += y * y;
    }
    let rms = (square / N as f32).max(1e-12).sqrt();
    LOUD * std::f32::consts::FRAC_1_SQRT_2 / rms
}

/// How much drive the short knee handle at input `x` stands for, in dB.
fn drive_at(x: f32) -> f32 {
    (-20.0 * x.clamp(0.03, 1.0).log10()).clamp(0.0, 24.0)
}

fn drive_x(db: f32) -> f32 {
    10f32.powf(-db.clamp(0.0, 24.0) / 20.0).clamp(0.03, 1.0)
}

// ------------------------------------------------------------------------------------------------------- the window

fn panels(plot: Rect) -> (Rect, Rect) {
    let side = plot.h.min(plot.w * 0.44);
    let r = Rect::new(plot.x, plot.y, side, plot.h);
    let right = Rect::new(r.right() + 18.0, plot.y, (plot.right() - r.right() - 18.0).max(10.0), plot.h);
    (r, right)
}

fn stripe(right: Rect) -> Rect {
    let top = right.h * 0.60;
    Rect::new(right.x, right.y + top + 4.0, right.w, (right.h - top - 4.0).max(28.0))
}

fn split_y(s: Rect) -> f32 {
    s.y + s.h - 10.0
}

fn signed(db: f32) -> String {
    if db.abs() < 0.05 { "0.0".to_string() } else { format!("{db:+.1}") }
}

/// Where the transfer is drawn: input to the right, output up, within ±1.25 both ways.
fn at(r: Rect, x: f32, y: f32) -> (f32, f32) {
    (r.cx() + x.clamp(-1.2, 1.2) * r.w * 0.48, r.cy() - y.clamp(-1.25, 1.25) / 1.25 * r.h * 0.48)
}

/// Where the short knee handle of the drive sits on the curve.
fn drive_point(r: Rect, kind: i32, db: f32, back: f32) -> (f32, f32) {
    let x = drive_x(db);
    at(r, x, back * shape(kind, 10f32.powf(db / 20.0) * x))
}

fn split_x(s: Rect, hz: f32) -> f32 {
    let t = (hz.clamp(60.0, 4_000.0) / 60.0).ln() / (4_000.0f32 / 60.0).ln();
    s.x + 12.0 + t.clamp(0.0, 1.0) * (s.w - 24.0).max(1.0)
}

fn act(a: &mut AqAct) {
    let (r, right) = panels(a.plot);
    let s = stripe(right);
    let value = |k: usize| PARAMS[k].value(a.model.plain(PARAMS[k].id).round() as i32);
    let kind = a.model.plain("curve").round() as i32;
    let db = value(P_DRIVE);
    let gain = 10f32.powf(db / 20.0);
    let back = if a.model.plain("auto") > 0.5 { evened(kind, gain) } else { 1.0 };
    let (hx, hy) = drive_point(r, kind, db, back);
    let (cx, cy) = (split_x(s, value(P_CROSS)), split_y(s));
    match a.mouse {
        AqMouse::Press { double } => {
            *a.hand = [-1; 4];
            if (a.x - hx).hypot(a.y - hy) < 15.0 {
                if double {
                    a.set.push(("drive", PARAMS[P_DRIVE].start));
                } else {
                    *a.hand = [1, 0, 0, 0];
                }
            } else if (a.x - cx).hypot(a.y - cy) < 15.0 {
                if double {
                    let on = a.model.plain("split") > 0.5;
                    a.set.push(("split", if on { 0 } else { 1 }));
                } else {
                    *a.hand = [2, 0, 0, 0];
                }
            }
        }
        AqMouse::Drag => match a.hand[0] {
            1 => {
                let x = ((a.x - r.cx()) / (r.w * 0.48)).clamp(0.0, 1.0);
                a.set.push(("drive", (drive_at(x) * 10.0).round().clamp(0.0, 240.0) as i32));
            }
            2 => {
                let t = ((a.x - (s.x + 12.0)) / (s.w - 24.0).max(1.0)).clamp(0.0, 1.0);
                let hz = 60.0 * (4_000.0f32 / 60.0).powf(t);
                a.set.push(("crossover", ((hz / 60.0).ln() / (4_000.0f32 / 60.0).ln() * 600.0).round().clamp(0.0, 600.0) as i32));
            }
            _ => {}
        },
        AqMouse::Wheel(notches) => {
            if (a.x - hx).hypot(a.y - hy) < 22.0 || a.x < r.right() {
                let step = (a.model.plain("drive").round() as i32 + (notches * 5.0).round() as i32).clamp(0, 240);
                a.set.push(("drive", step));
            }
        }
        AqMouse::Release | AqMouse::Menu => {}
    }
}

fn draw(p: &mut AqPaint) {
    let (r, right) = panels(p.plot);
    let s = stripe(right);
    let (accent, second, white) = (p.ink(p.accent), p.ink(p.secondary), Color::rgb(0xffffff));
    let kind = p.plain("curve").round() as i32;
    let db = p.value("drive");
    let gain = 10f32.powf(db / 20.0);
    let split = p.plain("split") > 0.5;
    let cross = p.value("crossover");
    let low = 10f32.powf(p.value("low_trim") / 20.0);
    let high = 10f32.powf(p.value("high_trim") / 20.0);
    let auto = p.plain("auto") > 0.5;
    let back = if auto { evened(kind, gain) } else { 1.0 };
    let heard = p.telemetry.input_peaks();
    let out_heard = p.telemetry.output_peaks();
    let loud = heard.0.max(heard.1).clamp(0.0, 1.2);
    let out_loud = out_heard.0.max(out_heard.1).clamp(0.0, 1.2);

    // The transfer curve, square: what goes in from left to right, what comes out upwards.
    p.c.fill_rrect(r, 6.0, Color::rgb(0x0a0c10).with_alpha(150));
    for k in [-0.5f32, 0.5] {
        let (a, b) = (at(r, k, 0.0).0, at(r, 0.0, k).1);
        p.c.line(a, r.y, a, r.bottom(), 1.0, white.with_alpha(10));
        p.c.line(r.x, b, r.right(), b, 1.0, white.with_alpha(10));
    }
    p.c.line(r.cx(), r.y, r.cx(), r.bottom(), 1.0, white.with_alpha(24));
    p.c.line(r.x, r.cy(), r.right(), r.cy(), 1.0, white.with_alpha(24));
    let (a, b) = (at(r, -1.0, -1.0), at(r, 1.0, 1.0));
    p.c.line(a.0, a.1, b.0, b.1, 1.0, white.with_alpha(38));
    let line = |g: f32, from: f32, to: f32| -> Vec<(f32, f32)> {
        (0..=96).map(|i| {
            let x = from + (to - from) * i as f32 / 96.0;
            at(r, x, back * shape(kind, g * x))
        }).collect()
    };
    if split {
        p.c.polyline(&line(gain * low, -1.0, 1.0), 1.6, accent.with_alpha(130));
        p.c.polyline(&line(gain * high, -1.0, 1.0), 1.6, second.with_alpha(130));
        if loud > 0.01 {
            p.c.polyline(&line(gain * low, -loud, loud), 3.0, accent);
            p.c.polyline(&line(gain * high, -loud, loud), 3.0, second);
        }
        for (g, ink) in [(gain * low, accent), (gain * high, second)] {
            let y = back * shape(kind, g * loud);
            if loud > 0.01 {
                let (x, yy) = at(r, loud, y);
                p.c.line(x, at(r, loud, 0.0).1, x, yy, 1.0, white.with_alpha(50));
                p.c.fill_circle(x, yy, 3.6, ink);
                p.c.fill_circle(x, yy, 1.7, Color::rgb(0x0b0d11));
            }
        }
    } else {
        p.c.polyline(&line(gain, -1.0, 1.0), 2.0, accent.with_alpha(125));
        if loud > 0.01 {
            p.c.polyline(&line(gain, -loud, loud), 3.0, accent);
            let y = back * shape(kind, gain * loud);
            let (x, yy) = at(r, loud, y);
            p.c.line(x, at(r, loud, 0.0).1, x, yy, 1.0, white.with_alpha(55));
            p.c.fill_circle(x, yy, 4.5, white);
            let (xn, yn) = at(r, -loud, -y);
            p.c.fill_circle(xn, yn, 2.6, white.with_alpha(110));
        }
    }
    // The knee handle one drags to change the drive.
    let (hx, hy) = drive_point(r, kind, db, back);
    let hot = !p.bypassed && (p.hand.is_some_and(|h| h[0] == 1) || (p.hand.is_none() && p.mouse.is_some_and(|m| (m.0 - hx).hypot(m.1 - hy) < 15.0)));
    if hot { p.c.fill_circle(hx, hy, 10.0, second.with_alpha(70)); }
    p.c.fill_circle(hx, hy, 6.2, second);
    p.c.fill_circle(hx, hy, 2.6, Color::rgb(0x0b0d11));
    p.c.text(Font::new(11).bold(), r.x + 8.0, r.y + 6.0, TEXT, &format!("DRIVE {db:.1} dB"));
    let names = ["SOFT", "HARD", "CUBIC", "FOLD"];
    p.c.text_right(Font::new(10).bold(), r.right() - 8.0, r.y + 7.0, accent, names[kind.clamp(0, 3) as usize]);
    p.c.text(Font::new(10), r.x + 8.0, r.bottom() - 17.0, TEXT_AXIS, &format!("IN {loud:.2}  OUT {out_loud:.2}"));

    // Harmonics of a tone as loud as the sound, on the main curve.
    let bars = Rect::new(right.x, right.y, right.w, right.h * 0.60);
    p.c.fill_rrect(bars, 6.0, Color::rgb(0x0a0c10).with_alpha(150));
    p.c.text(Font::new(10).bold(), bars.x + 8.0, bars.y + 5.0, TEXT_SECONDARY, "HARMONICS");
    let top = bars.y + 22.0;
    let foot = bars.bottom() - 17.0;
    let span = (foot - top).max(4.0);
    for db in [-20.0f32, -40.0, -60.0] {
        let y = top + span * (-db / 60.0);
        p.c.line(bars.x + 6.0, y, bars.right() - 6.0, y, 1.0, white.with_alpha(12));
        if db > -60.0 {
            p.c.text(Font::new(9), bars.x + 8.0, y - 11.0, TEXT_AXIS, &format!("{db:.0}"));
        }
    }
    const N: usize = 128;
    let tone = loud.max(0.05);
    let wave: [f32; N] = std::array::from_fn(|i| back * shape(kind, gain * tone * (std::f32::consts::TAU * i as f32 / N as f32).sin()));
    let level = |k: usize| {
        let turn = |i: usize| std::f32::consts::TAU * (i * k % N) as f32 / N as f32;
        let (re, im) = wave.iter().enumerate().fold((0.0, 0.0), |(re, im), (i, v)| (re + v * turn(i).cos(), im + v * turn(i).sin()));
        re.hypot(im)
    };
    let first = level(1).max(1e-9);
    let each = (bars.w - 34.0) / 9.0;
    for k in 1..=9 {
        let dbh = 20.0 * (level(k) / first).max(1e-5).log10();
        let x = bars.x + 28.0 + (k - 1) as f32 * each;
        let high = ((dbh + 60.0) / 60.0).clamp(0.0, 1.0) * span;
        let ink = if k == 1 { white.with_alpha(70) } else if k % 2 == 0 { second } else { accent };
        if high > 0.5 { p.c.fill_rrect(Rect::new(x + each * 0.18, foot - high, each * 0.64, high), 2.0, ink); }
        p.c.text_center(Font::new(9), Rect::new(x, foot + 2.0, each, 12.0), TEXT_SECONDARY, &k.to_string());
    }

    // The crossover strip: low on the left, high on the right, a handle for the split frequency.
    p.c.fill_rrect(s, 6.0, Color::rgb(0x0a0c10).with_alpha(150));
    let title = if split { format!("SPLIT  {cross:.0} Hz") } else { format!("SPLIT OFF  {cross:.0} Hz") };
    p.c.text(Font::new(10).bold(), s.x + 8.0, s.y + 4.0, if split { TEXT } else { TEXT_SECONDARY }, &title);
    let (lw, hw) = (signed(p.value("low_trim")), signed(p.value("high_trim")));
    let trims = format!("LOW {lw}  HIGH {hw}");
    p.c.text_right(Font::new(9), s.right() - 8.0, s.y + 5.0, if split { TEXT_SECONDARY } else { TEXT_AXIS }, &trims);
    let cy = split_y(s);
    let x = split_x(s, cross);
    let track = Rect::new(s.x + 12.0, cy - 2.0, (s.w - 24.0).max(1.0), 4.0);
    p.c.fill_rrect(track, 2.0, accent.with_alpha(45));
    p.c.fill_rrect(Rect::new(x, cy - 2.0, (track.right() - x).max(0.0), 4.0), 2.0, second.with_alpha(75));
    let hot = !p.bypassed && (p.hand.is_some_and(|h| h[0] == 2) || (p.hand.is_none() && p.mouse.is_some_and(|m| (m.0 - x).hypot(m.1 - cy) < 15.0)));
    if hot { p.c.fill_circle(x, cy, 10.0, white.with_alpha(50)); }
    p.c.fill_circle(x, cy, 6.0, if split { accent } else { accent.with_alpha(160) });
    p.c.fill_circle(x, cy, 2.5, Color::rgb(0x0b0d11));
}

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;
/// Latency of the oversampled path, and of the aligned dry path, in samples: 0.42 ms at 48 kHz.
const LATE: usize = 20;
const FLAT: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// Fourth-order Linkwitz–Riley split into low and high for one channel. The sum of the two is all-pass flat.
#[derive(Clone, Copy, Default)]
struct Split {
    low: [Svf; 2],
    high: [Svf; 2],
}

impl Split {
    #[inline]
    fn process(&mut self, x: f32, at: &SvfParams) -> (f32, f32) {
        let a = self.low[0].process_with(x, at).low;
        let low = self.low[1].process_with(a, at).low;
        let b = self.high[0].process_with(x, at).high;
        let high = self.high[1].process_with(b, at).high;
        (low, high)
    }
    fn reset(&mut self) {
        self.low.iter_mut().for_each(Svf::reset);
        self.high.iter_mut().for_each(Svf::reset);
    }
}

/// Index into the four preallocated 2×/4×/8×/16× oversamplers.
fn over_index(factor: usize) -> usize {
    match factor {
        2 => 0,
        4 => 1,
        8 => 2,
        _ => 3,
    }
}

pub struct ClipPro {
    rate: f32,
    over2: [Oversampler; 4],
    over4: [Oversampler; 4],
    split: [Split; 2],
    cut: SvfParams,
    dry: [[f32; LATE + 1]; 2],
    at: usize,
    /// What is processing now: another curve, factor or split comes in when `fade` has reached the dry sound.
    curve: i32,
    factor: usize,
    is_split: bool,
    fade: f32,
    fresh: bool,
    gain: f32,
    g_low: f32,
    g_high: f32,
    back: f32,
    mix: f32,
    output: f32,
    cross: f32,
    since: usize,
}

impl ClipPro {
    fn targets(p: &ParamView<'_>) -> (i32, usize, bool) {
        let curve = p.i(P_CURVE).clamp(0, 3);
        let factor = [1usize, 2, 4, 8, 16][p.i(P_OVER).clamp(0, 4) as usize];
        (curve, factor, p.on(P_SPLIT))
    }

    fn reset_paths(&mut self) {
        self.over2.iter_mut().for_each(Oversampler::reset);
        self.over4.iter_mut().for_each(Oversampler::reset);
        self.split.iter_mut().for_each(Split::reset);
    }

    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (0.015 * self.rate)).exp() };
        let to = |now: &mut f32, want: f32| *now += (want - *now) * glide;
        let gain = 10f32.powf(p.f(P_DRIVE) / 20.0);
        to(&mut self.gain, gain);
        to(&mut self.g_low, gain * 10f32.powf(p.f(P_LOW) / 20.0));
        to(&mut self.g_high, gain * 10f32.powf(p.f(P_HIGH) / 20.0));
        let back = if p.on(P_AUTO) { evened(self.curve, self.gain) } else { 1.0 };
        to(&mut self.back, back);
        to(&mut self.mix, p.f(P_MIX) / 100.0);
        to(&mut self.output, 10f32.powf(p.f(P_OUTPUT) / 20.0));
        let cross = p.f(P_CROSS).clamp(60.0, 4_000.0);
        if (self.cross / cross - 1.0).abs() > 5e-4 || self.fresh {
            self.cross *= (cross / self.cross).powf(glide);
            self.cut = SvfParams::new(self.rate, self.cross, FLAT);
        }
        self.fresh = false;
    }
}

impl AqEffect for ClipPro {
    fn new(rate: f32) -> Self {
        ClipPro {
            rate,
            over2: std::array::from_fn(|k| Oversampler::with_half_taps(OversampleFactor::ALL[k], 2, LATE)),
            over4: std::array::from_fn(|k| Oversampler::with_half_taps(OversampleFactor::ALL[k], 4, LATE)),
            split: [Split::default(); 2],
            cut: SvfParams::new(rate, 160.0, FLAT),
            dry: [[0.0; LATE + 1]; 2],
            at: 0,
            curve: 0,
            factor: 4,
            is_split: false,
            fade: 1.0,
            fresh: true,
            gain: 1.0,
            g_low: 1.0,
            g_high: 1.0,
            back: 1.0,
            mix: 1.0,
            output: 1.0,
            cross: 160.0,
            since: 0,
        }
    }

    fn reset(&mut self) {
        self.reset_paths();
        self.dry = [[0.0; LATE + 1]; 2];
        self.at = 0;
        self.fade = 1.0;
        self.fresh = true;
        self.since = 0;
    }

    fn latency(&self) -> u32 {
        LATE as u32
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let (curve_t, factor_t, split_t) = Self::targets(&p);
        if self.fresh {
            self.curve = curve_t;
            self.factor = factor_t;
            self.is_split = split_t;
            self.fade = 1.0;
        }
        let n = left.len().min(right.len());
        for i in 0..n {
            if self.since % STRIDE == 0 {
                self.follow(&p);
            }
            self.since += 1;
            // Another curve, ratio or split comes in through the dry sound: no click at the seam.
            let same = curve_t == self.curve && factor_t == self.factor && split_t == self.is_split;
            if !same || self.fade < 1.0 {
                let step = 1.0 / (0.004 * self.rate);
                self.fade = (self.fade + if same { step } else { -step }).clamp(0.0, 1.0);
                if self.fade <= 0.0 && !same {
                    let paths = factor_t != self.factor || split_t != self.is_split;
                    (self.curve, self.factor, self.is_split) = (curve_t, factor_t, split_t);
                    if paths {
                        self.reset_paths();
                    }
                    self.back = if p.on(P_AUTO) { evened(self.curve, self.gain) } else { 1.0 };
                }
            }
            let (x0, x1) = (left[i], right[i]);
            self.at = (self.at + 1) % (LATE + 1);
            self.dry[0][self.at] = x0;
            self.dry[1][self.at] = x1;
            let (dry_l, dry_r) = (self.dry[0][(self.at + 1) % (LATE + 1)], self.dry[1][(self.at + 1) % (LATE + 1)]);
            let kind = self.curve;
            let (wet_l, wet_r) = if self.factor == 1 {
                if self.is_split {
                    let (l0, h0) = self.split[0].process(dry_l, &self.cut);
                    let (l1, h1) = self.split[1].process(dry_r, &self.cut);
                    let a = shape(kind, self.g_low * l0) + shape(kind, self.g_high * h0);
                    let b = shape(kind, self.g_low * l1) + shape(kind, self.g_high * h1);
                    (a * self.back, b * self.back)
                } else {
                    (shape(kind, self.gain * dry_l) * self.back, shape(kind, self.gain * dry_r) * self.back)
                }
            } else if self.is_split {
                let (l0, h0) = self.split[0].process(x0, &self.cut);
                let (l1, h1) = self.split[1].process(x1, &self.cut);
                let idx = over_index(self.factor);
                let input = [self.g_low * l0, self.g_low * l1, self.g_high * h0, self.g_high * h1];
                let mut out = [0.0f32; 4];
                self.over4[idx].process_frame(&input, &mut out, |v| shape(kind, v));
                (self.back * (out[0] + out[2]), self.back * (out[1] + out[3]))
            } else {
                let idx = over_index(self.factor);
                let (a, b) = self.over2[idx].process_stereo(self.gain * x0, self.gain * x1, |v| shape(kind, v));
                (a * self.back, b * self.back)
            };
            let a = dry_l + (wet_l * self.fade - dry_l) * self.mix;
            let b = dry_r + (wet_r * self.fade - dry_r) * self.mix;
            let mut yl = a * self.output;
            let mut yr = b * self.output;
            if p.on(P_DELTA) {
                yl = dry_l - yl;
                yr = dry_r - yr;
            }
            left[i] = if yl.is_finite() { yl } else { 0.0 };
            right[i] = if yr.is_finite() { yr } else { 0.0 };
        }
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-clip-pro";
    const VST3_ID: [u8; 16] = [0xdf, 0xde, 0x6b, 0x3d, 0x3f, 0x68, 0x08, 0x67, 0xce, 0xe0, 0x93, 0xa4, 0x27, 0x2c, 0x16, 0xf6];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Distortion,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Distortion,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Dynamics,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = ClipPro;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, null_db, rms, sine, Stereo};
    use aq_suite::bench::run_effect;
    use aq_suite::gate1::{audit_effect, FxProfile};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;

    fn steps(settings: &[(&'static str, &'static str)]) -> Vec<i32> {
        let changes: &'static [(&'static str, &'static str)] = Box::leak(settings.to_vec().into_boxed_slice());
        let table: &'static [(&'static str, &'static [(&'static str, &'static str)])] = Box::leak(Box::new([("Test", changes)]));
        resolve_params(&PARAMS, table).remove(0).steps
    }

    fn play(settings: &[(&'static str, &'static str)], input: Stereo) -> Stereo {
        run_effect::<ClipPro>(RATE, &PARAMS, &steps(settings), &input, 256, None)
    }

    fn tone(hz: f64, amp: f32) -> Stereo {
        Stereo::from_mono(sine(hz, amp, 96_000, RATE))
    }

    /// Harmonic `k` of a tone under the tone itself, in dB.
    fn harmonic(settings: &[(&'static str, &'static str)], hz: f64, amp: f32, k: usize) -> f64 {
        let out = play(settings, tone(hz, amp)).l;
        20.0 * (level_at(&out[48_000..], hz * k as f64, RATE) / level_at(&out[48_000..], hz, RATE)).max(1e-9).log10()
    }

    #[test]
    fn gate1_clip_pro() {
        let profile = FxProfile { latency_48k: LATE as u32, tail_s: 1.0, max_peak: 8.0, ..FxProfile::BASE };
        audit_effect::<ClipPro>("AQ Clip Pro", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn the_four_curves_are_bounded_odd_and_pass_zero() {
        for kind in 0..4 {
            assert_eq!(shape(kind, 0.0), 0.0, "curve {kind}");
            assert!(shape(kind, f32::NAN).is_finite());
            assert!(shape(kind, f32::INFINITY).is_finite());
            for i in -20_000..20_000 {
                let x = i as f32 * 0.0005;
                let y = shape(kind, x);
                assert!(y.is_finite() && y.abs() <= 1.0 + 1e-6, "curve {kind} at {x}: {y}");
                assert!((y + shape(kind, -x)).abs() < 1e-6, "curve {kind} is not odd at {x}");
            }
        }
        assert!((shape(0, 0.5) - 0.5f32.tanh()).abs() < 1e-6);
        assert_eq!(shape(1, 0.5), 0.5);
        assert_eq!(shape(1, 3.0), 1.0);
        assert!((shape(2, 0.5) - 1.5 * (0.5 - 0.125 / 3.0)).abs() < 1e-6);
        assert!((shape(2, 0.999) - 1.0).abs() < 1e-4);
        assert!((shape(3, 1.5) - 0.5).abs() < 1e-6);
        assert!((shape(3, 2.5) + 0.5).abs() < 1e-6);
    }

    #[test]
    fn hard_soft_cubic_and_fold_have_their_own_harmonics() {
        let auto = &[("auto", "Off")];
        let with = |kind: &'static str, drive: &'static str| -> Vec<(&'static str, &'static str)> {
            let mut v = vec![("curve", kind), ("drive", drive)];
            v.extend_from_slice(auto);
            v
        };
        let h = |kind: &'static str, drive: &'static str, k: usize| harmonic(&with(kind, drive), 997.0, 0.4, k);
        // Hard clipping is a square: more third harmonic than the round soft curve at the same drive.
        assert!(h("Hard", "12", 3) > h("Soft", "12", 3) + 1.5, "hard {:.1} soft {:.1}", h("Hard", "12", 3), h("Soft", "12", 3));
        // Cubic is a polynomial: odd harmonics that fall quickly.
        assert!(h("Cubic", "9", 3) > -22.0, "cubic h3 {:.1}", h("Cubic", "9", 3));
        assert!(h("Cubic", "9", 7) < -45.0, "cubic h7 {:.1}", h("Cubic", "9", 7));
        // Fold reflects: lots of upper harmonics, unlike any of the clippers.
        assert!(h("Fold", "18", 5) > -28.0 && h("Fold", "18", 7) > -24.0, "fold h5 {:.1} h7 {:.1}", h("Fold", "18", 5), h("Fold", "18", 7));
        // Even harmonics stay down when the curve is symmetric.
        assert!(h("Hard", "12", 2) < -40.0, "hard h2 {:.1}", h("Hard", "12", 2));
    }

    #[test]
    fn more_drive_means_more_distortion() {
        for kind in ["Soft", "Hard", "Cubic"] {
            let quiet = harmonic(&[("curve", kind), ("drive", "0")], 700.0, 0.4, 3);
            let hot = harmonic(&[("curve", kind), ("drive", "12")], 700.0, 0.4, 3);
            assert!(hot > quiet + 12.0, "{kind}: {quiet:.1} -> {hot:.1}");
        }
    }

    #[test]
    fn hard_clip_stops_at_the_rail_while_soft_rounds() {
        let peak = |kind: &'static str, drive: &'static str| {
            let out = play(&[("curve", kind), ("drive", drive), ("auto", "Off")], tone(500.0, 0.7)).l;
            out[48_000..].iter().fold(0.0f32, |m, x| m.max(x.abs()))
        };
        let hard = peak("Hard", "18");
        assert!((hard - 1.0).abs() < 0.03, "hard rail {hard:.3}");
        // Soft rounds towards the rail without touching it at moderate drive.
        let soft = peak("Soft", "6");
        assert!(soft > 0.8 && soft < 0.95, "soft peak {soft:.3}");
    }

    #[test]
    fn oversampling_keeps_the_alias_of_a_high_tone_away() {
        // 15 kHz driven hard: its third harmonic is 45 kHz and folds to 3 kHz at 1×.
        let alias = |factor: &'static str| {
            let out = play(&[("curve", "Soft"), ("drive", "12"), ("auto", "Off"), ("oversample", factor)], tone(15_000.0, 0.3)).l;
            let at = &out[48_000..];
            20.0 * (level_at(at, 3_000.0, RATE) / level_at(at, 15_000.0, RATE)).max(1e-12).log10()
        };
        let (one, two, eight, sixteen) = (alias("1×"), alias("2×"), alias("8×"), alias("16×"));
        assert!(one > -40.0, "1× alias {one:.1}");
        assert!(two < one - 6.0, "2× alias {two:.1} vs 1× {one:.1}");
        assert!(eight < -55.0, "8× alias {eight:.1}");
        assert!(sixteen < -65.0, "16× alias {sixteen:.1}");
    }

    #[test]
    fn split_lets_the_lows_stay_clean_and_the_highs_bite() {
        let low_clean = &[("curve", "Soft"), ("drive", "12"), ("auto", "Off"), ("split", "On"), ("crossover", "400 Hz"), ("low_trim", "-12"), ("high_trim", "0")];
        let low_hot = &[("curve", "Soft"), ("drive", "12"), ("auto", "Off"), ("split", "On"), ("crossover", "400 Hz"), ("low_trim", "0"), ("high_trim", "0")];
        let h3 = |s: &[(&'static str, &'static str)], hz: f64| harmonic(s, hz, 0.25, 3);
        assert!(h3(low_clean, 60.0) < h3(low_hot, 60.0) - 8.0, "low {:.1} vs {:.1}", h3(low_clean, 60.0), h3(low_hot, 60.0));
        // The high band is untouched by the low trim.
        assert!((h3(low_clean, 5_000.0) - h3(low_hot, 5_000.0)).abs() < 1.0, "high {:.1} vs {:.1}", h3(low_clean, 5_000.0), h3(low_hot, 5_000.0));
        let high_hot = &[("curve", "Soft"), ("drive", "12"), ("auto", "Off"), ("split", "On"), ("crossover", "400 Hz"), ("low_trim", "0"), ("high_trim", "12")];
        assert!(h3(high_hot, 5_000.0) > h3(low_hot, 5_000.0) + 6.0, "high hot {:.1} vs {:.1}", h3(high_hot, 5_000.0), h3(low_hot, 5_000.0));
    }

    #[test]
    fn the_crossover_is_where_the_two_bands_meet() {
        // Small signal so the curve is linear: only the crossover and the two trims shape the level.
        let gain = |hz: f64, cross: &'static str| {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([
                ("curve", "Soft"), ("drive", "0"), ("auto", "Off"), ("mix", "100"), ("output", "0"), ("split", "On"),
                ("crossover", cross), ("low_trim", "-12"), ("high_trim", "12"), ("oversample", "1×"),
            ]));
            let out = play(settings, tone(hz, 0.02)).l;
            level_at(&out[48_000..], hz, RATE) / 0.02
        };
        let (low, high) = (10f64.powf(-12.0 / 20.0), 10f64.powf(12.0 / 20.0));
        let (at100, at400, at1600) = (gain(100.0, "400 Hz"), gain(400.0, "400 Hz"), gain(1600.0, "400 Hz"));
        assert!((at100 - low).abs() < 0.12, "100 Hz: {at100:.3}, low band {low:.3}");
        assert!((at1600 - high).abs() < 0.35, "1600 Hz: {at1600:.3}, high band {high:.3}");
        // At the corner the two bands meet in phase, each at -6 dB.
        assert!((at400 - 0.5 * (low + high)).abs() < 0.2, "400 Hz: {at400:.3}, want {:.3}", 0.5 * (low + high));
        // Moving the corner moves the meeting place.
        let moved = gain(400.0, "1600 Hz");
        assert!(moved < at400 - 0.8, "400 Hz with corner at 100 Hz: {moved:.3} vs {at400:.3}");
    }

    #[test]
    fn mix_blends_the_dry_and_the_clipped_sound() {
        let input = tone(700.0, 0.3);
        let base = &[("curve", "Hard"), ("drive", "12")];
        let with = |extra: &[(&'static str, &'static str)]| {
            let mut v = base.to_vec();
            v.extend_from_slice(extra);
            let s: &'static [(&str, &str)] = Box::leak(v.into_boxed_slice());
            play(s, input.clone()).l
        };
        let dry = with(&[("mix", "0")]);
        for i in 0..48_000 - LATE {
            assert!((dry[i + LATE] - input.l[i]).abs() < 1e-6, "dry sample {i}");
        }
        let wet = with(&[("mix", "100")]);
        let half = with(&[("mix", "50")]);
        let mut sum = vec![0.0f32; 48_000 - LATE];
        for i in 0..48_000 - LATE {
            sum[i] = 0.5 * (dry[i + LATE] + wet[i + LATE]);
        }
        let err = null_db(&half[LATE..], &sum);
        assert!(err < -100.0, "half mix differs by {err:.1} dB");
    }

    #[test]
    fn output_trim_is_in_decibels() {
        let input = tone(700.0, 0.25);
        let level = |out: &'static str| {
            let s: &'static [(&str, &str)] = Box::leak(Box::new([("curve", "Soft"), ("drive", "6"), ("output", out)]));
            rms(&play(s, input.clone()).l[24_000..])
        };
        let base = level("0");
        assert!((20.0 * (level("6") / base).log10() - 6.0).abs() < 0.05);
        assert!((20.0 * (level("-6") / base).log10() + 6.0).abs() < 0.05);
    }

    #[test]
    fn delta_is_exactly_what_was_taken_away() {
        let input = {
            let mut v = sine(440.0, 0.3, 48_000, RATE);
            for (i, x) in v.iter_mut().enumerate() {
                *x += 0.12 * (i as f32 * 0.11).sin();
            }
            Stereo::from_mono(v)
        };
        let base = &[("curve", "Hard"), ("drive", "12"), ("mix", "100"), ("output", "0")];
        let normal = play(base, input.clone()).l;
        let mut with_delta = base.to_vec();
        with_delta.push(("delta", "On"));
        let sd: &'static [(&str, &str)] = Box::leak(with_delta.into_boxed_slice());
        let delta = play(sd, input.clone()).l;
        let want: Vec<f32> = (0..48_000 - LATE).map(|i| input.l[i] - normal[i + LATE]).collect();
        let got = &delta[LATE..];
        let d = null_db(got, &want);
        assert!(d < -100.0, "delta differs from dry minus wet by {d:.1} dB");
        assert!(rms(got) > 1e-3, "delta is silent");
    }

    #[test]
    fn silence_before_and_after_a_burst_stays_silent() {
        let n = 24_000usize;
        let quiet = Stereo::silence(n);
        let out = play(&[], quiet.clone());
        assert!(out.peak() == 0.0, "silence in gives {:.2e} out", out.peak());
        let mut input = Stereo::silence(n);
        for i in 0..4_096 {
            let v = 0.5 * (i as f32 * 0.07).sin();
            input.l[i] = v;
            input.r[i] = v;
        }
        let out = play(&[], input);
        let tail = out.l[4_096 + 2_000..].iter().chain(&out.r[4_096 + 2_000..]).fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(tail < 1e-7, "after the burst: {tail:.2e}");
    }

    #[test]
    fn bypass_is_exact_and_the_power_switch_does_not_click() {
        let a = aq_suite::runtime::audit_bypass::<Plugin>().expect("AQ Clip Pro bypass/PDC");
        assert_eq!(a.latency, LATE as u32);
        assert!(a.null_db <= -120.0, "bypass null {:.1}", a.null_db);
        use aq_suite::runtime::AqFxCore;
        let mut core = AqFxCore::<Plugin>::new();
        core.prepare(RATE);
        let n = 24_000usize;
        let input = Stereo::from_mono(sine(220.0, 0.3, n, RATE));
        let mut out = input.clone();
        let mut steps: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        for at in (0..n).step_by(512) {
            if at == 12_288 { steps[0] = 1; }
            if at == 18_432 { steps[0] = 0; }
            let to = (at + 512).min(n);
            core.process_block(&mut out.l[at..to], &mut out.r[at..to], None, &steps, 120.0, None, &[]);
        }
        let jump = out.l.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
        assert!(jump < 0.05, "power switch jumps {jump:.4}");
    }

    #[test]
    fn moving_the_controls_does_not_click() {
        // A smooth tone with a drive that climbs a dB every 128 samples, and a mix that falls at the same time.
        let frames = 48_000usize;
        let input = Stereo::from_mono(sine(220.0, 0.25, frames, RATE));
        let mut out = input.clone();
        let mut dsp = ClipPro::new(RATE);
        dsp.prepare(RATE);
        dsp.reset();
        let mut at = 0usize;
        while at < frames {
            let to = (at + 128).min(frames);
            let step = (at / 128) as i32;
            let drive = (step % 241).min(240);
            let mix = (100 - (step / 3).min(100)).max(0);
            let mut s = steps(&[("curve", "Soft"), ("auto", "On")]);
            s[P_DRIVE] = drive;
            s[P_MIX] = mix;
            let params = ParamView { steps: &s, defs: &PARAMS };
            let mut cx = ProcessCtx {
                params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[],
                telemetry: &aq_suite::core::NoTelemetry, sample: at as u64,
            };
            let (left, right) = (&mut out.l[at..to], &mut out.r[at..to]);
            dsp.process(left, right, &mut cx);
            at = to;
        }
        let step = out.l.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
        // A 220 Hz tone at 0.25 has a natural slope of 0.007; a smoothed drive never jumps past 0.05.
        assert!(step < 0.05, "largest jump {step:.4}");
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
    fn dragging_the_knee_and_the_crossover_moves_them_and_is_one_gesture_each() {
        use aq_ui::lemon_small_fx::editor::{Btn, Extension, Mods};
        let binding = aq_ui::AqBinding::new(&AQ, aq_ui::AqPresetBank::from_entries(&AQ, PRESETS));
        let (w, h) = AQ.size.dims();
        let mut c = os_ui::Canvas::new(w, h, 1.0).unwrap();
        let _ = binding.editor.render_view(&mut c, &binding.model());
        assert!(binding.editor.render_issues().is_empty(), "{:?}", binding.editor.render_issues());
        let plot = binding.editor.frame().plot.unwrap();
        let (r, right) = panels(plot);
        let s = stripe(right);
        let host = std::sync::Arc::new(Host::default());
        let context: std::sync::Arc<dyn aq_suite::nih_plug::prelude::GuiContext> = host.clone();
        let mods = Mods { ctrl: false, shift: false, alt: false };
        // The knee starts at 8 dB; drag it left to 12 dB.
        let db = PARAMS[P_DRIVE].value(binding.params.v(P_DRIVE));
        let gain = 10f32.powf(db / 20.0);
        let (hx, hy) = drive_point(r, 0, db, evened(0, gain));
        let target = at(r, drive_x(12.0), evened(0, 10f32.powf(12.0 / 20.0))).0;
        assert!(binding.editor.down(hx, hy, Btn::Left, mods, false, Some(&context)));
        for k in 1..=8 {
            binding.editor.moved(hx + (target - hx) * k as f32 / 8.0, hy);
        }
        binding.editor.up(Btn::Left, Some(&context));
        let now = PARAMS[P_DRIVE].value(binding.params.v(P_DRIVE));
        assert!((now - 12.0).abs() < 0.3, "drive {now}");
        let heard: Vec<usize> = host.0.iter().map(|n| n.load(std::sync::atomic::Ordering::Relaxed)).collect();
        assert!(heard[0] == 1 && heard[2] == 1, "drive gesture: {heard:?}");
        // The crossover marker starts at 160 Hz; drag it to 1 kHz.
        let cx = split_x(s, PARAMS[P_CROSS].value(binding.params.v(P_CROSS)));
        let cy = split_y(s);
        let tx = split_x(s, 1_000.0);
        assert!(binding.editor.down(cx, cy, Btn::Left, mods, false, Some(&context)));
        for k in 1..=8 {
            binding.editor.moved(cx + (tx - cx) * k as f32 / 8.0, cy);
        }
        binding.editor.up(Btn::Left, Some(&context));
        let hz = PARAMS[P_CROSS].value(binding.params.v(P_CROSS));
        assert!((hz / 1_000.0 - 1.0).abs() < 0.05, "crossover {hz} Hz");
        let heard: Vec<usize> = host.0.iter().map(|n| n.load(std::sync::atomic::Ordering::Relaxed)).collect();
        assert!(heard[0] == 2 && heard[2] == 2, "both gestures: {heard:?}");
    }
}
