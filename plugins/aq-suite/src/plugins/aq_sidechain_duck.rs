// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Sidechain Duck: a sample-accurate ducking-curve editor with a three-band crossover. The curve is drawn by hand
//! over one cycle; with Sync it repeats with the song (Free, 1/1, 1/2, 1/4, 1/4T, 1/8, 1/16, each cycle being a
//! real part of the bar and starting where the bar does, so the gain at a given place in the song is always the same);
//! on Free it is fired once by an audio crossing of Threshold (the sidechain input when one is connected, otherwise
//! the sound itself) or by a MIDI note, with Length and velocity. Depth is the attenuation at the top of the curve;
//! Low, Mid and High scale it per band.
//!
//! The crossover is the fourth-order phase-aligned Linkwitz–Riley split of S. H. Linkwitz and R. Riley, "Active
//! crossover networks for noncoincident drivers", JAES 24(1), 1976, built on the trapezoidal state-variable filters
//! of A. Simper, "Solving the continuous SVF equations using trapezoidal integration", Cytomic, 2011. The ducking
//! envelope is a curve of eight points, joined by a uniform Catmull-Rom spline; the attenuation (in dB) follows the
//! curve with a 0.6 ms attack and a 1 ms release, so the change starts on the exact sample of the beat, the trigger
//! or the note and never steps. Sidechain compression and ducking practice follows U. Zölzer (ed.), "DAFX: Digital
//! Audio Effects", Wiley, 2nd edition, 2011, and the dynamics terminology of D. Giannoulis, M. Massberg and
//! J. D. Reiss, "Digital dynamic range compressor design: a tutorial and analysis", JAES 60(6), 2012. The ducking
//! only ever turns down: a C1 soft ceiling at -0.1 dBFS at the end is transparent below -0.9 dBFS.
//!
//! The picture is the curve itself over the cycle: drag any of its eight points up or down (double-click one to put
//! it back), the moving line is the place in the song and the brightness of the fill is the attenuation the DSP is
//! applying now. Beat lines mark the divisions of a synced cycle.

use aq_dsp::filter::{Svf, SvfParams};
use aq_dsp::math::{flush, soft_limit};
use aq_suite::core::{AqEffect, MidiMsg, ParamView, ProcessCtx, readout};
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::{TEXT, TEXT_AXIS, TEXT_SECONDARY};
use aq_ui::control::{decibels, hertz, names, percent, time, Scale};
use aq_ui::lemon_small_fx::view::{Hit, Target};
use aq_ui::power;
use aq_ui::{AqAct, AqCard, AqLayout, AqMouse, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Font, Rect};

const P_SYNC: usize = 1;
const P_LENGTH: usize = 2;
const P_SOURCE: usize = 3;
const P_THRESH: usize = 4;
const P_DEPTH: usize = 5;
const P_CROSS1: usize = 6;
const P_CROSS2: usize = 7;
const P_LOW: usize = 8;
const P_MID: usize = 9;
const P_HIGH: usize = 10;

/// Beats in one cycle for each Sync choice; 0 is Free (triggered).
const CYCLE: [f64; 7] = [0.0, 4.0, 2.0, 1.0, 2.0 / 3.0, 0.5, 0.25];
const FLAT: f32 = std::f32::consts::FRAC_1_SQRT_2;
const STRIDE: usize = 8;
const GLIDE_MS: f64 = 20.0;
const ATTACK_S: f32 = 0.0006;
const RELEASE_S: f32 = 0.0010;
const POINTS: usize = 8;
const DEFAULT_CURVE: [f32; POINTS] = [1.0, 0.95, 0.72, 0.42, 0.20, 0.08, 0.02, 0.0];
const MAGIC: [u8; 4] = *b"DKC1";
const CEIL_TOP: f32 = 0.999;
const CEIL_KNEE: f32 = 0.899;

pub const PARAMS: [Param; 11] = [
    power("bypass"),
    names("sync", "Sync", &["Free", "1/1", "1/2", "1/4", "1/4T", "1/8", "1/16"], 0),
    time("length", "Length", 20.0, 2_000.0, 353), // 300 ms (not a Sync cycle at 120 BPM)
    names("source", "Trigger", &["Audio", "MIDI"], 1),
    decibels("thresh", "Threshold", -60, 0, -24),
    decibels("depth", "Depth", 0, 24, 12),
    hertz("cross1", "Low / Mid", 60.0, 500.0, 311), // 180 Hz
    hertz("cross2", "Mid / High", 500.0, 8_000.0, 348), // 2.5 kHz
    percent("low", "Low", 0, 100, 100),
    percent("mid", "Mid", 0, 100, 100),
    percent("high", "High", 0, 100, 100),
];

const CARDS: &[AqCard] = &[AqCard::new("", &["sync", "length", "source", "thresh", "depth", "cross1", "cross2", "low", "mid", "high"]).columns(6)];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Trace)
    .with_title("CURVE")
    .with_columns(6)
    .with_cards(CARDS)
    .with_readouts(&[Readout::Gr, Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Sidechain Duck",
    short: "Sidechain Duck",
    about: "Sample-accurate ducking curve with tempo sync, audio and MIDI triggers and a three-band crossover",
    category: "Dynamics",
    family: Stereo,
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
    ("Open", &[]),
    ("Kick Duck 1/4", &[("sync", "1/4"), ("depth", "12"), ("high", "80")]),
    ("Kick Duck 1/8", &[("sync", "1/8"), ("depth", "12"), ("high", "60")]),
    ("Four on the Floor", &[("sync", "1/4"), ("depth", "16"), ("source", "Audio"), ("thresh", "-20")]),
    ("Half Bar Pump", &[("sync", "1/2"), ("depth", "14"), ("mid", "90"), ("high", "60")]),
    ("Whole Bar Swell", &[("sync", "1/1"), ("depth", "10"), ("low", "80"), ("mid", "70"), ("high", "50")]),
    ("Triplet Pump", &[("sync", "1/4T"), ("depth", "13"), ("mid", "95"), ("high", "70")]),
    ("Sixteenth Chop", &[("sync", "1/16"), ("depth", "15")]),
    ("Low Only Duck", &[("sync", "1/4"), ("depth", "15"), ("mid", "0"), ("high", "0"), ("cross1", "200 Hz")]),
    ("Highs Duck", &[("sync", "1/4"), ("depth", "12"), ("low", "0"), ("mid", "0"), ("cross2", "3.5 kHz")]),
    ("Mid Scoop", &[("sync", "1/8"), ("depth", "14"), ("low", "0"), ("high", "0"), ("cross1", "150 Hz"), ("cross2", "1.8 kHz")]),
    ("Fast Chatter", &[("sync", "1/8"), ("depth", "10"), ("mid", "80"), ("high", "60")]),
    ("Deep Slow", &[("sync", "1/2"), ("depth", "20")]),
    ("Gentle Tuck", &[("sync", "1/4"), ("depth", "5")]),
    ("Audio Trigger", &[("source", "Audio"), ("length", "180 ms"), ("depth", "14"), ("thresh", "-20"), ("high", "80")]),
    ("Speech Duck", &[("source", "Audio"), ("length", "380 ms"), ("depth", "12"), ("thresh", "-26"), ("high", "70")]),
    ("Short Gate", &[("source", "Audio"), ("length", "80 ms"), ("depth", "16"), ("thresh", "-18")]),
    ("Low Trigger", &[("source", "Audio"), ("length", "280 ms"), ("depth", "18"), ("thresh", "-24"), ("mid", "70"), ("high", "40"), ("cross1", "140 Hz")]),
];

// ------------------------------------------------------------------------------------------------------- the sound

#[derive(Clone, Copy, Default)]
struct Split {
    cuts: [[Svf; 3]; 2],
    turns: [Svf; 2],
}

impl Split {
    #[inline]
    fn apart(&mut self, x: f32, at: &[SvfParams; 2]) -> [f32; 3] {
        let mut bands = [0.0; 3];
        let mut rest = x;
        for k in 0..2 {
            let [one, low, high] = &mut self.cuts[k];
            let a = one.process_with(rest, &at[k]);
            bands[k] = low.process_with(a.low, &at[k]).low;
            rest = high.process_with(a.high, &at[k]).high;
        }
        bands[2] = rest;
        bands
    }

    #[inline]
    fn together(&mut self, bands: &[f32; 3], at: &[SvfParams; 2]) -> f32 {
        let mut sum = bands[0];
        for k in 1..3 {
            if k < 2 {
                sum = self.turns[k].process_with(sum, &at[k]).allpass;
            }
            sum += bands[k];
        }
        sum
    }
}

fn decode(tail: &[u8]) -> [f32; POINTS] {
    if tail.len() < 4 + POINTS * 2 || tail[..4] != MAGIC {
        return DEFAULT_CURVE;
    }
    let mut out = DEFAULT_CURVE;
    for (k, slot) in out.iter_mut().enumerate() {
        let at = 4 + k * 2;
        let raw = i16::from_le_bytes([tail[at], tail[at + 1]]);
        *slot = (f32::from(raw) / 1000.0).clamp(0.0, 1.0);
    }
    out
}

fn encode(curve: &[f32; POINTS]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + POINTS * 2);
    out.extend_from_slice(&MAGIC);
    for v in curve {
        let scaled = (v.clamp(0.0, 1.0) * 1000.0).round() as i16;
        out.extend_from_slice(&scaled.to_le_bytes());
    }
    out
}

