// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Stutter: beat-repeat, glitch, reverse, gate and tape-stop, in time with the song and playable from a MIDI
//! keyboard. A cell is as long as the chosen note value; each cell first records a quarter of it and then repeats
//! that slice three more times: forwards, backwards, in shuffled chunks, gated, or sliding down to a stop. In Latch
//! the cells start on the song's grid and follow its place; a MIDI note toggles it on and off. In MIDI mode it
//! stutters the slice caught when the key went down for as long as the key is held.
//!
//! The style is the classic live stutter/beat-repeat: cell and slice looping as in the gate and beat-repeat
//! processors of drum machines and performance effects, described in U. Zölzer (ed.), "DAFX: Digital Audio Effects",
//! Wiley, 2nd edition, 2011, chapter 5 (time-segment and delay-line processing) and chapter 7 (time-frequency
//! processing); the tape-stop playback follows the variable-speed tape model of the same chapter 5. Slices are
//! crossfaded at their seams with the Fade control, the way granular windows are (Curtis Roads, "Microsound", MIT
//! Press, 2001, part I). The shifter-free design has no latency at all: when it is not engaged the sound passes
//! straight through, and the repeats themselves begin after the slice has been caught.
//!
//! The picture is the slice that was caught and what becomes of it: the same again, turned round, cut up, let through in
//! blows or brought to a stop, by Style, and to the sides by Spread. The bright one is the one that sounds.

use std::sync::atomic::Ordering;

use aq_dsp::math::{flush, soft_limit};
use aq_suite::core::{AqEffect, MidiMsg, ParamView, ProcessCtx, readout};
use aq_suite::picture::{self, Grip, Value, Way};
use aq_suite::presets::PresetTable;
use aq_suite::{AqEffectPlugin, AqPluginMeta};
use aq_ui::control::{decibels, names, percent, time};
use aq_ui::power;
use aq_ui::{AqAct, AqLayout, AqPaint, AqSpec, AqTool, Param, Readout, Visualizer};
use os_ui::{Rect};

const P_TRIGGER: usize = 1;
const P_SYNC: usize = 2;
const P_TIME: usize = 3;
const P_STYLE: usize = 4;
const P_FADE: usize = 5;
const P_SPREAD: usize = 6;
const P_MIX: usize = 7;
const P_OUT: usize = 8;

const SYNC_NAMES: [&str; 7] = ["Free", "1/1", "1/2", "1/4", "1/4T", "1/8", "1/16"];
/// Beats in a cell for each Sync choice; 0 runs at Time.
const CYCLE: [f64; 7] = [0.0, 4.0, 2.0, 1.0, 2.0 / 3.0, 0.5, 0.25];
const STYLE_NAMES: [&str; 5] = ["Repeat", "Reverse", "Glitch", "Gate", "Tape Stop"];
const REPEAT: i32 = 0;
const REVERSE: i32 = 1;
const GLITCH: i32 = 2;
const GATE: i32 = 3;
const TAPE_STOP: i32 = 4;
const TRIGGER_NAMES: [&str; 2] = ["Latch", "MIDI"];
const LATCH: i32 = 0;
const MIDI: i32 = 1;

pub const PARAMS: [Param; 9] = [
    power("bypass"),
    names("trigger", "Trigger", &TRIGGER_NAMES, 0),
    names("sync", "Sync", &SYNC_NAMES, 3), // 1/4
    time("time", "Time", 40.0, 1_000.0, 366), // 250 ms, free
    names("style", "Style", &STYLE_NAMES, 0),
    Param { id: "fade", name: "Fade", scale: aq_ui::Scale::Even { min: 0.0, max: 40.0, steps: 40, digits: 0, unit: " ms", low: "Off" }, start: 8 },
    percent("spread", "Spread", 0, 100, 0),
    percent("mix", "Mix", 0, 100, 100),
    decibels("output", "Output", -12, 12, 0),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("SLICES")
    .with_columns(5)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Stutter",
    short: "Stutter",
    about: "Tempo-synced beat-repeat, glitch, reverse, gate and tape-stop with MIDI triggering for live performance",
    category: "Creative",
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
    ("Clean Eighth", &[("sync", "1/8"), ("fade", "8"), ("mix", "45"), ("output", "2")]),
    ("Quarter Stutter", &[("sync", "1/4"), ("mix", "100"), ("output", "-3")]),
    ("Triplet Glitch", &[("sync", "1/4T"), ("style", "Glitch"), ("fade", "5"), ("spread", "40"), ("output", "1")]),
    ("Backwards Slice", &[("sync", "1/8"), ("style", "Reverse"), ("fade", "10"), ("output", "-3")]),
    ("Reverse Sixteenths", &[("sync", "1/16"), ("style", "Reverse"), ("fade", "4"), ("spread", "60"), ("output", "1")]),
    ("Half Beat Repeat", &[("sync", "1/2"), ("fade", "15"), ("output", "-1")]),
    ("Whole Bar Freeze", &[("sync", "1/1"), ("fade", "20"), ("output", "-0.5")]),
    ("Tape Stop Quarter", &[("sync", "1/4"), ("style", "Tape Stop"), ("fade", "8"), ("output", "-3")]),
    ("Tape Stop Eighth", &[("sync", "1/8"), ("style", "Tape Stop"), ("fade", "5"), ("spread", "50"), ("output", "0.5")]),
    ("Gated Eighths", &[("sync", "1/8"), ("style", "Gate"), ("fade", "6"), ("output", "0")]),
    ("Wide Stutter", &[("sync", "1/16"), ("fade", "4"), ("spread", "100"), ("output", "2")]),
    ("Free Repeat", &[("sync", "Free"), ("time", "360 ms"), ("fade", "10"), ("output", "-0.5")]),
    ("Free Reverse", &[("sync", "Free"), ("time", "180 ms"), ("style", "Reverse"), ("fade", "6"), ("spread", "30"), ("output", "1")]),
    ("Free Glitch", &[("sync", "Free"), ("time", "640 ms"), ("style", "Glitch"), ("fade", "8"), ("spread", "50"), ("output", "0")]),
    ("Smoothed Repeat", &[("sync", "1/4"), ("fade", "40"), ("spread", "20"), ("mix", "60"), ("output", "1.5")]),
    ("Sparse Gate", &[("sync", "1/4T"), ("style", "Gate"), ("fade", "12"), ("spread", "80"), ("output", "4.5")]),
];

// ------------------------------------------------------------------------------------------------------- the window

fn grips(_: Rect, _: Value) -> Vec<Grip> { Vec::new() }

fn act(_: &mut AqAct) {}

