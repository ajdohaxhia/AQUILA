// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use aquila_synths::proof::*;

use super::*;
use crate::wheels::{WHEELS, hertz, wheel};

/// A single sound, straight from the contacts: one bar, nothing after it.
const BARE: &[(&str, &str)] = &[
    ("bar_16", "0"), ("bar_5_1_3", "0"), ("bar_8", "8"), ("percussion", "Off"), ("vibrato", "Off"), ("click", "0"), ("age", "0"), ("drive", "0"),
    ("swell", "100"), ("speaker", "Off"), ("room", "0"),
];

fn bare(and: &[(&str, &str)]) -> Bench<Organ> { Bench::new(RATE, &[BARE, and].concat()) }

/// Cents from `b` to `a`.
fn cents(a: f64, b: f64) -> f64 { 1200.0 * (a / b).log2() }

#[test]
fn it_holds() { holds::<Organ>(&[], &[("bar_4", "4"), ("bar_2", "6"), ("bar_1", "2"), ("speaker", "Fast"), ("percussion", "Off"), ("vibrato", "V2")]); }

#[test]
fn the_wheels_are_as_fast_as_their_gears() {
    assert!((hertz(0) - 32.692).abs() < 1e-3 && (hertz(45) - 440.0).abs() < 1e-9 && (hertz(90) - 5924.571).abs() < 1e-3);
    for k in 0..WHEELS {
        let off = cents(hertz(k), 440.0 * 2f64.powf((k as f64 - 45.0) / 12.0));
        assert!(off.abs() < if k < 84 { 0.75 } else { 2.0 }, "wheel {}: {off:.2}", k + 1);
    }
    for rate in [44_100.0, 96_000.0] {
        for key in [24, 36, 45, 58, 69, 82, 96, 107, 114] {
            let mut bench = Bench::<Organ>::new(rate, BARE);
            bench.on(key, 1.0);
            bench.run(0.1);
            let hz = hertz(usize::from(key) - 24);
            let off = cents(pitch(&bench.run(0.6).0, hz, rate), hz);
            assert!(off.abs() < 0.05, "{key} at {rate}: {off:.3}");
        }
    }
}

#[test]
fn beyond_the_last_wheel_the_octaves_fold() {
    assert_eq!((wheel(36, 0), wheel(60, 2), wheel(96, 8), wheel(96, 3), wheel(0, 0), wheel(127, 8)), (0, 36, 84, 84, 0, 79));
    for (key, bar) in (0..=127).flat_map(|key| (0..BARS).map(move |bar| (key, bar))) {
        let at = i32::from(key) + [0, 7, 0, 0, 7, 0, 4, 7, 0][bar];
        assert!(wheel(key, bar) < WHEELS && (wheel(key, bar) as i32 - at).rem_euclid(12) == 0, "{key} {bar}");
    }
}

#[test]
fn a_bar_grows_by_three_decibels_a_step() {
    let loud = |out: &str| { let mut bench = bare(&[("bar_8", out)]); bench.on(60, 0.8); bench.run(0.1); db(rms(&bench.run(0.5).0)) };
    let all: Vec<f64> = ["1", "2", "3", "4", "5", "6", "7", "8"].map(loud).to_vec();
    for pair in all.windows(2) { assert!((2.8..3.1).contains(&(pair[1] - pair[0])), "{all:.1?}"); }
    assert!(loud("0") < -100.0);
}

#[test]
fn keys_that_share_a_wheel_add_up_in_step() {
    // The 4' of one key is the 8' of the key an octave above.
    let loud = |keys: &[u8]| { let mut bench = bare(&[("bar_8", "8"), ("bar_4", "8")]); for key in keys { bench.on(*key, 0.8); } bench.run(0.1); level(&bench.run(0.5).0, hertz(48), RATE) };
    let (one, both) = (loud(&[60]), loud(&[60, 72]));
    let wanted = 2.0 / (1.0 + f64::from(SHARED));
    assert!((both / one / wanted - 1.0).abs() < 0.02, "{}", both / one);
}

