// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! AQ Club Synth — a layered polyphonic club synth for Pop, EDM, Trap and House with genre banks.
//!
//! Every voice is a five-layer stack with its own oscillator character and level: a seven-voice detuned
//! PolyBLEP supersaw (`aq_dsp::osc::Oscillator`, equal-power stereo spread), a saw/pulse brass pair, a
//! pulse + octave-saw lead, an octave-up pluck pair with its own fast decay envelope, and a sine sub one
//! octave below the key. All layers share a velocity-sensitive amp ADSR, a dedicated filter ADSR and one
//! zero-delay-feedback state-variable low-pass per channel (`aq_dsp::filter::Svf`, per-sample cutoff with
//! resonance and envelope/velocity/mod-wheel modulation), so cutoff, resonance and filter envelope are
//! real ZDF filtering rather than a static tone stack.
//!
//! The master chain is: punch transient shaper (fast/slow envelope difference, attack boost + body
//! tightening), tilt tone, stereo chorus (`aq_dsp::delay::Chorus`), tempo-synced cross-feedback stereo
//! delay (`DelayLine`), a three-engine reverb blended by `Reverb Mode` (`Plate`, `Fdn8` hall, `Room`), a
//! tempo-synced trance gate (rate / depth / mix, post-FX so the rhythmic modulation is audible), an M/S
//! `Width` matrix, and a final safe soft limiter. Macros: **Filter** (cutoff/tilt: voice cutoff × master
//! open), **Space** (reverb + delay send), **Width** (stereo side gain), **Punch** (transient shaper),
//! plus **Tone** (tilt) and **Release** (amp/filter release time).
//!
//! The arpeggiator reads the tempo and musical position from `Song` in `set` (quarter-note `beats`, with
//! `TempoSync`/`NoteDivision`), holds the notes reported by the shared `Player` (`lit()`, including the
//! sustain pedal), and plays a separate arpeggio voice pool (Up / Down / Up-Down / Random / Chord, octave
//! range, gate length) crossfaded against the direct voices. It tracks the player's pitch bend and mod
//! wheel so arp notes stay expressive. The trance gate and delay use the same beat clock. Both the
//! arpeggiator and gate are sample-accurate against the host block size (the render is split at internal
//! 64-frame chunks and at arp events), and nothing allocates after `new`: all voices, delay lines,
//! reverbs, envelopes and filters are built once. CC64 sustain is handled by `Player`; CC1 opens the
//! voice filter and adds vibrato; velocity drives level and brightness; pitch bend moves every layer.
//!
//! Primary sources (equations and ideas only; all code here is original Rust, no samples, IRs or presets
//! from third parties):
//! - E. Brandt (2001), "Hard Sync Without Aliasing", ICMC: PolyBLEP band-limited saw/square oscillators
//!   (used through `aq-dsp::osc::Oscillator`; the unison detune/spread follows the classic supersaw idea of
//!   detuned copies spread in stereo, c.f. J. H. R. Dattorro / trance supersaw analysis and `aq-dsp`'s
//!   `Supersaw` documentation).
//! - V. Zavalishin (2012), *The Art of VA Filter Design*; A. Simper (2011), "Linear Trapezoidal
//!   State-Variable Filters" (KVR audio): zero-delay-feedback SVF, used through `aq_dsp::filter::Svf`.
//! - U. Zölzer (ed.), *DAFX: Digital Audio Effects* (Wiley, 2nd ed., 2011): ADSR envelopes, transient
//!   shaping (attack/sustain envelope difference), chorus/flanger modulated delay lines, stereo M/S width.
//! - J.-M. Jot & A. Chaigne (1991), "Digital Delay Networks for Designing Artificial Reverberators", AES
//!   90th Convention; M. R. Schroeder (1962) all-pass diffusers; `aq-dsp` implements FDN/Plate/Room.
//! - D. G. P. / R. Bristow-Johnson cookbook bilinear biquads for the tilt shelves (via `aq-dsp::filter`);
//!   tempo/beat arithmetic via `NoteDivision`/`TempoSync` (`aq_dsp::osc`).
//! - E. Brandt (2001) PolyBLEP; `aquila-synths::Player` voice allocation, sustain and bend semantics;
//!   `aq_suite::audit`/`gate1` for the measured checks. Shared AQ DSP toolkit `aq-dsp`.
//!
//! Factory bank: 64 presets — 8 each for Trap, Hip-Hop, Pop, R&B, House, Lo-Fi and Cinematic (name prefix
//! = genre) plus 8 `Classic ...` patches. Each is built from original oscillator, filter and FX settings;
//! no third-party samples, impulse responses, presets or product names are used.

use std::f32::consts::TAU;

use aq_dsp::delay::{Chorus, DelayLine, Fdn8, Plate, Room};
use aq_dsp::filter::{Svf, SvfParams, TptBiquad};
use aq_dsp::math::{equal_power_pan, flush, Smoother};
use aq_dsp::osc::{Adsr, AdsrParams, NoteDivision, Oscillator, TempoSync, Waveform};
use aq_suite::core::{AqSynth, ParamView, TelemetrySink};
use aq_suite::nih_plug::prelude::NoteEvent;
use aq_suite::presets::PresetTable;
use aq_suite::{AqInstrumentPlugin, AqPluginMeta};
use aq_ui::control::{decibels, hertz, names, percent, switch, time};
use aq_ui::power;
use aq_suite::kit::scene::{clear, rgb};
use aq_suite::kit::{faces::{self, Filter}, scene};
use aq_suite::picture::{self, Grip, Value, Way};
use aq_ui::{AqAct, AqLayout, AqPaint, AqSpec, AqTab, AqTool, Param, Scale};
use os_ui::{Font, Rect};
use aquila_synths::{Mode, Note, Player, Song, Start, Voice};

// ---------------------------------------------------------------------------------------------------------------
// Parameters

const RATE_NAMES: &[&str] = &["1/4", "1/8", "1/16", "1/32", "1/8T", "1/16T"];
const ARP_PATTERN_NAMES: &[&str] = &["Up", "Down", "Up-Down", "Random", "Chord"];
const ARP_OCT_NAMES: &[&str] = &["1", "2", "3", "4"];
const REV_MODE_NAMES: &[&str] = &["Plate", "Hall", "Room"];
const DELAY_TIME_NAMES: &[&str] = &["1/8", "1/4", "1/8D", "1/4T", "1/16"];
const OCT_NAMES: &[&str] = &["-2", "-1", "0", "1", "2"];

pub const PARAMS: [Param; 41] = [
    power("bypass"),
    // Easy View macros (input: 6).
    percent("filter", "Filter", 0, 100, 50),
    percent("space", "Space", 0, 100, 35),
    percent("width", "Width", 0, 100, 60),
    percent("punch", "Punch", 0, 100, 30),
    percent("tone", "Tone", -100, 100, 0),
    time("release", "Release", 20.0, 3000.0, 324), // 300 ms
    // Edit tab (13): five voice layers, voicing, ZDF filter and amp envelope.
    percent("saw", "Supersaw", 0, 100, 55),
    percent("brass", "Brass", 0, 100, 15),
    percent("lead", "Lead", 0, 100, 20),
    percent("pluck", "Pluck", 0, 100, 30),
    percent("sub", "Sub", 0, 100, 30),
    percent("detune", "Detune", 0, 100, 25),
    hertz("cutoff", "Cutoff", 80.0, 16_000.0, 468), // 5.00 kHz
    percent("reso", "Resonance", 0, 100, 25),
    percent("fenv", "Filter Env", 0, 100, 45),
    time("attack", "Attack", 1.0, 2000.0, 141), // 6 ms
    time("decay", "Decay", 10.0, 3000.0, 388),  // 400 ms
    percent("sustain", "Sustain", 0, 100, 65),
    names("octave", "Octave", OCT_NAMES, 2), // 0
    // Mod tab (10): LFO/performance and the tempo-synced arpeggiator.
    Param {
        id: "lfo_rate",
        name: "LFO Rate",
        scale: Scale::Even { min: 0.2, max: 10.0, steps: 98, digits: 1, unit: " Hz", low: "" },
        start: 48,
    },
    percent("lfo_depth", "Vibrato", 0, 100, 12),
    percent("mod_wheel", "Mod Wheel", 0, 100, 55),
    Param {
        id: "bend",
        name: "Bend",
        scale: Scale::Even { min: 0.0, max: 12.0, steps: 12, digits: 0, unit: " st", low: "" },
        start: 2,
    },
    Param {
        id: "glide",
        name: "Glide",
        scale: Scale::Even { min: 0.0, max: 200.0, steps: 40, digits: 0, unit: " ms", low: "" },
        start: 0,
    },
    switch("arp", "Arp", false),
    names("arp_rate", "Arp Rate", RATE_NAMES, 2),              // 1/16
    names("arp_pattern", "Arp Pattern", ARP_PATTERN_NAMES, 0), // Up
    percent("arp_gate", "Arp Gate", 5, 100, 60),
    names("arp_oct", "Arp Oct", ARP_OCT_NAMES, 0), // 1
    // FX tab (10): chorus, tempo-synced delay, three-engine reverb and the trance gate.
    percent("chorus", "Chorus", 0, 100, 20),
    percent("delay", "Delay", 0, 100, 0),
    names("delay_time", "Delay Time", DELAY_TIME_NAMES, 0), // 1/8
    percent("delay_fb", "Delay Feed", 0, 70, 30),
    percent("reverb", "Reverb", 0, 100, 35),
    names("rev_mode", "Reverb Mode", REV_MODE_NAMES, 0), // Plate
    switch("gate", "Gate", false),
    names("gate_rate", "Gate Rate", RATE_NAMES, 2), // 1/16
    percent("gate_depth", "Gate Depth", 0, 100, 70),
    percent("gate_mix", "Gate Mix", 0, 100, 100),
    decibels("output", "Output", -18, 12, 0),
];

pub const MACROS: &[&str] = &["filter", "space", "width", "punch", "tone", "release"];

const TABS: &[AqTab] = &[
    AqTab::new("Sound", &["detune", "octave", "cutoff", "reso", "fenv", "attack", "decay", "sustain"]),
    AqTab::new("Mod", &["lfo_rate", "lfo_depth", "mod_wheel", "bend", "glide"]),
    AqTab::new("Arp", &["arp", "arp_rate", "arp_pattern", "arp_gate", "arp_oct"]),
    AqTab::new("Gate", &["gate", "gate_rate", "gate_depth", "gate_mix"]),
    AqTab::new("FX", &["chorus", "delay", "delay_time", "delay_fb", "reverb", "rev_mode", "output"]),
];

const LAYOUT: AqLayout = AqLayout::stage((36, 84), draw, AqTool { params: &["saw", "brass", "lead", "pluck", "sub"], act });

// ------------------------------------------------------------------------------------------------- the picture

/// The five sounds of the club, each a tube of neon bent like its wave.
const TUBES: [(&str, u32); 5] = [("saw", 0x35d3ff), ("brass", 0xffa53a), ("lead", 0xff4fb3), ("pluck", 0x6dff8b), ("sub", 0xa67bff)];

fn tube(r: Rect, k: usize) -> Rect { let w = 0.605 * r.w / 5.0; Rect::new(r.x + 22.0 + w * k as f32, r.y + 24.0, w - 20.0, 0.50 * r.h) }

fn filter(r: Rect) -> Filter { Filter { r: Rect::new(r.x + 0.655 * r.w, r.y + 22.0, 0.345 * r.w - 20.0, r.h - 62.0), poles: 2.0, most: 20.0 } }

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let mut all: Vec<Grip> = TUBES.iter().enumerate().map(|(k, (id, _))| { let t = tube(r, k); Grip::up(Way::new(id, (t.bottom() + 2.0, 0.0), (t.y, 100.0)), t.right() + 7.0, v) }).collect();
    all.push(filter(r).grip(("cutoff", 80.0, 16_000.0), "reso", v));
    all
}

fn act(a: &mut AqAct) { picture::act(a, &PARAMS, grips); }

fn bent(k: usize, t: f32) -> f32 {
    let u = (3.0 * t).rem_euclid(1.0);
    match k {
        0 => 1.0 - 2.0 * u,
        1 => { let s = (TAU * 2.0 * t).sin(); s.signum() * s.abs().powf(0.55) * (0.55 + 0.45 * t) },
        2 => if u < 0.5 { 0.9 } else { -0.9 },
        3 => (TAU * 5.0 * t).sin() * (-3.4 * t).exp(),
        _ => (TAU * t).sin(),
    }
}

fn draw(p: &mut AqPaint) {
    let r = p.plot;
    let all = grips(r, &|id| p.value(id));
    let (accent, second, tick) = (p.ink(p.accent), p.ink(p.secondary), scene::tick());
    let loud = faces::whole(p).min(1.2);
    let floor = r.bottom() - 46.0;
    p.still((), |c, r| {
        // A wall of bricks at night, and a wet floor.
        c.fill_rect_gradient(r, rgb(0x15101c), rgb(0x0b0810), 0.0);
        let mut dice = picture::dice(77);
        for row in 0..13 {
            let y = r.y + 13.4 * row as f32;
            let mut x = r.x - if row % 2 == 0 { 0.0 } else { 17.0 };
            while x < r.right() {
                c.fill_rrect(Rect::new(x + 0.8, y + 0.8, 32.4, 11.8), 1.2, rgb(0x2a1d2e).shade(0.34 * dice.next_unit() - 0.22));
                x += 34.0;
            }
        }
        c.fill_rect_gradient(Rect::new(r.x, floor, r.w, r.bottom() - floor), rgb(0x07060b), rgb(0x120d1a), 0.0);
        c.line(r.x, floor, r.right(), floor, 1.0, clear(0xffffff, 0.10));
        scene::vignette(c, r, 0.55);
    });
    for (k, (id, ink)) in TUBES.iter().enumerate() {
        let (t, level) = (tube(r, k), p.model.norm(id));
        let ink = p.ink(rgb(*ink));
        // Neon is never quite still, and it burns brighter with the sound.
        let flicker = if level > 0.01 { 0.94 + 0.06 * (1.7 * tick + 2.3 * k as f32).sin() } else { 0.0 };
        let much = (level.powf(0.6) * flicker * (0.62 + 0.38 * loud)).min(1.0);
        let pts: Vec<(f32, f32)> = (0..=72).map(|i| { let u = i as f32 / 72.0; (t.x + t.w * u, t.cy() - 0.40 * t.h * bent(k, u)) }).collect();
        let c = &mut *p.c;
        if much > 0.02 {
            scene::glow(c, t.cx(), t.cy(), 0.95 * t.w, ink.with_alpha((84.0 * much) as u8));
            // What the floor gives back.
            let wet: Vec<(f32, f32)> = pts.iter().map(|q| (q.0, floor + 7.0 + 0.30 * (floor - q.1))).collect();
            c.polyline(&wet, 7.0, ink.with_alpha((26.0 * much) as u8));
            c.polyline(&wet, 2.4, ink.with_alpha((58.0 * much) as u8));
        }
        // The glass, its gas and its white heart.
        c.rounded_polyline(&pts.iter().map(|q| (q.0 + 2.0, q.1 + 4.0)).collect::<Vec<_>>(), 5.0, clear(0x000000, 0.45));
        c.rounded_polyline(&pts, 5.4, rgb(0x3a3542).mix(ink, 0.25 + 0.75 * much));
        if much > 0.02 { c.rounded_polyline(&pts, 9.0, ink.with_alpha((70.0 * much) as u8)); }
        c.rounded_polyline(&pts, 1.9, rgb(0xffffff).with_alpha((60.0 + 190.0 * much) as u8));
        c.line(t.right() + 7.0, t.y, t.right() + 7.0, t.bottom() + 2.0, 2.0, clear(0xffffff, 0.14));
        c.text_center(Font::new(12).bold(), Rect::new(t.x - 8.0, t.bottom() + 8.0, t.w + 16.0, 18.0), ink.mix(rgb(0xffffff), 0.35).with_alpha((130.0 + 120.0 * much) as u8), PARAMS.iter().find(|q| q.id == *id).map_or("", |q| q.name));
    }
    let (corner, q) = (p.value("cutoff"), p.model.norm("reso"));
    filter(r).draw(p.c, corner, q, None, accent, second);
    picture::hold(p, &all);
}

aq_ui::aq_spec! {
    name: "AQ Club Synth",
    short: "Club Synth",
    about: "Preset powerhouse for Pop, EDM, Trap and House with layered supersaw, brass, lead and pluck voices, macro Filter/Space/Width/Punch, arpeggiator, gate and reverb.",
    category: "Synth",
    family: Synth,
    size: Instrument,
    params: PARAMS,
    layout: LAYOUT,
    macros: MACROS,
    tabs: TABS,
    hq: None,
    power: Some("bypass"),
    keyboard: true,
    diagnostics: &[],
}

// ---------------------------------------------------------------------------------------------------------------
// Factory presets (64): 8 per genre (Trap, Hip-Hop, Pop, R&B, House, Lo-Fi, Cinematic) + 8 classics.

