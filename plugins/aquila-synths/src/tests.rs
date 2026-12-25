// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use crate::env::{Envelope, Lfo, Shape, Slow};
use crate::half::Half;
use crate::keyboard::{Keys, key_at};
use crate::osc::{Below, Osc, Wave, sine};
use crate::proof::{db, foreign, level, pitch};

const RATE: f32 = 48_000.0;

/// A second of what `next` gives at twice the rate.
fn half(mut next: impl FnMut() -> f32) -> Vec<f32> {
    let mut half = Half::default();
    (0..48_000).map(|_| { let a = next(); half.down(a, next()) }).skip(2000).collect()
}

fn hertz(key: i32) -> f64 { 440.0 * 2f64.powf(f64::from(key - 69) / 12.0) }

#[test]
fn waves_do_not_fold_back() {
    for wave in [Wave::Saw, Wave::Pulse, Wave::Triangle] {
        for key in [60, 84, 95, 103, 115] {
            let (mut osc, step) = (Osc::default(), (hertz(key) / 96_000.0) as f32);
            let v = half(|| osc.next(wave, step, 0.37, None).0);
            let rest = foreign(&v, hertz(key), RATE);
            assert!(rest < -92.0, "{wave:?} {key}: {rest:.1} dB");
        }
    }
}

#[test]
fn the_harmonics_are_as_loud_as_they_should_be() {
    let (hz, step) = (hertz(69), (hertz(69) / 96_000.0) as f32);
    let mut osc = Osc::default();
    let v = half(|| osc.next(Wave::Saw, step, 0.5, None).0);
    for n in [1.0, 2.0, 7.0, 20.0, 40.0] {
        let wanted = 2.0 / (std::f64::consts::PI * n);
        assert!((db(level(&v, hz * n, RATE)) - db(wanted)).abs() < 0.1, "{n}");
    }
    let mut osc = Osc::default();
    let v = half(|| osc.next(Wave::Triangle, step, 0.5, None).0);
    for (n, wanted) in [(1.0, 0.8106), (3.0, 0.8106 / 9.0), (9.0, 0.8106 / 81.0)] { assert!((db(level(&v, hz * n, RATE)) - db(wanted)).abs() < 0.1, "{n}"); }
    assert!(level(&v, hz * 2.0, RATE) < 1e-4);
}

#[test]
fn a_synced_wave_and_the_octave_below_are_clean_too() {
    for wave in [Wave::Saw, Wave::Pulse, Wave::Triangle, Wave::Sine] {
        let (mut first, mut second, mut below, step) = (Osc::default(), Osc::default(), Below::default(), (hertz(79) / 96_000.0) as f32);
        let mut low = Vec::new();
        let v = half(|| {
            let (_, round) = first.next(Wave::Saw, step, 0.5, None);
            low.push(below.next(round));
            second.next(wave, step * 2.73, 0.4, round).0
        });
        let rest = foreign(&v, hertz(79), RATE);
        assert!(rest < -84.0, "{wave:?}: {rest:.1} dB");
        let mut low = low.into_iter();
        let v = half(|| low.next().unwrap_or(0.0));
        let rest = foreign(&v, hertz(67), RATE);
        assert!(rest < -92.0, "below: {rest:.1} dB");
        assert!((pitch(&v, hertz(67), RATE) / hertz(67) - 1.0).abs() < 1e-3);
    }
}

#[test]
fn a_pulse_whose_width_moves_has_no_odd_edges() {
    let (mut osc, step, mut k) = (Osc::default(), (hertz(81) / 96_000.0) as f32, 0u32);
    let v = half(|| { k += 1; osc.next(Wave::Pulse, step, 0.5 + 0.4 * sine(k as f32 * 6.0 / 96_000.0), None).0 });
    // Up once in a turn, never more.
    let (mut edges, mut last) = (0, 0);
    for (k, w) in v.windows(4).enumerate() { if w[3] - w[0] > 1.2 && k > last + 6 { (edges, last) = (edges + 1, k); } }
    let turns = f64::from(edges) / (v.len() as f64 / 48_000.0);
    assert!((turns - hertz(81)).abs() < 3.0, "{turns}");
}

#[test]
fn the_sine_is_one() {
    for k in -4000..4000 {
        let x = k as f32 / 1000.0;
        assert!((sine(x) - (f64::from(x) * std::f64::consts::TAU).sin() as f32).abs() < 2e-6, "{x}");
    }
}

#[test]
fn an_envelope_takes_the_times_it_is_given() {
    let shape = Shape::new(0.1, 0.5, 0.4, 0.3, RATE);
    let mut env = Envelope::default();
    env.start();
    let mut v = Vec::new();
    for _ in 0..48_000 { v.push(env.next(&shape)); }
    let top = v.iter().position(|v| *v >= 1.0).unwrap();
    assert!((4600..5000).contains(&top), "{top}");
    // Down to one percent of the way after the decay.
    assert!((v[top + 24_000] - 0.4 - 0.006).abs() < 0.001, "{}", v[top + 24_000]);
    env.stop();
    let mut left = 0;
    while env.on() { env.next(&shape); left += 1; }
    // 80 dB down from 0.4 takes less than twice the time to 1 %.
    assert!((22_000..30_000).contains(&left), "{left}");
    assert_eq!(env.level, 0.0);
}

#[test]
fn a_slow_wave_follows_the_song() {
    let mut lfo = Lfo::new(3);
    let song = crate::Song { tempo: 120.0, beats: Some(9.25) };
    assert!((lfo.follow(Slow::Sine, &song, 1.0, 0.001) - 1.0).abs() < 1e-5);
    // While the song stands it goes on at the song's speed: two beats a second.
    let still = crate::Song { tempo: 120.0, beats: None };
    let mut turns = 0;
    let mut before = lfo.phase;
    for _ in 0..1000 { lfo.follow(Slow::Saw, &still, 1.0, 0.001); if lfo.phase < before { turns += 1; } before = lfo.phase; }
    assert_eq!(turns, 2);
}

#[test]
fn the_mouse_plays_the_keys() {
    let size = (980, 500);
    let (low, soft) = key_at(size, 2.0, 440.0).unwrap();
    let (high, _) = key_at(size, 978.0, 499.0).unwrap();
    assert_eq!((low, high), (36, 96));
    assert!(soft < key_at(size, 2.0, 498.0).unwrap().1 && key_at(size, 2.0, 430.0).is_none());
    // Between C and D lies the black key, but not at their front.
    let each = 980.0 / 36.0;
    assert_eq!(key_at(size, each, 450.0).unwrap().0, 37);
    assert_eq!(key_at(size, each + 3.0, 495.0).unwrap().0, 38);
    let keys = Keys::default();
    keys.press(60, 1.0);
    let first = keys.mouse();
    assert_eq!((first.1, first.3), (60, true));
    keys.slide(60, 0.5);
    assert_eq!(keys.mouse().0, first.0, "the same key is not struck twice");
    keys.slide(61, 0.5);
    assert_eq!((keys.mouse().0, keys.mouse().1), (first.0 + 1, 61));
    assert!(keys.release() && !keys.release() && !keys.mouse().3);
    keys.show([1 << 60, 1]);
    assert!(keys.lit(60) && keys.lit(64) && !keys.lit(61));
}
