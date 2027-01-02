// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Tube Warmth: a dual-triode saturator with even and odd harmonics, bias, power-supply sag and a complementary
//! pre/de-emphasis, at 1× to 8× oversampling.
//!
//! Triode stages and the even/odd harmonic balance: Udo Zölzer (ed.), "DAFX: Digital Audio Effects", 2nd ed., Wiley,
//! 2011, ch. 5; the bias-shifted triode model and its sag follow F. Dempwolf and U. Zölzer, "A physically-motivated
//! triode model for circuit simulations", DAFx-11, 2011. Complementary pre/de-emphasis as in a tape or tube channel:
//! Zölzer, DAFX, ch. 7; oversampling: ch. 2. The interstage coupling is the trapezoidal state-variable high-pass of
//! A. Simper, "Linear trapezoidal integrated state variable filter", Cytomic, 2011.

use aq_dsp::color::{OversampleFactor, Oversampler};
use aq_dsp::math::DcBlocker;
use aq_suite::core::{readout, AqEffect, ParamView, ProcessCtx};
use aq_suite::machine;
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::{TEXT, TEXT_AXIS, TEXT_SECONDARY};
use aq_ui::control::{decibels, names, percent};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqMouse, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Font, Rect};

const P_DRIVE: usize = 1;
const P_HARM: usize = 2;
const P_BIAS: usize = 3;
const P_SAG: usize = 4;
const P_EMPH: usize = 5;
const P_OVER: usize = 6;
const P_MIX: usize = 7;
const P_OUTPUT: usize = 8;

