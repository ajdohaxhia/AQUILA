// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Console Bus: the sound of a large-format analog console channel and its summing bus: an iron transformer's
//! weight in the lows and its loss in the highs, a soft push that rounds the peaks, a little of the opposite channel
//! leaking across, and an optional hiss that follows what you play.
//!
//! Model. A channel strip is a transformer-coupled input, a gain stage working around a calibrated nominal level and
//! a summing bus. The transformer is a low shelf (+2.5 dB at 90 Hz) and a high shelf (-1.2 dB at 12 kHz) together
//! with a small bias that turns the symmetric rounding of the gain stage into even harmonics, as a core driven off
//! its centre does. The gain stage is `y = (tanh(g x + b) - tanh(b)) / g`: unity slope for small signals, gentle
//! compression of the peaks as `g` rises above it, and a DC-free offset so silence stays exact silence. The chosen
//! calibration says which full-scale level is nominal (`0 VU`): `-18 dBFS` drives the stage 6 dB harder than
//! `-12 dBFS`, and `-6 dBFS` 6 dB softer. The stage runs at four times the rate of the song, so that the harmonics it
//! makes do not fold back into the highs; that takes 20 samples, which the host is told. Crosstalk is a plain bidirectional leak whose gain is
//! `10^(-3 (1 - c/100))`, so 50 % is exactly -30 dB and 100 % sums both channels to mono. Hiss is band-unlimited
//! deterministic noise at -58 dBFS RMS, multiplied by a follower of the input level: it is zero in silence, rises
//! with the first sound and returns to exact zero a moment after the last one.
//!
//! Sources: G. Ballou (ed.), "Handbook for Sound Engineers", 5th ed., Focal Press, 2015, chapters on console
//! architecture, summing and crosstalk; D. Self, "Small Signal Audio Design", Focal Press, 2010, on transformer
//! coupling, distortion and noise in signal paths; R. Bristow-Johnson, "Cookbook formulae for audio EQ biquad filter
//! coefficients", 1994, for the shelf shapes; U. Zölzer (ed.), "DAFX: Digital Audio Effects", 2nd ed., Wiley, 2011,
//! on waveshaping.
//!
//! The picture is two meters with needles, for what goes into the strip and what comes out of it, whose 0 is the level
//! that Calibration calls nominal, and the iron of the transformer over the sound, with a handle for Weight.

use aq_dsp::color::{OversampleFactor, Oversampler};
use aq_dsp::filter::{BiquadCoeffs, BiquadKind, TptBiquad};
use aq_dsp::math::{flush, sanitize, soft_limit, Rng};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx, readout};
use aq_suite::graph::{Analyzer, Graph};
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::control::{decibels, names, percent, switch};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Color, Rect};

const P_DRIVE: usize = 1;
const P_CAL: usize = 2;
const P_WEIGHT: usize = 3;
const P_CROSSTALK: usize = 4;
const P_HISS: usize = 5;
const P_OUTPUT: usize = 6;

