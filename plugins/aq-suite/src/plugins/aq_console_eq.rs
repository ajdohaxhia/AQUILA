// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Console EQ: a four-band channel equalizer with proportional Q, two circuit characters and switchable high-pass
//! and low-pass filters, the sort of strip a mixing desk has on every channel.
//!
//! Low and high are shelves around a selectable corner; the two mids are bells whose Q rises with how far they are
//! turned, so a small correction is broad and a big one is surgical: the proportional-Q behaviour of classic console
//! channel strips (D. Self, "Small Signal Audio Design", 3rd ed., 2020, ch. 15). The filters are the bilinear designs of
//! R. Bristow-Johnson, "Cookbook formulae for audio EQ biquad filter coefficients", 1994. Clean passes the signal
//! untouched; Warm runs it through a soft input-iron stage that adds even and odd harmonics without moving the tone. The end of the chain bends anything above -1.4 dBFS so the output never reaches full scale.

use aq_dsp::filter::{BiquadCoeffs, BiquadKind, TptBiquad};
use aq_dsp::math::{flush, sanitize, soft_limit};
use aq_suite::bend::Bend;
use aq_suite::core::{AqEffect, ParamView, ProcessCtx};
use aq_suite::graph::{Analyzer, Graph};
use aq_suite::{machine, picture};
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::{TEXT, TEXT_AXIS};
use aq_ui::control::{decibels, hertz, names, Scale};
use aq_ui::lemon_small_fx::view::{Hit, Model, Target};
use aq_ui::power;
use aq_ui::{AqAct, AqCard, AqLayout, AqMouse, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Font, Rect};

const P_LOW_GAIN: usize = 1;
const P_LOW_HZ: usize = 2;
const P_LMID_GAIN: usize = 3;
const P_LMID_HZ: usize = 4;
const P_HMID_GAIN: usize = 5;
const P_HMID_HZ: usize = 6;
const P_HIGH_GAIN: usize = 7;
const P_HIGH_HZ: usize = 8;
const P_HPF: usize = 9;
const P_LPF: usize = 10;
const P_TOPOLOGY: usize = 11;
const P_OUTPUT: usize = 12;

pub const PARAMS: [Param; 13] = [
    power("bypass"),
    decibels("low_gain", "Low", -15, 15, 0),
    hertz("low_hz", "Low Freq", 40.0, 400.0, 286), // 120 Hz
    decibels("lmid_gain", "Low Mid", -15, 15, 0),
    hertz("lmid_hz", "LM Freq", 100.0, 2_000.0, 184), // 250 Hz
    decibels("hmid_gain", "High Mid", -15, 15, 0),
    hertz("hmid_hz", "HM Freq", 600.0, 8_000.0, 331), // 2.5 kHz
    decibels("high_gain", "High", -15, 15, 0),
    hertz("high_hz", "High Freq", 2_000.0, 16_000.0, 400), // 8 kHz
    hertz("hpf", "HPF", 20.0, 400.0, 0).low("Off"),
    hertz("lpf", "LPF", 1_000.0, 20_000.0, 600).high("Off"),
    names("topology", "Topology", &["Clean", "Warm"], 0),
    decibels("output", "Output", -12, 12, 0),
];

const CARDS: &[AqCard] = &[AqCard::new(
    "",
    &["low_gain", "low_hz", "lmid_gain", "lmid_hz", "hmid_gain", "hmid_hz", "high_gain", "high_hz", "hpf", "lpf", "topology", "output"],
)
.columns(6)];
const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::EqCurve)
    .with_title("RESPONSE")
    .with_columns(6)
    .with_cards(CARDS)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Console EQ",
    short: "Console EQ",
    about: "Four-band proportional-Q channel equalizer with dual topology and switchable high-pass and low-pass filters",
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
    ("Vocal Clarity", &[("lmid_gain", "-2.5"), ("lmid_hz", "300 Hz"), ("hmid_gain", "2"), ("hmid_hz", "3 kHz"), ("high_gain", "3"), ("high_hz", "10 kHz"), ("hpf", "90 Hz"), ("output", "-1")]),
    ("Warm Vocal", &[("topology", "Warm"), ("low_gain", "2"), ("low_hz", "120 Hz"), ("lmid_gain", "-1.5"), ("lmid_hz", "300 Hz"), ("hmid_gain", "1.5"), ("hmid_hz", "3.5 kHz"), ("high_gain", "1.5"), ("high_hz", "9 kHz"), ("hpf", "80 Hz"), ("output", "-1")]),
    ("Kick Punch", &[("low_gain", "4"), ("low_hz", "80 Hz"), ("lmid_gain", "-3"), ("lmid_hz", "350 Hz"), ("hmid_gain", "2"), ("hmid_hz", "4 kHz"), ("output", "-1.5")]),
    ("Snare Crack", &[("lmid_gain", "-2"), ("lmid_hz", "250 Hz"), ("hmid_gain", "4"), ("hmid_hz", "2.5 kHz"), ("high_gain", "4"), ("high_hz", "8 kHz"), ("hpf", "100 Hz"), ("output", "-2")]),
    ("Bass Round", &[("low_gain", "3"), ("low_hz", "100 Hz"), ("lmid_gain", "1.5"), ("lmid_hz", "700 Hz"), ("high_gain", "-1"), ("high_hz", "8 kHz"), ("output", "-0.5")]),
    ("Guitar Body", &[("low_gain", "2"), ("low_hz", "120 Hz"), ("lmid_gain", "2"), ("lmid_hz", "400 Hz"), ("hmid_gain", "-2"), ("hmid_hz", "2.5 kHz"), ("high_gain", "2"), ("high_hz", "6 kHz"), ("hpf", "80 Hz"), ("output", "-0.5")]),
    ("Airy Master", &[("hpf", "30 Hz"), ("hmid_gain", "1"), ("hmid_hz", "5 kHz"), ("high_gain", "3.5"), ("high_hz", "12 kHz"), ("output", "-2")]),
    ("Dark Room", &[("low_gain", "2"), ("low_hz", "150 Hz"), ("high_gain", "-3"), ("high_hz", "6 kHz"), ("hpf", "40 Hz"), ("output", "-0.5")]),
    ("Telephone", &[("hpf", "300 Hz"), ("lpf", "3.5 kHz"), ("lmid_gain", "2"), ("lmid_hz", "700 Hz"), ("hmid_gain", "4"), ("hmid_hz", "1.5 kHz"), ("output", "-2")]),
    ("Thin Bright", &[("low_gain", "-4"), ("low_hz", "140 Hz"), ("lmid_gain", "-2"), ("lmid_hz", "300 Hz"), ("hmid_gain", "2"), ("hmid_hz", "3 kHz"), ("high_gain", "3"), ("high_hz", "10 kHz"), ("hpf", "120 Hz"), ("output", "-1")]),
    ("Haze Tamer", &[("lmid_gain", "-2.5"), ("lmid_hz", "450 Hz"), ("hmid_gain", "-3"), ("hmid_hz", "3.2 kHz"), ("high_gain", "-1"), ("high_hz", "8 kHz"), ("output", "-0.5")]),
    ("Piano Warm", &[("topology", "Warm"), ("low_gain", "2"), ("low_hz", "180 Hz"), ("lmid_gain", "-1"), ("lmid_hz", "500 Hz"), ("high_gain", "1.5"), ("high_hz", "8 kHz"), ("output", "-1")]),
    ("Drum Bus", &[("topology", "Warm"), ("low_gain", "3"), ("low_hz", "60 Hz"), ("lmid_gain", "-2"), ("lmid_hz", "400 Hz"), ("hmid_gain", "2"), ("hmid_hz", "4 kHz"), ("high_gain", "2"), ("high_hz", "10 kHz"), ("output", "-2")]),
    ("Lead Cut Through", &[("hpf", "120 Hz"), ("lmid_gain", "-3"), ("lmid_hz", "600 Hz"), ("hmid_gain", "4"), ("hmid_hz", "2.8 kHz"), ("high_gain", "2"), ("high_hz", "9 kHz"), ("output", "-2")]),
    ("Smile Bright", &[("low_gain", "3"), ("low_hz", "80 Hz"), ("lmid_gain", "-1.5"), ("lmid_hz", "500 Hz"), ("high_gain", "3"), ("high_hz", "10 kHz"), ("output", "-2.5")]),
];

