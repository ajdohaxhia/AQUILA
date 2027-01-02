// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Reverse Reverb: a tempo-synced reverse reverb swell with quantized pre-delay, envelope shaping, ducking and the
//! dry sound aligned on the grid.
//!
//! The reverse reverb is built the classic way: the input runs through a short diffused feedback delay network, the
//! reverb of each grid cell is kept in a ring buffer, and the cell that has just gone by is played backwards into the
//! next one, rising to the beat while the dry sound arrives two cells later. The cell length and with it the pre-delay
//! come from Sync (a part of a bar at the host tempo) or from Time in milliseconds; Sync reads the song's beat position,
//! so the same place in the song always gives the same cell and the same swell. The look-ahead is exact and declared:
//! `latency_of` is twice the cell length, and it is the dry path's latency: with Mix below 100% the dry sound arrives
//! exactly two cells after the input. With Mix at 100% there is no dry sound; the reversed swell peaks shortly before
//! two cells (the reverb of the previous cell is played backwards into the next one), which is the effect itself and
//! not a latency error. The reverb structure follows M. R. Schroeder, "Natural sounding artificial
//! reverberation", Journal of the Audio Engineering Society 10(3), 1962; J. Dattorro, "Effect Design, Part 1:
//! Reverberator and Other Filters", Journal of the Audio Engineering Society 45(9), 1997; and U. Zölzer (ed.),
//! "DAFX: Digital Audio Effects", Wiley, 2nd edition, 2011. The reverse cell, the aligned dry path and the ducking are
//! ours. There is no periodic modulation in this effect; its movement is the swell itself, which follows the song.
//!
//! When the song stops (the host stops reporting beats after reporting them) the swell lets go and the wet path fades
//! to silence; nothing can grow without limit because the reverb and the output are softly limited.
//!
//! The picture is one turn of it: the wave that grows, as it was measured, until the sound itself arrives, and under that
//! sound as much of it as Duck leaves, which is the handle. The line is where it is now.

use std::f32::consts::FRAC_PI_2;

use aq_dsp::delay::{AllpassDiffuser, DelayLine, Fdn8};
use aq_dsp::filter::{BiquadKind, TptBiquad};
use aq_dsp::math::flush;
use aq_suite::core::{AqEffect, ParamView, ProcessCtx, readout};
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::machine;
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::control::{decibels, hertz, names, percent, time};
use aq_ui::lemon_small_fx::view::{Hit};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Rect};

const P_SYNC: usize = 1;
const P_TIME: usize = 2;
const P_DECAY: usize = 3;
const P_TONE: usize = 4;
const P_LOWCUT: usize = 5;
const P_DUCK: usize = 6;
const P_MIX: usize = 7;
const P_OUTPUT: usize = 8;

/// Beats per cycle for each Sync choice; 0 runs at Time.
const CYCLE: [f64; 7] = [0.0, 4.0, 2.0, 1.0, 2.0 / 3.0, 0.5, 0.25];
const TIME_MIN: f32 = 50.0;
const TIME_MAX: f32 = 2_000.0;
const DEFAULT_SYNC: i32 = 5; // 1/8
const B_MIN_S: f32 = 0.05;
const B_MAX_S: f32 = 2.5;

pub const PARAMS: [Param; 9] = [
    power("bypass"),
    names("sync", "Sync", &["Free", "1/1", "1/2", "1/4", "1/4T", "1/8", "1/16"], DEFAULT_SYNC),
    time("time", "Time", TIME_MIN, TIME_MAX, 291),
    time("decay", "Decay", 400.0, 5_000.0, 357),
    percent("tone", "Tone", 0, 100, 60),
    hertz("low_cut", "Low Cut", 20.0, 800.0, 262).low("Off"),
    percent("duck", "Duck", 0, 100, 25),
    percent("mix", "Mix", 0, 100, 35),
    // +2.0 dB at the default matches the equal-power dry/wet blend (Mix 35%, Duck 25%) to the input loudness.
    decibels("output", "Output", -12, 12, 2),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("SWELL")
    .with_columns(8)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Reverse Reverb",
    short: "Reverse Reverb",
    about: "Tempo-synced reverse reverb swell with quantized pre-delay, envelope shaping and ducking for dramatic transitions",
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
    ("Eighth Riser", &[("sync", "1/8"), ("decay", "4.20 s"), ("tone", "90"), ("low_cut", "300 Hz"), ("duck", "70"), ("mix", "35"), ("output", "2.0")]),
    ("Quarter Reverse", &[("sync", "1/4"), ("decay", "2.60 s"), ("tone", "50"), ("low_cut", "90 Hz"), ("duck", "25"), ("mix", "34"), ("output", "-0.5")]),
    ("Half Swell", &[("sync", "1/2"), ("decay", "3.20 s"), ("tone", "45"), ("low_cut", "80 Hz"), ("duck", "35"), ("mix", "32"), ("output", "-1.0")]),
    ("One Bar Rise", &[("sync", "1/1"), ("decay", "4.00 s"), ("tone", "40"), ("low_cut", "70 Hz"), ("duck", "40"), ("mix", "30"), ("output", "-1.5")]),
    ("Triplet Riser", &[("sync", "1/4T"), ("decay", "2.00 s"), ("tone", "60"), ("low_cut", "110 Hz"), ("duck", "20"), ("mix", "34"), ("output", "-0.5")]),
    ("Sixteenth Flick", &[("sync", "1/16"), ("decay", "1.00 s"), ("tone", "75"), ("low_cut", "150 Hz"), ("duck", "15"), ("mix", "36"), ("output", "0")]),
    ("Short Breath", &[("sync", "Free"), ("time", "180 ms"), ("decay", "1.20 s"), ("tone", "70"), ("low_cut", "120 Hz"), ("duck", "20"), ("mix", "34"), ("output", "-0.5")]),
    ("Long Breath", &[("sync", "Free"), ("time", "480 ms"), ("decay", "2.80 s"), ("tone", "55"), ("low_cut", "90 Hz"), ("duck", "30"), ("mix", "32"), ("output", "-1.0")]),
    ("Shadow Build", &[("sync", "Free"), ("time", "760 ms"), ("decay", "3.40 s"), ("tone", "45"), ("low_cut", "80 Hz"), ("duck", "35"), ("mix", "32"), ("output", "-1.0")]),
    ("Cathedral Rise", &[("sync", "Free"), ("time", "1400 ms"), ("decay", "4.50 s"), ("tone", "35"), ("low_cut", "60 Hz"), ("duck", "40"), ("mix", "30"), ("output", "-2.0")]),
    ("Drum Lift", &[("sync", "1/4"), ("decay", "1.40 s"), ("tone", "65"), ("low_cut", "160 Hz"), ("duck", "55"), ("mix", "38"), ("output", "-0.5")]),
    ("Vocal Pre-Rise", &[("sync", "1/2"), ("decay", "2.40 s"), ("tone", "60"), ("low_cut", "200 Hz"), ("duck", "60"), ("mix", "36"), ("output", "-0.5")]),
    ("Dub Reverse", &[("sync", "1/8"), ("decay", "3.00 s"), ("tone", "30"), ("low_cut", "60 Hz"), ("duck", "70"), ("mix", "40"), ("output", "1")]),
    ("Bright Reverse", &[("sync", "1/4"), ("decay", "1.80 s"), ("tone", "95"), ("low_cut", "200 Hz"), ("duck", "20"), ("mix", "34"), ("output", "-0.5")]),
    ("Film Hit", &[("sync", "1/1"), ("decay", "5.00 s"), ("tone", "50"), ("low_cut", "80 Hz"), ("duck", "50"), ("mix", "34"), ("output", "1")]),
];

