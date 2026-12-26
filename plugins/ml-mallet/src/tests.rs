// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::f64::consts::TAU;

use aquila_synths::proof::*;

use super::*;

/// Nothing but the bar: no knock, no beats, no room, and every stroke alike.
const BARE: &[(&str, &str)] = &[("knock", "0"), ("vary", "0"), ("beating", "0"), ("room", "0"), ("width", "0"), ("tubes", "0"), ("fall", "0")];

fn bare(rate: f32, and: &[(&str, &str)]) -> Bench<Mallet> { Bench::new(rate, &[BARE, and].concat()) }

fn note(key: u8) -> f64 { 440.0 * 2f64.powf((f64::from(key) - 69.0) / 12.0) }

/// How far apart two pitches are.
fn cents(a: f64, b: f64) -> f64 { 1200.0 * (a / b).log2() }

/// The seconds in which `hz` falls by 60 dB, from how loud it is in two places.
fn falls(v: &[f32], hz: f64, rate: f32, from: f64, to: f64) -> f64 {
    let window = (0.25 * (to - from)).max(12.0 / hz);
    let at = |t: f64| { let k = (t * f64::from(rate)) as usize; db(level(&v[k..k + (window * f64::from(rate)) as usize], hz, rate)) };
    60.0 * (to - from) / (at(from) - at(to))
}

/// Where the middle of its spectrum lies.
fn brightness(v: &[f32]) -> f64 {
    let bins = spectrum(v);
    let each = f64::from(RATE) / (2.0 * bins.len() as f64);
    let (sum, all) = bins.iter().enumerate().fold((0.0, 0.0), |(s, a), (k, b)| (s + k as f64 * each * b, a + b));
    sum / all
}

#[test]
fn it_holds() {
    holds::<Mallet>(&[], &[("bars", "Church bell"), ("hardness", "-70"), ("place", "80"), ("tubes", "85"), ("depth", "80"), ("stiffness", "40"), ("release", "400 ms"), ("song", "1/8 triplet"), ("roll", "12")]);
}

#[test]
fn the_tables_are_in_order() {
    assert_eq!(ALL.len(), 14);
    for bars in &ALL {
        assert!((5..=MODES).contains(&bars.modes.len()) && bars.odd < bars.modes.len(), "{}", bars.name);
        assert!(bars.modes.iter().any(|m| (m.at[0] - bars.home).abs() < 0.01), "{} has no mode at its note", bars.name);
        for pitch in [20.0, 60.0, 100.0] {
            for stiff in [-1.0, -0.5, 0.0, 0.5, 1.0] {
                for k in 0..bars.modes.len() {
                    let at = bars.at(k, pitch, stiff);
                    assert!(at.is_finite() && (0.2..250.0).contains(&at), "{} {k} at {stiff}: {at}", bars.name);
                    if (bars.modes[k].at[0] - bars.home).abs() < 0.01 { assert!((at / bars.home - 1.0).abs() < 1e-3, "{}: the note itself moves", bars.name); }
                }
            }
        }
        for place in 0..=20 { for k in 0..bars.modes.len() { assert!(bars.takes(k, place as f32 / 20.0).abs() < 4.0); } }
    }
}

#[test]
fn every_instrument_is_in_tune_over_the_keys() {
    let mut worst = [0.0f64; 2];
    for rate in [44_100.0, 96_000.0] {
        for bars in &ALL {
            // What falls in pitch after the blow has to come to rest first.
            let wait = 0.02 + 7.0 * if bars.fall[0] > 0.0 { bars.fall[1] } else { 0.0 };
            for key in [36, 60, 84] {
                let mut bench = bare(rate, &[("bars", bars.name), ("decay", "200")]);
                bench.on(key, 0.8);
                bench.run(wait);
                let hz = note(key) * f64::from(bars.home);
                let heard = pitch(&bench.run(0.5).0, hz, rate);
                worst[0] = worst[0].max(cents(heard, hz).abs());
                assert!(cents(heard, hz).abs() < 1.5, "{} {key} at {rate}: {:.2} cents", bars.name, cents(heard, hz));
            }
        }
        // As it opens, with its pairs, tubes and room, over the whole keyboard.
        for key in (36..=96).step_by(5) {
            let mut bench = Bench::<Mallet>::new(rate, &[]);
            bench.on(key, 0.8);
            bench.run(0.03);
            let heard = pitch(&bench.run(0.4).0, note(key), rate);
            worst[1] = worst[1].max(cents(heard, note(key)).abs());
            assert!(cents(heard, note(key)).abs() < 1.5, "{key} at {rate}: {:.2} cents", cents(heard, note(key)));
        }
    }
    println!("out of tune: every instrument bare {:.2} cents at most, as it opens {:.2}", worst[0], worst[1]);
}

