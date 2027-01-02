// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Expander: downward and upward expansion with look-ahead, hysteresis, ratio and a sidechain input.
//!
//! Expander curves, hysteresis and the look-ahead detector after Giannoulis, Massberg and Reiss, "Digital dynamic range
//! compressor design: a tutorial and analysis", JAES 60(6), 2012; threshold hysteresis of expanders and gates after
//! Zolzer, "DAFX: Digital Audio Effects", 2nd ed., Wiley, 2011; sidechain-fed gain cells after Self, "Small Signal
//! Audio Design", 3rd ed., Focal Press, 2020. The detector measures the peak of every half cycle, so a steady tone reads
//! its true amplitude and a stopped sound empties it at once.
//!
//! Down mode turns down what is below the threshold: `attenuation = (threshold + h/2 - level) * (ratio - 1)`, up to 48
//! dB. Up mode lifts what is above it: `boost = (level - (threshold - h/2)) * (up_ratio - 1)`, up to 12 dB. Both does
//! either on its own side of the threshold. `h` is the
//! Hysteresis: expansion starts when the level crosses the far edge of the band (threshold - h/2 downwards,
//! threshold + h/2 upwards) and is held until the level has crossed the near edge, so the gain stays put while the
//! sound hovers around the threshold instead of chattering. Attack is the time for the expansion (attenuation or
//! boost) to arrive; release is the time to return to unity. Look Ahead delays the audio by exactly the rounded
//! milliseconds of the setting while the detector hears the sound at once, and the reported latency is that delay. A
//! soft output ceiling starts at -1.2 dBFS and approaches -0.2 dBFS, so no setting or transient can go over full scale.

use aq_suite::core::{AqEffect, ParamView, ProcessCtx};
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::{TEXT_AXIS, TEXT_SECONDARY};
use aq_ui::control::{decibels, names, time, Scale};
use aq_ui::lemon_small_fx::view::{Hit, Target};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqMouse, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Font, Rect};

const P_MODE: usize = 1;
const P_THR: usize = 2;
const P_RATIO: usize = 3;
const P_UP: usize = 4;
const P_ATTACK: usize = 5;
const P_RELEASE: usize = 6;
const P_LOOK: usize = 7;
const P_HYST: usize = 8;
const P_KEY: usize = 9;

const fn ratio(id: &'static str, name: &'static str) -> Param {
    Param { id, name, scale: Scale::Even { min: 1.0, max: 6.0, steps: 50, digits: 1, unit: ":1", low: "" }, start: 0 }
}

const fn up_ratio(id: &'static str, name: &'static str) -> Param {
    Param { id, name, scale: Scale::Even { min: 1.0, max: 1.5, steps: 50, digits: 2, unit: ":1", low: "" }, start: 0 }
}

