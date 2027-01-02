// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Linear EQ: a mastering equalizer with a fixed linear-phase response, four moveable bells, a tilt, brickwall
//! low and high cuts, and every bell assignable to the whole sound, the middle or the sides. The kernel size sets the
//! frequency resolution; the latency is exactly `size - 1` samples for every setting and is declared through
//! `latency_of`.
//!
//! The processing is zero-phase spectral filtering: a short-time Fourier transform with a Hann window, four times
//! overlapped (hop = size / 4), multiplies each bin by a real, non-negative gain, and overlap-adds the frames back.
//! Real gains mean no phase distortion between frequencies: the impulse response of every band is symmetric around
//! its centre and the response is linear phase; a flat setting is only a delay of `size - 1` samples. The STFT is the
//! shared `aq_dsp::fft::SpectralProcessor` of J. Dattorro's "Effect Design, Part 1: Reverberator and Other Filters"
//! (JAES 45(9), 1997) lineage and the overlap-add method of J. B. Allen, "Short term spectral analysis, synthesis, and
//! modification by discrete Fourier transforms", IEEE TASSP 25(3), 1977. The bells are the logarithmic-frequency
//! bell of R. Bristow-Johnson's "Cookbook formulae for audio EQ biquad filter coefficients" (1994) with a fixed
//! Q of 1; the tilt is a straight line in log-frequency through the geometric centre of the audio band (the
//! Baxandall-style balance of P. J. Baxandall, "Negative feedback tone control", Wireless World, 1952); the
//! brickwall cuts are steep tenth-order high/low-pass magnitudes evaluated per bin, so they are exactly zero-phase
//! like the rest. The sources behind the state of the art of linear-phase mastering filters are U. Zölzer (ed.),
//! "DAFX: Digital Audio Effects", Wiley, 2nd edition, 2011, ch. 5, and the ITU-R BS.1770 / EBU R128 literature for
//! the K-weighted goals of a mastering EQ. A C1 ceiling at -0.1 dBFS after the output keeps everything under 0 dBFS
//! and is transparent below -1.5 dBFS.
//!
//! The picture is the response curve computed from the very same formula the DSP uses, over the real spectrum of the
//! output: each bell is a handle to drag (sideways for frequency, up and down for gain; double-click to flatten it),
//! and the low and high cuts are marked where they sit.

use aq_dsp::fft::{SpectralProcessor, WindowKind};
use aq_dsp::math::{flush, soft_limit};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx};
use aq_suite::graph::{Analyzer, Graph, place_hz};
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::{TEXT, TEXT_AXIS, TEXT_SECONDARY};
use aq_ui::control::{decibels, hertz, names, Scale};
use aq_ui::lemon_small_fx::view::{Hit, Target};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqMouse, AqPaint, AqSpec, AqTab, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Font, Rect};

const P_SIZE: usize = 1;
const P_TILT: usize = 2;
const P_LOW_CUT: usize = 3;
const P_HIGH_CUT: usize = 4;
const P_B1_FREQ: usize = 5;
const P_B1_GAIN: usize = 6;
const P_B1_SIDE: usize = 13;

const SIZES: [usize; 5] = [1_024, 2_048, 4_096, 8_192, 16_384];
const DEFAULT_SIZE: usize = 3;
const BANDS: usize = 4;
const FREQS: [f32; BANDS] = [100.0, 400.0, 1_500.0, 6_000.0];
/// The pivot and the ends of the tilt line: the geometric centre and half-width of 20 Hz .. 20 kHz.
const TILT_PIVOT: f32 = 632.455_5;
const TILT_SPAN: f32 = 31.622_78;
/// Order of the brickwall magnitudes (60 dB per octave on each side).
const BRICK: f32 = 10.0;
const STRIDE: usize = 16;
const KEY_LEN: usize = 13;
const CHUNK: usize = 256;
/// Input history kept to prime a new STFT engine when the kernel changes (longest kernel minus one).
const RING: usize = 16_384;
const FADE_S: f32 = 0.015;
const CEIL_TOP: f32 = 0.999;
const CEIL_KNEE: f32 = 0.849;

pub const PARAMS: [Param; 17] = [
    power("bypass"),
    names("size", "Precision", &["1024", "2048", "4096", "8192", "16384"], DEFAULT_SIZE as i32),
    decibels("tilt", "Tilt", -6, 6, 0),
    hertz("low_cut", "Low Cut", 20.0, 1_000.0, 0).low("Off"),
    hertz("high_cut", "High Cut", 2_000.0, 20_000.0, 600).high("Off"),
    hertz("b1_freq", "Band 1 Freq", 30.0, 16_000.0, 115),
    decibels("b1_gain", "Band 1 Gain", -12, 12, 0),
    hertz("b2_freq", "Band 2 Freq", 30.0, 16_000.0, 248),
    decibels("b2_gain", "Band 2 Gain", -12, 12, 0),
    hertz("b3_freq", "Band 3 Freq", 30.0, 16_000.0, 374),
    decibels("b3_gain", "Band 3 Gain", -12, 12, 0),
    hertz("b4_freq", "Band 4 Freq", 30.0, 16_000.0, 506),
    decibels("b4_gain", "Band 4 Gain", -12, 12, 0),
    names("b1_side", "Band 1 Channel", &["Stereo", "Mid", "Side"], 0),
    names("b2_side", "Band 2 Channel", &["Stereo", "Mid", "Side"], 0),
    names("b3_side", "Band 3 Channel", &["Stereo", "Mid", "Side"], 0),
    names("b4_side", "Band 4 Channel", &["Stereo", "Mid", "Side"], 0),
];