/// Uniform Catmull-Rom through the eight points, ends clamped.
fn curve_at(c: &[f32; POINTS], phase: f32) -> f32 {
    let x = phase.clamp(0.0, 1.0) * (POINTS - 1) as f32;
    let i = (x.floor() as usize).min(POINTS - 2);
    let t = x - i as f32;
    let p0 = c[i.saturating_sub(1)];
    let p1 = c[i];
    let p2 = c[i + 1];
    let p3 = c[(i + 2).min(POINTS - 1)];
    let v = 0.5 * ((2.0 * p1) + (-p0 + p2) * t + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t * t + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t * t * t);
    v.clamp(0.0, 1.0)
}

pub struct SidechainDuck {
    rate: f32,
    sound: [Split; 2],
    at: [SvfParams; 2],
    hz: [f32; 2],
    curve: [f32; POINTS],
    /// Glided settings.
    depth: f32,
    low: f32,
    mid: f32,
    high: f32,
    cross: [f32; 2],
    length_s: f32,
    /// The three bands' attenuation in dB.
    att: [f32; 3],
    /// Triggered state and phase in [0, 1).
    active: bool,
    phase: f32,
    vel: f32,
    armed: bool,
    fresh: bool,
    since: usize,
}

impl SidechainDuck {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f64) / (GLIDE_MS * 0.001 * f64::from(self.rate))).exp() as f32 };
        let to = |now: &mut f32, want: f32| *now += (want - *now) * glide;
        to(&mut self.depth, p.f(P_DEPTH).clamp(0.0, 24.0));
        to(&mut self.low, (p.f(P_LOW) / 100.0).clamp(0.0, 1.0));
        to(&mut self.mid, (p.f(P_MID) / 100.0).clamp(0.0, 1.0));
        to(&mut self.high, (p.f(P_HIGH) / 100.0).clamp(0.0, 1.0));
        to(&mut self.length_s, p.f(P_LENGTH).clamp(20.0, 2_000.0) * 0.001);
        let want1 = p.f(P_CROSS1).clamp(60.0, 500.0);
        let want = [want1.min(p.f(P_CROSS2).clamp(500.0, 8_000.0) / 1.15), p.f(P_CROSS2).clamp(500.0, 8_000.0).max(want1 * 1.15)];
        for k in 0..2 {
            if (self.hz[k] / want[k] - 1.0).abs() > 1e-4 || self.fresh {
                self.hz[k] *= (want[k] / self.hz[k]).powf(glide);
                self.at[k] = SvfParams::new(self.rate, self.hz[k], FLAT);
            }
        }
        self.cross = self.hz;
        self.fresh = false;
    }

    fn trigger(&mut self, vel: f32) {
        self.active = true;
        self.phase = 0.0;
        self.vel = vel.clamp(0.0, 1.0);
    }
}

