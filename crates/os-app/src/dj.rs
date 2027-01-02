// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! The DJ mode: two records, a mixer between them, and one's songs beneath. What plays together is in time from its first beat,
//! the songs that go well together are shown, and one button mixes the next one in. All that is done is remembered, so the
//! whole set can be laid into the Playlist afterwards, each record where it was played.

mod console;
mod set;
pub(crate) mod shelf;
#[cfg(test)]
mod tests;
mod view;

use std::cell::Cell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{mpsc, Arc};
use std::time::Instant;

use os_dj::{Analysis, Command, CrossfaderCurve, Deck, DeckCommand, EqBand, MixerCommand, PitchRange, Track};
use os_session::booth::{booth, Shown, Told};
use os_stems::Stem;
use os_ui::Rect;

use crate::{
    app::{Action, App, State},
    history,
    playlist::{self as pl, Cmd, Mark, PItem, Popup},
    prefs::language::Language,
    voice_out,
};
pub(crate) use set::Part;
use console::{Console, Job, Lesson, Move};
use set::{Piece, Put, Setup};
pub(crate) use shelf::KINDS;
use shelf::{Shelf, Song};
pub(crate) use view::paint;

/// The output of the headphones, by its name.
const PHONES: &str = "dj_headphones";
const BANDS: [EqBand; 3] = [EqBand::Low, EqBand::Mid, EqBand::High];
/// The loops one can choose, in beats, and how far a jump goes.
pub(crate) const TURNS: [f64; 6] = [0.5, 1.0, 2.0, 4.0, 8.0, 16.0];
const JUMP: f64 = 4.0;
/// Seconds of a record that go by in one turn of it: thirty-three and a third a minute.
pub(crate) const TURN: f32 = 1.8;
/// How long a song is mixed into the next one, and at what beats that begins.
const BLEND: f64 = 32.0;
const PHRASE: f64 = 16.0;
/// The parts of a song, as the splitter calls them.
pub(crate) const PARTS: [(Stem, &str); 4] = [(Stem::Vocals, "Voice"), (Stem::Drums, "Drums"), (Stem::Bass, "Bass"), (Stem::Other, "Other")];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Page { Marks, Turns, Parts, Effects }
pub(crate) const PAGES: [(Page, &str); 4] = [(Page::Marks, "Cues"), (Page::Turns, "Loop"), (Page::Parts, "Parts"), (Page::Effects, "FX")];
/// What is thrown on a record: four that stay until they are pressed again, two that last as long as they are held, and two ends.
pub(crate) const EFFECTS: [&str; 8] = ["Echo", "Reverb", "Flanger", "Gate", "Roll ½", "Roll ¼", "Brake", "Spin back"];
/// How many beats the two rolls go round over.
const ROLLS: [f64; 2] = [0.5, 0.25];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    /// In and out of it.
    Open,
    /// The shelf: songs from the disk, the search, those that go well first, a song by its place in what is shown.
    Add, Find, Match, Row(usize), On(usize, usize), Forget(usize),
    Play(usize), Cue(usize), Sync(usize), Lock(usize), Ear(usize), Page(usize, Page), Pad(usize, usize), Clear(usize, usize),
    /// What is to be put right about a song's beats, and how far its pitch goes.
    Tempo(usize), Times(usize, bool), Later(usize, bool), Range(usize, u8),
    /// What one takes hold of.
    Fader(usize), Band(usize, usize), Filter(usize), Pitch(usize), Cross, Wave(usize), Whole(usize), Dish(usize),
    /// The next song is mixed in, now or always.
    Blend, Auto,
    Phones, Out(usize),
    /// The console: what can be chosen about it, its tempo faders the other way round, and setting one up.
    Console, Turned, Lesson, Skip, Done,
    /// The keys are shown on what they do.
    Letters,
    /// The set goes into the Playlist.
    Keep,
}

/// A record on a deck.
pub(crate) struct Record { pub song: Song, pub track: Track, pub look: Analysis, pub parts: Vec<PathBuf> }

/// A song on its way to a deck.
struct Coming { path: PathBuf, ready: mpsc::Receiver<Result<Box<Record>, String>> }

/// A song that is taken apart. `done` counts to a thousand.
struct Splitting { path: PathBuf, done: Arc<AtomicU32>, stop: Arc<AtomicBool>, ready: mpsc::Receiver<Result<(Track, Vec<PathBuf>, tempfile::TempDir), String>> }

impl Drop for Splitting { fn drop(&mut self) { self.stop.store(true, Relaxed); } }

pub(crate) struct Side {
    pub record: Option<Record>,
    coming: Option<Coming>,
    /// It plays as soon as it is there.
    eager: bool,
    splitting: Option<Splitting>,
    /// The stems lie there as long as the record does.
    _stems: Option<tempfile::TempDir>,
    pub fader: f32,
    pub bands: [f32; 3],
    pub dead: [bool; 3],
    pub filter: f32,
    pub pitch: f32,
    pub range: PitchRange,
    pub lock: bool,
    pub sync: bool,
    pub ear: bool,
    pub page: Page,
    pub parts: [bool; 4],
    pub effects: [bool; 4],
    /// The roll that is held.
    pub roll: Option<usize>,
}

impl Side {
    fn new() -> Side {
        Side {
            record: None, coming: None, eager: false, splitting: None, _stems: None, fader: 1.0, bands: [0.0; 3], dead: [false; 3], filter: 0.0, pitch: 0.0, range: PitchRange::Eight,
            lock: true, sync: true, ear: false, page: Page::Marks, parts: [true; 4], effects: [false; 4], roll: None,
        }
    }

    fn setup(&self) -> Setup { Setup { pitch: self.pitch, range: self.range, lock: self.lock, bands: self.bands, dead: self.dead, filter: self.filter, effects: self.effects, from: None, going: false } }

    /// What its fader lets through: as an ear hears it, and every song as loud as the others.
    fn gain(&self) -> f32 { self.fader * self.fader * 10f32.powf(self.record.as_ref().map_or(0.0, |r| r.song.trim) / 20.0) }

    pub fn coming(&self) -> bool { self.coming.is_some() }
    pub fn splitting(&self) -> Option<f32> { self.splitting.as_ref().map(|s| s.done.load(Relaxed) as f32 / 1_000.0) }
}

/// One song goes over into the other. `start`: the beat of the first one at which it begins.
pub(crate) struct Blend { pub from: usize, pub start: f64, pub long: f64, pub begun: bool, swapped: bool }

/// A wheel of the console that moved a moment ago: it leans on the record, or holds it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Roll { #[default] No, Leans, Holds }

/// What one holds: from where, what it was then, and whether it moved.
struct Hand { act: Act, from: (f32, f32), was: f64, moved: bool }

/// The set on its way into the Playlist.
struct Keeping { done: Arc<AtomicU32>, stop: Arc<AtomicBool>, ready: mpsc::Receiver<(Vec<Part>, Result<Vec<Piece>, String>)> }

impl Drop for Keeping { fn drop(&mut self) { self.stop.store(true, Relaxed); } }

pub(crate) struct Dj {
    pub shelf: Shelf,
    pub sides: [Side; 2],
    pub cross: f32,
    pub auto: bool,
    pub blend: Option<Blend>,
    pub shown: Shown,
    /// The deck whose tempo the other follows.
    lead: Option<usize>,
    /// What was touched last, and is played by the space bar.
    focus: usize,
    hand: Option<Hand>,
    last: Option<(Act, Instant)>,
    pub typing: bool,
    pub find: String,
    pub matching: bool,
    pub scroll: Cell<f32>,
    pub list: Cell<Rect>,
    pub decks: Cell<[Rect; 2]>,
    /// Pixels to a second of the waves.
    pub wide: Cell<f32>,
    rate: u32,
    /// What was played until now: earlier parts of the set, and the records put on in this one.
    parts: Vec<Part>,
    waiting: VecDeque<Put>,
    puts: Vec<Put>,
    played: Vec<PathBuf>,
    keeping: Option<Keeping>,
    phones: Option<voice_out::Playing>,
    pub console: Option<Console>,
    pub lesson: Option<Lesson>,
    /// The MIDI devices there are.
    pub ports: Vec<String>,
    /// The song that the console's browser stands on, by its place in what is shown.
    pub picked: usize,
    rolling: [Roll; 2],
    /// When each wheel, or the keys that stand for it, last moved.
    rolled: [Option<Instant>; 2],
    /// The keys that play the records are shown on what they do.
    pub letters: bool,
    /// A record is heard for as long as the cue button of the console is down.
    trying: [bool; 2],
    said: Option<(String, Instant)>,
}

fn say(app: &mut App, what: impl Into<String>) { let what = what.into(); if let Some(dj) = app.state.dj.as_deref_mut() { dj.said = Some((what, Instant::now())); } app.invalidate(); }
fn tr(text: &str) -> &str { Language::current().text(text) }
fn deck(k: usize, command: DeckCommand) { booth().send(Command::Deck { deck: k as u8, command }); }
fn desk(command: MixerCommand) { booth().send(Command::Mixer(command)); }

pub(crate) fn shown(s: &State) -> bool { s.dj.is_some() && s.native_view.is_none() }

