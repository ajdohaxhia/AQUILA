// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! AQ World Plucks: two harps, a Vietnamese dan tranh, a psaltery, a strumstick, and five instruments of iron tongues from
//! Kenya, Tanzania and Zimbabwe, recorded note by note.
//!
//! What is plucked rings until somebody stops it: how long is the first of the large knobs. The recordings are those of VSCO 2
//! Community Edition, the Versilian Community Sample Library and others, each free to use (see `CREDITS.md`); how they are
//! played back is [`aq_suite::kit::players`], and the stage they stand on [`aq_suite::kit::stand`].

use aq_suite::kit::players::{self, files, File, Way};
use aq_suite::kit::stand::{self, Stand};
use aq_suite::photo;
use aq_suite::presets::PresetTable;
use aq_ui::control::{percent, time};
use aq_ui::{AqAct, AqLayout, AqPaint, AqTool};

const WHO: &[&str] = &["Concert Harp", "Folk Harp", "Dan Tranh", "Psaltery", "Strumstick", "Kalimba", "Low Kalimba", "Mbira", "Low Mbira", "Nyunga Nyunga"];
static FILES: [&File; 10] = [&files::CONCERT_HARP, &files::FOLK_HARP, &files::DAN_TRANH, &files::PSALTERY, &files::STRUMSTICK, &files::KALIMBA_KENYA, &files::KALIMBA_TANZANIA, &files::MBIRA_DZAVADZIMU, &files::MBIRA_MAVEMBE, &files::NYUNGA_NYUNGA];
const WAYS: [Way; 1] = [Way::Struck];

static STAND: Stand = Stand {
    files: &FILES,
    who: &[("Concert Harp", photo!("concert-harp")), ("Folk Harp", photo!("folk-harp")), ("Dan Tranh", photo!("dan-tranh")), ("Psaltery", photo!("psaltery")), ("Strumstick", photo!("strumstick")), ("Kalimba", photo!("kalimba")), ("Low Kalimba", photo!("kalimba-low")), ("Mbira", photo!("mbira")), ("Low Mbira", photo!("mbira-low")), ("Nyunga Nyunga", photo!("mbira-bright"))],
    ways: &[(Way::Struck, "Plucked")],
};

aq_suite::player_settings!(struck: WHO, [
    time("release", "Ring", 20.0, 12_000.0, 470),
    percent("bright", "Bright", -100, 100, 0),
    percent("octave", "Octave", 0, 100, 0),
    percent("tone", "Tone", -100, 100, 0),
    percent("echo", "Echo", 0, 100, 0),
    percent("space", "Space", 0, 100, 30),
]);

const MACROS: &[&str] = &["release", "bright", "octave", "tone", "echo", "space"];
const LAYOUT: AqLayout = AqLayout::stage((33, 98), draw, AqTool { params: &["player"], act });

fn draw(p: &mut AqPaint) { stand::draw(p, &STAND); }
fn act(a: &mut AqAct) { stand::act(a, &STAND); }

aq_ui::aq_spec! {
    name: "AQ World Plucks",
    short: "Plucks",
    about: "Harps, dan tranh, psaltery, strumstick, kalimbas and mbiras, recorded note by note",
    category: "Synth",
    family: Synth,
    size: Instrument,
    params: PARAMS,
    layout: LAYOUT,
    macros: MACROS,
    tabs: players::STRUCK_TABS,
    hq: None,
    power: Some("bypass"),
    keyboard: true,
    diagnostics: &[],
}

