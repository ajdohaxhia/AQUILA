// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! AQ Supersaw: seven saws that are not quite in tune, twice, and a gate that plays in time with the song.
//!
//! The sound of trance and of every drop since. What makes it is not the number of the saws but how they lie: at uneven
//! distances, so that no two of them beat alike, each beginning somewhere else, with the one in the middle a little
//! softer the louder the others are; and a high-pass that goes with the key takes the rumble of their beating away
//! (A. Szabo, "How to Emulate the Super Saw", KTH, 2010; the distances and levels here are our own). The saws are
//! [`aq_suite::kit::saws`], so nothing folds back however high one plays.
//!
//! The picture is a stage: every beam of light is one of the seven, as far from the middle as it is out of tune and as
//! bright as it is at this moment in step with the middle one. Beside it is the filter as it is now, and along the front
//! of the stage the sixteen steps of the gate.

use aq_dsp::filter::{Svf, SvfParams};
use aq_dsp::math::Rng;
use aq_suite::core::ParamView;
use aq_suite::kit::saws::{self, At as Stand, Down, Saws, Steep, LANES};
use aq_suite::kit::scene::{self, clear, rgb};
use aq_suite::kit::{bits, cents, sides, Beat, Behind, Hands, Instrument, Place, Read, Stage, Sway};
use aq_suite::picture::{self, Grip, Pads, Value, Way};
use aq_suite::presets::PresetTable;
use aq_ui::control::{self, decibels, names, percent, time};
use aq_ui::{power, AqAct, AqLayout, AqPaint, AqTab, AqTool, Param, Scale};
use aquila_synths::env::{Envelope, Shape, BEATS};
use aquila_synths::player::hertz;
use aquila_synths::{Mode, Note, Player, Song, Start, Voice};
use os_ui::{Canvas, Rect};

const TURNS: &[&str] = &["8 bars", "4 bars", "2 bars", "1 bar", "1/2", "1/4 dotted", "1/4", "1/4 triplet", "1/8 dotted", "1/8", "1/8 triplet", "1/16", "1/32"];

aq_suite::kit_settings! {
    POWER power("bypass");
    DETUNE percent("detune", "Detune", 0, 100, 42);
    SIDES percent("sides", "Sides", 0, 100, 80);
    CUTOFF control::hertz("cutoff", "Cutoff", 60.0, 20_000.0, 547);
    ENVELOPE percent("envelope", "Envelope", -100, 100, 12);
    PLUCK percent("pluck", "Pluck", 0, 100, 0);
    GATE names("gate", "Gate", &["Off", "1/8", "1/16", "1/32"], 0);
    SPACE percent("space", "Space", 0, 100, 34);
    SHAPE percent("shape", "Square", 0, 100, 0);
    SECOND names("second", "Second", &["-12", "0", "+7", "+12", "+19"], 3);
    SECOND_LEVEL percent("second_level", "Second Level", 0, 100, 45);
    SUB percent("sub", "Sub", 0, 100, 0);
    AIR percent("air", "Air", 0, 100, 0);
    RESONANCE percent("resonance", "Resonance", 0, 100, 8);
    TRACK percent("track", "Key Track", 0, 100, 40);
    OCTAVE names("octave", "Octave", &["-1", "0", "+1"], 1);
    ATTACK time("attack", "Attack", 1.0, 5_000.0, 77);
    DECAY time("decay", "Decay", 20.0, 8_000.0, 381);
    SUSTAIN percent("sustain", "Sustain", 0, 100, 85);
    RELEASE time("release", "Release", 10.0, 8_000.0, 322);
    F_ATTACK time("f_attack", "Filter Attack", 1.0, 5_000.0, 49);
    F_DECAY time("f_decay", "Filter Decay", 20.0, 8_000.0, 341);
    F_SUSTAIN percent("f_sustain", "Filter Sustain", 0, 100, 30);
    TOUCH percent("touch", "Touch", 0, 100, 50);
    MODE names("mode", "Play", &["Poly", "Mono", "Legato"], 0);
    GLIDE time("glide", "Glide", 1.0, 2_000.0, 0).low("Off");
    WHEEL_VIB percent("wheel_vib", "Wheel Vib", 0, 100, 40);
    VIB_RATE Param { id: "vib_rate", name: "Vib Rate", scale: Scale::Even { min: 0.5, max: 9.0, steps: 170, digits: 2, unit: " Hz", low: "" }, start: 96 };
    MOTION percent("motion", "Motion", 0, 100, 0);
    MOTION_TIME names("motion_time", "Motion Time", TURNS, 6);
    WHEEL_TONE percent("wheel_tone", "Wheel Tone", -100, 100, 30);
    BEND Param { id: "bend", name: "Bend", scale: Scale::Even { min: 0.0, max: 12.0, steps: 12, digits: 0, unit: " st", low: "" }, start: 2 };
    GATE_DEPTH percent("gate_depth", "Gate Depth", 0, 100, 100);
    TONE percent("tone", "Tone", -100, 100, 0);
    CHORUS percent("chorus", "Chorus", 0, 100, 0);
    ECHO percent("echo", "Echo", 0, 100, 20);
    ECHO_TIME names("echo_time", "Echo Time", &["1/16", "1/8", "1/8 Dot", "1/4", "1/4 Dot", "1/2"], 2);
    SIZE time("size", "Room Size", 250.0, 4_000.0, 439);
    WIDTH percent("width", "Width", 0, 150, 100);
    LEVEL decibels("level", "Level", -18, 12, 0);
    STEPS bits("steps", "Gate Steps", 16, 56669);
}

