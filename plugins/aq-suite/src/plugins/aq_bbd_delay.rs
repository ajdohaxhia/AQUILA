// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ BBD Delay: a dark bucket-brigade echo. The sound is compressed into the delay line, darkened by the limited
//! bandwidth of a bucket-brigade chain, written back with a bounded regeneration and expanded again on the way out;
//! an optional clock whine rides on the input, and Ping-Pong sends the first echo to the left and the next to the
//! right. With Sync the echo time is a division of the bar and follows the place in the song.
//!
//! The model follows the bucket-brigade device as a sampled analog delay: charge packets passed from bucket to bucket
//! at a clock rate, with the anti-alias low-pass at both ends and the noise and whine of the clock, described in
//! U. Zölzer (ed.), "DAFX: Digital Audio Effects", Wiley, 2nd edition, 2011, chapter 5 (analog delay and BBD models),
//! and in the classic companding practice (a compressor before the channel and a complementary expander after it:
//! see R. M. Dolby, "An audio noise reduction system", JAES 15(4), 1967, for the principle of complementary
//! compression/expansion). Fractional positions are read from the windowed-sinc tape in `aq_suite::tape` (Smith and
//! Gossett, ICASSP 1984). The clock noise is a deterministic function of the song's sample place, so the same place
//! sounds the same.
//!
//! The picture is the chain of buckets that hand the sound on, each as full as what it carries, and beside it the echoes:
//! the left above, the right below, darker every time. The handles are Feedback, on the second echo, and Time where it isn't
//! the song's.

use std::f64::consts::TAU;
use std::sync::atomic::Ordering;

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
use os_ui::{Rect};

const P_MODE: usize = 1;
const P_SYNC: usize = 2;
const P_TIME: usize = 3;
const P_TONE: usize = 4;
const P_COMP: usize = 5;
const P_CLOCK: usize = 6;
const P_FEEDBACK: usize = 7;
const P_MIX: usize = 8;
const P_OUT: usize = 9;

const SYNC_NAMES: [&str; 7] = ["Free", "1/1", "1/2", "1/4", "1/4T", "1/8", "1/16"];
/// Beats in an echo for each Sync choice; 0 runs at Time.
const CYCLE: [f64; 7] = [0.0, 4.0, 2.0, 1.0, 2.0 / 3.0, 0.5, 0.25];
const STEREO: i32 = 0;
const PING_PONG: i32 = 1;
const PING_NAMES: [&str; 2] = ["Stereo", "Ping-Pong"];

pub const PARAMS: [Param; 10] = [
    power("bypass"),
    names("mode", "Mode", &PING_NAMES, 1),
    names("sync", "Sync", &SYNC_NAMES, 0),
    time("time", "Time", 40.0, 900.0, 418), // 350 ms
    percent("tone", "Tone", 0, 100, 35),
    percent("compander", "Clean", 0, 100, 40),
    percent("clock", "Clock", 0, 100, 0),
    percent("feedback", "Feedback", 0, 80, 35),
    percent("mix", "Mix", 0, 100, 30),
    // +3 dB at the start: with the default 30 % wet blend the dry path sits at 0.7 (-3 dB), so the default state opens level with the sound going in (within 1 dB). Every preset sets its own Output.
    decibels("output", "Output", -12, 12, 3),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("BUCKETS")
    .with_columns(5)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ BBD Delay",
    short: "BBD Delay",
    about: "Dark bucket-brigade analog delay with optional clock noise, compander and ping-pong stereo output",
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
    ("Dark Quarter", &[("sync", "1/4"), ("tone", "35"), ("compander", "45"), ("feedback", "35"), ("mix", "40"), ("output", "4")]),
    ("Bucket Slap", &[("mode", "Stereo"), ("sync", "1/8"), ("tone", "30"), ("compander", "30"), ("feedback", "15"), ("mix", "45"), ("output", "2.5")]),
    ("Ping Pong Eighths", &[("sync", "1/8"), ("tone", "45"), ("compander", "50"), ("feedback", "52"), ("mix", "45"), ("output", "2.5")]),
    ("Dotted Bucket", &[("sync", "1/4T"), ("tone", "40"), ("compander", "45"), ("feedback", "48"), ("mix", "45"), ("output", "2.5")]),
    ("Clock Whine", &[("mode", "Stereo"), ("sync", "1/4"), ("tone", "55"), ("compander", "60"), ("clock", "80"), ("feedback", "30"), ("mix", "45"), ("output", "2")]),
    ("Long BBD", &[("sync", "1/2"), ("tone", "25"), ("compander", "55"), ("clock", "20"), ("feedback", "58"), ("mix", "50"), ("output", "4.5")]),
    ("Short Analog", &[("mode", "Stereo"), ("sync", "1/16"), ("tone", "30"), ("compander", "35"), ("feedback", "20"), ("mix", "45"), ("output", "2.5")]),
    ("Dub Bucket", &[("sync", "1/8"), ("tone", "20"), ("compander", "70"), ("clock", "35"), ("feedback", "78"), ("mix", "55"), ("output", "5.5")]),
    ("Cleaner BBD", &[("mode", "Stereo"), ("sync", "1/4"), ("tone", "80"), ("compander", "80"), ("feedback", "40"), ("mix", "45"), ("output", "-1")]),
    ("Triplet Ping", &[("sync", "1/4T"), ("mode", "Ping-Pong"), ("tone", "75"), ("compander", "70"), ("clock", "0"), ("feedback", "50"), ("mix", "50"), ("output", "4")]),
    ("Dirty Bucket", &[("mode", "Stereo"), ("sync", "1/4"), ("tone", "15"), ("compander", "20"), ("clock", "100"), ("feedback", "42"), ("mix", "45"), ("output", "2")]),
    ("Sixteenth Pong", &[("sync", "1/16"), ("tone", "50"), ("compander", "50"), ("feedback", "45"), ("mix", "45"), ("output", "2.5")]),
    ("Free Analog", &[("time", "420 ms"), ("tone", "35"), ("compander", "45"), ("feedback", "42"), ("mix", "45"), ("output", "2.5")]),
    ("Free Long Dark", &[("mode", "Stereo"), ("time", "680 ms"), ("tone", "20"), ("compander", "55"), ("clock", "25"), ("feedback", "52"), ("mix", "50"), ("output", "4.5")]),
    ("Whole Bar", &[("sync", "1/1"), ("tone", "30"), ("compander", "60"), ("clock", "10"), ("feedback", "55"), ("mix", "45"), ("output", "4")]),
    ("Clean Swing", &[("sync", "1/4"), ("tone", "40"), ("compander", "100"), ("clock", "40"), ("feedback", "46"), ("mix", "45"), ("output", "2")]),
];

