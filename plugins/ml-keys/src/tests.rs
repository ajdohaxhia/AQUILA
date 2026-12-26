// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use aquila_synths::proof::*;

use lemon_small_fx::editor::Extension;

use super::*;

/// Nothing but what the pickup gives: no noise, no overtones, no effects, every key like the others.
const BARE: &[(&str, &str)] = &[("bell", "0"), ("noise", "0"), ("stretch", "0"), ("wear", "0"), ("drive", "0"), ("chorus", "0")];

const MODELS: [&str; 3] = ["Tine", "Reed", "Clav"];

fn bare(rate: f32, and: &[(&str, &str)]) -> Bench<Keys> { Bench::new(rate, &[BARE, and].concat()) }

fn hertz(key: u8) -> f64 { 440.0 * 2f64.powf((f64::from(key) - 69.0) / 12.0) }

/// Where the middle of a sound's strength lies, in Hz.
fn centre(v: &[f32]) -> f64 {
    let bins = spectrum(v);
    let each = f64::from(RATE) / (2.0 * bins.len() as f64);
    bins.iter().enumerate().map(|(k, a)| k as f64 * each * a * a).sum::<f64>() / bins.iter().map(|a| a * a).sum::<f64>()
}

/// Seconds that the part at `hz` takes to lose 60 dB, from `after` seconds on.
fn falls(bench: &mut Bench<Keys>, hz: f64, after: f32, over: f32) -> f64 {
    bench.run(after);
    let first = db(level(&bench.run(over).0, hz, RATE));
    let last = db(level(&bench.run(over).0, hz, RATE));
    60.0 * f64::from(over) / (first - last)
}

/// The sharpest corner of a sound against its peak: a click has one, a round wave next to none.
fn corner(v: &[f32]) -> f32 { v.windows(4).map(|w| (w[3] - 3.0 * w[2] + 3.0 * w[1] - w[0]).abs()).fold(0.0, f32::max) / peak(v) }

#[test]
fn it_holds() { holds::<Keys>(&[], &[("model", "Clav"), ("mute", "30"), ("tremolo", "60"), ("way", "Level"), ("cabinet", "On"), ("chorus", "40")]); }

#[test]
fn each_model_has_its_picture() {
    let seen = |model: &str| window::<Keys>(&[("model", model)], 2.0);
    let pictures = MODELS.map(|model| seen(model).0.pixmap.data().to_vec());
    assert!(pictures[0] != pictures[1] && pictures[1] != pictures[2]);
    // Before a key is struck it shows what one would give.
    let still = MODELS.map(|model| {
        let mut canvas = os_ui::Canvas::new(2 * SPEC.size.0, 2 * SPEC.size.1, 2.0).unwrap();
        let hits = aquila_synths::Window::<Keys>::default().render(&mut canvas, &Steps(&SPEC, steps::<Keys>(&[("model", model)])), &lemon_small_fx::view::ViewState::default(), "");
        assert!(hits.is_some_and(|hits| hits.len() > 20));
        canvas
    });
    assert!(still[0].pixmap.data() != &pictures[0][..]);
    if let Some(dir) = std::env::var_os("OS_SHOT_DIR") {
        seen("Reed").0.pixmap.save_png(std::path::Path::new(&dir).join("ML Keys 3.png")).unwrap();
        for (model, canvas) in MODELS.iter().zip(&still) { canvas.pixmap.save_png(std::path::Path::new(&dir).join(format!("ML Keys at rest, {model}.png"))).unwrap(); }
    }
}

#[test]
fn the_presets_are_the_ones_written_here() { presets::<Keys>(super::presets::PRESETS); }