pub const PARAMS: [Param; 10] = [
    power("bypass"),
    names("mode", "Mode", &["Down", "Up", "Both"], 0),
    decibels("threshold", "Threshold", -60, 0, -30),
    ratio("ratio", "Ratio"),
    up_ratio("up_ratio", "Up Ratio"),
    time("attack", "Attack", 0.1, 200.0, 364), // 10 ms
    time("release", "Release", 5.0, 1500.0, 358), // 150 ms
    names("look", "Look Ahead", &["Off", "1 ms", "2 ms", "5 ms"], 0),
    decibels("hyst", "Steady", 0, 12, 0),
    names("key", "Key", &["Self", "Side"], 0),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("EXPANSION CURVE")
    .with_columns(8)
    .with_readouts(&[Readout::Nothing])
    .with_custom(draw)
    .with_tool(AqTool { params: &["threshold", "ratio", "up_ratio"], act });

aq_ui::aq_spec! {
    name: "AQ Expander",
    short: "Expander",
    about: "Downward and upward expander with look-ahead, hysteresis, ratio and sidechain input",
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
    ("Gentle Down", &[("threshold", "-19"), ("ratio", "1.8:1"), ("attack", "8 ms"), ("release", "180 ms"), ("hyst", "2")]),
    ("Noise Floor Down", &[("threshold", "-19"), ("ratio", "2.5:1"), ("attack", "1 ms"), ("release", "80 ms"), ("hyst", "3"), ("look", "1 ms")]),
    ("Tight Drums", &[("mode", "Both"), ("threshold", "-18"), ("ratio", "1.3:1"), ("up_ratio", "1.40:1"), ("attack", "5 ms"), ("release", "120 ms"), ("hyst", "2")]),
    ("Punch Bus", &[("mode", "Both"), ("threshold", "-19"), ("ratio", "1.4:1"), ("up_ratio", "1.45:1"), ("attack", "10 ms"), ("release", "200 ms"), ("hyst", "2")]),
    ("Dry Vocal", &[("threshold", "-18"), ("ratio", "2.2:1"), ("attack", "3 ms"), ("release", "100 ms"), ("hyst", "2"), ("look", "1 ms")]),
    ("Up Lift", &[("mode", "Up"), ("threshold", "-18"), ("up_ratio", "1.15:1"), ("attack", "10 ms"), ("release", "200 ms"), ("hyst", "2")]),
    ("Loud Up Punch", &[("mode", "Up"), ("threshold", "-16"), ("up_ratio", "1.25:1"), ("attack", "3 ms"), ("release", "120 ms"), ("hyst", "2")]),
    ("Clean Bus", &[("mode", "Both"), ("threshold", "-20"), ("ratio", "1.5:1"), ("up_ratio", "1.40:1"), ("attack", "30 ms"), ("release", "300 ms"), ("hyst", "4")]),
    ("Keyed Breath", &[("threshold", "-19"), ("ratio", "2.2:1"), ("attack", "2 ms"), ("release", "80 ms"), ("hyst", "2"), ("key", "Side")]),
    ("Gate Room", &[("threshold", "-17"), ("ratio", "3.0:1"), ("attack", "0.5 ms"), ("release", "60 ms"), ("hyst", "5"), ("look", "2 ms")]),
    ("Loud Up Expand", &[("mode", "Up"), ("threshold", "-22"), ("up_ratio", "1.4:1"), ("attack", "2 ms"), ("release", "100 ms"), ("hyst", "3"), ("look", "1 ms")]),
    ("Soft Up Ride", &[("mode", "Up"), ("threshold", "-12"), ("up_ratio", "1.15:1"), ("attack", "20 ms"), ("release", "300 ms"), ("hyst", "4")]),
    ("Fast Look Down", &[("threshold", "-20"), ("ratio", "1.8:1"), ("attack", "0.5 ms"), ("release", "50 ms"), ("hyst", "2"), ("look", "5 ms")]),
    ("Slow Down Ride", &[("mode", "Both"), ("threshold", "-17"), ("ratio", "1.6:1"), ("up_ratio", "1.30:1"), ("attack", "20 ms"), ("release", "250 ms"), ("hyst", "3")]),
    ("Up from Silence", &[("mode", "Up"), ("threshold", "-20"), ("up_ratio", "1.2:1"), ("attack", "1 ms"), ("release", "80 ms"), ("hyst", "2"), ("look", "2 ms")]),
];

// ------------------------------------------------------------------------------------------------------- the window

const IN_LO: f32 = -60.0;
const IN_SPAN: f32 = 60.0;
const OUT_LO: f32 = -72.0;
const OUT_SPAN: f32 = 84.0;
/// The deepest downward expansion, in dB.
const DOWN_RANGE: f32 = 48.0;
/// The highest upward lift, in dB.
const UP_MAX: f32 = 12.0;

const LOOK_MS: [f32; 4] = [0.0, 1.0, 2.0, 5.0];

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

/// Downward attenuation in dB, as the expanding branch sees it (positive number).
fn down_att(level_db: f32, threshold: f32, ratio: f32, hyst: f32) -> f32 {
    if ratio <= 1.000_1 { return 0.0; }
    let upper = threshold + 0.5 * hyst;
    let over = (upper - level_db).max(0.0);
    (over * (ratio - 1.0)).min(DOWN_RANGE)
}

/// Upward lift in dB, as the expanding branch sees it (positive number).
fn up_boost(level_db: f32, threshold: f32, up_ratio: f32, hyst: f32) -> f32 {
    if up_ratio <= 1.000_1 { return 0.0; }
    let lower = threshold - 0.5 * hyst;
    let under = (level_db - lower).max(0.0);
    (under * (up_ratio - 1.0)).min(UP_MAX)
}

/// The sound that comes out, in dB, for a detector level and a signed gain change (negative = turned down).
fn out_from_detector(level_db: f32, change_db: f32) -> f32 {
    let lin = 10f32.powf((level_db + change_db) / 20.0);
    20.0 * soft_ceiling(lin).max(1e-9).log10()
}

/// The downward branch, ceiling included.
fn down_out_db(level_db: f32, threshold: f32, ratio: f32, hyst: f32) -> f32 {
    out_from_detector(level_db, -down_att(level_db, threshold, ratio, hyst))
}

/// The upward branch, ceiling included.
fn up_out_db(level_db: f32, threshold: f32, up_ratio: f32, hyst: f32) -> f32 {
    out_from_detector(level_db, up_boost(level_db, threshold, up_ratio, hyst))
}

/// The static branch of one mode: 0 = Down, 1 = Up, 2 = Both (down below the threshold, up above it).
fn expand_out_db(level_db: f32, mode: i32, threshold: f32, ratio: f32, up_ratio: f32, hyst: f32) -> f32 {
    match mode {
        1 => up_out_db(level_db, threshold, up_ratio, hyst),
        2 => {
            if level_db < threshold { down_out_db(level_db, threshold, ratio, hyst) } else { up_out_db(level_db, threshold, up_ratio, hyst) }
        }
        _ => down_out_db(level_db, threshold, ratio, hyst),
    }
}

/// The upward ratio that puts the curve at `wanted` dB for the handle input; bisection on the monotonic curve.
fn up_ratio_for(threshold: f32, hyst: f32, x: f32, wanted: f32) -> f32 {
    if wanted <= up_out_db(x, threshold, 1.0, hyst) { return 1.0; }
    let (mut lo, mut hi) = (1.0f32, 1.5f32);
    if up_out_db(x, threshold, hi, hyst) <= wanted { return hi; }
    for _ in 0..32 {
        let mid = 0.5 * (lo + hi);
        if up_out_db(x, threshold, mid, hyst) < wanted { lo = mid; } else { hi = mid; }
    }
    0.5 * (lo + hi)
}

const T_HANDLE: i32 = 1;
const D_HANDLE: i32 = 2;
const U_HANDLE: i32 = 3;

fn act(a: &mut AqAct) {
    let g = graph(a.plot);
    let model = a.model;
    let value = |k: usize| PARAMS[k].value(model.plain(PARAMS[k].id).round() as i32);
    let mode = model.plain(PARAMS[P_MODE].id).round().clamp(0.0, 2.0) as i32;
    let (thr, ratio, ur, hyst) = (value(P_THR), value(P_RATIO), value(P_UP), value(P_HYST));
    let t_at = (gx(g, thr), gy(g, thr));
    let x_dn = (thr - 6.0).max(IN_LO);
    let x_up = (thr + 6.0).min(0.0);
    let d_at = (gx(g, x_dn), gy(g, down_out_db(x_dn, thr, ratio, hyst)));
    let u_at = (gx(g, x_up), gy(g, up_out_db(x_up, thr, ur, hyst)));
    let near = |p: (f32, f32)| (p.0 - a.x).hypot(p.1 - a.y);
    let (dt, dd, du) = (near(t_at), if mode == 1 { f32::MAX } else { near(d_at) }, if mode == 0 { f32::MAX } else { near(u_at) });
    match a.mouse {
        AqMouse::Press { double: _ } => {
            *a.hand = [-1; 4];
            if dt.min(dd).min(du) < 16.0 || (a.x > g.x - 6.0 && a.x < g.right() + 6.0 && a.y > g.y - 6.0 && a.y < g.bottom() + 6.0) {
                let kind = if dt <= dd && dt <= du { T_HANDLE } else if dd <= du { D_HANDLE } else { U_HANDLE };
                *a.hand = [kind, 0, 0, 0];
            }
        }
        AqMouse::Drag => match *a.hand {
            [T_HANDLE, ..] => {
                a.set.push((PARAMS[P_THR].id, step(P_THR, gin(g, a.x).clamp(-60.0, 0.0))));
            }
            [D_HANDLE, ..] => {
                let wanted = gout(g, a.y);
                let att = (x_dn - wanted).clamp(0.0, DOWN_RANGE + 6.0);
                let r = (1.0 + att / (6.0 + 0.5 * hyst)).clamp(1.0, 6.0);
                a.set.push((PARAMS[P_RATIO].id, step(P_RATIO, r)));
            }
            [U_HANDLE, ..] => {
                let wanted = gout(g, a.y);
                a.set.push((PARAMS[P_UP].id, step(P_UP, up_ratio_for(thr, hyst, x_up, wanted))));
            }
            _ => {}
        },
        AqMouse::Wheel(notches) => {
            if dd <= dt && dd <= du {
                a.set.push((PARAMS[P_RATIO].id, step(P_RATIO, (ratio + 0.25 * notches).clamp(1.0, 6.0))));
            } else if du <= dt {
                a.set.push((PARAMS[P_UP].id, step(P_UP, (ur + 0.02 * notches).clamp(1.0, 1.5))));
            } else {
                a.set.push((PARAMS[P_THR].id, step(P_THR, (thr + notches).clamp(-60.0, 0.0))));
            }
        }
        AqMouse::Release | AqMouse::Menu => {}
    }
}

/// One expansion branch with its shaded area; returns the polyline so the caller draws it on top.
fn paint_branch(p: &mut AqPaint, g: Rect, accent: Color, bypass: bool, f: &dyn Fn(f32) -> f32) -> Vec<(f32, f32)> {
    let points: Vec<(f32, f32)> = (0..=120)
        .map(|i| {
            let db = IN_LO + IN_SPAN * i as f32 / 120.0;
            (gx(g, db), gy(g, f(db)))
        })
        .collect();
    let mut area = points.clone();
    area.push((gx(g, 0.0), gy(g, 0.0)));
    area.push((gx(g, IN_LO), gy(g, IN_LO)));
    p.c.fill_polygon(&area, accent.with_alpha(if bypass { 10 } else { 26 }));
    points
}

fn draw(p: &mut AqPaint) {
    let g = graph(p.plot);
    let bypass = p.bypassed;
    let (accent, secondary, white) = (p.ink(p.accent), p.ink(p.secondary), Color::rgb(0xffffff));
    let dark = Color::rgb(0x0a0c10);
    let model = p.model;
    let value = |k: usize| PARAMS[k].value(model.plain(PARAMS[k].id).round() as i32);
    let text = |k: usize| PARAMS[k].text(model.plain(PARAMS[k].id).round() as i32);
    let mode = model.plain(PARAMS[P_MODE].id).round().clamp(0.0, 2.0) as i32;
    let (thr, ratio, ur, hyst) = (value(P_THR), value(P_RATIO), value(P_UP), value(P_HYST));

    p.c.fill_rrect(p.plot, 6.0, dark.with_alpha(150));

    // Shaded hysteresis band around the threshold.
    let (lower, upper) = (thr - 0.5 * hyst, thr + 0.5 * hyst);
    if hyst > 0.05 {
        let x0 = gx(g, lower.clamp(IN_LO, 0.0));
        let x1 = gx(g, upper.clamp(IN_LO, 0.0));
        if x1 > x0 + 1.0 { p.c.fill_rect(Rect::new(x0, g.y, x1 - x0, g.h), secondary.with_alpha(if bypass { 10 } else { 26 })); }
    }

    for db in [-60.0f32, -48.0, -36.0, -24.0, -12.0, 0.0] {
        let x = gx(g, db);
        p.c.line(x, g.y, x, g.bottom(), 1.0, white.with_alpha(if db == 0.0 || db == IN_LO { 28 } else { 10 }));
        p.c.text_center(Font::new(9), Rect::new(x - 12.0, g.bottom() + 3.0, 24.0, 12.0), TEXT_AXIS, &format!("{db:.0}"));
    }
    for db in [-60.0f32, -36.0, -12.0, 0.0, 12.0] {
        let y = gy(g, db);
        p.c.line(g.x, y, g.right(), y, 1.0, white.with_alpha(if db == 0.0 { 40 } else { 10 }));
        let label = if db > 0.0 { format!("+{db:.0}") } else { format!("{db:.0}") };
        p.c.text_right(Font::new(9), g.x - 5.0, y - 5.0, TEXT_AXIS, &label);
    }
    p.c.text_center(Font::new(9), Rect::new(g.x, g.bottom() + 16.0, g.w, 12.0), TEXT_AXIS, "INPUT dBFS");
    p.c.text(Font::new(9).bold(), g.x + 4.0, g.y + 2.0, TEXT_AXIS, "OUT");

    // Unity diagonal and the expansion branches of the selected mode.
    p.c.line(gx(g, IN_LO), gy(g, IN_LO), gx(g, 0.0), gy(g, 0.0), 1.0, white.with_alpha(46));
    if mode != 1 {
        let points = paint_branch(p, g, accent, bypass, &|db| down_out_db(db, thr, ratio, hyst));
        p.c.polyline(&points, 2.2, accent);
    }
    if mode != 0 {
        let points = paint_branch(p, g, accent, bypass, &|db| up_out_db(db, thr, ur, hyst));
        p.c.polyline(&points, 2.2, accent);
    }
    // The step across the hysteresis band: the level the expansion is held until.
    if hyst > 0.05 {
        if mode != 1 {
            let xe = gx(g, lower.clamp(IN_LO, 0.0));
            p.c.line(xe, gy(g, lower), xe, gy(g, down_out_db(lower, thr, ratio, hyst)), 1.4, secondary.with_alpha(180));
        }
        if mode != 0 {
            let xe = gx(g, upper.clamp(IN_LO, 0.0));
            p.c.line(xe, gy(g, upper), xe, gy(g, up_out_db(upper, thr, ur, hyst)), 1.4, secondary.with_alpha(180));
        }
    }

    // Handles: T on the diagonal, and the ratio (down) or up ratio (up) dot on the branch.
    let t_at = (gx(g, thr), gy(g, thr));
    let x_dn = (thr - 6.0).max(IN_LO);
    let x_up = (thr + 6.0).min(0.0);
    let d_at = (gx(g, x_dn), gy(g, down_out_db(x_dn, thr, ratio, hyst)));
    let u_at = (gx(g, x_up), gy(g, up_out_db(x_up, thr, ur, hyst)));
    let hot = |kind: i32, at: (f32, f32)| {
        p.hand.is_some_and(|h| h[0] == kind) || (p.hand.is_none() && p.mouse.is_some_and(|m| (m.0 - at.0).hypot(m.1 - at.1) < 16.0))
    };
    let mut handles = vec![(T_HANDLE, t_at, "T", PARAMS[P_THR].id)];
    if mode != 1 { handles.push((D_HANDLE, d_at, "D", PARAMS[P_RATIO].id)); }
    if mode != 0 { handles.push((U_HANDLE, u_at, "U", PARAMS[P_UP].id)); }
    for (kind, at, letter, id) in handles {
        let warm = hot(kind, at);
        if warm { p.c.fill_circle(at.0, at.1, 12.0, accent.with_alpha(60)); }
        p.c.fill_circle(at.0, at.1, 7.5, accent);
        p.c.text_center(Font::new(9).bold(), Rect::new(at.0 - 6.0, at.1 - 6.0, 12.0, 12.0), dark, letter);
        p.params.push(Hit { r: Rect::new(at.0 - 12.0, at.1 - 12.0, 24.0, 24.0), t: Target::Knob(id.to_string()) });
    }

    // The ball: the level the detector reads now and where the expansion puts it.
    let live = p.telemetry.curve(1);
    let ball = if live[0].is_finite() && live[1].is_finite() {
        let lv = live[0].clamp(IN_LO, 0.0);
        let out = out_from_detector(live[0], live[1]);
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

    // Right panel: live numbers, the figure's own settings, a change bar and the hint.
    let side = Rect::new(g.right() + 24.0, p.plot.y + 8.0, p.plot.right() - g.right() - 32.0, p.plot.h - 16.0);
    let y0 = side.y;
    p.c.line(side.x - 10.0, side.y + 4.0, side.x - 10.0, side.bottom() - 4.0, 1.0, white.with_alpha(14));
    let col = side.w / 3.0;
    let lv = if live[0].is_finite() { live[0] } else { f32::NAN };
    let chg = if live[1].is_finite() { live[1] } else { f32::NAN };
    let out_db = if lv.is_finite() && chg.is_finite() { out_from_detector(lv, chg) } else { f32::NAN };
    let fmt = |v: f32, sign: bool| -> String {
        if !v.is_finite() { return "--".into(); }
        if sign { format!("{v:+.1} dB") } else { format!("{v:.1} dB") }
    };
    let cells = [
        ("INPUT", fmt(lv, false), if bypass { white.with_alpha(180) } else { white }),
        ("OUTPUT", fmt(out_db, false), if bypass { white.with_alpha(180) } else { white }),
        ("CHANGE", fmt(chg, true), if chg.is_finite() && chg.abs() > 0.05 && !bypass { accent } else { white.with_alpha(150) }),
    ];
    for (k, (name, v, ink)) in cells.iter().enumerate() {
        let x = side.x + k as f32 * col;
        p.c.text(Font::new(9).bold(), x, y0 + 2.0, TEXT_SECONDARY, name);
        p.c.text(Font::new(23).bold(), x, y0 + 15.0, *ink, v);
    }
    // Only the ratio of the way it works now: both when it works both ways.
    let (down, up) = (format!("    RATIO  {}", text(P_RATIO)), format!("    UP RATIO  {}", text(P_UP)));
    let line1 = format!("THRESHOLD  {}{}{}", text(P_THR), if mode != 1 { down.as_str() } else { "" }, if mode != 0 { up.as_str() } else { "" });
    p.c.text(Font::new(10).bold(), side.x, y0 + 64.0, if bypass { TEXT_AXIS } else { white.with_alpha(220) }, &line1);
    let caption = match mode { 1 => "UPWARD LIFT", 2 => "DOWN AND UP", _ => "DOWNWARD ATTENUATION" };
    p.c.text(Font::new(9).bold(), side.x, y0 + 106.0, TEXT_SECONDARY, caption);
    let bar = Rect::new(side.x, y0 + 122.0, side.w, 10.0);
    p.c.fill_rrect(bar, 5.0, white.with_alpha(18));
    let fill = if chg.is_finite() { (chg.abs() / 24.0).clamp(0.0, 1.0) } else { 0.0 };
    if fill > 0.002 { p.c.fill_rrect(Rect::new(bar.x, bar.y, (bar.w * fill).max(8.0), bar.h), 5.0, accent); }
    for db in [0.0f32, 6.0, 12.0, 18.0, 24.0] {
        let x = bar.x + bar.w * db / 24.0;
        p.c.line(x, bar.bottom() + 2.0, x, bar.bottom() + 5.0, 1.0, white.with_alpha(36));
        p.c.text_center(Font::new(9), Rect::new(x - 12.0, bar.bottom() + 6.0, 24.0, 11.0), TEXT_AXIS, &format!("{db:.0}"));
    }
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

fn look_samples(rate: f32, step: i32) -> usize {
    (LOOK_MS[step.clamp(0, 3) as usize] * 0.001 * rate).round() as usize
}

pub struct Expander {
    rate: f32,
    fresh: bool,
    env: [PeakEnv; 2],
    /// Signed gain change in dB: negative turns down, positive lifts.
    change: f32,
    down_on: bool,
    up_on: bool,
    /// Current delay in samples, gliding so a change of look-ahead never clicks.
    delay: f32,
    ring: Vec<[f32; 2]>,
    at: usize,
    shown: [f32; 2],
}

impl AqEffect for Expander {
    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1_000.0 { rate } else { 48_000.0 };
        let max_lag = (LOOK_MS[3] * 0.001 * rate).round() as usize + 2;
        let size = (max_lag + 4).next_power_of_two();
        Expander {
            rate,
            fresh: true,
            env: Default::default(),
            change: 0.0,
            down_on: false,
            up_on: false,
            delay: 0.0,
            ring: vec![[0.0; 2]; size],
            at: 0,
            shown: [f32::NAN; 2],
        }
    }

    fn reset(&mut self) {
        self.fresh = true;
        self.env = Default::default();
        self.change = 0.0;
        self.down_on = false;
        self.up_on = false;
        self.delay = 0.0;
        self.ring.fill([0.0; 2]);
        self.at = 0;
        self.shown = [f32::NAN; 2];
    }

    fn latency_of(&self, params: ParamView<'_>) -> u32 {
        look_samples(self.rate, params.i(P_LOOK)) as u32
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let rate = self.rate;
        let mode = p.i(P_MODE).clamp(0, 2);
        let thr = p.f(P_THR).clamp(-60.0, 0.0);
        let ratio = p.f(P_RATIO).clamp(1.0, 6.0);
        let ur = p.f(P_UP).clamp(1.0, 1.5);
        let attack = p.f(P_ATTACK).max(0.01);
        let release = p.f(P_RELEASE).max(0.5);
        let hyst = p.f(P_HYST).clamp(0.0, 12.0);
        let look_to = look_samples(rate, p.i(P_LOOK)) as f32;
        let key_on = p.i(P_KEY) != 0;
        let side = cx.sidechain.filter(|_| key_on);

        let ca = 1.0 - (-1.0 / (attack * 0.001 * rate)).exp();
        let cr = 1.0 - (-1.0 / (release * 0.001 * rate)).exp();
        let glide = 1.0 - (-1.0 / (0.020 * rate)).exp();
        if self.fresh {
            self.delay = look_to;
            self.change = 0.0;
            self.down_on = false;
            self.up_on = false;
            self.fresh = false;
        }
        let (lower, upper) = (thr - 0.5 * hyst, thr + 0.5 * hyst);
        let mask = self.ring.len() - 1;
        let n = left.len().min(right.len());
        let mut out_peak = 0.0f32;
        let mut most = 0.0f32;
        let mut shown_level = f32::NAN;
        let mut shown_change = 0.0f32;
        for i in 0..n {
            let x = [clean(left[i]), clean(right[i])];
            let key = match side {
                Some((sl, sr)) => [clean(sl[i]), clean(sr[i])],
                None => x,
            };
            let e = [self.env[0].next(key[0]), self.env[1].next(key[1])];
            let level = level_db(e[0].max(e[1]));

            // Hysteresis: expansion starts past the far edge of the band and is held until the near edge is crossed.
            if mode != 1 {
                if level < lower { self.down_on = true; } else if level > upper { self.down_on = false; }
            } else {
                self.down_on = false;
            }
            if mode != 0 {
                if level > upper { self.up_on = true; } else if level < lower { self.up_on = false; }
            } else {
                self.up_on = false;
            }
            let want = if self.down_on {
                -down_att(level, thr, ratio, hyst)
            } else if self.up_on {
                up_boost(level, thr, ur, hyst)
            } else {
                0.0
            };
            // Attack carries the expansion out to its amount; release brings it back to unity.
            self.change += (want - self.change) * if want.abs() > self.change.abs() { ca } else { cr };

            // Look-ahead: the sound waits in the line while the detector has already heard it.
            self.delay += (look_to - self.delay) * glide;
            let at = self.at;
            self.ring[at] = x;
            let d = self.delay.clamp(0.0, mask as f32 - 1.0);
            let i0 = d.floor() as usize;
            let f = d - i0 as f32;
            let p0 = (at + self.ring.len() - i0) & mask;
            let p1 = (at + self.ring.len() - i0 - 1) & mask;
            let dl = [self.ring[p0][0] * (1.0 - f) + self.ring[p1][0] * f, self.ring[p0][1] * (1.0 - f) + self.ring[p1][1] * f];
            self.at = (at + 1) & mask;
            let gain = 10f32.powf(self.change / 20.0);
            let y = [clean(soft_ceiling(dl[0] * gain)), clean(soft_ceiling(dl[1] * gain))];
            left[i] = y[0];
            right[i] = y[1];
            out_peak = out_peak.max(y[0].abs()).max(y[1].abs());
            most = most.max((-self.change).max(0.0));
            shown_level = level;
            shown_change = self.change;
        }
        if n > 0 { self.shown = [shown_level, shown_change]; }
        cx.telemetry.meter(out_peak, out_peak);
        cx.telemetry.reduction(most);
        cx.telemetry.curve(1, &self.shown);
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-expander";
    const VST3_ID: [u8; 16] = [0x6c, 0x73, 0xff, 0xb1, 0x2a, 0x92, 0x72, 0x28, 0x26, 0x74, 0xc6, 0x06, 0xe2, 0x9f, 0x6e, 0x26];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Compressor,
        aq_suite::nih_plug::prelude::ClapFeature::Expander,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Dynamics,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = Expander;
    const KEYED: bool = true;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{impulse, level_at, max_step, sine, song, Stereo};
    use aq_suite::bench::run_effect;
    use aq_suite::gate1::{audit_effect, FxProfile};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;
    const TAU: f64 = std::f64::consts::TAU;

    fn steps(settings: &'static [(&'static str, &'static str)]) -> Vec<i32> {
        resolve_params(&PARAMS, Box::leak(Box::new([("Test", settings)]))).remove(0).steps
    }

    fn render(settings: &'static [(&'static str, &'static str)], input: Stereo, key: Option<&Stereo>, block: usize) -> Stereo {
        let s = steps(settings);
        run_effect::<Expander>(RATE, &PARAMS, &s, &input, block, key)
    }

    /// Steady gain of a tone, in dB, after two thirds of a second.
    fn gain(settings: &'static [(&'static str, &'static str)], hz: f64, amp: f32) -> f64 {
        let frames = 72_000;
        let out = render(settings, Stereo::from_mono(sine(hz, amp, frames, RATE)), None, 256);
        20.0 * (level_at(&out.l[36_000..], hz, RATE) / f64::from(amp)).max(1e-9).log10()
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

    fn env(out: &[f32]) -> Vec<f32> {
        out.chunks_exact(48).map(|c| c.iter().fold(0.0f32, |m, v| m.max(v.abs()))).collect()
    }

    #[test]
    fn gate1_expander() {
        let profile = FxProfile { tail_s: 0.3, max_peak: 8.0, opens_flat: true, musical: true, ..FxProfile::BASE };
        audit_effect::<Expander>("AQ Expander", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn the_open_preset_is_the_sound_that_came_in_and_latency_follows_look_ahead() {
        let input = song(RATE, 48_000);
        let out = render(&[], input.clone(), None, 256);
        for k in 0..input.l.len() {
            assert_eq!(out.l[k], input.l[k], "left at {k}");
            assert_eq!(out.r[k], input.r[k], "right at {k}");
        }
        // Every look-ahead setting is exactly as late as it declares, at every common rate.
        for rate in [44_100.0f32, 48_000.0, 96_000.0, 192_000.0] {
            for (k, name) in ["Off", "1 ms", "2 ms", "5 ms"].iter().enumerate() {
                let s = steps(Box::leak(Box::new([("look", *name)])));
                let lat = look_samples(rate, k as i32);
                let dsp = Expander::new(rate);
                assert_eq!(dsp.latency_of(ParamView { steps: &s, defs: &PARAMS }) as usize, lat, "{name} at {rate}");
                let frames = 4096;
                let imp = Stereo { l: impulse(frames, 300, 0.8), r: impulse(frames, 300, 0.8) };
                let out = run_effect::<Expander>(rate, &PARAMS, &s, &imp, 64, None);
                let top = out.l.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).map(|(m, _)| m).unwrap();
                assert_eq!(top, 300 + lat, "{name} at {rate}: peak at {top}, want {}", 300 + lat);
                assert!((out.l[top] - 0.8).abs() < 1e-4, "{name} at {rate}: impulse came out at {}", out.l[top]);
            }
        }
        assert_eq!(Expander::new(RATE).latency(), 0, "the default is zero latency");
    }

    #[test]
    fn down_ratio_turns_quiet_sounds_down_and_stops_at_its_range() {
        let t = -30.0f32;
        for (text, r) in [("2.0:1", 2.0f32), ("4.0:1", 4.0), ("6.0:1", 6.0)] {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("threshold", "-30"), ("ratio", text), ("attack", "2 ms"), ("release", "50 ms")]));
            for below in [2.0f32, 6.0, 12.0] {
                let amp = 10f32.powf((t - below) / 20.0);
                let got = gain(settings, 1_000.0, amp);
                let want = f64::from(((below * (r - 1.0)) as f32).min(DOWN_RANGE));
                assert!((got + want).abs() < 0.35, "{text} at T-{below}: {got:.2} dB, want -{want:.2}");
            }
            // Above the threshold nothing happens.
            let amp = 10f32.powf((t + 2.0) / 20.0);
            assert!(gain(settings, 1_000.0, amp).abs() < 0.05, "{text} above threshold");
        }
        // The cap: 20 dB below at 6:1 would be 100 dB, held to 48.
        let amp = 10f32.powf((t - 20.0) / 20.0);
        let got = gain(&[("threshold", "-30"), ("ratio", "6.0:1"), ("attack", "2 ms"), ("release", "50 ms")], 1_000.0, amp);
        assert!((got + 48.0).abs() < 0.4, "range cap: {got:.2} dB");
    }

    #[test]
    fn up_ratio_lifts_loud_sounds_and_stops_at_twelve_db() {
        let t = -30.0f32;
        for (text, ur) in [("1.25:1", 1.25f32), ("1.5:1", 1.5)] {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("mode", "Up"), ("threshold", "-30"), ("up_ratio", text), ("attack", "2 ms"), ("release", "50 ms")]));
            for over in [6.0f32, 18.0] {
                let amp = 10f32.powf((t + over) / 20.0);
                let got = gain(settings, 1_000.0, amp);
                let want = f64::from((over * (ur - 1.0)).min(UP_MAX));
                assert!((got - want).abs() < 0.3, "{text} at T+{over}: {got:.2} dB, want +{want:.2}");
            }
            let amp = 10f32.powf((t - 4.0) / 20.0);
            assert!(gain(settings, 1_000.0, amp).abs() < 0.05, "{text} below threshold");
        }
        // The cap: with a low threshold the lift stops at 12 dB, well under the ceiling.
        let amp = 10f32.powf(-20.0 / 20.0);
        let got = gain(&[("mode", "Up"), ("threshold", "-60"), ("up_ratio", "1.5:1"), ("attack", "2 ms"), ("release", "50 ms")], 1_000.0, amp);
        assert!((got - 12.0).abs() < 0.3, "lift cap: {got:.2} dB");
    }

    #[test]
    fn the_threshold_is_where_each_mode_starts() {
        let down = &[("threshold", "-30"), ("ratio", "3.0:1"), ("attack", "2 ms"), ("release", "50 ms")];
        assert!(gain(down, 1_000.0, 10f32.powf(-28.0 / 20.0)).abs() < 0.05);
        let g = gain(down, 1_000.0, 10f32.powf(-32.0 / 20.0));
        assert!((g + 4.0).abs() < 0.25, "down just under threshold: {g:.2} dB, want -4");
        let up = &[("mode", "Up"), ("threshold", "-30"), ("up_ratio", "1.25:1"), ("attack", "2 ms"), ("release", "50 ms")];
        assert!(gain(up, 1_000.0, 10f32.powf(-32.0 / 20.0)).abs() < 0.05);
        let g = gain(up, 1_000.0, 10f32.powf(-24.0 / 20.0));
        assert!((g - 1.5).abs() < 0.2, "up just over threshold: {g:.2} dB, want +1.5");
    }

    #[test]
    fn attack_and_release_are_the_times_they_say_in_both_modes() {
        // Down: a quiet tone is turned down; attack is how fast the attenuation arrives, release how fast it leaves.
        let settings = &[("threshold", "-30"), ("ratio", "4.0:1"), ("attack", "20 ms"), ("release", "200 ms")];
        let target = 30.0f32; // (T - level) * (ratio - 1) = 10 dB * 3 = 30 dB
        let amp = 10f32.powf(-40.0 / 20.0);
        let out = render(settings, Stereo::from_mono(sine(1_000.0, amp, 48_000, RATE)), None, 128);
        let e = env(&out.l);
        let att = |peak: f32| -20.0 * (peak / amp).max(1e-9).log10();
        let hit = e.iter().position(|p| att(*p) >= 0.632 * target).expect("down attack never arrived");
        let ms = (hit * 48) as f32 / RATE * 1000.0;
        assert!((ms / 20.0 - 1.0).abs() < 0.12, "down attack: {ms:.2} ms to 63% of {target} dB (want 20)");
        // Release: after the attenuation is in, a loud tone above the threshold lets it go.
        let switch = 24_000usize;
        let mut l = sine(1_000.0, amp, switch, RATE);
        l.extend(sine(1_000.0, 0.5, 48_000, RATE));
        let out = render(settings, Stereo::from_mono(l), None, 128);
        let e = env(&out.l);
        let start = switch / 48;
        assert!((att(e[start - 1]) - target).abs() < 0.4, "down settled {:.2} vs {target}", att(e[start - 1]));
        let rel = |peak: f32| -20.0 * (peak / 0.5).max(1e-9).log10();
        let hit = (start..e.len()).find(|k| rel(e[*k]) <= 0.368 * target).expect("down release never fell");
        let ms = ((hit as f32 + 0.5) * 48.0 / RATE * 1000.0) - switch as f32 / RATE * 1000.0;
        assert!((ms / 200.0 - 1.0).abs() < 0.12, "down release: {ms:.1} ms to 37% (want 200)");

        // Up: a loud tone is lifted; attack is how fast the lift arrives, release how fast it leaves.
        let settings = &[("mode", "Up"), ("threshold", "-30"), ("up_ratio", "1.25:1"), ("attack", "40 ms"), ("release", "150 ms")];
        let target = 2.5f32; // 10 dB over * 0.25
        let amp = 0.1f32;
        let out = render(settings, Stereo::from_mono(sine(1_000.0, amp, 72_000, RATE)), None, 128);
        let e = env(&out.l);
        let lift = |peak: f32| 20.0 * (peak / amp).max(1e-9).log10();
        let hit = e.iter().position(|p| lift(*p) >= 0.632 * target).expect("up attack never arrived");
        let ms = (hit * 48) as f32 / RATE * 1000.0;
        assert!((ms / 40.0 - 1.0).abs() < 0.12, "up attack: {ms:.2} ms to 63% of {target} dB (want 40)");
        let switch = 24_000usize;
        let mut l = sine(1_000.0, amp, switch, RATE);
        l.extend(sine(1_000.0, 0.01, 48_000, RATE));
        let out = render(settings, Stereo::from_mono(l), None, 128);
        let e = env(&out.l);
        let start = switch / 48;
        assert!((lift(e[start - 1]) - target).abs() < 0.2, "up settled {:.2} vs {target}", lift(e[start - 1]));
        let lift_q = |peak: f32| 20.0 * (peak / 0.01).max(1e-9).log10();
        let hit = (start..e.len()).find(|k| lift_q(e[*k]) <= 0.368 * target).expect("up release never fell");
        let ms = ((hit as f32 + 0.5) * 48.0 / RATE * 1000.0) - switch as f32 / RATE * 1000.0;
        assert!((ms / 150.0 - 1.0).abs() < 0.12, "up release: {ms:.1} ms to 37% (want 150)");
    }

    #[test]
    fn hysteresis_holds_the_expansion_until_the_near_edge_is_crossed() {
        let run = |hyst: &'static str, ratio: &'static str| -> (f32, f32) {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("threshold", "-30"), ("ratio", ratio), ("hyst", hyst), ("attack", "1 ms"), ("release", "5 ms")]));
            let n = 72_000usize;
            let mut l = vec![0.0f32; 2 * n];
            for (i, x) in l.iter_mut().enumerate() {
                let t = i as f32 / RATE / 1.5; // 0..2
                let db = if t <= 1.0 { -24.0 - 20.0 * t } else { -44.0 + 20.0 * (t - 1.0) };
                let amp = 10f32.powf(db / 20.0);
                *x = amp * (TAU * 1_000.0 * i as f64 / f64::from(RATE)).sin() as f32;
            }
            let out = render(settings, Stereo::from_mono(l), None, 128);
            let e = env(&out.l);
            let level_at = |k: usize| {
                let t = (k * 48 + 24) as f32 / RATE / 1.5;
                if t <= 1.0 { -24.0 - 20.0 * t } else { -44.0 + 20.0 * (t - 1.0) }
            };
            let att = |k: usize| level_at(k) - 20.0 * (e[k].max(1e-9)).log10();
            let mid = n / 48;
            let down = (60..mid).find(|k| att(*k) > 1.0).expect("downward expansion never started");
            let up = (mid..e.len() - 1).rev().find(|k| att(*k) > 1.0).expect("upward expansion never ended");
            (level_at(down), level_at(up))
        };
        // No hysteresis: both edges sit just under the threshold.
        let (d0, u0) = run("0", "3.0:1");
        assert!((d0 + 30.5).abs() < 1.2, "without hysteresis down edge {d0:.2}");
        assert!((u0 + 30.5).abs() < 1.2, "without hysteresis up edge {u0:.2}");
        // With 6 dB: starts around -33, holds until around -27.5, about 6 dB later.
        let (d, u) = run("6", "3.0:1");
        assert!((d + 33.0).abs() < 1.5, "with hysteresis down edge {d:.2} (want about -33)");
        assert!((u + 27.5).abs() < 1.5, "with hysteresis up edge {u:.2} (want about -27.5)");
        assert!(u - d > 4.0 && u - d < 7.5, "hysteresis band measured {:.2} dB (want about 6)", u - d);
    }

    #[test]
    fn the_sidechain_key_drives_the_expander_instead_of_the_sound() {
        let frames = 72_000;
        let signal = |amp: f32| Stereo::from_mono(sine(1_000.0, amp, frames, RATE));
        let key = |amp: f32| Stereo::from_mono(sine(1_000.0, amp, frames, RATE));
        let out_gain = |out: &Stereo, amp: f32| 20.0 * (level_at(&out.l[36_000..], 1_000.0, RATE) / f64::from(amp)).max(1e-9).log10();
        // Down mode: the quiet sound is turned down only while the key is quiet too.
        let settings = &[("threshold", "-30"), ("ratio", "4.0:1"), ("attack", "2 ms"), ("release", "50 ms"), ("key", "Side")];
        let quiet = signal(0.02);
        let loud_key = key(0.5);
        let quiet_key = key(0.001);
        let g_loud = out_gain(&render(settings, quiet.clone(), Some(&loud_key), 256), 0.02);
        let g_quiet = out_gain(&render(settings, quiet.clone(), Some(&quiet_key), 256), 0.02);
        assert!(g_loud.abs() < 0.05, "loud key should hold the sound open: {g_loud:.2} dB");
        assert!((g_quiet + 48.0).abs() < 0.4, "quiet key should let it close: {g_quiet:.2} dB");
        // With Key on Self the same quiet sound closes on its own level.
        let own = &[("threshold", "-30"), ("ratio", "4.0:1"), ("attack", "2 ms"), ("release", "50 ms"), ("key", "Self")];
        let g_own = out_gain(&render(own, quiet.clone(), None, 256), 0.02);
        let want_own = f64::from(-down_att(20.0 * 0.02f32.log10(), -30.0, 4.0, 0.0));
        assert!((g_own - want_own).abs() < 0.3, "self key: {g_own:.2} dB, want {want_own:.2}");

        // Up mode: the lift follows the key.
        let up = &[("mode", "Up"), ("threshold", "-30"), ("up_ratio", "1.25:1"), ("attack", "2 ms"), ("release", "50 ms"), ("key", "Side")];
        let sound = signal(0.05);
        let g_hi = out_gain(&render(up, sound.clone(), Some(&loud_key), 256), 0.05);
        let g_lo = out_gain(&render(up, sound.clone(), Some(&quiet_key), 256), 0.05);
        assert!((g_hi - 6.0).abs() < 0.3, "loud key should lift the sound by (-6 + 30) * 0.25 = 6 dB: {g_hi:.2}");
        assert!(g_lo.abs() < 0.05, "quiet key should not lift: {g_lo:.2} dB");
    }

    #[test]
    fn look_ahead_catches_the_attack_before_the_sound_arrives() {
        let settings = |look: &'static str| -> &'static [(&'static str, &'static str)] {
            Box::leak(Box::new([("threshold", "-30"), ("ratio", "4.0:1"), ("attack", "1 ms"), ("release", "100 ms"), ("look", look)]))
        };
        let s = 24_000usize;
        let mut l = sine(1_000.0, 0.5, s, RATE);
        l.extend(sine(1_000.0, 0.02, 12_000, RATE));
        let input = Stereo::from_mono(l);
        let first_peak = |look: &'static str| -> (f32, f32) {
            let lat = look_samples(RATE, steps(settings(look))[P_LOOK]);
            let out = render(settings(look), input.clone(), None, 128);
            let quiet = &out.l[s + lat..];
            let head = quiet[..24].iter().fold(0.0f32, |m, x| m.max(x.abs()));
            let steady = quiet[quiet.len() - 480..].iter().fold(0.0f32, |m, x| m.max(x.abs()));
            (head / steady.max(1e-9), steady)
        };
        let (off_ratio, off_steady) = first_peak("Off");
        let (on_ratio, on_steady) = first_peak("5 ms");
        assert!((off_steady - 0.02 * 10f32.powf(-12.0 / 20.0)).abs() < 0.0008, "steady quiet peak {off_steady:.4}");
        assert!(off_ratio > 1.8, "without look-ahead the burst starts loud: head/steady {off_ratio:.2}");
        assert!(on_ratio < 1.35, "with 5 ms look-ahead the burst starts already turned down: head/steady {on_ratio:.2}");
        let _ = on_steady;
    }

    #[test]
    fn silence_in_silence_out_and_nothing_left_after_a_burst() {
        for (look, mode) in [("Off", "Down"), ("5 ms", "Down"), ("2 ms", "Up")] {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([
                ("mode", mode), ("threshold", "-40"), ("ratio", "4.0:1"), ("up_ratio", "1.3:1"), ("look", look), ("release", "80 ms"),
            ]));
            let s = steps(settings);
            let zeros = vec![0.0f32; 16_000];
            let out = run_effect::<Expander>(RATE, &PARAMS, &s, &Stereo { l: zeros.clone(), r: zeros.clone() }, 256, None);
            assert!(out.l.iter().chain(&out.r).all(|x| *x == 0.0), "{look} {mode}: silence produced a sound");
            let mut burst = vec![0.0f32; 48_000];
            for (i, x) in burst[..16_000].iter_mut().enumerate() {
                *x = 0.7 * (i as f32 * 0.07).sin();
            }
            let out = run_effect::<Expander>(RATE, &PARAMS, &s, &Stereo { l: burst.clone(), r: burst }, 256, None);
            let tail = out.l[16_900..].iter().chain(&out.r[16_900..]).fold(0.0f32, |m, x| m.max(x.abs()));
            assert!(tail < 1e-7, "{look} {mode}: after the burst the output is not silent: {tail}");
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
                    let out = run_effect::<Expander>(rate, &PARAMS, &p.steps, &input, *block, None);
                    let peak = 20.0 * out.l.iter().chain(&out.r).fold(1e-9f32, |m, x| m.max(x.abs())).log10();
                    assert!(peak <= 0.0, "preset {:?} at {rate} Hz block {block}: peak {peak:+.2} dBFS", p.name);
                    assert!(out.l.iter().chain(&out.r).all(|x| x.is_finite()), "preset {:?}: non-finite", p.name);
                    let out = run_effect::<Expander>(rate, &PARAMS, &p.steps, &hot, *block, None);
                    let peak = out.l.iter().chain(&out.r).fold(0.0f32, |m, x| m.max(x.abs()));
                    assert!(peak <= LIMIT_TOP + 1e-5 && peak < 1.0, "preset {:?} at {rate} Hz block {block} on a hot song: peak {peak:.4}", p.name);
                }
            }
        }
    }

    #[test]
    fn moving_the_knobs_look_ahead_and_the_power_ring_do_not_click() {
        let frames = 96_000usize;
        let probe = smooth_probe(frames);
        let natural = max_step(&probe);
        let mut out = probe.clone();
        let mut dsp = Expander::new(RATE);
        dsp.prepare(RATE);
        dsp.reset();
        let from = steps(&[("threshold", "-30"), ("ratio", "1.0:1"), ("hyst", "0")]);
        let to = steps(&[("threshold", "-40"), ("ratio", "5.0:1"), ("hyst", "6"), ("attack", "10 ms"), ("release", "120 ms")]);
        let mut live = from.clone();
        for at in (0..frames).step_by(128) {
            let t = if at < frames / 2 { at as f32 / (frames / 2) as f32 } else { 1.0 - (at - frames / 2) as f32 / (frames / 2) as f32 };
            for k in [P_THR, P_RATIO, P_HYST] { live[k] = (from[k] as f32 + (to[k] - from[k]) as f32 * t).round() as i32; }
            let params = ParamView { steps: &live, defs: &PARAMS };
            let mut cx = ProcessCtx {
                params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[],
                telemetry: &aq_suite::core::NoTelemetry, sample: at as u64,
            };
            dsp.process(&mut out.l[at..at + 128], &mut out.r[at..at + 128], &mut cx);
        }
        let swept = max_step(&out);
        assert!(swept < natural * 2.2 + 0.01, "knob sweep steps {swept:.4} vs natural {natural:.4}");

        // Moving the look-ahead from Off to 5 ms and back stretches the line smoothly instead of jumping.
        let mut out = probe.clone();
        let mut dsp = Expander::new(RATE);
        dsp.prepare(RATE);
        dsp.reset();
        let mut live = steps(&[("threshold", "-34"), ("ratio", "3.0:1"), ("attack", "5 ms"), ("release", "80 ms")]);
        for at in (0..frames).step_by(128) {
            live[P_LOOK] = if (24_000..48_000).contains(&at) { 3 } else { 0 };
            let params = ParamView { steps: &live, defs: &PARAMS };
            let mut cx = ProcessCtx {
                params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[],
                telemetry: &aq_suite::core::NoTelemetry, sample: at as u64,
            };
            dsp.process(&mut out.l[at..at + 128], &mut out.r[at..at + 128], &mut cx);
        }
        let moved = max_step(&out);
        assert!(moved < natural * 2.2 + 0.02, "look-ahead move steps {moved:.4} vs natural {natural:.4}");

        // Power ring through the real wrapper: bypass on and off mid-probe, no click.
        let frames = 48_000usize;
        let probe = smooth_probe(frames);
        let natural = max_step(&probe);
        let mut out = probe.clone();
        let mut core = aq_suite::runtime::AqFxCore::<Plugin>::new();
        core.prepare(RATE);
        let mut live = steps(&[("threshold", "-34"), ("ratio", "3.0:1"), ("attack", "5 ms"), ("release", "80 ms")]);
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
    fn dragging_the_threshold_and_the_ratio_dots_moves_them_and_is_one_gesture_each() {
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
        // Threshold handle: from -30 dB to -40 dB along the diagonal.
        let (from, to) = ((gx(g, -30.0), gy(g, -30.0)), (gx(g, -40.0), gy(g, -40.0)));
        assert!(binding.editor.down(from.0, from.1, Btn::Left, mods, false, Some(&context)));
        for k in 1..=10 { binding.editor.moved(from.0 + (to.0 - from.0) * k as f32 / 10.0, from.1 + (to.1 - from.1) * k as f32 / 10.0); }
        binding.editor.up(Btn::Left, Some(&context));
        assert!((now(P_THR) + 40.0).abs() < 0.3, "threshold after drag: {}", now(P_THR));
        show();
        // Down ratio dot: at -46 dBFS input, drag it down to -58 dB out: 12 dB of attenuation over 6 dB = 3:1.
        let d_from = (gx(g, -46.0), gy(g, -46.0));
        let d_to = (gx(g, -46.0), gy(g, -58.0));
        assert!(binding.editor.down(d_from.0, d_from.1, Btn::Left, mods, false, Some(&context)));
        for k in 1..=10 { binding.editor.moved(d_from.0, d_from.1 + (d_to.1 - d_from.1) * k as f32 / 10.0); }
        binding.editor.up(Btn::Left, Some(&context));
        assert_eq!(binding.params.v(P_RATIO), step(P_RATIO, 3.0), "ratio after drag: {}", now(P_RATIO));
        let heard: Vec<usize> = host.0.iter().map(|n| n.load(std::sync::atomic::Ordering::Relaxed)).collect();
        assert!(heard[0] == 2 && heard[2] == 2 && heard[1] >= 16, "{heard:?}");

        // Up mode: load the "Up Lift" preset and drag the U dot up to -14 dB out at -16 dBFS in.
        let up = PRESETS.iter().position(|(n, _)| *n == "Up Lift").unwrap();
        assert!(binding.editor.apply_preset(up));
        show();
        let thr = now(P_THR);
        let ur = now(P_UP);
        let hyst = now(P_HYST);
        let x_up = (thr + 6.0).min(0.0);
        let u_from = (gx(g, x_up), gy(g, up_out_db(x_up, thr, ur, hyst)));
        // Up Lift: threshold -18, up ratio 1.15, hysteresis 2. At -12 dBFS in (where the dot stands) the curve is at
        // -10.95 dB out; dragging it up to -9 dB out asks for 3 dB of lift over 7 dB, an up ratio of about 1.43:1.
        let u_to = (gx(g, x_up), gy(g, -9.0));
        assert!(binding.editor.down(u_from.0, u_from.1, Btn::Left, mods, false, Some(&context)));
        for k in 1..=10 { binding.editor.moved(u_from.0, u_from.1 + (u_to.1 - u_from.1) * k as f32 / 10.0); }
        binding.editor.up(Btn::Left, Some(&context));
        let want_step = step(P_UP, 1.0 + 3.0 / (x_up - (thr - 0.5 * hyst)));
        assert_eq!(binding.params.v(P_UP), want_step, "up ratio after drag: {}", now(P_UP));
        // The wheel over the threshold dot moves it one dB a notch.
        show();
        let before = now(P_THR);
        assert!(binding.editor.wheel(gx(g, thr), gy(g, thr), 1.0) && (now(P_THR) - before - 1.0).abs() < 0.15);
        // The Both picture (two branches, three handles and a hysteresis band) also lays out cleanly.
        let both = PRESETS.iter().position(|(n, _)| *n == "Tight Drums").unwrap();
        assert!(binding.editor.apply_preset(both));
        show();
    }
}