const MACROS: &[&str] = &["detune", "sides", "cutoff", "envelope", "pluck", "gate", "space"];
const TABS: &[AqTab] = &[
    AqTab::new("Edit", &["shape", "second", "second_level", "sub", "air", "resonance", "track", "octave"]),
    AqTab::new("Env", &["attack", "decay", "sustain", "release", "f_attack", "f_decay", "f_sustain", "touch"]),
    AqTab::new("Mod", &["mode", "glide", "wheel_vib", "vib_rate", "motion", "motion_time", "wheel_tone", "bend"]),
    AqTab::new("FX", &["gate_depth", "tone", "chorus", "echo", "echo_time", "size", "width", "level"]),
];
const LAYOUT: AqLayout = AqLayout::stage((36, 96), draw, AqTool { params: &["steps"], act });

/// Where the seven lie, in parts of Detune; the first is in the middle.
const SPREAD: [f32; LANES] = [0.0, -1.0, 0.953, -0.571, 0.548, -0.178, 0.171, 0.0];
const PAN: [f32; LANES] = [0.0, -0.9, 0.9, 0.62, -0.62, -0.3, 0.3, 0.0];
/// Quarter notes of a step.
const STEP: [f64; 4] = [0.0, 0.5, 0.25, 0.125];

// ------------------------------------------------------------------------------------------------- the picture

struct Places { lamp: (f32, f32), span: f32, filter: Rect, pads: Pads }

fn place(r: Rect) -> Places {
    Places {
        lamp: (r.x + 0.285 * r.w, r.bottom() - 62.0),
        span: 0.25 * r.w,
        filter: Rect::new(r.x + 0.60 * r.w, r.y + 16.0, 0.40 * r.w - 18.0, r.h - 104.0),
        pads: Pads { id: "steps", r: Rect::new(r.x + 18.0, r.bottom() - 36.0, r.w - 36.0, 22.0), many: 16 },
    }
}

const LOW: f32 = 40.0;
const HIGH: f32 = 20_000.0;

fn grips(r: Rect, v: Value) -> Vec<Grip> {
    let Places { lamp, span, filter: f, .. } = place(r);
    let x = |hz: f32| f.x + f.w * (hz / LOW).ln() / (HIGH / LOW).ln();
    vec![
        Grip::across(Way::new("detune", (lamp.0 + 0.06 * span, 0.0), (lamp.0 + span, 100.0)), r.y + 26.0, v),
        Grip::up(Way::new("sides", (lamp.1 - 22.0, 0.0), (r.y + 52.0, 100.0)), lamp.0, v).second(),
        Grip::both(Way::ratio("cutoff", (x(60.0), 60.0), (x(HIGH) - 6.0, HIGH)), Way::new("resonance", (f.y + 0.52 * f.h, 0.0), (f.y + 12.0, 100.0)), v),
    ]
}

fn act(a: &mut AqAct) {
    if place(a.plot).pads.act(a, 1) {
        // A step that is touched is meant to be heard.
        if a.model.plain("gate") < 0.5 { a.set.push(("gate", 2)); }
        return;
    }
    picture::act(a, &PARAMS, grips);
}

/// Those who came, seen from behind.
fn crowd(c: &mut Canvas, r: Rect, y: f32) {
    let mut dice = picture::dice(0x5a77);
    for row in 0..3 {
        let (size, ink) = (6.5 + 2.2 * row as f32, rgb([0x1c1530, 0x120d20, 0x090711][row]));
        let mut x = r.x - 6.0;
        while x < r.right() + 8.0 {
            let (h, s) = (y + 5.0 + 8.0 * row as f32 - 7.0 * dice.next_unit(), size * (0.86 + 0.3 * dice.next_unit()));
            c.fill_circle(x, h, s, ink);
            c.fill_rrect(Rect::new(x - 1.75 * s, h + 0.85 * s, 3.5 * s, 40.0), 1.5 * s, ink);
            if dice.next_unit() < 0.26 {
                let side = if dice.next_unit() < 0.5 { -1.0 } else { 1.0 };
                let up = (x + side * (1.5 + 0.5 * dice.next_unit()) * s, h - (2.2 + 1.5 * dice.next_unit()) * s);
                c.line(x + side * 1.3 * s, h + 1.6 * s, up.0, up.1, 0.55 * s, ink);
                c.fill_circle(up.0, up.1, 0.42 * s, ink);
            }
            x += 2.35 * s + 5.0 * dice.next_unit();
        }
    }
}