pub const PARAMS: [Param; 7] = [
    power("bypass"),
    percent("drive", "Drive", 0, 100, 18),
    names("cal", "Calibration", &["-18 dBFS", "-12 dBFS", "-6 dBFS"], 1),
    percent("weight", "Weight", 0, 100, 40),
    percent("crosstalk", "Crosstalk", 0, 100, 12),
    switch("hiss", "Hiss", false),
    decibels("output", "Output", -12, 6, 0),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("METERS")
    .with_columns(8)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Console Bus",
    short: "Console Bus",
    about: "Analog console summing and coloration for channels and buses with crosstalk, transformer weight, optional hiss and calibration",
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
    ("Neutral Bus", &[("drive", "5"), ("weight", "5"), ("crosstalk", "0"), ("output", "0")]),
    ("Warm Sum", &[("drive", "25"), ("weight", "60"), ("crosstalk", "15"), ("output", "-1")]),
    ("Iron Low End", &[("drive", "30"), ("weight", "100"), ("crosstalk", "10"), ("output", "-2")]),
    ("Air Console", &[("drive", "10"), ("weight", "15"), ("crosstalk", "8"), ("output", "1")]),
    ("Drum Bus Push", &[("drive", "55"), ("weight", "45"), ("crosstalk", "20"), ("output", "0")]),
    ("Vocal Channel", &[("drive", "35"), ("weight", "30"), ("crosstalk", "5"), ("output", "-1")]),
    ("Tape Return", &[("drive", "45"), ("weight", "70"), ("crosstalk", "25"), ("output", "-2")]),
    ("Hiss and Glue", &[("drive", "75"), ("weight", "20"), ("crosstalk", "50"), ("hiss", "On"), ("output", "0.5")]),
    ("Broadcast Strip", &[("drive", "60"), ("weight", "35"), ("crosstalk", "10"), ("cal", "-6 dBFS"), ("output", "-0.5")]),
    ("Overdriven Channel", &[("drive", "95"), ("weight", "10"), ("crosstalk", "0"), ("cal", "-12 dBFS"), ("output", "3")]),
    ("Console Saturation", &[("drive", "100"), ("weight", "80"), ("output", "2.5")]),
    ("Mono Bus", &[("drive", "20"), ("weight", "40"), ("crosstalk", "100"), ("output", "-6")]),
    ("Broadcast Radio", &[("drive", "78"), ("weight", "0"), ("crosstalk", "60"), ("cal", "-6 dBFS"), ("output", "0")]),
    ("Silk Bus", &[("drive", "8"), ("weight", "55"), ("crosstalk", "5"), ("output", "1")]),
    ("Hot Channel", &[("drive", "75"), ("weight", "25"), ("cal", "-18 dBFS"), ("output", "3")]),
    ("Big Iron", &[("drive", "40"), ("weight", "90"), ("crosstalk", "30"), ("output", "-0.5")]),
];

// -------------------------------------------------------------------------------------------------------- the sound

/// Samples between setting reads; between them the gains and coefficients glide.
const STRIDE: usize = 16;
/// What the faster gain stage takes, in samples: 0.42 ms at 48 kHz.
const LATE: usize = 20;
/// Weight of the transformer: full low shelf at 90 Hz and iron loss at 12 kHz.
const WEIGHT_LOW_HZ: f32 = 90.0;
const WEIGHT_LOW_DB: f32 = 2.5;
const WEIGHT_HIGH_HZ: f32 = 12_000.0;
const WEIGHT_HIGH_DB: f32 = -1.2;
const SHELF_Q: f32 = std::f32::consts::FRAC_1_SQRT_2;
/// Nominal levels of the three calibration choices.
const CAL_DBFS: [f32; 3] = [-18.0, -12.0, -6.0];
/// Input level at which the gain stage starts to bend: 18 dB at Drive 100.
const DRIVE_DB: f32 = 18.0;
/// Even harmonics of the transformer: bias at Weight 100.
const BIAS_MAX: f32 = 0.18;
/// Hiss amplitude: peak of the bipolar noise, about -58 dBFS RMS after the gain stage.
const HISS_AMP: f32 = 0.0022;
/// Level at which the hiss gate starts to open and at which it is fully open, in linear input peak.
const GATE_LO: f32 = 0.0008;
const GATE_HI: f32 = 0.012;
/// Output safety.
const KNEE: f32 = 0.85;
const CEIL: f32 = 0.995;
/// Display design rate for the transformer curve.
const SHOW_RATE: f32 = 48_000.0;

/// Gain of the bidirectional crosstalk leak for a percentage: 0 is no leak at all, 50 is -30 dB, 100 is mono.
fn leak_of(percent: f32) -> f32 {
    let p = percent.clamp(0.0, 100.0);
    if p <= 0.0 { 0.0 } else { 10f32.powf(-3.0 * (1.0 - p / 100.0)) }
}

