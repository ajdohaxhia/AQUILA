// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Who plays: keys, pedal, wheel and bend become voices. A voice that has to make room fades in a moment, so nothing
//! clicks, and none is made while the sound runs.

use nih_plug::prelude::NoteEvent;

/// A key as its voice sees it.
#[derive(Clone, Copy, Debug)]
pub struct Note {
    pub key: u8,
    /// 0 to 1.
    pub velocity: f32,
    /// Where the pitch is now, in semitones: the key, with bend, glide and the host's own tuning.
    pub pitch: f32,
    pub pressure: f32,
    pub wheel: f32,
    /// How bright the player asks for, 0 to 1; 0.5 changes nothing.
    pub brightness: f32,
    /// The key, or the pedal for it, is down.
    pub down: bool,
    /// Which voice of its key this is, and how many it has.
    pub part: (usize, usize),
    /// A number of its own for what differs from voice to voice.
    pub seed: u32,
}

impl Note {
    /// A number from -1 to 1 that belongs to this voice, another one for every `of`.
    pub fn chance(&self, of: u32) -> f32 {
        let mut x = self.seed.wrapping_add(of.wrapping_mul(0x9e37_79b9)) ^ 0x5bd1_e995;
        x = (x ^ x >> 15).wrapping_mul(0x85eb_ca6b);
        x = (x ^ x >> 13).wrapping_mul(0xc2b2_ae35);
        (x ^ x >> 16) as f32 / (1u32 << 31) as f32 - 1.0
    }

    /// Where this voice lies among those of its key, -1 to 1 (0 when it is alone).
    pub fn spread(&self) -> f32 { if self.part.1 < 2 { 0.0 } else { 2.0 * self.part.0 as f32 / (self.part.1 - 1) as f32 - 1.0 } }
}

pub fn hertz(pitch: f32) -> f32 { 440.0 * ((pitch - 69.0) / 12.0).exp2() }

/// How a voice begins a key.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Start {
    /// From silence, whatever it played before.
    New,
    /// With a new attack, from what it still sounds.
    Again,
    /// Without one: the sound goes on, on another key.
    Tied,
}

