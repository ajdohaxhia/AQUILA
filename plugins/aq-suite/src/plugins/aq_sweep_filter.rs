// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Sweep Filter: an analog-style resonant filter whose cutoff is walked by an LFO, a step pattern and a
//! follower of the input, with a two-stage low-pass and a drive stage before it. With Sync the walk is tied to the
//! place in the song: a cycle is four, two, one, two thirds, half or a quarter of a beat.
//!
//! Model: a trapezoidal state-variable filter (A. Simper, "Linear and non-linear digital filter design", 2000; the
//! zero-delay-feedback SVF in `aq-dsp`) with cutoff prewarped by `tan(π f / fs)`, so its low-pass, high-pass and
//! band-pass are -3 dB at the cutoff at Resonance 0 (Q = 0.707) and the band-pass peak is Q at the cutoff.
//! Resonance maps Q = 0.707 × 2^(4.4 × Resonance/100), from 0.707 to 14.9 (the band peak reads -3.0 dB to +23.5 dB
//! at the cutoff). Mode chooses the output: LP is one stage, LP 24 feeds the second identical stage (-6.0 dB at the
//! cutoff), BP and HP and Notch come from the first stage; the four outputs of the same filter are computed together
//! and the mode change is a 15 ms crossfade, so it does not click.
//! The cutoff is `base · 2^(3 × Sweep/100 × pattern + 2 × Env/100 × follower)`, clamped to 40 Hz..0.45 fs:
//! the pattern runs from -1 to +1 (Sine, Triangle, Saw Up, Saw Down, Square, or eight fixed steps
//! 0.9 0.2 0.7 -0.1 0.5 -0.6 0.8 0.0), and the follower is the input's peak through a 5 ms attack and 80 ms release,
//! normalised at 0.35. The cutoff glides with a 3 ms one-pole, so a square or a step pattern is bent rather than
//! cut. Drive is `y = tanh(g x) / g` before the filter with g = 10^(18 · Drive/100 / 20) − 1: exactly clean at
//! Drive 0 (g = 0, y = x) and about +17 dB of drive at Drive 100, so odd harmonics rise with the control and the
//! output never exceeds its input; Output trims the result and a soft knee at 0.85 keeps everything below full
//! scale. The drive in front of the filter runs at four times the rate of the song, so that its harmonics do not fold
//! back into the highs: that is the 20 samples of latency. The filter itself is causal and has no look-ahead.
//!
//! Sources: A. Simper, "Linear and non-linear digital filter design", 2000 (trapezoidal SVF); V. Välimäki and T.
//! Huovilainen, "Oscillator and filter algorithms for virtual analog synthesis", Computer Music Journal, 2006;
//! U. Zölzer (ed.), "DAFX: Digital Audio Effects", 2nd ed., Wiley, 2011; R. Bristow-Johnson, "Cookbook formulae for
//! audio EQ biquad filter coefficients", 1994, for the response shapes used by the picture.
//!
//! The picture is the filter as it stands this moment, over the sound that comes out of it, and behind it the way the
//! cutoff goes: as far as Sweep takes it. One handle for Cutoff and Resonance.

use aq_dsp::color::{OversampleFactor, Oversampler};
use aq_dsp::filter::{Svf, SvfParams};
use aq_dsp::math::{flush, sanitize, soft_limit};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx, readout};
use aq_suite::graph::{Analyzer, Graph};
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::control::{decibels, hertz, names, percent, Scale};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Rect};

const P_MODE: usize = 1;
const P_CUTOFF: usize = 2;
const P_RES: usize = 3;
const P_SWEEP: usize = 4;
const P_RATE: usize = 5;
const P_SYNC: usize = 6;
const P_PATTERN: usize = 7;
const P_ENV: usize = 8;
const P_DRIVE: usize = 9;
const P_OUTPUT: usize = 10;