pub const PARAMS: [Param; 9] = [
    power("bypass"),
    decibels("drive", "Drive", 0, 36, 12),
    percent("harmonics", "Harmonics", 0, 100, 35),
    percent("bias", "Bias", -100, 100, 0),
    percent("sag", "Sag", 0, 100, 30),
    decibels("emphasis", "Emphasis", 0, 12, 0),
    names("oversample", "Oversample", &["1×", "2×", "4×", "8×"], 2),
    percent("mix", "Mix", 0, 100, 100),
    decibels("output", "Output", -12, 12, 0),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("CURVE AND HARMONICS")
    .with_columns(4)
    .with_readouts(&[Readout::InLevel, Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &["drive", "bias"], act });

aq_ui::aq_spec! {
    name: "AQ Tube Warmth",
    short: "Tube Warmth",
    about: "Dual-triode saturator with even and odd harmonics, bias, sag and pre/de-emphasis with oversampling",
    category: "Color",
    family: Color,
    size: Standard,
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
    ("Clean Tube", &[("drive", "6"), ("harmonics", "20"), ("sag", "20")]),
    ("Warm Line", &[("drive", "12"), ("harmonics", "30"), ("bias", "5"), ("sag", "30"), ("emphasis", "2")]),
    ("Console Glue", &[("drive", "10"), ("harmonics", "45"), ("bias", "10"), ("sag", "40"), ("mix", "90")]),
    ("Even Sweet", &[("drive", "14"), ("harmonics", "70"), ("sag", "25")]),
    ("Odd Drive", &[("drive", "20"), ("harmonics", "0"), ("sag", "30")]),
    ("Biased Blues", &[("drive", "18"), ("harmonics", "20"), ("bias", "55"), ("sag", "35")]),
    ("Tape-Like", &[("drive", "14"), ("harmonics", "30"), ("emphasis", "6"), ("sag", "40"), ("output", "-0.5")]),
    ("Air and Grit", &[("drive", "16"), ("harmonics", "40"), ("bias", "10"), ("emphasis", "4"), ("sag", "20")]),
    ("Vocal Warmth", &[("drive", "12"), ("harmonics", "55"), ("bias", "20"), ("sag", "35"), ("mix", "85")]),
    ("Bass Tube", &[("drive", "18"), ("harmonics", "25"), ("bias", "15"), ("sag", "50"), ("output", "-0.5")]),
    ("Guitar Grit", &[("drive", "26"), ("harmonics", "30"), ("bias", "35"), ("sag", "30"), ("oversample", "8×"), ("mix", "80")]),
    ("Smooth Master", &[("drive", "8"), ("harmonics", "35"), ("sag", "45"), ("emphasis", "3")]),
    ("Driven Lead", &[("drive", "30"), ("harmonics", "45"), ("bias", "45"), ("sag", "40"), ("oversample", "8×"), ("mix", "75"), ("output", "-1.5")]),
    ("Clean Headroom", &[("drive", "2"), ("harmonics", "15"), ("sag", "10"), ("oversample", "8×")]),
    ("Fuzz Edge", &[("drive", "34"), ("harmonics", "65"), ("bias", "70"), ("sag", "20"), ("oversample", "8×"), ("mix", "70"), ("output", "-2")]),
    ("Sparkle", &[("drive", "10"), ("harmonics", "30"), ("bias", "-20"), ("sag", "20"), ("emphasis", "9")]),
];

// -------------------------------------------------------------------------------------------------------- the triode

/// One triode stage resting `b` away from its middle, with unity slope at the operating point and zero through zero.
#[inline]
fn triode(x: f32, b: f32) -> f32 {
    Stage::new(b).run(x)
}

/// A triode stage with its resting point worked out once: the audio thread only pays for one tangent per sample.
#[derive(Clone, Copy, Default)]
struct Stage {
    b: f32,
    rest: f32,
    inv: f32,
}

impl Stage {
    fn new(b: f32) -> Self {
        let b = if b.is_finite() { b.clamp(-1.2, 1.2) } else { 0.0 };
        let rest = b.tanh();
        Self { b, rest, inv: 1.0 / (1.0 - rest * rest).max(1e-5) }
    }
    #[inline]
    fn run(&self, x: f32) -> f32 {
        let x = if x.is_finite() { x.clamp(-16.0, 16.0) } else { 0.0 };
        ((x + self.b).tanh() - self.rest) * self.inv
    }
}

/// Two triodes in series with an interstage coupling that passes the AC: the static curve the window draws.
#[inline]
fn chain(x: f32, b1: f32, b2: f32) -> f32 {
    triode(0.9 * triode(x, b1), b2)
}

/// Gain that holds the level of a tone as loud as most music, so that drive changes the colour and not the volume.
fn evened(gain: f32, b1: f32, b2: f32) -> f32 {
    const N: usize = 32;
    const LOUD: f32 = 0.22;
    let (s1, s2) = (Stage::new(b1), Stage::new(b2));
    let (mut sum, mut square) = (0.0f32, 0.0f32);
    for i in 0..N {
        let x = gain * LOUD * (std::f32::consts::TAU * i as f32 / N as f32).sin();
        let y = s2.run(0.9 * s1.run(x));
        sum += y;
        square += y * y;
    }
    let mean = sum / N as f32;
    let rms = (square / N as f32 - mean * mean).max(1e-12).sqrt();
    LOUD * std::f32::consts::FRAC_1_SQRT_2 / rms
}

// ------------------------------------------------------------------------------------------------------- the window

fn panels(plot: Rect) -> (Rect, Rect) {
    let side = plot.h.min(plot.w * 0.42);
    let r = Rect::new(plot.x, plot.y, side, plot.h);
    let right = Rect::new(r.right() + 18.0, plot.y, (plot.right() - r.right() - 18.0).max(10.0), plot.h);
    (r, right)
}

fn at(r: Rect, x: f32, y: f32) -> (f32, f32) {
    (r.cx() + x.clamp(-1.2, 1.2) * r.w * 0.48, r.cy() - y.clamp(-1.5, 1.5) / 1.5 * r.h * 0.48)
}

fn drive_x(db: f32) -> f32 {
    10f32.powf(-db.clamp(0.0, 36.0) / 20.0).clamp(0.016, 1.0)
}

fn drive_db_at(x: f32) -> f32 {
    (-20.0 * x.clamp(0.016, 1.0).log10()).clamp(0.0, 36.0)
}

fn bias_track(r: Rect) -> (f32, f32, f32) {
    (r.right() - 16.0, r.y + 34.0, r.bottom() - 30.0)
}

fn bias_y(r: Rect, bias: f32) -> f32 {
    let (_, top, bottom) = bias_track(r);
    bottom - (bias.clamp(-1.0, 1.0) + 1.0) * 0.5 * (bottom - top)
}

fn drive_point(r: Rect, db: f32, bias: f32, harm: f32, back: f32) -> (f32, f32) {
    let x = drive_x(db);
    let (b1, b2) = (0.7 * bias, 0.9 * harm);
    at(r, x, back * chain(10f32.powf(db / 20.0) * x, b1, b2))
}

fn act(a: &mut AqAct) {
    let (r, right) = panels(a.plot);
    let _ = right;
    let value = |k: usize| PARAMS[k].value(a.model.plain(PARAMS[k].id).round() as i32);
    let db = value(P_DRIVE);
    let bias = value(P_BIAS) / 100.0;
    let harm = value(P_HARM) / 100.0;
    let back = evened(10f32.powf(db / 20.0), 0.7 * bias, 0.9 * harm);
    let (hx, hy) = drive_point(r, db, bias, harm, back);
    let (bx, by) = { let (x, _, _) = bias_track(r); (x, bias_y(r, bias)) };
    match a.mouse {
        AqMouse::Press { double } => {
            *a.hand = [-1; 4];
            if (a.x - hx).hypot(a.y - hy) < 15.0 {
                if double { a.set.push(("drive", PARAMS[P_DRIVE].start)); } else { *a.hand = [1, 0, 0, 0]; }
            } else if (a.x - bx).hypot(a.y - by) < 14.0 || (a.x - bx).abs() < 12.0 && a.y > r.y + 20.0 && a.y < r.bottom() - 18.0 {
                if double { a.set.push(("bias", PARAMS[P_BIAS].start)); } else { *a.hand = [2, 0, 0, 0]; }
            }
        }
        AqMouse::Drag => match a.hand[0] {
            1 => {
                let x = ((a.x - r.cx()) / (r.w * 0.48)).clamp(0.0, 1.0);
                a.set.push(("drive", (drive_db_at(x) * 10.0).round().clamp(0.0, 360.0) as i32));
            }
            2 => {
                let (_, top, bottom) = bias_track(r);
                let b = (((bottom - a.y) / (bottom - top)).clamp(0.0, 1.0) * 2.0 - 1.0).clamp(-1.0, 1.0);
                a.set.push(("bias", (b * 100.0).round().clamp(-100.0, 100.0) as i32 + 100));
            }
            _ => {}
        },
        AqMouse::Wheel(notches) => {
            if (a.x - bx).abs() < 16.0 && a.y > r.y + 16.0 {
                a.set.push(("bias", (a.model.plain("bias").round() as i32 + (notches * 6.0).round() as i32).clamp(0, 200)));
            } else if a.x < r.right() {
                a.set.push(("drive", (a.model.plain("drive").round() as i32 + (notches * 5.0).round() as i32).clamp(0, 360)));
            }
        }
        AqMouse::Release | AqMouse::Menu => {}
    }
}

fn draw(p: &mut AqPaint) {
    let (r, right) = panels(p.plot);
    let (accent, second, white) = (p.ink(p.accent), p.ink(p.secondary), Color::rgb(0xffffff));
    let db = p.value("drive");
    let bias = p.value("bias") / 100.0;
    let harm = p.value("harmonics") / 100.0;
    let g = 10f32.powf(db / 20.0);
    let (b1, b2) = (0.7 * bias, 0.9 * harm);
    let back = evened(g, b1, b2);
    let heard = p.telemetry.input_peaks();
    let out_heard = p.telemetry.output_peaks();
    let loud = heard.0.max(heard.1).clamp(0.0, 1.2);
    let out_loud = out_heard.0.max(out_heard.1).clamp(0.0, 1.2);
    let sag_db = p.telemetry.extra_readout(0).unwrap_or(0.0).max(0.0);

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
    let out = |x: f32| back * chain(g * x, b1, b2);
    let line = |from: f32, to: f32| -> Vec<(f32, f32)> {
        (0..=96).map(|i| {
            let x = from + (to - from) * i as f32 / 96.0;
            at(r, x, out(x))
        }).collect()
    };
    p.c.polyline(&line(-1.0, 1.0), 2.0, accent.with_alpha(125));
    if loud > 0.01 {
        p.c.polyline(&line(-loud, loud), 3.0, accent);
        let y = out(loud);
        let (x, yy) = at(r, loud, y);
        p.c.line(x, at(r, loud, 0.0).1, x, yy, 1.0, white.with_alpha(55));
        p.c.fill_circle(x, yy, 4.5, white);
        let (xn, yn) = at(r, -loud, -y);
        p.c.fill_circle(xn, yn, 2.6, white.with_alpha(110));
    }
    // The knee handle that sets the drive.
    let (hx, hy) = drive_point(r, db, bias, harm, back);
    let hot = !p.bypassed && (p.hand.is_some_and(|h| h[0] == 1) || (p.hand.is_none() && p.mouse.is_some_and(|m| (m.0 - hx).hypot(m.1 - hy) < 15.0)));
    if hot { p.c.fill_circle(hx, hy, 10.0, second.with_alpha(70)); }
    p.c.fill_circle(hx, hy, 6.2, second);
    p.c.fill_circle(hx, hy, 2.6, Color::rgb(0x0b0d11));
    // The bias fader, from -100 % at the bottom to +100 % at the top.
    let (bx, top, bottom) = bias_track(r);
    let by = bias_y(r, bias);
    p.c.line(bx, top, bx, bottom, 2.0, white.with_alpha(18));
    p.c.line(bx, r.cy(), bx, by, 2.0, accent.with_alpha(120));
    let bhot = !p.bypassed && (p.hand.is_some_and(|h| h[0] == 2) || (p.hand.is_none() && p.mouse.is_some_and(|m| (m.0 - bx).hypot(m.1 - by) < 14.0)));
    if bhot { p.c.fill_circle(bx, by, 9.5, second.with_alpha(70)); }
    p.c.fill_circle(bx, by, 5.6, second);
    p.c.fill_circle(bx, by, 2.4, Color::rgb(0x0b0d11));
    p.c.text(Font::new(11).bold(), r.x + 8.0, r.y + 6.0, TEXT, &format!("DRIVE {db:.1} dB"));
    p.c.text(Font::new(10), r.x + 8.0, r.y + 21.0, TEXT_AXIS, &format!("IN {loud:.2}  OUT {out_loud:.2}"));
    p.c.text_right(Font::new(9), r.right() - 8.0, r.bottom() - 17.0, TEXT_SECONDARY, &format!("BIAS {:+.0}", bias * 100.0));

    // Harmonics of a tone as loud as the sound, from the static two-triode chain.
    p.c.fill_rrect(right, 6.0, Color::rgb(0x0a0c10).with_alpha(150));
    // The machine, and what glows on it follows the sound.
    let photo = Rect::new(right.x + 8.0, right.y + 5.0, right.w * 0.60, right.h - 10.0);
    let body = machine::VALVES.within(photo, 0.0);
    machine::VALVES.add(p.c, body, if p.bypassed { 0.35 } else { 1.0 });
    if !p.bypassed { machine::VALVES.glow(p.c, body, 0.35 + 1.1 * loud.min(1.0)); }
    p.c.text_right(Font::new(10), right.right() - 8.0, right.y + 5.0, if sag_db > 0.05 { TEXT } else { TEXT_SECONDARY }, &format!("SAG -{sag_db:.1} dB"));
    let bars = Rect::new(photo.right() + 4.0, right.y + 22.0, right.right() - photo.right() - 8.0, right.h - 24.0);
    let (top, foot) = (bars.y + 4.0, bars.bottom() - 15.0);
    let span = (foot - top).max(4.0);
    for dbh in [-20.0f32, -40.0, -60.0] {
        let y = top + span * (-dbh / 60.0);
        p.c.line(bars.x + 6.0, y, bars.right() - 6.0, y, 1.0, white.with_alpha(14));
    }
    const N: usize = 128;
    let tone = loud.max(0.05);
    let wave: [f32; N] = std::array::from_fn(|i| back * chain(g * tone * (std::f32::consts::TAU * i as f32 / N as f32).sin(), b1, b2));
    let level = |k: usize| {
        let turn = |i: usize| std::f32::consts::TAU * (i * k % N) as f32 / N as f32;
        let (re, im) = wave.iter().enumerate().fold((0.0, 0.0), |(re, im), (i, v)| (re + v * turn(i).cos(), im + v * turn(i).sin()));
        re.hypot(im)
    };
    let first = level(1).max(1e-9);
    let each = (bars.w - 8.0) / 9.0;
    for k in 1..=9 {
        let dbh = 20.0 * (level(k) / first).max(1e-5).log10();
        let x = bars.x + 4.0 + (k - 1) as f32 * each;
        let h = ((dbh + 60.0) / 60.0).clamp(0.0, 1.0) * span;
        let ink = if k == 1 { white.with_alpha(70) } else if k % 2 == 0 { second } else { accent };
        if h > 0.5 { p.c.fill_rrect(Rect::new(x + each * 0.18, foot - h, each * 0.64, h), 2.0, ink); }
        p.c.text_center(Font::new(9), Rect::new(x, foot + 2.0, each, 12.0), TEXT_SECONDARY, &k.to_string());
    }
}

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;
/// Latency of the oversampled path and the aligned dry path: 0.42 ms at 48 kHz.
const LATE: usize = 20;
const LOUD: f32 = 0.22;

/// Smoothed complementary pre-emphasis high shelf: `y[n] = (1 + c) x[n] - c x[n-1]`.
#[derive(Clone, Copy, Default)]
struct Pre {
    c: f64,
    prev: f64,
}
impl Pre {
    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let x = if x.is_finite() { f64::from(x) } else { 0.0 };
        let y = (1.0 + self.c) * x - self.c * self.prev;
        self.prev = if x.abs() < 1e-30 { 0.0 } else { x };
        if y.is_finite() { y as f32 } else { 0.0 }
    }
}

