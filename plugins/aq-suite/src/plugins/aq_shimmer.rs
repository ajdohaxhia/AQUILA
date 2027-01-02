// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Shimmer: an ambient algorithmic reverb with tuned feedback shifting up or down by up to an octave, freeze,
//! damping and a stereo modulation that goes round with the song.
//!
//! The reverb is a 16-line Hadamard feedback delay network (`aq_dsp::delay::Fdn16`); the pitch-shifted copies come from
//! a phase-vocoder shifter of our own (STFT, bins mapped by `2^(semitones/12)` and phases advanced by each bin's
//! instantaneous frequency), so the interval stays in tune at every input frequency. The structure follows
//! M. R. Schroeder, "Natural sounding artificial reverberation",
//! Journal of the Audio Engineering Society 10(3), 1962; J. Dattorro, "Effect Design, Part 1: Reverberator and Other
//! Filters", Journal of the Audio Engineering Society 45(9), 1997; V. Välimäki et al., "More than 50 years of artificial
//! reverberation", IEEE Signal Processing Magazine 29(6), 2012; and U. Zölzer (ed.), "DAFX: Digital Audio Effects",
//! Wiley, 2nd edition, 2011; the phase vocoder follows J. L. Flanagan and R. M. Golden, "Phase vocoder", Bell System
//! Technical Journal 45(9), 1966. Our own part is the synced modulated stereo return, the freeze hold with its release
//! when the song stops, and the bounded output.
//!
//! The picture is the tail: every time round it is as many semitones higher or lower as Pitch says, later, and fainter by
//! Feedback, and sways with Modulation. The handles are Pitch, on the first of them that has moved, and how long it lasts.

use std::f32::consts::FRAC_PI_2;

use aq_dsp::delay::{DelayLine, Fdn16};
use aq_dsp::math::{flush, soft_limit};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx, readout};
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::machine;
use aq_suite::presets::PresetTable;
use aq_suite::voices::{Shift, Voices};
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::control::{decibels, names, percent, switch, time};
use aq_ui::power;
use aq_ui::{AqAct, AqDimRule, AqLayout, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Rect};

const P_PITCH: usize = 1;
const P_DECAY: usize = 2;
const P_SIZE: usize = 3;
const P_DAMP: usize = 4;
const P_SHIMMER: usize = 5;
const P_FEEDBACK: usize = 6;
const P_FREEZE: usize = 7;
const P_MOD: usize = 8;
const P_SYNC: usize = 9;
const P_RATE: usize = 10;
const P_MIX: usize = 11;
const P_OUTPUT: usize = 12;

/// Beats per cycle for each Sync choice; 0 runs at Rate.
const CYCLE: [f64; 7] = [0.0, 4.0, 2.0, 1.0, 2.0 / 3.0, 0.5, 0.25];
const PITCH_ST: [f32; 7] = [-12.0, -7.0, -5.0, 0.0, 5.0, 7.0, 12.0];
const DIM_RATE: [AqDimRule; 6] = [
    AqDimRule::when("rate", "sync", 1), AqDimRule::when("rate", "sync", 2), AqDimRule::when("rate", "sync", 3),
    AqDimRule::when("rate", "sync", 4), AqDimRule::when("rate", "sync", 5), AqDimRule::when("rate", "sync", 6),
];

