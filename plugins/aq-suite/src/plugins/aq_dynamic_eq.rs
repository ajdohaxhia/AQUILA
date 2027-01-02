// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Dynamic EQ: eight bands that stand still or move with the level at their own frequencies, for the whole sound or
//! only its middle or sides, without latency or with linear phase.
//!
//! The filters are the trapezoidal state variable ones of Andrew Simper, "Solving the continuous SVF equations using
//! trapezoidal integration and equivalent currents", 2013. Linear phase applies the same magnitudes to a short-time
//! spectrum.

use std::f64::consts::PI;

use aq_dsp::fft::{Complex32, SpectralProcessor, WindowKind};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx};
use aq_suite::graph::{Analyzer, Graph};
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::TEXT;
use aq_ui::control::{decibels, hertz, names, switch, time, Scale};
use aq_ui::lemon_small_fx::view::{Hit, Target};
use aq_ui::power;
use aq_ui::{AqAct, AqCard, AqLayout, AqMouse, AqPaint, AqSpec, AqTab, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Font, Rect};

const BANDS: usize = 8;
/// Settings of one band, in this order.
const EACH: usize = 8;
const ON: usize = 0;
const TYPE: usize = 1;
const FREQ: usize = 2;
const GAIN: usize = 3;
const Q: usize = 4;
const SIDE: usize = 5;
const RANGE: usize = 6;
const THRESHOLD: usize = 7;
const P_MODE: usize = 1 + BANDS * EACH;
const P_ATTACK: usize = P_MODE + 1;
const P_RELEASE: usize = P_MODE + 2;
const P_KEY: usize = P_MODE + 3;
const P_OUTPUT: usize = P_MODE + 4;

const TYPES: &[&str] = &["Bell", "Low Shelf", "High Shelf", "Low Cut", "High Cut", "Notch"];

const fn width(id: &'static str, name: &'static str) -> Param {
    Param { id, name, scale: Scale::Even { min: 0.1, max: 12.0, steps: 119, digits: 1, unit: "", low: "" }, start: 9 }
}

macro_rules! bands {
    ($($n:literal $on:literal $kind:literal $hz:literal),*) => {
        pub const PARAMS: [Param; P_OUTPUT + 1] = [
            power("bypass"),
            $(
                switch(concat!("on", $n), concat!("Band ", $n, " On"), $on),
                names(concat!("type", $n), concat!("Band ", $n, " Type"), TYPES, $kind),
                hertz(concat!("freq", $n), concat!("Band ", $n, " Freq"), 20.0, 20_000.0, $hz),
                decibels(concat!("gain", $n), concat!("Band ", $n, " Gain"), -18, 18, 0),
                width(concat!("q", $n), concat!("Band ", $n, " Q")),
                names(concat!("side", $n), concat!("Band ", $n, " Channel"), &["Stereo", "Mid", "Side"], 0),
                decibels(concat!("range", $n), concat!("Band ", $n, " Range"), -18, 18, 0),
                decibels(concat!("thr", $n), concat!("Band ", $n, " Threshold"), -60, 0, -30),
            )*
            names("mode", "Phase", &["Zero Latency", "Linear"], 0),
            time("attack", "Attack", 0.5, 200.0, 300), // 10 ms
            time("release", "Release", 10.0, 1_000.0, 361), // 160 ms
            names("key", "Listen To", &["Itself", "Sidechain"], 0),
            decibels("output", "Output", -12, 12, 0),
        ];
        const TABS: &[AqTab] = &[$(
            AqTab::new($n, &[
                concat!("on", $n), concat!("type", $n), concat!("side", $n), concat!("freq", $n), concat!("gain", $n), concat!("q", $n),
                concat!("range", $n), concat!("thr", $n), "attack", "release", "key", "mode", "output",
            ]),
        )*];
    };
}
// The places are steps of 600 from 20 Hz to 20 kHz.
bands!("1" false 3 35, "2" true 1 140, "3" true 0 219, "4" true 0 295, "5" true 0 375, "6" true 0 460, "7" true 2 529, "8" false 4 591);

const CARDS: &[AqCard] = &[];
const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Spectrum)
    .with_title("RESPONSE")
    .with_columns(8)
    .with_cards(CARDS)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Dynamic EQ",
    short: "Dynamic EQ",
    about: "Eight EQ bands that can move with the level at their own frequencies, in stereo, mid or side, with zero latency or linear phase",
    category: "EQ",
    family: Eq,
    size: Instrument,
    params: PARAMS,
    layout: LAYOUT,
    macros: &[],
    tabs: TABS,
    hq: None,
    power: Some("bypass"),
    keyboard: false,
    diagnostics: &[],
}