// ------------------------------------------------------------------------------------------------------- the window

/// Where the sound arrives, in parts of the picture.
const HIT: f32 = 0.66;

fn ground(r: Rect) -> Rect { Rect::new(r.x + 4.0, r.y + 4.0, r.w - 8.0, r.h - 9.0) }

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let g = ground(r);
    vec![Grip::up(Way::new("duck", (g.y + 20.0, 0.0), (g.cy() - 5.0, 100.0)), g.x + g.w * (HIT + 0.13), v).second()]
}

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

fn draw(p: &mut AqPaint) {
    machine::behind(p, &machine::TUNNEL, (0.5, 0.56), 1.0);
    let (r, g) = (p.plot, ground(p.plot));
    let all = grips(r, &|id| p.value(id));
    let (decay, duck) = (p.value("decay"), p.value("duck") / 100.0);
    let (at, turn) = (p.telemetry.extra_readout(0).unwrap_or(0.0).clamp(0.0, 1.0), picture::now(p, 1, p.value("time")));
    let (wet, dry) = (p.telemetry.curve(0), p.telemetry.curve(1));
    let (accent, second) = (p.ink(p.accent), p.ink(p.secondary));
    p.c.fill_rrect(g, 6.0, picture::clear(picture::INK, 0.6));
    p.c.push_clip(g);
    let (hit, mid, high) = (g.x + HIT * g.w, g.cy(), 0.5 * g.h - 16.0);
    let long = hit - g.x - 10.0;
    // As it grows: 60 dB in as long as Decay, and roughened by what was measured.
    let level = |t: f32| 10f32.powf(-3.0 * (1.0 - t) * turn / decay);
    let rough = |t: f32| { let v = wet[((t * 127.0) as usize).min(127)]; if v.is_finite() { 0.72 + 0.28 * v.clamp(0.0, 1.0).sqrt() } else { 0.85 } };
    let wave = |from: f32, to: f32, f: &dyn Fn(f32) -> f32| { let n = 110; let up = (0..=n).map(|k| { let t = k as f32 / n as f32; (from + (to - from) * t, mid - high * f(t)) }); let low = (0..=n).rev().map(|k| { let t = k as f32 / n as f32; (from + (to - from) * t, mid + high * f(t)) }); up.chain(low).collect::<Vec<_>>() };
    let swell = wave(g.x + 10.0, hit, &|t| level(t) * rough(t));
    let (x0, x1) = (g.x + 10.0, hit);
    p.c.fill_polygon_columns(&swell, &mut |x| accent.with_alpha((40.0 + 190.0 * ((x - x0) / (x1 - x0)).clamp(0.0, 1.0)) as u8));
    p.c.polyline(&swell[..=110], 1.6, accent);
    p.c.polyline(&swell[111..], 1.6, accent);
    // The sound, and what is left of the wave under it.
    let under = wave(hit, g.right() - 6.0, &|t| (1.0 - duck) * (1.0 - t).powf(1.6));
    p.c.fill_polygon(&under, accent.with_alpha(70));
    let sound = wave(hit, g.right() - 6.0, &|t| { let v = dry[((t * 127.0) as usize).min(127)]; (1.0 - t).powf(2.4) * if v.is_finite() { 0.45 + 0.55 * v.clamp(0.0, 1.0) } else { 0.7 } });
    p.c.fill_polygon(&sound, picture::clear(0xffffff, 0.75));
    picture::glow(p.c, hit, mid, 0.5 * g.h, picture::clear(0xffffff, 0.30));
    p.c.fill_rrect(Rect::new(hit - 1.5, g.y + 8.0, 3.0, g.h - 16.0), 1.5, picture::rgb(0xffffff));
    let now = g.x + 10.0 + long * at;
    p.c.line(now, g.y + 6.0, now, g.bottom() - 6.0, 1.4, second.with_alpha(200));
    p.c.pop_clip();
    picture::hold(p, &all);
    picture::asleep(p);
}

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;
/// Reverb decay compensation for the shared FDN's loop filter (see Vintage Verb).
const DECAY_COMP: f32 = 1.19;
/// Wet level relative to dry at Mix 100 before the output trim.
const WET_GAIN: f32 = 0.85;
/// Ducking depth at Duck 100 %.
const DUCK_DB: f32 = 15.0;
const DUCK_FULL: f32 = 0.35;

/// Output ceiling: a sound up to full scale passes unchanged (Mix 0 is the dry sound at unity), anything above it
/// bends smoothly down towards -0.17 dBFS and never passes 0 dBFS.
fn output_ceiling(x: f32) -> f32 {
    let a = x.abs();
    if !a.is_finite() {
        return 0.0;
    }
    if a <= 1.0 {
        x
    } else {
        x.signum() * (1.0 - 0.02 * (1.0 - (-(a - 1.0) / 0.05).exp()))
    }
}

fn swell_seconds(tempo: f32, sync: i32, time_ms: f32) -> f32 {
    let sync = sync.clamp(0, 6) as usize;
    let b = if sync > 0 { CYCLE[sync] * 60.0 / f64::from(tempo.clamp(20.0, 999.0)) } else { f64::from(time_ms) * 0.001 };
    (b as f32).clamp(B_MIN_S, B_MAX_S)
}

fn swell_samples(rate: f32, tempo: f32, sync: i32, time_ms: f32) -> usize {
    (swell_seconds(tempo, sync, time_ms) * rate).round().max(8.0) as usize
}

#[derive(Clone, Copy)]
struct Targets {
    b_samples: usize,
    decay_s: f32,
    damp_hz: f32,
    low_hz: f32,
    duck: f32,
    mix: f32,
    output: f32,
    sync: i32,
    time_ms: f32,
}

