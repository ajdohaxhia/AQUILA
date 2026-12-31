// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The factory presets of the effects, as a musician says them. They are kept as files among those of the other
//! plug-ins (`crates/os-session/factory-presets`), which this writes:
//! `AQUILA_WRITE_PRESETS=1 cargo test -p aquila-fx presets`.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::*;

pub(crate) type Presets = &'static [(&'static str, &'static [(&'static str, &'static str)])];

const DENOISE: Presets = &[
    ("Default", &[]),
    ("Voice/A little air", &[("amount", "30")]),
    ("Voice/Loud room", &[("amount", "70")]),
    ("Speech/Podcast", &[("amount", "60")]),
    ("Speech/Next to a computer", &[("amount", "80")]),
    ("Guitar/Amplifier hiss", &[("amount", "45")]),
];

/// Each as loud as the others on the same playing (`tests::the_rigs_are_as_loud_as_each_other`).
pub(crate) const PEDALS: Presets = &[
    ("Default", &[]),
    ("Clean/Clean glass", &[("head", "Clean"), ("gain", "35"), ("treble", "3"), ("presence", "2"), ("squeeze", "On"), ("hold", "35"), ("rooms", "20"), ("level", "1.6")]),
    ("Clean/Warm and round", &[("head", "Clean"), ("gain", "45"), ("bass", "3"), ("treble", "-5"), ("presence", "-4"), ("box", "Large"), ("mic", "70"), ("rooms", "14"), ("level", "-0.2")]),
    ("Clean/Sixteenths", &[("head", "Clean"), ("gain", "30"), ("squeeze", "On"), ("hold", "70"), ("middle", "-3"), ("treble", "4"), ("box", "Small"), ("room", "Off"), ("level", "6.1")]),
    ("Clean/Evening chorus", &[("head", "Clean"), ("gain", "35"), ("motion", "On"), ("rate", "0.6"), ("depth", "60"), ("echo", "On"), ("time", "420"), ("echoes", "26"), ("size", "60"), ("rooms", "30"), ("level", "2.2")]),
    ("Clean/Wave and reverb", &[("head", "Clean"), ("gain", "50"), ("motion", "On"), ("kind", "Tremolo"), ("rate", "5.5"), ("depth", "45"), ("size", "70"), ("rooms", "38"), ("treble", "3"), ("level", "1.4")]),
    ("Edge/Just breaking up", &[("head", "Edge"), ("gain", "35"), ("level", "1.4")]),
    ("Edge/Dusty road", &[("head", "Edge"), ("gain", "45"), ("squeeze", "On"), ("hold", "45"), ("treble", "3"), ("box", "Small"), ("echo", "On"), ("time", "115"), ("repeats", "8"), ("echoes", "34"), ("level", "-0.7")]),
    ("Edge/Slow blues", &[("head", "Edge"), ("gain", "65"), ("middle", "3"), ("mic", "45"), ("size", "50"), ("rooms", "26"), ("level", "-2.3")]),
    ("Edge/Bells and pads", &[("head", "Edge"), ("gain", "20"), ("echo", "On"), ("time", "480"), ("repeats", "50"), ("echoes", "45"), ("size", "95"), ("rooms", "46"), ("level", "1.1")]),
    ("Crunch/Garage crunch", &[("head", "Crunch"), ("gain", "45"), ("treble", "2"), ("box", "Medium"), ("level", "0.2")]),
    ("Crunch/Two chords and a shout", &[("head", "Crunch"), ("gain", "75"), ("middle", "2"), ("presence", "3"), ("box", "Large"), ("room", "Off"), ("level", "-0.6")]),
    ("Crunch/Seventies stack", &[("head", "Crunch"), ("gain", "58"), ("bass", "2"), ("box", "Large"), ("mic", "40"), ("rooms", "20"), ("level", "-0.5")]),
    ("Crunch/Slow phaser", &[("head", "Crunch"), ("gain", "50"), ("motion", "On"), ("kind", "Phaser"), ("rate", "0.4"), ("depth", "75"), ("level", "0.6")]),
    ("Lead/Singing lead", &[("head", "Lead"), ("gain", "45"), ("drive", "On"), ("pedal", "Warm"), ("push", "30"), ("echo", "On"), ("time", "390"), ("echoes", "30"), ("rooms", "22"), ("level", "-0.3")]),
    ("Lead/Over the mountains", &[("head", "Lead"), ("gain", "60"), ("middle", "3"), ("echo", "On"), ("time", "520"), ("repeats", "42"), ("echoes", "40"), ("size", "80"), ("rooms", "34"), ("level", "-0.8")]),
    ("Lead/Dust and fuzz", &[("head", "Edge"), ("gain", "40"), ("drive", "On"), ("pedal", "Fuzz"), ("push", "60"), ("tone", "40"), ("level", "-1.2")]),
    ("Lead/Endless note", &[("head", "Lead"), ("gain", "72"), ("squeeze", "On"), ("hold", "60"), ("treble", "-3"), ("mic", "50"), ("rooms", "24"), ("level", "-0.4")]),
    ("Heavy/Tight wall", &[("head", "High gain"), ("gain", "50"), ("threshold", "-48"), ("bass", "2"), ("box", "Large"), ("room", "Off"), ("level", "0.3")]),
    ("Heavy/Low and slow", &[("head", "High gain"), ("gain", "65"), ("bass", "5"), ("treble", "-2"), ("box", "Large"), ("mic", "55"), ("drive", "On"), ("pedal", "Fuzz"), ("push", "25"), ("level", "0.2")]),
    ("Heavy/Sharp and dry", &[("head", "High gain"), ("gain", "42"), ("drive", "On"), ("pedal", "Warm"), ("push", "10"), ("loud", "6"), ("threshold", "-44"), ("middle", "-3"), ("presence", "3"), ("room", "Off"), ("level", "0.5")]),
    ("Bass/Round bass", &[("head", "Bass"), ("gain", "30"), ("box", "Bass"), ("squeeze", "On"), ("hold", "50"), ("room", "Off"), ("level", "3.3")]),
    ("Bass/Bass with teeth", &[("head", "Bass"), ("gain", "68"), ("box", "Bass"), ("middle", "3"), ("treble", "3"), ("mic", "10"), ("room", "Off"), ("level", "-3.4")]),
    ("Bass/Picked and bright", &[("head", "Bass"), ("gain", "45"), ("box", "Bass"), ("squeeze", "On"), ("hold", "40"), ("treble", "5"), ("presence", "4"), ("mic", "0"), ("room", "Off")]),
    ("Bass/Fuzz bass", &[("head", "Bass"), ("gain", "35"), ("box", "Bass"), ("drive", "On"), ("pedal", "Fuzz"), ("push", "45"), ("tone", "35"), ("room", "Off"), ("level", "0.3")]),
];