// -------------------------------------------------------------------------------------------------------- the sound

/// A gentle shelf slope and the Butterworth cutoff for the filters.
const SHELF_Q: f32 = std::f32::consts::FRAC_1_SQRT_2;
/// Proportional Q: a small turn is broad, a big one is narrow. At 0 dB it is 0.55, at 15 dB 1.30.
fn q_mid(gain: f32) -> f32 {
    0.55 + 0.05 * gain.abs()
}
/// Settings are followed every this many samples; between, the filters glide.
const STRIDE: usize = 16;
const GLIDE_MS: f64 = 15.0;
/// Output safety: nothing bends below the knee, and nothing ever reaches the ceiling.
const KNEE: f32 = 0.85;
const CEIL: f32 = 0.995;
/// The Warm topology's iron: a fixed gentle amount and its offsets.
const WARM_AMOUNT: f32 = 0.40;

/// The settings of every band and filter, in physical units, for drawing and solving the handles.
#[derive(Clone, Copy)]
struct Set {
    low_gain: f32,
    low_hz: f32,
    lmid_gain: f32,
    lmid_hz: f32,
    hmid_gain: f32,
    hmid_hz: f32,
    high_gain: f32,
    high_hz: f32,
    hpf_on: bool,
    hpf_hz: f32,
    lpf_on: bool,
    lpf_hz: f32,
}

fn response_db(s: &Set, hz: f32, rate: f32) -> f32 {
    let m = |kind: BiquadKind, hz0: f32, q: f32, gain: f32| BiquadCoeffs::design(kind, rate, hz0, q, gain).response(hz, rate).magnitude();
    let mut g = 1.0f64;
    g *= m(BiquadKind::LowShelf, s.low_hz, SHELF_Q, s.low_gain);
    g *= m(BiquadKind::Peak, s.lmid_hz, q_mid(s.lmid_gain), s.lmid_gain);
    g *= m(BiquadKind::Peak, s.hmid_hz, q_mid(s.hmid_gain), s.hmid_gain);
    g *= m(BiquadKind::HighShelf, s.high_hz, SHELF_Q, s.high_gain);
    if s.hpf_on {
        g *= m(BiquadKind::HighPass, s.hpf_hz, SHELF_Q, 0.0);
    }
    if s.lpf_on {
        g *= m(BiquadKind::LowPass, s.lpf_hz, SHELF_Q, 0.0);
    }
    (20.0 * g.max(1e-12).log10()) as f32
}

/// What the Warm topology's iron does to one sample: a biased tanh, normalised for quiet sounds.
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

/// The makeup that keeps a typical playing level where it was.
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
    low: TptBiquad,
    lmid: TptBiquad,
    hmid: TptBiquad,
    high: TptBiquad,
    hpf: TptBiquad,
    lpf: TptBiquad,
}

pub struct ConsoleEq {
    rate: f32,
    ch: [Filters; 2],
    low_gain: f32,
    log_low: f32,
    lmid_gain: f32,
    log_lmid: f32,
    hmid_gain: f32,
    log_hmid: f32,
    high_gain: f32,
    log_high: f32,
    log_hpf: f32,
    hpf_mix: f32,
    log_lpf: f32,
    lpf_mix: f32,
    comp: f32,
    gain: f32,
    made: (f32, f32, f32, f32, f32, f32, f32, f32, f32, f32),
    /// The input iron of the Warm topology.
    bend: Bend,
    fresh: bool,
    since: usize,
    analyzer: Analyzer,
}