#[test]
fn it_is_in_tune_at_every_rate() {
    for model in MODELS {
        let mut most = 0.0f64;
        for rate in [44_100.0, 96_000.0] {
            for key in [24, 33, 45, 57, 69, 81, 93, 105] {
                let mut bench = bare(rate, &[("model", model)]);
                bench.on(key, 0.6);
                bench.run(0.1);
                let off = 1200.0 * (pitch(&bench.run(if key < 48 { 1.4 } else { 0.5 }).0, hertz(key), rate) / hertz(key)).log2();
                assert!(off.abs() < 1.5, "{model} {key} at {rate}: {off:.2} cents");
                most = most.max(off.abs());
            }
        }
        // At the slowest and the fastest rate as well.
        for rate in [8000.0, 192_000.0] {
            let mut bench = bare(rate, &[("model", model)]);
            bench.on(57, 0.6);
            bench.run(0.1);
            let off = 1200.0 * (pitch(&bench.run(0.5).0, 220.0, rate) / 220.0).log2();
            assert!(off.abs() < 1.5, "{model} at {rate}: {off:.2} cents");
        }
        println!("{model}: at most {most:.2} cents off");
    }
}

#[test]
fn it_sounds_the_same_at_every_rate() {
    for model in MODELS {
        let heard = |rate: f32| {
            let mut bench = bare(rate, &[("model", model), ("noise", "0")]);
            bench.on(52, 0.7);
            bench.run(0.1);
            let v = bench.run(0.3).0;
            [1.0, 2.0, 3.0, 5.0, 8.0].map(|n| db(level(&v, n * hertz(52), rate)))
        };
        let usual = heard(48_000.0);
        for rate in [44_100.0, 96_000.0, 192_000.0] {
            let other = heard(rate);
            assert!(usual.iter().zip(&other).all(|(a, b)| (a - b).abs() < 1.0), "{model} at {rate}: {other:.1?} for {usual:.1?}");
        }
    }
}

#[test]
fn it_stands_anything() {
    // Any settings, any keys, bent and pressed, one after the other; the same ones each time.
    let mut seed = 7u32;
    let mut next = |most: i32| { seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); (seed >> 8) as i32 % (most + 1) };
    for rate in [8000.0, 44_100.0, 192_000.0] {
        for turn in 0..60 {
            let mut bench = Bench::<Keys>::new(rate, &[]);
            for (k, setting) in SPEC.settings.iter().enumerate() {
                // As often at an end as between them.
                bench.steps[k] = match next(3) { 0 => 0, 1 => setting.range.1, _ => next(setting.range.1) };
            }
            (bench.steps[0], bench.steps[25]) = (turn % 3, SPEC.settings[25].start);
            bench.run(0.01);
            let mut heard = Vec::new();
            for _ in 0..6 {
                let key = next(127) as u8;
                bench.on(key, next(100) as f32 / 100.0);
                bench.event(NoteEvent::MidiPitchBend { timing: 0, channel: 0, value: next(100) as f32 / 100.0 });
                bench.event(NoteEvent::MidiChannelPressure { timing: 0, channel: 0, pressure: next(100) as f32 / 100.0 });
                bench.event(NoteEvent::MidiCC { timing: 0, channel: 0, cc: 74, value: next(100) as f32 / 100.0 });
                heard.extend(bench.run(0.04).0);
                if next(1) == 0 { bench.off(key); }
            }
            assert!(heard.iter().all(|v| v.is_finite() && v.abs() < 4.0), "{turn} at {rate}: {} with {:?}", peak(&heard), bench.steps);
        }
    }
}

#[test]
fn it_can_be_stretched() {
    for (key, cents) in [(24, -18.0), (60, 0.0), (96, 18.0)] {
        for model in MODELS {
            let mut bench = bare(RATE, &[("model", model), ("stretch", "100")]);
            bench.on(key, 0.6);
            bench.run(0.1);
            let off = 1200.0 * (pitch(&bench.run(if key < 48 { 1.4 } else { 0.5 }).0, hertz(key), RATE) / hertz(key)).log2();
            assert!((off - cents).abs() < 1.5, "{model} {key}: {off:.2} cents");
        }
    }
}

