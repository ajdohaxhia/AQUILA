// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Envelope Shaper: a three-band transient designer for the lows, the mids and the highs, with look-ahead and an
//! output peak limiter. Attack shapes the first milliseconds of every new sound (boost or cut); Sustain shapes what
//! holds after it. Each band has its own two controls and its own detector, so a kick can be tightened while the hats
//! stay soft.
//!
//! Sources: U. Zölzer (ed.), "DAFX: Digital Audio Effects", Wiley, 2nd edition, 2011 (envelope followers, transient
//! and sustain processing); S. H. Linkwitz and R. Riley, "Active crossover networks for noncoincident drivers", JAES
//! 24(1), 1976 (fourth-order phase-aligned crossovers); A. Simper, "Solving the continuous SVF equations using
//! trapezoidal integration", Cytomic, 2011 (the state-variable filters the split is built on); D. Giannoulis,
//! M. Massberg and J. D. Reiss, "Digital dynamic range compressor design: a tutorial and analysis", JAES 60(6), 2012
//! (look-ahead and the peak-limiter ceiling). The transient weight compares a 2 ms power average with a 60 ms one:
//! while the short average runs well ahead of the long one the sound is an attack; once they agree it is sustain.
//! The look-ahead delays the audio by the rounded milliseconds of Look Ahead while the detector hears it at once;
//! `latency_of` declares exactly that delay. The output limiter is a C1 soft ceiling: transparent up to 85 % of its
//! setting, then an asymptotic approach that never reaches it, so nothing goes over 0 dBFS.
//!
//! The picture is the three bands over the real spectrum of the output: each band has two handles, A (Attack) and
//! S (Sustain), that set how many dB its transient and its body are lifted or cut; the two crossover lines move the
//! bands. A live bar in every band shows the gain the DSP is applying at that moment.

use aq_dsp::filter::{Svf, SvfParams};
use aq_dsp::math::{flush, soft_limit};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx, readout};
use aq_suite::graph::{Analyzer, place_hz};
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::{TEXT, TEXT_AXIS, TEXT_SECONDARY};
use aq_ui::control::{decibels, hertz, names, Scale};
use aq_ui::lemon_small_fx::view::{Hit, Target};
use aq_ui::power;
use aq_ui::{AqAct, AqCard, AqLayout, AqMouse, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Font, Rect};

const P_LA: usize = 1;
const P_LS: usize = 2;
const P_MA: usize = 3;
const P_MS: usize = 4;
const P_HA: usize = 5;
const P_HS: usize = 6;
const P_C1: usize = 7;
const P_C2: usize = 8;
const P_LOOK: usize = 9;
const P_CEIL: usize = 10;

const BANDS: usize = 3;
const LOOK_MS: [f32; 4] = [0.0, 1.0, 2.0, 5.0];
const FLAT: f32 = std::f32::consts::FRAC_1_SQRT_2;
/// Where the envelope is read and the gains thought over this often; between, the gains and settings glide.
const STRIDE: usize = 16;
const GLIDE_MS: f64 = 15.0;
/// Fast (attack) and slow (body) power averages of the transient weight.
const FAST_S: f32 = 0.002;
const SLOW_S: f32 = 0.060;
/// The attack weight rises when the fast average is more than 1.3 times the slow one.
const ATTACK_ON: f32 = 1.30;
const ATTACK_SPAN: f32 = 0.60;
/// Gain-weight smoothing: fast enough for a transient, slow enough not to step.
const WEIGHT_MS: f32 = 0.30;
/// How long a change of Look Ahead crossfades from the old delay to the new one.
const FADE_S: f32 = 0.006;

pub const PARAMS: [Param; 11] = [
    power("bypass"),
    decibels("low_a", "Low Attack", -12, 12, 0),
    decibels("low_s", "Low Sustain", -12, 12, 0),
    decibels("mid_a", "Mid Attack", -12, 12, 0),
    decibels("mid_s", "Mid Sustain", -12, 12, 0),
    decibels("high_a", "High Attack", -12, 12, 0),
    decibels("high_s", "High Sustain", -12, 12, 0),
    hertz("cross1", "Low / Mid", 40.0, 600.0, 293), // 150 Hz
    hertz("cross2", "Mid / High", 600.0, 8_000.0, 331), // 2.5 kHz
    names("look", "Look Ahead", &["Off", "1 ms", "2 ms", "5 ms"], 0),
    decibels("ceil", "Ceiling", -12, 0, -1), // -0.5 dBFS
];