pub const PRESETS: PresetTable = &[
    // ---------------------------------------------------------------- Trap (8)
    (
        "Trap Dark 808",
        &[
            ("saw", "25"),
            ("brass", "0"),
            ("lead", "0"),
            ("pluck", "0"),
            ("sub", "100"),
            ("octave", "-1"),
            ("cutoff", "900 Hz"),
            ("reso", "20"),
            ("fenv", "20"),
            ("detune", "8"),
            ("attack", "2 ms"),
            ("decay", "800 ms"),
            ("sustain", "90"),
            ("release", "500 ms"),
            ("filter", "35"),
            ("tone", "-20"),
            ("space", "10"),
            ("width", "25"),
            ("punch", "70"),
            ("chorus", "0"),
            ("delay", "0"),
            ("reverb", "15"),
            ("rev_mode", "Room"), ("output", "-9"),
        ],
    ),
    (
        "Trap Deep Sub",
        &[
            ("saw", "10"),
            ("brass", "0"),
            ("lead", "0"),
            ("pluck", "0"),
            ("sub", "100"),
            ("octave", "-1"),
            ("cutoff", "500 Hz"),
            ("reso", "18"),
            ("fenv", "15"),
            ("detune", "5"),
            ("attack", "3 ms"),
            ("decay", "1000 ms"),
            ("sustain", "95"),
            ("release", "550 ms"),
            ("filter", "30"),
            ("tone", "-30"),
            ("space", "8"),
            ("width", "10"),
            ("punch", "85"),
            ("chorus", "0"),
            ("delay", "0"),
            ("reverb", "10"),
            ("rev_mode", "Room"), ("output", "-10"),
        ],
    ),
    (
        "Trap Bell Pluck",
        &[
            ("saw", "25"),
            ("brass", "0"),
            ("lead", "15"),
            ("pluck", "90"),
            ("sub", "30"),
            ("cutoff", "6.00 kHz"),
            ("reso", "25"),
            ("fenv", "70"),
            ("detune", "22"),
            ("attack", "2 ms"),
            ("decay", "500 ms"),
            ("sustain", "15"),
            ("release", "500 ms"),
            ("filter", "55"),
            ("space", "45"),
            ("width", "70"),
            ("punch", "40"),
            ("chorus", "15"),
            ("delay", "25"),
            ("reverb", "45"),
            ("rev_mode", "Hall"), ("output", "4"),
        ],
    ),
    (
        "Trap Bell Arp",
        &[
            ("saw", "20"),
            ("brass", "0"),
            ("lead", "0"),
            ("pluck", "80"),
            ("sub", "25"),
            ("cutoff", "4.50 kHz"),
            ("fenv", "65"),
            ("attack", "2 ms"),
            ("decay", "380 ms"),
            ("sustain", "20"),
            ("release", "380 ms"),
            ("filter", "52"),
            ("space", "42"),
            ("width", "76"),
            ("punch", "35"),
            ("chorus", "18"),
            ("delay", "22"),
            ("reverb", "42"),
            ("rev_mode", "Hall"),
            ("arp", "On"),
            ("arp_rate", "1/16"),
            ("arp_pattern", "Up-Down"),
            ("arp_gate", "45"),
            ("arp_oct", "2"), ("output", "5"),
        ],
    ),
    (
        "Trap 808 Glide",
        &[
            ("saw", "25"),
            ("brass", "0"),
            ("lead", "0"),
            ("pluck", "0"),
            ("sub", "100"),
            ("octave", "-1"),
            ("cutoff", "1.20 kHz"),
            ("reso", "35"),
            ("fenv", "50"),
            ("detune", "10"),
            ("attack", "3 ms"),
            ("decay", "600 ms"),
            ("sustain", "85"),
            ("release", "400 ms"),
            ("glide", "80"),
            ("filter", "38"),
            ("tone", "-10"),
            ("space", "12"),
            ("width", "20"),
            ("punch", "65"),
            ("chorus", "0"),
            ("delay", "0"),
            ("reverb", "12"),
            ("rev_mode", "Room"), ("output", "-8"),
        ],
    ),
    (
        "Trap Brass Stab",
        &[
            ("saw", "35"),
            ("brass", "90"),
            ("lead", "0"),
            ("pluck", "0"),
            ("sub", "35"),
            ("octave", "-1"),
            ("cutoff", "3.50 kHz"),
            ("reso", "30"),
            ("fenv", "75"),
            ("detune", "20"),
            ("attack", "4 ms"),
            ("decay", "250 ms"),
            ("sustain", "30"),
            ("release", "250 ms"),
            ("filter", "60"),
            ("tone", "10"),
            ("space", "25"),
            ("width", "45"),
            ("punch", "75"),
            ("chorus", "8"),
            ("delay", "15"),
            ("reverb", "25"),
            ("rev_mode", "Plate"),
        ],
    ),
    (
        "Trap Dark Pad",
        &[
            ("saw", "75"),
            ("brass", "40"),
            ("lead", "0"),
            ("pluck", "0"),
            ("sub", "45"),
            ("octave", "-1"),
            ("cutoff", "1.60 kHz"),
            ("reso", "15"),
            ("fenv", "15"),
            ("detune", "45"),
            ("attack", "180 ms"),
            ("decay", "1200 ms"),
            ("sustain", "85"),
            ("release", "1500 ms"),
            ("filter", "30"),
            ("tone", "-15"),
            ("space", "60"),
            ("width", "85"),
            ("punch", "10"),
            ("chorus", "35"),
            ("delay", "0"),
            ("reverb", "55"),
            ("rev_mode", "Hall"),
        ],
    ),
    (
        "Trap Hard Lead",
        &[
            ("saw", "40"),
            ("brass", "0"),
            ("lead", "85"),
            ("pluck", "0"),
            ("sub", "25"),
            ("cutoff", "5.00 kHz"),
            ("reso", "35"),
            ("fenv", "80"),
            ("detune", "30"),
            ("attack", "3 ms"),
            ("decay", "300 ms"),
            ("sustain", "70"),
            ("release", "350 ms"),
            ("filter", "62"),
            ("tone", "10"),
            ("space", "30"),
            ("width", "55"),
            ("punch", "55"),
            ("chorus", "12"),
            ("delay", "22"),
            ("reverb", "30"),
            ("rev_mode", "Plate"), ("output", "-4"),
        ],
    ),
    // ---------------------------------------------------------------- Hip-Hop (8)
    (
        "Hip-Hop Dusty Keys",
        &[
            ("saw", "35"),
            ("brass", "0"),
            ("lead", "0"),
            ("pluck", "70"),
            ("sub", "45"),
            ("octave", "-1"),
            ("cutoff", "2.20 kHz"),
            ("fenv", "45"),
            ("attack", "4 ms"),
            ("decay", "500 ms"),
            ("sustain", "35"),
            ("release", "450 ms"),
            ("filter", "38"),
            ("tone", "-25"),
            ("space", "30"),
            ("width", "55"),
            ("punch", "35"),
            ("chorus", "25"),
            ("delay", "10"),
            ("reverb", "30"),
            ("rev_mode", "Room"),
        ],
    ),
    (
        "Hip-Hop Boom Bap Pad",
        &[
            ("saw", "65"),
            ("brass", "45"),
            ("lead", "0"),
            ("pluck", "0"),
            ("sub", "55"),
            ("octave", "-1"),
            ("cutoff", "1.80 kHz"),
            ("fenv", "25"),
            ("detune", "30"),
            ("attack", "80 ms"),
            ("decay", "800 ms"),
            ("sustain", "80"),
            ("release", "900 ms"),
            ("filter", "40"),
            ("tone", "-15"),
            ("space", "45"),
            ("width", "70"),
            ("punch", "15"),
            ("chorus", "30"),
            ("reverb", "40"),
            ("rev_mode", "Room"),
        ],
    ),
    (
        "Hip-Hop Soul Brass",
        &[
            ("saw", "40"),
            ("brass", "80"),
            ("lead", "0"),
            ("pluck", "0"),
            ("sub", "40"),
            ("octave", "-1"),
            ("cutoff", "3.20 kHz"),
            ("reso", "25"),
            ("fenv", "65"),
            ("attack", "12 ms"),
            ("decay", "350 ms"),
            ("sustain", "55"),
            ("release", "450 ms"),
            ("tone", "-5"),
            ("space", "38"),
            ("width", "60"),
            ("punch", "35"),
            ("chorus", "20"),
            ("delay", "12"),
            ("reverb", "35"),
            ("rev_mode", "Plate"),
        ],
    ),
    (
        "Hip-Hop 808 Pluck",
        &[
            ("saw", "20"),
            ("brass", "0"),
            ("lead", "0"),
            ("pluck", "65"),
            ("sub", "90"),
            ("octave", "-1"),
            ("cutoff", "2.50 kHz"),
            ("fenv", "60"),
            ("attack", "2 ms"),
            ("decay", "450 ms"),
            ("sustain", "15"),
            ("release", "400 ms"),
            ("filter", "48"),
            ("space", "22"),
            ("width", "35"),
            ("punch", "60"),
            ("chorus", "8"),
            ("delay", "15"),
            ("reverb", "22"),
            ("rev_mode", "Plate"),
        ],
    ),
    (
        "Hip-Hop Rainy Keys",
        &[
            ("saw", "45"),
            ("brass", "25"),
            ("lead", "0"),
            ("pluck", "65"),
            ("sub", "35"),
            ("cutoff", "2.80 kHz"),
            ("fenv", "40"),
            ("attack", "10 ms"),
            ("decay", "700 ms"),
            ("sustain", "45"),
            ("release", "900 ms"),
            ("filter", "42"),
            ("tone", "-18"),
            ("space", "50"),
            ("width", "65"),
            ("punch", "20"),
            ("chorus", "40"),
            ("delay", "20"),
            ("reverb", "48"),
            ("rev_mode", "Hall"), ("output", "5"),
        ],
    ),
    (
        "Hip-Hop Vinyl Pad",
        &[
            ("saw", "70"),
            ("brass", "35"),
            ("lead", "0"),
            ("pluck", "0"),
            ("sub", "45"),
            ("octave", "-1"),
            ("cutoff", "1.30 kHz"),
            ("fenv", "15"),
            ("detune", "35"),
            ("attack", "140 ms"),
            ("decay", "1000 ms"),
            ("sustain", "80"),
            ("release", "1200 ms"),
            ("filter", "32"),
            ("tone", "-30"),
            ("space", "55"),
            ("width", "75"),
            ("punch", "8"),
            ("chorus", "35"),
            ("reverb", "50"),
            ("rev_mode", "Hall"),
        ],
    ),
    (
        "Hip-Hop Glide Sub",
        &[
            ("saw", "20"),
            ("brass", "0"),
            ("lead", "0"),
            ("pluck", "0"),
            ("sub", "100"),
            ("octave", "-1"),
            ("cutoff", "900 Hz"),
            ("reso", "25"),
            ("fenv", "25"),
            ("attack", "4 ms"),
            ("decay", "700 ms"),
            ("sustain", "85"),
            ("release", "400 ms"),
            ("glide", "70"),
            ("filter", "36"),
            ("tone", "-12"),
            ("space", "10"),
            ("width", "15"),
            ("punch", "60"),
            ("chorus", "0"),
            ("delay", "0"),
            ("reverb", "10"),
            ("rev_mode", "Room"), ("output", "-7"),
        ],
    ),
    (
        "Hip-Hop Bell Keys",
        &[
            ("saw", "30"),
            ("brass", "20"),
            ("lead", "0"),
            ("pluck", "75"),
            ("sub", "35"),
            ("cutoff", "5.00 kHz"),
            ("fenv", "55"),
            ("attack", "3 ms"),
            ("decay", "700 ms"),
            ("sustain", "25"),
            ("release", "750 ms"),
            ("space", "42"),
            ("width", "68"),
            ("punch", "35"),
            ("chorus", "22"),
            ("delay", "24"),
            ("reverb", "42"),
            ("rev_mode", "Plate"), ("output", "5"),
        ],
    ),
    // ---------------------------------------------------------------- Pop (8)
    (
        "Pop Bright Stack",
        &[
            ("saw", "80"),
            ("brass", "45"),
            ("lead", "30"),
            ("pluck", "45"),
            ("sub", "30"),
            ("cutoff", "6.50 kHz"),
            ("reso", "20"),
            ("fenv", "45"),
            ("detune", "30"),
            ("attack", "6 ms"),
            ("decay", "450 ms"),
            ("sustain", "65"),
            ("release", "450 ms"),
            ("filter", "62"),
            ("tone", "12"),
            ("space", "38"),
            ("width", "82"),
            ("punch", "45"),
            ("chorus", "28"),
            ("delay", "16"),
            ("reverb", "34"),
            ("rev_mode", "Plate"),
        ],
    ),
    (
        "Pop Anthem Saw",
        &[
            ("saw", "95"),
            ("brass", "35"),
            ("lead", "0"),
            ("pluck", "30"),
            ("sub", "25"),
            ("cutoff", "7.50 kHz"),
            ("fenv", "40"),
            ("detune", "42"),
            ("attack", "4 ms"),
            ("decay", "400 ms"),
            ("sustain", "75"),
            ("release", "500 ms"),
            ("filter", "68"),
            ("space", "42"),
            ("width", "88"),
            ("punch", "50"),
            ("chorus", "32"),
            ("delay", "18"),
            ("reverb", "36"),
            ("rev_mode", "Hall"), ("output", "-3"),
        ],
    ),
    (
        "Pop Piano Stab",
        &[
            ("saw", "30"),
            ("brass", "20"),
            ("lead", "0"),
            ("pluck", "85"),
            ("sub", "35"),
            ("octave", "-1"),
            ("cutoff", "4.20 kHz"),
            ("fenv", "75"),
            ("attack", "2 ms"),
            ("decay", "280 ms"),
            ("sustain", "20"),
            ("release", "300 ms"),
            ("filter", "55"),
            ("space", "30"),
            ("width", "58"),
            ("punch", "55"),
            ("chorus", "14"),
            ("delay", "10"),
            ("reverb", "30"),
            ("rev_mode", "Plate"), ("output", "5"),
        ],
    ),
    (
        "Pop Lead Hook",
        &[
            ("saw", "40"),
            ("brass", "0"),
            ("lead", "90"),
            ("pluck", "25"),
            ("sub", "25"),
            ("cutoff", "6.00 kHz"),
            ("reso", "30"),
            ("fenv", "65"),
            ("detune", "24"),
            ("attack", "3 ms"),
            ("decay", "350 ms"),
            ("sustain", "75"),
            ("release", "320 ms"),
            ("space", "32"),
            ("width", "58"),
            ("punch", "40"),
            ("chorus", "16"),
            ("delay", "24"),
            ("reverb", "28"),
            ("rev_mode", "Plate"), ("output", "-3"),
        ],
    ),
    (
        "Pop Arp Sparkle",
        &[
            ("saw", "35"),
            ("brass", "0"),
            ("lead", "20"),
            ("pluck", "80"),
            ("sub", "25"),
            ("cutoff", "5.50 kHz"),
            ("fenv", "60"),
            ("attack", "2 ms"),
            ("decay", "350 ms"),
            ("sustain", "30"),
            ("release", "350 ms"),
            ("filter", "60"),
            ("space", "40"),
            ("width", "75"),
            ("punch", "35"),
            ("chorus", "20"),
            ("delay", "25"),
            ("reverb", "38"),
            ("rev_mode", "Hall"),
            ("arp", "On"),
            ("arp_rate", "1/16"),
            ("arp_pattern", "Up"),
            ("arp_gate", "55"),
            ("arp_oct", "2"),
        ],
    ),
    (
        "Pop Choir Pad",
        &[
            ("saw", "70"),
            ("brass", "55"),
            ("lead", "0"),
            ("pluck", "0"),
            ("sub", "35"),
            ("cutoff", "3.00 kHz"),
            ("fenv", "20"),
            ("detune", "40"),
            ("attack", "200 ms"),
            ("decay", "1200 ms"),
            ("sustain", "85"),
            ("release", "1400 ms"),
            ("filter", "48"),
            ("tone", "4"),
            ("space", "60"),
            ("width", "90"),
            ("punch", "10"),
            ("chorus", "40"),
            ("reverb", "52"),
            ("rev_mode", "Hall"),
        ],
    ),
    (
        "Pop Brass Hit",
        &[
            ("saw", "45"),
            ("brass", "90"),
            ("lead", "25"),
            ("pluck", "0"),
            ("sub", "30"),
            ("cutoff", "4.80 kHz"),
            ("reso", "28"),
            ("fenv", "85"),
            ("attack", "4 ms"),
            ("decay", "280 ms"),
            ("sustain", "35"),
            ("release", "280 ms"),
            ("filter", "58"),
            ("tone", "8"),
            ("space", "30"),
            ("width", "68"),
            ("punch", "70"),
            ("chorus", "12"),
            ("delay", "12"),
            ("reverb", "28"),
            ("rev_mode", "Plate"),
        ],
    ),
    (
        "Pop Wide Pluck",
        &[
            ("saw", "55"),
            ("brass", "0"),
            ("lead", "0"),
            ("pluck", "80"),
            ("sub", "25"),
            ("cutoff", "6.00 kHz"),
            ("fenv", "55"),
            ("detune", "35"),
            ("attack", "3 ms"),
            ("decay", "420 ms"),
            ("sustain", "25"),
            ("release", "500 ms"),
            ("filter", "58"),
            ("space", "46"),
            ("width", "92"),
            ("punch", "40"),
            ("chorus", "30"),
            ("delay", "22"),
            ("reverb", "38"),
            ("rev_mode", "Plate"),
        ],
    ),
    // ---------------------------------------------------------------- R&B (8)
    (
        "R&B Smooth Keys",
        &[
            ("saw", "50"),
            ("brass", "30"),
            ("lead", "0"),
            ("pluck", "55"),
            ("sub", "40"),
            ("octave", "-1"),
            ("cutoff", "3.20 kHz"),
            ("fenv", "35"),
            ("attack", "8 ms"),
            ("decay", "700 ms"),
            ("sustain", "55"),
            ("release", "650 ms"),
            ("filter", "48"),
            ("tone", "-12"),
            ("space", "42"),
            ("width", "70"),
            ("punch", "22"),
            ("chorus", "30"),
            ("delay", "8"),
            ("reverb", "38"),
            ("rev_mode", "Plate"),
        ],
    ),
    (
        "R&B Warm Strings",
        &[
            ("saw", "80"),
            ("brass", "45"),
            ("lead", "0"),
            ("pluck", "0"),
            ("sub", "35"),
            ("cutoff", "2.40 kHz"),
            ("fenv", "20"),
            ("detune", "38"),
            ("attack", "160 ms"),
            ("decay", "1000 ms"),
            ("sustain", "85"),
            ("release", "1200 ms"),
            ("filter", "42"),
            ("tone", "-8"),
            ("space", "55"),
            ("width", "86"),
            ("punch", "8"),
            ("chorus", "35"),
            ("reverb", "48"),
            ("rev_mode", "Hall"),
        ],
    ),
    (
        "R&B Velvet Pad",
        &[
            ("saw", "65"),
            ("brass", "60"),
            ("lead", "20"),
            ("pluck", "0"),
            ("sub", "35"),
            ("cutoff", "2.00 kHz"),
            ("fenv", "18"),
            ("detune", "30"),
            ("attack", "220 ms"),
            ("decay", "1400 ms"),
            ("sustain", "88"),
            ("release", "1600 ms"),
            ("filter", "40"),
            ("tone", "-10"),
            ("space", "62"),
            ("width", "92"),
            ("punch", "6"),
            ("chorus", "42"),
            ("reverb", "56"),
            ("rev_mode", "Hall"),
        ],
    ),
    (
        "R&B Neo Bell",
        &[
            ("saw", "25"),
            ("brass", "0"),
            ("lead", "15"),
            ("pluck", "80"),
            ("sub", "25"),
            ("cutoff", "5.20 kHz"),
            ("fenv", "55"),
            ("attack", "3 ms"),
            ("decay", "900 ms"),
            ("sustain", "12"),
            ("release", "800 ms"),
            ("filter", "56"),
            ("space", "45"),
            ("width", "78"),
            ("punch", "30"),
            ("chorus", "24"),
            ("delay", "26"),
            ("reverb", "44"),
            ("rev_mode", "Plate"), ("output", "5"),
        ],
    ),
    (
        "R&B Glide Lead",
        &[
            ("saw", "35"),
            ("brass", "20"),
            ("lead", "80"),
            ("pluck", "0"),
            ("sub", "25"),
            ("cutoff", "4.20 kHz"),
            ("reso", "28"),
            ("fenv", "55"),
            ("attack", "6 ms"),
            ("decay", "500 ms"),
            ("sustain", "72"),
            ("release", "500 ms"),
            ("lfo_depth", "28"),
            ("mod_wheel", "70"),
            ("glide", "55"),
            ("filter", "54"),
            ("tone", "-4"),
            ("space", "40"),
            ("width", "62"),
            ("punch", "25"),
            ("chorus", "26"),
            ("delay", "25"),
            ("reverb", "36"),
            ("rev_mode", "Plate"),
        ],
    ),
    (
        "R&B Lush Stab",
        &[
            ("saw", "50"),
            ("brass", "75"),
            ("lead", "0"),
            ("pluck", "30"),
            ("sub", "35"),
            ("octave", "-1"),
            ("cutoff", "3.60 kHz"),
            ("reso", "24"),
            ("fenv", "70"),
            ("attack", "6 ms"),
            ("decay", "380 ms"),
            ("sustain", "45"),
            ("release", "500 ms"),
            ("tone", "-4"),
            ("space", "38"),
            ("width", "72"),
            ("punch", "38"),
            ("chorus", "24"),
            ("delay", "16"),
            ("reverb", "36"),
            ("rev_mode", "Plate"),
        ],
    ),
    (
        "R&B Slow Arp",
        &[
            ("saw", "40"),
            ("brass", "0"),
            ("lead", "15"),
            ("pluck", "65"),
            ("sub", "30"),
            ("cutoff", "3.80 kHz"),
            ("fenv", "50"),
            ("attack", "4 ms"),
            ("decay", "600 ms"),
            ("sustain", "35"),
            ("release", "700 ms"),
            ("filter", "50"),
            ("space", "48"),
            ("width", "80"),
            ("punch", "20"),
            ("chorus", "28"),
            ("delay", "28"),
            ("reverb", "48"),
            ("rev_mode", "Hall"),
            ("arp", "On"),
            ("arp_rate", "1/8"),
            ("arp_pattern", "Up-Down"),
            ("arp_gate", "70"),
            ("arp_oct", "2"),
        ],
    ),
    (
        "R&B Deep Sub",
        &[
            ("saw", "20"),
            ("brass", "0"),
            ("lead", "0"),
            ("pluck", "0"),
            ("sub", "100"),
            ("octave", "-1"),
            ("cutoff", "700 Hz"),
            ("reso", "20"),
            ("fenv", "25"),
            ("attack", "4 ms"),
            ("decay", "800 ms"),
            ("sustain", "85"),
            ("release", "500 ms"),
            ("glide", "35"),
            ("filter", "34"),
            ("tone", "-8"),
            ("space", "12"),
            ("width", "15"),
            ("punch", "55"),
            ("chorus", "0"),
            ("delay", "0"),
            ("reverb", "12"),
            ("rev_mode", "Room"), ("output", "-7"),
        ],
    ),
    // ---------------------------------------------------------------- House (8)
    (
        "House Piano Stab",
        &[
            ("saw", "25"),
            ("brass", "35"),
            ("lead", "0"),
            ("pluck", "90"),
            ("sub", "35"),
            ("octave", "-1"),
            ("cutoff", "4.50 kHz"),
            ("fenv", "80"),
            ("attack", "2 ms"),
            ("decay", "240 ms"),
            ("sustain", "15"),
            ("release", "280 ms"),
            ("filter", "58"),
            ("space", "32"),
            ("width", "68"),
            ("punch", "65"),
            ("chorus", "18"),
            ("delay", "14"),
            ("reverb", "32"),
            ("rev_mode", "Plate"), ("output", "6"),
        ],
    ),
    (
        "House Supersaw Chords",
        &[
            ("saw", "95"),
            ("brass", "30"),
            ("lead", "0"),
            ("pluck", "35"),
            ("sub", "40"),
            ("octave", "-1"),
            ("cutoff", "5.20 kHz"),
            ("fenv", "55"),
            ("detune", "38"),
            ("attack", "4 ms"),
            ("decay", "420 ms"),
            ("sustain", "60"),
            ("release", "420 ms"),
            ("filter", "58"),
            ("space", "36"),
            ("width", "88"),
            ("punch", "45"),
            ("chorus", "28"),
            ("delay", "16"),
            ("reverb", "32"),
            ("rev_mode", "Plate"), ("output", "-4"),
        ],
    ),
    (
        "House Gate Stab",
        &[
            ("saw", "70"),
            ("brass", "60"),
            ("lead", "0"),
            ("pluck", "40"),
            ("sub", "40"),
            ("octave", "-1"),
            ("cutoff", "4.20 kHz"),
            ("fenv", "65"),
            ("detune", "28"),
            ("attack", "3 ms"),
            ("decay", "350 ms"),
            ("sustain", "55"),
            ("release", "350 ms"),
            ("filter", "56"),
            ("space", "35"),
            ("width", "76"),
            ("punch", "50"),
            ("chorus", "20"),
            ("delay", "14"),
            ("reverb", "30"),
            ("rev_mode", "Plate"),
            ("gate", "On"),
            ("gate_rate", "1/16"),
            ("gate_depth", "85"),
            ("gate_mix", "100"),
        ],
    ),
    (
        "House Offbeat Bass",
        &[
            ("saw", "35"),
            ("brass", "0"),
            ("lead", "0"),
            ("pluck", "0"),
            ("sub", "95"),
            ("octave", "-1"),
            ("cutoff", "1.30 kHz"),
            ("reso", "30"),
            ("fenv", "45"),
            ("attack", "2 ms"),
            ("decay", "450 ms"),
            ("sustain", "70"),
            ("release", "250 ms"),
            ("filter", "45"),
            ("space", "12"),
            ("width", "25"),
            ("punch", "65"),
            ("chorus", "0"),
            ("delay", "0"),
            ("reverb", "12"),
            ("rev_mode", "Room"), ("output", "-6"),
        ],
    ),
    (
        "House Deep Stab",
        &[
            ("saw", "45"),
            ("brass", "40"),
            ("lead", "0"),
            ("pluck", "70"),
            ("sub", "50"),
            ("octave", "-1"),
            ("cutoff", "3.00 kHz"),
            ("fenv", "70"),
            ("attack", "2 ms"),
            ("decay", "300 ms"),
            ("sustain", "25"),
            ("release", "320 ms"),
            ("filter", "50"),
            ("tone", "-5"),
            ("space", "36"),
            ("width", "74"),
            ("punch", "55"),
            ("chorus", "20"),
            ("delay", "20"),
            ("reverb", "34"),
            ("rev_mode", "Plate"),
        ],
    ),
    (
        "House Trance Gate",
        &[
            ("saw", "85"),
            ("brass", "40"),
            ("lead", "30"),
            ("pluck", "0"),
            ("sub", "40"),
            ("octave", "-1"),
            ("cutoff", "5.00 kHz"),
            ("fenv", "50"),
            ("detune", "42"),
            ("attack", "4 ms"),
            ("decay", "500 ms"),
            ("sustain", "70"),
            ("release", "500 ms"),
            ("filter", "60"),
            ("space", "42"),
            ("width", "84"),
            ("punch", "40"),
            ("chorus", "32"),
            ("delay", "20"),
            ("reverb", "38"),
            ("rev_mode", "Hall"),
            ("gate", "On"),
            ("gate_rate", "1/8"),
            ("gate_depth", "90"),
            ("gate_mix", "100"), ("output", "-3"),
        ],
    ),
    (
        "House Arp Pluck",
        &[
            ("saw", "40"),
            ("brass", "20"),
            ("lead", "0"),
            ("pluck", "85"),
            ("sub", "35"),
            ("cutoff", "4.60 kHz"),
            ("fenv", "65"),
            ("attack", "2 ms"),
            ("decay", "320 ms"),
            ("sustain", "25"),
            ("release", "300 ms"),
            ("filter", "56"),
            ("space", "38"),
            ("width", "78"),
            ("punch", "45"),
            ("chorus", "22"),
            ("delay", "22"),
            ("reverb", "34"),
            ("rev_mode", "Plate"),
            ("arp", "On"),
            ("arp_rate", "1/16"),
            ("arp_pattern", "Up-Down"),
            ("arp_gate", "50"),
            ("arp_oct", "2"),
        ],
    ),
    (
        "House Organ Stab",
        &[
            ("saw", "40"),
            ("brass", "45"),
            ("lead", "70"),
            ("pluck", "35"),
            ("sub", "40"),
            ("octave", "-1"),
            ("cutoff", "3.80 kHz"),
            ("reso", "15"),
            ("fenv", "40"),
            ("attack", "2 ms"),
            ("decay", "300 ms"),
            ("sustain", "55"),
            ("release", "220 ms"),
            ("filter", "56"),
            ("tone", "10"),
            ("space", "30"),
            ("width", "66"),
            ("punch", "48"),
            ("chorus", "30"),
            ("delay", "12"),
            ("reverb", "30"),
            ("rev_mode", "Plate"),
        ],
    ),
    // ---------------------------------------------------------------- Lo-Fi (8)
    (
        "Lo-Fi Tape Keys",
        &[
            ("saw", "50"),
            ("brass", "25"),
            ("lead", "0"),
            ("pluck", "60"),
            ("sub", "40"),
            ("octave", "-1"),
            ("cutoff", "1.80 kHz"),
            ("fenv", "35"),
            ("attack", "6 ms"),
            ("decay", "650 ms"),
            ("sustain", "45"),
            ("release", "700 ms"),
            ("filter", "32"),
            ("tone", "-25"),
            ("lfo_depth", "18"),
            ("space", "40"),
            ("width", "58"),
            ("punch", "20"),
            ("chorus", "38"),
            ("delay", "8"),
            ("reverb", "36"),
            ("rev_mode", "Room"),
        ],
    ),
    (
        "Lo-Fi Dusty Pad",
        &[
            ("saw", "75"),
            ("brass", "40"),
            ("lead", "0"),
            ("pluck", "0"),
            ("sub", "45"),
            ("octave", "-1"),
            ("cutoff", "1.20 kHz"),
            ("fenv", "15"),
            ("detune", "35"),
            ("attack", "160 ms"),
            ("decay", "1100 ms"),
            ("sustain", "82"),
            ("release", "1300 ms"),
            ("filter", "28"),
            ("tone", "-32"),
            ("space", "52"),
            ("width", "72"),
            ("punch", "8"),
            ("chorus", "44"),
            ("reverb", "48"),
            ("rev_mode", "Hall"),
        ],
    ),
    (
        "Lo-Fi Wobbly Lead",
        &[
            ("saw", "35"),
            ("brass", "0"),
            ("lead", "80"),
            ("pluck", "0"),
            ("sub", "25"),
            ("cutoff", "2.60 kHz"),
            ("reso", "35"),
            ("fenv", "40"),
            ("attack", "8 ms"),
            ("decay", "500 ms"),
            ("sustain", "65"),
            ("release", "550 ms"),
            ("lfo_rate", "2.2"),
            ("lfo_depth", "45"),
            ("mod_wheel", "75"),
            ("glide", "25"),
            ("filter", "40"),
            ("tone", "-20"),
            ("space", "42"),
            ("width", "60"),
            ("punch", "22"),
            ("chorus", "36"),
            ("delay", "20"),
            ("reverb", "40"),
            ("rev_mode", "Plate"),
        ],
    ),
    (
        "Lo-Fi Muted Pluck",
        &[
            ("saw", "25"),
            ("brass", "0"),
            ("lead", "0"),
            ("pluck", "85"),
            ("sub", "30"),
            ("cutoff", "1.50 kHz"),
            ("fenv", "55"),
            ("attack", "3 ms"),
            ("decay", "280 ms"),
            ("sustain", "12"),
            ("release", "320 ms"),
            ("filter", "30"),
            ("tone", "-28"),
            ("space", "34"),
            ("width", "50"),
            ("punch", "30"),
            ("chorus", "30"),
            ("delay", "18"),
            ("reverb", "34"),
            ("rev_mode", "Room"), ("output", "8"),
        ],
    ),
    (
        "Lo-Fi Warm Bass",
        &[
            ("saw", "30"),
            ("brass", "15"),
            ("lead", "0"),
            ("pluck", "0"),
            ("sub", "90"),
            ("octave", "-1"),
            ("cutoff", "900 Hz"),
            ("reso", "22"),
            ("fenv", "35"),
            ("attack", "4 ms"),
            ("decay", "700 ms"),
            ("sustain", "80"),
            ("release", "400 ms"),
            ("filter", "34"),
            ("tone", "-22"),
            ("space", "14"),
            ("width", "22"),
            ("punch", "40"),
            ("chorus", "12"),
            ("delay", "0"),
            ("reverb", "14"),
            ("rev_mode", "Room"), ("output", "-4"),
        ],
    ),
    (
        "Lo-Fi Sleepy Arp",
        &[
            ("saw", "40"),
            ("brass", "0"),
            ("lead", "15"),
            ("pluck", "70"),
            ("sub", "30"),
            ("cutoff", "2.20 kHz"),
            ("fenv", "50"),
            ("attack", "5 ms"),
            ("decay", "600 ms"),
            ("sustain", "25"),
            ("release", "650 ms"),
            ("filter", "34"),
            ("tone", "-24"),
            ("space", "46"),
            ("width", "72"),
            ("punch", "18"),
            ("chorus", "36"),
            ("delay", "26"),
            ("reverb", "46"),
            ("rev_mode", "Hall"),
            ("arp", "On"),
            ("arp_rate", "1/8"),
            ("arp_pattern", "Down"),
            ("arp_gate", "65"),
            ("arp_oct", "2"), ("output", "3"),
        ],
    ),
    (
        "Lo-Fi Chorus Stab",
        &[
            ("saw", "55"),
            ("brass", "70"),
            ("lead", "0"),
            ("pluck", "35"),
            ("sub", "40"),
            ("octave", "-1"),
            ("cutoff", "2.60 kHz"),
            ("fenv", "60"),
            ("attack", "8 ms"),
            ("decay", "420 ms"),
            ("sustain", "40"),
            ("release", "600 ms"),
            ("filter", "36"),
            ("tone", "-18"),
            ("space", "44"),
            ("width", "78"),
            ("punch", "28"),
            ("chorus", "55"),
            ("delay", "22"),
            ("reverb", "42"),
            ("rev_mode", "Hall"),
        ],
    ),
    (
        "Lo-Fi Night Pad",
        &[
            ("saw", "70"),
            ("brass", "45"),
            ("lead", "20"),
            ("pluck", "0"),
            ("sub", "40"),
            ("cutoff", "1.40 kHz"),
            ("fenv", "15"),
            ("detune", "28"),
            ("attack", "200 ms"),
            ("decay", "1300 ms"),
            ("sustain", "84"),
            ("release", "1600 ms"),
            ("lfo_rate", "0.8"),
            ("lfo_depth", "22"),
            ("filter", "30"),
            ("tone", "-28"),
            ("space", "58"),
            ("width", "84"),
            ("punch", "5"),
            ("chorus", "40"),
            ("reverb", "52"),
            ("rev_mode", "Hall"),
        ],
    ),
    // ---------------------------------------------------------------- Cinematic (8)
    (
        "Cinematic Wide Choir",
        &[
            ("saw", "80"),
            ("brass", "55"),
            ("lead", "0"),
            ("pluck", "0"),
            ("sub", "40"),
            ("cutoff", "2.40 kHz"),
            ("fenv", "20"),
            ("detune", "40"),
            ("attack", "260 ms"),
            ("decay", "1500 ms"),
            ("sustain", "88"),
            ("release", "1800 ms"),
            ("filter", "40"),
            ("tone", "-6"),
            ("space", "70"),
            ("width", "95"),
            ("punch", "5"),
            ("chorus", "45"),
            ("reverb", "62"),
            ("rev_mode", "Hall"),
        ],
    ),
    (
        "Cinematic Trailer Stack",
        &[
            ("saw", "90"),
            ("brass", "70"),
            ("lead", "35"),
            ("pluck", "0"),
            ("sub", "55"),
            ("octave", "-1"),
            ("cutoff", "4.20 kHz"),
            ("reso", "25"),
            ("fenv", "60"),
            ("detune", "36"),
            ("attack", "20 ms"),
            ("decay", "700 ms"),
            ("sustain", "75"),
            ("release", "1100 ms"),
            ("filter", "55"),
            ("tone", "4"),
            ("space", "55"),
            ("width", "90"),
            ("punch", "55"),
            ("chorus", "30"),
            ("delay", "18"),
            ("reverb", "52"),
            ("rev_mode", "Hall"), ("output", "-6"),
        ],
    ),
    (
        "Cinematic Deep Drone",
        &[
            ("saw", "55"),
            ("brass", "40"),
            ("lead", "0"),
            ("pluck", "0"),
            ("sub", "100"),
            ("octave", "-1"),
            ("cutoff", "800 Hz"),
            ("fenv", "15"),
            ("detune", "45"),
            ("attack", "400 ms"),
            ("decay", "1800 ms"),
            ("sustain", "90"),
            ("release", "2200 ms"),
            ("filter", "28"),
            ("tone", "-20"),
            ("space", "68"),
            ("width", "80"),
            ("punch", "5"),
            ("chorus", "35"),
            ("reverb", "60"),
            ("rev_mode", "Hall"),
        ],
    ),
    (
        "Cinematic Brass Swell",
        &[
            ("saw", "45"),
            ("brass", "95"),
            ("lead", "0"),
            ("pluck", "0"),
            ("sub", "45"),
            ("octave", "-1"),
            ("cutoff", "3.00 kHz"),
            ("reso", "20"),
            ("fenv", "85"),
            ("attack", "140 ms"),
            ("decay", "900 ms"),
            ("sustain", "70"),
            ("release", "1200 ms"),
            ("filter", "50"),
            ("tone", "2"),
            ("space", "58"),
            ("width", "82"),
            ("punch", "20"),
            ("chorus", "22"),
            ("delay", "14"),
            ("reverb", "50"),
            ("rev_mode", "Hall"),
        ],
    ),
    (
        "Cinematic Pulse Arp",
        &[
            ("saw", "45"),
            ("brass", "0"),
            ("lead", "25"),
            ("pluck", "75"),
            ("sub", "35"),
            ("cutoff", "3.80 kHz"),
            ("fenv", "65"),
            ("attack", "2 ms"),
            ("decay", "450 ms"),
            ("sustain", "30"),
            ("release", "550 ms"),
            ("filter", "52"),
            ("space", "58"),
            ("width", "84"),
            ("punch", "35"),
            ("chorus", "28"),
            ("delay", "26"),
            ("reverb", "48"),
            ("rev_mode", "Hall"),
            ("arp", "On"),
            ("arp_rate", "1/16"),
            ("arp_pattern", "Up"),
            ("arp_gate", "55"),
            ("arp_oct", "3"),
        ],
    ),
    (
        "Cinematic Hero Lead",
        &[
            ("saw", "50"),
            ("brass", "35"),
            ("lead", "85"),
            ("pluck", "0"),
            ("sub", "30"),
            ("cutoff", "4.80 kHz"),
            ("reso", "30"),
            ("fenv", "70"),
            ("detune", "30"),
            ("attack", "8 ms"),
            ("decay", "500 ms"),
            ("sustain", "78"),
            ("release", "700 ms"),
            ("lfo_depth", "30"),
            ("mod_wheel", "70"),
            ("filter", "58"),
            ("tone", "6"),
            ("space", "52"),
            ("width", "74"),
            ("punch", "35"),
            ("chorus", "24"),
            ("delay", "24"),
            ("reverb", "46"),
            ("rev_mode", "Hall"),
        ],
    ),
    (
        "Cinematic Dark Strings",
        &[
            ("saw", "75"),
            ("brass", "50"),
            ("lead", "20"),
            ("pluck", "0"),
            ("sub", "40"),
            ("cutoff", "1.70 kHz"),
            ("fenv", "18"),
            ("detune", "48"),
            ("attack", "220 ms"),
            ("decay", "1400 ms"),
            ("sustain", "86"),
            ("release", "1700 ms"),
            ("lfo_rate", "0.7"),
            ("lfo_depth", "20"),
            ("filter", "34"),
            ("tone", "-18"),
            ("space", "64"),
            ("width", "88"),
            ("punch", "6"),
            ("chorus", "40"),
            ("reverb", "56"),
            ("rev_mode", "Hall"),
        ],
    ),
    (
        "Cinematic Impact Hit",
        &[
            ("saw", "60"),
            ("brass", "80"),
            ("lead", "30"),
            ("pluck", "45"),
            ("sub", "60"),
            ("octave", "-1"),
            ("cutoff", "5.20 kHz"),
            ("reso", "35"),
            ("fenv", "90"),
            ("attack", "2 ms"),
            ("decay", "900 ms"),
            ("sustain", "35"),
            ("release", "900 ms"),
            ("filter", "66"),
            ("tone", "8"),
            ("space", "56"),
            ("width", "86"),
            ("punch", "80"),
            ("chorus", "18"),
            ("delay", "16"),
            ("reverb", "48"),
            ("rev_mode", "Plate"), ("output", "-5"),
        ],
    ),
    // ---------------------------------------------------------------- Classic (8)
    (
        "Classic Supersaw Lead",
        &[
            ("saw", "95"),
            ("brass", "25"),
            ("lead", "35"),
            ("pluck", "0"),
            ("sub", "30"),
            ("cutoff", "6.20 kHz"),
            ("reso", "25"),
            ("fenv", "55"),
            ("detune", "45"),
            ("attack", "4 ms"),
            ("decay", "450 ms"),
            ("sustain", "78"),
            ("release", "420 ms"),
            ("filter", "64"),
            ("tone", "8"),
            ("space", "38"),
            ("width", "88"),
            ("punch", "42"),
            ("chorus", "26"),
            ("delay", "20"),
            ("reverb", "36"),
            ("rev_mode", "Plate"), ("output", "-4"),
        ],
    ),
    (
        "Classic Trance Arp",
        &[
            ("saw", "80"),
            ("brass", "0"),
            ("lead", "25"),
            ("pluck", "65"),
            ("sub", "35"),
            ("cutoff", "5.60 kHz"),
            ("reso", "28"),
            ("fenv", "70"),
            ("detune", "36"),
            ("attack", "2 ms"),
            ("decay", "350 ms"),
            ("sustain", "30"),
            ("release", "380 ms"),
            ("filter", "62"),
            ("space", "42"),
            ("width", "84"),
            ("punch", "40"),
            ("chorus", "28"),
            ("delay", "24"),
            ("reverb", "38"),
            ("rev_mode", "Hall"),
            ("arp", "On"),
            ("arp_rate", "1/16"),
            ("arp_pattern", "Up"),
            ("arp_gate", "50"),
            ("arp_oct", "2"),
        ],
    ),
    (
        "Classic Brass Stab",
        &[
            ("saw", "50"),
            ("brass", "95"),
            ("lead", "20"),
            ("pluck", "0"),
            ("sub", "40"),
            ("octave", "-1"),
            ("cutoff", "4.20 kHz"),
            ("reso", "28"),
            ("fenv", "88"),
            ("attack", "3 ms"),
            ("decay", "260 ms"),
            ("sustain", "42"),
            ("release", "320 ms"),
            ("filter", "58"),
            ("tone", "6"),
            ("space", "34"),
            ("width", "72"),
            ("punch", "65"),
            ("chorus", "18"),
            ("delay", "12"),
            ("reverb", "30"),
            ("rev_mode", "Plate"),
        ],
    ),
    (
        "Classic Pluck Arp",
        &[
            ("saw", "35"),
            ("brass", "0"),
            ("lead", "15"),
            ("pluck", "90"),
            ("sub", "30"),
            ("cutoff", "4.80 kHz"),
            ("fenv", "65"),
            ("attack", "2 ms"),
            ("decay", "400 ms"),
            ("sustain", "20"),
            ("release", "420 ms"),
            ("filter", "56"),
            ("space", "44"),
            ("width", "80"),
            ("punch", "45"),
            ("chorus", "24"),
            ("delay", "26"),
            ("reverb", "42"),
            ("rev_mode", "Plate"),
            ("arp", "On"),
            ("arp_rate", "1/8"),
            ("arp_pattern", "Up-Down"),
            ("arp_gate", "45"),
            ("arp_oct", "3"),
        ],
    ),
    (
        "Classic Warm Pad",
        &[
            ("saw", "78"),
            ("brass", "48"),
            ("lead", "0"),
            ("pluck", "0"),
            ("sub", "40"),
            ("cutoff", "2.20 kHz"),
            ("fenv", "18"),
            ("detune", "32"),
            ("attack", "180 ms"),
            ("decay", "1200 ms"),
            ("sustain", "86"),
            ("release", "1300 ms"),
            ("filter", "42"),
            ("tone", "-8"),
            ("space", "60"),
            ("width", "86"),
            ("punch", "8"),
            ("chorus", "38"),
            ("reverb", "50"),
            ("rev_mode", "Hall"),
        ],
    ),
    (
        "Classic Pulse Lead",
        &[
            ("saw", "40"),
            ("brass", "20"),
            ("lead", "90"),
            ("pluck", "0"),
            ("sub", "25"),
            ("cutoff", "5.20 kHz"),
            ("reso", "32"),
            ("fenv", "60"),
            ("lfo_depth", "18"),
            ("mod_wheel", "60"),
            ("attack", "4 ms"),
            ("decay", "400 ms"),
            ("sustain", "76"),
            ("release", "380 ms"),
            ("filter", "60"),
            ("space", "36"),
            ("width", "64"),
            ("punch", "38"),
            ("chorus", "20"),
            ("delay", "22"),
            ("reverb", "32"),
            ("rev_mode", "Plate"),
        ],
    ),
    (
        "Classic Analog Bass",
        &[
            ("saw", "55"),
            ("brass", "20"),
            ("lead", "0"),
            ("pluck", "0"),
            ("sub", "95"),
            ("octave", "-1"),
            ("cutoff", "1.20 kHz"),
            ("reso", "30"),
            ("fenv", "55"),
            ("attack", "2 ms"),
            ("decay", "450 ms"),
            ("sustain", "72"),
            ("release", "220 ms"),
            ("filter", "44"),
            ("tone", "-4"),
            ("space", "10"),
            ("width", "28"),
            ("punch", "58"),
            ("chorus", "8"),
            ("delay", "0"),
            ("reverb", "10"),
            ("rev_mode", "Room"), ("output", "-6"),
        ],
    ),
    (
        "Classic Chord Gate",
        &[
            ("saw", "85"),
            ("brass", "55"),
            ("lead", "0"),
            ("pluck", "40"),
            ("sub", "40"),
            ("octave", "-1"),
            ("cutoff", "4.60 kHz"),
            ("fenv", "60"),
            ("detune", "34"),
            ("attack", "4 ms"),
            ("decay", "400 ms"),
            ("sustain", "60"),
            ("release", "420 ms"),
            ("filter", "58"),
            ("space", "38"),
            ("width", "82"),
            ("punch", "48"),
            ("chorus", "26"),
            ("delay", "16"),
            ("reverb", "34"),
            ("rev_mode", "Plate"),
            ("gate", "On"),
            ("gate_rate", "1/16"),
            ("gate_depth", "88"),
            ("gate_mix", "100"),
        ],
    ),
];

