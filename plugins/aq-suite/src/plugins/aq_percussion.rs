// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! AQ Percussion: congas, bongos, a cajon, darbukas, frame drums, tambourines, wood, bells and shakers on one table, each
//! stroke recorded.
//!
//! The keys are those of General MIDI where it has one for the sound; what it does not know lies where a drum pattern
//! would look for a drum like it: the cajon under kick and snare, the darbuka under the toms. The recordings are those of
//! the Versilian Community Sample Library and VSCO 2 Community Edition (CC0), and how they are played back is
//! [`aq_suite::kit::players`]; the table they lie on is [`aq_suite::kit::table`].

use aq_suite::core::ParamView;
use aq_suite::kit::players::{self, files, File, Patch, Way, Zone, THINGS};
use aq_suite::kit::table::{self, Table, Thing};
use aq_suite::kit::Read;
use aq_suite::photo;
use aq_suite::presets::PresetTable;
use aq_ui::control::{decibels, names, percent, time};
use aq_ui::{power, AqAct, AqLayout, AqPaint, AqTab, AqTool, Param, Scale};
use aquila_synths::Song;

static FILES: [&File; 1] = [&files::PERCUSSION];
const WAYS: [Way; 1] = [Way::Struck];

const CONGAS: u8 = 0;
const BONGOS: u8 = 1;
const CAJON: u8 = 2;
const DARBUKA: u8 = 3;
const FRAME: u8 = 4;
const TAMBOURINE: u8 = 5;
const WOOD: u8 = 6;
const BELLS: u8 = 7;
const SHAKERS: u8 = 8;

