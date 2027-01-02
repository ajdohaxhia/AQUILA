// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Glue VCA: a stereo VCA mix-bus compressor with stepped attack and release, a tilt sidechain and a parallel Mix.
//!
//! Feed-forward bus compressor with a soft knee and attack/release ballistics after Giannoulis, Massberg and Reiss,
//! "Digital dynamic range compressor design: a tutorial and analysis", JAES 60(6), 2012; the VCA gain cell, the tilt
//! sidechain weighting and parallel compression after Self, "Small Signal Audio Design", 3rd ed., Focal Press, 2020,
//! and Zolzer, "DAFX: Digital Audio Effects", 2nd ed., Wiley, 2011. The detector measures the peak of every half cycle,
//! so a steady tone reads its true amplitude and a stopped sound lets go at once. Attack and Release come in steps
//! (0.1, 0.3, 1, 3, 10, 30 ms and 50, 150, 300, 600 ms, 1, 2 s). SC Tilt splits the detector signal at 500 Hz with a
//! one-pole filter and weighs the lows by `-tilt` dB and the highs by `+tilt` dB, so tilting up keeps the bass from
//! pumping the bus and tilting down lets the bass steer it. Mix blends the untouched sound back in for parallel
//! compression. A soft output ceiling starts at -1.2 dBFS and approaches -0.2 dBFS, so no setting or transient can go
//! over full scale; below -1.2 dBFS it does nothing.

use aq_suite::core::{AqEffect, ParamView, ProcessCtx};
use aq_suite::machine;
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::{TEXT_AXIS, TEXT_SECONDARY};
use aq_ui::control::{decibels, names, percent, Scale};
use aq_ui::lemon_small_fx::view::{Hit, Target};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqMouse, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Font, Rect};

const P_THR: usize = 1;
const P_RATIO: usize = 2;
const P_ATTACK: usize = 3;
const P_RELEASE: usize = 4;
const P_TILT: usize = 5;
const P_MIX: usize = 6;
const P_MAKEUP: usize = 7;

const ATTACK_MS: [f32; 6] = [0.1, 0.3, 1.0, 3.0, 10.0, 30.0];
const RELEASE_MS: [f32; 6] = [50.0, 150.0, 300.0, 600.0, 1000.0, 2000.0];
/// Where the sidechain tilt turns from lows to highs, in Hz.
const TILT_HZ: f32 = 500.0;
/// The knee of the VCA curve, in dB.
const KNEE: f32 = 6.0;

const fn ratio(id: &'static str, name: &'static str) -> Param {
    Param { id, name, scale: Scale::Even { min: 1.0, max: 10.0, steps: 90, digits: 1, unit: ":1", low: "" }, start: 0 }
}