#[test]
fn high_keys_do_not_fold_back() {
    for model in MODELS {
        for key in [84, 96, 103] {
            let mut bench = bare(RATE, &[("model", model), ("distance", "20"), ("decay", "300")]);
            bench.on(key, 1.0);
            bench.run(0.15);
            let rest = foreign(&bench.run(0.7).0, hertz(key), RATE);
            println!("{model} {key}: {rest:.1} dB");
            assert!(rest < -75.0, "{model} {key}: {rest:.1} dB");
        }
    }
}

#[test]
fn keys_last_as_long_as_the_knob_says() {
    // Struck softly, where the pickup is nearly straight; seconds at 100 %.
    let metal = |long: f64, half: f64, key: u8| long / (1.0 + (hertz(key) / half).powf(1.15));
    let (tine, reed) = (|key| ("Tine", key, metal(13.4, 400.0, key)), |key| ("Reed", key, metal(8.4, 300.0, key)));
    for (model, key, seconds) in [tine(36), tine(60), tine(96), reed(36), reed(60), reed(96), ("Clav", 36, 9.07), ("Clav", 60, 4.23), ("Clav", 84, 1.98)] {
        for (knob, times) in [("50", 0.5), ("100", 1.0), ("200", 2.0)] {
            let mut bench = bare(RATE, &[("model", model), ("decay", knob)]);
            bench.on(key, 0.1);
            let wanted = seconds * times;
            let heard = falls(&mut bench, hertz(key), 0.4 * wanted as f32, 0.12 * wanted as f32);
            println!("{model} {key} at {knob} %: {heard:.2} s for {wanted:.2} s");
            assert!((heard / wanted - 1.0).abs() < 0.06, "{model} {key} at {knob} %: {heard:.2} s for {wanted:.2} s");
        }
    }
}

#[test]
fn the_felt_takes_the_time_of_its_knob() {
    for model in MODELS {
        for (knob, seconds) in [("200 ms", 0.2), ("1 s", 1.0)] {
            let mut bench = bare(RATE, &[("model", model), ("release", knob)]);
            bench.on(60, 0.4);
            bench.run(0.5);
            bench.off(60);
            let heard = falls(&mut bench, hertz(60), 0.25 * seconds, 0.3 * seconds);
            // The rod, the reed and the string fall by themselves as well.
            let own = [8.28, 4.52, 4.23][MODELS.iter().position(|m| *m == model).unwrap()];
            let wanted = 1.0 / (1.0 / f64::from(seconds) + 1.0 / own);
            println!("{model}, {knob}: {heard:.3} s for {wanted:.3} s");
            assert!((heard / wanted - 1.0).abs() < 0.12, "{model}, {knob}: {heard:.3} s for {wanted:.3} s");
        }
    }
}

#[test]
fn a_harder_stroke_is_brighter_and_louder() {
    for model in MODELS {
        for key in [40, 60, 76] {
            let heard: Vec<(f64, f64)> = [0.2, 0.45, 0.7, 1.0].map(|v| { let v = Bench::<Keys>::new(RATE, &[("model", model), ("wear", "0")]).note(key, v, 0.4, 0.0).0; (rms(&v), centre(&v)) }).into();
            assert!(heard.windows(2).all(|w| w[1].0 > 1.15 * w[0].0 && w[1].1 > w[0].1), "{model} {key}: {heard:?}");
            // From a whisper to a bark.
            assert!(db(heard[3].0 / heard[0].0) > if model == "Clav" { 9.0 } else { 12.0 }, "{model} {key}: {heard:?}");
        }
    }
}