/// Its exact inverse: `x[n] = (y[n] + c x[n-1]) / (1 + c)`.
#[derive(Clone, Copy, Default)]
struct De {
    c: f64,
    prev: f64,
}
impl De {
    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let x = if x.is_finite() { f64::from(x) } else { 0.0 };
        let y = (x + self.c * self.prev) / (1.0 + self.c);
        self.prev = if y.abs() < 1e-30 { 0.0 } else { y };
        if y.is_finite() { y as f32 } else { 0.0 }
    }
}

/// What one channel remembers at the oversampled rate: the DC the first triode's bias leaves behind.
#[derive(Clone, Copy, Default)]
struct Memory {
    couple: f32,
}

fn factor_of(step: i32) -> usize {
    match step.clamp(0, 3) {
        0 => 1,
        1 => 2,
        2 => 4,
        _ => 8,
    }
}

fn over_index(factor: usize) -> usize {
    match factor {
        2 => 0,
        4 => 1,
        _ => 2,
    }
}

pub struct TubeWarmth {
    rate: f32,
    over: [Oversampler; 3],
    memory: [Memory; 2],
    pre: [Pre; 2],
    de: [De; 2],
    pre_line: [[f32; LATE + 1]; 2],
    dry: [[f32; LATE + 1]; 2],
    centre: [DcBlocker; 2],
    at: usize,
    factor: usize,
    fade: f32,
    fresh: bool,
    gain: f32,
    harm: f32,
    bias: f32,
    sag: f32,
    emph: f32,
    back: f32,
    mix: f32,
    output: f32,
    env: f32,
    attack: f32,
    release: f32,
    couple_k: f32,
    sag_now: f32,
    stage1: Stage,
    stage2: Stage,
    since: usize,
}