/// Gain in dB of the transformer shelves at `hz`, for a Weight percentage.
fn weight_db(weight: f32, hz: f32, rate: f32) -> f32 {
    let w = weight.clamp(0.0, 100.0) / 100.0;
    let high_hz = WEIGHT_HIGH_HZ.min(0.45 * rate);
    let low = BiquadCoeffs::design(BiquadKind::LowShelf, rate, WEIGHT_LOW_HZ, SHELF_Q, WEIGHT_LOW_DB * w).response(hz, rate).magnitude();
    let high = BiquadCoeffs::design(BiquadKind::HighShelf, rate, high_hz, SHELF_Q, WEIGHT_HIGH_DB * w).response(hz, rate).magnitude();
    (20.0 * (low * high).max(1e-12).log10()) as f32
}

fn cal_trim(step: i32) -> f32 {
    let idx = step.clamp(0, 2) as usize;
    -12.0 - CAL_DBFS[idx]
}

pub struct ConsoleBus {
    rate: f32,
    analyzer: Analyzer,
    ch: [[TptBiquad; 2]; 2],
    over: Oversampler,
    rng: Rng,
    drive: f32,
    cal: i32,
    weight: f32,
    leak: f32,
    hiss_level: f32,
    hiss_target: bool,
    output: f32,
    gain: f32,
    bias: f32,
    made: (f32, f32),
    env: f32,
    vu_in: f32,
    vu_out: f32,
    fresh: bool,
    since: usize,
}

impl ConsoleBus {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (0.015 * self.rate)).exp() };
        let to = |now: &mut f32, want: f32| *now += (want - *now) * glide;
        let r = self.rate;
        to(&mut self.drive, p.f(P_DRIVE));
        self.cal = p.i(P_CAL).clamp(0, 2);
        to(&mut self.weight, p.f(P_WEIGHT));
        to(&mut self.leak, leak_of(p.f(P_CROSSTALK)));
        self.hiss_target = p.on(P_HISS);
        to(&mut self.hiss_level, if self.hiss_target { 1.0 } else { 0.0 });
        to(&mut self.output, 10f32.powf(p.f(P_OUTPUT) / 20.0));
        let g = 10f32.powf((DRIVE_DB * self.drive / 100.0 + cal_trim(self.cal)) / 20.0);
        let b = BIAS_MAX * self.weight / 100.0;
        to(&mut self.gain, g);
        to(&mut self.bias, b);
        let (low_gain, high_gain) = (WEIGHT_LOW_DB * self.weight / 100.0, WEIGHT_HIGH_DB * self.weight / 100.0);
        if self.fresh || (self.made.0 - self.weight).abs() > 0.01 || (self.made.1 - self.cal as f32).abs() > 0.5 {
            self.made = (self.weight, self.cal as f32);
            let high_hz = WEIGHT_HIGH_HZ.min(0.45 * r);
            for c in &mut self.ch {
                c[0].set_freq_gain(WEIGHT_LOW_HZ, SHELF_Q, low_gain);
                c[1].set_freq_gain(high_hz, SHELF_Q, high_gain);
            }
        }
        self.fresh = false;
    }
}

