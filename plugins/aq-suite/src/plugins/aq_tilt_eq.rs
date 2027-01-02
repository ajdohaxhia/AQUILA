// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Tilt EQ: a mastering tilt that leans the whole balance darker or brighter around a movable pivot, with two
//! anchors that lift or lower the sub and the air on their own, and an output trim.
//!
//! The tilt is a pair of shelves that share the pivot, one down and one up by half the tilt each, so the pivot itself
//! stays at 0 dB: the Baxandall balance of P. J. Baxandall, "Negative feedback tone control", Wireless World, 1952.
//! The shelves use the bilinear designs of R. Bristow-Johnson, "Cookbook formulae for audio EQ biquad filter
//! coefficients", 1994. The end of the chain bends anything above -1.4 dBFS so the output never reaches full scale.

use aq_dsp::filter::{BiquadCoeffs, BiquadKind, TptBiquad};
use aq_dsp::math::{flush, sanitize, soft_limit};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx};
use aq_suite::graph::{Analyzer, Graph};
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::{TEXT, TEXT_AXIS};
use aq_ui::control::{decibels, hertz, Scale};
use aq_ui::lemon_small_fx::view::{Hit, Target};
use aq_ui::power;
use aq_ui::{AqAct, AqCard, AqLayout, AqMouse, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Font, Rect};

const P_TILT: usize = 1;
const P_PIVOT: usize = 2;
const P_SUB: usize = 3;
const P_AIR: usize = 4;
const P_OUTPUT: usize = 5;

pub const PARAMS: [Param; 6] = [
    power("bypass"),
    decibels("tilt", "Tilt", -12, 12, 0),
    hertz("pivot", "Pivot", 100.0, 2_000.0, 322), // 500 Hz
    decibels("sub", "Sub", -12, 12, 0),
    decibels("air", "Air", -12, 12, 0),
    decibels("output", "Output", -12, 12, 0),
];

const CARDS: &[AqCard] = &[AqCard::new("", &["tilt", "pivot", "sub", "air", "output"]).columns(5)];
const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::EqCurve)
    .with_title("RESPONSE")
    .with_columns(5)
    .with_cards(CARDS)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Tilt EQ",
    short: "Tilt EQ",
    about: "Mastering Baxandall-style tilt equalizer with variable pivot, sub and air anchors and output trim",
    category: "EQ",
    family: Eq,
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
    ("Gentle Dark", &[("tilt", "-3")]),
    ("Gentle Bright", &[("tilt", "3")]),
    ("Deep Dark", &[("tilt", "-8"), ("pivot", "350 Hz"), ("sub", "2"), ("output", "-1")]),
    ("Open Air", &[("tilt", "6"), ("pivot", "700 Hz"), ("air", "3"), ("output", "-2")]),
    ("Warm Bed", &[("tilt", "-5"), ("pivot", "300 Hz"), ("sub", "3"), ("air", "-2"), ("output", "-1")]),
    ("Presence", &[("tilt", "4"), ("pivot", "1.2 kHz"), ("air", "2"), ("output", "-1.5")]),
    ("Smile", &[("tilt", "6"), ("pivot", "800 Hz"), ("sub", "4"), ("air", "2"), ("output", "-3")]),
    ("Low Pivot", &[("tilt", "-6"), ("pivot", "200 Hz"), ("sub", "4"), ("air", "-2"), ("output", "-1.5")]),
    ("Sheen", &[("tilt", "5"), ("pivot", "1.6 kHz"), ("air", "4"), ("output", "-2.5")]),
    ("Bass Anchor", &[("tilt", "2"), ("pivot", "400 Hz"), ("sub", "6"), ("air", "-1"), ("output", "-2")]),
    ("Air Lift", &[("air", "6"), ("output", "-2")]),
    ("Sub Weight", &[("sub", "6"), ("output", "-2")]),
    ("Vocal Focus", &[("tilt", "4"), ("pivot", "900 Hz"), ("sub", "-2"), ("air", "2"), ("output", "-1")]),
    ("Master Tame", &[("tilt", "-4"), ("pivot", "600 Hz"), ("sub", "-1"), ("air", "-3")]),
    ("Thin Radio", &[("tilt", "8"), ("pivot", "250 Hz"), ("sub", "-6"), ("air", "2"), ("output", "-3")]),
];

// -------------------------------------------------------------------------------------------------------- the sound