impl TubeWarmth {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (0.015 * self.rate)).exp() };
        let to = |now: &mut f32, want: f32| *now += (want - *now) * glide;
        let (g_want, h_want, b_want) = (10f32.powf(p.f(P_DRIVE) / 20.0), p.f(P_HARM) / 100.0, p.f(P_BIAS) / 100.0);
        let changed = self.fresh || (g_want - self.gain).abs() > 1e-5 || (h_want - self.harm).abs() > 1e-5 || (b_want - self.bias).abs() > 1e-5;
        to(&mut self.gain, g_want);
        to(&mut self.harm, h_want);
        to(&mut self.bias, b_want);
        to(&mut self.sag, p.f(P_SAG) / 100.0);
        to(&mut self.emph, p.f(P_EMPH));
        to(&mut self.mix, p.f(P_MIX) / 100.0);
        to(&mut self.output, 10f32.powf(p.f(P_OUTPUT) / 20.0));
        let c = ((10f32.powf(self.emph / 20.0) - 1.0) * 0.5).clamp(0.0, 8.0) as f64;
        for k in 0..2 {
            self.pre[k].c = c;
            self.de[k].c = c;
        }
        // Level-match against the gain and operating points that are in force now, so nothing lags behind. While
        // everything stands still the match is already right and costs nothing.
        if changed {
            let (b1, b2) = (0.7 * self.bias, 0.9 * self.harm);
            self.back = evened(self.gain, b1, b2);
            self.stage1 = Stage::new(b1);
            self.stage2 = Stage::new(b2);
        }
        self.fresh = false;
    }

    fn reset_paths(&mut self) {
        self.over.iter_mut().for_each(Oversampler::reset);
        self.memory = Default::default();
        self.de = Default::default();
        self.centre.iter_mut().for_each(DcBlocker::reset);
        self.couple_k = 0.0;
    }
}