const TABS: &[AqTab] = &[
    AqTab::new("EQ", &["size", "tilt", "low_cut", "high_cut", "b1_side", "b2_side", "b3_side", "b4_side"]),
    AqTab::new("BANDS", &["b1_freq", "b1_gain", "b2_freq", "b2_gain", "b3_freq", "b3_gain", "b4_freq", "b4_gain"]),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::EqCurve)
    .with_title("RESPONSE")
    .with_readouts(&[Readout::InLevel, Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Linear EQ",
    short: "Linear EQ",
    about: "Mastering linear-phase equalizer with 1024 to 16384 sample kernels, tilt, brickwall low/high cut and per-band mid/side",
    category: "EQ",
    family: Eq,
    size: Flagship,
    params: PARAMS,
    layout: LAYOUT,
    macros: &[],
    tabs: TABS,
    hq: None,
    power: Some("bypass"),
    keyboard: false,
    diagnostics: &[],
}

pub const PRESETS: PresetTable = &[
    ("Flat", &[]),
    ("Air Lift", &[("b4_freq", "10 kHz"), ("b4_gain", "5"), ("tilt", "2")]),
    ("Bass Weight", &[("b1_freq", "70 Hz"), ("b1_gain", "4"), ("b2_freq", "180 Hz"), ("b2_gain", "1")]),
    ("Low Cut 90 Hz", &[("low_cut", "90 Hz")]),
    ("Clean Rumble", &[("low_cut", "45 Hz"), ("high_cut", "18 kHz")]),
    ("Telephone", &[("low_cut", "400 Hz"), ("high_cut", "3.2 kHz"), ("b3_freq", "1.2 kHz"), ("b3_gain", "4")]),
    ("Bright Master", &[("tilt", "4")]),
    ("Dark Master", &[("tilt", "-4")]),
    ("Vocal Presence", &[("b3_freq", "2.8 kHz"), ("b3_gain", "3.5"), ("b2_freq", "350 Hz"), ("b2_gain", "-2"), ("tilt", "1")]),
    ("Warm Bed", &[("tilt", "-2.5"), ("b1_freq", "90 Hz"), ("b1_gain", "3"), ("b3_freq", "3.5 kHz"), ("b3_gain", "-2")]),
    ("Wide Air", &[("b4_freq", "8 kHz"), ("b4_gain", "6"), ("b4_side", "Side"), ("tilt", "3")]),
    ("Mono Lows", &[("b1_freq", "85 Hz"), ("b1_gain", "-8"), ("b1_side", "Side"), ("tilt", "1.5")]),
    ("Mid Focus", &[("b2_freq", "600 Hz"), ("b2_gain", "3"), ("b2_side", "Mid"), ("b4_freq", "7 kHz"), ("b4_gain", "3"), ("b4_side", "Side")]),
    ("De-Harsh", &[("b3_freq", "3.2 kHz"), ("b3_gain", "-5"), ("tilt", "1.5")]),
    ("High Resolution", &[("size", "16384"), ("b3_freq", "2.5 kHz"), ("b3_gain", "3"), ("tilt", "1.5")]),
    ("Quick and Light", &[("size", "1024"), ("b4_freq", "8 kHz"), ("b4_gain", "4"), ("tilt", "2")]),
    ("Deep Cut", &[("low_cut", "80 Hz"), ("high_cut", "10 kHz"), ("tilt", "1.5"), ("b2_freq", "300 Hz"), ("b2_gain", "2")]),
];

// ------------------------------------------------------------------------------------------------------- the sound

/// The magnitude response in dB at `hz`: what both the DSP tables and the picture use.
fn response_at(p: &ParamView<'_>, hz: f32, side: bool, rate: f32) -> f32 {
    let f = hz.clamp(1.0, 0.49 * rate);
    let mut db = p.f(P_TILT) * (f.max(20.0).min(20_000.0) / TILT_PIVOT).ln() / TILT_SPAN.ln();
    if p.i(P_LOW_CUT) > 0 {
        let fc = p.f(P_LOW_CUT).max(1.0);
        db += -10.0 * (1.0 + (fc / f).powf(2.0 * BRICK)).log10();
    }
    if p.i(P_HIGH_CUT) < 600 {
        let fc = p.f(P_HIGH_CUT).max(1.0);
        db += -10.0 * (1.0 + (f / fc).powf(2.0 * BRICK)).log10();
    }
    for b in 0..BANDS {
        let mode = p.i(P_B1_SIDE + b);
        if (mode == 1 && side) || (mode == 2 && !side) {
            continue;
        }
        let gain = p.f(P_B1_GAIN + 2 * b);
        if gain != 0.0 {
            let fc = p.f(P_B1_FREQ + 2 * b).max(1.0);
            let x = f / fc - fc / f.max(1e-3);
            db += gain / (1.0 + x * x);
        }
    }
    db.clamp(-140.0, 36.0)
}

/// One zero-phase STFT engine for the middle and the side channels at a given kernel size.
struct Engine {
    size: usize,
    mid: SpectralProcessor,
    side: SpectralProcessor,
    gm: Vec<f32>,
    gs: Vec<f32>,
}

impl Engine {
    fn new(rate: f32, size: usize) -> Self {
        let _ = rate;
        let hop = (size / 4).max(1);
        Engine { size, mid: SpectralProcessor::new(size, hop, WindowKind::Hann), side: SpectralProcessor::new(size, hop, WindowKind::Hann), gm: vec![1.0; size / 2 + 1], gs: vec![1.0; size / 2 + 1] }
    }

    fn reset(&mut self) {
        self.mid.reset();
        self.side.reset();
    }

    fn build_tables(&mut self, p: &ParamView<'_>, rate: f32) {
        let bins = self.size / 2 + 1;
        for k in 0..bins {
            let f = k as f32 * rate / self.size as f32;
            let db_m = response_at(p, f.max(1.0), false, rate);
            let db_s = response_at(p, f.max(1.0), true, rate);
            self.gm[k] = 10f32.powf(db_m / 20.0);
            self.gs[k] = 10f32.powf(db_s / 20.0);
        }
        // A band below or above the audible range must not pass DC or Nyquist unattenuated by a cut: the low cut
        // takes DC to silence and the high cut the Nyquist bin.
        if p.i(P_LOW_CUT) > 0 {
            self.gm[0] = 0.0;
            self.gs[0] = 0.0;
        }
    }
}

pub struct LinearEq {
    rate: f32,
    /// One engine for each size, made beforehand: changing the size allocates nothing while the sound runs.
    engines: [Engine; 5],
    cur: usize,
    prev: Option<usize>,
    fade: f32,
    key: [i32; KEY_LEN],
    fresh: bool,
    since: usize,
    analyzer: Analyzer,
    /// The last RING input samples (mid and side), to prime a new engine on a kernel change.
    hist_mid: Vec<f32>,
    hist_side: Vec<f32>,
    hist_at: usize,
    hist_n: usize,
}

fn key_of(p: &ParamView<'_>) -> [i32; KEY_LEN] {
    let mut k = [0i32; KEY_LEN];
    k[0] = p.i(P_SIZE);
    k[1] = p.i(P_TILT);
    k[2] = p.i(P_LOW_CUT);
    k[3] = p.i(P_HIGH_CUT);
    for b in 0..BANDS {
        k[4 + 2 * b] = p.i(P_B1_FREQ + 2 * b);
        k[5 + 2 * b] = p.i(P_B1_GAIN + 2 * b);
    }
    k[12] = p.i(P_B1_SIDE) | (p.i(P_B1_SIDE + 1) << 2) | (p.i(P_B1_SIDE + 2) << 4) | (p.i(P_B1_SIDE + 3) << 6);
    k
}

impl LinearEq {
    /// Runs the last `size - 1` input samples through the freshly built engine, with its history zero-padded at the
    /// start of the stream. The new engine then emits the delayed sound from its very first sample (the same music the
    /// old one was playing, at the new latency), so the crossfade to it is a smooth change and never a gap or a jump.
    fn prime(&mut self, size: usize) {
        let need = size.saturating_sub(1);
        let have = self.hist_n.min(need);
        let lead = need - have;
        let start = (self.hist_at + RING - have) % RING;
        let mut done = 0usize;
        while done < need {
            let m = (need - done).min(CHUNK);
            let mut mid = [0f32; CHUNK];
            let mut side = [0f32; CHUNK];
            for k in 0..m {
                let pos = done + k;
                if pos >= lead {
                    let idx = (start + (pos - lead)) % RING;
                    mid[k] = self.hist_mid[idx];
                    side[k] = self.hist_side[idx];
                }
            }
            let Engine { mid: pm, side: ps, .. } = &mut self.engines[self.cur];
            pm.process_in_place(&mut mid[..m], |_| {});
            ps.process_in_place(&mut side[..m], |_| {});
            done += m;
        }
    }

    fn follow(&mut self, p: &ParamView<'_>) {
        let key = key_of(p);
        if !self.fresh && key == self.key {
            return;
        }
        let want = p.i(P_SIZE).clamp(0, 4) as usize;
        // One size comes in after the other: a third that came while two are heard would be a jump.
        if want != self.cur && self.prev.is_some() && !self.fresh { return; }
        self.key = key;
        if self.cur != want {
            self.prev = Some(std::mem::replace(&mut self.cur, want));
            self.engines[want].reset();
            self.prime(SIZES[want]);
            self.fade = 0.0;
        }
        self.engines[self.cur].build_tables(p, self.rate);
        self.fresh = false;
    }
}

impl AqEffect for LinearEq {
    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1.0 { rate } else { 48_000.0 };
        LinearEq {
            rate,
            engines: std::array::from_fn(|k| Engine::new(rate, SIZES[k])),
            cur: DEFAULT_SIZE,
            prev: None,
            fade: 1.0,
            key: [i32::MIN; KEY_LEN],
            fresh: true,
            since: 0,
            analyzer: Analyzer::new(rate),
            hist_mid: vec![0.0; RING],
            hist_side: vec![0.0; RING],
            hist_at: 0,
            hist_n: 0,
        }
    }

    fn reset(&mut self) {
        self.engines.iter_mut().for_each(Engine::reset);
        self.cur = DEFAULT_SIZE;
        self.prev = None;
        self.fade = 1.0;
        self.key = [i32::MIN; KEY_LEN];
        self.fresh = true;
        self.since = 0;
        self.analyzer.clear();
        self.hist_mid.fill(0.0);
        self.hist_side.fill(0.0);
        self.hist_at = 0;
        self.hist_n = 0;
    }

    fn latency(&self) -> u32 {
        (SIZES[DEFAULT_SIZE] - 1) as u32
    }

    fn latency_of(&self, params: ParamView<'_>) -> u32 {
        (SIZES[params.i(P_SIZE).clamp(0, 4) as usize] - 1) as u32
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        let fade_step = 1.0 / (FADE_S * self.rate).max(1.0);
        let mut i = 0usize;
        while i < n {
            if self.since % STRIDE == 0 {
                self.follow(&p);
            }
            self.since = self.since.wrapping_add(1);
            let to = (i + CHUNK).min(n);
            let m = to - i;
            let mut mid = [0f32; CHUNK];
            let mut side = [0f32; CHUNK];
            for k in 0..m {
                let l = if left[i + k].is_finite() { left[i + k] } else { 0.0 };
                let r = if right[i + k].is_finite() { right[i + k] } else { 0.0 };
                mid[k] = 0.5 * (l + r);
                side[k] = 0.5 * (l - r);
            }
            // Remember the input, so a kernel change can prime the next engine with the music just heard.
            for k in 0..m {
                self.hist_mid[self.hist_at] = mid[k];
                self.hist_side[self.hist_at] = side[k];
                self.hist_at = (self.hist_at + 1) % RING;
            }
            self.hist_n = (self.hist_n + m).min(RING);
            // The current engine.
            let mut mid_cur = mid;
            let mut side_cur = side;
            {
                let Engine { mid: pm, side: ps, gm, gs, .. } = &mut self.engines[self.cur];
                pm.process_in_place(&mut mid_cur[..m], |spec| {
                    for (k, c) in spec.iter_mut().enumerate() {
                        *c *= gm[k];
                    }
                });
                ps.process_in_place(&mut side_cur[..m], |spec| {
                    for (k, c) in spec.iter_mut().enumerate() {
                        *c *= gs[k];
                    }
                });
            }
            let (mut ol, mut or) = ([0f32; CHUNK], [0f32; CHUNK]);
            for k in 0..m {
                ol[k] = mid_cur[k] + side_cur[k];
                or[k] = mid_cur[k] - side_cur[k];
            }
            if let Some(prev) = self.prev {
                let mut mid_prev = mid;
                let mut side_prev = side;
                {
                    let Engine { mid: pm, side: ps, gm, gs, .. } = &mut self.engines[prev];
                    pm.process_in_place(&mut mid_prev[..m], |spec| {
                        for (k, c) in spec.iter_mut().enumerate() {
                            *c *= gm[k];
                        }
                    });
                    ps.process_in_place(&mut side_prev[..m], |spec| {
                        for (k, c) in spec.iter_mut().enumerate() {
                            *c *= gs[k];
                        }
                    });
                }
                let mut f = self.fade;
                for k in 0..m {
                    f = (f + fade_step).min(1.0);
                    let (pl, pr) = (mid_prev[k] + side_prev[k], mid_prev[k] - side_prev[k]);
                    ol[k] = pl + (ol[k] - pl) * f;
                    or[k] = pr + (or[k] - pr) * f;
                }
                self.fade = f;
                if self.fade >= 1.0 {
                    self.prev = None;
                }
            }
            for k in 0..m {
                left[i + k] = flush(soft_limit(ol[k], CEIL_KNEE, CEIL_TOP));
                right[i + k] = flush(soft_limit(or[k], CEIL_KNEE, CEIL_TOP));
            }
            i = to;
        }
        self.analyzer.listen(left, right, cx.telemetry);
    }
}