pub const PARAMS: [Param; 13] = [
    power("bypass"),
    names("pitch", "Pitch", &["-12 st", "-7 st", "-5 st", "0 st", "+5 st", "+7 st", "+12 st"], 6),
    time("decay", "Decay", 500.0, 15_000.0, 388),
    percent("size", "Size", 0, 100, 55),
    percent("damping", "Damping", 0, 100, 35),
    percent("shimmer", "Shimmer", 0, 100, 55),
    percent("feedback", "Feedback", 0, 100, 55),
    switch("freeze", "Freeze", false),
    percent("mod", "Modulation", 0, 100, 35),
    names("sync", "Sync", &["Free", "1/1", "1/2", "1/4", "1/4T", "1/8", "1/16"], 0),
    // 0.05–8.00 Hz in 0.05 Hz steps: every step reads back losslessly ("0.30 Hz").
    Param { id: "rate", name: "Rate", scale: aq_ui::Scale::Even { min: 0.05, max: 8.0, steps: 159, digits: 2, unit: " Hz", low: "" }, start: 5 },
    percent("mix", "Mix", 0, 100, 30),
    // -0.3 dB at the default keeps the shimmer's opening within 1 dB of the dry sound (it was +1.1 dB at 0 dB).
    Param { id: "output", name: "Output", scale: aq_ui::Scale::Even { min: -12.0, max: 12.0, steps: 240, digits: 1, unit: " dB", low: "" }, start: 117 },
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("TAIL")
    .with_columns(6)
    .with_readouts(&[Readout::OutLevel])
    .with_dimmed_when(&DIM_RATE)
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Shimmer",
    short: "Shimmer",
    about: "Ambient algorithmic reverb with tuned feedback shifting up or down an octave, freeze, damping and stereo modulation",
    category: "Reverb",
    family: Space,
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
    ("Heavenly Pad", &[("pitch", "+12 st"), ("decay", "6.00 s"), ("size", "60"), ("damping", "30"), ("shimmer", "65"), ("feedback", "60"), ("mod", "35"), ("sync", "1/4"), ("mix", "30"), ("output", "-0.1")]),
    ("Glass Cathedral", &[("pitch", "+12 st"), ("decay", "9.00 s"), ("size", "75"), ("damping", "20"), ("shimmer", "80"), ("feedback", "70"), ("mod", "45"), ("sync", "1/2"), ("mix", "30"), ("output", "-2.0")]),
    ("Soft Choir", &[("pitch", "+7 st"), ("decay", "4.00 s"), ("size", "50"), ("damping", "45"), ("shimmer", "55"), ("feedback", "50"), ("mod", "30"), ("rate", "0.40"), ("mix", "28"), ("output", "-1.0")]),
    ("Falling Bells", &[("pitch", "-12 st"), ("decay", "5.50 s"), ("size", "55"), ("damping", "35"), ("shimmer", "70"), ("feedback", "58"), ("mod", "40"), ("sync", "1/8"), ("mix", "30"), ("output", "-1.5")]),
    ("Fifth Below", &[("pitch", "-7 st"), ("decay", "3.50 s"), ("size", "45"), ("damping", "40"), ("shimmer", "60"), ("feedback", "50"), ("mod", "25"), ("rate", "0.60"), ("mix", "26"), ("output", "-1.0")]),
    ("Air Chorus", &[("pitch", "+5 st"), ("decay", "3.00 s"), ("size", "40"), ("damping", "30"), ("shimmer", "45"), ("feedback", "45"), ("mod", "60"), ("sync", "1/4T"), ("mix", "26"), ("output", "-0.5")]),
    ("Octave Drift", &[("pitch", "+12 st"), ("decay", "12.00 s"), ("size", "85"), ("damping", "55"), ("shimmer", "75"), ("feedback", "72"), ("mod", "70"), ("rate", "0.90"), ("mix", "32"), ("output", "-0.5")]),
    ("Frozen Shimmer", &[("pitch", "+12 st"), ("decay", "8.00 s"), ("size", "65"), ("damping", "25"), ("shimmer", "70"), ("feedback", "65"), ("freeze", "On"), ("mod", "40"), ("sync", "1/4"), ("mix", "42"), ("output", "1")]),
    ("Dark Rise", &[("pitch", "+12 st"), ("decay", "7.00 s"), ("size", "70"), ("damping", "80"), ("shimmer", "60"), ("feedback", "62"), ("mod", "25"), ("sync", "1/1"), ("mix", "28"), ("output", "-2.0")]),
    ("Triplet Halo", &[("pitch", "+7 st"), ("decay", "5.00 s"), ("size", "55"), ("damping", "35"), ("shimmer", "65"), ("feedback", "55"), ("mod", "55"), ("sync", "1/4T"), ("mix", "26"), ("output", "-1.0")]),
    ("Small Sanctuary", &[("pitch", "+12 st"), ("decay", "2.20 s"), ("size", "28"), ("damping", "25"), ("shimmer", "40"), ("feedback", "35"), ("mod", "20"), ("rate", "0.75"), ("mix", "24")]),
    ("Low Drone", &[("pitch", "-5 st"), ("decay", "6.00 s"), ("size", "70"), ("damping", "50"), ("shimmer", "70"), ("feedback", "65"), ("mod", "35"), ("sync", "1/8"), ("mix", "30"), ("output", "-2.0")]),
    ("Sixteenth Sparkle", &[("pitch", "+12 st"), ("decay", "2.80 s"), ("size", "35"), ("damping", "15"), ("shimmer", "85"), ("feedback", "48"), ("mod", "75"), ("sync", "1/16"), ("mix", "26")]),
    ("Unison Ambience", &[("pitch", "0 st"), ("decay", "4.50 s"), ("size", "60"), ("damping", "40"), ("shimmer", "30"), ("feedback", "45"), ("mod", "35"), ("rate", "1.25"), ("mix", "26"), ("output", "-1.0")]),
    ("Endless Octaves", &[("pitch", "+12 st"), ("decay", "15.00 s"), ("size", "90"), ("damping", "40"), ("shimmer", "90"), ("feedback", "75"), ("mod", "50"), ("sync", "1/2"), ("mix", "32"), ("output", "-0.5")]),
];

// ------------------------------------------------------------------------------------------------------- the window

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let mid = r.cy();
    vec![
        Grip::up(Way::new("pitch", (mid + 34.0, 0.0), (mid - 34.0, 6.0)), r.x + 0.20 * r.w, v),
        Grip::across(Way::ratio("decay", (r.x + 0.34 * r.w, 500.0), (r.right() - 16.0, 15_000.0)), r.bottom() - 15.0, v).second(),
    ]
}

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

fn draw(p: &mut AqPaint) {
    machine::behind(p, &machine::AURORA, (0.5, 0.36), 1.0);
    let r = p.plot;
    let all = grips(r, &|id| p.value(id));
    let (step, glows, feedback, sway, frozen) = (p.value("pitch").round(), p.value("shimmer") / 100.0, p.value("feedback") / 100.0, p.value("mod") / 100.0, p.value("freeze") > 0.5);
    let (phase, light) = (p.telemetry.extra_readout(0).unwrap_or(0.0), ((picture::levels(p).1 + 48.0) / 42.0).clamp(0.15, 1.0));
    let (accent, second) = (p.ink(p.accent), p.ink(p.secondary));
    let g = Rect::new(r.x + 4.0, r.y + 4.0, r.w - 8.0, r.h - 9.0);
    p.c.fill_rrect(g, 6.0, picture::clear(picture::INK, 0.6));
    p.c.push_clip(g);
    let end = if frozen { g.right() } else { all[1].x };
    let rise = (r.cy() - all[0].y) * 0.92;
    // Dust in the light.
    let mut dice = picture::dice(0x51e7);
    for _ in 0..90 { let (x, y) = (g.x + g.w * dice.next_unit(), g.y + g.h * dice.next_unit()); p.c.fill_circle(x, y, 0.5 + 0.9 * dice.next_unit(), picture::clear(0xffffff, 0.05 + 0.25 * light * dice.next_unit() * (1.0 - (x - g.x) / g.w))); }
    for n in (0..7).rev() {
        let much = if n == 0 { 1.0 } else { glows.max(0.05) * (0.30 + 0.70 * feedback).powi(n - 1) };
        let (from, y0) = (g.x + 14.0 + 0.085 * g.w * n as f32, r.cy() - rise * n as f32);
        if y0 < g.y - 20.0 || y0 > g.bottom() + 20.0 || from > end { continue; }
        let ink = if n == 0 { picture::rgb(0xffffff) } else if n % 2 == 1 { accent } else { second };
        let wave = |t: f32| y0 + (2.0 + 7.0 * sway) * (std::f32::consts::TAU * (phase + 1.6 * t + 0.17 * n as f32)).sin() * t;
        let thick = |t: f32| (7.5 * (1.0 - t).max(0.0).powf(0.8) * (t / 0.07).min(1.0).powf(0.6) + 0.3) * (0.5 + 0.5 * much);
        for (wide, alpha) in [(3.2f32, 0.10f32), (1.9, 0.16), (1.0, 0.62)] {
            let up: Vec<(f32, f32)> = (0..=60).map(|k| { let t = (k as f32 / 60.0).powf(1.5); (from + (end - from) * t, wave(t) - wide * thick(t)) }).collect();
            let low = (0..=60).rev().map(|k| { let t = (k as f32 / 60.0).powf(1.5); (from + (end - from) * t, wave(t) + wide * thick(t)) });
            let shape: Vec<(f32, f32)> = up.into_iter().chain(low).collect();
            let (x0, x1, a) = (from, end.max(from + 1.0), 255.0 * alpha * much * (0.45 + 0.55 * light));
            p.c.fill_polygon_columns(&shape, &mut |x| ink.with_alpha((a * if frozen { 1.0 } else { (1.0 - (x - x0) / (x1 - x0)).clamp(0.0, 1.0) }) as u8));
        }
        picture::glow(p.c, from + 4.0, y0, 18.0, ink.with_alpha((120.0 * much * light) as u8));
    }
    p.c.pop_clip();
    let _ = step;
    picture::hold(p, &all);
    picture::asleep(p);
}

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;
/// The shared FDN's one-pole loop filter loses broadband energy on every pass; this brings the measured broadband
/// RT60 (Schroeder T20) back onto the Decay knob.
const DECAY_COMP: f32 = 1.19;
/// Wet level relative to dry at Mix 100 before the output trim.
const WET_GAIN: f32 = 0.8;
/// While Freeze holds, the shared reverb's decay is stretched to this so the captured sound stays; the input closes
/// almost completely, so the hold can never grow without limit.
const HOLD_RT60: f32 = 60.0;

