// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! A key and the nine contacts under it. They close one after another, sooner when it is struck faster, and each
//! catches its wheel at whatever point that is just then. The jump this makes, and the bounce of hard contacts, are the
//! click that belongs to the instrument.

use std::cell::Cell;

use aquila_synths::osc::Noise;
use aquila_synths::{Note, STRETCH, Start, Voice};

use crate::wheels::{BARS, Tones, WHEELS, wheel};

/// Two sounds leave the keys, a frame of each in turn: what the drawbars let through, and what percussion strikes.
pub const PAIR: usize = 2;
/// Percussion listens to the contacts of the 4' and the next one, the 2 2/3'.
pub const STRUCK: usize = 3;
/// How often a contact parts again before it stays closed.
const BOUNCES: u8 = 3;

/// What all keys share.
pub struct Patch {
    pub tones: Box<Tones>,
    /// How much of its wheel each drawbar takes, before and after the next frames.
    pub bars: [[f32; 2]; BARS],
    /// The same for what percussion strikes.
    pub taps: [[f32; 2]; 2],
    /// From soft contacts to hard ones, 0 to 1.
    pub click: f32,
    /// What the keys tell the organ: which of them sound (a bit each), how many are down, whether one was struck while
    /// no other was, and the least and most that they are bent, in semitones.
    pub sounding: Cell<u128>,
    pub down: Cell<u32>,
    pub struck: Cell<bool>,
    pub bent: Cell<(f32, f32)>,
}

impl Patch {
    pub fn new() -> Patch {
        Patch {
            tones: Box::new([[0.0; STRETCH]; WHEELS]), bars: [[0.0; 2]; BARS], taps: [[0.0; 2]; 2], click: 0.0,
            sounding: Cell::new(0), down: Cell::new(0), struck: Cell::new(false), bent: Cell::new((f32::MAX, f32::MIN)),
        }
    }

    /// A key sounds, or will.
    fn hear(&self, note: &Note) {
        self.sounding.set(self.sounding.get() | 1 << (note.key & 127));
        let (bend, (least, most)) = (note.pitch - f32::from(note.key), self.bent.get());
        self.bent.set((least.min(bend), most.max(bend)));
    }
}

/// How two contacts meet: how far they get in a frame, how far they part when they bounce, and for how many frames at most.
#[derive(Clone, Copy, Debug, Default)]
struct Touch { pace: f32, apart: f32, long: f32 }