// ------------------------------------------------------------------------------------------------------- the window

/// How many echoes are seen.
const ECHOES: f32 = 8.0;
/// Where the eight chips are on the board.
const CHIPS: [f32; 8] = [0.1160, 0.2285, 0.3388, 0.4498, 0.5601, 0.6705, 0.7822, 0.8904];

fn place(r: Rect, v: Value) -> (Rect, picture::Line) {
    let w = 0.50 * r.w;
    let sync = CYCLE[(v("sync").round() as usize).min(6)];
    (Rect::new(r.x + 4.0, r.y + 4.0, w, r.h - 9.0), picture::Line::beats(Rect::new(r.x + w + 18.0, r.y + 4.0, r.w - w - 24.0, r.h - 9.0), ECHOES, sync, v("now")))
}

fn grips_at(r: Rect, v: Value) -> Vec<Grip> {
    let line = place(r, v).1;
    let (mid, high) = (line.r.cy(), 0.5 * line.r.h - 16.0);
    // The second echo is on the other side when they go to and fro.
    let side = if v("mode") > 0.5 { 1.0 } else { -1.0 };
    let mut all = vec![Grip::up(Way::new("feedback", (mid + side * 8.0, 0.0), (mid + side * high, 80.0)), line.x(2.0 * v("now")).min(line.r.right() - 12.0), v).second()];
    if v("sync") < 0.5 { all.push(Grip::across(Way::ratio("time", (line.x(40.0), 40.0), (line.x(900.0), 900.0)), mid - high, v)); }
    all
}

fn grips(r: Rect, v: Value) -> Vec<Grip> { grips_at(r, &|id| if id == "now" { let c = CYCLE[(v("sync").round() as usize).min(6)] as f32; if c > 0.0 { 500.0 * c } else { v("time") } } else { v(id) }) }

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