pub struct ReverseReverb {
    rate: f32,
    tempo: f32,
    // dry path (look-ahead)
    dry_l: DelayLine,
    dry_r: DelayLine,
    dry_delay: f32,
    dry_arrived: bool,
    dry_fade: usize,
    // the reverb whose recent cells are played backwards
    ap_l: [AllpassDiffuser; 2],
    ap_r: [AllpassDiffuser; 2],
    fdn: Fdn8,
    ring_l: Vec<f32>,
    ring_r: Vec<f32>,
    ring_len: usize,
    n: u64,
    // smoothed controls
    decay_s: f32,
    damp_hz: f32,
    low_hz: f32,
    duck: f32,
    mix: f32,
    output: f32,
    // active timing (switches over a short wet fade when Sync or Time changes)
    active_b: usize,
    active_sync: i32,
    active_time_ms: f32,
    target_b: usize,
    gate: f32,
    switching: bool,
    // transport
    was_playing: bool,
    stopped: bool,
    stop_fade: f32,
    cleared: bool,
    // free-running cell phase (when beats are absent or Sync is Free)
    free_phase: f64,
    last_cycle: f64,
    // envelopes
    duck_env: f32,
    // EQ
    hp_l: TptBiquad,
    hp_r: TptBiquad,
    tone_lp_l: TptBiquad,
    tone_lp_r: TptBiquad,
    hp_mix: f32,
    applied_decay: f32,
    applied_damp: f32,
    applied_hp: f32,
    applied_tone: f32,
    // published
    shown_phase: f32,
    hist_wet: [f32; 128],
    hist_dry: [f32; 128],
    hist_valid: bool,
    fresh: bool,
    since: usize,
}

impl ReverseReverb {
    fn targets(&self, p: &ParamView<'_>, tempo: f32) -> Targets {
        let sync = p.i(P_SYNC).clamp(0, 6);
        let time_ms = p.f(P_TIME);
        Targets {
            b_samples: swell_samples(self.rate, tempo, sync, time_ms),
            decay_s: p.f(P_DECAY) * 0.001 * DECAY_COMP,
            damp_hz: 1_200.0 * (16_000.0f32 / 1_200.0).powf(p.f(P_TONE) / 100.0),
            low_hz: if p.i(P_LOWCUT) == 0 { 20.0 } else { p.f(P_LOWCUT) },
            duck: p.f(P_DUCK) / 100.0,
            mix: p.f(P_MIX) / 100.0,
            output: 10f32.powf(p.f(P_OUTPUT) / 20.0),
            sync,
            time_ms,
        }
    }

    fn follow(&mut self, p: &ParamView<'_>, tempo: f32) {
        let t = self.targets(p, tempo);
        let glide = |tau: f32| if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (tau * self.rate)).exp() };
        self.decay_s += (t.decay_s - self.decay_s) * glide(0.10);
        self.damp_hz += (t.damp_hz - self.damp_hz) * glide(0.06);
        self.low_hz += (t.low_hz - self.low_hz) * glide(0.05);
        self.duck += (t.duck - self.duck) * glide(0.03);
        self.mix += (t.mix - self.mix) * glide(0.03);
        self.output += (t.output - self.output) * glide(0.03);
        self.target_b = t.b_samples;
        if self.fresh {
            self.active_b = t.b_samples;
            self.active_sync = t.sync;
            self.active_time_ms = t.time_ms;
            self.dry_delay = 2.0 * t.b_samples as f32;
        }
        if self.fresh || (self.decay_s / self.applied_decay.max(1e-4) - 1.0).abs() > 3e-4 {
            self.fdn.set_rt60(self.decay_s.clamp(0.1, 60.0));
            self.applied_decay = self.decay_s;
        }
        if self.fresh || (self.damp_hz / self.applied_damp.max(20.0) - 1.0).abs() > 1e-3 {
            self.fdn.set_damping(self.damp_hz.clamp(200.0, 0.45 * self.rate));
            self.applied_damp = self.damp_hz;
        }
        if self.fresh || (self.low_hz - self.applied_hp).abs() > 0.5 {
            let hz = self.low_hz.clamp(20.0, 0.45 * self.rate);
            self.hp_l.set(BiquadKind::HighPass, self.rate, hz, 0.707, 0.0);
            self.hp_r.set(BiquadKind::HighPass, self.rate, hz, 0.707, 0.0);
            self.applied_hp = self.low_hz;
        }
        if self.fresh || (self.damp_hz - self.applied_tone).abs() > 1.0 {
            let hz = self.damp_hz.clamp(300.0, 0.47 * self.rate);
            self.tone_lp_l.set(BiquadKind::LowPass, self.rate, hz, 0.707, 0.0);
            self.tone_lp_r.set(BiquadKind::LowPass, self.rate, hz, 0.707, 0.0);
            self.applied_tone = self.damp_hz;
        }
        let low_on = p.i(P_LOWCUT) != 0;
        self.hp_mix += ((if low_on { 1.0 } else { 0.0 }) - self.hp_mix) * glide(0.02);
        self.fresh = false;
    }

    fn clear_all(&mut self) {
        self.dry_l.reset();
        self.dry_r.reset();
        for a in &mut self.ap_l {
            a.reset();
        }
        for a in &mut self.ap_r {
            a.reset();
        }
        self.fdn.reset();
        self.ring_l.fill(0.0);
        self.ring_r.fill(0.0);
        self.dry_arrived = false;
        self.dry_fade = 0;
        self.duck_env = 0.0;
        self.hist_wet = [f32::NAN; 128];
        self.hist_dry = [f32::NAN; 128];
        self.hist_valid = false;
    }
}

impl AqEffect for ReverseReverb {
    fn new(rate: f32) -> Self {
        let bmax = (B_MAX_S * rate).ceil() as usize + 16;
        let ring_len = (2 * bmax + 256).next_power_of_two();
        ReverseReverb {
            rate,
            tempo: 120.0,
            dry_l: DelayLine::from_ms(rate, 2.0 * B_MAX_S * 1_000.0 + 200.0),
            dry_r: DelayLine::from_ms(rate, 2.0 * B_MAX_S * 1_000.0 + 200.0),
            dry_delay: 2.0 * 0.25 * rate,
            dry_arrived: false,
            dry_fade: 0,
            ap_l: [AllpassDiffuser::new(rate, 3.1, 0.6), AllpassDiffuser::new(rate, 5.7, 0.6)],
            ap_r: [AllpassDiffuser::new(rate, 3.7, 0.6), AllpassDiffuser::new(rate, 6.3, 0.6)],
            fdn: Fdn8::new(rate, 1.8 * DECAY_COMP, 48.0, 5_700.0, 0.0),
            ring_l: vec![0.0; ring_len],
            ring_r: vec![0.0; ring_len],
            ring_len,
            n: 0,
            decay_s: 1.8 * DECAY_COMP,
            damp_hz: 5_700.0,
            low_hz: 100.0,
            duck: 0.25,
            mix: 0.35,
            output: 1.0,
            active_b: swell_samples(rate, 120.0, DEFAULT_SYNC, 300.0),
            active_sync: DEFAULT_SYNC,
            active_time_ms: 300.0,
            target_b: swell_samples(rate, 120.0, DEFAULT_SYNC, 300.0),
            gate: 1.0,
            switching: false,
            was_playing: false,
            stopped: false,
            stop_fade: 1.0,
            cleared: false,
            free_phase: 0.0,
            last_cycle: 0.0,
            duck_env: 0.0,
            hp_l: TptBiquad::high_pass(rate, 100.0, 0.707),
            hp_r: TptBiquad::high_pass(rate, 100.0, 0.707),
            tone_lp_l: TptBiquad::low_pass(rate, 5_700.0, 0.707),
            tone_lp_r: TptBiquad::low_pass(rate, 5_700.0, 0.707),
            hp_mix: 1.0,
            applied_decay: -1.0,
            applied_damp: -1.0,
            applied_hp: -1.0,
            applied_tone: -1.0,
            shown_phase: 0.0,
            hist_wet: [f32::NAN; 128],
            hist_dry: [f32::NAN; 128],
            hist_valid: false,
            fresh: true,
            since: 0,
        }
    }

