// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Instruments that somebody played, note by note, in front of a microphone.
//!
//! A key is answered by the recording nearest to it, of the strength it was struck with, and by another one each time;
//! what is held goes round in a loop without a seam. What a player adds lies on top: vibrato that comes late, a scoop
//! into the note, a fall at its end, a swell, a growl, one note bound to the next, and more than one of them at once.
//!
//! The recordings are cut and packed by `strumenti/strumenti-veri.py`; who made them stands in `CREDITS.md`. They are
//! brought into memory when somebody asks for them, and go again when nobody plays them any more.

use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread::Thread;
use std::time::Duration;

use aq_dsp::math::Rng;
use aquila_synths::env::{Envelope, Shape};
use aquila_synths::{Mode, Note, Player, Song, Start, Voice};

use aq_ui::control::{decibels, names, percent, time};
use aq_ui::{AqTab, Param, Scale};

use super::{Behind, Hands, Read, Stage, Sway, sides};
use crate::core::ParamView;
use crate::drumset::{self, PHASES, TAPS};

/// The recordings of one instrument in one file, and the list of what lies where in it.
pub struct File { pub name: &'static str, pub takes: &'static [u8], pub list: &'static str }

impl std::fmt::Debug for File { fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(self.name) } }

/// All recordings there are, each of them once in the program.
pub mod files {
    use super::File;

    macro_rules! files {
        ($($at:ident $name:literal;)*) => {
            $(pub static $at: File = File { name: $name, takes: include_bytes!(concat!("../../assets/players/", $name, ".takes")), list: include_str!(concat!("../../assets/players/", $name, ".txt")) };)*
        };
    }
    files! {
        TRUMPET "trumpet";
        TROMBONE "trombone";
        HORN "horn";
        TUBA "tuba";
        TENOR_SAX "tenor-sax";
        SAXELLO "saxello";
        CLARINET "clarinet";
        OBOE "oboe";
        BASSOON "bassoon";
        FLUTE "flute";
        RECORDER_SOPRANO "recorder-soprano";
        RECORDER_ALTO "recorder-alto";
        RECORDER_TENOR "recorder-tenor";
        RECORDER_BASS "recorder-bass";
        OCARINA "ocarina";
        OCARINA_SMALL "ocarina-small";
        HARMONICA "harmonica";
        HARMONICA_LOW "harmonica-low";
        DIDGERIDOO "didgeridoo";
        SOLO_VIOLIN "solo-violin";
        VIOLIN_SECTION "violin-section";
        VIOLA_SECTION "viola-section";
        CELLO_SECTION "cello-section";
        SOLO_CONTRABASS "solo-contrabass";
        BASS_UPRIGHT "bass-upright";
        BASS_FLAT "bass-flat";
        BASS_GROWL "bass-growl";
        BASS_NOISES "bass-noises";
        CONCERT_HARP "concert-harp";
        FOLK_HARP "folk-harp";
        DAN_TRANH "dan-tranh";
        PSALTERY "psaltery";
        STRUMSTICK "strumstick";
        KALIMBA_KENYA "kalimba-kenya";
        KALIMBA_TANZANIA "kalimba-tanzania";
        MBIRA_DZAVADZIMU "mbira-dzavadzimu";
        MBIRA_MAVEMBE "mbira-mavembe";
        NYUNGA_NYUNGA "nyunga-nyunga";
        PERCUSSION "percussion";
        ORCHESTRAL "orchestral";
        GLOCKENSPIEL "glockenspiel";
        XYLOPHONE "xylophone";
        MARIMBA "marimba";
        VIBRAPHONE "vibraphone";
        TUBULAR_BELLS "tubular-bells";
        BALAFON "balafon";
    }
}

/// How a note was played.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Way { Long, Vibrato, Short, Mute, Tremolo, Pizzicato, Bounced, Struck, Roll }

impl Way {
    fn of(code: &str) -> Option<Way> {
        Some(match code {
            "sus" | "nv" => Way::Long,
            "vib" | "susvib" => Way::Vibrato,
            "stac" => Way::Short,
            "mute" | "straight" => Way::Mute,
            "trem" => Way::Tremolo,
            "pizz" => Way::Pizzicato,
            "spic" => Way::Bounced,
            "pluck" | "mallet" | "hit" => Way::Struck,
            "roll" => Way::Roll,
            _ => return None,
        })
    }

    /// What is played where nobody recorded this.
    fn instead(self) -> &'static [Way] {
        match self {
            Way::Long => &[Way::Vibrato, Way::Struck, Way::Short],
            Way::Vibrato | Way::Mute | Way::Tremolo => &[Way::Long, Way::Vibrato, Way::Struck],
            Way::Short => &[Way::Bounced, Way::Long, Way::Struck],
            Way::Bounced => &[Way::Short, Way::Pizzicato, Way::Long, Way::Struck],
            Way::Pizzicato => &[Way::Bounced, Way::Short, Way::Struck, Way::Long],
            Way::Roll => &[Way::Struck],
            Way::Struck => &[Way::Long, Way::Vibrato],
        }
    }

    /// Whether it lasts as long as the key is down.
    pub fn held(self) -> bool { matches!(self, Way::Long | Way::Vibrato | Way::Mute | Way::Tremolo | Way::Roll) }
}

/// What lies under some keys of an instrument that is a table full of things.
#[derive(Clone, Copy, Debug)]
pub struct Zone {
    pub from: u8,
    pub to: u8,
    /// Which of the two files it is in, and its name there.
    pub file: u8,
    pub voice: &'static str,
    /// How it is played; as the setting says where this is silent.
    pub way: Option<Way>,
    /// It sounds as it was recorded, whichever key it lies under.
    pub fixed: bool,
    /// Semitones it sounds above its key, where it does not sound as it was recorded.
    pub up: i8,
    /// Which of the things on the table it is.
    pub of: u8,
}

impl Zone {
    /// One thing under one key.
    pub const fn one(key: u8, voice: &'static str, way: Way, of: u8) -> Zone { Zone { from: key, to: key, file: 0, voice, way: Some(way), fixed: true, up: 0, of } }
}

/// A line of the list: the voice (none where the file has only one), the way, and its numbers.
fn line(text: &'static str) -> Option<(&'static str, Way, [f32; 11])> {
    let mut word = text.split_ascii_whitespace();
    let first = word.next()?;
    let (voice, way) = first.rsplit_once('/').unwrap_or(("", first));
    let mut number = [0.0; 11];
    for n in &mut number { *n = word.next()?.parse().ok()?; }
    Some((voice, Way::of(way)?, number))
}

impl File {
    /// Whether somebody played it this way.
    pub fn has(&self, way: Way) -> bool { self.list.lines().filter_map(line).any(|l| l.1 == way) }