pub const PRESETS: PresetTable = &[
    ("Flat", &[]),
    ("Clear Vocal", &[("on1", "On"), ("freq1", "85 Hz"), ("freq3", "260 Hz"), ("gain3", "-2.5"), ("freq5", "3.2 kHz"), ("gain5", "2"), ("freq6", "6.8 kHz"), ("q6", "2.5"), ("range6", "-7"), ("thr6", "-34"), ("freq7", "11 kHz"), ("gain7", "3")]),
    ("Calm Harsh Vocal", &[("freq4", "2.6 kHz"), ("q4", "2.5"), ("range4", "-6"), ("thr4", "-34"), ("freq5", "4.2 kHz"), ("q5", "3.0"), ("range5", "-7"), ("thr5", "-36"), ("freq6", "7.5 kHz"), ("q6", "2.0"), ("range6", "-8"), ("thr6", "-38")]),
    ("De-Ess", &[("freq6", "7.2 kHz"), ("q6", "1.6"), ("range6", "-12"), ("thr6", "-40"), ("attack", "1 ms"), ("release", "60 ms")]),
    ("Less Mud", &[("freq3", "280 Hz"), ("q3", "1.2"), ("range3", "-7"), ("thr3", "-32"), ("freq4", "480 Hz"), ("gain4", "-1.5")]),
    ("Punchy Drums", &[("freq2", "75 Hz"), ("gain2", "3"), ("freq3", "380 Hz"), ("gain3", "-4"), ("freq5", "4 kHz"), ("gain5", "2.5"), ("freq7", "10 kHz"), ("gain7", "2")]),
    ("Snap on the Hits", &[("freq5", "3.5 kHz"), ("q5", "0.8"), ("range5", "6"), ("thr5", "-30"), ("freq2", "90 Hz"), ("range2", "4"), ("thr2", "-26"), ("attack", "2 ms"), ("release", "90 ms"), ("output", "-1.5")]),
    ("Steady Bass", &[("on1", "On"), ("freq1", "32 Hz"), ("freq3", "95 Hz"), ("q3", "1.4"), ("range3", "-6"), ("thr3", "-26"), ("freq4", "210 Hz"), ("range4", "-4"), ("thr4", "-28"), ("freq5", "900 Hz"), ("gain5", "2")]),
    ("Bright Guitar", &[("on1", "On"), ("freq1", "110 Hz"), ("freq4", "450 Hz"), ("gain4", "-2"), ("freq5", "2.4 kHz"), ("gain5", "2.5"), ("freq7", "8 kHz"), ("gain7", "3.5")]),
    ("Warm Keys", &[("freq2", "180 Hz"), ("gain2", "3"), ("freq5", "2.8 kHz"), ("gain5", "-2.5"), ("freq7", "9 kHz"), ("gain7", "-2")]),
    ("Gentle Smile", &[("freq2", "80 Hz"), ("gain2", "1.8"), ("freq4", "700 Hz"), ("q4", "0.5"), ("gain4", "-1.5"), ("freq7", "10 kHz"), ("gain7", "2.2")]),
    ("Smooth Master", &[("freq2", "60 Hz"), ("range2", "-3"), ("thr2", "-24"), ("freq5", "3 kHz"), ("q5", "0.8"), ("range5", "-3"), ("thr5", "-34"), ("freq7", "9 kHz"), ("range7", "-3"), ("thr7", "-42"), ("mode", "Linear"), ("attack", "20 ms"), ("release", "250 ms")]),
    ("Wide Air", &[("freq7", "8 kHz"), ("gain7", "5"), ("side7", "Side"), ("freq3", "300 Hz"), ("gain3", "-3"), ("side3", "Side"), ("freq5", "2.5 kHz"), ("gain5", "1"), ("side5", "Mid")]),
    ("Lows in the Middle", &[("on1", "On"), ("freq1", "160 Hz"), ("side1", "Side"), ("freq2", "90 Hz"), ("gain2", "1.5"), ("side2", "Mid")]),
    ("Telephone", &[("on1", "On"), ("freq1", "420 Hz"), ("on8", "On"), ("freq8", "3.2 kHz"), ("freq5", "1.3 kHz"), ("gain5", "6"), ("output", "-2.5")]),
    ("Room for the Kick", &[("freq2", "95 Hz"), ("type2", "Bell"), ("q2", "1.0"), ("range2", "-10"), ("thr2", "-34"), ("key", "Sidechain"), ("attack", "1 ms"), ("release", "120 ms")]),
    ("Room for the Voice", &[("freq5", "2.2 kHz"), ("q5", "0.6"), ("range5", "-6"), ("thr5", "-38"), ("freq4", "800 Hz"), ("q4", "0.8"), ("range4", "-3"), ("thr4", "-36"), ("key", "Sidechain"), ("release", "220 ms")]),
];

// ------------------------------------------------------------------------------------------------------- the filter

/// One state variable filter: what it does to its input, its band and its low-pass.
#[derive(Clone, Copy, Debug, Default)]
struct Coef {
    g: f64,
    k: f64,
    a: [f64; 3],
    m: [f64; 3],
}

const CUT_Q: [f64; 2] = [0.541_196_1, 1.306_563];

