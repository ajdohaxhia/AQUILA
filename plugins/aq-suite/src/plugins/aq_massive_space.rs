// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Massive Space: cosmic ultra-long echoes and reverb with density, warp modulation, stereo expansion and a freeze
//! hold that lets go when the song stops.
//!
//! The engine is a long stereo feedback delay pair with all-pass diffusion on the way in and on the way out, a one-pole
//! damping filter inside the loop and a cross-feed matrix for the stereo expansion. Density turns clean echoes into a
//! dense wash; Decay sets the RT60 the echoes lose along the loop; Warp moves the loop's read position with the synced
//! phase, which bends the pitch of every repeat. The structure follows the feedback-delay and all-pass reverberation
//! practice of M. R. Schroeder, "Natural sounding artificial reverberation", Journal of the Audio Engineering Society
//! 10(3), 1962; J. Dattorro, "Effect Design, Part 1: Reverberator and Other Filters", Journal of the Audio Engineering
//! Society 45(9), 1997; and U. Zölzer (ed.), "DAFX: Digital Audio Effects", Wiley, 2nd edition, 2011.
//!
//! Freeze holds what is in the loop by closing the input and raising the loop gain, always bounded by soft limiters. When
//! Sync is set, the echo time and the warp phase come from the song's beat position, so the same place in the song
//! always gives the same echo and the same warp. When the song stops (the host stops reporting beats after reporting
//! them), the hold lets go and the wet path fades to silence. The picture shows the echo train, the warp wave at its
//! real phase and the measured output tail.
//!
//! The picture is the echoes that melt: each a light that is larger and softer than the one before it, by Density, on a wave
//! as high as Warp; with Freeze they stay. The handles are Warp, and Time where it isn't the song's.

use std::f32::consts::FRAC_PI_2;

use aq_dsp::delay::{AllpassDiffuser, DelayLine};
use aq_dsp::math::{flush, soft_limit};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx, readout};
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::machine;
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::control::{decibels, names, percent, switch, time};
use aq_ui::power;
use aq_ui::{AqAct, AqDimRule, AqLayout, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Rect};

const P_DENSITY: usize = 1;
const P_DECAY: usize = 2;
const P_TIME: usize = 3;
const P_SYNC: usize = 4;
const P_WARP: usize = 5;
const P_RATE: usize = 6;
const P_STEREO: usize = 7;
const P_DAMP: usize = 8;
const P_FREEZE: usize = 9;
const P_MIX: usize = 10;
const P_OUTPUT: usize = 11;

/// Beats per cycle for each Sync choice; 0 runs at Rate.
const CYCLE: [f64; 7] = [0.0, 4.0, 2.0, 1.0, 2.0 / 3.0, 0.5, 0.25];
const TIME_MIN: f32 = 30.0;
const TIME_MAX: f32 = 2_000.0;

pub const PARAMS: [Param; 12] = [
    power("bypass"),
    percent("density", "Density", 0, 100, 55),
    time("decay", "Decay", 1_000.0, 40_000.0, 338),
    time("time", "Time", 30.0, 2_000.0, 377),
    names("sync", "Sync", &["Free", "1/1", "1/2", "1/4", "1/4T", "1/8", "1/16"], 3),
    percent("warp", "Warp", 0, 100, 30),
    // 0.05–4.00 Hz in 0.05 Hz steps: every step reads back losslessly ("0.30 Hz").
    Param { id: "rate", name: "Rate", scale: aq_ui::Scale::Even { min: 0.05, max: 4.0, steps: 79, digits: 2, unit: " Hz", low: "" }, start: 5 },
    percent("stereo", "Stereo", 0, 100, 70),
    percent("damp", "Damp", 0, 100, 35),
    switch("freeze", "Freeze", false),
    percent("mix", "Mix", 0, 100, 30),
    decibels("output", "Output", -12, 12, 0),
];