    /// The lowest and the highest key that was recorded.
    pub fn range(&self) -> (u8, u8) { self.list.lines().filter_map(line).fold((127, 0), |(a, b), l| (a.min(l.2[0] as u8), b.max(l.2[0] as u8))) }
}

/// One note, as it was recorded.
#[derive(Clone, Copy, Debug)]
pub struct Cut {
    pub voice: u8,
    pub way: Way,
    pub key: u8,
    /// How strong, from 1, and which one of those as strong.
    pub force: u8,
    pub round: u8,
    /// What it sounds at, in semitones.
    pitch: f32,
    from: usize,
    len: usize,
    /// Where its beginning is over.
    attack: usize,
    ring: Option<(usize, usize)>,
    /// What brings it to the loudness all of them have.
    gain: f32,
}

/// The recordings of an instrument, in memory.
pub struct Bank { frames: Vec<i16>, many: usize, pub cuts: Vec<Cut>, pub voices: Vec<&'static str> }

/// The rate they are kept at.
const RATE: f64 = 44_100.0;
/// Frames over which the end of a loop becomes its beginning.
const SEAM: usize = 512;

/// A recording that was chosen, and how much stronger (to 0.5) or softer it should have been than those of its strength.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pick { pub cut: usize, pub off: f32 }

impl Bank {
    fn load(file: &'static File) -> Option<Bank> {
        let word = |k: usize| Some(u32::from_le_bytes(file.takes.get(k..k + 4)?.try_into().ok()?) as usize);
        if !file.takes.starts_with(b"AQTK") { return None; }
        let (many, parts) = (word(4)?, word(8)?);
        let mut from = 12 + 8 * parts;
        let mut jobs: Vec<(usize, &'static [u8])> = Vec::with_capacity(parts);
        for k in 0..parts {
            let (frames, bytes) = (word(12 + 8 * k)?, word(16 + 8 * k)?);
            jobs.push((frames, file.takes.get(from..from + bytes)?));
            from += bytes;
        }
        let mut frames = Vec::with_capacity(many * jobs.iter().map(|j| j.0).sum::<usize>());
        std::thread::scope(|scope| {
            let all: Vec<_> = jobs.iter().map(|&(n, bytes)| (n, scope.spawn(move || drumset::decode(bytes).unwrap_or_default()))).collect();
            for (n, pcm) in all {
                let pcm = pcm.join().unwrap_or_default();
                let end = frames.len() + n * many;
                frames.extend_from_slice(&pcm[..pcm.len().min(n * many)]);
                frames.resize(end, 0);
            }
        });
        let (mut cuts, mut voices) = (Vec::new(), Vec::new());
        for (voice, way, n) in file.list.lines().filter_map(line) {
            let of = voices.iter().position(|v| *v == voice).unwrap_or_else(|| { voices.push(voice); voices.len() - 1 });
            let (from, len, attack, a, b) = (n[4] as usize, n[5] as usize, n[6] as usize, n[7] as usize, n[8] as usize);
            if from < TAPS || (from + len + TAPS) * many > frames.len() || b > len { continue; }
            cuts.push(Cut {
                voice: of as u8, way, key: n[0] as u8, pitch: n[0] + n[1] / 100.0, force: n[2] as u8, round: n[3] as u8, from, len, attack: attack.min(len / 2), ring: (b > a + 64).then_some((a, b)), gain: 10f32.powf(n[9] / 20.0),
            });
        }
        cuts.sort_by_key(|c| (c.voice, c.way, c.key, c.force, c.round));
        for c in &cuts { seam(&mut frames, many, c); }
        (!cuts.is_empty()).then_some(Bank { frames, many, cuts, voices })
    }

    /// Which of the voices this is.
    pub fn voice(&self, name: &str) -> Option<u8> { self.voices.iter().position(|v| *v == name).map(|k| k as u8) }

    pub fn has(&self, voice: u8, way: Way) -> bool { self.cuts.iter().any(|c| c.voice == voice && c.way == way) }

    /// The recording for a key: of the way asked for, or of the one nearest to it; of the nearest key, or for `other` of
    /// the one after; as strong as `force` (0 to 1) says, and another one for every `turn`.
    pub fn pick(&self, voice: u8, way: Way, key: f32, force: f32, turn: u32, other: bool) -> Option<Pick> {
        let way = std::iter::once(way).chain(way.instead().iter().copied()).find(|w| self.has(voice, *w))?;
        let mine = |c: &Cut| c.voice == voice && c.way == way;
        let far = |k: u8| (key - f32::from(k)).abs();
        let nearest = |but: Option<u8>| self.cuts.iter().filter(|c| mine(c) && Some(c.key) != but).map(|c| c.key).min_by(|a, b| far(*a).total_cmp(&far(*b)));
        let first = nearest(None)?;
        // Short notes one after the other are never the same twice: where there is only one, the neighbour helps.
        let here = |k: u8| self.cuts.iter().enumerate().filter(move |(_, c)| mine(c) && c.key == k);
        let alone = !way.held() && way != Way::Struck && here(first).filter(|(_, c)| c.round > 1).count() == 0 && turn % 2 == 1;
        let zone = match nearest(Some(first)) { Some(k) if (other || alone) && far(k) < if other { 5.5 } else { 4.2 } => k, _ => first };
        let (mut layers, mut last) = (0, 0);
        for (_, c) in here(zone) { if c.force != last { (layers, last) = (layers + 1, c.force); } }
        let at = (force.clamp(0.0, 1.0) * layers as f32).min(layers as f32 - 1e-3).max(0.0);
        let (mut seen, mut last, mut from, mut rounds) = (0, 0, 0, 0);
        for (k, c) in here(zone) {
            if c.force != last { (seen, last) = (seen + 1, c.force); }
            if seen == at as usize + 1 { if rounds == 0 { from = k; } rounds += 1; }
        }
        let turn = if alone && zone != first { turn / 2 } else { turn };
        (rounds > 0).then(|| Pick { cut: from + turn as usize % rounds, off: (at - at.floor() - 0.5) / layers as f32 })
    }

    /// The strongest recording nearest to a key, copied for somebody who reads it in grains.
    pub fn take(&self, way: Way, key: u8) -> Option<super::voices::Take> {
        let c = &self.cuts[self.pick(0, way, f32::from(key), 1.0, 0, false)?.cut];
        let (end, loud) = (c.ring.map_or(c.len, |r| r.1), (c.gain * 2.2).min(1.0));
        let frames = (c.from..c.from + end).map(|k| { let at = |s: usize| (f32::from(self.frames[k * self.many + s]) * loud) as i16; [at(0), at(self.many - 1)] }).collect();
        Some(super::voices::Take::new(frames, RATE as f32, c.pitch, false))
    }

    /// Both sides of a recording between two of its frames.
    #[inline]
    fn at(&self, c: &Cut, x: f64, weights: &[[f32; TAPS]]) -> [f32; 2] {
        const FULL: f32 = 1.0 / 32_768.0;
        let k = x as usize;
        let w = &weights[(((x - k as f64) * PHASES as f64) as usize).min(PHASES - 1)];
        let from = (c.from + k + 1 - TAPS / 2) * self.many;
        let Some(s) = self.frames.get(from..from + TAPS * self.many) else { return [0.0; 2] };
        if self.many == 2 {
            let (mut l, mut r) = (0.0f32, 0.0f32);
            for (x, w) in s.as_chunks::<2>().0.iter().zip(w) { l += f32::from(x[0]) * w; r += f32::from(x[1]) * w; }
            [l * FULL, r * FULL]
        } else {
            let v = s.iter().zip(w).map(|(x, w)| f32::from(*x) * w).sum::<f32>() * FULL;
            [v, v]
        }
    }
}

/// The end of a loop becomes its beginning, once more after the packing: what was nearly the same is the same again.
fn seam(frames: &mut [i16], many: usize, c: &Cut) {
    let Some((a, b)) = c.ring else { return };
    let n = SEAM.min(a).min((b - a) / 4);
    for i in 0..n {
        let w = (i + 1) as f32 / n as f32;
        for s in 0..many {
            let (to, from) = ((c.from + b - n + i) * many + s, (c.from + a - n + i) * many + s);
            frames[to] = (f32::from(frames[to]) * (1.0 - w) + f32::from(frames[from]) * w).round() as i16;
        }
    }
    for i in 0..TAPS.min(c.len - b) * many { frames[(c.from + b) * many + i] = frames[(c.from + a) * many + i]; }
}

// ---------------------------------------------------------------------------------------------- who has them

struct Shelf {
    /// What is in memory, and for how many looks nobody has played it.
    banks: Vec<(&'static str, Arc<Bank>, u32)>,
    wanted: Vec<&'static File>,
}

static SHELF: Mutex<Shelf> = Mutex::new(Shelf { banks: Vec::new(), wanted: Vec::new() });
static HELPER: OnceLock<Option<Thread>> = OnceLock::new();
/// How often somebody looks whether recordings can go, and after how many looks they do.
const EVERY: Duration = Duration::from_secs(20);
const LOOKS: u32 = 6;

fn shelf() -> MutexGuard<'static, Shelf> { SHELF.lock().unwrap_or_else(|e| e.into_inner()) }

impl Shelf { fn find(&self, file: &File) -> Option<Arc<Bank>> { self.banks.iter().find(|b| b.0 == file.name).map(|b| b.1.clone()) } }

/// Brings what was asked for, and takes away what nobody has played for two minutes: so the sound never frees memory.
fn help() {
    loop {
        let next = shelf().wanted.pop();
        if let Some(file) = next { fetch(file); continue; }
        let (gone, empty) = {
            let mut shelf = shelf();
            for b in &mut shelf.banks { b.2 = if Arc::strong_count(&b.1) > 1 { 0 } else { b.2 + 1 }; }
            let gone: Vec<_> = shelf.banks.extract_if(.., |b| b.2 > LOOKS).collect();
            (gone, shelf.banks.is_empty())
        };
        drop(gone);
        if empty { std::thread::park(); } else { std::thread::park_timeout(EVERY); }
    }
}

/// The recordings of a file, brought into memory if they are not there. Call it where waiting is allowed.
pub fn fetch(file: &'static File) -> Option<Arc<Bank>> {
    HELPER.get_or_init(|| {
        shelf().wanted.reserve(64);
        std::thread::Builder::new().name("recordings".into()).spawn(help).ok().map(|t| t.thread().clone())
    });
    if let Some(bank) = shelf().find(file) { return Some(bank); }
    let bank = Arc::new(Bank::load(file)?);
    let mut shelf = shelf();
    // Somebody else may have been faster.
    if let Some(bank) = shelf.find(file) { return Some(bank); }
    shelf.banks.push((file.name, bank.clone(), 0));
    drop(shelf);
    if let Some(Some(helper)) = HELPER.get() { helper.unpark(); }
    Some(bank)
}

/// The same while the sound runs: it never waits. What is not there yet is on its way from now on.
pub fn ready(file: &'static File) -> Option<Arc<Bank>> {
    let mut shelf = SHELF.try_lock().ok()?;
    let bank = shelf.find(file);
    if bank.is_none() && shelf.wanted.len() < shelf.wanted.capacity() && !shelf.wanted.iter().any(|f| f.name == file.name) {
        shelf.wanted.push(file);
        drop(shelf);
        if let Some(Some(helper)) = HELPER.get() { helper.unpark(); }
    }
    bank
}

// -------------------------------------------------------------------------------------------------- the player

/// A file that is played from, and its recordings once they are there; until then those of the one before.
#[derive(Clone)]
pub(super) struct Drawer { file: &'static File, bank: Option<Arc<Bank>>, there: bool }

impl Drawer {
    fn new(file: &'static File) -> Drawer { Drawer { file, bank: None, there: false } }

    fn fetch(&mut self, old: &Drawer, wait: bool) {
        self.bank = if wait { fetch(self.file) } else if old.there && std::ptr::eq(old.file, self.file) { old.bank.clone() } else { ready(self.file) };
        self.there = self.bank.is_some();
        if !self.there { self.bank = old.bank.clone(); }
    }
}

/// How many things lie on a table at most.
pub const THINGS: usize = 12;

/// What a player does with the recordings.
#[derive(Clone)]
pub struct Patch {
    pub(super) drawers: [Drawer; 2],
    /// What lies under the keys, when they are not one instrument from the lowest to the highest.
    pub map: Option<&'static [Zone]>,
    /// How loud each thing of the table is, and where it stands.
    pub mix: [f32; THINGS],
    pub place: [f32; THINGS],
    /// Semitones added to everything.
    pub tune: f32,
    /// Seconds a stroke is let ring.
    pub ring: f32,
    /// How much of a stroke is its first moment.
    pub punch: f32,
    pub drive: f32,
    pub way: Way,
    /// A finger stays on the string: it can shake what was plucked, and stops it at once.
    pub finger: bool,
    /// How much the strength of a stroke changes.
    pub touch: f32,
    /// -1 dark, 1 bright.
    pub bright: f32,
    /// How much of the beginning is left out, for fast notes.
    pub tight: f32,
    /// How much of a short note is heard at the beginning of a long one.
    pub bite: f32,
    /// How much of the same an octave higher.
    pub octave: f32,
    pub attack: f32,
    pub release: f32,
    /// Seconds from one bound note to the next.
    pub legato: f32,
    pub vibrato: f32,
    pub vibrato_hz: f32,
    pub vibrato_late: f32,
    pub scoop: f32,
    pub fall: f32,
    pub growl: f32,
    /// Breath beside the tone.
    pub air: f32,
    pub swell: f32,
    pub swell_time: f32,
    /// How far apart several of them stand, and how little they agree.
    pub spread: f32,
    pub loose: f32,
    pub wheel: f32,
    pub wheel_vibrato: f32,
}

impl Patch {
    pub fn new(file: &'static File) -> Patch {
        Patch {
            drawers: [Drawer::new(file), Drawer::new(file)], map: None, mix: [1.0; THINGS], place: [0.0; THINGS], tune: 0.0, ring: f32::INFINITY, punch: 0.0, drive: 0.0, way: Way::Long, finger: false, touch: 0.7, bright: 0.0, tight: 0.0, bite: 0.0, octave: 0.0, attack: 0.0005, release: 0.15, legato: 0.06, vibrato: 0.0, vibrato_hz: 5.3, vibrato_late: 0.3,
            scoop: 0.0, fall: 0.0, growl: 0.0, air: 0.0, swell: 0.0, swell_time: 1.0, spread: 0.0, loose: 0.3, wheel: 0.0, wheel_vibrato: 0.0,
        }
    }

