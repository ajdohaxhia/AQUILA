// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! The set again. Everything that was done at the decks is known to the frame, so it is done once more, faster and unheard,
//! and each record is written down by itself, with its faders and filters as they were moved. In the Playlist they lie where
//! they were played: a set that can still be put right.

use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use os_dj::{Deck, EqBand, FilterKind, Mixer, PitchRange, Take, Track};

use super::shelf::{self, Song};

const BANDS: [EqBand; 3] = [EqBand::Low, EqBand::Mid, EqBand::High];
const BLOCK: usize = 4_096;

/// How a deck is set when a record is put on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Setup {
    pub pitch: f32, pub range: PitchRange, pub lock: bool, pub bands: [f32; 3], pub dead: [bool; 3], pub filter: f32, pub effects: [bool; 4],
    /// Where it is put down and whether it plays at once: after the sound device was another one for a moment.
    pub from: Option<f64>, pub going: bool,
}

/// What a knob between -1 and 1 does to a band, in dB: as much as one wants away, and a little more of it.
pub(crate) fn band_db(v: f32) -> f32 { if v < 0.0 { 26.0 * v } else { 6.0 * v } }

/// The one filter knob: to the left only the lows are left, to the right only the highs.
pub(crate) fn filter(v: f32) -> (FilterKind, f32) {
    if v < -0.02 { (FilterKind::LowPass, 20_000.0 * (70.0f32 / 20_000.0).powf(-v)) }
    else if v > 0.02 { (FilterKind::HighPass, 20.0 * (9_000.0f32 / 20.0).powf(v)) }
    else { (FilterKind::Off, 1_000.0) }
}

impl Setup {
    /// A deck with `track` on it, at the place where its music begins.
    pub fn dress(&self, song: &Song, mut track: Track, rate: u32) -> Deck {
        track.grid = song.grid(track.rate);
        let frames = f64::from(track.rate);
        let mut deck = Deck::new(track, rate);
        deck.set_key_lock(self.lock);
        deck.set_pitch_range(self.range);
        deck.set_pitch_percent(self.pitch);
        for (k, band) in BANDS.into_iter().enumerate() { deck.set_eq_gain(band, band_db(self.bands[k])); deck.set_eq_kill(band, self.dead[k]); }
        let (kind, hz) = filter(self.filter);
        deck.set_filter(kind, hz);
        for (k, on) in self.effects.into_iter().enumerate() { if on { deck.set_effect(k, true); } }
        for (k, at) in song.marks.iter().enumerate() { if let Some(at) = at { deck.seek_frame(at * frames); deck.set_memory_cue(k); } }
        deck.set_cue_point_at(song.start * frames);
        deck.seek_frame(self.from.unwrap_or(song.start) * frames);
        if self.going { deck.play(); }
        deck
    }
}

/// A record was put on. `parts`: the files of its parts. `same`: only they are new, and the record goes on where it is.
pub(crate) struct Put { pub at: u64, pub deck: usize, pub song: Song, pub setup: Setup, pub parts: Vec<PathBuf>, pub same: bool }

/// What was done between the opening of a sound device and its end.
pub(crate) struct Part { pub take: Take, pub rate: u32, pub frames: u64, pub puts: Vec<Put> }

/// One record of the set in a file of its own: on which deck, from when on and how long (in seconds), and where one of its
/// bars begins at how many beats a minute.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Piece { pub deck: usize, pub name: String, pub file: PathBuf, pub at: f64, pub seconds: f64, pub bar: f64, pub bpm: f64 }

/// A song with its parts, if it has any.
pub(crate) fn with_parts(path: &Path, parts: &[PathBuf]) -> Result<Track, String> {
    let whole = shelf::read(path)?;
    if parts.is_empty() { return Ok(whole); }
    let long = whole.frames();
    let mut apart = Vec::with_capacity(parts.len());
    for p in parts {
        let mut s = os_engine::sample::load(p).map_err(|e| e.to_string())?;
        s.left.resize(long, 0.0);
        s.right.resize(long, 0.0);
        apart.push([s.left, s.right]);
    }
    let audio = std::sync::Arc::try_unwrap(whole.audio).unwrap_or_else(|a| (*a).clone());
    Ok(Track::with_parts(audio, whole.rate, whole.grid, apart))
}

/// A piece while it is written: nothing before its first sound, and nothing after its last.
struct Open { piece: Piece, out: BufWriter<File>, rate: u32, seen: u64, kept: u64, last: u64, began: bool }

impl Open {
    fn new(dir: &Path, number: usize, deck: usize, song: &Song, at: f64, rate: u32) -> Result<Open, String> {
        let name: String = song.name.chars().map(|c| if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() { '_' } else { c }).take(80).collect();
        let file = dir.join(format!("{number:02} {name}.wav"));
        let mut out = BufWriter::with_capacity(1 << 18, File::create(&file).map_err(|e| e.to_string())?);
        out.write_all(&head(rate, 0)).map_err(|e| e.to_string())?;
        Ok(Open { piece: Piece { deck, name: song.name.clone(), file, at, seconds: 0.0, bar: at, bpm: song.bpm }, out, rate, seen: 0, kept: 0, last: 0, began: false })
    }

