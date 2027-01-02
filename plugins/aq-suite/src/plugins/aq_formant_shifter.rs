// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Formant Shifter: moves the pitch of a voice and the size of who sings it, each on its own. Robot puts the same words
//! on one note, an A that Pitch moves and Mod sways in time with the song; Mono and Stereo say whether both sides are one
//! voice or two. A soft drive rounds what comes out.
//!
//! The voice is moved by `aq_suite::voices`, whose sources are named there; the dry path is delayed by as much, so that
//! both are together. The drive is a hyperbolic tangent: U. Zölzer (ed.), "DAFX: Digital Audio Effects", 2nd ed., Wiley, 2011.
//!
//! The picture is who sings: larger when Formant goes down and smaller when it goes up, with waves that come closer
//! together the higher Pitch is. Both are one handle, from side to side and up and down; the small light is the pitch that
//! is sung now.

use std::f64::consts::TAU;
use std::sync::atomic::Ordering;

use aq_dsp::delay::DelayLine;
use aq_dsp::math::{flush, sanitize, soft_limit};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx, readout};
use aq_suite::machine;
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::presets::PresetTable;
use aq_suite::voices::{Shift, Voices};
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::control::{decibels, names, percent};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Rect};

const P_MODE: usize = 1;
const P_SYNC: usize = 2;
const P_RATE: usize = 3;
const P_PITCH: usize = 4;
const P_FORMANT: usize = 5;
const P_MOD: usize = 6;
const P_DRIVE: usize = 7;
const P_MIX: usize = 8;
const P_OUT: usize = 9;

const ROBOT: i32 = 1;
const STEREO: i32 = 2;
const MODE_NAMES: [&str; 3] = ["Mono", "Robot", "Stereo"];
const SYNC_NAMES: [&str; 7] = ["Free", "1/1", "1/2", "1/4", "1/4T", "1/8", "1/16"];
/// Beats in a robot waver for each Sync choice; 0 runs at Rate.
const CYCLE: [f64; 7] = [0.0, 4.0, 2.0, 1.0, 2.0 / 3.0, 0.5, 0.25];
/// The note of the robot at Pitch 0, an A.
const ROBOT_HZ: f32 = 110.0;
/// Robot waver at 100 %: this many semitones each way.
const ROBOT_ST: f32 = 4.0;

pub const PARAMS: [Param; 10] = [
    power("bypass"),
    names("mode", "Mode", &MODE_NAMES, 2),
    names("sync", "Sync", &SYNC_NAMES, 0),
    Param { id: "rate", name: "Rate", scale: aq_ui::Scale::Even { min: 0.2, max: 10.0, steps: 98, digits: 1, unit: " Hz", low: "" }, start: 18 },
    Param { id: "pitch", name: "Pitch", scale: aq_ui::Scale::Even { min: -12.0, max: 12.0, steps: 24, digits: 0, unit: " st", low: "" }, start: 12 },
    Param { id: "formant", name: "Formant", scale: aq_ui::Scale::Even { min: -12.0, max: 12.0, steps: 24, digits: 0, unit: " st", low: "" }, start: 12 },
    percent("mod", "Mod", 0, 100, 30),
    percent("drive", "Drive", 0, 100, 30),
    percent("mix", "Mix", 0, 100, 100),
    decibels("output", "Output", -12, 12, 0),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("VOICE")
    .with_columns(5)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Formant Shifter",
    short: "Formant Shifter",
    about: "Real-time vocal pitch and formant shifter with mono, robot and polyphonic modes plus soft drive",
    category: "Pitch",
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
    ("Clean Voice", &[("pitch", "0"), ("formant", "0"), ("drive", "0"), ("mod", "0"), ("output", "0")]),
    ("Octave Up", &[("pitch", "12"), ("formant", "0"), ("output", "-0.5")]),
    ("Octave Down", &[("pitch", "-12"), ("formant", "0"), ("output", "-1")]),
    ("Chipmunk", &[("pitch", "12"), ("formant", "7"), ("output", "-1")]),
    ("Monster", &[("pitch", "-12"), ("formant", "-7"), ("output", "-1")]),
    ("Fifth Up", &[("pitch", "7"), ("formant", "0"), ("output", "-2")]),
    ("Fourth Down", &[("pitch", "-5"), ("formant", "0"), ("output", "0")]),
    ("Deep Voice", &[("pitch", "-5"), ("formant", "-4"), ("output", "0")]),
    ("Bright Vowel", &[("pitch", "0"), ("formant", "8"), ("output", "0")]),
    ("Robot Quarter", &[("mode", "Robot"), ("sync", "1/4"), ("mod", "60"), ("pitch", "0"), ("drive", "20"), ("output", "0")]),
    ("Robot Fast", &[("mode", "Robot"), ("sync", "1/16"), ("mod", "80"), ("pitch", "0"), ("drive", "30"), ("output", "1.5")]),
    ("Robot Triplet", &[("mode", "Robot"), ("sync", "1/4T"), ("mod", "45"), ("formant", "2"), ("pitch", "0"), ("output", "0.5")]),
    ("Robot Free", &[("mode", "Robot"), ("rate", "2.4"), ("mod", "70"), ("pitch", "0"), ("output", "0.5")]),
    ("Robot Half", &[("mode", "Robot"), ("sync", "1/2"), ("mod", "90"), ("formant", "-2"), ("pitch", "0"), ("output", "0")]),
    ("Soft Drive", &[("mode", "Mono"), ("pitch", "0"), ("formant", "0"), ("drive", "100"), ("output", "3")]),
    ("Talk Mono", &[("mode", "Mono"), ("pitch", "-2"), ("formant", "-2"), ("mix", "80"), ("output", "0")]),
    ("Wide Shift", &[("mode", "Stereo"), ("pitch", "5"), ("formant", "3"), ("drive", "35"), ("output", "-1")]),
    ("Whisper", &[("pitch", "3"), ("formant", "5"), ("drive", "0"), ("mix", "60"), ("output", "0")]),
];

