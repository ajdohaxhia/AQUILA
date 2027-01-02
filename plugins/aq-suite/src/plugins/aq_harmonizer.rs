// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Harmonizer: a four-voice diatonic harmonizer. It listens to the note being played, finds its place in the chosen
//! key and scale, and sings up to four more notes of that scale above or below it — a third, a fifth, an octave, a
//! fourth below — each with its own pan and its own delay, with the formants of the voice kept where they are. A slow
//! modulation wavers the harmony in time with the song, and Sync ties both the waver and the per-voice delays to the
//! place in the bar.
//!
//! The voices are moved by `aq_suite::voices`, whose sources are named there. The note is found with a normalised
//! autocorrelation on a decimated copy of the input (P. McLeod and G. Wyvill, "A smarter way to find pitch", ICMC 2005,
//! for the normalisation and the preference for the shortest strong period), has to be heard twice, and stays through the
//! consonants. Diatonic harmony follows the scale-degree arithmetic of common-practice harmony (A. Schoenberg, "Theory of
//! Harmony", 1911). The dry sound is delayed by as much as the voices, so that everything lines up.
//!
//! The picture is a keyboard: the light is the note that is sung, and from it an arch to each voice that answers. The dots
//! are the notes of the scale, the larger ones its key; a click on a key of the keyboard chooses it.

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
use aq_ui::{AqAct, AqLayout, AqMouse, AqPaint, AqSpec, AqTab, AqTool, Param, Readout, Visualizer};
use os_ui::{Font, Rect};

const P_KEY: usize = 1;
const P_SCALE: usize = 2;
const P_VOICE: [usize; 4] = [3, 4, 5, 6];
const P_SYNC: usize = 7;
const P_RATE: usize = 8;
const P_MOD: usize = 9;
const P_MIX: usize = 10;
const P_OUT: usize = 11;
const P_PAN: [usize; 4] = [12, 13, 14, 15];
const P_DELAY: [usize; 4] = [16, 17, 18, 19];

const KEY_NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
const SCALE_NAMES: [&str; 6] = ["Major", "Minor", "Dorian", "Mixolydian", "Pentatonic", "Chromatic"];
const SCALES: [&[i32]; 6] = [
    &[0, 2, 4, 5, 7, 9, 11],
    &[0, 2, 3, 5, 7, 8, 10],
    &[0, 2, 3, 5, 7, 9, 10],
    &[0, 2, 4, 5, 7, 9, 10],
    &[0, 2, 4, 7, 9],
    &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11],
];
const VOICE_NAMES: [&str; 16] = ["Off", "Unison", "2nd", "3rd", "4th", "5th", "6th", "7th", "Octave", "-2nd", "-3rd", "-4th", "-5th", "-6th", "-7th", "-8ve"];
/// Scale degrees each voice choice adds; index 0 is Off.
const VOICE_DEG: [i32; 16] = [0, 0, 1, 2, 3, 4, 5, 6, 7, -1, -2, -3, -4, -5, -6, -7];
const SYNC_NAMES: [&str; 7] = ["Free", "1/1", "1/2", "1/4", "1/4T", "1/8", "1/16"];
/// Beats in a modulation for each Sync choice; 0 runs at Rate.
const CYCLE: [f64; 7] = [0.0, 4.0, 2.0, 1.0, 2.0 / 3.0, 0.5, 0.25];

/// Level of each harmony voice before the mix.
const VOICE_GAIN: f32 = 0.9;
/// Modulation at 100 %: this many cents each way.
const MOD_CENTS: f32 = 25.0;
/// The longest per-voice delay, in milliseconds.
const MAX_DELAY_MS: f32 = 950.0;

pub const PARAMS: [Param; 20] = [
    power("bypass"),
    names("key", "Key", &KEY_NAMES, 0),
    names("scale", "Scale", &SCALE_NAMES, 0),
    names("v1", "Voice 1", &VOICE_NAMES, 3),
    names("v2", "Voice 2", &VOICE_NAMES, 5),
    names("v3", "Voice 3", &VOICE_NAMES, 8),
    names("v4", "Voice 4", &VOICE_NAMES, 0),
    names("sync", "Sync", &SYNC_NAMES, 0),
    Param { id: "rate", name: "Rate", scale: aq_ui::Scale::Even { min: 0.2, max: 8.0, steps: 78, digits: 1, unit: " Hz", low: "" }, start: 8 },
    percent("mod", "Mod", 0, 100, 15),
    percent("mix", "Mix", 0, 100, 20),
    // +2 dB at the start: the default 20 % wet blend leaves the dry at 0.8 (-1.9 dB), so the default state opens level with the sound going in (P2 within 1 dB). Every preset sets its own Output.
    decibels("output", "Output", -12, 12, 2),
    percent("p1", "Pan 1", -100, 100, 0),
    percent("p2", "Pan 2", -100, 100, 0),
    percent("p3", "Pan 3", -100, 100, 0),
    percent("p4", "Pan 4", -100, 100, 0),
    Param { id: "d1", name: "Delay 1", scale: aq_ui::Scale::Even { min: 0.0, max: 120.0, steps: 120, digits: 0, unit: " ms", low: "Off" }, start: 0 },
    Param { id: "d2", name: "Delay 2", scale: aq_ui::Scale::Even { min: 0.0, max: 120.0, steps: 120, digits: 0, unit: " ms", low: "Off" }, start: 0 },
    Param { id: "d3", name: "Delay 3", scale: aq_ui::Scale::Even { min: 0.0, max: 120.0, steps: 120, digits: 0, unit: " ms", low: "Off" }, start: 0 },
    Param { id: "d4", name: "Delay 4", scale: aq_ui::Scale::Even { min: 0.0, max: 120.0, steps: 120, digits: 0, unit: " ms", low: "Off" }, start: 0 },
];

const TABS: &[AqTab] = &[
    AqTab::new("Key", &["key", "scale"]),
    AqTab::new("Voices", &["v1", "v2", "v3", "v4"]),
    AqTab::new("Space", &["p1", "p2", "p3", "p4"]),
    AqTab::new("Time", &["d1", "d2", "d3", "d4"]),
    AqTab::new("Motion", &["sync", "rate", "mod", "mix", "output"]),
];