fn draw(p: &mut AqPaint) {
    let r = p.plot;
    let time = picture::now(p, 1, if p.value("sync") > 0.5 { 500.0 * CYCLE[(p.value("sync").round() as usize).min(6)] as f32 } else { p.value("time") });
    let value = |id: &str| if id == "now" { time } else { p.value(id) };
    let (all, (chain, line)) = (grips_at(r, &value), place(r, &value));
    let (feedback, tone, ping, synced) = (p.value("feedback") / 100.0, p.value("tone") / 100.0, p.value("mode") > 0.5, p.value("sync") > 0.5);
    let plays = picture::levels(p).1 > -50.0;
    let (accent, second) = (p.ink(p.accent), p.ink(p.secondary));
    // The circuit: what goes from chip to chip lights them one after the other.
    let board = machine::CIRCUIT.within(chain, 0.0);
    machine::CIRCUIT.add(p.c, board, 1.0);
    let heard = p.telemetry.curve(0);
    let loud = |k: usize| heard[127 - (k * 16).min(127)].abs();
    let top = (0..CHIPS.len()).map(loud).filter(|v| v.is_finite()).fold(0.02f32, f32::max);
    for (k, x) in CHIPS.into_iter().enumerate() {
        let full = if loud(k).is_finite() && plays { (loud(k) / top).sqrt().clamp(0.0, 1.0) } else { 0.0 } * (1.0 - 0.25 * k as f32 / CHIPS.len() as f32);
        let chip = Rect::new(board.x + (x - 0.046) * board.w, board.y + 0.378 * board.h, 0.092 * board.w, 0.242 * board.h);
        let ink = accent.shade(-0.35 * (1.0 - tone) * k as f32 / CHIPS.len() as f32);
        picture::glow(p.c, chip.cx(), chip.cy(), 0.9 * chip.w, ink.with_alpha((120.0 * full) as u8));
        p.c.fill_rrect(chip, 2.0, ink.with_alpha((150.0 * full) as u8));
        // Two clocks that take turns.
        let on = plays && (k + (picture::tick() / 5.0) as usize) % 2 == 0;
        if on { picture::glow(p.c, chip.cx(), chip.bottom() + 0.06 * board.h, 7.0, second.with_alpha(120)); p.c.fill_circle(chip.cx(), chip.bottom() + 0.06 * board.h, 1.6, second); }
    }
    // The echoes.
    line.paper(p.c, synced);
    let (mid, high) = (line.r.cy(), 0.5 * line.r.h - 16.0);
    p.c.line(line.r.x + 4.0, mid, line.r.right() - 4.0, mid, 1.0, picture::clear(0xffffff, 0.18));
    p.c.fill_rrect(Rect::new(line.r.x + 4.0, mid - high, 4.0, 2.0 * high), 2.0, picture::clear(0xffffff, 0.6));
    let mut much = 1.0f32;
    for n in 1..40 {
        let t = time * n as f32;
        if t >= line.whole || much < 0.02 { break; }
        let ink = accent.shade(-0.10 * (1.2 - tone) * n as f32).with_alpha((80.0 + 175.0 * much) as u8);
        for (up, heard) in [(true, !ping || n % 2 == 1), (false, !ping || n % 2 == 0)] {
            let h = (high * much).max(3.0);
            if heard { p.c.fill_rrect(Rect::new(line.x(t) - 2.5, if up { mid - h } else { mid }, 5.0, h), 2.5, if up { ink } else { second.with_alpha(ink.a) }); }
        }
        much *= feedback;
    }
    picture::hold(p, &all);
    picture::asleep(p);
}

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;
const MEMORY_S: f32 = 10.0;
const HIST: usize = 128;
const MAX_TIME_STEP: f64 = 0.25;
/// Compander knee: the level at which the compressor starts to bend the signal into the line.
const COMP_KNEE: f32 = 0.22;

fn mix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// A deterministic noise sample in [-1, 1) for a position of the song.
fn noise_at(n: u64) -> f32 {
    ((mix64(n ^ 0x5eed) >> 40) as f32 / (1u64 << 23) as f32) - 1.0
}

pub struct BbdDelay {
    rate: f32,
    tape: Tape,
    /// The compander setting each tape sample was written with, so the expander inverts the right curve.
    comp_hist: Vec<f32>,
    comp_at: usize,
    low: [[Svf; 2]; 2],
    cut: [SvfParams; 2],
    cut_hz: f32,
    noise_bp: [Svf; 2],
    noise_bp_params: SvfParams,
    time_now: f64,
    tone: f32,
    comp: f32,
    clock: f32,
    feedback: f32,
    env: f32,
    dry: f32,
    wet: f32,
    out_gain: f32,
    seen_song: bool,
    cleared: bool,
    gate: f32,
    fresh: bool,
    since: usize,
    local: u64,
    hist_l: [f32; HIST],
    hist_r: [f32; HIST],
    hist_at: usize,
    last_delay_ms: f32,
    last_noise: f32,
}

impl BbdDelay {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = |tau: f32| if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (tau * self.rate)).exp() };
        let part = |k: usize| p.f(k) / 100.0;
        self.tone += (part(P_TONE) - self.tone) * glide(0.04);
        self.comp += (part(P_COMP) - self.comp) * glide(0.04);
        self.clock += (part(P_CLOCK) - self.clock) * glide(0.04);
        self.feedback += (part(P_FEEDBACK) - self.feedback) * glide(0.05);
        let m = part(P_MIX);
        self.dry += ((1.0 - m) - self.dry) * glide(0.02);
        self.wet += (m - self.wet) * glide(0.02);
        self.out_gain += (10f32.powf(p.f(P_OUT) / 20.0) - self.out_gain) * glide(0.02);
        // The bucket brigade is dark: 500 Hz at the bottom of the tone knob, 6.5 kHz at the top.
        let cut = 500.0 * (6_500.0f32 / 500.0).powf(self.tone.clamp(0.0, 1.0));
        if (cut / self.cut_hz - 1.0).abs() > 0.005 || self.fresh {
            self.cut_hz = cut;
            self.cut = [SvfParams::new(self.rate, cut, 0.62), SvfParams::new(self.rate, cut, 0.62)];
        }
        self.fresh = false;
    }

    /// The compressor into the line: with the compander off the sound passes as it is up to the bucket ceiling;
    /// further up it is squeezed by a smooth curve so a loud sound fits under that ceiling. Both the level and the
    /// knob are continuous, so turning it never clicks.
    #[inline]
    fn encode(x: f32, a: f32) -> f32 {
        let a = a.clamp(0.0, 1.0);
        let mag = x.abs();
        let y = mag / (1.0 + a * mag / COMP_KNEE);
        soft_limit(y.copysign(x), 0.30, 0.55)
    }

    /// The expander out of the line: the inverse of the encode curve, with the setting the sample was written with.
    #[inline]
    fn decode(y: f32, a: f32) -> f32 {
        let a = a.clamp(0.0, 1.0);
        let mag = y.abs();
        let denom = (1.0 - a * mag / COMP_KNEE).max(0.04);
        flush((mag / denom).copysign(y).clamp(-1.6, 1.6))
    }
}