#[test]
fn the_bell_rings_over_the_attack_and_is_gone() {
    // Beside the rod's own harmonics, 6.9 times its pitch.
    let ring = |bell: &str, after: f32| {
        let mut bench = bare(RATE, &[("bell", bell)]);
        bench.on(60, 0.5);
        bench.run(after);
        let v = bench.run(0.06).0;
        db(level(&v, 6.9 * hertz(60), RATE) / level(&v, hertz(60), RATE))
    };
    let (now, later, none) = (ring("100", 0.0), ring("100", 0.4), ring("0", 0.0));
    println!("bell {now:.1} dB, after 0.4 s {later:.1} dB, without {none:.1} dB");
    assert!((-26.0..-8.0).contains(&now) && later < now - 25.0 && none < now - 20.0, "{now:.1} {later:.1} {none:.1}");
    // A wide swing spreads it over many tones, so all that it adds is what counts: more of it, the harder the stroke.
    let adds = |velocity: f32| {
        let [with, without] = ["100", "0"].map(|bell| { let mut bench = bare(RATE, &[("bell", bell)]); bench.on(60, velocity); bench.run(0.08).0 });
        let same = with.iter().zip(&without).map(|(a, b)| f64::from(a * b)).sum::<f64>() / without.iter().map(|v| f64::from(v * v)).sum::<f64>();
        let bell: Vec<f32> = with.iter().zip(&without).map(|(a, b)| a - same as f32 * b).collect();
        db(rms(&bell) / rms(&with))
    };
    let all = [0.2, 0.5, 0.8, 1.0].map(adds);
    println!("the bell's share of the attack, from soft to hard: {all:.1?} dB");
    assert!(all.windows(2).all(|w| w[1] > w[0]), "{all:.1?}");
}

#[test]
fn a_pickup_on_the_axis_hears_the_octave() {
    for model in ["Tine", "Reed"] {
        let octave = |place: &str| {
            let v = bare(RATE, &[("model", model), ("place", place)]).note(60, 0.6, 0.5, 0.0).0;
            db(level(&v, 2.0 * hertz(60), RATE) / level(&v, hertz(60), RATE))
        };
        let (on, usual, off) = (octave("0"), octave("35"), octave("100"));
        println!("{model}: the octave is at {on:.1}, {usual:.1} and {off:.1} dB");
        assert!(on > 5.0 && (-16.0..0.0).contains(&usual) && off < usual - 3.0, "{model}: {on:.1} {usual:.1} {off:.1}");
    }
}

#[test]
fn the_strings_pickups_are_four_voices() {
    let heard = |pickups: &str| { let v = bare(RATE, &[("model", "Clav"), ("pickups", pickups)]).note(48, 0.8, 0.5, 0.0).0; [1.0, 2.0, 5.0, 9.0].map(|n| db(level(&v, n * hertz(48), RATE))) };
    let [neck, bridge, both, thin] = ["Neck", "Bridge", "Both", "Thin"].map(heard);
    // The one further from the bridge has a knot of the fifth harmonic over it.
    assert!(neck[2] - neck[0] < bridge[2] - bridge[0] - 15.0, "{neck:?} {bridge:?}");
    // Against each other they lose the lows.
    assert!(thin[3] - thin[0] > both[3] - both[0] + 8.0, "{both:?} {thin:?}");
}

#[test]
fn foam_makes_the_string_short() {
    let long = |mute: &str| { let mut bench = bare(RATE, &[("model", "Clav"), ("mute", mute)]); bench.on(48, 0.8); falls(&mut bench, hertz(48), 0.03, 0.1) };
    let (open, half, foam) = (long("0"), long("50"), long("100"));
    println!("open {open:.2} s, half {half:.2} s, foam {foam:.2} s");
    assert!(open > 4.0 && (0.4..2.0).contains(&half) && foam < 0.2, "{open:.2} {half:.2} {foam:.2}");
}

#[test]
fn one_key_and_eight_are_as_loud_as_they_should_be() {
    for model in MODELS {
        let one = db(f64::from(peak(&Bench::<Keys>::new(RATE, &[("model", model)]).note(60, 0.8, 0.5, 0.0).0)));
        let mut bench = Bench::<Keys>::new(RATE, &[("model", model)]);
        for key in [36, 43, 48, 52, 55, 60, 64, 67] { bench.on(key, 0.8); }
        let eight = db(f64::from(peak(&bench.run(1.0).0)));
        println!("{model}: one key {one:.1} dBFS, eight {eight:.1} dBFS");
        assert!((-14.5..-8.0).contains(&one) && eight < -0.3, "{model}: {one:.1} {eight:.1}");
    }
}

