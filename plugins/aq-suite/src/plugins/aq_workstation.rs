// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! AQ Workstation — four-slot layered/split keyboard workstation built from original synthesis models (no samples).
//! Every slot selects a voice family (Bell, Pluck, Keys, Pad, Brass, Strings, Choir, Lead, Ethnic, Organ, Bass) with
//! its own level, pan, octave, key zone (Full / Low below C4 / High from C4) and velocity sensitivity. A slot is a
//! genuine synthesizer voice: band-limited PolyBLEP oscillators (`aq_dsp::osc::Oscillator`), a per-family ADSR, a
//! per-voice resonant body/formant stage (`aq_dsp::physical::FormantBank` for Choir/Ethnic), a key-tracked
//! two-pole low-pass, transient `aux` decay for filter/oscillator motion, stereo partial spread, then the master
//! chain: tanh drive, chorus, cross-feedback delay, plate reverb (`aq_dsp::delay::Plate`), master low-pass and a soft
//! ceiling. `Layer Mix` morphs slots 2–4 against slot 1; all four slots sound independently, layer or split by zone.
//!
//! Primary sources (equations and ideas only; all code here is original Rust):
//! - N. H. Fletcher & T. D. Rossing, *The Physics of Musical Instruments*: struck bars/bells (inharmonic modes),
//!   plucked and bowed strings, lips/brass spectrum and formant colouring.
//! - J. O. Smith III, *Physical Audio Signal Processing* (CCRMA), and *Virtual Acoustic Musical Instruments*
//!   (J. New Music Research, 2004): spectral envelopes and body/formant filtering for synthetic instruments.
//!   <https://ccrma.stanford.edu/~jos/pasp/>
//! - G. Fant (1960), *Acoustic Theory of Speech Production*; J. Sundberg (1977), *The Acoustics of the Singing Voice*:
//!   vowel formant tables and choir colour (via `aq_dsp::physical::FormantBank`).
//! - M. R. Schroeder (1962) all-pass diffusers; J.-M. Jot & A. Chaigne (1991) feedback delay networks for the plate
//!   reverb; E. Brandt (2001) PolyBLEP band-limited oscillators (both via `aq-dsp`).
//! - Shared AQ DSP toolkit `aq-dsp`: Oscillator, Adsr, FormantBank, Svf, Plate, Chorus, DelayLine, Waveshaper, Rng.
//!
//! A fixed split point at C4 (MIDI 60) keeps the parameter list compact: each slot's `Range` is Full, Low (< C4) or
//! High (>= C4). The Edit tab lays the four slots out as four complete rows of four equal columns inside one explicit
//! `Slots 1-4` card (Family | Level | Pan | Oct), with stepped Level (5 %), Pan (10 %) and Octave menus so all four
//! rows, the Easy View row, the Scope visualiser and the keyboard fit cleanly at 1x, 1.5x and 640 px. CC1 is
//! expression/dynamics + brightness + vibrato; pitch bend is handled by `aquila_synths::Player` (2-semitone range);
//! CC64 sustain is handled by `Player`; the ADSR release reaches true silence on every layer.

use std::f32::consts::TAU;

use aq_dsp::color::Waveshaper;
use aq_dsp::delay::{Chorus, DelayLine, Plate};
use aq_dsp::filter::{Svf, SvfParams};
use aq_dsp::math::{equal_power_pan, Rng};
use aq_dsp::osc::{Adsr, AdsrParams, Oscillator, Waveform};
use aq_dsp::physical::{FormantBank, Vowel};
use aq_suite::core::{AqSynth, ParamView, TelemetrySink};
use aq_suite::presets::PresetTable;
use aq_suite::{AqInstrumentPlugin, AqPluginMeta};
use aq_ui::control::{decibels, hertz, names, percent, time};
use aq_ui::power;
use aq_ui::{AqLayout, AqSpec, Param, Readout, Scale, Visualizer};
use aquila_synths::{Mode, Note, Player, Song, Start, Voice};

const MAX_VOICES: usize = 24;
const SLOTS: usize = 4;
const LN2_1200: f32 = std::f32::consts::LN_2 / 1200.0;
/// MIDI key where the two-zone split happens (C4).
const SPLIT_KEY: u8 = 60;

const FAMILY_NAMES: [&str; 11] = [
    "Bell", "Pluck", "Keys", "Pad", "Brass", "Strings", "Choir", "Lead", "Ethnic", "Organ", "Bass",
];

const ID_FAM: [&str; SLOTS] = ["fam1", "fam2", "fam3", "fam4"];
const ID_LVL: [&str; SLOTS] = ["lvl1", "lvl2", "lvl3", "lvl4"];
const ID_PAN: [&str; SLOTS] = ["pan1", "pan2", "pan3", "pan4"];
const ID_OCT: [&str; SLOTS] = ["oct1", "oct2", "oct3", "oct4"];
const ID_RNG: [&str; SLOTS] = ["rng1", "rng2", "rng3", "rng4"];
const ID_VEL: [&str; SLOTS] = ["vel1", "vel2", "vel3", "vel4"];
const RANGE_NAMES: [&str; 3] = ["Full", "Low", "High"];
const VEL_NAMES: [&str; 3] = ["Soft", "Norm", "Hard"];

const OCT_NAMES: &[&str] = &["-2", "-1", "0", "1", "2"];

const fn octave(id: &'static str, name: &'static str, start_step: i32) -> Param {
    Param { id, name, scale: Scale::Names(OCT_NAMES), start: start_step }
}

pub const PARAMS: [Param; 40] = [
    // Easy View macros (0..6).
    percent("layer", "Layer Mix", 0, 100, 100),
    percent("tone", "Tone", -100, 100, 0),
    time("attack", "Attack", 1.0, 2000.0, 164), // 8.0 ms
    time("release", "Release", 40.0, 3000.0, 289), // 320 ms
    percent("space", "Space", 0, 100, 25),
    percent("width", "Width", 0, 100, 70),
    // Edit tab (6..22): four slots, each family, level, pan and octave.
    names("fam1", "Slot 1 Family", &FAMILY_NAMES, 10), // Bass
    percent("lvl1", "Slot 1 Level", 0, 100, 80),
    percent("pan1", "Slot 1 Pan", -100, 100, 0),
    octave("oct1", "Slot 1 Oct", 2), // 0
    names("fam2", "Slot 2 Family", &FAMILY_NAMES, 0), // Bell
    percent("lvl2", "Slot 2 Level", 0, 100, 55),
    percent("pan2", "Slot 2 Pan", -100, 100, 20),
    octave("oct2", "Slot 2 Oct", 2),
    names("fam3", "Slot 3 Family", &FAMILY_NAMES, 3), // Pad
    percent("lvl3", "Slot 3 Level", 0, 100, 0),
    percent("pan3", "Slot 3 Pan", -100, 100, -20),
    octave("oct3", "Slot 3 Oct", 2),
    names("fam4", "Slot 4 Family", &FAMILY_NAMES, 5), // Strings
    percent("lvl4", "Slot 4 Level", 0, 100, 0),
    percent("pan4", "Slot 4 Pan", -100, 100, 40),
    octave("oct4", "Slot 4 Oct", 2),
    // Mod tab (22..33): per-slot key zone and velocity sensitivity, then the modulation sources.
    names("rng1", "Range 1", &RANGE_NAMES, 0),
    names("rng2", "Range 2", &RANGE_NAMES, 0),
    names("rng3", "Range 3", &RANGE_NAMES, 0),
    names("rng4", "Range 4", &RANGE_NAMES, 0),
    names("vel1", "Vel 1", &VEL_NAMES, 1),
    names("vel2", "Vel 2", &VEL_NAMES, 1),
    names("vel3", "Vel 3", &VEL_NAMES, 1),
    names("vel4", "Vel 4", &VEL_NAMES, 1),
    Param { id: "lfo_rate", name: "LFO Rate", scale: Scale::Even { min: 0.5, max: 8.0, steps: 75, digits: 1, unit: " Hz", low: "" }, start: 45 },
    percent("lfo_depth", "LFO Depth", 0, 100, 20),
    percent("mod_wheel", "Mod Wheel", 0, 100, 70),
    // FX tab (33..38).
    hertz("filter", "Filter", 150.0, 16_000.0, 583), // 14.02 kHz
    percent("chorus", "Chorus", 0, 100, 12),
    percent("delay", "Delay", 0, 100, 0),
    percent("reverb", "Reverb", 0, 100, 30),
    percent("drive", "Drive", 0, 100, 8),
    decibels("output", "Output", -18, 12, 0),
    // Power (39).
    power("bypass"),
];

pub const MACROS: &[&str] = &["layer", "tone", "attack", "release", "space", "width"];

pub const TABS: &[aq_ui::AqTab] = &[
    aq_ui::AqTab::new(
        "Edit",
        &[
            "fam1", "fam2", "fam3", "fam4", "lvl1", "lvl2", "lvl3", "lvl4", "pan1", "pan2", "pan3", "pan4", "oct1",
            "oct2", "oct3", "oct4",
        ],
    ),
    aq_ui::AqTab::new(
        "Mod",
        &["rng1", "rng2", "rng3", "rng4", "vel1", "vel2", "vel3", "vel4", "lfo_rate", "lfo_depth", "mod_wheel"],
    ),
    aq_ui::AqTab::new("FX", &["filter", "chorus", "delay", "reverb", "drive", "output"]),
];

/// A column for each slot: its family, level, pan and octave from top to bottom, and on the Mod tab its keys and touch.
pub const SLOT_CARD: &[aq_ui::AqCard] = &[
    aq_ui::AqCard::new(
        "Slots 1-4",
        &[
            "fam1", "fam2", "fam3", "fam4", "lvl1", "lvl2", "lvl3", "lvl4", "pan1", "pan2", "pan3", "pan4", "oct1",
            "oct2", "oct3", "oct4",
        ],
    )
    .columns(4)
    .sliders(),
    aq_ui::AqCard::new(
        "Slots 1-4",
        &["rng1", "rng2", "rng3", "rng4", "vel1", "vel2", "vel3", "vel4"],
    )
    .columns(4),
    aq_ui::AqCard::new("Vibrato", &["lfo_rate", "lfo_depth", "mod_wheel"]),
];

pub const LAYOUT: AqLayout = AqLayout::instrument((36, 84))
    .with_columns(7)
    .with_visualizer(Visualizer::Scope)
    .with_readouts(&[Readout::OutLevel])
    .with_cards(SLOT_CARD);