impl Dj {
    fn new(parts: Vec<Part>) -> Dj {
        Dj {
            shelf: Shelf::open(), sides: [Side::new(), Side::new()], cross: 0.5, auto: false, blend: None, shown: Shown::default(), lead: None, focus: 0, hand: None, last: None,
            typing: false, find: String::new(), matching: false, scroll: Cell::new(0.0), list: Cell::default(), decks: Cell::default(), wide: Cell::new(110.0), rate: 0, parts,
            waiting: VecDeque::new(), puts: Vec::new(), played: Vec::new(), keeping: None, phones: None, console: None, lesson: None, ports: Vec::new(), picked: 0, rolling: [Roll::No; 2], rolled: [None; 2], letters: false, trying: [false; 2], said: None,
        }
    }

    pub fn told(&self, k: usize) -> Told { self.shown.decks[k] }
    pub fn said(&self) -> Option<&str> { self.said.as_ref().filter(|s| s.1.elapsed().as_secs_f32() < 6.0).map(|s| s.0.as_str()) }
    pub fn keeping(&self) -> Option<f32> { self.keeping.as_ref().map(|k| k.done.load(Relaxed) as f32 / 1_000.0) }
    /// Whether anything was played that can be kept.
    pub fn something(&self) -> bool { !self.played.is_empty() || !self.parts.is_empty() }

    /// Where the needle is now, in seconds of the record: as the device said last, and on from there.
    pub fn needle(&self, k: usize) -> f64 {
        let told = self.told(k);
        let on = self.shown.when.map_or(0.0, |w| w.elapsed().as_secs_f64().min(0.06));
        let at = told.at + told.speed * on;
        if told.turning && told.turn.1 > told.turn.0 && at > told.turn.1 { at - (told.turn.1 - told.turn.0) } else { at }
    }

    /// The same in beats, from the bar that all the others are counted from.
    pub fn beat(&self, k: usize) -> f64 { self.sides[k].record.as_ref().map_or(0.0, |r| (self.needle(k) - r.song.first) * r.song.bpm / 60.0) }

    /// The deck that is heard: the one that plays, or the louder of two.
    pub fn heard(&self) -> Option<usize> {
        match (self.told(0).playing, self.told(1).playing) { (true, true) => Some(usize::from(self.cross > 0.5)), (true, _) => Some(0), (_, true) => Some(1), _ => None }
    }

    /// The songs that are shown, in their order: what was typed is in their names; those that go well with the one that is heard
    /// come first, if one wants them to.
    pub fn rows(&self) -> Vec<usize> {
        let words: Vec<String> = self.find.to_lowercase().split_whitespace().map(str::to_owned).collect();
        let mut rows: Vec<usize> = (0..self.shelf.songs.len()).filter(|&k| { let name = self.shelf.songs[k].name.to_lowercase(); words.iter().all(|w| name.contains(w.as_str())) }).collect();
        if self.matching { rows.sort_by_key(|&k| !self.goes(k)); }
        rows
    }

    /// Whether a song goes well with the one that is heard.
    pub fn goes(&self, song: usize) -> bool {
        let Some((k, r)) = self.heard().and_then(|k| self.sides[k].record.as_ref().map(|r| (k, r))) else { return false };
        self.shelf.songs[song].path != r.song.path && self.shelf.songs[song].goes_with(self.told(k).bpm, r.song.key())
    }

    /// What comes next by itself: the first song shown that was not played and lies on no deck.
    fn next(&self) -> Option<usize> {
        let rows = self.rows();
        let free = |k: &usize| { let s = &self.shelf.songs[*k]; !s.broken && !self.sides.iter().any(|side| side.record.as_ref().is_some_and(|r| r.song.path == s.path)) };
        rows.iter().copied().filter(free).find(|k| !self.played.contains(&self.shelf.songs[*k].path)).or_else(|| rows.iter().copied().find(free))
    }

    fn send_volume(&self, k: usize) { desk(MixerCommand::DeckVolume { deck: k as u8, gain: self.sides[k].gain().min(2.0) }); }
    fn send_band(&self, k: usize, b: usize) {
        deck(k, DeckCommand::EqGain { band: BANDS[b], db: set::band_db(self.sides[k].bands[b]) });
        deck(k, DeckCommand::EqKill { band: BANDS[b], on: self.sides[k].dead[b] });
    }
    fn send_filter(&self, k: usize) {
        let (kind, hz) = set::filter(self.sides[k].filter);
        deck(k, DeckCommand::FilterCutoff(hz));
        deck(k, DeckCommand::FilterKind(kind));
    }

    /// The mixer as it stands here.
    fn send_all(&self) {
        desk(MixerCommand::CrossfaderCurve(CrossfaderCurve::Cut));
        desk(MixerCommand::Crossfade(self.cross));
        for (k, side) in self.sides.iter().enumerate() {
            self.send_volume(k);
            desk(MixerCommand::CueMonitor { deck: k as u8, on: side.ear });
        }
    }

    /// A record goes to its deck, and into the book of the set.
    fn put(&mut self, k: usize, setup: Setup, same: bool) {
        let Some(r) = &self.sides[k].record else { return };
        booth().put_on(k, setup.dress(&r.song, r.track.clone(), self.rate), same);
        self.waiting.push_back(Put { at: 0, deck: k, song: r.song.clone(), setup, parts: r.parts.clone(), same });
    }

    /// The device gave way to another, or the set is over: what was done is put by.
    fn end_part(&mut self) {
        self.settle();
        let Some((take, frames)) = booth().close() else { return };
        let puts = std::mem::take(&mut self.puts);
        self.waiting.clear();
        if puts.is_empty() || frames == 0 { return; }
        self.parts.push(Part { take, rate: self.rate, frames, puts });
    }

    /// The records that arrived on their decks, and when.
    fn settle(&mut self) {
        for c in booth().changed() {
            if let Some(at) = self.waiting.iter().position(|p| p.deck == c.deck) && let Some(mut put) = self.waiting.remove(at) { put.at = c.at; self.puts.push(put); }
        }
    }

    /// A sound device at `rate`: the records go on where they were.
    fn begin(&mut self, rate: u32) {
        let was = self.shown;
        self.end_part();
        booth().open(rate);
        self.rate = rate;
        self.send_all();
        for k in 0..2 {
            let setup = Setup { from: was.when.map(|_| was.decks[k].at), going: was.decks[k].playing, ..self.sides[k].setup() };
            self.put(k, setup, false);
            self.send_parts(k);
        }
        self.lead = None;
    }

    fn send_parts(&self, k: usize) {
        if self.sides[k].record.as_ref().is_some_and(|r| !r.parts.is_empty()) {
            for (p, on) in self.sides[k].parts.iter().enumerate() { deck(k, DeckCommand::PartGain { part: p as u8, gain: if *on { 1.0 } else { 0.0 } }); }
        }
    }

    /// The other deck leads, or nobody. The tempo a deck had under the lead of another stays its own.
    fn follow(&mut self, k: usize, lead: bool) {
        let other = 1 - k;
        if lead {
            self.lead = Some(other);
            deck(k, DeckCommand::PitchRange(PitchRange::Fifty));
            desk(MixerCommand::Sync { master: other as u8, slave: k as u8, tempo: true, phase: true });
        } else {
            desk(MixerCommand::Unsync { slave: k as u8 });
            if let Some(r) = &self.sides[k].record {
                let pitch = ((self.told(k).bpm / r.song.bpm.max(1.0) - 1.0) * 100.0) as f32;
                if self.told(k).bpm > 0.0 { self.sides[k].pitch = pitch; }
            }
            let side = &mut self.sides[k];
            if f64::from(side.pitch.abs()) > side.range.percent() { side.range = if side.pitch.abs() <= 16.0 { PitchRange::Sixteen } else { PitchRange::Fifty }; }
            deck(k, DeckCommand::PitchRange(side.range));
            deck(k, DeckCommand::PitchPercent(side.pitch));
        }
    }

    fn play(&mut self, k: usize) {
        self.focus = k;
        // Who presses play while a song is being brought means that one.
        if self.sides[k].coming.is_some() && !self.told(k).playing { self.sides[k].eager = !self.sides[k].eager; return; }
        if self.sides[k].record.is_none() { return; }
        let other = 1 - k;
        if self.told(k).playing {
            deck(k, DeckCommand::Pause);
            if self.lead == Some(k) { self.lead = None; self.follow(other, false); }
            return;
        }
        if let Some(r) = &self.sides[k].record { let path = r.song.path.clone(); if !self.played.contains(&path) { self.played.push(path); } }
        if self.sides[k].sync && self.told(other).playing {
            // In time with the one that plays, and on the same beat of its bar.
            let share = self.share(k);
            let (now, own) = ((self.beat(other) * share).rem_euclid(4.0), self.beat(k));
            let on = (now - own).rem_euclid(4.0);
            let to = if on > 2.0 && own + on - 4.0 >= 0.0 { own + on - 4.0 } else { own + on };
            self.follow(k, true);
            deck(k, DeckCommand::SeekBeat(to as f32));
        } else {
            self.follow(k, false);
            self.lead = Some(k);
        }
        deck(k, DeckCommand::Play);
    }

