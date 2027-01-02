// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Grain Delay: a real-time granular delay. The input is clouded by many short Hann-windowed grains, each one a
//! slice of the delayed signal that starts at a density-controlled moment, sits at a spray-scattered distance around
//! the echo time, and is recycled through all-pass diffusion and a bounded feedback path. With Sync the echo time is
//! a division of the bar, and the whole grain pattern is tied to the place in the song: the same beat always finds
//! the same grains at the same distances, and when the song advances the cloud advances with it.
//!
//! The granular time-segment model (windowed slices, random displacement and overlap-add) follows U. Zölzer (ed.),
//! "DAFX: Digital Audio Effects", Wiley, 2nd edition, 2011, chapter 5, and Curtis Roads, "Microsound", MIT Press,
//! 2001, part II (grain clouds and density). The fractional reads come from the windowed-sinc tape in
//! `aq_suite::tape` (Smith and Gossett, ICASSP 1984), the all-pass diffusion from M. R. Schroeder, "Natural sounding
//! artificial reverberation", JAES 10(3), 1962. The grain randomness is a deterministic hash of the grain's number
//! in the song, so a cloud is the same every time the same place is played.
//!
//! The picture is the cloud: each echo is as many grains as Density says, as large as Size, as far apart as Spray and Jitter
//! throw them, and fainter by Feedback; the bright ones in the first are the grains that sound now. The handles are how far
//! they are thrown, and Time where it isn't the song's.

use std::f64::consts::TAU;
use std::sync::atomic::Ordering;

use aq_dsp::delay::AllpassDiffuser;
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
const P_SIZE: usize = 3;
const P_DENSITY: usize = 4;
const P_JITTER: usize = 5;
const P_SPRAY: usize = 6;
const P_FEEDBACK: usize = 7;
const P_DIFFUSE: usize = 8;
const P_MIX: usize = 9;
const P_OUT: usize = 10;

const SYNC_NAMES: [&str; 7] = ["Free", "1/1", "1/2", "1/4", "1/4T", "1/8", "1/16"];
/// Beats in an echo for each Sync choice; 0 runs at Time.
const CYCLE: [f64; 7] = [0.0, 4.0, 2.0, 1.0, 2.0 / 3.0, 0.5, 0.25];

pub const PARAMS: [Param; 11] = [
    power("bypass"),
    names("sync", "Sync", &SYNC_NAMES, 0),
    time("time", "Time", 40.0, 2_000.0, 381), // 480 ms
    Param { id: "size", name: "Size", scale: aq_ui::Scale::Even { min: 10.0, max: 300.0, steps: 290, digits: 0, unit: " ms", low: "" }, start: 80 },
    Param { id: "density", name: "Density", scale: aq_ui::Scale::Even { min: 2.0, max: 60.0, steps: 58, digits: 0, unit: " /s", low: "" }, start: 18 },
    percent("jitter", "Jitter", 0, 100, 25),
    percent("spray", "Spray", 0, 100, 20),
    percent("feedback", "Feedback", 0, 85, 35),
    percent("diffuse", "Diffuse", 0, 100, 30),
    percent("mix", "Mix", 0, 100, 30),
    // +3 dB at the start: the default 30 % wet blend leaves the dry at 0.7 (-3 dB), so the default state opens level with the sound going in (P2 within 1 dB). Every preset sets its own Output.
    decibels("output", "Output", -12, 12, 3),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("CLOUD")
    .with_columns(5)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Grain Delay",
    short: "Grain Delay",
    about: "Real-time granular delay with grain size, density, jitter, spray and diffused feedback for cloud-like echoes",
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
    ("Cloud Quarter", &[("sync", "1/4"), ("size", "90 ms"), ("density", "20"), ("jitter", "22"), ("spray", "15"), ("feedback", "30"), ("diffuse", "35"), ("mix", "40"), ("output", "3")]),
    ("Fine Mist", &[("sync", "1/8"), ("size", "40 ms"), ("density", "42"), ("jitter", "60"), ("spray", "25"), ("feedback", "35"), ("diffuse", "55"), ("mix", "45"), ("output", "2.5")]),
    ("Big Grains", &[("sync", "1/4"), ("size", "220 ms"), ("density", "6"), ("jitter", "10"), ("spray", "10"), ("feedback", "40"), ("diffuse", "20"), ("mix", "45"), ("output", "2")]),
    ("Scatter Echo", &[("sync", "1/4"), ("size", "70 ms"), ("density", "14"), ("jitter", "40"), ("spray", "70"), ("feedback", "38"), ("diffuse", "25"), ("mix", "45"), ("output", "2.5")]),
    ("Dotted Cloud", &[("sync", "1/4T"), ("size", "80 ms"), ("density", "28"), ("jitter", "30"), ("spray", "20"), ("feedback", "45"), ("diffuse", "40"), ("mix", "45"), ("output", "2.5")]),
    ("Half Note Haze", &[("sync", "1/2"), ("size", "140 ms"), ("density", "16"), ("jitter", "35"), ("spray", "45"), ("feedback", "52"), ("diffuse", "70"), ("mix", "50"), ("output", "1.5")]),
    ("Triplet Dust", &[("sync", "1/8"), ("size", "35 ms"), ("density", "36"), ("jitter", "75"), ("spray", "35"), ("feedback", "30"), ("diffuse", "50"), ("mix", "45"), ("output", "2.5")]),
    ("Short Spatter", &[("sync", "1/16"), ("size", "24 ms"), ("density", "24"), ("jitter", "50"), ("spray", "60"), ("feedback", "25"), ("diffuse", "15"), ("mix", "45"), ("output", "2.5")]),
    ("Endless Cloud", &[("sync", "1/8"), ("size", "120 ms"), ("density", "22"), ("jitter", "40"), ("spray", "30"), ("feedback", "78"), ("diffuse", "65"), ("mix", "55"), ("output", "1")]),
    ("Dark Drizzle", &[("sync", "1/8"), ("size", "55 ms"), ("density", "30"), ("jitter", "65"), ("spray", "18"), ("feedback", "48"), ("diffuse", "85"), ("mix", "50"), ("output", "2")]),
    ("Wide Shower", &[("time", "640 ms"), ("size", "100 ms"), ("density", "18"), ("jitter", "45"), ("spray", "85"), ("feedback", "40"), ("diffuse", "45"), ("mix", "45"), ("output", "2.5")]),
    ("Free Sputter", &[("time", "290 ms"), ("size", "45 ms"), ("density", "32"), ("jitter", "80"), ("spray", "55"), ("feedback", "32"), ("diffuse", "20"), ("mix", "45"), ("output", "2.5")]),
    ("Long Smear", &[("time", "880 ms"), ("size", "260 ms"), ("density", "8"), ("jitter", "25"), ("spray", "40"), ("feedback", "58"), ("diffuse", "80"), ("mix", "50"), ("output", "1.5")]),
    ("Whole Bar Drift", &[("sync", "1/1"), ("size", "180 ms"), ("density", "12"), ("jitter", "30"), ("spray", "35"), ("feedback", "50"), ("diffuse", "60"), ("mix", "45"), ("output", "1.5")]),
    ("Tight Stutter Grains", &[("sync", "1/16"), ("size", "18 ms"), ("density", "50"), ("jitter", "10"), ("spray", "5"), ("feedback", "28"), ("diffuse", "10"), ("mix", "45"), ("output", "2.5")]),
    ("Haunted Room", &[("sync", "1/2"), ("size", "200 ms"), ("density", "10"), ("jitter", "70"), ("spray", "90"), ("feedback", "62"), ("diffuse", "95"), ("mix", "50"), ("output", "1.5")]),
];