impl AqEffect for TubeWarmth {
    fn new(rate: f32) -> Self {
        TubeWarmth {
            rate,
            over: std::array::from_fn(|k| Oversampler::with_half_taps(OversampleFactor::ALL[k], 2, LATE)),
            memory: Default::default(),
            pre: Default::default(),
            de: Default::default(),
            pre_line: [[0.0; LATE + 1]; 2],
            dry: [[0.0; LATE + 1]; 2],
            centre: [DcBlocker::new(rate, 8.0); 2],
            at: 0,
            factor: 4,
            fade: 1.0,
            fresh: true,
            gain: 1.0,
            harm: 0.35,
            bias: 0.0,
            sag: 0.3,
            emph: 0.0,
            back: 1.0,
            mix: 1.0,
            output: 1.0,
            env: 0.0,
            attack: 1.0 - (-1.0 / (0.004 * rate)).exp(),
            release: 1.0 - (-1.0 / (0.14 * rate)).exp(),
            couple_k: 0.0,
            sag_now: 0.0,
            stage1: Stage::new(0.0),
            stage2: Stage::new(0.0),
            since: 0,
        }
    }

    fn reset(&mut self) {
        self.reset_paths();
        self.pre = Default::default();
        self.pre_line = [[0.0; LATE + 1]; 2];
        self.dry = [[0.0; LATE + 1]; 2];
        self.at = 0;
        (self.fade, self.fresh, self.since) = (1.0, true, 0);
        self.env = 0.0;
        self.sag_now = 0.0;
    }

    fn latency(&self) -> u32 {
        LATE as u32
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let factor_t = factor_of(p.i(P_OVER));
        if self.fresh { self.factor = factor_t; self.fade = 1.0; }
        let n = left.len().min(right.len());
        for i in 0..n {
            if self.since % STRIDE == 0 { self.follow(&p); }
            self.since += 1;
            let same = factor_t == self.factor;
            if !same || self.fade < 1.0 {
                let step = 1.0 / (0.004 * self.rate);
                self.fade = (self.fade + if same { step } else { -step }).clamp(0.0, 1.0);
                if self.fade <= 0.0 && !same {
                    self.factor = factor_t;
                    self.reset_paths();
                    let (b1, b2) = (0.7 * self.bias, 0.9 * self.harm);
                    self.back = evened(self.gain, b1, b2);
                }
            }
            let (x0, x1) = (left[i], right[i]);
            // Complementary pre-emphasis at the input rate.
            let pre = [self.pre[0].process(x0), self.pre[1].process(x1)];
            self.at = (self.at + 1) % (LATE + 1);
            self.pre_line[0][self.at] = pre[0];
            self.pre_line[1][self.at] = pre[1];
            self.dry[0][self.at] = x0;
            self.dry[1][self.at] = x1;
            let read = (self.at + 1) % (LATE + 1);
            let dry = [self.dry[0][read], self.dry[1][read]];
            // Power-supply sag: the harder it is driven, the lower the rail and the stage gain.
            let level = (self.gain * pre[0].abs().max(pre[1].abs()) * 0.5).min(1.0);
            let a = if level > self.env { self.attack } else { self.release };
            self.env += (level - self.env) * a;
            let factor = self.factor;
            let sag = 1.0 - 0.6 * self.sag * self.env;
            let g_eff = self.gain * sag;
            self.sag_now = if sag > 1e-6 { -20.0 * sag.log10() } else { 0.0 };
            let (s1_stage, s2_stage) = (self.stage1, self.stage2);
            if self.couple_k <= 0.0 {
                self.couple_k = 1.0 - (-std::f32::consts::TAU * 20.0 / (factor as f32 * self.rate)).exp();
            }
            let ck = self.couple_k;
            let (wet_l, wet_r) = if factor == 1 {
                let (u0, u1) = (self.pre_line[0][read], self.pre_line[1][read]);
                let [m0, m1] = &mut self.memory;
                let s1 = s1_stage.run(g_eff * u0);
                m0.couple += (s1 - m0.couple) * ck;
                let y0 = s2_stage.run(0.9 * (s1 - m0.couple));
                let s1 = s1_stage.run(g_eff * u1);
                m1.couple += (s1 - m1.couple) * ck;
                let y1 = s2_stage.run(0.9 * (s1 - m1.couple));
                (y0, y1)
            } else {
                let idx = over_index(factor);
                let (over, memory) = (&mut self.over[idx], &mut self.memory);
                let mut k = 0usize;
                over.process_stereo(g_eff * pre[0], g_eff * pre[1], |v| {
                    let c = (k / factor).min(1);
                    k += 1;
                    let m = &mut memory[c];
                    let s1 = s1_stage.run(v);
                    m.couple += (s1 - m.couple) * ck;
                    s2_stage.run(0.9 * (s1 - m.couple))
                })
            };
            let mut out = [0.0f32; 2];
            for (c, wet) in [wet_l, wet_r].into_iter().enumerate() {
                let y = self.centre[c].process(self.de[c].process(wet));
                let y = dry[c] + (y * self.back * self.fade - dry[c]) * self.mix;
                out[c] = y * self.output;
            }
            left[i] = if out[0].is_finite() { out[0] } else { 0.0 };
            right[i] = if out[1].is_finite() { out[1] } else { 0.0 };
        }
        cx.telemetry.readout(readout::EXTRA_1, self.sag_now);
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-tube-warmth";
    const VST3_ID: [u8; 16] = [0x53, 0xa0, 0x6e, 0x40, 0x9a, 0x98, 0xf1, 0x22, 0x2a, 0x5d, 0xd1, 0x62, 0x68, 0xec, 0x9c, 0x5e];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Distortion,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Distortion,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = TubeWarmth;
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
        run_effect::<TubeWarmth>(RATE, &PARAMS, &steps(settings), &input, 256, None)
    }

