// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! AQ Electric Bass — two electric basses that were recorded, and one that is made here.
//!
//! `Flats` and `Growl` are real: Swagbass, an electric bass with old flatwound strings, and Growlybass, one with roundwound
//! strings, which Karoryfer Samples recorded note by note (CC0), with the noises of the fingers on them; [`aq_suite::kit::plucked`] is the hand that plays them. Everything behind the
//! strings, from the drive to the room, is the same for all.
//!
//! The string of the others is a digital waveguide / Karplus–Strong loop from `aq-dsp::physical::KarplusStrong`
//! (fractional delay, two-point loss filter, T60 decay, pick-position excitation comb and a
//! deterministic noise pluck). On top of the raw string this module models the magnetic pickups:
//! a bridge pickup (position ≈ 0.085 of the string length) and a neck pickup (≈ 0.26) are read as
//! comb-filtered velocity taps `s[n] − s[n − x·period]`, whose nulls fall at harmonics `k/x`
//! (bridge = bright and close, neck = warm and farther from the bridge); their blend is the
//! `Pickup` control and a small stereo spread derives from panning them. The pickup mix drives a
//! four-mode body resonator bank (88, 132, 190 and 250 Hz, Q controlled by `Res`), plus an optional
//! sub low shelf. Articulations shape the excitation and loop: Finger (soft low-passed pluck,
//! neck-side position, long ring), Pick (brighter burst, closer to the bridge, tighter decay) and
//! Slap (very bright short burst, strong click transient, bridge-side position, a short upward
//! pitch snap and shorter ring). Palm mute shortens T60 and darkens the loop; `Pluck` moves the
//! excitation comb; `Damp` sets high-frequency loop damping; `Decay` sets T60; `Glide` slides
//! between notes through `aquila_synths::Player`; pitch bend and tuning retune the delay loop in
//! real time; CC1 adds vibrato (LFO on string tension) and opens the bus tilt; CC64 holds/releases
//! the string through the shared player. The bus offers a DI path and an amp/cab path (drive
//! stage, 55 Hz/4.5 kHz cabinet band, 850 Hz mid bump, presence shelf), parallel compression,
//! transient shaping (`Punch`), a small room (`Space`) and a transparent look-free safety limiter.
//! Polyphonic: 24 voices are preallocated in `new`; nothing allocates in `start`/`render`.
//!
//! Primary sources:
//! - Karplus & Strong (1983), "Digital synthesis of plucked-string and drum timbres", Computer
//!   Music Journal 7(2); Jaffe & Smith (1983), "Extensions of the Karplus–Strong plucked-string
//!   algorithm", Computer Music Journal 7(2); Smith, *Physical Audio Signal Processing*
//!   (CCRMA online book, 2010): digital waveguides, loss filtering and fractional delay tuning.
//! - Fletcher & Rossing, *The Physics of Musical Instruments* (2nd ed., Springer, 1998): string
//!   dispersion/damping and body resonances.
//! - Pickup placement comb model: see the electric-guitar/bass pickup modelling literature
//!   summarized in Smith's CCRMA notes (magnetic pickup senses string velocity at position x;
//!   the two-tap comb nulls harmonics at k/x). Implemented here with `aq-dsp::delay::DelayLine`.
//! - Zavalishin (2012), *The Art of VA Filter Design* / Simper (2011) TPT SVF and RBJ biquads,
//!   used through `aq-dsp::filter` (body bank, tone tilt, cabinet, shelves); `aq-dsp::color`
//!   tanh waveshaper; `aq-dsp::dynamics` compressor; `aq-dsp::delay::Room` for the amp room.

use std::f32::consts::TAU;

use aq_dsp::color::Waveshaper;
use aq_dsp::delay::{DelayLine, Room};
use aq_dsp::dynamics::{Compressor, CompressorParams, DetectorKind};
use aq_dsp::filter::{Svf, SvfParams, TiltEq, TptBiquad};
use aq_dsp::math::{equal_power_pan, flush, soft_limit, Rng, Smoother};
use aq_dsp::physical::KarplusStrong;
use aq_suite::core::{AqSynth, ParamView, TelemetrySink};
use aq_suite::presets::PresetTable;
use aq_suite::{AqInstrumentPlugin, AqPluginMeta};
use aq_ui::control::{decibels, percent, time};
use aq_ui::power;
use aq_suite::kit::scene::{clear, rgb};
use aq_suite::kit::{faces, neck::{self, Neck}, scene};
use aq_suite::kit::players::{files, Way};
use aq_suite::kit::plucked::{Hand, Taken};
use aq_ui::{AqAct, AqDimRule, AqLayout, AqMouse, AqPaint, AqSpec, AqTab, AqTool, Param, Scale};
use os_ui::{Rect};
use aquila_synths::{Note, Player, Song, Start, Voice};

// ---------------------------------------------------------------------------------------------------------------
// Parameters

pub const PARAMS: [Param; 28] = [
    // Easy View macros (0..5).
    percent("tone", "Tone", -100, 100, 0),
    percent("pickup", "Pickup", 0, 100, 55),
    percent("body", "Body", 0, 100, 55),
    percent("drive", "Drive", 0, 100, 20),
    percent("palm_mute", "Palm Mute", 0, 100, 0),
    // Edit tab (5..17).
    aq_ui::control::names("artic", "Artic", &["Finger", "Pick", "Slap", "Flats", "Growl"], FLATS),
    aq_ui::control::names("voicing", "Voicing", &["DI", "Amp"], 0),
    percent("decay", "Decay", 0, 100, 50),
    percent("damp", "Damp", 0, 100, 45),
    percent("pluck", "Pluck", 0, 100, 50),
    percent("sub", "Sub", 0, 100, 25),
    percent("noise", "Noise", 0, 100, 25),
    percent("width", "Width", 0, 100, 35),
    percent("vel_sens", "Vel Sens", 0, 100, 65),
    time("release", "Release", 20.0, 1200.0, 305),
    Param { id: "tune", name: "Tune", scale: Scale::Even { min: -12.0, max: 12.0, steps: 240, digits: 1, unit: " st", low: "" }, start: 120 },
    percent("res", "Resonance", 0, 100, 50),
    // Mod tab (17..22).
    percent("wheel_vib", "Wheel Vib", 0, 100, 55),
    percent("wheel_tone", "Wheel Tone", 0, 100, 45),
    Param { id: "lfo_rate", name: "Vib Rate", scale: Scale::Even { min: 0.5, max: 8.0, steps: 150, digits: 2, unit: " Hz", low: "" }, start: 90 },
    Param { id: "bend", name: "Bend", scale: Scale::Even { min: 0.0, max: 12.0, steps: 12, digits: 0, unit: " st", low: "" }, start: 2 },
    percent("glide", "Glide", 0, 100, 0).low("Off"),
    // FX tab (22..27).
    percent("space", "Space", 0, 100, 8),
    percent("comp", "Comp", 0, 100, 15),
    percent("air", "Air", 0, 100, 25),
    percent("punch", "Punch", 0, 100, 30),
    decibels("level", "Level", -18, 12, 0),
    // Power (27).
    power("bypass"),
];

pub const MACROS: &[&str] = &["tone", "pickup", "body", "drive", "palm_mute"];

const TABS: &[AqTab] = &[
    AqTab::new("Play", &["artic", "voicing", "decay", "damp", "pluck", "release", "vel_sens"]),
    AqTab::new("Sound", &["sub", "noise", "width", "tune", "res"]),
    AqTab::new("Mod", &["wheel_vib", "wheel_tone", "lfo_rate", "bend", "glide"]),
    AqTab::new("FX", &["space", "comp", "air", "punch", "level"]),
];

const LAYOUT: AqLayout = AqLayout::stage((24, 72), draw, AqTool { params: &[], act })
    .with_dimmed_when(&[AqDimRule::when("width", "artic", 3), AqDimRule::when("width", "artic", 4), AqDimRule::when("res", "artic", 3), AqDimRule::when("res", "artic", 4)]);

// ------------------------------------------------------------------------------------------------- the picture

static OPEN: [u8; 4] = [28, 33, 38, 43];

fn neck(r: Rect) -> Neck { Neck { nut: r.x + 70.0, bridge: r.right() - 74.0, middle: r.y + 0.5 * r.h, gap: (17.0, 24.0), open: &OPEN, frets: 20 } }

/// Where the pickup lies: by the neck at 0, by the bridge at 1.
fn coil_x(n: &Neck, at: f32) -> f32 { n.bridge - (n.bridge - n.nut) * (0.235 - 0.155 * at) }

fn coil(n: &Neck, at: f32) -> Rect { Rect::new(coil_x(n, at) - 17.0, n.middle - 58.0, 34.0, 116.0) }

/// The side of the hand that mutes the strings at the bridge.
fn palm(n: &Neck, much: f32) -> f32 { n.bridge + 16.0 - 62.0 * much }

/// The string a hand would take for a key, and its fret.
fn fingered(key: u8) -> (usize, u8) {
    let s = (0..4).rev().find(|s| key >= OPEN[*s]).unwrap_or(0);
    let s = if s > 0 && key - OPEN[s] < 1 { s } else if s > 1 && key - OPEN[s] < 3 { s - 1 } else { s };
    (s, key.saturating_sub(OPEN[s]))
}