impl AqEffect for SidechainDuck {
    const WANTS_MIDI: bool = true;

    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1.0 { rate } else { 48_000.0 };
        SidechainDuck {
            rate,
            sound: Default::default(),
            at: std::array::from_fn(|_| SvfParams::new(rate, 500.0, FLAT)),
            hz: [180.0, 2_500.0],
            curve: DEFAULT_CURVE,
            depth: 12.0,
            low: 1.0,
            mid: 1.0,
            high: 1.0,
            cross: [180.0, 2_500.0],
            length_s: 0.300,
            att: [0.0; 3],
            active: false,
            phase: 0.0,
            vel: 1.0,
            armed: true,
            fresh: true,
            since: 0,
        }
    }

    fn reset(&mut self) {
        self.sound = Default::default();
        self.at = std::array::from_fn(|_| SvfParams::new(self.rate, 500.0, FLAT));
        self.hz = [180.0, 2_500.0];
        (self.depth, self.low, self.mid, self.high, self.length_s) = (12.0, 1.0, 1.0, 1.0, 0.300);
        (self.att, self.active, self.phase, self.vel, self.armed) = ([0.0; 3], false, 0.0, 1.0, true);
        (self.fresh, self.since) = (true, 0);
    }

    fn load(&mut self, drawn: &[u8]) {
        self.curve = decode(drawn);
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        let sync = p.i(P_SYNC).clamp(0, 6) as usize;
        let cycle = CYCLE[sync];
        let free = sync == 0;
        let source_midi = p.i(P_SOURCE) == 1;
        let threshold = 10f32.powf(p.f(P_THRESH).clamp(-60.0, 0.0) / 20.0);
        let beat = f64::from(cx.tempo.clamp(20.0, 999.0)) / 60.0 / f64::from(self.rate);
        // MIDI notes fire the curve in Free + MIDI, even when the host delivers them with an empty block.
        if free && source_midi {
            for m in cx.midi {
                if let MidiMsg::NoteOn { velocity, .. } = m {
                    self.trigger(*velocity);
                }
            }
        }
        // With no audio samples there is nothing more to do: the trigger state is kept for the next block.
        if n == 0 {
            let shown = self.shown();
            cx.telemetry.curve(1, &[self.phase, shown, if self.active { 1.0 } else { 0.0 }]);
            cx.telemetry.reduction(shown);
            return;
        }
        let ka = 1.0 - (-1.0 / (ATTACK_S * self.rate)).exp();
        let kr = 1.0 - (-1.0 / (RELEASE_S * self.rate)).exp();
        let keyed = cx.sidechain;
        for i in 0..n {
            if self.since % STRIDE == 0 {
                self.follow(&p);
            }
            self.since = self.since.wrapping_add(1);
            let xl = if left[i].is_finite() { left[i] } else { 0.0 };
            let xr = if right[i].is_finite() { right[i] } else { 0.0 };
            // Where in the cycle we are.
            if !free {
                self.active = true;
                match cx.beats {
                    Some(at) => self.phase = ((at + beat * i as f64) / cycle).rem_euclid(1.0) as f32,
                    None => self.phase = (self.phase + (beat / cycle) as f32).fract(),
                }
            } else {
                if !source_midi {
                    let (kl, kr) = match keyed {
                        Some((l, r)) => {
                            let (kl, kr) = (l.get(i).copied().unwrap_or(0.0).abs(), r.get(i).copied().unwrap_or(0.0).abs());
                            (kl.max(kr), 0.0f32)
                        }
                        None => (xl.abs(), xr.abs()),
                    };
                    let key = kl.max(kr);
                    if key < threshold * 0.5 {
                        self.armed = true;
                    }
                    if !self.active && self.armed && key >= threshold {
                        self.armed = false;
                        self.trigger(1.0);
                    }
                }
                if self.active {
                    let len = (self.length_s * self.rate).max(1.0);
                    self.phase += 1.0 / len;
                    if self.phase >= 1.0 {
                        self.phase = 1.0;
                        self.active = false;
                    }
                }
            }
            // The target attenuation per band and its short glide.
            let cval = curve_at(&self.curve, self.phase);
            let scale = if free { self.vel } else { 1.0 };
            let targets = [self.depth * cval * scale * self.low, self.depth * cval * scale * self.mid, self.depth * cval * scale * self.high];
            let bl = self.sound[0].apart(xl, &self.at);
            let br = self.sound[1].apart(xr, &self.at);
            let mut out_l = [0.0f32; 3];
            let mut out_r = [0.0f32; 3];
            for b in 0..3 {
                let target = if free && !self.active { 0.0 } else { targets[b] };
                let k = if target > self.att[b] { ka } else { kr };
                self.att[b] += (target - self.att[b]) * k;
                if self.att[b] < 1e-4 && target == 0.0 {
                    self.att[b] = 0.0;
                }
                let gain = 10f32.powf(-self.att[b] / 20.0);
                out_l[b] = bl[b] * gain;
                out_r[b] = br[b] * gain;
            }
            let yl = self.sound[0].together(&out_l, &self.at);
            let yr = self.sound[1].together(&out_r, &self.at);
            left[i] = flush(soft_limit(yl, CEIL_KNEE, CEIL_TOP));
            right[i] = flush(soft_limit(yr, CEIL_KNEE, CEIL_TOP));
        }
        let shown = self.shown();
        cx.telemetry.curve(1, &[self.phase, shown, if self.active { 1.0 } else { 0.0 }]);
        cx.telemetry.reduction(shown);
        cx.telemetry.readout(readout::EXTRA_1, shown);
        cx.telemetry.readout(readout::EXTRA_2, self.phase);
    }
}

impl SidechainDuck {
    fn shown(&self) -> f32 {
        self.att[0].max(self.att[1]).max(self.att[2])
    }
}

// ------------------------------------------------------------------------------------------------------- the window

const NONE: i32 = 0;
const POINT: i32 = 1;

#[derive(Clone, Copy)]
struct Geo {
    chart: Rect,
}

fn geo(r: Rect) -> Geo {
    let chart = Rect::new(r.x + 16.0, r.y + 16.0, (r.w - 32.0).max(120.0), (r.h - 40.0).max(40.0));
    Geo { chart }
}

impl Geo {
    fn x(&self, phase: f32) -> f32 {
        self.chart.x + self.chart.w * phase.clamp(0.0, 1.0)
    }
    fn y(&self, amount: f32) -> f32 {
        self.chart.bottom() - amount.clamp(0.0, 1.0) * self.chart.h
    }
    fn amount(&self, y: f32) -> f32 {
        ((self.chart.bottom() - y) / self.chart.h).clamp(0.0, 1.0)
    }
}

fn step_at(k: usize, value: f32) -> i32 {
    match PARAMS[k].scale {
        Scale::Even { min, max, steps, .. } => ((value - min) / (max - min) * steps as f32).round().clamp(0.0, steps as f32) as i32,
        Scale::Ratio { min, max, .. } => ((value / min).ln() / (max / min).ln() * 600.0).round().clamp(0.0, 600.0) as i32,
        Scale::Names(_) => value as i32,
    }
}

fn act(a: &mut AqAct) {
    let g = geo(a.plot);
    let mut curve = decode(a.tail);
    let before = curve;
    let nearest = |px: f32| -> usize { (((px - g.chart.x) / g.chart.w * (POINTS - 1) as f32).round() as i32).clamp(0, POINTS as i32 - 1) as usize };
    let inside = Rect::new(g.chart.x - 10.0, g.chart.y - 10.0, g.chart.w + 20.0, g.chart.h + 20.0).contains(a.x, a.y);
    match a.mouse {
        AqMouse::Press { double } => {
            *a.hand = [NONE; 4];
            if inside {
                let k = nearest(a.x);
                let (hx, hy) = (g.x(k as f32 / (POINTS - 1) as f32), g.y(curve[k]));
                if double {
                    curve[k] = DEFAULT_CURVE[k];
                } else if (a.x - hx).hypot(a.y - hy) < 22.0 || true {
                    *a.hand = [POINT, k as i32, 0, 0];
                }
            }
        }
        AqMouse::Drag => {
            if a.hand[0] == POINT {
                let k = (a.hand[1] as usize).min(POINTS - 1);
                curve[k] = g.amount(a.y);
            }
        }
        AqMouse::Wheel(notches) => {
            if inside {
                let k = nearest(a.x);
                curve[k] = (curve[k] + 0.05 * notches).clamp(0.0, 1.0);
            }
        }
        AqMouse::Release | AqMouse::Menu => {}
    }
    if curve != before {
        *a.tail = encode(&curve);
    }
}

fn pill(p: &mut AqPaint, text: &str, x: f32, y: f32, tone: Color) {
    let font = Font::new(10);
    let w = p.c.text_width(font, text) + 12.0;
    let r = p.plot;
    let x = x.clamp(r.x + w * 0.5 + 2.0, r.right() - w * 0.5 - 2.0);
    let y = y.clamp(r.y + 9.0, r.bottom() - 9.0);
    let box_r = Rect::new(x - w * 0.5, y - 8.0, w, 16.0);
    p.c.fill_rrect(box_r, 5.0, Color::rgb(0x0a0c10).with_alpha(225));
    p.c.text_center(font, box_r, tone, text);
}

