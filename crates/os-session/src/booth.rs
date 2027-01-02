// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! The booth of a DJ: two records and a mixer (`os_dj`) beside the song. Their sound joins the program's own in the device's
//! callback, and what the headphones hear waits in a ring for an output of its own ([`Ear`]).
//!
//! The mixer is the callback's alone, and the callback never waits and never makes or throws away anything: a record is put
//! on as a deck that was made ready elsewhere, and the deck it takes the place of is given back. All that is done to the
//! records is written down from the first moment on, so a set can be had again afterwards though nobody pressed record.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::{Acquire, Relaxed, Release}};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Instant;

use os_dj::{Command, CommandSender, Deck, Mixer, Take};

pub const DECKS: usize = 2;
/// Frames made at once.
const MOST: usize = 1024;
/// Things done to the records that are written down: hours of them, in 24 MB.
const WRITTEN: usize = 1_000_000;
/// The loudest the two records are together.
const CEILING: f32 = 0.966;

/// What a deck is doing, for the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Told {
    pub playing: bool,
    /// Where the needle is, in seconds of the record, and how many of them go by in a second.
    pub at: f64,
    pub speed: f64,
    pub bpm: f64,
    /// Where the cue button goes to, and the eight marks.
    pub cue: f64,
    pub marks: [Option<f64>; os_dj::MEMORY_CUES],
    /// From where to where the loop goes, how many beats it has, and whether it is on.
    pub turn: (f64, f64),
    pub beats: f64,
    pub turning: bool,
    pub level: f32,
}

/// What the whole booth is doing: when that was, its decks, and how loud it is.
#[derive(Clone, Copy, Debug, Default)]
pub struct Shown { pub when: Option<Instant>, pub decks: [Told; DECKS], pub level: f32 }

/// A record was put on: on which deck, at which frame of the set, and the deck that it took the place of.
pub struct Changed { pub deck: usize, pub at: u64, pub was: Deck }

/// Keeps two loud records together under the ceiling. It looks a millisecond and a half ahead, so nothing is cut off.
struct Limit { rate: f32, wait: Vec<[f32; 2]>, at: usize, gain: f32, hold: u32, want: f32 }

impl Limit {
    fn new(rate: u32) -> Limit { Limit { rate: rate as f32, wait: vec![[0.0; 2]; (rate as usize * 3 / 2_000).max(16)], at: 0, gain: 1.0, hold: 0, want: 1.0 } }

    fn run(&mut self, stereo: &mut [f32]) {
        let long = self.wait.len();
        let (down, up) = (1.0 - (-5.0 / long as f32).exp(), 1.0 - (-1.0 / (0.15 * self.rate)).exp());
        for frame in stereo.chunks_exact_mut(2) {
            let peak = frame[0].abs().max(frame[1].abs());
            let need = if peak > CEILING { CEILING / peak } else { 1.0 };
            if need <= self.want { (self.want, self.hold) = (need, 2 * long as u32); } else if self.hold > 0 { self.hold -= 1; } else { self.want = need; }
            self.gain += (self.want - self.gain) * if self.want < self.gain { down } else { up };
            let out = std::mem::replace(&mut self.wait[self.at], [frame[0], frame[1]]);
            self.at = (self.at + 1) % long;
            for (x, o) in frame.iter_mut().zip(out) { *x = (o * self.gain).clamp(-CEILING, CEILING); }
        }
    }
}

struct Desk { mixer: Mixer, limit: Limit, room: Vec<f32>, head: Vec<f32> }

/// What the headphones are to hear, on its way to a device with a clock of its own.
struct Ring { samples: Box<[[AtomicU32; 2]]>, written: AtomicU64, rate: AtomicU32, block: AtomicU32 }

const RING: usize = 1 << 15;

impl Ring {
    fn put(&self, stereo: &[f32]) {
        let from = self.written.load(Relaxed);
        for (k, frame) in stereo.chunks_exact(2).enumerate() {
            let place = &self.samples[(from as usize + k) % RING];
            place[0].store(frame[0].to_bits(), Relaxed);
            place[1].store(frame[1].to_bits(), Relaxed);
        }
        self.written.store(from + stereo.len() as u64 / 2, Release);
    }

    fn get(&self, frame: u64) -> [f32; 2] {
        let place = &self.samples[frame as usize % RING];
        [f32::from_bits(place[0].load(Relaxed)), f32::from_bits(place[1].load(Relaxed))]
    }
}

