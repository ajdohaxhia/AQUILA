// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Tube Comp: a soft mastering valve compressor whose ratio grows with the level, with linked or dual-mono
//! operation, a sidechain high-pass and a mid/side matrix.
//!
//! Feed-forward topology, soft-knee static curve and attack/release ballistics after Giannoulis, Massberg and Reiss,
//! "Digital dynamic range compressor design: a tutorial and analysis", JAES 60(6), 2012; progressive variable-mu
//! gain cells and sidechain filters after Self, "Small Signal Audio Design", 3rd ed., Focal Press, 2020, and the
//! dynamics chapter of Zolzer, "DAFX: Digital Audio Effects", 2nd ed., Wiley, 2011. The detector measures the peak of
//! every half cycle, so a steady tone reads its true amplitude and a stopped sound lets go at once, without trailing
//! ripple. The transfer curve is `out = in - reduction(in - threshold)` with
//! `reduction = (1 - 1/ratio) * (over - w * (1 - exp(-over / w)))` above the threshold, `w = 1.5 dB`: the ratio starts
//! at 1:1 at the threshold and climbs towards the Ratio setting as the level rises, which is what a valve gain cell
//! does when it is pushed. A soft output ceiling starts at -1.2 dBFS and approaches -0.2 dBFS, so no setting or
//! transient can go over full scale; it is completely out of the way below -1.2 dBFS.

use aq_suite::core::{AqEffect, ProcessCtx};
use aq_suite::machine;
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::{TEXT_AXIS, TEXT_SECONDARY};
use aq_ui::control::{decibels, hertz, names, percent, time, Scale};
use aq_ui::lemon_small_fx::view::{Hit, Target};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqMouse, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Font, Rect};

const P_THR: usize = 1;
const P_RATIO: usize = 2;
const P_ATTACK: usize = 3;
const P_RELEASE: usize = 4;
const P_MAKEUP: usize = 5;
const P_LINK: usize = 6;
const P_HPF: usize = 7;
const P_MATRIX: usize = 8;

const fn ratio(id: &'static str, name: &'static str) -> Param {
    Param { id, name, scale: Scale::Even { min: 1.0, max: 10.0, steps: 90, digits: 1, unit: ":1", low: "" }, start: 0 }
}

