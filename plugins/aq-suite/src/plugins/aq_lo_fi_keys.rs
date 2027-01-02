// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Lo-Fi Keys — dusty electric piano, toy piano, music box and lo-fi tape keys in one synthesized instrument.
//!
//! Nothing is sampled: every note is a bank of decaying modal partials plus a short noise excitation, rendered by
//! original Rust code on top of the shared `aq-dsp` toolkit (SVF/ZDF filters, tilt/low-shelf EQ, chorus, delay,
//! Plate/Room/FDN reverbs, waveshaper, compressor, noise/RNG/smoother). Four timbre models share the same resonator
//! bank with their own physics:
//! - **Electric Piano**: cantilever tine modes with a paired fundamental (beating), low harmonic "tone-bar/pickup"
//!   partials and a short hammer/felt thump. The asymmetric pickup/first-gain stage adds the velocity-dependent
//!   harmonic "bark" of a magneto-electronic pickup. The cantilever eigenfrequency ratios `1 : 6.267 : 17.55 : 34.39`
//!   come from the Euler–Bernoulli roots `βL = 1.875, 4.694, 7.855, 10.996`; a published port-Hamiltonian tine-piano
//!   model (`440 Hz → 2757.49, 7721.07, 15130.22 Hz`) uses the same ratios. See sources below.
//! - **Toy Piano**: stiff free-free metal bars with the `1 : 2.756 : 5.404 : 8.933 : 13.345` Euler–Bernoulli ratios
//!   (`βL = 4.730, 7.853, 10.996, 14.137`), split bar polarisations, a strong bright hammer tick and a short decay.
//! - **Music Box**: a comb tine clamped at one end (same cantilever ratios as the tine, much longer decay, plucked
//!   tick), paired detuned modes for metallic shimmer and sparse, high partials.
//! - **Tape Keys**: mellow harmonic keyboard partials with a soft tape attack, slow transport spin-up, intrinsic
//!   wow/flutter/drift and tape-like saturation.
//! The lo-fi chain after the voices is: body resonator, chromatic sympathetic/pedal string bank, tilt tone, stereo
//! width, real bit-depth + sample-rate reduction (zero-order hold with quantisation, bypassed only at Crush = 0),
//! chorus, cross-feedback delay, selectable Plate/Room/Hall-FDN reverb, tanh drive + low-shelf warmth, RMS compressor,
//! gated vinyl crackle (Poisson-triggered, band-limited impulse bursts) and hiss, output gain and a soft safety ceiling.
//! Wow/flutter/drift and vibrato modulate every partial's instantaneous pitch; CC1 adds vibrato, brightness and
//! tremolo; CC64 sustain, pitch bend and voice stealing come from `aquila_synths::Player`.
//!
//! Primary sources (equations/ideas only; all code here is original Rust, GPL-3.0-or-later):
//! - A. Falaize & T. Hélie (2016), *Passive simulation of the nonlinear port-Hamiltonian modeling of a Rhodes Piano*,
//!   HAL `hal-01390534`: hammer + damped cantilever tine (Euler–Bernoulli modal decomposition) + nonlinear
//!   magneto-electronic pickup; reported tine eigenfrequencies 440, 2757.49, 7721.07, 15130.22 Hz.
//! - G. Shear (2011), *The Electromagnetically Sustained Rhodes Piano*, M.S. thesis, UC Santa Barbara / NIME 2011:
//!   per-note cantilever tines (27 Hz–4.2 kHz), tone bars and passive magnetic pickups whose nonlinearity adds
//!   harmonic distortion; tine/pickup timbre depends on velocity and strike.
//! - J. O. Smith III, *Physical Audio Signal Processing* and *Modal Synthesis* (CCRMA, Stanford): modal synthesis of
//!   struck bars/plates, free-free and clamped-free Euler–Bernoulli mode ratios, modal damping.
//! - N. H. Fletcher & T. D. Rossing, *The Physics of Musical Instruments*, 2nd ed., Springer 1998: inharmonic partials,
//!   struck bar/plate modes, damping and attack transients.
//! - IEC 60386 / AES6-2008 wow-and-flutter terminology (drift below ~0.5 Hz, wow ~0.5–6 Hz, flutter ~6–100 Hz),
//!   as summarised by Ingenieurbüro Dr.-Ing. Jordan, *wow and flutter* (akustik-messen.de).
//! - D. Zölzer (ed.), *DAFx: Digital Audio Effects* and *Digital Audio Signal Processing* (Wiley): quantisation step
//!   `q = 2^(1-bits)`, quantisation noise, zero-order-hold sample-rate reduction and aliasing, tape saturation.
//! - E. Moliner & V. Välimäki (2022), *Realistic Gramophone Noise Synthesis Using a Diffusion Model*, DAFx20in22
//!   paper 30: gramophone/record noise taxonomy (hiss, clicks/crackle, low-frequency thumps).
//! - S. González González (2007), *Digital Audio Antiquing*, M.S. thesis, Helsinki University of Technology:
//!   phonograph/LP degradation models (clicks and thumps from surface scratches).
//! - A. Simper (Cytomic), ZDF SVF; R. Bristow-Johnson, EQ cookbook; M. R. Schroeder (1962) all-pass diffusers;
//!   J.-M. Jot & A. Chaigne (1991) FDN topology — implemented inside `aq-dsp`.
//!
//! No samples, impulse responses, presets or third-party code are used. Names, UI text and presets are original and
//! contain no third-party brands.

use std::f32::consts::TAU;

use aq_dsp::color::Waveshaper;
use aq_dsp::delay::{Chorus, DelayLine, Fdn8, Plate, Room};
use aq_dsp::dynamics::{Compressor, CompressorParams, DetectorKind};
use aq_dsp::filter::{BiquadKind, Svf, SvfParams, TiltEq, TptBiquad};
use aq_dsp::math::{flush, Noise, Rng};
use aq_dsp::physical::BodyResonator;
use aq_suite::core::{AqSynth, ParamView, TelemetrySink};
use aq_suite::machine;
use aq_suite::presets::PresetTable;
use aq_suite::{AqInstrumentPlugin, AqPluginMeta};
use aq_ui::control::{decibels, names, percent, time};
use aq_ui::power;
use aq_suite::kit::scene::{clear, rgb};
use aq_suite::kit::{faces, scene, stand};
use aq_suite::picture;
use aq_ui::{AqAct, AqLayout, AqMouse, AqPaint, AqSpec, AqTab, AqTool, Param, Scale};
use os_ui::{Canvas, Font, Rect};
use aquila_synths::{Note, Player, Song, Start, Voice};

// ---------------------------------------------------------------------------------------------------------------
// Parameters

// Easy View macros (7).
const P_TONE: usize = 1;
const P_DECAY: usize = 2;
const P_WOBBLE: usize = 3;
const P_VINYL: usize = 4;
const P_CRUSH: usize = 5;
const P_SPACE: usize = 6;
const P_WARMTH: usize = 7;
// Edit tab (12).
const P_MODEL: usize = 8;
const P_ATTACK: usize = 9;
const P_RELEASE: usize = 10;
const P_VELOCITY: usize = 11;
const P_BRIGHT: usize = 12;
const P_HAMMER: usize = 13;
const P_STRETCH: usize = 14;
const P_DAMPER: usize = 15;
const P_PEDAL: usize = 16;
const P_BODY: usize = 17;
const P_WIDTH: usize = 18;
const P_OUTPUT: usize = 19;
// Mod tab (6).
const P_WOW_RATE: usize = 20;
const P_FLUTTER: usize = 21;
const P_DRIFT: usize = 22;
const P_MOD_WHEEL: usize = 23;
const P_VIBRATO: usize = 24;
const P_VIB_RATE: usize = 25;
// FX tab (5).
const P_REVERB_TYPE: usize = 26;
const P_CHORUS: usize = 27;
const P_DELAY: usize = 28;
const P_REVERB: usize = 29;
const P_COMP: usize = 30;

// "E. Piano" keeps the four-way Model selector readable at 1x; the about line and the module docs carry the full name.
const MODEL_NAMES: &[&str] = &["E. Piano", "Toy Piano", "Music Box", "Tape Keys"];

pub const PARAMS: [Param; 31] = [
    power("bypass"),
    // Easy View macros.
    percent("tone", "Tone", -100, 100, 0),
    percent("decay", "Decay", 0, 100, 50),
    percent("wobble", "Wobble", 0, 100, 12),
    percent("vinyl", "Vinyl", 0, 100, 8),
    percent("crush", "Crush", 0, 100, 0),
    percent("space", "Space", 0, 100, 20),
    percent("warmth", "Warmth", 0, 100, 20),
    // Edit tab.
    names("model", "Model", MODEL_NAMES, 0),
    // 4 ms in 1..60 ms log scale: 600 * ln(4) / ln(60) = 203.
    time("attack", "Attack", 1.0, 60.0, 203),
    // 300 ms in 40..1500 ms log scale: 600 * ln(7.5) / ln(37.5) = 334.
    time("release", "Release", 40.0, 1500.0, 334),
    names("velocity", "Velocity", &["Soft", "Natural", "Bright"], 1),
    percent("bright", "Brightness", 0, 100, 55),
    percent("hammer", "Hammer", 0, 100, 45),
    percent("stretch", "Stretch", 0, 100, 50),
    percent("damper", "Damper", 0, 100, 45),
    percent("pedal", "Pedal", 0, 100, 40),
    percent("body", "Body", 0, 100, 40),
    percent("width", "Width", 0, 100, 60),
    decibels("output", "Output", -18, 6, 0),
    // Mod tab.
    Param { id: "wow_rate", name: "Wow Rate", scale: Scale::Even { min: 0.2, max: 4.0, steps: 76, digits: 2, unit: " Hz", low: "" }, start: 7 },
    percent("flutter", "Flutter", 0, 100, 25),
    percent("drift", "Drift", 0, 100, 20),
    percent("mod_wheel", "Mod Wheel", 0, 100, 40),
    percent("vibrato", "Vibrato", 0, 100, 12),
    Param { id: "vib_rate", name: "Vib Rate", scale: Scale::Even { min: 0.5, max: 8.0, steps: 75, digits: 2, unit: " Hz", low: "" }, start: 45 },
    // FX tab.
    names("reverb_type", "Reverb Type", &["Room", "Plate", "Hall"], 1),
    percent("chorus", "Chorus", 0, 100, 10),
    percent("delay", "Delay", 0, 100, 0),
    percent("reverb", "Reverb", 0, 100, 22),
    percent("comp", "Comp", 0, 100, 12),
];

const MACROS: &[&str] = &["tone", "decay", "wobble", "vinyl", "crush", "space", "warmth"];

const TABS: &[AqTab] = &[
    AqTab::new("Sound", &["attack", "release", "bright", "hammer", "body", "stretch", "width"]),
    AqTab::new("Play", &["velocity", "damper", "pedal", "mod_wheel"]),
    AqTab::new("Tape", &["wow_rate", "flutter", "drift", "vibrato", "vib_rate"]),
    AqTab::new("FX", &["reverb_type", "chorus", "delay", "reverb", "comp", "output"]),
];

const LAYOUT: AqLayout = AqLayout::stage((36, 84), draw, AqTool { params: &["model"], act });

// ------------------------------------------------------------------------------------------------- the picture

/// The three that were photographed; the fourth is the cassette its sounds are on.
static PHOTOS: [&[u8]; 3] = [aq_suite::photo!("tine-piano"), aq_suite::photo!("toy-piano"), aq_suite::photo!("music-box")];
const TAPE: usize = 3;

/// How high the strip under the stage is.
const STRIP: f32 = 34.0;

fn font() -> Font { Font::new(13).bold() }

/// One of them in its place, in so much light and, when it is crushed, in so many squares.
fn show(c: &mut Canvas, q: Rect, k: usize, light: f32, squares: u32, turn: f32) {
    if k != TAPE {
        // Each stands on the floor with what is lowest on its photograph.
        let q = Rect::new(q.x, q.y + (1.0 - stand::foot(PHOTOS[k]).1) * q.h, q.w, q.h);
        if squares == 0 { stand::add(c, q, PHOTOS[k], light, false) } else { stand::squares(c, q, PHOTOS[k], light, squares) }
        return;
    }
    let w = 0.92 * q.w;
    let r = Rect::new(q.cx() - 0.5 * w, q.bottom() - 0.66 * w, w, 0.63 * w);
    // It stands on the floor, as they all do.
    let high = r.w / machine::CASSETTE.shape();
    let r = Rect::new(r.x, r.bottom() - high, r.w, high);
    c.fill_rrect(r.inset(1.0), 7.0, rgb(0x0a0807));
    machine::cassette(c, r, turn, MODEL_NAMES[TAPE], rgb(0xb4552d));
    c.fill_rrect(r, 7.0, clear(0x050403, 0.94 * (1.0 - light.min(1.0))));
    if squares == 0 { return; }
    // Its print falls apart into squares.
    let s = r.w / squares as f32;
    let mut dice = picture::dice(9);
    for y in 0..(r.h / s) as usize { for x in 0..squares as usize { let v = dice.next_unit(); c.fill_rect(Rect::new(r.x + x as f32 * s, r.y + y as f32 * s, s, s), if v > 0.5 { clear(0xffe0b8, 0.22 * (v - 0.5)) } else { clear(0x000000, 0.50 * (0.5 - v)) }); } }
}

fn draw(p: &mut AqPaint) {
    let r = p.plot;
    let chosen = (p.plain("model").max(0.0) as usize).min(TAPE);
    let at = stand::places(r, 4, chosen);
    let of = |id: &str| p.model.norm(id).clamp(0.0, 1.0);
    let (wobble, vinyl, crush, warmth) = (of("wobble"), of("vinyl"), of("crush"), (12.0 * of("warmth")).round() / 12.0);
    let loud = faces::whole(p).min(1.0);
    let tick = scene::tick();
    let plays = loud > 0.004;
    let squares = if crush < 0.02 { 0 } else { (22.0 * (200.0f32 / 22.0).powf(1.0 - crush)).round() as u32 };
    let hot = p.mouse.and_then(|(x, y)| at.iter().position(|q| q.contains(x, y)));
    // The warmer it is, the more the lamp glows.
    let lamp = rgb(0xffe7c8).mix(rgb(0xff8f38), warmth);
    p.still((chosen, (12.0 * warmth) as i32), |c, r| {
        scene::room(c, r, 0x1d130c, 0x0a0706, (at[chosen].cx(), r.y - 30.0, 0.66 * r.w, lamp.with_alpha(58)));
        let (x, foot) = (at[chosen].cx(), at[chosen].bottom());
        for k in 0..7 {
            let grow = 1.0 + 0.16 * k as f32;
            c.fill_polygon(&[(x - 16.0 * grow, r.y), (x + 16.0 * grow, r.y), (x + 0.47 * at[chosen].w * grow, foot), (x - 0.47 * at[chosen].w * grow, foot)], lamp.with_alpha(5));
        }
        // An old wooden floor.
        let floor = Rect::new(r.x, foot - 16.0, r.w, r.bottom() - foot + 16.0);
        c.fill_rect_gradient(floor, rgb(0x2b1a0f), rgb(0x0b0705), 0.0);
        scene::grain(c, floor, 24, clear(0x000000, 0.30), clear(0xffc080, 0.06), 17);
        c.fill_radial(Rect::new(x - 0.70 * at[chosen].w, foot - 16.0, 1.4 * at[chosen].w, 34.0), lamp.with_alpha(84), lamp.with_alpha(0));
        for (k, q) in at.iter().enumerate() {
            c.fill_radial(Rect::new(q.cx() - 0.48 * q.w, foot - 8.0, 0.96 * q.w, 14.0), clear(0x000000, 0.75), clear(0x000000, 0.0));
            if k != chosen { show(c, *q, k, 0.36, 0, 0.0); }
        }
        c.fill_rect_gradient(Rect::new(r.x, r.bottom() - STRIP, r.w, STRIP), rgb(0x0c0908), rgb(0x060505), 0.0);
        c.line(r.x, r.bottom() - STRIP, r.right(), r.bottom() - STRIP, 1.0, clear(0xffffff, 0.08));
    });
    // The one in the light sways with the wobble, in coarse squares when it is crushed.
    let sway = if plays { 7.0 * wobble * (0.13 * tick).sin() } else { 0.0 };
    let q = at[chosen];
    let c = &mut *p.c;
    if plays { scene::glow(c, q.cx(), q.cy(), 0.74 * q.w, lamp.with_alpha((34.0 * loud.sqrt()) as u8)); }
    show(c, Rect::new(q.x + sway, q.y, q.w, q.h), chosen, 0.80 + 0.16 * loud.sqrt(), squares, if plays { 0.09 * tick } else { 0.0 });
    // Dust and scratches of the vinyl, others with every turn while it plays.
    if vinyl > 0.005 {
        let mut dice = picture::dice(31 + if plays { (tick / 5.0) as u64 } else { 0 });
        let high = r.h - STRIP;
        for _ in 0..(vinyl * 110.0) as usize { let (x, y, s) = (r.x + r.w * dice.next_unit(), r.y + high * dice.next_unit(), 0.5 + 0.8 * dice.next_unit()); c.fill_circle(x, y, s, clear(0xffeed8, 0.16 + 0.34 * dice.next_unit())); }
        for _ in 0..(vinyl * 5.0).round() as usize { let (x, y, l) = (r.x + r.w * dice.next_unit(), r.y + high * dice.next_unit(), 20.0 + 60.0 * dice.next_unit()); c.line(x, y, x + 3.0, (y + l).min(r.bottom() - STRIP), 0.8, clear(0xffeed8, 0.20)); }
    }
    let white = p.ink(rgb(0xffffff));
    if let Some(k) = hot.filter(|k| *k != chosen) {
        show(p.c, at[k], k, if k == TAPE { 0.72 } else { 0.34 }, 0, 0.0);
        let w = p.c.text_width(font(), MODEL_NAMES[k]);
        let x = at[k].cx() - 0.5 * w;
        p.c.fill_rrect(Rect::new(x - 8.0, at[k].bottom() - 24.0, w + 16.0, 21.0), 10.5, clear(0x000000, 0.72));
        p.c.text(font(), x, at[k].bottom() - 21.5, white, MODEL_NAMES[k]);
    }
    p.c.text(Font::new(19).bold(), r.x + 18.0, r.bottom() - STRIP + 6.0, white, MODEL_NAMES[chosen]);
}

