// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Micro Width: a stereo widener built from micro-pitch detune, with three algorithms, tight or loose timing, a
//! focus high-pass and a mono-safe centre.
//!
//! The centre is never touched: `mid = (L + R) / 2` goes straight through, and everything the effect adds lives in the
//! side `(L - R) / 2`, so a mono fold-down gives the original centre back exactly. The side is made from the focused
//! centre in one of three ways: a chorus-style modulated delay whose read rate gives an exact deviation in cents, two
//! granular pitch shifters (one up and one down by the same cents, from `aq_dsp::delay::PitchShifter`), or a short
//! modulated slap delay. Tight and Loose move the working delays and the pitch window; Focus is a high-pass on the
//! centre before it is widened, so the bass stays in the middle. The modulated delays follow the same integration as
//! the shared vibrato practice: the read rate is `2^(cents/1200) / I0(cents ln 2 / 1200)` so the average rate is one
//! and the delay never drifts away; the granular shifter is the Hann-windowed two-tap design of U. Zölzer (ed.),
//! "DAFX: Digital Audio Effects", Wiley, 2nd edition, 2011, chapter 5, and the stereo widening from a detuned side
//! follows the usual micro-pitch studio practice. The sources for the phase-vocoder-free tap shifting are the same
//! Zölzer chapter and the delay-line interpolation of the shared `DelayLine`.
//!
//! The modulation and the detune are movement, so Sync reads the song's beat position: the same place in the song
//! always gives the same phase and the phase advances with the bar. In Free, Rate sets the speed in Hz. The effect is
//! zero-latency: the centre passes at sample 0; the side has the working delay of its algorithm.
//!
//! The picture is the sound between the two loudspeakers, seen from above: the middle stays where it is, and the sides open
//! as far as Width, as bright as they really are. The handle on the right is Width, the one in the middle how far the two
//! sides are out of tune. Beside it, how much of the side there was in the last second.

use std::f64::consts::LN_2;

use aq_dsp::delay::{DelayLine, PitchShifter};
use aq_dsp::filter::{BiquadKind, TptBiquad};
use aq_dsp::math::{flush, soft_limit};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx, readout};
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::machine;
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::control::{cents, decibels, hertz, names, percent};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::Rect;

const P_ALGO: usize = 1;
const P_TIMING: usize = 2;
const P_CENTS: usize = 3;
const P_SYNC: usize = 4;
const P_RATE: usize = 5;
const P_FOCUS: usize = 6;
const P_WIDTH: usize = 7;
const P_MIX: usize = 8;
const P_OUTPUT: usize = 9;

/// Beats per cycle for each Sync choice; 0 runs at Rate.
const CYCLE: [f64; 7] = [0.0, 4.0, 2.0, 1.0, 2.0 / 3.0, 0.5, 0.25];
const CENTS_MAX: f32 = 30.0;
/// Side gain of the generated layer before Width and Mix.
const SIDE_GAIN: f32 = 0.55;

