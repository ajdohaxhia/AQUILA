// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Tube Program EQ: a passive valve program equalizer with a low boost and a low cut that can work together, a
//! broad high boost, and the colour of an iron transformer whose amount is up to the player.
//!
//! The low boost shelf sits half an octave above the low cut, so boosting and cutting the lows at once keeps a tight
//! bump where the cut leaves the sub alone. The shelves and the broad bell use the bilinear designs of R.
//! Bristow-Johnson, "Cookbook formulae for audio EQ biquad filter coefficients", 1994. The colour stage is a biased
//! saturator with its small-signal gain normalised and its level matched at a typical playing level: a transformer
//! carries third-harmonic iron colour and, when the valve leans, a little second harmonic as well. The end of the chain
//! bends anything above -1.4 dBFS so the output never reaches full scale.

use aq_dsp::filter::{BiquadCoeffs, BiquadKind, TptBiquad};
use aq_dsp::math::{flush, sanitize, soft_limit};
use aq_suite::bend::Bend;
use aq_suite::core::{AqEffect, ParamView, ProcessCtx};
use aq_suite::graph::{Analyzer, Graph};
use aq_suite::{machine, picture};
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::{CORAL, TEXT, TEXT_AXIS};
use aq_ui::control::{decibels, names, percent, Scale};
use aq_ui::lemon_small_fx::view::{Hit, Target};
use aq_ui::power;
use aq_ui::{AqAct, AqCard, AqLayout, AqMouse, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Font, Rect};

const P_LOW_BOOST: usize = 1;
const P_LOW_CUT: usize = 2;
const P_LOW_HZ: usize = 3;
const P_HIGH_BOOST: usize = 4;
const P_HIGH_HZ: usize = 5;
const P_COLOR: usize = 6;
const P_OUTPUT: usize = 7;

pub const PARAMS: [Param; 8] = [
    power("bypass"),
    decibels("low_boost", "Low Boost", 0, 12, 0),
    decibels("low_cut", "Low Cut", 0, 12, 0),
    names("low_hz", "Low Freq", &["30 Hz", "60 Hz", "100 Hz"], 2),
    decibels("high_boost", "High Boost", 0, 12, 0),
    names("high_hz", "High Freq", &["4 kHz", "8 kHz", "12 kHz"], 1),
    percent("color", "Color", 0, 100, 0),
    decibels("output", "Output", -12, 12, 0),
];

const CARDS: &[AqCard] = &[AqCard::new("", &["low_boost", "low_cut", "low_hz", "high_boost", "high_hz", "color", "output"]).columns(5)];
const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::EqCurve)
    .with_title("RESPONSE")
    .with_columns(7)
    .with_cards(CARDS)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Tube Program EQ",
    short: "Tube Program EQ",
    about: "Passive valve program equalizer with simultaneous low boost and cut, broad high boost and transformer color",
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
    ("Classic Low Bump", &[("low_boost", "6"), ("low_cut", "5"), ("low_hz", "100 Hz"), ("output", "-1")]),
    ("Deep Sub", &[("low_boost", "5"), ("low_hz", "30 Hz"), ("output", "-1")]),
    ("Round Bottom", &[("low_boost", "7"), ("low_cut", "2"), ("low_hz", "100 Hz"), ("output", "-1.5")]),
    ("Tight Kick", &[("low_boost", "6"), ("low_cut", "6"), ("low_hz", "60 Hz"), ("output", "-1.5")]),
    ("Airy Top", &[("high_boost", "6"), ("high_hz", "12 kHz"), ("output", "-2")]),
    ("Broad Presence", &[("high_boost", "5"), ("high_hz", "4 kHz"), ("output", "-1.5")]),
    ("Silky", &[("high_boost", "5"), ("high_hz", "8 kHz"), ("low_cut", "2"), ("low_hz", "60 Hz"), ("output", "-1.5")]),
    ("Warm Voice", &[("low_boost", "3"), ("low_cut", "2"), ("low_hz", "100 Hz"), ("high_boost", "3"), ("high_hz", "8 kHz"), ("color", "45"), ("output", "-1.5")]),
    ("Lifted Vocal", &[("low_boost", "2"), ("low_cut", "4"), ("low_hz", "100 Hz"), ("high_boost", "4"), ("high_hz", "8 kHz"), ("color", "25"), ("output", "-1.5")]),
    ("Tube Glue", &[("low_boost", "3"), ("low_cut", "2"), ("low_hz", "60 Hz"), ("high_boost", "2"), ("high_hz", "4 kHz"), ("color", "60"), ("output", "-2")]),
    ("Fat Drums", &[("low_boost", "6"), ("low_cut", "3"), ("low_hz", "60 Hz"), ("high_boost", "3"), ("high_hz", "4 kHz"), ("color", "35"), ("output", "-2")]),
    ("Old Broadcast", &[("low_boost", "4"), ("low_cut", "4"), ("low_hz", "100 Hz"), ("high_boost", "5"), ("high_hz", "4 kHz"), ("color", "80"), ("output", "-3")]),
    ("Gentle Cut", &[("low_cut", "5"), ("low_hz", "30 Hz"), ("output", "-0.5")]),
    ("Bass Solo", &[("low_boost", "8"), ("low_hz", "60 Hz"), ("low_cut", "2"), ("output", "-2")]),
    ("Bold Mid", &[("low_boost", "5"), ("low_hz", "100 Hz"), ("high_boost", "3"), ("high_hz", "4 kHz"), ("color", "50"), ("output", "-2")]),
];