#[derive(Clone, Copy)]
struct Targets {
    st: f32,
    rt60: f32,
    size: f32,
    damp: f32,
    shimmer_mix: f32,
    feedback: f32,
    mod_ms: f32,
    rate_hz: f32,
    mix: f32,
    output: f32,
}

pub struct AQShimmer {
    rate: f32,
    core: Fdn16,
    voc: Voices<1>,
    to: [Shift; 1],
    fb_l: f32,
    fb_r: f32,
    mod_l: DelayLine,
    mod_r: DelayLine,
    // smoothed controls
    st: f32,
    rt60: f32,
    size_ms: f32,
    damp_hz: f32,
    shimmer_mix: f32,
    feedback: f32,
    mod_ms: f32,
    rate_hz: f32,
    mix: f32,
    output: f32,
    hold: f32,
    stop_fade: f32,
    // applied to the shared core
    applied_st: f32,
    applied_rt60: f32,
    applied_size: f32,
    applied_damp: f32,
    applied_shimmer: f32,
    applied_feedback: f32,
    applied_hold: f32,
    // transport + phase
    phase: f64,
    mod_phase: f32,
    shown_phase: f32,
    shown_level: f32,
    was_playing: bool,
    stopped: bool,
    cleared: bool,
    fresh: bool,
    since: usize,
}

impl AQShimmer {
    fn targets(&self, p: &ParamView<'_>) -> Targets {
        Targets {
            st: PITCH_ST[p.i(P_PITCH).clamp(0, 6) as usize],
            rt60: p.f(P_DECAY) * 0.001 * DECAY_COMP,
            size: 24.0 + 56.0 * p.f(P_SIZE) / 100.0,
            damp: 16_000.0 * (700.0f32 / 16_000.0).powf(p.f(P_DAMP) / 100.0),
            shimmer_mix: p.f(P_SHIMMER) / 100.0,
            // The FDN already recirculates inside itself: a small external feedback keeps the loop stable (the full
            // 0.85 range would put the whole FDN back into itself and ring forever at its resonances).
            feedback: 0.055 * p.f(P_FEEDBACK) / 100.0,
            mod_ms: p.f(P_MOD) / 100.0 * 3.0,
            rate_hz: p.f(P_RATE).max(0.01),
            mix: p.f(P_MIX) / 100.0,
            output: 10f32.powf(p.f(P_OUTPUT) / 20.0),
        }
    }

    fn follow(&mut self, p: &ParamView<'_>) {
        let t = self.targets(p);
        let glide = |tau: f32| if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (tau * self.rate)).exp() };
        self.st += (t.st - self.st) * glide(0.05);
        self.rt60 += (t.rt60 - self.rt60) * glide(0.10);
        self.size_ms += (t.size - self.size_ms) * glide(0.10);
        self.damp_hz += (t.damp - self.damp_hz) * glide(0.08);
        self.shimmer_mix += (t.shimmer_mix - self.shimmer_mix) * glide(0.06);
        self.feedback += (t.feedback - self.feedback) * glide(0.08);
        self.mod_ms += (t.mod_ms - self.mod_ms) * glide(0.05);
        self.rate_hz += (t.rate_hz - self.rate_hz) * glide(0.03);
        self.mix += (t.mix - self.mix) * glide(0.03);
        self.output += (t.output - self.output) * glide(0.03);
        if self.fresh
            || (self.st - self.applied_st).abs() > 0.02
            || (self.rt60 / self.applied_rt60.max(1e-4) - 1.0).abs() > 4e-4
            || (self.size_ms - self.applied_size).abs() > 0.05
            || (self.damp_hz / self.applied_damp.max(20.0) - 1.0).abs() > 1e-3
            || (self.feedback - self.applied_feedback).abs() > 3e-4
            || (self.hold - self.applied_hold).abs() > 2e-3
        {
            let rt = self.rt60 + (HOLD_RT60 - self.rt60) * self.hold;
            self.core.set_rt60(rt.clamp(0.1, 60.0));
            self.core.set_damping(self.damp_hz.clamp(200.0, 0.45 * self.rate));
            self.core.set_size_ms(self.size_ms.clamp(20.0, 81.0));
            let pitch = 2f32.powf(self.st / 12.0);
            self.to = [Shift { on: true, pitch, vowel: pitch, robot: 0.0 }];
            self.applied_st = self.st;
            self.applied_rt60 = self.rt60;
            self.applied_size = self.size_ms;
            self.applied_damp = self.damp_hz;
            self.applied_feedback = self.feedback;
            self.applied_hold = self.hold;
        }
        if self.fresh || (self.shimmer_mix - self.applied_shimmer).abs() > 1e-3 {
            self.applied_shimmer = self.shimmer_mix;
        }
        self.fresh = false;
    }
}