const DIM: [AqDimRule; 12] = [
    AqDimRule::when("time", "sync", 1), AqDimRule::when("time", "sync", 2), AqDimRule::when("time", "sync", 3),
    AqDimRule::when("time", "sync", 4), AqDimRule::when("time", "sync", 5), AqDimRule::when("time", "sync", 6),
    AqDimRule::when("rate", "sync", 1), AqDimRule::when("rate", "sync", 2), AqDimRule::when("rate", "sync", 3),
    AqDimRule::when("rate", "sync", 4), AqDimRule::when("rate", "sync", 5), AqDimRule::when("rate", "sync", 6),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("ECHOES")
    .with_columns(6)
    .with_readouts(&[Readout::OutLevel])
    .with_dimmed_when(&DIM)
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Massive Space",
    short: "Massive Space",
    about: "Cosmic ultra-long delay and reverb with density, warp modulation, stereo expansion and a freeze control",
    category: "Reverb",
    family: Space,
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
    ("Cosmic Horizon", &[("density", "68"), ("decay", "10.00 s"), ("sync", "1/2"), ("warp", "40"), ("stereo", "80"), ("damp", "25"), ("mix", "28"), ("output", "-1.0")]),
    ("Infinite Echoes", &[("density", "20"), ("decay", "14.00 s"), ("sync", "1/4"), ("warp", "25"), ("stereo", "60"), ("damp", "40"), ("mix", "30"), ("output", "-1.0")]),
    ("Nebula Wash", &[("density", "95"), ("decay", "18.00 s"), ("sync", "1/8"), ("warp", "55"), ("stereo", "100"), ("damp", "55"), ("mix", "32"), ("output", "-2.0")]),
    ("Dub Millennium", &[("density", "45"), ("decay", "6.00 s"), ("sync", "1/4T"), ("warp", "70"), ("stereo", "75"), ("damp", "45"), ("mix", "34"), ("output", "-1.0")]),
    ("Space Bells", &[("density", "35"), ("decay", "5.00 s"), ("sync", "1/16"), ("warp", "20"), ("stereo", "90"), ("damp", "15"), ("mix", "26")]),
    ("Slow Orbit", &[("density", "50"), ("decay", "20.00 s"), ("sync", "1/1"), ("warp", "85"), ("stereo", "85"), ("damp", "60"), ("mix", "30"), ("output", "-2.5")]),
    ("Drifting Trail", &[("density", "70"), ("decay", "12.00 s"), ("sync", "Free"), ("time", "380 ms"), ("warp", "45"), ("rate", "0.35"), ("stereo", "70"), ("damp", "35"), ("mix", "30"), ("output", "-1.5")]),
    ("Wide Horizon", &[("density", "25"), ("decay", "15.00 s"), ("sync", "Free"), ("time", "720 ms"), ("warp", "30"), ("rate", "0.60"), ("stereo", "90"), ("damp", "30"), ("mix", "30"), ("output", "-1.5")]),
    ("Short Comet", &[("density", "15"), ("decay", "3.00 s"), ("sync", "1/16"), ("warp", "15"), ("stereo", "55"), ("damp", "20"), ("mix", "28")]),
    ("Dark Matter", &[("density", "85"), ("decay", "25.00 s"), ("sync", "1/2"), ("warp", "40"), ("stereo", "80"), ("damp", "90"), ("mix", "32"), ("output", "-2.5")]),
    ("Frozen Cosmos", &[("density", "80"), ("decay", "12.00 s"), ("sync", "1/4"), ("warp", "35"), ("stereo", "90"), ("damp", "40"), ("freeze", "On"), ("mix", "40"), ("output", "0.5")]),
    ("Glass Orbit", &[("density", "90"), ("decay", "9.00 s"), ("sync", "1/8"), ("warp", "65"), ("stereo", "100"), ("damp", "10"), ("mix", "28")]),
    ("Slap From Space", &[("density", "10"), ("decay", "1.50 s"), ("sync", "Free"), ("time", "180 ms"), ("warp", "10"), ("rate", "0.25"), ("stereo", "50"), ("damp", "25"), ("mix", "32")]),
    ("Triplet Comet", &[("density", "60"), ("decay", "11.00 s"), ("sync", "1/4T"), ("warp", "35"), ("stereo", "70"), ("damp", "50"), ("mix", "30"), ("output", "-1.0")]),
    ("Endless Cathedral", &[("density", "100"), ("decay", "30.00 s"), ("sync", "1/1"), ("warp", "50"), ("stereo", "95"), ("damp", "65"), ("mix", "30"), ("output", "-3.0")]),
    ("Metallic Drift", &[("density", "55"), ("decay", "16.00 s"), ("sync", "Free"), ("time", "1150 ms"), ("warp", "60"), ("rate", "0.45"), ("stereo", "80"), ("damp", "20"), ("mix", "28"), ("output", "-2.0")]),
];

// ------------------------------------------------------------------------------------------------------- the window

fn line(r: Rect, v: Value) -> picture::Line { picture::Line::beats(Rect::new(r.x + 4.0, r.y + 4.0, r.w - 8.0, r.h - 9.0), 8.0, CYCLE[(v("sync").round() as usize).min(6)], v("now")) }

fn grips_at(r: Rect, v: Value) -> Vec<Grip> {
    let l = line(r, v);
    let mid = l.r.cy() + 4.0;
    let mut all = vec![Grip::up(Way::new("warp", (mid, 0.0), (mid - 0.34 * l.r.h, 100.0)), l.x(1.5 * v("now")), v).second()];
    if v("sync") < 0.5 { all.push(Grip::across(Way::ratio("time", (l.x(TIME_MIN), TIME_MIN), (l.x(1_900.0), 1_900.0)), l.r.bottom() - 15.0, v)); }
    all
}

fn grips(r: Rect, v: Value) -> Vec<Grip> { grips_at(r, &|id| if id == "now" { let c = CYCLE[(v("sync").round() as usize).min(6)] as f32; if c > 0.0 { 500.0 * c } else { v("time") } } else { v(id) }) }

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