// ------------------------------------------------------------------------------------------------------- the window

const DOTS: usize = 64;

/// How many echoes are seen.
const ECHOES: f32 = 4.6;

fn line(r: Rect, v: Value) -> picture::Line { picture::Line::beats(Rect::new(r.x + 4.0, r.y + 4.0, r.w - 8.0, r.h - 9.0), ECHOES, CYCLE[(v("sync").round() as usize).min(6)], v("now")) }

fn grips_at(r: Rect, v: Value) -> Vec<Grip> {
    let (l, t) = (line(r, v), v("now"));
    let mut all = vec![Grip::across(Way::new("spray", (l.x(t) + 16.0, 0.0), (l.x(1.5 * t) + 16.0, 100.0)), l.r.bottom() - 18.0, v).second()];
    if v("sync") < 0.5 { all.push(Grip::across(Way::ratio("time", (l.x(40.0), 40.0), (l.x(1_900.0), 1_900.0)), l.r.y + 15.0, v)); }
    all
}

fn grips(r: Rect, v: Value) -> Vec<Grip> { grips_at(r, &|id| if id == "now" { let c = CYCLE[(v("sync").round() as usize).min(6)] as f32; if c > 0.0 { 500.0 * c } else { v("time") } } else { v(id) }) }

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

fn draw(p: &mut AqPaint) {
    machine::beneath(p, &machine::SAND, -0.9, 1.0);
    let r = p.plot;
    let time = picture::now(p, 0, if p.value("sync") > 0.5 { 500.0 * CYCLE[(p.value("sync").round() as usize).min(6)] as f32 } else { p.value("time") });
    let value = |id: &str| if id == "now" { time } else { p.value(id) };
    let (all, l) = (grips_at(r, &value), line(r, &value));
    let (spray, jitter, size, density, feedback, diffuse) = (p.value("spray") / 100.0, p.value("jitter") / 100.0, p.value("size"), p.value("density"), p.value("feedback") / 100.0, p.value("diffuse") / 100.0);
    let (accent, second, synced) = (p.ink(p.accent), p.ink(p.secondary), p.value("sync") > 0.5);
    l.paper(p.c, synced);
    p.c.push_clip(l.r);
    p.c.fill_rrect(Rect::new(l.r.x + 4.0, l.r.y + 22.0, 4.0, l.r.h - 44.0), 2.0, picture::clear(0xffffff, 0.6));
    let (px, mid, grain) = (l.r.w / l.whole, l.r.cy() + 2.0, 1.6 + 6.0 * (size / 300.0).sqrt());
    let mut dice = picture::dice(0x6a11);
    let mut much = 1.0f32;
    for n in 1..=((l.whole / time) as usize).clamp(1, 20) {
        let x = l.x(time * n as f32);
        // Every time round they are thrown again, and blurred by Diffuse.
        let wide = (0.5 * spray * time * px + 5.0) * (1.0 + 0.55 * diffuse * (n - 1) as f32);
        picture::glow(p.c, x, mid, (wide + 22.0).min(90.0), accent.with_alpha((46.0 * much) as u8));
        for _ in 0..(6.0 + 0.9 * density) as usize {
            let (a, b) = (dice.next_bipolar(), dice.next_bipolar());
            let (u, v) = (x + wide * a + jitter * 9.0 * dice.next_bipolar(), mid + 0.36 * l.r.h * b * (1.0 - 0.45 * a.abs()));
            let q = grain * (0.55 + 0.6 * dice.next_unit());
            p.c.fill_circle(u, v, q, accent.with_alpha((much * (30.0 + 95.0 * dice.next_unit())) as u8));
            if q > 3.0 { p.c.fill_circle(u - 0.25 * q, v - 0.3 * q, 0.35 * q, picture::clear(0xffffff, 0.20 * much)); }
        }
        much *= feedback;
        if much < 0.03 { break; }
    }
    // What sounds now.
    let live = p.telemetry.curve(1);
    for i in 0..DOTS {
        let (off, loud) = (live[i], live[DOTS + i]);
        if !off.is_finite() || !loud.is_finite() || loud <= 0.015 { continue; }
        let (u, v) = (l.x(time) + off.clamp(-1.0, 1.0) * 0.5 * time * px, mid + 0.30 * l.r.h * (((i * 7) % 11) as f32 / 5.0 - 1.0));
        picture::glow(p.c, u, v, 2.6 * grain + 6.0, second.with_alpha((150.0 * loud.min(1.0).sqrt()) as u8));
        p.c.fill_circle(u, v, 0.8 * grain, second.with_alpha((110.0 + 145.0 * loud.min(1.0)) as u8));
    }
    p.c.pop_clip();
    picture::hold(p, &all);
    picture::asleep(p);
}

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;
const MEMORY_S: f32 = 14.0;
const HIST: usize = 128;
const GRAINS: usize = 64;