#[test]
fn it_sounds_the_same_at_every_rate() {
    let heard = |rate: f32| {
        let mut bench = bare(rate, &[("hardness", "60"), ("knock", "40"), ("tubes", "50")]);
        bench.on(60, 0.8);
        let v = bench.run(0.12).0;
        [1.0, 3.98, 9.22].map(|at| db(level(&v, at * note(60), rate)))
    };
    let usual = heard(RATE);
    for rate in [16_000.0, 32_000.0, 44_100.0, 96_000.0, 192_000.0] {
        for (a, b) in heard(rate).into_iter().zip(usual) { assert!((a - b).abs() < 0.8, "at {rate}: {a:.1} dB, not {b:.1}"); }
    }
}

#[test]
fn nothing_sounds_that_is_no_mode_of_the_bar() {
    let mut worst: (f64, String) = (-200.0, String::new());
    for bars in &ALL {
        for key in [72, 84, 96] {
            let mut bench = bare(RATE, &[("bars", bars.name), ("hardness", "100"), ("decay", "400"), ("overtones", "50")]);
            bench.on(key, 1.0);
            // A rattle is heard only while the bar swings far enough.
            bench.run(if bars.buzz > 0.0 { 5.0 } else { 0.4 + 6.0 * bars.fall[1] });
            let v = bench.run(0.7).0;
            let bins = spectrum(&v);
            let each = f64::from(RATE) / (2.0 * bins.len() as f64);
            let own: Vec<f64> = (0..bars.modes.len()).map(|k| note(key) * f64::from(bars.at(k, f32::from(key), 0.0))).collect();
            let (mut loud, mut other) = (1e-12f64, 1e-12f64);
            for (k, a) in bins.iter().enumerate().skip(8) {
                let hz = k as f64 * each;
                if own.iter().any(|f| (f - hz).abs() < 60.0) { loud = loud.max(*a); } else { other = other.max(*a); }
            }
            let rest = db(other / loud);
            if rest > worst.0 { worst = (rest, format!("{} {key}", bars.name)); }
            assert!(rest < -80.0, "{} {key}: {rest:.1} dB", bars.name);
        }
    }
    println!("foreign parts: {:.1} dB at most ({})", worst.0, worst.1);
}

#[test]
fn it_rings_as_long_as_it_should() {
    for (name, key) in [("Marimba", 48), ("Marimba", 72), ("Vibraphone", 60), ("Glockenspiel", 84), ("Church bell", 60), ("Thumb piano", 67)] {
        let bars = ALL.iter().find(|b| b.name == name).unwrap();
        let mode = bars.modes.iter().find(|m| (m.at[0] - bars.home).abs() < 0.01).unwrap();
        let own = f64::from(mode.ring * (-bars.fade * (f32::from(key) - 60.0) / 12.0).exp2());
        for decay in [50.0, 100.0, 200.0] {
            let mut bench = bare(RATE, &[("bars", name), ("decay", &decay.to_string())]);
            let wanted = own * decay / 100.0;
            bench.on(key, 0.8);
            let long = (0.7 * wanted).clamp(0.3, 4.0);
            let v = bench.run(long as f32).0;
            let heard = falls(&v, note(key) * f64::from(bars.home), RATE, 0.1 * long, 0.6 * long);
            println!("{name} {key} at {decay} %: {heard:.2} s, the table says {wanted:.2}");
            assert!((heard / wanted - 1.0).abs() < 0.03, "{name} {key} at {decay} %: {heard:.2} s, not {wanted:.2}");
        }
    }
    // Tubes take the note's strength out of the bar.
    let ring = |tubes: &str| { let mut bench = bare(RATE, &[("bars", "Vibraphone"), ("tubes", tubes)]); bench.on(60, 0.8); falls(&bench.run(3.0).0, note(60), RATE, 0.5, 2.0) };
    let (without, with) = (ring("0"), ring("50"));
    assert!((without / with - 2.1).abs() < 0.15, "{without:.1} s and {with:.1} s");
}

#[test]
fn a_hand_stops_it_when_the_key_comes_up() {
    for (text, seconds) in [("100 ms", 0.1), ("600 ms", 0.6)] {
        let mut bench = bare(RATE, &[("bars", "Vibraphone"), ("release", text)]);
        let v = bench.note(60, 0.8, 0.5, 1.5).0;
        let heard = falls(&v[24_000..], note(60), RATE, 0.02, 0.02 + 0.5 * seconds);
        assert!((heard / seconds - 1.0).abs() < 0.06, "{text}: {heard:.3} s");
    }
    // Left to ring, it does not mind.
    let mut bench = bare(RATE, &[("bars", "Vibraphone")]);
    let v = bench.note(60, 0.8, 0.5, 1.5).0;
    assert!(db(rms(&v[72_000..]) / rms(&v[12_000..24_000])) > -10.0);
}

