// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! The songs a DJ brings. Each is listened to once, on a thread of its own: how fast it is, where its bars begin, its key, how
//! loud it is and what it looks like. All of that stays in `DJ songs.json` of the user's folder, with the marks one set.

use std::path::{Path, PathBuf};
use std::sync::mpsc;

use os_dj::{Analysis, Grid, Track};
use os_immersive::{layout::Layout, loudness::Meter};
use serde::{Deserialize, Serialize};

use crate::loop_key::Key;

/// What is played.
pub(crate) const KINDS: [&str; 7] = ["wav", "aif", "aiff", "flac", "mp3", "ogg", "m4a"];
/// How many heights a song's small picture has.
pub(crate) const WIDE: usize = 160;
/// As loud as every record is made: a little under what is loud today, so two of them have room.
const LOUD: f64 = -11.0;

#[cfg(test)]
thread_local! {
    /// The file of a test. Without one nothing is kept.
    pub(crate) static PLACE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

fn place() -> Option<PathBuf> {
    #[cfg(test)]
    { PLACE.with_borrow(Clone::clone) }
    #[cfg(not(test))]
    { Some(os_paths::user_dir()?.join("DJ songs.json")) }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Song {
    pub path: PathBuf,
    pub name: String,
    pub seconds: f64,
    /// Beats a minute; 0 before it was listened to.
    pub bpm: f64,
    /// Where a bar begins that all the others are counted from, and where the music does (in seconds).
    pub first: f64,
    pub start: f64,
    /// The root of its key, and whether that is a minor one.
    pub key: Option<(u8, bool)>,
    /// How much louder it is made, in dB.
    pub trim: f32,
    pub look: Vec<u8>,
    pub marks: [Option<f64>; 8],
    /// It could not be read.
    pub broken: bool,
}

impl Song {
    pub fn of(path: &Path) -> Song {
        Song { path: path.to_owned(), name: path.file_stem().map(|n| n.to_string_lossy().replace('_', " ").trim().to_owned()).unwrap_or_default(), ..Song::default() }
    }

    pub fn heard(&self) -> bool { self.bpm > 0.0 }
    pub fn key(&self) -> Option<Key> { self.key.map(|(root, minor)| Key { root, minor: Some(minor) }) }
    /// The grid of its beats, as the engine counts it.
    pub fn grid(&self, rate: u32) -> Grid { Grid::new(self.first * f64::from(rate), self.bpm) }

    /// What was heard in it. What one put right by hand stays.
    pub fn learn(&mut self, heard: &Song) {
        let (path, name, marks) = (std::mem::take(&mut self.path), std::mem::take(&mut self.name), self.marks);
        *self = Song { path, name, marks, ..heard.clone() };
    }

    /// Whether it goes on well from a record that plays at `bpm` in `key`: a tempo not far away, and a key beside it on the wheel.
    pub fn goes_with(&self, bpm: f64, key: Option<Key>) -> bool {
        if !self.heard() || bpm <= 0.0 { return false; }
        let far = (self.bpm / bpm).log2();
        let far = (far - far.round()).abs();
        far < 0.09 && match (self.key(), key) { (Some(a), Some(b)) => beside(a, b), _ => true }
    }
}

/// The same number on the wheel that DJs mix by, or the next one of the same letter.
fn beside(a: Key, b: Key) -> bool {
    let read = |k: Key| { let w = k.wheel(); let (n, l) = w.split_at(w.len() - 1); (n.parse::<i32>().unwrap_or(0), l.to_owned()) };
    let ((n, x), (m, y)) = (read(a), read(b));
    let step = (n - m).rem_euclid(12);
    step == 0 || x == y && (step == 1 || step == 11)
}

/// Everything that is to be known of a song, and its picture for the deck.
pub(crate) fn listen(track: &Track) -> (Analysis, Song) {
    let look = os_dj::analyze(track);
    let rate = f64::from(track.rate.max(1));
    let bpm = (look.grid.sanitized().bpm * 100.0).round() / 100.0;
    let beat = 60.0 / bpm;
    let low = look.band(0);
    let at = |seconds: f64| (seconds * look.columns_per_second).max(0.0) as usize;
    // How hard each beat is hit down low: the first of a bar is where the kick is, and where songs begin.
    let most = low.iter().fold(0.0f32, |m, x| m.max(*x)).max(1e-6);
    let origin = look.grid.first / rate;
    let origin = origin - (origin / beat).floor() * beat;
    let count = ((track.seconds() - origin) / beat).floor().max(0.0) as usize;
    let hit = |k: usize| { let (a, b) = (at(origin + k as f64 * beat - 0.02), at(origin + k as f64 * beat + 0.07)); low.get(a..(b + 1).min(low.len())).map_or(0.0, |w| w.iter().fold(0.0f32, |m, x| m.max(*x))) };
    let hits: Vec<f32> = (0..count).map(hit).collect();
    let begins = hits.iter().position(|h| *h > 0.25 * most).unwrap_or(0);
    let mut sums = [0.0f64; 4];
    for (k, h) in hits.iter().enumerate() { sums[k % 4] += f64::from(*h); }
    sums[begins % 4] += 0.12 * sums.iter().sum::<f64>() / 4.0;
    // Where chords change says more than the kick, which is often the same on every beat.
    let one = os_dj::made::first_beat(&track.audio[0], &track.audio[1], track.rate, origin, beat)
        .or_else(|| (0..4).max_by(|a, b| sums[*a].total_cmp(&sums[*b]))).unwrap_or(0);
    let first = origin + one as f64 * beat;
    let first = first - (first / (4.0 * beat)).floor() * 4.0 * beat;
    let loud: Vec<f32> = (0..look.columns).map(|k| (0..3).map(|b| look.band(b).get(k).copied().unwrap_or(0.0)).fold(0.0, f32::max)).collect();
    let sounds = loud.iter().position(|v| *v > 0.06).map_or(0.0, |k| k as f64 / look.columns_per_second.max(1e-9));
    let start = first + ((sounds - first + 0.05) / (4.0 * beat)).floor().max(0.0) * 4.0 * beat;
    // The key, from a dozen places.
    let (left, right) = (&track.audio[0], &track.audio[1]);
    let mut notes = [0.0f64; 12];
    for k in 0..12 {
        let (a, b) = (left.len() * k / 12, left.len() * (k + 1) / 12);
        for (sum, v) in notes.iter_mut().zip(os_dsp::snaptune::chroma_profile(&left[a..b], &right[a..b], track.rate)) { *sum += v; }
    }
    let key = os_dsp::snaptune::estimate_key_with_confidence(notes).filter(|k| k.2 >= 0.5).map(|(root, mode, _)| (root, mode == 2));
    let trim = loudness(left, right, track.rate).map_or(0.0, |is| (LOUD - is).clamp(-8.0, 6.0) as f32);
    let heights = (0..WIDE).map(|k| {
        let (a, b) = (loud.len() * k / WIDE, (loud.len() * (k + 1) / WIDE).max(loud.len() * k / WIDE + 1).min(loud.len()));
        let w = loud.get(a..b).unwrap_or_default();
        (255.0 * (w.iter().map(|x| x * x).sum::<f32>() / w.len().max(1) as f32).sqrt()).min(255.0) as u8
    }).collect();
    (look, Song { seconds: track.seconds(), bpm, first, start, key, trim, look: heights, ..Song::default() })
}

fn loudness(left: &[f32], right: &[f32], rate: u32) -> Option<f64> {
    // The meter counts 48,000 frames a second; a song of another rate is a little off, which nobody hears.
    let _ = rate;
    let mut meter = Meter::new(Layout::Stereo);
    let mut part = Vec::with_capacity(2 * 4_800);
    for (l, r) in left.chunks(4_800).zip(right.chunks(4_800)) {
        part.clear();
        part.extend(l.iter().zip(r).flat_map(|(l, r)| [*l, *r]));
        meter.process(&part).ok()?;
    }
    let is = meter.integrated_lkfs();
    is.is_finite().then_some(is)
}

/// A song from the disk, as the engine plays it.
pub(crate) fn read(path: &Path) -> Result<Track, String> {
    let sample = os_engine::sample::load(path).map_err(|e| e.to_string())?;
    if sample.frames() < 2 * sample.rate as usize { return Err("This song is too short to be mixed.".into()); }
    let rate = sample.rate;
    Ok(Track::new([sample.left, sample.right], rate, Grid::new(0.0, 120.0)))
}

struct Ears { path: PathBuf, heard: mpsc::Receiver<Result<Song, String>> }

#[derive(Default)]
pub(crate) struct Shelf { pub songs: Vec<Song>, ears: Option<Ears>, changed: bool }

impl Shelf {
    pub fn open() -> Shelf {
        let songs = place().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Shelf { songs, ears: None, changed: false }
    }

    /// Songs and folders of them, each once. How many are new.
    pub fn add(&mut self, paths: &[PathBuf]) -> usize {
        let mut all = Vec::new();
        for p in paths { gather(p, 0, &mut all); }
        let before = self.songs.len();
        for p in all { if !self.songs.iter().any(|s| s.path == p) { self.songs.push(Song::of(&p)); } }
        self.changed |= self.songs.len() > before;
        self.songs.len() - before
    }

    pub fn forget(&mut self, at: usize) { if at < self.songs.len() { self.songs.remove(at); self.changed = true; } }

    /// Changes what is known of a song.
    pub fn change(&mut self, path: &Path, with: impl FnOnce(&mut Song)) { if let Some(s) = self.songs.iter_mut().find(|s| s.path == path) { with(s); self.changed = true; } }

    /// How many were not listened to yet.
    pub fn waiting(&self) -> usize { self.songs.iter().filter(|s| !s.heard() && !s.broken).count() }

    /// Listens to the next song. Whether anything came.
    pub fn tick(&mut self, rest: bool) -> bool {
        let came = self.ears.as_ref().and_then(|e| match e.heard.try_recv() { Ok(v) => Some(v), Err(mpsc::TryRecvError::Empty) => None, Err(_) => Some(Err(String::new())) });
        let news = came.is_some();
        if let (Some(came), Some(ears)) = (came, self.ears.as_ref().filter(|_| news).map(|e| e.path.clone())) {
            self.ears = None;
            self.change(&ears, |s| match came { Ok(heard) => s.learn(&heard), Err(_) => s.broken = true });
        }
        if self.ears.is_none() && !rest && let Some(next) = self.songs.iter().find(|s| !s.heard() && !s.broken).map(|s| s.path.clone()) {
            let (send, heard) = mpsc::channel();
            let path = next.clone();
            let begun = std::thread::Builder::new().name("AQUILA DJ ears".into()).spawn(move || { let _ = send.send(read(&path).map(|t| listen(&t).1)); os_host::wake(); });
            if begun.is_ok() { self.ears = Some(Ears { path: next, heard }); }
        }
        if std::mem::take(&mut self.changed) { self.keep(); }
        news
    }

    /// Whole or not at all, so a list that was broken off never takes the place of a good one.
    fn keep(&self) {
        let Some(to) = place() else { return };
        let part = to.with_extension("part");
        let Ok(text) = serde_json::to_vec(&self.songs) else { return };
        if to.parent().is_none_or(|dir| std::fs::create_dir_all(dir).is_ok()) && std::fs::write(&part, text).is_ok() { let _ = std::fs::rename(&part, &to); }
    }
}

fn gather(path: &Path, deep: usize, into: &mut Vec<PathBuf>) {
    if path.is_dir() {
        if deep > 6 || into.len() > 5_000 { return; }
        let mut inside: Vec<PathBuf> = std::fs::read_dir(path).into_iter().flatten().flatten().map(|e| e.path()).collect();
        inside.sort();
        for p in inside { gather(&p, deep + 1, into); }
    } else if path.extension().is_some_and(|e| KINDS.contains(&e.to_string_lossy().to_ascii_lowercase().as_str())) && !path.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) {
        into.push(path.to_owned());
    }
}
