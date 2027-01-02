// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! AQ Reed: clarinet, oboe, bassoon, tenor saxophone and saxello, each recorded note by note.
//!
//! What a reed does between the notes is what one hears of its player: breath before the tone, a scoop from below, a growl
//! from the throat, and a vibrato that waits until the note stands. Those are the large knobs. The recordings are those of
//! VSCO 2 Community Edition and the Versilian Community Sample Library (CC0); how they are played back is
//! [`aq_suite::kit::players`], and the stage they stand on [`aq_suite::kit::stand`].

use aq_suite::kit::players::{self, files, File, Way};
use aq_suite::kit::stand::{self, Stand};
use aq_suite::photo;
use aq_suite::presets::PresetTable;
use aq_ui::control::percent;
use aq_ui::{AqAct, AqLayout, AqPaint, AqTool};

const WHO: &[&str] = &["Tenor Sax", "Saxello", "Clarinet", "Oboe", "Bassoon"];
static FILES: [&File; 5] = [&files::TENOR_SAX, &files::SAXELLO, &files::CLARINET, &files::OBOE, &files::BASSOON];
const WAYS: [Way; 3] = [Way::Long, Way::Vibrato, Way::Short];

static STAND: Stand = Stand {
    files: &FILES,
    who: &[("Tenor Sax", photo!("tenor-sax")), ("Saxello", photo!("saxello")), ("Clarinet", photo!("clarinet")), ("Oboe", photo!("oboe")), ("Bassoon", photo!("bassoon"))],
    ways: &[(Way::Long, "Long"), (Way::Vibrato, "Vibrato"), (Way::Short, "Short")],
};

aq_suite::player_settings!(held: WHO, &["Long", "Vibrato", "Short"], [
    percent("vibrato", "Vibrato", 0, 100, 20),
    percent("air", "Breath", 0, 100, 12),
    percent("scoop", "Scoop", 0, 100, 0),
    percent("growl", "Growl", 0, 100, 0),
    percent("fall", "Fall", 0, 100, 0),
    percent("swell", "Swell", 0, 100, 0),
    percent("bite", "Bite", 0, 100, 0),
    percent("space", "Space", 0, 100, 24),
]);

const MACROS: &[&str] = &["vibrato", "air", "scoop", "growl", "fall", "swell", "space"];
const LAYOUT: AqLayout = AqLayout::stage((28, 93), draw, AqTool { params: &["player", "way"], act });

fn draw(p: &mut AqPaint) { stand::draw(p, &STAND); }
fn act(a: &mut AqAct) { stand::act(a, &STAND); }

