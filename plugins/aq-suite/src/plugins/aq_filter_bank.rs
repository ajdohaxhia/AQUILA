// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Filter Bank: eight resonant state-variable filters spread across the spectrum, routed in parallel or in
//! series, each band placed on the stereo field, with an eight-step sequencer that opens one band at a time and can
//! follow the song.
//!
//! Model: each band is a trapezoidal zero-delay-feedback state-variable filter (A. Simper, "Linear and non-linear
//! digital filter design", 2000; `aq-dsp` SVF) with prewarped cutoff and the same Q law as AQ Sweep Filter:
//! Q = 0.707 × 2^(4.4 × Resonance/100), from 0.707 (-3.0 dB at the cutoff) to 14.9 (+23.5 dB at the cutoff). The
//! eight cutoffs are geometric around the bank's base frequency: `f_k = base · 2^((k/7 - 0.5) · (1 + 3·Spread/100))`,
//! so Spread runs from one octave (0 %) to four octaves (100 %) from the lowest band to the highest. Type selects the
//! output of every filter: 12 dB/octave Low Pass, Band Pass (peak gain Q), High Pass or Notch.
//!  - **Parallel** sums the eight outputs with band gains 0.125 (low, high, notch) or 0.35 (band pass), so a flat
//!    bank of low passes passes the lows at unity and a band-pass bank sits around -6 dB of broadband level.
//!  - **Serial** feeds each band into the next and sums the taps (a chain whose stages are all heard): the upper
//!    bands are shaped by the lower ones, which steepens the slopes and narrows the peaks.
//! Each band is placed by an equal-power pan: `pan_k = (Pan/100) · (2k/7 - 1)`, with `gL = √2 cos((pan_k+1)π/4)` and
//! `gR = √2 sin((pan_k+1)π/4)`: Pan 0 is a mono bank, Pan 100 puts band 0 at the far left and band 7 at the far right.
//! The eight-step sequencer accents one band per step: with Seq 0 all bands are at unity; at Seq 100 the chosen band
//! is at unity and the others at 0.1 (-20 dB). The steps are 12 ms smoothed, so a step never clicks. In Free the
//! sequencer runs at Rate steps per second; with Sync a step lasts four, two, one, two thirds, half or a quarter of a
//! beat, so `step = floor(beats / cycle) mod 8` and the same place in the song always opens the same band. Zero
//! latency; the output is soft-limited at 0.85 / 0.995.
//!
//! Sources: A. Simper, "Linear and non-linear digital filter design", 2000; V. Välimäki and T. Huovilainen,
//! "Oscillator and filter algorithms for virtual analog synthesis", Computer Music Journal, 2006; U. Zölzer (ed.),
//! "DAFX: Digital Audio Effects", 2nd ed., Wiley, 2011; R. Bristow-Johnson, "Cookbook formulae for audio EQ biquad
//! filter coefficients", 1994.
//!
//! The picture is what the eight filters do together, over the sound that comes out of them, with a light for each: the
//! one whose step it is shines. One handle for Base and Resonance, one for how far apart they stand.

use aq_dsp::filter::{Svf, SvfOutput, SvfParams};
use aq_dsp::math::{flush, sanitize, soft_limit, Complex};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx, readout};
use aq_suite::graph::{Analyzer, Graph};
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::machine;
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::control::{decibels, hertz, names, percent, Scale};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Rect};

const P_MODE: usize = 1;
const P_KIND: usize = 2;
const P_BASE: usize = 3;
const P_SPREAD: usize = 4;
const P_RES: usize = 5;
const P_SEQ: usize = 6;
const P_RATE: usize = 7;
const P_SYNC: usize = 8;
const P_PAN: usize = 9;
const P_OUTPUT: usize = 10;

