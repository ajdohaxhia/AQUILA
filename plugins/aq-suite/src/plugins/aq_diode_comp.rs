// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Diode Comp: a punchy diode-bridge bus compressor with stepped ratios, a fast or automatic release and harmonic
//! drive.
//!
//! Feed-forward compressor after Giannoulis, Massberg and Reiss, "Digital dynamic range compressor design: a tutorial
//! and analysis", JAES 60(6), 2012; the diode-bridge gain cell and its full-wave conduction law after Self, "Small
//! Signal Audio Design", 3rd ed., Focal Press, 2020; nonlinear waveshaping and oversampling after Zolzer, "DAFX:
//! Digital Audio Effects", 2nd ed., Wiley, 2011. The detector measures the peak of every half cycle, so a steady tone
//! reads its true amplitude and a stopped sound lets go at once. Ratios are hard-knee steps (1, 2, 4, 8 and 12 to 1).
//! Fast release is fixed at 80 ms; Auto release is program dependent: it starts at 60 ms after a short transient and
//! stretches towards 600 ms while the reduction has been sustained for a while. Drive is an odd diode curve with unity
//! small-signal gain, run at twice the rate with a short FIR, and adds harmonics as the sound is pushed into it; the
//! signal is delayed by exactly 8 samples for the oversampler. A soft output ceiling starts at -1.2 dBFS and
//! approaches -0.2 dBFS, so no setting or transient can go over full scale; below -1.2 dBFS it does nothing.

use aq_dsp::color::{OversampleFactor, Oversampler};
use aq_suite::core::{AqEffect, ProcessCtx};
use aq_suite::machine;
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::{TEXT_AXIS, TEXT_SECONDARY};
use aq_ui::control::{decibels, names, time, Scale};
use aq_ui::lemon_small_fx::view::{Hit, Target};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqMouse, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Font, Rect};

const P_THR: usize = 1;
const P_RATIO: usize = 2;
const P_ATTACK: usize = 3;
const P_RELEASE: usize = 4;
const P_DRIVE: usize = 5;
const P_MAKEUP: usize = 6;

const RATIOS: [f32; 5] = [1.0, 2.0, 4.0, 8.0, 12.0];
const RATIO_NAMES: &[&str] = &["1:1", "2:1", "4:1", "8:1", "12:1"];
/// The fixed length of the fast release, in milliseconds.
const FAST_RELEASE_MS: f32 = 80.0;
/// Auto release moves between these two, following how long the reduction has been held.
const AUTO_FAST_MS: f32 = 60.0;
const AUTO_SLOW_MS: f32 = 600.0;
const AUTO_HOLD_MS: f32 = 150.0;
/// The oversampler's half-length: the signal is late by this many samples.
const LATE: usize = 8;