fn draw(p: &mut AqPaint) {
    machine::behind(p, &machine::STARS, (0.5, 0.47), 1.0);
    let r = p.plot;
    let time = picture::now(p, 1, if p.value("sync") > 0.5 { 500.0 * CYCLE[(p.value("sync").round() as usize).min(6)] as f32 } else { p.value("time") });
    let value = |id: &str| if id == "now" { time } else { p.value(id) };
    let (all, l) = (grips_at(r, &value), line(r, &value));
    let (density, decay, warp, damp, wide, frozen, synced) = (p.value("density") / 100.0, p.value("decay"), p.value("warp") / 100.0, p.value("damp") / 100.0, p.value("stereo") / 100.0, p.value("freeze") > 0.5, p.value("sync") > 0.5);
    let (phase, light) = (p.telemetry.extra_readout(0).unwrap_or(0.0), ((picture::levels(p).1 + 48.0) / 42.0).clamp(0.2, 1.0));
    let (accent, second) = (p.ink(p.accent), p.ink(p.secondary));
    l.paper(p.c, synced);
    p.c.push_clip(l.r);
    let mut dice = picture::dice(0x57a2);
    for _ in 0..150 { let (x, y, q) = (l.r.x + l.r.w * dice.next_unit(), l.r.y + l.r.h * dice.next_unit(), dice.next_unit()); p.c.fill_circle(x, y, 0.4 + 0.9 * q * q, picture::clear(0xffffff, 0.06 + 0.30 * q * light)); }
    let (mid, high) = (l.r.cy() + 4.0, 0.34 * l.r.h);
    let y = |t: f32| mid - high * warp * (std::f32::consts::TAU * (t / (4.0 * time) - 0.125 + if t < 1.6 * time { 0.0 } else { phase })).sin();
    let count = (l.whole / time) as usize;
    for n in (1..=count).rev() {
        let t = time * n as f32;
        let much = if frozen { 0.85 } else { 10f32.powf(-3.0 * t / decay * 0.55) };
        if much < 0.02 { continue; }
        let soft = 7.0 + (6.0 + 46.0 * density) * (n as f32 / count.max(1) as f32).powf(0.7);
        let (x, ink) = (l.x(t), if n % 2 == 1 { accent } else { second }.shade(-0.35 * damp * n as f32 / count.max(1) as f32));
        picture::glow(p.c, x, y(t), 2.1 * soft, ink.with_alpha((190.0 * much * light) as u8));
        for side in [-1.0f32, 1.0] {
            let v = y(t) + side * 0.22 * wide * soft;
            picture::glow(p.c, x, v, 0.9 * soft, ink.shade(0.35).with_alpha((120.0 * much * light / (1.0 + 1.4 * density * n as f32 / count.max(1) as f32)) as u8));
        }
        p.c.fill_circle(x, y(t), (4.0 - 2.6 * n as f32 / count.max(1) as f32).max(1.0), picture::clear(0xffffff, 0.85 * much * (1.0 - 0.6 * density * n as f32 / count.max(1) as f32)));
    }
    p.c.fill_rrect(Rect::new(l.r.x + 4.0, l.r.y + 22.0, 4.0, l.r.h - 44.0), 2.0, picture::clear(0xffffff, 0.6));
    p.c.pop_clip();
    picture::hold(p, &all);
    picture::asleep(p);
}

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;
const MAX_DELAY_MS: f32 = 4_200.0;
/// Wet level relative to dry at Mix 100 before the output trim.
const WET_GAIN: f32 = 0.85;
/// The loop's one-pole damping and the fractional-delay interpolation cost a little energy on every pass; this puts
/// the measured echo-envelope RT60 back on the Decay knob.
const DECAY_COMP: f32 = 1.1;

#[derive(Clone, Copy)]
struct Targets {
    density: f32,
    decay_s: f32,
    time_ms: f32,
    warp_ms: f32,
    rate_hz: f32,
    stereo: f32,
    damp_hz: f32,
    mix: f32,
    output: f32,
}

pub struct MassiveSpace {
    rate: f32,
    line_l: DelayLine,
    line_r: DelayLine,
    in_l: [AllpassDiffuser; 3],
    in_r: [AllpassDiffuser; 3],
    lp_l: f32,
    lp_r: f32,
    // smoothed controls
    density: f32,
    decay_s: f32,
    delay_ms: f32,
    warp_ms: f32,
    rate_hz: f32,
    stereo: f32,
    damp_hz: f32,
    mix: f32,
    output: f32,
    hold: f32,
    stop_fade: f32,
    active_ms: f32,
    delay_target: f32,
    gate: f32,
    switching: bool,
    // applied
    applied_diff: f32,
    applied_damp_hz: f32,
    // transport + phase
    phase: f64,
    mod_phase: f32,
    shown_phase: f32,
    was_playing: bool,
    stopped: bool,
    cleared: bool,
    fresh: bool,
    since: usize,
}

impl MassiveSpace {
    fn targets(&self, p: &ParamView<'_>, tempo: f32) -> Targets {
        let cycle = CYCLE[p.i(P_SYNC).clamp(0, 6) as usize];
        let time_ms = if cycle > 0.0 { (cycle * 60.0 / f64::from(tempo.clamp(20.0, 999.0)) * 1000.0) as f32 } else { p.f(P_TIME) };
        Targets {
            density: p.f(P_DENSITY) / 100.0,
            decay_s: p.f(P_DECAY) * 0.001 * DECAY_COMP,
            time_ms: time_ms.clamp(30.0, MAX_DELAY_MS - 100.0),
            warp_ms: p.f(P_WARP) / 100.0 * 12.0,
            rate_hz: p.f(P_RATE).max(0.01),
            stereo: p.f(P_STEREO) / 100.0,
            damp_hz: 16_000.0 * (900.0f32 / 16_000.0).powf(p.f(P_DAMP) / 100.0),
            mix: p.f(P_MIX) / 100.0,
            output: 10f32.powf(p.f(P_OUTPUT) / 20.0),
        }
    }

    fn follow(&mut self, p: &ParamView<'_>, tempo: f32) {
        let t = self.targets(p, tempo);
        let glide = |tau: f32| if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (tau * self.rate)).exp() };
        self.density += (t.density - self.density) * glide(0.04);
        self.decay_s += (t.decay_s - self.decay_s) * glide(0.12);
        self.delay_target = t.time_ms;
        if self.fresh {
            self.active_ms = t.time_ms;
            self.delay_ms = t.time_ms;
        }
        self.delay_ms = self.active_ms;
        self.warp_ms += (t.warp_ms - self.warp_ms) * glide(0.06);
        self.rate_hz += (t.rate_hz - self.rate_hz) * glide(0.03);
        self.stereo += (t.stereo - self.stereo) * glide(0.05);
        self.damp_hz += (t.damp_hz - self.damp_hz) * glide(0.06);
        self.mix += (t.mix - self.mix) * glide(0.03);
        self.output += (t.output - self.output) * glide(0.03);
        if self.fresh || (self.density - self.applied_diff).abs() > 0.002 {
            for d in &mut self.in_l {
                d.set_gain(0.72 * self.density);
            }
            for d in &mut self.in_r {
                d.set_gain(0.72 * self.density);
            }
            self.applied_diff = self.density;
        }
        if self.fresh || (self.damp_hz / self.applied_damp_hz.max(50.0) - 1.0).abs() > 1e-3 {
            self.applied_damp_hz = self.damp_hz;
        }
        self.fresh = false;
    }

    fn clear_loop(&mut self) {
        self.line_l.reset();
        self.line_r.reset();
        for d in &mut self.in_l {
            d.reset();
        }
        for d in &mut self.in_r {
            d.reset();
        }
        self.lp_l = 0.0;
        self.lp_r = 0.0;
    }
}