    fn tone(hz: f64, amp: f32) -> Stereo {
        Stereo::from_mono(sine(hz, amp, 96_000, RATE))
    }

    fn harmonic(settings: &[(&'static str, &'static str)], hz: f64, amp: f32, k: usize) -> f64 {
        let out = play(settings, tone(hz, amp)).l;
        20.0 * (level_at(&out[48_000..], hz * k as f64, RATE) / level_at(&out[48_000..], hz, RATE)).max(1e-9).log10()
    }

    #[test]
    fn gate1_tube_warmth() {
        let profile = FxProfile { latency_48k: LATE as u32, tail_s: 1.2, max_peak: 8.0, ..FxProfile::BASE };
        audit_effect::<TubeWarmth>("AQ Tube Warmth", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn a_triode_stage_is_zero_safe_and_slope_one_at_rest() {
        for b in [-1.2f32, -0.6, 0.0, 0.6, 1.2] {
            assert!(triode(0.0, b).abs() < 1e-6, "zero at {b}");
            for i in -20_000..20_000 {
                let x = i as f32 * 0.0005;
                let y = triode(x, b);
                assert!(y.is_finite(), "non-finite at {x} bias {b}");
            }
            let h = 1e-4;
            let slope = (triode(h, b) - triode(-h, b)) / (2.0 * h);
            assert!((slope - 1.0).abs() < 2e-3, "slope at {b}: {slope}");
        }
        assert!(triode(f32::NAN, 0.0).is_finite());
        // Without bias the stage is an odd function.
        for x in [0.1f32, 0.5, 1.3, 3.0] {
            assert!((triode(x, 0.0) + triode(-x, 0.0)).abs() < 1e-5);
        }
        // With bias it is not.
        assert!((triode(0.6, 0.8) + triode(-0.6, 0.8)).abs() > 0.2);
    }

    #[test]
    fn harmonics_and_bias_choose_even_and_odd() {
        let h = |harm: &'static str, bias: &'static str, drive: &'static str, k: usize| {
            harmonic(&[("harmonics", harm), ("bias", bias), ("drive", drive), ("sag", "0")], 500.0, 0.25, k)
        };
        // Odd only: neither stage biased.
        assert!(h("0", "0", "18", 2) < -42.0, "odd h2 {:.1}", h("0", "0", "18", 2));
        assert!(h("0", "0", "18", 3) > -32.0, "odd h3 {:.1}", h("0", "0", "18", 3));
        // Harmonics biases the second triode: even harmonics grow, odd ones stay.
        assert!(h("100", "0", "18", 2) > -30.0, "even h2 {:.1}", h("100", "0", "18", 2));
        assert!(h("100", "0", "18", 2) > h("0", "0", "18", 2) + 14.0);
        assert!(h("100", "0", "18", 3) > -36.0, "even h3 {:.1}", h("100", "0", "18", 3));
        // Bias moves the first triode off centre: even harmonics appear either way.
        assert!(h("0", "70", "18", 2) > h("0", "0", "18", 2) + 12.0, "bias +70 h2 {:.1}", h("0", "70", "18", 2));
        assert!((h("0", "70", "18", 2) - h("0", "-70", "18", 2)).abs() < 3.0, "bias sign {:.1} / {:.1}", h("0", "70", "18", 2), h("0", "-70", "18", 2));
    }

    #[test]
    fn drive_adds_harmonics() {
        for (harm, bias) in [("0", "0"), ("50", "30")] {
            let quiet = harmonic(&[("harmonics", harm), ("bias", bias), ("drive", "0"), ("sag", "0")], 700.0, 0.2, 3);
            let hot = harmonic(&[("harmonics", harm), ("bias", bias), ("drive", "24"), ("sag", "0")], 700.0, 0.2, 3);
            assert!(hot > quiet + 14.0, "{harm}/{bias}: {quiet:.1} -> {hot:.1}");
        }
    }

    #[test]
    fn sag_bends_loud_passages_and_recovers() {
        let settings = |sag: &'static str| -> Vec<(&'static str, &'static str)> {
            vec![("drive", "12"), ("harmonics", "0"), ("bias", "0"), ("sag", sag), ("emphasis", "0")]
        };
        let rms_of = |sag: &'static str, amp: f32| {
            let v = settings(sag);
            let s: &'static [(&str, &str)] = Box::leak(v.into_boxed_slice());
            let out = play(s, tone(300.0, amp)).l;
            rms(&out[60_000..]) as f32
        };
        // A loud tone is turned down more with sag than without.
        let (loud0, loud1) = (rms_of("0", 0.6), rms_of("100", 0.6));
        assert!(20.0 * (loud1 / loud0).log10() < -2.0, "loud sag {:.2} dB", 20.0 * (loud1 / loud0).log10());
        // A quiet tone is almost untouched.
        let (quiet0, quiet1) = (rms_of("0", 0.03), rms_of("100", 0.03));
        assert!((20.0 * (quiet1 / quiet0).log10()).abs() < 0.6, "quiet sag {:.2} dB", 20.0 * (quiet1 / quiet0).log10());
        // After a burst the gain comes back slowly: the release is audible.
        let n = 96_000usize;
        let mut input = vec![0.0f32; n];
        let burst = 24_000usize;
        for (i, x) in input.iter_mut().enumerate() {
            let a = if i < burst { 0.6 } else { 0.03 };
            *x = a * (std::f32::consts::TAU * 300.0 * i as f32 / RATE).sin();
        }
        let stereo = Stereo::from_mono(input);
        let early = |sag: &'static str| {
            let v = settings(sag);
            let s: &'static [(&str, &str)] = Box::leak(v.into_boxed_slice());
            let out = play(s, stereo.clone()).l;
            let w = |a: usize, b: usize| rms(&out[a..b]);
            // 20..70 ms after the burst, against 400..500 ms after it.
            w(burst + 960, burst + 3_360) / w(burst + 19_200, burst + 24_000).max(1e-9)
        };
        assert!(20.0 * early("100").log10() < -1.5, "recovery {:.2} dB", 20.0 * early("100").log10());
        assert!((20.0 * early("0").log10()).abs() < 0.2, "flat recovery {:.2} dB", 20.0 * early("0").log10());
    }

    #[test]
    fn pre_and_de_emphasis_cancel_until_the_tube_bends() {
        // Small signal: the shelf before and its inverse after cancel at every frequency.
        let gain_at = |hz: f64, emph: &'static str| {
            let s: &'static [(&str, &str)] = Box::leak(Box::new([("drive", "0"), ("harmonics", "0"), ("bias", "0"), ("sag", "0"), ("emphasis", emph)]));
            let out = play(s, tone(hz, 0.01)).l;
            level_at(&out[48_000..], hz, RATE) / 0.01
        };
        for hz in [200.0, 1_000.0, 4_000.0, 10_000.0] {
            let (flat, shaped) = (gain_at(hz, "0"), gain_at(hz, "12"));
            assert!((20.0 * (shaped / flat).log10()).abs() < 0.25, "at {hz}: {:.2} dB", 20.0 * (shaped / flat).log10());
        }
        // Driven: the highs enter the tube hotter and are turned back down after, so they compress more than the
        // lows while the small-signal balance stays flat (checked above).
        let gain = |hz: f64, emph: &'static str| {
            let s: &'static [(&str, &str)] = Box::leak(Box::new([("drive", "18"), ("harmonics", "0"), ("bias", "0"), ("sag", "0"), ("emphasis", emph)]));
            let out = play(s, tone(hz, 0.2)).l;
            level_at(&out[48_000..], hz, RATE) / 0.2
        };
        let tilt = |emph: &'static str| 20.0 * (gain(4_000.0, emph) / gain(300.0, emph)).log10();
        assert!(tilt("12") < tilt("0") - 1.0, "emphasis tilt {:.2} dB vs {:.2} dB", tilt("12"), tilt("0"));
        assert!((20.0 * (gain(300.0, "12") / gain(300.0, "0")).log10()).abs() < 0.4, "low end moved");
    }

    #[test]
    fn oversampling_keeps_the_alias_of_a_high_tone_away() {
        let alias = |factor: &'static str| {
            let s: &'static [(&str, &str)] = Box::leak(Box::new([("drive", "18"), ("harmonics", "0"), ("bias", "0"), ("sag", "0"), ("oversample", factor)]));
            let out = play(s, tone(15_000.0, 0.25)).l;
            let at = &out[48_000..];
            20.0 * (level_at(at, 3_000.0, RATE) / level_at(at, 15_000.0, RATE)).max(1e-12).log10()
        };
        let (one, two, four, eight) = (alias("1×"), alias("2×"), alias("4×"), alias("8×"));
        assert!(one > -40.0, "1× alias {one:.1}");
        assert!(two < one - 6.0, "2× alias {two:.1} vs {one:.1}");
        assert!(four < -55.0, "4× alias {four:.1}");
        assert!(eight < -65.0, "8× alias {eight:.1}");
    }

    #[test]
    fn mix_blends_the_dry_and_the_processed_sound() {
        let input = tone(700.0, 0.3);
        let base = &[("drive", "18"), ("harmonics", "40"), ("bias", "30"), ("emphasis", "4")];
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
            let s: &'static [(&str, &str)] = Box::leak(Box::new([("drive", "12"), ("output", out)]));
            rms(&play(s, input.clone()).l[24_000..])
        };
        let base = level("0");
        assert!((20.0 * (level("6") / base).log10() - 6.0).abs() < 0.05);
        assert!((20.0 * (level("-6") / base).log10() + 6.0).abs() < 0.05);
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
        let tail = out.l[4_096 + 12_000..].iter().chain(&out.r[4_096 + 12_000..]).fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(tail < 1e-6, "after the burst: {tail:.2e}");
    }

    #[test]
    fn bypass_is_exact_and_the_power_switch_does_not_click() {
        let a = aq_suite::runtime::audit_bypass::<Plugin>().expect("AQ Tube Warmth bypass/PDC");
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
        let frames = 48_000usize;
        let input = Stereo::from_mono(sine(220.0, 0.25, frames, RATE));
        let mut out = input.clone();
        let mut dsp = TubeWarmth::new(RATE);
        dsp.prepare(RATE);
        dsp.reset();
        let tri = |k: i32, span: i32| -> i32 {
            let p = 2 * span;
            let x = k % p;
            if x <= span { x } else { p - x }
        };
        let mut at = 0usize;
        while at < frames {
            let to = (at + 128).min(frames);
            let k = (at / 128) as i32;
            let mut s = steps(&[("drive", "12"), ("harmonics", "35")]);
            s[P_DRIVE] = tri(k, 360);
            s[P_HARM] = tri(k, 100);
            s[P_BIAS] = tri(k, 200);
            s[P_SAG] = tri(k, 100);
            s[P_EMPH] = tri(k, 120);
            s[P_MIX] = tri(k, 100);
            let params = ParamView { steps: &s, defs: &PARAMS };
            let mut cx = ProcessCtx {
                params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[],
                telemetry: &aq_suite::core::NoTelemetry, sample: at as u64,
            };
            dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
            at = to;
        }
        let step = out.l.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
        assert!(step < 0.06, "largest jump {step:.4}");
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
    fn dragging_the_drive_and_bias_moves_them_and_is_one_gesture_each() {
        use aq_ui::lemon_small_fx::editor::{Btn, Extension, Mods};
        let binding = aq_ui::AqBinding::new(&AQ, aq_ui::AqPresetBank::from_entries(&AQ, PRESETS));
        let (w, h) = AQ.size.dims();
        let mut c = os_ui::Canvas::new(w, h, 1.0).unwrap();
        let _ = binding.editor.render_view(&mut c, &binding.model());
        assert!(binding.editor.render_issues().is_empty(), "{:?}", binding.editor.render_issues());
        let plot = binding.editor.frame().plot.unwrap();
        let (r, _) = panels(plot);
        let host = std::sync::Arc::new(Host::default());
        let context: std::sync::Arc<dyn aq_suite::nih_plug::prelude::GuiContext> = host.clone();
        let mods = Mods { ctrl: false, shift: false, alt: false };
        let db = PARAMS[P_DRIVE].value(binding.params.v(P_DRIVE));
        let harm = PARAMS[P_HARM].value(binding.params.v(P_HARM)) / 100.0;
        let bias0 = PARAMS[P_BIAS].value(binding.params.v(P_BIAS)) / 100.0;
        let g = 10f32.powf(db / 20.0);
        let (hx, hy) = drive_point(r, db, bias0, harm, evened(g, 0.7 * bias0, 0.9 * harm));
        let tx = at(r, drive_x(6.0), 0.0).0;
        assert!(binding.editor.down(hx, hy, Btn::Left, mods, false, Some(&context)));
        for k in 1..=8 { binding.editor.moved(hx + (tx - hx) * k as f32 / 8.0, hy); }
        binding.editor.up(Btn::Left, Some(&context));
        let now = PARAMS[P_DRIVE].value(binding.params.v(P_DRIVE));
        assert!((now - 6.0).abs() < 0.3, "drive {now}");
        let (bx, _, _) = bias_track(r);
        let by = bias_y(r, bias0);
        let ty = bias_y(r, 0.6);
        assert!(binding.editor.down(bx, by, Btn::Left, mods, false, Some(&context)));
        for k in 1..=6 { binding.editor.moved(bx, by + (ty - by) * k as f32 / 6.0); }
        binding.editor.up(Btn::Left, Some(&context));
        let nb = PARAMS[P_BIAS].value(binding.params.v(P_BIAS));
        assert!((nb - 60.0).abs() < 1.5, "bias {nb}");
        let heard: Vec<usize> = host.0.iter().map(|n| n.load(std::sync::atomic::Ordering::Relaxed)).collect();
        assert!(heard[0] == 2 && heard[2] == 2, "two gestures: {heard:?}");
    }
}