    /// Beats of deck `k` to one of the other: a half or two between a slow song and a fast one.
    fn share(&self, k: usize) -> f64 {
        let (Some(a), Some(b)) = (&self.sides[k].record, &self.sides[1 - k].record) else { return 1.0 };
        let of = a.song.bpm / if self.told(1 - k).bpm > 0.0 { self.told(1 - k).bpm } else { b.song.bpm };
        if of.is_finite() && of > 0.0 { of.log2().round().exp2() } else { 1.0 }
    }

    fn cue(&mut self, k: usize) -> bool {
        let told = self.told(k);
        if self.sides[k].record.is_none() { return false; }
        self.focus = k;
        if told.playing {
            deck(k, DeckCommand::Cue);
            if self.lead == Some(k) { self.lead = None; self.follow(1 - k, false); }
            false
        } else if (told.at - told.cue).abs() > 0.02 { deck(k, DeckCommand::SetCuePoint); false }
        // At its place already: it is heard for as long as one holds the button.
        else { deck(k, DeckCommand::Play); true }
    }

    fn pad(&mut self, k: usize, pad: usize) {
        let (Some(r), told) = (&self.sides[k].record, self.told(k)) else { return };
        self.focus = k;
        match self.sides[k].page {
            Page::Marks => {
                if told.marks[pad].is_some() {
                    if !told.playing && self.played.last() != Some(&r.song.path) { self.played.push(r.song.path.clone()); }
                    deck(k, DeckCommand::HotCue(pad as u8));
                } else {
                    deck(k, DeckCommand::SetMemoryCue(pad as u8));
                    let (path, at) = (r.song.path.clone(), told.at);
                    self.shelf.change(&path, |s| s.marks[pad] = Some(at));
                    if let Some(r) = &mut self.sides[k].record { r.song.marks[pad] = Some(at); }
                }
            }
            Page::Turns => match pad {
                0..6 if told.turning && (told.beats - TURNS[pad]).abs() < 1e-6 => deck(k, DeckCommand::LoopOff),
                0..6 if told.turning => deck(k, DeckCommand::LoopLength(TURNS[pad] as f32)),
                0..6 => deck(k, DeckCommand::LoopSet(TURNS[pad] as f32)),
                _ => deck(k, DeckCommand::BeatJump(if pad == 6 { -JUMP } else { JUMP } as f32)),
            },
            Page::Parts => if pad < 4 && !r.parts.is_empty() {
                let on = !self.sides[k].parts[pad];
                self.sides[k].parts[pad] = on;
                deck(k, DeckCommand::PartGain { part: pad as u8, gain: if on { 1.0 } else { 0.0 } });
            },
            Page::Effects => match pad {
                0..4 => { self.sides[k].effects[pad] = !self.sides[k].effects[pad]; deck(k, DeckCommand::Effect { which: pad as u8, on: self.sides[k].effects[pad] }); }
                4 | 5 => { let to = (self.sides[k].roll != Some(pad)).then_some(pad); self.roll(k, to); }
                _ if told.playing => {
                    self.blend = None;
                    deck(k, if pad == 6 { DeckCommand::Brake } else { DeckCommand::SpinBack });
                    if self.lead == Some(k) { self.lead = None; self.follow(1 - k, false); }
                }
                _ => {}
            },
        }
    }

    /// The record goes round over half a beat or a quarter of one while the song goes on underneath, and is back in it after.
    fn roll(&mut self, k: usize, pad: Option<usize>) {
        if self.sides[k].roll == pad { return; }
        if self.sides[k].roll.is_some() { deck(k, DeckCommand::LoopOn(false)); deck(k, DeckCommand::Slip(false)); }
        if let Some(pad) = pad { deck(k, DeckCommand::Slip(true)); deck(k, DeckCommand::LoopSet(ROLLS[pad - 4] as f32)); }
        self.sides[k].roll = pad;
    }

    /// The beats of a song were counted wrong: what is put right here is right from now on.
    fn recount(&mut self, k: usize, with: impl Fn(&mut Song)) {
        let Some(r) = &mut self.sides[k].record else { return };
        with(&mut r.song);
        r.track.grid = r.song.grid(r.track.rate);
        let (path, song) = (r.song.path.clone(), r.song.clone());
        self.shelf.change(&path, |s| (s.bpm, s.first) = (song.bpm, song.first));
        self.put(k, self.sides[k].setup(), true);
    }

    /// From the song that is heard into the other, at its next phrase.
    fn blend(&mut self) -> Result<(), &'static str> {
        let from = self.heard().ok_or("Play a song first")?;
        let to = 1 - from;
        if self.sides[to].record.is_none() { return Err("Put the next song on the other deck"); }
        let (now, left) = (self.beat(from), self.left(from));
        let start = ((now + 0.5) / PHRASE).ceil() * PHRASE;
        // Near the end there is no time for a whole one.
        let (start, long) = if left < start - now + BLEND + 1.0 { let start = ((now + 0.25) / 4.0).ceil() * 4.0; (start, ((left - (start - now)) / 4.0).floor().max(1.0) * 4.0) } else { (start, BLEND) };
        self.blend = Some(Blend { from, start, long: long.min(BLEND), begun: false, swapped: false });
        Ok(())
    }

    /// The beats that are left of a record.
    fn left(&self, k: usize) -> f64 { self.sides[k].record.as_ref().map_or(0.0, |r| (r.song.seconds - self.needle(k)) * r.song.bpm / 60.0) }

    fn step_blend(&mut self) {
        let Some(b) = &self.blend else { return };
        let (from, to, start, long, begun, swapped) = (b.from, 1 - b.from, b.start, b.long, b.begun, b.swapped);
        // Somebody stopped one of them: it is theirs again.
        if !self.told(from).playing && !(begun && self.beat(from) > start + 0.8 * long) { self.blend = None; return; }
        let at = self.beat(from);
        if !begun {
            if at < start - 0.02 { return; }
            self.sides[to].dead[0] = true;
            self.send_band(to, 0);
            self.sides[to].fader = 1.0;
            self.send_volume(to);
            self.cross = if to == 1 { 0.0 } else { 1.0 };
            desk(MixerCommand::Crossfade(self.cross));
            if !self.told(to).playing { self.play(to); }
            if let Some(b) = &mut self.blend { b.begun = true; }
            return;
        }
        let u = if self.told(from).playing { ((at - start) / long).clamp(0.0, 1.0) as f32 } else { 1.0 };
        // Both are there for the middle half of it; the lows change hands in its middle, since two of them never go together.
        self.cross = if to == 1 { u } else { 1.0 - u };
        desk(MixerCommand::Crossfade(self.cross));
        if u >= 0.5 && !swapped {
            (self.sides[to].dead[0], self.sides[from].dead[0]) = (false, true);
            self.send_band(to, 0);
            self.send_band(from, 0);
            if let Some(b) = &mut self.blend { b.swapped = true; }
        }
        if u >= 1.0 {
            deck(from, DeckCommand::Pause);
            self.sides[from].dead[0] = false;
            self.send_band(from, 0);
            self.follow(to, false);
            (self.lead, self.focus, self.blend) = (Some(to), to, None);
        }
    }
}

impl Dj {
    /// How much faster or slower a record plays than it was made, in percent.
    fn pitch_now(&self, k: usize) -> f32 {
        match &self.sides[k].record { Some(r) if self.told(k).bpm > 0.0 => ((self.told(k).bpm / r.song.bpm.max(1.0) - 1.0) * 100.0) as f32, _ => self.sides[k].pitch }
    }

    /// The tempo fader of the console. It takes hold of the tempo where it meets it, so nothing jumps.
    fn tempo_fader(&mut self, k: usize, at: f32) {
        let (now, most, follows) = (self.pitch_now(k), self.sides[k].range.percent() as f32, self.lead == Some(1 - k) && self.told(k).playing);
        let Some(c) = &mut self.console else { return };
        let v = 2.0 * at - 1.0;
        let to = if v.abs() < 0.012 { 0.0 } else { v * most };
        let was = c.fader[k].replace(to);
        // Under the lead of the other record it says nothing.
        if follows { c.met[k] = false; return; }
        if !c.met[k] { c.met[k] = (to - now).abs() < 0.04 * most || was.is_some_and(|b| (b - now) * (to - now) <= 0.0); }
        if c.met[k] { self.sides[k].pitch = to; deck(k, DeckCommand::PitchPercent(to)); }
    }

    /// The wheel of the console turns by so many seconds of the record: under a hand the record goes with it, and one that
    /// plays by itself is only pushed or held back a little.
    fn wheel(&mut self, k: usize, by: f32) {
        let playing = self.told(k).playing;
        let Some(c) = &mut self.console else { return };
        if self.sides[k].record.is_none() { return; }
        self.rolled[k] = Some(Instant::now());
        if c.touched[k] && c.vinyl[k] { deck(k, DeckCommand::Turn(by)); return; }
        if playing && (!c.vinyl[k] || c.feels(k)) { self.rolling[k] = Roll::Leans; deck(k, DeckCommand::Nudge((60.0 * by).clamp(-1.0, 1.0))); return; }
        if self.rolling[k] != Roll::Holds { self.rolling[k] = Roll::Holds; self.blend = None; deck(k, DeckCommand::Hold(true)); }
        deck(k, DeckCommand::Turn(by));
    }