    /// A second file, for the zones that are in it.
    pub fn also(&mut self, file: &'static File) { self.drawers[1] = Drawer::new(file); }

    /// What lies under a key.
    pub fn zone(&self, key: u8) -> Option<&'static Zone> { self.map?.iter().find(|z| (z.from..=z.to).contains(&key)) }

    /// Brings its recordings where waiting is allowed; elsewhere what `old` had goes on until they are there.
    pub fn fetch(&mut self, old: &Patch, wait: bool) -> bool {
        for (new, old) in self.drawers.iter_mut().zip(&old.drawers) { new.fetch(old, wait); }
        self.drawers.iter().all(|d| d.there)
    }
}

/// Where a recording is being read.
#[derive(Clone, Copy, Debug, Default)]
struct Head {
    on: bool,
    cut: usize,
    x: f64,
    step: f64,
    off: f32,
    /// How far it has come in, 0 to 1, and how fast it comes or goes, in a second.
    fade: f32,
    pace: f32,
    level: f32,
    to: f32,
    /// The pitch it stays at, when it no longer follows the key; else how far above the key it is, and how strong beside it.
    stays: Option<f32>,
    above: f32,
    much: f32,
    /// Whether it reads from the recordings of the instrument before.
    was: bool,
}

/// Samples between two looks at everything that moves slowly.
const LOOK: usize = 32;
const NOW: usize = 0;
const OLD: usize = 1;
const BITE: usize = 2;

/// Somebody who plays one note.
pub struct Playing {
    rate: f32,
    bank: Option<Arc<Bank>>,
    /// Those of the instrument it was before, while one goes and the other comes.
    before: Option<Arc<Bank>>,
    /// The way that was asked for.
    asked: Way,
    /// Which drawer it plays from, which voice there, which thing of the table that is, and how far from the key it sounds.
    drawer: usize,
    voice: u8,
    of: u8,
    shift: f32,
    /// Nobody stops it: it is struck and rings.
    free: bool,
    heads: [Head; 3],
    amp: Envelope,
    way: Way,
    since: f32,
    up: f32,
    gone: bool,
    /// Seconds until it begins, and whether its recordings are still on their way.
    late: f32,
    waits: bool,
    strength: f32,
    vibrato: Sway,
    drift: Sway,
    rough: f32,
    /// How strong it is, how strong the upper part of it, and what the growl leaves of it: now and at the next look.
    now: [f32; 3],
    to: [f32; 3],
    drive: f32,
    growl: f32,
    /// Breath: how much of it, its noise, and what two filters leave.
    air: f32,
    rng: Rng,
    puff: [f32; 2],
    low: [f32; 2],
    split: f32,
    pan: (f32, f32),
    wait: usize,
    fresh: bool,
}

fn times(db: f32) -> f32 { 10f32.powf(db / 20.0) }

impl Playing {
    /// How loud it is, for a picture.
    pub fn level(&self) -> f32 { if self.heads[NOW].on { self.amp.level * self.now[0].min(1.5) } else { 0.0 } }
    pub fn way(&self) -> Way { self.way }
    /// Which thing of the table it is.
    pub fn of(&self) -> usize { self.of as usize }