const fn hit(key: u8, voice: &'static str, of: u8) -> Zone { Zone::one(key, voice, Way::Struck, of) }

/// What lies under the keys.
static KEYS: [Zone; 46] = [
    hit(36, "cajon-bass-2", CAJON), hit(37, "cajon", CAJON), hit(38, "cajon-slap", CAJON), hit(39, "claps", SHAKERS), hit(40, "clap-solo", SHAKERS), hit(41, "darbuka", DARBUKA), hit(42, "shaker", SHAKERS),
    hit(43, "darbuka-mid-1", DARBUKA), hit(44, "cabasa", SHAKERS), hit(45, "darbuka-mid-2", DARBUKA), hit(46, "tambourine", TAMBOURINE), hit(47, "darbuka-high", DARBUKA), hit(48, "darbuka-slap", DARBUKA),
    Zone::one(49, "tambourine", Way::Roll, TAMBOURINE), hit(50, "frame-drum-high", FRAME), hit(51, "frame-drum-high-muted", FRAME), hit(52, "frame-drum", FRAME), hit(53, "frame-drum-muted", FRAME), hit(54, "tambourine", TAMBOURINE),
    hit(56, "cowbell", BELLS), hit(57, "cowbell-low", BELLS), hit(58, "vibraslap", SHAKERS), hit(59, "cowbell-muted", BELLS), hit(60, "bongos", BONGOS), hit(61, "bongos-low", BONGOS), hit(62, "conga-muted", CONGAS),
    hit(63, "conga", CONGAS), hit(64, "conga-low", CONGAS), hit(65, "log-drum", WOOD), hit(66, "log-drum-2", WOOD), hit(67, "agogo", BELLS), hit(68, "agogo-low", BELLS), hit(69, "cabasa", SHAKERS), hit(70, "shaker", SHAKERS),
    hit(71, "log-drum-3", WOOD), hit(72, "log-drum-4", WOOD), hit(73, "guiro", SHAKERS), hit(74, "guiro-long", SHAKERS), hit(75, "claves", WOOD), hit(76, "woodblock-high", WOOD), hit(77, "woodblock", WOOD),
    hit(78, "slit-drum", WOOD), hit(79, "slit-drum-low", WOOD), hit(80, "triangle", BELLS), hit(81, "triangle", BELLS), hit(82, "shaker", SHAKERS),
];

static TABLE: Table = Table {
    things: &[
        Thing { name: "Congas", photo: photo!("conga"), at: (0.265, 0.40, 0.74), sounds: &[(64, "Low"), (63, "Open"), (62, "Muted")], choice: None },
        Thing { name: "Bongos", photo: photo!("bongos"), at: (0.445, 0.68, 0.54), sounds: &[(60, "High"), (61, "Low")], choice: None },
        Thing { name: "Cajon", photo: photo!("cajon"), at: (0.095, 0.50, 0.80), sounds: &[(36, "Bass"), (37, "Tone"), (38, "Slap")], choice: None },
        Thing { name: "Darbuka", photo: photo!("darbuka"), at: (0.735, 0.42, 0.74), sounds: &[(41, "Doum"), (43, "Middle"), (45, "Ring"), (47, "Tek"), (48, "Slap")], choice: None },
        Thing { name: "Frame Drum", photo: photo!("frame-drum"), at: (0.495, 0.28, 0.54), sounds: &[(52, "Low"), (53, "Low Muted"), (50, "High"), (51, "High Muted")], choice: None },
        Thing { name: "Tambourine", photo: photo!("tambourine"), at: (0.625, 0.66, 0.50), sounds: &[(54, "Hit"), (49, "Roll")], choice: None },
        Thing { name: "Wood", photo: photo!("log-drum"), at: (0.905, 0.27, 0.50), sounds: &[(65, "Log 1"), (66, "Log 2"), (71, "Log 3"), (72, "Log 4"), (78, "Slit"), (79, "Low Slit"), (76, "Block"), (77, "Low Block"), (75, "Claves")], choice: None },
        Thing { name: "Bells", photo: photo!("cowbell"), at: (0.845, 0.68, 0.46), sounds: &[(56, "Cowbell"), (57, "Low"), (59, "Muted"), (67, "Agogo"), (68, "Low Agogo"), (81, "Triangle")], choice: None },
        Thing { name: "Shakers", photo: photo!("shaker"), at: (0.955, 0.66, 0.50), sounds: &[(82, "Shaker"), (69, "Cabasa"), (73, "Guiro"), (74, "Long Guiro"), (58, "Vibraslap"), (39, "Claps"), (40, "One Clap")], choice: None },
    ],
    chosen: None,
    colors: (0x15100c, 0x3a2415),
};
/// From left to right, as they lie there.
const PLACES: [f32; THINGS] = [-0.45, -0.12, -0.80, 0.50, 0.0, 0.26, 0.80, 0.66, 0.92, 0.0, 0.0, 0.0];

aq_suite::kit_settings! {
    POWER power("bypass");
    TUNE percent("tune", "Tune", -12, 12, 0);
    RING percent("ring", "Ring", 0, 100, 100);
    BRIGHT percent("bright", "Bright", -100, 100, 0);
    PUNCH percent("punch", "Punch", -100, 100, 0);
    LOOSE percent("loose", "Human", 0, 100, 30);
    DRIVE percent("drive", "Drive", 0, 100, 0);
    SPACE percent("space", "Space", 0, 100, 18);
    M_CONGAS percent("congas", "Congas", 0, 100, 80);
    M_BONGOS percent("bongos", "Bongos", 0, 100, 80);
    M_CAJON percent("cajon", "Cajon", 0, 100, 80);
    M_DARBUKA percent("darbuka", "Darbuka", 0, 100, 80);
    M_FRAME percent("frame", "Frame Drum", 0, 100, 80);
    M_TAMBOURINE percent("tambourine", "Tambourine", 0, 100, 80);
    M_WOOD percent("wood", "Wood", 0, 100, 80);
    M_BELLS percent("bells", "Bells", 0, 100, 80);
    M_SHAKERS percent("shakers", "Shakers", 0, 100, 80);
    TOUCH percent("touch", "Touch", 0, 100, 75);
    SPREAD percent("spread", "Spread", 0, 100, 70);
    WHEEL percent("wheel", "Wheel Bright", 0, 100, 50);
    BEND Param { id: "bend", name: "Bend", scale: Scale::Even { min: 0.0, max: 12.0, steps: 12, digits: 0, unit: " st", low: "" }, start: 2 };
    TONE percent("tone", "Tone", -100, 100, 0);
    ECHO percent("echo", "Echo", 0, 100, 0);
    ECHO_TIME names("echo_time", "Echo Time", &["1/16", "1/8", "1/8 Dot", "1/4", "1/4 Dot", "1/2"], 1);
    SIZE time("size", "Room Size", 250.0, 4_000.0, 277);
    WIDTH percent("width", "Width", 0, 150, 100);
    LEVEL decibels("level", "Level", -18, 12, 0);
}

const MIX: [usize; 9] = [M_CONGAS, M_BONGOS, M_CAJON, M_DARBUKA, M_FRAME, M_TAMBOURINE, M_WOOD, M_BELLS, M_SHAKERS];
const MACROS: &[&str] = &["tune", "ring", "bright", "punch", "loose", "drive", "space"];
const TABS: &[AqTab] = &[
    AqTab::new("Mix", &["cajon", "congas", "bongos", "frame", "tambourine", "darbuka", "wood", "bells", "shakers"]),
    AqTab::new("Play", &["touch", "spread", "wheel", "bend"]),
    AqTab::new("FX", &["tone", "echo", "echo_time", "size", "width", "level"]),
];
const LAYOUT: AqLayout = AqLayout::stage((36, 84), draw, AqTool { params: &[], act });

fn draw(p: &mut AqPaint) { table::draw(p, &TABLE); }
fn act(a: &mut AqAct) { table::act(a, &TABLE); }

aq_ui::aq_spec! {
    name: "AQ Percussion",
    short: "Percussion",
    about: "Congas, bongos, cajon, darbuka, frame drums, tambourine, wood, bells and shakers, every stroke recorded",
    category: "Synth",
    family: Synth,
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

pub const PRESETS: PresetTable = &[
    ("Hands on the Table", &[("punch", "26"), ("bright", "10"), ("loose", "46"), ("space", "28"), ("size", "700 ms"), ("level", "-0.9")]),
    ("Dry and Close", &[("space", "0"), ("spread", "50"), ("punch", "20"), ("level", "-0.4")]),
    ("Street Corner", &[("space", "34"), ("size", "700 ms"), ("loose", "46"), ("level", "0.5")]),
    ("Beach at Night", &[("space", "40"), ("size", "1.80 s"), ("tone", "-16"), ("shakers", "92"), ("level", "1")]),
    ("Tight Loop", &[("ring", "33"), ("punch", "46"), ("loose", "12"), ("space", "6"), ("level", "2.1")]),
    ("Trap Layer", &[("tune", "-3"), ("punch", "60"), ("drive", "34"), ("ring", "39"), ("space", "12"), ("level", "0.1")]),
    ("Afro House", &[("bright", "16"), ("punch", "30"), ("space", "26"), ("congas", "92"), ("shakers", "90"), ("level", "-1.3")]),
    ("Reggaeton Wood", &[("wood", "100"), ("bells", "60"), ("punch", "40"), ("drive", "20"), ("space", "14"), ("level", "-1.8")]),
    ("Cuban Night", &[("congas", "96"), ("bongos", "92"), ("bells", "84"), ("space", "24"), ("size", "1.10 s"), ("level", "-2.3")]),
    ("Flamenco Room", &[("cajon", "100"), ("shakers", "76"), ("space", "28"), ("size", "1.20 s"), ("bright", "10"), ("level", "-0.4")]),
    ("Desert Caravan", &[("darbuka", "100"), ("frame", "94"), ("space", "46"), ("size", "2.20 s"), ("tone", "-10"), ("level", "0.3")]),
    ("Temple", &[("tune", "-4"), ("ring", "100"), ("frame", "100"), ("wood", "90"), ("space", "72"), ("size", "3.60 s"), ("bright", "-20"), ("level", "-0.3")]),
    ("Giant Hands", &[("tune", "-12"), ("drive", "20"), ("space", "54"), ("size", "3.00 s"), ("punch", "20"), ("level", "-3.3")]),
    ("Tiny Hands", &[("tune", "9"), ("ring", "37"), ("bright", "20"), ("space", "10"), ("level", "3.9")]),
    ("Lo-Fi Shaker", &[("tone", "-50"), ("drive", "40"), ("width", "40"), ("space", "8"), ("level", "1.3")]),
    ("Old Cassette", &[("tone", "-36"), ("bright", "-20"), ("drive", "54"), ("width", "60"), ("loose", "50"), ("space", "12"), ("level", "1")]),
    ("Dub Table", &[("echo", "56"), ("echo_time", "1/8 Dot"), ("tone", "-18"), ("space", "30"), ("level", "1")]),
    ("Echoing Blocks", &[("wood", "100"), ("echo", "44"), ("echo_time", "1/8"), ("ring", "44"), ("space", "22"), ("level", "3.3")]),
    ("Soft Brush of Air", &[("punch", "-70"), ("bright", "-34"), ("touch", "90"), ("space", "44"), ("size", "2.00 s"), ("level", "4.3")]),
    ("Hard Mix", &[("drive", "80"), ("punch", "50"), ("touch", "40"), ("bright", "14"), ("space", "8"), ("level", "-5.9")]),
    ("Wide Circle", &[("spread", "100"), ("width", "140"), ("space", "38"), ("size", "1.60 s"), ("level", "-0.7")]),
    ("One Microphone", &[("spread", "0"), ("width", "0"), ("tone", "-10"), ("space", "16"), ("level", "1.8")]),
    ("Film Tension", &[("tune", "-7"), ("ring", "89"), ("drive", "26"), ("space", "80"), ("size", "4.00 s"), ("frame", "100"), ("level", "-1.5")]),
    ("Campfire", &[("loose", "70"), ("touch", "86"), ("tone", "-8"), ("space", "18"), ("size", "600 ms"), ("level", "1.7")]),
    ("House Top Loop", &[("shakers", "100"), ("tambourine", "96"), ("bells", "70"), ("cajon", "50"), ("congas", "70"), ("punch", "24"), ("space", "16"), ("level", "-0.5")]),
];


/// What the shared settings say, and what lies on the table.
fn read(p: &ParamView<'_>, song: &Song) -> Read<Patch> {
    let mut r = players::read(p, song, &FILES, &WAYS);
    let part = |k: usize| p.f(k) / 100.0;
    (r.patch.map, r.patch.ring) = (Some(&KEYS[..]), players::ring(part(RING)));
    (r.patch.tune, r.patch.punch, r.patch.drive, r.patch.place) = (p.f(TUNE), part(PUNCH), part(DRIVE), PLACES);
    for (to, k) in r.patch.mix.iter_mut().zip(MIX) { *to = (1.25 * part(k)).powi(2); }
    r
}

aq_suite::kit_recorded!(24, 2.0, read);
aq_suite::kit_plugin!(Sound, "com.aquila.studio.aq-percussion", "c4e8719b2f5d4a0d93b6e07f81a2d35c", [36, 38, 54, 56, 60, 63, 64, 82]);

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::gate1::{audit_instrument, InstProfile};
    use aq_suite::kit::proof::{heard, part, play};

    #[test]
    fn gate1_percussion() {
        audit_instrument::<aq_suite::kit::Kit<Sound>>("AQ Percussion", &PARAMS, PRESETS, &InstProfile { pitched: false, max_peak: 1.0, tail_s: 12.0, presets: (24, 40), min_rms: 0.0005, latency_48k: 0 });
    }

    #[test]
    fn every_recording_is_there() { players::proof(&FILES); }

    #[test]
    fn every_key_of_the_map_sounds_and_every_recording_has_a_key() {
        let bank = players::fetch(FILES[0]).unwrap();
        for voice in &bank.voices { assert!(KEYS.iter().any(|z| z.voice == *voice), "{voice} lies under no key"); }
        for z in &KEYS {
            let v = play::<Sound>(&[("space", "0"), ("loose", "0")], &[z.from], 0.9, 0.1, 0.5);
            assert!(heard(part(&v, 0.0, 0.2)) > -50.0, "{} under key {}: {:.1} dB", z.voice, z.from, heard(part(&v, 0.0, 0.2)));
        }
        // Everything the picture offers can be played.
        for t in TABLE.things { for (key, name) in t.sounds { assert!(KEYS.iter().any(|z| z.from == *key), "{}: {name}", t.name); } }
        let quiet = play::<Sound>(&[("space", "0")], &[55], 0.9, 0.3, 0.5);
        assert!(heard(part(&quiet, 0.0, 0.5)) < -90.0);
    }

    #[test]
    fn it_rings_as_long_as_it_may_and_the_mix_is_heard() {
        let at = |more: &[(&'static str, &'static str)], key| { let all: Vec<_> = [("space", "0"), ("loose", "0")].into_iter().chain(more.iter().copied()).collect(); play::<Sound>(&all, &[key], 0.9, 0.05, 1.5) };
        let later = |v: &aq_suite::audit::Stereo| heard(part(v, 0.3, 0.6));
        assert!(later(&at(&[], 41)) > later(&at(&[("ring", "9")], 41)) + 15.0);
        assert!(heard(part(&at(&[("darbuka", "0")], 41), 0.0, 0.3)) < -80.0 && heard(part(&at(&[("congas", "0")], 41), 0.0, 0.3)) > -40.0);
    }
}