pub const PARAMS: [Param; 11] = [
    power("bypass"),
    names("mode", "Mode", &["Parallel", "Serial"], 0),
    names("type", "Type", &["Low Pass", "Band Pass", "High Pass", "Notch"], 0),
    // The starting state is an open, gentle bank at 2 kHz: it passes a song at about its own level (within ±1 dB).
    hertz("base", "Base", 100.0, 2_000.0, 600), // 2 kHz
    percent("spread", "Spread", 0, 100, 0),
    percent("resonance", "Resonance", 0, 100, 10),
    percent("seq", "Steps", 0, 100, 0),
    // 0.5-16 steps/s in 0.1 steps with one decimal: every step reads back losslessly ("1.7 Hz").
    Param { id: "rate", name: "Rate", scale: aq_ui::Scale::Even { min: 0.5, max: 16.0, steps: 155, digits: 1, unit: " Hz", low: "" }, start: 12 }, // 1.7 steps/s
    names("sync", "Sync", &["Free", "1/1", "1/2", "1/4", "1/4T", "1/8", "1/16"], 0),
    percent("pan", "Pan", 0, 100, 20),
    decibels("output", "Output", -12, 6, 0),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::EqCurve)
    .with_title("EIGHT FILTERS")
    .with_columns(8)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Filter Bank",
    short: "Filter Bank",
    about: "Eight parallel or serial resonant filters with per-band pan, LP/BP/HP/notch modes and a step sequencer",
    category: "Filter",
    family: Modulation,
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
    ("Open Bank", &[("type", "Notch"), ("base", "1.2 kHz"), ("spread", "50"), ("resonance", "60"), ("seq", "0"), ("pan", "30"), ("output", "0.5")]),
    ("Vocal Formants", &[("type", "Band Pass"), ("base", "600 Hz"), ("spread", "35"), ("resonance", "70"), ("seq", "0"), ("pan", "30"), ("output", "-6")]),
    ("High Bank", &[("type", "High Pass"), ("base", "400 Hz"), ("spread", "50"), ("resonance", "40"), ("seq", "0"), ("pan", "40"), ("output", "0")]),
    ("Notch Comb", &[("type", "Notch"), ("base", "800 Hz"), ("spread", "70"), ("resonance", "60"), ("seq", "0"), ("pan", "50"), ("output", "0")]),
    ("Serial Lowpass", &[("mode", "Serial"), ("type", "Low Pass"), ("base", "500 Hz"), ("spread", "30"), ("resonance", "35"), ("seq", "0"), ("pan", "0"), ("output", "-6.5")]),
    ("Serial Band Chain", &[("mode", "Serial"), ("type", "Band Pass"), ("base", "700 Hz"), ("spread", "25"), ("resonance", "55"), ("seq", "0"), ("pan", "0"), ("output", "-10")]),
    ("Step Sweep", &[("type", "Band Pass"), ("base", "500 Hz"), ("spread", "60"), ("resonance", "65"), ("seq", "80"), ("sync", "1/4"), ("pan", "60"), ("output", "-4")]),
    ("Eighth Bands", &[("type", "Band Pass"), ("base", "500 Hz"), ("spread", "60"), ("resonance", "60"), ("seq", "85"), ("sync", "1/8"), ("pan", "80"), ("output", "-3.5")]),
    ("Sixteenth Pulse", &[("type", "Low Pass"), ("base", "600 Hz"), ("spread", "55"), ("resonance", "50"), ("seq", "90"), ("sync", "1/16"), ("pan", "70"), ("output", "3")]),
    ("Slow Steps", &[("type", "Band Pass"), ("base", "400 Hz"), ("spread", "70"), ("resonance", "75"), ("seq", "70"), ("sync", "1/2"), ("pan", "50"), ("output", "-3.5")]),
    ("Triplet Motion", &[("type", "High Pass"), ("base", "300 Hz"), ("spread", "80"), ("resonance", "55"), ("seq", "75"), ("sync", "1/4T"), ("pan", "90"), ("output", "0")]),
    ("Wide Stereo", &[("type", "Band Pass"), ("base", "700 Hz"), ("spread", "90"), ("resonance", "65"), ("seq", "0"), ("pan", "100"), ("output", "-6")]),
    ("Center Bank", &[("type", "Band Pass"), ("base", "700 Hz"), ("spread", "90"), ("resonance", "65"), ("seq", "0"), ("pan", "0"), ("output", "-6")]),
    ("Free 0.7 Sweep", &[("type", "Low Pass"), ("base", "500 Hz"), ("spread", "50"), ("resonance", "60"), ("seq", "70"), ("rate", "0.70"), ("pan", "60"), ("output", "3.5")]),
    ("Free 5 Step", &[("type", "Band Pass"), ("base", "600 Hz"), ("spread", "50"), ("resonance", "50"), ("seq", "80"), ("rate", "5.00"), ("pan", "75"), ("output", "-3")]),
    ("Free 12 Fast", &[("type", "Low Pass"), ("base", "900 Hz"), ("spread", "45"), ("resonance", "35"), ("seq", "85"), ("rate", "12.0"), ("pan", "40"), ("output", "2.5")]),
];

// -------------------------------------------------------------------------------------------------------- the sound

const BANDS: usize = 8;
const STRIDE: usize = 16;
const CYCLE: [f64; 7] = [0.0, 4.0, 2.0, 1.0, 2.0 / 3.0, 0.5, 0.25];
const Q_MIN: f32 = std::f32::consts::FRAC_1_SQRT_2;
const Q_RANGE: f32 = 4.4;
const GAIN_LP: f32 = 0.125;
const GAIN_BP: f32 = 0.35;
const STEP_DEPTH: f32 = 0.9;
const KNEE: f32 = 0.85;
const CEIL: f32 = 0.995;
const SHOW_RATE: f32 = 48_000.0;
const GRAPH_TOP: f32 = 24.0;

fn q_of(res: f32) -> f32 {
    Q_MIN * 2f32.powf(Q_RANGE * res.clamp(0.0, 100.0) / 100.0)
}

fn band_gain(kind: i32) -> f32 {
    if kind == 1 { GAIN_BP } else { GAIN_LP }
}

fn band_centers(base: f32, spread: f32, rate: f32) -> [f32; BANDS] {
    let span = 1.0 + 3.0 * spread.clamp(0.0, 100.0) / 100.0;
    std::array::from_fn(|k| (base * 2f32.powf((k as f32 / 7.0 - 0.5) * span)).clamp(20.0, 0.45 * rate))
}

fn pan_gains(pan: f32, k: usize) -> (f32, f32) {
    let p = (pan.clamp(0.0, 100.0) / 100.0) * (2.0 * k as f32 / 7.0 - 1.0);
    let theta = (p + 1.0) * std::f32::consts::FRAC_PI_4;
    let (s, c) = theta.sin_cos();
    (std::f32::consts::SQRT_2 * c, std::f32::consts::SQRT_2 * s)
}

fn kind_lookup(kind: i32) -> SvfOutput {
    match kind {
        1 => SvfOutput::Band,
        2 => SvfOutput::High,
        3 => SvfOutput::Notch,
        _ => SvfOutput::Low,
    }
}

#[inline]
fn select(kind: i32, o: &aq_dsp::filter::SvfOutputs) -> f32 {
    match kind {
        1 => o.band,
        2 => o.high,
        3 => o.notch,
        _ => o.low,
    }
}

/// The complex response of one band at `hz`.
fn band_response(kind: i32, f: f32, q: f32, hz: f32, rate: f32) -> Complex {
    SvfParams::new(rate, f, q).response(rate, hz, kind_lookup(kind))
}

/// The response of the whole bank in dB at `hz` (left channel, with the pan pattern).
#[allow(clippy::too_many_arguments)]
fn bank_response_db(mode: i32, kind: i32, base: f32, spread: f32, res: f32, pan: f32, output: f32, hz: f32, rate: f32) -> f32 {
    let fs = band_centers(base, spread, rate);
    let q = q_of(res);
    let g = band_gain(kind);
    let mut sum = Complex::new(0.0, 0.0);
    if mode == 0 {
        for k in 0..BANDS {
            let (gl, _) = pan_gains(pan, k);
            sum = sum.add(band_response(kind, fs[k], q, hz, rate).scale(f64::from(g * gl)));
        }
    } else {
        let mut chain = Complex::new(1.0, 0.0);
        for k in 0..BANDS {
            let (gl, _) = pan_gains(pan, k);
            chain = chain.mul(band_response(kind, fs[k], q, hz, rate));
            sum = sum.add(chain.scale(f64::from(g * gl)));
        }
    }
    let db = 20.0 * sum.magnitude().max(1e-12).log10();
    (db + f64::from(output)) as f32
}

