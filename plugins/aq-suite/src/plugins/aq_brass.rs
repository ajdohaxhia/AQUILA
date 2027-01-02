// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! AQ Brass: a trumpet, a trombone, a French horn and a tuba, each recorded note by note, alone or as a section of four.
//!
//! What makes brass sound like brass lies between the notes: how hard one begins, how it grows, how it slides into the
//! note and falls off it. Those are the large knobs. The recordings are those of VSCO 2 Community Edition (CC0); how they
//! are played back is [`aq_suite::kit::players`], and the stage they stand on [`aq_suite::kit::stand`].

use aq_suite::kit::players::{self, files, File, Way};
use aq_suite::kit::stand::{self, Stand};
use aq_suite::photo;
use aq_suite::presets::PresetTable;
use aq_ui::control::percent;
use aq_ui::{AqAct, AqLayout, AqPaint, AqTool};

const WHO: &[&str] = &["Trumpet", "Trombone", "French Horn", "Tuba"];
static FILES: [&File; 4] = [&files::TRUMPET, &files::TROMBONE, &files::HORN, &files::TUBA];
const WAYS: [Way; 4] = [Way::Long, Way::Vibrato, Way::Short, Way::Mute];

static STAND: Stand = Stand {
    files: &FILES,
    who: &[("Trumpet", photo!("trumpet")), ("Trombone", photo!("trombone")), ("French Horn", photo!("horn")), ("Tuba", photo!("tuba"))],
    ways: &[(Way::Long, "Long"), (Way::Vibrato, "Vibrato"), (Way::Short, "Short"), (Way::Mute, "Muted")],
};

aq_suite::player_settings!(held: WHO, &["Long", "Vibrato", "Short", "Muted"], [
    percent("vibrato", "Vibrato", 0, 100, 14),
    percent("swell", "Swell", 0, 100, 0),
    percent("bite", "Bite", 0, 100, 0),
    percent("scoop", "Scoop", 0, 100, 0),
    percent("fall", "Fall", 0, 100, 0),
    percent("growl", "Growl", 0, 100, 0),
    percent("space", "Space", 0, 100, 26),
]);

const MACROS: &[&str] = &["vibrato", "swell", "bite", "scoop", "fall", "growl", "space"];
const LAYOUT: AqLayout = AqLayout::stage((28, 93), draw, AqTool { params: &["player", "way"], act });

fn draw(p: &mut AqPaint) { stand::draw(p, &STAND); }
fn act(a: &mut AqAct) { stand::act(a, &STAND); }