/// The shelves' slope: a gentle second-order shape (Q of the RBJ shelf is 0.707, one octave per side).
const SHELF_Q: f32 = std::f32::consts::FRAC_1_SQRT_2;
/// Where the Sub anchor sits: a low shelf at 80 Hz, so at 20 Hz it gives all of what the knob says.
const SUB_HZ: f32 = 80.0;
/// Where the Air anchor sits: a high shelf at 6.5 kHz, so at 20 kHz it gives all of what the knob says.
const AIR_HZ: f32 = 6_500.0;
/// Settings are followed every this many samples; between, the filters glide.
const STRIDE: usize = 16;
const GLIDE_MS: f64 = 15.0;
/// Output safety: nothing bends below the knee, and nothing ever reaches the ceiling.
const KNEE: f32 = 0.85;
const CEIL: f32 = 0.995;

/// The response of the four shelves at `hz`, in dB, exactly as the filters are designed.
fn response_db(tilt: f32, pivot: f32, sub: f32, air: f32, hz: f32, rate: f32) -> f32 {
    let m = |kind: BiquadKind, hz0: f32, gain: f32| BiquadCoeffs::design(kind, rate, hz0, SHELF_Q, gain).response(hz, rate).magnitude();
    let low = m(BiquadKind::LowShelf, pivot, -0.5 * tilt);
    let high = m(BiquadKind::HighShelf, pivot, 0.5 * tilt);
    let under = m(BiquadKind::LowShelf, SUB_HZ, sub);
    let over = m(BiquadKind::HighShelf, AIR_HZ, air);
    (20.0 * (low * high * under * over).max(1e-12).log10()) as f32
}

#[derive(Clone, Copy)]
struct Filters {
    low: TptBiquad,
    high: TptBiquad,
    sub: TptBiquad,
    air: TptBiquad,
}

pub struct TiltEq {
    rate: f32,
    ch: [Filters; 2],
    tilt: f32,
    log_pivot: f32,
    sub: f32,
    air: f32,
    gain: f32,
    made: (f32, f32, f32, f32),
    fresh: bool,
    since: usize,
    analyzer: Analyzer,
}

impl TiltEq {
    /// Follows the settings for the next [`STRIDE`] samples.
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = if self.fresh { 1.0 } else { (1.0 - (-(STRIDE as f64) / (GLIDE_MS * 0.001 * f64::from(self.rate))).exp()) as f32 };
        let to = |now: &mut f32, want: f32| *now += (want - *now) * glide;
        to(&mut self.tilt, p.f(P_TILT));
        to(&mut self.log_pivot, p.f(P_PIVOT).max(1.0).ln());
        to(&mut self.sub, p.f(P_SUB));
        to(&mut self.air, p.f(P_AIR));
        let target_gain = 10f32.powf(p.f(P_OUTPUT) / 20.0);
        self.gain += (target_gain - self.gain) * glide;
        let pivot = self.log_pivot.exp().clamp(100.0, 2_000.0);
        let (tilt, sub, air) = (self.tilt.clamp(-12.0, 12.0), self.sub.clamp(-12.0, 12.0), self.air.clamp(-12.0, 12.0));
        let made = self.made;
        if self.fresh || (made.0 / pivot - 1.0).abs() > 1e-4 || (made.1 - tilt).abs() > 1e-3 || (made.2 - sub).abs() > 1e-3 || (made.3 - air).abs() > 1e-3 {
            self.made = (pivot, tilt, sub, air);
            for f in &mut self.ch {
                f.low.set_freq_gain(pivot, SHELF_Q, -0.5 * tilt);
                f.high.set_freq_gain(pivot, SHELF_Q, 0.5 * tilt);
                f.sub.set_freq_gain(SUB_HZ, SHELF_Q, sub);
                f.air.set_freq_gain(AIR_HZ, SHELF_Q, air);
            }
        }
        self.fresh = false;
    }
}

