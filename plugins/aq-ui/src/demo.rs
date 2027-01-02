// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! Canonical demonstration specs, one per window size: a compact FX, a standard FX, a flagship EQ and an instrument.
//! They are the working examples plugin authors copy, and the fixtures of the headless screenshot / layout tests.
//!
//! Each module exposes `PARAMS`, `PRESETS`, `SPEC` / `AQ` (from [`aq_spec!`](crate::aq_spec)), and `binding()` which
//! returns a ready-to-edit [`AqBinding`] (parameters + shared + editor + telemetry).

use crate::editor::AqBinding;
use crate::preset::AqPresetBank;
use crate::spec::{AqLayout, AqSpec, AqTab, EqBand, Readout, Visualizer};
use crate::{Param, Scale};

/// One demo plugin: stable slug for file names, its frozen spec and a fresh binding.
pub struct Demo {
    pub slug: &'static str,
    pub spec: &'static AqSpec,
    pub binding: AqBinding,
}

impl Demo {
    fn new(slug: &'static str, spec: &'static AqSpec, presets: &[(&str, &[(&str, &str)])]) -> Demo {
        Demo { slug, spec, binding: AqBinding::new(spec, AqPresetBank::from_entries(spec, presets)) }
    }
}

/// Every demo, in size order: compact, standard, flagship, instrument.
pub fn demos() -> Vec<Demo> {
    vec![
        Demo::new("aq-auto-pan", &compact::AQ, compact::PRESETS),
        Demo::new("aq-analog-drive", &standard::AQ, standard::PRESETS),
        Demo::new("aq-dynamic-eq", &flagship::AQ, flagship::PRESETS),
        Demo::new("aq-grand-piano", &instrument::AQ, instrument::PRESETS),
    ]
}

use crate::control::{decibels, hertz, names, percent, switch, time};

// ---------------------------------------------------------------------------------------------------------------
// Compact FX: AQ Auto Pan (540 × 360, Modulation)

pub mod compact {
    use super::*;

    pub const PARAMS: [Param; 9] = [
        // Even scale in Hz with 2 decimals so sub-1 Hz rates read "0.25 Hz" instead of rounding to "0 Hz".
        Param { id: "rate", name: "Rate", scale: Scale::Even { min: 0.05, max: 8.0, steps: 159, digits: 2, unit: " Hz", low: "" }, start: 4 },
        percent("depth", "Depth", 0, 100, 55),
        names("shape", "Shape", &["Sine", "Triangle", "Square", "Saw"], 0),
        percent("phase", "Phase", 0, 100, 0),
        names("mode", "Mode", &["Normal", "Inverted"], 0),
        switch("sync", "Sync", false),
        percent("mix", "Mix", 0, 100, 100),
        switch("delta", "Delta", false),
        crate::power("bypass"),
    ];

    pub const PRESETS: &[(&str, &[(&str, &str)])] = &[
        ("Slow Drift", &[("rate", "0.25"), ("depth", "35"), ("shape", "Sine")]),
        ("Wide Swoosh", &[("rate", "0.5"), ("depth", "70"), ("shape", "Triangle"), ("mode", "Inverted"), ("mix", "80")]),
        ("Classic Pan", &[("rate", "1.0"), ("depth", "55"), ("shape", "Sine")]),
        ("Square Chop", &[("rate", "2.0"), ("depth", "85"), ("shape", "Square"), ("sync", "On")]),
        ("Saw Sweep", &[("rate", "0.8"), ("depth", "60"), ("shape", "Saw"), ("mode", "Inverted")]),
        ("Fast Trem", &[("rate", "6.0"), ("depth", "45"), ("shape", "Sine")]),
        ("Half Speed", &[("rate", "0.1"), ("depth", "90"), ("shape", "Triangle"), ("phase", "50"), ("sync", "On")]),
        ("Subtle Move", &[("rate", "0.3"), ("depth", "18"), ("shape", "Sine"), ("mix", "55")]),
    ];

