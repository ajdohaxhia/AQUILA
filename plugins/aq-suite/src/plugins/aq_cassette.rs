// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Cassette: the sound of a compact cassette heard on a small portable: three tape formulations with their own
//! frequency response, a warble and an azimuth drift that can follow the song, dropouts that happen only while the
//! music plays, saturation from the record level, an optional hiss and an output trim.
//!
//! Model. Each formulation is a pair of shelves that stand for the oxide's remanence and the narrow track:
//!  - Type I: high shelf at 6 kHz, -6.0 dB; low shelf at 80 Hz, +2.0 dB.
//!  - Type II: high shelf at 7.5 kHz, -2.5 dB; low shelf at 70 Hz, +1.0 dB.
//!  - Type IV: flat, high shelf at 10 kHz, 0.0 dB; low shelf at 60 Hz, 0.0 dB.
//! Changing Type glides the corner frequencies and gains between the two neighbours (< 1.5 ms per step, 15 ms
//! constant), so a preset change does not click. Drive is `y = tanh(g x) / g` with `g` from 0 dB at Drive 0 to 15 dB
//! at Drive 100: odd harmonics rise and peaks round, while the output never exceeds its input; it runs at four times
//! the rate of the song, so that those harmonics do not fold back into the highs. The warble is a
//! windowed-sinc delay line (16 points, Blackman-Harris; Smith and Gossett 1984) whose reading position swings by up
//! to 1.2 ms at 1.1 Hz in Free. With Sync the swing is the position in the song: one cycle is four, two, one, two
//! thirds, half or a quarter of a beat, so the same place always gives the same warble and it advances with the bar.
//! Azimuth drift is a periodic loss of the highs caused by the head and the tape being slightly out of square: a
//! high shelf at 6 kHz whose gain swings from 0 to -6 dB with the same song-locked phase (the right channel a little
//! behind the left, so the image breathes). Dropouts are short random losses of level, 12 to 45 ms deep by up to
//! 10 dB, with smooth 3 ms edges; they are triggered only while the input follower is above its gate, so silence
//! never produces one. Hiss is deterministic white noise at -55 dBFS RMS multiplied by the same input follower: it
//! is off when the effect opens and is exact silence before the first sound and after the last one.
//!
//! Sources: J. D. Smith and M. Gossett, "A flexible sampling-rate conversion method", ICASSP 1984; R. Bristow-
//! Johnson, "Cookbook formulae for audio EQ biquad filter coefficients", 1994; J. G. McKnight, "Tape transport wow
//! and flutter", JAES, on time-base error; U. Zölzer (ed.), "DAFX: Digital Audio Effects", 2nd ed., Wiley, 2011;
//! IEC 60094-1 on compact cassette tapes and their reproducing characteristics.
//!
//! The picture is the cassette, whose hubs turn with the warble that is heard, and beside it what its tape does to the
//! tone. The handle on the highs goes from one kind of tape to the next.

use aq_dsp::color::{OversampleFactor, Oversampler};
use aq_dsp::filter::{BiquadCoeffs, BiquadKind, TptBiquad};
use aq_dsp::math::{flush, sanitize, soft_limit, Rng};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx, readout};
use aq_suite::graph::{Analyzer, Graph};
use aq_suite::machine;
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::presets::PresetTable;
use aq_suite::tape::Tape;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::control::{decibels, names, percent, switch};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Rect};

const P_TYPE: usize = 1;
const P_DRIVE: usize = 2;
const P_WARBLE: usize = 3;
const P_AZIMUTH: usize = 4;
const P_DROPOUT: usize = 5;
const P_SYNC: usize = 6;
const P_HISS: usize = 7;
const P_OUTPUT: usize = 8;

