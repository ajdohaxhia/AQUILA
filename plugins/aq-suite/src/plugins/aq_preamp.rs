// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Preamp: a mic and line preamp with four topologies (valve, class A, transformer and FET), automatic
//! gain-match, pad, polarity, tone, mix and output.
//!
//! The valve and transistor curves follow the static transfer models of Udo Zölzer (ed.), "DAFX: Digital Audio
//! Effects", 2nd ed., Wiley, 2011, ch. 5; the transformer model saturates the lows through a magnetic core as in
//! J. D. Reiss and A. McPherson, "Audio Effects: Theory, Implementation and Application", CRC Press, 2014, ch. 5.
//! Oversampling for the nonlinear stages: Zölzer, DAFX, ch. 2. Tone uses the trapezoidal state-variable filter of
//! A. Simper, "Linear trapezoidal integrated state variable filter", Cytomic, 2011.

use aq_dsp::color::{OversampleFactor, Oversampler};
use aq_dsp::filter::Svf;
use aq_dsp::math::DcBlocker;
use aq_suite::core::{AqEffect, ParamView, ProcessCtx};
use aq_suite::machine;
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::{TEXT, TEXT_AXIS, TEXT_SECONDARY};
use aq_ui::control::{decibels, names, percent, switch};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqMouse, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Font, Rect};

const P_MODEL: usize = 1;
const P_GAIN: usize = 2;
const P_BIAS: usize = 3;
const P_AUTO: usize = 4;
const P_PAD: usize = 5;
const P_POLARITY: usize = 6;
const P_TONE: usize = 7;
const P_MIX: usize = 8;
const P_OUTPUT: usize = 9;