#[test]
fn every_preset_has_room_for_both_hands() {
    let mut over = Vec::new();
    for (name, set) in super::presets::PRESETS {
        let mut bench = Bench::<Keys>::new(RATE, set);
        let mut most = 0.0f32;
        // Two chords of eight keys, the second into the end of the first.
        for keys in [[36, 43, 48, 52, 55, 60, 64, 67], [33, 45, 52, 57, 60, 64, 67, 72]] {
            for key in keys { bench.on(key, 0.85); }
            let (l, r) = bench.run(0.6);
            most = most.max(peak(&l)).max(peak(&r));
            for key in keys { bench.off(key); }
        }
        println!("room {:.1} dB  {name}", -db(f64::from(most)));
        if most >= 0.98 { over.push((name, most)); }
    }
    assert!(over.is_empty(), "{over:?}");
}

#[test]
fn stolen_voices_do_not_click() {
    let mut bench = bare(RATE, &[("release", "3 s")]);
    let mut all = Vec::new();
    // Far more keys than voices, one after the other.
    for k in 0..90 {
        bench.on(40 + k % 40, 0.3);
        all.extend(bench.run(0.02).0);
        bench.off(40 + k % 40);
    }
    assert!(corner(&all) < 0.002, "{}", corner(&all));
}

#[test]
fn moved_knobs_do_not_click() {
    for model in MODELS {
        for param in PARAMS.iter().filter(|p| !["model", "beat", "bend"].contains(&p.id)) {
            let k = PARAMS.iter().position(|p| p.id == param.id).unwrap();
            let mut bench = bare(RATE, &[("model", model), ("tremolo", "30"), ("phaser", "30"), ("hardness", "0")]);
            bench.on(48, 0.2);
            bench.run(0.3);
            let calm = corner(&bench.run(0.2).0);
            let mut moved = Vec::new();
            for step in [SPEC.settings[k].range.1, 0, bench.steps[k]] {
                bench.steps[k] = step;
                moved.extend(bench.run(0.06).0);
            }
            let moved = corner(&moved);
            assert!(moved < calm.max(0.004) * 4.0, "{model} {}: {moved:.4} for {calm:.4}", param.id);
        }
    }
}

#[test]
fn the_tremolo_goes_as_fast_and_as_far_as_it_is_told() {
    for (way, sides) in [("Level", 1.0), ("Sides", -1.0)] {
        let mut bench = bare(RATE, &[("tremolo", "100"), ("way", way), ("rate", "5"), ("decay", "300")]);
        bench.on(60, 0.5);
        bench.run(0.5);
        let (l, r) = bench.run(2.0);
        let loud = |v: &[f32]| v.chunks(480).map(rms).collect::<Vec<_>>();
        let (l, r) = (loud(&l), loud(&r));
        let (top, foot) = (l.iter().fold(0.0f64, |m, v| m.max(*v)), l.iter().fold(1.0f64, |m, v| m.min(*v)));
        assert!(foot < 0.05 * top, "{way}: {foot} {top}");
        // How often it is at its lowest, while the key fades.
        let turns = l.windows(11).filter(|w| w.iter().all(|v| *v >= w[5]) && w[5] < 0.2 * w.iter().fold(0.0f64, |m, v| m.max(*v))).count();
        assert!((9..=11).contains(&turns), "{way}: {turns} in two seconds");
        // Both sides alike, or one against the other.
        let middle = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
        let (a, b) = (middle(&l), middle(&r));
        let with: f64 = l.iter().zip(&r).map(|(l, r)| (l - a) * (r - b)).sum();
        assert!(with * sides > 0.0, "{way}: {with}");
    }
    // The wheel brings it in as well.
    let mut bench = bare(RATE, &[("way", "Level")]);
    bench.on(60, 0.5);
    bench.event(NoteEvent::MidiCC { timing: 0, channel: 0, cc: 1, value: 1.0 });
    bench.run(0.5);
    let loud: Vec<f64> = bench.run(0.5).0.chunks(480).map(rms).collect();
    assert!(loud.iter().fold(1.0f64, |m, v| m.min(*v)) < 0.1 * loud.iter().fold(0.0f64, |m, v| m.max(*v)));
}