fn act(a: &mut AqAct) {
    if !matches!(a.mouse, AqMouse::Press { .. }) { return; }
    let chosen = (a.model.plain("model").max(0.0) as usize).min(TAPE);
    let Some(k) = stand::places(a.plot, 4, chosen).iter().position(|q| q.contains(a.x, a.y)) else { return };
    // The one in the light plays as long as it is held.
    if k == chosen { a.play = Some((60, 0.8)); } else { a.set.push(("model", k as i32)); }
}

aq_ui::aq_spec! {
    name: "AQ Lo-Fi Keys",
    short: "Lo-Fi Keys",
    about: "Dusty electric piano, toy piano, music box and tape keys with wobble, vinyl, crush, warmth and reverb",
    category: "Keys",
    family: Keys,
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

/// 32 factory sounds: dusty tines, toy bars, music-box combs and worn tape keyboards. Every preset describes the
/// complete sound; unlisted settings stay at their default. Names and sounds are original, without third-party brands.
pub const PRESETS: PresetTable = &[
    // Electric piano (12).
    ("Dusty Tines", &[
        ("tone", "-6"), ("decay", "55"), ("wobble", "22"), ("vinyl", "18"), ("space", "26"), ("warmth", "32"),
        ("attack", "4 ms"), ("release", "330 ms"), ("bright", "50"), ("hammer", "48"), ("body", "48"), ("chorus", "14"),
        ("reverb", "26"), ("comp", "14"),
    ]),
    ("Clean Tine", &[
        ("tone", "10"), ("decay", "62"), ("wobble", "6"), ("vinyl", "4"), ("space", "18"), ("warmth", "12"),
        ("bright", "68"), ("hammer", "42"), ("body", "36"), ("chorus", "8"), ("reverb", "18"), ("comp", "8"),
        ("output", "-1"),
    ]),
    ("Bright Bell Tine", &[
        ("tone", "28"), ("decay", "58"), ("wobble", "8"), ("vinyl", "5"), ("space", "24"), ("warmth", "14"),
        ("bright", "88"), ("hammer", "62"), ("stretch", "65"), ("body", "40"), ("pedal", "55"), ("chorus", "16"),
        ("reverb", "26"), ("delay", "10"),
    ]),
    ("Mellow Reed", &[
        ("tone", "-26"), ("decay", "60"), ("wobble", "16"), ("vinyl", "10"), ("space", "28"), ("warmth", "42"),
        ("attack", "9 ms"), ("release", "480 ms"), ("bright", "26"), ("hammer", "28"), ("body", "55"), ("chorus", "18"),
        ("reverb", "32"), ("comp", "18"),
    ]),
    ("Bark Tine", &[
        ("tone", "14"), ("decay", "52"), ("wobble", "8"), ("vinyl", "6"), ("space", "20"), ("warmth", "55"),
        ("release", "280 ms"), ("bright", "84"), ("hammer", "78"), ("body", "78"), ("comp", "30"), ("reverb", "20"),
    ]),
    ("Ballad Dust", &[
        ("tone", "-14"), ("decay", "66"), ("wobble", "24"), ("vinyl", "22"), ("space", "42"), ("warmth", "38"),
        ("attack", "7 ms"), ("release", "520 ms"), ("bright", "40"), ("hammer", "30"), ("pedal", "62"), ("chorus", "22"),
        ("delay", "14"), ("reverb", "42"), ("comp", "16"),
    ]),
    ("Vinyl Warmth", &[
        ("tone", "-18"), ("decay", "58"), ("wobble", "28"), ("vinyl", "72"), ("space", "30"), ("warmth", "52"),
        ("release", "380 ms"), ("bright", "44"), ("hammer", "34"), ("body", "58"), ("chorus", "12"), ("reverb", "34"),
        ("comp", "20"),
    ]),
    ("Crushed Radio", &[
        ("tone", "-4"), ("decay", "50"), ("wobble", "14"), ("vinyl", "30"), ("crush", "62"), ("space", "22"),
        ("warmth", "48"), ("bright", "52"), ("hammer", "50"), ("reverb", "18"), ("comp", "28"), ("output", "-1"),
    ]),
    ("Tape Echo Tines", &[
        ("tone", "-10"), ("decay", "60"), ("wobble", "34"), ("vinyl", "20"), ("space", "34"), ("warmth", "40"),
        ("bright", "46"), ("delay", "46"), ("chorus", "18"), ("reverb", "28"), ("comp", "16"),
    ]),
    ("Night Lounge", &[
        ("tone", "-12"), ("decay", "64"), ("wobble", "20"), ("vinyl", "12"), ("space", "38"), ("warmth", "28"),
        ("bright", "48"), ("chorus", "34"), ("reverb", "40"), ("delay", "10"), ("width", "82"), ("comp", "14"),
    ]),
    ("Studio Tine", &[
        ("tone", "4"), ("decay", "56"), ("wobble", "4"), ("vinyl", "2"), ("space", "14"), ("warmth", "10"),
        ("bright", "60"), ("hammer", "54"), ("body", "30"), ("stretch", "40"), ("chorus", "4"), ("reverb", "14"),
        ("reverb_type", "Room"), ("delay", "18"), ("width", "45"), ("comp", "12"),
    ]),
    ("Pedal Bloom", &[
        ("tone", "-8"), ("decay", "64"), ("wobble", "14"), ("vinyl", "10"), ("space", "42"), ("warmth", "26"),
        ("release", "700 ms"), ("bright", "50"), ("pedal", "85"), ("damper", "25"), ("chorus", "20"), ("reverb", "38"),
        ("delay", "12"),
    ]),
    // Toy piano (8).
    ("Toy Attic", &[
        ("model", "Toy Piano"), ("tone", "8"), ("decay", "48"), ("wobble", "18"), ("vinyl", "24"), ("space", "24"),
        ("warmth", "24"), ("attack", "2 ms"), ("release", "220 ms"), ("bright", "62"), ("hammer", "55"), ("body", "35"),
        ("chorus", "10"), ("reverb", "26"), ("comp", "12"),
    ]),
    ("Music Room Toy", &[
        ("model", "Toy Piano"), ("tone", "-10"), ("decay", "55"), ("wobble", "12"), ("vinyl", "12"), ("space", "34"),
        ("warmth", "36"), ("bright", "48"), ("hammer", "42"), ("pedal", "60"), ("release", "320 ms"), ("reverb", "34"),
        ("chorus", "16"),
    ]),
    ("Tiny Staccato", &[
        ("model", "Toy Piano"), ("tone", "4"), ("decay", "22"), ("wobble", "8"), ("vinyl", "16"), ("space", "18"),
        ("warmth", "24"), ("attack", "1 ms"), ("release", "110 ms"), ("bright", "60"), ("hammer", "65"), ("damper", "75"),
        ("reverb", "18"), ("comp", "16"),
    ]),
    ("Toy Tape", &[
        ("model", "Toy Piano"), ("tone", "-4"), ("decay", "44"), ("wobble", "52"), ("vinyl", "36"), ("crush", "18"),
        ("space", "26"), ("warmth", "42"), ("bright", "52"), ("hammer", "46"), ("drift", "40"), ("flutter", "45"),
        ("reverb", "28"),
    ]),
    ("Toy Box Crush", &[
        ("model", "Toy Piano"), ("tone", "2"), ("decay", "46"), ("wobble", "14"), ("vinyl", "24"), ("crush", "68"),
        ("space", "20"), ("warmth", "40"), ("bright", "58"), ("hammer", "58"), ("reverb", "18"), ("comp", "24"),
    ]),
    ("Glass Toy Bars", &[
        ("model", "Toy Piano"), ("tone", "24"), ("decay", "60"), ("wobble", "10"), ("vinyl", "6"), ("space", "34"),
        ("warmth", "12"), ("bright", "82"), ("hammer", "60"), ("stretch", "70"), ("body", "25"), ("chorus", "14"),
        ("reverb", "32"), ("delay", "12"),
    ]),
    ("Toy Lullaby", &[
        ("model", "Toy Piano"), ("tone", "-18"), ("decay", "62"), ("wobble", "22"), ("vinyl", "20"), ("space", "52"),
        ("warmth", "28"), ("attack", "5 ms"), ("release", "520 ms"), ("bright", "36"), ("hammer", "26"), ("pedal", "70"),
        ("reverb", "48"), ("delay", "20"), ("chorus", "20"),
    ]),
    ("Toy Room", &[
        ("model", "Toy Piano"), ("tone", "-6"), ("decay", "50"), ("wobble", "12"), ("vinyl", "14"), ("space", "40"),
        ("warmth", "30"), ("bright", "55"), ("hammer", "48"), ("reverb_type", "Room"), ("reverb", "46"), ("chorus", "8"),
        ("delay", "8"),
    ]),
    // Music box (7).
    ("Music Box", &[
        ("model", "Music Box"), ("tone", "6"), ("decay", "62"), ("wobble", "10"), ("vinyl", "12"), ("space", "36"),
        ("warmth", "18"), ("release", "520 ms"), ("bright", "58"), ("hammer", "38"), ("pedal", "55"), ("chorus", "10"),
        ("reverb", "36"),
    ]),
    ("Crystal Music Box", &[
        ("model", "Music Box"), ("tone", "22"), ("decay", "68"), ("wobble", "8"), ("vinyl", "4"), ("space", "44"),
        ("warmth", "8"), ("release", "700 ms"), ("bright", "82"), ("hammer", "42"), ("stretch", "60"), ("chorus", "16"),
        ("delay", "14"), ("reverb", "46"), ("reverb_type", "Hall"),
    ]),
    ("Metallic Comb", &[
        ("model", "Music Box"), ("tone", "12"), ("decay", "72"), ("wobble", "16"), ("vinyl", "16"), ("space", "38"),
        ("warmth", "30"), ("bright", "74"), ("hammer", "50"), ("body", "60"), ("stretch", "75"), ("chorus", "12"),
        ("reverb", "38"),
    ]),
    ("Music Box Lullaby", &[
        ("model", "Music Box"), ("tone", "-12"), ("decay", "70"), ("wobble", "20"), ("vinyl", "18"), ("space", "54"),
        ("warmth", "28"), ("attack", "6 ms"), ("release", "900 ms"), ("bright", "38"), ("hammer", "24"), ("pedal", "72"),
        ("reverb", "50"), ("delay", "16"), ("chorus", "18"),
    ]),
    ("Music Box Tape", &[
        ("model", "Music Box"), ("tone", "-4"), ("decay", "64"), ("wobble", "46"), ("vinyl", "32"), ("crush", "14"),
        ("space", "36"), ("warmth", "36"), ("bright", "52"), ("hammer", "36"), ("drift", "36"), ("flutter", "40"),
        ("reverb", "34"),
    ]),
    ("Broken Comb", &[
        ("model", "Music Box"), ("tone", "0"), ("decay", "58"), ("wobble", "30"), ("vinyl", "40"), ("crush", "52"),
        ("space", "30"), ("warmth", "44"), ("bright", "60"), ("hammer", "46"), ("stretch", "100"), ("drift", "50"),
        ("reverb", "30"), ("comp", "20"),
    ]),
    ("Hall of Pins", &[
        ("model", "Music Box"), ("tone", "-8"), ("decay", "78"), ("wobble", "14"), ("vinyl", "10"), ("space", "70"),
        ("warmth", "18"), ("release", "1500 ms"), ("bright", "50"), ("hammer", "30"), ("pedal", "80"), ("reverb", "62"),
        ("reverb_type", "Hall"), ("delay", "26"), ("chorus", "22"), ("width", "85"),
    ]),
    // Tape keys (5).
    ("Tape Keys", &[
        ("model", "Tape Keys"), ("tone", "-8"), ("decay", "58"), ("wobble", "36"), ("vinyl", "26"), ("space", "28"),
        ("warmth", "46"), ("attack", "14 ms"), ("release", "480 ms"), ("bright", "44"), ("hammer", "22"), ("body", "50"),
        ("chorus", "14"), ("reverb", "28"), ("comp", "18"),
    ]),
    ("Dusty Tape Piano", &[
        ("model", "Tape Keys"), ("tone", "-16"), ("decay", "56"), ("wobble", "44"), ("vinyl", "44"), ("crush", "24"),
        ("space", "30"), ("warmth", "58"), ("attack", "12 ms"), ("release", "420 ms"), ("bright", "38"), ("hammer", "26"),
        ("drift", "42"), ("flutter", "38"), ("reverb", "30"), ("comp", "22"),
    ]),
    ("Worn Cassette", &[
        ("model", "Tape Keys"), ("tone", "-20"), ("decay", "52"), ("wobble", "58"), ("vinyl", "52"), ("crush", "36"),
        ("space", "24"), ("warmth", "64"), ("attack", "18 ms"), ("release", "380 ms"), ("bright", "34"), ("hammer", "20"),
        ("drift", "55"), ("flutter", "55"), ("chorus", "20"), ("reverb", "24"), ("comp", "26"),
    ]),
    ("Melting Tape", &[
        ("model", "Tape Keys"), ("tone", "-12"), ("decay", "62"), ("wobble", "82"), ("vinyl", "30"), ("crush", "12"),
        ("space", "38"), ("warmth", "48"), ("attack", "16 ms"), ("release", "620 ms"), ("bright", "42"), ("hammer", "22"),
        ("drift", "80"), ("flutter", "70"), ("delay", "22"), ("reverb", "38"), ("chorus", "24"),
    ]),
    ("Soft Tape Keys", &[
        ("model", "Tape Keys"), ("tone", "-2"), ("decay", "64"), ("wobble", "18"), ("vinyl", "8"), ("space", "34"),
        ("warmth", "30"), ("attack", "20 ms"), ("release", "700 ms"), ("bright", "54"), ("hammer", "16"), ("body", "40"),
        ("pedal", "65"), ("chorus", "18"), ("reverb", "36"), ("delay", "8"), ("comp", "14"),
    ]),
];

// ---------------------------------------------------------------------------------------------------------------
// Patch: all settings in DSP units. `set` publishes a target; the DSP glides every continuous control on a fixed
// 16-sample grid so nothing depends on the host block size and preset changes never click.

#[derive(Clone, Copy)]
pub struct KeysPatch {
    tone: f32,
    decay: f32,
    wobble: f32,
    vinyl: f32,
    crush: f32,
    space: f32,
    warmth: f32,
    model: i32,
    attack: f32,
    release: f32,
    velocity_mode: i32,
    bright: f32,
    hammer: f32,
    stretch: f32,
    damper: f32,
    pedal: f32,
    body: f32,
    width: f32,
    output_db: f32,
    wow_rate: f32,
    flutter: f32,
    drift: f32,
    mod_wheel: f32,
    vibrato: f32,
    vib_rate: f32,
    reverb_type: i32,
    chorus: f32,
    delay: f32,
    reverb: f32,
    comp: f32,
}

impl KeysPatch {
    fn from_steps(steps: &[i32]) -> Self {
        let mut st = [0i32; 31];
        for (k, slot) in st.iter_mut().enumerate() {
            *slot = steps.get(k).copied().unwrap_or(PARAMS[k].start);
        }
        let p = ParamView { steps: &st, defs: &PARAMS };
        KeysPatch {
            tone: (p.f(P_TONE) / 100.0).clamp(-1.0, 1.0),
            decay: (p.f(P_DECAY) / 100.0).clamp(0.0, 1.0),
            wobble: (p.f(P_WOBBLE) / 100.0).clamp(0.0, 1.0),
            vinyl: (p.f(P_VINYL) / 100.0).clamp(0.0, 1.0),
            crush: (p.f(P_CRUSH) / 100.0).clamp(0.0, 1.0),
            space: (p.f(P_SPACE) / 100.0).clamp(0.0, 1.0),
            warmth: (p.f(P_WARMTH) / 100.0).clamp(0.0, 1.0),
            model: p.i(P_MODEL).clamp(0, 3),
            attack: (p.f(P_ATTACK) / 1000.0).clamp(0.0008, 0.2),
            release: (p.f(P_RELEASE) / 1000.0).clamp(0.02, 3.0),
            velocity_mode: p.i(P_VELOCITY).clamp(0, 2),
            bright: (p.f(P_BRIGHT) / 100.0).clamp(0.0, 1.0),
            hammer: (p.f(P_HAMMER) / 100.0).clamp(0.0, 1.0),
            stretch: (p.f(P_STRETCH) / 100.0).clamp(0.0, 1.0),
            damper: (p.f(P_DAMPER) / 100.0).clamp(0.0, 1.0),
            pedal: (p.f(P_PEDAL) / 100.0).clamp(0.0, 1.0),
            body: (p.f(P_BODY) / 100.0).clamp(0.0, 1.0),
            width: (p.f(P_WIDTH) / 100.0).clamp(0.0, 1.0),
            output_db: p.f(P_OUTPUT).clamp(-18.0, 6.0),
            wow_rate: p.f(P_WOW_RATE).clamp(0.2, 4.0),
            flutter: (p.f(P_FLUTTER) / 100.0).clamp(0.0, 1.0),
            drift: (p.f(P_DRIFT) / 100.0).clamp(0.0, 1.0),
            mod_wheel: (p.f(P_MOD_WHEEL) / 100.0).clamp(0.0, 1.0),
            vibrato: (p.f(P_VIBRATO) / 100.0).clamp(0.0, 1.0),
            vib_rate: p.f(P_VIB_RATE).clamp(0.5, 8.0),
            reverb_type: p.i(P_REVERB_TYPE).clamp(0, 2),
            chorus: (p.f(P_CHORUS) / 100.0).clamp(0.0, 1.0),
            delay: (p.f(P_DELAY) / 100.0).clamp(0.0, 1.0),
            reverb: (p.f(P_REVERB) / 100.0).clamp(0.0, 1.0),
            comp: (p.f(P_COMP) / 100.0).clamp(0.0, 1.0),
        }
    }

    /// Smooth every continuous control from `self` toward `target`; discrete choices snap (the voices crossfade
    /// models and the reverb weights crossfade on the post grid).
    fn glide(&mut self, target: &KeysPatch, a: f32) {
        fn s(cur: &mut f32, tgt: f32, a: f32) {
            *cur += a * (tgt - *cur);
        }
        s(&mut self.tone, target.tone, a);
        s(&mut self.decay, target.decay, a);
        s(&mut self.wobble, target.wobble, a);
        s(&mut self.vinyl, target.vinyl, a);
        s(&mut self.crush, target.crush, a);
        s(&mut self.space, target.space, a);
        s(&mut self.warmth, target.warmth, a);
        s(&mut self.attack, target.attack, a);
        s(&mut self.release, target.release, a);
        s(&mut self.bright, target.bright, a);
        s(&mut self.hammer, target.hammer, a);
        s(&mut self.stretch, target.stretch, a);
        s(&mut self.damper, target.damper, a);
        s(&mut self.pedal, target.pedal, a);
        s(&mut self.body, target.body, a);
        s(&mut self.width, target.width, a);
        s(&mut self.output_db, target.output_db, a);
        s(&mut self.wow_rate, target.wow_rate, a);
        s(&mut self.flutter, target.flutter, a);
        s(&mut self.drift, target.drift, a);
        s(&mut self.mod_wheel, target.mod_wheel, a);
        s(&mut self.vibrato, target.vibrato, a);
        s(&mut self.vib_rate, target.vib_rate, a);
        s(&mut self.chorus, target.chorus, a);
        s(&mut self.delay, target.delay, a);
        s(&mut self.reverb, target.reverb, a);
        s(&mut self.comp, target.comp, a);
        self.model = target.model;
        self.velocity_mode = target.velocity_mode;
        self.reverb_type = target.reverb_type;
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Post chain controls, smoothed on a fixed 16-sample grid aligned to the instance start.

#[derive(Clone, Copy)]
struct PostCtl {
    tilt_db: f32,
    low_shelf_db: f32,
    width: f32,
    body: f32,
    symp: f32,
    chorus_mix: f32,
    delay_mix: f32,
    delay_fb: f32,
    space: f32,
    reverb: f32,
    rt_room: f32,
    rt_plate: f32,
    rt_hall: f32,
    warmth: f32,
    comp: f32,
    crush: f32,
    vinyl: f32,
    output: f32,
}

impl PostCtl {
    fn target(p: &KeysPatch) -> Self {
        let (rt_room, rt_plate, rt_hall) = match p.reverb_type {
            0 => (1.0, 0.0, 0.0),
            1 => (0.0, 1.0, 0.0),
            _ => (0.0, 0.0, 1.0),
        };
        PostCtl {
            // TiltEq: positive tilt_db boosts lows and cuts highs (see aq-dsp), so negate the musical tone.
            tilt_db: -p.tone * 10.0,
            low_shelf_db: p.warmth * 12.0,
            width: p.width * 1.5,
            body: p.body,
            symp: p.pedal,
            chorus_mix: p.chorus * 0.55,
            delay_mix: p.delay * 0.38,
            delay_fb: p.delay * 0.42,
            space: p.space,
            reverb: p.reverb,
            rt_room,
            rt_plate,
            rt_hall,
            warmth: p.warmth,
            comp: p.comp,
            crush: p.crush,
            vinyl: p.vinyl,
            output: 10f32.powf(p.output_db / 20.0),
        }
    }

    fn glide(&mut self, t: &PostCtl, a: f32) {
        fn s(cur: &mut f32, tgt: f32, a: f32) {
            *cur += a * (tgt - *cur);
        }
        s(&mut self.tilt_db, t.tilt_db, a);
        s(&mut self.low_shelf_db, t.low_shelf_db, a);
        s(&mut self.width, t.width, a);
        s(&mut self.body, t.body, a);
        s(&mut self.symp, t.symp, a);
        s(&mut self.chorus_mix, t.chorus_mix, a);
        s(&mut self.delay_mix, t.delay_mix, a);
        s(&mut self.delay_fb, t.delay_fb, a);
        s(&mut self.space, t.space, a);
        s(&mut self.reverb, t.reverb, a);
        s(&mut self.rt_room, t.rt_room, a);
        s(&mut self.rt_plate, t.rt_plate, a);
        s(&mut self.rt_hall, t.rt_hall, a);
        s(&mut self.warmth, t.warmth, a);
        s(&mut self.comp, t.comp, a);
        s(&mut self.crush, t.crush, a);
        s(&mut self.vinyl, t.vinyl, a);
        s(&mut self.output, t.output, a);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Voice timbre: a single 16-mode resonator bank whose mode ratios, gains, decays and pans are configured per model
// and glided when the model, brightness, stretch, decay, hammer, velocity curve or body control changes while a note
// still rings. That keeps live preset switches click-free without retriggering the note.

const N_MODES: usize = 16;
const GRID: u32 = 16;

#[derive(Clone, Copy)]
struct TimbreTarget {
    ratio: [f32; N_MODES],
    gain: [f32; N_MODES],
    decay: [f32; N_MODES],
    pan: [f32; N_MODES],
    noise_gain: f32,
    noise_decay: f32,
    noise_lp_hz: f32,
    pickup: f32,
    tape: f32,
    attack_scale: f32,
}

fn shape_velocity(v: f32, mode: i32) -> f32 {
    match mode {
        0 => 0.15 + 0.45 * v,
        2 => 0.42 + 0.65 * v,
        _ => 0.28 + 0.55 * v,
    }
}

/// Asymmetric soft saturation modelling the nonlinear magneto-electronic pickup / first amplifier stage.
/// Small signals pass nearly unchanged; larger excursions compress and generate even and odd harmonics.
#[inline]
fn pickup_sat(x: f32, amount: f32) -> f32 {
    if amount <= 1e-4 {
        return x;
    }
    let drive = 1.0 + 3.0 * amount;
    let bias = 0.30 * amount;
    let y = ((x * drive + bias).tanh() - bias.tanh()) / drive;
    x + amount * (y - x)
}

struct ModeBuilder {
    f0: f32,
    nyq: f32,
    rate: f32,
    ratio: [f32; N_MODES],
    gain: [f32; N_MODES],
    decay: [f32; N_MODES],
    pan: [f32; N_MODES],
    n: usize,
}

impl ModeBuilder {
    fn new(f0: f32, nyq: f32, rate: f32) -> Self {
        ModeBuilder { f0, nyq, rate, ratio: [1.0; N_MODES], gain: [0.0; N_MODES], decay: [0.0; N_MODES], pan: [0.0; N_MODES], n: 0 }
    }

    /// Add one struck partial. Partials above 0.46 fs or non-positive are silently skipped; the fundamental always
    /// survives because it is well below Nyquist for every key at 44.1–192 kHz.
    fn add(&mut self, ratio: f32, gain: f32, t60: f32, pan: f32) {
        if self.n >= N_MODES || !(gain > 0.0) || !(t60 > 0.0) || !ratio.is_finite() {
            return;
        }
        let f = self.f0 * ratio;
        if f >= self.nyq || f < 18.0 {
            return;
        }
        let i = self.n;
        self.n += 1;
        self.ratio[i] = ratio;
        self.gain[i] = gain;
        self.decay[i] = (-6.907_755 / (t60.max(0.004) * self.rate)).exp();
        self.pan[i] = pan;
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Sympathetic / pedal string bank: 16 high-Q chromatic modes C4..D#5 driven by the summed dry signal. The Pedal
// control sets the send; it rings on after a released key, like the sympathetic strings of a mechanical piano.

const SYMP_N: usize = 16;

struct SympBank {
    svfs: [Svf; SYMP_N],
    params: [SvfParams; SYMP_N],
    gains: [f32; SYMP_N],
    pans: [f32; SYMP_N],
    inv_q: f32,
}

impl SympBank {
    fn new(rate: f32) -> Self {
        let q = 70.0f32;
        let freqs: [f32; SYMP_N] = std::array::from_fn(|i| {
            let midi = 60.0 + i as f32;
            440.0 * 2f32.powf((midi - 69.0) / 12.0)
        });
        let gains: [f32; SYMP_N] = std::array::from_fn(|i| 0.30 + 0.18 * (0.5 + 0.5 * (i as f32 * 0.71 + 0.3).sin()));
        let pans: [f32; SYMP_N] = std::array::from_fn(|i| (i % 5) as f32 * 0.25 - 0.5);
        let params: [SvfParams; SYMP_N] = std::array::from_fn(|i| SvfParams::new(rate, freqs[i], q));
        SympBank { svfs: [Svf::new(); SYMP_N], params, gains, pans, inv_q: 1.0 / q }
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
        for i in 0..SYMP_N {
            let band = self.svfs[i].process_with(x, &self.params[i]).band * self.inv_q;
            let g = band * self.gains[i];
            let p = self.pans[i] * 0.6;
            l += g * (1.0 - p);
            r += g * (1.0 + p);
        }
        (l, r)
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Voice

pub struct KeysVoice {
    rate: f32,
    // Modal resonator state.
    phase: [f32; N_MODES],
    ratio: [f32; N_MODES],
    gain: [f32; N_MODES],
    env: [f32; N_MODES],
    decay: [f32; N_MODES],
    pan: [f32; N_MODES],
    base_inc: [f32; N_MODES],
    // Targets for the glide.
    ratio_t: [f32; N_MODES],
    gain_t: [f32; N_MODES],
    decay_t: [f32; N_MODES],
    pan_t: [f32; N_MODES],
    prev_gain_t: [f32; N_MODES],
    pickup_cur: f32,
    pickup_t: f32,
    tape_cur: f32,
    tape_t: f32,
    noise_gain_cur: f32,
    noise_gain_t: f32,
    noise_decay_cur: f32,
    noise_decay_t: f32,
    noise_lp_hz_cur: f32,
    noise_lp_hz_t: f32,
    noise_coef: f32,
    attack_scale_cur: f32,
    attack_scale_t: f32,
    // Cached patch fields the timbre depends on.
    c_model: i32,
    c_bright: f32,
    c_stretch: f32,
    c_decay: f32,
    c_hammer: f32,
    c_vel_mode: i32,
    c_body: f32,
    c_valid: bool,
    // Note identity.
    start_pitch: f32,
    f0_base: f32,
    key: f32,
    vel: f32,
    vel_gain: f32,
    voice_pan: f32,
    seed: u32,
    age: u64,
    // Envelope.
    active: bool,
    releasing: bool,
    env_attack: f32,
    attack_coef: f32,
    rel_gain: f32,
    rel_coef: f32,
    // Attack noise excitation.
    noise: Noise,
    noise_lp: f32,
    noise_env: f32,
    // Pitch modulation LFO phases.
    wow_phase: f32,
    flutter_phase: f32,
    drift_phase: f32,
    drift_phase2: f32,
    vib_phase: f32,
    // CC1 / pressure tone lift.
    bright_lp_l: f32,
    bright_lp_r: f32,
    bright_coef: f32,
    // Fixed control grid.
    grid: u32,
    a_gain: f32,
    a_ratio: f32,
    a_decay: f32,
}

impl KeysVoice {
    fn empty(rate: f32) -> Self {
        let fast = (-6.907_755 / (0.05 * rate)).exp();
        KeysVoice {
            rate,
            phase: [0.0; N_MODES],
            ratio: [1.0; N_MODES],
            gain: [0.0; N_MODES],
            env: [0.0; N_MODES],
            decay: [fast; N_MODES],
            pan: [0.0; N_MODES],
            base_inc: [0.0; N_MODES],
            ratio_t: [1.0; N_MODES],
            gain_t: [0.0; N_MODES],
            decay_t: [fast; N_MODES],
            pan_t: [0.0; N_MODES],
            prev_gain_t: [0.0; N_MODES],
            pickup_cur: 0.0,
            pickup_t: 0.0,
            tape_cur: 0.0,
            tape_t: 0.0,
            noise_gain_cur: 0.0,
            noise_gain_t: 0.0,
            noise_decay_cur: fast,
            noise_decay_t: fast,
            noise_lp_hz_cur: 2000.0,
            noise_lp_hz_t: 2000.0,
            noise_coef: 1.0 - (-TAU * 2000.0 / rate).exp(),
            attack_scale_cur: 1.0,
            attack_scale_t: 1.0,
            c_model: -1,
            c_bright: -1.0,
            c_stretch: -1.0,
            c_decay: -1.0,
            c_hammer: -1.0,
            c_vel_mode: -1,
            c_body: -1.0,
            c_valid: false,
            start_pitch: 60.0,
            f0_base: 261.6256,
            key: 60.0,
            vel: 0.8,
            vel_gain: 0.0,
            voice_pan: 0.0,
            seed: 0,
            age: 0,
            active: false,
            releasing: false,
            env_attack: 0.0,
            attack_coef: 1.0,
            rel_gain: 0.0,
            rel_coef: 0.99,
            noise: Noise::white(1),
            noise_lp: 0.0,
            noise_env: 0.0,
            wow_phase: 0.0,
            flutter_phase: 0.0,
            drift_phase: 0.0,
            drift_phase2: 0.0,
            vib_phase: 0.0,
            bright_lp_l: 0.0,
            bright_lp_r: 0.0,
            bright_coef: 1.0 - (-TAU * 700.0 / rate).exp(),
            grid: 0,
            a_gain: 1.0 - (-(GRID as f32) / (0.022 * rate)).exp(),
            a_ratio: 1.0 - (-(GRID as f32) / (0.038 * rate)).exp(),
            a_decay: 1.0 - (-(GRID as f32) / (0.038 * rate)).exp(),
        }
    }

    fn release_time(&self, patch: &KeysPatch) -> f32 {
        (patch.release * (1.90 - 1.35 * patch.damper)).max(0.02)
    }

    /// Compute the target timbre for the current patch, key and velocity. Pure computation on the voice; the caller
    /// copies it into the target arrays and glides toward them.
    fn build_target(&self, patch: &KeysPatch) -> TimbreTarget {
        let rate = self.rate;
        let key = self.key;
        let f0 = self.f0_base;
        let v = self.vel;
        let vb = shape_velocity(v, patch.velocity_mode).clamp(0.0, 1.2);
        let bright = patch.bright.clamp(0.0, 1.0);
        let s = patch.stretch.clamp(0.0, 1.0);
        let hammer = patch.hammer.clamp(0.0, 1.0);
        let body = patch.body.clamp(0.0, 1.0);
        let key_scale = 2f32.powf(-(key - 60.0) / 12.0 * 0.32).clamp(0.50, 1.70);
        let dscale = (0.35 + 1.65 * patch.decay.clamp(0.0, 1.0).powf(1.4)) * key_scale;
        let bscale = (0.38 + 1.30 * vb * (0.42 + 0.58 * bright)).clamp(0.35, 1.9);
        let stretch_i = 0.45 + 1.10 * s;
        let nyq = 0.46 * rate;
        let mut m = ModeBuilder::new(f0, nyq, rate);
        let noise_gain: f32;
        let noise_t60: f32;
        let noise_lp: f32;
        let pickup: f32;
        let tape: f32;
        let attack_scale: f32;

        match patch.model {
            1 => {
                // Toy piano: free-free metal bars, Euler-Bernoulli ratios 1 : 2.756 : 5.404 : 8.933 : 13.345.
                m.add(1.0, 1.00, 1.15 * dscale, 0.00);
                m.add(1.0035, 0.28, 0.95 * dscale, 0.30);
                m.add(1.0 + 1.756 * stretch_i, 0.68 * bscale.powf(0.95), 0.52 * dscale, -0.28);
                m.add(1.0 + 1.756 * stretch_i + 0.012, 0.18 * bscale.powf(0.95), 0.44 * dscale, 0.30);
                m.add(1.0 + 4.404 * stretch_i, 0.62 * bscale.powf(1.10), 0.24 * dscale, 0.18);
                m.add(1.0 + 7.933 * stretch_i, 0.62 * bscale.powf(1.25), 0.12 * dscale, -0.32);
                m.add(1.0 + 12.345 * stretch_i, 0.38 * bscale.powf(1.35), 0.055 * dscale, 0.32);
                m.add(2.0, 0.05 * bscale.powf(0.60), 0.35 * dscale, 0.00);
                noise_gain = 2.30 * (0.15 + 1.25 * hammer) * (0.35 + 0.65 * v) * (0.60 + 0.70 * vb);
                noise_t60 = 0.003 + 0.006 * hammer;
                noise_lp = 2600.0 + 11000.0 * vb * (0.45 + 0.55 * bright);
                pickup = 0.05 + 0.15 * body;
                tape = 0.10;
                attack_scale = 0.38;
            }
            2 => {
                // Music box: comb tine clamped at one end, cantilever ratios 1 : 6.267 : 17.55 : 34.39; paired
                // detuned modes for metallic shimmer and a long, sparse decay.
                m.add(1.0, 1.00, 3.60 * dscale, 0.00);
                m.add(1.0012, 0.42, 3.15 * dscale, -0.32);
                m.add(1.0 + 5.267 * stretch_i, 0.45 * bscale.powf(1.15), 0.42 * dscale, 0.30);
                m.add(1.0 + 5.267 * stretch_i + 0.022, 0.15 * bscale.powf(1.15), 0.34 * dscale, -0.30);
                m.add(1.0 + 16.55 * stretch_i, 0.25 * bscale.powf(1.30), 0.085 * dscale, 0.20);
                m.add(1.0 + 16.55 * stretch_i + 0.03, 0.045 * bscale.powf(1.30), 0.065 * dscale, -0.22);
                m.add(1.0 + 33.39 * stretch_i, 0.04 * bscale.powf(1.40), 0.028 * dscale, 0.00);
                noise_gain = 1.05 * (0.15 + 1.25 * hammer) * (0.35 + 0.65 * v) * (0.60 + 0.70 * vb);
                noise_t60 = 0.004 + 0.006 * hammer;
                noise_lp = 2800.0 + 10500.0 * vb * (0.40 + 0.60 * bright);
                pickup = 0.02 + 0.05 * body;
                tape = 0.10;
                attack_scale = 0.55;
            }
            3 => {
                // Tape keys: mellow harmonic keyboard partials with a soft attack, tape spin-up, intrinsic transport
                // instability and tape-like saturation. Upper partials wear a touch of stiffness-tuned stretch.
                m.add(1.0, 1.00, 1.80 * dscale, 0.00);
                m.add(1.0015, 0.42, 1.70 * dscale, 0.34);
                for n in 2..=12usize {
                    let nf = n as f32;
                    let ratio = nf * (1.0 + (s - 0.5) * 0.009 * (nf - 1.0));
                    let base = 1.0 / nf.powf(2.5);
                    let bexp = (0.30 + 0.14 * (nf - 1.0)).min(1.6);
                    let t60 = 1.80 * dscale / (1.0 + 0.30 * (nf - 1.0));
                    m.add(ratio, base * bscale.powf(bexp), t60, (nf * 0.7).sin() * 0.28);
                }
                noise_gain = 0.40 * (0.15 + 1.25 * hammer) * (0.35 + 0.65 * v) * (0.60 + 0.70 * vb);
                noise_t60 = 0.020 + 0.022 * hammer;
                noise_lp = 700.0 + 2600.0 * vb * (0.40 + 0.60 * bright);
                pickup = 0.30 + 0.30 * body;
                tape = 0.65;
                attack_scale = 2.60;
            }
            _ => {
                // Electric piano: cantilever tine modes 1 : 6.267 : 17.55 : 34.39 on a coupled fundamental pair,
                // plus the low harmonic partials of the tone bar/pickup path and a felt-hammer thump.
                m.add(1.0, 1.00, 2.60 * dscale, 0.00);
                m.add(1.0016, 0.36, 2.25 * dscale, 0.28);
                m.add(2.0, 0.24 * bscale.powf(0.45), 1.40 * dscale, -0.18);
                m.add(3.0, 0.11 * bscale.powf(0.65), 0.90 * dscale, 0.16);
                m.add(4.0, 0.055 * bscale.powf(0.85), 0.60 * dscale, -0.12);
                m.add(5.0, 0.028 * bscale.powf(1.00), 0.44 * dscale, 0.22);
                m.add(1.0 + 5.267 * stretch_i, 0.065 * bscale.powf(1.15), 0.30 * dscale, -0.30);
                m.add(1.0 + 16.55 * stretch_i, 0.032 * bscale.powf(1.30), 0.07 * dscale, 0.30);
                m.add(1.0 + 33.39 * stretch_i, 0.012 * bscale.powf(1.40), 0.022 * dscale, 0.00);
                m.add(8.0, 0.012 * bscale.powf(1.20), 0.22 * dscale, 0.05);
                noise_gain = 0.70 * (0.15 + 1.25 * hammer) * (0.35 + 0.65 * v) * (0.60 + 0.70 * vb);
                noise_t60 = 0.014 + 0.022 * hammer;
                noise_lp = 800.0 + 5200.0 * vb * (0.35 + 0.65 * bright) * (0.40 + 0.60 * hammer);
                pickup = (0.18 + 0.50 * body + 0.30 * vb).min(1.0);
                tape = 0.0;
                attack_scale = 1.0;
            }
        }

        // Normalise the modal energy so every model and every brightness setting has a comparable level.
        let mut norm = 0.0f32;
        for i in 0..m.n {
            norm += m.gain[i] * m.gain[i];
        }
        let norm = norm.sqrt().max(1e-4);
        let fast = (-6.907_755 / (0.05 * rate)).exp();
        let mut t = TimbreTarget {
            ratio: [1.0; N_MODES],
            gain: [0.0; N_MODES],
            decay: [fast; N_MODES],
            pan: [0.0; N_MODES],
            noise_gain,
            noise_decay: (-6.907_755 / (noise_t60.max(0.002) * rate)).exp(),
            noise_lp_hz: noise_lp.clamp(120.0, 0.42 * rate),
            pickup,
            tape,
            attack_scale,
        };
        for i in 0..m.n {
            t.ratio[i] = m.ratio[i];
            t.gain[i] = m.gain[i] / norm;
            t.decay[i] = m.decay[i];
            t.pan[i] = m.pan[i];
        }
        t
    }

    fn rebuild_target(&mut self, patch: &KeysPatch) {
        let t = self.build_target(patch);
        for i in 0..N_MODES {
            // A mode that was silent and is now requested starts with a fresh envelope and phase; its gain then
            // glides in from zero, so switching model mid-note never steps the waveform.
            if t.gain[i] > 1e-4 && self.prev_gain_t[i] <= 1e-5 {
                self.env[i] = 1.0;
                self.phase[i] = self.phase[0];
            }
            self.ratio_t[i] = t.ratio[i];
            self.gain_t[i] = t.gain[i];
            self.decay_t[i] = t.decay[i];
            self.pan_t[i] = t.pan[i];
            self.prev_gain_t[i] = t.gain[i];
        }
        self.pickup_t = t.pickup;
        self.tape_t = t.tape;
        self.noise_gain_t = t.noise_gain;
        self.noise_decay_t = t.noise_decay;
        self.noise_lp_hz_t = t.noise_lp_hz;
        self.attack_scale_t = t.attack_scale;
        self.c_model = patch.model;
        self.c_bright = patch.bright;
        self.c_stretch = patch.stretch;
        self.c_decay = patch.decay;
        self.c_hammer = patch.hammer;
        self.c_vel_mode = patch.velocity_mode;
        self.c_body = patch.body;
        self.c_valid = true;
    }

    fn snap_timbre(&mut self, patch: &KeysPatch) {
        // Rebuild from scratch: forget that a previous note might have requested modes.
        for i in 0..N_MODES {
            self.prev_gain_t[i] = 0.0;
        }
        self.rebuild_target(patch);
        for i in 0..N_MODES {
            self.ratio[i] = self.ratio_t[i];
            self.gain[i] = self.gain_t[i];
            self.decay[i] = self.decay_t[i];
            self.pan[i] = self.pan_t[i];
            self.base_inc[i] = TAU * self.f0_base * self.ratio[i] / self.rate;
            self.phase[i] = 0.0;
            self.env[i] = if self.gain[i] > 1e-6 { 1.0 } else { 0.0 };
        }
        self.pickup_cur = self.pickup_t;
        self.tape_cur = self.tape_t;
        self.noise_gain_cur = self.noise_gain_t;
        self.noise_decay_cur = self.noise_decay_t;
        self.noise_lp_hz_cur = self.noise_lp_hz_t;
        self.noise_coef = 1.0 - (-TAU * self.noise_lp_hz_cur / self.rate).exp();
        self.attack_scale_cur = self.attack_scale_t;
        self.attack_coef = 1.0 - (-1.0 / (patch.attack * self.attack_scale_cur * 0.33 * self.rate).max(1e-5)).exp();
    }

    /// Refresh the target when the patch control changes, then glide every mode/scalar toward it.
    fn voice_grid(&mut self, patch: &KeysPatch) {
        let dirty = !self.c_valid
            || self.c_model != patch.model
            || self.c_bright.to_bits() != patch.bright.to_bits()
            || self.c_stretch.to_bits() != patch.stretch.to_bits()
            || self.c_decay.to_bits() != patch.decay.to_bits()
            || self.c_hammer.to_bits() != patch.hammer.to_bits()
            || self.c_vel_mode != patch.velocity_mode
            || self.c_body.to_bits() != patch.body.to_bits();
        if dirty {
            self.rebuild_target(patch);
        }
        let (ag, ar, ad) = (self.a_gain, self.a_ratio, self.a_decay);
        for i in 0..N_MODES {
            self.gain[i] += ag * (self.gain_t[i] - self.gain[i]);
            self.ratio[i] += ar * (self.ratio_t[i] - self.ratio[i]);
            self.decay[i] += ad * (self.decay_t[i] - self.decay[i]);
            self.pan[i] += ag * (self.pan_t[i] - self.pan[i]);
            self.base_inc[i] = TAU * self.f0_base * self.ratio[i] / self.rate;
            if self.gain[i] < 1e-7 && self.gain_t[i] <= 0.0 {
                self.gain[i] = 0.0;
            }
        }
        self.pickup_cur += ag * (self.pickup_t - self.pickup_cur);
        self.tape_cur += ag * (self.tape_t - self.tape_cur);
        self.noise_gain_cur += ag * (self.noise_gain_t - self.noise_gain_cur);
        self.noise_decay_cur += ag * (self.noise_decay_t - self.noise_decay_cur);
        self.noise_lp_hz_cur += ag * (self.noise_lp_hz_t - self.noise_lp_hz_cur);
        self.noise_coef = 1.0 - (-TAU * self.noise_lp_hz_cur / self.rate).exp();
        self.attack_scale_cur += ag * (self.attack_scale_t - self.attack_scale_cur);
        self.attack_coef = 1.0 - (-1.0 / (patch.attack * self.attack_scale_cur * 0.33 * self.rate).max(1e-5)).exp();
    }
}

impl Voice for KeysVoice {
    type Patch = KeysPatch;

    fn new(rate: f32) -> Self {
        Self::empty(rate)
    }

    fn start(&mut self, note: &Note, patch: &KeysPatch, _how: Start) {
        self.active = true;
        self.releasing = false;
        self.rel_gain = 1.0;
        self.env_attack = 0.0;
        self.age = 0;
        self.grid = 0;
        self.start_pitch = note.pitch;
        self.key = note.key as f32;
        self.f0_base = 440.0 * 2f32.powf((note.pitch - 69.0) / 12.0);
        self.vel = note.velocity.clamp(0.0, 1.0);
        self.vel_gain = 0.115 * (0.10 + 0.90 * self.vel.powf(1.35));
        self.voice_pan = ((self.key - 60.0) / 48.0).clamp(-1.0, 1.0) * 0.35 + note.chance(3) * 0.05;
        self.seed = note.seed;
        self.wow_phase = note.chance(51) * TAU;
        self.flutter_phase = note.chance(53) * TAU;
        self.drift_phase = note.chance(57) * TAU;
        self.drift_phase2 = note.chance(59) * TAU;
        self.vib_phase = note.chance(61) * TAU;
        self.snap_timbre(patch);
        self.noise.reset((note.seed as u64).wrapping_mul(0x9e37_79b1) ^ 0x51a7_3c2d);
        self.noise_lp = 0.0;
        self.noise_env = 1.0;
        self.bright_lp_l = 0.0;
        self.bright_lp_r = 0.0;
        let rel_time = self.release_time(patch);
        self.rel_coef = (-6.907_755 / (rel_time * self.rate)).exp();
        self.rel_gain = 1.0;
    }

    fn stop(&mut self, _note: &Note, patch: &KeysPatch) {
        if !self.active {
            return;
        }
        self.releasing = true;
        let rel_time = self.release_time(patch);
        self.rel_coef = (-6.907_755 / (rel_time * self.rate)).exp();
        self.rel_gain = 1.0;
    }

    fn render(&mut self, note: &Note, patch: &KeysPatch, left: &mut [f32], right: &mut [f32]) -> bool {
        if !self.active {
            return false;
        }
        let frames = left.len().min(right.len());
        let rate = self.rate;
        let inv_rate = 1.0 / rate;
        let bend_ratio = ((note.pitch - self.start_pitch) / 12.0).clamp(-4.0, 4.0).exp2();
        let wheel = note.wheel.clamp(0.0, 1.0);
        let pressure = note.pressure.clamp(0.0, 1.0);
        let wheel_amt = wheel * patch.mod_wheel.clamp(0.0, 1.0);
        let vib_depth = (patch.vibrato * 0.0045 + wheel_amt * 0.0070 + pressure * 0.0020).min(0.04);
        let bright_amt = (wheel_amt * 1.2 + pressure * 0.5).clamp(0.0, 1.5);
        let wow_inc = TAU * patch.wow_rate * inv_rate;
        let flutter_inc = TAU * 6.3 * inv_rate;
        let drift_inc = TAU * 0.13 * inv_rate;
        let drift_inc2 = TAU * 0.31 * inv_rate;
        let vib_inc = TAU * patch.vib_rate * inv_rate;
        let tape = self.tape_cur.clamp(0.0, 1.0);
        let wow_amt = patch.wobble * 0.010 * (1.0 - 0.35 * patch.flutter) + tape * 0.0035;
        let fl_amt = patch.wobble * (0.0018 + 0.0032 * patch.flutter) + tape * 0.0012;
        let drift_amt = patch.wobble * (0.0012 + 0.0040 * patch.drift) + tape * 0.0022;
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
            if self.grid == 0 {
                self.voice_grid(patch);
            }
            self.grid = (self.grid + 1) % GRID;
            self.age = self.age.wrapping_add(1);
            self.wow_phase += wow_inc;
            if self.wow_phase > TAU {
                self.wow_phase -= TAU;
            }
            self.flutter_phase += flutter_inc;
            if self.flutter_phase > TAU {
                self.flutter_phase -= TAU;
            }
            self.drift_phase += drift_inc;
            if self.drift_phase > TAU {
                self.drift_phase -= TAU;
            }
            self.drift_phase2 += drift_inc2;
            if self.drift_phase2 > TAU {
                self.drift_phase2 -= TAU;
            }
            self.vib_phase += vib_inc;
            if self.vib_phase > TAU {
                self.vib_phase -= TAU;
            }
            let fresh = self.age as f32 * inv_rate;
            let spin = 1.0 - 0.011 * tape * (-fresh / 0.08).exp();
            let wob = wow_amt * self.wow_phase.sin()
                + fl_amt * self.flutter_phase.sin()
                + drift_amt * (0.6 * self.drift_phase.sin() + 0.4 * self.drift_phase2.sin());
            let pitch_factor = bend_ratio * (1.0 + wob + vib_depth * self.vib_phase.sin()) * spin;

            let mut sl = 0.0f32;
            let mut sr = 0.0f32;
            for k in 0..N_MODES {
                let a = self.gain[k] * self.env[k];
                if a > 1.2e-7 {
                    let s = a * self.phase[k].sin();
                    let pan = (self.voice_pan + self.pan[k] * 0.35).clamp(-1.0, 1.0);
                    sl += s * (1.0 - 0.5 * pan);
                    sr += s * (1.0 + 0.5 * pan);
                }
                self.phase[k] += self.base_inc[k] * pitch_factor;
                if self.phase[k] > TAU {
                    self.phase[k] -= TAU;
                }
                self.env[k] *= self.decay[k];
                if self.env[k] < 1.0e-6 {
                    self.env[k] = 0.0;
                }
            }
            if self.noise_env > 1.0e-6 {
                let n = self.noise.sample();
                self.noise_lp += self.noise_coef * (n - self.noise_lp);
                // Velocity, attack and release shape the burst through the same envelope as the modes below, so the
                // thump is never scaled by `vel_gain` twice.
                let nz = self.noise_lp * self.noise_env * self.noise_gain_cur * 1.6;
                sl += nz * (1.0 - 0.4 * self.voice_pan);
                sr += nz * (1.0 + 0.4 * self.voice_pan);
                self.noise_env *= self.noise_decay_cur;
            }
            // Pickup / first-stage saturation.
            let p = self.pickup_cur;
            if p > 1.0e-3 {
                sl = pickup_sat(sl, p);
                sr = pickup_sat(sr, p);
            }
            // CC1 / channel pressure opens the upper band above ~700 Hz.
            self.bright_lp_l += self.bright_coef * (sl - self.bright_lp_l);
            self.bright_lp_r += self.bright_coef * (sr - self.bright_lp_r);
            if bright_amt > 1.0e-3 {
                let lift = 1.0 + 1.5 * bright_amt;
                sl = self.bright_lp_l + (sl - self.bright_lp_l) * lift;
                sr = self.bright_lp_r + (sr - self.bright_lp_r) * lift;
            }
            let trem = 1.0 + 0.16 * wheel_amt * self.vib_phase.sin();
            let env = self.env_attack * self.rel_gain * self.vel_gain;
            left[i] += sl * env * trem;
            right[i] += sr * env * trem;
        }
        if !alive {
            self.env_attack = 0.0;
        }
        alive
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Instrument: Player + post chain.

/// What this instrument needs to stand at the suite's level (`aq_suite::finish`).
pub const TRIM_DB: f32 = 2.0;

pub struct LoFiKeysDsp {
    /// The suite's last stage.
    finish: aq_suite::finish::Finish,
    rate: f32,
    player: Player<KeysVoice>,
    target: KeysPatch,
    patch: KeysPatch,
    primed: bool,
    cur: PostCtl,
    body: BodyResonator,
    symp: SympBank,
    tilt_l: TiltEq,
    tilt_r: TiltEq,
    shelf_l: TptBiquad,
    shelf_r: TptBiquad,
    chorus: Chorus,
    delay_l: DelayLine,
    delay_r: DelayLine,
    delay_l_samples: f32,
    delay_r_samples: f32,
    plate: Plate,
    room: Room,
    hall: Fdn8,
    drive: Waveshaper,
    comp: Compressor,
    // Real bit-depth + sample-rate reduction.
    crush_phase: f32,
    crush_hold_l: f32,
    crush_hold_r: f32,
    // Vinyl surface noise: hiss and Poisson-triggered crackle, gated to playing activity so tails stay clean.
    hiss_noise_l: Noise,
    hiss_noise_r: Noise,
    hiss_lp_l: f32,
    hiss_lp_r: f32,
    hiss_hp_l: f32,
    hiss_hp_r: f32,
    hiss_lp_coef: f32,
    hiss_hp_coef: f32,
    crackle_rng: Rng,
    click_phase_l: f32,
    click_phase_r: f32,
    click_inc_l: f32,
    click_inc_r: f32,
    click_amp_l: f32,
    click_amp_r: f32,
    click_env_l: f32,
    click_env_r: f32,
    click_env_decay: f32,
    noise_gate: f32,
    gate_attack: f32,
    gate_release: f32,
    activity_pre: f32,
    act_decay: f32,
    // Host-block-independent grid and smoothing.
    grid: u32,
    alpha: f32,
    alpha_slow: f32,
    activity: f32,
    act_out_decay: f32,
}

const HISS_LP_HZ: f32 = 6500.0;
const HISS_HP_HZ: f32 = 300.0;
const CLICK_DECAY_S: f32 = 0.0016;

impl LoFiKeysDsp {
    fn apply_ctl(&mut self) {
        let c = self.cur;
        self.tilt_l.set(800.0, c.tilt_db);
        self.tilt_r.set(800.0, c.tilt_db);
        self.shelf_l.set(BiquadKind::LowShelf, self.rate, 180.0, 0.707, c.low_shelf_db);
        self.shelf_r.set(BiquadKind::LowShelf, self.rate, 180.0, 0.707, c.low_shelf_db);
        self.chorus.set(0.46, 9.5, 2.8, c.chorus_mix, 0.0);
        self.drive.set_mix(c.warmth * 0.95);
        let drive_db = 2.0 + 22.0 * c.warmth;
        self.drive.set_drive_db(drive_db);
        self.drive.set_bias(0.25 * c.warmth);
        // Keep the small-signal level roughly constant as the drive grows (the saturator would otherwise make a
        // Warmth = 100 patch ~10x louder and hide the harmonic colour behind a volume jump).
        self.drive.set_output_gain(0.95 / 10f32.powf(drive_db / 20.0 * 0.70));
        let comp_params = CompressorParams {
            threshold_db: -28.0,
            ratio: 1.0 + 4.0 * c.comp,
            attack_ms: 8.0,
            release_ms: 140.0,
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
        self.apply_ctl();
    }
}

impl AqSynth for LoFiKeysDsp {
    type Voice = KeysVoice;
    type Picture = ();

    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1000.0 { rate } else { 48_000.0 };
        let starts: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        let patch = KeysPatch::from_steps(&starts);
        let cur = PostCtl::target(&patch);
        let mut dsp = LoFiKeysDsp {
            finish: aq_suite::finish::Finish::new(rate, TRIM_DB),
            rate,
            player: Player::new(rate, 32),
            target: patch,
            patch,
            primed: false,
            cur,
            body: BodyResonator::new(rate, &[(180.0, 4.0, 0.80), (420.0, 5.0, 0.55), (950.0, 6.5, 0.30), (2100.0, 7.5, 0.12)]),
            symp: SympBank::new(rate),
            tilt_l: TiltEq::new(rate, 800.0, 0.0),
            tilt_r: TiltEq::new(rate, 800.0, 0.0),
            shelf_l: TptBiquad::low_shelf(rate, 180.0, 0.0),
            shelf_r: TptBiquad::low_shelf(rate, 180.0, 0.0),
            chorus: Chorus::new(rate),
            delay_l: DelayLine::from_ms(rate, 600.0),
            delay_r: DelayLine::from_ms(rate, 600.0),
            delay_l_samples: 0.32 * rate,
            delay_r_samples: 0.46 * rate,
            plate: Plate::new(rate),
            room: Room::new(rate),
            hall: Fdn8::new(rate, 2.8, 58.0, 4200.0, 0.35),
            drive: Waveshaper::tanh(),
            comp: Compressor::new(
                rate,
                CompressorParams {
                    threshold_db: -28.0,
                    ratio: 1.0,
                    attack_ms: 8.0,
                    release_ms: 140.0,
                    knee_db: 8.0,
                    makeup_db: 0.0,
                    lookahead_ms: 0.0,
                    detector: DetectorKind::Rms,
                    rms_ms: 10.0,
                    stereo_link: true,
                    sidechain_hpf_hz: 0.0,
                },
            ),
            crush_phase: 0.0,
            crush_hold_l: 0.0,
            crush_hold_r: 0.0,
            hiss_noise_l: Noise::white(0x1a2b_3c4d_5e6f_7081),
            hiss_noise_r: Noise::white(0x9182_7364_5546_3728),
            hiss_lp_l: 0.0,
            hiss_lp_r: 0.0,
            hiss_hp_l: 0.0,
            hiss_hp_r: 0.0,
            hiss_lp_coef: 1.0 - (-TAU * HISS_LP_HZ / rate).exp(),
            hiss_hp_coef: 1.0 - (-TAU * HISS_HP_HZ / rate).exp(),
            crackle_rng: Rng::new(0xc0ff_ee12_3456_789a),
            click_phase_l: 0.0,
            click_phase_r: 0.0,
            click_inc_l: TAU * 1200.0 / rate,
            click_inc_r: TAU * 1200.0 / rate,
            click_amp_l: 0.0,
            click_amp_r: 0.0,
            click_env_l: 0.0,
            click_env_r: 0.0,
            click_env_decay: (-1.0 / (CLICK_DECAY_S * rate)).exp(),
            noise_gate: 0.0,
            gate_attack: 1.0 - (-1.0 / (0.004 * rate)).exp(),
            gate_release: (-1.0 / (0.22 * rate)).exp(),
            activity_pre: 0.0,
            act_decay: 1.0 - 1.0 / (rate * 0.35),
            grid: 0,
            alpha: 1.0 - (-(GRID as f32) / (0.020 * rate)).exp(),
            alpha_slow: 1.0 - (-(GRID as f32) / (0.045 * rate)).exp(),
            activity: 0.0,
            act_out_decay: 1.0 - 1.0 / (rate * 0.6),
        };
        dsp.plate.set(2.0, 5200.0, 12.0, 36.0);
        dsp.room.set(1.2, 28.0, 5200.0, 0.45);
        dsp.room.set_predelay_ms(8.0);
        dsp.apply_ctl();
        dsp
    }

    fn reset(&mut self) {
        self.finish.reset();
        self.player.reset();
        self.body.reset();
        self.symp.reset();
        self.tilt_l.reset();
        self.tilt_r.reset();
        self.shelf_l.reset();
        self.shelf_r.reset();
        self.chorus.reset();
        self.delay_l.reset();
        self.delay_r.reset();
        self.plate.reset();
        self.room.reset();
        self.hall.reset();
        self.drive.reset();
        self.comp.reset();
        self.crush_phase = 0.0;
        self.crush_hold_l = 0.0;
        self.crush_hold_r = 0.0;
        self.hiss_noise_l.reset(0x1a2b_3c4d_5e6f_7081);
        self.hiss_noise_r.reset(0x9182_7364_5546_3728);
        self.hiss_lp_l = 0.0;
        self.hiss_lp_r = 0.0;
        self.hiss_hp_l = 0.0;
        self.hiss_hp_r = 0.0;
        self.crackle_rng.reseed(0xc0ff_ee12_3456_789a);
        self.click_phase_l = 0.0;
        self.click_phase_r = 0.0;
        self.click_inc_l = TAU * 1200.0 / self.rate;
        self.click_inc_r = TAU * 1200.0 / self.rate;
        self.click_amp_l = 0.0;
        self.click_amp_r = 0.0;
        self.click_env_l = 0.0;
        self.click_env_r = 0.0;
        self.noise_gate = 0.0;
        self.activity_pre = 0.0;
        self.activity = 0.0;
        self.grid = 0;
        self.primed = false;
        self.patch = self.target;
        self.cur = PostCtl::target(&self.target);
        self.apply_ctl();
    }

    fn set(&mut self, steps: &[i32], _song: &Song) {
        let target = KeysPatch::from_steps(steps);
        if !self.primed {
            self.patch = target;
            self.target = target;
            self.cur = PostCtl::target(&target);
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

    fn player(&mut self) -> (&mut Player<Self::Voice>, &KeysPatch) {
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

            // 1. Body / cabinet resonances.
            let body = self.cur.body;
            if body > 1.0e-5 {
                let b = self.body.process(0.5 * (l + r));
                l += b * body * 0.6;
                r += b * body * 0.6;
            } else {
                let _ = self.body.process(0.0);
            }

            // 2. Sympathetic / pedal string bank.
            let (sl, sr) = self.symp.process(0.5 * (l + r) * self.cur.symp);
            l += sl;
            r += sr;

            // 3. Tone tilt and warm low shelf.
            l = self.tilt_l.process(l);
            r = self.tilt_r.process(r);
            l = self.shelf_l.process(l);
            r = self.shelf_r.process(r);

            // 4. Stereo width (mid/side); width 0 is exact mono.
            let w = self.cur.width;
            let mid = 0.5 * (l + r);
            let side = 0.5 * (l - r) * w;
            l = mid + side;
            r = mid - side;

            // 5. Real bit-depth and sample-rate reduction (zero-order hold + mid-tread quantiser).
            let cr = self.cur.crush;
            if cr > 0.004 {
                self.crush_phase += 1.0 - 0.84 * cr;
                if self.crush_phase >= 1.0 {
                    self.crush_phase -= 1.0;
                    self.crush_hold_l = l;
                    self.crush_hold_r = r;
                }
                let bits = 14.5 - 9.0 * cr;
                let q = 2f32.powf(1.0 - bits);
                l = (self.crush_hold_l / q).round() * q;
                r = (self.crush_hold_r / q).round() * q;
            } else {
                self.crush_phase = 0.0;
                self.crush_hold_l = l;
                self.crush_hold_r = r;
            }

            // 6. Stereo chorus.
            let (cl, cr2) = self.chorus.process_stereo(l, r);
            l = cl;
            r = cr2;

            // 7. Cross-feedback stereo delay (left 320 ms, right 460 ms).
            let tl = self.delay_l.read_linear(self.delay_l_samples);
            let tr = self.delay_r.read_linear(self.delay_r_samples);
            let fb = self.cur.delay_fb;
            self.delay_l.write(l + fb * tr);
            self.delay_r.write(r + fb * tl);
            let dm = self.cur.delay_mix;
            l += tl * dm;
            r += tr * dm;

            // 8. Reverbs always run; Room / Plate / Hall weights crossfade on the control grid.
            let (rml, rmr) = self.room.process_stereo(l, r);
            let (pll, plr) = self.plate.process_stereo(l, r);
            let (hl, hr) = self.hall.process_stereo(l, r);
            let wet_l = rml * self.cur.rt_room + pll * self.cur.rt_plate + hl * self.cur.rt_hall;
            let wet_r = rmr * self.cur.rt_room + plr * self.cur.rt_plate + hr * self.cur.rt_hall;
            let wet_gain = self.cur.space * self.cur.reverb * 1.35;
            l += wet_l * wet_gain;
            r += wet_r * wet_gain;

            // 9. Warmth: asymmetric tanh tape-style saturation with output trim.
            l = self.drive.process(l);
            r = self.drive.process(r);

            // 10. RMS compressor.
            let (cl, crc) = self.comp.process_stereo(l, r);
            l = cl;
            r = crc;

            // 11. Activity envelope and vinyl noise gate (silent once the instrument and its tail have rung out).
            let a_pre = l.abs().max(r.abs());
            self.activity_pre = if a_pre > self.activity_pre { a_pre } else { self.activity_pre * self.act_decay };
            if self.activity_pre < 1.0e-7 {
                self.activity_pre = 0.0;
            }
            let playing = self.player.playing() || self.activity_pre > 3.0e-4;
            if playing {
                self.noise_gate += self.gate_attack * (1.0 - self.noise_gate);
            } else {
                self.noise_gate *= self.gate_release;
            }

            // 12. Vinyl: band-limited hiss plus Poisson-triggered, band-limited crackle ticks. Each tick is a short
            // damped sine burst (0.7-1.8 kHz, <= 1.6 ms) instead of a one-sample step, so surface noise never turns
            // into a digital click at live preset switches and stays naturally bounded in adjacent-sample slope.
            let v = self.cur.vinyl;
            let mut tick_l = 0.0f32;
            let mut tick_r = 0.0f32;
            for ch in 0..2 {
                let env = if ch == 0 { self.click_env_l } else { self.click_env_r };
                if env > 1.0e-4 {
                    let phase = if ch == 0 { self.click_phase_l } else { self.click_phase_r };
                    let inc = if ch == 0 { self.click_inc_l } else { self.click_inc_r };
                    let amp = if ch == 0 { self.click_amp_l } else { self.click_amp_r };
                    let t = env * amp * phase.sin();
                    let mut p = phase + inc;
                    if p > TAU {
                        p -= TAU;
                    }
                    let e = env * self.click_env_decay;
                    if ch == 0 {
                        self.click_phase_l = p;
                        self.click_env_l = e;
                        tick_l = t;
                    } else {
                        self.click_phase_r = p;
                        self.click_env_r = e;
                        tick_r = t;
                    }
                } else if ch == 0 {
                    self.click_env_l = 0.0;
                } else {
                    self.click_env_r = 0.0;
                }
            }
            if v > 1.0e-4 {
                let p_tick = (30.0 * v + 170.0 * v * v) / self.rate;
                if self.crackle_rng.next_unit() < p_tick {
                    let amp = 0.03 + 0.09 * self.crackle_rng.next_unit().powi(2);
                    let sign = if self.crackle_rng.next_unit() < 0.5 { -1.0 } else { 1.0 };
                    let hz = 700.0 + 1100.0 * self.crackle_rng.next_unit();
                    if self.crackle_rng.next_unit() < 0.5 {
                        self.click_amp_l = sign * amp;
                        self.click_phase_l = 0.0;
                        self.click_inc_l = TAU * hz / self.rate;
                        self.click_env_l = 1.0;
                        tick_l = 0.0;
                    } else {
                        self.click_amp_r = sign * amp;
                        self.click_phase_r = 0.0;
                        self.click_inc_r = TAU * hz / self.rate;
                        self.click_env_r = 1.0;
                        tick_r = 0.0;
                    }
                }
            }
            if v > 1.0e-4 && self.noise_gate > 1.0e-4 {
                let g = v * self.noise_gate;
                let nl = self.hiss_noise_l.sample();
                let nr = self.hiss_noise_r.sample();
                self.hiss_lp_l += self.hiss_lp_coef * (nl - self.hiss_lp_l);
                self.hiss_lp_r += self.hiss_lp_coef * (nr - self.hiss_lp_r);
                self.hiss_hp_l += self.hiss_hp_coef * (self.hiss_lp_l - self.hiss_hp_l);
                self.hiss_hp_r += self.hiss_hp_coef * (self.hiss_lp_r - self.hiss_hp_r);
                l += (self.hiss_lp_l - self.hiss_hp_l) * 0.045 * g;
                r += (self.hiss_lp_r - self.hiss_hp_r) * 0.045 * g;
                l += tick_l * g;
                r += tick_r * g;
            }

            // 13. Output gain, safety ceiling and denormal flush.
            let out_g = self.cur.output;
            (l, r) = self.finish.process(l * out_g, r * out_g);
            l = flush(l);
            r = flush(r);
            left[i] = l;
            right[i] = r;

            let a = l.abs().max(r.abs());
            self.activity = if a > self.activity { a } else { self.activity * self.act_out_decay };
            if self.activity < 1.0e-7 {
                self.activity = 0.0;
            }
        }
    }

    fn ringing(&self) -> bool {
        self.player.playing() || self.activity > 1.0e-4 || self.activity_pre > 2.0e-4 || self.noise_gate > 1.0e-3
    }

    fn latency(&self) -> u32 {
        0
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Plugin metadata (ids from tools/aq/ids.tsv, catalog #11).

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-lo-fi-keys";
    const VST3_ID: [u8; 16] = [
        0xf6, 0x57, 0x43, 0xbe, 0xc5, 0x71, 0x6d, 0x6b, 0xb0, 0xd9, 0x39, 0xc9, 0xe4, 0x0f, 0x4a, 0xf0,
    ];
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
    type Dsp = LoFiKeysDsp;
}

// ---------------------------------------------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;
    use aq_dsp::testutil::{dominant_frequency_in_band, spectral_centroid, thd_db};
    use aq_suite::audit::{high_band_db, level_at, max_step, null_db, peak_db, rms, Stereo};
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

    const RATE: f32 = 48_000.0;

    fn steps_with(changes: &[(&str, &str)]) -> Vec<i32> {
        let mut steps: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        for (id, text) in changes {
            let k = PARAMS.iter().position(|p| p.id == *id).unwrap_or_else(|| panic!("missing param {id}"));
            steps[k] = PARAMS[k].parse(text).unwrap_or_else(|| panic!("{id} cannot be {text}"));
        }
        steps
    }

    fn base() -> Vec<i32> {
        PARAMS.iter().map(|p| p.start).collect()
    }

    /// Neutral "dry" state used by the measurement tests: no wobble/vinyl/crush/space/warmth/chorus/delay/reverb/comp
    /// and no vibrato or pedal send, so each measured effect is isolated.
    fn dry_steps(changes: &[(&str, &str)]) -> Vec<i32> {
        let mut v = steps_with(&[
            ("wobble", "0"),
            ("vinyl", "0"),
            ("space", "0"),
            ("warmth", "0"),
            ("chorus", "0"),
            ("delay", "0"),
            ("reverb", "0"),
            ("comp", "0"),
            ("vibrato", "0"),
            ("mod_wheel", "0"),
            ("pedal", "0"),
        ]);
        for (id, text) in changes {
            let k = PARAMS.iter().position(|p| p.id == *id).unwrap_or_else(|| panic!("missing param {id}"));
            v[k] = PARAMS[k].parse(text).unwrap_or_else(|| panic!("{id} cannot be {text}"));
        }
        v
    }

    fn render(steps: &[i32], key: u8, velocity: f32, hold: f32, total: f32) -> Stereo {
        let ev = chord(&[key], velocity, 0, (RATE * hold) as usize);
        render_instrument::<LoFiKeysDsp>(RATE, &PARAMS, steps, (RATE * total) as usize, 128, &ev)
    }

    /// Frame-by-frame dominant fundamental in a band, for models whose harmonics make zero crossings less reliable.
    fn pitch_series(samples: &[f32], win_s: f32, hop_s: f32, lo: f32, hi: f32) -> Vec<f32> {
        let w = (RATE * win_s) as usize;
        let hop = (RATE * hop_s) as usize;
        let mut out = Vec::new();
        let mut at = 0usize;
        while at + w <= samples.len() {
            let f = dominant_frequency_in_band(&samples[at..at + w], RATE, lo, hi);
            if f > 0.0 {
                out.push(f);
            }
            at += hop;
        }
        out
    }

    fn min_max(v: &[f32]) -> (f32, f32) {
        v.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &x| (lo.min(x), hi.max(x)))
    }

    fn cents_between(lo: f32, hi: f32) -> f32 {
        1200.0 * (hi / lo.max(1e-9)).log2()
    }

    /// Energy in [lo, hi) Hz from the shared Hann-windowed FFT magnitude helper.
    fn band_energy(v: &[f32], lo: f32, hi: f32) -> f64 {
        let bins = aq_suite::audit::spectrum(v);
        if bins.is_empty() {
            return 0.0;
        }
        let each = RATE as f64 / (2.0 * bins.len() as f64);
        bins.iter()
            .enumerate()
            .filter(|(k, _)| {
                let f = *k as f64 * each;
                f >= lo as f64 && f < hi as f64
            })
            .map(|(_, m)| m * m)
            .sum()
    }

    /// The shared Gate 1 probe (seven notes, CC1, CC64) used for the preset table measurements.
    fn probe(steps: &[i32]) -> Stereo {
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
        render_instrument::<LoFiKeysDsp>(RATE, &PARAMS, steps, 15_360, 128, &ev)
    }

    #[test]
    fn spec_declaration_is_valid_and_metadata_matches_the_catalog() {
        AQ.validate().expect("AQ Lo-Fi Keys spec is valid");
        assert_eq!(AQ.name, "AQ Lo-Fi Keys");
        assert_eq!(AQ.short, "Lo-Fi Keys");
        assert_eq!(AQ.category, "Keys");
        assert_eq!(AQ.family, aq_ui::Family::Keys);
        assert_eq!(AQ.size, aq_ui::SizeClass::Instrument);
        assert!(AQ.keyboard);
        assert_eq!(AQ.power_param, Some("bypass"));
        assert!(AQ.macros.len() >= 4 && AQ.macros.len() <= 8, "macros: {:?}", AQ.macros);
        assert_eq!(AQ.tabs.iter().map(|t| t.name).collect::<Vec<_>>(), ["Sound", "Play", "Tape", "FX"]);
        assert!(AQ.params.len() >= 28 && AQ.params.len() <= 36, "{} params", AQ.params.len());
        assert_eq!(Plugin::CLAP_ID, "com.aquila.studio.aq-lo-fi-keys");
        assert_eq!(PRESETS.len(), 32, "catalog allows 25..=40 presets");
        let _ = AqBinding::new(&AQ, aq_ui::AqPresetBank::from_entries(&AQ, PRESETS));
        // UI-visible strings (names, about, presets) must not use third-party instrument brands.
        let mut visible: Vec<String> = vec![AQ.name.to_owned(), AQ.short.to_owned(), AQ.def.about.to_owned()];
        for p in AQ.params {
            visible.push(p.name.to_owned());
        }
        for (name, changes) in PRESETS {
            visible.push((*name).to_owned());
            for (_, v) in *changes {
                visible.push((*v).to_owned());
            }
        }
        for text in &visible {
            let low = text.to_lowercase();
            for banned in ["rhodes", "mellotron", "wurlitzer", "fender", "yamaha", "moog", "roland", "korg", "nord"] {
                assert!(!low.contains(banned), "UI/preset text {text:?} contains a third-party brand ({banned})");
            }
        }
    }

    #[test]
    fn gate1_lofi_keys_passes_the_shared_instrument_audit() {
        let report = audit_instrument::<LoFiKeysDsp>("AQ Lo-Fi Keys", &PARAMS, PRESETS, &PROFILE);
        eprintln!(
            "Gate 1: presets={} note_rms={:.4} bend={:.3} sustain_gain={:.2} latency={}",
            report.preset_count, report.note_rms, report.bend, report.sustain_gain, report.latency_48k
        );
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
        let raw = probe(&base());
        let renders: Vec<Stereo> = presets.iter().map(|p| probe(&p.steps)).collect();
        let default_rms = raw.rms();
        eprintln!(
            "presets: default rms {default_rms:.4}; lowest ratio {:.3}",
            renders.iter().map(|o| o.rms() / default_rms).fold(f64::MAX, f64::min)
        );
        let mut worst_default = 0.0f64;
        for (k, p) in presets.iter().enumerate() {
            let out_rms = renders[k].rms();
            assert!(out_rms > 0.005, "preset {:?} is inaudible (rms {out_rms:.4})", p.name);
            assert!(out_rms > default_rms * 0.15, "preset {:?} is too quiet vs default ({out_rms:.4} vs {default_rms:.4})", p.name);
            assert!(renders[k].peak() < 4.0, "preset {:?} peaks at {:.2}", p.name, renders[k].peak());
            assert_ne!(p.steps, base(), "preset {:?} equals the default parameters", p.name);
            let d = null_db(&renders[k].l, &raw.l).max(null_db(&renders[k].r, &raw.r));
            worst_default = worst_default.min(d);
            assert!(d > -26.0, "preset {:?} is indistinguishable from the default sound ({d:.1} dB)", p.name);
        }
        let mut worst_pair = 0.0f64;
        let mut worst_names = (String::new(), String::new());
        for a in 0..presets.len() {
            for b in (a + 1)..presets.len() {
                let d = null_db(&renders[a].l, &renders[b].l).max(null_db(&renders[a].r, &renders[b].r));
                assert!(d > -27.0, "presets {:?} and {:?} are too similar ({d:.1} dB)", presets[a].name, presets[b].name);
                if d < worst_pair {
                    worst_pair = d;
                    worst_names = (presets[a].name.clone(), presets[b].name.clone());
                }
            }
        }
        eprintln!("presets: worst vs default {worst_default:.1} dB, worst pair {worst_pair:.1} dB ({:?} / {:?})", worst_names.0, worst_names.1);
        for (a, b) in [("Dusty Tines", "Clean Tine"), ("Toy Attic", "Toy Tape"), ("Music Box", "Crystal Music Box"), ("Tape Keys", "Worn Cassette")] {
            let ia = presets.iter().position(|p| p.name == a).unwrap();
            let ib = presets.iter().position(|p| p.name == b).unwrap();
            let d = null_db(&renders[ia].l, &renders[ib].l).max(null_db(&renders[ia].r, &renders[ib].r));
            eprintln!("  pair {a} / {b}: {d:.1} dB");
        }
    }

    #[test]
    fn four_models_differ_in_spectrum_inharmonicity_and_decay() {
        // Same note, velocity and clean chain for all four timbres.
        let mut cent = [0.0f32; 4];
        let mut upper_ratio = [0.0f32; 4];
        let mut decay_ratio = [0.0f32; 4];
        let mut fund_ratio = [0.0f32; 4];
        let mut outs: Vec<Stereo> = Vec::new();
        for (model, name) in MODEL_NAMES.iter().enumerate() {
            let steps = dry_steps(&[("model", name), ("hammer", "40"), ("bright", "55"), ("body", "40")]);
            let out = render(&steps, 69, 0.85, 3.6, 3.75);
            let early = &out.l[(RATE * 0.010) as usize..(RATE * 0.14) as usize];
            let cent_win = &out.l[(RATE * 0.005) as usize..(RATE * 0.10) as usize];
            let late = &out.l[(RATE * 1.80) as usize..(RATE * 2.40) as usize];
            cent[model] = spectral_centroid(cent_win, RATE);
            // Strongest partial above 1.5 f0 (A4 = 440 Hz) reveals harmonic vs cantilever vs free-bar content.
            let f_up = dominant_frequency_in_band(early, RATE, 660.0, 0.42 * RATE);
            upper_ratio[model] = f_up / 440.0;
            let f0 = dominant_frequency_in_band(early, RATE, 300.0, 1200.0);
            fund_ratio[model] = f0 / 440.0;
            decay_ratio[model] = (rms(late) / rms(&out.l[(RATE * 0.10) as usize..(RATE * 0.60) as usize]).max(1e-12)) as f32;
            eprintln!(
                "{name}: centroid {:.0} Hz, strongest upper partial {:.2}x f0, fundamental {:.2} Hz, late/early decay {:.4}",
                cent[model], upper_ratio[model], f0, decay_ratio[model]
            );
            outs.push(out);
        }
        // Every model has a real, measurable fundamental at A4 (needed for tuning and the pitch-bend gate).
        for (m, name) in MODEL_NAMES.iter().enumerate() {
            assert!((fund_ratio[m] - 1.0).abs() < 0.01, "{name}: fundamental is not at 440 Hz ({:.1} Hz)", fund_ratio[m] * 440.0);
        }
        // Inharmonic content: toy piano = free-free bar 2.756x, music box = cantilever 6.267x, electric piano and tape
        // keys carry their strongest upper partial at the harmonic 2x.
        assert!((upper_ratio[0] - 2.0).abs() < 0.04, "electric piano upper partial {:.2}x f0 should be harmonic 2x", upper_ratio[0]);
        assert!((upper_ratio[3] - 2.0).abs() < 0.04, "tape keys upper partial {:.2}x f0 should be harmonic 2x", upper_ratio[3]);
        assert!((upper_ratio[1] - 2.756).abs() < 0.08, "toy piano upper partial {:.2}x f0 should be near the free-bar ratio 2.756", upper_ratio[1]);
        assert!((upper_ratio[2] - 6.267).abs() < 0.16, "music box upper partial {:.2}x f0 should be near the cantilever ratio 6.267", upper_ratio[2]);
        // Measured brightness order: mellow tape keys < sparse metallic comb < harmonic electric piano < bright toy
        // bars (strong 2.756x/5.404x partials and hammer tick). Each adjacent pair is separated by a clear margin.
        assert!(cent[3] < cent[2] * 0.99, "tape keys ({:.0} Hz) should be darker than music box ({:.0} Hz)", cent[3], cent[2]);
        assert!(cent[2] < cent[0] * 0.95, "music box ({:.0} Hz) should be darker than electric piano ({:.0} Hz)", cent[2], cent[0]);
        assert!(cent[0] < cent[1] * 0.88, "electric piano ({:.0} Hz) should be darker than toy piano ({:.0} Hz)", cent[0], cent[1]);
        // Decay while held: toy shortest, then tape keys, then electric piano, music box longest.
        assert!(decay_ratio[1] < decay_ratio[3] * 0.35, "toy piano must decay faster than tape keys ({:.4} vs {:.4})", decay_ratio[1], decay_ratio[3]);
        assert!(decay_ratio[3] < decay_ratio[0] * 0.60, "tape keys must decay faster than electric piano ({:.4} vs {:.4})", decay_ratio[3], decay_ratio[0]);
        assert!(decay_ratio[0] < decay_ratio[2] * 0.70, "electric piano must decay before the music box ({:.4} vs {:.4})", decay_ratio[0], decay_ratio[2]);
        assert!(decay_ratio[2] > 0.008, "music box should still ring clearly at 2 s ({:.4})", decay_ratio[2]);
        // All four sound clearly different from one another.
        for a in 0..4 {
            for b in (a + 1)..4 {
                let d = null_db(&outs[a].l, &outs[b].l).max(null_db(&outs[a].r, &outs[b].r));
                assert!(d > -12.0, "{} and {} sound too similar ({d:.1} dB)", MODEL_NAMES[a], MODEL_NAMES[b]);
            }
        }
    }

    #[test]
    fn wobble_modulates_pitch_measurably_in_hz_and_cents() {
        // Hold A4; wobble 0 vs 100 with no vibrato or mod wheel.
        let calm = render(&dry_steps(&[]), 69, 0.8, 4.2, 4.3);
        let wob = render(&dry_steps(&[("wobble", "100"), ("wow_rate", "0.55 Hz")]), 69, 0.8, 4.2, 4.3);
        let calm_track = pitch_series(&calm.l[(RATE * 0.4) as usize..], 0.30, 0.06, 350.0, 520.0);
        let wob_track = pitch_series(&wob.l[(RATE * 0.4) as usize..], 0.30, 0.06, 350.0, 520.0);
        let (c_lo, c_hi) = min_max(&calm_track);
        let (w_lo, w_hi) = min_max(&wob_track);
        let spread_calm = c_hi - c_lo;
        let spread_wob = w_hi - w_lo;
        let cents = cents_between(w_lo, w_hi);
        eprintln!(
            "wobble: calm {:.2}..{:.2} Hz (spread {:.2} Hz), wobble 100 {:.2}..{:.2} Hz (spread {:.2} Hz = {:.1} cents), {} cycles",
            c_lo, c_hi, spread_calm, w_lo, w_hi, spread_wob, cents, wob_track.len()
        );
        assert!(spread_calm < 1.0, "with wobble 0 the pitch should be steady (spread {spread_calm:.2} Hz)");
        assert!(spread_wob > 4.0, "wobble 100 must move the pitch by several Hz over time (spread {spread_wob:.2} Hz)");
        assert!(cents > 10.0, "wobble must reach a clear pitch deviation in cents ({cents:.1})");
        // The mean stays at A4: the modulation is symmetric pitch wobble, not a tuning error.
        let mean = wob_track.iter().sum::<f32>() / wob_track.len() as f32;
        assert!((mean - 440.0).abs() < 3.0, "mean pitch with wobble should stay near A4 ({mean:.2} Hz)");
        // Raising Wow Rate changes the modulation frequency: a fast wobble must differ from the slow one.
        let fast = render(&dry_steps(&[("wobble", "100"), ("wow_rate", "2.40 Hz")]), 69, 0.8, 2.2, 2.3);
        let fast_track = pitch_series(&fast.l[(RATE * 0.3) as usize..], 0.25, 0.05, 350.0, 520.0);
        let (f_lo, f_hi) = min_max(&fast_track);
        let fast_spread = f_hi - f_lo;
        assert!(fast_spread > 2.0, "fast wobble must still modulate pitch ({fast_spread:.2} Hz)");
        assert!(null_db(&fast.l, &wob.l) > -20.0, "changing Wow Rate must change the modulation");
        // Tape Keys carries its own transport instability even with Wobble at 0: measured in the live region of the
        // note, the fundamental still wanders by several cents as the tape transport drifts and flutters.
        let tape = render(&dry_steps(&[("model", "Tape Keys"), ("wobble", "0")]), 69, 0.8, 3.6, 3.7);
        let live = &tape.l[(RATE * 0.3) as usize..(RATE * 2.6) as usize];
        let series = pitch_series(live, 0.40, 0.10, 400.0, 480.0);
        let (s_lo, s_hi) = min_max(&series);
        eprintln!(
            "tape keys intrinsic instability: {:.2}..{:.2} Hz ({:.1} cents, {:.2} Hz spread over {} windows)",
            s_lo, s_hi, cents_between(s_lo, s_hi), s_hi - s_lo, series.len()
        );
        assert!(s_hi - s_lo > 1.0, "tape keys must wobble intrinsically (spread {:.2} Hz)", s_hi - s_lo);
        assert!(cents_between(s_lo, s_hi) > 4.0, "intrinsic tape instability should exceed a few cents ({:.1})", cents_between(s_lo, s_hi));
        assert!(s_lo > 435.0 && s_hi < 446.0, "tape keys stay centered near A4 ({s_lo:.1}..{s_hi:.1} Hz)");
    }

    #[test]
    fn crush_quantises_bits_and_reduces_sample_rate_for_real() {
        // Long decay keeps A4 well above the 5.5-bit LSB through the measurement window.
        let clean = render(&dry_steps(&[("decay", "100")]), 69, 0.85, 1.2, 1.3);
        let mid = render(&dry_steps(&[("decay", "100"), ("crush", "60")]), 69, 0.85, 1.2, 1.3);
        let hard = render(&dry_steps(&[("decay", "100"), ("crush", "100")]), 69, 0.85, 1.2, 1.3);
        // Settled window: the Crush glide (45 ms) has converged and the fundamental is a few LSBs tall.
        let a = (RATE * 0.30) as usize;
        let b = (RATE * 0.80) as usize;
        // The held values themselves, before the last stage took the level and the centre.
        let [clean, mid, hard] = [clean, mid, hard].map(|s| aq_suite::finish::undone(&s.l, RATE, TRIM_DB));
        let cwin = &clean[a..b];
        let hwin = &hard[a..b];
        // 1. The crushed output sits on a real quantisation grid: bits = 14.5 - 9 * 1.0 = 5.5, q = 2^(1 - 5.5).
        let q = 2f32.powf(1.0 - 5.5);
        let resid = |v: &[f32]| -> (f32, f64) {
            let max = v.iter().fold(0.0f32, |m, &x| m.max((x - (x / q).round() * q).abs()));
            let r: Vec<f32> = v.iter().map(|&x| x - (x / q).round() * q).collect();
            (max, rms(&r) / rms(v).max(1e-12))
        };
        let (max_resid_clean, rel_clean) = resid(cwin);
        let (max_resid_hard, rel_hard) = resid(hwin);
        eprintln!("crush: q={q:.5}; residual to q-grid clean {max_resid_clean:.5} ({rel_clean:.2} of signal), crushed {max_resid_hard:.6} ({rel_hard:.4})");
        assert!(rel_clean > 0.25 && max_resid_clean > 1e-3, "clean signal should not lie on the 5.5-bit grid");
        assert!(max_resid_hard < q * 0.01 && rel_hard < 0.005, "crushed signal must be quantised to the 5.5-bit grid (residual {max_resid_hard:.6}, q {q:.5})");
        // 2. Zero-order hold at target rate = fs * (1 - 0.84) = 7680 Hz, i.e. one held value per ~6.25 output samples.
        // Count maximal runs of bit-identical samples: clean audio changes almost every sample, crushed audio is held.
        let run_stats = |v: &[f32]| -> (f32, usize, usize) {
            let (mut runs, mut cur, mut longest) = (1usize, 1usize, 1usize);
            let mut lengths: Vec<usize> = Vec::new();
            for w in v.windows(2) {
                if w[1].to_bits() == w[0].to_bits() {
                    cur += 1;
                    longest = longest.max(cur);
                } else {
                    lengths.push(cur);
                    runs += 1;
                    cur = 1;
                }
            }
            lengths.push(cur);
            // Interior runs only: the first and last may be cut by the window boundaries.
            let min_interior = if lengths.len() > 2 { *lengths[1..lengths.len() - 1].iter().min().unwrap() } else { 1 };
            (v.len() as f32 / runs as f32, longest, min_interior)
        };
        let (mean_run_clean, longest_clean, min_run_clean) = run_stats(cwin);
        let (mean_run_hard, longest_hard, min_run_hard) = run_stats(hwin);
        let hold_fraction = 1.0 - 1.0 / mean_run_hard;
        // The shortest interior plateau is one hold period: SampleRateReducer updates every 6 or 7 samples at
        // target / fs = 0.16 (7680 Hz at 48 kHz).
        let rate_est = RATE / min_run_hard as f32;
        eprintln!(
            "crush: identical-sample runs clean mean {mean_run_clean:.2} (longest {longest_clean}, min interior {min_run_clean}); crushed mean {mean_run_hard:.2} (longest {longest_hard}, min interior {min_run_hard}, hold fraction {hold_fraction:.2}, shortest hold period -> ~{rate_est:.0} Hz clock)"
        );
        assert!(mean_run_clean < 1.05 && longest_clean <= 3 && min_run_clean == 1, "clean signal changes almost every sample (mean run {mean_run_clean:.2})");
        assert!(mean_run_hard > 5.5 && longest_hard >= 7, "crush must hold samples at ~7.7 kHz (mean run {mean_run_hard:.2}, longest {longest_hard})");
        assert!(min_run_hard >= 5, "every interior crushed plateau must last at least ~6 samples (min {min_run_hard})");
        assert!(hold_fraction > 0.80, "crush must repeat held samples (hold fraction {hold_fraction:.2})");
        assert!(rate_est > 6000.0 && rate_est < 9000.0, "shortest hold period at crush 100 should match the ~7680 Hz update clock, measured {rate_est:.0} Hz");
        // 3. Quantisation noise / distortion grows with the control: null against clean and THD both rise.
        let null_mid = null_db(&mid[a..b], cwin);
        let null_hard = null_db(hwin, cwin);
        let thd_clean = thd_db(cwin, 440.0, RATE, 16);
        let thd_hard = thd_db(hwin, 440.0, RATE, 16);
        eprintln!("crush: null 60% {null_mid:.1} dB, null 100% {null_hard:.1} dB; THD clean {thd_clean:.1} dB, crushed {thd_hard:.1} dB");
        assert!(null_mid > -24.0 && null_hard > -12.0, "crush must audibly change the signal ({null_mid:.1} / {null_hard:.1} dB)");
        assert!(null_hard > null_mid + 3.0, "more crush must change the sound further");
        assert!(thd_hard > thd_clean + 1.5, "bit/sample-rate reduction must add harmonic distortion ({thd_clean:.1} -> {thd_hard:.1} dB)");
    }

    #[test]
    fn vinyl_adds_crackle_and_hiss_when_active() {
        let clean = render(&dry_steps(&[]), 69, 0.8, 2.0, 2.1);
        let dusty = render(&dry_steps(&[("vinyl", "25")]), 69, 0.8, 2.0, 2.1);
        let loud = render(&dry_steps(&[("vinyl", "100")]), 69, 0.8, 2.0, 2.1);
        let a = (RATE * 0.5) as usize;
        let b = (RATE * 1.9) as usize;
        let noise_rms = |x: &Stereo| -> f64 {
            let dl: Vec<f32> = x.l[a..b].iter().zip(&clean.l[a..b]).map(|(p, q)| p - q).collect();
            let dr: Vec<f32> = x.r[a..b].iter().zip(&clean.r[a..b]).map(|(p, q)| p - q).collect();
            rms(&dl).hypot(rms(&dr)) / std::f64::consts::SQRT_2
        };
        let n25 = noise_rms(&dusty);
        let n100 = noise_rms(&loud);
        let hb_clean = high_band_db(&clean.l[a..b], RATE, 2000.0);
        let hb_loud = high_band_db(&loud.l[a..b], RATE, 2000.0);
        eprintln!("vinyl: added noise rms 25% {n25:.5}, 100% {n100:.5}; high-band {hb_clean:.1} -> {hb_loud:.1} dB");
        assert!(n25 > 5.0e-4, "vinyl 25 must add audible surface noise (rms {n25:.5})");
        assert!(n100 > n25 * 2.0 && n100 > 0.008, "vinyl 100 must add clearly more noise ({n100:.5})");
        assert!(hb_loud > hb_clean + 2.0, "vinyl crackle/hiss must raise the high band ({hb_clean:.1} -> {hb_loud:.1} dB)");
        // The added noise is stereo-decorrelated (independent L/R click streams and hiss).
        let dl: Vec<f32> = loud.l[a..b].iter().zip(&clean.l[a..b]).map(|(p, q)| p - q).collect();
        let dr: Vec<f32> = loud.r[a..b].iter().zip(&clean.r[a..b]).map(|(p, q)| p - q).collect();
        assert!(null_db(&dl, &dr) > -14.0, "vinyl noise must be decorrelated between channels");
        // Vinyl must not leave noise running after the tail (gate): render a note then 8 s of silence.
        let tail = render(&dry_steps(&[("vinyl", "100")]), 69, 0.8, 0.2, 8.2);
        let last = &tail.l[(RATE * 7.0) as usize..];
        let pk = last.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        eprintln!("vinyl: tail peak after gate at 7-8 s {pk:.7}");
        assert!(pk < 3.0e-4, "gated vinyl noise must be silent in the tail (peak {pk:.6})");
    }

    #[test]
    fn warmth_decay_attack_tone_and_hammer_are_real() {
        // Warmth: tanh drive + low shelf. The Music Box model with Hammer 0 and Body 0 is almost a pure 440 Hz tone
        // (its next partial is the inharmonic 6.267x), so any odd-harmonic growth at 1320 Hz is the saturator's own
        // distortion. The low shelf is measured separately on C3 (130.8 Hz).
        let mb = &[("model", "Music Box"), ("decay", "100"), ("bright", "40"), ("hammer", "0"), ("body", "0")];
        let mut warm_mb = mb.to_vec();
        warm_mb.push(("warmth", "100"));
        let cold = render(&dry_steps(mb), 69, 0.9, 0.8, 0.9);
        let warm = render(&dry_steps(&warm_mb), 69, 0.9, 0.8, 0.9);
        let wwin = &cold.l[(RATE * 0.08) as usize..(RATE * 0.7) as usize];
        let warmwin = &warm.l[(RATE * 0.08) as usize..(RATE * 0.7) as usize];
        let a1 = level_at(wwin, 440.0, RATE);
        let a3 = level_at(wwin, 1320.0, RATE);
        let b1 = level_at(warmwin, 440.0, RATE);
        let b3 = level_at(warmwin, 1320.0, RATE);
        let third_cold = 20.0 * (a3 / a1.max(1e-12)).max(1e-12).log10();
        let third_warm = 20.0 * (b3 / b1.max(1e-12)).max(1e-12).log10();
        let warm_null = null_db(&warm.l, &cold.l).max(null_db(&warm.r, &cold.r));
        eprintln!("warmth: 3rd harmonic {third_cold:.1} -> {third_warm:.1} dB (rel. fundamental), null vs cold {warm_null:.1} dB");
        assert!(warm_null > -20.0, "warmth must change the sound ({warm_null:.1} dB)");
        assert!(third_warm > third_cold + 1.5, "warmth saturation must add odd harmonics ({third_cold:.1} -> {third_warm:.1} dB)");
        // Low shelf: C3 (130.8 Hz) gains energy in the 80-220 Hz band relative to the note's total energy.
        let low_cold = render(&dry_steps(&[]), 48, 0.85, 0.7, 0.8);
        let low_warm = render(&dry_steps(&[("warmth", "100")]), 48, 0.85, 0.7, 0.8);
        let lwin = (RATE * 0.08) as usize..(RATE * 0.6) as usize;
        let low_cold_band = band_energy(&low_cold.l[lwin.clone()], 80.0, 220.0);
        let low_warm_band = band_energy(&low_warm.l[lwin.clone()], 80.0, 220.0);
        let high_cold_band = band_energy(&low_cold.l[lwin.clone()], 220.0, 4000.0);
        let high_warm_band = band_energy(&low_warm.l[lwin.clone()], 220.0, 4000.0);
        let cold_all = band_energy(&low_cold.l[lwin.clone()], 20.0, 20_000.0);
        let warm_all = band_energy(&low_warm.l[lwin.clone()], 20.0, 20_000.0);
        let cold_share = low_cold_band / cold_all.max(1e-30);
        let warm_share = low_warm_band / warm_all.max(1e-30);
        let low_gain_db = 10.0 * (low_warm_band / low_cold_band.max(1e-30)).log10();
        let high_gain_db = 10.0 * (high_warm_band / high_cold_band.max(1e-30)).log10();
        eprintln!(
            "warmth low shelf: low-band (80-220 Hz) energy {:+.1} dB, high band (220-4000 Hz) {:+.1} dB, low share {:.3} -> {:.3}",
            low_gain_db, high_gain_db, cold_share, warm_share
        );
        assert!(
            low_gain_db > 4.0 && high_gain_db > 2.0 && warm_share > cold_share * 0.95,
            "warmth must add low weight and saturation harmonics while keeping the low-end balance ({low_gain_db:+.1} dB low, {high_gain_db:+.1} dB high, share {cold_share:.3} -> {warm_share:.3})"
        );

        // Decay: longer decay keeps far more energy at 1.5-2.2 s.
        let short = render(&dry_steps(&[("decay", "0")]), 69, 0.85, 2.4, 2.5);
        let long = render(&dry_steps(&[("decay", "100")]), 69, 0.85, 2.4, 2.5);
        let early = (RATE * 0.1) as usize..(RATE * 0.4) as usize;
        let late = (RATE * 1.5) as usize..(RATE * 2.2) as usize;
        let short_ratio = rms(&short.l[late.clone()]) / rms(&short.l[early.clone()]);
        let long_ratio = rms(&long.l[late.clone()]) / rms(&long.l[early]);
        eprintln!("decay: late/early ratio decay 0% {short_ratio:.4}, decay 100% {long_ratio:.4}");
        assert!(long_ratio > short_ratio * 4.0, "Decay must lengthen the note ({short_ratio:.4} vs {long_ratio:.4})");

        // Attack: slow attack softens the first 8 ms.
        let fast = render(&dry_steps(&[("attack", "1 ms"), ("hammer", "0")]), 60, 0.85, 0.5, 0.6);
        let slow = render(&dry_steps(&[("attack", "60 ms"), ("hammer", "0")]), 60, 0.85, 0.5, 0.6);
        let e = 0..(RATE * 0.008) as usize;
        let fast_e = rms(&fast.l[e.clone()]);
        let slow_e = rms(&slow.l[e]);
        let r_fast = rms(&fast.l[(RATE * 0.05) as usize..(RATE * 0.2) as usize]);
        let r_slow = rms(&slow.l[(RATE * 0.05) as usize..(RATE * 0.2) as usize]);
        eprintln!("attack: first 8 ms rms fast {fast_e:.5} slow {slow_e:.5}; later 50-200 ms fast {r_fast:.5} slow {r_slow:.5}");
        assert!(slow_e < fast_e * 0.6, "slow attack must soften the onset ({slow_e:.5} vs {fast_e:.5})");

        // Tone tilt: dark vs bright changes the high band.
        let dark = render(&dry_steps(&[("tone", "-100")]), 69, 0.85, 0.7, 0.8);
        let bright = render(&dry_steps(&[("tone", "100")]), 69, 0.85, 0.7, 0.8);
        let win = (RATE * 0.08) as usize..(RATE * 0.65) as usize;
        // A 600 Hz split puts the 440 Hz fundamental below the cut and the 880 Hz / 1320 Hz partials above it, so
        // both sides of the 800 Hz tilt pivot show their full swing in the ratio.
        let hd = high_band_db(&dark.l[win.clone()], RATE, 600.0);
        let hb = high_band_db(&bright.l[win], RATE, 600.0);
        eprintln!("tone: high band dark {hd:.1} dB, bright {hb:.1} dB");
        assert!(hb > hd + 3.0, "Tone must tilt the spectrum ({hd:.1} -> {hb:.1} dB)");

        // Hammer: noise transient energy in the first 30 ms grows and becomes brighter.
        let no_hammer = render(&dry_steps(&[("hammer", "0"), ("attack", "1 ms")]), 69, 0.9, 0.2, 0.3);
        let full_hammer = render(&dry_steps(&[("hammer", "100"), ("attack", "1 ms")]), 69, 0.9, 0.2, 0.3);
        let first = 0..(RATE * 0.03) as usize;
        let hnull = null_db(&no_hammer.l[first.clone()], &full_hammer.l[first.clone()]);
        let hb0 = high_band_db(&no_hammer.l[first.clone()], RATE, 2000.0);
        let hb1 = high_band_db(&full_hammer.l[first], RATE, 2000.0);
        eprintln!("hammer: first 30 ms null {hnull:.1} dB, high band {hb0:.1} -> {hb1:.1} dB");
        assert!(hnull > -24.0, "Hammer must change the attack transient ({hnull:.1} dB)");
        assert!(hb1 > hb0 + 1.0, "Hammer must add a brighter strike transient ({hb0:.1} -> {hb1:.1} dB)");
    }

    #[test]
    fn velocity_pedal_sustain_cc1_bend_and_stretch_are_real() {
        // Velocity: louder and brighter.
        let soft = render(&dry_steps(&[]), 60, 0.25, 0.5, 0.6);
        let hard = render(&dry_steps(&[]), 60, 0.95, 0.5, 0.6);
        let win = (RATE * 0.05) as usize..(RATE * 0.5) as usize;
        let (sr, hr) = (rms(&soft.l[win.clone()]), rms(&hard.l[win.clone()]));
        let sb = high_band_db(&soft.l[win.clone()], RATE, 1800.0);
        let hb = high_band_db(&hard.l[win], RATE, 1800.0);
        eprintln!("velocity: rms soft {sr:.4} hard {hr:.4}; high band {sb:.1} -> {hb:.1} dB");
        assert!(hr > sr * 2.2, "velocity must drive loudness ({sr:.4} -> {hr:.4})");
        assert!(hb > sb + 2.0, "hard velocity must be brighter ({sb:.1} -> {hb:.1} dB)");
        // Velocity curve: Soft mode is darker than Bright mode at the same delivered velocity.
        let soft_mode = render(&dry_steps(&[("velocity", "Soft")]), 60, 0.9, 0.5, 0.6);
        let bright_mode = render(&dry_steps(&[("velocity", "Bright")]), 60, 0.9, 0.5, 0.6);
        let w2 = (RATE * 0.05) as usize..(RATE * 0.5) as usize;
        let sm = high_band_db(&soft_mode.l[w2.clone()], RATE, 1800.0);
        let bm = high_band_db(&bright_mode.l[w2], RATE, 1800.0);
        eprintln!("velocity curve: Soft high band {sm:.1} dB, Bright {bm:.1} dB");
        assert!(bm > sm + 1.5, "velocity curve must change brightness ({sm:.1} -> {bm:.1} dB)");

        // Real CC64 sustain: the Player holds the note after key-up, then releases at pedal-up.
        let rate_i = RATE as usize;
        let no_pedal = chord(&[60], 0.9, 0, rate_i * 12 / 100);
        let ped = [
            TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.9 } },
            TimedMidi { frame: 100, msg: MidiMsg::Control { cc: 64, value: 1.0 } },
            TimedMidi { frame: rate_i * 12 / 100, msg: MidiMsg::NoteOff { key: 60 } },
            TimedMidi { frame: rate_i * 38 / 100, msg: MidiMsg::Control { cc: 64, value: 0.0 } },
        ];
        let a = render_instrument::<LoFiKeysDsp>(RATE, &PARAMS, &base(), rate_i / 2, 128, &no_pedal);
        let b = render_instrument::<LoFiKeysDsp>(RATE, &PARAMS, &base(), rate_i / 2, 128, &ped);
        let (a0, a1) = (rate_i * 18 / 100, rate_i * 32 / 100);
        let sust = rms(&b.l[a0..a1]) / rms(&a.l[a0..a1]).max(1e-12);
        eprintln!("CC64: held/without-pedal RMS ratio {sust:.2}");
        assert!(sust > 1.5, "CC64 sustain must hold the released note ({sust:.2}x)");

        // Pedal control: sympathetic bank rings after the key is released, even with space at 0.
        let ev_rel = chord(&[60], 0.85, 0, 9600); // key up at 0.2 s
        let no_sym = render_instrument::<LoFiKeysDsp>(RATE, &PARAMS, &dry_steps(&[("pedal", "0"), ("release", "400 ms")]), 72_000, 128, &ev_rel);
        let with_sym = render_instrument::<LoFiKeysDsp>(RATE, &PARAMS, &dry_steps(&[("pedal", "100"), ("release", "400 ms")]), 72_000, 128, &ev_rel);
        let tail = 4800 * 5..4800 * 10; // 0.5..1.0 s after key down (0.3..0.8 s after release)
        let t0 = rms(&no_sym.l[tail.clone()]);
        let t1 = rms(&with_sym.l[tail]);
        eprintln!("pedal: tail 0.5-1.0 s rms pedal 0 {t0:.5}, pedal 100 {t1:.5}");
        assert!(t1 > t0 * 1.5, "Pedal must add a ringing sympathetic tail ({t0:.5} -> {t1:.5})");

        // CC1 mod wheel: audible vibrato/tremolo/brightness, scaled by the Mod Wheel control.
        let ev0 = [
            TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.8 } },
            TimedMidi { frame: rate_i * 2 / 10, msg: MidiMsg::NoteOff { key: 60 } },
        ];
        let ev1 = [
            TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.8 } },
            TimedMidi { frame: 300, msg: MidiMsg::Control { cc: 1, value: 1.0 } },
            TimedMidi { frame: rate_i * 2 / 10, msg: MidiMsg::NoteOff { key: 60 } },
        ];
        let w0 = render_instrument::<LoFiKeysDsp>(RATE, &PARAMS, &base(), rate_i / 4, 128, &ev0);
        let w1 = render_instrument::<LoFiKeysDsp>(RATE, &PARAMS, &base(), rate_i / 4, 128, &ev1);
        let wdiff = null_db(&w0.l, &w1.l).max(null_db(&w0.r, &w1.r));
        let sens0 = render_instrument::<LoFiKeysDsp>(RATE, &PARAMS, &steps_with(&[("mod_wheel", "0")]), rate_i / 4, 128, &ev1);
        let sens100 = render_instrument::<LoFiKeysDsp>(RATE, &PARAMS, &steps_with(&[("mod_wheel", "100")]), rate_i / 4, 128, &ev1);
        let sdiff = null_db(&sens0.l, &sens100.l).max(null_db(&sens0.r, &sens100.r));
        eprintln!("CC1: default wheel null {wdiff:.1} dB; mod_wheel 0 vs 100 null {sdiff:.1} dB");
        assert!(wdiff > -25.0, "CC1 must be audible ({wdiff:.1} dB)");
        assert!(sdiff > -25.0, "Mod Wheel depth must scale the CC1 response ({sdiff:.1} dB)");

        // Pitch bend on every model: the measured fundamental moves in the right direction by > 7%.
        for name in MODEL_NAMES {
            let steps = dry_steps(&[("model", name), ("mod_wheel", "0")]);
            let ev_up = [
                TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 69, velocity: 0.8 } },
                TimedMidi { frame: 400, msg: MidiMsg::PitchBend { value: 0.9 } },
                TimedMidi { frame: rate_i * 25 / 100, msg: MidiMsg::NoteOff { key: 69 } },
            ];
            let ev_dn = [
                TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 69, velocity: 0.8 } },
                TimedMidi { frame: 400, msg: MidiMsg::PitchBend { value: 0.1 } },
                TimedMidi { frame: rate_i * 25 / 100, msg: MidiMsg::NoteOff { key: 69 } },
            ];
            let up = render_instrument::<LoFiKeysDsp>(RATE, &PARAMS, &steps, rate_i * 3 / 10, 128, &ev_up);
            let dn = render_instrument::<LoFiKeysDsp>(RATE, &PARAMS, &steps, rate_i * 3 / 10, 128, &ev_dn);
            let w = rate_i / 10..rate_i * 24 / 100;
            let f_up = dominant_frequency_in_band(&up.l[w.clone()], RATE, 300.0, 1200.0);
            let f_dn = dominant_frequency_in_band(&dn.l[w], RATE, 300.0, 1200.0);
            let ratio = f_up / f_dn.max(1e-3);
            eprintln!("bend {name}: {f_dn:.1} -> {f_up:.1} Hz, ratio {ratio:.3}");
            assert!(ratio > 1.07, "{name}: pitch bend ratio {ratio:.3} is too small ({f_dn:.1} -> {f_up:.1} Hz)");
            assert!((f_up / 440.0 - 1.102).abs() < 0.04, "{name}: +1.8 st should land near 488 Hz, measured {f_up:.1} Hz");
        }

        // Stretch: inharmonic model partials move outward (toy piano 2.756x bar mode).
        let low_s = render(&dry_steps(&[("model", "Toy Piano"), ("stretch", "0"), ("hammer", "0")]), 69, 0.85, 0.9, 1.0);
        let high_s = render(&dry_steps(&[("model", "Toy Piano"), ("stretch", "100"), ("hammer", "0")]), 69, 0.85, 0.9, 1.0);
        let w = (RATE * 0.05) as usize..(RATE * 0.8) as usize;
        let f_lo = dominant_frequency_in_band(&low_s.l[w.clone()], RATE, 700.0, 2400.0);
        let f_hi = dominant_frequency_in_band(&high_s.l[w], RATE, 700.0, 2400.0);
        eprintln!("stretch toy: 2nd bar mode {f_lo:.1} -> {f_hi:.1} Hz");
        assert!(f_hi > f_lo * 1.12, "Stretch must widen the bar inharmonicity ({f_lo:.1} -> {f_hi:.1} Hz)");
    }

    #[test]
    fn every_parameter_changes_the_sound_in_its_own_scenario() {
        let steady = |steps: &[i32], ev: &[TimedMidi], frames: usize| {
            render_instrument::<LoFiKeysDsp>(RATE, &PARAMS, steps, frames, 128, ev)
        };
        let plain = vec![TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.85 } }];
        let mut wheeled = plain.clone();
        wheeled.push(TimedMidi { frame: 300, msg: MidiMsg::Control { cc: 1, value: 1.0 } });
        let releaser = chord(&[60], 0.85, 0, 9600);
        let base_plain = steady(&base(), &plain, 28_800);
        let base_wheel = steady(&base(), &wheeled, 28_800);
        let base_rel = steady(&base(), &releaser, 28_800);
        let base_toy = steady(&steps_with(&[("model", "Toy Piano")]), &plain, 28_800);
        let base_zero = base();
        let mut touched = 0usize;
        for (k, param) in PARAMS.iter().enumerate() {
            if k == 0 {
                continue; // bypass is applied by the wrapper
            }
            let (lo, hi) = match param.scale {
                Scale::Even { steps, .. } => (0, steps),
                Scale::Ratio { .. } => (0, 600),
                Scale::Names(n) => (0, n.len() as i32 - 1),
            };
            let probe = if param.start == lo { hi } else { lo };
            let mut steps = base();
            steps[k] = probe;
            let (out, baseline): (Stereo, Stereo) = match param.id {
                "mod_wheel" => (steady(&steps, &wheeled, 28_800), base_wheel.clone()),
                "release" | "damper" | "pedal" => (steady(&steps, &releaser, 28_800), base_rel.clone()),
                // The hammer is a short strike transient: compare the first 100 ms so its energy is not diluted by
                // the whole decaying note.
                "hammer" => (steady(&steps, &plain, 4_800), steady(&base_zero, &plain, 4_800)),
                "wow_rate" | "flutter" | "drift" => {
                    let mut with_wobble = steps.clone();
                    with_wobble[P_WOBBLE] = PARAMS[P_WOBBLE].parse("100").unwrap();
                    let mut base_wobble = base();
                    base_wobble[P_WOBBLE] = PARAMS[P_WOBBLE].parse("100").unwrap();
                    (steady(&with_wobble, &plain, 96_000), steady(&base_wobble, &plain, 96_000))
                }
                "stretch" => {
                    steps[P_MODEL] = PARAMS[P_MODEL].parse("Toy Piano").unwrap();
                    (steady(&steps, &plain, 28_800), base_toy.clone())
                }
                "vibrato" | "vib_rate" => (steady(&steps, &plain, 48_000), steady(&base_zero, &plain, 48_000)),
                "reverb_type" => {
                    steps[P_SPACE] = PARAMS[P_SPACE].parse("100").unwrap();
                    steps[P_REVERB] = PARAMS[P_REVERB].parse("100").unwrap();
                    let mut wet = base_zero.clone();
                    wet[P_SPACE] = PARAMS[P_SPACE].parse("100").unwrap();
                    wet[P_REVERB] = PARAMS[P_REVERB].parse("100").unwrap();
                    (steady(&steps, &plain, 48_000), steady(&wet, &plain, 48_000))
                }
                "decay" | "wobble" | "space" | "chorus" | "delay" | "reverb" | "comp" | "tone" | "warmth"
                | "bright" | "body" | "width" | "model" => {
                    (steady(&steps, &plain, 48_000), steady(&base_zero, &plain, 48_000))
                }
                _ => (steady(&steps, &plain, 28_800), base_plain.clone()),
            };
            let d = null_db(&out.l, &baseline.l).max(null_db(&out.r, &baseline.r));
            eprintln!("param {:<12} probe step {probe:>3}: {d:>7.1} dB", param.id);
            assert!(d > -40.0, "parameter {} ({:?}) at step {probe} is inaudible: {d:.1} dB", param.id, param.name);
            touched += 1;
        }
        assert_eq!(touched, PARAMS.len() - 1, "every non-bypass parameter was exercised");
        // Output level itself must change the level and the oscillator bank must remain finite.
        let quiet = render(&steps_with(&[("output", "-18")]), 60, 0.8, 0.5, 0.6);
        let loud = render(&steps_with(&[("output", "6")]), 60, 0.8, 0.5, 0.6);
        assert!(rms(&loud.l) > rms(&quiet.l) * 5.0, "Output must change the level");
    }

    #[test]
    fn sixteen_note_chord_is_bounded_and_all_notes_release() {
        let keys: Vec<u8> = (48..64).collect();
        let ev = chord(&keys, 1.0, 0, 4800);
        let out = render_instrument::<LoFiKeysDsp>(RATE, &PARAMS, &base(), 307_200, 128, &ev);
        let pk = out.peak();
        let one = render(&base(), 60, 0.8, 0.35, 0.5);
        eprintln!("16-note chord peak {pk:.3}; single C4 peak {:.3}, rms {:.4}", one.peak(), rms(&one.l[..16_800]));
        assert!(pk < 2.5, "16-note chord peak {pk:.2} should stay well below the safe limit");
        let tail = 249_600..307_200;
        assert!(rms(&out.l[tail.clone()]) < 1e-4, "tail after 5.2 s should be silent, rms {:.6}", rms(&out.l[tail]));
        assert!(peak_db(&out.l) < 12.0);
    }

    #[test]
    fn switching_presets_while_a_chord_rings_stays_smooth_and_finite() {
        let presets = resolve_params(&PARAMS, PRESETS);
        // Electric piano -> crushed -> toy piano -> music box hall, plus wet sounds.
        let a = presets.iter().position(|p| p.name == "Dusty Tines").unwrap();
        let b = presets.iter().position(|p| p.name == "Crushed Radio").unwrap();
        let c = presets.iter().position(|p| p.name == "Toy Box Crush").unwrap();
        let d = presets.iter().position(|p| p.name == "Hall of Pins").unwrap();
        let frames = 48_000usize;
        let switches = [(0usize, a), (12_000, b), (24_000, c), (36_000, d)];
        let mut dsp = LoFiKeysDsp::new(RATE);
        dsp.set(&presets[switches[0].1].steps, &Song::default());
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
            let mut step = switches[0].1;
            for (f, idx) in switches {
                if at >= f {
                    step = idx;
                }
            }
            dsp.set(&presets[step].steps, &Song::default());
            dsp.render(&mut out.l[at..to], &mut out.r[at..to]);
            at = to;
        }
        assert!(out.iter().all(|v| v.is_finite()), "preset switch produced non-finite samples");
        assert!(out.peak() < 4.0, "preset switch peak {:.2}", out.peak());
        let mut worst = 0.0f32;
        for (f, _) in switches.iter().skip(1) {
            let around = Stereo { l: out.l[f - 2400..f + 4800].to_vec(), r: out.r[f - 2400..f + 4800].to_vec() };
            let jump = max_step(&around);
            worst = worst.max(jump);
            assert!(jump < 0.45, "preset switch at {f} clicks: max adjacent jump {jump:.3}");
        }
        assert!(rms(&out.l[36_000..48_000]) > 0.0015, "sound must continue after the preset switches (rms {:.5})", rms(&out.l[36_000..48_000]));
        eprintln!("preset switch: worst max adjacent jump {worst:.3}; peak {:.3}", out.peak());
    }

    #[test]
    fn output_is_block_size_independent_and_reset_is_silent() {
        let ev = chord(&[60, 64, 67, 72], 0.8, 0, 9600);
        let frames = 19_200usize;
        let reference = render_instrument::<LoFiKeysDsp>(RATE, &PARAMS, &base(), frames, 64, &ev);
        for block in [1usize, 7, 137, 2048] {
            let out = render_instrument::<LoFiKeysDsp>(RATE, &PARAMS, &base(), frames, block, &ev);
            let d = null_db(&out.l, &reference.l).max(null_db(&out.r, &reference.r));
            assert!(d < -90.0, "block {block} changes the sound by {d:.1} dB");
        }
        let mut dsp = LoFiKeysDsp::new(RATE);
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
        assert!(pk < 1e-6, "reset must silence the instrument, residual {pk:.7}");
    }

    #[test]
    fn same_note_is_deterministic_and_rate_independent() {
        let ev = chord(&[69], 0.8, 0, 9600);
        let a = render_instrument::<LoFiKeysDsp>(48_000.0, &PARAMS, &base(), 19_200, 128, &ev);
        let b = render_instrument::<LoFiKeysDsp>(48_000.0, &PARAMS, &base(), 19_200, 128, &ev);
        assert_eq!(a.l, b.l, "two runs from reset must be bit-identical");
        assert_eq!(a.r, b.r, "two runs from reset must be bit-identical");
        // At every supported rate the default note still sounds, is finite and contains the A4 fundamental.
        for rate in [44_100.0f32, 48_000.0, 88_200.0, 96_000.0, 192_000.0] {
            let n = (rate * 0.6) as usize;
            let ev = chord(&[69], 0.8, 0, n / 2);
            let out = render_instrument::<LoFiKeysDsp>(rate, &PARAMS, &base(), n, 128, &ev);
            assert!(out.iter().all(|v| v.is_finite()), "non-finite at {rate} Hz");
            assert!(out.peak() <= 8.0, "peak {:.2} at {rate} Hz", out.peak());
            let f = dominant_frequency_in_band(&out.l[n / 10..n / 2], rate, 300.0, 1200.0);
            eprintln!("rate {rate:.0} Hz: rms {:.4}, peak {:.3}, fundamental {:.1} Hz", rms(&out.l), out.peak(), f);
            assert!((f - 440.0).abs() < 8.0, "rate {rate}: fundamental {f:.1} Hz, expected 440");
        }
    }

    #[test]
    fn hammer_noise_burst_scales_with_the_control() {
        // The hammer is a short strike excitation: compare Hammer 0, the default 45 and 100 on the first 30 ms and
        // check that the transient both grows and stays transient (the note body is unchanged by Hammer).
        let h0 = render(&dry_steps(&[("hammer", "0"), ("attack", "1 ms")]), 60, 0.9, 0.2, 0.3);
        let h45 = render(&dry_steps(&[("hammer", "45"), ("attack", "1 ms")]), 60, 0.9, 0.2, 0.3);
        let h100 = render(&dry_steps(&[("hammer", "100"), ("attack", "1 ms")]), 60, 0.9, 0.2, 0.3);
        let first = 0..(RATE * 0.03) as usize;
        let tail = (RATE * 0.12) as usize..(RATE * 0.20) as usize;
        let n45 = null_db(&h0.l[first.clone()], &h45.l[first.clone()]);
        let n100 = null_db(&h0.l[first.clone()], &h100.l[first.clone()]);
        let body = null_db(&h0.l[tail.clone()], &h100.l[tail]);
        eprintln!(
            "hammer: 30 ms null vs Hammer 0: default 45 {n45:.1} dB, 100 {n100:.1} dB; peaks {:.4}/{:.4}/{:.4}; body 120-200 ms null {body:.1} dB",
            h0.peak(), h45.peak(), h100.peak()
        );
        assert!(n45 > -34.0, "default Hammer 45 must add an audible strike thump ({n45:.1} dB)");
        assert!(n100 > -25.0, "Hammer 100 must add a strong strike transient ({n100:.1} dB)");
        assert!(h100.peak() > h0.peak() * 1.05, "Hammer 100 must raise the onset peak ({:.4} vs {:.4})", h100.peak(), h0.peak());
        assert!(body < -50.0, "the Hammer control must only shape the transient, not the held tone ({body:.1} dB later)");
    }

    #[test]
    fn screenshots_when_requested() {
        let Ok(dir) = std::env::var("AQ_SHOT_DIR") else { return; };
        let dir = std::path::Path::new(&dir).join("aq-lo-fi-keys");
        let issues = aq_suite::shots::shots_inst::<Plugin>(&dir);
        assert!(issues.is_empty(), "layout issues: {issues:#?}");
        eprintln!("screenshots written to {}", dir.display());
    }

    #[test]
    fn one_steps_into_the_light_and_the_one_in_the_light_plays() {
        for chosen in 0..4 {
            for k in 0..4 {
                let (set, play) = aq_suite::picture::pressed::<Plugin>(act, &[("model", chosen), ("crush", 60), ("vinyl", 70)], |r| { let q = stand::places(r, 4, chosen as usize)[k]; (q.cx(), q.cy()) });
                if k as i32 == chosen { assert!(set.is_empty() && play.is_some()); } else { assert_eq!((set, play), (vec![("model", k as i32)], None)); }
            }
        }
    }

    #[test]
    fn every_tab_is_one_clean_row() { aq_suite::picture::every_tab::<Plugin>(); }
}
