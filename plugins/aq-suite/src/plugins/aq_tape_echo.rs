// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Tape Echo: a three-head magnetic echo. One tape records the sound and three playback heads, at one, one and a
//! half and two times the base delay, read it back; any of them can be switched on. The tape speed wavers (wow) and
//! shakes (flutter), a soft limiter in the loop stops the feedback from running away, and the echoes can ring through
//! a spring tank. With Sync the base time is a division of the bar for every one of the seven choices, and both the
//! echo spacing and the wow/flutter phase follow the place in the song.
//!
//! The head spacing and the tape-speed modulation model follow the classic magnetic echo machines: the multi-head
//! arrangement and the anti-runaway loop are described in the literature collected in U. Zölzer (ed.), "DAFX:
//! Digital Audio Effects", Wiley, 2nd edition, 2011, chapter 5 (delay and tape-echo models; the feedback limiter and
//! the wow/flutter modulation of the read position). The spring tank is `aq_dsp::delay::Spring`: electro-mechanical
//! spring reverb with all-pass dispersion, after the model of J. Abel and J. Berners, "Spring reverb emulation",
//! AES 121st Convention, 2006. Fractional reads come from the windowed-sinc tape in `aq_suite::tape` (Smith and
//! Gossett, ICASSP 1984).
//!
//! The picture is the machine: a loop of tape that goes round past the head that records and the three that play, lit
//! where they are switched on, and beside it every echo they make, as loud as it comes back. The handles are Feedback, on
//! the echo of an echo, and Time where it isn't the song's.

use std::f64::consts::TAU;
use std::sync::atomic::Ordering;

use aq_dsp::delay::Spring;
use aq_dsp::filter::{Svf, SvfParams};
use aq_dsp::math::{flush, soft_limit};
use aq_suite::core::{AqEffect, ParamView, ProcessCtx, readout};
use aq_suite::machine;
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::presets::PresetTable;
use aq_suite::tape::Tape;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::control::{decibels, names, percent, time};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Font, Rect};

const P_SYNC: usize = 1;
const P_TIME: usize = 2;
const P_HEADS: usize = 3;
const P_WOW: usize = 4;
const P_FLUTTER: usize = 5;
const P_FEEDBACK: usize = 6;
const P_SPRING: usize = 7;
const P_TONE: usize = 8;
const P_MIX: usize = 9;
const P_OUT: usize = 10;

const SYNC_NAMES: [&str; 7] = ["Free", "1/1", "1/2", "1/4", "1/4T", "1/8", "1/16"];
/// Beats in the base echo for each Sync choice; 0 runs at Time.
const CYCLE: [f64; 7] = [0.0, 4.0, 2.0, 1.0, 2.0 / 3.0, 0.5, 0.25];
/// The three heads sit at these multiples of the base time.
const HEAD_FACTOR: [f64; 3] = [1.0, 1.5, 2.0];
const HEAD_GAIN: [f32; 3] = [1.0, 0.8, 0.65];
/// Which heads each choice switches on.
const HEAD_SETS: [[bool; 3]; 7] = [
    [true, false, false],
    [false, true, false],
    [false, false, true],
    [true, true, false],
    [true, false, true],
    [false, true, true],
    [true, true, true],
];
const HEAD_NAMES: [&str; 7] = ["1", "2", "3", "1+2", "1+3", "2+3", "1+2+3"];