impl AqEffect for AQShimmer {
    fn new(rate: f32) -> Self {
        // No delay-line modulation inside the FDN: the shimmer's movement is the synced modulation of its return,
        // and a steady FDN keeps the pitch-shifted copy exactly in tune.
        let mut core = Fdn16::new(rate, 3.2, 54.0, 7_500.0, 0.0);
        core.set_rt60(4.5 * DECAY_COMP);
        core.set_damping(5_000.0);
        core.set_size_ms(55.0);
        AQShimmer {
            rate,
            core,
            voc: Voices::new(rate),
            to: [Shift { on: true, pitch: 1.0, vowel: 1.0, robot: 0.0 }],
            fb_l: 0.0,
            fb_r: 0.0,
            mod_l: DelayLine::from_ms(rate, 8.0),
            mod_r: DelayLine::from_ms(rate, 8.0),
            st: 12.0,
            rt60: 4.5 * DECAY_COMP,
            size_ms: 55.0,
            damp_hz: 5_000.0,
            shimmer_mix: 0.55,
            feedback: 0.055 * 0.55,
            mod_ms: 1.05,
            rate_hz: 0.30,
            mix: 0.30,
            output: 1.0,
            hold: 0.0,
            stop_fade: 1.0,
            applied_st: 12.0,
            applied_rt60: 4.5 * DECAY_COMP,
            applied_size: 55.0,
            applied_damp: 5_000.0,
            applied_shimmer: 0.55,
            applied_feedback: 0.055 * 0.55,
            applied_hold: 0.0,
            phase: 0.0,
            mod_phase: 0.0,
            shown_phase: 0.0,
            shown_level: 0.0,
            was_playing: false,
            stopped: false,
            cleared: false,
            fresh: true,
            since: 0,
        }
    }