impl AqEffect for ConsoleBus {
    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1.0 { rate } else { 48_000.0 };
        let high_hz = WEIGHT_HIGH_HZ.min(0.45 * rate);
        let shelf = || [
            TptBiquad::new(BiquadKind::LowShelf, rate, WEIGHT_LOW_HZ, SHELF_Q, 0.0),
            TptBiquad::new(BiquadKind::HighShelf, rate, high_hz, SHELF_Q, 0.0),
        ];
        ConsoleBus {
            rate,
            analyzer: Analyzer::new(rate),
            ch: [shelf(), shelf()],
            over: Oversampler::with_half_taps(OversampleFactor::X4, 2, LATE),
            rng: Rng::new(0x434f_4e53_4f4c_45),
            drive: 18.0,
            cal: 1,
            weight: 40.0,
            leak: leak_of(12.0),
            hiss_level: 0.0,
            hiss_target: false,
            output: 1.0,
            gain: 1.0,
            bias: 0.0,
            made: (f32::NAN, f32::NAN),
            env: 0.0,
            vu_in: -120.0,
            vu_out: -120.0,
            fresh: true,
            since: 0,
        }
    }

    fn reset(&mut self) {
        for c in &mut self.ch {
            c[0].reset();
            c[1].reset();
        }
        self.over.reset();
        self.rng = Rng::new(0x434f_4e53_4f4c_45);
        self.analyzer.clear();
        self.env = 0.0;
        self.vu_in = -120.0;
        self.vu_out = -120.0;
        self.hiss_level = 0.0;
        self.made = (f32::NAN, f32::NAN);
        self.fresh = true;
        self.since = 0;
    }

    fn latency(&self) -> u32 {
        LATE as u32
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        let rate = self.rate;
        let atk = 1.0 - (-1.0 / (0.005 * rate)).exp();
        let rel = 1.0 - (-1.0 / (0.120 * rate)).exp();
        let (mut pk_in, mut pk_out) = (0.0f32, 0.0f32);
        for i in 0..n {
            if self.since % STRIDE == 0 {
                self.follow(&p);
            }
            self.since = self.since.wrapping_add(1);
            let xl = sanitize(left[i]);
            let xr = sanitize(right[i]);
            let loud = xl.abs().max(xr.abs());
            pk_in = pk_in.max(loud);
            // The hiss follows the input: exact zero until something is playing.
            self.env += (loud - self.env) * if loud > self.env { atk } else { rel };
            let gate = if self.env > GATE_LO { ((self.env - GATE_LO) / (GATE_HI - GATE_LO)).clamp(0.0, 1.0) } else { 0.0 };
            let hiss = self.hiss_level * gate * HISS_AMP;
            let (nl, nr) = (self.rng.next_bipolar() * hiss, self.rng.next_bipolar() * hiss);
            // Crosstalk across the channel strip.
            let (mut a, mut b) = (xl + self.leak * xr + nl, xr + self.leak * xl + nr);
            for (f, y) in self.ch.iter_mut().zip([&mut a, &mut b]) {
                for shelf in f.iter_mut() { *y = shelf.process(*y); }
            }
            // The gain stage, centred so silence stays exact silence.
            let (g, bias) = (self.gain, self.bias);
            let rest = bias.tanh();
            (a, b) = self.over.process_stereo(a, b, |v| ((g * v + bias).tanh() - rest) / g);
            a = flush(soft_limit(a * self.output, KNEE, CEIL));
            b = flush(soft_limit(b * self.output, KNEE, CEIL));
            pk_out = pk_out.max(a.abs().max(b.abs()));
            left[i] = a;
            right[i] = b;
        }
        // VU ballistics: the measured level of the real signal, in dBFS.
        let db = |v: f32| 20.0 * v.max(1e-6).log10();
        let k = 1.0 - (-(n as f32) / (0.08 * rate)).exp();
        let (din, dout) = (db(pk_in), db(pk_out));
        self.vu_in += (din - self.vu_in) * if din > self.vu_in { k * 2.0 } else { k };
        self.vu_out += (dout - self.vu_out) * if dout > self.vu_out { k * 2.0 } else { k };
        self.analyzer.listen(&left[..n], &right[..n], cx.telemetry);
        cx.telemetry.readout(readout::EXTRA_1, self.vu_in);
        cx.telemetry.readout(readout::EXTRA_2, self.vu_out);
    }
}

// ------------------------------------------------------------------------------------------------------- the window

const GRAPH_TOP: f32 = 4.0;

fn place(r: Rect) -> ([Rect; 2], Graph) {
    let w = (1.42 * (r.h - 16.0)).min(0.265 * r.w);
    let h = w / 1.42;
    let meter = |k: f32| Rect::new(r.x + 8.0 + k * (w + 10.0), r.cy() - 0.5 * h, w, h);
    let left = meter(1.0).right() + 20.0;
    ([meter(0.0), meter(1.0)], Graph { r: Rect::new(left, r.y + 6.0, r.right() - left - 8.0, r.h - 12.0), top: GRAPH_TOP })
}

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let g = place(r).1;
    vec![Grip::up(Way::new("weight", (g.y(0.0), 0.0), (g.y(weight_db(100.0, 45.0, SHOW_RATE)), 100.0)), g.x(45.0), v)]
}

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