pub const PARAMS: [Param; 11] = [
    power("bypass"),
    names("mode", "Mode", &["LP", "LP 24", "BP", "HP", "Notch"], 0),
    hertz("cutoff", "Cutoff", 80.0, 8_000.0, 300), // 800 Hz
    percent("resonance", "Resonance", 0, 100, 30),
    percent("sweep", "Sweep", 0, 100, 55),
    // 0.05-20 Hz in 0.05 Hz steps with two decimals: every step reads back losslessly ("1.30 Hz").
    Param { id: "rate", name: "Rate", scale: aq_ui::Scale::Even { min: 0.05, max: 20.0, steps: 399, digits: 2, unit: " Hz", low: "" }, start: 25 }, // 1.30 Hz
    names("sync", "Sync", &["Free", "1/1", "1/2", "1/4", "1/4T", "1/8", "1/16"], 0),
    names("pattern", "Pattern", &["Sine", "Triangle", "Saw Up", "Saw Down", "Square", "Steps"], 0),
    percent("env", "Env", 0, 100, 25),
    percent("drive", "Drive", 0, 100, 10),
    decibels("output", "Output", -12, 6, 0),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::EqCurve)
    .with_title("FILTER")
    .with_columns(5)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Sweep Filter",
    short: "Sweep Filter",
    about: "Analog-style sweeping filter with envelope follower, LFO and step pattern, dual filter modes and drive",
    category: "Filter",
    family: Modulation,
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
    ("Open Sweep", &[("cutoff", "8 kHz"), ("resonance", "5"), ("sweep", "0"), ("env", "0"), ("drive", "0"), ("output", "0")]),
    ("Slow Lowpass", &[("cutoff", "600 Hz"), ("sweep", "40"), ("rate", "0.30"), ("pattern", "Sine"), ("resonance", "35"), ("env", "20"), ("drive", "5")]),
    ("Quarter Sweep", &[("cutoff", "700 Hz"), ("sweep", "65"), ("sync", "1/4"), ("pattern", "Triangle"), ("resonance", "45"), ("env", "25"), ("drive", "8")]),
    ("Saw Down Fast", &[("cutoff", "1.2 kHz"), ("sweep", "80"), ("sync", "1/8"), ("pattern", "Saw Down"), ("resonance", "50"), ("env", "15"), ("drive", "10"), ("output", "-3")]),
    ("Acid Steps", &[("cutoff", "400 Hz"), ("sweep", "75"), ("sync", "1/16"), ("pattern", "Steps"), ("resonance", "75"), ("env", "30"), ("drive", "20"), ("output", "-2")]),
    ("Bandpass Sweep", &[("mode", "BP"), ("cutoff", "900 Hz"), ("sweep", "70"), ("sync", "1/4"), ("pattern", "Triangle"), ("resonance", "55"), ("env", "10"), ("drive", "5"), ("output", "-2.5")]),
    ("Highpass Rise", &[("mode", "HP"), ("cutoff", "500 Hz"), ("sweep", "60"), ("rate", "0.45"), ("pattern", "Saw Up"), ("resonance", "40"), ("env", "20"), ("drive", "5"), ("output", "-2.5")]),
    ("Notch Wobble", &[("mode", "Notch"), ("cutoff", "1 kHz"), ("sweep", "50"), ("sync", "1/2"), ("pattern", "Sine"), ("resonance", "60"), ("env", "0"), ("drive", "0"), ("output", "2")]),
    ("Dual Sweep", &[("mode", "LP 24"), ("cutoff", "1.5 kHz"), ("sweep", "60"), ("rate", "0.70"), ("pattern", "Sine"), ("resonance", "30"), ("env", "15"), ("drive", "8"), ("output", "-3.5")]),
    ("Env Follower", &[("cutoff", "300 Hz"), ("sweep", "0"), ("env", "100"), ("resonance", "35"), ("drive", "10"), ("output", "1.2")]),
    ("Square Pulse", &[("cutoff", "800 Hz"), ("sweep", "55"), ("sync", "1/4T"), ("pattern", "Square"), ("resonance", "50"), ("env", "0"), ("drive", "8"), ("output", "-4.5")]),
    ("Fast Wah", &[("cutoff", "1 kHz"), ("sweep", "75"), ("rate", "5.00"), ("pattern", "Triangle"), ("resonance", "55"), ("env", "25"), ("drive", "8"), ("output", "-4")]),
    ("Slow Drift", &[("cutoff", "1.8 kHz"), ("sweep", "50"), ("rate", "0.20"), ("pattern", "Saw Down"), ("resonance", "30"), ("env", "10"), ("drive", "5"), ("output", "0")]),
    ("Radio Band", &[("mode", "BP"), ("cutoff", "1.5 kHz"), ("sweep", "35"), ("rate", "1.5"), ("pattern", "Sine"), ("resonance", "60"), ("env", "30"), ("drive", "12"), ("output", "-3")]),
    ("Triplet Filters", &[("cutoff", "600 Hz"), ("sweep", "70"), ("sync", "1/4T"), ("pattern", "Saw Up"), ("resonance", "45"), ("env", "15"), ("drive", "10")]),
    ("Eighth Steps", &[("mode", "BP"), ("cutoff", "500 Hz"), ("sweep", "80"), ("sync", "1/8"), ("pattern", "Steps"), ("resonance", "60"), ("env", "10"), ("drive", "15"), ("output", "-1")]),
];

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;
const CYCLE: [f64; 7] = [0.0, 4.0, 2.0, 1.0, 2.0 / 3.0, 0.5, 0.25];
const STEPS: [f32; 8] = [0.9, 0.2, 0.7, -0.1, 0.5, -0.6, 0.8, 0.0];
const SWEEP_OCT: f32 = 3.0;
const ENV_OCT: f32 = 2.0;
const ENV_REF: f32 = 0.35;
const DRIVE_DB: f32 = 18.0;
/// What the faster drive takes, in samples: 0.42 ms at 48 kHz.
const LATE: usize = 20;
const Q_MIN: f32 = std::f32::consts::FRAC_1_SQRT_2;
const Q_RANGE: f32 = 4.4;
const KNEE: f32 = 0.85;
const CEIL: f32 = 0.995;
const SHOW_RATE: f32 = 48_000.0;
const GRAPH_TOP: f32 = 24.0;

