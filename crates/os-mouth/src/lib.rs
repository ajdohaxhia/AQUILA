// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! Mouth drums: beatbox turns into a drum track.
//!
//! [`hear`] listens to a recording and returns the attacks it hears as [`Hit`]s, each with its kind (Kick for "p/b",
//! Snare for "k/ts", Hat for "tss", Open for "tsss"), its time in seconds, how loud it was and how sure the engine is.
//! Attacks are located to about a millisecond. A [`Mouth`] can first be taught the voice of the person using it:
//! three examples per sound are enough ([`Mouth::teach`]), and then it knows that person's "p" from their "k" better
//! than the built-in voices do. [`grid`] places the hits on a swung grid by tempo and steps per beat. [`Look`]
//! describes a drum sample in 24 numbers and [`like`] ranks a library by how alike the samples sound, so the right
//! kick can be found among a couple of hundred.
//!
//! The engine is pure Rust with no dependencies, no `unsafe`, no files, no network and no audio device. Everything is
//! deterministic: the same samples give the same hits. Any length of audio is accepted, at any valid rate (44.1, 48,
//! 96 and 192 kHz are all checked), and empty or silent input simply gives no hits.
//!
//! # How it listens
//!
//! 1. **Attacks.** Short-time RMS of the 3 ms after a point over the 8 ms before it, against the room's own floor; the
//!    strongest frame of each jump is refined to the millisecond on a 1.5 ms envelope. A guard rejects sounds whose
//!    attack takes longer than 12.5 ms to reach its peak and sounds still sounding 120 ms later, which is what speech
//!    vowels look like and what a mouth drum does not (Bello et al., "A tutorial on onset detection in music
//!    signals", IEEE Trans. Speech Audio Process. 13(5), 2005; Dixon, "Onset Detection Revisited", DAFx 2006).
//! 2. **Description.** Seven band shares, centroid, flatness, pitch and pitch strength, decay time, tail, crest,
//!    zero-crossing rate and a noise-compensated flatness of the low mids (see the `features` module).
//! 3. **Class.** Weighted normalized distance to four prototypes, built in or learned from examples (see the
//!    `classify` module). A tonal mid burst with nothing above 4.5 kHz is a vowel, not a drum, and is left out.
//! 4. **Grid.** Nearest swung step (see [`grid`]).
//!
//! The tempo passed to [`hear`] is a gentle help: a hit within 4 ms of a sixteenth-note grid is placed on that grid
//! (which moves it by at most 4 ms, well inside the 10 ms promise) and every hit near the grid becomes a little surer.
//! Without a tempo nothing is moved.

#![forbid(unsafe_code)]

mod classify;
mod detect;
mod features;
mod fft;
mod grid;
mod look;
pub mod synth;

pub use grid::{Step, grid, step_time};
pub use look::{LOOK_LEN, Look, like, similarity};
use classify::Prototype;

/// The four mouth sounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// "p/b": a low thump with a falling pitch, a bass drum.
    Kick,
    /// "k/ts": a short tonal body with a burst of mid noise, a snare.
    Snare,
    /// "tss": sharp high noise that stops quickly, a closed hi-hat.
    Hat,
    /// "tsss": the same high noise, ringing on, an open hi-hat.
    Open,
}

impl Kind {
    /// All four, in the order the prototypes are kept.
    pub const ALL: [Kind; 4] = [Kind::Kick, Kind::Snare, Kind::Hat, Kind::Open];

    /// Index into [`Kind::ALL`].
    pub fn index(self) -> usize {
        match self {
            Kind::Kick => 0,
            Kind::Snare => 1,
            Kind::Hat => 2,
            Kind::Open => 3,
        }
    }

    /// A simple English name: "kick", "snare", "hat", "open".
    pub fn name(self) -> &'static str {
        match self {
            Kind::Kick => "kick",
            Kind::Snare => "snare",
            Kind::Hat => "hat",
            Kind::Open => "open",
        }
    }
}