fn draw(p: &mut AqPaint) {
    let r = p.plot;
    let all = grips(r, &|id| p.value(id));
    let Places { lamp, span, filter, pads } = place(r);
    let show = p.telemetry.curve(0);
    let seen = |k: usize| if show[k].is_finite() { show[k] } else { 0.0 };
    let (accent, second) = (p.ink(p.accent), p.ink(p.secondary));
    let loud = seen(0).clamp(0.0, 1.0).sqrt();
    p.still((), |c, r| {
        scene::room(c, r, 0x0a0818, 0x1b1030, (lamp.0, lamp.1, 0.62 * r.w, clear(0x6a4bd8, 0.34)));
        for k in 0..9 { let x = r.x + 0.58 * r.w * k as f32 / 8.0; c.line(x, r.y, x, r.y + 9.0, 2.0, clear(0x000000, 0.6)); }
        c.fill_rect(Rect::new(r.x, r.y, r.w, 5.0), rgb(0x0b0a12));
        scene::vignette(c, r, 0.5);
    });
    // The beams: thin where they come from, and lost in the haze above.
    let (detune, sides_, twice) = (p.model.norm("detune"), p.model.norm("sides"), p.model.norm("second_level"));
    let top = r.y + 4.0;
    p.c.push_clip(r);
    for (layer, ink, much) in [(1usize, second, twice), (0, accent, 1.0)] {
        if much < 0.01 { continue; }
        for k in 0..7 {
            let level = much * if k == 0 { 1.0 - 0.45 * sides_ } else { 0.16 + 0.84 * sides_ };
            // In step with the middle one it is at its brightest: this is the beating one hears.
            let with = 0.5 + 0.5 * (std::f32::consts::TAU * seen(1 + 8 * layer + k)).cos();
            let light = level * (0.20 + loud * (0.25 + 0.75 * with));
            let way = if layer == 1 { -0.93 } else { 1.0 };
            let x = lamp.0 + way * SPREAD[k] * span * (0.06 + 0.94 * detune);
            for (w, a) in [(17.0, 20.0), (8.0, 42.0), (2.6, 150.0)] {
                p.c.fill_polygon(&[(lamp.0 - 0.8, lamp.1), (lamp.0 + 0.8, lamp.1), (x + w, top), (x - w, top)], ink.shade(if w < 3.0 { 0.45 } else { 0.0 }).with_alpha((a * light).min(255.0) as u8));
            }
            picture::glow(p.c, x, top, 34.0, ink.with_alpha((110.0 * light) as u8));
        }
    }
    picture::glow(p.c, lamp.0, lamp.1, 40.0 + 46.0 * loud, accent.with_alpha((70.0 + 120.0 * loud) as u8));
    p.c.pop_clip();
    // The filter, as it is for the newest note.
    let f = filter;
    p.c.fill_rrect(f, 8.0, clear(0x07060f, 0.55));
    let x = |hz: f32| f.x + f.w * (hz / LOW).ln() / (HIGH / LOW).ln();
    for hz in [100.0, 1_000.0, 10_000.0] { p.c.line(x(hz), f.y + 6.0, x(hz), f.bottom() - 6.0, 1.0, clear(0xffffff, 0.07)); }
    let response = |fc: f32, q: f32, hz: f32| {
        let w = hz / fc;
        let two = |q: f32| -10.0 * ((1.0 - w * w).powi(2) + (w / q).powi(2)).max(1e-9).log10();
        two(0.54 + 0.16 * q) + two(1.31 * (13.0f32 / 1.31).powf(q * q)) - 20.0 * (1.0 + 1.1 * q * q).log10()
    };
    let (q, set, now) = (p.model.norm("resonance"), p.value("cutoff"), seen(20));
    let y = |db: f32| f.y + 0.52 * f.h - db * (0.46 * f.h / 26.0);
    let line = |fc: f32| -> Vec<(f32, f32)> { (0..=90).map(|k| { let hz = LOW * (HIGH / LOW).powf(k as f32 / 90.0); (x(hz), y(response(fc, q, hz)).clamp(f.y + 3.0, f.bottom() - 3.0)) }).collect() };
    if now > 20.0 && loud > 0.01 {
        let mut body = line(now);
        p.c.polyline(&body, 1.4, second.with_alpha(170));
        body.extend([(f.right(), f.bottom() - 3.0), (f.x, f.bottom() - 3.0)]);
        p.c.fill_polygon(&body, second.with_alpha(40));
    }
    p.c.polyline(&line(set), 2.4, accent);
    p.c.stroke_rrect(f, 8.0, 1.0, clear(0xffffff, 0.10));
    // The front of the stage, and who stands before it.
    crowd(p.c, r, r.bottom() - 52.0);
    let on = p.plain("gate") > 0.5;
    let step = seen(21);
    pads.draw(p, if on { accent } else { accent.shade(-0.55) }, (on && step > 0.5).then(|| step as usize - 1));
    picture::hold(p, &all);
}

