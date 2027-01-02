// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Analog Drive: five ways a studio bends a sound that is too loud for it: valve, tape, console, transistor preamp
//! and transformer. The window shows the curve and the harmonics a tone as loud as the sound would get.

use aq_dsp::color::{OversampleFactor, Oversampler};
use aq_dsp::filter::{Svf, SvfParams};
use aq_dsp::math::DcBlocker;
use aq_suite::core::{AqEffect, ParamView, ProcessCtx};
use aq_suite::machine;
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::aq_chrome::{TEXT_AXIS, TEXT_SECONDARY};
use aq_ui::control::{decibels, hertz, names, percent, switch};
use aq_ui::power;
use aq_ui::{AqLayout, AqPaint, AqSpec, Param, Readout, Visualizer};
use os_ui::{Color, Font, Rect};

const P_MODEL: usize = 1;
const P_DRIVE: usize = 2;
const P_PUNISH: usize = 3;
const P_BIAS: usize = 4;
const P_TONE: usize = 5;
const P_LOW: usize = 6;
const P_HIGH: usize = 7;
const P_AUTO: usize = 8;
const P_MIX: usize = 9;
const P_OUTPUT: usize = 10;

pub const PARAMS: [Param; 11] = [
    power("bypass"),
    names("model", "Model", &["Valve", "Tape", "Console", "Preamp", "Transformer"], 0),
    percent("drive", "Drive", 0, 100, 35),
    switch("punish", "Punish", false),
    percent("bias", "Bias", 0, 100, 30),
    percent("tone", "Tone", -100, 100, 0),
    hertz("low_cut", "Low Cut", 20.0, 1_000.0, 0).low("Off"),
    hertz("high_cut", "High Cut", 1_000.0, 20_000.0, 600).high("Off"),
    switch("auto", "Auto Gain", true),
    percent("mix", "Mix", 0, 100, 100),
    decibels("output", "Output", -18, 18, 0),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("CURVE AND HARMONICS")
    .with_columns(6)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw);

aq_ui::aq_spec! {
    name: "AQ Analog Drive",
    short: "Analog Drive",
    about: "Valve, tape, console, preamp and transformer saturation with bias, tone, cuts, automatic gain and a picture of the harmonics",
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
    ("Warm Valve", &[("drive", "22"), ("bias", "40")]),
    ("Tape Glue", &[("model", "Tape"), ("drive", "30"), ("high_cut", "17 kHz")]),
    ("Console Sum", &[("model", "Console"), ("drive", "28"), ("bias", "10")]),
    ("Forward Vocal", &[("model", "Preamp"), ("drive", "30"), ("bias", "45"), ("tone", "18"), ("low_cut", "90 Hz"), ("mix", "70")]),
    ("Fat Bass", &[("model", "Transformer"), ("drive", "48"), ("tone", "-12")]),
    ("808 with Teeth", &[("model", "Valve"), ("drive", "62"), ("bias", "55"), ("mix", "60"), ("high_cut", "9 kHz")]),
    ("Dirty Drums", &[("model", "Preamp"), ("drive", "58"), ("bias", "20"), ("mix", "55")]),
    ("Crushed Room", &[("model", "Console"), ("drive", "85"), ("punish", "On"), ("mix", "40"), ("low_cut", "150 Hz")]),
    ("Worn Cassette", &[("model", "Tape"), ("drive", "70"), ("high_cut", "7 kHz"), ("low_cut", "70 Hz"), ("tone", "-20")]),
    ("Edge of Breaking", &[("model", "Valve"), ("drive", "55"), ("bias", "70")]),
    ("Screaming Lead", &[("model", "Valve"), ("drive", "80"), ("punish", "On"), ("low_cut", "180 Hz"), ("high_cut", "8 kHz"), ("output", "-2")]),
    ("Radio Voice", &[("model", "Preamp"), ("drive", "66"), ("low_cut", "380 Hz"), ("high_cut", "3.6 kHz"), ("tone", "15")]),
    ("Iron Lows", &[("model", "Transformer"), ("drive", "70"), ("bias", "50"), ("mix", "75")]),
    ("Bright Push", &[("model", "Console"), ("drive", "50"), ("tone", "40"), ("mix", "65")]),
    ("Dark Push", &[("model", "Tape"), ("drive", "52"), ("tone", "-55")]),
    ("Full Destruction", &[("model", "Preamp"), ("drive", "100"), ("punish", "On"), ("bias", "80"), ("output", "-4")]),
];