#[test]
fn a_bar_struck_again_does_not_grow_loud() {
    for name in ["Marimba", "Vibraphone", "Church bell", "Singing bowl"] {
        let mut bench = Bench::<Mallet>::new(RATE, &[("bars", name), ("vary", "0"), ("room", "0")]);
        let mut peaks = Vec::new();
        for _ in 0..24 {
            bench.on(60, 0.8);
            let mut v = bench.run(0.06).0;
            bench.off(60);
            v.extend(bench.run(0.065).0);
            peaks.push(peak(&v));
        }
        let most = peaks[1..].iter().fold(0.0f32, |m, v| m.max(*v));
        assert!(most < 1.5 * peaks[0], "{name}: from {} to {most}", peaks[0]);
        assert!(bench.synth.player().0.playing());
    }
    // A roll neither, and it strikes as often as its knob says.
    let mut bench = Bench::<Mallet>::new(RATE, &[("bars", "Xylophone"), ("roll", "10"), ("vary", "0"), ("room", "0"), ("decay", "20")]);
    bench.on(72, 0.8);
    let v = bench.run(3.0).0;
    let loud: Vec<f64> = v.chunks(480).map(rms).collect();
    let mut strokes = vec![0];
    for k in 2..loud.len() { if loud[k] > 1.6 * loud[k - 2] && k > strokes[strokes.len() - 1] + 5 { strokes.push(k); } }
    assert!((29..=31).contains(&strokes.len()), "{} strokes", strokes.len());
    assert!(peak(&v[72_000..]) < 1.5 * peak(&v[..4800]));
    bench.off(72);
    bench.run(2.0);
    assert!(!bench.synth.player().0.playing(), "a roll ends with its key");
}

#[test]
fn harder_is_brighter() {
    let heard = |set: &[(&str, &str)], velocity: f32| {
        let mut bench = bare(RATE, set);
        bench.on(60, velocity);
        brightness(&bench.run(0.1).0)
    };
    for name in ["Marimba", "Vibraphone", "Tubular bells", "Steel pan"] {
        let hard: Vec<f64> = ["-100", "-50", "0", "50", "100"].map(|h| heard(&[("bars", name), ("hardness", h)], 0.8)).to_vec();
        assert!(hard.windows(2).all(|w| w[1] > 1.02 * w[0]), "{name}: {hard:.0?}");
        let touch: Vec<f64> = [0.2, 0.5, 0.8, 1.0].map(|v| heard(&[("bars", name), ("touch", "100")], v)).to_vec();
        assert!(touch.windows(2).all(|w| w[1] > 1.02 * w[0]), "{name} by velocity: {touch:.0?}");
    }
}

#[test]
fn the_middle_of_a_bar_keeps_its_second_mode_still() {
    let second = |place: &str| { let mut bench = bare(RATE, &[("place", place)]); bench.on(60, 0.8); let v = bench.run(0.2).0; db(level(&v, 4.0 * note(60) * 0.995, RATE) / level(&v, note(60), RATE)) };
    let (middle, side) = (second("0"), second("30"));
    assert!(middle < side - 25.0, "{middle:.1} and {side:.1} dB");
}

#[test]
fn the_octave_of_a_pan_comes_after_the_blow() {
    let mut bench = bare(RATE, &[("bars", "Steel pan")]);
    bench.on(60, 0.8);
    let v = bench.run(0.5).0;
    let octave = |from: usize| level(&v[from..from + 1440], 2.004 * note(60), RATE) / level(&v[from..from + 1440], note(60), RATE);
    assert!(octave(4800) > 1.8 * octave(0), "{:.2} and {:.2}", octave(0), octave(4800));
}

#[test]
fn pairs_beat_as_often_as_they_should() {
    for (name, hz) in [("Metallophone", 6.0), ("Singing bowl", 3.0)] {
        let mut bench = bare(RATE, &[("bars", name), ("beating", "100"), ("beat", &hz.to_string()), ("hardness", "-100"), ("decay", "400")]);
        bench.on(72, 0.8);
        bench.run(0.1);
        let v = bench.run(3.0).0;
        let loud: Vec<f64> = v.chunks(480).map(rms).collect();
        let dips = (2..loud.len() - 2).filter(|k| loud[*k] < loud[k - 1] && loud[*k] <= loud[k + 1] && loud[*k] < 0.5 * loud[k.saturating_sub(12)..(k + 12).min(loud.len())].iter().fold(0.0, |m: f64, v| m.max(*v))).count();
        assert!((dips as f64 / 3.0 / hz - 1.0).abs() < 0.12, "{name}: {dips} in three seconds at {hz}");
    }
}

#[test]
fn the_discs_turn_as_fast_as_they_should() {
    let run = |sides: &str| {
        let mut bench = bare(RATE, &[("bars", "Vibraphone"), ("tubes", "50"), ("depth", "100"), ("rate", "5"), ("sides", sides)]);
        bench.on(60, 0.8);
        bench.run(0.2);
        let (l, r) = bench.run(2.0);
        [l, r].map(|v| v.chunks(480).map(rms).collect::<Vec<f64>>())
    };
    let [l, r] = run("0");
    let tops = (3..l.len() - 3).filter(|k| l[*k] > l[k - 1] && l[*k] >= l[k + 1] && l[*k] > l[k - 3] && l[*k] > l[k + 3]).count();
    assert!((9..=11).contains(&tops), "{tops} in two seconds");
    let deep = l.iter().fold(0.0f64, |m, v| m.max(*v)) / l.iter().fold(9.0f64, |m, v| m.min(*v));
    assert!(deep > 2.5, "{deep:.2}");
    assert!(l.iter().zip(&r).all(|(a, b)| (a - b).abs() < 1e-6));
    // From side to side the one is loud while the other is not.
    let [l, r] = run("100");
    let apart = l.iter().zip(&r).map(|(a, b)| (a / b).max(b / a)).fold(0.0, f64::max);
    assert!(apart > 2.2, "{apart:.2}");
}