// ------------------------------------------------------------------------------------------------------- the window

/// An octave each way.
const RANGE_ST: f32 = 12.0;

fn place(r: Rect) -> (Rect, Rect) {
    let w = 0.47 * r.w;
    (Rect::new(r.x + 6.0, r.y + 5.0, r.w - w - 18.0, r.h - 10.0), Rect::new(r.right() - w - 6.0, r.y + 5.0, w, r.h - 10.0))
}

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let g = place(r).1;
    vec![Grip::both(Way::new("pitch", (g.x + 14.0, -RANGE_ST), (g.right() - 14.0, RANGE_ST)), Way::new("formant", (g.bottom() - 14.0, -RANGE_ST), (g.y + 14.0, RANGE_ST)), v)]
}

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

fn draw(p: &mut AqPaint) {
    let (r, (stage, pad)) = (p.plot, place(p.plot));
    let all = grips(r, &|id| p.value(id));
    let (pitch, formant) = (p.value("pitch"), p.value("formant"));
    let sung = p.telemetry.extra_readout(0).filter(|v| v.is_finite()).unwrap_or(pitch);
    let loud = ((picture::levels(p).1 + 42.0) / 36.0).clamp(0.0, 1.0);
    // Who sings, and how the air moves.
    p.c.push_clip(stage);
    let size = stage.h * (0.74 * 2f32.powf(-formant / 16.0)).min(1.30);
    let x = stage.x + 0.30 * stage.w;
    let tall = 1.02 * size;
    let who = Rect::new(x - 0.5 * tall * machine::HEAD.shape(), stage.bottom() - tall, tall * machine::HEAD.shape(), tall);
    let mouth = (who.x + 0.94 * who.w, who.y + 0.56 * who.h);
    let step = 17.0 * 2f32.powf(-sung / 11.0);
    for k in 1..((stage.w / step) as usize).min(40) {
        let q = 0.16 * size + step * k as f32;
        p.c.arc(mouth.0, mouth.1, q, -0.62, 1.24, 2.0, p.ink(p.accent).with_alpha((150.0 * (0.25 + 0.75 * loud) * (1.0 - q / stage.w).max(0.0)) as u8));
    }
    machine::HEAD.add(p.c, who, 0.95);
    picture::glow(p.c, mouth.0, mouth.1, 0.22 * tall, p.ink(p.accent).with_alpha((170.0 * loud) as u8));
    p.c.pop_clip();
    // The pad, an octave each way.
    p.c.fill_rrect(pad, 8.0, picture::clear(picture::INK, 0.7));
    let (across, up) = (all[0].across.unwrap(), all[0].up.unwrap());
    for k in -4..=4 {
        let (x, y, ink) = (across.place(3.0 * k as f32), up.place(3.0 * k as f32), picture::clear(0xffffff, if k == 0 { 0.24 } else { 0.07 }));
        p.c.line(x, pad.y + 6.0, x, pad.bottom() - 6.0, 1.0, ink);
        p.c.line(pad.x + 6.0, y, pad.right() - 6.0, y, 1.0, ink);
    }
    p.c.stroke_rrect(pad, 8.0, 1.0, picture::clear(0xffffff, 0.10));
    for (x, y, size) in [(pad.x + 20.0, pad.bottom() - 7.0, 32.0), (pad.right() - 15.0, pad.y + 22.0, 13.0)] { picture::singer(p.c, x, y, size, 0.2, picture::clear(0xffffff, 0.30)); }
    let (now, y) = (across.place(sung), all[0].y);
    picture::glow(p.c, now, y, 16.0, p.ink(p.secondary).with_alpha(140));
    p.c.fill_circle(now, y, 2.8, p.ink(p.secondary));
    picture::hold(p, &all);
    picture::asleep(p);
}

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;