// -------------------------------------------------------------------------------------------------------- the sound

/// The low boost shelf sits at twice the selected low frequency; the low cut at the selected frequency.
const BOOST_CORNER: f32 = 2.0;
/// A broad low Q for both low shelves and the broad high bell.
const SHELF_Q: f32 = std::f32::consts::FRAC_1_SQRT_2;
const HIGH_Q: f32 = 0.7;
const LOW_FREQS: [f32; 3] = [30.0, 60.0, 100.0];
const HIGH_FREQS: [f32; 3] = [4_000.0, 8_000.0, 12_000.0];
/// Settings are followed every this many samples; between, the filters glide.
const STRIDE: usize = 16;
const GLIDE_MS: f64 = 15.0;
/// Output safety: nothing bends below the knee, and nothing ever reaches the ceiling.
const KNEE: f32 = 0.85;
const CEIL: f32 = 0.995;

fn low_hz_of(step: i32) -> f32 {
    LOW_FREQS[step.clamp(0, 2) as usize]
}

fn high_hz_of(step: i32) -> f32 {
    HIGH_FREQS[step.clamp(0, 2) as usize]
}

/// The response of the three bands at `hz`, in dB, exactly as the filters are designed.
fn response_db(low_boost: f32, low_cut: f32, low_hz: f32, high_boost: f32, high_hz: f32, hz: f32, rate: f32) -> f32 {
    let m = |kind: BiquadKind, hz0: f32, q: f32, gain: f32| BiquadCoeffs::design(kind, rate, hz0, q, gain).response(hz, rate).magnitude();
    let boost = m(BiquadKind::LowShelf, low_hz * BOOST_CORNER, SHELF_Q, low_boost);
    let cut = m(BiquadKind::LowShelf, low_hz, SHELF_Q, -low_cut);
    let high = m(BiquadKind::Peak, high_hz, HIGH_Q, high_boost);
    (20.0 * (boost * cut * high).max(1e-12).log10()) as f32
}

/// What the transformer does to one sample: a biased tanh, normalised to unity for quiet sounds.
#[inline]
fn shaped(x: f32, amount: f32) -> f32 {
    if amount <= 1e-6 {
        return x;
    }
    let drive = 1.0 + 4.0 * amount;
    let bias = 0.30 * amount;
    let rest = bias.tanh();
    ((drive * x + bias).tanh() - rest) / (drive * (1.0 - rest * rest))
}

/// The makeup that keeps a typical playing level where it was as the colour rises.
fn makeup(amount: f32) -> f32 {
    if amount <= 1e-6 {
        return 1.0;
    }
    const N: usize = 128;
    let mut sum = 0.0f32;
    for i in 0..N {
        let x = 0.25 * (std::f32::consts::TAU * i as f32 / N as f32).sin();
        let y = shaped(x, amount);
        sum += y * y;
    }
    let rms = (sum / N as f32).max(1e-12).sqrt();
    (0.25 / std::f32::consts::SQRT_2) / rms
}

#[derive(Clone, Copy)]
struct Filters {
    cut: TptBiquad,
    boost: TptBiquad,
    high: TptBiquad,
}

pub struct TubeProgramEq {
    rate: f32,
    ch: [Filters; 2],
    low_boost: f32,
    low_cut: f32,
    log_low: f32,
    high_boost: f32,
    log_high: f32,
    color: f32,
    comp: f32,
    gain: f32,
    made: (f32, f32, f32, f32, f32),
    bend: Bend,
    fresh: bool,
    since: usize,
    analyzer: Analyzer,
}