pub const PARAMS: [Param; 9] = [
    power("bypass"),
    names("type", "Type", &["Type I", "Type II", "Type IV"], 1),
    percent("drive", "Drive", 0, 100, 30),
    percent("warble", "Warble", 0, 100, 25),
    percent("azimuth", "Azimuth", 0, 100, 20),
    percent("dropout", "Dropout", 0, 100, 0),
    names("sync", "Sync", &["Free", "1/1", "1/2", "1/4", "1/4T", "1/8", "1/16"], 0),
    switch("hiss", "Hiss", false),
    decibels("output", "Output", -12, 6, 0),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("TAPE")
    .with_columns(7)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Cassette",
    short: "Cassette",
    about: "Compact cassette degradation with Type I/II/IV curves, dropouts, azimuth drift, warble and tape hiss",
    category: "Color",
    family: Color,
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
    ("Session Type II", &[("type", "Type II"), ("drive", "15"), ("warble", "20"), ("azimuth", "10"), ("output", "1")]),
    ("Type I Warmth", &[("type", "Type I"), ("drive", "30"), ("warble", "25"), ("azimuth", "15"), ("output", "1")]),
    ("Metal Clarity", &[("type", "Type IV"), ("drive", "15"), ("warble", "10"), ("azimuth", "5")]),
    ("Driven Type I", &[("type", "Type I"), ("drive", "70"), ("warble", "30"), ("azimuth", "20"), ("output", "0")]),
    ("Type II Hiss", &[("drive", "55"), ("warble", "35"), ("azimuth", "40"), ("dropout", "15"), ("hiss", "On"), ("output", "-1")]),
    ("Worn Tape", &[("type", "Type I"), ("drive", "40"), ("warble", "55"), ("azimuth", "45"), ("dropout", "35"), ("output", "-1")]),
    ("Dusty Dropouts", &[("drive", "35"), ("warble", "30"), ("azimuth", "25"), ("dropout", "80")]),
    ("Quarter Warble", &[("drive", "30"), ("warble", "60"), ("sync", "1/4"), ("azimuth", "20")]),
    ("Half-Speed Drift", &[("type", "Type I"), ("drive", "25"), ("warble", "45"), ("sync", "1/2"), ("azimuth", "30")]),
    ("Triplet Wobble", &[("drive", "35"), ("warble", "50"), ("sync", "1/4T"), ("azimuth", "20"), ("dropout", "10")]),
    ("Fast Warble", &[("type", "Type IV"), ("drive", "25"), ("warble", "70"), ("sync", "1/8"), ("azimuth", "10")]),
    ("Sixteenth Flutter", &[("drive", "30"), ("warble", "80"), ("sync", "1/16"), ("azimuth", "15")]),
    ("Metal Saturation", &[("type", "Type IV"), ("drive", "80"), ("warble", "20"), ("azimuth", "10"), ("output", "0.5")]),
    ("Old Portable", &[("type", "Type I"), ("drive", "55"), ("warble", "40"), ("azimuth", "50"), ("dropout", "55"), ("hiss", "On"), ("output", "-1")]),
    ("Clean Type IV", &[("type", "Type IV"), ("drive", "5"), ("warble", "5"), ("azimuth", "0")]),
    ("Radio Cassette", &[("type", "Type I"), ("drive", "45"), ("warble", "20"), ("azimuth", "20"), ("dropout", "15")]),
];

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;
const CYCLE: [f64; 7] = [0.0, 4.0, 2.0, 1.0, 2.0 / 3.0, 0.5, 0.25];
const WARBLE_FREE_HZ: f32 = 1.1;
/// What the faster saturator takes, in samples: 0.42 ms at 48 kHz.
const LATE: usize = 20;
const BASE_MS: f64 = 2.5;
const WARBLE_MAX_MS: f32 = 1.2;
const TYPE_HF_HZ: [f32; 3] = [6_000.0, 7_500.0, 10_000.0];
const TYPE_HF_DB: [f32; 3] = [-6.0, -2.5, 0.0];
const TYPE_LF_HZ: [f32; 3] = [80.0, 70.0, 60.0];
const TYPE_LF_DB: [f32; 3] = [2.0, 1.0, 0.0];
const SHELF_Q: f32 = std::f32::consts::FRAC_1_SQRT_2;
/// Azimuth drift: a 6 kHz shelf swinging from 0 to -6 dB with the song's phase.
const AZ_HZ: f32 = 6_000.0;
const AZ_DB: f32 = -6.0;
const AZ_R_LEAD: f32 = 0.35;
/// Drive: 15 dB into the saturator at Drive 100.
const DRIVE_DB: f32 = 15.0;
/// Dropouts: depth up to 10 dB, length 12..45 ms, up to 4 a second at Dropout 100.
const DROP_DB: f32 = 10.0;
const DROP_MIN_MS: f32 = 12.0;
const DROP_MAX_MS: f32 = 45.0;
const DROP_ATTACK_MS: f32 = 3.0;
const DROP_RELEASE_MS: f32 = 8.0;
/// Hiss.
const HISS_AMP: f32 = 0.0030;
const GATE_LO: f32 = 0.0008;
const GATE_HI: f32 = 0.012;
/// Output safety.
const KNEE: f32 = 0.85;
const CEIL: f32 = 0.995;
const SHOW_RATE: f32 = 48_000.0;

fn lerp3(a: [f32; 3], s: f32) -> f32 {
    let s = s.clamp(0.0, 2.0);
    if s <= 1.0 { a[0] + (a[1] - a[0]) * s } else { a[1] + (a[2] - a[1]) * (s - 1.0) }
}

fn type_db(kind: f32, hz: f32, rate: f32) -> f32 {
    let k = kind.clamp(0.0, 2.0);
    let hf_hz = lerp3(TYPE_HF_HZ, k).min(0.45 * rate);
    let lf_hz = lerp3(TYPE_LF_HZ, k).min(0.45 * rate);
    let hf = BiquadCoeffs::design(BiquadKind::HighShelf, rate, hf_hz, SHELF_Q, lerp3(TYPE_HF_DB, k)).response(hz, rate).magnitude();
    let lf = BiquadCoeffs::design(BiquadKind::LowShelf, rate, lf_hz, SHELF_Q, lerp3(TYPE_LF_DB, k)).response(hz, rate).magnitude();
    (20.0 * (hf * lf).max(1e-12).log10()) as f32
}

/// Design response of the azimuth shelf at `hz` for a given swing in dB.
fn azimuth_db(gain_db: f32, hz: f32, rate: f32) -> f32 {
    let g = BiquadCoeffs::design(BiquadKind::HighShelf, rate, AZ_HZ.min(0.45 * rate), SHELF_Q, gain_db.clamp(AZ_DB, 0.0)).response(hz, rate).magnitude();
    (20.0 * g.max(1e-12).log10()) as f32
}

pub struct Cassette {
    rate: f32,
    analyzer: Analyzer,
    tape: Tape,
    over: Oversampler,
    ch: [[TptBiquad; 3]; 2],
    rng: Rng,
    type_f: f32,
    drive: f32,
    warble: f32,
    azimuth: f32,
    dropout: f32,
    gain: f32,
    output: f32,
    phase: f32,
    base: f64,
    delay: f64,
    delay_k: f64,
    env: f32,
    drop_gain: f32,
    drop_left: usize,
    drop_len: usize,
    drop_peak: f32,
    hiss_level: f32,
    hiss_target: bool,
    made: (f32, f32, f32, f32, f32, f32),
    fresh: bool,
    since: usize,
}