#[test]
fn knobs_that_jump_do_not_click() {
    // A deep bowl under a soft mallet has nothing up there.
    let highs = |v: &[f32]| { let bins = spectrum(v); let each = f64::from(RATE) / (2.0 * bins.len() as f64); bins.iter().skip((7000.0 / each) as usize).fold(0.0f64, |m, a| m.max(*a)) };
    for id in ["overtones", "shine", "stiffness", "decay", "tubes", "width", "tone", "room", "output", "beating", "beat", "depth", "sides", "tune", "release"] {
        let k = PARAMS.iter().position(|p| p.id == id).unwrap();
        for step in [0, SPEC.settings[k].range.1] {
            let mut bench = Bench::<Mallet>::new(RATE, &[("bars", "Singing bowl"), ("hardness", "-100"), ("knock", "0"), ("vary", "0")]);
            bench.on(48, 0.8);
            bench.run(1.0);
            let mut v = bench.run(0.02).0;
            bench.steps[k] = step;
            v.extend(bench.run(0.03).0);
            let click = db(highs(&v[..2048]) / f64::from(peak(&v)));
            assert!(click < -72.0, "{id} to {}: {click:.1} dB", (SPEC.text)(k, step));
        }
    }
}

/// How loud it is in both ears, in thirds of octaves at three moments and all along, in dB.
fn portrait(set: &[(&str, &str)], key: u8, velocity: f32, bend: bool) -> Vec<f64> {
    let mut bench = Bench::<Mallet>::new(RATE, set);
    if bend { bench.event(NoteEvent::MidiPitchBend { timing: 0, channel: 0, value: 1.0 }); }
    let mut all = (Vec::new(), Vec::new());
    for (velocity, held, more) in [(velocity, 0.45, 0.25), (velocity, 0.3, 1.0)] {
        let (l, r) = bench.note(key, velocity, held, more);
        all.0.extend(l);
        all.1.extend(r);
    }
    let floor = |v: f64| db(v).max(-78.0);
    let mut out = Vec::new();
    for v in [&all.0, &all.1] {
        out.extend(v.chunks(2400).map(|v| floor(rms(v))));
        for (from, long) in [(0, 4096), (2400, 8192), (19_200, 8192)] {
            let bins = spectrum(&v[from..from + long]);
            for third in 0..24 {
                let at = |k: i32| (60.0 * (f64::from(k) / 3.0).exp2() * 2.0 * bins.len() as f64 / f64::from(RATE)) as usize;
                out.push(floor(bins[at(third)..at(third + 1).max(at(third) + 1)].iter().map(|a| a * a).sum::<f64>().sqrt()));
            }
        }
    }
    out
}

#[test]
fn every_knob_is_heard_over_its_whole_range() {
    let mut weakest = (f64::MAX, String::new());
    for param in PARAMS.iter().filter(|p| !["bars", "song"].contains(&p.id)) {
        // What a knob belongs to has to be there.
        let with: &[(&str, &str)] = match param.id {
            "beat" => &[("beating", "100"), ("bars", "Vibraphone")],
            "beating" => &[("beat", "5"), ("bars", "Vibraphone")],
            "rate" | "sides" => &[("depth", "100"), ("bars", "Vibraphone")],
            "depth" | "release" => &[("bars", "Vibraphone")],
            _ => &[],
        };
        let k = PARAMS.iter().position(|p| p.id == param.id).unwrap();
        let (low, high) = SPEC.settings[k].range;
        let (key, velocity) = (if param.id == "width" { 91 } else { 55 }, if ["touch", "velocity"].contains(&param.id) { 0.35 } else { 0.8 });
        let views: Vec<Vec<f64>> = (0..=3).map(|third| {
            let text = param.text(low + (high - low) * third / 3);
            portrait(&[&[("vary", "0")], with, &[(param.id, text.as_str())]].concat(), key, velocity, param.id == "bend")
        }).collect();
        for (third, pair) in views.windows(2).enumerate() {
            let far = pair[0].iter().zip(&pair[1]).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
            println!("{:12} {} of 3: {far:5.1} dB", param.name, third + 1);
            if far < weakest.0 { weakest = (far, format!("{} {}", param.name, third + 1)); }
        }
    }
    println!("the weakest third: {:.1} dB ({})", weakest.0, weakest.1);
    assert!(weakest.0 > 1.5, "{}: {:.2} dB", weakest.1, weakest.0);
}

