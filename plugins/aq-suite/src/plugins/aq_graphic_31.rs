// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Graphic 31: thirty-one ISO one-third-octave bands from 20 Hz to 20 kHz on constant-Q bells, drawn as faders and
//! painted freely with the mouse, with the A/B compare of the window for two curves side by side.
//!
//! The bands are the ISO 266 preferred centre frequencies built from the constant-Q peaking design of R.
//! Bristow-Johnson, "Cookbook formulae for audio EQ biquad filter coefficients", 1994, with
//! Q = sqrt(2^(1/3)) / (2^(1/3) - 1) = 4.3185 for one third of an octave, the classic graphic-EQ Q (D. Self, "Small
//! Signal Audio Design", 3rd ed., 2020, ch. 15). The end of the chain bends anything above -1.4 dBFS so the output
//! never reaches full scale.

use aq_dsp::filter::{TptBiquad, BiquadKind, CONSTANT_Q_THIRD_OCTAVE, ISO31_CENTERS};
use aq_dsp::math::{flush, sanitize, soft_limit};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx};
use aq_suite::graph::{place_hz, Analyzer};
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::TEXT_AXIS;
use aq_ui::control::decibels;
use aq_ui::lemon_small_fx::view::{Hit, Target};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqMouse, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Font, Rect};

const BANDS: usize = 31;
const P_OUTPUT: usize = 1 + BANDS;

macro_rules! iso_bands {
    ($($id:literal $name:literal),* $(,)?) => {
        pub const PARAMS: [Param; BANDS + 2] = [
            power("bypass"),
            $(decibels($id, $name, -12, 12, 0),)*
            decibels("output", "Output", -12, 12, 0),
        ];
        /// Every band and the output trim live in the picture: no control card is left under it.
        const TOOL_IDS: &[&str] = &[$($id,)* "output"];
    };
}

iso_bands!(
    "g20" "20 Hz", "g25" "25 Hz", "g31" "31 Hz", "g40" "40 Hz", "g50" "50 Hz", "g63" "63 Hz", "g80" "80 Hz",
    "g100" "100 Hz", "g125" "125 Hz", "g160" "160 Hz", "g200" "200 Hz", "g250" "250 Hz", "g315" "315 Hz",
    "g400" "400 Hz", "g500" "500 Hz", "g630" "630 Hz", "g800" "800 Hz", "g1000" "1 kHz", "g1250" "1.25 kHz",
    "g1600" "1.6 kHz", "g2000" "2 kHz", "g2500" "2.5 kHz", "g3150" "3.15 kHz", "g4000" "4 kHz", "g5000" "5 kHz",
    "g6300" "6.3 kHz", "g8000" "8 kHz", "g10000" "10 kHz", "g12500" "12.5 kHz", "g16000" "16 kHz", "g20000" "20 kHz",
);

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Spectrum)
    .with_title("RESPONSE")
    .with_columns(1)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: TOOL_IDS, act });