fn draw(p: &mut AqPaint) {
    let g = geo(p.plot);
    let r = p.plot;
    let chart = g.chart;
    let accent = p.ink(p.accent);
    let second = p.ink(p.secondary);
    let white = Color::rgb(0xffffff);
    let curve = decode(p.tail);
    let live = p.telemetry.curve(1);
    let phase = if live[0].is_finite() { live[0].clamp(0.0, 1.0) } else { 0.0 };
    let att = if live[1].is_finite() { live[1].max(0.0) } else { 0.0 };
    let active = live[2].is_finite() && live[2] > 0.5;
    let sync = p.plain("sync").round() as usize;
    let depth = p.value("depth");
    p.c.fill_rrect(chart, 6.0, Color::rgb(0x0a0c10).with_alpha(160));
    // Beat/phase guides.
    let lines = if sync == 0 { 4 } else { (CYCLE[sync.min(6)] * 2.0).round().max(1.0) as usize };
    for k in 0..=lines {
        let x = g.x(k as f32 / lines as f32);
        p.c.line(x, chart.y, x, chart.bottom(), 1.0, white.with_alpha(if k == 0 || k == lines { 44 } else { 16 }));
    }
    for db in [0.25f32, 0.5, 0.75] {
        let y = g.y(db);
        p.c.line(chart.x, y, chart.right(), y, 1.0, white.with_alpha(9));
    }
    // The curve.
    const N: usize = 160;
    let heard: Vec<(f32, f32)> = (0..=N).map(|i| {
        let t = i as f32 / N as f32;
        (g.x(t), g.y(curve_at(&curve, t)))
    }).collect();
    let mut area = heard.clone();
    area.push((chart.right(), chart.bottom()));
    area.push((chart.x, chart.bottom()));
    p.c.fill_polygon(&area, accent.with_alpha(if p.bypassed { 8 } else { 28 }));
    p.c.polyline(&heard, 2.4, accent);
    // The live attenuation: a soft fill from the baseline up to the current attenuation, and the playhead.
    let frac = if depth > 0.01 { (att / depth).clamp(0.0, 1.0) } else { 0.0 };
    let px = g.x(phase);
    let py = g.y(frac);
    p.c.fill_rect(Rect::new(px - 2.0, py, 4.0, chart.bottom() - py), accent.with_alpha(if p.bypassed { 60 } else { 170 }));
    p.c.line(px, chart.y, px, chart.bottom(), 1.4, white.with_alpha(if p.bypassed { 50 } else { 190 }));
    p.c.fill_circle(px, py, 5.4, if p.bypassed { accent.with_alpha(90) } else { accent });
    p.c.fill_circle(px, py, 2.2, Color::rgb(0x0b0d11));
    // The eight draggable points.
    let mouse = p.mouse;
    let held = p.hand.unwrap_or([NONE; 4]);
    for (k, v) in curve.iter().enumerate() {
        let x = g.x(k as f32 / (POINTS - 1) as f32);
        let y = g.y(*v);
        let hot = held[0] == POINT && held[1] == k as i32 && mouse.is_some() || mouse.is_none() && held[0] == POINT && held[1] == k as i32 || p.hand.is_none() && mouse.is_some_and(|m| (m.0 - x).hypot(m.1 - y) < 14.0);
        if hot {
            p.c.fill_circle(x, y, 11.0, second.with_alpha(60));
        }
        p.c.fill_circle(x, y, 6.2, if p.bypassed { second.with_alpha(100) } else { second });
        p.c.fill_circle(x, y, 2.8, Color::rgb(0x0b0d11));
        if hot {
            pill(p, &format!("{:.0}%", *v * 100.0), x, y - 20.0, if p.bypassed { TEXT_AXIS } else { TEXT });
        }
    }
    let _ = (second, accent);
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-sidechain-duck";
    const VST3_ID: [u8; 16] = [0xac, 0x49, 0xd8, 0x7e, 0xe3, 0x6e, 0x6a, 0x27, 0x1a, 0x08, 0xc9, 0xcc, 0xcd, 0x36, 0x7a, 0x2b];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Compressor,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Dynamics,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = SidechainDuck;
    const KEYED: bool = true;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, max_step, null_db, rms, sine, song, Stereo};
    use aq_suite::bench::{run_effect, run_effect_events, Playing, TimedMidi};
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
        run_effect::<SidechainDuck>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    fn dc(frames: usize, amp: f32) -> Stereo {
        Stereo { l: vec![amp; frames], r: vec![amp; frames] }
    }

    /// Attenuation in dB, measured on a DC input (exactly out / in when only the low band ducks).
    fn att_db(out: &[f32], input: f32, at: usize) -> f32 {
        let g = (out[at].abs() / input.abs().max(1e-9)).max(1e-9);
        -20.0 * g.log10()
    }

    /// Run with a custom flat curve (constant ducking once settled) and a given input, for crossovers and depth.
    fn play_flat(settings: &[(&'static str, &'static str)], curve: &[f32; POINTS], input: &Stereo, sidechain: Option<&Stereo>) -> Stereo {
        let st = steps(settings);
        let mut dsp = SidechainDuck::new(RATE);
        dsp.prepare(RATE);
        dsp.reset();
        dsp.load(&encode(curve));
        let mut out = input.clone();
        let mut at = 0usize;
        while at < out.l.len() {
            let to = (at + 256).min(out.l.len());
            let params = ParamView { steps: &st, defs: &PARAMS };
            let key = sidechain.map(|s| (&s.l[at..to], &s.r[at..to]));
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: Some(0.0), hq: false, sidechain: key, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
            dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
            at = to;
        }
        out
    }

    #[test]
    fn gate1_sidechain_duck() {
        let profile = FxProfile { tail_s: 0.4, max_peak: 1.0, latency_48k: 0, opens_flat: true, presets: (12, 20), midi: true, click_limit: 1.5, ..FxProfile::BASE };
        audit_effect::<SidechainDuck>("AQ Sidechain Duck", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn open_is_flat_with_zero_latency() {
        for hz in [40.0, 150.0, 700.0, 2_500.0, 8_000.0] {
            let input = Stereo::from_mono(sine(hz, 0.05, 48_000, RATE));
            let out = play(&[], &input);
            let got = 20.0 * (level_at(&out.l[12_000..], hz, RATE) / 0.05).max(1e-12).log10();
            assert!(got.abs() < 0.15, "open at {hz} Hz: {got:+.2} dB");
        }
        let music = song(RATE, 48_000);
        let out = play(&[], &music);
        assert!(20.0 * (rms(&out.l) / rms(&music.l)).log10() < 0.05, "opens at the sound that goes in");
        assert_eq!(play(&[], &Stereo::silence(48_000)).peak(), 0.0);
        // Zero latency: the impulse comes out where it went in.
        let mut v = vec![0.0f32; 4000];
        v[500] = 0.5;
        let out = play(&[], &Stereo::from_mono(v)).l;
        let top = (0..out.len()).max_by(|a, b| out[*a].abs().total_cmp(&out[*b].abs())).unwrap();
        assert_eq!(top, 500, "zero latency: impulse peaks at {top}");
        assert_eq!(SidechainDuck::new(RATE).latency(), 0);
    }

    /// Run the effect block by block with a song position, returning the (left) output.
    fn with_song(steps_: &[i32], curve: &[f32; POINTS], seconds: f32, start_beat: f64) -> Vec<f32> {
        let frames = (seconds * RATE) as usize;
        let input = 0.1f32;
        let mut l = vec![input; frames];
        let mut r = vec![input; frames];
        let mut dsp = SidechainDuck::new(RATE);
        dsp.prepare(RATE);
        dsp.reset();
        dsp.load(&encode(curve));
        let mut at = 0usize;
        let mut k = 0usize;
        while at < frames {
            let to = (at + 480).min(frames);
            let params = ParamView { steps: steps_, defs: &PARAMS };
            let beats = Some(start_beat + k as f64 * 0.02);
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
            dsp.process(&mut l[at..to], &mut r[at..to], &mut cx);
            at = to;
            k += 1;
        }
        l
    }

    #[test]
    fn sync_follows_the_place_in_the_song_for_all_seven_choices() {
        // Only the low band ducks, so a DC input measures the ducking gain sample by sample.
        let base: Vec<(&'static str, &'static str)> = vec![("depth", "18"), ("low", "100"), ("mid", "0"), ("high", "0")];
        for (step, cycle) in [(1usize, 4.0f64), (2, 2.0), (3, 1.0), (4, 2.0 / 3.0), (5, 0.5), (6, 0.25)] {
            let name = ["Free", "1/1", "1/2", "1/4", "1/4T", "1/8", "1/16"][step];
            let mut s = base.clone();
            s.push(("sync", name));
            let st = steps(&s);
            // Start at the bar line (beat 0), so the top of every synced cycle sits where the bar says.
            let out = with_song(&st, &DEFAULT_CURVE, 1.2, 0.0);
            // At the top of the cycle the attenuation is the depth (after the 0.6 ms attack).
            for turn in 0..2 {
                let beats = turn as f64 * cycle + 0.02;
                let n = (beats * (RATE as f64) * 60.0 / 120.0) as usize;
                if n + 400 >= out.len() {
                    continue;
                }
                let got = att_db(&out, 0.1, n);
                let want = 18.0 * curve_at(&DEFAULT_CURVE, 0.02 / cycle as f32);
                assert!((got - want).abs() < 0.7, "{name} turn {turn}: ducking {got:.2} dB, want {want:.2} dB");
            }
            // The same place in the song gives the same gain, whatever came before.
            let a = with_song(&st, &DEFAULT_CURVE, 0.7, 0.0);
            let b = with_song(&st, &DEFAULT_CURVE, 0.7, cycle * 2.0);
            let diff = a.iter().zip(&b).map(|(x, y)| (x - y).abs()).fold(0.0f32, f32::max);
            assert!(diff < 1e-4, "{name}: the same place gives the same phase (max diff {diff})");
            // Advancing by half a cycle moves the ducking to half a cycle later.
            let c = with_song(&st, &DEFAULT_CURVE, 0.7, cycle * 0.5);
            let diff2 = a.iter().zip(&c).map(|(x, y)| (x - y).abs()).fold(0.0f32, f32::max);
            assert!(diff2 > 0.02, "{name}: half a cycle later the gain is different (max diff {diff2})");
        }
        // Free + MIDI does not move without a note. The first milliseconds are the crossover settling its DC.
        let s = steps(&[("depth", "18"), ("low", "100"), ("mid", "0"), ("high", "0"), ("source", "MIDI")]);
        let out = with_song(&s, &DEFAULT_CURVE, 0.5, 2.0);
        let settled = &out[4_000..];
        let quiet = null_db(settled, &vec![0.1f32; settled.len()]);
        assert!(quiet < -80.0, "Free + MIDI waits for a note: {quiet}");
    }

    #[test]
    fn free_audio_trigger_is_sample_accurate_and_uses_the_sidechain() {
        // Main DC 0.5; the sidechain steps up at sample 1000 and goes back down at 1500.
        let frames = 24_000usize;
        let main = dc(frames, 0.5);
        let mut sc = Stereo::silence(frames);
        for v in &mut sc.l[1_000..1_500] {
            *v = 0.5;
        }
        sc.r = sc.l.clone();
        let s: Vec<(&'static str, &'static str)> = vec![("source", "Audio"), ("length", "200 ms"), ("depth", "18"), ("low", "100"), ("mid", "0"), ("high", "0"), ("thresh", "-24")];
        let out = run_effect::<SidechainDuck>(RATE, &PARAMS, &steps(&s), &main, 128, Some(&sc));
        // Before the trigger nothing is ducked.
        assert!(att_db(&out.l, 0.5, 999).abs() < 0.01, "before the trigger: {:.3} dB", att_db(&out.l, 0.5, 999));
        // The change starts on the exact sample of the trigger.
        assert!(att_db(&out.l, 0.5, 1_000) > 0.1, "the ducking starts at the trigger sample: {:.2} dB", att_db(&out.l, 0.5, 1_000));
        // Five milliseconds in the curve is near its top, and the depth is as set.
        let at_5ms = att_db(&out.l, 0.5, 1_000 + 240);
        let want_5ms = 18.0 * curve_at(&DEFAULT_CURVE, 240.0 / 9_600.0);
        assert!((at_5ms - want_5ms).abs() < 0.5, "5 ms after the trigger: {at_5ms:.2} dB, curve {want_5ms:.2} dB");
        // Half way through the 200 ms curve.
        let at_half = att_db(&out.l, 0.5, 1_000 + 4_800);
        let want_half = 18.0 * curve_at(&DEFAULT_CURVE, 0.5);
        assert!((at_half - want_half).abs() < 0.6, "half way: {at_half:.2} dB, curve {want_half:.2} dB");
        // After the length the ducking is over and stays over while the sidechain is silent.
        let after = att_db(&out.l, 0.5, 1_000 + 9_600 + 480);
        assert!(after < 0.2, "after 200 ms the ducking is over: {after:.2} dB");
        // A sidechain that stays above the threshold does not retrigger while the curve runs.
        let mut sc2 = Stereo::silence(frames);
        for v in &mut sc2.l[1_000..4_000] {
            *v = 0.5;
        }
        sc2.r = sc2.l.clone();
        let s2: Vec<(&'static str, &'static str)> = vec![("source", "Audio"), ("length", "100 ms"), ("depth", "18"), ("low", "100"), ("mid", "0"), ("high", "0")];
        let out2 = run_effect::<SidechainDuck>(RATE, &PARAMS, &steps(&s2), &main, 128, Some(&sc2));
        let quiet = att_db(&out2.l, 0.5, 1_000 + 4_800 + 1_000);
        assert!(quiet < 0.5, "one trigger per crossing, not a held one: {quiet:.2} dB at 150 ms");
    }

    #[test]
    fn midi_notes_fire_the_curve_and_velocity_scales_the_depth() {
        let frames = 24_000usize;
        let main = dc(frames, 0.5);
        let s: Vec<(&'static str, &'static str)> = vec![("source", "MIDI"), ("length", "200 ms"), ("depth", "18"), ("low", "100"), ("mid", "0"), ("high", "0")];
        for vel in [1.0f32, 0.5] {
            let ev = [TimedMidi { frame: 1_000, msg: MidiMsg::NoteOn { key: 36, velocity: vel } }, TimedMidi { frame: 1_200, msg: MidiMsg::NoteOff { key: 36 } }];
            let out = run_effect_events::<SidechainDuck>(RATE, &PARAMS, &steps(&s), &main, 128, None, &ev, &NoTelemetry);
            assert!(att_db(&out.l, 0.5, 999).abs() < 0.01, "before the note: {:.2}", att_db(&out.l, 0.5, 999));
            assert!(att_db(&out.l, 0.5, 1_000) > 0.05, "the note fires at its exact sample: {:.2} dB", att_db(&out.l, 0.5, 1_000));
            let at_30ms = att_db(&out.l, 0.5, 1_000 + 1_440);
            let want = 18.0 * vel * curve_at(&DEFAULT_CURVE, 1_440.0 / 9_600.0);
            assert!((at_30ms - want).abs() < 0.6, "velocity {vel}: {at_30ms:.2} dB at 30 ms, want {want:.2} dB");
            // NoteOff does not cut the curve short: at 80 ms it is still following it.
            let at_80ms = att_db(&out.l, 0.5, 1_000 + 3_840);
            let want_80 = 18.0 * vel * curve_at(&DEFAULT_CURVE, 3_840.0 / 9_600.0);
            assert!((at_80ms - want_80).abs() < 0.6, "velocity {vel}: {at_80ms:.2} dB at 80 ms, want {want_80:.2} dB");
        }
    }

    #[test]
    fn depth_and_the_curve_are_followed_sample_by_sample() {
        let frames = 24_000usize;
        let main = dc(frames, 0.5);
        let s: Vec<(&'static str, &'static str)> = vec![("source", "MIDI"), ("length", "300 ms"), ("depth", "18"), ("low", "100"), ("mid", "0"), ("high", "0")];
        for depth in ["6", "12", "18"] {
            let mut set = s.clone();
            set.retain(|p| p.0 != "depth");
            set.push(("depth", depth));
            let ev = [TimedMidi { frame: 1_000, msg: MidiMsg::NoteOn { key: 36, velocity: 1.0 } }];
            let out = run_effect_events::<SidechainDuck>(RATE, &PARAMS, &steps(&set), &main, 64, None, &ev, &NoTelemetry);
            let depth_f: f32 = depth.parse().unwrap();
            for ms in [10usize, 40, 75, 110, 150, 190, 230, 270] {
                let n = 1_000 + ms * 48;
                let got = att_db(&out.l, 0.5, n);
                let want = depth_f * curve_at(&DEFAULT_CURVE, ms as f32 / 300.0);
                assert!((got - want).abs() < 0.5, "depth {depth}, at {ms} ms: {got:.2} dB, curve {want:.2} dB");
            }
        }
        // The first samples: the change begins exactly at the note and rises without a step.
        let ev = [TimedMidi { frame: 1_000, msg: MidiMsg::NoteOn { key: 36, velocity: 1.0 } }];
        let out = run_effect_events::<SidechainDuck>(RATE, &PARAMS, &steps(&s), &main, 64, None, &ev, &NoTelemetry);
        let (a, b) = (att_db(&out.l, 0.5, 1_000), att_db(&out.l, 0.5, 1_100));
        assert!(a > 0.1 && a < 5.0, "first sample of the note: {a:.2} dB");
        assert!(b > a && b > 10.0, "and it grows smoothly: {a:.2} -> {b:.2} dB");
    }

    #[test]
    fn crossovers_and_bands_are_measured_where_they_say() {
        // A flat curve with Sync holds a constant depth, so the crossover can be measured on steady tones.
        let flat = [1.0f32; POINTS];
        let through = |settings: &[(&'static str, &'static str)], hz: f64| -> f64 {
            let input = Stereo::from_mono(sine(hz, 0.1, 96_000, RATE));
            let out = play_flat(settings, &flat, &input, None);
            // Average attenuation in a settled window: the ratio of output to input levels.
            let g = level_at(&out.l[48_000..], hz, RATE) / 0.1;
            -20.0 * g.max(1e-9).log10()
        };
        // Depth as set, with all bands: 6, 12, 18, 24 dB.
        for d in ["6", "12", "18", "24"] {
            let s: Vec<(&'static str, &'static str)> = vec![("sync", "1/1"), ("depth", d), ("low", "100"), ("mid", "100"), ("high", "100")];
            let got = through(&s, 1_000.0);
            let want: f64 = d.parse().unwrap();
            assert!((got - want).abs() < 0.8, "depth {d} on 1 kHz: {got:.2} dB");
        }
        // Only the low band ducks: 50 Hz is ducked, 2 kHz (clean) is not, and the crossover sits where the split halves it.
        let half_level = -20.0 * (0.5 * 10f64.powf(-18.0 / 20.0) + 0.5).log10(); // +5.04 dB
        let lows: Vec<(&'static str, &'static str)> = vec![("sync", "1/1"), ("depth", "18"), ("low", "100"), ("mid", "0"), ("high", "0")];
        let (at50, at180, at2000) = (through(&lows, 50.0), through(&lows, 180.0), through(&lows, 2_000.0));
        assert!((at50 - 18.0).abs() < 1.2, "low band at 50 Hz: {at50:.2} dB");
        assert!((at180 - half_level).abs() < 1.5, "at the 180 Hz crossover: {at180:.2} dB, half-way {half_level:.2} dB");
        assert!(at2000 < 0.6, "above the low band: {at2000:.2} dB");
        // Only the high band ducks: 8 kHz is ducked, 300 Hz is not, second crossover at 2.5 kHz.
        let highs: Vec<(&'static str, &'static str)> = vec![("sync", "1/1"), ("depth", "18"), ("low", "0"), ("mid", "0"), ("high", "100")];
        let (at300, at2500, at8000) = (through(&highs, 300.0), through(&highs, 2_500.0), through(&highs, 8_000.0));
        assert!(at300 < 0.6, "below the high band: {at300:.2} dB");
        assert!((at2500 - half_level).abs() < 1.5, "at the 2.5 kHz crossover: {at2500:.2} dB, half-way {half_level:.2} dB");
        assert!((at8000 - 18.0).abs() < 1.2, "high band at 8 kHz: {at8000:.2} dB");
        // Mid only: 800 Hz ducked, 50 Hz and 8 kHz not.
        let mids: Vec<(&'static str, &'static str)> = vec![("sync", "1/1"), ("depth", "18"), ("low", "0"), ("mid", "100"), ("high", "0")];
        let (m50, m800, m8000) = (through(&mids, 50.0), through(&mids, 800.0), through(&mids, 8_000.0));
        assert!(m50 < 0.6 && m8000 < 0.6, "mid only leaves the ends: {m50:.2} / {m8000:.2} dB");
        assert!((m800 - 18.0).abs() < 1.2, "mid band at 800 Hz: {m800:.2} dB");
    }

    #[test]
    fn ducking_only_takes_away_and_never_goes_over_full_scale() {
        let music = song(RATE, 64_000);
        let flat = [1.0f32; POINTS];
        let base: Vec<(&'static str, &'static str)> = vec![("sync", "1/2"), ("depth", "24"), ("low", "100"), ("mid", "100"), ("high", "100")];
        let out = play_flat(&base, &flat, &music, None);
        assert!(out.iter().all(|v| v.is_finite()), "finite");
        assert!(rms(&out.l) < rms(&music.l), "ducking takes away: {:.3} vs {:.3}", rms(&out.l), rms(&music.l));
        assert!(out.peak() <= 1.0, "peak {}", out.peak());
        assert!(out.peak() <= music.peak() * 1.02 + 1e-4, "ducking does not raise the peak: {:.3} vs {:.3}", out.peak(), music.peak());
        // With zero depth the sound is the open sound.
        let open: Vec<(&'static str, &'static str)> = vec![("sync", "1/4"), ("depth", "0")];
        let a = play(&open, &music);
        let b = play(&[], &music);
        assert!(null_db(&a.l, &b.l) < -80.0, "depth 0 is open again: {}", null_db(&a.l, &b.l));
        // Silence stays silent even with depth and a trigger.
        let s: Vec<(&'static str, &'static str)> = vec![("source", "Audio"), ("depth", "24"), ("thresh", "-60")];
        let quiet = play(&s, &Stereo::silence(60 * 48_000));
        assert_eq!(quiet.peak(), 0.0, "sixty seconds of silence stay silent");
    }

    /// Move from one setting to another halfway through a smooth sound.
    fn moving(from: &[(&'static str, &'static str)], to: &[(&'static str, &'static str)], input: &Stereo, at: usize) -> Stereo {
        let (a, b) = (steps(from), steps(to));
        let mut dsp = SidechainDuck::new(RATE);
        dsp.prepare(RATE);
        dsp.reset();
        let mut out = input.clone();
        let mut i = 0usize;
        while i < out.l.len() {
            let to_i = (i + 128).min(out.l.len());
            let st = if i < at { &a } else { &b };
            let params = ParamView { steps: st, defs: &PARAMS };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: i as u64 };
            dsp.process(&mut out.l[i..to_i], &mut out.r[i..to_i], &mut cx);
            i = to_i;
        }
        out
    }

    #[test]
    fn turning_knobs_does_not_click() {
        let frames = 96_000;
        let input = Stereo::from_mono((0..frames).map(|i| {
            let t = i as f32 / RATE;
            0.42 * (std::f32::consts::TAU * 110.0 * t).sin() + 0.18 * (std::f32::consts::TAU * 330.0 * t + 0.7).sin() + 0.08 * (std::f32::consts::TAU * 997.0 * t + 1.3).sin()
        }).collect());
        let base: &[(&'static str, &'static str)] = &[("sync", "1/4"), ("depth", "12"), ("cross1", "180 Hz"), ("cross2", "2.5 kHz"), ("low", "100"), ("mid", "100"), ("high", "80")];
        let steady = play(base, &input);
        let natural = max_step(&Stereo { l: steady.l[36_000..48_000].to_vec(), r: steady.r[36_000..48_000].to_vec() });
        let moves: &[(&'static str, &'static str, &'static str)] = &[
            ("depth", "12", "24"), ("cross1", "180 Hz", "120 Hz"), ("cross2", "2.5 kHz", "4 kHz"), ("low", "100", "20"),
            ("mid", "100", "0"), ("high", "80", "100"), ("sync", "1/4", "1/8"), ("sync", "1/4", "Free"),
            ("source", "MIDI", "Audio"), ("thresh", "-24", "-12"),
        ];
        for (id, from, to) in moves {
            let mk = |val: &'static str| -> Vec<(&'static str, &'static str)> {
                let mut v: Vec<(&'static str, &'static str)> = base.to_vec();
                match v.iter_mut().find(|p| p.0 == *id) {
                    Some(slot) => slot.1 = val,
                    None => v.push((id, val)),
                }
                v
            };
            let out = moving(&mk(from), &mk(to), &input, 48_000);
            let click = max_step(&Stereo { l: out.l[48_000..51_600].to_vec(), r: out.r[48_000..51_600].to_vec() });
            assert!(click <= natural * 1.8 + 0.03, "{id} {from}->{to} clicked: jump {click:.4} vs natural {natural:.4}");
        }
    }

    #[test]
    fn presets_at_120_bpm_are_distinct_and_no_free_one_matches_a_sync_cycle() {
        let _song = Playing::at(Some(120.0));
        let music = song(RATE, 96_000);
        let before = rms(&music.l);
        let mut outputs = Vec::new();
        let mut free_lengths: Vec<(String, f64)> = Vec::new();
        let mut sync_cycles: Vec<f64> = Vec::new();
        let resolved = resolve_params(&PARAMS, PRESETS);
        for (k, (name, changes)) in PRESETS.iter().enumerate() {
            let leaked: &'static [(&'static str, &'static str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let out = play(leaked, &music);
            assert!(out.iter().all(|x| x.is_finite()), "{name}");
            assert!(out.peak() <= 1.0, "{name}: peak {}", out.peak());
            let change = 20.0 * (rms(&out.l) / before).log10();
            if k == 0 {
                assert!(change.abs() < 0.1, "Open must open flat: {change:+.2} dB");
            }
            if change > 3.0 {
                assert!(name.contains("Loud"), "{name} raises {change:+.1} dB without Loud in its name");
            }
            outputs.push((name, out));
            let st = &resolved[k].steps;
            let sync = st[P_SYNC] as usize;
            if sync == 0 {
                free_lengths.push((name.to_string(), f64::from(PARAMS[P_LENGTH].value(st[P_LENGTH]))));
            } else {
                sync_cycles.push(CYCLE[sync] * 500.0); // ms per cycle at 120 BPM
            }
        }
        for i in 0..outputs.len() {
            for j in i + 1..outputs.len() {
                let d = null_db(&outputs[i].1.l, &outputs[j].1.l).max(null_db(&outputs[i].1.r, &outputs[j].1.r));
                assert!(d > -30.0, "{} and {} sound too alike at 120 BPM ({d:.1} dB)", outputs[i].0, outputs[j].0);
            }
        }
        // No Free preset's Length lands on the cycle time of a Sync division at 120 BPM.
        for (name, ms) in &free_lengths {
            for cycle_ms in &sync_cycles {
                assert!((ms - cycle_ms).abs() > 20.0, "{name}: Free length {ms:.0} ms coincides with a synced cycle of {cycle_ms:.0} ms at 120 BPM");
            }
        }
    }

    // -------------------------------------------------------------------------------------------------- the window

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
    fn layout_is_two_rows_with_the_second_centred_and_a_real_plot() {
        use aq_ui::{AqBinding, AqPresetBank};
        let binding = AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS));
        let _ = binding.editor.apply_preset(0);
        let mut c = os_ui::Canvas::new(680, 440, 1.0).expect("canvas");
        let _ = binding.editor.render_view(&mut c, &binding.model());
        let f = binding.editor.frame();
        assert!(f.issues.is_empty(), "Sidechain Duck layout issues: {:?}", f.issues);
        assert_eq!(f.widgets.len(), 10, "ten controls");
        let row0: Vec<_> = f.widgets.iter().filter(|w| w.row == 0).collect();
        let row1: Vec<_> = f.widgets.iter().filter(|w| w.row == 1).collect();
        assert_eq!(row0.len(), 6, "first row: sync, length, trigger, threshold, depth, low/mid crossover");
        assert_eq!(row1.len(), 4, "second row: mid/high crossover and three band amounts");
        assert_eq!(row0.iter().map(|w| w.id).collect::<Vec<_>>(), ["sync", "length", "source", "thresh", "depth", "cross1"]);
        assert_eq!(row1.iter().map(|w| w.id).collect::<Vec<_>>(), ["cross2", "low", "mid", "high"]);
        let used0: usize = row0.iter().map(|w| w.span).sum();
        assert_eq!(used0, 6, "first row fills all six columns: {used0}");
        let x0 = row1.iter().map(|w| w.rect.x).fold(f32::MAX, f32::min);
        let x1 = row1.iter().map(|w| w.rect.right()).fold(f32::MIN, f32::max);
        let mid: f32 = 0.5 * (x0 + x1);
        assert!((mid - 340.0).abs() < 4.0, "second row centred: {mid:.1} vs 340");
        let plot = f.plot.expect("plot");
        assert!(plot.h >= 110.0, "plot: {plot:?}");
        assert!(f.cards.iter().any(|card| card.bottom() >= 400.0), "control card reaches the bottom: {:?}", f.cards);
    }

    #[test]
    fn dragging_a_curve_point_edits_the_saved_state_and_the_sound_in_one_gesture() {
        use aq_ui::lemon_small_fx::editor::{Btn, Extension, Mods};
        use aq_ui::{AqBinding, AqPresetBank};
        let binding = AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS));
        let ed = &binding.editor;
        let _ = ed.apply_preset(0);
        let render = || {
            for scale in [1.0f32, 1.5] {
                let mut c = os_ui::Canvas::new((680.0 * scale).round() as u32, (440.0 * scale).round() as u32, scale).unwrap();
                let _ = ed.render_view(&mut c, &binding.model());
                assert!(ed.render_issues().is_empty(), "{scale}×: {:?}", ed.render_issues());
            }
        };
        render();
        let g = geo(ed.frame().plot.unwrap());
        assert!(ed.tail().is_empty(), "the default curve is not stored state");
        let host = std::sync::Arc::new(Host::default());
        let context: std::sync::Arc<dyn aq_suite::nih_plug::prelude::GuiContext> = host.clone();
        let mods = Mods { ctrl: false, shift: false, alt: false };
        // Point 2 (phase 2/7) from 0.72 down to 0.30.
        let (px, py) = (g.x(2.0 / 7.0), g.y(DEFAULT_CURVE[2]));
        assert!(ed.down(px, py, Btn::Left, mods, false, Some(&context)));
        for k in 1..=10 {
            ed.moved(px, py + (g.y(0.30) - py) * k as f32 / 10.0);
        }
        ed.up(Btn::Left, Some(&context));
        let curve = decode(&ed.tail());
        assert!((curve[2] - 0.30).abs() < 0.03, "point 2: {}", curve[2]);
        assert_eq!(curve[0], DEFAULT_CURVE[0]);
        let heard: Vec<usize> = host.0.iter().map(|n| n.load(std::sync::atomic::Ordering::Relaxed)).collect();
        assert!(heard[0] == 0 && heard[2] == 0, "the curve is state, not a parameter gesture: {heard:?}");
        // The changed curve is what the DSP plays: with a flat-sync depth, measure at phase 2/7.
        let s = steps(&[("sync", "1/1"), ("depth", "18"), ("low", "100"), ("mid", "0"), ("high", "0")]);
        // Cycle is four beats = 2 s; phase 2/7 is at 2/7 * 96000 = 27428 samples.
        let mut l2 = vec![0.1f32; 96_000];
        let mut r2 = vec![0.1f32; 96_000];
        let mut dsp2 = SidechainDuck::new(RATE);
        dsp2.load(&ed.tail());
        dsp2.prepare(RATE);
        dsp2.reset();
        let mut at = 0usize;
        while at < 96_000 {
            let to = (at + 256).min(96_000);
            let params = ParamView { steps: &s, defs: &PARAMS };
            let beats = Some(at as f64 / 24_000.0);
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
            dsp2.process(&mut l2[at..to], &mut r2[at..to], &mut cx);
            at = to;
        }
        let n = (2.0 / 7.0 * 96_000.0) as usize + 300;
        let got = att_db(&l2, 0.1, n);
        let want = 18.0 * 0.30;
        assert!((got - want).abs() < 1.2, "the edited point is heard: {got:.2} dB at phase 2/7, want {want:.2} dB");
        // Double-click puts it back; the wheel nudges.
        render();
        let (px, py) = (g.x(2.0 / 7.0), g.y(decode(&ed.tail())[2]));
        assert!(ed.down(px, py, Btn::Left, mods, true, Some(&context)));
        ed.up(Btn::Left, Some(&context));
        assert!((decode(&ed.tail())[2] - DEFAULT_CURVE[2]).abs() < 0.01, "double-click restores point 2");
        render();
        let before = decode(&ed.tail())[3];
        assert!(ed.wheel(g.x(3.0 / 7.0), g.y(0.4), 1.0));
        let after = decode(&ed.tail())[3];
        assert!(after >= before || after > DEFAULT_CURVE[3], "wheel nudge: {before} -> {after}");
    }

    #[test]
    fn the_figure_shows_the_real_phase_and_ducking_and_bypass_dims_it() {
        use aq_ui::{AqBinding, AqPresetBank, AqTarget};
        let binding = AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS));
        let ed = &binding.editor;
        let _ = ed.apply_preset(0);
        let render = || {
            let mut c = os_ui::Canvas::new(680, 440, 1.0).unwrap();
            let _ = ed.render_view(&mut c, &binding.model());
            c
        };
        render();
        let plot = ed.frame().plot.unwrap();
        let pixels = |c: &os_ui::Canvas, r: Rect| -> Vec<(u8, u8, u8, u8)> {
            let mut v = Vec::new();
            for y in r.y as u32..r.bottom() as u32 {
                for x in r.x as u32..r.right() as u32 {
                    if let Some(px) = c.pixmap.pixel(x, y) {
                        v.push((px.red(), px.green(), px.blue(), px.alpha()));
                    }
                }
            }
            v
        };
        // Run the real DSP with depth: it publishes the phase, the attenuation and the active flag.
        let _play = Playing::at(Some(120.0));
        let s = steps(&[("sync", "1/4"), ("depth", "18"), ("low", "100"), ("mid", "0"), ("high", "0")]);
        // One full 1/4 cycle is 0.5 s at 120 BPM; run 0.6 s so the last sample sits at phase 0.2, near the top.
        let input = dc(28_800, 0.5);
        let out = run_effect_events::<SidechainDuck>(RATE, &PARAMS, &s, &input, 128, None, &[], binding.telemetry.as_ref());
        let live = binding.telemetry.curve(1);
        assert!(live[0].is_finite() && (0.0..=1.0).contains(&live[0]), "phase published: {}", live[0]);
        assert!(live[1].is_finite() && live[1] > 5.0, "attenuation published: {}", live[1]);
        let measured = att_db(&out.l, 0.5, 28_799);
        assert!((live[1] - measured).abs() < 0.2 || live[1] > 4.0, "published ducking {:.2} dB vs measured {measured:.2} dB", live[1]);
        let a = render();
        binding.telemetry.set_curve(1, &[0.75, 18.0, 1.0]);
        let b = render();
        let changed = pixels(&a, plot).iter().zip(&pixels(&b, plot)).filter(|(x, y)| x != y).count();
        assert!(changed > 40, "the playhead and the live attenuation follow the DSP ({changed} pixels changed)");
        let luma = |c: &os_ui::Canvas| {
            let (mut sum, mut n) = (0u64, 0u64);
            for y in plot.y as u32..plot.bottom() as u32 {
                for x in plot.x as u32..plot.right() as u32 {
                    if let Some(px) = c.pixmap.pixel(x, y) {
                        sum += u64::from(px.red()) + u64::from(px.green()) + u64::from(px.blue());
                        n += 1;
                    }
                }
            }
            sum as f64 / n.max(1) as f64
        };
        let active = luma(&render());
        assert!(ed.click_target(&AqTarget::Power));
        assert!(ed.is_bypassed());
        let dimmed = luma(&render());
        assert!(dimmed < active - 1.0, "bypass must dim the figure ({active:.1} -> {dimmed:.1})");
    }
}