    // 4 columns: Rate/Depth/Shape (2 cols) on the first row, Phase/Mode/Sync/Mix fill the second row exactly.
    pub const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Meter).with_columns(4);

    crate::aq_spec! {
        name: "AQ Auto Pan",
        short: "Auto Pan",
        about: "Rhythmic stereo auto-panner with four shapes and tempo sync",
        category: "Modulation",
        family: Modulation,
        size: Compact,
        params: PARAMS,
        layout: LAYOUT,
        macros: &[],
        tabs: &[],
        hq: None,
        power: Some("bypass"),
        keyboard: false,
        diagnostics: &[],
    }

    pub fn binding() -> AqBinding { AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS)) }
}

// ---------------------------------------------------------------------------------------------------------------
// Standard FX: AQ Analog Drive (680 × 440, Color)

pub mod standard {
    use super::*;

    pub const PARAMS: [Param; 11] = [
        percent("drive", "Drive", 0, 100, 20),
        names("character", "Character", &["Valve", "Tape", "Console", "Preamp", "Transformer"], 0),
        percent("bias", "Bias", 0, 100, 50),
        percent("sag", "Sag", 0, 100, 35),
        decibels("tilt", "Tilt", -12, 12, 0),
        percent("warmth", "Warmth", 0, 100, 40),
        percent("mix", "Mix", 0, 100, 100),
        decibels("output", "Output", -18, 6, 0),
        switch("delta", "Delta", false),
        names("hq", "Oversampling", &["1×", "2×", "4×"], 0),
        crate::power("bypass"),
    ];

    pub const PRESETS: &[(&str, &[(&str, &str)])] = &[
        ("Warm Tape", &[("drive", "12"), ("character", "Tape"), ("bias", "55"), ("warmth", "60")]),
        ("Valve Glow", &[("drive", "22"), ("character", "Valve"), ("bias", "62"), ("warmth", "75")]),
        ("Console Push", &[("drive", "18"), ("character", "Console"), ("tilt", "1.5"), ("output", "-1")]),
        ("Preamp Grit", &[("drive", "35"), ("character", "Preamp"), ("tilt", "2"), ("mix", "85")]),
        ("Iron Transformer", &[("drive", "28"), ("character", "Transformer"), ("bias", "58"), ("warmth", "80")]),
        ("Clean Lift", &[("drive", "8"), ("character", "Valve"), ("warmth", "40"), ("output", "1.5")]),
        ("Fuzzy Bass", &[("drive", "45"), ("character", "Tape"), ("bias", "40"), ("tilt", "-2"), ("mix", "70")]),
        ("Parallel Crunch", &[("drive", "30"), ("character", "Console"), ("bias", "48"), ("mix", "55")]),
        ("Air & Silk", &[("drive", "10"), ("character", "Transformer"), ("bias", "54"), ("tilt", "3"), ("output", "-1")]),
        ("Lo-Fi Crush", &[("drive", "55"), ("character", "Tape"), ("bias", "35"), ("output", "-3")]),
    ];

    // 4 columns × 2 full rows: [Drive, Character, Bias, Sag] / [Tilt, Warmth, Mix, Output].
    pub const LAYOUT: AqLayout = AqLayout::stacked(Visualizer::Scope).with_columns(4);

    crate::aq_spec! {
        name: "AQ Analog Drive",
        short: "Analog Drive",
        about: "Five-model analog saturation with tilt, mix and oversampling",
        category: "Color",
        family: Color,
        size: Standard,
        params: PARAMS,
        layout: LAYOUT,
        macros: &[],
        tabs: &[],
        hq: Some("hq"),
        power: Some("bypass"),
        keyboard: false,
        diagnostics: &[],
    }

    pub fn binding() -> AqBinding { AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS)) }
}

// ---------------------------------------------------------------------------------------------------------------
// Flagship EQ: AQ Dynamic EQ (860 × 520, Eq)

pub mod flagship {
    use super::*;