aq_ui::aq_spec! {
    name: "AQ Graphic 31",
    short: "Graphic 31",
    about: "Thirty-one-band ISO one-third-octave graphic equalizer with constant-Q filters, A/B compare and free-hand curve drawing",
    category: "EQ",
    family: Eq,
    size: Flagship,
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
    ("Smile", &[("g50", "2"), ("g63", "2.5"), ("g80", "3"), ("g100", "3"), ("g125", "2.5"), ("g160", "1.5"), ("g2000", "0.5"), ("g2500", "1"), ("g3150", "2"), ("g4000", "2.5"), ("g5000", "3"), ("g6300", "3.5"), ("g8000", "3.5"), ("g10000", "3"), ("g12500", "3"), ("g16000", "2.5"), ("g20000", "2"), ("output", "-3")]),
    ("Frown", &[("g250", "1.5"), ("g315", "2.5"), ("g400", "3"), ("g500", "3.5"), ("g630", "3.5"), ("g800", "3"), ("g1000", "2.5"), ("g1250", "2"), ("g1600", "1.5"), ("g2000", "1"), ("output", "-2")]),
    ("Bass Lift", &[("g31", "3"), ("g40", "4"), ("g50", "4.5"), ("g63", "4.5"), ("g80", "4"), ("g100", "3"), ("g125", "2"), ("output", "-2.5")]),
    ("Sub Cut", &[("g20", "-6"), ("g25", "-5"), ("g31", "-4"), ("g40", "-3"), ("g50", "-2")]),
    ("Radio Voice", &[("g80", "-4"), ("g100", "-3"), ("g125", "-2"), ("g250", "-2"), ("g315", "-1.5"), ("g630", "2"), ("g800", "3"), ("g1000", "3"), ("g1250", "3"), ("g1600", "2.5"), ("g2000", "2"), ("g2500", "1.5"), ("g12500", "-4"), ("g16000", "-5"), ("g20000", "-5"), ("output", "-1.5")]),
    ("Telephone", &[("g20", "-8"), ("g25", "-8"), ("g31", "-7"), ("g40", "-6"), ("g50", "-5"), ("g63", "-4"), ("g80", "-3"), ("g100", "-2"), ("g125", "0"), ("g160", "2"), ("g200", "3"), ("g250", "3.5"), ("g315", "3.5"), ("g400", "3"), ("g500", "2.5"), ("g630", "2"), ("g800", "1.5"), ("g1000", "1"), ("g1250", "0.5"), ("g1600", "0"), ("g2000", "-1"), ("g2500", "-2"), ("g3150", "-3"), ("g4000", "-4"), ("g5000", "-5"), ("g6300", "-5"), ("g8000", "-6"), ("g10000", "-6"), ("g12500", "-7"), ("g16000", "-7"), ("g20000", "-7"), ("output", "-2")]),
    ("Vocal Air", &[("g250", "-1"), ("g315", "-1"), ("g2500", "1"), ("g3150", "2"), ("g4000", "2.5"), ("g5000", "3"), ("g6300", "3"), ("g8000", "3.5"), ("g10000", "3.5"), ("g12500", "3.5"), ("g16000", "3"), ("g20000", "3"), ("output", "-3")]),
    ("Drum Punch", &[("g50", "3"), ("g63", "3.5"), ("g80", "3.5"), ("g100", "3"), ("g125", "2"), ("g160", "-2"), ("g200", "-3"), ("g250", "-3"), ("g315", "-2.5"), ("g400", "-1.5"), ("g2500", "1.5"), ("g3150", "2"), ("g4000", "2.5"), ("g5000", "2.5"), ("g6300", "2"), ("output", "-2.5")]),
    ("Warm Bed", &[("g63", "2"), ("g80", "2.5"), ("g100", "2.5"), ("g125", "2"), ("g160", "1.5"), ("g200", "1"), ("g2500", "-1"), ("g3150", "-1.5"), ("g4000", "-2"), ("g5000", "-2"), ("g6300", "-2.5"), ("g8000", "-2.5"), ("g10000", "-2"), ("output", "-1")]),
    ("Bright Master", &[("g125", "-1"), ("g160", "-1"), ("g200", "-0.5"), ("g1000", "0.5"), ("g1250", "1"), ("g1600", "1.5"), ("g2000", "2"), ("g2500", "2"), ("g3150", "2.5"), ("g4000", "2.5"), ("g5000", "3"), ("g6300", "3"), ("g8000", "3.5"), ("g10000", "3.5"), ("g12500", "3"), ("g16000", "2.5"), ("g20000", "2"), ("output", "-2.5")]),
    ("Dark Master", &[("g50", "1.5"), ("g63", "2"), ("g80", "2"), ("g100", "2"), ("g125", "1.5"), ("g160", "1"), ("g200", "0.5"), ("g3150", "-1.5"), ("g4000", "-2"), ("g5000", "-2.5"), ("g6300", "-2.5"), ("g8000", "-3"), ("g10000", "-3"), ("g12500", "-3"), ("g16000", "-2.5"), ("g20000", "-2"), ("output", "-1")]),
    ("Room Tame", &[("g160", "-2"), ("g200", "-3"), ("g250", "-3.5"), ("g315", "-3.5"), ("g400", "-3"), ("g500", "-2.5"), ("g630", "-2"), ("g800", "-1.5"), ("g1000", "-1")]),
    ("Harsh Tame", &[("g2000", "-2"), ("g2500", "-3"), ("g3150", "-3.5"), ("g4000", "-3.5"), ("g5000", "-3"), ("g6300", "-2.5"), ("g8000", "-2"), ("g10000", "-1.5")]),
    ("Low End Tight", &[("g31", "-2"), ("g40", "-3"), ("g50", "-3.5"), ("g63", "-3"), ("g80", "-2.5"), ("g100", "-2"), ("g125", "-1"), ("g160", "1.5"), ("g200", "2"), ("g250", "2"), ("output", "-1")]),
    ("Open Top", &[("g250", "1.5"), ("g315", "1.5"), ("g400", "1"), ("g4000", "1"), ("g5000", "1.5"), ("g6300", "2"), ("g8000", "2.5"), ("g10000", "3"), ("g12500", "3.5"), ("g16000", "3.5"), ("g20000", "3"), ("output", "-2.5")]),
];

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 4;
const GLIDE_MS: f64 = 25.0;
/// Output safety: nothing bends below the knee, and nothing ever reaches the ceiling.
const KNEE: f32 = 0.85;
const CEIL: f32 = 0.995;

pub struct Graphic31 {
    rate: f32,
    ch: [[TptBiquad; BANDS]; 2],
    gains: [f32; BANDS],
    made: [f32; BANDS],
    /// A band at 0 dB has never been moved and its identity filter is skipped; the silence of its state is exact.
    active: [bool; BANDS],
    gain: f32,
    fresh: bool,
    since: usize,
    analyzer: Analyzer,
}

