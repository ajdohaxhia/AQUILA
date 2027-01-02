// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Crystal Echo: a granular reverse echo. The input is cut into short slices which are played backwards,
//! transposed by resampling them, centred on the chosen echo time, and recycled through a translucent feedback
//! path. With Sync the echo time is a division of the bar and the splice boundaries follow the place in the song:
//! the same beat of the bar always cuts the same way, and while the song advances the slices move with it.
//!
//! The reverse-slice idea is the classic backwards tape echo, described (with its grain-window crossfade) in
//! U. Zölzer (ed.), "DAFX: Digital Audio Effects", Wiley, 2nd edition, 2011, chapter 5 (time-segment processing and
//! granular delay), and the fractional reads come from the windowed-sinc tape in `aq_suite::tape` (Smith and
//! Gossett, "A flexible sampling-rate conversion method", ICASSP 1984). The response of a reverse slice is centred
//! on the echo time: the newest sample of the input that the slice holds leaves at the echo time, the rest follows
//! backwards over the slice length.
//!
//! The picture is the echoes as they sound: each grows, because it is played backwards, and breaks off; every one is as many
//! semitones higher or lower as Pitch says, and smaller by Recycle. The handles are how long a piece is, the pitch on the
//! second of them, and Time where it isn't the song's.

use std::f64::consts::TAU;
use std::sync::atomic::Ordering;

use aq_dsp::filter::{Svf, SvfParams};
use aq_dsp::math::{flush, soft_limit};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx, readout};
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::machine;
use aq_suite::presets::PresetTable;
use aq_suite::tape::Tape;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::control::{decibels, names, percent, time};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Rect};

const P_SYNC: usize = 1;
const P_TIME: usize = 2;
const P_SPLICE: usize = 3;
const P_PITCH: usize = 4;
const P_RECYCLE: usize = 5;
const P_TONE: usize = 6;
const P_WIDTH: usize = 7;
const P_MIX: usize = 8;
const P_OUT: usize = 9;

const SYNC_NAMES: [&str; 7] = ["Free", "1/1", "1/2", "1/4", "1/4T", "1/8", "1/16"];
/// Beats in an echo for each Sync choice; 0 runs at Time.
const CYCLE: [f64; 7] = [0.0, 4.0, 2.0, 1.0, 2.0 / 3.0, 0.5, 0.25];

pub const PARAMS: [Param; 10] = [
    power("bypass"),
    names("sync", "Sync", &SYNC_NAMES, 0),
    time("time", "Time", 40.0, 2_000.0, 319), // 320 ms
    Param { id: "splice", name: "Splice", scale: aq_ui::Scale::Even { min: 40.0, max: 400.0, steps: 360, digits: 0, unit: " ms", low: "" }, start: 140 }, // 180 ms
    Param { id: "pitch", name: "Pitch", scale: aq_ui::Scale::Even { min: -12.0, max: 12.0, steps: 24, digits: 0, unit: " st", low: "" }, start: 12 },
    percent("recycle", "Recycle", 0, 90, 35),
    percent("tone", "Tone", 0, 100, 55),
    percent("width", "Width", 0, 100, 60),
    percent("mix", "Mix", 0, 100, 30),
    // +3 dB at the start: with the default 30 % wet blend the dry path sits at 0.7 (-3 dB), so the default state opens level with the sound going in (within 1 dB). Every preset sets its own Output.
    decibels("output", "Output", -12, 12, 3),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("SLICES")
    .with_columns(5)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Crystal Echo",
    short: "Crystal Echo",
    about: "Granular reverse echo with pitch transposition, splice window, recycle and glassy feedback",
    category: "Delay",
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
    ("Glass Repeat", &[("sync", "1/4"), ("splice", "170 ms"), ("tone", "60"), ("width", "55"), ("mix", "40"), ("output", "3.5")]),
    ("Shimmer Up", &[("sync", "1/4T"), ("splice", "140 ms"), ("pitch", "12"), ("recycle", "45"), ("tone", "75"), ("width", "70"), ("mix", "50"), ("output", "2")]),
    ("Octave Halo", &[("sync", "1/2"), ("splice", "300 ms"), ("pitch", "12"), ("recycle", "55"), ("tone", "65"), ("width", "80"), ("mix", "50"), ("output", "4")]),
    ("Down Glass", &[("sync", "1/4"), ("splice", "220 ms"), ("pitch", "-12"), ("recycle", "40"), ("tone", "50"), ("width", "60"), ("mix", "55"), ("output", "5")]),
    ("Reverse Wash", &[("sync", "1/2"), ("splice", "380 ms"), ("recycle", "60"), ("tone", "45"), ("width", "90"), ("mix", "55"), ("output", "4.5")]),
    ("Fifth Prism", &[("sync", "1/8"), ("splice", "120 ms"), ("pitch", "7"), ("recycle", "38"), ("tone", "70"), ("width", "60"), ("mix", "45"), ("output", "2.5")]),
    ("Low Crystal", &[("sync", "1/4"), ("splice", "200 ms"), ("pitch", "-7"), ("recycle", "42"), ("tone", "40"), ("width", "45"), ("mix", "50"), ("output", "5")]),
    ("Triplet Glass", &[("sync", "1/4T"), ("splice", "160 ms"), ("recycle", "50"), ("tone", "70"), ("width", "65"), ("mix", "45"), ("output", "2.5")]),
    ("Sixteenth Glint", &[("sync", "1/16"), ("splice", "90 ms"), ("pitch", "12"), ("recycle", "35"), ("tone", "80"), ("width", "50"), ("mix", "40"), ("output", "2.5")]),
    ("Wide Prism", &[("sync", "1/4"), ("splice", "180 ms"), ("recycle", "35"), ("tone", "55"), ("width", "100"), ("mix", "45"), ("output", "2.5")]),
    ("Dark Crystal", &[("sync", "1/4"), ("splice", "220 ms"), ("recycle", "45"), ("tone", "15"), ("width", "40"), ("mix", "45"), ("output", "2")]),
    ("Long Recycle", &[("sync", "1/2"), ("splice", "250 ms"), ("pitch", "5"), ("recycle", "88"), ("tone", "50"), ("width", "60"), ("mix", "60"), ("output", "5")]),
    ("Free Glint", &[("time", "640 ms"), ("splice", "180 ms"), ("pitch", "12"), ("recycle", "42"), ("tone", "70"), ("width", "60"), ("mix", "45"), ("output", "2.5")]),
    ("Free Wash", &[("time", "410 ms"), ("splice", "320 ms"), ("pitch", "-5"), ("recycle", "55"), ("tone", "45"), ("width", "85"), ("mix", "50"), ("output", "2")]),
    ("Dub Crystal", &[("sync", "1/8"), ("splice", "140 ms"), ("recycle", "80"), ("tone", "35"), ("width", "50"), ("mix", "65"), ("output", "5.5")]),
    ("Glass Choir", &[("sync", "1/1"), ("splice", "340 ms"), ("pitch", "7"), ("recycle", "52"), ("tone", "65"), ("width", "80"), ("mix", "50"), ("output", "4")]),
];