#[test]
fn percussion_dies_away_as_it_says_and_only_the_first_key_has_it() {
    let alone = [("bar_8", "0"), ("percussion", "Third"), ("strike", "Loud")];
    for (fade, seconds) in [("Fast", 1.0), ("Slow", 4.0)] {
        let mut bench = bare(&[&alone[..], &[("fade", fade)]].concat());
        bench.on(60, 0.8);
        bench.run(0.05);
        let (first, then) = (level(&bench.run(0.1).0, hertz(55), RATE), level(&bench.run(0.1).0, hertz(55), RATE));
        let heard = 60.0 * 0.1 / (db(first) - db(then));
        assert!((heard / seconds - 1.0).abs() < 0.03, "{fade}: {heard:.2} s");
    }
    let mut bench = bare(&alone);
    let mut strike = |down: &[u8], up: &[u8]| {
        for key in up { bench.off(*key); }
        for key in down { bench.on(*key, 0.8); }
        let loud = db(rms(&bench.run(0.1).0));
        bench.run(1.5);
        loud
    };
    let first = strike(&[60], &[]);
    let (second, together, again) = (strike(&[64], &[]), strike(&[67], &[60]), strike(&[60, 64], &[64, 67]));
    assert!(first > -26.0 && second < -90.0 && together < -90.0 && again > first, "{first:.1} {second:.1} {together:.1} {again:.1}");
}

#[test]
fn percussion_takes_the_last_bar_and_when_loud_a_little_of_the_others() {
    let loud = |set: &[(&str, &str)]| { let mut bench = bare(set); bench.on(60, 0.8); bench.run(2.0); db(rms(&bench.run(0.5).0)) };
    let plain = loud(&[]);
    assert!((plain - loud(&[("percussion", "Second"), ("strike", "Soft")])).abs() < 0.1);
    assert!((2.8..3.1).contains(&(plain - loud(&[("percussion", "Second"), ("strike", "Loud")]))));
    assert!(loud(&[("bar_8", "0"), ("bar_1", "8")]) > -30.0 && loud(&[("bar_8", "0"), ("bar_1", "8"), ("percussion", "Third")]) < -90.0);
}

/// How far the pitch of a plain tone goes up and down, in cents, and how often in a second.
fn sway(v: &[f32], hz: f64) -> (f64, f64, f64) {
    let ups: Vec<f64> = v.windows(2).enumerate().filter(|(_, w)| w[0] < 0.0 && w[1] >= 0.0).map(|(k, w)| k as f64 - f64::from(w[0]) / f64::from(w[1] - w[0])).collect();
    // Over eight turns of the tone.
    let bent: Vec<f64> = ups.windows(9).map(|w| cents(8.0 * f64::from(RATE) / (w[8] - w[0]), hz)).collect();
    let rounds = bent.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count() as f64;
    (bent.iter().copied().fold(f64::MIN, f64::max), bent.iter().copied().fold(f64::MAX, f64::min), rounds / (v.len() as f64 / f64::from(RATE)))
}

#[test]
fn the_vibrato_goes_deeper_and_stays_in_tune() {
    for (which, deep) in [("V1", 12.5), ("V2", 19.0), ("V3", 28.0)] {
        let mut bench = bare(&[("vibrato", which)]);
        bench.on(69, 0.8);
        bench.run(0.2);
        let (up, down, rounds) = sway(&bench.run(3.0).0, 440.0);
        assert!((up / deep - 1.0).abs() < 0.12 && (down / deep + 1.0).abs() < 0.12 && (6.4..7.2).contains(&rounds), "{which}: {up:.1} {down:.1}, {rounds:.1} times a second");
    }
    // With the plain sound beside it, some tones all but vanish each time the wiper comes by.
    let swing = |which: &str| {
        let mut bench = bare(&[("vibrato", which)]);
        bench.on(81, 0.8);
        bench.run(0.2);
        let loud: Vec<f64> = bench.run(1.0).0.chunks(240).map(rms).collect();
        db(loud.iter().copied().fold(0.0, f64::max) / loud.iter().copied().fold(1.0, f64::min))
    };
    assert!(swing("V3") < 2.0 && swing("C3") > 10.0, "{:.1} {:.1}", swing("V3"), swing("C3"));
}