pub struct Booth {
    on: AtomicBool,
    desk: Mutex<Option<Desk>>,
    /// Records on their way to the decks, and the decks they took the place of.
    coming: Mutex<Vec<(usize, Deck, bool)>>,
    gone: Mutex<Vec<Changed>>,
    shown: Mutex<Shown>,
    sender: Mutex<Option<CommandSender>>,
    ring: Ring,
}

/// The one booth.
pub fn booth() -> &'static Booth {
    static BOOTH: OnceLock<Booth> = OnceLock::new();
    BOOTH.get_or_init(|| Booth {
        on: AtomicBool::new(false),
        desk: Mutex::new(None),
        coming: Mutex::new(Vec::with_capacity(8)),
        gone: Mutex::new(Vec::with_capacity(8)),
        shown: Mutex::new(Shown::default()),
        sender: Mutex::new(None),
        ring: Ring {
            samples: (0..RING).map(|_| [AtomicU32::new(0), AtomicU32::new(0)]).collect(),
            written: AtomicU64::new(0), rate: AtomicU32::new(0), block: AtomicU32::new(0),
        },
    })
}

fn held<T>(of: &Mutex<T>) -> MutexGuard<'_, T> { of.lock().unwrap_or_else(|e| e.into_inner()) }

impl Booth {
    /// Opens with empty decks, for a device at `rate`.
    pub fn open(&self, rate: u32) {
        self.on.store(false, Release);
        let mut mixer = Mixer::new(rate);
        mixer.start_recording(WRITTEN);
        *held(&self.sender) = Some(mixer.sender());
        held(&self.coming).clear();
        held(&self.gone).clear();
        *held(&self.shown) = Shown::default();
        *held(&self.desk) = Some(Desk { mixer, limit: Limit::new(rate), room: vec![0.0; 2 * MOST], head: vec![0.0; 2 * MOST] });
        self.ring.rate.store(rate, Release);
        self.on.store(true, Release);
    }

    /// Closes, and gives what was done since it opened, and for how many frames.
    pub fn close(&self) -> Option<(Take, u64)> {
        self.on.store(false, Release);
        *held(&self.sender) = None;
        let desk = held(&self.desk).take();
        held(&self.coming).clear();
        *held(&self.shown) = Shown::default();
        desk.and_then(|mut desk| desk.mixer.stop_recording().map(|take| (take, desk.mixer.frame())))
    }

    pub fn is_open(&self) -> bool { self.on.load(Acquire) }
    /// The rate it plays at; 0 while it is closed.
    pub fn rate(&self) -> u32 { if self.is_open() { self.ring.rate.load(Acquire) } else { 0 } }

    /// Does something to a record or to the mixer, from the next block on.
    pub fn send(&self, command: Command) -> bool { held(&self.sender).as_ref().is_some_and(|s| s.send(command)) }

    /// Puts `record` on a deck, from the next block on. `same`: it is the song that lies there, with parts or a grid that are
    /// new, and goes on exactly where it is.
    pub fn put_on(&self, deck: usize, record: Deck, same: bool) { if self.is_open() && deck < DECKS { held(&self.coming).push((deck, record, same)); } }

    /// The records that were put on since this was last asked.
    pub fn changed(&self) -> Vec<Changed> {
        let mut gone = held(&self.gone);
        // The callback finds its room again.
        std::mem::replace(&mut *gone, Vec::with_capacity(8))
    }

    pub fn shown(&self) -> Shown { *held(&self.shown) }