aq_ui::aq_spec! {
    name: "AQ Supersaw",
    short: "Supersaw",
    about: "Seven saws a little out of tune, twice, with a filter, a pluck and a gate in time with the song",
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

pub const PRESETS: PresetTable = &[
    ("Festival Lead", &[("air", "12"), ("echo", "26"), ("level", "-0.4")]),
    ("Trance Gate", &[("detune", "36"), ("gate", "1/16"), ("cutoff", "6.00 kHz"), ("envelope", "18"), ("second_level", "60"), ("echo", "30"), ("space", "48"), ("size", "2.60 s"), ("release", "520 ms"), ("level", "-0.4")]),
    ("Future Chords", &[("detune", "48"), ("sides", "90"), ("second", "-12"), ("second_level", "40"), ("cutoff", "2.40 kHz"), ("envelope", "42"), ("f_decay", "480 ms"), ("f_sustain", "35"), ("motion", "34"), ("motion_time", "1/8 triplet"), ("chorus", "18"), ("echo", "0"), ("space", "26"), ("level", "-0.3")]),
    ("Pluck the Drop", &[("pluck", "82"), ("cutoff", "1.10 kHz"), ("envelope", "52"), ("detune", "34"), ("resonance", "18"), ("echo", "36"), ("space", "30"), ("release", "240 ms"), ("level", "4.5")]),
    ("Big Room", &[("mode", "Mono"), ("glide", "24 ms"), ("octave", "-1"), ("detune", "55"), ("second_level", "70"), ("sub", "38"), ("cutoff", "9.00 kHz"), ("echo", "14"), ("echo_time", "1/8"), ("space", "46"), ("size", "3.00 s"), ("level", "-5.8")]),
    ("Hard Lead", &[("mode", "Legato"), ("glide", "46 ms"), ("shape", "38"), ("detune", "30"), ("sides", "62"), ("resonance", "24"), ("cutoff", "10.0 kHz"), ("tone", "26"), ("second", "0"), ("second_level", "50"), ("echo", "24"), ("echo_time", "1/16"), ("level", "-0.6")]),
    ("Cloud Pad", &[("attack", "900 ms"), ("release", "2.60 s"), ("cutoff", "1.90 kHz"), ("envelope", "20"), ("f_attack", "1.80 s"), ("detune", "32"), ("chorus", "42"), ("air", "16"), ("echo", "18"), ("space", "66"), ("size", "3.60 s"), ("touch", "30"), ("level", "1.2")]),
    ("Night Drive", &[("detune", "20"), ("sides", "58"), ("cutoff", "3.40 kHz"), ("envelope", "24"), ("attack", "14 ms"), ("chorus", "56"), ("second", "0"), ("second_level", "40"), ("echo", "26"), ("space", "32"), ("release", "640 ms"), ("level", "1.2")]),
    ("Dark Brass", &[("octave", "-1"), ("second", "+12"), ("second_level", "62"), ("cutoff", "700 Hz"), ("envelope", "48"), ("f_attack", "52 ms"), ("f_decay", "900 ms"), ("f_sustain", "40"), ("detune", "26"), ("sub", "24"), ("echo", "0"), ("space", "20"), ("level", "-3.2")]),
    ("Hoover", &[("mode", "Legato"), ("glide", "130 ms"), ("shape", "55"), ("second", "-12"), ("second_level", "85"), ("detune", "74"), ("chorus", "46"), ("cutoff", "5.20 kHz"), ("envelope", "0"), ("echo", "10"), ("space", "30"), ("level", "-0.1")]),
    ("Glass Pluck", &[("pluck", "94"), ("second", "+19"), ("second_level", "72"), ("cutoff", "1.60 kHz"), ("envelope", "46"), ("detune", "16"), ("sides", "55"), ("echo", "46"), ("space", "52"), ("size", "2.60 s"), ("level", "5.5")]),
    ("Pumping Pad", &[("gate", "1/8"), ("steps", "61166"), ("gate_depth", "86"), ("attack", "140 ms"), ("release", "1.20 s"), ("cutoff", "4.20 kHz"), ("detune", "40"), ("space", "42"), ("echo", "0"), ("level", "-0.5")]),
    ("House Stab", &[("pluck", "58"), ("cutoff", "1.30 kHz"), ("envelope", "36"), ("second", "+7"), ("second_level", "44"), ("detune", "22"), ("sides", "60"), ("echo", "18"), ("echo_time", "1/8 Dot"), ("space", "22"), ("size", "1.10 s"), ("level", "3.8")]),
    ("Hyper Lead", &[("octave", "+1"), ("detune", "82"), ("sides", "100"), ("second", "-12"), ("second_level", "60"), ("cutoff", "18.0 kHz"), ("mode", "Mono"), ("glide", "18 ms"), ("echo", "22"), ("echo_time", "1/16"), ("tone", "12"), ("space", "24"), ("level", "1.1")]),
    ("Wall of Saws", &[("detune", "100"), ("sides", "100"), ("second", "-12"), ("second_level", "100"), ("sub", "30"), ("width", "150"), ("cutoff", "15.0 kHz"), ("chorus", "24"), ("space", "40"), ("level", "-3.5")]),
    ("One Saw", &[("detune", "0"), ("sides", "0"), ("second_level", "0"), ("cutoff", "3.00 kHz"), ("envelope", "30"), ("resonance", "34"), ("mode", "Legato"), ("glide", "70 ms"), ("echo", "28"), ("space", "24"), ("level", "2.2")]),
    ("Gallop", &[("gate", "1/16"), ("steps", "56797"), ("second_level", "70"), ("cutoff", "4.60 kHz"), ("envelope", "26"), ("resonance", "20"), ("detune", "38"), ("echo", "12"), ("space", "28"), ("level", "-0.6")]),
    ("Silk", &[("detune", "14"), ("sides", "50"), ("cutoff", "2.10 kHz"), ("envelope", "10"), ("attack", "34 ms"), ("release", "760 ms"), ("chorus", "38"), ("second", "+12"), ("second_level", "22"), ("air", "22"), ("touch", "70"), ("echo", "14"), ("space", "38"), ("level", "0.3")]),
    ("Low End", &[("mode", "Mono"), ("octave", "-1"), ("glide", "20 ms"), ("sub", "70"), ("detune", "18"), ("sides", "46"), ("second_level", "0"), ("cutoff", "900 Hz"), ("envelope", "34"), ("f_decay", "320 ms"), ("width", "60"), ("echo", "0"), ("space", "4"), ("level", "-9.2")]),
    ("Rising", &[("cutoff", "320 Hz"), ("envelope", "88"), ("f_attack", "3.80 s"), ("f_sustain", "100"), ("resonance", "30"), ("detune", "50"), ("air", "40"), ("release", "1.10 s"), ("echo", "26"), ("space", "50"), ("level", "-0.6")]),
    ("Stadium Fifths", &[("second", "+7"), ("second_level", "82"), ("detune", "44"), ("cutoff", "8.00 kHz"), ("attack", "8 ms"), ("release", "700 ms"), ("echo", "24"), ("echo_time", "1/4"), ("space", "54"), ("size", "3.20 s"), ("level", "0.4")]),
    ("Ice Strings", &[("attack", "240 ms"), ("release", "1.50 s"), ("detune", "28"), ("sides", "84"), ("air", "44"), ("tone", "24"), ("cutoff", "7.00 kHz"), ("envelope", "0"), ("chorus", "30"), ("echo", "0"), ("space", "58"), ("size", "3.00 s"), ("level", "2.7")]),
    ("Square Dance", &[("shape", "100"), ("detune", "26"), ("second", "+12"), ("second_level", "54"), ("pluck", "40"), ("cutoff", "3.80 kHz"), ("envelope", "28"), ("echo", "30"), ("echo_time", "1/8"), ("space", "26"), ("level", "-0.5")]),
    ("Triplet Motion", &[("motion", "72"), ("motion_time", "1/4 triplet"), ("cutoff", "1.20 kHz"), ("resonance", "36"), ("envelope", "0"), ("detune", "46"), ("second", "-12"), ("second_level", "46"), ("echo", "20"), ("space", "34"), ("level", "2.4")]),
];

// --------------------------------------------------------------------------------------------------- the sound

#[derive(Clone, Copy, Debug)]
pub struct Patch {
    /// Cents from the middle to the outermost.
    detune: f32,
    middle: f32,
    side: f32,
    square: f32,
    second: f32,
    second_level: f32,
    sub: f32,
    air: f32,
    cutoff: f32,
    resonance: f32,
    track: f32,
    octave: f32,
    /// Octaves.
    envelope: f32,
    amp: [f32; 4],
    filter: [f32; 3],
    touch: f32,
    vibrato: f32,
    vibrato_hz: f32,
    motion: f32,
    motion_hz: f32,
    wide: f32,
    gate: usize,
    depth: f32,
    steps: u32,
    place: Place,
}

/// What the filter and the slow waves take for one stretch.
const STRIDE: usize = 16;

pub struct Stack {
    rate: f32,
    saws: [Saws; 2],
    down: Down,
    high: [Svf; 2],
    low: Steep,
    amp: Envelope,
    filter: Envelope,
    vibrato: Sway,
    wander: [Sway; LANES],
    motion: f32,
    sub: f32,
    air: Rng,
    bright: Svf,
    /// What the picture shows.
    cutoff: f32,
}

#[inline]
fn together(v: &[f32; LANES], by: &[f32; LANES]) -> f32 {
    let x: [f32; LANES] = std::array::from_fn(|k| v[k] * by[k]);
    ((x[0] + x[1]) + (x[2] + x[3])) + ((x[4] + x[5]) + (x[6] + x[7]))
}

impl Voice for Stack {
    type Patch = Patch;

    fn new(rate: f32) -> Self {
        Stack {
            rate, saws: Default::default(), down: Down::default(), high: [Svf::new(); 2], low: Steep::default(), amp: Envelope::default(), filter: Envelope::default(),
            vibrato: Sway::default(), wander: Default::default(), motion: 0.0, sub: 0.0, air: Rng::new(1), bright: Svf::new(), cutoff: 0.0,
        }
    }

    fn start(&mut self, note: &Note, _: &Patch, how: Start) {
        if how == Start::New {
            for (n, s) in self.saws.iter_mut().enumerate() { s.start(|k| 0.5 + 0.5 * note.chance(k + 20 * n as u32)); }
            for (k, s) in self.wander.iter_mut().enumerate() { s.start(note.chance(60 + k as u32)); }
            (self.down, self.high, self.low) = (Down::default(), [Svf::new(); 2], Steep::default());
            self.bright.reset();
            self.amp.reset();
            self.filter.reset();
            self.sub = 0.0;
            self.air.reseed(u64::from(note.seed) | 1 << 40);
            self.vibrato.start(0.0);
            self.motion = 0.0;
        }
        if how != Start::Tied {
            self.amp.start();
            self.filter.start();
        }
    }

    fn stop(&mut self, _: &Note, _: &Patch) {
        self.amp.stop();
        self.filter.stop();
    }

    fn render(&mut self, note: &Note, p: &Patch, left: &mut [f32], right: &mut [f32]) -> bool {
        let amp = Shape::new(p.amp[0], p.amp[1], p.amp[2], p.amp[3], self.rate);
        let filter = Shape::new(p.filter[0], p.filter[1], p.filter[2], p.amp[3], self.rate / STRIDE as f32);
        let strength = 1.0 + p.touch * (note.velocity.clamp(0.0, 1.0).powf(1.4) - 0.68);
        let pans: [(f32, f32); LANES] = std::array::from_fn(|k| sides((PAN[k] * p.wide).clamp(-1.0, 1.0)));
        let gains = |way: usize| -> [[f32; LANES]; 2] {
            let g = |k: usize| if k == 0 { p.middle } else if k < 7 { p.side } else { 0.0 };
            // The second seven stand the other way round.
            std::array::from_fn(|side| std::array::from_fn(|k| g(k) * if (side == 0) == (way == 0) { pans[k].0 } else { pans[k].1 }))
        };
        let (first, other) = (gains(0), gains(1));
        for (left, right) in left.chunks_mut(STRIDE).zip(right.chunks_mut(STRIDE)) {
            let seconds = left.len() as f32 / self.rate;
            let vibrato = 38.0 * p.vibrato * note.wheel * self.vibrato.next(seconds, p.vibrato_hz);
            let base = hertz(note.pitch + p.octave) * cents(vibrato);
            let out: [f32; LANES] = std::array::from_fn(|k| SPREAD[k] * p.detune + 1.1 * self.wander[k].next(seconds, 0.11 + 0.047 * k as f32));
            let (step, turn) = saws::steps(&out.map(|c| base * cents(c)), self.rate);
            let two = base * (p.second / 12.0).exp2();
            let (step2, turn2) = saws::steps(&out.map(|c| two * cents(-0.93 * c)), self.rate);
            let under = (0.5 * base / self.rate).min(0.45);
            // The filter: its envelope, the key, how hard, the slow wave.
            let env = self.filter.next(&filter);
            self.motion = (self.motion + p.motion_hz * seconds).fract();
            let sway = p.motion * (std::f32::consts::TAU * self.motion).cos();
            let octaves = p.envelope * env + p.track * (note.pitch - 60.0) / 12.0 + 2.2 * p.touch * (note.velocity - 0.75) + sway + 1.5 * (note.brightness - 0.5);
            self.cutoff = (p.cutoff * octaves.clamp(-9.0, 9.0).exp2()).clamp(30.0, 21_000.0);
            let (at, high) = (Stand::new(self.rate, self.cutoff, p.resonance), SvfParams::new(self.rate, (0.72 * base).clamp(10.0, 6_000.0), 0.6));
            let air = SvfParams::new(self.rate, 6_500.0f32.min(0.4 * self.rate), 0.6);
            for (l, r) in left.iter_mut().zip(right.iter_mut()) {
                let mut pair = [(0.0f32, 0.0f32); 2];
                for v in &mut pair {
                    let a = self.saws[0].next(&step, &turn, p.square);
                    *v = (together(&a, &first[0]), together(&a, &first[1]));
                    if p.second_level > 0.0 {
                        let b = self.saws[1].next(&step2, &turn2, p.square);
                        v.0 += p.second_level * together(&b, &other[0]);
                        v.1 += p.second_level * together(&b, &other[1]);
                    }
                }
                let (mut x, mut y) = self.down.run(pair[0], pair[1]);
                x = self.high[0].process_with(x, &high).high;
                y = self.high[1].process_with(y, &high).high;
                if p.sub > 0.0 {
                    self.sub += under;
                    if self.sub >= 1.0 { self.sub -= 1.0; }
                    let s = 0.95 * p.sub * (std::f32::consts::TAU * self.sub).sin();
                    (x, y) = (x + s, y + s);
                }
                if p.air > 0.0 {
                    let n = 0.5 * p.air * self.bright.process_with(self.air.next_bipolar(), &air).high;
                    (x, y) = (x + n, y + n);
                }
                let g = strength * self.amp.next(&amp);
                *l += g * self.low.run(0, x, &at);
                *r += g * self.low.run(1, y, &at);
            }
        }
        self.amp.on()
    }
}

/// The gate: a hand on the fader, sixteen steps long.
pub struct Gate { rate: f32, beat: Beat, open: f32 }

impl Stage for Gate {
    type Patch = Patch;

    fn new(rate: f32) -> Self { Gate { rate, beat: Beat::default(), open: 1.0 } }

    fn reset(&mut self) { (self.beat, self.open) = (Beat::default(), 1.0); }

    fn run(&mut self, p: &Patch, left: &mut [f32], right: &mut [f32]) {
        self.beat.follow(&p.place);
        if p.gate == 0 && self.open > 0.9999 { return self.beat.on(&p.place, left.len()); }
        let (up, down) = (1.0 - (-1.0 / (0.0012 * self.rate)).exp(), 1.0 - (-1.0 / (0.0045 * self.rate)).exp());
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let open = p.gate == 0 || p.steps >> step(self.beat.now, p.gate) & 1 == 1;
            let want = if open { 1.0 } else { 1.0 - p.depth };
            self.open += (want - self.open) * if want > self.open { up } else { down };
            (*l, *r) = (*l * self.open, *r * self.open);
            self.beat.now += p.place.step;
        }
    }
}