    fn reset(&mut self) {
        self.core.reset();
        self.voc.reset();
        self.fb_l = 0.0;
        self.fb_r = 0.0;
        self.mod_l.reset();
        self.mod_r.reset();
        self.applied_st = f32::NAN;
        self.applied_rt60 = -1.0;
        self.applied_size = -1.0;
        self.applied_damp = -1.0;
        self.applied_shimmer = -1.0;
        self.applied_feedback = -1.0;
        self.applied_hold = -1.0;
        self.phase = 0.0;
        self.mod_phase = 0.0;
        self.shown_phase = 0.0;
        self.shown_level = 0.0;
        self.hold = 0.0;
        self.stop_fade = 1.0;
        self.was_playing = false;
        self.stopped = false;
        self.cleared = false;
        self.fresh = true;
        self.since = 0;
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        let sync = p.i(P_SYNC).clamp(0, 6) as usize;
        let cycle = CYCLE[sync];
        let tempo = cx.tempo.clamp(20.0, 999.0);
        let beat_step = f64::from(tempo) / 60.0 / f64::from(self.rate);
        let tempo_hz = f64::from(tempo) / 60.0 / cycle.max(1e-9);
        let playing = cx.beats.is_some();
        if self.was_playing && !playing {
            self.stopped = true;
            self.stop_fade = 1.0;
        }
        if playing {
            self.stopped = false;
        }
        self.was_playing = playing;
        let freeze_on = p.on(P_FREEZE) && !self.stopped;
        let rate = f64::from(self.rate);
        let stop_step = 1.0 / (0.080 * self.rate);
        let return_step = 1.0 / (0.030 * self.rate);
        let mut shown = self.shown_phase;
        let mut level_acc = 0f32;
        for i in 0..n {
            if self.since % STRIDE == 0 {
                self.follow(&p);
            }
            self.since = self.since.wrapping_add(1);
            let hold_target = if freeze_on { 1.0 } else { 0.0 };
            self.hold += (hold_target - self.hold) * (1.0 - (-1.0 / (0.012 * self.rate)).exp());
            if self.stopped {
                self.stop_fade = (self.stop_fade - stop_step).max(0.0);
                if self.stop_fade <= 0.0 && !self.cleared {
                    self.core.reset();
                    self.voc.reset();
                    self.fb_l = 0.0;
                    self.fb_r = 0.0;
                    self.mod_l.reset();
                    self.mod_r.reset();
                    self.cleared = true;
                }
            } else {
                self.stop_fade = (self.stop_fade + return_step).min(1.0);
                self.cleared = false;
            }
            let phase: f64 = if cycle > 0.0 {
                match cx.beats {
                    Some(at) => ((at + beat_step * i as f64) / cycle).rem_euclid(1.0),
                    None => {
                        let p0 = self.phase;
                        self.phase = (self.phase + tempo_hz / rate).fract();
                        p0
                    }
                }
            } else {
                let p0 = self.phase;
                self.phase = (self.phase + f64::from(self.rate_hz) / rate).fract();
                p0
            };
            shown = phase as f32;
            // The modulation follows the phase through a short glide: Sync or Rate changes never jump the read.
            let ph_true = phase as f32;
            if self.since == 1 {
                self.mod_phase = ph_true;
            }
            let dph = (ph_true - self.mod_phase + 1.5).rem_euclid(1.0) - 0.5;
            let mph = (self.mod_phase + dph * (1.0 - (-1.0 / (0.015 * self.rate)).exp())).rem_euclid(1.0);
            self.mod_phase = mph;
            let (xl, xr) = (left[i], right[i]);
            // Freeze: the external input closes and the reverb's decay stretches to HOLD_RT60, so what was playing
            // stays without the loop ever growing.
            let ext = (1.0 - 0.95 * self.hold) * if self.stopped { 0.0 } else { 1.0 };
            // What is held isn't fed: otherwise it would grow by itself.
            let back = self.feedback * (1.0 - self.hold);
            let in_l = xl * ext + back * self.fb_l;
            let in_r = xr * ext + back * self.fb_r;
            let (wl0, wr0) = self.core.process_stereo(in_l, in_r);
            // The pitch-shifted copies (`aq_suite::voices`) feed the parallel path and the feedback.
            let sm = self.voc.tick(0.5 * (wl0 + wr0), &self.to)[0];
            let (sl, sr) = (sm, sm);
            self.fb_l = soft_limit(sl, 1.0, 2.0);
            self.fb_r = soft_limit(sr, 1.0, 2.0);
            let (wl0, wr0) = (
                soft_limit(wl0 + self.shimmer_mix * sl, 4.0, 8.0),
                soft_limit(wr0 + self.shimmer_mix * sr, 4.0, 8.0),
            );
            // Synced stereo modulation of the wet return.
            let ph = mph;
            let depth = self.mod_ms.max(0.0);
            let (dl_ms, dr_ms) = (
                depth * (0.55 + 0.45 * (std::f32::consts::TAU * ph).sin()),
                depth * (0.55 + 0.45 * (std::f32::consts::TAU * (ph + 0.25)).sin()),
            );
            self.mod_l.write(wl0);
            self.mod_r.write(wr0);
            let wl = self.mod_l.read_cubic(dl_ms * 0.001 * self.rate);
            let wr = self.mod_r.read_cubic(dr_ms * 0.001 * self.rate);
            let theta = self.mix * FRAC_PI_2;
            let (dg, wg) = (theta.cos(), theta.sin() * WET_GAIN * self.stop_fade);
            let out_l = soft_limit(flush((xl * dg + wl * wg) * self.output), 0.94, 0.985);
            let out_r = soft_limit(flush((xr * dg + wr * wg) * self.output), 0.94, 0.985);
            left[i] = if out_l.is_finite() { out_l } else { 0.0 };
            right[i] = if out_r.is_finite() { out_r } else { 0.0 };
            level_acc += (wl.abs() + wr.abs()) * 0.5;
        }
        self.shown_phase = shown;
        self.shown_level = (level_acc / n.max(1) as f32 * 8.0).clamp(0.0, 1.0);
        cx.telemetry.readout(readout::EXTRA_1, shown);
        cx.telemetry.readout(readout::EXTRA_2, self.shown_level);
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-shimmer";
    const VST3_ID: [u8; 16] = [0x2c, 0xc7, 0xdc, 0x8e, 0xbe, 0x4f, 0x09, 0x00, 0x66, 0x34, 0x4e, 0x7f, 0xc3, 0xec, 0xa3, 0xb5];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Reverb,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Reverb,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = AQShimmer;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{cents_over, exact_pitch, high_band_db, impulse, level_at, max_step, null_db, rms, sine, song, white_noise, Stereo};
    use aq_suite::bench::{run_effect, run_effect_events, Playing};
    use aq_suite::core::NoTelemetry;
    use aq_suite::gate1::{audit_effect, FxProfile};
    use aq_suite::loudness::ShortTerm;
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;

    fn steps(settings: &[(&'static str, &'static str)]) -> Vec<i32> {
        let owned: Vec<(&'static str, &'static str)> = settings.to_vec();
        let leaked: &'static [(&'static str, &'static str)] = Box::leak(owned.into_boxed_slice());
        resolve_params(&PARAMS, Box::leak(Box::new([("Test", leaked)]))).remove(0).steps
    }

    fn play(settings: &[(&'static str, &'static str)], input: &Stereo) -> Stereo {
        run_effect::<AQShimmer>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    #[test]
    fn default_and_first_preset_open_within_one_db_at_every_rate() {
        // Same loudness probe as the outside harness (and close to the external control): the default and Heavenly Pad
        // keep the level of the dry sound within 1 dB at every sample rate.
        let _song = Playing::at(Some(120.0));
        let none: &'static [(&'static str, &'static str)] = &[];
        let first: &'static [(&'static str, &'static str)] = Box::leak(PRESETS[0].1.to_vec().into_boxed_slice());
        let mut bad = Vec::new();
        for rate in [44_100.0f32, 48_000.0, 96_000.0, 192_000.0] {
            let music = song(rate, 3 * rate as usize);
            let loud = |v: &Stereo| {
                let mut m = ShortTerm::new(rate);
                v.l.iter().zip(&v.r).for_each(|(l, r)| m.push(*l, *r));
                f64::from(m.lufs())
            };
            let before = loud(&music);
            for (name, opts) in [("default", none), ("Heavenly Pad", first)] {
                let st = steps(opts);
                let out = run_effect_events::<AQShimmer>(rate, &PARAMS, &st, &music, 64, None, &[], &NoTelemetry);
                let change = loud(&out) - before;
                eprintln!("AQ Shimmer {name} opens {change:+.2} dB at {rate:.0} Hz");
                if change.abs() > 1.0 {
                    bad.push(format!("{name} at {rate:.0} Hz: {change:+.2} dB"));
                }
            }
        }
        assert!(bad.is_empty(), "AQ Shimmer opens outside ±1 dB: {}", bad.join("; "));
    }

    fn rt60_of(ir: &[f32], rate: f32) -> f32 {
        let mut energy = vec![0f64; ir.len() + 1];
        for i in (0..ir.len()).rev() {
            energy[i] = energy[i + 1] + f64::from(ir[i]).powi(2);
        }
        let total = energy[0];
        let level = |at: usize| 10.0 * (energy[at] / total).max(1e-30).log10();
        let find = |target: f64| (0..ir.len()).find(|i| level(*i) <= target).unwrap_or(ir.len() - 1);
        let (a, b) = (find(-5.0), find(-25.0));
        60.0 * (b as f32 - a as f32) / (20.0 * rate)
    }

    fn wet_ir(settings: &[(&'static str, &'static str)], frames: usize) -> Stereo {
        let base = [("mix", "100"), ("mod", "0"), ("shimmer", "0"), ("feedback", "0"), ("pitch", "0 st"), ("damping", "0"), ("size", "55"), ("freeze", "Off"), ("output", "0"), ("decay", "4.50 s")];
        let all: Vec<_> = base.iter().filter(|o| settings.iter().all(|s| s.0 != o.0)).chain(settings).copied().collect();
        let leaked: &'static [(&str, &str)] = Box::leak(all.into_boxed_slice());
        let inp = Stereo { l: impulse(frames, 0, 1.0), r: impulse(frames, 0, 1.0) };
        play(leaked, &inp)
    }

    #[test]
    fn gate1_shimmer() {
        let profile = FxProfile { tail_s: 8.0, max_peak: 2.0, latency_48k: 0, click_limit: 1.5, presets: (12, 20), song: Some(120.0), probe: 32_768, ..FxProfile::BASE };
        audit_effect::<AQShimmer>("AQ Shimmer", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn decay_is_the_knob_and_damping_darkens_the_tail() {
        for (text, want) in [("1.00 s", 1.0f32), ("3.00 s", 3.0), ("6.00 s", 6.0), ("10.00 s", 10.0)] {
            let frames = ((want * 1.8).max(2.0) * RATE) as usize;
            let leaked: &'static [(&str, &str)] = Box::leak(Box::new([("decay", text)]));
            let ir = wet_ir(leaked, frames);
            let got = rt60_of(&ir.l[..frames], RATE);
            eprintln!("shimmer decay {text}: measured {got:.2} s");
            assert!((got - want).abs() / want < 0.10, "decay {text}: measured {got:.2} s, want {want:.2} s");
        }
        // Damping: bright tail against dark tail on white noise.
        let noise = Stereo { l: white_noise(0x51a7, 0.16, 96_000), r: white_noise(0x9e37, 0.16, 96_000) };
        let band = |damp: &'static str| -> f64 {
            let leaked: &'static [(&str, &str)] = Box::leak(Box::new([("damping", damp), ("shimmer", "0"), ("feedback", "0"), ("pitch", "0 st"), ("mod", "0"), ("mix", "100"), ("decay", "3.00 s")]));
            high_band_db(&play(leaked, &noise).l[9_600..90_000], RATE, 4_000.0)
        };
        let (bright, dark) = (band("0"), band("100"));
        eprintln!("shimmer high band: 0 -> {bright:.1} dB, 100 -> {dark:.1} dB");
        assert!(bright - dark > 8.0, "Damping 100 must darken the tail: {bright:.1} vs {dark:.1}");
    }

    #[test]
    fn the_pitch_feedback_shifts_the_tail_in_tune() {
        // A steady 440 Hz tone, all wet, one pitch choice at a time: once the reverb is driven (1.25..2 s), the shifted
        // tail's strongest partial sits at 440 * 2^(st/12), within 2 cents. The measured window is during the note: a
        // free-decaying FDN tail spreads over the few cents of its own modes (a reverb property, not a shift error).
        for (name, st) in [("-12 st", -12.0f32), ("-7 st", -7.0), ("0 st", 0.0), ("+7 st", 7.0), ("+12 st", 12.0)] {
            let leaked: &'static [(&str, &str)] = Box::leak(Box::new([
                ("pitch", name), ("decay", "4.50 s"), ("size", "55"), ("damping", "10"), ("shimmer", "100"), ("feedback", "70"), ("mod", "0"), ("mix", "100"), ("output", "0"), ("sync", "1/4"), ("freeze", "Off"),
            ]));
            let mut input = Stereo::silence(120_000);
            for i in 0..96_000 {
                let v = 0.3 * (std::f32::consts::TAU * 440.0 * i as f32 / RATE).sin();
                input.l[i] = v;
                input.r[i] = v;
            }
            let _song = Playing::at(Some(120.0));
            let out = play(leaked, &input);
            let tail = &out.l[60_000..96_000];
            let target = 440.0 * 2f64.powf(f64::from(st) / 12.0);
            let got = exact_pitch(tail, RATE, target);
            let cents = cents_over(got, target);
            eprintln!("pitch {name}: measured {got:.2} Hz, {cents:+.2} cents from {target:.2} Hz");
            assert!(cents.abs() < 2.0, "pitch {name}: {got:.2} Hz is {cents:+.2} cents from {target:.2} Hz");
        }
        // And the pitch choice really changes the sound.
        let tone = Stereo::from_mono(sine(440.0, 0.25, 48_000, RATE));
        let up = play(&[("pitch", "+12 st"), ("shimmer", "100"), ("feedback", "65"), ("mix", "100"), ("mod", "0")], &tone);
        let down = play(&[("pitch", "-12 st"), ("shimmer", "100"), ("feedback", "65"), ("mix", "100"), ("mod", "0")], &tone);
        assert!(null_db(&up.l[12_000..], &down.l[12_000..]) > -15.0, "an octave up and an octave down must sound different");
    }