#[test]
fn the_tremolo_keeps_the_songs_time() {
    let mut bench = bare(RATE, &[("tremolo", "100"), ("way", "Level"), ("beat", "1/8"), ("decay", "300")]);
    bench.on(60, 0.5);
    // The song tells once in a block of a quarter of a second where it is: at 90 beats a minute, from the third beat on.
    let mut heard = Vec::new();
    for block in 0..16 {
        bench.synth.set(&bench.steps, &Song { tempo: 90.0, beats: Some(2.0 + 0.375 * f64::from(block)) });
        for _ in 0..12_000 / STRETCH + 1 {
            let (mut l, mut r) = ([0.0; STRETCH], [0.0; STRETCH]);
            let frames = (12_000 * (block as usize + 1) - heard.len()).min(STRETCH);
            if frames == 0 { break; }
            bench.synth.render(&mut l[..frames], &mut r[..frames], None);
            heard.extend_from_slice(&l[..frames]);
        }
    }
    // An eighth lasts a third of a second; it is quiet three quarters into each.
    let at = |seconds: f32| rms(&heard[(seconds * RATE) as usize..][..480]);
    for eighth in 2..11 {
        let from = eighth as f32 / 3.0;
        assert!(at(from + 0.245) < 0.08 * at(from + 0.078), "{eighth}: {} {}", at(from + 0.245), at(from + 0.078));
    }
}

#[test]
fn a_voice_forgets_what_it_played() {
    // A soft string after a storm of rods sounds as it does alone, and ends.
    let string = |storm: bool| {
        let mut bench = Bench::<Keys>::new(RATE, &[("release", "50 ms"), ("chorus", "0"), ("noise", "60")]);
        if storm {
            for k in 0..60 { bench.on(30 + k, 1.0); bench.run(0.002); }
            bench.event(NoteEvent::MidiCC { timing: 0, channel: 0, cc: 120, value: 0.0 });
            bench.run(0.1);
        }
        bench.change(&[("model", "Clav"), ("noise", "0")]);
        let out = bench.note(60, 0.4, 0.3, 2.0).0;
        assert!(!bench.synth.player().0.playing(), "it never ends");
        out
    };
    let (alone, after) = (string(false), string(true));
    // Each stroke differs a little from the last one.
    assert!((db(rms(&alone) / rms(&after))).abs() < 0.6, "{} {}", rms(&alone), rms(&after));
}

/// How much of a tone comes through `run`, in dB.
fn through(hz: f64, mut run: impl FnMut(&mut [f32], &mut [f32])) -> f64 {
    let tone: Vec<f32> = (0..48_000).map(|k| 0.1 * (std::f64::consts::TAU * hz * f64::from(k) / f64::from(RATE)).sin() as f32).collect();
    let (mut l, mut r) = (tone.clone(), tone.clone());
    run(&mut l, &mut r);
    db(level(&l[24_000..], hz, RATE) / level(&tone[24_000..], hz, RATE))
}

#[test]
fn the_phaser_cuts_two_notches() {
    // Standing still its corner is at 747 Hz; four stages turn a tone over at 0.414 and 2.414 times that.
    let at = |hz: f64| { let mut phaser = Phaser::new(RATE); through(hz, |l, r| phaser.run(1.0, 0.0, l, r)) };
    let [first, middle, second] = [309.4, 747.0, 1803.0].map(at);
    assert!(first < -20.0 && second < -20.0 && middle > -3.0, "{first:.1} {middle:.1} {second:.1}");
}

