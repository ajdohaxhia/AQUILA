// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Grand Piano — a fully synthesized concert grand and intimate felt piano.
//!
//! Every note is modelled as a bank of three slightly detuned stiff strings: each string carries a set of
//! inharmonic partials `f_n = n f0 sqrt(1 + B n^2)` (Fletcher & Rossing, *The Physics of Musical Instruments*;
//! J. O. Smith III, *Physical Audio Signal Processing*, CCRMA) with a two-stage decay (fast strike transient plus
//! slow aftersound) and a velocity/ hammer dependent excitation spectrum. A short low-passed noise burst models the
//! felt/hammer contact (toolkit `HammerExcitation`), a chromatic high-Q resonator bank driven by the summed output
//! models sympathetic string/soundboard coupling, and the cabinet uses the toolkit `BodyResonator::piano` mode set.
//! The lid is a zero-delay-feedback low-pass; tone is a tilt EQ; room and hall are a multi-tap early-reflection
//! network plus an 8-line Hadamard FDN (`aq_dsp::delay`); drive is a tanh waveshaper and compression a
//! feed-forward RMS compressor (`aq_dsp::dynamics`). All filters/oscillators are `aq_dsp` primitives or original
//! modal recursions.
//!
//! Additional references (ideas/equations only, all code original Rust):
//! - N. Fletcher & T. D. Rossing, *The Physics of Musical Instruments*, 2nd ed., Springer 1998 (stiff-string
//!   inharmonicity, hammer strike position comb, two-stage decay, piano soundboard).
//! - J. O. Smith III, *Physical Audio Signal Processing* (CCRMA, online edition): modal synthesis, string
//!   dispersion, reverberation topologies.
//! - H. Bai / J. O. Smith III, modal piano synthesis and "piano string double decay" (CCRMA papers).
//! - A. Simper (Cytomic), *Linear Trapezoidal Integrated State Variable Filter* (ZDF SVF) and R. Bristow-Johnson,
//!   *Audio EQ Cookbook* (biquad/TPT designs), used inside `aq-dsp`.
//! - M. R. Schroeder (1962) all-pass diffusers; J.-M. Jot & A. Chaigne (1991) FDN topology (`aq-dsp`).
//! - J. O. Smith, *Digital Audio Resampling* (CCRMA): fractional delay interpolation in `aq-dsp`.
//!
//! No samples, impulse responses or third-party code are used. Polyphony, note stealing, pitch bend, CC1, CC64
//! sustain and the on-screen keyboard come from `aquila_synths::Player`; the module only owns the sound.

use std::f32::consts::{PI, TAU};

use aq_dsp::color::Waveshaper;
use aq_dsp::delay::{Chorus, DelayLine, Fdn8, MultiTapDelay};
use aq_dsp::dynamics::{Compressor, CompressorParams, DetectorKind};
use aq_dsp::filter::{BiquadKind, Svf, SvfParams, TiltEq, TptBiquad};
use aq_dsp::math::{flush};
use aq_dsp::physical::{partial_frequency, BodyResonator, HammerExcitation};
use aq_suite::core::{AqSynth, ParamView, TelemetrySink};
use aq_suite::presets::PresetTable;
use aq_suite::{AqInstrumentPlugin, AqPluginMeta};
use aq_ui::control::{decibels, names, percent, time};
use aq_ui::power;
use aq_suite::kit::scene::{clear, rgb};
use aq_suite::kit::{faces, scene};
use aq_ui::{AqAct, AqLayout, AqMouse, AqPaint, AqSpec, AqTab, AqTool, Param, Scale};
use os_ui::{Canvas, Rect};
use aquila_synths::{Note, Player, Song, Start, Voice};

// ---------------------------------------------------------------------------------------------------------------
// Parameters

// Easy View macros.
const P_TONE: usize = 1;
const P_ATTACK: usize = 2;
const P_RELEASE: usize = 3;
const P_SPACE: usize = 4;
const P_MOTION: usize = 5;
const P_WIDTH: usize = 6;
// Edit tab.
const P_HAMMER: usize = 7;
const P_FELT: usize = 8;
const P_LID: usize = 9;
const P_STRINGS: usize = 10;
const P_RESONANCE: usize = 11;
const P_PEDAL: usize = 12;
const P_VELOCITY: usize = 13;
const P_STRETCH: usize = 14;
const P_ROOM: usize = 15;
const P_DAMPER: usize = 16;
const P_NOISE: usize = 17;
const P_OUTPUT: usize = 18;
// Mod tab.
const P_MOD_WHEEL: usize = 19;
const P_AFTERTOUCH: usize = 20;
const P_LFO_RATE: usize = 21;
const P_LFO_DEPTH: usize = 22;
const P_VIBRATO: usize = 23;
// FX tab.
const P_CHORUS: usize = 24;
const P_DELAY: usize = 25;
const P_REVERB: usize = 26;
const P_DRIVE: usize = 27;
const P_COMP: usize = 28;

pub const PARAMS: [Param; 29] = [
    power("bypass"),
    // Easy View macros (6).
    percent("tone", "Tone", -100, 100, 0),
    // 8 ms in 1..200 ms log scale: 600 * ln(8) / ln(200) = 235.
    time("attack", "Attack", 1.0, 200.0, 235),
    // 400 ms in 50..4000 ms log scale: 600 * ln(8) / ln(80) = 285.
    time("release", "Release", 50.0, 4000.0, 285),
    percent("space", "Space", 0, 100, 28),
    percent("motion", "Motion", 0, 100, 15),
    percent("width", "Width", 0, 100, 60),
    // Edit tab (12).
    percent("hammer", "Hammer", 0, 100, 48),
    percent("felt", "Felt", 0, 100, 25),
    names("lid", "Lid", &["Closed", "Half", "Open"], 2),
    percent("strings", "Strings", 0, 100, 70),
    percent("resonance", "Resonance", 0, 100, 50),
    percent("pedal", "Pedal", 0, 100, 55),
    names("velocity", "Velocity", &["Soft", "Natural", "Bright"], 1),
    percent("stretch", "Stretch", 0, 100, 20),
    percent("room", "Room", 0, 100, 25),
    percent("damper", "Damper", 0, 100, 40),
    percent("noise", "Noise", 0, 100, 15),
    decibels("output", "Output", -18, 6, 0),
    // Mod tab (5).
    percent("mod_wheel", "Mod Wheel", 0, 100, 30),
    percent("aftertouch", "Aftertouch", 0, 100, 20),
    Param { id: "lfo_rate", name: "LFO Rate", scale: Scale::Even { min: 0.1, max: 8.0, steps: 79, digits: 1, unit: " Hz", low: "" }, start: 11 },
    percent("lfo_depth", "LFO Depth", 0, 100, 10),
    percent("vibrato", "Vibrato", 0, 100, 15),
    // FX tab (5).
    percent("chorus", "Chorus", 0, 100, 12),
    percent("delay", "Delay", 0, 100, 0),
    percent("reverb", "Reverb", 0, 100, 22),
    percent("drive", "Drive", 0, 100, 8),
    percent("comp", "Comp", 0, 100, 12),
];

const MACROS: &[&str] = &["tone", "attack", "release", "space", "motion", "width"];

const TABS: &[AqTab] = &[
    AqTab::new("Sound", &["hammer", "strings", "resonance", "pedal", "velocity", "stretch", "room", "damper", "noise"]),
    AqTab::new("Mod", &["mod_wheel", "aftertouch", "lfo_rate", "lfo_depth", "vibrato"]),
    AqTab::new("FX", &["chorus", "delay", "reverb", "drive", "comp", "output"]),
];

const LAYOUT: AqLayout = AqLayout::stage((21, 108), draw, AqTool { params: &["felt", "lid"], act });

// ------------------------------------------------------------------------------------------------- the picture

const LOWEST: usize = 21;
const KEYS: usize = 88;
/// The strings of the deepest keys are wound with copper and cross over the others.
const WOUND: usize = 26;

/// Where the strings of a key cross the height `y`.
fn place(r: Rect, k: usize, y: f32) -> f32 {
    let t = k as f32 / (KEYS - 1) as f32;
    let v = (y - r.y) / r.h;
    if k < WOUND { r.x + 30.0 + 7.3 * k as f32 + 190.0 * (1.0 - v) } else { r.x + 54.0 + (r.w - 104.0) * t + 58.0 * (1.0 - v) * (1.0 - t) }
}

/// The longest are the deepest: the bridge comes down to the right, as the case does.
fn far(r: Rect, k: usize) -> f32 { if k < WOUND { r.y + 15.0 } else { let t = (k - WOUND) as f32 / (KEYS - WOUND - 1) as f32; r.y + 12.0 + 104.0 * t.powf(1.25) } }

/// Over the strings lies a row of dampers, and below it the felt one can lower.
fn dampers(r: Rect) -> f32 { r.y + 0.66 * r.h }
fn felt_edge(r: Rect, felt: f32) -> f32 { dampers(r) + 34.0 - 24.0 * felt }

/// How far the lid comes over the strings: closed, half open, open.
fn lid_edge(r: Rect, lid: f32) -> f32 { r.y + [0.60, 0.27, 0.05][lid.round().clamp(0.0, 2.0) as usize] * r.h }

