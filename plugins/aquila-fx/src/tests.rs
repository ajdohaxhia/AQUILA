// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::collections::BTreeSet;
use std::f64::consts::TAU;

use lemon_small_fx::view::{Model, ViewState};
use os_ui::Canvas;

use crate::*;
use bus_comp::BusComp;
use gate::Gate;
use low_end::LowEnd;
use rotor::Rotor;
use saturator::Saturator;
use width::Width;

const RATE: f32 = 48_000.0;

fn starts<E: Effect>() -> Vec<i32> { E::SPEC.settings.iter().map(|s| s.start).collect() }

/// A new instance's steps with the named settings at the given values, as typed in.
fn with<E: Effect>(changes: &[(&str, &str)]) -> Vec<i32> {
    let mut steps = starts::<E>();
    for (id, text) in changes {
        let k = E::SPEC.settings.iter().position(|s| s.id == *id).unwrap_or_else(|| panic!("{id}"));
        steps[k] = (E::SPEC.parse)(k, text).unwrap_or_else(|| panic!("{id} {text}"));
    }
    steps
}

fn made<E: Effect>(rate: f32, changes: &[(&str, &str)]) -> E {
    let mut effect = E::new(rate);
    effect.set(&with::<E>(changes), true);
    effect.reset();
    effect
}

type Stereo = (Vec<f32>, Vec<f32>);

fn play<E: Effect>(effect: &mut E, input: &Stereo, key: Option<&Stereo>, block: usize) -> Stereo {
    let (mut l, mut r) = input.clone();
    for from in (0..l.len()).step_by(block) {
        let span = from..(from + block).min(l.len());
        let key = key.map(|(a, b)| (&a[span.clone()], &b[span.clone()]));
        effect.process(&mut l[span.clone()], &mut r[span], key, None);
    }
    (l, r)
}

fn both(v: Vec<f32>) -> Stereo { (v.clone(), v) }

fn tone(hz: f64, gain: f32, frames: usize) -> Vec<f32> { (0..frames).map(|n| gain * (TAU * hz * n as f64 / f64::from(RATE)).sin() as f32).collect() }

/// White noise that is the same every time.
fn noise(seed: u64, gain: f32, frames: usize) -> Vec<f32> {
    let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    (0..frames).map(|_| { x ^= x >> 12; x ^= x << 25; x ^= x >> 27; gain * ((x.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 40) as f32 / (1u64 << 23) as f32 - 1.0) }).collect()
}

/// The amplitude of `hz` in `v`, under a window that keeps its neighbours out.
fn level(v: &[f32], hz: f64) -> f64 {
    let n = v.len() as f64;
    let (mut s, mut c, mut sum) = (0.0, 0.0, 0.0);
    for (k, x) in v.iter().enumerate() {
        let at = k as f64 / n;
        let window = 0.35875 - 0.48829 * (TAU * at).cos() + 0.14128 * (2.0 * TAU * at).cos() - 0.01168 * (3.0 * TAU * at).cos();
        let (a, b) = (TAU * hz * k as f64 / f64::from(RATE)).sin_cos();
        (s, c, sum) = (s + f64::from(*x) * window * a, c + f64::from(*x) * window * b, sum + window);
    }
    2.0 * s.hypot(c) / sum
}

fn db(v: f64) -> f64 { 20.0 * v.max(1e-12).log10() }
fn rms(v: &[f32]) -> f64 { (v.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / v.len().max(1) as f64).sqrt() }

// ---- What they share ------------------------------------------------------------------------------------------------