impl ConsoleEq {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = if self.fresh { 1.0 } else { (1.0 - (-(STRIDE as f64) / (GLIDE_MS * 0.001 * f64::from(self.rate))).exp()) as f32 };
        let to = |now: &mut f32, want: f32| *now += (want - *now) * glide;
        to(&mut self.low_gain, p.f(P_LOW_GAIN));
        to(&mut self.log_low, p.f(P_LOW_HZ).ln());
        to(&mut self.lmid_gain, p.f(P_LMID_GAIN));
        to(&mut self.log_lmid, p.f(P_LMID_HZ).ln());
        to(&mut self.hmid_gain, p.f(P_HMID_GAIN));
        to(&mut self.log_hmid, p.f(P_HMID_HZ).ln());
        to(&mut self.high_gain, p.f(P_HIGH_GAIN));
        to(&mut self.log_high, p.f(P_HIGH_HZ).ln());
        let hpf_on = p.i(P_HPF) > 0;
        to(&mut self.log_hpf, (if hpf_on { p.f(P_HPF) } else { 20.0 }).ln());
        to(&mut self.hpf_mix, if hpf_on { 1.0 } else { 0.0 });
        let lpf_on = p.i(P_LPF) < 600;
        to(&mut self.log_lpf, (if lpf_on { p.f(P_LPF) } else { 1_000.0 }).ln());
        to(&mut self.lpf_mix, if lpf_on { 1.0 } else { 0.0 });
        if self.fresh { self.bend.reset(p.i(P_TOPOLOGY) == 1); }
        self.gain += (10f32.powf(p.f(P_OUTPUT) / 20.0) - self.gain) * glide;
        let (low_hz, lmid_hz, hmid_hz, high_hz) = (
            self.log_low.exp().clamp(40.0, 400.0),
            self.log_lmid.exp().clamp(100.0, 2_000.0),
            self.log_hmid.exp().clamp(600.0, 8_000.0),
            self.log_high.exp().clamp(2_000.0, 16_000.0),
        );
        let (lb, lm, hm, hg) = (
            self.low_gain.clamp(-15.0, 15.0),
            self.lmid_gain.clamp(-15.0, 15.0),
            self.hmid_gain.clamp(-15.0, 15.0),
            self.high_gain.clamp(-15.0, 15.0),
        );
        let (hpf_hz, lpf_hz) = (self.log_hpf.exp().clamp(20.0, 400.0), self.log_lpf.exp().clamp(1_000.0, 20_000.0));
        let made = self.made;
        if self.fresh
            || (made.0 - lb).abs() > 1e-3
            || (made.1 / low_hz - 1.0).abs() > 1e-4
            || (made.2 - lm).abs() > 1e-3
            || (made.3 / lmid_hz - 1.0).abs() > 1e-4
            || (made.4 - hm).abs() > 1e-3
            || (made.5 / hmid_hz - 1.0).abs() > 1e-4
            || (made.6 - hg).abs() > 1e-3
            || (made.7 / high_hz - 1.0).abs() > 1e-4
            || (made.8 / hpf_hz - 1.0).abs() > 1e-4
            || (made.9 / lpf_hz - 1.0).abs() > 1e-4
        {
            self.made = (lb, low_hz, lm, lmid_hz, hm, hmid_hz, hg, high_hz, hpf_hz, lpf_hz);
            for f in &mut self.ch {
                f.low.set_freq_gain(low_hz, SHELF_Q, lb);
                f.lmid.set_freq_gain(lmid_hz, q_mid(lm), lm);
                f.hmid.set_freq_gain(hmid_hz, q_mid(hm), hm);
                f.high.set_freq_gain(high_hz, SHELF_Q, hg);
                f.hpf.set_freq_gain(hpf_hz, SHELF_Q, 0.0);
                f.lpf.set_freq_gain(lpf_hz, SHELF_Q, 0.0);
            }
        }
        self.fresh = false;
    }
}