/// Stage `stage` of a band at `hz` (only the cuts have a second one).
fn coef(kind: i32, hz: f64, q: f64, gain_db: f64, rate: f64, stage: usize) -> Coef {
    let g = (PI * (hz / rate).clamp(1e-5, 0.49)).tan();
    let a = 10f64.powf(gain_db / 40.0);
    let (g, k, m) = match kind {
        0 => { let k = 1.0 / (q * a); (g, k, [1.0, k * (a * a - 1.0), 0.0]) }
        1 => { let k = 1.0 / q; (g / a.sqrt(), k, [1.0, k * (a - 1.0), a * a - 1.0]) }
        2 => { let k = 1.0 / q; (g * a.sqrt(), k, [a * a, k * (1.0 - a) * a, 1.0 - a * a]) }
        3 | 4 => {
            // Four poles without a hump at a Q of 0.7; more Q raises the corner.
            let k = 1.0 / (CUT_Q[stage.min(1)] * if stage == 1 { q / 0.707 } else { 1.0 });
            (g, k, if kind == 3 { [1.0, -k, -1.0] } else { [0.0, 0.0, 1.0] })
        }
        _ => { let k = 1.0 / q; (g, k, [1.0, -k, 0.0]) }
    };
    let a1 = 1.0 / (1.0 + g * (g + k));
    Coef { g, k, a: [a1, g * a1, g * g * a1], m }
}