pub const PARAMS: [Param; 10] = [
    power("bypass"),
    names("model", "Model", &["Valve", "Class A", "Transformer", "FET"], 0),
    decibels("gain", "Gain", 0, 36, 18),
    percent("bias", "Bias", 0, 100, 30),
    switch("auto", "Auto Gain", true),
    names("pad", "Pad", &["0 dB", "-6 dB", "-12 dB", "-20 dB"], 0),
    names("polarity", "Polarity", &["Normal", "Invert"], 0),
    percent("tone", "Tone", -100, 100, 0),
    percent("mix", "Mix", 0, 100, 100),
    decibels("output", "Output", -12, 12, 0),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("CURVE AND HARMONICS")
    .with_columns(6)
    .with_readouts(&[Readout::InLevel, Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &["gain", "bias"], act });

aq_ui::aq_spec! {
    name: "AQ Preamp",
    short: "Preamp",
    about: "Multi-topology mic and line preamp with valve, class-A, transformer and FET models, auto gain-match, pad and polarity",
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
    ("Clean Line", &[("gain", "4"), ("bias", "25")]),
    ("Tube Console", &[("gain", "14"), ("bias", "40"), ("tone", "-15")]),
    ("Warm Bass DI", &[("model", "Transformer"), ("gain", "16"), ("bias", "20"), ("tone", "-10")]),
    ("Iron Lows", &[("model", "Transformer"), ("gain", "24"), ("bias", "50"), ("mix", "80")]),
    ("Class A Vocal", &[("model", "Class A"), ("gain", "16"), ("bias", "35"), ("tone", "10")]),
    ("Single Ended Drive", &[("model", "Class A"), ("gain", "28"), ("bias", "70"), ("mix", "80")]),
    ("FET Punch", &[("model", "FET"), ("gain", "18"), ("bias", "20"), ("tone", "15")]),
    ("Tight FET", &[("model", "FET"), ("gain", "28"), ("bias", "65"), ("output", "-2.2")]),
    ("Fat Snare", &[("model", "Transformer"), ("gain", "26"), ("bias", "60"), ("mix", "70"), ("output", "-0.5")]),
    ("Soft Mic", &[("gain", "24"), ("bias", "55"), ("mix", "85")]),
    ("Airy Preamp", &[("model", "Class A"), ("gain", "10"), ("bias", "10"), ("tone", "35")]),
    ("Dark Ribbon", &[("model", "Transformer"), ("gain", "20"), ("bias", "20"), ("tone", "-45"), ("output", "-1.8")]),
    ("Overdriven Lead", &[("gain", "32"), ("bias", "65"), ("mix", "70"), ("output", "-1")]),
    ("Pad Line", &[("pad", "-12 dB"), ("gain", "24"), ("bias", "30")]),
    ("Inverted Bus", &[("polarity", "Invert"), ("model", "FET"), ("gain", "8"), ("bias", "25"), ("mix", "85")]),
    ("Clean Gain", &[("model", "FET"), ("gain", "6"), ("bias", "10"), ("pad", "-6 dB")]),
];

// -------------------------------------------------------------------------------------------------------- the curves

/// A hyperbolic tangent that rests `b` away from its middle, with unity slope at the operating point.
#[inline]
fn leaning(x: f32, b: f32) -> f32 {
    let rest = b.tanh();
    ((x + b).tanh() - rest) / (1.0 - rest * rest).max(1e-6)
}

/// Straight for longer than a tangent, then round.
#[inline]
fn round(x: f32, top: f32) -> f32 {
    let a = (x / top).powi(2);
    x / (1.0 + a * a).sqrt().sqrt()
}

/// The lows that fill a transformer's iron: saturated early, with the operating point adding even harmonics.
#[inline]
fn iron(x: f32, bias: f32) -> f32 {
    round(1.5 * x, 1.5) / 1.5 + 0.08 * bias * (1.0 - 1.0 / (1.0 + x * x))
}

/// What is above the lows in a transformer: almost straight for much longer.
#[inline]
fn clean(x: f32) -> f32 {
    round(0.5 * x, 4.0) / 0.5
}

/// One half of a single-ended (class A) stage: an exponential knee up, a steeper one down.
#[inline]
fn single(x: f32) -> f32 {
    if x >= 0.0 { 1.0 - (-x.min(30.0)).exp() } else { ((1.6 * x.max(-30.0)).exp() - 1.0) / 1.6 }
}

#[inline]
fn slope(x: f32) -> f32 {
    if x >= 0.0 { (-x.min(30.0)).exp() } else { (1.6 * x.max(-30.0)).exp() }
}

/// The static transfer of each topology, normalised to a small-signal slope of one and passing zero.
#[inline]
fn curve(model: i32, x: f32, bias: f32) -> f32 {
    let x = if x.is_finite() { x.clamp(-16.0, 16.0) } else { 0.0 };
    match model {
        0 => leaning(0.75 * leaning(0.9 * x, 0.8 * bias), -0.45 * bias) / (0.75 * 0.9),
        1 => {
            let b = 0.4 + 0.5 * bias;
            (single(x + b) - single(b)) / slope(b).max(0.05)
        }
        2 => 0.3 * iron(x, bias) + 0.7 * clean(x),
        3 => {
            let b = 0.5 * bias;
            let base = if x >= 0.0 { round(x, 0.85) } else { round(x * (1.0 + 0.6 * b), 0.85) / (1.0 + 0.6 * b) };
            base + 0.08 * bias * (1.0 - 1.0 / (1.0 + x * x))
        }
        _ => x.tanh(),
    }
}

/// Gain that holds the level of a tone as loud as most music, so that Gain changes the colour and not the volume.
fn evened(model: i32, gain: f32, bias: f32) -> f32 {
    const N: usize = 64;
    const LOUD: f32 = 0.22;
    let (mut sum, mut square) = (0.0f32, 0.0f32);
    for i in 0..N {
        let x = gain * LOUD * (std::f32::consts::TAU * i as f32 / N as f32).sin();
        let y = curve(model, x, bias);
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
    (r.cx() + x.clamp(-1.2, 1.2) * r.w * 0.48, r.cy() - y.clamp(-1.4, 1.4) / 1.4 * r.h * 0.48)
}

fn drive_x(db: f32) -> f32 {
    10f32.powf(-db.clamp(0.0, 36.0) / 20.0).clamp(0.02, 1.0)
}

fn drive_db_at(x: f32) -> f32 {
    (-20.0 * x.clamp(0.02, 1.0).log10()).clamp(0.0, 36.0)
}

fn bias_track(r: Rect) -> (f32, f32, f32) {
    (r.right() - 16.0, r.y + 30.0, r.bottom() - 28.0)
}

fn bias_y(r: Rect, bias: f32) -> f32 {
    let (_, top, bottom) = bias_track(r);
    bottom - bias.clamp(0.0, 1.0) * (bottom - top)
}

fn pad_lin(step: i32) -> f32 {
    match step.clamp(0, 3) {
        0 => 1.0,
        1 => 10f32.powf(-6.0 / 20.0),
        2 => 10f32.powf(-12.0 / 20.0),
        _ => 10f32.powf(-20.0 / 20.0),
    }
}

fn drive_point(r: Rect, model: i32, db: f32, bias: f32, pad: f32, back: f32) -> (f32, f32) {
    let x = drive_x(db);
    at(r, x, back * curve(model, 10f32.powf(db / 20.0) * pad * x, bias))
}

fn act(a: &mut AqAct) {
    let (r, right) = panels(a.plot);
    let _ = right;
    let value = |k: usize| PARAMS[k].value(a.model.plain(PARAMS[k].id).round() as i32);
    let model = a.model.plain("model").round() as i32;
    let db = value(P_GAIN);
    let bias = a.model.plain("bias") / 100.0;
    let pad = pad_lin(a.model.plain("pad").round() as i32);
    let back = if a.model.plain("auto") > 0.5 { evened(model, 10f32.powf(db / 20.0) * pad, bias) } else { 1.0 };
    let (hx, hy) = drive_point(r, model, db, bias, pad, back);
    let (bx, by) = { let (x, _, _) = bias_track(r); (x, bias_y(r, bias)) };
    match a.mouse {
        AqMouse::Press { double } => {
            *a.hand = [-1; 4];
            if (a.x - hx).hypot(a.y - hy) < 15.0 {
                if double { a.set.push(("gain", PARAMS[P_GAIN].start)); } else { *a.hand = [1, 0, 0, 0]; }
            } else if (a.x - bx).hypot(a.y - by) < 14.0 || (a.x - bx).abs() < 12.0 && a.y > r.y + 20.0 && a.y < r.bottom() - 18.0 {
                if double { a.set.push(("bias", PARAMS[P_BIAS].start)); } else { *a.hand = [2, 0, 0, 0]; }
            }
        }
        AqMouse::Drag => match a.hand[0] {
            1 => {
                let x = ((a.x - r.cx()) / (r.w * 0.48)).clamp(0.0, 1.0);
                a.set.push(("gain", (drive_db_at(x) * 10.0).round().clamp(0.0, 360.0) as i32));
            }
            2 => {
                let (_, top, bottom) = bias_track(r);
                let b = ((bottom - a.y) / (bottom - top)).clamp(0.0, 1.0);
                a.set.push(("bias", (b * 100.0).round().clamp(0.0, 100.0) as i32));
            }
            _ => {}
        },
        AqMouse::Wheel(notches) => {
            if (a.x - bx).abs() < 16.0 && a.y > r.y + 16.0 {
                a.set.push(("bias", (a.model.plain("bias").round() as i32 + (notches * 3.0).round() as i32).clamp(0, 100)));
            } else if a.x < r.right() {
                a.set.push(("gain", (a.model.plain("gain").round() as i32 + (notches * 5.0).round() as i32).clamp(0, 360)));
            }
        }
        AqMouse::Release | AqMouse::Menu => {}
    }
}

fn draw(p: &mut AqPaint) {
    let (r, right) = panels(p.plot);
    let (accent, second, white) = (p.ink(p.accent), p.ink(p.secondary), Color::rgb(0xffffff));
    let model = p.plain("model").round() as i32;
    let db = p.value("gain");
    let bias = p.value("bias") / 100.0;
    let pad = pad_lin(p.plain("pad").round() as i32);
    let g_eff = 10f32.powf(db / 20.0) * pad;
    let auto = p.plain("auto") > 0.5;
    let back = if auto { evened(model, g_eff, bias) } else { 1.0 };
    let heard = p.telemetry.input_peaks();
    let out_heard = p.telemetry.output_peaks();
    let loud = heard.0.max(heard.1).clamp(0.0, 1.2);
    let out_loud = out_heard.0.max(out_heard.1).clamp(0.0, 1.2);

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
    let out = |x: f32| back * curve(model, g_eff * x, bias);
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
    // The knee handle that sets the gain.
    let (hx, hy) = drive_point(r, model, db, bias, pad, back);
    let hot = !p.bypassed && (p.hand.is_some_and(|h| h[0] == 1) || (p.hand.is_none() && p.mouse.is_some_and(|m| (m.0 - hx).hypot(m.1 - hy) < 15.0)));
    if hot { p.c.fill_circle(hx, hy, 10.0, second.with_alpha(70)); }
    p.c.fill_circle(hx, hy, 6.2, second);
    p.c.fill_circle(hx, hy, 2.6, Color::rgb(0x0b0d11));
    // The bias fader.
    let (bx, top, bottom) = bias_track(r);
    let by = bias_y(r, bias);
    p.c.line(bx, top, bx, bottom, 2.0, white.with_alpha(18));
    p.c.line(bx, r.cy(), bx, by, 2.0, accent.with_alpha(120));
    let bhot = !p.bypassed && (p.hand.is_some_and(|h| h[0] == 2) || (p.hand.is_none() && p.mouse.is_some_and(|m| (m.0 - bx).hypot(m.1 - by) < 14.0)));
    if bhot { p.c.fill_circle(bx, by, 9.5, second.with_alpha(70)); }
    p.c.fill_circle(bx, by, 5.6, second);
    p.c.fill_circle(bx, by, 2.4, Color::rgb(0x0b0d11));
    p.c.text(Font::new(11).bold(), r.x + 8.0, r.y + 6.0, TEXT, &format!("GAIN {db:.1} dB"));
    let names = ["VALVE", "CLASS A", "TRANSFORMER", "FET"];
    p.c.text_right(Font::new(10).bold(), r.right() - 8.0, r.y + 7.0, accent, names[model.clamp(0, 3) as usize]);
    p.c.text(Font::new(9), bx - 34.0, r.bottom() - 17.0, TEXT_SECONDARY, &format!("BIAS {:.0}%", bias * 100.0));

    // Harmonics of a tone as loud as the sound.
    p.c.fill_rrect(right, 6.0, Color::rgb(0x0a0c10).with_alpha(150));
    // The machine, and what glows on it follows the sound.
    let body = machine::PREAMP.within(Rect::new(right.x + 6.0, right.y + 4.0, right.w - 12.0, right.h - 64.0), 0.0);
    machine::PREAMP.add(p.c, body, if p.bypassed { 0.35 } else { 1.0 });
    if !p.bypassed { machine::PREAMP.glow(p.c, body, if model == 0 { 0.2 + 0.9 * loud.min(1.0) } else { 0.0 }); }
    machine::PREAMP_DIAL.lean(p.c, body, machine::loud(20.0 * out_loud.max(1e-4).log10()));
    let bars = Rect::new(right.x, right.bottom() - 60.0, right.w, 60.0);
    let (top, foot) = (bars.y + 4.0, bars.bottom() - 15.0);
    let span = (foot - top).max(4.0);
    for dbh in [-20.0f32, -40.0, -60.0] {
        let y = top + span * (-dbh / 60.0);
        p.c.line(bars.x + 6.0, y, bars.right() - 6.0, y, 1.0, white.with_alpha(14));
    }
    const N: usize = 128;
    let tone = loud.max(0.05);
    let wave: [f32; N] = std::array::from_fn(|i| back * curve(model, g_eff * tone * (std::f32::consts::TAU * i as f32 / N as f32).sin(), bias));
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
        let h = ((dbh + 60.0) / 60.0).clamp(0.0, 1.0) * span;
        let ink = if k == 1 { white.with_alpha(70) } else if k % 2 == 0 { second } else { accent };
        if h > 0.5 { p.c.fill_rrect(Rect::new(x + each * 0.18, foot - h, each * 0.64, h), 2.0, ink); }
        p.c.text_center(Font::new(9), Rect::new(x, foot + 2.0, each, 12.0), TEXT_SECONDARY, &k.to_string());
    }
}

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;
/// How much faster than the song the nonlinearity runs: its curves are steep, and at twice the rate the high notes still folded back.
const OVER: usize = 8;
/// Latency of the oversampled nonlinearity and of the aligned dry path: 0.42 ms at 48 kHz.
const LATE: usize = 20;

#[derive(Clone, Copy, Default)]
struct Poles {
    iron: f32,
}

/// What one channel remembers at the faster rate: the lows that fill a transformer's iron.
#[derive(Clone, Copy, Default)]
struct Memory {
    low: f32,
}

impl Memory {
    #[inline]
    fn bend(&mut self, model: i32, x: f32, bias: f32, k: &Poles) -> f32 {
        match model {
            2 => {
                self.low += (x - self.low) * k.iron;
                let high = x - self.low;
                iron(self.low, bias) + clean(high)
            }
            _ => curve(model, x, bias),
        }
    }
}

pub struct Preamp {
    rate: f32,
    over: Oversampler,
    memory: [Memory; 2],
    poles: Poles,
    dry: [[f32; LATE + 1]; 2],
    at: usize,
    centre: [DcBlocker; 2],
    tone: [Svf; 2],
    model: i32,
    fade: f32,
    fresh: bool,
    in_gain: f32,
    pol: f32,
    bias: f32,
    even_now: f32,
    auto_mix: f32,
    auto_step: f32,
    lean: f32,
    mix: f32,
    output: f32,
    since: usize,
}

impl Preamp {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (0.015 * self.rate)).exp() };
        let to = |now: &mut f32, want: f32| *now += (want - *now) * glide;
        let pad = pad_lin(p.i(P_PAD));
        let g = 10f32.powf(p.f(P_GAIN) / 20.0);
        to(&mut self.in_gain, g * pad);
        to(&mut self.pol, if p.i(P_POLARITY) == 1 { -1.0 } else { 1.0 });
        to(&mut self.bias, p.f(P_BIAS) / 100.0);
        // The gain-match follows the gain that is really applied now: no lag when gain or polarity moves.
        // It always has a value for the current stage; Auto Gain itself is ramped sample by sample below.
        if self.fresh {
            self.auto_mix = if p.on(P_AUTO) { 1.0 } else { 0.0 };
        }
        self.even_now = evened(self.model, self.in_gain.abs(), self.bias);
        to(&mut self.lean, p.f(P_TONE) / 100.0);
        to(&mut self.mix, p.f(P_MIX) / 100.0);
        to(&mut self.output, 10f32.powf(p.f(P_OUTPUT) / 20.0));
        self.fresh = false;
    }
}