impl AqEffect for TiltEq {
    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1.0 { rate } else { 48_000.0 };
        let filters = Filters {
            low: TptBiquad::new(BiquadKind::LowShelf, rate, 500.0, SHELF_Q, 0.0),
            high: TptBiquad::new(BiquadKind::HighShelf, rate, 500.0, SHELF_Q, 0.0),
            sub: TptBiquad::new(BiquadKind::LowShelf, rate, SUB_HZ, SHELF_Q, 0.0),
            air: TptBiquad::new(BiquadKind::HighShelf, rate, AIR_HZ, SHELF_Q, 0.0),
        };
        TiltEq {
            rate,
            ch: [filters; 2],
            tilt: 0.0,
            log_pivot: 500f32.ln(),
            sub: 0.0,
            air: 0.0,
            gain: 1.0,
            made: (f32::NAN, f32::NAN, f32::NAN, f32::NAN),
            fresh: true,
            since: 0,
            analyzer: Analyzer::new(rate),
        }
    }

    fn reset(&mut self) {
        for f in &mut self.ch {
            f.low.reset();
            f.high.reset();
            f.sub.reset();
            f.air.reset();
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
            let xl = sanitize(left[i]);
            let xr = sanitize(right[i]);
            let (mut yl, mut yr) = (xl, xr);
            for (c, y) in [&mut yl, &mut yr].into_iter().enumerate() {
                let f = &mut self.ch[c];
                *y = f.low.process(*y);
                *y = f.high.process(*y);
                *y = f.sub.process(*y);
                *y = f.air.process(*y);
                *y = flush(soft_limit(*y * self.gain, KNEE, CEIL));
            }
            left[i] = yl;
            right[i] = yr;
        }
        self.analyzer.listen(&left[..n], &right[..n], cx.telemetry);
    }
}

// ------------------------------------------------------------------------------------------------------- the window

const GRAPH_TOP: f32 = 18.0;
/// Where the two tilt handles sit on their guide line.
const TILT_LOW_AT: f32 = 50.0;
const TILT_HIGH_AT: f32 = 12_000.0;
/// Where the two anchor handles sit on the response curve.
const SUB_AT: f32 = 24.0;
const AIR_AT: f32 = 18_000.0;
/// The display designs at the reference rate, as the built-in EQ curves do.
const SHOW_RATE: f32 = 48_000.0;

const NONE: i32 = 0;
const TILT_LOW: i32 = 1;
const TILT_HIGH: i32 = 2;
const PIVOT: i32 = 3;
const SUB: i32 = 4;
const AIR: i32 = 5;

fn graph(plot: Rect) -> Graph {
    Graph { r: plot, top: GRAPH_TOP }
}

struct Handles {
    tilt_lo: (f32, f32),
    tilt_hi: (f32, f32),
    pivot: (f32, f32),
    sub: (f32, f32),
    air: (f32, f32),
}

