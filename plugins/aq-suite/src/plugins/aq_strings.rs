// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! AQ Strings — chamber and symphonic string ensemble (violins, violas, cellos and double basses) built from
//! original spectral/physical synthesis: a detuned PolyBLEP bowed-string saw ensemble runs through body-resonator
//! banks (violin/viola/cello/bass body modes) with rosin bow noise, bow-pressure dynamics, delayed vibrato and slow
//! ensemble drift; pizzicato uses a digital waveguide (Karplus–Strong) pluck per desk, spiccato a short bowed bounce,
//! tremolo a bowed tremolo amplitude law, and legato a portamento-assisted soft bow change.
//!
//! Primary sources (equations and ideas only; all code here is original Rust):
//! - J. O. Smith III, *Physical Audio Signal Processing* / *String Modeling* (CCRMA): digital waveguide string,
//!   loss filter, pick position; extended Karplus–Strong plucked-string model.
//!   <https://ccrma.stanford.edu/~jos/pasp/>, <https://ccrma.stanford.edu/~jos/wiki/waveguide_synthesis/concepts/string-modeling.html>
//! - Karplus & Strong (1983), *Digital synthesis of plucked-string and drum timbres*.
//! - N. H. Fletcher & T. D. Rossing, *The Physics of Musical Instruments*: Helmholtz stick–slip saw excitation, body
//!   resonances of the violin family (A0/B1–/B1+/bridge-hill regions), bow noise and rosin.
//! - J. O. Smith III, *Virtual Acoustic Musical Instruments: Review and Update* (J. New Music Research, 2004).
//! - E. Brandt, *Hard Sync Without Aliasing* (ICMC 2001): PolyBLEP band-limited saw, via `aq_dsp::osc::Oscillator`.
//! - V. Välimäki, *Digital Waveguide Modeling* (Aalto): fractional delay and loop losses.
//! - Shared AQ DSP toolkit `aq-dsp`: KarplusStrong, BodyResonator, Oscillator, Fdn8, Chorus, Compressor, Waveshaper.
//!
//! Articulation is a real parameter (`artic`): Sustain, Legato, Pizzicato, Spiccato, Tremolo. It is latched at note-on
//! (the way section articulation maps work in orchestral libraries), so presets and the Gate 1 parameter sweep exercise
//! every articulation without mid-note re-bowing. CC1 is expression/dynamics plus brightness and vibrato depth; pitch
//! bend is handled by `aquila_synths::Player` (`bend` sets the range); CC64 sustain is handled by `Player`.

use std::f32::consts::TAU;

use aq_dsp::color::Waveshaper;
use aq_dsp::delay::{Chorus, DelayLine, Fdn8};
use aq_dsp::dynamics::{Compressor, CompressorParams, DetectorKind};
use aq_dsp::math::{db_to_lin, equal_power_pan, Rng};
use aq_dsp::osc::{Oscillator, Waveform};
use aq_dsp::physical::{BodyResonator, KarplusStrong};
use aq_suite::core::{AqSynth, ParamView, TelemetrySink};
use aq_suite::presets::PresetTable;
use aq_suite::{AqInstrumentPlugin, AqPluginMeta};
use aq_ui::control::{decibels, names, percent, time};
use aq_ui::power;
use aq_suite::kit::scene::{clear, rgb};
use aq_suite::kit::{faces, scene, stand};
use aq_ui::{AqAct, AqLayout, AqMouse, AqPaint, AqSpec, AqTab, AqTool, Param, Scale};
use os_ui::{Canvas, Font, Rect};
use aquila_synths::{Mode, Note, Player, Song, Start, Voice};

/// Maximum voices held by the shared player (16-note chords plus headroom). Player adds its own spare slots.
const MAX_VOICES: usize = 24;
/// Detuned desks per note (chamber = 2, symphonic = 4).
const DESKS: usize = 4;
const ART_SUSTAIN: u8 = 0;
const ART_LEGATO: u8 = 1;
const ART_PIZZ: u8 = 2;
const ART_SPICCATO: u8 = 3;
const ART_TREMOLO: u8 = 4;
const SQRT2: f32 = std::f32::consts::SQRT_2;
const LN2_1200: f32 = std::f32::consts::LN_2 / 1200.0;

pub const PARAMS: [Param; 28] = [
    // Easy View macros (0..6).
    percent("tone", "Tone", -100, 100, 0),
    time("attack", "Attack", 1.0, 500.0, 410), // 69.9 ms
    time("release", "Release", 40.0, 3000.0, 327), // 420.7 ms
    percent("width", "Width", 0, 100, 70),
    percent("space", "Space", 0, 100, 30),
    percent("motion", "Motion", 0, 100, 20),
    // Edit tab (6..16).
    names("artic", "Articulation", &["Sustain", "Legato", "Pizzicato", "Spiccato", "Tremolo"], 0),
    names("ens", "Ensemble", &["Chamber", "Symphonic"], 1),
    percent("divisi", "Divisi", 0, 100, 50),
    names("section", "Section", &["Full", "Violins", "Violas", "Cellos", "Basses"], 0),
    percent("body", "Body", 0, 100, 55),
    percent("bow", "Bow Noise", 0, 100, 22),
    percent("vibrato", "Vibrato", 0, 100, 35),
    Param { id: "vib_rate", name: "Vib Rate", scale: Scale::Even { min: 3.0, max: 7.5, steps: 45, digits: 1, unit: " Hz", low: "" }, start: 25 },
    names("vel", "Velocity", &["Soft", "Natural", "Bright"], 1),
    decibels("output", "Output", -18, 6, 0),
    // Mod tab (16..22).
    percent("mod_wheel", "Mod Wheel", 0, 100, 70),
    percent("pressure", "Pressure", 0, 100, 40),
    Param { id: "bend", name: "Bend", scale: Scale::Even { min: 0.0, max: 12.0, steps: 12, digits: 0, unit: " st", low: "" }, start: 2 },
    Param { id: "lfo_rate", name: "LFO Rate", scale: Scale::Even { min: 0.5, max: 8.0, steps: 75, digits: 1, unit: " Hz", low: "" }, start: 47 },
    percent("lfo_depth", "LFO Depth", 0, 100, 25),
    time("porta", "Porta", 5.0, 200.0, 357), // 44.9 ms
    // FX tab (22..27).
    percent("chorus", "Chorus", 0, 100, 20),
    percent("delay", "Delay", 0, 100, 0),
    percent("reverb", "Reverb", 0, 100, 25),
    percent("drive", "Drive", 0, 100, 10),
    percent("comp", "Comp", 0, 100, 15),
    // Power (27).
    power("bypass"),
];

pub const MACROS: &[&str] = &["tone", "attack", "release", "width", "space", "motion"];

const TABS: &[AqTab] = &[
    AqTab::new("Sound", &["ens", "divisi", "body", "bow", "vibrato", "vib_rate", "vel", "output"]),
    AqTab::new("Mod", &["mod_wheel", "pressure", "bend", "lfo_rate", "lfo_depth", "porta"]),
    AqTab::new("FX", &["chorus", "delay", "reverb", "drive", "comp"]),
];

const LAYOUT: AqLayout = AqLayout::stage((24, 96), draw, AqTool { params: &["artic", "section"], act });

// ------------------------------------------------------------------------------------------------- the picture

/// Who sits where: the photograph, the name, the keys they can play, and where on the stage (the middle, the foot, the size).
struct Desk { photo: &'static [u8], name: &'static str, keys: (usize, usize), at: (f32, f32, f32) }

static SEATS: [Desk; 4] = [
    Desk { photo: aq_suite::photo!("violins"), name: "Violins", keys: (55, 104), at: (0.155, 0.80, 0.74) },
    Desk { photo: aq_suite::photo!("violas"), name: "Violas", keys: (48, 84), at: (0.375, 0.73, 0.62) },
    Desk { photo: aq_suite::photo!("cellos"), name: "Cellos", keys: (36, 72), at: (0.610, 0.76, 0.70) },
    Desk { photo: aq_suite::photo!("contrabass"), name: "Double Basses", keys: (24, 52), at: (0.845, 0.80, 0.80) },
];
const STRIP: f32 = 34.0;

fn desk(r: Rect, k: usize) -> Rect { let (x, foot, size) = SEATS[k].at; let s = size * r.h; Rect::new(r.x + x * r.w - 0.5 * s, r.y + foot * r.h - s, s, s) }

fn chips(c: &mut Canvas, r: Rect) -> Vec<Rect> {
    let Some(Scale::Names(names)) = PARAMS.iter().find(|q| q.id == "artic").map(|q| q.scale) else { return Vec::new() };
    let wide: Vec<f32> = names.iter().map(|n| c.text_width(Font::new(13).bold(), n) + 26.0).collect();
    let mut x = r.right() - 16.0 - wide.iter().map(|w| w + 6.0).sum::<f32>();
    wide.into_iter().map(|w| { x += w + 6.0; Rect::new(x - w, r.bottom() - STRIP + 5.0, w, 24.0) }).collect()
}