impl AqEffect for Preamp {
    fn new(rate: f32) -> Self {
        let pole = |hz: f32| 1.0 - (-std::f32::consts::TAU * hz / (OVER as f32 * rate)).exp();
        Preamp {
            rate,
            over: Oversampler::with_half_taps(OversampleFactor::X8, 2, LATE),
            memory: Default::default(),
            poles: Poles { iron: pole(140.0) },
            dry: [[0.0; LATE + 1]; 2],
            at: 0,
            centre: [DcBlocker::new(rate, 8.0); 2],
            tone: [Svf::new(); 2],
            model: 0,
            fade: 1.0,
            fresh: true,
            in_gain: 1.0,
            pol: 1.0,
            bias: 0.0,
            even_now: 1.0,
            auto_mix: 1.0,
            auto_step: 1.0 - (-1.0 / (0.030 * rate)).exp(),
            lean: 0.0,
            mix: 1.0,
            output: 1.0,
            since: 0,
        }
    }

    fn reset(&mut self) {
        self.over.reset();
        self.memory = Default::default();
        self.dry = [[0.0; LATE + 1]; 2];
        self.at = 0;
        self.centre.iter_mut().for_each(DcBlocker::reset);
        self.tone.iter_mut().for_each(Svf::reset);
        (self.auto_mix, self.pol) = (1.0, 1.0);
        (self.fade, self.fresh, self.since) = (1.0, true, 0);
    }

