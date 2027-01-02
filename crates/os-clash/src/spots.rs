// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! Clashes at about the same pitch, put together: a kick and a bass that meet fourteen times at 60 Hz are one problem to
//! whoever listens, and one thing to put right.

use crate::filter::BandPass;
use crate::find::{ear, Clash};

/// Two clashes whose middles are nearer than this, in octaves, belong together.
const NEAR: f32 = 0.35;
/// What is weaker to the ear than this part of the worst is left out.
const FAINT: f32 = 0.02;
/// Moments closer than this, in seconds, are one.
const JOINED: f64 = 0.06;
/// How long what is heard takes to come and go, in seconds.
const FADE: f64 = 0.012;

/// One problem between two tracks: a band, and every moment in which they fight for it.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub low_hz: f32,
    pub high_hz: f32,
    /// As [`Clash::much`], of all its moments.
    pub much: f32,
    /// From when to when, in seconds, in order and apart from each other.
    pub times: Vec<(f64, f64)>,
}

impl Spot {
    pub fn center_hz(&self) -> f32 { (self.low_hz * self.high_hz).sqrt() }
    /// How wide it is, in octaves.
    pub fn octaves(&self) -> f32 { (self.high_hz / self.low_hz).log2() }
    /// How strong it is to the ear.
    pub fn heard(&self) -> f32 { self.much * ear(self.center_hz()) }
}

/// The problems behind a list of clashes, the worst first.
pub fn spots(clashes: &[Clash]) -> Vec<Spot> {
    let mut out: Vec<Spot> = Vec::new();
    for c in clashes {
        let hz = c.center_hz();
        match out.iter_mut().find(|s| (s.center_hz() / hz).log2().abs() < NEAR) {
            Some(s) => {
                s.much += c.much;
                s.times.push((c.from, c.to));
                // It grows with what joins it, by a quarter of an octave at most on either side.
                let (low, high) = (s.low_hz.min(c.low_hz), s.high_hz.max(c.high_hz));
                if (high / low).log2() <= 0.85 { (s.low_hz, s.high_hz) = (low, high); }
            }
            None => out.push(Spot { low_hz: c.low_hz, high_hz: c.high_hz, much: c.much, times: vec![(c.from, c.to)] }),
        }
    }
    for s in &mut out {
        s.times.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut joined: Vec<(f64, f64)> = Vec::with_capacity(s.times.len());
        for t in &s.times {
            match joined.last_mut() {
                Some(last) if t.0 - last.1 < JOINED => last.1 = last.1.max(t.1),
                _ => joined.push(*t),
            }
        }
        s.times = joined;
    }
    out.sort_by(|a, b| b.heard().total_cmp(&a.heard()));
    let worst = out.first().map_or(0.0, Spot::heard);
    out.retain(|s| s.heard() >= FAINT * worst);
    out
}

/// Only the band of a problem, and only while it lasts: what is heard of both tracks there. The rest is silence, so that one
/// hears when it happens.
pub fn listen(a: &[f32], b: &[f32], spot: &Spot, rate: u32) -> Vec<f32> {
    let len = a.len().min(b.len());
    let rate_f = f64::from(rate);
    let mut band = BandPass::new(rate_f, f64::from(spot.low_hz), f64::from(spot.high_hz), 2);
    let mut out: Vec<f32> = (0..len).map(|i| { let x = a[i] + b[i]; band.process(if x.is_finite() { x } else { 0.0 }) }).collect();
    let mut gate = vec![0.0f32; len];
    for (from, to) in &spot.times {
        let (from, to) = (from - FADE, to + 2.0 * FADE);
        let first = ((from * rate_f).max(0.0)) as usize;
        for (i, g) in gate.iter_mut().enumerate().take(((to * rate_f) as usize).min(len)).skip(first) {
            let t = i as f64 / rate_f;
            let much = ((t - from) / FADE).min((to - t) / (2.0 * FADE)).clamp(0.0, 1.0) as f32;
            *g = g.max(much * much * (3.0 - 2.0 * much));
        }
    }
    for (x, g) in out.iter_mut().zip(&gate) { *x *= g; }
    out
}