aq_ui::aq_spec! {
    name: "AQ Brass",
    short: "Brass",
    about: "Trumpet, trombone, French horn and tuba, recorded note by note: alone or four at once",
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
    ("Solo Trumpet", &[("vibrato", "38"), ("late", "380 ms"), ("scoop", "12"), ("bite", "16"), ("loose", "40"), ("space", "36"), ("size", "2.00 s"), ("level", "3.2")]),
    ("Solo Trombone", &[("player", "Trombone"), ("vibrato", "12"), ("space", "30"), ("level", "3.2")]),
    ("French Horn", &[("player", "French Horn"), ("vibrato", "6"), ("release", "260 ms"), ("space", "44"), ("size", "2.60 s"), ("level", "2.3")]),
    ("Tuba", &[("player", "Tuba"), ("vibrato", "4"), ("space", "24"), ("level", "2")]),
    ("Muted Trumpet", &[("way", "Muted"), ("vibrato", "26"), ("space", "26"), ("level", "2.1")]),
    ("Stopped Horn", &[("player", "French Horn"), ("way", "Muted"), ("bright", "20"), ("space", "36"), ("level", "1.9")]),
    ("Late Night", &[("way", "Muted"), ("mode", "Legato"), ("legato", "90 ms"), ("vibrato", "52"), ("late", "420 ms"), ("scoop", "24"), ("echo", "18"), ("echo_time", "1/4"), ("space", "46"), ("size", "2.40 s"), ("level", "2")]),
    ("Trumpet Section", &[("players", "3"), ("spread", "70"), ("loose", "40"), ("bite", "30"), ("bright", "10"), ("space", "30"), ("level", "2.1")]),
    ("Trombone Section", &[("player", "Trombone"), ("players", "4"), ("spread", "76"), ("loose", "36"), ("bite", "24"), ("space", "32"), ("level", "1.9")]),
    ("Four Horns", &[("player", "French Horn"), ("players", "4"), ("spread", "64"), ("loose", "40"), ("release", "420 ms"), ("space", "58"), ("size", "3.20 s"), ("level", "-0.7")]),
    ("Brass Stabs", &[("way", "Short"), ("players", "3"), ("tight", "40"), ("bright", "26"), ("touch", "60"), ("space", "24"), ("size", "1.00 s"), ("level", "-0.6")]),
    ("Funk Hits", &[("way", "Short"), ("players", "2"), ("tight", "60"), ("bright", "40"), ("scoop", "20"), ("space", "14"), ("size", "700 ms"), ("level", "-1.4")]),
    ("Fall Off", &[("players", "3"), ("bite", "46"), ("fall", "80"), ("bright", "20"), ("loose", "46"), ("space", "28"), ("level", "-0.1")]),
    ("Sforzando", &[("players", "3"), ("swell", "84"), ("swell_time", "1.60 s"), ("bite", "50"), ("bright", "16"), ("space", "34"), ("level", "2.2")]),
    ("Film Swell", &[("player", "French Horn"), ("players", "4"), ("swell", "90"), ("swell_time", "3.00 s"), ("bright", "24"), ("release", "700 ms"), ("space", "66"), ("size", "3.60 s"), ("level", "4")]),
    ("Low Giants", &[("player", "Tuba"), ("players", "4"), ("bite", "70"), ("bright", "50"), ("loose", "30"), ("release", "420 ms"), ("space", "60"), ("size", "3.20 s"), ("level", "-1.9")]),
    ("Growler", &[("growl", "76"), ("scoop", "46"), ("vibrato", "30"), ("bright", "20"), ("mode", "Legato"), ("space", "24"), ("level", "1")]),
    ("Plunger", &[("way", "Muted"), ("scoop", "80"), ("growl", "34"), ("bright", "-20"), ("wheel", "100"), ("fall", "30"), ("space", "20"), ("level", "3.6")]),
    ("Scooped Lead", &[("mode", "Legato"), ("glide", "50 ms"), ("scoop", "56"), ("vibrato", "46"), ("bite", "20"), ("echo", "22"), ("space", "30"), ("level", "2.6")]),
    ("Soft Chorale", &[("player", "French Horn"), ("players", "3"), ("touch", "40"), ("bright", "-44"), ("attack", "90 ms"), ("release", "620 ms"), ("vibrato", "0"), ("space", "60"), ("size", "3.20 s"), ("level", "-1.6")]),
    ("Far Fanfare", &[("players", "2"), ("bright", "-16"), ("tone", "-12"), ("bite", "20"), ("space", "92"), ("size", "4.00 s"), ("width", "80"), ("level", "2.1")]),
    ("Marching Tuba", &[("player", "Tuba"), ("way", "Short"), ("tight", "30"), ("touch", "60"), ("space", "16"), ("size", "800 ms"), ("level", "-0.2")]),
    ("Dub Horns", &[("player", "Trombone"), ("way", "Short"), ("players", "2"), ("echo", "62"), ("echo_time", "1/8 Dot"), ("tone", "-20"), ("space", "30"), ("level", "1.6")]),
    ("Trap Brass", &[("player", "Trombone"), ("players", "4"), ("bite", "90"), ("bright", "60"), ("tight", "56"), ("fall", "24"), ("touch", "30"), ("space", "36"), ("width", "130"), ("level", "-8.1")]),
    ("Two by Two", &[("players", "2"), ("vibrato", "56"), ("rate", "5.9 Hz"), ("late", "140 ms"), ("bright", "26"), ("bite", "24"), ("space", "20"), ("size", "1.10 s"), ("level", "0.6")]),
    ("Wheel Crescendo", &[("player", "French Horn"), ("players", "2"), ("wheel", "100"), ("touch", "16"), ("bright", "-40"), ("release", "360 ms"), ("space", "46"), ("size", "2.60 s"), ("level", "-1.6")]),
    ("Slow Dawn", &[("player", "Trombone"), ("players", "3"), ("attack", "900 ms"), ("release", "1.40 s"), ("bright", "-24"), ("vibrato", "0"), ("space", "72"), ("size", "3.80 s"), ("level", "2")]),
    ("Ska Offbeats", &[("way", "Short"), ("players", "3"), ("tight", "70"), ("bright", "34"), ("spread", "40"), ("space", "10"), ("size", "600 ms"), ("level", "-0.8")]),
];