    fn touch(&mut self, k: usize, down: bool) {
        let Some(c) = &mut self.console else { return };
        c.touched[k] = down;
        if !c.vinyl[k] || self.sides[k].record.is_none() { return; }
        if down { self.blend = None; self.focus = k; }
        self.rolling[k] = Roll::No;
        deck(k, DeckCommand::Hold(down));
    }

    /// A wheel that came to rest lets go.
    fn rest_wheels(&mut self) {
        for k in 0..2 {
            let still = self.rolled[k].is_none_or(|r| r.elapsed().as_millis() > 110);
            if !still { continue; }
            match std::mem::take(&mut self.rolling[k]) { Roll::No => {} Roll::Leans => deck(k, DeckCommand::Nudge(0.0)), Roll::Holds => deck(k, DeckCommand::Hold(false)) }
        }
    }

    fn browse(&mut self, by: i32) {
        let many = self.rows().len();
        if many == 0 { return; }
        self.picked = (self.picked.min(many - 1) as i32 + by).clamp(0, many as i32 - 1) as usize;
        let (at, list) = (self.picked as f32 * view::ROW, self.list.get());
        // Before it has been drawn the list has no height yet.
        self.scroll.set(self.scroll.get().max(at + view::ROW - list.h.max(view::ROW)).min(at).max(0.0));
    }

    /// Whether the light of a control is on.
    fn lit(&self, job: Job, vinyl: [bool; 2]) -> Option<f32> {
        let on = match job {
            Job::Level(k) => return Some(self.told(k).level.clamp(0.0, 1.0)),
            Job::Play(k) => self.told(k).playing || self.sides[k].eager,
            Job::Cue(k) => self.sides[k].record.is_some() && !self.told(k).playing && (self.told(k).at - self.told(k).cue).abs() < 0.02,
            Job::Sync(k) => self.sides[k].sync,
            Job::Lock(k) => self.sides[k].lock,
            Job::Ear(k) => self.sides[k].ear,
            Job::Vinyl(k) => vinyl[k],
            Job::Loop(k) => self.told(k).turning,
            Job::Mark(k, n) => self.told(k).marks[n].is_some(),
            Job::Turn(k, n) => n < 6 && self.told(k).turning && (self.told(k).beats - TURNS[n]).abs() < 1e-6,
            Job::Part(k, n) => self.sides[k].parts[n] && self.sides[k].record.as_ref().is_some_and(|r| !r.parts.is_empty()),
            Job::Fx(k, n) => if n < 4 { self.sides[k].effects[n] } else { self.sides[k].roll == Some(n) },
            Job::Pad(k, n) => return match self.sides[k].page { Page::Effects => self.lit(Job::Fx(k, n), vinyl), Page::Marks => self.lit(Job::Mark(k, n), vinyl), Page::Turns => self.lit(Job::Turn(k, n), vinyl), Page::Parts if n < 4 => self.lit(Job::Part(k, n), vinyl), Page::Parts => Some(0.0) },
            Job::Page(k, n) => self.sides[k].page as usize == n,
            Job::Auto => self.auto,
            Job::Mix => self.blend.is_some(),
            _ => return None,
        };
        Some(f32::from(u8::from(on)))
    }
}

/// A knob whose middle is nothing stays there when it is near.
fn middle(at: f32) -> f32 { let v = 2.0 * at - 1.0; if v.abs() < 0.035 { 0.0 } else { v } }

/// The picture on the screen of what a control of the console does.
pub(crate) fn shown_as(job: Job) -> Act {
    match job {
        Job::Play(k) => Act::Play(k), Job::Cue(k) => Act::Cue(k), Job::Sync(k) => Act::Sync(k), Job::Ear(k) => Act::Ear(k), Job::Volume(k) => Act::Fader(k), Job::Band(k, b) => Act::Band(k, b),
        Job::Filter(k) => Act::Filter(k), Job::Pitch(k) => Act::Pitch(k), Job::Wheel(k) => Act::Dish(k), Job::Pad(k, n) => Act::Pad(k, n), _ => Act::Cross,
    }
}

/// What the console asks for.
fn obey(app: &mut App, job: Job, how: Move) {
    app.invalidate();
    let Some(dj) = app.state.dj.as_deref_mut() else { return };
    let down = how == Move::Down;
    match (job, how) {
        (Job::Volume(k), Move::At(v)) => { dj.sides[k].fader = v; dj.send_volume(k); }
        (Job::Band(k, b), Move::At(v)) => { dj.sides[k].bands[b] = middle(v); dj.sides[k].dead[b] = v < 0.01; dj.send_band(k, b); }
        (Job::Filter(k), Move::At(v)) => { dj.sides[k].filter = middle(v); dj.send_filter(k); }
        (Job::Pitch(k), Move::At(v)) => dj.tempo_fader(k, v),
        (Job::Cross, Move::At(v)) => { if (v - dj.cross).abs() > 0.02 { dj.blend = None; } dj.cross = v; desk(MixerCommand::Crossfade(v)); }
        (Job::Wheel(k), Move::By(s)) => dj.wheel(k, s),
        (Job::Browse, Move::By(n)) => dj.browse(n as i32),
        (Job::Touch(k), Move::Down | Move::Up) => dj.touch(k, down),
        (Job::Shift(k), Move::Down | Move::Up) => if let Some(c) = &mut dj.console { c.shift[k] = down; },
        (Job::Cue(k), Move::Down) => dj.trying[k] = dj.cue(k),
        (Job::Fx(k, 4 | 5), Move::Up) => dj.roll(k, None),
        (Job::Pad(k, 4 | 5), Move::Up) if dj.sides[k].page == Page::Effects => dj.roll(k, None),
        (Job::Cue(k), Move::Up) => if std::mem::take(&mut dj.trying[k]) { deck(k, DeckCommand::Cue); },
        (_, Move::Down) => push(app, job),
        _ => {}
    }
}

/// A button of the console goes down.
fn push(app: &mut App, job: Job) {
    let Some(dj) = app.state.dj.as_deref_mut() else { return };
    let picked = dj.rows().get(dj.picked).copied();
    match job {
        Job::Play(k) => dj.play(k),
        Job::Sync(k) => act(app, Act::Sync(k)),
        Job::Lock(k) => act(app, Act::Lock(k)),
        Job::Ear(k) => { dj.sides[k].ear = !dj.sides[k].ear; desk(MixerCommand::CueMonitor { deck: k as u8, on: dj.sides[k].ear }); }
        Job::Load(k) => if let Some(song) = picked { load(app, song, k); },
        Job::BrowseIn => if let Some(song) = picked { load_free(app, song); },
        Job::Vinyl(k) => if let Some(c) = &mut dj.console { c.vinyl[k] = !c.vinyl[k]; if !c.vinyl[k] { deck(k, DeckCommand::Hold(false)); } },
        Job::Loop(k) => deck(k, if dj.told(k).turning { DeckCommand::LoopOff } else { DeckCommand::LoopSet(4.0) }),
        Job::LoopIn(k) => deck(k, DeckCommand::LoopIn),
        Job::LoopOut(k) => deck(k, DeckCommand::LoopOut),
        Job::Half(k) => deck(k, DeckCommand::LoopHalve),
        Job::Double(k) => deck(k, DeckCommand::LoopDouble),
        Job::Mark(k, n) => { dj.sides[k].page = Page::Marks; if dj.console.as_ref().is_some_and(|c| c.shift[k]) { act(app, Act::Clear(k, n)); } else { act(app, Act::Pad(k, n)); } }
        Job::Clear(k, n) => act(app, Act::Clear(k, n)),
        Job::Turn(k, n) => { dj.sides[k].page = Page::Turns; act(app, Act::Pad(k, n)); }
        Job::Part(k, n) => { dj.sides[k].page = Page::Parts; act(app, Act::Pad(k, n)); }
        Job::Fx(k, n) => { dj.sides[k].page = Page::Effects; act(app, Act::Pad(k, n)); }
        Job::Pad(k, n) => act(app, Act::Pad(k, n)),
        Job::Page(k, n) => dj.sides[k].page = PAGES[n.min(3)].0,
        Job::Mix => act(app, Act::Blend),
        Job::Auto => act(app, Act::Auto),
        _ => {}
    }
}

/// The messages of MIDI devices: those of the console are for the records, the others go where they always go.
pub(crate) fn midi(app: &mut App, events: Vec<crate::midi_in::Ev>) -> Vec<crate::midi_in::Ev> {
    if !shown(&app.state) { return events; }
    let mut rest = Vec::new();
    for ev in events {
        let Some(dj) = app.state.dj.as_deref_mut() else { rest.push(ev); continue };
        if let Some(lesson) = &mut dj.lesson {
            lesson.hear(&ev.dev, &ev.msg);
            if lesson.asks().is_none() { act(app, Act::Done); }
            app.invalidate();
        } else if let Some(c) = dj.console.as_mut().filter(|c| c.port.as_str() == &*ev.dev) {
            if let Some((job, how)) = c.hear(&ev.msg) { obey(app, job, how); }
        } else { rest.push(ev); }
    }
    rest
}