struct Steps(&'static Spec, Vec<i32>);

impl Steps {
    fn at(&self, id: &str) -> usize { self.0.settings.iter().position(|s| s.id == id).unwrap_or_else(|| panic!("no setting {id}")) }
}

impl Model for Steps {
    fn norm(&self, id: &str) -> f32 { let k = self.at(id); let (a, b) = self.0.settings[k].range; (self.1[k] - a) as f32 / (b - a) as f32 }
    fn plain(&self, id: &str) -> f32 { self.1[self.at(id)] as f32 }
    fn text(&self, id: &str) -> String { let k = self.at(id); (self.0.text)(k, self.1[k]) }
}

/// The settings have texts that can be typed in, the sound is steady at every rate and in blocks of any size, and the
/// window offers each setting once.
fn holds<E: Effect>(hidden: &[&str], and: &[(&str, &str)]) {
    let spec = E::SPEC;
    assert!(spec.name.starts_with("ML ") && spec.settings.len() <= MOST, "{}", spec.name);
    assert_eq!(spec.settings.iter().map(|s| s.id).collect::<BTreeSet<_>>().len(), spec.settings.len());
    for (k, setting) in spec.settings.iter().enumerate() {
        assert!((setting.range.0..=setting.range.1).contains(&setting.start), "{}", setting.id);
        for step in setting.range.0..=setting.range.1 {
            let text = (spec.text)(k, step);
            let back = (spec.parse)(k, &text).unwrap_or_else(|| panic!("{} {text}", setting.id));
            assert_eq!((spec.text)(k, back), text, "{} {step}", setting.id);
        }
        assert!((spec.parse)(k, "nonsense").is_none());
    }
    for rate in [8000.0, 44_100.0, RATE, 96_000.0, 192_000.0, 384_000.0] {
        let input = (noise(3, 0.9, 6000), noise(4, 0.9, 6000));
        let mut effect = made::<E>(rate, &[]);
        let (l, r) = play(&mut effect, &input, None, 512);
        assert!(l.iter().chain(&r).all(|v| v.is_finite() && v.abs() < 8.0), "{} at {rate}", spec.name);
        // A silence after the sound ends in silence.
        let (l, r) = play(&mut effect, &both(vec![0.0; rate as usize]), None, 512);
        assert!(l[l.len() / 2..].iter().chain(&r[r.len() / 2..]).all(|v| v.abs() < 1e-4), "{} at {rate}", spec.name);
        // From the start again it is the same sound, in blocks of another size too.
        let again = |effect: &mut E, block| { effect.reset(); play(effect, &input, None, block) };
        let first = again(&mut effect, 512);
        assert!(again(&mut effect, 193) == first && again(&mut effect, 1) == first, "{} at {rate}", spec.name);
    }
    // Every setting moved to each of its ends, one after the other, in a sound that goes on.
    let mut effect = made::<E>(RATE, &[]);
    let input = (noise(5, 0.5, 900), noise(6, 0.5, 900));
    for k in 0..spec.settings.len() {
        for step in [spec.settings[k].range.0, spec.settings[k].range.1, spec.settings[k].start] {
            let mut steps = starts::<E>();
            steps[k] = step;
            effect.set(&steps, true);
            let (l, r) = play(&mut effect, &input, None, 128);
            assert!(l.iter().chain(&r).all(|v| v.is_finite()), "{} {}", spec.name, spec.settings[k].id);
        }
    }
    // The window.
    let mut seen = BTreeSet::new();
    let (w, h) = spec.size;
    for (shot, changes) in [(true, &[][..]), (false, and)] {
        let window = E::Window::default();
        effect.set(&with::<E>(changes), true);
        effect.reset();
        for (k, chunk) in noise(7, 0.6, 96_000).chunks_mut(480).enumerate() {
            for v in chunk.iter_mut() { *v *= if k % 40 < 12 { 1.0 } else { 0.02 }; }
            let mut other = chunk.to_vec();
            effect.process(chunk, &mut other, None, Some(&window));
        }
        let mut canvas = Canvas::new(w * 2, h * 2, 2.0).unwrap();
        let hits = window.render(&mut canvas, &Steps(spec, with::<E>(changes)), &ViewState::default(), "").expect("a window of its own");
        for (k, hit) in hits.iter().enumerate() {
            assert!(hit.r.x >= 0.0 && hit.r.y >= 0.0 && hit.r.right() <= w as f32 && hit.r.bottom() <= h as f32, "{} {:?}", spec.name, hit.t);
            let over = hits[..k].iter().find(|o| o.r.x < hit.r.right() - 0.5 && hit.r.x < o.r.right() - 0.5 && o.r.y < hit.r.bottom() - 0.5 && hit.r.y < o.r.bottom() - 0.5);
            assert!(over.is_none(), "{}: {:?} lies on {:?}", spec.name, hit.t, over.map(|o| &o.t));
            seen.insert(hit.t.id().to_owned());
        }
        if let Some(dir) = std::env::var_os("OS_SHOT_DIR") {
            canvas.pixmap.save_png(std::path::Path::new(&dir).join(format!("{}{}.png", spec.name, if shot { "" } else { " 2" }))).unwrap();
        }
    }
    let wanted: BTreeSet<String> = spec.settings.iter().map(|s| s.id.to_owned()).filter(|id| !hidden.contains(&id.as_str())).chain([String::new()]).collect();
    assert_eq!(seen, wanted, "{}", spec.name);
}

#[test]
fn the_gate_holds() { holds::<Gate>(&[], &[("mode", "Duck"), ("look", "5 ms")]); }
#[test]
fn the_bus_compressor_holds() { holds::<BusComp>(&[], &[("threshold", "-30"), ("clip", "On")]); }
#[test]
fn the_saturator_holds() { holds::<Saturator>(&[], &[("bands", "3 bands"), ("character", "Diode"), ("drive", "12"), ("mid_drive", "6")]); }
#[test]
fn the_low_end_holds() { holds::<LowEnd>(&[], &[("range", "60"), ("sub", "0")]); }
#[test]
fn the_width_holds() { holds::<Width>(&[], &[("size", "Wide"), ("width", "150")]); }
#[test]
fn the_rotor_holds() { holds::<Rotor>(&[], &[("speed", "Fast"), ("spread", "20")]); }

#[test]
fn the_ids_are_their_own() {
    let ids = [Gate::VST3_ID, BusComp::VST3_ID, Saturator::VST3_ID, LowEnd::VST3_ID, Width::VST3_ID, Rotor::VST3_ID];
    assert_eq!(ids.into_iter().collect::<BTreeSet<_>>().len(), 6);
    let ids = [Gate::CLAP_ID, BusComp::CLAP_ID, Saturator::CLAP_ID, LowEnd::CLAP_ID, Width::CLAP_ID, Rotor::CLAP_ID];
    assert_eq!(ids.into_iter().collect::<BTreeSet<_>>().len(), 6);
}

// ---- The gate --------------------------------------------------------------------------------------------------------

#[test]
fn the_gate_opens_holds_and_closes_in_the_set_times() {
    let mut gate = made::<Gate>(RATE, &[("threshold", "-40"), ("range", "-60"), ("attack", "2 ms"), ("hold", "50 ms"), ("release", "100 ms")]);
    // A second of silence, a tone of a tenth of a second, silence. A steady sound beside it shows the gain.
    let key: Vec<f32> = (0..48_000).map(|_| 0.0).chain(tone(1000.0, 0.5, 4800)).chain((0..48_000).map(|_| 0.0)).collect();
    let (out, _) = play(&mut gate, &both(vec![0.5; key.len()]), Some(&both(key)), 64);
    let gain: Vec<f64> = out.iter().map(|v| f64::from(*v) / 0.5).collect();
    assert!((db(gain[47_000]) + 60.0).abs() < 0.1);
    let at = |from: usize, f: &dyn Fn(f64) -> bool| (from..gain.len()).find(|&n| f(gain[n])).unwrap() as f64;
    let ms = |frames: f64| frames / 48.0;
    let open = ms(at(48_000, &|g| g == 1.0) - 48_000.0);
    assert!((open - 2.0).abs() < 0.1, "open after {open} ms");
    let closing = ms(at(52_800, &|g| g < 1.0) - 52_800.0);
    assert!((closing - 50.0).abs() < 0.6, "closing after {closing} ms");
    let half = ms(at(52_800, &|g| db(g) <= -30.0) - 52_800.0) - closing;
    let shut = ms(at(52_800, &|g| db(g) <= -59.95) - 52_800.0) - closing;
    assert!((half - 50.0).abs() < 0.5 && (shut - 100.0).abs() < 0.5, "a straight line in decibels: {half} {shut}");
    // Open, the sound passes untouched.
    assert!(out[48_200..52_800].iter().all(|v| *v == 0.5));
}

/// A tone that wanders around the threshold opens the gate once: the lower level that closes it is out of reach.
#[test]
fn a_short_hold_is_short() {
    for (hold, wanted) in [("5 ms", 5.0), ("8 ms", 8.0), ("30 ms", 30.0)] {
        let mut gate = made::<Gate>(RATE, &[("hold", hold), ("release", "5 ms"), ("attack", "0.1 ms"), ("range", "Silent")]);
        let mut sound = tone(2000.0, 0.5, 9600);
        sound.extend(vec![0.0; 9600]);
        // What it does to a sound too quiet to open it tells how long it stays open.
        let quiet: Vec<f32> = sound.iter().enumerate().map(|(k, v)| if k < 9600 { *v } else { 0.001 }).collect();
        let (out, _) = play(&mut gate, &both(quiet), None, 512);
        let open = out[9600..].iter().take_while(|v| **v > 0.00099).count() as f64 / 48.0;
        assert!((open - wanted).abs() < 1.0, "{hold}: {open} ms");
    }
}

#[test]
fn hysteresis_keeps_the_gate_from_chattering() {
    let openings = |hysteresis: &str| {
        let mut gate = made::<Gate>(RATE, &[("threshold", "-20"), ("hysteresis", hysteresis), ("hold", "5 ms"), ("release", "5 ms"), ("attack", "0.02 ms")]);
        let wander = noise(9, 1.0, 400);
        let key: Vec<f32> = tone(200.0, 0.1, 96_000).iter().enumerate().map(|(n, v)| v * 10f32.powf(wander[n / 240] * 1.5 / 20.0)).collect();
        let (out, _) = play(&mut gate, &both(vec![1.0; key.len()]), Some(&both(key)), 256);
        out.windows(2).filter(|w| w[0] < 0.5 && w[1] >= 0.5).count()
    };
    assert_eq!(openings("4"), 1);
    assert!(openings("0") > 10, "{}", openings("0"));
}

#[test]
fn the_gates_key_is_filtered_and_can_be_another_track() {
    let quiet = both(vec![0.25; 24_000]);
    let through = |changes: &[(&str, &str)], hz: f64| {
        let mut gate = made::<Gate>(RATE, changes);
        rms(&play(&mut gate, &quiet, Some(&both(tone(hz, 0.5, 24_000))), 512).0[12_000..]) / 0.25
    };
    assert!(through(&[("high_cut", "500 Hz")], 100.0) > 0.99);
    assert!(through(&[("high_cut", "500 Hz")], 8000.0) < 0.02);
    assert!(through(&[("low_cut", "1000 Hz")], 60.0) < 0.02);
    // Its own sound opens it when the side chain is off.
    assert!(through(&[("side_chain", "Off"), ("high_cut", "500 Hz")], 8000.0) > 0.99);
    // Listening gives the key, though never in an export.
    let mut gate = made::<Gate>(RATE, &[("listen", "On")]);
    let key = both(tone(300.0, 0.3, 4800));
    assert_eq!(play(&mut gate, &both(vec![0.25; 4800]), Some(&key), 512), key);
    gate.set(&with::<Gate>(&[("listen", "On")]), false);
    assert_ne!(play(&mut gate, &both(vec![0.25; 4800]), Some(&key), 512), key);
}

#[test]
fn a_gate_that_ducks_and_one_that_looks_ahead() {
    let key: Vec<f32> = tone(100.0, 0.5, 24_000).into_iter().chain(vec![0.0; 48_000]).collect();
    let mut gate = made::<Gate>(RATE, &[("mode", "Duck"), ("range", "-12"), ("attack", "1 ms"), ("release", "100 ms")]);
    let (out, _) = play(&mut gate, &both(vec![0.5; key.len()]), Some(&both(key.clone())), 512);
    assert!((db(f64::from(out[20_000]) / 0.5) + 12.0).abs() < 0.05 && out[70_000] == 0.5);
    // Five milliseconds ahead the gate is open when the sound arrives.
    let mut gate = made::<Gate>(RATE, &[("look", "5 ms"), ("attack", "4 ms")]);
    assert_eq!(gate.latency(), 240);
    let sound: Vec<f32> = (0..9600).map(|n| if n < 4800 { 0.0 } else { 0.5 }).collect();
    let (out, _) = play(&mut gate, &both(sound.clone()), None, 512);
    assert_eq!(out[240..], sound[..9360]);
}

// ---- The bus compressor ----------------------------------------------------------------------------------------------

/// A square wave is as loud all the time: what is taken off it is the curve's own number.
fn square(gain: f32, frames: usize) -> Vec<f32> { (0..frames).map(|n| if n / 24 % 2 == 0 { gain } else { -gain }).collect() }

#[test]
fn the_ratios_and_the_knee_are_what_they_say() {
    let taken = |level: f32, changes: &[(&str, &str)]| {
        let mut comp = made::<BusComp>(RATE, changes);
        let gain = 10f32.powf(level / 20.0);
        let (out, _) = play(&mut comp, &both(square(gain, 48_000)), None, 512);
        -db(f64::from(out[47_999].abs() / gain))
    };
    for (ratio, wanted) in [("2:1", 6.0), ("4:1", 9.0), ("10:1", 10.8)] {
        let cut = taken(-8.0, &[("threshold", "-20"), ("ratio", ratio), ("release", "0.1"), ("low_cut", "Off")]);
        assert!((cut - wanted).abs() < 0.02, "{ratio}: {cut}");
    }
    // In the middle of the knee, under it, and no further than the range.
    let knee = taken(-20.0, &[("threshold", "-20"), ("release", "0.1"), ("low_cut", "Off")]);
    assert!((knee - 0.5 * 36.0 / 24.0).abs() < 0.02, "{knee}");
    assert_eq!(taken(-27.0, &[("threshold", "-20"), ("release", "0.1"), ("low_cut", "Off")]).abs() < 1e-4, true);
    assert!((taken(-2.0, &[("threshold", "-30"), ("ratio", "10:1"), ("range", "5"), ("low_cut", "Off")]) - 5.0).abs() < 0.02);
    // Half of it dry: the sum of the two.
    let half = taken(-8.0, &[("threshold", "-20"), ("release", "0.1"), ("low_cut", "Off"), ("mix", "50")]);
    assert!((half + db((1.0 + 10f64.powf(-6.0 / 20.0)) / 2.0)).abs() < 0.02, "{half}");
}

#[test]
fn the_bus_compressors_times_are_what_they_say() {
    let cuts = |changes: &[(&str, &str)], loud: usize, after: usize| {
        let mut comp = made::<BusComp>(RATE, &[&[("threshold", "-20"), ("ratio", "4:1"), ("low_cut", "Off")], changes].concat());
        let sound: Vec<f32> = square(0.5, loud).into_iter().chain(square(0.001, after)).collect();
        let (out, _) = play(&mut comp, &both(sound.clone()), None, 512);
        out.iter().zip(&sound).map(|(y, x)| -db(f64::from(y / x))).collect::<Vec<f64>>()
    };
    let end = 0.75 * (20.0 - 6.0206);
    for (text, ms) in [("0.3", 0.3), ("3", 3.0), ("30", 30.0)] {
        let cut = cuts(&[("attack", text), ("release", "0.3")], 48_000, 4800);
        let at = cut.iter().position(|v| *v >= end * 0.632).unwrap() as f64 / 48.0;
        assert!((at / ms - 1.0).abs() < 0.08, "attack {text}: {at} ms");
    }
    let cut = cuts(&[("attack", "1"), ("release", "0.3")], 48_000, 48_000);
    let at = cut[48_000..].iter().position(|v| *v <= end * 0.368).unwrap() as f64 / 48.0;
    assert!((at / 300.0 - 1.0).abs() < 0.05, "release {at} ms");
    // The automatic one: a hit is let go of at once, a passage slowly.
    let released = |loud: usize| {
        let cut = cuts(&[("attack", "1")], loud, 240_000);
        let from = cut[loud - 1];
        cut[loud..].iter().position(|v| *v <= from * 0.368).unwrap() as f64 / 48.0
    };
    let (hit, passage) = (released(480), released(240_000));
    assert!((80.0..170.0).contains(&hit) && (2200.0..2900.0).contains(&passage), "{hit} {passage}");
}

#[test]
fn the_bus_compressors_ceiling_is_never_crossed() {
    let mut comp = made::<BusComp>(RATE, &[("threshold", "0"), ("makeup", "18"), ("clip", "On")]);
    let (l, r) = play(&mut comp, &(tone(90.0, 1.0, 9600), noise(2, 1.0, 9600)), None, 512);
    let peak = l.iter().chain(&r).fold(0f32, |peak, v| peak.max(v.abs()));
    assert!(peak <= 0.94407 && peak > 0.9, "{peak}");
    // A quiet sound is left alone.
    let mut comp = made::<BusComp>(RATE, &[("threshold", "0"), ("clip", "On")]);
    let sound = both(noise(9, 0.2, 4800));
    let (out, _) = play(&mut comp, &sound, None, 512);
    assert!(out.iter().zip(&sound.0).all(|(y, x)| (y - x).abs() < 1e-6));
}

/// How much louder `hz` is once it has been through, in dB.
fn change<E: Effect>(changes: &[(&str, &str)], hz: f64, gain: f32) -> f64 {
    let mut effect = made::<E>(RATE, changes);
    let (out, _) = play(&mut effect, &both(tone(hz, gain, 72_000)), None, 512);
    db(level(&out[24_000..], hz) / f64::from(gain))
}

#[test]
fn half_an_effect_is_half_of_it_at_every_pitch() {
    // The bent sound has been through a split, which turns it; the plain one beside it has to be turned as well, or
    // they cancel around the split.
    for mix in ["25", "50", "75"] {
        for hz in [40.0, 82.0, 98.0, 110.0, 131.0, 200.0, 300.0, 700.0, 1500.0, 3000.0, 5000.0] {
            let low = change::<LowEnd>(&[("mix", mix), ("sub", "Off"), ("harmonics", "1"), ("low_cut", "Off")], hz, 0.1);
            assert!(low.abs() < 0.1, "low end, {mix} %, {hz} Hz: {low}");
            let three = change::<Saturator>(&[("mix", mix), ("bands", "3 bands"), ("drive", "0"), ("auto", "Off")], hz, 0.001);
            assert!(three.abs() < 0.1, "saturator, {mix} %, {hz} Hz: {three}");
            // Without depth the cabinet is only its split and the echo off its back.
            let still = |mix: &str| change::<Rotor>(&[("mix", mix), ("speed", "Stop"), ("depth", "0"), ("spread", "0"), ("drive", "0")], hz, 0.001);
            assert!(still(mix) > still("100").min(0.0) - 2.6, "rotor, {mix} %, {hz} Hz: {} and {}", still(mix), still("100"));
        }
    }
}

#[test]
fn an_output_turns_all_of_the_sound() {
    for mix in ["0", "45", "100"] {
        let at = |out: &str| [change::<Saturator>(&[("mix", mix), ("output", out)], 300.0, 0.1), change::<LowEnd>(&[("mix", mix), ("output", out)], 300.0, 0.1), change::<Rotor>(&[("mix", mix), ("output", out), ("speed", "Stop")], 300.0, 0.1)];
        for (a, b) in at("0").into_iter().zip(at("-12")) { assert!((a - b - 12.0).abs() < 0.05, "{mix} %: {a} {b}"); }
    }
}

#[test]
fn switching_a_mode_does_not_click() {
    /// The largest step between two samples around a change, against the largest one before it.
    fn jump<E: Effect>(before: &[(&str, &str)], after: &[(&str, &str)]) -> f32 {
        let mut effect = made::<E>(RATE, before);
        let sound = tone(200.0, 0.4, 48_000);
        let steep = |v: &[f32]| v.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0f32, f32::max);
        let first = play(&mut effect, &both(sound[..24_000].to_vec()), None, 512).0;
        effect.set(&with::<E>(after), true);
        let then = play(&mut effect, &both(sound[24_000..].to_vec()), None, 512).0;
        let all: Vec<f32> = first[12_000..].iter().chain(&then[..6000]).copied().collect();
        steep(&all) / steep(&first[12_000..]).max(steep(&then[18_000..]))
    }
    for (name, factor) in [
        ("clip on", jump::<BusComp>(&[("threshold", "0"), ("makeup", "3")], &[("threshold", "0"), ("makeup", "3"), ("clip", "On")])),
        ("clip off", jump::<BusComp>(&[("threshold", "0"), ("clip", "On")], &[("threshold", "0")])),
        ("three bands", jump::<Saturator>(&[("drive", "12")], &[("drive", "12"), ("bands", "3 bands"), ("low_drive", "6")])),
        ("one band", jump::<Saturator>(&[("drive", "12"), ("bands", "3 bands")], &[("drive", "12")])),
        ("wide", jump::<Width>(&[("width", "100")], &[("width", "100"), ("size", "Wide")])),
    ] { assert!(factor < 1.25, "{name}: {factor}"); }
}