const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope)
    .with_title("VOICES")
    .with_columns(5)
    .with_readouts(&[Readout::OutLevel])
    .with_custom(draw)
    .with_tool(AqTool { params: &[], act });

aq_ui::aq_spec! {
    name: "AQ Harmonizer",
    short: "Harmonizer",
    about: "Four-voice diatonic harmonizer with formant preservation, scale selection, per-voice pan and delay",
    category: "Pitch",
    family: Modulation,
    size: Standard,
    params: PARAMS,
    layout: LAYOUT,
    macros: &[],
    tabs: TABS,
    hq: None,
    power: Some("bypass"),
    keyboard: false,
    diagnostics: &[],
}

pub const PRESETS: PresetTable = &[
    ("Clean Third", &[("v2", "Off"), ("v3", "Off"), ("v4", "Off"), ("mod", "0"), ("mix", "25"), ("output", "2")]),
    ("Major Thirds", &[("sync", "1/4"), ("mod", "20"), ("v4", "Off"), ("p1", "-50"), ("p2", "50"), ("d2", "15"), ("mix", "60"), ("output", "-1")]),
    ("Minor Choir", &[("key", "A"), ("scale", "Minor"), ("sync", "1/2"), ("mod", "15"), ("v4", "Off"), ("p1", "-70"), ("p3", "70"), ("d2", "20"), ("d3", "40"), ("mix", "65"), ("output", "-3")]),
    ("Four Part", &[("key", "G"), ("sync", "1/4"), ("mod", "10"), ("v4", "-3rd"), ("p1", "-80"), ("p2", "-30"), ("p3", "30"), ("p4", "80"), ("d2", "10"), ("d3", "20"), ("d4", "30"), ("mix", "65"), ("output", "-3")]),
    ("Dorian Drift", &[("key", "D"), ("scale", "Dorian"), ("sync", "1/4"), ("mod", "55"), ("v3", "7th"), ("v4", "Off"), ("mix", "60"), ("output", "-2")]),
    ("Mixolydian Band", &[("key", "G"), ("scale", "Mixolydian"), ("sync", "1/8"), ("mod", "25"), ("v4", "Off"), ("mix", "65"), ("output", "-2")]),
    ("Pentatonic Sparkle", &[("scale", "Pentatonic"), ("sync", "1/4"), ("mod", "30"), ("v1", "5th"), ("v2", "Octave"), ("v3", "2nd"), ("v4", "Off"), ("p2", "-60"), ("p3", "60"), ("d1", "10"), ("d2", "20"), ("mix", "55"), ("output", "-2")]),
    ("Chromatic Robot", &[("scale", "Chromatic"), ("sync", "1/16"), ("mod", "80"), ("v1", "2nd"), ("v2", "5th"), ("v3", "Off"), ("v4", "Off"), ("mix", "60"), ("output", "0.5")]),
    ("Down Thirds", &[("sync", "1/4"), ("mod", "12"), ("v1", "-3rd"), ("v2", "-5th"), ("v3", "Off"), ("v4", "Off"), ("mix", "60"), ("output", "-1")]),
    ("Octave Stack", &[("sync", "1/2"), ("mod", "15"), ("v1", "Octave"), ("v2", "-8ve"), ("v3", "5th"), ("v4", "Off"), ("mix", "60"), ("output", "-0.5")]),
    ("E Minor Slow", &[("key", "E"), ("scale", "Minor"), ("sync", "1/1"), ("mod", "40"), ("v3", "Off"), ("v4", "Off"), ("p1", "-40"), ("p2", "40"), ("d2", "25"), ("mix", "60"), ("output", "-1")]),
    ("Talking Thirds", &[("key", "D"), ("scale", "Minor"), ("sync", "1/4"), ("mod", "20"), ("v1", "3rd"), ("v2", "3rd"), ("v3", "5th"), ("v4", "Off"), ("p1", "-80"), ("p2", "80"), ("d2", "25"), ("mix", "60"), ("output", "-2")]),
    ("Wide Fifths", &[("sync", "1/8"), ("mod", "30"), ("v1", "5th"), ("v2", "Octave"), ("v3", "Off"), ("v4", "Off"), ("p1", "-100"), ("p2", "100"), ("d1", "20"), ("d2", "40"), ("mix", "65"), ("output", "0.5")]),
    ("Free Halo", &[("key", "F"), ("rate", "1.4"), ("mod", "60"), ("v4", "Off"), ("d1", "20"), ("d2", "40"), ("mix", "60"), ("output", "-1")]),
    ("Soft Fifth", &[("key", "A"), ("scale", "Minor"), ("sync", "1/2"), ("mod", "10"), ("v1", "5th"), ("v2", "Off"), ("v3", "Off"), ("v4", "Off"), ("mix", "45"), ("output", "1")]),
];

// ------------------------------------------------------------------------------------------------------- the window

/// The keys that are shown: four octaves from a low C.
const LOWEST: i32 = 36;
const HIGHEST: i32 = 84;

fn board(r: Rect) -> Rect { Rect::new(r.x + 6.0, r.y + 0.52 * r.h, r.w - 12.0, 0.48 * r.h - 4.0) }

fn grips(_: Rect, _: Value) -> Vec<Grip> { Vec::new() }

fn act(a: &mut AqAct) {
    if let (AqMouse::Press { .. }, Some(key)) = (a.mouse, picture::key_under(board(a.plot), LOWEST, HIGHEST, a.x, a.y)) { a.set.push((PARAMS[P_KEY].id, key.rem_euclid(12))); }
}