/// Looks which devices there are, and takes the console that it knows.
fn plug(app: &mut App) {
    let ports: Vec<String> = app.midi.inputs.iter().filter(|i| i.open).map(|i| i.name.clone()).collect();
    let Some(dj) = app.state.dj.as_deref_mut().filter(|d| d.ports != ports) else { return };
    dj.ports = ports;
    if dj.console.as_ref().is_some_and(|c| !dj.ports.contains(&c.port)) { dj.console = None; }
    if dj.console.is_some() || dj.lesson.is_some() { return; }
    let Some((port, map)) = dj.ports.iter().find_map(|p| console::known(p).map(|m| (p.clone(), m))) else { return };
    take(app, port, map);
}

fn take(app: &mut App, port: String, map: console::Map) {
    let Some(dj) = app.state.dj.as_deref_mut() else { return };
    let said = format!("{} is connected.", port);
    dj.console = Some(Console::open(&port, map));
    // Many have a sound card of their own, with the headphones on its second pair.
    if dj.phones.is_none() && crate::prefs::text(PHONES).is_none() {
        let word = port.split_whitespace().last().unwrap_or(&port).to_owned();
        if let Some((name, _)) = voice_out::places().into_iter().find(|(_, p)| p.first == 2 && word.len() > 2 && p.device.contains(&word)) { phones(app, Some(name)); }
    }
    say(app, said);
}

/// The lights of the console say what the screen says.
fn lights(dj: &mut Dj) {
    let Some(mut c) = dj.console.take() else { return };
    let vinyl = c.vinyl;
    c.light(|job| dj.lit(job, vinyl));
    dj.console = Some(c);
}

pub(crate) fn open(app: &mut App) {
    if app.state.dj.is_some() || app.state.stage.is_some() || app.audio_rec.is_some() { return; }
    app.act(Action::Stop);
    app.state.playlist.popup = None;
    let parts = std::mem::take(&mut app.state.dj_set);
    app.state.dj = Some(Box::new(Dj::new(parts)));
    crate::keep_awake::set(crate::keep_awake::Source::Dj, true);
    let name = crate::prefs::text(PHONES).filter(|n| !n.is_empty());
    if name.is_some() { phones(app, name); }
    app.invalidate();
}

fn close(app: &mut App) {
    let Some(mut dj) = app.state.dj.take() else { return };
    crate::keep_awake::set(crate::keep_awake::Source::Dj, false);
    dj.end_part();
    // What was played is still there when one comes back.
    app.state.dj_set = std::mem::take(&mut dj.parts);
    app.invalidate();
}

/// The headphones get an output, or none.
fn phones(app: &mut App, name: Option<String>) {
    let song = app.transport.opened().map(|d| d.name).unwrap_or_default();
    let place = name.as_ref().and_then(|n| voice_out::places().into_iter().find(|(is, _)| is == n)).map(|(_, p)| p);
    let Some(dj) = app.state.dj.as_deref_mut() else { return };
    dj.phones = None;
    match place.map(|p| voice_out::let_out(voice_out::What::Headphones, &p, &song)) { Some(Ok(out)) => dj.phones = Some(out), Some(Err(why)) => say(app, why), None => {} }
}

fn menu(app: &mut App, act: Act, items: Vec<PItem>) {
    let at = app.hits.iter().rev().find(|h| h.action == Action::Dj(act)).map_or(app.mouse, |h| (h.rect.x, h.rect.bottom() + 6.0));
    app.state.playlist.popup = Some(Popup { x: at.0, y: at.1, items, sub: None, scroll: [0; 2], cascade: Vec::new() });
    app.invalidate();
}

fn item(name: impl Into<String>, act: Act) -> PItem { PItem::new(name.into(), Cmd::Press(Box::new(Action::Dj(act)))) }

fn choose_phones(app: &mut App) {
    let now = app.state.dj.as_ref().and_then(|d| d.phones.as_ref()).map(|p| p.name.clone());
    let places = voice_out::places();
    let mut items = vec![item("None", Act::Out(0)).mark(Mark::Radio(now.is_none()))];
    items.extend(places.into_iter().enumerate().map(|(k, (name, _))| { let on = now.as_ref() == Some(&name); item(name, Act::Out(k + 1)).mark(Mark::Radio(on)) }));
    menu(app, Act::Phones, items);
}

/// Songs and folders from the disk.
pub(crate) fn add(app: &mut App, paths: &[PathBuf]) {
    let Some(dj) = app.state.dj.as_deref_mut() else { return };
    let new = dj.shelf.add(paths);
    let empty = dj.sides.iter().all(|s| s.record.is_none() && s.coming.is_none());
    // The first song lies on a deck at once.
    if empty && new > 0 { let first = dj.shelf.songs.len() - new; load(app, first, 0); }
    app.invalidate();
}

pub(crate) fn dropped(app: &mut App, paths: &[PathBuf]) -> bool {
    if !shown(&app.state) { return false; }
    let (x, y) = app.mouse;
    let Some(dj) = app.state.dj.as_deref_mut() else { return false };
    dj.shelf.add(paths);
    let over = dj.decks.get().iter().position(|r| r.contains(x, y));
    let song = paths.first().and_then(|p| dj.shelf.songs.iter().position(|s| s.path == *p));
    if let (Some(k), Some(song)) = (over, song) { load(app, song, k); } else { add(app, paths); }
    app.invalidate();
    true
}

/// Brings a song to a deck. A record that plays is not taken away.
fn load(app: &mut App, song: usize, k: usize) {
    let Some(dj) = app.state.dj.as_deref_mut() else { return };
    let Some(s) = dj.shelf.songs.get(song).cloned() else { return };
    if dj.told(k).playing { return say(app, "This record is playing. Stop it first, or use the other deck."); }
    let (send, ready) = mpsc::channel();
    let path = s.path.clone();
    let begun = std::thread::Builder::new().name("AQUILA DJ record".into()).spawn(move || {
        let _ = send.send(shelf::read(&s.path).map(|track| {
            let (look, heard) = shelf::listen(&track);
            // What was put right by hand stays.
            let mut song = s;
            if !song.heard() { song.learn(&heard); }
            (song.seconds, song.trim, song.look) = (heard.seconds, heard.trim, heard.look);
            Box::new(Record { song, track, look, parts: Vec::new() })
        }));
        os_host::wake();
    });
    if begun.is_ok() { dj.sides[k].coming = Some(Coming { path, ready }); dj.focus = k; }
    app.invalidate();
}

/// On the deck that is free: the one that does not play, the empty one first.
fn load_free(app: &mut App, song: usize) {
    let Some(dj) = app.state.dj.as_deref() else { return };
    let free = |k: usize| !dj.told(k).playing;
    let k = match (free(0), free(1)) { (true, true) => if dj.sides[0].record.is_some() && dj.sides[1].record.is_none() { 1 } else { usize::from(dj.sides[0].record.is_some() && dj.focus == 0) }, (false, true) => 1, _ => 0 };
    load(app, song, k);
}

fn split(app: &mut App, k: usize) {
    use crate::stem_engine::{separate, Progress};
    let Some(dj) = app.state.dj.as_deref_mut() else { return };
    let side = &mut dj.sides[k];
    if side.splitting.is_some() { side.splitting = None; app.invalidate(); return; }
    let Some(r) = side.record.as_ref().filter(|r| r.parts.is_empty()) else { return };
    let (path, grid) = (r.song.path.clone(), r.song.clone());
    let (send, ready) = mpsc::channel();
    let (done, stop) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicBool::new(false)));
    let (told, halt, from) = (done.clone(), stop.clone(), path.clone());
    let begun = std::thread::Builder::new().name("AQUILA DJ parts".into()).spawn(move || {
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get().saturating_sub(2).max(1));
        let tell = |p: Progress| { told.store(match p { Progress::Downloading(now, all) => (300 * now / all.max(1)) as u32, Progress::Separating(v) => 300 + (690.0 * v) as u32, Progress::Heard(..) => return }, Relaxed); os_host::wake(); };
        let made = separate(&from, &PARTS.map(|p| p.0), false, threads, true, &halt, tell).map_err(|e| e.to_string()).and_then(|dir| {
            let files: Vec<PathBuf> = PARTS.iter().map(|p| dir.path().join(format!("{}.wav", p.0.name()))).collect();
            let mut track = set::with_parts(&from, &files)?;
            track.grid = grid.grid(track.rate);
            Ok((track, files, dir))
        });
        let _ = send.send(made);
        os_host::wake();
    });
    if begun.is_ok() { side.splitting = Some(Splitting { path, done, stop, ready }); }
    app.invalidate();
}

fn keep(app: &mut App) {
    let dir = os_session::track_rec::folder(&app.state.session).join(format!("DJ set {}", chrono::Local::now().format("%Y-%m-%d %H-%M-%S")));
    let Some(dj) = app.state.dj.as_deref_mut().filter(|d| d.keeping.is_none() && d.something()) else { return };
    dj.blend = None;
    dj.auto = false;
    dj.end_part();
    let parts = std::mem::take(&mut dj.parts);
    let (send, ready) = mpsc::channel();
    let (done, stop) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicBool::new(false)));
    let (told, halt) = (done.clone(), stop.clone());
    let begun = std::thread::Builder::new().name("AQUILA DJ set".into()).spawn(move || { let made = set::again(&parts, &dir, &halt, &told); let _ = send.send((parts, made)); os_host::wake(); });
    if begun.is_ok() { dj.keeping = Some(Keeping { done, stop, ready }); }
    app.invalidate();
}