fn draw(p: &mut AqPaint) {
    let r = p.plot;
    let (style, spread) = ((p.value("style").round() as usize).min(4), p.value("spread") / 100.0);
    let heard = p.telemetry.curve(0);
    let at = p.telemetry.extra_readout(0).unwrap_or(0.0).clamp(0.0, 0.999);
    let (accent, second) = (p.ink(p.accent), p.ink(p.secondary));
    // One slice of the last moment, as far as it can be seen; before anything is heard, a blow that dies away.
    let top = heard.iter().filter(|v| v.is_finite()).fold(0.0f32, |m, v| m.max(v.abs()));
    let mut dice = picture::dice(0x57u64);
    let slice: Vec<f32> = (0..32).map(|k| if top > 1e-3 { (0..4).map(|j| heard[4 * k + j]).filter(|v| v.is_finite()).fold(0.0f32, |m, v| m.max(v.abs())) / top } else { (1.0 - k as f32 / 32.0).powf(1.6) * (0.55 + 0.45 * dice.next_unit()) }).collect();
    let (w, h) = ((r.w - 8.0 - 3.0 * 8.0) / 4.0, r.h - 26.0);
    for part in 0..4usize {
        let lit = (4.0 * at) as usize == part;
        let side = if part == 0 { 0.0 } else if part % 2 == 1 { -1.0 } else { 1.0 };
        let b = Rect::new(r.x + 4.0 + (w + 8.0) * part as f32, r.y + 9.0 + 8.0 * side * spread, w, h);
        let ink = if part == 0 { second } else { accent };
        picture::shadow(p.c, b, 7.0, 5.0, 0.5);
        p.c.fill_rect_gradient(b, ink.shade(-0.72), ink.shade(-0.86), 7.0);
        if lit { p.c.fill_rrect(b, 7.0, ink.with_alpha(40)); }
        let n = slice.len();
        let bar = (b.w - 12.0) / n as f32;
        for k in 0..n {
            let t = k as f32 / n as f32;
            let (from, much) = match (part, style) {
                (0, _) | (_, 0) => (k, 1.0),
                (_, 1) => (n - 1 - k, 1.0),
                (_, 2) => { let cut = [[2usize, 0, 3, 1], [1, 1, 0, 2], [3, 0, 0, 0]][part - 1][k * 4 / n]; (cut * n / 4 + k % (n / 4), 1.0) }
                (_, 3) => (k, if (k / 4) % 2 == 0 { 1.0 } else { 0.05 }),
                _ => { let whole = (part - 1) as f32 + t; (((1.0 - (1.0 - whole / 3.0).powi(2)) * 1.4 * n as f32) as usize % n, (1.0 - whole / 3.0).max(0.0)) }
            };
            let up = (0.46 * b.h * slice[from.min(n - 1)] * much).max(0.8);
            p.c.fill_rrect(Rect::new(b.x + 6.0 + bar * k as f32, b.cy() - up, (bar - 1.2).max(1.0), 2.0 * up), 1.0, ink.with_alpha(if lit { 255 } else { 150 }));
        }
        p.c.stroke_rrect(b, 7.0, if lit { 1.6 } else { 1.0 }, ink.with_alpha(if lit { 230 } else { 70 }));
        if lit { let x = b.x + 6.0 + (b.w - 12.0) * (4.0 * at).fract(); p.c.line(x, b.y + 4.0, x, b.bottom() - 4.0, 1.6, picture::rgb(0xffffff)); }
    }
    picture::asleep(p);
}

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;
const HIST: usize = 128;
const WET_STRIDE: usize = 8;
/// The biggest cell the ring can hold (a whole note at 30 BPM).
const RING_S: f32 = 10.0;

pub struct Stutter {
    rate: f32,
    ring_l: Vec<f32>,
    ring_r: Vec<f32>,
    ring_at: usize,
    known: usize,
    slice_l: Vec<f32>,
    slice_r: Vec<f32>,
    slice_len: usize,
    filled: usize,
    cell_pos: usize,
    cell_idx: i64,
    last_cell_idx: i64,
    trigger: i32,
    style: i32,
    style_now: i32,
    latched: bool,
    midi_on: bool,
    held: u128,
    was_active: bool,
    wet_gain: f32,
    fade: f32,
    spread: f32,
    mix: f32,
    out_gain: f32,
    seen_song: bool,
    cleared: bool,
    gate: f32,
    fresh: bool,
    since: usize,
    local: u64,
    hist: [f32; HIST],
    hist_at: usize,
    hist_div: usize,
    last_phase: f32,
    last_rep: f32,
    stop_prev: f32,
    // De-click on state jumps: preset / Trigger / Sync / Style changes and cell starts crossfade from the last
    // emitted sample to the new signal over a few milliseconds, so a switch never makes a step.
    prev_trigger: i32,
    prev_style: i32,
    prev_sync: usize,
    prev_cell_target: f64,
    last_l: f32,
    last_r: f32,
    declick: usize,
    declick_n: usize,
    from_l: f32,
    from_r: f32,
}

impl Stutter {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = |tau: f32| if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (tau * self.rate)).exp() };
        self.fade += (p.f(P_FADE) - self.fade) * glide(0.02);
        self.spread += (p.f(P_SPREAD) / 100.0 - self.spread) * glide(0.02);
        self.mix += (p.f(P_MIX) / 100.0 - self.mix) * glide(0.02);
        self.out_gain += (10f32.powf(p.f(P_OUT) / 20.0) - self.out_gain) * glide(0.02);
        self.fresh = false;
    }

    #[inline]
    fn read_slice(&self, pos: f32, ch: bool) -> f32 {
        let n = self.slice_len.max(1);
        let p = pos.rem_euclid(n as f32);
        let i = p.floor() as usize % n;
        let j = (i + 1) % n;
        let t = p - p.floor();
        let a = if ch { self.slice_l[i] } else { self.slice_r[i] };
        let b = if ch { self.slice_l[j] } else { self.slice_r[j] };
        flush(a + (b - a) * t)
    }

    fn note(&mut self, msg: MidiMsg) {
        let vel = match msg {
            MidiMsg::NoteOn { key, velocity } => {
                if velocity <= 0.0 {
                    if key < 128 { self.held &= !(1u128 << key); }
                    return;
                }
                if key < 128 { self.held |= 1u128 << key; }
                velocity
            }
            MidiMsg::NoteOff { key } => {
                if key < 128 { self.held &= !(1u128 << key); }
                return;
            }
            MidiMsg::AllNotesOff => {
                self.held = 0;
                return;
            }
            _ => return,
        };
        let _ = vel;
        if self.trigger == LATCH {
            // A note toggles the latch.
            self.latched = !self.latched;
            if self.latched { self.restart_cell(); }
        } else if self.held != 0 {
            // MIDI mode: the key catches the slice and starts the stutter at once.
            if !self.midi_on {
                self.midi_on = true;
                self.restart_cell();
            }
        }
    }

    /// Start a new cell from the next sample on (a MIDI trigger, or a latch switched back on).
    fn restart_cell(&mut self) {
        self.cell_pos = 0;
        self.filled = 0;
        self.cell_idx = -1;
        self.last_cell_idx = -1;
    }
}