/// A mouth drum as heard.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    /// When the attack starts, in seconds from the beginning of the audio.
    pub at: f64,
    /// Which of the four sounds it is.
    pub kind: Kind,
    /// Peak amplitude of the first 80 ms, 0..=1 (1 is full scale).
    pub loud: f32,
    /// How sure the engine is of the kind, 0..=1.
    pub sure: f32,
}

/// A mouth that knows some voices. Keep one for the person using the app: teach it once with three examples per
/// sound, then call [`Mouth::hear`]. A fresh `Mouth` (or [`hear`]) uses the built-in voices.
#[derive(Debug, Clone)]
pub struct Mouth {
    rate: f64,
    voices: [Option<Prototype>; 4],
    /// A taught voice that itself looks like a held vowel is allowed to match such sounds (the user's snare may be
    /// tonal); the built-in voices are not.
    exempt: [bool; 4],
}

impl Default for Mouth {
    fn default() -> Self {
        Mouth::new(48_000.0)
    }
}

impl Mouth {
    /// A mouth whose examples will be recorded at `rate` Hz (an invalid rate falls back to 48 kHz).
    pub fn new(rate: f64) -> Self {
        Mouth {
            rate: if rate.is_finite() && rate > 0.0 { rate } else { 48_000.0 },
            voices: [None; 4],
            exempt: [false; 4],
        }
    }

    /// The rate examples are expected at.
    pub fn rate(&self) -> f64 {
        self.rate
    }

    /// Learn one kind from 1 to 3 examples of the user's own sound (three is the intended dose). Each example is a
    /// short recording of one hit, at the rate the mouth was made with, with or without silence before it. Returns how
    /// many examples were usable; an empty or silent example is skipped. Calling it with no usable example forgets
    /// that kind and goes back to the built-in voice.
    ///
    /// Examples may be `&[Vec<f32>]` or `&[&[f32]]`: anything that borrows as a slice of samples works.
    ///
    /// Only three examples are asked for, so the learned voice is kept from being overconfident: its centre is three
    /// quarters the examples mean and one quarter the built-in voice of that kind, and its spread never drops below a
    /// floor wider than the built-in floor. Three clean examples therefore still know that sound in a room with noise
    /// (see [`classify::regularize`]).
    pub fn teach<T: AsRef<[f32]>>(&mut self, kind: Kind, examples: &[T]) -> usize {
        let idx = kind.index();
        let rate = self.rate;
        let mut zs: Vec<[f32; 16]> = Vec::new();
        let mut tonal = false;
        for ex in examples {
            let raw = ex.as_ref();
            let min_len = (rate * 0.030) as usize;
            if raw.len() < min_len.max(8) {
                continue;
            }
            let x: Vec<f32> = raw.iter().map(|&v| if v.is_finite() { v } else { 0.0 }).collect();
            let peak = x.iter().fold(0.0f32, |m, &v| m.max(v.abs()));
            if peak < 1e-4 {
                continue;
            }
            let floor = features::noise_floor(&x, rate);
            let onset = example_onset(&x, rate, floor);
            let feat = features::extract(&x, rate, onset, floor, None);
            if classify::looks_tonal_mid(&feat) {
                tonal = true;
            }
            zs.push(classify::standardize(&feat.v));
        }
        match classify::learn(&zs) {
            Some(p) => {
                let builtin = classify::builtin();
                self.voices[idx] = Some(classify::regularize(p, &builtin[idx]));
                self.exempt[idx] = tonal;
            }
            None => {
                self.voices[idx] = None;
                self.exempt[idx] = false;
            }
        }
        zs.len()
    }

    /// Forget a taught voice; the built-in one is used again.
    pub fn forget(&mut self, kind: Kind) {
        let idx = kind.index();
        self.voices[idx] = None;
        self.exempt[idx] = false;
    }

    /// Whether this kind has a taught voice.
    pub fn taught(&self, kind: Kind) -> bool {
        self.voices[kind.index()].is_some()
    }