impl AqEffect for MassiveSpace {
    fn new(rate: f32) -> Self {
        MassiveSpace {
            rate,
            line_l: DelayLine::from_ms(rate, MAX_DELAY_MS),
            line_r: DelayLine::from_ms(rate, MAX_DELAY_MS),
            in_l: [
                AllpassDiffuser::new(rate, 7.1, 0.5),
                AllpassDiffuser::new(rate, 11.3, 0.5),
                AllpassDiffuser::new(rate, 16.7, 0.5),
            ],
            in_r: [
                AllpassDiffuser::new(rate, 7.9, 0.5),
                AllpassDiffuser::new(rate, 12.1, 0.5),
                AllpassDiffuser::new(rate, 17.9, 0.5),
            ],
            lp_l: 0.0,
            lp_r: 0.0,
            density: 0.55,
            decay_s: 8.0,
            delay_ms: 500.0,
            warp_ms: 3.6,
            rate_hz: 0.30,
            stereo: 0.70,
            damp_hz: 5_000.0,
            mix: 0.30,
            output: 1.0,
            hold: 0.0,
            stop_fade: 1.0,
            active_ms: 500.0,
            delay_target: 500.0,
            gate: 1.0,
            switching: false,
            applied_diff: -1.0,
            applied_damp_hz: -1.0,
            phase: 0.0,
            mod_phase: 0.0,
            shown_phase: 0.0,
            was_playing: false,
            stopped: false,
            cleared: false,
            fresh: true,
            since: 0,
        }
    }