impl AqEffect for Stutter {
    const WANTS_MIDI: bool = true;

    fn new(rate: f32) -> Self {
        let ring_n = ((rate * RING_S) as usize).max(4096).next_power_of_two();
        Stutter {
            rate,
            ring_l: vec![0.0; ring_n],
            ring_r: vec![0.0; ring_n],
            ring_at: 0,
            known: 0,
            slice_l: vec![0.0; ring_n / 4 + 64],
            slice_r: vec![0.0; ring_n / 4 + 64],
            slice_len: 0,
            filled: 0,
            cell_pos: 0,
            cell_idx: 0,
            last_cell_idx: -1,
            trigger: LATCH,
            style: REPEAT,
            style_now: REPEAT,
            latched: true,
            midi_on: false,
            held: 0,
            was_active: false,
            wet_gain: 0.0,
            fade: 8.0,
            spread: 0.0,
            mix: 1.0,
            out_gain: 1.0,
            seen_song: false,
            cleared: false,
            gate: 1.0,
            fresh: true,
            since: 0,
            local: 0,
            hist: [0.0; HIST],
            hist_at: 0,
            hist_div: 0,
            last_phase: 0.0,
            last_rep: 0.0,
            stop_prev: 0.0,
            prev_trigger: LATCH,
            prev_style: REPEAT,
            prev_sync: 3,
            prev_cell_target: -1.0,
            last_l: 0.0,
            last_r: 0.0,
            declick: 0,
            declick_n: 0,
            from_l: 0.0,
            from_r: 0.0,
        }
    }