#[test]
fn a_number_typed_for_a_choice_is_the_nearest_one() {
    let typed = |id: &str, text: &str| { let k = bus_comp::SPEC.settings.iter().position(|s| s.id == id).unwrap(); (bus_comp::SPEC.parse)(k, text).map(|step| (bus_comp::SPEC.text)(k, step)) };
    for (id, text, wanted) in [("ratio", "2", "2:1"), ("ratio", "4", "4:1"), ("ratio", "12", "10:1"), ("attack", "5", "3"), ("attack", "30", "30"), ("attack", "0,1", "0.1"), ("release", "1", "1.2"), ("release", "auto", "Auto")] {
        assert_eq!(typed(id, text).as_deref(), Some(wanted), "{id} {text}");
    }
    let look = gate::SPEC.settings.iter().position(|s| s.id == "look").unwrap();
    assert_eq!([(gate::SPEC.parse)(look, "2"), (gate::SPEC.parse)(look, "5"), (gate::SPEC.parse)(look, "0"), (gate::SPEC.parse)(look, "x")], [Some(1), Some(2), Some(0), None]);
}

// ---- The saturator ---------------------------------------------------------------------------------------------------

/// What there is besides the harmonics of `hz`, from 20 Hz to 20 kHz, against the tone itself.
fn foreign(v: &[f32], hz: f64) -> f64 {
    let n = 1 << 15;
    let v = &v[v.len() - n..];
    let bin = f64::from(RATE) / n as f64;
    let first = level(v, hz);
    let mut worst = 0f64;
    // The tones that come back from above half the rate, folded.
    for k in 2..200u32 {
        let up = hz * f64::from(k);
        let folded = (up / f64::from(RATE)).rem_euclid(1.0);
        let folded = if folded > 0.5 { 1.0 - folded } else { folded } * f64::from(RATE);
        let near = (folded / hz - (folded / hz).round()).abs() * hz;
        if up > f64::from(RATE) / 2.0 && (20.0..20_000.0).contains(&folded) && near > 8.0 * bin { worst = worst.max(level(v, folded)); }
    }
    db(worst / first)
}