/// Which of the sixteen it is at this place of the song.
fn step(beats: f64, gate: usize) -> usize { (beats / STEP[gate.clamp(1, 3)]).floor().rem_euclid(16.0) as usize }

pub struct Sound;

/// Quarter notes of the names of an echo.
const ECHO_BEATS: [f32; 6] = [0.25, 0.5, 0.75, 1.0, 1.5, 2.0];

impl Instrument for Sound {
    type Voice = Stack;
    type Stage = Gate;
    const PARAMS: &'static [Param] = &PARAMS;
    const VOICES: usize = 12;
    const TRIM_DB: f32 = 0.0;

    fn place(patch: &mut Patch, place: &Place) { patch.place = *place; }

    fn show(player: &Player<Stack>, patch: &Patch, out: &mut [f32; 128]) {
        let Some(v) = player.newest() else { return };
        out[0] = player.sounding().map(|(v, _)| v.amp.level).fold(0.0, f32::max);
        for n in 0..2 { for k in 0..7 { out[1 + 8 * n + k] = v.saws[n].phase[k] - v.saws[n].phase[0]; } }
        out[20] = v.cutoff;
        if patch.gate > 0 { out[21] = patch.place.beats.map_or(0.0, |b| step(b, patch.gate) as f32 + 1.0); }
    }