pub const PRESETS: PresetTable = &[
    ("Concert Harp", &[("release", "5.00 s"), ("space", "40"), ("size", "2.60 s"), ("level", "2.9")]),
    ("Folk Harp", &[("player", "Folk Harp"), ("release", "4.00 s"), ("space", "34"), ("size", "2.00 s"), ("level", "1.3")]),
    ("Dan Tranh", &[("player", "Dan Tranh"), ("release", "2.40 s"), ("space", "30"), ("level", "2.4")]),
    ("Psaltery", &[("player", "Psaltery"), ("space", "38"), ("size", "2.20 s"), ("level", "2.1")]),
    ("Strumstick", &[("player", "Strumstick"), ("release", "1.60 s"), ("space", "18"), ("size", "900 ms"), ("level", "5.1")]),
    ("Kalimba", &[("player", "Kalimba"), ("space", "28"), ("level", "2.8")]),
    ("Low Kalimba", &[("player", "Low Kalimba"), ("space", "28"), ("level", "2.7")]),
    ("Mbira", &[("player", "Mbira"), ("space", "26"), ("level", "2.8")]),
    ("Low Mbira", &[("player", "Low Mbira"), ("release", "4.00 s"), ("space", "30"), ("level", "2.9")]),
    ("Nyunga Nyunga", &[("player", "Nyunga Nyunga"), ("space", "30"), ("level", "2.7")]),
    ("Music of the Spheres", &[("player", "Concert Harp"), ("octave", "80"), ("release", "8.00 s"), ("echo", "36"), ("echo_time", "1/4 Dot"), ("space", "80"), ("size", "4.00 s"), ("level", "0.4")]),
    ("Short Harp", &[("release", "180 ms"), ("bright", "14"), ("space", "16"), ("size", "800 ms"), ("level", "2.1")]),
    ("Trap Kalimba", &[("player", "Kalimba"), ("octave", "40"), ("echo", "32"), ("echo_time", "1/8 Dot"), ("tone", "-14"), ("space", "36"), ("width", "130"), ("level", "1.9")]),
    ("Lo-Fi Kalimba", &[("player", "Kalimba"), ("tone", "-46"), ("chorus", "40"), ("loose", "60"), ("width", "50"), ("space", "14"), ("size", "700 ms"), ("level", "4.8")]),
    ("Two Mbiras", &[("player", "Mbira"), ("players", "2"), ("spread", "90"), ("loose", "40"), ("space", "24"), ("level", "2.8")]),
    ("Village at Dusk", &[("player", "Nyunga Nyunga"), ("players", "2"), ("spread", "70"), ("echo", "20"), ("tone", "-20"), ("space", "52"), ("size", "2.80 s"), ("level", "2.3")]),
    ("Dream Harp", &[("player", "Folk Harp"), ("octave", "50"), ("attack", "60 ms"), ("echo", "44"), ("chorus", "24"), ("space", "74"), ("size", "4.00 s"), ("level", "3.8")]),
    ("Dry Strings", &[("player", "Dan Tranh"), ("release", "300 ms"), ("bright", "30"), ("space", "8"), ("size", "500 ms"), ("level", "1.4")]),
    ("Rain on the Lake", &[("player", "Dan Tranh"), ("octave", "34"), ("echo", "52"), ("echo_time", "1/8 Dot"), ("space", "64"), ("size", "3.40 s"), ("level", "2.7")]),
    ("Old Folk Song", &[("player", "Strumstick"), ("players", "2"), ("spread", "60"), ("loose", "50"), ("space", "20"), ("size", "1.00 s"), ("level", "5.8")]),
    ("Glass Psaltery", &[("player", "Psaltery"), ("octave", "70"), ("bright", "40"), ("echo", "30"), ("space", "66"), ("size", "3.60 s"), ("level", "-3.2")]),
    ("Iron Lullaby", &[("player", "Low Kalimba"), ("octave", "60"), ("tone", "-20"), ("space", "48"), ("size", "2.60 s"), ("level", "1.9")]),
    ("Under the Floor", &[("player", "Low Mbira"), ("tone", "-60"), ("bright", "-40"), ("release", "6.00 s"), ("space", "40"), ("size", "2.20 s"), ("level", "4.7")]),
    ("Hip Hop Harp", &[("player", "Concert Harp"), ("release", "420 ms"), ("tone", "-24"), ("touch", "40"), ("echo", "16"), ("space", "14"), ("width", "70"), ("level", "1.5")]),
    ("Tremolo Harp", &[("player", "Folk Harp"), ("tremolo", "70"), ("tremolo_hz", "5.5 Hz"), ("release", "6.00 s"), ("space", "46"), ("size", "2.80 s"), ("level", "4.3")]),
    ("Bright Village", &[("player", "Nyunga Nyunga"), ("bright", "50"), ("octave", "30"), ("touch", "50"), ("space", "20"), ("level", "-3")]),
];

aq_suite::kit_recorded!(24, 0.0);
aq_suite::kit_plugin!(Sound, "com.aquila.studio.aq-world-plucks", "1f6ac93be5704d08a2b7d4c81e930f65");

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::gate1::{audit_instrument, InstProfile};
    use aq_suite::kit::proof::{heard, part, partial, play};

    const PLAIN: [(&str, &str); 4] = [("space", "0"), ("loose", "0"), ("touch", "0"), ("echo", "0")];

    #[test]
    fn gate1_world_plucks() {
        let report = audit_instrument::<aq_suite::kit::Kit<Sound>>("AQ World Plucks", &PARAMS, PRESETS, &InstProfile { pitched: true, max_peak: 1.0, tail_s: 12.0, presets: (24, 40), min_rms: 0.002, latency_48k: 0 });
        assert!(report.bend > 1.07);
    }

    #[test]
    fn every_recording_is_there() { players::proof(&FILES); }

    #[test]
    fn whoever_plays_is_in_tune_and_goes_on() { players::trial::<Sound>(&FILES, WHO, &PLAIN); }

    #[test]
    fn it_rings_as_long_as_the_knob_says_and_an_octave_joins_it() {
        let at = |more: &[(&'static str, &'static str)]| { let all: Vec<_> = PLAIN.iter().copied().chain(more.iter().copied()).collect(); play::<Sound>(&all, &[60], 0.8, 0.2, 2.5) };
        let later = |ring| heard(part(&at(&[("release", ring)]), 1.2, 2.2));
        assert!(later("8.00 s") > later("100 ms") + 20.0, "{:.1} {:.1}", later("8.00 s"), later("100 ms"));
        let (plain, both) = (at(&[]), at(&[("octave", "100")]));
        let twice = |v: &aq_suite::audit::Stereo| partial(part(v, 0.05, 0.8), 523.25) - partial(part(v, 0.05, 0.8), 261.63);
        assert!(twice(&both) > twice(&plain) + 3.0, "{:.1} {:.1}", twice(&both), twice(&plain));
    }
}