const CARDS: &[AqCard] = &[AqCard::new("", &["low_a", "low_s", "mid_a", "mid_s", "high_a", "high_s", "cross1", "cross2", "look", "ceil"]).columns(6)];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::EqCurve)
    .with_title("ATTACK AND BODY")
    .with_columns(6)
    .with_cards(CARDS)
    .with_readouts(&[Readout::Gr, Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Envelope Shaper",
    short: "Envelope Shaper",
    about: "Three-band transient designer with attack and sustain per band, look-ahead and a peak limiter",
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
    diagnostics: &[],
}

pub const PRESETS: PresetTable = &[
    ("Flat", &[]),
    ("Punchy Drums", &[("low_a", "3"), ("low_s", "-2"), ("mid_a", "6"), ("mid_s", "-3"), ("high_a", "7"), ("high_s", "-2"), ("look", "2 ms")]),
    ("Tight Kick", &[("low_a", "6"), ("low_s", "-4"), ("mid_a", "-2"), ("mid_s", "-2"), ("cross1", "90 Hz"), ("look", "5 ms")]),
    ("Snappy Snare", &[("mid_a", "5"), ("mid_s", "-2"), ("high_a", "8"), ("high_s", "-4"), ("cross1", "180 Hz"), ("cross2", "3.5 kHz"), ("look", "1 ms")]),
    ("Soft Attack", &[("low_a", "-5"), ("low_s", "2"), ("mid_a", "-4"), ("mid_s", "3"), ("high_a", "-3"), ("high_s", "1")]),
    ("Round Body", &[("low_a", "1"), ("low_s", "2"), ("mid_a", "1"), ("mid_s", "3"), ("high_s", "1"), ("cross1", "120 Hz"), ("cross2", "3 kHz")]),
    ("Room Tails Up", &[("low_a", "-4"), ("low_s", "3"), ("mid_a", "-3"), ("mid_s", "3"), ("high_a", "-3"), ("high_s", "3"), ("look", "2 ms")]),
    ("Plucked Strings", &[("low_a", "5"), ("low_s", "-3"), ("mid_a", "4"), ("mid_s", "-3"), ("high_a", "5"), ("high_s", "-3"), ("look", "1 ms")]),
    ("Bass Snap", &[("low_a", "8"), ("low_s", "-4"), ("mid_a", "2"), ("high_s", "-2"), ("cross1", "110 Hz"), ("cross2", "2.2 kHz"), ("look", "5 ms")]),
    ("Low Thump", &[("low_a", "4"), ("low_s", "5"), ("mid_s", "1"), ("cross1", "130 Hz")]),
    ("Air Attack", &[("mid_a", "2"), ("mid_s", "1"), ("high_a", "7"), ("high_s", "-2"), ("cross2", "4 kHz"), ("look", "1 ms")]),
    ("Gentle Polish", &[("low_a", "2"), ("low_s", "1"), ("mid_a", "2"), ("mid_s", "-1"), ("high_a", "2"), ("high_s", "-1"), ("look", "2 ms")]),
    ("Tighten Bus", &[("low_a", "3"), ("low_s", "-2"), ("mid_a", "3"), ("mid_s", "-3"), ("high_a", "3"), ("high_s", "-3"), ("look", "2 ms")]),
    ("Loud Attack", &[("low_a", "9"), ("low_s", "1"), ("mid_a", "9"), ("mid_s", "1"), ("high_a", "9"), ("high_s", "1"), ("look", "2 ms")]),
    ("Hard Transients", &[("low_a", "10"), ("low_s", "-5"), ("mid_a", "10"), ("mid_s", "-5"), ("high_a", "10"), ("high_s", "-5"), ("look", "5 ms")]),
    ("Soft Landing", &[("low_a", "-8"), ("low_s", "3"), ("mid_a", "-7"), ("mid_s", "3"), ("high_a", "-6"), ("high_s", "2"), ("look", "1 ms")]),
    ("Drum Room Shape", &[("low_a", "-2"), ("low_s", "3"), ("mid_a", "4"), ("mid_s", "2"), ("high_a", "5"), ("high_s", "3"), ("cross1", "160 Hz"), ("cross2", "3 kHz")]),
];

// ------------------------------------------------------------------------------------------------------- the sound

/// One channel cut into three bands by two fourth-order Linkwitz–Riley crossovers.
#[derive(Clone, Copy, Default)]
struct Split {
    cuts: [[Svf; 3]; BANDS - 1],
    turns: [Svf; BANDS - 1],
}

impl Split {
    #[inline]
    fn apart(&mut self, x: f32, at: &[SvfParams; BANDS - 1]) -> [f32; BANDS] {
        let mut bands = [0.0; BANDS];
        let mut rest = x;
        for k in 0..BANDS - 1 {
            let [one, low, high] = &mut self.cuts[k];
            let a = one.process_with(rest, &at[k]);
            bands[k] = low.process_with(a.low, &at[k]).low;
            rest = high.process_with(a.high, &at[k]).high;
        }
        bands[BANDS - 1] = rest;
        bands
    }

    /// The sum; what is below a crossover turns its phase as what is above it did.
    #[inline]
    fn together(&mut self, bands: &[f32; BANDS], at: &[SvfParams; BANDS - 1]) -> f32 {
        let mut sum = bands[0];
        for k in 1..BANDS {
            if k < BANDS - 1 {
                sum = self.turns[k].process_with(sum, &at[k]).allpass;
            }
            sum += bands[k];
        }
        sum
    }
}

fn wait(rate: f32, p: &ParamView<'_>) -> usize {
    (LOOK_MS[p.i(P_LOOK).clamp(0, 3) as usize] * 0.001 * rate).round() as usize
}

pub struct EnvelopeShaper {
    rate: f32,
    sound: [Split; 2],
    at: [SvfParams; BANDS - 1],
    hz: [f32; BANDS - 1],
    /// Per band: short and long power averages, smoothed attack weight and knob values (dB).
    fast: [f32; BANDS],
    slow: [f32; BANDS],
    weight: [f32; BANDS],
    att: [f32; BANDS],
    sus: [f32; BANDS],
    /// Delay lines for the band-split sound, one ring per channel.
    line_l: Vec<[f32; BANDS]>,
    line_r: Vec<[f32; BANDS]>,
    now: usize,
    wait_a: usize,
    wait_b: usize,
    fade: f32,
    ceiling: f32,
    ceiling_db: f32,
    fresh: bool,
    since: usize,
    analyzer: Analyzer,
}

impl EnvelopeShaper {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f64) / (GLIDE_MS * 0.001 * f64::from(self.rate))).exp() as f32 };
        let to = |now: &mut f32, want: f32| *now += (want - *now) * glide;
        for b in 0..BANDS {
            to(&mut self.att[b], p.f(P_LA + 2 * b).clamp(-12.0, 12.0));
            to(&mut self.sus[b], p.f(P_LS + 2 * b).clamp(-12.0, 12.0));
        }
        // Crossovers stay in order whatever the knobs say.
        let want1 = p.f(P_C1).clamp(40.0, 600.0);
        let want2 = p.f(P_C2).clamp(want1 * 1.15, 8_000.0).min(0.4 * self.rate);
        let want = [want1.min(want2 / 1.15), want2];
        for k in 0..BANDS - 1 {
            if (self.hz[k] / want[k] - 1.0).abs() > 1e-4 || self.fresh {
                self.hz[k] *= (want[k] / self.hz[k]).powf(glide);
                self.at[k] = SvfParams::new(self.rate, self.hz[k], FLAT);
            }
        }
        to(&mut self.ceiling_db, p.f(P_CEIL).clamp(-12.0, 0.0));
        self.fresh = false;
    }
}