impl Touch {
    fn new(click: f32, velocity: f32, rate: f32) -> Touch {
        let seconds = 0.002 * 0.015f32.powf(click) * (1.5 * (0.8 - velocity)).exp2();
        Touch { pace: (1.0 / (seconds * rate)).min(0.67), apart: ((click - 0.1) / 0.65).clamp(0.0, 1.0) * (0.4 + 0.75 * velocity).min(1.0), long: 0.0007 * rate }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Contact {
    /// Open (0), closed (1), or on the way.
    at: f32,
    goal: f32,
    /// Frames until it turns next, and how often it still will.
    wait: f32,
    turns: u8,
}

impl Contact {
    fn rests(&self) -> bool { self.turns == 0 && self.at == self.goal }

    /// How much it lets through in the next frame.
    fn next(&mut self, closing: bool, touch: &Touch, noise: &mut Noise) -> f32 {
        self.wait -= 1.0;
        if self.turns > 0 && self.wait <= 0.0 {
            self.turns -= 1;
            // The last turn is the one that stays.
            let there = if self.turns.is_multiple_of(2) { 1.0 } else { 1.0 - touch.apart };
            self.goal = if closing { there } else { 1.0 - there };
            self.wait += touch.long * (0.6 + 0.5 * noise.next()) * f32::from(self.turns + 1) / f32::from(2 * BOUNCES + 1);
        }
        self.at += (self.goal - self.at).clamp(-touch.pace, touch.pace);
        self.at * self.at * (3.0 - 2.0 * self.at)
    }
}

/// Where in a key's travel a contact lies, 0 to 1: no two keys were bent alike.
fn place(key: u8, bar: usize) -> f32 {
    let mut noise = Noise::new((u32::from(key) * 16 + bar as u32 + 1).wrapping_mul(0x9e37_79b1));
    noise.next();
    0.5 + 0.5 * noise.next()
}

pub struct Key { rate: f32, contacts: [Contact; BARS], touch: Touch, noise: Noise, down: bool }

impl Voice for Key {
    type Patch = Patch;

    /// A key cannot be down twice.
    fn silences(new: u8, old: u8) -> bool { new == old }

    fn new(rate: f32) -> Key {
        Key { rate: rate / PAIR as f32, contacts: Default::default(), touch: Touch::default(), noise: Noise::new(1), down: false }
    }

    fn start(&mut self, note: &Note, patch: &Patch, _: Start) {
        if patch.down.get() == 0 { patch.struck.set(true); }
        patch.down.set(patch.down.get() + 1);
        patch.hear(note);
        (self.noise, self.down) = (Noise::new(note.seed), true);
        self.touch = Touch::new(patch.click, note.velocity, self.rate);
        let slow = 1.0 - note.velocity;
        let spread = (0.0012 + 0.008 * slow * slow) * self.rate;
        let places: [f32; BARS] = std::array::from_fn(|bar| 0.85 * place(note.key, bar) + 0.15 * note.chance(bar as u32).abs());
        let first = places.iter().fold(1.0, |a: f32, b| a.min(*b));
        self.contacts = places.map(|place| Contact { wait: (place - first) * spread, turns: 1 + 2 * BOUNCES, ..Contact::default() });
    }

    fn stop(&mut self, note: &Note, patch: &Patch) {
        patch.down.set(patch.down.get().saturating_sub(1));
        self.down = false;
        self.touch = Touch::new(patch.click, note.velocity, self.rate);
        for (bar, contact) in self.contacts.iter_mut().enumerate() {
            // One that has not closed yet stays open.
            contact.turns = if contact.at == 0.0 && contact.goal == 0.0 { 0 } else { 3 };
            contact.wait = 0.002 * place(note.key, bar) * self.rate;
        }
    }

    fn render(&mut self, note: &Note, patch: &Patch, left: &mut [f32], right: &mut [f32]) -> bool {
        let frames = (left.len() / PAIR).min(STRETCH);
        let (mut bars, mut taps) = ([0.0f32; STRETCH], [0.0f32; STRETCH]);
        let (bars, taps) = (&mut bars[..frames], &mut taps[..frames]);
        for (bar, contact) in self.contacts.iter_mut().enumerate() {
            let tone = &patch.tones[wheel(note.key, bar)][..frames];
            let tap = patch.taps.get(bar.wrapping_sub(STRUCK)).copied().unwrap_or_default();
            if contact.rests() {
                if contact.at > 0.0 {
                    add(bars, tone, patch.bars[bar]);
                    add(taps, tone, tap);
                }
                continue;
            }
            let mut through = [0.0f32; STRETCH];
            for (y, x) in through.iter_mut().zip(tone) { *y = x * contact.next(self.down, &self.touch, &mut self.noise); }
            add(bars, &through[..frames], patch.bars[bar]);
            add(taps, &through[..frames], tap);
        }
        for (pair, (a, b)) in left.chunks_exact_mut(PAIR).zip(bars.iter().zip(&*taps)) { (pair[0], pair[1]) = (*a, *b); }
        // The same on both sides: the organ adds them, so that a key set aside does not lose one of its two sounds.
        right.copy_from_slice(left);
        let more = self.contacts.iter().any(|c| !c.rests() || c.at > 0.0);
        if more { patch.hear(note); }
        more
    }
}

/// Adds a tone, as loud as a bar lets it be before and after these frames.
fn add(to: &mut [f32], tone: &[f32], [from, till]: [f32; 2]) {
    if from == till {
        if till != 0.0 { for (y, x) in to.iter_mut().zip(tone) { *y += x * till; } }
        return;
    }
    let step = (till - from) / to.len().max(1) as f32;
    for (n, (y, x)) in to.iter_mut().zip(tone).enumerate() { *y += x * (from + step * (n + 1) as f32); }
}