pub struct FormantShifter {
    rate: f32,
    ch: [Voices<1>; 2],
    /// How much later it comes out, in samples.
    late: usize,
    dry: [DelayLine; 2],
    pitch_now: f32,
    formant_now: f32,
    mod_now: f32,
    drive_now: f32,
    mix: f32,
    out_gain: f32,
    robot_phase: f64,
    fresh: bool,
    since: usize,
    local: u64,
    last_semis: f32,
    last_phase: f32,
}

impl FormantShifter {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = |tau: f32| if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (tau * self.rate)).exp() };
        self.pitch_now += (p.f(P_PITCH) - self.pitch_now) * glide(0.025);
        self.formant_now += (p.f(P_FORMANT) - self.formant_now) * glide(0.030);
        self.mod_now += (p.f(P_MOD) / 100.0 - self.mod_now) * glide(0.02);
        self.drive_now += (p.f(P_DRIVE) / 100.0 - self.drive_now) * glide(0.02);
        self.mix += (p.f(P_MIX) / 100.0 - self.mix) * glide(0.02);
        self.out_gain += (10f32.powf(p.f(P_OUT) / 20.0) - self.out_gain) * glide(0.02);
        self.fresh = false;
    }

    /// Soft drive: transparent when off, a round tanh knee when up.
    #[inline]
    fn drive(&self, x: f32) -> f32 {
        let d = self.drive_now.clamp(0.0, 1.0);
        if d < 1e-4 { return x; }
        let g = 1.0 + 3.0 * d;
        flush((x * g).tanh() / g)
    }
}

impl AqEffect for FormantShifter {
    fn new(rate: f32) -> Self {
        FormantShifter {
            rate,
            ch: [Voices::new(rate), Voices::new(rate)],
            late: Voices::<1>::latency(rate),
            dry: [0, 1].map(|_| DelayLine::new(Voices::<1>::latency(rate) + 8)),
            pitch_now: 0.0,
            formant_now: 0.0,
            mod_now: 0.3,
            drive_now: 0.3,
            mix: 1.0,
            out_gain: 1.0,
            robot_phase: 0.0,
            fresh: true,
            since: 0,
            local: 0,
            last_semis: 0.0,
            last_phase: 0.0,
        }
    }

    fn reset(&mut self) {
        self.ch.iter_mut().for_each(Voices::reset);
        self.dry.iter_mut().for_each(DelayLine::reset);
        self.pitch_now = 0.0;
        self.formant_now = 0.0;
        self.mod_now = 0.3;
        self.drive_now = 0.3;
        self.mix = 1.0;
        self.out_gain = 1.0;
        self.robot_phase = 0.0;
        self.fresh = true;
        self.since = 0;
        self.local = 0;
        self.last_semis = 0.0;
        self.last_phase = 0.0;
    }