pub const PARAMS: [Param; 10] = [
    power("bypass"),
    names("algo", "Algorithm", &["Chorus", "Pitch", "Slap"], 0),
    names("timing", "Timing", &["Tight", "Loose"], 0),
    cents("cents", "Cents", 2, 30, 9),
    names("sync", "Sync", &["Free", "1/1", "1/2", "1/4", "1/4T", "1/8", "1/16"], 3),
    // 0.05–5.00 Hz in 0.05 Hz steps: every step reads back losslessly ("0.30 Hz").
    Param { id: "rate", name: "Rate", scale: aq_ui::Scale::Even { min: 0.05, max: 5.0, steps: 99, digits: 2, unit: " Hz", low: "" }, start: 5 },
    hertz("focus", "Focus", 20.0, 1_000.0, 275).low("Off"),
    percent("width", "Width", 0, 100, 70),
    percent("mix", "Mix", 0, 100, 100),
    decibels("output", "Output", -12, 12, 0),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("FIELD")
    .with_columns(6)
    .with_readouts(&[Readout::OutLevel, Readout::Correlation])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Micro Width",
    short: "Micro Width",
    about: "Stereo widener using micro-pitch detune with three algorithms, tight or loose timing, focus high-pass and safe mono centre",
    category: "Stereo",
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
    ("Gentle Wide", &[("algo", "Chorus"), ("timing", "Loose"), ("cents", "8.0 ct"), ("sync", "1/2"), ("focus", "150 Hz"), ("width", "55"), ("mix", "100"), ("output", "-0.5")]),
    ("Studio Double", &[("algo", "Chorus"), ("timing", "Tight"), ("cents", "12.0 ct"), ("sync", "1/4"), ("focus", "100 Hz"), ("width", "80"), ("mix", "100"), ("output", "-0.5")]),
    ("Wide Chorus", &[("algo", "Chorus"), ("timing", "Loose"), ("cents", "18.0 ct"), ("sync", "1/8"), ("focus", "180 Hz"), ("width", "95"), ("mix", "100"), ("output", "-1.5")]),
    ("Tight Center", &[("algo", "Chorus"), ("timing", "Tight"), ("cents", "6.0 ct"), ("sync", "1/4T"), ("focus", "200 Hz"), ("width", "40"), ("mix", "90"), ("output", "0")]),
    ("Loose Haas", &[("algo", "Slap"), ("timing", "Loose"), ("cents", "10.0 ct"), ("sync", "1/2"), ("focus", "140 Hz"), ("width", "85"), ("mix", "100"), ("output", "-1.0")]),
    ("Airy Side", &[("algo", "Slap"), ("timing", "Tight"), ("cents", "14.0 ct"), ("sync", "1/8"), ("focus", "350 Hz"), ("width", "80"), ("mix", "100"), ("output", "-1.0")]),
    ("Bass Mono Wide", &[("algo", "Chorus"), ("timing", "Loose"), ("cents", "9.0 ct"), ("sync", "1/4"), ("focus", "300 Hz"), ("width", "100"), ("mix", "100"), ("output", "-1.0")]),
    ("Pitch Wide", &[("algo", "Pitch"), ("timing", "Tight"), ("cents", "12.0 ct"), ("sync", "1/4"), ("focus", "120 Hz"), ("width", "85"), ("mix", "100"), ("output", "-0.5")]),
    ("Pitch Loose", &[("algo", "Pitch"), ("timing", "Loose"), ("cents", "20.0 ct"), ("sync", "1/2"), ("focus", "150 Hz"), ("width", "95"), ("mix", "100"), ("output", "-1.5")]),
    ("Subtle Width", &[("algo", "Chorus"), ("timing", "Tight"), ("cents", "5.0 ct"), ("sync", "1/4"), ("focus", "180 Hz"), ("width", "35"), ("mix", "70"), ("output", "0")]),
    ("Big Hall Side", &[("algo", "Pitch"), ("timing", "Loose"), ("cents", "15.0 ct"), ("sync", "1/8"), ("focus", "250 Hz"), ("width", "100"), ("mix", "100"), ("output", "-1.5")]),
    ("Slap Wide", &[("algo", "Slap"), ("timing", "Tight"), ("cents", "8.0 ct"), ("sync", "Free"), ("rate", "0.40"), ("focus", "100 Hz"), ("width", "90"), ("mix", "100"), ("output", "-0.5")]),
    ("Vocal Spread", &[("algo", "Pitch"), ("timing", "Tight"), ("cents", "7.0 ct"), ("sync", "Free"), ("rate", "0.60"), ("focus", "250 Hz"), ("width", "70"), ("mix", "90"), ("output", "-0.5")]),
    ("Drum Room", &[("algo", "Chorus"), ("timing", "Tight"), ("cents", "15.0 ct"), ("sync", "Free"), ("rate", "1.25"), ("focus", "220 Hz"), ("width", "75"), ("mix", "100"), ("output", "-1.0")]),
    ("Keys Bloom", &[("algo", "Chorus"), ("timing", "Loose"), ("cents", "11.0 ct"), ("sync", "Free"), ("rate", "0.75"), ("focus", "90 Hz"), ("width", "90"), ("mix", "100"), ("output", "-1.0")]),
];

// ------------------------------------------------------------------------------------------------------- the window

struct Place { field: Rect, x: f32, foot: f32, long: f32, past: Rect }

/// The room is broader than it is deep.
const BROAD: f32 = 1.62;

/// As far to the side as the sound goes.
const WIDEST: f32 = 1.15;

fn place(r: Rect) -> Place {
    let field = Rect::new(r.x + 6.0, r.y + 5.0, 0.60 * r.w, r.h - 10.0);
    Place { field, x: field.cx(), foot: field.bottom() - 10.0, long: (field.h - 22.0).min(0.30 * field.w), past: Rect::new(field.right() + 14.0, r.y + 5.0, r.right() - field.right() - 20.0, r.h - 10.0) }
}

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let Place { x, foot, long, .. } = place(r);
    let y = foot - 0.62 * long;
    vec![
        Grip::across(Way::new("width", (x + 22.0, 0.0), (x + BROAD * long * WIDEST.sin() * 0.98, 100.0)), y, v),
        Grip::up(Way::new("cents", (foot - 0.30 * long, 0.0), (foot - long, CENTS_MAX)), x, v).second(),
    ]
}

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