impl AqEffect for ConsoleEq {
    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1.0 { rate } else { 48_000.0 };
        let filters = Filters {
            low: TptBiquad::new(BiquadKind::LowShelf, rate, 120.0, SHELF_Q, 0.0),
            lmid: TptBiquad::new(BiquadKind::Peak, rate, 250.0, q_mid(0.0), 0.0),
            hmid: TptBiquad::new(BiquadKind::Peak, rate, 2_500.0, q_mid(0.0), 0.0),
            high: TptBiquad::new(BiquadKind::HighShelf, rate, 8_000.0, SHELF_Q, 0.0),
            hpf: TptBiquad::new(BiquadKind::HighPass, rate, 20.0, SHELF_Q, 0.0),
            lpf: TptBiquad::new(BiquadKind::LowPass, rate, 1_000.0, SHELF_Q, 0.0),
        };
        ConsoleEq {
            rate,
            ch: [filters; 2],
            low_gain: 0.0,
            log_low: 120f32.ln(),
            lmid_gain: 0.0,
            log_lmid: 250f32.ln(),
            hmid_gain: 0.0,
            log_hmid: 2_500f32.ln(),
            high_gain: 0.0,
            log_high: 8_000f32.ln(),
            log_hpf: 20f32.ln(),
            hpf_mix: 0.0,
            log_lpf: 1_000f32.ln(),
            lpf_mix: 0.0,
            comp: makeup(WARM_AMOUNT),
            gain: 1.0,
            made: (f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN),
            bend: Bend::new(rate),
            fresh: true,
            since: 0,
            analyzer: Analyzer::new(rate),
        }
    }

    fn reset(&mut self) {
        for f in &mut self.ch {
            f.low.reset();
            f.lmid.reset();
            f.hmid.reset();
            f.high.reset();
            f.hpf.reset();
            f.lpf.reset();
        }
        self.bend.reset(false);
        self.analyzer.clear();
        self.fresh = true;
        self.since = 0;
    }

    fn latency_of(&self, params: ParamView<'_>) -> u32 {
        Bend::latency(params.i(P_TOPOLOGY) == 1)
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        let warm = p.i(P_TOPOLOGY) == 1;
        let (drive, bias) = (1.0 + 4.0 * WARM_AMOUNT, 0.30 * WARM_AMOUNT);
        let rest = bias.tanh();
        let back = self.comp / (drive * (1.0 - rest * rest));
        for i in 0..n {
            if self.since % STRIDE == 0 {
                self.follow(&p);
            }
            self.since = self.since.wrapping_add(1);
            // The input iron comes first, as on a channel strip: the bands boost or cut the coloured sound.
            let (mut yl, mut yr) = self.bend.process(sanitize(left[i]), sanitize(right[i]), warm, |x| ((drive * x + bias).tanh() - rest) * back);
            for (c, y) in [&mut yl, &mut yr].into_iter().enumerate() {
                let f = &mut self.ch[c];
                let hp = f.hpf.process(*y);
                *y += self.hpf_mix * (hp - *y);
                *y = f.low.process(*y);
                *y = f.lmid.process(*y);
                *y = f.hmid.process(*y);
                *y = f.high.process(*y);
                let lp = f.lpf.process(*y);
                *y += self.lpf_mix * (lp - *y);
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
const SHOW_RATE: f32 = 48_000.0;
/// Band ranges: low and low-mid, high-mid and high.
const RANGES: [(f32, f32); 4] = [(40.0, 400.0), (100.0, 2_000.0), (600.0, 8_000.0), (2_000.0, 16_000.0)];
const INKS: [u32; 4] = [0xffd43b, 0x69db7c, 0x4dabf7, 0xf783ac];
const MARKS: [&str; 4] = ["L", "LM", "HM", "H"];
const NAMES: [&str; 4] = ["LOW", "LOW MID", "HIGH MID", "HIGH"];
const GAIN_IDS: [&str; 4] = ["low_gain", "lmid_gain", "hmid_gain", "high_gain"];
const FREQ_IDS: [&str; 4] = ["low_hz", "lmid_hz", "hmid_hz", "high_hz"];
const GAIN_KS: [usize; 4] = [P_LOW_GAIN, P_LMID_GAIN, P_HMID_GAIN, P_HIGH_GAIN];
const FREQ_KS: [usize; 4] = [P_LOW_HZ, P_LMID_HZ, P_HMID_HZ, P_HIGH_HZ];

const NONE: i32 = 0;
const BAND: i32 = 1;
const HPF: i32 = 2;
const LPF: i32 = 3;

/// How much of the picture the machine has; its curve is below it.
const MACHINE: f32 = 0.44;

fn graph(plot: Rect) -> Graph {
    let high = (MACHINE * plot.h).round();
    Graph { r: Rect::new(plot.x, plot.y + high, plot.w, plot.h - high), top: GRAPH_TOP }
}

fn phys(id: &str, plain: f32) -> f32 {
    let k = PARAMS.iter().position(|p| p.id == id).unwrap_or_else(|| panic!("no setting {id}"));
    PARAMS[k].value(plain.round() as i32)
}

fn settings_of(model: &dyn Model) -> Set {
    let p = |id: &str| phys(id, model.plain(id));
    let at = |id: &str| model.plain(id).round() as i32;
    Set {
        low_gain: p("low_gain"),
        low_hz: p("low_hz"),
        lmid_gain: p("lmid_gain"),
        lmid_hz: p("lmid_hz"),
        hmid_gain: p("hmid_gain"),
        hmid_hz: p("hmid_hz"),
        high_gain: p("high_gain"),
        high_hz: p("high_hz"),
        hpf_on: at("hpf") > 0,
        hpf_hz: p("hpf"),
        lpf_on: at("lpf") < 600,
        lpf_hz: p("lpf"),
    }
}

fn band_freq(s: &Set, b: usize) -> f32 {
    match b {
        0 => s.low_hz,
        1 => s.lmid_hz,
        2 => s.hmid_hz,
        _ => s.high_hz,
    }
}

fn band_gain(s: &Set, b: usize) -> f32 {
    match b {
        0 => s.low_gain,
        1 => s.lmid_gain,
        2 => s.hmid_gain,
        _ => s.high_gain,
    }
}

fn with_band(s: &Set, b: usize, hz: f32, gain: f32) -> Set {
    let mut out = *s;
    match b {
        0 => {
            out.low_hz = hz;
            out.low_gain = gain;
        }
        1 => {
            out.lmid_hz = hz;
            out.lmid_gain = gain;
        }
        2 => {
            out.hmid_hz = hz;
            out.hmid_gain = gain;
        }
        _ => {
            out.high_hz = hz;
            out.high_gain = gain;
        }
    }
    out
}

/// The gain a band has to have so that the whole curve reaches `want` dB at its centre `freq`, the band itself at
/// zero: a shelf gives half of its dB at its corner, a bell gives all of it at its centre.
fn band_gain_for(s: &Set, b: usize, freq: f32, want: f32) -> f32 {
    let base = response_db(&with_band(s, b, freq, 0.0), freq, SHOW_RATE);
    let k = if b == 0 || b == 3 { 2.0 } else { 1.0 };
    (k * (want - base)).clamp(-15.0, 15.0)
}

struct Handles {
    bands: [(f32, f32); 4],
    hpf: Option<(f32, f32)>,
    lpf: Option<(f32, f32)>,
}

fn handles(g: &Graph, s: &Set) -> Handles {
    let curve = |hz: f32| response_db(s, hz, SHOW_RATE);
    Handles {
        bands: std::array::from_fn(|b| {
            let hz = band_freq(s, b);
            (g.x(hz), g.y(curve(hz)))
        }),
        hpf: s.hpf_on.then(|| {
            let hz = s.hpf_hz;
            (g.x(hz), g.y(curve(hz)))
        }),
        lpf: s.lpf_on.then(|| {
            let hz = s.lpf_hz;
            (g.x(hz), g.y(curve(hz)))
        }),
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
    let s = settings_of(a.model);
    let hs = handles(&g, &s);
    let dist = |q: (f32, f32)| (q.0 - a.x).hypot(q.1 - a.y);
    let mut pick: Vec<(f32, i32, usize)> = (0..4).map(|b| (dist(hs.bands[b]), BAND, b)).collect();
    if let Some(q) = hs.hpf {
        pick.push((dist(q), HPF, 0));
    }
    if let Some(q) = hs.lpf {
        pick.push((dist(q), LPF, 0));
    }
    pick.sort_by(|x, y| x.0.total_cmp(&y.0));
    let (near, kind, band) = pick[0];
    let hit = near < 15.0;
    match a.mouse {
        AqMouse::Press { double } => {
            *a.hand = [NONE; 4];
            if hit {
                if double {
                    match kind {
                        BAND => a.set.push((GAIN_IDS[band], PARAMS[GAIN_KS[band]].start)),
                        HPF => a.set.push((PARAMS[P_HPF].id, 0)),
                        _ => a.set.push((PARAMS[P_LPF].id, 600)),
                    }
                } else {
                    *a.hand = [kind, band as i32, 0, 0];
                }
            }
        }
        AqMouse::Drag => match *a.hand {
            [BAND, b, ..] => {
                let b = b as usize;
                let hz = g.hz(a.x).clamp(RANGES[b].0, RANGES[b].1);
                let gain = band_gain_for(&s, b, hz, g.db(a.y));
                let (fstep, gstep) = (step_at(FREQ_KS[b], hz), step_at(GAIN_KS[b], gain));
                // Only what the drag actually moves: a straight up-and-down pull is one gesture.
                if fstep != a.model.plain(FREQ_IDS[b]).round() as i32 {
                    a.set.push((FREQ_IDS[b], fstep));
                }
                if gstep != a.model.plain(GAIN_IDS[b]).round() as i32 {
                    a.set.push((GAIN_IDS[b], gstep));
                }
            }
            [HPF, ..] => {
                let hz = g.hz(a.x).clamp(21.0, 400.0);
                a.set.push((PARAMS[P_HPF].id, step_at(P_HPF, hz)));
            }
            [LPF, ..] => {
                let hz = g.hz(a.x).clamp(1_000.0, 19_500.0);
                a.set.push((PARAMS[P_LPF].id, step_at(P_LPF, hz)));
            }
            _ => {}
        },
        AqMouse::Wheel(notches) if hit => match kind {
            BAND => {
                let v = (band_gain(&s, band) + 0.5 * notches).clamp(-15.0, 15.0);
                a.set.push((GAIN_IDS[band], step_at(GAIN_KS[band], v)));
            }
            HPF => {
                let hz = (s.hpf_hz * 1.03f32.powf(notches)).clamp(21.0, 400.0);
                a.set.push((PARAMS[P_HPF].id, step_at(P_HPF, hz)));
            }
            LPF => {
                let hz = (s.lpf_hz * 1.03f32.powf(notches)).clamp(1_000.0, 19_500.0);
                a.set.push((PARAMS[P_LPF].id, step_at(P_LPF, hz)));
            }
            _ => {}
        },
        AqMouse::Release | AqMouse::Menu => {}
        AqMouse::Wheel(_) => {}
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
    let g = graph(p.plot);
    let body = machine::DESK_EQ.within(Rect::new(p.plot.x, p.plot.y, p.plot.w, g.r.y - p.plot.y - 8.0), 0.0);
    machine::DESK_EQ.add(p.c, body, if p.bypassed { 0.35 } else { 1.0 });
    if !p.bypassed { machine::DESK_EQ.glow(p.c, body, 0.9 * ((picture::levels(p).1 + 42.0) / 36.0).clamp(0.0, 1.0)); }
    g.paper(p);
    let s = settings_of(p.model);
    let hs = handles(&g, &s);
    let dim = p.dim_factor();
    let accent = p.ink(p.accent);
    g.curve(p, &|hz| response_db(&s, hz, SHOW_RATE), 2.4, accent, (32.0 * dim).round() as u8);
    let held = p.hand.unwrap_or([NONE; 4]);
    let mouse = p.mouse;
    let hov = |q: (f32, f32)| mouse.is_some_and(|m| (m.0 - q.0).hypot(m.1 - q.1) < 15.0);
    // The two filters, when they are on: a diamond cut into the curve where they turn it down.
    for (on, name, hz, is_hpf) in [(hs.hpf, "HPF", s.hpf_hz, true), (hs.lpf, "LPF", s.lpf_hz, false)] {
        let Some(q) = on else { continue };
        let hot = (held[0] == HPF && is_hpf) || (held[0] == LPF && !is_hpf) || hov(q);
        let ink = if p.bypassed { TEXT } else { Color::rgb(0xffffff) };
        if hot {
            p.c.fill_circle(q.0, q.1, 14.0, accent.with_alpha(55));
        }
        let d = [(q.0, q.1 - 6.0), (q.0 + 6.0, q.1), (q.0, q.1 + 6.0), (q.0 - 6.0, q.1)];
        p.c.fill_polygon(&d, ink);
        p.c.fill_circle(q.0, q.1, 1.8, Color::rgb(0x0b0d11));
        let text = format!("{name} {hz:.0} Hz");
        let ty = if q.1 > p.plot.bottom() - 42.0 { q.1 - 18.0 } else { q.1 + 18.0 };
        pill(p, &text, q.0, ty, if p.bypassed { TEXT_AXIS } else { ink });
    }
    // The four bands: their own colour, a letter and, when hot, their name and numbers.
    let mut hot_band = if held[0] == BAND { Some(held[1] as usize) } else { None };
    if hot_band.is_none() && mouse.is_some() {
        let (m0, m1) = mouse.unwrap();
        let mut best = (16.0f32, 0usize);
        for b in 0..4 {
            let d = (m0 - hs.bands[b].0).hypot(m1 - hs.bands[b].1);
            if d < best.0 {
                best = (d, b);
            }
        }
        if best.0 < 15.0 {
            hot_band = Some(best.1);
        }
    }
    for b in 0..4 {
        let q = hs.bands[b];
        let ink = p.ink(Color::rgb(INKS[b]));
        let hot = hov(q) || (held[0] == BAND && held[1] == b as i32);
        if hot {
            p.c.fill_circle(q.0, q.1, 15.0, ink.with_alpha(60));
        }
        p.c.fill_circle(q.0, q.1, 9.5, ink);
        let tone = if p.bypassed { TEXT } else { Color::rgb(0x0b0d11) };
        p.c.text_center(Font::new(9).bold(), Rect::new(q.0 - 9.0, q.1 - 8.0, 18.0, 16.0), tone, MARKS[b]);
    }
    if let Some(b) = hot_band {
        let q = hs.bands[b];
        let text = format!("{} {:.0} Hz {:+.1} dB", NAMES[b], band_freq(&s, b), band_gain(&s, b));
        let ink = if p.bypassed { TEXT_AXIS } else { p.ink(Color::rgb(INKS[b])) };
        pill(p, &text, q.0, q.1 - 22.0, ink);
    }
    let hit = |p: &mut AqPaint, q: (f32, f32), k: usize| {
        p.params.push(Hit { r: Rect::new(q.0 - 12.0, q.1 - 12.0, 24.0, 24.0), t: Target::Knob(PARAMS[k].id.to_string()) });
    };
    for b in 0..4 {
        hit(p, hs.bands[b], GAIN_KS[b]);
    }
    if let Some(q) = hs.hpf {
        hit(p, q, P_HPF);
    }
    if let Some(q) = hs.lpf {
        hit(p, q, P_LPF);
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-console-eq";
    const VST3_ID: [u8; 16] = [0x2d, 0x81, 0xc3, 0xa5, 0x12, 0x47, 0x4e, 0xf7, 0xe3, 0x7a, 0x59, 0x83, 0x30, 0x4a, 0xea, 0x4e];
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
    type Dsp = ConsoleEq;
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
        run_effect::<ConsoleEq>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    fn gain(settings: &[(&'static str, &'static str)], hz: f64, amp: f32) -> f64 {
        let (frames, from) = if hz < 25.0 { (144_000usize, 72_000usize) } else { (72_000usize, 40_000usize) };
        let input = Stereo::from_mono(sine(hz, amp, frames, RATE));
        let out = play(settings, &input).l;
        20.0 * (level_at(&out[from..], hz, RATE) / f64::from(amp)).max(1e-9).log10()
    }

    fn harmonic(settings: &[(&'static str, &'static str)], hz: f64, amp: f32, k: usize) -> f64 {
        let out = play(settings, &Stereo::from_mono(sine(hz, amp, 96_000, RATE))).l;
        20.0 * (level_at(&out[48_000..], hz * k as f64, RATE) / level_at(&out[48_000..], hz, RATE)).max(1e-12).log10()
    }

    #[test]
    fn gate1_console_eq() {
        let profile = FxProfile { tail_s: 0.5, max_peak: 1.0, opens_flat: true, ..FxProfile::BASE };
        audit_effect::<ConsoleEq>("AQ Console EQ", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn warm_is_late_by_what_it_says_and_its_high_notes_do_not_fold_back() {
        let late = |settings: &[(&'static str, &'static str)]| ConsoleEq::new(RATE).latency_of(ParamView { steps: &steps(settings), defs: &PARAMS });
        assert_eq!((late(&[]), late(&[("topology", "Warm")])), (0, aq_suite::bend::LATE as u32));
        for p in aq_suite::presets::resolve(Plugin::SPEC.def, PRESETS).iter().filter(|p| p.steps[P_TOPOLOGY] == 1) {
            for hz in [5_001.0, 7_001.0, 9_001.0] {
                let out = run_effect::<ConsoleEq>(RATE, &PARAMS, &p.steps, &Stereo::from_mono(sine(hz, 0.5, 72_000, RATE)), 256, None).l;
                let db = aq_suite::audit::folded_db(&out[24_000..], hz, RATE);
                assert!(db < -60.0, "{}: {hz} Hz comes back {db:.1} dB below itself where it does not belong", p.name);
            }
        }
    }

    #[test]
    fn flat_is_the_sound_itself() {
        let noise = white_noise(17, 0.3, 24_000);
        let out = play(&[], &Stereo::from_mono(noise.clone()));
        assert!(null_db(&out.l, &noise) < -120.0, "{}", null_db(&out.l, &noise));
        for hz in [25.0, 100.0, 1_000.0, 8_000.0, 18_000.0] {
            assert!(gain(&[], hz, 0.1).abs() < 0.05, "{hz}: {}", gain(&[], hz, 0.1));
        }
    }

    #[test]
    fn each_band_gives_and_takes_the_db_it_says_at_its_own_frequency() {
        // Low shelf: full on the low plateau, half at its corner, nothing high up.
        for (set, hz) in [
            (&[("low_gain", "9")][..], 20.0),
            (&[("low_gain", "-9")][..], 20.0),
            (&[("low_gain", "12"), ("low_hz", "400 Hz")][..], 400.0),
        ] {
            let want = if set[0].1 == "-9" { -9.0 } else if set[0].1 == "12" { 6.0 } else { 9.0 };
            let got = gain(set, hz, 0.08);
            assert!((got - want).abs() < 0.3, "low {set:?} at {hz}: {got:.2}");
            assert!(gain(set, 4_000.0, 0.08).abs() < 0.15, "low {set:?} tail");
        }
        assert!(gain(&[("low_gain", "12"), ("low_hz", "40 Hz")], 400.0, 0.08).abs() < 0.3);
        // Low-mid bell.
        for (set, hz, want) in [
            (&[("lmid_gain", "9"), ("lmid_hz", "500 Hz")][..], 500.0, 9.0),
            (&[("lmid_gain", "-9"), ("lmid_hz", "500 Hz")][..], 500.0, -9.0),
        ] {
            let got = gain(set, hz, 0.08);
            assert!((got - want).abs() < 0.3, "low mid {set:?}: {got:.2}");
            assert!(gain(set, 40.0, 0.08).abs() < 0.1);
            assert!(gain(set, 8_000.0, 0.08).abs() < 0.1);
        }
        assert!(gain(&[("lmid_gain", "9")], 250.0, 0.08) > 8.4);
        assert!(gain(&[("lmid_gain", "9"), ("lmid_hz", "1 kHz")], 250.0, 0.08) < 3.0);
        // High-mid bell.
        for (set, hz, want) in [
            (&[("hmid_gain", "9")][..], 2_500.0, 9.0),
            (&[("hmid_gain", "-9")][..], 2_500.0, -9.0),
            (&[("hmid_gain", "9"), ("hmid_hz", "8 kHz")][..], 8_000.0, 9.0),
        ] {
            let got = gain(set, hz, 0.08);
            assert!((got - want).abs() < 0.3, "high mid {set:?} at {hz}: {got:.2}");
            assert!(gain(set, 80.0, 0.08).abs() < 0.1);
        }
        // High shelf: full at the top, half at its corner.
        for (set, hz, want) in [
            (&[("high_gain", "9")][..], 20_000.0, 9.0),
            (&[("high_gain", "-9")][..], 20_000.0, -9.0),
            (&[("high_gain", "9"), ("high_hz", "4 kHz")][..], 4_000.0, 4.5),
        ] {
            let got = gain(set, hz, 0.06);
            assert!((got - want).abs() < 0.3, "high {set:?} at {hz}: {got:.2}");
            assert!(gain(set, 200.0, 0.08).abs() < 0.1);
        }
        assert!(gain(&[("high_gain", "9"), ("high_hz", "16 kHz")], 4_000.0, 0.08) < 1.0);
    }

    #[test]
    fn the_mids_get_narrower_as_they_are_turned_further() {
        // Low mid at 500 Hz: at twice the frequency a +12 dB bell keeps a smaller share of its dB than a +3 one.
        let l_big = gain(&[("lmid_gain", "12"), ("lmid_hz", "500 Hz")], 1_000.0, 0.08) / 12.0;
        let l_small = gain(&[("lmid_gain", "3"), ("lmid_hz", "500 Hz")], 1_000.0, 0.08) / 3.0;
        assert!(gain(&[("lmid_gain", "12"), ("lmid_hz", "500 Hz")], 500.0, 0.08) > 11.6);
        assert!(l_big < l_small - 0.12, "low mid: {l_big:.2} of its dB against {l_small:.2}");
        let l_cut_big = gain(&[("lmid_gain", "-12"), ("lmid_hz", "500 Hz")], 1_000.0, 0.08).abs() / 12.0;
        let l_cut_small = gain(&[("lmid_gain", "-3"), ("lmid_hz", "500 Hz")], 1_000.0, 0.08).abs() / 3.0;
        assert!(l_cut_big < l_cut_small - 0.12, "low mid cut: {l_cut_big:.2} against {l_cut_small:.2}");
        // High mid at 2.5 kHz.
        let h_big = gain(&[("hmid_gain", "12")], 5_000.0, 0.08) / 12.0;
        let h_small = gain(&[("hmid_gain", "3")], 5_000.0, 0.08) / 3.0;
        assert!(gain(&[("hmid_gain", "12")], 2_500.0, 0.08) > 11.6);
        assert!(h_big < h_small - 0.12, "high mid: {h_big:.2} of its dB against {h_small:.2}");
        let h_cut_big = gain(&[("hmid_gain", "-12")], 5_000.0, 0.08).abs() / 12.0;
        let h_cut_small = gain(&[("hmid_gain", "-3")], 5_000.0, 0.08).abs() / 3.0;
        assert!(h_cut_big < h_cut_small - 0.12, "high mid cut: {h_cut_big:.2} against {h_cut_small:.2}");
    }

    #[test]
    fn the_high_pass_and_low_pass_cut_where_their_knobs_say() {
        for (set, cutoff, far) in [
            (&[("hpf", "100 Hz")][..], 100.0, 25.0),
            (&[("hpf", "300 Hz")][..], 300.0, 70.0),
        ] {
            let at = gain(set, cutoff, 0.08);
            assert!((at + 3.0).abs() < 0.3, "HPF {cutoff}: {at:.2} dB at the corner");
            assert!(gain(set, far, 0.08) < -18.0, "HPF {cutoff}: {:.2} dB below", gain(set, far, 0.08));
            assert!(gain(set, 2_000.0, 0.08).abs() < 0.15, "HPF {cutoff} touches the mids");
        }
        for (set, cutoff, far) in [
            (&[("lpf", "2 kHz")][..], 2_000.0, 10_000.0),
            (&[("lpf", "5 kHz")][..], 5_000.0, 18_000.0),
        ] {
            let at = gain(set, cutoff, 0.06);
            assert!((at + 3.0).abs() < 0.3, "LPF {cutoff}: {at:.2} dB at the corner");
            assert!(gain(set, far, 0.06) < -18.0, "LPF {cutoff}: {:.2} dB above", gain(set, far, 0.06));
            assert!(gain(set, 100.0, 0.08).abs() < 0.15, "LPF {cutoff} touches the lows");
        }
        // Off is off, and both together leave the middle alone.
        assert!(gain(&[("hpf", "Off")], 25.0, 0.08).abs() < 0.05);
        assert!(gain(&[("lpf", "Off")], 18_000.0, 0.08).abs() < 0.05);
        let both: &'static [(&str, &str)] = &[("hpf", "100 Hz"), ("lpf", "5 kHz")];
        assert!(gain(both, 1_000.0, 0.08).abs() < 0.2);
        assert!(gain(both, 30.0, 0.08) < -15.0 && gain(both, 16_000.0, 0.08) < -15.0);
    }

    #[test]
    fn the_two_topologies_share_the_tone_and_differ_in_harmonics() {
        // Same tone through both.
        let clean = gain(&[("topology", "Clean")], 1_000.0, 0.25);
        let warm = gain(&[("topology", "Warm")], 1_000.0, 0.25);
        assert!(clean.abs() < 0.1 && (warm - clean).abs() < 0.15, "clean {clean:.2}, warm {warm:.2}");
        // With the bands in, at a typical playing level where the makeup holds: the same tone through both.
        let with_eq_clean = gain(&[("topology", "Clean"), ("low_gain", "6"), ("hmid_gain", "6"), ("hmid_hz", "3 kHz")], 60.0, 0.25);
        let with_eq_warm = gain(&[("topology", "Warm"), ("low_gain", "6"), ("hmid_gain", "6"), ("hmid_hz", "3 kHz")], 60.0, 0.25);
        assert!((with_eq_clean - with_eq_warm).abs() < 0.15, "{with_eq_clean:.2} vs {with_eq_warm:.2}");
        assert!(with_eq_clean > 2.5, "the low shelf lifts the tone: {with_eq_clean:.2}");
        // Clean adds nothing; Warm adds both even and odd harmonics.
        for k in 2..=4 {
            assert!(harmonic(&[("topology", "Clean")], 1_000.0, 0.25, k) < -80.0, "clean H{k}");
        }
        let h2 = harmonic(&[("topology", "Warm")], 1_000.0, 0.25, 2);
        let h3 = harmonic(&[("topology", "Warm")], 1_000.0, 0.25, 3);
        assert!(h2 > -45.0 && h3 > -45.0, "warm H2 {h2:.1}, H3 {h3:.1}");
    }

    #[test]
    fn the_output_trim_scales_everything_and_the_ceiling_holds() {
        for db in [-9, -3, 4] {
            let set: &'static [(&str, &str)] = Box::leak(Box::new([("output", Box::leak(db.to_string().into_boxed_str()) as &str)]));
            let got = gain(set, 1_000.0, 0.05);
            assert!((got - f64::from(db)).abs() < 0.1, "output {db}: {got:.2}");
        }
        let music = song(RATE, 48_000);
        let out = play(
            &[("low_gain", "15"), ("lmid_gain", "15"), ("hmid_gain", "15"), ("high_gain", "15"), ("hpf", "30 Hz"), ("topology", "Warm"), ("output", "12")],
            &music,
        );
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
    fn the_handles_drag_the_bands_and_the_filters_they_show() {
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
        let now = |id: &str| {
            let k = PARAMS.iter().position(|p| p.id == id).unwrap();
            PARAMS[k].value(binding.params.v(k))
        };
        let drag = |from: (f32, f32), to: (f32, f32)| {
            assert!(binding.editor.down(from.0, from.1, Btn::Left, mods, false, Some(&context)));
            for k in 1..=8 {
                binding.editor.moved(from.0 + (to.0 - from.0) * k as f32 / 8.0, from.1 + (to.1 - from.1) * k as f32 / 8.0);
            }
            binding.editor.up(Btn::Left, Some(&context));
        };
        let heard = || -> Vec<usize> { host.0.iter().map(|n| n.load(std::sync::atomic::Ordering::Relaxed)).collect() };
        // The low-mid handle: to 1 kHz and +6 dB. The host hears a frequency gesture and a gain gesture.
        drag((g.x(250.0), g.y(0.0)), (g.x(1_000.0), g.y(6.0)));
        assert!((now("lmid_hz") / 1_000.0 - 1.0).abs() < 0.03, "lmid hz {}", now("lmid_hz"));
        assert!((now("lmid_gain") - 6.0).abs() < 0.2, "lmid gain {}", now("lmid_gain"));
        let h1 = heard();
        assert!(h1[0] == 2 && h1[2] == 2 && h1[1] >= 16, "{h1:?}");
        // The high shelf: +6 dB at its corner means +12 dB of shelf gain, and it is one gesture.
        show();
        let s = settings_of(&binding.model());
        let hq = handles(&g, &s).bands[3];
        drag(hq, (g.x(8_000.0), g.y(6.0)));
        assert!((now("high_gain") - 12.0).abs() < 0.25, "high gain {}", now("high_gain"));
        assert!((response_db(&settings_of(&binding.model()), 8_000.0, RATE) - 6.0).abs() < 0.2);
        let h2 = heard();
        assert!(h2[0] == h1[0] + 1 && h2[2] == h1[2] + 1, "{h1:?} -> {h2:?}");
        // The low shelf: down to -4 dB at its corner.
        show();
        let s = settings_of(&binding.model());
        let lq = handles(&g, &s).bands[0];
        let base = response_db(&with_band(&s, 0, 120.0, 0.0), 120.0, RATE);
        drag(lq, (g.x(120.0), g.y(-4.0)));
        let want_gain = 2.0 * (-4.0 - base);
        assert!((now("low_gain") - want_gain).abs() < 0.25, "low gain {} want {want_gain:.2}", now("low_gain"));
        assert!((response_db(&settings_of(&binding.model()), 120.0, RATE) + 4.0).abs() < 0.2);
        // Turn the filters on through a preset and drag their markers along the curve.
        let preset = |name: &str| PRESETS.iter().position(|(n, _)| *n == name).unwrap();
        let _ = binding.editor.apply_preset(preset("Telephone"));
        show();
        let s = settings_of(&binding.model());
        let hs = handles(&g, &s);
        let before_hpf = now("hpf");
        let hq = hs.hpf.expect("HPF marker shows when the filter is on");
        drag(hq, (g.x(200.0), hq.1));
        assert!((now("hpf") / 200.0 - 1.0).abs() < 0.04, "HPF moved from {before_hpf:.0} to {:.1}", now("hpf"));
        assert!((handles(&g, &settings_of(&binding.model())).lpf).is_some(), "LPF marker stays on");
        let lq = handles(&g, &settings_of(&binding.model())).lpf.unwrap();
        drag(lq, (g.x(5_000.0), lq.1));
        assert!((now("lpf") / 5_000.0 - 1.0).abs() < 0.04, "LPF moved to {:.0}", now("lpf"));
        // A double click on a band handle clears only its gain; the wheel turns it by half a dB.
        let _ = binding.editor.apply_preset(preset("Kick Punch"));
        show();
        let s = settings_of(&binding.model());
        let lq = handles(&g, &s).bands[0];
        assert!(binding.editor.wheel(lq.0, lq.1, 2.0));
        assert!((now("low_gain") - (s.low_gain + 1.0)).abs() < 0.11, "wheel: {} from {}", now("low_gain"), s.low_gain);
        show();
        let s = settings_of(&binding.model());
        let lq = handles(&g, &s).bands[0];
        assert!(binding.editor.down(lq.0, lq.1, Btn::Left, mods, true, Some(&context)));
        binding.editor.up(Btn::Left, Some(&context));
        assert!(now("low_gain").abs() < 0.01, "double-click: {}", now("low_gain"));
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
        let input = Stereo::from_mono(sine(1_200.0, 0.3, 24_000, RATE));
        let steps = steps(&[]);
        let _ = aq_suite::bench::run_effect_ctx::<ConsoleEq>(RATE, &PARAMS, &steps, &input, 128, None, &heard, 120.0, None, &[]);
        let seen = heard.0.lock().unwrap().clone();
        assert!(!seen.is_empty(), "the analyzer published nothing");
        let top = (0..seen.len()).max_by(|a, b| seen[*a].total_cmp(&seen[*b])).unwrap();
        assert!((place_hz(top) / 1_200.0).ln().abs() < 0.12, "top at {:.0} Hz", place_hz(top));
        assert!(seen[top] > -20.0, "a full enough tone reads {:.1} dB", seen[top]);
    }
}