    pub const PARAMS: [Param; 14] = [
        decibels("low_gain", "Low Gain", -18, 18, 0),
        hertz("low_freq", "Low Freq", 20.0, 500.0, 300),
        decibels("bell_gain", "Bell Gain", -18, 18, 2),
        hertz("bell_freq", "Bell Freq", 100.0, 8000.0, 316),
        Param { id: "bell_q", name: "Bell Q", scale: Scale::Even { min: 0.3, max: 6.0, steps: 57, digits: 1, unit: "", low: "" }, start: 8 },
        decibels("high_gain", "High Gain", -18, 18, 0),
        hertz("high_freq", "High Freq", 1000.0, 20000.0, 416),
        decibels("threshold", "Threshold", -48, 0, -24),
        names("ratio", "Ratio", &["2:1", "4:1", "8:1", "12:1"], 1),
        time("attack", "Attack", 1.0, 100.0, 300),
        time("release", "Release", 20.0, 800.0, 291),
        switch("delta", "Delta", false),
        switch("hq", "HQ", false),
        crate::power("bypass"),
    ];

    pub const BANDS: &[EqBand] = &[
        EqBand::low_shelf("low_freq", "low_gain"),
        EqBand::peaking("bell_freq", "bell_gain", "bell_q"),
        EqBand::high_shelf("high_freq", "high_gain"),
    ];

    pub const READS: &[Readout] = &[Readout::Gr, Readout::OutLevel];

    pub const PRESETS: &[(&str, &[(&str, &str)])] = &[
        ("Gentle Tilt", &[("low_gain", "1.5"), ("bell_gain", "0"), ("high_gain", "0.5"), ("ratio", "4:1"), ("attack", "10 ms"), ("release", "120 ms")]),
        ("Warm Low", &[("low_gain", "3"), ("low_freq", "80"), ("bell_gain", "1.5"), ("bell_freq", "250"), ("bell_q", "0.8")]),
        ("Air Lift", &[("high_gain", "4"), ("high_freq", "9000"), ("bell_gain", "1"), ("bell_freq", "5500")]),
        ("Vocal Debox", &[("bell_gain", "-3.5"), ("bell_freq", "320"), ("bell_q", "2.4"), ("threshold", "-28"), ("ratio", "4:1")]),
        ("De-Ess Dynam", &[("bell_gain", "-4"), ("bell_freq", "6500"), ("bell_q", "2.8"), ("threshold", "-30"), ("ratio", "8:1"), ("attack", "3 ms"), ("release", "80 ms")]),
        ("Kick Punch", &[("low_gain", "4"), ("low_freq", "70"), ("bell_gain", "-2"), ("bell_freq", "350"), ("threshold", "-22"), ("ratio", "4:1")]),
        ("Master Glue", &[("low_gain", "1"), ("high_gain", "1.5"), ("threshold", "-18"), ("ratio", "2:1"), ("attack", "20 ms"), ("release", "250 ms")]),
        ("Tight Low End", &[("low_gain", "-2"), ("low_freq", "90"), ("bell_gain", "0"), ("high_gain", "0")]),
        ("Bright Presence", &[("bell_gain", "3"), ("bell_freq", "3000"), ("bell_q", "0.9"), ("high_gain", "2.5"), ("high_freq", "12000")]),
        ("Surgical Mid", &[("bell_gain", "-4.5"), ("bell_freq", "1000"), ("bell_q", "4.5"), ("threshold", "-26"), ("ratio", "8:1")]),
    ];

    pub const LAYOUT: AqLayout = AqLayout::split(Visualizer::EqCurve, 0.46).with_eq_bands(BANDS).with_readouts(READS).with_columns(4);

    crate::aq_spec! {
        name: "AQ Dynamic EQ",
        short: "Dynamic EQ",
        about: "Three-band dynamic EQ with a parameter-driven response curve",
        category: "EQ",
        family: Eq,
        size: Flagship,
        params: PARAMS,
        layout: LAYOUT,
        macros: &[],
        tabs: &[],
        hq: Some("hq"),
        power: Some("bypass"),
        keyboard: false,
        diagnostics: &[],
    }

    pub fn binding() -> AqBinding { AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS)) }
}

// ---------------------------------------------------------------------------------------------------------------
// Instrument: AQ Grand Piano (920 × 580, Piano)

pub mod instrument {
    use super::*;