fn draw(p: &mut AqPaint) {
    let (r, Place { field, x, foot, long, past }) = (p.plot, place(p.plot));
    let all = grips(r, &|id| p.value(id));
    let width = p.value("width") / 100.0;
    let side = p.telemetry.extra_readout(1).unwrap_or(0.0).clamp(0.0, 1.0);
    p.c.fill_rrect(field, 8.0, picture::clear(picture::INK, 0.6));
    // The two loudspeakers it is heard from.
    for (from, at) in [(0.0f32, 0.0f32), (0.738, 1.0)] {
        let (h, part) = (0.80 * field.h, 0.262f32);
        let w = h * machine::TWO_SPEAKERS.shape() * part;
        machine::TWO_SPEAKERS.part(p.c, Rect::new(field.x + 6.0 + at * (field.w - w - 12.0), field.bottom() - h - 4.0, w, h), Rect::new(from, 0.0, part, 1.0), if p.bypassed { 0.3 } else { 0.95 });
    }
    p.c.push_clip(field);
    for k in 1..=4 { let q = long * k as f32 / 4.0; let ring: Vec<(f32, f32)> = (0..=40).map(|k| { let a = 1.35 * (k as f32 / 20.0 - 1.0); (x + BROAD * q * a.sin(), foot - q * a.cos()) }).collect(); p.c.polyline(&ring, 1.0, picture::clear(0xffffff, 0.09)); }
    for a in [-WIDEST, -0.5 * WIDEST, 0.5 * WIDEST, WIDEST] { p.c.line(x, foot, x + BROAD * long * 1.06 * a.sin(), foot - long * 1.06 * a.cos(), 1.0, picture::clear(0xffffff, 0.06)); }
    // The sides, from the middle outwards.
    let open = WIDEST * width;
    for (sign, ink) in [(-1.0f32, p.secondary), (1.0, p.accent)] {
        for (part, much) in [(1.0f32, 0.5), (0.72, 0.35), (0.42, 0.25)] {
            let edge: Vec<(f32, f32)> = std::iter::once((x, foot)).chain((0..=16).map(|k| { let a = sign * open * part * k as f32 / 16.0; let q = long * (0.62 + 0.38 * (k as f32 / 16.0)); (x + BROAD * q * a.sin(), foot - q * a.cos()) })).collect();
            p.c.fill_polygon(&edge, p.ink(ink).with_alpha((255.0 * much * (0.16 + 0.55 * side.sqrt())) as u8));
        }
    }
    p.c.line(x, foot, x, foot - long, 3.0, picture::clear(0xffffff, 0.75));
    p.c.pop_clip();
    // The last second of the side.
    p.c.fill_rrect(past, 8.0, picture::clear(picture::INK, 0.6));
    let heard = p.telemetry.curve(0);
    let n = heard.len().min(128);
    if n > 1 && heard[..n].iter().all(|v| v.is_finite()) {
        let mut shape: Vec<(f32, f32)> = heard[..n].iter().enumerate().map(|(k, v)| (past.x + 6.0 + (past.w - 12.0) * k as f32 / (n - 1) as f32, past.cy() - 0.46 * past.h * v.clamp(0.0, 1.0).sqrt())).collect();
        let low: Vec<(f32, f32)> = shape.iter().rev().map(|q| (q.0, 2.0 * past.cy() - q.1)).collect();
        shape.extend(low);
        p.c.fill_polygon(&shape, p.ink(p.accent).with_alpha(120));
    }
    p.c.line(past.x + 6.0, past.cy(), past.right() - 6.0, past.cy(), 1.0, picture::clear(0xffffff, 0.2));
    picture::hold(p, &all);
    picture::asleep(p);
}

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;
const HIST: usize = 128;

fn i0(x: f64) -> f64 {
    let x2 = x * x;
    1.0 + x2 / 4.0 + x2 * x2 / 64.0 + x2 * x2 * x2 / 2304.0
}

#[derive(Clone, Copy)]
struct Targets {
    algo: [f32; 3],
    timing: f32,
    cents_ct: f32,
    rate_hz: f32,
    focus_hz: f32,
    width: f32,
    mix: f32,
    output: f32,
}

pub struct MicroWidth {
    rate: f32,
    dl_mod: DelayLine,
    dl_pitch: DelayLine,
    up: PitchShifter,
    down: PitchShifter,
    focus: TptBiquad,
    // smoothed
    w_algo: [f32; 3],
    timing: f32,
    cents_ct: f32,
    rate_hz: f32,
    focus_hz: f32,
    focus_mix: f32,
    width: f32,
    mix: f32,
    output: f32,
    // drift of the modulated delay
    drift: f64,
    // phase
    phase: f64,
    mod_phase: f32,
    shown_phase: f32,
    // measurement for the picture
    e_mid: f32,
    e_side: f32,
    hist: [f32; HIST],
    hist_at: usize,
    hist_since: usize,
    hist_peak: f32,
    hist_step: usize,
    applied_st: f32,
    applied_timing: f32,
    applied_hp: f32,
    fresh: bool,
    since: usize,
}