#[test]
fn the_click_hears_how_a_key_is_struck_and_the_tone_does_not() {
    // What lies far over the tone, as it begins, against the tone.
    let click = |knob: &str, hard: f32| {
        let mut all = Vec::new();
        for key in [48, 53, 58, 63, 68] {
            let mut bench = bare(&[("bar_16", "8"), ("bar_4", "8"), ("click", knob)]);
            bench.run(0.013 * f32::from(key));
            bench.on(key, hard);
            let v = bench.run(0.02).0;
            let sharp: Vec<f32> = v.windows(4).map(|w| w[3] - 3.0 * w[2] + 3.0 * w[1] - w[0]).collect();
            bench.run(0.1);
            all.push(db(rms(&sharp) / rms(&bench.run(0.2).0)));
        }
        all.iter().sum::<f64>() / all.len() as f64
    };
    let knob: Vec<f64> = ["0", "20", "40", "60", "80", "100"].map(|k| click(k, 0.8)).to_vec();
    assert!(knob.windows(2).all(|w| w[1] > w[0] + 1.5) && knob[5] > knob[0] + 40.0, "{knob:.1?}");
    assert!(click("50", 1.0) > click("50", 0.2) + 3.0, "{:.1} {:.1}", click("50", 1.0), click("50", 0.2));
    let tone = |hard: f32| { let mut bench = bare(&[]); bench.on(60, hard); bench.run(0.1); rms(&bench.run(0.5).0) };
    assert!((tone(0.05) / tone(1.0) - 1.0).abs() < 1e-3);
}

#[test]
fn the_wheel_brings_the_speaker_up_to_fast() {
    // Where the loudness of a high tone swings most, in turns a second.
    let turns = |v: &[f32]| {
        let loud: Vec<f32> = v.chunks(480).map(|part| rms(part) as f32).collect();
        let middle = loud.iter().sum::<f32>() / loud.len() as f32;
        let loud: Vec<f32> = loud.iter().map(|v| v - middle).collect();
        (4..120).map(|k| f64::from(k) * 0.1).max_by(|a, b| level(&loud, *a, 100.0).total_cmp(&level(&loud, *b, 100.0))).unwrap_or(0.0)
    };
    let mut bench = bare(&[("speaker", "Slow")]);
    bench.on(98, 0.8);
    bench.run(0.5);
    let slow = turns(&bench.run(8.0).0);
    bench.event(NoteEvent::MidiCC { timing: 0, channel: 0, cc: 1, value: 1.0 });
    bench.run(4.0);
    let fast = turns(&bench.run(4.0).0);
    bench.event(NoteEvent::MidiCC { timing: 0, channel: 0, cc: 1, value: 0.0 });
    bench.run(5.0);
    let after = turns(&bench.run(8.0).0);
    assert!((0.7..=1.7).contains(&slow) && (6.4..=7.0).contains(&fast) && (after - slow).abs() < 0.15, "{slow:.1} {fast:.1} {after:.1}");
}

#[test]
fn nothing_foreign_is_heard() {
    // The clean organ, and the driven valve on the highest keys, where its harmonics fold back first.
    for (drive, most) in [("0", -110.0), ("60", -100.0), ("100", -80.0)] {
        for (key, rate) in [(84, 44_100.0), (96, 44_100.0), (108, 44_100.0), (108, 96_000.0)] {
            let mut bench = Bench::<Organ>::new(rate, &[BARE, &[("drive", drive)]].concat());
            bench.on(key, 0.8);
            bench.run(0.3);
            // The window itself leaves -92 dB.
            let rest = foreign(&bench.run(1.6).0, hertz(usize::from(key) - 24), rate);
            assert!(rest < f64::max(most, -91.0), "{key} at {rate}, drive {drive}: {rest:.1} dB");
        }
    }
}

#[test]
fn both_hands_and_every_bar_stay_in_hand() {
    let keys = [36, 43, 48, 52, 55, 60, 64, 67, 72, 76];
    let loud = |set: &[(&str, &str)], keys: &[u8]| {
        let mut bench = Bench::<Organ>::new(RATE, set);
        for key in keys { bench.on(*key, 0.8); }
        let (l, r) = bench.run(3.0);
        peak(&l).max(peak(&r))
    };
    let one = db(f64::from(loud(&[], &[60])));
    assert!((-13.5..-10.5).contains(&one), "one key: {one:.1} dB");
    assert!(loud(&[], &keys[..8]) < 0.75);
    let all: Vec<(&str, &str)> = PARAMS[..BARS].iter().map(|p| (p.id, "8")).collect();
    for (drive, swell, speaker) in [("0", "75", "Slow"), ("0", "100", "Fast"), ("50", "100", "Off"), ("100", "100", "Fast")] {
        let most = loud(&[&all[..], &[("drive", drive), ("swell", swell), ("speaker", speaker)]].concat(), &keys);
        assert!(most < 1.0, "drive {drive}, {speaker}: {most}");
    }
}