#[test]
fn stolen_bars_do_not_click() {
    let mut bench = Bench::<Mallet>::new(RATE, &[("bars", "Singing bowl"), ("hardness", "-100"), ("knock", "0"), ("room", "0")]);
    let mut all = Vec::new();
    for k in 0..90u32 {
        let key = 40 + (k * 7 % 30) as u8;
        bench.on(key, 0.8);
        all.extend(bench.run(0.05).0);
        bench.off(key);
    }
    let step = all.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    // The highest of these keys turns 0.12 of the way round in a sample; all of them together no more than that.
    assert!(step < 0.2 * peak(&all), "{step} of {}", peak(&all));
}

#[test]
fn it_is_as_loud_as_it_should_be() {
    let one = |set: &[(&str, &str)], keys: &[u8], velocity: f32| {
        let mut bench = Bench::<Mallet>::new(RATE, set);
        for key in keys { bench.on(*key, velocity); }
        let (l, r) = bench.run(1.0);
        db(f64::from(peak(&l).max(peak(&r))))
    };
    let middle = one(&[], &[60], 0.8);
    assert!((-14.5..-10.5).contains(&middle), "one key: {middle:.1} dB");
    let mut levels = Vec::new();
    for bars in &ALL {
        let single = one(&[("bars", bars.name)], &[60], 0.8);
        let chords = [[36, 43, 48, 52, 55, 60, 64, 67], [48, 52, 55, 60, 64, 67, 72, 76], [45, 52, 57, 60, 64, 69, 72, 76], [50, 53, 57, 60, 62, 65, 69, 74]].map(|keys| one(&[("bars", bars.name)], &keys, 0.8));
        let most = chords.iter().fold(-99.0f64, |m, v| m.max(*v));
        println!("{:14} one key {single:6.1} dB, eight {most:5.1} dB", bars.name);
        levels.push((bars.name, single, most));
    }
    for (name, single, most) in levels {
        assert!(most < 0.0, "{name}: {most:.1} dB");
        assert!((-19.0..-9.0).contains(&single), "{name}: {single:.1} dB");
    }
    // Gentle strokes are much softer, but not lost.
    let soft = one(&[], &[60], 0.2);
    assert!((8.0..18.0).contains(&(middle - soft)), "{:.1} dB", middle - soft);
}

#[test]
fn the_room_is_still_in_the_end() {
    let mut bench = Bench::<Mallet>::new(RATE, &[("room", "100"), ("bars", "Xylophone")]);
    bench.note(72, 1.0, 0.1, 0.5);
    assert!(bench.synth.ringing());
    let v = bench.run(1.0).0;
    // Two and a bit seconds: 60 dB.
    assert!(db(rms(&v[..4800]) / rms(&v[38_400..43_200])) > 15.0);
    bench.run(8.0);
    assert!(!bench.synth.ringing() && !bench.synth.player().0.playing());
    // A tone goes in, none of another pitch comes out.
    let mut room = Room::new(RATE);
    let mut out = Vec::new();
    for n in 0..1500 {
        let mut l: Vec<f32> = (0..64).map(|k| (TAU * 1000.0 * f64::from(n * 64 + k) / 48_000.0).sin() as f32 * 0.3).collect();
        let mut r = l.clone();
        room.run(&mut l, &mut r, || 1.0);
        out.extend(l);
    }
    assert!(foreign(&out[30_000..], 1000.0, RATE) < -60.0);
}