fn draw(p: &mut AqPaint) {
    let r = p.plot;
    let section = p.plain("section").max(0.0) as usize;
    let lit = move |k: usize| section == 0 || section == k + 1;
    let loud: Vec<f32> = SEATS.iter().enumerate().map(|(k, d)| if lit(k) { (d.keys.0..=d.keys.1).map(|n| faces::loud(p, n)).fold(0.0, f32::max).min(1.0) } else { 0.0 }).collect();
    let hot = p.mouse.and_then(|m| (0..4).find(|k| desk(r, *k).contains(m.0, m.1)));
    p.still(section, |c, r| {
        scene::room(c, r, 0x0c0a0a, 0x120d0a, (r.cx(), r.y - 40.0, 0.66 * r.w, clear(0xffb060, 0.20)));
        // Boards of a stage, and a lamp over each desk that plays.
        let back = r.y + 0.60 * r.h;
        c.fill_rect_gradient(Rect::new(r.x, back, r.w, r.bottom() - back), rgb(0x1d130c), rgb(0x0a0705), 0.0);
        for k in -14..=14 { let x = k as f32; c.line(r.cx() + 34.0 * x, back, r.cx() + 92.0 * x, r.bottom(), 1.0, clear(0x000000, 0.42)); }
        for (k, d) in SEATS.iter().enumerate() {
            let q = desk(r, k);
            let light = if lit(k) { 0.80 } else { 0.20 };
            if lit(k) {
                for i in 0..6 { let g = 1.0 + 0.18 * i as f32; c.fill_polygon(&[(q.cx() - 12.0 * g, r.y), (q.cx() + 12.0 * g, r.y), (q.cx() + 0.50 * q.w * g, q.bottom()), (q.cx() - 0.50 * q.w * g, q.bottom())], clear(0xffd9a0, 0.016)); }
                c.fill_radial(Rect::new(q.cx() - 0.62 * q.w, q.bottom() - 12.0, 1.24 * q.w, 28.0), clear(0xffc684, 0.34), clear(0xffc684, 0.0));
            }
            // The basses are two.
            if k == 3 { stand::add(c, Rect::new(q.x - 0.36 * q.w, q.y - 0.02 * q.h, 0.94 * q.w, 0.94 * q.h), d.photo, 0.8 * light, false); }
            stand::add(c, q, d.photo, light, false);
        }
        c.fill_rect_gradient(Rect::new(r.x, r.bottom() - STRIP, r.w, STRIP), clear(0x07080a, 0.55), clear(0x040506, 0.94), 0.0);
        c.line(r.x, r.bottom() - STRIP, r.right(), r.bottom() - STRIP, 1.0, clear(0xffffff, 0.07));
    });
    for (k, v) in loud.iter().enumerate().filter(|(_, v)| **v > 0.003) {
        let q = desk(r, k);
        scene::glow(p.c, q.cx(), q.cy(), 0.66 * q.w, clear(0xffb868, 0.30 * v.sqrt()));
        stand::add(p.c, q, SEATS[k].photo, 0.45 * v.sqrt(), false);
    }
    let white = p.ink(rgb(0xffffff));
    if let Some(k) = hot {
        let q = desk(r, k);
        stand::add(p.c, q, SEATS[k].photo, 0.18, false);
        let w = p.c.text_width(Font::new(13).bold(), SEATS[k].name);
        let x = (q.cx() - 0.5 * w).clamp(r.x + 10.0, r.right() - w - 10.0);
        p.c.fill_rrect(Rect::new(x - 9.0, r.y + 8.0, w + 18.0, 22.0), 11.0, clear(0x000000, 0.72));
        p.c.text(Font::new(13).bold(), x, r.y + 11.0, white, SEATS[k].name);
    }
    p.c.text(Font::new(19).bold(), r.x + 18.0, r.bottom() - STRIP + 6.0, white, if section == 0 { "All Strings" } else { SEATS[(section - 1).min(3)].name });
    let (way, accent, mouse) = (p.plain("artic").max(0.0) as usize, p.ink(p.accent), p.mouse);
    let Some(Scale::Names(names)) = PARAMS.iter().find(|q| q.id == "artic").map(|q| q.scale) else { return };
    for (k, q) in chips(p.c, r).into_iter().enumerate() {
        let (on, over) = (k == way, mouse.is_some_and(|m| q.contains(m.0, m.1)));
        p.c.fill_rrect(q, 12.0, if on { accent.with_alpha(66) } else { white.with_alpha(if over { 30 } else { 12 }) });
        if on { p.c.stroke_rrect(q.inset(0.5), 11.5, 1.0, accent); }
        p.c.text_center(Font::new(13).bold(), q, white.with_alpha(if on { 255 } else { 170 }), names[k]);
    }
}

/// A desk that is pressed plays alone, and once more all of them do.
fn act(a: &mut AqAct) {
    if !matches!(a.mouse, AqMouse::Press { .. }) { return; }
    if let Some(k) = Canvas::new(1, 1, 1.0).ok().and_then(|mut c| chips(&mut c, a.plot).iter().position(|q| q.contains(a.x, a.y))) { a.set.push(("artic", k as i32)); return; }
    let Some(k) = (0..4).find(|k| desk(a.plot, *k).contains(a.x, a.y)) else { return };
    a.set.push(("section", if a.model.plain("section").round() as usize == k + 1 { 0 } else { k as i32 + 1 }));
}