    pub const PARAMS: [Param; 29] = [
        // Easy View macros (0..6)
        percent("tone", "Tone", -100, 100, 0),
        time("attack", "Attack", 1.0, 200.0, 235),
        time("release", "Release", 50.0, 4000.0, 285),
        percent("space", "Space", 0, 100, 25),
        percent("motion", "Motion", 0, 100, 15),
        percent("width", "Width", 0, 100, 60),
        // Edit tab (6..18)
        percent("hammer", "Hammer", 0, 100, 45),
        percent("felt", "Felt", 0, 100, 30),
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
        // Mod tab (18..23)
        percent("mod_wheel", "Mod Wheel", 0, 100, 30),
        percent("aftertouch", "Aftertouch", 0, 100, 20),
        Param { id: "lfo_rate", name: "LFO Rate", scale: Scale::Even { min: 0.1, max: 8.0, steps: 79, digits: 1, unit: " Hz", low: "" }, start: 11 },
        percent("lfo_depth", "LFO Depth", 0, 100, 10),
        percent("vibrato", "Vibrato", 0, 100, 15),
        // FX tab (23..28)
        percent("chorus", "Chorus", 0, 100, 20),
        percent("delay", "Delay", 0, 100, 0),
        percent("reverb", "Reverb", 0, 100, 25),
        percent("drive", "Drive", 0, 100, 10),
        percent("comp", "Comp", 0, 100, 15),
        // Power (28)
        crate::power("bypass"),
    ];

    pub const MACROS: &[&str] = &["tone", "attack", "release", "space", "motion", "width"];

    pub const TABS: &[AqTab] = &[
        AqTab::new(
            "Edit",
            &[
                "hammer", "felt", "lid", "strings", "resonance", "pedal", "velocity", "stretch", "room", "damper",
                "noise", "output",
            ],
        ),
        AqTab::new("Mod", &["mod_wheel", "aftertouch", "lfo_rate", "lfo_depth", "vibrato"]),
        AqTab::new("FX", &["chorus", "delay", "reverb", "drive", "comp"]),
    ];