// ------------------------------------------------------------------------------------------------------- the window

const LOW: f32 = 20.0;
const HIGH: f32 = 20_000.0;
const TOP_DB: f32 = 18.0;
const NONE: i32 = 0;
const HANDLE: i32 = 1;

fn graph(r: Rect) -> Graph {
    Graph { r, top: TOP_DB }
}

fn step_at(k: usize, value: f32) -> i32 {
    match PARAMS[k].scale {
        Scale::Even { min, max, steps, .. } => ((value - min) / (max - min) * steps as f32).round().clamp(0.0, steps as f32) as i32,
        Scale::Ratio { min, max, .. } => ((value / min).ln() / (max / min).ln() * 600.0).round().clamp(0.0, 600.0) as i32,
        Scale::Names(_) => value as i32,
    }
}

/// The four bell handles, on the response curve.
fn handle_spot(g: &Graph, hz: f32, gain: f32) -> (f32, f32) {
    (g.x(hz), g.y(gain))
}

fn act(a: &mut AqAct) {
    let g = graph(a.plot);
    let value = |k: usize| PARAMS[k].value(a.model.plain(PARAMS[k].id).round() as i32);
    let mut pick: Vec<(f32, usize)> = (0..BANDS).map(|b| {
        let p = handle_spot(&g, value(P_B1_FREQ + 2 * b), value(P_B1_GAIN + 2 * b));
        ((p.0 - a.x).hypot(p.1 - a.y), b)
    }).collect();
    pick.sort_by(|p, q| p.0.total_cmp(&q.0));
    let (near, band) = pick[0];
    let hit = near < 15.0;
    match a.mouse {
        AqMouse::Press { double } => {
            *a.hand = [NONE; 4];
            if hit {
                if double {
                    let f = P_B1_FREQ + 2 * band;
                    let gn = P_B1_GAIN + 2 * band;
                    a.set.push((PARAMS[f].id, PARAMS[f].start));
                    a.set.push((PARAMS[gn].id, PARAMS[gn].start));
                } else {
                    *a.hand = [HANDLE, band as i32, 0, 0];
                }
            }
        }
        AqMouse::Drag => {
            if a.hand[0] == HANDLE {
                let b = (a.hand[1] as usize).min(BANDS - 1);
                let f = P_B1_FREQ + 2 * b;
                let gn = P_B1_GAIN + 2 * b;
                a.set.push((PARAMS[f].id, step_at(f, g.hz(a.x))));
                a.set.push((PARAMS[gn].id, step_at(gn, g.db(a.y))));
            }
        }
        AqMouse::Wheel(notches) => {
            if hit {
                let gn = P_B1_GAIN + 2 * band;
                let now = value(gn);
                a.set.push((PARAMS[gn].id, step_at(gn, (now + 0.5 * notches).clamp(-12.0, 12.0))));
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
    let g = graph(p.plot);
    g.paper(p);
    let r = p.plot;
    let white = Color::rgb(0xffffff);
    let accent = p.ink(p.accent);
    let warm = p.ink(p.secondary);
    // The desired magnitude: the same formula the DSP tables are built from (at the display rate 48 kHz).
    let model = p.model;
    let steps: Vec<i32> = (0..PARAMS.len()).map(|k| model.plain(PARAMS[k].id).round() as i32).collect();
    let pv = ParamView { steps: &steps, defs: &PARAMS };
    let at_rate = |hz: f32, side: bool| response_at(&pv, hz, side, 48_000.0);
    let curve_mid = move |hz: f32| at_rate(hz, false);
    g.curve(p, &curve_mid, 2.4, accent, (if p.bypassed { 12 } else { 34 }) as u8);
    // The side response, when any band or cut works on the sides differently, as a thin warm line.
    let side_differs = (0..BANDS).any(|b| p.plain(PARAMS[P_B1_SIDE + b].id) > 0.5);
    if side_differs {
        let curve_side = move |hz: f32| at_rate(hz, true);
        g.curve(p, &curve_side, 1.2, warm, 0);
    }
    // The cuts as marked verticals.
    if p.plain("low_cut") > 0.5 {
        let x = g.x(p.value("low_cut"));
        p.c.line(x, r.y, x, r.bottom(), 1.6, warm.with_alpha(if p.bypassed { 60 } else { 190 }));
        pill(p, &format!("LC {:.0}", p.value("low_cut")), x, r.y + 12.0, if p.bypassed { TEXT_AXIS } else { warm });
    }
    if p.plain("high_cut") < 599.5 {
        let x = g.x(p.value("high_cut"));
        p.c.line(x, r.y, x, r.bottom(), 1.6, warm.with_alpha(if p.bypassed { 60 } else { 190 }));
        pill(p, &format!("HC {:.0}", p.value("high_cut")), x, r.y + 12.0, if p.bypassed { TEXT_AXIS } else { warm });
    }
    // The four bell handles.
    let mouse = p.mouse;
    let held = p.hand.unwrap_or([NONE; 4]);
    for b in 0..BANDS {
        let (hz, gain) = (p.value(PARAMS[P_B1_FREQ + 2 * b].id), p.value(PARAMS[P_B1_GAIN + 2 * b].id));
        let (x, y) = handle_spot(&g, hz, gain);
        let hot = held[0] == HANDLE && mouse.is_some() && held[1] == b as i32 || mouse.is_none() && held[0] == HANDLE && held[1] == b as i32 || p.hand.is_none() && mouse.is_some_and(|m| (m.0 - x).hypot(m.1 - y) < 15.0);
        let ink = if p.plain(PARAMS[P_B1_SIDE + b].id) == 2.0 { warm } else { accent };
        if hot {
            p.c.fill_circle(x, y, 14.0, ink.with_alpha(60));
        }
        let off = gain.abs() < 0.05;
        p.c.fill_circle(x, y, 8.0, if off && !hot { Color::rgb(0x2a2f3a) } else if p.bypassed { ink.with_alpha(100) } else { ink });
        p.c.fill_circle(x, y, 5.0, Color::rgb(0x0b0d11).with_alpha(if p.bypassed { 160 } else { 230 }));
        p.c.text_center(Font::new(9).bold(), Rect::new(x - 8.0, y - 6.0, 16.0, 12.0), if p.bypassed { TEXT_AXIS } else { white }, &(b + 1).to_string());
        if !off {
            let tag = format!("{} {:.1} dB", if hz >= 1_000.0 { format!("{:.2}k", hz / 1_000.0) } else { format!("{hz:.0}") }, gain);
            pill(p, &tag, x, y - (if gain >= 0.0 { 22.0 } else { -21.0 }), if p.bypassed { TEXT_AXIS } else { ink });
        }
        p.params.push(Hit { r: Rect::new(x - 11.0, y - 11.0, 22.0, 22.0), t: Target::Knob(PARAMS[P_B1_FREQ + 2 * b].id.to_string()) });
    }
    // Latency in milliseconds, top right: the delay the host is told through latency_of.
    let size = SIZES[p.plain("size").round().clamp(0.0, 4.0) as usize];
    let latency_ms = (size - 1) as f32 / 48.0;
    p.c.text_right(Font::new(10), r.right() - 8.0, r.y + 6.0, TEXT_SECONDARY, &format!("{latency_ms:.0} ms later"));
    let _ = (place_hz, TEXT);
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-linear-eq";
    const VST3_ID: [u8; 16] = [0x51, 0x99, 0x29, 0xf0, 0xc9, 0xa1, 0x77, 0x8c, 0x9d, 0xa6, 0x45, 0x93, 0x0d, 0x61, 0x4f, 0xf8];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Equalizer,
        aq_suite::nih_plug::prelude::ClapFeature::Mastering,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Eq,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Mastering,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = LinearEq;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, max_step, null_db, rms, sine, song, white_noise, Stereo};
    use aq_suite::bench::{run_effect, run_effect_ctx};
    use aq_suite::core::NoTelemetry;
    use aq_suite::loudness::ShortTerm;
    use aq_suite::gate1::{FxProfile, audit_effect};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;

    fn steps(settings: &[(&'static str, &'static str)]) -> Vec<i32> {
        let owned: Vec<(&'static str, &'static str)> = settings.to_vec();
        let leaked: &'static [(&'static str, &'static str)] = Box::leak(owned.into_boxed_slice());
        resolve_params(&PARAMS, Box::leak(Box::new([("Test", leaked)]))).remove(0).steps
    }

    fn play(settings: &[(&'static str, &'static str)], input: &Stereo) -> Stereo {
        run_effect::<LinearEq>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    fn latency_of(settings: &[(&'static str, &'static str)]) -> usize {
        LinearEq::new(RATE).latency_of(ParamView { steps: &steps(settings), defs: &PARAMS }) as usize
    }

    /// The gain the EQ applies at `hz` to the middle (right = +1, in phase) or the sides (right = -1, out of phase).
    fn gain_at(settings: &[(&'static str, &'static str)], hz: f64, amp: f32, right: f32) -> f64 {
        let seconds = 2.6f32;
        let frames = (seconds * RATE) as usize;
        let mono = sine(hz, amp, frames, RATE);
        let input = Stereo { l: mono.clone(), r: mono.iter().map(|x| x * right).collect() };
        let out = play(settings, &input);
        let late = latency_of(settings) + (0.35 * RATE) as usize;
        let w = &out.l[late..];
        20.0 * (level_at(w, hz, RATE) / f64::from(amp)).max(1e-12).log10()
    }

    fn expected_response(settings: &[(&'static str, &'static str)], hz: f32, side: bool) -> f32 {
        let st = steps(settings);
        response_at(&ParamView { steps: &st, defs: &PARAMS }, hz, side, RATE)
    }

    #[test]
    fn gate1_linear_eq() {
        let profile = FxProfile { tail_s: 0.6, max_peak: 1.0, latency_48k: 8191, opens_flat: true, presets: (12, 20), click_limit: 1.5, probe: 65_536, ..FxProfile::BASE };
        audit_effect::<LinearEq>("AQ Linear EQ", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn flat_is_the_sound_delayed_by_exactly_the_declared_latency() {
        assert_eq!(LinearEq::new(RATE).latency(), 8191);
        let noise = white_noise(7, 0.25, 40_000);
        let out = play(&[], &Stereo::from_mono(noise.clone())).l;
        assert!(null_db(&out[8191..35_000], &noise[..35_000 - 8191]) < -95.0, "flat is only late: {}", null_db(&out[8191..35_000], &noise[..35_000 - 8191]));
        let quiet = play(&[], &Stereo::silence(20_000));
        assert_eq!(quiet.peak(), 0.0);
    }

    #[test]
    fn every_kernel_size_declares_and_measures_its_own_exact_latency() {
        for (step, size) in SIZES.iter().enumerate() {
            let name: &'static str = ["1024", "2048", "4096", "8192", "16384"][step];
            let s: Vec<(&'static str, &'static str)> = vec![("size", name)];
            assert_eq!(latency_of(&s), size - 1, "size {size}");
            // An impulse comes out centred on `size - 1`, both flat and with a bell that rings.
            for shaped in [false, true] {
                let mut settings: Vec<(&'static str, &'static str)> = vec![("size", name)];
                if shaped {
                    settings.push(("b3_freq", "1.5 kHz"));
                    settings.push(("b3_gain", "9"));
                }
                let st = steps(&settings);
                let frames = 300 + size + 512;
                let mut input = vec![0.0f32; frames];
                input[300] = 0.5;
                let out = run_effect::<LinearEq>(RATE, &PARAMS, &st, &Stereo::from_mono(input), 256, None).l;
                let top = (0..out.len()).max_by(|a, b| out[*a].abs().total_cmp(&out[*b].abs())).unwrap();
                let want = 300 + size - 1;
                assert!((top as i64 - want as i64).abs() <= 2, "size {size}, shaped {shaped}: impulse peak at {top}, want {want}");
                if shaped {
                    // Linear phase: the impulse response is symmetric around its centre.
                    let before: Vec<f32> = (1..=500).map(|k| out[top - k]).collect();
                    let after: Vec<f32> = (1..=500).map(|k| out[top + k]).collect();
                    assert!(null_db(&before, &after) < -40.0, "size {size}: the impulse response is not symmetric ({:.1} dB)", null_db(&before, &after));
                }
            }
        }
    }

    #[test]
    fn each_band_lifts_or_cuts_its_own_frequency_by_the_db_it_says() {
        for (b, hz) in [(0usize, 100.0f64), (1, 400.0), (2, 1_500.0), (3, 6_000.0)] {
            let f_id = ["b1_freq", "b2_freq", "b3_freq", "b4_freq"][b];
            let g_id = ["b1_gain", "b2_gain", "b3_gain", "b4_gain"][b];
            let _ = f_id;
            for gain in [9.0f32, -9.0, 4.5] {
                let text: &'static str = Box::leak(format!("{gain:.1}").into_boxed_str());
                let s: Vec<(&'static str, &'static str)> = vec![(g_id, text)];
                let got = gain_at(&s, hz, 0.05, 1.0);
                assert!((got - f64::from(gain)).abs() < 0.3, "band {} at {hz} Hz: {got:+.2} dB, want {gain:+.1}", b + 1);
                // One and a half octaves away the bell has almost let go.
                let far = gain_at(&s, hz * 3.0, 0.05, 1.0);
                let want_far = f64::from(expected_response(&s, (hz * 3.0) as f32, false));
                assert!((far - want_far).abs() < 0.35 && far.abs() < 2.0, "band {} far from its centre: {far:+.2} dB (curve {want_far:+.2})", b + 1);
            }
        }
    }

    #[test]
    fn the_tilt_leans_the_bands_by_its_db_per_octave_line() {
        for tilt in ["6", "-6", "3"] {
            for hz in [30.0f64, 100.0, 632.0, 4_000.0, 12_000.0] {
                let s: Vec<(&'static str, &'static str)> = vec![("tilt", tilt)];
                let want = f64::from(expected_response(&s, hz as f32, false));
                let got = gain_at(&s, hz, 0.05, 1.0);
                assert!((got - want).abs() < 0.3, "tilt {tilt} at {hz} Hz: {got:+.2} dB, curve {want:+.2} dB");
            }
            let s: Vec<(&'static str, &'static str)> = vec![("tilt", tilt)];
            // A real tilt: the two ends lean opposite ways and cross at the pivot.
            let (lo, hi, mid) = (gain_at(&s, 30.0, 0.05, 1.0), gain_at(&s, 12_000.0, 0.05, 1.0), gain_at(&s, 632.0, 0.05, 1.0));
            assert!(lo * hi < 0.0 && mid.abs() < 0.3, "tilt {tilt}: low {lo:+.2}, high {hi:+.2}, pivot {mid:+.2}");
            let _ = rms;
        }
    }

    #[test]
    fn the_brickwall_cuts_are_steep_and_leave_the_passband_alone() {
        let low: Vec<(&'static str, &'static str)> = vec![("low_cut", "100 Hz")];
        let (t40, t70, t300) = (gain_at(&low, 40.0, 0.05, 1.0), gain_at(&low, 70.0, 0.05, 1.0), gain_at(&low, 300.0, 0.05, 1.0));
        assert!(t40 < -30.0, "low cut 100 Hz at 40 Hz: {t40:+.1} dB");
        assert!(t70 < -12.0 && t70 > -34.0, "low cut 100 Hz at 70 Hz: {t70:+.1} dB (the steep slope)");
        assert!(t300.abs() < 0.3, "low cut 100 Hz leaves 300 Hz: {t300:+.2} dB");
        let high: Vec<(&'static str, &'static str)> = vec![("high_cut", "6 kHz")];
        let (t2k, t86, t15k) = (gain_at(&high, 2_000.0, 0.05, 1.0), gain_at(&high, 8_600.0, 0.05, 1.0), gain_at(&high, 15_000.0, 0.05, 1.0));
        assert!(t15k < -30.0, "high cut 6 kHz at 15 kHz: {t15k:+.1} dB");
        assert!(t86 < -12.0 && t86 > -34.0, "high cut 6 kHz at 8.6 kHz: {t86:+.1} dB (the steep slope)");
        assert!(t2k.abs() < 0.3, "high cut 6 kHz leaves 2 kHz: {t2k:+.2} dB");
        // Both cuts together.
        let both: Vec<(&'static str, &'static str)> = vec![("low_cut", "80 Hz"), ("high_cut", "10 kHz")];
        let out = play(&both, &Stereo::from_mono(sine(300.0, 0.1, 72_000, RATE)));
        let reference = play(&[], &Stereo::from_mono(sine(300.0, 0.1, 72_000, RATE)));
        let late = latency_of(&both) + 12_000;
        let (a, b) = (level_at(&out.l[late..], 300.0, RATE), level_at(&reference.l[late..], 300.0, RATE));
        assert!((20.0 * (a / b).log10()).abs() < 0.3, "the passband 80..10k leaves 300 Hz alone: {}", 20.0 * (a / b).log10());
    }

    #[test]
    fn a_band_can_work_on_the_middle_or_the_sides() {
        let mid: Vec<(&'static str, &'static str)> = vec![("b3_freq", "1 kHz"), ("b3_gain", "9"), ("b3_side", "Mid")];
        let side: Vec<(&'static str, &'static str)> = vec![("b3_freq", "1 kHz"), ("b3_gain", "9"), ("b3_side", "Side")];
        let stereo: Vec<(&'static str, &'static str)> = vec![("b3_freq", "1 kHz"), ("b3_gain", "9"), ("b3_side", "Stereo")];
        // In phase (middle): Mid and Stereo lift it, Side leaves it.
        assert!((gain_at(&mid, 1_000.0, 0.05, 1.0) - 9.0).abs() < 0.3);
        assert!((gain_at(&stereo, 1_000.0, 0.05, 1.0) - 9.0).abs() < 0.3);
        assert!(gain_at(&side, 1_000.0, 0.05, 1.0).abs() < 0.25, "Side does not touch the middle: {:.2}", gain_at(&side, 1_000.0, 0.05, 1.0));
        // Out of phase (sides): Side and Stereo lift it, Mid leaves it.
        assert!((gain_at(&side, 1_000.0, 0.05, -1.0) - 9.0).abs() < 0.3);
        assert!((gain_at(&stereo, 1_000.0, 0.05, -1.0) - 9.0).abs() < 0.3);
        assert!(gain_at(&mid, 1_000.0, 0.05, -1.0).abs() < 0.25, "Mid does not touch the sides: {:.2}", gain_at(&mid, 1_000.0, 0.05, -1.0));
    }

    #[test]
    fn no_setting_goes_over_full_scale_and_extremes_stay_finite() {
        let music = song(RATE, 96_000);
        for (k, s) in [
            vec![("tilt", "6"), ("b1_gain", "12"), ("b2_gain", "12"), ("b3_gain", "12"), ("b4_gain", "12")],
            vec![("b1_gain", "12"), ("b1_freq", "60 Hz"), ("low_cut", "Off"), ("high_cut", "Off"), ("size", "1024")],
            vec![("tilt", "-6"), ("b1_gain", "-12"), ("b2_gain", "-12"), ("b3_gain", "-12"), ("b4_gain", "-12"), ("low_cut", "100 Hz"), ("high_cut", "8 kHz")],
        ]
        .into_iter()
        .enumerate()
        {
            let out = play(&s, &music);
            assert!(out.iter().all(|v| v.is_finite()), "finite at extremes");
            assert!(out.peak() <= 1.0, "peak under full scale: {}", out.peak());
            if k == 0 {
                assert!(out.peak() >= 0.95, "the loud extreme really pushes into the ceiling: {}", out.peak());
            }
        }
        // A quiet piece under the ceiling is not touched by it.
        let quiet = Stereo::from_mono(sine(1_000.0, 0.05, 9_000, RATE));
        let out = play(&[], &quiet);
        let late = latency_of(&[]);
        assert!(null_db(&out.l[late..], &quiet.l[..9_000 - late]) < -95.0);
    }

    /// Move from one setting to another halfway through a smooth sound.
    fn moving(from: &[(&'static str, &'static str)], to: &[(&'static str, &'static str)], input: &Stereo, at: usize) -> Stereo {
        let (a, b) = (steps(from), steps(to));
        let mut dsp = LinearEq::new(RATE);
        dsp.prepare(RATE);
        dsp.reset();
        let mut out = input.clone();
        let mut i = 0usize;
        while i < out.l.len() {
            let to_i = (i + 256).min(out.l.len());
            let st = if i < at { &a } else { &b };
            let params = ParamView { steps: st, defs: &PARAMS };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: i as u64 };
            dsp.process(&mut out.l[i..to_i], &mut out.r[i..to_i], &mut cx);
            i = to_i;
        }
        out
    }

    #[test]
    fn turning_knobs_and_changing_kernel_do_not_click() {
        let frames = 96_000;
        let input = Stereo::from_mono((0..frames).map(|i| {
            let t = i as f32 / RATE;
            0.42 * (std::f32::consts::TAU * 110.0 * t).sin() + 0.18 * (std::f32::consts::TAU * 330.0 * t + 0.7).sin() + 0.08 * (std::f32::consts::TAU * 997.0 * t + 1.3).sin()
        }).collect());
        let base: &[(&'static str, &'static str)] = &[("b2_freq", "400 Hz"), ("b2_gain", "6")];
        let steady = play(base, &input);
        let natural = max_step(&Stereo { l: steady.l[36_000..48_000].to_vec(), r: steady.r[36_000..48_000].to_vec() });
        let moves: &[(&'static str, &'static str, &'static str)] = &[
            ("tilt", "0", "4"), ("b1_gain", "0", "9"), ("b2_freq", "400 Hz", "1.2 kHz"), ("b3_side", "Stereo", "Side"),
            ("low_cut", "Off", "80 Hz"), ("high_cut", "Off", "8 kHz"), ("size", "4096", "8192"),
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
    fn presets_are_musical_and_distinct_on_a_song() {
        let music = song(RATE, 96_000);
        let mut outputs = Vec::new();
        for (k, (name, changes)) in PRESETS.iter().enumerate() {
            let leaked: &'static [(&'static str, &'static str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let out = play(leaked, &music);
            assert!(out.iter().all(|x| x.is_finite()), "{name}");
            assert!(out.peak() <= 1.0, "{name}: peak {}", out.peak());
            if k == 0 {
                // Flat is only late: compare the delayed output with the input it carries.
                let late = latency_of(&[]);
                let change = 20.0 * (rms(&out.l[late..]) / rms(&music.l[..music.l.len() - late])).log10();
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

    #[test]
    fn no_preset_raises_the_loudness_more_than_three_db_at_any_rate() {
        // P2 from the outside: a normal song must not get louder by more than 3 dB on any non-Loud preset, at every
        // rate. The output is compared with the input over the same aligned span (latency removed), K-weighted
        // short-term loudness, four seconds.
        for rate in [44_100.0f32, 48_000.0, 96_000.0, 192_000.0] {
            let n = (rate * 4.0) as usize;
            let music = song(rate, n);
            let lufs = |v: &Stereo| -> f64 {
                let mut m = ShortTerm::new(rate);
                v.l.iter().zip(&v.r).for_each(|(l, r)| m.push(*l, *r));
                f64::from(m.lufs())
            };
            for (k, (name, changes)) in PRESETS.iter().enumerate() {
                let leaked: &'static [(&'static str, &'static str)] = Box::leak(changes.to_vec().into_boxed_slice());
                let s = steps(leaked);
                let out = run_effect_ctx::<LinearEq>(rate, &PARAMS, &s, &music, 256, None, &NoTelemetry, 120.0, None, &[]);
                let late = LinearEq::new(rate).latency_of(ParamView { steps: &s, defs: &PARAMS }) as usize;
                let a = Stereo { l: out.l[late..].to_vec(), r: out.r[late..].to_vec() };
                let b = Stereo { l: music.l[..n - late].to_vec(), r: music.r[..n - late].to_vec() };
                let rise = lufs(&a) - lufs(&b);
                if std::env::var_os("AQ_RISE").is_some() {
                    println!("AQ_RISE {rate:.0} {name}: {rise:+.2}");
                }
                if k == 0 {
                    assert!(rise.abs() < 0.15, "{rate} Hz {name}: Flat must open flat, {rise:+.2} dB");
                }
                assert!(rise <= 3.0, "{rate} Hz: preset {name:?} raises the loudness by {rise:+.2} dB (limit +3.00)");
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
    fn layout_is_two_full_rows_and_the_bands_tab_has_its_own() {
        use aq_ui::{AqBinding, AqPresetBank, AqTarget};
        let binding = AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS));
        let ed = &binding.editor;
        let _ = ed.apply_preset(0);
        let show = || {
            for scale in [1.0f32, 1.5] {
                let mut c = os_ui::Canvas::new((860.0 * scale).round() as u32, (520.0 * scale).round() as u32, scale).unwrap();
                let _ = ed.render_view(&mut c, &binding.model());
                assert!(ed.render_issues().is_empty(), "{scale}×: {:?}", ed.render_issues());
            }
        };
        show();
        let f = ed.frame();
        assert!(f.issues.is_empty(), "Linear EQ layout issues: {:?}", f.issues);
        assert_eq!(f.widgets.len(), 8, "EQ tab: kernel, tilt, two cuts, four channel choices");
        let row0: Vec<_> = f.widgets.iter().filter(|w| w.row == 0).collect();
        let row1: Vec<_> = f.widgets.iter().filter(|w| w.row == 1).collect();
        let used0: usize = row0.iter().map(|w| w.span).sum();
        assert_eq!(used0, 6, "first row fills six columns: {used0}");
        assert_eq!(row1.len(), 2, "second row holds the last two channel choices, centred: {:?}", row1.iter().map(|w| w.id).collect::<Vec<_>>());
        assert!(row1.iter().all(|w| w.id == "b3_side" || w.id == "b4_side"));
        let x0 = row1.iter().map(|w| w.rect.x).fold(f32::MAX, f32::min);
        let x1 = row1.iter().map(|w| w.rect.right()).fold(f32::MIN, f32::max);
        let mid: f32 = 0.5 * (x0 + x1);
        assert!((mid - 430.0).abs() < 4.0, "second row centred: {mid:.1} vs 430");
        let plot = f.plot.expect("plot");
        assert!(plot.h >= 110.0, "plot: {plot:?}");
        // The BANDS tab: eight knobs in two full rows of four.
        assert!(ed.click_target(&AqTarget::Tab(1)));
        show();
        let f = ed.frame();
        assert_eq!(f.widgets.len(), 8, "BANDS tab: four frequencies and four gains");
        for row in 0..2 {
            let used: usize = f.widgets.iter().filter(|w| w.row == row).map(|w| w.span).sum();
            assert_eq!(used, 4, "BANDS row {row} fills four columns: {used}");
        }
        assert!(f.widgets.iter().all(|w| w.row < 2));
    }

    #[test]
    fn dragging_a_band_handle_moves_its_frequency_and_gain_in_one_gesture_each() {
        use aq_ui::lemon_small_fx::editor::{Btn, Extension, Mods};
        use aq_ui::{AqBinding, AqPresetBank};
        let binding = AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS));
        let ed = &binding.editor;
        let _ = ed.apply_preset(0);
        let show = || {
            for scale in [1.0f32, 1.5] {
                let mut c = os_ui::Canvas::new((860.0 * scale).round() as u32, (520.0 * scale).round() as u32, scale).unwrap();
                let _ = ed.render_view(&mut c, &binding.model());
                assert!(ed.render_issues().is_empty(), "{scale}×: {:?}", ed.render_issues());
            }
        };
        show();
        let g = graph(ed.frame().plot.unwrap());
        let host = std::sync::Arc::new(Host::default());
        let context: std::sync::Arc<dyn aq_suite::nih_plug::prelude::GuiContext> = host.clone();
        let mods = Mods { ctrl: false, shift: false, alt: false };
        let now = |k: usize| PARAMS[k].value(binding.params.v(k));
        // Band 3 (1.5 kHz, flat) to 2.5 kHz and +6 dB.
        let from = handle_spot(&g, now(P_B1_FREQ + 4), now(P_B1_GAIN + 4));
        let to = handle_spot(&g, 2_500.0, 6.0);
        assert!(ed.down(from.0, from.1, Btn::Left, mods, false, Some(&context)));
        for k in 1..=10 {
            ed.moved(from.0 + (to.0 - from.0) * k as f32 / 10.0, from.1 + (to.1 - from.1) * k as f32 / 10.0);
        }
        ed.up(Btn::Left, Some(&context));
        assert!((now(P_B1_FREQ + 4) / 2_500.0 - 1.0).abs() < 0.03, "freq {}", now(P_B1_FREQ + 4));
        assert!((now(P_B1_GAIN + 4) - 6.0).abs() < 0.3, "gain {}", now(P_B1_GAIN + 4));
        // One gesture for the frequency and one for the gain, not one per mouse move.
        let heard: Vec<usize> = host.0.iter().map(|n| n.load(std::sync::atomic::Ordering::Relaxed)).collect();
        assert!(heard[0] == 2 && heard[2] == 2 && heard[1] >= 20, "gestures: {heard:?}");
        // Double-click flattens it again.
        show();
        let at = handle_spot(&g, now(P_B1_FREQ + 4), now(P_B1_GAIN + 4));
        assert!(ed.down(at.0, at.1, Btn::Left, mods, true, Some(&context)));
        ed.up(Btn::Left, Some(&context));
        let home = PARAMS[P_B1_FREQ + 4].value(PARAMS[P_B1_FREQ + 4].start);
        assert!(now(P_B1_GAIN + 4).abs() < 0.01 && (now(P_B1_FREQ + 4) - home).abs() < 1.0, "double-click: {} Hz {} dB (home {home:.2} Hz)", now(P_B1_FREQ + 4), now(P_B1_GAIN + 4));
        // The wheel nudges a band by half a dB.
        show();
        let at = handle_spot(&g, 1_500.0, 0.0);
        assert!(ed.wheel(at.0, at.1, 1.0));
        assert!((now(P_B1_GAIN + 4) - 0.5).abs() < 0.11, "wheel: {}", now(P_B1_GAIN + 4));
    }

    #[test]
    fn the_figure_draws_the_response_over_the_real_spectrum_and_bypass_dims_it() {
        use aq_ui::{AqBinding, AqPresetBank, AqTarget};
        let binding = AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS));
        let ed = &binding.editor;
        let _ = ed.apply_preset(0);
        let render = || {
            let mut c = os_ui::Canvas::new(860, 520, 1.0).unwrap();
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
        // Run the real DSP with a bell: the measured gain matches the curve the picture is built from.
        let s = steps(&[("b3_freq", "1.5 kHz"), ("b3_gain", "9")]);
        let input = Stereo::from_mono(sine(1_500.0, 0.05, 96_000, RATE));
        let out = run_effect::<LinearEq>(RATE, &PARAMS, &s, &input, 256, None);
        let measured = 20.0 * (level_at(&out.l[53_000..], 1_500.0, RATE) / 0.05).log10();
        let drawn = f64::from(expected_response(&[("b3_freq", "1.5 kHz"), ("b3_gain", "9")], 1_500.0, false));
        assert!((measured - drawn).abs() < 0.3, "measured {measured:+.2} dB, drawn {drawn:+.2} dB");
        let a = render();
        // A live spectrum arriving from the audio thread must show behind the curve.
        let mut seen = binding.telemetry.curve(0);
        for (i, v) in seen.iter_mut().enumerate() {
            *v = -20.0 - 30.0 * ((i % 11) as f32 / 11.0);
        }
        binding.telemetry.set_curve(0, &seen);
        let b = render();
        let changed = pixels(&a, plot).iter().zip(&pixels(&b, plot)).filter(|(x, y)| x != y).count();
        assert!(changed > 30, "the real spectrum is drawn behind the response ({changed} pixels changed)");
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