// ---------------------------------------------------------------------------------------------------------------
// Patch: the settings a voice and the master chain read.

#[derive(Clone, Copy, Debug)]
pub struct ClubPatch {
    pub filter: f32,
    pub space: f32,
    pub width: f32,
    pub punch: f32,
    pub tone: f32,
    pub release_s: f32,
    pub saw: f32,
    pub brass: f32,
    pub lead: f32,
    pub pluck: f32,
    pub sub: f32,
    pub detune: f32,
    pub cutoff_hz: f32,
    pub reso: f32,
    pub fenv: f32,
    pub attack_s: f32,
    pub decay_s: f32,
    pub sustain: f32,
    pub octave: i32,
    pub lfo_rate: f32,
    pub lfo_depth: f32,
    pub mod_wheel: f32,
    pub bend_st: f32,
    pub glide_s: f32,
    pub arp_on: bool,
    pub arp_rate: u8,
    pub arp_pattern: u8,
    pub arp_gate: f32,
    pub arp_oct: u8,
    pub chorus: f32,
    pub delay: f32,
    pub delay_time: u8,
    pub delay_fb: f32,
    pub reverb: f32,
    pub rev_mode: u8,
    pub gate_on: bool,
    pub gate_rate: u8,
    pub gate_depth: f32,
    pub gate_mix: f32,
}