    fn read(p: ParamView<'_>, song: &Song) -> Read<Patch> {
        let part = |k: usize| p.f(k) / 100.0;
        let ms = |k: usize| p.f(k) / 1_000.0;
        let (sides_, pluck, two) = (part(SIDES), part(PLUCK), part(SECOND_LEVEL));
        let (middle, side) = (1.0 - 0.5 * sides_, 0.60 * sides_ * (1.6 - 0.6 * sides_));
        // As loud however many of them there are.
        let even = 0.121 / ((middle * middle + 6.0 * side * side) * (1.0 + two * two)).sqrt();
        let tempo = song.tempo.clamp(20.0, 999.0);
        Read {
            patch: Patch {
                detune: 0.4 + 96.0 * part(DETUNE).powf(2.1), middle: even * middle, side: even * side, square: part(SHAPE),
                second: [-12.0, 0.0, 7.0, 12.0, 19.0][p.i(SECOND).clamp(0, 4) as usize], second_level: two, sub: 0.42 * part(SUB), air: 0.5 * part(AIR).powf(1.5),
                cutoff: p.f(CUTOFF), resonance: part(RESONANCE), track: part(TRACK), octave: 12.0 * (p.i(OCTAVE) - 1) as f32,
                envelope: 6.0 * part(ENVELOPE) + 1.2 * pluck,
                // A pluck is a key that is let go at once.
                amp: [ms(ATTACK), ms(DECAY) * (0.28 / ms(DECAY).max(0.02)).min(1.0).powf(pluck) * (1.0 - 0.35 * pluck), part(SUSTAIN) * (1.0 - pluck).powf(1.6), ms(RELEASE)],
                filter: [ms(F_ATTACK), ms(F_DECAY) * (0.22 / ms(F_DECAY).max(0.02)).min(1.0).powf(pluck), part(F_SUSTAIN) * (1.0 - pluck)],
                touch: part(TOUCH), vibrato: part(WHEEL_VIB), vibrato_hz: p.f(VIB_RATE), motion: 2.4 * part(MOTION),
                motion_hz: tempo / 60.0 / BEATS[p.i(MOTION_TIME).clamp(0, 12) as usize].1, wide: part(WIDTH).min(1.0),
                gate: p.i(GATE).clamp(0, 3) as usize, depth: part(GATE_DEPTH), steps: p.i(STEPS) as u32, place: Place::default(),
            },
            hands: Hands {
                mode: [Mode::Poly, Mode::Mono, Mode::Legato][p.i(MODE).clamp(0, 2) as usize], glide: if p.i(GLIDE) == 0 { 0.0 } else { ms(GLIDE) },
                bends: p.f(BEND), wheel_tone: part(WHEEL_TONE), ..Hands::default()
            },
            behind: Behind {
                tone: part(TONE), chorus: part(CHORUS), echo: part(ECHO), echo_seconds: (ECHO_BEATS[p.i(ECHO_TIME).clamp(0, 5) as usize] * 60.0 / tempo).min(2.0),
                space: part(SPACE), room: ms(SIZE), width: part(WIDTH), level_db: p.f(LEVEL), ..Behind::default()
            },
        }
    }
}