impl AqEffect for EnvelopeShaper {
    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1.0 { rate } else { 48_000.0 };
        let most = (LOOK_MS[3] * 0.001 * rate).ceil() as usize + 4;
        let len = most.next_power_of_two();
        EnvelopeShaper {
            rate,
            sound: Default::default(),
            at: std::array::from_fn(|_| SvfParams::new(rate, 500.0, FLAT)),
            hz: [150.0, 2_500.0],
            fast: [0.0; BANDS],
            slow: [0.0; BANDS],
            weight: [0.0; BANDS],
            att: [0.0; BANDS],
            sus: [0.0; BANDS],
            line_l: vec![[0.0; BANDS]; len],
            line_r: vec![[0.0; BANDS]; len],
            now: 0,
            wait_a: 0,
            wait_b: 0,
            fade: 1.0,
            ceiling_db: -0.5,
            ceiling: 10f32.powf(-0.5 / 20.0),
            fresh: true,
            since: 0,
            analyzer: Analyzer::new(rate),
        }
    }

    fn reset(&mut self) {
        self.sound = Default::default();
        self.at = std::array::from_fn(|_| SvfParams::new(self.rate, 500.0, FLAT));
        self.hz = [150.0, 2_500.0];
        (self.fast, self.slow, self.weight, self.att, self.sus) = ([0.0; BANDS], [0.0; BANDS], [0.0; BANDS], [0.0; BANDS], [0.0; BANDS]);
        for slot in &mut self.line_l {
            *slot = [0.0; BANDS];
        }
        for slot in &mut self.line_r {
            *slot = [0.0; BANDS];
        }
        self.now = 0;
        (self.wait_a, self.wait_b, self.fade) = (0, 0, 1.0);
        (self.ceiling_db, self.ceiling) = (-0.5, 10f32.powf(-0.5 / 20.0));
        (self.fresh, self.since) = (true, 0);
        self.analyzer.clear();
    }

    fn latency(&self) -> u32 {
        0
    }

    fn latency_of(&self, params: ParamView<'_>) -> u32 {
        wait(self.rate, &params) as u32
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        let mask = self.line_l.len() - 1;
        let target_wait = wait(self.rate, &p);
        if self.fresh {
            self.wait_a = target_wait;
            self.wait_b = target_wait;
            self.fade = 1.0;
        } else if target_wait != self.wait_b {
            self.wait_b = target_wait;
            self.fade = 0.0;
        }
        let kf = 1.0 - (-1.0 / (FAST_S * self.rate)).exp();
        let ks = 1.0 - (-1.0 / (SLOW_S * self.rate)).exp();
        let kw = 1.0 - (-1.0 / (WEIGHT_MS * 0.001 * self.rate)).exp();
        let fade_step = 1.0 / (FADE_S * self.rate).max(1.0);
        let mut shown = [0.0f32; BANDS];
        let mut most = 0.0f32;
        for i in 0..n {
            if self.since % STRIDE == 0 {
                self.follow(&p);
            }
            self.since = self.since.wrapping_add(1);
            let xl = if left[i].is_finite() { left[i] } else { 0.0 };
            let xr = if right[i].is_finite() { right[i] } else { 0.0 };
            // The detector hears the input at once; the audio waits in the lines by Look Ahead.
            let bl = self.sound[0].apart(xl, &self.at);
            let br = self.sound[1].apart(xr, &self.at);
            self.now = (self.now + 1) & mask;
            self.line_l[self.now] = bl;
            self.line_r[self.now] = br;
            // Look-Ahead crossfade: old delay → new delay over a few milliseconds.
            if self.fade < 1.0 {
                self.fade = (self.fade + fade_step).min(1.0);
                if self.fade >= 1.0 {
                    self.wait_a = self.wait_b;
                }
            }
            let old = self.now.wrapping_sub(self.wait_a) & mask;
            let new = self.now.wrapping_sub(self.wait_b) & mask;
            let mut out_l = [0.0f32; BANDS];
            let mut out_r = [0.0f32; BANDS];
            for b in 0..BANDS {
                // Transient weight from the fast and slow power averages of the band.
                let power = 0.5 * (bl[b] * bl[b] + br[b] * br[b]);
                self.fast[b] += (power - self.fast[b]) * kf;
                self.slow[b] += (power - self.slow[b]) * ks;
                let ratio = if self.slow[b] > 1e-18 { (self.fast[b] / self.slow[b]).sqrt() } else { 0.0 };
                let raw = ((ratio - ATTACK_ON) / ATTACK_SPAN).clamp(0.0, 1.0);
                self.weight[b] += (raw - self.weight[b]) * kw;
                let w = self.weight[b];
                let db = self.att[b] * w + self.sus[b] * (1.0 - w);
                let gain = (db * std::f32::consts::LN_10 / 20.0).exp();
                shown[b] = db;
                most = most.max(if db < 0.0 { -db } else { 0.0 });
                let (l_old, r_old) = (self.line_l[old][b], self.line_r[old][b]);
                let (del_l, del_r) = if self.fade >= 1.0 {
                    (l_old, r_old)
                } else {
                    let t = self.fade;
                    (l_old + (self.line_l[new][b] - l_old) * t, r_old + (self.line_r[new][b] - r_old) * t)
                };
                out_l[b] = del_l * gain;
                out_r[b] = del_r * gain;
            }
            let yl = self.sound[0].together(&out_l, &self.at);
            let yr = self.sound[1].together(&out_r, &self.at);
            // Peak limiter: transparent below 85 % of the ceiling, asymptotic to it above.
            let top = 10f32.powf(self.ceiling_db / 20.0).min(0.999);
            let knee = top * 0.85;
            left[i] = flush(soft_limit(yl, knee, top));
            right[i] = flush(soft_limit(yr, knee, top));
        }
        self.analyzer.listen(left, right, cx.telemetry);
        cx.telemetry.curve(1, &shown);
        cx.telemetry.reduction(most);
        cx.telemetry.readout(readout::EXTRA_1, shown[0].max(shown[1]).max(shown[2]));
    }
}

// ------------------------------------------------------------------------------------------------------- the window

const LOW: f32 = 20.0;
const HIGH: f32 = 20_000.0;
const RANGE_DB: f32 = 12.0;
const NONE: i32 = 0;
const H_LA: i32 = 1;
const H_LS: i32 = 2;
const H_MA: i32 = 3;
const H_MS: i32 = 4;
const H_HA: i32 = 5;
const H_HS: i32 = 6;
const H_C1: i32 = 7;
const H_C2: i32 = 8;

#[derive(Clone, Copy)]
struct Geo {
    chart: Rect,
    cy: f32,
    amp: f32,
}

fn geo(r: Rect) -> Geo {
    let chart = Rect::new(r.x + 30.0, r.y + 14.0, (r.w - 38.0).max(120.0), (r.h - 34.0).max(50.0));
    Geo { chart, cy: chart.cy(), amp: (chart.h * 0.5 - 5.0).max(8.0) }
}

impl Geo {
    fn x(&self, hz: f32) -> f32 {
        self.chart.x + self.chart.w * (hz.clamp(LOW, HIGH) / LOW).ln() / (HIGH / LOW).ln()
    }
    fn hz(&self, x: f32) -> f32 {
        LOW * (HIGH / LOW).powf(((x - self.chart.x) / self.chart.w).clamp(0.0, 1.0))
    }
    fn y(&self, db: f32) -> f32 {
        self.cy - db.clamp(-RANGE_DB, RANGE_DB) / RANGE_DB * self.amp
    }
    fn db(&self, y: f32) -> f32 {
        ((self.cy - y) / self.amp * RANGE_DB).clamp(-RANGE_DB, RANGE_DB)
    }
}

fn centres(c1: f32, c2: f32) -> [f32; BANDS] {
    [(LOW * c1).sqrt(), (c1 * c2).sqrt(), (c2 * HIGH).sqrt()]
}