aq_ui::aq_spec! {
    name: "AQ Strings",
    short: "Strings",
    about: "Chamber and symphonic string ensemble with sustain, legato, pizzicato, spiccato and tremolo",
    category: "Strings",
    family: Strings,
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

/// Factory presets (31). Preset 0 is the natural init sound (all defaults); the rest describe complete sounds.
pub const PRESETS: PresetTable = &[
    (
        "Symphonic Sustain",
        &[
            ("tone", "3"), ("body", "58"), ("bow", "24"), ("vibrato", "38"), ("width", "74"), ("space", "34"),
            ("motion", "24"), ("chorus", "22"), ("reverb", "28"), ("comp", "18"),
        ],
    ),
    (
        "Chamber Legato",
        &[
            ("artic", "Legato"), ("ens", "Chamber"), ("divisi", "35"), ("body", "45"), ("bow", "18"),
            ("vibrato", "45"), ("vib_rate", "5.8 Hz"), ("attack", "35 ms"), ("release", "520 ms"), ("width", "55"),
            ("space", "40"), ("motion", "25"), ("porta", "55 ms"), ("chorus", "24"), ("reverb", "30"), ("tone", "5"),
            ("comp", "12"),
        ],
    ),
    (
        "Solo Violin",
        &[
            ("artic", "Legato"), ("ens", "Chamber"), ("divisi", "8"), ("section", "Violins"), ("body", "60"),
            ("bow", "28"), ("vibrato", "55"), ("vib_rate", "5.6 Hz"), ("width", "18"), ("space", "28"), ("motion", "22"),
            ("attack", "55 ms"), ("release", "380 ms"), ("porta", "38 ms"), ("chorus", "8"), ("reverb", "24"),
            ("drive", "12"), ("comp", "18"),
        ],
    ),
    (
        "Cello Section",
        &[
            ("ens", "Chamber"), ("divisi", "40"), ("section", "Cellos"), ("body", "68"), ("bow", "30"),
            ("vibrato", "38"), ("tone", "-22"), ("attack", "85 ms"), ("release", "480 ms"), ("width", "55"),
            ("space", "35"), ("motion", "18"), ("chorus", "16"), ("reverb", "30"), ("comp", "16"), ("output", "-1"),
        ],
    ),
    (
        "Viola Warmth",
        &[
            ("ens", "Chamber"), ("section", "Violas"), ("tone", "-18"), ("body", "70"), ("bow", "24"),
            ("vibrato", "40"), ("attack", "90 ms"), ("release", "520 ms"), ("width", "50"), ("space", "38"),
            ("motion", "20"), ("chorus", "20"), ("reverb", "32"), ("comp", "14"),
        ],
    ),
    (
        "Double Bass Arco",
        &[
            ("ens", "Chamber"), ("divisi", "25"), ("section", "Basses"), ("tone", "-35"), ("body", "72"), ("bow", "35"),
            ("vibrato", "15"), ("attack", "110 ms"), ("release", "600 ms"), ("width", "40"), ("space", "30"),
            ("motion", "10"), ("chorus", "10"), ("reverb", "28"), ("comp", "20"), ("output", "-2"),
        ],
    ),
    (
        "Pizzicato",
        &[
            ("artic", "Pizzicato"), ("ens", "Chamber"), ("divisi", "30"), ("body", "50"), ("bow", "35"),
            ("vibrato", "0"), ("vel", "Bright"), ("tone", "10"), ("width", "55"), ("space", "28"), ("motion", "5"),
            ("attack", "10 ms"), ("chorus", "12"), ("reverb", "25"), ("comp", "15"),
        ],
    ),
    (
        "Pizzicato Basses",
        &[
            ("artic", "Pizzicato"), ("ens", "Chamber"), ("section", "Basses"), ("tone", "-30"), ("body", "70"),
            ("bow", "40"), ("vibrato", "0"), ("width", "35"), ("space", "25"), ("motion", "0"), ("attack", "8 ms"),
            ("comp", "22"), ("output", "6"),
        ],
    ),
    (
        "Spiccato Shorts",
        &[
            ("artic", "Spiccato"), ("ens", "Chamber"), ("tone", "8"), ("bow", "40"), ("body", "45"), ("width", "50"),
            ("space", "30"), ("attack", "6 ms"), ("release", "180 ms"), ("comp", "20"), ("reverb", "28"), ("motion", "10"),
        ],
    ),
    (
        "Spiccato Ostinato",
        &[
            ("artic", "Spiccato"), ("ens", "Symphonic"), ("section", "Violins"), ("tone", "15"), ("bow", "45"),
            ("vel", "Bright"), ("width", "60"), ("space", "32"), ("attack", "5 ms"), ("release", "140 ms"), ("comp", "26"),
            ("drive", "14"), ("reverb", "26"), ("output", "4"),
        ],
    ),
    (
        "Tremolo Tension",
        &[
            ("artic", "Tremolo"), ("ens", "Symphonic"), ("divisi", "65"), ("tone", "12"), ("bow", "32"),
            ("vibrato", "25"), ("vib_rate", "6.2 Hz"), ("lfo_rate", "6.0 Hz"), ("motion", "45"), ("width", "78"),
            ("space", "45"), ("attack", "70 ms"), ("release", "700 ms"), ("reverb", "38"), ("comp", "18"), ("delay", "10"),
        ],
    ),
    (
        "Tremolo Soft",
        &[
            ("artic", "Tremolo"), ("ens", "Chamber"), ("section", "Violas"), ("tone", "-25"), ("bow", "20"),
            ("vibrato", "20"), ("lfo_rate", "4.2 Hz"), ("motion", "30"), ("width", "55"), ("space", "40"),
            ("attack", "120 ms"), ("release", "900 ms"), ("reverb", "42"), ("comp", "12"),
        ],
    ),
    (
        "Cinematic Swell",
        &[
            ("ens", "Symphonic"), ("divisi", "80"), ("tone", "18"), ("body", "65"), ("bow", "30"), ("vibrato", "45"),
            ("motion", "55"), ("width", "92"), ("space", "75"), ("reverb", "70"), ("attack", "260 ms"),
            ("release", "1600 ms"), ("chorus", "34"), ("delay", "22"), ("comp", "16"), ("output", "1"),
        ],
    ),
    (
        "Cinematic Hall",
        &[
            ("ens", "Symphonic"), ("divisi", "70"), ("tone", "5"), ("vibrato", "40"), ("motion", "35"), ("width", "88"),
            ("space", "82"), ("reverb", "65"), ("attack", "150 ms"), ("release", "1400 ms"), ("chorus", "28"),
            ("delay", "26"), ("comp", "14"),
        ],
    ),
    (
        "Mellow Chamber",
        &[
            ("ens", "Chamber"), ("tone", "-35"), ("body", "75"), ("bow", "15"), ("vibrato", "30"), ("attack", "110 ms"),
            ("release", "650 ms"), ("width", "45"), ("space", "35"), ("motion", "15"), ("chorus", "16"), ("reverb", "32"),
            ("comp", "12"),
        ],
    ),
    (
        "Bright Strings",
        &[
            ("ens", "Symphonic"), ("section", "Violins"), ("tone", "32"), ("bow", "26"), ("vibrato", "35"),
            ("attack", "45 ms"), ("release", "350 ms"), ("width", "72"), ("space", "28"), ("motion", "18"),
            ("chorus", "22"), ("reverb", "24"), ("comp", "18"), ("output", "1"),
        ],
    ),
    (
        "Con Sordino",
        &[
            ("ens", "Chamber"), ("tone", "-45"), ("body", "70"), ("bow", "12"), ("vibrato", "25"), ("attack", "130 ms"),
            ("release", "600 ms"), ("width", "48"), ("space", "40"), ("motion", "12"), ("chorus", "18"), ("reverb", "34"),
            ("comp", "14"), ("output", "-1"),
        ],
    ),
    (
        "Airy Divisi",
        &[
            ("ens", "Symphonic"), ("divisi", "100"), ("tone", "22"), ("body", "50"), ("bow", "40"), ("vibrato", "35"),
            ("attack", "120 ms"), ("release", "800 ms"), ("width", "100"), ("space", "55"), ("motion", "35"),
            ("chorus", "30"), ("delay", "12"), ("reverb", "42"), ("comp", "10"),
        ],
    ),
    (
        "Baroque Bow",
        &[
            ("ens", "Chamber"), ("divisi", "20"), ("body", "60"), ("bow", "45"), ("vibrato", "8"), ("vib_rate", "4.2 Hz"),
            ("tone", "8"), ("attack", "25 ms"), ("release", "260 ms"), ("width", "50"), ("space", "28"), ("motion", "5"),
            ("chorus", "8"), ("reverb", "22"), ("comp", "18"),
        ],
    ),
    (
        "Romantic Adagio",
        &[
            ("ens", "Symphonic"), ("divisi", "55"), ("tone", "-12"), ("body", "62"), ("bow", "22"), ("vibrato", "55"),
            ("motion", "35"), ("attack", "180 ms"), ("release", "1100 ms"), ("width", "80"), ("space", "55"),
            ("chorus", "26"), ("reverb", "46"), ("comp", "10"),
        ],
    ),
    (
        "Epic Ensemble",
        &[
            ("ens", "Symphonic"), ("divisi", "90"), ("tone", "20"), ("body", "70"), ("bow", "38"), ("vibrato", "40"),
            ("vel", "Bright"), ("attack", "90 ms"), ("release", "900 ms"), ("width", "95"), ("space", "62"),
            ("motion", "50"), ("chorus", "32"), ("delay", "16"), ("reverb", "52"), ("drive", "18"), ("comp", "22"),
            ("output", "1"),
        ],
    ),
    (
        "Intimate Quartet",
        &[
            ("ens", "Chamber"), ("divisi", "25"), ("tone", "-15"), ("body", "60"), ("bow", "24"), ("vibrato", "38"),
            ("attack", "85 ms"), ("release", "500 ms"), ("width", "42"), ("space", "34"), ("motion", "20"),
            ("chorus", "12"), ("reverb", "30"), ("comp", "14"),
        ],
    ),
    (
        "Trailer Staccato",
        &[
            ("artic", "Spiccato"), ("ens", "Symphonic"), ("tone", "15"), ("body", "60"), ("bow", "50"), ("vel", "Bright"),
            ("attack", "4 ms"), ("release", "120 ms"), ("width", "82"), ("space", "40"), ("motion", "15"), ("chorus", "20"),
            ("reverb", "34"), ("drive", "24"), ("comp", "28"), ("output", "1"),
        ],
    ),
    (
        "Tremolo Suspense",
        &[
            ("artic", "Tremolo"), ("ens", "Symphonic"), ("divisi", "85"), ("tone", "-10"), ("bow", "28"), ("vibrato", "30"),
            ("lfo_rate", "7.2 Hz"), ("vib_rate", "6.4 Hz"), ("motion", "60"), ("width", "90"), ("space", "58"),
            ("attack", "160 ms"), ("release", "1200 ms"), ("chorus", "24"), ("delay", "18"), ("reverb", "48"), ("comp", "14"),
        ],
    ),
    (
        "Nocturne",
        &[
            ("ens", "Chamber"), ("tone", "-28"), ("body", "68"), ("bow", "16"), ("vibrato", "42"), ("vib_rate", "4.8 Hz"),
            ("attack", "140 ms"), ("release", "1000 ms"), ("width", "60"), ("space", "50"), ("motion", "25"),
            ("chorus", "20"), ("reverb", "42"), ("comp", "10"), ("output", "-1"),
        ],
    ),
    (
        "Folk Fiddle",
        &[
            ("ens", "Chamber"), ("divisi", "12"), ("section", "Violins"), ("tone", "15"), ("body", "50"), ("bow", "50"),
            ("vibrato", "30"), ("vib_rate", "5.8 Hz"), ("vel", "Bright"), ("attack", "18 ms"), ("release", "220 ms"),
            ("width", "35"), ("space", "22"), ("motion", "15"), ("chorus", "6"), ("reverb", "18"), ("drive", "15"),
            ("comp", "22"),
        ],
    ),
    (
        "High Violins",
        &[
            ("ens", "Symphonic"), ("divisi", "60"), ("section", "Violins"), ("tone", "25"), ("body", "55"), ("bow", "25"),
            ("vibrato", "42"), ("attack", "60 ms"), ("release", "420 ms"), ("width", "75"), ("space", "36"),
            ("motion", "24"), ("chorus", "24"), ("reverb", "30"), ("comp", "16"),
        ],
    ),
    (
        "Low Strings",
        &[
            ("ens", "Symphonic"), ("divisi", "70"), ("section", "Cellos"), ("tone", "-22"), ("body", "72"), ("bow", "28"),
            ("vibrato", "30"), ("attack", "100 ms"), ("release", "700 ms"), ("width", "80"), ("space", "45"),
            ("motion", "20"), ("chorus", "20"), ("reverb", "38"), ("comp", "18"), ("output", "-1"),
        ],
    ),
    (
        "Wide Scoring",
        &[
            ("ens", "Symphonic"), ("divisi", "95"), ("tone", "8"), ("body", "60"), ("bow", "30"), ("vibrato", "40"),
            ("motion", "40"), ("attack", "130 ms"), ("release", "1000 ms"), ("width", "100"), ("space", "68"),
            ("chorus", "36"), ("delay", "20"), ("reverb", "56"), ("comp", "14"),
        ],
    ),
    (
        "Tight Studio",
        &[
            ("ens", "Chamber"), ("divisi", "15"), ("tone", "-5"), ("body", "45"), ("bow", "14"), ("vibrato", "22"),
            ("attack", "30 ms"), ("release", "240 ms"), ("width", "35"), ("space", "12"), ("motion", "8"), ("chorus", "6"),
            ("reverb", "10"), ("drive", "8"), ("comp", "24"),
        ],
    ),
    (
        "Soft Pizz",
        &[
            ("artic", "Pizzicato"), ("ens", "Chamber"), ("divisi", "45"), ("tone", "-18"), ("body", "60"), ("bow", "30"),
            ("vel", "Soft"), ("width", "60"), ("space", "36"), ("motion", "5"), ("chorus", "16"), ("reverb", "32"),
            ("comp", "12"), ("output", "4"),
        ],
    ),
];

// ---------------------------------------------------------------------------------------------------------------
// Patch: the settings the voices and the FX section read, recomputed on every `set`.

#[derive(Clone, Copy, Debug)]
pub struct StringsPatch {
    pub artic: u8,
    pub symphonic: bool,
    pub divisi: f32,
    pub section: u8,
    pub body: f32,
    pub bow: f32,
    pub vibrato: f32,
    pub vib_rate: f32,
    pub vel_mode: u8,
    pub output_db: f32,
    pub tone: f32,
    pub attack_s: f32,
    pub release_s: f32,
    pub width: f32,
    pub space: f32,
    pub motion: f32,
    pub mod_wheel: f32,
    pub pressure: f32,
    pub lfo_rate: f32,
    pub lfo_depth: f32,
    pub chorus: f32,
    pub delay: f32,
    pub reverb: f32,
    pub drive: f32,
    pub comp: f32,
}

impl Default for StringsPatch {
    fn default() -> Self {
        StringsPatch {
            artic: ART_SUSTAIN,
            symphonic: true,
            divisi: 0.5,
            section: 0,
            body: 0.55,
            bow: 0.22,
            vibrato: 0.35,
            vib_rate: 5.5,
            vel_mode: 1,
            output_db: 0.0,
            tone: 0.0,
            attack_s: 0.070,
            release_s: 0.420,
            width: 0.70,
            space: 0.30,
            motion: 0.20,
            mod_wheel: 0.70,
            pressure: 0.40,
            lfo_rate: 5.2,
            lfo_depth: 0.25,
            chorus: 0.20,
            delay: 0.0,
            reverb: 0.25,
            drive: 0.10,
            comp: 0.15,
        }
    }
}

/// Body-resonance mode tables (frequency Hz, Q, gain) for the four instruments of the family. Values follow the
/// classical body-mode regions reported by Fletcher & Rossing (A0 / B1 / bridge hill) and are tuned by ear/test.
const BODY_MODES: [&[(f32, f32, f32)]; 4] = [
    // Violin: 280 Hz A0, 460 Hz B1-, 700 Hz B1+, 1100 Hz, 1800 Hz bridge region.
    &[(280.0, 7.0, 0.60), (460.0, 8.0, 0.50), (700.0, 8.0, 0.35), (1100.0, 9.0, 0.25), (1800.0, 10.0, 0.15)],
    // Viola: lower A0 / B1 regions.
    &[(220.0, 7.0, 0.60), (350.0, 8.0, 0.50), (550.0, 8.0, 0.35), (900.0, 9.0, 0.25), (1500.0, 10.0, 0.15)],
    // Cello: A0 around 100 Hz, main wood resonances 180–330 Hz, bridge hill lower.
    &[(120.0, 7.0, 0.65), (210.0, 8.0, 0.55), (330.0, 8.0, 0.40), (600.0, 9.0, 0.30), (1100.0, 10.0, 0.18)],
    // Double bass: A0 around 70 Hz.
    &[(70.0, 7.0, 0.70), (120.0, 8.0, 0.55), (200.0, 8.0, 0.40), (400.0, 9.0, 0.30), (800.0, 10.0, 0.18)],
];

/// Which body and brightness a `section` value and key select: full ensemble follows the register, an explicit
/// section models that desk family across the keyboard.
fn section_choice(section: u8, key: u8) -> (usize, f32, f32) {
    match section {
        1 => (0, 1.15, 0.95),
        2 => (1, 0.90, 1.00),
        3 => (2, 0.72, 1.10),
        4 => (3, 0.58, 1.25),
        _ => {
            if key < 42 {
                (3, 0.58, 1.25)
            } else if key < 55 {
                (2, 0.72, 1.10)
            } else if key < 68 {
                (1, 0.90, 1.00)
            } else {
                (0, 1.15, 0.95)
            }
        }
    }
}

/// Tone-filter cutoff from macro tone, section body, velocity brightness, CC1 expression and aftertouch.
fn tone_cutoff(patch: &StringsPatch, section_tone: f32, bright: f32, wheel: f32, pressure: f32) -> f32 {
    let tone_factor = 2.0f32.powf(patch.tone.clamp(-1.0, 1.0) * 1.8);
    let wheel_factor = 0.70 + 0.50 * wheel * (0.40 + 0.60 * patch.mod_wheel);
    let press_factor = 1.0 + 0.60 * pressure * patch.pressure;
    (4200.0 * section_tone * bright * tone_factor * wheel_factor * press_factor).clamp(220.0, 18_000.0)
}

fn flush_out(x: f32) -> f32 {
    if !x.is_finite() || (x != 0.0 && x.abs() < f32::MIN_POSITIVE) { 0.0 } else { x }
}

// ---------------------------------------------------------------------------------------------------------------
// Voice: a section desk ensemble for one key.

pub struct StringsVoice {
    rate: f32,
    osc: [Oscillator; DESKS],
    ks: [KarplusStrong; DESKS],
    body: [BodyResonator; 4],
    rng: Rng,
    // note state
    active: bool,
    artic: u8,
    nd: usize,
    body_sel: usize,
    sec_tone: f32,
    bright: f32,
    amp: f32,
    gain: f32,
    // envelope
    age: f32,
    env: f32,
    att_s: f32,
    att_from: f32,
    sus_mul: f32,
    releasing: bool,
    rel_mul: f32,
    // modulation
    vib_phase: f32,
    vib_rate: f32,
    vib_cents: f32,
    vib_off: [f32; DESKS],
    drift_phase: f32,
    drift_rate: f32,
    drift_cents: f32,
    drift_off: [f32; DESKS],
    trem_phase: f32,
    trem_rate: f32,
    // ensemble
    detune: [f32; DESKS],
    pan_l: [f32; DESKS],
    pan_r: [f32; DESKS],
    pan_target_l: [f32; DESKS],
    pan_target_r: [f32; DESKS],
    // body / tone
    offset_m: f32,
    offset_s: f32,
    body_mix: f32,
    tone_a: f32,
    tone_m1: f32,
    tone_m2: f32,
    tone_s1: f32,
    tone_s2: f32,
}

impl StringsVoice {
    fn desk_freqs(&self, note: &Note, out: &mut [f32; DESKS]) {
        let f_key = 440.0 * ((note.pitch - 69.0) / 12.0).exp2();
        let vib_fade = match self.artic {
            ART_LEGATO => (self.age / 0.12).min(1.0),
            ART_SPICCATO | ART_PIZZ => 0.0,
            ART_TREMOLO => (self.age / 0.20).min(1.0) * 0.7,
            _ => (self.age / 0.25).min(1.0),
        };
        let vib = self.vib_cents * vib_fade;
        for d in 0..self.nd {
            let c = self.detune[d]
                + vib * (TAU * self.vib_phase + self.vib_off[d]).sin()
                + self.drift_cents * (TAU * self.drift_phase + self.drift_off[d]).sin();
            out[d] = (f_key * (c * LN2_1200).exp()).clamp(12.0, 0.45 * self.rate);
        }
    }

    fn begin(&mut self, note: &Note, patch: &StringsPatch, from: f32) {
        let key = note.key;
        let art = patch.artic.min(4);
        self.active = true;
        self.artic = art;
        self.nd = if patch.symphonic { 4 } else { 2 };
        let (body_sel, sec_tone, sec_att) = section_choice(patch.section, key);
        self.body_sel = body_sel;
        self.sec_tone = sec_tone;
        self.bright = match patch.vel_mode {
            0 => 0.55,
            2 => 1.20,
            _ => 0.85,
        } * (0.60 + 0.40 * note.velocity.clamp(0.0, 1.0));

        let vel_exp = match patch.vel_mode {
            0 => 0.90,
            2 => 1.70,
            _ => 1.25,
        };
        let vel_gain = note.velocity.clamp(0.001, 1.0).powf(vel_exp);
        let desk_norm = 2.0 / (self.nd as f32).sqrt();
        let art_gain = match art {
            ART_PIZZ => 0.95,
            ART_SPICCATO => 1.0,
            ART_TREMOLO => 0.90,
            ART_LEGATO => 0.95,
            _ => 1.0,
        };
        self.amp = 0.115 * desk_norm * art_gain;
        self.gain = self.amp * vel_gain;

        // Envelope / articulation timing.
        self.age = 0.0;
        self.env = from;
        self.att_from = from;
        self.releasing = false;
        self.sus_mul = 1.0;
        self.att_s = match art {
            ART_LEGATO => (patch.attack_s * 0.55).max(0.006),
            ART_PIZZ => 0.0015,
            ART_SPICCATO => (0.004 + 0.30 * patch.attack_s).clamp(0.004, 0.030),
            _ => patch.attack_s.max(0.001),
        } * if art == ART_PIZZ { 1.0 } else { sec_att };
        if art == ART_SPICCATO {
            let tau = 0.060 * (0.80 + 0.40 * sec_att);
            self.sus_mul = (-1.0 / (tau * self.rate)).exp();
        }

        // Modulation depths.
        let vib_mul = match art {
            ART_LEGATO => 1.15,
            ART_TREMOLO => 0.70,
            ART_PIZZ | ART_SPICCATO => 0.0,
            _ => 1.0,
        };
        self.vib_cents = (22.0 * patch.vibrato + 14.0 * patch.motion) * vib_mul;
        self.vib_rate = patch.vib_rate.clamp(0.5, 12.0);
        self.vib_phase = (note.seed as f32 * 0.000_113) % 1.0;
        self.drift_rate = (patch.lfo_rate * 0.35).clamp(0.1, 4.0);
        self.drift_cents = (2.0 + 8.0 * patch.lfo_depth + 6.0 * patch.motion) * if art == ART_PIZZ { 0.4 } else { 1.0 };
        self.drift_phase = (note.seed as f32 * 0.000_071 + 0.37) % 1.0;
        self.trem_rate = (patch.lfo_rate * 2.2).clamp(6.0, 15.0);
        self.trem_phase = (note.seed as f32 * 0.000_097) % 1.0;

        // Ensemble detune and desk positions.
        let div = patch.divisi.clamp(0.0, 1.0);
        let spread = 2.0 + 9.0 * div;
        let inner = 0.7 + 2.6 * div;
        let detune_base = if self.nd == 4 {
            [-spread, -inner, inner, spread]
        } else {
            [-(spread + inner) * 0.5, (spread + inner) * 0.5, 0.0, 0.0]
        };
        let pan_base = if self.nd == 4 {
            [-0.95, -0.35, 0.35, 0.95]
        } else {
            [-0.75, 0.75, 0.0, 0.0]
        };
        let spread_gain = 0.35 + 0.65 * div;
        for d in 0..DESKS {
            let jitter = {
                let mut x = note.seed.wrapping_add((d as u32).wrapping_mul(0x9e37_79b9) ^ 0x85eb_ca6b);
                x ^= x >> 15;
                x = x.wrapping_mul(0xc2b2_ae35);
                x ^= x >> 13;
                ((x & 0xffff) as f32 / 32768.0 - 1.0) * 1.5
            };
            self.detune[d] = detune_base[d] + jitter;
            let p = pan_base[d] * spread_gain * patch.width;
            let (gl, gr) = equal_power_pan(p);
            self.pan_l[d] = gl * SQRT2;
            self.pan_r[d] = gr * SQRT2;
            self.pan_target_l[d] = self.pan_l[d];
            self.pan_target_r[d] = self.pan_r[d];
            self.vib_off[d] = d as f32 * 0.9 + jitter * 0.12;
            self.drift_off[d] = d as f32 * 1.7 + jitter * 0.2;
        }

        // Body and tone states.
        self.offset_m = 0.0;
        self.offset_s = 0.0;
        self.body_mix = 0.6 * patch.body;
        let cut = tone_cutoff(patch, sec_tone, self.bright, note.wheel, note.pressure);
        self.tone_a = 1.0 - (-TAU * cut / self.rate).exp();
        self.tone_m1 = 0.0;
        self.tone_m2 = 0.0;
        self.tone_s1 = 0.0;
        self.tone_s2 = 0.0;
        self.rng = Rng::new((note.seed as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ ((key as u64) << 32) ^ 0x5bd1_e995);

        // Clear any string from the previous note in this slot.
        for d in 0..DESKS {
            self.ks[d].reset();
            self.body[d].reset();
        }
        // Desk phases and (for pizzicato) the waveguide pluck.
        let f_key = 440.0 * ((note.pitch - 69.0) / 12.0).exp2();
        for d in 0..self.nd {
            let f = (f_key * (self.detune[d] * LN2_1200).exp()).clamp(12.0, 0.45 * self.rate);
            self.osc[d].set_waveform(Waveform::Saw);
            self.osc[d].set_phase((note.seed as f32 * 0.000_137 + d as f32 * 0.27) % 1.0);
            if art == ART_PIZZ {
                let t60 = (1.6 * (220.0 / f.max(55.0)).powf(0.35)).clamp(0.45, 2.6);
                let bright = (0.32 + 0.5 * self.bright).clamp(0.15, 0.95);
                self.ks[d].set_frequency(f);
                self.ks[d].set_decay(t60);
                self.ks[d].set_brightness(bright);
                self.ks[d].set_pick_position([0.19, 0.28, 0.35, 0.42][d]);
                self.ks[d].set_output_gain(1.0);
                self.ks[d].set_body_mix(0.0);
                self.ks[d].set_seed(note.seed as u64 ^ ((d as u64 + 1) * 0x9e37_79b9));
                self.ks[d].pluck(0.95);
            }
        }
        // The selected body is reset and warmed with the current note's section.
        self.body[self.body_sel].reset();
    }
}

impl Voice for StringsVoice {
    type Patch = StringsPatch;

    fn new(rate: f32) -> Self {
        let body = std::array::from_fn(|i| BodyResonator::new(rate, BODY_MODES[i]));
        StringsVoice {
            rate,
            osc: std::array::from_fn(|_| Oscillator::new_with(rate, Waveform::Saw, 220.0)),
            ks: std::array::from_fn(|_| {
                let mut k = KarplusStrong::new(rate);
                k.set_body_mix(0.0);
                k
            }),
            body,
            rng: Rng::new(1),
            active: false,
            artic: ART_SUSTAIN,
            nd: 2,
            body_sel: 0,
            sec_tone: 1.0,
            bright: 0.85,
            amp: 0.1,
            gain: 0.05,
            age: 0.0,
            env: 0.0,
            att_s: 0.07,
            att_from: 0.0,
            sus_mul: 1.0,
            releasing: false,
            rel_mul: 0.99,
            vib_phase: 0.0,
            vib_rate: 5.5,
            vib_cents: 0.0,
            vib_off: [0.0; DESKS],
            drift_phase: 0.0,
            drift_rate: 0.2,
            drift_cents: 0.0,
            drift_off: [0.0; DESKS],
            trem_phase: 0.0,
            trem_rate: 11.0,
            detune: [0.0; DESKS],
            pan_l: [0.0; DESKS],
            pan_r: [0.0; DESKS],
            pan_target_l: [0.0; DESKS],
            pan_target_r: [0.0; DESKS],
            offset_m: 0.0,
            offset_s: 0.0,
            body_mix: 0.33,
            tone_a: 0.3,
            tone_m1: 0.0,
            tone_m2: 0.0,
            tone_s1: 0.0,
            tone_s2: 0.0,
        }
    }

    fn start(&mut self, note: &Note, patch: &StringsPatch, how: Start) {
        match how {
            Start::Tied => {
                // Continue the bow on another key: keep envelope and phase.
                self.releasing = false;
                self.artic = patch.artic.min(4);
            }
            Start::Again => {
                let from = self.env;
                self.begin(note, patch, from);
            }
            Start::New => self.begin(note, patch, 0.0),
        }
    }

    fn stop(&mut self, _note: &Note, patch: &StringsPatch) {
        if !self.active {
            return;
        }
        let rel_s = match self.artic {
            ART_PIZZ => {
                for d in 0..self.nd {
                    self.ks[d].set_decay(0.26);
                }
                0.30
            }
            ART_SPICCATO => 0.10,
            ART_LEGATO => patch.release_s * 1.1,
            _ => patch.release_s,
        };
        self.rel_mul = (-6.907_755 / (rel_s.max(0.02) * self.rate)).exp();
        self.releasing = true;
    }

    fn render(&mut self, note: &Note, patch: &StringsPatch, left: &mut [f32], right: &mut [f32]) -> bool {
        let n = left.len().min(right.len());
        if n == 0 || !self.active {
            return false;
        }
        let rate = self.rate;
        let dt = 1.0 / rate;
        let art = self.artic;
        let nd = self.nd;

        // Per-chunk oscillator frequencies (vibrato + drift + detune); phases advance per sample.
        let mut freqs = [0.0f32; DESKS];
        self.desk_freqs(note, &mut freqs);

        // Tone cutoff target from the current expression state, smoothed per sample.
        let wheel = note.wheel.clamp(0.0, 1.0);
        let pressure = note.pressure.clamp(0.0, 1.0);
        let cut = tone_cutoff(patch, self.sec_tone, self.bright, wheel, pressure);
        let a_target = 1.0 - (-TAU * cut / rate).exp();

        // Stereo desk gains toward the current width macro.
        let div = patch.divisi.clamp(0.0, 1.0);
        let spread_gain = 0.35 + 0.65 * div;
        let pan_base = if nd == 4 { [-0.95, -0.35, 0.35, 0.95] } else { [-0.75, 0.75, 0.0, 0.0] };
        for d in 0..nd {
            let (gl, gr) = equal_power_pan(pan_base[d] * spread_gain * patch.width.clamp(0.0, 1.0));
            self.pan_target_l[d] = gl * SQRT2;
            self.pan_target_r[d] = gr * SQRT2;
        }
        let pan_coef = 1.0 - (-1.0 / (0.012 * rate)).exp();
        let body_target = 0.6 * patch.body.clamp(0.0, 1.0);
        let body_coef = 1.0 - (-1.0 / (0.015 * rate)).exp();
        let tone_coef = 1.0 - (-1.0 / (0.004 * rate)).exp();

        // Expression: CC1 opens level and brightness; aftertouch adds presence.
        let expr_gain = 0.55 + 0.45 * wheel;
        let press_gain = 1.0 + 0.18 * pressure * patch.pressure;
        // A plucked or bounced note is over before it has the weight of a bowed one.
        let short = match self.artic {
            ART_PIZZ => 4.0,
            ART_SPICCATO => 2.2,
            _ => 1.0,
        };
        let gain_base = self.gain * expr_gain * press_gain * short;

        let bow = patch.bow.clamp(0.0, 1.0);
        let motion = patch.motion.clamp(0.0, 1.0);

        let mut alive = false;
        if art == ART_PIZZ {
            for d in 0..nd {
                self.ks[d].set_frequency(freqs[d]);
            }
        }
        for i in 0..n {
            // Envelope.
            if self.releasing {
                self.env *= self.rel_mul;
                if self.env < 1e-5 {
                    self.env = 0.0;
                }
            } else if self.age < self.att_s {
                let t = (self.age / self.att_s.max(1e-5)).clamp(0.0, 1.0);
                self.env = self.att_from + (1.0 - self.att_from) * (t * t * (3.0 - 2.0 * t));
            } else if self.sus_mul < 1.0 {
                self.env *= self.sus_mul;
                if self.env < 1e-6 {
                    self.env = 0.0;
                }
            } else {
                self.env = 1.0;
            }

            // Tremolo bow-stroke amplitude law (one shared LFO with per-desk depth weighting).
            let mut trem_lfo = 1.0;
            let trem = if art == ART_TREMOLO {
                self.trem_phase += self.trem_rate * dt;
                if self.trem_phase >= 1.0 {
                    self.trem_phase -= 1.0;
                }
                let l = 0.5 + 0.5 * (TAU * self.trem_phase).sin();
                trem_lfo = l;
                let depth = (0.55 + 0.35 * motion).clamp(0.0, 0.9);
                1.0 - depth * (1.0 - l.powf(1.3))
            } else {
                1.0
            };
            let env_gain = self.env * trem;
            let gain = gain_base * env_gain;

            // Noise envelope shape.
            let noise_rel = match art {
                ART_SPICCATO => 0.48 * bow * (0.55 + 0.45 * (-self.age / 0.018).exp()),
                ART_TREMOLO => 0.13 * bow * (0.30 + 0.70 * trem_lfo),
                ART_LEGATO => 0.10 * bow * (0.35 + 0.65 * (-self.age / 0.09).exp()),
                ART_PIZZ => 0.0,
                _ => 0.16 * bow * (0.30 + 0.70 * (-self.age / 0.10).exp()),
            };

            let mut raw_l = 0.0f32;
            let mut raw_r = 0.0f32;
            for d in 0..nd {
                // Per-sample stereo gain smoothing (width changes are click-free).
                self.pan_l[d] += pan_coef * (self.pan_target_l[d] - self.pan_l[d]);
                self.pan_r[d] += pan_coef * (self.pan_target_r[d] - self.pan_r[d]);
                let s = if art == ART_PIZZ {
                    self.ks[d].next()
                } else {
                    let w = match d {
                        0 => 1.0,
                        1 => 0.94,
                        2 => 1.0,
                        _ => 0.96,
                    };
                    self.osc[d].next_at(freqs[d]) * w
                };
                raw_l += s * self.pan_l[d];
                raw_r += s * self.pan_r[d];
            }
            let mut mid = 0.5 * (raw_l + raw_r);
            let mut side = 0.5 * (raw_l - raw_r);
            if noise_rel > 0.0 {
                let nz = self.rng.next_bipolar() * noise_rel;
                mid += nz;
            }
            mid *= gain;
            side *= gain;

            // Body resonances on the mid signal (the side keeps an open, airy bow edge).
            self.body_mix += body_coef * (body_target - self.body_mix);
            if self.body_mix > 1e-4 {
                let b = self.body[self.body_sel].process(mid);
                mid += self.body_mix * b;
            }

            // Tone: two cascaded one-poles on mid and side, cutoff smoothed.
            self.tone_a += tone_coef * (a_target - self.tone_a);
            let a = self.tone_a.clamp(0.0005, 0.999);
            self.tone_m1 += a * (mid - self.tone_m1);
            self.tone_m2 += a * (self.tone_m1 - self.tone_m2);
            self.tone_s1 += a * (side - self.tone_s1);
            self.tone_s2 += a * (self.tone_s1 - self.tone_s2);
            let m = self.tone_m2;
            let s = self.tone_s2;
            let out_l = flush_out(m + s);
            let out_r = flush_out(m - s);
            left[i] += out_l;
            right[i] += out_r;

            // Advance modulation phases and age.
            self.age += dt;
            self.vib_phase += self.vib_rate * dt;
            if self.vib_phase >= 1.0 {
                self.vib_phase -= 1.0;
            }
            self.drift_phase += self.drift_rate * dt;
            if self.drift_phase >= 1.0 {
                self.drift_phase -= 1.0;
            }
            // A bowed voice whose attack has only just begun is alive even when the envelope is still below 1e-5
            // at the end of this block: a host can hand out blocks of 1–16 frames, and freeing the voice there
            // would silence the note entirely (measured on 44.1–192 kHz small buffers). The release path still
            // ends the voice once the envelope truly reaches zero.
            alive = self.env > 1e-5 || (!self.releasing && self.age <= self.att_s + 1.0 / self.rate.max(1.0));
        }
        if art == ART_PIZZ {
            for d in 0..nd {
                alive |= self.ks[d].is_ringing();
            }
            alive |= self.env > 1e-5;
        }
        if !alive {
            self.active = false;
        }
        alive
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Dsp: player + arco/pizz voices + drive, chorus, delay, FDN hall, compressor, limiter.

/// What this instrument needs to stand at the suite's level (`aq_suite::finish`).
const TRIM_DB: f32 = 2.0;

pub struct StringsDsp {
    /// The suite's last stage.
    finish: aq_suite::finish::Finish,
    player: Player<StringsVoice>,
    patch: StringsPatch,
    drive: Waveshaper,
    chorus: Chorus,
    delay_l: DelayLine,
    delay_r: DelayLine,
    delay_l_samples: f32,
    delay_r_samples: f32,
    rev: Fdn8,
    comp: Compressor,
    sm_space: f32,
    sm_reverb: f32,
    sm_chorus: f32,
    sm_delay: f32,
    sm_drive: f32,
    sm_comp: f32,
    sm_output: f32,
    smooth_k: f32,
    tail: f32,
    tail_decay: f32,
    fresh: bool,
}


impl StringsDsp {
    fn comp_params(amount: f32) -> CompressorParams {
        CompressorParams {
            threshold_db: -30.0,
            ratio: 1.0 + 2.5 * amount.clamp(0.0, 1.0),
            attack_ms: 8.0,
            release_ms: 140.0,
            knee_db: 8.0,
            makeup_db: 0.0,
            lookahead_ms: 0.0,
            detector: DetectorKind::Rms,
            rms_ms: 10.0,
            stereo_link: true,
            sidechain_hpf_hz: 0.0,
        }
    }
}

impl AqSynth for StringsDsp {
    type Voice = StringsVoice;
    type Picture = ();

    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1000.0 { rate } else { 48_000.0 };
        let delay_max = 1.2f32;
        let delay_l = DelayLine::from_ms(rate, delay_max * 1000.0);
        let delay_r = DelayLine::from_ms(rate, delay_max * 1000.0);
        let rev = Fdn8::new(rate, 1.2, 55.0, 6500.0, 0.5);
        StringsDsp {
            finish: aq_suite::finish::Finish::new(rate, TRIM_DB),
            player: Player::new(rate, MAX_VOICES),
            patch: StringsPatch::default(),
            drive: Waveshaper::tanh(),
            chorus: Chorus::new(rate),
            delay_l,
            delay_r,
            delay_l_samples: 0.27 * rate,
            delay_r_samples: 0.405 * rate,
            rev,
            comp: Compressor::new(rate, Self::comp_params(0.15)),
            sm_space: 0.30,
            sm_reverb: 0.25,
            sm_chorus: 0.20,
            sm_delay: 0.0,
            sm_drive: 0.10,
            sm_comp: 0.15,
            sm_output: 0.0,
            smooth_k: 1.0 - (-1.0 / (0.012 * rate)).exp(),
            tail: 0.0,
            tail_decay: (-1.0 / (0.09 * rate)).exp(),
            fresh: true,
        }
    }

    fn reset(&mut self) {
        self.finish.reset();
        self.player.reset();
        self.drive.reset();
        self.chorus.reset();
        self.delay_l.reset();
        self.delay_r.reset();
        self.rev.reset();
        self.comp.reset();
        self.tail = 0.0;
        self.fresh = true;
    }

    fn set(&mut self, steps: &[i32], _song: &Song) {
        let pv = ParamView { steps, defs: &PARAMS };
        let artic = pv.step_by_id("artic").clamp(0, 4) as u8;
        let p = StringsPatch {
            artic,
            symphonic: pv.step_by_id("ens") >= 1,
            divisi: (pv.by_id("divisi") / 100.0).clamp(0.0, 1.0),
            section: pv.step_by_id("section").clamp(0, 4) as u8,
            body: (pv.by_id("body") / 100.0).clamp(0.0, 1.0),
            bow: (pv.by_id("bow") / 100.0).clamp(0.0, 1.0),
            vibrato: (pv.by_id("vibrato") / 100.0).clamp(0.0, 1.0),
            vib_rate: pv.by_id("vib_rate").clamp(0.5, 12.0),
            vel_mode: pv.step_by_id("vel").clamp(0, 2) as u8,
            output_db: pv.by_id("output").clamp(-24.0, 12.0),
            tone: (pv.by_id("tone") / 100.0).clamp(-1.0, 1.0),
            attack_s: (pv.by_id("attack") / 1000.0).clamp(0.0005, 1.0),
            release_s: (pv.by_id("release") / 1000.0).clamp(0.01, 5.0),
            width: (pv.by_id("width") / 100.0).clamp(0.0, 1.0),
            space: (pv.by_id("space") / 100.0).clamp(0.0, 1.0),
            motion: (pv.by_id("motion") / 100.0).clamp(0.0, 1.0),
            mod_wheel: (pv.by_id("mod_wheel") / 100.0).clamp(0.0, 1.0),
            pressure: (pv.by_id("pressure") / 100.0).clamp(0.0, 1.0),
            lfo_rate: pv.by_id("lfo_rate").clamp(0.1, 12.0),
            lfo_depth: (pv.by_id("lfo_depth") / 100.0).clamp(0.0, 1.0),
            chorus: (pv.by_id("chorus") / 100.0).clamp(0.0, 1.0),
            delay: (pv.by_id("delay") / 100.0).clamp(0.0, 1.0),
            reverb: (pv.by_id("reverb") / 100.0).clamp(0.0, 1.0),
            drive: (pv.by_id("drive") / 100.0).clamp(0.0, 1.0),
            comp: (pv.by_id("comp") / 100.0).clamp(0.0, 1.0),
        };
        self.patch = p;
        // Legato is polyphonic legato: overlapping keys get a soft bow change and a portamento glide.
        self.player.bends = pv.by_id("bend").clamp(0.0, 12.0);
        self.player.glide = if artic == ART_LEGATO { (pv.by_id("porta") / 1000.0).clamp(0.001, 0.5) } else { 0.0 };
        self.player.mode = Mode::Poly;
        self.player.each = 1;
    }

    fn player(&mut self) -> (&mut Player<Self::Voice>, &<Self::Voice as Voice>::Patch) {
        (&mut self.player, &self.patch)
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        let n = left.len().min(right.len());
        if n == 0 {
            return;
        }
        left.fill(0.0);
        right.fill(0.0);
        let patch = self.patch;
        self.player.render(&patch, left, right);

        if self.fresh {
            self.fresh = false;
            self.sm_space = patch.space;
            self.sm_reverb = patch.reverb;
            self.sm_chorus = patch.chorus;
            self.sm_delay = patch.delay;
            self.sm_drive = patch.drive;
            self.sm_comp = patch.comp;
            self.sm_output = patch.output_db;
        }
        let k = self.smooth_k;
        // Update FX modules for this chunk from the smoothed controls (all state is per-sample).
        let d = self.sm_drive.clamp(0.0, 1.0);
        self.drive.set_drive_db(0.5 + 20.0 * d);
        self.drive.set_mix(d);
        self.drive.set_output_gain(1.0 / (1.0 + 0.7 * d));
        let ch = self.sm_chorus.clamp(0.0, 1.0);
        self.chorus.set(0.42, 13.0, 4.5, 0.55 * ch, 0.12);
        self.rev.set_rt60(0.55 + 2.8 * self.sm_reverb.clamp(0.0, 1.0));
        self.rev.set_damping(6400.0);
        self.rev.set_size_ms(55.0);
        self.rev.set_modulation_ms(0.5);
        self.comp.set_params(Self::comp_params(self.sm_comp));
        let wet_delay = 0.60 * self.sm_delay.clamp(0.0, 1.0);
        let wet_rev = 0.90 * self.sm_space.clamp(0.0, 1.0);
        let delay_l = self.delay_l_samples;
        let delay_r = self.delay_r_samples;

        for i in 0..n {
            let mut l = left[i];
            let mut r = right[i];
            // Drive (exact dry when amount is zero).
            l = self.drive.process(l);
            r = self.drive.process(r);
            // Chorus (its own dry/wet; mix zero = bit-exact dry).
            let (cl, cr) = self.chorus.process_stereo(l, r);
            l = cl;
            r = cr;
            // Stereo cross-feedback delay.
            let wl = self.delay_l.read_cubic(delay_l);
            let wr = self.delay_r.read_cubic(delay_r);
            self.delay_l.write(l + 0.36 * wr);
            self.delay_r.write(r + 0.28 * wl);
            l += wet_delay * wl;
            r += wet_delay * wr;
            // FDN8 hall (wet only).
            let (rl, rr) = self.rev.process_stereo(l, r);
            l += wet_rev * rl;
            r += wet_rev * rr;
            // Gentle RMS compressor, transparent at ratio 1.
            let (cl, cr) = self.comp.process_stereo(l, r);
            l = cl;
            r = cr;
            // Output trim and soft safety ceiling (asymptotic at 1.4 linear).
            let g = db_to_lin(self.sm_output);
            (l, r) = self.finish.process(l * g, r * g);
            l = flush_out(l);
            r = flush_out(r);
            left[i] = l;
            right[i] = r;

            // Smoothers and tail meter.
            self.sm_space += k * (patch.space - self.sm_space);
            self.sm_reverb += k * (patch.reverb - self.sm_reverb);
            self.sm_chorus += k * (patch.chorus - self.sm_chorus);
            self.sm_delay += k * (patch.delay - self.sm_delay);
            self.sm_drive += k * (patch.drive - self.sm_drive);
            self.sm_comp += k * (patch.comp - self.sm_comp);
            self.sm_output += k * (patch.output_db - self.sm_output);
            self.tail *= self.tail_decay;
            let p = l.abs().max(r.abs());
            if p > self.tail {
                self.tail = p;
            }
        }
    }

    fn ringing(&self) -> bool {
        self.tail > 1e-5
    }

    fn telemetry(&self, telemetry: &dyn TelemetrySink) {
        let mut keys = [0.0; 128];
        self.player.strengths(&mut keys);
        telemetry.curve(0, &keys);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Plugin metadata and factory preset export.

pub struct Plugin;

impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-strings";
    const VST3_ID: [u8; 16] = [
        0x50, 0x8f, 0x6d, 0xd1, 0x6b, 0xc9, 0x4d, 0x24, 0xcc, 0x92, 0xc4, 0xee, 0x99, 0x48, 0xc2, 0x2b,
    ];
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
    type Dsp = StringsDsp;
}

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::audit::{null_db, rms, Stereo};
    use aq_suite::bench::{chord, render_instrument, TimedMidi};
    use aq_suite::core::MidiMsg;
    use aq_suite::gate1::{InstProfile, audit_instrument};
    use aq_suite::presets::resolve_params;

    const RATE: f32 = 48_000.0;

    const PROFILE: InstProfile = InstProfile {
        pitched: true,
        max_peak: 1.0,
        tail_s: 8.0,
        presets: (25, 40),
        min_rms: 0.002,
        latency_48k: 0,
    };

    fn steps(changes: &[(&str, &str)]) -> Vec<i32> {
        let mut v: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        for (id, text) in changes {
            let k = PARAMS.iter().position(|p| p.id == *id).unwrap_or_else(|| panic!("no AQ Strings param {id}"));
            v[k] = PARAMS[k].parse(text).unwrap_or_else(|| panic!("bad AQ Strings value {id}={text}"));
        }
        v
    }

    fn play(steps: &[i32], key: u8, velocity: f32, frames: usize, off: usize) -> Stereo {
        let ev = chord(&[key], velocity, 0, off);
        render_instrument::<StringsDsp>(RATE, &PARAMS, steps, frames, 128, &ev)
    }

    fn window_rms(v: &[f32], a: f32, b: f32) -> f64 {
        let (i, j) = ((a * RATE) as usize, (b * RATE) as usize);
        rms(&v[i.min(v.len())..j.min(v.len())])
    }

    #[test]
    fn spec_and_presets_are_valid() {
        AQ.validate().expect("AQ Strings spec");
        assert_eq!(PARAMS.len(), 28);
        assert!(PRESETS.len() >= 28 && PRESETS.len() <= 32, "{} presets", PRESETS.len());
        assert_eq!(Plugin::CLAP_ID, "com.aquila.studio.aq-strings");
        let resolved = resolve_params(&PARAMS, PRESETS);
        assert_eq!(resolved.len(), PRESETS.len());
        assert_eq!(aq_suite::presets::resolve(&SPEC, PRESETS).len(), PRESETS.len());
        let starts: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        for p in &resolved {
            assert_ne!(p.steps, starts, "preset {:?} must differ from the default settings", p.name);
        }
        assert!(resolved.iter().filter(|p| p.name == "Symphonic Sustain").count() == 1);
        let artic_idx = PARAMS.iter().position(|p| p.id == "artic").unwrap();
        let used: std::collections::BTreeSet<i32> = resolved.iter().map(|p| p.steps[artic_idx]).collect();
        for (art, step) in [("Sustain", 0), ("Legato", 1), ("Pizzicato", 2), ("Spiccato", 3), ("Tremolo", 4)] {
            assert!(used.contains(&step), "no preset uses articulation {art}");
        }
    }

    #[test]
    fn gate1_strings() {
        let report = audit_instrument::<StringsDsp>("AQ Strings", &PARAMS, PRESETS, &PROFILE);
        assert_eq!(report.preset_count, PRESETS.len());
        assert_eq!(report.latency_48k, 0);
        assert!(report.note_rms > 0.005, "middle C RMS {:.5}", report.note_rms);
        assert!(report.bend > 1.1, "bend ratio {:.3}", report.bend);
        assert!(report.sustain_gain > 1.15, "sustain gain {:.2}", report.sustain_gain);
    }

    #[test]
    fn articulations_differ_in_decay_and_envelope() {
        let n = (1.2 * RATE) as usize;
        let off = (1.0 * RATE) as usize;
        let sustain = steps(&[("artic", "Sustain")]);
        let pizz = steps(&[("artic", "Pizzicato")]);
        let spicc = steps(&[("artic", "Spiccato")]);

        let s = play(&sustain, 60, 0.8, n, off);
        let p = play(&pizz, 60, 0.8, n, off);
        let q = play(&spicc, 60, 0.8, n, off);

        // Sustain holds while held; pizzicato (waveguide pluck) decays markedly.
        let s_early = window_rms(&s.l, 0.10, 0.25);
        let s_late = window_rms(&s.l, 0.70, 0.90);
        let p_early = window_rms(&p.l, 0.02, 0.12);
        let p_late = window_rms(&p.l, 0.70, 0.90);
        assert!(s_early > 0.002, "sustain too quiet: {s_early}");
        assert!(s_late > s_early * 0.6, "sustain must hold: late {s_late:.5} vs early {s_early:.5}");
        assert!(p_early > 0.001, "pizzicato too quiet: {p_early}");
        assert!(p_late < p_early * 0.25, "pizzicato must decay: late {p_late:.5} vs early {p_early:.5}");
        assert!(p_late < s_late * 0.35, "pizzicato late level must be below sustain: {p_late:.5} vs {s_late:.5}");

        // Spiccato is a short bounce: by 0.35 s it is essentially gone while the note is still held.
        let q_early = window_rms(&q.l, 0.015, 0.06);
        let q_late = window_rms(&q.l, 0.35, 0.50);
        assert!(q_early > 0.001, "spiccato too quiet: {q_early}");
        assert!(q_late < q_early * 0.06, "spiccato must be short: late {q_late:.6} vs early {q_early:.5}");
        assert!(q_late < 0.005, "spiccato tail is not silent: {q_late:.6}");

        // Tremolo: real amplitude modulation around the bow rate; sustain is steady.
        let mod_index = |l: &[f32]| -> f64 {
            let (a, b) = ((0.35 * RATE) as usize, (0.75 * RATE) as usize);
            let block = (0.010 * RATE) as usize;
            let mut vals = Vec::new();
            let mut at = a;
            while at + block <= b {
                vals.push(rms(&l[at..at + block]));
                at += block;
            }
            let mean = vals.iter().sum::<f64>() / vals.len() as f64;
            let var = vals.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / vals.len() as f64;
            var.sqrt() / mean.max(1e-12)
        };
        // Keep the ensemble tight and the motion off so the only envelope movement is the tremolo law.
        let steady = |artic: &str| {
            let st = steps(&[("artic", artic), ("ens", "Chamber"), ("divisi", "0"), ("motion", "0"), ("vibrato", "0"), ("lfo_depth", "0")]);
            play(&st, 60, 0.8, n, off)
        };
        let tm = mod_index(&steady("Tremolo").l);
        let sm = mod_index(&steady("Sustain").l);
        assert!(tm > 0.15, "tremolo must modulate the envelope: index {tm:.3}");
        assert!(sm < 0.10, "sustain should be steady: index {sm:.3}");
        assert!(tm > sm * 2.5, "tremolo modulation {tm:.3} vs sustain {sm:.3}");
    }

    #[test]
    fn legato_glides_and_is_softer_than_sustain() {
        let short = steps(&[("artic", "Legato"), ("porta", "5 ms")]);
        let long = steps(&[("artic", "Legato"), ("porta", "200 ms")]);
        let sus = steps(&[("artic", "Sustain")]);
        // Two overlapping keys in a line; Player glides each new key from the last.
        let events = |_| {
            vec![
                TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.8 } },
                TimedMidi { frame: 4800, msg: MidiMsg::NoteOff { key: 60 } },
                TimedMidi { frame: 9600, msg: MidiMsg::NoteOn { key: 67, velocity: 0.8 } },
                TimedMidi { frame: 20_000, msg: MidiMsg::NoteOff { key: 67 } },
            ]
        };
        let frames = 24_000;
        let a = render_instrument::<StringsDsp>(RATE, &PARAMS, &short, frames, 128, &events(()));
        let b = render_instrument::<StringsDsp>(RATE, &PARAMS, &long, frames, 128, &events(()));
        let d = null_db(&a.l, &b.l).max(null_db(&a.r, &b.r));
        assert!(d > -40.0, "porta time must change the legato glide ({d:.1} dB)");
        // In the portamento window after the second note-on, a long glide is not yet on the new pitch.
        let w = 10_200..11_200;
        let fa = aq_suite::audit::peak_frequency(&a.l[w.clone()], RATE, 200.0, 1000.0).unwrap_or(0.0);
        let fb = aq_suite::audit::peak_frequency(&b.l[w], RATE, 200.0, 1000.0).unwrap_or(0.0);
        assert!(fa > 0.0 && fb > 0.0, "legato peaks {fa} {fb}");
        assert!((fa - fb).abs() > 5.0, "long portamento should still be between keys ({fa:.1} vs {fb:.1} Hz)");
        // Legato and sustain differ in attack/noise shaping.
        let s = play(&sus, 60, 0.8, 24_000, 20_000);
        let l = play(&short, 60, 0.8, 24_000, 20_000);
        let dl = null_db(&s.l, &l.l);
        assert!(dl > -40.0, "legato vs sustain difference {dl:.1} dB");
    }

    #[test]
    fn expression_velocity_bend_and_aftertouch_are_measured() {
        let base = steps(&[]);
        // CC1 expression: wheel 1 is clearly louder and brighter than wheel 0.
        let w0 = render_instrument::<StringsDsp>(RATE, &PARAMS, &base, 18_000, 128, &chord(&[60], 0.8, 0, 14_000));
        let ev_w = vec![
            TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.8 } },
            TimedMidi { frame: 200, msg: MidiMsg::Control { cc: 1, value: 1.0 } },
            TimedMidi { frame: 14_000, msg: MidiMsg::NoteOff { key: 60 } },
        ];
        let w1 = render_instrument::<StringsDsp>(RATE, &PARAMS, &base, 18_000, 128, &ev_w);
        let (r0, r1) = (window_rms(&w0.l, 0.1, 0.28), window_rms(&w1.l, 0.1, 0.28));
        assert!(r1 > r0 * 1.25, "CC1 must raise dynamics: {r1:.5} vs {r0:.5}");
        let a = (0.1 * RATE) as usize;
        let b = (0.28 * RATE) as usize;
        let h0 = aq_suite::audit::high_band_db(&w0.l[a..b], RATE, 1500.0);
        let h1 = aq_suite::audit::high_band_db(&w1.l[a..b], RATE, 1500.0);
        assert!(h1 > h0 + 0.5, "CC1 must open the tone: {h1:.2} dB vs {h0:.2} dB");

        // Velocity dynamics (natural curve): hard is much louder than soft.
        let soft = play(&base, 60, 0.25, 12_000, 6000);
        let hard = play(&base, 60, 0.95, 12_000, 6000);
        assert!(rms(&hard.l) > rms(&soft.l) * 2.0, "velocity dynamics");

        // Pitch bend moves the fundamental.
        let bend_events = |value: f32| {
            vec![
                TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 69, velocity: 0.8 } },
                TimedMidi { frame: 300, msg: MidiMsg::PitchBend { value } },
                TimedMidi { frame: 10_000, msg: MidiMsg::NoteOff { key: 69 } },
            ]
        };
        let up = render_instrument::<StringsDsp>(RATE, &PARAMS, &base, 14_000, 128, &bend_events(0.95));
        let dn = render_instrument::<StringsDsp>(RATE, &PARAMS, &base, 14_000, 128, &bend_events(0.05));
        let wa = (0.10 * RATE) as usize;
        let wb = (0.24 * RATE) as usize;
        let fu = aq_suite::audit::peak_frequency(&up.l[wa..wb], RATE, 300.0, 1200.0).unwrap_or(0.0);
        let fd = aq_suite::audit::peak_frequency(&dn.l[wa..wb], RATE, 300.0, 1200.0).unwrap_or(0.0);
        assert!(fu / fd > 1.15, "bend up/down {fu:.1}/{fd:.1} Hz");

        // Aftertouch (poly pressure) opens level/brightness through the `pressure` parameter.
        let press = |param_pressure: &str| -> (f64, f64) {
            let st = steps(&[("pressure", param_pressure)]);
            let mut dsp = StringsDsp::new(RATE);
            dsp.set(&st, &Song::default());
            dsp.reset();
            {
                let (pl, patch) = dsp.player();
                pl.note_on(60, 0, None, 0.7, patch);
                pl.event(
                    &aq_suite::nih_plug::prelude::NoteEvent::<()>::PolyPressure {
                        timing: 0,
                        channel: 0,
                        note: 60,
                        voice_id: None,
                        pressure: 1.0,
                    },
                    patch,
                );
            }
            let mut l = vec![0.0f32; 6000];
            let mut r = vec![0.0f32; 6000];
            for at in (0..6000).step_by(64) {
                let to = (at + 64).min(6000);
                dsp.render(&mut l[at..to], &mut r[at..to]);
            }
            let rms_v = rms(&l[2400..4800]);
            let hb = aq_suite::audit::high_band_db(&l[2400..4800], RATE, 1200.0);
            (rms_v, hb)
        };
        let (p0, h0) = press("0");
        let (p1, h1) = press("100");
        assert!(p1 > p0 * 1.05, "aftertouch must change the sound: {p1:.5} vs {p0:.5}");
        assert!(h1 > h0 + 0.2, "aftertouch must brighten the tone: {h1:.2} vs {h0:.2} dB");
    }

    #[test]
    fn stereo_width_and_body_bow_reverb_comp_are_real() {
        let mono_steps = steps(&[("chorus", "0"), ("delay", "0"), ("space", "0"), ("width", "0")]);
        let wide_steps = steps(&[("chorus", "0"), ("delay", "0"), ("space", "0"), ("width", "100")]);
        let mono = play(&mono_steps, 60, 0.8, 24_000, 20_000);
        let wide = play(&wide_steps, 60, 0.8, 24_000, 20_000);
        let d = null_db(&mono.l, &mono.r);
        assert!(d < -120.0, "width 0 with FX wet off must be mono (L vs R {d:.1} dB)");
        let dw = null_db(&wide.l, &wide.r);
        assert!(dw > -20.0, "width 100 must decorrelate the channels ({dw:.1} dB)");
        assert!(rms(&wide.l) > 0.002 && rms(&mono.l) > 0.002);

        let base = steps(&[]);
        let dry = play(&base, 60, 0.8, 30_000, 6_000);
        let modded = |id: &str, val: &str| {
            let s = steps(&[(id, val)]);
            play(&s, 60, 0.8, 30_000, 6_000)
        };
        for (id, val) in [
            ("body", "0"), ("bow", "100"), ("tone", "100"), ("tone", "-100"), ("space", "100"), ("space", "0"),
            ("chorus", "100"), ("delay", "80"), ("drive", "80"), ("comp", "100"), ("width", "0"),
            ("motion", "100"), ("vibrato", "0"), ("vib_rate", "3.0 Hz"), ("lfo_depth", "100"), ("lfo_rate", "0.5 Hz"),
            ("divisi", "100"), ("ens", "Chamber"), ("section", "Basses"), ("vel", "Bright"), ("output", "-12"),
            ("attack", "5 ms"), ("release", "1200 ms"),
        ] {
            let other = if id == "body" {
                let s = steps(&[("body", "100")]);
                play(&s, 60, 0.8, 30_000, 6_000)
            } else if id == "bow" {
                let s = steps(&[("bow", "0")]);
                play(&s, 60, 0.8, 30_000, 6_000)
            } else {
                modded(id, val)
            };
            let d = null_db(&dry.l, &other.l).max(null_db(&dry.r, &other.r));
            assert!(d > -55.0, "parameter {id}={val} must change the sound ({d:.1} dB)");
        }
    }

    #[test]
    fn preset_bank_is_audible_and_distinct() {
        let resolved = resolve_params(&PARAMS, PRESETS);
        let starts: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        let default_out = render_instrument::<StringsDsp>(RATE, &PARAMS, &starts, 28_800, 128, &chord(&[60, 64, 67], 0.82, 0, 24_000));
        let mut feats = Vec::new();
        for p in &resolved {
            let out = render_instrument::<StringsDsp>(RATE, &PARAMS, &p.steps, 28_800, 128, &chord(&[60, 64, 67], 0.82, 0, 24_000));
            let level = rms(&out.l[2400..24_000]);
            assert!(level > 2e-4, "preset {:?} is too quiet ({level:.6})", p.name);
            assert!(out.l.iter().chain(&out.r).all(|v| v.is_finite()), "preset {:?} non-finite", p.name);
            let dd = null_db(&out.l, &default_out.l).max(null_db(&out.r, &default_out.r));
            assert!(dd > -35.0, "preset {:?} sounds like the default settings ({dd:.1} dB)", p.name);
            feats.push((p.name.clone(), out));
        }
        // Every pair must differ measurably (null difference above -35 dB).
        let mut min_pair = 0.0f64;
        let mut worst = String::new();
        for i in 0..feats.len() {
            for j in (i + 1)..feats.len() {
                let a = &feats[i].1;
                let b = &feats[j].1;
                let d = null_db(&a.l, &b.l).max(null_db(&a.r, &b.r));
                if d < min_pair {
                    min_pair = d;
                    worst = format!("{} / {}", feats[i].0, feats[j].0);
                }
            }
        }
        assert!(min_pair > -35.0, "two presets are nearly identical: {worst} ({min_pair:.1} dB)");
    }

    #[test]
    fn sustain_pedal_holds_and_releases_cleanly() {
        let base = steps(&[]);
        let ev = [
            TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.9 } },
            TimedMidi { frame: 100, msg: MidiMsg::Control { cc: 64, value: 1.0 } },
            TimedMidi { frame: 4800, msg: MidiMsg::NoteOff { key: 60 } },
            TimedMidi { frame: 19_200, msg: MidiMsg::Control { cc: 64, value: 0.0 } },
        ];
        let frames = 48_000;
        let out = render_instrument::<StringsDsp>(RATE, &PARAMS, &base, frames, 128, &ev);
        let held = window_rms(&out.l, 0.18, 0.34);
        assert!(held > 0.004, "pedal-held note should keep sounding: {held:.5}");
        let tail = &out.l[(0.9 * RATE) as usize..];
        let peak = tail.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak < 0.02, "post-pedal tail should be quiet: {peak:.4}");
    }

    #[test]
    fn preset_switch_while_a_note_sounds_is_clean() {
        let resolved = resolve_params(&PARAMS, PRESETS);
        let a = &resolved[0].steps;
        let b = &resolved.iter().find(|p| p.name == "Cinematic Swell").expect("preset").steps;
        let mut dsp = StringsDsp::new(RATE);
        dsp.set(a, &Song::default());
        dsp.reset();
        {
            let (pl, patch) = dsp.player();
            pl.note_on(60, 0, None, 0.85, patch);
        }
        let frames = 16_000usize;
        let mut l = vec![0.0f32; frames];
        let mut r = vec![0.0f32; frames];
        for at in (0..frames).step_by(64) {
            if at == 6400 {
                dsp.set(b, &Song::default());
            }
            let to = (at + 64).min(frames);
            dsp.render(&mut l[at..to], &mut r[at..to]);
        }
        assert!(l.iter().chain(&r).all(|v| v.is_finite()), "preset switch produced non-finite samples");
        let peak = l.iter().chain(&r).fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak <= 8.0, "preset switch peak {peak}");
        let step = |from: usize, to: usize| {
            let mut m = 0.0f32;
            for i in (from + 1)..to {
                m = m.max((l[i] - l[i - 1]).abs()).max((r[i] - r[i - 1]).abs());
            }
            m
        };
        let before = step(5600, 6400);
        let after = step(6400, 6800);
        assert!(after <= before * 1.8 + 0.05, "preset switch clicks: jump {after:.4} vs {before:.4} before");
    }

    #[test]
    fn screenshots_when_requested() {
        let Ok(dir) = std::env::var("AQ_SHOT_DIR") else { return; };
        let dir = std::path::Path::new(&dir).join("aq-strings");
        let issues = aq_suite::shots::shots_inst::<Plugin>(&dir);
        assert!(issues.is_empty(), "layout issues: {issues:#?}");
    }

    #[test]
    fn a_desk_plays_alone_and_a_word_is_a_way_to_play() {
        for k in 0..4 {
            let at = |r: Rect| { let q = desk(r, k); (q.cx(), q.cy()) };
            assert_eq!(aq_suite::picture::pressed::<Plugin>(act, &[], at).0, [("section", k as i32 + 1)]);
            assert_eq!(aq_suite::picture::pressed::<Plugin>(act, &[("section", k as i32 + 1)], at).0, [("section", 0)]);
        }
        let many = chips(&mut Canvas::new(1, 1, 1.0).unwrap(), Rect::new(0.0, 0.0, 920.0, 219.0)).len();
        assert!(many >= 4);
        for k in 0..many {
            let (set, _) = aq_suite::picture::pressed::<Plugin>(act, &[], |r| { let q = chips(&mut Canvas::new(1, 1, 1.0).unwrap(), r)[k]; (q.cx(), q.cy()) });
            assert_eq!(set, [("artic", k as i32)]);
        }
    }

    #[test]
    fn every_tab_is_one_clean_row() { aq_suite::picture::every_tab::<Plugin>(); }
}