impl TubeProgramEq {
    /// Follows the settings for the next [`STRIDE`] samples.
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = if self.fresh { 1.0 } else { (1.0 - (-(STRIDE as f64) / (GLIDE_MS * 0.001 * f64::from(self.rate))).exp()) as f32 };
        let to = |now: &mut f32, want: f32| *now += (want - *now) * glide;
        to(&mut self.low_boost, p.f(P_LOW_BOOST));
        to(&mut self.low_cut, p.f(P_LOW_CUT));
        to(&mut self.log_low, low_hz_of(p.i(P_LOW_HZ)).ln());
        to(&mut self.high_boost, p.f(P_HIGH_BOOST));
        to(&mut self.log_high, high_hz_of(p.i(P_HIGH_HZ)).ln());
        let want_color = (p.f(P_COLOR) / 100.0).clamp(0.0, 1.0);
        let was_color = self.color;
        to(&mut self.color, want_color);
        if self.fresh { self.bend.reset(p.i(P_COLOR) > 0); }
        if (self.color - was_color).abs() > 1e-4 || self.fresh {
            self.comp = makeup(self.color.clamp(0.0, 1.0));
        }
        let target_gain = 10f32.powf(p.f(P_OUTPUT) / 20.0);
        self.gain += (target_gain - self.gain) * glide;
        let (low_hz, high_hz) = (self.log_low.exp().clamp(30.0, 100.0), self.log_high.exp().clamp(4_000.0, 12_000.0));
        let (lb, lc, hb) = (self.low_boost.clamp(0.0, 12.0), self.low_cut.clamp(0.0, 12.0), self.high_boost.clamp(0.0, 12.0));
        let made = self.made;
        if self.fresh
            || (made.0 - lb).abs() > 1e-3
            || (made.1 - lc).abs() > 1e-3
            || (made.2 / low_hz - 1.0).abs() > 1e-4
            || (made.3 - hb).abs() > 1e-3
            || (made.4 / high_hz - 1.0).abs() > 1e-4
        {
            self.made = (lb, lc, low_hz, hb, high_hz);
            for f in &mut self.ch {
                f.cut.set_freq_gain(low_hz, SHELF_Q, -lc);
                f.boost.set_freq_gain(low_hz * BOOST_CORNER, SHELF_Q, lb);
                f.high.set_freq_gain(high_hz, HIGH_Q, hb);
            }
        }
        self.fresh = false;
    }
}

impl AqEffect for TubeProgramEq {
    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1.0 { rate } else { 48_000.0 };
        let filters = Filters {
            cut: TptBiquad::new(BiquadKind::LowShelf, rate, 100.0, SHELF_Q, 0.0),
            boost: TptBiquad::new(BiquadKind::LowShelf, rate, 200.0, SHELF_Q, 0.0),
            high: TptBiquad::new(BiquadKind::Peak, rate, 8_000.0, HIGH_Q, 0.0),
        };
        TubeProgramEq {
            rate,
            ch: [filters; 2],
            low_boost: 0.0,
            low_cut: 0.0,
            log_low: 100f32.ln(),
            high_boost: 0.0,
            log_high: 8_000f32.ln(),
            color: 0.0,
            comp: 1.0,
            gain: 1.0,
            made: (f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN),
            bend: Bend::new(rate),
            fresh: true,
            since: 0,
            analyzer: Analyzer::new(rate),
        }
    }

    fn reset(&mut self) {
        for f in &mut self.ch {
            f.cut.reset();
            f.boost.reset();
            f.high.reset();
        }
        self.bend.reset(false);
        self.analyzer.clear();
        self.fresh = true;
        self.since = 0;
    }

    fn latency_of(&self, params: ParamView<'_>) -> u32 {
        Bend::latency(params.i(P_COLOR) > 0)
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        let wanted = p.i(P_COLOR) > 0;
        for i in 0..n {
            if self.since % STRIDE == 0 {
                self.follow(&p);
            }
            self.since = self.since.wrapping_add(1);
            let (mut yl, mut yr) = (sanitize(left[i]), sanitize(right[i]));
            for (c, y) in [&mut yl, &mut yr].into_iter().enumerate() {
                let f = &mut self.ch[c];
                *y = f.cut.process(*y);
                *y = f.boost.process(*y);
                *y = f.high.process(*y);
            }
            // The transformer, mixed in by as much as it is turned up.
            let color = self.color;
            let (drive, bias) = (1.0 + 4.0 * color, 0.30 * color);
            let rest = if wanted { bias.tanh() } else { 0.0 };
            let back = self.comp / (drive * (1.0 - rest * rest));
            let (yl, yr) = self.bend.process(yl, yr, wanted, |x| x + color * (((drive * x + bias).tanh() - rest) * back - x));
            left[i] = flush(soft_limit(yl * self.gain, KNEE, CEIL));
            right[i] = flush(soft_limit(yr * self.gain, KNEE, CEIL));
        }
        self.analyzer.listen(&left[..n], &right[..n], cx.telemetry);
    }
}

// ------------------------------------------------------------------------------------------------------- the window

const GRAPH_TOP: f32 = 15.0;
/// Where the low cut handle stands on the curve: below the lowest selectable low frequency.
const CUT_AT: f32 = 24.0;
const SHOW_RATE: f32 = 48_000.0;
const NONE: i32 = 0;
const LOW_BOOST: i32 = 1;
const LOW_CUT: i32 = 2;
const HIGH: i32 = 3;

/// How much of the picture the machine has; its curve is below it.
const MACHINE: f32 = 0.44;

fn graph(plot: Rect) -> Graph {
    let high = (MACHINE * plot.h).round();
    Graph { r: Rect::new(plot.x, plot.y + high, plot.w, plot.h - high), top: GRAPH_TOP }
}