    fn latency(&self) -> u32 {
        LATE as u32
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let model = p.i(P_MODEL).clamp(0, 3);
        if self.fresh { self.model = model; }
        let n = left.len().min(right.len());
        for i in 0..n {
            if self.since % STRIDE == 0 { self.follow(&p); }
            self.since += 1;
            if model != self.model || self.fade < 1.0 {
                let step = 1.0 / (0.006 * self.rate);
                self.fade = (self.fade + if model == self.model { step } else { -step }).clamp(0.0, 1.0);
                if self.fade <= 0.0 && model != self.model {
                    self.model = model;
                    self.memory = Default::default();
                    self.even_now = evened(model, self.in_gain.abs(), self.bias);
                }
            }
            let x = [left[i], right[i]];
            self.at = (self.at + 1) % (LATE + 1);
            self.dry[0][self.at] = x[0];
            self.dry[1][self.at] = x[1];
            let dry = [self.dry[0][(self.at + 1) % (LATE + 1)], self.dry[1][(self.at + 1) % (LATE + 1)]];
            let (active, bias, poles, gain) = (self.model, self.bias, self.poles, self.in_gain);
            let (over, memory) = (&mut self.over, &mut self.memory);
            let mut k = 0usize;
            let wet = over.process_stereo(x[0] * gain, x[1] * gain, |v| {
                let c = (k / OVER).min(1);
                k += 1;
                memory[c].bend(active, v, bias, &poles)
            });
            let up = 10f32.powf(0.35 * self.lean);
            let target_auto = if p.on(P_AUTO) { 1.0 } else { 0.0 };
            self.auto_mix += (target_auto - self.auto_mix) * self.auto_step;
            let back = 1.0 + (self.even_now - 1.0) * self.auto_mix;
            let mut out = [0.0f32; 2];
            for (c, wet) in [wet.0, wet.1].into_iter().enumerate() {
                let mut y = self.centre[c].process(wet);
                if self.lean.abs() > 1e-3 {
                    let t = self.tone[c].process(y, 800.0, 0.5, self.rate);
                    y = t.low / up + 2.0 * t.band + t.high * up;
                }
                let y = dry[c] + (y * back * self.fade - dry[c]) * self.mix;
                out[c] = y * self.pol * self.output;
            }
            left[i] = if out[0].is_finite() { out[0] } else { 0.0 };
            right[i] = if out[1].is_finite() { out[1] } else { 0.0 };
        }
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-preamp";
    const VST3_ID: [u8; 16] = [0x78, 0x6c, 0xbb, 0xce, 0xf2, 0xe3, 0x1b, 0x52, 0x5a, 0x44, 0x52, 0x1c, 0x16, 0xc9, 0x73, 0xe3];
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
    type Dsp = Preamp;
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
        run_effect::<Preamp>(RATE, &PARAMS, &steps(settings), &input, 256, None)
    }