#[test]
fn the_saturator_leaves_little_that_does_not_belong() {
    for (character, most) in [("Soft", -80.0), ("Crisp", -65.0), ("Diode", -60.0), ("Fold", -60.0)] {
        let mut sat = made::<Saturator>(RATE, &[("drive", "24"), ("character", character)]);
        let (out, _) = play(&mut sat, &both(tone(4999.0, 0.5, 48_000)), None, 512);
        let worst = foreign(&out, 4999.0);
        assert!(worst < most, "{character}: {worst} dB");
    }
}

#[test]
fn even_harmonics_come_only_when_asked_for() {
    let second = |changes: &[(&str, &str)]| {
        let mut sat = made::<Saturator>(RATE, changes);
        let (out, _) = play(&mut sat, &both(tone(500.0, 0.25, 48_000)), None, 512);
        let v = &out[16_000..];
        assert!(v.iter().map(|v| f64::from(*v)).sum::<f64>().abs() / (v.len() as f64) < 1e-4, "nothing stands still in it");
        (db(level(v, 1000.0) / level(v, 500.0)), db(level(v, 1500.0) / level(v, 500.0)))
    };
    let (even, odd) = second(&[("drive", "12")]);
    assert!(even < -100.0 && odd > -40.0, "{even} {odd}");
    assert!(second(&[("drive", "12"), ("even", "100")]).0 > -30.0);
    assert!(second(&[("drive", "6"), ("character", "Diode")]).0 > -30.0);
}

