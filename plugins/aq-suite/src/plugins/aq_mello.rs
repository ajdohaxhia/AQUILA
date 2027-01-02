// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQ Mello — a tape-keyboard style instrument with three independently blendable layers and no samples.
//!
//! Each layer is synthesized from scratch from one of six original sources: a breathy flute tube model (fundamental
//! plus two upper modes and filtered breath noise), a bowed string ensemble (three detuned PolyBLEP saws with bow
//! noise), a formant choir (glottal-like saws through the toolkit `FormantBank` vowel table), brass (saw + pulse
//! through a dynamic low-pass “blat” filter), cello (two saws through a low body resonator) and a drawbar organ
//! (six additive sine drawbars). Every note drives its own virtual tape loop: tape travel is exactly eight seconds,
//! after which the note fades out; speed wow (~0.55 Hz), flutter (~6.3 Hz) and slow drift are applied to the tape
//! speed, together with the tape-start spin-up and release/attack shape. The tone filter is a per-voice ZDF SVF,
//! the cabinet “Body” is a toolkit `ResonatorBank`, and the output chain reuses the toolkit tilt EQ, stereo chorus,
//! cross-feedback delay, 8-line Hadamard FDN hall, tanh drive and RMS compressor. All processing is original Rust on
//! `aq_dsp` primitives; nothing is sampled.
//!
//! Sources (ideas and equations only):
//! - J. O. Smith III, *Physical Audio Signal Processing* (CCRMA): waveguide/tube modes and string modelling; modal
//!   decomposition; reverberation topologies.
//! - N. H. Fletcher & T. D. Rossing, *The Physics of Musical Instruments*: flute jet/tube behaviour, bowed string
//!   spectra and formant structure.
//! - G. Fant, *Acoustic Theory of Speech Production*; D. H. Klatt (1980), *Software for a cascade/parallel formant
//!   synthesizer*: vowel formant tables (used through `aq_dsp::physical::FormantBank` / `vowel_formants`).
//! - E. Brandt (ICMC 2001), *Hard Sync Without Aliasing*; V. Välimäki & A. Huovilainen: band-limited PolyBLEP
//!   oscillators (`aq_dsp::osc::Oscillator`).
//! - Drawbar additive organ practice (1′, 2′, 3′, 4′, 6′, 8′ harmonic series), original synthesis.
//! - Tape transport speed-modulation concepts: wow/flutter/scrape-flutter terminology and slow speed drift from
//!   analog tape-machine literature (e.g. J. G. McKnight, *Speed, Pitch and Timing Errors in Tape Recording and
//!   Reproduction*, AES 1969); all transport state is our own model.
//! - A. Simper (Cytomic), ZDF SVF; R. Bristow-Johnson, EQ cookbook; M. R. Schroeder (1962) all-pass diffusers;
//!   J.-M. Jot & A. Chaigne (1991) FDN topology — inside `aq-dsp`.
//! - D. Zölzer (ed.), *DAFx*: tape saturation, chorus/delay and dynamics background.
//!
//! Polyphony, note stealing, pitch bend, CC1, CC64 sustain and the on-screen keyboard come from
//! `aquila_synths::Player`; this module owns the sound and its parameter mapping.

use std::f32::consts::TAU;

use aq_dsp::color::Waveshaper;
use aq_dsp::delay::{Chorus, DelayLine, Fdn8, MultiTapDelay};
use aq_dsp::dynamics::{Compressor, CompressorParams, DetectorKind};
use aq_dsp::filter::{Svf, SvfParams, TiltEq};
use aq_dsp::math::{flush, Noise};
use aq_dsp::osc::{Oscillator, Waveform};
use aq_dsp::physical::{BodyResonator, FormantBank, ResonatorBank, Vowel};
use aq_suite::core::{AqSynth, ParamView, TelemetrySink};
use aq_suite::machine;
use aq_suite::presets::PresetTable;
use aq_suite::{AqInstrumentPlugin, AqPluginMeta};
use aq_ui::control::{decibels, hertz, names, percent, time};
use aq_ui::power;
use aq_suite::kit::scene::{clear, rgb};
use aq_suite::kit::{faces, scene, stand};
use aq_suite::picture::{self, Grip, Value, Way};
use aq_ui::{AqAct, AqLayout, AqMouse, AqPaint, AqSpec, AqTab, AqTool, Param, Scale};
use os_ui::{Canvas, Color, Font, Rect};
use aquila_synths::{Note, Player, Song, Start, Voice};

// ---------------------------------------------------------------------------------------------------------------
// Parameters

// Easy View macros.
const P_TONE: usize = 1;
const P_ATTACK: usize = 2;
const P_RELEASE: usize = 3;
const P_SPACE: usize = 4;
const P_TAPE: usize = 5;
const P_WIDTH: usize = 6;
// Edit tab.
const P_LAYER1: usize = 7;
const P_LEVEL1: usize = 8;
const P_LAYER2: usize = 9;
const P_LEVEL2: usize = 10;
const P_LAYER3: usize = 11;
const P_LEVEL3: usize = 12;
const P_CUTOFF: usize = 13;
const P_HISS: usize = 14;
const P_BODY: usize = 15;
const P_OUTPUT: usize = 16;
// Mod tab.
const P_WOW: usize = 17;
const P_FLUTTER: usize = 18;
const P_DRIFT: usize = 19;
const P_MOD_WHEEL: usize = 20;
const P_VIBRATO: usize = 21;
const P_LFO_RATE: usize = 22;
const P_AFTERTOUCH: usize = 23;
// FX tab.
const P_CHORUS: usize = 24;
const P_DELAY: usize = 25;
const P_REVERB: usize = 26;
const P_DRIVE: usize = 27;
const P_COMP: usize = 28;

const LAYER_NAMES: &[&str] = &["Off", "Flute", "Strings", "Choir", "Brass", "Cello", "Organ"];

pub const PARAMS: [Param; 29] = [
    power("bypass"),
    // Easy View macros (6).
    percent("tone", "Tone", -100, 100, 0),
    // 25 ms in 5..1500 ms log scale: 600 * ln(5) / ln(300) = 169.
    time("attack", "Attack", 5.0, 1500.0, 169),
    // 350 ms in 30..2500 ms log scale: 600 * ln(11.667) / ln(83.333) = 333.
    time("release", "Release", 30.0, 2500.0, 333),
    percent("space", "Space", 0, 100, 30),
    percent("tape", "Tape", 0, 100, 40),
    percent("width", "Width", 0, 100, 55),
    // Edit tab (10).
    names("layer1", "Layer 1", LAYER_NAMES, 1),
    percent("level1", "Level 1", 0, 100, 70),
    names("layer2", "Layer 2", LAYER_NAMES, 2),
    percent("level2", "Level 2", 0, 100, 50),
    names("layer3", "Layer 3", LAYER_NAMES, 3),
    percent("level3", "Level 3", 0, 100, 30),
    // 4200 Hz in 200..12000 Hz log scale: 600 * ln(21) / ln(60) = 446.
    hertz("cutoff", "Cutoff", 200.0, 12000.0, 446),
    percent("hiss", "Hiss", 0, 100, 0),
    percent("body", "Body", 0, 100, 25),
    decibels("output", "Output", -18, 6, 0),
    // Mod tab (7): tape motion and wheel/aftertouch expression.
    percent("wow", "Wow", 0, 100, 35),
    percent("flutter", "Flutter", 0, 100, 25),
    percent("drift", "Drift", 0, 100, 30),
    percent("mod_wheel", "Mod Wheel", 0, 100, 35),
    percent("vibrato", "Vibrato", 0, 100, 18),
    Param { id: "lfo_rate", name: "LFO Rate", scale: Scale::Even { min: 0.1, max: 8.0, steps: 79, digits: 1, unit: " Hz", low: "" }, start: 11 },
    percent("aftertouch", "Aftertouch", 0, 100, 20),
    // FX tab (5).
    percent("chorus", "Chorus", 0, 100, 15),
    percent("delay", "Delay", 0, 100, 0),
    percent("reverb", "Reverb", 0, 100, 28),
    percent("drive", "Drive", 0, 100, 12),
    percent("comp", "Comp", 0, 100, 15),
];

const MACROS: &[&str] = &["tone", "attack", "release", "space", "tape", "width"];

const TABS: &[AqTab] = &[
    AqTab::new("Tape", &["cutoff", "wow", "flutter", "drift", "hiss", "body"]),
    AqTab::new("Play", &["mod_wheel", "vibrato", "lfo_rate", "aftertouch"]),
    AqTab::new("FX", &["chorus", "delay", "reverb", "drive", "comp", "output"]),
];

// Explicit ordered cards keep every visible row full and symmetric on each tab. Cards are filtered by the visible
// tab; the Layers card orders the three dropdowns first and the three level knobs second so each column holds one
// Layer directly above its own Level knob.

const LAYOUT: AqLayout = AqLayout::stage((36, 84), draw, AqTool { params: &["layer1", "level1", "layer2", "level2", "layer3", "level3"], act });

// ------------------------------------------------------------------------------------------------- the picture

const LAYERS: [(&str, &str); 3] = [("layer1", "level1"), ("layer2", "level2"), ("layer3", "level3")];

/// A tape for each of the three sounds: the picture of who plays, the ribbon, and the reel it is wound on.
struct Lane { who: Rect, from: f32, to: f32, y: f32 }

fn lane(r: Rect, k: usize) -> Lane {
    let high = (r.h - 24.0) / 3.0;
    let y = r.y + 12.0 + high * (k as f32 + 0.5);
    Lane { who: Rect::new(r.x + 20.0, y - 0.5 * high + 3.0, 166.0, high - 6.0), from: r.x + 210.0, to: r.right() - 92.0, y }
}

fn grips(r: Rect, v: Value) -> Vec<Grip> { LAYERS.iter().enumerate().map(|(k, (_, level))| { let l = lane(r, k); Grip::across(Way::new(level, (l.from + 14.0, 0.0), (l.to - 44.0, 100.0)), l.y, v) }).collect() }

fn act(a: &mut AqAct) {
    if matches!(a.mouse, AqMouse::Press { .. }) && let Some(k) = (0..3).find(|k| lane(a.plot, *k).who.contains(a.x, a.y)) {
        let many = LAYER_NAMES.len() as i32;
        a.set.push((LAYERS[k].0, (a.model.plain(LAYERS[k].0).round() as i32 + if a.x < lane(a.plot, k).who.x + 24.0 { many - 1 } else { 1 }) % many));
        return;
    }
    picture::act(a, &PARAMS, grips);
}