    fn tone(hz: f64, amp: f32) -> Stereo {
        Stereo::from_mono(sine(hz, amp, 96_000, RATE))
    }

    fn harmonic(settings: &[(&'static str, &'static str)], hz: f64, amp: f32, k: usize) -> f64 {
        let out = play(settings, tone(hz, amp)).l;
        20.0 * (level_at(&out[48_000..], hz * k as f64, RATE) / level_at(&out[48_000..], hz, RATE)).max(1e-9).log10()
    }

    #[test]
    fn gate1_preamp() {
        let profile = FxProfile { latency_48k: LATE as u32, tail_s: 1.0, max_peak: 8.0, ..FxProfile::BASE };
        audit_effect::<Preamp>("AQ Preamp", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn every_topology_has_its_own_harmonics() {
        let h = |model: &'static str, bias: &'static str, gain: &'static str, hz: f64, k: usize| {
            harmonic(&[("model", model), ("bias", bias), ("gain", gain), ("auto", "On")], hz, 0.25, k)
        };
        // Valve: odd with no bias, even ones appear with bias.
        assert!(h("Valve", "0", "24", 500.0, 2) < -40.0, "valve h2 {:.1}", h("Valve", "0", "24", 500.0, 2));
        assert!(h("Valve", "0", "24", 500.0, 3) > -34.0, "valve h3 {:.1}", h("Valve", "0", "24", 500.0, 3));
        assert!(h("Valve", "80", "24", 500.0, 2) > h("Valve", "0", "24", 500.0, 2) + 8.0, "valve bias even");
        // Class A is single-ended: even harmonics even at zero bias.
        assert!(h("Class A", "0", "12", 500.0, 2) > -28.0, "class A h2 {:.1}", h("Class A", "0", "12", 500.0, 2));
        assert!(h("Class A", "0", "12", 500.0, 3) > -35.0, "class A h3 {:.1}", h("Class A", "0", "12", 500.0, 3));
        // FET is hard and odd until the bias makes it lean.
        assert!(h("FET", "0", "24", 500.0, 2) < -40.0, "FET h2 {:.1}", h("FET", "0", "24", 500.0, 2));
        assert!(h("FET", "0", "24", 500.0, 3) > -28.0, "FET h3 {:.1}", h("FET", "0", "24", 500.0, 3));
        // Transformer fills its iron with the lows: more distortion at 60 Hz than at 4 kHz.
        assert!(h("Transformer", "40", "24", 60.0, 3) > h("Transformer", "40", "24", 4_000.0, 3) + 10.0,
            "transformer low {:.1} high {:.1}", h("Transformer", "40", "24", 60.0, 3), h("Transformer", "40", "24", 4_000.0, 3));
    }

    #[test]
    fn gain_changes_colour_and_auto_gain_holds_the_level() {
        let input = aq_suite::gate1::program_noise(RATE, 96_000);
        let level = |gain: &'static str, auto: &'static str| {
            let s: &'static [(&str, &str)] = Box::leak(Box::new([("model", "Valve"), ("bias", "40"), ("gain", gain), ("auto", auto)]));
            rms(&play(s, input.clone()).l)
        };
        let dry = rms(&input.l);
        // With auto gain the level barely moves between 4 and 30 dB of gain.
        let (low, high) = (level("4", "On"), level("30", "On"));
        assert!((20.0 * (low / dry).log10()).abs() < 1.5 && (20.0 * (high / dry).log10()).abs() < 3.0, "auto {:.1} dB / {:.1} dB",
            20.0 * (low / dry).log10(), 20.0 * (high / dry).log10());
        assert!((20.0 * (high / low).log10()).abs() < 2.5, "auto difference {:.1} dB", 20.0 * (high / low).log10());
        // Without it, 26 dB more gain is much louder on a small signal.
        let small = Stereo::from_mono(sine(400.0, 0.02, 48_000, RATE));
        let off = |gain: &'static str| {
            let s: &'static [(&str, &str)] = Box::leak(Box::new([("model", "Valve"), ("bias", "0"), ("gain", gain), ("auto", "Off")]));
            rms(&play(s, small.clone()).l[24_000..])
        };
        let (quiet, loud) = (off("0"), off("18"));
        assert!(20.0 * (loud / quiet).log10() > 16.0, "auto off gain {:.1} dB", 20.0 * (loud / quiet).log10());
    }

