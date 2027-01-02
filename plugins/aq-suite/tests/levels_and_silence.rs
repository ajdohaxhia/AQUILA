// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What is heard first of an AQ instrument, for every factory preset at 48 kHz: it is silent without notes and falls
//! silent after them, no instrument or preset jumps out of the others, a full chord stays below full scale, and nothing
//! pushes the speakers off their centre.
//!
//! The gates play each instrument by itself and let +18 dBFS through; these look at the suite from outside.
use aq_suite::audit::{db, Stereo};
use aq_suite::bench::{chord, render_instrument};
use aq_suite::runtime::AqInstrumentPlugin;

const S: usize = 48_000;
/// The loudest 100 ms of one note at velocity 0.8: where AQUILA's ML instruments stand, which a song mixes with these
/// (ML Analog, Keys, Organ, Pluck, Mallet and Drum Synth: -21 to -26 dB, and -1 to -6 dBFS at most with a full chord).
const TARGET: f64 = -23.0;
/// How far an instrument's middle preset, and any one preset, may be from it.
const INSTRUMENT: f64 = 3.0;
const PRESET: f64 = 7.0;

fn loudest(v: &Stereo) -> f64 {
    let e: Vec<f64> = v.l.iter().zip(&v.r).map(|(l, r)| (f64::from(*l).powi(2) + f64::from(*r).powi(2)) / 2.0).collect();
    db(e.windows(S / 10).step_by(S / 100).map(|w| w.iter().sum::<f64>() / w.len() as f64).fold(0.0, f64::max).sqrt())
}

fn peak(v: &[f32]) -> f64 {
    db(f64::from(v.iter().fold(0f32, |a, x| a.max(x.abs()))))
}

fn check<P: AqInstrumentPlugin>(keys: &[u8]) {
    let play = |steps: &[i32], seconds: f32, notes: &[u8], velocity: f32| {
        render_instrument::<P::Dsp>(S as f32, P::SPEC.params, steps, (seconds * S as f32) as usize, 512, &chord(notes, velocity, 0, S * 3 / 2))
    };
    let (mut wrong, mut levels) = (Vec::new(), Vec::new());
    for p in aq_suite::presets::resolve(P::SPEC.def, P::PRESETS) {
        let mut say = |what: String| wrong.push(format!("{}: {what}", p.name));
        let idle = play(&p.steps, 1.0, &[], 0.0);
        if peak(&idle.l).max(peak(&idle.r)) > -100.0 { say(format!("{:.1} dBFS without a note", peak(&idle.l))); }
        let one = play(&p.steps, 7.5, &keys[..1], 0.8);
        // A tail may be long, but it goes: what stays the same for three seconds is noise.
        let (early, late) = (peak(&one.l[4 * S..S * 9 / 2]), peak(&one.l[7 * S..]));
        if late > -70.0 && late > early - 6.0 { say(format!("{late:.1} dBFS six seconds after the key is up, {early:.1} before")); }
        let held = &one.l[S / 2..S * 3 / 2];
        // Weighed so that the last half wave of a low note doesn't count as an offset.
        let weigh = |i: usize| 1.0 - (std::f64::consts::TAU * (i as f64 + 0.5) / S as f64).cos();
        let middle = db((held.iter().enumerate().map(|(i, v)| f64::from(*v) * weigh(i)).sum::<f64>() / held.len() as f64).abs());
        if middle > -60.0 { say(format!("off centre by {middle:.1} dB")); }
        let full = play(&p.steps, 1.5, keys, 1.0);
        let top = peak(&full.l).max(peak(&full.r));
        if top > -1.0 { say(format!("{top:+.1} dBFS with {} notes", keys.len())); }
        levels.push((loudest(&one), p.name.clone()));
    }
    levels.sort_by(|a, b| a.0.total_cmp(&b.0));
    let middle = levels[levels.len() / 2].0;
    if (middle - TARGET).abs() > INSTRUMENT { wrong.push(format!("the instrument: {middle:.1} dB, {TARGET} wanted")); }
    for (level, name) in &levels {
        if (level - TARGET).abs() > PRESET { wrong.push(format!("{name}: {level:.1} dB for one note, {TARGET} wanted")); }
    }
    println!("{}: one note {:.1} .. {middle:.1} .. {:.1} dB", P::SPEC.name, levels[0].0, levels[levels.len() - 1].0);
    if std::env::var_os("AQ_LEVELS").is_some() {
        levels.iter().for_each(|(level, name)| println!("\t{}\t{name}\t{level:.1}", P::SPEC.name));
    }
    assert!(wrong.is_empty(), "{}, {} things:\n{}", P::SPEC.name, wrong.len(), wrong.join("\n"));
}

macro_rules! instruments {
    ($($name:ident $keys:expr),* $(,)?) => {
        $( #[test] fn $name() { check::<aq_suite::plugins::$name::Plugin>(&$keys); } )*
        /// A new instrument has to be added here.
        #[test]
        fn every_active_instrument_is_looked_at() {
            let here = [$(stringify!($name)),*];
            for (slug, kind) in aq_suite::registry::active() {
                assert!(kind != "instrument" || here.contains(&slug.replace('-', "_").as_str()), "{slug}");
            }
        }
    };
}

const CHORD: [u8; 5] = [60, 64, 67, 72, 48];
instruments! {
    aq_upright CHORD, aq_electric_piano CHORD, aq_toy_keys CHORD, aq_acoustic_bass [36], aq_acoustic_guitar CHORD, aq_electric_guitar CHORD,
    aq_grand_piano CHORD, aq_studio_drums [36, 38, 42, 49, 45], aq_electric_bass [36], aq_strings CHORD, aq_workstation CHORD,
    aq_mello CHORD, aq_wavetable CHORD, aq_poly_analog CHORD, aq_club_synth CHORD, aq_sub_bass [36], aq_lo_fi_keys CHORD,
    aq_chord_synth [60],
    aq_orchestral_perc CHORD, aq_percussion CHORD, aq_brass CHORD, aq_reed CHORD, aq_world_winds CHORD, aq_world_plucks CHORD,
    aq_choir CHORD, aq_bowed CHORD, aq_modular CHORD, aq_supersaw CHORD, aq_atmos CHORD, aq_pad_machine CHORD, aq_fm_lab CHORD,
    aq_granular CHORD, aq_additive CHORD, aq_acid_bass CHORD,
}