    fn reset(&mut self) {
        self.clear_loop();
        self.applied_diff = -1.0;
        self.applied_damp_hz = -1.0;
        self.phase = 0.0;
        self.mod_phase = 0.0;
        self.shown_phase = 0.0;
        self.hold = 0.0;
        self.stop_fade = 1.0;
        self.active_ms = 500.0;
        self.delay_target = 500.0;
        self.gate = 1.0;
        self.switching = false;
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
        let gate_step = 1.0 / (0.006 * self.rate);
        let open_step = 1.0 / (0.015 * self.rate);
        let mut shown = self.shown_phase;
        for i in 0..n {
            if self.since % STRIDE == 0 {
                self.follow(&p, tempo);
            }
            self.since = self.since.wrapping_add(1);
            // A change of the echo time (Sync or Time) ducks the wet return for a few milliseconds, moves the loop
            // read to the new time and opens again: the echo time never slides or jumps while it is heard.
            if !self.switching && (self.delay_target - self.active_ms).abs() > 0.05 {
                self.switching = true;
            }
            if self.switching {
                self.gate = (self.gate - gate_step).max(0.0);
                if self.gate <= 0.0 {
                    self.active_ms = self.delay_target;
                    self.delay_ms = self.active_ms;
                    self.switching = false;
                }
            } else {
                self.gate = (self.gate + open_step).min(1.0);
            }
            // Freeze / stop fades.
            let hold_target = if freeze_on { 1.0 } else { 0.0 };
            let glide_hold = 1.0 - (-1.0 / (0.015 * self.rate)).exp();
            self.hold += (hold_target - self.hold) * glide_hold;
            if self.stopped {
                self.stop_fade = (self.stop_fade - stop_step).max(0.0);
                if self.stop_fade <= 0.0 && !self.cleared {
                    self.clear_loop();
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
            // The warp follows the phase through a short glide: Sync or Rate changes never jump the read position.
            let ph_true = phase as f32;
            if self.since == 1 {
                self.mod_phase = ph_true;
            }
            let dph = (ph_true - self.mod_phase + 1.5).rem_euclid(1.0) - 0.5;
            let mph = (self.mod_phase + dph * (1.0 - (-1.0 / (0.015 * self.rate)).exp())).rem_euclid(1.0);
            self.mod_phase = mph;
            let (xl, xr) = (left[i], right[i]);
            // Input: Freeze closes most of it; while the song is stopped nothing gets in.
            let gain_in = (1.0 - 0.85 * self.hold) * if self.stopped { 0.0 } else { 1.0 };
            let il = xl * gain_in;
            let ir = xr * gain_in;
            // Loop read with warp modulation.
            let ph = mph;
            let base = (self.delay_ms * 0.001 * self.rate).max(4.0);
            let wl_off = self.warp_ms * (0.5 + 0.5 * (std::f32::consts::TAU * ph).sin()) * 0.001 * self.rate;
            let wr_off = self.warp_ms * (0.5 + 0.5 * (std::f32::consts::TAU * (ph + 0.25)).sin()) * 0.001 * self.rate;
            let dl = self.line_l.read_cubic(base + wl_off);
            let dr = self.line_r.read_cubic(base + wr_off);
            // Damping filter inside the loop.
            let coeff = (1.0 - (-std::f32::consts::TAU * self.damp_hz / self.rate).exp()).clamp(0.0005, 1.0);
            self.lp_l = flush(self.lp_l + coeff * (dl - self.lp_l));
            self.lp_r = flush(self.lp_r + coeff * (dr - self.lp_r));
            let sl = soft_limit(self.lp_l, 0.80, 1.20);
            let sr = soft_limit(self.lp_r, 0.80, 1.20);
            // Density: the damped loop signal goes through the all-pass chains; the wash feeds the loop and the return.
            let mut dsl = sl;
            for d in &mut self.in_l {
                dsl = d.process(dsl);
            }
            let mut dsr = sr;
            for d in &mut self.in_r {
                dsr = d.process(dsr);
            }
            let den = self.density.clamp(0.0, 1.0);
            // While frozen, the loop takes the damped echo itself: the diffuser's comb must not eat the held sound
            // on every pass.
            let dmix = 0.85 * den * (1.0 - self.hold);
            let fl = (1.0 - dmix) * sl + dmix * dsl;
            let fr = (1.0 - dmix) * sr + dmix * dsr;
            // Loop gain: RT60 of the Decay knob, raised to the hold when frozen, cut at once when the song stops.
            let g_decay = 10f32.powf(-3.0 * base / (self.decay_s.max(0.05) * self.rate)).clamp(0.0, 0.985);
            let g_hold = g_decay.max(0.985);
            let mut g = g_decay + (g_hold - g_decay) * self.hold;
            if self.stopped {
                g = 0.0;
            }
            let cross = 0.5 * self.stereo;
            let fb_l = g * ((1.0 - cross) * fl + cross * fr);
            let fb_r = g * ((1.0 - cross) * fr + cross * fl);
            self.line_l.write(il + fb_l);
            self.line_r.write(ir + fb_r);
            // Wet return: the damped echo itself (always at its time) plus the diffused wash of Density, then stereo expansion.
            let mut wl = sl * (1.0 - 0.25 * den) + dsl * (1.25 * den);
            let mut wr = sr * (1.0 - 0.25 * den) + dsr * (1.25 * den);
            let mid = 0.5 * (wl + wr);
            let side = 0.5 * (wl - wr) * (0.35 + 1.65 * self.stereo);
            wl = mid + side;
            wr = mid - side;
            let fade = self.stop_fade * self.gate;
            let theta = self.mix * FRAC_PI_2;
            let (dg, wg) = (theta.cos(), theta.sin() * WET_GAIN * fade);
            let out_l = soft_limit(flush((xl * dg + wl * wg) * self.output), 0.94, 0.985);
            let out_r = soft_limit(flush((xr * dg + wr * wg) * self.output), 0.94, 0.985);
            left[i] = if out_l.is_finite() { out_l } else { 0.0 };
            right[i] = if out_r.is_finite() { out_r } else { 0.0 };
        }
        self.shown_phase = shown;
        cx.telemetry.readout(readout::EXTRA_1, shown);
        cx.telemetry.readout(readout::EXTRA_2, self.delay_ms);
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-massive-space";
    const VST3_ID: [u8; 16] = [0xc0, 0xbd, 0xb3, 0x9b, 0x80, 0x2e, 0xea, 0xb1, 0xeb, 0x82, 0x59, 0xa6, 0x2a, 0xee, 0xd3, 0xf6];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Reverb,
        aq_suite::nih_plug::prelude::ClapFeature::Delay,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Reverb,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Delay,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = MassiveSpace;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{high_band_db, impulse, max_step, null_db, rms, sine, song, white_noise, Stereo};
    use aq_suite::bench::{run_effect, Playing};
    use aq_suite::core::NoTelemetry;
    use aq_suite::gate1::{audit_effect, FxProfile};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;

    fn steps(settings: &[(&'static str, &'static str)]) -> Vec<i32> {
        let owned: Vec<(&'static str, &'static str)> = settings.to_vec();
        let leaked: &'static [(&'static str, &'static str)] = Box::leak(owned.into_boxed_slice());
        resolve_params(&PARAMS, Box::leak(Box::new([("Test", leaked)]))).remove(0).steps
    }

    fn play(settings: &[(&'static str, &'static str)], input: &Stereo) -> Stereo {
        run_effect::<MassiveSpace>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    /// Clean loop: no diffusion, no warp, no damping, no cross-feed, all wet.
    fn clean_ir(settings: &[(&'static str, &'static str)], frames: usize) -> Stereo {
        let base = [("mix", "100"), ("density", "0"), ("warp", "0"), ("damp", "0"), ("stereo", "0"), ("output", "0"), ("sync", "Free"), ("time", "500 ms"), ("decay", "8.00 s"), ("freeze", "Off")];
        let all: Vec<_> = base.iter().filter(|o| settings.iter().all(|s| s.0 != o.0)).chain(settings).copied().collect();
        let leaked: &'static [(&str, &str)] = Box::leak(all.into_boxed_slice());
        let inp = Stereo { l: impulse(frames, 0, 1.0), r: impulse(frames, 0, 1.0) };
        play(leaked, &inp)
    }

    /// RT60 from the echo envelope: the peak near each repeat, `spacing` samples apart, falls by the loop gain.
    fn rt60_of(ir: &[f32], rate: f32, spacing: usize) -> f32 {
        let (mut ks, mut logs) = (Vec::new(), Vec::new());
        let mut k = 1usize;
        while k * spacing + 60 < ir.len() {
            let from = k * spacing - 60;
            let to = (k * spacing + 60).min(ir.len());
            let amp = ir[from..to].iter().fold(0f32, |m, v| m.max(v.abs()));
            if amp > 1e-4 {
                ks.push(k as f64);
                logs.push(f64::from(amp).ln());
            }
            k += 1;
        }
        if ks.len() < 3 {
            return 0.0;
        }
        let n = ks.len() as f64;
        let (mk, ml) = (ks.iter().sum::<f64>() / n, logs.iter().sum::<f64>() / n);
        let slope = ks.iter().zip(&logs).map(|(x, y)| (x - mk) * (y - ml)).sum::<f64>() / ks.iter().map(|x| (x - mk).powi(2)).sum::<f64>();
        if slope >= 0.0 {
            return f32::INFINITY;
        }
        (-60.0 * (spacing as f64 / f64::from(rate)) * std::f64::consts::LN_10 / (20.0 * slope)) as f32
    }

    fn peak_near(v: &[f32], at: usize, span: usize) -> usize {
        let from = at.saturating_sub(span);
        let to = (at + span).min(v.len());
        (from..to).max_by(|a, b| v[*a].abs().total_cmp(&v[*b].abs())).unwrap_or(0)
    }

    #[test]
    fn gate1_massive_space() {
        let profile = FxProfile { tail_s: 14.0, max_peak: 2.0, latency_48k: 0, click_limit: 1.5, presets: (12, 20), song: Some(120.0), probe: 131_072, ..FxProfile::BASE };
        audit_effect::<MassiveSpace>("AQ Massive Space", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn the_echo_comes_after_the_time_or_the_division_and_decays_by_the_knob() {
        // Free: the Time knob counts milliseconds (the step nearest 500 ms is 500.20 ms = 24009 samples at 48 kHz).
        let free = clean_ir(&[], 96_000);
        let time_ms = PARAMS[P_TIME].value(steps(&[("time", "500 ms")])[P_TIME]);
        let at_free = (time_ms * 0.001 * RATE).round() as usize;
        let p1 = peak_near(&free.l, at_free, 40);
        assert!((p1 as i64 - at_free as i64).abs() <= 3, "free echo peak at {p1}, want {at_free} ({time_ms:.2} ms)");
        assert!((free.l[p1] - 0.5).abs() < 0.03, "free echo amplitude {}", free.l[p1]);
        // Sync at 120 BPM: 1/4 = 500 ms, 1/2 = 1 s, 1/8 = 250 ms.
        let _song = Playing::at(Some(120.0));
        for (name, at) in [("1/4", 24_000usize), ("1/2", 48_000), ("1/8", 12_000), ("1/16", 6_000)] {
            let leaked: &'static [(&str, &str)] = Box::leak(Box::new([("sync", name)]));
            let out = clean_ir(leaked, 110_000);
            let p = peak_near(&out.l, at, 40);
            assert!((p as i64 - at as i64).abs() <= 3, "sync {name}: echo peak at {p}, want {at}");
        }
        // Each repeat is quieter than the one before; the envelope fit below measures the decay the knob asks for.
        let a1 = free.l[p1].abs();
        let p2 = peak_near(&free.l, 2 * at_free, 40);
        assert!(free.l[p2].abs() < a1 && free.l[p2].abs() > 0.35 * a1, "second echo {} vs first {a1}", free.l[p2].abs());
        // Decay from the echo envelope: RT60 within 10 %.
        for (text, want) in [("4.00 s", 4.0f32), ("8.00 s", 8.0), ("16.00 s", 16.0)] {
            let frames = ((want * 1.7).max(3.0) * RATE) as usize;
            let leaked: &'static [(&str, &str)] = Box::leak(Box::new([("decay", text)]));
            let ir = clean_ir(leaked, frames);
            let got = rt60_of(&ir.l[..frames], RATE, at_free);
            eprintln!("decay {text}: measured {got:.2} s");
            assert!((got - want).abs() / want < 0.10, "decay {text}: measured {got:.2} s, want {want:.2} s");
        }
    }

    #[test]
    fn density_smears_stereo_expands_and_damping_darkens() {
        let frames = 120_000;
        let sharp = clean_ir(&[("density", "0")], frames);
        let wash = clean_ir(&[("density", "100")], frames);
        // With Density 0 there is nothing between the echoes; Density 100 fills the gaps with a diffuse wash.
        let gap = |s: &Stereo| rms(&s.l[25_440..36_000]).max(rms(&s.r[25_440..36_000]));
        let (g0, g1) = (gap(&sharp), gap(&wash));
        assert!(g0 < 1e-4, "Density 0 must leave gaps between clean echoes: {g0:.6}");
        assert!(g1 > 0.0015 && g1 > 30.0 * g0, "Density 100 must fill the gaps with a wash: {g1:.4} (clean {g0:.6})");
        assert!(null_db(&sharp.l[..frames], &wash.l[..frames]).max(null_db(&sharp.r[..frames], &wash.r[..frames])) > -20.0, "Density must change the sound");
        // Stereo: the side energy grows with Stereo, and a left-only sound reaches the right side.
        let noise = Stereo { l: white_noise(7, 0.2, 96_000), r: white_noise(13, 0.2, 96_000) };
        let side = |s: &Stereo| rms(&s.l.iter().zip(&s.r).map(|(l, r)| 0.5 * (l - r)).collect::<Vec<_>>());
        let narrow = play(&[("density", "0"), ("warp", "0"), ("damp", "0"), ("mix", "100"), ("stereo", "0"), ("sync", "1/8"), ("decay", "8.00 s")], &noise);
        let wide = play(&[("density", "0"), ("warp", "0"), ("damp", "0"), ("mix", "100"), ("stereo", "100"), ("sync", "1/8"), ("decay", "8.00 s")], &noise);
        let db = 20.0 * (side(&wide) / side(&narrow).max(1e-12)).log10();
        assert!(db > 8.0, "Stereo 100 must widen the side by more than 8 dB: {db:.2} dB");
        let left_only = Stereo { l: impulse(48_000, 0, 1.0), r: vec![0.0; 48_000] };
        let out = play(&[("density", "0"), ("warp", "0"), ("damp", "0"), ("mix", "100"), ("stereo", "100"), ("sync", "1/8"), ("decay", "8.00 s")], &left_only);
        assert!(out.r[12_000..].iter().fold(0f32, |m, v| m.max(v.abs())) > 0.05, "with Stereo 100 a left-only sound must reach the right side");
        // Damping: the high band of the tail darkens.
        let band = |damp: &'static str| -> f64 {
            let leaked: &'static [(&str, &str)] = Box::leak(Box::new([("damp", damp), ("density", "20"), ("sync", "1/16"), ("decay", "8.00 s"), ("mix", "100")]));
            high_band_db(&play(leaked, &noise).l[2_400..96_000], RATE, 4_000.0)
        };
        let (bright, dark) = (band("0"), band("100"));
        assert!(bright - dark > 8.0, "Damp 100 must darken the tail: {bright:.1} vs {dark:.1} dB");
    }

    #[test]
    fn warp_moves_the_repeats_and_sync_follows_the_song() {
        // A steady 500 Hz tone through the clean loop: with Warp 100 its echoes wobble in pitch; with Warp 0 they do not.
        let wobble = |warp: &'static str| -> f64 {
            let leaked: &'static [(&str, &str)] = Box::leak(Box::new([("density", "0"), ("damp", "0"), ("stereo", "0"), ("mix", "100"), ("sync", "1/4"), ("decay", "6.00 s"), ("warp", warp), ("time", "400 ms")]));
            let tone = Stereo::from_mono(sine(500.0, 0.2, 96_000, RATE));
            let out = play(leaked, &tone);
            // Interpolated zero crossings of the first echo, after its onset (0.5 s .. 0.75 s): deviation in cents around 500 Hz.
            let w = &out.l[25_200..36_000];
            let mut cross: Vec<f64> = Vec::new();
            for i in 1..w.len() {
                if w[i - 1] <= 0.0 && w[i] > 0.0 {
                    let t = (i - 1) as f64 - f64::from(w[i - 1]) / f64::from(w[i] - w[i - 1]);
                    cross.push(t);
                }
            }
            let mut dev = 0.0f64;
            for k in cross.windows(2) {
                let period = k[1] - k[0];
                let hz = f64::from(RATE) / period;
                let cents = 1_200.0 * (hz / 500.0).log2();
                dev = dev.max(cents.abs());
            }
            dev
        };
        let flat = wobble("0");
        let bent = wobble("100");
        eprintln!("warp cents: 0 -> {flat:.2}, 100 -> {bent:.2}");
        assert!(flat < 1.0, "Warp 0 must keep the echoes in tune: {flat:.2} cents");
        assert!(bent > 4.0, "Warp 100 must bend the echo pitch: {bent:.2} cents");

        // Every Sync choice: echo time from the tempo, phase from the song place, independent of block size.
        let tm = aq_ui::AqTelemetry::default();
        for (name, cycle) in [("1/1", 4.0f64), ("1/2", 2.0), ("1/4", 1.0), ("1/4T", 2.0 / 3.0), ("1/8", 0.5), ("1/16", 0.25)] {
            let st = steps(&[("sync", name)]);
            let run = |block: usize, start: f64, frames: usize, tempo: f32| -> (f32, f32) {
                let mut dsp = MassiveSpace::new(RATE);
                dsp.reset();
                let (mut l, mut r) = (vec![0.01f32; frames], vec![0.01f32; frames]);
                let mut at = 0usize;
                let beat_rate = f64::from(tempo) / 60.0;
                while at < frames {
                    let to = (at + block).min(frames);
                    let beats = Some(start + at as f64 / f64::from(RATE) * beat_rate);
                    let params = ParamView { steps: &st, defs: &PARAMS };
                    let mut cx = ProcessCtx { params, rate: RATE, tempo, beats, hq: false, sidechain: None, midi: &[], telemetry: &tm, sample: at as u64 };
                    dsp.process(&mut l[at..to], &mut r[at..to], &mut cx);
                    at = to;
                }
                (tm.extra_readout(0).expect("phase"), tm.extra_readout(1).expect("echo time"))
            };
            let len = 33_600usize;
            let (ph_a, ms_a) = run(480, 2.0, len, 120.0);
            let (ph_b, ms_b) = run(128, 2.0, len, 120.0);
            let want_ph = ((2.0 + (len - 1) as f64 / f64::from(RATE) * 2.0) / cycle).rem_euclid(1.0) as f32;
            assert!((ph_a - want_ph).abs() < 0.002 && (ph_b - want_ph).abs() < 0.002, "{name}: phase {ph_a:.4}/{ph_b:.4}, want {want_ph:.4}");
            let want_ms = (cycle * 500.0) as f32;
            assert!((ms_a - want_ms).abs() < 1.0 && (ms_b - want_ms).abs() < 1.0, "{name}: echo time {ms_a:.1}/{ms_b:.1} ms, want {want_ms:.1}");
            // Same place reached from another earlier place: same phase. Advancing moves it.
            let (ph_else, _) = run(480, 1.0, len + 24_000, 120.0);
            assert!((ph_else - ph_a).abs() < 0.002, "{name}: phase follows the place: {ph_else:.4} vs {ph_a:.4}");
            let (ph_early, _) = run(480, 2.0 + 0.25 * cycle, len, 120.0);
            let d = (ph_early - ph_a).rem_euclid(1.0);
            assert!((d - 0.25).abs() < 0.01, "{name}: advance quarter cycle -> {d:.4}");
            // A slower tempo stretches the echo: 1/4 at 90 BPM = 666.7 ms.
            let (_, ms_slow) = run(480, 2.0, 9_600, 90.0);
            let want_slow = (cycle * 60.0 / 90.0 * 1000.0) as f32;
            assert!((ms_slow - want_slow).abs() < 1.5, "{name}: at 90 BPM echo {ms_slow:.1} ms, want {want_slow:.1}");
        }
        // Free: Rate moves the warp phase; echo time is the Time knob.
        let st = steps(&[("sync", "Free"), ("time", "400 ms"), ("rate", "0.50")]);
        let mut dsp = MassiveSpace::new(RATE);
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
        let (ph, ms) = (tm.extra_readout(0).unwrap(), tm.extra_readout(1).unwrap());
        assert!((ph - 0.5).abs() < 0.01, "Free warp 0.50 Hz for 1 s: {ph:.3}");
        assert!((ms - 400.0).abs() < 0.5, "Free time 400 ms: {ms:.1}");
    }

    #[test]
    fn freeze_holds_when_the_song_plays_and_lets_go_to_silence_when_it_stops() {
        // 60 s at the maximum of everything: strong input for a second, freeze on; then the song stops and the input
        // stops. The output must stay bounded the whole time and end in silence.
        let st = steps(&[
            ("density", "100"), ("decay", "40.00 s"), ("time", "2000 ms"), ("sync", "1/16"), ("warp", "100"), ("rate", "4.00"),
            ("stereo", "100"), ("damp", "100"), ("freeze", "On"), ("mix", "100"), ("output", "12"),
        ]);
        let total = 60usize * 48_000;
        let mut dsp = MassiveSpace::new(RATE);
        dsp.reset();
        let mut peak_early = 0f32;
        let mut peak_late = 0f32;
        let mut peak_end = 0f32;
        let mut at = 0usize;
        while at < total {
            let to = (at + 480).min(total);
            let mut l = vec![0f32; to - at];
            let mut r = vec![0f32; to - at];
            if at < 48_000 {
                // A strong, dense input while the song plays.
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
            let p = l.iter().chain(&r).fold(0f32, |m, v| m.max(v.abs()));
            assert!(l.iter().chain(&r).all(|v| v.is_finite()), "non-finite at {} s", at / 48_000);
            if at < 48_000 { peak_early = peak_early.max(p); } else { peak_late = peak_late.max(p); }
            if at >= total - 2 * 48_000 { peak_end = peak_end.max(p); }
            at = to;
        }
        eprintln!("freeze 60 s: peak during input {peak_early:.3}, after stop {peak_late:.6}, last 2 s {peak_end:.6}");
        assert!(peak_early > 0.05, "the frozen echoes must have built up during the input: {peak_early}");
        assert!(peak_early <= 0.99, "bounded while the song plays: {peak_early}");
        assert!(peak_late <= 0.99, "bounded after the stop: {peak_late}");
        assert!(peak_end < 1e-4, "the wet path must be silent once the song has stopped: {peak_end}");

        // While the song plays, Freeze holds the echo train instead of letting it decay.
        let held = |freeze: &'static str| -> (f64, f64) {
            let st = steps(match freeze {
                "On" => &[("density", "40"), ("decay", "3.00 s"), ("sync", "1/8"), ("warp", "0"), ("stereo", "40"), ("damp", "30"), ("freeze", "On"), ("mix", "100"), ("output", "0")],
                _ => &[("density", "40"), ("decay", "3.00 s"), ("sync", "1/8"), ("warp", "0"), ("stereo", "40"), ("damp", "30"), ("freeze", "Off"), ("mix", "100"), ("output", "0")],
            });
            let mut dsp = MassiveSpace::new(RATE);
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
        eprintln!("freeze: On {on_early:.4} -> {on_late:.4}; Off {off_early:.4} -> {off_late:.4}");
        assert!(on_early > 0.01 && on_late > 0.4 * on_early, "Freeze On must hold the sound: {on_early:.4} -> {on_late:.4}");
        assert!(off_late < 0.02 * off_early.max(1e-9), "Freeze Off must let it decay: {off_early:.4} -> {off_late:.4}");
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
        // Extremes stay finite and under the ceiling for ten seconds.
        let extremes: &'static [(&str, &str)] = Box::leak(Box::new([
            ("density", "100"), ("decay", "40.00 s"), ("time", "2000 ms"), ("sync", "Free"), ("warp", "100"), ("rate", "4.00"),
            ("stereo", "100"), ("damp", "100"), ("freeze", "Off"), ("mix", "100"), ("output", "12"),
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
            // Effective echo time at 120 BPM: Free and Sync must never land on the same value in two presets.
            let st = steps(leaked);
            let sync = st[P_SYNC] as usize;
            let time_ms = if sync > 0 { (CYCLE[sync] * 500.0) as f32 } else { PARAMS[P_TIME].value(st[P_TIME]) };
            if sync == 0 {
                for synced in [125.0f32, 166.67, 250.0, 333.33, 500.0, 1_000.0, 2_000.0] {
                    assert!((time_ms - synced).abs() > 8.0, "{name}: Free time {time_ms:.0} ms is the Sync time at 120 BPM ({synced:.1})");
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
            ("density", "0", "100"), ("decay", "2.00 s", "30.00 s"), ("sync", "1/4", "1/16"), ("warp", "0", "100"), ("stereo", "0", "100"),
            ("damp", "0", "100"), ("freeze", "Off", "On"), ("mix", "5", "100"), ("output", "-10", "8"),
        ];
        for (id, from, to) in moves {
            let mk = |val: &'static str| -> &'static [(&'static str, &'static str)] { Box::leak(Box::new([(*id, val)])) };
            let (a, b) = (steps(mk(from)), steps(mk(to)));
            let mut dsp = MassiveSpace::new(RATE);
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