// ------------------------------------------------------------------------------------------------------- the window

/// How many echoes are seen.
const ECHOES: f32 = 4.6;
/// How many pixels a semitone is.
const STEP: f32 = 2.3;

fn line(r: Rect, v: Value) -> picture::Line { picture::Line::beats(Rect::new(r.x + 4.0, r.y + 4.0, r.w - 8.0, r.h - 9.0), ECHOES, CYCLE[(v("sync").round() as usize).min(6)], v("now")) }

fn grips_at(r: Rect, v: Value) -> Vec<Grip> {
    let (l, t) = (line(r, v), v("now"));
    let (foot, tip) = (l.r.cy() + 20.0, l.r.cy() - 26.0);
    let mut all = vec![
        Grip::across(Way::new("splice", (l.x(t + 40.0), 40.0), (l.x(t + 400.0), 400.0)), tip, v),
        Grip::up(Way::new("pitch", (foot + 12.0 * STEP, -12.0), (foot - 12.0 * STEP, 12.0)), l.x(2.0 * t).min(l.r.right() - 12.0), v).second(),
    ];
    if v("sync") < 0.5 { all.push(Grip::across(Way::ratio("time", (l.x(40.0), 40.0), (l.x(1_900.0), 1_900.0)), foot, v)); }
    all
}

fn grips(r: Rect, v: Value) -> Vec<Grip> { grips_at(r, &|id| if id == "now" { let c = CYCLE[(v("sync").round() as usize).min(6)] as f32; if c > 0.0 { 500.0 * c } else { v("time") } } else { v(id) }) }

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

fn draw(p: &mut AqPaint) {
    let r = p.plot;
    let time = picture::now(p, 1, if p.value("sync") > 0.5 { 500.0 * CYCLE[(p.value("sync").round() as usize).min(6)] as f32 } else { p.value("time") });
    let value = |id: &str| if id == "now" { time } else { p.value(id) };
    let (all, l) = (grips_at(r, &value), line(r, &value));
    let (splice, pitch, recycle, synced) = (p.value("splice"), p.value("pitch"), p.value("recycle") / 100.0, p.value("sync") > 0.5);
    let loud = ((picture::levels(p).1 + 42.0) / 36.0).clamp(0.25, 1.0);
    let (accent, second) = (p.ink(p.accent), p.ink(p.secondary));
    l.paper(p.c, synced);
    p.c.push_clip(l.r);
    p.c.fill_rrect(Rect::new(l.r.x + 4.0, l.r.y + 22.0, 4.0, l.r.h - 44.0), 2.0, picture::clear(0xffffff, 0.6));
    let mut much = 1.0f32;
    let count = ((l.whole / time) as usize).clamp(1, 24);
    for n in 1..=count {
        let (x, w) = (l.x(time * n as f32), (l.r.w * splice / l.whole).max(6.0));
        let foot = (l.r.cy() + 20.0 - pitch * STEP * (n - 1) as f32).clamp(l.r.y + 30.0, l.r.bottom() - 6.0);
        let ink = if n % 2 == 1 { accent } else { second };
        // A crystal for every repeat, each smaller than the one before; what it stands on is as long as the slice.
        let (left, right, top, low) = machine::CRYSTAL[(n - 1).min(machine::CRYSTAL.len() - 1)];
        let high = (72.0 * much.sqrt().max(0.16)).min(foot - l.r.y - 6.0);
        let wide = high * (right - left) / (low - top) * machine::CRYSTALS.shape();
        picture::glow(p.c, x + 0.5 * wide, foot - 0.45 * high, 0.8 * high + 8.0, ink.with_alpha((120.0 * much.sqrt() * loud) as u8));
        machine::CRYSTALS.part(p.c, Rect::new(x, foot - high, wide, high), Rect::new(left, top, right - left, low - top), if p.bypassed { 0.35 } else { 0.55 + 0.75 * loud * much.sqrt() });
        p.c.fill_rrect(Rect::new(x, foot + 2.0, w, 3.0), 1.5, ink.with_alpha((110.0 + 145.0 * much) as u8));
        much *= recycle;
        if much < 0.03 { break; }
    }
    p.c.pop_clip();
    picture::hold(p, &all);
    picture::asleep(p);
}

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;
/// Where the tape keeps what was played.
const MEMORY_S: f32 = 14.0;
const HIST: usize = 128;

/// The slowest the read head may travel while the echo time or the splice changes: one extra sample per sample
/// is already an octave, and a quarter keeps the glide a bend rather than a click.
const MAX_DELAY_STEP: f64 = 0.18;
/// The same for the splice length: faster than this and the read head tears.
const MAX_SPLICE_STEP: f64 = 0.10;