    fn latency(&self) -> u32 { self.late as u32 }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        let rate = f64::from(self.rate);
        let tempo = f64::from(cx.tempo.clamp(20.0, 999.0));
        let mode = p.i(P_MODE).clamp(0, 2);
        let sync = p.i(P_SYNC).clamp(0, 6) as usize;
        let beats_start = cx.beats;
        let beat_step = tempo / 60.0 / rate;
        let first_block = self.since == 0;
        if first_block && self.fresh {
            self.pitch_now = p.f(P_PITCH);
            self.formant_now = p.f(P_FORMANT);
            self.mod_now = p.f(P_MOD) / 100.0;
            self.drive_now = p.f(P_DRIVE) / 100.0;
            self.mix = p.f(P_MIX) / 100.0;
            self.out_gain = 10f32.powf(p.f(P_OUT) / 20.0);
        }
        for i in 0..n {
            if self.since % STRIDE == 0 { self.follow(&p); }
            self.since = self.since.wrapping_add(1);
            // The robot waver's phase: the song's place with Sync, the clock free.
            if sync > 0 {
                if let Some(b0) = beats_start {
                    self.robot_phase = ((b0 + i as f64 * beat_step) / CYCLE[sync]).rem_euclid(1.0);
                } else {
                    let hz = tempo / 60.0 / CYCLE[sync];
                    self.robot_phase = (self.robot_phase + hz / rate).fract();
                }
            } else {
                self.robot_phase = (self.robot_phase + f64::from(p.f(P_RATE)) / rate).fract();
            }
            let waver = if mode == ROBOT { (TAU * self.robot_phase).sin() as f32 } else { 0.0 };
            let semis = self.pitch_now + self.mod_now * ROBOT_ST * waver;
            let formant = self.formant_now;
            let to = [Shift {
                on: true,
                pitch: if semis.abs() < 1e-3 { 1.0 } else { 2f32.powf(semis / 12.0) },
                vowel: if formant.abs() < 1e-3 { 1.0 } else { 2f32.powf(formant / 12.0) },
                robot: if mode == ROBOT { ROBOT_HZ * 2f32.powf(semis / 12.0) } else { 0.0 },
            }];
            let (xl, xr) = (left[i], right[i]);
            let (in_l, in_r) = if mode != STEREO {
                let m = 0.5 * (xl + xr);
                (m, m)
            } else {
                (xl, xr)
            };
            let [wl] = self.ch[0].tick(in_l, &to);
            let wr = if mode == STEREO { self.ch[1].tick(in_r, &to)[0] } else { wl };
            // The dry path goes through the same latency, so the two always line up.
            self.dry[0].write(xl);
            self.dry[1].write(xr);
            let dl = self.dry[0].read_linear(self.late as f32);
            let dr = self.dry[1].read_linear(self.late as f32);
            let (wl, wr) = (self.drive(wl), self.drive(wr));
            let m = self.mix;
            let g = self.out_gain;
            left[i] = flush(soft_limit((dl * (1.0 - m) + wl * m) * g, 0.9, 0.999));
            right[i] = flush(soft_limit((dr * (1.0 - m) + wr * m) * g, 0.9, 0.999));
            self.last_semis = semis;
            self.last_phase = self.robot_phase as f32;
            self.local += 1;
        }
        if n > 0 {
            cx.telemetry.readout(readout::EXTRA_1, self.last_semis);
            cx.telemetry.readout(readout::EXTRA_2, self.last_phase);
        }
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-formant-shifter";
    const VST3_ID: [u8; 16] = [0xc8, 0xc9, 0xde, 0x81, 0xfb, 0x4c, 0x13, 0xe3, 0x42, 0x65, 0xb4, 0x2b, 0xc9, 0x92, 0x8b, 0x0c];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::PitchShifter,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::PitchShift,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = FormantShifter;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{cents_over, exact_pitch, finite_below, impulse, level_at, max_step, null_db, sine, song, spectrum, white_noise, Stereo};
    use aq_suite::bench::{Playing, run_effect, run_effect_events};
    use aq_suite::core::NoTelemetry;
    use aq_suite::gate1::{FxProfile, audit_effect};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;

    fn steps(settings: &[(&'static str, &'static str)]) -> Vec<i32> {
        let owned: Vec<(&'static str, &'static str)> = settings.to_vec();
        let leaked: &'static [(&'static str, &'static str)] = Box::leak(owned.into_boxed_slice());
        resolve_params(&PARAMS, Box::leak(Box::new([("Test", leaked)]))).remove(0).steps
    }