    fn head(&self, pick: Pick, x: usize, seconds: f32) -> Head {
        Head { on: true, cut: pick.cut, x: x as f64, off: pick.off, much: 1.0, fade: if seconds <= 0.0 { 1.0 } else { 0.0 }, pace: if seconds <= 0.0 { 0.0 } else { 1.0 / seconds }, ..Head::default() }
    }

    fn begin(&mut self, note: &Note, p: &Patch, how: Start) {
        let Some(bank) = self.bank.clone() else { self.waits = true; return };
        self.waits = false;
        let zone = p.zone(note.key);
        let (mut key, mut way) = (f32::from(note.key), p.way);
        (self.voice, self.of, self.shift, self.free) = (0, 0, 0.0, false);
        if let Some(z) = zone {
            let Some(voice) = bank.voice(z.voice) else { return };
            (self.voice, self.of, self.free, way) = (voice, z.of, z.fixed, z.way.unwrap_or(p.way));
            (key, self.shift) = (key + f32::from(z.up), f32::from(z.up));
            if z.fixed && let Some(c) = bank.cuts.iter().find(|c| c.voice == voice) { (key, self.shift) = (f32::from(c.key), f32::from(c.key) - f32::from(note.key)); }
        }
        let force = (0.72 + (note.velocity - 0.72) * p.touch.min(1.0)).clamp(0.0, 1.0);
        // The second of several holds another instrument in his hands.
        let other = note.part.0 % 2 == 1;
        let Some(pick) = bank.pick(self.voice, way, key, force, note.seed, other) else { return };
        let c = &bank.cuts[pick.cut];
        (self.way, self.asked) = (c.way, way);
        let tied = how == Start::Tied && c.way.held() && self.heads[NOW].on;
        if self.heads[NOW].on && how != Start::New {
            // What sounded goes: slowly into a bound note, at once before a new stroke. It stays at its own pitch.
            let seconds = if tied { p.legato.max(0.012) } else { 0.025 };
            self.heads[OLD] = Head { pace: -1.0 / seconds, stays: self.heads[NOW].stays.or(Some(self.pitch_of(NOW, &bank))), ..self.heads[NOW] };
        }
        self.heads[NOW] = if tied { self.head(pick, c.attack + 64, p.legato.max(0.012)) } else { self.head(pick, (0.9 * p.tight * c.attack as f32) as usize, 0.006 * p.tight) };
        if !tied {
            (self.since, self.strength) = (0.0, note.velocity.clamp(0.0, 1.0));
            // Beside it: a short note, for the bite of its beginning, or the same an octave higher.
            let short = [Way::Short, Way::Bounced].into_iter().find(|w| bank.has(self.voice, *w));
            let beside = match short {
                Some(w) if p.bite > 0.005 && c.way.held() => bank.pick(self.voice, w, key, force, note.seed, other).map(|k| (k, 0.0, 1.25 * p.bite)),
                _ if p.octave > 0.005 => bank.pick(self.voice, way, key + 12.0, force, note.seed, other).map(|k| (k, 12.0, 0.8 * p.octave)),
                _ => None,
            };
            self.heads[BITE] = beside.map_or(Head::default(), |(k, above, much)| Head { above, much, ..self.head(k, 0, 0.0) });
            self.amp.start();
        }
    }

    /// Another instrument, or another way to play it, while the key is down: one goes and the other comes, as in a bound
    /// note.
    fn turn(&mut self, note: &Note, p: &Patch) {
        if p.map.is_some() || self.gone || self.waits || !self.way.held() || !p.way.held() || !self.heads[NOW].on || self.heads[OLD].on { return; }
        let new = p.drawers[self.drawer].bank.as_ref().filter(|b| p.drawers[self.drawer].there && self.bank.as_ref().is_some_and(|mine| !Arc::ptr_eq(b, mine))).cloned();
        if new.is_none() && p.way == self.asked { return; }
        let Some(bank) = self.bank.clone() else { return };
        let Some(pick) = new.as_ref().unwrap_or(&bank).pick(self.voice, p.way, f32::from(note.key), (0.72 + (self.strength - 0.72) * p.touch.min(1.0)).clamp(0.0, 1.0), note.seed, note.part.0 % 2 == 1) else { return };
        let c = new.as_ref().unwrap_or(&bank).cuts[pick.cut];
        self.asked = p.way;
        if !c.way.held() { return; }
        // Another instrument comes at once, another way of the same one as a bow turns.
        let seconds = if new.is_some() { 0.020 } else { 0.050 };
        self.heads[OLD] = Head { pace: -1.0 / seconds, stays: Some(self.pitch_of(NOW, &bank)), was: new.is_some(), ..self.heads[NOW] };
        self.heads[NOW] = self.head(pick, c.attack + 64, seconds);
        self.heads[BITE].on = false;
        self.way = c.way;
        if let Some(new) = new { self.before = self.bank.replace(new); }
    }

    /// The pitch at which a head reads now.
    fn pitch_of(&self, k: usize, bank: &Bank) -> f32 { let h = &self.heads[k]; bank.cuts[h.cut].pitch + 12.0 * (h.step * f64::from(self.rate) / RATE).max(1e-6).log2() as f32 }

