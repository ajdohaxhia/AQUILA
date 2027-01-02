// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! AQ World Winds: a flute, four recorders, two ocarinas, two harmonicas and a didgeridoo, recorded note by note.
//!
//! Instruments one blows without a reed of cane: the breath is half of the sound, and the slide from one note to the next the
//! other half. The recordings are those of VSCO 2 Community Edition and the Versilian Community Sample Library (CC0); how they
//! are played back is [`aq_suite::kit::players`], and the stage they stand on [`aq_suite::kit::stand`].

use aq_suite::kit::players::{self, files, File, Way};
use aq_suite::kit::stand::{self, Stand};
use aq_suite::photo;
use aq_suite::presets::PresetTable;
use aq_ui::control::percent;
use aq_ui::{AqAct, AqLayout, AqPaint, AqTool};

const WHO: &[&str] = &["Flute", "Soprano Recorder", "Alto Recorder", "Tenor Recorder", "Bass Recorder", "Ocarina", "Small Ocarina", "Harmonica", "Low Harmonica", "Didgeridoo"];
static FILES: [&File; 10] = [&files::FLUTE, &files::RECORDER_SOPRANO, &files::RECORDER_ALTO, &files::RECORDER_TENOR, &files::RECORDER_BASS, &files::OCARINA, &files::OCARINA_SMALL, &files::HARMONICA, &files::HARMONICA_LOW, &files::DIDGERIDOO];
const WAYS: [Way; 3] = [Way::Long, Way::Vibrato, Way::Short];

static STAND: Stand = Stand {
    files: &FILES,
    who: &[("Flute", photo!("flute")), ("Soprano Recorder", photo!("recorder-soprano")), ("Alto Recorder", photo!("recorder-alto")), ("Tenor Recorder", photo!("recorder-tenor")), ("Bass Recorder", photo!("recorder-bass")), ("Ocarina", photo!("ocarina")), ("Small Ocarina", photo!("ocarina-small")), ("Harmonica", photo!("harmonica")), ("Low Harmonica", photo!("harmonica-low")), ("Didgeridoo", photo!("didgeridoo"))],
    ways: &[(Way::Long, "Long"), (Way::Vibrato, "Vibrato"), (Way::Short, "Short")],
};

aq_suite::player_settings!(held: WHO, &["Long", "Vibrato", "Short"], [
    percent("vibrato", "Vibrato", 0, 100, 18),
    percent("air", "Breath", 0, 100, 20),
    percent("scoop", "Scoop", 0, 100, 0),
    percent("fall", "Fall", 0, 100, 0),
    percent("growl", "Flutter", 0, 100, 0),
    percent("swell", "Swell", 0, 100, 0),
    percent("space", "Space", 0, 100, 34),
]);

const MACROS: &[&str] = &["vibrato", "air", "scoop", "fall", "growl", "swell", "space"];
const LAYOUT: AqLayout = AqLayout::stage((33, 98), draw, AqTool { params: &["player", "way"], act });

fn draw(p: &mut AqPaint) { stand::draw(p, &STAND); }
fn act(a: &mut AqAct) { stand::act(a, &STAND); }

aq_ui::aq_spec! {
    name: "AQ World Winds",
    short: "Winds",
    about: "Flute, recorders, ocarinas, harmonicas and a didgeridoo, recorded note by note",
    category: "Synth",
    family: Synth,
    size: Instrument,
    params: PARAMS,
    layout: LAYOUT,
    macros: MACROS,
    tabs: players::HELD_TABS,
    hq: None,
    power: Some("bypass"),
    keyboard: true,
    diagnostics: &[],
}

