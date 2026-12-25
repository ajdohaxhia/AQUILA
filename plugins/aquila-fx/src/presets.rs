// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The factory presets of the effects, as a musician says them. They are kept as files among those of the other
//! plug-ins (`crates/os-session/factory-presets`), which this writes:
//! `AQUILA_WRITE_PRESETS=1 cargo test -p aquila-fx presets`.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::*;

type Presets = &'static [(&'static str, &'static [(&'static str, &'static str)])];

const GATE: Presets = &[
    ("Default", &[]),
    ("Drums/Tight snare", &[("threshold", "-28"), ("hysteresis", "6"), ("range", "-60"), ("attack", "0.1 ms"), ("hold", "40 ms"), ("release", "90 ms"), ("low_cut", "150 Hz")]),
    ("Drums/Kick on its own", &[("threshold", "-30"), ("hysteresis", "6"), ("range", "-50"), ("attack", "0.2 ms"), ("hold", "60 ms"), ("release", "140 ms"), ("high_cut", "400 Hz")]),
    ("Drums/Toms that ring", &[("threshold", "-32"), ("range", "-40"), ("attack", "0.3 ms"), ("hold", "150 ms"), ("release", "350 ms"), ("low_cut", "60 Hz"), ("high_cut", "2 kHz")]),
    ("Voice/Quiet room", &[("threshold", "-46"), ("hysteresis", "6"), ("range", "-12"), ("attack", "2 ms"), ("hold", "180 ms"), ("release", "300 ms"), ("low_cut", "100 Hz")]),
    ("Voice/Between the words", &[("threshold", "-40"), ("hysteresis", "5"), ("range", "-24"), ("attack", "1 ms"), ("hold", "120 ms"), ("release", "200 ms"), ("look", "1 ms"), ("low_cut", "100 Hz")]),
    ("Guitar/Amplifier hum", &[("threshold", "-55"), ("hysteresis", "8"), ("range", "Silent"), ("attack", "0.3 ms"), ("hold", "100 ms"), ("release", "250 ms")]),
    ("Side chain/Chopped by the drums", &[("threshold", "-30"), ("hysteresis", "2"), ("range", "Silent"), ("attack", "0.2 ms"), ("hold", "30 ms"), ("release", "40 ms")]),
    ("Side chain/Bass on the kick", &[("threshold", "-26"), ("range", "-40"), ("attack", "1 ms"), ("hold", "60 ms"), ("release", "180 ms"), ("high_cut", "200 Hz")]),
    ("Side chain/Under the voice", &[("mode", "Duck"), ("threshold", "-36"), ("range", "-7"), ("attack", "20 ms"), ("hold", "150 ms"), ("release", "400 ms")]),
    ("Side chain/Under the kick", &[("mode", "Duck"), ("threshold", "-26"), ("range", "-10"), ("attack", "1 ms"), ("hold", "20 ms"), ("release", "140 ms"), ("high_cut", "200 Hz")]),
];

const BUS_COMP: Presets = &[
    ("Default", &[]),
    ("Mix/Gentle", &[("threshold", "-16"), ("attack", "30"), ("makeup", "1.5"), ("low_cut", "90 Hz")]),
    ("Mix/Denser", &[("threshold", "-20"), ("ratio", "4:1"), ("attack", "10"), ("makeup", "3"), ("low_cut", "90 Hz"), ("range", "6")]),
    ("Drums/Punch", &[("threshold", "-22"), ("ratio", "4:1"), ("attack", "30"), ("release", "0.1"), ("makeup", "4"), ("low_cut", "80 Hz")]),
    ("Drums/Even", &[("threshold", "-24"), ("ratio", "4:1"), ("attack", "1"), ("release", "0.3"), ("makeup", "5")]),
    ("Drums/Crushed, blended in", &[("threshold", "-36"), ("ratio", "10:1"), ("attack", "0.3"), ("release", "0.1"), ("makeup", "14"), ("mix", "35"), ("low_cut", "Off")]),
    ("Voices/A choir as one", &[("threshold", "-24"), ("attack", "10"), ("makeup", "3"), ("low_cut", "120 Hz")]),
    ("Side chain/Pumping with the kick", &[("threshold", "-30"), ("ratio", "4:1"), ("attack", "1"), ("release", "0.3"), ("range", "10"), ("low_cut", "Off")]),
];

const SATURATOR: Presets = &[
    ("Default", &[]),
    ("Mix/A little tape", &[("drive", "4"), ("even", "10"), ("focus", "-10")]),
    ("Mix/Warm middle", &[("bands", "3 bands"), ("drive", "5"), ("low_drive", "-6"), ("mid_drive", "5"), ("high_drive", "-3"), ("even", "20")]),
    ("Voice/Warm", &[("drive", "7"), ("even", "40"), ("focus", "15")]),
    ("Voice/Broken radio", &[("character", "Crisp"), ("drive", "26"), ("focus", "60"), ("mix", "70")]),
    ("Bass/Growl", &[("bands", "3 bands"), ("character", "Diode"), ("drive", "16"), ("low_drive", "-12"), ("mid_drive", "8"), ("high_drive", "0"), ("high_level", "-4"), ("low_split", "120 Hz")]),
    ("Bass/Told on a phone", &[("drive", "18"), ("even", "50"), ("focus", "20"), ("mix", "60")]),
    ("Drums/Harder", &[("character", "Crisp"), ("drive", "10")]),
    ("Drums/In pieces", &[("character", "Fold"), ("drive", "18"), ("mix", "45")]),
    ("Synth/Metal", &[("character", "Fold"), ("drive", "24"), ("even", "30"), ("focus", "-20")]),
];