    fn look(&mut self, note: &Note, p: &Patch, bank: &Bank) {
        let seconds = LOOK as f32 / self.rate;
        self.since += seconds;
        if self.gone { self.up += seconds; }
        let held = self.way.held();
        let many = note.part.1;
        // What all of a note shares: where it is heard from, how high, how loud and how bright.
        let of = (self.of as usize).min(THINGS - 1);
        let apart = if many > 1 { note.spread() * p.spread } else { p.place[of] * p.spread };
        let calm = if self.fresh { 1.0 } else { 1.0 - (-seconds / 0.014).exp() };
        let (l, r) = sides(apart);
        self.pan = (self.pan.0 + (l - self.pan.0) * calm, self.pan.1 + (r - self.pan.1) * calm);
        let grown = ((self.since - p.vibrato_late) / 0.45).clamp(0.0, 1.0);
        let depth = if held || p.finger { p.vibrato * grown * grown + p.wheel_vibrato * note.wheel + 0.5 * note.pressure } else { 0.0 };
        let wave = self.vibrato.next(seconds, p.vibrato_hz * (1.0 + 0.05 * note.chance(41) * (1.0 + p.loose) + 0.05 * depth));
        let wander = self.drift.next(seconds, 0.27 + 0.1 * note.chance(42).abs());
        let under = 1.8 * p.scoop * (-self.since / 0.060).exp();
        let falls = if self.gone && held { 10.0 * p.fall * (self.up / 0.42).powf(1.5) } else { 0.0 };
        let apart = if many > 1 { 4.0 + 7.0 * p.loose } else { 5.0 * p.loose };
        let pitch = note.pitch + self.shift + p.tune - under - falls + (30.0 * depth * wave + 3.0 * p.loose * wander + apart * note.chance(43)) / 100.0;
        let fp = if held { let t = (self.since / p.swell_time.max(0.05)).min(1.0); p.swell * (1.0 - t * t * (3.0 - 2.0 * t)) * (1.0 - (-self.since / 0.090).exp()) } else { 0.0 };
        let lift = p.wheel * note.wheel;
        let soft = p.touch * (1.0 - self.strength);
        let loud = -26.0 * soft - 14.0 * fp + 5.0 * lift + 1.6 * depth * wave + 1.6 * p.loose * note.chance(44);
        let closing = if self.gone && held { 12.0 * (1.0 - (-self.up / (0.5 * p.release).max(0.03)).exp()) } else { 0.0 };
        let shine = 12.0 * self.heads[NOW].off * p.touch + 12.0 * p.bright - 5.0 * (soft - 0.28 * p.touch) - 8.0 * fp + 8.0 * lift + 2.0 * depth * wave + 16.0 * (note.brightness - 0.5) + 3.0 * note.pressure - closing + 1.5 * p.loose * note.chance(45);
        // A growl: the voice sings along, thirty times in a second, and never quite evenly.
        self.rough = (self.rough + std::f32::consts::TAU * (28.0 + 4.0 * note.chance(46) + 5.0 * wander) * seconds) % std::f32::consts::TAU;
        let growl = if held { p.growl * (self.since / 0.08).min(1.0) } else { 0.0 };
        self.drive += (growl.max(p.drive) - self.drive) * calm;
        self.growl += (growl - self.growl) * calm;
        // Strong at the first moment, then what goes past the mouth.
        let air = if held { 0.20 * p.air * p.air * (1.0 + 1.8 * (-self.since / 0.07).exp()) } else { 0.0 };
        self.air += (air - self.air) * calm;
        // Settings that change while it sounds take a moment.
        let first = if p.punch.abs() > 0.005 && !held { 1.0 + p.punch * (1.7 * (-self.since / 0.014).exp() - 0.35) } else { 1.0 };
        let want = [times(loud) * p.mix[of] * first / (many.max(1) as f32).sqrt(), times(shine.clamp(-26.0, 16.0))];
        for (to, want) in self.to.iter_mut().zip(want) { *to += (want - *to) * calm; }
        self.to[2] = 1.0 - 0.62 * self.growl * (0.5 + 0.5 * self.rough.sin());
        self.split = 1.0 - (-std::f32::consts::TAU * (3.2 * aquila_synths::player::hertz(note.pitch)).clamp(420.0, 3_400.0) / self.rate).exp();
        if self.fresh { self.now = self.to; }
        for (k, h) in self.heads.iter_mut().enumerate() {
            if !h.on { continue; }
            let c = match &self.before { Some(before) if h.was => &before.cuts[h.cut], _ => &bank.cuts[h.cut] };
            h.step = (f64::from(h.stays.unwrap_or(pitch + h.above) - c.pitch) / 12.0).exp2() * RATE / f64::from(self.rate);
            h.fade = (h.fade + h.pace * seconds).clamp(0.0, 1.0);
            h.to = (0.25 * std::f32::consts::TAU * h.fade).sin() * c.gain * h.much;
            if self.fresh && h.pace == 0.0 { h.level = h.to; }
            if k == NOW && h.pace == 0.0 && h.level == 0.0 { h.level = h.to; }
            if k == BITE && h.level == 0.0 { h.level = h.to; }
            if h.pace < 0.0 && h.fade <= 0.0 && h.level < 1e-5 { h.on = false; }
        }
        self.fresh = false;
    }
}

impl Voice for Playing {
    type Patch = Patch;

    fn new(rate: f32) -> Self {
        Playing {
            rate, bank: None, before: None, asked: Way::Long, drawer: 0, voice: 0, of: 0, shift: 0.0, free: false, heads: [Head::default(); 3], amp: Envelope::default(), way: Way::Long, since: 0.0, up: 0.0, gone: false, late: 0.0, waits: false, strength: 0.0, vibrato: Sway::default(), drift: Sway::default(),
            rough: 0.0, now: [0.0; 3], to: [0.0; 3], drive: 0.0, growl: 0.0, air: 0.0, rng: Rng::new(1), puff: [0.0; 2], low: [0.0; 2], split: 0.1, pan: (1.0, 1.0), wait: 0, fresh: true,
        }
    }

    fn start(&mut self, note: &Note, p: &Patch, how: Start) {
        if how == Start::New {
            self.heads = [Head::default(); 3];
            self.amp.reset();
            (self.low, self.fresh) = ([0.0; 2], true);
            self.vibrato.start(0.5 + 0.1 * note.chance(31));
            self.drift.start(note.chance(32));
            self.rough = 3.0 * note.chance(33);
            self.rng.reseed(u64::from(note.seed) | 1 << 33);
            self.puff = [0.0; 2];
        }
        (self.gone, self.up, self.wait) = (false, 0.0, 0);
        // Nobody of several begins at the same moment.
        self.late = if note.part.0 > 0 && how == Start::New { (0.002 + 0.024 * p.loose) * (0.3 + 0.7 * note.chance(34).abs()) } else { 0.0 };
        let zone = p.zone(note.key);
        // A key with nothing under it is silent.
        if p.map.is_some() && zone.is_none() { (self.bank, self.waits) = (None, false); return; }
        self.drawer = zone.map_or(0, |z| usize::from(z.file).min(1));
        self.bank = p.drawers[self.drawer].bank.clone();
        self.begin(note, p, how);
    }

    fn stop(&mut self, _: &Note, _: &Patch) {
        (self.gone, self.up) = (true, 0.0);
        if !self.free || self.way.held() { self.amp.stop(); }
    }