pub const PARAMS: [Param; 7] = [
    power("bypass"),
    decibels("threshold", "Threshold", -40, 0, -12),
    names("ratio", "Ratio", RATIO_NAMES, 0),
    time("attack", "Attack", 0.1, 100.0, 400), // 10 ms
    names("release", "Release", &["Fast", "Auto"], 0),
    decibels("drive", "Drive", 0, 12, 0),
    decibels("makeup", "Makeup", 0, 12, 0),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("TRANSFER")
    .with_columns(4)
    .with_readouts(&[Readout::Nothing])
    .with_custom(draw)
    .with_tool(AqTool { params: &["threshold", "ratio"], act });

aq_ui::aq_spec! {
    name: "AQ Diode Comp",
    short: "Diode Comp",
    about: "Punchy diode-bridge bus compressor with stepped ratios, fast or automatic release and harmonic drive",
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
    ("Bus Glue", &[("threshold", "-18"), ("ratio", "2:1"), ("attack", "10 ms"), ("release", "Auto"), ("drive", "1.5"), ("makeup", "2.5")]),
    ("Punchy Drums", &[("threshold", "-22"), ("ratio", "4:1"), ("attack", "3 ms"), ("release", "Fast"), ("drive", "3"), ("makeup", "6.5")]),
    ("Mix Bus Fast", &[("threshold", "-20"), ("ratio", "4:1"), ("attack", "10 ms"), ("release", "Fast"), ("drive", "2"), ("makeup", "4")]),
    ("Mix Bus Auto", &[("threshold", "-24"), ("ratio", "4:1"), ("attack", "20 ms"), ("release", "Auto"), ("drive", "2"), ("makeup", "8")]),
    ("Drum Room", &[("threshold", "-26"), ("ratio", "8:1"), ("attack", "1 ms"), ("release", "Fast"), ("drive", "4"), ("makeup", "11")]),
    ("Loud Drums", &[("threshold", "-26"), ("ratio", "8:1"), ("attack", "2 ms"), ("release", "Fast"), ("drive", "5"), ("makeup", "11.5")]),
    ("Loud Bus", &[("threshold", "-28"), ("ratio", "4:1"), ("attack", "10 ms"), ("release", "Auto"), ("drive", "3"), ("makeup", "12")]),
    ("Thick Bass", &[("threshold", "-22"), ("ratio", "8:1"), ("attack", "20 ms"), ("release", "Fast"), ("drive", "3"), ("makeup", "5")]),
    ("Vocal Level", &[("threshold", "-24"), ("ratio", "4:1"), ("attack", "5 ms"), ("release", "Auto"), ("drive", "1"), ("makeup", "9")]),
    ("Gentle Glue", &[("threshold", "-14"), ("ratio", "2:1"), ("attack", "30 ms"), ("release", "Auto"), ("drive", "2"), ("makeup", "2")]),
    ("Hot Drive", &[("threshold", "-12"), ("ratio", "2:1"), ("attack", "10 ms"), ("release", "Fast"), ("drive", "8"), ("makeup", "1")]),
    ("Gritty Drums", &[("threshold", "-20"), ("ratio", "8:1"), ("attack", "1 ms"), ("release", "Fast"), ("drive", "6"), ("makeup", "7")]),
    ("Slow Squeeze", &[("threshold", "-24"), ("ratio", "4:1"), ("attack", "60 ms"), ("release", "Auto"), ("drive", "1.5"), ("makeup", "6.5")]),
    ("Stomp", &[("threshold", "-28"), ("ratio", "12:1"), ("attack", "1 ms"), ("release", "Fast"), ("drive", "5"), ("makeup", "12")]),
    ("Master Bus", &[("threshold", "-16"), ("ratio", "2:1"), ("attack", "30 ms"), ("release", "Auto"), ("drive", "1"), ("makeup", "2")]),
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

/// How much the diode curve bends: 0 at 0 dB of drive, about 0.75 at 12 dB.
#[inline]
fn drive_amount(drive_db: f32) -> f32 {
    if drive_db <= 0.0 { 0.0 } else { 1.0 - 10f32.powf(-drive_db.clamp(0.0, 18.0) / 20.0) }
}

/// The driven diode curve alone: unity for small signals, rounding the peaks, symmetrical (odd harmonics).
#[inline]
fn diode_wet(x: f32, a: f32) -> f32 {
    if a <= 1e-6 { return x; }
    let g = 1.0 + 4.0 * a;
    let v = x.clamp(-16.0, 16.0);
    (g * v).tanh() / g
}

/// How much of the diode curve is heard: `a` blends from the clean sound (0), which is exactly the sound in, into it.
#[inline]
fn diode_shape(x: f32, a: f32) -> f32 {
    if a <= 1e-6 { return x; }
    x + a * (diode_wet(x, a) - x)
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

/// The sound that comes out for a detector level, reduction and makeup, through the diode stage and the ceiling.
fn diode_out_from_detector(level_db: f32, reduction_db: f32, makeup_db: f32, drive_db: f32) -> f32 {
    let a = drive_amount(drive_db);
    let amp = diode_shape(10f32.powf((level_db - reduction_db + makeup_db) / 20.0), a);
    20.0 * soft_ceiling(amp).max(1e-9).log10()
}

/// Hard-knee static compressor curve in dB.
fn diode_reduction_db(level_db: f32, threshold: f32, ratio: f32) -> f32 {
    if ratio <= 1.000_1 { return 0.0; }
    let over = level_db - threshold;
    if over <= 0.0 { return 0.0; }
    (over * (1.0 - 1.0 / ratio)).clamp(0.0, 48.0)
}

/// The whole static picture in dB: compressor curve, makeup, then the diode curve and the ceiling.
fn diode_out_db(level_db: f32, threshold: f32, ratio: f32, makeup_db: f32, drive_db: f32) -> f32 {
    diode_out_from_detector(level_db, diode_reduction_db(level_db, threshold, ratio), makeup_db, drive_db)
}

/// The stepped ratio closest to a wanted output at 0 dBFS; ties keep the current step.
fn nearest_ratio(threshold: f32, makeup_db: f32, drive_db: f32, wanted: f32, current: usize) -> usize {
    let mut best = current.min(RATIOS.len() - 1);
    let mut err = (diode_out_db(0.0, threshold, RATIOS[best], makeup_db, drive_db) - wanted).abs();
    for (k, r) in RATIOS.iter().enumerate() {
        let e = (diode_out_db(0.0, threshold, *r, makeup_db, drive_db) - wanted).abs();
        if e + 1e-4 < err {
            err = e;
            best = k;
        }
    }
    best
}

const T_HANDLE: i32 = 1;
const R_HANDLE: i32 = 2;

fn act(a: &mut AqAct) {
    let g = graph(a.plot);
    let model = a.model;
    let value = |k: usize| PARAMS[k].value(model.plain(PARAMS[k].id).round() as i32);
    let plain = |k: usize| model.plain(PARAMS[k].id).round() as i32;
    let (thr, makeup, drive) = (value(P_THR), value(P_MAKEUP), value(P_DRIVE));
    let ratio = RATIOS[plain(P_RATIO).clamp(0, 4) as usize];
    let t_at = (gx(g, thr.clamp(IN_LO, 0.0)), gy(g, diode_out_db(thr, thr, ratio, makeup, drive)));
    let r_at = (gx(g, 0.0), gy(g, diode_out_db(0.0, thr, ratio, makeup, drive)));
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
                let wanted = gout(g, a.y).clamp(-48.0, 12.0);
                let want = nearest_ratio(thr, makeup, drive, wanted, plain(P_RATIO).clamp(0, 4) as usize);
                a.set.push((PARAMS[P_RATIO].id, want as i32));
            }
            _ => {}
        },
        AqMouse::Wheel(notches) => {
            if dr <= dt {
                let now = plain(P_RATIO).clamp(0, 4);
                let want = if notches > 0.0 { (now + 1).min(4) } else { (now - 1).max(0) };
                a.set.push((PARAMS[P_RATIO].id, want));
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
    let (thr, makeup, drive) = (value(P_THR), value(P_MAKEUP), value(P_DRIVE));
    let r_idx = model.plain(PARAMS[P_RATIO].id).round().clamp(0.0, 4.0) as usize;
    let ratio = RATIOS[r_idx];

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
            (gx(g, db), gy(g, diode_out_db(db, thr, ratio, makeup, drive)))
        })
        .collect();
    let mut area = points.clone();
    area.push((gx(g, 0.0), gy(g, 0.0)));
    area.push((gx(g, IN_LO), gy(g, IN_LO)));
    p.c.fill_polygon(&area, accent.with_alpha(if bypass { 10 } else { 26 }));
    p.c.polyline(&points, 2.2, accent);

    // The T handle bends the curve at the threshold; the R handle jumps between the stepped ratios at the top.
    let t_at = (gx(g, thr.clamp(IN_LO, 0.0)), gy(g, diode_out_db(thr, thr, ratio, makeup, drive)));
    let r_at = (gx(g, 0.0), gy(g, diode_out_db(0.0, thr, ratio, makeup, drive)));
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

    // The ball: where the detector is, and where the curve (drive included) puts it.
    let live = p.telemetry.curve(1);
    let ball = if live[0].is_finite() && live[1].is_finite() && live[2].is_finite() {
        let lv = live[0].clamp(IN_LO, 0.0);
        let out = diode_out_from_detector(live[0], live[1], live[2], drive);
        Some((gx(g, lv), gy(g, out.clamp(OUT_LO, OUT_LO + OUT_SPAN)), gy(g, lv)))
    } else {
        None
    };
    if let Some((bx, by, diag)) = ball {
        if !bypass && (diag - by).abs() > 0.5 { p.c.line(bx, diag, bx, by, 1.6, secondary.with_alpha(170)); }
        p.c.fill_circle(bx, by, 5.6, Color::rgb(0x0b0d11).with_alpha(230));
        p.c.fill_circle(bx, by, 4.2, if bypass { white.with_alpha(120) } else { white });
        p.c.stroke_circle(bx, by, 6.2, 1.2, accent.with_alpha(if bypass { 70 } else { 220 }));
    }

    // Right panel: live numbers, the settings the figure owns and a reduction bar.
    let side = Rect::new(g.right() + 24.0, p.plot.y + 8.0, p.plot.right() - g.right() - 32.0, p.plot.h - 16.0);
    let y0 = side.y;
    p.c.line(side.x - 10.0, side.y + 4.0, side.x - 10.0, side.bottom() - 4.0, 1.0, white.with_alpha(14));
    let col = side.w / 3.0;
    let gr = if live[1].is_finite() { live[1].max(0.0) } else { f32::NAN };
    let lv = if live[0].is_finite() { live[0] } else { f32::NAN };
    let out_db = if lv.is_finite() && gr.is_finite() && live[2].is_finite() {
        diode_out_from_detector(lv, gr, live[2], drive)
    } else {
        f32::NAN
    };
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
    let body = machine::DIODE_COMP.within(Rect::new(side.x - 6.0, y0 + 52.0, side.w + 10.0, side.bottom() - y0 - 50.0), 0.0);
    machine::DIODE_COMP.add(p.c, body, if bypass { 0.35 } else { 1.0 });
    if !bypass && lv.is_finite() { machine::DIODE_COMP.glow(p.c, body, 0.7 * ((lv + 50.0) / 50.0).clamp(0.0, 1.0)); }
    machine::DIODE_DIAL.lean(p.c, body, machine::taken(gr, 20.0));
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

pub struct DiodeComp {
    rate: f32,
    fresh: bool,
    /// Linear makeup, the drive blend weight and the auto-release memory, all smoothed.
    makeup: f32,
    drive: f32,
    hold: f32,
    env: [PeakEnv; 2],
    red: f32,
    /// The eight-sample line that lines up the clean path with the oversampled diode stage.
    line: [[f32; LATE]; 2],
    at: usize,
    drive_stage: Oversampler,
    shown: [f32; 3],
}

impl AqEffect for DiodeComp {
    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1_000.0 { rate } else { 48_000.0 };
        DiodeComp {
            rate,
            fresh: true,
            makeup: 1.0,
            drive: 0.0,
            hold: 0.0,
            env: Default::default(),
            red: 0.0,
            line: [[0.0; LATE]; 2],
            at: 0,
            drive_stage: Oversampler::with_half_taps(OversampleFactor::X2, 2, LATE),
            shown: [f32::NAN; 3],
        }
    }

    fn reset(&mut self) {
        self.fresh = true;
        self.hold = 0.0;
        self.env = Default::default();
        self.red = 0.0;
        self.line = [[0.0; LATE]; 2];
        self.at = 0;
        self.drive_stage.reset();
        self.shown = [f32::NAN; 3];
    }

    fn latency(&self) -> u32 {
        LATE as u32
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let rate = self.rate;
        let thr = p.f(P_THR);
        let ratio = RATIOS[p.i(P_RATIO).clamp(0, 4) as usize];
        let attack = p.f(P_ATTACK).max(0.01);
        let auto = p.i(P_RELEASE) != 0;
        let drive_db = p.f(P_DRIVE);
        let makeup_db = p.f(P_MAKEUP);

        let ca = 1.0 - (-1.0 / (attack * 0.001 * rate)).exp();
        let h_coef = 1.0 - (-1.0 / (AUTO_HOLD_MS * 0.001 * rate)).exp();
        let fast_cr = 1.0 - (-1.0 / (FAST_RELEASE_MS * 0.001 * rate)).exp();
        let makeup_to = 10f32.powf(makeup_db / 20.0);
        let drive_to = drive_amount(drive_db);
        let glide = 1.0 - (-1.0 / (0.008 * rate)).exp();
        if self.fresh {
            self.makeup = makeup_to;
            self.drive = drive_to;
            self.fresh = false;
        }

        let n = left.len().min(right.len());
        let mut out_peak = 0.0f32;
        let mut most = 0.0f32;
        let mut shown_level = f32::NAN;
        let mut shown_red = 0.0f32;
        for i in 0..n {
            let x = [clean(left[i]), clean(right[i])];
            let e = [self.env[0].next(x[0]), self.env[1].next(x[1])];
            let level = level_db(e[0].max(e[1]));
            let target = diode_reduction_db(level, thr, ratio);

            // The auto release remembers how long the reduction has been asked for, and lets go slower after that.
            if auto && target > 0.05 && target >= self.red {
                self.hold += (1.0 - self.hold) * h_coef;
            } else if self.red <= 0.01 && target <= 0.0 {
                self.hold = 0.0;
            }
            let cr = if auto {
                1.0 - (-1.0 / ((AUTO_FAST_MS + (AUTO_SLOW_MS - AUTO_FAST_MS) * self.hold) * 0.001 * rate)).exp()
            } else {
                fast_cr
            };
            self.red += (target - self.red) * if target > self.red { ca } else { cr };

            self.makeup += (makeup_to - self.makeup) * glide;
            self.drive += (drive_to - self.drive) * glide;
            let gain = self.makeup * 10f32.powf(-self.red / 20.0);
            let z = [clean(x[0] * gain), clean(x[1] * gain)];

            // The diode stage runs at twice the rate; the clean path waits exactly as long.
            let wet = self.drive_stage.process_stereo(z[0], z[1], |v| diode_wet(v, self.drive));
            let at = self.at;
            let d0 = self.line[0][at];
            let d1 = self.line[1][at];
            self.line[0][at] = z[0];
            self.line[1][at] = z[1];
            self.at = (at + 1) % LATE;
            let k = self.drive.clamp(0.0, 1.0);
            let y = [d0 + (wet.0 - d0) * k, d1 + (wet.1 - d1) * k];
            let y = [clean(soft_ceiling(y[0])), clean(soft_ceiling(y[1]))];
            left[i] = y[0];
            right[i] = y[1];
            out_peak = out_peak.max(y[0].abs()).max(y[1].abs());
            most = most.max(self.red);
            shown_level = level;
            shown_red = self.red;
        }
        if n > 0 {
            self.shown = [shown_level, shown_red, 20.0 * self.makeup.max(1e-6).log10()];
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
    const CLAP_ID: &'static str = "com.aquila.studio.aq-diode-comp";
    const VST3_ID: [u8; 16] = [0xd9, 0x34, 0x68, 0x31, 0xcd, 0xe1, 0x53, 0x06, 0xe8, 0x5b, 0xd2, 0xb3, 0x72, 0x42, 0x81, 0xd3];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Compressor,
        aq_suite::nih_plug::prelude::ClapFeature::Distortion,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Dynamics,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = DiodeComp;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{impulse, level_at, max_step, sine, song, Stereo};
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
        run_effect::<DiodeComp>(RATE, &PARAMS, &s, &input, block, None)
    }

    /// Steady gain of a tone on each side, in dB, after two thirds of a second.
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
    fn gate1_diode_comp() {
        let profile = FxProfile { tail_s: 0.3, max_peak: 8.0, latency_48k: LATE as u32, opens_flat: true, ..FxProfile::BASE };
        audit_effect::<DiodeComp>("AQ Diode Comp", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn the_open_preset_is_the_sound_that_came_in_eight_samples_late() {
        let input = song(RATE, 48_000);
        let out = render(&[], input.clone(), 256);
        for n in 0..input.l.len() {
            let (want_l, want_r) = if n >= LATE { (input.l[n - LATE], input.r[n - LATE]) } else { (0.0, 0.0) };
            assert_eq!(out.l[n], want_l, "left at {n}");
            assert_eq!(out.r[n], want_r, "right at {n}");
        }
        // The impulse lands exactly eight samples late, whatever the rate and the block size.
        for (rate, block) in [(44_100.0f32, 7usize), (48_000.0, 1), (96_000.0, 64), (192_000.0, 2048)] {
            let frames = 4096;
            let imp = Stereo { l: impulse(frames, 300, 1.0), r: impulse(frames, 300, -1.0) };
            let s = steps(&[]);
            let out = run_effect::<DiodeComp>(rate, &PARAMS, &s, &imp, block, None);
            let top = out.l.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).map(|(k, _)| k).unwrap();
            assert_eq!(top, 300 + LATE, "rate {rate}, block {block}");
            let loudest = out.l[top];
            assert!(loudest > 0.9, "impulse came out at {loudest}");
        }
        // With drive on, the oversampled stage still answers at the declared latency to within a sample.
        let s = steps(&[("drive", "6"), ("threshold", "-30"), ("ratio", "2:1")]);
        let imp = Stereo { l: impulse(4096, 300, 0.5), r: impulse(4096, 300, 0.5) };
        let out = run_effect::<DiodeComp>(RATE, &PARAMS, &s, &imp, 64, None);
        let top = out.l.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).map(|(k, _)| k).unwrap();
        assert!((top as i64 - (300 + LATE) as i64).abs() <= 1, "driven impulse peaks at {top}");
    }

    #[test]
    fn stepped_ratios_are_the_ratios_they_say() {
        let t = -30.0f32;
        let levels = [12.0f32, 24.0];
        for (idx, ratio) in RATIOS.iter().enumerate().skip(1) {
            let ratio_text = RATIO_NAMES[idx];
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("threshold", "-30"), ("ratio", ratio_text), ("attack", "2 ms"), ("release", "Fast")]));
            let mut out_db = [0.0f64; 2];
            for (k, over) in levels.iter().enumerate() {
                let amp = 10f32.powf((t + over) / 20.0);
                let (gl, _) = gain(settings, 1_000.0, amp, amp);
                assert!((gl + f64::from(diode_reduction_db(t + over, t, *ratio))).abs() < 0.2, "{ratio_text} at T+{over}: {gl:.2} dB");
                out_db[k] = f64::from(*over) + gl;
            }
            let measured = (levels[1] - levels[0]) as f64 / (out_db[1] - out_db[0]);
            assert!((measured / f64::from(*ratio) - 1.0).abs() < 0.05, "{ratio_text}: measured {measured:.2}:1");
        }
        // 1:1 is transparent above the threshold too.
        let (g, _) = gain(&[("threshold", "-30"), ("ratio", "1:1")], 1_000.0, 0.5, 0.5);
        assert!(g.abs() < 0.02, "1:1 gain {g:.3} dB");
    }

    #[test]
    fn the_threshold_is_where_the_ratio_starts() {
        let t = -30.0f32;
        let settings = &[("threshold", "-30"), ("ratio", "4:1"), ("attack", "2 ms"), ("release", "Fast")];
        for below in [-8.0f32, -0.5] {
            let amp = 10f32.powf((t + below) / 20.0);
            let (g, _) = gain(settings, 1_000.0, amp, amp);
            assert!(g.abs() < 0.03, "below threshold at T{below}: {g:.3} dB");
        }
        for (over, want) in [(6.0f32, 4.5f64), (12.0, 9.0), (24.0, 18.0)] {
            let amp = 10f32.powf((t + over) / 20.0);
            let (g, _) = gain(settings, 1_000.0, amp, amp);
            assert!((g + want).abs() < 0.15, "T+{over}: {g:.2} dB, want -{want:.2}");
        }
    }

    #[test]
    fn attack_is_the_time_it_says_and_fast_release_lets_go_in_80_ms() {
        let window = 48usize;
        let peaks = |out: &[f32]| -> Vec<f32> { out.chunks_exact(window).map(|c| c.iter().fold(0.0f32, |m, v| m.max(v.abs()))).collect() };
        let attack_time = |attack: &'static str, amp: f32, tau_ms: f32| {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("threshold", "-30"), ("ratio", "4:1"), ("attack", attack), ("release", "Fast")]));
            let out = render(settings, Stereo::from_mono(sine(1_000.0, amp, 48_000, RATE)), 128);
            let target = diode_reduction_db(20.0 * amp.log10(), -30.0, 4.0);
            let env = peaks(&out.l);
            let red = |peak: f32| -20.0 * (peak / amp).max(1e-9).log10();
            let hit = env.iter().position(|p| red(*p) >= 0.632 * target).expect("attack never arrived");
            let ms = (hit * window) as f32 / RATE * 1000.0;
            assert!((ms / tau_ms - 1.0).abs() < 0.12, "{attack}: {ms:.2} ms to 63% (want {tau_ms})");
        };
        attack_time("20 ms", 0.5, 20.0);
        attack_time("3 ms", 0.5, 3.0);

        // Fast release: steady loud tone, then a tiny probe under the threshold to watch the reduction fall.
        let settings = &[("threshold", "-30"), ("ratio", "4:1"), ("attack", "2 ms"), ("release", "Fast")];
        let switch = 24_000usize;
        let mut l = sine(1_000.0, 0.5, switch, RATE);
        l.extend(sine(1_000.0, 0.001, 48_000, RATE));
        let out = render(settings, Stereo::from_mono(l), 128);
        let env = peaks(&out.l);
        let target = diode_reduction_db(20.0 * 0.5f32.log10(), -30.0, 4.0);
        let red = |peak: f32| 20.0 * (0.001f32 / peak.max(1e-9)).log10();
        // The eight-sample latency holds the loud last samples into the first probe window; start one window later.
        let start = switch / window + 1;
        let settled = -20.0 * (env[start - 2] / 0.5).max(1e-9).log10();
        assert!((settled - target).abs() < 0.3, "settled reduction {settled:.2} vs {target:.2}");
        let hit = (start..env.len()).find(|k| red(env[*k]) <= 0.368 * target).expect("release never fell");
        let switch_ms = switch as f32 / RATE * 1000.0;
        let ms = ((hit as f32 + 0.5) * window as f32 / RATE * 1000.0) - switch_ms;
        assert!((ms / 80.0 - 1.0).abs() < 0.15, "Fast release: {ms:.1} ms to 37% (want 80)");
    }

    #[test]
    fn auto_release_follows_how_long_the_sound_was_held() {
        let window = 48usize;
        let peaks = |out: &[f32]| -> Vec<f32> { out.chunks_exact(window).map(|c| c.iter().fold(0.0f32, |m, v| m.max(v.abs()))).collect() };
        let tau = |hold_ms: usize| -> f32 {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("threshold", "-30"), ("ratio", "4:1"), ("attack", "2 ms"), ("release", "Auto")]));
            let switch = hold_ms * 48;
            let mut l = sine(1_000.0, 0.5, switch, RATE);
            l.extend(sine(1_000.0, 0.001, 150_000, RATE));
            let out = render(settings, Stereo::from_mono(l), 128);
            let env = peaks(&out.l);
            let target = diode_reduction_db(20.0 * 0.5f32.log10(), -30.0, 4.0);
            let red = |peak: f32| 20.0 * (0.001f32 / peak.max(1e-9)).log10();
            let start = switch / window + 1;
            let settled = -20.0 * (env[start - 2] / 0.5).max(1e-9).log10();
            assert!((settled - target).abs() < 0.3, "settled reduction {settled:.2} vs {target:.2}");
            let hit = (start..env.len()).find(|k| red(env[*k]) <= 0.368 * target).expect("release never fell");
            let switch_ms = switch as f32 / RATE * 1000.0;
            ((hit as f32 + 0.5) * window as f32 / RATE * 1000.0) - switch_ms
        };
        let short = tau(40);
        let long = tau(1_000);
        // 40 ms of squeezing leaves the memory around 23 % full: about 60 + 540 * 0.23 = 186 ms.
        assert!((short - 186.0).abs() < 45.0, "auto after a short hit: {short:.1} ms");
        // A whole second fills it: close to the 600 ms slow end.
        assert!((long - 600.0).abs() < 80.0, "auto after a long hold: {long:.1} ms");
        assert!(long > short * 2.0, "auto should be program dependent: {short:.1} vs {long:.1} ms");
    }

    #[test]
    fn drive_adds_harmonics_that_grow_with_the_knob() {
        // A tone under the threshold: only the diode stage changes it.
        let amp = 0.35f32;
        let tone = Stereo::from_mono(sine(1_000.0, amp, 48_000, RATE));
        let thd = |drive: &'static str| -> (f64, f64) {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("threshold", "0"), ("ratio", "2:1"), ("drive", drive)]));
            let out = render(settings, tone.clone(), 256);
            let f1 = level_at(&out.l[24_000..], 1_000.0, RATE);
            let f3 = level_at(&out.l[24_000..], 3_000.0, RATE);
            let gain = 20.0 * (f1 / f64::from(amp)).max(1e-9).log10();
            (gain, 20.0 * (f3 / f1.max(1e-12)).max(1e-12).log10())
        };
        let (g0, h0) = thd("0");
        assert!(g0.abs() < 0.02, "clean gain {g0:.3} dB");
        assert!(h0 < -90.0, "clean third harmonic {h0:.1} dB");
        let (g3, h3) = thd("3");
        let (g6, h6) = thd("6");
        let (g9, h9) = thd("9");
        assert!(h3 > -42.0 && h3 < -30.0, "drive 3 dB: third harmonic {h3:.1} dB");
        assert!(h6 > h3 + 6.0, "more drive should add more harmonic: {h3:.1} -> {h6:.1} dB");
        assert!(h9 > h6 + 4.0, "more drive should add more harmonic: {h6:.1} -> {h9:.1} dB");
        // The diode curve keeps small-signal gain near unity; the fundamental only softens a little.
        for (g, d) in [(g3, 3), (g6, 6), (g9, 9)] {
            assert!(g < 0.2 && g > -4.0, "drive {d} dB: fundamental gain {g:.2} dB");
        }
    }

    #[test]
    fn makeup_is_the_gain_it_says_and_stereo_stays_linked() {
        let amp = 0.2f32;
        let quiet = Stereo::from_mono(sine(1_000.0, amp, 48_000, RATE));
        for makeup in ["0", "4", "9"] {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("threshold", "0"), ("ratio", "2:1"), ("makeup", makeup)]));
            let out = render(settings, quiet.clone(), 256);
            let got = 20.0 * (level_at(&out.l[24_000..], 1_000.0, RATE) / f64::from(amp)).log10();
            let want = makeup.parse::<f64>().unwrap();
            assert!((got - want).abs() < 0.08, "makeup {makeup}: {got:.3} dB");
        }
        // A loud left side turns the quiet right side down by the same amount: the bus stays together.
        let settings = &[("threshold", "-30"), ("ratio", "4:1"), ("attack", "5 ms"), ("release", "Fast")];
        let (gl, gr) = gain(settings, 1_000.0, 0.5, 0.02);
        assert!((gl - gr).abs() < 0.05, "linked: L {gl:.2}, R {gr:.2} dB");
        assert!((gl + f64::from(diode_reduction_db(20.0 * 0.5f32.log10(), -30.0, 4.0))).abs() < 0.25);
    }

    #[test]
    fn no_preset_goes_over_full_scale_on_a_song_at_any_rate_or_block() {
        let presets = resolve_params(&PARAMS, PRESETS);
        for (rate, blocks) in [(44_100.0f32, &[64usize, 2048][..]), (48_000.0, &[1, 7, 64, 2048][..]), (96_000.0, &[64, 2048][..]), (192_000.0, &[64, 2048][..])] {
            let input = song(rate, (4.0 * rate) as usize);
            let hot = Stereo { l: input.l.iter().map(|x| x * 4.0).collect(), r: input.r.iter().map(|x| x * 4.0).collect() };
            for block in blocks {
                for p in &presets {
                    let out = run_effect::<DiodeComp>(rate, &PARAMS, &p.steps, &input, *block, None);
                    let peak = 20.0 * out.l.iter().chain(&out.r).fold(1e-9f32, |m, x| m.max(x.abs())).log10();
                    assert!(peak <= 0.0, "preset {:?} at {rate} Hz block {block}: peak {peak:+.2} dBFS", p.name);
                    assert!(out.l.iter().chain(&out.r).all(|x| x.is_finite()), "preset {:?}: non-finite", p.name);
                    let out = run_effect::<DiodeComp>(rate, &PARAMS, &p.steps, &hot, *block, None);
                    let peak = out.l.iter().chain(&out.r).fold(0.0f32, |m, x| m.max(x.abs()));
                    assert!(peak <= LIMIT_TOP + 1e-5 && peak < 1.0, "preset {:?} at {rate} Hz block {block} on a hot song: peak {peak:.4}", p.name);
                }
            }
        }
    }

    #[test]
    fn silence_in_silence_out_and_nothing_left_after_a_burst() {
        for drive in ["0", "9"] {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("threshold", "-30"), ("ratio", "4:1"), ("drive", drive), ("makeup", "6")]));
            let s = steps(settings);
            let zeros = vec![0.0f32; 16_000];
            let out = run_effect::<DiodeComp>(RATE, &PARAMS, &s, &Stereo { l: zeros.clone(), r: zeros.clone() }, 256, None);
            assert!(out.l.iter().chain(&out.r).all(|x| *x == 0.0), "drive {drive}: silence produced a sound");
            let mut burst = vec![0.0f32; 38_400];
            for (i, x) in burst[..16_000].iter_mut().enumerate() {
                *x = 0.7 * (i as f32 * 0.07).sin();
            }
            let out = run_effect::<DiodeComp>(RATE, &PARAMS, &s, &Stereo { l: burst.clone(), r: burst }, 256, None);
            let tail = out.l[16_600..].iter().chain(&out.r[16_600..]).fold(0.0f32, |m, x| m.max(x.abs()));
            assert!(tail < 1e-7, "drive {drive}: after the burst the output is not silent: {tail}");
        }
    }

    #[test]
    fn moving_the_knobs_and_the_power_ring_do_not_click() {
        let frames = 96_000usize;
        let probe = smooth_probe(frames);
        let natural = max_step(&probe);
        let mut out = probe.clone();
        let mut dsp = DiodeComp::new(RATE);
        dsp.prepare(RATE);
        dsp.reset();
        let from = steps(&[("threshold", "-12"), ("ratio", "1:1"), ("drive", "0"), ("makeup", "0")]);
        let to = steps(&[("threshold", "-30"), ("ratio", "12:1"), ("drive", "9"), ("makeup", "7")]);
        let mut live = from.clone();
        for at in (0..frames).step_by(128) {
            let t = if at < frames / 2 { at as f32 / (frames / 2) as f32 } else { 1.0 - (at - frames / 2) as f32 / (frames / 2) as f32 };
            for k in [P_THR, P_RATIO, P_DRIVE, P_MAKEUP] {
                live[k] = (from[k] as f32 + (to[k] - from[k]) as f32 * t).round() as i32;
            }
            let params = ParamView { steps: &live, defs: &PARAMS };
            let mut cx = ProcessCtx {
                params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[],
                telemetry: &aq_suite::core::NoTelemetry, sample: at as u64,
            };
            dsp.process(&mut out.l[at..at + 128], &mut out.r[at..at + 128], &mut cx);
        }
        let heard = Stereo { l: out.l[LATE..].to_vec(), r: out.r[LATE..].to_vec() };
        let swept = max_step(&heard);
        assert!(swept < natural * 2.2 + 0.01, "knob sweep steps {swept:.4} vs natural {natural:.4}");

        // Power ring through the real wrapper: bypass on and off mid-probe, no click.
        let frames = 48_000usize;
        let probe = smooth_probe(frames);
        let natural = max_step(&probe);
        let mut out = probe.clone();
        let mut core = aq_suite::runtime::AqFxCore::<Plugin>::new();
        core.prepare(RATE);
        let mut live = steps(&[("threshold", "-24"), ("ratio", "4:1"), ("attack", "10 ms"), ("release", "Auto"), ("drive", "3"), ("makeup", "5")]);
        for at in (0..frames).step_by(128) {
            live[0] = if (16_000..32_000).contains(&at) { 1 } else { 0 };
            core.process_block(&mut out.l[at..at + 128], &mut out.r[at..at + 128], None, &live, 120.0, None, &[]);
        }
        let heard = Stereo { l: out.l[LATE..].to_vec(), r: out.r[LATE..].to_vec() };
        let bypassed = max_step(&heard);
        assert!(bypassed < natural * 2.0 + 0.03, "bypass on/off steps {bypassed:.4} vs natural {natural:.4}");
        let a = aq_suite::runtime::audit_bypass::<Plugin>().expect("bypass path");
        assert_eq!(a.latency, LATE as u32);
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
        // Ratio dot: drag to -17 dB of output at 0 dBFS; with T = -24 that is the 4:1 step (18 dB down).
        let r_from = (gx(g, 0.0), gy(g, 0.0));
        let r_to = (gx(g, 0.0), gy(g, -17.0));
        assert!(binding.editor.down(r_from.0, r_from.1, Btn::Left, mods, false, Some(&context)));
        for k in 1..=10 { binding.editor.moved(r_from.0 + (r_to.0 - r_from.0) * k as f32 / 10.0, r_from.1 + (r_to.1 - r_from.1) * k as f32 / 10.0); }
        binding.editor.up(Btn::Left, Some(&context));
        assert_eq!(binding.params.v(P_RATIO), 2, "ratio step after drag: {}", PARAMS[P_RATIO].text(binding.params.v(P_RATIO)));
        let heard: Vec<usize> = host.0.iter().map(|n| n.load(std::sync::atomic::Ordering::Relaxed)).collect();
        assert!(heard[0] == 2 && heard[2] == 2 && heard[1] >= 16, "{heard:?}");
        // The wheel steps the ratio up one notch when it is over the ratio dot.
        show();
        assert!(binding.editor.wheel(r_to.0, r_to.1, 1.0) && binding.params.v(P_RATIO) == 3);
    }
}