impl Graphic31 {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = if self.fresh { 1.0 } else { (1.0 - (-(STRIDE as f64) / (GLIDE_MS * 0.001 * f64::from(self.rate))).exp()) as f32 };
        self.gain += (10f32.powf(p.f(P_OUTPUT) / 20.0) - self.gain) * glide;
        for k in 0..BANDS {
            let want = p.f(1 + k).clamp(-12.0, 12.0);
            self.gains[k] += (want - self.gains[k]) * glide;
            let g = self.gains[k];
            if self.fresh || (self.made[k] - g).abs() > 1e-3 {
                self.made[k] = g;
                for c in 0..2 {
                    self.ch[c][k].set_freq_gain(ISO31_CENTERS[k], CONSTANT_Q_THIRD_OCTAVE, g);
                }
            }
            self.active[k] = g != 0.0;
        }
        self.fresh = false;
    }
}

impl AqEffect for Graphic31 {
    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1.0 { rate } else { 48_000.0 };
        let one: [TptBiquad; BANDS] =
            std::array::from_fn(|k| TptBiquad::new(BiquadKind::Peak, rate, ISO31_CENTERS[k], CONSTANT_Q_THIRD_OCTAVE, 0.0));
        Graphic31 { rate, ch: [one; 2], gains: [0.0; BANDS], made: [f32::NAN; BANDS], active: [false; BANDS], gain: 1.0, fresh: true, since: 0, analyzer: Analyzer::new(rate) }
    }

    fn reset(&mut self) {
        for c in 0..2 {
            for f in self.ch[c].iter_mut() {
                f.reset();
            }
        }
        self.analyzer.clear();
        self.fresh = true;
        self.since = 0;
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        for i in 0..n {
            if self.since % STRIDE == 0 {
                self.follow(&p);
            }
            self.since = self.since.wrapping_add(1);
            let gain = self.gain;
            let (mut yl, mut yr) = (sanitize(left[i]), sanitize(right[i]));
            for k in 0..BANDS {
                if self.active[k] {
                    yl = self.ch[0][k].process(yl);
                    yr = self.ch[1][k].process(yr);
                }
            }
            left[i] = flush(soft_limit(yl * gain, KNEE, CEIL));
            right[i] = flush(soft_limit(yr * gain, KNEE, CEIL));
        }
        self.analyzer.listen(&left[..n], &right[..n], cx.telemetry);
    }
}

// ------------------------------------------------------------------------------------------------------- the window

const GAIN_MAX: f32 = 12.0;
/// The short labels under every other band; the full names live on the parameters.
const LABELS: [&str; BANDS] = [
    "20", "25", "31", "40", "50", "63", "80", "100", "125", "160", "200", "250", "315", "400", "500", "630", "800", "1k",
    "1.25k", "1.6k", "2k", "2.5k", "3.15k", "4k", "5k", "6.3k", "8k", "10k", "12.5k", "16k", "20k",
];
const NONE: i32 = 0;
const FADER: i32 = 1;
const PAINT: i32 = 2;
const MASTER: i32 = 3;

/// The fader bank and the master trim beside it, inside the plot rectangle.
struct Bank {
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    col: f32,
    master: f32,
}

fn bank(plot: Rect) -> Bank {
    let left = plot.x + 26.0;
    let right = plot.right() - 48.0;
    let top = plot.y + 8.0;
    let bottom = plot.bottom() - 22.0;
    let col = (right - left) / BANDS as f32;
    let master = right + 24.0;
    Bank { left, right, top, bottom, col, master }
}

fn cx(b: &Bank, k: usize) -> f32 {
    b.left + (k as f32 + 0.5) * b.col
}

fn y_of(b: &Bank, db: f32) -> f32 {
    let mid = 0.5 * (b.top + b.bottom);
    mid - (db / GAIN_MAX).clamp(-1.0, 1.0) * 0.5 * (b.bottom - b.top)
}

fn db_of(b: &Bank, y: f32) -> f32 {
    let mid = 0.5 * (b.top + b.bottom);
    ((mid - y) / (0.5 * (b.bottom - b.top)) * GAIN_MAX).clamp(-GAIN_MAX, GAIN_MAX)
}

fn band_at(b: &Bank, x: f32) -> Option<usize> {
    (b.left..=b.right).contains(&x).then(|| (((x - b.left) / b.col).floor() as usize).min(BANDS - 1))
}

/// A gain in tenths of a dB, as the decibels scale counts it from -12 to +12.
fn d_step(v: f32) -> i32 {
    ((v + GAIN_MAX) * 10.0).round().clamp(0.0, 240.0) as i32
}