    fn play(settings: &[(&'static str, &'static str)], input: &Stereo) -> Stereo {
        run_effect::<FormantShifter>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    fn peak_in(v: &[f32], lo: f64, hi: f64) -> f64 {
        let bins = spectrum(v);
        let each = f64::from(RATE) / (2.0 * bins.len() as f64);
        bins.iter().enumerate().filter(|(k, _)| { let f = *k as f64 * each; f >= lo && f <= hi }).max_by(|a, b| a.1.total_cmp(&b.1)).map(|(k, _)| k as f64 * each).unwrap_or(0.0)
    }

    #[test]
    fn gate1_formant_shifter() {
        let profile = FxProfile { tail_s: 0.5, max_peak: 2.5, latency_48k: 2_047, click_limit: 1.5, presets: (12, 20), song: Some(120.0), probe: 32_768, ..FxProfile::BASE };
        audit_effect::<FormantShifter>("AQ Formant Shifter", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn latency_is_exact_and_pitch_moves_in_cents() {
        // The declared latency is exactly where the impulse comes out, at every rate.
        for rate in [44_100.0f32, 48_000.0, 96_000.0] {
            let mut dsp = FormantShifter::new(rate);
            dsp.prepare(rate);
            dsp.reset();
            assert_eq!(dsp.latency() as usize, Voices::<1>::latency(rate));
            let st = steps(&[("pitch", "0"), ("formant", "0"), ("drive", "0"), ("mix", "100")]);
            let frames = 12_000usize;
            let input = Stereo { l: impulse(frames, 100, 0.9), r: impulse(frames, 100, 0.9) };
            let out = run_effect::<FormantShifter>(rate, &PARAMS, &st, &input, 64, None);
            let top = (0..out.l.len()).max_by(|a, b| out.l[*a].abs().total_cmp(&out.l[*b].abs())).unwrap();
            assert_eq!(top, 100 + Voices::<1>::latency(rate), "impulse at {rate} Hz: peak {top}, want {}", 100 + Voices::<1>::latency(rate));
            let before = out.l[..100 + Voices::<1>::latency(rate) - 2].iter().fold(0f32, |m, x| m.max(x.abs()));
            assert!(before < 1e-5, "nothing may come out before the declared latency: {before:.2e}");
            // Even with a dry blend the two paths line up on the same latency.
            let st_mix = steps(&[("pitch", "0"), ("formant", "0"), ("drive", "0"), ("mix", "50")]);
            let out_mix = run_effect::<FormantShifter>(rate, &PARAMS, &st_mix, &input, 64, None);
            let top_mix = (0..out_mix.l.len()).max_by(|a, b| out_mix.l[*a].abs().total_cmp(&out_mix.l[*b].abs())).unwrap();
            assert_eq!(top_mix, 100 + Voices::<1>::latency(rate), "dry and wet must arrive together");
        }
        // Pitch: semitones measured on a sine, within 2 cents.
        for (semi, want) in [("12", 880.0f64), ("7", 440.0 * 2f64.powf(7.0 / 12.0)), ("-5", 440.0 * 2f64.powf(-5.0 / 12.0)), ("-12", 220.0)] {
            let st: &'static [(&str, &str)] = Box::leak(Box::new([("pitch", semi), ("formant", "0"), ("drive", "0"), ("mode", "Stereo"), ("output", "-6")]));
            let out = play(st, &Stereo::from_mono(sine(440.0, 0.4, 2 * 48_000, RATE)));
            let hz = exact_pitch(&out.l[24_000..72_000], RATE, want);
            assert!(cents_over(hz, want).abs() < 2.0, "pitch {semi} st: measured {hz:.3} Hz, want {want:.3} ({:+.2} ct)", cents_over(hz, want));
        }
        // Formants: a harmonic comb with bumps at 700, 1220 and 2600 Hz; the shifter keeps the bumps at pitch +12
        // and moves them with the Formant knob (doubled at +12 st, halved at -12 st).
        let f0 = 110.0f64;
        let bump = |f: f64| -> f64 {
            (-0.5 * ((f - 700.0) / 160.0).powi(2)).exp()
                + 0.6 * (-0.5 * ((f - 1_220.0) / 200.0).powi(2)).exp()
                + 0.35 * (-0.5 * ((f - 2_600.0) / 400.0).powi(2)).exp()
        };
        let mut src = vec![0.0f32; 2 * 48_000];
        for (i, x) in src.iter_mut().enumerate() {
            let t = i as f64 / f64::from(RATE);
            let mut v = 0.0;
            for k in 1..=45 {
                let f = f0 * k as f64;
                v += bump(f) * (std::f64::consts::TAU * f * t + k as f64 * 0.7).sin();
            }
            *x = (0.22 * v) as f32;
        }
        let source = Stereo::from_mono(src.clone());
        let original: Vec<f64> = [(560.0, 840.0), (1_000.0, 1_450.0), (2_200.0, 3_000.0)]
            .iter().map(|(lo, hi)| peak_in(&src[48_000..64_384], *lo, *hi)).collect();
        let run = |formant: &'static str, factor: f64, tol: f64| {
            let st: &'static [(&str, &str)] = Box::leak(Box::new([("pitch", "12"), ("formant", formant), ("drive", "0"), ("mode", "Stereo"), ("output", "-6")]));
            let out = play(st, &source);
            for (band, f) in original.iter().enumerate() {
                let want = f * factor;
                let got = peak_in(&out.l[48_384..64_768], want * (1.0 - tol), want * (1.0 + tol));
                assert!((got - want).abs() <= want * tol, "formant {band} (formant {formant}): {got:.0} Hz, want {want:.0} Hz (input {f:.0})");
            }
        };
        run("0", 1.0, 0.14);
        run("12", 2.0, 0.30);
        run("-12", 0.5, 0.20);
    }

    #[test]
    fn robot_wavers_in_time_with_the_song_and_modes_treat_the_sides_differently() {
        // Robot at 1/4 and 120 BPM: one waver per beat, +4 st at a quarter beat and -4 st at three quarters.
        let st = steps(&[("mode", "Robot"), ("sync", "1/4"), ("mod", "100"), ("pitch", "0"), ("formant", "0"), ("drive", "0"), ("output", "-6")]);
        let mut dsp = FormantShifter::new(RATE);
        dsp.prepare(RATE);
        dsp.reset();
        let mut out = Stereo::from_mono(sine(220.0, 0.35, 48_000, RATE));
        let mut at = 0usize;
        let mut log = Vec::new();
        while at < 48_000 {
            let to = (at + 128).min(48_000);
            let params = ParamView { steps: &st, defs: &PARAMS };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: Some(at as f64 * 2.0 / f64::from(RATE)), hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
            dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
            if std::env::var("SHIFT_DBG").is_ok() && at >= 5888 && at <= 6400 {
                eprintln!("DBG at={at} to={to} semis={} phase={} since={} mod={} beats={:?} st={:?}", dsp.last_semis, dsp.robot_phase, dsp.since, dsp.mod_now, cx.beats, &st[..]);
            }
            log.push((to, dsp.last_semis));
            at = to;
        }
        let peek = |frame: usize| log.iter().find(|(f, _)| *f >= frame).map(|(_, s)| *s).unwrap_or(-99.0);
        assert!((peek(6_144) - 4.0).abs() < 0.06, "robot at a quarter beat: +4 st, got {}", peek(6_144));
        assert!((peek(18_048) + 4.0).abs() < 0.06, "robot at three quarters: -4 st, got {}", peek(18_048));
        assert!(peek(12_032).abs() < 0.12, "robot at the half beat: back to 0, got {}", peek(12_032));
        // The audio really moves: at the top of the waver the 220 Hz tone is 4 semitones up.
        let expected = |frame: usize| peek(frame) as f64 * 100.0;
        for (from, to, frame) in [(5_800usize, 7_000usize, 6_400usize), (17_700, 18_900, 18_300)] {
            let hz = exact_pitch(&out.l[from..to], RATE, 220.0 * 2f64.powf(peek(frame) as f64 / 12.0));
            let cents = cents_over(hz, 220.0);
            assert!((cents - expected(frame)).abs() < 25.0, "audio at frame {frame}: {cents:+.0} ct, readout says {:+.0} ct", expected(frame));
        }
        // The same place in the song is the same waver, whether the instance started at the bar or half a beat later.
        let at_song = |start_beat: f64, double: bool| -> (f32, f64) {
            let mut dsp = FormantShifter::new(RATE);
            dsp.prepare(RATE);
            dsp.reset();
            let frames = 48_000usize;
            let mut out = Stereo::from_mono(sine(220.0, 0.35, frames, RATE));
            let mut at = 0usize;
            let target_frame = if double { 18_000 } else { 30_000 };
            let mut got = (0.0f32, 0.0f64);
            while at < frames {
                let to = (at + 128).min(frames);
                let params = ParamView { steps: &st, defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: Some(start_beat + at as f64 * 2.0 / f64::from(RATE)), hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                if at < target_frame && to >= target_frame {
                    got = (dsp.last_semis, exact_pitch(&out.l[target_frame - 900..target_frame - 100], RATE, 220.0 * 2f64.powf(dsp.last_semis as f64 / 12.0)));
                }
                at = to;
            }
            got
        };
        let (a_semis, a_hz) = at_song(0.0, false);
        let (b_semis, b_hz) = at_song(0.5, true);
        assert!((a_semis - b_semis).abs() < 0.02, "the same song place gives the same robot phase: {a_semis:.3} vs {b_semis:.3}");
        assert!((cents_over(a_hz, 220.0) - cents_over(b_hz, 220.0)).abs() < 8.0, "and the same audio: {a_hz:.2} vs {b_hz:.2} Hz");
        assert!(cents_over(a_hz, 220.0) > 250.0, "half a beat later ... at beat 1.25 the waver is at +4 st: {:.0} ct", cents_over(a_hz, 220.0));

        // Modes: Mono sums the sides, Poly keeps them, Robot is stereo and wavers.
        let stereo = Stereo { l: sine(440.0, 0.35, 48_000, RATE), r: sine(880.0, 0.35, 48_000, RATE) };
        let mono = play(&[("mode", "Mono"), ("pitch", "0"), ("formant", "0"), ("drive", "0")], &stereo);
        let poly = play(&[("mode", "Stereo"), ("pitch", "0"), ("formant", "0"), ("drive", "0")], &stereo);
        assert!(null_db(&mono.l[24_000..], &mono.r[24_000..]) < -100.0, "Mono makes both sides the same");
        assert!(null_db(&poly.l[24_000..], &poly.r[24_000..]) > -20.0, "Poly keeps the sides apart");
        let ml = level_at(&mono.l[24_000..48_000], 440.0, RATE) + level_at(&mono.l[24_000..48_000], 880.0, RATE);
        let pl = level_at(&poly.l[24_000..48_000], 440.0, RATE);
        assert!(ml > 0.1 && pl > 0.1, "both modes pass the sound: {ml:.2} / {pl:.2}");
    }

    #[test]
    fn drive_is_measured_and_silence_stays_silent() {
        // Drive: a soft tanh knee. Its harmonics grow with the knob, at pitch and formant zero.
        let tone = Stereo::from_mono(sine(300.0, 0.4, 48_000, RATE));
        let thd = |drive: &'static str| -> f64 {
            let out = play(&[("pitch", "0"), ("formant", "0"), ("drive", drive), ("mode", "Stereo"), ("output", "0")], &tone);
            let w = &out.l[24_000..44_000];
            let f = level_at(w, 300.0, RATE);
            let mut h = 0.0;
            for k in 2..=7 { h += level_at(w, 300.0 * k as f64, RATE).powi(2); }
            h.sqrt() / f.max(1e-9)
        };
        let (clean, warm) = (thd("0"), thd("100"));
        assert!(clean < 0.005, "drive 0 is clean: THD {:.2}%", clean * 100.0);
        assert!(warm > 0.03, "drive 100 adds harmonics: THD {:.2}%", warm * 100.0);
        let out = play(&[("pitch", "0"), ("formant", "0"), ("drive", "100"), ("mode", "Stereo"), ("output", "0")], &tone);
        assert!(finite_below(&out, 1.5), "loud drive stays bounded: {}", out.peak());
        // Silence in, silence out.
        let quiet = play(&[], &Stereo::silence(48_000));
        assert!(quiet.peak() == 0.0, "silence in must stay exactly silent: {}", quiet.peak());
    }

    #[test]
    fn presets_are_musical_and_distinct_at_120_bpm() {
        let frames = 96_000usize;
        let song_in = song(RATE, frames);
        let _song = Playing::at(Some(120.0));
        let mut outputs = Vec::new();
        let mut signatures = Vec::new();
        for (name, changes) in PRESETS {
            let leaked: &'static [(&str, &str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let st = resolve_params(&PARAMS, Box::leak(Box::new([("P", leaked)]))).remove(0).steps;
            let out = run_effect_events::<FormantShifter>(RATE, &PARAMS, &st, &song_in, 256, None, &[], &NoTelemetry);
            assert!(out.l.iter().chain(&out.r).all(|x| x.is_finite()));
            assert!(out.peak() < 1.0, "{name}: peak {} on a -6 dBFS song", out.peak());
            let sync = st[P_SYNC] as usize;
            let hz = if st[P_MODE] as i32 != ROBOT || st[P_MOD] == 0 { 0 } else if sync > 0 { (1000.0 / (CYCLE[sync] * 500.0)).round() as i64 } else { (PARAMS[P_RATE].value(st[P_RATE]) * 10.0).round() as i64 };
            signatures.push((hz, st[P_MODE], st[P_PITCH], st[P_FORMANT], st[P_MOD], st[P_DRIVE], st[P_MIX]));
            outputs.push((name, out));
        }
        for i in 0..outputs.len() {
            for j in i + 1..outputs.len() {
                let d = null_db(&outputs[i].1.l, &outputs[j].1.l).max(null_db(&outputs[i].1.r, &outputs[j].1.r));
                assert!(d > -30.0, "{} and {} sound too alike ({d:.1} dB)", outputs[i].0, outputs[j].0);
            }
        }
        for i in 0..signatures.len() {
            for j in i + 1..signatures.len() {
                assert!(signatures[i] != signatures[j], "{} and {} are the same sound at 120 BPM", outputs[i].0, outputs[j].0);
            }
        }
    }

    #[test]
    fn knobs_do_not_click() {
        let frames = 72_000;
        let input = Stereo::from_mono((0..frames).map(|i| {
            let t = i as f32 / RATE;
            0.42 * (std::f32::consts::TAU * 110.0 * t).sin() + 0.18 * (std::f32::consts::TAU * 330.0 * t + 0.7).sin() + 0.08 * (std::f32::consts::TAU * 997.0 * t + 1.3).sin()
        }).collect());
        // As steep as the sound is by itself, before and after.
        let steep = |st: &[i32]| { let v = run_effect::<FormantShifter>(RATE, &PARAMS, st, &input, 128, None); max_step(&Stereo { l: v.l[24_000..36_000].to_vec(), r: v.r[24_000..36_000].to_vec() }) };
        let moves: &[(&'static str, &'static str, &'static str)] = &[
            ("pitch", "-10", "10"), ("formant", "-8", "8"), ("mod", "0", "100"), ("drive", "0", "100"), ("mix", "10", "100"), ("mode", "Mono", "Robot"), ("sync", "Free", "1/16"),
        ];
        for (id, from, to) in moves {
            let mk = |val: &'static str| -> &'static [(&'static str, &'static str)] {
                let mut v: Vec<(&'static str, &'static str)> = vec![("pitch", "0"), ("formant", "0"), ("mode", "Stereo")];
                match v.iter_mut().find(|p| p.0 == *id) {
                    Some(slot) => slot.1 = val,
                    None => v.push((id, val)),
                }
                Box::leak(v.into_boxed_slice())
            };
            let (a, b) = (steps(mk(from)), steps(mk(to)));
            let natural = steep(&a).max(steep(&b));
            let mut dsp = FormantShifter::new(RATE);
            dsp.reset();
            let mut out = input.clone();
            let mut at = 0usize;
            while at < frames {
                let to = (at + 128).min(frames);
                let st = if at < 36_000 { &a } else { &b };
                let params = ParamView { steps: st, defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            let click = max_step(&Stereo { l: out.l[36_000..39_600].to_vec(), r: out.r[36_000..39_600].to_vec() });
            assert!(click <= natural * 2.4 + 0.04, "{id} {from}->{to} jumped: jump {click:.4} vs natural {natural:.4}");
        }
    }

    #[test]
    fn every_handle_of_the_picture_moves_what_it_says() {
        aq_suite::picture::proof::<Plugin>(grips);
    }
}