#[test]
fn a_quiet_sound_stays_and_a_loud_one_keeps_its_loudness() {
    let through = |changes: &[(&str, &str)], hz: f64, gain: f32| {
        let mut sat = made::<Saturator>(RATE, changes);
        let (out, _) = play(&mut sat, &both(tone(hz, gain, 24_000)), None, 512);
        db(level(&out[8000..], hz) / f64::from(gain))
    };
    for hz in [30.0, 200.0, 1000.0, 3000.0, 10_000.0, 19_000.0] {
        let one = through(&[("drive", "0"), ("auto", "Off")], hz, 0.001);
        assert!(one.abs() < 0.75, "{hz} Hz: {one} dB");
        // Three bands add up to one, and a tilt undoes itself.
        let three = through(&[("drive", "0"), ("auto", "Off"), ("bands", "3 bands"), ("focus", "80")], hz, 0.001);
        assert!((three - one).abs() < 0.05, "{hz} Hz: {three} and {one} dB");
    }
    for drive in ["0", "12", "24", "36"] {
        for character in ["Soft", "Crisp", "Diode", "Fold"] {
            let mut sat = made::<Saturator>(RATE, &[("drive", drive), ("character", character)]);
            let sound = tone(300.0, 0.1259, 24_000);
            let (out, _) = play(&mut sat, &both(sound.clone()), None, 512);
            let louder = db(rms(&out[8000..]) / rms(&sound[8000..]));
            assert!(louder.abs() < 0.3, "{character} at {drive} dB: {louder}");
        }
    }
    // Three bands: each stays as loud as it came, whatever the others are driven with.
    for hz in [60.0, 1000.0, 8000.0] {
        let louder = through(&[("bands", "3 bands"), ("low_drive", "-12"), ("mid_drive", "6"), ("drive", "10")], hz, 0.1259);
        assert!(louder.abs() < 1.2, "{hz} Hz: {louder}");
    }
    // Dry, it is the sound itself, as late as it says.
    let mut sat = made::<Saturator>(RATE, &[("mix", "0"), ("drive", "20"), ("auto", "Off")]);
    let sound = noise(11, 0.5, 4800);
    let (out, _) = play(&mut sat, &both(sound.clone()), None, 512);
    let late = sat.latency() as usize;
    assert!(out[late..].iter().zip(&sound).all(|(y, x)| (y - x).abs() < 1e-6));
}