    /// The device's callback: adds the records to `out`, whose frames have `wide` channels.
    pub fn add(&self, out: &mut [f32], wide: usize) {
        if !self.on.load(Acquire) || wide < 2 { return; }
        let Ok(mut desk) = self.desk.try_lock() else { return };
        let Some(desk) = desk.as_mut() else { return };
        if let (Ok(mut coming), Ok(mut gone)) = (self.coming.try_lock(), self.gone.try_lock()) {
            while !coming.is_empty() && gone.len() < gone.capacity() {
                let (deck, mut record, same) = coming.remove(0);
                if same { desk.mixer.swap_record(deck, &mut record); } else { desk.mixer.swap_deck(deck, &mut record); }
                gone.push(Changed { deck, at: desk.mixer.frame(), was: record });
            }
        }
        self.ring.block.fetch_max((out.len() / wide) as u32, Relaxed);
        let (mut decks, mut level) = ([0.0f32; DECKS], 0.0f32);
        for part in out.chunks_mut(wide * MOST) {
            let frames = part.len() / wide;
            let (room, head) = (&mut desk.room[..2 * frames], &mut desk.head[..2 * frames]);
            desk.mixer.process(room, head);
            for (k, most) in decks.iter_mut().enumerate() { *most = most.max(desk.mixer.deck_peak(k)); }
            desk.limit.run(room);
            for (frame, pair) in part.chunks_exact_mut(wide).zip(room.chunks_exact(2)) {
                frame[0] += pair[0];
                frame[1] += pair[1];
                level = level.max(pair[0].abs()).max(pair[1].abs());
            }
            self.ring.put(head);
        }
        let Ok(mut shown) = self.shown.try_lock() else { return };
        let fall = |was: f32, now: f32| now.max(was * 0.86);
        shown.when = Some(Instant::now());
        shown.level = fall(shown.level, level);
        for (k, peak) in decks.into_iter().enumerate() {
            let Some(deck) = desk.mixer.deck(k) else { continue };
            let seconds = 1.0 / f64::from(deck.track().map_or(1, |t| t.rate).max(1));
            let (from, to) = deck.loop_range().unwrap_or_default();
            let way = if deck.reverse() { -1.0 } else { 1.0 };
            shown.decks[k] = Told {
                playing: deck.is_playing(), at: deck.position_seconds(), speed: if deck.is_playing() { way * deck.tempo_ratio() } else { 0.0 },
                bpm: deck.effective_bpm(), cue: deck.cue_point() * seconds,
                marks: std::array::from_fn(|m| deck.memory_cue(m).map(|f| f * seconds)),
                turn: (from * seconds, to * seconds), beats: deck.loop_beats(), turning: deck.loop_enabled(),
                level: fall(shown.decks[k].level, peak),
            };
        }
    }
}

/// The headphones' place in the ring, kept by the callback of their device.
#[derive(Debug, Default)]
pub struct Ear { at: Option<f64> }

impl Ear {
    /// The next of what the headphones hear, for a device at `rate`. Two devices never have quite the same clock: this one
    /// goes a hair faster or slower to stay as far behind as it should.
    pub fn fill(&mut self, stereo: &mut [f32], rate: u32) {
        stereo.fill(0.0);
        let booth = booth();
        let from = booth.rate();
        if from == 0 || rate == 0 { self.at = None; return; }
        let (ring, frames) = (&booth.ring, stereo.len() / 2);
        let written = ring.written.load(Acquire) as f64;
        let step = f64::from(from) / f64::from(rate);
        let need = frames as f64 * step;
        let behind = 1.5 * (f64::from(ring.block.load(Relaxed)) + need) + 96.0;
        let mut at = self.at.filter(|at| written - at > need + 2.0 && written - at < 4.0 * behind).unwrap_or(written - behind);
        if at < 0.0 { return; }
        let step = step * (1.0 + 0.002 * ((written - at - behind) / behind).clamp(-1.0, 1.0));
        for frame in stereo.chunks_exact_mut(2) {
            let (k, part) = (at.floor(), at.fract() as f32);
            let (a, b) = (ring.get(k as u64), ring.get(k as u64 + 1));
            for side in 0..2 { frame[side] = a[side] + (b[side] - a[side]) * part; }
            at += step;
        }
        self.at = Some(at);
    }
}