/// Who is on a tape: a photograph, three singers, or the pipes of an organ.
fn portrait(c: &mut Canvas, q: Rect, who: usize, light: f32, sings: f32, ink: Color) {
    let photo = match who { 1 => Some(aq_suite::photo!("flute") as &'static [u8]), 2 => Some(aq_suite::photo!("violins") as &'static [u8]), 4 => Some(aq_suite::photo!("horn") as &'static [u8]), 5 => Some(aq_suite::photo!("cellos") as &'static [u8]), _ => None };
    let s = q.h + 6.0;
    let at = Rect::new(q.x + 20.0, q.cy() - 0.5 * s, s, s);
    if let Some(photo) = photo { stand::add(c, at, photo, light, false); }
    match who {
        // Four singers of marble; they shine as they sing.
        3 => { let b = machine::BUSTS.within(Rect::new(q.x + 16.0, q.y + 5.0, 0.54 * q.w, q.h - 6.0), 0.0); machine::BUSTS.add(c, b, light * (0.9 + 0.5 * sings)); }
        6 => for k in 0..7 { let d = (k as f32 - 3.0).abs(); let h = q.h * (0.88 - 0.11 * d); scene::rod(c, Rect::new(at.cx() + (k as f32 - 3.0) * 8.0 - 3.2, q.bottom() - 4.0 - h, 6.4, h), rgb(0xcfb98a).shade(-0.6 + 0.6 * light)); },
        _ => {}
    }
}

fn draw(p: &mut AqPaint) {
    let r = p.plot;
    let all = grips(r, &|id| p.value(id));
    let (accent, tick) = (p.ink(p.accent), scene::tick());
    let loud = faces::whole(p).min(1.0);
    p.still((), |c, r| {
        // The open lid of the instrument: cream paint outside, and dark inside where the tapes run.
        c.fill_rect_gradient(r, rgb(0xd9cdb2), rgb(0xa99b7d), 0.0);
        scene::grain(c, r, 60, clear(0x6b5a38, 0.10), clear(0xffffff, 0.10), 41);
        let inside = Rect::new(r.x + 8.0, r.y + 7.0, r.w - 16.0, r.h - 14.0);
        c.fill_rrect(inside, 9.0, rgb(0x17130f));
        c.fill_rect_gradient(Rect::new(inside.x, inside.y, inside.w, 26.0), clear(0x000000, 0.65), clear(0x000000, 0.0), 9.0);
        for k in 0..3 {
            let l = lane(r, k);
            if k > 0 { let y = 0.5 * (lane(r, k - 1).y + l.y); c.line(inside.x + 10.0, y, inside.right() - 10.0, y, 1.0, clear(0xffffff, 0.06)); }
            // Two rollers and the head between them.
            for x in [l.from, l.to - 30.0] { c.fill_circle(x, l.y + 12.0, 8.0, rgb(0x0a0908)); c.fill_circle(x, l.y + 11.0, 7.0, rgb(0x8b8f99)); c.fill_circle(x - 1.5, l.y + 9.5, 2.2, clear(0xffffff, 0.7)); }
        }
        scene::vignette(c, r, 0.30);
    });
    let (wow, turn) = (p.model.norm("wow"), if loud > 0.004 { 0.11 * tick } else { 0.0 });
    for (k, (layer, level)) in LAYERS.iter().enumerate() {
        let l = lane(r, k);
        let (who, much) = (p.plain(layer).max(0.0) as usize, p.model.norm(level));
        let there = if who == 0 { 0.0 } else { much };
        let hot = p.mouse.is_some_and(|m| l.who.contains(m.0, m.1));
        let c = &mut *p.c;
        c.fill_rrect(l.who, 8.0, clear(0xffffff, if hot { 0.09 } else { 0.04 }));
        portrait(c, l.who, who, 0.25 + 0.70 * there.sqrt() + 0.35 * loud * there, loud * there, accent);
        // The ribbon. It runs while a key is down, and the more wow the less straight.
        let sway = |x: f32| (1.0 + 2.4 * wow * if loud > 0.004 { 1.0 } else { 0.25 }) * (0.021 * x + 1.3 * k as f32 - 0.05 * turn * 20.0).sin();
        let edge = |d: f32| -> Vec<(f32, f32)> { (0..=60).map(|i| { let x = l.from + (l.to - 30.0 - l.from) * i as f32 / 60.0; (x, l.y + sway(x) + d) }).collect() };
        let mut band = edge(-8.0);
        band.extend(edge(8.0).into_iter().rev());
        c.fill_polygon(&band.iter().map(|q| (q.0, q.1 + 5.0)).collect::<Vec<_>>(), clear(0x000000, 0.5));
        c.fill_polygon(&band, rgb(0x5b3826));
        c.polyline(&edge(-7.2), 1.2, clear(0xffc79a, 0.40));
        for i in 0..44 {
            let x = l.from + ((i as f32 * 17.0 - 26.0 * turn).rem_euclid(44.0 * 17.0)) * (l.to - 30.0 - l.from) / (44.0 * 17.0);
            let h = 2.0 + 5.0 * (1.7 * i as f32 + k as f32).sin().abs();
            c.line(x, l.y + sway(x) - h, x, l.y + sway(x) + h, 1.3, clear(0xffd2a8, 0.10 + 0.14 * there));
        }
        // As loud as it is, as far it shines.
        let end = all[k].x;
        if there > 0.004 {
            let shine: Vec<(f32, f32)> = edge(0.0).into_iter().filter(|q| q.0 <= end).chain([(end, l.y + sway(end))]).collect();
            c.polyline(&shine, 9.0, accent.with_alpha((34.0 + 60.0 * loud) as u8));
            c.polyline(&shine, 2.2, accent.with_alpha((150.0 + 90.0 * loud) as u8));
        }
        let q = Rect::new(l.who.x, l.who.y, l.who.w, l.who.h);
        let white = rgb(0xffffff);
        for (x, way) in [(q.x + 10.0, -1.0f32), (q.right() - 10.0, 1.0)] { c.polyline(&[(x - 2.5 * way, q.cy() - 5.0), (x + 2.5 * way, q.cy()), (x - 2.5 * way, q.cy() + 5.0)], 1.7, white.with_alpha(if hot { 230 } else { 90 })); }
        c.fill_circle(r.right() - 52.0, l.y, 28.5, rgb(0x0b0806));
        machine::REEL_RIGHT.turned(c, (r.right() - 52.0, l.y), 60.0, turn * (1.0 + 0.05 * k as f32), 1.0);
        picture::head(c, 0.5 * (l.from + l.to) - 15.0, l.y + 17.0, 26.0, 15.0, (there > 0.02 && loud > 0.01).then_some(accent));
        let name = LAYER_NAMES[who.min(LAYER_NAMES.len() - 1)];
        c.text_right(Font::new(13).bold(), q.right() - 24.0, q.cy() - 8.0, white.with_alpha(if who == 0 { 120 } else { 225 }), name);
    }
    picture::hold(p, &all);
}