#[test]
fn the_cabinet_is_a_small_one() {
    let at = |hz: f64| { let mut cabinet = Cabinet::new(RATE); through(hz, |l, r| cabinet.run(true, l, r)) };
    let [low, warm, voice, high] = [35.0, 130.0, 2500.0, 11_000.0].map(at);
    println!("35 Hz {low:.1} dB, 130 Hz {warm:.1} dB, 2.5 kHz {voice:.1} dB, 11 kHz {high:.1} dB");
    assert!(low < -10.0 && warm > 0.0 && voice > 2.0 && high < -20.0, "{low:.1} {warm:.1} {voice:.1} {high:.1}");
}

#[test]
fn the_amplifier_bends_one_side_first() {
    let mut amp = Amp::new(96_000.0);
    amp.set(0.0, 0.0, 0.3);
    amp.reset();
    let tone: Vec<f32> = (0..96_000).map(|k| 0.25 * (std::f64::consts::TAU * 220.0 * f64::from(k) / 96_000.0).sin() as f32).collect();
    let (mut l, mut r) = (tone.clone(), tone);
    amp.run(&mut l, &mut r);
    let [one, two, three] = [220.0, 440.0, 660.0].map(|hz| db(level(&l[48_000..], hz, 96_000.0)));
    assert!((-40.0..-18.0).contains(&(two - one)) && two > three, "{one:.1} {two:.1} {three:.1}");
}

/// Every knob is heard at both halves of its way, in each of the models it belongs to.
#[test]
fn every_knob_is_heard() {
    let play = |model: &str, k: usize, step: i32| {
        let mut bench = Bench::<Keys>::new(RATE, &[("model", model), ("tremolo", "50"), ("phaser", "40")]);
        bench.steps[k] = step;
        bench.run(0.05);
        bench.event(NoteEvent::MidiPitchBend { timing: 0, channel: 0, value: 0.7 });
        for (key, velocity) in [(41, 0.7), (60, 0.5), (76, 0.8)] { bench.on(key, velocity); }
        let mut out = bench.run(0.5);
        for key in [41, 60, 76] { bench.off(key); }
        let rest = bench.run(0.4);
        out.0.extend(rest.0);
        out.1.extend(rest.1);
        [out.0, out.1].concat()
    };
    for model in MODELS {
        for (k, param) in PARAMS.iter().enumerate().skip(1) {
            if (["place", "distance"].contains(&param.id) && model == "Clav") || (["pickups", "mute"].contains(&param.id) && model != "Clav") { continue; }
            let last = SPEC.settings[k].range.1;
            let heard: Vec<Vec<f32>> = [0, last / 2, last].map(|step| play(model, k, step)).into();
            for (a, b) in [(0, 1), (1, 2)] {
                if heard[a] == heard[b] && last == 1 { continue; }
                let apart: Vec<f32> = heard[a].iter().zip(&heard[b]).map(|(a, b)| a - b).collect();
                let far = db(rms(&apart) / rms(&heard[a]).max(rms(&heard[b])));
                assert!(far > -34.0, "{model} {} from {a} to {b}: {far:.1} dB", param.id);
            }
        }
    }
}

// ---- To listen to, and to measure -----------------------------------------------------------------------------------

/// Chords and lines as a player would: a chord's keys come a little after each other, the lowest first.
fn chord(piece: &mut Vec<Key>, at: f32, long: f32, keys: &[u8], hard: f32) {
    for (k, key) in keys.iter().enumerate() { piece.push((at + 0.02 * k as f32, long, *key, hard - 0.03 * (k % 2) as f32)); }
}

fn preset(name: &str) -> &'static [(&'static str, &'static str)] { super::presets::PRESETS.iter().find(|p| p.0 == name).expect("a preset").1 }