#[test]
fn a_knob_that_jumps_does_not_click() {
    // Far over everything that the chord sounds, before and after each jump.
    let sharp = |v: &[f32]| peak(&v.windows(5).map(|w| w[4] - 4.0 * w[3] + 6.0 * w[2] - 4.0 * w[1] + w[0]).collect::<Vec<f32>>());
    let jumps: &[(&str, &[&str])] = &[
        ("bar_4", &["8", "0"]), ("percussion", &["Third", "Second", "Off"]), ("vibrato", &["V3", "C1", "Off"]), ("speaker", &["Off", "Fast", "Stop", "Slow"]),
        ("tone", &["-100", "0"]), ("swell", &["0", "75"]), ("room", &["100", "0"]), ("balance", &["100", "0"]), ("depth", &["0", "70"]), ("spread", &["0", "80"]),
        ("output", &["-24", "0"]), ("bend", &["12", "2"]), ("weight", &["0", "100"]), ("click", &["100", "0"]),
    ];
    for (id, values) in jumps {
        let mut bench = bare(&[("speaker", "Slow"), ("swell", "75")]);
        for key in [48, 55, 60, 64] { bench.on(key, 0.8); }
        bench.run(0.5);
        for value in *values {
            let before = sharp(&bench.run(0.2).0);
            bench.change(&[(id, value)]);
            let after = sharp(&bench.run(0.2).0);
            bench.run(0.6);
            assert!(after < 2.5 * before.max(4e-5), "{id} to {value}: {after:.1e} after {before:.1e}");
        }
    }
}

#[test]
fn a_bent_note_begins_where_it_is_bent() {
    let mut bench = bare(&[("bend", "2")]);
    bench.on(69, 0.8);
    bench.run(0.1);
    bench.off(69);
    bench.run(0.2);
    // The wheel moves while no key is down.
    bench.event(NoteEvent::MidiPitchBend { timing: 0, channel: 0, value: 1.0 });
    bench.on(69, 0.8);
    bench.run(0.01);
    let (up, down, _) = sway(&bench.run(0.5).0, 440.0 * 2f64.powf(1.0 / 6.0));
    assert!(up.abs() < 0.5 && down.abs() < 0.5, "{up:.2} {down:.2}");
}

#[test]
fn a_room_rings_as_long_as_it_says() {
    for (knob, seconds) in [("20", 0.78), ("60", 1.87), ("100", 4.5)] {
        assert!((Room::seconds(knob.parse::<f32>().unwrap_or(0.0) / 100.0) - seconds).abs() < 0.01);
        let mut bench = bare(&[("room", knob), ("bar_4", "8"), ("bar_2", "6")]);
        for key in [48, 53, 58, 63] { bench.on(key, 0.8); }
        bench.run(0.5);
        for key in [48, 53, 58, 63] { bench.off(key); }
        bench.run(0.1);
        let part = 0.25 * seconds;
        let (first, then) = (db(rms(&bench.run(part).0)), db(rms(&bench.run(part).0)));
        let heard = 60.0 * part / (first - then) as f32;
        assert!((heard / seconds - 1.0).abs() < 0.2, "{knob}: {heard:.2} s for {seconds}");
    }
}

/// Counts what a thread asks the system for while it is watched.
struct Watched;

thread_local! { static ASKED: Cell<Option<usize>> = const { Cell::new(None) }; }

unsafe impl GlobalAlloc for Watched {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = ASKED.try_with(|asked| asked.set(asked.get().map(|n| n + 1)));
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) { unsafe { System.dealloc(at, layout) } }
}

#[global_allocator]
static WATCHED: Watched = Watched;

#[test]
fn it_asks_for_no_memory_while_it_plays() {
    let mut bench = Bench::<Organ>::new(RATE, &[]);
    let (mut l, mut r) = ([0.0; STRETCH], [0.0; STRETCH]);
    let start = bench.steps.clone();
    ASKED.set(Some(0));
    for round in 0..PARAMS.len() * 4 {
        let (k, setting) = (round / 4, &SPEC.settings[round / 4]);
        bench.steps.copy_from_slice(&start);
        bench.steps[k] = [setting.range.0, setting.range.1, setting.start, setting.range.1][round % 4];
        for key in 0..12 { if round % 2 == 0 { bench.on(30 + 5 * key, 0.9); } else { bench.off(30 + 5 * key); } }
        bench.event(NoteEvent::MidiCC { timing: 0, channel: 0, cc: 1, value: (round % 3) as f32 / 2.0 });
        for _ in 0..12 {
            bench.synth.set(&bench.steps, &bench.song);
            bench.synth.render(&mut l, &mut r, None);
        }
    }
    let asked = ASKED.replace(None);
    assert_eq!(asked, Some(0));
}