// -------------------------------------------------------------------------------------------------------- the curves

/// How much the drive lifts the sound, in dB.
fn push(drive: f32, punish: bool) -> f32 {
    0.3 * drive + if punish { 16.0 } else { 0.0 }
}

/// A hyperbolic tangent that rests `b` away from its middle: what a valve or a transistor does when it is biased off
/// centre. It starts as steep as the sound.
#[inline]
fn leaning(x: f32, b: f32) -> f32 {
    let rest = b.tanh();
    ((x + b).tanh() - rest) / (1.0 - rest * rest)
}

/// Straight for longer than a tangent, then round.
#[inline]
fn round(x: f32, top: f32) -> f32 {
    let a = (x / top).powi(2);
    x / (1.0 + a * a).sqrt().sqrt()
}

/// The part of a model that has no memory: what the window draws.
#[inline]
fn curve(model: i32, x: f32, bias: f32) -> f32 {
    match model {
        0 => { let first = leaning(x, 0.9 * bias); leaning(0.7 * first, -0.5 * bias) / 0.7 }
        1 => leaning(0.9 * x, 0.25 * bias) / 0.9,
        2 => round(x, 1.1) + 0.06 * bias * (1.0 - 1.0 / (1.0 + x * x)),
        3 => if x > 0.0 { round(x, 1.0) } else { leaning(x * (1.0 + 0.8 * bias), 0.0) / (1.0 + 0.8 * bias) },
        _ => leaning(1.2 * x, 0.4 * bias) / 1.2,
    }
}

/// What a tone as loud as most music gets back, so that the drive changes the sound and not the level.
fn evened(model: i32, gain: f32, bias: f32) -> f32 {
    const N: usize = 48;
    const LOUD: f32 = 0.22;
    let (mut sum, mut square) = (0.0f32, 0.0f32);
    for i in 0..N {
        let x = gain * LOUD * (std::f32::consts::TAU * i as f32 / N as f32).sin();
        // Most of what goes through a transformer is above the lows that fill it.
        let y = if model == 4 { 0.3 * curve(4, 1.5 * x, bias) / 1.5 + 0.7 * round(x, 2.2) } else { curve(model, x, bias) };
        sum += y;
        square += y * y;
    }
    let rms = (square / N as f32 - (sum / N as f32).powi(2)).max(1e-9).sqrt();
    LOUD * std::f32::consts::FRAC_1_SQRT_2 / rms
}

// ------------------------------------------------------------------------------------------------------- the window