    pub const PRESETS: &[(&str, &[(&str, &str)])] = &[
        ("Concert Grand", &[("tone", "0"), ("release", "400 ms"), ("space", "28"), ("hammer", "48"), ("felt", "25"), ("lid", "Open"), ("strings", "72"), ("resonance", "52"), ("pedal", "55"), ("velocity", "Natural"), ("stretch", "18"), ("room", "25"), ("damper", "40"), ("noise", "14"), ("output", "-1"), ("mod_wheel", "30"), ("aftertouch", "20"), ("lfo_rate", "1.2"), ("lfo_depth", "8"), ("vibrato", "12"), ("chorus", "12"), ("delay", "0"), ("reverb", "22"), ("drive", "8"), ("comp", "12")]),
        ("Felt Intimate", &[("tone", "-30"), ("attack", "14 ms"), ("release", "650 ms"), ("space", "40"), ("motion", "20"), ("width", "55"), ("hammer", "22"), ("felt", "82"), ("lid", "Closed"), ("strings", "55"), ("resonance", "60"), ("pedal", "65"), ("velocity", "Soft"), ("stretch", "14"), ("room", "30"), ("damper", "58"), ("noise", "22"), ("output", "-3"), ("reverb", "32"), ("comp", "18")]),
        ("Bright Pop", &[("tone", "22"), ("attack", "4 ms"), ("release", "300 ms"), ("space", "20"), ("motion", "10"), ("width", "70"), ("hammer", "65"), ("felt", "12"), ("lid", "Open"), ("strings", "80"), ("resonance", "45"), ("pedal", "45"), ("velocity", "Bright"), ("stretch", "22"), ("room", "22"), ("damper", "30"), ("noise", "10"), ("output", "0"), ("chorus", "8"), ("reverb", "18"), ("comp", "22")]),
        ("Cinematic Hall", &[("tone", "-10"), ("attack", "10 ms"), ("release", "1500 ms"), ("space", "78"), ("motion", "30"), ("width", "88"), ("felt", "48"), ("lid", "Open"), ("strings", "75"), ("resonance", "70"), ("pedal", "75"), ("room", "65"), ("reverb", "62"), ("delay", "18"), ("chorus", "20")]),
        ("Jazz Club", &[("tone", "-12"), ("release", "520 ms"), ("space", "34"), ("motion", "24"), ("hammer", "38"), ("felt", "52"), ("lid", "Half"), ("strings", "64"), ("resonance", "58"), ("pedal", "50"), ("velocity", "Natural"), ("room", "42"), ("reverb", "28"), ("comp", "16")]),
        ("Ballad Soft", &[("tone", "-18"), ("attack", "10 ms"), ("release", "900 ms"), ("space", "52"), ("motion", "18"), ("width", "68"), ("felt", "68"), ("lid", "Half"), ("strings", "62"), ("pedal", "68"), ("velocity", "Soft"), ("room", "38"), ("reverb", "42"), ("delay", "12")]),
        ("Studio Close", &[("tone", "8"), ("release", "320 ms"), ("space", "12"), ("motion", "8"), ("hammer", "58"), ("felt", "18"), ("lid", "Closed"), ("strings", "60"), ("resonance", "35"), ("pedal", "40"), ("velocity", "Natural"), ("room", "10"), ("noise", "8"), ("comp", "20")]),
        ("Wide Ambient", &[("tone", "-8"), ("release", "1800 ms"), ("space", "82"), ("motion", "42"), ("width", "95"), ("felt", "60"), ("strings", "78"), ("resonance", "78"), ("pedal", "80"), ("room", "70"), ("reverb", "68"), ("delay", "28"), ("chorus", "32")]),
        ("Honky Tonk", &[("tone", "18"), ("release", "280 ms"), ("space", "18"), ("motion", "28"), ("hammer", "72"), ("felt", "8"), ("lid", "Open"), ("strings", "58"), ("resonance", "40"), ("pedal", "35"), ("velocity", "Bright"), ("stretch", "65"), ("room", "24"), ("drive", "25"), ("comp", "18")]),
        ("Glass Bells", &[("tone", "35"), ("attack", "2 ms"), ("release", "1400 ms"), ("space", "62"), ("motion", "36"), ("width", "82"), ("hammer", "55"), ("felt", "5"), ("lid", "Open"), ("strings", "85"), ("resonance", "72"), ("pedal", "70"), ("velocity", "Bright"), ("room", "55"), ("reverb", "48"), ("delay", "24")]),
        ("Warm Parlor", &[("tone", "-22"), ("release", "560 ms"), ("space", "30"), ("motion", "16"), ("hammer", "30"), ("felt", "72"), ("lid", "Half"), ("strings", "58"), ("resonance", "56"), ("pedal", "50"), ("room", "36"), ("noise", "26"), ("output", "-2"), ("reverb", "30")]),
        ("Neo Soul", &[("tone", "-8"), ("attack", "8 ms"), ("release", "480 ms"), ("space", "32"), ("motion", "22"), ("width", "66"), ("hammer", "40"), ("felt", "50"), ("lid", "Half"), ("strings", "68"), ("resonance", "60"), ("pedal", "58"), ("velocity", "Soft"), ("room", "34"), ("chorus", "28"), ("drive", "14"), ("comp", "24")]),
        ("Gospel Bright", &[("tone", "28"), ("attack", "3 ms"), ("release", "360 ms"), ("space", "24"), ("motion", "12"), ("width", "74"), ("hammer", "70"), ("felt", "10"), ("lid", "Open"), ("strings", "82"), ("resonance", "50"), ("pedal", "50"), ("velocity", "Bright"), ("room", "26"), ("reverb", "24"), ("comp", "20")]),
        ("Dark Score", &[("tone", "-35"), ("attack", "16 ms"), ("release", "1600 ms"), ("space", "70"), ("motion", "38"), ("width", "90"), ("hammer", "26"), ("felt", "78"), ("lid", "Closed"), ("strings", "62"), ("resonance", "82"), ("pedal", "78"), ("room", "60"), ("reverb", "58"), ("delay", "22"), ("drive", "18")]),
        ("Lo-Fi Tape", &[("tone", "-16"), ("release", "620 ms"), ("space", "40"), ("motion", "34"), ("width", "58"), ("felt", "66"), ("lid", "Half"), ("strings", "56"), ("resonance", "62"), ("pedal", "60"), ("stretch", "48"), ("room", "28"), ("noise", "55"), ("output", "-2"), ("drive", "32"), ("chorus", "24"), ("comp", "26")]),
        ("Intimate Whisper", &[("tone", "-25"), ("attack", "12 ms"), ("release", "800 ms"), ("space", "46"), ("motion", "14"), ("width", "50"), ("hammer", "18"), ("felt", "88"), ("lid", "Closed"), ("strings", "50"), ("resonance", "64"), ("pedal", "62"), ("velocity", "Soft"), ("room", "36"), ("noise", "30"), ("output", "-4"), ("reverb", "34")]),
        ("Pop Anthem", &[("tone", "20"), ("attack", "3 ms"), ("release", "340 ms"), ("space", "30"), ("motion", "16"), ("width", "78"), ("hammer", "72"), ("felt", "10"), ("lid", "Open"), ("strings", "84"), ("resonance", "48"), ("pedal", "48"), ("velocity", "Bright"), ("room", "24"), ("comp", "32"), ("drive", "12"), ("reverb", "26")]),
        ("Classical Solo", &[("tone", "0"), ("attack", "6 ms"), ("release", "420 ms"), ("space", "30"), ("motion", "10"), ("width", "60"), ("hammer", "46"), ("felt", "30"), ("lid", "Open"), ("strings", "70"), ("resonance", "54"), ("pedal", "52"), ("velocity", "Natural"), ("room", "30"), ("reverb", "24"), ("comp", "8")]),
        ("Strings Layer", &[("tone", "6"), ("release", "1000 ms"), ("space", "58"), ("motion", "26"), ("width", "86"), ("strings", "92"), ("resonance", "68"), ("pedal", "72"), ("room", "48"), ("reverb", "46"), ("chorus", "34")]),
        ("Night Lounge", &[("tone", "-12"), ("release", "700 ms"), ("space", "44"), ("motion", "20"), ("width", "64"), ("hammer", "34"), ("felt", "58"), ("lid", "Half"), ("strings", "62"), ("resonance", "62"), ("pedal", "64"), ("velocity", "Soft"), ("room", "38"), ("chorus", "22"), ("reverb", "36"), ("comp", "18")]),
        ("Toy Box", &[("tone", "30"), ("attack", "1 ms"), ("release", "220 ms"), ("space", "20"), ("motion", "24"), ("width", "54"), ("hammer", "80"), ("felt", "5"), ("lid", "Open"), ("strings", "48"), ("resonance", "36"), ("pedal", "30"), ("velocity", "Bright"), ("stretch", "40"), ("room", "18"), ("noise", "12"), ("chorus", "18")]),
        ("Velvet Low", &[("tone", "-28"), ("attack", "14 ms"), ("release", "900 ms"), ("space", "46"), ("motion", "18"), ("width", "72"), ("hammer", "24"), ("felt", "80"), ("lid", "Closed"), ("strings", "70"), ("resonance", "74"), ("pedal", "74"), ("velocity", "Soft"), ("room", "42"), ("reverb", "38"), ("comp", "22")]),
        ("Open Lid", &[("tone", "14"), ("attack", "5 ms"), ("release", "520 ms"), ("space", "42"), ("motion", "18"), ("width", "76"), ("hammer", "62"), ("felt", "14"), ("lid", "Open"), ("strings", "82"), ("resonance", "60"), ("pedal", "58"), ("velocity", "Bright"), ("room", "32"), ("reverb", "30"), ("delay", "10")]),
        ("Hydra Pad", &[("tone", "-4"), ("attack", "45 ms"), ("release", "2200 ms"), ("space", "88"), ("motion", "55"), ("width", "92"), ("hammer", "30"), ("felt", "70"), ("lid", "Half"), ("strings", "88"), ("resonance", "86"), ("pedal", "82"), ("room", "72"), ("reverb", "74"), ("delay", "34"), ("chorus", "40"), ("comp", "16")]),
    ];

    pub const LAYOUT: AqLayout = AqLayout::instrument((36, 84)).with_columns(7).with_visualizer(Visualizer::Scope);

    crate::aq_spec! {
        name: "AQ Grand Piano",
        short: "Grand Piano",
        about: "Concert grand and felt piano with resonance, pedal and room",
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

    pub fn binding() -> AqBinding { AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS)) }
}