fn act(a: &mut AqAct) {
    let b = bank(a.plot);
    let model = a.model;
    let gains: [f32; BANDS] = std::array::from_fn(|k| PARAMS[1 + k].value(model.plain(PARAMS[1 + k].id).round() as i32));
    let out_db = PARAMS[P_OUTPUT].value(model.plain("output").round() as i32);
    let band = band_at(&b, a.x);
    let near_master = (a.x - b.master).abs() < 16.0;
    let push_gain = |set: &mut Vec<(&'static str, i32)>, k: usize, v: f32| {
        let st = d_step(v);
        if st != model.plain(PARAMS[1 + k].id).round() as i32 {
            set.push((PARAMS[1 + k].id, st));
        }
    };
    let push_out = |set: &mut Vec<(&'static str, i32)>, v: f32| {
        let st = d_step(v);
        if st != model.plain("output").round() as i32 {
            set.push((PARAMS[P_OUTPUT].id, st));
        }
    };
    match a.mouse {
        AqMouse::Press { double } => {
            *a.hand = [NONE; 4];
            if near_master {
                if double {
                    a.set.push((PARAMS[P_OUTPUT].id, PARAMS[P_OUTPUT].start));
                } else {
                    *a.hand = [MASTER, 0, 0, 0];
                }
            } else if let Some(k) = band {
                let cap_y = y_of(&b, gains[k]);
                if (a.y - cap_y).abs() < 14.0 {
                    if double {
                        a.set.push((PARAMS[1 + k].id, PARAMS[1 + k].start));
                    } else {
                        *a.hand = [FADER, k as i32, 0, 0];
                    }
                } else {
                    // Free hand: the band under the pointer takes the height, and the drag paints every band it crosses.
                    *a.hand = [PAINT, k as i32, (a.y * 100.0).round() as i32, 0];
                    let v = db_of(&b, a.y);
                    push_gain(&mut a.set, k, v);
                }
            }
        }
        AqMouse::Drag => match *a.hand {
            [FADER, k, ..] => push_gain(&mut a.set, k as usize, db_of(&b, a.y)),
            [MASTER, ..] => push_out(&mut a.set, db_of(&b, a.y)),
            [PAINT, last, ly, ..] => {
                if let Some(k) = band {
                    let l = (last as usize).min(BANDS - 1);
                    let y0 = ly as f32 / 100.0;
                    let (lo, hi) = if l <= k { (l, k) } else { (k, l) };
                    let span = k as f32 - l as f32;
                    for c in lo..=hi {
                        let t = if span.abs() < 0.5 { 1.0 } else { (c as f32 - l as f32) / span };
                        let yy = y0 + (a.y - y0) * t;
                        push_gain(&mut a.set, c, db_of(&b, yy));
                    }
                    a.hand[1] = k as i32;
                    a.hand[2] = (a.y * 100.0).round() as i32;
                }
            }
            _ => {}
        },
        AqMouse::Wheel(notches) => {
            if let Some(k) = band {
                push_gain(&mut a.set, k, (gains[k] + 0.5 * notches).clamp(-GAIN_MAX, GAIN_MAX));
            } else if near_master {
                push_out(&mut a.set, (out_db + 0.5 * notches).clamp(-GAIN_MAX, GAIN_MAX));
            }
        }
        AqMouse::Menu => {
            if let Some(k) = band {
                if gains[k] != 0.0 {
                    a.set.push((PARAMS[1 + k].id, PARAMS[1 + k].start));
                }
            } else if near_master {
                a.set.push((PARAMS[P_OUTPUT].id, PARAMS[P_OUTPUT].start));
            }
        }
        AqMouse::Release => {}
    }
}

fn pill(p: &mut AqPaint, text: &str, x: f32, y: f32, tone: Color) {
    let font = Font::new(10);
    let w = p.c.text_width(font, text) + 12.0;
    let r = p.plot;
    let x = x.clamp(r.x + w * 0.5 + 2.0, r.right() - w * 0.5 - 2.0);
    let y = y.clamp(r.y + 9.0, r.bottom() - 9.0);
    let box_r = Rect::new(x - w * 0.5, y - 8.0, w, 16.0);
    p.c.fill_rrect(box_r, 5.0, Color::rgb(0x0a0c10).with_alpha(228));
    p.c.text_center(font, box_r, tone, text);
}

