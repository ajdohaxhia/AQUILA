// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! AQ Bowed: a violin alone, the violins, violas and cellos of an orchestra, and a double bass, recorded note by note.
//!
//! Each of them was played in up to five ways: drawn with vibrato, drawn straight, trembling, plucked, and with a bow that
//! bounces. The violins, violas and cellos are whole sections; more than one of the others makes one. The recordings are
//! those of VSCO 2 Community Edition and the Versilian Community Sample Library (CC0); how they are played back is
//! [`aq_suite::kit::players`], and the stage they stand on [`aq_suite::kit::stand`].

use aq_suite::kit::players::{self, files, File, Way};
use aq_suite::kit::stand::{self, Stand};
use aq_suite::photo;
use aq_suite::presets::PresetTable;
use aq_ui::control::percent;
use aq_ui::{AqAct, AqLayout, AqPaint, AqTool};

const WHO: &[&str] = &["Solo Violin", "Violins", "Violas", "Cellos", "Double Bass"];
static FILES: [&File; 5] = [&files::SOLO_VIOLIN, &files::VIOLIN_SECTION, &files::VIOLA_SECTION, &files::CELLO_SECTION, &files::SOLO_CONTRABASS];
const WAYS: [Way; 5] = [Way::Vibrato, Way::Long, Way::Tremolo, Way::Bounced, Way::Pizzicato];

static STAND: Stand = Stand {
    files: &FILES,
    who: &[("Solo Violin", photo!("violin")), ("Violins", photo!("violins")), ("Violas", photo!("violas")), ("Cellos", photo!("cellos")), ("Double Bass", photo!("contrabass"))],
    ways: &[(Way::Vibrato, "Arco"), (Way::Long, "Straight"), (Way::Tremolo, "Tremolo"), (Way::Bounced, "Spiccato"), (Way::Pizzicato, "Pizzicato")],
};

aq_suite::player_settings!(held: WHO, &["Arco", "Straight", "Tremolo", "Spiccato", "Pizzicato"], [
    percent("vibrato", "Vibrato", 0, 100, 8),
    percent("swell", "Swell", 0, 100, 0),
    percent("bite", "Accent", 0, 100, 0),
    percent("scoop", "Slide", 0, 100, 0),
    percent("fall", "Fall", 0, 100, 0),
    percent("space", "Space", 0, 100, 36),
]);

const MACROS: &[&str] = &["vibrato", "swell", "bite", "scoop", "fall", "space"];
const LAYOUT: AqLayout = AqLayout::stage((28, 93), draw, AqTool { params: &["player", "way"], act });

fn draw(p: &mut AqPaint) { stand::draw(p, &STAND); }
fn act(a: &mut AqAct) { stand::act(a, &STAND); }