pub const PRESETS: PresetTable = &[
    ("Flute in a Hall", &[("vibrato", "36"), ("late", "300 ms"), ("air", "30"), ("space", "46"), ("size", "2.60 s"), ("level", "0.9")]),
    ("Trap Flute", &[("mode", "Legato"), ("glide", "36 ms"), ("tight", "40"), ("scoop", "20"), ("vibrato", "30"), ("bright", "-20"), ("tone", "-14"), ("echo", "20"), ("space", "36"), ("level", "2.1")]),
    ("Breathy Flute", &[("air", "88"), ("bright", "-30"), ("vibrato", "24"), ("release", "260 ms"), ("space", "50"), ("size", "2.80 s"), ("level", "-2.8")]),
    ("Flute Steps", &[("way", "Short"), ("tight", "30"), ("echo", "26"), ("space", "30"), ("level", "-0.6")]),
    ("Flutter Tongue", &[("growl", "70"), ("air", "40"), ("vibrato", "0"), ("space", "34"), ("level", "0.2")]),
    ("Two Flutes", &[("players", "2"), ("spread", "70"), ("loose", "36"), ("vibrato", "28"), ("space", "40"), ("level", "1.3")]),
    ("Soprano Recorder", &[("player", "Soprano Recorder"), ("vibrato", "8"), ("air", "10"), ("space", "30"), ("level", "1.8")]),
    ("Alto Recorder", &[("player", "Alto Recorder"), ("vibrato", "14"), ("air", "12"), ("space", "36"), ("level", "1.5")]),
    ("Tenor Recorder", &[("player", "Tenor Recorder"), ("vibrato", "14"), ("air", "18"), ("space", "38"), ("level", "1.4")]),
    ("Bass Recorder", &[("player", "Bass Recorder"), ("vibrato", "6"), ("air", "26"), ("space", "40"), ("level", "1")]),
    ("Recorder Quartet", &[("player", "Alto Recorder"), ("players", "4"), ("spread", "84"), ("loose", "40"), ("vibrato", "6"), ("space", "44"), ("size", "2.20 s"), ("level", "-3")]),
    ("Shakuhachi Dream", &[("player", "Tenor Recorder"), ("mode", "Legato"), ("glide", "120 ms"), ("scoop", "72"), ("air", "92"), ("fall", "40"), ("vibrato", "58"), ("rate", "4.4 Hz"), ("late", "620 ms"), ("space", "70"), ("size", "4.00 s"), ("level", "-3.2")]),
    ("Ocarina", &[("player", "Ocarina"), ("vibrato", "20"), ("air", "14"), ("space", "44"), ("level", "1.7")]),
    ("Cave Ocarina", &[("player", "Ocarina"), ("mode", "Legato"), ("legato", "90 ms"), ("echo", "40"), ("echo_time", "1/4 Dot"), ("vibrato", "26"), ("space", "88"), ("size", "4.00 s"), ("level", "0.3")]),
    ("Small Ocarina", &[("player", "Small Ocarina"), ("vibrato", "12"), ("air", "12"), ("space", "36"), ("level", "2.9")]),
    ("Game Cartridge", &[("player", "Small Ocarina"), ("way", "Short"), ("tight", "60"), ("echo", "34"), ("echo_time", "1/8"), ("space", "10"), ("width", "60"), ("level", "-0.7")]),
    ("Harmonica", &[("player", "Harmonica"), ("vibrato", "20"), ("air", "8"), ("scoop", "14"), ("space", "24"), ("level", "2.9")]),
    ("Lonesome Harmonica", &[("player", "Harmonica"), ("mode", "Legato"), ("scoop", "56"), ("vibrato", "60"), ("rate", "5.8 Hz"), ("air", "20"), ("fall", "24"), ("space", "56"), ("size", "3.00 s"), ("level", "2.1")]),
    ("Blues Bends", &[("player", "Low Harmonica"), ("mode", "Mono"), ("glide", "60 ms"), ("scoop", "80"), ("growl", "34"), ("bright", "20"), ("fall", "50"), ("space", "18"), ("level", "-0.6")]),
    ("Campfire Chords", &[("player", "Low Harmonica"), ("players", "2"), ("spread", "46"), ("loose", "30"), ("vibrato", "24"), ("release", "200 ms"), ("space", "26"), ("level", "2")]),
    ("Drone", &[("player", "Didgeridoo"), ("vibrato", "0"), ("air", "30"), ("growl", "24"), ("release", "500 ms"), ("space", "30"), ("level", "-1")]),
    ("Deep Earth", &[("player", "Didgeridoo"), ("players", "2"), ("spread", "80"), ("loose", "60"), ("growl", "34"), ("bright", "-34"), ("attack", "60 ms"), ("release", "1.20 s"), ("space", "64"), ("size", "3.60 s"), ("level", "-3.3")]),
    ("Morning Mist", &[("player", "Tenor Recorder"), ("players", "3"), ("attack", "320 ms"), ("release", "1.10 s"), ("air", "60"), ("bright", "-34"), ("vibrato", "10"), ("space", "80"), ("size", "4.00 s"), ("level", "-1.2")]),
    ("Bird Calls", &[("player", "Small Ocarina"), ("fall", "100"), ("scoop", "90"), ("vibrato", "40"), ("rate", "7.4 Hz"), ("late", "1.0 ms"), ("echo", "44"), ("space", "60"), ("size", "3.40 s"), ("level", "-2.8")]),
    ("Rising Wind", &[("player", "Flute"), ("players", "3"), ("swell", "90"), ("swell_time", "3.00 s"), ("air", "70"), ("release", "900 ms"), ("space", "70"), ("size", "3.80 s"), ("level", "3.2")]),
    ("Lo-Fi Flute", &[("tone", "-40"), ("chorus", "34"), ("vibrato", "30"), ("tight", "20"), ("width", "40"), ("space", "20"), ("size", "900 ms"), ("level", "3.8")]),
];

aq_suite::kit_recorded!(24, 3.0);
aq_suite::kit_plugin!(Sound, "com.aquila.studio.aq-world-winds", "5be2073fc81a4d96a4f70c19d3e68b25", [57, 64, 69, 72, 76, 81]);

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::gate1::{audit_instrument, InstProfile};

    const PLAIN: [(&str, &str); 6] = [("space", "0"), ("vibrato", "0"), ("loose", "0"), ("touch", "0"), ("air", "0"), ("echo", "0")];

    #[test]
    fn gate1_world_winds() {
        let report = audit_instrument::<aq_suite::kit::Kit<Sound>>("AQ World Winds", &PARAMS, PRESETS, &InstProfile { pitched: true, max_peak: 1.0, tail_s: 12.0, presets: (24, 40), min_rms: 0.002, latency_48k: 0 });
        assert!(report.bend > 1.07);
    }

    #[test]
    fn every_recording_is_there() { players::proof(&FILES); }

    #[test]
    fn whoever_plays_is_in_tune_and_goes_on() { players::trial::<Sound>(&FILES, WHO, &PLAIN); }
}