const GATE: Presets = &[
    ("Default", &[]),
    ("Drums/Tight snare", &[("threshold", "-28"), ("hysteresis", "6"), ("range", "-60"), ("attack", "0.1 ms"), ("hold", "40 ms"), ("release", "90 ms"), ("low_cut", "150 Hz")]),
    ("Drums/Kick on its own", &[("threshold", "-30"), ("hysteresis", "6"), ("range", "-50"), ("attack", "0.2 ms"), ("hold", "60 ms"), ("release", "140 ms"), ("high_cut", "400 Hz")]),
    ("Drums/Toms that ring", &[("threshold", "-32"), ("range", "-40"), ("attack", "0.3 ms"), ("hold", "150 ms"), ("release", "350 ms"), ("low_cut", "60 Hz"), ("high_cut", "2 kHz")]),
    ("Voice/Quiet room", &[("threshold", "-46"), ("hysteresis", "6"), ("range", "-12"), ("attack", "2 ms"), ("hold", "180 ms"), ("release", "300 ms"), ("low_cut", "100 Hz")]),
    ("Voice/Between the words", &[("threshold", "-40"), ("hysteresis", "5"), ("range", "-24"), ("attack", "1 ms"), ("hold", "120 ms"), ("release", "200 ms"), ("look", "1 ms"), ("low_cut", "100 Hz")]),
    ("Guitar/Amplifier hum", &[("threshold", "-55"), ("hysteresis", "8"), ("range", "Silent"), ("attack", "0.3 ms"), ("hold", "100 ms"), ("release", "250 ms")]),
    ("Side chain/Chopped by the drums", &[("side_chain", "On"), ("threshold", "-30"), ("hysteresis", "2"), ("range", "Silent"), ("attack", "0.2 ms"), ("hold", "30 ms"), ("release", "40 ms")]),
    ("Side chain/Bass on the kick", &[("side_chain", "On"), ("threshold", "-26"), ("range", "-40"), ("attack", "1 ms"), ("hold", "60 ms"), ("release", "180 ms"), ("high_cut", "200 Hz")]),
    ("Side chain/Under the voice", &[("side_chain", "On"), ("mode", "Duck"), ("threshold", "-36"), ("range", "-7"), ("attack", "20 ms"), ("hold", "150 ms"), ("release", "400 ms")]),
    ("Side chain/Under the kick", &[("side_chain", "On"), ("mode", "Duck"), ("threshold", "-26"), ("range", "-10"), ("attack", "1 ms"), ("hold", "20 ms"), ("release", "140 ms"), ("high_cut", "200 Hz")]),
];