    #[test]
    fn pad_attenuates_by_its_label_and_trades_with_gain() {
        let small = Stereo::from_mono(sine(400.0, 0.01, 48_000, RATE));
        let level = |pad: &'static str, gain: &'static str| {
            let s: &'static [(&str, &str)] = Box::leak(Box::new([("model", "Valve"), ("bias", "0"), ("gain", gain), ("auto", "Off"), ("pad", pad)]));
            rms(&play(s, small.clone()).l[24_000..]) / rms(&small.l[24_000..])
        };
        let base = level("0 dB", "0");
        for (pad, want) in [("-6 dB", -6.0), ("-12 dB", -12.0), ("-20 dB", -20.0)] {
            let got = 20.0 * (level(pad, "0") / base).log10();
            assert!((got - want).abs() < 0.2, "pad {pad}: {got:.2} dB");
        }
        // A 12 dB pad with 12 dB of gain is the same drive as neither.
        let same = 20.0 * (level("-12 dB", "12") / base).log10();
        assert!(same.abs() < 0.2, "pad plus gain: {same:.2} dB");
    }

    #[test]
    fn polarity_flips_the_wave() {
        let input = tone(700.0, 0.2);
        let with = |pol: &'static str| {
            let s: &'static [(&str, &str)] = Box::leak(Box::new([("model", "Valve"), ("gain", "24"), ("bias", "70"), ("polarity", pol)]));
            play(s, input.clone()).l
        };
        let (normal, inverted) = (with("Normal"), with("Invert"));
        let neg: Vec<f32> = normal[LATE..].iter().map(|x| -x).collect();
        let d = null_db(&inverted[LATE..], &neg);
        assert!(d < -80.0, "polarity is not an exact flip: {d:.1} dB");
        assert!(rms(&normal[24_000..]) > 0.05);
    }

    #[test]
    fn tone_tilts_the_highs_against_the_lows() {
        let gain_at = |hz: f64, setting: &'static str| {
            let s: &'static [(&str, &str)] = Box::leak(Box::new([("model", "Valve"), ("gain", "0"), ("bias", "0"), ("tone", setting)]));
            let out = play(s, tone(hz, 0.05)).l;
            level_at(&out[48_000..], hz, RATE) / 0.05
        };
        let (low0, high0) = (gain_at(200.0, "0"), gain_at(4_000.0, "0"));
        assert!((low0 - high0).abs() < 0.5, "flat tone: {low0:.2} vs {high0:.2}");
        let (low_bright, high_bright) = (gain_at(200.0, "100"), gain_at(4_000.0, "100"));
        assert!(high_bright > high0 * 1.7 && low_bright < low0 * 0.6, "bright {low_bright:.2} {high_bright:.2}");
        let (low_dark, high_dark) = (gain_at(200.0, "-100"), gain_at(4_000.0, "-100"));
        assert!(high_dark < high0 * 0.6 && low_dark > low0 * 1.7, "dark {low_dark:.2} {high_dark:.2}");
    }

    #[test]
    fn asymmetric_topologies_leave_no_dc() {
        for (model, bias) in [("Class A", "80"), ("Valve", "90"), ("FET", "80"), ("Transformer", "80")] {
            let s: &'static [(&str, &str)] = Box::leak(Box::new([("model", model), ("bias", bias), ("gain", "30"), ("auto", "On")]));
            let out = play(s, tone(200.0, 0.35)).l;
            let mean = out[48_000..].iter().sum::<f32>() / 48_000.0;
            assert!(mean.abs() < 1e-3, "{model}: DC {mean:.2e}");
        }
    }

    #[test]
    fn mix_blends_the_dry_and_the_processed_sound() {
        let input = tone(700.0, 0.3);
        let base = &[("model", "Valve"), ("gain", "18"), ("bias", "40")];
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
            let s: &'static [(&str, &str)] = Box::leak(Box::new([("model", "Valve"), ("gain", "12"), ("output", out)]));
            rms(&play(s, input.clone()).l[24_000..])
        };
        let base = level("0");
        assert!((20.0 * (level("6") / base).log10() - 6.0).abs() < 0.05);
        assert!((20.0 * (level("-6") / base).log10() + 6.0).abs() < 0.05);
    }

    fn short_loudness(out: &Stereo, rate: f32) -> f64 {
        let mut m = aq_suite::loudness::ShortTerm::new(rate);
        out.l.iter().zip(&out.r).for_each(|(l, r)| m.push(*l, *r));
        f64::from(m.lufs())
    }

    #[test]
    fn every_preset_keeps_the_loudness_in_check_at_every_rate_and_on_other_sounds() {
        let presets = resolve_params(&PARAMS, PRESETS);
        for rate in [44_100.0f32, 48_000.0, 96_000.0, 192_000.0] {
            let frames = (4.0 * rate) as usize;
            let song = aq_suite::audit::song(rate, frames);
            let before = short_loudness(&song, rate);
            for (k, p) in presets.iter().enumerate() {
                let out = run_effect::<Preamp>(rate, &PARAMS, &p.steps, &song, 256, None);
                let change = short_loudness(&out, rate) - before;
                let peak = 20.0 * (out.peak() as f64).max(1e-9).log10();
                if std::env::var_os("AQ_LEVELS").is_some() { println!("PREAMP\t{}\t{rate}\t{change:+.2}\t{peak:+.2}", p.name); }
                assert!(peak <= 0.0, "{} @{rate}: peak {peak:+.2} dBFS", p.name);
                if k == 0 { assert!(change.abs() <= 1.0, "{} @{rate}: opens {change:+.2} dB", p.name); }
                assert!(change < 2.8, "{} @{rate}: {change:+.2} dB", p.name);
            }
        }
        // A second sound: the gate's broadband probe with its own spectrum.
        let probe = aq_suite::gate1::program_noise(RATE, 96_000);
        let before = short_loudness(&probe, RATE);
        for p in &presets {
            let out = run_effect::<Preamp>(RATE, &PARAMS, &p.steps, &probe, 256, None);
            let change = short_loudness(&out, RATE) - before;
            let peak = 20.0 * (out.peak() as f64).max(1e-9).log10();
            assert!(peak <= 0.0, "{} on the probe: peak {peak:+.2} dBFS", p.name);
            assert!(change < 2.8, "{} on the probe: {change:+.2} dB", p.name);
        }
    }

    #[test]
    fn toggling_auto_gain_ramps_the_level_instead_of_jumping() {
        let frames = 48_000usize;
        let input = Stereo::from_mono(sine(220.0, 0.25, frames, RATE));
        let mut out = input.clone();
        let mut dsp = Preamp::new(RATE);
        dsp.prepare(RATE);
        dsp.reset();
        let mut now = steps(&[("model", "Valve"), ("gain", "18"), ("bias", "30"), ("auto", "On")]);
        let mut at = 0usize;
        while at < frames {
            let to = (at + 64).min(frames);
            if at == 11_904 { now[P_AUTO] = 0; }
            if at == 23_808 { now[P_AUTO] = 1; }
            if at == 35_712 { now[P_AUTO] = 0; }
            let params = ParamView { steps: &now, defs: &PARAMS };
            let mut cx = ProcessCtx {
                params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[],
                telemetry: &aq_suite::core::NoTelemetry, sample: at as u64,
            };
            dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
            at = to;
        }
        // Around each toggle the largest sample-to-sample step stays as small as the driven tone's own slope with
        // Auto Gain off (a valve at full drive has harmonics), far from a level jump: the gain is ramped, not switched.
        let natural = out.l[16_000..22_000].windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
        for edge in [11_904usize, 23_808, 35_712] {
            let jump = out.l[edge - 64..edge + 600].windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
            eprintln!("AUTO TOGGLE at {edge}: jump {jump:.4}, natural slope {natural:.4}");
            assert!(jump <= natural * 1.3 + 0.01, "auto toggle at {edge} jumps {jump:.4}, natural {natural:.4}");
        }
        // And the toggle really does change the level: with Auto Gain off the same drive is much louder.
        let on = rms(&out.l[8_000..11_000]);
        let off = rms(&out.l[16_000..19_000]);
        assert!(20.0 * (off / on).log10() > 2.5, "auto off level change {:.2} dB", 20.0 * (off / on).log10());
    }

    #[test]
    fn auto_gain_toggle_is_smooth_at_every_rate_and_block_size() {
        for rate in [44_100.0f32, 48_000.0, 96_000.0, 192_000.0] {
            let frames = rate as usize;
            let edges = [(0.25 * rate) as usize, (0.5 * rate) as usize, (0.75 * rate) as usize];
            for block in [1usize, 7, 64, 2048] {
                let input = Stereo::from_mono(sine(220.0, 0.25, frames, rate));
                let mut out = input.clone();
                let mut dsp = Preamp::new(rate);
                dsp.prepare(rate);
                dsp.reset();
                let mut now = steps(&[("model", "Valve"), ("gain", "18"), ("bias", "30"), ("auto", "On")]);
                let mut at = 0usize;
                while at < frames {
                    let next = edges.iter().copied().filter(|e| *e > at).min().unwrap_or(frames);
                    let to = (at + block).min(frames).min(next);
                    now[P_AUTO] = if (at >= edges[0] && at < edges[1]) || at >= edges[2] { 0 } else { 1 };
                    let params = ParamView { steps: &now, defs: &PARAMS };
                    let mut cx = ProcessCtx {
                        params, rate, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[],
                        telemetry: &aq_suite::core::NoTelemetry, sample: at as u64,
                    };
                    dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                    at = to;
                }
                let step = |from: usize, to: usize| out.l[from..to].windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
                // Natural slopes: with Auto Gain on and off, the same tone at steady level.
                let natural = step((0.05 * rate) as usize, (0.20 * rate) as usize).max(step((0.32 * rate) as usize, (0.45 * rate) as usize));
                for e in edges {
                    let a = (e as f32 - 0.006 * rate) as usize;
                    let b = (e as f32 + 0.06 * rate) as usize;
                    let jump = step(a, b);
                    if std::env::var_os("AQ_LEVELS").is_some() {
                        println!("AUTO TOGGLE rate {rate:.0} block {block}: jump {jump:.4}, natural {natural:.4}");
                    }
                    assert!(jump <= natural * 1.25 + 0.01, "auto toggle @{rate}/block {block} jumps {jump:.4}, natural {natural:.4}");
                }
            }
        }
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
        let a = aq_suite::runtime::audit_bypass::<Plugin>().expect("AQ Preamp bypass/PDC");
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
        let mut dsp = Preamp::new(RATE);
        dsp.prepare(RATE);
        dsp.reset();
        let mut at = 0usize;
        let tri = |k: i32, span: i32| -> i32 {
            let p = 2 * span;
            let x = k % p;
            if x <= span { x } else { p - x }
        };
        while at < frames {
            let to = (at + 128).min(frames);
            let k = at / 128;
            let mut s = steps(&[("model", "Valve"), ("bias", "30")]);
            s[P_GAIN] = tri(k as i32, 360);
            s[P_BIAS] = tri(k as i32, 100);
            s[P_TONE] = tri(k as i32, 200);
            s[P_MIX] = tri(k as i32, 100);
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
    fn dragging_the_gain_and_bias_moves_them_and_is_one_gesture_each() {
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
        // The knee starts at 18 dB; drag it to 6 dB.
        let db = PARAMS[P_GAIN].value(binding.params.v(P_GAIN));
        let bias0 = PARAMS[P_BIAS].value(binding.params.v(P_BIAS)) / 100.0;
        let g = 10f32.powf(db / 20.0);
        let (hx, hy) = drive_point(r, 0, db, bias0, 1.0, evened(0, g, bias0));
        let tx = at(r, drive_x(6.0), 0.0).0;
        assert!(binding.editor.down(hx, hy, Btn::Left, mods, false, Some(&context)));
        for k in 1..=8 { binding.editor.moved(hx + (tx - hx) * k as f32 / 8.0, hy); }
        binding.editor.up(Btn::Left, Some(&context));
        let now = PARAMS[P_GAIN].value(binding.params.v(P_GAIN));
        assert!((now - 6.0).abs() < 0.3, "gain {now}");
        // The bias handle starts at 30%; drag it to 75%.
        let (bx, _, _) = bias_track(r);
        let by = bias_y(r, bias0);
        let ty = bias_y(r, 0.75);
        assert!(binding.editor.down(bx, by, Btn::Left, mods, false, Some(&context)));
        for k in 1..=6 { binding.editor.moved(bx, by + (ty - by) * k as f32 / 6.0); }
        binding.editor.up(Btn::Left, Some(&context));
        let nb = PARAMS[P_BIAS].value(binding.params.v(P_BIAS));
        assert!((nb - 75.0).abs() < 1.5, "bias {nb}");
        let heard: Vec<usize> = host.0.iter().map(|n| n.load(std::sync::atomic::Ordering::Relaxed)).collect();
        assert!(heard[0] == 2 && heard[2] == 2, "two gestures: {heard:?}");
    }
}