fn draw(p: &mut AqPaint) {
    let (r, tick) = (p.plot, scene::tick());
    let n = neck(r);
    p.still((), |c, r| {
        scene::room(c, r, 0x16130f, 0x090807, (r.x + 0.66 * r.w, r.y - 10.0, 460.0, clear(0xffd7a0, 0.20)));
        // A solid body in sunburst: nearly black at the rim, honey where the strings are.
        let joint = n.fret(16.0);
        let edge = |grow: f32| -> Vec<(f32, f32)> {
            let at = |t: f32| { let u = (2.0 * (t - 0.5)).abs(); joint + 40.0 - 150.0 * u.powf(1.8) - grow };
            let mut v: Vec<(f32, f32)> = (0..=40).map(|k| { let t = k as f32 / 40.0; (at(t), r.y - 4.0 + (r.h + 8.0) * t) }).collect();
            v.extend([(r.right() + 4.0, r.bottom() + 4.0), (r.right() + 4.0, r.y - 4.0)]);
            v
        };
        for (grow, much) in [(16.0, 0.22), (9.0, 0.32)] { c.fill_polygon(&edge(grow), clear(0x000000, much)); }
        c.fill_polygon(&edge(3.0), rgb(0x0a0503));
        let (from, to) = (joint - 110.0, r.right() + 40.0);
        c.fill_polygon_columns(&edge(0.0), &mut |x| {
            let u = (std::f32::consts::PI * ((x - from) / (to - from)).clamp(0.0, 1.0)).sin().max(0.0);
            rgb(0x1c0a05).mix(rgb(0xa8461a), (1.9 * u).min(1.0)).mix(rgb(0xe39a3b), ((u - 0.45) * 1.7).clamp(0.0, 1.0))
        });
        let body = Rect::new(joint - 90.0, r.y, r.right() - joint + 94.0, r.h);
        scene::grain_from(c, body, 90, clear(0x3b1405, 0.20), clear(0xffdf9c, 0.08), 17, |y| { let u = (2.0 * ((y - r.y) / r.h - 0.5)).abs(); joint + 44.0 - 150.0 * u.powf(1.8) });
        // Dark again towards both edges of the body.
        for k in 0..16 { let h = 4.0; let a = 0.34 * (1.0 - k as f32 / 16.0).powi(2); for y in [r.y + h * k as f32, r.bottom() - h * (k + 1) as f32] { c.push_clip(Rect::new(r.x, y, r.w, h)); c.fill_polygon(&edge(0.0), clear(0x120502, a)); c.pop_clip(); } }
        // The bridge: a bent plate with four saddles.
        let plate = Rect::new(n.bridge - 10.0, n.middle - 56.0, 52.0, 112.0);
        scene::shadow(c, plate, 5.0, 11.0, 0.7);
        c.fill_rect_gradient(plate, rgb(0xc3c8d2), rgb(0x60656f), 5.0);
        c.fill_rect(Rect::new(plate.right() - 9.0, plate.y, 9.0, plate.h), clear(0x000000, 0.20));
        for s in 0..4 {
            let y = n.string(s, n.bridge);
            c.fill_rect_gradient(Rect::new(n.bridge - 7.0, y - 8.5, 29.0, 17.0), rgb(0xeceff5), rgb(0x8d929d), 7.0);
            c.fill_circle(n.bridge + 35.0, y, 3.0, rgb(0x2f3239));
        }
        n.board(c, r.x - 4.0, 0x3a2117, 0xc9cad0, 0xe7e0cf, 23);
        scene::vignette(c, r, 0.5);
    });
    let (at, mute, way) = (p.model.norm("pickup"), p.model.norm("palm_mute"), p.plain("artic") as i32);
    let accent = p.ink(p.accent);
    let sounds: Vec<(usize, u8, f32)> = (0..128u8).map(|k| (k, faces::loud(p, usize::from(k)))).filter(|v| v.1 > 0.003).map(|(k, v)| { let (s, f) = fingered(k); (s, f, v.min(1.0)) }).collect();
    let near = |x: f32, y: f32, w: f32, h: f32, me: i32| p.hand.is_some_and(|h| h[0] == me) || (p.hand.is_none() && p.mouse.is_some_and(|m| (m.0 - x).abs() < w && (m.1 - y).abs() < h));
    let (hot_coil, hot_palm) = (near(coil_x(&n, at), n.middle - 68.0, 22.0, 20.0, 1), near(palm(&n, mute), n.middle + 76.0, 30.0, 26.0, 2));
    let c = &mut *p.c;
    // The pickup, in two halves as on the basses everybody knows.
    let q = coil(&n, at);
    let most = sounds.iter().map(|s| s.2).fold(0.0, f32::max);
    scene::glow(c, q.cx(), q.cy(), 86.0, accent.with_alpha((60.0 + 90.0 * most) as u8));
    for (k, dx) in [(0, 7.0f32), (1, -7.0)] {
        let half = Rect::new(q.x + 3.0 + dx, q.y + 58.0 * k as f32 + 1.0, 28.0, 56.0);
        scene::shadow(c, half, 7.0, 9.0, 0.7);
        c.fill_rect_gradient(half, rgb(0x2a2c31), rgb(0x0e0f12), 7.0);
        c.stroke_rrect(half.inset(0.5), 6.5, 1.0, clear(0xffffff, 0.16));
        for s in if k == 0 { [3, 2] } else { [1, 0] } { let y = n.string(s, half.cx()); for d in [-5.0, 5.0] { c.fill_circle(half.cx(), y + d, 3.3, rgb(0x9aa0ab)); c.fill_circle(half.cx() - 0.8, y + d - 0.9, 1.3, clear(0xffffff, 0.65)); } }
    }
    for s in 0..4 {
        let here = sounds.iter().filter(|v| v.0 == s).max_by(|a, b| a.2.total_cmp(&b.2));
        let (fret, loud) = here.map_or((0, 0.0), |v| (v.1, v.2));
        let from = if loud > 0.0 && fret > 0 { n.fret(f32::from(fret.min(n.frets))) } else { n.nut };
        let thick = 4.2 - 0.62 * s as f32;
        let ink = accent.mix(rgb(0xc2c7d1), if loud > 0.0 { 0.5 } else { 1.0 });
        c.line(r.x - 4.0, n.string(s, r.x), from, n.string(s, from), thick, ink);
        scene::string(c, (from, n.string(s, from)), (n.bridge, n.string(s, n.bridge)), thick, ink, scene::swing(loud, 9.0), tick + 1.3 * s as f32);
        // Round wire: it glitters across.
        for k in 0..60 { let x = r.x + 15.0 * k as f32 + 3.0; if x < n.bridge { c.line(x, n.string(s, x) - 0.4 * thick, x + 1.0, n.string(s, x) + 0.4 * thick, 0.8, clear(0x000000, 0.20)); } }
        if loud > 0.0 { n.finger(c, s, fret.min(n.frets), 0, p.accent, loud.sqrt()); }
    }
    // The hand that mutes: a soft pad that comes onto the strings.
    let x = palm(&n, mute);
    if mute > 0.005 {
        let pad = Rect::new(x - 2.0, n.middle - 62.0, n.bridge + 20.0 - x, 124.0);
        scene::shadow(c, pad, 12.0, 10.0, 0.6);
        c.fill_rect_gradient(pad, rgb(0x54392c), rgb(0x2b1b14), 12.0);
        c.fill_rrect(Rect::new(pad.x + 3.0, pad.y + 6.0, 4.0, pad.h - 12.0), 2.0, clear(0xffd9b8, 0.20));
    }
    scene::handle(c, x, n.middle + 76.0, 7.5, p.accent, hot_palm);
    scene::handle(c, coil_x(&n, at), n.middle - 68.0, 7.5, p.accent, hot_coil);
    // What strikes the strings: two fingers, a pick, or the thumb.
    let hx = n.bridge - 0.30 * (n.bridge - n.nut);
    if way == 1 { neck::pick(c, hx, n.string(3, hx) - 27.0, p.model.norm("pluck"), p.accent, false); }
}

/// The pickup goes along the strings, the hand comes over them, and the strings play.
fn act(a: &mut AqAct) {
    let n = neck(a.plot);
    let (at, mute) = (a.model.norm("pickup"), a.model.norm("palm_mute"));
    match a.mouse {
        AqMouse::Press { double } => {
            a.hand[1] = -1;
            a.hand[0] = if (a.x - coil_x(&n, at)).abs() < 22.0 && (a.y - n.middle + 68.0).abs() < 20.0 { 1 } else if (a.x - palm(&n, mute)).abs() < 30.0 && (a.y - n.middle - 76.0).abs() < 26.0 { 2 } else { 0 };
            if a.hand[0] != 0 { if double { a.set.push(if a.hand[0] == 1 { ("pickup", 55) } else { ("palm_mute", 0) }); } return; }
        }
        AqMouse::Drag => {}
        _ => return,
    }
    if a.mouse == AqMouse::Drag && a.hand[0] == 1 { a.set.push(("pickup", scene::percent(a.x, coil_x(&n, 0.0), coil_x(&n, 1.0)))); }
    if a.mouse == AqMouse::Drag && a.hand[0] == 2 { a.set.push(("palm_mute", scene::percent(a.x, palm(&n, 0.0), palm(&n, 1.0)))); }
    if a.hand[0] != 0 { return; }
    let Some((s, fret)) = n.at(a.x, a.y) else { return };
    let here = (s * 32) as i32 + i32::from(fret);
    if a.hand[1] != here {
        a.hand[1] = here;
        a.play = Some((OPEN[s] + fret, (0.95 - 0.35 * ((n.bridge - a.x) / (n.bridge - n.nut))).clamp(0.4, 0.95)));
    }
}