pub const PRESETS: Presets = &[
    ("Default", &[]),
    ("Wood/Concert Marimba", &[("hardness", "-15"), ("touch", "60"), ("vary", "30"), ("width", "65"), ("room", "28"), ("output", "1")]),
    ("Wood/Yarn Mallets", &[("hardness", "-60"), ("place", "12"), ("tubes", "62"), ("decay", "125"), ("tone", "-12"), ("room", "30"), ("output", "1")]),
    ("Wood/Rubber Mallets", &[("hardness", "45"), ("place", "34"), ("knock", "55"), ("overtones", "15"), ("room", "12"), ("output", "-0.5")]),
    ("Wood/Marimba Roll", &[("roll", "13"), ("hardness", "-45"), ("vary", "50"), ("velocity", "60"), ("room", "35"), ("output", "-4")]),
    ("Wood/Bass Marimba", &[("tune", "-12"), ("hardness", "-35"), ("tubes", "80"), ("decay", "130"), ("width", "20"), ("room", "18"), ("output", "0.5")]),
    ("Wood/Balafon", &[("buzz", "52"), ("hardness", "20"), ("stiffness", "12"), ("beating", "55"), ("beat", "5"), ("decay", "65"), ("knock", "55"), ("vary", "45"), ("output", "2")]),
    ("Wood/Xylophone", &[("bars", "Xylophone"), ("tune", "12"), ("room", "20"), ("output", "1.5")]),
    ("Wood/Bone Dry Xylophone", &[("bars", "Xylophone"), ("hardness", "50"), ("decay", "45"), ("knock", "58"), ("tubes", "10"), ("room", "0"), ("output", "2.5")]),
    ("Wood/Log Drum", &[("bars", "Log drum"), ("knock", "55"), ("vary", "40"), ("room", "18"), ("output", "0.5")]),
    ("Wood/Log Drum Bass", &[("bars", "Log drum"), ("tune", "-12"), ("fall", "8"), ("tubes", "92"), ("decay", "240"), ("hardness", "10"), ("knock", "30"), ("release", "250 ms"), ("width", "0"), ("room", "0"), ("velocity", "45"), ("output", "-3")]),
    ("Vibraphone/Jazz Vibes", &[("bars", "Vibraphone"), ("hardness", "-15"), ("release", "400 ms"), ("depth", "38"), ("rate", "4.2"), ("sides", "25"), ("room", "28"), ("output", "1")]),
    ("Vibraphone/Slow Discs", &[("bars", "Vibraphone"), ("hardness", "-40"), ("release", "1.8 s"), ("depth", "78"), ("rate", "1.9"), ("sides", "35"), ("tubes", "65"), ("room", "38"), ("output", "3")]),
    ("Vibraphone/Pedal Up", &[("bars", "Vibraphone"), ("hardness", "15"), ("release", "110 ms"), ("knock", "50"), ("room", "8"), ("output", "-1")]),
    ("Vibraphone/Side to Side", &[("bars", "Vibraphone"), ("depth", "85"), ("song", "1/8"), ("sides", "100"), ("release", "900 ms"), ("width", "20"), ("room", "22"), ("output", "2.5")]),
    ("Vibraphone/Dead Strokes", &[("bars", "Vibraphone"), ("decay", "10"), ("shine", "-45"), ("knock", "70"), ("hardness", "25"), ("place", "35"), ("room", "10"), ("output", "6")]),
    ("Bells/Glockenspiel", &[("bars", "Glockenspiel"), ("tune", "12"), ("room", "25"), ("output", "-1.5")]),
    ("Bells/Celesta", &[("bars", "Celesta"), ("tune", "12"), ("release", "450 ms"), ("knock", "50"), ("room", "28"), ("output", "0.5")]),
    ("Bells/Music Box", &[("bars", "Glockenspiel"), ("tune", "12"), ("hardness", "-25"), ("decay", "45"), ("knock", "75"), ("beating", "60"), ("beat", "1.4"), ("vary", "55"), ("width", "15"), ("tone", "-10"), ("room", "12"), ("output", "2.5")]),
    ("Bells/Toy Piano", &[("bars", "Celesta"), ("stiffness", "38"), ("overtones", "30"), ("hardness", "50"), ("decay", "28"), ("tubes", "8"), ("knock", "95"), ("release", "140 ms"), ("vary", "60"), ("room", "6"), ("output", "3")]),
    ("Bells/Handbells", &[("bars", "Xylophone"), ("decay", "400"), ("shine", "85"), ("tubes", "0"), ("overtones", "-12"), ("knock", "12"), ("beating", "70"), ("beat", "0.9"), ("hardness", "-10"), ("room", "35"), ("output", "-1")]),
    ("Bells/Tubular Bells", &[("bars", "Tubular bells"), ("release", "3 s"), ("room", "35"), ("output", "-0.5")]),
    ("Bells/Church Bell", &[("bars", "Church bell"), ("hardness", "10"), ("beating", "50"), ("beat", "0.8"), ("width", "30"), ("room", "45"), ("output", "-1.5")]),
    ("Bells/Far Carillon", &[("bars", "Church bell"), ("tune", "12"), ("tone", "-55"), ("knock", "8"), ("width", "70"), ("room", "90"), ("output", "-2")]),
    ("Pans and Tongues/Steel Pan", &[("bars", "Steel pan"), ("room", "20"), ("vary", "35")]),
    ("Pans and Tongues/Pan Roll", &[("bars", "Steel pan"), ("roll", "15"), ("hardness", "-25"), ("vary", "55"), ("velocity", "60"), ("room", "30"), ("output", "-6")]),
    ("Pans and Tongues/Steel Tongues", &[("bars", "Steel pan"), ("tune", "-12"), ("hardness", "-45"), ("overtones", "-15"), ("decay", "260"), ("beating", "50"), ("beat", "0.7"), ("knock", "20"), ("room", "42"), ("output", "-2")]),
    ("Pans and Tongues/Thumb Piano", &[("bars", "Thumb piano"), ("vary", "35"), ("room", "16")]),
    ("Pans and Tongues/Rattling Tines", &[("bars", "Thumb piano"), ("buzz", "75"), ("hardness", "25"), ("beating", "60"), ("beat", "3.5"), ("knock", "55"), ("vary", "50"), ("room", "10"), ("output", "-1")]),
    ("Bronze/Singing Bowl", &[("bars", "Singing bowl"), ("beating", "45"), ("beat", "0.8"), ("release", "6 s"), ("width", "75"), ("room", "45"), ("output", "-2.5")]),
    ("Bronze/Temple Gong", &[("bars", "Gong"), ("tune", "-12"), ("hardness", "-35"), ("beating", "55"), ("beat", "1.2"), ("release", "5 s"), ("room", "50"), ("output", "-0.5")]),
    ("Bronze/Rising Gongs", &[("bars", "Gong"), ("fall", "-3.5"), ("hardness", "45"), ("decay", "35"), ("overtones", "20"), ("place", "45"), ("room", "25"), ("output", "-1")]),
    ("Bronze/Shimmering Pairs", &[("bars", "Metallophone"), ("beating", "80"), ("beat", "6.8"), ("hardness", "35"), ("release", "700 ms"), ("width", "85"), ("room", "25")]),
    ("Bronze/Slow Bronze", &[("bars", "Metallophone"), ("tune", "-12"), ("beating", "70"), ("beat", "3.2"), ("hardness", "-55"), ("tubes", "80"), ("release", "4 s"), ("width", "80"), ("room", "40"), ("output", "-1")]),
    ("Glass/Glass Bars", &[("bars", "Glass"), ("room", "30"), ("output", "-0.5")]),
    ("Glass/Glass Haze", &[("bars", "Glass"), ("roll", "18"), ("hardness", "-90"), ("vary", "100"), ("velocity", "45"), ("shine", "40"), ("release", "1.5 s"), ("beating", "90"), ("beat", "1.6"), ("width", "100"), ("room", "75"), ("output", "-5")]),
    ("Glass/Frozen Lake", &[("bars", "Glockenspiel"), ("stiffness", "85"), ("shine", "45"), ("hardness", "-20"), ("beating", "70"), ("beat", "0.6"), ("tone", "-20"), ("width", "90"), ("room", "80"), ("output", "-2.5")]),
    ("Glass/Struck Strings", &[("stiffness", "-100"), ("shine", "55"), ("decay", "260"), ("tubes", "20"), ("hardness", "25"), ("place", "30"), ("release", "300 ms"), ("room", "18"), ("output", "-3")]),
];

