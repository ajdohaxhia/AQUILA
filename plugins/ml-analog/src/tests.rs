// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use aquila_synths::proof::*;

use super::*;

/// One plain oscillator, straight through.
const BARE: &[(&str, &str)] = &[("two_level", "0"), ("one_level", "100"), ("drift", "0"), ("drive", "0"), ("resonance", "0"), ("cutoff", "20 kHz"), ("amount", "0"), ("track", "0"), ("chorus", "Off"), ("sustain", "100"), ("attack", "0.5 ms")];

fn bare(and: &[(&str, &str)]) -> Bench<Analog> { Bench::new(RATE, &[BARE, and].concat()) }

#[test]
fn it_holds() { holds::<Analog>(&[], &[("filter", "Band"), ("resonance", "70"), ("one_wave", "Pulse"), ("beat", "1/8"), ("sustain", "20")]); }

#[test]
fn it_is_in_tune_at_every_rate() {
    for rate in [44_100.0, 48_000.0, 96_000.0] {
        for (key, hz) in [(33, 55.0), (69, 440.0), (93, 1760.0)] {
            let mut bench = Bench::<Analog>::new(rate, BARE);
            bench.on(key, 1.0);
            bench.run(0.2);
            let heard = pitch(&bench.run(0.7).0, hz, rate);
            assert!((1200.0 * (heard / hz).log2()).abs() < 1.0, "{key} at {rate}: {heard}");
        }
    }
}

#[test]
fn high_notes_do_not_fold_back() {
    // What is left comes from the bends of the filter: the waves themselves are clean to -92 dB.
    for (wave, most) in [("Saw", -58.0), ("Pulse", -58.0), ("Triangle", -80.0), ("Sine", -84.0)] {
        for key in [84, 95, 103] {
            let mut bench = bare(&[("one_wave", wave), ("one_width", "31")]);
            bench.on(key, 1.0);
            bench.run(0.3);
            let v = bench.run(0.7).0;
            let hz = 440.0 * 2f64.powf((f64::from(key) - 69.0) / 12.0);
            let rest = foreign(&v, hz, RATE);
            assert!(rest < most, "{wave} {key}: {rest:.1} dB");
        }
    }
}

#[test]
fn a_synced_oscillator_has_the_pitch_of_the_first() {
    let mut bench = bare(&[("one_level", "0"), ("two_level", "100"), ("two_fine", "0"), ("two_tune", "19"), ("sync", "On")]);
    bench.on(76, 1.0);
    bench.run(0.3);
    let rest = foreign(&bench.run(0.7).0, 440.0 * 2f64.powf(7.0 / 12.0), RATE);
    assert!(rest < -66.0, "{rest:.1} dB");
}

#[test]
fn the_filter_sings_where_its_knob_says() {
    for hz in ["200 Hz", "1 kHz", "5 kHz"] {
        let mut bench = bare(&[("one_level", "0"), ("cutoff", hz), ("resonance", "100")]);
        let hz = f64::from(PARAMS[15].value(bench.steps[15]));
        bench.on(60, 1.0);
        bench.run(2.0);
        let v = bench.run(0.7).0;
        let heard = pitch(&v, hz, RATE);
        assert!((heard / hz - 1.0).abs() < 0.02, "{hz}: {heard}");
        assert!((-34.0..-6.0).contains(&db(rms(&v))), "{hz}: {:.1} dB", db(rms(&v)));
    }
}

#[test]
fn a_low_pass_of_four_poles_falls_by_24_db_an_octave() {
    let at = |key: u8, kind: &str| {
        let mut bench = bare(&[("one_wave", "Sine"), ("cutoff", "500 Hz"), ("filter", kind), ("velocity", "0"), ("touch", "0")]);
        bench.on(key, 1.0);
        bench.run(0.3);
        db(rms(&bench.run(0.5).0))
    };
    let steep = at(88, "Low 24") - at(100, "Low 24");
    let mild = at(88, "Low 12") - at(100, "Low 12");
    assert!((22.0..26.0).contains(&steep) && (10.5..13.5).contains(&mild), "{steep:.1} {mild:.1}");
}

#[test]
fn stolen_voices_do_not_click() {
    let mut bench = bare(&[("one_wave", "Sine"), ("release", "2 s")]);
    let mut all = Vec::new();
    // Far more keys than voices, one after the other.
    for k in 0..60 {
        bench.on(40 + k % 30, 0.8);
        all.extend(bench.run(0.02).0);
        bench.off(40 + k % 30);
    }
    // A jump would show as a step far over what these sines can do in a sample.
    let step = all.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    assert!(step < 0.16 * peak(&all), "{step} of {}", peak(&all));
}

#[test]
fn one_voice_goes_back_to_the_key_that_is_still_down() {
    let mut bench = bare(&[("mode", "Legato"), ("one_wave", "Sine")]);
    let hz = |bench: &mut Bench<Analog>, near: f64| { bench.run(0.1); pitch(&bench.run(0.4).0, near, RATE) };
    bench.on(57, 1.0);
    assert!((hz(&mut bench, 220.0) - 220.0).abs() < 0.5);
    bench.on(69, 1.0);
    assert!((hz(&mut bench, 440.0) - 440.0).abs() < 0.5);
    bench.off(69);
    assert!((hz(&mut bench, 220.0) - 220.0).abs() < 0.5);
    bench.off(57);
    bench.run(3.0);
    assert!(!bench.synth.player().0.playing());
}

#[test]
fn a_glide_takes_its_time() {
    let mut bench = bare(&[("glide", "400 ms"), ("one_wave", "Sine")]);
    bench.on(57, 1.0);
    bench.run(0.1);
    bench.off(57);
    bench.run(2.0);
    bench.on(81, 1.0);
    bench.run(0.18);
    // Halfway there after half the time.
    let v = bench.run(0.04).0;
    let half = v.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count() as f64 / 0.04;
    assert!((380.0..500.0).contains(&half), "{half}");
    bench.run(0.4);
    assert!((pitch(&bench.run(0.4).0, 880.0, RATE) - 880.0).abs() < 1.0);
}

#[test]
#[ignore = "measures"]
fn load() {
    for (name, set) in [("as it opens", &[][..]), ("four voices each", &[("unison", "4")]), ("bare", BARE)] {
        println!("ML Analog, eight keys, {name}: {:.1} %", aquila_synths::proof::load::<Analog>(set));
    }
}