/// A handle's place: Attack sits left of the band's centre, Sustain right of it.
fn spot(g: &Geo, c1: f32, c2: f32, band: usize, attack: bool, db: f32) -> (f32, f32) {
    let c = centres(c1, c2)[band];
    (g.x(c) + if attack { -18.0 } else { 18.0 }, g.y(db))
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
    let value = |k: usize| PARAMS[k].value(a.model.plain(PARAMS[k].id).round() as i32);
    let (c1, c2) = (value(P_C1), value(P_C2));
    let att = [value(P_LA), value(P_MA), value(P_HA)];
    let sus = [value(P_LS), value(P_MS), value(P_HS)];
    let mut pick: Vec<(f32, i32, usize)> = Vec::with_capacity(8);
    for b in 0..BANDS {
        let (ax, ay) = spot(&g, c1, c2, b, true, att[b]);
        let (sx, sy) = spot(&g, c1, c2, b, false, sus[b]);
        pick.push(((ax - a.x).hypot(ay - a.y), [H_LA, H_MA, H_HA][b], P_LA + 2 * b));
        pick.push(((sx - a.x).hypot(sy - a.y), [H_LS, H_MS, H_HS][b], P_LS + 2 * b));
    }
    let x1 = g.x(c1);
    let x2 = g.x(c2);
    let in_chart = a.y >= g.chart.y - 8.0 && a.y <= g.chart.bottom() + 8.0;
    pick.push(((x1 - a.x).abs(), H_C1, P_C1));
    pick.push(((x2 - a.x).abs(), H_C2, P_C2));
    pick.sort_by(|p, q| p.0.total_cmp(&q.0));
    let (near, kind, k) = pick[0];
    let is_cross = kind == H_C1 || kind == H_C2;
    let hit = if is_cross { near < 8.0 && in_chart } else { near < 14.0 };
    match a.mouse {
        AqMouse::Press { double } => {
            *a.hand = [NONE; 4];
            if hit {
                if double {
                    a.set.push((PARAMS[k].id, PARAMS[k].start));
                } else {
                    *a.hand = [kind, 0, 0, 0];
                }
            }
        }
        AqMouse::Drag => {
            let held = a.hand[0];
            if held == NONE {
                return;
            }
            let param = match held {
                H_LA => P_LA,
                H_LS => P_LS,
                H_MA => P_MA,
                H_MS => P_MS,
                H_HA => P_HA,
                H_HS => P_HS,
                H_C1 => P_C1,
                _ => P_C2,
            };
            if is_cross {
                let hz = if held == H_C1 { g.hz(a.x).clamp(40.0, 600.0) } else { g.hz(a.x).clamp(600.0, 8_000.0) };
                a.set.push((PARAMS[param].id, step_at(param, hz)));
            } else {
                a.set.push((PARAMS[param].id, step_at(param, g.db(a.y))));
            }
        }
        AqMouse::Wheel(notches) => {
            if hit {
                if is_cross {
                    let hz = if kind == H_C1 { (c1 * 1.04f32.powf(notches)).clamp(40.0, 600.0) } else { (c2 * 1.04f32.powf(notches)).clamp(600.0, 8_000.0) };
                    a.set.push((PARAMS[k].id, step_at(k, hz)));
                } else {
                    let now = value(k);
                    a.set.push((PARAMS[k].id, step_at(k, (now + 0.5 * notches).clamp(-12.0, 12.0))));
                }
            }
        }
        AqMouse::Release | AqMouse::Menu => {}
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
    let r = p.plot;
    let g = geo(r);
    let chart = g.chart;
    let (c1, c2) = (p.value("cross1").clamp(40.0, 600.0), p.value("cross2").max(600.0).min(8_000.0));
    let accent = p.ink(p.accent);
    let second = p.ink(p.secondary);
    let white = Color::rgb(0xffffff);
    let dim = p.dim_factor();
    let att = [p.value("low_a"), p.value("mid_a"), p.value("high_a")];
    let sus = [p.value("low_s"), p.value("mid_s"), p.value("high_s")];
    let cs = centres(c1, c2);
    let xs = [g.x(LOW), g.x(c1), g.x(c2), g.x(HIGH)];
    p.c.fill_rrect(chart, 6.0, Color::rgb(0x0a0c10).with_alpha(160));
    // The three band zones.
    for (b, ink) in [second, accent, second].into_iter().enumerate() {
        let zone = Rect::new(xs[b] + 1.0, chart.y + 1.0, (xs[b + 1] - xs[b] - 2.0).max(0.0), chart.h - 2.0);
        p.c.fill_rect(zone, ink.with_alpha(if p.bypassed { 5 } else { 12 }));
        let name = ["LOW", "MID", "HIGH"][b];
        let w = p.c.text_width(Font::new(10).bold(), name) + 8.0;
        let tag = Rect::new((xs[b] + xs[b + 1]) * 0.5 - w * 0.5, chart.y + 2.0, w, 14.0);
        p.c.text_center(Font::new(10).bold(), tag, if p.bypassed { TEXT_AXIS } else { TEXT_SECONDARY }, name);
    }
    // Frequency and gain guides.
    for hz in [50.0f32, 100.0, 200.0, 500.0, 1_000.0, 2_000.0, 5_000.0, 10_000.0] {
        let x = g.x(hz);
        p.c.line(x, chart.y, x, chart.bottom(), 1.0, white.with_alpha(10));
        if (x - xs[1]).abs() > 18.0 && (x - xs[2]).abs() > 18.0 {
            let label = if hz >= 1_000.0 { format!("{:.0}k", hz / 1_000.0) } else { format!("{hz:.0}") };
            p.c.text_center(Font::new(9), Rect::new(x - 16.0, chart.bottom() + 2.0, 32.0, 12.0), TEXT_AXIS, &label);
        }
    }
    for db in [-12.0f32, -6.0, 0.0, 6.0, 12.0] {
        let y = g.y(db);
        p.c.line(chart.x, y, chart.right(), y, 1.0, white.with_alpha(if db == 0.0 { 42 } else { 12 }));
        let label = if db == 0.0 { "0".to_string() } else if db > 0.0 { format!("+{db:.0}") } else { format!("{db:.0}") };
        p.c.text(Font::new(9), r.x + 4.0, y - 5.0, TEXT_AXIS, &label);
    }
    // The real spectrum of the output behind the handles.
    let heard = p.telemetry.curve(0);
    if heard.iter().any(|v| v.is_finite()) {
        let mut shape: Vec<(f32, f32)> = heard.iter().enumerate().map(|(i, db)| {
            let x = g.x(place_hz(i));
            let y = chart.bottom() - ((db + 72.0) / 72.0).clamp(0.0, 1.0) * chart.h;
            (x, y)
        }).collect();
        shape.truncate(aq_ui::CURVE_LEN);
        p.c.polyline(&shape, 1.0, second.with_alpha(if p.bypassed { 24 } else { 78 }));
        shape.extend([(chart.right(), chart.bottom()), (chart.x, chart.bottom())]);
        p.c.fill_polygon(&shape, second.with_alpha(if p.bypassed { 8 } else { 20 }));
    }
    // Live gain bars per band, from the real DSP.
    let live = p.telemetry.curve(1);
    for b in 0..BANDS {
        let db = live[b];
        if db.is_finite() {
            let x = (xs[b + 1] - 9.0).max(xs[b] + 4.0);
            let y = g.y(db.clamp(-RANGE_DB, RANGE_DB));
            let ink = if db >= 0.0 { accent } else { second };
            p.c.fill_rect(Rect::new(x - 2.0, y.min(g.cy), 4.0, (y - g.cy).abs().max(1.0)), ink.with_alpha(if p.bypassed { 50 } else { 190 }));
            if db <= 0.0 {
                p.c.fill_rect(Rect::new(x - 2.0, g.cy, 4.0, (g.cy - y).max(1.0)), accent.with_alpha(if p.bypassed { 45 } else { 150 }));
            }
            p.c.fill_circle(x, y, 2.6, ink.with_alpha(if p.bypassed { 90 } else { 240 }));
        }
    }
    // The crossover lines and their tags.
    for (k, hz, x) in [(P_C1, c1, xs[1]), (P_C2, c2, xs[2])] {
        let held = p.hand.is_some_and(|h| h[0] == if k == P_C1 { H_C1 } else { H_C2 });
        let hover = p.hand.is_none() && p.mouse.is_some_and(|m| (m.0 - x).abs() < 8.0 && m.1 >= chart.y - 8.0 && m.1 <= chart.bottom() + 8.0);
        let hot = held || hover;
        p.c.line(x, chart.y, x, chart.bottom(), if hot { 2.4 } else { 1.2 }, white.with_alpha(if hot { 210 } else { 95 }));
        let label = if hz >= 1_000.0 { format!("{:.2} kHz", hz / 1_000.0) } else { format!("{hz:.0} Hz") };
        pill(p, &label, x, chart.bottom() - 2.0, if p.bypassed { TEXT_AXIS } else { white.with_alpha(if hot { 240 } else { 170 }) });
        p.params.push(Hit { r: Rect::new(x - 6.0, chart.y, 12.0, chart.h), t: Target::Knob(PARAMS[k].id.to_string()) });
    }
    // Attack (A) and Sustain (S) handles per band.
    let mouse = p.mouse;
    let held = p.hand.unwrap_or([NONE; 4]);
    for b in 0..BANDS {
        for (is_attack, db) in [(true, att[b]), (false, sus[b])] {
            let (x, y) = spot(&g, c1, c2, b, is_attack, db);
            let kind = if is_attack { [H_LA, H_MA, H_HA][b] } else { [H_LS, H_MS, H_HS][b] };
            let label = if is_attack { "A" } else { "S" };
            let param = if is_attack { P_LA + 2 * b } else { P_LS + 2 * b };
            let hot = held[0] == kind && mouse.is_some() || mouse.is_none() && held[0] == kind || p.hand.is_none() && mouse.is_some_and(|m| (m.0 - x).hypot(m.1 - y) < 13.0);
            let ink = if is_attack { accent } else { second };
            if hot {
                p.c.fill_circle(x, y, 12.5, ink.with_alpha(60));
            }
            let fill = if (db).abs() < 0.05 && !hot { Color::rgb(0x2a2f3a) } else { ink };
            p.c.fill_circle(x, y, 8.0, if p.bypassed { fill.with_alpha(100) } else { fill });
            p.c.fill_circle(x, y, 5.2, Color::rgb(0x0b0d11).with_alpha(if p.bypassed { 160 } else { 230 }));
            p.c.text_center(Font::new(9).bold(), Rect::new(x - 8.0, y - 6.0, 16.0, 12.0), if p.bypassed { TEXT_AXIS } else { white }, label);
            if abs_fmt(db) > 0.05 {
                let tag = Rect::new(x - 20.0, y - (if db >= 0.0 { 26.0 } else { -11.0 }), 40.0, 14.0);
                p.c.text_center(Font::new(9), tag, if p.bypassed { TEXT_AXIS } else { ink }, &format!("{db:+.1}"));
            }
            p.params.push(Hit { r: Rect::new(x - 11.0, y - 11.0, 22.0, 22.0), t: Target::Knob(PARAMS[param].id.to_string()) });
        }
        let _ = cs;
    }
    let _ = (TEXT, dim);
}

fn abs_fmt(v: f32) -> f32 {
    v.abs()
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-envelope-shaper";
    const VST3_ID: [u8; 16] = [0xaf, 0x7d, 0xf0, 0x66, 0x64, 0x99, 0x43, 0x49, 0x6c, 0x68, 0x36, 0x0f, 0x4c, 0x1e, 0xf2, 0x68];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::TransientShaper,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Dynamics,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = EnvelopeShaper;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, max_step, null_db, sine, song, rms, Stereo};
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
        run_effect::<EnvelopeShaper>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    /// A tone that begins at `start` and lasts to the end of the buffer.
    fn burst(hz: f64, amp: f32, start: usize, frames: usize) -> Stereo {
        let mut v = vec![0.0f32; frames];
        for (i, x) in v[start..].iter_mut().enumerate() {
            *x = amp * (std::f64::consts::TAU * hz * i as f64 / f64::from(RATE)).sin() as f32;
        }
        Stereo::from_mono(v)
    }

    /// The same with a 1 ms raised-cosine fade-in, so the split sees no step.
    fn burst_soft(hz: f64, amp: f32, start: usize, frames: usize) -> Stereo {
        let mut v = vec![0.0f32; frames];
        let ramp = (0.001 * RATE) as usize;
        for (i, x) in v[start..].iter_mut().enumerate() {
            let env = if i < ramp { 0.5 - 0.5 * (std::f32::consts::PI * i as f32 / ramp as f32).cos() } else { 1.0 };
            *x = amp * env * (std::f64::consts::TAU * hz * i as f64 / f64::from(RATE)).sin() as f32;
        }
        Stereo::from_mono(v)
    }

    fn gain_db(settings: &[(&'static str, &'static str)], hz: f64, amp: f32) -> f64 {
        let input = Stereo::from_mono(sine(hz, amp, 72_000, RATE));
        let out = play(settings, &input).l;
        20.0 * (level_at(&out[33_600..], hz, RATE) / f64::from(amp)).max(1e-12).log10()
    }

    #[test]
    fn gate1_envelope_shaper() {
        let profile = FxProfile { tail_s: 0.4, max_peak: 1.0, latency_48k: 0, opens_flat: true, presets: (12, 20), click_limit: 1.5, ..FxProfile::BASE };
        audit_effect::<EnvelopeShaper>("AQ Envelope Shaper", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn flat_keeps_the_sound_and_lets_every_band_through() {
        // With Attack and Sustain at zero the split puts the bands back together flat (the LR4 allpass phase stays).
        for hz in [30.0, 55.0, 150.0, 480.0, 1_000.0, 2_500.0, 6_000.0, 14_000.0] {
            let g = gain_db(&[], hz, 0.05);
            assert!(g.abs() < 0.08, "flat at {hz} Hz: {g:+.3} dB");
        }
        // And the opening preset keeps the loudness of the sound that goes in.
        let song = song(RATE, 48_000);
        let out = play(&[], &song);
        let change = 20.0 * (rms(&out.l) / rms(&song.l)).log10();
        assert!(change.abs() < 0.1, "opens {change:+.2} dB from the sound that goes in");
    }

    #[test]
    fn the_look_ahead_delay_is_exactly_what_it_says() {
        for rate in [44_100.0f32, 48_000.0, 96_000.0, 192_000.0] {
            for (name, ms) in [("Off", 0.0f32), ("1 ms", 1.0), ("2 ms", 2.0), ("5 ms", 5.0)] {
                let s = steps(&[("look", name)]);
                let want = (ms * 0.001 * rate).round() as usize;
                let dsp = EnvelopeShaper::new(rate);
                assert_eq!(dsp.latency(), 0);
                assert_eq!(dsp.latency_of(ParamView { steps: &s, defs: &PARAMS }) as usize, want, "{rate} {name}");
                let mut input = vec![0.0f32; (0.1 * rate) as usize];
                let start = (0.02 * rate) as usize;
                input[start] = 0.5;
                let out = run_effect::<EnvelopeShaper>(rate, &PARAMS, &s, &Stereo::from_mono(input), 128, None).l;
                let top = (0..out.len()).max_by(|a, b| out[*a].abs().total_cmp(&out[*b].abs())).unwrap();
                assert!((top as i64 - (start + want) as i64).abs() <= 2, "{rate} {name}: impulse peaks at {top}, expected {}", start + want);
            }
        }
    }

    #[test]
    fn look_ahead_catches_the_first_milliseconds_of_an_attack() {
        let input = burst(5_000.0, 0.1, 4_800, 12_000);
        let off = play(&[("high_a", "9"), ("look", "Off")], &input);
        let on = play(&[("high_a", "9"), ("look", "5 ms")], &input);
        // The first 0.2 ms after the delayed burst arrives: with look-ahead the gain is already at +9 dB.
        let early = 10usize;
        let rms = |v: &[f32]| (v.iter().map(|x| f64::from(*x) * f64::from(*x)).sum::<f64>() / v.len() as f64).sqrt();
        let r_off = rms(&off.l[4_800..4_800 + early]);
        let r_on = rms(&on.l[4_800 + 240..4_800 + 240 + early]);
        assert!(r_on > r_off * 1.5, "look-ahead must catch the very first peak: {r_on:.3} vs {r_off:.3}");
        assert!(r_on > 0.11, "with look-ahead the first milliseconds already carry the boost: rms {r_on:.3}");
    }

    #[test]
    fn attack_and_sustain_move_each_band_by_the_db_it_says() {
        for (band, hz) in [(0usize, 80.0f64), (1, 700.0), (2, 6_000.0)] {
            let (a_id, s_id) = [("low_a", "low_s"), ("mid_a", "mid_s"), ("high_a", "high_s")][band];
            for (att, sus) in [("9", "-6"), ("-8", "5")] {
                // The two other bands are turned right down so only the band under test is heard.
                let mut settings: Vec<(&'static str, &'static str)> = vec![(a_id, att), (s_id, sus), ("cross1", "200 Hz"), ("look", "5 ms")];
                for other in 0..3 {
                    if other != band {
                        settings.push(([("low_a", "low_s"), ("mid_a", "mid_s"), ("high_a", "high_s")][other].0, "-12"));
                        settings.push(([("low_a", "low_s"), ("mid_a", "mid_s"), ("high_a", "high_s")][other].1, "-12"));
                    }
                }
                let input = burst_soft(hz, 0.06, 4_800, 26_400);
                let out = play(&settings, &input).l;
                let delayed = 4_800 + 240;
                let att_db: f32 = att.parse().unwrap();
                let sus_db: f32 = sus.parse().unwrap();
                // Attack: the peak in the first 5 ms after the delayed burst arrives (the weight has risen by then).
                let onset = out[delayed..delayed + 240].iter().fold(0.0f32, |m, v| m.max(v.abs()));
                let want = 0.06 * 10f32.powf(att_db / 20.0);
                let got = 20.0 * (onset / want).log10();
                assert!(got.abs() < 1.2, "band {band} ({hz} Hz), attack {att}: onset {got:+.2} dB from target");
                // Sustain: the steady level near the end of the burst.
                let (a0, a1) = (4_800 + (0.28 * RATE) as usize, 4_800 + (0.44 * RATE) as usize);
                let steady = 20.0 * (level_at(&out[a0..a1], hz, RATE) / 0.06).max(1e-12).log10();
                assert!((steady - f64::from(sus_db)).abs() < 0.6, "band {band} ({hz} Hz), sustain {sus}: {steady:+.2} dB");
            }
        }
    }

    #[test]
    fn crossovers_split_the_bands_where_they_say() {
        // With only the low band lifted by 12 dB, the gain at the crossover is that of the LR4 half-and-half sum.
        let half = 20.0 * (0.5f64 * 10f64.powf(12.0 / 20.0) + 0.5).log10(); // +7.96 dB
        for (c1, at_cross, at_lt, at_gt) in [("150 Hz", 150.0f64, 60.0, 3_000.0), ("300 Hz", 300.0, 100.0, 5_000.0)] {
            let s: Vec<(&'static str, &'static str)> = vec![("low_s", "12"), ("cross1", c1), ("look", "5 ms")];
            let g = |hz: f64| gain_db(&s, hz, 0.05);
            assert!((g(at_cross) - half).abs() < 1.0, "cross1 {c1}: at crossover {:.2} dB, want {half:.2}", g(at_cross));
            assert!((g(at_gt) - 0.0).abs() < 0.6, "cross1 {c1}: above {:.2} dB", g(at_gt));
            assert!(g(at_lt) > 8.0, "cross1 {c1}: below {:.2} dB", g(at_lt));
        }
        // With only the high band lifted, the second crossover is where it says.
        for (c2, at_cross, at_gt, at_lt) in [("2.5 kHz", 2_500.0f64, 10_000.0, 500.0), ("4 kHz", 4_000.0, 12_000.0, 700.0)] {
            let s: Vec<(&'static str, &'static str)> = vec![("high_s", "12"), ("cross2", c2), ("look", "5 ms")];
            let g = |hz: f64| gain_db(&s, hz, 0.05);
            assert!((g(at_cross) - half).abs() < 1.0, "cross2 {c2}: at crossover {:.2} dB, want {half:.2}", g(at_cross));
            assert!((g(at_gt) - 12.0).abs() < 0.8, "cross2 {c2}: above {:.2} dB", g(at_gt));
            assert!((g(at_lt) - 0.0).abs() < 0.6, "cross2 {c2}: below {:.2} dB", g(at_lt));
        }
    }

    #[test]
    fn the_limiter_ceiling_is_what_it_says_and_quiet_sounds_are_untouched() {
        for (ceil, db) in [("-12", -12.0f32), ("-6", -6.0), ("-1", -1.0), ("0", 0.0)] {
            let settings: Vec<(&'static str, &'static str)> = vec![("low_a", "12"), ("low_s", "8"), ("look", "5 ms"), ("ceil", ceil)];
            let input = burst(80.0, 0.4, 2_400, 24_000);
            let out = play(&settings, &input);
            let top = out.peak();
            let want = 10f32.powf(db / 20.0).min(0.999);
            assert!(top <= want + 1e-5, "ceiling {ceil}: peak {top:.4} over {want:.4}");
            assert!(top >= want * 0.86, "ceiling {ceil}: peak {top:.4} too far below {want:.4}");
            assert!(out.iter().all(|v| v.is_finite()));
        }
        // A quiet tone under the knee is only shaped by its band gains.
        let s: Vec<(&'static str, &'static str)> = vec![("low_s", "6"), ("ceil", "-6"), ("look", "5 ms")];
        let out = play(&s, &burst(80.0, 0.05, 2_400, 72_000)).l;
        let steady = 20.0 * (level_at(&out[52_800..], 80.0, RATE) / 0.05).log10();
        assert!((steady - 6.0).abs() < 0.6, "quiet tone under the ceiling: {steady:+.2} dB");
    }

    #[test]
    fn silence_stays_silent_and_nothing_hangs_after_the_sound() {
        let quiet = play(&[("low_a", "12"), ("high_s", "-12"), ("look", "5 ms")], &Stereo::silence(48_000));
        assert_eq!(quiet.peak(), 0.0);
        // Long silence of sixty seconds never grows.
        let long = play(&[("mid_a", "12"), ("mid_s", "12")], &Stereo::silence(60 * 48_000));
        assert_eq!(long.peak(), 0.0);
        let mut input = burst(200.0, 0.3, 2_400, 24_000);
        for v in &mut input.l[6_300..] {
            *v = 0.0;
        }
        input.r = input.l.clone();
        let out = play(&[("low_a", "12"), ("low_s", "12"), ("look", "5 ms")], &input);
        let late = out.l[4_800 + 240 + (0.35 * RATE) as usize..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(late < 3e-4, "after the burst nothing hangs on: {late}");
    }

    /// Move from one setting to another halfway through a smooth sound.
    fn moving(from: &[(&'static str, &'static str)], to: &[(&'static str, &'static str)], input: &Stereo, at: usize) -> Stereo {
        let (a, b) = (steps(from), steps(to));
        let mut dsp = EnvelopeShaper::new(RATE);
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
        let frames = 72_000;
        let input = Stereo::from_mono((0..frames).map(|i| {
            let t = i as f32 / RATE;
            0.42 * (std::f32::consts::TAU * 110.0 * t).sin() + 0.18 * (std::f32::consts::TAU * 330.0 * t + 0.7).sin() + 0.08 * (std::f32::consts::TAU * 997.0 * t + 1.3).sin()
        }).collect());
        let steady = play(&[], &input);
        let natural = max_step(&Stereo { l: steady.l[24_000..36_000].to_vec(), r: steady.r[24_000..36_000].to_vec() });
        let moves: &[(&'static str, &'static str, &'static str)] = &[
            ("low_a", "0", "9"), ("low_s", "0", "6"), ("mid_a", "0", "-8"), ("high_s", "0", "8"),
            ("cross1", "150 Hz", "400 Hz"), ("cross2", "2.5 kHz", "6 kHz"),
            ("look", "Off", "5 ms"), ("ceil", "-0.5", "-6"), ("high_a", "0", "10"),
        ];
        for (id, from, to) in moves {
            let mk = |val: &'static str| -> Vec<(&'static str, &'static str)> {
                if id == &"look" && val == "5 ms" { return vec![("look", "5 ms")]; }
                vec![(id, val)]
            };
            let out = moving(&mk(from), &mk(to), &input, 36_000);
            let click = max_step(&Stereo { l: out.l[36_000..39_600].to_vec(), r: out.r[36_000..39_600].to_vec() });
            assert!(click <= natural * 1.8 + 0.02, "{id} {from}->{to} clicked: jump {click:.4} vs natural {natural:.4}");
        }
    }

    #[test]
    fn presets_are_musical_and_distinct_on_a_song() {
        let song = song(RATE, 96_000);
        let mut outputs = Vec::new();
        for (k, (name, changes)) in PRESETS.iter().enumerate() {
            let leaked: &'static [(&'static str, &'static str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let out = play(leaked, &song);
            assert!(out.iter().all(|x| x.is_finite()), "{name}");
            assert!(out.peak() <= 1.0, "{name}: peak {}", out.peak());
            if k == 0 {
                let change = 20.0 * (rms(&out.l) / rms(&song.l)).log10();
                assert!(change.abs() < 0.1, "Flat must open flat: {change:+.2} dB");
            }
            outputs.push((name, out));
        }
        for i in 0..outputs.len() {
            for j in i + 1..outputs.len() {
                let d = null_db(&outputs[i].1.l, &outputs[j].1.l).max(null_db(&outputs[i].1.r, &outputs[j].1.r));
                assert!(d > -30.0, "{} and {} sound too alike ({d:.1} dB)", outputs[i].0, outputs[j].0);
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
    fn layout_is_two_full_rows_centred_with_a_real_plot() {
        use aq_ui::{AqBinding, AqPresetBank};
        let binding = AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS));
        let _ = binding.editor.apply_preset(0);
        let mut c = os_ui::Canvas::new(680, 440, 1.0).expect("canvas");
        let _ = binding.editor.render_view(&mut c, &binding.model());
        let f = binding.editor.frame();
        assert!(f.issues.is_empty(), "Envelope Shaper layout issues: {:?}", f.issues);
        assert_eq!(f.widgets.len(), 10, "ten controls: six band knobs and four shared");
        let row0: Vec<_> = f.widgets.iter().filter(|w| w.row == 0).collect();
        let row1: Vec<_> = f.widgets.iter().filter(|w| w.row == 1).collect();
        assert_eq!(row0.len(), 6, "first row: the six band knobs");
        assert!(row0.iter().all(|w| ["low_a", "low_s", "mid_a", "mid_s", "high_a", "high_s"].contains(&w.id)), "{:?}", row0.iter().map(|w| w.id).collect::<Vec<_>>());
        assert_eq!(row1.len(), 4, "second row: crossovers, look-ahead and ceiling");
        assert!(row1.iter().all(|w| ["cross1", "cross2", "look", "ceil"].contains(&w.id)));
        // The short row is centred symmetrically, not left in a corner.
        let x0 = row1.iter().map(|w| w.rect.x).fold(f32::MAX, f32::min);
        let x1 = row1.iter().map(|w| w.rect.right()).fold(f32::MIN, f32::max);
        let mid: f32 = 0.5 * (x0 + x1);
        assert!((mid - 340.0).abs() < 3.0, "second row centred: {mid:.1} vs 340");
        let plot = f.plot.expect("plot");
        assert!(plot.h >= 100.0, "the plot must be tall enough to drag: {plot:?}");
        assert!(f.cards.iter().any(|card| card.bottom() >= 400.0), "control card reaches the bottom: {:?}", f.cards);
    }

    #[test]
    fn dragging_a_handle_moves_one_parameter_and_is_one_gesture() {
        use aq_ui::lemon_small_fx::editor::{Btn, Extension, Mods};
        use aq_ui::{AqBinding, AqPresetBank};
        let binding = AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS));
        let ed = &binding.editor;
        let _ = ed.apply_preset(0);
        let show = || {
            for scale in [1.0f32, 1.5] {
                let mut c = os_ui::Canvas::new((680.0 * scale).round() as u32, (440.0 * scale).round() as u32, scale).unwrap();
                let _ = ed.render_view(&mut c, &binding.model());
                assert!(ed.render_issues().is_empty(), "{scale}×: {:?}", ed.render_issues());
            }
        };
        show();
        let g = geo(ed.frame().plot.unwrap());
        let host = std::sync::Arc::new(Host::default());
        let context: std::sync::Arc<dyn aq_suite::nih_plug::prelude::GuiContext> = host.clone();
        let mods = Mods { ctrl: false, shift: false, alt: false };
        let now = |k: usize| PARAMS[k].value(binding.params.v(k));
        // Low Attack: from 0 dB up to +6 dB (one gesture for the host).
        let (c1, c2) = (now(P_C1), now(P_C2));
        let (px, py) = spot(&g, c1, c2, 0, true, 0.0);
        assert!(ed.down(px, py, Btn::Left, mods, false, Some(&context)));
        for k in 1..=10 {
            let y = py + (g.y(6.0) - py) * k as f32 / 10.0;
            ed.moved(px, y);
        }
        ed.up(Btn::Left, Some(&context));
        assert!((now(P_LA) - 6.0).abs() < 0.2, "low attack {}", now(P_LA));
        let heard: Vec<usize> = host.0.iter().map(|n| n.load(std::sync::atomic::Ordering::Relaxed)).collect();
        assert!(heard[0] == 1 && heard[2] == 1 && heard[1] >= 8, "one gesture for the host: {heard:?}");
        // Mid Sustain: down to -4 dB.
        show();
        let (px, py) = spot(&g, c1, c2, 1, false, 0.0);
        assert!(ed.down(px, py, Btn::Left, mods, false, Some(&context)));
        for k in 1..=8 {
            ed.moved(px, py + (g.y(-4.0) - py) * k as f32 / 8.0);
        }
        ed.up(Btn::Left, Some(&context));
        assert!((now(P_MS) + 4.0).abs() < 0.2, "mid sustain {}", now(P_MS));
        // Crossover 1: dragged from 150 Hz to 300 Hz.
        show();
        let (x0, _) = (g.x(now(P_C1)), g.cy);
        let x1 = g.x(300.0);
        let y = g.chart.bottom() - 4.0;
        assert!(ed.down(x0, y, Btn::Left, mods, false, Some(&context)));
        for k in 1..=8 {
            ed.moved(x0 + (x1 - x0) * k as f32 / 8.0, y);
        }
        ed.up(Btn::Left, Some(&context));
        assert!((now(P_C1) / 300.0 - 1.0).abs() < 0.03, "cross1 {}", now(P_C1));
        // Double-click resets a handle, wheel nudges it.
        show();
        let (px, py) = spot(&g, now(P_C1), c2, 0, true, now(P_LA));
        assert!(ed.down(px, py, Btn::Left, mods, true, Some(&context)));
        ed.up(Btn::Left, Some(&context));
        assert!(now(P_LA).abs() < 0.01, "double click resets: {}", now(P_LA));
        show();
        let (px, py) = spot(&g, now(P_C1), c2, 2, true, now(P_HA));
        assert!(ed.wheel(px, py, 1.0));
        assert!((now(P_HA) - 0.5).abs() < 0.11, "wheel: {}", now(P_HA));
    }

    #[test]
    fn the_figure_shows_the_real_gain_and_bypass_dims_it() {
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
        // Run the real DSP with settings that lift the lows, and read back the gain it publishes.
        let s = steps(&[("low_a", "9"), ("low_s", "6"), ("look", "5 ms")]);
        let input = burst(80.0, 0.2, 0, 24_000);
        let out = run_effect_events::<EnvelopeShaper>(RATE, &PARAMS, &s, &input, 128, None, &[], binding.telemetry.as_ref());
        let low_gain = binding.telemetry.curve(1)[0];
        assert!(low_gain.is_finite() && low_gain > 0.0, "the live low-band gain is published: {low_gain}");
        // The measured level of the output agrees that the low band is being lifted.
        let measured = 20.0 * (level_at(&out.l[12_000..], 80.0, RATE) / 0.2).max(1e-12).log10();
        assert!((measured - 6.0).abs() < 0.8, "published gain {low_gain:.2}, measured {measured:.2}");
        let a = render();
        binding.telemetry.set_curve(1, &[-6.0, 9.0, -3.0]);
        let b = render();
        let changed = pixels(&a, plot).iter().zip(&pixels(&b, plot)).filter(|(x, y)| x != y).count();
        assert!(changed > 20, "the live gain bars follow the published gains ({changed} pixels changed)");
        // Bypass dims the figure while labels stay readable.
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