/// How strong a track is in the band of a problem while it lasts, in dBFS (a full-scale sine is -3).
pub fn level(audio: &[f32], spot: &Spot, rate: u32) -> f32 {
    let quiet = vec![0.0; audio.len()];
    let heard = listen(audio, &quiet, spot, rate);
    let long: f64 = spot.times.iter().map(|t| t.1 - t.0).sum::<f64>() * f64::from(rate);
    let power = heard.iter().map(|x| f64::from(x * x)).sum::<f64>() / long.max(1.0);
    (10.0 * power.max(1e-12).log10()) as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{find, weigh, Spectra};
    use std::f32::consts::TAU;

    const RATE: u32 = 48_000;

    fn notes(hz: f32, times: &[(f64, f64)], loud: f32, seconds: f64) -> Vec<f32> {
        (0..(seconds * f64::from(RATE)) as usize).map(|i| {
            let t = i as f64 / f64::from(RATE);
            let much = times.iter().map(|(a, b)| (((t - a) / 0.01).min((b - t) / 0.03)).clamp(0.0, 1.0)).fold(0.0, f64::max) as f32;
            loud * much * (TAU * hz * t as f32).sin()
        }).collect()
    }

    #[test]
    fn a_beat_of_kicks_on_a_bass_is_one_problem() {
        let beats: Vec<(f64, f64)> = (0..8).map(|k| (0.5 * k as f64, 0.5 * k as f64 + 0.3)).collect();
        let (kick, bass) = (notes(60.0, &beats, 0.5, 4.0), notes(62.0, &[(0.0, 4.0)], 0.4, 4.0));
        let found = spots(&find(&kick, &bass, RATE));
        assert_eq!(found.len(), 1, "{found:?}");
        let s = &found[0];
        assert!((s.center_hz() / 61.0).log2().abs() < 0.2 && s.times.len() == 8, "{s:?}");
        for (t, (a, b)) in s.times.iter().zip(&beats) { assert!((t.0 - a).abs() < 0.03 && (t.1 - b).abs() < 0.06, "{t:?} for {a} {b}"); }
    }

    #[test]
    fn two_bands_are_two_problems_and_the_ear_decides_which_is_worse() {
        let all = [(0.0, 2.0)];
        let low = |hz| notes(hz, &all, 0.20, 2.0);
        let high = |hz| notes(hz, &all, 0.12, 2.0);
        let mix = |x: Vec<f32>, y: Vec<f32>| -> Vec<f32> { x.iter().zip(&y).map(|(a, b)| a + b).collect() };
        let (a, b) = (mix(low(55.0), high(1_500.0)), mix(low(57.0), high(1_540.0)));
        let found = spots(&find(&a, &b, RATE));
        assert_eq!(found.len(), 2, "{found:?}");
        // The low one has more power, but the other one is what one hears.
        assert!(found[0].center_hz() > 1_000.0 && found[0].much < found[1].much, "{found:?}");
    }

    #[test]
    fn what_is_heard_is_that_band_at_those_times() {
        let times = [(0.5, 0.8), (1.5, 1.8)];
        let a: Vec<f32> = notes(200.0, &times, 0.3, 2.5).iter().zip(notes(3_000.0, &[(0.0, 2.5)], 0.3, 2.5)).map(|(x, y)| x + y).collect();
        let b = notes(205.0, &times, 0.3, 2.5);
        let found = spots(&find(&a, &b, RATE));
        assert_eq!(found.len(), 1, "{found:?}");
        let heard = listen(&a, &b, &found[0], RATE);
        let rms = |from: f64, to: f64| { let v = &heard[(from * 48_000.0) as usize..(to * 48_000.0) as usize]; (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt() };
        assert!(rms(0.55, 0.75) > 0.15 && rms(1.55, 1.75) > 0.15, "{} {}", rms(0.55, 0.75), rms(1.55, 1.75));
        // Between them it is silent, and the high note that only one of them plays is not there.
        assert!(rms(0.95, 1.4) < 1e-4 && rms(2.0, 2.4) < 1e-4, "{} {}", rms(0.95, 1.4), rms(2.0, 2.4));
        assert!((level(&b, &found[0], RATE) + 13.5).abs() < 1.5, "{}", level(&b, &found[0], RATE));
    }

    #[test]
    fn the_worst_pair_of_a_song_is_found_without_looking_closely() {
        let beats: Vec<(f64, f64)> = (0..8).map(|k| (0.5 * k as f64, 0.5 * k as f64 + 0.3)).collect();
        let tracks = [notes(60.0, &beats, 0.5, 4.0), notes(61.0, &[(0.0, 4.0)], 0.4, 4.0), notes(440.0, &[(0.0, 4.0)], 0.2, 4.0), notes(3_000.0, &[(0.0, 4.0)], 0.2, 4.0)];
        let seen: Vec<Spectra> = tracks.iter().map(|t| Spectra::of(t, RATE).unwrap()).collect();
        let mut pairs: Vec<(f32, usize, usize)> = (0..4).flat_map(|i| (i + 1..4).map(move |j| (i, j))).map(|(i, j)| (weigh(&seen[i], &seen[j]), i, j)).collect();
        pairs.sort_by(|a, b| b.0.total_cmp(&a.0));
        assert_eq!((pairs[0].1, pairs[0].2), (0, 1), "{pairs:?}");
        assert!(pairs[1].0 < 0.01 * pairs[0].0, "{pairs:?}");
        // Tracks of another length or rate are not compared.
        assert_eq!(weigh(&seen[0], &Spectra::of(&tracks[1][..1_000], RATE).unwrap()), 0.0);
    }
}