fn draw(p: &mut AqPaint) {
    let (model, bias) = (p.plain("model").round() as i32, p.value("bias") / 100.0);
    let gain = 10f32.powf(push(p.value("drive"), p.plain("punish") > 0.5) / 20.0);
    let back = if p.plain("auto") > 0.5 { evened(model, gain, bias) } else { 1.0 };
    let (accent, second, white) = (p.ink(p.accent), p.ink(p.secondary), Color::rgb(0xffffff));
    let heard = p.telemetry.input_peaks();
    let loud = heard.0.max(heard.1).clamp(0.0, 1.0);
    // The curve, in a square: what goes in from left to right, what comes out upwards.
    let side = p.plot.h.min(p.plot.w * 0.42);
    let r = Rect::new(p.plot.x, p.plot.y, side, p.plot.h);
    p.c.fill_rrect(r, 6.0, Color::rgb(0x0a0c10).with_alpha(150));
    let at = |x: f32, y: f32| (r.cx() + x * r.w * 0.48, r.cy() - y.clamp(-1.3, 1.3) / 1.3 * r.h * 0.48);
    for k in [-0.5f32, 0.5] {
        let (a, b) = (at(k, 0.0).0, at(0.0, k).1);
        p.c.line(a, r.y, a, r.bottom(), 1.0, white.with_alpha(10));
        p.c.line(r.x, b, r.right(), b, 1.0, white.with_alpha(10));
    }
    p.c.line(r.cx(), r.y, r.cx(), r.bottom(), 1.0, white.with_alpha(26));
    p.c.line(r.x, r.cy(), r.right(), r.cy(), 1.0, white.with_alpha(26));
    let (a, b) = (at(-1.0, -1.0), at(1.0, 1.0));
    p.c.line(a.0, a.1, b.0, b.1, 1.0, white.with_alpha(40));
    let out = |x: f32| back * curve(model, gain * x, bias);
    let line = |from: f32, to: f32| -> Vec<(f32, f32)> { (0..=80).map(|i| { let x = from + (to - from) * i as f32 / 80.0; at(x, out(x)) }).collect() };
    p.c.polyline(&line(-1.0, 1.0), 2.0, accent.with_alpha(120));
    // The part the sound reaches now.
    if loud > 0.01 { p.c.polyline(&line(-loud, loud), 3.0, accent); }

    // The harmonics of a tone as loud as the sound, in dB under the tone itself.
    let bars = Rect::new(r.right() + 18.0, p.plot.y, p.plot.right() - r.right() - 18.0, p.plot.h);
    p.c.fill_rrect(bars, 6.0, Color::rgb(0x0a0c10).with_alpha(150));
    // A wave of steel, smooth where it goes in and broken where it comes out; the harder it is driven, the more it shines.
    let photo = Rect::new(bars.x + 8.0, bars.y + 5.0, bars.w * 0.60, bars.h - 10.0);
    machine::WAVE.add(p.c, machine::WAVE.within(photo, 0.0), if p.bypassed { 0.35 } else { 0.85 + 0.5 * loud });
    let bars = Rect::new(photo.right() + 4.0, bars.y + 8.0, bars.right() - photo.right() - 8.0, bars.h - 10.0);
    let foot = bars.bottom() - 16.0;
    for db in [-20.0f32, -40.0, -60.0] {
        let y = bars.y + 6.0 + (foot - bars.y - 6.0) * -db / 72.0;
        p.c.line(bars.x, y, bars.right(), y, 1.0, white.with_alpha(12));
    }
    const N: usize = 128;
    let tone = loud.max(0.05);
    let wave: [f32; N] = std::array::from_fn(|i| curve(model, gain * tone * (std::f32::consts::TAU * i as f32 / N as f32).sin(), bias));
    let level = |k: usize| {
        let turn = |i: usize| std::f32::consts::TAU * (i * k % N) as f32 / N as f32;
        let (re, im) = wave.iter().enumerate().fold((0.0, 0.0), |(re, im), (i, v)| (re + v * turn(i).cos(), im + v * turn(i).sin()));
        re.hypot(im)
    };
    let first = level(1).max(1e-9);
    let each = (bars.w - 8.0) / 9.0;
    for k in 1..=9 {
        let db = 20.0 * (level(k) / first).max(1e-5).log10();
        let x = bars.x + 4.0 + (k - 1) as f32 * each;
        let h = ((db + 72.0) / 72.0).clamp(0.0, 1.0) * (foot - bars.y - 6.0);
        let ink = if k == 1 { white.with_alpha(70) } else if k % 2 == 0 { second } else { accent };
        if h > 0.5 { p.c.fill_rrect(Rect::new(x + each * 0.18, foot - h, each * 0.64, h), 2.0, ink); }
        p.c.text_center(Font::new(10), Rect::new(x, foot + 1.0, each, 13.0), TEXT_SECONDARY, &k.to_string());
    }
}

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;
const LATE: usize = 32;
/// How much faster than the song the curves run: at four times, the hottest presets still folded back.
const OVER: f32 = 8.0;

/// What a model remembers, in one channel, at the faster rate.
#[derive(Clone, Copy, Default)]
struct Memory {
    /// Tape: the lift of the highs before it bends and the fall after; transformer: the lows that fill its iron.
    before: f32,
    after: f32,
    last: f32,
    low: f32,
    /// Valve: how far a loud passage has moved its rest.
    moved: f32,
}