pub const PARAMS: [Param; 8] = [
    power("bypass"),
    decibels("threshold", "Threshold", -40, 0, -12),
    ratio("ratio", "Ratio"),
    names("attack", "Attack", &["0.1 ms", "0.3 ms", "1 ms", "3 ms", "10 ms", "30 ms"], 4),
    names("release", "Release", &["50 ms", "150 ms", "300 ms", "600 ms", "1 s", "2 s"], 2),
    decibels("tilt", "Detector Tilt", -6, 6, 0),
    percent("mix", "Mix", 0, 100, 100),
    decibels("makeup", "Makeup", 0, 12, 0),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("TRANSFER")
    .with_columns(5)
    .with_readouts(&[Readout::Nothing])
    .with_custom(draw)
    .with_tool(AqTool { params: &["threshold", "ratio"], act });

aq_ui::aq_spec! {
    name: "AQ Glue VCA",
    short: "Glue VCA",
    about: "Stereo VCA mix-bus compressor with stepped attack and release, sidechain tilt and parallel Mix",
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
    ("Open", &[]),
    ("Classic Glue", &[("threshold", "-18"), ("ratio", "2.0:1"), ("attack", "10 ms"), ("release", "300 ms"), ("makeup", "2.5")]),
    ("Bus Punch", &[("threshold", "-20"), ("ratio", "3.0:1"), ("attack", "10 ms"), ("release", "150 ms"), ("makeup", "5"), ("tilt", "3")]),
    ("Fast VCA", &[("threshold", "-22"), ("ratio", "4.0:1"), ("attack", "1 ms"), ("release", "50 ms"), ("makeup", "6")]),
    ("Slow Glue", &[("threshold", "-16"), ("ratio", "2.5:1"), ("attack", "30 ms"), ("release", "1 s"), ("makeup", "2")]),
    ("Loud Master", &[("threshold", "-24"), ("ratio", "3.0:1"), ("attack", "3 ms"), ("release", "300 ms"), ("makeup", "9.5"), ("tilt", "2")]),
    ("Parallel Crush", &[("threshold", "-28"), ("ratio", "8.0:1"), ("attack", "0.3 ms"), ("release", "150 ms"), ("makeup", "6"), ("mix", "45")]),
    ("Vocal Up", &[("threshold", "-20"), ("ratio", "3.0:1"), ("attack", "3 ms"), ("release", "150 ms"), ("makeup", "5.5"), ("tilt", "2")]),
    ("Drum Bus", &[("threshold", "-24"), ("ratio", "4.0:1"), ("attack", "10 ms"), ("release", "150 ms"), ("makeup", "8"), ("tilt", "4")]),
    ("Bass Tuck", &[("threshold", "-18"), ("ratio", "3.0:1"), ("attack", "10 ms"), ("release", "300 ms"), ("makeup", "4"), ("tilt", "-4")]),
    ("High Tilt", &[("threshold", "-20"), ("ratio", "2.5:1"), ("attack", "10 ms"), ("release", "600 ms"), ("makeup", "5.5"), ("tilt", "6")]),
    ("Low Tilt", &[("threshold", "-18"), ("ratio", "3.5:1"), ("attack", "3 ms"), ("release", "300 ms"), ("makeup", "5"), ("tilt", "-6")]),
    ("Parallel Air", &[("threshold", "-16"), ("ratio", "6.0:1"), ("attack", "10 ms"), ("release", "600 ms"), ("makeup", "3"), ("mix", "35"), ("tilt", "2")]),
    ("Mellow Glue", &[("threshold", "-14"), ("ratio", "1.6:1"), ("attack", "30 ms"), ("release", "600 ms"), ("makeup", "1.5")]),
    ("Loud and Tight", &[("threshold", "-26"), ("ratio", "5.0:1"), ("attack", "3 ms"), ("release", "150 ms"), ("makeup", "11"), ("tilt", "2")]),
];

// ------------------------------------------------------------------------------------------------------- the window

const IN_LO: f32 = -60.0;
const IN_SPAN: f32 = 60.0;
const OUT_LO: f32 = -60.0;
const OUT_SPAN: f32 = 72.0;

fn graph(plot: Rect) -> Rect {
    let h = (plot.h - 34.0).max(40.0);
    let w = h * IN_SPAN / OUT_SPAN;
    Rect::new(plot.x + 32.0, plot.y + 4.0, w, h)
}

fn gx(g: Rect, db: f32) -> f32 { g.x + ((db - IN_LO) / IN_SPAN).clamp(0.0, 1.0) * g.w }
fn gy(g: Rect, db: f32) -> f32 { g.bottom() - ((db - OUT_LO) / OUT_SPAN).clamp(0.0, 1.0) * g.h }
fn gin(g: Rect, x: f32) -> f32 { IN_LO + ((x - g.x) / g.w).clamp(0.0, 1.0) * IN_SPAN }
fn gout(g: Rect, y: f32) -> f32 { OUT_LO + ((g.bottom() - y) / g.h).clamp(0.0, 1.0) * OUT_SPAN }

fn step(k: usize, value: f32) -> i32 {
    match PARAMS[k].scale {
        Scale::Even { min, max, steps, .. } => ((value - min) / (max - min) * steps as f32).round().clamp(0.0, steps as f32) as i32,
        Scale::Ratio { min, max, .. } => ((value / min).ln() / (max / min).ln() * 600.0).round().clamp(0.0, 600.0) as i32,
        Scale::Names(_) => value as i32,
    }
}

// -------------------------------------------------------------------------------------------------------- the curve

/// The output ceiling: a C1 soft knee that starts at -1.2 dBFS and approaches -0.2 dBFS without ever reaching it.
const LIMIT_KNEE: f32 = 0.870_963_5;
const LIMIT_TOP: f32 = 0.977_237_2;

#[inline]
fn soft_ceiling(x: f32) -> f32 {
    let a = x.abs();
    if a <= LIMIT_KNEE { return x; }
    let w = LIMIT_TOP - LIMIT_KNEE;
    let y = LIMIT_KNEE + w * (1.0 - (-(a - LIMIT_KNEE) / w).exp());
    x.signum() * y.min(LIMIT_TOP)
}

/// The VCA gain reduction in dB: a 6 dB soft knee and a fixed slope above it.
fn glue_reduction_db(level_db: f32, threshold: f32, ratio: f32) -> f32 {
    let ratio = ratio.clamp(1.0, 20.0);
    if ratio <= 1.000_1 { return 0.0; }
    let slope = 1.0 - 1.0 / ratio;
    let over = level_db - threshold;
    let half = 0.5 * KNEE;
    let red = if over <= -half {
        0.0
    } else if over >= half {
        over * slope
    } else {
        slope * (over + half).powi(2) / (2.0 * KNEE)
    };
    red.clamp(0.0, 48.0)
}

/// What comes out, in dB, for a detector level, the reduction and makeup in force, and the parallel mix.
fn glue_out_from_detector(level_db: f32, reduction_db: f32, makeup_db: f32, mix: f32) -> f32 {
    let a = 10f32.powf(level_db / 20.0);
    let wet = a * 10f32.powf((makeup_db - reduction_db) / 20.0);
    let out = a * (1.0 - mix) + wet * mix;
    20.0 * soft_ceiling(out).max(1e-9).log10()
}

/// The whole static curve for a level that goes in, in dB, with makeup, mix and ceiling included.
fn glue_out_db(level_db: f32, threshold: f32, ratio: f32, makeup_db: f32, mix: f32) -> f32 {
    glue_out_from_detector(level_db, glue_reduction_db(level_db, threshold, ratio), makeup_db, mix)
}

/// The ratio that puts the curve at `wanted` dB out for an input at 0 dBFS; used when the dot is dragged.
fn ratio_for(threshold: f32, makeup_db: f32, mix: f32, wanted: f32) -> f32 {
    let at = |r: f32| glue_out_db(0.0, threshold, r, makeup_db, mix);
    if mix < 0.001 || wanted >= at(1.0) { return 1.0; }
    let (mut lo, mut hi) = (1.0f32, 10.0f32);
    if at(hi) >= wanted { return hi; }
    for _ in 0..32 {
        let mid = 0.5 * (lo + hi);
        if at(mid) > wanted { lo = mid; } else { hi = mid; }
    }
    0.5 * (lo + hi)
}

const T_HANDLE: i32 = 1;
const R_HANDLE: i32 = 2;

fn act(a: &mut AqAct) {
    let g = graph(a.plot);
    let model = a.model;
    let value = |k: usize| PARAMS[k].value(model.plain(PARAMS[k].id).round() as i32);
    let (thr, ratio, makeup, mix) = (value(P_THR), value(P_RATIO), value(P_MAKEUP), value(P_MIX) / 100.0);
    let t_at = (gx(g, thr), gy(g, glue_out_db(thr, thr, ratio, makeup, mix)));
    let r_at = (gx(g, 0.0), gy(g, glue_out_db(0.0, thr, ratio, makeup, mix)));
    let near = |p: (f32, f32)| (p.0 - a.x).hypot(p.1 - a.y);
    let (dt, dr) = (near(t_at), near(r_at));
    match a.mouse {
        AqMouse::Press { double: _ } => {
            *a.hand = [-1; 4];
            if dt.min(dr) < 16.0 || (a.x > g.x - 6.0 && a.x < g.right() + 6.0 && a.y > g.y - 6.0 && a.y < g.bottom() + 6.0) {
                *a.hand = [if dt <= dr { T_HANDLE } else { R_HANDLE }, 0, 0, 0];
            }
        }
        AqMouse::Drag => match *a.hand {
            [T_HANDLE, ..] => {
                a.set.push((PARAMS[P_THR].id, step(P_THR, gin(g, a.x).clamp(-40.0, 0.0))));
            }
            [R_HANDLE, ..] => {
                let wanted = gout(g, a.y);
                a.set.push((PARAMS[P_RATIO].id, step(P_RATIO, ratio_for(thr, makeup, mix, wanted))));
            }
            _ => {}
        },
        AqMouse::Wheel(notches) => {
            if dr <= dt {
                a.set.push((PARAMS[P_RATIO].id, step(P_RATIO, (ratio + 0.5 * notches).clamp(1.0, 10.0))));
            } else {
                a.set.push((PARAMS[P_THR].id, step(P_THR, (thr + notches).clamp(-40.0, 0.0))));
            }
        }
        AqMouse::Release | AqMouse::Menu => {}
    }
}

fn draw(p: &mut AqPaint) {
    let g = graph(p.plot);
    let bypass = p.bypassed;
    let (accent, secondary, white) = (p.ink(p.accent), p.ink(p.secondary), Color::rgb(0xffffff));
    let dark = Color::rgb(0x0a0c10);
    let model = p.model;
    let value = |k: usize| PARAMS[k].value(model.plain(PARAMS[k].id).round() as i32);
    let text = |k: usize| PARAMS[k].text(model.plain(PARAMS[k].id).round() as i32);
    let (thr, ratio, makeup) = (value(P_THR), value(P_RATIO), value(P_MAKEUP));
    let mix = value(P_MIX) / 100.0;

    p.c.fill_rrect(p.plot, 6.0, dark.with_alpha(150));

    for db in [-60.0f32, -48.0, -36.0, -24.0, -12.0, 0.0] {
        let x = gx(g, db);
        p.c.line(x, g.y, x, g.bottom(), 1.0, white.with_alpha(if db == 0.0 || db == IN_LO { 28 } else { 10 }));
        p.c.text_center(Font::new(9), Rect::new(x - 12.0, g.bottom() + 3.0, 24.0, 12.0), TEXT_AXIS, &format!("{db:.0}"));
    }
    for db in [-60.0f32, -48.0, -36.0, -24.0, -12.0, 0.0, 12.0] {
        let y = gy(g, db);
        p.c.line(g.x, y, g.right(), y, 1.0, white.with_alpha(if db == 0.0 { 40 } else { 10 }));
        if matches!(db, -60.0 | -36.0 | -12.0 | 12.0) {
            let label = if db > 0.0 { format!("+{db:.0}") } else { format!("{db:.0}") };
            p.c.text_right(Font::new(9), g.x - 5.0, y - 5.0, TEXT_AXIS, &label);
        }
    }
    p.c.text_center(Font::new(9), Rect::new(g.x, g.bottom() + 16.0, g.w, 12.0), TEXT_AXIS, "INPUT dBFS");
    p.c.text(Font::new(9).bold(), g.x + 4.0, g.y + 2.0, TEXT_AXIS, "OUT");

    p.c.line(gx(g, IN_LO), gy(g, IN_LO), gx(g, 0.0), gy(g, 0.0), 1.0, white.with_alpha(46));
    let points: Vec<(f32, f32)> = (0..=120)
        .map(|i| {
            let db = IN_LO + IN_SPAN * i as f32 / 120.0;
            (gx(g, db), gy(g, glue_out_db(db, thr, ratio, makeup, mix)))
        })
        .collect();
    let mut area = points.clone();
    area.push((gx(g, 0.0), gy(g, 0.0)));
    area.push((gx(g, IN_LO), gy(g, IN_LO)));
    p.c.fill_polygon(&area, accent.with_alpha(if bypass { 10 } else { 26 }));
    p.c.polyline(&points, 2.2, accent);

    // The T handle bends the curve at the threshold; the R handle sets the slope at the top of the scale.
    let t_at = (gx(g, thr), gy(g, glue_out_db(thr, thr, ratio, makeup, mix)));
    let r_at = (gx(g, 0.0), gy(g, glue_out_db(0.0, thr, ratio, makeup, mix)));
    let hot = |kind: i32, at: (f32, f32)| {
        p.hand.is_some_and(|h| h[0] == kind) || (p.hand.is_none() && p.mouse.is_some_and(|m| (m.0 - at.0).hypot(m.1 - at.1) < 16.0))
    };
    for (kind, at, letter, id) in [(T_HANDLE, t_at, "T", PARAMS[P_THR].id), (R_HANDLE, r_at, "R", PARAMS[P_RATIO].id)] {
        let warm = hot(kind, at);
        if warm { p.c.fill_circle(at.0, at.1, 12.0, accent.with_alpha(60)); }
        p.c.fill_circle(at.0, at.1, 7.5, accent);
        p.c.text_center(Font::new(9).bold(), Rect::new(at.0 - 6.0, at.1 - 6.0, 12.0, 12.0), dark, letter);
        p.params.push(Hit { r: Rect::new(at.0 - 12.0, at.1 - 12.0, 24.0, 24.0), t: Target::Knob(id.to_string()) });
    }

    // The ball: the tilted detector level now and the level that comes out of the curve (mix included).
    let live = p.telemetry.curve(1);
    let ball = if live[0].is_finite() && live[1].is_finite() && live[2].is_finite() {
        let lv = live[0].clamp(IN_LO, 0.0);
        let out = glue_out_from_detector(live[0], live[1], live[2], mix);
        Some((gx(g, lv), gy(g, out.clamp(OUT_LO, OUT_LO + OUT_SPAN)), gy(g, lv)))
    } else {
        None
    };
    if let Some((bx, by, diag)) = ball {
        if !bypass && (diag - by).abs() > 0.4 { p.c.line(bx, diag, bx, by, 1.6, secondary.with_alpha(170)); }
        p.c.fill_circle(bx, by, 5.6, Color::rgb(0x0b0d11).with_alpha(230));
        p.c.fill_circle(bx, by, 4.2, if bypass { white.with_alpha(120) } else { white });
        p.c.stroke_circle(bx, by, 6.2, 1.2, accent.with_alpha(if bypass { 70 } else { 220 }));
    }

    // Right panel: live numbers, the settings and the sidechain tilt weights.
    let side = Rect::new(g.right() + 24.0, p.plot.y + 8.0, p.plot.right() - g.right() - 32.0, p.plot.h - 16.0);
    let y0 = side.y;
    p.c.line(side.x - 10.0, side.y + 4.0, side.x - 10.0, side.bottom() - 4.0, 1.0, white.with_alpha(14));
    let col = side.w / 3.0;
    let lv = if live[0].is_finite() { live[0] } else { f32::NAN };
    let gr = if live[1].is_finite() { live[1].max(0.0) } else { f32::NAN };
    let mk = if live[2].is_finite() { live[2] } else { f32::NAN };
    let out_db = if lv.is_finite() && gr.is_finite() && mk.is_finite() { glue_out_from_detector(lv, gr, mk, mix) } else { f32::NAN };
    let fmt = |v: f32| if v.is_finite() { format!("{v:.1} dB") } else { "--".into() };
    let cells = [
        ("INPUT", lv, if bypass { white.with_alpha(180) } else { white }),
        ("OUTPUT", out_db, if bypass { white.with_alpha(180) } else { white }),
        ("REDUCTION", gr, if gr.is_finite() && gr > 0.05 && !bypass { accent } else { white.with_alpha(150) }),
    ];
    for (k, (name, v, ink)) in cells.iter().enumerate() {
        let x = side.x + k as f32 * col;
        p.c.text(Font::new(9).bold(), x, y0, TEXT_SECONDARY, name);
        p.c.text(Font::new(18).bold(), x, y0 + 10.0, *ink, &fmt(*v));
    }
    let settings = format!("THRESHOLD  {}    RATIO  {}", text(P_THR), text(P_RATIO));
    p.c.text(Font::new(10).bold(), side.x, y0 + 36.0, if bypass { TEXT_AXIS } else { white.with_alpha(200) }, &settings);
    // The machine itself: its needle lies at the right while it takes nothing away, and what glows on it follows the sound.
    let body = machine::DESK_COMP.within(Rect::new(side.x - 6.0, y0 + 52.0, side.w + 10.0, side.bottom() - y0 - 50.0), 0.0);
    machine::DESK_COMP.add(p.c, body, if bypass { 0.35 } else { 1.0 });
    if !bypass && lv.is_finite() { machine::DESK_COMP.glow(p.c, body, 0.7 * ((lv + 50.0) / 50.0).clamp(0.0, 1.0)); }
    machine::DESK_DIAL.lean(p.c, body, machine::taken(gr, 16.0));
}

// -------------------------------------------------------------------------------------------------------- the sound

/// The peak of the current half cycle: a steady tone reads its amplitude exactly and silence empties it in two samples.
#[derive(Clone, Copy, Default)]
struct PeakEnv {
    half: f32,
    last: f32,
    prev: f32,
}

impl PeakEnv {
    #[inline]
    fn next(&mut self, x: f32) -> f32 {
        let a = x.abs();
        if self.prev * x <= 0.0 {
            self.last = self.half;
            self.half = a;
        } else if a > self.half {
            self.half = a;
        }
        self.prev = x;
        self.half.max(self.last)
    }
}

#[inline]
fn level_db(amp: f32) -> f32 {
    20.0 * (amp.max(1e-9)).log10()
}

#[inline]
fn clean(x: f32) -> f32 {
    if x.is_finite() { x.clamp(-16.0, 16.0) } else { 0.0 }
}

pub struct GlueVca {
    rate: f32,
    fresh: bool,
    env: [PeakEnv; 2],
    /// One-pole low-pass states of the sidechain tilt, one per channel.
    lp: [f32; 2],
    red: f32,
    makeup: f32,
    mix: f32,
    shown: [f32; 3],
}

impl AqEffect for GlueVca {
    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1_000.0 { rate } else { 48_000.0 };
        GlueVca {
            rate,
            fresh: true,
            env: Default::default(),
            lp: [0.0; 2],
            red: 0.0,
            makeup: 1.0,
            mix: 1.0,
            shown: [f32::NAN; 3],
        }
    }

    fn reset(&mut self) {
        self.fresh = true;
        self.env = Default::default();
        self.lp = [0.0; 2];
        self.red = 0.0;
        self.shown = [f32::NAN; 3];
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let rate = self.rate;
        let thr = p.f(P_THR).clamp(-40.0, 0.0);
        let ratio = p.f(P_RATIO).clamp(1.0, 10.0);
        let attack = ATTACK_MS[p.i(P_ATTACK).clamp(0, 5) as usize];
        let release = RELEASE_MS[p.i(P_RELEASE).clamp(0, 5) as usize];
        let tilt = p.f(P_TILT).clamp(-6.0, 6.0);
        let mix_to = (p.f(P_MIX) / 100.0).clamp(0.0, 1.0);
        let makeup_db = p.f(P_MAKEUP);
        let make_to = 10f32.powf(makeup_db / 20.0);

        let ca = 1.0 - (-1.0 / (attack * 0.001 * rate)).exp();
        let cr = 1.0 - (-1.0 / (release * 0.001 * rate)).exp();
        let tilt_a = 1.0 - (-std::f32::consts::TAU * TILT_HZ / rate).exp();
        let g_low = 10f32.powf(-tilt / 20.0);
        let g_high = 10f32.powf(tilt / 20.0);
        let glide = 1.0 - (-1.0 / (0.008 * rate)).exp();
        if self.fresh {
            self.makeup = make_to;
            self.mix = mix_to;
            self.fresh = false;
        }

        let n = left.len().min(right.len());
        let mut out_peak = 0.0f32;
        let mut most = 0.0f32;
        let mut shown_level = f32::NAN;
        for i in 0..n {
            let x = [clean(left[i]), clean(right[i])];
            // The sidechain tilt: lows weigh -tilt dB, highs +tilt dB, split by a one-pole at 500 Hz.
            let d = if tilt.abs() > 1e-4 {
                [0, 1].map(|c| {
                    self.lp[c] += (x[c] - self.lp[c]) * tilt_a;
                    self.lp[c] * g_low + (x[c] - self.lp[c]) * g_high
                })
            } else {
                for c in 0..2 { self.lp[c] += (x[c] - self.lp[c]) * tilt_a; }
                x
            };
            let e = [self.env[0].next(d[0]), self.env[1].next(d[1])];
            let level = level_db(e[0].max(e[1]));
            let target = glue_reduction_db(level, thr, ratio);
            self.red += (target - self.red) * if target > self.red { ca } else { cr };
            self.makeup += (make_to - self.makeup) * glide;
            self.mix += (mix_to - self.mix) * glide;

            // Wet gain includes makeup; the dry sound comes back through Mix for parallel compression.
            let g = self.makeup * 10f32.powf(-self.red / 20.0);
            let m = self.mix.clamp(0.0, 1.0);
            let y = [0, 1].map(|c| clean(soft_ceiling(x[c] * (1.0 - m) + x[c] * g * m)));
            left[i] = y[0];
            right[i] = y[1];
            out_peak = out_peak.max(y[0].abs()).max(y[1].abs());
            most = most.max(self.red);
            shown_level = level;
        }
        if n > 0 { self.shown = [shown_level, self.red, 20.0 * self.makeup.max(1e-6).log10()]; }
        cx.telemetry.meter(out_peak, out_peak);
        cx.telemetry.reduction(most);
        cx.telemetry.curve(1, &self.shown);
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-glue-vca";
    const VST3_ID: [u8; 16] = [0x3b, 0xf0, 0x47, 0xbc, 0x2e, 0x22, 0xb4, 0x7b, 0x07, 0x78, 0xe1, 0xde, 0x97, 0x4b, 0xfd, 0x69];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Compressor,
        aq_suite::nih_plug::prelude::ClapFeature::Mixing,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Dynamics,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = GlueVca;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, max_step, null_db, sine, song, Stereo};
    use aq_suite::bench::run_effect;
    use aq_suite::core::ParamView;
    use aq_suite::gate1::{audit_effect, FxProfile};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;
    const TAU: f64 = std::f64::consts::TAU;

    fn steps(settings: &'static [(&'static str, &'static str)]) -> Vec<i32> {
        resolve_params(&PARAMS, Box::leak(Box::new([("Test", settings)]))).remove(0).steps
    }

    fn render(settings: &'static [(&'static str, &'static str)], input: Stereo, block: usize) -> Stereo {
        let s = steps(settings);
        run_effect::<GlueVca>(RATE, &PARAMS, &s, &input, block, None)
    }

    /// Steady gain of a tone on each side, in dB, after three quarters of a second.
    fn gain(settings: &'static [(&'static str, &'static str)], hz: f64, left_amp: f32, right_amp: f32) -> (f64, f64) {
        let frames = 72_000;
        let input = Stereo { l: sine(hz, left_amp, frames, RATE), r: sine(hz, right_amp, frames, RATE) };
        let out = render(settings, input, 256);
        let g = |v: &[f32], a: f32| 20.0 * (level_at(&v[36_000..], hz, RATE) / f64::from(a.abs())).max(1e-9).log10();
        (g(&out.l, left_amp), g(&out.r, right_amp))
    }

    fn smooth_probe(frames: usize) -> Stereo {
        let f = |hz: f64, amp: f64, ph: f64| -> Vec<f32> { (0..frames).map(|i| (amp * (TAU * hz * i as f64 / 48_000.0 + ph).sin()) as f32).collect() };
        let (l, r) = (f(110.0, 0.42, 0.0), f(110.0, 0.42, 0.0));
        let (t, x) = (f(330.0, 0.18, 0.7), f(997.0, 0.08, 1.3));
        Stereo {
            l: l.iter().zip(&t).zip(&x).map(|((a, b), c)| a + b + c).collect(),
            r: r.iter().zip(&t).zip(&x).map(|((a, b), c)| a + b + c * 0.9).collect(),
        }
    }

    /// The detector-side weighting of a tone under SC Tilt, in dB, from the same one-pole split the DSP uses.
    fn tilt_gain_db(hz: f64, tilt: f32) -> f64 {
        let w = TAU * hz / f64::from(RATE);
        let a = 1.0 - (-TAU * f64::from(TILT_HZ) / f64::from(RATE)).exp();
        let c = 1.0 - a;
        let (dr, di) = (1.0 - c * w.cos(), c * w.sin());
        let den = dr * dr + di * di;
        let (lpr, lpi) = (a * dr / den, -a * di / den);
        let (hr, hi) = (1.0 - lpr, -lpi);
        let (gl, gh) = (10f64.powf(-f64::from(tilt) / 20.0), 10f64.powf(f64::from(tilt) / 20.0));
        let (tr, ti) = (lpr * gl + hr * gh, lpi * gl + hi * gh);
        20.0 * tr.hypot(ti).max(1e-12).log10()
    }

    #[test]
    fn gate1_glue_vca() {
        let profile = FxProfile { tail_s: 0.3, max_peak: 8.0, opens_flat: true, ..FxProfile::BASE };
        audit_effect::<GlueVca>("AQ Glue VCA", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn the_open_preset_is_the_sound_that_came_in() {
        let input = song(RATE, 48_000);
        let out = render(&[], input.clone(), 256);
        for k in 0..input.l.len() {
            assert_eq!(out.l[k], input.l[k], "left at {k}");
            assert_eq!(out.r[k], input.r[k], "right at {k}");
        }
        // Ratio 1:1 is transparent, threshold and makeup included; Mix at 0% is exactly the sound in.
        let flat = &[("threshold", "-40"), ("ratio", "1.0:1"), ("makeup", "0"), ("mix", "0")];
        let out = render(flat, input.clone(), 256);
        assert!(null_db(&out.l, &input.l).max(null_db(&out.r, &input.r)) < -120.0);
    }

    #[test]
    fn the_static_curve_is_a_six_db_knee_and_the_ratios_are_the_ones_it_says() {
        let t = -30.0f32;
        let settings = &[("threshold", "-30"), ("ratio", "4.0:1"), ("attack", "1 ms"), ("release", "50 ms")];
        for over in [-6.0f32, -3.0, 0.0, 3.0, 6.0, 12.0, 24.0] {
            let amp = 10f32.powf((t + over) / 20.0);
            let (g, _) = gain(settings, 1_000.0, amp, amp);
            let want = f64::from(glue_reduction_db(t + over, t, 4.0));
            assert!((g + want).abs() < 0.2, "at T{over:+}: {g:.2} dB, curve -{want:.2} dB");
        }
        // The knee centre reduces by slope * knee / 8 = 0.75 * 0.75 = 0.5625 dB at the threshold itself.
        assert!((glue_reduction_db(t, t, 4.0) - 0.5625).abs() < 1e-4);
        assert_eq!(glue_reduction_db(t - 3.0, t, 4.0), 0.0);
        assert!((glue_reduction_db(t + 3.0, t, 4.0) - 2.25).abs() < 1e-4);
        // Every ratio setting is measured between two levels well inside the linear part.
        for (text, r) in [("2.0:1", 2.0f32), ("4.0:1", 4.0), ("8.0:1", 8.0)] {
            let s: &'static [(&str, &str)] = Box::leak(Box::new([("threshold", "-30"), ("ratio", text), ("attack", "1 ms"), ("release", "50 ms")]));
            let lo = 10f32.powf(-18.0 / 20.0);
            let hi = 10f32.powf(-6.0 / 20.0);
            let (gl, _) = gain(s, 1_000.0, lo, lo);
            let (gh, _) = gain(s, 1_000.0, hi, hi);
            let out_lo = -18.0 + gl;
            let out_hi = -6.0 + gh;
            let measured = 12.0 / (out_hi - out_lo);
            assert!((measured / f64::from(r) - 1.0).abs() < 0.05, "{text}: measured {measured:.2}:1");
        }
    }

    #[test]
    fn every_attack_and_release_step_is_the_time_it_says() {
        let target = glue_reduction_db(-6.0206, -30.0, 4.0); // 23.98 dB over * 0.75
        // Attack: a DC step from silence to 0.5 reads the ballistics sample by sample.
        for (name, tau) in [("0.1 ms", 0.1f32), ("0.3 ms", 0.3), ("1 ms", 1.0), ("3 ms", 3.0), ("10 ms", 10.0), ("30 ms", 30.0)] {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("threshold", "-30"), ("ratio", "4.0:1"), ("attack", name), ("release", "50 ms")]));
            let s = steps(settings);
            let frames = 24_000;
            let input = Stereo { l: vec![0.5; frames], r: vec![0.5; frames] };
            let out = run_effect::<GlueVca>(RATE, &PARAMS, &s, &input, 64, None);
            let hit = out.l.iter().position(|y| -20.0 * (y.abs() / 0.5).max(1e-9).log10() >= 0.632 * target).expect("attack never arrived");
            let ms = hit as f32 / RATE * 1000.0;
            let tol = if tau < 0.5 { 0.3 } else { 0.12 };
            assert!((ms / tau - 1.0).abs() < tol, "attack {name}: {ms:.3} ms to 63% of {target:.2} dB (want {tau})");
        }
        // Release: hold the reduction at 0.5 (-6 dBFS), cross zero, then feed 0.01 (-40 dBFS) under the threshold.
        for (name, tau) in [("50 ms", 50.0f32), ("150 ms", 150.0), ("300 ms", 300.0), ("600 ms", 600.0), ("1 s", 1000.0), ("2 s", 2000.0)] {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("threshold", "-30"), ("ratio", "4.0:1"), ("attack", "1 ms"), ("release", name)]));
            let s = steps(settings);
            let switch = 24_000usize;
            let frames = switch + 1 + 140_000;
            let mut l = vec![0.5f32; frames];
            l[switch] = 0.0;
            for x in &mut l[switch + 1..] { *x = 0.01; }
            let out = run_effect::<GlueVca>(RATE, &PARAMS, &s, &Stereo { l: l.clone(), r: l }, 64, None);
            let red = |y: f32| 20.0 * (0.01f32 / y.abs().max(1e-9)).log10();
            let first = switch + 1;
            assert!((red(out.l[first]) - target).abs() < 0.4, "release {name}: starts at {:.2} dB (want {target:.2})", red(out.l[first]));
            let hit = (first..out.l.len()).find(|i| red(out.l[*i]) <= 0.368 * target).expect("release never fell");
            let ms = (hit - first) as f32 / RATE * 1000.0;
            assert!((ms / tau - 1.0).abs() < 0.12, "release {name}: {ms:.1} ms to 37% (want {tau})");
        }
    }

    #[test]
    fn the_sidechain_tilt_weighs_lows_and_highs_by_its_setting() {
        let t = -30.0f32;
        let r = 4.0f32;
        for tilt in ["0", "6", "-6"] {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("threshold", "-30"), ("ratio", "4.0:1"), ("attack", "1 ms"), ("release", "50 ms"), ("tilt", tilt)]));
            let tv: f32 = tilt.parse().unwrap();
            for hz in [100.0f64, 5_000.0] {
                let level = 20.0 * 0.5f32.log10() + tilt_gain_db(hz, tv) as f32;
                let want = glue_reduction_db(level, t, r);
                let (g, _) = gain(settings, hz, 0.5, 0.5);
                assert!((g + f64::from(want)).abs() < 0.45, "tilt {tilt} at {hz} Hz: {g:.2} dB, want -{want:.2} (detector weighting {:.1} dB)", tilt_gain_db(hz, tv));
            }
        }
        // Tilt up: the high tone is pressed harder than the low one. Tilt down: the other way round.
        let settings = |tilt: &'static str| -> &'static [(&'static str, &'static str)] {
            Box::leak(Box::new([("threshold", "-30"), ("ratio", "4.0:1"), ("attack", "1 ms"), ("release", "50 ms"), ("tilt", tilt)]))
        };
        let (lo_up, _) = gain(settings("6"), 100.0, 0.5, 0.5);
        let (hi_up, _) = gain(settings("6"), 5_000.0, 0.5, 0.5);
        assert!(hi_up < lo_up - 4.0, "tilt +6: high {hi_up:.2} dB should be held much more than low {lo_up:.2} dB");
        let (lo_dn, _) = gain(settings("-6"), 100.0, 0.5, 0.5);
        let (hi_dn, _) = gain(settings("-6"), 5_000.0, 0.5, 0.5);
        assert!(lo_dn < hi_dn - 4.0, "tilt -6: low {lo_dn:.2} dB should be held much more than high {hi_dn:.2} dB");
    }

    #[test]
    fn mix_blends_the_untouched_sound_back_in() {
        let t = -30.0f32;
        let r = 4.0f32;
        let amp = 0.2f32;
        let red = f64::from(glue_reduction_db(20.0 * amp.log10(), t, r));
        let wet_gain = 10f64.powf((6.0 - red) / 20.0);
        for (mix, want) in [("0", 0.0f64), ("50", 20.0 * (0.5 + 0.5 * wet_gain).log10()), ("100", 20.0 * wet_gain.log10())] {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("threshold", "-30"), ("ratio", "4.0:1"), ("attack", "1 ms"), ("release", "50 ms"), ("makeup", "6"), ("mix", mix)]));
            let (g, _) = gain(settings, 1_000.0, amp, amp);
            assert!((g - want).abs() < 0.12, "mix {mix}%: {g:.2} dB, want {want:.2}");
        }
        // With Mix at 0% the sound passes untouched, even while it is being compressed in the wet path.
        let input = song(RATE, 24_000);
        let settings = &[("threshold", "-30"), ("ratio", "4.0:1"), ("makeup", "6"), ("mix", "0")];
        let out = render(settings, input.clone(), 128);
        for k in 0..input.l.len() {
            assert_eq!(out.l[k], input.l[k], "dry mix differs at {k}");
            assert_eq!(out.r[k], input.r[k], "dry mix differs at {k}");
        }
    }

    #[test]
    fn makeup_is_the_gain_it_says_and_the_stereo_stays_linked() {
        // Under the threshold there is only makeup.
        for makeup in ["0", "4", "9"] {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("threshold", "0"), ("ratio", "2.0:1"), ("makeup", makeup)]));
            let (g, _) = gain(settings, 1_000.0, 0.2, 0.2);
            let want = makeup.parse::<f64>().unwrap();
            assert!((g - want).abs() < 0.06, "makeup {makeup}: {g:.3} dB");
        }
        // On top of compression.
        let amp = 0.5f32;
        let red = f64::from(glue_reduction_db(20.0 * amp.log10(), -30.0, 4.0));
        let (base, _) = gain(&[("threshold", "-30"), ("ratio", "4.0:1"), ("attack", "1 ms"), ("release", "50 ms")], 1_000.0, amp, amp);
        let (with, _) = gain(&[("threshold", "-30"), ("ratio", "4.0:1"), ("attack", "1 ms"), ("release", "50 ms"), ("makeup", "6")], 1_000.0, amp, amp);
        assert!((base + red).abs() < 0.25, "base gain {base:.2} vs -{red:.2}");
        assert!((with - base - 6.0).abs() < 0.06, "makeup on compression: {with:.2} vs {base:.2}");
        // A loud left side and a quiet right side are turned down by the same amount: the bus stays together.
        let (gl, gr) = gain(&[("threshold", "-30"), ("ratio", "4.0:1"), ("attack", "1 ms"), ("release", "50 ms")], 1_000.0, 0.5, 0.02);
        assert!((gl - gr).abs() < 0.05, "linked: L {gl:.2}, R {gr:.2}");
        assert!((gl + red).abs() < 0.25);
    }

    #[test]
    fn silence_in_silence_out_and_nothing_left_after_a_burst() {
        let cases: [&'static [(&'static str, &'static str)]; 2] = [&[], &[("threshold", "-30"), ("ratio", "6.0:1"), ("makeup", "6"), ("mix", "50")]];
        for settings in cases {
            let s = steps(settings);
            let zeros = vec![0.0f32; 16_000];
            let out = run_effect::<GlueVca>(RATE, &PARAMS, &s, &Stereo { l: zeros.clone(), r: zeros.clone() }, 256, None);
            assert!(out.l.iter().chain(&out.r).all(|x| *x == 0.0), "silence produced a sound");
            let mut burst = vec![0.0f32; 38_400];
            for (i, x) in burst[..16_000].iter_mut().enumerate() {
                *x = 0.7 * (i as f32 * 0.07).sin();
            }
            let out = run_effect::<GlueVca>(RATE, &PARAMS, &s, &Stereo { l: burst.clone(), r: burst }, 256, None);
            let tail = out.l[16_060..].iter().chain(&out.r[16_060..]).fold(0.0f32, |m, x| m.max(x.abs()));
            assert!(tail == 0.0, "after the burst the output is not silent: {tail}");
        }
    }

    #[test]
    fn no_preset_goes_over_full_scale_on_a_song_at_any_rate_or_block() {
        let presets = resolve_params(&PARAMS, PRESETS);
        for (rate, blocks) in [(44_100.0f32, &[64usize, 2048][..]), (48_000.0, &[1, 7, 64, 2048][..]), (96_000.0, &[64, 2048][..]), (192_000.0, &[64, 2048][..])] {
            let input = song(rate, (4.0 * rate) as usize);
            let hot = Stereo { l: input.l.iter().map(|x| x * 4.0).collect(), r: input.r.iter().map(|x| x * 4.0).collect() };
            for block in blocks {
                for p in &presets {
                    let out = run_effect::<GlueVca>(rate, &PARAMS, &p.steps, &input, *block, None);
                    let peak = 20.0 * out.l.iter().chain(&out.r).fold(1e-9f32, |m, x| m.max(x.abs())).log10();
                    assert!(peak <= 0.0, "preset {:?} at {rate} Hz block {block}: peak {peak:+.2} dBFS", p.name);
                    assert!(out.l.iter().chain(&out.r).all(|x| x.is_finite()), "preset {:?}: non-finite", p.name);
                    let out = run_effect::<GlueVca>(rate, &PARAMS, &p.steps, &hot, *block, None);
                    let peak = out.l.iter().chain(&out.r).fold(0.0f32, |m, x| m.max(x.abs()));
                    assert!(peak <= LIMIT_TOP + 1e-5 && peak < 1.0, "preset {:?} at {rate} Hz block {block} on a hot song: peak {peak:.4}", p.name);
                }
            }
        }
    }

    #[test]
    fn moving_the_knobs_and_the_power_ring_do_not_click() {
        let frames = 96_000usize;
        let probe = smooth_probe(frames);
        let natural = max_step(&probe);
        let mut out = probe.clone();
        let mut dsp = GlueVca::new(RATE);
        dsp.prepare(RATE);
        dsp.reset();
        let from = steps(&[("threshold", "-12"), ("ratio", "1.0:1"), ("tilt", "0"), ("mix", "100"), ("makeup", "0")]);
        let to = steps(&[("threshold", "-30"), ("ratio", "6.0:1"), ("attack", "1 ms"), ("release", "50 ms"), ("tilt", "5"), ("mix", "55"), ("makeup", "7")]);
        let mut live = from.clone();
        for at in (0..frames).step_by(128) {
            let t = if at < frames / 2 { at as f32 / (frames / 2) as f32 } else { 1.0 - (at - frames / 2) as f32 / (frames / 2) as f32 };
            for k in [P_THR, P_RATIO, P_ATTACK, P_RELEASE, P_TILT, P_MIX, P_MAKEUP] {
                live[k] = (from[k] as f32 + (to[k] - from[k]) as f32 * t).round() as i32;
            }
            let params = ParamView { steps: &live, defs: &PARAMS };
            let mut cx = ProcessCtx {
                params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[],
                telemetry: &aq_suite::core::NoTelemetry, sample: at as u64,
            };
            dsp.process(&mut out.l[at..at + 128], &mut out.r[at..at + 128], &mut cx);
        }
        let swept = max_step(&out);
        assert!(swept < natural * 2.2 + 0.01, "knob sweep steps {swept:.4} vs natural {natural:.4}");

        // Power ring through the real wrapper: bypass on and off mid-probe, no click.
        let frames = 48_000usize;
        let probe = smooth_probe(frames);
        let natural = max_step(&probe);
        let mut out = probe.clone();
        let mut core = aq_suite::runtime::AqFxCore::<Plugin>::new();
        core.prepare(RATE);
        let mut live = steps(&[("threshold", "-24"), ("ratio", "4.0:1"), ("attack", "3 ms"), ("release", "150 ms"), ("tilt", "2"), ("makeup", "5")]);
        for at in (0..frames).step_by(128) {
            live[0] = if (16_000..32_000).contains(&at) { 1 } else { 0 };
            core.process_block(&mut out.l[at..at + 128], &mut out.r[at..at + 128], None, &live, 120.0, None, &[]);
        }
        let bypassed = max_step(&out);
        assert!(bypassed < natural * 2.0 + 0.03, "bypass on/off steps {bypassed:.4} vs natural {natural:.4}");
        let a = aq_suite::runtime::audit_bypass::<Plugin>().expect("bypass path");
        assert_eq!(a.latency, 0);
        assert!(a.null_db <= -120.0, "bypass null {:.1} dB", a.null_db);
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
    fn dragging_the_bend_and_the_ratio_dot_moves_them_and_is_one_gesture_each() {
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
        let now = |k: usize| PARAMS[k].value(binding.params.v(k));
        // Threshold handle: from -12 dB to -24 dB along the curve.
        let (from, to) = ((gx(g, -12.0), gy(g, -12.0)), (gx(g, -24.0), gy(g, -24.0)));
        assert!(binding.editor.down(from.0, from.1, Btn::Left, mods, false, Some(&context)));
        for k in 1..=10 { binding.editor.moved(from.0 + (to.0 - from.0) * k as f32 / 10.0, from.1 + (to.1 - from.1) * k as f32 / 10.0); }
        binding.editor.up(Btn::Left, Some(&context));
        assert!((now(P_THR) + 24.0).abs() < 0.3, "threshold after drag: {}", now(P_THR));
        show();
        // Ratio dot: drag from the diagonal at 0 dBFS down to -8 dB out. With T = -24 that is 24 * (1 - 1/R) = 8 dB, R = 1.5:1.
        let thr = now(P_THR);
        let r_from = (gx(g, 0.0), gy(g, 0.0));
        let r_to = (gx(g, 0.0), gy(g, -8.0));
        assert!(binding.editor.down(r_from.0, r_from.1, Btn::Left, mods, false, Some(&context)));
        for k in 1..=10 { binding.editor.moved(r_from.0 + (r_to.0 - r_from.0) * k as f32 / 10.0, r_from.1 + (r_to.1 - r_from.1) * k as f32 / 10.0); }
        binding.editor.up(Btn::Left, Some(&context));
        let want_step = step(P_RATIO, ratio_for(thr, 0.0, 1.0, -8.0));
        assert_eq!(binding.params.v(P_RATIO), want_step, "ratio after drag: {}", now(P_RATIO));
        assert!((now(P_RATIO) - 1.5).abs() < 0.06, "ratio after drag: {}", now(P_RATIO));
        let heard: Vec<usize> = host.0.iter().map(|n| n.load(std::sync::atomic::Ordering::Relaxed)).collect();
        assert!(heard[0] == 2 && heard[2] == 2 && heard[1] >= 16, "{heard:?}");
        // The wheel over the ratio dot raises it half a step.
        show();
        let dot = (gx(g, 0.0), gy(g, glue_out_db(0.0, thr, now(P_RATIO), 0.0, 1.0)));
        let before = now(P_RATIO);
        assert!(binding.editor.wheel(dot.0, dot.1, 1.0) && now(P_RATIO) > before + 0.3);
        // A parallel preset (Mix 45%) also draws cleanly.
        let crush = PRESETS.iter().position(|(n, _)| *n == "Parallel Crush").unwrap();
        assert!(binding.editor.apply_preset(crush));
        show();
    }
}