pub struct FilterBank {
    rate: f32,
    par: [[Svf; BANDS]; 2],
    ser: [[Svf; BANDS]; 2],
    params: [SvfParams; BANDS],
    band_g: [f32; BANDS],
    gl: [f32; BANDS],
    gr: [f32; BANDS],
    analyzer: Analyzer,
    mode: f32,
    mode_to: f32,
    kind_w: [f32; 4],
    kind_to: [f32; 4],
    base: f32,
    spread: f32,
    res: f32,
    seq: f32,
    rate_hz: f32,
    pan: f32,
    output: f32,
    gain_out: f32,
    step: usize,
    seq_phase: f32,
    free_steps: f64,
    fresh: bool,
    since: usize,
}

impl FilterBank {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (0.015 * self.rate)).exp() };
        let to = |now: &mut f32, want: f32| *now += (want - *now) * glide;
        to(&mut self.base, p.f(P_BASE));
        to(&mut self.spread, p.f(P_SPREAD));
        to(&mut self.res, p.f(P_RES));
        to(&mut self.seq, p.f(P_SEQ));
        to(&mut self.rate_hz, p.f(P_RATE));
        to(&mut self.pan, p.f(P_PAN));
        to(&mut self.output, p.f(P_OUTPUT));
        to(&mut self.gain_out, 10f32.powf(self.output / 20.0));
        let mode_target = if p.i(P_MODE) == 0 { 0.0 } else { 1.0 };
        self.mode += (mode_target - self.mode) * glide;
        let k = p.i(P_KIND).clamp(0, 3) as usize;
        self.kind_to = std::array::from_fn(|j| if j == k { 1.0 } else { 0.0 });
        for (now, want) in self.kind_w.iter_mut().zip(&self.kind_to) {
            *now += (*want - *now) * glide;
        }
        let fs = band_centers(self.base, self.spread, self.rate);
        let q = q_of(self.res);
        for k in 0..BANDS {
            self.params[k] = SvfParams::new(self.rate, fs[k], q);
            let (gl, gr) = pan_gains(self.pan, k);
            self.gl[k] = gl;
            self.gr[k] = gr;
        }
        self.fresh = false;
    }
}

impl AqEffect for FilterBank {
    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1.0 { rate } else { 48_000.0 };
        let fs = band_centers(2_000.0, 0.0, rate);
        let q = q_of(10.0);
        let params: [SvfParams; BANDS] = std::array::from_fn(|k| SvfParams::new(rate, fs[k], q));
        let gl: [f32; BANDS] = std::array::from_fn(|k| pan_gains(20.0, k).0);
        let gr: [f32; BANDS] = std::array::from_fn(|k| pan_gains(20.0, k).1);
        FilterBank {
            rate,
            par: [[Svf::new(); BANDS]; 2],
            ser: [[Svf::new(); BANDS]; 2],
            params,
            band_g: [1.0; BANDS],
            gl,
            gr,
            analyzer: Analyzer::new(rate),
            mode: 0.0,
            mode_to: 0.0,
            kind_w: [1.0, 0.0, 0.0, 0.0],
            kind_to: [1.0, 0.0, 0.0, 0.0],
            base: 2_000.0,
            spread: 0.0,
            res: 10.0,
            seq: 0.0,
            rate_hz: 1.7,
            pan: 20.0,
            output: 0.0,
            gain_out: 1.0,
            step: 0,
            seq_phase: 0.0,
            free_steps: 0.0,
            fresh: true,
            since: 0,
        }
    }

    fn reset(&mut self) {
        for c in &mut self.par {
            for s in c {
                s.reset();
            }
        }
        for c in &mut self.ser {
            for s in c {
                s.reset();
            }
        }
        self.analyzer.clear();
        self.band_g = [1.0; BANDS];
        self.free_steps = 0.0;
        self.step = 0;
        self.seq_phase = 0.0;
        self.fresh = true;
        self.since = 0;
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        let rate = self.rate;
        let cycle = CYCLE[(p.i(P_SYNC).max(0) as usize).min(CYCLE.len() - 1)];
        let beat = f64::from(cx.tempo.clamp(20.0, 999.0)) / 60.0 / f64::from(rate);
        let seq_k = 1.0 - (-1.0 / (0.012 * rate)).exp();
        for i in 0..n {
            if self.since % STRIDE == 0 {
                self.follow(&p);
            }
            self.since = self.since.wrapping_add(1);
            // Where the sequencer is: the place in the song, or Free steps at Rate.
            let steps = if cycle > 0.0 {
                match cx.beats {
                    Some(at) => (at + beat * i as f64) / cycle,
                    None => {
                        self.free_steps += beat / cycle;
                        self.free_steps
                    }
                }
            } else {
                self.free_steps += f64::from(self.rate_hz) / f64::from(rate);
                self.free_steps
            };
            let step = (steps.floor() as i64).rem_euclid(BANDS as i64) as usize;
            self.step = step;
            self.seq_phase = ((steps / BANDS as f64).rem_euclid(1.0)) as f32;
            // The sequencer gain of each band, smoothed.
            let depth = STEP_DEPTH * self.seq / 100.0;
            for k in 0..BANDS {
                let target = if self.seq > 0.0 { if k == step { 1.0 } else { 1.0 - depth } } else { 1.0 };
                self.band_g[k] += (target - self.band_g[k]) * seq_k;
            }
            let xl = sanitize(left[i]);
            let xr = sanitize(right[i]);
            let mode = self.mode;
            let params = self.params;
            // Each band carries the type's gain weight (0.35 for a band pass, 0.125 for low, high and notch), the same
            // weight the response model uses; while Type morphs, the weight follows the band-pass share.
            let weight = GAIN_LP + (GAIN_BP - GAIN_LP) * self.kind_w[1];
            // What the quiet steps take away is given back: bands add up like noise, the other types like one sound.
            let rest = 1.0 - depth;
            let alike = BANDS as f32 / (1.0 + (BANDS as f32 - 1.0) * rest);
            let apart = (BANDS as f32 / (1.0 + (BANDS as f32 - 1.0) * rest * rest)).sqrt();
            let weight = weight * (alike + (apart - alike) * self.kind_w[1]);
            let (mut pl, mut pr, mut sl, mut sr) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            let mut yl = xl;
            let mut yr = xr;
            for k in 0..BANDS {
                let g = self.band_g[k];
                let ol = self.par[0][k].process_with(xl, &params[k]);
                let or = self.par[1][k].process_with(xr, &params[k]);
                let vl = self.kind_w[0] * ol.low + self.kind_w[1] * ol.band + self.kind_w[2] * ol.high + self.kind_w[3] * ol.notch;
                let vr = self.kind_w[0] * or.low + self.kind_w[1] * or.band + self.kind_w[2] * or.high + self.kind_w[3] * or.notch;
                pl += self.gl[k] * g * weight * vl;
                pr += self.gr[k] * g * weight * vr;
                let ql = self.ser[0][k].process_with(yl, &params[k]);
                let qr = self.ser[1][k].process_with(yr, &params[k]);
                yl = self.kind_w[0] * ql.low + self.kind_w[1] * ql.band + self.kind_w[2] * ql.high + self.kind_w[3] * ql.notch;
                yr = self.kind_w[0] * qr.low + self.kind_w[1] * qr.band + self.kind_w[2] * qr.high + self.kind_w[3] * qr.notch;
                sl += self.gl[k] * g * weight * yl;
                sr += self.gr[k] * g * weight * yr;
            }
            let gl = self.gain_out;
            let a = (1.0 - mode) * pl + mode * sl;
            let b = (1.0 - mode) * pr + mode * sr;
            left[i] = flush(soft_limit(a * gl, KNEE, CEIL));
            right[i] = flush(soft_limit(b * gl, KNEE, CEIL));
        }
        self.analyzer.listen(&left[..n], &right[..n], cx.telemetry);
        cx.telemetry.readout(readout::EXTRA_1, self.seq_phase);
        cx.telemetry.readout(readout::EXTRA_2, self.step as f32);
    }
}