    /// Hear the hits in a recording, using the taught voices where there are any and the built-in ones elsewhere.
    /// See [`hear`] for `bpm`.
    pub fn hear(&self, audio: &[f32], rate: f64, bpm: Option<f64>) -> Vec<Hit> {
        let mut protos = classify::builtin();
        for i in 0..4 {
            if let Some(p) = self.voices[i] {
                protos[i] = p;
            }
        }
        hear_with(audio, rate, bpm, &protos, &self.exempt)
    }
}

/// Where a single example starts: the strongest attack found, else the first moment above 5 % of the peak.
fn example_onset(x: &[f32], rate: f64, floor: f64) -> f64 {
    let cands = detect::find(x, rate, floor);
    if let Some(best) = cands.iter().max_by(|a, b| a.ratio.total_cmp(&b.ratio)) {
        return best.time;
    }
    let peak = x.iter().fold(0.0f32, |m, &v| m.max(v.abs()));
    if peak < 1e-9 {
        return 0.0;
    }
    for (i, &v) in x.iter().enumerate() {
        if v.abs() > 0.05 * peak {
            return i as f64 / rate;
        }
    }
    0.0
}

/// Hear the hits in a recording with the built-in voices.
///
/// * `audio`: mono samples, any length. Non-finite samples are treated as silence.
/// * `rate`: sample rate in Hz. Anything positive works; 44.1, 48, 96 and 192 kHz are tested.
/// * `bpm`: optional tempo. When given, hits within 4 ms of a sixteenth-note grid are placed on it and hits near the
///   grid get a small confidence boost; the attack never moves more than 4 ms. When `None`, nothing is moved.
///
/// The hits are in time order. Silence, room noise and speech give an empty list.
pub fn hear(audio: &[f32], rate: f64, bpm: Option<f64>) -> Vec<Hit> {
    let protos = classify::builtin();
    hear_with(audio, rate, bpm, &protos, &[false; 4])
}

fn hear_with(audio: &[f32], rate: f64, bpm: Option<f64>, protos: &[Prototype; 4], exempt: &[bool; 4]) -> Vec<Hit> {
    if audio.is_empty() || !(rate > 0.0) || !rate.is_finite() {
        return Vec::new();
    }
    let x: Vec<f32> = audio.iter().map(|&v| if v.is_finite() { v } else { 0.0 }).collect();
    let floor = features::noise_floor(&x, rate);
    let cands = detect::find(&x, rate, floor);
    if cands.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<Hit> = Vec::new();
    for (i, c) in cands.iter().enumerate() {
        if !detect::passes(c) {
            continue;
        }
        let limit = cands.get(i + 1).map(|n| n.time - 0.012);
        let feat = features::extract(&x, rate, c.time, floor, limit);
        let z = classify::standardize(&feat.v);
        let m = classify::classify(&z, protos);
        if m.distance > classify::ACCEPT {
            continue;
        }
        if classify::looks_tonal_mid(&feat) && !exempt[m.kind.index()] {
            continue;
        }
        hits.push(Hit { at: c.time.max(0.0), kind: m.kind, loud: c.loud, sure: m.sure });
    }
    // Tempo: a light touch only. A sixteenth note is 15 / bpm seconds; a hit within 4 ms of a step is put on it and a
    // hit within 12 ms gets a little more confidence. The attack moves by at most 4 ms.
    if let Some(b) = bpm {
        if b.is_finite() && b > 0.0 {
            let step = 15.0 / b;
            if step.is_finite() && step > 0.0 {
                for h in hits.iter_mut() {
                    let k = (h.at / step).round().max(0.0);
                    let g = k * step;
                    let d = (h.at - g).abs();
                    if d <= 0.004 {
                        h.at = g;
                        h.sure = (h.sure + 0.08).min(1.0);
                    } else if d <= 0.012 {
                        h.sure = (h.sure + 0.04).min(1.0);
                    }
                }
            }
        }
    }
    hits
}