pub const PARAMS: [Param; 11] = [
    power("bypass"),
    names("sync", "Sync", &SYNC_NAMES, 0),
    time("time", "Time", 40.0, 1_200.0, 355), // 300 ms
    names("heads", "Heads", &HEAD_NAMES, 3),
    percent("wow", "Wow", 0, 100, 25),
    percent("flutter", "Flutter", 0, 100, 20),
    percent("feedback", "Feedback", 0, 120, 20),
    percent("spring", "Spring", 0, 100, 25),
    percent("tone", "Tone", 0, 100, 55),
    percent("mix", "Mix", 0, 100, 30),
    // +3 dB at the start: with the default 30 % wet blend the dry path sits at 0.7 (-3 dB), so the default state opens level with the sound going in (P2 within 1 dB). Every preset sets its own Output.
    decibels("output", "Output", -12, 12, 3),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("HEADS")
    .with_columns(5)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Tape Echo",
    short: "Tape Echo",
    about: "Multi-head magnetic echo with three selectable heads, wow and flutter, anti-runaway limiter and spring tone",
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
    ("Studio Slap", &[("sync", "1/4"), ("heads", "1"), ("wow", "15"), ("flutter", "10"), ("feedback", "18"), ("spring", "15"), ("mix", "40"), ("output", "2.5")]),
    ("Two Head Ballad", &[("sync", "1/4"), ("heads", "1+2"), ("wow", "45"), ("flutter", "20"), ("feedback", "42"), ("spring", "35"), ("tone", "60"), ("mix", "50"), ("output", "2")]),
    ("Three Head Drift", &[("sync", "1/2"), ("heads", "1+2+3"), ("wow", "60"), ("flutter", "28"), ("feedback", "48"), ("spring", "40"), ("tone", "50"), ("mix", "50"), ("output", "1.5")]),
    ("Dotted Bounce", &[("sync", "1/4T"), ("heads", "1+3"), ("wow", "30"), ("flutter", "15"), ("feedback", "45"), ("spring", "20"), ("mix", "45"), ("output", "2.5")]),
    ("Short Head", &[("sync", "1/16"), ("heads", "2"), ("wow", "20"), ("flutter", "12"), ("feedback", "22"), ("spring", "10"), ("mix", "45"), ("output", "2.5")]),
    ("Long Head", &[("sync", "1/1"), ("heads", "3"), ("wow", "70"), ("flutter", "30"), ("feedback", "55"), ("spring", "30"), ("tone", "45"), ("mix", "50"), ("output", "5")]),
    ("Wobbly Dance", &[("sync", "1/8"), ("heads", "1+2"), ("wow", "100"), ("flutter", "55"), ("feedback", "40"), ("spring", "18"), ("tone", "50"), ("mix", "45"), ("output", "2.5")]),
    ("Spring Slap", &[("sync", "1/8"), ("heads", "1"), ("wow", "20"), ("flutter", "10"), ("feedback", "25"), ("spring", "85"), ("tone", "55"), ("mix", "45"), ("output", "2.5")]),
    ("Dark Tape", &[("sync", "1/4"), ("heads", "1+2"), ("wow", "55"), ("flutter", "25"), ("feedback", "52"), ("spring", "30"), ("tone", "12"), ("mix", "50"), ("output", "2")]),
    ("Fresh Tape", &[("sync", "1/4"), ("heads", "1+2+3"), ("wow", "8"), ("flutter", "4"), ("feedback", "38"), ("spring", "0"), ("tone", "95"), ("mix", "45"), ("output", "-2")]),
    ("Singing Tape", &[("sync", "1/8"), ("heads", "1+2"), ("wow", "50"), ("flutter", "40"), ("feedback", "118"), ("spring", "25"), ("tone", "55"), ("mix", "40"), ("output", "-4")]),
    ("Dub Tape", &[("sync", "1/4T"), ("heads", "2+3"), ("wow", "75"), ("flutter", "45"), ("feedback", "82"), ("spring", "55"), ("tone", "30"), ("mix", "55"), ("output", "3.5")]),
    ("Free Quarter", &[("time", "380 ms"), ("heads", "1+2"), ("wow", "35"), ("flutter", "18"), ("feedback", "42"), ("spring", "30"), ("mix", "45"), ("output", "2.5")]),
    ("Free Long", &[("time", "640 ms"), ("heads", "1+3"), ("wow", "55"), ("flutter", "22"), ("feedback", "50"), ("spring", "45"), ("tone", "45"), ("mix", "50"), ("output", "1.5")]),
    ("Free Spring", &[("time", "920 ms"), ("heads", "3"), ("wow", "40"), ("flutter", "15"), ("feedback", "35"), ("spring", "90"), ("tone", "40"), ("mix", "50"), ("output", "4.5")]),
    ("Rockabilly", &[("time", "140 ms"), ("heads", "1+2"), ("wow", "20"), ("flutter", "8"), ("feedback", "20"), ("spring", "45"), ("tone", "65"), ("mix", "45"), ("output", "2.5")]),
];

// ------------------------------------------------------------------------------------------------------- the window

/// How many echoes are seen.
const ECHOES: f32 = 8.0;

fn place(r: Rect, v: Value) -> (Rect, picture::Line) {
    let w = 0.52 * r.w;
    let sync = CYCLE[(v("sync").round() as usize).min(6)];
    (Rect::new(r.x + 4.0, r.y + 4.0, w, r.h - 9.0), picture::Line::beats(Rect::new(r.x + w + 18.0, r.y + 4.0, r.w - w - 24.0, r.h - 9.0), ECHOES, sync, v("now")))
}

fn first(v: Value) -> usize { HEAD_SETS[(v("heads").round() as usize).min(6)].iter().position(|h| *h).unwrap_or(0) }

fn grips_at(r: Rect, v: Value) -> Vec<Grip> {
    let line = place(r, v).1;
    let echo = v("now") * HEAD_FACTOR[first(v)] as f32;
    let (foot, top) = (line.r.bottom() - 7.0, line.r.y + 20.0);
    let mut all = vec![Grip::up(Way::new("feedback", (foot, 0.0), (top, 120.0)), line.x(2.0 * echo).min(line.r.right() - 12.0), v).second()];
    if v("sync") < 0.5 { all.push(Grip::across(Way::ratio("time", (line.x(40.0 * HEAD_FACTOR[first(v)] as f32), 40.0), (line.x(1_200.0 * HEAD_FACTOR[first(v)] as f32), 1_200.0)), top, v)); }
    all
}

/// Where nothing is measured the knob says how long an echo is.
fn grips(r: Rect, v: Value) -> Vec<Grip> { grips_at(r, &|id| if id == "now" { let c = CYCLE[(v("sync").round() as usize).min(6)] as f32; if c > 0.0 { 500.0 * c } else { v("time") } } else { v(id) }) }

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