// ------------------------------------------------------------------------------------------------------- the window

fn place(r: Rect) -> Graph { Graph { r: Rect::new(r.x + 8.0, r.y + 6.0, r.w - 16.0, r.h - 12.0), top: GRAPH_TOP } }

fn q_db(res: f32) -> f32 { 20.0 * q_of(res).log10() }

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let g = place(r);
    let base = v("base");
    // The highest of them: two octaves above the middle when they are as far apart as they go.
    let top = |spread: f32| g.x(band_centers(base, spread, SHOW_RATE)[BANDS - 1]);
    vec![
        Grip::both(Way::ratio("base", (g.x(100.0), 100.0), (g.x(2_000.0), 2_000.0)), Way::new("resonance", (g.y(q_db(0.0)), 0.0), (g.y(q_db(100.0)), 100.0)), v),
        Grip::across(Way::new("spread", (top(0.0), 0.0), (top(100.0), 100.0)), g.r.y + 13.0, v).second(),
    ]
}

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

fn draw(p: &mut AqPaint) {
    let (r, g) = (p.plot, place(p.plot));
    let all = grips(r, &|id| p.value(id));
    let (mode, kind, base, spread, res, pan, steps) = (p.value("mode").round() as i32, p.value("type").round() as i32, p.value("base"), p.value("spread"), p.value("resonance"), p.value("pan"), p.value("seq") > 0.5);
    let step = p.telemetry.extra_readout(1).unwrap_or(0.0).round() as usize % BANDS;
    g.paper(p);
    // A prism: the light that comes from the left goes out on the right in all its colours.
    let (q, dim) = (machine::PRISM.within(g.r, 1.0), if p.bypassed { 0.3 } else { 0.62 });
    let (from, fall) = ((q.x + 0.006 * q.w, q.y + 0.508 * q.h), 0.228 * q.h / q.w);
    p.c.push_clip(g.r);
    for (wide, much) in [(0.050f32, 0.16f32), (0.030, 0.38), (0.016, 0.95)] { p.c.line(g.r.x, from.1 - fall * (from.0 - g.r.x), from.0, from.1, wide * q.h, picture::clear(0xfff4e6, much * dim)); }
    machine::PRISM.add(p.c, q, dim);
    p.c.pop_clip();
    for (k, hz) in band_centers(base, spread, SHOW_RATE).into_iter().enumerate() {
        let (x, lit) = (g.x(hz), steps && k == step);
        p.c.line(x, g.r.y + 13.0, x, g.r.bottom(), if lit { 2.0 } else { 1.0 }, p.ink(p.secondary).with_alpha(if lit { 210 } else { 46 }));
        if lit { picture::glow(p.c, x, g.r.y + 13.0, 20.0, p.ink(p.secondary).with_alpha(170)); }
        p.c.fill_circle(x, g.r.y + 13.0, if lit { 4.0 } else { 2.6 }, p.ink(p.secondary).with_alpha(if lit { 255 } else { 120 }));
    }
    g.curve(p, &|hz| bank_response_db(mode, kind, base, spread, res, pan, 0.0, hz, SHOW_RATE), 2.4, p.ink(p.accent), 34);
    picture::hold(p, &all);
    picture::asleep(p);
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-filter-bank";
    const VST3_ID: [u8; 16] = [0xa9, 0x3c, 0x72, 0xf9, 0xe1, 0xc8, 0xde, 0x8a, 0xff, 0xa8, 0x14, 0x9a, 0xd4, 0x23, 0x0b, 0xcb];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Filter,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Filter,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = FilterBank;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, max_step, null_db, sine, song, Stereo};
    use aq_suite::bench::run_effect;
    use aq_suite::core::{NoTelemetry, ParamView, ProcessCtx, TelemetrySink};
    use aq_suite::gate1::{audit_effect, FxProfile};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;

    fn steps(settings: &[(&'static str, &'static str)]) -> Vec<i32> {
        let row: &'static [(&'static str, &'static str)] = Box::leak(settings.to_vec().into_boxed_slice());
        resolve_params(&PARAMS, Box::leak(Box::new([("Test", row)]))).remove(0).steps
    }

    fn play(settings: &[(&'static str, &'static str)], input: &Stereo) -> Stereo {
        run_effect::<FilterBank>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    fn quiet(extra: &[(&'static str, &'static str)]) -> Vec<i32> {
        let mut all: Vec<(&'static str, &'static str)> = vec![
            ("mode", "Parallel"), ("type", "Band Pass"), ("base", "600 Hz"), ("spread", "100"), ("resonance", "30"),
            ("seq", "0"), ("rate", "2.00"), ("sync", "Free"), ("pan", "0"), ("output", "0"),
        ];
        for (id, v) in extra {
            match all.iter_mut().find(|s| s.0 == *id) {
                Some(slot) => slot.1 = v,
                None => all.push((id, v)),
            }
        }
        let row: &'static [(&'static str, &'static str)] = Box::leak(all.into_boxed_slice());
        resolve_params(&PARAMS, Box::leak(Box::new([("Test", row)]))).remove(0).steps
    }

    fn gain_lr(extra: &[(&'static str, &'static str)], hz: f64, amp: f32) -> (f64, f64) {
        let st = quiet(extra);
        let input = Stereo::from_mono(sine(hz, amp, 96_000, RATE));
        let out = run_effect::<FilterBank>(RATE, &PARAMS, &st, &input, 256, None);
        let l = 20.0 * (level_at(&out.l[48_000..], hz, RATE) / f64::from(amp)).max(1e-9).log10();
        let r = 20.0 * (level_at(&out.r[48_000..], hz, RATE) / f64::from(amp)).max(1e-9).log10();
        (l, r)
    }

    fn gain(extra: &[(&'static str, &'static str)], hz: f64, amp: f32) -> f64 {
        gain_lr(extra, hz, amp).0
    }

    #[derive(Default)]
    struct Heard(std::sync::Mutex<[f32; 2]>);
    impl TelemetrySink for Heard {
        fn meter(&self, _: f32, _: f32) {}
        fn readout(&self, slot: usize, value: f32) {
            if slot == readout::EXTRA_1 { self.0.lock().unwrap()[0] = value; }
            if slot == readout::EXTRA_2 { self.0.lock().unwrap()[1] = value; }
        }
    }

    #[test]
    fn gate1_filter_bank() {
        // Every band is a causal zero-delay SVF: the onset is at the first sample (declared latency 0), while the
        // parallel low-pass bank rings and its impulse peak lands about 12 samples later at the default 600 Hz / Q 2.4.
        // The sequencer and the band filters move while a stopped song is probed, so this is a "wavers" profile: the
        // onset, not the ringing peak, is the delay.
        let profile = FxProfile { tail_s: 0.5, max_peak: 1.5, latency_48k: 0, wavers: true, click_limit: 1.5, presets: (12, 20), song: Some(120.0), ..FxProfile::BASE };
        audit_effect::<FilterBank>("AQ Filter Bank", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn the_eight_bands_and_their_response_measure_as_designed() {
        // Base 600 Hz, Spread 100: eight geometric bands from 150 Hz to 2.4 kHz.
        let fs = band_centers(600.0, 100.0, RATE);
        assert!((fs[0] - 150.0).abs() < 0.5 && (fs[7] - 2_400.0).abs() < 1.0, "band centres: {fs:?}");
        for hz in [150.0f64, 423.0, 600.0, 1_200.0, 2_400.0] {
            let want = bank_response_db(0, 1, 600.0, 100.0, 30.0, 0.0, 0.0, hz as f32, SHOW_RATE);
            let got = gain(&[], hz, 0.02);
            assert!((got - f64::from(want)).abs() < 0.4, "parallel BP bank at {hz} Hz: measured {got:.2} dB, model {want:.2} dB");
        }
        // Spread moves the band edges: base 600, Spread 0 puts the top band at 848 Hz, Spread 100 at 2400 Hz.
        let narrow = band_centers(600.0, 0.0, RATE);
        assert!((narrow[0] - 424.0).abs() < 1.0 && (narrow[7] - 848.0).abs() < 1.0, "{narrow:?}");
        let at_high = gain(&[("spread", "100")], 2_400.0, 0.02);
        let narrow_high = gain(&[("spread", "0")], 2_400.0, 0.02);
        let want_high = bank_response_db(0, 1, 600.0, 100.0, 30.0, 0.0, 0.0, 2_400.0, SHOW_RATE);
        let want_narrow = bank_response_db(0, 1, 600.0, 0.0, 30.0, 0.0, 0.0, 2_400.0, SHOW_RATE);
        assert!((at_high - f64::from(want_high)).abs() < 0.4 && (narrow_high - f64::from(want_narrow)).abs() < 0.4, "Spread at 2.4 kHz: measured {at_high:.2}/{narrow_high:.2}, model {want_high:.2}/{want_narrow:.2}");
        assert!(at_high > narrow_high + 3.0, "Spread 100 must reach 2.4 kHz where Spread 0 has rolled off: {at_high:.1} vs {narrow_high:.1} dB");
        // Each type gives its own slope: low-pass lets 150 Hz through and cuts 4 kHz; high-pass does the opposite.
        let lp_low = gain(&[("type", "Low Pass"), ("resonance", "0")], 150.0, 0.02);
        let lp_high = gain(&[("type", "Low Pass"), ("resonance", "0")], 4_000.0, 0.02);
        let hp_low = gain(&[("type", "High Pass"), ("resonance", "0")], 150.0, 0.02);
        let hp_high = gain(&[("type", "High Pass"), ("resonance", "0")], 4_000.0, 0.02);
        let lp_model = bank_response_db(0, 0, 600.0, 100.0, 0.0, 0.0, 0.0, 150.0, SHOW_RATE);
        assert!((lp_low - f64::from(lp_model)).abs() < 0.4, "low-pass bank at 150 Hz: measured {lp_low:.2}, model {lp_model:.2} dB");
        assert!(lp_low > -1.6, "low-pass bank passes 150 Hz: {lp_low:.1} dB");
        assert!(lp_high < -12.0, "low-pass bank cuts 4 kHz: {lp_high:.1} dB");
        assert!(hp_high.abs() < 1.5, "high-pass bank passes 4 kHz: {hp_high:.1} dB");
        assert!(hp_low < -12.0, "high-pass bank cuts 150 Hz: {hp_low:.1} dB");
        // A serial notch bank dives exactly at each band centre and passes between them.
        let notch = gain(&[("mode", "Serial"), ("type", "Notch"), ("resonance", "30")], 150.0, 0.02);
        let notch_off = gain(&[("mode", "Serial"), ("type", "Notch"), ("resonance", "30")], 50.0, 0.02);
        assert!(notch < -30.0, "serial notch bank dives at its lowest centre: {notch:.1} dB");
        assert!(notch_off.abs() < 1.5, "notch bank passes below the notches: {notch_off:.1} dB");
        // Serial differs from parallel: feeding the bands into each other steepens the low-pass slope.
        let par = gain(&[("type", "Low Pass"), ("resonance", "40")], 2_000.0, 0.02);
        let ser = gain(&[("mode", "Serial"), ("type", "Low Pass"), ("resonance", "40")], 2_000.0, 0.02);
        let ser_model = bank_response_db(1, 0, 600.0, 100.0, 40.0, 0.0, 0.0, 2_000.0, SHOW_RATE);
        assert!((ser - f64::from(ser_model)).abs() < 0.4, "serial model at 2 kHz: measured {ser:.2}, model {ser_model:.2} dB");
        assert!(ser < par - 2.0, "Serial must be steeper than Parallel: parallel {par:.1} dB, serial {ser:.1} dB at 2 kHz");
    }

    #[test]
    fn resonance_and_pan_are_measured() {
        // Resonance raises the low-pass bank at a band centre (band 3, about 492 Hz with base 600 and Spread 100) by
        // the Q law; exactly at the geometric base, between two bands, a high-Q bank can dip instead.
        let probe = f64::from(band_centers(600.0, 100.0, RATE)[3]);
        let mut prev = f64::NEG_INFINITY;
        for res in [0.0f32, 50.0, 100.0] {
            let text: &'static str = Box::leak(format!("{res:.0}").into_boxed_str());
            let want = bank_response_db(0, 0, 600.0, 100.0, res, 0.0, 0.0, probe as f32, SHOW_RATE);
            let got = gain(&[("type", "Low Pass"), ("resonance", text)], probe, 0.02);
            assert!((got - f64::from(want)).abs() < 0.4, "resonance {res}: measured {got:.2}, model {want:.2} dB at 600 Hz");
            assert!(got > prev, "resonance must raise the peak: {prev:.2} -> {got:.2} dB");
            prev = got;
        }
        let r0 = gain(&[("type", "Low Pass"), ("resonance", "0")], probe, 0.02);
        let r100 = gain(&[("type", "Low Pass"), ("resonance", "100")], probe, 0.02);
        assert!(r100 > r0 + 5.0, "resonance 0 -> 100 must lift the base by several dB: {r0:.2} -> {r100:.2} dB");
        assert!((q_of(100.0) - 14.9).abs() < 0.3, "Q at Resonance 100 is 14.9: {:.2}", q_of(100.0));
        // Pan 100 spreads the bands: band 0 (150 Hz) is far left, band 7 (2400 Hz) far right; Pan 0 is centred.
        // Both channels are compared against the exact model (band-pass sums with the equal-power pan law); the 8
        // bands leak a little into the far side, so the left/right difference of one band is about 9 dB, not endless.
        let side_db = |pan: f32, hz: f64, right: bool| -> f64 {
            let centers = band_centers(600.0, 100.0, RATE);
            let q = q_of(30.0);
            let mut sum = Complex::new(0.0, 0.0);
            for k in 0..BANDS {
                let (gl, gr) = pan_gains(pan, k);
                let g = if right { gr } else { gl };
                sum = sum.add(band_response(1, centers[k], q, hz as f32, RATE).scale(f64::from(0.35 * g)));
            }
            20.0 * sum.magnitude().max(1e-12).log10()
        };
        let (l0, r0p) = gain_lr(&[("pan", "100")], 150.0, 0.02);
        assert!((l0 - side_db(100.0, 150.0, false)).abs() < 0.4 && (r0p - side_db(100.0, 150.0, true)).abs() < 0.4, "band 0 pan: measured L {l0:.2} R {r0p:.2}, model L {:.2} R {:.2}", side_db(100.0, 150.0, false), side_db(100.0, 150.0, true));
        assert!(l0 - r0p > 8.0, "band 0 at Pan 100 must sit left: L {l0:.1} dB, R {r0p:.1} dB");
        let (l7, r7) = gain_lr(&[("pan", "100")], 2_400.0, 0.02);
        assert!((l7 - side_db(100.0, 2_400.0, false)).abs() < 0.4 && (r7 - side_db(100.0, 2_400.0, true)).abs() < 0.4, "band 7 pan: measured L {l7:.2} R {r7:.2}, model L {:.2} R {:.2}", side_db(100.0, 2_400.0, false), side_db(100.0, 2_400.0, true));
        assert!(r7 - l7 > 8.0, "band 7 at Pan 100 must sit right: L {l7:.1} dB, R {r7:.1} dB");
        let (lm, rm) = gain_lr(&[("pan", "0")], 600.0, 0.02);
        assert!((lm - side_db(0.0, 600.0, false)).abs() < 0.4 && (rm - side_db(0.0, 600.0, true)).abs() < 0.4, "Pan 0: measured L {lm:.2} R {rm:.2}, model L {:.2} R {:.2}", side_db(0.0, 600.0, false), side_db(0.0, 600.0, true));
        assert!((lm - rm).abs() < 0.3, "Pan 0 must be centred: L {lm:.2}, R {rm:.2} dB");
        let (lm70, rm70) = gain_lr(&[("pan", "100")], 600.0, 0.02);
        assert!((lm70 - rm70).abs() < 3.0, "the middle bands stay near the centre: L {lm70:.2}, R {rm70:.2} dB");
    }

    /// Hold the song at `beats` for `samples` one-sample blocks; returns (seq_phase, step).
    fn at_place(st: &[i32], beats: f64, samples: usize) -> (f32, f32) {
        let mut fx = FilterBank::new(RATE);
        fx.prepare(RATE);
        fx.reset();
        let heard = Heard::default();
        let mut l = vec![0.05f32; 1];
        let mut r = vec![0.05f32; 1];
        for k in 0..samples {
            let params = ParamView { steps: st, defs: &PARAMS };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: Some(beats), hq: false, sidechain: None, midi: &[], telemetry: &heard, sample: k as u64 };
            fx.process(&mut l, &mut r, &mut cx);
        }
        let v = *heard.0.lock().unwrap();
        (v[0], v[1])
    }

    #[test]
    fn the_step_sequencer_follows_the_place_in_the_song() {
        let st = steps(&[("sync", "1/4"), ("seq", "100"), ("base", "600 Hz"), ("spread", "100"), ("resonance", "40"), ("type", "Band Pass"), ("pan", "0")]);
        // Sync 1/4: one beat per step; beats 2.0 is step 2 (third band), the loop's phase is 2/8.
        let (ph2, s2) = at_place(&st, 2.0, 32);
        assert!((ph2 - 0.25).abs() < 1e-3 && s2 == 2.0, "beats 2.0 at 1/4: phase {ph2}, step {s2}");
        let (ph3, s3) = at_place(&st, 3.0, 32);
        assert!((ph3 - 0.375).abs() < 1e-3 && s3 == 3.0, "one beat later: phase {ph3}, step {s3}");
        let (ph2b, s2b) = at_place(&st, 2.0, 32);
        assert_eq!((ph2, s2), (ph2b, s2b), "the same place must open the same step");
        // Sync 1/8: half a beat per step: beats 2.0 -> step 4, beats 2.25 -> still step 4 in its second half.
        let st8 = steps(&[("sync", "1/8"), ("seq", "100")]);
        let (_, s4) = at_place(&st8, 2.0, 32);
        let (ph45, s45) = at_place(&st8, 2.25, 32);
        assert_eq!(s4, 4.0);
        assert_eq!(s45, 4.0);
        assert!((ph45 - 4.5 / 8.0).abs() < 1e-3, "phase within the loop: {ph45}");
        let (_, s5) = at_place(&st8, 2.5, 32);
        assert_eq!(s5, 5.0);
        // Free at Rate: 2 steps a second; after one second the loop is at step 2, phase 0.25.
        let stf = steps(&[("sync", "Free"), ("rate", "2.00"), ("seq", "100")]);
        let mut fx = FilterBank::new(RATE);
        fx.prepare(RATE);
        fx.reset();
        let heard = Heard::default();
        let mut l = vec![0.02f32; 128];
        let mut r = vec![0.02f32; 128];
        for k in 0..376 {
            let params = ParamView { steps: &stf, defs: &PARAMS };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &heard, sample: k * 128 };
            fx.process(&mut l, &mut r, &mut cx);
        }
        let v = *heard.0.lock().unwrap();
        assert!((v[1] - 2.0).abs() < 0.01 && (v[0] - 0.2507).abs() < 0.01, "Free 2 steps/s after 1 s: phase {:.3}, step {:.1}", v[0], v[1]);
        // Which band is open: at step 3 the band at 492 Hz is heard and 2.4 kHz is held at -20 dB; at step 7 the reverse.
        let measure = |beats: f64| -> (f64, f64) {
            let mut fx = FilterBank::new(RATE);
            fx.prepare(RATE);
            fx.reset();
            let mut out = Stereo::silence(24_000);
            for i in 0..24_000 {
                out.l[i] = 0.1 * (std::f32::consts::TAU * 492.0 * i as f32 / RATE).sin() + 0.1 * (std::f32::consts::TAU * 2_400.0 * i as f32 / RATE).sin();
                out.r[i] = out.l[i];
            }
            let mut at = 0usize;
            while at < 24_000 {
                let to = (at + 256).min(24_000);
                let params = ParamView { steps: &st, defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: Some(beats + at as f64 * 2.0 / f64::from(RATE)), hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                fx.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            let low = 20.0 * level_at(&out.l[12_000..], 492.0, RATE).log10();
            let high = 20.0 * level_at(&out.l[12_000..], 2_400.0, RATE).log10();
            (low, high)
        };
        let (l3, h3) = measure(3.0);
        assert!(l3 > h3 + 12.0, "at step 3 (band 3, 492 Hz) the low band must dominate: 492 {l3:.1} dB, 2400 {h3:.1} dB");
        let (l7, h7) = measure(7.0);
        assert!(h7 > l7 + 12.0, "at step 7 (band 7, 2.4 kHz) the high band must dominate: 492 {l7:.1} dB, 2400 {h7:.1} dB");
    }

    #[test]
    fn presets_are_distinct_at_120_bpm_and_free_never_lands_on_a_sync_value() {
        let rate_of = |sync: i32, free: f32| -> f32 {
            let cycle = CYCLE[sync.clamp(0, 6) as usize] as f32;
            if cycle > 0.0 { 2.0 / cycle } else { free }
        };
        let sync_rates: Vec<f32> = (1..=6).map(|s| rate_of(s, 1.0)).collect();
        assert!(sync_rates.iter().all(|r| (*r - 1.7).abs() / 1.7 > 0.05), "the default Free step rate 1.7 Hz collides with a Sync rate: {sync_rates:?}");
        for (name, changes) in PRESETS {
            let row: &'static [(&'static str, &'static str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let st = resolve_params(&PARAMS, Box::leak(Box::new([("Test", row)]))).remove(0).steps;
            let seq = st[P_SEQ];
            if seq > 0 && st[P_SYNC] == 0 {
                let hz = PARAMS[P_RATE].value(st[P_RATE]);
                assert!(sync_rates.iter().all(|r| (hz - r).abs() / hz > 0.04), "{name}: Free step rate {hz} steps/s collides with a Sync rate at 120 BPM");
            }
        }
        let mut outs = Vec::new();
        for (name, changes) in PRESETS {
            let row: &'static [(&'static str, &'static str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let st = resolve_params(&PARAMS, Box::leak(Box::new([("Test", row)]))).remove(0).steps;
            let mut fx = FilterBank::new(RATE);
            fx.prepare(RATE);
            fx.reset();
            let mut out = song(RATE, 48_000);
            let mut at = 0usize;
            while at < out.frames() {
                let to = (at + 256).min(out.frames());
                let params = ParamView { steps: &st, defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: Some(at as f64 / f64::from(RATE) * 2.0), hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                fx.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            assert!(out.iter().all(|x| x.is_finite()), "{name}: non-finite");
            outs.push((name, out));
        }
        for i in 0..outs.len() {
            for j in i + 1..outs.len() {
                let d = null_db(&outs[i].1.l, &outs[j].1.l).max(null_db(&outs[i].1.r, &outs[j].1.r));
                assert!(d > -25.0, "{} and {} sound too alike at 120 BPM ({d:.1} dB)", outs[i].0, outs[j].0);
            }
        }
    }

    #[test]
    fn knobs_and_routing_changes_do_not_click() {
        let frames = 96_000;
        let input = Stereo::from_mono((0..frames).map(|i| {
            let t = i as f32 / RATE;
            0.42 * (std::f32::consts::TAU * 110.0 * t).sin() + 0.18 * (std::f32::consts::TAU * 330.0 * t + 0.7).sin() + 0.08 * (std::f32::consts::TAU * 997.0 * t + 1.3).sin()
        }).collect());
        let steady = play(&[("type", "Band Pass"), ("base", "600 Hz"), ("resonance", "30"), ("seq", "0")], &input);
        let natural = max_step(&Stereo { l: steady.l[24_000..36_000].to_vec(), r: steady.r[24_000..36_000].to_vec() });
        let cases: [(&[(&str, &str)], &[(&str, &str)]); 6] = [
            (&[("base", "300 Hz"), ("spread", "50"), ("resonance", "30"), ("seq", "0"), ("pan", "0"), ("mode", "Parallel"), ("type", "Band Pass"), ("output", "0")], &[("base", "1.5 kHz"), ("spread", "50"), ("resonance", "30"), ("seq", "0"), ("pan", "0"), ("mode", "Parallel"), ("type", "Band Pass"), ("output", "0")]),
            (&[("base", "600 Hz"), ("spread", "50"), ("resonance", "0"), ("seq", "0"), ("pan", "0"), ("mode", "Parallel"), ("type", "Band Pass"), ("output", "0")], &[("base", "600 Hz"), ("spread", "50"), ("resonance", "80"), ("seq", "0"), ("pan", "0"), ("mode", "Parallel"), ("type", "Band Pass"), ("output", "0")]),
            (&[("base", "600 Hz"), ("spread", "50"), ("resonance", "30"), ("seq", "0"), ("pan", "0"), ("mode", "Parallel"), ("type", "Band Pass"), ("output", "0")], &[("base", "600 Hz"), ("spread", "50"), ("resonance", "30"), ("seq", "0"), ("pan", "0"), ("mode", "Parallel"), ("type", "Low Pass"), ("output", "0")]),
            (&[("base", "600 Hz"), ("spread", "50"), ("resonance", "30"), ("seq", "0"), ("pan", "0"), ("mode", "Parallel"), ("type", "Band Pass"), ("output", "0")], &[("base", "600 Hz"), ("spread", "50"), ("resonance", "30"), ("seq", "0"), ("pan", "0"), ("mode", "Serial"), ("type", "Band Pass"), ("output", "0")]),
            (&[("base", "600 Hz"), ("spread", "50"), ("resonance", "30"), ("seq", "0"), ("pan", "0"), ("mode", "Parallel"), ("type", "Band Pass"), ("output", "0")], &[("base", "600 Hz"), ("spread", "50"), ("resonance", "30"), ("seq", "0"), ("pan", "100"), ("mode", "Parallel"), ("type", "Band Pass"), ("output", "0")]),
            (&[("base", "600 Hz"), ("spread", "50"), ("resonance", "30"), ("seq", "0"), ("sync", "Free"), ("mode", "Parallel"), ("type", "Low Pass"), ("output", "0")], &[("base", "600 Hz"), ("spread", "50"), ("resonance", "30"), ("seq", "100"), ("sync", "1/4"), ("mode", "Parallel"), ("type", "Low Pass"), ("output", "0")]),
        ];
        for (from, to) in cases {
            let (a, b) = (steps(from), steps(to));
            let mut fx = FilterBank::new(RATE);
            fx.prepare(RATE);
            fx.reset();
            let mut out = input.clone();
            let mut at = 0usize;
            while at < frames {
                let to = (at + 128).min(frames);
                let st = if at < 48_000 { &a } else { &b };
                let params = ParamView { steps: st, defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                fx.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            let click = max_step(&Stereo { l: out.l[48_000..52_000].to_vec(), r: out.r[48_000..52_000].to_vec() });
            assert!(click <= natural * 2.2 + 0.05, "changing settings clicked: jump {click:.4} vs natural {natural:.4}");
        }
    }

    #[test]
    fn bypass_and_presets_are_clean() {
        assert!(aq_suite::runtime::audit_bypass::<Plugin>().is_ok());
        let music = song(RATE, 96_000);
        for (name, changes) in PRESETS {
            let leaked: &'static [(&str, &str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let out = play(leaked, &music);
            assert!(out.iter().all(|x| x.is_finite()), "{name}: non-finite");
            assert!(out.peak() <= CEIL + 1e-4, "{name}: peak {}", out.peak());
        }
        // Silence in, exact silence out.
        for (name, changes) in PRESETS.iter().take(3) {
            let leaked: &'static [(&str, &str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let q = play(leaked, &Stereo::silence(24_000));
            assert_eq!(q.peak(), 0.0, "{name}: silence in must stay exact silence");
        }
    }

    #[test]
    fn every_handle_of_the_picture_moves_what_it_says() {
        aq_suite::picture::proof::<Plugin>(grips);
    }
}