impl MicroWidth {
    fn targets(&self, p: &ParamView<'_>) -> Targets {
        let mut algo = [0.0f32; 3];
        algo[p.i(P_ALGO).clamp(0, 2) as usize] = 1.0;
        Targets {
            algo,
            timing: p.i(P_TIMING).clamp(0, 1) as f32,
            cents_ct: p.f(P_CENTS),
            rate_hz: p.f(P_RATE).max(0.01),
            focus_hz: p.f(P_FOCUS),
            width: p.f(P_WIDTH) / 100.0,
            mix: p.f(P_MIX) / 100.0,
            output: 10f32.powf(p.f(P_OUTPUT) / 20.0),
        }
    }

    fn follow(&mut self, p: &ParamView<'_>) {
        let t = self.targets(p);
        let glide = |tau: f32| if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (tau * self.rate)).exp() };
        let ag = glide(0.016);
        for k in 0..3 {
            self.w_algo[k] += (t.algo[k] - self.w_algo[k]) * ag;
        }
        self.timing += (t.timing - self.timing) * glide(0.03);
        self.cents_ct += (t.cents_ct - self.cents_ct) * glide(0.025);
        self.rate_hz += (t.rate_hz - self.rate_hz) * glide(0.03);
        self.focus_hz += (t.focus_hz - self.focus_hz) * glide(0.04);
        self.width += (t.width - self.width) * glide(0.03);
        self.mix += (t.mix - self.mix) * glide(0.03);
        self.output += (t.output - self.output) * glide(0.03);
        let focus_on = p.i(P_FOCUS) != 0;
        self.focus_mix += ((if focus_on { 1.0 } else { 0.0 }) - self.focus_mix) * glide(0.025);
        if self.fresh || (self.focus_hz - self.applied_hp).abs() > 0.5 {
            let hz = self.focus_hz.clamp(20.0, 0.45 * self.rate);
            self.focus.set(BiquadKind::HighPass, self.rate, hz, 0.707, 0.0);
            self.applied_hp = self.focus_hz;
        }
        // The pitch shifters follow the cents smoothly (0.1 ct steps are inaudible; larger moves glide).
        if self.fresh || (self.cents_ct - self.applied_st).abs() > 0.02 || (self.timing - self.applied_timing).abs() > 0.02 {
            let ratio = 2f64.powf(f64::from(self.cents_ct) / 1_200.0) as f32;
            self.up.set_ratio((ratio / 1.0).clamp(0.25, 4.0));
            self.down.set_ratio((1.0 / ratio).clamp(0.25, 4.0));
            self.applied_st = self.cents_ct;
            self.applied_timing = self.timing;
        }
        self.fresh = false;
    }
}

impl AqEffect for MicroWidth {
    fn new(rate: f32) -> Self {
        let mut up = PitchShifter::new(rate);
        let mut down = PitchShifter::new(rate);
        up.set_ratio(1.0);
        down.set_ratio(1.0);
        up.set_window_ms(30.0);
        down.set_window_ms(30.0);
        MicroWidth {
            rate,
            dl_mod: DelayLine::from_ms(rate, 48.0),
            dl_pitch: DelayLine::from_ms(rate, 16.0),
            up,
            down,
            focus: TptBiquad::high_pass(rate, 120.0, 0.707),
            w_algo: [1.0, 0.0, 0.0],
            timing: 0.0,
            cents_ct: 9.0,
            rate_hz: 0.30,
            focus_hz: 120.0,
            focus_mix: 1.0,
            width: 0.70,
            mix: 1.0,
            output: 1.0,
            drift: 0.0,
            phase: 0.0,
            mod_phase: 0.0,
            shown_phase: 0.0,
            e_mid: 0.0,
            e_side: 0.0,
            hist: [f32::NAN; HIST],
            hist_at: 0,
            hist_since: 0,
            hist_peak: 0.0,
            hist_step: (rate / 100.0).max(1.0) as usize,
            applied_st: 9.0,
            applied_timing: 0.0,
            applied_hp: 120.0,
            fresh: true,
            since: 0,
        }
    }