pub struct CrystalEcho {
    rate: f32,
    tape: Tape,
    phase: f64,
    d_now: f64,
    w_now: f64,
    semi_now: f32,
    recycle: f32,
    tone: f32,
    width: f32,
    dry: f32,
    wet: f32,
    out_gain: f32,
    low: [Svf; 2],
    cut: SvfParams,
    cut_hz: f32,
    seen_song: bool,
    cleared: bool,
    gate: f32,
    fresh: bool,
    since: usize,
    hist_wet: [f32; HIST],
    hist_dry: [f32; HIST],
    hist_at: usize,
    hist_stride: usize,
    last_phase: f32,
    last_delay_ms: f32,
    // Pitch tracker of the incoming sound: when a steady note is recognised, the slice length is nudged (< 3 %) so
    // that the four reversed grains meet in phase and the transposed tone stays clean, instead of splitting into
    // granular sidebands. An impulse or noise leaves it at 0 and the splice is used exactly as set.
    zc_prev: f32,
    zc_last: f64,
    zc_iv: [f64; 4],
    zc_n: usize,
    zc_gap: f64,
    pitch_hz: f32,
}

impl CrystalEcho {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = |tau: f32| if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (tau * self.rate)).exp() };
        let part = |k: usize| p.f(k) / 100.0;
        self.recycle += (part(P_RECYCLE) - self.recycle) * glide(0.03);
        self.tone += (part(P_TONE) - self.tone) * glide(0.04);
        self.width += (part(P_WIDTH) - self.width) * glide(0.03);
        let m = part(P_MIX);
        self.dry += ((1.0 - m) - self.dry) * glide(0.02);
        self.wet += (m - self.wet) * glide(0.02);
        self.out_gain += (10f32.powf(p.f(P_OUT) / 20.0) - self.out_gain) * glide(0.02);
        let cut = 900.0 * (18_000.0f32 / 900.0).powf(self.tone.clamp(0.0, 1.0));
        if (cut / self.cut_hz - 1.0).abs() > 0.005 || self.fresh {
            self.cut_hz = cut;
            self.cut = SvfParams::new(self.rate, cut, std::f32::consts::FRAC_1_SQRT_2);
        }
        self.fresh = false;
    }
}

impl AqEffect for CrystalEcho {
    fn new(rate: f32) -> Self {
        CrystalEcho {
            rate,
            tape: Tape::new(rate, MEMORY_S),
            phase: 0.0,
            d_now: (-1.0),
            w_now: -1.0,
            semi_now: 0.0,
            recycle: 0.35,
            tone: 0.55,
            width: 0.6,
            dry: 0.7,
            wet: 0.3,
            out_gain: 1.0,
            low: [Svf::new(), Svf::new()],
            cut: SvfParams::new(rate, 6_000.0, std::f32::consts::FRAC_1_SQRT_2),
            cut_hz: 6_000.0,
            seen_song: false,
            cleared: false,
            gate: 1.0,
            fresh: true,
            since: 0,
            hist_wet: [0.0; HIST],
            hist_dry: [0.0; HIST],
            hist_at: 0,
            hist_stride: 8,
            last_phase: 0.0,
            last_delay_ms: 0.0,
            zc_prev: 0.0,
            zc_last: -1.0,
            zc_iv: [0.0; 4],
            zc_n: 0,
            zc_gap: 0.0,
            pitch_hz: 0.0,
        }
    }

