// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A string that somebody has played for us, in an instrument that makes its other strings itself.
//!
//! [`players::Playing`] plays the recording. What a hand does with it and no recording holds is added here: the string lies
//! against the fingerboard and its middle sings (the growl), the wood behind it gives more or less, it is let ring longer than
//! it was, and a finger that slides to the next note plucks nothing.

use super::players::{File, Patch, Playing, Zone, Way};
use aq_dsp::filter::{Svf, SvfParams};
use aquila_synths::player::hertz;
use aquila_synths::{Note, Start, Voice};

/// What a hand does with a recorded string.
#[derive(Clone)]
pub struct Hand {
    pub string: Patch,
    /// How many times louder than it was recorded.
    pub loud: f32,
    /// The middle of the sound once the finger has gone: -1 less of it, 0 as it was recorded, 1 much more.
    pub growl: f32,
    /// The same of the wood below it.
    pub wood: f32,
    /// How many decibels in a second it dies more slowly.
    pub long: f32,
    /// What the fingers leave on the strings, and how much of it.
    pub rub: Option<Patch>,
}

/// The two things that are heard of fingers: that they come, and that they go.
static FINGERS: [Zone; 2] = [Zone::one(0, "noise-fingering", Way::Struck, 0), Zone::one(1, "string-release", Way::Struck, 1)];

impl Hand {
    pub fn new(file: &'static File, way: Way) -> Hand {
        Hand { string: Patch { way, finger: true, loose: 0.1, wheel_vibrato: 1.0, ..Patch::new(file) }, loud: 1.0, growl: 0.0, wood: 0.0, long: 0.0, rub: None }
    }

    /// With the noises of fingers, as loud as `much` says.
    pub fn rubbed(mut self, file: &'static File, much: f32) -> Hand {
        let mut rub = Patch { map: Some(&FINGERS), touch: 0.5, ..Patch::new(file) };
        (rub.mix[0], rub.mix[1]) = (0.10 * much, 0.32 * much);
        self.rub = Some(rub);
        self
    }

    /// Brings its recordings, as [`Patch::fetch`] does.
    pub fn fetch(&mut self, old: &Hand, wait: bool) -> bool {
        let there = self.string.fetch(&old.string, wait);
        self.rub.as_mut().is_none_or(|r| r.fetch(old.rub.as_ref().unwrap_or(&old.string), wait)) && there
    }
}

/// One recorded string that sounds.
pub struct Taken {
    rate: f32,
    string: Playing,
    rub: Playing,
    middle: [Svf; 2],
    low: [Svf; 2],
    age: f32,
    on: bool,
    /// How much there is of the middle, of the wood and of all of it.
    now: [f32; 3],
}

const LONGEST: usize = 64;

impl Taken {
    pub fn new(rate: f32) -> Taken {
        Taken { rate, string: Playing::new(rate), rub: Playing::new(rate), middle: [Svf::new(); 2], low: [Svf::new(); 2], age: 0.0, on: false, now: [0.0, 0.0, 1.0] }
    }

    /// How loud it is, for a picture.
    pub fn level(&self) -> f32 { if self.on { self.string.level() } else { 0.0 } }

    pub fn start(&mut self, note: &Note, p: &Hand, how: Start) {
        // The finger moves along the string that sounds.
        if how == Start::Tied && self.on && !self.string.way().held() { return; }
        if how == Start::New {
            (self.middle, self.low) = ([Svf::new(); 2], [Svf::new(); 2]);
            self.now = [0.0, if p.wood > 0.0 { 1.3 * p.wood } else { 0.62 * p.wood }, p.loud];
        }
        (self.age, self.on) = (0.0, true);
        self.string.start(note, &p.string, how);
        if let Some(rub) = &p.rub { self.rub.start(&Note { key: 0, pitch: 0.0, ..*note }, rub, Start::New); }
    }

    pub fn stop(&mut self, note: &Note, p: &Hand) {
        self.string.stop(note, &p.string);
        if let Some(rub) = &p.rub { self.rub.start(&Note { key: 1, pitch: 1.0, ..*note }, rub, Start::New); }
    }

    /// Adds itself to both sides; whether it still sounds.
    pub fn render(&mut self, note: &Note, p: &Hand, left: &mut [f32], right: &mut [f32]) -> bool {
        let (mut more, mut rubs) = (false, false);
        for (l, r) in left.chunks_mut(LONGEST).zip(right.chunks_mut(LONGEST)) {
            let (mut a, mut b) = ([0.0f32; LONGEST], [0.0f32; LONGEST]);
            let n = l.len();
            more = self.string.render(note, &p.string, &mut a[..n], &mut b[..n]);
            self.age += n as f32 / self.rate;
            let sings = (1.0 - (-self.age / 0.09).exp()) * (-self.age / 2.2).exp();
            let to = [
                if p.string.way.held() { 0.0 } else if p.growl > 0.0 { 3.6 * p.growl * sings } else { 0.75 * p.growl * sings },
                if p.wood > 0.0 { 1.3 * p.wood } else { 0.62 * p.wood },
                p.loud * 10f32.powf((p.long * self.age).min(9.0) / 20.0),
            ];
            let middle = SvfParams::new(self.rate, (5.5 * hertz(note.pitch)).clamp(240.0, 950.0), 0.7);
            let low = SvfParams::new(self.rate, 135.0, 0.6);
            let calm = 1.0 - (-1.0 / (0.006 * self.rate)).exp();
            for (k, (l, r)) in l.iter_mut().zip(r.iter_mut()).enumerate() {
                for (now, to) in self.now.iter_mut().zip(to) { *now += (to - *now) * calm; }
                let [much, wood, all] = self.now;
                let x = [a[k], b[k]];
                let y: [f32; 2] = std::array::from_fn(|s| {
                    let (m, w) = (self.middle[s].process_with(x[s], &middle).band, self.low[s].process_with(x[s], &low).band);
                    all * (x[s] + much * m + wood * w)
                });
                *l += y[0];
                *r += y[1];
            }
            if let Some(rub) = &p.rub { rubs = self.rub.render(&Note { pitch: f32::from(self.rub.of() as u8), ..*note }, rub, l, r); }
        }
        self.on = more;
        more || rubs
    }
}