/// A registration as organists write it, and what is set beside it.
macro_rules! stops {
    ($name:literal, $a:literal $b:literal $c:literal $d:literal $e:literal $f:literal $g:literal $h:literal $i:literal $(, $id:ident $value:literal)*) => {
        ($name, &[
            ("bar_16", stringify!($a)), ("bar_5_1_3", stringify!($b)), ("bar_8", stringify!($c)), ("bar_4", stringify!($d)), ("bar_2_2_3", stringify!($e)),
            ("bar_2", stringify!($f)), ("bar_1_3_5", stringify!($g)), ("bar_1_1_3", stringify!($h)), ("bar_1", stringify!($i)), $((stringify!($id), $value)),*
        ])
    };
}

const PRESETS: Presets = &[
    ("Default", &[]),
    stops!("Jazz/Trio lead", 8 8 8 0 0 0 0 0 0, percussion "Third", strike "Soft", fade "Fast", vibrato "C3", click "50", drive "20", speaker "Slow", room "15"),
    stops!("Jazz/Late set", 8 2 6 4 2 0 0 0 0, percussion "Third", strike "Soft", fade "Slow", vibrato "C2", click "25", drive "10", tone "-15", swell "65", speaker "Slow", depth "40", room "35", output "3.5"),
    stops!("Jazz/Whistling chords", 8 0 0 0 0 0 8 8 8, percussion "Off", vibrato "C3", click "35", drive "10", speaker "Slow", room "20", output "-2"),
    stops!("Jazz/Bright trio", 8 8 8 8 4 2 0 0 0, percussion "Third", strike "Soft", fade "Fast", vibrato "C3", click "60", drive "22", tone "15", speaker "Slow", room "15", output "-1.5"),
    stops!("Jazz/Left hand comp", 0 0 8 5 3 0 0 0 0, percussion "Off", vibrato "C1", click "45", drive "10", speaker "Stop", room "15", output "2.5"),
    stops!("Jazz/Walking bass", 8 4 8 0 0 0 0 0 0, percussion "Off", vibrato "Off", click "75", drive "42", tone "-15", speaker "Stop", balance "-25", room "10", output "1"),
    stops!("Gospel/Shout", 8 8 8 8 8 8 8 8 8, percussion "Off", vibrato "C3", click "45", drive "35", speaker "Fast", room "25", output "-4.5"),
    stops!("Gospel/Sunday morning", 8 8 8 8 0 0 0 0 8, percussion "Off", vibrato "C3", click "40", drive "25", speaker "Slow", room "30", output "-2.5"),
    stops!("Gospel/Quiet prayer", 8 0 8 0 0 0 0 0 6, percussion "Off", vibrato "C3", click "25", drive "10", swell "55", speaker "Slow", room "45", output "6.5"),
    stops!("Gospel/Lift the choir", 6 8 8 8 6 6 4 4 8, percussion "Off", vibrato "C2", click "40", drive "30", tone "10", speaker "Fast", room "35", output "-3"),
    stops!("Rock/Overdriven riff", 8 8 8 6 0 0 0 0 0, percussion "Off", vibrato "Off", click "50", drive "78", tone "5", swell "85", speaker "Stop", depth "70", room "20", output "-4.5"),
    stops!("Rock/Big stage", 8 8 8 8 0 0 0 0 0, percussion "Third", strike "Loud", fade "Fast", vibrato "C3", click "50", drive "60", speaker "Fast", room "35", output "-2"),
    stops!("Rock/Growling low end", 8 8 4 0 0 0 0 0 0, percussion "Off", vibrato "Off", click "45", drive "100", tone "-30", swell "90", speaker "Slow", balance "-35", room "15", output "-5.5"),
    stops!("Rock/Screaming lead", 8 8 8 8 6 6 5 5 8, percussion "Second", strike "Loud", fade "Slow", vibrato "C3", click "50", drive "85", tone "15", swell "90", speaker "Fast", room "30", output "-6"),
    stops!("Soul/Tight groove", 8 8 8 8 0 0 0 0 0, percussion "Second", strike "Loud", fade "Fast", vibrato "C1", click "65", drive "48", tone "10", speaker "Stop", room "12", output "-2.5"),
    stops!("Soul/Behind the singer", 0 0 8 6 4 4 2 0 0, percussion "Off", vibrato "C2", click "20", drive "12", tone "-10", swell "60", speaker "Slow", depth "50", room "35", output "6"),
    stops!("Soul/Horn section", 0 6 8 8 8 8 4 0 0, percussion "Off", vibrato "Off", click "65", drive "55", tone "10", speaker "Stop", room "20", output "-4"),
    stops!("Reggae/Bubble", 8 0 8 4 0 0 0 0 0, percussion "Off", vibrato "Off", click "75", drive "25", tone "-35", speaker "Fast", depth "65", room "12", output "2"),
    stops!("Reggae/Offbeat", 0 0 8 8 0 8 0 0 4, percussion "Off", vibrato "Off", click "70", drive "25", tone "15", speaker "Slow", room "10", output "0.5"),
    stops!("Reggae/Dub smoke", 8 8 0 0 0 0 0 0 8, percussion "Off", vibrato "V3", click "40", age "50", drive "50", tone "-15", speaker "Slow", weight "180", room "70", output "-1"),
    stops!("Ballad/Slow burn", 8 4 8 4 0 0 0 0 0, percussion "Off", vibrato "C3", click "25", drive "25", swell "65", speaker "Slow", room "35", output "3.5"),
    stops!("Ballad/Candlelight", 0 0 8 4 0 0 0 0 0, percussion "Off", vibrato "V2", click "15", drive "5", tone "-15", swell "60", speaker "Slow", room "40", output "9.5"),
    stops!("Ballad/Grand procession", 6 8 8 6 0 0 0 0 0, percussion "Second", strike "Soft", fade "Slow", vibrato "C1", click "30", drive "20", speaker "Slow", room "45", output "-1.5"),
    stops!("Theatre/Intermission", 8 4 8 8 0 8 4 4 6, percussion "Off", vibrato "V3", click "20", drive "15", speaker "Fast", weight "60", room "55", output "-1"),
    stops!("Theatre/Carousel", 0 0 8 0 0 8 8 0 8, percussion "Off", vibrato "V3", click "30", age "45", drive "10", tone "5", speaker "Fast", room "35", output "-1.5"),
    stops!("Theatre/Silent film", 8 0 8 0 8 0 4 0 4, percussion "Off", vibrato "V2", click "35", age "80", drive "30", tone "-25", speaker "Fast", depth "80", room "40", output "1.5"),
    stops!("Church/Soft flutes", 0 0 8 0 2 0 0 0 0, percussion "Off", vibrato "Off", click "5", age "5", drive "0", speaker "Off", room "80", output "6"),
    stops!("Church/Principal chorus", 0 2 7 6 5 4 3 3 2, percussion "Off", vibrato "Off", click "8", age "8", drive "5", speaker "Off", room "85", output "4.5"),
    stops!("Church/Full organ", 8 6 8 8 7 8 7 8 8, percussion "Off", vibrato "Off", click "10", age "10", drive "12", tone "-10", speaker "Off", room "100", output "-3.5"),
    stops!("Church/Evening hymn", 6 0 8 4 0 2 0 0 0, percussion "Off", vibrato "V1", click "8", age "10", drive "5", tone "-10", speaker "Slow", depth "30", room "75", output "2.5"),
    stops!("Drone/Engine room", 8 8 4 0 0 0 0 0 0, percussion "Off", vibrato "Off", click "10", age "100", drive "75", tone "-40", speaker "Slow", weight "200", depth "90", room "60", output "-2.5"),
    stops!("Drone/Glass", 0 0 0 0 0 6 5 7 8, percussion "Off", vibrato "V3", click "0", age "10", drive "0", speaker "Slow", depth "80", room "100", output "1"),
    stops!("Drone/Old dynamo", 8 0 0 0 0 0 4 0 6, percussion "Off", vibrato "C3", click "10", age "100", drive "50", speaker "Slow", weight "150", depth "80", room "75", output "1"),
    stops!("Bass/Foot pedals", 8 0 5 0 0 0 0 0 0, percussion "Off", vibrato "Off", click "15", drive "8", tone "-50", speaker "Off", room "0", output "5"),
    stops!("Bass/Driven pedals", 8 4 8 6 0 0 0 0 0, percussion "Off", vibrato "Off", click "55", drive "82", tone "-20", swell "85", speaker "Stop", balance "-30", room "5", output "-5"),
    stops!("Studio/Straight from the console", 8 8 8 0 0 0 0 0 0, percussion "Third", strike "Soft", fade "Fast", vibrato "C3", click "45", drive "10", speaker "Off", room "0", output "0.5"),
    stops!("Studio/Every bar out", 8 8 8 8 8 8 8 8 8, percussion "Off", vibrato "Off", click "40", drive "10", speaker "Slow", room "10", output "-4.5"),
];