aq_suite::kit_recorded!(24, 2.0);
aq_suite::kit_plugin!(Sound, "com.aquila.studio.aq-brass", "3d0c5be1f7a94e2c86b1a95f402e7cd8");

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::gate1::{audit_instrument, InstProfile};
    use aq_suite::kit::proof::{band, heard, part, play, RATE};

    const PLAIN: [(&str, &str); 4] = [("space", "0"), ("vibrato", "0"), ("loose", "0"), ("touch", "0")];

    fn with<'a>(more: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> { PLAIN.iter().copied().filter(|p| more.iter().all(|m| m.0 != p.0)).chain(more.iter().copied()).collect() }

    #[test]
    fn gate1_brass() {
        let report = audit_instrument::<aq_suite::kit::Kit<Sound>>("AQ Brass", &PARAMS, PRESETS, &InstProfile { pitched: true, max_peak: 1.0, tail_s: 12.0, presets: (24, 40), min_rms: 0.002, latency_48k: 0 });
        assert!(report.bend > 1.07);
    }

    #[test]
    fn every_recording_is_there() { players::proof(&FILES); }

    #[test]
    fn whoever_plays_is_in_tune_and_goes_on() { players::trial::<Sound>(&FILES, WHO, &PLAIN); }

    #[test]
    fn a_short_note_ends_a_swell_grows_and_a_fall_falls() {
        let short = play::<Sound>(&with(&[("way", "Short")]), &[67], 0.8, 3.0, 3.0);
        assert!(heard(part(&short, 2.0, 2.9)) < -70.0, "{:.1}", heard(part(&short, 2.0, 2.9)));
        let grows = play::<Sound>(&with(&[("swell", "100"), ("swell_time", "2.00 s")]), &[67], 0.8, 3.0, 3.0);
        let at = |a: f32, b: f32| heard(part(&grows, a, b));
        assert!(at(2.2, 2.9) > at(0.35, 0.6) + 9.0 && at(0.0, 0.14) > at(0.35, 0.6) + 2.0, "{:.1} {:.1} {:.1}", at(0.0, 0.14), at(0.35, 0.6), at(2.2, 2.9));
        let falls = play::<Sound>(&with(&[("fall", "100"), ("release", "500 ms")]), &[72], 0.8, 1.0, 2.0);
        let hz = aq_suite::audit::exact_pitch(part(&falls, 1.28, 1.36), RATE, 400.0);
        assert!(hz < 480.0, "{hz} Hz a third of a second after the key came up");
    }

    #[test]
    fn strength_makes_it_brighter_and_louder() {
        let at = |velocity: f32| play::<Sound>(&with(&[("touch", "100")]), &[65], velocity, 1.5, 1.5);
        let (soft, hard) = (at(0.25), at(1.0));
        let over = |v: &aq_suite::audit::Stereo| band(part(v, 0.4, 1.4), 2_500.0, 9_000.0) - band(part(v, 0.4, 1.4), 300.0, 1_000.0);
        assert!(heard(part(&hard, 0.4, 1.4)) > heard(part(&soft, 0.4, 1.4)) + 10.0 && over(&hard) > over(&soft) + 5.0, "{:.1} {:.1}", over(&hard), over(&soft));
    }
}