    fn reset(&mut self) {
        self.ring_l.fill(0.0);
        self.ring_r.fill(0.0);
        self.ring_at = 0;
        self.known = 0;
        self.slice_l.fill(0.0);
        self.slice_r.fill(0.0);
        self.slice_len = 0;
        self.filled = 0;
        self.cell_pos = 0;
        self.cell_idx = 0;
        self.last_cell_idx = -1;
        self.latched = true;
        self.midi_on = false;
        self.held = 0;
        self.was_active = false;
        self.wet_gain = 0.0;
        self.fade = 8.0;
        self.spread = 0.0;
        self.mix = 1.0;
        self.out_gain = 1.0;
        self.seen_song = false;
        self.cleared = false;
        self.gate = 1.0;
        self.fresh = true;
        self.since = 0;
        self.local = 0;
        self.hist = [0.0; HIST];
        self.hist_at = 0;
        self.hist_div = 0;
        self.last_phase = 0.0;
        self.last_rep = 0.0;
        self.stop_prev = 0.0;
        self.prev_trigger = LATCH;
        self.prev_style = REPEAT;
        self.prev_sync = 3;
        self.prev_cell_target = -1.0;
        self.last_l = 0.0;
        self.last_r = 0.0;
        self.declick = 0;
        self.declick_n = 0;
        self.from_l = 0.0;
        self.from_r = 0.0;
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        // MIDI may arrive on an empty block: handle it first.
        for &msg in cx.midi { self.note(msg); }
        let p = cx.params;
        let n = left.len().min(right.len());
        let rate = f64::from(self.rate);
        let tempo = f64::from(cx.tempo.clamp(20.0, 999.0));
        let sync = p.i(P_SYNC).clamp(0, 6) as usize;
        let style = p.i(P_STYLE).clamp(0, 4);
        let trigger = p.i(P_TRIGGER).clamp(0, 1);
        self.trigger = trigger;
        self.style = style;
        let cell_target = if sync > 0 { CYCLE[sync] * 60.0 / tempo * rate } else { f64::from(p.f(P_TIME)) * 0.001 * rate };
        let beats_start = cx.beats;
        let beat_step = tempo / 60.0 / rate;
        let on_song = beats_start.is_some();
        if on_song { self.seen_song = true; }
        let stopping = self.seen_song && !on_song;
        let first_block = self.since == 0;
        let block_event = !first_block
            && (trigger != self.prev_trigger
                || style != self.prev_style
                || sync != self.prev_sync
                || (cell_target - self.prev_cell_target).abs() > 1.0);
        self.prev_trigger = trigger;
        self.prev_style = style;
        self.prev_sync = sync;
        self.prev_cell_target = cell_target;
        if first_block && self.fresh {
            self.style_now = style;
            self.fade = p.f(P_FADE);
            self.spread = p.f(P_SPREAD) / 100.0;
            self.mix = p.f(P_MIX) / 100.0;
            self.out_gain = 10f32.powf(p.f(P_OUT) / 20.0);
        }
        let ring_n = self.ring_l.len();
        let k_gain = (1.0 - (-1.0 / (0.008 * rate)).exp()) as f32;
        let k_gate_on = (1.0 - (-1.0 / (0.003 * rate)).exp()) as f32;
        let k_gate_off = (1.0 - (-1.0 / (0.020 * rate)).exp()) as f32;
        let k_fade = 1.0 - (-1.0 / (0.020 * rate)).exp();
        for i in 0..n {
            let mut state_event = block_event && i == 0;
            if self.since % STRIDE == 0 { self.follow(&p); }
            self.since = self.since.wrapping_add(1);
            // Gate: the song stopping forgets the loop and silences everything.
            let goal = if stopping { 0.0 } else { 1.0 };
            if goal > self.gate {
                self.gate += (goal - self.gate) * k_gate_on;
                if self.cleared && self.gate > 0.02 { self.cleared = false; }
            } else {
                self.gate += (goal - self.gate) * k_gate_off;
                if self.gate < 0.002 && !self.cleared {
                    self.gate = 0.0;
                    self.was_active = false;
                    self.wet_gain = 0.0;
                    self.cleared = true;
                    self.held = 0;
                    self.midi_on = false;
                    self.ring_l.fill(0.0);
                    self.ring_r.fill(0.0);
                    self.known = 0;
                    self.slice_l.fill(0.0);
                    self.slice_r.fill(0.0);
                    self.cell_pos = 0;
                    self.filled = 0;
                    self.last_cell_idx = -1;
                }
            }
            if self.gate <= 0.0 {
                left[i] = 0.0;
                right[i] = 0.0;
                self.last_l = 0.0;
                self.last_r = 0.0;
                self.declick = 0;
                self.local += 1;
                continue;
            }
            if stopping && self.wet_gain > 0.0 {
                self.wet_gain += (0.0 - self.wet_gain) * k_gain;
            }
            let (xl, xr) = (left[i], right[i]);
            // Record the input in the ring: the slice is caught from here.
            self.ring_l[self.ring_at] = flush(xl);
            self.ring_r[self.ring_at] = flush(xr);
            self.ring_at = (self.ring_at + 1) & (ring_n - 1);
            self.known = (self.known + 1).min(ring_n);
            // Active?
            let active = match trigger {
                MIDI => self.held != 0,
                _ => self.latched && !stopping,
            };
            if trigger == MIDI && active && !self.midi_on { self.midi_on = true; self.restart_cell(); }
            if trigger == MIDI && !active { self.midi_on = false; }
            if active && !self.was_active { self.restart_cell(); }
            if active != self.was_active { state_event = true; }
            self.was_active = active;
            let cell_len = (cell_target.round() as usize).clamp(64, ring_n / 2);
            let slice_len = (cell_len / 4).max(16);
            // Cell boundary: on the song's grid in Latch with Sync (so the same place cuts the same cell), by the
            // local clock otherwise.
            let mut new_cell = false;
            if !active {
                self.cell_pos = 0;
                self.filled = 0;
                self.last_cell_idx = -1;
            } else if trigger == MIDI {
                if self.cell_pos >= cell_len { new_cell = true; }
            } else if sync > 0 && let Some(b0) = beats_start {
                // Whole samples on the song clock: the same place in the bar always gives the same cell.
                let song_sample = (b0 * 60.0 / tempo * rate).round() as i64 + i as i64;
                let idx = song_sample.div_euclid(cell_len as i64);
                if idx != self.last_cell_idx { self.last_cell_idx = idx; new_cell = true; }
            } else if self.cell_pos >= cell_len {
                new_cell = true;
            }
            if new_cell {
                self.cell_pos = 0;
                self.filled = 0;
                self.stop_prev = 0.0;
                self.slice_len = slice_len;
                state_event = true;
            }
            if self.slice_len == 0 { self.slice_len = slice_len; }
            // The stutter signal for this sample.
            let s = self.slice_len;
            let mut sl = xl;
            let mut sr = xr;
            let mut rep = 0usize;
            if active {
                if self.cell_pos < s {
                    // The first quarter records the slice and is heard as it comes in, with the same seam fade at
                    // both ends so it leaves and enters the repeats without a step.
                    self.slice_l[self.cell_pos] = flush(xl);
                    self.slice_r[self.cell_pos] = flush(xr);
                    self.filled = self.cell_pos + 1;
                    let f = (self.fade * 0.001 * self.rate).clamp(0.0, (s / 4) as f32);
                    let g = if f > 0.5 {
                        let a = self.cell_pos as f32;
                        let b = (s - 1 - self.cell_pos) as f32;
                        (a / f).min(1.0).min(b / f).min(1.0)
                    } else {
                        1.0
                    };
                    sl = xl * g;
                    sr = xr * g;
                    rep = 0;
                } else if self.filled >= s {
                    let u = self.cell_pos - s;
                    let within = u % s;
                    if u == 0 && self.fade <= 0.5 { state_event = true; }
                    rep = (u / s + 1).min(3);
                    if within == 0 && style != self.style_now {
                        self.style_now = style;
                        state_event = true;
                    }
                    let repeat_span = (cell_len.saturating_sub(s)).max(1);
                    let progress = (u as f32 / repeat_span as f32).clamp(0.0, 1.0);
                    match self.style_now {
                        REVERSE => {
                            let pos = (s - 1 - within) as f32;
                            sl = self.read_slice(pos, true);
                            sr = self.read_slice(pos, false);
                        }
                        GATE => {
                            if within * 2 < s {
                                sl = self.slice_l[within];
                                sr = self.slice_r[within];
                            } else {
                                sl = 0.0;
                                sr = 0.0;
                            }
                        }
                        GLITCH => {
                            let c = (s / 4).max(1);
                            const ORDERS: [[usize; 4]; 4] = [[0, 1, 2, 3], [2, 3, 0, 1], [1, 3, 0, 2], [3, 1, 2, 0]];
                            let order = ORDERS[(u / s).min(3)];
                            let chunk = (within / c).min(3);
                            let inside = within % c;
                            let idx = (order[chunk] * c + inside).min(s - 1);
                            sl = self.slice_l[idx];
                            sr = self.slice_r[idx];
                        }
                        TAPE_STOP => {
                            // The slice runs forward, slowing from full speed to a standstill across the repeats.
                            let speed = (1.0 - progress).clamp(0.0, 1.0);
                            let pos = (self.stop_prev + speed).rem_euclid(s as f32);
                            sl = self.read_slice(pos, true);
                            sr = self.read_slice(pos, false);
                            self.stop_prev = if self.cell_pos + 1 >= cell_len { 0.0 } else { pos };
                        }
                        _ => {
                            sl = self.slice_l[within];
                            sr = self.slice_r[within];
                        }
                    }
                    // Seam fades at the edges of each repeat.
                    let f = (self.fade * 0.001 * self.rate).clamp(0.0, (s / 4) as f32);
                    if f > 0.5 && self.style_now != TAPE_STOP {
                        let a = within as f32;
                        let b = (s - 1 - within) as f32;
                        let g = (a / f).min(1.0).min(b / f).min(1.0);
                        sl *= g;
                        sr *= g;
                    }
                    if self.style_now == TAPE_STOP {
                        let f = (self.fade * 0.001 * self.rate).clamp(0.0, (s / 4) as f32);
                        let from_end = (cell_len - self.cell_pos) as f32;
                        let g = (from_end / f.max(1.0)).min(1.0);
                        sl *= g;
                        sr *= g;
                    }
                } else {
                    sl = 0.0;
                    sr = 0.0;
                }
            } else {
                self.stop_prev = 0.0;
            }
            // Engage/release fade between the dry sound and the repeats.
            let want = if active { 1.0 } else { 0.0 };
            self.wet_gain += (want - self.wet_gain) * k_gain;
            // Stereo spread: the repeats alternate sides.
            let p_side = if rep % 2 == 0 { -self.spread } else { self.spread };
            let gl = if p_side <= 0.0 { 1.0 } else { 1.0 - p_side };
            let gr = if p_side >= 0.0 { 1.0 } else { 1.0 + p_side };
            let (sl, sr) = (sl * gl, sr * gr);
            let w = self.wet_gain * self.mix * self.gate;
            let g = self.out_gain;
            let mut ol = soft_limit((xl + w * (sl - xl)) * g, 0.9, 0.999);
            let mut or = soft_limit((xr + w * (sr - xr)) * g, 0.9, 0.999);
            if state_event {
                self.from_l = self.last_l;
                self.from_r = self.last_r;
                self.declick_n = ((0.006 * rate) as usize).max(16);
                self.declick = self.declick_n;
            }
            if self.declick > 0 {
                let t = 1.0 - self.declick as f32 / self.declick_n as f32;
                let ramp = 0.5 - 0.5 * (std::f32::consts::PI * t).cos();
                ol = self.from_l + (ol - self.from_l) * ramp;
                or = self.from_r + (or - self.from_r) * ramp;
                self.declick -= 1;
            }
            left[i] = flush(ol);
            right[i] = flush(or);
            self.last_l = left[i];
            self.last_r = right[i];
            self.last_phase = if cell_len > 0 { (self.cell_pos as f32 / cell_len as f32).clamp(0.0, 1.0) } else { 0.0 };
            self.last_rep = rep as f32;
            self.hist_div += 1;
            if self.hist_div >= WET_STRIDE {
                self.hist_div = 0;
                self.hist[self.hist_at] = flush(0.5 * (left[i] + right[i]));
                self.hist_at = (self.hist_at + 1) % HIST;
            }
            if active { self.cell_pos += 1; }
            let _ = k_fade;
            let _ = k_gate_on;
            self.local += 1;
        }
        if n > 0 {
            let mut wet = [0.0f32; HIST];
            for k in 0..HIST { wet[k] = self.hist[(self.hist_at + k) % HIST]; }
            cx.telemetry.curve(0, &wet);
            cx.telemetry.readout(readout::EXTRA_1, self.last_phase);
            cx.telemetry.readout(readout::EXTRA_2, self.last_rep);
        }
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-stutter";
    const VST3_ID: [u8; 16] = [0x6e, 0x8b, 0xdf, 0xdc, 0xd1, 0x72, 0xbd, 0x8b, 0xe1, 0xb0, 0x60, 0xd1, 0x82, 0xa1, 0x1e, 0x22];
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
    type Dsp = Stutter;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{finite_below, max_step, null_db, sine, song, white_noise, Stereo};
    use aq_suite::bench::{Playing, TimedMidi, run_effect, run_effect_events};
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
        run_effect::<Stutter>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    /// Play with the song running at 120 BPM from beat 0.
    fn play_song(settings: &[(&'static str, &'static str)], input: &Stereo) -> Stereo {
        let _song = Playing::at(Some(120.0));
        run_effect_events::<Stutter>(RATE, &PARAMS, &steps(settings), input, 256, None, &[], &NoTelemetry)
    }

    fn run_from(start_beat: f64, st: &[i32], input: &Stereo) -> Stereo {
        let mut dsp = Stutter::new(RATE);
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

    /// Onsets of the 1 ms envelope, in frames.
    fn onsets(out: &[f32], threshold: f32) -> Vec<usize> {
        let win = (RATE * 0.001) as usize;
        let env: Vec<f32> = out.windows(win).step_by(win).map(|w| w.iter().fold(0f32, |m, x| m.max(x.abs()))).collect();
        let mut res = Vec::new();
        let mut quiet = true;
        for (k, e) in env.iter().enumerate() {
            if *e > threshold && quiet { res.push(k * win); quiet = false; }
            else if *e < threshold * 0.35 { quiet = true; }
        }
        res
    }

    #[test]
    fn gate1_stutter() {
        let profile = FxProfile { tail_s: 0.6, max_peak: 2.0, latency_48k: 0, wavers: true, click_limit: 1.5, presets: (12, 20), midi: true, song: Some(120.0), probe: 131_072, ..FxProfile::BASE };
        audit_effect::<Stutter>("AQ Stutter", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn the_repeats_are_the_length_and_all_seven_sync_choices_follow_the_song() {
        // Gate style: each repeat is half a slice long, so the burst starts show the repeat period S = cell / 4.
        let burst_period = |settings: &'static [(&'static str, &'static str)], tempo: f32| -> f32 {
            let frames = 4 * 48_000;
            let mut dsp = Stutter::new(RATE);
            dsp.prepare(RATE);
            dsp.reset();
            let input = Stereo::from_mono(sine(440.0, 0.4, frames, RATE));
            let mut out = input.clone();
            let mut at = 0usize;
            let beat_step = f64::from(tempo) / 60.0 / f64::from(RATE);
            while at < frames {
                let to = (at + 128).min(frames);
                let st = steps(settings);
                let params = ParamView { steps: &st, defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate: RATE, tempo, beats: Some(at as f64 * beat_step), hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                at = to;
            }
            let on: Vec<usize> = onsets(&out.l[12_000..], 0.05).into_iter().filter(|f| *f > 2_000).collect();
            let gaps: Vec<f32> = on.windows(2).map(|w| (w[1] - w[0]) as f32).collect();
            let mut sorted = gaps.clone();
            sorted.sort_by(|a, b| a.total_cmp(b));
            sorted[sorted.len() / 2] / RATE * 1_000.0
        };
        for tempo in [120.0f32, 90.0] {
            for (name, beats) in [("1/16", 0.25f64), ("1/8", 0.5), ("1/4T", 2.0 / 3.0), ("1/4", 1.0), ("1/2", 2.0), ("1/1", 4.0)] {
                let st: &'static [(&str, &str)] = Box::leak(Box::new([("sync", name), ("style", "Gate"), ("fade", "1"), ("mix", "100"), ("output", "-6")]));
                let got = burst_period(st, tempo);
                let want = (beats * 60.0 / f64::from(tempo) * 1_000.0 / 4.0) as f32;
                assert!((got - want).abs() <= want * 0.12, "sync {name} at {tempo} BPM: repeats every {got:.1} ms, want {want:.1}");
            }
        }
        // Free: 360 ms cell -> repeats every 90 ms.
        let st: &'static [(&str, &str)] = &[("sync", "Free"), ("time", "360 ms"), ("style", "Gate"), ("fade", "1"), ("mix", "100"), ("output", "-6")];
        let got = burst_period(st, 120.0);
        assert!((got - 90.0).abs() < 8.0, "free 360 ms: repeats every {got:.1} ms, want 90");
    }

    #[test]
    fn reverse_and_tape_stop_are_measured() {
        // A rising chirp of one slice: Repeat plays it rising, Reverse plays it falling.
        let s_ms = 125.0f32;
        let s_samples = (s_ms * 0.001 * RATE) as usize;
        let mut input = Stereo::silence(3 * 48_000);
        let mut phase = 0.0f32;
        for i in 0..input.l.len() {
            let u = (i % s_samples) as f32 / s_samples as f32;
            let f = 250.0 + 550.0 * u;
            phase += std::f32::consts::TAU * f / RATE;
            let v = 0.4 * phase.sin();
            input.l[i] = v;
            input.r[i] = v;
        }
        let freq_in = |out: &Stereo, from: usize, to: usize| -> f64 {
            // Zero-crossing frequency over a short window.
            let mut crossings = 0;
            for i in from + 1..to { if out.l[i - 1] <= 0.0 && out.l[i] > 0.0 { crossings += 1; } }
            crossings as f64 * f64::from(RATE) / (to - from) as f64
        };
        let note = |style: &'static str| -> (f64, f64) {
            let st: &'static [(&str, &str)] = Box::leak(Box::new([("sync", "1/4"), ("style", style), ("fade", "2"), ("mix", "100"), ("output", "-6")]));
            let out = play(st, &input);
            // The cell starts after the first 125 ms slice was recorded: the first repeat runs from 125 ms to 250 ms.
            let a = 6_200usize;
            let b = 11_800usize;
            (freq_in(&out, a, a + 2_000), freq_in(&out, b - 2_000, b))
        };
        let (early, late) = note("Repeat");
        assert!(early < 420.0 && late > 560.0, "Repeat plays the chirp forwards: {early:.0} Hz then {late:.0} Hz (chirp 250..800)");
        let (early_r, late_r) = note("Reverse");
        assert!(early_r > 560.0 && late_r < 420.0, "Reverse plays it backwards: {early_r:.0} Hz then {late_r:.0} Hz");
        assert!((early_r - late).abs() < 120.0, "the reversed start is the forward end: {early_r:.0} vs {late:.0} Hz");

        // Tape Stop: a steady 440 Hz tone slides down to a standstill during the repeats.
        let st: &'static [(&str, &str)] = &[("sync", "1/4"), ("style", "Tape Stop"), ("fade", "4"), ("mix", "100"), ("output", "-6")];
        let out = play(st, &Stereo::from_mono(sine(440.0, 0.4, 2 * 48_000, RATE)));
        // First repeat window starts at 125 ms (6000): speed falls from 1 to 0 over the next 375 ms.
        let early = freq_in(&out, 6_400, 8_400);
        let late = freq_in(&out, 6_000 + 14_000, 6_000 + 16_000);
        assert!(early > 300.0, "Tape Stop starts near the tone: {early:.0} Hz");
        assert!(late < early * 0.40, "Tape Stop slides down to a standstill: {early:.0} Hz -> {late:.0} Hz");
        let tail = out.l[6_000 + 17_960..6_000 + 17_996].iter().fold(0f32, |m, x| m.max(x.abs()));
        let early_peak = out.l[6_400..8_400].iter().fold(0f32, |m, x| m.max(x.abs()));
        assert!(tail < early_peak * 0.35, "and fades out: {tail:.3} vs {early_peak:.3}");
    }

    #[test]
    fn glitch_gate_and_spread_are_the_knobs() {
        let input = Stereo::from_mono(sine(440.0, 0.4, 2 * 48_000, RATE));
        let base = |style: &'static str, spread: &'static str| {
            let st: &'static [(&str, &str)] = Box::leak(Box::new([("sync", "1/4"), ("style", style), ("fade", "2"), ("spread", spread), ("mix", "100"), ("output", "-6")]));
            play(st, &input)
        };
        let rep = base("Repeat", "0");
        let glitch = base("Glitch", "0");
        assert!(null_db(&rep.l[6_200..23_800], &glitch.l[6_200..23_800]) > -20.0, "Glitch reorders the chunks");
        // The first repeat is chunk 0 unchanged, the second starts from chunk 2: the two styles differ from there.
        let d_first = null_db(&rep.l[6_200..11_800], &glitch.l[6_200..11_800]);
        let d_second = null_db(&rep.l[12_200..17_800], &glitch.l[12_200..17_800]);
        assert!(d_first < -60.0 && d_second > -20.0, "Glitch keeps the first repeat and reshuffles the second: {d_first:.1} / {d_second:.1} dB");
        let gate = base("Gate", "0");
        let open = gate.l[6_200..9_000].iter().fold(0f32, |m, x| m.max(x.abs()));
        let shut = gate.l[9_100..11_800].iter().fold(0f32, |m, x| m.max(x.abs()));
        assert!(open > 0.05 && shut < 1e-3, "Gate opens the first half of the slice and shuts the second: {open:.3} / {shut:.3}");
        // Spread: the repeats alternate sides.
        let wide = base("Repeat", "100");
        let (left_first, right_first) = (wide.l[6_200..11_800].iter().fold(0f32, |m, x| m.max(x.abs())), wide.r[6_200..11_800].iter().fold(0f32, |m, x| m.max(x.abs())));
        let (left_second, right_second) = (wide.l[12_200..17_800].iter().fold(0f32, |m, x| m.max(x.abs())), wide.r[12_200..17_800].iter().fold(0f32, |m, x| m.max(x.abs())));
        assert!(right_first > 0.05 && left_first < 0.005, "first repeat on the right: {left_first:.3} / {right_first:.3}");
        assert!(left_second > 0.05 && right_second < 0.005, "second repeat on the left: {left_second:.3} / {right_second:.3}");
    }

    #[test]
    fn midi_triggers_capture_the_slice_and_release_passes_the_sound() {
        // Two tones: 330 Hz until 12 000 frames, then 550 Hz. With Trigger on MIDI:
        let frames = 48_000usize;
        let mut input = Stereo::from_mono((0..frames).map(|i| {
            let f = if i < 12_000 { 330.0 } else { 550.0 };
            let t = i as f32 / RATE;
            (0.4 * (std::f32::consts::TAU * f * t).sin()) as f32
        }).collect());
        input.r = input.l.clone();
        let st = steps(&[("trigger", "MIDI"), ("sync", "1/4"), ("style", "Repeat"), ("fade", "2"), ("mix", "100"), ("output", "0")]);
        let events = [
            TimedMidi { frame: 5_000, msg: MidiMsg::NoteOn { key: 60, velocity: 0.9 } },
            TimedMidi { frame: 26_000, msg: MidiMsg::NoteOff { key: 60 } },
        ];
        let out = run_effect_events::<Stutter>(RATE, &PARAMS, &st, &input, 256, None, &events, &NoTelemetry);
        // Frequency from the mean interval between rising zero crossings: exact even over a fraction of a period.
        let crossings = |v: &[f32], from: usize, to: usize| -> f64 {
            let mut cr: Vec<f64> = Vec::new();
            for i in from + 1..to {
                let (a, b) = (v[i - 1], v[i]);
                if a <= 0.0 && b > 0.0 { cr.push(i as f64 - 1.0 + f64::from(-a) / f64::from(b - a)); }
            }
            if cr.len() < 2 { 0.0 } else { (cr.len() - 1) as f64 * f64::from(RATE) / (cr[cr.len() - 1] - cr[0]) }
        };
        let freq = |from: usize, to: usize| -> f64 { crossings(&out.l, from, to) };
        // Before the key: the sound passes straight through (550 Hz... no: 330 Hz until 12 000).
        assert!((freq(20_000, 22_000) - 330.0).abs() < 10.0, "after the key the slice repeats the captured 330 Hz: {:.0} Hz", freq(20_000, 22_000));
        // Key down at 5 000: the cell records 125 ms (5 000..11 000) of 330 Hz, then repeats it, even though the
        // input became 550 Hz at 12 000.
        assert!((freq(20_000, 22_000) - 330.0).abs() < 25.0, "the held slice is 330 Hz, not the incoming 550 Hz: {:.0} Hz", freq(20_000, 22_000));
        // Released at 26 000: after the fade the sound passes through again and is 550 Hz.
        assert!((freq(40_000, 42_000) - 550.0).abs() < 15.0, "after release the sound passes through: {:.0} Hz", freq(40_000, 42_000));
        // Without any note MIDI mode leaves the sound untouched (null with the input).
        let dry = run_effect_events::<Stutter>(RATE, &PARAMS, &st, &input, 256, None, &[], &NoTelemetry);
        assert!(null_db(&dry.l, &input.l) < -120.0, "no note, no stutter: {:.1} dB", null_db(&dry.l, &input.l));
        // Latch: the same note toggles it off; a second note toggles it back on.
        let st_l = steps(&[("trigger", "Latch"), ("sync", "1/4"), ("style", "Repeat"), ("fade", "2"), ("mix", "100"), ("output", "0")]);
        let toggle = [
            TimedMidi { frame: 5_000, msg: MidiMsg::NoteOn { key: 60, velocity: 0.9 } },
            TimedMidi { frame: 15_000, msg: MidiMsg::NoteOn { key: 60, velocity: 0.9 } },
        ];
        let out_l = run_effect_events::<Stutter>(RATE, &PARAMS, &st_l, &input, 256, None, &toggle, &NoTelemetry);
        let f2 = |from: usize, to: usize| -> f64 { crossings(&out_l.l, from, to) };
        assert!((f2(20_000, 22_000) - 550.0).abs() < 15.0, "latch toggled off passes the sound: {:.0} Hz", f2(20_000, 22_000));
        assert!((f2(34_000, 36_000) - 550.0).abs() < 30.0, "and on again keeps stuttering: {:.0} Hz", f2(34_000, 36_000));
    }

    #[test]
    fn the_cell_follows_the_place_in_the_song() {
        // A one-beat loop of noise and tone; a run from the bar's start and one from its second beat.
        let loop_len = 24_000usize;
        let noise = white_noise(0x87, 1.0, loop_len);
        let one: Vec<f32> = (0..loop_len).map(|i| 0.25 * (std::f32::consts::TAU * 110.0 * i as f32 / RATE).sin() + 0.12 * noise[i]).collect();
        let frames = 120_000usize;
        let stereo = Stereo::from_mono((0..frames).map(|i| one[i % loop_len]).collect());
        let st = steps(&[("sync", "1/4"), ("style", "Glitch"), ("fade", "4"), ("spread", "60"), ("mix", "100"), ("output", "-6")]);
        let a = run_from(0.0, &st, &stereo);
        let b = run_from(1.0, &st, &stereo);
        // At song beat 1 A is at frame 24 000 and B is at frame 0: the same cell. After its recorded first slice
        // (6 000 frames) both play back the same repeats.
        let n = 16_000usize;
        let d = null_db(&a.l[24_000 + 6_000..24_000 + 6_000 + n], &b.l[6_000..6_000 + n]).max(null_db(&a.r[24_000 + 6_000..24_000 + 6_000 + n], &b.r[6_000..6_000 + n]));
        assert!(d < -55.0, "the same place in the song is the same cell: {d:.1} dB");
        // A place half a beat away has a different slice and phase.
        let c = run_from(0.5, &st, &stereo);
        let d2 = null_db(&a.l[24_000..24_000 + n], &c.l[24_000..24_000 + n]).max(null_db(&a.r[24_000..24_000 + n], &c.r[24_000..24_000 + n]));
        assert!(d2 > -25.0, "another place in the bar is another cell ({d2:.1} dB)");
    }

    #[test]
    fn it_never_grows_and_the_stopping_song_silences_it() {
        let loud: &'static [(&str, &str)] = &[("sync", "1/16"), ("style", "Glitch"), ("fade", "1"), ("spread", "100"), ("mix", "100"), ("output", "12")];
        let frames = 60 * 48_000usize;
        let mut heavy = song(RATE, 10 * 48_000);
        for x in heavy.l.iter_mut().chain(&mut heavy.r) { *x *= 2.0; }
        // Ten seconds with everything at maximum, in a playing song.
        let out = {
            let _song = Playing::at(Some(120.0));
            let mut dsp = Stutter::new(RATE);
            dsp.prepare(RATE);
            dsp.reset();
            let mut all = Stereo::silence(frames);
            let mut at = 0usize;
            let st = steps(loud);
            while at < 10 * 48_000 {
                let to = (at + 128).min(10 * 48_000);
                let params = ParamView { steps: &st, defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: Some(at as f64 * 2.0 / f64::from(RATE)), hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                dsp.process(&mut heavy.l[at..to], &mut heavy.r[at..to], &mut cx);
                all.l[at..to].copy_from_slice(&heavy.l[at..to]);
                all.r[at..to].copy_from_slice(&heavy.r[at..to]);
                at = to;
            }
            let peak = all.l.iter().chain(&all.r).fold(0f32, |m, x| m.max(x.abs()));
            assert!(finite_below(&all, 0.999), "peak with everything at maximum: {peak}");
            let rms = |from: usize, to: usize| -> f64 {
                let e: f64 = all.l[from..to].iter().chain(&all.r[from..to]).map(|x| f64::from(*x).powi(2)).sum();
                (e / (2 * (to - from)) as f64).sqrt()
            };
            assert!(rms(8 * 48_000, 10 * 48_000) <= rms(2 * 48_000, 4 * 48_000) * 1.2 + 0.002, "the loop must not grow");
            all
        };
        let _ = out;
        // Strong input for one second with the song, then the song stops (beats None) and the input is still fed:
        // the output fades and stays silent for a full minute.
        let st = steps(loud);
        let mut dsp = Stutter::new(RATE);
        dsp.prepare(RATE);
        dsp.reset();
        let mut peak_after = 0f32;
        let mut last = 0f32;
        let blocks = 61 * 48_000 / 128;
        for b in 0..blocks {
            let mut l = vec![0.0f32; 128];
            let mut r = vec![0.0f32; 128];
            for k in 0..128 {
                let i = b * 128 + k;
                let t = i as f32 / RATE;
                let v = 0.45 * (std::f32::consts::TAU * 220.0 * t).sin() + 0.2 * (std::f32::consts::TAU * 660.0 * t).sin();
                l[k] = v;
                r[k] = v;
            }
            let params = ParamView { steps: &st, defs: &PARAMS };
            let beats = if b * 128 < 48_000 { Some(b as f64 * 128.0 * 2.0 / f64::from(RATE)) } else { None };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: (b * 128) as u64 };
            dsp.process(&mut l, &mut r, &mut cx);
            let p = l.iter().chain(&r).fold(0f32, |m, x| m.max(x.abs()));
            if b * 128 >= 48_000 + 24_000 { peak_after = peak_after.max(p); }
            last = p;
            if b * 128 == 48_000 + 48_000 { assert!(p < 2e-3, "1 s after the song stopped the output is silent: {p:.2e}"); }
        }
        assert!(peak_after < 2e-3, "while the song is stopped and the input keeps playing, the stutter is silent: {peak_after:.2e}");
        assert_eq!(last, 0.0, "after a minute of stopped song nothing remains");
    }

    #[test]
    fn a_burst_leaves_silence_behind_and_knobs_do_not_click() {
        // From silence out silence, also after music: one cell and the loop is empty again.
        let mut burst = Stereo::silence(4 * 48_000);
        let b = sine(440.0, 0.4, 4_000, RATE);
        for i in 0..4_000 { burst.l[i] = b[i]; burst.r[i] = b[i]; }
        let out = play(&[("sync", "1/4"), ("mix", "100")], &burst);
        let tail = out.l[40_000..].iter().chain(&out.r[40_000..]).fold(0f32, |m, x| m.max(x.abs()));
        assert!(tail == 0.0, "after the music and one cell, nothing remains: {tail:.2e}");
        let quiet = play(&[], &Stereo::silence(48_000));
        assert!(quiet.peak() == 0.0, "silence in must stay exactly silent: {}", quiet.peak());
        // Knobs do not click.
        let frames = 72_000;
        let input = Stereo::from_mono((0..frames).map(|i| {
            let t = i as f32 / RATE;
            0.42 * (std::f32::consts::TAU * 110.0 * t).sin() + 0.18 * (std::f32::consts::TAU * 330.0 * t + 0.7).sin() + 0.08 * (std::f32::consts::TAU * 997.0 * t + 1.3).sin()
        }).collect());
        let steady = play(&[("sync", "1/4"), ("mix", "100")], &input);
        let natural = max_step(&Stereo { l: steady.l[24_000..36_000].to_vec(), r: steady.r[24_000..36_000].to_vec() });
        let moves: &[(&'static str, &'static str, &'static str)] = &[
            ("style", "Repeat", "Glitch"), ("style", "Repeat", "Tape Stop"), ("fade", "0", "40"), ("spread", "0", "100"), ("mix", "10", "100"), ("sync", "1/4", "1/16"), ("time", "100 ms", "800 ms"),
        ];
        for (id, from, to) in moves {
            let mk = |val: &'static str| -> &'static [(&'static str, &'static str)] {
                let mut v: Vec<(&'static str, &'static str)> = vec![("sync", "1/4"), ("mix", "100")];
                match v.iter_mut().find(|p| p.0 == *id) {
                    Some(slot) => slot.1 = val,
                    None => v.push((id, val)),
                }
                Box::leak(v.into_boxed_slice())
            };
            let (a, b) = (steps(mk(from)), steps(mk(to)));
            let mut dsp = Stutter::new(RATE);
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
            assert!(click <= natural * 2.6 + 0.04, "{id} {from}->{to} jumped: jump {click:.4} vs natural {natural:.4}");
        }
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
            let out = run_effect_events::<Stutter>(RATE, &PARAMS, &st, &song_in, 256, None, &[], &NoTelemetry);
            assert!(out.l.iter().chain(&out.r).all(|x| x.is_finite()));
            assert!(out.peak() < 1.0, "{name}: peak {} on a -6 dBFS song", out.peak());
            let sync = st[P_SYNC] as usize;
            let cell = if sync > 0 { CYCLE[sync] * 500.0 } else { PARAMS[P_TIME].value(st[P_TIME]) as f64 };
            signatures.push((cell.round() as i64, st[P_STYLE], st[P_FADE], st[P_SPREAD], st[P_MIX]));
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
    fn the_cell_draws_the_real_playhead_and_bypass_dims_it() {
        use aq_ui::{AqBinding, AqPresetBank, AqTarget};
        let binding = AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS));
        let ed = &binding.editor;
        let _ = ed.apply_preset(1);
        let render = || {
            let mut c = os_ui::Canvas::new(680, 440, 1.0).unwrap();
            let _ = ed.render_view(&mut c, &binding.model());
            c
        };
        let _ = render();
        let st = steps(&[("sync", "1/4"), ("fade", "8"), ("mix", "100")]);
        let _song = Playing::at(Some(120.0));
        let _ = run_effect_events::<Stutter>(RATE, &PARAMS, &st, &song(RATE, 48_000), 128, None, &[], binding.telemetry.as_ref());
        let ph = binding.telemetry.extra_readout(0).expect("playhead published");
        assert!((0.0..=1.0).contains(&ph) && ph > 0.0, "the DSP publishes where the cell really is: {ph}");
        let plot = ed.frame().plot.unwrap();
        let pixels = |c: &os_ui::Canvas| -> Vec<(u8, u8, u8, u8)> {
            let mut v = Vec::new();
            for y in plot.y as u32..plot.bottom() as u32 { for x in plot.x as u32..plot.right() as u32 { if let Some(px) = c.pixmap.pixel(x, y) { v.push((px.red(), px.green(), px.blue(), px.alpha())); } } }
            v
        };
        let a = render();
        binding.telemetry.set_extra_readout(0, 0.85);
        binding.telemetry.set_extra_readout(1, 2.0);
        let b = render();
        let changed = pixels(&a).iter().zip(&pixels(&b)).filter(|(x, y)| x != y).count();
        assert!(changed > 20, "the playhead follows the real cell phase ({changed} pixels changed)");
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
    fn every_handle_of_the_picture_moves_what_it_says() {
        aq_suite::picture::proof::<Plugin>(grips);
    }
}