fn draw(p: &mut AqPaint) {
    let (r, b) = (p.plot, board(p.plot));
    let (key, scale) = (p.value("key").round() as i32, SCALES[(p.value("scale").round() as usize).min(SCALES.len() - 1)]);
    let sung = p.telemetry.extra_readout(0).filter(|v| v.is_finite() && *v >= 0.0).map(|v| v.round() as i32);
    let from = sung.unwrap_or(60 + key);
    let heard = p.telemetry.curve(1);
    let voice = |v: usize| {
        // Before anything is heard: where the voice would be from the key.
        let choice = (p.value(PARAMS[P_VOICE[v]].id).round() as usize).min(15);
        let shift = heard.get(v).copied().filter(|x| x.is_finite() && sung.is_some()).unwrap_or(diatonic_shift(-1, VOICE_DEG[choice], key, 0));
        (choice > 0).then_some(from + shift.round() as i32)
    };
    let voices: Vec<(usize, i32)> = (0..4).filter_map(|v| voice(v).map(|n| (v, n))).collect();
    let (accent, second) = (p.ink(p.accent), p.ink(p.secondary));
    // Four who sing behind the keys: in the light, those that have a part.
    let stage = machine::BUSTS.within(Rect::new(r.x + 8.0, r.y - 2.0, r.w - 16.0, b.y - r.y + 8.0), 0.0);
    for (v, (from, to)) in [(0.0f32, 0.160f32), (0.172, 0.386), (0.400, 0.668), (0.686, 1.0)].into_iter().enumerate() {
        let light = if p.bypassed { 0.15 } else if voices.iter().any(|(k, _)| *k == v) { 0.95 } else { 0.24 };
        machine::BUSTS.part(p.c, Rect::new(stage.x + from * stage.w, stage.y, (to - from) * stage.w, stage.h), Rect::new(from, 0.0, to - from, 1.0), light);
    }
    picture::keyboard(p.c, b, LOWEST, HIGHEST, &|n| if sung == Some(n) { Some(second) } else if voices.iter().any(|(_, v)| *v == n) { Some(accent) } else { None });
    for n in LOWEST..=HIGHEST {
        let pc = (n - key).rem_euclid(12);
        if !scale.contains(&pc) { continue; }
        let (k, black) = picture::key_at(b, LOWEST, HIGHEST, n);
        p.c.fill_circle(k.cx(), k.bottom() - if black { 7.0 } else { 9.0 }, if pc == 0 { 3.4 } else { 2.0 }, if pc == 0 { accent } else { picture::clear(if black { 0xffffff } else { 0x101216 }, 0.45) });
    }
    let x = |n: i32| picture::key_at(b, LOWEST, HIGHEST, n.clamp(LOWEST, HIGHEST)).0.cx();
    let (low, top) = (b.y - 3.0, r.y + 16.0);
    for (v, n) in &voices {
        let (a, z) = (x(from), x(*n));
        let rise = (low - top) * (0.45 + 0.55 * ((z - a).abs() / (0.30 * b.w)).min(1.0));
        let arch: Vec<(f32, f32)> = (0..=24).map(|k| { let t = k as f32 / 24.0; (a + (z - a) * t, low - rise * (std::f32::consts::PI * t).sin().max(0.0).powf(0.8)) }).collect();
        p.c.rounded_polyline(&arch, 2.0, accent.with_alpha(150));
        let (at, up) = (z, low - 11.0 - if a == z { 12.0 + 20.0 * *v as f32 } else { 0.0 });
        picture::glow(p.c, at, up, 20.0, accent.with_alpha(90));
        p.c.fill_circle(at, up, 9.0, accent);
        p.c.text_center(Font::new(11).bold(), Rect::new(at - 9.0, up - 7.0, 18.0, 14.0), picture::rgb(picture::INK), &(v + 1).to_string());
    }
    picture::glow(p.c, x(from), low, 26.0, second.with_alpha(if sung.is_some() { 190 } else { 50 }));
    p.c.fill_circle(x(from), low, 5.0, second.with_alpha(if sung.is_some() { 255 } else { 110 }));
    if let Some(n) = p.mouse.and_then(|m| picture::key_under(b, LOWEST, HIGHEST, m.0, m.1)) {
        let k = picture::key_at(b, LOWEST, HIGHEST, n).0;
        picture::say(p, k.cx(), k.y + 6.0, &format!("Key {}", KEY_NAMES[n.rem_euclid(12) as usize]));
    }
    picture::asleep(p);
}

// -------------------------------------------------------------------------------------------------------- the sound

const STRIDE: usize = 16;
/// The autocorrelation window on the decimated input: 512 points ≈ 43 ms.
const DS: usize = 512;

/// The diatonic shift in semitones for a voice offset, given the detected note, the key and the scale.
fn diatonic_shift(detected: i32, offset: i32, key: i32, scale: usize) -> f32 {
    let sc = SCALES[scale.min(SCALES.len() - 1)];
    let len = sc.len() as i32;
    if detected < 0 {
        // No note to follow: the interval of the scale from its root.
        let k = offset.rem_euclid(len);
        let oct = offset.div_euclid(len);
        return (12 * oct + sc[k as usize]) as f32;
    }
    let rel = detected - key;
    let oct_n = rel.div_euclid(12);
    let pc = rel.rem_euclid(12);
    let mut d = 0i32;
    for (i, t) in sc.iter().enumerate() {
        if *t <= pc { d = i as i32; }
    }
    let degree = oct_n * len + d + offset;
    let target = key + 12 * degree.div_euclid(len) + sc[degree.rem_euclid(len) as usize];
    (target - detected) as f32
}

pub struct Harmonizer {
    rate: f32,
    bank: Voices<4>,
    /// How much later it comes out, in samples.
    late: usize,
    /// The note that was heard last, until it is heard twice.
    maybe: i32,
    dry: [DelayLine; 2],
    delay: [DelayLine; 4],
    shift_now: [f32; 4],
    gain_now: [f32; 4],
    pan_now: [f32; 4],
    delay_now: [f32; 4],
    mod_now: f32,
    mix: f32,
    out_gain: f32,
    phase: f64,
    fresh: bool,
    since: usize,
    local: u64,
    /// Pitch tracking.
    decim: usize,
    ds_ring: [f32; DS],
    ds_at: usize,
    ds_count: u64,
    detected: i32,
    decim_counter: usize,
    /// What the window shows.
    last_voices: [f32; 16],
}