aq_ui::aq_spec! {
    name: "AQ Mello",
    short: "Mello",
    about: "Tape-keyboard style instrument with three blendable synthesized layers, eight-second tape travel, wow and flutter, tone and hall",
    category: "Keys",
    family: Mello,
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

/// 28 factory sounds. The first preset is the init sound (defaults). Names are original, with no third-party brands.
pub const PRESETS: PresetTable = &[
    ("Golden Tape", &[
        ("tone", "2"), ("attack", "22 ms"), ("release", "380 ms"), ("space", "33"), ("tape", "44"), ("width", "58"),
        ("level1", "72"), ("level2", "52"), ("level3", "32"), ("cutoff", "4400"), ("wow", "38"), ("flutter", "27"),
        ("drift", "32"), ("chorus", "17"), ("reverb", "31"), ("drive", "13"), ("comp", "16"), ("body", "27"),
    ]),
    ("Tape Strings", &[
        ("layer1", "Strings"), ("level1", "85"), ("layer2", "Choir"), ("level2", "35"), ("layer3", "Off"),
        ("level3", "0"), ("cutoff", "5200"), ("tape", "55"), ("wow", "45"), ("flutter", "30"), ("drift", "35"),
        ("space", "38"), ("reverb", "40"), ("chorus", "25"), ("drive", "15"), ("body", "30"), ("width", "70"),
    ]),
    ("Choir Pad", &[
        ("layer1", "Choir"), ("level1", "85"), ("layer2", "Strings"), ("level2", "45"), ("layer3", "Strings"),
        ("level3", "35"), ("attack", "220 ms"), ("release", "1400 ms"), ("cutoff", "3600"), ("tape", "45"),
        ("space", "65"), ("reverb", "60"), ("chorus", "35"), ("width", "85"), ("body", "30"), ("comp", "20"),
    ]),
    ("Flute Keys", &[
        ("layer1", "Flute"), ("level1", "90"), ("layer2", "Choir"), ("level2", "25"), ("layer3", "Strings"),
        ("level3", "20"), ("attack", "18 ms"), ("release", "500 ms"), ("cutoff", "5200"), ("tape", "40"),
        ("wow", "35"), ("flutter", "25"), ("space", "32"), ("reverb", "32"), ("chorus", "20"), ("hiss", "18"),
        ("body", "22"),
    ]),
    ("Brass Tape", &[
        ("layer1", "Brass"), ("level1", "88"), ("layer2", "Strings"), ("level2", "40"), ("layer3", "Off"),
        ("level3", "0"), ("cutoff", "3800"), ("tape", "50"), ("space", "30"), ("reverb", "28"), ("drive", "28"),
        ("comp", "25"), ("body", "35"),
    ]),
    ("Cello Blend", &[
        ("layer1", "Cello"), ("level1", "88"), ("layer2", "Strings"), ("level2", "40"), ("layer3", "Choir"),
        ("level3", "28"), ("cutoff", "3000"), ("attack", "40 ms"), ("release", "700 ms"), ("tape", "55"),
        ("space", "42"), ("reverb", "38"), ("body", "40"), ("width", "62"),
    ]),
    ("Organ Lo-Fi", &[
        ("layer1", "Organ"), ("level1", "85"), ("layer2", "Brass"), ("level2", "22"), ("layer3", "Off"),
        ("level3", "0"), ("cutoff", "2600"), ("attack", "6 ms"), ("release", "150 ms"), ("tape", "70"),
        ("wow", "55"), ("flutter", "45"), ("drive", "35"), ("hiss", "28"), ("space", "26"), ("reverb", "24"),
        ("chorus", "15"), ("comp", "25"),
    ]),
    ("Tape Strings Soft", &[
        ("layer1", "Strings"), ("level1", "80"), ("layer2", "Cello"), ("level2", "35"), ("layer3", "Choir"),
        ("level3", "25"), ("attack", "90 ms"), ("release", "900 ms"), ("cutoff", "3200"), ("tape", "40"),
        ("space", "55"), ("reverb", "50"), ("chorus", "22"), ("body", "35"), ("width", "76"),
    ]),
    ("Cello Section", &[
        ("layer1", "Cello"), ("level1", "90"), ("layer2", "Strings"), ("level2", "45"), ("layer3", "Off"),
        ("level3", "0"), ("attack", "60 ms"), ("release", "800 ms"), ("cutoff", "3400"), ("tape", "45"),
        ("space", "48"), ("reverb", "44"), ("body", "45"),
    ]),
    ("Breath Flute", &[
        ("layer1", "Flute"), ("level1", "95"), ("layer2", "Choir"), ("level2", "20"), ("layer3", "Off"),
        ("level3", "0"), ("attack", "35 ms"), ("release", "600 ms"), ("cutoff", "6000"), ("hiss", "25"),
        ("wow", "40"), ("flutter", "35"), ("space", "55"), ("reverb", "52"), ("chorus", "18"), ("vibrato", "30"),
    ]),
    ("Gospel Keys", &[
        ("layer1", "Organ"), ("level1", "80"), ("layer2", "Choir"), ("level2", "55"), ("layer3", "Strings"),
        ("level3", "25"), ("cutoff", "4200"), ("attack", "8 ms"), ("release", "250 ms"), ("tape", "35"),
        ("space", "30"), ("reverb", "28"), ("chorus", "22"), ("comp", "25"), ("drive", "15"),
    ]),
    ("Low Brass Pad", &[
        ("layer1", "Brass"), ("level1", "85"), ("layer2", "Cello"), ("level2", "40"), ("layer3", "Choir"),
        ("level3", "25"), ("cutoff", "2400"), ("attack", "120 ms"), ("release", "1000 ms"), ("tape", "40"),
        ("space", "50"), ("reverb", "48"), ("body", "45"),
    ]),
    ("Choir Aah", &[
        ("layer1", "Choir"), ("level1", "92"), ("layer2", "Flute"), ("level2", "22"), ("layer3", "Off"),
        ("level3", "0"), ("attack", "150 ms"), ("release", "1200 ms"), ("cutoff", "4200"), ("tape", "35"),
        ("space", "60"), ("reverb", "55"), ("chorus", "30"), ("width", "82"),
    ]),
    ("Choir Ooh", &[
        ("layer1", "Choir"), ("level1", "92"), ("layer2", "Flute"), ("level2", "18"), ("layer3", "Off"),
        ("level3", "0"), ("attack", "180 ms"), ("release", "1400 ms"), ("cutoff", "2400"), ("space", "65"),
        ("reverb", "60"), ("width", "78"), ("body", "30"), ("vibrato", "25"),
    ]),
    ("String Machine", &[
        ("layer1", "Strings"), ("level1", "90"), ("layer2", "Organ"), ("level2", "30"), ("layer3", "Flute"),
        ("level3", "20"), ("cutoff", "4600"), ("attack", "15 ms"), ("release", "500 ms"), ("tape", "45"),
        ("space", "38"), ("reverb", "35"), ("chorus", "30"),
    ]),
    ("Chamber Strings", &[
        ("layer1", "Strings"), ("level1", "85"), ("layer2", "Cello"), ("level2", "35"), ("layer3", "Choir"),
        ("level3", "20"), ("attack", "110 ms"), ("release", "900 ms"), ("cutoff", "3800"), ("tape", "30"),
        ("space", "50"), ("reverb", "46"), ("width", "78"),
    ]),
    ("Flute Choir", &[
        ("layer1", "Flute"), ("level1", "80"), ("layer2", "Choir"), ("level2", "65"), ("layer3", "Strings"),
        ("level3", "20"), ("cutoff", "4400"), ("attack", "50 ms"), ("release", "800 ms"), ("space", "56"),
        ("reverb", "52"), ("chorus", "24"), ("tape", "42"),
    ]),
    ("Brass Ensemble", &[
        ("layer1", "Brass"), ("level1", "85"), ("layer2", "Strings"), ("level2", "40"), ("layer3", "Cello"),
        ("level3", "30"), ("cutoff", "3400"), ("attack", "45 ms"), ("release", "600 ms"), ("tape", "42"),
        ("space", "40"), ("reverb", "38"), ("body", "40"), ("comp", "20"),
    ]),
    ("Warm Cello", &[
        ("layer1", "Cello"), ("level1", "92"), ("layer2", "Choir"), ("level2", "22"), ("layer3", "Flute"),
        ("level3", "15"), ("cutoff", "2600"), ("attack", "55 ms"), ("release", "800 ms"), ("tape", "50"),
        ("space", "44"), ("reverb", "40"), ("body", "50"), ("width", "58"),
    ]),
    ("Strings and Flute", &[
        ("layer1", "Flute"), ("level1", "70"), ("layer2", "Strings"), ("level2", "70"), ("layer3", "Choir"),
        ("level3", "20"), ("cutoff", "4800"), ("attack", "22 ms"), ("release", "650 ms"), ("tape", "48"),
        ("space", "42"), ("reverb", "40"), ("chorus", "22"),
    ]),
    ("Organ Club", &[
        ("layer1", "Organ"), ("level1", "88"), ("layer2", "Strings"), ("level2", "20"), ("layer3", "Flute"),
        ("level3", "20"), ("cutoff", "5000"), ("attack", "5 ms"), ("release", "220 ms"), ("tape", "25"),
        ("space", "28"), ("reverb", "26"), ("chorus", "25"), ("comp", "20"), ("drive", "12"),
    ]),
    ("Night Choir", &[
        ("layer1", "Choir"), ("level1", "90"), ("layer2", "Cello"), ("level2", "35"), ("layer3", "Off"),
        ("level3", "0"), ("attack", "200 ms"), ("release", "1500 ms"), ("cutoff", "3000"), ("tape", "55"),
        ("space", "68"), ("reverb", "64"), ("chorus", "28"), ("drive", "14"), ("width", "86"),
    ]),
    ("Bowed Tape", &[
        ("layer1", "Cello"), ("level1", "80"), ("layer2", "Strings"), ("level2", "60"), ("layer3", "Choir"),
        ("level3", "18"), ("attack", "70 ms"), ("release", "850 ms"), ("cutoff", "3000"), ("tape", "60"),
        ("space", "46"), ("reverb", "42"), ("body", "42"), ("comp", "18"),
    ]),
    ("Dream Flutes", &[
        ("layer1", "Flute"), ("level1", "80"), ("layer2", "Choir"), ("level2", "50"), ("layer3", "Strings"),
        ("level3", "30"), ("attack", "80 ms"), ("release", "1200 ms"), ("cutoff", "4200"), ("space", "65"),
        ("reverb", "60"), ("chorus", "35"), ("tape", "50"), ("width", "88"),
    ]),
    ("Brass Stab", &[
        ("layer1", "Brass"), ("level1", "90"), ("layer2", "Organ"), ("level2", "25"), ("layer3", "Off"),
        ("level3", "0"), ("attack", "8 ms"), ("release", "280 ms"), ("cutoff", "3600"), ("tape", "30"),
        ("space", "35"), ("reverb", "30"), ("drive", "25"), ("comp", "30"), ("body", "35"),
    ]),
    ("Lo-Fi Strings", &[
        ("layer1", "Strings"), ("level1", "82"), ("layer2", "Choir"), ("level2", "28"), ("layer3", "Flute"),
        ("level3", "15"), ("cutoff", "2200"), ("tape", "75"), ("wow", "60"), ("flutter", "50"), ("drift", "45"),
        ("hiss", "40"), ("drive", "35"), ("space", "28"), ("reverb", "30"), ("chorus", "22"), ("comp", "25"),
        ("width", "50"),
    ]),
    ("Vintage Tape", &[
        ("layer1", "Flute"), ("level1", "55"), ("layer2", "Strings"), ("level2", "60"), ("layer3", "Choir"),
        ("level3", "40"), ("cutoff", "3200"), ("tape", "65"), ("wow", "50"), ("flutter", "40"), ("drift", "40"),
        ("hiss", "30"), ("drive", "22"), ("space", "36"), ("reverb", "34"), ("chorus", "18"), ("body", "35"),
        ("width", "60"),
    ]),
    ("Cathedral Tape", &[
        ("layer1", "Choir"), ("level1", "85"), ("layer2", "Strings"), ("level2", "55"), ("layer3", "Organ"),
        ("level3", "30"), ("attack", "160 ms"), ("release", "1800 ms"), ("cutoff", "4400"), ("tape", "45"),
        ("space", "78"), ("reverb", "74"), ("chorus", "30"), ("width", "90"), ("drive", "10"),
    ]),
];

// ---------------------------------------------------------------------------------------------------------------
// Patch

#[derive(Clone, Copy)]
pub struct MelloPatch {
    tone: f32,
    attack: f32,
    release: f32,
    space: f32,
    tape: f32,
    width: f32,
    layer: [i32; 3],
    level: [f32; 3],
    cutoff: f32,
    hiss: f32,
    body: f32,
    output_db: f32,
    wow: f32,
    flutter: f32,
    drift: f32,
    mod_wheel: f32,
    vibrato: f32,
    lfo_rate: f32,
    aftertouch: f32,
    chorus: f32,
    delay: f32,
    reverb: f32,
    drive: f32,
    comp: f32,
}

impl MelloPatch {
    fn from_steps(steps: &[i32]) -> Self {
        let mut st = [0i32; 29];
        for (k, slot) in st.iter_mut().enumerate() {
            *slot = steps.get(k).copied().unwrap_or(PARAMS[k].start);
        }
        let p = ParamView { steps: &st, defs: &PARAMS };
        MelloPatch {
            tone: (p.f(P_TONE) / 100.0).clamp(-1.0, 1.0),
            attack: (p.f(P_ATTACK) / 1000.0).clamp(0.005, 1.5),
            release: (p.f(P_RELEASE) / 1000.0).clamp(0.03, 2.5),
            space: (p.f(P_SPACE) / 100.0).clamp(0.0, 1.0),
            tape: (p.f(P_TAPE) / 100.0).clamp(0.0, 1.0),
            width: (p.f(P_WIDTH) / 100.0).clamp(0.0, 1.0),
            layer: [p.i(P_LAYER1).clamp(0, 6), p.i(P_LAYER2).clamp(0, 6), p.i(P_LAYER3).clamp(0, 6)],
            level: [
                (p.f(P_LEVEL1) / 100.0).clamp(0.0, 1.0),
                (p.f(P_LEVEL2) / 100.0).clamp(0.0, 1.0),
                (p.f(P_LEVEL3) / 100.0).clamp(0.0, 1.0),
            ],
            cutoff: p.f(P_CUTOFF).clamp(200.0, 12_000.0),
            hiss: (p.f(P_HISS) / 100.0).clamp(0.0, 1.0),
            body: (p.f(P_BODY) / 100.0).clamp(0.0, 1.0),
            output_db: p.f(P_OUTPUT).clamp(-18.0, 6.0),
            wow: (p.f(P_WOW) / 100.0).clamp(0.0, 1.0),
            flutter: (p.f(P_FLUTTER) / 100.0).clamp(0.0, 1.0),
            drift: (p.f(P_DRIFT) / 100.0).clamp(0.0, 1.0),
            mod_wheel: (p.f(P_MOD_WHEEL) / 100.0).clamp(0.0, 1.0),
            vibrato: (p.f(P_VIBRATO) / 100.0).clamp(0.0, 1.0),
            lfo_rate: p.f(P_LFO_RATE).clamp(0.1, 8.0),
            aftertouch: (p.f(P_AFTERTOUCH) / 100.0).clamp(0.0, 1.0),
            chorus: (p.f(P_CHORUS) / 100.0).clamp(0.0, 1.0),
            delay: (p.f(P_DELAY) / 100.0).clamp(0.0, 1.0),
            reverb: (p.f(P_REVERB) / 100.0).clamp(0.0, 1.0),
            drive: (p.f(P_DRIVE) / 100.0).clamp(0.0, 1.0),
            comp: (p.f(P_COMP) / 100.0).clamp(0.0, 1.0),
        }
    }

    fn glide(&mut self, t: &MelloPatch, a: f32) {
        fn s(cur: &mut f32, tgt: f32, a: f32) {
            *cur += a * (tgt - *cur);
        }
        s(&mut self.tone, t.tone, a);
        s(&mut self.attack, t.attack, a);
        s(&mut self.release, t.release, a);
        s(&mut self.space, t.space, a);
        s(&mut self.tape, t.tape, a);
        s(&mut self.width, t.width, a);
        for i in 0..3 {
            s(&mut self.level[i], t.level[i], a);
            self.layer[i] = t.layer[i];
        }
        s(&mut self.cutoff, t.cutoff, a);
        s(&mut self.hiss, t.hiss, a);
        s(&mut self.body, t.body, a);
        s(&mut self.output_db, t.output_db, a);
        s(&mut self.wow, t.wow, a);
        s(&mut self.flutter, t.flutter, a);
        s(&mut self.drift, t.drift, a);
        s(&mut self.mod_wheel, t.mod_wheel, a);
        s(&mut self.vibrato, t.vibrato, a);
        s(&mut self.lfo_rate, t.lfo_rate, a);
        s(&mut self.aftertouch, t.aftertouch, a);
        s(&mut self.chorus, t.chorus, a);
        s(&mut self.delay, t.delay, a);
        s(&mut self.reverb, t.reverb, a);
        s(&mut self.drive, t.drive, a);
        s(&mut self.comp, t.comp, a);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Layer synthesis

const LAYER_PAN: [f32; 3] = [-0.30, 0.0, 0.30];

struct Layer {
    rate: f32,
    kind: u8,
    osc: [Oscillator; 6],
    formant: FormantBank,
    body: BodyResonator,
    noise: Noise,
    nlp: f32,
    air_coef: f32,
    env_blat: f32,
    blat_coef: f32,
    svf: Svf,
    svf_params: SvfParams,
}

impl Layer {
    fn new(rate: f32, index: u32, seed: u32) -> Self {
        Layer {
            rate,
            kind: 0,
            osc: [Oscillator::new(rate); 6],
            formant: FormantBank::new(rate),
            body: BodyResonator::new(
                rate,
                &[(160.0, 4.5, 0.80), (280.0, 6.5, 0.45), (460.0, 7.5, 0.15), (820.0, 8.5, 0.03)],
            ),
            noise: Noise::white(seed as u64 ^ (0x9e37_79b9_7f4a_7c15u64.wrapping_mul(index as u64 + 1))),
            nlp: 0.0,
            air_coef: 1.0 - (-TAU * 2200.0 / rate).exp(),
            env_blat: 0.0,
            blat_coef: 1.0 - (-1.0 / (0.045 * rate)).exp(),
            svf: Svf::new(),
            svf_params: SvfParams::new(rate, 2000.0, 1.1),
        }
    }

    /// (Re)start this layer for a new kind: clear every oscillator and resonator, set waveforms and phases.
    fn start(&mut self, kind: u8, seed: u32) {
        self.kind = kind;
        self.env_blat = 0.0;
        self.nlp = 0.0;
        self.noise = Noise::white(seed as u64 ^ 0x51a7_3c2d_9e37_79b9);
        self.svf.reset();
        self.formant.reset();
        self.body.reset();
        self.osc = [Oscillator::new(self.rate); 6];
        match kind {
            1 => {
                for (k, ph) in [0.0f32, 0.21, 0.43].into_iter().enumerate() {
                    self.osc[k].set_waveform(Waveform::Sine);
                    self.osc[k].set_phase(ph);
                }
            }
            2 => {
                for (k, ph) in [0.0f32, 0.33, 0.67].into_iter().enumerate() {
                    self.osc[k].set_waveform(Waveform::Saw);
                    self.osc[k].set_phase(ph);
                }
            }
            3 => {
                self.osc[0].set_waveform(Waveform::Saw);
                self.osc[1].set_waveform(Waveform::Saw);
                self.osc[1].set_phase(0.5);
                self.formant.set_vowel(Vowel::A);
                self.formant.morph(Vowel::A, Vowel::O, 0.35);
                self.formant.snap_to_target();
                self.formant.set_output_gain(1.0);
            }
            4 => {
                self.osc[0].set_waveform(Waveform::Saw);
                self.osc[1].set_waveform(Waveform::Square);
                self.osc[1].set_pulse_width(0.42);
                self.osc[1].set_phase(0.4);
            }
            5 => {
                self.osc[0].set_waveform(Waveform::Saw);
                self.osc[1].set_waveform(Waveform::Saw);
                self.osc[1].set_phase(0.28);
            }
            6 => {
                for o in &mut self.osc {
                    o.set_waveform(Waveform::Sine);
                    o.set_phase(0.0);
                }
            }
            _ => {}
        }
    }

    /// Filter coefficients from the current voice tone cutoff and the brass dynamic envelope.
    fn update_cutoff(&mut self, cutoff: f32) {
        if self.kind == 4 {
            let c = (cutoff * (0.45 + 0.85 * self.env_blat)).clamp(80.0, 0.45 * self.rate);
            self.svf_params = SvfParams::new(self.rate, c, 1.1);
        }
    }

    #[inline]
    fn render(&mut self, f0: f32, vel: f32, bright: f32) -> f32 {
        match self.kind {
            1 => {
                // Flute: bore fundamental plus weak second/third modes and filtered breath noise.
                let mut s = self.osc[0].next_at(f0) * 0.74
                    + self.osc[1].next_at(f0 * 2.0) * (0.09 + 0.15 * vel + 0.05 * bright)
                    + self.osc[2].next_at(f0 * 3.0) * (0.025 + 0.06 * vel + 0.03 * bright);
                let n = self.noise.sample();
                self.nlp += self.air_coef * (n - self.nlp);
                s += self.nlp * (0.07 + 0.08 * (1.0 - vel) + 0.05 * bright);
                s * 0.62
            }
            2 => {
                // Bowed string ensemble: three detuned PolyBLEP saws and a touch of bow noise.
                let mut s = self.osc[0].next_at(f0 * 0.9930) * 0.34
                    + self.osc[1].next_at(f0) * 0.34
                    + self.osc[2].next_at(f0 * 1.0070) * 0.34;
                let n = self.noise.sample();
                self.nlp += self.air_coef * (n - self.nlp);
                s += self.nlp * 0.045;
                s * 0.60
            }
            3 => {
                // Formant choir: two detuned saw glottal sources through the vowel formant bank.
                let src = self.osc[0].next_at(f0) * 0.55 + self.osc[1].next_at(f0 * 1.0055) * 0.45;
                let n = self.noise.sample();
                self.nlp += self.air_coef * (n - self.nlp);
                let y = self.formant.process(src * 0.8 + self.nlp * 0.10);
                y * 3.4
            }
            4 => {
                // Brass: saw + pulse through a dynamic low-pass that opens with the "blat" envelope.
                let mut s = self.osc[0].next_at(f0) * 0.55 + self.osc[1].next_at(f0 * 0.997) * 0.38;
                self.env_blat += (1.0 - self.env_blat) * self.blat_coef;
                s = self.svf.process_with(s, &self.svf_params).low;
                s * (0.62 + 0.16 * self.env_blat)
            }
            5 => {
                // Cello: two bowed saws through the wooden body modes.
                let mut s = self.osc[0].next_at(f0) * 0.56 + self.osc[1].next_at(f0 * 1.004) * 0.44;
                let n = self.noise.sample();
                self.nlp += self.air_coef * (n - self.nlp);
                s += self.nlp * 0.04;
                let b = self.body.process(s);
                (b * 0.95 + s * 0.08) * 2.0
            }
            6 => {
                // Drawbar organ: 1', 2', 3', 4', 6' and 8' additive sines.
                const AMPS: [f32; 6] = [1.0, 0.50, 0.36, 0.28, 0.16, 0.10];
                const MUL: [f32; 6] = [1.0, 2.0, 3.0, 4.0, 6.0, 8.0];
                let mut s = 0.0f32;
                for k in 0..6 {
                    s += self.osc[k].next_at(f0 * MUL[k]) * AMPS[k];
                }
                s * 0.30
            }
            _ => 0.0,
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Post chain controls

#[derive(Clone, Copy)]
struct MelloCtl {
    tilt_db: f32,
    width: f32,
    body: f32,
    chorus_mix: f32,
    delay_mix: f32,
    delay_fb: f32,
    space: f32,
    reverb: f32,
    drive: f32,
    comp: f32,
    output: f32,
}

impl MelloCtl {
    fn target(p: &MelloPatch) -> Self {
        MelloCtl {
            // TiltEq: positive db = darker; negate the musical tone.
            tilt_db: -p.tone * 8.5,
            width: p.width * 1.5,
            body: p.body,
            chorus_mix: p.chorus * 0.55,
            delay_mix: p.delay * 0.35,
            delay_fb: p.delay * 0.42,
            space: p.space,
            reverb: p.reverb,
            drive: p.drive,
            comp: p.comp,
            output: 10f32.powf(p.output_db / 20.0),
        }
    }

    fn glide(&mut self, t: &MelloCtl, a: f32) {
        fn s(cur: &mut f32, tgt: f32, a: f32) {
            *cur += a * (tgt - *cur);
        }
        s(&mut self.tilt_db, t.tilt_db, a);
        s(&mut self.width, t.width, a);
        s(&mut self.body, t.body, a);
        s(&mut self.chorus_mix, t.chorus_mix, a);
        s(&mut self.delay_mix, t.delay_mix, a);
        s(&mut self.delay_fb, t.delay_fb, a);
        s(&mut self.space, t.space, a);
        s(&mut self.reverb, t.reverb, a);
        s(&mut self.drive, t.drive, a);
        s(&mut self.comp, t.comp, a);
        s(&mut self.output, t.output, a);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Voice

const GRID: u32 = 16;
const TAPE_SECONDS: f32 = 8.0;

pub struct MelloVoice {
    rate: f32,
    layers: [Layer; 3],
    layer_gain: [f32; 3],
    start_pitch: f32,
    f0_base: f32,
    seed: u32,
    age: u64,
    tape_pos: f32,
    active: bool,
    releasing: bool,
    tape_ending: bool,
    env_attack: f32,
    attack_coef: f32,
    rel_gain: f32,
    rel_coef: f32,
    tape_rel_coef: f32,
    attack_s: f32,
    vel: f32,
    vel_bright: f32,
    vib_depth: f32,
    bright: f32,
    vib_phase: f32,
    wow_phase: f32,
    flutter_phase: f32,
    drift_phase: f32,
    drift_phase2: f32,
    hiss: Noise,
    hiss_lp: f32,
    hiss_coef: f32,
    cutoff_cur: f32,
    cut_smooth: f32,
    gain_smooth: f32,
    svf_l: Svf,
    svf_r: Svf,
    svf_params: SvfParams,
    pres_l: Svf,
    pres_r: Svf,
    pres_params: SvfParams,
    grid: u32,
}

impl MelloVoice {
    fn empty(rate: f32) -> Self {
        let seed = 0x1234_5678u32;
        MelloVoice {
            rate,
            layers: std::array::from_fn(|i| Layer::new(rate, i as u32, seed)),
            layer_gain: [0.0; 3],
            start_pitch: 60.0,
            f0_base: 261.6256,
            seed,
            age: 0,
            tape_pos: 0.0,
            active: false,
            releasing: false,
            tape_ending: false,
            env_attack: 0.0,
            attack_coef: 1.0,
            rel_gain: 0.0,
            rel_coef: 0.99,
            tape_rel_coef: (-1.0 / (0.025 * rate)).exp(),
            attack_s: 0.025,
            vel: 0.8,
            vel_bright: 0.8,
            vib_depth: 0.0,
            bright: 0.0,
            vib_phase: 0.0,
            wow_phase: 0.0,
            flutter_phase: 0.0,
            drift_phase: 0.0,
            drift_phase2: 0.0,
            hiss: Noise::white(0x0bad_5eed_cafe_f00d),
            hiss_lp: 0.0,
            hiss_coef: 1.0 - (-TAU * 3500.0 / rate).exp(),
            cutoff_cur: 4200.0,
            cut_smooth: 1.0 - (-(GRID as f32) / (0.025 * rate)).exp(),
            gain_smooth: 1.0 - (-(GRID as f32) / (0.012 * rate)).exp(),
            svf_l: Svf::new(),
            svf_r: Svf::new(),
            svf_params: SvfParams::new(rate, 4200.0, 0.75),
            pres_l: Svf::new(),
            pres_r: Svf::new(),
            pres_params: SvfParams::new(rate, 1800.0, 0.707),
            grid: 0,
        }
    }

    fn reset_voice(&mut self) {
        self.age = 0;
        self.tape_pos = 0.0;
        self.active = true;
        self.releasing = false;
        self.tape_ending = false;
        self.env_attack = 0.0;
        self.rel_gain = 1.0;
        self.grid = 0;
        self.svf_l.reset();
        self.svf_r.reset();
        self.pres_l.reset();
        self.pres_r.reset();
        self.hiss_lp = 0.0;
        self.vib_phase = 0.0;
        self.wow_phase = 0.0;
        self.flutter_phase = 0.0;
        self.drift_phase = 0.0;
        self.drift_phase2 = 0.0;
    }

    fn target_cutoff(&self, patch: &MelloPatch, wheel: f32, pressure: f32) -> f32 {
        let w = wheel.clamp(0.0, 1.0) * patch.mod_wheel;
        let pr = pressure.clamp(0.0, 1.0) * patch.aftertouch;
        (patch.cutoff * (0.50 + 1.00 * self.vel_bright) * (1.0 + 2.2 * w + 1.2 * pr)).clamp(80.0, 0.45 * self.rate)
    }

    /// Fixed-grid voice control update: sync layer kinds with a short fade, smooth levels and cutoff, refresh
    /// filter coefficients (allocation-free).
    fn voice_grid(&mut self, patch: &MelloPatch, wheel: f32, pressure: f32) {
        self.cutoff_cur += self.cut_smooth * (self.target_cutoff(patch, wheel, pressure) - self.cutoff_cur);
        self.svf_params = SvfParams::new(self.rate, self.cutoff_cur, 0.75);
        let a = self.gain_smooth;
        for i in 0..3 {
            let want = patch.layer[i].clamp(0, 6) as u8;
            let lvl = if want == 0 { 0.0 } else { patch.level[i] };
            if self.layers[i].kind != want {
                self.layer_gain[i] += a * (0.0 - self.layer_gain[i]);
                if self.layer_gain[i] < 0.003 {
                    let seed = self.seed.wrapping_add((i as u32 + 1).wrapping_mul(0x9e37_79b1));
                    self.layers[i].start(want, seed);
                    self.layer_gain[i] = 0.0;
                }
            } else {
                self.layer_gain[i] += a * (lvl - self.layer_gain[i]);
            }
            self.layers[i].update_cutoff(self.cutoff_cur);
        }
    }
}

impl Voice for MelloVoice {
    type Patch = MelloPatch;

    fn new(rate: f32) -> Self {
        Self::empty(rate)
    }

    fn start(&mut self, note: &Note, patch: &MelloPatch, _how: Start) {
        self.reset_voice();
        self.seed = note.seed;
        self.start_pitch = note.pitch;
        self.f0_base = 440.0 * 2f32.powf((note.pitch - 69.0) / 12.0);
        let v = note.velocity.clamp(0.0, 1.0);
        self.vel = 0.08 + 0.92 * v.powf(1.5);
        self.vel_bright = 0.25 + 0.75 * v;
        self.attack_s = patch.attack;
        self.attack_coef = 1.0 - (-1.0 / (patch.attack * 0.33 * self.rate)).exp();
        self.rel_coef = (-6.907755 / (patch.release * self.rate)).exp();

        let wheel = note.wheel.clamp(0.0, 1.0);
        let pressure = note.pressure.clamp(0.0, 1.0);
        self.vib_depth = (patch.vibrato * 0.0035 + wheel * patch.mod_wheel * 0.006 + pressure * patch.aftertouch * 0.004).min(0.03);
        self.bright = (wheel * patch.mod_wheel + pressure * patch.aftertouch).clamp(0.0, 1.0);

        // Start the three layers for the patch kinds, snap levels and cutoff (first note must be exact).
        let mut seed = note.seed.wrapping_add(0x9e37_79b1);
        for i in 0..3 {
            let want = patch.layer[i].clamp(0, 6) as u8;
            seed = seed.wrapping_mul(0x85eb_ca6b).wrapping_add(0x6c62_272e);
            self.layers[i].start(want, seed);
            self.layer_gain[i] = if want == 0 { 0.0 } else { patch.level[i] };
        }
        self.cutoff_cur = self.target_cutoff(patch, wheel, pressure);
        self.svf_params = SvfParams::new(self.rate, self.cutoff_cur, 0.75);
        for i in 0..3 {
            self.layers[i].update_cutoff(self.cutoff_cur);
        }
        self.wow_phase = note.chance(51) * TAU;
        self.flutter_phase = note.chance(53) * TAU;
        self.drift_phase = note.chance(57) * TAU;
        self.drift_phase2 = note.chance(59) * TAU;
    }

    fn stop(&mut self, _note: &Note, patch: &MelloPatch) {
        if !self.active {
            return;
        }
        self.releasing = true;
        self.rel_coef = (-6.907755 / (patch.release * self.rate)).exp();
        self.rel_gain = 1.0;
    }

    fn render(&mut self, note: &Note, patch: &MelloPatch, left: &mut [f32], right: &mut [f32]) -> bool {
        if !self.active {
            return false;
        }
        let frames = left.len().min(right.len());
        let rate = self.rate;
        let inv_rate = 1.0 / rate;
        let bend_ratio = ((note.pitch - self.start_pitch) / 12.0).clamp(-4.0, 4.0).exp2();
        let wheel = note.wheel.clamp(0.0, 1.0);
        let pressure = note.pressure.clamp(0.0, 1.0);
        let bright = (wheel * patch.mod_wheel + pressure * patch.aftertouch).clamp(0.0, 1.0);
        let vib_depth = (patch.vibrato * 0.0035 + wheel * patch.mod_wheel * 0.006 + pressure * patch.aftertouch * 0.004).min(0.03);
        let lfo_inc = TAU * patch.lfo_rate * inv_rate;
        let wow_inc = TAU * 0.55 * inv_rate;
        let flutter_inc = TAU * 6.3 * inv_rate;
        let drift_inc = TAU * 0.13 * inv_rate;
        let drift_inc2 = TAU * 0.31 * inv_rate;
        let spin_tau = self.attack_s * 0.35 + 0.0015;
        let tape_scale = patch.tape;
        let wow_amt = tape_scale * patch.wow * 0.006;
        let flutter_amt = tape_scale * patch.flutter * 0.0025;
        let drift_amt = tape_scale * patch.drift * 0.004;
        let attack_coef = self.attack_coef;
        let hiss_amt = patch.hiss;
        // Presence: velocity and CC1/aftertouch open an airy high band above the tone-filter cutoff.
        let presence = (0.90 * (self.vel_bright - 0.35).max(0.0) + 0.85 * bright).min(1.4);
        let mut alive = true;

        for i in 0..frames {
            if self.releasing || self.tape_ending {
                let coef = if self.tape_ending { self.tape_rel_coef } else { self.rel_coef };
                self.rel_gain *= coef;
                if self.rel_gain < 1.0e-4 {
                    self.active = false;
                    alive = false;
                    break;
                }
            } else {
                self.env_attack += attack_coef * (1.0 - self.env_attack);
                self.tape_pos += inv_rate;
                if self.tape_pos >= TAPE_SECONDS {
                    self.tape_ending = true;
                }
            }
            self.age = self.age.wrapping_add(1);
            if self.grid == 0 {
                self.voice_grid(patch, wheel, pressure);
            }
            self.grid = (self.grid + 1) % GRID;

            self.vib_phase += lfo_inc;
            if self.vib_phase > TAU {
                self.vib_phase -= TAU;
            }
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
            let age_s = self.age as f32 * inv_rate;
            let spin = 1.0 - 0.10 * (-age_s / spin_tau).exp();
            let wow = self.wow_phase.sin();
            let flutter = self.flutter_phase.sin();
            let drift = 0.6 * self.drift_phase.sin() + 0.4 * self.drift_phase2.sin();
            let tape_mod = 1.0 + wow_amt * wow + flutter_amt * flutter + drift_amt * drift;
            let vib = 1.0 + vib_depth * self.vib_phase.sin();
            let f0 = self.f0_base * bend_ratio * spin * tape_mod * vib;

            let mut sl = 0.0f32;
            let mut sr = 0.0f32;
            for k in 0..3 {
                let g = self.layer_gain[k];
                if g > 1.0e-5 {
                    let x = self.layers[k].render(f0, self.vel_bright, bright);
                    let pan = LAYER_PAN[k] * 0.40;
                    sl += x * g * (1.0 - pan);
                    sr += x * g * (1.0 + pan);
                }
            }
            // Voice tone filter (ZDF SVF, modulation-safe) plus an air/presence lift above 1.8 kHz that
            // follows velocity and CC1/aftertouch.
            let ol = self.svf_l.process_with(sl, &self.svf_params).low;
            let or = self.svf_r.process_with(sr, &self.svf_params).low;
            let hl = self.pres_l.process_with(sl, &self.pres_params).high;
            let hr = self.pres_r.process_with(sr, &self.pres_params).high;
            sl = ol + hl * presence;
            sr = or + hr * presence;
            // Tape hiss runs only while this note's tape is moving.
            if hiss_amt > 1.0e-4 {
                let n = self.hiss.sample();
                self.hiss_lp += self.hiss_coef * (n - self.hiss_lp);
                let h = self.hiss_lp * hiss_amt * 0.05 * (0.5 + 0.5 * self.env_attack) * self.rel_gain;
                sl += h;
                sr += h;
            }
            let env = self.env_attack * self.rel_gain;
            left[i] += sl * env * self.vel * 0.68;
            right[i] += sr * env * self.vel * 0.68;
        }
        alive
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Instrument

/// What this instrument needs to stand at the suite's level (`aq_suite::finish`).
const TRIM_DB: f32 = -1.0;

pub struct MelloDsp {
    /// The suite's last stage.
    finish: aq_suite::finish::Finish,
    player: Player<MelloVoice>,
    target: MelloPatch,
    patch: MelloPatch,
    primed: bool,
    cur: MelloCtl,
    cabinet: ResonatorBank,
    tilt_l: TiltEq,
    tilt_r: TiltEq,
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
    delay_samples_cur: f32,
    delay_smooth: f32,
}

impl MelloDsp {
    fn apply_ctl(&mut self) {
        let c = self.cur;
        self.tilt_l.set(800.0, c.tilt_db);
        self.tilt_r.set(800.0, c.tilt_db);
        self.chorus.set(0.48, 11.0, 3.5, c.chorus_mix, 0.0);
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
        let want = MelloCtl::target(&target);
        self.cur.glide(&want, self.alpha_slow);
        self.delay_samples_cur += (self.delay_samples - self.delay_samples_cur) * self.delay_smooth;
        self.apply_ctl();
    }
}

impl AqSynth for MelloDsp {
    type Voice = MelloVoice;
    type Picture = ();

    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1000.0 { rate } else { 48_000.0 };
        let starts: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        let patch = MelloPatch::from_steps(&starts);
        let cur = MelloCtl::target(&patch);
        let mut dsp = MelloDsp {
            finish: aq_suite::finish::Finish::new(rate, TRIM_DB),
            player: Player::new(rate, 32),
            target: patch,
            patch,
            primed: false,
            cur,
            cabinet: ResonatorBank::new(rate, &[(220.0, 6.0, 0.5), (480.0, 7.0, 0.35), (1100.0, 8.0, 0.2)]),
            tilt_l: TiltEq::new(rate, 800.0, 0.0),
            tilt_r: TiltEq::new(rate, 800.0, 0.0),
            chorus: Chorus::new(rate),
            delay_l: DelayLine::from_ms(rate, 420.0),
            delay_r: DelayLine::from_ms(rate, 420.0),
            reverb: Fdn8::new(rate, 2.4, 52.0, 4200.0, 0.40),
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
            delay_samples_cur: 0.34 * rate,
            delay_smooth: 1.0 - (-(GRID as f32) / (0.05 * rate)).exp(),
        };
        dsp.apply_ctl();
        dsp
    }

    fn reset(&mut self) {
        self.finish.reset();
        self.player.reset();
        self.cabinet.reset();
        self.tilt_l.reset();
        self.tilt_r.reset();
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
        self.cur = MelloCtl::target(&self.target);
        self.delay_samples_cur = self.delay_samples;
        self.apply_ctl();
    }

    fn set(&mut self, steps: &[i32], _song: &Song) {
        let target = MelloPatch::from_steps(steps);
        if !self.primed {
            self.patch = target;
            self.target = target;
            self.cur = MelloCtl::target(&target);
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

    fn player(&mut self) -> (&mut Player<Self::Voice>, &MelloPatch) {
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

            // 1. Tape-box body resonances.
            let bd = self.cur.body;
            if bd > 1.0e-5 {
                let b = self.cabinet.process(0.5 * (l + r));
                l += b * bd * 0.6;
                r += b * bd * 0.6;
            } else {
                let _ = self.cabinet.process(0.0);
            }

            // 2. Global tone tilt.
            l = self.tilt_l.process(l);
            r = self.tilt_r.process(r);

            // 3. Stereo width (mid/side); width 0 is exact mono.
            let w = self.cur.width;
            let mid = 0.5 * (l + r);
            let side = 0.5 * (l - r) * w;
            l = mid + side;
            r = mid - side;

            // 4. Stereo chorus.
            let (cl, cr) = self.chorus.process_stereo(l, r);
            l = cl;
            r = cr;

            // 5. Cross-feedback stereo delay.
            let ds = self.delay_samples_cur;
            let tl = self.delay_l.read_linear(ds);
            let tr = self.delay_r.read_linear(ds);
            let fb = self.cur.delay_fb;
            self.delay_l.write(l + fb * tr);
            self.delay_r.write(r + fb * tl);
            let dm = self.cur.delay_mix;
            l += tl * dm;
            r += tr * dm;

            // 6. Early reflections plus FDN hall.
            let space = self.cur.space;
            if space > 1.0e-5 {
                let mono = 0.5 * (l + r);
                let (el, er) = self.room.process_stereo(mono);
                let eg = space * 0.24;
                l += el * eg;
                r += er * eg;
                let (wl, wr) = self.reverb.process_stereo(l, r);
                let wg = space * self.cur.reverb * 1.3;
                l += wl * wg;
                r += wr * wg;
            } else {
                let _ = self.room.process_stereo(0.0);
                let _ = self.reverb.process_stereo(0.0, 0.0);
            }

            // 7. Tape saturation, compression, output gain and safety ceiling.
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
// Plugin metadata

pub struct Plugin;
impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-mello";
    const VST3_ID: [u8; 16] = [0xbd, 0x87, 0x1d, 0xff, 0x23, 0xaf, 0xa0, 0xda, 0xf7, 0xad, 0xe7, 0xb1, 0x13, 0x9f, 0xdb, 0x00];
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
    type Dsp = MelloDsp;
}

// ---------------------------------------------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;
    use aq_dsp::testutil::dominant_frequency_in_band;
    use aq_suite::audit::{high_band_db, null_db, rms, Stereo};
    use aq_suite::bench::{chord, render_instrument, TimedMidi};
    use aq_suite::core::MidiMsg;
    use aq_suite::gate1::{InstProfile, audit_instrument};
    use aq_suite::presets::resolve_params;
    use aq_ui::{AqBinding, AqPresetBank, AqTarget};

    const PROFILE: InstProfile = InstProfile {
        pitched: true,
        max_peak: 1.0,
        tail_s: 8.0,
        presets: (25, 40),
        min_rms: 0.002,
        latency_48k: 0,
    };

    fn base() -> Vec<i32> {
        PARAMS.iter().map(|p| p.start).collect()
    }

    fn steps_with(changes: &[(&str, &str)]) -> Vec<i32> {
        let mut steps = base();
        for (id, text) in changes {
            let k = PARAMS.iter().position(|p| p.id == *id).unwrap_or_else(|| panic!("missing param {id}"));
            steps[k] = PARAMS[k].parse(text).unwrap_or_else(|| panic!("{id} cannot be {text}"));
        }
        steps
    }

    fn render(steps: &[i32], key: u8, velocity: f32, hold: f32, total: f32) -> Stereo {
        let ev = chord(&[key], velocity, 0, (48_000.0 * hold) as usize);
        render_instrument::<MelloDsp>(48_000.0, &PARAMS, steps, (48_000.0 * total) as usize, 128, &ev)
    }

    fn solo_layer(kind: &str) -> Vec<i32> {
        steps_with(&[
            ("layer1", kind),
            ("level1", "100"),
            ("layer2", "Off"),
            ("level2", "0"),
            ("layer3", "Off"),
            ("level3", "0"),
            ("cutoff", "12000"),
            ("tone", "0"),
            ("space", "0"),
            ("reverb", "0"),
            ("chorus", "0"),
            ("delay", "0"),
            ("drive", "0"),
            ("comp", "0"),
            ("tape", "0"),
            ("body", "0"),
            ("hiss", "0"),
        ])
    }

    #[test]
    fn spec_declaration_is_valid_and_metadata_matches_the_catalog() {
        AQ.validate().expect("AQ Mello spec is valid");
        assert_eq!(AQ.name, "AQ Mello");
        assert_eq!(AQ.short, "Mello");
        assert_eq!(AQ.category, "Keys");
        assert_eq!(AQ.family, aq_ui::Family::Mello);
        assert_eq!(AQ.size, aq_ui::SizeClass::Instrument);
        assert!(AQ.keyboard);
        assert!(AQ.macros.len() >= 4 && AQ.macros.len() <= 8);
        assert!(AQ.tabs.len() >= 2);
        assert_eq!(AQ.power_param, Some("bypass"));
        assert_eq!(Plugin::CLAP_ID, "com.aquila.studio.aq-mello");
        assert_eq!(PRESETS.len(), 28, "catalog requires at least 24 factory presets");
        let _ = AqBinding::new(&AQ, aq_ui::AqPresetBank::from_entries(&AQ, PRESETS));
    }

    #[test]
    fn gate1_mello_passes_the_shared_instrument_audit() {
        let report = audit_instrument::<MelloDsp>("AQ Mello", &PARAMS, PRESETS, &PROFILE);
        assert_eq!(report.preset_count, 28);
        assert!(report.note_rms >= PROFILE.min_rms, "note rms {}", report.note_rms);
        assert!(report.bend > 1.07, "pitch bend ratio {}", report.bend);
        assert!(report.sustain_gain > 1.15, "sustain gain {}", report.sustain_gain);
        assert_eq!(report.latency_48k, 0);
    }

    #[test]
    fn presets_are_complete_distinct_and_audible() {
        let presets = resolve_params(&PARAMS, PRESETS);
        assert_eq!(presets.len(), 28);
        let ev = chord(&[60, 64, 67], 0.85, 0, 2400);
        let raw = render_instrument::<MelloDsp>(48_000.0, &PARAMS, &base(), 9600, 128, &ev);
        let renders: Vec<Stereo> = presets
            .iter()
            .map(|p| render_instrument::<MelloDsp>(48_000.0, &PARAMS, &p.steps, 9600, 128, &ev))
            .collect();
        for (k, p) in presets.iter().enumerate() {
            assert!(rms(&renders[k].l) > 0.001, "preset {:?} is silent", p.name);
            assert!(renders[k].peak() < 5.0, "preset {:?} peaks at {:.2}", p.name, renders[k].peak());
            assert_ne!(p.steps, base(), "preset {:?} equals the default parameter state", p.name);
            let diff_default = null_db(&renders[k].l, &raw.l).max(null_db(&renders[k].r, &raw.r));
            assert!(diff_default > -26.0, "preset {:?} is indistinguishable from the default sound ({diff_default:.1} dB)", p.name);
        }
        for a in 0..presets.len() {
            for b in (a + 1)..presets.len() {
                let diff = null_db(&renders[a].l, &renders[b].l).max(null_db(&renders[a].r, &renders[b].r));
                assert!(diff > -18.0, "presets {:?} and {:?} are too similar ({diff:.1} dB)", presets[a].name, presets[b].name);
            }
        }
    }

    #[test]
    fn six_sources_are_all_selectable_audible_and_distinct() {
        let rate = 48_000.0;
        let kinds = ["Flute", "Strings", "Choir", "Brass", "Cello", "Organ"];
        let renders: Vec<Stereo> = kinds.iter().map(|k| render(&solo_layer(k), 60, 0.85, 0.6, 0.7)).collect();
        for (k, out) in kinds.iter().zip(&renders) {
            let r = rms(&out.l[2400..28_800]);
            assert!(r > 0.004, "layer {k} is too quiet: rms {r:.5}");
            assert!(out.peak() < 2.0, "layer {k} peak {:.2}", out.peak());
        }
        for a in 0..renders.len() {
            for b in (a + 1)..renders.len() {
                let d = null_db(&renders[a].l, &renders[b].l).max(null_db(&renders[a].r, &renders[b].r));
                assert!(d > -14.0, "layers {} and {} are too similar ({d:.1} dB)", kinds[a], kinds[b]);
            }
        }
        // Timbre families are measurably different: brass is brighter than cello; organ has more upper harmonics
        // than the nearly sinusoidal flute; choir shows a formant peak around 730-1090 Hz.
        let brass_c = high_band_db(&renders[3].l[4800..28_800], rate, 1500.0);
        let cello_c = high_band_db(&renders[4].l[4800..28_800], rate, 1500.0);
        assert!(brass_c > cello_c + 3.0, "brass should be brighter than cello: {brass_c:.2} vs {cello_c:.2} dB");
        let f3 = 3.0 * 261.6256;
        let organ3 = aq_suite::audit::level_at(&renders[5].l[4800..28_800], f3, rate);
        let flute3 = aq_suite::audit::level_at(&renders[0].l[4800..28_800], f3, rate);
        assert!(organ3 > flute3 * 2.0, "organ drawbars must be richer than the flute: 3rd harmonic {organ3:.4} vs {flute3:.4}");
        let organ_hi = high_band_db(&renders[5].l[4800..28_800], rate, 800.0);
        let flute_hi = high_band_db(&renders[0].l[4800..28_800], rate, 800.0);
        assert!(organ_hi > flute_hi + 2.0, "organ {organ_hi:.2} dB vs flute {flute_hi:.2} dB above 800 Hz");
        let choir = &renders[2].l[4800..28_800];
        let f1 = aq_suite::audit::level_at(choir, 730.0, rate) + aq_suite::audit::level_at(choir, 1090.0, rate);
        let mid = aq_suite::audit::level_at(choir, 1600.0, rate) + aq_suite::audit::level_at(choir, 2200.0, rate);
        assert!(f1 > mid, "choir formants should favour the vowel region: {f1:.4} vs {mid:.4}");
        // solo layer at -60 dB via the level knob; blending three layers adds energy.
        let soft = render(&steps_with(&[("layer1", "Strings"), ("level1", "20"), ("layer2", "Off"), ("level2", "0"), ("layer3", "Off"), ("level3", "0"), ("cutoff", "12000"), ("space", "0"), ("chorus", "0"), ("reverb", "0"), ("comp", "0"), ("drive", "0")]), 60, 0.85, 0.6, 0.7);
        let loud = render(&steps_with(&[("layer1", "Strings"), ("level1", "100"), ("layer2", "Off"), ("level2", "0"), ("layer3", "Off"), ("level3", "0"), ("cutoff", "12000"), ("space", "0"), ("chorus", "0"), ("reverb", "0"), ("comp", "0"), ("drive", "0")]), 60, 0.85, 0.6, 0.7);
        assert!(rms(&loud.l[2400..28_800]) > rms(&soft.l[2400..28_800]) * 3.0, "layer level must control its gain");
        let only_l1 = render(&steps_with(&[("layer2", "Off"), ("level2", "0"), ("layer3", "Off"), ("level3", "0")]), 60, 0.85, 0.6, 0.7);
        let blend = render(&base(), 60, 0.85, 0.6, 0.7);
        assert!(rms(&blend.l[2400..28_800]) > rms(&only_l1.l[2400..28_800]) * 1.05, "blended layers 2 and 3 should add energy");
        // Velocity drives level and brightness.
        let soft_v = render(&base(), 60, 0.25, 0.6, 0.7);
        let hard_v = render(&base(), 60, 0.95, 0.6, 0.7);
        assert!(rms(&hard_v.l[2400..28_800]) > rms(&soft_v.l[2400..28_800]) * 2.0, "velocity must drive level");
        let sb = high_band_db(&soft_v.l[2400..28_800], rate, 1800.0);
        let hb = high_band_db(&hard_v.l[2400..28_800], rate, 1800.0);
        assert!(hb > sb + 0.8, "hard velocity should be brighter: {sb:.2} vs {hb:.2} dB");
    }

    #[test]
    fn tape_travel_stops_every_note_after_eight_seconds() {
        let rate = 48_000.0;
        let steps = steps_with(&[
            ("layer1", "Flute"), ("level1", "100"), ("layer2", "Off"), ("level2", "0"), ("layer3", "Off"),
            ("level3", "0"), ("attack", "10 ms"), ("release", "200 ms"), ("cutoff", "12000"), ("space", "0"),
            ("reverb", "0"), ("chorus", "0"), ("delay", "0"), ("drive", "0"), ("comp", "0"), ("tape", "0"),
            ("vibrato", "0"), ("mod_wheel", "0"),
        ]);
        let total = 8.9;
        let out = render(&steps, 60, 0.85, total, total);
        let win = |a: f32, b: f32| -> f64 { rms(&out.l[(a * rate) as usize..(b * rate) as usize]) };
        let before = win(6.4, 7.6);
        let after = win(8.45, 8.9);
        assert!(before > 0.01, "the tape should still sound at 6.4-7.6 s: {before:.5}");
        assert!(after < 5e-5, "the tape must stop after 8 s: {after:.7}");

        // A second note-on restarts the tape from zero.
        let ev = [
            TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.85 } },
            TimedMidi { frame: (rate * 8.8) as usize, msg: MidiMsg::NoteOff { key: 60 } },
            TimedMidi { frame: (rate * 9.0) as usize, msg: MidiMsg::NoteOn { key: 60, velocity: 0.85 } },
        ];
        let out2 = render_instrument::<MelloDsp>(rate, &PARAMS, &steps, (rate * 10.0) as usize, 128, &ev);
        let restart = rms(&out2.l[(9.5 * rate) as usize..(10.0 * rate) as usize]);
        assert!(restart > 0.01, "a fresh key press must restart the tape: {restart:.5}");
    }

    #[test]
    fn wow_flutter_and_drift_modulate_tape_speed() {
        let rate = 48_000.0;
        let tape = |extra: &[(&str, &str)]| -> Vec<i32> {
            let mut c = vec![
                ("layer1", "Flute"),
                ("level1", "100"),
                ("layer2", "Off"),
                ("level2", "0"),
                ("layer3", "Off"),
                ("level3", "0"),
                ("attack", "10 ms"),
                ("cutoff", "12000"),
                ("space", "0"),
                ("reverb", "0"),
                ("chorus", "0"),
                ("delay", "0"),
                ("drive", "0"),
                ("comp", "0"),
                ("body", "0"),
                ("hiss", "0"),
                ("vibrato", "0"),
                ("mod_wheel", "0"),
                ("aftertouch", "0"),
                ("flutter", "0"),
                ("drift", "0"),
                ("wow", "0"),
                ("tape", "0"),
            ];
            c.extend_from_slice(extra);
            steps_with(&c)
        };
        let total = 4.0;
        let frames = (rate * total) as usize;
        let steady = render(&tape(&[]), 60, 0.85, total, total);
        let wowed = render(&tape(&[("tape", "100"), ("wow", "100")]), 60, 0.85, total, total);
        let fluttered = render(&tape(&[("tape", "100"), ("flutter", "100")]), 60, 0.85, total, total);
        let drifted = render(&tape(&[("tape", "100"), ("drift", "100")]), 60, 0.85, total, total);
        assert_eq!(steady.l.len(), frames);
        let pitch_windows = |o: &Stereo| -> (f32, f32) {
            let mut lo = f32::MAX;
            let mut hi = 0.0f32;
            for w in 0..4 {
                let a = (0.15 + w as f32 * 0.9) * rate;
                let b = a + 0.85 * rate;
                let f = dominant_frequency_in_band(&o.l[a as usize..b as usize], rate, 220.0, 310.0);
                lo = lo.min(f);
                hi = hi.max(f);
            }
            (lo, hi)
        };
        let (slo, shi) = pitch_windows(&steady);
        let (wlo, whi) = pitch_windows(&wowed);
        eprintln!("tape steady {slo:.2}-{shi:.2} Hz, wow {wlo:.2}-{whi:.2} Hz");
        assert!(shi - slo < 0.6, "steady tape pitch should hold: {slo:.2}-{shi:.2} Hz");
        assert!(whi - wlo > 1.2, "wow must move the pitch audibly: {wlo:.2}-{whi:.2} Hz");
        for (name, out) in [("flutter", &fluttered), ("drift", &drifted)] {
            let d = null_db(&out.l, &steady.l).max(null_db(&out.r, &steady.r));
            assert!(d > -28.0, "{name} must change the tape sound ({d:.1} dB)");
        }
    }

    #[test]
    fn tone_filter_and_tone_control_shape_the_spectrum() {
        let rate = 48_000.0;
        let dark = render(&solo_layer("Strings").iter().copied().map(|v| v).collect::<Vec<_>>(), 60, 0.85, 0.6, 0.7);
        let mut low_cut = solo_layer("Strings");
        low_cut[P_CUTOFF] = PARAMS[P_CUTOFF].parse("500").unwrap();
        let cut = render(&low_cut, 60, 0.85, 0.6, 0.7);
        let d = high_band_db(&dark.l[4800..28_800], rate, 1500.0);
        let c = high_band_db(&cut.l[4800..28_800], rate, 1500.0);
        assert!(d > c + 5.0, "cutoff must act as a real low-pass: 12000 Hz {d:.2} dB vs 500 Hz {c:.2} dB");
        let dark_tone = render(&steps_with(&[("tone", "-100")]), 60, 0.85, 0.6, 0.7);
        let bright_tone = render(&steps_with(&[("tone", "100")]), 60, 0.85, 0.6, 0.7);
        let dt = high_band_db(&dark_tone.l[4800..28_800], rate, 1500.0);
        let bt = high_band_db(&bright_tone.l[4800..28_800], rate, 1500.0);
        assert!(bt > dt + 3.0, "tone tilt: dark {dt:.2} dB vs bright {bt:.2} dB");

        // Width, room/hall and body are real.
        let mono = render(&steps_with(&[("width", "0"), ("chorus", "0"), ("space", "0"), ("delay", "0")]), 60, 0.85, 0.6, 0.7);
        let side_peak = mono.l.iter().zip(&mono.r).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
        assert!(side_peak < 1e-6, "width 0 must be mono, side peak {side_peak}");
        let dry = render(&steps_with(&[("space", "0")]), 60, 0.85, 0.35, 1.3);
        let hall = render(&steps_with(&[("space", "100"), ("reverb", "100")]), 60, 0.85, 0.35, 1.3);
        let tail = 48_000..60_000;
        assert!(rms(&hall.l[tail.clone()]) > rms(&dry.l[tail]) * 1.5, "hall must ring after release");
        let no_body = render(&steps_with(&[("body", "0")]), 60, 0.85, 0.6, 0.7);
        let body = render(&steps_with(&[("body", "100")]), 60, 0.85, 0.6, 0.7);
        assert!(null_db(&body.l, &no_body.l) > -30.0, "body resonances must be audible");
    }

    #[test]
    fn wheel_vibrato_and_aftertouch_are_audible() {
        let rate = 48_000.0;
        let ev0 = [TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.85 } }];
        let mut ev1 = vec![ev0[0]];
        ev1.push(TimedMidi { frame: 400, msg: MidiMsg::Control { cc: 1, value: 1.0 } });
        let a = render_instrument::<MelloDsp>(rate, &PARAMS, &base(), 28_800, 128, &ev0);
        let b = render_instrument::<MelloDsp>(rate, &PARAMS, &base(), 28_800, 128, &ev1);
        assert!(null_db(&a.l, &b.l).max(null_db(&a.r, &b.r)) > -25.0, "CC1 must be audible");
        let b_hi = high_band_db(&b.l[4800..28_800], rate, 1800.0);
        let a_hi = high_band_db(&a.l[4800..28_800], rate, 1800.0);
        assert!(b_hi > a_hi + 0.8, "CC1 should open the tone: {a_hi:.2} -> {b_hi:.2} dB");
        let wheel0 = render_instrument::<MelloDsp>(rate, &PARAMS, &steps_with(&[("mod_wheel", "0")]), 28_800, 128, &ev1);
        let wheel100 = render_instrument::<MelloDsp>(rate, &PARAMS, &steps_with(&[("mod_wheel", "100")]), 28_800, 128, &ev1);
        assert!(null_db(&wheel0.l, &wheel100.l) > -25.0, "Mod Wheel depth must change the CC1 response");
        let vib0 = render(&steps_with(&[("vibrato", "0")]), 60, 0.8, 0.6, 0.7);
        let vib100 = render(&steps_with(&[("vibrato", "100")]), 60, 0.8, 0.6, 0.7);
        assert!(null_db(&vib0.l, &vib100.l) > -25.0, "vibrato must change the pitch");

        // Aftertouch via the real Player channel-pressure event.
        let render_pressure = |pressure: f32| -> Stereo {
            let steps = steps_with(&[("aftertouch", "100")]);
            let mut dsp = MelloDsp::new(rate);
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
    fn effects_and_release_are_real_and_sixteen_notes_stay_bounded() {
        let rate = 48_000.0;
        let base_out = render(&base(), 60, 0.85, 0.7, 0.9);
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
        let short = render(&steps_with(&[("release", "30 ms")]), 60, 0.85, 0.15, 1.0);
        let long = render(&steps_with(&[("release", "2500 ms")]), 60, 0.85, 0.15, 1.0);
        let win = 4800 * 4..4800 * 8;
        assert!(rms(&long.l[win.clone()]) > rms(&short.l[win]) * 4.0, "release must change the tail");
        let fast_attack = render(&steps_with(&[("attack", "5 ms")]), 60, 0.85, 0.6, 0.7);
        let slow_attack = render(&steps_with(&[("attack", "1500 ms")]), 60, 0.85, 0.6, 0.7);
        assert!(rms(&slow_attack.l[..2400]) < rms(&fast_attack.l[..2400]), "attack must soften the onset");

        let keys: Vec<u8> = (48..64).collect();
        let ev = chord(&keys, 1.0, 0, 4800);
        let out = render_instrument::<MelloDsp>(rate, &PARAMS, &base(), 307_200, 128, &ev);
        let pk = out.peak();
        let one = render(&base(), 60, 0.8, 0.35, 0.5);
        eprintln!("16-note chord peak {pk:.3}; single C4 peak {:.3}, rms {:.4}", one.peak(), rms(&one.l[..16_800]));
        assert!(pk < 4.5, "16-note chord peak {pk:.2} should stay well below the safe limit");
        let tail = 249_600..307_200;
        assert!(rms(&out.l[tail.clone()]) < 1e-4, "tail after 5.2 s should be silent, rms {:.6}", rms(&out.l[tail]));
    }

    #[test]
    fn every_parameter_changes_the_sound_in_its_own_scenario() {
        let rate = 48_000.0;
        let plain = vec![TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.85 } }];
        let mut wheeled = plain.clone();
        wheeled.push(TimedMidi { frame: 300, msg: MidiMsg::Control { cc: 1, value: 1.0 } });
        let releaser = chord(&[60], 0.85, 0, 9600);
        let render_ev = |steps: &[i32], ev: &[TimedMidi]| render_instrument::<MelloDsp>(rate, &PARAMS, steps, 28_800, 128, ev);

        // Special scenarios where the parameter only acts on a non-default state.
        let tapey = steps_with(&[("tape", "100"), ("wow", "100"), ("flutter", "100"), ("drift", "100")]);
        let vibey = steps_with(&[("vibrato", "100"), ("tape", "0")]);
        let base_plain = render_ev(&base(), &plain);
        let base_wheel = render_ev(&base(), &wheeled);
        let base_rel = render_ev(&base(), &releaser);
        let base_tapey = render_ev(&tapey, &plain);
        let base_vibey = render_ev(&vibey, &plain);

        for (k, param) in PARAMS.iter().enumerate() {
            if k == 0 || k == P_AFTERTOUCH {
                continue;
            }
            let (lo, hi) = match param.scale {
                Scale::Even { steps, .. } => (0, steps),
                Scale::Ratio { .. } => (0, 600),
                Scale::Names(n) => (0, n.len() as i32 - 1),
            };
            let probe = if param.start == lo { hi } else { lo };
            let (scenario, baseline): (Vec<i32>, &Stereo) = if k == P_MOD_WHEEL {
                (base(), &base_wheel)
            } else if k == P_RELEASE {
                (base(), &base_rel)
            } else if matches!(k, P_WOW | P_FLUTTER | P_DRIFT | P_TAPE) {
                (tapey.clone(), &base_tapey)
            } else if matches!(k, P_VIBRATO | P_LFO_RATE) {
                (vibey.clone(), &base_vibey)
            } else {
                (base(), &base_plain)
            };
            let mut steps = scenario;
            steps[k] = probe;
            let ev: &[TimedMidi] = if k == P_MOD_WHEEL {
                &wheeled
            } else if k == P_RELEASE {
                &releaser
            } else {
                &plain
            };
            let out = render_ev(&steps, ev);
            let d = null_db(&out.l, &baseline.l).max(null_db(&out.r, &baseline.r));
            assert!(d > -40.0, "parameter {} ({:?}) at step {probe} is inaudible: {d:.1} dB", param.id, param.name);
        }
    }

    #[test]
    fn switching_presets_while_a_chord_rings_stays_smooth_and_finite() {
        let rate = 48_000.0;
        let presets = resolve_params(&PARAMS, PRESETS);
        let (a, b) = (&presets[0].steps, &presets[6].steps); // Golden Tape -> Organ Lo-Fi
        let frames = 72_000usize;
        let switch = 24_000usize;
        let mut dsp = MelloDsp::new(rate);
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
        let reference = render_instrument::<MelloDsp>(rate, &PARAMS, &base(), frames, 64, &ev);
        for block in [1usize, 7, 137, 2048] {
            let out = render_instrument::<MelloDsp>(rate, &PARAMS, &base(), frames, block, &ev);
            let d = null_db(&out.l, &reference.l).max(null_db(&out.r, &reference.r));
            assert!(d < -90.0, "block {block} changes the mello by {d:.1} dB");
        }
        let mut dsp = MelloDsp::new(rate);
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
        assert!(pk < 1e-6, "reset must silence the mello, residual {pk:.7}");
    }

    #[test]
    fn screenshots_when_requested() {
        let Ok(dir) = std::env::var("AQ_SHOT_DIR") else { return; };
        let dir = std::path::Path::new(&dir).join("aq-mello");
        let issues = aq_suite::shots::shots_inst::<Plugin>(&dir);
        assert!(issues.is_empty(), "layout issues: {issues:#?}");
        // Extra captures of the Mod and FX tabs (layout audit of every tab, not only the default Edit page).
        let binding = AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS));
        let _ = binding.editor.apply_preset(0);
        let (w, h) = AQ.size.dims();
        let mut canvas = os_ui::Canvas::new(w, h, 1.0).expect("canvas");
        let model = binding.model();
        let _ = binding.editor.render_view(&mut canvas, &model);
        for (tab, name) in [(1usize, "tab-play"), (2usize, "tab-fx")] {
            assert!(binding.editor.click_target(&AqTarget::Tab(tab)), "tab {tab} clickable");
            let _ = binding.editor.render_view(&mut canvas, &model);
            let tab_issues = binding.editor.render_issues();
            assert!(tab_issues.is_empty(), "{name} layout issues: {tab_issues:#?}");
            canvas.pixmap.save_png(dir.join(format!("aq-mello-{name}-1x.png"))).expect("save tab screenshot");
        }
    }

    #[test]
    fn the_picture_moves_what_it_shows() { aq_suite::picture::proof::<Plugin>(grips); }

    #[test]
    fn a_press_beside_a_name_takes_the_next_sound() {
        let many = LAYER_NAMES.len() as i32;
        for k in 0..3 {
            let now = PARAMS.iter().find(|p| p.id == LAYERS[k].0).unwrap().start;
            let beside = |right: bool| aq_suite::picture::pressed::<Plugin>(act, &[], |r| { let q = lane(r, k).who; (if right { q.right() - 8.0 } else { q.x + 8.0 }, q.cy()) }).0;
            assert_eq!(beside(true), [(LAYERS[k].0, (now + 1) % many)]);
            assert_eq!(beside(false), [(LAYERS[k].0, (now + many - 1) % many)]);
        }
    }

    #[test]
    fn every_tab_is_one_clean_row() { aq_suite::picture::every_tab::<Plugin>(); }
}