impl Coef {
    /// How loud it lets a frequency through, squared; `tan` is the tangent of half its angle a sample.
    fn power(&self, tan: f64) -> f64 {
        let w = tan / self.g;
        let (re, im) = (1.0 - w * w, self.k * w);
        let d = re * re + im * im;
        // m0 + (m1 jw + m2) / (re + j im)
        let (x, y) = (self.m[2] * re + self.m[1] * w * im, self.m[1] * w * re - self.m[2] * im);
        (self.m[0] + x / d).powi(2) + (y / d).powi(2)
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct State([f64; 2]);

impl State {
    #[inline]
    fn tick(&mut self, x: f64, c: &Coef) -> (f64, f64, f64) {
        let [s1, s2] = self.0;
        let v3 = x - s2;
        let v1 = c.a[0] * s1 + c.a[1] * v3;
        let v2 = s2 + c.a[1] * s1 + c.a[2] * v3;
        let calm = |v: f64| if v.abs() < 1e-18 { 0.0 } else { v };
        self.0 = [calm(2.0 * v1 - s1), calm(2.0 * v2 - s2)];
        (c.m[0] * x + c.m[1] * v1 + c.m[2] * v2, v1, v2)
    }
}

fn stages(kind: i32) -> usize {
    if matches!(kind, 3 | 4) { 2 } else { 1 }
}

fn has_gain(kind: i32) -> bool {
    kind <= 2
}

/// How far a band moves at a level `over` its threshold: softly from the threshold on, and never past its range.
fn moved(over: f64, range: f64) -> f64 {
    if range == 0.0 { return 0.0; }
    let over = 3.0 * (1.0 + (over / 3.0).min(40.0).exp()).ln();
    range * (1.0 - (-over / range.abs()).exp())
}

// ------------------------------------------------------------------------------------------------------- the window

fn graph(plot: Rect) -> Graph {
    Graph { r: plot, top: 20.0 }
}

#[derive(Clone, Copy)]
struct Shown {
    on: bool,
    kind: i32,
    hz: f32,
    gain: f32,
    q: f32,
    range: f32,
}

fn shown(value: &dyn Fn(usize) -> f32, band: usize) -> Shown {
    let at = |k: usize| value(1 + band * EACH + k);
    Shown { on: at(ON) > 0.5, kind: at(TYPE) as i32, hz: at(FREQ), gain: at(GAIN), q: at(Q), range: at(RANGE) }
}

impl Shown {
    fn node(&self) -> f32 {
        if has_gain(self.kind) { self.gain } else { 0.0 }
    }

    fn db(&self, hz: f32, gain: f32) -> f32 {
        const RATE: f64 = 96_000.0;
        let tan = (PI * f64::from(hz) / RATE).tan();
        let gain = if has_gain(self.kind) { f64::from(gain) } else { 0.0 };
        let power: f64 = (0..stages(self.kind)).map(|s| coef(self.kind, f64::from(self.hz), f64::from(self.q), gain, RATE, s).power(tan)).product();
        (10.0 * power.max(1e-9).log10()) as f32
    }
}

const NODE: i32 = 1;
const REACH: i32 = 2;

fn id(band: usize, k: usize) -> &'static str {
    PARAMS[1 + band * EACH + k].id
}

fn step(k: usize, value: f32) -> i32 {
    match PARAMS[k].scale {
        Scale::Even { min, max, steps, .. } => ((value - min) / (max - min) * steps as f32).round().clamp(0.0, steps as f32) as i32,
        Scale::Ratio { min, max, .. } => ((value / min).ln() / (max / min).ln() * 600.0).round().clamp(0.0, 600.0) as i32,
        Scale::Names(_) => value as i32,
    }
}

fn act(a: &mut AqAct) {
    let g = graph(a.plot);
    let model = a.model;
    let value = |k: usize| PARAMS[k].value(model.plain(PARAMS[k].id).round() as i32);
    let bands: [Shown; BANDS] = std::array::from_fn(|b| shown(&value, b));
    let (x, y) = (a.x, a.y);
    let near = |hz: f32, db: f32| (g.x(hz) - x).hypot(g.y(db) - y);
    let node = (0..BANDS).filter(|b| bands[*b].on).map(|b| (b, near(bands[b].hz, bands[b].node()))).filter(|(_, d)| *d < 13.0)
        .min_by(|a, b| a.1.total_cmp(&b.1)).map(|(b, _)| b);
    let put = |set: &mut Vec<(&'static str, i32)>, band: usize, k: usize, v: f32| set.push((id(band, k), step(1 + band * EACH + k, v)));
    match a.mouse {
        AqMouse::Press { double } => {
            *a.hand = [-1; 4];
            // The mark of the range stands on the line of its node.
            let mark = (0..BANDS).find(|b| bands[*b].on && has_gain(bands[*b].kind) && near(bands[*b].hz, bands[*b].gain + bands[*b].range) < 8.0 && bands[*b].range != 0.0);
            if let Some(b) = node {
                a.tab = b;
                if double { put(&mut a.set, b, ON, 0.0); } else { *a.hand = [NODE, b as i32, 0, 0]; }
            } else if let Some(b) = mark {
                a.tab = b;
                if double { put(&mut a.set, b, RANGE, 0.0); } else { *a.hand = [REACH, b as i32, 0, 0]; }
            } else if double
                && let Some(b) = (0..BANDS).find(|b| !bands[*b].on).or_else(|| (0..BANDS).find(|b| bands[*b].gain == 0.0 && bands[*b].range == 0.0 && has_gain(bands[*b].kind)))
            {
                let hz = g.hz(x);
                a.tab = b;
                put(&mut a.set, b, TYPE, if hz < 60.0 { 1.0 } else if hz > 9_000.0 { 2.0 } else { 0.0 });
                put(&mut a.set, b, FREQ, hz);
                put(&mut a.set, b, GAIN, g.db(y).clamp(-18.0, 18.0));
                put(&mut a.set, b, RANGE, 0.0);
                put(&mut a.set, b, ON, 1.0);
                *a.hand = [NODE, b as i32, 0, 0];
            }
        }
        AqMouse::Drag => match *a.hand {
            [NODE, b, ..] => {
                let b = b as usize;
                put(&mut a.set, b, FREQ, g.hz(x));
                if has_gain(bands[b].kind) { put(&mut a.set, b, GAIN, g.db(y).clamp(-18.0, 18.0)); }
            }
            [REACH, b, ..] => {
                let b = b as usize;
                put(&mut a.set, b, RANGE, (g.db(y) - bands[b].gain).clamp(-18.0, 18.0));
            }
            _ => {}
        },
        AqMouse::Wheel(notches) => {
            let b = node.unwrap_or(a.tab);
            put(&mut a.set, b, Q, (bands[b].q * 1.12f32.powf(notches)).max(bands[b].q + 0.1 * notches.signum().min(0.0)).clamp(0.1, 12.0));
        }
        AqMouse::Release | AqMouse::Menu => {}
    }
}

const INKS: [u32; BANDS] = [0xff6b6b, 0xffa94d, 0xffd43b, 0x69db7c, 0x38d9a9, 0x4dabf7, 0x9775fa, 0xf783ac];

fn draw(p: &mut AqPaint) {
    let g = graph(p.plot);
    g.paper(p);
    let model = p.model;
    let value = |k: usize| PARAMS[k].value(model.plain(PARAMS[k].id).round() as i32);
    let bands: [Shown; BANDS] = std::array::from_fn(|b| shown(&value, b));
    let live = p.telemetry.curve(1);
    let bypassed = p.bypassed;
    let now = |b: usize| if live[b].is_finite() && !bypassed { live[b] } else { bands[b].gain };
    let total = |hz: f32, gain: &dyn Fn(usize) -> f32| (0..BANDS).filter(|b| bands[*b].on).map(|b| bands[b].db(hz, gain(b))).sum::<f32>();
    let (accent, white) = (p.ink(p.accent), Color::rgb(0xffffff));
    let chosen = p.tab.min(BANDS - 1);
    if bands[chosen].on {
        let ink = p.ink(Color::rgb(INKS[chosen]));
        g.curve(p, &|hz| bands[chosen].db(hz, now(chosen)), 0.0, ink, 40);
    }
    if bands.iter().any(|b| b.on && b.range != 0.0) {
        g.curve(p, &|hz| total(hz, &|b| bands[b].gain), 1.0, white.with_alpha(60), 0);
    }
    g.curve(p, &|hz| total(hz, &now), 2.2, accent, 0);
    for (b, band) in bands.iter().enumerate().filter(|(_, b)| b.on) {
        let ink = p.ink(Color::rgb(INKS[b]));
        let (x, y) = (g.x(band.hz), g.y(band.node()));
        if has_gain(band.kind) && band.range != 0.0 {
            let end = g.y(band.gain + band.range);
            p.c.line(x, y, x, end, 2.0, ink.with_alpha(150));
            p.c.fill_circle(x, g.y(now(b)), 3.0, white);
            p.c.fill_circle(x, end, 4.2, ink);
            p.c.fill_circle(x, end, 2.2, Color::rgb(0x0b0d11));
        }
        let hot = b == chosen || p.mouse.is_some_and(|m| (m.0 - x).hypot(m.1 - y) < 13.0);
        if hot { p.c.fill_circle(x, y, 13.0, ink.with_alpha(60)); }
        p.c.fill_circle(x, y, 9.0, ink);
        p.c.text_center(Font::new(10).bold(), Rect::new(x - 8.0, y - 7.0, 16.0, 14.0), if p.bypassed { TEXT } else { Color::rgb(0x0b0d11) }, &(b + 1).to_string());
        p.params.push(Hit { r: Rect::new(x - 10.0, y - 10.0, 20.0, 20.0), t: Target::Knob(id(b, FREQ).to_string()) });
    }
}

// -------------------------------------------------------------------------------------------------------- the sound

/// Settings are followed this often.
const STRIDE: usize = 16;

#[derive(Clone, Copy, Default)]
struct Band {
    /// What it is now: another type comes in once this one has faded.
    kind: i32,
    side: i32,
    on: f64,
    hz: f64,
    q: f64,
    gain: f64,
    made: (i32, f64, f64, f64),
    coef: [Coef; 2],
    state: [[State; 2]; 2],
    /// Listens to the band's own frequencies, in the middle and the sides.
    ear: Coef,
    heard: [State; 2],
    power: f64,
    /// Its gain with the movement in it.
    now: f64,
}

pub struct DynamicEq {
    rate: f64,
    bands: [Band; BANDS],
    gain: f64,
    fresh: bool,
    /// Linear phase: the middle and the sides, and how much they let through at each bin.
    linear: bool,
    fade: f64,
    spectra: [SpectralProcessor; 2],
    tans: Vec<f64>,
    through: [Vec<f32>; 2],
    since: usize,
    analyzer: Analyzer,
}

fn size(rate: f32) -> usize {
    if rate > 120_000.0 { 16_384 } else if rate > 60_000.0 { 8_192 } else { 4_096 }
}

impl DynamicEq {
    /// Follows the settings for the next [`STRIDE`] samples.
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f64) / (0.015 * self.rate)).exp() };
        let fade = if self.fresh { 1.0 } else { STRIDE as f64 / (0.008 * self.rate) };
        for (b, band) in self.bands.iter_mut().enumerate() {
            let at = |k: usize| f64::from(p.f(1 + b * EACH + k));
            let (kind, side) = (p.i(1 + b * EACH + TYPE), p.i(1 + b * EACH + SIDE));
            let on = p.on(1 + b * EACH + ON);
            if band.on <= 0.0 || self.fresh {
                // Silent: it can become anything.
                let changed = (kind, side) != (band.kind, band.side);
                (band.kind, band.side) = (kind, side);
                if changed || on { (band.hz, band.q, band.gain) = (at(FREQ), at(Q), at(GAIN)); }
                if on { band.state = Default::default(); }
            }
            let here = on && (kind, side) == (band.kind, band.side);
            band.on = (band.on + if here { fade } else { -fade }).clamp(0.0, 1.0);
            if band.on <= 0.0 { continue; }
            band.hz *= (at(FREQ) / band.hz).powf(glide);
            band.q += glide * (at(Q) - band.q);
            band.gain += glide * (at(GAIN) - band.gain);
            let range = if has_gain(band.kind) { at(RANGE) } else { 0.0 };
            let level = 10.0 * (2.0 * band.power + 1e-12).log10();
            band.now = (band.gain + moved(level - at(THRESHOLD), range)).clamp(-36.0, 36.0);
            let want = (band.kind, band.hz, band.q, band.now);
            let m = band.made;
            if m.0 != want.0 || (m.1 / want.1 - 1.0).abs() > 1e-4 || (m.2 - want.2).abs() > 1e-3 || (m.3 - want.3).abs() > 0.01 {
                band.made = want;
                for (s, c) in band.coef.iter_mut().enumerate().take(stages(band.kind)) {
                    *c = coef(want.0, want.1, want.2, want.3, self.rate, s);
                }
                band.ear = coef(0, band.hz, match band.kind { 0 | 5 => band.q.clamp(0.4, 4.0), _ => 0.707 }, 0.0, self.rate, 0);
            }
        }
        self.gain += glide * (10f64.powf(f64::from(p.f(P_OUTPUT)) / 20.0) - self.gain);
        self.fresh = false;
    }

    /// What the middle and the sides let through at every bin.
    fn weigh(&mut self) {
        for (c, through) in self.through.iter_mut().enumerate() {
            for (t, tan) in through.iter_mut().zip(&self.tans) {
                let mut all = 1.0;
                for band in self.bands.iter().filter(|b| b.on > 0.0 && (b.side == 0 || b.side as usize == c + 1)) {
                    let one: f64 = band.coef[..stages(band.kind)].iter().map(|c| c.power(*tan)).product();
                    all *= 1.0 + (one.sqrt() - 1.0) * band.on;
                }
                *t = all as f32;
            }
        }
    }
}

