// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How an instrument of the kit sounds, in numbers: for some keys, the strength of each partial, how the note falls, and
//! how bright it is. `cargo run -p aq-suite --example partials -- upright [velocity] [id=text ...]`

use aq_suite::audit::{db, rms, spectrum, Stereo};
use aq_suite::kit::proof::{part, play, RATE};
use aq_suite::kit::Instrument;

fn look<I: Instrument>(velocity: f32, changes: &[(&str, &str)], keys: &[u8]) {
    for &key in keys {
        let v: Stereo = play::<I>(changes, &[key], velocity, 3.0, 4.0);
        let hz = 440.0 * ((f64::from(key) - 69.0) / 12.0).exp2();
        let w = part(&v, 0.03, 0.43);
        let s = spectrum(w);
        let each = f64::from(RATE) / (2.0 * s.len() as f64);
        // The strongest line near each partial: stiff strings have theirs a little higher.
        let near = |n: usize| {
            let (a, b) = (hz * (n as f64 - 0.35), hz * (n as f64 + 0.45));
            s.iter().enumerate().filter(|(k, _)| (a..b).contains(&(*k as f64 * each))).map(|(_, x)| *x).fold(0.0, f64::max)
        };
        let all: Vec<f64> = (1..=24).map(near).collect();
        let top = all.iter().cloned().fold(1e-12, f64::max);
        let (sum, weighed) = s.iter().enumerate().fold((0.0, 0.0), |(a, b), (k, x)| (a + x, b + x * k as f64 * each));
        let at = |t: f32| db(rms(part(&v, t, t + 0.1)));
        println!(
            "{key:3} {hz:6.0} Hz  loud {:5.1}  centre {:5.0} Hz  falls {:.0} {:.0} {:.0} {:.0} off {:.0} | {}",
            at(0.0), weighed / sum, at(0.0) - at(0.25), at(0.0) - at(0.5), at(0.0) - at(1.0), at(0.0) - at(2.5), at(0.0) - at(3.3),
            all.iter().map(|x| format!("{:.0}", db(x / top))).collect::<Vec<_>>().join(" ")
        );
    }
}

/// How even the keyboard is: the loudest tenth of a second of each key.
fn even<I: Instrument>(velocity: f32, changes: &[(&str, &str)], from: u8, to: u8) {
    let all: Vec<(f64, u8)> = (from..=to).map(|key| {
        let v = play::<I>(changes, &[key], velocity, 0.3, 0.35);
        let both = Stereo { l: v.l.iter().zip(&v.r).map(|(l, r)| ((l * l + r * r) / 2.0).sqrt()).collect(), r: Vec::new() };
        ((0..5).map(|k| db(rms(part(&both, 0.05 * k as f32, 0.05 * k as f32 + 0.1)))).fold(-200.0, f64::max), key)
    }).collect();
    println!("{}", all.iter().map(|x| format!("{:.0}", x.0)).collect::<Vec<_>>().join(" "));
    let (low, high) = all.iter().fold((all[0], all[0]), |(l, h), x| (if x.0 < l.0 { *x } else { l }, if x.0 > h.0 { *x } else { h }));
    println!("keys {from} to {to}: {:.1} dB in the middle, from {:.1} (key {}) to {:.1} (key {})", all.iter().map(|x| x.0).sum::<f64>() / all.len() as f64, low.0, low.1, high.0, high.1);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let velocity = args.iter().filter_map(|a| a.parse().ok()).next().unwrap_or(0.8);
    let changes: Vec<(&str, &str)> = args.iter().filter_map(|a| a.split_once('=')).collect();
    macro_rules! of { ($($name:literal $module:ident $($key:literal)*),* $(,)?) => { match args.first().map(String::as_str) {
        $(Some($name) => {
            let keys = [$($key),*];
            look::<aq_suite::plugins::$module::Sound>(velocity, &changes, &keys);
            even::<aq_suite::plugins::$module::Sound>(velocity, &changes, keys[0], keys[keys.len() - 1]);
        })*
        _ => eprintln!("one of: {}", [$($name),*].join(", ")),
    } } }
    of! { "upright" aq_upright 24 36 48 60 72 84 96, "electric-piano" aq_electric_piano 28 40 52 64 76 88,
        "toy-keys" aq_toy_keys 48 60 72 84 96,
        "acoustic-bass" aq_acoustic_bass 28 36 43 52 64,
        "acoustic-guitar" aq_acoustic_guitar 40 50 59 64 76,
        "electric-guitar" aq_electric_guitar 40 50 59 64 76 }
}