fn draw(p: &mut AqPaint) {
    let (r, tick) = (p.plot, scene::tick());
    let accent = p.ink(p.accent);
    let loud: Vec<f32> = (0..KEYS).map(|k| faces::loud(p, k + LOWEST).min(1.0)).collect();
    let (felt, lid) = (p.model.norm("felt"), p.plain("lid"));
    p.still(lid as i32, |c, r| {
        // Spruce below, and the gilded plate over it.
        scene::room(c, r, 0xb98a4c, 0x7d5225, (r.x + 0.34 * r.w, r.y - 30.0, 640.0, clear(0xffe9bd, 0.42)));
        for k in 0..27 { let x = r.x + 36.0 * k as f32 + 5.0 * (1.9 * k as f32).sin(); c.line(x, r.y, x + 46.0, r.bottom(), 1.0, clear(0x4a2a0c, 0.20)); }
        let gilt = |c: &mut Canvas, pts: &[(f32, f32)]| {
            c.fill_polygon(&pts.iter().map(|q| (q.0 + 4.0, q.1 + 8.0)).collect::<Vec<_>>(), clear(0x000000, 0.34));
            let (x0, x1) = pts.iter().fold((f32::MAX, f32::MIN), |a, q| (a.0.min(q.0), a.1.max(q.0)));
            c.fill_polygon_columns(pts, &mut |x| { let u = (x - x0) / (x1 - x0).max(1.0); rgb(0xd9ab4f).mix(rgb(0xf5dc96), (3.0 * u).sin().abs() * 0.55).mix(rgb(0x9a6d22), 0.45 * u) });
            c.polyline(pts, 1.3, clear(0xfff3c8, 0.55));
        };
        // Its broad foot with the tuning pins, its struts, and the curve where the strings end.
        gilt(c, &[(r.x - 5.0, r.bottom() - 30.0), (r.right() + 5.0, r.bottom() - 30.0), (r.right() + 5.0, r.bottom() + 6.0), (r.x - 5.0, r.bottom() + 6.0)]);
        let rim: Vec<(f32, f32)> = (WOUND..KEYS).step_by(3).map(|k| (place(r, k, far(r, k)), far(r, k) - 5.0)).collect();
        let mut curve = vec![(r.x + 190.0, r.y - 6.0)];
        curve.extend(rim.iter().copied());
        curve.extend([(r.right() + 6.0, r.y + 120.0), (r.right() + 6.0, r.y - 6.0)]);
        gilt(c, &curve);
        for (k, w) in [(WOUND + 1, 13.0), (48, 11.0), (68, 9.0)] { let (a, b) = (place(r, k, r.y), place(r, k, r.bottom())); gilt(c, &[(a - w, r.y - 4.0), (a, r.y - 4.0), (b - 2.0, r.bottom() - 24.0), (b - w - 2.0, r.bottom() - 24.0)]); }
        for (x, y) in [(0.52, 0.10), (0.64, 0.17), (0.76, 0.27), (0.87, 0.36)] { let q = (r.x + x * r.w, r.y + y * r.h); c.fill_circle(q.0, q.1, 11.0, rgb(0x4d3110)); c.arc(q.0, q.1, 11.0, 0.2, 2.8, 2.0, clear(0xffe9b0, 0.6)); }
        for k in 0..KEYS {
            let x = place(r, k, r.bottom() - 14.0);
            let y = r.bottom() - 15.0 + if k % 2 == 0 { -5.0 } else { 5.0 };
            c.fill_circle(x + 0.8, y + 1.2, 2.6, clear(0x000000, 0.5));
            c.fill_circle(x, y, 2.4, rgb(0x565b66));
            c.fill_circle(x - 0.7, y - 0.8, 1.0, clear(0xffffff, 0.8));
        }
        for k in (WOUND..KEYS).chain(0..WOUND) {
            let (top, low) = (far(r, k), r.bottom() - 15.0);
            let (a, b) = (place(r, k, top), place(r, k, low));
            let (thick, ink) = if k < WOUND { (2.7 - 0.05 * k as f32, rgb(0xb9703a)) } else { (1.2 - 0.006 * (k - WOUND) as f32, rgb(0xeef2f8)) };
            c.line(a + 2.4, top, b + 2.4, low, thick + 0.4, clear(0x000000, 0.25));
            c.line(a, top, b, low, thick, ink);
            if k >= WOUND { c.line(a + 1.9, top, b + 1.9, low, 0.8 * thick, ink.with_alpha(130)); }
        }
        // The lid: black lacquer in which the strings are seen again.
        let edge = lid_edge(r, lid);
        let cover = Rect::new(r.x - 4.0, r.y - 4.0, r.w + 8.0, edge - r.y + 4.0);
        c.fill_rect_gradient(Rect::new(r.x, edge, r.w, 30.0), clear(0x000000, 0.50), clear(0x000000, 0.0), 0.0);
        c.fill_rect_gradient(cover, rgb(0x07080a), rgb(0x15171b), 0.0);
        c.push_clip(cover);
        for k in (0..KEYS).step_by(2) { let (a, b) = (place(r, k, edge), place(r, k, edge + cover.h)); c.line(a, edge, a + (b - a) * 0.4, r.y - 4.0, 1.0, if k < WOUND { clear(0xd08a50, 0.16) } else { clear(0xffffff, 0.10) }); }
        c.fill_polygon(&[(r.x + 0.10 * r.w, r.y - 4.0), (r.x + 0.30 * r.w, r.y - 4.0), (r.x + 0.20 * r.w, edge), (r.x - 0.02 * r.w, edge)], clear(0xffffff, 0.06));
        c.pop_clip();
        c.fill_rect_gradient(Rect::new(r.x, edge - 5.0, r.w, 5.0), rgb(0x5a606b), rgb(0x17191d), 0.0);
        scene::vignette(c, r, 0.45);
    });
    let c = &mut *p.c;
    let edge = lid_edge(r, lid);
    let (from, line) = (edge, dampers(r));
    for k in (WOUND..KEYS).chain(0..WOUND).filter(|k| loud[*k] > 0.003) {
        let v = loud[k];
        let (top, low) = (far(r, k).max(from), r.bottom() - 30.0);
        if top + 20.0 > low { continue; }
        let ink = accent.mix(if k < WOUND { rgb(0xffb070) } else { rgb(0xffffff) }, 0.3);
        let wide = scene::swing(v, if k < WOUND { 4.0 } else { 3.0 }).max(0.3);
        let at = |t: f32, side: f32| { let y = top + (low - top) * t; (place(r, k, y) + side * wide * (std::f32::consts::PI * t).sin(), y) };
        scene::glow(c, place(r, k, 0.5 * (top + low)), 0.5 * (top + low), 50.0, accent.with_alpha((110.0 * v.sqrt()) as u8));
        let haze: Vec<(f32, f32)> = (0..=14).map(|i| at(i as f32 / 14.0, 1.0)).chain((0..=14).rev().map(|i| at(i as f32 / 14.0, -1.0))).collect();
        c.fill_polygon(&haze, ink.with_alpha(150));
        c.polyline(&(0..=14).map(|i| at(i as f32 / 14.0, (2.1 * tick + k as f32).cos())).collect::<Vec<_>>(), if k < WOUND { 2.2 } else { 1.3 }, ink);
    }
    // The felt between the hammers and the strings.
    let fy = felt_edge(r, felt);
    let foot = dampers(r) + 36.0;
    if felt > 0.01 {
        let cloth = Rect::new(r.x - 4.0, fy, r.w + 8.0, foot - fy);
        c.fill_rect(Rect::new(cloth.x, cloth.bottom(), cloth.w, 5.0), clear(0x000000, 0.25));
        c.fill_rect_gradient(cloth, clear(0xa5283a, 0.92), clear(0x6d1422, 0.95), 0.0);
        for k in 0..96 { let x = r.x + 9.7 * k as f32 + 2.0 * (2.3 * k as f32).sin(); c.fill_rect(Rect::new(x, cloth.y, 1.1, cloth.h), clear(if k % 3 == 0 { 0xffb0b8 } else { 0x1d0308 }, 0.10)); }
    }
    // The dampers: each that is up lets its strings ring.
    for k in 0..70 {
        let x = place(r, k, line);
        let up = loud[k] > 0.003;
        let w = if k < WOUND { 7.0 } else { 8.0 };
        let q = Rect::new(x - 0.5 * w + 0.6, line - if up { 9.0 } else { 0.0 }, w, 21.0);
        c.fill_rrect(Rect::new(q.x + 1.5, q.y + if up { 11.0 } else { 3.0 }, q.w, q.h), 1.8, clear(0x000000, if up { 0.22 } else { 0.42 }));
        c.fill_rect_gradient(q, rgb(0x2c2f36), rgb(0x0b0c0f), 1.8);
        c.fill_rect(Rect::new(q.x + 1.2, q.y + 1.0, 1.3, q.h - 3.0), clear(0xffffff, 0.24));
        if up { c.stroke_rrect(q, 1.8, 1.1, accent); }
    }
    let hot = |y: f32, me: i32| p.hand.is_some_and(|h| h[0] == me) || (p.hand.is_none() && p.mouse.is_some_and(|m| (m.1 - y).abs() < 12.0 && m.0 > r.right() - 90.0));
    let (a, b) = (hot(fy, 1), hot(edge, 2));
    scene::handle(c, r.right() - 40.0, fy, 7.5, p.accent, a);
    scene::handle(c, r.right() - 40.0, edge, 7.5, p.accent, b);
}

/// The lid and the felt go up and down by their handles; the strings play.
fn act(a: &mut AqAct) {
    let r = a.plot;
    let (fy, edge) = (felt_edge(r, a.model.norm("felt")), lid_edge(r, a.model.plain("lid")));
    match a.mouse {
        AqMouse::Press { double } => {
            let grip = a.x > r.right() - 90.0;
            a.hand[0] = if grip && (a.y - fy).abs() < 12.0 { 1 } else if grip && (a.y - edge).abs() < 12.0 { 2 } else { 0 };
            a.hand[1] = -1;
            if a.hand[0] == 1 && double { a.set.push(("felt", 25)); }
            if a.hand[0] != 0 { return; }
        }
        AqMouse::Drag => {}
        _ => return,
    }
    if a.mouse == AqMouse::Drag && a.hand[0] == 1 { a.set.push(("felt", scene::percent(a.y, felt_edge(r, 0.0), felt_edge(r, 1.0)))); }
    if a.mouse == AqMouse::Drag && a.hand[0] == 2 { a.set.push(("lid", (0..3).min_by(|x, y| (lid_edge(r, *x as f32) - a.y).abs().total_cmp(&(lid_edge(r, *y as f32) - a.y).abs())).unwrap_or(2))); }
    if a.hand[0] != 0 || a.y < edge { return; }
    let Some(k) = (0..KEYS).min_by(|x, y| (place(r, *x, a.y) - a.x).abs().total_cmp(&(place(r, *y, a.y) - a.x).abs())) else { return };
    if a.hand[1] != k as i32 {
        a.hand[1] = k as i32;
        a.play = Some(((LOWEST + k) as u8, (0.45 + 0.5 * (a.y - r.y) / r.h).clamp(0.4, 0.95)));
    }
}