/// Lays the set into the Playlist: two tracks, every record where it was played. One step of the history.
fn lay(app: &mut App, pieces: &[Piece]) -> Result<(), String> {
    let first = pieces.first().ok_or("Nothing was heard in this set.")?;
    let s = &mut app.state;
    let alone = crate::new_tracks::empty(s);
    let previous = std::mem::take(&mut s.history);
    if alone { crate::typein::set_tempo(s, first.bpm); }
    let (tempo, ppq) = (s.tempo.max(20.0), f64::from(s.project.ppq));
    let ticks = |seconds: f64| seconds * tempo / 60.0 * ppq;
    // A bar of the first record is a bar of the song.
    let bar = f64::from(s.project.bar_ticks());
    let over = ticks(first.bar).rem_euclid(bar);
    let shift = if over < 1.0 { 0.0 } else { bar - over };
    let free = pl::clips(s).iter().map(|c| c.track + 1).max().unwrap_or(0);
    let mut laid = 0;
    for p in pieces {
        let track = free + p.deck as u16;
        if track >= pl::TRACKS { break; }
        laid += usize::from(pl::add_audio_clip_as(s, &p.file.to_string_lossy(), track, (ticks(p.at) + shift).round() as u32, "DJ set").is_some());
    }
    if laid > 0 { for k in 0..2u16 { if pieces.iter().any(|p| p.deck == usize::from(k)) { pl::rename_track(s, free + k, &format!("{} {}", tr("Record"), k + 1)); } } }
    history::end_sequence(s, previous, "DJ set");
    if laid == 0 { return Err("There is no room for the set in this song.".into()); }
    s.song_mode = true;
    s.message = Some("Your set is in the Playlist, every record where you played it.".into());
    app.sync_live();
    Ok(())
}

pub(crate) fn act(app: &mut App, act: Act) {
    if matches!(act, Act::Open) { return if app.state.dj.is_some() { close(app) } else { open(app) }; }
    app.invalidate();
    let Some(dj) = app.state.dj.as_deref_mut() else { return };
    if !matches!(act, Act::Find) { dj.typing = false; }
    match act {
        Act::Open => {}
        Act::Add => {
            use crate::filedlg::{FileDlg, Mode};
            app.file_dialog(FileDlg::new(Mode::Open, "Add songs", "songs", crate::dialog::Then::DjSongs).filter("Songs", &KINDS).multi());
        }
        Act::Find => dj.typing = true,
        Act::Match => { dj.matching = !dj.matching; dj.scroll.set(0.0); }
        Act::Row(row) => { dj.picked = row; if let Some(song) = dj.rows().get(row).copied() { load_free(app, song); } }
        Act::On(row, k) => if let Some(song) = dj.rows().get(row).copied() { load(app, song, k); },
        Act::Forget(row) => if let Some(song) = dj.rows().get(row).copied() { dj.shelf.forget(song); },
        Act::Play(k) => dj.play(k),
        Act::Cue(k) => { dj.cue(k); }
        Act::Sync(k) => {
            dj.sides[k].sync = !dj.sides[k].sync;
            let both = dj.told(0).playing && dj.told(1).playing;
            if !dj.sides[k].sync { if dj.lead == Some(1 - k) { dj.follow(k, false); } } else if both && dj.lead != Some(k) { dj.follow(k, true); }
        }
        Act::Lock(k) => { dj.sides[k].lock = !dj.sides[k].lock; deck(k, DeckCommand::KeyLock(dj.sides[k].lock)); }
        Act::Ear(k) => {
            dj.sides[k].ear = !dj.sides[k].ear;
            desk(MixerCommand::CueMonitor { deck: k as u8, on: dj.sides[k].ear });
            if dj.sides[k].ear && dj.phones.is_none() { choose_phones(app); }
        }
        Act::Page(k, page) => dj.sides[k].page = page,
        Act::Pad(k, _) if dj.sides[k].page == Page::Parts && dj.sides[k].record.as_ref().is_some_and(|r| r.parts.is_empty()) => split(app, k),
        Act::Pad(k, pad) => dj.pad(k, pad),
        Act::Clear(k, pad) => {
            deck(k, DeckCommand::ClearMemoryCue(pad as u8));
            if let Some(r) = &mut dj.sides[k].record { r.song.marks[pad] = None; let path = r.song.path.clone(); dj.shelf.change(&path, |s| s.marks[pad] = None); }
        }
        Act::Tempo(k) => if dj.sides[k].record.is_some() {
            let range = dj.sides[k].range;
            let mut items = vec![item("Twice as fast", Act::Times(k, true)), item("Half as fast", Act::Times(k, false)), item("The bar begins a beat later", Act::Later(k, true)), item("The bar begins a beat earlier", Act::Later(k, false)), PItem::sep()];
            items.extend([(PitchRange::Eight, 8u8), (PitchRange::Sixteen, 16), (PitchRange::Fifty, 50)].map(|(r, n)| item(format!("± {n} %"), Act::Range(k, n)).mark(Mark::Radio(range == r))));
            menu(app, act, items);
        },
        Act::Times(k, twice) => dj.recount(k, |s| { let to = if twice { s.bpm * 2.0 } else { s.bpm / 2.0 }; if (40.0..=300.0).contains(&to) { s.bpm = to; } }),
        Act::Later(k, later) => dj.recount(k, |s| { let (beat, bar) = (60.0 / s.bpm, 240.0 / s.bpm); s.first = (s.first + if later { beat } else { -beat }).rem_euclid(bar); }),
        Act::Range(k, n) => { dj.sides[k].range = match n { 8 => PitchRange::Eight, 16 => PitchRange::Sixteen, _ => PitchRange::Fifty }; deck(k, DeckCommand::PitchRange(dj.sides[k].range)); }
        Act::Blend => if dj.blend.is_some() { dj.blend = None; } else if let Err(why) = dj.blend() { say(app, why); },
        Act::Auto => {
            dj.auto = !dj.auto;
            if dj.auto && dj.heard().is_none() {
                if let Some(k) = (0..2).find(|k| dj.sides[*k].record.is_some()) { dj.cross = k as f32; desk(MixerCommand::Crossfade(dj.cross)); dj.play(k); } else if let Some(song) = dj.next() { load(app, song, 0); } else { say(app, "Add some songs first"); }
            }
        }
        Act::Phones => choose_phones(app),
        Act::Out(k) => {
            let name = k.checked_sub(1).and_then(|k| voice_out::places().into_iter().nth(k)).map(|(n, _)| n);
            crate::prefs::set_text(PHONES, name.as_deref().unwrap_or_default());
            phones(app, name);
        }
        Act::Console => {
            let Some(c) = &dj.console else { return };
            let (name, turned) = (c.port.clone(), c.turned);
            let items = vec![PItem::new(name, Cmd::Nothing).mark(Mark::Radio(true)), PItem::sep(), item("Its tempo faders go the other way round", Act::Turned).mark(Mark::Check(turned)), item("Set it up by hand…", Act::Lesson)];
            menu(app, act, items);
        }
        Act::Letters => dj.letters = !dj.letters,
        Act::Turned => if let Some(c) = &mut dj.console { c.turned = !c.turned; c.met = [false; 2]; crate::prefs::set_text(console::TURNED, if c.turned { "1" } else { "0" }); },
        Act::Lesson => { dj.console = None; dj.lesson = Some(Lesson::new()); }
        Act::Skip => if let Some(l) = &mut dj.lesson { l.skip(); if l.asks().is_none() { self::act(app, Act::Done); } },
        Act::Done => {
            let made = dj.lesson.take().and_then(Lesson::finish);
            if let Some((port, map)) = made { take(app, port, map); } else { dj.ports.clear(); }
        }
        // Broken off, it gives back what it was given.
        Act::Keep => if let Some(k) = &dj.keeping { k.stop.store(true, Relaxed); } else { keep(app) },
        // These are held and moved.
        Act::Fader(_) | Act::Band(..) | Act::Filter(_) | Act::Pitch(_) | Act::Cross | Act::Wave(_) | Act::Whole(_) | Act::Dish(_) => {}
    }
}

/// How much of the way from one end to the other a point of the mouse is.
fn part(at: f32, from: f32, long: f32) -> f32 { ((at - from) / long.max(1.0)).clamp(0.0, 1.0) }