aq_ui::aq_spec! {
    name: "AQ Reed",
    short: "Reed",
    about: "Clarinet, oboe, bassoon and two saxophones, recorded note by note: with breath, scoop and growl",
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
    ("Tenor by the Window", &[("vibrato", "44"), ("late", "360 ms"), ("scoop", "26"), ("air", "30"), ("loose", "40"), ("space", "34"), ("size", "1.90 s"), ("level", "0.4")]),
    ("Soprano Line", &[("player", "Saxello"), ("vibrato", "36"), ("scoop", "18"), ("space", "36"), ("size", "2.20 s"), ("level", "1.1")]),
    ("Clarinet", &[("player", "Clarinet"), ("vibrato", "0"), ("air", "14"), ("space", "28"), ("level", "2.6")]),
    ("Oboe", &[("player", "Oboe"), ("way", "Vibrato"), ("vibrato", "10"), ("space", "34"), ("size", "2.20 s"), ("level", "1.3")]),
    ("Bassoon", &[("player", "Bassoon"), ("vibrato", "8"), ("air", "10"), ("space", "30"), ("level", "1.6")]),
    ("Smoky Ballad", &[("mode", "Legato"), ("legato", "110 ms"), ("vibrato", "62"), ("late", "480 ms"), ("scoop", "40"), ("air", "62"), ("bright", "-24"), ("touch", "90"), ("space", "44"), ("size", "2.60 s"), ("level", "1.7")]),
    ("Honk", &[("growl", "82"), ("scoop", "50"), ("bright", "36"), ("bite", "40"), ("touch", "40"), ("space", "14"), ("size", "700 ms"), ("level", "-4.8")]),
    ("Sax Section", &[("players", "4"), ("spread", "74"), ("loose", "46"), ("bite", "34"), ("bright", "14"), ("scoop", "14"), ("space", "26"), ("level", "-1.7")]),
    ("Sax Stabs", &[("way", "Short"), ("players", "3"), ("tight", "50"), ("bright", "30"), ("fall", "20"), ("space", "18"), ("size", "800 ms"), ("level", "-4.2")]),
    ("Late Train", &[("mode", "Legato"), ("glide", "40 ms"), ("scoop", "34"), ("vibrato", "50"), ("air", "40"), ("echo", "36"), ("echo_time", "1/4"), ("tone", "-16"), ("space", "50"), ("size", "3.00 s"), ("level", "0.7")]),
    ("Falling Saxes", &[("players", "3"), ("fall", "88"), ("bite", "40"), ("scoop", "24"), ("loose", "50"), ("space", "26"), ("level", "0.6")]),
    ("Chalumeau", &[("player", "Clarinet"), ("bright", "-46"), ("air", "34"), ("vibrato", "0"), ("attack", "30 ms"), ("release", "240 ms"), ("space", "38"), ("level", "4.1")]),
    ("Two Clarinets", &[("player", "Clarinet"), ("players", "2"), ("spread", "60"), ("loose", "34"), ("vibrato", "6"), ("space", "30"), ("level", "1")]),
    ("Clarinet Choir", &[("player", "Clarinet"), ("players", "4"), ("spread", "90"), ("bright", "-30"), ("attack", "70 ms"), ("release", "480 ms"), ("vibrato", "0"), ("space", "58"), ("size", "3.00 s"), ("level", "1.1")]),
    ("Oboe over the Hills", &[("player", "Oboe"), ("mode", "Legato"), ("legato", "80 ms"), ("way", "Vibrato"), ("vibrato", "24"), ("space", "66"), ("size", "3.60 s"), ("level", "0.8")]),
    ("Pinched Oboe", &[("player", "Oboe"), ("bright", "54"), ("bite", "46"), ("tone", "10"), ("space", "16"), ("size", "900 ms"), ("level", "-4.7")]),
    ("Bassoon Steps", &[("player", "Bassoon"), ("way", "Short"), ("tight", "24"), ("touch", "50"), ("space", "22"), ("size", "1.10 s"), ("level", "-2.2")]),
    ("Grumpy Bassoon", &[("player", "Bassoon"), ("growl", "54"), ("bite", "50"), ("bright", "24"), ("space", "18"), ("level", "-2.2")]),
    ("Low Reeds", &[("player", "Bassoon"), ("players", "3"), ("spread", "70"), ("attack", "60 ms"), ("release", "420 ms"), ("bright", "-10"), ("space", "50"), ("size", "2.80 s"), ("level", "-0.8")]),
    ("Swelling Reeds", &[("player", "Clarinet"), ("players", "3"), ("swell", "78"), ("swell_time", "2.60 s"), ("release", "520 ms"), ("space", "54"), ("size", "3.00 s"), ("level", "4")]),
    ("Neo Soul Sax", &[("player", "Tenor Sax"), ("mode", "Legato"), ("glide", "70 ms"), ("scoop", "46"), ("vibrato", "34"), ("chorus", "24"), ("echo", "24"), ("tone", "-10"), ("space", "30"), ("level", "2.3")]),
    ("Dub Sax", &[("echo", "66"), ("echo_time", "1/8 Dot"), ("tone", "-22"), ("scoop", "30"), ("air", "36"), ("space", "40"), ("level", "0.4")]),
    ("Trap Soprano", &[("player", "Saxello"), ("tight", "46"), ("bright", "10"), ("vibrato", "26"), ("rate", "6.2 Hz"), ("echo", "28"), ("space", "44"), ("size", "2.60 s"), ("level", "0.8")]),
    ("Wheel Crescendo", &[("wheel", "100"), ("touch", "14"), ("bright", "-36"), ("vibrato", "20"), ("release", "300 ms"), ("space", "40"), ("level", "0.5")]),
    ("Film Noir", &[("player", "Tenor Sax"), ("players", "2"), ("spread", "40"), ("vibrato", "56"), ("rate", "4.7 Hz"), ("air", "48"), ("bright", "-34"), ("space", "72"), ("size", "3.80 s"), ("level", "1")]),
    ("Klezmer Night", &[("player", "Clarinet"), ("mode", "Legato"), ("glide", "90 ms"), ("scoop", "70"), ("vibrato", "58"), ("rate", "6.1 Hz"), ("late", "120 ms"), ("bright", "28"), ("space", "20"), ("level", "0")]),
];

aq_suite::kit_recorded!(24, 3.0);
aq_suite::kit_plugin!(Sound, "com.aquila.studio.aq-reed", "a71c9e5024db4f3c8e62d05b7f138a46");

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::gate1::{audit_instrument, InstProfile};
    use aq_suite::kit::proof::{band, loud, part, play};

    const PLAIN: [(&str, &str); 5] = [("space", "0"), ("vibrato", "0"), ("loose", "0"), ("touch", "0"), ("air", "0")];

    #[test]
    fn gate1_reed() {
        let report = audit_instrument::<aq_suite::kit::Kit<Sound>>("AQ Reed", &PARAMS, PRESETS, &InstProfile { pitched: true, max_peak: 1.0, tail_s: 12.0, presets: (24, 40), min_rms: 0.002, latency_48k: 0 });
        assert!(report.bend > 1.07);
    }

    #[test]
    fn every_recording_is_there() { players::proof(&FILES); }

    #[test]
    fn whoever_plays_is_in_tune_and_goes_on() { players::trial::<Sound>(&FILES, WHO, &PLAIN); }

    #[test]
    fn breath_and_growl_are_heard() {
        let with = |more: &[(&'static str, &'static str)]| { let all: Vec<_> = PLAIN.iter().copied().filter(|p| more.iter().all(|m| m.0 != p.0)).chain(more.iter().copied()).collect(); play::<Sound>(&all, &[57], 0.8, 2.0, 2.0) };
        let (plain, air, growl) = (with(&[]), with(&[("air", "100")]), with(&[("growl", "100")]));
        let high = |v: &aq_suite::audit::Stereo| band(part(v, 0.5, 1.9), 5_000.0, 9_000.0);
        assert!(high(&air) > high(&plain) + 4.0, "{:.1} {:.1}", high(&air), high(&plain));
        // Thirty times a second it is nearly gone.
        let dips = |v: &aq_suite::audit::Stereo| { let w: Vec<f64> = part(v, 0.5, 1.9).chunks(240).map(loud).collect(); w.windows(3).filter(|w| w[1] < w[0] - 1.0 && w[1] < w[2] - 1.0).count() };
        assert!(dips(&growl) > dips(&plain) + 15, "{} {}", dips(&growl), dips(&plain));
    }
}