impl Harmonizer {
    fn follow(&mut self, p: &ParamView<'_>) {
        let glide = |tau: f32| if self.fresh { 1.0 } else { 1.0 - (-(STRIDE as f32) / (tau * self.rate)).exp() };
        self.mod_now += (p.f(P_MOD) / 100.0 - self.mod_now) * glide(0.02);
        self.mix += (p.f(P_MIX) / 100.0 - self.mix) * glide(0.02);
        self.out_gain += (10f32.powf(p.f(P_OUT) / 20.0) - self.out_gain) * glide(0.02);
        self.fresh = false;
    }

    /// Normalised autocorrelation on the decimated window: the strongest short period that is not an octave below.
    fn detect(&mut self) {
        if self.ds_count < DS as u64 { return; }
        let mut lin = [0.0f32; DS];
        for k in 0..DS { lin[k] = self.ds_ring[(self.ds_at + k) % DS]; }
        let r0: f64 = lin.iter().map(|x| f64::from(*x).powi(2)).sum();
        // Between two words, and on a consonant, the last note stays: the voices wait there.
        if r0 < 1e-7 { return; }
        let fs_d = f64::from(self.rate) / self.decim as f64;
        let min_lag = ((fs_d / 1_000.0).floor() as usize).max(4);
        let max_lag = ((fs_d / 70.0).ceil() as usize).min(DS - 3);
        if max_lag <= min_lag + 2 { return; }
        let mut r = [0.0f64; DS];
        for lag in min_lag..=max_lag {
            let mut s = 0.0f64;
            for i in 0..DS - lag { s += f64::from(lin[i]) * f64::from(lin[i + lag]); }
            r[lag] = s / r0;
        }
        let mut best = min_lag;
        for lag in min_lag..=max_lag { if r[lag] > r[best] { best = lag; } }
        if r[best] < 0.5 { return; }
        // Prefer the shortest strong period: the first local maximum nearly as high as the tallest.
        for lag in min_lag + 1..best {
            if r[lag] >= r[lag - 1] && r[lag] >= r[lag + 1] && r[lag] >= 0.9 * r[best] { best = lag; break; }
        }
        let (a, b, c) = (r[best - 1], r[best], r[best + 1]);
        let denom = a - 2.0 * b + c;
        let delta = if denom.abs() > 1e-12 { 0.5 * (a - c) / denom } else { 0.0 };
        let lag_f = best as f64 + delta.clamp(-0.5, 0.5);
        let hz = fs_d / lag_f;
        let midi = 69.0 + 12.0 * (hz / 440.0).log2();
        if !(20.0..=120.0).contains(&midi) { return; }
        let note = midi.round() as i32;
        if note == self.maybe || self.detected < 0 { self.detected = note; }
        self.maybe = note;
    }
}

impl AqEffect for Harmonizer {
    fn new(rate: f32) -> Self {
        let decim = ((rate / 12_000.0).round() as usize).max(1);
        Harmonizer {
            rate,
            bank: Voices::new(rate),
            late: Voices::<4>::latency(rate),
            maybe: -1,
            dry: [0, 1].map(|_| DelayLine::new(Voices::<4>::latency(rate) + 8)),
            delay: std::array::from_fn(|_| DelayLine::from_ms(rate, MAX_DELAY_MS + 40.0)),
            shift_now: [0.0; 4],
            gain_now: [0.0; 4],
            pan_now: [0.0; 4],
            delay_now: [0.0; 4],
            mod_now: 0.15,
            mix: 0.3,
            out_gain: 1.0,
            phase: 0.0,
            fresh: true,
            since: 0,
            local: 0,
            decim,
            ds_ring: [0.0; DS],
            ds_at: 0,
            ds_count: 0,
            detected: -1,
            decim_counter: 0,
            last_voices: [f32::NAN; 16],
        }
    }

    fn reset(&mut self) {
        self.bank.reset();
        self.maybe = -1;
        self.dry.iter_mut().for_each(DelayLine::reset);
        self.delay.iter_mut().for_each(DelayLine::reset);
        self.shift_now = [0.0; 4];
        self.gain_now = [0.0; 4];
        self.pan_now = [0.0; 4];
        self.delay_now = [0.0; 4];
        self.mod_now = 0.15;
        self.mix = 0.3;
        self.out_gain = 1.0;
        self.phase = 0.0;
        self.fresh = true;
        self.since = 0;
        self.local = 0;
        self.ds_ring = [0.0; DS];
        self.ds_at = 0;
        self.ds_count = 0;
        self.detected = -1;
        self.decim_counter = 0;
        self.last_voices = [f32::NAN; 16];
    }