/// One voice of an instrument. It is made once; nothing in it may ask the system for memory afterwards.
pub trait Voice: Send + 'static {
    /// What all voices share: the settings, as the sound needs them.
    type Patch;

    /// Whether a new key silences another that sounds, as a closed hi-hat does an open one.
    fn silences(_new: u8, _old: u8) -> bool { false }

    fn new(rate: f32) -> Self;
    /// The key goes down.
    fn start(&mut self, note: &Note, patch: &Self::Patch, how: Start);
    /// The key has come up.
    fn stop(&mut self, note: &Note, patch: &Self::Patch);
    /// Adds the next frames to both; false once nothing more will come. The frames are zero before.
    fn render(&mut self, note: &Note, patch: &Self::Patch, left: &mut [f32], right: &mut [f32]) -> bool;
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Mode { #[default] Poly, Mono, Legato }

#[derive(Clone, Copy, Debug, PartialEq)]
enum State { Free, Down, /** The key is up, the pedal holds it. */ Pedal, Up, /** It makes room. */ Cut }

struct Slot<V> {
    voice: V,
    note: Note,
    state: State,
    host: (u8, Option<i32>),
    born: u64,
    /// Where a glide is, in semitones, and its semitones per second.
    at: f32,
    slide: f32,
    tuning: f32,
    gain: f32,
    pan: f32,
    /// What it was let through with at the end of the last frames, left and right.
    through: Option<[f32; 2]>,
    fade: f32,
    /// How strong its last frames were, for a picture.
    strength: f32,
}

/// Seconds a voice takes to make room.
const CUT: f32 = 0.004;
/// Voices beside the asked ones, for those that make room.
const SPARE: usize = 12;
/// The longest stretch, in frames of the voices' own rate.
const LONGEST: usize = 4 * crate::STRETCH;

/// The voices of an instrument and who holds them.
pub struct Player<V: Voice> {
    slots: Vec<Slot<V>>,
    rate: f32,
    born: u64,
    /// Keys that are down, the last one at the end (for one voice at a time).
    keys: Vec<(u8, u8, Option<i32>, f32)>,
    ended: Vec<(u8, u8, Option<i32>)>,
    room: [Vec<f32>; 2],
    last: Option<f32>,
    bend: f32,
    wheel: f32,
    pressure: f32,
    brightness: f32,
    expression: f32,
    pedal: bool,
    /// How many voices may sound.
    pub voices: usize,
    /// How many of them each key has.
    pub each: usize,
    pub mode: Mode,
    /// Seconds from one key to the next.
    pub glide: f32,
    /// Semitones the bend goes to either side.
    pub bends: f32,
}

impl<V: Voice> Player<V> {
    /// `rate`: the voices' own, which may be a multiple of the host's. `most`: how many `voices` can be set to.
    pub fn new(rate: f32, most: usize) -> Player<V> {
        let note = Note { key: 0, velocity: 0.0, pitch: 0.0, pressure: 0.0, wheel: 0.0, brightness: 0.5, down: false, part: (0, 1), seed: 0 };
        let slot = || Slot { voice: V::new(rate), note, state: State::Free, host: (0, None), born: 0, at: 0.0, slide: 0.0, tuning: 0.0, gain: 1.0, pan: 0.0, through: None, fade: 1.0, strength: 0.0 };
        Player {
            slots: (0..most + SPARE).map(|_| slot()).collect(),
            rate, born: 0, keys: Vec::with_capacity(256), ended: Vec::with_capacity(512), room: [vec![0.0; LONGEST], vec![0.0; LONGEST]], last: None,
            bend: 0.0, wheel: 0.0, pressure: 0.0, brightness: 0.5, expression: 1.0, pedal: false,
            voices: most, each: 1, mode: Mode::Poly, glide: 0.0, bends: 2.0,
        }
    }

    /// Silence at once; the wheel and the pedal are let go of.
    pub fn reset(&mut self) {
        for slot in &mut self.slots { slot.state = State::Free; }
        self.keys.clear();
        self.ended.clear();
        (self.last, self.born) = (None, 0);
        (self.bend, self.wheel, self.pressure, self.brightness, self.expression, self.pedal) = (0.0, 0.0, 0.0, 0.5, 1.0, false);
    }

    /// Keys that are down, or whose tone the pedal holds.
    pub fn held(&self) -> usize { self.slots.iter().filter(|s| matches!(s.state, State::Down | State::Pedal)).count() }

    pub fn playing(&self) -> bool { self.slots.iter().any(|s| s.state != State::Free) }
    pub fn wheel(&self) -> f32 { self.wheel }
    /// The voice that came last, for a picture.
    pub fn newest(&self) -> Option<&V> { self.slots.iter().filter(|s| !matches!(s.state, State::Free | State::Cut)).max_by_key(|s| s.born).map(|s| &s.voice) }

    /// The voice that began last, whether or not it still sounds.
    pub fn latest(&self) -> Option<&V> { self.slots.iter().max_by_key(|s| s.born).map(|s| &s.voice) }

    /// The voices that sound, with their notes, for a picture.
    pub fn sounding(&self) -> impl Iterator<Item = (&V, &Note)> { self.slots.iter().filter(|s| !matches!(s.state, State::Free | State::Cut)).map(|s| (&s.voice, &s.note)) }

    /// Adds how strong each key sounds, for a picture: the level of its voices, as one.
    pub fn strengths(&self, out: &mut [f32; 128]) {
        for s in self.slots.iter().filter(|s| s.state != State::Free) { let o = &mut out[usize::from(s.note.key & 127)]; *o = o.hypot(s.strength); }
    }

    /// The keys that sound, a bit each.
    pub fn lit(&self) -> [u64; 2] {
        let mut bits = [0; 2];
        for slot in self.slots.iter().filter(|s| matches!(s.state, State::Down | State::Pedal)) { bits[usize::from(slot.note.key >> 6 & 1)] |= 1 << (slot.note.key & 63); }
        bits
    }

    /// The notes that have ended since the last time: key, channel and the host's name for them.
    pub fn ended(&mut self) -> impl Iterator<Item = (u8, u8, Option<i32>)> + '_ { self.ended.drain(..) }

    pub fn event<T>(&mut self, event: &NoteEvent<T>, patch: &V::Patch) {
        match *event {
            NoteEvent::NoteOn { note, channel, voice_id, velocity, .. } if velocity > 0.0 => self.note_on(note, channel, voice_id, velocity, patch),
            NoteEvent::NoteOn { note, channel, voice_id, .. } | NoteEvent::NoteOff { note, channel, voice_id, .. } => self.note_off(note, channel, voice_id, patch),
            NoteEvent::Choke { note, channel, voice_id, .. } => {
                self.keys.retain(|k| (k.0, k.1) != (note, channel));
                for slot in self.slots.iter_mut().filter(|s| s.is(note, channel, voice_id)) { slot.state = State::Cut; }
            }
            NoteEvent::PolyTuning { note, channel, voice_id, tuning, .. } => self.of(note, channel, voice_id, |s| s.tuning = tuning),
            NoteEvent::PolyVolume { note, channel, voice_id, gain, .. } => self.of(note, channel, voice_id, |s| s.gain = gain),
            NoteEvent::PolyPan { note, channel, voice_id, pan, .. } => self.of(note, channel, voice_id, |s| s.pan = pan),
            NoteEvent::PolyPressure { note, channel, voice_id, pressure, .. } => self.of(note, channel, voice_id, |s| s.note.pressure = pressure),
            NoteEvent::PolyBrightness { note, channel, voice_id, brightness, .. } => self.of(note, channel, voice_id, |s| s.note.brightness = brightness),
            NoteEvent::MidiPitchBend { value, .. } => self.bend = 2.0 * value - 1.0,
            NoteEvent::MidiChannelPressure { pressure, .. } => {
                self.pressure = pressure;
                for slot in &mut self.slots { slot.note.pressure = pressure; }
            }
            NoteEvent::MidiCC { cc: 1, value, .. } => self.wheel = value,
            NoteEvent::MidiCC { cc: 11, value, .. } => self.expression = value,
            NoteEvent::MidiCC { cc: 74, value, .. } => {
                self.brightness = value;
                for slot in &mut self.slots { slot.note.brightness = value; }
            }
            NoteEvent::MidiCC { cc: 64, value, .. } => {
                self.pedal = value >= 0.5;
                if !self.pedal { self.stop(|s| s.state == State::Pedal, patch); }
            }
            NoteEvent::MidiCC { cc: 120, .. } => {
                self.keys.clear();
                for slot in self.slots.iter_mut().filter(|s| s.state != State::Free) { slot.state = State::Cut; }
            }
            NoteEvent::MidiCC { cc: 123, .. } => {
                self.keys.clear();
                self.stop(|s| matches!(s.state, State::Down | State::Pedal), patch);
            }
            _ => {}
        }
    }

    fn of(&mut self, note: u8, channel: u8, id: Option<i32>, mut change: impl FnMut(&mut Slot<V>)) {
        for slot in self.slots.iter_mut().filter(|s| s.is(note, channel, id)) { change(slot); }
    }

    fn stop(&mut self, which: impl Fn(&Slot<V>) -> bool, patch: &V::Patch) {
        for slot in self.slots.iter_mut().filter(|s| which(s)) {
            (slot.state, slot.note.down) = (State::Up, false);
            slot.voice.stop(&slot.note, patch);
        }
    }

    pub fn note_on(&mut self, key: u8, channel: u8, id: Option<i32>, velocity: f32, patch: &V::Patch) {
        let velocity = velocity.clamp(0.0, 1.0);
        self.keys.retain(|k| (k.0, k.1) != (key, channel));
        // One key short of growing, which would ask the system for memory.
        if self.keys.len() < self.keys.capacity() { self.keys.push((key, channel, id, velocity)); }
        let each = self.each.clamp(1, self.voices.max(1));
        for slot in self.slots.iter_mut().filter(|s| s.state != State::Free && V::silences(key, s.note.key)) { slot.state = State::Cut; }
        if self.mode != Mode::Poly {
            let tied = self.mode == Mode::Legato && self.keys.len() > 1;
            if self.one(key, channel, id, velocity, tied, patch) { return; }
            // Every voice but the ones to come makes room.
            for slot in self.slots.iter_mut().filter(|s| s.state != State::Free) { slot.state = State::Cut; }
        } else {
            // A key struck again takes its place: what still rings of it is let go.
            self.stop(|s| s.state == State::Pedal && s.note.key == key && s.host.0 == channel, patch);
            self.make_room(each);
        }
        self.born += 1;
        for part in 0..each {
            let k = self.free();
            let from = if self.glide > 0.0 { self.last.unwrap_or(f32::from(key)) } else { f32::from(key) };
            let seed = (self.born as u32).wrapping_mul(0x9e37_79b1).wrapping_add((part as u32).wrapping_mul(0x6c62_272e));
            let (pressure, wheel, brightness) = (self.pressure, self.wheel, self.brightness);
            let pitch = from + self.bend * self.bends;
            let slot = &mut self.slots[k];
            if slot.state != State::Free { end(&mut self.ended, slot); }
            slot.note = Note { key, velocity, pitch, pressure, wheel, brightness, down: true, part: (part, each), seed };
            (slot.state, slot.host, slot.born) = (State::Down, (channel, id), self.born);
            (slot.at, slot.slide) = (from, (f32::from(key) - from).abs() / self.glide.max(1e-3));
            (slot.tuning, slot.gain, slot.pan, slot.through, slot.fade) = (0.0, 1.0, 0.0, None, 1.0);
            slot.voice.start(&slot.note, patch, Start::New);
        }
        self.last = Some(f32::from(key));
    }

    /// The voices that sound go on to another key; false when none does.
    fn one(&mut self, key: u8, channel: u8, id: Option<i32>, velocity: f32, tied: bool, patch: &V::Patch) -> bool {
        let each = self.each.clamp(1, self.voices.max(1));
        let (glide, mut found) = (self.glide, 0);
        let live = self.slots.iter().filter(|s| matches!(s.state, State::Down | State::Pedal | State::Up)).count();
        if live != each { return false; }
        for slot in self.slots.iter_mut().filter(|s| matches!(s.state, State::Down | State::Pedal | State::Up)) {
            let was = slot.note.down;
            if (slot.note.key, slot.host) != (key, (channel, id)) && self.ended.len() < self.ended.capacity() && slot.note.part.0 == 0 {
                self.ended.push((slot.note.key, slot.host.0, slot.host.1));
            }
            (slot.note.key, slot.note.down, slot.state, slot.host) = (key, true, State::Down, (channel, id));
            slot.slide = (f32::from(key) - slot.at).abs() / glide.max(1e-3);
            if glide <= 0.0 { slot.at = f32::from(key); }
            let how = if tied && was { Start::Tied } else { Start::Again };
            if how == Start::Again { slot.note.velocity = velocity; }
            slot.voice.start(&slot.note, patch, how);
            found += 1;
        }
        self.last = Some(f32::from(key));
        found > 0
    }

    pub fn note_off(&mut self, key: u8, channel: u8, id: Option<i32>, patch: &V::Patch) {
        self.keys.retain(|k| (k.0, k.1) != (key, channel) || (id.is_some() && k.2.is_some() && k.2 != id));
        if self.mode != Mode::Poly {
            // Back to the last key that is still down.
            let held = self.slots.iter().any(|s| s.state == State::Down && s.note.key == key && s.host.0 == channel);
            if let Some(&(k, c, i, velocity)) = self.keys.last().filter(|_| held)
                && self.one(k, c, i, velocity, true, patch) { return; }
        }
        for slot in self.slots.iter_mut().filter(|s| s.state == State::Down && s.is(key, channel, id)) {
            if self.pedal { slot.state = State::Pedal; continue; }
            (slot.state, slot.note.down) = (State::Up, false);
            slot.voice.stop(&slot.note, patch);
        }
    }

    /// Voices that are up go first, then the oldest.
    fn make_room(&mut self, each: usize) {
        loop {
            let live = self.slots.iter().filter(|s| matches!(s.state, State::Down | State::Pedal | State::Up)).count();
            if live + each <= self.voices.max(each) { return; }
            let oldest = |up: bool, slots: &[Slot<V>]| slots.iter().enumerate()
                .filter(|(_, s)| if up { s.state == State::Up } else { matches!(s.state, State::Down | State::Pedal) }).min_by_key(|(_, s)| (s.born, s.note.part.0)).map(|(k, _)| k);
            let Some(k) = oldest(true, &self.slots).or_else(|| oldest(false, &self.slots)) else { return };
            self.slots[k].state = State::Cut;
        }
    }

    /// A free voice, else the one that is furthest on its way out.
    fn free(&self) -> usize {
        self.slots.iter().position(|s| s.state == State::Free).unwrap_or_else(|| {
            let far = |s: &Slot<V>| if s.state == State::Cut { s.fade } else { 2.0 };
            (0..self.slots.len()).min_by(|a, b| far(&self.slots[*a]).total_cmp(&far(&self.slots[*b]))).unwrap_or(0)
        })
    }

    /// Every voice, sounding or not, with what the last [`render`](Self::render) let it through with: for an instrument whose voices
    /// make more than the two channels asked of them.
    pub fn every(&mut self) -> impl Iterator<Item = (&mut V, f32)> {
        let expression = self.expression;
        self.slots.iter_mut().map(move |s| (&mut s.voice, s.gain * expression * s.fade))
    }

    /// Adds the voices' next frames, at their own rate.
    pub fn render(&mut self, patch: &V::Patch, left: &mut [f32], right: &mut [f32]) {
        let frames = left.len().min(LONGEST);
        let seconds = frames as f32 / self.rate;
        for slot in self.slots.iter_mut().filter(|s| s.state != State::Free) {
            let key = f32::from(slot.note.key);
            slot.at = if slot.at < key { (slot.at + slot.slide * seconds).min(key) } else { (slot.at - slot.slide * seconds).max(key) };
            slot.note.pitch = slot.at + slot.tuning + self.bend * self.bends;
            slot.note.wheel = self.wheel;
            let [a, b] = &mut self.room;
            let (a, b) = (&mut a[..frames], &mut b[..frames]);
            a.fill(0.0);
            b.fill(0.0);
            let more = slot.voice.render(&slot.note, patch, a, b);
            if slot.state == State::Cut { slot.fade = (slot.fade - seconds / CUT).max(0.0); }
            let gain = slot.gain * self.expression * slot.fade;
            let want = [gain * (1.0 - slot.pan).clamp(0.0, 1.0), gain * (1.0 + slot.pan).clamp(0.0, 1.0)];
            let from = slot.through.unwrap_or(want);
            for ((out, x), (from, to)) in [(&mut *left, &*a), (&mut *right, &*b)].into_iter().zip(from.into_iter().zip(want)) {
                let step = (to - from) / frames as f32;
                for (k, (y, x)) in out.iter_mut().zip(x).enumerate() { *y += x * (from + step * (k + 1) as f32); }
            }
            slot.through = Some(want);
            slot.strength = gain * (a.iter().chain(&*b).map(|x| x * x).sum::<f32>() / (2 * frames).max(1) as f32).sqrt();
            if !more || slot.fade <= 0.0 {
                end(&mut self.ended, slot);
                slot.state = State::Free;
            }
        }
    }
}

impl<V> Slot<V> {
    fn is(&self, key: u8, channel: u8, id: Option<i32>) -> bool {
        !matches!(self.state, State::Free | State::Cut) && match (id, self.host.1) {
            (Some(a), Some(b)) => a == b,
            _ => self.note.key == key && self.host.0 == channel,
        }
    }
}

/// Tells the host that a note is over, once for all its voices.
fn end<V>(ended: &mut Vec<(u8, u8, Option<i32>)>, slot: &Slot<V>) {
    if slot.note.part.0 == 0 && ended.len() < ended.capacity() { ended.push((slot.note.key, slot.host.0, slot.host.1)); }
}