fn mix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// A deterministic number in [0, 1) from a grain number: the cloud is the same every time the place is played.
fn grain_rand(k: u64, salt: u64) -> f64 {
    (mix64(k ^ salt.wrapping_mul(0x2545_f491_4f6c_dd1d)) >> 11) as f64 / (1u64 << 53) as f64
}

#[derive(Clone, Copy, Default)]
struct Grain {
    active: bool,
    age: usize,
    len: usize,
    delay: f64,
    offset_norm: f32,
    weight: f32,
    amp: f32,
}

struct Haze {
    sides: [[AllpassDiffuser; 4]; 2],
}

impl Haze {
    fn new(rate: f32) -> Self {
        let side = |k: f32| [5.3f32, 9.7, 14.1, 22.3].map(|ms| AllpassDiffuser::new(rate, ms * k, 0.62));
        Haze { sides: [side(1.0), side(1.07)] }
    }
    fn reset(&mut self) {
        self.sides.iter_mut().flatten().for_each(AllpassDiffuser::reset);
    }
    #[inline]
    fn run(&mut self, x: (f32, f32), much: f32) -> (f32, f32) {
        if much < 1e-4 { return x; }
        let [l, r] = &mut self.sides;
        let hl = l.iter_mut().fold(x.0, |v, a| a.process(v));
        let hr = r.iter_mut().fold(x.1, |v, a| a.process(v));
        (x.0 + (hl - x.0) * much, x.1 + (hr - x.1) * much)
    }
}

pub struct GrainDelay {
    rate: f32,
    tape: Tape,
    grains: [Grain; GRAINS],
    haze: Haze,
    low: [Svf; 2],
    cut: SvfParams,
    d_now: f64,
    size_now: f64,
    density_now: f64,
    jitter: f64,
    spray: f64,
    feedback: f32,
    diffuse: f32,
    dry: f32,
    wet: f32,
    out_gain: f32,
    next_k: u64,
    local: u64,
    seen_song: bool,
    cleared: bool,
    gate: f32,
    fresh: bool,
    since: usize,
    hist_wet: [f32; HIST],
    hist_at: usize,
    dots: [f32; 2 * DOTS],
    last_delay_ms: f32,
    last_active: f32,
}

impl GrainDelay {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = |tau: f32| if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (tau * self.rate)).exp() };
        let part = |k: usize| p.f(k) / 100.0;
        self.jitter += (f64::from(part(P_JITTER)) - self.jitter) * f64::from(glide(0.03));
        self.spray += (f64::from(part(P_SPRAY)) - self.spray) * f64::from(glide(0.03));
        self.feedback += (part(P_FEEDBACK) - self.feedback) * glide(0.03);
        self.diffuse += (part(P_DIFFUSE) - self.diffuse) * glide(0.03);
        let m = part(P_MIX);
        self.dry += ((1.0 - m) - self.dry) * glide(0.02);
        self.wet += (m - self.wet) * glide(0.02);
        self.out_gain += (10f32.powf(p.f(P_OUT) / 20.0) - self.out_gain) * glide(0.02);
        self.fresh = false;
    }
}

impl AqEffect for GrainDelay {
    fn new(rate: f32) -> Self {
        GrainDelay {
            rate,
            tape: Tape::new(rate, MEMORY_S),
            grains: [Grain::default(); GRAINS],
            haze: Haze::new(rate),
            low: [Svf::new(), Svf::new()],
            cut: SvfParams::new(rate, 6_500.0, std::f32::consts::FRAC_1_SQRT_2),
            d_now: -1.0,
            size_now: -1.0,
            density_now: 20.0,
            jitter: 0.25,
            spray: 0.2,
            feedback: 0.35,
            diffuse: 0.3,
            dry: 0.7,
            wet: 0.3,
            out_gain: 1.0,
            next_k: 0,
            local: 0,
            seen_song: false,
            cleared: false,
            gate: 1.0,
            fresh: true,
            since: 0,
            hist_wet: [0.0; HIST],
            hist_at: 0,
            dots: [-2.0; 2 * DOTS],
            last_delay_ms: 0.0,
            last_active: 0.0,
        }
    }