fn q_of(res: f32) -> f32 {
    Q_MIN * 2f32.powf(Q_RANGE * res.clamp(0.0, 100.0) / 100.0)
}

fn pattern_at(pattern: i32, phase: f32) -> f32 {
    let p = phase.rem_euclid(1.0);
    match pattern {
        1 => 4.0 * (p - 0.5).abs() - 1.0,
        2 => 2.0 * p - 1.0,
        3 => 1.0 - 2.0 * p,
        4 => if p < 0.5 { 1.0 } else { -1.0 },
        5 => STEPS[((p * 8.0).floor() as usize).min(7)],
        _ => (std::f32::consts::TAU * p).sin(),
    }
}

/// The analog SVF response used by the picture: LP, LP24, BP, HP, Notch in dB at `hz`.
fn response_db(mode: i32, cutoff: f32, res: f32, hz: f32) -> f32 {
    let fc = cutoff.clamp(20.0, 24_000.0);
    let q = q_of(res);
    let r = hz / fc;
    let den = ((1.0 - r * r).powi(2) + (r / q).powi(2)).sqrt().max(1e-12);
    let mag = match mode {
        0 => 1.0 / den,
        1 => 1.0 / (den * den),
        2 => r / den,
        3 => r * r / den,
        _ => (1.0 - r * r).abs() / den,
    };
    (20.0 * mag.max(1e-12).log10()) as f32
}

pub struct SweepFilter {
    rate: f32,
    over: Oversampler,
    svf: [[Svf; 2]; 2],
    analyzer: Analyzer,
    mode: [f32; 5],
    mode_to: [f32; 5],
    cutoff: f32,
    cutoff_now: f32,
    res: f32,
    sweep: f32,
    rate_hz: f32,
    env_amt: f32,
    drive: f32,
    gain: f32,
    output: f32,
    gain_out: f32,
    phase: f32,
    env: f32,
    pattern: i32,
    fresh: bool,
    since: usize,
}

impl SweepFilter {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (0.015 * self.rate)).exp() };
        let to = |now: &mut f32, want: f32| *now += (want - *now) * glide;
        to(&mut self.cutoff, p.f(P_CUTOFF));
        to(&mut self.res, p.f(P_RES));
        to(&mut self.sweep, p.f(P_SWEEP));
        to(&mut self.rate_hz, p.f(P_RATE));
        to(&mut self.env_amt, p.f(P_ENV));
        to(&mut self.drive, p.f(P_DRIVE));
        to(&mut self.output, p.f(P_OUTPUT));
        to(&mut self.gain_out, 10f32.powf(self.output / 20.0));
        // g = 0 at Drive 0 (exact bypass of the drive stage) and 10^(18/20) - 1 at Drive 100.
        to(&mut self.gain, 10f32.powf(DRIVE_DB * self.drive / 100.0 / 20.0) - 1.0);
        self.pattern = p.i(P_PATTERN).clamp(0, 5);
        let m = p.i(P_MODE).clamp(0, 4) as usize;
        self.mode_to = std::array::from_fn(|k| if k == m { 1.0 } else { 0.0 });
        for (now, want) in self.mode.iter_mut().zip(&self.mode_to) {
            *now += (*want - *now) * glide;
        }
        self.fresh = false;
    }
}