    fn reset(&mut self) {
        self.dl_mod.reset();
        self.dl_pitch.reset();
        self.up.reset();
        self.down.reset();
        self.focus.reset();
        self.drift = 0.0;
        self.phase = 0.0;
        self.mod_phase = 0.0;
        self.shown_phase = 0.0;
        self.e_mid = 0.0;
        self.e_side = 0.0;
        self.hist = [f32::NAN; HIST];
        self.hist_at = 0;
        self.hist_since = 0;
        self.hist_peak = 0.0;
        self.applied_st = f32::NAN;
        self.applied_hp = -1.0;
        self.applied_timing = -1.0;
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
        let rate = f64::from(self.rate);
        let max_delay = self.dl_mod.max_delay() as f32 - 2.0;
        let mut shown = self.shown_phase;
        for i in 0..n {
            if self.since % STRIDE == 0 {
                self.follow(&p);
            }
            self.since = self.since.wrapping_add(1);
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
            // The LFO follows the phase through a short glide: Sync or Rate changes never jump the modulation.
            let ph_true = phase as f32;
            if self.since == 1 {
                self.mod_phase = ph_true;
            }
            let dph = (ph_true - self.mod_phase + 1.5).rem_euclid(1.0) - 0.5;
            let mph = (self.mod_phase + dph * (1.0 - (-1.0 / (0.015 * self.rate)).exp())).rem_euclid(1.0);
            self.mod_phase = mph;
            let (xl, xr) = (left[i], right[i]);
            let (xl, xr) = if xl.is_finite() && xr.is_finite() { (xl, xr) } else { (0.0, 0.0) };
            let mid = 0.5 * (xl + xr);
            let side_in = 0.5 * (xl - xr);
            // Focus: high-pass the centre before widening, so bass stays in the middle.
            let focused = self.focus.process(mid);
            let fm = mid + (focused - mid) * self.focus_mix;

            // Chorus and Slap: one modulated delay whose read rate gives an exact deviation in cents.
            let cents_lfo = f64::from(self.cents_ct) * (std::f64::consts::TAU * f64::from(mph)).sin();
            let norm = i0(f64::from(self.cents_ct) / 1_200.0 * LN_2);
            let r = 2f64.powf(cents_lfo / 1_200.0) / norm;
            self.drift += 1.0 - r;
            let base_ch = (12.0 + 16.0 * self.timing) * 0.001 * self.rate;
            let base_sl = (8.0 + 10.0 * self.timing) * 0.001 * self.rate;
            let min_base = base_sl.min(base_ch);
            let limit = (min_base - 0.002 * self.rate).max(1.0) as f64;
            self.drift = self.drift.clamp(-limit, limit);
            self.dl_mod.write(fm);
            let s_ch = self.dl_mod.read_cubic(((base_ch as f64 + self.drift) as f32).clamp(0.5, max_delay));
            let s_sl = self.dl_mod.read_cubic(((base_sl as f64 + self.drift) as f32).clamp(0.5, max_delay));

            // Pitch: two granular shifters, one up and one down by the same cents; the synced phase breathes them.
            let up = self.up.process(fm);
            let down = self.down.process(fm);
            let pulse = (std::f64::consts::TAU * f64::from(mph)).sin() as f32;
            let s_voice = 0.5 * (up * (0.7 + 0.3 * pulse) - down * (0.7 - 0.3 * pulse));
            self.dl_pitch.write(s_voice);
            let base_p = (0.3 + 7.7 * self.timing) * 0.001 * self.rate;
            let s_pitch = self.dl_pitch.read_cubic(base_p.clamp(0.5, self.dl_pitch.max_delay() as f32 - 2.0));

            let s_gen = self.w_algo[0] * s_ch + self.w_algo[1] * s_pitch + self.w_algo[2] * s_sl;
            let side_total = self.width * (side_in + self.mix * SIDE_GAIN * s_gen);
            let mut out_l = (mid + side_total) * self.output;
            let mut out_r = (mid - side_total) * self.output;
            out_l = soft_limit(flush(out_l), 0.94, 0.985);
            out_r = soft_limit(flush(out_r), 0.94, 0.985);
            left[i] = if out_l.is_finite() { out_l } else { 0.0 };
            right[i] = if out_r.is_finite() { out_r } else { 0.0 };

            // Measurement for the picture: side/mid energy and the side envelope over the last second.
            let k = 1.0 - (-1.0 / (0.05 * self.rate)).exp();
            self.e_mid = flush(self.e_mid + k * (mid * mid - self.e_mid));
            self.e_side = flush(self.e_side + k * (side_total * side_total - self.e_side));
            self.hist_peak = self.hist_peak.max(side_total.abs());
            self.hist_since += 1;
            if self.hist_since >= self.hist_step {
                self.hist_since = 0;
                self.hist[self.hist_at % HIST] = (self.hist_peak * 8.0).clamp(0.0, 1.0);
                self.hist_at = self.hist_at.wrapping_add(1);
                self.hist_peak = 0.0;
            }
        }
        self.shown_phase = shown;
        cx.telemetry.readout(readout::EXTRA_1, shown);
        cx.telemetry.readout(readout::EXTRA_2, (self.e_side / self.e_mid.max(1e-12)).sqrt());
        // Publish the side envelope in chronological order.
        let hist: [f32; HIST] = std::array::from_fn(|i| self.hist[i]);
        cx.telemetry.curve(0, &hist);
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-micro-width";
    const VST3_ID: [u8; 16] = [0x8f, 0xf1, 0xfd, 0x0a, 0x4b, 0x14, 0x87, 0x9f, 0xb4, 0x0f, 0xda, 0xb1, 0x81, 0x96, 0xd2, 0x44];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Chorus,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Modulation,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = MicroWidth;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{cents_over, level_at, max_step, null_db, rms, sine, song, white_noise, Stereo};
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
        run_effect::<MicroWidth>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    fn side_of(s: &Stereo) -> Vec<f32> {
        s.l.iter().zip(&s.r).map(|(l, r)| 0.5 * (l - r)).collect()
    }

    /// Pitch of the loudest partial within `span_cents` either side of `near`.
    fn narrow_pitch(v: &[f32], rate: f32, near: f64, span_cents: f64) -> f64 {
        let mut best = near;
        for (span, steps) in [(span_cents, 28), (span_cents / 10.0, 16), (span_cents / 100.0, 16), (span_cents / 1000.0, 16)] {
            let from = best;
            let mut top = f64::NEG_INFINITY;
            for k in 0..=steps {
                let hz = from * ((2.0 * k as f64 / steps as f64 - 1.0) * span / 1_200.0).exp2();
                let level = level_at(v, hz, rate);
                if level > top { (top, best) = (level, hz); }
            }
        }
        best
    }

    fn mono_tone(hz: f64, amp: f32, frames: usize) -> Stereo {
        Stereo::from_mono(sine(hz, amp, frames, RATE))
    }

    #[test]
    fn gate1_micro_width() {
        let profile = FxProfile { tail_s: 0.5, max_peak: 2.2, latency_48k: 0, click_limit: 1.5, presets: (12, 20), song: Some(120.0), probe: 32_768, ..FxProfile::BASE };
        audit_effect::<MicroWidth>("AQ Micro Width", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn the_mono_centre_is_exactly_the_input_centre_and_width_scales_the_sides() {
        // Stereo material and mono material: the mono fold-down is the input's own mid, whatever the settings.
        let stereo_in = Stereo { l: white_noise(0x51a7, 0.35, 48_000), r: white_noise(0x9e37, 0.35, 48_000) };
        for (algo, timing) in [("Chorus", "Tight"), ("Chorus", "Loose"), ("Pitch", "Tight"), ("Pitch", "Loose"), ("Slap", "Tight"), ("Slap", "Loose")] {
            let leaked: &'static [(&str, &str)] = Box::leak(Box::new([("algo", algo), ("timing", timing), ("width", "100"), ("mix", "100"), ("focus", "Off")]));
            let out = play(leaked, &stereo_in);
            let mid_in: Vec<f32> = stereo_in.l.iter().zip(&stereo_in.r).map(|(l, r)| 0.5 * (l + r)).collect();
            let mid_out: Vec<f32> = out.l.iter().zip(&out.r).map(|(l, r)| 0.5 * (l + r)).collect();
            let d = null_db(&mid_out, &mid_in);
            assert!(d < -100.0, "{algo}/{timing}: mono fold-down must be the input centre: {d:.1} dB");
        }
        // Width 0 folds everything to the centre; 50 takes 6 dB off the side; 100 keeps it.
        let mono = mono_tone(700.0, 0.25, 48_000);
        let side_at = |width: &'static str| -> f64 {
            let leaked: &'static [(&str, &str)] = Box::leak(Box::new([("algo", "Chorus"), ("width", width), ("mix", "100"), ("focus", "Off")]));
            rms(&side_of(&play(leaked, &mono)))
        };
        let s100 = side_at("100");
        let s50 = side_at("50");
        let s0 = side_at("0");
        assert!(s100 > 0.01, "the widener must make a mono sound wide: {s100:.4}");
        assert!(s0 < 1e-7, "Width 0 must fold to mono: {s0:.6}");
        let db = 20.0 * (s50 / s100).log10();
        assert!((db + 6.02).abs() < 0.35, "Width 50 must halve the side: {db:.2} dB");
        // Mix 0 adds nothing on top of the input's own side.
        let s_mix0 = rms(&side_of(&play(&[("algo", "Chorus"), ("width", "100"), ("mix", "0")], &mono)));
        assert!(s_mix0 < 1e-7, "Mix 0 on a mono sound must not widen it: {s_mix0:.6}");
    }

    #[test]
    fn focus_keeps_the_bass_in_the_middle() {
        let side_at = |hz: f64, focus: &'static str| -> f64 {
            let leaked: &'static [(&str, &str)] = Box::leak(Box::new([("algo", "Chorus"), ("width", "100"), ("mix", "100"), ("timing", "Tight"), ("focus", focus), ("sync", "1/4"), ("cents", "10.0 ct")]));
            rms(&side_of(&play(leaked, &mono_tone(hz, 0.3, 48_000)))[12_000..])
        };
        // 80 Hz: Focus 800 Hz removes most of the side; 2 kHz is left alone.
        let (lo_off, lo_on) = (side_at(80.0, "Off"), side_at(80.0, "800 Hz"));
        let db_lo = 20.0 * (lo_on / lo_off.max(1e-12)).log10();
        eprintln!("focus at 80 Hz: {db_lo:.2} dB");
        assert!(db_lo < -12.0, "Focus 800 Hz must keep 80 Hz out of the side: {db_lo:.2} dB");
        let (hi_off, hi_on) = (side_at(2_000.0, "Off"), side_at(2_000.0, "800 Hz"));
        let db_hi = 20.0 * (hi_on / hi_off.max(1e-12)).log10();
        assert!(db_hi.abs() < 2.0, "Focus 800 Hz must leave 2 kHz alone: {db_hi:.2} dB");
    }

    #[test]
    fn cents_are_what_the_knob_says_for_the_modulated_delays_and_the_pitch_voices() {
        // Chorus and Slap: the side's instantaneous frequency deviates from the input by +-Cents.
        for algo in ["Chorus", "Slap"] {
            for text in ["9.0 ct", "15.0 ct", "25.0 ct"] {
                let st = steps(&[("algo", algo), ("timing", "Tight"), ("cents", text), ("sync", "1/4"), ("width", "100"), ("mix", "100"), ("focus", "Off")]);
                let want = PARAMS[P_CENTS].value(st[P_CENTS]) as f64;
                let mut dsp = MicroWidth::new(RATE);
                dsp.reset();
                let frames = 2 * 48_000;
                let mut out = mono_tone(1_000.0, 0.3, frames);
                let mut at = 0usize;
                while at < frames {
                    let to = (at + 256).min(frames);
                    let params = ParamView { steps: &st, defs: &PARAMS };
                    let beats = Some(at as f64 / RATE as f64 * 2.0);
                    let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                    dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                    at = to;
                }
                let side = side_of(&out);
                // Positive-going zero crossings after the start-up, interpolated to sub-sample accuracy:
                // periods -> instantaneous cents.
                let from = 48_000usize;
                let mut cross: Vec<f64> = Vec::new();
                for i in from + 1..frames {
                    if side[i - 1] <= 0.0 && side[i] > 0.0 {
                        let t = (i - 1) as f64 - f64::from(side[i - 1]) / f64::from(side[i] - side[i - 1]);
                        cross.push(t);
                    }
                }
                let mut top = 0f64;
                for k in cross.windows(2) {
                    let hz = f64::from(RATE) / (k[1] - k[0]);
                    top = top.max((1_200.0 * (hz / 1_000.0).log2()).abs());
                }
                eprintln!("{algo} {text}: measured max deviation {top:.2} cents");
                assert!((top - want).abs() < 2.0, "{algo} {text}: measured {top:.2} cents, want {want:.1}");
            }
        }
        // Pitch: the two voices sit at +Cents and -Cents, each within two cents.
        for text in ["9.0 ct", "15.0 ct", "25.0 ct"] {
            let st = steps(&[("algo", "Pitch"), ("timing", "Tight"), ("cents", text), ("sync", "1/4"), ("width", "100"), ("mix", "100"), ("focus", "Off")]);
            let want = PARAMS[P_CENTS].value(st[P_CENTS]) as f64;
            let mut dsp = MicroWidth::new(RATE);
            dsp.reset();
            let frames = 2 * 48_000;
            let mut out = mono_tone(1_000.0, 0.3, frames);
            let mut at = 0usize;
            while at < frames {
                let to = (at + 256).min(frames);
                let params = ParamView { steps: &st, defs: &PARAMS };
                let beats = Some(at as f64 / RATE as f64 * 2.0);
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            let side = side_of(&out);
            let tail = &side[48_000..];
            // Both voices are in the side by construction: a wide search would jump from one to the other, so each
            // one is measured in a narrow band of 3.5 cents around where the knob says it should be.
            let f_up = 1_000.0 * 2f64.powf(want / 1_200.0);
            let f_down = 1_000.0 * 2f64.powf(-want / 1_200.0);
            let up = narrow_pitch(tail, RATE, f_up, 3.5);
            let down = narrow_pitch(tail, RATE, f_down, 3.5);
            let cu = cents_over(up, 1_000.0);
            let cd = cents_over(down, 1_000.0);
            let side_rms = f64::from(rms(tail));
            let a_up = level_at(tail, f_up, RATE);
            let a_down = level_at(tail, f_down, RATE);
            eprintln!("Pitch {text}: +{cu:.2} / {cd:.2} cents (voice levels {a_up:.3} / {a_down:.3}, side rms {side_rms:.3})");
            assert!(a_up > 0.25 * side_rms, "Pitch {text}: the up voice is missing from the side (level {a_up:.3} vs side rms {side_rms:.3})");
            assert!(a_down > 0.25 * side_rms, "Pitch {text}: the down voice is missing from the side (level {a_down:.3} vs side rms {side_rms:.3})");
            assert!((cu - want).abs() < 2.0, "Pitch {text}: up voice at {cu:.2} cents, want {want:.1}");
            assert!((cd + want).abs() < 2.0, "Pitch {text}: down voice at {cd:.2} cents, want -{want:.1}");
        }
        // The three algorithms sound different from one another.
        let st_of = |algo: &'static str| steps(&[("algo", algo), ("width", "100"), ("mix", "100"), ("focus", "Off"), ("sync", "1/4")]);
        let mut outs = Vec::new();
        for algo in ["Chorus", "Pitch", "Slap"] {
            let mut dsp = MicroWidth::new(RATE);
            dsp.reset();
            let frames = 48_000;
            let mut out = mono_tone(440.0, 0.25, frames);
            let st = st_of(algo);
            let mut at = 0usize;
            while at < frames {
                let to = (at + 256).min(frames);
                let params = ParamView { steps: &st, defs: &PARAMS };
                let beats = Some(at as f64 / RATE as f64 * 2.0);
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            outs.push(out);
        }
        for i in 0..outs.len() {
            for j in i + 1..outs.len() {
                let d = null_db(&outs[i].l[12_000..], &outs[j].l[12_000..]).max(null_db(&outs[i].r[12_000..], &outs[j].r[12_000..]));
                assert!(d > -25.0, "algorithms {i} and {j} sound too alike ({d:.1} dB)");
            }
        }
    }

    #[test]
    fn sync_follows_the_song_and_free_rate_runs_in_hz() {
        let tm = aq_ui::AqTelemetry::default();
        for (name, cycle) in [("1/1", 4.0f64), ("1/2", 2.0), ("1/4", 1.0), ("1/4T", 2.0 / 3.0), ("1/8", 0.5), ("1/16", 0.25)] {
            let st = steps(&[("sync", name)]);
            let run = |block: usize, start: f64, frames: usize| -> f32 {
                let mut dsp = MicroWidth::new(RATE);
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
        // Free at 0.50 Hz for one second: half a cycle.
        let st = steps(&[("sync", "Free"), ("rate", "0.50")]);
        let mut dsp = MicroWidth::new(RATE);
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
    fn silence_mix_output_and_extremes_behave() {
        let quiet = play(&[], &Stereo::silence(96_000));
        assert!(quiet.peak() == 0.0, "silence in must stay exactly silent: {}", quiet.peak());
        let mono = mono_tone(440.0, 0.25, 48_000);
        let out = play(&[("width", "0")], &mono);
        assert!(null_db(&out.l, &mono.l) < -120.0 && null_db(&out.r, &mono.r) < -120.0, "Width 0 must leave the centre exactly as it came");
        let up = play(&[("width", "0"), ("output", "6")], &mono);
        let ratio = 20.0 * (rms(&up.l) / rms(&mono.l)).log10();
        assert!((ratio - 6.0).abs() < 0.05, "Output 6 dB gave {ratio:.2} dB");
        let extremes: &'static [(&str, &str)] = Box::leak(Box::new([
            ("algo", "Pitch"), ("timing", "Loose"), ("cents", "30.0 ct"), ("sync", "1/16"), ("focus", "Off"), ("width", "100"), ("mix", "100"), ("output", "12"),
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
                let rate = PARAMS[P_RATE].value(st[P_RATE]);
                for synced in [0.5f32, 1.0, 2.0, 3.0, 4.0, 8.0] {
                    assert!((rate - synced).abs() > 0.02, "{name}: Free {rate} Hz is a Sync rate at 120 BPM");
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
            ("algo", "Chorus", "Pitch"), ("algo", "Pitch", "Slap"), ("timing", "Tight", "Loose"), ("cents", "2.0 ct", "30.0 ct"), ("sync", "1/4", "1/16"),
            ("focus", "Off", "800 Hz"), ("width", "10", "100"), ("mix", "10", "100"), ("output", "-10", "8"),
        ];
        for (id, from, to) in moves {
            let mk = |val: &'static str| -> &'static [(&'static str, &'static str)] { Box::leak(Box::new([(*id, val)])) };
            let (a, b) = (steps(mk(from)), steps(mk(to)));
            let mut dsp = MicroWidth::new(RATE);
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