pub const PARAMS: [Param; 9] = [
    power("bypass"),
    decibels("threshold", "Threshold", -40, 0, -12),
    ratio("ratio", "Ratio"),
    time("attack", "Attack", 0.1, 200.0, 418), // 20 ms
    time("release", "Release", 5.0, 1500.0, 412), // 250 ms
    decibels("makeup", "Makeup", 0, 12, 0),
    percent("link", "Link", 0, 100, 100),
    hertz("hpf", "Ignore Lows", 20.0, 500.0, 0).low("Off"),
    names("matrix", "Matrix", &["Stereo", "Mid/Side"], 0),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("TRANSFER")
    .with_columns(6)
    .with_readouts(&[Readout::Nothing])
    .with_custom(draw)
    .with_tool(AqTool { params: &["threshold", "ratio"], act });

aq_ui::aq_spec! {
    name: "AQ Tube Comp",
    short: "Tube Comp",
    about: "Soft mastering valve compressor whose ratio grows with the level, with linked or dual-mono operation, sidechain high-pass and mid/side matrix",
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
    ("Slow Leveller", &[("threshold", "-24"), ("ratio", "2.5:1"), ("attack", "40 ms"), ("release", "400 ms"), ("makeup", "4")]),
    ("Vocal Front", &[("threshold", "-26"), ("ratio", "3.0:1"), ("attack", "15 ms"), ("release", "120 ms"), ("makeup", "5")]),
    ("Master Glue", &[("threshold", "-18"), ("ratio", "2.0:1"), ("attack", "20 ms"), ("release", "200 ms"), ("makeup", "2.5"), ("hpf", "80 Hz")]),
    ("Mastering Polish", &[("threshold", "-20"), ("ratio", "2.5:1"), ("attack", "30 ms"), ("release", "300 ms"), ("makeup", "3.5")]),
    ("Loud Valve Master", &[("threshold", "-28"), ("ratio", "4.0:1"), ("attack", "10 ms"), ("release", "150 ms"), ("makeup", "10")]),
    ("Dual Mono Drums", &[("threshold", "-22"), ("ratio", "3.0:1"), ("attack", "5 ms"), ("release", "80 ms"), ("makeup", "4"), ("link", "0")]),
    ("Bass-Free Glue", &[("threshold", "-24"), ("ratio", "3.0:1"), ("attack", "20 ms"), ("release", "200 ms"), ("makeup", "4"), ("hpf", "200 Hz")]),
    ("Wide Sides", &[("threshold", "-24"), ("ratio", "3.0:1"), ("attack", "15 ms"), ("release", "180 ms"), ("makeup", "4"), ("matrix", "Mid/Side"), ("link", "0")]),
    ("Mid/Side Master", &[("threshold", "-18"), ("ratio", "2.0:1"), ("attack", "25 ms"), ("release", "250 ms"), ("makeup", "2.5"), ("matrix", "Mid/Side")]),
    ("Fast Transient", &[("threshold", "-26"), ("ratio", "4.0:1"), ("attack", "1 ms"), ("release", "60 ms"), ("makeup", "7")]),
    ("Slow Valve", &[("threshold", "-22"), ("ratio", "2.5:1"), ("attack", "80 ms"), ("release", "800 ms"), ("makeup", "3.5")]),
    ("Loud and Thick", &[("threshold", "-30"), ("ratio", "6.0:1"), ("attack", "5 ms"), ("release", "250 ms"), ("makeup", "10.5")]),
    ("Light Touch", &[("threshold", "-14"), ("ratio", "1.4:1"), ("attack", "40 ms"), ("release", "120 ms"), ("makeup", "1"), ("link", "60")]),
    ("Slow Bass Tuck", &[("threshold", "-16"), ("ratio", "2.0:1"), ("attack", "60 ms"), ("release", "500 ms"), ("makeup", "2"), ("hpf", "150 Hz"), ("link", "70")]),
];

// ------------------------------------------------------------------------------------------------------- the window

const IN_LO: f32 = -60.0;
const IN_SPAN: f32 = 60.0;
const OUT_LO: f32 = -60.0;
const OUT_SPAN: f32 = 72.0;

/// The square of the transfer picture, with room for the axis numbers below and to the left.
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

/// The softness of the valve's onset, in dB: how far above the threshold the ratio takes to reach its hold.
const SOFT: f32 = 1.5;

/// By how many dB a level is turned down. Above the threshold the ratio begins at 1:1 and climbs towards `ratio`.
fn tube_reduction_db(level_db: f32, threshold: f32, ratio: f32) -> f32 {
    let ratio = ratio.clamp(1.0, 20.0);
    if ratio <= 1.000_1 { return 0.0; }
    let over = level_db - threshold;
    if over <= 0.0 { return 0.0; }
    let slope = 1.0 - 1.0 / ratio;
    (slope * (over - SOFT * (1.0 - (-over / SOFT).exp()))).clamp(0.0, 48.0)
}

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

/// What comes out, in dB, for a level the detector reads and the reduction and makeup in force, ceiling included.
fn out_from_detector(level_db: f32, reduction_db: f32, makeup_db: f32) -> f32 {
    let lin = 10f32.powf((level_db - reduction_db + makeup_db) / 20.0);
    20.0 * soft_ceiling(lin).max(1e-9).log10()
}

/// What comes out for a level that goes in, in dB, with the makeup included.
fn tube_out_db(level_db: f32, threshold: f32, ratio: f32, makeup_db: f32) -> f32 {
    out_from_detector(level_db, tube_reduction_db(level_db, threshold, ratio), makeup_db)
}

/// The ratio that puts the curve at `wanted` dB out for an input at 0 dBFS; used when the dot is dragged.
fn ratio_for(threshold: f32, makeup_db: f32, wanted: f32) -> f32 {
    let target = makeup_db - wanted;
    if target <= 0.0 { return 1.0; }
    let (mut lo, mut hi) = (1.0f32, 10.0f32);
    if tube_reduction_db(0.0, threshold, hi) <= target { return hi; }
    for _ in 0..32 {
        let mid = 0.5 * (lo + hi);
        if tube_reduction_db(0.0, threshold, mid) < target { lo = mid; } else { hi = mid; }
    }
    0.5 * (lo + hi)
}

const T_HANDLE: i32 = 1;
const R_HANDLE: i32 = 2;

fn act(a: &mut AqAct) {
    let g = graph(a.plot);
    let model = a.model;
    let value = |k: usize| PARAMS[k].value(model.plain(PARAMS[k].id).round() as i32);
    let (thr, ratio, makeup) = (value(P_THR), value(P_RATIO), value(P_MAKEUP));
    let t_at = (gx(g, thr.clamp(IN_LO, 0.0)), gy(g, tube_out_db(thr, thr, ratio, makeup)));
    let r_at = (gx(g, 0.0), gy(g, tube_out_db(0.0, thr, ratio, makeup)));
    let near = |p: (f32, f32)| (p.0 - a.x).hypot(p.1 - a.y);
    let (dt, dr) = (near(t_at), near(r_at));
    match a.mouse {
        AqMouse::Press { double } => {
            *a.hand = [-1; 4];
            if dt.min(dr) < 16.0 {
                *a.hand = [if dt <= dr { T_HANDLE } else { R_HANDLE }, 0, 0, 0];
            } else if a.x > g.x - 6.0 && a.x < g.right() + 6.0 && a.y > g.y - 6.0 && a.y < g.bottom() + 6.0 {
                // Anywhere else on the picture: the nearest edge wins, so a drag is always a gesture.
                *a.hand = [if dt <= dr { T_HANDLE } else { R_HANDLE }, 0, 0, 0];
            }
            let _ = double;
        }
        AqMouse::Drag => match *a.hand {
            [T_HANDLE, ..] => {
                a.set.push((PARAMS[P_THR].id, step(P_THR, gin(g, a.x).clamp(-40.0, 0.0))));
            }
            [R_HANDLE, ..] => {
                let wanted = gout(g, a.y).clamp(-48.0, 12.0);
                a.set.push((PARAMS[P_RATIO].id, step(P_RATIO, ratio_for(thr, makeup, wanted))));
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
    let (accent, secondary, white) = (p.ink(p.accent), p.ink(p.secondary), Color::rgb(0xffffff));
    let dark = Color::rgb(0x0a0c10);
    let bypass = p.bypassed;
    let model = p.model;
    let value = |k: usize| PARAMS[k].value(model.plain(PARAMS[k].id).round() as i32);
    let text = |k: usize| PARAMS[k].text(model.plain(PARAMS[k].id).round() as i32);
    let (thr, ratio, makeup) = (value(P_THR), value(P_RATIO), value(P_MAKEUP));

    p.c.fill_rrect(p.plot, 6.0, dark.with_alpha(150));

    // Grid and numbers.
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

    // Unity line, curve and the area between them (how far the sound is from what came in).
    p.c.line(gx(g, IN_LO), gy(g, IN_LO), gx(g, 0.0), gy(g, 0.0), 1.0, white.with_alpha(46));
    let points: Vec<(f32, f32)> = (0..=120)
        .map(|i| {
            let db = IN_LO + IN_SPAN * i as f32 / 120.0;
            (gx(g, db), gy(g, tube_out_db(db, thr, ratio, makeup)))
        })
        .collect();
    let mut area = points.clone();
    area.push((gx(g, 0.0), gy(g, 0.0)));
    area.push((gx(g, IN_LO), gy(g, IN_LO)));
    p.c.fill_polygon(&area, accent.with_alpha(if bypass { 10 } else { 26 }));
    p.c.polyline(&points, 2.2, accent);

    // Handles: T bends the curve at the threshold, R sets the slope at the top of the scale.
    let t_at = (gx(g, thr.clamp(IN_LO, 0.0)), gy(g, tube_out_db(thr, thr, ratio, makeup)));
    let r_at = (gx(g, 0.0), gy(g, tube_out_db(0.0, thr, ratio, makeup)));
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

    // The ball: the level the detector reads now and what comes out of the curve now.
    let live = p.telemetry.curve(1);
    let (level, red, now_makeup) = (live[0], live[1], live[2]);
    let ball = if level.is_finite() && red.is_finite() && now_makeup.is_finite() {
        let lv = level.clamp(IN_LO, 0.0);
        let out = out_from_detector(level, red, now_makeup).clamp(OUT_LO, OUT_LO + OUT_SPAN);
        Some((gx(g, lv), gy(g, out), gy(g, lv)))
    } else {
        None
    };
    if let Some((bx, by, diag)) = ball {
        if !bypass && (diag - by).abs() > 0.5 {
            p.c.line(bx, diag, bx, by, 1.6, secondary.with_alpha(170));
        }
        p.c.fill_circle(bx, by, 5.6, Color::rgb(0x0b0d11).with_alpha(230));
        p.c.fill_circle(bx, by, 4.2, if bypass { white.with_alpha(120) } else { white });
        p.c.stroke_circle(bx, by, 6.2, 1.2, accent.with_alpha(if bypass { 70 } else { 220 }));
    }

    // Right panel: what the detector hears, what comes out, how much is taken, and the two settings.
    let side = Rect::new(g.right() + 24.0, p.plot.y + 8.0, p.plot.right() - g.right() - 32.0, p.plot.h - 16.0);
    let y0 = side.y;
    p.c.line(side.x - 10.0, side.y + 4.0, side.x - 10.0, side.bottom() - 4.0, 1.0, white.with_alpha(14));
    let col = side.w / 3.0;
    let gr = if red.is_finite() { red.max(0.0) } else { f32::NAN };
    let lv = if level.is_finite() { level } else { f32::NAN };
    let out_db = if lv.is_finite() && gr.is_finite() && now_makeup.is_finite() { out_from_detector(lv, gr, now_makeup) } else { f32::NAN };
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
    let body = machine::VALVE_COMP.within(Rect::new(side.x - 6.0, y0 + 52.0, side.w + 10.0, side.bottom() - y0 - 50.0), 0.0);
    machine::VALVE_COMP.add(p.c, body, if bypass { 0.35 } else { 1.0 });
    if !bypass && lv.is_finite() { machine::VALVE_COMP.glow(p.c, body, 0.7 * ((lv + 50.0) / 50.0).clamp(0.0, 1.0)); }
    machine::VALVE_DIAL.lean(p.c, body, machine::taken(gr, 20.0));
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

pub struct TubeComp {
    rate: f32,
    fresh: bool,
    /// Linear makeup gain and the mid/side mix weight, both gliding so a knob or preset never jumps.
    makeup: f32,
    matrix: f32,
    /// One-pole low-pass states of the sidechain high-pass, for left and right.
    lp: [f32; 2],
    /// Half-cycle peak detectors: stereo left/right and mid/side.
    env: [[PeakEnv; 2]; 2],
    /// Gain reduction in dB, per channel, for the stereo and the mid/side paths.
    red: [[f32; 2]; 2],
    /// What the picture shows: the detected level, the reduction and the makeup now in force.
    shown: [f32; 3],
}

impl AqEffect for TubeComp {
    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1_000.0 { rate } else { 48_000.0 };
        TubeComp {
            rate,
            fresh: true,
            makeup: 1.0,
            matrix: 0.0,
            lp: [0.0; 2],
            env: Default::default(),
            red: Default::default(),
            shown: [f32::NAN; 3],
        }
    }

    fn reset(&mut self) {
        self.fresh = true;
        self.lp = [0.0; 2];
        self.env = Default::default();
        self.red = Default::default();
        self.shown = [f32::NAN; 3];
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let rate = self.rate;
        let thr = p.f(P_THR);
        let ratio = p.f(P_RATIO).clamp(1.0, 10.0);
        let attack = p.f(P_ATTACK).max(0.01);
        let release = p.f(P_RELEASE).max(0.5);
        let makeup_db = p.f(P_MAKEUP);
        let link = (p.f(P_LINK) / 100.0).clamp(0.0, 1.0);
        let hpf_on = p.i(P_HPF) > 0;
        let hpf_hz = if hpf_on { p.f(P_HPF).clamp(10.0, 2_000.0) } else { 0.0 };
        let matrix = if p.i(P_MATRIX) != 0 { 1.0 } else { 0.0 };

        let ca = 1.0 - (-1.0 / (attack * 0.001 * rate)).exp();
        let cr = 1.0 - (-1.0 / (release * 0.001 * rate)).exp();
        // The sidechain high-pass is a one-pole low-pass taken away from the sound.
        let hpf_a = if hpf_on { 1.0 - (-std::f32::consts::TAU * hpf_hz / rate).exp() } else { 0.0 };
        let makeup_to = 10f32.powf(makeup_db / 20.0);
        let glide = 1.0 - (-1.0 / (0.008 * rate)).exp();
        let matrix_glide = 1.0 - (-1.0 / (0.006 * rate)).exp();
        if self.fresh {
            self.makeup = makeup_to;
            self.matrix = matrix;
            self.fresh = false;
        }

        let n = left.len().min(right.len());
        let mut in_peak = 0.0f32;
        let mut out_peak = 0.0f32;
        let mut most = 0.0f32;
        for i in 0..n {
            let x = [clean(left[i]), clean(right[i])];
            in_peak = in_peak.max(x[0].abs()).max(x[1].abs());

            // The detector sees the sound through the sidechain high-pass.
            let mut d = x;
            if hpf_on {
                for c in 0..2 {
                    self.lp[c] += (x[c] - self.lp[c]) * hpf_a;
                    d[c] = x[c] - self.lp[c];
                }
            } else {
                self.lp = [0.0; 2];
            }

            // Stereo ears and mid/side ears, each with its own half-cycle peaks.
            let dm = 0.5 * (d[0] + d[1]);
            let ds = 0.5 * (d[0] - d[1]);
            let e_st = [self.env[0][0].next(d[0]), self.env[0][1].next(d[1])];
            let e_ms = [self.env[1][0].next(dm), self.env[1][1].next(ds)];
            let lv_st = [level_db(e_st[0]), level_db(e_st[1])];
            let lv_ms = [level_db(e_ms[0]), level_db(e_ms[1])];

            // The static curve at each ear, then link moves them towards what the louder side asks for.
            let shared_st = tube_reduction_db(level_db(e_st[0].max(e_st[1])), thr, ratio);
            let shared_ms = tube_reduction_db(level_db(e_ms[0].max(e_ms[1])), thr, ratio);
            let want_st = [0, 1].map(|c| link * shared_st + (1.0 - link) * tube_reduction_db(lv_st[c], thr, ratio));
            let want_ms = [0, 1].map(|c| link * shared_ms + (1.0 - link) * tube_reduction_db(lv_ms[c], thr, ratio));

            // Attack when the reduction grows, release when it lets go; one pole in dB.
            for c in 0..2 {
                let r = &mut self.red[0][c];
                let w = want_st[c];
                *r += (w - *r) * if w > *r { ca } else { cr };
                let r = &mut self.red[1][c];
                let w = want_ms[c];
                *r += (w - *r) * if w > *r { ca } else { cr };
            }

            self.makeup += (makeup_to - self.makeup) * glide;
            self.matrix += (matrix - self.matrix) * matrix_glide;
            let mk = self.makeup;

            // Left/right path.
            let gs = [mk * 10f32.powf(-self.red[0][0] / 20.0), mk * 10f32.powf(-self.red[0][1] / 20.0)];
            let st = [x[0] * gs[0], x[1] * gs[1]];
            // Mid/side path: the matrix goes in and comes back out around the two gains.
            let gm = mk * 10f32.powf(-self.red[1][0] / 20.0);
            let gd = mk * 10f32.powf(-self.red[1][1] / 20.0);
            let m = 0.5 * (x[0] + x[1]);
            let s = 0.5 * (x[0] - x[1]);
            let ms = [m * gm + s * gd, m * gm - s * gd];

            let w = self.matrix.clamp(0.0, 1.0);
            let y = [st[0] * (1.0 - w) + ms[0] * w, st[1] * (1.0 - w) + ms[1] * w];
            let y = [clean(soft_ceiling(y[0])), clean(soft_ceiling(y[1]))];
            left[i] = y[0];
            right[i] = y[1];
            out_peak = out_peak.max(y[0].abs()).max(y[1].abs());

            // What the picture and the reduction badge read: the active domain at the end of the block.
            let (lvl, red) = if w >= 0.5 {
                (level_db(e_ms[0].max(e_ms[1])), self.red[1][0].max(self.red[1][1]))
            } else {
                (level_db(e_st[0].max(e_st[1])), self.red[0][0].max(self.red[0][1]))
            };
            most = most.max(red);
            self.shown = [lvl, red, 20.0 * self.makeup.max(1e-6).log10()];
        }
        cx.telemetry.meter(out_peak, out_peak);
        cx.telemetry.reduction(most);
        cx.telemetry.curve(1, &self.shown);
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-tube-comp";
    const VST3_ID: [u8; 16] = [0x1d, 0x69, 0x5c, 0x04, 0xd7, 0x77, 0x1b, 0x39, 0xf2, 0x71, 0x23, 0xf7, 0xfb, 0xcb, 0xb5, 0xca];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Compressor,
        aq_suite::nih_plug::prelude::ClapFeature::Mastering,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Dynamics,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Mastering,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = TubeComp;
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
        run_effect::<TubeComp>(RATE, &PARAMS, &s, &input, block, None)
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

    #[test]
    fn gate1_tube_comp() {
        let profile = FxProfile { tail_s: 0.3, max_peak: 8.0, opens_flat: true, ..FxProfile::BASE };
        audit_effect::<TubeComp>("AQ Tube Comp", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn the_open_preset_is_the_sound_that_came_in() {
        let input = song(RATE, 48_000);
        let out = render(&[], input.clone(), 256);
        for k in 0..input.l.len() {
            assert_eq!(out.l[k], input.l[k], "left differs at {k}");
            assert_eq!(out.r[k], input.r[k], "right differs at {k}");
        }
        // Ratio 1:1 is transparent everywhere, threshold and makeup included.
        let loud = &[("threshold", "-40"), ("ratio", "1.0:1"), ("makeup", "0")];
        let out = render(loud, input.clone(), 256);
        assert!(null_db(&out.l, &input.l).max(null_db(&out.r, &input.r)) < -120.0);
    }

    #[test]
    fn the_ratio_grows_with_the_level_and_reaches_its_setting() {
        let t = -30.0f32;
        let r = 6.0f32;
        let settings = &[("threshold", "-30"), ("ratio", "6.0:1"), ("attack", "2 ms"), ("release", "50 ms")];
        let over = [2.0f32, 6.0, 12.0, 24.0];
        let mut measured = [0.0f64; 4];
        for (k, o) in over.iter().enumerate() {
            let amp = 10f32.powf((t + o) / 20.0);
            let (gl, _) = gain(settings, 1_000.0, amp, amp);
            measured[k] = -gl;
            let want = f64::from(tube_reduction_db(20.0 * amp.log10(), t, r));
            assert!((measured[k] - want).abs() < 0.15, "over +{o} dB: measured {:.2}, static {want:.2}", measured[k]);
        }
        // The ratio between two input levels is how much louder the input got over how much louder the output got.
        let out_db = |k: usize| over[k] as f64 - measured[k];
        let ratio = |i: usize, j: usize| (over[j] as f64 - over[i] as f64) / (out_db(j) - out_db(i));
        let (r_low, r_mid, r_high) = (ratio(0, 1), ratio(1, 2), ratio(2, 3));
        assert!(r_low < r_mid && r_mid < r_high, "ratios {r_low:.2}, {r_mid:.2}, {r_high:.2}");
        assert!((r_high / 6.0 - 1.0).abs() < 0.05, "high-level ratio {r_high:.2} vs 6:1");
        // At the threshold the ratio is still near 1:1, which is the point of a valve curve.
        assert!(tube_reduction_db(t + 0.5, t, r) < 0.15);
    }

    #[test]
    fn the_threshold_holds_what_is_below_it_and_the_ratio_takes_what_is_over() {
        let t = -30.0f32;
        for (ratio_text, r) in [("2.0:1", 2.0f32), ("4.0:1", 4.0), ("8.0:1", 8.0)] {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("threshold", "-30"), ("ratio", ratio_text), ("attack", "2 ms"), ("release", "50 ms")]));
            for below in [-8.0f32, -1.0] {
                let amp = 10f32.powf((t + below) / 20.0);
                let (gl, gr) = gain(settings, 1_000.0, amp, amp);
                assert!(gl.abs() < 0.05 && gr.abs() < 0.05, "{ratio_text} at T{below}: {gl:.3}/{gr:.3} dB");
            }
            for over in [6.0f32, 12.0, 24.0] {
                let amp = 10f32.powf((t + over) / 20.0);
                let (gl, _) = gain(settings, 1_000.0, amp, amp);
                let want = f64::from(tube_reduction_db(t + over, t, r));
                assert!((gl + want).abs() < 0.2, "{ratio_text} at T+{over}: {gl:.2} dB, static -{want:.2} dB");
            }
        }
    }

    #[test]
    fn attack_and_release_are_the_times_they_say() {
        // One period of 1 kHz at 48 kHz is 48 samples; every window of 48 samples covers a whole cycle.
        let window = 48usize;
        let peaks = |out: &[f32]| -> Vec<f32> { out.chunks_exact(window).map(|c| c.iter().fold(0.0f32, |m, v| m.max(v.abs()))).collect() };
        let attack_time = |attack: &'static str, amp: f32, tau_ms: f32| {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("threshold", "-30"), ("ratio", "4.0:1"), ("attack", attack), ("release", "400 ms")]));
            let out = render(settings, Stereo::from_mono(sine(1_000.0, amp, 48_000, RATE)), 128);
            let target = tube_reduction_db(20.0 * amp.log10(), -30.0, 4.0);
            let env = peaks(&out.l);
            let red = |peak: f32| -20.0 * (peak / amp).max(1e-9).log10();
            let hit = env.iter().position(|p| red(*p) >= 0.632 * target).expect("attack never arrived");
            let ms = (hit * window) as f32 / RATE * 1000.0;
            assert!((ms / tau_ms - 1.0).abs() < 0.12, "{attack}: {ms:.2} ms to 63% of {target:.2} dB (want {tau_ms})");
        };
        attack_time("30 ms", 0.5, 30.0);
        attack_time("5 ms", 0.5, 5.0);

        let release_time = |release: &'static str, tau_ms: f32| {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("threshold", "-30"), ("ratio", "4.0:1"), ("attack", "5 ms"), ("release", release)]));
            let switch = 24_000usize;
            let loud = sine(1_000.0, 0.5, switch, RATE);
            let probe = sine(1_000.0, 0.001, 48_000, RATE);
            let mut l = loud;
            l.extend_from_slice(&probe);
            let out = render(settings, Stereo::from_mono(l), 128);
            let target = tube_reduction_db(20.0 * 0.5f32.log10(), -30.0, 4.0);
            let env = peaks(&out.l[..]);
            let red = |peak: f32| 20.0 * (0.001f32 / peak.max(1e-9)).log10();
            let start = switch / window;
            let settled = -20.0 * (env[start - 1] / 0.5).max(1e-9).log10();
            assert!((settled - target).abs() < 0.3, "{release}: settled reduction {settled:.2} vs {target:.2}");
            let hit = (start..env.len()).find(|k| red(env[*k]) <= 0.368 * target).expect("release never fell");
            let ms = ((hit - start) * window) as f32 / RATE * 1000.0;
            assert!((ms / tau_ms - 1.0).abs() < 0.15, "{release}: {ms:.2} ms to 37% (want {tau_ms})");
        };
        release_time("120 ms", 120.0);
        release_time("40 ms", 40.0);
    }

    #[test]
    fn makeup_is_the_gain_it_says() {
        // Under the threshold there is only makeup.
        let amp = 0.05f32;
        let quiet = Stereo::from_mono(sine(1_000.0, amp, 48_000, RATE));
        for makeup in ["0", "3", "9"] {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("threshold", "-20"), ("ratio", "4.0:1"), ("makeup", makeup)]));
            let out = render(settings, quiet.clone(), 256);
            let got = 20.0 * (level_at(&out.l[24_000..], 1_000.0, RATE) / f64::from(amp)).log10();
            let want = makeup.parse::<f64>().unwrap();
            assert!((got - want).abs() < 0.03, "makeup {makeup}: {got:.3} dB");
        }
        // On a loud tone the makeup comes on top of the reduction.
        let loud = Stereo::from_mono(sine(1_000.0, 0.5, 72_000, RATE));
        let base = &[("threshold", "-30"), ("ratio", "4.0:1"), ("attack", "5 ms"), ("release", "100 ms")];
        let with = &[("threshold", "-30"), ("ratio", "4.0:1"), ("attack", "5 ms"), ("release", "100 ms"), ("makeup", "6")];
        let a = render(base, loud.clone(), 256);
        let b = render(with, loud, 256);
        let d = 20.0 * (level_at(&b.l[36_000..], 1_000.0, RATE) / level_at(&a.l[36_000..], 1_000.0, RATE)).log10();
        assert!((d - 6.0).abs() < 0.05, "makeup on compression: {d:.3} dB");
    }

    #[test]
    fn linked_moves_together_and_dual_mono_is_apart() {
        let t = -30.0f32;
        let r = 4.0f32;
        let red_l = f64::from(tube_reduction_db(20.0 * 0.5f32.log10(), t, r));
        let base = |link: &'static str| -> &'static [(&'static str, &'static str)] {
            Box::leak(Box::new([("threshold", "-30"), ("ratio", "4.0:1"), ("attack", "5 ms"), ("release", "100 ms"), ("link", link)]))
        };
        // A loud 1 kHz left and a quiet 500 Hz right.
        let (l, rl) = gain(base("100"), 1_000.0, 0.5, 0.02);
        assert!((l + red_l).abs() < 0.25 && (rl + red_l).abs() < 0.25, "linked: {l:.2}/{rl:.2} dB, want -{red_l:.2}");
        let (l, rr) = gain(base("0"), 1_000.0, 0.5, 0.02);
        assert!((l + red_l).abs() < 0.25, "dual left: {l:.2} dB");
        assert!(rr.abs() < 0.05, "dual right should be free: {rr:.2} dB");
        // Halfway: the right shares half of the left side's reduction.
        let (_, half_r) = gain(base("50"), 1_000.0, 0.5, 0.02);
        assert!((half_r + 0.5 * red_l).abs() < 0.35, "half link right: {half_r:.2} dB");
    }

    #[test]
    fn the_sidechain_high_pass_keeps_the_lows_out_of_the_detector() {
        let t = -30.0f32;
        let r = 4.0f32;
        let hz = 60.0f64;
        let amp = 0.3f32;
        let level = 20.0 * amp.log10();
        let red_without = f64::from(tube_reduction_db(level, t, r));
        let (g0, _) = gain(&[("threshold", "-30"), ("ratio", "4.0:1"), ("attack", "5 ms"), ("release", "100 ms")], hz, amp, amp);
        assert!((g0 + red_without).abs() < 0.3, "no HPF: {g0:.2}, want -{red_without:.2}");
        // With the sidechain high-pass at 300 Hz the 60 Hz detector is attenuated by a one-pole response.
        let s = steps(&[("hpf", "300 Hz")]);
        let fc = PARAMS[P_HPF].value(s[P_HPF]) as f64;
        let w = TAU * hz / f64::from(RATE);
        let a = 1.0 - (-TAU * fc / f64::from(RATE)).exp();
        // |H_hp| = |1 - a / (1 - c e^{-jw})| with c = 1 - a, for the one-pole high-pass.
        let c = 1.0 - a;
        let (br, bi) = (1.0 - c * w.cos(), c * w.sin());
        let h_re = 1.0 - a * br / (br * br + bi * bi);
        let h_im = a * bi / (br * br + bi * bi);
        let h_db = 20.0 * h_re.hypot(h_im).max(1e-12).log10();
        let red_hpf = f64::from(tube_reduction_db(level + h_db as f32, t, r));
        let settings: &'static [(&str, &str)] = Box::leak(Box::new([("threshold", "-30"), ("ratio", "4.0:1"), ("attack", "5 ms"), ("release", "100 ms"), ("hpf", "300 Hz")]));
        let (g, _) = gain(settings, hz, amp, amp);
        assert!((g + red_hpf).abs() < 0.5, "HPF 300 at 60 Hz: {g:.2} dB, predicted -{red_hpf:.2} dB (HPF {h_db:.1} dB)");
        assert!(red_hpf < red_without - 5.0, "HPF should take most of the low end out: {red_hpf:.2} vs {red_without:.2}");
        // A 2 kHz tone passes the same filter almost untouched.
        let hi_level = 20.0 * 0.3f32.log10();
        let (high, _) = gain(settings, 2_000.0, 0.3, 0.3);
        let want_hi = f64::from(tube_reduction_db(hi_level, t, r));
        assert!((high + want_hi).abs() < 0.6, "HPF 300 at 2 kHz: {high:.2}, want -{want_hi:.2}");
    }

    #[test]
    fn the_mid_side_matrix_does_what_it_says() {
        let t = -30.0f32;
        let r = 4.0f32;
        let red = |amp: f32| f64::from(tube_reduction_db(20.0 * amp.log10(), t, r));
        // 1:1 in mid/side reconstructs the sound exactly.
        let noise = Stereo { l: aq_suite::audit::white_noise(3, 0.3, 24_000), r: aq_suite::audit::white_noise(5, 0.3, 24_000) };
        let out = render(&[("ratio", "1.0:1"), ("matrix", "Mid/Side")], noise.clone(), 128);
        let worst = out.l.iter().zip(&noise.l).chain(out.r.iter().zip(&noise.r)).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
        assert!(worst < 1e-5, "mid/side 1:1 round trip error {worst}");

        // Hard-left material: stereo linked hears 0.5 (-6 dBFS), mid/side linked hears 0.25 (-12 dBFS).
        let left = &[("threshold", "-30"), ("ratio", "4.0:1"), ("attack", "5 ms"), ("release", "100 ms"), ("link", "100")];
        let ms = &[("threshold", "-30"), ("ratio", "4.0:1"), ("attack", "5 ms"), ("release", "100 ms"), ("link", "100"), ("matrix", "Mid/Side")];
        let (g_st, _) = gain(left, 1_000.0, 0.5, 0.0);
        let (g_ms, _) = gain(ms, 1_000.0, 0.5, 0.0);
        assert!((g_st + red(0.5)).abs() < 0.25, "stereo linked hard left: {g_st:.2}, want -{:.2}", red(0.5));
        assert!((g_ms + red(0.25)).abs() < 0.25, "mid/side linked hard left: {g_ms:.2}, want -{:.2}", red(0.25));
        assert!((g_st - g_ms).abs() > 3.0, "matrix should change hard-left compression: {g_st:.2} vs {g_ms:.2}");

        // Dual mono in stereo vs mid/side on an off-centre stereo pair: the mid/side gains follow M and S.
        let frames = 72_000;
        let input = Stereo { l: sine(1_000.0, 0.4, frames, RATE), r: sine(1_000.0, 0.1, frames, RATE) };
        let stereo_dual = &[("threshold", "-30"), ("ratio", "4.0:1"), ("attack", "5 ms"), ("release", "100 ms"), ("link", "0")];
        let ms_dual = &[("threshold", "-30"), ("ratio", "4.0:1"), ("attack", "5 ms"), ("release", "100 ms"), ("link", "0"), ("matrix", "Mid/Side")];
        let a = render(stereo_dual, input.clone(), 256);
        let la = level_at(&a.l[36_000..], 1_000.0, RATE) / 0.4;
        let ra = level_at(&a.r[36_000..], 1_000.0, RATE) / 0.1;
        assert!((20.0 * la.log10() + red(0.4)).abs() < 0.25, "stereo dual L {}", 20.0 * la.log10());
        assert!((20.0 * ra.log10() + red(0.1)).abs() < 0.25, "stereo dual R {}", 20.0 * ra.log10());
        let b = render(ms_dual, input, 256);
        let gm = 10f64.powf(-red(0.25) / 20.0);
        let gs = 10f64.powf(-red(0.15) / 20.0);
        let want_l = 0.25 * gm + 0.15 * gs;
        let want_r = 0.25 * gm - 0.15 * gs;
        let got_l = level_at(&b.l[36_000..], 1_000.0, RATE);
        let got_r = level_at(&b.r[36_000..], 1_000.0, RATE);
        assert!((got_l - want_l).abs() < 0.01, "mid/side dual L: {got_l:.4} vs {want_l:.4}");
        assert!((got_r - want_r).abs() < 0.01, "mid/side dual R: {got_r:.4} vs {want_r:.4}");
    }

    #[test]
    fn no_preset_goes_over_full_scale_on_a_song_at_any_rate_or_block() {
        let presets = resolve_params(&PARAMS, PRESETS);
        for (rate, blocks) in [(44_100.0f32, &[64usize, 2048][..]), (48_000.0, &[1, 7, 64, 2048][..]), (96_000.0, &[64, 2048][..]), (192_000.0, &[64, 2048][..])] {
            let input = song(rate, (4.0 * rate) as usize);
            let hot = Stereo { l: input.l.iter().map(|x| x * 4.0).collect(), r: input.r.iter().map(|x| x * 4.0).collect() };
            for block in blocks {
                for p in &presets {
                    let out = run_effect::<TubeComp>(rate, &PARAMS, &p.steps, &input, *block, None);
                    let peak = 20.0 * out.l.iter().chain(&out.r).fold(1e-9f32, |m, x| m.max(x.abs())).log10();
                    assert!(peak <= 0.0, "preset {:?} at {rate} Hz block {block}: peak {peak:+.2} dBFS", p.name);
                    assert!(out.l.iter().chain(&out.r).all(|x| x.is_finite()), "preset {:?}: non-finite", p.name);
                    // Even four times hotter than a normal song, the ceiling holds under full scale.
                    let out = run_effect::<TubeComp>(rate, &PARAMS, &p.steps, &hot, *block, None);
                    let peak = out.l.iter().chain(&out.r).fold(0.0f32, |m, x| m.max(x.abs()));
                    assert!(peak <= LIMIT_TOP + 1e-5 && peak < 1.0, "preset {:?} at {rate} Hz block {block} on a hot song: peak {peak:.4}", p.name);
                }
            }
        }
    }

    #[test]
    fn the_ceiling_is_out_of_the_way_below_it() {
        // A sine whose peak stays under the knee comes out untouched by the ceiling.
        let amp = 0.8f32;
        assert!((soft_ceiling(amp) - amp).abs() == 0.0);
        // A huge signal is rounded, never over -0.2 dBFS.
        for x in [0.9f32, 1.0, 2.0, 8.0, 16.0] {
            let y = soft_ceiling(x);
            assert!(y > LIMIT_KNEE && y <= LIMIT_TOP && y < x, "soft_ceiling({x}) = {y}");
        }
        assert_eq!(soft_ceiling(-2.0), -soft_ceiling(2.0));
    }

    #[test]
    fn silence_in_silence_out_and_nothing_left_after_a_burst() {
        let dsp = steps(&[]);
        let zeros = vec![0.0f32; 16_000];
        let out = run_effect::<TubeComp>(RATE, &PARAMS, &dsp, &Stereo { l: zeros.clone(), r: zeros.clone() }, 256, None);
        assert!(out.l.iter().chain(&out.r).all(|x| *x == 0.0), "silence produced a sound");
        let mut burst = vec![0.0f32; 38_400];
        for (i, x) in burst[..16_000].iter_mut().enumerate() {
            *x = 0.7 * (i as f32 * 0.07).sin();
        }
        let out = run_effect::<TubeComp>(RATE, &PARAMS, &dsp, &Stereo { l: burst.clone(), r: burst }, 256, None);
        let tail = out.l[16_060..].iter().chain(&out.r[16_060..]).fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(tail == 0.0, "after the burst the output is not silent: {tail}");
    }

    #[test]
    fn moving_the_knobs_and_the_power_ring_do_not_click() {
        // Sweep threshold, ratio and makeup continuously while a smooth probe plays: no jump above the probe's own slope.
        let frames = 96_000usize;
        let probe = smooth_probe(frames);
        let natural = max_step(&probe);
        let mut out = probe.clone();
        let mut dsp = TubeComp::new(RATE);
        dsp.prepare(RATE);
        dsp.reset();
        let from = steps(&[("threshold", "-12"), ("ratio", "1.0:1"), ("makeup", "0")]);
        let to = steps(&[("threshold", "-30"), ("ratio", "6.0:1"), ("makeup", "8")]);
        let mut live = from.clone();
        for at in (0..frames).step_by(128) {
            let t = if at < frames / 2 { at as f32 / (frames / 2) as f32 } else { 1.0 - (at - frames / 2) as f32 / (frames / 2) as f32 };
            for k in [P_THR, P_RATIO, P_MAKEUP] {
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

        // The power ring through the real wrapper: bypass on and off mid-probe, no click either way.
        let frames = 48_000usize;
        let probe = smooth_probe(frames);
        let natural = max_step(&probe);
        let mut out = probe.clone();
        let mut core = aq_suite::runtime::AqFxCore::<Plugin>::new();
        core.prepare(RATE);
        let mut live = steps(&[("threshold", "-24"), ("ratio", "4.0:1"), ("attack", "10 ms"), ("release", "120 ms"), ("makeup", "5")]);
        for at in (0..frames).step_by(128) {
            let power = if (16_000..32_000).contains(&at) { 1 } else { 0 };
            live[0] = power;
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
        // Threshold handle: from -12 dB to -24 dB along the bottom.
        let (from, to) = ((gx(g, -12.0), gy(g, -12.0)), (gx(g, -24.0), gy(g, -24.0)));
        assert!(binding.editor.down(from.0, from.1, Btn::Left, mods, false, Some(&context)));
        for k in 1..=10 { binding.editor.moved(from.0 + (to.0 - from.0) * k as f32 / 10.0, from.1 + (to.1 - from.1) * k as f32 / 10.0); }
        binding.editor.up(Btn::Left, Some(&context));
        assert!((now(P_THR) + 24.0).abs() < 0.3, "threshold after drag: {}", now(P_THR));
        show();
        // Ratio dot: drag from the diagonal at 0 dBFS down to -8 dB at 0 dBFS.
        let thr = now(P_THR);
        let r_from = (gx(g, 0.0), gy(g, tube_out_db(0.0, thr, 1.0, 0.0)));
        let r_to = (gx(g, 0.0), gy(g, -8.0));
        assert!(binding.editor.down(r_from.0, r_from.1, Btn::Left, mods, false, Some(&context)));
        for k in 1..=10 { binding.editor.moved(r_from.0 + (r_to.0 - r_from.0) * k as f32 / 10.0, r_from.1 + (r_to.1 - r_from.1) * k as f32 / 10.0); }
        binding.editor.up(Btn::Left, Some(&context));
        let want = ratio_for(thr, 0.0, -8.0);
        let want_step = step(P_RATIO, want);
        assert_eq!(binding.params.v(P_RATIO), want_step, "ratio after drag: {:.3} (want {want:.3})", now(P_RATIO));
        // Two drags, two gestures for the host, one begin/end each.
        let heard: Vec<usize> = host.0.iter().map(|n| n.load(std::sync::atomic::Ordering::Relaxed)).collect();
        assert!(heard[0] == 2 && heard[2] == 2 && heard[1] >= 16, "{heard:?}");
        // The wheel over the ratio dot fine-tunes it.
        show();
        let before = now(P_RATIO);
        assert!(binding.editor.wheel(r_to.0, r_to.1, 2.0) && now(P_RATIO) > before);
    }
}