fn draw(p: &mut AqPaint) {
    let (r, (meters, g)) = (p.plot, place(p.plot));
    let all = grips(r, &|id| p.value(id));
    let (weight, nominal) = (p.value("weight"), CAL_DBFS[(p.value("cal").round() as usize).min(2)]);
    for (k, name) in ["IN", "OUT"].into_iter().enumerate() {
        let db = p.telemetry.extra_readout(k).unwrap_or(-120.0);
        picture::vu(p.c, meters[k], if p.bypassed { -60.0 } else { db - nominal }, name);
    }
    g.paper(p);
    g.curve(p, &|hz| weight_db(weight, hz, SHOW_RATE), 2.4, p.ink(p.accent), 34);
    picture::hold(p, &all);
    picture::asleep(p);
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-console-bus";
    const VST3_ID: [u8; 16] = [0xce, 0x70, 0x18, 0x8a, 0x94, 0x2d, 0x03, 0x65, 0x05, 0x41, 0xdd, 0x1f, 0x6a, 0x91, 0xcf, 0xfb];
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
    type Dsp = ConsoleBus;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, null_db, rms, sine, song, Stereo};
    use aq_suite::bench::{run_effect, run_effect_ctx};
    use aq_suite::gate1::{audit_effect, FxProfile};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;

    fn steps(settings: &[(&'static str, &'static str)]) -> Vec<i32> {
        let row: &'static [(&'static str, &'static str)] = Box::leak(settings.to_vec().into_boxed_slice());
        resolve_params(&PARAMS, Box::leak(Box::new([("Test", row)]))).remove(0).steps
    }

    fn play(settings: &[(&'static str, &'static str)], input: &Stereo) -> Stereo {
        run_effect::<ConsoleBus>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    /// Level of `hz` out of a mono sine at `amp`, in dB, after a quiet chain (no drive, no weight bias).
    fn gain(settings: &[(&'static str, &'static str)], hz: f64, amp: f32) -> f64 {
        let mut all: Vec<(&'static str, &'static str)> = vec![("drive", "0"), ("weight", "0"), ("crosstalk", "0"), ("hiss", "Off"), ("output", "0"), ("cal", "-12 dBFS")];
        let base = set(&mut all, settings);
        let input = Stereo::from_mono(sine(hz, amp, 96_000, RATE));
        let out = run_effect::<ConsoleBus>(RATE, &PARAMS, &base, &input, 256, None).l;
        20.0 * (level_at(&out[48_000..], hz, RATE) / f64::from(amp)).max(1e-9).log10()
    }

    fn set(all: &mut Vec<(&'static str, &'static str)>, settings: &[(&'static str, &'static str)]) -> Vec<i32> {
        for (id, v) in settings {
            match all.iter_mut().find(|s| s.0 == *id) {
                Some(slot) => slot.1 = v,
                None => all.push((id, v)),
            }
        }
        let row: &'static [(&'static str, &'static str)] = Box::leak(all.to_vec().into_boxed_slice());
        resolve_params(&PARAMS, Box::leak(Box::new([("Test", row)]))).remove(0).steps
    }

    /// Harmonic `k` of `hz` under the tone itself, in dB.
    fn harmonic(settings: &[(&'static str, &'static str)], hz: f64, amp: f32, k: usize) -> f64 {
        let out = play(settings, &Stereo::from_mono(sine(hz, amp, 96_000, RATE))).l;
        20.0 * (level_at(&out[48_000..], hz * k as f64, RATE) / level_at(&out[48_000..], hz, RATE)).max(1e-9).log10()
    }

    #[test]
    fn gate1_console_bus() {
        let profile = FxProfile { tail_s: 1.0, max_peak: 1.0, latency_48k: LATE as u32, click_limit: 1.5, presets: (12, 20), ..FxProfile::BASE };
        audit_effect::<ConsoleBus>("AQ Console Bus", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn silence_in_is_silence_out_even_with_hiss_on_and_after_the_music() {
        assert_eq!(PARAMS[P_HISS].start, 0, "hiss must be off when the effect opens");
        let quiet = play(&[("hiss", "On"), ("drive", "80"), ("weight", "80")], &Stereo::silence(48_000));
        assert!(quiet.peak() == 0.0, "silence in must stay exact silence even with hiss on: {}", quiet.peak());
        let mut input = Stereo::silence(4 * 48_000);
        for i in 0..24_000 {
            let v = 0.4 * (std::f32::consts::TAU * 440.0 * i as f32 / RATE).sin();
            input.l[i] = v;
            input.r[i] = -v;
        }
        let out = play(&[("hiss", "On"), ("drive", "30")], &input);
        assert!(out.peak() > 0.05, "the music itself must pass");
        let tail = out.l[24_000 + 90_000..].iter().chain(&out.r[24_000 + 90_000..]).fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(tail == 0.0, "after 1.9 s of silence nothing of the hiss may remain: {tail}");
        // While the sound plays the hiss is really there, at about -58 dBFS RMS.
        let burst = Stereo::from_mono(sine(1_000.0, 0.3, 96_000, RATE));
        let off = play(&[("hiss", "Off"), ("drive", "5"), ("weight", "0")], &burst);
        let on = play(&[("hiss", "On"), ("drive", "5"), ("weight", "0")], &burst);
        let diff: Vec<f32> = on.l[24_000..].iter().zip(&off.l[24_000..]).map(|(a, b)| a - b).collect();
        let db = 20.0 * rms(&diff[48_000..]).max(1e-12).log10();
        assert!((-64.0..=-52.0).contains(&db), "hiss while playing should read about -58 dBFS, read {db:.1}");
        assert_eq!(on.l[0], 0.0, "a sine starting at zero has no hiss on the very first sample");
    }

    #[test]
    fn crosstalk_is_measured_in_decibels() {
        for (pct, want) in [("0", None), ("25", Some(-45.0)), ("50", Some(-30.0)), ("100", Some(0.0))] {
            let input = Stereo { l: sine(1_000.0, 0.05, 48_000, RATE), r: vec![0.0; 48_000] };
            let out = play(&[("drive", "0"), ("weight", "0"), ("crosstalk", pct), ("output", "0"), ("cal", "-12 dBFS")], &input);
            let l = level_at(&out.l[24_000..], 1_000.0, RATE);
            let r = level_at(&out.r[24_000..], 1_000.0, RATE);
            match want {
                None => assert!(r < 1e-9, "crosstalk {pct}%: right must be silent, got {r:.3e}"),
                Some(db) => {
                    let got = 20.0 * (r / l).max(1e-12).log10();
                    assert!((got - db).abs() < 0.3, "crosstalk {pct}%: right reads {got:.2} dB, want {db:.1}");
                }
            }
        }
        // At 100 % the two channels are summed to mono: an opposite-phase pair cancels exactly.
        let anti = Stereo { l: sine(500.0, 0.1, 48_000, RATE), r: sine(500.0, 0.1, 48_000, RATE).iter().map(|v| -v).collect() };
        let out = play(&[("drive", "0"), ("weight", "0"), ("crosstalk", "100")], &anti);
        assert!(rms(&out.l[24_000..]) < 1e-5, "full crosstalk sums the channels: {}", rms(&out.l[24_000..]));
    }

    #[test]
    fn transformer_weight_lifts_the_lows_and_keeps_the_middle() {
        let low0 = gain(&[("weight", "0")], 30.0, 0.04);
        let low100 = gain(&[("weight", "100")], 30.0, 0.04);
        let mid100 = gain(&[("weight", "100")], 1_000.0, 0.04);
        let high100 = gain(&[("weight", "100")], 15_000.0, 0.03);
        let high0 = gain(&[("weight", "0")], 15_000.0, 0.03);
        // The off-centre bias that makes the even harmonics also lowers the small-signal slope by sech²(b).
        let bias_gain = 20.0 * (1.0 - (BIAS_MAX as f64).tanh().powi(2)).log10();
        assert!((low100 - low0 - (2.5 + bias_gain)).abs() < 0.3, "weight 100 lifts 30 Hz by {:.2} dB over weight 0, want {:.2}", low100 - low0, 2.5 + bias_gain);
        assert!((mid100 - bias_gain).abs() < 0.15, "weight 100 leaves 1 kHz at the bias slope: {mid100:.2} dB, want {bias_gain:.2}");
        assert!((high100 - high0 - (-1.2 + bias_gain)).abs() < 0.3, "weight 100 drops 15 kHz by {:.2} dB, want {:.2}", high100 - high0, -1.2 + bias_gain);
        // And the transformer core adds the even harmonic that the symmetric stage cannot make.
        let even0 = harmonic(&[("weight", "0"), ("drive", "40")], 500.0, 0.2, 2);
        let even100 = harmonic(&[("weight", "100"), ("drive", "40")], 500.0, 0.2, 2);
        assert!(even100 > even0 + 18.0, "weight must add even harmonics: {even0:.1} -> {even100:.1} dB");
        assert!(even100 > -38.0, "even harmonic should be audible: {even100:.1} dB");
    }

    #[test]
    fn drive_and_calibration_push_the_stage_into_saturation() {
        let soft = harmonic(&[("drive", "0"), ("weight", "0")], 1_000.0, 0.25, 3);
        let hard = harmonic(&[("drive", "100"), ("weight", "0")], 1_000.0, 0.25, 3);
        assert!(hard > soft + 20.0, "drive must add odd harmonics: {soft:.1} -> {hard:.1} dB");
        assert!(hard > -25.0, "at full drive the third harmonic is clearly audible: {hard:.1} dB");
        let level = |d: &'static str| {
            let out = play(&[("drive", d), ("weight", "0")], &Stereo::from_mono(sine(1_000.0, 0.25, 48_000, RATE))).l;
            20.0 * (level_at(&out[24_000..], 1_000.0, RATE) / 0.25).log10()
        };
        assert!(level("100") < level("0") - 3.0, "saturation compresses the loud tone: {:.2} vs {:.2} dB", level("100"), level("0"));
        // Calibration: -18 dBFS makes the same signal hotter than -12, which is hotter than -6.
        let h = |cal: &'static str| harmonic(&[("drive", "40"), ("weight", "0"), ("cal", cal)], 1_000.0, 0.25, 3);
        let (a, b, c) = (h("-18 dBFS"), h("-12 dBFS"), h("-6 dBFS"));
        assert!(a > b + 5.0 && b > c + 5.0, "calibration order wrong: {a:.1} / {b:.1} / {c:.1} dB");
    }

    #[test]
    fn output_trim_scales_and_the_ceiling_holds() {
        let g0 = gain(&[], 1_000.0, 0.02);
        assert!(g0.abs() < 0.15, "the quiet chain is unity at 1 kHz: {g0:.2} dB");
        let up = gain(&[("output", "6")], 1_000.0, 0.02);
        assert!((up - 6.0).abs() < 0.2, "output +6 dB reads {up:.2}");
        let down = gain(&[("output", "-12")], 1_000.0, 0.02);
        assert!((down + 12.0).abs() < 0.2, "output -12 dB reads {down:.2}");
        let music = song(RATE, 48_000);
        for settings in [
            &[("drive", "100"), ("weight", "100"), ("crosstalk", "100"), ("output", "6"), ("cal", "-18 dBFS")][..],
        ] {
            let out = play(settings, &music);
            assert!(out.iter().all(f32::is_finite));
            assert!(out.peak() <= CEIL + 1e-4, "peak {}", out.peak());
        }
        // A loud input with the hottest settings never passes full scale.
        let hot = Stereo::from_mono((0..48_000).map(|i| 2.5 * (std::f32::consts::TAU * 300.0 * i as f32 / RATE).sin()).collect());
        let out = play(&[("drive", "100"), ("weight", "100"), ("crosstalk", "100"), ("output", "6"), ("cal", "-18 dBFS")], &hot);
        assert!(out.iter().all(f32::is_finite) && out.peak() <= CEIL + 1e-4, "peak {}", out.peak());
    }

    #[test]
    fn the_meter_reads_the_real_signal() {
        struct Heard(std::sync::Mutex<[f32; 2]>);
        impl aq_suite::core::TelemetrySink for Heard {
            fn meter(&self, _: f32, _: f32) {}
            fn readout(&self, slot: usize, value: f32) {
                if slot == readout::EXTRA_1 { self.0.lock().unwrap()[0] = value; }
                if slot == readout::EXTRA_2 { self.0.lock().unwrap()[1] = value; }
            }
        }
        let heard = Heard(std::sync::Mutex::default());
        let input = Stereo::from_mono(sine(1_000.0, 0.4, 48_000, RATE));
        let steps = steps(&[("drive", "0"), ("weight", "0"), ("crosstalk", "0"), ("output", "0")]);
        let out = run_effect_ctx::<ConsoleBus>(RATE, &PARAMS, &steps, &input, 128, None, &heard, 120.0, None, &[]);
        let measured = 20.0 * input.l[47_872..].iter().fold(0f32, |m, v| m.max(v.abs())).max(1e-9).log10();
        let shown = heard.0.lock().unwrap()[0];
        assert!((shown - measured).abs() < 2.5, "input meter {shown:.1} vs real block peak {measured:.1} dBFS");
        let real_out = 20.0 * out.l[47_872..].iter().fold(0f32, |m, v| m.max(v.abs())).max(1e-9).log10();
        let shown_out = heard.0.lock().unwrap()[1];
        assert!((shown_out - real_out).abs() < 2.5, "output meter {shown_out:.1} vs real block peak {real_out:.1} dBFS");
        assert!(shown_out < shown, "the meter must show the sound is quieter than the input: {shown_out:.1} vs {shown:.1}");
    }

    #[test]
    fn presets_sound_different_on_a_song() {
        let music = song(RATE, 96_000);
        let mut outs = Vec::new();
        for (name, changes) in PRESETS {
            let leaked: &'static [(&str, &str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let out = play(leaked, &music);
            assert!(out.iter().all(|x| x.is_finite()), "{name} made a non-finite sample");
            assert!(out.peak() <= CEIL + 1e-4, "{name}: peak {}", out.peak());
            outs.push((name, out));
        }
        for i in 0..outs.len() {
            for j in i + 1..outs.len() {
                let d = null_db(&outs[i].1.l, &outs[j].1.l).max(null_db(&outs[i].1.r, &outs[j].1.r));
                assert!(d > -30.0, "{} and {} sound too alike ({d:.1} dB)", outs[i].0, outs[j].0);
            }
        }
    }

    #[test]
    fn bypass_and_latency_are_clean() {
        assert!(aq_suite::runtime::audit_bypass::<Plugin>().is_ok());
        assert_eq!(ConsoleBus::new(RATE).latency(), LATE as u32);
    }

    #[test]
    fn high_notes_do_not_fold_back() {
        for p in aq_suite::presets::resolve(Plugin::SPEC.def, PRESETS) {
            for hz in [5_001.0, 7_001.0, 9_001.0] {
                let out = run_effect::<ConsoleBus>(RATE, &PARAMS, &p.steps, &Stereo::from_mono(sine(hz, 0.5, 72_000, RATE)), 256, None).l;
                let db = aq_suite::audit::folded_db(&out[24_000..], hz, RATE);
                assert!(db < if p.name.contains("Hiss") { -50.0 } else { -60.0 }, "{}: {hz} Hz comes back {db:.1} dB below itself where it does not belong", p.name);
            }
        }
    }

    #[test]
    fn every_handle_of_the_picture_moves_what_it_says() {
        aq_suite::picture::proof::<Plugin>(grips);
    }
}