    fn render(&mut self, note: &Note, p: &Patch, left: &mut [f32], right: &mut [f32]) -> bool {
        if self.waits {
            // Late, but there: a held key sounds as soon as its recordings have come.
            if self.gone { return false; }
            self.bank = p.drawers[self.drawer].bank.clone();
            self.begin(note, p, Start::New);
            if self.waits { return true; }
        }
        let Some(mut bank) = self.bank.take() else { return false };
        let weights = drumset::weights();
        let (top, foot) = [5_200.0, 700.0].map(|hz: f32| 1.0 - (-std::f32::consts::TAU * hz / self.rate).exp()).into();
        // Short notes end by themselves; a fall needs its time.
        let release = if !self.way.held() { p.release.max(if p.finger { 0.015 } else { 0.12 }) } else if self.way == Way::Roll { p.release.min(0.5) } else if p.fall > 0.01 { p.release.max(0.30 + 0.35 * p.fall) } else { p.release };
        let amp = if self.way.held() || p.ring.is_infinite() { Shape::new(p.attack, 1.0, 1.0, release, self.rate) } else { Shape::new(p.attack, p.ring, 0.0, release, self.rate) };
        let mut at = 0;
        while at < left.len() {
            if self.late > 0.0 {
                let n = ((self.late * self.rate) as usize + 1).min(left.len() - at);
                self.late -= n as f32 / self.rate;
                at += n;
                continue;
            }
            if self.wait == 0 {
                self.bank = Some(bank);
                self.turn(note, p);
                bank = match self.bank.take() { Some(bank) => bank, None => return false };
                self.look(note, p, &bank);
                self.wait = LOOK;
            }
            let n = self.wait.min(left.len() - at);
            let each = 1.0 / self.wait as f32;
            let (mut a, mut b) = ([0.0f32; LOOK], [0.0f32; LOOK]);
            for h in self.heads.iter_mut().filter(|h| h.on) {
                let from = match &self.before { Some(before) if h.was => before, _ => &bank };
                let c = &from.cuts[h.cut];
                let rise = (h.to - h.level) * each;
                let (end, back) = match c.ring { Some((a, b)) => (b as f64, (b - a) as f64), None => (c.len as f64, 0.0) };
                for (a, b) in a[..n].iter_mut().zip(&mut b[..n]) {
                    let [l, r] = from.at(c, h.x, weights);
                    h.level += rise;
                    *a += l * h.level;
                    *b += r * h.level;
                    h.x += h.step;
                    if h.x >= end { if back > 0.0 { h.x -= back; } else { h.on = false; break; } }
                }
            }
            let by: [f32; 3] = std::array::from_fn(|k| (self.to[k] - self.now[k]) * each);
            let drive = self.drive;
            for (i, (l, r)) in left[at..at + n].iter_mut().zip(&mut right[at..at + n]).enumerate() {
                for k in 0..3 { self.now[k] += by[k]; }
                let g = self.now[0] * self.amp.next(&amp) * self.now[2];
                let mut y = [0.0; 2];
                for (s, x) in [a[i], b[i]].into_iter().enumerate() {
                    self.low[s] += self.split * (x - self.low[s]);
                    let v = self.low[s] + self.now[1] * (x - self.low[s]);
                    y[s] = if drive > 0.0 { let h = (7.0 * v).clamp(-3.0, 3.0); v + drive * (h * (27.0 + h * h) / (27.0 + 9.0 * h * h) * 0.20 - 0.55 * v) } else { v };
                }
                let puff = if self.air > 1e-4 {
                    self.puff[0] += top * (self.rng.next_bipolar() - self.puff[0]);
                    self.puff[1] += foot * (self.puff[0] - self.puff[1]);
                    self.air * (self.puff[0] - self.puff[1])
                } else { 0.0 };
                *l += g * self.pan.0 * (y[0] + puff);
                *r += g * self.pan.1 * (y[1] + puff);
            }
            at += n;
            self.wait -= n;
        }
        self.bank = Some(bank);
        self.late > 0.0 || (self.amp.on() && self.heads.iter().any(|h| h.on))
    }
}

/// The effects stand alone behind them.
pub struct Straight;
impl Stage for Straight {
    type Patch = Patch;
    fn new(_: f32) -> Self { Straight }
    fn reset(&mut self) {}
    fn run(&mut self, _: &Patch, _: &mut [f32], _: &mut [f32]) {}
}

// ------------------------------------------------------------------------------------------------ the settings

/// The settings of an instrument of recordings: who plays and how, its own large knobs, and what all of this kind have.
/// `held` for those that last as long as a key is down, `struck` for those that ring and go.
#[macro_export]
macro_rules! player_settings {
    (held: $who:expr, $ways:expr, [$($own:expr),* $(,)?]) => {
        $crate::player_settings!(@ $crate::kit::players::HELD, [aq_ui::power("bypass"), aq_ui::control::names("player", "Instrument", $who, 0), aq_ui::control::names("way", "Style", $ways, 0), $($own),*]);
    };
    (struck: $who:expr, [$($own:expr),* $(,)?]) => {
        $crate::player_settings!(@ $crate::kit::players::STRUCK, [aq_ui::power("bypass"), aq_ui::control::names("player", "Instrument", $who, 0), $($own),*]);
    };
    (@ $more:expr, [$($own:expr),*]) => {
        const ALL: &[aq_ui::Param] = &[$($own),*];
        const MORE: &[aq_ui::Param] = $more;
        pub const PARAMS: [aq_ui::Param; ALL.len() + MORE.len()] = {
            let mut all = [ALL[0]; ALL.len() + MORE.len()];
            let mut k = 0;
            while k < all.len() { all[k] = if k < ALL.len() { ALL[k] } else { MORE[k - ALL.len()] }; k += 1; }
            all
        };
    };
}

const fn bend() -> Param { Param { id: "bend", name: "Bend", scale: Scale::Even { min: 0.0, max: 12.0, steps: 12, digits: 0, unit: " st", low: "" }, start: 2 } }
const ECHOES: &[&str] = &["1/16", "1/8", "1/8 Dot", "1/4", "1/4 Dot", "1/2"];

/// What all of them have that last as long as a key is down.
pub const HELD: &[Param] = &[
    names("players", "Players", &["1", "2", "3", "4"], 0), percent("spread", "Spread", 0, 100, 60), percent("loose", "Human", 0, 100, 30),
    percent("bright", "Bright", -100, 100, 0), percent("touch", "Touch", 0, 100, 70), percent("tight", "Tight", 0, 100, 0), time("attack", "Attack", 1.0, 4_000.0, 0), time("release", "Release", 20.0, 4_000.0, 235),
    time("swell_time", "Swell Time", 100.0, 8_000.0, 361), Param { id: "rate", name: "Vibrato Rate", scale: Scale::Even { min: 3.0, max: 8.0, steps: 50, digits: 1, unit: " Hz", low: "" }, start: 22 }, time("late", "Vibrato Delay", 1.0, 3_000.0, 432),
    names("mode", "Play", &["Poly", "Mono", "Legato"], 0), time("glide", "Glide", 1.0, 2_000.0, 0).low("Off"), time("legato", "Legato", 10.0, 400.0, 291), percent("wheel", "Wheel Swell", 0, 100, 60), percent("wheel_vibrato", "Wheel Vibrato", 0, 100, 30), bend(),
    percent("chorus", "Chorus", 0, 100, 0), percent("tone", "Tone", -100, 100, 0), percent("echo", "Echo", 0, 100, 0), names("echo_time", "Echo Time", ECHOES, 2), time("size", "Room Size", 250.0, 4_000.0, 402), percent("width", "Width", 0, 150, 100), decibels("level", "Level", -18, 12, 0),
];

/// Under the large knobs of one that is held.
pub const HELD_TABS: &[AqTab] = &[
    AqTab::new("Section", &["players", "spread", "loose"]), AqTab::new("Sound", &["bright", "touch", "tight", "attack", "release"]), AqTab::new("Motion", &["swell_time", "rate", "late"]),
    AqTab::new("Play", &["mode", "glide", "legato", "wheel", "wheel_vibrato", "bend"]), AqTab::new("FX", &["chorus", "tone", "echo", "echo_time", "size", "width", "level"]),
];

/// What all of them have that ring and go.
pub const STRUCK: &[Param] = &[
    names("players", "Players", &["1", "2", "3"], 0), percent("spread", "Spread", 0, 100, 60), percent("loose", "Human", 0, 100, 20), percent("touch", "Touch", 0, 100, 75), time("attack", "Attack", 1.0, 2_000.0, 0),
    names("mode", "Play", &["Poly", "Mono"], 0), percent("wheel", "Wheel Bright", 0, 100, 60), bend(),
    percent("chorus", "Chorus", 0, 100, 0), percent("tremolo", "Tremolo", 0, 100, 0), Param { id: "tremolo_hz", name: "Tremolo Rate", scale: Scale::Even { min: 0.5, max: 10.0, steps: 95, digits: 1, unit: " Hz", low: "" }, start: 45 },
    names("echo_time", "Echo Time", ECHOES, 2), time("size", "Room Size", 250.0, 4_000.0, 402), percent("width", "Width", 0, 150, 100), decibels("level", "Level", -18, 12, 0),
];

/// Under the large knobs of one that is struck.
pub const STRUCK_TABS: &[AqTab] = &[
    AqTab::new("Play", &["players", "spread", "loose", "touch", "attack", "mode", "wheel", "bend"]), AqTab::new("FX", &["chorus", "tremolo", "tremolo_hz", "echo_time", "size", "width", "level"]),
];

/// How many seconds a stroke rings for a knob from 0 to 1: at the top, as long as it was recorded.
pub fn ring(part: f32) -> f32 { if part >= 0.995 { f32::INFINITY } else { 0.04 * 100f32.powf(part.max(0.0)) } }

/// Quarter notes of the names of an echo.
const ECHO_BEATS: [f32; 6] = [0.25, 0.5, 0.75, 1.0, 1.5, 2.0];

/// The settings of an instrument of recordings, whichever of these it has; the others stand where they change nothing.
pub fn read(p: &ParamView<'_>, song: &Song, files: &[&'static File], ways: &[Way]) -> Read<Patch> {
    let get = |id: &str, or: f32| p.defs.iter().position(|d| d.id == id).map_or(or, |k| p.f(k));
    let step = |id: &str| p.defs.iter().position(|d| d.id == id).map_or(0, |k| p.i(k).max(0) as usize);
    let part = |id: &str| get(id, 0.0) / 100.0;
    let ms = |id: &str, or: f32| get(id, or) / 1_000.0;
    let tempo = song.tempo.clamp(20.0, 999.0);
    Read {
        patch: Patch {
            way: ways[step("way").min(ways.len() - 1)], touch: get("touch", 70.0) / 100.0, bright: part("bright"), tight: part("tight"), bite: part("bite"), octave: part("octave"), attack: ms("attack", 0.5).max(0.0005), release: ms("release", 150.0),
            legato: ms("legato", 60.0), vibrato: part("vibrato"), vibrato_hz: get("rate", 5.3), vibrato_late: ms("late", 300.0), scoop: part("scoop"), fall: part("fall"), growl: part("growl"), air: part("air"), swell: part("swell"),
            swell_time: ms("swell_time", 1_000.0), spread: part("spread"), loose: get("loose", 30.0) / 100.0, wheel: part("wheel"), wheel_vibrato: part("wheel_vibrato"), ..Patch::new(files[step("player").min(files.len() - 1)])
        },
        hands: Hands {
            mode: [Mode::Poly, Mode::Mono, Mode::Legato][step("mode").min(2)], each: step("players") + 1, glide: if step("glide") == 0 { 0.0 } else { ms("glide", 0.0) }, bends: get("bend", 2.0), ..Hands::default()
        },
        behind: Behind {
            tone: part("tone"), chorus: part("chorus"), tremolo: part("tremolo"), tremolo_hz: get("tremolo_hz", 5.0), echo: part("echo"), echo_seconds: (ECHO_BEATS[step("echo_time").min(5)] * 60.0 / tempo).min(2.0), space: part("space"),
            room: ms("size", 1_400.0), width: get("width", 100.0) / 100.0, level_db: get("level", 0.0), ..Behind::default()
        },
    }
}

/// For the picture: how loud the newest note is, the key of one that sounds, which thing of a table was struck last, how
/// loud the loudest is, and how loud each thing of a table.
pub fn show(player: &Player<Playing>, out: &mut [f32; 128]) {
    if let Some(v) = player.newest() { out[0] = v.level(); }
    if let Some(v) = player.latest() { out[2] = v.of() as f32; }
    for (v, note) in player.sounding() {
        let level = v.level();
        (out[1], out[3]) = (f32::from(note.key), out[3].max(level));
        if let Some(of) = out[4..].get_mut(v.of()) { *of = of.max(level); }
    }
}

/// What a module of the suite is, when its sound is that of recordings: `FILES`, `WAYS` and `PARAMS` stand in it.
#[macro_export]
macro_rules! kit_recorded {
    ($voices:expr, $trim:expr) => { $crate::kit_recorded!($voices, $trim, |p, song| $crate::kit::players::read(p, song, &FILES, &WAYS)); };
    ($voices:expr, $trim:expr, $read:expr) => {
        pub struct Sound;
        impl $crate::kit::Instrument for Sound {
            type Voice = $crate::kit::players::Playing;
            type Stage = $crate::kit::players::Straight;
            const PARAMS: &'static [aq_ui::Param] = &PARAMS;
            const VOICES: usize = $voices;
            const TRIM_DB: f32 = $trim;
            fn read(p: $crate::core::ParamView<'_>, song: &aquila_synths::Song) -> $crate::kit::Read<$crate::kit::players::Patch> {
                let read: fn(&$crate::core::ParamView<'_>, &aquila_synths::Song) -> $crate::kit::Read<$crate::kit::players::Patch> = $read;
                read(&p, song)
            }
            fn fetch(new: &mut $crate::kit::players::Patch, old: &$crate::kit::players::Patch, _: &[u8], wait: bool) -> bool { new.fetch(old, wait) }
            fn show(player: &aquila_synths::Player<$crate::kit::players::Playing>, _: &$crate::kit::players::Patch, out: &mut [f32; 128]) { $crate::kit::players::show(player, out); }
        }
    };
}

/// How many cents above `hz` times `partial` a sound is, on average: a vibrato goes to both sides of its note.
#[doc(hidden)]
pub fn above(v: &[f32], rate: f32, hz: f64, partial: f64) -> f64 {
    use std::f64::consts::TAU;
    let (rate, n) = (f64::from(rate), ((6.0 * f64::from(rate) / hz) as usize).clamp(256, v.len() / 3));
    let (hop, turn) = (n / 2, TAU * hz * partial / rate);
    let at = |from: usize| {
        v[from..from + n].iter().enumerate().fold((0.0, 0.0), |(a, b), (k, x)| {
            let (x, p) = (f64::from(*x) * (0.5 - 0.5 * (TAU * (k as f64 + 0.5) / n as f64).cos()), turn * (from + k) as f64);
            (a + x * p.cos(), b - x * p.sin())
        })
    };
    let all: Vec<(f64, f64)> = (0..=(v.len() - n) / hop).map(|k| at(k * hop)).collect();
    let (re, im) = all.windows(2).fold((0.0, 0.0), |(a, b), w| (a + w[0].0 * w[1].0 + w[0].1 * w[1].1, b + w[0].0 * w[1].1 - w[0].1 * w[1].0));
    1_200.0 * (1.0 + im.atan2(re) * rate / (TAU * hop as f64 * hz * partial)).log2()
}

/// For the tests of such an instrument: whoever plays is in tune over all of its keys and as loud as the others, goes on
/// for as long as a key is down, and is silent soon after.
#[doc(hidden)]
pub fn trial<I: super::Instrument>(files: &[&'static File], names: &[&str], plain: &[(&str, &str)]) {
    use super::proof::{RATE, heard, part, play};
    use crate::audit::Stereo;
    let with = |more: &[(&'static str, String)]| -> Vec<(String, String)> {
        let over = more.iter().map(|m| (m.0.to_string(), m.1.clone()));
        plain.iter().filter(|p| more.iter().all(|m| m.0 != p.0)).map(|p| (p.0.to_string(), p.1.to_string())).chain(over).collect()
    };
    let sound = |more: &[(&'static str, String)], key: u8, hold: f32, seconds: f32| {
        let all = with(more);
        play::<I>(&all.iter().map(|p| (p.0.as_str(), p.1.as_str())).collect::<Vec<_>>(), &[key], 0.8, hold, seconds)
    };
    let mut wrong = Vec::new();
    for (file, name) in files.iter().zip(names) {
        let (low, high) = file.range();
        let held = file.has(Way::Long) || file.has(Way::Vibrato);
        let mut louds = Vec::new();
        for k in 0..=6 {
            let key = low + ((u32::from(high - low) * k) / 6) as u8;
            let v = sound(&[("player", name.to_string())], key, 1.6, 1.6);
            let (from, to) = if held { (0.5, 1.5) } else { (0.05, 0.6) };
            let want = f64::from(aquila_synths::player::hertz(f32::from(key)));
            // The lowest partial of a low note is weak: three of them say it together. What is struck has no others.
            let mut all = [1.0, 2.0, 3.0].map(|k| above(part(&v, from, to), RATE, want, k));
            all.sort_by(f64::total_cmp);
            let off = if held { all[1] } else { 1_200.0 * (crate::audit::exact_pitch(part(&v, from, to), RATE, want) / want).log2() };
            if std::env::var_os("AQ_TRIAL").is_some() { println!("  {name} {key}: {off:+.0} ({:.0?}) {:.1} {:.1}", [1.0, 2.0, 3.0].map(|k| 1_200.0 * (crate::audit::exact_pitch(part(&v, from, to), RATE, k * want) / (k * want)).log2()), heard(part(&v, from, to)), heard(part(&Stereo { l: v.r.clone(), r: Vec::new() }, from, to))); }
            if off.abs() > if held { 15.0 } else { 25.0 } { wrong.push(format!("{name}, key {key}: {off:+.0} cents")); }
            // A stroke is as loud as its loudest tenth of a second.
            let both = |a: f32, b: f32| { let r = Stereo { l: v.r.clone(), r: Vec::new() }; 10.0 * (0.5 * (10f64.powf(heard(part(&v, a, b)) / 10.0) + 10f64.powf(heard(part(&r, a, b)) / 10.0))).log10() };
            louds.push(if held { both(0.4, 1.5) } else { (0..8).map(|k| both(0.05 * k as f32, 0.05 * k as f32 + 0.1)).fold(f64::MIN, f64::max) });
        }
        let (quiet, loud) = louds.iter().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
        println!("{name}: keys {low} to {high}, {quiet:.1} to {loud:.1} dB");
        if loud - quiet > 8.0 { wrong.push(format!("{name}: from {quiet:.1} to {loud:.1} dB over its keys: {louds:.0?}")); }
        if held {
            let v = sound(&[("player", name.to_string()), ("release", "100 ms".into())], low / 2 + high / 2, 9.0, 10.0);
            let at = |t: f32| heard(part(&v, t, t + 0.8));
            if (at(8.1) - at(1.0)).abs() > 4.5 { wrong.push(format!("{name}: {:.1} dB after one second, {:.1} after eight", at(1.0), at(8.1))); }
            if at(9.2) > -75.0 { wrong.push(format!("{name}: still {:.1} dB after the key came up", at(9.2))); }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// For the tests of such an instrument: every file opens, every take is in tune and as loud as the others, and no loop has
/// a seam.
#[doc(hidden)]
pub fn proof(files: &[&'static File]) {
    for file in files {
        let begun = std::time::Instant::now();
        let bank = fetch(file).unwrap_or_else(|| panic!("{}: nothing in it", file.name));
        let lines = file.list.lines().count();
        println!("{}: {} takes, {:.0} s, {:.0} MB in {:.0} ms", file.name, bank.cuts.len(), bank.frames.len() as f64 / bank.many as f64 / RATE, bank.frames.len() as f64 * 2.0 / 1e6, begun.elapsed().as_secs_f64() * 1e3);
        assert_eq!(bank.cuts.len(), lines, "{}: some of its takes are not where the list says", file.name);
        let weights = drumset::weights();
        for c in &bank.cuts {
            let name = format!("{} {:?} {} {}.{}", file.name, c.way, c.key, c.force, c.round);
            let (from, to) = match c.ring { Some((a, b)) => (a, b), None => (0, c.len.min((0.35 * RATE) as usize)) };
            let v: Vec<f32> = (from..to).map(|k| bank.at(c, k as f64, weights)[0]).collect();
            let rms = (v.iter().map(|x| x * x).sum::<f32>() / v.len() as f32).sqrt() * c.gain;
            assert!((0.004..0.9).contains(&rms), "{name}: {:.1} dB", 20.0 * rms.log10());
            if let Some((a, b)) = c.ring {
                // Around the seam it goes on no faster than elsewhere.
                let steepest = v.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
                let over = (bank.at(c, b as f64 - 1.0, weights)[0] - bank.at(c, a as f64, weights)[0]).abs();
                assert!(over <= steepest * 1.05 + 1e-3, "{name}: a seam of {over} where it never goes faster than {steepest}");
                assert!((b - a) as f64 > 0.3 * RATE, "{name}: a loop of only {} ms", (b - a) * 10 / 441);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bank(list: &[(Way, u8, u8, u8)]) -> Bank {
        let cuts = list.iter().map(|&(way, key, force, round)| Cut { voice: 0, way, key, force, round, pitch: f32::from(key), from: 32, len: 1_000, attack: 0, ring: None, gain: 1.0 }).collect();
        Bank { frames: vec![0; 4_000], many: 1, cuts, voices: vec![""] }
    }

    #[test]
    fn the_nearest_key_the_right_strength_and_another_one_each_time() {
        use Way::*;
        let b = bank(&[(Long, 60, 1, 1), (Long, 60, 2, 1), (Long, 60, 2, 2), (Long, 60, 3, 1), (Long, 67, 1, 1), (Short, 60, 1, 1), (Short, 62, 1, 1)]);
        let at = |way, key, force, turn, other| b.pick(0, way, key, force, turn, other).map(|p| p.cut);
        assert_eq!((at(Long, 61.0, 0.1, 0, false), at(Long, 65.0, 0.1, 0, false), at(Long, 20.0, 1.0, 0, false)), (Some(0), Some(4), Some(3)));
        assert_eq!((at(Long, 60.0, 0.5, 0, false), at(Long, 60.0, 0.5, 1, false), at(Long, 60.0, 0.5, 2, false)), (Some(1), Some(2), Some(1)));
        // One short take: its neighbour takes turns with it. Another player takes the neighbour's at once.
        assert_eq!((at(Short, 60.0, 0.5, 0, false), at(Short, 60.0, 0.5, 1, false), at(Short, 60.0, 0.5, 0, true)), (Some(5), Some(6), Some(6)));
        // What nobody recorded is played in the way nearest to it.
        assert_eq!((at(Mute, 60.0, 0.0, 0, false), at(Bounced, 60.0, 0.0, 0, false), at(Roll, 60.0, 0.0, 0, false)), (Some(0), Some(5), None));
        let off = |force| b.pick(0, Long, 60.0, force, 0, false).unwrap().off;
        assert!(off(0.34) < off(0.5) && off(0.5) < off(0.65) && off(0.5).abs() < 0.01);
    }

    #[test]
    fn the_mean_pitch_is_that_of_the_middle_of_a_vibrato() {
        // Ten cents above 440 Hz, and thirty to either side of it, five times in a second.
        let mut turn = 0.0f64;
        let v: Vec<f32> = (0..48_000).map(|k| { let cents = 10.0 + 30.0 * (std::f64::consts::TAU * 5.0 * k as f64 / 48_000.0).sin(); turn += std::f64::consts::TAU * 440.0 * (cents / 1_200.0).exp2() / 48_000.0; (0.5 * turn.sin() + 0.2 * (2.0 * turn).sin()) as f32 }).collect();
        for k in [1.0, 2.0] { let off = above(&v, 48_000.0, 440.0, k); assert!((off - 10.0).abs() < 0.6, "{off}"); }
    }

    #[test]
    fn a_loop_closes() {
        let mut frames: Vec<i16> = (0..6_000).map(|k| (9_000.0 * (k as f32 * 0.05).sin()) as i16).collect();
        let c = Cut { voice: 0, way: Way::Long, key: 60, force: 1, round: 1, pitch: 60.0, from: 100, len: 4_060, attack: 0, ring: Some((900, 4_000)), gain: 1.0 };
        seam(&mut frames, 1, &c);
        assert_eq!(frames[100 + 4_000..100 + 4_000 + TAPS], frames[100 + 900..100 + 900 + TAPS]);
        assert!((i32::from(frames[4_099]) - i32::from(frames[999])).abs() < 2);
    }
}