#[cfg(test)]
pub(crate) static ALONE: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;
    use os_dj::{DeckCommand, Grid, MixerCommand, Track};

    fn steady(value: f32, rate: u32) -> Track { let n = 4 * rate as usize; Track::new([vec![value; n], vec![value; n]], rate, Grid::new(0.0, 120.0)) }
    fn deck(k: u8, command: DeckCommand) -> Command { Command::Deck { deck: k, command } }

    #[test]
    fn two_records_join_the_song_and_the_headphones_hear_their_own() {
        let _alone = held(&ALONE);
        let booth = booth();
        let mut out = vec![0.0f32; 1024];
        booth.add(&mut out, 2);
        assert!(!booth.is_open() && booth.rate() == 0 && out.iter().all(|x| *x == 0.0) && !booth.send(deck(0, DeckCommand::Play)));
        booth.open(48_000);
        booth.put_on(0, Deck::new(steady(0.2, 48_000), 48_000), false);
        booth.put_on(1, Deck::new(steady(0.1, 48_000), 48_000), false);
        for command in [deck(0, DeckCommand::Play), deck(1, DeckCommand::Play), Command::Mixer(MixerCommand::CueMonitor { deck: 1, on: true })] { assert!(booth.send(command)); }
        let mut ear = Ear::default();
        let mut head = vec![0.0f32; 1024];
        for _ in 0..12 { out.fill(0.5); booth.add(&mut out, 2); ear.fill(&mut head, 48_000); }
        assert!((out[1000] - 0.7).abs() < 1e-4, "the song and the first record: {}", out[1000]);
        assert!((head[1000] - 0.1).abs() < 1e-4, "the second is heard by the DJ alone: {}", head[1000]);
        let shown = booth.shown();
        assert!(shown.when.is_some() && shown.decks.iter().all(|d| d.playing && d.speed == 1.0 && (d.bpm - 120.0).abs() < 1e-9));
        assert!((shown.decks[0].at - 12.0 * 512.0 / 48_000.0).abs() < 1e-6, "{}", shown.decks[0].at);
        let changed = booth.changed();
        assert!(changed.len() == 2 && changed.iter().all(|c| c.at == 0 && c.was.track().is_none()) && booth.changed().is_empty());
        // A wider device has them on its first pair.
        let mut wide = vec![0.0f32; 4 * 512];
        booth.add(&mut wide, 4);
        assert!((wide[4 * 500] - 0.2).abs() < 1e-4 && wide[4 * 500 + 2] == 0.0);
        let (take, frames) = booth.close().expect("what was done");
        assert_eq!((take.len(), frames), (3, 13 * 512));
        assert!(!booth.is_open() && booth.shown().when.is_none());
    }

    #[test]
    fn two_loud_records_stay_under_the_ceiling() {
        let _alone = held(&ALONE);
        let booth = booth();
        booth.open(48_000);
        for k in 0..2 { booth.put_on(k, Deck::new(steady(0.9, 48_000), 48_000), false); booth.send(deck(k as u8, DeckCommand::Play)); }
        booth.send(Command::Mixer(MixerCommand::Crossfade(0.5)));
        let mut most = 0.0f32;
        let mut out = vec![0.0f32; 512];
        for _ in 0..40 { out.fill(0.0); booth.add(&mut out, 2); most = out.iter().fold(most, |m, x| m.max(x.abs())); }
        assert!(most <= CEILING + 1e-6 && most > 0.9, "{most}");
        booth.close();
    }

    #[test]
    fn headphones_on_another_clock_neither_run_dry_nor_fall_behind() {
        let _alone = held(&ALONE);
        let booth = booth();
        booth.open(48_000);
        let n = 30 * 48_000;
        let tone: Vec<f32> = (0..n).map(|i| 0.5 * (i as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin()).collect();
        booth.put_on(0, Deck::new(Track::new([tone.clone(), tone], 48_000, Grid::new(0.0, 120.0)), 48_000), false);
        booth.send(deck(0, DeckCommand::Play));
        booth.send(Command::Mixer(MixerCommand::CueMonitor { deck: 0, on: true }));
        // The other device says 44.1 kHz and is three hundredths of a percent fast.
        let (mut ear, mut out, mut head) = (Ear::default(), vec![0.0f32; 512], vec![0.0f32; 512]);
        let (mut due, mut was, mut worst) = (0.0f64, 0.0f32, 0.0f32);
        for block in 0..5_000 {
            booth.add(&mut out, 2);
            due += 256.0 / 48_000.0 * 44_100.0 * 1.000_3;
            while due >= 256.0 {
                due -= 256.0;
                ear.fill(&mut head, 44_100);
                for frame in head.chunks_exact(2) { if block > 20 { worst = worst.max((frame[0] - was).abs()); } was = frame[0]; }
            }
        }
        // A tone of 440 Hz never moves more than this from one sample to the next: nothing was skipped or said twice.
        assert!(worst < 0.5 * 440.0 * std::f32::consts::TAU / 44_100.0 * 1.05, "{worst}");
        booth.close();
    }
}