// ---- The low end -----------------------------------------------------------------------------------------------------

#[test]
fn the_octave_below_keeps_its_share_at_any_loudness() {
    let shares: Vec<(f64, f64, f64)> = [1.0, 0.1, 0.01].into_iter().map(|gain| {
        let mut low = made::<LowEnd>(RATE, &[("range", "100"), ("sub", "0"), ("harmonics", "50"), ("low_cut", "Off")]);
        let (out, _) = play(&mut low, &both(tone(50.0, gain, 96_000)), None, 512);
        let v = &out[48_000..];
        let at = |hz: f64| db(level(v, hz) / f64::from(gain));
        (at(25.0), at(12.5), at(150.0))
    }).collect();
    for (octave, two, harmonic) in &shares {
        assert!((octave + 3.4).abs() < 0.8, "{octave}");
        assert!(*two < -60.0 && *harmonic > -40.0, "{two} {harmonic}");
        assert!((octave - shares[0].0).abs() < 0.1 && (harmonic - shares[0].2).abs() < 0.1, "{shares:?}");
    }
}

#[test]
fn a_note_that_slides_has_one_octave_below_it() {
    // From 65 to 45 Hz in a second, then held.
    let mut turn = 0.0;
    let sound: Vec<f32> = (0..144_000).map(|n| { turn += (65.0 - 20.0 * (n as f64 / 48_000.0).min(1.0)) / 48_000.0; (0.5 * (TAU * turn).sin()) as f32 }).collect();
    let mut low = made::<LowEnd>(RATE, &[("sub", "0"), ("harmonics", "0"), ("low_cut", "Off")]);
    let (out, _) = play(&mut low, &both(sound), None, 512);
    let v = &out[72_000..];
    assert!(db(level(v, 22.5) / level(v, 45.0)) > -6.0);
    assert!(db(level(v, 11.25) / level(v, 45.0)) < -45.0);
}

#[test]
fn the_octave_below_brings_no_fifth_along() {
    for (hz, range) in [(27.5, "100"), (41.2, "100"), (41.2, "130"), (55.0, "160"), (98.0, "130")] {
        let mut low = made::<LowEnd>(RATE, &[("range", range), ("sub", "0"), ("harmonics", "0"), ("low_cut", "Off"), ("listen", "On")]);
        let (out, _) = play(&mut low, &both(tone(hz, 0.5, 144_000)), None, 512);
        let v = &out[72_000..];
        let (octave, fifth) = (db(level(v, hz / 2.0) / 0.5), db(level(v, hz * 1.5) / 0.5));
        assert!(octave > -7.0 && fifth < octave - 20.0, "{hz} Hz, range {range}: {octave} and {fifth}");
    }
}

#[test]
fn a_phone_tells_the_note_of_an_808() {
    let mut low = made::<LowEnd>(RATE, &[("range", "110"), ("sub", "Off"), ("harmonics", "80"), ("colour", "60")]);
    let (out, _) = play(&mut low, &both(tone(45.0, 0.5, 96_000)), None, 512);
    let heard = (6..=9).map(|n| level(&out[48_000..], 45.0 * f64::from(n)).powi(2)).sum::<f64>().sqrt();
    assert!(db(heard / 0.5) > -18.0, "{}", db(heard / 0.5));
}