#[derive(Clone, Copy, Default)]
struct Poles {
    lift: f32,
    iron: f32,
    lean: f32,
}

impl Memory {
    #[inline]
    fn bend(&mut self, model: i32, x: f32, bias: f32, k: &Poles) -> f32 {
        match model {
            0 => {
                // The louder it gets, the further it leans: that is where its even harmonics come from.
                self.moved += (x.abs().min(3.0) - self.moved) * k.lean;
                curve(0, x, (bias * (0.6 + 0.5 * self.moved)).min(1.2))
            }
            1 => {
                // The highs fill a tape first: twice as loud going in, and half as loud again coming out.
                self.before += (x - self.before) * k.lift;
                let lifted = x + (x - self.before);
                let y = curve(1, 0.82 * lifted + 0.18 * self.last, bias);
                self.last = y;
                self.after += (y - self.after) * k.lift * 0.5;
                0.5 * (y + self.after)
            }
            4 => {
                // The iron fills with the lows; what is above them goes through almost untouched.
                self.low += (x - self.low) * k.iron;
                let high = x - self.low;
                curve(4, 1.5 * self.low, bias) / 1.5 + round(high, 2.2)
            }
            _ => curve(model, x, bias),
        }
    }
}

pub struct AnalogDrive {
    rate: f32,
    over: Oversampler,
    memory: [Memory; 2],
    poles: Poles,
    dry: [[f32; LATE + 1]; 2],
    at: usize,
    centre: [DcBlocker; 2],
    tone: [[Svf; 2]; 2],
    cuts: [[Svf; 4]; 2],
    cut: [SvfParams; 2],
    /// The lows a tape head adds.
    bump: [Svf; 2],
    bump_at: SvfParams,
    model: i32,
    fade: f32,
    fresh: bool,
    gain: f32,
    back: f32,
    bias: f32,
    lean: f32,
    low: f32,
    high: f32,
    mix: f32,
    output: f32,
    since: usize,
}

impl AnalogDrive {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (0.015 * self.rate)).exp() };
        let to = |now: &mut f32, want: f32| *now += (want - *now) * glide;
        let gain = 10f32.powf(push(p.f(P_DRIVE), p.on(P_PUNISH)) / 20.0);
        let bias = p.f(P_BIAS) / 100.0;
        to(&mut self.gain, gain);
        to(&mut self.bias, bias);
        let even = if p.on(P_AUTO) { evened(self.model, self.gain, self.bias) } else { 1.0 };
        to(&mut self.back, even);
        to(&mut self.lean, p.f(P_TONE) / 100.0);
        to(&mut self.mix, p.f(P_MIX) / 100.0);
        to(&mut self.output, 10f32.powf(p.f(P_OUTPUT) / 20.0));
        let low = if p.i(P_LOW) > 0 { p.f(P_LOW) } else { 8.0 };
        let high = (if p.i(P_HIGH) < 600 { p.f(P_HIGH) } else { 24_000.0 }).min(0.46 * self.rate);
        for (now, want, k) in [(&mut self.low, low, 0), (&mut self.high, high, 1)] {
            if (*now / want - 1.0).abs() > 1e-3 || self.fresh {
                *now *= (want / *now).powf(glide);
                self.cut[k] = SvfParams::new(self.rate, *now, std::f32::consts::FRAC_1_SQRT_2);
            }
        }
        self.fresh = false;
    }
}

impl AqEffect for AnalogDrive {
    fn new(rate: f32) -> Self {
        let pole = |hz: f32| 1.0 - (-std::f32::consts::TAU * hz / (OVER * rate)).exp();
        AnalogDrive {
            rate,
            over: Oversampler::with_half_taps(OversampleFactor::X8, 2, LATE),
            memory: Default::default(),
            poles: Poles { lift: pole(3_500.0), iron: pole(140.0), lean: pole(8.0) },
            dry: [[0.0; LATE + 1]; 2],
            at: 0,
            centre: [DcBlocker::new(rate, 8.0); 2],
            tone: Default::default(),
            cuts: Default::default(),
            cut: [SvfParams::new(rate, 8.0, 0.707), SvfParams::new(rate, 0.46 * rate, 0.707)],
            bump: Default::default(),
            bump_at: SvfParams::new(rate, 68.0, 0.9),
            model: 0,
            fade: 1.0,
            fresh: true,
            gain: 1.0,
            back: 1.0,
            bias: 0.0,
            lean: 0.0,
            low: 8.0,
            high: 20_000.0,
            mix: 1.0,
            output: 1.0,
            since: 0,
        }
    }