#[test]
fn its_presets_are_files() { presets::<Mallet>(PRESETS); }

fn preset(name: &str) -> &'static [(&'static str, &'static str)] { PRESETS.iter().find(|p| p.0.ends_with(name)).map(|p| p.1).unwrap_or_else(|| panic!("{name}")) }

/// Two hands on a marimba: a pattern of sixteenths that turns over a walking bass, and a chord rolled at the end.
fn marimba() -> Vec<Key> {
    let mut piece = Vec::new();
    let chords: [([u8; 6], [u8; 2]); 4] = [([64, 69, 72, 76, 72, 69], [45, 52]), ([65, 69, 72, 77, 72, 69], [41, 48]), ([64, 67, 72, 76, 79, 76], [48, 55]), ([62, 67, 71, 74, 79, 74], [43, 50])];
    for (bar, (notes, bass)) in chords.iter().chain(&chords[..2]).enumerate() {
        let at = bar as f32 * 4.0;
        for k in 0..16usize {
            // The right hand rests where the left one plays.
            if [3, 9, 14].contains(&k) { continue; }
            let accent = if [0, 6, 12].contains(&k) { 0.86 } else { 0.5 + 0.12 * ((k * 5 % 4) as f32 / 3.0) };
            piece.push((at + 0.25 * k as f32, 0.22, notes[(k * 5 + bar) % 6], accent));
        }
        for (k, note) in [(0.0, 0), (0.75, 1), (1.5, 0), (2.25, 1), (3.5, 1)] { piece.push((at + k, 0.5, bass[note], 0.72)); }
    }
    for (k, note) in [45u8, 52, 60, 64, 69, 76].into_iter().enumerate() { piece.push((24.0 + 0.04 * k as f32, 2.0, note, 0.8)); }
    piece
}

/// A slow tune over chords, with the pedal changed at every one of them.
fn vibes() -> Vec<Key> {
    let mut piece = Vec::new();
    for (bar, chord) in [[50u8, 57, 60, 64], [43, 53, 59, 64], [48, 55, 59, 62], [45, 55, 58, 61]].into_iter().enumerate() {
        for (k, note) in chord.into_iter().enumerate() { piece.push((4.0 * bar as f32 + 0.02 * k as f32, 3.6, note, 0.42)); }
    }
    let tune = [
        (0.66, 0.9, 77u8, 0.7), (1.66, 0.3, 76, 0.55), (2.0, 0.6, 74, 0.62), (2.66, 1.2, 72, 0.7), (4.0, 0.6, 71, 0.66), (4.66, 0.3, 74, 0.52), (5.0, 0.6, 77, 0.72), (5.66, 1.9, 76, 0.78),
        (8.0, 0.33, 67, 0.5), (8.33, 0.33, 71, 0.55), (8.66, 0.33, 74, 0.62), (9.0, 1.6, 79, 0.82), (10.66, 0.33, 78, 0.55), (11.0, 0.9, 74, 0.6), (12.0, 0.6, 73, 0.7), (12.66, 0.33, 76, 0.55),
        (13.0, 0.6, 79, 0.75), (13.66, 0.33, 82, 0.8), (14.0, 1.9, 81, 0.72), (16.0, 3.5, 77, 0.6),
    ];
    piece.extend(tune);
    for (k, note) in [50u8, 57, 65, 69, 72].into_iter().enumerate() { piece.push((16.0 + 0.05 * k as f32, 3.6, note, 0.45)); }
    piece
}