#[test]
fn a_low_end_with_nothing_to_do_changes_nothing() {
    let sound = (noise(1, 0.5, 9600), noise(2, 0.5, 9600));
    let mut low = made::<LowEnd>(RATE, &[("sub", "Off"), ("harmonics", "0"), ("low_cut", "Off")]);
    let out = play(&mut low, &sound, None, 512);
    assert!(out.0.iter().zip(&sound.0).chain(out.1.iter().zip(&sound.1)).all(|(y, x)| (y - x).abs() < 1e-6));
    // Its own part alone, and the lows turned down with the highs as they are.
    let mut low = made::<LowEnd>(RATE, &[("listen", "On"), ("harmonics", "0"), ("low_cut", "Off")]);
    let (out, _) = play(&mut low, &both(tone(50.0, 0.5, 48_000)), None, 512);
    assert!(level(&out[24_000..], 50.0) < 0.05 * level(&out[24_000..], 25.0) + 0.02);
    let mut low = made::<LowEnd>(RATE, &[("sub", "Off"), ("harmonics", "0"), ("low_cut", "Off"), ("lows", "-24")]);
    let (out, _) = play(&mut low, &both(tone(50.0, 0.25, 48_000).iter().zip(tone(1000.0, 0.25, 48_000)).map(|(a, b)| a + b).collect()), None, 512);
    let v = &out[24_000..];
    assert!(db(level(v, 1000.0) / 0.25).abs() < 0.05 && db(level(v, 50.0) / 0.25) < -18.0);
}

// ---- The width -------------------------------------------------------------------------------------------------------

#[test]
fn widening_never_changes_the_sum() {
    let sound = (noise(21, 0.4, 24_000), noise(22, 0.4, 24_000));
    for changes in [&[("width", "150"), ("size", "Wide")][..], &[("width", "70")], &[("width", "0"), ("sides", "200")], &[("width", "100"), ("punch", "100")]] {
        let mut width = made::<Width>(RATE, changes);
        let (l, r) = play(&mut width, &sound, None, 512);
        assert!((0..l.len()).all(|n| (l[n] + r[n] - sound.0[n] - sound.1[n]).abs() < 1e-6));
    }
    // At nothing the sound is as it was.
    let mut width = made::<Width>(RATE, &[("width", "0"), ("mono_below", "Off")]);
    let out = play(&mut width, &sound, None, 512);
    assert!(out.0.iter().zip(&sound.0).all(|(y, x)| (y - x).abs() < 1e-6));
}

#[test]
fn wide_basses_go_to_the_middle() {
    let side = |below: &str, hz: f64| {
        let mut width = made::<Width>(RATE, &[("width", "0"), ("mono_below", below)]);
        let sound = tone(hz, 0.2, 48_000);
        let (l, r) = play(&mut width, &(sound.clone(), sound.iter().map(|v| -v).collect()), None, 512);
        db(rms(&l[24_000..].iter().zip(&r[24_000..]).map(|(a, b)| (a - b) / 2.0).collect::<Vec<_>>()) / rms(&sound))
    };
    assert!(side("300 Hz", 60.0) < -24.0 && side("300 Hz", 2000.0) > -0.3, "{} {}", side("300 Hz", 60.0), side("300 Hz", 2000.0));
    assert!(side("Off", 60.0).abs() < 0.01);
}

#[test]
fn a_mono_sound_gets_as_wide_as_asked() {
    let alike = |changes: &[(&str, &str)]| {
        let mut width = made::<Width>(RATE, &[&[("punch", "0"), ("mono_below", "80")], changes].concat());
        let (l, r) = play(&mut width, &both(noise(31, 0.4, 96_000)), None, 512);
        let sum = |a: &[f32], b: &[f32]| a[9600..].iter().zip(&b[9600..]).map(|(a, b)| f64::from(a * b)).sum::<f64>();
        sum(&l, &r) / (sum(&l, &l) * sum(&r, &r)).sqrt()
    };
    for (width, wanted) in [("0", 1.0), ("50", 0.6), ("70", 0.34), ("100", 0.0)] {
        let got = alike(&[("width", width)]);
        assert!((got - wanted).abs() < 0.06, "{width}: {got}");
    }
    // The lows stay in the middle.
    let mut width = made::<Width>(RATE, &[("width", "100"), ("mono_below", "300")]);
    let (l, r) = play(&mut width, &both(tone(50.0, 0.5, 24_000)), None, 512);
    assert!((9600..24_000).all(|n| (l[n] - r[n]).abs() < 0.04));
}

// ---- The rotor -------------------------------------------------------------------------------------------------------

/// Turns a second, by how often the loudness of a high tone comes and goes at one microphone, in parts of `each`.
fn turns(v: &[f32], each: usize) -> f64 {
    let loud: Vec<f64> = v.chunks(each).map(rms).collect();
    let middle = loud.iter().sum::<f64>() / loud.len() as f64;
    let ups = loud.windows(2).filter(|w| w[0] < middle && w[1] >= middle).count();
    ups as f64 / (v.len() as f64 / f64::from(RATE))
}

#[test]
fn the_horn_turns_at_its_speeds_and_takes_its_time() {
    let sound = both(tone(3000.0, 0.3, 480_000));
    let mut rotor = made::<Rotor>(RATE, &[("speed", "Fast"), ("drive", "0"), ("depth", "100")]);
    let (l, r) = play(&mut rotor, &sound, None, 512);
    assert!((turns(&l, 960) - 6.7).abs() < 0.3, "{}", turns(&l, 960));
    // The two microphones hear it at different times.
    let apart = l.iter().zip(&r).map(|(a, b)| f64::from((a - b).abs())).sum::<f64>() / l.len() as f64;
    assert!(apart > 0.02, "{apart}");
    // From fast to slow it needs a while.
    rotor.set(&with::<Rotor>(&[("speed", "Slow"), ("drive", "0"), ("depth", "100")]), true);
    let (l, _) = play(&mut rotor, &sound, None, 512);
    let (early, late) = (turns(&l[..24_000], 960), turns(&l[240_000..], 9600));
    assert!(early > 3.0 && (late - 0.8).abs() < 0.25, "{early} {late}");
    // Stopped, it is a cabinet that stands still.
    rotor.set(&with::<Rotor>(&[("speed", "Stop"), ("weight", "0")]), true);
    let (l, _) = play(&mut rotor, &sound, None, 512);
    let loud: Vec<f64> = l[240_000..].chunks(480).map(rms).collect();
    assert!(loud.iter().all(|v| (v / loud[0] - 1.0).abs() < 1e-3));
}