impl Cassette {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (0.015 * self.rate)).exp() };
        let to = |now: &mut f32, want: f32| *now += (want - *now) * glide;
        to(&mut self.type_f, p.i(P_TYPE).clamp(0, 2) as f32);
        to(&mut self.drive, p.f(P_DRIVE));
        to(&mut self.warble, p.f(P_WARBLE));
        to(&mut self.azimuth, p.f(P_AZIMUTH));
        to(&mut self.dropout, p.f(P_DROPOUT));
        self.hiss_target = p.on(P_HISS);
        to(&mut self.hiss_level, if self.hiss_target { 1.0 } else { 0.0 });
        to(&mut self.output, 10f32.powf(p.f(P_OUTPUT) / 20.0));
        to(&mut self.gain, 10f32.powf(DRIVE_DB * self.drive / 100.0 / 20.0));
        let k = self.type_f;
        let a = self.phase * std::f32::consts::TAU;
        let az_l = AZ_DB * self.azimuth / 100.0 * (0.5 - 0.5 * a.cos());
        let az_r = AZ_DB * self.azimuth / 100.0 * (0.5 - 0.5 * (a + AZ_R_LEAD).cos());
        let (hf_hz, lf_hz) = (lerp3(TYPE_HF_HZ, k).min(0.45 * self.rate), lerp3(TYPE_LF_HZ, k).min(0.45 * self.rate));
        let (hf_db, lf_db) = (lerp3(TYPE_HF_DB, k), lerp3(TYPE_LF_DB, k));
        let moved = self.fresh
            || (self.made.0 - hf_db).abs() > 0.02
            || (self.made.1 - lf_db).abs() > 0.02
            || (self.made.2 / hf_hz - 1.0).abs() > 0.01
            || (self.made.3 / lf_hz - 1.0).abs() > 0.01
            || (self.made.4 - az_l).abs() > 0.05
            || (self.made.5 - az_r).abs() > 0.05;
        if moved {
            self.made = (hf_db, lf_db, hf_hz, lf_hz, az_l, az_r);
            let az_hz = AZ_HZ.min(0.45 * self.rate);
            for (c, az) in self.ch.iter_mut().zip([az_l, az_r]) {
                c[0].set_freq_gain(hf_hz, SHELF_Q, hf_db);
                c[1].set_freq_gain(lf_hz, SHELF_Q, lf_db);
                c[2].set_freq_gain(az_hz, SHELF_Q, az);
            }
        }
        self.fresh = false;
    }
}

impl AqEffect for Cassette {
    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1.0 { rate } else { 48_000.0 };
        let shelf = || [
            TptBiquad::new(BiquadKind::HighShelf, rate, 7_500.0, SHELF_Q, 0.0),
            TptBiquad::new(BiquadKind::LowShelf, rate, 70.0, SHELF_Q, 0.0),
            TptBiquad::new(BiquadKind::HighShelf, rate, AZ_HZ, SHELF_Q, 0.0),
        ];
        let base = BASE_MS * 0.001 * f64::from(rate);
        Cassette {
            rate,
            analyzer: Analyzer::new(rate),
            tape: Tape::new(rate, 0.05),
            over: Oversampler::with_half_taps(OversampleFactor::X4, 2, LATE),
            ch: [shelf(), shelf()],
            rng: Rng::new(0x4341_5353_4554_5445),
            type_f: 1.0,
            drive: 30.0,
            warble: 25.0,
            azimuth: 20.0,
            dropout: 0.0,
            gain: 1.0,
            output: 1.0,
            phase: 0.0,
            base,
            delay: base,
            delay_k: 1.0 - (-1.0 / (0.012 * f64::from(rate))).exp(),
            env: 0.0,
            drop_gain: 1.0,
            drop_left: 0,
            drop_len: 1,
            drop_peak: 1.0,
            hiss_level: 0.0,
            hiss_target: false,
            made: (f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN),
            fresh: true,
            since: 0,
        }
    }

    fn reset(&mut self) {
        self.tape.clear();
        self.over.reset();
        self.analyzer.clear();
        for c in &mut self.ch {
            c[0].reset();
            c[1].reset();
            c[2].reset();
        }
        self.rng = Rng::new(0x4341_5353_4554_5445);
        self.phase = 0.0;
        self.delay = self.base;
        self.env = 0.0;
        self.drop_gain = 1.0;
        self.drop_left = 0;
        self.drop_len = 1;
        self.drop_peak = 1.0;
        self.hiss_level = 0.0;
        self.made = (f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN, f32::NAN);
        self.fresh = true;
        self.since = 0;
    }

    fn latency(&self) -> u32 {
        (BASE_MS * 0.001 * f64::from(self.rate)).round() as u32 + LATE as u32
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        let rate = self.rate;
        let atk = 1.0 - (-1.0 / (0.005 * rate)).exp();
        let rel = 1.0 - (-1.0 / (0.120 * rate)).exp();
        let d_atk = 1.0 - (-1.0 / (DROP_ATTACK_MS * 0.001 * rate)).exp();
        let d_rel = 1.0 - (-1.0 / (DROP_RELEASE_MS * 0.001 * rate)).exp();
        let cycle = CYCLE[(p.i(P_SYNC).max(0) as usize).min(CYCLE.len() - 1)];
        let beat = f64::from(cx.tempo.clamp(20.0, 999.0)) / 60.0 / f64::from(rate);
        let tau = std::f32::consts::TAU;
        for i in 0..n {
            if self.since % STRIDE == 0 {
                self.follow(&p);
            }
            self.since = self.since.wrapping_add(1);
            match (cycle > 0.0, cx.beats) {
                (true, Some(at)) => self.phase = ((at + beat * i as f64) / cycle).rem_euclid(1.0) as f32,
                (true, _) => self.phase = (self.phase + (beat / cycle) as f32).fract(),
                _ => self.phase = (self.phase + WARBLE_FREE_HZ / rate).fract(),
            }
            let xl = sanitize(left[i]);
            let xr = sanitize(right[i]);
            let loud = xl.abs().max(xr.abs());
            self.env += (loud - self.env) * if loud > self.env { atk } else { rel };
            // Warble: the tape's reading position swings around the nominal latency.
            let swing = (tau * self.phase).sin() * self.warble / 100.0 * WARBLE_MAX_MS;
            let target = self.base + f64::from(swing * 0.001 * rate);
            self.delay += (target - self.delay) * self.delay_k;
            self.tape.push(xl, xr);
            let (mut a, mut b) = self.tape.read(self.delay);
            for (f, y) in self.ch.iter_mut().zip([&mut a, &mut b]) {
                for shelf in f.iter_mut() { *y = shelf.process(*y); }
            }
            let g = self.gain;
            (a, b) = self.over.process_stereo(a, b, |v| (g * v).tanh() / g);
            // Dropouts: only while something is playing; smooth raised-cosine shape; deterministic.
            if self.drop_left == 0 && self.dropout > 0.0 && self.env > GATE_HI * 0.6 {
                let chance = self.dropout / 100.0 * 4.0 / rate;
                if self.rng.next_unit() < chance {
                    let len = (DROP_MIN_MS + (DROP_MAX_MS - DROP_MIN_MS) * self.rng.next_unit()) * 0.001 * rate;
                    self.drop_len = len.round().max(8.0) as usize;
                    self.drop_left = self.drop_len;
                    self.drop_peak = 10f32.powf(-DROP_DB * (0.5 + 0.5 * self.rng.next_unit()) / 20.0);
                }
            }
            let target_gain = if self.drop_left > 0 {
                let t = self.drop_left as f32 / self.drop_len.max(1) as f32;
                let shape = (std::f32::consts::PI * t).sin();
                1.0 - (1.0 - self.drop_peak) * shape * shape
            } else {
                1.0
            };
            self.drop_left = self.drop_left.saturating_sub(1);
            self.drop_gain += (target_gain - self.drop_gain) * if target_gain < self.drop_gain { d_atk } else { d_rel };
            a *= self.drop_gain;
            b *= self.drop_gain;
            // Hiss follows the input and closes to exact zero.
            let gate = if self.env > GATE_LO { ((self.env - GATE_LO) / (GATE_HI - GATE_LO)).clamp(0.0, 1.0) } else { 0.0 };
            let hiss = self.hiss_level * gate * HISS_AMP;
            a = flush(soft_limit((a + self.rng.next_bipolar() * hiss) * self.output, KNEE, CEIL));
            b = flush(soft_limit((b + self.rng.next_bipolar() * hiss) * self.output, KNEE, CEIL));
            left[i] = a;
            right[i] = b;
        }
        self.analyzer.listen(&left[..n], &right[..n], cx.telemetry);
        cx.telemetry.readout(readout::EXTRA_1, self.phase);
        cx.telemetry.readout(readout::EXTRA_2, 20.0 * self.drop_gain.max(1e-6).log10());
    }
}