/// A pan's tune with a bounce, short notes and long ones.
fn pan() -> Vec<Key> {
    let tune: [(f32, f32, u8); 34] = [
        (0.0, 0.7, 67), (0.75, 0.5, 71), (1.5, 0.4, 74), (2.0, 0.7, 79), (2.75, 0.5, 78), (3.5, 0.4, 76), (4.0, 1.2, 74), (5.5, 0.4, 71), (6.0, 0.4, 72), (6.5, 0.4, 74), (7.0, 0.4, 71), (7.5, 0.4, 67),
        (8.0, 0.7, 69), (8.75, 0.5, 72), (9.5, 0.4, 76), (10.0, 0.7, 81), (10.75, 0.5, 79), (11.5, 0.4, 76), (12.0, 0.4, 74), (12.5, 0.4, 78), (13.0, 0.4, 81), (13.5, 0.4, 78), (14.0, 0.4, 74), (14.5, 0.9, 72),
        (16.0, 0.7, 71), (16.75, 0.5, 74), (17.5, 0.4, 79), (18.0, 0.4, 83), (18.5, 0.4, 81), (19.0, 0.4, 79), (19.5, 0.4, 76), (20.0, 0.7, 78), (20.75, 0.6, 74), (21.5, 2.2, 79),
    ];
    let mut piece: Vec<Key> = tune.into_iter().enumerate().map(|(k, (at, long, key))| (at, long, key, [0.85, 0.6, 0.72][k % 3])).collect();
    for (bar, (low, high)) in [(43u8, [59u8, 62]), (43, [59, 62]), (45, [60, 64]), (50, [60, 66]), (43, [59, 62])].into_iter().enumerate() {
        let at = 4.0 * bar as f32;
        for beat in [0.0, 2.5] { piece.push((at + beat, 0.6, low, 0.7)); }
        for beat in [1.0, 1.5, 3.0, 3.5] { for note in high { piece.push((at + beat, 0.3, note, 0.42)); } }
    }
    for (at, note) in [(20.0, 50), (20.0, 60), (20.75, 66), (21.5, 43), (21.5, 59), (21.5, 62)] { piece.push((at, 1.2, note, 0.55)); }
    piece
}

#[test]
fn demo() {
    use aquila_synths::proof::demo;
    demo::<Mallet>("ML Mallet marimba", preset("Concert Marimba"), 116.0, &marimba(), 2.0);
    demo::<Mallet>("ML Mallet vibraphone", preset("Jazz Vibes"), 92.0, &vibes(), 2.0);
    demo::<Mallet>("ML Mallet steel pan", preset("Steel Pan"), 112.0, &pan(), 2.0);
}

/// The same few bars with every preset, to compare them by ear, and the window of every instrument.
#[test]
#[ignore = "writes a sound for every preset"]
fn tour() {
    use aquila_synths::proof::demo;
    if let Some(dir) = std::env::var_os("OS_SHOT_DIR") {
        for bars in &ALL { window::<Mallet>(&[("bars", bars.name), ("depth", "50")], 1.0).0.pixmap.save_png(std::path::Path::new(&dir).join(format!("tour {}.png", bars.name))).unwrap(); }
    }
    let piece = [(0.0, 0.9, 48, 0.8), (1.0, 0.9, 60, 0.5), (1.5, 0.4, 64, 0.65), (2.0, 0.9, 67, 0.9), (3.0, 2.0, 55, 0.75), (3.0, 2.0, 64, 0.7), (3.0, 2.0, 72, 0.85), (5.0, 0.9, 76, 1.0), (6.0, 2.0, 43, 0.9)];
    for (name, set) in PRESETS { demo::<Mallet>(&format!("tour {}", name.replace('/', " - ")), set, 110.0, &piece, 3.0); }
}

#[test]
#[ignore = "measures"]
fn load() {
    for (name, set) in [("as it opens", &[][..]), ("gongs", &[("bars", "Gong"), ("depth", "50")]), ("a roll that rattles", &[("bars", "Church bell"), ("roll", "15"), ("buzz", "50")])] {
        println!("ML Mallet, eight keys, {name}: {:.2} %", aquila_synths::proof::load::<Mallet>(set));
    }
}

#[path = "/private/tmp/claude-501/s/379287095654/scratchpad/synth/check/lab.rs"]
mod lab;
#[test]
fn laboratory() { lab::lab::<Mallet>(); }