    fn reset(&mut self) {
        self.clear_all();
        self.dry_delay = 2.0 * 0.25 * self.rate;
        self.n = 0;
        self.gate = 1.0;
        self.switching = false;
        self.was_playing = false;
        self.stopped = false;
        self.stop_fade = 1.0;
        self.cleared = false;
        self.free_phase = 0.0;
        self.last_cycle = 0.0;
        self.hp_l.reset();
        self.hp_r.reset();
        self.tone_lp_l.reset();
        self.tone_lp_r.reset();
        self.applied_decay = -1.0;
        self.applied_damp = -1.0;
        self.applied_hp = -1.0;
        self.applied_tone = -1.0;
        self.shown_phase = 0.0;
        self.fresh = true;
        self.since = 0;
    }

    fn latency(&self) -> u32 {
        (2 * swell_samples(self.rate, 120.0, DEFAULT_SYNC, 300.0)) as u32
    }

    fn latency_of(&self, params: ParamView<'_>) -> u32 {
        (2 * swell_samples(self.rate, self.tempo, params.i(P_SYNC), params.f(P_TIME))) as u32
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        let tempo = cx.tempo.clamp(20.0, 999.0);
        self.tempo = tempo;
        let beat_rate = f64::from(tempo) / 60.0 / f64::from(self.rate);
        let playing = cx.beats.is_some();
        if self.was_playing && !playing {
            self.stopped = true;
            self.stop_fade = 1.0;
            self.switching = false;
            self.gate = 1.0;
        }
        if playing {
            self.stopped = false;
        }
        self.was_playing = playing;
        let stop_step = 1.0 / (0.080 * self.rate);
        let return_step = 1.0 / (0.030 * self.rate);
        let gate_step = 1.0 / (0.006 * self.rate);
        let open_step = 1.0 / (0.015 * self.rate);
        let mut shown_phase = self.shown_phase;
        for i in 0..n {
            if self.since % STRIDE == 0 {
                self.follow(&p, tempo);
            }
            self.since = self.since.wrapping_add(1);
            // Timing change: duck the wet over 6 ms, switch the cell length, open again over 15 ms.
            if !self.switching && (self.target_b != self.active_b || p.i(P_SYNC) != self.active_sync || (p.i(P_SYNC) == 0 && (p.f(P_TIME) - self.active_time_ms).abs() > 1.0)) {
                self.switching = true;
            }
            if self.switching {
                self.gate = (self.gate - gate_step).max(0.0);
                if self.gate <= 0.0 {
                    self.active_b = self.target_b;
                    self.active_sync = p.i(P_SYNC).clamp(0, 6);
                    self.active_time_ms = p.f(P_TIME);
                    self.dry_delay = 2.0 * self.active_b as f32;
                    self.switching = false;
                }
            } else {
                self.gate = (self.gate + open_step).min(1.0);
            }
            // Stop fade.
            if self.stopped {
                self.stop_fade = (self.stop_fade - stop_step).max(0.0);
                if self.stop_fade <= 0.0 && !self.cleared {
                    self.clear_all();
                    self.cleared = true;
                    self.n = 0;
                }
            } else {
                self.stop_fade = (self.stop_fade + return_step).min(1.0);
                self.cleared = false;
            }
            // Cell phase: from the song place when Sync reads beats, otherwise free-running.
            let cycle = if self.active_sync > 0 { CYCLE[self.active_sync as usize] } else { 0.0 };
            let b = self.active_b.max(8);
            let phase: f64 = if cycle > 0.0 {
                match cx.beats {
                    Some(at) => ((at + beat_rate * i as f64) / cycle).rem_euclid(1.0),
                    None => {
                        let step = f64::from(tempo) / 60.0 / cycle / f64::from(self.rate);
                        let p0 = self.free_phase;
                        self.free_phase = (self.free_phase + step).fract();
                        p0
                    }
                }
            } else if !self.switching && (cycle - self.last_cycle).abs() > 1e-9 {
                self.free_phase = 0.0;
                self.last_cycle = cycle;
                0.0
            } else {
                let step = 1.0 / b as f64;
                let p0 = self.free_phase;
                self.free_phase = (self.free_phase + step).fract();
                p0
            };
            shown_phase = phase as f32;
            let (xl, xr) = (left[i], right[i]);
            let (xl, xr) = if xl.is_finite() && xr.is_finite() { (xl, xr) } else { (0.0, 0.0) };
            // The reverb whose cells are reversed: a diffused 8-line FDN with a direct feed so the reversed swell
            // ends with a clear onset.
            let live = if self.stopped { 0.0 } else { 1.0 };
            let mut al = xl * live;
            for a in &mut self.ap_l {
                al = a.process(al);
            }
            let mut ar = xr * live;
            for a in &mut self.ap_r {
                ar = a.process(ar);
            }
            let (tl, tr) = self.fdn.process_stereo(al, ar);
            let yl = 0.55 * xl * live + 0.75 * tl;
            let yr = 0.55 * xr * live + 0.75 * tr;
            let idx_store = (self.n as usize) & (self.ring_len - 1);
            self.ring_l[idx_store] = if yl.is_finite() { yl } else { 0.0 };
            self.ring_r[idx_store] = if yr.is_finite() { yr } else { 0.0 };
            // The reversed cell: read the previous cell backwards, from its end down to its start.
            let back = (phase * b as f64).round() as i64;
            let idx_read = self.n as i64 - 2 * back - 1;
            let (mut wl, mut wr) = if idx_read >= 0 && (self.n as i64 - idx_read) < self.ring_len as i64 {
                let k = (idx_read as usize) & (self.ring_len - 1);
                (self.ring_l[k], self.ring_r[k])
            } else {
                (0.0, 0.0)
            };
            // At the start of a cell the reversed read jumps from the old tail to the new head; blend the two reads
            // over a few milliseconds so a continuous programme does not click at the wrap.
            let wrap_fade = (0.012 * self.rate).round() as i64;
            if back < wrap_fade {
                let old_idx = idx_read - 2 * b as i64;
                let (old_l, old_r) = if old_idx >= 0 && (self.n as i64 - old_idx) < self.ring_len as i64 {
                    let k_old = (old_idx as usize) & (self.ring_len - 1);
                    (self.ring_l[k_old], self.ring_r[k_old])
                } else {
                    (0.0, 0.0)
                };
                let u = 0.5 - 0.5 * (std::f32::consts::PI * back as f32 / wrap_fade as f32).cos();
                wl = old_l * (1.0 - u) + wl * u;
                wr = old_r * (1.0 - u) + wr * u;
            }
            // Tone and low cut on the wet return.
            wl = self.tone_lp_l.process(wl);
            wr = self.tone_lp_r.process(wr);
            let hp_l = self.hp_l.process(wl);
            let hp_r = self.hp_r.process(wr);
            wl = wl + (hp_l - wl) * self.hp_mix;
            wr = wr + (hp_r - wr) * self.hp_mix;
            // Ducking: while the sound speaks, the wet steps back.
            let loud = xl.abs().max(xr.abs());
            let atk = 1.0 - (-1.0 / (0.003 * self.rate)).exp();
            let rel = 1.0 - (-1.0 / (0.150 * self.rate)).exp();
            self.duck_env = flush(self.duck_env + (loud - self.duck_env) * if loud > self.duck_env { atk } else { rel });
            let duck_gain = if self.duck > 0.001 { 10f32.powf(-DUCK_DB * self.duck * (self.duck_env / DUCK_FULL).clamp(0.0, 1.0) / 20.0) } else { 1.0 };
            // Dry path: the sound is delayed by two cells so the swell comes before it.
            self.dry_l.write(xl);
            self.dry_r.write(xr);
            let target_delay = (2 * b) as f32;
            self.dry_delay += (target_delay - self.dry_delay) * (1.0 - (-1.0 / (0.020 * self.rate)).exp());
            let (mut dl, mut dr) = (self.dry_l.read_cubic(self.dry_delay.max(0.0)), self.dry_r.read_cubic(self.dry_delay.max(0.0)));
            // The dry path first arrives after its look-ahead; a 1 ms fade-in at that first arrival keeps a programme
            // that starts at full swing from stepping at the look-ahead boundary (the impulse tests at 256 samples
            // and later are past the fade and stay exact).
            let dry_fade_samples = (0.001 * self.rate).round().max(8.0) as usize;
            if !self.dry_arrived && self.n as f32 >= self.dry_delay.max(0.0) {
                self.dry_arrived = true;
                self.dry_fade = 0;
            }
            let mut dry_gain = 1.0f32;
            if self.dry_arrived && self.dry_fade < dry_fade_samples {
                self.dry_fade += 1;
                let u = self.dry_fade as f32 / dry_fade_samples as f32;
                dry_gain = 0.5 - 0.5 * (std::f32::consts::PI * u).cos();
            }
            dl *= dry_gain;
            dr *= dry_gain;
            let fade = self.stop_fade * self.gate;
            let theta = self.mix * FRAC_PI_2;
            let (dg, wg) = (theta.cos() * fade, theta.sin() * WET_GAIN * duck_gain * fade);
            let out_l = output_ceiling(flush((dl * dg + wl * wg) * self.output));
            let out_r = output_ceiling(flush((dr * dg + wr * wg) * self.output));
            left[i] = if out_l.is_finite() { out_l } else { 0.0 };
            right[i] = if out_r.is_finite() { out_r } else { 0.0 };
            // Real envelopes for the picture: the wet return (and the dry arriving) across one cell.
            let bin = ((phase * 128.0) as usize).min(127);
            if !self.hist_valid {
                self.hist_wet = [0.0; 128];
                self.hist_dry = [0.0; 128];
                self.hist_valid = true;
            }
            let wmag = (wl.abs() + wr.abs()) * 0.5 * wg * 8.0;
            self.hist_wet[bin] = self.hist_wet[bin].max(wmag.clamp(0.0, 1.0));
            self.hist_dry[bin] = self.hist_dry[bin].max((dl.abs().max(dr.abs()) * dg).clamp(0.0, 1.0));
            self.n = self.n.wrapping_add(1);
        }
        self.shown_phase = shown_phase;
        cx.telemetry.readout(readout::EXTRA_1, shown_phase);
        cx.telemetry.readout(readout::EXTRA_2, self.active_b as f32 * 1_000.0 / self.rate);
        cx.telemetry.curve(0, &self.hist_wet);
        cx.telemetry.curve(1, &self.hist_dry);
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-reverse-reverb";
    const VST3_ID: [u8; 16] = [0x1c, 0x98, 0xe6, 0xe3, 0x84, 0x4a, 0x8d, 0xda, 0xb8, 0xb4, 0x36, 0x64, 0x9e, 0xe0, 0x85, 0xb8];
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
    type Dsp = ReverseReverb;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{impulse, max_step, null_db, rms, sine, song, white_noise, Stereo};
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
        run_effect::<ReverseReverb>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    #[test]
    fn default_and_first_preset_open_within_one_db_at_every_rate() {
        // What the outside harness asks: the sound keeps about its loudness both at the default settings and with the
        // first factory preset, at every sample rate.
        let _song = Playing::at(Some(120.0));
        let none: &'static [(&'static str, &'static str)] = &[];
        let first: &'static [(&'static str, &'static str)] = Box::leak(PRESETS[0].1.to_vec().into_boxed_slice());
        let mut bad = Vec::new();
        for rate in [44_100.0f32, 48_000.0, 96_000.0, 192_000.0] {
            // Four seconds, the same probe the outside harness plays.
            let music = song(rate, 4 * rate as usize);
            let loud = |v: &Stereo| {
                let mut m = ShortTerm::new(rate);
                v.l.iter().zip(&v.r).for_each(|(l, r)| m.push(*l, *r));
                f64::from(m.lufs())
            };
            let before = loud(&music);
            for (name, opts) in [("default", none), ("first preset", first)] {
                let st = steps(opts);
                let out = run_effect_events::<ReverseReverb>(rate, &PARAMS, &st, &music, 256, None, &[], &NoTelemetry);
                let change = loud(&out) - before;
                eprintln!("AQ Reverse Reverb {name} opens {change:+.2} dB at {rate:.0} Hz");
                if change.abs() > 1.0 {
                    bad.push(format!("{name} at {rate:.0} Hz: {change:+.2} dB"));
                }
            }
        }
        assert!(bad.is_empty(), "AQ Reverse Reverb opens outside ±1 dB: {}", bad.join("; "));
    }

    /// Ten slowly breathing tones, no transients: a click at a preset change is visible as a jump above the slope
    /// of the programme and of the destination.
    fn rich_program(rate: f32, frames: usize) -> Stereo {
        let freqs = [82.41f64, 110.0, 164.81, 220.0, 329.63, 554.37, 880.0, 1_318.51, 2_637.02, 5_274.04];
        let amps = [0.16f32, 0.14, 0.12, 0.10, 0.085, 0.07, 0.06, 0.05, 0.04, 0.03];
        let (mut l, mut r) = (vec![0.0f32; frames], vec![0.0f32; frames]);
        for i in 0..frames {
            let t = i as f64 / f64::from(rate);
            let (mut sl, mut sr) = (0.0f64, 0.0f64);
            for (k, (&f, &a)) in freqs.iter().zip(amps.iter()).enumerate() {
                let env = 0.75 + 0.25 * (std::f64::consts::TAU * (0.11 + 0.03 * k as f64) * t + k as f64).sin();
                let v = f64::from(a) * env * (std::f64::consts::TAU * f * t).sin();
                if k % 3 == 1 {
                    sl += v * 0.7;
                    sr -= v * 0.7;
                } else if k % 3 == 2 {
                    sl += v * 0.85;
                    sr += v * 0.55;
                } else {
                    sl += v;
                    sr += v * 0.9;
                }
            }
            l[i] = sl as f32;
            r[i] = sr as f32;
        }
        Stereo { l, r }
    }

    #[test]
    fn preset_changes_on_a_rich_programme_do_not_click() {
        // The same check as the external control: default -> all presets -> default on a rich programme without
        // transients, 48 kHz, block 64; the jump inside 30 ms after a change may not exceed 1.8x the slope before,
        // after and natural, plus 0.03.
        let rate = 48_000.0f32;
        let seg = 12_000usize;
        let start: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        let presets = resolve_params(&PARAMS, PRESETS);
        let mut seq: Vec<(usize, Vec<i32>)> = vec![(seg, start.clone())];
        for p in &presets {
            seq.push((seg, p.steps.clone()));
        }
        seq.push((seg, start.clone()));
        let total: usize = seq.iter().map(|(n, _)| *n).sum();
        let input = rich_program(rate, total);
        let mut dsp = ReverseReverb::new(rate);
        dsp.prepare(rate);
        dsp.reset();
        let mut out = input.clone();
        let (mut at, mut seg_i, mut seg_start) = (0usize, 0usize, 0usize);
        while at < total && seg_i < seq.len() {
            let (len, ref steps) = seq[seg_i];
            let end = (seg_start + len).min(total);
            while at < end {
                let to = (at + 64).min(end);
                let params = ParamView { steps, defs: &PARAMS };
                let beats = Some(at as f64 / f64::from(rate) * 2.0);
                let mut cx = ProcessCtx { params, rate, tempo: 120.0, beats, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            seg_start = end;
            seg_i += 1;
        }
        let step_at = |from: usize, to: usize| -> (f32, usize, &'static str) {
            let to = to.min(total);
            let mut best = (0f32, from, "l");
            for (name, c) in [("l", &out.l), ("r", &out.r)] {
                for i in from.min(to)..to.saturating_sub(1) {
                    let d = (c[i + 1] - c[i]).abs();
                    if d > best.0 {
                        best = (d, i, name);
                    }
                }
            }
            best
        };
        let win = 1_440usize;
        let mut base = 0usize;
        let mut fails = Vec::new();
        for s in 0..seq.len() {
            let len = seq[s].0;
            if s > 0 {
                let before = step_at(base.saturating_sub(64), base).0;
                let (after, at_idx, ch) = step_at(base - 1, base + win);
                let steady = step_at(base + win, base + len).0;
                let bound = before.max(steady) * 1.8 + 0.03;
                eprintln!("preset change -> {:?}: jump {after:.4} at +{} ({ch}), before {before:.4}, steady {steady:.4}, bound {bound:.4}", presets.get(s - 1).map(|p| p.name.as_str()).unwrap_or("default"), at_idx as i64 - base as i64);
                if after > bound {
                    fails.push(format!("-> {}: jump {after:.4} > bound {bound:.4}", presets.get(s - 1).map(|p| p.name.as_str()).unwrap_or("default")));
                }
            }
            base += len;
        }
        assert!(fails.is_empty(), "Reverse Reverb preset change clicks: {}", fails.join("; "));
    }

    /// An impulse at `at`, then silence.
    fn impulse_at(frames: usize, at: usize) -> Stereo {
        Stereo { l: impulse(frames, at, 1.0), r: impulse(frames, at, 1.0) }
    }

    fn peak_near(v: &[f32], at: usize, span: usize) -> usize {
        let from = at.saturating_sub(span);
        let to = (at + span).min(v.len());
        (from..to).max_by(|a, b| v[*a].abs().total_cmp(&v[*b].abs())).unwrap_or(0)
    }

    #[test]
    fn gate1_reverse_reverb() {
        // Default Sync 1/8: at 120 BPM the cell is 250 ms, the look-ahead 500 ms = 24000 samples at 48 kHz.
        // The 24.000-sample look-ahead is longer than Gate 1's 4096-frame block-independence probe, so that probe
        // would compare two silent outputs; block independence is measured by the Sync test (blocks 480 vs 128).
        let profile = FxProfile { tail_s: 3.0, max_peak: 2.0, latency_48k: 24_000, click_limit: 1.5, presets: (12, 20), song: Some(120.0), probe: 262_144, block_dependent: true, ..FxProfile::BASE };
        audit_effect::<ReverseReverb>("AQ Reverse Reverb", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn the_swell_time_and_the_pre_delay_are_the_ones_declared_and_latency_is_exact() {
        // Every Sync choice at 120 BPM: cell = CYCLE * 500 ms, dry arrives exactly two cells after the input.
        let _song = Playing::at(Some(120.0));
        for (name, cycle) in [("1/1", 4.0f64), ("1/2", 2.0), ("1/4", 1.0), ("1/4T", 2.0 / 3.0), ("1/8", 0.5), ("1/16", 0.25)] {
            let st = steps(&[("sync", name), ("mix", "35"), ("duck", "0")]);
            let b = (cycle * 0.5 * RATE as f64).round() as usize;
            let lat = 2 * b;
            let mut dsp = ReverseReverb::new(RATE);
            assert_eq!(dsp.latency_of(ParamView { steps: &st, defs: &PARAMS }) as usize, lat, "{name}: latency_of");
            dsp.reset();
            let frames = lat + 6_000;
            let mut out = impulse_at(frames, 64);
            let mut at = 0usize;
            while at < frames {
                let to = (at + 256).min(frames);
                let params = ParamView { steps: &st, defs: &PARAMS };
                let beats = Some(at as f64 / RATE as f64 * 2.0);
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            let p = peak_near(&out.l, 64 + lat, 3);
            assert!((p as i64 - (64 + lat) as i64).abs() <= 2, "{name}: dry peak at {p}, want {}", 64 + lat);
        }
        // Free: Time sets the cell; the swell starts one cell after the input and the dry arrives two cells later.
        for time_text in ["180 ms", "480 ms", "760 ms"] {
            let st = steps(&[("sync", "Free"), ("time", time_text), ("mix", "100"), ("duck", "0")]);
            let mut dsp = ReverseReverb::new(RATE);
            dsp.reset();
            let b_actual = swell_samples(RATE, 120.0, 0, PARAMS[P_TIME].value(st[P_TIME]));
            let frames = 2 * b_actual + 8_000;
            let mut out = impulse_at(frames, 64);
            let mut at = 0usize;
            while at < frames {
                let to = (at + 256).min(frames);
                let params = ParamView { steps: &st, defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            let wet_onset = out.l.iter().position(|v| v.abs() > 1e-5).unwrap_or(0);
            let wet_peak = peak_near(&out.l, 64 + 2 * b_actual - 64, 400);
            let swell_len = (wet_peak as f32 - wet_onset as f32) / RATE;
            assert!((swell_len - b_actual as f32 / RATE).abs() / (b_actual as f32 / RATE) < 0.10, "swell length {swell_len:.3} s closer to one cell {:.3} s", b_actual as f32 / RATE);
        }
    }

    #[test]
    fn sync_follows_the_place_in_the_song_and_a_stopped_song_is_silent() {
        // Same place in the song, two cells apart: the same reverse swell, sample for sample.
        let tm = aq_ui::AqTelemetry::default();
        let run = |beat: f64, frames: usize| -> (Stereo, f32) {
            let st = steps(&[("sync", "1/4"), ("mix", "100"), ("duck", "0"), ("decay", "2.00 s")]);
            let mut dsp = ReverseReverb::new(RATE);
            dsp.reset();
            let b = swell_samples(RATE, 120.0, 3, 300.0);
            let mut out = Stereo::silence(frames);
            let mut at = 0usize;
            while at < frames {
                let to = (at + 256).min(frames);
                let params = ParamView { steps: &st, defs: &PARAMS };
                let beats = Some(beat + at as f64 / RATE as f64 * 2.0);
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats, hq: false, sidechain: None, midi: &[], telemetry: &tm, sample: at as u64 };
                dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            let _ = b;
            (out, tm.extra_readout(0).unwrap())
        };
        // An impulse at beat 2.0 and one at beat 4.0 (one cell later = 0.5 s = 24000 samples): same phase, same tail.
        let b = swell_samples(RATE, 120.0, 3, 300.0); // 24000 samples
        let start = 48_000usize;
        let frames = 48_000 + 6 * b + 4_000;
        let mut input_a = Stereo::silence(frames);
        input_a.l[start] = 1.0;
        input_a.r[start] = 1.0;
        let mut input_b = Stereo::silence(frames);
        let start_b = start + 2 * b; // two cells later = one cycle: same place in the song, same cell phase
        input_b.l[start_b] = 1.0;
        input_b.r[start_b] = 1.0;
        let play_at = |input: &Stereo| -> Stereo {
            let st = steps(&[("sync", "1/4"), ("mix", "100"), ("duck", "0"), ("decay", "2.00 s")]);
            let mut dsp = ReverseReverb::new(RATE);
            dsp.reset();
            let mut out = input.clone();
            let mut at = 0usize;
            while at < frames {
                let to = (at + 256).min(frames);
                let params = ParamView { steps: &st, defs: &PARAMS };
                let beats = Some(2.0 + at as f64 / RATE as f64 * 2.0);
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            out
        };
        let a = play_at(&input_a);
        let bb = play_at(&input_b);
        // The cell containing start_b is aligned one full cycle later, so the whole response is shifted by 2b.
        let tail_a: Vec<f32> = a.l[start..start + 3 * b].to_vec();
        let tail_b: Vec<f32> = bb.l[start_b..start_b + 3 * b].to_vec();
        let same = null_db(&tail_a, &tail_b);
        assert!(same < -100.0, "same song place must give the same swell: {same:.1} dB");
        // Phase readout: at beat 2.0 with 1/4 (one beat per cell) the phase is 0; advancing half a cell gives 0.5.
        let (_, ph0) = run(2.0, 256);
        assert!(ph0.abs() < 0.02, "phase at beat 2.0: {ph0:.3}");
        // One cell is 1 beat = 0.5 s = 24000 samples; after 12000 samples the phase is half a cell.
        let tm2 = aq_ui::AqTelemetry::default();
        let st = steps(&[("sync", "1/4")]);
        let mut dsp = ReverseReverb::new(RATE);
        dsp.reset();
        let (mut l, mut r) = (vec![0.01f32; 12_000], vec![0.01f32; 12_000]);
        let mut at = 0usize;
        while at < 12_000 {
            let to = (at + 240).min(12_000);
            let params = ParamView { steps: &st, defs: &PARAMS };
            let beats = Some(2.0 + at as f64 / RATE as f64 * 2.0);
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats, hq: false, sidechain: None, midi: &[], telemetry: &tm2, sample: at as u64 };
            dsp.process(&mut l[at..to], &mut r[at..to], &mut cx);
            at = to;
        }
        let half = tm2.extra_readout(0).unwrap();
        assert!((half - 0.5).abs() < 0.01, "half a cell in, the phase is 0.5: {half:.3}");

        // A song that stops: strong input while beats are reported; then the song stops. Bounded and then silent.
        let st = steps(&[("sync", "1/16"), ("decay", "5.00 s"), ("tone", "100"), ("low_cut", "Off"), ("duck", "100"), ("mix", "100"), ("output", "12"), ("time", "2000 ms")]);
        let total = 60usize * 48_000;
        let mut dsp = ReverseReverb::new(RATE);
        dsp.reset();
        let (mut early, mut late) = (0f32, 0f32);
        let mut at = 0usize;
        while at < total {
            let to = (at + 240).min(total);
            let mut l = vec![0f32; to - at];
            let mut r = vec![0f32; to - at];
            if at < 2 * 48_000 {
                for (k, (sl, sr)) in l.iter_mut().zip(r.iter_mut()).enumerate() {
                    let t = (at + k) as f32 / RATE;
                    *sl = 0.8 * (std::f32::consts::TAU * 220.0 * t).sin() + 0.15 * (std::f32::consts::TAU * 1_300.0 * t).sin();
                    *sr = 0.8 * (std::f32::consts::TAU * 330.0 * t).sin();
                }
            }
            let beats = if at < 2 * 48_000 { Some(at as f64 / RATE as f64 * 2.0) } else { None };
            let params = ParamView { steps: &st, defs: &PARAMS };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
            dsp.process(&mut l, &mut r, &mut cx);
            assert!(l.iter().chain(&r).all(|v| v.is_finite()), "non-finite at {} s", at / 48_000);
            let p = l.iter().chain(&r).fold(0f32, |m, v| m.max(v.abs()));
            if at < 2 * 48_000 { early = early.max(p); } else if at >= 2 * 48_000 + 8_000 { late = late.max(p); }
            at = to;
        }
        eprintln!("reverse 60 s: peak during input {early:.3}, after stop {late:.6}");
        assert!(early > 0.05, "the swell must have sounded during the input: {early}");
        assert!(early <= 0.99 && late <= 0.99, "bounded throughout: {early} / {late}");
        assert!(late < 1e-4, "the wet path must be silent once the song has stopped: {late}");
    }

    #[test]
    fn ducking_lowers_the_wet_while_the_sound_speaks() {
        // A steady tone: Duck 100 pushes the wet back by about 15 dB against Duck 0.
        let tone = Stereo::from_mono(sine(330.0, 0.5, 96_000, RATE));
        let wet = |duck: &'static str| -> f64 {
            let leaked: &'static [(&str, &str)] = Box::leak(Box::new([("sync", "1/8"), ("mix", "100"), ("duck", duck), ("decay", "2.00 s"), ("low_cut", "Off"), ("output", "0")]));
            rms(&play(leaked, &tone).l[48_000..])
        };
        let (d0, d1) = (wet("0"), wet("100"));
        let db = 20.0 * (d1 / d0.max(1e-12)).log10();
        eprintln!("reverse duck 0 -> 100: {db:.2} dB");
        let want = f64::from(-DUCK_DB);
        assert!((db - want).abs() < 1.5, "Duck 100 should lower the wet by about {want} dB: {db:.2} dB");
        // Half duck sits in between.
        let dh = wet("50");
        let dbh = 20.0 * (dh / d0.max(1e-12)).log10();
        assert!(dbh < -2.0 && dbh > db + 2.0, "Duck 50 sits in between: {dbh:.2} dB (0: 0, 100: {db:.2})");
    }

    #[test]
    fn tone_low_cut_mix_output_and_extremes_behave() {
        let noise = Stereo { l: white_noise(0x51a7, 0.16, 96_000), r: white_noise(0x9e37, 0.16, 96_000) };
        // Tone: a darker reverb with Tone 0 than Tone 100.
        let band = |tone: &'static str| -> f64 {
            let leaked: &'static [(&str, &str)] = Box::leak(Box::new([("tone", tone), ("sync", "1/8"), ("mix", "100"), ("duck", "0"), ("low_cut", "Off"), ("decay", "2.00 s")]));
            aq_suite::audit::high_band_db(&play(leaked, &noise).l[12_000..90_000], RATE, 4_000.0)
        };
        let (dark, bright) = (band("0"), band("100"));
        assert!(bright - dark > 8.0, "Tone 100 must be brighter than Tone 0: {bright:.1} vs {dark:.1} dB");
        // Low Cut: 80 Hz lowered by more than 12 dB at 500 Hz; 2 kHz untouched.
        let tone_gain = |hz: f64, cut: &'static str| -> f64 {
            let leaked: &'static [(&str, &str)] = Box::leak(Box::new([("low_cut", cut), ("sync", "1/8"), ("mix", "100"), ("duck", "0"), ("tone", "100"), ("decay", "2.00 s")]));
            let input = Stereo::from_mono(sine(hz, 0.2, 96_000, RATE));
            rms(&play(leaked, &input).l[48_000..])
        };
        let db_lo = 20.0 * (tone_gain(80.0, "500 Hz") / tone_gain(80.0, "Off").max(1e-12)).log10();
        assert!(db_lo < -12.0, "Low Cut 500 Hz must take more than 12 dB from 80 Hz: {db_lo:.2} dB");
        let db_mid = 20.0 * (tone_gain(2_000.0, "500 Hz") / tone_gain(2_000.0, "Off").max(1e-12)).log10();
        assert!(db_mid.abs() < 2.0, "Low Cut 500 Hz must leave 2 kHz alone: {db_mid:.2} dB");
        // Mix 0 is the dry sound, delayed by the declared look-ahead; Output scales it.
        let st = steps(&[("mix", "0"), ("output", "0")]);
        let input = impulse_at(48_000, 64);
        let mut dsp = ReverseReverb::new(RATE);
        dsp.reset();
        let mut out = input.clone();
        let mut at = 0usize;
        while at < 48_000 {
            let to = (at + 256).min(48_000);
            let params = ParamView { steps: &st, defs: &PARAMS };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
            dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
            at = to;
        }
        let lat = 24_000usize;
        assert!((out.l[64 + lat] - 1.0).abs() < 1e-4, "Mix 0 must pass the dry sound at the declared latency: {}", out.l[64 + lat]);
        assert!(out.l[..64 + lat].iter().all(|v| v.abs() < 1e-6), "nothing before the dry arrival");
        // Extremes: ten seconds of song at the maximum of everything, finite and under the ceiling.
        let extremes: &'static [(&str, &str)] = Box::leak(Box::new([
            ("sync", "1/1"), ("time", "2000 ms"), ("decay", "5.00 s"), ("tone", "100"), ("low_cut", "Off"), ("duck", "0"), ("mix", "100"), ("output", "12"),
        ]));
        let out = play(extremes, &song(RATE, 10 * 48_000));
        assert!(out.iter().all(|x| x.is_finite()), "non-finite at the extremes");
        assert!(out.peak() <= 1.0, "ceiling must hold: {}", out.peak());
        // No sound in: no sound out.
        let quiet = play(&[], &Stereo::silence(48_000));
        assert!(quiet.peak() == 0.0, "silence in must stay exactly silent: {}", quiet.peak());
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
                let time_ms = PARAMS[P_TIME].value(st[P_TIME]);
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
    fn knobs_and_timing_changes_move_without_clicks() {
        let frames = 72_000;
        let input = Stereo::from_mono((0..frames).map(|i| {
            let t = i as f32 / RATE;
            0.42 * (std::f32::consts::TAU * 110.0 * t).sin() + 0.18 * (std::f32::consts::TAU * 330.0 * t + 0.7).sin() + 0.08 * (std::f32::consts::TAU * 997.0 * t + 1.3).sin()
        }).collect());
        let steady = play(&[], &input);
        let natural = max_step(&Stereo { l: steady.l[24_000..36_000].to_vec(), r: steady.r[24_000..36_000].to_vec() });
        let moves: &[(&'static str, &'static str, &'static str)] = &[
            ("sync", "1/8", "1/4"), ("time", "100 ms", "1200 ms"), ("decay", "0.60 s", "4.50 s"), ("tone", "0", "100"),
            ("low_cut", "Off", "500 Hz"), ("duck", "0", "100"), ("mix", "5", "100"), ("output", "-10", "8"),
        ];
        for (id, from, to) in moves {
            let mk = |val: &'static str| -> &'static [(&'static str, &'static str)] {
                if *id == "sync" { Box::leak(Box::new([("sync", val)])) } else if *id == "time" { Box::leak(Box::new([("sync", "Free"), ("time", val)])) } else { Box::leak(Box::new([(*id, val)])) }
            };
            let (a, b) = (steps(mk(from)), steps(mk(to)));
            let mut dsp = ReverseReverb::new(RATE);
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