impl AqEffect for SweepFilter {
    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1.0 { rate } else { 48_000.0 };
        SweepFilter {
            rate,
            over: Oversampler::with_half_taps(OversampleFactor::X4, 2, LATE),
            svf: [[Svf::new(), Svf::new()], [Svf::new(), Svf::new()]],
            analyzer: Analyzer::new(rate),
            mode: [1.0, 0.0, 0.0, 0.0, 0.0],
            mode_to: [1.0, 0.0, 0.0, 0.0, 0.0],
            cutoff: 800.0,
            cutoff_now: 800.0,
            res: 30.0,
            sweep: 55.0,
            rate_hz: 1.0,
            env_amt: 25.0,
            drive: 10.0,
            gain: 10f32.powf(DRIVE_DB * 0.10 / 20.0) - 1.0,
            output: 0.0,
            gain_out: 1.0,
            phase: 0.0,
            env: 0.0,
            pattern: 0,
            fresh: true,
            since: 0,
        }
    }

    fn reset(&mut self) {
        for c in &mut self.svf {
            c[0].reset();
            c[1].reset();
        }
        self.over.reset();
        self.analyzer.clear();
        self.phase = 0.0;
        self.env = 0.0;
        self.cutoff_now = self.cutoff;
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
        let rel = 1.0 - (-1.0 / (0.080 * rate)).exp();
        let cut_k = 1.0 - (-1.0 / (0.003 * rate)).exp();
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
                _ => self.phase = (self.phase + self.rate_hz / rate).fract(),
            }
            let xl = sanitize(left[i]);
            let xr = sanitize(right[i]);
            let loud = xl.abs().max(xr.abs());
            self.env += (loud - self.env) * if loud > self.env { atk } else { rel };
            let env_n = (self.env / ENV_REF).clamp(0.0, 1.0);
            let lfo = pattern_at(self.pattern, self.phase);
            let target_cut = (self.cutoff * 2f32.powf(SWEEP_OCT * self.sweep / 100.0 * lfo + ENV_OCT * self.env_amt / 100.0 * env_n)).clamp(40.0, 0.45 * rate);
            self.cutoff_now += (target_cut - self.cutoff_now) * cut_k;
            let q = q_of(self.res);
            let params = SvfParams::new(rate, self.cutoff_now, q);
            let g = self.gain;
            let w = self.mode;
            let (mut a, mut b) = self.over.process_stereo(xl, xr, |v| if g < 1e-5 { v } else { (g * v).tanh() / g });
            for (c, y) in [&mut a, &mut b].into_iter().enumerate() {
                let o1 = self.svf[c][0].process_with(*y, &params);
                let o2 = self.svf[c][1].process_with(o1.low, &params);
                *y = w[0] * o1.low + w[1] * o2.low + w[2] * o1.band + w[3] * o1.high + w[4] * o1.notch;
                *y = flush(soft_limit(*y * self.gain_out, KNEE, CEIL));
            }
            left[i] = a;
            right[i] = b;
        }
        self.analyzer.listen(&left[..n], &right[..n], cx.telemetry);
        cx.telemetry.readout(readout::EXTRA_1, self.phase);
        cx.telemetry.readout(readout::EXTRA_2, self.cutoff_now);
        let _ = tau;
    }
}

// ------------------------------------------------------------------------------------------------------- the window

fn place(r: Rect) -> Graph { Graph { r: Rect::new(r.x + 8.0, r.y + 6.0, r.w - 16.0, r.h - 12.0), top: GRAPH_TOP } }

fn q_db(res: f32) -> f32 { 20.0 * q_of(res).log10() }

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let g = place(r);
    vec![Grip::both(Way::ratio("cutoff", (g.x(80.0), 80.0), (g.x(8_000.0), 8_000.0)), Way::new("resonance", (g.y(q_db(0.0)), 0.0), (g.y(q_db(100.0)), 100.0)), v)]
}

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