    #[test]
    fn modulation_moves_the_wet_and_sync_follows_the_song() {
        let tone = Stereo::from_mono(sine(1_000.0, 0.2, 48_000, RATE));
        let still = play(&[("mix", "100"), ("mod", "0"), ("feedback", "0"), ("shimmer", "0"), ("pitch", "0 st"), ("sync", "1/4")], &tone);
        let moved = play(&[("mix", "100"), ("mod", "100"), ("feedback", "0"), ("shimmer", "0"), ("pitch", "0 st"), ("sync", "1/4")], &tone);
        assert!(null_db(&still.l[24_000..], &moved.l[24_000..]).max(null_db(&still.r[24_000..], &moved.r[24_000..])) > -25.0, "Modulation 100 must move the wet return");
        let (a, b) = (level_at(&still.l[24_000..], 1_000.0, RATE), level_at(&moved.l[24_000..], 1_000.0, RATE));
        assert!(a > b * 1.15, "modulation must spread the carrier: {a:.4} -> {b:.4}");

        let tm = aq_ui::AqTelemetry::default();
        for (name, cycle) in [("1/1", 4.0f64), ("1/2", 2.0), ("1/4", 1.0), ("1/4T", 2.0 / 3.0), ("1/8", 0.5), ("1/16", 0.25)] {
            let st = steps(&[("sync", name)]);
            let run = |block: usize, start: f64, frames: usize| -> f32 {
                let mut dsp = AQShimmer::new(RATE);
                dsp.reset();
                let (mut l, mut r) = (vec![0.01f32; frames], vec![0.01f32; frames]);
                let mut at = 0usize;
                while at < frames {
                    let to = (at + block).min(frames);
                    let beats = Some(start + at as f64 / f64::from(RATE) * 2.0);
                    let params = ParamView { steps: &st, defs: &PARAMS };
                    let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats, hq: false, sidechain: None, midi: &[], telemetry: &tm, sample: at as u64 };
                    dsp.process(&mut l[at..to], &mut r[at..to], &mut cx);
                    at = to;
                }
                tm.extra_readout(0).expect("phase")
            };
            let len = 33_600usize;
            let a = run(480, 2.0, len);
            let b = run(128, 2.0, len);
            let want = ((2.0 + (len - 1) as f64 / f64::from(RATE) * 2.0) / cycle).rem_euclid(1.0) as f32;
            assert!((a - want).abs() < 0.002 && (b - want).abs() < 0.002, "{name}: {a:.4}/{b:.4}, want {want:.4}");
            let elsewhere = run(480, 1.0, len + 24_000);
            assert!((elsewhere - a).abs() < 0.002, "{name}: phase follows the place: {elsewhere:.4} vs {a:.4}");
            let early = run(480, 2.0 + 0.25 * cycle, len);
            let d = (early - a).rem_euclid(1.0);
            assert!((d - 0.25).abs() < 0.01, "{name}: advance quarter cycle -> {d:.4}");
        }
        // Free at 0.50 Hz for 1 s: half a turn.
        let st = steps(&[("sync", "Free"), ("rate", "0.50")]);
        let mut dsp = AQShimmer::new(RATE);
        dsp.reset();
        let (mut l, mut r) = (vec![0.01f32; 48_000], vec![0.01f32; 48_000]);
        let mut at = 0usize;
        while at < 48_000 {
            let to = (at + 480).min(48_000);
            let params = ParamView { steps: &st, defs: &PARAMS };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &tm, sample: at as u64 };
            dsp.process(&mut l[at..to], &mut r[at..to], &mut cx);
            at = to;
        }
        let ph = tm.extra_readout(0).unwrap();
        assert!((ph - 0.5).abs() < 0.01, "Free 0.50 Hz for 1 s: {ph:.3}");
    }

    #[test]
    fn freeze_holds_when_playing_and_lets_go_to_silence_when_the_song_stops() {
        // 60 s at the maximum of everything: strong input for a second, freeze on; then the song stops and the input
        // stops. Bounded throughout, silent at the end.
        let st = steps(&[
            ("pitch", "+12 st"), ("decay", "15.00 s"), ("size", "100"), ("damping", "100"), ("shimmer", "100"), ("feedback", "100"),
            ("freeze", "On"), ("mod", "100"), ("sync", "1/16"), ("rate", "8.00"), ("mix", "100"), ("output", "12"),
        ]);
        let total = 60usize * 48_000;
        let mut dsp = AQShimmer::new(RATE);
        dsp.reset();
        let (mut early, mut late) = (0f32, 0f32);
        let mut at = 0usize;
        while at < total {
            let to = (at + 240).min(total);
            let mut l = vec![0f32; to - at];
            let mut r = vec![0f32; to - at];
            if at < 48_000 {
                for (k, (sl, sr)) in l.iter_mut().zip(r.iter_mut()).enumerate() {
                    let t = (at + k) as f32 / RATE;
                    *sl = 0.8 * (std::f32::consts::TAU * 220.0 * t).sin() + 0.15 * (std::f32::consts::TAU * 1_300.0 * t).sin();
                    *sr = 0.8 * (std::f32::consts::TAU * 330.0 * t).sin();
                }
            }
            let beats = if at < 48_000 { Some(at as f64 / f64::from(RATE) * 2.0) } else { None };
            let params = ParamView { steps: &st, defs: &PARAMS };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
            dsp.process(&mut l, &mut r, &mut cx);
            assert!(l.iter().chain(&r).all(|v| v.is_finite()), "non-finite at {} s", at / 48_000);
            let p = l.iter().chain(&r).fold(0f32, |m, v| m.max(v.abs()));
            if at < 48_000 { early = early.max(p); } else if at >= 48_000 + 8_000 { late = late.max(p); }
            at = to;
        }
        eprintln!("shimmer freeze 60 s: peak during input {early:.3}, after stop {late:.6}");
        assert!(early > 0.05, "the frozen shimmer must have built up: {early}");
        assert!(early <= 0.99 && late <= 0.99, "bounded throughout: {early} / {late}");
        assert!(late < 1e-4, "the wet path must be silent once the song has stopped: {late}");

        // While the song plays, Freeze holds the shimmer; without it the sound decays.
        let held = |freeze: &'static str| -> (f64, f64) {
            let st = steps(match freeze {
                "On" => &[("pitch", "+12 st"), ("decay", "3.00 s"), ("size", "55"), ("damping", "30"), ("shimmer", "70"), ("feedback", "65"), ("freeze", "On"), ("mod", "20"), ("sync", "1/8"), ("mix", "100"), ("output", "0")],
                _ => &[("pitch", "+12 st"), ("decay", "3.00 s"), ("size", "55"), ("damping", "30"), ("shimmer", "70"), ("feedback", "65"), ("freeze", "Off"), ("mod", "20"), ("sync", "1/8"), ("mix", "100"), ("output", "0")],
            });
            let mut dsp = AQShimmer::new(RATE);
            dsp.reset();
            let frames = 6 * 48_000;
            let mut out = vec![0f32; frames];
            let mut at = 0usize;
            while at < frames {
                let to = (at + 480).min(frames);
                let mut l: Vec<f32> = (0..to - at).map(|k| if at + k < 24_000 { 0.5 * (std::f32::consts::TAU * 330.0 * (at + k) as f32 / RATE).sin() } else { 0.0 }).collect();
                let mut r = l.clone();
                let beats = Some(at as f64 / f64::from(RATE) * 2.0);
                let params = ParamView { steps: &st, defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                dsp.process(&mut l, &mut r, &mut cx);
                out[at..to].copy_from_slice(&l);
                at = to;
            }
            (rms(&out[36_000..60_000]), rms(&out[240_000..264_000]))
        };
        let (on_early, on_late) = held("On");
        let (off_early, off_late) = held("Off");
        eprintln!("shimmer freeze: On {on_early:.4} -> {on_late:.4}; Off {off_early:.4} -> {off_late:.4}");
        assert!(on_early > 0.005 && on_late > 0.3 * on_early, "Freeze On must hold the shimmer: {on_early:.4} -> {on_late:.4}");
        assert!(off_late < 0.05 * off_early.max(1e-9), "Freeze Off must let it decay: {off_early:.4} -> {off_late:.4}");
    }

    #[test]
    fn silence_in_is_silence_and_mix_output_and_extremes_behave() {
        let quiet = play(&[], &Stereo::silence(96_000));
        assert!(quiet.peak() == 0.0, "silence in must stay exactly silent: {}", quiet.peak());
        let noise = Stereo { l: white_noise(11, 0.2, 48_000), r: white_noise(17, 0.2, 48_000) };
        let dry = play(&[("mix", "0"), ("output", "0")], &noise);
        assert!(null_db(&dry.l, &noise.l) < -120.0 && null_db(&dry.r, &noise.r) < -120.0, "Mix 0 must be the dry sound");
        let up = play(&[("mix", "0"), ("output", "6")], &noise);
        let ratio = 20.0 * (rms(&up.l) / rms(&noise.l)).log10();
        assert!((ratio - 6.0).abs() < 0.05, "Output 6 dB gave {ratio:.2} dB");
        let extremes: &'static [(&str, &str)] = Box::leak(Box::new([
            ("pitch", "-12 st"), ("decay", "15.00 s"), ("size", "100"), ("damping", "0"), ("shimmer", "100"), ("feedback", "100"), ("freeze", "Off"),
            ("mod", "100"), ("sync", "1/16"), ("rate", "8.00"), ("mix", "100"), ("output", "12"),
        ]));
        let out = play(extremes, &song(RATE, 10 * 48_000));
        assert!(out.iter().all(|x| x.is_finite()), "non-finite at the extremes");
        assert!(out.peak() <= 0.99, "ceiling must hold: {}", out.peak());
    }

    #[test]
    fn presets_are_musical_and_distinct_at_120_bpm() {
        let _song = Playing::at(Some(120.0));
        let music = song(RATE, 96_000);
        let mut outputs = Vec::new();
        for (name, changes) in PRESETS {
            let leaked: &'static [(&str, &str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let out = play(leaked, &music);
            assert!(out.l.iter().chain(&out.r).all(|x| x.is_finite()));
            assert!(out.peak() < 1.0, "{name}: peak {} on a -6 dBFS song", out.peak());
            outputs.push((name, out));
            let st = steps(leaked);
            let sync = st[P_SYNC] as usize;
            if sync == 0 {
                for synced in [0.5f32, 1.0, 2.0, 3.0, 4.0, 8.0] {
                    let rate = PARAMS[P_RATE].value(st[P_RATE]);
                    assert!((rate - synced).abs() > 0.02, "{name}: Free rate {rate} Hz is a Sync rate at 120 BPM");
                }
            }
        }
        for i in 0..outputs.len() {
            for j in i + 1..outputs.len() {
                let d = null_db(&outputs[i].1.l, &outputs[j].1.l).max(null_db(&outputs[i].1.r, &outputs[j].1.r));
                assert!(d > -30.0, "{} and {} sound too alike at 120 BPM ({d:.1} dB)", outputs[i].0, outputs[j].0);
            }
        }
    }

    #[test]
    fn knobs_and_presets_move_without_clicks() {
        let frames = 72_000;
        let input = Stereo::from_mono((0..frames).map(|i| {
            let t = i as f32 / RATE;
            0.42 * (std::f32::consts::TAU * 110.0 * t).sin() + 0.18 * (std::f32::consts::TAU * 330.0 * t + 0.7).sin() + 0.08 * (std::f32::consts::TAU * 997.0 * t + 1.3).sin()
        }).collect());
        let steady = play(&[], &input);
        let natural = max_step(&Stereo { l: steady.l[24_000..36_000].to_vec(), r: steady.r[24_000..36_000].to_vec() });
        let moves: &[(&'static str, &'static str, &'static str)] = &[
            ("pitch", "+12 st", "-12 st"), ("decay", "1.00 s", "12.00 s"), ("size", "10", "100"), ("damping", "0", "100"), ("shimmer", "0", "100"),
            ("feedback", "0", "100"), ("freeze", "Off", "On"), ("mod", "0", "100"), ("sync", "Free", "1/16"), ("rate", "0.10", "6.00"), ("mix", "5", "100"), ("output", "-10", "8"),
        ];
        for (id, from, to) in moves {
            let mk = |val: &'static str| -> &'static [(&'static str, &'static str)] { Box::leak(Box::new([(*id, val)])) };
            let (a, b) = (steps(mk(from)), steps(mk(to)));
            let mut dsp = AQShimmer::new(RATE);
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
            assert!(click <= natural * 2.0 + 0.02, "{id} {from}->{to} clicked: jump {click:.4} vs natural {natural:.4}");
        }
    }

    #[test]
    fn every_handle_of_the_picture_moves_what_it_says() {
        aq_suite::picture::proof::<Plugin>(grips);
    }
}