/// The mouse goes down on something that is held. Whether it was that.
pub(crate) fn press(app: &mut App) -> bool {
    if !shown(&app.state) || app.modal_open() || app.state.playlist.popup.is_some() { return false; }
    let at = app.mouse;
    let Some(Action::Dj(what)) = app.top_hit(at.0, at.1).map(|h| h.action.clone()) else { return false };
    let Some(dj) = app.state.dj.as_deref_mut() else { return false };
    let twice = dj.last.is_some_and(|(a, when)| a == what && when.elapsed().as_millis() < 380);
    dj.last = Some((what, Instant::now()));
    let was = match what {
        Act::Fader(k) => f64::from(dj.sides[k].fader),
        Act::Band(k, b) => f64::from(dj.sides[k].bands[b]),
        Act::Filter(k) => f64::from(dj.sides[k].filter),
        Act::Pitch(k) => f64::from(dj.sides[k].pitch),
        Act::Cross => f64::from(dj.cross),
        Act::Wave(k) | Act::Dish(k) | Act::Whole(k) => {
            if dj.sides[k].record.is_none() { return true; }
            dj.focus = k;
            if !matches!(what, Act::Whole(_)) { dj.blend = None; deck(k, DeckCommand::Hold(true)); }
            dj.needle(k)
        }
        Act::Row(_) => 0.0,
        Act::Cue(k) => { if !dj.cue(k) { app.invalidate(); return true; } 1.0 }
        // A roll lasts as long as it is held.
        Act::Pad(k, pad @ (4 | 5)) if dj.sides[k].page == Page::Effects => { dj.roll(k, Some(pad)); 0.0 }
        _ => return false,
    };
    dj.typing = false;
    if twice {
        // Back to where it was made to stand.
        match what {
            Act::Band(k, b) if dj.sides[k].bands[b] == 0.0 => { dj.sides[k].dead[b] = !dj.sides[k].dead[b]; dj.send_band(k, b); }
            Act::Band(k, b) => { (dj.sides[k].bands[b], dj.sides[k].dead[b]) = (0.0, false); dj.send_band(k, b); }
            Act::Filter(k) => { dj.sides[k].filter = 0.0; dj.send_filter(k); }
            Act::Pitch(k) => { dj.sides[k].pitch = 0.0; deck(k, DeckCommand::PitchPercent(0.0)); }
            Act::Fader(k) => { dj.sides[k].fader = 1.0; dj.send_volume(k); }
            Act::Cross => { dj.cross = 0.5; desk(MixerCommand::Crossfade(0.5)); }
            Act::Row(row) => { act(app, Act::Row(row)); return true; }
            _ => {}
        }
        app.invalidate();
        return true;
    }
    dj.hand = Some(Hand { act: what, from: at, was, moved: false });
    drag(app, at.0, at.1);
    true
}

/// The mouse moves with something in its hand.
pub(crate) fn drag(app: &mut App, x: f32, y: f32) -> bool {
    let rect = match app.state.dj.as_ref().and_then(|d| d.hand.as_ref()) { Some(h) => { let a = Action::Dj(h.act); app.hits.iter().rev().find(|h| h.action == a).map(|h| h.rect).unwrap_or_default() } None => return false };
    let Some(dj) = app.state.dj.as_deref_mut() else { return false };
    let Some(h) = &mut dj.hand else { return false };
    let (dx, dy) = (x - h.from.0, y - h.from.1);
    h.moved |= dx.abs().max(dy.abs()) > 3.0;
    let (act, was, moved) = (h.act, h.was, h.moved);
    let turn = |v: f64| { let v = (v - f64::from(dy) / 75.0).clamp(-1.0, 1.0) as f32; if v.abs() < 0.04 { 0.0 } else { v } };
    match act {
        Act::Fader(k) => { dj.sides[k].fader = 1.0 - part(y, rect.y + 8.0, rect.h - 16.0); dj.send_volume(k); }
        Act::Cross => { let v = part(x, rect.x + 16.0, rect.w - 32.0); dj.cross = if (v - 0.5).abs() < 0.025 { 0.5 } else { v }; dj.blend = None; desk(MixerCommand::Crossfade(dj.cross)); }
        Act::Band(k, b) if moved => { dj.sides[k].bands[b] = turn(was); dj.sides[k].dead[b] = false; dj.send_band(k, b); }
        Act::Filter(k) if moved => { dj.sides[k].filter = turn(was); dj.send_filter(k); }
        Act::Pitch(k) if moved => {
            // One's own hand on it: it follows nobody any more.
            if dj.lead == Some(1 - k) { dj.follow(k, false); }
            let most = dj.sides[k].range.percent();
            dj.sides[k].pitch = (was + f64::from(dy) / f64::from(rect.h.max(40.0)) * 2.0 * most).clamp(-most, most) as f32;
            deck(k, DeckCommand::PitchPercent(dj.sides[k].pitch));
        }
        // Like a hand on the record itself: the wave goes with the mouse, and the record turns with it.
        Act::Wave(k) => deck(k, DeckCommand::Turn((app.mouse.0 - x) / dj.wide.get())),
        Act::Dish(k) => {
            let way = |(px, py): (f32, f32)| (py - rect.cy()).atan2(px - rect.cx());
            let by = way((x, y)) - way(app.mouse);
            let by = by - (by / std::f32::consts::TAU).round() * std::f32::consts::TAU;
            deck(k, DeckCommand::Turn(by / std::f32::consts::TAU * TURN));
        }
        Act::Whole(k) => {
            let Some(r) = &dj.sides[k].record else { return true };
            let to = f64::from(part(x, rect.x, rect.w)) * r.song.seconds;
            // A record that plays jumps by whole bars, and stays in time.
            let bar = 240.0 / r.song.bpm.max(1.0);
            let to = if dj.told(k).playing { let now = dj.needle(k); now + ((to - now) / bar).round() * bar } else { to };
            if !dj.told(k).playing || !moved { deck(k, DeckCommand::SeekSeconds(to.clamp(0.0, r.song.seconds) as f32)); }
        }
        _ => {}
    }
    app.mouse = (x, y);
    app.invalidate();
    true
}

/// What was held is let go.
pub(crate) fn release(app: &mut App) -> bool {
    let (x, y) = app.mouse;
    let Some(dj) = app.state.dj.as_deref_mut() else { return false };
    let Some(h) = dj.hand.take() else { return false };
    match h.act {
        Act::Cue(k) => { deck(k, DeckCommand::Cue); }
        Act::Pad(k, _) => dj.roll(k, None),
        Act::Wave(k) | Act::Dish(k) => deck(k, DeckCommand::Hold(false)),
        Act::Row(row) if h.moved => if let (Some(k), Some(song)) = (dj.decks.get().iter().position(|r| r.contains(x, y)), dj.rows().get(row).copied()) { load(app, song, k); },
        _ => {}
    }
    app.invalidate();
    true
}

/// The song in the hand, on its way to a deck.
pub(crate) fn carried(dj: &Dj) -> Option<&Song> {
    let h = dj.hand.as_ref().filter(|h| h.moved)?;
    let Act::Row(row) = h.act else { return None };
    dj.rows().get(row).map(|&k| &dj.shelf.songs[k])
}

/// The other button: a mark is taken away, a song leaves the list.
pub(crate) fn right(app: &mut App) -> bool {
    if !shown(&app.state) || app.modal_open() || app.state.playlist.popup.is_some() { return false; }
    let (x, y) = app.mouse;
    let Some(Action::Dj(what)) = app.top_hit(x, y).map(|h| h.action.clone()) else { return true };
    match what {
        Act::Pad(k, pad) if app.state.dj.as_ref().is_some_and(|d| d.sides[k].page == Page::Marks && d.told(k).marks[pad].is_some()) => act(app, Act::Clear(k, pad)),
        Act::Row(row) => {
            app.state.playlist.popup = Some(Popup { x, y, items: vec![item("Put it on deck 1", Act::On(row, 0)), item("Put it on deck 2", Act::On(row, 1)), PItem::sep(), item("Take it off the list", Act::Forget(row))], sub: None, scroll: [0; 2], cascade: Vec::new() });
            app.invalidate();
        }
        _ => {}
    }
    true
}

/// Only the list goes by the wheel: nobody turns a knob by accident.
pub(crate) fn wheel(app: &mut App, dy: f32) -> bool {
    if !shown(&app.state) || app.modal_open() || app.state.playlist.popup.is_some() { return false; }
    let (x, y) = app.mouse;
    if let Some(dj) = app.state.dj.as_deref().filter(|d| d.list.get().contains(x, y)) {
        let most = (dj.rows().len() as f32 * view::ROW - dj.list.get().h).max(0.0);
        dj.scroll.set((dj.scroll.get() - 3.0 * dy * view::ROW).clamp(0.0, most));
        app.invalidate();
    }
    true
}