#[test]
fn the_rotor_can_be_left_out() {
    let sound = (noise(41, 0.3, 9600), noise(42, 0.3, 9600));
    let mut rotor = made::<Rotor>(RATE, &[("mix", "0")]);
    let out = play(&mut rotor, &sound, None, 512);
    assert!(out.0.iter().zip(&sound.0).all(|(y, x)| (y - x).abs() < 1e-6));
}

// ---- As a plug-in ----------------------------------------------------------------------------------------------------

/// The rate a plug-in starts at reaches its sound, and what it is late by reaches the host.
#[test]
fn oversampling_is_flat_and_late_by_what_it_says() {
    let mut over = filter::Oversampler::default();
    let out: Vec<f64> = (0..200).map(|n| over.run(if n == 40 { 1.0 } else { 0.0 }, |x| x)).collect();
    let peak = out.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0;
    assert_eq!(peak, 40 + filter::LATE);
    for hz in [100.0, 5000.0, 15_000.0, 19_500.0] {
        let mut over = filter::Oversampler::default();
        let v: Vec<f32> = tone(hz, 0.5, 9600).into_iter().map(|x| over.run(f64::from(x), |x| x) as f32).collect();
        let off = db(level(&v[1000..], hz) / 0.5);
        assert!(off.abs() < 0.05, "{hz} Hz: {off} dB");
    }
}

// ---- Their pictures --------------------------------------------------------------------------------------------------

/// Draws the windows as the plug-in picker shows them (`crates/os-app/assets/plugin-picker`), with a sound going through:
/// `OS_SHOT_DIR=<folder> cargo test -p aquila-fx pictures -- --ignored`.
#[test]
#[ignore = "writes the picker's pictures"]
fn pictures() {
    /// A beat: a kick on each quarter, a snare on every other, a hat between them, at 120 a minute.
    fn beat() -> Vec<f32> {
        let hiss = noise(77, 1.0, 192_000);
        (0..192_000).map(|n| {
            let ring = |every: usize, off: usize, long: f64| { let k = (n + every - off) % every; (-(k as f64) / (long * 48.0)).exp() };
            let at = (n % 24_000) as f64 / 48_000.0;
            let kick = ring(24_000, 0, 110.0) * (TAU * (52.0 * at + 6.0 * (1.0 - (-at * 45.0).exp()))).sin();
            let snare = ring(48_000, 24_000, 70.0) * (0.7 * f64::from(hiss[n]) + 0.4 * (TAU * 185.0 * at).sin());
            let hat = 0.12 * ring(12_000, 6000, 22.0) * f64::from(hiss[(n * 7) % 192_000]);
            (0.75 * kick + 0.5 * snare + hat + 0.004 * f64::from(hiss[n])) as f32
        }).collect()
    }
    fn draw<E: Effect>(file: &str, changes: &[(&str, &str)], sound: &[f32]) {
        let Some(dir) = std::env::var_os("OS_SHOT_DIR") else { return };
        let window = E::Window::default();
        let mut effect = made::<E>(RATE, changes);
        for chunk in sound.chunks(480) {
            let (mut l, mut r) = both(chunk.to_vec());
            effect.process(&mut l, &mut r, None, Some(&window));
        }
        let (w, h) = E::SPEC.size;
        let mut canvas = Canvas::new(w, h, 1.0).unwrap();
        window.render(&mut canvas, &Steps(E::SPEC, with::<E>(changes)), &ViewState::default(), "").unwrap();
        canvas.pixmap.save_png(std::path::Path::new(&dir).join(file)).unwrap();
    }
    let beat = beat();
    draw::<Gate>("gate.png", &[("threshold", "-24"), ("release", "60 ms"), ("hold", "20 ms")], &beat[..180_000]);
    draw::<BusComp>("bus_comp.png", &[("threshold", "-22"), ("ratio", "4:1"), ("makeup", "3")], &beat[..180_000]);
    draw::<Saturator>("saturator.png", &[("drive", "14"), ("even", "35")], &tone(110.0, 0.5, 48_000));
    let note: Vec<f32> = tone(52.0, 0.6, 48_000).iter().zip(tone(104.0, 0.12, 48_000)).map(|(a, b)| a + b).collect();
    draw::<LowEnd>("low_end.png", &[("sub", "-3"), ("harmonics", "60")], &note);
    let chord: Vec<f32> = [220.0, 277.2, 329.6, 415.3, 660.0, 831.0].iter().fold(vec![0.0; 48_000], |sum, hz| sum.iter().zip(tone(*hz, 0.13, 48_000)).map(|(a, b)| a + b).collect());
    draw::<Width>("width.png", &[("width", "85")], &chord);
    draw::<Rotor>("rotor.png", &[("speed", "Fast")], &chord[..30_400]);
}

/// How much of one core each effect takes for a stereo track at 48 kHz: `cargo test -p aquila-fx load -- --ignored
/// --nocapture`, optimized.
#[test]
#[ignore = "measures"]
fn load() {
    fn of<E: Effect>(changes: &[(&str, &str)]) {
        let mut effect = made::<E>(RATE, changes);
        let input = (noise(1, 0.5, 480_000), noise(2, 0.5, 480_000));
        play(&mut effect, &input, None, 512);
        let started = std::time::Instant::now();
        play(&mut effect, &input, None, 512);
        println!("{:<14} {:5.2} %  {changes:?}", E::SPEC.name, started.elapsed().as_secs_f64() * 10.0);
    }
    of::<Gate>(&[("low_cut", "100 Hz"), ("high_cut", "5 kHz")]);
    of::<BusComp>(&[("clip", "On")]);
    of::<Saturator>(&[]);
    of::<Saturator>(&[("character", "Fold"), ("even", "50")]);
    of::<Saturator>(&[("bands", "3 bands"), ("even", "50")]);
    of::<LowEnd>(&[]);
    of::<Width>(&[]);
    of::<Rotor>(&[("speed", "Fast")]);
}