#[test]
fn the_presets_are_level_with_each_other() {
    presets::<Organ>(PRESETS);
    // The same phrase as there: none may be far louder or quieter to the ear than another.
    let loud: Vec<(f64, &str)> = PRESETS.iter().map(|(name, set)| {
        let mut bench = Bench::<Organ>::new(RATE, set);
        let mut all = Vec::new();
        for key in Organ::KEYS {
            bench.on(key, 0.8);
            all.extend(bench.run(0.25).0);
            bench.off(key);
            all.extend(bench.run(0.15).0);
        }
        (db(rms(&all)), *name)
    }).collect();
    let (least, most) = loud.iter().fold((f64::MAX, f64::MIN), |(a, b), (v, _)| (a.min(*v), b.max(*v)));
    assert!(most - least < 5.0, "{loud:.1?}");
}

#[test]
#[ignore = "measures"]
fn load() {
    let all: Vec<(&str, &str)> = PARAMS[..BARS].iter().map(|p| (p.id, "8")).chain([("age", "100"), ("room", "60"), ("drive", "80")]).collect();
    for (name, set) in [("as it opens", &[][..]), ("everything out and on", &all), ("bare", BARE)] {
        println!("ML Organ, eight keys, {name}: {:.1} %", aquila_synths::proof::load::<Organ>(set));
    }
}