impl AqEffect for DynamicEq {
    fn new(rate: f32) -> Self {
        let n = size(rate);
        DynamicEq {
            rate: f64::from(rate),
            bands: [Band { hz: 1_000.0, q: 1.0, ..Band::default() }; BANDS],
            gain: 1.0,
            fresh: true,
            linear: false,
            fade: 1.0,
            spectra: std::array::from_fn(|_| SpectralProcessor::new(n, n / 4, WindowKind::Hann)),
            tans: (0..=n / 2).map(|k| (PI * (k as f64 / n as f64).min(0.4999)).tan()).collect(),
            through: std::array::from_fn(|_| vec![1.0; n / 2 + 1]),
            since: 0,
            analyzer: Analyzer::new(rate),
        }
    }

    fn reset(&mut self) {
        for band in &mut self.bands {
            (band.state, band.heard, band.power, band.on) = Default::default();
        }
        self.spectra.iter_mut().for_each(SpectralProcessor::reset);
        self.since = 0;
        self.fade = 1.0;
        self.fresh = true;
        self.analyzer.clear();
    }

    fn latency_of(&self, params: ParamView<'_>) -> u32 {
        if params.on(P_MODE) { self.spectra[0].latency_samples() as u32 } else { 0 }
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let linear = p.on(P_MODE);
        if self.fresh { self.linear = linear; }
        let pole = |ms: f32| 1.0 - (-1.0 / (f64::from(ms) * 0.001 * self.rate)).exp();
        let (attack, release) = (pole(p.f(P_ATTACK)), pole(p.f(P_RELEASE)));
        let key = cx.sidechain.filter(|_| p.on(P_KEY));
        let n = left.len().min(right.len());
        let hop = self.spectra[0].hop_size();
        for i in 0..n {
            if i % STRIDE == 0 { self.follow(&p); }
            let pair = |l: f32, r: f32| [0.5 * (f64::from(l) + f64::from(r)), 0.5 * (f64::from(l) - f64::from(r))];
            let mut x = pair(left[i], right[i]);
            let ear = key.map_or(x, |(l, r)| pair(l[i], r[i]));
            for band in self.bands.iter_mut().filter(|b| b.on > 0.0) {
                // Its level: its own frequencies for a bell, the side it lifts for a shelf.
                let mut loud = 0.0;
                for c in 0..2 {
                    if band.side != 0 && band.side as usize != c + 1 { continue; }
                    let (_, v1, v2) = band.heard[c].tick(ear[c], &band.ear);
                    let heard = match band.kind {
                        1 | 4 => v2,
                        2 | 3 => ear[c] - band.ear.k * v1 - v2,
                        _ => band.ear.k * v1,
                    };
                    loud += heard * heard;
                }
                band.power += (loud - band.power) * if loud > band.power { attack } else { release };
                if band.power < 1e-16 { band.power = 0.0; }
                if self.linear { continue; }
                for c in 0..2 {
                    if band.side != 0 && band.side as usize != c + 1 { continue; }
                    let mut y = x[c];
                    for s in 0..stages(band.kind) { y = band.state[c][s].tick(y, &band.coef[s]).0; }
                    x[c] += (y - x[c]) * band.on;
                }
            }
            if self.linear {
                // The gains are weighed anew for every frame, which both channels take on the same sample.
                if self.since % hop == 0 { self.weigh(); }
                self.since += 1;
                for c in 0..2 {
                    let through = &self.through[c];
                    let (input, mut output) = ([x[c] as f32], [0.0]);
                    self.spectra[c].process_block(&input, &mut output, |bins: &mut [Complex32]| {
                        bins.iter_mut().zip(through).for_each(|(b, t)| *b *= *t);
                    });
                    x[c] = f64::from(output[0]);
                }
            }
            // From one way to the other through silence: they are not at the same time.
            if linear != self.linear || self.fade < 1.0 {
                let step = 1.0 / (0.006 * self.rate);
                self.fade = (self.fade + if linear == self.linear { step } else { -step }).clamp(0.0, 1.0);
                if self.fade <= 0.0 && linear != self.linear {
                    self.linear = linear;
                    self.spectra.iter_mut().for_each(SpectralProcessor::reset);
                    self.since = 0;
                    self.bands.iter_mut().for_each(|b| b.state = Default::default());
                }
            }
            let loud = self.gain * self.fade;
            left[i] = ((x[0] + x[1]) * loud) as f32;
            right[i] = ((x[0] - x[1]) * loud) as f32;
        }
        self.analyzer.listen(&left[..n], &right[..n], cx.telemetry);
        let mut now = [f32::NAN; BANDS];
        now.iter_mut().zip(&self.bands).for_each(|(n, b)| *n = b.now as f32);
        cx.telemetry.curve(1, &now);
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-dynamic-eq";
    const VST3_ID: [u8; 16] = [0xfe, 0x35, 0xd5, 0xc3, 0xf3, 0xb2, 0x50, 0xef, 0x0d, 0xed, 0xd5, 0x74, 0x61, 0xe1, 0x61, 0x47];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Equalizer,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Eq,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = DynamicEq;
    const KEYED: bool = true;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, null_db, Stereo};
    use aq_suite::bench::run_effect;
    use aq_suite::gate1::{audit_effect, FxProfile};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;