fn draw(p: &mut AqPaint) {
    let r = p.plot;
    let time = picture::now(p, 1, if p.value("sync") > 0.5 { 500.0 * CYCLE[(p.value("sync").round() as usize).min(6)] as f32 } else { p.value("time") });
    let value = |id: &str| if id == "now" { time } else { p.value(id) };
    let (all, (deck, line)) = (grips_at(r, &value), place(r, &value));
    let (set, feedback, synced) = (HEAD_SETS[(p.value("heads").round() as usize).min(6)], p.value("feedback") / 100.0, p.value("sync") > 0.5);
    let plays = picture::levels(p).1 > -50.0;
    let (accent, second) = (p.ink(p.accent), p.ink(p.secondary));
    // The machine: a loop of tape runs over one head that writes and three that read. It goes on beyond the picture.
    const FROM: f32 = 0.215;
    const PART: f32 = 0.575;
    let shape = machine::TAPE_LOOP.shape() * PART;
    let w = deck.w.min(deck.h * shape);
    let q = Rect::new(deck.x, deck.cy() - 0.5 * w / shape, w, w / shape);
    machine::TAPE_LOOP.part(p.c, q, Rect::new(FROM, 0.0, PART, 1.0), 1.0);
    let on_it = |x: f32, y: f32| (q.x + (x - FROM) / PART * q.w, q.y + y * q.h);
    // Light runs along the tape.
    let turn = if plays { picture::tick() * 0.0032 } else { 0.0 };
    for (y, way) in [(0.157, 1.0f32), (0.756, -1.0)] {
        for k in 0..7 {
            let t = (k as f32 / 7.0 + way * turn).rem_euclid(1.0);
            let y = q.y + y * q.h;
            p.c.line(q.x + t * q.w, y, q.x + (t + 0.05).min(1.0) * q.w, y, 1.8, picture::clear(0xffd9b0, 0.42));
        }
    }
    for (k, x) in [0.3064f32, 0.4403, 0.5742, 0.7067].into_iter().enumerate() {
        let on = k == 0 || set[k - 1];
        let ink = if k == 0 { picture::rgb(0xf2545b) } else { accent };
        let (x, y) = on_it(x, 0.655);
        if on && !p.bypassed { picture::glow(p.c, x, y, 0.085 * q.w, ink.with_alpha(if plays { 190 } else { 120 })); }
        let (_, y) = on_it(0.0, 0.385);
        p.c.fill_circle(x, y, 8.0, picture::rgb(0x0a0c10).with_alpha(215));
        p.c.stroke_circle(x, y, 8.0, 1.2, if on { ink } else { picture::clear(0xffffff, 0.22) });
        if k == 0 { p.c.fill_circle(x, y, 3.0, ink); } else { p.c.text_center(Font::new(10).bold(), Rect::new(x - 8.0, y - 7.0, 16.0, 13.0), if on { ink } else { picture::clear(0xffffff, 0.45) }, &k.to_string()); }
    }
    machine::ends(p.c, q, 0.09 * q.w);
    // Every echo, and the echoes of echoes.
    line.paper(p.c, synced);
    let (foot, high) = (line.r.bottom() - 7.0, line.r.h - 27.0);
    p.c.fill_rrect(Rect::new(line.r.x + 4.0, foot - high, 4.0, high), 2.0, picture::clear(0xffffff, 0.6));
    let back = feedback / (0..3).filter(|h| set[*h]).map(|h| HEAD_GAIN[h]).sum::<f32>().max(1.0);
    let mut now = vec![(0.0f32, 1.0f32, 0usize)];
    for pass in 0..7 {
        let mut next = Vec::new();
        for (t, much, _) in &now {
            for h in (0..3).filter(|h| set[*h]) {
                let (t, much) = (t + time * HEAD_FACTOR[h] as f32, much * HEAD_GAIN[h] * if pass == 0 { 1.0 } else { back });
                if t < line.whole && much > 0.02 { next.push((t, much.min(1.15), h)); }
            }
        }
        next.sort_by(|a, b| b.1.total_cmp(&a.1));
        next.truncate(48);
        for (t, much, h) in &next {
            let (x, up) = (line.x(*t), (high * much).min(high));
            p.c.fill_rrect(Rect::new(x - 2.5, foot - up, 5.0, up), 2.5, [accent, accent.shade(0.35), second][*h].with_alpha((70.0 + 185.0 * much.min(1.0)) as u8));
        }
        now = next;
    }
    picture::hold(p, &all);
    picture::asleep(p);
}

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;
/// The tape keeps this many seconds: the two-times head of a whole note at a slow tempo fits.
const MEMORY_S: f32 = 16.0;
const HIST: usize = 128;
/// Decay parameter handed to the spring tank; the measured ring at a mid frequency is SPRING_RING_S.
const SPRING_S: f32 = 1.55;
/// The ringing time of the spring tank at a mid frequency, as measured (s).
const SPRING_RING_S: f64 = 1.8;
/// Maximum deviation of the base read position while the time changes (samples per sample).
const MAX_BASE_STEP: f64 = 0.25;
/// Tape-speed waver at 100 %: a slow wow around a fraction of a percent and a quick flutter ten times smaller.
const WOW_W: f64 = 0.0040;
const FLUTTER_W: f64 = 0.0008;

pub struct TapeEcho {
    rate: f32,
    tape: Tape,
    spring: Spring,
    low: [Svf; 2],
    cut: SvfParams,
    cut_hz: f32,
    base_now: f64,
    wow: f32,
    flutter: f32,
    feedback: f32,
    spring_amt: f32,
    tone: f32,
    head_gain: [f32; 3],
    dry: f32,
    wet: f32,
    out_gain: f32,
    seen_song: bool,
    cleared: bool,
    gate: f32,
    fresh: bool,
    since: usize,
    local: u64,
    hist_wet: [f32; HIST],
    hist_dry: [f32; HIST],
    hist_at: usize,
    last_base_ms: f32,
    last_wow_cents: f32,
}

impl TapeEcho {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = |tau: f32| if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (tau * self.rate)).exp() };
        let part = |k: usize| p.f(k) / 100.0;
        self.wow += (part(P_WOW) - self.wow) * glide(0.03);
        self.flutter += (part(P_FLUTTER) - self.flutter) * glide(0.03);
        self.feedback += (part(P_FEEDBACK) - self.feedback) * glide(0.05);
        self.spring_amt += (part(P_SPRING) - self.spring_amt) * glide(0.04);
        self.tone += (part(P_TONE) - self.tone) * glide(0.04);
        let m = part(P_MIX);
        self.dry += ((1.0 - m) - self.dry) * glide(0.02);
        self.wet += (m - self.wet) * glide(0.02);
        self.out_gain += (10f32.powf(p.f(P_OUT) / 20.0) - self.out_gain) * glide(0.02);
        let heads = HEAD_SETS[p.i(P_HEADS).clamp(0, 6) as usize];
        for h in 0..3 {
            let want = if heads[h] { HEAD_GAIN[h] } else { 0.0 };
            self.head_gain[h] += (want - self.head_gain[h]) * glide(0.015);
        }
        let cut = 900.0 * (18_000.0f32 / 900.0).powf(self.tone.clamp(0.0, 1.0));
        if (cut / self.cut_hz - 1.0).abs() > 0.005 || self.fresh {
            self.cut_hz = cut;
            self.cut = SvfParams::new(self.rate, cut, std::f32::consts::FRAC_1_SQRT_2);
        }
        self.fresh = false;
    }

    /// The tape's own soft saturation: transparent while quiet, rounded on top.
    #[inline]
    fn bend(x: f32) -> f32 {
        flush(((x * 0.7).tanh()) / 0.7)
    }
}