/// Chords and lines: when, for how long (in beats), how hard, and which keys, a hand's breadth of time from one to the next.
fn piece(parts: &[(f32, f32, f32, &[u8])]) -> Vec<aquila_synths::proof::Key> {
    parts.iter().flat_map(|&(at, long, hard, keys)| keys.iter().enumerate().map(move |(n, key)| (at + 0.012 * n as f32, long, *key, hard))).collect()
}

/// Single keys one after the other, `each` beats apart.
fn run(from: f32, each: f32, long: f32, hard: f32, keys: &[u8]) -> Vec<aquila_synths::proof::Key> {
    keys.iter().enumerate().map(|(n, key)| (from + each * n as f32, long, *key, if n % 2 == 0 { hard } else { 0.8 * hard })).collect()
}

fn preset(name: &str) -> &'static [(&'static str, &'static str)] { PRESETS.iter().find(|p| p.0 == name).expect("a preset").1 }

#[test]
fn demo() {
    // A blues in F, both hands off the keys often enough for percussion to speak.
    let blues = [
        piece(&[
            (0.0, 0.5, 0.8, &[72]), (0.66, 0.3, 0.7, &[75]), (1.0, 0.9, 0.95, &[77]), (1.66, 0.22, 0.6, &[51, 57, 62]),
            (2.0, 0.3, 0.9, &[80]), (2.66, 0.3, 0.7, &[77]), (3.0, 0.3, 0.8, &[75]), (3.66, 0.3, 0.7, &[72]),
            (4.0, 0.9, 0.9, &[74]), (4.66, 0.22, 0.6, &[50, 56, 60]), (5.0, 0.3, 0.8, &[77]), (5.66, 0.3, 0.7, &[74]),
            (6.0, 0.6, 0.9, &[70]), (6.66, 0.3, 0.7, &[68]), (7.0, 0.5, 0.8, &[67]), (7.66, 0.2, 0.6, &[65]),
            (7.92, 0.07, 0.9, &[68]), (8.0, 1.5, 0.95, &[69]), (8.66, 0.22, 0.6, &[51, 57, 62]), (9.66, 0.22, 0.6, &[51, 55, 62]),
            (10.0, 0.3, 0.8, &[72]), (10.66, 0.3, 0.7, &[75]),
        ]),
        run(11.0, 0.333, 0.28, 0.85, &[74, 75, 76, 77, 75, 72, 77, 75, 72, 77, 75, 72]),
        piece(&[
            (15.0, 0.5, 0.95, &[80]), (15.66, 0.3, 0.7, &[77]),
            (16.0, 0.4, 0.9, &[62, 68, 74, 77]), (16.66, 1.1, 0.8, &[62, 68, 74, 77]), (18.0, 0.4, 0.9, &[65, 68, 71, 77]), (18.66, 1.1, 0.8, &[65, 68, 71, 77]),
            (20.0, 0.4, 0.9, &[60, 69, 72, 77]), (20.66, 1.1, 0.8, &[60, 69, 72, 75]), (22.0, 0.4, 0.9, &[54, 60, 65, 70]), (22.66, 1.1, 0.8, &[54, 60, 65, 69]),
            (24.0, 0.4, 0.9, &[58, 65, 69, 74]), (24.66, 1.1, 0.8, &[58, 65, 69, 74]), (26.0, 0.4, 0.9, &[58, 64, 69, 74]), (26.66, 1.1, 0.8, &[58, 64, 68, 73]),
            (28.0, 2.8, 0.95, &[41, 57, 62, 67, 72, 77]),
        ]),
    ].concat();
    aquila_synths::proof::demo::<Organ>("ML Organ, a blues", preset("Jazz/Trio lead"), 140.0, &blues, 0.8);
    // The end of a service, with everything out and the speaker fast.
    let service = [
        piece(&[
            (0.0, 1.4, 0.9, &[36, 43, 64, 67, 72]), (1.5, 0.22, 0.7, &[64, 67, 72]), (1.75, 0.22, 0.7, &[65, 69, 72]),
            (2.0, 0.9, 0.9, &[40, 67, 70, 72, 76]), (3.0, 0.9, 0.9, &[41, 69, 72, 77]), (4.0, 0.9, 0.9, &[42, 69, 72, 75, 78]), (5.0, 0.9, 0.9, &[43, 67, 72, 76, 79]),
            (6.0, 0.9, 0.9, &[45, 67, 73, 76, 79]), (7.0, 0.9, 0.9, &[38, 66, 72, 76, 78]), (8.0, 0.9, 0.9, &[43, 65, 69, 72, 77]), (9.0, 0.9, 0.8, &[43, 55]),
        ]),
        run(9.0, 0.125, 0.13, 0.9, &[67, 69, 72, 74, 76, 79, 81, 83]),
        piece(&[(10.0, 1.9, 0.95, &[36, 48, 67, 72, 76, 84])]),
        run(11.0, 0.125, 0.12, 0.8, &[79, 81, 79, 81, 79, 81, 79]),
        piece(&[(12.0, 0.9, 0.9, &[41, 69, 72, 77, 81]), (13.0, 0.6, 0.9, &[41, 68, 72, 77, 80])]),
        // The palm goes up the white keys.
        run(13.6, 0.04, 0.06, 1.0, &[60, 62, 64, 65, 67, 69, 71, 72, 74, 76, 77, 79, 81, 83]),
        piece(&[(14.16, 3.2, 1.0, &[36, 43, 48, 64, 67, 72, 76, 84])]),
    ].concat();
    aquila_synths::proof::demo::<Organ>("ML Organ, the end of a service", preset("Gospel/Shout"), 84.0, &service, 1.0);
    let riff = [
        piece(&[
            (0.0, 0.45, 1.0, &[38, 50, 57, 62]), (0.75, 0.2, 0.8, &[50, 57, 62]), (1.5, 0.4, 1.0, &[41, 53, 60, 65]), (2.0, 0.7, 1.0, &[43, 55, 62, 67]),
            (3.0, 0.45, 0.9, &[41, 53, 60, 65]), (3.5, 0.45, 0.9, &[38, 50, 57, 62]),
            (4.0, 0.45, 1.0, &[38, 50, 57, 62]), (4.75, 0.2, 0.8, &[50, 57, 62]), (5.5, 0.4, 1.0, &[41, 53, 60, 65]), (6.0, 0.4, 1.0, &[44, 56, 63, 68]),
            (6.5, 1.3, 1.0, &[43, 55, 62, 67]), (8.0, 3.9, 0.9, &[38, 45]),
        ]),
        run(8.0, 0.25, 0.24, 0.95, &[74, 77, 79, 80, 79, 77, 74, 72, 74, 77]),
        piece(&[(10.5, 0.9, 1.0, &[77, 81]), (11.5, 0.4, 0.9, &[74, 77]), (12.0, 0.9, 1.0, &[46, 53, 58, 65]), (13.0, 0.9, 1.0, &[48, 55, 60, 67]), (14.0, 4.0, 1.0, &[38, 50, 57, 62, 69, 74])]),
    ].concat();
    aquila_synths::proof::demo::<Organ>("ML Organ, a riff", preset("Rock/Overdriven riff"), 112.0, &riff, 1.0);
}