    fn steps(settings: &'static [(&'static str, &'static str)]) -> Vec<i32> {
        resolve_params(&PARAMS, Box::leak(Box::new([("Test", settings)]))).remove(0).steps
    }

    /// How much louder a tone comes out, in dB, left and right, after half a second.
    fn through(settings: &'static [(&'static str, &'static str)], hz: f64, amp: f32, right: f32, key: Option<f32>) -> (f64, f64) {
        let tone = |a: f32| -> Vec<f32> { (0..72_000).map(|i| a * (f64::from(i) / 48_000.0 * hz * std::f64::consts::TAU).sin() as f32).collect() };
        let input = Stereo { l: tone(amp), r: tone(amp * right) };
        let key = key.map(|k| Stereo { l: tone(k), r: tone(k) });
        let out = run_effect::<DynamicEq>(RATE, &PARAMS, &steps(settings), &input, 256, key.as_ref());
        let gain = |v: &[f32]| 20.0 * (level_at(&v[33_600..], hz, RATE) / f64::from(amp)).max(1e-9).log10();
        (gain(&out.l), gain(&out.r))
    }

    #[test]
    fn gate1_dynamic_eq() {
        let profile = FxProfile { tail_s: 0.6, max_peak: 9.0, opens_flat: true, ..FxProfile::BASE };
        audit_effect::<DynamicEq>("AQ Dynamic EQ", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn every_type_does_what_the_picture_shows_in_both_phases() {
        for mode in ["Zero Latency", "Linear"] {
            for (kind, gain) in [("Bell", "9"), ("Low Shelf", "-6"), ("High Shelf", "6"), ("Low Cut", "0"), ("High Cut", "0"), ("Notch", "0")] {
                let settings: &'static [(&str, &str)] = Box::leak(Box::new([("mode", mode), ("type4", kind), ("freq4", "1 kHz"), ("gain4", gain), ("q4", "1.0")]));
                let s = steps(settings);
                let band = shown(&|k| PARAMS[k].value(s[k]), 3);
                for hz in [125.0, 500.0, 1_000.0, 2_500.0, 8_000.0] {
                    let (got, want) = (through(settings, hz, 0.25, 1.0, None).0, f64::from(band.db(hz as f32, band.gain)));
                    // The picture is the filter of an analog desk: near the top the digital one leans a little.
                    assert!((got - want).abs() < 0.35 || (got < -35.0 && want < -35.0), "{mode}, {kind} at {hz} Hz: {got:.2}, the picture {want:.2}");
                }
            }
        }
    }

    #[test]
    fn a_band_moves_with_its_own_level_and_up_to_its_range() {
        let settings = &[("freq4", "1 kHz"), ("range4", "-8"), ("thr4", "-30")];
        assert!(through(settings, 1_000.0, 0.003, 1.0, None).0.abs() < 0.3);
        assert!((through(settings, 1_000.0, 0.7, 1.0, None).0 + 8.0).abs() < 0.4);
        // Loud somewhere else: it stays.
        assert!(through(settings, 60.0, 0.7, 1.0, None).0.abs() < 0.2);
        // Upwards as well.
        assert!((through(&[("freq4", "1 kHz"), ("range4", "6"), ("thr4", "-30")], 1_000.0, 0.4, 1.0, None).0 - 6.0).abs() < 0.4);
        // And with the key in place of itself.
        let keyed = &[("freq4", "1 kHz"), ("range4", "-8"), ("thr4", "-30"), ("key", "Sidechain")];
        assert!(through(keyed, 1_000.0, 0.4, 1.0, Some(0.001)).0.abs() < 0.3);
        assert!((through(keyed, 1_000.0, 0.003, 1.0, Some(0.7)).0 + 8.0).abs() < 0.4);
    }

    #[test]
    fn the_middle_and_the_sides_are_apart() {
        let middle = &[("freq4", "1 kHz"), ("gain4", "6"), ("side4", "Mid")];
        let sides = &[("freq4", "1 kHz"), ("gain4", "6"), ("side4", "Side")];
        assert!((through(middle, 1_000.0, 0.2, 1.0, None).0 - 6.0).abs() < 0.1);
        assert!(through(sides, 1_000.0, 0.2, 1.0, None).0.abs() < 0.01);
        assert!(through(middle, 1_000.0, 0.2, -1.0, None).0.abs() < 0.01);
        assert!((through(sides, 1_000.0, 0.2, -1.0, None).1 - 6.0).abs() < 0.1);
    }

    #[test]
    fn linear_phase_is_late_by_what_it_says_and_keeps_the_shape() {
        let s = steps(&[("mode", "Linear"), ("freq4", "1 kHz"), ("gain4", "9")]);
        let dsp = DynamicEq::new(RATE);
        let late = dsp.latency_of(ParamView { steps: &s, defs: &PARAMS }) as usize;
        let mut input = vec![0.0; 20_000];
        input[6_000] = 1.0;
        let out = run_effect::<DynamicEq>(RATE, &PARAMS, &s, &Stereo::from_mono(input), 256, None).l;
        let top = (0..out.len()).max_by(|a, b| out[*a].abs().total_cmp(&out[*b].abs())).unwrap();
        assert_eq!(top, 6_000 + late);
        // The same before and after the middle.
        let (before, after): (Vec<f32>, Vec<f32>) = ((1..600).map(|k| out[top - k]).collect(), (1..600).map(|k| out[top + k]).collect());
        assert!(null_db(&before, &after) < -50.0, "{}", null_db(&before, &after));
        // Flat, it is only late.
        let noise = aq_suite::audit::white_noise(7, 0.3, 40_000);
        let out = run_effect::<DynamicEq>(RATE, &PARAMS, &steps(&[("mode", "Linear")]), &Stereo::from_mono(noise.clone()), 256, None).l;
        assert!(null_db(&out[late + 8_192..36_000], &noise[8_192..36_000 - late]) < -90.0);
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
    fn dragging_a_band_moves_it_and_is_one_gesture_for_the_host() {
        use aq_ui::lemon_small_fx::editor::{Btn, Extension, Mods};
        let binding = aq_ui::AqBinding::new(&AQ, aq_ui::AqPresetBank::from_entries(&AQ, PRESETS));
        let (w, h) = AQ.size.dims();
        let show = || {
            let mut c = os_ui::Canvas::new(w, h, 1.0).unwrap();
            let _ = binding.editor.render_view(&mut c, &binding.model());
            assert!(binding.editor.render_issues().is_empty(), "{:?}", binding.editor.render_issues());
        };
        show();
        let g = graph(binding.editor.frame().plot.unwrap());
        let host = std::sync::Arc::new(Host::default());
        let context: std::sync::Arc<dyn aq_suite::nih_plug::prelude::GuiContext> = host.clone();
        let mods = Mods { ctrl: false, shift: false, alt: false };
        let now = |k: usize| PARAMS[1 + 3 * EACH + k].value(binding.params.v(1 + 3 * EACH + k));
        // Band 4 stands at 600 Hz on the line; it goes to 2 kHz and up 6 dB.
        let (from, to) = ((g.x(now(FREQ)), g.y(0.0)), (g.x(2_000.0), g.y(6.0)));
        assert!(binding.editor.down(from.0, from.1, Btn::Left, mods, false, Some(&context)));
        for k in 1..=10 { binding.editor.moved(from.0 + (to.0 - from.0) * k as f32 / 10.0, from.1 + (to.1 - from.1) * k as f32 / 10.0); }
        binding.editor.up(Btn::Left, Some(&context));
        assert!((now(FREQ) / 2_000.0 - 1.0).abs() < 0.02 && (now(GAIN) - 6.0).abs() < 0.2, "{} Hz, {} dB", now(FREQ), now(GAIN));
        // Its controls are shown, and the host heard two gestures: the frequency and the gain.
        assert_eq!(binding.editor.tab(), 3);
        let heard: Vec<usize> = host.0.iter().map(|n| n.load(std::sync::atomic::Ordering::Relaxed)).collect();
        assert!(heard[0] == 2 && heard[2] == 2 && heard[1] >= 20, "{heard:?}");
        // The wheel makes it wider, a double-click turns it off.
        show();
        let q = now(Q);
        assert!(binding.editor.wheel(to.0, to.1, -1.0) && now(Q) < q);
        assert!(binding.editor.down(to.0, to.1, Btn::Left, mods, true, Some(&context)));
        binding.editor.up(Btn::Left, Some(&context));
        assert!(now(ON) < 0.5);
    }
}