/// The keys that play the records: the left half of the keyboard the first one, the right half the second. What each does is
/// what its picture on the screen does, and two keys beside each other push the record on or hold it back.
pub(crate) const KEYS: [[(&str, Tap); 16]; 2] = [
    [("a", Tap::Is(Act::Play(0))), ("s", Tap::Is(Act::Cue(0))), ("d", Tap::Is(Act::Sync(0))), ("f", Tap::Is(Act::Ear(0))), ("t", Tap::Page), ("c", Tap::Loop), ("z", Tap::Lean(-0.8)), ("x", Tap::Lean(0.8)),
     ("1", Tap::Is(Act::Pad(0, 0))), ("2", Tap::Is(Act::Pad(0, 1))), ("3", Tap::Is(Act::Pad(0, 2))), ("4", Tap::Is(Act::Pad(0, 3))), ("q", Tap::Is(Act::Pad(0, 4))), ("w", Tap::Is(Act::Pad(0, 5))), ("e", Tap::Is(Act::Pad(0, 6))), ("r", Tap::Is(Act::Pad(0, 7)))],
    [("l", Tap::Is(Act::Play(1))), ("k", Tap::Is(Act::Cue(1))), ("j", Tap::Is(Act::Sync(1))), ("h", Tap::Is(Act::Ear(1))), ("y", Tap::Page), ("b", Tap::Loop), ("n", Tap::Lean(-0.8)), ("m", Tap::Lean(0.8)),
     ("7", Tap::Is(Act::Pad(1, 0))), ("8", Tap::Is(Act::Pad(1, 1))), ("9", Tap::Is(Act::Pad(1, 2))), ("0", Tap::Is(Act::Pad(1, 3))), ("u", Tap::Is(Act::Pad(1, 4))), ("i", Tap::Is(Act::Pad(1, 5))), ("o", Tap::Is(Act::Pad(1, 6))), ("p", Tap::Is(Act::Pad(1, 7)))],
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Tap { Is(Act), Page, Loop, Lean(f32) }

fn tap(app: &mut App, k: usize, what: Tap) {
    let Some(dj) = app.state.dj.as_deref_mut() else { return };
    match what {
        Tap::Is(Act::Cue(k)) => { if dj.cue(k) { deck(k, DeckCommand::Cue); } }
        Tap::Is(what) => act(app, what),
        Tap::Page => { let at = PAGES.iter().position(|p| p.0 == dj.sides[k].page).unwrap_or(0); dj.sides[k].page = PAGES[(at + 1) % PAGES.len()].0; }
        Tap::Loop => push(app, Job::Loop(k)),
        Tap::Lean(by) => if dj.told(k).playing { dj.rolled[k] = Some(Instant::now()); dj.rolling[k] = Roll::Leans; deck(k, DeckCommand::Nudge(by)); },
    }
}

pub(crate) fn key(app: &mut App, key: &winit::keyboard::Key) -> bool {
    use winit::keyboard::{Key, NamedKey};
    if !shown(&app.state) || app.modal_open() || app.state.settings.open || app.state.playlist.popup.is_some() { return false; }
    let shift = app.shift;
    let Some(dj) = app.state.dj.as_deref_mut() else { return false };
    if dj.typing {
        match key {
            Key::Named(NamedKey::Escape) => { dj.find.clear(); dj.typing = false; }
            Key::Named(NamedKey::Enter) => dj.typing = false,
            Key::Named(NamedKey::Backspace) => { dj.find.pop(); }
            Key::Named(NamedKey::Space) => dj.find.push(' '),
            Key::Character(c) => dj.find.push_str(c),
            _ => {}
        }
        dj.scroll.set(0.0);
        app.invalidate();
        return true;
    }
    match key {
        Key::Named(NamedKey::Escape) if dj.lesson.is_some() => act(app, Act::Done),
        Key::Named(NamedKey::Escape) => close(app),
        Key::Named(NamedKey::Space) => { let k = match (dj.told(0).playing, dj.told(1).playing) { (true, false) => 0, (false, true) => 1, (true, true) => return true, _ => dj.focus }; dj.play(k); }
        Key::Named(NamedKey::Enter) => act(app, Act::Blend),
        // With Shift the song that is picked goes to that side.
        Key::Named(k @ (NamedKey::ArrowLeft | NamedKey::ArrowRight)) if shift => push(app, Job::Load(usize::from(*k == NamedKey::ArrowRight))),
        Key::Named(k @ (NamedKey::ArrowUp | NamedKey::ArrowDown)) => dj.browse(if *k == NamedKey::ArrowUp { -1 } else { 1 }),
        Key::Named(k @ (NamedKey::ArrowLeft | NamedKey::ArrowRight)) => { dj.cross = (dj.cross + if *k == NamedKey::ArrowLeft { -0.1 } else { 0.1 }).clamp(0.0, 1.0); dj.blend = None; desk(MixerCommand::Crossfade(dj.cross)); }
        Key::Character(c) => {
            let c = c.to_lowercase();
            if let Some((k, what)) = KEYS.iter().enumerate().find_map(|(k, side)| side.iter().find(|t| t.0 == c).map(|t| (k, t.1))) { tap(app, k, what); }
        }
        _ => {}
    }
    app.invalidate();
    true
}

/// Typed letters that come as text and not as keys.
pub(crate) fn typing(s: &State) -> bool { s.dj.as_ref().is_some_and(|d| d.typing) }

pub(crate) fn tick(app: &mut App) {
    if app.state.dj.is_some() { plug(app); }
    if app.state.dj.is_none() { if booth().is_open() && !cfg!(test) { booth().close(); } return; }
    let rate = crate::transport::Transport::device_rate().or_else(|| crate::transport::is_headless().then_some(48_000)).unwrap_or(0);
    let Some(dj) = app.state.dj.as_deref_mut() else { return };
    if dj.keeping.is_none() && rate > 0 && booth().rate() != rate { dj.begin(rate); }
    dj.settle();
    dj.shown = booth().shown();
    let mut moved = dj.shown.decks.iter().any(|d| d.playing) || dj.hand.is_some() || dj.keeping.is_some() || dj.said.is_some();
    // Songs that arrive on the decks.
    let mut wrong = None;
    for k in 0..2 {
        let came = dj.sides[k].coming.as_ref().and_then(|c| match c.ready.try_recv() { Ok(v) => Some(v), Err(mpsc::TryRecvError::Empty) => None, Err(_) => Some(Err(String::new())) });
        moved |= dj.sides[k].coming.is_some() || dj.sides[k].splitting.is_some();
        if let Some(came) = came {
            let path = dj.sides[k].coming.take().map(|c| c.path).unwrap_or_default();
            match came {
                Ok(record) => {
                    let heard = record.song.clone();
                    dj.shelf.change(&path, |s| { s.learn(&heard); });
                    let side = &mut dj.sides[k];
                    (side.record, side.splitting, side._stems, side.parts, side.pitch) = (Some(*record), None, None, [true; 4], 0.0);
                    dj.put(k, dj.sides[k].setup(), false);
                    dj.send_volume(k);
                    if dj.auto && dj.heard().is_none() && dj.blend.is_none() { dj.cross = k as f32; desk(MixerCommand::Crossfade(dj.cross)); dj.sides[k].eager = true; }
                    if std::mem::take(&mut dj.sides[k].eager) { dj.play(k); }
                }
                Err(why) => { dj.shelf.change(&path, |s| s.broken = true); wrong = Some(if why.is_empty() { "This song could not be read.".to_owned() } else { why }); }
            }
        }
        let apart = dj.sides[k].splitting.as_ref().and_then(|s| match s.ready.try_recv() { Ok(v) => Some(v), Err(mpsc::TryRecvError::Empty) => None, Err(_) => Some(Err(String::new())) });
        if let Some(apart) = apart {
            let path = dj.sides[k].splitting.take().map(|s| s.path.clone());
            match apart {
                Ok((track, files, dir)) => if dj.sides[k].record.as_ref().map(|r| &r.song.path) == path.as_ref() {
                    let side = &mut dj.sides[k];
                    if let Some(r) = &mut side.record { (r.track, r.parts) = (track, files); }
                    side._stems = Some(dir);
                    dj.put(k, dj.sides[k].setup(), true);
                    dj.send_parts(k);
                },
                Err(why) => if !why.is_empty() { wrong = Some(why); },
            }
        }
    }
    let calm = dj.sides.iter().all(|s| s.coming.is_none()) && dj.keeping.is_none();
    moved |= dj.shelf.tick(!calm) || dj.shelf.waiting() > 0;
    dj.step_blend();
    dj.rest_wheels();
    lights(dj);
    // A record that came to its end leads nobody.
    if let Some(k) = dj.lead && !dj.told(k).playing && dj.told(1 - k).playing && dj.blend.is_none() { dj.follow(1 - k, false); dj.lead = Some(1 - k); }
    let mut bring = None;
    if dj.auto && dj.blend.is_none() && let Some(k) = dj.heard() && !dj.told(1 - k).playing {
        let other = 1 - k;
        let done = dj.sides[other].record.as_ref().is_none_or(|r| dj.played.contains(&r.song.path));
        if done && dj.sides[other].coming.is_none() { bring = dj.next().map(|song| (song, other)); }
        else if !done && dj.left(k) < BLEND + PHRASE + 4.0 { let _ = dj.blend(); }
    }
    let kept = dj.keeping.as_ref().and_then(|k| k.ready.try_recv().ok());
    if let Some(why) = wrong { say(app, why); }
    if let Some((song, k)) = bring { load(app, song, k); }
    if let Some((parts, made)) = kept {
        if let Some(dj) = app.state.dj.as_deref_mut() { dj.keeping = None; dj.parts = parts; }
        match made.and_then(|pieces| lay(app, &pieces)) {
            Ok(()) => { if let Some(dj) = app.state.dj.as_deref_mut() { dj.parts.clear(); dj.played.clear(); } close(app); }
            Err(why) => if !why.is_empty() { say(app, why); },
        }
    }
    if moved { app.invalidate(); }
}