#[test]
fn demo() {
    // A slow song in the middle of the night.
    let mut piece = Vec::new();
    for (bar, low, high) in [(0.0, [38u8, 45], [53u8, 60, 64, 69]), (4.0, [31, 43], [53, 59, 64, 69]), (8.0, [36, 43], [52, 59, 62, 67]), (12.0, [33, 45], [55, 61, 65, 72])] {
        chord(&mut piece, bar, 3.6, &low, 0.62);
        chord(&mut piece, bar + 0.05, 1.7, &high, 0.5);
        chord(&mut piece, bar + 2.5, 1.2, &high[..3], 0.42);
        piece.push((bar + 2.0, 0.4, low[1], 0.45));
    }
    for (at, long, key, hard) in [(1.0, 0.45, 72, 0.55), (1.5, 0.45, 74, 0.62), (2.0, 0.9, 76, 0.74), (3.0, 0.45, 72, 0.5), (3.5, 0.4, 69, 0.45), (5.0, 0.22, 71, 0.5), (5.25, 0.22, 74, 0.58), (5.5, 1.2, 77, 0.8), (7.0, 0.45, 76, 0.55), (7.5, 0.4, 74, 0.5), (9.0, 0.45, 71, 0.5), (9.5, 0.45, 74, 0.6), (10.0, 1.6, 79, 0.86), (12.5, 0.22, 77, 0.6), (12.75, 0.22, 76, 0.55), (13.0, 0.9, 73, 0.7), (14.5, 1.4, 81, 0.92)] {
        piece.push((at, long, key, hard));
    }
    aquila_synths::proof::demo::<Keys>("keys-tine", preset("Tine/Late set"), 72.0, &piece, 2.5);
    // Eighths, as a singer would stand them.
    let mut piece = Vec::new();
    for (bar, low, high) in [(0.0, 45u8, [57u8, 60, 64, 67]), (4.0, 38, [54, 60, 64, 69]), (8.0, 41, [57, 60, 64, 65]), (12.0, 40, [56, 59, 62, 68])] {
        for k in 0..8 {
            let hard = [0.82, 0.48, 0.66, 0.5, 0.78, 0.46, 0.7, 0.6][k];
            chord(&mut piece, bar + 0.5 * k as f32, if k % 2 == 0 { 0.4 } else { 0.24 }, &high, hard);
        }
        for (at, long, up) in [(0.0, 1.3, 0), (1.5, 0.4, 0), (2.0, 0.9, 7), (3.5, 0.4, 5)] { piece.push((bar + at, long, low + up, 0.75)); }
    }
    aquila_synths::proof::demo::<Keys>("keys-reed", preset("Reed/Soul tremolo"), 108.0, &piece, 1.5);
    // Sixteenths between two hands.
    let mut piece = Vec::new();
    for bar in 0..4 {
        let from = 4.0 * bar as f32;
        for (at, long, key, hard) in [
            (0.0, 0.4, 40u8, 0.9), (0.5, 0.1, 52, 0.4), (0.75, 0.2, 55, 0.7), (1.0, 0.1, 50, 0.35), (1.25, 0.2, 52, 0.85), (1.75, 0.1, 57, 0.5), (2.0, 0.3, 58, 0.9), (2.25, 0.2, 59, 0.75),
            (2.5, 0.1, 52, 0.3), (2.75, 0.35, 62, 0.95), (3.25, 0.1, 59, 0.45), (3.5, 0.2, 57, 0.8), (3.75, 0.2, 55, 0.65),
        ] { piece.push((from + at, long, key, hard)); }
        if bar % 2 == 1 { chord(&mut piece, from + 3.0, 0.2, &[64, 67, 71], 0.85); } else { chord(&mut piece, from + 1.5, 0.14, &[62, 67], 0.7); }
    }
    chord(&mut piece, 16.0, 1.6, &[40, 52, 59, 62, 67], 0.95);
    aquila_synths::proof::demo::<Keys>("keys-clav", preset("Clav/Sixteenths"), 102.0, &piece, 1.5);
}

#[test]
#[ignore = "measures"]
fn load() {
    for model in MODELS {
        println!("ML Keys, eight keys, {model}: {:.1} %", aquila_synths::proof::load::<Keys>(&[("model", model)]));
    }
    println!("ML Keys, eight keys, every effect: {:.1} %", aquila_synths::proof::load::<Keys>(&[("tremolo", "50"), ("phaser", "50"), ("chorus", "50"), ("cabinet", "On")]));
}