const LOW_END: Presets = &[
    ("Default", &[]),
    ("808/Lower", &[("range", "90 Hz"), ("sub", "-6"), ("harmonics", "35"), ("colour", "40"), ("low_cut", "20 Hz")]),
    ("808/Told on a phone", &[("range", "110 Hz"), ("sub", "Off"), ("harmonics", "80"), ("colour", "60")]),
    ("Kick/More weight", &[("range", "80 Hz"), ("sub", "-9"), ("harmonics", "10"), ("low_cut", "30 Hz")]),
    ("Bass/Full", &[("range", "120 Hz"), ("sub", "-14"), ("harmonics", "30")]),
    ("Bass/Clearer", &[("range", "130 Hz"), ("sub", "Off"), ("harmonics", "60"), ("colour", "35"), ("lows", "-3")]),
    ("Mix/For small speakers", &[("range", "110 Hz"), ("sub", "Off"), ("harmonics", "100"), ("lows", "-12"), ("low_cut", "40 Hz")]),
];

const WIDTH: Presets = &[
    ("Default", &[]),
    ("Voices/Behind the lead", &[("width", "90"), ("size", "Wide"), ("mono_below", "250 Hz"), ("punch", "20")]),
    ("Guitar/Two from one", &[("width", "100"), ("mono_below", "150 Hz"), ("punch", "10")]),
    ("Synth/Wide pad", &[("width", "120"), ("size", "Wide"), ("punch", "0")]),
    ("Drums/Room around the hit", &[("width", "60"), ("size", "Wide"), ("punch", "90")]),
    ("Mix/A little wider", &[("width", "15"), ("sides", "120")]),
    ("Mix/Narrower", &[("width", "0"), ("sides", "60")]),
];

const ROTOR: Presets = &[
    ("Default", &[]),
    ("Organ/Slow", &[("drive", "5")]),
    ("Organ/Fast", &[("speed", "Fast"), ("drive", "6")]),
    ("Organ/Stopped", &[("speed", "Stop"), ("drive", "8")]),
    ("Guitar/Lazy turn", &[("drive", "2"), ("depth", "80"), ("spread", "100"), ("mix", "70")]),
    ("Keys/Soft tremolo", &[("speed", "Fast"), ("drive", "0"), ("depth", "45"), ("spread", "60"), ("mix", "80")]),
    ("Voice/From an old cabinet", &[("speed", "Fast"), ("drive", "14"), ("depth", "60"), ("balance", "30")]),
];

/// The files of one effect's presets: a parameter list, which leaves what it does not name as in a new instance.
fn files<E: Effect>(presets: Presets) -> BTreeMap<String, String> {
    let spec = E::SPEC;
    presets.iter().map(|(name, set)| {
        let mut text = format!("OSPRESET 1\nplugin={0}\tid=clap:{1}\tformat=clap\tbody=params\n", spec.name, E::CLAP_ID);
        for (id, value) in *set {
            let k = spec.settings.iter().position(|s| s.id == *id).unwrap_or_else(|| panic!("{name}: {id}"));
            let step = (spec.parse)(k, value).unwrap_or_else(|| panic!("{name}: {id} {value}"));
            text.push_str(&format!("{} = {step}\n", spec.settings[k].name));
        }
        (format!("{name}.ospreset"), text)
    }).collect()
}

#[test]
fn the_factory_presets_are_the_ones_written_here() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../crates/os-session/factory-presets");
    let all = [
        (gate::SPEC.name, files::<gate::Gate>(GATE)),
        (bus_comp::SPEC.name, files::<bus_comp::BusComp>(BUS_COMP)),
        (saturator::SPEC.name, files::<saturator::Saturator>(SATURATOR)),
        (low_end::SPEC.name, files::<low_end::LowEnd>(LOW_END)),
        (width::SPEC.name, files::<width::Width>(WIDTH)),
        (rotor::SPEC.name, files::<rotor::Rotor>(ROTOR)),
    ];
    for (plugin, files) in all {
        for (name, text) in &files {
            let path = root.join(plugin).join(name);
            if std::env::var_os("AQUILA_WRITE_PRESETS").is_some() {
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(&path, text).unwrap();
            }
            // A checkout on Windows may turn the line ends.
            let there = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())).replace("\r\n", "\n");
            assert_eq!(&there, text, "{}", path.display());
        }
        let mut found = 0;
        for entry in std::fs::read_dir(root.join(plugin)).unwrap().map(|e| e.unwrap().path()) {
            found += if entry.is_dir() { std::fs::read_dir(entry).unwrap().count() } else { 1 };
        }
        assert_eq!(found, files.len(), "{plugin}: a file that is no preset of these");
    }
}