fn draw(p: &mut AqPaint) {
    let (r, g) = (p.plot, place(p.plot));
    let all = grips(r, &|id| p.value(id));
    let (mode, cutoff, res, sweep) = (p.value("mode").round() as i32, p.value("cutoff"), p.value("resonance"), p.value("sweep") / 100.0);
    let now = p.telemetry.extra_readout(1).filter(|v| *v > 20.0).unwrap_or(cutoff);
    g.paper(p);
    if sweep > 0.0 {
        let (a, b) = (g.x(cutoff * 2f32.powf(-SWEEP_OCT * sweep)), g.x(cutoff * 2f32.powf(SWEEP_OCT * sweep)));
        p.c.fill_rect(Rect::new(a, g.r.y, b - a, g.r.h), p.ink(p.accent).with_alpha(16));
        for x in [a, b] { p.c.line(x, g.r.y, x, g.r.bottom(), 1.0, p.ink(p.accent).with_alpha(70)); }
    }
    g.curve(p, &|hz| response_db(mode, cutoff, res, hz), 1.2, picture::clear(0xffffff, 0.22), 0);
    g.curve(p, &|hz| response_db(mode, now, res, hz), 2.4, p.ink(p.accent), 34);
    let (x, y) = (g.x(now), g.y(response_db(mode, now, res, now)));
    picture::glow(p.c, x, y, 18.0, p.ink(p.secondary).with_alpha(130));
    p.c.fill_circle(x, y, 3.2, p.ink(p.secondary));
    picture::hold(p, &all);
    picture::asleep(p);
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-sweep-filter";
    const VST3_ID: [u8; 16] = [0xf3, 0xc7, 0x5d, 0x8f, 0x20, 0x9e, 0x3b, 0x35, 0x5d, 0xae, 0xf0, 0x74, 0x5f, 0x65, 0x70, 0xe6];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Filter,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Filter,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = SweepFilter;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, max_step, null_db, sine, song, Stereo};
    use aq_suite::bench::run_effect;
    use aq_suite::core::{NoTelemetry, ParamView, ProcessCtx, TelemetrySink};
    use aq_suite::gate1::{audit_effect, FxProfile};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;

    fn steps(settings: &[(&'static str, &'static str)]) -> Vec<i32> {
        let row: &'static [(&'static str, &'static str)] = Box::leak(settings.to_vec().into_boxed_slice());
        resolve_params(&PARAMS, Box::leak(Box::new([("Test", row)]))).remove(0).steps
    }

    fn play(settings: &[(&'static str, &'static str)], input: &Stereo) -> Stereo {
        run_effect::<SweepFilter>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    fn quiet(extra: &[(&'static str, &'static str)]) -> Vec<i32> {
        let mut all: Vec<(&'static str, &'static str)> = vec![
            ("mode", "LP"), ("cutoff", "1 kHz"), ("resonance", "0"), ("sweep", "0"), ("rate", "1.00"), ("sync", "Free"), ("pattern", "Sine"), ("env", "0"), ("drive", "0"), ("output", "0"),
        ];
        for (id, v) in extra {
            match all.iter_mut().find(|s| s.0 == *id) {
                Some(slot) => slot.1 = v,
                None => all.push((id, v)),
            }
        }
        let row: &'static [(&'static str, &'static str)] = Box::leak(all.into_boxed_slice());
        resolve_params(&PARAMS, Box::leak(Box::new([("Test", row)]))).remove(0).steps
    }

    fn gain(extra: &[(&'static str, &'static str)], hz: f64, amp: f32) -> f64 {
        let st = quiet(extra);
        let input = Stereo::from_mono(sine(hz, amp, 96_000, RATE));
        let out = run_effect::<SweepFilter>(RATE, &PARAMS, &st, &input, 256, None).l;
        20.0 * (level_at(&out[48_000..], hz, RATE) / f64::from(amp)).max(1e-9).log10()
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
    fn gate1_sweep_filter() {
        // The SVF is causal and starts at the first sample (the declared latency is the drive's); its impulse peak sits
        // later because a resonant low-pass rings (about 13 samples at the default 800 Hz / Q 1.7). The sweep also moves
        // the cutoff while a stopped song is being probed, so this is a "wavers" profile: the onset, not the ringing peak,
        // is the delay.
        let profile = FxProfile { tail_s: 0.5, max_peak: 1.5, latency_48k: LATE as u32, wavers: true, click_limit: 1.5, presets: (12, 20), song: Some(120.0), ..FxProfile::BASE };
        audit_effect::<SweepFilter>("AQ Sweep Filter", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn a_driven_high_note_does_not_fold_back() {
        for drive in ["40", "100"] {
            let open = steps(&[("mode", "HP"), ("cutoff", "80 Hz"), ("resonance", "0"), ("sweep", "0"), ("env", "0"), ("drive", drive)]);
            for hz in [5_001.0, 7_001.0, 9_001.0] {
                let out = run_effect::<SweepFilter>(RATE, &PARAMS, &open, &Stereo::from_mono(sine(hz, 0.5, 72_000, RATE)), 256, None).l;
                let db = aq_suite::audit::folded_db(&out[24_000..], hz, RATE);
                assert!(db < -60.0, "drive {drive}: {hz} Hz comes back {db:.1} dB below itself where it does not belong");
            }
        }
    }

    #[test]
    fn cutoff_and_modes_are_the_measured_filter_response() {
        // LP at 1 kHz, Resonance 0: -3.0 dB at the cutoff and flat below.
        let lp = gain(&[("cutoff", "1 kHz"), ("mode", "LP")], 1_000.0, 0.02);
        assert!((lp + 3.01).abs() < 0.3, "LP at cutoff reads {lp:.2} dB, want -3.0");
        assert!(gain(&[("cutoff", "1 kHz"), ("mode", "LP")], 100.0, 0.02).abs() < 0.15);
        let lp24 = gain(&[("cutoff", "1 kHz"), ("mode", "LP 24")], 1_000.0, 0.02);
        assert!((lp24 + 6.02).abs() < 0.35, "LP 24 at cutoff reads {lp24:.2} dB, want -6.0");
        let hp = gain(&[("cutoff", "1 kHz"), ("mode", "HP")], 1_000.0, 0.02);
        assert!((hp + 3.01).abs() < 0.3, "HP at cutoff reads {hp:.2} dB, want -3.0");
        assert!(gain(&[("cutoff", "1 kHz"), ("mode", "HP")], 100.0, 0.02) < -30.0);
        let notch = gain(&[("cutoff", "1 kHz"), ("mode", "Notch")], 1_000.0, 0.02);
        assert!(notch < -40.0, "Notch at cutoff must dive: {notch:.1} dB");
        assert!(gain(&[("cutoff", "1 kHz"), ("mode", "Notch")], 100.0, 0.02).abs() < 0.3);
        assert!(gain(&[("cutoff", "1 kHz"), ("mode", "Notch")], 10_000.0, 0.02).abs() < 0.3);
        // The cutoff moves the corner: 2 kHz halves the gain at 2 kHz differently from 500 Hz.
        let at2k_2k = gain(&[("cutoff", "2 kHz")], 2_000.0, 0.02);
        let at2k_500 = gain(&[("cutoff", "500 Hz")], 2_000.0, 0.02);
        assert!((at2k_2k + 3.01).abs() < 0.3, "2 kHz cutoff at 2 kHz: {at2k_2k:.2}");
        assert!(at2k_500 < -20.0, "500 Hz cutoff at 2 kHz must be far down: {at2k_500:.2}");
    }

    #[test]
    fn resonance_is_q_and_drive_adds_odd_harmonics() {
        for res in [50.0f32, 100.0] {
            let text: &'static str = Box::leak(format!("{res:.0}").into_boxed_str());
            let want = 20.0 * f64::from(q_of(res)).log10();
            let got = gain(&[("mode", "BP"), ("resonance", text)], 1_000.0, 0.02);
            assert!((got - want).abs() < 0.3, "BP peak at resonance {res}: measured {got:.2} dB, want Q = {want:.2} dB");
        }
        assert!(q_of(100.0) > 14.0 && q_of(0.0) < 0.71);
        // Drive: third harmonic grows and the fundamental compresses.
        let harm = |drive: &'static str| -> (f64, f64) {
            let st = quiet(&[("mode", "LP"), ("cutoff", "8 kHz"), ("drive", drive)]);
            let out = run_effect::<SweepFilter>(RATE, &PARAMS, &st, &Stereo::from_mono(sine(1_000.0, 0.2, 96_000, RATE)), 256, None).l;
            let f = level_at(&out[48_000..], 1_000.0, RATE);
            let h3 = level_at(&out[48_000..], 3_000.0, RATE);
            (20.0 * f.max(1e-9).log10(), 20.0 * (h3 / f).max(1e-9).log10())
        };
        let (f0, h0) = harm("0");
        let (f1, h1) = harm("100");
        assert!(h1 > h0 + 12.0, "drive must add odd harmonics: {h0:.1} -> {h1:.1} dB");
        assert!(f1 < f0 - 2.0, "drive must compress the fundamental: {f0:.1} -> {f1:.1} dB");
    }

    #[test]
    fn the_envelope_follower_opens_the_filter_while_it_is_loud() {
        let st = quiet(&[("mode", "LP"), ("cutoff", "300 Hz"), ("resonance", "20"), ("sweep", "0"), ("env", "100")]);
        let measure = |amp: f32| -> f64 {
            let input = Stereo::from_mono(sine(4_000.0, amp, 96_000, RATE));
            let out = run_effect::<SweepFilter>(RATE, &PARAMS, &st, &input, 256, None).l;
            20.0 * (level_at(&out[48_000..], 4_000.0, RATE) / f64::from(amp)).max(1e-9).log10()
        };
        let (loud, soft) = (measure(0.4), measure(0.008));
        assert!(loud > soft + 12.0, "a loud input must open the cutoff: loud {loud:.1} dB, quiet {soft:.1} dB at 4 kHz");
        // With Env 0 the same two levels see the same cutoff.
        let st = quiet(&[("cutoff", "300 Hz"), ("env", "0")]);
        let measure = |amp: f32| -> f64 {
            let input = Stereo::from_mono(sine(4_000.0, amp, 96_000, RATE));
            let out = run_effect::<SweepFilter>(RATE, &PARAMS, &st, &input, 256, None).l;
            level_at(&out[48_000..], 4_000.0, RATE) / f64::from(amp)
        };
        let (a, b) = (measure(0.4), measure(0.008));
        assert!((20.0 * (a / b).log10()).abs() < 0.2, "Env 0 must not depend on level: {:.2} dB", 20.0 * (a / b).log10());
    }

    /// Hold the song at `beats` for `samples` one-sample blocks, letting the cutoff settle at that place; returns
    /// (phase, cutoff).
    fn at_place(st: &[i32], beats: f64, samples: usize) -> (f32, f32) {
        let mut fx = SweepFilter::new(RATE);
        fx.prepare(RATE);
        fx.reset();
        let heard = Heard::default();
        let mut l = vec![0.05f32; 1];
        let mut r = vec![0.05f32; 1];
        for k in 0..samples {
            let params = ParamView { steps: st, defs: &PARAMS };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: Some(beats), hq: false, sidechain: None, midi: &[], telemetry: &heard, sample: k as u64 };
            fx.process(&mut l, &mut r, &mut cx);
        }
        let v = *heard.0.lock().unwrap();
        (v[0], v[1])
    }

    #[test]
    fn sync_walks_the_cutoff_at_the_place_in_the_song() {
        // Raw phase follows the place exactly: same place, same phase; advancing a quarter cycle adds a quarter.
        let st = steps(&[("sync", "1/4"), ("pattern", "Saw Up"), ("sweep", "100"), ("env", "0"), ("cutoff", "800 Hz")]);
        let mut fx = SweepFilter::new(RATE);
        fx.prepare(RATE);
        fx.reset();
        let heard = Heard::default();
        let mut l = vec![0.05f32; 1];
        let mut r = vec![0.05f32; 1];
        let mut read = |fx: &mut SweepFilter, beats: f64, heard: &Heard| -> f32 {
            let params = ParamView { steps: &st, defs: &PARAMS };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: Some(beats), hq: false, sidechain: None, midi: &[], telemetry: heard, sample: 0 };
            fx.process(&mut l, &mut r, &mut cx);
            heard.0.lock().unwrap()[0]
        };
        let p0 = read(&mut fx, 2.0, &heard);
        assert!(p0.abs() < 1e-4, "beat 2.0 at 1/4 starts a cycle: phase {p0}");
        let p1 = read(&mut fx, 2.25, &heard);
        assert!((p1 - 0.25).abs() < 1e-4, "a quarter beat later the phase is 0.25: {p1}");
        let p2 = read(&mut fx, 2.5, &heard);
        assert!((p2 - 0.5).abs() < 1e-4, "half a beat: {p2}");
        // Another place sync 1/8 (half a beat per cycle): beat 2.125 -> phase 0.25.
        let st8 = steps(&[("sync", "1/8"), ("pattern", "Saw Up"), ("cutoff", "800 Hz")]);
        let mut fx = SweepFilter::new(RATE);
        fx.prepare(RATE);
        fx.reset();
        let params = ParamView { steps: &st8, defs: &PARAMS };
        let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: Some(2.125), hq: false, sidechain: None, midi: &[], telemetry: &heard, sample: 0 };
        fx.process(&mut l, &mut r, &mut cx);
        assert!((heard.0.lock().unwrap()[0] - 0.25).abs() < 1e-4);
        // The cutoff the pattern produces at a fixed place, measured after it settles.
        for (beats, lfo) in [(2.0f64, -1.0f32), (2.5, 0.0), (2.75, 0.5)] {
            let (phase, cutoff) = at_place(&st, beats, 4_800);
            let want = 800.0 * 2f32.powf(3.0 * lfo);
            assert!((phase - (beats.rem_euclid(1.0) as f32)).abs() < 1e-3 || (phase - (beats.rem_euclid(1.0) as f32) - 1.0).abs() < 1e-3);
            assert!((cutoff / want - 1.0).abs() < 0.02, "at beat {beats}: live cutoff {cutoff:.0} Hz, want {want:.0} Hz");
        }
        // Steps: at phase 0 step 0 (0.9), at phase 0.125 step 1 (0.2).
        let st_steps = steps(&[("sync", "1/4"), ("pattern", "Steps"), ("sweep", "100"), ("env", "0"), ("cutoff", "800 Hz")]);
        let (_, c0) = at_place(&st_steps, 2.0, 4_800);
        let (_, c1) = at_place(&st_steps, 2.125, 4_800);
        let (w0, w1) = (800.0 * 2f32.powf(3.0 * 0.9), 800.0 * 2f32.powf(3.0 * 0.2));
        assert!((c0 / w0 - 1.0).abs() < 0.02, "step 0: {c0:.0} Hz, want {w0:.0}");
        assert!((c1 / w1 - 1.0).abs() < 0.02, "step 1: {c1:.0} Hz, want {w1:.0}");
        // Free: the same pattern runs at Rate. At 2 Hz a quarter second is half a cycle (Saw Up -> 0).
        let st_free = steps(&[("sync", "Free"), ("rate", "2.00"), ("pattern", "Saw Up"), ("sweep", "100"), ("env", "0"), ("cutoff", "800 Hz"), ("mode", "LP")]);
        let mut fx = SweepFilter::new(RATE);
        fx.prepare(RATE);
        fx.reset();
        let heard = Heard::default();
        let input = Stereo::from_mono(sine(500.0, 0.05, 12_000, RATE));
        let mut out = input.clone();
        let mut at = 0usize;
        while at < 12_000 {
            let to = (at + 128).min(12_000);
            let params = ParamView { steps: &st_free, defs: &PARAMS };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &heard, sample: at as u64 };
            fx.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
            at = to;
        }
        let (phase, cutoff) = { let v = *heard.0.lock().unwrap(); (v[0], v[1]) };
        // Free at 2 Hz: a quarter of a second is half a cycle; Saw Up at 0.5 is zero, so the cutoff is the base 800 Hz.
        assert!((phase - 0.5).abs() < 0.03, "Free 2 Hz after 0.25 s should be at phase 0.5: {phase}");
        assert!(cutoff > 760.0 && cutoff < 840.0, "at phase 0.5 the Saw Up cutoff is 800 Hz: got {cutoff:.0}");
    }

    #[test]
    fn presets_are_distinct_at_120_bpm_and_free_never_lands_on_a_sync_value() {
        let rate_of = |sync: i32, free: f32| -> f32 {
            let cycle = CYCLE[sync.clamp(0, 6) as usize] as f32;
            if cycle > 0.0 { 2.0 / cycle } else { free }
        };
        let sync_rates: Vec<f32> = (1..=6).map(|s| rate_of(s, 1.0)).collect();
        // The default Free rate does not coincide with any Sync rate at 120 BPM either.
        assert!(sync_rates.iter().all(|r| (1.3 - r).abs() / 1.3 > 0.04), "default Free 1.3 Hz collides with a Sync rate: {sync_rates:?}");
        // No Free rate in the presets may coincide with a Sync rate at 120 BPM.
        for (name, changes) in PRESETS {
            if let Some((_, text)) = changes.iter().find(|(id, _)| *id == "rate") {
                let st = PARAMS[P_RATE].parse(text).unwrap();
                let hz = PARAMS[P_RATE].value(st);
                if !changes.iter().any(|(id, _)| *id == "sync") {
                    assert!(sync_rates.iter().all(|r| (hz - r).abs() / hz > 0.04), "{name}: Free rate {hz} Hz collides with a Sync rate at 120 BPM: {sync_rates:?}");
                }
            }
        }
        let mut outs = Vec::new();
        for (name, changes) in PRESETS {
            let row: &'static [(&'static str, &'static str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let st = resolve_params(&PARAMS, Box::leak(Box::new([("Test", row)]))).remove(0).steps;
            let mut fx = SweepFilter::new(RATE);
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
    fn knobs_and_mode_changes_do_not_click() {
        let frames = 96_000;
        let input = Stereo::from_mono((0..frames).map(|i| {
            let t = i as f32 / RATE;
            0.42 * (std::f32::consts::TAU * 110.0 * t).sin() + 0.18 * (std::f32::consts::TAU * 330.0 * t + 0.7).sin() + 0.08 * (std::f32::consts::TAU * 997.0 * t + 1.3).sin()
        }).collect());
        let steady = play(&[("cutoff", "1 kHz"), ("resonance", "30"), ("sweep", "0"), ("env", "0"), ("drive", "10")], &input);
        let natural = max_step(&Stereo { l: steady.l[24_000..36_000].to_vec(), r: steady.r[24_000..36_000].to_vec() });
        let cases: [(&[(&str, &str)], &[(&str, &str)]); 5] = [
            (&[("cutoff", "300 Hz"), ("resonance", "20"), ("sweep", "0"), ("env", "0"), ("drive", "0"), ("output", "0"), ("mode", "LP")], &[("cutoff", "4 kHz"), ("resonance", "20"), ("sweep", "0"), ("env", "0"), ("drive", "0"), ("output", "0"), ("mode", "LP")]),
            (&[("cutoff", "1 kHz"), ("resonance", "0"), ("sweep", "0"), ("env", "0"), ("drive", "0"), ("output", "0"), ("mode", "LP")], &[("cutoff", "1 kHz"), ("resonance", "85"), ("sweep", "0"), ("env", "0"), ("drive", "0"), ("output", "0"), ("mode", "LP")]),
            (&[("cutoff", "1 kHz"), ("resonance", "20"), ("sweep", "0"), ("env", "0"), ("drive", "0"), ("output", "0"), ("mode", "LP")], &[("cutoff", "1 kHz"), ("resonance", "20"), ("sweep", "0"), ("env", "0"), ("drive", "100"), ("output", "0"), ("mode", "LP")]),
            (&[("cutoff", "1 kHz"), ("resonance", "20"), ("sweep", "0"), ("env", "0"), ("drive", "0"), ("output", "0"), ("mode", "LP")], &[("cutoff", "1 kHz"), ("resonance", "20"), ("sweep", "0"), ("env", "0"), ("drive", "0"), ("output", "0"), ("mode", "HP")]),
            (&[("cutoff", "1 kHz"), ("resonance", "40"), ("sweep", "80"), ("env", "0"), ("drive", "0"), ("output", "0"), ("sync", "Free"), ("pattern", "Sine")], &[("cutoff", "1 kHz"), ("resonance", "40"), ("sweep", "80"), ("env", "0"), ("drive", "0"), ("output", "0"), ("sync", "1/4"), ("pattern", "Triangle")]),
        ];
        for (from, to) in cases {
            let (a, b) = (steps(from), steps(to));
            let mut fx = SweepFilter::new(RATE);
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
            let click = max_step(&Stereo { l: out.l[48_000..52_000].to_vec(), r: out.r[48_000..52_000].to_vec() });
            assert!(click <= natural * 2.2 + 0.05, "changing settings clicked: jump {click:.4} vs natural {natural:.4}");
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