aq_suite::kit_plugin!(Sound, "com.aquila.studio.aq-supersaw", "3b1f6a20c5d94e7f8a63d0b7e214f95c");

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{cents_over, exact_pitch, folded_db};
    use aq_suite::gate1::{audit_instrument, InstProfile};
    use aq_suite::kit::proof::{band, loud, part, play, steps, RATE};
    use aq_suite::kit::Kit;

    const PLAIN: [(&str, &str); 8] = [("space", "0"), ("echo", "0"), ("chorus", "0"), ("second_level", "0"), ("envelope", "0"), ("resonance", "0"), ("cutoff", "20.0 kHz"), ("track", "0")];

    fn with<'a>(more: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> { PLAIN.iter().copied().filter(|p| more.iter().all(|m| m.0 != p.0)).chain(more.iter().copied()).collect() }

    #[test]
    fn gate1_supersaw() {
        let report = audit_instrument::<Kit<Sound>>("AQ Supersaw", &PARAMS, PRESETS, &InstProfile { pitched: true, max_peak: 1.0, tail_s: 14.0, presets: (24, 40), min_rms: 0.002, latency_48k: 0 });
        assert!(report.bend > 1.07);
    }

    #[test]
    fn one_saw_is_in_tune_and_nothing_folds_back() {
        for key in [36u8, 60, 84, 103] {
            let v = play::<Sound>(&with(&[("detune", "0"), ("sides", "0")]), &[key], 0.8, 1.0, 1.0);
            let hz = f64::from(hertz(f32::from(key)));
            let w = part(&v, 0.3, 0.95);
            let is = exact_pitch(w, RATE, hz);
            assert!(cents_over(is, hz).abs() < 2.5, "key {key}: {:.1} cents", cents_over(is, hz));
            let folded = folded_db(w, is, RATE);
            assert!(folded < -58.0, "key {key}: {folded:.1} dB");
        }
    }

    #[test]
    fn detune_spreads_it_and_it_stays_when_both_sides_are_one() {
        let wide = |detune: &str| {
            let v = play::<Sound>(&with(&[("detune", detune)]), &[57], 0.8, 2.0, 2.0);
            let w = part(&v, 0.4, 1.9);
            band(w, 226.0, 236.0) - band(w, 218.5, 221.5)
        };
        assert!(wide("90") > wide("10") + 12.0, "{:.1} {:.1}", wide("10"), wide("90"));
        let v = play::<Sound>(&with(&[("detune", "60"), ("width", "100")]), &[57], 0.8, 2.0, 2.0);
        let mono: Vec<f32> = v.l.iter().zip(&v.r).map(|(l, r)| 0.5 * (l + r)).collect();
        assert!(loud(&mono[24_000..90_000]) > loud(&v.l[24_000..90_000]) - 3.5);
    }

    #[test]
    fn a_pluck_is_short_and_the_filter_closes_behind_it() {
        let v = play::<Sound>(&with(&[("pluck", "90"), ("cutoff", "800 Hz"), ("envelope", "60")]), &[60], 0.9, 1.5, 1.5);
        assert!(loud(part(&v, 0.02, 0.08)) > loud(part(&v, 0.9, 1.3)) + 20.0);
        let bright = |a: f32, b: f32| band(part(&v, a, b), 2_000.0, 12_000.0) - band(part(&v, a, b), 200.0, 600.0);
        assert!(bright(0.01, 0.06) > bright(0.2, 0.3) + 9.0, "{:.1} {:.1}", bright(0.01, 0.06), bright(0.2, 0.3));
    }

    #[test]
    fn the_gate_follows_the_song() {
        use aq_suite::core::AqSynth;
        let mut kit = Kit::<Sound>::new(RATE);
        // Every other sixteenth, at 120: 125 ms on, 125 ms off.
        let steps = steps::<Sound>(&with(&[("gate", "1/16"), ("steps", "21845")]));
        let mut out = Vec::new();
        let mut at = 0usize;
        while at < 96_000 {
            let song = Song { tempo: 120.0, beats: Some(at as f64 / 24_000.0) };
            kit.set(&steps, &song);
            if at == 0 { let (player, patch) = kit.player(); let patch = *patch; player.event(&aq_suite::nih_plug::prelude::NoteEvent::<()>::NoteOn { timing: 0, voice_id: None, channel: 0, note: 60, velocity: 0.8 }, &patch); }
            let (mut l, mut r) = ([0.0f32; 64], [0.0f32; 64]);
            kit.render(&mut l, &mut r);
            out.extend(l);
            at += 64;
        }
        for k in 1..14 {
            let (a, b) = (6_000 * k + 900, 6_000 * (k + 1) - 300);
            let (here, wants) = (loud(&out[a..b]), k % 2 == 0);
            assert!(if wants { here > -40.0 } else { here < -60.0 }, "step {k}: {here:.0} dB");
        }
    }

    #[test]
    fn every_handle_of_the_picture_moves_what_it_says() {
        aq_suite::picture::proof::<Plugin>(grips);
    }
}