fn draw(p: &mut AqPaint) {
    let b = bank(p.plot);
    let dim = p.dim_factor();
    let accent = p.ink(p.accent);
    let warm = p.ink(p.secondary);
    let white = Color::rgb(0xffffff);
    let gains: [f32; BANDS] = std::array::from_fn(|k| p.value(PARAMS[1 + k].id));
    let out_db = p.value("output");
    p.c.fill_rrect(p.plot, 6.0, Color::rgb(0x0a0c10).with_alpha(150));
    // The spectrum of what is coming out, behind the faders: the only thing in the picture that moves on its own.
    let heard = p.telemetry.curve(0);
    if heard.iter().any(|v| v.is_finite()) {
        let mut shape: Vec<(f32, f32)> = heard
            .iter()
            .enumerate()
            .filter(|(_, v)| v.is_finite())
            .map(|(i, db)| {
                let hz = place_hz(i);
                let x = b.left + (hz / 20.0).ln() / 1_000f32.ln() * (b.right - b.left);
                let y = b.bottom - ((db + 72.0) / 72.0).clamp(0.0, 1.0) * (b.bottom - b.top);
                (x, y)
            })
            .collect();
        if shape.len() > 1 {
            p.c.polyline(&shape, 1.0, warm.with_alpha((70.0 * dim).round() as u8));
            shape.push((b.right, b.bottom));
            shape.push((b.left, b.bottom));
            p.c.fill_polygon(&shape, warm.with_alpha((22.0 * dim).round() as u8));
        }
    }
    // The dB scale at the left, and the zero line through the whole bank.
    for db in [12.0f32, 6.0, 0.0, -6.0, -12.0] {
        let y = y_of(&b, db);
        p.c.line(b.left, y, b.right, y, 1.0, white.with_alpha(if db == 0.0 { 46 } else { 12 }));
        let label = if db == 0.0 { "0".to_string() } else { format!("{db:+.0}") };
        p.c.text(Font::new(10), p.plot.x + 5.0, y - 6.0, TEXT_AXIS, &label);
    }
    let held = p.hand.unwrap_or([NONE; 4]);
    let mouse = p.mouse;
    let in_bank_y = mouse.is_some_and(|m| m.1 >= b.top - 10.0 && m.1 <= b.bottom + 10.0);
    let hover_band = mouse.and_then(|m| if in_bank_y { band_at(&b, m.0) } else { None });
    let master_hover = mouse.is_some_and(|m| (m.0 - b.master).abs() < 16.0 && in_bank_y);
    // The curve the faders trace.
    let curve: Vec<(f32, f32)> = (0..BANDS).map(|k| (cx(&b, k), y_of(&b, gains[k]))).collect();
    if let Some(k) = hover_band {
        p.c.fill_rect(Rect::new(b.left + k as f32 * b.col, b.top, b.col, b.bottom - b.top), accent.with_alpha(14));
    }
    p.c.polyline(&curve, 1.2, accent.with_alpha((80.0 * dim).round() as u8));
    for k in 0..BANDS {
        let x = cx(&b, k);
        let gy = y_of(&b, gains[k]);
        let g0 = y_of(&b, 0.0);
        p.c.line(x, b.top, x, b.bottom, 1.0, white.with_alpha(14));
        let (ya, yb) = (gy.min(g0), gy.max(g0));
        if yb - ya > 0.5 {
            p.c.fill_rrect(Rect::new(x - 2.0, ya, 4.0, yb - ya), 2.0, accent.with_alpha((90.0 * dim).round() as u8));
        }
        let held_b = held[0] == FADER && held[1] == k as i32;
        let near = mouse.is_some_and(|m| m.0 >= b.left + k as f32 * b.col && m.0 <= b.left + (k as f32 + 1.0) * b.col && (m.1 - gy).abs() < 14.0);
        if held_b || near {
            p.c.fill_circle(x, gy, 12.0, accent.with_alpha(55));
        }
        let ink = if held_b || near { p.ink(Color::rgb(0xffffff)) } else { accent };
        p.c.fill_rrect(Rect::new(x - 8.0, gy - 3.5, 16.0, 7.0), 3.0, ink);
    }
    // The master trim on the right of the bank.
    let sx = b.right + 8.0;
    p.c.line(sx, b.top, sx, b.bottom, 1.0, white.with_alpha(16));
    p.c.line(b.master, b.top, b.master, b.bottom, 1.0, white.with_alpha(14));
    let my = y_of(&b, out_db);
    let m0 = y_of(&b, 0.0);
    let (ya, yb) = (my.min(m0), my.max(m0));
    if yb - ya > 0.5 {
        p.c.fill_rrect(Rect::new(b.master - 2.5, ya, 5.0, yb - ya), 2.5, warm.with_alpha((100.0 * dim).round() as u8));
    }
    let mhot = held[0] == MASTER || master_hover;
    if mhot {
        p.c.fill_circle(b.master, my, 14.0, p.ink(p.secondary.with_alpha(80)));
    }
    let mink = if mhot { p.ink(Color::rgb(0xffffff)) } else { warm };
    p.c.fill_rrect(Rect::new(b.master - 10.0, my - 4.0, 20.0, 8.0), 4.0, mink);
    p.c.text_center(Font::new(10), Rect::new(b.master - 18.0, b.bottom + 5.0, 36.0, 12.0), TEXT_AXIS, "OUT");
    // Frequency labels under every other band.
    for k in (0..BANDS).step_by(2) {
        p.c.text_center(Font::new(10), Rect::new(cx(&b, k) - 22.0, b.bottom + 5.0, 44.0, 12.0), TEXT_AXIS, LABELS[k]);
    }
    // The band or trim under the pointer says its name and its value.
    let hot = hover_band.or(if held[0] == FADER { Some(held[1] as usize) } else { None });
    if let Some(k) = hot {
        let text = format!("{} {:+.1} dB", PARAMS[1 + k].name, gains[k]);
        let tone = if p.bypassed { TEXT_AXIS } else { p.accent };
        pill(p, &text, cx(&b, k), p.plot.y + 15.0, tone);
    } else if mhot {
        let text = format!("OUT {:+.1} dB", out_db);
        let tone = if p.bypassed { TEXT_AXIS } else { p.secondary };
        pill(p, &text, b.master, p.plot.y + 15.0, tone);
    }
    // What the mouse can take hold of, for the host's parameter menu.
    for k in 0..BANDS {
        let x = cx(&b, k);
        let gy = y_of(&b, gains[k]);
        p.params.push(Hit { r: Rect::new(x - 9.0, gy - 8.0, 18.0, 16.0), t: Target::Knob(PARAMS[1 + k].id.to_string()) });
    }
    p.params.push(Hit { r: Rect::new(b.master - 11.0, my - 8.0, 22.0, 16.0), t: Target::Knob(PARAMS[P_OUTPUT].id.to_string()) });
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-graphic-31";
    const VST3_ID: [u8; 16] = [0x43, 0x2e, 0xbf, 0xe6, 0x38, 0x6f, 0xee, 0x59, 0x37, 0xc6, 0xd9, 0x6d, 0x63, 0x10, 0x09, 0x1a];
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
    type Dsp = Graphic31;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, null_db, sine, song, white_noise, Stereo};
    use aq_suite::bench::run_effect;
    use aq_suite::core::TelemetrySink;
    use aq_suite::gate1::{audit_effect, FxProfile};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;

    fn steps(settings: &[(&'static str, &'static str)]) -> Vec<i32> {
        let row: &'static [(&'static str, &'static str)] = Box::leak(settings.to_vec().into_boxed_slice());
        let bank: PresetTable = Box::leak(Box::new([("Test", row)]));
        resolve_params(&PARAMS, bank).remove(0).steps
    }

    fn play(settings: &[(&'static str, &'static str)], input: &Stereo) -> Stereo {
        run_effect::<Graphic31>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    fn gain(settings: &[(&'static str, &'static str)], hz: f64, amp: f32) -> f64 {
        let (frames, from) = if hz < 63.0 { (144_000usize, 72_000usize) } else { (72_000usize, 40_000usize) };
        let input = Stereo::from_mono(sine(hz, amp, frames, RATE));
        let out = play(settings, &input).l;
        20.0 * (level_at(&out[from..], hz, RATE) / f64::from(amp)).max(1e-9).log10()
    }

    fn one_band(k: usize, v: &'static str) -> &'static [(&'static str, &'static str)] {
        Box::leak(Box::new([(PARAMS[1 + k].id, v)]))
    }

    #[test]
    fn gate1_graphic_31() {
        let profile = FxProfile { tail_s: 0.5, max_peak: 1.0, opens_flat: true, ..FxProfile::BASE };
        audit_effect::<Graphic31>("AQ Graphic 31", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn flat_is_the_sound_itself() {
        let noise = white_noise(19, 0.3, 24_000);
        let out = play(&[], &Stereo::from_mono(noise.clone()));
        assert!(null_db(&out.l, &noise) < -120.0, "{}", null_db(&out.l, &noise));
        for hz in [25.0, 100.0, 1_000.0, 8_000.0, 18_000.0] {
            assert!(gain(&[], hz, 0.1).abs() < 0.05, "{hz}: {}", gain(&[], hz, 0.1));
        }
    }

    #[test]
    fn every_one_of_the_thirty_one_bands_lifts_its_own_third_of_an_octave() {
        for k in 0..BANDS {
            let hz = f64::from(ISO31_CENTERS[k]);
            let got = gain(one_band(k, "6"), hz, 0.08);
            assert!((got - 6.0).abs() < 0.3, "band {k} ({hz} Hz): {got:.2} dB");
        }
        for k in [4usize, 17, 27] {
            let hz = f64::from(ISO31_CENTERS[k]);
            let got = gain(one_band(k, "-6"), hz, 0.08);
            assert!((got + 6.0).abs() < 0.3, "band {k} cut ({hz} Hz): {got:.2} dB");
        }
        // A band one octave away is left alone, and a band at the far end too.
        let mid = 17; // 1 kHz
        assert!(gain(one_band(mid, "6"), 2_000.0, 0.08).abs() < 0.6);
        assert!(gain(one_band(mid, "6"), 4_000.0, 0.08).abs() < 0.2);
        assert!(gain(one_band(mid, "6"), 100.0, 0.08).abs() < 0.05);
        // The neighbour a third of an octave away still hears some of it: the bands overlap like a graphic EQ.
        assert!(gain(one_band(mid, "6"), 1_250.0, 0.08) > 0.7);
    }

    #[test]
    fn the_bands_are_constant_q_so_their_shape_does_not_change_with_the_gain() {
        let mid = 17; // 1 kHz
        let wide_norm = gain(one_band(mid, "3"), 2_000.0, 0.08) / 3.0;
        let big_norm = gain(one_band(mid, "12"), 2_000.0, 0.08) / 12.0;
        assert!((wide_norm - big_norm).abs() < 0.02, "+3 gives {wide_norm:.3} of its dB at 2 kHz, +12 gives {big_norm:.3}");
        let cut_big = gain(one_band(mid, "-12"), 2_000.0, 0.08) / 12.0;
        let cut_small = gain(one_band(mid, "-3"), 2_000.0, 0.08) / 3.0;
        assert!((cut_big - cut_small).abs() < 0.02, "cuts keep the same shape: {cut_big:.3} against {cut_small:.3}");
        assert!(gain(one_band(mid, "12"), 1_000.0, 0.08) > 11.6);
        assert!(gain(one_band(mid, "-12"), 1_000.0, 0.08) < -11.6);
    }

    #[test]
    fn the_output_trim_scales_everything_and_the_ceiling_holds() {
        for db in [-9, -3, 4] {
            let set: &'static [(&str, &str)] = Box::leak(Box::new([("output", Box::leak(db.to_string().into_boxed_str()) as &str)]));
            let got = gain(set, 1_000.0, 0.05);
            assert!((got - f64::from(db)).abs() < 0.1, "output {db}: {got:.2}");
        }
        let music = song(RATE, 48_000);
        let all: &'static [(&'static str, &'static str)] = Box::leak(Box::new(
            PARAMS[1..=BANDS].iter().map(|p| (p.id, "12")).chain(std::iter::once(("output", "12"))).collect::<Vec<_>>().into_boxed_slice(),
        ));
        let out = play(all, &music);
        assert!(out.iter().all(f32::is_finite));
        assert!(out.peak() <= CEIL + 1e-4, "{:.3}", out.peak());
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
    fn faders_free_hand_drawing_master_trim_and_ab_compare_all_work_from_the_picture() {
        use aq_ui::lemon_small_fx::editor::{Btn, Extension, Mods};
        use aq_ui::AqTarget;
        let binding = aq_ui::AqBinding::new(&AQ, aq_ui::AqPresetBank::from_entries(&AQ, PRESETS));
        let (w, h) = AQ.size.dims();
        let show = || {
            for scale in [1.0f32, 1.5] {
                let mut c = os_ui::Canvas::new((w as f32 * scale).round() as u32, (h as f32 * scale).round() as u32, scale).unwrap();
                let _ = binding.editor.render_view(&mut c, &binding.model());
                assert!(binding.editor.render_issues().is_empty(), "{scale}×: {:?}", binding.editor.render_issues());
            }
        };
        show();
        assert!(AQ.tab_params(0).is_empty(), "the picture is the whole interface");
        let b = bank(binding.editor.frame().plot.unwrap());
        let host = std::sync::Arc::new(Host::default());
        let context: std::sync::Arc<dyn aq_suite::nih_plug::prelude::GuiContext> = host.clone();
        let mods = Mods { ctrl: false, shift: false, alt: false };
        let gain_of = |k: usize| {
            let p = &PARAMS[1 + k];
            p.value(binding.params.v(1 + k))
        };
        let out_of = || PARAMS[P_OUTPUT].value(binding.params.v(P_OUTPUT));
        let drag = |from: (f32, f32), to: (f32, f32)| {
            assert!(binding.editor.down(from.0, from.1, Btn::Left, mods, false, Some(&context)));
            for k in 1..=10 {
                binding.editor.moved(from.0 + (to.0 - from.0) * k as f32 / 10.0, from.1 + (to.1 - from.1) * k as f32 / 10.0);
            }
            binding.editor.up(Btn::Left, Some(&context));
        };
        let heard = || -> Vec<usize> { host.0.iter().map(|n| n.load(std::sync::atomic::Ordering::Relaxed)).collect() };
        // One fader: the 1 kHz band up to +6 dB.
        let k = 17;
        let h0 = heard();
        drag((cx(&b, k), y_of(&b, 0.0)), (cx(&b, k), y_of(&b, 6.0)));
        assert!((gain_of(k) - 6.0).abs() < 0.15, "fader: {}", gain_of(k));
        let h1 = heard();
        assert!(h1[0] == h0[0] + 1 && h1[2] == h0[2] + 1, "one fader is one gesture: {h0:?} -> {h1:?}");
        // Free hand: draw down from 4.5 dB at 40 Hz to 1.5 dB at 125 Hz across the bands in between.
        let (from_k, to_k) = (3usize, 8usize);
        let (from_y, to_y) = (y_of(&b, 4.5), y_of(&b, 1.5));
        let h1 = heard();
        assert!(binding.editor.down(cx(&b, from_k), from_y, Btn::Left, mods, false, Some(&context)));
        for i in 1..=12 {
            let t = i as f32 / 12.0;
            binding.editor.moved(cx(&b, from_k) + (cx(&b, to_k) - cx(&b, from_k)) * t, from_y + (to_y - from_y) * t);
        }
        binding.editor.up(Btn::Left, Some(&context));
        assert!((gain_of(from_k) - 4.5).abs() < 0.35, "40 Hz drawn at {}", gain_of(from_k));
        assert!((gain_of(to_k) - 1.5).abs() < 0.35, "125 Hz drawn at {}", gain_of(to_k));
        let middle = gain_of(5);
        assert!((2.5..=4.0).contains(&middle), "63 Hz drawn in between: {middle:.2}");
        assert!(gain_of(from_k - 1).abs() < 0.01 && gain_of(to_k + 1).abs() < 0.01, "the stroke stays between its ends");
        let h2 = heard();
        let touched = h2[0] - h1[0];
        assert!((5..=8).contains(&touched), "the free-hand stroke touched {touched} bands in one drag");
        assert_eq!(h2[0], h2[2], "every band of the stroke was closed once");
        // The master trim at the right.
        let h2 = heard();
        drag((b.master, y_of(&b, 0.0)), (b.master, y_of(&b, -3.0)));
        assert!((out_of() + 3.0).abs() < 0.15, "output trim {}", out_of());
        let h3 = heard();
        assert!(h3[0] == h2[0] + 1 && h3[2] == h2[2] + 1, "master trim is one gesture");
        // Wheel over the 1 kHz fader, then a double click clears it.
        show();
        assert!(binding.editor.wheel(cx(&b, k), y_of(&b, gain_of(k)), 2.0));
        assert!((gain_of(k) - 7.0).abs() < 0.11, "wheel: {}", gain_of(k));
        show();
        assert!(binding.editor.down(cx(&b, k), y_of(&b, gain_of(k)), Btn::Left, mods, true, Some(&context)));
        binding.editor.up(Btn::Left, Some(&context));
        assert!(gain_of(k).abs() < 0.01, "double-click: {}", gain_of(k));
        // A/B compare: load a curve in A, switch to B, draw a new one, and come back to A unchanged.
        let smile = PRESETS.iter().position(|(n, _)| *n == "Smile").unwrap();
        let _ = binding.editor.apply_preset(smile);
        show();
        assert!(gain_of(k).abs() < 0.01 && (gain_of(7) - 3.0).abs() < 0.15 && (gain_of(8) - 2.5).abs() < 0.15, "Smile loaded");
        assert!(binding.editor.click_target(&AqTarget::AbB), "B button");
        show();
        drag((cx(&b, k), y_of(&b, 0.0)), (cx(&b, k), y_of(&b, 6.0)));
        assert!((gain_of(k) - 6.0).abs() < 0.15);
        assert!(binding.editor.click_target(&AqTarget::AbA), "A button");
        show();
        assert!(gain_of(k).abs() < 0.01, "A kept its own curve: {}", gain_of(k));
        assert!((gain_of(7) - 3.0).abs() < 0.15 && (gain_of(8) - 2.5).abs() < 0.15);
        assert!(binding.editor.click_target(&AqTarget::AbB), "B button again");
        show();
        assert!((gain_of(k) - 6.0).abs() < 0.15, "B kept the curve drawn after the switch: {}", gain_of(k));
    }

    struct Heard(std::sync::Mutex<Vec<f32>>);
    impl TelemetrySink for Heard {
        fn meter(&self, _: f32, _: f32) {}
        fn curve(&self, which: usize, values: &[f32]) {
            if which == 0 {
                *self.0.lock().unwrap() = values.to_vec();
            }
        }
    }

    #[test]
    fn the_picture_behind_the_faders_is_the_real_spectrum_of_the_output() {
        let heard = Heard(std::sync::Mutex::default());
        let input = Stereo::from_mono(sine(1_000.0, 0.3, 24_000, RATE));
        let steps = steps(&[]);
        let _ = aq_suite::bench::run_effect_ctx::<Graphic31>(RATE, &PARAMS, &steps, &input, 128, None, &heard, 120.0, None, &[]);
        let seen = heard.0.lock().unwrap().clone();
        assert!(!seen.is_empty(), "the analyzer published nothing");
        let top = (0..seen.len()).max_by(|a, b| seen[*a].total_cmp(&seen[*b])).unwrap();
        assert!((place_hz(top) / 1_000.0).ln().abs() < 0.12, "top at {:.0} Hz", place_hz(top));
        assert!(seen[top] > -20.0, "a full enough tone reads {:.1} dB", seen[top]);
    }
}