    fn reset(&mut self) {
        self.tape.clear();
        self.phase = 0.0;
        self.d_now = -1.0;
        self.w_now = -1.0;
        self.semi_now = 0.0;
        self.recycle = 0.35;
        self.tone = 0.55;
        self.width = 0.6;
        self.dry = 0.7;
        self.wet = 0.3;
        self.out_gain = 1.0;
        self.low.iter_mut().for_each(Svf::reset);
        self.cut_hz = 6_000.0;
        self.seen_song = false;
        self.cleared = false;
        self.gate = 1.0;
        self.fresh = true;
        self.since = 0;
        self.hist_wet = [0.0; HIST];
        self.hist_dry = [0.0; HIST];
        self.hist_at = 0;
        self.last_phase = 0.0;
        self.last_delay_ms = 0.0;
        self.zc_prev = 0.0;
        self.zc_last = -1.0;
        self.zc_iv = [0.0; 4];
        self.zc_n = 0;
        self.zc_gap = 0.0;
        self.pitch_hz = 0.0;
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        let rate = f64::from(self.rate);
        let tempo = f64::from(cx.tempo.clamp(20.0, 999.0));
        let sync = p.i(P_SYNC).clamp(0, 6) as usize;
        let d_target = if sync > 0 { CYCLE[sync] * 60.0 / tempo * rate } else { f64::from(p.f(P_TIME)) * 0.001 * rate };
        let mut w_target = f64::from(p.f(P_SPLICE)) * 0.001 * rate;
        let semi_target = p.f(P_PITCH);
        if self.pitch_hz > 0.0 {
            let r = 2f64.powf(f64::from(semi_target) / 12.0);
            let cycles = (1.0 + r) * f64::from(self.pitch_hz) * w_target / (4.0 * rate);
            if cycles > 1.0 {
                let snap = cycles.round() * 4.0 * rate / ((1.0 + r) * f64::from(self.pitch_hz));
                if (snap / w_target - 1.0).abs() <= 0.03 {
                    w_target = snap;
                }
            }
        }
        let beats_start = cx.beats;
        let beat_step = tempo / 60.0 / rate;
        let on_song = beats_start.is_some();
        if on_song { self.seen_song = true; }
        let stopping = self.seen_song && !on_song;
        debug_assert!(d_target > 1.0 && w_target > 1.0);
        let first_block = self.since == 0;
        if self.d_now < 0.0 || (first_block && self.fresh) { self.d_now = d_target; }
        if self.w_now < 0.0 || (first_block && self.fresh) { self.w_now = w_target; }
        if first_block { self.semi_now = semi_target; }
        let mut snap = first_block && self.fresh;
        let _k_w = 1.0 - (-1.0 / (0.05 * rate)).exp();
        let k_p = (1.0 - (-1.0 / (0.02 * rate)).exp()) as f32;
        let k_gate_on = (1.0 - (-1.0 / (0.003 * rate)).exp()) as f32;
        let k_gate_off = (1.0 - (-1.0 / (0.020 * rate)).exp()) as f32;
        // The splice is locked to the song's clock with a short time constant, so changes glide instead of jumping.
        let k_lock = 1.0 - (-1.0 / (0.030 * rate)).exp();
        let reach = self.tape.reach();
        for i in 0..n {
            // Pitch tracker of the input (before it is overwritten): rising zero crossings, interpolated.
            let mono_in = 0.5 * (left[i] + right[i]);
            let gidx = self.since as f64;
            self.zc_gap += 1.0;
            if self.zc_prev <= 0.0 && mono_in > 0.0 {
                let cross = (gidx - 1.0) + f64::from(-self.zc_prev) / f64::from((mono_in - self.zc_prev).max(1e-12));
                self.zc_gap = 0.0;
                if self.zc_last >= 0.0 {
                    let iv = cross - self.zc_last;
                    if iv > 8.0 && iv < rate * 0.1 {
                        self.zc_iv.rotate_left(1);
                        self.zc_iv[3] = iv;
                        if self.zc_n < 4 { self.zc_n += 1; }
                        if self.zc_n == 4 {
                            let mean = self.zc_iv.iter().sum::<f64>() / 4.0;
                            let (mut lo, mut hi) = (f64::MAX, 0.0f64);
                            for v in self.zc_iv { if v < lo { lo = v; } if v > hi { hi = v; } }
                            if mean > 0.0 && hi - lo <= mean * 0.03 {
                                let f = rate / mean;
                                if (40.0..=2_000.0).contains(&f) { self.pitch_hz = f as f32; }
                            }
                        }
                    }
                }
                self.zc_last = cross;
            }
            if self.zc_gap > rate * 0.06 {
                self.pitch_hz = 0.0;
                self.zc_n = 0;
                self.zc_last = -1.0;
            }
            self.zc_prev = mono_in;
            if self.since % STRIDE == 0 { self.follow(&p); }
            self.since = self.since.wrapping_add(1);
            // Gate: the song stopping closes the slices and forgets them.
            let goal = if stopping { 0.0 } else { 1.0 };
            if goal > self.gate {
                self.gate += (goal - self.gate) * k_gate_on;
                if self.cleared && self.gate > 0.02 {
                    // Back in the song: the slices start again from where the song is.
                    self.phase = 0.0;
                    self.cleared = false;
                    snap = true;
                }
            } else {
                self.gate += (goal - self.gate) * k_gate_off;
                if self.gate < 0.002 && !self.cleared {
                    self.gate = 0.0;
                    self.tape.clear();
                    self.low.iter_mut().for_each(Svf::reset);
                    self.cleared = true;
                }
            }
            if self.gate <= 0.0 {
                left[i] = 0.0;
                right[i] = 0.0;
                if on_song {
                    let song_samples = (beats_start.unwrap_or(0.0) + i as f64 * beat_step) * 60.0 / tempo * rate;
                    self.phase = (song_samples / self.w_now.max(16.0)).rem_euclid(1.0);
                }
                continue;
            }
            // Smoothed settings, rate-limited so moving the echo time never tears a slice open.
            self.d_now += ((d_target - self.d_now) / (0.09 * rate)).clamp(-MAX_DELAY_STEP, MAX_DELAY_STEP);
            self.w_now += ((w_target - self.w_now) / (0.09 * rate)).clamp(-MAX_SPLICE_STEP, MAX_SPLICE_STEP);
            self.semi_now += (semi_target - self.semi_now) * k_p;
            let ratio = 2f64.powf(f64::from(self.semi_now) / 12.0);
            let d_eff = self.d_now.clamp(8.0, reach - 8.0);
            // A slice may not need samples that have not been played yet: keep its oldest read inside the tape.
            let w_eff = self.w_now.clamp(16.0, (2.0 * (d_eff - 1.0) / (ratio + 1.0)).max(16.0)).min(reach * 0.5);
            // Phase: the song's place with Sync, the clock free.
            if sync > 0 {
                if let Some(b0) = beats_start {
                    let song_samples = (b0 + i as f64 * beat_step) * 60.0 / tempo * rate;
                    let target = (song_samples / w_eff).rem_euclid(1.0);
                    if snap {
                        self.phase = target;
                    } else {
                        let next = (self.phase + 1.0 / w_eff).rem_euclid(1.0);
                        let err = ((target - next + 0.5).rem_euclid(1.0)) - 0.5;
                        self.phase = (next + err * k_lock).rem_euclid(1.0);
                    }
                } else {
                    self.phase = (self.phase + 1.0 / w_eff).rem_euclid(1.0);
                }
            } else {
                self.phase = (self.phase + 1.0 / w_eff).rem_euclid(1.0);
            }
            snap = false;
            let ph = self.phase;
            let ph_r = (ph + 1.0 / 6.0).rem_euclid(1.0);
            // Four overlapping Hann grains at a quarter of a slice: each one is a reversed slice centred on the
            // echo, and the four of them overlap-add to a smooth wave whose energy sits on the echo time for every
            // place of the splice grid. Width crossfades the right side between the centred read and one a sixth
            // of a slice later, so turning it never jumps.
            let mut wl = 0.0f32;
            let mut wr_c = 0.0f32;
            let mut wr_w = 0.0f32;
            for g in 0..4 {
                let a = (ph + g as f64 / 4.0).rem_euclid(1.0);
                let b = (ph_r + g as f64 / 4.0).rem_euclid(1.0);
                let back_l = d_eff + (ratio + 1.0) * w_eff * (a - 0.5);
                let back_r = d_eff + (ratio + 1.0) * w_eff * (b - 0.5);
                let (l1, r1) = self.tape.read(back_l.clamp(0.0, reach));
                let (_, r2) = self.tape.read(back_r.clamp(0.0, reach));
                let wa = (0.5 * (1.0 - (TAU * a).cos())) as f32;
                let wb = (0.5 * (1.0 - (TAU * b).cos())) as f32;
                wl += wa * l1;
                wr_c += wa * r1;
                wr_w += wb * r2;
            }
            // Four Hann windows a quarter apart add up to 2: take back the share of each grain.
            wl *= 0.5;
            wr_c *= 0.5;
            wr_w *= 0.5;
            let width = self.width.clamp(0.0, 1.0);
            let mut wr = wr_c * (1.0 - width) + wr_w * width;
            wl = flush(wl);
            wr = flush(wr);
            // Translucent feedback: the slice goes round the tape through a low-pass, capped and rounded.
            let (fl, fr) = (self.low[0].process_with(wl, &self.cut).low, self.low[1].process_with(wr, &self.cut).low);
            wl = fl;
            wr = fr;
            let fb = (self.recycle * 0.9).clamp(0.0, 0.81);
            let rec_l = soft_limit(fl * fb, 0.55, 0.9);
            let rec_r = soft_limit(fr * fb, 0.55, 0.9);
            self.tape.push(flush(left[i] + rec_l), flush(right[i] + rec_r));
            let dry = self.dry;
            let wet = self.wet;
            let g = self.out_gain * self.gate;
            let yl = soft_limit((left[i] * dry + wl * wet) * g, 0.9, 0.999);
            let yr = soft_limit((right[i] * dry + wr * wet) * g, 0.9, 0.999);
            left[i] = flush(yl);
            right[i] = flush(yr);
            self.hist_dry[self.hist_at] = left[i];
            self.hist_wet[self.hist_at] = flush(0.5 * (wl + wr));
            self.hist_at += 1;
            if self.hist_at >= HIST {
                self.hist_at = 0;
            }
            self.last_phase = self.phase as f32;
            self.last_delay_ms = (self.d_now / rate * 1000.0) as f32;
        }
        if n > 0 {
            // Rotate the history so the newest sample is always at the end.
            let mut wet = [0.0f32; HIST];
            let mut dry = [0.0f32; HIST];
            for k in 0..HIST {
                wet[k] = self.hist_wet[(self.hist_at + k) % HIST];
                dry[k] = self.hist_dry[(self.hist_at + k) % HIST];
            }
            cx.telemetry.curve(0, &wet);
            cx.telemetry.curve(1, &dry);
            cx.telemetry.readout(readout::EXTRA_1, self.last_phase);
            cx.telemetry.readout(readout::EXTRA_2, self.last_delay_ms);
        }
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-crystal-echo";
    const VST3_ID: [u8; 16] = [0x3d, 0x86, 0x65, 0x14, 0x12, 0xbc, 0x7d, 0xeb, 0x8e, 0x86, 0x80, 0xdc, 0x38, 0x2c, 0x5f, 0xda];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::AudioEffect,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
        aq_suite::nih_plug::prelude::ClapFeature::Delay,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Fx,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Delay,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqEffectPlugin for Plugin {
    type Dsp = CrystalEcho;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{cents_over, finite_below, high_band_db, max_step, null_db, sine, song, spectrum, white_noise, Stereo};
    use aq_suite::bench::{Playing, run_effect, run_effect_ctx, run_effect_events};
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
        run_effect::<CrystalEcho>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    /// Play with the song running at 120 BPM from beat 0 (beats Some on every block).
    fn play_song(settings: &[(&'static str, &'static str)], input: &Stereo) -> Stereo {
        let _song = Playing::at(Some(120.0));
        run_effect_events::<CrystalEcho>(RATE, &PARAMS, &steps(settings), input, 256, None, &[], &NoTelemetry)
    }

    fn near(v: &[f32], at: usize, half: usize) -> f32 {
        v[at.saturating_sub(half)..(at + half).min(v.len())].iter().fold(0f32, |m, x| m.max(x.abs()))
    }

    fn energy_center(v: &[f32], from: usize, to: usize) -> f32 {
        let (mut sum, mut num) = (0.0f64, 0.0f64);
        for (i, x) in v.iter().enumerate().take(to).skip(from) {
            let e = f64::from(*x).powi(2);
            sum += e;
            num += e * i as f64;
        }
        (num / sum.max(1e-12)) as f32
    }

    #[test]
    fn gate1_crystal_echo() {
        let profile = FxProfile { tail_s: 4.0, max_peak: 2.5, latency_48k: 0, click_limit: 1.5, presets: (12, 20), song: Some(120.0), probe: 131_072, ..FxProfile::BASE };
        audit_effect::<CrystalEcho>("AQ Crystal Echo", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn pitch_is_exact_semitones_and_the_echo_time_is_the_slice_centre() {
        // Pitch: a sine goes through the reversed slices at the ratio of the semitones. 400 Hz over a 160 ms splice
        // is exactly 96 cycles between the two grains, so the crossfade meets them in phase and the tone is pure.
        for (semi, want) in [("12", 800.0f64), ("-12", 200.0), ("7", 400.0 * 2f64.powf(7.0 / 12.0)), ("0", 400.0)] {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([
                ("time", "400 ms"), ("splice", "160 ms"), ("pitch", semi), ("recycle", "0"), ("tone", "100"), ("width", "0"), ("mix", "100"), ("output", "-6"),
            ]));
            let out = play(settings, &Stereo::from_mono(sine(400.0, 0.4, 2 * 48_000, RATE)));
            // The reversed slices are amplitude- and phase-modulated at the grain rate, which puts sidebands
            // around the pitch; the carrier is the highest peak of the band, refined by parabolic interpolation.
            let w = &out.l[28_000..28_000 + 32_768];
            let bins = spectrum(w);
            let each = f64::from(RATE) / (2.0 * bins.len() as f64);
            let (kb, _) = bins.iter().enumerate().filter(|(k, _)| {
                let f = *k as f64 * each;
                f >= want * 0.8 && f <= want * 1.2
            }).max_by(|a, b| a.1.total_cmp(b.1)).expect("a peak near the pitch");
            let (a, b, c) = (bins[kb - 1], bins[kb], bins[kb + 1]);
            let denom = a - 2.0 * b + c;
            let delta = if denom.abs() > 1e-30 { 0.5 * (a - c) / denom } else { 0.0 };
            let hz = (kb as f64 + delta.clamp(-1.0, 1.0)) * each;
            assert!(cents_over(hz, want).abs() < 5.0, "pitch {semi} st: measured {hz:.3} Hz, want {want:.3} ({:+.2} ct)", cents_over(hz, want));
        }
        // A 440 Hz tone with the same 160 ms splice: the slice length snaps to the detected note (by less than 3 %)
        // so the four reversed grains meet in phase and the transposed pitch is clean, not split into sidebands.
        for (semi, want) in [("12", 880.0f64), ("-12", 220.0), ("7", 440.0 * 2f64.powf(7.0 / 12.0)), ("0", 440.0)] {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([
                ("time", "400 ms"), ("splice", "160 ms"), ("pitch", semi), ("recycle", "0"), ("tone", "100"), ("width", "0"), ("mix", "100"), ("output", "-6"),
            ]));
            let out = play(settings, &Stereo::from_mono(sine(440.0, 0.4, 2 * 48_000, RATE)));
            let w = &out.l[48_000..80_768];
            let bins = spectrum(w);
            let each = f64::from(RATE) / (2.0 * bins.len() as f64);
            let (kb, _) = bins.iter().enumerate().filter(|(k, _)| {
                let f = *k as f64 * each;
                f >= want * 0.8 && f <= want * 1.2
            }).max_by(|a, b| a.1.total_cmp(b.1)).expect("a peak near the pitch");
            let (a, b, c) = (bins[kb - 1], bins[kb], bins[kb + 1]);
            let denom = a - 2.0 * b + c;
            let delta = if denom.abs() > 1e-30 { 0.5 * (a - c) / denom } else { 0.0 };
            let hz = (kb as f64 + delta.clamp(-1.0, 1.0)) * each;
            assert!(cents_over(hz, want).abs() < 2.0, "440 Hz input, pitch {semi} st: measured {hz:.3} Hz, want {want:.3} ({:+.2} ct)", cents_over(hz, want));
        }
        // Echo time: the energy of the reversed slice is centred on it. Free in milliseconds...
        for (time_ms, want_ms) in [("320 ms", 320.0f32), ("640 ms", 640.0), ("125 ms", 125.0)] {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([
                ("time", time_ms), ("splice", "120 ms"), ("pitch", "0"), ("recycle", "0"), ("tone", "100"), ("width", "0"), ("mix", "100"), ("output", "-6"),
            ]));
            let mut input = Stereo::silence(3 * 48_000);
            input.l[1_000] = 0.8;
            input.r[1_000] = 0.8;
            let out = play(settings, &input);
            let center = energy_center(&out.l, 1_000, 1_000 + (2.0 * want_ms * 0.001 * RATE) as usize + 3_000);
            let got_ms = (center - 1_000.0) / RATE * 1_000.0;
            assert!((got_ms - want_ms).abs() <= want_ms * 0.03, "free {time_ms}: echo centre {got_ms:.1} ms, want {want_ms}");
        }
        // ... and with Sync in divisions of the bar, at two tempos.
        for tempo in [120.0f32, 90.0] {
            for (name, beats) in [("1/16", 0.25f64), ("1/8", 0.5), ("1/4T", 2.0 / 3.0), ("1/4", 1.0), ("1/2", 2.0), ("1/1", 4.0)] {
                let st = steps(&[("sync", name), ("splice", "120 ms"), ("pitch", "0"), ("recycle", "0"), ("tone", "100"), ("width", "0"), ("mix", "100"), ("output", "-6")]);
                let mut input = Stereo::silence(6 * 48_000);
                input.l[1_000] = 0.8;
                input.r[1_000] = 0.8;
                let out = run_effect_ctx::<CrystalEcho>(RATE, &PARAMS, &st, &input, 256, None, &NoTelemetry, tempo, None, &[]);
                let want_ms = (beats * 60.0 / f64::from(tempo) * 1_000.0) as f32;
                let to = (1_000.0 + (beats * 60.0 / f64::from(tempo) * f64::from(RATE)) as f32 + 9_000.0) as usize;
                let center = energy_center(&out.l, 1_000, to.min(out.l.len()));
                let got_ms = (center - 1_000.0) / RATE * 1_000.0;
                assert!((got_ms - want_ms).abs() <= want_ms * 0.03, "sync {name} at {tempo} BPM: echo centre {got_ms:.1} ms, want {want_ms:.1}");
            }
        }
    }

    /// Drive one fresh instance from `start_beat` over `input`, with beats following the song.
    fn run_from(start_beat: f64, st: &[i32], input: &Stereo) -> Stereo {
        let mut dsp = CrystalEcho::new(RATE);
        dsp.prepare(RATE);
        dsp.reset();
        let mut out = input.clone();
        let mut at = 0usize;
        let beat_step = 2.0 / f64::from(RATE);
        while at < out.l.len() {
            let to = (at + 128).min(out.l.len());
            let params = ParamView { steps: st, defs: &PARAMS };
            let beats = Some(start_beat + at as f64 * beat_step);
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
            dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
            at = to;
        }
        out
    }

    #[test]
    fn splice_and_echo_follow_the_place_in_the_song() {
        let st = steps(&[("sync", "1/4"), ("splice", "250 ms"), ("recycle", "40"), ("tone", "90"), ("width", "0"), ("mix", "100"), ("output", "-6")]);
        // The same impulse at the same place in the song (the second beat), with the instances started at different
        // bars beats: both have silence before it, so if the slices follow the place the outputs after it coincide.
        let mut a_in = Stereo::silence(120_000);
        a_in.l[48_000] = 0.8;
        a_in.r[48_000] = 0.8;
        let mut b_in = Stereo::silence(120_000);
        b_in.l[24_000] = 0.8;
        b_in.r[24_000] = 0.8;
        let a = run_from(0.0, &st, &a_in);
        let b = run_from(1.0, &st, &b_in);
        let n = 50_000usize;
        let d = null_db(&a.l[48_000..48_000 + n], &b.l[24_000..24_000 + n]).max(null_db(&a.r[48_000..48_000 + n], &b.r[24_000..24_000 + n]));
        assert!(d < -60.0, "the same place in the song must cut the same slices: {d:.1} dB between A and B");
        // Whereas an impulse on another beat of the bar cuts its slices differently (a different phase).
        let mut c_in = Stereo::silence(120_000);
        c_in.l[54_000] = 0.8; // half a beat later: a quarter of a 250 ms slice out of phase
        c_in.r[54_000] = 0.8;
        let c = run_from(0.0, &st, &c_in);
        let d2 = null_db(&a.l[48_000..48_000 + n], &c.l[48_000..48_000 + n]).max(null_db(&a.r[48_000..48_000 + n], &c.r[48_000..48_000 + n]));
        assert!(d2 > -20.0, "another place in the bar must cut other slices ({d2:.1} dB)");
        // The phase advances with the song: a 250 ms slice is half a beat at 120 BPM.
        let st2 = steps(&[("sync", "1/4"), ("splice", "250 ms"), ("recycle", "0"), ("tone", "100"), ("mix", "100"), ("output", "-6")]);
        let mut phases = Vec::new();
        let mut dsp = CrystalEcho::new(RATE);
        dsp.reset();
        let mut out = a_in.clone();
        let mut at = 0usize;
        while at < 48_000 {
            let to = (at + 128).min(48_000);
            let params = ParamView { steps: &st2, defs: &PARAMS };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: Some(at as f64 * 2.0 / f64::from(RATE)), hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
            dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
            phases.push((to, dsp.phase as f32));
            at = to;
        }
        for (frame, want) in [(6_144usize, 0.512f32), (18_048, 0.504), (12_160, 0.0133), (3_072, 0.256)] {
            let got = phases.iter().find(|(f, _)| *f >= frame).map(|(_, p)| *p).unwrap_or(-1.0);
            let err = ((got - want + 0.5).rem_euclid(1.0)) - 0.5;
            assert!(err.abs() < 0.01, "splice phase at frame {frame}: {got:.4}, want {want:.4}");
        }
        // Echo time follows the song: at 120 BPM the 1/4 echo centres 500 ms after the impulse, with the song running.
        let st_imp = steps(&[("sync", "1/4"), ("splice", "120 ms"), ("pitch", "0"), ("recycle", "0"), ("tone", "100"), ("width", "0"), ("mix", "100"), ("output", "-6")]);
        let mut imp = Stereo::silence(4 * 48_000);
        imp.l[24_000] = 0.8;
        imp.r[24_000] = 0.8;
        let out = run_from(0.0, &st_imp, &imp);
        let center = energy_center(&out.l, 24_000, 24_000 + 24_000 + 8_000);
        let ms = (center - 24_000.0) / RATE * 1_000.0;
        // The reversed slice is placed on the splice grid, so the impulse lands within a quarter splice of the beat.
        assert!((ms - 500.0).abs() < 45.0, "the echo at 1/4 sits on the beat, within a quarter slice: {ms:.1} ms");
    }

    #[test]
    fn recycle_never_runs_away_and_the_song_stopping_silences_it() {
        // All the way up: a strong signal for ten seconds stays under full scale and is not growing.
        let st = steps(&[("sync", "1/16"), ("splice", "400 ms"), ("pitch", "12"), ("recycle", "90"), ("tone", "100"), ("width", "100"), ("mix", "100"), ("output", "12")]);
        let frames = 10 * 48_000;
        let mut song_in = song(RATE, frames);
        for x in song_in.l.iter_mut().chain(&mut song_in.r) { *x *= 2.0; }
        let out = play_song(&[("sync", "1/16"), ("splice", "400 ms"), ("pitch", "12"), ("recycle", "90"), ("tone", "100"), ("width", "100"), ("mix", "100"), ("output", "12")], &song_in);
        assert!(finite_below(&out, 0.999), "peak with everything at maximum: {}", out.peak());
        let rms = |from: usize, to: usize| -> f64 {
            let e: f64 = out.l[from..to].iter().chain(&out.r[from..to]).map(|x| f64::from(*x).powi(2)).sum();
            (e / (2 * (to - from)) as f64).sqrt()
        };
        let (early, late) = (rms(2 * 48_000, 4 * 48_000), rms(8 * 48_000, 10 * 48_000));
        assert!(late <= early * 1.15 + 0.002, "with maximum recycle the echo must not grow: {early:.4} -> {late:.4}");

        // Then the song stops after a strong passage: output fades and stays silent, even if the input still plays.
        let mut dsp = CrystalEcho::new(RATE);
        dsp.prepare(RATE);
        dsp.reset();
        let mut all = Vec::new();
        let blocks = 9 * 48_000 / 128;
        for b in 0..blocks {
            let mut l = vec![0.0f32; 128];
            let mut r = vec![0.0f32; 128];
            let playing = b * 128 < 48_000;
            let stopped_at = 48_000;
            if playing || b * 128 < stopped_at + 4_800 {
                for k in 0..128 {
                    let i = b * 128 + k;
                    let t = i as f32 / RATE;
                    let v = 0.45 * (std::f32::consts::TAU * 220.0 * t).sin() + 0.2 * (std::f32::consts::TAU * 660.0 * t).sin();
                    l[k] = v;
                    r[k] = v;
                }
            }
            let params = ParamView { steps: &st, defs: &PARAMS };
            let beats = if b * 128 < 48_000 { Some(b as f64 * 128.0 * 2.0 / f64::from(RATE)) } else { None };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: (b * 128) as u64 };
            dsp.process(&mut l, &mut r, &mut cx);
            all.extend(l.iter().chain(&r).copied());
        }
        // `all` holds left and right samples alternately: frame f starts at index 2 f.
        let peak_from = |frame: usize| all[2 * frame..].iter().fold(0f32, |m, x| m.max(x.abs()));
        assert!(peak_from(48_000 + 24_000) < 2e-3, "while the song is stopped the held slices must be silent: {}", peak_from(48_000 + 24_000));
        assert_eq!(peak_from(48_000 + 36_000), 0.0, "after the fade nothing may remain");
        assert!(all.iter().all(|x| x.is_finite()));

        // And with the next song it starts again without the old sound.
        let mut l = vec![0.0f32; 128];
        let mut r = vec![0.0f32; 128];
        let params = ParamView { steps: &st, defs: &PARAMS };
        let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: Some(0.0), hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: 0 };
        dsp.process(&mut l, &mut r, &mut cx);
        assert!(l.iter().all(|x| x.is_finite() && x.abs() < 1.0));
    }

    #[test]
    fn presets_are_musical_and_distinct_at_120_bpm() {
        let frames = 96_000usize;
        let song_in = song(RATE, frames);
        let mut outputs = Vec::new();
        let mut signatures = Vec::new();
        for (name, changes) in PRESETS {
            let leaked: &'static [(&str, &str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let st = resolve_params(&PARAMS, Box::leak(Box::new([("P", leaked)]))).remove(0).steps;
            let out = run_effect_events::<CrystalEcho>(RATE, &PARAMS, &st, &song_in, 256, None, &[], &NoTelemetry);
            assert!(out.l.iter().chain(&out.r).all(|x| x.is_finite()));
            assert!(out.peak() < 1.0, "{name}: peak {} on a -6 dBFS song", out.peak());
            let sync = st[P_SYNC] as usize;
            let echo = if sync > 0 { CYCLE[sync] * 500.0 } else { PARAMS[P_TIME].value(st[P_TIME]) as f64 };
            signatures.push((echo.round() as i64, st[P_SPLICE], st[P_PITCH], st[P_RECYCLE], st[P_TONE], st[P_WIDTH], st[P_MIX]));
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

    /// A host that counts what the window tells it.

    #[test]
    fn knobs_do_not_click() {
        let frames = 72_000;
        let input = Stereo::from_mono((0..frames).map(|i| {
            let t = i as f32 / RATE;
            0.42 * (std::f32::consts::TAU * 110.0 * t).sin() + 0.18 * (std::f32::consts::TAU * 330.0 * t + 0.7).sin() + 0.08 * (std::f32::consts::TAU * 997.0 * t + 1.3).sin()
        }).collect());
        let steady = play(&[("sync", "1/4"), ("mix", "40")], &input);
        let natural = max_step(&Stereo { l: steady.l[24_000..36_000].to_vec(), r: steady.r[24_000..36_000].to_vec() });
        let moves: &[(&'static str, &'static str, &'static str)] = &[
            ("splice", "80 ms", "360 ms"), ("pitch", "-10", "10"), ("recycle", "0", "90"), ("tone", "0", "100"), ("width", "0", "100"), ("mix", "10", "100"), ("sync", "Free", "1/16"), ("time", "80 ms", "1500 ms"),
        ];
        for (id, from, to) in moves {
            let mk = |val: &'static str| -> &'static [(&'static str, &'static str)] {
                let mut v: Vec<(&'static str, &'static str)> = vec![("sync", "1/4"), ("mix", "40")];
                match v.iter_mut().find(|p| p.0 == *id) {
                    Some(slot) => slot.1 = val,
                    None => v.push((id, val)),
                }
                Box::leak(v.into_boxed_slice())
            };
            let (a, b) = (steps(mk(from)), steps(mk(to)));
            let mut dsp = CrystalEcho::new(RATE);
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
            assert!(click <= natural * 1.9 + 0.03, "{id} {from}->{to} jumped: jump {click:.4} vs natural {natural:.4}");
        }
    }

    #[test]
    fn silence_in_is_silence_and_tone_darkens_the_slices() {
        let quiet = play(&[], &Stereo::silence(96_000));
        assert!(quiet.peak() == 0.0, "silence in must stay exactly silent: {}", quiet.peak());
        let bright = play(&[("sync", "1/4"), ("mix", "100"), ("recycle", "0"), ("tone", "100"), ("width", "0")], &Stereo::from_mono(white_noise(7, 0.3, 96_000)));
        let dark = play(&[("sync", "1/4"), ("mix", "100"), ("recycle", "0"), ("tone", "0"), ("width", "0")], &Stereo::from_mono(white_noise(7, 0.3, 96_000)));
        let (hb, hd) = (high_band_db(&bright.l[24_000..], RATE, 2_000.0), high_band_db(&dark.l[24_000..], RATE, 2_000.0));
        assert!(hb - hd > 10.0, "tone must darken the slices: high band {hb:.1} dB vs {hd:.1} dB");
        // Width spreads the two sides: centred, they are identical; wide, they are not.
        let mono = play(&[("sync", "1/4"), ("mix", "100"), ("width", "0")], &Stereo::from_mono(sine(440.0, 0.3, 48_000, RATE)));
        let wide = play(&[("sync", "1/4"), ("mix", "100"), ("width", "100")], &Stereo::from_mono(sine(440.0, 0.3, 48_000, RATE)));
        let d_mono = null_db(&mono.l[20_000..], &mono.r[20_000..]);
        let d_wide = null_db(&wide.l[20_000..], &wide.r[20_000..]);
        assert!(d_mono < -100.0, "width 0 keeps the sides together: {d_mono:.1} dB");
        assert!(d_wide > -20.0, "width 100 separates the sides: {d_wide:.1} dB");
    }

    #[test]
    fn every_handle_of_the_picture_moves_what_it_says() {
        aq_suite::picture::proof::<Plugin>(grips);
    }
}
