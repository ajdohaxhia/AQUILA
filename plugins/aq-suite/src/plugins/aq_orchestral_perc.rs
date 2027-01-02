// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! AQ Orchestral Perc: timpani, bass drum, snare, cymbals, gong and the small metals of an orchestra under the lower half of
//! the keys, and under the upper half one of six mallet instruments: a glockenspiel, a xylophone, a marimba, a vibraphone,
//! tubular bells or a balafon. Every stroke is recorded.
//!
//! The mallets sound where an orchestra writes them: the glockenspiel two octaves above its keys, the xylophone one. Or they
//! have the whole keyboard to themselves. The recordings are those of VSCO 2 Community Edition and the Versilian Community
//! Sample Library (CC0), and how they are played back is [`aq_suite::kit::players`]; the stage they stand on is
//! [`aq_suite::kit::table`].

use aq_suite::core::ParamView;
use aq_suite::kit::players::{self, files, File, Patch, Way, Zone, THINGS};
use aq_suite::kit::table::{self, Table, Thing};
use aq_suite::kit::Read;
use aq_suite::photo;
use aq_suite::presets::PresetTable;
use aq_ui::control::{decibels, names, percent, time};
use aq_ui::{power, AqAct, AqLayout, AqPaint, AqTab, AqTool, Param, Scale};
use aquila_synths::Song;

static FILES: [&File; 7] = [&files::ORCHESTRAL, &files::GLOCKENSPIEL, &files::XYLOPHONE, &files::MARIMBA, &files::VIBRAPHONE, &files::TUBULAR_BELLS, &files::BALAFON];
const WAYS: [Way; 2] = [Way::Struck, Way::Roll];

const TIMPANI: u8 = 0;
const BASS: u8 = 1;
const SNARE: u8 = 2;
const CYMBALS: u8 = 3;
const GONG: u8 = 4;
const METAL: u8 = 5;
/// The first of the six that stand under the upper keys.
const MALLETS: u8 = 6;
/// How far above its keys each of them sounds.
const ABOVE: [i8; 6] = [24, 12, 0, 0, 12, 0];