aq_ui::aq_spec! {
    name: "AQ Bowed",
    short: "Bowed",
    about: "A solo violin, violins, violas, cellos and a double bass, recorded note by note: drawn, trembling, plucked and bouncing",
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
    ("Solo Violin", &[("vibrato", "16"), ("scoop", "10"), ("bite", "10"), ("space", "42"), ("size", "2.40 s"), ("level", "1")]),
    ("Violins", &[("player", "Violins"), ("release", "260 ms"), ("space", "42"), ("size", "2.60 s"), ("level", "1")]),
    ("Violas", &[("player", "Violas"), ("release", "260 ms"), ("space", "42"), ("size", "2.60 s"), ("level", "1.6")]),
    ("Cellos", &[("player", "Cellos"), ("release", "280 ms"), ("space", "42"), ("size", "2.60 s"), ("level", "0.6")]),
    ("Double Bass", &[("player", "Double Bass"), ("space", "26"), ("level", "2.9")]),
    ("Pizzicato Violins", &[("player", "Violins"), ("way", "Pizzicato"), ("space", "36"), ("size", "2.20 s"), ("level", "-0.4")]),
    ("Pizzicato Cellos", &[("player", "Cellos"), ("way", "Pizzicato"), ("space", "34"), ("size", "2.20 s"), ("level", "-0.1")]),
    ("Walking Bass", &[("player", "Double Bass"), ("way", "Pizzicato"), ("touch", "60"), ("space", "14"), ("size", "700 ms"), ("level", "-0.7")]),
    ("Spiccato Strings", &[("player", "Violins"), ("way", "Spiccato"), ("tight", "16"), ("bright", "10"), ("space", "34"), ("size", "2.00 s"), ("level", "0.1")]),
    ("Trap Spiccato", &[("player", "Cellos"), ("way", "Spiccato"), ("players", "2"), ("tight", "40"), ("bright", "34"), ("touch", "40"), ("space", "28"), ("width", "130"), ("level", "-4.4")]),
    ("Tremolo Strings", &[("player", "Violins"), ("way", "Tremolo"), ("release", "300 ms"), ("space", "48"), ("size", "2.80 s"), ("level", "-0.7")]),
    ("Something Behind You", &[("player", "Cellos"), ("way", "Tremolo"), ("swell", "90"), ("swell_time", "3.00 s"), ("bright", "10"), ("release", "600 ms"), ("space", "62"), ("size", "3.60 s"), ("level", "4")]),
    ("Slow Strings", &[("player", "Violas"), ("attack", "480 ms"), ("release", "900 ms"), ("bright", "-16"), ("space", "60"), ("size", "3.20 s"), ("level", "2.2")]),
    ("Legato Line", &[("mode", "Legato"), ("legato", "110 ms"), ("glide", "40 ms"), ("vibrato", "24"), ("scoop", "16"), ("space", "50"), ("size", "2.80 s"), ("level", "2")]),
    ("Gypsy Fiddle", &[("mode", "Legato"), ("glide", "70 ms"), ("scoop", "64"), ("vibrato", "52"), ("rate", "6.2 Hz"), ("late", "120 ms"), ("bite", "40"), ("bright", "24"), ("space", "18"), ("level", "1.3")]),
    ("Country Fiddle", &[("vibrato", "0"), ("scoop", "40"), ("bite", "54"), ("bright", "30"), ("touch", "40"), ("space", "12"), ("size", "700 ms"), ("level", "-1.6")]),
    ("Cinematic Lows", &[("player", "Double Bass"), ("players", "3"), ("spread", "70"), ("attack", "60 ms"), ("release", "700 ms"), ("bright", "14"), ("space", "66"), ("size", "3.60 s"), ("level", "-3.1")]),
    ("Straight Bass", &[("player", "Double Bass"), ("way", "Straight"), ("vibrato", "0"), ("bright", "-10"), ("space", "30"), ("level", "3.1")]),
    ("Film Swell", &[("player", "Violins"), ("swell", "84"), ("swell_time", "2.60 s"), ("release", "800 ms"), ("space", "66"), ("size", "3.60 s"), ("level", "4")]),
    ("Sforzato", &[("player", "Cellos"), ("bite", "90"), ("swell", "60"), ("swell_time", "1.20 s"), ("bright", "20"), ("space", "40"), ("level", "1.5")]),
    ("Disco Strings", &[("player", "Violins"), ("players", "2"), ("bite", "40"), ("fall", "46"), ("bright", "40"), ("tight", "30"), ("vibrato", "30"), ("space", "30"), ("level", "-0.3")]),
    ("Old Record Strings", &[("player", "Violins"), ("tone", "-40"), ("chorus", "20"), ("vibrato", "50"), ("rate", "6.4 Hz"), ("width", "30"), ("space", "20"), ("size", "900 ms"), ("level", "3.6")]),
    ("Wide Violas", &[("player", "Violas"), ("players", "3"), ("spread", "100"), ("loose", "70"), ("width", "140"), ("space", "54"), ("size", "3.00 s"), ("level", "0.5")]),
    ("Alone at Night", &[("vibrato", "34"), ("rate", "4.9 Hz"), ("late", "620 ms"), ("bright", "-40"), ("touch", "90"), ("echo", "24"), ("echo_time", "1/4"), ("space", "72"), ("size", "3.80 s"), ("level", "3.7")]),
    ("Plucked Echo", &[("way", "Pizzicato"), ("echo", "58"), ("echo_time", "1/8 Dot"), ("space", "40"), ("level", "-0.1")]),
    ("Wheel Strings", &[("player", "Violins"), ("wheel", "100"), ("touch", "12"), ("bright", "-34"), ("release", "320 ms"), ("space", "50"), ("size", "2.80 s"), ("level", "0.9")]),
    ("Concerto Attack", &[("player", "Solo Violin"), ("bite", "70"), ("vibrato", "40"), ("bright", "26"), ("touch", "80"), ("space", "46"), ("size", "2.60 s"), ("level", "-0.6")]),
];

aq_suite::kit_recorded!(24, 1.5);
aq_suite::kit_plugin!(Sound, "com.aquila.studio.aq-bowed", "d8f2b60c47e14a9fb3c5901e7a264fd1");

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::gate1::{audit_instrument, InstProfile};
    use aq_suite::kit::proof::{heard, part, play};

    const PLAIN: [(&str, &str); 5] = [("space", "0"), ("vibrato", "0"), ("loose", "0"), ("touch", "0"), ("echo", "0")];

    #[test]
    fn gate1_bowed() {
        let report = audit_instrument::<aq_suite::kit::Kit<Sound>>("AQ Bowed", &PARAMS, PRESETS, &InstProfile { pitched: true, max_peak: 1.0, tail_s: 12.0, presets: (24, 40), min_rms: 0.002, latency_48k: 0 });
        assert!(report.bend > 1.07);
    }

    #[test]
    fn every_recording_is_there() { players::proof(&FILES); }

    #[test]
    fn whoever_plays_is_in_tune_and_goes_on() { players::trial::<Sound>(&FILES, WHO, &PLAIN); }

    #[test]
    fn each_way_is_another_and_ends_as_it_should() {
        let at = |way: &'static str| { let all: Vec<_> = PLAIN.iter().copied().chain([("player", "Violins"), ("way", way)]).collect(); play::<Sound>(&all, &[67], 0.8, 4.0, 4.0) };
        let later = |way| heard(part(&at(way), 3.0, 3.9));
        assert!(later("Arco") > -40.0 && later("Tremolo") > -40.0 && later("Spiccato") < -60.0 && later("Pizzicato") < -60.0, "{:.1} {:.1} {:.1} {:.1}", later("Arco"), later("Tremolo"), later("Spiccato"), later("Pizzicato"));
    }
}