aq_ui::aq_spec! {
    name: "AQ Grand Piano",
    short: "Grand Piano",
    about: "Concert grand and felt piano with inharmonic strings, hammer and pedal noise, sympathetic resonance, lid and room",
    category: "Keys",
    family: Piano,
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

/// 32 factory sounds. The first preset is the instrument's init sound, so every unlisted setting stays at its
/// default and the initial window state is clean. Names are musical and original, with no third-party brands.
pub const PRESETS: PresetTable = &[
    ("Concert Grand", &[
        ("tone", "4"), ("attack", "7 ms"), ("release", "430 ms"), ("space", "32"), ("motion", "18"), ("width", "64"),
        ("hammer", "52"), ("felt", "22"), ("strings", "74"), ("resonance", "54"), ("pedal", "58"), ("room", "30"),
        ("damper", "42"), ("noise", "16"), ("chorus", "14"), ("reverb", "28"), ("comp", "14"),
    ]),
    ("Felt Intimate", &[
        ("tone", "-30"), ("attack", "14 ms"), ("release", "650 ms"), ("space", "40"), ("motion", "20"), ("width", "55"),
        ("hammer", "22"), ("felt", "82"), ("lid", "Closed"), ("strings", "55"), ("resonance", "60"), ("pedal", "65"),
        ("velocity", "Soft"), ("stretch", "14"), ("room", "30"), ("damper", "58"), ("noise", "22"), ("output", "-3"),
        ("reverb", "32"), ("comp", "18"),
    ]),
    ("Bright Pop", &[
        ("tone", "22"), ("attack", "4 ms"), ("release", "300 ms"), ("space", "20"), ("motion", "10"), ("width", "70"),
        ("hammer", "65"), ("felt", "12"), ("lid", "Open"), ("strings", "80"), ("resonance", "45"), ("pedal", "45"),
        ("velocity", "Bright"), ("stretch", "22"), ("room", "22"), ("damper", "30"), ("noise", "10"), ("chorus", "8"),
        ("reverb", "18"), ("comp", "22"),
    ]),
    ("Cinematic Hall", &[
        ("tone", "-10"), ("attack", "10 ms"), ("release", "1500 ms"), ("space", "78"), ("motion", "30"), ("width", "88"),
        ("felt", "48"), ("lid", "Open"), ("strings", "75"), ("resonance", "70"), ("pedal", "75"), ("room", "65"),
        ("reverb", "62"), ("delay", "18"), ("chorus", "20"),
    ]),
    ("Jazz Club", &[
        ("tone", "-12"), ("release", "520 ms"), ("space", "34"), ("motion", "24"), ("hammer", "38"), ("felt", "52"),
        ("lid", "Half"), ("strings", "64"), ("resonance", "58"), ("pedal", "50"), ("room", "42"), ("reverb", "28"),
        ("comp", "16"),
    ]),
    ("Ballad Soft", &[
        ("tone", "-18"), ("attack", "10 ms"), ("release", "900 ms"), ("space", "52"), ("motion", "18"), ("width", "68"),
        ("felt", "68"), ("lid", "Half"), ("strings", "62"), ("pedal", "68"), ("velocity", "Soft"), ("room", "38"),
        ("reverb", "42"), ("delay", "12"),
    ]),
    ("Studio Close", &[
        ("tone", "8"), ("release", "320 ms"), ("space", "12"), ("motion", "8"), ("hammer", "58"), ("felt", "18"),
        ("lid", "Closed"), ("strings", "60"), ("resonance", "35"), ("pedal", "40"), ("room", "10"), ("noise", "8"),
        ("comp", "20"),
    ]),
    ("Wide Ambient", &[
        ("tone", "-8"), ("release", "1800 ms"), ("space", "82"), ("motion", "42"), ("width", "95"), ("felt", "60"),
        ("strings", "78"), ("resonance", "78"), ("pedal", "80"), ("room", "70"), ("reverb", "68"), ("delay", "28"),
        ("chorus", "32"),
    ]),
    ("Honky Tonk", &[
        ("tone", "18"), ("release", "280 ms"), ("space", "18"), ("motion", "28"), ("hammer", "72"), ("felt", "8"),
        ("lid", "Open"), ("strings", "58"), ("resonance", "40"), ("pedal", "35"), ("velocity", "Bright"),
        ("stretch", "65"), ("room", "24"), ("drive", "25"), ("comp", "18"),
    ]),
    ("Glass Bells", &[
        ("tone", "35"), ("attack", "2 ms"), ("release", "1400 ms"), ("space", "62"), ("motion", "36"), ("width", "82"),
        ("hammer", "55"), ("felt", "5"), ("lid", "Open"), ("strings", "85"), ("resonance", "72"), ("pedal", "70"),
        ("velocity", "Bright"), ("room", "55"), ("reverb", "48"), ("delay", "24"),
    ]),
    ("Warm Parlor", &[
        ("tone", "-22"), ("release", "560 ms"), ("space", "30"), ("motion", "16"), ("hammer", "30"), ("felt", "72"),
        ("lid", "Half"), ("strings", "58"), ("resonance", "56"), ("pedal", "50"), ("room", "36"), ("noise", "26"),
        ("output", "-2"), ("reverb", "30"),
    ]),
    ("Neo Soul", &[
        ("tone", "-8"), ("attack", "8 ms"), ("release", "480 ms"), ("space", "32"), ("motion", "22"), ("width", "66"),
        ("hammer", "40"), ("felt", "50"), ("lid", "Half"), ("strings", "68"), ("resonance", "60"), ("pedal", "58"),
        ("velocity", "Soft"), ("room", "34"), ("chorus", "28"), ("drive", "14"), ("comp", "24"),
    ]),
    ("Gospel Bright", &[
        ("tone", "28"), ("attack", "3 ms"), ("release", "360 ms"), ("space", "24"), ("motion", "12"), ("width", "74"),
        ("hammer", "70"), ("felt", "10"), ("lid", "Open"), ("strings", "82"), ("resonance", "50"), ("pedal", "50"),
        ("velocity", "Bright"), ("room", "26"), ("reverb", "24"), ("comp", "20"),
    ]),
    ("Dark Score", &[
        ("tone", "-35"), ("attack", "16 ms"), ("release", "1600 ms"), ("space", "70"), ("motion", "38"), ("width", "90"),
        ("hammer", "26"), ("felt", "78"), ("lid", "Closed"), ("strings", "62"), ("resonance", "82"), ("pedal", "78"),
        ("room", "60"), ("reverb", "58"), ("delay", "22"), ("drive", "18"),
    ]),
    ("Lo-Fi Tape", &[
        ("tone", "-16"), ("release", "620 ms"), ("space", "40"), ("motion", "34"), ("width", "58"), ("felt", "66"),
        ("lid", "Half"), ("strings", "56"), ("resonance", "62"), ("pedal", "60"), ("stretch", "48"), ("room", "28"),
        ("noise", "55"), ("output", "-2"), ("drive", "32"), ("chorus", "24"), ("comp", "26"),
    ]),
    ("Intimate Whisper", &[
        ("tone", "-25"), ("attack", "12 ms"), ("release", "800 ms"), ("space", "46"), ("motion", "14"), ("width", "50"),
        ("hammer", "18"), ("felt", "88"), ("lid", "Closed"), ("strings", "50"), ("resonance", "64"), ("pedal", "62"),
        ("velocity", "Soft"), ("room", "36"), ("noise", "30"), ("output", "-4"), ("reverb", "34"),
    ]),
    ("Pop Anthem", &[
        ("tone", "20"), ("attack", "3 ms"), ("release", "340 ms"), ("space", "30"), ("motion", "16"), ("width", "78"),
        ("hammer", "72"), ("felt", "10"), ("lid", "Open"), ("strings", "84"), ("resonance", "48"), ("pedal", "48"),
        ("velocity", "Bright"), ("room", "24"), ("comp", "32"), ("drive", "12"), ("reverb", "26"),
    ]),
    ("Classical Solo", &[
        ("tone", "0"), ("attack", "6 ms"), ("release", "420 ms"), ("space", "30"), ("motion", "10"), ("width", "60"),
        ("hammer", "46"), ("felt", "30"), ("lid", "Open"), ("strings", "70"), ("resonance", "54"), ("pedal", "52"),
        ("velocity", "Natural"), ("room", "30"), ("reverb", "24"), ("comp", "8"),
    ]),
    ("Strings Layer", &[
        ("tone", "6"), ("release", "1000 ms"), ("space", "58"), ("motion", "26"), ("width", "86"), ("strings", "92"),
        ("resonance", "68"), ("pedal", "72"), ("room", "48"), ("reverb", "46"), ("chorus", "34"),
    ]),
    ("Night Lounge", &[
        ("tone", "-12"), ("release", "700 ms"), ("space", "44"), ("motion", "20"), ("width", "64"), ("hammer", "34"),
        ("felt", "58"), ("lid", "Half"), ("strings", "62"), ("resonance", "62"), ("pedal", "64"),
        ("velocity", "Soft"), ("room", "38"), ("chorus", "22"), ("reverb", "36"), ("comp", "18"),
    ]),
    ("Toy Box", &[
        ("tone", "30"), ("attack", "1 ms"), ("release", "220 ms"), ("space", "20"), ("motion", "24"), ("width", "54"),
        ("hammer", "80"), ("felt", "5"), ("lid", "Open"), ("strings", "48"), ("resonance", "36"), ("pedal", "30"),
        ("velocity", "Bright"), ("stretch", "40"), ("room", "18"), ("noise", "12"), ("chorus", "18"),
    ]),
    ("Velvet Low", &[
        ("tone", "-28"), ("attack", "14 ms"), ("release", "900 ms"), ("space", "46"), ("motion", "18"), ("width", "72"),
        ("hammer", "24"), ("felt", "80"), ("lid", "Closed"), ("strings", "70"), ("resonance", "74"), ("pedal", "74"),
        ("velocity", "Soft"), ("room", "42"), ("reverb", "38"), ("comp", "22"),
    ]),
    ("Open Lid", &[
        ("tone", "14"), ("attack", "5 ms"), ("release", "520 ms"), ("space", "42"), ("motion", "18"), ("width", "76"),
        ("hammer", "62"), ("felt", "14"), ("lid", "Open"), ("strings", "82"), ("resonance", "60"), ("pedal", "58"),
        ("velocity", "Bright"), ("room", "32"), ("reverb", "30"), ("delay", "10"),
    ]),
    ("Hydra Pad", &[
        ("tone", "-4"), ("attack", "45 ms"), ("release", "2200 ms"), ("space", "88"), ("motion", "55"), ("width", "92"),
        ("hammer", "30"), ("felt", "70"), ("lid", "Half"), ("strings", "88"), ("resonance", "86"), ("pedal", "82"),
        ("room", "72"), ("reverb", "74"), ("delay", "34"), ("chorus", "40"), ("comp", "16"),
    ]),
    ("Mellow Felt", &[
        ("tone", "-20"), ("attack", "12 ms"), ("release", "700 ms"), ("space", "36"), ("motion", "18"), ("width", "58"),
        ("hammer", "26"), ("felt", "78"), ("lid", "Closed"), ("strings", "64"), ("resonance", "66"), ("pedal", "60"),
        ("velocity", "Soft"), ("room", "32"), ("noise", "24"), ("reverb", "30"), ("chorus", "16"),
    ]),
    ("Radio Ballad", &[
        ("tone", "-6"), ("release", "460 ms"), ("space", "26"), ("motion", "14"), ("width", "62"), ("hammer", "44"),
        ("felt", "44"), ("lid", "Half"), ("strings", "64"), ("resonance", "52"), ("pedal", "48"), ("room", "20"),
        ("chorus", "18"), ("delay", "12"), ("reverb", "20"), ("drive", "18"), ("comp", "28"),
    ]),
    ("Concert Hall", &[
        ("tone", "2"), ("release", "900 ms"), ("space", "66"), ("motion", "20"), ("width", "80"), ("hammer", "50"),
        ("felt", "24"), ("lid", "Open"), ("strings", "78"), ("resonance", "64"), ("pedal", "65"), ("room", "52"),
        ("reverb", "52"), ("delay", "8"), ("comp", "8"),
    ]),
    ("Soft Jazz Trio", &[
        ("tone", "-14"), ("release", "600 ms"), ("space", "30"), ("motion", "18"), ("width", "62"), ("hammer", "36"),
        ("felt", "56"), ("lid", "Half"), ("strings", "60"), ("resonance", "56"), ("pedal", "52"),
        ("velocity", "Soft"), ("room", "32"), ("reverb", "26"), ("comp", "14"),
    ]),
    ("Bright Upright", &[
        ("tone", "24"), ("attack", "4 ms"), ("release", "260 ms"), ("space", "18"), ("motion", "10"), ("width", "52"),
        ("hammer", "74"), ("felt", "8"), ("lid", "Half"), ("strings", "50"), ("resonance", "38"), ("pedal", "40"),
        ("velocity", "Bright"), ("stretch", "35"), ("room", "22"), ("noise", "18"), ("drive", "20"), ("comp", "20"),
    ]),
    ("Modern Pop", &[
        ("tone", "12"), ("attack", "5 ms"), ("release", "380 ms"), ("space", "34"), ("motion", "14"), ("width", "74"),
        ("hammer", "60"), ("felt", "20"), ("lid", "Open"), ("strings", "76"), ("resonance", "52"), ("pedal", "50"),
        ("velocity", "Bright"), ("room", "28"), ("chorus", "16"), ("delay", "10"), ("reverb", "28"), ("comp", "30"),
    ]),
    ("Film Piano", &[
        ("tone", "-18"), ("attack", "12 ms"), ("release", "1400 ms"), ("space", "74"), ("motion", "32"), ("width", "86"),
        ("hammer", "32"), ("felt", "60"), ("lid", "Half"), ("strings", "84"), ("resonance", "76"), ("pedal", "74"),
        ("velocity", "Natural"), ("room", "58"), ("reverb", "60"), ("delay", "20"), ("chorus", "18"),
    ]),
    ("Late Night", &[
        ("tone", "-22"), ("release", "760 ms"), ("space", "48"), ("motion", "24"), ("width", "70"), ("hammer", "30"),
        ("felt", "70"), ("lid", "Closed"), ("strings", "72"), ("resonance", "70"), ("pedal", "68"),
        ("velocity", "Soft"), ("room", "40"), ("chorus", "20"), ("delay", "14"), ("reverb", "40"), ("drive", "10"),
        ("comp", "20"),
    ]),
];

// ---------------------------------------------------------------------------------------------------------------
// Patch: all settings as the DSP wants them. Voices read this shared snapshot; the window writes steps and `set`
// converts them without allocating.

#[derive(Clone, Copy)]
pub struct PianoPatch {
    tone: f32,
    attack: f32,
    release: f32,
    space: f32,
    motion: f32,
    width: f32,
    hammer: f32,
    felt: f32,
    lid: i32,
    strings: f32,
    resonance: f32,
    pedal: f32,
    velocity_mode: i32,
    stretch: f32,
    room: f32,
    damper: f32,
    noise: f32,
    output_db: f32,
    mod_wheel: f32,
    aftertouch: f32,
    lfo_rate: f32,
    lfo_depth: f32,
    vibrato: f32,
    chorus: f32,
    delay: f32,
    reverb: f32,
    drive: f32,
    comp: f32,
}

impl PianoPatch {
    fn from_steps(steps: &[i32]) -> Self {
        let mut st = [0i32; 29];
        for (k, slot) in st.iter_mut().enumerate() {
            *slot = steps.get(k).copied().unwrap_or(PARAMS[k].start);
        }
        let p = ParamView { steps: &st, defs: &PARAMS };
        PianoPatch {
            tone: (p.f(P_TONE) / 100.0).clamp(-1.0, 1.0),
            attack: (p.f(P_ATTACK) / 1000.0).max(0.0005),
            release: (p.f(P_RELEASE) / 1000.0).max(0.02),
            space: (p.f(P_SPACE) / 100.0).clamp(0.0, 1.0),
            motion: (p.f(P_MOTION) / 100.0).clamp(0.0, 1.0),
            width: (p.f(P_WIDTH) / 100.0).clamp(0.0, 1.0),
            hammer: (p.f(P_HAMMER) / 100.0).clamp(0.0, 1.0),
            felt: (p.f(P_FELT) / 100.0).clamp(0.0, 1.0),
            lid: p.i(P_LID).clamp(0, 2),
            strings: (p.f(P_STRINGS) / 100.0).clamp(0.0, 1.0),
            resonance: (p.f(P_RESONANCE) / 100.0).clamp(0.0, 1.0),
            pedal: (p.f(P_PEDAL) / 100.0).clamp(0.0, 1.0),
            velocity_mode: p.i(P_VELOCITY).clamp(0, 2),
            stretch: (p.f(P_STRETCH) / 100.0).clamp(0.0, 1.0),
            room: (p.f(P_ROOM) / 100.0).clamp(0.0, 1.0),
            damper: (p.f(P_DAMPER) / 100.0).clamp(0.0, 1.0),
            noise: (p.f(P_NOISE) / 100.0).clamp(0.0, 1.0),
            output_db: p.f(P_OUTPUT).clamp(-18.0, 6.0),
            mod_wheel: (p.f(P_MOD_WHEEL) / 100.0).clamp(0.0, 1.0),
            aftertouch: (p.f(P_AFTERTOUCH) / 100.0).clamp(0.0, 1.0),
            lfo_rate: p.f(P_LFO_RATE).clamp(0.1, 8.0),
            lfo_depth: (p.f(P_LFO_DEPTH) / 100.0).clamp(0.0, 1.0),
            vibrato: (p.f(P_VIBRATO) / 100.0).clamp(0.0, 1.0),
            chorus: (p.f(P_CHORUS) / 100.0).clamp(0.0, 1.0),
            delay: (p.f(P_DELAY) / 100.0).clamp(0.0, 1.0),
            reverb: (p.f(P_REVERB) / 100.0).clamp(0.0, 1.0),
            drive: (p.f(P_DRIVE) / 100.0).clamp(0.0, 1.0),
            comp: (p.f(P_COMP) / 100.0).clamp(0.0, 1.0),
        }
    }

    /// Smooth every continuous control from `self` toward `target`; discrete choices snap.
    fn glide(&mut self, target: &PianoPatch, a: f32) {
        fn s(cur: &mut f32, tgt: f32, a: f32) {
            *cur += a * (tgt - *cur);
        }
        s(&mut self.tone, target.tone, a);
        s(&mut self.attack, target.attack, a);
        s(&mut self.release, target.release, a);
        s(&mut self.space, target.space, a);
        s(&mut self.motion, target.motion, a);
        s(&mut self.width, target.width, a);
        s(&mut self.hammer, target.hammer, a);
        s(&mut self.felt, target.felt, a);
        s(&mut self.strings, target.strings, a);
        s(&mut self.resonance, target.resonance, a);
        s(&mut self.pedal, target.pedal, a);
        s(&mut self.stretch, target.stretch, a);
        s(&mut self.room, target.room, a);
        s(&mut self.damper, target.damper, a);
        s(&mut self.noise, target.noise, a);
        s(&mut self.output_db, target.output_db, a);
        s(&mut self.mod_wheel, target.mod_wheel, a);
        s(&mut self.aftertouch, target.aftertouch, a);
        s(&mut self.lfo_rate, target.lfo_rate, a);
        s(&mut self.lfo_depth, target.lfo_depth, a);
        s(&mut self.vibrato, target.vibrato, a);
        s(&mut self.chorus, target.chorus, a);
        s(&mut self.delay, target.delay, a);
        s(&mut self.reverb, target.reverb, a);
        s(&mut self.drive, target.drive, a);
        s(&mut self.comp, target.comp, a);
        self.lid = target.lid;
        self.velocity_mode = target.velocity_mode;
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Sympathetic string bank: 24 chromatic modes tuned C3..B4, high-Q band-passes driven by the summed piano output.
// The Q is controlled by the Resonance parameter and rebuilt without touching the filter memory.

const SYM_N: usize = 24;

struct SympBank {
    svfs: [Svf; SYM_N],
    params: [SvfParams; SYM_N],
    freqs: [f32; SYM_N],
    gains: [f32; SYM_N],
    pans: [f32; SYM_N],
    q: f32,
}

impl SympBank {
    fn new(rate: f32) -> Self {
        let freqs: [f32; SYM_N] = std::array::from_fn(|i| {
            let midi = 48.0 + i as f32;
            440.0 * 2f32.powf((midi - 69.0) / 12.0)
        });
        let gains: [f32; SYM_N] = std::array::from_fn(|i| {
            let wobble = 0.5 + 0.5 * (i as f32 * 0.63 + 0.4).sin();
            (0.16 + 0.20 * wobble) * if i % 2 == 0 { 1.0 } else { 0.85 }
        });
        let pans: [f32; SYM_N] = std::array::from_fn(|i| (i % 5) as f32 / 2.0 - 1.0);
        let q = 120.0;
        let params: [SvfParams; SYM_N] = std::array::from_fn(|i| SvfParams::new(rate, freqs[i], q));
        SympBank { svfs: [Svf::new(); SYM_N], params, freqs, gains, pans, q }
    }

    fn set_q(&mut self, rate: f32, q: f32) {
        if (q - self.q).abs() > 0.25 {
            self.q = q;
            for i in 0..SYM_N {
                self.params[i] = SvfParams::new(rate, self.freqs[i], self.q);
            }
        }
    }

    fn reset(&mut self) {
        for s in &mut self.svfs {
            s.reset();
        }
    }

    #[inline]
    fn process(&mut self, x: f32) -> (f32, f32) {
        let mut l = 0.0f32;
        let mut r = 0.0f32;
        let inv_q = 1.0 / self.q.max(1.0);
        for i in 0..SYM_N {
            let band = self.svfs[i].process_with(x, &self.params[i]).band * inv_q;
            let g = band * self.gains[i];
            let p = self.pans[i] * 0.7;
            l += g * (1.0 - p);
            r += g * (1.0 + p);
        }
        (l, r)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Post chain controls, smoothed on a fixed 16-sample grid so the sound never depends on the host block size.

#[derive(Clone, Copy)]
struct PostCtl {
    tilt_db: f32,
    lid_hz: f32,
    width: f32,
    sym_send: f32,
    sym_q: f32,
    chorus_mix: f32,
    delay_mix: f32,
    delay_fb: f32,
    space: f32,
    room: f32,
    reverb: f32,
    drive: f32,
    comp: f32,
    output: f32,
}

impl PostCtl {
    fn target(p: &PianoPatch) -> Self {
        PostCtl {
            // TiltEq: positive tilt_db boosts lows and cuts highs (aq-dsp convention), so negate the musical tone.
            tilt_db: -p.tone * 8.5,
            lid_hz: match p.lid {
                0 => 700.0,
                1 => 1500.0,
                _ => 12000.0,
            },
            width: p.width * 1.5,
            sym_send: p.strings * (0.25 + 0.75 * p.pedal),
            sym_q: 45.0 + 255.0 * p.resonance,
            chorus_mix: p.chorus * 0.55,
            delay_mix: p.delay * 0.35,
            delay_fb: p.delay * 0.42,
            space: p.space,
            room: p.room,
            reverb: p.reverb,
            drive: p.drive,
            comp: p.comp,
            output: 10f32.powf(p.output_db / 20.0),
        }
    }

    fn glide(&mut self, t: &PostCtl, a: f32) {
        fn s(cur: &mut f32, tgt: f32, a: f32) {
            *cur += a * (tgt - *cur);
        }
        s(&mut self.tilt_db, t.tilt_db, a);
        s(&mut self.lid_hz, t.lid_hz, a);
        s(&mut self.width, t.width, a);
        s(&mut self.sym_send, t.sym_send, a);
        s(&mut self.sym_q, t.sym_q, a);
        s(&mut self.chorus_mix, t.chorus_mix, a);
        s(&mut self.delay_mix, t.delay_mix, a);
        s(&mut self.delay_fb, t.delay_fb, a);
        s(&mut self.space, t.space, a);
        s(&mut self.room, t.room, a);
        s(&mut self.reverb, t.reverb, a);
        s(&mut self.drive, t.drive, a);
        s(&mut self.comp, t.comp, a);
        s(&mut self.output, t.output, a);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Voice: three detuned stiff strings with two-stage modal decay; the hammer noise burst is a toolkit
// HammerExcitation.

const N_STR: usize = 3;
const N_PART: usize = 18;
/// Fixed internal control grid (samples). Everything that is smoothed is updated on this grid aligned to the
/// instance start, never to host block boundaries.
const GRID: u32 = 16;

#[derive(Clone, Copy, Default)]
struct Partial {
    phase: f32,
    inc: f32,
    amp_fast: f32,
    amp_slow: f32,
    dec_fast: f32,
    dec_slow: f32,
}

pub struct PianoVoice {
    rate: f32,
    parts: [[Partial; N_PART]; N_STR],
    n_used: usize,
    string_gain: [f32; N_STR],
    string_pan: [f32; N_STR],
    start_pitch: f32,
    seed: u32,
    age: u64,
    active: bool,
    releasing: bool,
    env_attack: f32,
    attack_coef: f32,
    rel_gain: f32,
    rel_coef: f32,
    hammer: HammerExcitation,
    noise_gain: f32,
    bright_lp_l: f32,
    bright_lp_r: f32,
    bright_coef: f32,
    lfo_phase: f32,
    lfo_phase2: f32,
    motion_phase: f32,
    motion_phase2: f32,
    idle: bool,
}

impl PianoVoice {
    fn shape(velocity: f32, mode: i32) -> f32 {
        let v = velocity.clamp(0.0, 1.0);
        match mode {
            0 => 0.35 + 0.25 * v,
            2 => 0.20 + 0.72 * v,
            _ => 0.30 + 0.42 * v,
        }
    }

    fn empty(rate: f32) -> Self {
        PianoVoice {
            rate,
            parts: [[Partial::default(); N_PART]; N_STR],
            n_used: 0,
            string_gain: [0.42, 0.36, 0.34],
            string_pan: [-0.35, 0.05, 0.35],
            start_pitch: 60.0,
            seed: 0,
            age: 0,
            active: false,
            releasing: false,
            env_attack: 0.0,
            attack_coef: 1.0,
            rel_gain: 0.0,
            rel_coef: 0.99,
            hammer: HammerExcitation::new(rate),
            noise_gain: 0.55,
            bright_lp_l: 0.0,
            bright_lp_r: 0.0,
            bright_coef: 1.0 - (-TAU * 650.0 / rate).exp(),
            lfo_phase: 0.0,
            lfo_phase2: 0.0,
            motion_phase: 0.0,
            motion_phase2: 0.0,
            idle: true,
        }
    }
}

impl Voice for PianoVoice {
    type Patch = PianoPatch;

    fn new(rate: f32) -> Self {
        Self::empty(rate)
    }

    fn start(&mut self, note: &Note, patch: &PianoPatch, _how: Start) {
        let rate = self.rate;
        let key = note.key as f32;
        let v = note.velocity.clamp(0.0, 1.01);
        self.start_pitch = note.pitch;
        self.seed = note.seed;
        self.age = 0;
        self.active = true;
        self.releasing = false;
        self.idle = false;
        self.rel_gain = 1.0;
        self.env_attack = 0.0;

        // Railsback-style tuning stretch (cents relative to equal temperament) and stiff-string B.
        let cents = ((patch.stretch - 0.2) * ((key - 60.0) / 12.0) * 6.0).clamp(-60.0, 60.0);
        let f0 = 440.0 * 2f32.powf((note.pitch - 69.0) / 12.0 + cents / 1200.0);
        let b_base = 0.00008 * 2f32.powf(0.9 * (key - 21.0).clamp(0.0, 96.0) / 12.0);
        let b = b_base * (0.3 + 3.4 * patch.stretch);

        // Excitation spectrum: velocity layer, hammer hardness, felt softness, strike-position comb and contact
        // roll-off (Fletcher & Rossing; Smith).
        let vb = Self::shape(v, patch.velocity_mode);
        let bright = (vb * (0.30 + 0.70 * patch.hammer) * (1.0 - 0.55 * patch.felt)).clamp(0.02, 1.0);
        let alpha = 1.9 - 1.3 * bright;
        let fc = 500.0 + 11000.0 * bright.powf(1.5);
        let strike = 0.13;
        let nyq = 0.45 * rate;

        let t60_base = 9.0 * 2f32.powf(-(((key - 36.0) / 12.0).clamp(-2.0, 6.0)) * 0.55);
        let vel_gain = 0.06 + 0.94 * v.powf(1.55);
        let gain = 0.36 * vel_gain;

        // String detune in cents: two side strings around centre; a small per-voice random spread.
        let detune = [-1.1 + note.chance(11) * 0.5, 0.0 + note.chance(13) * 0.35, 1.0 + note.chance(17) * 0.5];
        let gains = [0.42 + 0.04 * note.chance(21), 0.36 + 0.03 * note.chance(23), 0.34 + 0.04 * note.chance(27)];
        let pans = [-0.35 + 0.08 * note.chance(31), 0.05 + 0.08 * note.chance(33), 0.35 + 0.08 * note.chance(37)];

        // Common partial amplitudes (before per-string normalisation).
        let mut amps = [0.0f32; N_PART];
        let mut amp_max = 0.0f32;
        for n in 1..=N_PART {
            let nf = n as f32;
            let comb = 0.25 + 0.75 * (nf * PI * strike).sin().abs();
            let tilt = 1.0 / nf.powf(alpha);
            let roll = (-(nf * f0) / fc).exp();
            let a = comb * tilt * roll;
            amps[n - 1] = a;
            amp_max = amp_max.max(a);
        }

        // Build every partial for every string; normalise each string so its summed instantaneous amplitude is 1.
        let mut used = 0usize;
        for s in 0..N_STR {
            self.string_gain[s] = gains[s];
            self.string_pan[s] = pans[s];
            let f0s = f0 * 2f32.powf(detune[s] / 1200.0);
            let mut norm = 0.0f32;
            let mut incs = [0.0f32; N_PART];
            for n in 1..=N_PART {
                let fq = partial_frequency(f0s, n, b);
                if fq >= nyq || amps[n - 1] < amp_max * 8e-4 {
                    continue;
                }
                incs[n - 1] = TAU * fq / rate;
                norm += amps[n - 1];
                used = used.max(n);
            }
            if norm <= 1e-9 {
                norm = 1.0;
            }
            let mut done = 0usize;
            for n in 1..=N_PART {
                let p = &mut self.parts[s][n - 1];
                if incs[n - 1] == 0.0 {
                    *p = Partial::default();
                    continue;
                }
                let a = amps[n - 1] / norm * gains[s] * gain;
                let nf = n as f32;
                let t60_slow = t60_base / (1.0 + 0.13 * (nf - 1.0));
                let t60_fast = t60_slow * 0.16;
                let w_fast = (0.38 + 0.025 * (nf - 1.0)).min(0.75);
                p.phase = 0.0;
                p.inc = incs[n - 1];
                p.amp_fast = a * w_fast;
                p.amp_slow = a * (1.0 - w_fast);
                p.dec_fast = (-6.907755 / (t60_fast * rate)).exp();
                p.dec_slow = (-6.907755 / (t60_slow * rate)).exp();
                done = n;
            }
            let _ = done;
        }
        // `used` is counted from the last audible partial, which is shared across strings; the per-string loop
        // stopped at the same Nyquist/amplitude bounds so every string has the same active prefix.
        self.n_used = used;

        // Hammer / felt noise burst.
        let nv = (patch.noise * (0.35 + 0.65 * v.clamp(0.0, 1.0)) * (0.7 + 0.50 * patch.felt) * 2.0).clamp(0.0, 2.0);
        self.hammer.set_decay_ms(16.0 + 55.0 * patch.felt);
        let nb = (0.30 + 0.50 * patch.hammer + 0.25 * v.clamp(0.0, 1.0) - 0.35 * patch.felt).clamp(0.05, 1.0);
        self.hammer.set_brightness(nb);
        self.hammer.trigger(nv);

        // Attack: felt slows the hammer contact.
        let eff_attack = (patch.attack * (1.0 + 1.2 * patch.felt)).max(0.0005);
        self.attack_coef = 1.0 - (-1.0 / (eff_attack * 0.33 * rate)).exp();

        // Release: Release is the time to fall ~60 dB, Damper scales it (1.25 .. 0.5).
        let rel_time = (patch.release * (1.25 - 0.75 * patch.damper)).max(0.02);
        self.rel_coef = (-6.907755 / (rel_time * rate)).exp();
        self.rel_gain = 1.0;
        self.bright_lp_l = 0.0;
        self.bright_lp_r = 0.0;
        self.lfo_phase = 0.0;
        self.lfo_phase2 = 0.0;
        self.motion_phase = note.chance(41) * PI;
        self.motion_phase2 = note.chance(43) * PI;
    }

    fn stop(&mut self, _note: &Note, patch: &PianoPatch) {
        if !self.active {
            return;
        }
        self.releasing = true;
        let rel_time = (patch.release * (1.25 - 0.75 * patch.damper)).max(0.02);
        self.rel_coef = (-6.907755 / (rel_time * self.rate)).exp();
        self.rel_gain = 1.0;
    }

    fn render(&mut self, note: &Note, patch: &PianoPatch, left: &mut [f32], right: &mut [f32]) -> bool {
        if !self.active {
            return false;
        }
        let frames = left.len().min(right.len());
        let rate = self.rate;
        let inv_rate = 1.0 / rate;
        let bend = ((note.pitch - self.start_pitch) / 12.0).clamp(-4.0, 4.0);
        let bend_ratio = bend.exp2();
        let wheel = note.wheel.clamp(0.0, 1.0);
        let pressure = note.pressure.clamp(0.0, 1.0);
        let vib_depth = (patch.vibrato * 0.004 + wheel * patch.mod_wheel * 0.006 + pressure * patch.aftertouch * 0.004).min(0.03);
        let bright = 1.0 + wheel * patch.mod_wheel * 1.6 + pressure * patch.aftertouch * 1.2;
        let trem_depth = patch.lfo_depth * 0.28;
        let motion = patch.motion;
        let lfo_inc = TAU * patch.lfo_rate * inv_rate;
        let phase = TAU * patch.lfo_rate * inv_rate;
        let motion_inc = TAU * 0.31 * inv_rate;
        let motion_inc2 = TAU * 0.23 * inv_rate;
        let lp_coef = self.bright_coef;
        let attack_coef = self.attack_coef;

        let mut alive = true;
        for i in 0..frames {
            if self.releasing {
                self.rel_gain *= self.rel_coef;
                if self.rel_gain < 1.0e-4 {
                    self.active = false;
                    alive = false;
                    break;
                }
            } else {
                self.env_attack += attack_coef * (1.0 - self.env_attack);
            }
            self.age = self.age.wrapping_add(1);
            self.lfo_phase += lfo_inc;
            if self.lfo_phase > TAU {
                self.lfo_phase -= TAU;
            }
            self.lfo_phase2 += phase;
            if self.lfo_phase2 > TAU {
                self.lfo_phase2 -= TAU;
            }
            self.motion_phase += motion_inc;
            if self.motion_phase > TAU {
                self.motion_phase -= TAU;
            }
            self.motion_phase2 += motion_inc2;
            if self.motion_phase2 > TAU {
                self.motion_phase2 -= TAU;
            }
            let ratio = bend_ratio * (1.0 + vib_depth * self.lfo_phase.sin()) * (1.0 + motion * 0.0012 * self.motion_phase2.sin());

            let mut sl = 0.0f32;
            let mut sr = 0.0f32;
            for s in 0..N_STR {
                let pan = self.string_pan[s];
                let mut ss = 0.0f32;
                let parts = &mut self.parts[s];
                for p in parts[..self.n_used].iter_mut() {
                    let a = p.amp_fast + p.amp_slow;
                    if a > 1.0e-12 {
                        ss += a * p.phase.sin();
                    }
                    p.phase += p.inc * ratio;
                    if p.phase > TAU {
                        p.phase -= TAU;
                    }
                    p.amp_fast *= p.dec_fast;
                    p.amp_slow *= p.dec_slow;
                    if p.amp_fast < 1.0e-20 {
                        p.amp_fast = 0.0;
                    }
                    if p.amp_slow < 1.0e-20 {
                        p.amp_slow = 0.0;
                    }
                }
                sl += ss * (1.0 - pan * 0.35);
                sr += ss * (1.0 + pan * 0.35);
            }
            // Hammer/felt noise.
            let nz = self.hammer.process();
            if nz != 0.0 {
                sl += nz * self.noise_gain;
                sr += nz * self.noise_gain;
            }
            // CC1 / aftertouch brightness: split at ~650 Hz and lift the high band.
            self.bright_lp_l += lp_coef * (sl - self.bright_lp_l);
            self.bright_lp_r += lp_coef * (sr - self.bright_lp_r);
            if bright != 1.0 {
                sl = self.bright_lp_l + (sl - self.bright_lp_l) * bright;
                sr = self.bright_lp_r + (sr - self.bright_lp_r) * bright;
            }

            let env = self.env_attack * self.rel_gain;
            let trem = 1.0 + trem_depth * self.lfo_phase2.sin();
            let pan_l = 1.0 + motion * 0.28 * self.motion_phase.sin();
            let pan_r = 1.0 - motion * 0.28 * self.motion_phase.sin();
            left[i] += sl * env * trem * pan_l;
            right[i] += sr * env * trem * pan_r;
        }
        if !alive {
            self.idle = true;
        }
        alive
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Instrument: Player + post chain.

/// What this instrument needs to stand at the suite's level (`aq_suite::finish`).
const TRIM_DB: f32 = 0.0;

pub struct GrandPianoDsp {
    /// The suite's last stage.
    finish: aq_suite::finish::Finish,
    rate: f32,
    player: Player<PianoVoice>,
    target: PianoPatch,
    patch: PianoPatch,
    primed: bool,
    cur: PostCtl,
    body: BodyResonator,
    tilt_l: TiltEq,
    tilt_r: TiltEq,
    lid_l: TptBiquad,
    lid_r: TptBiquad,
    sym: SympBank,
    chorus: Chorus,
    delay_l: DelayLine,
    delay_r: DelayLine,
    reverb: Fdn8,
    room: MultiTapDelay,
    drive: Waveshaper,
    comp: Compressor,
    grid: u32,
    alpha: f32,
    alpha_slow: f32,
    activity: f32,
    act_decay: f32,
    delay_samples: f32,
    delay_smooth: f32,
    delay_samples_cur: f32,
}

impl GrandPianoDsp {
    fn apply_ctl(&mut self) {
        let c = self.cur;
        self.tilt_l.set(800.0, c.tilt_db);
        self.tilt_r.set(800.0, c.tilt_db);
        self.lid_l.set(BiquadKind::LowPass, self.rate, c.lid_hz, 0.707, 0.0);
        self.lid_r.set(BiquadKind::LowPass, self.rate, c.lid_hz, 0.707, 0.0);
        self.sym.set_q(self.rate, c.sym_q);
        self.chorus.set(0.42, 11.0, 3.2, c.chorus_mix, 0.0);
        self.drive.set_mix(c.drive);
        self.drive.set_drive_db(3.0 + 21.0 * c.drive);
        self.drive.set_output_gain(0.8);
        let comp_params = CompressorParams {
            threshold_db: -30.0,
            ratio: 1.0 + 5.0 * c.comp,
            attack_ms: 6.0,
            release_ms: 120.0,
            knee_db: 8.0,
            makeup_db: 0.0,
            lookahead_ms: 0.0,
            detector: DetectorKind::Rms,
            rms_ms: 10.0,
            stereo_link: true,
            sidechain_hpf_hz: 0.0,
        };
        self.comp.set_params(comp_params);
    }

    fn smooth_grid(&mut self) {
        let a = self.alpha;
        let target = self.target;
        self.patch.glide(&target, a);
        let want = PostCtl::target(&target);
        self.cur.glide(&want, self.alpha_slow);
        self.delay_samples_cur += (self.delay_samples - self.delay_samples_cur) * self.delay_smooth;
        self.apply_ctl();
    }
}

impl AqSynth for GrandPianoDsp {
    type Voice = PianoVoice;
    type Picture = ();

    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1000.0 { rate } else { 48_000.0 };
        let starts: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        let patch = PianoPatch::from_steps(&starts);
        let cur = PostCtl::target(&patch);
        let mut dsp = GrandPianoDsp {
            finish: aq_suite::finish::Finish::new(rate, TRIM_DB),
            rate,
            player: Player::new(rate, 32),
            target: patch,
            patch,
            primed: false,
            cur,
            body: BodyResonator::piano(rate),
            tilt_l: TiltEq::new(rate, 800.0, 0.0),
            tilt_r: TiltEq::new(rate, 800.0, 0.0),
            lid_l: TptBiquad::low_pass(rate, 12_000.0, 0.707),
            lid_r: TptBiquad::low_pass(rate, 12_000.0, 0.707),
            sym: SympBank::new(rate),
            chorus: Chorus::new(rate),
            delay_l: DelayLine::from_ms(rate, 420.0),
            delay_r: DelayLine::from_ms(rate, 420.0),
            reverb: Fdn8::new(rate, 2.3, 46.0, 4800.0, 0.35),
            room: MultiTapDelay::room(rate),
            drive: Waveshaper::tanh(),
            comp: Compressor::new(
                rate,
                CompressorParams {
                    threshold_db: -30.0,
                    ratio: 1.0,
                    attack_ms: 6.0,
                    release_ms: 120.0,
                    knee_db: 8.0,
                    makeup_db: 0.0,
                    lookahead_ms: 0.0,
                    detector: DetectorKind::Rms,
                    rms_ms: 10.0,
                    stereo_link: true,
                    sidechain_hpf_hz: 0.0,
                },
            ),
            grid: 0,
            alpha: 1.0 - (-(GRID as f32) / (0.020 * rate)).exp(),
            alpha_slow: 1.0 - (-(GRID as f32) / (0.045 * rate)).exp(),
            activity: 0.0,
            act_decay: 1.0 - 1.0 / (rate * 0.6),
            delay_samples: 0.34 * rate,
            delay_smooth: 1.0 - (-(GRID as f32) / (0.05 * rate)).exp(),
            delay_samples_cur: 0.34 * rate,
        };
        dsp.apply_ctl();
        dsp
    }

    fn reset(&mut self) {
        self.finish.reset();
        self.player.reset();
        self.body.reset();
        self.tilt_l.reset();
        self.tilt_r.reset();
        self.lid_l.reset();
        self.lid_r.reset();
        self.sym.reset();
        self.chorus.reset();
        self.delay_l.reset();
        self.delay_r.reset();
        self.reverb.reset();
        self.room.reset();
        self.drive.reset();
        self.comp.reset();
        self.grid = 0;
        self.activity = 0.0;
        self.primed = false;
        self.patch = self.target;
        self.cur = PostCtl::target(&self.target);
        self.delay_samples_cur = self.delay_samples;
        self.apply_ctl();
    }

    fn set(&mut self, steps: &[i32], _song: &Song) {
        let target = PianoPatch::from_steps(steps);
        if !self.primed {
            self.patch = target;
            self.target = target;
            self.cur = PostCtl::target(&target);
            self.delay_samples_cur = self.delay_samples;
            self.apply_ctl();
            self.primed = true;
        } else {
            self.target = target;
        }
    }

    fn telemetry(&self, telemetry: &dyn TelemetrySink) {
        let mut keys = [0.0; 128];
        self.player.strengths(&mut keys);
        telemetry.curve(0, &keys);
    }

    fn player(&mut self) -> (&mut Player<Self::Voice>, &PianoPatch) {
        (&mut self.player, &self.patch)
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        let n = left.len().min(right.len());
        if n == 0 {
            return;
        }
        left[..n].fill(0.0);
        right[..n].fill(0.0);
        self.player.render(&self.patch, &mut left[..n], &mut right[..n]);

        for i in 0..n {
            if self.grid == 0 {
                self.smooth_grid();
            }
            self.grid = (self.grid + 1) % GRID;

            let mut l = left[i];
            let mut r = right[i];

            // 1. Sympathetic string bank driven by the summed dry output.
            let send = self.cur.sym_send;
            if send > 1.0e-5 {
                let (sl, sr) = self.sym.process(0.5 * (l + r) * send);
                l += sl;
                r += sr;
            } else {
                let _ = self.sym.process(0.0);
            }

            // 2. Soundboard/cabinet body modes.
            let b = self.body.process(0.5 * (l + r));
            l += b * 0.55;
            r += b * 0.55;

            // 3. Global tone tilt then lid low-pass.
            l = self.tilt_l.process(l);
            r = self.tilt_r.process(r);
            l = self.lid_l.process(l);
            r = self.lid_r.process(r);

            // 4. Stereo width (mid/side); width 0 is exact mono.
            let w = self.cur.width;
            let mid = 0.5 * (l + r);
            let side = 0.5 * (l - r) * w;
            l = mid + side;
            r = mid - side;

            // 5. Stereo chorus.
            let (cl, cr) = self.chorus.process_stereo(l, r);
            l = cl;
            r = cr;

            // 6. Stereo delay with cross feedback.
            let ds = self.delay_samples_cur;
            let tl = self.delay_l.read_linear(ds);
            let tr = self.delay_r.read_linear(ds);
            let fb = self.cur.delay_fb;
            self.delay_l.write(l + fb * tr);
            self.delay_r.write(r + fb * tl);
            let dm = self.cur.delay_mix;
            l += tl * dm;
            r += tr * dm;

            // 7. Room early reflections and FDN hall.
            let space = self.cur.space;
            if space > 1.0e-5 {
                let mono = 0.5 * (l + r);
                let (el, er) = self.room.process_stereo(mono);
                let eg = space * self.cur.room * 0.8;
                l += el * eg;
                r += er * eg;
                let (wl, wr) = self.reverb.process_stereo(l, r);
                let wg = space * self.cur.reverb * 1.1;
                l += wl * wg;
                r += wr * wg;
            } else {
                let _ = self.room.process_stereo(0.0);
                let _ = self.reverb.process_stereo(0.0, 0.0);
            }

            // 8. Drive, compressor, output gain, soft safety ceiling.
            l = self.drive.process(l);
            r = self.drive.process(r);
            let (cl, cr) = self.comp.process_stereo(l, r);
            let g = self.cur.output;
            (l, r) = self.finish.process(cl * g, cr * g);
            l = flush(l);
            r = flush(r);
            left[i] = l;
            right[i] = r;

            let a = l.abs().max(r.abs());
            self.activity = if a > self.activity { a } else { self.activity * self.act_decay };
            if self.activity < 1.0e-7 {
                self.activity = 0.0;
            }
        }
    }

    fn ringing(&self) -> bool {
        self.player.playing() || self.activity > 1.0e-4
    }

    fn latency(&self) -> u32 {
        0
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Plugin metadata.

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-grand-piano";
    const VST3_ID: [u8; 16] = [0x62, 0x63, 0xf8, 0x41, 0xb1, 0xcf, 0x35, 0x0a, 0xdf, 0xde, 0xac, 0x3c, 0x09, 0x25, 0xc3, 0x16];
    const CLAP_FEATURES: &'static [aq_suite::nih_plug::prelude::ClapFeature] = &[
        aq_suite::nih_plug::prelude::ClapFeature::Instrument,
        aq_suite::nih_plug::prelude::ClapFeature::Synthesizer,
        aq_suite::nih_plug::prelude::ClapFeature::Stereo,
    ];
    const VST3_KIND: &'static [aq_suite::nih_plug::prelude::Vst3SubCategory] = &[
        aq_suite::nih_plug::prelude::Vst3SubCategory::Instrument,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Synth,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Piano,
        aq_suite::nih_plug::prelude::Vst3SubCategory::Stereo,
    ];
}
impl AqInstrumentPlugin for Plugin {
    type Dsp = GrandPianoDsp;
}

// ---------------------------------------------------------------------------------------------------------------
// Tests.

#[cfg(test)]
mod tests {
    use super::*;
    use aq_dsp::testutil::dominant_frequency_in_band;
    use aq_suite::audit::{high_band_db, null_db, peak_db, rms, Stereo};
    use aq_suite::bench::{chord, render_instrument, TimedMidi};
    use aq_suite::core::MidiMsg;
    use aq_suite::gate1::{InstProfile, audit_instrument};
    use aq_suite::presets::resolve_params;
    use aq_ui::AqBinding;

    const PROFILE: InstProfile = InstProfile {
        pitched: true,
        max_peak: 1.0,
        tail_s: 8.0,
        presets: (25, 40),
        min_rms: 0.002,
        latency_48k: 0,
    };

    fn steps_with(changes: &[(&str, &str)]) -> Vec<i32> {
        let mut steps: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        for (id, text) in changes {
            let k = PARAMS.iter().position(|p| p.id == *id).unwrap_or_else(|| panic!("missing param {id}"));
            steps[k] = PARAMS[k].parse(text).unwrap_or_else(|| panic!("{id} cannot be {text}"));
        }
        steps
    }

    fn render(steps: &[i32], key: u8, velocity: f32, hold: f32, total: f32) -> Stereo {
        let rate = 48_000.0;
        let ev = chord(&[key], velocity, 0, (rate * hold) as usize);
        render_instrument::<GrandPianoDsp>(rate, &PARAMS, steps, (rate * total) as usize, 128, &ev)
    }

    fn base() -> Vec<i32> {
        PARAMS.iter().map(|p| p.start).collect()
    }

    #[test]
    fn spec_declaration_is_valid_and_metadata_matches_the_catalog() {
        AQ.validate().expect("AQ Grand Piano spec is valid");
        assert_eq!(AQ.name, "AQ Grand Piano");
        assert_eq!(AQ.short, "Grand Piano");
        assert_eq!(AQ.category, "Keys");
        assert_eq!(AQ.family, aq_ui::Family::Piano);
        assert_eq!(AQ.size, aq_ui::SizeClass::Instrument);
        assert!(AQ.keyboard);
        assert!(AQ.macros.len() >= 4 && AQ.macros.len() <= 8);
        assert!(AQ.tabs.len() >= 2);
        assert_eq!(AQ.power_param, Some("bypass"));
        assert_eq!(Plugin::CLAP_ID, "com.aquila.studio.aq-grand-piano");
        assert_eq!(PRESETS.len(), 32, "catalog requires at least 32 factory presets");
        let _ = AqBinding::new(&AQ, aq_ui::AqPresetBank::from_entries(&AQ, PRESETS));
    }

    #[test]
    fn gate1_grand_piano_passes_the_shared_instrument_audit() {
        let report = audit_instrument::<GrandPianoDsp>("AQ Grand Piano", &PARAMS, PRESETS, &PROFILE);
        assert_eq!(report.preset_count, 32);
        assert!(report.note_rms >= PROFILE.min_rms, "note rms {}", report.note_rms);
        assert!(report.bend > 1.07, "pitch bend ratio {}", report.bend);
        assert!(report.sustain_gain > 1.15, "sustain gain {}", report.sustain_gain);
        assert_eq!(report.latency_48k, 0);
    }

    #[test]
    fn presets_are_complete_distinct_and_audible() {
        let presets = resolve_params(&PARAMS, PRESETS);
        assert_eq!(presets.len(), 32);
        let ev = chord(&[60, 64, 67], 0.85, 0, 2400);
        let raw = render_instrument::<GrandPianoDsp>(48_000.0, &PARAMS, &base(), 7200, 128, &ev);
        let renders: Vec<Stereo> = presets
            .iter()
            .map(|p| render_instrument::<GrandPianoDsp>(48_000.0, &PARAMS, &p.steps, 7200, 128, &ev))
            .collect();
        for (k, p) in presets.iter().enumerate() {
            assert!(rms(&renders[k].l) > 0.001, "preset {:?} is silent", p.name);
            assert!(renders[k].peak() < 4.0, "preset {:?} peaks at {:.2}", p.name, renders[k].peak());
            assert_ne!(p.steps, base(), "preset {:?} equals the default parameter state", p.name);
            let diff_default = null_db(&renders[k].l, &raw.l).max(null_db(&renders[k].r, &raw.r));
            assert!(diff_default > -28.0, "preset {:?} is indistinguishable from the default sound ({diff_default:.1} dB)", p.name);
        }
        // Every pair is a different sound.
        for a in 0..presets.len() {
            for b in (a + 1)..presets.len() {
                let diff = null_db(&renders[a].l, &renders[b].l).max(null_db(&renders[a].r, &renders[b].r));
                assert!(diff > -20.0, "presets {:?} and {:?} are too similar ({diff:.1} dB)", presets[a].name, presets[b].name);
            }
        }
    }

    #[test]
    fn pitch_matches_equal_temperament_and_bend_holds_through_the_tail() {
        let rate = 48_000.0;
        for (key, hz) in [(69u8, 440.0f32), (60, 261.6256), (48, 130.8128)] {
            let out = render(&base(), key, 0.8, 0.6, 0.8);
            let f = dominant_frequency_in_band(&out.l[4800..38_400], rate, (hz * 0.8) as f32, (hz * 1.25) as f32);
            assert!((f / hz - 1.0).abs() < 0.008, "key {key}: measured {f:.2} Hz, expected {hz:.2} Hz");
        }
        // Bend up then down: the detected fundamental moves in the expected direction and back.
        let ev_up = [
            TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 69, velocity: 0.8 } },
            TimedMidi { frame: 2000, msg: MidiMsg::PitchBend { value: 1.0 } },
            TimedMidi { frame: 14_400, msg: MidiMsg::NoteOff { key: 69 } },
        ];
        let out = render_instrument::<GrandPianoDsp>(rate, &PARAMS, &base(), 30_720, 128, &ev_up);
        let before = dominant_frequency_in_band(&out.l[480..1900], rate, 380.0, 520.0);
        let after = dominant_frequency_in_band(&out.l[20_000..28_000], rate, 380.0, 560.0);
        assert!((before - 440.0).abs() < 3.0, "before bend {before:.2}");
        assert!(after > 485.0 && after < 500.0, "after +2 st bend {after:.2} (expected ~493.9 Hz)");
    }

    #[test]
    fn velocity_layers_change_level_and_brightness() {
        let rate = 48_000.0;
        let soft = render(&base(), 60, 0.25, 0.5, 0.6);
        let hard = render(&base(), 60, 0.95, 0.5, 0.6);
        let (sr, hr) = (rms(&soft.l[2400..24_000]), rms(&hard.l[2400..24_000]));
        assert!(hr > sr * 2.5, "velocity must drive loudness: soft {sr:.4} hard {hr:.4}");
        let sb = high_band_db(&soft.l[2400..24_000], rate, 1800.0);
        let hb = high_band_db(&hard.l[2400..24_000], rate, 1800.0);
        assert!(hb > sb + 2.0, "hard velocity must be brighter: soft {sb:.2} dB hard {hb:.2} dB");

        // Soft velocity mode is darker than Bright at the same delivered velocity.
        let soft_mode = render(&steps_with(&[("velocity", "Soft")]), 60, 0.9, 0.5, 0.6);
        let bright_mode = render(&steps_with(&[("velocity", "Bright")]), 60, 0.9, 0.5, 0.6);
        let s_mode = high_band_db(&soft_mode.l[2400..24_000], rate, 1800.0);
        let b_mode = high_band_db(&bright_mode.l[2400..24_000], rate, 1800.0);
        assert!(b_mode > s_mode + 2.0, "velocity curve: Soft {s_mode:.2} dB vs Bright {b_mode:.2} dB");

        // Hammer and felt shape the same note.
        let soft_hammer = render(&steps_with(&[("hammer", "0")]), 60, 0.85, 0.5, 0.6);
        let hard_hammer = render(&steps_with(&[("hammer", "100")]), 60, 0.85, 0.5, 0.6);
        let sh = high_band_db(&soft_hammer.l[2400..24_000], rate, 1800.0);
        let hh = high_band_db(&hard_hammer.l[2400..24_000], rate, 1800.0);
        assert!(hh > sh + 2.0, "hammer hardness: {sh:.2} vs {hh:.2} dB");
        let soft_felt = render(&steps_with(&[("felt", "0")]), 60, 0.85, 0.5, 0.6);
        let hard_felt = render(&steps_with(&[("felt", "100")]), 60, 0.85, 0.5, 0.6);
        let sf = high_band_db(&soft_felt.l[2400..24_000], rate, 1800.0);
        let hf = high_band_db(&hard_felt.l[2400..24_000], rate, 1800.0);
        assert!(hf < sf - 2.0, "felt must soften the spectrum: {sf:.2} vs {hf:.2} dB");
    }

    #[test]
    fn stiffness_inharmonicity_and_stretch_move_upper_partials() {
        let rate = 48_000.0;
        // C3: 8th partial around 1.0-1.1 kHz; high-string stiffness puts it above the harmonic ratio.
        for stretch in ["0", "100"] {
            let out = render(&steps_with(&[("stretch", stretch), ("hammer", "90"), ("felt", "0"), ("velocity", "Bright")]), 48, 0.95, 1.2, 1.3);
            let win = &out.l[4800..52_800];
            let harmonic = 8.0 * 130.8128;
            let measured = dominant_frequency_in_band(win, rate, 1000.0, 1120.0);
            assert!(measured > harmonic * 1.001, "stretch {stretch}: 8th partial {measured:.1} Hz should be above the harmonic {harmonic:.1} Hz");
            eprintln!("stretch {stretch}: 8th partial peak {measured:.2} Hz");
        }
        let low = render(&steps_with(&[("stretch", "0"), ("hammer", "90"), ("felt", "0"), ("velocity", "Bright")]), 48, 0.95, 1.2, 1.3);
        let high = render(&steps_with(&[("stretch", "100"), ("hammer", "90"), ("felt", "0"), ("velocity", "Bright")]), 48, 0.95, 1.2, 1.3);
        let f_low = dominant_frequency_in_band(&low.l[4800..52_800], rate, 1000.0, 1120.0);
        let f_high = dominant_frequency_in_band(&high.l[4800..52_800], rate, 1000.0, 1140.0);
        assert!(f_high - f_low > 8.0, "stretch must raise the upper partial: {f_low:.2} -> {f_high:.2} Hz");
    }

    #[test]
    fn lid_tone_and_room_colour_the_spectrum() {
        let rate = 48_000.0;
        let closed = render(&steps_with(&[("lid", "Closed")]), 60, 0.85, 0.6, 0.8);
        let half = render(&steps_with(&[("lid", "Half")]), 60, 0.85, 0.6, 0.8);
        let open = render(&steps_with(&[("lid", "Open")]), 60, 0.85, 0.6, 0.8);
        let win = 2400..28_800;
        let c = high_band_db(&closed.l[win.clone()], rate, 1500.0);
        let h = high_band_db(&half.l[win.clone()], rate, 1500.0);
        let o = high_band_db(&open.l[win.clone()], rate, 1500.0);
        assert!(o > h + 2.0 && h > c + 2.0, "lid must open the top: closed {c:.2}, half {h:.2}, open {o:.2} dB");

        let dark = render(&steps_with(&[("tone", "-100")]), 60, 0.85, 0.6, 0.8);
        let bright = render(&steps_with(&[("tone", "100")]), 60, 0.85, 0.6, 0.8);
        let d = high_band_db(&dark.l[win.clone()], rate, 1500.0);
        let b = high_band_db(&bright.l[win], rate, 1500.0);
        assert!(b > d + 3.0, "tone tilt: dark {d:.2} dB vs bright {b:.2} dB");

        // Room and hall are real sends, not decoration.
        let dry = render(&steps_with(&[("space", "0")]), 60, 0.85, 0.4, 1.4);
        let roomy = render(&steps_with(&[("space", "100"), ("room", "100"), ("reverb", "0")]), 60, 0.85, 0.4, 1.4);
        let hall = render(&steps_with(&[("space", "100"), ("room", "0"), ("reverb", "100")]), 60, 0.85, 0.4, 1.4);
        let tail = 4800 * 5..4800 * 8; // ~0.5-0.8 s: after the key is up at 0.4 s
        assert!(rms(&roomy.l[tail.clone()]) > rms(&dry.l[tail.clone()]) * 1.5, "room send is inaudible");
        assert!(rms(&hall.l[tail.clone()]) > rms(&dry.l[tail]) * 1.5, "hall send is inaudible");
    }

    #[test]
    fn sympathetic_resonance_and_pedal_ring_after_the_key_is_released() {
        let rate = 48_000.0;
        let ev = chord(&[60], 0.85, 0, 9600); // key up at 0.2 s
        let off = render_instrument::<GrandPianoDsp>(rate, &PARAMS, &steps_with(&[("strings", "0"), ("space", "0")]), 72_000, 128, &ev);
        let on = render_instrument::<GrandPianoDsp>(rate, &PARAMS, &steps_with(&[("strings", "100"), ("resonance", "90"), ("pedal", "100"), ("space", "0")]), 72_000, 128, &ev);
        let quiet = steps_with(&[("strings", "100"), ("resonance", "90"), ("pedal", "0"), ("space", "0")]);
        let low_pedal = render_instrument::<GrandPianoDsp>(rate, &PARAMS, &quiet, 72_000, 128, &ev);
        let win = 4800 * 5..4800 * 12; // 0.5 s .. 1.2 s, after release at 0.2 s
        let (r_off, r_on, r_low) = (rms(&off.l[win.clone()]), rms(&on.l[win.clone()]), rms(&low_pedal.l[win.clone()]));
        assert!(r_off > 1e-6);
        assert!(r_on > r_off * 1.6, "sympathetic strings must ring after release: {r_on:.5} vs {r_off:.5}");
        assert!(r_on > r_low * 1.15, "pedal amount must deepen the sympathetic bloom: {r_on:.5} vs {r_low:.5}");

        // Real CC64 sustain: the Player holds the note while the pedal is down, then lets it go.
        let rate_i = rate as usize;
        let no_pedal = chord(&[60], 0.9, 0, rate_i * 12 / 100);
        let ped = [
            TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.9 } },
            TimedMidi { frame: 100, msg: MidiMsg::Control { cc: 64, value: 1.0 } },
            TimedMidi { frame: rate_i * 12 / 100, msg: MidiMsg::NoteOff { key: 60 } },
            TimedMidi { frame: rate_i * 38 / 100, msg: MidiMsg::Control { cc: 64, value: 0.0 } },
        ];
        let a = render_instrument::<GrandPianoDsp>(rate, &PARAMS, &base(), rate_i / 2, 128, &no_pedal);
        let b = render_instrument::<GrandPianoDsp>(rate, &PARAMS, &base(), rate_i / 2, 128, &ped);
        let (a0, a1) = (rate_i * 18 / 100, rate_i * 32 / 100);
        assert!(rms(&b.l[a0..a1]) > rms(&a.l[a0..a1]) * 1.5, "CC64 must hold the released note");
    }

    #[test]
    fn release_damper_attack_and_noise_are_real() {
        let short = render(&steps_with(&[("release", "50 ms"), ("damper", "100")]), 60, 0.85, 0.15, 1.2);
        let long = render(&steps_with(&[("release", "4000 ms"), ("damper", "0")]), 60, 0.85, 0.15, 1.2);
        let win = 4800 * 4..4800 * 9; // 0.4..0.9 s
        assert!(rms(&long.l[win.clone()]) > rms(&short.l[win.clone()]) * 4.0, "release/damper must change the decay");

        let fast_attack = render(&steps_with(&[("attack", "1 ms"), ("felt", "0")]), 60, 0.85, 0.6, 0.7);
        let slow_attack = render(&steps_with(&[("attack", "200 ms"), ("felt", "100")]), 60, 0.85, 0.6, 0.7);
        let early = 0..1200; // first 25 ms
        assert!(rms(&slow_attack.l[early.clone()]) < rms(&fast_attack.l[early]), "slow attack must soften the onset");

        let noisy = render(&steps_with(&[("noise", "100"), ("felt", "80")]), 60, 0.9, 0.3, 0.35);
        let clean = render(&steps_with(&[("noise", "0"), ("felt", "80")]), 60, 0.9, 0.3, 0.35);
        let diff = null_db(&noisy.l[..4800], &clean.l[..4800]);
        assert!(diff > -30.0, "noise must add a real hammer/felt burst ({diff:.1} dB)");
    }

    #[test]
    fn motion_width_chorus_delay_drive_and_comp_are_audible() {
        let base_out = render(&base(), 60, 0.85, 0.7, 0.9);
        // Width 0 is exact mono; width 100 opens the side signal.
        let mono = render(&steps_with(&[("width", "0"), ("chorus", "0"), ("space", "0"), ("delay", "0")]), 60, 0.85, 0.7, 0.9);
        let max_side = mono.l.iter().zip(&mono.r).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
        assert!(max_side < 1e-6, "width 0 must be mono, side peak {max_side}");
        let narrow = render(&steps_with(&[("width", "60"), ("chorus", "0"), ("space", "0"), ("delay", "0")]), 60, 0.85, 0.7, 0.9);
        let wide = render(&steps_with(&[("width", "100"), ("chorus", "0"), ("space", "0"), ("delay", "0")]), 60, 0.85, 0.7, 0.9);
        let side = |o: &Stereo| -> f64 {
            let s: Vec<f32> = o.l.iter().zip(&o.r).map(|(a, b)| 0.5 * (a - b)).collect();
            rms(&s)
        };
        assert!(side(&wide) > side(&narrow) * 1.3, "width must open the stereo image: {:.5} -> {:.5}", side(&narrow), side(&wide));
        let mono_motion = render(&steps_with(&[("motion", "0")]), 60, 0.85, 0.7, 0.9);
        let moved = render(&steps_with(&[("motion", "100")]), 60, 0.85, 0.7, 0.9);
        assert!(null_db(&moved.l, &mono_motion.l).max(null_db(&moved.r, &mono_motion.r)) > -25.0, "motion must move the sound");

        for (id, on) in [
            ("chorus", "100"),
            ("delay", "100"),
            ("space", "100"),
            ("drive", "100"),
            ("comp", "100"),
            ("output", "-18"),
            ("output", "6"),
        ] {
            let changed = render(&steps_with(&[(id, on)]), 60, 0.9, 0.7, 1.2);
            let d = null_db(&changed.l, &base_out.l).max(null_db(&changed.r, &base_out.r));
            assert!(d > -35.0, "{id}={on} must change the sound ({d:.1} dB)");
        }
        // Delay tail continues after the release; reverb tail too.
        let dry = render(&steps_with(&[("space", "0"), ("delay", "0")]), 60, 0.85, 0.25, 1.6);
        let wet = render(&steps_with(&[("space", "0"), ("delay", "100"), ("reverb", "0")]), 60, 0.85, 0.25, 1.6);
        let tail = 4800 * 8..4800 * 14;
        assert!(rms(&wet.l[tail.clone()]) > rms(&dry.l[tail]) * 2.0, "delay must leave an audible tail");
    }

    #[test]
    fn mod_wheel_and_aftertouch_are_audible_controls() {
        let rate = 48_000.0;
        let ev0 = [TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.85 } }];
        let mut ev1 = vec![ev0[0]];
        ev1.push(TimedMidi { frame: 500, msg: MidiMsg::Control { cc: 1, value: 1.0 } });
        let a = render_instrument::<GrandPianoDsp>(rate, &PARAMS, &base(), 28_800, 128, &ev0);
        let b = render_instrument::<GrandPianoDsp>(rate, &PARAMS, &base(), 28_800, 128, &ev1);
        assert!(null_db(&a.l, &b.l).max(null_db(&a.r, &b.r)) > -25.0, "CC1 must be audible");
        // Raising the Mod Wheel sensitivity and Vibrato parameters changes the same CC1 phrase further.
        let sens0 = render_instrument::<GrandPianoDsp>(rate, &PARAMS, &steps_with(&[("mod_wheel", "0")]), 28_800, 128, &ev1);
        let sens100 = render_instrument::<GrandPianoDsp>(rate, &PARAMS, &steps_with(&[("mod_wheel", "100")]), 28_800, 128, &ev1);
        assert!(null_db(&sens0.l, &sens100.l) > -25.0, "mod_wheel depth must change the CC1 response");
        let vib0 = render(&steps_with(&[("vibrato", "0")]), 60, 0.8, 0.6, 0.7);
        let vib100 = render(&steps_with(&[("vibrato", "100")]), 60, 0.8, 0.6, 0.7);
        assert!(null_db(&vib0.l, &vib100.l) > -25.0, "vibrato must change the tone");
        let lfo0 = render(&steps_with(&[("lfo_rate", "8 Hz"), ("lfo_depth", "100")]), 60, 0.8, 0.6, 0.7);
        let lfo1 = render(&steps_with(&[("lfo_rate", "0.1 Hz"), ("lfo_depth", "100")]), 60, 0.8, 0.6, 0.7);
        assert!(null_db(&lfo0.l, &lfo1.l) > -30.0, "LFO rate must change the modulation");

        // Aftertouch via the real Player channel-pressure event: renders a held note with pressure 0 vs 0.9.
        let render_pressure = |pressure: f32| -> Stereo {
            let steps = steps_with(&[("aftertouch", "100")]);
            let mut dsp = GrandPianoDsp::new(rate);
            dsp.set(&steps, &Song::default());
            dsp.reset();
            {
                let (player, patch) = dsp.player();
                player.note_on(60, 0, None, 0.85, patch);
                if pressure > 0.0 {
                    let ev = aq_suite::nih_plug::prelude::NoteEvent::<()>::MidiChannelPressure { timing: 0, channel: 0, pressure };
                    player.event(&ev, patch);
                }
            }
            let mut out = Stereo::silence(28_800);
            let mut at = 0;
            while at < 28_800 {
                let to = (at + 64).min(28_800);
                let mut l = [0.0f32; 64];
                let mut r = [0.0f32; 64];
                dsp.render(&mut l[..to - at], &mut r[..to - at]);
                out.l[at..to].copy_from_slice(&l[..to - at]);
                out.r[at..to].copy_from_slice(&r[..to - at]);
                at = to;
            }
            out
        };
        let p0 = render_pressure(0.0);
        let p9 = render_pressure(0.9);
        assert!(null_db(&p0.l, &p9.l).max(null_db(&p0.r, &p9.r)) > -25.0, "aftertouch must open the tone");
    }

    #[test]
    fn sixteen_note_chord_is_bounded_and_all_notes_release() {
        let rate = 48_000.0;
        let keys: Vec<u8> = (48..64).collect();
        let ev = chord(&keys, 1.0, 0, 4800);
        let out = render_instrument::<GrandPianoDsp>(rate, &PARAMS, &base(), 307_200, 128, &ev);
        let pk = out.peak();
        let one = render(&base(), 60, 0.8, 0.35, 0.5);
        eprintln!("16-note chord peak {pk:.3}; single C4 peak {:.3}, rms {:.4}", one.peak(), rms(&one.l[..16_800]));
        assert!(pk < 4.0, "16-note chord peak {pk:.2} should stay well below the safe limit");
        let tail = 249_600..307_200;
        assert!(rms(&out.l[tail.clone()]) < 1e-4, "tail after 5.2 s should be silent, rms {:.6}", rms(&out.l[tail]));
        assert!(peak_db(&out.l) < 12.0);
    }

    #[test]
    fn every_parameter_changes_the_sound_in_its_own_scenario() {
        let rate = 48_000.0;
        let steady = |steps: &[i32], ev: &[TimedMidi]| render_instrument::<GrandPianoDsp>(rate, &PARAMS, steps, 28_800, 128, ev);
        let plain = vec![TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.85 } }];
        let mut wheeled = plain.clone();
        wheeled.push(TimedMidi { frame: 300, msg: MidiMsg::Control { cc: 1, value: 1.0 } });
        let releaser = chord(&[60], 0.85, 0, 9600);
        let base_plain = steady(&base(), &plain);
        let base_wheel = steady(&base(), &wheeled);
        let base_rel = steady(&base(), &releaser);

        for (k, param) in PARAMS.iter().enumerate() {
            if k == 0 || k == P_AFTERTOUCH {
                continue; // bypass is the wrapper's job; aftertouch is covered above with a pressure event
            }
            let (lo, hi) = match param.scale {
                Scale::Even { steps, .. } => (0, steps),
                Scale::Ratio { .. } => (0, 600),
                Scale::Names(n) => (0, n.len() as i32 - 1),
            };
            let probe = if param.start == lo { hi } else { lo };
            let mut steps = base();
            steps[k] = probe;
            let (out, baseline) = if k == P_MOD_WHEEL {
                (steady(&steps, &wheeled), &base_wheel)
            } else if k == P_RELEASE || k == P_DAMPER {
                (steady(&steps, &releaser), &base_rel)
            } else {
                (steady(&steps, &plain), &base_plain)
            };
            let d = null_db(&out.l, &baseline.l).max(null_db(&out.r, &baseline.r));
            assert!(d > -40.0, "parameter {} ({:?}) at step {probe} is inaudible: {d:.1} dB", param.id, param.name);
        }
    }

    #[test]
    fn switching_presets_while_a_chord_rings_stays_smooth_and_finite() {
        let rate = 48_000.0;
        let presets = resolve_params(&PARAMS, PRESETS);
        let (a, b) = (&presets[0].steps, &presets[23].steps); // Concert Grand -> Hydra Pad
        let frames = 72_000usize;
        let switch = 24_000usize;
        let mut dsp = GrandPianoDsp::new(rate);
        dsp.set(a, &Song::default());
        dsp.reset();
        {
            let (player, patch) = dsp.player();
            for key in [60u8, 64, 67] {
                player.note_on(key, 0, None, 0.85, patch);
            }
        }
        let mut out = Stereo::silence(frames);
        let mut at = 0usize;
        while at < frames {
            let to = (at + 64).min(frames);
            dsp.set(if at < switch { a } else { b }, &Song::default());
            dsp.render(&mut out.l[at..to], &mut out.r[at..to]);
            at = to;
        }
        assert!(out.iter().all(|v| v.is_finite()), "preset switch produced non-finite samples");
        assert!(out.peak() < 4.0, "preset switch peak {:.2}", out.peak());
        let around = Stereo { l: out.l[switch - 2400..switch + 4800].to_vec(), r: out.r[switch - 2400..switch + 4800].to_vec() };
        let jump = aq_suite::audit::max_step(&around);
        assert!(jump < 0.45, "preset switch clicks: max adjacent jump {jump:.3}");
        assert!(rms(&out.l[switch..switch + 24_000]) > 0.003, "sound must continue after the preset switch");
    }

    #[test]
    fn output_is_block_size_independent_and_reset_is_silent() {
        let rate = 48_000.0;
        let ev = chord(&[60, 64, 67, 72], 0.8, 0, 9600);
        let frames = 19_200usize;
        let reference = render_instrument::<GrandPianoDsp>(rate, &PARAMS, &base(), frames, 64, &ev);
        for block in [1usize, 7, 137, 2048] {
            let out = render_instrument::<GrandPianoDsp>(rate, &PARAMS, &base(), frames, block, &ev);
            let d = null_db(&out.l, &reference.l).max(null_db(&out.r, &reference.r));
            assert!(d < -90.0, "block {block} changes the piano by {d:.1} dB");
        }
        let mut dsp = GrandPianoDsp::new(rate);
        dsp.set(&base(), &Song::default());
        dsp.reset();
        {
            let (player, patch) = dsp.player();
            player.note_on(60, 0, None, 0.9, patch);
        }
        let mut l = vec![0.0; 9600];
        let mut r = vec![0.0; 9600];
        let mut at = 0;
        while at < 9600 {
            let to = (at + 64).min(9600);
            dsp.render(&mut l[at..to], &mut r[at..to]);
            at = to;
        }
        assert!(l.iter().any(|v| v.abs() > 1e-3), "note should sound before reset");
        dsp.reset();
        let mut l = vec![0.0; 4096];
        let mut r = vec![0.0; 4096];
        let mut at = 0;
        while at < 4096 {
            let to = (at + 64).min(4096);
            dsp.render(&mut l[at..to], &mut r[at..to]);
            at = to;
        }
        let pk = l.iter().chain(&r).fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(pk < 1e-6, "reset must silence the piano, residual {pk:.7}");
    }

    #[test]
    fn screenshots_when_requested() {
        let Ok(dir) = std::env::var("AQ_SHOT_DIR") else { return; };
        let dir = std::path::Path::new(&dir).join("aq-grand-piano");
        let issues = aq_suite::shots::shots_inst::<Plugin>(&dir);
        assert!(issues.is_empty(), "layout issues: {issues:#?}");
    }

    #[test]
    fn every_string_of_the_piano_is_played_where_it_lies() {
        for k in [0usize, 12, 26, 39, 60, 87] {
            let (set, play) = aq_suite::picture::pressed::<Plugin>(act, &[("lid", 2)], |r| { let y = r.bottom() - 6.0; (place(r, k, y).clamp(r.x + 1.0, r.right() - 92.0), y) });
            assert!(set.is_empty());
            let key = play.expect("a string").0;
            assert!(key.abs_diff((LOWEST + k) as u8) <= if k > 80 { 12 } else { 1 }, "{k}: {key}");
        }
    }

    #[test]
    fn every_tab_is_one_clean_row() { aq_suite::picture::every_tab::<Plugin>(); }
}