const fn hit(key: u8, voice: &'static str, of: u8) -> Zone { Zone::one(key, voice, Way::Struck, of) }
const fn mallets(k: u8, from: u8, up: i8) -> Zone { Zone { from, to: 127, file: 1, voice: "", way: Some(Way::Struck), fixed: false, up, of: MALLETS + k } }

/// What lies under the keys with each of the six above middle C.
const fn keys(k: u8) -> [Zone; 14] {
    [
        hit(24, "bass-drum", BASS), hit(25, "whip", SNARE), hit(26, "snare", SNARE), hit(27, "anvil", METAL), hit(28, "clash-cymbals", CYMBALS), hit(29, "suspended-cymbal", CYMBALS), hit(30, "triangle", METAL),
        hit(31, "gong", GONG), hit(32, "sleigh-bells", METAL), Zone::one(33, "sleigh-bells", Way::Roll, METAL), hit(34, "bell-tree", METAL), Zone::one(35, "ratchet", Way::Roll, SNARE),
        Zone { from: 36, to: 59, file: 0, voice: "timpani", way: None, fixed: false, up: 0, of: TIMPANI }, mallets(k, 60, ABOVE[k as usize]),
    ]
}
static SPLIT: [[Zone; 14]; 6] = [keys(0), keys(1), keys(2), keys(3), keys(4), keys(5)];
/// Each of the six alone on the whole keyboard, where it was recorded.
static WHOLE: [[Zone; 1]; 6] = [[mallets(0, 0, 0)], [mallets(1, 0, 0)], [mallets(2, 0, 0)], [mallets(3, 0, 0)], [mallets(4, 0, 0)], [mallets(5, 0, 0)]];

static TABLE: Table = Table {
    things: &[
        Thing { name: "Timpani", photo: photo!("timpani"), at: (0.318, 0.37, 0.68), sounds: &[(41, "Low"), (46, "Middle"), (53, "High")], choice: None },
        Thing { name: "Bass Drum", photo: photo!("bass-drum"), at: (0.190, 0.36, 0.66), sounds: &[(24, "Hit")], choice: None },
        Thing { name: "Snare", photo: photo!("snare"), at: (0.252, 0.79, 0.40), sounds: &[(26, "Snare"), (25, "Whip"), (35, "Ratchet")], choice: None },
        Thing { name: "Cymbals", photo: photo!("clash-cymbals"), at: (0.142, 0.79, 0.42), sounds: &[(28, "Crash"), (29, "Mallet")], choice: None },
        Thing { name: "Gong", photo: photo!("gong"), at: (0.072, 0.36, 0.66), sounds: &[(31, "Hit")], choice: None },
        Thing { name: "Metal", photo: photo!("triangle"), at: (0.048, 0.80, 0.36), sounds: &[(30, "Triangle"), (27, "Anvil"), (32, "Sleigh Bells"), (33, "Roll"), (34, "Bell Tree")], choice: None },
        Thing { name: "Glockenspiel", photo: photo!("glockenspiel"), at: (0.400, 0.76, 0.58), sounds: &[(60, "Low"), (72, "Middle"), (84, "High")], choice: Some(0) },
        Thing { name: "Xylophone", photo: photo!("xylophone"), at: (0.565, 0.77, 0.60), sounds: &[(60, "Low"), (72, "Middle"), (84, "High")], choice: Some(1) },
        Thing { name: "Marimba", photo: photo!("marimba"), at: (0.650, 0.33, 1.00), sounds: &[(60, "Low"), (72, "Middle"), (84, "High")], choice: Some(2) },
        Thing { name: "Vibraphone", photo: photo!("vibraphone"), at: (0.875, 0.35, 0.86), sounds: &[(60, "Low"), (72, "Middle"), (84, "High")], choice: Some(3) },
        Thing { name: "Tubular Bells", photo: photo!("tubular-bells"), at: (0.452, 0.34, 0.70), sounds: &[(60, "Low"), (72, "Middle"), (84, "High")], choice: Some(4) },
        Thing { name: "Balafon", photo: photo!("balafon"), at: (0.765, 0.78, 0.68), sounds: &[(60, "Low"), (72, "Middle"), (84, "High")], choice: Some(5) },
    ],
    chosen: Some("mallets"),
    colors: (0x0d0e12, 0x2a2019),
};
/// From left to right, as they lie there.
const PLACES: [f32; THINGS] = [-0.35, -0.60, -0.45, -0.72, -0.90, -0.85, 0.0, 0.18, 0.28, 0.62, -0.06, 0.50];

aq_suite::kit_settings! {
    POWER power("bypass");
    MALLET names("mallets", "Mallets", &["Glockenspiel", "Xylophone", "Marimba", "Vibraphone", "Tubular Bells", "Balafon"], 0);
    WHERE names("keys", "Keys", &["Split", "Mallets"], 0);
    WAY names("way", "Timpani", &["Hit", "Roll"], 0);
    TUNE percent("tune", "Tune", -12, 12, 0);
    RING percent("ring", "Ring", 0, 100, 100);
    BRIGHT percent("bright", "Bright", -100, 100, 0);
    PUNCH percent("punch", "Punch", -100, 100, 0);
    LOOSE percent("loose", "Human", 0, 100, 30);
    DRIVE percent("drive", "Drive", 0, 100, 0);
    SPACE percent("space", "Space", 0, 100, 18);
    M_TIMPANI percent("timpani", "Timpani Level", 0, 100, 80);
    M_BASS percent("bass", "Bass Drum", 0, 100, 80);
    M_SNARE percent("snare", "Snare", 0, 100, 80);
    M_CYMBALS percent("cymbals", "Cymbals", 0, 100, 80);
    M_GONG percent("gong", "Gong", 0, 100, 80);
    M_METAL percent("metal", "Metal", 0, 100, 80);
    M_MALLETS percent("upper", "Mallets Level", 0, 100, 80);
    TOUCH percent("touch", "Touch", 0, 100, 75);
    SPREAD percent("spread", "Spread", 0, 100, 70);
    WHEEL percent("wheel", "Wheel Bright", 0, 100, 50);
    BEND Param { id: "bend", name: "Bend", scale: Scale::Even { min: 0.0, max: 12.0, steps: 12, digits: 0, unit: " st", low: "" }, start: 2 };
    TREMOLO percent("tremolo", "Tremolo", 0, 100, 0);
    TREMOLO_HZ Param { id: "tremolo_hz", name: "Tremolo Rate", scale: Scale::Even { min: 0.5, max: 10.0, steps: 95, digits: 1, unit: " Hz", low: "" }, start: 45 };
    TONE percent("tone", "Tone", -100, 100, 0);
    ECHO percent("echo", "Echo", 0, 100, 0);
    ECHO_TIME names("echo_time", "Echo Time", &["1/16", "1/8", "1/8 Dot", "1/4", "1/4 Dot", "1/2"], 1);
    SIZE time("size", "Room Size", 250.0, 4_000.0, 277);
    WIDTH percent("width", "Width", 0, 150, 100);
    LEVEL decibels("level", "Level", -18, 12, 0);
}

const MIX: [usize; THINGS] = [M_TIMPANI, M_BASS, M_SNARE, M_CYMBALS, M_GONG, M_METAL, M_MALLETS, M_MALLETS, M_MALLETS, M_MALLETS, M_MALLETS, M_MALLETS];
const MACROS: &[&str] = &["tune", "ring", "bright", "punch", "loose", "drive", "space"];
const TABS: &[AqTab] = &[
    AqTab::new("Keys", &["keys", "way", "touch", "spread", "wheel", "bend"]),
    AqTab::new("Mix", &["timpani", "bass", "snare", "cymbals", "gong", "metal", "upper"]),
    AqTab::new("FX", &["tremolo", "tremolo_hz", "tone", "echo", "echo_time", "size", "width", "level"]),
];
const LAYOUT: AqLayout = AqLayout::stage((24, 89), draw, AqTool { params: &["mallets"], act });

fn draw(p: &mut AqPaint) { table::draw(p, &TABLE); }
fn act(a: &mut AqAct) { table::act(a, &TABLE); }

aq_ui::aq_spec! {
    name: "AQ Orchestral Perc",
    short: "Orch Perc",
    about: "Timpani, drums, cymbals and gong under the lower keys, and one of six mallet instruments under the upper ones",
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
    ("Concert Stage", &[("space", "42"), ("size", "2.60 s"), ("level", "1.8")]),
    ("Xylophone", &[("mallets", "Xylophone"), ("space", "30"), ("level", "0.9")]),
    ("Marimba", &[("mallets", "Marimba"), ("keys", "Mallets"), ("space", "34"), ("size", "2.00 s"), ("level", "-2")]),
    ("Vibraphone", &[("mallets", "Vibraphone"), ("keys", "Mallets"), ("tremolo", "34"), ("tremolo_hz", "5.2 Hz"), ("space", "34"), ("size", "2.20 s"), ("level", "3")]),
    ("Tubular Bells", &[("mallets", "Tubular Bells"), ("space", "56"), ("size", "3.20 s"), ("level", "0.7")]),
    ("Balafon", &[("mallets", "Balafon"), ("keys", "Mallets"), ("space", "24"), ("level", "-1.8")]),
    ("Timpani Roll", &[("way", "Roll"), ("space", "48"), ("size", "2.80 s"), ("level", "1.5")]),
    ("Trailer Hits", &[("tune", "-7"), ("drive", "46"), ("punch", "30"), ("space", "78"), ("size", "4.00 s"), ("mallets", "Tubular Bells"), ("level", "-2.1")]),
    ("Giant Drum", &[("tune", "-12"), ("bass", "100"), ("drive", "24"), ("space", "66"), ("size", "3.60 s"), ("level", "-0.3")]),
    ("Tiny Orchestra", &[("tune", "7"), ("ring", "40"), ("bright", "12"), ("space", "18"), ("size", "900 ms"), ("level", "5.2")]),
    ("Night Vibes", &[("mallets", "Vibraphone"), ("keys", "Mallets"), ("tremolo", "70"), ("tremolo_hz", "3.4 Hz"), ("tone", "-24"), ("space", "54"), ("size", "3.00 s"), ("level", "2.8")]),
    ("Snow Globe", &[("mallets", "Glockenspiel"), ("keys", "Mallets"), ("echo", "40"), ("echo_time", "1/8 Dot"), ("bright", "-10"), ("space", "66"), ("size", "3.60 s"), ("level", "1.1")]),
    ("Clockwork", &[("mallets", "Xylophone"), ("ring", "22"), ("punch", "40"), ("loose", "8"), ("space", "10"), ("level", "4.4")]),
    ("Church Tower", &[("mallets", "Tubular Bells"), ("keys", "Mallets"), ("tune", "-5"), ("space", "90"), ("size", "4.00 s"), ("level", "-0.2")]),
    ("Haunted Bells", &[("mallets", "Tubular Bells"), ("tune", "-7"), ("bright", "-40"), ("tremolo", "40"), ("tremolo_hz", "1.2 Hz"), ("space", "80"), ("size", "4.00 s"), ("level", "3.8")]),
    ("Trap Bells", &[("mallets", "Glockenspiel"), ("keys", "Mallets"), ("ring", "70"), ("tone", "-20"), ("echo", "24"), ("width", "130"), ("space", "30"), ("level", "0.9")]),
    ("Savanna", &[("mallets", "Balafon"), ("loose", "60"), ("metal", "90"), ("space", "20"), ("size", "1.00 s"), ("level", "-1.1")]),
    ("Jazz Club", &[("mallets", "Vibraphone"), ("keys", "Mallets"), ("tremolo", "46"), ("tremolo_hz", "6.0 Hz"), ("touch", "90"), ("space", "22"), ("size", "1.20 s"), ("level", "3.5")]),
    ("Under Water", &[("mallets", "Marimba"), ("keys", "Mallets"), ("tone", "-64"), ("tremolo", "24"), ("tremolo_hz", "2.0 Hz"), ("echo", "26"), ("space", "60"), ("size", "3.20 s"), ("level", "-0.8")]),
    ("Lo-Fi Mallets", &[("mallets", "Vibraphone"), ("keys", "Mallets"), ("tone", "-44"), ("drive", "40"), ("width", "40"), ("loose", "60"), ("space", "10"), ("level", "-1")]),
    ("Cinema Boom", &[("bass", "100"), ("gong", "90"), ("tune", "-5"), ("drive", "34"), ("space", "86"), ("size", "4.00 s"), ("mallets", "Marimba"), ("level", "-2.5")]),
    ("Parade", &[("snare", "100"), ("cymbals", "92"), ("bass", "90"), ("punch", "34"), ("space", "16"), ("size", "800 ms"), ("mallets", "Glockenspiel"), ("level", "0.9")]),
    ("Temple Gong", &[("gong", "100"), ("metal", "90"), ("tune", "-3"), ("bright", "-20"), ("space", "72"), ("size", "4.00 s"), ("level", "3.7")]),
    ("Far Storm", &[("way", "Roll"), ("tune", "-4"), ("tone", "-46"), ("space", "100"), ("size", "4.00 s"), ("level", "-0.3")]),
    ("Soft Mallets", &[("mallets", "Marimba"), ("punch", "-60"), ("bright", "-36"), ("touch", "90"), ("space", "44"), ("size", "2.40 s"), ("level", "-1.1")]),
    ("Bright Mallets", &[("mallets", "Xylophone"), ("keys", "Mallets"), ("bright", "50"), ("punch", "46"), ("space", "14"), ("level", "-7.4")]),
];

/// What the shared settings say, and what lies on the table.
fn read(p: &ParamView<'_>, song: &Song) -> Read<Patch> {
    let mut r = players::read(p, song, &FILES, &WAYS);
    let part = |k: usize| p.f(k) / 100.0;
    let k = p.i(MALLET).clamp(0, 5) as usize;
    r.patch.also(FILES[1 + k]);
    // A mallet instrument goes on for a while when the key has come up; what lies under one key rings until it is over.
    (r.patch.map, r.patch.ring, r.patch.release) = (Some(if p.i(WHERE) == 0 { &SPLIT[k][..] } else { &WHOLE[k][..] }), players::ring(part(RING)), 4.0);
    (r.patch.tune, r.patch.punch, r.patch.drive, r.patch.place) = (p.f(TUNE), part(PUNCH), part(DRIVE), PLACES);
    for (to, k) in r.patch.mix.iter_mut().zip(MIX) { *to = (1.25 * part(k)).powi(2); }
    r
}

aq_suite::kit_recorded!(24, 4.0, read);
aq_suite::kit_plugin!(Sound, "com.aquila.studio.aq-orchestral-perc", "7a30d6c1e95b4f28a8c4125fb07e9d63", [28, 41, 46, 53, 60, 64, 67, 72]);

#[cfg(test)]
mod tests {
    use super::*;
    use aq_suite::gate1::{audit_instrument, InstProfile};
    use aq_suite::kit::proof::{heard, part, play};

    #[test]
    fn gate1_orchestral_perc() {
        audit_instrument::<aq_suite::kit::Kit<Sound>>("AQ Orchestral Perc", &PARAMS, PRESETS, &InstProfile { pitched: false, max_peak: 1.0, tail_s: 40.0, presets: (24, 40), min_rms: 0.0005, latency_48k: 0 });
    }

    #[test]
    fn every_recording_is_there() { players::proof(&FILES); }

    #[test]
    fn every_key_of_the_map_sounds_and_every_recording_has_a_key() {
        let bank = players::fetch(FILES[0]).unwrap();
        for voice in &bank.voices { assert!(SPLIT[0].iter().any(|z| z.voice == *voice), "{voice} lies under no key"); }
        for z in &SPLIT[0] {
            let v = play::<Sound>(&[("space", "0"), ("loose", "0")], &[z.from], 0.9, 0.3, 0.6);
            assert!(heard(part(&v, 0.0, 0.4)) > -45.0, "{} under key {}: {:.1} dB", z.voice, z.from, heard(part(&v, 0.0, 0.4)));
        }
        for t in TABLE.things { for (key, name) in t.sounds { assert!(SPLIT[0].iter().any(|z| (z.from..=z.to).contains(key)), "{}: {name}", t.name); } }
    }

    #[test]
    fn the_six_above_sound_where_an_orchestra_writes_them() {
        for (k, name) in ["Glockenspiel", "Xylophone", "Marimba", "Vibraphone", "Tubular Bells", "Balafon"].into_iter().enumerate() {
            for (keys, key) in [("Split", 76u8), ("Mallets", if k < 2 { 88 } else { 76 })] {
                // What a struck tube is heard at is not one of its partials.
                if k == 4 { continue; }
                let v = play::<Sound>(&[("space", "0"), ("loose", "0"), ("mallets", name), ("keys", keys)], &[key], 0.8, 0.8, 0.8);
                let want = f64::from(aquila_synths::player::hertz(f32::from(key) + if keys == "Split" { f32::from(ABOVE[k]) } else { 0.0 }));
                let off = 1_200.0 * (aq_suite::audit::exact_pitch(part(&v, 0.03, 0.5), 48_000.0, want) / want).log2();
                assert!(off.abs() < 25.0 && heard(part(&v, 0.0, 0.3)) > -40.0, "{name}, {keys}: {off:+.0} cents, {:.1} dB", heard(part(&v, 0.0, 0.3)));
            }
        }
    }

    #[test]
    fn a_roll_goes_on_and_the_mix_is_heard() {
        let at = |more: &[(&'static str, &'static str)], key, hold| { let all: Vec<_> = [("space", "0"), ("loose", "0")].into_iter().chain(more.iter().copied()).collect(); play::<Sound>(&all, &[key], 0.9, hold, 8.0) };
        let roll = at(&[("way", "Roll")], 48, 7.0);
        assert!(heard(part(&roll, 6.0, 6.9)) > heard(part(&roll, 1.0, 2.0)) - 5.0, "{:.1} {:.1}", heard(part(&roll, 6.0, 6.9)), heard(part(&roll, 1.0, 2.0)));
        assert!(heard(part(&roll, 7.6, 8.0)) < heard(part(&roll, 6.0, 6.9)) - 20.0);
        assert!(heard(part(&at(&[("gong", "0")], 31, 0.1), 0.0, 0.5)) < -80.0 && heard(part(&at(&[("timpani", "0")], 31, 0.1), 0.0, 0.5)) > -40.0);
    }
}