    fn reset(&mut self) {
        self.over.reset();
        self.memory = Default::default();
        self.dry = [[0.0; LATE + 1]; 2];
        self.centre.iter_mut().for_each(DcBlocker::reset);
        (self.tone, self.cuts, self.bump) = Default::default();
        (self.fade, self.fresh, self.since) = (1.0, true, 0);
    }

    fn latency(&self) -> u32 {
        LATE as u32
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let model = p.i(P_MODEL).clamp(0, 4);
        if self.fresh { self.model = model; }
        for i in 0..left.len().min(right.len()) {
            if self.since % STRIDE == 0 { self.follow(&p); }
            self.since += 1;
            // Another model comes in where the driven sound is silent for a moment.
            if model != self.model || self.fade < 1.0 {
                let step = 1.0 / (0.006 * self.rate);
                self.fade = (self.fade + if model == self.model { step } else { -step }).clamp(0.0, 1.0);
                if self.fade <= 0.0 && model != self.model {
                    self.model = model;
                    (self.memory, self.bump) = Default::default();
                    self.back = if p.on(P_AUTO) { evened(model, self.gain, self.bias) } else { 1.0 };
                }
            }
            let x = [left[i], right[i]];
            let (model, bias, poles) = (self.model, self.bias, self.poles);
            // Four samples of the left come first, then four of the right.
            let (memory, mut n) = (&mut self.memory, 0usize);
            let wet = self.over.process_stereo(x[0] * self.gain, x[1] * self.gain, |v| {
                let c = (n / OVER as usize).min(1);
                n += 1;
                memory[c].bend(model, v, bias, &poles)
            });
            self.at = (self.at + 1) % (LATE + 1);
            let mut out = [0.0f32; 2];
            for (c, wet) in [wet.0, wet.1].into_iter().enumerate() {
                self.dry[c][self.at] = x[c];
                let dry = self.dry[c][(self.at + 1) % (LATE + 1)];
                let mut y = self.centre[c].process(wet);
                if model == 1 { y += 0.22 * self.bump[c].process_with(y, &self.bump_at).band; }
                // The tone tips around 800 Hz: as much up on one side as down on the other.
                if self.lean.abs() > 1e-3 {
                    let t = self.tone[c][0].process(y, 800.0, 0.5, self.rate);
                    let up = 10f32.powf(0.35 * self.lean);
                    y = t.low / up + 2.0 * t.band + t.high * up;
                }
                let [a, b, d, e] = &mut self.cuts[c];
                if self.low > 8.5 { y = a.process_with(b.process_with(y, &self.cut[0]).high, &self.cut[0]).high; }
                if self.high < 0.455 * self.rate { y = d.process_with(e.process_with(y, &self.cut[1]).low, &self.cut[1]).low; }
                out[c] = (dry + (y * self.back * self.fade - dry) * self.mix) * self.output;
            }
            (left[i], right[i]) = (out[0], out[1]);
        }
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-analog-drive";
    const VST3_ID: [u8; 16] = [0x28, 0xb4, 0x6b, 0x25, 0xae, 0xe4, 0x4b, 0xb1, 0x2a, 0x08, 0x26, 0x38, 0x70, 0xf6, 0xa2, 0x24];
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
    type Dsp = AnalogDrive;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, rms, sine, song, Stereo};
    use aq_suite::bench::run_effect;
    use aq_suite::gate1::{audit_effect, FxProfile};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;
    const MODELS: [&str; 5] = ["Valve", "Tape", "Console", "Preamp", "Transformer"];