impl AqEffect for BbdDelay {
    fn new(rate: f32) -> Self {
        BbdDelay {
            rate,
            tape: Tape::new(rate, MEMORY_S),
            comp_hist: vec![0.0; ((rate * MEMORY_S) as usize).next_power_of_two()],
            comp_at: 0,
            low: [[Svf::new(), Svf::new()], [Svf::new(), Svf::new()]],
            cut: [SvfParams::new(rate, 2_500.0, 0.62), SvfParams::new(rate, 2_500.0, 0.62)],
            cut_hz: 2_500.0,
            noise_bp: [Svf::new(), Svf::new()],
            noise_bp_params: SvfParams::new(rate, 3_200.0, 2.2),
            time_now: -1.0,
            tone: 0.35,
            comp: 0.4,
            clock: 0.0,
            feedback: 0.35,
            env: 0.0,
            dry: 0.7,
            wet: 0.3,
            out_gain: 1.0,
            seen_song: false,
            cleared: false,
            gate: 1.0,
            fresh: true,
            since: 0,
            local: 0,
            hist_l: [0.0; HIST],
            hist_r: [0.0; HIST],
            hist_at: 0,
            last_delay_ms: 0.0,
            last_noise: 0.0,
        }
    }

    fn reset(&mut self) {
        self.tape.clear();
        self.comp_hist.fill(0.0);
        self.comp_at = 0;
        self.low.iter_mut().flatten().for_each(Svf::reset);
        self.noise_bp.iter_mut().for_each(Svf::reset);
        self.cut_hz = 2_500.0;
        self.time_now = -1.0;
        self.tone = 0.35;
        self.comp = 0.4;
        self.clock = 0.0;
        self.feedback = 0.35;
        self.env = 0.0;
        self.dry = 0.7;
        self.wet = 0.3;
        self.out_gain = 1.0;
        self.seen_song = false;
        self.cleared = false;
        self.gate = 1.0;
        self.fresh = true;
        self.since = 0;
        self.local = 0;
        self.hist_l = [0.0; HIST];
        self.hist_r = [0.0; HIST];
        self.hist_at = 0;
        self.last_delay_ms = 0.0;
        self.last_noise = 0.0;
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        let rate = f64::from(self.rate);
        let tempo = f64::from(cx.tempo.clamp(20.0, 999.0));
        let ping = p.i(P_MODE) == PING_PONG;
        let sync = p.i(P_SYNC).clamp(0, 6) as usize;
        let d_target = if sync > 0 { CYCLE[sync] * 60.0 / tempo * rate } else { f64::from(p.f(P_TIME)) * 0.001 * rate };
        let beats_start = cx.beats;
        let beat_step = tempo / 60.0 / rate;
        let on_song = beats_start.is_some();
        if on_song { self.seen_song = true; }
        let stopping = self.seen_song && !on_song;
        let first_block = self.since == 0;
        if self.time_now < 0.0 || (first_block && self.fresh) { self.time_now = d_target; }
        let reach = self.tape.reach();
        let k_env_a = (1.0 - (-1.0 / (0.004 * rate)).exp()) as f32;
        let k_env_r = (1.0 - (-1.0 / (0.120 * rate)).exp()) as f32;
        let k_gate_on = (1.0 - (-1.0 / (0.003 * rate)).exp()) as f32;
        let k_gate_off = (1.0 - (-1.0 / (0.020 * rate)).exp()) as f32;
        let clock_hz = 2_600.0 + 1_800.0 * (1.0 - (d_target / (rate * 0.9)).clamp(0.0, 1.0) as f32);
        self.noise_bp_params = SvfParams::new(self.rate, clock_hz, 2.4);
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
                    self.low.iter_mut().flatten().for_each(Svf::reset);
                    self.noise_bp.iter_mut().for_each(Svf::reset);
                    self.env = 0.0;
                    self.cleared = true;
                }
            }
            if self.gate <= 0.0 {
                left[i] = 0.0;
                right[i] = 0.0;
                continue;
            }
            self.time_now += ((d_target - self.time_now) / (0.09 * rate)).clamp(-MAX_TIME_STEP, MAX_TIME_STEP);
            let d = self.time_now.clamp(8.0, reach - 8.0);
            let (xl, xr) = (left[i], right[i]);
            let loud = xl.abs().max(xr.abs());
            self.env += (loud - self.env) * if loud > self.env { k_env_a } else { k_env_r };
            // The song's sample place: the clock noise is the same every time the place is played.
            let place = match beats_start {
                Some(b0) => ((b0 * 60.0 / tempo * rate).round() as i64 + i as i64).max(0) as u64,
                None => self.local + i as u64,
            };
            // Encode into the line: mono for Ping-Pong, stereo otherwise.
            let (el, er) = if ping {
                // Ping-Pong: the sound enters the left side only; the regeneration moves it across.
                (Self::encode(0.5 * (xl + xr), self.comp), 0.0)
            } else {
                (Self::encode(xl, self.comp), Self::encode(xr, self.comp))
            };
            // Read the line at the echo time and expand with the compander setting the sample was written with.
            let n_hist = self.comp_hist.len();
            let d_idx = (d.round() as usize).min(n_hist - 1);
            let a_hist = self.comp_hist[(self.comp_at + n_hist - 1 - d_idx) % n_hist];
            let (raw_l, raw_r) = if ping {
                // The left tap is the input's echo; the right tap gets what the loop feeds across.
                let (l1, _) = self.tape.read(d);
                let (_, r1) = self.tape.read(d);
                (l1, r1)
            } else {
                self.tape.read(d)
            };
            let (dec_l, dec_r) = (Self::decode(raw_l, a_hist), Self::decode(raw_r, a_hist));
            // Dark bucket band: two low-pass poles on each side.
            let mut dl = self.low[0][0].process_with(dec_l, &self.cut[0]).low;
            let mut dr = self.low[0][1].process_with(dec_r, &self.cut[0]).low;
            dl = self.low[1][0].process_with(dl, &self.cut[1]).low;
            dr = self.low[1][1].process_with(dr, &self.cut[1]).low;
            let (wet_l, wet_r) = (dl, dr);
            // Clock whine and hiss, only while something is playing into the line; it rides on the output.
            let (noise_l, noise_r) = if self.clock > 1e-4 && self.env > 1e-5 {
                let n = noise_at(place);
                let bp = self.noise_bp[0].process_with(n, &self.noise_bp_params).band;
                let n2 = noise_at(place ^ 0x9e37);
                let bp2 = self.noise_bp[1].process_with(n2, &self.noise_bp_params).band;
                let amp = self.clock * (self.env * 4.0).min(1.0) * 0.06;
                (bp * amp, bp2 * amp)
            } else {
                self.noise_bp.iter_mut().for_each(Svf::reset);
                (0.0, 0.0)
            };
            self.last_noise = noise_l.abs().max(noise_r.abs());
            // Out of the line: the wet sound, with the clock beside it.
            let (ol, or) = (wet_l + noise_l, wet_r + noise_r);
            // Regeneration: in Ping-Pong it crosses from one side to the other, so the echoes alternate; the fed
            // sound is compressed again with the current setting, as the input was.
            let fb = (self.feedback * 0.85).clamp(0.0, 0.68);
            let (rec_l, rec_r) = if ping {
                // The left echo feeds the right side (written into the right channel), and the right echo comes back.
                (Self::encode(wet_r * fb, self.comp), Self::encode(wet_l * fb, self.comp))
            } else {
                (Self::encode(wet_l * fb, self.comp), Self::encode(wet_r * fb, self.comp))
            };
            self.comp_hist[self.comp_at] = self.comp;
            self.comp_at = (self.comp_at + 1) % n_hist;
            self.tape.push(flush(el + rec_l), flush(er + rec_r));
            let g = self.out_gain * self.gate;
            left[i] = flush(soft_limit((xl * self.dry + ol * self.wet) * g, 0.9, 0.999));
            right[i] = flush(soft_limit((xr * self.dry + or * self.wet) * g, 0.9, 0.999));
            self.hist_l[self.hist_at] = flush(ol);
            self.hist_r[self.hist_at] = flush(or);
            self.hist_at += 1;
            if self.hist_at >= HIST { self.hist_at = 0; }
            self.last_delay_ms = (self.time_now / rate * 1000.0) as f32;
        }
        self.local += n as u64;
        if n > 0 {
            let mut l = [0.0f32; HIST];
            let mut r = [0.0f32; HIST];
            for k in 0..HIST {
                l[k] = self.hist_l[(self.hist_at + k) % HIST];
                r[k] = self.hist_r[(self.hist_at + k) % HIST];
            }
            cx.telemetry.curve(0, &l);
            cx.telemetry.curve(1, &r);
            cx.telemetry.readout(readout::EXTRA_1, self.last_noise);
            cx.telemetry.readout(readout::EXTRA_2, self.last_delay_ms);
        }
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-bbd-delay";
    const VST3_ID: [u8; 16] = [0xbb, 0x2e, 0xe6, 0xb0, 0x31, 0x81, 0x71, 0x10, 0xa1, 0x5a, 0x11, 0xc1, 0xb3, 0x06, 0x12, 0x59];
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
    type Dsp = BbdDelay;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{finite_below, high_band_db, level_at, max_step, null_db, sine, song, white_noise, Stereo};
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
        run_effect::<BbdDelay>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    fn run_from(start_beat: f64, st: &[i32], input: &Stereo) -> Stereo {
        let mut dsp = BbdDelay::new(RATE);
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

    fn centroid(v: &[f32], from: usize, to: usize) -> f32 {
        let (mut s, mut n) = (0.0f64, 0.0f64);
        for (i, x) in v.iter().enumerate().take(to).skip(from) {
            let e = f64::from(*x).powi(2);
            s += e;
            n += e * i as f64;
        }
        (n / s.max(1e-12)) as f32
    }

    #[test]
    fn gate1_bbd_delay() {
        let profile = FxProfile { tail_s: 5.0, max_peak: 2.5, latency_48k: 0, click_limit: 1.5, presets: (12, 20), song: Some(120.0), probe: 131_072, ..FxProfile::BASE };
        audit_effect::<BbdDelay>("AQ BBD Delay", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn echo_time_is_the_delay_for_every_sync_choice_and_the_fixed_time() {
        let send = |settings: &'static [(&str, &str)], tempo: f32| -> f32 {
            let mut input = Stereo::silence(6 * 48_000);
            input.l[1_000] = 0.8;
            input.r[1_000] = 0.8;
            let out = run_effect_ctx::<BbdDelay>(RATE, &PARAMS, &steps(settings), &input, 256, None, &NoTelemetry, tempo, None, &[]);
            centroid(&out.l, 1_100, 1_000 + 5 * 48_000) - 1_000.0
        };
        for tempo in [120.0f32, 90.0] {
            for (name, beats) in [("1/16", 0.25f64), ("1/8", 0.5), ("1/4T", 2.0 / 3.0), ("1/4", 1.0), ("1/2", 2.0), ("1/1", 4.0)] {
                let st: &'static [(&str, &str)] = Box::leak(Box::new([("sync", name), ("mode", "Stereo"), ("compander", "0"), ("tone", "100"), ("feedback", "0"), ("mix", "100"), ("output", "-6")]));
                let got = send(st, tempo) / RATE * 1_000.0;
                let want = (beats * 60.0 / f64::from(tempo) * 1_000.0) as f32;
                assert!((got - want).abs() <= want * 0.05, "sync {name} at {tempo} BPM: echo centre {got:.1} ms, want {want:.1}");
            }
        }
        for (time_ms, want) in [("300 ms", 300.0f32), ("620 ms", 620.0)] {
            let st: &'static [(&str, &str)] = Box::leak(Box::new([("time", time_ms), ("mode", "Stereo"), ("compander", "0"), ("tone", "100"), ("feedback", "0"), ("mix", "100"), ("output", "-6")]));
            let got = send(st, 120.0) / RATE * 1_000.0;
            assert!((got - want).abs() <= want * 0.05, "free {time_ms}: echo centre {got:.1} ms");
        }
    }

    #[test]
    fn ping_pong_alternates_the_sides_and_stereo_keeps_them() {
        // A short 5 ms burst: a lone sample would be rounded down by the bucket ceiling.
        let mut input = Stereo::silence(4 * 48_000);
        let burst = sine(440.0, 0.5, 240, RATE);
        for (k, x) in burst.iter().enumerate() { input.l[1_000 + k] = *x; input.r[1_000 + k] = *x; }
        let ping = play(&[("sync", "1/4"), ("mode", "Ping-Pong"), ("tone", "100"), ("compander", "0"), ("clock", "0"), ("feedback", "60"), ("mix", "100"), ("output", "-6")], &input);
        let rms = |v: &[f32], at: usize| -> f32 {
            let a = at.saturating_sub(200);
            let b = (at + 400).min(v.len());
            (v[a..b].iter().map(|x| x * x).sum::<f32>() / (b - a) as f32).sqrt()
        };
        // First echo (500 ms) on the left only, second (1000 ms) on the right only.
        let d = 24_000usize;
        let (l1, r1) = (rms(&ping.l, 1_000 + d), rms(&ping.r, 1_000 + d));
        let (l2, r2) = (rms(&ping.l, 1_000 + 2 * d), rms(&ping.r, 1_000 + 2 * d));
        assert!(l1 > 0.02, "first echo must be on the left: {l1:.4}");
        assert!(r1 < l1 * 0.25, "first echo must not be on the right: L {l1:.4} / R {r1:.4}");
        assert!(r2 > 0.005, "second echo must be on the right: {r2:.4}");
        assert!(l2 < r2 * 0.3, "second echo must not be on the left: L {l2:.4} / R {r2:.4}");
        let stereo = play(&[("sync", "1/4"), ("mode", "Stereo"), ("tone", "100"), ("compander", "0"), ("clock", "0"), ("feedback", "60"), ("mix", "100"), ("output", "-6")], &input);
        assert!(rms(&stereo.l, 1_000 + d) > 0.02 && rms(&stereo.r, 1_000 + d) > 0.02, "stereo echoes on both sides");
    }

    #[test]
    fn the_band_is_dark_and_the_compander_brings_back_the_quiet() {
        // The tone knob sets how dark the bucket chain is.
        let noise_in = Stereo::from_mono(white_noise(11, 0.3, 96_000));
        let bright = play(&[("mode", "Stereo"), ("time", "300 ms"), ("tone", "100"), ("compander", "0"), ("feedback", "0"), ("mix", "100"), ("output", "-6")], &noise_in);
        let dark = play(&[("mode", "Stereo"), ("time", "300 ms"), ("tone", "0"), ("compander", "0"), ("feedback", "0"), ("mix", "100"), ("output", "-6")], &noise_in);
        let (hb, hd) = (high_band_db(&bright.l[30_000..], RATE, 1_500.0), high_band_db(&dark.l[30_000..], RATE, 1_500.0));
        assert!(hb - hd > 10.0, "tone must darken the bucket chain: high band {hb:.1} dB vs {hd:.1} dB");
        // Even wide open the chain is darker than the input at the top.
        assert!(high_band_db(&bright.l[30_000..], RATE, 5_000.0) < high_band_db(&noise_in.l[30_000..], RATE, 5_000.0) - 4.0, "the bucket bandwidth cuts the top");
        // Compander: a loud tone fits under the bucket ceiling and comes out at its own level and cleaner, while
        // without the compander the ceiling rounds it down.
        let tone = Stereo::from_mono(sine(1_000.0, 0.7, 96_000, RATE));
        let run = |comp: &'static str| play(&[("mode", "Stereo"), ("time", "300 ms"), ("tone", "100"), ("compander", comp), ("clock", "0"), ("feedback", "0"), ("mix", "100"), ("output", "0")], &tone);
        let off = run("0");
        let on = run("100");
        let thd = |v: &Stereo| -> f64 {
            let w = &v.l[30_000..60_000];
            let fund = level_at(w, 1_000.0, RATE);
            let mut harm = 0.0;
            for k in 2..=7 { harm += level_at(w, 1_000.0 * k as f64, RATE).powi(2); }
            harm.sqrt() / fund.max(1e-9)
        };
        let (l0, l1) = (level_at(&off.l[30_000..60_000], 1_000.0, RATE), level_at(&on.l[30_000..60_000], 1_000.0, RATE));
        assert!((l1 - 0.7 * 0.985).abs() < 0.05, "with the compander the loud tone comes out at its level: {l1:.3}, want {:.3}", 0.7 * 0.985);
        assert!(l0 < l1 * 0.85, "without the compander the bucket ceiling rounds the loud tone down: {l0:.3} vs {l1:.3}");
        assert!(thd(&on) < thd(&off) * 0.6, "the compander keeps a loud tone cleaner: THD {:.2}% vs {:.2}%", thd(&on) * 100.0, thd(&off) * 100.0);
        // And it is complementary on both sides of the threshold: a quiet tone and a loud one pass at their level.
        for amp in [0.02f32, 0.05, 0.15, 0.4] {
            let t = Stereo::from_mono(sine(1_000.0, amp, 48_000, RATE));
            let q = |comp: &'static str| play(&[("mode", "Stereo"), ("time", "200 ms"), ("tone", "100"), ("compander", comp), ("clock", "0"), ("feedback", "0"), ("mix", "100"), ("output", "0")], &t);
            let (a, b) = (level_at(&q("0").l[15_000..40_000], 1_000.0, RATE), level_at(&q("100").l[15_000..40_000], 1_000.0, RATE));
            assert!((b / a - 1.0).abs() < 0.08, "compander is complementary at {amp}: {b:.4} vs {a:.4}");
        }
    }

    #[test]
    fn clock_noise_is_off_at_opening_and_tied_to_the_input() {
        // Nothing in: nothing out, even with the clock all the way up.
        let loud = &[("mode", "Stereo"), ("time", "300 ms"), ("clock", "100"), ("mix", "100"), ("output", "0")];
        let quiet = play(loud, &Stereo::silence(48_000));
        assert!(quiet.peak() == 0.0, "silence in must stay exactly silent: {}", quiet.peak());
        // A signal in: the clock is heard as hiss beside the echo; at 0 the same echo has no hiss.
        let tone = Stereo::from_mono(sine(400.0, 0.4, 96_000, RATE));
        let off = play(&[("mode", "Stereo"), ("time", "300 ms"), ("clock", "0"), ("feedback", "0"), ("mix", "100"), ("output", "0")], &tone);
        let on = play(&[("mode", "Stereo"), ("time", "300 ms"), ("clock", "100"), ("feedback", "0"), ("mix", "100"), ("output", "0")], &tone);
        let high = |v: &Stereo| high_band_db(&v.l[20_000..60_000], RATE, 2_000.0);
        assert!(high(&on) > high(&off) + 10.0, "the clock adds hiss when something plays: {:.1} dB vs {:.1} dB", high(&on), high(&off));
        // And it stops after the sound: a burst then silence leaves no hiss behind once the echo has gone.
        let mut burst = Stereo::silence(96_000);
        let b = sine(400.0, 0.4, 4_800, RATE);
        for i in 0..4_800 { burst.l[i] = b[i]; burst.r[i] = b[i]; }
        let out = play(&[("mode", "Stereo"), ("time", "200 ms"), ("clock", "100"), ("feedback", "0"), ("mix", "100"), ("output", "0")], &burst);
        let tail = out.l[60_000..].iter().fold(0f32, |m, x| m.max(x.abs()));
        assert!(tail < 1e-4, "the clock noise stops with the sound: {tail:.2e}");
    }

    #[test]
    fn feedback_stays_bounded_and_the_song_stopping_silences_it() {
        let loud: &'static [(&str, &str)] = &[("sync", "1/16"), ("mode", "Ping-Pong"), ("tone", "100"), ("compander", "100"), ("clock", "100"), ("feedback", "80"), ("mix", "100"), ("output", "12")];
        let frames = 10 * 48_000;
        let mut song_in = song(RATE, frames);
        for x in song_in.l.iter_mut().chain(&mut song_in.r) { *x *= 2.0; }
        let _song = Playing::at(Some(120.0));
        let out = run_effect_events::<BbdDelay>(RATE, &PARAMS, &steps(loud), &song_in, 256, None, &[], &NoTelemetry);
        assert!(finite_below(&out, 0.999), "peak with everything at maximum: {}", out.peak());
        let rms = |from: usize, to: usize| -> f64 {
            let e: f64 = out.l[from..to].iter().chain(&out.r[from..to]).map(|x| f64::from(*x).powi(2)).sum();
            (e / (2 * (to - from)) as f64).sqrt()
        };
        assert!(rms(8 * 48_000, 10 * 48_000) <= rms(2 * 48_000, 4 * 48_000) * 1.15 + 0.002, "at maximum feedback the echo must not grow");
        // The song stops after a strong passage: the echo fades and stays silent.
        let st = steps(&[("sync", "1/16"), ("mode", "Ping-Pong"), ("tone", "100"), ("compander", "100"), ("clock", "100"), ("feedback", "80"), ("mix", "100"), ("output", "12")]);
        let mut dsp = BbdDelay::new(RATE);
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
        assert!(peak_from(48_000 + 24_000) < 2e-3, "when the song stops the echo must go silent: {}", peak_from(48_000 + 24_000));
        assert_eq!(peak_from(48_000 + 36_000), 0.0, "after the fade nothing may remain");
    }

    #[test]
    fn echo_and_clock_noise_follow_the_place_in_the_song() {
        // The same impulse at the same place in the song, with the instances started at different beats: the echo,
        // the dark band and the clock noise are the same.
        let st = steps(&[("sync", "1/4"), ("mode", "Stereo"), ("tone", "45"), ("compander", "60"), ("clock", "70"), ("feedback", "50"), ("mix", "100"), ("output", "-6")]);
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
        assert!(d < -55.0, "the same place must echo and hiss the same: {d:.1} dB");
        // The echo lands on the beat grid: an impulse on the second beat comes back a 1/4 later.
        let st_imp = steps(&[("sync", "1/4"), ("mode", "Stereo"), ("tone", "100"), ("compander", "0"), ("clock", "0"), ("feedback", "0"), ("mix", "100"), ("output", "-6")]);
        let mut imp = Stereo::silence(4 * 48_000);
        imp.l[24_000] = 0.8;
        imp.r[24_000] = 0.8;
        let out = run_from(0.0, &st_imp, &imp);
        let ms = (centroid(&out.l, 24_100, 4 * 48_000) - 24_000.0) / RATE * 1_000.0;
        assert!((ms - 500.0).abs() < 20.0, "the quarter echo lands 500 ms after the impulse: {ms:.1} ms");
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
            let out = run_effect_events::<BbdDelay>(RATE, &PARAMS, &st, &song_in, 256, None, &[], &NoTelemetry);
            assert!(out.l.iter().chain(&out.r).all(|x| x.is_finite()));
            assert!(out.peak() < 1.0, "{name}: peak {} on a -6 dBFS song", out.peak());
            let sync = st[P_SYNC] as usize;
            let echo = if sync > 0 { CYCLE[sync] * 500.0 } else { PARAMS[P_TIME].value(st[P_TIME]) as f64 };
            signatures.push((echo.round() as i64, st[P_MODE], st[P_TONE], st[P_COMP], st[P_CLOCK], st[P_FEEDBACK], st[P_MIX]));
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
            ("mode", "Stereo", "Ping-Pong"), ("tone", "0", "100"), ("compander", "0", "100"), ("clock", "0", "100"), ("feedback", "10", "80"), ("mix", "10", "100"), ("sync", "Free", "1/16"), ("time", "80 ms", "800 ms"),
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
            let mut dsp = BbdDelay::new(RATE);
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