aq_ui::aq_spec! {
    name: "AQ Electric Bass",
    short: "Electric Bass",
    about: "Two electric basses recorded string by string, and one made here with fingers, pick and slap, through two pickups and an amplifier",
    category: "Bass",
    family: Bass,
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
// Factory presets

pub const PRESETS: PresetTable = &[
    ("Finger Round", &[("artic", "Flats"), ("pickup", "45"), ("body", "55"), ("drive", "12"), ("palm_mute", "0"), ("tone", "0"), ("decay", "55"), ("damp", "45"), ("pluck", "55"), ("sub", "25"), ("noise", "25"), ("width", "30"), ("vel_sens", "65"), ("release", "160 ms"), ("res", "50"), ("space", "6"), ("comp", "12"), ("air", "20"), ("punch", "30"), ("level", "3.4")]),
    ("Finger Warm", &[("artic", "Flats"), ("pickup", "25"), ("body", "70"), ("drive", "8"), ("tone", "-25"), ("damp", "60"), ("decay", "65"), ("sub", "35"), ("noise", "20"), ("space", "8"), ("air", "10"), ("level", "4.3")]),
    ("Pick Rock", &[("artic", "Pick"), ("pickup", "80"), ("body", "45"), ("drive", "35"), ("tone", "15"), ("pluck", "65"), ("damp", "35"), ("decay", "45"), ("sub", "15"), ("punch", "50"), ("comp", "25"), ("level", "0.9")]),
    ("Pick Bright", &[("artic", "Pick"), ("pickup", "70"), ("body", "35"), ("drive", "15"), ("tone", "35"), ("damp", "25"), ("pluck", "75"), ("air", "35"), ("comp", "15"), ("level", "1.9")]),
    ("Slap Funk", &[("artic", "Slap"), ("pickup", "60"), ("body", "50"), ("drive", "25"), ("tone", "20"), ("pluck", "70"), ("damp", "30"), ("decay", "40"), ("sub", "10"), ("noise", "35"), ("comp", "35"), ("punch", "55"), ("space", "8"), ("level", "1")]),
    ("Slap Pop", &[("artic", "Slap"), ("pickup", "85"), ("body", "35"), ("drive", "18"), ("tone", "30"), ("damp", "25"), ("pluck", "80"), ("sub", "5"), ("comp", "30"), ("punch", "45"), ("space", "10"), ("level", "1.5")]),
    ("Motown DI", &[("artic", "Flats"), ("pickup", "20"), ("body", "75"), ("drive", "6"), ("tone", "-15"), ("damp", "65"), ("decay", "70"), ("sub", "35"), ("noise", "15"), ("comp", "28"), ("space", "6"), ("level", "4.9")]),
    ("Amp Grind", &[("artic", "Pick"), ("voicing", "Amp"), ("pickup", "70"), ("body", "40"), ("drive", "70"), ("tone", "5"), ("pluck", "65"), ("damp", "40"), ("decay", "45"), ("sub", "20"), ("comp", "30"), ("punch", "45"), ("space", "10"), ("level", "1.1")]),
    ("Amp Warmth", &[("artic", "Growl"), ("voicing", "Amp"), ("pickup", "35"), ("body", "65"), ("drive", "40"), ("tone", "-10"), ("damp", "55"), ("decay", "60"), ("sub", "30"), ("comp", "25"), ("space", "12"), ("level", "0.2")]),
    ("Amp Roar", &[("artic", "Pick"), ("voicing", "Amp"), ("pickup", "80"), ("body", "45"), ("drive", "88"), ("tone", "10"), ("damp", "35"), ("decay", "50"), ("sub", "15"), ("comp", "35"), ("punch", "50"), ("space", "14"), ("level", "1.2")]),
    ("Palm Mute", &[("artic", "Pick"), ("palm_mute", "75"), ("pickup", "65"), ("body", "40"), ("drive", "20"), ("tone", "-5"), ("damp", "50"), ("decay", "45"), ("pluck", "55"), ("sub", "20"), ("comp", "20"), ("punch", "45"), ("level", "2.5")]),
    ("Chug Mute", &[("artic", "Pick"), ("voicing", "Amp"), ("palm_mute", "92"), ("pickup", "80"), ("drive", "45"), ("body", "45"), ("tone", "0"), ("damp", "55"), ("decay", "40"), ("sub", "20"), ("comp", "30"), ("space", "6"), ("level", "3.8")]),
    ("Fretless Slide", &[("artic", "Finger"), ("palm_mute", "8"), ("pickup", "35"), ("body", "65"), ("drive", "15"), ("tone", "-5"), ("damp", "60"), ("decay", "75"), ("pluck", "40"), ("glide", "45"), ("sub", "20"), ("noise", "20"), ("space", "15"), ("level", "0.2")]),
    ("Slide Soul", &[("artic", "Flats"), ("pickup", "30"), ("body", "70"), ("drive", "18"), ("tone", "-12"), ("damp", "62"), ("decay", "70"), ("pluck", "45"), ("glide", "65"), ("space", "12"), ("level", "3.3")]),
    ("Sub Bass", &[("artic", "Finger"), ("pickup", "60"), ("body", "80"), ("drive", "15"), ("tone", "-35"), ("damp", "75"), ("decay", "70"), ("sub", "80"), ("noise", "10"), ("width", "0"), ("comp", "20"), ("air", "0"), ("pluck", "45"), ("level", "0.6")]),
    ("Deep Sub", &[("artic", "Finger"), ("pickup", "50"), ("body", "85"), ("drive", "10"), ("tone", "-50"), ("damp", "80"), ("decay", "85"), ("sub", "95"), ("noise", "5"), ("width", "0"), ("comp", "15"), ("air", "0"), ("pluck", "40"), ("level", "0.2")]),
    ("Studio Clean", &[("artic", "Growl"), ("pickup", "40"), ("body", "50"), ("drive", "5"), ("tone", "5"), ("damp", "40"), ("decay", "55"), ("sub", "20"), ("noise", "20"), ("comp", "18"), ("air", "22"), ("space", "8"), ("level", "3")]),
    ("DI Punch", &[("artic", "Growl"), ("pickup", "55"), ("body", "45"), ("drive", "18"), ("tone", "8"), ("punch", "65"), ("comp", "35"), ("sub", "25"), ("space", "4"), ("level", "1.8")]),
    ("Neck Soul", &[("artic", "Flats"), ("pickup", "10"), ("body", "72"), ("drive", "12"), ("tone", "-20"), ("damp", "58"), ("decay", "68"), ("sub", "25"), ("noise", "22"), ("space", "10"), ("level", "3.9")]),
    ("Bridge Bite", &[("artic", "Pick"), ("pickup", "100"), ("body", "35"), ("drive", "25"), ("tone", "25"), ("damp", "30"), ("pluck", "70"), ("decay", "48"), ("sub", "10"), ("air", "30"), ("comp", "20"), ("level", "1.5")]),
    ("Muted Funk", &[("artic", "Pick"), ("palm_mute", "55"), ("pickup", "50"), ("body", "45"), ("drive", "18"), ("tone", "10"), ("damp", "40"), ("decay", "42"), ("pluck", "65"), ("comp", "28"), ("punch", "55"), ("space", "6"), ("level", "1.7")]),
    ("Round Slap", &[("artic", "Slap"), ("pickup", "45"), ("body", "60"), ("drive", "20"), ("tone", "5"), ("damp", "35"), ("decay", "42"), ("pluck", "60"), ("sub", "20"), ("noise", "30"), ("comp", "30"), ("space", "8"), ("level", "1.5")]),
    ("Rock Drive", &[("artic", "Pick"), ("voicing", "Amp"), ("pickup", "65"), ("body", "45"), ("drive", "60"), ("tone", "8"), ("damp", "38"), ("decay", "50"), ("sub", "20"), ("comp", "28"), ("space", "10"), ("level", "1.1")]),
    ("Vintage Thump", &[("artic", "Flats"), ("voicing", "Amp"), ("pickup", "30"), ("body", "75"), ("drive", "30"), ("tone", "-25"), ("damp", "70"), ("decay", "65"), ("sub", "40"), ("comp", "30"), ("space", "8"), ("level", "2.4")]),
    ("Modern Growl", &[("artic", "Slap"), ("voicing", "Amp"), ("pickup", "75"), ("body", "45"), ("drive", "65"), ("tone", "15"), ("damp", "32"), ("decay", "45"), ("pluck", "75"), ("sub", "15"), ("comp", "32"), ("punch", "55"), ("space", "10"), ("level", "0.8")]),
    ("Finger Pickup Mix", &[("artic", "Finger"), ("pickup", "50"), ("body", "55"), ("drive", "14"), ("tone", "0"), ("damp", "45"), ("decay", "58"), ("pluck", "55"), ("sub", "25"), ("noise", "28"), ("width", "50"), ("comp", "20"), ("air", "20"), ("level", "1.2")]),
    ("Slap Bright", &[("artic", "Slap"), ("pickup", "70"), ("body", "30"), ("drive", "15"), ("tone", "35"), ("damp", "22"), ("pluck", "82"), ("sub", "5"), ("air", "40"), ("comp", "32"), ("punch", "50"), ("space", "8"), ("level", "1.6")]),
    ("Hollow Body", &[("artic", "Finger"), ("pickup", "15"), ("body", "90"), ("drive", "10"), ("tone", "-30"), ("damp", "68"), ("decay", "72"), ("sub", "30"), ("noise", "18"), ("space", "16"), ("level", "0.1")]),
    ("Compressed Studio", &[("artic", "Growl"), ("pickup", "45"), ("body", "55"), ("drive", "15"), ("tone", "0"), ("damp", "45"), ("decay", "58"), ("comp", "65"), ("punch", "55"), ("sub", "22"), ("space", "6"), ("level", "4.4")]),
    ("Amp Space", &[("artic", "Growl"), ("voicing", "Amp"), ("pickup", "40"), ("body", "65"), ("drive", "40"), ("tone", "-10"), ("damp", "55"), ("decay", "62"), ("sub", "25"), ("comp", "25"), ("space", "40"), ("air", "15"), ("level", "-0.1")]),
    ("Flatwound Reggae", &[("artic", "Flats"), ("pickup", "18"), ("body", "82"), ("drive", "10"), ("palm_mute", "14"), ("tone", "-38"), ("damp", "70"), ("decay", "38"), ("sub", "62"), ("noise", "12"), ("comp", "22"), ("air", "0"), ("space", "4"), ("level", "5.5")]),
    ("Drop Growl", &[("artic", "Growl"), ("voicing", "Amp"), ("pickup", "78"), ("body", "42"), ("drive", "62"), ("tone", "10"), ("damp", "30"), ("pluck", "68"), ("sub", "24"), ("noise", "34"), ("comp", "34"), ("punch", "48"), ("space", "6"), ("level", "-1")]),
    ("Wide Awake", &[("artic", "Growl"), ("pickup", "70"), ("body", "48"), ("drive", "14"), ("tone", "18"), ("damp", "22"), ("pluck", "62"), ("decay", "60"), ("noise", "40"), ("comp", "26"), ("air", "34"), ("space", "10"), ("level", "1.3")]),
];

// ---------------------------------------------------------------------------------------------------------------
// Patch

const MOST_VOICES: usize = 24;
const BODY_HZ: [f32; 4] = [88.0, 132.0, 190.0, 250.0];
const BODY_GAIN: [f32; 4] = [1.0, 0.72, 0.52, 0.38];
/// Output trim bringing the waveguide/pickup model to a comfortable instrument level.
const VOICE_GAIN: f32 = 4.2;
/// Bridge and neck pickup positions as fractions of the string length.
const PICK_BRIDGE: f32 = 0.085;
const PICK_NECK: f32 = 0.26;

/// From this one on somebody has played the strings for us: old flatwound ones, and roundwound ones that growl.
const FLATS: i32 = 3;

#[derive(Clone)]
pub struct BassPatch {
    tone: f32,
    pickup: f32,
    body: f32,
    drive: f32,
    mute: f32,
    artic: i32,
    voicing: i32,
    decay: f32,
    damp: f32,
    pluck: f32,
    sub: f32,
    noise: f32,
    width: f32,
    vel_sens: f32,
    release_s: f32,
    tune: f32,
    res: f32,
    wheel_vib: f32,
    wheel_tone: f32,
    lfo_rate: f32,
    bend_st: f32,
    glide_s: f32,
    space: f32,
    comp: f32,
    air: f32,
    punch: f32,
    output_db: f32,
    /// What the hands do with the recorded strings.
    hand: Hand,
}

impl Default for BassPatch {
    fn default() -> Self {
        let starts: [i32; PARAMS.len()] = std::array::from_fn(|k| PARAMS[k].start);
        patch_from(&starts)
    }
}

fn patch_from(steps: &[i32]) -> BassPatch {
    let p = ParamView { steps, defs: &PARAMS };
    let pct = |k: usize| p.f(k) / 100.0;
    BassPatch {
        tone: pct(0),
        pickup: pct(1),
        body: pct(2),
        drive: pct(3),
        mute: pct(4),
        artic: p.i(5),
        voicing: p.i(6),
        decay: pct(7),
        damp: pct(8),
        pluck: pct(9),
        sub: pct(10),
        noise: pct(11),
        width: pct(12),
        vel_sens: pct(13),
        release_s: p.f(14) * 0.001,
        tune: p.f(15),
        res: pct(16),
        wheel_vib: pct(17),
        wheel_tone: pct(18),
        lfo_rate: p.f(19),
        bend_st: p.f(20),
        glide_s: pct(21) * 0.30,
        space: pct(22),
        comp: pct(23),
        air: pct(24),
        punch: pct(25),
        output_db: p.f(26),
        hand: hand(&p),
    }
}

/// What the settings ask of a hand on the recorded strings. Where they stand at first it plays as it was recorded.
fn hand(p: &ParamView<'_>) -> Hand {
    let pct = |k: usize| p.f(k) / 100.0;
    let mut h = Hand::new(if p.i(5) > FLATS { &files::BASS_GROWL } else { &files::BASS_FLAT }, Way::Struck).rubbed(&files::BASS_NOISES, 4.0 * pct(11));
    let (pickup, body, mute, decay, damp, pluck) = (pct(1), pct(2), pct(4), pct(7), pct(8), pct(9));
    h.wood = if body < 0.55 { body / 0.55 - 1.0 } else { (body - 0.55) / 0.45 };
    h.long = 9.0 * (decay - 0.5).max(0.0);
    // Both as loud as the bass that is made here; the one that growls was recorded further away.
    h.loud = if p.i(5) > FLATS { 6.8 } else { 5.4 };
    let s = &mut h.string;
    (s.touch, s.release, s.tune, s.wheel_vibrato, s.vibrato_hz) = (pct(13), (p.f(14) * 0.001).max(0.02), p.f(15), pct(17), p.f(19));
    (s.punch, s.bright) = (0.9 * (pluck - 0.5), 0.8 * (pickup - 0.55) + 0.8 * (0.45 - damp) + 0.3 * (pluck - 0.5) - 0.7 * mute);
    // Let ring, or stopped by a palm.
    let ring = if decay < 0.5 { 0.12 + 7.0 * (2.0 * decay).powi(2) } else { f32::INFINITY };
    s.ring = if mute > 0.01 { ring.min(1.6 * (0.11f32 / 1.6).powf(mute)) } else { ring };
    h
}

#[inline]
fn hash_bi(seed: u32, salt: u32) -> f32 {
    let mut x = seed.wrapping_add(salt.wrapping_mul(0x9e37_79b9)) ^ 0x5bd1_e995;
    x ^= x >> 15;
    x = x.wrapping_mul(0x85eb_ca6b);
    x ^= x >> 13;
    x = x.wrapping_mul(0xc2b2_ae35);
    x ^= x >> 16;
    (x as f32 / u32::MAX as f32) * 2.0 - 1.0
}

// ---------------------------------------------------------------------------------------------------------------
// Voice

/// One plucked electric-bass string with its pickups and body. Preallocates its waveguide in `new`.
pub struct BassVoice {
    rate: f32,
    active: bool,
    ks: KarplusStrong,
    pickup_line: DelayLine,
    body: [Svf; 4],
    body_params: [SvfParams; 4],
    body_gain: [f32; 4],
    body_mix: f32,
    rng: Rng,
    svf_click: Svf,
    click_params: SvfParams,
    click_hz: f32,
    click_gain: f32,
    click_env: f32,
    click_decay: f32,
    // string pitch
    key: u8,
    tune: f32,
    base_hz: f32,
    freq_cur: f32,
    freq_coeff: f32,
    retune: u32,
    snap_env: f32,
    snap_coeff: f32,
    snap_depth: f32,
    lfo_phase: f32,
    // Deterministic plucked-string excitation (one period of decaying harmonics).
    exc_len: u32,
    exc_pos: u32,
    exc_amp: f32,
    exc_w: [f32; 8],
    // pickup / output
    w_bridge: f32,
    w_neck: f32,
    pan_bridge: (f32, f32),
    pan_neck: (f32, f32),
    neck_lp: f32,
    neck_lp_coeff: f32,
    level: f32,
    // life
    age: f32,
    max_age: f32,
    quiet_frames: u32,
    stopping: bool,
    rel_env: f32,
    rel_coeff: f32,
    /// A recorded string, and whether it is the one that sounds.
    real: Taken,
    taken: bool,
}

impl Voice for BassVoice {
    type Patch = BassPatch;

    fn new(rate: f32) -> Self {
        let mut ks = KarplusStrong::new(rate);
        ks.set_body_mix(0.0);
        BassVoice {
            rate,
            active: false,
            ks,
            pickup_line: DelayLine::from_ms(rate, 30.0),
            body: std::array::from_fn(|_| Svf::new()),
            body_params: [SvfParams::default(); 4],
            body_gain: [0.0; 4],
            body_mix: 0.0,
            rng: Rng::new(1),
            svf_click: Svf::new(),
            click_params: SvfParams::new(rate, 2200.0, 0.8),
            click_hz: 2200.0,
            click_gain: 0.0,
            click_env: 0.0,
            click_decay: 0.99,
            key: 60,
            tune: 0.0,
            base_hz: 261.6,
            freq_cur: 261.6,
            freq_coeff: 0.001,
            retune: 0,
            snap_env: 0.0,
            snap_coeff: 0.99,
            snap_depth: 0.0,
            lfo_phase: 0.0,
            exc_len: 0,
            exc_pos: 0,
            exc_amp: 0.0,
            exc_w: [0.0; 8],
            w_bridge: 0.55,
            w_neck: 0.45,
            pan_bridge: (0.7071, 0.7071),
            pan_neck: (0.7071, 0.7071),
            neck_lp: 0.0,
            neck_lp_coeff: 0.2,
            level: 0.0,
            age: 0.0,
            max_age: 4.0,
            quiet_frames: 0,
            stopping: false,
            rel_env: 1.0,
            rel_coeff: 0.999,
            real: Taken::new(rate),
            taken: false,
        }
    }

    fn start(&mut self, note: &Note, patch: &BassPatch, how: Start) {
        let before = std::mem::replace(&mut self.taken, patch.artic >= FLATS);
        if self.taken {
            self.real.start(note, &patch.hand, if before { how } else { Start::New });
            self.active = true;
            return;
        }
        let v = note.velocity.clamp(0.0, 1.0);
        let vel_sens = patch.vel_sens.clamp(0.0, 1.0);
        let mute = patch.mute.clamp(0.0, 1.0);
        let pluckness = patch.pluck.clamp(0.0, 1.0);
        let damp = patch.damp.clamp(0.0, 1.0);

        // Articulation character: brightness, pick position, decay, level, click, pitch snap.
        let (art_bright, art_pick, art_decay, art_level, art_click, art_snap, art_noise) = match patch.artic {
            1 => (0.80, 0.13, 0.82, 0.66, 0.22, 0.0, 0.50),
            2 => (0.94, 0.085, 0.68, 0.80, 0.42, 0.10, 0.62),
            _ => (0.55, 0.24, 1.00, 0.58, 0.10, 0.0, 0.40),
        };

        // Round-robin micro-variation and global tuning.
        let h = hash_bi(note.seed, 7);
        self.tune = patch.tune + 0.025 * h;
        self.key = note.key;

        // Loop brightness: articulation × damping × velocity × palm mute.
        let bright = (art_bright * (1.0 - 0.58 * damp)
            + 0.18 * (v - 0.5) * (0.4 + 0.6 * vel_sens)
            + 0.12 * (pluckness - 0.5))
            * (1.0 - 0.70 * mute);
        let bright = bright.clamp(0.06, 0.96);

        // T60: decay parameter × articulation × palm mute.
        let base_t60 = 0.55 + 3.10 * patch.decay.clamp(0.0, 1.0);
        let t60 = (base_t60 * art_decay * (1.0 - 0.80 * mute)).clamp(0.05, 8.0);

        // Pluck position along the string (comb nulls at harmonics k/pick).
        let pick_pos = (art_pick * (1.30 - 0.60 * pluckness) + 0.05 * (1.0 - v)).clamp(0.03, 0.45);

        // Configure and excite the waveguide.
        self.ks.reset();
        let seed = (u64::from(note.seed).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0xba55_0f2d_u64 ^ u64::from(note.key)).wrapping_mul(0x2545_f491_4f6c_dd1d) | 1;
        self.ks.set_seed(seed);
        self.ks.set_brightness(bright);
        self.ks.set_decay(t60);
        self.ks.set_pick_position(pick_pos);
        self.ks.set_body_mix(0.0);
        self.ks.set_output_gain(1.0);
        self.base_hz = aquila_synths::player::hertz(note.pitch + self.tune);
        self.snap_depth = art_snap * (0.5 + 0.7 * v);
        self.snap_env = 1.0;
        self.snap_coeff = (-1.0 / (0.018 * self.rate)).exp();
        self.lfo_phase = 0.0;
        let start_hz = (self.base_hz * (self.snap_depth / 12.0).exp2()).clamp(20.0, 0.45 * self.rate);
        self.ks.set_frequency(start_hz);
        self.freq_cur = start_hz;
        self.freq_coeff = 1.0 - (-1.0 / (0.014 * self.rate)).exp();
        self.retune = 0;
        let pluck_vel = ((0.35 + 0.85 * v) * art_level).clamp(0.0, 1.9);
        // A short noise burst adds the pluck/pick/finger noise; the body of the string motion is
        // the deterministic one-period harmonic excitation injected below (fundamental-weighted,
        // with the spectral tilt of a plucked string at `pick_pos`).
        self.ks.pluck(pluck_vel * art_noise);
        let f_start = start_hz.max(20.0);
        self.exc_len = (self.rate / f_start).round().clamp(8.0, 8000.0) as u32;
        self.exc_pos = 0;
        self.exc_amp = pluck_vel * 1.05;
        let mut sum_abs = 0.0f32;
        for n in 0..8usize {
            let h = (n + 1) as f32;
            let w = if h * f_start < 0.42 * self.rate {
                (h * std::f32::consts::PI * pick_pos).sin().abs() / h.powf(1.25)
            } else {
                0.0
            };
            self.exc_w[n] = w;
            sum_abs += w;
        }
        if sum_abs > 1e-6 {
            for w in &mut self.exc_w {
                *w /= sum_abs;
            }
        }

        // Pickups: bridge/neck blend and stereo spread.
        let bridge = patch.pickup.clamp(0.0, 1.0);
        self.w_bridge = bridge;
        self.w_neck = 1.0 - bridge;
        let spread = patch.width.clamp(0.0, 1.0) * 0.65;
        self.pan_bridge = equal_power_pan(spread);
        self.pan_neck = equal_power_pan(-spread);
        self.neck_lp = 0.0;
        self.neck_lp_coeff = 1.0 - (-TAU * 2600.0 / self.rate).exp();

        // Body resonators: four low modes, Q set by Resonance.
        let q = 1.0 + 3.2 * patch.res.clamp(0.0, 1.0);
        for m in 0..4 {
            self.body[m].reset();
            self.body_params[m] = SvfParams::new(self.rate, BODY_HZ[m], q);
            self.body_gain[m] = BODY_GAIN[m] / q;
        }
        self.body_mix = patch.body.clamp(0.0, 1.0) * 0.85;

        // Finger / pick / slap noise click.
        self.click_gain = art_click * (0.35 + 0.85 * v) * (0.25 + 0.75 * patch.noise.clamp(0.0, 1.0)) * VOICE_GAIN;
        self.click_hz = 1700.0 + 1500.0 * v + 400.0 * patch.noise;
        self.svf_click.reset();
        self.click_params = SvfParams::new(self.rate, self.click_hz, 0.8);
        self.click_decay = (-6.907_755 / (0.007 * self.rate)).exp();
        self.click_env = if self.click_gain > 0.0 { 1.0 } else { 0.0 };
        self.rng.reseed(seed ^ 0x51a7_0f2d);

        // Output level / velocity and release envelope.
        let level_exp = 1.25 - 0.70 * vel_sens;
        self.level = VOICE_GAIN * (0.35 + 0.65 * v.powf(level_exp));
        self.age = 0.0;
        self.max_age = (t60 * 1.7 + 0.6).clamp(0.8, 7.5);
        self.quiet_frames = 0;
        self.stopping = false;
        self.rel_env = 1.0;
        self.rel_coeff = (-1.0 / (patch.release_s.max(0.005) * self.rate)).exp();
        self.active = true;
    }

    fn stop(&mut self, note: &Note, patch: &BassPatch) {
        if self.taken { self.real.stop(note, &patch.hand); }
        self.stopping = true;
    }

    fn render(&mut self, note: &Note, patch: &BassPatch, left: &mut [f32], right: &mut [f32]) -> bool {
        if !self.active {
            return false;
        }
        let frames = left.len().min(right.len());
        if frames == 0 {
            return true;
        }
        if self.taken {
            self.active = self.real.render(note, &patch.hand, left, right);
            return self.active;
        }
        let dt = 1.0 / self.rate;
        let wheel = note.wheel.clamp(0.0, 1.0);
        let wheel_vib = patch.wheel_vib.clamp(0.0, 1.0);
        let lfo_rate = patch.lfo_rate.clamp(0.05, 20.0);

        self.base_hz = aquila_synths::player::hertz(note.pitch + self.tune);
        let mut last_set = self.freq_cur;
        let mut block_peak = 0.0f32;
        for i in 0..frames {
            self.age += dt;
            self.snap_env *= self.snap_coeff;
            // Vibrato on the string tension, only with the mod wheel.
            let vib_cents = wheel_vib * wheel * 32.0 * self.lfo_phase_sin();
            self.lfo_phase += TAU * lfo_rate * dt;
            if self.lfo_phase >= TAU {
                self.lfo_phase -= TAU;
            }
            let snap_st = self.snap_depth * self.snap_env;
            let target = self.base_hz * ((snap_st + vib_cents / 100.0) / 12.0).exp2();
            self.freq_cur += self.freq_coeff * (target - self.freq_cur);
            if (self.freq_cur - last_set).abs() > last_set * 0.0008 || self.retune >= 128 {
                self.ks.set_frequency(self.freq_cur);
                last_set = self.freq_cur;
                self.retune = 0;
            } else {
                self.retune += 1;
            }

            // Waveguide string at the bridge: one period of plucked-string modal shape plus the
            // recirculating loop (the noise burst from `pluck` rides on top as finger/pick noise).
            let exc = if self.exc_pos < self.exc_len {
                let t = self.exc_pos as f32 / self.exc_len as f32;
                let ph = TAU * t;
                let mut e = 0.0f32;
                for n in 0..8usize {
                    let w = self.exc_w[n];
                    if w > 0.0 {
                        e += w * (ph * (n + 1) as f32).sin();
                    }
                }
                self.exc_pos += 1;
                e * self.exc_amp
            } else {
                0.0
            };
            let s = self.ks.process(exc);
            self.pickup_line.write(s);
            let period = self.rate / self.freq_cur.max(20.0);
            let tap_bridge = self.pickup_line.read_linear(PICK_BRIDGE * period);
            let tap_neck = self.pickup_line.read_linear(PICK_NECK * period);
            let pb = (s - tap_bridge) * 0.58;
            let mut pn = s - tap_neck;
            self.neck_lp += self.neck_lp_coeff * (pn - self.neck_lp);
            pn = self.neck_lp * 0.58 * 1.15;

            let mut l = pb * self.pan_bridge.0 * self.w_bridge + pn * self.pan_neck.0 * self.w_neck;
            let mut r = pb * self.pan_bridge.1 * self.w_bridge + pn * self.pan_neck.1 * self.w_neck;

            // Four-mode body resonator bank driven by the pickup mix.
            if self.body_mix > 0.0 {
                let bin = 0.5 * (l + r) * 1.25;
                let mut bout = 0.0f32;
                for m in 0..4 {
                    let o = self.body[m].process_with(bin, &self.body_params[m]);
                    bout += o.band * self.body_gain[m];
                }
                bout *= self.body_mix;
                l += bout * 0.7071;
                r += bout * 0.7071;
            }

            // Finger/pick/slap noise click.
            if self.click_gain > 0.0 && self.click_env > 1e-7 {
                let white = self.rng.next_bipolar();
                let o = self.svf_click.process_with(white, &self.click_params);
                let c = o.high * self.click_env * self.click_gain * 0.22;
                l += c * 0.7071;
                r += c * 0.7071;
                self.click_env *= self.click_decay;
            } else {
                self.click_env = 0.0;
            }

            // Release envelope (note-off without pedal, or after pedal up).
            let rel = if self.stopping {
                self.rel_env *= self.rel_coeff;
                self.rel_env
            } else {
                1.0
            };
            let g = self.level * rel;
            l *= g;
            r *= g;
            let l = flush(soft_limit(l, 3.2, 6.5));
            let r = flush(soft_limit(r, 3.2, 6.5));
            left[i] += l;
            right[i] += r;
            let a = l.abs().max(r.abs());
            if a > block_peak {
                block_peak = a;
            }
        }
        if block_peak < 1e-7 {
            self.quiet_frames += frames as u32;
        } else {
            self.quiet_frames = 0;
        }
        if (self.stopping && self.rel_env < 1e-4)
            || self.age > self.max_age
            || self.quiet_frames as f32 > 0.06 * self.rate
        {
            self.active = false;
        }
        self.active
    }
}

impl BassVoice {
    // The LFO phase lives in a helper field so the render loop can stay a plain flat block.
    #[inline]
    fn lfo_phase_sin(&self) -> f32 {
        self.lfo_phase.sin()
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Bus

/// What this instrument needs to stand at the suite's level (`aq_suite::finish`).
const TRIM_DB: f32 = -20.0;

/// AQ Electric Bass: 24-voice waveguide bass plus DI/Amp bus.
pub struct BassDsp {
    /// The suite's last stage.
    finish: aq_suite::finish::Finish,
    player: Player<BassVoice>,
    patch: BassPatch,
    // Transient shaper envelopes (Punch).
    punch_fast_l: f32,
    punch_fast_r: f32,
    punch_slow_l: f32,
    punch_slow_r: f32,
    punch_fast_coeff: f32,
    punch_slow_coeff: f32,
    // Tone / DI / Amp chain.
    tilt_l: TiltEq,
    tilt_r: TiltEq,
    sub_l: TptBiquad,
    sub_r: TptBiquad,
    drive_l: Waveshaper,
    drive_r: Waveshaper,
    amp_hp_l: TptBiquad,
    amp_hp_r: TptBiquad,
    amp_mid_l: TptBiquad,
    amp_mid_r: TptBiquad,
    amp_lp_l: TptBiquad,
    amp_lp_r: TptBiquad,
    air_l: TptBiquad,
    air_r: TptBiquad,
    comp: Compressor,
    space: Room,
    // Smoothers.
    sm_punch: Smoother,
    sm_tone: Smoother,
    sm_wheel_tone: Smoother,
    sm_sub: Smoother,
    sm_drive: Smoother,
    sm_voicing: Smoother,
    sm_air: Smoother,
    sm_comp: Smoother,
    sm_space: Smoother,
    sm_level: Smoother,
    fresh: bool,
    tail_peak: f32,
    /// Whether it has had its first settings: they come before the sound runs, where waiting for recordings is allowed.
    prepared: bool,
}

impl BassDsp {
    fn configure_bus(&mut self) {
        let p = &self.patch;
        let wheel = self.player.wheel().clamp(0.0, 1.0);
        let tilt_db = (self.sm_tone.value() * 10.0 + self.sm_wheel_tone.value() * p.wheel_tone * wheel * 9.0).clamp(-24.0, 24.0);
        self.tilt_l.set(1100.0, tilt_db);
        self.tilt_r.set(1100.0, tilt_db);
        let sub_db = self.sm_sub.value() * 8.5;
        self.sub_l.set_freq_gain(75.0, 0.707, sub_db);
        self.sub_r.set_freq_gain(75.0, 0.707, sub_db);
        let drive_db = self.sm_drive.value() * 24.0;
        self.drive_l.set_drive_db(drive_db);
        self.drive_r.set_drive_db(drive_db);
        let air_db = self.sm_air.value() * 9.0;
        self.air_l.set_freq_gain(4200.0, 0.707, air_db);
        self.air_r.set_freq_gain(4200.0, 0.707, air_db);
    }
}

impl AqSynth for BassDsp {
    type Voice = BassVoice;
    type Picture = ();

    fn new(rate: f32) -> Self {
        let starts: [i32; PARAMS.len()] = std::array::from_fn(|k| PARAMS[k].start);
        let patch = patch_from(&starts);
        let mut player = Player::new(rate, MOST_VOICES);
        player.mode = aquila_synths::Mode::Poly;
        player.glide = 0.0;
        player.bends = 2.0;
        let comp = Compressor::new(
            rate,
            CompressorParams {
                threshold_db: -10.0,
                ratio: 5.0,
                attack_ms: 0.5,
                release_ms: 100.0,
                knee_db: 4.0,
                makeup_db: 1.0,
                lookahead_ms: 0.0,
                detector: DetectorKind::Peak,
                rms_ms: 10.0,
                stereo_link: true,
                sidechain_hpf_hz: 0.0,
            },
        );
        let mut space = Room::new(rate);
        space.set(0.80, 24.0, 4200.0, 0.65);
        space.set_predelay_ms(9.0);
        BassDsp {
            finish: aq_suite::finish::Finish::new(rate, TRIM_DB),
            player,
            patch: patch.clone(),
            punch_fast_l: 0.0,
            punch_fast_r: 0.0,
            punch_slow_l: 0.0,
            punch_slow_r: 0.0,
            punch_fast_coeff: 1.0 - (-1.0 / (0.0006 * rate)).exp(),
            punch_slow_coeff: 1.0 - (-1.0 / (0.120 * rate)).exp(),
            tilt_l: TiltEq::new(rate, 1100.0, 0.0),
            tilt_r: TiltEq::new(rate, 1100.0, 0.0),
            sub_l: TptBiquad::low_shelf(rate, 75.0, 0.0),
            sub_r: TptBiquad::low_shelf(rate, 75.0, 0.0),
            drive_l: Waveshaper::tanh(),
            drive_r: Waveshaper::tanh(),
            amp_hp_l: TptBiquad::high_pass(rate, 55.0, 0.707),
            amp_hp_r: TptBiquad::high_pass(rate, 55.0, 0.707),
            amp_mid_l: TptBiquad::peak(rate, 850.0, 0.9, 3.5),
            amp_mid_r: TptBiquad::peak(rate, 850.0, 0.9, 3.5),
            amp_lp_l: TptBiquad::low_pass(rate, 4500.0, 0.707),
            amp_lp_r: TptBiquad::low_pass(rate, 4500.0, 0.707),
            air_l: TptBiquad::high_shelf(rate, 4200.0, 0.0),
            air_r: TptBiquad::high_shelf(rate, 4200.0, 0.0),
            comp,
            space,
            sm_punch: Smoother::one_pole(rate, 12.0, patch.punch),
            sm_tone: Smoother::one_pole(rate, 12.0, patch.tone),
            sm_wheel_tone: Smoother::one_pole(rate, 12.0, patch.wheel_tone),
            sm_sub: Smoother::one_pole(rate, 12.0, patch.sub),
            sm_drive: Smoother::one_pole(rate, 12.0, patch.drive),
            sm_voicing: Smoother::one_pole(rate, 12.0, if patch.voicing != 0 { 1.0 } else { 0.0 }),
            sm_air: Smoother::one_pole(rate, 12.0, patch.air),
            sm_comp: Smoother::one_pole(rate, 12.0, patch.comp),
            sm_space: Smoother::one_pole(rate, 12.0, patch.space),
            sm_level: Smoother::one_pole(rate, 12.0, 10f32.powf(patch.output_db / 20.0)),
            fresh: true,
            tail_peak: 0.0,
            prepared: false,
        }
    }

    fn reset(&mut self) {
        self.finish.reset();
        self.player.reset();
        self.player.glide = self.patch.glide_s.max(0.0);
        self.player.bends = self.patch.bend_st.clamp(0.0, 12.0);
        self.punch_fast_l = 0.0;
        self.punch_fast_r = 0.0;
        self.punch_slow_l = 0.0;
        self.punch_slow_r = 0.0;
        self.tilt_l.reset();
        self.tilt_r.reset();
        self.sub_l.reset();
        self.sub_r.reset();
        self.amp_hp_l.reset();
        self.amp_hp_r.reset();
        self.amp_mid_l.reset();
        self.amp_mid_r.reset();
        self.amp_lp_l.reset();
        self.amp_lp_r.reset();
        self.air_l.reset();
        self.air_r.reset();
        self.comp.reset();
        self.space.reset();
        self.tail_peak = 0.0;
        self.fresh = true;
    }

    fn set(&mut self, steps: &[i32], _song: &Song) {
        let starts: [i32; PARAMS.len()] = std::array::from_fn(|k| PARAMS[k].start);
        let s = if steps.len() >= PARAMS.len() { steps } else { &starts };
        let mut next = patch_from(s);
        // Recordings that are not there yet are on their way; until they are, the strings that were there go on.
        if next.artic >= FLATS && !next.hand.fetch(&self.patch.hand, !self.prepared) && self.prepared {
            (next.artic, next.hand) = (self.patch.artic, self.patch.hand.clone());
        }
        self.prepared = true;
        self.patch = next;
        let p = &self.patch;
        // Player-level performance settings: bend range and glide time.
        self.player.bends = p.bend_st.clamp(0.0, 12.0);
        self.player.glide = p.glide_s.max(0.0);
        self.sm_punch.set_target(p.punch);
        self.sm_tone.set_target(p.tone);
        self.sm_wheel_tone.set_target(p.wheel_tone);
        self.sm_sub.set_target(p.sub);
        self.sm_drive.set_target(p.drive);
        self.sm_voicing.set_target(if p.voicing != 0 { 1.0 } else { 0.0 });
        self.sm_air.set_target(p.air);
        self.sm_comp.set_target(p.comp);
        self.sm_space.set_target(p.space);
        self.sm_level.set_target(10f32.powf(p.output_db / 20.0));
    }

    fn player(&mut self) -> (&mut Player<Self::Voice>, &BassPatch) {
        (&mut self.player, &self.patch)
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        left.fill(0.0);
        right.fill(0.0);
        self.player.render(&self.patch, left, right);

        if self.fresh {
            self.fresh = false;
            self.sm_punch.jump(self.patch.punch);
            self.sm_tone.jump(self.patch.tone);
            self.sm_wheel_tone.jump(self.patch.wheel_tone);
            self.sm_sub.jump(self.patch.sub);
            self.sm_drive.jump(self.patch.drive);
            self.sm_voicing.jump(if self.patch.voicing != 0 { 1.0 } else { 0.0 });
            self.sm_air.jump(self.patch.air);
            self.sm_comp.jump(self.patch.comp);
            self.sm_space.jump(self.patch.space);
            self.sm_level.jump(10f32.powf(self.patch.output_db / 20.0));
        }
        self.configure_bus();

        let frames = left.len().min(right.len());
        let mut block_peak = 0.0f32;
        for i in 0..frames {
            let in_l = left[i];
            let in_r = right[i];

            // Punch: transient shaper driven by fast vs slow level envelopes.
            let p = self.sm_punch.next_value();
            self.punch_fast_l += self.punch_fast_coeff * (in_l.abs() - self.punch_fast_l);
            self.punch_slow_l += self.punch_slow_coeff * (in_l.abs() - self.punch_slow_l);
            self.punch_fast_r += self.punch_fast_coeff * (in_r.abs() - self.punch_fast_r);
            self.punch_slow_r += self.punch_slow_coeff * (in_r.abs() - self.punch_slow_r);
            let gl = (1.0 + p * 2.4 * ((self.punch_fast_l - self.punch_slow_l) / (self.punch_slow_l + 0.008)).clamp(-0.75, 1.0)).clamp(0.10, 3.0);
            let gr = (1.0 + p * 2.4 * ((self.punch_fast_r - self.punch_slow_r) / (self.punch_slow_r + 0.008)).clamp(-0.75, 1.0)).clamp(0.10, 3.0);
            let mut l = in_l * gl;
            let mut r = in_r * gr;

            // Tone tilt, sub shelf.
            l = self.tilt_l.process(l);
            r = self.tilt_r.process(r);
            l = self.sub_l.process(l);
            r = self.sub_r.process(r);
            let _ = self.sm_tone.next_value();
            let _ = self.sm_wheel_tone.next_value();
            let _ = self.sm_sub.next_value();

            // Drive stage, then DI or Amp/Cab voicing.
            let di_l = self.drive_l.process(l);
            let di_r = self.drive_r.process(r);
            let _ = self.sm_drive.next_value();
            let amp_l = self.amp_lp_l.process(self.amp_mid_l.process(self.amp_hp_l.process(di_l)));
            let amp_r = self.amp_lp_r.process(self.amp_mid_r.process(self.amp_hp_r.process(di_r)));
            let v = self.sm_voicing.next_value();
            l = di_l + (amp_l - di_l) * v;
            r = di_r + (amp_r - di_r) * v;

            // Presence shelf.
            l = self.air_l.process(l);
            r = self.air_r.process(r);
            let _ = self.sm_air.next_value();

            // Parallel compression.
            let (cl, cr) = self.comp.process_stereo(l, r);
            let c = self.sm_comp.next_value();
            l += (cl - l) * c;
            r += (cr - r) * c;

            // Small amp room.
            let (wl, wr) = self.space.process_stereo(l, r);
            let s = self.sm_space.next_value() * 0.60;
            l += wl * s;
            r += wr * s;

            // Output level and safety limiter.
            let g = self.sm_level.next_value();
            (l, r) = self.finish.process(l * g, r * g);
            left[i] = l;
            right[i] = r;
            let a = l.abs().max(r.abs());
            if a > block_peak {
                block_peak = a;
            }
        }
        self.tail_peak = block_peak;
    }

    fn ringing(&self) -> bool {
        self.tail_peak > 2e-5
    }

    fn telemetry(&self, telemetry: &dyn TelemetrySink) {
        let mut keys = [0.0; 128];
        self.player.strengths(&mut keys);
        telemetry.curve(0, &keys);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Plugin metadata

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-electric-bass";
    const VST3_ID: [u8; 16] = [0xfc, 0x71, 0x3b, 0x83, 0xf2, 0xef, 0xdc, 0x06, 0x12, 0x03, 0x01, 0xdc, 0x37, 0xc3, 0x30, 0xee];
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
    type Dsp = BassDsp;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{level_at, null_db, rms};
    use aq_suite::bench::{chord, render_instrument, TimedMidi};
    use aq_suite::core::MidiMsg;
    use aq_suite::gate1::{audit_instrument, InstProfile};

    const RATE: f32 = 48_000.0;

    const PROFILE: InstProfile = InstProfile {
        pitched: true,
        max_peak: 1.0,
        tail_s: 6.0,
        presets: (25, 40),
        min_rms: 0.0005,
        latency_48k: 0,
    };

    fn steps_with(changes: &[(&str, &str)]) -> Vec<i32> {
        // The string that is made here, unless another one is asked for.
        let mut s: Vec<i32> = PARAMS.iter().map(|p| if p.id == "artic" { 0 } else { p.start }).collect();
        for (id, text) in changes {
            let k = PARAMS.iter().position(|p| p.id == *id).unwrap_or_else(|| panic!("no param {id}"));
            s[k] = PARAMS[k].parse(text).unwrap_or_else(|| panic!("cannot parse {id}={text}"));
        }
        s
    }

    fn render(keys: &[u8], vel: f32, frames: usize, steps: &[i32], hold: usize) -> aq_suite::audit::Stereo {
        render_instrument::<BassDsp>(RATE, &PARAMS, steps, frames, 128, &chord(keys, vel, 0, hold))
    }

    fn band_energy(v: &[f32], lo: f64, hi: f64) -> f64 {
        let bins = aq_suite::audit::spectrum(v);
        let each = f64::from(RATE) / (2.0 * bins.len() as f64);
        bins.iter()
            .enumerate()
            .filter(|(k, _)| {
                let f = *k as f64 * each;
                f >= lo && f <= hi
            })
            .map(|(_, a)| a * a)
            .sum::<f64>()
            .sqrt()
    }

    #[test]
    fn spec_and_presets_are_consistent() {
        assert!(AQ.validate().is_ok(), "{:?}", AQ.validate());
        assert_eq!(PRESETS.len(), 33);
        let mut names: Vec<&str> = PRESETS.iter().map(|(n, _)| *n).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 33, "preset names must be unique");
        assert_eq!(Plugin::CLAP_ID, "com.aquila.studio.aq-electric-bass");
        assert_eq!(Plugin::VST3_ID[0], 0xfc);
    }

    #[test]
    fn gate1_electric_bass() {
        let report = audit_instrument::<BassDsp>("AQ Electric Bass", &PARAMS, PRESETS, &PROFILE);
        assert_eq!(report.preset_count, 33);
        assert!(report.note_rms > 0.002, "middle C too quiet: {}", report.note_rms);
        assert!(report.bend > 1.07, "pitch bend should move the fundamental: {}", report.bend);
        assert!(report.sustain_gain > 1.15, "pedal should hold the string: {}", report.sustain_gain);
        assert_eq!(report.latency_48k, 0);
    }

    #[test]
    fn string_tuning_and_bend_follow_equal_temperament() {
        let frames = (RATE * 0.4) as usize;
        let steps = steps_with(&[]);
        // E2 (82.4 Hz) and A4 (440 Hz) fundamentals are present.
        let e2 = render(&[40], 0.85, frames, &steps, frames - 1);
        let a4 = render(&[69], 0.85, frames, &steps, frames - 1);
        let w = (RATE * 0.04) as usize..(RATE * 0.30) as usize;
        let e_f0 = level_at(&e2.l[w.clone()], 82.41, RATE);
        let e_2 = level_at(&e2.l[w.clone()], 164.81, RATE);
        assert!(e_f0 > 0.002, "E2 fundamental missing ({e_f0:.5})");
        assert!(e_f0 > e_2 * 1.05, "fundamental should lead the octave at E2 ({e_f0:.4} vs {e_2:.4})");
        let a_f0 = level_at(&a4.l[w.clone()], 440.0, RATE);
        assert!(a_f0 > 0.002, "A4 fundamental missing ({a_f0:.5})");

        // Bend up moves energy to 489.9 Hz, bend down to 395.2 Hz.
        let bend = |value: f32| {
            render_instrument::<BassDsp>(
                RATE,
                &PARAMS,
                &steps,
                frames,
                128,
                &[
                    TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 69, velocity: 0.85 } },
                    TimedMidi { frame: 240, msg: MidiMsg::PitchBend { value } },
                ],
            )
        };
        let up = bend(0.95);
        let dn = bend(0.05);
        let w2 = (RATE * 0.08) as usize..(RATE * 0.34) as usize;
        let up_target = level_at(&up.l[w2.clone()], 489.9, RATE);
        let up_old = level_at(&up.l[w2.clone()], 440.0, RATE);
        let dn_target = level_at(&dn.l[w2.clone()], 395.2, RATE);
        let dn_old = level_at(&dn.l[w2.clone()], 440.0, RATE);
        assert!(up_target > up_old * 1.5, "bend up should retune the string: {up_target:.4} vs {up_old:.4}");
        assert!(dn_target > dn_old * 1.5, "bend down should retune the string: {dn_target:.4} vs {dn_old:.4}");

        // Kit tuning doubles the pitch over +12 semitones.
        let hi = render(&[45], 0.85, frames, &steps_with(&[("tune", "12")]), frames - 1);
        let lo = render(&[45], 0.85, frames, &steps, frames - 1);
        let w3 = (RATE * 0.04) as usize..(RATE * 0.30) as usize;
        let f_hi = level_at(&hi.l[w3.clone()], 220.0, RATE);
        let f_lo = level_at(&lo.l[w3], 110.0, RATE);
        assert!(f_hi > 0.002 && f_lo > 0.002, "octave transposition should sound ({f_hi:.4}, {f_lo:.4})");
    }

    #[test]
    fn finger_pick_and_slap_differ_in_attack_level_and_spectrum() {
        let frames = (RATE * 0.45) as usize;
        let finger = steps_with(&[("artic", "Finger")]);
        let pick = steps_with(&[("artic", "Pick")]);
        let slap = steps_with(&[("artic", "Slap")]);
        let f = render(&[40], 0.9, frames, &finger, frames - 1);
        let p = render(&[40], 0.9, frames, &pick, frames - 1);
        let s = render(&[40], 0.9, frames, &slap, frames - 1);
        assert!(null_db(&f.l, &p.l) > -12.0, "finger vs pick too similar");
        assert!(null_db(&f.l, &s.l) > -12.0, "finger vs slap too similar");
        assert!(null_db(&p.l, &s.l) > -12.0, "pick vs slap too similar");
        let onset = |v: &[f32]| {
            let peak = v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            v.iter().position(|x| x.abs() > peak * 0.5).unwrap_or(v.len()) as f32 / RATE
        };
        let hi = |v: &[f32]| band_energy(&v[..(RATE * 0.20) as usize], 700.0, 9000.0);
        let (hf, hp, hs) = (hi(&f.l), hi(&p.l), hi(&s.l));
        assert!(hp > hf * 1.15, "pick must have more upper harmonics than finger ({hp:.4} vs {hf:.4})");
        assert!(hs > hp * 1.08, "slap must be the brightest articulation ({hs:.4} vs {hp:.4})");
        assert!(s.peak() > f.peak() * 1.08, "slap must have the strongest attack peak ({:.3} vs {:.3})", s.peak(), f.peak());
        assert!(rms(&s.l) > rms(&f.l) * 0.8, "slap must keep a comparable body ({:.3} vs {:.3})", rms(&s.l), rms(&f.l));
        let (tf, tp, ts) = (onset(&f.l), onset(&p.l), onset(&s.l));
        assert!(ts <= tp + 0.002 && ts <= tf + 0.002, "slap attack should not be slower ({tf:.4}, {tp:.4}, {ts:.4})");
    }

    #[test]
    fn pickup_blend_moves_the_comb_and_pans_neck_and_bridge() {
        let frames = (RATE * 0.45) as usize;
        let neck = steps_with(&[("pickup", "0"), ("tone", "0"), ("comp", "0"), ("drive", "0"), ("space", "0")]);
        let bridge = steps_with(&[("pickup", "100"), ("tone", "0"), ("comp", "0"), ("drive", "0"), ("space", "0")]);
        let n = render(&[45], 0.9, frames, &neck, frames - 1);
        let b = render(&[45], 0.9, frames, &bridge, frames - 1);
        let tilt = |v: &[f32]| {
            band_energy(&v[..(RATE * 0.28) as usize], 1200.0, 9000.0)
                / band_energy(&v[..(RATE * 0.28) as usize], 70.0, 600.0).max(1e-9)
        };
        let hn = tilt(&n.l);
        let hb = tilt(&b.l);
        assert!(hb > hn * 1.25, "bridge pickup must be relatively brighter than neck ({hb:.4} vs {hn:.4})");
        assert!(null_db(&n.l, &b.l) > -10.0, "pickup blend must change the sound");
        // Width 0 is mono; width 80 pans the two pickups apart.
        let mono_l = steps_with(&[("width", "0"), ("space", "0"), ("comp", "0"), ("punch", "0")]);
        let wide = steps_with(&[("width", "80"), ("space", "0"), ("comp", "0"), ("punch", "0")]);
        let m = render(&[45], 0.9, frames, &mono_l, frames - 1);
        let wd = render(&[45], 0.9, frames, &wide, frames - 1);
        let side_m: f64 = m.l[..(RATE * 0.25) as usize].iter().zip(&m.r[..(RATE * 0.25) as usize]).map(|(l, r)| (f64::from(*l) - f64::from(*r)).powi(2)).sum();
        let side_w: f64 = wd.l[..(RATE * 0.25) as usize].iter().zip(&wd.r[..(RATE * 0.25) as usize]).map(|(l, r)| (f64::from(*l) - f64::from(*r)).powi(2)).sum();
        assert!(side_m < 1e-9, "width 0 must be mono ({side_m})");
        assert!(side_w > 1e-4, "width must spread neck and bridge pickups ({side_w})");
    }

    #[test]
    fn palm_mute_shortens_and_darkens_the_string() {
        let frames = (RATE * 0.9) as usize;
        let open = steps_with(&[("palm_mute", "0"), ("comp", "0"), ("space", "0")]);
        let muted = steps_with(&[("palm_mute", "80"), ("comp", "0"), ("space", "0")]);
        let o = render(&[40], 0.9, frames, &open, 6000);
        let m = render(&[40], 0.9, frames, &muted, 6000);
        let tail_o = rms(&o.l[(RATE * 0.35) as usize..(RATE * 0.75) as usize]);
        let tail_m = rms(&m.l[(RATE * 0.35) as usize..(RATE * 0.75) as usize]);
        assert!(tail_o > tail_m * 2.5, "palm mute must shorten the ring ({tail_o:.6} vs {tail_m:.6})");
        let hi_o = band_energy(&o.l[..(RATE * 0.3) as usize], 700.0, 9000.0);
        let hi_m = band_energy(&m.l[..(RATE * 0.3) as usize], 700.0, 9000.0);
        assert!(hi_o > hi_m * 1.15, "palm mute must darken the string ({hi_o:.5} vs {hi_m:.5})");
    }

    #[test]
    fn mod_wheel_and_sustain_pedal_are_real() {
        let long = (RATE * 1.0) as usize;
        let steps = steps_with(&[]);
        let w0 = render_instrument::<BassDsp>(
            RATE,
            &PARAMS,
            &steps,
            long,
            128,
            &[
                TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 40, velocity: 0.85 } },
                TimedMidi { frame: (RATE * 0.95) as usize, msg: MidiMsg::NoteOff { key: 40 } },
            ],
        );
        let w1 = render_instrument::<BassDsp>(
            RATE,
            &PARAMS,
            &steps,
            long,
            128,
            &[
                TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 40, velocity: 0.85 } },
                TimedMidi { frame: 300, msg: MidiMsg::Control { cc: 1, value: 1.0 } },
                TimedMidi { frame: (RATE * 0.95) as usize, msg: MidiMsg::NoteOff { key: 40 } },
            ],
        );
        let d = null_db(&w0.l, &w1.l).max(null_db(&w0.r, &w1.r));
        assert!(d > -30.0, "CC1 must change the bass ({d:.1} dB)");
        // With the wheel up the vibrato creates 5 Hz sidebands around the fundamental.
        let w = (RATE * 0.12) as usize..(RATE * 0.82) as usize;
        let carrier = level_at(&w0.l[w.clone()], 82.41, RATE);
        let side0 = level_at(&w0.l[w.clone()], 82.41 + 5.0, RATE);
        let side1 = level_at(&w1.l[w.clone()], 82.41 + 5.0, RATE);
        assert!(carrier > 1e-3);
        assert!(side1 > side0 * 1.5, "CC1 vibrato should create a 5 Hz sideband around the fundamental ({side1:.5} vs {side0:.5})");
        let frames = (RATE * 0.5) as usize;

        // Sustain pedal holds a released note; without it the note releases quickly.
        let ev_no = chord(&[40], 0.9, 0, (RATE * 0.12) as usize);
        let ev_ped = [
            TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 40, velocity: 0.9 } },
            TimedMidi { frame: 100, msg: MidiMsg::Control { cc: 64, value: 1.0 } },
            TimedMidi { frame: (RATE * 0.12) as usize, msg: MidiMsg::NoteOff { key: 40 } },
            TimedMidi { frame: (RATE * 0.38) as usize, msg: MidiMsg::Control { cc: 64, value: 0.0 } },
        ];
        let no = render_instrument::<BassDsp>(RATE, &PARAMS, &steps, frames, 128, &ev_no);
        let ped = render_instrument::<BassDsp>(RATE, &PARAMS, &steps, frames, 128, &ev_ped);
        let a0 = (RATE * 0.18) as usize;
        let a1 = (RATE * 0.32) as usize;
        let r_no = rms(&no.l[a0..a1]);
        let r_ped = rms(&ped.l[a0..a1]);
        assert!(r_ped > r_no * 1.5 && r_ped > 1e-4, "pedal should hold the note: {r_ped:.5} vs {r_no:.5}");
    }

    #[test]
    fn di_amp_drive_and_fx_are_measurable() {
        let frames = (RATE * 0.5) as usize;
        let di = render(&[45], 0.9, frames, &steps_with(&[("comp", "0"), ("space", "0"), ("punch", "0"), ("air", "0"), ("sub", "0"), ("voicing", "DI"), ("drive", "20")]), frames - 1);
        let amp = render(&[45], 0.9, frames, &steps_with(&[("comp", "0"), ("space", "0"), ("punch", "0"), ("air", "0"), ("sub", "0"), ("voicing", "Amp"), ("drive", "20")]), frames - 1);
        let hi_di = band_energy(&di.l[..(RATE * 0.25) as usize], 2800.0, 9000.0);
        let hi_amp = band_energy(&amp.l[..(RATE * 0.25) as usize], 2800.0, 9000.0);
        assert!(hi_amp < hi_di * 0.8, "Amp cabinet must roll off the extreme highs ({hi_amp:.5} vs {hi_di:.5})");
        assert!(null_db(&di.l, &amp.l) > -8.0, "DI and Amp must sound different");

        let clean = render(&[45], 0.9, frames, &steps_with(&[("comp", "0"), ("space", "0"), ("punch", "0"), ("air", "0"), ("drive", "0")]), frames - 1);
        let driven = render(&[45], 0.9, frames, &steps_with(&[("comp", "0"), ("space", "0"), ("punch", "0"), ("air", "0"), ("drive", "100")]), frames - 1);
        assert!(null_db(&clean.l, &driven.l) > -5.0, "drive must distort the string");
        assert!(driven.peak() < 2.0, "drive output must stay bounded: {}", driven.peak());
        assert!(rms(&driven.l) > rms(&clean.l) * 1.05, "driven bass should be louder/denser");

        // Body resonance, sub shelf and air shelf shape the spectrum.
        let no_body = render(&[45], 0.9, frames, &steps_with(&[("body", "0"), ("comp", "0"), ("space", "0")]), frames - 1);
        let body = render(&[45], 0.9, frames, &steps_with(&[("body", "100"), ("comp", "0"), ("space", "0")]), frames - 1);
        let low_no = band_energy(&no_body.l[..(RATE * 0.25) as usize], 70.0, 280.0);
        let low_body = band_energy(&body.l[..(RATE * 0.25) as usize], 70.0, 280.0);
        assert!(low_body > low_no * 1.1, "body resonators should enrich the low-mids ({low_body:.5} vs {low_no:.5})");
        let sub_off = render(&[45], 0.9, frames, &steps_with(&[("sub", "0"), ("comp", "0"), ("space", "0")]), frames - 1);
        let sub_on = render(&[45], 0.9, frames, &steps_with(&[("sub", "100"), ("comp", "0"), ("space", "0")]), frames - 1);
        let low_off = band_energy(&sub_off.l[..(RATE * 0.25) as usize], 40.0, 120.0);
        let low_on = band_energy(&sub_on.l[..(RATE * 0.25) as usize], 40.0, 120.0);
        assert!(low_on > low_off * 1.15, "sub shelf should lift the low end ({low_on:.5} vs {low_off:.5})");
        let air_off = render(&[45], 0.9, frames, &steps_with(&[("air", "0"), ("comp", "0"), ("space", "0")]), frames - 1);
        let air_on = render(&[45], 0.9, frames, &steps_with(&[("air", "100"), ("comp", "0"), ("space", "0")]), frames - 1);
        let high_off = band_energy(&air_off.l[..(RATE * 0.25) as usize], 2500.0, 9000.0);
        let high_on = band_energy(&air_on.l[..(RATE * 0.25) as usize], 2500.0, 9000.0);
        assert!(high_on > high_off * 1.15, "air shelf should add presence ({high_on:.5} vs {high_off:.5})");

        // Resonance changes the body Q; Punch changes the transient shape.
        let res_lo = render(&[45], 0.9, frames, &steps_with(&[("body", "100"), ("res", "0"), ("comp", "0"), ("space", "0")]), frames - 1);
        let res_hi = render(&[45], 0.9, frames, &steps_with(&[("body", "100"), ("res", "100"), ("comp", "0"), ("space", "0")]), frames - 1);
        assert!(null_db(&res_lo.l, &res_hi.l) > -25.0, "Resonance must change the body response");
        let punch_off = render(&[45], 0.9, frames, &steps_with(&[("punch", "0"), ("comp", "0"), ("space", "0")]), frames - 1);
        let punch_on = render(&[45], 0.9, frames, &steps_with(&[("punch", "100"), ("comp", "0"), ("space", "0")]), frames - 1);
        let head = (RATE * 0.08) as usize;
        let punch_diff = null_db(&punch_off.l[..head], &punch_on.l[..head]);
        assert!(punch_diff > -12.0, "Punch must change the transient (first 80 ms: {punch_diff:.1} dB)");
        assert!(punch_on.peak() > punch_off.peak() * 1.02, "Punch should emphasise the attack ({:.3} vs {:.3})", punch_on.peak(), punch_off.peak());
    }

    #[test]
    fn glide_slides_between_notes_and_space_and_comp_are_real() {
        let frames = (RATE * 0.8) as usize;
        let play = |steps: &[i32]| {
            render_instrument::<BassDsp>(
                RATE,
                &PARAMS,
                steps,
                frames,
                128,
                &[
                    TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 40, velocity: 0.85 } },
                    TimedMidi { frame: 5760, msg: MidiMsg::NoteOff { key: 40 } },
                    TimedMidi { frame: 12000, msg: MidiMsg::NoteOn { key: 43, velocity: 0.85 } },
                    TimedMidi { frame: 30000, msg: MidiMsg::NoteOff { key: 43 } },
                ],
            )
        };
        let direct = play(&steps_with(&[("comp", "0"), ("space", "0"), ("punch", "0"), ("release", "20 ms")]));
        let slided = play(&steps_with(&[("comp", "0"), ("space", "0"), ("punch", "0"), ("release", "20 ms"), ("glide", "60")]));
        assert!(null_db(&direct.l, &slided.l) > -10.0, "glide must change the second note");
        let w = 12000 + 240..12000 + 3600; // first 50 ms of the second note
        let f_old = 82.41;
        let f_new = 98.0;
        let old_direct = level_at(&direct.l[w.clone()], f_old, RATE);
        let old_slide = level_at(&slided.l[w.clone()], f_old, RATE);
        let new_direct = level_at(&direct.l[w.clone()], f_new, RATE);
        let new_slide = level_at(&slided.l[w.clone()], f_new, RATE);
        assert!(
            old_slide > old_direct * 1.5,
            "glide should start the second note near the previous pitch ({old_slide:.5} vs {old_direct:.5})"
        );
        assert!(
            new_direct > new_slide,
            "glide should arrive from below ({new_direct:.5} vs {new_slide:.5})"
        );

        // Space adds a real tail after release; compression lowers the crest factor.
        let dry = render(&[40], 0.9, frames, &steps_with(&[("space", "0"), ("comp", "0"), ("release", "20 ms")]), 14400);
        let wet = render(&[40], 0.9, frames, &steps_with(&[("space", "80"), ("comp", "0"), ("release", "20 ms")]), 14400);
        let w0 = (RATE * 0.42) as usize;
        let w1 = (RATE * 0.72) as usize;
        assert!(
            rms(&wet.l[w0..w1]) > rms(&dry.l[w0..w1]) * 2.0,
            "space must leave a room tail ({:.6} vs {:.6})",
            rms(&wet.l[w0..w1]),
            rms(&dry.l[w0..w1])
        );
        let nc = render(&[40], 0.9, frames, &steps_with(&[("comp", "0"), ("space", "0"), ("punch", "0")]), frames - 1);
        let c = render(&[40], 0.9, frames, &steps_with(&[("comp", "80"), ("space", "0"), ("punch", "0")]), frames - 1);
        let peak = |v: &[f32]| v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak(&c.l) < peak(&nc.l) * 0.9, "compressor must reduce peaks ({:.3} vs {:.3})", peak(&c.l), peak(&nc.l));
        assert!(null_db(&nc.l, &c.l) > -6.0, "compressor must change the signal measurably");
        let _ = frames;
    }

    #[test]
    fn screenshots_when_requested() {
        let Ok(dir) = std::env::var("AQ_SHOT_DIR") else { return; };
        let dir = std::path::Path::new(&dir).join("aq-electric-bass");
        let issues = aq_suite::shots::shots_inst::<Plugin>(&dir);
        assert!(issues.is_empty(), "layout issues: {issues:#?}");
    }

    #[test]
    fn the_strings_are_played_where_they_are_pressed() {
        for (s, fret) in [(0usize, 0u8), (1, 3), (2, 5), (3, 12)] {
            let (set, play) = aq_suite::picture::pressed::<Plugin>(act, &[], |r| {
                let n = neck(r);
                // The place that the neck itself calls this string and fret.
                let steps = |from: f32, to: f32, k: usize| from + (to - from) * k as f32 / 300.0;
                (0..=300).flat_map(|x| (0..=60).map(move |y| (x, y))).map(|(x, y)| (steps(r.x + 2.0, n.bridge - 180.0, x), r.y + (r.h - 2.0) * y as f32 / 60.0 + 1.0)).find(|(x, y)| n.at(*x, *y) == Some((s, fret))).expect("a place on the neck")
            });
            assert!(set.is_empty() && play.is_some_and(|p| p.0 == OPEN[s] + fret), "{s} {fret}: {set:?} {play:?}");
        }
    }

    #[test]
    fn every_tab_is_one_clean_row() { aq_suite::picture::every_tab::<Plugin>(); }

    #[test]
    fn the_recordings_are_there() { aq_suite::kit::players::proof(&[&files::BASS_FLAT, &files::BASS_GROWL, &files::BASS_NOISES]); }

    /// Both real basses over the whole neck: in tune, as loud as each other, stopped when the key comes up, and never twice the same.
    #[test]
    fn the_recorded_basses_are_in_tune_and_answer_the_hands() {
        use aq_suite::audit::{cents_over, exact_pitch};
        use aq_suite::kit::proof::{heard, part};
        let dry = |artic: &'static str, more: &[(&'static str, &'static str)]| { let all: Vec<_> = [("artic", artic), ("space", "0"), ("noise", "0"), ("comp", "0"), ("drive", "0"), ("punch", "0")].into_iter().chain(more.iter().copied()).collect(); steps_with(&all) };
        let mut wrong = Vec::new();
        for artic in ["Flats", "Growl"] {
            let mut louds = Vec::new();
            for key in [25u8, 28, 31, 34, 37, 40, 43, 46, 49, 52, 55, 58, 62] {
                let v = render(&[key], 0.8, 72_000, &dry(artic, &[]), 60_000);
                let hz = 440.0 * ((f64::from(key) - 69.0) / 12.0).exp2();
                let off = cents_over(exact_pitch(part(&v, 0.15, 1.1), 48_000.0, 2.0 * hz), 2.0 * hz);
                louds.push(heard(part(&v, 0.02, 0.4)));
                println!("{artic} {key}: {off:+.1} cents, {:.1} dB", louds.last().unwrap());
                if off.abs() > 14.0 { wrong.push(format!("{artic} {key}: {off:+.1} cents")); }
                if heard(part(&v, 1.42, 1.5)) > heard(part(&v, 0.9, 1.2)) - 25.0 { wrong.push(format!("{artic} {key}: still sounds")); }
            }
            let (a, b) = louds.iter().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
            if b - a > 8.0 { wrong.push(format!("{artic}: from {a:.1} to {b:.1} dB")); }
        }
        // As loud as the one that is made here, before anything is set.
        let level = |artic: &str| heard(part(&render(&[40], 0.8, 48_000, &steps_with(&[("artic", artic)]), 40_000), 0.02, 0.5));
        let (made, flat, growl) = (level("Finger"), level("Flats"), level("Growl"));
        println!("made {made:.1}, flats {flat:.1}, growl {growl:.1}");
        if (made - flat).abs() > 3.0 || (made - growl).abs() > 3.0 { wrong.push(format!("made {made:.1}, flats {flat:.1}, growl {growl:.1}")); }
        // A palm stops it, a soft touch is softer, the pickup at the bridge is brighter.
        let of = |more: &[(&'static str, &'static str)], vel: f32, from: f32, to: f32| heard(part(&render(&[33], vel, 72_000, &dry("Growl", more), 70_000), from, to));
        if of(&[("palm_mute", "90")], 0.8, 0.5, 0.8) > of(&[], 0.8, 0.5, 0.8) - 15.0 { wrong.push("the palm does not stop it".into()); }
        if of(&[], 0.25, 0.02, 0.4) > of(&[], 0.95, 0.02, 0.4) - 6.0 { wrong.push("a soft touch is as loud as a hard one".into()); }
        let high = |pickup: &'static str| { let v = render(&[33], 0.8, 48_000, &dry("Growl", &[("pickup", pickup)]), 48_000); 20.0 * (band_energy(part(&v, 0.05, 0.6), 900.0, 4_000.0) / band_energy(part(&v, 0.05, 0.6), 60.0, 300.0)).log10() };
        if high("100") < high("0") + 4.0 { wrong.push(format!("the pickups sound alike: {:.1} {:.1}", high("100"), high("0"))); }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}