struct Handles {
    boost: (f32, f32),
    cut: (f32, f32),
    high: (f32, f32),
}

fn handles(g: &Graph, lb: f32, lc: f32, low_hz: f32, hb: f32, high_hz: f32) -> Handles {
    let curve = |hz: f32| response_db(lb, lc, low_hz, hb, high_hz, hz, SHOW_RATE);
    Handles { boost: (g.x(low_hz), g.y(curve(low_hz))), cut: (g.x(CUT_AT), g.y(curve(CUT_AT))), high: (g.x(high_hz), g.y(curve(high_hz))) }
}

fn step_at(k: usize, value: f32) -> i32 {
    match PARAMS[k].scale {
        Scale::Even { min, max, steps, .. } => ((value - min) / (max - min) * steps as f32).round().clamp(0.0, steps as f32) as i32,
        Scale::Ratio { min, max, .. } => ((value / min).ln() / (max / min).ln() * 600.0).round().clamp(0.0, 600.0) as i32,
        Scale::Names(_) => value as i32,
    }
}

/// The value of `f` in `[lo, hi]` whose response is `target`, knowing which way it moves.
fn solve(target: f32, lo: f32, hi: f32, rising: bool, mut f: impl FnMut(f32) -> f32) -> f32 {
    let (mut a, mut b) = (lo, hi);
    for _ in 0..28 {
        let m = 0.5 * (a + b);
        if (f(m) < target) == rising {
            a = m;
        } else {
            b = m;
        }
    }
    0.5 * (a + b)
}

fn act(a: &mut AqAct) {
    let g = graph(a.plot);
    let model = a.model;
    let val = |k: usize| PARAMS[k].value(model.plain(PARAMS[k].id).round() as i32);
    let low_hz = low_hz_of(model.plain("low_hz").round() as i32);
    let high_hz = high_hz_of(model.plain("high_hz").round() as i32);
    let (lb, lc, hb) = (val(P_LOW_BOOST), val(P_LOW_CUT), val(P_HIGH_BOOST));
    let hs = handles(&g, lb, lc, low_hz, hb, high_hz);
    let dist = |q: (f32, f32)| (q.0 - a.x).hypot(q.1 - a.y);
    let mut pick = [(dist(hs.boost), LOW_BOOST), (dist(hs.cut), LOW_CUT), (dist(hs.high), HIGH)];
    pick.sort_by(|x, y| x.0.total_cmp(&y.0));
    let (near, kind) = pick[0];
    let hit = near < 15.0;
    match a.mouse {
        AqMouse::Press { double } => {
            *a.hand = [NONE; 4];
            if hit {
                if double {
                    let k = match kind {
                        LOW_BOOST => P_LOW_BOOST,
                        LOW_CUT => P_LOW_CUT,
                        _ => P_HIGH_BOOST,
                    };
                    a.set.push((PARAMS[k].id, PARAMS[k].start));
                } else {
                    *a.hand = [kind, 0, 0, 0];
                }
            }
        }
        AqMouse::Drag => {
            let want = g.db(a.y);
            match *a.hand {
                [LOW_BOOST, ..] => {
                    let v = solve(want, 0.0, 12.0, true, |x| response_db(x, lc, low_hz, hb, high_hz, low_hz, SHOW_RATE));
                    a.set.push((PARAMS[P_LOW_BOOST].id, step_at(P_LOW_BOOST, v)));
                }
                [LOW_CUT, ..] => {
                    let v = solve(want, 0.0, 12.0, false, |x| response_db(lb, x, low_hz, hb, high_hz, CUT_AT, SHOW_RATE));
                    a.set.push((PARAMS[P_LOW_CUT].id, step_at(P_LOW_CUT, v)));
                }
                [HIGH, ..] => {
                    let v = solve(want, 0.0, 12.0, true, |x| response_db(lb, lc, low_hz, x, high_hz, high_hz, SHOW_RATE));
                    a.set.push((PARAMS[P_HIGH_BOOST].id, step_at(P_HIGH_BOOST, v)));
                }
                _ => {}
            }
        }
        AqMouse::Wheel(notches) if hit => match kind {
            LOW_BOOST => a.set.push((PARAMS[P_LOW_BOOST].id, step_at(P_LOW_BOOST, (lb + 0.5 * notches).clamp(0.0, 12.0)))),
            LOW_CUT => a.set.push((PARAMS[P_LOW_CUT].id, step_at(P_LOW_CUT, (lc + 0.5 * notches).clamp(0.0, 12.0)))),
            HIGH => a.set.push((PARAMS[P_HIGH_BOOST].id, step_at(P_HIGH_BOOST, (hb + 0.5 * notches).clamp(0.0, 12.0)))),
            _ => {}
        },
        AqMouse::Release | AqMouse::Menu => {}
        AqMouse::Wheel(_) => {}
    }
}

