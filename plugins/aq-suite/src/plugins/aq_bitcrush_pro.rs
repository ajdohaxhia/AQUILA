// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Bitcrush Pro: sample-rate and bit-depth reduction with optional anti-aliasing, clock jitter, TPDF dither and a
//! four-pole ladder filter after it.
//!
//! Sample-and-hold reduction, mid-tread quantisation, TPDF dither and clock jitter follow Udo Zölzer (ed.), "DAFX:
//! Digital Audio Effects", 2nd ed., Wiley, 2011, ch. 5 (bit crushing, quantisation, dither) and ch. 2 (aliasing and
//! anti-alias filtering); dither as in S. P. Lipshitz, R. A. Wannamaker and J. Vanderkooy, "Quantization and dither:
//! A theoretical survey", JAES 40(5), 1992. The post filter is the four-pole ladder of T. Stilson and J. Smith,
//! "Analyzing the Moog VCF with considerations for digital implementation", ICMC 1996, in the trapezoidal state
//! variable form of A. Simper, "Linear trapezoidal integrated state variable filter", Cytomic, 2011.
//!
//! The declared latency is zero: there is no look-ahead or oversampling in the path. The sample-and-hold samples on
//! its own clock and the ladder filter shifts phase, so an impulse is heard at the next sampling instant (or at the
//! filter's response); with Rate at Full and Filter Off the output is sample-aligned with the input.

use aq_dsp::color::{Dither, Jitter};
use aq_dsp::filter::{Ladder, Svf, SvfParams};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx};
use aq_suite::machine;
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::{TEXT, TEXT_AXIS, TEXT_SECONDARY};
use aq_ui::control::{decibels, hertz, names, percent, switch, Scale};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqMouse, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Font, Rect};

const P_BITS: usize = 1;
const P_RATE: usize = 2;
const P_AA: usize = 3;
const P_JITTER: usize = 4;
const P_DITHER: usize = 5;
const P_TONE: usize = 6;
const P_RES: usize = 7;
const P_MIX: usize = 8;
const P_OUTPUT: usize = 9;

/// Resolutions step in whole bits from 1 to 16.
const fn bit_depth(id: &'static str, name: &'static str, start: i32) -> Param {
    Param { id, name, scale: Scale::Even { min: 1.0, max: 16.0, steps: 15, digits: 0, unit: " bit", low: "" }, start: start - 1 }
}