    fn latency(&self) -> u32 { self.late as u32 }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], cx: &mut ProcessCtx<'_>) {
        let p = cx.params;
        let n = left.len().min(right.len());
        let rate = f64::from(self.rate);
        let tempo = f64::from(cx.tempo.clamp(20.0, 999.0));
        let sync = p.i(P_SYNC).clamp(0, 6) as usize;
        let key = p.i(P_KEY).clamp(0, 11);
        let scale = p.i(P_SCALE).clamp(0, 5) as usize;
        let choice: [usize; 4] = std::array::from_fn(|v| p.i(P_VOICE[v]).clamp(0, 15) as usize);
        let beats_start = cx.beats;
        let beat_step = tempo / 60.0 / rate;
        let first_block = self.since == 0;
        if first_block && self.fresh {
            self.mod_now = p.f(P_MOD) / 100.0;
            self.mix = p.f(P_MIX) / 100.0;
            self.out_gain = 10f32.powf(p.f(P_OUT) / 20.0);
            for v in 0..4 {
                let shift = if choice[v] == 0 { 0.0 } else { diatonic_shift(-1, VOICE_DEG[choice[v]], key, scale) };
                self.shift_now[v] = shift;
                self.gain_now[v] = if choice[v] == 0 { 0.0 } else { VOICE_GAIN };
                self.pan_now[v] = p.f(P_PAN[v]) / 100.0;
                let d = p.f(P_DELAY[v]);
                self.delay_now[v] = if sync > 0 { (f64::from(d) / 100.0 * 60.0 / tempo * 1000.0) as f32 } else { d };
            }
            self.delay_now.iter_mut().for_each(|d| *d = d.min(MAX_DELAY_MS));
        }
        let k_shift = (1.0 - (-1.0 / (0.025 * rate)).exp()) as f32;
        let k_gain = (1.0 - (-1.0 / (0.015 * rate)).exp()) as f32;
        let k_pan = (1.0 - (-1.0 / (0.020 * rate)).exp()) as f32;
        let k_delay = (1.0 - (-1.0 / (0.030 * rate)).exp()) as f32;
        for i in 0..n {
            if self.since % STRIDE == 0 { self.follow(&p); }
            // Pitch tracking and voice targets, a few hundred samples apart.
            let m_in = 0.5 * (left[i] + right[i]);
            self.decim_counter += 1;
            if self.decim_counter >= self.decim {
                self.decim_counter = 0;
                self.ds_ring[self.ds_at] = m_in;
                self.ds_at = (self.ds_at + 1) % DS;
                self.ds_count += 1;
            }
            if self.since % 512 == 0 && self.since > 0 { self.detect(); }
            // The modulation phase: the song's place with Sync, the clock free.
            if sync > 0 {
                if let Some(b0) = beats_start {
                    self.phase = ((b0 + i as f64 * beat_step) / CYCLE[sync]).rem_euclid(1.0);
                } else {
                    let hz = tempo / 60.0 / CYCLE[sync];
                    self.phase = (self.phase + hz / rate).fract();
                }
            } else {
                self.phase = (self.phase + f64::from(p.f(P_RATE)) / rate).fract();
            }
            let wave = (TAU * self.phase).sin() as f32;
            let cents = self.mod_now * MOD_CENTS * wave;
            // Targets for this sample.
            let mut to = [Shift { on: false, pitch: 1.0, vowel: 1.0, robot: 0.0 }; 4];
            for v in 0..4 {
                let target_shift = if choice[v] == 0 { 0.0 } else { diatonic_shift(self.detected, VOICE_DEG[choice[v]], key, scale) };
                let target_gain = if choice[v] == 0 { 0.0 } else { VOICE_GAIN };
                let d = p.f(P_DELAY[v]);
                let target_delay = if sync > 0 { (f64::from(d) / 100.0 * 60.0 / tempo * 1000.0) as f32 } else { d };
                self.shift_now[v] += (target_shift - self.shift_now[v]) * k_shift;
                self.gain_now[v] += (target_gain - self.gain_now[v]) * k_gain;
                self.pan_now[v] += (p.f(P_PAN[v]) / 100.0 - self.pan_now[v]) * k_pan;
                self.delay_now[v] += (target_delay.min(MAX_DELAY_MS) - self.delay_now[v]) * k_delay;
                let semis = self.shift_now[v] + cents / 100.0;
                to[v] = Shift { on: self.gain_now[v] > 1e-4 || target_gain > 0.0, pitch: 2f32.powf(semis / 12.0), ..to[v] };
            }
            let voices = self.bank.tick(m_in, &to);
            // Dry path, delayed by the same latency as the shifter.
            self.dry[0].write(left[i]);
            self.dry[1].write(right[i]);
            let dl = self.dry[0].read_linear(self.late as f32);
            let dr = self.dry[1].read_linear(self.late as f32);
            // Each voice: its level, its delay, its pan.
            let (mut wl, mut wr) = (0.0f32, 0.0f32);
            for v in 0..4 {
                let g = self.gain_now[v];
                if g <= 1e-5 && voices[v].abs() < 1e-6 { continue; }
                self.delay[v].write(voices[v]);
                let d_samp = (self.delay_now[v].clamp(0.0, MAX_DELAY_MS) * 0.001 * self.rate).min(self.delay[v].max_delay() as f32 - 2.0);
                let dv = self.delay[v].read_linear(d_samp);
                let theta = (self.pan_now[v].clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
                let (s, c) = theta.sin_cos();
                let out = dv * g;
                wl += out * c * std::f32::consts::SQRT_2;
                wr += out * s * std::f32::consts::SQRT_2;
            }
            let mix = self.mix;
            let gain = self.out_gain;
            left[i] = flush(soft_limit((dl * (1.0 - mix) + wl * mix) * gain, 0.9, 0.999));
            right[i] = flush(soft_limit((dr * (1.0 - mix) + wr * mix) * gain, 0.9, 0.999));
            // What the window shows: where each voice really is.
            for v in 0..4 {
                self.last_voices[v] = self.shift_now[v];
                self.last_voices[4 + v] = self.pan_now[v];
                self.last_voices[8 + v] = if choice[v] == 0 { 0.0 } else { self.gain_now[v] };
                self.last_voices[12 + v] = self.delay_now[v];
            }
            self.since = self.since.wrapping_add(1);
            self.local += 1;
        }
        if n > 0 {
            cx.telemetry.curve(1, &self.last_voices);
            cx.telemetry.readout(readout::EXTRA_1, self.detected as f32);
            cx.telemetry.readout(readout::EXTRA_2, self.mod_now * MOD_CENTS * (TAU * self.phase).sin() as f32);
        }
    }
}

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-harmonizer";
    const VST3_ID: [u8; 16] = [0xa3, 0x98, 0xa9, 0x69, 0x07, 0x10, 0x9c, 0x29, 0x91, 0x04, 0x3f, 0x19, 0x07, 0x79, 0x14, 0x8a];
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
    type Dsp = Harmonizer;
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
        run_effect::<Harmonizer>(RATE, &PARAMS, &steps(settings), input, 256, None)
    }

    fn peak_in(v: &[f32], lo: f64, hi: f64) -> f64 {
        let bins = spectrum(v);
        let each = f64::from(RATE) / (2.0 * bins.len() as f64);
        bins.iter().enumerate().filter(|(k, _)| { let f = *k as f64 * each; f >= lo && f <= hi }).max_by(|a, b| a.1.total_cmp(&b.1)).map(|(k, _)| k as f64 * each).unwrap_or(0.0)
    }

    fn one_voice(v: usize, name: &'static str, key: &'static str, scale: &'static str) -> &'static [(&'static str, &'static str)] {
        let mut s: Vec<(&'static str, &'static str)> = vec![("key", key), ("scale", scale), ("mod", "0"), ("mix", "100"), ("output", "-6"), ("sync", "Free")];
        for k in 0..4 {
            s.push((["v1", "v2", "v3", "v4"][k], if k == v { name } else { "Off" }));
        }
        Box::leak(s.into_boxed_slice())
    }

    #[test]
    fn gate1_harmonizer() {
        let profile = FxProfile { tail_s: 0.6, max_peak: 2.5, latency_48k: 2_047, click_limit: 1.5, presets: (12, 20), song: Some(120.0), probe: 65_536, ..FxProfile::BASE };
        audit_effect::<Harmonizer>("AQ Harmonizer", &PARAMS, PRESETS, &profile);
    }

    #[test]
    fn the_diatonic_scale_is_measured_in_cents() {
        // C major: a third above C is E (+400 ct); a third above D is F# (+400, D major has F#); a third above F is A; a fifth is +700 everywhere. In E major, a third below E is C#.
        let cases: &[(&str, &str, &str, f64, f64)] = &[
            ("3rd", "C", "Major", 261.63, 329.63),
            ("3rd", "D", "Major", 293.66, 369.99),
            ("3rd", "F", "Major", 349.23, 440.00),
            ("5th", "C", "Major", 261.63, 392.00),
            ("5th", "E", "Major", 329.63, 493.88),
            ("3rd", "A", "Minor", 440.00, 523.25),
            ("3rd", "C", "Minor", 261.63, 311.13),
            ("Octave", "C", "Major", 261.63, 523.25),
            ("-3rd", "E", "Major", 329.63, 277.18),
            ("7th", "C", "Major", 261.63, 493.88),
        ];
        for (name, key, scale, hz, want) in cases {
            let out = play(one_voice(0, name, key, scale), &Stereo::from_mono(sine(*hz, 0.4, 2 * 48_000, RATE)));
            let got = exact_pitch(&out.l[30_000..72_000], RATE, *want);
            let cents = cents_over(got, *hz);
            let expect = cents_over(*want, *hz);
            assert!((cents - expect).abs() < 2.0, "{name} in {key} {scale} above {hz} Hz: measured {got:.2} Hz ({cents:+.1} ct), want {want:.2} Hz ({expect:+.1} ct)");
        }
        // Dorian and pentatonic have their own intervals.
        let dorian = play(one_voice(0, "3rd", "D", "Dorian"), &Stereo::from_mono(sine(293.66, 0.4, 2 * 48_000, RATE)));
        let got = exact_pitch(&dorian.l[30_000..72_000], RATE, 349.23);
        assert!((cents_over(got, 293.66) - 300.0).abs() < 2.0, "D Dorian third is F: {:.1} ct", cents_over(got, 293.66));
        // A fourth in C major is F (+500 ct); in C pentatonic it is G (+700 ct).
        let major4 = play(one_voice(0, "4th", "C", "Major"), &Stereo::from_mono(sine(261.63, 0.4, 2 * 48_000, RATE)));
        let got4 = exact_pitch(&major4.l[30_000..72_000], RATE, 349.23);
        assert!((cents_over(got4, 261.63) - 500.0).abs() < 2.0, "C major fourth is F: {:.1} ct", cents_over(got4, 261.63));
        let penta = play(one_voice(0, "4th", "C", "Pentatonic"), &Stereo::from_mono(sine(261.63, 0.4, 2 * 48_000, RATE)));
        let got = exact_pitch(&penta.l[30_000..72_000], RATE, 392.00);
        assert!((cents_over(got, 261.63) - 700.0).abs() < 2.0, "C pentatonic fourth is G: {:.1} ct", cents_over(got, 261.63));
    }

    #[test]
    fn formants_are_preserved_under_an_octave_and_the_voices_pan_and_delay() {
        // A vowel-like source with peaks at 700, 1220 and 2600 Hz; the octave voice keeps those formants.
        use aq_dsp::filter::{Svf, SvfParams};
        let noise = white_noise(0x73, 1.0, 2 * 48_000);
        let mut b1 = Svf::new();
        let mut b2 = Svf::new();
        let mut b3 = Svf::new();
        let mut src = vec![0.0f32; 2 * 48_000];
        let (p1, p2, p3) = (SvfParams::new(RATE, 700.0, 6.0), SvfParams::new(RATE, 1_220.0, 7.0), SvfParams::new(RATE, 2_600.0, 9.0));
        for (i, s) in src.iter_mut().enumerate() {
            let x = noise[i] * 0.5;
            *s = 0.5 * (b1.process_with(x, &p1).band + 0.8 * b2.process_with(x, &p2).band + 0.5 * b3.process_with(x, &p3).band);
        }
        let source = Stereo::from_mono(src.clone());
        let original: Vec<f64> = [700.0, 1_220.0, 2_600.0].iter().map(|f| peak_in(&src[48_000..65_384], f * 0.75, f * 1.3)).collect();
        let out = play(one_voice(0, "Octave", "C", "Major"), &source);
        for (band, want) in original.iter().enumerate() {
            let got = peak_in(&out.l[48_384..65_384], want * 0.6, want * 1.6);
            assert!((got - want).abs() <= want * 0.15, "formant {band}: {got:.0} Hz, input {want:.0} Hz");
        }
        // Per-voice pan: the third on the left, the fifth on the right.
        let st = steps(&[("v1", "3rd"), ("v2", "5th"), ("v3", "Off"), ("v4", "Off"), ("p1", "-100"), ("p2", "100"), ("mod", "0"), ("mix", "100"), ("output", "-6"), ("sync", "Free")]);
        let out = play(Box::leak(vec![("v1", "3rd"), ("v2", "5th"), ("v3", "Off"), ("v4", "Off"), ("p1", "-100"), ("p2", "100"), ("mod", "0"), ("mix", "100"), ("output", "-6"), ("sync", "Free")].into_boxed_slice()), &Stereo::from_mono(sine(261.63, 0.35, 2 * 48_000, RATE)));
        let _ = st;
        let w = 30_000..72_000;
        let (l3, l5) = (level_at(&out.l[w.clone()], 329.63, RATE), level_at(&out.l[w.clone()], 392.0, RATE));
        let (r3, r5) = (level_at(&out.r[w.clone()], 329.63, RATE), level_at(&out.r[w.clone()], 392.0, RATE));
        assert!(l3 > l5 * 5.0 && r5 > r3 * 5.0, "third left, fifth right: L {l3:.3}/{l5:.3}, R {r3:.3}/{r5:.3}");
        // Per-voice delay: one voice, free: a 40 ms delay moves the onset by about 1920 samples.
        let onset = |settings: &'static [(&'static str, &'static str)]| -> usize {
            let mut input = Stereo::silence(48_000);
            let burst = sine(440.0, 0.4, 4_800, RATE);
            for i in 0..4_800 { input.l[1_000 + i] = burst[i]; input.r[1_000 + i] = burst[i]; }
            let out = play(settings, &input);
            let peak = out.l.iter().fold(0f32, |m, x| m.max(x.abs()));
            out.l.iter().position(|x| x.abs() > peak * 0.08).unwrap_or(out.l.len())
        };
        let base: &'static [(&str, &str)] = Box::leak(vec![("v1", "Unison"), ("v2", "Off"), ("v3", "Off"), ("v4", "Off"), ("mod", "0"), ("sync", "Free"), ("mix", "100"), ("output", "-6")].into_boxed_slice());
        let delayed: &'static [(&str, &str)] = Box::leak(vec![("v1", "Unison"), ("v2", "Off"), ("v3", "Off"), ("v4", "Off"), ("mod", "0"), ("sync", "Free"), ("d1", "40 ms"), ("mix", "100"), ("output", "-6")].into_boxed_slice());
        let diff = onset(delayed) as i64 - onset(base) as i64;
        assert!((diff - 1_920).abs() < 600, "a 40 ms voice delay moves the onset by {diff} samples, want ~1920");
        // With Sync the delay is a share of the beat: 40 % of a beat at 120 BPM is 200 ms, at 90 BPM 267 ms.
        let sync_onset = |tempo: f32| -> i64 {
            let st = steps(&[("v1", "Unison"), ("v2", "Off"), ("v3", "Off"), ("v4", "Off"), ("mod", "0"), ("sync", "1/4"), ("d1", "40"), ("mix", "100"), ("output", "-6")]);
            let mut input = Stereo::silence(48_000);
            let burst = sine(440.0, 0.4, 4_800, RATE);
            for i in 0..4_800 { input.l[1_000 + i] = burst[i]; input.r[1_000 + i] = burst[i]; }
            let out = run_effect_events_tempo(&st, &input, tempo);
            let peak = out.l.iter().fold(0f32, |m, x| m.max(x.abs()));
            out.l.iter().position(|x| x.abs() > peak * 0.08).unwrap_or(out.l.len()) as i64
        };
        let (d120, d90) = (sync_onset(120.0), sync_onset(90.0));
        let _ = base;
        assert!(d120 > 6_000 && d90 > d120 + 1_000, "the synced voice delay follows the beat: 120 BPM onset {d120}, 90 BPM {d90}");
    }

    /// Play at another tempo (beats Some), with the dry path absent (mix 100).
    fn run_effect_events_tempo(st: &[i32], input: &Stereo, tempo: f32) -> Stereo {
        let mut dsp = Harmonizer::new(RATE);
        dsp.prepare(RATE);
        dsp.reset();
        let mut out = input.clone();
        let mut at = 0usize;
        let beat_step = f64::from(tempo) / 60.0 / f64::from(RATE);
        while at < out.l.len() {
            let to = (at + 128).min(out.l.len());
            let params = ParamView { steps: st, defs: &PARAMS };
            let mut cx = ProcessCtx { params, rate: RATE, tempo, beats: Some(at as f64 * beat_step), hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
            dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
            at = to;
        }
        out
    }

    #[test]
    fn modulation_follows_the_place_in_the_song() {
        // A lone unison voice wavers ±25 cents at 100 % Mod; at 1/4 and 120 BPM the waver is one beat long.
        let st = steps(&[("v1", "Unison"), ("v2", "Off"), ("v3", "Off"), ("v4", "Off"), ("mod", "100"), ("sync", "1/4"), ("mix", "100"), ("output", "-6")]);
        let mut dsp = Harmonizer::new(RATE);
        dsp.prepare(RATE);
        dsp.reset();
        let mut out = Stereo::from_mono(sine(440.0, 0.4, 48_000, RATE));
        let mut log = Vec::new();
        let mut at = 0usize;
        while at < 48_000 {
            let to = (at + 128).min(48_000);
            let params = ParamView { steps: &st, defs: &PARAMS };
            let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: Some(at as f64 * 2.0 / f64::from(RATE)), hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
            dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
            if std::env::var("HARM_DBG").is_ok() && at >= 5888 && at <= 6400 {
                eprintln!("DBG at={at} to={to} phase={} since={} mod={} beats={:?} st={:?}", dsp.phase, dsp.since, dsp.mod_now, cx.beats, &st[..12.min(st.len())]);
            }
            log.push((to, dsp.last_voices[0], (TAU * dsp.phase).sin() as f32));
            at = to;
        }
        let cents_at = |frame: usize| -> f32 {
            let p = log.iter().find(|(f, _, _)| *f >= frame).map(|(_, _, s)| *s).unwrap_or(0.0);
            p * MOD_CENTS
        };
        assert!((cents_at(6_144) - 25.0).abs() < 0.4, "quarter beat: +25 ct, got {:.2}", cents_at(6_144));
        assert!((cents_at(18_048) + 25.0).abs() < 0.4, "three quarters: -25 ct, got {:.2}", cents_at(18_048));
        assert!(cents_at(12_032).abs() < 0.5, "half beat: at zero, got {:.2}", cents_at(12_032));
        // The audio really wavers: around the quarter beat the 440 Hz tone sits 25 cents up.
        let measure = |from: usize, to: usize, want_ct: f32| -> f32 {
            let hz = exact_pitch(&out.l[from..to], RATE, 440.0 * 2f64.powf(want_ct as f64 / 1200.0));
            cents_over(hz, 440.0) as f32
        };
        let up = measure(5_900, 6_900, cents_at(6_400));
        let down = measure(17_600, 18_600, cents_at(18_100));
        assert!((up - 25.0).abs() < 4.0, "audio near the quarter beat: {up:+.1} ct, want +25");
        assert!((down + 25.0).abs() < 4.0, "audio near three quarters: {down:+.1} ct, want -25");
        // The same place in the song is the same waver, whichever beat the instance started on.
        let at_song = |start_beat: f64, target: usize| -> (f32, f32) {
            let mut dsp = Harmonizer::new(RATE);
            dsp.prepare(RATE);
            dsp.reset();
            let frames = 48_000usize;
            let mut out = Stereo::from_mono(sine(440.0, 0.4, frames, RATE));
            let mut at = 0usize;
            let mut got = (0.0f32, 0.0f32);
            while at < frames {
                let to = (at + 128).min(frames);
                let params = ParamView { steps: &st, defs: &PARAMS };
                let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: Some(start_beat + at as f64 * 2.0 / f64::from(RATE)), hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
                dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                // Wait until the whole 1200-sample measurement window has been processed (the output buffer still
                // holds the dry input after the block being processed).
                if at < target + 600 && to >= target + 600 { got = ((TAU * dsp.phase).sin() as f32, exact_pitch(&out.l[target - 600..target + 600], RATE, 440.0) as f32); }
                at = to;
            }
            got
        };
        let (a_sin, a_hz) = at_song(0.0, 30_000);
        let (b_sin, b_hz) = at_song(0.5, 18_000);
        let (ca, cb) = (cents_over(f64::from(a_hz), 440.0), cents_over(f64::from(b_hz), 440.0));
        assert!((a_sin - b_sin).abs() < 0.01, "same place, same waver: {a_sin:.4} vs {b_sin:.4}");
        assert!((ca - cb).abs() < 3.0, "same audio at the same place: a {ca:+.2} ct, b {cb:+.2} ct");
        assert!((a_sin * MOD_CENTS - 25.0).abs() < 0.5, "beat 1.25 is the top of the waver: {:.1} ct", a_sin * MOD_CENTS);
    }

    #[test]
    fn latency_is_exact_and_silence_stays_silent() {
        let mut dsp = Harmonizer::new(RATE);
        dsp.prepare(RATE);
        dsp.reset();
        assert_eq!(dsp.latency(), 2_047);
        let st = steps(&[("v1", "3rd"), ("v2", "5th"), ("v3", "Octave"), ("v4", "Off"), ("mod", "0"), ("mix", "20")]);
        let frames = 4_000usize;
        let input = Stereo { l: impulse(frames, 100, 0.9), r: impulse(frames, 100, 0.9) };
        let out = run_effect::<Harmonizer>(RATE, &PARAMS, &st, &input, 64, None);
        let top = (0..out.l.len()).max_by(|a, b| out.l[*a].abs().total_cmp(&out.l[*b].abs())).unwrap();
        assert_eq!(top, 100 + 2_047, "the dry path and the voices arrive at the declared latency: peak {top}");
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
            let out = run_effect_events::<Harmonizer>(RATE, &PARAMS, &st, &song_in, 256, None, &[], &NoTelemetry);
            assert!(out.l.iter().chain(&out.r).all(|x| x.is_finite()));
            assert!(out.peak() < 1.0, "{name}: peak {} on a -6 dBFS song", out.peak());
            let sync = st[P_SYNC] as usize;
            let hz = if st[P_MOD] == 0 { 0i64 } else if sync > 0 { (1000.0 / (CYCLE[sync] * 500.0)).round() as i64 } else { (PARAMS[P_RATE].value(st[P_RATE]) * 10.0).round() as i64 };
            let delays: Vec<i64> = (0..4).map(|v| { let d = PARAMS[P_DELAY[v]].value(st[P_DELAY[v]]); if sync > 0 { (d * 5.0).round() as i64 } else { d.round() as i64 } }).collect();
            let mut sig: Vec<i64> = vec![st[P_KEY] as i64, st[P_SCALE] as i64, st[P_VOICE[0]] as i64, st[P_VOICE[1]] as i64, st[P_VOICE[2]] as i64, st[P_VOICE[3]] as i64, hz, st[P_MOD] as i64, st[P_PAN[0]] as i64, st[P_PAN[1]] as i64, st[P_PAN[2]] as i64, st[P_PAN[3]] as i64, st[P_MIX] as i64];
            sig.extend(delays);
            signatures.push(sig);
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
        let steady = play(&[("mod", "15"), ("mix", "60")], &input);
        let natural = max_step(&Stereo { l: steady.l[24_000..36_000].to_vec(), r: steady.r[24_000..36_000].to_vec() });
        let moves: &[(&'static str, &'static str, &'static str)] = &[
            ("v1", "3rd", "5th"), ("v2", "5th", "Off"), ("key", "C", "F"), ("scale", "Major", "Minor"), ("mod", "0", "100"), ("mix", "10", "100"), ("sync", "Free", "1/16"), ("p1", "-80", "80"), ("d2", "Off", "80"),
        ];
        for (id, from, to) in moves {
            let mk = |val: &'static str| -> &'static [(&'static str, &'static str)] {
                let mut v: Vec<(&'static str, &'static str)> = vec![("mod", "15"), ("mix", "60")];
                match v.iter_mut().find(|p| p.0 == *id) {
                    Some(slot) => slot.1 = val,
                    None => v.push((id, val)),
                }
                Box::leak(v.into_boxed_slice())
            };
            let (a, b) = (steps(mk(from)), steps(mk(to)));
            let mut dsp = Harmonizer::new(RATE);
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
        let _ = finite_below;
        let _ = sine;
    }

    #[test]
    fn every_handle_of_the_picture_moves_what_it_says() {
        aq_suite::picture::proof::<Plugin>(grips);
    }
}