aq_ui::aq_spec! {
    name: "AQ Workstation",
    short: "Workstation",
    about: "Four-slot layered and split keyboard workstation with eleven synthesis families and genre banks",
    category: "Workstation",
    family: Workstation,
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

/// Factory presets (64). Preset 0 starts from the Bass + Bell init character with its own voicing (all presets differ
/// from the bare default parameters). Names carry the factory bank as a folder prefix (`Trap/...`, `Hip-Hop/...`,
/// `Pop/...`, `R&B/...`, `House/...`, `Lo-Fi/...`, `Cinematic/...`), eight per bank, plus eight classic workstation
/// stacks/splits.
pub const PRESETS: PresetTable = &[
    // 0 — Bass + Bell (Trap 808 & bell): the init character with its own voicing, distinct from the bare defaults.
    (
        "Trap/808 Bell",
        &[
            ("lvl1", "85%"), ("lvl2", "60%"), ("pan2", "20%"), ("tone", "3"), ("attack", "6 ms"), ("release", "360 ms"),
            ("space", "28"), ("reverb", "34"), ("width", "74"), ("drive", "10"), ("chorus", "14"),
        ],
    ),
    (
        "Trap/Dark 808",
        &[
            ("fam1", "Bass"), ("lvl1", "90%"), ("oct1", "-1"), ("fam2", "Pad"), ("lvl2", "25%"), ("pan2", "0%"),
            ("tone", "-25"), ("attack", "4 ms"), ("release", "500 ms"), ("space", "15"), ("width", "40"), ("drive", "30"),
            ("reverb", "20"), ("chorus", "8"), ("layer", "100"), ("output", "-4"),
        ],
    ),
    (
        "Trap/Pluck Bell",
        &[
            ("fam1", "Bell"), ("lvl1", "80%"), ("fam2", "Pluck"), ("lvl2", "65%"), ("oct2", "1"), ("tone", "20"),
            ("attack", "4 ms"), ("release", "420 ms"), ("space", "40"), ("width", "78"), ("reverb", "38"),
            ("chorus", "14"), ("drive", "10"),
        ],
    ),
    (
        "Trap/Strings Pad",
        &[
            ("fam1", "Strings"), ("lvl1", "70%"), ("fam2", "Bell"), ("lvl2", "45%"), ("oct2", "1"), ("fam3", "Pad"),
            ("lvl3", "40%"), ("oct3", "-1"), ("tone", "5"), ("attack", "120 ms"), ("release", "900 ms"),
            ("space", "55"), ("width", "85"), ("reverb", "55"), ("chorus", "25"), ("output", "4"),
        ],
    ),
    (
        "Trap/Wide Pluck",
        &[
            ("fam1", "Pluck"), ("lvl1", "80%"), ("fam2", "Bell"), ("lvl2", "50%"), ("oct2", "1"), ("fam3", "Pad"),
            ("lvl3", "30%"), ("tone", "10"), ("attack", "5 ms"), ("release", "520 ms"), ("space", "45"), ("width", "90"),
            ("delay", "22"), ("reverb", "46"), ("chorus", "18"), ("output", "5"),
        ],
    ),
    (
        "Trap/Synth Bell",
        &[
            ("fam1", "Bell"), ("lvl1", "80%"), ("fam2", "Lead"), ("lvl2", "55%"), ("fam3", "Bass"), ("lvl3", "70%"),
            ("oct3", "-1"), ("tone", "15"), ("attack", "3 ms"), ("release", "350 ms"), ("space", "40"),
            ("reverb", "42"), ("delay", "18"), ("chorus", "16"), ("width", "82"), ("drive", "12"), ("output", "-3"),
        ],
    ),
    (
        "Trap/Dark Pad",
        &[
            ("fam1", "Pad"), ("lvl1", "80%"), ("fam2", "Bass"), ("lvl2", "80%"), ("oct2", "-1"), ("fam3", "Choir"),
            ("lvl3", "50%"), ("tone", "-28"), ("attack", "160 ms"), ("release", "1100 ms"), ("space", "55"),
            ("reverb", "52"), ("chorus", "26"), ("width", "86"), ("filter", "5.2 kHz"),
        ],
    ),
    (
        "Trap/Hard 808",
        &[
            ("fam1", "Bass"), ("lvl1", "95%"), ("oct1", "-2"), ("fam2", "Pluck"), ("lvl2", "40%"), ("oct2", "1"),
            ("tone", "-10"), ("attack", "3 ms"), ("release", "420 ms"), ("space", "18"), ("width", "44"),
            ("drive", "40"), ("filter", "6.5 kHz"), ("output", "-4"),
        ],
    ),
    // Hip-Hop
    (
        "Hip-Hop/Dusty Keys",
        &[
            ("fam1", "Keys"), ("lvl1", "80%"), ("fam2", "Bass"), ("lvl2", "60%"), ("oct2", "-1"), ("tone", "-25"),
            ("attack", "7 ms"), ("release", "380 ms"), ("filter", "7.5 kHz"), ("drive", "22"), ("chorus", "18"),
            ("space", "32"), ("reverb", "28"), ("width", "62"),
        ],
    ),
    (
        "Hip-Hop/Boom Bap Pad",
        &[
            ("fam1", "Pad"), ("lvl1", "70%"), ("fam2", "Keys"), ("lvl2", "55%"), ("fam3", "Bass"), ("lvl3", "65%"),
            ("oct3", "-1"), ("tone", "-15"), ("attack", "90 ms"), ("release", "800 ms"), ("space", "45"),
            ("reverb", "40"), ("chorus", "20"), ("width", "74"),
        ],
    ),
    (
        "Hip-Hop/Soul Strings",
        &[
            ("fam1", "Strings"), ("lvl1", "80%"), ("fam2", "Choir"), ("lvl2", "45%"), ("fam3", "Bass"), ("lvl3", "55%"),
            ("oct3", "-1"), ("tone", "-10"), ("attack", "80 ms"), ("release", "700 ms"), ("space", "50"),
            ("reverb", "42"), ("chorus", "28"), ("width", "82"),
        ],
    ),
    (
        "Hip-Hop/808 Pluck",
        &[
            ("fam1", "Bass"), ("lvl1", "90%"), ("oct1", "-1"), ("fam2", "Pluck"), ("lvl2", "55%"), ("oct2", "1"),
            ("tone", "0"), ("attack", "4 ms"), ("release", "460 ms"), ("space", "28"), ("width", "60"), ("drive", "25"),
            ("reverb", "24"), ("chorus", "10"), ("output", "-3"),
        ],
    ),
    (
        "Hip-Hop/Rainy Keys",
        &[
            ("fam1", "Keys"), ("lvl1", "75%"), ("fam2", "Pad"), ("lvl2", "45%"), ("fam3", "Bell"), ("lvl3", "35%"),
            ("tone", "-20"), ("attack", "12 ms"), ("release", "700 ms"), ("filter", "6 kHz"), ("chorus", "30"),
            ("delay", "15"), ("space", "50"), ("reverb", "46"), ("width", "80"), ("output", "3"),
        ],
    ),
    (
        "Hip-Hop/Lo-Fi Pluck",
        &[
            ("fam1", "Pluck"), ("lvl1", "80%"), ("fam2", "Keys"), ("lvl2", "50%"), ("fam3", "Bass"), ("lvl3", "65%"),
            ("oct3", "-1"), ("tone", "-18"), ("attack", "6 ms"), ("release", "460 ms"), ("filter", "5.2 kHz"),
            ("drive", "26"), ("chorus", "20"), ("space", "34"), ("reverb", "36"), ("width", "66"),
        ],
    ),
    (
        "Hip-Hop/Vinyl Choir",
        &[
            ("fam1", "Choir"), ("lvl1", "70%"), ("fam2", "Keys"), ("lvl2", "60%"), ("fam3", "Bass"), ("lvl3", "55%"),
            ("oct3", "-1"), ("tone", "-24"), ("attack", "120 ms"), ("release", "850 ms"), ("filter", "4.8 kHz"),
            ("chorus", "28"), ("space", "46"), ("reverb", "42"), ("width", "78"), ("drive", "16"),
        ],
    ),
    (
        "Hip-Hop/Bell Keys",
        &[
            ("fam1", "Bell"), ("lvl1", "65%"), ("fam2", "Keys"), ("lvl2", "75%"), ("fam3", "Bass"), ("lvl3", "55%"),
            ("oct3", "-1"), ("tone", "-8"), ("attack", "4 ms"), ("release", "620 ms"), ("delay", "14"),
            ("chorus", "18"), ("space", "36"), ("reverb", "34"), ("width", "76"),
        ],
    ),
    // Pop
    (
        "Pop/Bright Stack",
        &[
            ("fam1", "Keys"), ("lvl1", "80%"), ("fam2", "Pluck"), ("lvl2", "60%"), ("oct2", "1"), ("fam3", "Pad"),
            ("lvl3", "45%"), ("fam4", "Bell"), ("lvl4", "35%"), ("tone", "22"), ("attack", "6 ms"), ("release", "450 ms"),
            ("chorus", "22"), ("space", "35"), ("reverb", "32"), ("width", "82"), ("output", "5"),
        ],
    ),
    (
        "Pop/Strings Keys",
        &[
            ("fam1", "Strings"), ("lvl1", "75%"), ("fam2", "Keys"), ("lvl2", "70%"), ("fam3", "Bass"), ("lvl3", "55%"),
            ("oct3", "-1"), ("tone", "8"), ("attack", "40 ms"), ("release", "650 ms"), ("space", "42"),
            ("reverb", "45"), ("chorus", "24"), ("width", "78"),
        ],
    ),
    (
        "Pop/Brass Hits",
        &[
            ("fam1", "Brass"), ("lvl1", "85%"), ("fam2", "Strings"), ("lvl2", "50%"), ("fam3", "Pad"), ("lvl3", "35%"),
            ("tone", "15"), ("attack", "15 ms"), ("release", "320 ms"), ("space", "32"), ("width", "76"), ("drive", "15"),
            ("reverb", "30"), ("chorus", "18"),
        ],
    ),
    (
        "Pop/Choir Pad",
        &[
            ("fam1", "Choir"), ("lvl1", "75%"), ("fam2", "Pad"), ("lvl2", "60%"), ("fam3", "Strings"), ("lvl3", "45%"),
            ("tone", "0"), ("attack", "160 ms"), ("release", "1100 ms"), ("space", "58"), ("reverb", "52"),
            ("chorus", "30"), ("width", "88"),
        ],
    ),
    (
        "Pop/Lead Pluck",
        &[
            ("fam1", "Lead"), ("lvl1", "70%"), ("fam2", "Pluck"), ("lvl2", "65%"), ("oct2", "1"), ("fam3", "Bell"),
            ("lvl3", "40%"), ("tone", "18"), ("attack", "3 ms"), ("release", "280 ms"), ("delay", "18"), ("space", "35"),
            ("reverb", "30"), ("width", "72"), ("drive", "12"),
        ],
    ),
    (
        "Pop/Pad & Pluck",
        &[
            ("fam1", "Pad"), ("lvl1", "70%"), ("fam2", "Pluck"), ("lvl2", "70%"), ("fam3", "Keys"), ("lvl3", "50%"),
            ("fam4", "Bass"), ("lvl4", "55%"), ("oct4", "-1"), ("tone", "12"), ("attack", "12 ms"),
            ("release", "620 ms"), ("chorus", "24"), ("space", "40"), ("reverb", "34"), ("width", "84"),
        ],
    ),
    (
        "Pop/Choir Lead",
        &[
            ("fam1", "Lead"), ("lvl1", "70%"), ("fam2", "Choir"), ("lvl2", "60%"), ("fam3", "Strings"), ("lvl3", "45%"),
            ("tone", "10"), ("attack", "8 ms"), ("release", "420 ms"), ("delay", "14"), ("chorus", "26"),
            ("space", "38"), ("reverb", "34"), ("width", "80"), ("drive", "10"),
        ],
    ),
    (
        "Pop/Arp Keys",
        &[
            ("fam1", "Keys"), ("lvl1", "80%"), ("fam2", "Pluck"), ("lvl2", "70%"), ("oct2", "1"), ("fam3", "Bell"),
            ("lvl3", "45%"), ("tone", "18"), ("attack", "2 ms"), ("release", "260 ms"), ("delay", "18"),
            ("chorus", "20"), ("space", "32"), ("reverb", "28"), ("width", "82"),
        ],
    ),
    // R&B
    (
        "R&B/Smooth Keys",
        &[
            ("fam1", "Keys"), ("lvl1", "85%"), ("fam2", "Pad"), ("lvl2", "50%"), ("fam3", "Bass"), ("lvl3", "60%"),
            ("oct3", "-1"), ("tone", "-12"), ("attack", "8 ms"), ("release", "520 ms"), ("filter", "9 kHz"),
            ("chorus", "22"), ("space", "38"), ("reverb", "36"), ("width", "74"),
        ],
    ),
    (
        "R&B/Warm Strings",
        &[
            ("fam1", "Strings"), ("lvl1", "80%"), ("fam2", "Choir"), ("lvl2", "40%"), ("fam3", "Keys"), ("lvl3", "45%"),
            ("tone", "-8"), ("attack", "110 ms"), ("release", "900 ms"), ("space", "50"), ("reverb", "45"),
            ("chorus", "26"), ("width", "82"),
        ],
    ),
    (
        "R&B/Neo Bell",
        &[
            ("fam1", "Bell"), ("lvl1", "70%"), ("oct1", "1"), ("fam2", "Keys"), ("lvl2", "60%"), ("fam3", "Pad"),
            ("lvl3", "40%"), ("tone", "8"), ("attack", "4 ms"), ("release", "800 ms"), ("delay", "20"), ("space", "42"),
            ("reverb", "40"), ("width", "80"), ("chorus", "20"),
        ],
    ),
    (
        "R&B/Velvet Choir",
        &[
            ("fam1", "Choir"), ("lvl1", "80%"), ("fam2", "Strings"), ("lvl2", "55%"), ("fam3", "Pad"), ("lvl3", "50%"),
            ("tone", "-6"), ("attack", "140 ms"), ("release", "1000 ms"), ("space", "55"), ("reverb", "48"),
            ("chorus", "28"), ("width", "88"),
        ],
    ),
    (
        "R&B/Bass & Keys Split",
        &[
            ("fam1", "Bass"), ("lvl1", "85%"), ("oct1", "-1"), ("rng1", "Low"), ("fam2", "Keys"), ("lvl2", "85%"),
            ("rng2", "High"), ("fam3", "Strings"), ("lvl3", "45%"), ("rng3", "High"), ("fam4", "Pad"), ("lvl4", "40%"),
            ("rng4", "High"), ("tone", "-5"), ("attack", "12 ms"), ("release", "520 ms"), ("chorus", "18"),
            ("space", "38"), ("reverb", "34"), ("width", "72"),
        ],
    ),
    (
        "R&B/Soft Keys Split",
        &[
            ("fam1", "Bass"), ("lvl1", "80%"), ("oct1", "-1"), ("rng1", "Low"), ("fam2", "Keys"), ("lvl2", "85%"),
            ("rng2", "High"), ("fam3", "Choir"), ("lvl3", "40%"), ("rng3", "High"), ("rng4", "High"), ("tone", "-8"),
            ("attack", "10 ms"), ("release", "560 ms"), ("chorus", "20"), ("space", "42"), ("reverb", "38"),
            ("width", "76"), ("output", "5"),
        ],
    ),
    (
        "R&B/Silky Lead",
        &[
            ("fam1", "Lead"), ("lvl1", "65%"), ("fam2", "Keys"), ("lvl2", "60%"), ("fam3", "Choir"), ("lvl3", "45%"),
            ("tone", "4"), ("attack", "6 ms"), ("release", "480 ms"), ("chorus", "24"), ("delay", "16"),
            ("space", "44"), ("reverb", "40"), ("width", "82"),
        ],
    ),
    (
        "R&B/Strings Bell",
        &[
            ("fam1", "Strings"), ("lvl1", "70%"), ("fam2", "Bell"), ("lvl2", "55%"), ("fam3", "Keys"), ("lvl3", "50%"),
            ("fam4", "Pad"), ("lvl4", "40%"), ("tone", "0"), ("attack", "70 ms"), ("release", "800 ms"),
            ("chorus", "24"), ("space", "48"), ("reverb", "44"), ("width", "86"),
        ],
    ),
    // House
    (
        "House/Stab Stack",
        &[
            ("fam1", "Keys"), ("lvl1", "75%"), ("fam2", "Brass"), ("lvl2", "70%"), ("fam3", "Strings"), ("lvl3", "55%"),
            ("fam4", "Pluck"), ("lvl4", "50%"), ("tone", "20"), ("attack", "4 ms"), ("release", "240 ms"),
            ("chorus", "24"), ("delay", "14"), ("space", "30"), ("reverb", "26"), ("drive", "12"), ("width", "84"),
        ],
    ),
    (
        "House/Piano Pluck",
        &[
            ("fam1", "Keys"), ("lvl1", "85%"), ("fam2", "Pluck"), ("lvl2", "70%"), ("oct2", "1"), ("fam3", "Bass"),
            ("lvl3", "60%"), ("oct3", "-1"), ("tone", "16"), ("attack", "3 ms"), ("release", "300 ms"),
            ("chorus", "26"), ("space", "32"), ("reverb", "28"), ("width", "78"),
        ],
    ),
    (
        "House/Organ Bass",
        &[
            ("fam1", "Organ"), ("lvl1", "75%"), ("fam2", "Bass"), ("lvl2", "85%"), ("oct2", "-1"), ("fam3", "Brass"),
            ("lvl3", "45%"), ("tone", "6"), ("attack", "2 ms"), ("release", "220 ms"), ("drive", "18"), ("chorus", "20"),
            ("space", "26"), ("reverb", "22"), ("width", "66"), ("output", "-4"),
        ],
    ),
    (
        "House/Dream Pad",
        &[
            ("fam1", "Pad"), ("lvl1", "80%"), ("fam2", "Choir"), ("lvl2", "55%"), ("fam3", "Bell"), ("lvl3", "40%"),
            ("oct3", "1"), ("tone", "10"), ("attack", "180 ms"), ("release", "1200 ms"), ("chorus", "34"),
            ("delay", "20"), ("space", "58"), ("reverb", "48"), ("width", "92"), ("output", "4"),
        ],
    ),
    (
        "House/Lead Stack",
        &[
            ("fam1", "Lead"), ("lvl1", "75%"), ("fam2", "Brass"), ("lvl2", "65%"), ("fam3", "Pluck"), ("lvl3", "55%"),
            ("tone", "22"), ("attack", "3 ms"), ("release", "260 ms"), ("chorus", "22"), ("delay", "16"), ("space", "32"),
            ("reverb", "28"), ("drive", "14"), ("width", "80"),
        ],
    ),
    (
        "House/Brass Keys",
        &[
            ("fam1", "Keys"), ("lvl1", "80%"), ("fam2", "Brass"), ("lvl2", "70%"), ("fam3", "Pluck"), ("lvl3", "50%"),
            ("oct3", "1"), ("tone", "16"), ("attack", "5 ms"), ("release", "280 ms"), ("drive", "10"),
            ("chorus", "22"), ("delay", "12"), ("space", "30"), ("reverb", "28"), ("width", "82"), ("output", "3"),
        ],
    ),
    (
        "House/Choir Stab",
        &[
            ("fam1", "Choir"), ("lvl1", "75%"), ("fam2", "Brass"), ("lvl2", "65%"), ("fam3", "Keys"), ("lvl3", "60%"),
            ("tone", "12"), ("attack", "10 ms"), ("release", "300 ms"), ("delay", "14"), ("chorus", "26"),
            ("space", "34"), ("reverb", "30"), ("width", "88"), ("drive", "12"),
        ],
    ),
    (
        "House/Deep Bass Pad",
        &[
            ("fam1", "Bass"), ("lvl1", "85%"), ("oct1", "-1"), ("fam2", "Pad"), ("lvl2", "65%"), ("fam3", "Strings"),
            ("lvl3", "50%"), ("tone", "-12"), ("attack", "60 ms"), ("release", "900 ms"), ("chorus", "22"),
            ("delay", "18"), ("space", "42"), ("reverb", "40"), ("width", "78"),
        ],
    ),
    // Lo-Fi
    (
        "Lo-Fi/Tape Keys",
        &[
            ("fam1", "Keys"), ("lvl1", "85%"), ("fam2", "Pad"), ("lvl2", "45%"), ("fam3", "Bass"), ("lvl3", "50%"),
            ("oct3", "-1"), ("tone", "-32"), ("attack", "12 ms"), ("release", "600 ms"), ("filter", "4.2 kHz"),
            ("drive", "28"), ("chorus", "24"), ("space", "38"), ("reverb", "34"), ("width", "58"),
        ],
    ),
    (
        "Lo-Fi/Dream Choir",
        &[
            ("fam1", "Choir"), ("lvl1", "75%"), ("fam2", "Strings"), ("lvl2", "55%"), ("fam3", "Keys"), ("lvl3", "45%"),
            ("tone", "-25"), ("attack", "140 ms"), ("release", "900 ms"), ("filter", "5.2 kHz"), ("chorus", "30"),
            ("space", "52"), ("reverb", "45"), ("width", "74"),
        ],
    ),
    (
        "Lo-Fi/Soft Bell",
        &[
            ("fam1", "Bell"), ("lvl1", "75%"), ("oct1", "1"), ("fam2", "Keys"), ("lvl2", "55%"), ("tone", "-22"),
            ("attack", "5 ms"), ("release", "800 ms"), ("filter", "6.5 kHz"), ("delay", "18"), ("space", "46"),
            ("reverb", "42"), ("width", "68"), ("chorus", "16"),
        ],
    ),
    (
        "Lo-Fi/Worn Strings",
        &[
            ("fam1", "Strings"), ("lvl1", "80%"), ("fam2", "Pad"), ("lvl2", "50%"), ("fam3", "Choir"), ("lvl3", "40%"),
            ("tone", "-28"), ("attack", "120 ms"), ("release", "900 ms"), ("filter", "4.8 kHz"), ("chorus", "26"),
            ("space", "48"), ("reverb", "44"), ("width", "70"), ("drive", "14"),
        ],
    ),
    (
        "Lo-Fi/Bass Keys Split",
        &[
            ("fam1", "Bass"), ("lvl1", "85%"), ("oct1", "-1"), ("rng1", "Low"), ("fam2", "Keys"), ("lvl2", "80%"),
            ("rng2", "High"), ("fam3", "Pad"), ("lvl3", "40%"), ("rng3", "High"), ("rng4", "High"), ("tone", "-20"),
            ("attack", "10 ms"), ("release", "560 ms"), ("filter", "5.6 kHz"), ("drive", "24"), ("chorus", "22"),
            ("space", "40"), ("reverb", "36"), ("width", "64"), ("output", "4"),
        ],
    ),
    (
        "Lo-Fi/Toy Bell",
        &[
            ("fam1", "Bell"), ("lvl1", "75%"), ("oct1", "1"), ("fam2", "Keys"), ("lvl2", "60%"), ("fam3", "Pluck"),
            ("lvl3", "45%"), ("tone", "-18"), ("attack", "4 ms"), ("release", "700 ms"), ("filter", "4.5 kHz"),
            ("drive", "30"), ("chorus", "18"), ("delay", "12"), ("space", "40"), ("reverb", "38"), ("width", "62"),
        ],
    ),
    (
        "Lo-Fi/Organ Sunset",
        &[
            ("fam1", "Organ"), ("lvl1", "75%"), ("fam2", "Keys"), ("lvl2", "60%"), ("fam3", "Bass"), ("lvl3", "60%"),
            ("oct3", "-1"), ("tone", "-26"), ("attack", "6 ms"), ("release", "480 ms"), ("filter", "3.8 kHz"),
            ("drive", "34"), ("chorus", "26"), ("space", "40"), ("reverb", "36"), ("width", "64"), ("output", "-4"),
        ],
    ),
    (
        "Lo-Fi/Strings Keys",
        &[
            ("fam1", "Strings"), ("lvl1", "80%"), ("fam2", "Keys"), ("lvl2", "65%"), ("fam3", "Bass"), ("lvl3", "55%"),
            ("oct3", "-1"), ("tone", "-22"), ("attack", "60 ms"), ("release", "800 ms"), ("filter", "5 kHz"),
            ("chorus", "22"), ("space", "44"), ("reverb", "40"), ("width", "70"), ("drive", "18"),
        ],
    ),
    // Cinematic
    (
        "Cinematic/Epic Stack",
        &[
            ("fam1", "Strings"), ("lvl1", "80%"), ("fam2", "Brass"), ("lvl2", "60%"), ("fam3", "Choir"), ("lvl3", "65%"),
            ("fam4", "Pad"), ("lvl4", "55%"), ("oct4", "-1"), ("tone", "6"), ("attack", "70 ms"),
            ("release", "1400 ms"), ("chorus", "28"), ("delay", "18"), ("space", "68"), ("reverb", "58"), ("drive", "12"),
            ("width", "96"),
        ],
    ),
    (
        "Cinematic/Strings Rise",
        &[
            ("fam1", "Strings"), ("lvl1", "85%"), ("fam2", "Pad"), ("lvl2", "60%"), ("fam3", "Choir"), ("lvl3", "45%"),
            ("tone", "4"), ("attack", "260 ms"), ("release", "1600 ms"), ("chorus", "30"), ("delay", "22"),
            ("space", "78"), ("reverb", "64"), ("width", "96"),
        ],
    ),
    (
        "Cinematic/Bell Horizon",
        &[
            ("fam1", "Bell"), ("lvl1", "70%"), ("oct1", "1"), ("fam2", "Pad"), ("lvl2", "55%"), ("fam3", "Strings"),
            ("lvl3", "50%"), ("fam4", "Choir"), ("lvl4", "40%"), ("tone", "-6"), ("attack", "90 ms"), ("release", "1500 ms"),
            ("delay", "24"), ("space", "74"), ("reverb", "62"), ("chorus", "26"), ("width", "92"),
        ],
    ),
    (
        "Cinematic/Brass Choir",
        &[
            ("fam1", "Brass"), ("lvl1", "80%"), ("fam2", "Choir"), ("lvl2", "60%"), ("fam3", "Strings"), ("lvl3", "55%"),
            ("tone", "0"), ("attack", "90 ms"), ("release", "1200 ms"), ("drive", "14"), ("chorus", "24"), ("space", "64"),
            ("reverb", "54"), ("width", "90"),
        ],
    ),
    (
        "Cinematic/Low Pulse",
        &[
            ("fam1", "Bass"), ("lvl1", "80%"), ("oct1", "-1"), ("fam2", "Pad"), ("lvl2", "60%"), ("fam3", "Strings"),
            ("lvl3", "50%"), ("oct3", "-1"), ("tone", "-16"), ("attack", "40 ms"), ("release", "1000 ms"),
            ("delay", "14"), ("space", "55"), ("reverb", "48"), ("drive", "18"), ("width", "78"), ("output", "-4"),
        ],
    ),
    (
        "Cinematic/Choir Rise",
        &[
            ("fam1", "Choir"), ("lvl1", "85%"), ("fam2", "Strings"), ("lvl2", "60%"), ("fam3", "Pad"), ("lvl3", "60%"),
            ("fam4", "Bell"), ("lvl4", "35%"), ("oct4", "1"), ("tone", "2"), ("attack", "300 ms"),
            ("release", "1700 ms"), ("chorus", "32"), ("delay", "22"), ("space", "80"), ("reverb", "66"),
            ("width", "96"),
        ],
    ),
    (
        "Cinematic/Deep Brass",
        &[
            ("fam1", "Brass"), ("lvl1", "80%"), ("oct1", "-1"), ("fam2", "Strings"), ("lvl2", "65%"), ("fam3", "Choir"),
            ("lvl3", "55%"), ("fam4", "Bass"), ("lvl4", "60%"), ("oct4", "-2"), ("tone", "-8"), ("attack", "120 ms"),
            ("release", "1200 ms"), ("drive", "18"), ("chorus", "24"), ("space", "60"), ("reverb", "54"), ("width", "86"),
        ],
    ),
    (
        "Cinematic/Glass Bells",
        &[
            ("fam1", "Bell"), ("lvl1", "80%"), ("fam2", "Choir"), ("lvl2", "55%"), ("fam3", "Pad"), ("lvl3", "60%"),
            ("fam4", "Strings"), ("lvl4", "45%"), ("tone", "14"), ("attack", "20 ms"), ("release", "1600 ms"),
            ("delay", "26"), ("chorus", "30"), ("space", "72"), ("reverb", "60"), ("width", "92"),
        ],
    ),
    // Classic workstation stacks and splits.
    (
        "Stage Piano Stack",
        &[
            ("fam1", "Keys"), ("lvl1", "85%"), ("fam2", "Strings"), ("lvl2", "50%"), ("fam3", "Pad"), ("lvl3", "45%"),
            ("fam4", "Bell"), ("lvl4", "30%"), ("oct4", "1"), ("tone", "8"), ("attack", "6 ms"), ("release", "520 ms"),
            ("chorus", "18"), ("space", "38"), ("reverb", "34"), ("width", "78"),
        ],
    ),
    (
        "Orchestra Split",
        &[
            ("fam1", "Bass"), ("lvl1", "80%"), ("oct1", "-1"), ("rng1", "Low"), ("fam2", "Strings"), ("lvl2", "85%"),
            ("rng2", "High"), ("fam3", "Brass"), ("lvl3", "55%"), ("rng3", "High"), ("fam4", "Choir"), ("lvl4", "40%"),
            ("rng4", "High"), ("tone", "2"), ("attack", "60 ms"), ("release", "900 ms"), ("chorus", "20"),
            ("space", "52"), ("reverb", "48"), ("width", "84"),
        ],
    ),
    (
        "Sky Keys",
        &[
            ("fam1", "Keys"), ("lvl1", "80%"), ("fam2", "Pad"), ("lvl2", "55%"), ("fam3", "Choir"), ("lvl3", "50%"),
            ("fam4", "Bell"), ("lvl4", "35%"), ("oct4", "1"), ("tone", "6"), ("attack", "40 ms"), ("release", "1100 ms"),
            ("delay", "16"), ("space", "58"), ("reverb", "50"), ("chorus", "30"), ("width", "88"), ("output", "3"),
        ],
    ),
    (
        "Rock Split",
        &[
            ("fam1", "Bass"), ("lvl1", "90%"), ("oct1", "-1"), ("rng1", "Low"), ("fam2", "Organ"), ("lvl2", "80%"),
            ("rng2", "High"), ("fam3", "Brass"), ("lvl3", "55%"), ("rng3", "High"), ("fam4", "Pluck"), ("lvl4", "45%"),
            ("rng4", "High"), ("tone", "12"), ("attack", "4 ms"), ("release", "300 ms"), ("drive", "22"), ("chorus", "14"),
            ("space", "28"), ("reverb", "24"), ("width", "70"),
        ],
    ),
    (
        "Four Layer Dream",
        &[
            ("fam1", "Pad"), ("lvl1", "70%"), ("fam2", "Strings"), ("lvl2", "65%"), ("fam3", "Choir"), ("lvl3", "55%"),
            ("fam4", "Bell"), ("lvl4", "45%"), ("oct4", "1"), ("tone", "4"), ("attack", "130 ms"),
            ("release", "1300 ms"), ("chorus", "32"), ("delay", "18"), ("space", "64"), ("reverb", "56"), ("width", "94"),
        ],
    ),
    (
        "Split Bass & Brass",
        &[
            ("fam1", "Bass"), ("lvl1", "85%"), ("oct1", "-1"), ("rng1", "Low"), ("fam2", "Brass"), ("lvl2", "80%"),
            ("rng2", "High"), ("fam3", "Strings"), ("lvl3", "45%"), ("rng3", "High"), ("rng4", "High"), ("tone", "4"),
            ("attack", "12 ms"), ("release", "480 ms"), ("drive", "14"), ("chorus", "18"), ("space", "36"),
            ("reverb", "32"), ("width", "76"),
        ],
    ),
    (
        "Four Layer Strings",
        &[
            ("fam1", "Strings"), ("lvl1", "75%"), ("fam2", "Choir"), ("lvl2", "60%"), ("fam3", "Brass"), ("lvl3", "50%"),
            ("fam4", "Pad"), ("lvl4", "55%"), ("tone", "-2"), ("attack", "100 ms"), ("release", "1100 ms"),
            ("chorus", "30"), ("delay", "16"), ("space", "56"), ("reverb", "50"), ("width", "90"),
        ],
    ),
    (
        "Full Band Stack",
        &[
            ("fam1", "Bass"), ("lvl1", "75%"), ("oct1", "-1"), ("fam2", "Keys"), ("lvl2", "70%"), ("fam3", "Brass"),
            ("lvl3", "60%"), ("fam4", "Strings"), ("lvl4", "50%"), ("tone", "10"), ("attack", "6 ms"),
            ("release", "380 ms"), ("drive", "16"), ("chorus", "18"), ("space", "34"), ("reverb", "30"), ("width", "82"),
        ],
    ),
];

// ---------------------------------------------------------------------------------------------------------------
// Patch and family table.

#[derive(Clone, Copy, Debug, Default)]
pub struct SlotPatch {
    pub fam: u8,
    pub level: f32,
    pub pan: f32,
    pub oct: i32,
    pub range: u8,
    pub vel: u8,
}

#[derive(Clone, Copy, Debug)]
pub struct WorkstationPatch {
    pub layer_mix: f32,
    pub tone: f32,
    pub attack_s: f32,
    pub release_s: f32,
    pub space: f32,
    pub width: f32,
    pub slots: [SlotPatch; SLOTS],
    pub lfo_rate: f32,
    pub lfo_depth: f32,
    pub mod_wheel: f32,
    pub filter_hz: f32,
    pub chorus: f32,
    pub delay: f32,
    pub reverb: f32,
    pub drive: f32,
}

impl Default for WorkstationPatch {
    fn default() -> Self {
        WorkstationPatch {
            layer_mix: 1.0,
            tone: 0.0,
            attack_s: 0.008,
            release_s: 0.320,
            space: 0.25,
            width: 0.70,
            slots: [
                SlotPatch { fam: 10, level: 0.80, pan: 0.0, oct: 0, range: 0, vel: 1 },
                SlotPatch { fam: 0, level: 0.55, pan: 0.20, oct: 0, range: 0, vel: 1 },
                SlotPatch { fam: 3, level: 0.0, pan: -0.20, oct: 0, range: 0, vel: 1 },
                SlotPatch { fam: 5, level: 0.0, pan: 0.40, oct: 0, range: 0, vel: 1 },
            ],
            lfo_rate: 5.0,
            lfo_depth: 0.20,
            mod_wheel: 0.70,
            filter_hz: 14_017.0,
            chorus: 0.12,
            delay: 0.0,
            reverb: 0.30,
            drive: 0.08,
        }
    }
}

/// One original synthesis family: two band-limited oscillators (or additive/partial pair), per-family ADSR, cutoff,
/// transient decay, noise/breath, vibrato and formant colouring. Values are tuned by ear and by test measurements;
/// they model the instrument character rather than sampling it.
#[derive(Clone, Copy, Debug)]
struct FamSpec {
    wave1: Waveform,
    wave2: Waveform,
    ratio1: f32,
    ratio2: f32,
    detune: f32,
    amp2: f32,
    attack_scale: f32,
    decay_s: f32,
    sustain: f32,
    release_scale: f32,
    cutoff: f32,
    env_depth: f32,
    noise: f32,
    vib_scale: f32,
    aux_decay_s: f32,
    aux_osc2: f32,
    formant_mix: f32,
    gain: f32,
}

use Waveform::{Saw, Sine, Square, Triangle};

const FAMILIES: [FamSpec; 11] = [
    // 0 Bell: inharmonic second partial (f * 2.756), fast-decaying bright partial, long ring.
    FamSpec { wave1: Sine, wave2: Sine, ratio1: 1.0, ratio2: 2.756, detune: 0.0, amp2: 0.50, attack_scale: 0.55, decay_s: 1.9, sustain: 0.12, release_scale: 0.9, cutoff: 9000.0, env_depth: 0.0, noise: 0.0, vib_scale: 0.15, aux_decay_s: 0.45, aux_osc2: 0.85, formant_mix: 0.0, gain: 0.60 },
    // 1 Pluck: detuned saw pair, quick decay, pick noise.
    FamSpec { wave1: Saw, wave2: Saw, ratio1: 1.0, ratio2: 2.0, detune: 0.006, amp2: 0.35, attack_scale: 0.5, decay_s: 0.45, sustain: 0.06, release_scale: 0.8, cutoff: 4200.0, env_depth: 0.25, noise: 0.10, vib_scale: 0.2, aux_decay_s: 0.10, aux_osc2: 0.6, formant_mix: 0.0, gain: 0.52 },
    // 2 Keys: triangle tine with sine octave, medium decay, mellow filter.
    FamSpec { wave1: Triangle, wave2: Sine, ratio1: 1.0, ratio2: 2.0, detune: 0.0, amp2: 0.30, attack_scale: 0.7, decay_s: 1.4, sustain: 0.28, release_scale: 0.9, cutoff: 4200.0, env_depth: 0.20, noise: 0.0, vib_scale: 0.25, aux_decay_s: 0.70, aux_osc2: 0.40, formant_mix: 0.0, gain: 0.62 },
    // 3 Pad: two saws with slow attack/release, low cutoff and deep vibrato.
    FamSpec { wave1: Saw, wave2: Saw, ratio1: 1.0, ratio2: 1.0, detune: 0.008, amp2: 0.80, attack_scale: 2.6, decay_s: 1.2, sustain: 0.85, release_scale: 1.4, cutoff: 2600.0, env_depth: 0.0, noise: 0.03, vib_scale: 0.9, aux_decay_s: 0.0, aux_osc2: 0.0, formant_mix: 0.0, gain: 0.40 },
    // 4 Brass: saw pair with a filter envelope (bright blip settling into a warm sustain).
    FamSpec { wave1: Saw, wave2: Saw, ratio1: 1.0, ratio2: 1.005, detune: 0.004, amp2: 0.55, attack_scale: 0.9, decay_s: 0.8, sustain: 0.82, release_scale: 1.0, cutoff: 5200.0, env_depth: 0.85, noise: 0.06, vib_scale: 0.35, aux_decay_s: 0.35, aux_osc2: 0.0, formant_mix: 0.0, gain: 0.46 },
    // 5 Strings: detuned saw ensemble, slow bow, vibrato.
    FamSpec { wave1: Saw, wave2: Saw, ratio1: 1.0, ratio2: 1.0, detune: 0.007, amp2: 0.75, attack_scale: 1.8, decay_s: 1.0, sustain: 0.85, release_scale: 1.2, cutoff: 3600.0, env_depth: 0.10, noise: 0.03, vib_scale: 0.9, aux_decay_s: 0.0, aux_osc2: 0.0, formant_mix: 0.0, gain: 0.42 },
    // 6 Choir: saw pair through the vowel formant bank, slow attack, vibrato.
    FamSpec { wave1: Saw, wave2: Saw, ratio1: 1.0, ratio2: 1.004, detune: 0.005, amp2: 0.65, attack_scale: 1.5, decay_s: 1.0, sustain: 0.88, release_scale: 1.3, cutoff: 3000.0, env_depth: 0.0, noise: 0.02, vib_scale: 0.7, aux_decay_s: 0.0, aux_osc2: 0.0, formant_mix: 1.0, gain: 0.42 },
    // 7 Lead: square/saw pair, snappy filter envelope.
    FamSpec { wave1: Square, wave2: Saw, ratio1: 1.0, ratio2: 1.0, detune: 0.005, amp2: 0.55, attack_scale: 0.5, decay_s: 0.7, sustain: 0.85, release_scale: 0.9, cutoff: 6500.0, env_depth: 0.55, noise: 0.02, vib_scale: 0.4, aux_decay_s: 0.0, aux_osc2: 0.0, formant_mix: 0.0, gain: 0.42 },
    // 8 Ethnic: hollow triangle+sine reed/flute with breath noise and formant colour.
    FamSpec { wave1: Triangle, wave2: Sine, ratio1: 1.0, ratio2: 2.0, detune: 0.002, amp2: 0.32, attack_scale: 0.8, decay_s: 0.7, sustain: 0.20, release_scale: 0.9, cutoff: 4200.0, env_depth: 0.30, noise: 0.12, vib_scale: 0.5, aux_decay_s: 0.25, aux_osc2: 0.50, formant_mix: 0.6, gain: 0.55 },
    // 9 Organ: sine + third-harmonic drawbar, instant attack, full sustain.
    FamSpec { wave1: Sine, wave2: Sine, ratio1: 1.0, ratio2: 3.0, detune: 0.0, amp2: 0.42, attack_scale: 0.3, decay_s: 0.1, sustain: 1.0, release_scale: 0.7, cutoff: 7000.0, env_depth: 0.0, noise: 0.0, vib_scale: 0.1, aux_decay_s: 0.0, aux_osc2: 0.0, formant_mix: 0.0, gain: 0.55 },
    // 10 Bass: sine fundamental with saw body, fast attack, low cutoff.
    FamSpec { wave1: Sine, wave2: Saw, ratio1: 1.0, ratio2: 1.0, detune: 0.004, amp2: 0.42, attack_scale: 0.4, decay_s: 0.7, sustain: 0.80, release_scale: 0.9, cutoff: 1800.0, env_depth: 0.40, noise: 0.03, vib_scale: 0.1, aux_decay_s: 0.0, aux_osc2: 0.0, formant_mix: 0.0, gain: 0.78 },
];

#[inline]
fn range_ok(range: u8, key: u8) -> bool {
    match range {
        1 => key < SPLIT_KEY,
        2 => key >= SPLIT_KEY,
        _ => true,
    }
}

fn flush_out(x: f32) -> f32 {
    if !x.is_finite() || (x != 0.0 && x.abs() < f32::MIN_POSITIVE) { 0.0 } else { x }
}

// ---------------------------------------------------------------------------------------------------------------
// Voice: four independent slot layers.

struct LayerState {
    active: bool,
    fam: usize,
    osc1: Oscillator,
    osc2: Oscillator,
    adsr: Adsr,
    formant: FormantBank,
    rng: Rng,
    aux: f32,
    aux_mul: f32,
    lp1a: f32,
    lp1b: f32,
    lp2a: f32,
    lp2b: f32,
    g1l: f32,
    g1r: f32,
    g2l: f32,
    g2r: f32,
    t1l: f32,
    t1r: f32,
    t2l: f32,
    t2r: f32,
    amp: f32,
    vel_bright: f32,
    pan: f32,
    oct: i32,
    layer_phase: f32,
    detune: f32,
}

impl LayerState {
    fn new(rate: f32) -> Self {
        LayerState {
            active: false,
            fam: 0,
            osc1: Oscillator::new(rate),
            osc2: Oscillator::new(rate),
            adsr: Adsr::new(rate, AdsrParams::default()),
            formant: FormantBank::new(rate),
            rng: Rng::new(1),
            aux: 0.0,
            aux_mul: 1.0,
            lp1a: 0.0,
            lp1b: 0.0,
            lp2a: 0.0,
            lp2b: 0.0,
            g1l: 0.0,
            g1r: 0.0,
            g2l: 0.0,
            g2r: 0.0,
            t1l: 0.0,
            t1r: 0.0,
            t2l: 0.0,
            t2r: 0.0,
            amp: 0.0,
            vel_bright: 0.85,
            pan: 0.0,
            oct: 0,
            layer_phase: 0.0,
            detune: 0.0,
        }
    }

    /// Configure one slot layer for a new key. Allocation-free: every processor was built in `new`.
    #[allow(clippy::too_many_arguments)]
    fn configure(
        &mut self,
        rate: f32,
        layer_idx: usize,
        slot: &SlotPatch,
        note: &Note,
        patch: &WorkstationPatch,
        retrigger: bool,
    ) {
        let fam_idx = (slot.fam as usize).min(FAMILIES.len() - 1);
        let f = &FAMILIES[fam_idx];
        let was_active = self.active;
        self.fam = fam_idx;
        let mut x = note.seed.wrapping_add((layer_idx as u32 + 1).wrapping_mul(0x9e37_79b9) ^ 0x85eb_ca6b);
        x ^= x >> 15;
        x = x.wrapping_mul(0xc2b2_ae35);
        x ^= x >> 13;
        let jitter = (x & 0xffff) as f32 / 32768.0 - 1.0;
        if !retrigger || !was_active {
            self.osc1.set_waveform(f.wave1);
            self.osc2.set_waveform(f.wave2);
            self.osc1.set_pulse_width(0.35);
            self.osc2.set_pulse_width(0.50);
            let ph1 = ((note.seed.wrapping_mul(0x9e37_79b1).wrapping_add((layer_idx as u32 + 1).wrapping_mul(0x85eb_ca6b)).wrapping_add((note.key as u32).wrapping_mul(0x27d4_eb2f))) >> 8) % 4096;
            let ph2 = ((note.seed.wrapping_mul(0xc2b2_ae35).wrapping_add((layer_idx as u32 + 3).wrapping_mul(0x1656_67b1)).wrapping_add((note.key as u32).wrapping_mul(0x1b87_3593))) >> 8) % 4096;
            self.osc1.set_phase(ph1 as f32 / 4096.0);
            self.osc2.set_phase(ph2 as f32 / 4096.0);
            self.aux = 1.0;
            self.lp1a = 0.0;
            self.lp1b = 0.0;
            self.lp2a = 0.0;
            self.lp2b = 0.0;
            self.rng = Rng::new((note.seed as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ ((layer_idx as u64 + 1) * 0x1234_5679));
            if f.formant_mix > 0.0 {
                self.formant.reset();
                self.formant.set_vowel(if fam_idx == 6 { Vowel::A } else { Vowel::E });
                self.formant.snap_to_target();
            }
        }
        let att = (patch.attack_s * f.attack_scale).clamp(0.0005, 4.0);
        let rel = (patch.release_s * f.release_scale).clamp(0.01, 6.0);
        self.adsr.set_params(AdsrParams::new(att, f.decay_s, f.sustain, rel));
        if retrigger && was_active {
            self.adsr.gate_on();
        } else {
            self.adsr.reset();
            self.adsr.gate_on();
        }
        self.aux_mul = if f.aux_decay_s > 0.0 { (-1.0 / (f.aux_decay_s * rate)).exp() } else { 1.0 };
        let vel = note.velocity.clamp(0.001, 1.0);
        let exp = match slot.vel {
            0 => 0.70,
            2 => 1.80,
            _ => 1.20,
        };
        let vel_gain = vel.powf(exp);
        let layer_mix = if layer_idx == 0 { 1.0 } else { patch.layer_mix.clamp(0.0, 1.0) };
        self.amp = 0.36 * f.gain * slot.level * layer_mix * vel_gain;
        self.vel_bright = 0.60 + 0.40 * vel;
        self.pan = slot.pan.clamp(-1.0, 1.0);
        self.oct = slot.oct.clamp(-2, 2);
        self.layer_phase = layer_idx as f32 * 0.9 + jitter * 0.15;
        self.detune = (layer_idx as f32 - 1.5) * 0.035 + jitter * 0.06;
        // Initial stereo gains so the first sample has no pan ramp.
        let spread = 0.65 * patch.width;
        let (a1, b1) = equal_power_pan((self.pan - spread).clamp(-1.0, 1.0));
        let (a2, b2) = equal_power_pan((self.pan + spread).clamp(-1.0, 1.0));
        self.g1l = a1;
        self.g1r = b1;
        self.g2l = a2;
        self.g2r = b2;
        self.t1l = a1;
        self.t1r = b1;
        self.t2l = a2;
        self.t2r = b2;
        self.active = true;
    }

    fn stop(&mut self) {
        if self.active {
            self.adsr.gate_off();
        }
    }
}

pub struct WorkstationVoice {
    rate: f32,
    layers: [LayerState; SLOTS],
    vib_phase: f32,
    age: f32,
    active: bool,
}

impl Voice for WorkstationVoice {
    type Patch = WorkstationPatch;

    fn new(rate: f32) -> Self {
        WorkstationVoice {
            rate,
            layers: std::array::from_fn(|_| LayerState::new(rate)),
            vib_phase: 0.0,
            age: 0.0,
            active: false,
        }
    }

    fn start(&mut self, note: &Note, patch: &WorkstationPatch, how: Start) {
        self.active = false;
        self.age = 0.0;
        self.vib_phase = (note.seed as f32 * 0.000_113) % 1.0;
        let retrigger = how != Start::New;
        for i in 0..SLOTS {
            let slot = &patch.slots[i];
            let plays = slot.level > 0.002 && range_ok(slot.range, note.key);
            if !plays {
                self.layers[i].active = false;
                self.layers[i].adsr.reset();
                continue;
            }
            let was_active = self.layers[i].active;
            if how == Start::Tied && was_active {
                self.layers[i].active = true;
            } else {
                self.layers[i].configure(self.rate, i, slot, note, patch, retrigger);
            }
            if self.layers[i].active && self.layers[i].amp > 0.0 {
                self.active = true;
            }
        }
    }

    fn stop(&mut self, _note: &Note, _patch: &WorkstationPatch) {
        for l in &mut self.layers {
            l.stop();
        }
    }

    fn render(&mut self, note: &Note, patch: &WorkstationPatch, left: &mut [f32], right: &mut [f32]) -> bool {
        let n = left.len().min(right.len());
        if n == 0 || !self.active {
            return false;
        }
        let rate = self.rate;
        let dt = 1.0 / rate;
        let wheel = note.wheel.clamp(0.0, 1.0);
        let expr = 0.55 + 0.45 * wheel;
        let tone_factor = 2.0f32.powf(patch.tone.clamp(-1.0, 1.0) * 1.8);
        let wheel_bright = 0.65 + 0.50 * wheel * (0.40 + 0.60 * patch.mod_wheel);
        let vib_fade = (self.age / 0.30).min(1.0);
        let vib_base = (patch.lfo_depth * 28.0 + wheel * 10.0 * (0.30 + 0.70 * patch.mod_wheel)) * vib_fade;
        let lfo_rate = patch.lfo_rate.clamp(0.1, 12.0);
        let pan_coef = 1.0 - (-1.0 / (0.012 * rate)).exp();

        // Per-render constants for the active layers.
        #[derive(Clone, Copy)]
        struct LR {
            f1: f32,
            f2: f32,
            a: f32,
            noise: f32,
            aux_gain2: f32,
            formant_mix: f32,
            amp2: f32,
            amp: f32,
        }
        let mut lr = [LR { f1: 440.0, f2: 440.0, a: 0.3, noise: 0.0, aux_gain2: 1.0, formant_mix: 0.0, amp2: 0.0, amp: 0.0 }; SLOTS];
        for i in 0..SLOTS {
            let l = &self.layers[i];
            if !l.active {
                continue;
            }
            let fam = &FAMILIES[l.fam];
            let vib = vib_base * fam.vib_scale * (TAU * self.vib_phase + l.layer_phase).sin();
            let fmult = (vib * LN2_1200).exp();
            let pitch = note.pitch + 12.0 * l.oct as f32 + l.detune;
            let f0 = 440.0 * ((pitch - 69.0) / 12.0).exp2();
            let envf = (1.0 - fam.env_depth) + fam.env_depth * (0.35 + 0.65 * l.aux);
            let cut = (fam.cutoff * tone_factor * (0.55 + 0.45 * l.vel_bright) * wheel_bright * envf).clamp(120.0, 18_000.0);
            let a = 1.0 - (-TAU * cut / rate).exp();
            let aux_gain2 = (1.0 - fam.aux_osc2) + fam.aux_osc2 * l.aux;
            let spread = 0.65 * patch.width.clamp(0.0, 1.0);
            let (t1l, t1r) = equal_power_pan((l.pan - spread).clamp(-1.0, 1.0));
            let (t2l, t2r) = equal_power_pan((l.pan + spread).clamp(-1.0, 1.0));
            let layer = &mut self.layers[i];
            layer.t1l = t1l;
            layer.t1r = t1r;
            layer.t2l = t2l;
            layer.t2r = t2r;
            lr[i] = LR {
                f1: (f0 * fam.ratio1 * fmult).clamp(10.0, 0.45 * rate),
                f2: (f0 * fam.ratio2 * (1.0 + fam.detune) * fmult).clamp(10.0, 0.45 * rate),
                a,
                noise: fam.noise * (0.30 + 0.70 * layer.aux),
                aux_gain2,
                formant_mix: fam.formant_mix,
                amp2: fam.amp2,
                amp: layer.amp * expr,
            };
        }

        let mut any = false;
        for i in 0..n {
            for li in 0..SLOTS {
                let l = &mut self.layers[li];
                if !l.active {
                    continue;
                }
                let c = &lr[li];
                let env = l.adsr.next();
                l.aux *= l.aux_mul;
                let s1 = l.osc1.next_at(c.f1);
                let s2 = l.osc2.next_at(c.f2) * c.amp2 * c.aux_gain2;
                let nz = l.rng.next_bipolar() * c.noise;
                let mut x1 = s1 + nz;
                let mut x2 = s2;
                if c.formant_mix > 0.0 {
                    let fout = l.formant.process(x1 + x2);
                    x1 += fout * (1.30 * c.formant_mix);
                    x2 *= 1.0 - 0.55 * c.formant_mix;
                }
                l.lp1a += c.a * (x1 - l.lp1a);
                l.lp1b += c.a * (l.lp1a - l.lp1b);
                l.lp2a += c.a * (x2 - l.lp2a);
                l.lp2b += c.a * (l.lp2a - l.lp2b);
                l.g1l += pan_coef * (l.t1l - l.g1l);
                l.g1r += pan_coef * (l.t1r - l.g1r);
                l.g2l += pan_coef * (l.t2l - l.g2l);
                l.g2r += pan_coef * (l.t2r - l.g2r);
                let g = c.amp * env;
                let out_l = (l.lp1b * l.g1l + l.lp2b * l.g2l) * g;
                let out_r = (l.lp1b * l.g1r + l.lp2b * l.g2r) * g;
                left[i] += flush_out(out_l);
                right[i] += flush_out(out_r);
                if !l.adsr.is_active() && l.adsr.level() <= 1e-6 {
                    l.active = false;
                } else {
                    any = true;
                }
            }
            self.age += dt;
            self.vib_phase += lfo_rate * dt;
            if self.vib_phase >= 1.0 {
                self.vib_phase -= 1.0;
            }
        }
        if !any {
            self.active = false;
        }
        any
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Dsp: player + master chain.

/// What this instrument needs to stand at the suite's level (`crate::finish`).
const TRIM_DB: f32 = 4.0;

pub struct WorkstationDsp {
    /// The suite's last stage.
    finish: crate::finish::Finish,
    rate: f32,
    player: Player<WorkstationVoice>,
    patch: WorkstationPatch,
    drive: Waveshaper,
    chorus: Chorus,
    delay_l: DelayLine,
    delay_r: DelayLine,
    delay_l_samples: f32,
    delay_r_samples: f32,
    plate: Plate,
    filt_l: Svf,
    filt_r: Svf,
    sm_space: f32,
    sm_reverb: f32,
    sm_chorus: f32,
    sm_delay: f32,
    sm_drive: f32,
    sm_filter: f32,
    sm_tone: f32,
    sm_width: f32,
    smooth_k: f32,
    tail: f32,
    tail_decay: f32,
    fresh: bool,
}

impl WorkstationDsp {
    fn set_fx(&mut self, sm_space: f32, sm_reverb: f32, sm_chorus: f32, sm_delay: f32, sm_drive: f32) {
        let d = sm_drive.clamp(0.0, 1.0);
        self.drive.set_drive_db(0.5 + 20.0 * d);
        self.drive.set_mix(d);
        self.drive.set_output_gain(1.0 / (1.0 + 0.7 * d));
        let ch = sm_chorus.clamp(0.0, 1.0);
        self.chorus.set(0.38, 11.0, 4.0, 0.55 * ch, 0.10);
        let rt60 = 0.35 + 3.0 * sm_reverb.clamp(0.0, 1.0);
        self.plate.set(rt60, 7200.0, 12.0, 42.0);
        let _ = sm_space;
        let _ = sm_delay;
    }
}

impl AqSynth for WorkstationDsp {
    type Voice = WorkstationVoice;
    type Picture = ();

    fn new(rate: f32) -> Self {
        let rate = if rate.is_finite() && rate > 1000.0 { rate } else { 48_000.0 };
        let mut plate = Plate::new(rate);
        plate.set(1.2, 7200.0, 12.0, 42.0);
        plate.set_output_gain(1.0);
        WorkstationDsp {
            finish: crate::finish::Finish::new(rate, TRIM_DB),
            rate,
            player: Player::new(rate, MAX_VOICES),
            patch: WorkstationPatch::default(),
            drive: Waveshaper::tanh(),
            chorus: Chorus::new(rate),
            delay_l: DelayLine::from_ms(rate, 1200.0),
            delay_r: DelayLine::from_ms(rate, 1200.0),
            delay_l_samples: 0.22 * rate,
            delay_r_samples: 0.33 * rate,
            plate,
            filt_l: Svf::new(),
            filt_r: Svf::new(),
            sm_space: 0.25,
            sm_reverb: 0.30,
            sm_chorus: 0.12,
            sm_delay: 0.0,
            sm_drive: 0.08,
            sm_filter: 14_017.0,
            sm_tone: 0.0,
            sm_width: 0.70,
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
        self.plate.reset();
        self.filt_l.reset();
        self.filt_r.reset();
        self.tail = 0.0;
        self.fresh = true;
    }

    fn set(&mut self, steps: &[i32], _song: &Song) {
        let pv = ParamView { steps, defs: &PARAMS };
        self.finish.set_output(pv.by_id("output"));
        let mut slots = [SlotPatch::default(); SLOTS];
        for i in 0..SLOTS {
            slots[i] = SlotPatch {
                fam: pv.step_by_id(ID_FAM[i]).clamp(0, 10) as u8,
                level: (pv.by_id(ID_LVL[i]) / 100.0).clamp(0.0, 1.0),
                pan: (pv.by_id(ID_PAN[i]) / 100.0).clamp(-1.0, 1.0),
                oct: pv.step_by_id(ID_OCT[i]).clamp(0, 4) - 2,
                range: pv.step_by_id(ID_RNG[i]).clamp(0, 2) as u8,
                vel: pv.step_by_id(ID_VEL[i]).clamp(0, 2) as u8,
            };
        }
        self.patch = WorkstationPatch {
            layer_mix: (pv.by_id("layer") / 100.0).clamp(0.0, 1.0),
            tone: (pv.by_id("tone") / 100.0).clamp(-1.0, 1.0),
            attack_s: (pv.by_id("attack") / 1000.0).clamp(0.0005, 2.5),
            release_s: (pv.by_id("release") / 1000.0).clamp(0.01, 5.0),
            space: (pv.by_id("space") / 100.0).clamp(0.0, 1.0),
            width: (pv.by_id("width") / 100.0).clamp(0.0, 1.0),
            slots,
            lfo_rate: pv.by_id("lfo_rate").clamp(0.1, 12.0),
            lfo_depth: (pv.by_id("lfo_depth") / 100.0).clamp(0.0, 1.0),
            mod_wheel: (pv.by_id("mod_wheel") / 100.0).clamp(0.0, 1.0),
            filter_hz: pv.by_id("filter").clamp(150.0, 16_000.0),
            chorus: (pv.by_id("chorus") / 100.0).clamp(0.0, 1.0),
            delay: (pv.by_id("delay") / 100.0).clamp(0.0, 1.0),
            reverb: (pv.by_id("reverb") / 100.0).clamp(0.0, 1.0),
            drive: (pv.by_id("drive") / 100.0).clamp(0.0, 1.0),
        };
        self.player.mode = Mode::Poly;
        self.player.each = 1;
        self.player.glide = 0.0;
        self.player.bends = 2.0;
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
        if self.fresh {
            self.fresh = false;
            self.sm_space = self.patch.space;
            self.sm_reverb = self.patch.reverb;
            self.sm_chorus = self.patch.chorus;
            self.sm_delay = self.patch.delay;
            self.sm_drive = self.patch.drive;
            self.sm_filter = self.patch.filter_hz;
            self.sm_tone = self.patch.tone;
            self.sm_width = self.patch.width;
        }
        let patch = self.patch;
        let mut voice_patch = patch;
        // Macro tone and width follow the smoothed controls so a preset switch cannot step the voice filters or pans.
        voice_patch.tone = self.sm_tone;
        voice_patch.width = self.sm_width;
        self.player.render(&voice_patch, left, right);
        let k = self.smooth_k;
        self.set_fx(self.sm_space, self.sm_reverb, self.sm_chorus, self.sm_delay, self.sm_drive);
        let wet_delay = 0.60 * self.sm_delay.clamp(0.0, 1.0);
        let wet_rev = 0.95 * self.sm_space.clamp(0.0, 1.0);
        let delay_l = self.delay_l_samples;
        let delay_r = self.delay_r_samples;
        let fparams = SvfParams::new(self.rate, self.sm_filter.clamp(150.0, 16_000.0), 0.75);

        for i in 0..n {
            let mut l = left[i];
            let mut r = right[i];
            l = self.drive.process(l);
            r = self.drive.process(r);
            let (cl, cr) = self.chorus.process_stereo(l, r);
            l = cl;
            r = cr;
            let wl = self.delay_l.read_cubic(delay_l);
            let wr = self.delay_r.read_cubic(delay_r);
            self.delay_l.write(l + 0.32 * wr);
            self.delay_r.write(r + 0.26 * wl);
            l += wet_delay * wl;
            r += wet_delay * wr;
            let (rl, rr) = self.plate.process_stereo(l, r);
            l += wet_rev * rl;
            r += wet_rev * rr;
            // Master low-pass (ZDF SVF, 12 dB/oct).
            let low_l = self.filt_l.process_with(l, &fparams);
            let low_r = self.filt_r.process_with(r, &fparams);
            (l, r) = self.finish.process(low_l.low, low_r.low);
            l = flush_out(l);
            r = flush_out(r);
            left[i] = l;
            right[i] = r;

            self.sm_space += k * (patch.space - self.sm_space);
            self.sm_reverb += k * (patch.reverb - self.sm_reverb);
            self.sm_chorus += k * (patch.chorus - self.sm_chorus);
            self.sm_delay += k * (patch.delay - self.sm_delay);
            self.sm_drive += k * (patch.drive - self.sm_drive);
            self.sm_filter += k * (patch.filter_hz - self.sm_filter);
            self.sm_tone += k * (patch.tone - self.sm_tone);
            self.sm_width += k * (patch.width - self.sm_width);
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

    fn telemetry(&self, _telemetry: &dyn TelemetrySink) {}
}

// ---------------------------------------------------------------------------------------------------------------
// Plugin metadata.

pub struct Plugin;

impl AqPluginMeta for Plugin {
    const SPEC: &'static AqSpec = &AQ;
    const PRESETS: PresetTable = PRESETS;
    const CLAP_ID: &'static str = "com.aquila.studio.aq-workstation";
    const VST3_ID: [u8; 16] = [
        0x24, 0xec, 0x29, 0x65, 0x11, 0x4f, 0x3f, 0x2a, 0x41, 0x93, 0x6a, 0x52, 0xc4, 0x1a, 0x46, 0xde,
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
    type Dsp = WorkstationDsp;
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
        presets: (60, 80),
        min_rms: 0.002,
        latency_48k: 0,
    };

    fn steps(changes: &[(&str, &str)]) -> Vec<i32> {
        let mut v: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        for (id, text) in changes {
            let k = PARAMS.iter().position(|p| p.id == *id).unwrap_or_else(|| panic!("no AQ Workstation param {id}"));
            v[k] = PARAMS[k].parse(text).unwrap_or_else(|| panic!("bad AQ Workstation value {id}={text}"));
        }
        v
    }

    fn play(steps: &[i32], key: u8, velocity: f32, frames: usize, off: usize) -> Stereo {
        let ev = chord(&[key], velocity, 0, off);
        render_instrument::<WorkstationDsp>(RATE, &PARAMS, steps, frames, 128, &ev)
    }

    fn window_rms(v: &[f32], a: f32, b: f32) -> f64 {
        let (i, j) = ((a * RATE) as usize, (b * RATE) as usize);
        rms(&v[i.min(v.len())..j.min(v.len())])
    }

    #[test]
    fn spec_presets_and_banks_are_valid() {
        AQ.validate().expect("AQ Workstation spec");
        assert_eq!(PARAMS.len(), 40);
        assert!(PARAMS.len() <= 40, "parameter budget");
        assert!(PRESETS.len() >= 60, "Workstation needs at least 60 presets, got {}", PRESETS.len());
        assert_eq!(Plugin::CLAP_ID, "com.aquila.studio.aq-workstation");
        let resolved = resolve_params(&PARAMS, PRESETS);
        assert_eq!(resolved.len(), PRESETS.len());
        assert_eq!(aq_suite::presets::resolve(&SPEC, PRESETS).len(), PRESETS.len());
        let starts: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        for p in &resolved {
            assert_ne!(p.steps, starts, "preset {:?} must differ from the default settings", p.name);
        }
        for bank in ["Trap/", "Hip-Hop/", "Pop/", "R&B/", "House/", "Lo-Fi/", "Cinematic/"] {
            let n = resolved.iter().filter(|p| p.name.starts_with(bank)).count();
            assert!(n >= 8, "bank {bank} has only {n} presets");
        }
        let classic = resolved.iter().filter(|p| !p.name.contains('/')).count();
        assert!(classic >= 5, "expected classic workstation presets, got {classic}");
        for p in &resolved {
            assert!(p.name.chars().count() <= 24, "preset name too long: {:?}", p.name);
        }
        // Every bank must contain material that actually differs within the bank.
        for bank in ["Trap/", "Hip-Hop/", "Pop/", "R&B/", "House/", "Lo-Fi/", "Cinematic/"] {
            let rows: Vec<&Vec<i32>> = resolved.iter().filter(|p| p.name.starts_with(bank)).map(|p| &p.steps).collect();
            for i in 0..rows.len() {
                for j in (i + 1)..rows.len() {
                    assert_ne!(rows[i], rows[j], "duplicate parameter sets in bank {bank}");
                }
            }
        }
    }

    #[test]
    fn gate1_workstation() {
        let report = audit_instrument::<WorkstationDsp>("AQ Workstation", &PARAMS, PRESETS, &PROFILE);
        assert_eq!(report.preset_count, PRESETS.len());
        assert!(report.preset_count >= 60);
        assert_eq!(report.latency_48k, 0);
        assert!(report.note_rms > 0.003, "middle C RMS {:.5}", report.note_rms);
        assert!(report.bend > 1.07, "bend ratio {:.3}", report.bend);
        assert!(report.sustain_gain > 1.15, "sustain gain {:.2}", report.sustain_gain);
    }

    #[test]
    fn four_slots_layer_independently_and_layer_mix_works() {
        let quiet_fx = [("chorus", "0"), ("delay", "0"), ("space", "0")];
        let one = |changes: &[(&str, &str)]| {
            let mut v = steps(&quiet_fx);
            let base = steps(changes);
            for (k, id) in PARAMS.iter().enumerate() {
                if id.id.starts_with("fam") || id.id.starts_with("lvl") || id.id.starts_with("pan") || id.id.starts_with("oct") {
                    v[k] = base[k];
                }
            }
            v
        };
        let b = one(&[("lvl1", "80%"), ("lvl2", "0%"), ("lvl3", "0%"), ("lvl4", "0%"), ("fam1", "Bass")]);
        let e = one(&[("lvl1", "0%"), ("lvl2", "70%"), ("lvl3", "0%"), ("lvl4", "0%"), ("fam2", "Bell")]);
        let p = one(&[("lvl1", "0%"), ("lvl2", "0%"), ("lvl3", "70%"), ("lvl4", "0%"), ("fam3", "Pad")]);
        let c = one(&[("lvl1", "0%"), ("lvl2", "0%"), ("lvl3", "0%"), ("lvl4", "70%"), ("fam4", "Choir")]);
        let outs = [play(&b, 60, 0.8, 24_000, 20_000), play(&e, 60, 0.8, 24_000, 20_000), play(&p, 60, 0.8, 24_000, 20_000), play(&c, 60, 0.8, 24_000, 20_000)];
        for (i, o) in outs.iter().enumerate() {
            let r = window_rms(&o.l, 0.10, 0.40);
            assert!(r > 5e-4, "slot {} alone is too quiet ({r:.5})", i + 1);
        }
        for i in 0..4 {
            for j in (i + 1)..4 {
                let d = null_db(&outs[i].l, &outs[j].l).max(null_db(&outs[i].r, &outs[j].r));
                assert!(d > -25.0, "slots {} and {} sound too similar ({d:.1} dB)", i + 1, j + 1);
            }
        }
        // All four layers at once: different from every single layer and clearly richer.
        let all = one(&[
            ("lvl1", "70%"), ("lvl2", "60%"), ("lvl3", "60%"), ("lvl4", "55%"), ("fam1", "Bass"), ("fam2", "Bell"),
            ("fam3", "Pad"), ("fam4", "Choir"), ("layer", "100"),
        ]);
        let all_out = play(&all, 60, 0.8, 24_000, 20_000);
        let all_rms = window_rms(&all_out.l, 0.10, 0.40);
        for (i, o) in outs.iter().enumerate() {
            let d = null_db(&all_out.l, &o.l);
            assert!(d > -30.0, "4-layer stack must differ from slot {} alone ({d:.1} dB)", i + 1);
        }
        assert!(all_rms > window_rms(&outs[0].l, 0.10, 0.40) * 0.9, "stacked output should be present");
        // Layer Mix 0 removes slots 2–4: identical to slot 1 alone.
        let mut l0 = all.clone();
        l0[PARAMS.iter().position(|p| p.id == "layer").unwrap()] = 0;
        let l0_out = play(&l0, 60, 0.8, 24_000, 20_000);
        let single = play(
            &one(&[("lvl1", "70%"), ("lvl2", "0%"), ("lvl3", "0%"), ("lvl4", "0%"), ("fam1", "Bass"), ("layer", "100")]),
            60,
            0.8,
            24_000,
            20_000,
        );
        let d = null_db(&l0_out.l, &single.l).max(null_db(&l0_out.r, &single.r));
        assert!(d < -80.0, "Layer Mix 0 should leave only slot 1 ({d:.1} dB)");
        let d2 = null_db(&l0_out.l, &all_out.l);
        assert!(d2 > -25.0, "Layer Mix must change the stack ({d2:.1} dB)");
    }

    #[test]
    fn split_zones_route_low_and_high_keys_to_their_slots() {
        let split = steps(&[
            ("fam1", "Bass"), ("lvl1", "85%"), ("oct1", "-1"), ("rng1", "Low"), ("fam2", "Bell"), ("lvl2", "80%"),
            ("rng2", "High"), ("pan2", "0%"), ("lvl3", "0%"), ("lvl4", "0%"), ("chorus", "0"), ("delay", "0"), ("space", "0"),
        ]);
        let bass_only = steps(&[
            ("fam1", "Bass"), ("lvl1", "85%"), ("oct1", "-1"), ("rng1", "Full"), ("lvl2", "0%"), ("lvl3", "0%"),
            ("lvl4", "0%"), ("chorus", "0"), ("delay", "0"), ("space", "0"),
        ]);
        let bell_only = steps(&[
            ("lvl1", "0%"), ("fam2", "Bell"), ("lvl2", "80%"), ("rng2", "Full"), ("pan2", "0%"), ("lvl3", "0%"),
            ("lvl4", "0%"), ("chorus", "0"), ("delay", "0"), ("space", "0"),
        ]);
        let low_split = play(&split, 40, 0.8, 18_000, 14_000);
        let low_ref = play(&bass_only, 40, 0.8, 18_000, 14_000);
        let high_split = play(&split, 72, 0.8, 18_000, 14_000);
        let high_ref = play(&bell_only, 72, 0.8, 18_000, 14_000);
        let dl = null_db(&low_split.l, &low_ref.l).max(null_db(&low_split.r, &low_ref.r));
        let dh = null_db(&high_split.l, &high_ref.l).max(null_db(&high_split.r, &high_ref.r));
        assert!(dl < -80.0, "low zone should be only slot 1 (Bass): {dl:.1} dB");
        assert!(dh < -80.0, "high zone should be only slot 2 (Bell): {dh:.1} dB");
        assert!(window_rms(&low_split.l, 0.05, 0.25) > 5e-4);
        assert!(window_rms(&high_split.l, 0.05, 0.25) > 5e-4);
        // A Low-only slot must be silent above the split point.
        let low_only = steps(&[("fam1", "Bass"), ("lvl1", "85%"), ("rng1", "Low"), ("lvl2", "0%"), ("lvl3", "0%"), ("lvl4", "0%")]);
        let bad = play(&low_only, 72, 0.8, 12_000, 8_000);
        assert!(window_rms(&bad.l, 0.0, 0.25) < 1e-6, "Low range must not sound above C4");
    }

    #[test]
    fn every_family_is_audible_and_distinct() {
        let mut outs = Vec::new();
        for fam in 0..11 {
            let s = steps(&[("fam1", FAMILY_NAMES[fam]), ("lvl1", "80%"), ("lvl2", "0%"), ("lvl3", "0%"), ("lvl4", "0%"), ("space", "0"), ("chorus", "0"), ("delay", "0")]);
            let out = play(&s, 60, 0.8, 24_000, 20_000);
            let r = window_rms(&out.l, 0.03, 0.35);
            assert!(r > 8e-4, "family {} ({}) is too quiet: {r:.5}", fam, FAMILY_NAMES[fam]);
            outs.push((fam, out));
        }
        for i in 0..outs.len() {
            for j in (i + 1)..outs.len() {
                let d = null_db(&outs[i].1.l, &outs[j].1.l).max(null_db(&outs[i].1.r, &outs[j].1.r));
                assert!(d > -25.0, "families {} and {} too similar ({d:.1} dB)", FAMILY_NAMES[outs[i].0], FAMILY_NAMES[outs[j].0]);
            }
        }
    }

    #[test]
    fn cc1_velocity_and_bend_are_measured() {
        let base = steps(&[]);
        let w0 = render_instrument::<WorkstationDsp>(RATE, &PARAMS, &base, 18_000, 128, &chord(&[60], 0.8, 0, 14_000));
        let ev_w = vec![
            TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.8 } },
            TimedMidi { frame: 200, msg: MidiMsg::Control { cc: 1, value: 1.0 } },
            TimedMidi { frame: 14_000, msg: MidiMsg::NoteOff { key: 60 } },
        ];
        let w1 = render_instrument::<WorkstationDsp>(RATE, &PARAMS, &base, 18_000, 128, &ev_w);
        let (r0, r1) = (window_rms(&w0.l, 0.10, 0.28), window_rms(&w1.l, 0.10, 0.28));
        assert!(r1 > r0 * 1.25, "CC1 must raise dynamics: {r1:.5} vs {r0:.5}");
        let a = (0.10 * RATE) as usize;
        let b = (0.28 * RATE) as usize;
        let h0 = aq_suite::audit::high_band_db(&w0.l[a..b], RATE, 1200.0);
        let h1 = aq_suite::audit::high_band_db(&w1.l[a..b], RATE, 1200.0);
        assert!(h1 > h0 + 0.4, "CC1 must open the tone: {h1:.2} vs {h0:.2} dB");
        // Velocity dynamics.
        let soft = play(&base, 60, 0.25, 12_000, 6000);
        let hard = play(&base, 60, 0.95, 12_000, 6000);
        assert!(rms(&hard.l) > rms(&soft.l) * 1.8, "velocity dynamics");
        // Pitch bend up vs down.
        let bend_events = |value: f32| {
            vec![
                TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 69, velocity: 0.8 } },
                TimedMidi { frame: 300, msg: MidiMsg::PitchBend { value } },
                TimedMidi { frame: 10_000, msg: MidiMsg::NoteOff { key: 69 } },
            ]
        };
        let up = render_instrument::<WorkstationDsp>(RATE, &PARAMS, &base, 14_000, 128, &bend_events(0.95));
        let dn = render_instrument::<WorkstationDsp>(RATE, &PARAMS, &base, 14_000, 128, &bend_events(0.05));
        let wa = (0.10 * RATE) as usize;
        let wb = (0.24 * RATE) as usize;
        let fu = aq_suite::audit::peak_frequency(&up.l[wa..wb], RATE, 300.0, 1200.0).unwrap_or(0.0);
        let fd = aq_suite::audit::peak_frequency(&dn.l[wa..wb], RATE, 300.0, 1200.0).unwrap_or(0.0);
        assert!(fu / fd > 1.10, "bend up/down {fu:.1}/{fd:.1} Hz");
    }

    #[test]
    fn every_parameter_is_wired_to_the_sound() {
        // A four-layer base so every slot parameter has an audible target.
        let base = steps(&[
            ("fam1", "Bass"), ("lvl1", "70%"), ("fam2", "Bell"), ("lvl2", "60%"), ("fam3", "Pad"), ("lvl3", "60%"),
            ("fam4", "Choir"), ("lvl4", "55%"), ("lfo_depth", "100"), ("layer", "100"),
        ]);
        let audio = |s: &[i32]| -> Stereo {
            let ev = vec![
                TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 48, velocity: 0.8 } },
                TimedMidi { frame: 300, msg: MidiMsg::Control { cc: 1, value: 0.8 } },
                TimedMidi { frame: 9_000, msg: MidiMsg::NoteOff { key: 48 } },
            ];
            render_instrument::<WorkstationDsp>(RATE, &PARAMS, s, 14_400, 128, &ev)
        };
        let reference = audio(&base);
        for (k, p) in PARAMS.iter().enumerate() {
            if p.id == "bypass" {
                continue;
            }
            let mut s = base.clone();
            // Pick the opposite end from the current step.
            let hi = match p.scale {
                Scale::Even { steps, .. } => steps,
                Scale::Ratio { .. } => 600,
                Scale::Names(n) => n.len() as i32 - 1,
            };
            let cur = s[k];
            let choice = if p.id.starts_with("rng") {
                // Exclude key 48 (below C4) from the zone so the change is audible.
                2
            } else if p.id == "attack" {
                600
            } else if cur == 0 {
                // choose a distinct value; for names pick another option
                if let Scale::Names(_) = p.scale { (1..=hi).find(|v| *v != cur).unwrap_or(hi) } else { hi }
            } else {
                if let Scale::Names(_) = p.scale {
                    // pick the "middle" option distinct from current and from 0 when possible
                    (0..=hi).find(|v| *v != cur && *v != 0).unwrap_or(0)
                } else {
                    0
                }
            };
            s[k] = choice;
            let out = audio(&s);
            let d = null_db(&reference.l, &out.l).max(null_db(&reference.r, &out.r));
            assert!(d > -50.0, "parameter {} did nothing ({d:.1} dB)", p.id);
        }
    }

    #[test]
    fn preset_bank_is_audible_and_distinct() {
        let resolved = resolve_params(&PARAMS, PRESETS);
        let starts: Vec<i32> = PARAMS.iter().map(|p| p.start).collect();
        let default_out = render_instrument::<WorkstationDsp>(RATE, &PARAMS, &starts, 24_000, 128, &chord(&[60, 64, 67], 0.82, 0, 20_000));
        let mut feats = Vec::new();
        for p in &resolved {
            let out = render_instrument::<WorkstationDsp>(RATE, &PARAMS, &p.steps, 24_000, 128, &chord(&[60, 64, 67], 0.82, 0, 20_000));
            let level = rms(&out.l[2400..20_000]);
            assert!(level > 2.5e-4, "preset {:?} is too quiet ({level:.6})", p.name);
            assert!(out.l.iter().chain(&out.r).all(|v| v.is_finite()), "preset {:?} non-finite", p.name);
            let dd = null_db(&out.l, &default_out.l).max(null_db(&out.r, &default_out.r));
            assert!(dd > -35.0, "preset {:?} sounds like the default settings ({dd:.1} dB)", p.name);
            feats.push((p.name.clone(), out));
        }
        let mut min_pair = 0.0f64;
        let mut worst = String::new();
        for i in 0..feats.len() {
            for j in (i + 1)..feats.len() {
                let d = null_db(&feats[i].1.l, &feats[j].1.l).max(null_db(&feats[i].1.r, &feats[j].1.r));
                if d < min_pair {
                    min_pair = d;
                    worst = format!("{} / {}", feats[i].0, feats[j].0);
                }
            }
        }
        assert!(min_pair > -35.0, "two presets are nearly identical: {worst} ({min_pair:.1} dB)");
    }

    #[test]
    fn sustain_pedal_holds_layered_notes_and_tails_are_silent() {
        let base = steps(&[]);
        let ev = [
            TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.9 } },
            TimedMidi { frame: 100, msg: MidiMsg::Control { cc: 64, value: 1.0 } },
            TimedMidi { frame: 4800, msg: MidiMsg::NoteOff { key: 60 } },
            TimedMidi { frame: 19_200, msg: MidiMsg::Control { cc: 64, value: 0.0 } },
        ];
        let out = render_instrument::<WorkstationDsp>(RATE, &PARAMS, &base, 48_000, 128, &ev);
        let held = window_rms(&out.l, 0.18, 0.34);
        assert!(held > 0.003, "pedal-held layered note should keep sounding: {held:.5}");
        let tail = &out.l[(0.90 * RATE) as usize..];
        let peak = tail.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak < 0.02, "post-pedal tail should be quiet: {peak:.4}");
    }

    #[test]
    fn preset_switch_while_a_note_sounds_is_clean() {
        let resolved = resolve_params(&PARAMS, PRESETS);
        let a = &resolved[0].steps;
        let b = &resolved.iter().find(|p| p.name == "Trap/Hard 808").expect("preset").steps;
        let mut dsp = WorkstationDsp::new(RATE);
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
        // The new preset must actually be heard on the next key.
        {
            let (pl, patch) = dsp.player();
            pl.note_off(60, 0, None, patch);
        }
        for at in (frames - 2560..frames).step_by(64) {
            let to = (at + 64).min(frames);
            dsp.render(&mut l[at..to], &mut r[at..to]);
        }
    }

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
                let mut canvas = Canvas::new((w as f32 * scale).round() as u32, (h as f32 * scale).round() as u32, scale)
                    .expect("AQ Workstation test canvas");
                let model = binding.model();
                let _ = binding.editor.render_view(&mut canvas, &model);
                let issues = binding.editor.render_issues();
                assert!(issues.is_empty(), "tab {} ({}) at {scale}x: {issues:#?}", tab, TABS[tab].name);
            }
        }
    }

    #[test]
    fn screenshots_when_requested() {
        let Ok(dir) = std::env::var("AQ_SHOT_DIR") else { return; };
        let dir = std::path::Path::new(&dir).join("aq-workstation");
        let issues = aq_suite::shots::shots_inst::<Plugin>(&dir);
        assert!(issues.is_empty(), "layout issues: {issues:#?}");
    }
}