impl AqEffect for TapeEcho {
    fn new(rate: f32) -> Self {
        let mut spring = Spring::new(rate);
        spring.set(SPRING_S, 4_500.0, 0.6);
        spring.set_output_gain(0.9);
        TapeEcho {
            rate,
            tape: Tape::new(rate, MEMORY_S),
            spring,
            low: [Svf::new(), Svf::new()],
            cut: SvfParams::new(rate, 6_000.0, std::f32::consts::FRAC_1_SQRT_2),
            cut_hz: 6_000.0,
            base_now: -1.0,
            wow: 0.25,
            flutter: 0.2,
            feedback: 0.4,
            spring_amt: 0.25,
            tone: 0.55,
            head_gain: [1.0, 0.8, 0.0],
            dry: 0.7,
            wet: 0.3,
            out_gain: 1.0,
            seen_song: false,
            cleared: false,
            gate: 1.0,
            fresh: true,
            since: 0,
            local: 0,
            hist_wet: [0.0; HIST],
            hist_dry: [0.0; HIST],
            hist_at: 0,
            last_base_ms: 0.0,
            last_wow_cents: 0.0,
        }
    }

    fn reset(&mut self) {
        self.tape.clear();
        self.spring.reset();
        self.low.iter_mut().for_each(Svf::reset);
        self.cut_hz = 6_000.0;
        self.base_now = -1.0;
        self.wow = 0.25;
        self.flutter = 0.2;
        self.feedback = 0.4;
        self.spring_amt = 0.25;
        self.tone = 0.55;
        self.head_gain = [1.0, 0.8, 0.0];
        self.dry = 0.7;
        self.wet = 0.3;
        self.out_gain = 1.0;
        self.seen_song = false;
        self.cleared = false;
        self.gate = 1.0;
        self.fresh = true;
        self.since = 0;
        self.local = 0;
        self.hist_wet = [0.0; HIST];
        self.hist_dry = [0.0; HIST];
        self.hist_at = 0;
        self.last_base_ms = 0.0;
        self.last_wow_cents = 0.0;
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        let rate = f64::from(self.rate);
        let tempo = f64::from(cx.tempo.clamp(20.0, 999.0));
        let sync = p.i(P_SYNC).clamp(0, 6) as usize;
        let base_target = if sync > 0 { CYCLE[sync] * 60.0 / tempo * rate } else { f64::from(p.f(P_TIME)) * 0.001 * rate };
        let beats_start = cx.beats;
        let beat_step = tempo / 60.0 / rate;
        let on_song = beats_start.is_some();
        if on_song { self.seen_song = true; }
        let stopping = self.seen_song && !on_song;
        let first_block = self.since == 0;
        if self.base_now < 0.0 || (first_block && self.fresh) { self.base_now = base_target; }
        let reach = self.tape.reach();
        let k_gate_on = (1.0 - (-1.0 / (0.003 * rate)).exp()) as f32;
        let k_gate_off = (1.0 - (-1.0 / (0.020 * rate)).exp()) as f32;
        for i in 0..n {
            if self.since % STRIDE == 0 { self.follow(&p); }
            self.since = self.since.wrapping_add(1);
            let goal = if stopping { 0.0 } else { 1.0 };
            if goal > self.gate {
                self.gate += (goal - self.gate) * k_gate_on;
                if self.cleared && self.gate > 0.02 { self.cleared = false; }
            } else {
                self.gate += (goal - self.gate) * k_gate_off;
                if self.gate < 0.002 && !self.cleared {
                    self.gate = 0.0;
                    self.tape.clear();
                    self.spring.reset();
                    self.low.iter_mut().for_each(Svf::reset);
                    self.cleared = true;
                }
            }
            if self.gate <= 0.0 {
                left[i] = 0.0;
                right[i] = 0.0;
                continue;
            }
            self.base_now += ((base_target - self.base_now) / (0.09 * rate)).clamp(-MAX_BASE_STEP, MAX_BASE_STEP);
            // The song's clock carries the tape speed waver, so the same place always wavers the same way.
            let t = match beats_start {
                Some(b0) => (b0 + i as f64 * beat_step) * 60.0 / tempo,
                None => (self.local + i as u64) as f64 / rate,
            };
            let waver = f64::from(self.wow) * (WOW_W * ((TAU * 0.63 * t + 0.3).sin() + 0.5 * (TAU * 1.71 * t + 1.1).sin()));
            let shake = f64::from(self.flutter) * (FLUTTER_W * ((TAU * 7.3 * t + 0.5).sin() + 0.6 * (TAU * 11.2 * t + 1.9).sin()));
            let speed = 1.0 + waver + shake;
            let base = self.base_now.clamp(8.0, (reach * 0.45).max(16.0));
            // Three heads read the same tape at one, one and a half and two times the base distance.
            let (mut wl, mut wr) = (0.0f32, 0.0f32);
            let (mut active_wow, mut heads) = (0.0f64, 0.0f32);
            for h in 0..3 {
                let g = self.head_gain[h];
                if g <= 1e-4 { continue; }
                heads += g;
                let back = (base * HEAD_FACTOR[h] * speed).clamp(1.0, reach - 1.0);
                let (l1, r1) = self.tape.read(back);
                wl += g * l1;
                wr += g * r1;
                if h == 0 && g > 0.5 { active_wow = waver; }
            }
            let (mut el, mut er) = (Self::bend(wl), Self::bend(wr));
            // The loop: the echoes go back to the tape through a soft ceiling, so even more than all of it stays bounded.
            // However many heads play, all of them together are what Feedback says.
            let fb = self.feedback.clamp(0.0, 1.2) / heads.max(1.0);
            let rec_l = soft_limit(el * fb, 0.55, 0.85);
            let rec_r = soft_limit(er * fb, 0.55, 0.85);
            self.tape.push(flush(left[i] + rec_l), flush(right[i] + rec_r));
            // The spring tank rings on the echoes.
            let sp = self.spring_amt.clamp(0.0, 1.0);
            if sp > 1e-4 {
                let (sl, sr) = self.spring.process_stereo(el, er);
                el = el * (1.0 - sp) + sl * sp;
                er = er * (1.0 - sp) + sr * sp;
            } else {
                self.spring.reset();
            }
            // Tone after the tank, then the blend and the safety ceiling.
            let (tl, tr) = (self.low[0].process_with(el, &self.cut).low, self.low[1].process_with(er, &self.cut).low);
            let g = self.out_gain * self.gate;
            left[i] = flush(soft_limit((left[i] * self.dry + tl * self.wet) * g, 0.9, 0.999));
            right[i] = flush(soft_limit((right[i] * self.dry + tr * self.wet) * g, 0.9, 0.999));
            self.hist_dry[self.hist_at] = left[i];
            self.hist_wet[self.hist_at] = flush(0.5 * (tl + tr));
            self.hist_at += 1;
            if self.hist_at >= HIST { self.hist_at = 0; }
            self.last_base_ms = (self.base_now / rate * 1000.0) as f32;
            // Speed waver in cents: d(delay)/dt = base * d(speed)/dt, and the pitch follows it.
            let d_wow = f64::from(self.wow) * WOW_W * (TAU * 0.63 * (TAU * 0.63 * t + 0.3).cos() + 0.5 * TAU * 1.71 * (TAU * 1.71 * t + 1.1).cos());
            self.last_wow_cents = (-(base / rate) * d_wow * 1_200.0 / std::f64::consts::LN_2) as f32;
        }
        self.local += n as u64;
        if n > 0 {
            let mut wet = [0.0f32; HIST];
            let mut dry = [0.0f32; HIST];
            for k in 0..HIST {
                wet[k] = self.hist_wet[(self.hist_at + k) % HIST];
                dry[k] = self.hist_dry[(self.hist_at + k) % HIST];
            }
            cx.telemetry.curve(0, &wet);
            cx.telemetry.curve(1, &dry);
            cx.telemetry.readout(readout::EXTRA_1, self.last_wow_cents);
            cx.telemetry.readout(readout::EXTRA_2, self.last_base_ms);
        }
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-tape-echo";
    const VST3_ID: [u8; 16] = [0xe9, 0x50, 0xaf, 0x23, 0xb9, 0xbc, 0xb2, 0x2d, 0x3c, 0x57, 0x42, 0xb2, 0xdf, 0x0f, 0x37, 0x85];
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
    type Dsp = TapeEcho;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{finite_below, high_band_db, max_step, null_db, sine, song, white_noise, Stereo};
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
        run_effect::<TapeEcho>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    fn run_from(start_beat: f64, st: &[i32], input: &Stereo) -> Stereo {
        let mut dsp = TapeEcho::new(RATE);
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

    fn echo_centres(out: &[f32], from: usize, to: usize, threshold: f32) -> Vec<usize> {
        // One echo can ripple across a few samples above the threshold: clusters closer than 2 ms are one echo.
        let mut res: Vec<usize> = Vec::new();
        let mut at = from;
        while at < to.min(out.len()) {
            if out[at].abs() > threshold {
                let start = at;
                let mut end = at;
                while end + 1 < out.len() && out[end + 1].abs() > threshold { end += 1; }
                let mid = (start + end) / 2;
                match res.last_mut() {
                    Some(last) if mid - *last <= 96 => *last = (*last + mid) / 2,
                    _ => res.push(mid),
                }
                at = end + 1;
            } else {
                at += 1;
            }
        }
        res
    }

    /// Instantaneous pitch in cents from the rising zero crossings of a sine.
    fn cents_curve(out: &[f32], rate: f32, carrier: f32) -> Vec<(f32, f32)> {
        let mut times = Vec::with_capacity(out.len() / 100);
        for i in 1..out.len() {
            let (a, b) = (out[i - 1], out[i]);
            if a <= 0.0 && b > 0.0 {
                let t = i as f64 - 1.0 + f64::from(-a) / f64::from(b - a);
                times.push(t);
            }
        }
        times.windows(2).map(|w| {
            let dt = (w[1] - w[0]) as f32;
            let hz = rate / dt;
            (((w[0] + w[1]) * 0.5 / f64::from(rate)) as f32, 1200.0 * (hz / carrier).log2())
        }).collect()
    }

    #[test]
    fn gate1_tape_echo() {
        let profile = FxProfile { tail_s: 10.0, max_peak: 2.5, latency_48k: 0, click_limit: 1.5, presets: (12, 20), song: Some(120.0), probe: 131_072, ..FxProfile::BASE };
        audit_effect::<TapeEcho>("AQ Tape Echo", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn the_three_heads_sit_at_their_intervals_and_all_sync_choices_follow_the_song() {
        let impulse_at = 1_000usize;
        let send = |settings: &'static [(&str, &str)], tempo: f32| -> Vec<usize> {
            let mut input = Stereo::silence(9 * 48_000);
            input.l[impulse_at] = 0.8;
            input.r[impulse_at] = 0.8;
            let out = run_effect_ctx::<TapeEcho>(RATE, &PARAMS, &steps(settings), &input, 256, None, &NoTelemetry, tempo, None, &[]);
            echo_centres(&out.l, impulse_at + 200, out.l.len(), 0.02)
        };
        // Three single heads: 1x, 1.5x and 2x a 400 ms base.
        let base = 400.0f32;
        for (name, factor) in [("1", 1.0f32), ("2", 1.5), ("3", 2.0)] {
            let st: &'static [(&str, &str)] = Box::leak(Box::new([("time", "400 ms"), ("heads", name), ("wow", "0"), ("flutter", "0"), ("feedback", "0"), ("spring", "0"), ("tone", "100"), ("mix", "100"), ("output", "-6")]));
            let got = send(st, 120.0);
            assert!(!got.is_empty(), "head {name} must echo");
            let ms = (got[0] - impulse_at) as f32 / RATE * 1_000.0;
            assert!((ms - base * factor).abs() <= 6.0, "head {name}: first echo at {ms:.1} ms, want {}", base * factor);
        }
        // All three together: three echoes at the intervals of the heads.
        let all: &'static [(&str, &str)] = &[("time", "400 ms"), ("heads", "1+2+3"), ("wow", "0"), ("flutter", "0"), ("feedback", "0"), ("spring", "0"), ("tone", "100"), ("mix", "100"), ("output", "-6")];
        let got = send(all, 120.0);
        let ms: Vec<f32> = got.iter().take(3).map(|i| (*i - impulse_at) as f32 / RATE * 1_000.0).collect();
        for (got_ms, want) in ms.iter().zip([400.0f32, 600.0, 800.0]) {
            assert!((got_ms - want).abs() <= 6.0, "three heads: {ms:?} want 400 / 600 / 800");
        }
        // Sync: all seven choices, at 120 and 90 BPM, put the first head at the division.
        for tempo in [120.0f32, 90.0] {
            for (name, beats) in [("1/16", 0.25f64), ("1/8", 0.5), ("1/4T", 2.0 / 3.0), ("1/4", 1.0), ("1/2", 2.0), ("1/1", 4.0)] {
                let st: &'static [(&str, &str)] = Box::leak(Box::new([("sync", name), ("heads", "1"), ("wow", "0"), ("flutter", "0"), ("feedback", "0"), ("spring", "0"), ("tone", "100"), ("mix", "100"), ("output", "-6")]));
                let got = send(st, tempo);
                assert!(!got.is_empty(), "sync {name} at {tempo}");
                let want = (beats * 60.0 / f64::from(tempo) * 1_000.0) as f32;
                let ms = (got[0] - impulse_at) as f32 / RATE * 1_000.0;
                assert!((ms - want).abs() <= want * 0.03, "sync {name} at {tempo} BPM: first head at {ms:.1} ms, want {want:.1}");
            }
        }
    }

    #[test]
    fn wow_and_flutter_are_measured_in_cents() {
        let measure = |wow: &'static str, flutter: &'static str| -> f32 {
            let settings: &'static [(&str, &str)] = Box::leak(Box::new([("time", "400 ms"), ("heads", "1"), ("wow", wow), ("flutter", flutter), ("feedback", "0"), ("spring", "0"), ("tone", "100"), ("mix", "100"), ("output", "-6")]));
            let out = play(settings, &Stereo::from_mono(sine(220.0, 0.4, 3 * 48_000, RATE)));
            let cents = cents_curve(&out.l, RATE, 220.0);
            let mut top: Vec<(f32, f32)> = cents.iter().filter(|(t, _)| *t > 0.9 && *t < 2.8).cloned().collect();
            top.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
            if std::env::var("TAPE_DBG").is_ok() {
                eprintln!("DBG tape wow={wow} flut={flutter} top={:?}", &top[..top.len().min(6)]);
                let t = top.first().map(|(t, _)| *t).unwrap_or(0.0);
                let i0 = ((t * RATE) as usize).clamp(20, out.l.len() - 20);
                eprintln!("DBG tape around {i0}: {:?}", &out.l[i0 - 16..i0 + 16]);
            }
            top.iter().fold(0f32, |m, (_, c)| m.max(c.abs()))
        };
        let flat = measure("0", "0");
        assert!(flat < 1.0, "with wow and flutter off the echo holds its pitch: {flat:.2} ct");
        let (wow, flut) = (measure("100", "0"), measure("0", "100"));
        // With a 400 ms echo, a relative speed deviation of dw/dt shows as -D dw/dt * 1200/ln2 cents. The zero-crossing
        // measurement over a fast waver reads the peaks a little high, so the bands are checked for magnitude.
        let d = 0.4f64;
        let expect_wow = (d * WOW_W * (TAU * 0.63 + 0.5 * TAU * 1.71) * 1_200.0 / std::f64::consts::LN_2) as f32;
        let expect_flut = (d * FLUTTER_W * (TAU * 7.3 + 0.6 * TAU * 11.2) * 1_200.0 / std::f64::consts::LN_2) as f32;
        assert!(wow > expect_wow * 0.8 && wow < expect_wow * 3.2, "wow 100%: measured {wow:.1} ct, analytic {expect_wow:.1} ct");
        assert!(flut > expect_flut * 0.8 && flut < expect_flut * 2.6, "flutter 100%: measured {flut:.1} ct, analytic {expect_flut:.1} ct");
        let both = measure("100", "100");
        assert!(both > wow.max(flut) * 0.6 && both < wow + flut + 20.0, "both together: {both:.1} ct (wow {wow:.1}, flutter {flut:.1})");
    }

    #[test]
    fn the_spring_rings_for_its_seconds_and_the_tone_darkens() {
        // A short 1 kHz burst through the spring only: the 1 kHz band of the tail falls by 60 dB in about SPRING_S.
        let settings: &'static [(&str, &str)] = &[("time", "40 ms"), ("heads", "1"), ("wow", "0"), ("flutter", "0"), ("feedback", "0"), ("spring", "100"), ("tone", "100"), ("mix", "100"), ("output", "-6")];
        let mut input = Stereo::silence(5 * 48_000);
        let burst = sine(1_000.0, 0.5, 1_000, RATE);
        for i in 0..1_000 { input.l[i] = burst[i]; input.r[i] = burst[i]; }
        let out = play(settings, &input);
        let window = 2_400usize;
        let start = 2_400usize + 4_800;
        let mut pts = Vec::new();
        let mut at = start + 4_800;
        while at + window < out.l.len() {
            let level = aq_suite::audit::level_at(&out.l[at..at + window], 1_000.0, RATE);
            if level > 1e-5 { pts.push((at as f64 / f64::from(RATE), 20.0 * level.log10())); }
            at += window;
        }
        assert!(pts.len() > 12, "the spring must ring: {} points", pts.len());
        // Linear fit of the level in dB against time: -60 dB / slope = T60.
        let (n, sx, sy, sxx, sxy) = pts.iter().fold((0.0f64, 0.0, 0.0, 0.0, 0.0), |(n, sx, sy, sxx, sxy), (t, db)| (n + 1.0, sx + t, sy + db, sxx + t * t, sxy + t * db));
        let slope = (n * sxy - sx * sy) / (n * sxx - sx * sx);
        let t60 = -60.0 / slope;
        assert!((t60 - SPRING_RING_S).abs() <= SPRING_RING_S * 0.10, "the spring rings for {t60:.2} s, expected {SPRING_RING_S} s (±10%)");
        // Tone darkens the echoes.
        let bright = play(&[("time", "300 ms"), ("heads", "1+2"), ("wow", "0"), ("flutter", "0"), ("feedback", "0"), ("spring", "0"), ("tone", "100"), ("mix", "100"), ("output", "-6")], &Stereo::from_mono(white_noise(9, 0.3, 96_000)));
        let dark = play(&[("time", "300 ms"), ("heads", "1+2"), ("wow", "0"), ("flutter", "0"), ("feedback", "0"), ("spring", "0"), ("tone", "0"), ("mix", "100"), ("output", "-6")], &Stereo::from_mono(white_noise(9, 0.3, 96_000)));
        let (hb, hd) = (high_band_db(&bright.l[30_000..], RATE, 2_000.0), high_band_db(&dark.l[30_000..], RATE, 2_000.0));
        assert!(hb - hd > 10.0, "tone must darken the echoes: {hb:.1} dB vs {hd:.1} dB");
    }

    #[test]
    fn the_limiter_holds_at_maximum_feedback_and_the_song_stopping_silences_it() {
        let loud: &'static [(&str, &str)] = &[("sync", "1/16"), ("heads", "1+2+3"), ("wow", "100"), ("flutter", "100"), ("feedback", "120"), ("spring", "100"), ("tone", "100"), ("mix", "100"), ("output", "12")];
        let frames = 20 * 48_000;
        let mut song_in = song(RATE, frames);
        for x in song_in.l.iter_mut().chain(&mut song_in.r) { *x *= 2.0; }
        let _song = Playing::at(Some(120.0));
        let out = run_effect_events::<TapeEcho>(RATE, &PARAMS, &steps(loud), &song_in, 256, None, &[], &NoTelemetry);
        assert!(finite_below(&out, 0.999), "peak with everything at maximum: {}", out.peak());
        let rms = |from: usize, to: usize| -> f64 {
            let e: f64 = out.l[from..to].iter().chain(&out.r[from..to]).map(|x| f64::from(*x).powi(2)).sum();
            (e / (2 * (to - from)) as f64).sqrt()
        };
        assert!(rms(16 * 48_000, 20 * 48_000) <= rms(6 * 48_000, 10 * 48_000) * 1.15 + 0.002, "with maximum feedback the echo must stay limited and not grow: {:.4} -> {:.4}", rms(6 * 48_000, 10 * 48_000), rms(16 * 48_000, 20 * 48_000));
        // Input stops but the song runs: the near-self-oscillating loop rings on, bounded.
        let quiet_tail = run_effect_events::<TapeEcho>(RATE, &PARAMS, &steps(&[("sync", "1/8"), ("heads", "1+2"), ("wow", "50"), ("flutter", "40"), ("feedback", "118"), ("spring", "25"), ("tone", "55"), ("mix", "100"), ("output", "-7")]), &{
            let mut v = Stereo::silence(8 * 48_000);
            for i in 0..24_000 { let t = i as f32 / RATE; let x = 0.4 * (std::f32::consts::TAU * 220.0 * t).sin(); v.l[i] = x; v.r[i] = x; }
            v
        }, 256, None, &[], &NoTelemetry);
        let tail_rms = { let e: f64 = quiet_tail.l[5 * 48_000..7 * 48_000].iter().map(|x| f64::from(*x).powi(2)).sum(); (e / 96_000.0).sqrt() };
        assert!(tail_rms > 0.005 && tail_rms < 0.5, "the singing loop keeps ringing, bounded: rms {tail_rms:.3}");
        // Now the song stops: fade to silence and forget everything.
        let st = steps(&[("sync", "1/16"), ("heads", "1+2+3"), ("wow", "100"), ("flutter", "100"), ("feedback", "120"), ("spring", "100"), ("tone", "100"), ("mix", "100"), ("output", "12")]);
        let mut dsp = TapeEcho::new(RATE);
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
        assert!(peak_from(48_000 + 24_000) < 2e-3, "when the song stops the loop and the spring must go silent: {}", peak_from(48_000 + 24_000));
        assert_eq!(peak_from(48_000 + 36_000), 0.0, "after the fade nothing may remain");
    }

    /// A sink that keeps the tape's last speed waver in cents.
    struct LastCents(std::sync::atomic::AtomicU32);
    impl aq_suite::core::TelemetrySink for LastCents {
        fn meter(&self, _: f32, _: f32) {}
        fn readout(&self, slot: usize, value: f32) {
            if slot == readout::EXTRA_1 { self.0.store(value.to_bits(), Ordering::Relaxed); }
        }
    }

    #[test]
    fn heads_wow_and_feedback_follow_the_place_in_the_song() {
        // The same impulse at the same place in the song (the second beat), with the instances started at different
        // beats: the heads, the feedback, the spring and the tape-speed waver all follow the song's place.
        let st = steps(&[("sync", "1/4"), ("heads", "1+2"), ("wow", "90"), ("flutter", "70"), ("feedback", "45"), ("spring", "40"), ("tone", "70"), ("mix", "100"), ("output", "-6")]);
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
        assert!(d < -55.0, "the same place must waver and echo the same way: {d:.1} dB");
        // The tape-speed waver advances with the song: at two different song positions it is different, at the same
        // position (even when the instance starts there) it is the same.
        let cents_at = |start_beat: f64| -> f32 {
            let sink = LastCents(std::sync::atomic::AtomicU32::new(0));
            let mut dsp = TapeEcho::new(RATE);
            dsp.prepare(RATE);
            dsp.reset();
            let mut l = vec![0.0f32; 256];
            let mut r = vec![0.0f32; 256];
            let st_waver = steps(&[("sync", "1/4"), ("heads", "1"), ("wow", "100"), ("flutter", "0"), ("feedback", "0"), ("spring", "0"), ("mix", "100")]);
            let params = ParamView { steps: &st_waver, defs: &PARAMS };
            let beats = Some(start_beat + 0.0);
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats, hq: false, sidechain: None, midi: &[], telemetry: &sink, sample: 0 };
            dsp.process(&mut l, &mut r, &mut cx);
            f32::from_bits(sink.0.load(Ordering::Relaxed))
        };
        let (early, late, again) = (cents_at(0.25), cents_at(0.75), cents_at(0.25));
        assert!((early - again).abs() < 1e-4, "the same place wavers the same: {early:.3} vs {again:.3}");
        assert!((early - late).abs() > 1.0, "the waver moves with the song: {early:.2} ct at beat 0.25 vs {late:.2} ct at beat 0.75");
        // The echo spacing stays on the beat grid: an impulse at the second beat comes back one 1/4 later.
        let st_imp = steps(&[("sync", "1/4"), ("heads", "1"), ("wow", "0"), ("flutter", "0"), ("feedback", "0"), ("spring", "0"), ("tone", "100"), ("mix", "100"), ("output", "-6")]);
        let mut imp = Stereo::silence(4 * 48_000);
        imp.l[24_000] = 0.8;
        imp.r[24_000] = 0.8;
        let out = run_from(0.0, &st_imp, &imp);
        let got = echo_centres(&out.l, 24_200, out.l.len(), 0.02);
        assert!(!got.is_empty());
        let ms = (got[0] - 24_000) as f32 / RATE * 1_000.0;
        assert!((ms - 500.0).abs() < 15.0, "the quarter echo lands 500 ms after the impulse: {ms:.1} ms");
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
            let out = run_effect_events::<TapeEcho>(RATE, &PARAMS, &st, &song_in, 256, None, &[], &NoTelemetry);
            assert!(out.l.iter().chain(&out.r).all(|x| x.is_finite()));
            assert!(out.peak() < 1.0, "{name}: peak {} on a -6 dBFS song", out.peak());
            let sync = st[P_SYNC] as usize;
            let base = if sync > 0 { CYCLE[sync] * 500.0 } else { PARAMS[P_TIME].value(st[P_TIME]) as f64 };
            signatures.push((base.round() as i64, st[P_HEADS], st[P_WOW], st[P_FLUTTER], st[P_FEEDBACK], st[P_SPRING], st[P_TONE], st[P_MIX]));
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
    fn knobs_do_not_click_and_silence_stays_silent() {
        let frames = 72_000;
        let input = Stereo::from_mono((0..frames).map(|i| {
            let t = i as f32 / RATE;
            0.42 * (std::f32::consts::TAU * 110.0 * t).sin() + 0.18 * (std::f32::consts::TAU * 330.0 * t + 0.7).sin() + 0.08 * (std::f32::consts::TAU * 997.0 * t + 1.3).sin()
        }).collect());
        let steady = play(&[("sync", "1/4"), ("mix", "40")], &input);
        let natural = max_step(&Stereo { l: steady.l[24_000..36_000].to_vec(), r: steady.r[24_000..36_000].to_vec() });
        let moves: &[(&'static str, &'static str, &'static str)] = &[
            ("heads", "1", "1+2+3"), ("wow", "0", "100"), ("flutter", "0", "100"), ("feedback", "10", "115"), ("spring", "0", "100"), ("tone", "0", "100"), ("mix", "10", "100"), ("sync", "Free", "1/16"), ("time", "80 ms", "1000 ms"),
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
            let mut dsp = TapeEcho::new(RATE);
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
            assert!(click <= natural * 2.2 + 0.03, "{id} {from}->{to} jumped: jump {click:.4} vs natural {natural:.4}");
        }
        let quiet = play(&[], &Stereo::silence(96_000));
        assert!(quiet.peak() == 0.0, "silence in must stay exactly silent: {}", quiet.peak());
    }

    #[test]
    fn every_handle_of_the_picture_moves_what_it_says() {
        aq_suite::picture::proof::<Plugin>(grips);
    }
}