fn dot(p: &mut AqPaint, q: (f32, f32), ink: Color, hot: bool, letter: &str) {
    if hot {
        p.c.fill_circle(q.0, q.1, 16.0, ink.with_alpha(60));
    }
    p.c.fill_circle(q.0, q.1, 10.0, ink);
    let tone = if p.bypassed { TEXT } else { Color::rgb(0x0b0d11) };
    p.c.text_center(Font::new(10).bold(), Rect::new(q.0 - 9.0, q.1 - 8.0, 18.0, 16.0), tone, letter);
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
    let g = graph(p.plot);
    let body = machine::VALVE_EQ.within(Rect::new(p.plot.x, p.plot.y, p.plot.w, g.r.y - p.plot.y - 8.0), 0.0);
    machine::VALVE_EQ.add(p.c, body, if p.bypassed { 0.35 } else { 1.0 });
    if !p.bypassed { machine::VALVE_EQ.glow(p.c, body, 0.9 * ((picture::levels(p).1 + 42.0) / 36.0).clamp(0.0, 1.0)); }
    g.paper(p);
    let low_hz = low_hz_of(p.plain("low_hz").round() as i32);
    let high_hz = high_hz_of(p.plain("high_hz").round() as i32);
    let (lb, lc, hb) = (p.value("low_boost"), p.value("low_cut"), p.value("high_boost"));
    let hs = handles(&g, lb, lc, low_hz, hb, high_hz);
    let dim = p.dim_factor();
    let accent = p.ink(p.accent);
    let warm = p.ink(p.secondary);
    let cut_ink = p.ink(CORAL);
    let held = p.hand.unwrap_or([NONE; 4]);
    let mouse = p.mouse;
    let dist = move |q: (f32, f32)| mouse.map_or(f32::MAX, |m| (m.0 - q.0).hypot(m.1 - q.1));
    let near = move |q: (f32, f32), k: i32| dist(q) < 15.0 || held[0] == k;
    // The response itself, over the measured spectrum.
    g.curve(p, &|hz| response_db(lb, lc, low_hz, hb, high_hz, hz, SHOW_RATE), 2.4, accent, (34.0 * dim).round() as u8);
    dot(p, hs.boost, accent, near(hs.boost, LOW_BOOST), "B");
    dot(p, hs.cut, cut_ink, near(hs.cut, LOW_CUT), "C");
    dot(p, hs.high, warm, near(hs.high, HIGH), "H");
    // Each handle says what it is and how much it gives; the cut sits under its handle so the two lows never collide.
    let off = p.bypassed;
    let tone = move |c: Color| if off { TEXT_AXIS } else { c };
    pill(p, &format!("BOOST {:+.1} dB", lb), hs.boost.0, hs.boost.1 - 20.0, tone(accent));
    pill(p, &format!("CUT {:+.1} dB", lc), hs.cut.0, hs.cut.1 + 20.0, tone(cut_ink));
    pill(p, &format!("HIGH {:+.1} dB", hb), hs.high.0, hs.high.1 - 20.0, tone(warm));
    let hit = |p: &mut AqPaint, q: (f32, f32), k: usize| {
        p.params.push(Hit { r: Rect::new(q.0 - 12.0, q.1 - 12.0, 24.0, 24.0), t: Target::Knob(PARAMS[k].id.to_string()) });
    };
    hit(p, hs.boost, P_LOW_BOOST);
    hit(p, hs.cut, P_LOW_CUT);
    hit(p, hs.high, P_HIGH_BOOST);
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-tube-program-eq";
    const VST3_ID: [u8; 16] = [0x7e, 0x94, 0x00, 0x3a, 0xea, 0x27, 0x5a, 0x15, 0x36, 0xa8, 0x71, 0x13, 0x2c, 0x26, 0xea, 0x65];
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
    type Dsp = TubeProgramEq;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, null_db, sine, song, white_noise, Stereo};
    use aq_suite::bench::run_effect;
    use aq_suite::core::TelemetrySink;
    use aq_suite::gate1::{audit_effect, FxProfile};
    use aq_suite::graph::place_hz;
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;

    fn steps(settings: &[(&'static str, &'static str)]) -> Vec<i32> {
        let row: &'static [(&'static str, &'static str)] = Box::leak(settings.to_vec().into_boxed_slice());
        let bank: PresetTable = Box::leak(Box::new([("Test", row)]));
        resolve_params(&PARAMS, bank).remove(0).steps
    }

    fn play(settings: &[(&'static str, &'static str)], input: &Stereo) -> Stereo {
        run_effect::<TubeProgramEq>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    /// How much louder a sine at `hz` comes out, in dB, left channel. Sub-bass tones run longer so the window holds
    /// enough cycles.
    fn gain(settings: &[(&'static str, &'static str)], hz: f64, amp: f32) -> f64 {
        let (frames, from) = if hz < 25.0 { (144_000usize, 72_000usize) } else { (72_000usize, 40_000usize) };
        let input = Stereo::from_mono(sine(hz, amp, frames, RATE));
        let out = play(settings, &input).l;
        20.0 * (level_at(&out[from..], hz, RATE) / f64::from(amp)).max(1e-9).log10()
    }

    /// Harmonic `k` of a tone, in dB under the tone itself.
    fn harmonic(settings: &[(&'static str, &'static str)], hz: f64, amp: f32, k: usize) -> f64 {
        let out = play(settings, &Stereo::from_mono(sine(hz, amp, 96_000, RATE))).l;
        20.0 * (level_at(&out[48_000..], hz * k as f64, RATE) / level_at(&out[48_000..], hz, RATE)).max(1e-12).log10()
    }

    #[test]
    fn gate1_tube_program_eq() {
        let profile = FxProfile { tail_s: 0.5, max_peak: 1.0, opens_flat: true, ..FxProfile::BASE };
        audit_effect::<TubeProgramEq>("AQ Tube Program EQ", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn colour_is_late_by_what_it_says_and_its_high_notes_do_not_fold_back() {
        let late = |settings: &[(&'static str, &'static str)]| TubeProgramEq::new(RATE).latency_of(ParamView { steps: &steps(settings), defs: &PARAMS });
        assert_eq!((late(&[]), late(&[("color", "30")])), (0, aq_suite::bend::LATE as u32));
        for p in aq_suite::presets::resolve(Plugin::SPEC.def, PRESETS).iter().filter(|p| p.steps[P_COLOR] > 0) {
            for hz in [5_001.0, 7_001.0, 9_001.0] {
                let out = run_effect::<TubeProgramEq>(RATE, &PARAMS, &p.steps, &Stereo::from_mono(sine(hz, 0.5, 72_000, RATE)), 256, None).l;
                let db = aq_suite::audit::folded_db(&out[24_000..], hz, RATE);
                assert!(db < -60.0, "{}: {hz} Hz comes back {db:.1} dB below itself where it does not belong", p.name);
            }
        }
    }

    #[test]
    fn flat_is_the_sound_itself() {
        let noise = white_noise(13, 0.3, 24_000);
        let out = play(&[], &Stereo::from_mono(noise.clone()));
        assert!(null_db(&out.l, &noise) < -120.0, "{}", null_db(&out.l, &noise));
        for hz in [25.0, 100.0, 1_000.0, 8_000.0, 18_000.0] {
            assert!(gain(&[], hz, 0.1).abs() < 0.05, "{hz}: {}", gain(&[], hz, 0.1));
        }
    }

    #[test]
    fn the_low_boost_lifts_the_lows_by_its_db_at_every_selector() {
        for hz in ["30 Hz", "60 Hz", "100 Hz"] {
            let set: &'static [(&str, &str)] = Box::leak(Box::new([("low_boost", "6"), ("low_hz", hz)]));
            let low = gain(set, 20.0, 0.08);
            assert!((low - 6.0).abs() < 0.3, "{hz}: {low:.2} dB at 20 Hz");
            assert!(gain(set, 5_000.0, 0.08).abs() < 0.1, "{hz}: it touches the highs");
            let set12: &'static [(&str, &str)] = Box::leak(Box::new([("low_boost", "12"), ("low_hz", hz)]));
            assert!((gain(set12, 20.0, 0.05) - 12.0).abs() < 0.3, "{hz}: 12 gives {:.2}", gain(set12, 20.0, 0.05));
        }
        // A higher selector puts the shelf further up: at 60 Hz the 100 Hz setting lifts more than the 30 Hz one.
        let low: &'static [(&str, &str)] = &[("low_boost", "9"), ("low_hz", "30 Hz")];
        let high: &'static [(&str, &str)] = &[("low_boost", "9"), ("low_hz", "100 Hz")];
        assert!(gain(high, 60.0, 0.08) > gain(low, 60.0, 0.08) + 2.0);
    }

    #[test]
    fn the_low_cut_takes_the_sub_by_its_db_and_leaves_the_rest() {
        for (hz, at) in [("30 Hz", 8.0), ("60 Hz", 15.0), ("100 Hz", 20.0)] {
            let set: &'static [(&str, &str)] = Box::leak(Box::new([("low_cut", "6"), ("low_hz", hz)]));
            let got = gain(set, at, 0.08);
            assert!((got + 6.0).abs() < 0.3, "{hz}: {got:.2} dB at {at} Hz");
            assert!(gain(set, 5_000.0, 0.08).abs() < 0.1, "{hz}: it touches the mids");
        }
        // At the selected frequency the shelf is halfway down.
        for hz in ["30 Hz", "60 Hz", "100 Hz"] {
            let set: &'static [(&str, &str)] = Box::leak(Box::new([("low_cut", "8"), ("low_hz", hz)]));
            let at: f64 = hz.trim_end_matches(" Hz").parse().unwrap();
            let got = gain(set, at, 0.08);
            assert!((got + 4.0).abs() < 0.3, "{hz}: {got:.2} dB at the corner");
        }
    }

    #[test]
    fn the_low_boost_and_the_low_cut_work_at_the_same_time() {
        let set: &'static [(&str, &str)] = &[("low_boost", "10"), ("low_cut", "8"), ("low_hz", "100 Hz")];
        let both = |hz: f64| gain(set, hz, 0.08);
        // The sub gets the difference of the two shelves, the bump keeps most of the boost.
        assert!((both(20.0) - 2.0).abs() < 0.35, "sub: {:.2}", both(20.0));
        let want = response_db(10.0, 8.0, 100.0, 0.0, 8_000.0, 100.0, RATE);
        assert!((both(100.0) - f64::from(want)).abs() < 0.3, "bump: {:.2} vs {want:.2}", both(100.0));
        let boost_only = gain(&[("low_boost", "10"), ("low_hz", "100 Hz")], 100.0, 0.08);
        let cut_only = gain(&[("low_cut", "8"), ("low_hz", "100 Hz")], 100.0, 0.08);
        assert!((cut_only + 4.0).abs() < 0.3, "cut alone at 100 Hz: {cut_only:.2}");
        assert!((boost_only - 9.3).abs() < 0.35, "boost alone at 100 Hz: {boost_only:.2}");
        assert!((both(100.0) - (boost_only + cut_only)).abs() < 0.35, "both {:.2}, apart {:.2}", both(100.0), boost_only + cut_only);
        // The bump sits at the low-mids while the sub stays down.
        assert!(both(100.0) > both(20.0) + 2.5);
    }

    #[test]
    fn the_high_boost_is_broad_and_peaks_where_the_selector_says() {
        for hz in ["4 kHz", "8 kHz", "12 kHz"] {
            let set: &'static [(&str, &str)] = Box::leak(Box::new([("high_boost", "6"), ("high_hz", hz)]));
            let at: f64 = match hz {
                "4 kHz" => 4_000.0,
                "8 kHz" => 8_000.0,
                _ => 12_000.0,
            };
            let got = gain(set, at, 0.08);
            assert!((got - 6.0).abs() < 0.3, "{hz}: {got:.2} dB at the selected frequency");
            assert!(gain(set, 100.0, 0.08).abs() < 0.05, "{hz}: it leaves the lows alone");
            // Broad: half an octave away it still gives a good part of the boost.
            assert!(gain(set, at * 1.35, 0.08) > 3.0, "{hz}: too narrow at {:.0} Hz", at * 1.35);
        }
        // The selector moves the peak: at 4 kHz the 4 kHz setting lifts much more than the 12 kHz one.
        let low: &'static [(&str, &str)] = &[("high_boost", "9"), ("high_hz", "4 kHz")];
        let high: &'static [(&str, &str)] = &[("high_boost", "9"), ("high_hz", "12 kHz")];
        assert!(gain(low, 4_000.0, 0.08) > gain(high, 4_000.0, 0.08) + 4.0);
        assert!(gain(high, 12_000.0, 0.08) > gain(low, 12_000.0, 0.08) + 2.0);
    }

    #[test]
    fn the_transformer_color_adds_harmonics_and_keeps_the_level() {
        // Clean: only the tone.
        for k in 2..=4 {
            assert!(harmonic(&[], 1_000.0, 0.25, k) < -80.0, "clean H{k}: {}", harmonic(&[], 1_000.0, 0.25, k));
        }
        // Colour: even and odd harmonics grow with the knob.
        let h2 = |c: &'static str| harmonic(&[("color", c)], 1_000.0, 0.25, 2);
        let h3 = |c: &'static str| harmonic(&[("color", c)], 1_000.0, 0.25, 3);
        assert!(h2("100") > -30.0 && h3("100") > -30.0, "H2 {:.1}, H3 {:.1}", h2("100"), h3("100"));
        assert!(h2("40") > -42.0, "H2 at 40: {:.1}", h2("40"));
        assert!(h2("100") > h2("40") + 6.0, "{:.1} vs {:.1}", h2("100"), h2("40"));
        // The tone itself stays where it was: the makeup holds a typical level.
        let out = play(&[("color", "100")], &Stereo::from_mono(sine(1_000.0, 0.25, 48_000, RATE))).l;
        let fund = 20.0 * (level_at(&out[16_000..], 1_000.0, RATE) / 0.25).max(1e-9).log10();
        assert!(fund.abs() < 0.8, "fundamental moved {fund:+.2} dB at full colour");
    }

    #[test]
    fn the_output_trim_scales_everything_and_the_ceiling_holds() {
        for db in [-9, -3, 4] {
            let set: &'static [(&str, &str)] = Box::leak(Box::new([("output", Box::leak(db.to_string().into_boxed_str()) as &str)]));
            let got = gain(set, 1_000.0, 0.05);
            assert!((got - f64::from(db)).abs() < 0.1, "output {db}: {got:.2}");
        }
        let music = song(RATE, 48_000);
        let out = play(&[("low_boost", "12"), ("low_cut", "12"), ("high_boost", "12"), ("color", "100"), ("output", "12")], &music);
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
    fn the_handles_drag_what_they_show_and_each_drag_is_one_gesture() {
        use aq_ui::lemon_small_fx::editor::{Btn, Extension, Mods};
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
        let g = graph(binding.editor.frame().plot.unwrap());
        let host = std::sync::Arc::new(Host::default());
        let context: std::sync::Arc<dyn aq_suite::nih_plug::prelude::GuiContext> = host.clone();
        let mods = Mods { ctrl: false, shift: false, alt: false };
        let now = |k: usize| PARAMS[k].value(binding.params.v(k));
        let drag = |from: (f32, f32), to: (f32, f32)| {
            assert!(binding.editor.down(from.0, from.1, Btn::Left, mods, false, Some(&context)));
            for k in 1..=8 {
                binding.editor.moved(from.0 + (to.0 - from.0) * k as f32 / 8.0, from.1 + (to.1 - from.1) * k as f32 / 8.0);
            }
            binding.editor.up(Btn::Left, Some(&context));
        };
        let heard = || -> Vec<usize> { host.0.iter().map(|n| n.load(std::sync::atomic::Ordering::Relaxed)).collect() };
        let h0 = heard();
        // The low boost handle: drag it so the curve at 100 Hz reaches +5 dB.
        drag((g.x(100.0), g.y(0.0)), (g.x(100.0), g.y(5.0)));
        let lb = now(P_LOW_BOOST);
        let at100 = response_db(lb, now(P_LOW_CUT), 100.0, now(P_HIGH_BOOST), 8_000.0, 100.0, RATE);
        assert!((at100 - 5.0).abs() < 0.15, "boost {lb:.2}: {at100:.2} dB at 100 Hz");
        let h1 = heard();
        assert!(h1[0] == h0[0] + 1 && h1[2] == h0[2] + 1, "{h0:?} -> {h1:?}");
        // The low cut handle: down to -4 dB at 24 Hz.
        show();
        let sy = g.y(response_db(now(P_LOW_BOOST), 0.0, 100.0, now(P_HIGH_BOOST), 8_000.0, CUT_AT, RATE));
        drag((g.x(CUT_AT), sy), (g.x(CUT_AT), g.y(-4.0)));
        let lc = now(P_LOW_CUT);
        let at24 = response_db(now(P_LOW_BOOST), lc, 100.0, now(P_HIGH_BOOST), 8_000.0, CUT_AT, RATE);
        assert!(lc > 3.0 && (at24 + 4.0).abs() < 0.2, "cut {lc:.2}: {at24:.2} dB at 24 Hz");
        let h2 = heard();
        assert!(h2[0] == h1[0] + 1 && h2[2] == h1[2] + 1, "{h1:?} -> {h2:?}");
        // The high handle: up to +6 dB at 8 kHz.
        show();
        let hy = g.y(response_db(now(P_LOW_BOOST), now(P_LOW_CUT), 100.0, 0.0, 8_000.0, 8_000.0, RATE));
        drag((g.x(8_000.0), hy), (g.x(8_000.0), g.y(6.0)));
        assert!((now(P_HIGH_BOOST) - 6.0).abs() < 0.15, "high boost {}", now(P_HIGH_BOOST));
        // The wheel over the high handle makes it half a dB louder, and a double click clears the low boost.
        show();
        assert!(binding.editor.wheel(g.x(8_000.0), g.y(6.0), 1.0));
        assert!((now(P_HIGH_BOOST) - 6.5).abs() < 0.11, "wheel: {}", now(P_HIGH_BOOST));
        show();
        let by = g.y(response_db(now(P_LOW_BOOST), now(P_LOW_CUT), 100.0, now(P_HIGH_BOOST), 8_000.0, 100.0, RATE));
        assert!(binding.editor.down(g.x(100.0), by, Btn::Left, mods, true, Some(&context)));
        binding.editor.up(Btn::Left, Some(&context));
        assert!(now(P_LOW_BOOST).abs() < 0.01, "double-click: {}", now(P_LOW_BOOST));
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
    fn the_picture_behind_the_curve_is_the_real_spectrum_of_the_output() {
        let heard = Heard(std::sync::Mutex::default());
        let input = Stereo::from_mono(sine(900.0, 0.3, 24_000, RATE));
        let steps = steps(&[]);
        let _ = aq_suite::bench::run_effect_ctx::<TubeProgramEq>(RATE, &PARAMS, &steps, &input, 128, None, &heard, 120.0, None, &[]);
        let seen = heard.0.lock().unwrap().clone();
        assert!(!seen.is_empty(), "the analyzer published nothing");
        let top = (0..seen.len()).max_by(|a, b| seen[*a].total_cmp(&seen[*b])).unwrap();
        assert!((place_hz(top) / 900.0).ln().abs() < 0.12, "top at {:.0} Hz", place_hz(top));
        assert!(seen[top] > -20.0, "a full enough tone reads {:.1} dB", seen[top]);
    }
}