const BUS_COMP: Presets = &[
    ("Default", &[]),
    ("Mix/Gentle", &[("threshold", "-16"), ("attack", "30"), ("makeup", "1.5"), ("low_cut", "90 Hz")]),
    ("Mix/Denser", &[("threshold", "-20"), ("ratio", "4:1"), ("attack", "10"), ("makeup", "3"), ("low_cut", "90 Hz"), ("range", "6")]),
    ("Drums/Punch", &[("threshold", "-22"), ("ratio", "4:1"), ("attack", "30"), ("release", "0.1"), ("makeup", "4"), ("low_cut", "80 Hz")]),
    ("Drums/Even", &[("threshold", "-24"), ("ratio", "4:1"), ("attack", "1"), ("release", "0.3"), ("makeup", "5")]),
    ("Drums/Crushed, blended in", &[("threshold", "-36"), ("ratio", "10:1"), ("attack", "0.3"), ("release", "0.1"), ("makeup", "14"), ("mix", "35"), ("low_cut", "Off")]),
    ("Voices/A choir as one", &[("threshold", "-24"), ("attack", "10"), ("makeup", "3"), ("low_cut", "120 Hz")]),
    ("Side chain/Pumping with the kick", &[("side_chain", "On"), ("threshold", "-30"), ("ratio", "4:1"), ("attack", "1"), ("release", "0.3"), ("range", "10"), ("low_cut", "Off")]),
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

const VOCAL_RIDER: Presets = &[
    ("Default", &[]),
    ("Vocals/Lead gentle", &[("target", "-18"), ("max_boost", "4"), ("max_cut", "-4"), ("speed", "Slow"), ("mode", "Smooth")]),
    ("Vocals/Pop locked", &[("target", "-16"), ("max_boost", "6"), ("max_cut", "-7"), ("speed", "Fast"), ("mode", "Lead")]),
    ("Vocals/Rap tight", &[("target", "-15"), ("max_boost", "6"), ("max_cut", "-8"), ("floor", "-44"), ("speed", "Fast")]),
    ("Vocals/Whisper lift", &[("target", "-22"), ("max_boost", "10"), ("max_cut", "-4"), ("floor", "-56"), ("speed", "Med"), ("mode", "Smooth")]),
    ("Speech/Podcast even", &[("target", "-18"), ("max_boost", "7"), ("max_cut", "-6"), ("floor", "-50"), ("speed", "Med"), ("mode", "Smooth")]),
];

const AIR: Presets = &[
    ("Default", &[]),
    ("Vocals/Silky pop", &[("band", "16 kHz"), ("air", "42"), ("presence", "25"), ("warmth", "10"), ("smooth", "40")]),
    ("Vocals/Open breathy", &[("band", "40 kHz"), ("air", "55"), ("presence", "15"), ("warmth", "15"), ("smooth", "30")]),
    ("Vocals/Crisp rap", &[("band", "10 kHz"), ("air", "35"), ("presence", "40"), ("warmth", "0"), ("smooth", "50")]),
    ("Vocals/Warm R&B", &[("band", "20 kHz"), ("air", "38"), ("presence", "10"), ("warmth", "30"), ("smooth", "35")]),
    ("Master/Subtle polish", &[("band", "40 kHz"), ("air", "20"), ("presence", "5"), ("warmth", "8"), ("smooth", "20")]),
];

const BREATH: Presets = &[
    ("Default", &[]),
    ("Vocals/Transparent", &[("threshold", "-32"), ("reduction", "8"), ("sensitivity", "50"), ("mode", "Gentle")]),
    ("Vocals/Pop clean", &[("threshold", "-28"), ("reduction", "12"), ("sensitivity", "60"), ("attack", "4 ms"), ("release", "90 ms")]),
    ("Vocals/Close whisper", &[("threshold", "-34"), ("reduction", "9"), ("sensitivity", "55"), ("mode", "Gentle"), ("floor", "-64")]),
    ("Speech/Podcast clean", &[("threshold", "-28"), ("reduction", "14"), ("sensitivity", "62"), ("attack", "3 ms"), ("release", "110 ms")]),
];

const DOUBLER: Presets = &[
    ("Default", &[]),
    ("Vocals/Subtle glue", &[("voices", "2 voices"), ("delay", "14 ms"), ("detune", "6"), ("width", "100"), ("mix", "22")]),
    ("Vocals/Wide pop hook", &[("voices", "4 voices"), ("delay", "18 ms"), ("detune", "10"), ("width", "130"), ("low_cut", "220 Hz"), ("high_cut", "8 kHz"), ("mix", "38")]),
    ("Vocals/Trap stereo aura", &[("voices", "4 voices"), ("delay", "22 ms"), ("detune", "12"), ("width", "140"), ("low_cut", "250 Hz"), ("high_cut", "7 kHz"), ("mix", "35")]),
    ("Vocals/Tight R&B", &[("voices", "2 voices"), ("delay", "11 ms"), ("detune", "7"), ("width", "90"), ("low_cut", "180 Hz"), ("high_cut", "10 kHz"), ("mix", "24")]),
    ("Send/Wet only wide", &[("voices", "4 voices"), ("delay", "24 ms"), ("detune", "11"), ("width", "135"), ("dry", "Off"), ("mix", "100")]),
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
        (denoise::SPEC.name, files::<denoise::Denoise>(DENOISE)),
        (pedals::SPEC.name, files::<pedals::Pedals>(PEDALS)),
        (gate::SPEC.name, files::<gate::Gate>(GATE)),
        (bus_comp::SPEC.name, files::<bus_comp::BusComp>(BUS_COMP)),
        (saturator::SPEC.name, files::<saturator::Saturator>(SATURATOR)),
        (low_end::SPEC.name, files::<low_end::LowEnd>(LOW_END)),
        (width::SPEC.name, files::<width::Width>(WIDTH)),
        (rotor::SPEC.name, files::<rotor::Rotor>(ROTOR)),
        (vocal_rider::SPEC.name, files::<vocal_rider::VocalRider>(VOCAL_RIDER)),
        (air::SPEC.name, files::<air::Air>(AIR)),
        (breath::SPEC.name, files::<breath::Breath>(BREATH)),
        (doubler::SPEC.name, files::<doubler::Doubler>(DOUBLER)),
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