    fn play(settings: &[(&'static str, &'static str)], input: Stereo) -> Stereo {
        let steps = resolve_params(&PARAMS, Box::leak(Box::new([("Test", &*Box::leak(settings.to_vec().into_boxed_slice()))]))).remove(0).steps;
        run_effect::<AnalogDrive>(RATE, &PARAMS, &steps, &input, 256, None)
    }

    /// Harmonic `k` of a tone under the tone itself, in dB.
    fn harmonic(settings: &[(&'static str, &'static str)], hz: f64, amp: f32, k: usize) -> f64 {
        let out = play(settings, Stereo::from_mono(sine(hz, amp, 96_000, RATE))).l;
        20.0 * (level_at(&out[48_000..], hz * k as f64, RATE) / level_at(&out[48_000..], hz, RATE)).max(1e-9).log10()
    }

    #[test]
    fn gate1_analog_drive() {
        let profile = FxProfile { latency_48k: LATE as u32, tail_s: 1.0, max_peak: 20.0, ..FxProfile::BASE };
        audit_effect::<AnalogDrive>("AQ Analog Drive", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn every_model_has_its_own_harmonics() {
        let with = |model: &'static str, hz: f64, k: usize| harmonic(&[("model", model), ("drive", "50"), ("bias", "50")], hz, 0.25, k);
        // A valve leans: its second harmonic stands over the third of a console, which hardly has one.
        assert!(with("Valve", 500.0, 2) > -30.0, "{}", with("Valve", 500.0, 2));
        assert!(with("Console", 500.0, 3) > with("Console", 500.0, 2) + 6.0, "{} {}", with("Console", 500.0, 3), with("Console", 500.0, 2));
        assert!(with("Preamp", 500.0, 2) > -32.0 && with("Preamp", 500.0, 3) > -32.0);
        // A transformer bends the lows and lets the highs through.
        assert!(with("Transformer", 50.0, 3) > with("Transformer", 3_000.0, 3) + 12.0, "{} {}", with("Transformer", 50.0, 3), with("Transformer", 3_000.0, 3));
    }

    #[test]
    fn a_tape_gives_way_in_the_highs_first() {
        let kept = |hz: f64| {
            let of = |drive: &'static str| level_at(&play(&[("model", "Tape"), ("drive", drive), ("auto", "Off")], Stereo::from_mono(sine(hz, 0.25, 48_000, RATE))).l[24_000..], hz, RATE);
            of("60") / of("0")
        };
        assert!(kept(9_000.0) < kept(400.0) * 0.8, "{} {}", kept(9_000.0), kept(400.0));
    }

    #[test]
    fn more_drive_is_not_more_level() {
        let music = song(RATE, 96_000);
        for model in MODELS {
            for drive in ["0", "40", "80"] {
                let out = play(&[("model", model), ("drive", drive)], music.clone());
                let change = 20.0 * (rms(&out.l) / rms(&music.l)).log10();
                assert!(change.abs() < 3.0, "{model} at {drive}: {change:+.1} dB");
            }
        }
    }

    #[test]
    fn what_folds_back_stays_far_below() {
        // The third harmonic of 15 kHz is at 45 kHz and would come back at 3 kHz.
        for model in MODELS {
            let out = play(&[("model", model), ("drive", "45"), ("bias", "0")], Stereo::from_mono(sine(15_000.0, 0.25, 48_000, RATE))).l;
            let back = 20.0 * (level_at(&out[24_000..], 3_000.0, RATE) / level_at(&out[24_000..], 15_000.0, RATE)).max(1e-9).log10();
            assert!(back < -65.0, "{model}: {back:.1} dB");
        }
    }

    #[test]
    fn no_drive_and_no_bias_is_nearly_the_sound_itself_and_dry_is_late_only() {
        let tone = sine(700.0, 0.1, 48_000, RATE);
        let dry = play(&[("mix", "0")], Stereo::from_mono(tone.clone())).l;
        assert!(aq_suite::audit::null_db(&dry[LATE + 100..], &tone[100..48_000 - LATE]) < -110.0);
        for model in MODELS {
            assert!(harmonic(&[("model", model), ("drive", "0"), ("bias", "0")], 700.0, 0.1, 3) < -45.0, "{model}");
        }
    }
}