// ------------------------------------------------------------------------------------------------------- the window

const GRAPH_TOP: f32 = 8.0;
/// The colour printed on each kind.
const BANDS: [u32; 3] = [0xd6792b, 0x3f78c9, 0x8a929b];

fn place(r: Rect) -> (Rect, Graph) {
    let body = machine::CASSETTE.within(Rect::new(r.x + 6.0, r.y + 4.0, 0.52 * r.w, r.h - 8.0), -1.0);
    (body, Graph { r: Rect::new(body.right() + 22.0, r.y + 6.0, r.right() - body.right() - 30.0, r.h - 12.0), top: GRAPH_TOP })
}

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let g = place(r).1;
    let at = |kind: f32| (g.y(type_db(kind, 9_000.0, SHOW_RATE)), kind);
    vec![Grip::up(Way::new("type", at(0.0), at(2.0)), g.x(9_000.0), v)]
}

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

fn draw(p: &mut AqPaint) {
    let (r, (body, g)) = (p.plot, place(p.plot));
    let all = grips(r, &|id| p.value(id));
    let (kind, name) = (p.value("type"), p.text("type"));
    let turn = p.telemetry.extra_readout(0).unwrap_or(0.0) * std::f32::consts::TAU / 6.0;
    machine::cassette(p.c, body, turn, &name, picture::rgb(BANDS[(kind.round() as usize).min(2)]));
    g.paper(p);
    // The other kinds, faint.
    for other in 0..3 { if other as f32 != kind { g.curve(p, &|hz| type_db(other as f32, hz, SHOW_RATE), 1.0, picture::clear(0xffffff, 0.16), 0); } }
    g.curve(p, &|hz| type_db(kind, hz, SHOW_RATE), 2.4, p.ink(p.accent), 34);
    picture::hold(p, &all);
    picture::asleep(p);
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-cassette";
    const VST3_ID: [u8; 16] = [0x1f, 0x09, 0x74, 0xcf, 0x56, 0xd2, 0xbe, 0xc7, 0x40, 0x58, 0x64, 0x07, 0x79, 0x91, 0x56, 0xaa];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Distortion,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Distortion,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = Cassette;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, max_step, null_db, rms, sine, song, Stereo};
    use aq_suite::bench::run_effect;
    use aq_suite::core::{AqEffect as _, NoTelemetry, ParamView, ProcessCtx, TelemetrySink};
    use aq_suite::gate1::{audit_effect, FxProfile};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;

    fn steps(settings: &[(&'static str, &'static str)]) -> Vec<i32> {
        let row: &'static [(&'static str, &'static str)] = Box::leak(settings.to_vec().into_boxed_slice());
        resolve_params(&PARAMS, Box::leak(Box::new([("Test", row)]))).remove(0).steps
    }

    fn play(settings: &[(&'static str, &'static str)], input: &Stereo) -> Stereo {
        run_effect::<Cassette>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    /// Response in dB at `hz` relative to 1 kHz, quiet chain (Drive 0, Warble 0, Azimuth 0, Dropout 0, Hiss Off).
    fn response(kind: &'static str, hz: f64) -> f64 {
        let st = steps(&[("type", kind), ("drive", "0"), ("warble", "0"), ("azimuth", "0"), ("dropout", "0"), ("hiss", "Off"), ("output", "0")]);
        let at = |f: f64| {
            let input = Stereo::from_mono(sine(f, 0.03, 96_000, RATE));
            let out = run_effect::<Cassette>(RATE, &PARAMS, &st, &input, 256, None).l;
            level_at(&out[40_000..], f, RATE)
        };
        20.0 * (at(hz) / at(1_000.0)).max(1e-12).log10()
    }

    fn cents_swing(out: &[f32], hz: f64) -> (f64, f64) {
        let mut crossings = Vec::new();
        for i in 1..out.len() {
            if out[i - 1] <= 0.0 && out[i] > 0.0 {
                crossings.push(i as f64 - 1.0 + f64::from(-out[i - 1]) / f64::from(out[i] - out[i - 1]));
            }
        }
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for w in crossings.windows(2) {
            let c = 1_200.0 * ((RATE as f64 / (w[1] - w[0])) / hz).log2();
            lo = lo.min(c);
            hi = hi.max(c);
        }
        (lo, hi)
    }

    #[derive(Default)]
    struct Heard(std::sync::Mutex<[f32; 2]>);
    impl TelemetrySink for Heard {
        fn meter(&self, _: f32, _: f32) {}
        fn readout(&self, slot: usize, value: f32) {
            if slot == readout::EXTRA_1 { self.0.lock().unwrap()[0] = value; }
            if slot == readout::EXTRA_2 { self.0.lock().unwrap()[1] = value; }
        }
    }

    #[test]
    fn gate1_cassette() {
        let profile = FxProfile { tail_s: 0.6, max_peak: 1.2, latency_48k: 120 + LATE as u32, wavers: true, click_limit: 1.5, presets: (12, 20), ..FxProfile::BASE };
        audit_effect::<Cassette>("AQ Cassette", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn latency_is_exact_without_warble() {
        assert_eq!(Cassette::new(RATE).latency(), 120 + LATE as u32);
        let st = steps(&[("type", "Type IV"), ("drive", "0"), ("warble", "0"), ("azimuth", "0"), ("dropout", "0"), ("hiss", "Off"), ("output", "0")]);
        let mut input = Stereo::silence(4_096);
        input.l[64] = 0.9;
        input.r[64] = 0.9;
        let out = run_effect::<Cassette>(RATE, &PARAMS, &st, &input, 64, None);
        let peak = out.l.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).map(|(k, _)| k).unwrap();
        let late = Cassette::new(RATE).latency() as i64;
        assert!((peak as i64 - (64 + late)).abs() <= 2, "a clean impulse must come out {late} samples later: peak at {peak}");
    }

    #[test]
    fn high_notes_do_not_fold_back() {
        for p in aq_suite::presets::resolve(Plugin::SPEC.def, PRESETS) {
            let mut st = p.steps.clone();
            (st[P_WARBLE], st[P_AZIMUTH], st[P_DROPOUT], st[P_HISS]) = (0, 0, 0, 0);
            for hz in [5_001.0, 7_001.0, 9_001.0] {
                let out = run_effect::<Cassette>(RATE, &PARAMS, &st, &Stereo::from_mono(sine(hz, 0.5, 72_000, RATE)), 256, None).l;
                let db = aq_suite::audit::folded_db(&out[24_000..], hz, RATE);
                assert!(db < -60.0, "{}: {hz} Hz comes back {db:.1} dB below itself where it does not belong", p.name);
            }
        }
    }

    #[test]
    fn the_three_types_have_their_measured_curves() {
        for (kind, k) in [("Type I", 0.0f32), ("Type II", 1.0), ("Type IV", 2.0)] {
            for hz in [8_000.0f64, 40.0] {
                let want = type_db(k, hz as f32, SHOW_RATE);
                let got = response(kind, hz);
                assert!((got - f64::from(want)).abs() < 0.3, "{kind} at {hz} Hz: measured {got:.2} dB, design {want:.2} dB");
            }
        }
        let (h1, h2, h4) = (response("Type I", 8_000.0), response("Type II", 8_000.0), response("Type IV", 8_000.0));
        assert!(h1 < h2 - 2.0 && h2 < h4 - 1.0, "highs must open from Type I to IV: {h1:.1} / {h2:.1} / {h4:.1} dB");
        let (l1, l2, l4) = (response("Type I", 40.0), response("Type II", 40.0), response("Type IV", 40.0));
        assert!(l1 > l2 + 0.7 && l2 > l4 + 0.7, "lows must fill from Type IV to I: {l1:.1} / {l2:.1} / {l4:.1} dB");
    }

    #[test]
    fn drive_rounds_the_peaks_and_the_output_trim_scales() {
        let h = |drive: &'static str| {
            let st = steps(&[("type", "Type IV"), ("drive", drive), ("warble", "0"), ("azimuth", "0"), ("dropout", "0"), ("output", "0")]);
            let out = run_effect::<Cassette>(RATE, &PARAMS, &st, &Stereo::from_mono(sine(1_000.0, 0.25, 96_000, RATE)), 256, None).l;
            20.0 * (level_at(&out[48_000..], 3_000.0, RATE) / level_at(&out[48_000..], 1_000.0, RATE)).max(1e-9).log10()
        };
        let (soft, hard) = (h("0"), h("100"));
        assert!(hard > soft + 15.0, "drive must add odd harmonics: {soft:.1} -> {hard:.1} dB");
        let gain = |out_db: &'static str| {
            let st = steps(&[("type", "Type IV"), ("drive", "0"), ("warble", "0"), ("azimuth", "0"), ("dropout", "0"), ("hiss", "Off"), ("output", out_db)]);
            let out = run_effect::<Cassette>(RATE, &PARAMS, &st, &Stereo::from_mono(sine(1_000.0, 0.02, 48_000, RATE)), 256, None).l;
            20.0 * (level_at(&out[24_000..], 1_000.0, RATE) / 0.02).log10()
        };
        assert!((gain("6") - 6.0).abs() < 0.2, "output +6 reads {:.2}", gain("6"));
        assert!((gain("-12") + 12.0).abs() < 0.2, "output -12 reads {:.2}", gain("-12"));
        assert!(gain("0").abs() < 0.15, "quiet chain unity: {:.2}", gain("0"));
    }

    #[test]
    fn warble_moves_the_pitch_and_sync_puts_it_at_the_place_in_the_song() {
        let out = play(&[("type", "Type IV"), ("drive", "0"), ("warble", "100"), ("azimuth", "0"), ("dropout", "0"), ("output", "0")], &Stereo::from_mono(sine(2_000.0, 0.2, 192_000, RATE))).l;
        let (lo, hi) = cents_swing(&out[48_000..], 2_000.0);
        let want = 1_731.0 * std::f64::consts::TAU * f64::from(WARBLE_FREE_HZ) * 0.0012;
        let got = 0.5 * (hi - lo);
        assert!((got - want).abs() < want * 0.2, "warble 100: pitch swing {got:.1} cents, expected {want:.1}");
        let out = play(&[("type", "Type IV"), ("drive", "0"), ("warble", "50"), ("azimuth", "0"), ("dropout", "0"), ("output", "0")], &Stereo::from_mono(sine(2_000.0, 0.2, 192_000, RATE))).l;
        let (lo2, hi2) = cents_swing(&out[48_000..], 2_000.0);
        let got2 = 0.5 * (hi2 - lo2);
        assert!((got2 - got * 0.5).abs() < got * 0.15, "warble 50: {got2:.1} cents, expected about {:.1}", got * 0.5);

        let phases = |st: &[i32], beats0: f64, frames: usize| -> Vec<f32> {
            let mut fx = Cassette::new(RATE);
            fx.prepare(RATE);
            fx.reset();
            let heard = Heard::default();
            let (mut l, mut r) = (vec![0.1f32; 1], vec![0.1f32; 1]);
            let mut out = Vec::with_capacity(frames);
            for k in 0..frames {
                let params = ParamView { steps: st, defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: Some(beats0 + k as f64 * 2.0 / f64::from(RATE)), hq: false, sidechain: None, midi: &[], telemetry: &heard, sample: k as u64 };
                fx.process(&mut l, &mut r, &mut cx);
                out.push(heard.0.lock().unwrap()[0]);
            }
            out
        };
        for (name, cycle) in [("1/4", 1.0f64), ("1/8", 0.5), ("1/2", 2.0)] {
            let st = steps(&[("sync", name), ("warble", "100")]);
            let ph = phases(&st, 2.0, 48);
            for (k, p) in ph.iter().enumerate() {
                let want = ((2.0 + k as f64 * 2.0 / f64::from(RATE)) / cycle).rem_euclid(1.0) as f32;
                assert!((p - want).abs() < 1e-4 || (p - want - 1.0).abs() < 1e-4 || (p - want + 1.0).abs() < 1e-4, "{name}: phase {p}, want {want}");
            }
            let a = phases(&st, 2.0, 48);
            let b = phases(&st, 2.0, 48);
            assert_eq!(a, b, "{name}: same place must give the same warble");
            let c = phases(&st, 2.0 + cycle * 0.25, 48);
            let delta = (c[0] - a[0]).rem_euclid(1.0);
            assert!((delta - 0.25).abs() < 1e-3, "{name}: a quarter cycle moved the warble by {delta}");
        }
        let st = steps(&[("sync", "Free"), ("warble", "100")]);
        let mut fx = Cassette::new(RATE);
        fx.prepare(RATE);
        fx.reset();
        let heard = Heard::default();
        let (mut l, mut r) = (vec![0.1f32; 64], vec![0.1f32; 64]);
        let params = ParamView { steps: &st, defs: &PARAMS };
        let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &heard, sample: 0 };
        for _ in 0..750 { fx.process(&mut l, &mut r, &mut cx); }
        let p = heard.0.lock().unwrap()[0];
        assert!((p - 0.1).abs() < 0.02, "Free warble at 1.1 Hz after 1 s is a tenth of a cycle into the next turn: {p}");
    }

    #[test]
    fn azimuth_drifts_the_highs_with_the_song() {
        let run = |beats: f64, az: &'static str| -> f64 {
            let st = steps(&[("type", "Type IV"), ("drive", "0"), ("warble", "0"), ("azimuth", az), ("dropout", "0"), ("sync", "1/4"), ("output", "0")]);
            let mut fx = Cassette::new(RATE);
            fx.prepare(RATE);
            fx.reset();
            let input = sine(8_000.0, 0.05, 24_000, RATE);
            let mut out = Stereo::from_mono(input);
            // One-sample blocks with the same place in the song: the azimuth drift stays where we put it.
            for at in 0..24_000 {
                let params = ParamView { steps: &st, defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: Some(beats), hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                fx.process(&mut out.l[at..at + 1], &mut out.r[at..at + 1], &mut cx);
            }
            20.0 * (level_at(&out.l[12_000..], 8_000.0, RATE) / f64::from(level_at(&sine(8_000.0, 0.05, 24_000, RATE)[12_000..], 8_000.0, RATE))).max(1e-9).log10()
        };
        // Sync 1/4: phase = beats. At beat 2.0 the drift is at its minimum loss; half a beat later it is at its deepest.
        let at0 = run(2.0, "100");
        let at_half = run(2.5, "100");
        let off = run(2.5, "0");
        let want = f64::from(azimuth_db(AZ_DB, 8_000.0, SHOW_RATE));
        assert!((off).abs() < 0.1, "azimuth 0 must leave the highs alone: {off:.2} dB");
        assert!((at0 - off).abs() < 0.3, "at phase 0 the azimuth loss is zero: {at0:.2} dB");
        assert!((at_half - off - want).abs() < 0.4, "at phase 0.5 the azimuth loss is the full shelf ({want:.2} dB design): measured {:.2} dB", at_half - off);
        assert!(at_half < at0 - 3.5, "azimuth drift must be audible: {at0:.2} -> {at_half:.2} dB");
        // The right channel is a little behind the left.
        let st = steps(&[("type", "Type IV"), ("drive", "0"), ("warble", "0"), ("azimuth", "100"), ("dropout", "0"), ("sync", "1/4"), ("output", "0")]);
        let mut fx = Cassette::new(RATE);
        fx.prepare(RATE);
        fx.reset();
        let mut out = Stereo::from_mono(sine(8_000.0, 0.05, 12_000, RATE));
        for at in 0..12_000 {
            let params = ParamView { steps: &st, defs: &PARAMS };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: Some(2.25), hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
            fx.process(&mut out.l[at..at + 1], &mut out.r[at..at + 1], &mut cx);
        }
        let (l, r) = (level_at(&out.l[6_000..], 8_000.0, RATE), level_at(&out.r[6_000..], 8_000.0, RATE));
        assert!((20.0 * (l / r).log10()).abs() > 0.2, "the two heads must not drift together: {:.2} dB apart", 20.0 * (l / r).log10());
    }

    #[test]
    fn dropouts_happen_only_with_signal_and_are_measured() {
        let settings: &[(&'static str, &'static str)] = &[("type", "Type IV"), ("drive", "0"), ("warble", "0"), ("azimuth", "0"), ("dropout", "100"), ("output", "0")];
        let input = Stereo::from_mono(sine(1_000.0, 0.3, 4 * 48_000, RATE));
        let out = play(settings, &input);
        // RMS in 5 ms windows over the second half: dropouts show as clear dips.
        let mut levels = Vec::new();
        for w in out.l[48_000..].chunks_exact(240) {
            levels.push(20.0 * rms(w).max(1e-9).log10());
        }
        let hi = levels.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        let lo = levels.iter().cloned().fold(f64::INFINITY, f64::min);
        assert!(hi - lo > 3.0, "dropouts must be audible: level spans {:.2} dB", hi - lo);
        assert!(hi - lo < 20.0, "dropouts must stay limited: level spans {:.2} dB", hi - lo);
        // With Dropout 0 the same tone is steady.
        let steady = play(&[("type", "Type IV"), ("drive", "0"), ("warble", "0"), ("azimuth", "0"), ("dropout", "0"), ("output", "0")], &input);
        let mut slev = Vec::new();
        for w in steady.l[48_000..].chunks_exact(240) {
            slev.push(20.0 * rms(w).max(1e-9).log10());
        }
        let (shi, slo) = (slev.iter().cloned().fold(f64::NEG_INFINITY, f64::max), slev.iter().cloned().fold(f64::INFINITY, f64::min));
        assert!(shi - slo < 0.5, "without dropouts the tone must be steady: {:.2} dB", shi - slo);
        // Silence never triggers a dropout and stays exact zero.
        let quiet = play(settings, &Stereo::silence(4 * 48_000));
        assert_eq!(quiet.peak(), 0.0, "dropouts must not make noise out of silence");
        // After the music stops the drop gain closes and the output is exact zero.
        let mut burst = Stereo::silence(4 * 48_000);
        for i in 0..24_000 { burst.l[i] = 0.3 * (std::f32::consts::TAU * 440.0 * i as f32 / RATE).sin(); burst.r[i] = burst.l[i]; }
        let tail = play(settings, &burst);
        assert_eq!(tail.l[24_000 + 60_000..].iter().chain(&tail.r[24_000 + 60_000..]).fold(0.0f32, |m, v| m.max(v.abs())), 0.0);
    }

    #[test]
    fn silence_in_is_silence_out_with_hiss_on_and_after_the_music() {
        assert_eq!(PARAMS[P_HISS].start, 0, "hiss must be off when the effect opens");
        let quiet = play(&[("hiss", "On"), ("drive", "80")], &Stereo::silence(48_000));
        assert!(quiet.peak() == 0.0, "silence in must stay exact silence even with hiss on: {}", quiet.peak());
        let mut input = Stereo::silence(5 * 48_000);
        for i in 0..24_000 { input.l[i] = 0.3 * (std::f32::consts::TAU * 330.0 * i as f32 / RATE).sin(); input.r[i] = input.l[i]; }
        let out = play(&[("hiss", "On"), ("drive", "20"), ("warble", "20")], &input);
        assert!(out.peak() > 0.03);
        let tail = out.l[24_000 + 120_000..].iter().chain(&out.r[24_000 + 120_000..]).fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(tail == 0.0, "after 2.5 s of silence the hiss must be exact zero: {tail}");
        let burst = Stereo::from_mono(sine(1_000.0, 0.3, 96_000, RATE));
        let off = play(&[("type", "Type IV"), ("drive", "0"), ("warble", "0"), ("azimuth", "0"), ("dropout", "0"), ("hiss", "Off"), ("output", "0")], &burst);
        let on = play(&[("type", "Type IV"), ("drive", "0"), ("warble", "0"), ("azimuth", "0"), ("dropout", "0"), ("hiss", "On"), ("output", "0")], &burst);
        let diff: Vec<f32> = on.l[24_000..].iter().zip(&off.l[24_000..]).map(|(a, b)| a - b).collect();
        let db = 20.0 * rms(&diff[64_000..]).max(1e-12).log10();
        assert!((-60.0..=-50.0).contains(&db), "hiss while playing should read about -55 dBFS, read {db:.1}");
    }

    #[test]
    fn knobs_presets_and_dropouts_do_not_click() {
        let frames = 96_000;
        let input = Stereo::from_mono((0..frames).map(|i| {
            let t = i as f32 / RATE;
            0.42 * (std::f32::consts::TAU * 110.0 * t).sin() + 0.18 * (std::f32::consts::TAU * 330.0 * t + 0.7).sin() + 0.08 * (std::f32::consts::TAU * 997.0 * t + 1.3).sin()
        }).collect());
        let steady = play(&[("drive", "30"), ("warble", "25"), ("azimuth", "20")], &input);
        let natural = max_step(&Stereo { l: steady.l[24_000..36_000].to_vec(), r: steady.r[24_000..36_000].to_vec() });
        for (from, to) in [
            (&[("type", "Type I"), ("drive", "30"), ("warble", "25"), ("azimuth", "20"), ("dropout", "0")][..], &[("type", "Type IV"), ("drive", "30"), ("warble", "25"), ("azimuth", "20"), ("dropout", "0")][..]),
            (&[("type", "Type II"), ("drive", "30"), ("warble", "0"), ("azimuth", "0"), ("dropout", "0")][..], &[("type", "Type II"), ("drive", "30"), ("warble", "100"), ("azimuth", "100"), ("dropout", "100")][..]),
            (&[("type", "Type II"), ("drive", "30"), ("warble", "30"), ("azimuth", "20"), ("dropout", "0"), ("sync", "Free")][..], &[("type", "Type II"), ("drive", "30"), ("warble", "30"), ("azimuth", "20"), ("dropout", "0"), ("sync", "1/4")][..]),
        ] {
            let (a, b) = (steps(from), steps(to));
            let mut fx = Cassette::new(RATE);
            fx.prepare(RATE);
            fx.reset();
            let mut out = input.clone();
            let mut at = 0usize;
            while at < frames {
                let to = (at + 128).min(frames);
                let st = if at < 48_000 { &a } else { &b };
                let params = ParamView { steps: st, defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                fx.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            let click = max_step(&Stereo { l: out.l[48_000..52_400].to_vec(), r: out.r[48_000..52_400].to_vec() });
            assert!(click <= natural * 2.0 + 0.04, "changing settings clicked: jump {click:.4} vs natural {natural:.4}");
        }
    }

    #[test]
    fn presets_are_distinct_at_120_bpm_and_free_never_lands_on_a_sync_value() {
        let rate_of = |sync: i32| -> f32 {
            let cycle = CYCLE[sync.clamp(0, 6) as usize] as f32;
            if cycle > 0.0 { 2.0 / cycle } else { WARBLE_FREE_HZ }
        };
        let sync_rates: Vec<f32> = (1..=6).map(rate_of).collect();
        assert!(sync_rates.iter().all(|r| (*r - WARBLE_FREE_HZ).abs() > 0.05), "Free {WARBLE_FREE_HZ} Hz must not equal any Sync rate at 120 BPM: {sync_rates:?}");
        let mut outs = Vec::new();
        for (name, changes) in PRESETS {
            let row: &'static [(&'static str, &'static str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let st = resolve_params(&PARAMS, Box::leak(Box::new([("Test", row)]))).remove(0).steps;
            let mut fx = Cassette::new(RATE);
            fx.prepare(RATE);
            fx.reset();
            let mut out = song(RATE, 48_000);
            let mut at = 0usize;
            while at < out.frames() {
                let to = (at + 256).min(out.frames());
                let params = ParamView { steps: &st, defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: Some(at as f64 / f64::from(RATE) * 2.0), hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                fx.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            assert!(out.iter().all(|x| x.is_finite()), "{name}: non-finite");
            outs.push((name, out));
        }
        for i in 0..outs.len() {
            for j in i + 1..outs.len() {
                let d = null_db(&outs[i].1.l, &outs[j].1.l).max(null_db(&outs[i].1.r, &outs[j].1.r));
                assert!(d > -25.0, "{} and {} sound too alike at 120 BPM ({d:.1} dB)", outs[i].0, outs[j].0);
            }
        }
    }

    #[test]
    fn bypass_and_presets_are_clean() {
        assert!(aq_suite::runtime::audit_bypass::<Plugin>().is_ok());
        let music = song(RATE, 96_000);
        for (name, changes) in PRESETS {
            let leaked: &'static [(&str, &str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let out = play(leaked, &music);
            assert!(out.iter().all(|x| x.is_finite()), "{name}: non-finite");
            assert!(out.peak() <= CEIL + 1e-4, "{name}: peak {}", out.peak());
        }
    }

    #[test]
    fn every_handle_of_the_picture_moves_what_it_says() {
        aq_suite::picture::proof::<Plugin>(grips);
    }
}
