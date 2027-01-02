// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! For the tests of the kit's instruments: play one with some settings changed, and ask how it sounds.

use super::Instrument;
use crate::audit::{self, Stereo};
use crate::bench::{chord, render_instrument};

pub const RATE: f32 = 48_000.0;

/// The opening settings with these changed, each as its text.
pub fn steps<I: Instrument>(changes: &[(&str, &str)]) -> Vec<i32> {
    let mut all: Vec<i32> = I::PARAMS.iter().map(|p| p.start).collect();
    for (id, text) in changes {
        let k = I::PARAMS.iter().position(|p| p.id == *id).unwrap_or_else(|| panic!("no setting {id}"));
        all[k] = I::PARAMS[k].parse(text).unwrap_or_else(|| panic!("{id} cannot be {text}"));
    }
    all
}

/// The keys go down together and come up after `hold` seconds.
pub fn play<I: Instrument>(changes: &[(&str, &str)], keys: &[u8], velocity: f32, hold: f32, seconds: f32) -> Stereo {
    render_instrument::<super::Kit<I>>(RATE, I::PARAMS, &steps::<I>(changes), (seconds * RATE) as usize, 256, &chord(keys, velocity, 0, (hold * RATE) as usize))
}

/// The left side between two moments.
pub fn part(v: &Stereo, from: f32, to: f32) -> &[f32] {
    &v.l[(from * RATE) as usize..((to * RATE) as usize).min(v.l.len())]
}

/// What lies between two pitches, in dB.
pub fn band(v: &[f32], from: f64, to: f64) -> f64 {
    let bins = audit::spectrum(v);
    let each = f64::from(RATE) / (2.0 * bins.len() as f64);
    audit::db(bins.iter().enumerate().filter(|(k, _)| (from..to).contains(&(*k as f64 * each))).map(|(_, a)| a * a).sum::<f64>().sqrt())
}

/// How strong one partial is, in dB.
pub fn partial(v: &[f32], hz: f64) -> f64 {
    audit::db(audit::level_at(v, hz, RATE))
}

pub fn loud(v: &[f32]) -> f64 {
    audit::db(audit::rms(v))
}

/// How loud it is to the ear, in dB: what lies low counts less, what lies high a little more (ITU-R BS.1770).
pub fn heard(v: &[f32]) -> f64 {
    let bins = audit::spectrum(v);
    let each = RATE / (2.0 * bins.len() as f32);
    audit::db(bins.iter().enumerate().map(|(k, a)| a * a * f64::from(super::clouds::ear(k as f32 * each))).sum::<f64>().sqrt())
}