impl Default for ClubPatch {
    fn default() -> Self {
        ClubPatch {
            filter: 0.50,
            space: 0.35,
            width: 0.60,
            punch: 0.30,
            tone: 0.0,
            release_s: 0.300,
            saw: 0.55,
            brass: 0.15,
            lead: 0.20,
            pluck: 0.30,
            sub: 0.30,
            detune: 0.25,
            cutoff_hz: 5000.0,
            reso: 0.25,
            fenv: 0.45,
            attack_s: 0.006,
            decay_s: 0.400,
            sustain: 0.65,
            octave: 0,
            lfo_rate: 5.0,
            lfo_depth: 0.12,
            mod_wheel: 0.55,
            bend_st: 2.0,
            glide_s: 0.0,
            arp_on: false,
            arp_rate: 2,
            arp_pattern: 0,
            arp_gate: 0.60,
            arp_oct: 1,
            chorus: 0.20,
            delay: 0.0,
            delay_time: 0,
            delay_fb: 0.30,
            reverb: 0.35,
            rev_mode: 0,
            gate_on: false,
            gate_rate: 2,
            gate_depth: 0.70,
            gate_mix: 1.0,
        }
    }
}

fn patch_from(steps: &[i32]) -> ClubPatch {
    let pv = ParamView { steps, defs: &PARAMS };
    let pct = |id: &str| (pv.by_id(id) / 100.0).clamp(0.0, 1.0);
    ClubPatch {
        filter: pct("filter"),
        space: pct("space"),
        width: pct("width"),
        punch: pct("punch"),
        tone: (pv.by_id("tone") / 100.0).clamp(-1.0, 1.0),
        release_s: (pv.by_id("release") / 1000.0).clamp(0.02, 3.0),
        saw: pct("saw"),
        brass: pct("brass"),
        lead: pct("lead"),
        pluck: pct("pluck"),
        sub: pct("sub"),
        detune: pct("detune"),
        cutoff_hz: pv.by_id("cutoff").clamp(40.0, 16_000.0),
        reso: pct("reso"),
        fenv: pct("fenv"),
        attack_s: (pv.by_id("attack") / 1000.0).clamp(0.001, 2.0),
        decay_s: (pv.by_id("decay") / 1000.0).clamp(0.01, 3.0),
        sustain: pct("sustain"),
        octave: pv.step_by_id("octave").clamp(0, 4) - 2,
        lfo_rate: pv.by_id("lfo_rate").clamp(0.2, 10.0),
        lfo_depth: pct("lfo_depth"),
        mod_wheel: pct("mod_wheel"),
        bend_st: pv.by_id("bend").clamp(0.0, 12.0),
        glide_s: (pv.by_id("glide") / 1000.0).clamp(0.0, 0.200),
        arp_on: pv.step_by_id("arp") != 0,
        arp_rate: pv.step_by_id("arp_rate").clamp(0, 5) as u8,
        arp_pattern: pv.step_by_id("arp_pattern").clamp(0, 4) as u8,
        arp_gate: (pv.by_id("arp_gate") / 100.0).clamp(0.05, 1.0),
        arp_oct: (pv.step_by_id("arp_oct").clamp(0, 3) + 1) as u8,
        chorus: pct("chorus"),
        delay: pct("delay"),
        delay_time: pv.step_by_id("delay_time").clamp(0, 4) as u8,
        delay_fb: (pv.by_id("delay_fb") / 100.0).clamp(0.0, 0.70),
        reverb: pct("reverb"),
        rev_mode: pv.step_by_id("rev_mode").clamp(0, 2) as u8,
        gate_on: pv.step_by_id("gate") != 0,
        gate_rate: pv.step_by_id("gate_rate").clamp(0, 5) as u8,
        gate_depth: pct("gate_depth"),
        gate_mix: pct("gate_mix"),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Timing helpers (tempo-synced arp / gate / delay)

/// Beats per step for a rate menu entry: quarter, eighth, sixteenth, thirty-second, eighth triplet and
/// sixteenth triplet (half an eighth-triplet step). Quarter-note beats, as `NoteDivision::beats()`.
fn step_beats(index: u8) -> f32 {
    match index {
        0 => NoteDivision::Quarter.beats(),
        1 => NoteDivision::Eighth.beats(),
        2 => NoteDivision::Sixteenth.beats(),
        3 => NoteDivision::ThirtySecond.beats(),
        4 => NoteDivision::EighthTriplet.beats(),
        _ => NoteDivision::EighthTriplet.beats() * 0.5,
    }
}

/// Delay time in quarter-note beats for a Delay Time menu entry.
fn delay_beats(index: u8) -> f32 {
    match index {
        0 => NoteDivision::Eighth.beats(),
        1 => NoteDivision::Quarter.beats(),
        2 => NoteDivision::DottedEighth.beats(),
        3 => NoteDivision::QuarterTriplet.beats(),
        _ => NoteDivision::Sixteenth.beats(),
    }
}

#[inline]
fn flush_out(x: f32) -> f32 {
    if !x.is_finite() || (x != 0.0 && x.abs() < f32::MIN_POSITIVE) { 0.0 } else { x }
}

#[inline]
fn hash01(mut x: u32) -> f32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    (x & 0xffff) as f32 / 65_536.0
}

const UNISON: usize = 7;
const LN2_1200: f32 = std::f32::consts::LN_2 / 1200.0;
/// 1/sqrt(7): equal-power normalisation of the seven-voice unison.
const SAW_NORM: f32 = 0.377_964_47;
const MAX_VOICES: usize = 24;
const ARP_VOICES: usize = 12;
const OUT_GAIN: f32 = 0.62;

// ---------------------------------------------------------------------------------------------------------------
// Voice: five layered oscillators, amp + filter envelopes and a ZDF state-variable low-pass.

pub struct ClubVoice {
    rate: f32,
    // Oscillators (built once in `new`).
    saw: [Oscillator; UNISON],
    brass_a: Oscillator,
    brass_b: Oscillator,
    lead_a: Oscillator,
    lead_b: Oscillator,
    pluck_a: Oscillator,
    pluck_b: Oscillator,
    sub_osc: Oscillator,
    amp_env: Adsr,
    filt_env: Adsr,
    filt_l: Svf,
    filt_r: Svf,
    // Snapshot taken at `start`: the voice timbre does not jump when a preset changes mid-note.
    active: bool,
    vel_gain: f32,
    vel_oct: f32,
    g_saw: f32,
    g_brass: f32,
    g_lead: f32,
    g_pluck: f32,
    g_sub: f32,
    brass_l: f32,
    brass_r: f32,
    lead_l: f32,
    lead_r: f32,
    pluck_l: f32,
    pluck_r: f32,
    sub_l: f32,
    sub_r: f32,
    saw_ratio: [f32; UNISON],
    saw_gl: [f32; UNISON],
    saw_gr: [f32; UNISON],
    cutoff_base: f32,
    reso_q: f32,
    fenv: f32,
    octave: i32,
    lfo_rate: f32,
    lfo_depth: f32,
    mod_wheel: f32,
    pluck_env: f32,
    pluck_mul: f32,
    lfo_phase: f32,
    /// Last pitch/key seen, so the arpeggiator can follow the direct player's pitch bend.
    last_pitch: f32,
    last_key: u8,
}

impl ClubVoice {
    fn configure_osc(o: &mut Oscillator, wave: Waveform, pw: f32) {
        o.set_waveform(wave);
        o.set_pulse_width(pw);
    }

    fn reset_phases(&mut self, seed: u32) {
        for (i, o) in self.saw.iter_mut().enumerate() {
            o.set_phase(hash01(seed ^ (i as u32 + 1).wrapping_mul(0x9e37_79b9)));
        }
        self.brass_a.set_phase(hash01(seed ^ 0x1357_9bdf));
        self.brass_b.set_phase(hash01(seed ^ 0x2468_ace1));
        self.lead_a.set_phase(hash01(seed ^ 0x0f0f_1234));
        self.lead_b.set_phase(hash01(seed ^ 0x7a7a_5678));
        self.pluck_a.set_phase(hash01(seed ^ 0x3333_aaaa));
        self.pluck_b.set_phase(hash01(seed ^ 0x5555_cccc));
        self.sub_osc.set_phase(0.0);
    }
}

impl Voice for ClubVoice {
    type Patch = ClubPatch;

    fn new(rate: f32) -> Self {
        let mut saw: [Oscillator; UNISON] = std::array::from_fn(|_| {
            let mut o = Oscillator::new(rate);
            ClubVoice::configure_osc(&mut o, Waveform::Saw, 0.5);
            o
        });
        for o in &mut saw {
            o.set_waveform(Waveform::Saw);
        }
        let mut brass_a = Oscillator::new(rate);
        ClubVoice::configure_osc(&mut brass_a, Waveform::Saw, 0.5);
        let mut brass_b = Oscillator::new(rate);
        ClubVoice::configure_osc(&mut brass_b, Waveform::Square, 0.34);
        let mut lead_a = Oscillator::new(rate);
        ClubVoice::configure_osc(&mut lead_a, Waveform::Square, 0.44);
        let mut lead_b = Oscillator::new(rate);
        ClubVoice::configure_osc(&mut lead_b, Waveform::Saw, 0.5);
        let mut pluck_a = Oscillator::new(rate);
        ClubVoice::configure_osc(&mut pluck_a, Waveform::Saw, 0.5);
        let mut pluck_b = Oscillator::new(rate);
        ClubVoice::configure_osc(&mut pluck_b, Waveform::Triangle, 0.5);
        let mut sub_osc = Oscillator::new(rate);
        ClubVoice::configure_osc(&mut sub_osc, Waveform::Sine, 0.5);
        ClubVoice {
            rate,
            saw,
            brass_a,
            brass_b,
            lead_a,
            lead_b,
            pluck_a,
            pluck_b,
            sub_osc,
            amp_env: Adsr::new(rate, AdsrParams::new(0.006, 0.4, 0.65, 0.3)),
            filt_env: Adsr::new(rate, AdsrParams::new(0.004, 0.25, 0.22, 0.3)),
            filt_l: Svf::new(),
            filt_r: Svf::new(),
            active: false,
            vel_gain: 1.0,
            vel_oct: 0.0,
            g_saw: 0.0,
            g_brass: 0.0,
            g_lead: 0.0,
            g_pluck: 0.0,
            g_sub: 0.0,
            brass_l: 0.7071,
            brass_r: 0.7071,
            lead_l: 0.7071,
            lead_r: 0.7071,
            pluck_l: 0.7071,
            pluck_r: 0.7071,
            sub_l: 0.7071,
            sub_r: 0.7071,
            saw_ratio: [1.0; UNISON],
            saw_gl: [0.5; UNISON],
            saw_gr: [0.5; UNISON],
            cutoff_base: 5000.0,
            reso_q: 2.0,
            fenv: 0.45,
            octave: 0,
            lfo_rate: 5.0,
            lfo_depth: 0.12,
            mod_wheel: 0.55,
            pluck_env: 1.0,
            pluck_mul: 1.0,
            lfo_phase: 0.0,
            last_pitch: 60.0,
            last_key: 60,
        }
    }

    fn start(&mut self, note: &Note, patch: &ClubPatch, how: Start) {
        let was_active = self.active;
        let retrig = how != Start::New;
        let rate = self.rate;
        self.last_key = note.key;
        self.last_pitch = note.pitch;
        self.vel_gain = note.velocity.clamp(0.001, 1.0).powf(1.3) * 1.15;
        self.vel_oct = (note.velocity - 0.7) * 2.2;
        self.g_saw = patch.saw;
        self.g_brass = 0.80 * patch.brass;
        self.g_lead = 0.75 * patch.lead;
        self.g_pluck = 0.90 * patch.pluck;
        self.g_sub = 0.85 * patch.sub;
        let (bl, br) = equal_power_pan(-0.20);
        let (ll, lr) = equal_power_pan(0.08);
        let (pl, pr) = equal_power_pan(0.22);
        let (sl, sr) = equal_power_pan(0.0);
        self.brass_l = bl;
        self.brass_r = br;
        self.lead_l = ll;
        self.lead_r = lr;
        self.pluck_l = pl;
        self.pluck_r = pr;
        self.sub_l = sl;
        self.sub_r = sr;
        let cents = patch.detune.clamp(0.0, 1.0) * 42.0;
        for u in 0..UNISON {
            let t = if UNISON <= 1 { 0.0 } else { (u as f32 / (UNISON - 1) as f32) * 2.0 - 1.0 };
            self.saw_ratio[u] = (t * cents * LN2_1200).exp();
            let (gl, gr) = equal_power_pan(t * 0.82);
            self.saw_gl[u] = gl;
            self.saw_gr[u] = gr;
        }
        self.cutoff_base = patch.cutoff_hz.clamp(60.0, 0.45 * rate);
        self.reso_q = 0.7 + patch.reso.clamp(0.0, 1.0) * 5.3;
        self.fenv = patch.fenv.clamp(0.0, 1.0);
        self.octave = patch.octave.clamp(-2, 2);
        self.lfo_rate = patch.lfo_rate.clamp(0.2, 10.0);
        self.lfo_depth = patch.lfo_depth.clamp(0.0, 1.0);
        self.mod_wheel = patch.mod_wheel.clamp(0.0, 1.0);
        let att = patch.attack_s.clamp(0.001, 2.0);
        let dec = patch.decay_s.clamp(0.01, 3.0);
        let sus = patch.sustain.clamp(0.0, 1.0);
        let rel = patch.release_s.clamp(0.02, 3.0);
        self.amp_env.set_params(AdsrParams::new(att, dec, sus, rel));
        self.filt_env.set_params(AdsrParams::new((att * 0.6).max(0.001), (dec * 0.55).max(0.02), 0.22, rel));
        if retrig && was_active {
            self.amp_env.gate_on();
            self.filt_env.gate_on();
        } else {
            self.reset_phases(note.seed);
            self.filt_l.reset();
            self.filt_r.reset();
            self.amp_env.reset();
            self.amp_env.gate_on();
            self.filt_env.reset();
            self.filt_env.gate_on();
            self.pluck_env = 1.0;
            self.lfo_phase = hash01(note.seed ^ 0x55aa_1234);
        }
        let tau = (dec * 0.32).clamp(0.035, 0.9);
        self.pluck_mul = (-1.0 / (tau * rate)).exp();
        self.active = true;
    }

    fn stop(&mut self, _note: &Note, _patch: &ClubPatch) {
        self.amp_env.gate_off();
        self.filt_env.gate_off();
    }

    fn render(&mut self, note: &Note, patch: &ClubPatch, left: &mut [f32], right: &mut [f32]) -> bool {
        let n = left.len().min(right.len());
        if n == 0 || !self.active {
            return false;
        }
        let rate = self.rate;
        let pitch = note.pitch + 12.0 * self.octave as f32;
        let f0 = 440.0 * ((pitch - 69.0) / 12.0).exp2();
        let f_macro = ((patch.filter.clamp(0.0, 1.0) - 0.5) * 4.0).exp2();
        let wheel = note.wheel.clamp(0.0, 1.0);
        let wheel_oct = 1.5 * wheel * self.mod_wheel;
        let vib_wheel = 16.0 * wheel * self.mod_wheel;
        let lfo_inc = self.lfo_rate / rate;
        let q = self.reso_q;
        let base_cut = self.cutoff_base * f_macro;
        let max_cut = (0.45 * rate).min(18_000.0);
        let fenv_depth = self.fenv * 3.2;
        let ratio = self.saw_ratio;
        let sgl = self.saw_gl;
        let sgr = self.saw_gr;
        let (bl, br) = (self.brass_l, self.brass_r);
        let (ll, lr) = (self.lead_l, self.lead_r);
        let (pl, prl) = (self.pluck_l, self.pluck_r);
        let (sl, sr) = (self.sub_l, self.sub_r);
        let (g_saw, g_brass, g_lead, g_pluck, g_sub) =
            (self.g_saw, self.g_brass, self.g_lead, self.g_pluck, self.g_sub);
        let mut any = false;
        self.last_pitch = note.pitch;
        self.last_key = note.key;
        for i in 0..n {
            let lfo = (self.lfo_phase * TAU).sin();
            self.lfo_phase += lfo_inc;
            if self.lfo_phase >= 1.0 {
                self.lfo_phase -= 1.0;
            }
            let cents = self.lfo_depth * 38.0 * lfo + vib_wheel;
            let f = f0 * (1.0 + cents * LN2_1200);
            let env = self.amp_env.next();
            let fenv_val = self.filt_env.next();
            let pl_env = 0.06 + 0.94 * self.pluck_env;
            self.pluck_env *= self.pluck_mul;
            let mut xl = 0.0f32;
            let mut xr = 0.0f32;
            if g_saw > 1e-4 {
                let mut a = 0.0f32;
                let mut b = 0.0f32;
                for u in 0..UNISON {
                    let s = self.saw[u].next_at(f * ratio[u]);
                    a += s * sgl[u];
                    b += s * sgr[u];
                }
                let g = g_saw * SAW_NORM;
                xl += a * g;
                xr += b * g;
            }
            if g_brass > 1e-4 {
                let s1 = self.brass_a.next_at(f * 1.0035);
                let s2 = self.brass_b.next_at(f * 0.9965);
                let m = (s1 * 0.62 + s2 * 0.38) * g_brass;
                xl += m * bl;
                xr += m * br;
            }
            if g_lead > 1e-4 {
                let s1 = self.lead_a.next_at(f * 1.002);
                let s2 = self.lead_b.next_at(f * 2.004);
                let m = (s1 * 0.58 + s2 * 0.36) * g_lead;
                xl += m * ll;
                xr += m * lr;
            }
            if g_pluck > 1e-4 {
                let s1 = self.pluck_a.next_at(f * 2.002);
                let s2 = self.pluck_b.next_at(f * 1.996);
                let m = (s1 * 0.62 + s2 * 0.48) * g_pluck * pl_env;
                xl += m * pl;
                xr += m * prl;
            }
            if g_sub > 1e-4 {
                let m = self.sub_osc.next_at(f * 0.5) * g_sub;
                xl += m * sl;
                xr += m * sr;
            }
            let g = env * self.vel_gain;
            xl = (xl * g * 1.1).tanh() * 0.9;
            xr = (xr * g * 1.1).tanh() * 0.9;
            let cut = (base_cut * (fenv_depth * fenv_val + self.vel_oct + wheel_oct).exp2()).clamp(40.0, max_cut);
            let params = SvfParams::new(rate, cut, q);
            let out_l = self.filt_l.process_with(xl, &params).low;
            let out_r = self.filt_r.process_with(xr, &params).low;
            left[i] += flush_out(out_l);
            right[i] += flush_out(out_r);
            any |= self.amp_env.is_active();
        }
        if !any {
            self.active = false;
        }
        any
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Dsp: direct player + arp player + master chain.

/// What this instrument needs to stand at the suite's level (`aq_suite::finish`).
const TRIM_DB: f32 = -9.0;

pub struct ClubDsp {
    /// The suite's last stage.
    finish: aq_suite::finish::Finish,
    rate: f32,
    player: Player<ClubVoice>,
    arp_player: Player<ClubVoice>,
    patch: ClubPatch,
    arp_patch: ClubPatch,
    // Punch transient shaper.
    punch_fast_l: f32,
    punch_fast_r: f32,
    punch_slow_l: f32,
    punch_slow_r: f32,
    punch_fast_coeff: f32,
    punch_slow_coeff: f32,
    punch_gain_l: f32,
    punch_gain_r: f32,
    punch_gain_coeff: f32,
    // Master processors. The tilt is two state-preserving shelves updated at chunk rate (TiltEq::set would rebuild
    // its biquads from zero state every call).
    tilt_lo_l: TptBiquad,
    tilt_hi_l: TptBiquad,
    tilt_lo_r: TptBiquad,
    tilt_hi_r: TptBiquad,
    chorus: Chorus,
    delay_l: DelayLine,
    delay_r: DelayLine,
    plate: Plate,
    hall: Fdn8,
    room: Room,
    // Smoothed controls.
    sm_filter: Smoother,
    sm_space: Smoother,
    sm_width: Smoother,
    sm_punch: Smoother,
    sm_tone: Smoother,
    sm_arp: Smoother,
    sm_chorus: Smoother,
    sm_delay: Smoother,
    sm_delay_fb: Smoother,
    sm_delay_beats: Smoother,
    sm_reverb: Smoother,
    sm_w_plate: Smoother,
    sm_w_hall: Smoother,
    sm_w_room: Smoother,
    sm_gate: Smoother,
    sm_gate_depth: Smoother,
    sm_gate_mix: Smoother,
    gate_gain: f32,
    gate_coeff: f32,
    // Arpeggiator state.
    held_keys: [u8; 128],
    held_count: usize,
    arp_running: bool,
    arp_step: u64,
    last_step_idx: i64,
    arp_gate_end: u64,
    arp_active_keys: [u8; 16],
    arp_active_count: usize,
    arp_random: u32,
    arp_was_on: bool,
    arp_bend_last: f32,
    arp_wheel_last: f32,
    // Timing.
    pos: u64,
    beat: f64,
    tempo: f32,
    song_beats: Option<f64>,
    tempo_sync: TempoSync,
    beats_per_sample: f64,
    tail_peak: f32,
    fresh: bool,
}

impl ClubDsp {
    fn configure_smoothers(&mut self, jump: bool) {
        let p = self.patch;
        let targets = [
            (0, p.filter),
            (1, p.space),
            (2, p.width),
            (3, p.punch),
            (4, p.tone),
            (5, if p.arp_on { 1.0 } else { 0.0 }),
            (6, p.chorus),
            (7, p.delay),
            (8, p.delay_fb),
            (9, delay_beats(p.delay_time)),
            (10, p.reverb),
            (11, if p.rev_mode == 0 { 1.0 } else { 0.0 }),
            (12, if p.rev_mode == 1 { 1.0 } else { 0.0 }),
            (13, if p.rev_mode == 2 { 1.0 } else { 0.0 }),
            (14, if p.gate_on { 1.0 } else { 0.0 }),
            (15, p.gate_depth),
            (16, p.gate_mix),
        ];
        let some = |v: &mut Smoother, x: f32, jump: bool| {
            if jump {
                v.jump(x);
            } else {
                v.set_target(x);
            }
        };
        for (which, x) in targets {
            match which {
                0 => some(&mut self.sm_filter, x, jump),
                1 => some(&mut self.sm_space, x, jump),
                2 => some(&mut self.sm_width, x, jump),
                3 => some(&mut self.sm_punch, x, jump),
                4 => some(&mut self.sm_tone, x, jump),
                5 => some(&mut self.sm_arp, x, jump),
                6 => some(&mut self.sm_chorus, x, jump),
                7 => some(&mut self.sm_delay, x, jump),
                8 => some(&mut self.sm_delay_fb, x, jump),
                9 => some(&mut self.sm_delay_beats, x, jump),
                10 => some(&mut self.sm_reverb, x, jump),
                11 => some(&mut self.sm_w_plate, x, jump),
                12 => some(&mut self.sm_w_hall, x, jump),
                13 => some(&mut self.sm_w_room, x, jump),
                14 => some(&mut self.sm_gate, x, jump),
                15 => some(&mut self.sm_gate_depth, x, jump),
                _ => some(&mut self.sm_gate_mix, x, jump),
            }
        }
        if jump {
            self.gate_gain = 1.0;
        }
    }

    fn sync_held(&mut self) {
        let lit = self.player.lit();
        let mut count = 0usize;
        for k in 0..128usize {
            if (lit[k >> 6] >> (k & 63)) & 1 != 0 {
                self.held_keys[count] = k as u8;
                count += 1;
            }
        }
        self.held_count = count;
    }

    fn arp_off_all(&mut self) {
        for i in 0..self.arp_active_count {
            let key = self.arp_active_keys[i];
            self.arp_player.note_off(key, 0, None, &self.arp_patch);
        }
        self.arp_active_count = 0;
    }

    fn arp_note_on(&mut self, key: u8, velocity: f32) {
        let key = key.min(127);
        self.arp_player.note_on(key, 0, None, velocity, &self.arp_patch);
        if self.arp_active_count < self.arp_active_keys.len() {
            self.arp_active_keys[self.arp_active_count] = key;
            self.arp_active_count += 1;
        }
    }

    /// Key of arpeggio sequence position `idx` (ascending held keys, then each octave up).
    fn arp_seq_key(&self, idx: usize) -> u8 {
        let oct = self.patch.arp_oct.clamp(1, 4) as usize;
        let held = self.held_count.max(1);
        let key = self.held_keys[(idx / oct) % held].saturating_add((12 * (idx % oct)) as u8);
        key.min(127)
    }

    fn arp_pattern_index(&mut self, step: u64, len: usize, pattern: u8) -> usize {
        let len = len.max(1);
        match pattern {
            1 => len - 1 - (step as usize % len),
            2 => {
                let period = if len > 1 { 2 * len - 2 } else { 1 };
                let j = step as usize % period;
                if j < len { j } else { 2 * len - 2 - j }
            }
            3 => {
                self.arp_random = self.arp_random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                ((self.arp_random >> 8) as usize) % len
            }
            _ => step as usize % len,
        }
    }

    fn arp_trigger(&mut self, at_pos: u64) {
        self.arp_off_all();
        if self.held_count == 0 {
            return;
        }
        let oct = self.patch.arp_oct.clamp(1, 4) as usize;
        let len = self.held_count * oct;
        let step = self.arp_step;
        self.arp_step = self.arp_step.wrapping_add(1);
        let accent = if step % 4 == 0 { 0.92 } else { 0.78 };
        if self.patch.arp_pattern == 4 {
            let count = len.min(ARP_VOICES);
            for j in 0..count {
                let key = self.arp_seq_key(j);
                self.arp_note_on(key, accent);
            }
        } else {
            let idx = self.arp_pattern_index(step, len, self.patch.arp_pattern);
            let key = self.arp_seq_key(idx);
            self.arp_note_on(key, accent);
        }
        let beats = step_beats(self.patch.arp_rate) as f64;
        let step_frames = (beats * f64::from(self.tempo_sync.seconds_per_beat()) * self.rate as f64).max(1.0);
        let gate_frames = ((step_frames * self.patch.arp_gate.clamp(0.05, 1.0) as f64).round() as u64).max(1);
        self.arp_gate_end = at_pos.saturating_add(gate_frames);
    }

    /// Called at the top of each internal chunk: keeps the held-key set, starts/stops steps and closes the arp gate.
    fn sync_arp(&mut self) {
        let on = self.patch.arp_on;
        if on != self.arp_was_on {
            self.arp_off_all();
            self.arp_running = false;
            self.arp_gate_end = 0;
            self.arp_step = 0;
            self.arp_was_on = on;
        }
        self.sync_held();
        if !on || self.held_count == 0 {
            if self.arp_running || self.arp_active_count > 0 {
                self.arp_off_all();
            }
            self.arp_running = false;
            self.arp_gate_end = 0;
            return;
        }
        let sb = step_beats(self.patch.arp_rate) as f64;
        let idx = (self.beat / sb + 1e-9).floor() as i64;
        if !self.arp_running {
            self.arp_running = true;
            self.arp_step = 0;
            self.last_step_idx = idx;
            self.arp_trigger(self.pos);
        } else if idx != self.last_step_idx {
            self.last_step_idx = idx;
            self.arp_trigger(self.pos);
        } else if self.arp_gate_end > 0 && self.pos >= self.arp_gate_end {
            self.arp_off_all();
            self.arp_gate_end = 0;
        }
    }

    /// Mirror the direct player's pitch bend and mod wheel onto the arp voice pool.
    fn mirror_performance(&mut self) {
        let bends = self.patch.bend_st.max(0.01);
        let semi = match self.player.newest() {
            Some(v) => (v.last_pitch - f32::from(v.last_key)).clamp(-bends, bends),
            None => self.arp_bend_last,
        };
        if (semi - self.arp_bend_last).abs() > 0.02 {
            self.arp_bend_last = semi;
            let value = (0.5 + 0.5 * semi / bends).clamp(0.0, 1.0);
            self.arp_player.event(&NoteEvent::<()>::MidiPitchBend { timing: 0, channel: 0, value }, &self.arp_patch);
        }
        let w = self.player.wheel().clamp(0.0, 1.0);
        if (w - self.arp_wheel_last).abs() > 0.01 {
            self.arp_wheel_last = w;
            self.arp_player.event(&NoteEvent::<()>::MidiCC { timing: 0, channel: 0, cc: 1, value: w }, &self.arp_patch);
        }
    }
}

impl AqSynth for ClubDsp {
    type Voice = ClubVoice;
    type Picture = ();

    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1000.0 { rate } else { 48_000.0 };
        let starts: [i32; PARAMS.len()] = std::array::from_fn(|k| PARAMS[k].start);
        let patch = patch_from(&starts);
        let mut player = Player::new(rate, MAX_VOICES);
        player.mode = Mode::Poly;
        player.each = 1;
        player.glide = patch.glide_s;
        player.bends = patch.bend_st;
        let mut arp_player = Player::new(rate, ARP_VOICES);
        arp_player.mode = Mode::Poly;
        arp_player.each = 1;
        arp_player.glide = 0.0;
        arp_player.bends = patch.bend_st;
        let mut plate = Plate::new(rate);
        plate.set(2.40, 6500.0, 10.0, 40.0);
        plate.set_output_gain(1.0);
        let mut hall = Fdn8::new(rate, 3.00, 58.0, 5500.0, 1.10);
        hall.set_rt60(3.00);
        hall.set_damping(5500.0);
        hall.set_size_ms(58.0);
        hall.set_modulation_ms(1.10);
        let mut room = Room::new(rate);
        room.set(0.90, 22.0, 6500.0, 0.70);
        room.set_predelay_ms(4.0);
        room.set_output_gain(1.0);
        let sm = |time_ms: f32, initial: f32| Smoother::one_pole(rate, time_ms, initial);
        let db = delay_beats(patch.delay_time);
        let (pw, ph, pr) = (
            if patch.rev_mode == 0 { 1.0 } else { 0.0 },
            if patch.rev_mode == 1 { 1.0 } else { 0.0 },
            if patch.rev_mode == 2 { 1.0 } else { 0.0 },
        );
        ClubDsp {
            finish: aq_suite::finish::Finish::new(rate, TRIM_DB),
            rate,
            player,
            arp_player,
            patch,
            arp_patch: patch,
            punch_fast_l: 0.0,
            punch_fast_r: 0.0,
            punch_slow_l: 0.0,
            punch_slow_r: 0.0,
            punch_fast_coeff: 1.0 - (-1.0 / (0.0030 * rate)).exp(),
            punch_slow_coeff: 1.0 - (-1.0 / (0.090 * rate)).exp(),
            punch_gain_l: 1.0,
            punch_gain_r: 1.0,
            punch_gain_coeff: 1.0 - (-1.0 / (0.0025 * rate)).exp(),
            tilt_lo_l: TptBiquad::low_shelf(rate, 900.0, 0.0),
            tilt_hi_l: TptBiquad::high_shelf(rate, 900.0, 0.0),
            tilt_lo_r: TptBiquad::low_shelf(rate, 900.0, 0.0),
            tilt_hi_r: TptBiquad::high_shelf(rate, 900.0, 0.0),
            chorus: Chorus::new(rate),
            delay_l: DelayLine::from_ms(rate, 2000.0),
            delay_r: DelayLine::from_ms(rate, 2000.0),
            plate,
            hall,
            room,
            sm_filter: sm(18.0, patch.filter),
            sm_space: sm(18.0, patch.space),
            sm_width: sm(18.0, patch.width),
            sm_punch: sm(18.0, patch.punch),
            sm_tone: sm(18.0, patch.tone),
            sm_arp: sm(8.0, if patch.arp_on { 1.0 } else { 0.0 }),
            sm_chorus: sm(18.0, patch.chorus),
            sm_delay: sm(18.0, patch.delay),
            sm_delay_fb: sm(18.0, patch.delay_fb),
            sm_delay_beats: sm(30.0, db),
            sm_reverb: sm(18.0, patch.reverb),
            sm_w_plate: sm(18.0, pw),
            sm_w_hall: sm(18.0, ph),
            sm_w_room: sm(18.0, pr),
            sm_gate: sm(12.0, if patch.gate_on { 1.0 } else { 0.0 }),
            sm_gate_depth: sm(12.0, patch.gate_depth),
            sm_gate_mix: sm(12.0, patch.gate_mix),
            gate_gain: 1.0,
            gate_coeff: 1.0 - (-1.0 / (0.0018 * rate)).exp(),
            held_keys: [0; 128],
            held_count: 0,
            arp_running: false,
            arp_step: 0,
            last_step_idx: 0,
            arp_gate_end: 0,
            arp_active_keys: [0; 16],
            arp_active_count: 0,
            arp_random: 0x1234_5678,
            arp_was_on: false,
            arp_bend_last: 0.0,
            arp_wheel_last: 0.0,
            pos: 0,
            beat: 0.0,
            tempo: 120.0,
            song_beats: None,
            tempo_sync: TempoSync::new(120.0),
            beats_per_sample: 120.0 / 60.0 / rate as f64,
            tail_peak: 0.0,
            fresh: true,
        }
    }

    fn reset(&mut self) {
        self.finish.reset();
        self.player.reset();
        self.arp_player.reset();
        self.player.glide = self.patch.glide_s;
        self.player.bends = self.patch.bend_st;
        self.arp_player.glide = 0.0;
        self.arp_player.bends = self.patch.bend_st;
        self.punch_fast_l = 0.0;
        self.punch_fast_r = 0.0;
        self.punch_slow_l = 0.0;
        self.punch_slow_r = 0.0;
        self.punch_gain_l = 1.0;
        self.punch_gain_r = 1.0;
        self.tilt_lo_l.reset();
        self.tilt_hi_l.reset();
        self.tilt_lo_r.reset();
        self.tilt_hi_r.reset();
        self.chorus.reset();
        self.delay_l.reset();
        self.delay_r.reset();
        self.plate.reset();
        self.hall.reset();
        self.room.reset();
        self.gate_gain = 1.0;
        self.held_count = 0;
        self.arp_running = false;
        self.arp_step = 0;
        self.last_step_idx = 0;
        self.arp_gate_end = 0;
        self.arp_active_count = 0;
        self.arp_random = 0x1234_5678;
        self.arp_was_on = false;
        self.arp_bend_last = 0.0;
        self.arp_wheel_last = 0.0;
        self.pos = 0;
        self.beat = self.song_beats.unwrap_or(0.0);
        self.tail_peak = 0.0;
        self.fresh = true;
    }

    fn set(&mut self, steps: &[i32], song: &Song) {
        let starts: [i32; PARAMS.len()] = std::array::from_fn(|k| PARAMS[k].start);
        let s = if steps.len() >= PARAMS.len() { steps } else { &starts };
        self.patch = patch_from(s);
        self.finish.set_output(ParamView { steps: s, defs: &PARAMS }.by_id("output"));
        self.arp_patch = self.patch;
        let p = self.patch;
        self.tempo = if song.tempo.is_finite() { song.tempo.clamp(30.0, 300.0) } else { 120.0 };
        self.tempo_sync = TempoSync::new(self.tempo);
        self.beats_per_sample = 1.0 / (f64::from(self.tempo_sync.seconds_per_beat()) * self.rate as f64);
        self.song_beats = song.beats;
        if let Some(b) = song.beats {
            if b.is_finite() {
                self.beat = b;
            }
        }
        self.player.mode = Mode::Poly;
        self.player.each = 1;
        self.player.glide = p.glide_s;
        self.player.bends = p.bend_st;
        self.arp_player.mode = Mode::Poly;
        self.arp_player.each = 1;
        self.arp_player.glide = 0.0;
        self.arp_player.bends = p.bend_st;
        self.configure_smoothers(false);
    }

    fn player(&mut self) -> (&mut Player<Self::Voice>, &<Self::Voice as Voice>::Patch) {
        (&mut self.player, &self.patch)
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        let n = left.len().min(right.len());
        if n == 0 {
            return;
        }
        left[..n].fill(0.0);
        right[..n].fill(0.0);
        if self.fresh {
            self.fresh = false;
            self.configure_smoothers(true);
        }
        let bps = self.beats_per_sample;
        let mut block_peak = 0.0f32;
        let mut at = 0usize;
        while at < n {
            self.sync_arp();
            let mut run = (n - at).min(64);
            if self.patch.arp_on && self.arp_running {
                let sb = step_beats(self.patch.arp_rate) as f64;
                let next_bound = (self.last_step_idx as f64 + 1.0) * sb;
                let frames = (((next_bound - self.beat).max(0.0)) / bps).ceil() as usize;
                run = run.min(frames.max(1));
                if self.arp_gate_end > self.pos {
                    let g = (self.arp_gate_end - self.pos) as usize;
                    run = run.min(g.max(1));
                }
            }
            // Direct voices.
            self.player.render(&self.patch, &mut left[at..at + run], &mut right[at..at + run]);
            self.mirror_performance();
            // Arpeggio voices.
            let mut arp_l = [0.0f32; 64];
            let mut arp_r = [0.0f32; 64];
            let al = &mut arp_l[..run];
            let ar = &mut arp_r[..run];
            al.fill(0.0);
            ar.fill(0.0);
            self.arp_player.render(&self.arp_patch, al, ar);
            // Coefficients that only need chunk-rate updates.
            let tilt_db = self.sm_tone.value() * 8.0;
            let q_shelf = std::f32::consts::FRAC_1_SQRT_2;
            self.tilt_lo_l.set_freq_gain(900.0, q_shelf, -tilt_db * 0.5);
            self.tilt_hi_l.set_freq_gain(900.0, q_shelf, tilt_db * 0.5);
            self.tilt_lo_r.set_freq_gain(900.0, q_shelf, -tilt_db * 0.5);
            self.tilt_hi_r.set_freq_gain(900.0, q_shelf, tilt_db * 0.5);
            self.chorus.set(0.45, 11.0, 3.2, 0.80 * self.sm_chorus.value(), 0.08);
            let delay_samples = (f64::from(self.sm_delay_beats.value())
                * f64::from(self.tempo_sync.seconds_per_beat())
                * self.rate as f64)
                .clamp(1.0, self.delay_l.capacity() as f64 - 4.0) as f32;
            let gate_beats = step_beats(self.patch.gate_rate) as f64;
            let mut beat_k = self.beat;
            for k in 0..run {
                let sp = self.sm_space.next_value();
                let wd = self.sm_width.next_value();
                let pu = self.sm_punch.next_value();
                let amix = self.sm_arp.next_value();
                let delay_mix = self.sm_delay.next_value();
                let delay_fb = self.sm_delay_fb.next_value();
                let rev_mix = self.sm_reverb.next_value();
                let w_plate = self.sm_w_plate.next_value();
                let w_hall = self.sm_w_hall.next_value();
                let w_room = self.sm_w_room.next_value();
                let gate_on = self.sm_gate.next_value();
                let gate_depth = self.sm_gate_depth.next_value();
                let gate_mix = self.sm_gate_mix.next_value();
                let _ = self.sm_filter.next_value();
                let _ = self.sm_tone.next_value();
                let _ = self.sm_chorus.next_value();
                let _ = self.sm_delay_beats.next_value();
                let direct_l = left[at + k];
                let direct_r = right[at + k];
                let mut l = direct_l * (1.0 - amix) + arp_l[k] * amix;
                let mut r = direct_r * (1.0 - amix) + arp_r[k] * amix;

                // Punch: attack boost from fast/slow envelope difference, body lightly tightened.
                let al = l.abs();
                let ar = r.abs();
                self.punch_fast_l += self.punch_fast_coeff * (al - self.punch_fast_l);
                self.punch_slow_l += self.punch_slow_coeff * (al - self.punch_slow_l);
                self.punch_fast_r += self.punch_fast_coeff * (ar - self.punch_fast_r);
                self.punch_slow_r += self.punch_slow_coeff * (ar - self.punch_slow_r);
                let rl = ((self.punch_fast_l - self.punch_slow_l) / (self.punch_slow_l + 0.01)).clamp(-0.8, 1.2);
                let rr = ((self.punch_fast_r - self.punch_slow_r) / (self.punch_slow_r + 0.01)).clamp(-0.8, 1.2);
                let gl = (1.0 + pu * 2.2 * rl).clamp(0.20, 3.6);
                let gr = (1.0 + pu * 2.2 * rr).clamp(0.20, 3.6);
                self.punch_gain_l += self.punch_gain_coeff * (gl - self.punch_gain_l);
                self.punch_gain_r += self.punch_gain_coeff * (gr - self.punch_gain_r);
                l *= self.punch_gain_l;
                r *= self.punch_gain_r;

                // Tone tilt (low shelf + high shelf at 900 Hz).
                l = self.tilt_hi_l.process(self.tilt_lo_l.process(l));
                r = self.tilt_hi_r.process(self.tilt_lo_r.process(r));
                // Chorus.
                let (cl, cr) = self.chorus.process_stereo(l, r);
                l = cl;
                r = cr;
                // Tempo-synced stereo delay with cross feedback.
                let dl = self.delay_l.read_cubic(delay_samples);
                let dr = self.delay_r.read_cubic(delay_samples);
                self.delay_l.write(flush(l + delay_fb * dr));
                self.delay_r.write(flush(r + delay_fb * dl));
                let dwet = 0.90 * sp * delay_mix;
                l += dwet * dl;
                r += dwet * dr;
                // Plate / Hall / Room blend.
                let (pl, pr) = self.plate.process_stereo(l, r);
                let (hl, hr) = self.hall.process_stereo(l, r);
                let (rol, ror) = self.room.process_stereo(l, r);
                let wl = pl * w_plate + hl * w_hall + rol * w_room;
                let wr = pr * w_plate + hr * w_hall + ror * w_room;
                let rwet = 1.35 * sp * rev_mix;
                l += rwet * wl;
                r += rwet * wr;
                // Trance gate (tempo-synced, post-FX).
                let phase = if gate_beats > 0.0 { (beat_k / gate_beats).rem_euclid(1.0) } else { 0.0 };
                let pulse = if phase < 0.5 { 1.0 } else { 0.0 };
                let eff_mix = gate_mix * gate_on;
                let eff_depth = gate_depth * gate_on;
                let target = (1.0 - eff_mix) + eff_mix * (1.0 - eff_depth * (1.0 - pulse));
                self.gate_gain += self.gate_coeff * (target - self.gate_gain);
                l *= self.gate_gain;
                r *= self.gate_gain;
                // Width: mid/side side gain.
                let mid = 0.5 * (l + r);
                let side = 0.5 * (l - r) * (2.0 * wd);
                l = mid + side;
                r = mid - side;
                // Safe output.
                let (out_l, out_r) = self.finish.process(l * OUT_GAIN, r * OUT_GAIN);
                left[at + k] = out_l;
                right[at + k] = out_r;
                let p = out_l.abs().max(out_r.abs());
                if p > block_peak {
                    block_peak = p;
                }
                beat_k += bps;
            }
            self.beat = beat_k;
            self.pos = self.pos.saturating_add(run as u64);
            at += run;
        }
        self.tail_peak = block_peak;
    }

    fn ringing(&self) -> bool {
        self.tail_peak > 2e-5
    }

    fn telemetry(&self, telemetry: &dyn TelemetrySink) {
        let mut keys = [0.0; 128];
        self.player.strengths(&mut keys);
        self.arp_player.strengths(&mut keys);
        telemetry.curve(0, &keys);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Plugin metadata.

pub struct Plugin;

impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-club-synth";
    const VST3_ID: [u8; 16] =
        [0x13, 0x7a, 0x89, 0xf5, 0x5e, 0x99, 0x00, 0xc3, 0x13, 0x72, 0x89, 0x0d, 0xf3, 0x6a, 0xaf, 0x11];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::Instrument,
        aq_suite::nih_plug::prelude::ClapFeature::Synthesizer,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Instrument,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Synth,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}

impl AqInstrumentPlugin for Plugin {
    type Dsp = ClubDsp;
}

// ---------------------------------------------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;
    use aq_dsp::testutil::spectral_centroid;
    use aq_suite::audit::{high_band_db, null_db, peak_frequency, rms, Stereo};
    use aq_suite::bench::{chord, render_instrument, TimedMidi};
    use aq_suite::core::MidiMsg;
    use aq_suite::gate1::{InstProfile, audit_instrument};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;

    const PROFILE: InstProfile =
        InstProfile { pitched: true, max_peak: 1.0, tail_s: 8.0, presets: (60, 80), min_rms: 0.002, latency_48k: 0 };

    const GENRES: [(&str, &str); 7] = [
        ("Trap", "Trap "),
        ("Hip-Hop", "Hip-Hop "),
        ("Pop", "Pop "),
        ("R&B", "R&B "),
        ("House", "House "),
        ("Lo-Fi", "Lo-Fi "),
        ("Cinematic", "Cinematic "),
    ];

    fn steps(changes: &[(&str, &str)]) -> Vec<i32> {
        let mut v: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        for (id, text) in changes {
            let k = PARAMS.iter().position(|p| p.id == *id).unwrap_or_else(|| panic!("no AQ Club Synth param {id}"));
            v[k] = PARAMS[k].parse(text).unwrap_or_else(|| panic!("bad AQ Club Synth value {id}={text}"));
        }
        v
    }

    fn with(base: &[i32], changes: &[(&str, &str)]) -> Vec<i32> {
        let mut v = base.to_vec();
        for (id, text) in changes {
            let k = PARAMS.iter().position(|p| p.id == *id).unwrap_or_else(|| panic!("no AQ Club Synth param {id}"));
            v[k] = PARAMS[k].parse(text).unwrap_or_else(|| panic!("bad AQ Club Synth value {id}={text}"));
        }
        v
    }

    fn play(steps: &[i32], keys: &[u8], velocity: f32, frames: usize, off: usize) -> Stereo {
        render_instrument::<ClubDsp>(RATE, &PARAMS, steps, frames, 128, &chord(keys, velocity, 0, off))
    }

    fn window_rms(v: &[f32], a: f32, b: f32) -> f64 {
        let (i, j) = ((a * RATE) as usize, (b * RATE) as usize);
        rms(&v[i.min(v.len())..j.min(v.len())])
    }

    /// Render held keys with an explicit Song (tempo and beat origin), chunks of 64 frames.
    fn render_held_with_song(steps: &[i32], song: &Song, keys: &[u8], frames: usize) -> Stereo {
        let mut dsp = ClubDsp::new(RATE);
        dsp.set(steps, song);
        dsp.reset();
        {
            let (pl, patch) = dsp.player();
            for &k in keys {
                pl.note_on(k, 0, None, 0.85, patch);
            }
        }
        let mut out = Stereo::silence(frames);
        for at in (0..frames).step_by(64) {
            let to = (at + 64).min(frames);
            dsp.render(&mut out.l[at..to], &mut out.r[at..to]);
        }
        out
    }

    // ---------------------------------------------------------------------------------------------------------
    // Spec and preset-bank invariants.

    #[test]
    fn spec_presets_and_genre_banks_are_valid() {
        AQ.validate().expect("AQ Club Synth spec");
        assert_eq!(PARAMS.len(), 41, "parameter count");
        assert_eq!(MACROS.len(), 6, "six macros");
        for m in ["filter", "space", "width", "punch"] {
            assert!(MACROS.contains(&m), "mandatory macro {m}");
        }
        assert_eq!(PRESETS.len(), 64, "64 factory presets");
        assert_eq!(Plugin::CLAP_ID, "com.aquila.studio.aq-club-synth");
        assert_eq!(
            Plugin::VST3_ID,
            [0x13, 0x7a, 0x89, 0xf5, 0x5e, 0x99, 0x00, 0xc3, 0x13, 0x72, 0x89, 0x0d, 0xf3, 0x6a, 0xaf, 0x11]
        );
        let resolved = resolve_params(&PARAMS, PRESETS);
        assert_eq!(resolved.len(), PRESETS.len());
        assert_eq!(aq_suite::presets::resolve(&SPEC, PRESETS).len(), PRESETS.len());
        let starts: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        let mut names = std::collections::BTreeSet::new();
        for p in &resolved {
            assert_ne!(p.steps, starts, "preset {:?} must differ from the default settings", p.name);
            assert!(names.insert(p.name.clone()), "duplicate preset name {:?}", p.name);
            assert!(p.name.is_ascii(), "preset name must be ASCII: {:?}", p.name);
            assert!(p.name.chars().count() <= 24, "preset name too long: {:?}", p.name);
        }
        for (label, prefix) in GENRES {
            let n = resolved.iter().filter(|p| p.name.starts_with(prefix)).count();
            assert_eq!(n, 8, "genre {label} must have exactly 8 presets, got {n}");
            let rows: Vec<&Vec<i32>> =
                resolved.iter().filter(|p| p.name.starts_with(prefix)).map(|p| &p.steps).collect();
            for i in 0..rows.len() {
                for j in (i + 1)..rows.len() {
                    assert_ne!(rows[i], rows[j], "duplicate parameter sets in genre {label}");
                }
            }
        }
        let classic: Vec<&str> = resolved
            .iter()
            .filter(|p| !GENRES.iter().any(|(_, prefix)| p.name.starts_with(prefix)))
            .map(|p| p.name.as_str())
            .collect();
        assert_eq!(classic.len(), 8, "expected 8 classic presets, got {classic:?}");
        for name in &classic {
            assert!(name.starts_with("Classic "), "classic preset must be prefixed Classic: {name:?}");
        }
        for p in &resolved {
            let known = GENRES.iter().any(|(_, prefix)| p.name.starts_with(prefix)) || p.name.starts_with("Classic ");
            assert!(known, "preset {:?} has no genre prefix", p.name);
        }
        let pages: Vec<_> = TABS.iter().map(|t| t.name).collect();
        assert_eq!(pages, ["Sound", "Mod", "Arp", "Gate", "FX"]);
    }

    // ---------------------------------------------------------------------------------------------------------
    // Gate 1.

    #[test]
    fn gate1_club_synth() {
        let report = audit_instrument::<ClubDsp>("AQ Club Synth", &PARAMS, PRESETS, &PROFILE);
        assert_eq!(report.preset_count, 64);
        assert_eq!(report.latency_48k, 0);
        assert!(report.note_rms > 0.003, "middle C RMS {:.5}", report.note_rms);
        assert!(report.bend > 1.07, "bend ratio {:.3}", report.bend);
        assert!(report.sustain_gain > 1.15, "sustain gain {:.2}", report.sustain_gain);
    }

    // ---------------------------------------------------------------------------------------------------------
    // Arpeggiator: periodic onsets at the chosen tempo division and tempo read from `Song`.

    fn arp_base(rate_txt: &str) -> Vec<i32> {
        steps(&[
            ("arp", "On"),
            ("arp_rate", rate_txt),
            ("arp_pattern", "Up"),
            ("arp_gate", "40"),
            ("arp_oct", "1"),
            ("saw", "75"),
            ("brass", "20"),
            ("lead", "30"),
            ("pluck", "70"),
            ("sub", "35"),
            ("cutoff", "5.00 kHz"),
            ("reso", "20"),
            ("fenv", "55"),
            ("attack", "2 ms"),
            ("decay", "220 ms"),
            ("sustain", "20"),
            ("release", "120 ms"),
            ("filter", "62"),
            ("space", "0"),
            ("reverb", "0"),
            ("delay", "0"),
            ("chorus", "0"),
            ("gate", "Off"),
            ("punch", "0"),
            ("width", "60"),
        ])
    }

    /// Onset period in 5 ms envelope windows. A short-time RMS envelope rises sharply at every arp step and decays
    /// below the low threshold between steps; a Schmitt trigger (cross above 45 % of the peak, re-arm below 18 %)
    /// counts one onset per step without being fooled by the small RMS ripple of a decaying note.
    fn onset_period_windows(out: &Stereo) -> (f64, usize) {
        let win = 240usize; // 5 ms
        let raw: Vec<f64> = (0..out.l.len() / win).map(|w| rms(&out.l[w * win..(w + 1) * win])).collect();
        let env: Vec<f64> = (0..raw.len())
            .map(|i| {
                let a = raw[i.saturating_sub(1)];
                let b = raw[(i + 1).min(raw.len() - 1)];
                (a + 2.0 * raw[i] + b) * 0.25
            })
            .collect();
        let mx = env.iter().cloned().fold(0.0f64, f64::max);
        let high = 0.45 * mx;
        let low = 0.18 * mx;
        let mut onsets = Vec::new();
        let mut armed = true;
        for (i, &e) in env.iter().enumerate() {
            if armed && e > high {
                onsets.push(i);
                armed = false;
            } else if !armed && e < low {
                armed = true;
            }
        }
        assert!(onsets.len() >= 2, "no periodic onsets found (peak env {mx:.5})");
        let intervals: Vec<f64> = onsets.windows(2).map(|w| (w[1] - w[0]) as f64).collect();
        let mean = intervals.iter().sum::<f64>() / intervals.len() as f64;
        (mean, onsets.len())
    }

    #[test]
    fn arp_onsets_are_periodic_at_the_chosen_division_and_follow_song_tempo() {
        // 120 BPM: 1/16 = 0.125 s = 25 windows of 5 ms; 1/8 = 0.25 s = 50 windows.
        let s16 = arp_base("1/16");
        let s8 = arp_base("1/8");
        let song = Song { tempo: 120.0, beats: None };
        let out16 = render_held_with_song(&s16, &song, &[60, 64, 67], 48_000);
        let out8 = render_held_with_song(&s8, &song, &[60, 64, 67], 48_000);
        let (p16, n16) = onset_period_windows(&out16);
        let (p8, n8) = onset_period_windows(&out8);
        assert!((22.0..=28.0).contains(&p16), "1/16 onset period {p16:.1} windows (expected 25), {n16} onsets");
        assert!((45.0..=55.0).contains(&p8), "1/8 onset period {p8:.1} windows (expected 50), {n8} onsets");
        assert!(n16 >= 6, "expected at least 6 onsets in 1 s of 1/16, got {n16}");
        assert!(n8 >= 3, "expected at least 3 onsets in 1 s of 1/8, got {n8}");
        assert!(p8 / p16 > 1.7 && p8 / p16 < 2.3, "1/8 vs 1/16 period ratio {:.2}", p8 / p16);
        // The tempo comes from `Song`: 90 BPM stretches a 1/16 step to 0.1667 s = 33.3 windows.
        let slow = Song { tempo: 90.0, beats: Some(0.0) };
        let out_slow = render_held_with_song(&s16, &slow, &[60, 64, 67], 48_000);
        let (p_slow, n_slow) = onset_period_windows(&out_slow);
        assert!(
            (30.0..=37.0).contains(&p_slow),
            "90 BPM 1/16 period {p_slow:.1} windows (expected 33.3), {n_slow} onsets"
        );
        assert!(p_slow > p16 * 1.25, "lower tempo must lengthen the arp period: {p_slow:.1} vs {p16:.1}");
        eprintln!(
            "[AQ Club Synth] arp onset period (5 ms windows): 1/16 {p16:.1} ({n16} onsets), 1/8 {p8:.1} ({n8}), 90 BPM 1/16 {p_slow:.1} ({n_slow})"
        );
        // Arp on vs off is a real change, and the arp is not silent.
        let off = render_held_with_song(&with(&s16, &[("arp", "Off")]), &song, &[60, 64, 67], 48_000);
        let d = null_db(&out16.l, &off.l).max(null_db(&out16.r, &off.r));
        assert!(d > -20.0, "arp on vs off differ by only {d:.1} dB");
        assert!(out16.rms() > 0.01, "arp output too quiet: {:.4}", out16.rms());
    }

    // ---------------------------------------------------------------------------------------------------------
    // Trance gate: periodic amplitude modulation.

    #[test]
    fn trance_gate_modulates_the_amplitude_periodically() {
        let base = steps(&[
            ("saw", "70"),
            ("brass", "30"),
            ("sub", "40"),
            ("pluck", "20"),
            ("cutoff", "5.00 kHz"),
            ("attack", "3 ms"),
            ("decay", "200 ms"),
            ("sustain", "80"),
            ("release", "200 ms"),
            ("filter", "65"),
            ("space", "0"),
            ("reverb", "0"),
            ("delay", "0"),
            ("chorus", "0"),
            ("punch", "0"),
            ("width", "60"),
            ("gate", "On"),
            ("gate_rate", "1/16"),
            ("gate_depth", "90"),
            ("gate_mix", "100"),
        ]);
        let song = Song::default();
        let gated = render_held_with_song(&base, &song, &[48, 60, 67], 24_000);
        let off = render_held_with_song(&with(&base, &[("gate", "Off")]), &song, &[48, 60, 67], 24_000);
        // 1/16 at 120 BPM = 6000 samples per step. Compare the open first half with the closed second half.
        let mut open_sum = 0.0f64;
        let mut closed_sum = 0.0f64;
        let mut ref_open = 0.0f64;
        let mut ref_closed = 0.0f64;
        for step in 0..4usize {
            let base_i = step * 6000;
            let a = base_i + 600; // after the 2 ms gate ramp
            let b = base_i + 2400;
            let c = base_i + 3600;
            let d = base_i + 5400;
            open_sum += rms(&gated.l[a..b]);
            closed_sum += rms(&gated.l[c..d]);
            ref_open += rms(&off.l[a..b]);
            ref_closed += rms(&off.l[c..d]);
        }
        let ratio = open_sum / closed_sum.max(1e-9);
        assert!(ratio > 3.0, "gate must open/close the amplitude: open/closed RMS ratio {ratio:.2}");
        assert!(open_sum > ref_open * 0.6, "gate open phase lost too much level: {open_sum:.4} vs {ref_open:.4}");
        assert!(closed_sum < ref_closed * 0.35, "gate closed phase is not quiet: {closed_sum:.4} vs {ref_closed:.4}");
        eprintln!(
            "[AQ Club Synth] gate 1/16 depth 90: open/closed RMS ratio {ratio:.2}; open {open_sum:.4} (ungated {ref_open:.4}), closed {closed_sum:.4} (ungated {ref_closed:.4})"
        );
        let d = null_db(&gated.l, &off.l).max(null_db(&gated.r, &off.r));
        assert!(d > -20.0, "gate on vs off differ by only {d:.1} dB");
        // 1/8: the second quarter of each 12000-sample step is still open; only the second half is closed.
        let slow_gate = render_held_with_song(&with(&base, &[("gate_rate", "1/8")]), &song, &[48, 60, 67], 24_000);
        let open_quarter = rms(&slow_gate.l[3000..4500]);
        let closed_half = rms(&slow_gate.l[9000..10500]);
        assert!(open_quarter > closed_half * 3.0, "1/8 gate: quarter {open_quarter:.4} vs closed {closed_half:.4}");
        // Depth and mix are real: depth 0 or mix 0 must match the ungated sound closely (apart from the smoothing).
        let flat = render_held_with_song(&with(&base, &[("gate_depth", "0")]), &song, &[48, 60, 67], 24_000);
        let d_flat = null_db(&flat.l, &off.l).max(null_db(&flat.r, &off.r));
        assert!(d_flat < -35.0, "gate depth 0 should be ~ungated, got {d_flat:.1} dB");
    }

    // ---------------------------------------------------------------------------------------------------------
    // Macros: Filter, Space, Width, Punch (+ Tone and Release).

    fn macro_base() -> Vec<i32> {
        steps(&[
            ("saw", "80"),
            ("brass", "30"),
            ("lead", "0"),
            ("pluck", "40"),
            ("sub", "30"),
            ("cutoff", "5.00 kHz"),
            ("reso", "25"),
            ("fenv", "50"),
            ("detune", "25"),
            ("attack", "4 ms"),
            ("decay", "300 ms"),
            ("sustain", "70"),
            ("release", "200 ms"),
            ("lfo_depth", "12"),
            ("tone", "0"),
            ("filter", "50"),
            ("space", "40"),
            ("width", "60"),
            ("punch", "0"),
            ("chorus", "10"),
            ("delay", "20"),
            ("delay_time", "1/8"),
            ("delay_fb", "35"),
            ("reverb", "55"),
            ("rev_mode", "Plate"),
        ])
    }

    #[test]
    fn macros_filter_space_width_punch_are_measurable() {
        let base = macro_base();
        // Filter: cutoff/tilt opens the voice and the highs.
        let dark = play(&with(&base, &[("filter", "0")]), &[60, 64, 67], 0.8, 24_000, 20_000);
        let bright = play(&with(&base, &[("filter", "100")]), &[60, 64, 67], 0.8, 24_000, 20_000);
        let a = (0.05 * RATE) as usize;
        let b = (0.35 * RATE) as usize;
        let hd = high_band_db(&dark.l[a..b], RATE, 3_000.0);
        let hb = high_band_db(&bright.l[a..b], RATE, 3_000.0);
        assert!(hb > hd + 4.0, "Filter macro must brighten the sound: high band {hd:.1} -> {hb:.1} dB");
        let cd = spectral_centroid(&dark.l[a..b], RATE);
        let cb = spectral_centroid(&bright.l[a..b], RATE);
        assert!(cb > cd * 1.3, "Filter macro centroid {cd:.0} -> {cb:.0} Hz");
        let df = null_db(&dark.l, &bright.l).max(null_db(&dark.r, &bright.r));
        assert!(df > -20.0, "Filter macro null difference {df:.1} dB");
        eprintln!(
            "[AQ Club Synth] Filter macro: high band >3 kHz {hd:.1} -> {hb:.1} dB, centroid {cd:.0} -> {cb:.0} Hz, null {df:.1} dB"
        );

        // Space: reverb/delay send; the tail after note-off is much longer and louder.
        let space_base = with(&base, &[("space", "40"), ("reverb", "70"), ("delay", "40"), ("delay_fb", "40")]);
        let frames = 43_200usize; // 0.9 s, note off at 0.22 s
        let dry = play(&with(&space_base, &[("space", "0")]), &[60, 64, 67], 0.8, frames, 10_560);
        let wet = play(&with(&space_base, &[("space", "100")]), &[60, 64, 67], 0.8, frames, 10_560);
        let tn = (0.38 * RATE) as usize;
        let tf = (0.80 * RATE) as usize;
        let dry_tail = rms(&dry.l[tn..tf]);
        let wet_tail = rms(&wet.l[tn..tf]);
        assert!(wet_tail > dry_tail * 8.0, "Space macro must add a tail: dry {dry_tail:.5} vs wet {wet_tail:.5}");
        assert!(wet_tail > 0.002, "Space tail too quiet: {wet_tail:.5}");
        let dry_end = dry.l.iter().rposition(|v| v.abs() > 0.001).unwrap_or(0);
        let wet_end = wet.l.iter().rposition(|v| v.abs() > 0.001).unwrap_or(0);
        assert!(wet_end > dry_end + 4_800, "Space must lengthen the decay: dry ends {dry_end}, wet ends {wet_end}");
        eprintln!(
            "[AQ Club Synth] Space macro: tail RMS {dry_tail:.5} -> {wet_tail:.5}, last >0.001 at sample {dry_end} -> {wet_end}"
        );
        let ds = null_db(&wet.l, &dry.l).max(null_db(&wet.r, &dry.r));
        assert!(ds > -20.0, "Space macro null difference {ds:.1} dB");

        // Width: 0 collapses to mono, 100 widens the side signal.
        let wbase = with(
            &base,
            &[
                ("space", "0"),
                ("reverb", "0"),
                ("delay", "0"),
                ("chorus", "20"),
                ("saw", "85"),
                ("brass", "25"),
                ("pluck", "35"),
            ],
        );
        let mono = play(&with(&wbase, &[("width", "0")]), &[60, 64, 67], 0.8, 24_000, 20_000);
        let wide = play(&with(&wbase, &[("width", "100")]), &[60, 64, 67], 0.8, 24_000, 20_000);
        let side = |o: &Stereo| rms(&o.l.iter().zip(&o.r).map(|(a, b)| a - b).collect::<Vec<f32>>());
        let mid = |o: &Stereo| rms(&o.l.iter().zip(&o.r).map(|(a, b)| a + b).collect::<Vec<f32>>());
        assert!(side(&mono) < 1e-4, "Width 0 must be mono, side RMS {:.6}", side(&mono));
        assert!(side(&wide) > mid(&wide) * 0.12, "Width 100 too narrow: side {:.4} mid {:.4}", side(&wide), mid(&wide));
        assert!(side(&wide) > side(&mono) * 10.0 + 1e-3, "Width must raise the side signal");
        eprintln!(
            "[AQ Club Synth] Width macro: side/mid {:.3} at width 0 (side {:.6}) -> {:.3} at width 100 (side {:.4})",
            side(&mono) / mid(&mono).max(1e-9),
            side(&mono),
            side(&wide) / mid(&wide).max(1e-9),
            side(&wide)
        );
        let dw = null_db(&wide.l, &mono.l).max(null_db(&wide.r, &mono.r));
        assert!(dw > -15.0, "Width macro null difference {dw:.1} dB");

        // Punch: transient shaper emphasises the attack relative to the body.
        let pbase = with(
            &base,
            &[
                ("space", "0"),
                ("reverb", "0"),
                ("delay", "0"),
                ("chorus", "0"),
                ("saw", "75"),
                ("pluck", "45"),
                ("sub", "35"),
                ("attack", "2 ms"),
                ("decay", "250 ms"),
                ("sustain", "65"),
                ("tone", "0"),
                ("filter", "55"),
            ],
        );
        let soft = play(&with(&pbase, &[("punch", "0")]), &[60, 64, 67], 0.8, 18_000, 16_000);
        let hard = play(&with(&pbase, &[("punch", "100")]), &[60, 64, 67], 0.8, 18_000, 16_000);
        let early = |o: &Stereo| rms(&o.l[120..960]);
        let body = |o: &Stereo| rms(&o.l[6_000..12_000]);
        let r0 = early(&soft) / body(&soft).max(1e-9);
        let r1 = early(&hard) / body(&hard).max(1e-9);
        assert!(r1 > r0 * 1.25, "Punch macro must boost the attack: early/body {r0:.2} -> {r1:.2}");
        assert!(early(&hard) > early(&soft) * 1.2, "Punch macro early RMS {:.4} -> {:.4}", early(&soft), early(&hard));
        eprintln!(
            "[AQ Club Synth] Punch macro: early/body {r0:.2} -> {r1:.2}, early RMS {:.4} -> {:.4}",
            early(&soft),
            early(&hard)
        );
        let dp = null_db(&hard.l, &soft.l).max(null_db(&hard.r, &soft.r));
        assert!(dp > -15.0, "Punch macro null difference {dp:.1} dB");

        // Tone: tilt. Warm (-100) vs bright (+100).
        let warm = play(
            &with(&base, &[("space", "0"), ("reverb", "0"), ("delay", "0"), ("tone", "-100")]),
            &[60, 64, 67],
            0.8,
            24_000,
            20_000,
        );
        let brt = play(
            &with(&base, &[("space", "0"), ("reverb", "0"), ("delay", "0"), ("tone", "100")]),
            &[60, 64, 67],
            0.8,
            24_000,
            20_000,
        );
        let hw = high_band_db(&warm.l[a..b], RATE, 1500.0);
        let hbt = high_band_db(&brt.l[a..b], RATE, 1500.0);
        assert!(hbt > hw + 3.0, "Tone macro tilt: high band {hw:.1} -> {hbt:.1} dB");
        eprintln!("[AQ Club Synth] Tone macro: high band {hw:.1} -> {hbt:.1} dB");

        // Release: a longer release leaves a longer tail after note-off.
        let rbase = with(
            &base,
            &[
                ("space", "0"),
                ("reverb", "0"),
                ("delay", "0"),
                ("chorus", "0"),
                ("saw", "75"),
                ("sub", "35"),
                ("attack", "3 ms"),
                ("decay", "200 ms"),
                ("sustain", "80"),
            ],
        );
        let short = play(&with(&rbase, &[("release", "40 ms")]), &[60], 0.8, 28_800, 6_000);
        let long = play(&with(&rbase, &[("release", "1200 ms")]), &[60], 0.8, 28_800, 6_000);
        let ta = (0.30 * RATE) as usize;
        let tb = (0.55 * RATE) as usize;
        let rs = rms(&short.l[ta..tb]);
        let rl = rms(&long.l[ta..tb]);
        assert!(rl > rs * 10.0 + 0.001, "Release macro must extend the tail: short {rs:.5} vs long {rl:.5}");
        eprintln!("[AQ Club Synth] Release macro: tail RMS {rs:.5} -> {rl:.5}");
    }

    // ---------------------------------------------------------------------------------------------------------
    // Layers.

    #[test]
    fn five_layers_have_distinct_timbres_and_mix_levels() {
        let base = steps(&[
            ("saw", "0"),
            ("brass", "0"),
            ("lead", "0"),
            ("pluck", "0"),
            ("sub", "0"),
            ("cutoff", "5.00 kHz"),
            ("reso", "20"),
            ("fenv", "40"),
            ("detune", "25"),
            ("attack", "3 ms"),
            ("decay", "400 ms"),
            ("sustain", "70"),
            ("release", "200 ms"),
            ("filter", "60"),
            ("tone", "0"),
            ("space", "0"),
            ("reverb", "0"),
            ("delay", "0"),
            ("chorus", "0"),
            ("punch", "0"),
            ("width", "60"),
            ("octave", "0"),
        ]);
        let silent = play(&base, &[60], 0.8, 12_000, 8_000);
        assert!(silent.rms() < 1e-6, "all layer levels 0 must be silent, got {:.6}", silent.rms());
        let mut outs = Vec::new();
        for layer in ["saw", "brass", "lead", "pluck", "sub"] {
            let s = with(&base, &[(layer, "85")]);
            let out = play(&s, &[60], 0.8, 24_240, 16_000);
            let level = window_rms(&out.l, 0.02, 0.34);
            assert!(level > 2e-3, "layer {layer} alone is too quiet ({level:.5})");
            outs.push((layer, out));
        }
        for i in 0..outs.len() {
            for j in (i + 1)..outs.len() {
                let d = null_db(&outs[i].1.l, &outs[j].1.l).max(null_db(&outs[i].1.r, &outs[j].1.r));
                assert!(d > -20.0, "layers {} and {} have too similar timbres ({d:.1} dB)", outs[i].0, outs[j].0);
            }
        }
        // Mixing layers is additive: the five-layer blend differs from every solo and is louder than each solo.
        let blend = with(&base, &[("saw", "60"), ("brass", "50"), ("lead", "40"), ("pluck", "50"), ("sub", "45")]);
        let all = play(&blend, &[60], 0.8, 24_240, 16_000);
        let all_level = window_rms(&all.l, 0.02, 0.34);
        for (name, out) in &outs {
            let d = null_db(&all.l, &out.l).max(null_db(&all.r, &out.r));
            assert!(d > -20.0, "five-layer blend vs {name} solo differ by only {d:.1} dB");
        }
        assert!(all_level > 3e-3, "five-layer blend is too quiet ({all_level:.5})");
        let mut min_l = f64::MAX;
        let mut pair = String::new();
        for i in 0..outs.len() {
            for j in (i + 1)..outs.len() {
                let d = null_db(&outs[i].1.l, &outs[j].1.l).max(null_db(&outs[i].1.r, &outs[j].1.r));
                if d < min_l {
                    min_l = d;
                    pair = format!("{} / {}", outs[i].0, outs[j].0);
                }
            }
        }
        eprintln!(
            "[AQ Club Synth] layers: levels {:?}; closest solo pair {pair} at {min_l:.1} dB; blend RMS {all_level:.4}",
            outs.iter().map(|(n, o)| (*n, window_rms(&o.l, 0.02, 0.34))).collect::<Vec<_>>()
        );
    }

    // ---------------------------------------------------------------------------------------------------------
    // Every control is wired to the sound.

    #[test]
    fn every_parameter_changes_the_sound() {
        let base_a = steps(&[
            ("saw", "60"),
            ("brass", "30"),
            ("lead", "30"),
            ("pluck", "35"),
            ("sub", "35"),
            ("detune", "30"),
            ("cutoff", "5.00 kHz"),
            ("reso", "30"),
            ("fenv", "50"),
            ("attack", "8 ms"),
            ("decay", "400 ms"),
            ("sustain", "65"),
            ("octave", "0"),
            ("lfo_rate", "5.0"),
            ("lfo_depth", "40"),
            ("mod_wheel", "55"),
            ("bend", "2"),
            ("glide", "0"),
            ("filter", "50"),
            ("space", "40"),
            ("width", "60"),
            ("punch", "30"),
            ("tone", "0"),
            ("release", "300 ms"),
            ("chorus", "25"),
            ("delay", "25"),
            ("delay_time", "1/8"),
            ("delay_fb", "35"),
            ("reverb", "45"),
            ("rev_mode", "Plate"),
            ("gate", "On"),
            ("gate_rate", "1/16"),
            ("gate_depth", "70"),
            ("gate_mix", "80"),
        ]);
        let events = vec![
            TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.8 } },
            TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 64, velocity: 0.8 } },
            TimedMidi { frame: 4_000, msg: MidiMsg::NoteOn { key: 67, velocity: 0.8 } },
            TimedMidi { frame: 6_500, msg: MidiMsg::PitchBend { value: 0.85 } },
            TimedMidi { frame: 7_000, msg: MidiMsg::Control { cc: 1, value: 1.0 } },
            TimedMidi { frame: 14_000, msg: MidiMsg::NoteOff { key: 60 } },
            TimedMidi { frame: 14_000, msg: MidiMsg::NoteOff { key: 64 } },
            TimedMidi { frame: 14_000, msg: MidiMsg::NoteOff { key: 67 } },
        ];
        let frames = 30_000usize;
        let audio_a = |s: &[i32]| -> Stereo { render_instrument::<ClubDsp>(RATE, &PARAMS, s, frames, 128, &events) };
        let reference_a = audio_a(&base_a);
        assert!(reference_a.rms() > 0.005, "wiring base is silent");
        let arp_keys = ["arp", "arp_rate", "arp_pattern", "arp_gate", "arp_oct"];
        for (k, p) in PARAMS.iter().enumerate() {
            if p.id == "bypass" || arp_keys.contains(&p.id) {
                continue;
            }
            let (lo, hi) = bounds(p);
            let cur = base_a[k];
            let choice = match p.scale {
                Scale::Names(names) => {
                    let n = names.len() as i32;
                    let mut c = if cur == 0 { 1 } else { 0 };
                    if c == cur {
                        c = (cur + 1) % n;
                    }
                    c
                }
                _ => {
                    if cur == 0 {
                        hi
                    } else {
                        0
                    }
                }
            };
            assert_ne!(choice, cur, "test setup: {} choice equals current", p.id);
            assert!(choice >= lo && choice <= hi, "test setup: {} choice out of range", p.id);
            let mut s = base_a.clone();
            s[k] = choice;
            let out = audio_a(&s);
            assert!(out.iter().all(|v| v.is_finite()), "parameter {} produced non-finite output", p.id);
            let d = null_db(&reference_a.l, &out.l).max(null_db(&reference_a.r, &out.r));
            assert!(d > -45.0, "parameter {} changed the sound by only {d:.1} dB", p.id);
        }
        // Arp controls on an arp-enabled base.
        let base_b = steps(&[
            ("saw", "60"),
            ("brass", "30"),
            ("lead", "30"),
            ("pluck", "45"),
            ("sub", "35"),
            ("cutoff", "5.00 kHz"),
            ("attack", "3 ms"),
            ("decay", "300 ms"),
            ("sustain", "50"),
            ("release", "300 ms"),
            ("filter", "60"),
            ("space", "0"),
            ("reverb", "0"),
            ("delay", "0"),
            ("chorus", "0"),
            ("gate", "Off"),
            ("punch", "0"),
            ("arp", "On"),
            ("arp_rate", "1/8"),
            ("arp_pattern", "Up"),
            ("arp_gate", "50"),
            ("arp_oct", "2"),
        ]);
        let held = chord(&[60, 64, 67], 0.85, 0, 40_000);
        let audio_b = |s: &[i32]| -> Stereo { render_instrument::<ClubDsp>(RATE, &PARAMS, s, 24_000, 128, &held) };
        let reference_b = audio_b(&base_b);
        assert!(reference_b.rms() > 0.005, "arp wiring base is silent");
        for id in arp_keys {
            let k = PARAMS.iter().position(|p| p.id == id).expect("arp param");
            let p = &PARAMS[k];
            let (lo, hi) = bounds(p);
            let cur = base_b[k];
            let choice = match p.scale {
                Scale::Names(names) => {
                    let n = names.len() as i32;
                    let mut c = if cur == 0 { 1 } else { 0 };
                    if c == cur {
                        c = (cur + 1) % n;
                    }
                    c
                }
                _ => {
                    if cur == 0 {
                        hi
                    } else {
                        0
                    }
                }
            };
            assert_ne!(choice, cur);
            assert!(choice >= lo && choice <= hi);
            let mut s = base_b.clone();
            s[k] = choice;
            let out = audio_b(&s);
            let d = null_db(&reference_b.l, &out.l).max(null_db(&reference_b.r, &out.r));
            assert!(d > -30.0, "arp parameter {id} changed the sound by only {d:.1} dB");
        }
    }

    fn bounds(p: &Param) -> (i32, i32) {
        match p.scale {
            Scale::Even { steps, .. } => (0, steps),
            Scale::Ratio { .. } => (0, 600),
            Scale::Names(names) => (0, names.len() as i32 - 1),
        }
    }

    // ---------------------------------------------------------------------------------------------------------
    // Performance controls: velocity, CC1, sustain and pitch bend.

    #[test]
    fn velocity_cc1_sustain_and_bend_are_measurable() {
        let base = steps(&[("space", "20"), ("reverb", "30"), ("delay", "0"), ("arp", "Off"), ("gate", "Off")]);
        // Velocity: hard is clearly louder and brighter.
        let soft = play(&base, &[60], 0.25, 14_000, 8_000);
        let hard = play(&base, &[60], 0.95, 14_000, 8_000);
        assert!(
            rms(&hard.l) > rms(&soft.l) * 2.0,
            "velocity dynamics: hard {:.4} vs soft {:.4}",
            rms(&hard.l),
            rms(&soft.l)
        );
        let cs = spectral_centroid(&soft.l[1_000..7_000], RATE);
        let ch = spectral_centroid(&hard.l[1_000..7_000], RATE);
        assert!(ch > cs * 1.15, "velocity brightness: centroid {cs:.0} -> {ch:.0} Hz");

        // CC1 opens the filter and adds vibrato: brighter and audibly different.
        let w0_ev = vec![
            TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.8 } },
            TimedMidi { frame: 14_000, msg: MidiMsg::NoteOff { key: 60 } },
        ];
        let w1_ev = vec![
            TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.8 } },
            TimedMidi { frame: 300, msg: MidiMsg::Control { cc: 1, value: 1.0 } },
            TimedMidi { frame: 14_000, msg: MidiMsg::NoteOff { key: 60 } },
        ];
        let w0 = render_instrument::<ClubDsp>(RATE, &PARAMS, &base, 18_000, 128, &w0_ev);
        let w1 = render_instrument::<ClubDsp>(RATE, &PARAMS, &base, 18_000, 128, &w1_ev);
        let a = (0.08 * RATE) as usize;
        let b = (0.26 * RATE) as usize;
        let c0 = spectral_centroid(&w0.l[a..b], RATE);
        let c1 = spectral_centroid(&w1.l[a..b], RATE);
        assert!(c1 > c0 * 1.10, "CC1 must brighten the voice: centroid {c0:.0} -> {c1:.0} Hz");
        let dw = null_db(&w0.l, &w1.l).max(null_db(&w0.r, &w1.r));
        assert!(dw > -30.0, "CC1 changed the sound by only {dw:.1} dB");

        // Sustain CC64 holds a released note, then lets it go.
        let sustain_base = with(&base, &[("space", "0"), ("reverb", "0"), ("delay", "0")]);
        let ev_ped = [
            TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.9 } },
            TimedMidi { frame: 100, msg: MidiMsg::Control { cc: 64, value: 1.0 } },
            TimedMidi { frame: 4_800, msg: MidiMsg::NoteOff { key: 60 } },
            TimedMidi { frame: 19_200, msg: MidiMsg::Control { cc: 64, value: 0.0 } },
        ];
        let ped = render_instrument::<ClubDsp>(RATE, &PARAMS, &sustain_base, 48_000, 128, &ev_ped);
        let held = window_rms(&ped.l, 0.18, 0.34);
        assert!(held > 0.003, "pedal-held note should keep sounding: {held:.5}");
        let tail = &ped.l[(0.92 * RATE) as usize..];
        let peak = tail.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak < 0.02, "post-pedal tail should be quiet: {peak:.5}");

        // Pitch bend: the fundamental follows up/down around A4.
        let bend_events = |value: f32| {
            vec![
                TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 69, velocity: 0.8 } },
                TimedMidi { frame: 300, msg: MidiMsg::PitchBend { value } },
                TimedMidi { frame: 10_000, msg: MidiMsg::NoteOff { key: 69 } },
            ]
        };
        let up = render_instrument::<ClubDsp>(RATE, &PARAMS, &base, 14_000, 128, &bend_events(0.95));
        let dn = render_instrument::<ClubDsp>(RATE, &PARAMS, &base, 14_000, 128, &bend_events(0.05));
        let wa = (0.10 * RATE) as usize;
        let wb = (0.24 * RATE) as usize;
        let fu = peak_frequency(&up.l[wa..wb], RATE, 300.0, 1200.0).unwrap_or(0.0);
        let fd = peak_frequency(&dn.l[wa..wb], RATE, 300.0, 1200.0).unwrap_or(0.0);
        assert!(fd > 0.0 && fu / fd > 1.10, "pitch bend: up {fu:.1} Hz / down {fd:.1} Hz");
        eprintln!(
            "[AQ Club Synth] expression: velocity RMS hard/soft {:.2}x, centroid {cs:.0}->{ch:.0} Hz; CC1 centroid {c0:.0}->{c1:.0} Hz, null {dw:.1} dB; sustain held RMS {held:.4}, post-pedal peak {peak:.5}; bend {fu:.1}/{fd:.1} Hz = {:.2}x",
            rms(&hard.l) / rms(&soft.l),
            fu / fd
        );
    }

    // ---------------------------------------------------------------------------------------------------------
    // Genre banks: exactly eight per genre, eight classics, and one distinct representative per genre.

    #[test]
    fn genre_banks_have_eight_presets_and_distinct_representatives() {
        let resolved = resolve_params(&PARAMS, PRESETS);
        let mut counts = Vec::new();
        for (label, prefix) in GENRES {
            let n = resolved.iter().filter(|p| p.name.starts_with(prefix)).count();
            assert_eq!(n, 8, "{label}: expected 8 presets, got {n}");
            counts.push(n);
        }
        let classic = resolved.iter().filter(|p| p.name.starts_with("Classic ")).count();
        assert_eq!(classic, 8, "classic presets");
        assert_eq!(counts.iter().sum::<usize>() + classic, 64);
        // One representative per genre (chosen for a distinct role) + one classic.
        let reps = [
            "Trap Dark 808",
            "Hip-Hop Soul Brass",
            "Pop Bright Stack",
            "R&B Neo Bell",
            "House Piano Stab",
            "Lo-Fi Wobbly Lead",
            "Cinematic Wide Choir",
            "Classic Supersaw Lead",
        ];
        let mut outs: Vec<(&str, Stereo)> = Vec::new();
        for name in reps {
            let p = resolved
                .iter()
                .find(|p| p.name == name)
                .unwrap_or_else(|| panic!("missing representative preset {name}"));
            let out = play(&p.steps, &[60, 64, 67], 0.82, 24_000, 20_000);
            assert!(out.rms() > 0.005, "representative {name} is too quiet: {:.5}", out.rms());
            assert!(out.iter().all(|v| v.is_finite()), "representative {name} non-finite");
            outs.push((name, out));
        }
        let mut min_rep = 0.0f64;
        let mut worst = String::new();
        for i in 0..outs.len() {
            for j in (i + 1)..outs.len() {
                let d = null_db(&outs[i].1.l, &outs[j].1.l).max(null_db(&outs[i].1.r, &outs[j].1.r));
                if d < min_rep {
                    min_rep = d;
                    worst = format!("{} / {}", outs[i].0, outs[j].0);
                }
                assert!(
                    d > -25.0,
                    "genre representatives {} and {} sound too similar ({d:.1} dB)",
                    outs[i].0,
                    outs[j].0
                );
            }
        }
        eprintln!("[AQ Club Synth] genre representatives: 8 renders, closest pair {worst} at {min_rep:.1} dB");
    }

    // ---------------------------------------------------------------------------------------------------------
    // Preset bank audibility floor (relative to the default) and pairwise distinctness on the Gate 1 probe.

    fn probe_audio(steps: &[i32]) -> Stereo {
        let keys: [(u8, f32); 7] = [(48, 0.55), (55, 0.7), (60, 0.9), (64, 0.82), (67, 0.88), (72, 0.76), (76, 0.95)];
        let mut ev = Vec::new();
        for (key, velocity) in keys {
            ev.push(TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key, velocity } });
        }
        ev.push(TimedMidi { frame: 100, msg: MidiMsg::Control { cc: 64, value: 1.0 } });
        ev.push(TimedMidi { frame: 200, msg: MidiMsg::Control { cc: 1, value: 0.45 } });
        for (key, _) in keys {
            ev.push(TimedMidi { frame: 7_680, msg: MidiMsg::NoteOff { key } });
        }
        ev.push(TimedMidi { frame: 8_000, msg: MidiMsg::Control { cc: 64, value: 0.0 } });
        render_instrument::<ClubDsp>(48_000.0, &PARAMS, steps, 15_360, 128, &ev)
    }

    #[test]
    fn preset_bank_meets_the_relative_audibility_floor_and_is_distinct() {
        let resolved = resolve_params(&PARAMS, PRESETS);
        let starts: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        let default_out = probe_audio(&starts);
        let default_rms = default_out.rms();
        assert!(default_rms > 0.02, "default probe too quiet: {default_rms:.4}");
        let mut outs: Vec<(&str, Stereo)> = vec![("default", default_out.clone())];
        let mut min_rms = f64::MAX;
        let mut min_name = "";
        for p in &resolved {
            let out = probe_audio(&p.steps);
            let level = out.rms();
            assert!(out.iter().all(|v| v.is_finite()), "preset {:?} non-finite", p.name);
            assert!(level > 0.005, "preset {:?} is inaudible (rms {level:.4}, need > 0.005)", p.name);
            assert!(
                level > default_rms * 0.15,
                "preset {:?} is too quiet vs default ({level:.4} vs default {default_rms:.4})",
                p.name
            );
            let dd = null_db(&out.l, &default_out.l).max(null_db(&out.r, &default_out.r));
            assert!(dd > -30.0, "preset {:?} sounds like the default ({dd:.1} dB)", p.name);
            if level < min_rms {
                min_rms = level;
                min_name = p.name.as_str();
            }
            outs.push((p.name.as_str(), out));
        }
        let mut min_pair = f64::MAX;
        let mut worst = String::new();
        for i in 0..outs.len() {
            for j in (i + 1)..outs.len() {
                let d = null_db(&outs[i].1.l, &outs[j].1.l).max(null_db(&outs[i].1.r, &outs[j].1.r));
                if d < min_pair {
                    min_pair = d;
                    worst = format!("{} / {}", outs[i].0, outs[j].0);
                }
            }
        }
        eprintln!(
            "[AQ Club Synth] default RMS {default_rms:.4}; quietest preset {min_name:?} RMS {min_rms:.4} ({:.1}% of default); closest pair {worst} at {min_pair:.1} dB",
            100.0 * min_rms / default_rms
        );
        assert!(min_pair > -30.0, "two presets are nearly identical: {worst} ({min_pair:.1} dB)");
        assert!(
            min_rms > default_rms * 0.15,
            "quietest preset {min_name:?} is below 15% of default ({min_rms:.4} vs {default_rms:.4})"
        );
    }

    // ---------------------------------------------------------------------------------------------------------
    // Layout and screenshots.

    #[test]
    fn every_tab_lays_out_cleanly_at_every_scale() {
        use aq_ui::{AqBinding, AqPresetBank, AqTarget};
        use os_ui::Canvas;
        let binding = AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS));
        assert!(binding.editor.apply_preset(0));
        for tab in 0..TABS.len() {
            if tab > 0 {
                assert!(binding.editor.click_target(&AqTarget::Tab(tab)), "tab {tab} is not clickable");
            }
            assert_eq!(binding.editor.tab(), tab);
            for scale in [1.0f32, 1.25, 1.5, 2.0] {
                let (w, h) = binding.editor.spec.size.dims();
                let mut canvas =
                    Canvas::new((w as f32 * scale).round() as u32, (h as f32 * scale).round() as u32, scale)
                        .expect("AQ Club Synth test canvas");
                let model = binding.model();
                let _ = binding.editor.render_view(&mut canvas, &model);
                let issues = binding.editor.render_issues();
                assert!(issues.is_empty(), "tab {} ({}) at {scale}x: {issues:#?}", tab, TABS[tab].name);
            }
        }
    }

    #[test]
    fn screenshots_when_requested() {
        let Ok(dir) = std::env::var("AQ_SHOT_DIR") else {
            return;
        };
        let dir = std::path::Path::new(&dir).join("aq-club-synth");
        let issues = aq_suite::shots::shots_inst::<Plugin>(&dir);
        assert!(issues.is_empty(), "layout issues: {issues:#?}");
    }

    #[test]
    fn the_picture_moves_what_it_shows() { aq_suite::picture::proof::<Plugin>(grips); }

    #[test]
    fn every_tab_is_one_clean_row() { aq_suite::picture::every_tab::<Plugin>(); }
}