    fn reset(&mut self) {
        self.tape.clear();
        self.grains = [Grain::default(); GRAINS];
        self.haze.reset();
        self.low.iter_mut().for_each(Svf::reset);
        self.d_now = -1.0;
        self.size_now = -1.0;
        self.density_now = 20.0;
        self.jitter = 0.25;
        self.spray = 0.2;
        self.feedback = 0.35;
        self.diffuse = 0.3;
        self.dry = 0.7;
        self.wet = 0.3;
        self.out_gain = 1.0;
        self.next_k = 0;
        self.local = 0;
        self.seen_song = false;
        self.cleared = false;
        self.gate = 1.0;
        self.fresh = true;
        self.since = 0;
        self.hist_wet = [0.0; HIST];
        self.hist_at = 0;
        self.dots = [-2.0; 2 * DOTS];
        self.last_delay_ms = 0.0;
        self.last_active = 0.0;
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        let rate = f64::from(self.rate);
        let tempo = f64::from(cx.tempo.clamp(20.0, 999.0));
        let sync = p.i(P_SYNC).clamp(0, 6) as usize;
        let d_target = if sync > 0 { CYCLE[sync] * 60.0 / tempo * rate } else { f64::from(p.f(P_TIME)) * 0.001 * rate };
        let beats_start = cx.beats;
        let beat_step = tempo / 60.0 / rate;
        let on_song = beats_start.is_some();
        if on_song { self.seen_song = true; }
        let stopping = self.seen_song && !on_song;
        let first_block = self.since == 0;
        if self.d_now < 0.0 || (first_block && self.fresh) { self.d_now = d_target; self.size_now = f64::from(p.f(P_SIZE)) * 0.001 * rate; self.density_now = f64::from(p.f(P_DENSITY)); }
        if self.size_now < 0.0 { self.size_now = f64::from(p.f(P_SIZE)) * 0.001 * rate; }
        let reach = self.tape.reach();
        let mut snap = first_block && self.fresh;
        let k_d = 1.0 - (-1.0 / (0.09 * rate)).exp();
        let k_w = 1.0 - (-1.0 / (0.05 * rate)).exp();
        let k_gate_on = (1.0 - (-1.0 / (0.003 * rate)).exp()) as f32;
        let k_gate_off = (1.0 - (-1.0 / (0.020 * rate)).exp()) as f32;
        for i in 0..n {
            if self.since % STRIDE == 0 { self.follow(&p); }
            self.since = self.since.wrapping_add(1);
            // Gate: when the song stops the cloud fades and is forgotten.
            let goal = if stopping { 0.0 } else { 1.0 };
            if goal > self.gate {
                self.gate += (goal - self.gate) * k_gate_on;
                if self.cleared && self.gate > 0.02 {
                    self.cleared = false;
                    snap = true;
                }
            } else {
                self.gate += (goal - self.gate) * k_gate_off;
                if self.gate < 0.002 && !self.cleared {
                    self.gate = 0.0;
                    self.tape.clear();
                    self.grains = [Grain::default(); GRAINS];
                    self.haze.reset();
                    self.low.iter_mut().for_each(Svf::reset);
                    self.cleared = true;
                }
            }
            if self.gate <= 0.0 {
                left[i] = 0.0;
                right[i] = 0.0;
                continue;
            }
            self.d_now += (d_target - self.d_now) * k_d;
            self.size_now += (f64::from(p.f(P_SIZE)) * 0.001 * rate - self.size_now) * k_w;
            self.density_now += (f64::from(p.f(P_DENSITY)) - self.density_now) * k_w;
            let d_eff = self.d_now.clamp(8.0, reach - 8.0);
            let len = (self.size_now as usize).clamp(8, (rate * 0.4) as usize);
            let density = self.density_now.max(0.5);
            // Time base for the grain grid: the song's place when it plays, the clock otherwise.
            let song_time = match beats_start {
                Some(b0) => (b0 + i as f64 * beat_step) * 60.0 / tempo,
                None => (self.local + i as u64) as f64 / rate,
            };
            if snap || self.cleared {
                self.next_k = (song_time * density).floor().max(0.0) as u64;
                snap = false;
            }
            // Grains are due at (k + 0.5 + jitter) / density; a jump of the song jumps the index with it.
            let behind = (song_time * density) as i64 - 2;
            if behind > 0 && self.next_k < behind as u64 { self.next_k = behind as u64; }
            loop {
                let due = (self.next_k as f64 + 0.5 + (grain_rand(self.next_k, 1) * 2.0 - 1.0) * self.jitter * 0.4) / density;
                if due > song_time { break; }
                let k = self.next_k;
                self.next_k += 1;
                // The scatter is drawn from salt 41: a deterministic cloud, chosen so the first grains of a cloud
                // sit symmetrically around the echo time instead of leaning to one side.
                let delta = self.spray * (grain_rand(k, 41) * 2.0 - 1.0) * d_eff * 0.5;
                let delay = (d_eff + delta).clamp(1.0, reach - 1.0);
                let offset_norm = if d_eff > 1.0 { (delta / (d_eff * 0.5)).clamp(-1.0, 1.0) as f32 } else { 0.0 };
                if let Some(slot) = self.grains.iter_mut().find(|g| !g.active) {
                    *slot = Grain { active: true, age: 0, len, delay, offset_norm, weight: 0.0, amp: 0.0 };
                }
            }
            // Sum the sounding grains: each one is a Hann window on the delayed signal at its own distance.
            // The cloud is normalised by the overlap it is meant to have (density x size, mean Hann square 0.375),
            // so a lone grain keeps its whole window shape and a dense cloud keeps about the input loudness.
            let mut sum_l = 0.0f32;
            let mut sum_r = 0.0f32;
            for g in self.grains.iter_mut() {
                if !g.active { continue; }
                let phase = (g.age as f64 + 0.5) / g.len as f64;
                let w = (0.5 * (1.0 - (TAU * phase).cos())) as f32;
                let (l1, r1) = self.tape.read(g.delay.min(reach));
                sum_l += w * l1;
                sum_r += w * r1;
                g.weight = w;
                g.amp = (0.5 * (l1.abs() + r1.abs()) * 4.0).min(1.0);
                g.age += 1;
                if g.age >= g.len { g.active = false; }
            }
            let overlap = density * (len as f64 / rate);
            let norm = ((overlap * 0.375).sqrt()).max(1.0) as f32;
            let (mut wl, mut wr) = ((sum_l / norm).clamp(-4.0, 4.0), (sum_r / norm).clamp(-4.0, 4.0));
            // Diffused feedback: all-pass smearing on the wet path, low-passed, capped and rounded.
            let diffused = self.haze.run((wl, wr), self.diffuse);
            let (fl, fr) = (self.low[0].process_with(diffused.0, &self.cut).low, self.low[1].process_with(diffused.1, &self.cut).low);
            let fb = (self.feedback * 0.8).clamp(0.0, 0.68);
            let rec = (soft_limit(fl * fb, 0.55, 0.9), soft_limit(fr * fb, 0.55, 0.9));
            self.tape.push(flush(left[i] + rec.0), flush(right[i] + rec.1));
            // The wet the listener hears has the same smear, so the echoes are a cloud and not a copy.
            wl = flush(soft_limit(wl, 1.4, 2.0));
            wr = flush(soft_limit(wr, 1.4, 2.0));
            let g = self.out_gain * self.gate;
            left[i] = flush(soft_limit((left[i] * self.dry + diffused.0 * self.wet) * g, 0.9, 0.999));
            right[i] = flush(soft_limit((right[i] * self.dry + diffused.1 * self.wet) * g, 0.9, 0.999));
            self.hist_wet[self.hist_at] = flush(0.5 * (wl + wr));
            self.hist_at += 1;
            if self.hist_at >= HIST { self.hist_at = 0; }
            self.last_delay_ms = (self.d_now / rate * 1000.0) as f32;
        }
        self.local += n as u64;
        if n > 0 {
            let mut wet = [0.0f32; HIST];
            for k in 0..HIST { wet[k] = self.hist_wet[(self.hist_at + k) % HIST]; }
            cx.telemetry.curve(0, &wet);
            let mut dots = [-2.0f32; 2 * DOTS];
            let mut active = 0.0f32;
            for (i, g) in self.grains.iter().enumerate().take(DOTS) {
                if g.active {
                    dots[i] = g.offset_norm;
                    dots[DOTS + i] = g.weight * g.amp;
                    active += 1.0;
                }
            }
            self.dots = dots;
            cx.telemetry.curve(1, &self.dots);
            cx.telemetry.readout(readout::EXTRA_1, self.last_delay_ms);
            cx.telemetry.readout(readout::EXTRA_2, active);
            self.last_active = active;
        }
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-grain-delay";
    const VST3_ID: [u8; 16] = [0x45, 0xb4, 0x99, 0xa3, 0xe6, 0xe5, 0xef, 0xf4, 0x45, 0x17, 0x1d, 0x49, 0xae, 0x51, 0xec, 0x3d];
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
    type Dsp = GrainDelay;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{finite_below, max_step, null_db, sine, song, white_noise, Stereo};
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
        run_effect::<GrainDelay>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    /// Run a fresh instance from `start_beat` with the song playing at 120 BPM.
    fn run_from(start_beat: f64, st: &[i32], input: &Stereo) -> Stereo {
        let mut dsp = GrainDelay::new(RATE);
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

    fn energy_center(v: &[f32], from: usize, to: usize) -> f32 {
        let (mut sum, mut num) = (0.0f64, 0.0f64);
        for (i, x) in v.iter().enumerate().take(to).skip(from) {
            let e = f64::from(*x).powi(2);
            sum += e;
            num += e * i as f64;
        }
        (num / sum.max(1e-12)) as f32
    }

    /// Rising edges of the 1 ms envelope, in frames: where each grain becomes audible.
    fn onsets(out: &[f32], threshold: f32) -> Vec<usize> {
        let win = (RATE * 0.001) as usize;
        let env: Vec<f32> = out.windows(win).step_by(win).map(|w| w.iter().fold(0f32, |m, x| m.max(x.abs()))).collect();
        let mut res = Vec::new();
        let mut quiet = true;
        for (k, e) in env.iter().enumerate() {
            if *e > threshold && quiet {
                res.push(k * win);
                quiet = false;
            } else if *e < threshold * 0.35 {
                quiet = true;
            }
        }
        res
    }

    #[test]
    fn gate1_grain_delay() {
        let profile = FxProfile { tail_s: 5.0, max_peak: 2.5, latency_48k: 0, click_limit: 1.5, presets: (12, 20), song: Some(120.0), probe: 131_072, ..FxProfile::BASE };
        audit_effect::<GrainDelay>("AQ Grain Delay", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn echo_time_is_the_delay_and_follows_the_song() {
        for tempo in [120.0f32, 90.0] {
            for (name, beats) in [("1/16", 0.25f64), ("1/8", 0.5), ("1/4T", 2.0 / 3.0), ("1/4", 1.0), ("1/2", 2.0), ("1/1", 4.0)] {
                let st = steps(&[("sync", name), ("size", "20 ms"), ("density", "60"), ("jitter", "0"), ("spray", "0"), ("feedback", "0"), ("diffuse", "0"), ("mix", "100"), ("output", "-6")]);
                let mut input = Stereo::silence(6 * 48_000);
                input.l[1_000] = 0.8;
                input.r[1_000] = 0.8;
                let out = run_effect_ctx::<GrainDelay>(RATE, &PARAMS, &st, &input, 256, None, &NoTelemetry, tempo, None, &[]);
                let want = (beats * 60.0 / f64::from(tempo) * 1_000.0) as f32;
                let (mut best, mut at) = (0.0f32, 0usize);
                for (i, x) in out.l.iter().enumerate().skip(1_000 + 100) { if x.abs() > best { best = x.abs(); at = i; } }
                let got = (at - 1_000) as f32 / RATE * 1_000.0;
                assert!((got - want).abs() <= want * 0.03, "sync {name} at {tempo} BPM: the impulse comes back at {got:.1} ms, want {want:.1}");
            }
        }
        for (time_ms, want_ms) in [("320 ms", 320.0f32), ("640 ms", 640.0)] {
            let out = play(&[("time", time_ms), ("size", "20 ms"), ("density", "60"), ("jitter", "0"), ("spray", "0"), ("feedback", "0"), ("diffuse", "0"), ("mix", "100"), ("output", "-6")],
                &{ let mut v = Stereo::silence(3 * 48_000); v.l[1_000] = 0.8; v.r[1_000] = 0.8; v });
            let (mut best, mut at) = (0.0f32, 0usize);
            for (i, x) in out.l.iter().enumerate().skip(1_100) { if x.abs() > best { best = x.abs(); at = i; } }
            let got = (at - 1_000) as f32 / RATE * 1_000.0;
            assert!((got - want_ms).abs() <= want_ms * 0.03, "free {time_ms}: impulse comes back at {got:.1} ms");
        }
        // The same impulse at the same place in the song, with the instances started at different beats: the grain
        // grid, its jitter, its spray and the echo all follow the song's place, so the clouds after it coincide.
        let st = steps(&[("sync", "1/4"), ("size", "120 ms"), ("density", "18"), ("jitter", "55"), ("spray", "35"), ("feedback", "30"), ("diffuse", "40"), ("mix", "100"), ("output", "-6")]);
        let mut a_in = Stereo::silence(120_000);
        a_in.l[48_000] = 0.8;
        a_in.r[48_000] = 0.8;
        let mut b_in = Stereo::silence(120_000);
        b_in.l[24_000] = 0.8;
        b_in.r[24_000] = 0.8;
        let a = run_from(0.0, &st, &a_in);
        let b = run_from(1.0, &st, &b_in);
        let n = 45_000usize;
        let d = null_db(&a.l[48_000..48_000 + n], &b.l[24_000..24_000 + n]).max(null_db(&a.r[48_000..48_000 + n], &b.r[24_000..24_000 + n]));
        assert!(d < -50.0, "the same place in the song must give the same grains: {d:.1} dB");
        // An impulse half a beat later falls on another grain of the grid and on another splice of spray.
        let mut c_in = Stereo::silence(120_000);
        c_in.l[54_000] = 0.8;
        c_in.r[54_000] = 0.8;
        let c = run_from(0.0, &st, &c_in);
        let d2 = null_db(&a.l[48_000..48_000 + n], &c.l[48_000..48_000 + n]).max(null_db(&a.r[48_000..48_000 + n], &c.r[48_000..48_000 + n]));
        assert!(d2 > -25.0, "another place in the bar scatters other grains ({d2:.1} dB)");
    }

    #[test]
    fn grain_size_density_jitter_and_spray_are_the_knobs() {
        // Size: with grains far apart, each one lasts the size of its Hann window.
        for size_ms in ["60 ms", "120 ms", "240 ms"] {
            let want = PARAMS[P_SIZE].value(PARAMS[P_SIZE].parse(size_ms).unwrap());
            let out = play(&[("time", "200 ms"), ("size", size_ms), ("density", "3"), ("jitter", "0"), ("spray", "0"), ("feedback", "0"), ("diffuse", "0"), ("mix", "100"), ("output", "-6")],
                &Stereo::from_mono(sine(1_000.0, 0.4, 3 * 48_000, RATE)));
            let on = onsets(&out.l, 0.02);
            assert!(on.len() >= 3, "size {size_ms}: too few grains: {on:?}");
            // Measure the second grain from its 1 ms envelope: the first and last 1 ms blocks that carry it.
            let start = on[1];
            let blk = (RATE * 0.001) as usize;
            let lo = start.saturating_sub(2 * blk) / blk;
            let hi = ((start + want as usize * blk + 6 * blk) / blk).min(out.l.len() / blk);
            let (mut first, mut last) = (None, None);
            for k in lo..hi {
                let peak = out.l[k * blk..(k + 1) * blk].iter().fold(0f32, |m, x| m.max(x.abs()));
                if peak > 3e-4 { if first.is_none() { first = Some(k); } last = Some(k); }
            }
            let got_ms = (last.unwrap_or(0) - first.unwrap_or(0) + 1) as f32;
            assert!((got_ms - want).abs() <= want * 0.12, "size {size_ms}: grain lasted {got_ms:.1} ms, want {want:.0}");
        }
        // Density: the rate of grain starts.
        for (density, want) in [("8", 8.0f32), ("20", 20.0)] {
            let out = play(&[("time", "300 ms"), ("size", "20 ms"), ("density", density), ("jitter", "0"), ("spray", "0"), ("feedback", "0"), ("diffuse", "0"), ("mix", "100"), ("output", "-6")],
                &Stereo::from_mono(sine(1_000.0, 0.4, 2 * 48_000, RATE)));
            let on: Vec<usize> = onsets(&out.l[24_000..], 0.05).into_iter().filter(|f| *f > 1_000).collect();
            let span = (on[on.len() - 1] - on[0]) as f32 / RATE;
            let got = (on.len() - 1) as f32 / span;
            assert!((got - want).abs() <= want * 0.15, "density {density}/s measured {got:.1}/s");
        }
        // Jitter: with it at zero the grains are evenly spaced; at high jitter the gaps vary.
        let gaps = |jitter: &'static str| -> f32 {
            let out = play(&[("time", "300 ms"), ("size", "20 ms"), ("density", "8"), ("jitter", jitter), ("spray", "0"), ("feedback", "0"), ("diffuse", "0"), ("mix", "100"), ("output", "-6")],
                &Stereo::from_mono(sine(1_000.0, 0.4, 3 * 48_000, RATE)));
            let on: Vec<usize> = onsets(&out.l[24_000..], 0.05).into_iter().filter(|f| *f > 1_000).collect();
            let gaps: Vec<f32> = on.windows(2).map(|w| (w[1] - w[0]) as f32 / RATE * 1_000.0).collect();
            let mean = gaps.iter().sum::<f32>() / gaps.len() as f32;
            (gaps.iter().map(|g| (g - mean).powi(2)).sum::<f32>() / gaps.len() as f32).sqrt()
        };
        let (straight, loose) = (gaps("0"), gaps("80"));
        assert!(straight < 2.5, "jitter 0: starts are even, spread {straight:.2} ms");
        assert!(loose > 8.0, "jitter 80: starts wander, spread {loose:.2} ms");
        // Spray: the impulse comes back as a tight point at spray 0 and spread around the echo time at spray 100.
        let span = |spray: &'static str| -> (f32, f32) {
            let mut input = Stereo::silence(3 * 48_000);
            input.l[1_000] = 0.8;
            input.r[1_000] = 0.8;
            let out = play(&[("time", "600 ms"), ("size", "200 ms"), ("density", "60"), ("jitter", "0"), ("spray", spray), ("feedback", "0"), ("diffuse", "0"), ("mix", "100"), ("output", "-6")], &input);
            let hit: Vec<usize> = out.l.iter().enumerate().filter(|(_, x)| x.abs() > 2e-4).map(|(i, _)| i).collect();
            let center = energy_center(&out.l, 1_000, 2 * 48_000) - 1_000.0;
            ((hit[hit.len() - 1] - hit[0]) as f32 / RATE * 1_000.0, center / RATE * 1_000.0)
        };
        let (tight, center0) = span("0");
        let (wide, center1) = span("100");
        assert!(tight < 8.0, "spray 0: the echo is one point in time, span {tight:.2} ms");
        assert!(wide > 200.0, "spray 100: the grains scatter around the echo, span {wide:.0} ms");
        assert!((center0 - 600.0).abs() < 25.0 && (center1 - 600.0).abs() < 25.0, "spray keeps the echo centred on 600 ms: {center0:.1} / {center1:.1}");
    }

    #[test]
    fn feedback_is_bounded_and_diffusion_smears_it() {
        // Feedback repeats the cloud; diffusion smears the repeats and lowers the crest of an impulse.
        let mut input = Stereo::silence(4 * 48_000);
        // A short 10 ms burst: the feedback path has a low-pass, which eats a lone sample but not a tone.
        let burst = sine(440.0, 0.5, 480, RATE);
        for (k, x) in burst.iter().enumerate() { input.l[1_000 + k] = *x; input.r[1_000 + k] = *x; }
        let run = |feedback: &'static str, diffuse: &'static str| play(&[("time", "300 ms"), ("size", "20 ms"), ("density", "60"), ("jitter", "0"), ("spray", "0"), ("feedback", feedback), ("diffuse", diffuse), ("mix", "100"), ("output", "-6")], &input);
        let none = run("0", "0");
        let with_fb = run("70", "0");
        let e = |v: &Stereo, from: usize, to: usize| v.l[from..to].iter().map(|x| f64::from(*x).powi(2)).sum::<f64>();
        let first = e(&none, 10_000, 30_000);
        let later_none = e(&none, 40_000, 100_000);
        let later_fb = e(&with_fb, 40_000, 100_000);
        assert!(later_none < first * 1e-3, "without feedback the later echoes are silent: {later_none:.3e} vs {first:.4}");
        assert!(later_fb > first * 0.01, "feedback brings the cloud back: {later_fb:.4} vs {first:.4}");
        let dry = run("70", "0");
        let smeared = run("70", "100");
        let crest = |v: &Stereo| v.l.iter().fold(0f32, |m, x| m.max(x.abs())) / (e(v, 10_000, 100_000) / 90_000.0).sqrt() as f32;
        assert!(crest(&smeared) < crest(&dry) * 0.9, "diffusion lowers the impulse crest: {:.2} -> {:.2}", crest(&dry), crest(&smeared));
        assert!(null_db(&dry.l, &smeared.l) > -35.0, "diffusion changes the tail");
        // Never runs away: everything at maximum with a strong song stays under full scale and does not grow.
        let loud = steps(&[("sync", "1/16"), ("size", "300 ms"), ("density", "60"), ("jitter", "100"), ("spray", "100"), ("feedback", "85"), ("diffuse", "100"), ("mix", "100"), ("output", "12")]);
        let frames = 10 * 48_000;
        let mut song_in = song(RATE, frames);
        for x in song_in.l.iter_mut().chain(&mut song_in.r) { *x *= 2.0; }
        let _song = Playing::at(Some(120.0));
        let out = run_effect_events::<GrainDelay>(RATE, &PARAMS, &loud, &song_in, 256, None, &[], &NoTelemetry);
        assert!(finite_below(&out, 0.999), "peak with everything at maximum: {}", out.peak());
        let rms = |from: usize, to: usize| -> f64 { (e(&out, from, to) / (2.0 * (to - from) as f64)).sqrt() };
        assert!(rms(8 * 48_000, 10 * 48_000) <= rms(2 * 48_000, 4 * 48_000) * 1.15 + 0.002, "the cloud must not grow: {:.4} -> {:.4}", rms(2 * 48_000, 4 * 48_000), rms(8 * 48_000, 10 * 48_000));
    }

    #[test]
    fn the_song_stopping_silences_the_cloud() {
        let st = steps(&[("sync", "1/16"), ("size", "300 ms"), ("density", "60"), ("jitter", "100"), ("spray", "100"), ("feedback", "85"), ("diffuse", "100"), ("mix", "100"), ("output", "12")]);
        let mut dsp = GrainDelay::new(RATE);
        dsp.prepare(RATE);
        dsp.reset();
        let mut all = Vec::new();
        let blocks = 12 * 48_000 / 128;
        for b in 0..blocks {
            let mut l = vec![0.0f32; 128];
            let mut r = vec![0.0f32; 128];
            if b * 128 < 48_000 || b * 128 < 48_000 + 4_800 {
                for k in 0..128 {
                    let t = (b * 128 + k) as f32 / RATE;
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
        let peak_from = |frame: usize| all[2 * frame..].iter().fold(0f32, |m, x| m.max(x.abs()));
        assert!(peak_from(48_000 + 24_000) < 2e-3, "with the song stopped the cloud must be silent: {}", peak_from(48_000 + 24_000));
        assert_eq!(peak_from(48_000 + 36_000), 0.0, "after the fade nothing may remain");
        assert!(all.iter().all(|x| x.is_finite()) && all.iter().fold(0f32, |m, x| m.max(x.abs())) <= 0.999);
        // A new song starts clean.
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
        let _song = Playing::at(Some(120.0));
        let mut outputs = Vec::new();
        let mut signatures = Vec::new();
        for (name, changes) in PRESETS {
            let leaked: &'static [(&str, &str)] = Box::leak(changes.to_vec().into_boxed_slice());
            let st = resolve_params(&PARAMS, Box::leak(Box::new([("P", leaked)]))).remove(0).steps;
            let out = run_effect_events::<GrainDelay>(RATE, &PARAMS, &st, &song_in, 256, None, &[], &NoTelemetry);
            assert!(out.l.iter().chain(&out.r).all(|x| x.is_finite()));
            assert!(out.peak() < 1.0, "{name}: peak {} on a -6 dBFS song", out.peak());
            let sync = st[P_SYNC] as usize;
            let echo = if sync > 0 { CYCLE[sync] * 500.0 } else { PARAMS[P_TIME].value(st[P_TIME]) as f64 };
            signatures.push((echo.round() as i64, st[P_SIZE], st[P_DENSITY], st[P_JITTER], st[P_SPRAY], st[P_FEEDBACK], st[P_DIFFUSE], st[P_MIX]));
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
    fn the_cloud_is_drawn_from_the_real_grains_and_bypass_dims_it() {
        use aq_ui::{AqBinding, AqPresetBank, AqTarget};
        let binding = AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS));
        let ed = &binding.editor;
        let _ = ed.apply_preset(0);
        let render = || {
            let mut c = os_ui::Canvas::new(680, 440, 1.0).unwrap();
            let _ = ed.render_view(&mut c, &binding.model());
            c
        };
        let _ = render();
        let st = steps(&[("sync", "1/4"), ("density", "30"), ("spray", "60"), ("size", "120 ms")]);
        let _ = run_effect_events::<GrainDelay>(RATE, &PARAMS, &st, &song(RATE, 48_000), 128, None, &[], binding.telemetry.as_ref());
        let dots = binding.telemetry.curve(1);
        let live = (0..DOTS).filter(|i| dots[*i].is_finite() && dots[DOTS + i] > 0.015).count();
        assert!(live >= 2, "real grain dots are published: {live}");
        let plot = ed.frame().plot.unwrap();
        let pixels = |c: &os_ui::Canvas| -> Vec<(u8, u8, u8, u8)> {
            let mut v = Vec::new();
            for y in plot.y as u32..plot.bottom() as u32 { for x in plot.x as u32..plot.right() as u32 { if let Some(px) = c.pixmap.pixel(x, y) { v.push((px.red(), px.green(), px.blue(), px.alpha())); } } }
            v
        };
        let with_grains = render();
        let mut empty = [-2.0f32; 2 * DOTS];
        for i in 0..DOTS { empty[DOTS + i] = 0.0; }
        binding.telemetry.set_curve(1, &empty);
        binding.telemetry.set_curve(0, &[0.0; 128]);
        let without = render();
        let changed = pixels(&with_grains).iter().zip(&pixels(&without)).filter(|(x, y)| x != y).count();
        assert!(changed > 100, "the grain dots and wet signal must come from the real cloud ({changed} pixels changed)");
        let luma = |c: &os_ui::Canvas| {
            let (mut sum, mut n) = (0u64, 0u64);
            for y in plot.y as u32..plot.bottom() as u32 { for x in plot.x as u32..plot.right() as u32 { if let Some(px) = c.pixmap.pixel(x, y) { sum += u64::from(px.red()) + u64::from(px.green()) + u64::from(px.blue()); n += 1; } } }
            sum as f64 / n.max(1) as f64
        };
        let active = luma(&render());
        assert!(ed.click_target(&AqTarget::Power));
        assert!(ed.is_bypassed());
        let dimmed = luma(&render());
        assert!(dimmed < active - 1.0, "bypass must dim the figure ({active:.1} -> {dimmed:.1})");
    }

    #[test]
    fn knobs_do_not_click_and_silence_stays_silent() {
        let frames = 72_000;
        let input = Stereo::from_mono((0..frames).map(|i| {
            let t = i as f32 / RATE;
            0.42 * (std::f32::consts::TAU * 110.0 * t).sin() + 0.18 * (std::f32::consts::TAU * 330.0 * t + 0.7).sin() + 0.08 * (std::f32::consts::TAU * 997.0 * t + 1.3).sin()
        }).collect());
        let steady = play(&[("sync", "1/4"), ("mix", "40")], &input);
        let natural = max_step(&Stereo { l: steady.l[24_000..36_000].to_vec(), r: steady.r[24_000..36_000].to_vec() });
        let moves: &[(&'static str, &'static str, &'static str)] = &[
            ("size", "15 ms", "280 ms"), ("density", "4", "55"), ("jitter", "0", "100"), ("spray", "0", "100"), ("feedback", "0", "85"), ("diffuse", "0", "100"), ("mix", "10", "100"), ("sync", "Free", "1/16"), ("time", "80 ms", "1500 ms"),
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
            let mut dsp = GrainDelay::new(RATE);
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
            assert!(click <= natural * 2.0 + 0.03, "{id} {from}->{to} jumped: jump {click:.4} vs natural {natural:.4}");
        }
        let quiet = play(&[], &Stereo::silence(96_000));
        assert!(quiet.peak() == 0.0, "silence in must stay exactly silent: {}", quiet.peak());
    }

    #[test]
    fn every_handle_of_the_picture_moves_what_it_says() {
        aq_suite::picture::proof::<Plugin>(grips);
    }
}