fn handles(g: &Graph, tilt: f32, pivot: f32, sub: f32, air: f32) -> Handles {
    let curve = |hz: f32| response_db(tilt, pivot, sub, air, hz, SHOW_RATE);
    Handles {
        tilt_lo: (g.x(TILT_LOW_AT), g.y(-0.5 * tilt)),
        tilt_hi: (g.x(TILT_HIGH_AT), g.y(0.5 * tilt)),
        pivot: (g.x(pivot), g.y(0.0)),
        sub: (g.x(SUB_AT), g.y(curve(SUB_AT))),
        air: (g.x(AIR_AT), g.y(curve(AIR_AT))),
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
    let g = graph(a.plot);
    let value = |k: usize| PARAMS[k].value(a.model.plain(PARAMS[k].id).round() as i32);
    let (tilt, pivot, sub, air) = (value(P_TILT), value(P_PIVOT), value(P_SUB), value(P_AIR));
    let hs = handles(&g, tilt, pivot, sub, air);
    let dist = |q: (f32, f32)| (q.0 - a.x).hypot(q.1 - a.y);
    let mut pick = [(dist(hs.tilt_lo), TILT_LOW), (dist(hs.tilt_hi), TILT_HIGH), (dist(hs.pivot), PIVOT), (dist(hs.sub), SUB), (dist(hs.air), AIR)];
    pick.sort_by(|x, y| x.0.total_cmp(&y.0));
    let (near, kind) = pick[0];
    let hit = near < 15.0;
    match a.mouse {
        AqMouse::Press { double } => {
            *a.hand = [NONE; 4];
            if hit {
                if double {
                    let reset = match kind {
                        TILT_LOW | TILT_HIGH => P_TILT,
                        PIVOT => P_PIVOT,
                        SUB => P_SUB,
                        _ => P_AIR,
                    };
                    a.set.push((PARAMS[reset].id, PARAMS[reset].start));
                } else {
                    *a.hand = [kind, 0, 0, 0];
                    // The anchor handles move by how far the pointer goes, not by where it lands: the curve under
                    // them also carries the tilt, and the sub and the air should only change by their own step.
                    if kind == SUB {
                        a.hand[2] = (sub * 100.0).round() as i32;
                        a.hand[3] = (g.db(a.y) * 100.0).round() as i32;
                    } else if kind == AIR {
                        a.hand[2] = (air * 100.0).round() as i32;
                        a.hand[3] = (g.db(a.y) * 100.0).round() as i32;
                    }
                }
            }
        }
        AqMouse::Drag => match *a.hand {
            [TILT_LOW, ..] => {
                let t = (-2.0 * g.db(a.y)).clamp(-12.0, 12.0);
                a.set.push((PARAMS[P_TILT].id, step_at(P_TILT, t)));
            }
            [TILT_HIGH, ..] => {
                let t = (2.0 * g.db(a.y)).clamp(-12.0, 12.0);
                a.set.push((PARAMS[P_TILT].id, step_at(P_TILT, t)));
            }
            [PIVOT, ..] => {
                let hz = g.hz(a.x).clamp(100.0, 2_000.0);
                a.set.push((PARAMS[P_PIVOT].id, step_at(P_PIVOT, hz)));
            }
            [SUB, ..] => {
                let start = a.hand[2] as f32 / 100.0;
                let from = a.hand[3] as f32 / 100.0;
                let v = (start + (g.db(a.y) - from)).clamp(-12.0, 12.0);
                a.set.push((PARAMS[P_SUB].id, step_at(P_SUB, v)));
            }
            [AIR, ..] => {
                let start = a.hand[2] as f32 / 100.0;
                let from = a.hand[3] as f32 / 100.0;
                let v = (start + (g.db(a.y) - from)).clamp(-12.0, 12.0);
                a.set.push((PARAMS[P_AIR].id, step_at(P_AIR, v)));
            }
            _ => {}
        },
        AqMouse::Wheel(notches) if hit => match kind {
            TILT_LOW | TILT_HIGH => {
                let t = (tilt + 0.5 * notches).clamp(-12.0, 12.0);
                a.set.push((PARAMS[P_TILT].id, step_at(P_TILT, t)));
            }
            PIVOT => {
                let hz = (pivot * 1.03f32.powf(notches)).clamp(100.0, 2_000.0);
                a.set.push((PARAMS[P_PIVOT].id, step_at(P_PIVOT, hz)));
            }
            SUB => {
                let v = (sub + 0.5 * notches).clamp(-12.0, 12.0);
                a.set.push((PARAMS[P_SUB].id, step_at(P_SUB, v)));
            }
            AIR => {
                let v = (air + 0.5 * notches).clamp(-12.0, 12.0);
                a.set.push((PARAMS[P_AIR].id, step_at(P_AIR, v)));
            }
            _ => {}
        },
        AqMouse::Release | AqMouse::Menu => {}
        AqMouse::Wheel(_) => {}
    }
}

fn dot(p: &mut AqPaint, x: f32, y: f32, ink: Color, hot: bool, r: f32) {
    if hot {
        p.c.fill_circle(x, y, r + 5.0, ink.with_alpha(60));
    }
    p.c.fill_circle(x, y, r, ink);
    p.c.fill_circle(x, y, r * 0.42, Color::rgb(0x0b0d11));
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
    g.paper(p);
    let (tilt, pivot, sub, air) = (p.value("tilt"), p.value("pivot"), p.value("sub"), p.value("air"));
    let hs = handles(&g, tilt, pivot, sub, air);
    let dim = p.dim_factor();
    let accent = p.ink(p.accent);
    let white = Color::rgb(0xffffff);
    let warm = p.ink(p.secondary);
    let mouse = p.mouse;
    let held = p.hand.unwrap_or([NONE; 4]);
    let hover = move |q: (f32, f32)| mouse.is_some_and(|m| (m.0 - q.0).hypot(m.1 - q.1) < 15.0);
    let is_hot = move |q: (f32, f32), k: i32| hover(q) || mouse.is_none() && held[0] == k || (held[0] == k && mouse.is_some());
    // The tilt guide: a straight line between the low and the high handle, and the pivot's upright hairline.
    p.c.line(hs.tilt_lo.0, hs.tilt_lo.1, hs.tilt_hi.0, hs.tilt_hi.1, 1.2, accent.with_alpha(90));
    if !p.bypassed {
        p.c.line(hs.pivot.0, p.plot.y, hs.pivot.0, p.plot.bottom(), 1.0, white.with_alpha(38));
    }
    // The response itself, over the measured spectrum.
    g.curve(p, &|hz| response_db(tilt, pivot, sub, air, hz, SHOW_RATE), 2.4, accent, (34.0 * dim).round() as u8);
    // The handles.
    dot(p, hs.tilt_lo.0, hs.tilt_lo.1, accent, is_hot(hs.tilt_lo, TILT_LOW), 7.0);
    dot(p, hs.tilt_hi.0, hs.tilt_hi.1, accent, is_hot(hs.tilt_hi, TILT_HIGH), 7.0);
    dot(p, hs.sub.0, hs.sub.1, warm, is_hot(hs.sub, SUB), 6.5);
    dot(p, hs.air.0, hs.air.1, warm, is_hot(hs.air, AIR), 6.5);
    // The pivot handle is a diamond on the zero line.
    let ph = is_hot(hs.pivot, PIVOT);
    if ph {
        p.c.fill_circle(hs.pivot.0, hs.pivot.1, 13.0, accent.with_alpha(55));
    }
    let (px, py) = hs.pivot;
    let diamond = [(px, py - 7.5), (px + 7.5, py), (px, py + 7.5), (px - 7.5, py)];
    p.c.fill_polygon(&diamond, if p.bypassed { white.with_alpha(90) } else { white });
    p.c.fill_circle(px, py, 2.3, Color::rgb(0x0b0d11));
    // Short names, so the handles read without a legend.
    pill(p, "SUB", hs.sub.0, hs.sub.1 + 19.0, if p.bypassed { TEXT_AXIS } else { warm });
    pill(p, "AIR", hs.air.0, hs.air.1 + 19.0, if p.bypassed { TEXT_AXIS } else { warm });
    pill(p, &format!("PIVOT {:.0} Hz", pivot), px, py + 20.0, if p.bypassed { TEXT_AXIS } else { TEXT });
    let tilt_label = format!("TILT {:+.1} dB", tilt);
    pill(p, &tilt_label, (hs.tilt_lo.0 + hs.tilt_hi.0) * 0.5, p.plot.y + 12.0, if p.bypassed { TEXT_AXIS } else { accent });
    // What the mouse can take hold of, for the host's parameter menu.
    let hit = |p: &mut AqPaint, q: (f32, f32), k: usize| {
        p.params.push(Hit { r: Rect::new(q.0 - 12.0, q.1 - 12.0, 24.0, 24.0), t: Target::Knob(PARAMS[k].id.to_string()) });
    };
    hit(p, hs.tilt_lo, P_TILT);
    hit(p, hs.tilt_hi, P_TILT);
    hit(p, hs.pivot, P_PIVOT);
    hit(p, hs.sub, P_SUB);
    hit(p, hs.air, P_AIR);
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-tilt-eq";
    const VST3_ID: [u8; 16] = [0x82, 0x5a, 0x94, 0xc8, 0xe0, 0x43, 0x88, 0x96, 0xf1, 0x2f, 0x5d, 0xcf, 0xd3, 0xde, 0x6a, 0xda];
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
    type Dsp = TiltEq;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, null_db, sine, song, white_noise, Stereo};
    use aq_suite::bench::run_effect;
    use aq_suite::core::{NoTelemetry, TelemetrySink};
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
        run_effect::<TiltEq>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    /// How much louder a sine at `hz` comes out, in dB, left channel, after half a second.
    fn gain(settings: &[(&'static str, &'static str)], hz: f64, amp: f32) -> f64 {
        let input = Stereo::from_mono(sine(hz, amp, 72_000, RATE));
        let out = play(settings, &input).l;
        20.0 * (level_at(&out[40_000..], hz, RATE) / f64::from(amp)).max(1e-9).log10()
    }

    #[test]
    fn gate1_tilt_eq() {
        let profile = FxProfile { tail_s: 0.5, max_peak: 1.0, opens_flat: true, ..FxProfile::BASE };
        audit_effect::<TiltEq>("AQ Tilt EQ", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn flat_is_the_sound_itself() {
        let noise = white_noise(11, 0.3, 24_000);
        let out = play(&[], &Stereo::from_mono(noise.clone()));
        assert!(null_db(&out.l, &noise) < -120.0, "{}", null_db(&out.l, &noise));
        for hz in [25.0, 100.0, 1_000.0, 8_000.0, 18_000.0] {
            assert!(gain(&[], hz, 0.1).abs() < 0.05, "{hz}: {}", gain(&[], hz, 0.1));
        }
    }

    #[test]
    fn tilt_leans_each_side_by_half_its_db_and_keeps_the_pivot() {
        for tilt in [-12, -8, -3, 3, 6, 9, 12] {
            let set: &'static [(&str, &str)] = Box::leak(Box::new([("tilt", Box::leak(tilt.to_string().into_boxed_str()) as &str)]));
            let (lo, hi, mid) = (gain(set, 30.0, 0.08), gain(set, 15_000.0, 0.08), gain(set, 500.0, 0.08));
            assert!((lo + f64::from(tilt) / 2.0).abs() < 0.3, "tilt {tilt}: low {lo:.2}");
            assert!((hi - f64::from(tilt) / 2.0).abs() < 0.3, "tilt {tilt}: high {hi:.2}");
            assert!(mid.abs() < 0.25, "tilt {tilt}: pivot {mid:.2}");
        }
    }

    #[test]
    fn the_pivot_moves_where_the_two_sides_cross() {
        for pivot in [200.0f32, 500.0, 1_000.0, 2_000.0] {
            let text: &'static str = Box::leak(format!("{pivot:.0} Hz").into_boxed_str());
            let set: &'static [(&str, &str)] = Box::leak(Box::new([("tilt", "8"), ("pivot", text)]));
            let (at, lo, hi) = (gain(set, f64::from(pivot), 0.08), gain(set, f64::from(pivot) / 5.0, 0.08), gain(set, f64::from(pivot) * 5.0, 0.08));
            assert!(at.abs() < 0.3, "pivot {pivot}: {at:.2} dB at the pivot");
            assert!((lo + 4.0).abs() < 0.35, "pivot {pivot}: {lo:.2} dB below");
            assert!((hi - 4.0).abs() < 0.35, "pivot {pivot}: {hi:.2} dB above");
        }
        // A low pivot puts the lift lower in the band than a high one does.
        let low: &'static [(&str, &str)] = &[("tilt", "8"), ("pivot", "200 Hz")];
        let high: &'static [(&str, &str)] = &[("tilt", "8"), ("pivot", "2 kHz")];
        assert!(gain(low, 500.0, 0.08) > gain(high, 500.0, 0.08) + 5.0);
        // Both reach the top of the band once they are well above either pivot.
        assert!(gain(high, 15_000.0, 0.08) > 3.5 && gain(low, 15_000.0, 0.08) > 3.5);
    }

    #[test]
    fn the_sub_and_air_anchors_lift_the_ends_by_the_db_they_say() {
        for v in [-9, -6, 6, 9] {
            let sub: &'static [(&str, &str)] = Box::leak(Box::new([("sub", Box::leak(v.to_string().into_boxed_str()) as &str)]));
            let air: &'static [(&str, &str)] = Box::leak(Box::new([("air", Box::leak(v.to_string().into_boxed_str()) as &str)]));
            let (at_sub, at_air) = (gain(sub, 20.0, 0.08), gain(air, 20_000.0, 0.06));
            assert!((at_sub - f64::from(v)).abs() < 0.3, "sub {v}: {at_sub:.2}");
            assert!((at_air - f64::from(v)).abs() < 0.3, "air {v}: {at_air:.2}");
            // Each anchor stays at its own end.
            assert!(gain(sub, 5_000.0, 0.08).abs() < 0.1, "sub touches the highs: {}", gain(sub, 5_000.0, 0.08));
            assert!(gain(air, 150.0, 0.08).abs() < 0.15, "air touches the lows: {}", gain(air, 150.0, 0.08));
        }
    }

    #[test]
    fn the_output_trim_scales_everything_and_the_ceiling_holds() {
        for db in [-12, -4, 4, 9] {
            let set: &'static [(&str, &str)] = Box::leak(Box::new([("output", Box::leak(db.to_string().into_boxed_str()) as &str)]));
            let got = gain(set, 1_000.0, 0.05);
            assert!((got - f64::from(db)).abs() < 0.1, "output {db}: {got:.2}");
        }
        // The loudest settings on a full song stay finite and under full scale.
        let music = song(RATE, 48_000);
        let out = play(&[("tilt", "12"), ("sub", "12"), ("air", "12"), ("output", "12")], &music);
        assert!(out.iter().all(f32::is_finite));
        assert!(out.peak() <= CEIL + 1e-4, "{:.3}", out.peak());
        // A quiet tone is untouched by the safety stage.
        let quiet = sine(1_000.0, 0.05, 24_000, RATE);
        let out = play(&[("output", "12")], &Stereo::from_mono(quiet.clone())).l;
        assert!(null_db(&out[8_000..], &quiet[8_000..].iter().map(|x| x * 10f32.powf(12.0 / 20.0)).collect::<Vec<_>>()) < -90.0);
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
        // The high tilt handle: up to +4 dB at the top is +8 dB of tilt.
        let from = (g.x(TILT_HIGH_AT), g.y(0.0));
        drag(from, (g.x(TILT_HIGH_AT), g.y(4.0)));
        assert!((now(P_TILT) - 8.0).abs() < 0.15, "tilt {}", now(P_TILT));
        let h = heard();
        assert!(h[0] == 1 && h[2] == 1 && h[1] >= 8, "{h:?}");
        // The pivot diamond, moved to 1 kHz.
        show();
        drag((g.x(500.0), g.y(0.0)), (g.x(1_000.0), g.y(0.0)));
        assert!((now(P_PIVOT) / 1_000.0 - 1.0).abs() < 0.02, "pivot {}", now(P_PIVOT));
        let h2 = heard();
        assert!(h2[0] == 2 && h2[2] == 2, "{h2:?}");
        // The sub handle, up by three dB.
        show();
        let (tilt, pivot, sub, air) = (now(P_TILT), now(P_PIVOT), now(P_SUB), now(P_AIR));
        let sy = g.y(response_db(tilt, pivot, sub, air, SUB_AT, SHOW_RATE));
        drag((g.x(SUB_AT), sy), (g.x(SUB_AT), g.y(g.db(sy) + 3.0)));
        assert!((now(P_SUB) - 3.0).abs() < 0.15, "sub {}", now(P_SUB));
        // The air handle, down by two and a half dB.
        show();
        let (tilt, pivot, sub, air) = (now(P_TILT), now(P_PIVOT), now(P_SUB), now(P_AIR));
        let ay = g.y(response_db(tilt, pivot, sub, air, AIR_AT, SHOW_RATE));
        drag((g.x(AIR_AT), ay), (g.x(AIR_AT), g.y(g.db(ay) - 2.5)));
        assert!((now(P_AIR) + 2.5).abs() < 0.15, "air {}", now(P_AIR));
        // The wheel over the tilt handle tips it by half a dB, and a double click on the sub handle clears it.
        show();
        let tilt = now(P_TILT);
        assert!(binding.editor.wheel(g.x(TILT_HIGH_AT), g.y(tilt * 0.5), 1.0));
        assert!((now(P_TILT) - (tilt + 0.5)).abs() < 0.11, "wheel: {}", now(P_TILT));
        show();
        let (tilt, pivot, sub, air) = (now(P_TILT), now(P_PIVOT), now(P_SUB), now(P_AIR));
        let sy = g.y(response_db(tilt, pivot, sub, air, SUB_AT, SHOW_RATE));
        assert!(binding.editor.down(g.x(SUB_AT), sy, Btn::Left, mods, true, Some(&context)));
        binding.editor.up(Btn::Left, Some(&context));
        assert!(now(P_SUB).abs() < 0.01, "sub double-click: {}", now(P_SUB));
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
        let input = Stereo::from_mono(sine(1_000.0, 0.3, 24_000, RATE));
        let steps = steps(&[("tilt", "0")]);
        let _ = aq_suite::bench::run_effect_ctx::<TiltEq>(RATE, &PARAMS, &steps, &input, 128, None, &heard, 120.0, None, &[]);
        let seen = heard.0.lock().unwrap().clone();
        assert!(!seen.is_empty(), "the analyzer published nothing");
        let top = (0..seen.len()).max_by(|a, b| seen[*a].total_cmp(&seen[*b])).unwrap();
        assert!((place_hz(top) / 1_000.0).ln().abs() < 0.12, "top at {:.0} Hz", place_hz(top));
        assert!(seen[top] > -20.0, "a full enough tone reads {:.1} dB", seen[top]);
        let _ = NoTelemetry;
    }
}