pub const PARAMS: [Param; 10] = [
    power("bypass"),
    bit_depth("bits", "Bits", 5),
    hertz("rate", "Rate", 400.0, 192_000.0, 600).high("Full"),
    switch("anti_alias", "Anti-Alias", false),
    percent("jitter", "Jitter", 0, 100, 0),
    switch("dither", "Dither", false),
    hertz("tone", "Filter", 200.0, 20_000.0, 600).high("Off"),
    percent("resonance", "Resonance", 0, 100, 10),
    percent("mix", "Mix", 0, 100, 100),
    decibels("output", "Output", -12, 12, 0),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("QUANTIZER AND SAMPLE & HOLD")
    .with_columns(4)
    .with_readouts(&[Readout::InLevel, Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &["bits", "rate"], act });

aq_ui::aq_spec! {
    name: "AQ Bitcrush Pro",
    short: "Bitcrush Pro",
    about: "Sample-rate and bit-depth reducer with optional anti-aliasing, jitter, dither and a post ladder filter",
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
    ("Clean Six", &[("bits", "6"), ("rate", "16 kHz"), ("anti_alias", "On")]),
    ("Warm 12 Bit", &[("bits", "12"), ("rate", "12 kHz"), ("tone", "10 kHz"), ("resonance", "25"), ("mix", "90"), ("output", "1")]),
    ("Eight Bit", &[("bits", "8"), ("rate", "12 kHz"), ("output", "-0.5")]),
    ("Six Bit Drums", &[("bits", "6"), ("rate", "8 kHz"), ("tone", "6 kHz"), ("resonance", "20"), ("output", "-0.5")]),
    ("Five Bit Crunch", &[("bits", "5"), ("rate", "5 kHz"), ("tone", "5 kHz"), ("resonance", "15"), ("mix", "95"), ("output", "-1")]),
    ("Four Bit Arcade", &[("bits", "4"), ("rate", "4 kHz"), ("anti_alias", "On"), ("tone", "6 kHz"), ("output", "-1")]),
    ("Three Bit Toy", &[("bits", "3"), ("rate", "3 kHz"), ("jitter", "25"), ("dither", "On"), ("tone", "4 kHz"), ("resonance", "20"), ("mix", "90"), ("output", "-1")]),
    ("Two Bit Fuzz", &[("bits", "2"), ("rate", "2 kHz"), ("mix", "85"), ("output", "-1")]),
    ("One Bit Static", &[("bits", "1"), ("rate", "8 kHz"), ("mix", "70"), ("output", "-2")]),
    ("Arcade Clean", &[("bits", "9"), ("rate", "8 kHz"), ("anti_alias", "On"), ("tone", "12 kHz"), ("resonance", "30"), ("output", "1")]),
    ("Jitter Clock", &[("bits", "10"), ("rate", "7 kHz"), ("jitter", "80"), ("tone", "8 kHz"), ("mix", "85")]),
    ("Dither Tape", &[("bits", "7"), ("rate", "16 kHz"), ("anti_alias", "On"), ("dither", "On"), ("tone", "14 kHz")]),
    ("Ladder Warm", &[("bits", "11"), ("rate", "16 kHz"), ("tone", "3 kHz"), ("resonance", "60"), ("mix", "80"), ("output", "1")]),
    ("Resonant Crush", &[("bits", "6"), ("rate", "6 kHz"), ("tone", "2 kHz"), ("resonance", "80"), ("mix", "75"), ("output", "-1")]),
    ("Phone Line", &[("bits", "7"), ("rate", "5 kHz"), ("tone", "2.5 kHz"), ("resonance", "40"), ("mix", "90"), ("output", "-0.5")]),
    ("Dusty Loop", &[("bits", "8"), ("rate", "7 kHz"), ("jitter", "40"), ("dither", "On"), ("tone", "5 kHz"), ("resonance", "25"), ("mix", "70")]),
];

// ------------------------------------------------------------------------------------------------------- the window

fn panels(plot: Rect) -> (Rect, Rect) {
    let side = plot.h.min(plot.w * 0.32);
    let r = Rect::new(plot.x, plot.y, side, plot.h);
    let right = Rect::new(r.right() + 16.0, plot.y, (plot.right() - r.right() - 16.0).max(20.0), plot.h);
    (r, right)
}

fn wave_rect(right: Rect) -> Rect {
    Rect::new(right.x, right.y, right.w, (right.h - 38.0).max(16.0))
}

fn strip_rect(right: Rect) -> Rect {
    Rect::new(right.x, right.y + (right.h - 34.0).max(0.0), right.w, 34.0)
}

fn bits_track(s: Rect) -> Rect {
    Rect::new(s.x + 4.0, s.y + 20.0, (s.w * 0.44 - 8.0).max(8.0), 4.0)
}

fn rate_track(s: Rect) -> Rect {
    Rect::new(s.x + s.w * 0.52 + 4.0, s.y + 20.0, (s.w * 0.48 - 8.0).max(8.0), 4.0)
}

fn at(r: Rect, x: f32, y: f32) -> (f32, f32) {
    (r.x + 8.0 + (x.clamp(-1.0, 1.0) + 1.0) * 0.5 * (r.w - 16.0), r.bottom() - 8.0 - (y.clamp(-1.05, 1.05) + 1.05) / 2.1 * (r.h - 16.0))
}

fn bits_handle_x(s: Rect, step: i32) -> f32 {
    let t = bits_track(s);
    t.x + t.w * (step.clamp(0, 15) as f32 / 15.0)
}

fn rate_handle_x(s: Rect, step: i32) -> f32 {
    let t = rate_track(s);
    t.x + t.w * (step.clamp(0, 600) as f32 / 600.0)
}

fn rate_step_of(hz: f32) -> i32 {
    ((hz.clamp(400.0, 192_000.0) / 400.0).ln() / (192_000.0f32 / 400.0).ln() * 600.0).round().clamp(0.0, 600.0) as i32
}

fn act(a: &mut AqAct) {
    let (r, right) = panels(a.plot);
    let s = strip_rect(right);
    let bt = bits_track(s);
    let rt = rate_track(s);
    let bits_step = a.model.plain("bits").round() as i32;
    let rate_step = a.model.plain("rate").round() as i32;
    let (bx, by) = (bits_handle_x(s, bits_step), bt.cy());
    let (rx, ry) = (rate_handle_x(s, rate_step), rt.cy());
    match a.mouse {
        AqMouse::Press { double } => {
            *a.hand = [-1; 4];
            if (a.x - bx).hypot(a.y - by) < 14.0 {
                if double { a.set.push(("bits", PARAMS[P_BITS].start)); } else { *a.hand = [1, 0, 0, 0]; }
            } else if (a.x - rx).hypot(a.y - ry) < 14.0 {
                if double { a.set.push(("rate", PARAMS[P_RATE].start)); } else { *a.hand = [2, 0, 0, 0]; }
            }
        }
        AqMouse::Drag => match a.hand[0] {
            1 => {
                let t = ((a.x - bt.x) / bt.w.max(1.0)).clamp(0.0, 1.0);
                a.set.push(("bits", (t * 15.0).round().clamp(0.0, 15.0) as i32));
            }
            2 => {
                let t = ((a.x - rt.x) / rt.w.max(1.0)).clamp(0.0, 1.0);
                a.set.push(("rate", (t * 600.0).round().clamp(0.0, 600.0) as i32));
            }
            _ => {}
        },
        AqMouse::Wheel(notches) => {
            if (a.x - rx).hypot(a.y - ry) < 26.0 || (a.y <= s.y + 8.0 && a.x >= rt.x - 10.0) {
                a.set.push(("rate", (rate_step + (notches * 12.0).round() as i32).clamp(0, 600)));
            } else if a.x <= r.right() || a.x <= bt.right() + 14.0 {
                a.set.push(("bits", (bits_step + notches.round() as i32).clamp(0, 15)));
            }
        }
        AqMouse::Release | AqMouse::Menu => {}
    }
}

fn draw(p: &mut AqPaint) {
    let (r, right) = panels(p.plot);
    let wave = wave_rect(right);
    let s = strip_rect(right);
    let (accent, second, white) = (p.ink(p.accent), p.ink(p.secondary), Color::rgb(0xffffff));
    let bits = p.value("bits").clamp(1.0, 16.0);
    let rate = p.value("rate");
    let step = p.plain("rate").round() as i32;
    let q = 2f32.powf(1.0 - bits);
    let full_levels = (1.0 / q).round().clamp(1.0, 32768.0) as i32;
    let levels = full_levels.min(64);
    let heard = p.telemetry.input_peaks();
    let out_heard = p.telemetry.output_peaks();
    let loud = heard.0.max(heard.1).clamp(0.0, 1.2);
    let out_loud = out_heard.0.max(out_heard.1).clamp(0.0, 1.2);

    // The quantiser's staircase: every input level mapped to the nearest step; the white dot is the real input peak.
    p.c.fill_rrect(r, 6.0, Color::rgb(0x0a0c10).with_alpha(150));
    machine::CHIP.add(p.c, machine::CHIP.within(Rect::new(r.x + 4.0, r.y + 12.0, r.w - 8.0, r.h - 20.0), 0.0), if p.bypassed { 0.3 } else { 0.95 });
    p.c.line(r.x + 8.0, at(r, 0.0, 0.0).1, r.right() - 8.0, at(r, 0.0, 0.0).1, 1.0, white.with_alpha(22));
    p.c.line(at(r, 0.0, 0.0).0, r.y + 20.0, at(r, 0.0, 0.0).0, r.bottom() - 8.0, 1.0, white.with_alpha(22));
    let (a, b) = (at(r, -1.0, -1.0), at(r, 1.0, 1.0));
    p.c.line(a.0, a.1, b.0, b.1, 1.0, white.with_alpha(34));
    if levels <= 40 {
        let mut pts: Vec<(f32, f32)> = Vec::with_capacity(levels as usize * 2 + 2);
        for k in -levels..=levels {
            let y = (k as f32 * q).clamp(-1.0, 1.0);
            let x0 = ((k as f32 - 0.5) * q).clamp(-1.0, 1.0);
            let x1 = ((k as f32 + 0.5) * q).clamp(-1.0, 1.0);
            pts.push(at(r, x0, y));
            pts.push(at(r, x1, y));
        }
        p.c.polyline(&pts, 2.0, accent);
    } else {
        p.c.polyline(&[at(r, -1.0, -1.0), at(r, 1.0, 1.0)], 2.0, accent);
    }
    if loud > 0.005 {
        let x = loud.min(1.0);
        let yq = (((x / q).round()) * q).clamp(-1.0, 1.0);
        let (px, py) = at(r, x, yq);
        p.c.line(at(r, x, 0.0).0, at(r, x, 0.0).1, px, py, 1.0, white.with_alpha(60));
        p.c.fill_circle(px, py, 4.2, white);
    }
    p.c.text(Font::new(9).bold(), r.x + 6.0, r.y + 5.0, TEXT_SECONDARY, "QUANTIZER");
    let tag = Rect::new(r.x + 4.0, r.bottom() - 20.0, 46.0, 14.0);
    p.c.fill_rrect(tag, 4.0, Color::rgb(0x0a0c10).with_alpha(230));
    p.c.text(Font::new(9), r.x + 6.0, r.bottom() - 18.0, TEXT_AXIS, &format!("IN {loud:.2}"));

    // The real sample-and-hold signal, straight from the audio thread: steps at the hold instants, one level per
    // quantiser step.
    p.c.fill_rrect(wave, 6.0, Color::rgb(0x0a0c10).with_alpha(150));
    p.c.text(Font::new(9).bold(), wave.x + 8.0, wave.y + 4.0, TEXT_SECONDARY, "SAMPLE & HOLD");
    p.c.text_right(Font::new(9), wave.right() - 8.0, wave.y + 4.0, TEXT_AXIS, &format!("OUT {out_loud:.2}"));
    let inner = Rect::new(wave.x + 8.0, wave.y + 17.0, (wave.w - 16.0).max(10.0), (wave.h - 23.0).max(8.0));
    p.c.line(inner.x, inner.cy(), inner.right(), inner.cy(), 1.0, white.with_alpha(22));
    let raw = p.telemetry.curve(0);
    let valid = raw.iter().all(|v| v.is_finite());
    let mut samples: Vec<f32> = if valid { raw.to_vec() } else { p.telemetry.scope().iter().map(|(l, _)| *l).collect() };
    if !valid && samples.len() > 128 { samples.drain(..samples.len() - 128); }
    // The view zooms to the signal that is really there, and the quantiser's levels are drawn to the same scale.
    let trace_peak = samples.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    let view = (trace_peak * 1.15).clamp(0.03, 1.0);
    let grid_step = (full_levels / 4).max(1);
    for k in (-full_levels..=full_levels).step_by(grid_step as usize) {
        let val = k as f32 * q;
        if val.abs() <= view * 1.05 {
            let y = inner.cy() - val / view * inner.h * 0.46;
            p.c.line(inner.x, y, inner.right(), y, 1.0, white.with_alpha(12));
        }
    }
    let n = samples.len();
    if n >= 2 {
        let draw_y = |v: f32| inner.cy() - (v / view).clamp(-1.05, 1.05) / 1.05 * inner.h * 0.46;
        let mut pts: Vec<(f32, f32)> = Vec::with_capacity(n * 2);
        let mut prev_y = draw_y(samples[0]);
        let x_at = |k: usize| inner.x + k as f32 / (n - 1) as f32 * inner.w;
        pts.push((x_at(0), prev_y));
        for (k, v) in samples.iter().enumerate().skip(1) {
            let x = x_at(k);
            let y = draw_y(*v);
            if (y - prev_y).abs() > 0.01 {
                pts.push((x, prev_y));
                pts.push((x, y));
            }
            prev_y = y;
        }
        pts.push((inner.right(), prev_y));
        let flat = samples.iter().all(|v| v.abs() < 0.002);
        p.c.polyline(&pts, if flat { 1.6 } else { 2.0 }, if flat { accent.with_alpha(80) } else { accent });
    }

    // The two sliders that set bits and rate, under the picture.
    for (t, step_now, label, ink) in [
        (bits_track(s), p.plain("bits").round() as i32, format!("BITS {}", p.text("bits")), accent),
        (rate_track(s), step, format!("RATE {}", p.text("rate")), second),
    ] {
        let (lo, hi) = if t == bits_track(s) { (0.0, 15.0) } else { (0.0, 600.0) };
        let x = t.x + t.w * (step_now as f32 / hi).clamp(0.0, 1.0);
        p.c.fill_rrect(t, 2.0, white.with_alpha(18));
        p.c.fill_rrect(Rect::new(t.x, t.y, (x - t.x).max(0.0), t.h), 2.0, ink.with_alpha(110));
        p.c.fill_circle(x, t.cy(), 5.4, ink);
        p.c.fill_circle(x, t.cy(), 2.2, Color::rgb(0x0b0d11));
        let _ = lo;
        let hand = if t == bits_track(s) { 1 } else { 2 };
        if p.hand.is_some_and(|h| h[0] == hand) { p.c.fill_circle(x, t.cy(), 9.5, ink.with_alpha(60)); }
        if hand == 1 {
            p.c.text(Font::new(9).bold(), s.x + 4.0, s.y + 2.0, TEXT, &label);
        } else {
            p.c.text_right(Font::new(9).bold(), t.right(), s.y + 2.0, TEXT, &label);
        }
    }
}

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;
const TRACE: usize = 128;

pub struct BitcrushPro {
    rate: f32,
    bits: f32,
    rate_t: f32,
    jitter_amt: f32,
    jitter: Jitter,
    aa_mix: f32,
    aa_hz: f32,
    aa_cut: SvfParams,
    filt: [[Svf; 2]; 2],
    cut_hz: f32,
    res: f32,
    filt_mix: f32,
    filter_on: bool,
    ladder: [Ladder; 2],
    phase: f32,
    held: [f32; 2],
    env: f32,
    attack: f32,
    release: f32,
    dither_on: f32,
    dither: [Dither; 2],
    mix: f32,
    output: f32,
    trace: [f32; TRACE],
    trace_at: usize,
    fresh: bool,
    since: usize,
    /// The parameter steps the voice is working with, for spotting a real jump (a preset change or a knob thrown).
    targets: [i32; 10],
    have_targets: bool,
    /// De-click: the last output sample and a short ramp from it into the new sound.
    hold: [f32; 2],
    last_out: [f32; 2],
    fade: f32,
    fade_step: f32,
}

impl BitcrushPro {
    /// A jump is a change big enough to make a new mapping: a preset change (several settings at once) or one
    /// control moved far in a single step. Small knob steps keep gliding as before.
    fn is_jump(&self, p: &ParamView<'_>) -> bool {
        if !self.have_targets {
            return false;
        }
        let mut changed = 0;
        for k in 1..10 {
            if p.steps.get(k).copied().unwrap_or(0) != self.targets[k] {
                changed += 1;
            }
        }
        if changed == 0 {
            return false;
        }
        if changed >= 2 {
            return true;
        }
        let old = |k: usize| PARAMS[k].value(self.targets[k]);
        let tone_on = |s: i32| s < 600;
        if p.steps[P_AA] != self.targets[P_AA] || p.steps[P_DITHER] != self.targets[P_DITHER] {
            return true;
        }
        if (p.f(P_BITS) - old(P_BITS)).abs() >= 1.5 {
            return true;
        }
        let (r_old, r_new) = (old(P_RATE).min(self.rate).max(1.0), p.f(P_RATE).min(self.rate).max(1.0));
        if (r_new / r_old).max(r_old / r_new) > 1.15 {
            return true;
        }
        if tone_on(p.i(P_TONE)) != tone_on(self.targets[P_TONE]) {
            return true;
        }
        if tone_on(p.i(P_TONE)) {
            let (a, b) = (p.f(P_TONE).max(1.0), old(P_TONE).max(1.0));
            if (a / b).max(b / a) > 1.3 {
                return true;
            }
        }
        if (p.f(P_JITTER) - old(P_JITTER)).abs() >= 20.0 {
            return true;
        }
        if (p.f(P_RES) - old(P_RES)).abs() >= 25.0 {
            return true;
        }
        if (p.f(P_MIX) - old(P_MIX)).abs() >= 20.0 {
            return true;
        }
        if (p.f(P_OUTPUT) - old(P_OUTPUT)).abs() >= 3.0 {
            return true;
        }
        false
    }

    fn clear_voice(&mut self) {
        self.jitter = Jitter::new(0.0, 0x1234_5678);
        self.filt = Default::default();
        self.ladder = [Ladder::new(self.rate); 2];
        self.held = [0.0; 2];
        self.env = 0.0;
        self.phase = 0.0;
        self.dither = [Dither::new(0x9e37_79b9), Dither::new(0x51ed_270b)];
    }

    /// Freezes the last output and starts a fresh voice on the new settings, then ramps from the frozen value to
    /// it over ten milliseconds: continuous to the sample, and it works even when the old sound was a low-rate
    /// staircase with big steps of its own.
    fn begin_jump(&mut self, p: &ParamView<'_>) {
        for k in 0..10 {
            self.targets[k] = p.steps.get(k).copied().unwrap_or(0);
        }
        self.hold = self.last_out;
        self.fade = 0.0;
        self.clear_voice();
        self.fresh = true;
        self.follow(p);
    }

    fn follow(&mut self, p: &ParamView<'_>) {
        let first = self.fresh;
        let glide = if first { 1.0 } else { 1.0 - (-(STRIDE as f32) / (0.020 * self.rate)).exp() };
        let to = |now: &mut f32, want: f32| *now += (want - *now) * glide;
        to(&mut self.bits, p.f(P_BITS).clamp(1.0, 16.0));
        let want_rate = p.f(P_RATE).clamp(400.0, 192_000.0).min(self.rate);
        self.rate_t *= (want_rate / self.rate_t.max(1.0)).powf(glide);
        if first { self.rate_t = want_rate; }
        to(&mut self.jitter_amt, 4.0 * p.f(P_JITTER) / 100.0);
        self.jitter.set_amount(self.jitter_amt);
        to(&mut self.dither_on, if p.on(P_DITHER) { 1.0 } else { 0.0 });
        let aa_want = if p.on(P_AA) && self.rate_t < self.rate * 0.999 { 1.0 } else { 0.0 };
        to(&mut self.aa_mix, aa_want);
        self.filter_on = p.i(P_TONE) < 600;
        if self.filter_on {
            let want = p.f(P_TONE).clamp(200.0, 0.45 * self.rate);
            if first { self.cut_hz = want; }
            self.cut_hz *= (want / self.cut_hz.max(1.0)).powf(glide);
        } else if first {
            self.cut_hz = 12_000.0f32.min(0.45 * self.rate);
        }
        to(&mut self.res, p.f(P_RES) / 100.0 * 3.0);
        to(&mut self.filt_mix, if self.filter_on { 1.0 } else { 0.0 });
        to(&mut self.mix, p.f(P_MIX) / 100.0);
        to(&mut self.output, 10f32.powf(p.f(P_OUTPUT) / 20.0));
        let cut = (0.42 * self.rate_t.min(self.rate)).clamp(20.0, 0.45 * self.rate);
        if first {
            self.aa_hz = cut;
            self.aa_cut = SvfParams::new(self.rate, self.aa_hz, std::f32::consts::FRAC_1_SQRT_2);
        } else if (self.aa_hz / cut - 1.0).abs() > 1e-3 {
            self.aa_hz *= (cut / self.aa_hz.max(1.0)).powf(glide);
            self.aa_cut = SvfParams::new(self.rate, self.aa_hz, std::f32::consts::FRAC_1_SQRT_2);
        }
        if first {
            let ratio = (self.rate_t / self.rate).clamp(0.0, 1.0);
            self.phase = if ratio >= 0.9999 { 0.0 } else { 1.0 - ratio };
            self.held = [0.0; 2];
        }
        self.fresh = false;
    }
}

impl AqEffect for BitcrushPro {
    fn new(rate: f32) -> Self {
        BitcrushPro {
            rate,
            bits: 5.0,
            rate_t: rate,
            jitter_amt: 0.0,
            jitter: Jitter::new(0.0, 0x1234_5678),
            aa_mix: 0.0,
            aa_hz: 0.42 * rate,
            aa_cut: SvfParams::new(rate, 0.42 * rate, std::f32::consts::FRAC_1_SQRT_2),
            filt: Default::default(),
            cut_hz: 12_000.0f32.min(0.45 * rate),
            res: 0.3,
            filt_mix: 0.0,
            filter_on: false,
            ladder: [Ladder::new(rate); 2],
            phase: 0.0,
            held: [0.0; 2],
            env: 0.0,
            attack: 1.0 - (-1.0 / (0.0005 * rate)).exp(),
            release: 1.0 - (-1.0 / (0.06 * rate)).exp(),
            dither_on: 0.0,
            dither: [Dither::new(0x9e37_79b9), Dither::new(0x51ed_270b)],
            mix: 1.0,
            output: 1.0,
            trace: [0.0; TRACE],
            trace_at: 0,
            fresh: true,
            since: 0,
            targets: [0; 10],
            have_targets: false,
            hold: [0.0; 2],
            last_out: [0.0; 2],
            fade: 1.0,
            fade_step: 1.0 / (0.010 * rate),
        }
    }

    fn reset(&mut self) {
        self.jitter = Jitter::new(0.0, 0x1234_5678);
        self.filt = Default::default();
        self.ladder = [Ladder::new(self.rate); 2];
        self.held = [0.0; 2];
        self.env = 0.0;
        self.dither = [Dither::new(0x9e37_79b9), Dither::new(0x51ed_270b)];
        self.trace = [0.0; TRACE];
        self.trace_at = 0;
        (self.fresh, self.since) = (true, 0);
        self.have_targets = false;
        self.hold = [0.0; 2];
        self.last_out = [0.0; 2];
        self.fade = 1.0;
    }

    fn latency(&self) -> u32 {
        0
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        if !self.have_targets && n > 0 {
            for k in 0..10 {
                self.targets[k] = p.steps.get(k).copied().unwrap_or(0);
            }
            self.have_targets = true;
        }
        for i in 0..n {
            if self.is_jump(&p) {
                self.begin_jump(&p);
            }
            if self.since % STRIDE == 0 { self.follow(&p); }
            self.since += 1;
            let x = [left[i], right[i]];
            // Dither and clock noise only exist while something is playing: the envelope opens them with the sound.
            let mono = x[0].abs().max(x[1].abs());
            let a = if mono > self.env { self.attack } else { self.release };
            self.env += (mono - self.env) * a;
            if self.env < 1e-9 { self.env = 0.0; }
            let gate = (self.env / 1e-4).clamp(0.0, 1.0);

            // Optional anti-alias low-pass before the sample-rate reduction.
            let cut = self.aa_cut;
            let f0 = {
                let a = self.filt[0][0].process_with(x[0], &cut).low;
                self.filt[0][1].process_with(a, &cut).low
            };
            let f1 = {
                let a = self.filt[1][0].process_with(x[1], &cut).low;
                self.filt[1][1].process_with(a, &cut).low
            };
            let aa = [x[0] + (f0 - x[0]) * self.aa_mix, x[1] + (f1 - x[1]) * self.aa_mix];

            // Sample and hold at the target rate, with optional clock jitter.
            let ratio = (self.rate_t / self.rate).clamp(0.0, 1.0);
            if ratio >= 0.9999 {
                self.held = aa;
                self.phase = 0.0;
            } else {
                self.phase += ratio;
                if self.phase >= 1.0 - 1e-6 {
                    self.held = aa;
                    self.phase -= 1.0;
                    if self.jitter_amt > 1e-4 {
                        let off = self.jitter.next_offset() * ratio;
                        self.phase = (self.phase + off).clamp(0.0, 0.99);
                    } else {
                        self.phase = self.phase.clamp(0.0, 0.99);
                    }
                }
            }
            let held = self.held;

            // Mid-tread quantisation with triangular dither, gated by the sound.
            let q = 2f32.powf(1.0 - self.bits);
            let dg = gate * self.dither_on;
            let mut quant = [0.0f32; 2];
            for c in 0..2 {
                let d = if dg > 1e-5 { self.dither[c].next_tpdf() * q * dg } else { 0.0 };
                let y = (((held[c] + d) / q).round() * q).clamp(-1.0, 1.0);
                quant[c] = if y.is_finite() { y } else { 0.0 };
            }
            self.trace[self.trace_at] = quant[0];
            self.trace_at = (self.trace_at + 1) % TRACE;

            // The post ladder filter, smoothly mixed in while it is on.
            let (mut w0, mut w1) = (quant[0], quant[1]);
            if self.filt_mix > 1e-5 || self.filter_on {
                let l0 = self.ladder[0].process_with(quant[0], self.cut_hz, self.res, 0.0);
                let l1 = self.ladder[1].process_with(quant[1], self.cut_hz, self.res, 0.0);
                w0 = quant[0] + (l0 - quant[0]) * self.filt_mix;
                w1 = quant[1] + (l1 - quant[1]) * self.filt_mix;
            } else {
                self.ladder[0].reset();
                self.ladder[1].reset();
            }
            let mut out = [0.0f32; 2];
            for c in 0..2 {
                let wet = if c == 0 { w0 } else { w1 };
                let y = (x[c] + (wet - x[c]) * self.mix) * self.output;
                out[c] = if y.is_finite() { y.clamp(-0.98, 0.98) } else { 0.0 };
            }
            // De-click ramp: from the frozen last output into the new voice.
            if self.fade < 1.0 {
                self.fade = (self.fade + self.fade_step).min(1.0);
                let f = self.fade;
                for c in 0..2 {
                    out[c] = (self.hold[c] * (1.0 - f) + out[c] * f).clamp(-0.98, 0.98);
                }
            }
            self.last_out = out;
            left[i] = out[0];
            right[i] = out[1];
        }
        // What the window draws is the real signal just after the sample-and-hold and the quantiser.
        let mut values = [0.0f32; TRACE];
        for (k, v) in values.iter_mut().enumerate() {
            *v = self.trace[(self.trace_at + k) % TRACE];
        }
        cx.telemetry.curve(0, &values);
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-bitcrush-pro";
    const VST3_ID: [u8; 16] = [0x49, 0x56, 0xd9, 0x34, 0xed, 0xc5, 0x48, 0x8c, 0x9c, 0x72, 0x3c, 0xcc, 0xf6, 0x81, 0xbb, 0xf9];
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
    type Dsp = BitcrushPro;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, null_db, rms, sine, white_noise, Stereo};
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
        run_effect::<BitcrushPro>(RATE, &PARAMS, &steps(settings), &input, 256, None)
    }

    fn tone(hz: f64, amp: f32) -> Stereo {
        Stereo::from_mono(sine(hz, amp, 96_000, RATE))
    }

    #[test]
    fn gate1_bitcrush_pro() {
        let profile = FxProfile { latency_48k: 0, tail_s: 1.2, max_peak: 1.0, wavers: true, ..FxProfile::BASE };
        audit_effect::<BitcrushPro>("AQ Bitcrush Pro", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn bits_set_the_number_of_steps() {
        let level = |bits: &'static str| {
            let s: &'static [(&str, &str)] = Box::leak(Box::new([("bits", bits), ("rate", "Full"), ("tone", "Off"), ("dither", "Off")]));
            let out = play(s, tone(500.0, 0.5)).l;
            let q = 2f32.powf(1.0 - PARAMS[P_BITS].value(PARAMS[P_BITS].parse(bits).unwrap()) as f32);
            let (mut top, mut low) = (0.0f32, 0.0f32);
            for x in &out[48_000..] {
                let k = (x / q).round();
                top = top.max((x / q - k).abs());
                low = low.min(*x);
            }
            (q, top, low)
        };
        // 8 bits: steps of 1/128, every sample on a step.
        let (q8, err8, _) = level("8");
        assert!((q8 - 1.0 / 128.0).abs() < 1e-7);
        assert!(err8 < 1e-4, "8-bit off the grid by {err8}");
        // 4 bits: steps of 1/8, no more than nine heights.
        let (q4, err4, _) = level("4");
        assert!((q4 - 1.0 / 8.0).abs() < 1e-7);
        assert!(err4 < 1e-3, "4-bit off the grid by {err4}");
        let out = play(&[("bits", "4"), ("rate", "Full"), ("tone", "Off")], tone(300.0, 0.5)).l;
        let mut heights: Vec<i32> = out[48_000..].iter().map(|x| (x * 8.0).round() as i32).collect();
        heights.sort_unstable();
        heights.dedup();
        assert!(heights.len() <= 9, "4-bit heights: {heights:?}");
        // 16 bits at full rate with the filter off is almost exactly the sound that went in.
        let input = tone(700.0, 0.3);
        let full = play(&[("bits", "16"), ("rate", "Full"), ("tone", "Off"), ("mix", "100")], input.clone()).l;
        let d = null_db(&full[100..], &input.l[100..]);
        assert!(d < -72.0, "16-bit full-rate null {d:.1} dB");
    }

    #[test]
    fn rate_sets_the_hold_length() {
        let spans_of = |rate: &'static str| {
            let s: &'static [(&str, &str)] = Box::leak(Box::new([("bits", "16"), ("rate", rate), ("tone", "Off"), ("jitter", "0")]));
            let ramp: Vec<f32> = (0..20_000).map(|i| (i as f32 * 0.00005).min(0.95)).collect();
            let out = play(s, Stereo::from_mono(ramp)).l;
            let mut spans = Vec::new();
            // Skip the slow glide from the default Full rate into the chosen rate.
            let mut last = out[12_000];
            let mut start = 12_000usize;
            for (i, x) in out.iter().enumerate().skip(12_001) {
                if (*x - last).abs() > 1e-5 {
                    spans.push(i - start);
                    start = i;
                    last = *x;
                }
            }
            // Drop the cut span at each end of the measuring window.
            if spans.len() > 1 { spans.remove(0); spans.pop(); }
            spans
        };
        for rate in ["12 kHz", "8 kHz", "6 kHz", "4 kHz"] {
            let hz = PARAMS[P_RATE].value(PARAMS[P_RATE].parse(rate).unwrap());
            let want = 48_000.0 / hz;
            let spans = spans_of(rate);
            assert!(!spans.is_empty(), "{rate}");
            let mean = spans.iter().sum::<usize>() as f32 / spans.len() as f32;
            assert!((mean - want).abs() < 0.15, "{rate}: mean hold {mean:.2}, want {want:.2}: {spans:?}");
            let (lo, hi) = (spans.iter().min().unwrap(), spans.iter().max().unwrap());
            assert!(hi - lo <= 1, "{rate}: spans {lo}..{hi}: {spans:?}");
        }
        // Full rate passes every sample.
        let full = spans_of("Full");
        assert!(!full.is_empty() && full.iter().all(|s| *s == 1), "Full: {full:?}");
    }

    #[test]
    fn jitter_varies_the_hold_instants() {
        let spans = |jitter: &'static str| {
            let s: &'static [(&str, &str)] = Box::leak(Box::new([("bits", "16"), ("rate", "2 kHz"), ("tone", "Off"), ("jitter", jitter)]));
            let ramp: Vec<f32> = (0..20_000).map(|i| (i as f32 * 0.00005).min(0.95)).collect();
            let out = play(s, Stereo::from_mono(ramp)).l;
            let mut spans = Vec::new();
            let mut last = out[12_000];
            let mut start = 12_000usize;
            for (i, x) in out.iter().enumerate().skip(12_001) {
                if (*x - last).abs() > 1e-5 {
                    spans.push(i - start);
                    start = i;
                    last = *x;
                }
            }
            if spans.len() > 1 { spans.remove(0); spans.pop(); }
            spans
        };
        let hz = PARAMS[P_RATE].value(PARAMS[P_RATE].parse("2 kHz").unwrap());
        let want = 48_000.0 / hz;
        let steady = spans("0");
        let smean = steady.iter().sum::<usize>() as f32 / steady.len() as f32;
        assert!((smean - want).abs() < 0.15, "steady mean {smean:.2} want {want:.2}");
        let (slo, shi) = (steady.iter().min().unwrap(), steady.iter().max().unwrap());
        assert!(shi - slo <= 1, "steady spans {slo}..{shi}");
        let jittered = spans("100");
        let (lo, hi) = (jittered.iter().min().copied().unwrap_or(0), jittered.iter().max().copied().unwrap_or(0));
        assert!(hi - lo >= 3, "jitter spans {lo}..{hi}: {jittered:?}");
        let mean = jittered.iter().sum::<usize>() as f32 / jittered.len() as f32;
        assert!((mean - want).abs() < 2.0, "mean hold {mean}, want {want:.2}");
    }

    #[test]
    fn anti_aliasing_takes_the_fold_back_down() {
        let hz = PARAMS[P_RATE].value(PARAMS[P_RATE].parse("8 kHz").unwrap());
        let input_hz = hz as f64 - 1_500.0;
        let alias = |aa: &'static str| {
            let s: &'static [(&str, &str)] = Box::leak(Box::new([("bits", "16"), ("rate", "8 kHz"), ("anti_alias", aa), ("tone", "Off"), ("jitter", "0")]));
            let out = play(s, tone(input_hz, 0.3)).l;
            // At the chosen rate this tone folds to 1.5 kHz.
            level_at(&out[48_000..], 1_500.0, RATE)
        };
        let (off, on) = (alias("Off"), alias("On"));
        assert!(off > 0.05, "without anti-alias the fold is there: {off:.3}");
        assert!(on < off * 0.25, "anti-alias fold {on:.3} vs {off:.3}");
    }

    #[test]
    fn dither_trades_harmonics_for_noise_but_only_with_sound() {
        let run = |dither: &'static str| {
            let s: &'static [(&str, &str)] = Box::leak(Box::new([("bits", "8"), ("rate", "Full"), ("dither", dither), ("tone", "Off")]));
            let input = tone(997.0, 0.25);
            let out = play(s, input.clone()).l;
            let h3 = 20.0 * (level_at(&out[48_000..], 2_991.0, RATE) / level_at(&out[48_000..], 997.0, RATE)).max(1e-12).log10();
            let err: Vec<f32> = out[48_000..].iter().zip(&input.l[48_000..]).map(|(y, x)| y - x).collect();
            (h3, rms(&err))
        };
        let (h_off, e_off) = run("Off");
        let (h_on, e_on) = run("On");
        assert!(e_on > e_off * 1.15, "dither adds noise: {e_on:.5} vs {e_off:.5}");
        assert!(h_on < h_off - 6.0, "dither breaks the harmonic: {h_on:.1} vs {h_off:.1} dB");
        // Silence stays exactly silent with dither on.
        let quiet = Stereo::silence(24_000);
        let out = play(&[("bits", "8"), ("rate", "12 kHz"), ("dither", "On"), ("tone", "Off")], quiet);
        assert!(out.peak() == 0.0, "dither makes noise from silence: {:.2e}", out.peak());
    }

    #[test]
    fn the_ladder_filter_has_a_four_pole_slope_and_a_resonant_peak() {
        let gain_at = |hz: f64, cut: &'static str, res: &'static str| {
            let s: &'static [(&str, &str)] = Box::leak(Box::new([
                ("bits", "16"), ("rate", "Full"), ("anti_alias", "Off"), ("dither", "Off"), ("jitter", "0"),
                ("tone", cut), ("resonance", res), ("mix", "100"), ("output", "0"),
            ]));
            let out = play(s, tone(hz, 0.02)).l;
            level_at(&out[48_000..], hz, RATE) / 0.02
        };
        let (low, mid, high) = (gain_at(500.0, "2 kHz", "0"), gain_at(2_000.0, "2 kHz", "0"), gain_at(8_000.0, "2 kHz", "0"));
        assert!((20.0 * low.log10()).abs() < 1.3, "500 Hz: {:.2} dB", 20.0 * low.log10());
        let mid_db = 20.0 * mid.log10();
        assert!(mid_db < -8.0 && mid_db > -15.0, "2 kHz at the corner: {mid_db:.1} dB");
        assert!(20.0 * high.log10() < -35.0, "8 kHz: {:.1} dB", 20.0 * high.log10());
        // Resonance lifts the corner.
        let dull = 20.0 * gain_at(2_000.0, "2 kHz", "0").log10();
        let sharp = 20.0 * gain_at(2_000.0, "2 kHz", "100").log10();
        assert!(sharp > dull + 8.0, "resonance peak {sharp:.1} dB vs {dull:.1} dB");
        // Off leaves the signal as it was (apart from the bit depth).
        let flat = gain_at(8_000.0, "Off", "0");
        let open = gain_at(8_000.0, "20 kHz", "0");
        assert!((20.0 * (flat / open).log10()).abs() < 1.5, "filter off: {:.2} dB vs {:.2} dB", 20.0 * flat.log10(), 20.0 * open.log10());
    }

    #[test]
    fn mix_blends_the_dry_and_the_crushed_sound() {
        let input = tone(700.0, 0.3);
        let base = &[("bits", "6"), ("rate", "Full"), ("tone", "Off"), ("output", "0")];
        let with = |extra: &[(&'static str, &'static str)]| {
            let mut v = base.to_vec();
            v.extend_from_slice(extra);
            let s: &'static [(&str, &str)] = Box::leak(v.into_boxed_slice());
            play(s, input.clone()).l
        };
        let dry = with(&[("mix", "0")]);
        let d = null_db(&dry[100..], &input.l[100..]);
        assert!(d < -110.0, "mix 0 null {d:.1} dB");
        let wet = with(&[("mix", "100")]);
        let half = with(&[("mix", "50")]);
        let sum: Vec<f32> = (100..48_000).map(|i| 0.5 * (input.l[i] + wet[i])).collect();
        let err = null_db(&half[100..], &sum);
        assert!(err < -100.0, "half mix differs by {err:.1} dB");
    }

    #[test]
    fn output_trim_is_in_decibels_and_never_goes_over_the_ceiling() {
        let input = tone(700.0, 0.2);
        let level = |out: &'static str| {
            let s: &'static [(&str, &str)] = Box::leak(Box::new([("bits", "10"), ("rate", "12 kHz"), ("tone", "Off"), ("output", out)]));
            rms(&play(s, input.clone()).l[24_000..])
        };
        let base = level("0");
        assert!((20.0 * (level("6") / base).log10() - 6.0).abs() < 0.05);
        assert!((20.0 * (level("-6") / base).log10() + 6.0).abs() < 0.05);
        // Even at full output and resonance, the final ceiling holds.
        let loud = play(&[("bits", "1"), ("rate", "400"), ("tone", "200 Hz"), ("resonance", "100"), ("output", "12")], tone(300.0, 0.9));
        assert!(loud.iter().all(|x| x.is_finite() && x.abs() <= 0.981), "peak {:.3}", loud.peak());
    }

    #[test]
    fn the_clock_samples_at_once_and_full_rate_is_sample_aligned() {
        // Full rate, 16 bits, no filter: the output is the input, sample for sample, with no delay.
        let input = tone(700.0, 0.3);
        let out = play(&[("bits", "16"), ("rate", "Full"), ("tone", "Off"), ("mix", "100")], input.clone()).l;
        let d = null_db(&out[100..], &input.l[100..]);
        assert!(d < -72.0, "full rate null {d:.1} dB");
        // The default settings are at full rate: an impulse comes out on its own frame, zero declared latency.
        let mut v = vec![0.0f32; 4096];
        v[64] = 0.9;
        let out = play(&[], Stereo::from_mono(v.clone())).l;
        let top = (0..out.len()).max_by(|a, b| out[*a].abs().total_cmp(&out[*b].abs())).unwrap();
        assert_eq!(top, 64, "impulse came out at {top}");
        assert!(out[64] > 0.5, "impulse amplitude {:.3}", out[64]);
        // With the sample-and-hold clock running the first instant is sample 0: an impulse there comes out at once.
        let mut v0 = vec![0.0f32; 2048];
        v0[0] = 0.9;
        let out = play(&[("bits", "16"), ("rate", "12 kHz"), ("tone", "Off")], Stereo::from_mono(v0)).l;
        assert!(out[0] > 0.8 && out[1] > 0.8 && out[4].abs() < 1e-3, "clock start: {} {} {}", out[0], out[1], out[4]);
        // An impulse between two clock instants is what a sample-and-hold drops; that is the reduction, not latency.
        let mut between = vec![0.0f32; 2048];
        between[2] = 0.9;
        let out = play(&[("bits", "16"), ("rate", "12 kHz"), ("tone", "Off")], Stereo::from_mono(between)).l;
        let leaked = out.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(leaked < 1e-6, "an impulse between hold instants leaked: {leaked:.3}");
    }

    #[test]
    fn silence_before_and_after_a_burst_stays_silent() {
        let n = 72_000usize;
        let quiet = Stereo::silence(24_000);
        let out = play(&[("dither", "On"), ("jitter", "50"), ("mix", "100")], quiet);
        assert!(out.peak() == 0.0, "silence in gives {:.2e} out", out.peak());
        let mut input = Stereo::silence(n);
        for i in 0..4_096 {
            let v = 0.5 * (i as f32 * 0.07).sin();
            input.l[i] = v;
            input.r[i] = v;
        }
        let out = play(&[("dither", "On"), ("jitter", "50"), ("tone", "4 kHz"), ("resonance", "40")], input);
        let tail = out.l[4_096 + 43_200..].iter().chain(&out.r[4_096 + 43_200..]).fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(tail < 1e-6, "after the burst: {tail:.2e}");
    }

    #[test]
    fn bypass_is_exact_and_the_power_switch_does_not_click() {
        let a = aq_suite::runtime::audit_bypass::<Plugin>().expect("AQ Bitcrush Pro bypass/PDC");
        assert_eq!(a.latency, 0);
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
        let natural = out.l[2_000..11_000].windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
        let jump = out.l.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
        assert!(jump <= natural * 1.3 + 0.01, "power switch jumps {jump:.4} vs natural {natural:.4}");
    }

    #[test]
    fn moving_the_controls_does_not_click() {
        let frames = 48_000usize;
        let input = Stereo::from_mono(sine(220.0, 0.25, frames, RATE));
        let mut out = input.clone();
        let mut dsp = BitcrushPro::new(RATE);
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
            let mut s = steps(&[("bits", "8"), ("rate", "8 kHz"), ("tone", "6 kHz")]);
            s[P_BITS] = tri(k, 15);
            s[P_RATE] = 300 + tri(k, 220);
            s[P_JITTER] = tri(k, 100);
            s[P_TONE] = 300 + tri(k, 250);
            s[P_RES] = tri(k, 100);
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
        assert!(step < 0.9, "largest jump {step:.4}");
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
    fn dragging_bits_and_rate_moves_them_and_is_one_gesture_each() {
        use aq_ui::lemon_small_fx::editor::{Btn, Extension, Mods};
        let binding = aq_ui::AqBinding::new(&AQ, aq_ui::AqPresetBank::from_entries(&AQ, PRESETS));
        let (w, h) = AQ.size.dims();
        let mut c = os_ui::Canvas::new(w, h, 1.0).unwrap();
        let _ = binding.editor.render_view(&mut c, &binding.model());
        assert!(binding.editor.render_issues().is_empty(), "{:?}", binding.editor.render_issues());
        let plot = binding.editor.frame().plot.unwrap();
        let (_, right) = panels(plot);
        let s = strip_rect(right);
        let bt = bits_track(s);
        let rt = rate_track(s);
        let host = std::sync::Arc::new(Host::default());
        let context: std::sync::Arc<dyn aq_suite::nih_plug::prelude::GuiContext> = host.clone();
        let mods = Mods { ctrl: false, shift: false, alt: false };
        // Drag bits from 6 to 8.
        let bx = bits_handle_x(s, binding.params.v(P_BITS));
        let tx = bits_handle_x(s, 7);
        assert!(binding.editor.down(bx, bt.cy(), Btn::Left, mods, false, Some(&context)));
        for k in 1..=6 { binding.editor.moved(bx + (tx - bx) * k as f32 / 6.0, bt.cy()); }
        binding.editor.up(Btn::Left, Some(&context));
        assert_eq!(binding.params.v(P_BITS), 7, "bits step");
        // Drag rate from 8 kHz to 8 kHz? start 8 kHz; drag to 16 kHz (step 375).
        let rx = rate_handle_x(s, binding.params.v(P_RATE));
        let tx = rate_handle_x(s, rate_step_of(16_000.0));
        assert!(binding.editor.down(rx, rt.cy(), Btn::Left, mods, false, Some(&context)));
        for k in 1..=6 { binding.editor.moved(rx + (tx - rx) * k as f32 / 6.0, rt.cy()); }
        binding.editor.up(Btn::Left, Some(&context));
        let hz = PARAMS[P_RATE].value(binding.params.v(P_RATE));
        assert!((hz / 16_000.0 - 1.0).abs() < 0.06, "rate {hz} Hz");
        let heard: Vec<usize> = host.0.iter().map(|n| n.load(std::sync::atomic::Ordering::Relaxed)).collect();
        assert!(heard[0] == 2 && heard[2] == 2, "two gestures: {heard:?}");
    }

    // ---------------------------------------------------------------------------------------------- de-click

    /// A smooth, transient-free probe (the kind the independent control uses for click measurements).
    fn smooth_probe(rate: f32, frames: usize) -> Stereo {
        use std::f64::consts::TAU;
        let (mut l, mut r) = (vec![0.0f32; frames], vec![0.0f32; frames]);
        for i in 0..frames {
            let t = i as f64 / f64::from(rate);
            let a = (TAU * 130.81 * t).sin() * 0.30;
            let b = (TAU * 277.18 * t + 0.4).sin() * 0.10;
            let c = (TAU * 622.25 * t + 1.1).sin() * 0.045;
            l[i] = (a + b + c) as f32;
            r[i] = (a * 0.92 + b * 1.05 + (TAU * 622.25 * t + 1.7).sin() * 0.04) as f32;
        }
        Stereo { l, r }
    }

    /// A rich programme without transients: ten tones with slow envelopes.
    fn rich_program(rate: f32, frames: usize) -> Stereo {
        use std::f64::consts::TAU;
        let freqs = [82.41f64, 110.0, 164.81, 220.0, 329.63, 554.37, 880.0, 1_318.51, 2_637.02, 5_274.04];
        let amps = [0.16f32, 0.14, 0.12, 0.10, 0.085, 0.07, 0.06, 0.05, 0.04, 0.03];
        let (mut l, mut r) = (vec![0.0f32; frames], vec![0.0f32; frames]);
        for i in 0..frames {
            let t = i as f64 / f64::from(rate);
            let (mut sl, mut sr) = (0.0f64, 0.0f64);
            for (k, (&f, &a)) in freqs.iter().zip(amps.iter()).enumerate() {
                let env = 0.75 + 0.25 * (TAU * (0.11 + 0.03 * k as f64) * t + k as f64).sin();
                let v = f64::from(a) * env * (TAU * f * t).sin();
                if k % 3 == 1 {
                    sl += v * 0.7;
                    sr -= v * 0.7;
                } else if k % 3 == 2 {
                    sl += v * 0.85;
                    sr += v * 0.55;
                } else {
                    sl += v;
                    sr += v * 0.9;
                }
            }
            l[i] = sl as f32;
            r[i] = sr as f32;
        }
        Stereo { l, r }
    }

    fn max_step_range(out: &Stereo, from: usize, to: usize) -> f32 {
        let to = to.min(out.frames());
        let from = from.min(to);
        let one = |c: &[f32]| {
            if to <= from + 1 { return 0.0; }
            c[from..to].windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()))
        };
        one(&out.l).max(one(&out.r))
    }

    /// Plays segments of (frames, steps), splitting blocks at segment boundaries like a host changing a preset.
    fn play_segments(rate: f32, input: &Stereo, block: usize, segments: &[(usize, Vec<i32>)]) -> Stereo {
        let mut dsp = BitcrushPro::new(rate);
        dsp.prepare(rate);
        dsp.reset();
        let mut out = input.clone();
        let total = input.frames();
        let block = block.max(1);
        let mut seg_start = 0usize;
        let mut seg = 0usize;
        let mut at = 0usize;
        while at < total && seg < segments.len() {
            let (len, ref steps) = segments[seg];
            let seg_end = (seg_start + len).min(total);
            while at < seg_end {
                let to = (at + block).min(seg_end);
                let params = ParamView { steps, defs: &PARAMS };
                let mut cx = ProcessCtx {
                    params, rate, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[],
                    telemetry: &aq_suite::core::NoTelemetry, sample: at as u64,
                };
                dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            seg_start = seg_end;
            seg += 1;
        }
        out
    }

    /// Natural adjacent-sample slope of a destination patch on the smooth probe (second half, after settling).
    fn natural_step(rate: f32, steps: &[i32]) -> f32 {
        let frames = ((0.22 * rate) as usize).max(4096);
        let probe = smooth_probe(rate, frames);
        let out = play_segments(rate, &probe, 64, &[(frames, steps.to_vec())]);
        max_step_range(&out, frames / 2, frames)
    }

    /// Control P7-style bound: 1.8 x the largest of before, settled destination and natural destination, + 0.03.
    fn bound_of(before: f32, steady: f32, natural: f32) -> f32 {
        before.max(steady).max(natural) * 1.8 + 0.03
    }

    #[test]
    fn preset_changes_stay_inside_the_smooth_click_bound_at_every_rate_and_block() {
        let presets = resolve_params(&PARAMS, PRESETS);
        let starts: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        for rate in [44_100.0f32, 48_000.0, 96_000.0, 192_000.0] {
            let seg = ((0.06 * rate) as usize).max(2048);
            let mut seq: Vec<(usize, Vec<i32>)> = vec![(seg, starts.clone())];
            let mut labels: Vec<String> = vec!["default".into()];
            for p in &presets {
                seq.push((seg, p.steps.clone()));
                labels.push(p.name.clone());
            }
            seq.push((seg, starts.clone()));
            labels.push("default".into());
            let total: usize = seq.iter().map(|(n, _)| *n).sum();
            let probe = smooth_probe(rate, total);
            let mut natural = vec![natural_step(rate, &starts)];
            for p in &presets { natural.push(natural_step(rate, &p.steps)); }
            natural.push(natural_step(rate, &starts));
            for block in [1usize, 7, 64, 2048] {
                let out = play_segments(rate, &probe, block, &seq);
                let win = ((0.03 * rate) as usize).max(32).min(seg / 2);
                let mut base = 0usize;
                for s in 0..seq.len() {
                    let len = seq[s].0;
                    if s > 0 {
                        let before = max_step_range(&out, base.saturating_sub(64), base);
                        let after = max_step_range(&out, base - 1, base + win);
                        let steady = max_step_range(&out, base + win, base + len);
                        let bound = bound_of(before, steady, natural[s]);
                        assert!(after <= bound && after <= 3.0,
                            "→ {:?} @{rate}/{block}: salto {after:.4} > limite {bound:.4} (prima {before:.4}, stabile {steady:.4}, naturale {:.4})",
                            labels[s], natural[s]);
                    }
                    base += len;
                }
            }
        }
    }

    fn knob_check(rate: f32, block: usize, k: usize, lo: i32, hi: i32) {
        let starts: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        let seg = ((0.15 * rate) as usize).max(2048);
        let mut s_hi = starts.clone(); s_hi[k] = hi;
        let mut s_lo = starts.clone(); s_lo[k] = lo;
        let seq: Vec<(usize, Vec<i32>)> = vec![
            (seg, starts.clone()), (seg, s_hi.clone()), (seg, starts.clone()), (seg, s_lo.clone()), (seg, starts.clone()),
        ];
        let total: usize = seq.iter().map(|(n, _)| *n).sum();
        let probe = smooth_probe(rate, total);
        let nat_start = natural_step(rate, &starts);
        let nat_hi = natural_step(rate, &s_hi);
        let nat_lo = natural_step(rate, &s_lo);
        let bounds_of = [nat_start, nat_hi, nat_start, nat_lo, nat_start];
        let out = play_segments(rate, &probe, block, &seq);
        let win = ((0.03 * rate) as usize).max(32).min(seg / 2);
        let mut base = 0usize;
        for s in 0..seq.len() {
            let len = seq[s].0;
            if s > 0 {
                let before = max_step_range(&out, base.saturating_sub(64), base);
                let after = max_step_range(&out, base - 1, base + win);
                let steady = max_step_range(&out, base + win, base + len);
                let bound = bound_of(before, steady, bounds_of[s]);
                assert!(!(after > bound && after > 0.02),
                    "manopola {} fase {s} @{rate}/{block}: salto {after:.4} > limite {bound:.4} (prima {before:.4}, stabile {steady:.4}, naturale {:.4})",
                    PARAMS[k].id, bounds_of[s]);
            }
            base += len;
        }
    }

    #[test]
    fn knob_jumps_stay_inside_the_smooth_click_bound() {
        // Every control at 48 kHz / 64: start, max, start, min, start.
        for k in 0..PARAMS.len() {
            let (lo, hi) = match PARAMS[k].scale {
                Scale::Even { steps, .. } => (0, steps),
                Scale::Ratio { .. } => (0, 600),
                Scale::Names(names) => (0, names.len() as i32 - 1),
            };
            if lo == hi { continue; }
            knob_check(48_000.0, 64, k, lo, hi);
        }
        // Bits and Rate through the whole rate × block matrix.
        for k in [P_BITS, P_RATE] {
            let (lo, hi) = match PARAMS[k].scale {
                Scale::Even { steps, .. } => (0, steps),
                Scale::Ratio { .. } => (0, 600),
                Scale::Names(names) => (0, names.len() as i32 - 1),
            };
            for rate in [44_100.0f32, 48_000.0, 96_000.0, 192_000.0] {
                for block in [1usize, 7, 64, 2048] {
                    knob_check(rate, block, k, lo, hi);
                }
            }
        }
    }

    #[test]
    fn preset_changes_on_music_do_not_click() {
        let presets = resolve_params(&PARAMS, PRESETS);
        let starts: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        let rate = 48_000.0f32;
        let seg = 12_000usize;
        let mut seq: Vec<(usize, Vec<i32>)> = vec![(seg, starts.clone())];
        let mut labels: Vec<String> = vec!["default".into()];
        for p in &presets {
            seq.push((seg, p.steps.clone()));
            labels.push(p.name.clone());
        }
        seq.push((seg, starts.clone()));
        labels.push("default".into());
        let total: usize = seq.iter().map(|(n, _)| *n).sum();
        // Two programme signals: ten smooth tones and the full song of the suite.
        for (kind, program) in [("rich_program", rich_program(rate, total)), ("song", aq_suite::audit::song(rate, total))] {
            let out = play_segments(rate, &program, 64, &seq);
            let win = 1_440usize;
            let mut base = 0usize;
            for s in 0..seq.len() {
                let len = seq[s].0;
                if s > 0 {
                    let before = max_step_range(&out, base.saturating_sub(64), base);
                    let after = max_step_range(&out, base - 1, base + win);
                    let steady = max_step_range(&out, base + win, base + len);
                    let nat = natural_step(rate, &seq[s].1);
                    let bound = bound_of(before, steady, nat);
                    assert!(after <= bound, "{kind} → {:?}: salto {after:.4} > limite {bound:.4} (prima {before:.4}, stabile {steady:.4}, naturale {nat:.4})", labels[s]);
                }
                base += len;
            }
        }
    }
}