    /// `deck` as it is after these frames.
    fn write(&mut self, frames: &[f32], deck: &Deck) -> Result<(), String> {
        let long = frames.len() as u64 / 2;
        let loud = |f: &[f32]| f[0].abs().max(f[1].abs()) > 2e-5;
        let mut from = 0;
        if !self.began {
            let Some(first) = frames.chunks_exact(2).position(loud) else { self.seen += long; return Ok(()) };
            (self.began, from) = (true, first);
            let end = self.piece.at + (self.seen + long) as f64 / f64::from(self.rate);
            self.piece.at += (self.seen + first as u64) as f64 / f64::from(self.rate);
            self.piece.bpm = deck.effective_bpm().max(1.0);
            self.piece.bar = end + (-deck.beat_position()).rem_euclid(4.0) * 60.0 / self.piece.bpm;
        }
        for f in frames[2 * from..].chunks_exact(2) {
            if loud(f) { self.last = self.kept + 1; }
            self.kept += 1;
            for x in f { self.out.write_all(&x.to_le_bytes()).map_err(|e| e.to_string())?; }
        }
        self.seen += long;
        Ok(())
    }

    fn close(self) -> Result<Option<Piece>, String> {
        let Open { mut piece, out, rate, last, .. } = self;
        let mut file = out.into_inner().map_err(|e| e.to_string())?;
        if last < u64::from(rate) / 10 { drop(file); let _ = std::fs::remove_file(&piece.file); return Ok(None); }
        let write = |file: &mut File| -> std::io::Result<()> { file.set_len(44 + 8 * last)?; file.seek(SeekFrom::Start(0))?; file.write_all(&head(rate, last))?; file.sync_all() };
        write(&mut file).map_err(|e| e.to_string())?;
        piece.seconds = last as f64 / f64::from(rate);
        Ok(Some(piece))
    }
}

/// The head of a WAV file of so many stereo frames of 32-bit floats.
fn head(rate: u32, frames: u64) -> [u8; 44] {
    let bytes = (8 * frames).min(u64::from(u32::MAX) - 36) as u32;
    let mut h = [0u8; 44];
    h[..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&(36 + bytes).to_le_bytes());
    h[8..16].copy_from_slice(b"WAVEfmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    for (at, v) in [(20, 3u16), (22, 2), (32, 8), (34, 32)] { h[at..at + 2].copy_from_slice(&v.to_le_bytes()); }
    h[24..28].copy_from_slice(&rate.to_le_bytes());
    h[28..32].copy_from_slice(&(8 * rate).to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&bytes.to_le_bytes());
    h
}

/// Plays the set again into `dir`. `done` counts to a thousand.
pub(crate) fn again(parts: &[Part], dir: &Path, stop: &AtomicBool, done: &AtomicU32) -> Result<Vec<Piece>, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let all: f64 = parts.iter().map(|p| p.frames as f64 / f64::from(p.rate)).sum::<f64>().max(1e-9);
    let (mut made, mut number, mut gone) = (Vec::new(), 0, 0.0f64);
    for part in parts {
        let second = f64::from(part.rate);
        let mut mixer = Mixer::new(part.rate);
        mixer.keep_apart(true);
        mixer.start_replay(&part.take);
        let mut open: [Option<Open>; 2] = Default::default();
        let (mut room, mut cue) = (vec![0.0f32; 2 * BLOCK], vec![0.0f32; 2 * BLOCK]);
        let (mut at, mut next) = (0u64, 0usize);
        while at < part.frames {
            if stop.load(Relaxed) { return Err(String::new()); }
            while let Some(put) = part.puts.get(next).filter(|p| p.at <= at) {
                next += 1;
                let mut deck = put.setup.dress(&put.song, with_parts(&put.song.path, &put.parts)?, part.rate);
                if put.same { mixer.swap_record(put.deck, &mut deck); continue; }
                mixer.swap_deck(put.deck, &mut deck);
                if let Some(o) = open[put.deck].take() { made.extend(o.close()?); }
                number += 1;
                open[put.deck] = Some(Open::new(dir, number, put.deck, &put.song, gone + at as f64 / second, part.rate)?);
            }
            let until = part.puts.get(next).map_or(part.frames, |p| p.at).min(part.frames);
            let n = (until - at).min(BLOCK as u64) as usize;
            mixer.process(&mut room[..2 * n], &mut cue[..2 * n]);
            let apart = mixer.take_apart();
            for (k, o) in open.iter_mut().enumerate() { if let (Some(o), Some(deck)) = (o, mixer.deck(k)) { o.write(&apart[k], deck)?; } }
            at += n as u64;
            done.store((1_000.0 * (gone + at as f64 / second) / all) as u32, Relaxed);
        }
        for o in open.into_iter().flatten() { made.extend(o.close()?); }
        gone += part.frames as f64 / second;
    }
    made.sort_by(|a, b| a.at.total_cmp(&b.at));
    Ok(made)
}
