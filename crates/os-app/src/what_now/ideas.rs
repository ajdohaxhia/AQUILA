// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! What a song could do next. It is looked at as somebody would who sits beside: who plays what, which chords there are, where
//! something new comes in, and what is missing. Every idea is made of that, and is the whole song once more with the idea in it;
//! nothing here touches the song that is open.

use std::collections::BTreeMap;

use os_model::{Channel, Clip, ClipSource, Note, Pattern, PlaylistTrackMode, Project, Rgb};

/// What a track is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind { Voice, Drums, Bass, Chords, Melody, Other }

/// A note where it is heard in the song.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Heard { at: u32, long: u32, key: u16, velocity: u8, channel: u16 }

#[derive(Clone, Debug)]
struct Track { kind: Kind, name: String, clips: Vec<Clip>, notes: Vec<Heard> }

/// A chord, from when on and how long: its root, and whether its third is a small one.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Chord { at: u32, long: u32, root: u8, minor: bool }

const NAMES: [&str; 12] = ["C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B"];
impl Chord {
    fn name(&self) -> String { format!("{}{}", NAMES[usize::from(self.root)], if self.minor { "m" } else { "" }) }
    fn tones(&self) -> [u8; 3] { [self.root, (self.root + if self.minor { 3 } else { 4 }) % 12, (self.root + 7) % 12] }
}

/// What the music feels like, by its speed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Feel { Slow, Swung, Steady, Dance, Half }

impl Feel {
    fn of(tempo: f64) -> Feel { match tempo { ..82.0 => Feel::Slow, ..100.0 => Feel::Swung, ..117.0 => Feel::Steady, ..131.0 => Feel::Dance, _ => Feel::Half } }
}

/// The song as one finds it.
pub(super) struct Song<'a> { p: &'a Project, bar: u32, step: u32, from: u32, end: u32, feel: Feel, tracks: Vec<Track>, chords: Vec<Chord> }

/// What can be done: a change that is there to be heard, or a window that helps with it.
pub(super) enum Way { Changed(Box<Project>), Energy, Clash, Study }

pub(super) struct Idea {
    pub what: &'static str,
    pub why: &'static str,
    /// What the reason leaves room for: a bar, a few chords.
    pub with: String,
    pub way: Way,
    /// Where it is heard best, in ticks; `None`: where most is going on.
    pub span: Option<(u64, u64)>,
}

/// The sounds that new tracks begin with: a plug-in with one of its presets, made ready by the program.
pub(super) type Sound<'a> = &'a dyn Fn(&str, &str) -> Option<Vec<u8>>;

fn plugin(c: &Channel) -> String { crate::project_plugins::plugin_title(c).unwrap_or_default() }
fn rank(name: &str) -> usize { crate::mix_lens::rank(name) }

fn notes_of(p: &Project, c: &Clip, step: u32) -> Vec<Heard> {
    let ClipSource::Pattern(n) = c.source else { return Vec::new() };
    let Some(q) = p.pattern(n) else { return Vec::new() };
    let rate = c.pattern_rate();
    // Without a window of its own a clip plays all of its pattern, as the engine does.
    let (a, long) = c.window.map_or((0.0, f64::from(p.pattern_length(n))), |w| (w.0, f64::from(c.length) * rate));
    let b = a + long;
    q.notes.iter().filter(|n| !n.muted() && (a..b).contains(&f64::from(n.position)) && p.channel(n.channel).is_some_and(|ch| ch.enabled)).map(|n| Heard {
        at: c.position + ((f64::from(n.position) - a) / rate).round() as u32,
        long: ((f64::from(if n.length == 0 { step } else { n.length }) / rate) as u32).max(1),
        key: n.key, velocity: n.velocity, channel: n.channel,
    }).collect()
}

fn drums(c: &Channel) -> bool {
    let plugin = plugin(c);
    plugin.contains("Drum") || plugin.contains("Perc") || (1..=3).contains(&rank(c.name.as_deref().unwrap_or("")))
}

/// How many notes sound at once where notes begin, and how high they lie.
fn shape(notes: &[Heard], step: u32) -> (f32, f32) {
    let mut at: BTreeMap<u32, u32> = BTreeMap::new();
    for n in notes { *at.entry(n.at / step.max(1)).or_default() += 1; }
    (notes.len() as f32 / at.len().max(1) as f32, notes.iter().map(|n| f32::from(n.key)).sum::<f32>() / notes.len().max(1) as f32)
}

fn kind(p: &Project, name: &str, clips: &[Clip], notes: &[Heard], step: u32) -> Kind {
    let players: Vec<&Channel> = {
        let mut ids: Vec<u16> = clips.iter().filter_map(|c| match c.source { ClipSource::Channel(k) => Some(k), _ => None }).chain(notes.iter().map(|n| n.channel)).collect();
        ids.sort_unstable();
        ids.dedup();
        ids.into_iter().filter_map(|k| p.channel(k)).collect()
    };
    if !players.is_empty() && 2 * players.iter().filter(|c| drums(c)).count() > players.len() { return Kind::Drums; }
    let said = std::iter::once(name).map(str::to_owned).chain(players.iter().filter_map(|c| c.name.clone())).chain(players.iter().map(|c| plugin(c))).map(|n| rank(&n)).find(|r| *r != 6).unwrap_or(6);
    let (many, high) = shape(notes, step);
    match said {
        0 => Kind::Voice,
        1..=3 => Kind::Drums,
        5 => Kind::Bass,
        _ if notes.is_empty() => if said == 4 { Kind::Melody } else { Kind::Other },
        _ if high < 46.0 && many < 1.6 => Kind::Bass,
        _ if many >= 2.0 => Kind::Chords,
        7 => Kind::Other,
        _ => Kind::Melody,
    }
}

/// The chords of the song, half a bar at a time, as far as they can be told.
fn chords(tracks: &[Track], from: u32, end: u32, bar: u32) -> Vec<Chord> {
    let half = (bar / 2).max(1);
    let mut out: Vec<Chord> = Vec::new();
    let mut at = from;
    while at < end {
        let (mut weight, mut low) = ([0.0f32; 12], (u16::MAX, 0u8));
        for t in tracks {
            let much = match t.kind { Kind::Chords => 1.0, Kind::Bass => 0.8, Kind::Melody => 0.35, _ => continue };
            for n in &t.notes {
                let long = (n.at + n.long).min(at + half).saturating_sub(n.at.max(at));
                if long == 0 { continue; }
                weight[usize::from(n.key % 12)] += much * (long as f32 / half as f32).min(1.0) * (0.4 + f32::from(n.velocity) / 128.0);
                if t.kind != Kind::Melody && n.key < low.0 { low = (n.key, (n.key % 12) as u8); }
            }
        }
        let whole: f32 = weight.iter().sum();
        if whole > 0.0 && weight.iter().filter(|w| **w > 0.04 * whole).count() >= 2 {
            let best = (0..24u8).map(|k| {
                let c = Chord { at, long: half, root: k % 12, minor: k >= 12 };
                let [r, t, f] = c.tones().map(|k| weight[usize::from(k)]);
                // All three should be there; what else sounds speaks against it, and the lowest note is most often the root.
                let fit = r + t + f - 0.5 * (whole - r - t - f) + if low.0 != u16::MAX && low.1 == c.root { 0.28 * whole } else { 0.0 } - if t == 0.0 { 0.22 * whole } else { 0.0 } - if r == 0.0 { 0.3 * whole } else { 0.0 };
                (fit, c)
            }).max_by(|a, b| a.0.total_cmp(&b.0)).filter(|b| b.0 > 0.5 * whole);
            let found = best.map(|b| b.1).or_else(|| out.last().filter(|l| l.at + l.long == at).map(|l| Chord { at, ..*l }));
            if let Some(c) = found {
                match out.last_mut() {
                    Some(l) if (l.root, l.minor, l.at + l.long) == (c.root, c.minor, at) && !(at - from).is_multiple_of(bar) => l.long += half,
                    _ => out.push(Chord { long: half, ..c }),
                }
            }
        }
        at += half;
    }
    out
}

impl<'a> Song<'a> {
    pub(super) fn of(p: &'a Project, tempo: f64) -> Option<Song<'a>> {
        let arr = p.arrangement()?;
        let (bar, step) = (p.bar_ticks().max(1), (p.beat_ticks() / 4).max(1));
        let on = |t: u16| arr.tracks.get(usize::from(t)).is_none_or(|t| t.enabled);
        let heard: Vec<&Clip> = arr.clips.iter().filter(|c| !c.muted && c.length > 0 && on(c.track) && !matches!(c.source, ClipSource::Channel(k) if p.automation(k).is_some())).collect();
        let (from, end) = (heard.iter().map(|c| c.position).min()? / bar * bar, heard.iter().map(|c| c.end()).max()?.div_ceil(bar) * bar);
        let mut rows: Vec<u16> = heard.iter().map(|c| c.track).collect();
        rows.sort_unstable();
        rows.dedup();
        let tracks: Vec<Track> = rows.into_iter().map(|row| {
            let clips: Vec<Clip> = heard.iter().filter(|c| c.track == row).map(|c| (*c).clone()).collect();
            let notes: Vec<Heard> = clips.iter().flat_map(|c| notes_of(p, c, step)).collect();
            let name = arr.tracks.get(usize::from(row)).and_then(|t| t.name.clone()).unwrap_or_default();
            Track { kind: kind(p, &name, &clips, &notes, step), name, clips, notes }
        }).collect();
        let chords = chords(&tracks, from, end, bar);
        Some(Song { p, bar, step, from, end, feel: Feel::of(tempo), tracks, chords })
    }

    /// A song in which nothing plays yet: four bars to begin with.
    pub(super) fn empty(p: &'a Project, tempo: f64) -> Song<'a> {
        let (bar, step) = (p.bar_ticks().max(1), (p.beat_ticks() / 4).max(1));
        Song { p, bar, step, from: 0, end: 4 * bar, feel: Feel::of(tempo), tracks: Vec::new(), chords: Vec::new() }
    }

    fn has(&self, kind: Kind) -> bool { self.tracks.iter().any(|t| t.kind == kind) }
    fn bars(&self) -> u32 { (self.end - self.from) / self.bar }
    /// Where a moment lies in its four bars: what comes back after them is played the same way.
    fn turn(&self, at: u32) -> u32 { (at - self.from) % (4 * self.bar) }
    fn plays(t: &Track, from: u32, to: u32) -> bool { t.clips.iter().any(|c| c.position < to && c.end() > from) }
    fn full(&self, from: u32, to: u32) -> usize { self.tracks.iter().filter(|t| Self::plays(t, from, to)).count() }

    /// Where the song opens up: the bar at which the most comes in, with something before it and something after it.
    fn opens(&self) -> Option<u32> {
        let every = if self.bars() >= 16 { 4 } else { 2 };
        let all = (1..self.bars()).filter(|b| b.is_multiple_of(every)).map(|b| self.from + b * self.bar).filter(|t| self.full(t - self.bar, *t) > 0 && self.full(*t, t + self.bar) > 0);
        let gain = |t: u32| self.tracks.iter().filter(|k| Self::plays(k, t, t + self.bar) && !Self::plays(k, t - self.bar, t)).count();
        // Where nothing new comes in, the middle is a place as good as any.
        all.map(|t| (gain(t), u32::from((t - self.from) * 2 == self.end - self.from), (t - self.from) / self.bar % 8 == 0, t)).max().map(|b| b.3)
    }

    /// Two bars before a place, and two after it.
    fn around(&self, t: u32) -> (u64, u64) { (u64::from(t.saturating_sub(2 * self.bar).max(self.from)), u64::from((t + 2 * self.bar).min(self.end))) }
}

// ---------------------------------------------------------------------------------------------------- the song once more

/// The song with something in it that was not there.
struct Desk { p: Project, arr: usize }


impl Desk {
    fn new(p: &Project) -> Option<Desk> {
        let number = p.arrangement()?.number;
        Some(Desk { arr: p.arrangements.iter().position(|a| a.number == number)?, p: p.clone() })
    }

    fn free_pattern(&self) -> u16 {
        let used = self.p.patterns.iter().map(|q| q.number).chain(self.p.arrangements.iter().flat_map(|a| &a.clips).filter_map(|c| match c.source { ClipSource::Pattern(n) => Some(n), _ => None })).max().unwrap_or(0);
        used + 1
    }

    fn pattern(&mut self, name: &str, color: Option<Rgb>, length: u32, notes: Vec<Note>) -> u16 {
        let number = self.free_pattern();
        let mut q = Pattern { number, ..Default::default() };
        (q.name, q.color, q.length, q.notes) = (Some(name.to_owned()), color, Some(length), notes);
        q.notes.sort_by_key(|n| (n.position, n.key));
        self.p.patterns.push(q);
        number
    }

    /// An insert that nobody plays into and nothing stands on.
    fn free_insert(&self) -> Option<u16> {
        let p = &self.p;
        p.mixer.iter().filter(|m| m.index > 0 && !m.clip_fx && m.slots.iter().all(Option::is_none)).map(|m| m.index)
            .find(|n| p.channels.iter().all(|c| c.mixer_track != *n) && p.mixer.iter().all(|m| !m.routes.contains(n)))
    }

    /// A track with an instrument of its own: the channel and the row.
    fn track(&mut self, name: &str, plugin: &str, state: Vec<u8>, level: f64, color: Rgb) -> Option<(u16, u16)> {
        let name = crate::prefs::language::Language::current().text(name);
        let insert = self.free_insert()?;
        let arr = &self.p.arrangements[self.arr];
        let row = arr.clips.iter().map(|c| c.track + 1).max().unwrap_or(0).max(arr.tracks.iter().rposition(|t| t.name.is_some()).map_or(0, |k| k as u16 + 1));
        if usize::from(row) >= arr.tracks.len() { return None; }
        let k = os_session::projects::add_plugin_channel(&mut self.p, plugin);
        let c = &mut self.p.channels[k];
        (c.plugin, c.plugin_state) = (Some(os_flp::wrapper::WRAPPER.into()), Some(state));
        (c.name, c.mixer_track, c.color) = (Some(name.to_owned()), insert, Some(color));
        c.volume = level;
        let channel = c.index;
        if let Some(m) = self.p.mixer.iter_mut().find(|m| m.index == insert) { (m.name, m.color) = (Some(name.to_owned()), Some(color)); }
        let t = &mut self.p.arrangements[self.arr].tracks[usize::from(row)];
        (t.name, t.color, t.mode) = (Some(name.to_owned()), Some(color), PlaylistTrackMode::Instrument);
        Some((channel, row))
    }

    fn clip(&mut self, row: u16, pattern: u16, at: u32, long: u32) { self.p.arrangements[self.arr].clips.push(Clip::new(at, long, row, ClipSource::Pattern(pattern))); }

    /// Lays notes that run through the song on a row, four bars to a clip; what is the same is one pattern.
    fn lay(&mut self, name: &str, color: Rgb, channel: u16, row: u16, notes: &[Heard], (from, end, bar): (u32, u32, u32)) {
        let name = crate::prefs::language::Language::current().text(name);
        let long = 4 * bar;
        let mut made: Vec<(Vec<(u32, u32, u16, u8)>, u16)> = Vec::new();
        let mut at = from;
        while at < end {
            let span = long.min(end - at);
            let here: Vec<(u32, u32, u16, u8)> = notes.iter().filter(|n| (at..at + span).contains(&n.at)).map(|n| (n.at - at, n.long.min(at + span - n.at), n.key, n.velocity)).collect();
            if !here.is_empty() {
                let number = made.iter().find(|m| m.0 == here).map(|m| m.1).unwrap_or_else(|| {
                    let notes = here.iter().map(|&(position, length, key, velocity)| Note { position, length, key, velocity, channel, ..Note::step(0, 0) }).collect();
                    let number = self.pattern(name, Some(color), long, notes);
                    made.push((here.clone(), number));
                    number
                });
                self.clip(row, number, at, span);
            }
            at += long;
        }
        if let Some(first) = made.first() { let n = self.p.arrangements[self.arr].number; self.p.instrument_lanes.push((channel, n, row, first.1)); }
    }

    /// The pattern of one clip becomes its own, whole and as it is heard there, and is changed by `edit`, which counts from the
    /// beginning of the clip.
    fn own(&mut self, c: &Clip, edit: impl FnOnce(&mut Vec<Note>)) -> bool {
        let ClipSource::Pattern(n) = c.source else { return false };
        let Some(q) = self.p.pattern(n).cloned() else { return false };
        if c.pattern_rate() != 1.0 { return false; }
        let (a, b) = c.window.unwrap_or((0.0, f64::from(c.length)));
        let mut notes: Vec<Note> = q.notes.iter().filter(|n| (a..b).contains(&f64::from(n.position))).map(|n| { let mut n = n.clone(); n.position -= a as u32; n }).collect();
        edit(&mut notes);
        let number = self.free_pattern();
        let mut own = Pattern { number, length: Some(c.length), notes, ..q };
        own.id = os_model::Id::NONE;
        own.notes.sort_by_key(|n| (n.position, n.key));
        self.p.patterns.push(own);
        let Some(to) = self.p.arrangements[self.arr].clips.iter_mut().find(|k| (k.position, k.track, k.source) == (c.position, c.track, c.source)) else { return false };
        (to.source, to.window) = (ClipSource::Pattern(number), None);
        true
    }

    fn done(mut self) -> Way {
        self.p.arrangements[self.arr].clips.sort_by_key(|c| c.position);
        Way::Changed(Box::new(self.p))
    }
}

/// A little more or a little less each time, always the same for the same place.
fn hand(at: u32, much: i32) -> i32 { let x = at.wrapping_mul(2_654_435_761).rotate_left(13).wrapping_mul(1_597_334_677) >> 16; (x % (2 * much as u32 + 1)) as i32 - much }
fn loud(v: i32, at: u32, much: i32) -> u8 { (v + hand(at, much)).clamp(1, 127) as u8 }

/// Four bars of a drummer: of each drum its key and its sixteenths, X loud, x, o and - ever softer. The bars are played one after
/// the other, and the last leads back to the first.
type Groove = &'static [(u16, [&'static str; 4])];

fn groove(feel: Feel) -> (&'static str, &'static str, f32, Groove) {
    const SWUNG: Groove = &[
        (36, ["X......x..X.....", "X......x..X..o..", "X......x..X.....", "X......x..X...x."]),
        (38, ["....X..-....X...", "....X.......X.-.", "....X..-....X...", "....X.......X..o"]),
        (42, ["x.o.x.o.x.o.x.o.", "x.o.x.o.x.o.x.oo", "x.o.x.o.x.o.x.o.", "x.o.x.o.x.o.x..."]),
        (46, ["................", "................", "................", "..............o."]),
    ];
    const SLOW: Groove = &[
        (36, ["X.......o.x.....", "X..o......X.....", "X.......o.x.....", "X..o......X...o."]),
        (38, ["....x.......x...", "....x.......x..-", "....x.......x...", "....x....-..x..-"]),
        (42, ["o.-.o.-.o.-.o.-.", "o.-.o.-.o.-.o.--", "o.-.o.-.o.-.o.-.", "o.-.o.-.o.-.o..."]),
        (46, ["................", "................", "................", "..............-."]),
    ];
    const STEADY: Groove = &[
        (36, ["X.......X.x.....", "X.....x.X.x.....", "X.......X.x.....", "X.....x.X......."]),
        (38, ["....X.......X...", "....X.......X..-", "....X.......X...", "....X.......xoxX"]),
        (42, ["x.o.x.o.x.o.x.o.", "x.o.x.o.x.o.x.o.", "x.o.x.o.x.o.x.o.", "x.o.x.o.x.o....."]),
        (49, ["x...............", "................", "................", "................"]),
    ];
    const DANCE: Groove = &[
        (36, ["X...X...X...X...", "X...X...X...X...", "X...X...X...X...", "X...X...X...X.x."]),
        (39, ["....x.......x...", "....x.......x...", "....x.......x...", "....x.......x..o"]),
        (46, ["..x...x...x...x.", "..x...x...x...x.", "..x...x...x...x.", "..x...x...x....."]),
        (42, ["o-.-o-.-o-.-o-.-", "o-.-o-.-o-.-o-.o", "o-.-o-.-o-.-o-.-", "o-.-o-.-o-.-o-o-"]),
    ];
    const HALF: Groove = &[
        (36, ["X.........x.....", "X.....x...x..x..", "X.........x.....", "X.....x...x....."]),
        (38, ["........X.......", "........X.......", "........X.......", "........X......."]),
        (42, ["x.o.x.o.x.o.x.o.", "x.o.x.o.x.ooxooo", "x.o.x.o.x.o.x.o.", "x.o.xooox.o.xoxo"]),
        (46, ["................", "................", "................", "..............o."]),
    ];
    match feel {
        Feel::Slow => ("ML Drums", "Lo-Fi", 0.58, SLOW),
        Feel::Swung => ("ML Drums", "Boom Bap", 0.56, SWUNG),
        Feel::Steady => ("AQ Studio Drums", "Studio Pop", 0.5, STEADY),
        Feel::Dance => ("ML Drums", "House", 0.515, DANCE),
        Feel::Half => ("ML Drums", "Trap", 0.5, HALF),
    }
}

/// Where a sixteenth falls when every second one comes a little late.
fn swung(step: u32, k: u32, swing: f32) -> u32 { k / 2 * 2 * step + if k % 2 == 1 { (2.0 * swing * step as f32) as u32 } else { 0 } }

const DRUM_INK: Rgb = Rgb { r: 0xe2, g: 0x57, b: 0x4c };
const BASS_INK: Rgb = Rgb { r: 0x58, g: 0xb3, b: 0x68 };
const PAD_INK: Rgb = Rgb { r: 0x8f, g: 0x6f, b: 0xd1 };
const KEYS_INK: Rgb = Rgb { r: 0x4a, g: 0x90, b: 0xd9 };

fn with_drums(s: &Song, sound: Sound) -> Option<Idea> {
    if s.has(Kind::Drums) { return None; }
    let (plugin, preset, swing, groove) = groove(s.feel);
    let state = sound(plugin, preset)?;
    let mut desk = Desk::new(s.p)?;
    let (channel, row) = desk.track("Drums", plugin, state, 0.72, DRUM_INK)?;
    let mut notes = Vec::new();
    for n in 0..s.bars() {
        for (key, bars) in groove {
            // What marks a beginning is played every eight bars.
            if *key == 49 && n % 8 != 0 { continue; }
            for (k, c) in (0u32..).zip(bars[n as usize % 4].chars()) {
                let v = match c { 'X' => 116, 'x' => 96, 'o' => 72, '-' => 44, _ => continue };
                let at = s.from + n * s.bar + swung(s.step, k, swing);
                if at < s.end { notes.push(Heard { at, long: s.step, key: *key, velocity: loud(v, s.turn(at) ^ u32::from(*key), 5), channel }); }
            }
        }
    }
    desk.lay("Drums", DRUM_INK, channel, row, &notes, (s.from, s.end, s.bar));
    Some(Idea { what: "Drums that go with it", why: "Nothing keeps the time yet.", with: String::new(), way: desk.done(), span: None })
}

/// A few chords in words, each once.
fn told(chords: &[Chord]) -> String {
    let mut names: Vec<String> = Vec::new();
    for c in chords { let n = c.name(); if names.last() != Some(&n) { names.push(n); } }
    names.truncate(4);
    names.join("–")
}

/// The note of a chord's root in the register of a bass.
fn low(root: u8) -> u16 { let k = 24 + u16::from(root); if k < 28 { k + 12 } else { k } }

fn with_bass(s: &Song, sound: Sound) -> Option<Idea> {
    if s.has(Kind::Bass) || s.chords.len() < 2 { return None; }
    let (plugin, preset, level) = match s.feel {
        Feel::Slow => ("AQ Acoustic Bass", "Dusty Upright", 0.78),
        Feel::Swung | Feel::Steady => ("AQ Electric Bass", "Finger Round", 0.84),
        Feel::Dance => ("AQ Sub Bass", "House Sub", 0.94),
        Feel::Half => ("AQ Sub Bass", "Trap 808", 0.94),
    };
    let state = sound(plugin, preset)?;
    let mut desk = Desk::new(s.p)?;
    let (channel, row) = desk.track("Bass", plugin, state, level, BASS_INK)?;
    // It plays with the kick where there is one.
    let kicks: Vec<u32> = s.tracks.iter().filter(|t| t.kind == Kind::Drums).flat_map(|t| &t.notes).filter(|n| match s.p.channel(n.channel) {
        Some(c) if rank(c.name.as_deref().unwrap_or("")) == 1 => true,
        Some(c) => drums(c) && c.plugin.is_some() && matches!(n.key, 35 | 36),
        None => false,
    }).map(|n| n.at).collect();
    let mut notes: Vec<Heard> = Vec::new();
    for (k, c) in s.chords.iter().enumerate() {
        // The last chord leads back to the first: songs go round.
        let (root, next) = (low(c.root), s.chords.get(k + 1).or(s.chords.first()).map(|n| low(n.root)));
        let end = c.at + c.long;
        let on = |x: u32| c.at + x * s.step;
        let mut at: Vec<(u32, i32)> = match s.feel {
            Feel::Dance => (0..c.long / s.step).filter(|x| x % 4 == 2).map(|x| (on(x), 100)).collect(),
            Feel::Steady if kicks.is_empty() => (0..c.long / s.step).step_by(2).map(|x| (on(x), if x % 8 == 0 { 104 } else { 84 })).collect(),
            _ => {
                let with: Vec<(u32, i32)> = kicks.iter().filter(|t| (c.at..end).contains(*t)).map(|t| (*t, 98)).collect();
                if with.is_empty() { vec![(c.at, 102), (on(6), 82)] } else { with }
            }
        };
        at.sort_unstable();
        at.dedup_by(|a, b| a.0.abs_diff(b.0) < s.step / 2);
        at.retain(|a| a.0 < end);
        // A chord begins with its root, whatever the kick does.
        if s.feel != Feel::Dance && at.first().is_none_or(|a| a.0 > c.at + s.step) { at.insert(0, (c.at, 96)); }
        for (n, (t, v)) in at.iter().enumerate() {
            let until = at.get(n + 1).map_or(end, |a| a.0);
            let most = match s.feel { Feel::Half => 8 * s.step, Feel::Dance => 3 * s.step / 2, Feel::Steady => 2 * s.step - s.step / 4, _ => 4 * s.step };
            notes.push(Heard { at: *t, long: (until - t).min(most).max(1), key: root, velocity: loud(*v, s.turn(*t), 5), channel });
        }
        // The last moment of a chord leads over into the next one.
        if let Some(to) = next.filter(|to| *to != root && c.long >= 8 * s.step && !matches!(s.feel, Feel::Half | Feel::Dance)) {
            let t = end - 2 * s.step;
            let key = if to > root { to - if c.minor || to - root < 3 { 2 } else { 1 } } else { to + 2 };
            let fits = |k: u16| s.chords.iter().any(|c| c.tones().contains(&((k % 12) as u8)));
            let key = if fits(key) { key } else { root + 7 };
            for n in notes.iter_mut().filter(|n| n.at < t && n.at + n.long > t) { n.long = t - n.at; }
            notes.retain(|n| n.at < t || n.at >= end);
            notes.push(Heard { at: t, long: 2 * s.step - s.step / 4, key: if key > 45 { key - 12 } else { key }, velocity: loud(78, s.turn(t), 4), channel });
        }
    }
    desk.lay("Bass", BASS_INK, channel, row, &notes, (s.from, s.end, s.bar));
    Some(Idea { what: "A bass under your chords", why: "Nothing plays the low notes yet. It follows {}.", with: told(&s.chords), way: desk.done(), span: None })
}

/// Long notes of the song's own chords, each voice moving as little as it can.
fn with_pad(s: &Song, sound: Sound) -> Option<Idea> {
    let there = |t: &Track| t.kind == Kind::Other && !t.notes.is_empty() || rank(&t.name) == 7 || ["string", "archi", "choir", "coro", "pad"].iter().any(|w| t.name.to_lowercase().contains(w));
    if s.chords.len() < 2 || s.tracks.iter().any(there) { return None; }
    let (name, plugin, preset) = match s.feel {
        Feel::Slow => ("Strings", "AQ Mello", "Tape Strings Soft"),
        Feel::Half => ("Choir", "AQ Choir", "Film Choir"),
        Feel::Dance => ("Strings", "AQ Strings", "Airy Divisi"),
        _ => ("Strings", "AQ Strings", "Mellow Chamber"),
    };
    let state = sound(plugin, preset)?;
    let mut desk = Desk::new(s.p)?;
    let (channel, row) = desk.track(name, plugin, state, 0.50, PAD_INK)?;
    // A long song has them only where it is full.
    let most = (s.from..s.end).step_by(s.bar as usize).map(|t| s.full(t, t + s.bar)).max().unwrap_or(0);
    let wanted = |c: &Chord| s.bars() <= 16 || s.full(c.at, c.at + s.bar) >= most;
    let (mut notes, mut was): (Vec<Heard>, Vec<u16>) = (Vec::new(), vec![57, 60, 64]);
    for c in s.chords.iter().filter(|c| wanted(c)) {
        let best = (0..3).map(|turn| {
            let mut keys: Vec<u16> = (0..3).map(|k| u16::from(c.tones()[(turn + k) % 3])).collect();
            keys[0] += 60;
            for k in 1..3 { keys[k] += 48; while keys[k] <= keys[k - 1] { keys[k] += 12; } }
            if keys[0] > 64 { for k in &mut keys { *k -= 12; } }
            let moved: u32 = keys.iter().zip(&was).map(|(a, b)| u32::from(a.abs_diff(*b))).sum();
            (moved, keys)
        }).min()?.1;
        for key in &best { notes.push(Heard { at: c.at, long: c.long, key: *key, velocity: loud(64, s.turn(c.at) + u32::from(*key), 4), channel }); }
        was = best;
    }
    // A voice that stays where it is goes on sounding.
    notes.sort_by_key(|n| (n.key, n.at));
    let mut held: Vec<Heard> = Vec::new();
    for n in notes {
        match held.last_mut() { Some(l) if l.key == n.key && l.at + l.long == n.at && !(n.at - s.from).is_multiple_of(4 * s.bar) => l.long += n.long, _ => held.push(n) }
    }
    desk.lay(name, PAD_INK, channel, row, &held, (s.from, s.end, s.bar));
    let what = if name == "Choir" { "A choir behind it" } else { "Strings behind it" };
    Some(Idea { what, why: "Long, soft notes of your own chords: {}.", with: told(&s.chords), way: desk.done(), span: None })
}

/// The tune has a second voice above it where the song is at its fullest.
fn with_octave(s: &Song) -> Option<Idea> {
    let tune = s.tracks.iter().filter(|t| t.kind == Kind::Melody && !t.notes.is_empty()).max_by_key(|t| t.notes.len())?;
    let high = tune.notes.iter().map(|n| n.key).max()?;
    if !(55..=88).contains(&high) { return None; }
    // Not where it is doubled already.
    if tune.notes.iter().filter(|n| tune.notes.iter().any(|m| m.at == n.at && m.key == n.key + 12)).count() * 3 > tune.notes.len() { return None; }
    let most = tune.clips.iter().map(|c| s.full(c.position, c.end())).max()?;
    let half = s.from + (s.end - s.from) / 2;
    let clips: Vec<&Clip> = tune.clips.iter().filter(|c| s.full(c.position, c.end()) >= most && (c.position >= half || tune.clips.len() == 1 || s.full(s.from, half) < most)).collect();
    let first = clips.first()?.position;
    let mut desk = Desk::new(s.p)?;
    let mut any = false;
    for c in clips {
        any |= desk.own(c, |notes| {
            let more: Vec<Note> = notes.iter().map(|n| { let mut n = n.clone(); n.key += 12; n.velocity = (f32::from(n.velocity) * 0.62) as u8; n }).collect();
            notes.extend(more);
        });
    }
    any.then(|| Idea { what: "The tune an octave higher too", why: "From bar {} on your melody gets a second voice, softer and above it.", with: ((first - s.from) / s.bar + s.from / s.bar + 1).to_string(), way: desk.done(),
        span: Some((u64::from(first), u64::from((first + 4 * s.bar).min(s.end)))) })
}

/// Drums and bass stop for the last beat before something comes in.
fn with_breath(s: &Song) -> Option<Idea> {
    let t = s.opens()?;
    let beat = 4 * s.step;
    let mut desk = Desk::new(s.p)?;
    let mut cut = 0;
    for k in s.tracks.iter().filter(|k| matches!(k.kind, Kind::Drums | Kind::Bass)) {
        for c in k.clips.iter().filter(|c| c.end() == t && c.position + beat < t && matches!(c.source, ClipSource::Pattern(_)) && c.pattern_rate() == 1.0) {
            let Some(to) = desk.p.arrangements[desk.arr].clips.iter_mut().find(|q| (q.position, q.track, q.source) == (c.position, c.track, c.source)) else { continue };
            to.length -= beat;
            // Without a window of its own a clip plays all of its pattern, however short it looks.
            let a = to.window.map_or(0.0, |w| w.0);
            to.window = Some((a, a + f64::from(to.length)));
            cut += 1;
        }
    }
    let silent = s.tracks.iter().filter(|k| k.kind == Kind::Drums).any(|k| k.notes.iter().any(|n| (t - beat..t).contains(&n.at)));
    (cut > 0 && silent).then(|| Idea { what: "Hold your breath before it opens", why: "Drums and bass stop for one beat before bar {}.", with: (t / s.bar + 1).to_string(), way: desk.done(), span: Some(s.around(t)) })
}

/// The song's own snare leads into what comes.
fn with_fill(s: &Song) -> Option<Idea> {
    let t = s.opens()?;
    let beat = 4 * s.step;
    for k in s.tracks.iter().filter(|k| k.kind == Kind::Drums) {
        let Some(c) = k.clips.iter().find(|c| c.end() == t && c.length >= beat && matches!(c.source, ClipSource::Pattern(_))) else { continue };
        let snare = k.notes.iter().find(|n| s.p.channel(n.channel).is_some_and(|ch| {
            let named = rank(ch.name.as_deref().unwrap_or("")) == 2;
            named || (ch.plugin.is_some() && drums(ch) && matches!(n.key, 38 | 40))
        })).copied();
        let Some(snare) = snare else { continue };
        // Who plays a fill there already needs none.
        if k.notes.iter().filter(|n| (n.channel, n.key) == (snare.channel, snare.key) && (t - beat..t).contains(&n.at)).count() > 2 { return None; }
        let mut desk = Desk::new(s.p)?;
        let from = c.length - beat;
        let done = desk.own(c, |notes| {
            let like = notes.iter().find(|n| (n.channel, n.key) == (snare.channel, snare.key)).cloned().unwrap_or_else(|| Note { channel: snare.channel, key: snare.key, ..Note::step(0, 0) });
            let steady = |n: &Note| s.p.channel(n.channel).is_some_and(|ch| rank(ch.name.as_deref().unwrap_or("")) == 3 || (ch.plugin.is_some() && matches!(n.key, 42 | 44 | 46)));
            notes.retain(|n| n.position < from || !((n.channel, n.key) == (snare.channel, snare.key) || steady(n)));
            for (x, v) in [(0u32, 84i32), (1, 58), (2, 78), (3, 112)] { let mut n = like.clone(); (n.position, n.velocity) = (from + x * s.step, loud(v, x, 3)); notes.push(n); }
        });
        if done { return Some(Idea { what: "A fill before it changes", why: "Your own snare leads into bar {}.", with: (t / s.bar + 1).to_string(), way: desk.done(), span: Some(s.around(t)) }); }
    }
    None
}

/// Hi-hats that are all equally loud become those of a hand.
fn with_hats(s: &Song) -> Option<Idea> {
    let hat = |n: &Note| s.p.channel(n.channel).is_some_and(|c| {
        let name = c.name.as_deref().unwrap_or("").to_lowercase();
        ["hat", "hh", "charleston", "piatt"].iter().any(|w| name.contains(w)) || (c.plugin.is_some() && drums(c) && matches!(n.key, 42 | 44))
    });
    let mut desk = Desk::new(s.p)?;
    let (mut done, mut first) = (0, None);
    for k in s.tracks.iter().filter(|k| k.kind == Kind::Drums) {
        for c in &k.clips {
            let ClipSource::Pattern(n) = c.source else { continue };
            let Some(q) = desk.p.patterns.iter_mut().find(|q| q.number == n) else { continue };
            let all: Vec<u8> = q.notes.iter().filter(|n| hat(n)).map(|n| n.velocity).collect();
            let (low, high) = (all.iter().min().copied().unwrap_or(0), all.iter().max().copied().unwrap_or(0));
            if all.len() < 6 || high - low > 6 { continue; }
            for n in q.notes.iter_mut().filter(|n| hat(n)) {
                let x = (n.position + s.step / 2) / s.step;
                let part = match x % 4 { 0 => 1.0, 2 => 0.74, _ => 0.52 };
                n.velocity = loud((f32::from(high) * part) as i32, n.position, 4);
            }
            done += 1;
            first.get_or_insert(c.position);
        }
    }
    let first = first?;
    (done > 0).then(|| Idea { what: "Hi-hats as a hand plays them", why: "All of them are equally loud now. The ones between the beats step back.", with: String::new(), way: desk.done(),
        span: Some((u64::from(first), u64::from((first + 4 * s.bar).min(s.end)))) })
}

/// Four chords to begin with, as many songs have them, in C major or A minor.
fn with_chords(s: &Song, sound: Sound) -> Option<Idea> {
    // Each chord from its root up, in half tones from C; the first of them is the lowest note.
    let (name, plugin, preset, chords): (_, _, _, [[u16; 4]; 4]) = match s.feel {
        Feel::Slow => ("Keys", "AQ Lo-Fi Keys", "Dusty Tines", [[53, 57, 60, 64], [52, 55, 59, 62], [50, 53, 57, 60], [48, 52, 55, 59]]),
        Feel::Swung => ("Keys", "AQ Electric Piano", "Warm Tines", [[57, 60, 64, 67], [53, 57, 60, 64], [48, 55, 59, 64], [55, 59, 62, 65]]),
        Feel::Steady => ("Piano", "AQ Upright", "Pop Upright", [[48, 55, 60, 64], [55, 59, 62, 67], [57, 60, 64, 69], [53, 57, 60, 65]]),
        Feel::Dance => ("Chords", "AQ Supersaw", "House Stab", [[57, 60, 64, 69], [53, 60, 65, 69], [55, 60, 64, 67], [55, 59, 62, 67]]),
        Feel::Half => ("Music box", "AQ Toy Keys", "Old Music Box", [[69, 72, 76, 81], [65, 69, 72, 77], [62, 65, 69, 74], [64, 67, 71, 76]]),
    };
    let state = sound(plugin, preset)?;
    let mut desk = Desk::new(s.p)?;
    let (channel, row) = desk.track(name, plugin, state, 0.74, KEYS_INK)?;
    // When they are played in a bar, and for how long, in sixteenths.
    let hits: &[(u32, u32, i32)] = match s.feel {
        Feel::Swung => &[(0, 9, 92), (10, 5, 74)],
        Feel::Dance => &[(2, 2, 90), (6, 2, 84), (10, 2, 90), (14, 2, 84)],
        Feel::Half => &[],
        _ => &[(0, 15, 88)],
    };
    let mut notes = Vec::new();
    for (bar, chord) in (0u32..).zip(chords) {
        let at = s.from + bar * s.bar;
        for (x, long, v) in hits {
            // A hand does not strike all keys at the same instant.
            for (n, key) in (0u32..).zip(chord) { notes.push(Heard { at: at + x * s.step + n * s.step / 12, long: long * s.step, key, velocity: loud(*v - 3 * n as i32, at + x * s.step + n, 4), channel }); }
        }
        // A music box plays one note after the other.
        if s.feel == Feel::Half { for (x, n) in (0u32..).step_by(2).zip([0usize, 2, 1, 3, 2, 1, 3, 2]) { notes.push(Heard { at: at + x * s.step, long: 3 * s.step, key: chord[n], velocity: loud(84, at + x * s.step, 8), channel }); } }
    }
    desk.lay(name, KEYS_INK, channel, row, &notes, (s.from, s.end, s.bar));
    let named = match s.feel { Feel::Slow => "F–Em–Dm–C", Feel::Swung | Feel::Dance => "Am–F–C–G", Feel::Steady => "C–G–Am–F", Feel::Half => "Am–F–Dm–Em" };
    Some(Idea { what: "Begin with four chords", why: "{}. Let them go round and hum along: that is how tunes are found.", with: named.to_owned(), way: desk.done(), span: Some((u64::from(s.from), u64::from(s.end))) })
}

/// What to begin with where nothing plays yet.
pub(super) fn begin(s: &Song, tempo: f64, sound: Sound) -> Vec<Idea> {
    let mut out = Vec::new();
    out.extend(with_drums(s, sound).map(|i| Idea { what: "Begin with a beat", why: "{} beats a minute. Everything else stands on it.", with: format!("{}", (tempo * 10.0).round() / 10.0), span: Some((u64::from(s.from), u64::from(s.end))), ..i }));
    out.extend(with_chords(s, sound));
    out.push(Idea { what: "Learn from a song you like", why: "See its parts and when everything comes in, and take its plan for your own.", with: String::new(), way: Way::Study, span: None });
    out
}

/// What could come next, the most urgent first.
pub(super) fn all(s: &Song, sound: Sound) -> Vec<Idea> {
    let mut out = Vec::new();
    out.extend(with_drums(s, sound));
    out.extend(with_bass(s, sound));
    if s.bars() <= 16 && s.tracks.len() >= 2 {
        out.push(Idea { what: "Make a whole song of it", why: "So far it is {} bars long. Draw where it is full and where it breathes.", with: s.bars().to_string(), way: Way::Energy, span: None });
    }
    out.extend(with_breath(s));
    out.extend(with_hats(s));
    out.extend(with_pad(s, sound));
    out.extend(with_fill(s));
    out.extend(with_octave(s));
    if s.tracks.len() >= 3 { out.push(Idea { what: "Give every track its own place", why: "Hear which ones cover each other, and let one step aside.", with: String::new(), way: Way::Clash, span: None }); }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Four chords on keys, eight bars: A minor, F, C, G.
    fn keys(bars: u32) -> Project {
        let mut app = crate::app::App::new(None);
        crate::playlist::arr_mut(&mut app.state);
        let mut p = app.state.project.clone();
        p.channels = vec![crate::app::sampler_channel(0, "Piano", 1)];
        p.patterns.clear();
        let (bar, beat) = (p.bar_ticks(), p.beat_ticks());
        let chords: [[u16; 3]; 4] = [[57, 60, 64], [53, 57, 60], [55, 60, 64], [55, 59, 62]];
        let mut q = Pattern { number: 1, ..Default::default() };
        q.length = Some(4 * bar);
        q.notes = chords.iter().zip(0u32..).flat_map(|(c, k)| c.map(|key| Note { position: k * bar, length: 4 * beat, key, channel: 0, velocity: 90, ..Note::step(0, 0) })).collect();
        p.patterns.push(q);
        let number = p.arrangement().unwrap().number;
        let arr = p.arrangements.iter_mut().find(|a| a.number == number).unwrap();
        arr.clips = (0..bars / 4).map(|k| Clip::new(4 * k * bar, 4 * bar, 0, ClipSource::Pattern(1))).collect();
        p
    }

    /// A beat of three single sounds on a row of its own.
    fn beat(p: &mut Project, row: u16, bars: u32) {
        let (bar, step) = (p.bar_ticks(), p.beat_ticks() / 4);
        let at = p.channels.len() as u16;
        for (k, n) in ["Kick", "Snare", "Hat"].iter().enumerate() { p.channels.push(crate::app::sampler_channel(at + k as u16, n, at + k as u16 + 1)); }
        let hit = |x: u32, k: u16| Note { position: x * step, channel: at + k, velocity: 100, ..Note::step(0, 0) };
        let mut q = Pattern { number: 2, ..Default::default() };
        q.length = Some(4 * bar);
        q.notes = (0..4).flat_map(|b| { let b = 16 * b; [hit(b, 0), hit(b + 10, 0), hit(b + 4, 1), hit(b + 12, 1)].into_iter().chain((0..8).map(move |k| hit(b + 2 * k, 2))) }).collect();
        p.patterns.push(q);
        let number = p.arrangement().unwrap().number;
        let arr = p.arrangements.iter_mut().find(|a| a.number == number).unwrap();
        for k in 0..bars / 4 { arr.clips.push(Clip::new(4 * k * bar, 4 * bar, row, ClipSource::Pattern(2))); }
        arr.clips.sort_by_key(|c| c.position);
    }

    fn sound(_: &str, _: &str) -> Option<Vec<u8>> { Some(Vec::new()) }
    fn changed(i: &Idea) -> &Project { match &i.way { Way::Changed(p) => p, _ => panic!("{} changes nothing", i.what) } }
    fn named<'a>(all: &'a [Idea], what: &str) -> &'a Idea { all.iter().find(|i| i.what.contains(what)).unwrap_or_else(|| panic!("no {what}: {:?}", all.iter().map(|i| i.what).collect::<Vec<_>>())) }

    /// The notes that a new track plays, in the order of the song.
    fn new_notes(p: &Project, name: &str) -> Vec<Heard> {
        let arr = p.arrangement().unwrap();
        let row = arr.tracks.iter().position(|t| t.name.as_deref() == Some(name)).unwrap() as u16;
        let mut all: Vec<Heard> = arr.clips.iter().filter(|c| c.track == row).flat_map(|c| notes_of(p, c, p.beat_ticks() / 4)).collect();
        all.sort_by_key(|n| (n.at, n.key));
        all
    }

    #[test]
    fn it_hears_the_chords_and_who_plays_what() {
        let mut p = keys(8);
        beat(&mut p, 1, 8);
        let s = Song::of(&p, 90.0).unwrap();
        assert_eq!((s.bars(), s.tracks.iter().map(|t| t.kind).collect::<Vec<_>>()), (8, vec![Kind::Chords, Kind::Drums]));
        assert_eq!(s.chords.iter().map(Chord::name).collect::<Vec<_>>(), ["Am", "F", "C", "G", "Am", "F", "C", "G"]);
        assert_eq!(told(&s.chords), "Am–F–C–G");
        // Nothing in it: nothing to say.
        let mut none = keys(8);
        none.arrangements.iter_mut().for_each(|a| a.clips.clear());
        assert!(Song::of(&none, 90.0).is_none());
    }

    #[test]
    fn an_empty_song_has_something_to_begin_with_at_every_speed() {
        let mut p = keys(8);
        p.channels.clear();
        p.patterns.clear();
        p.arrangements.iter_mut().for_each(|a| a.clips.clear());
        for (tempo, names) in [(74.0, "F–Em–Dm–C"), (90.0, "Am–F–C–G"), (104.0, "C–G–Am–F"), (124.0, "Am–F–C–G"), (140.0, "Am–F–Dm–Em")] {
            let ideas = begin(&Song::empty(&p, tempo), tempo, &sound);
            assert_eq!(ideas.iter().map(|i| i.what).collect::<Vec<_>>(), ["Begin with a beat", "Begin with four chords", "Learn from a song you like"]);
            assert_eq!((ideas[0].with.clone(), ideas[1].with.as_str()), (format!("{tempo}"), names));
            // What was begun with is heard as what it is, and the next idea goes with it.
            let chords = changed(&ideas[1]).clone();
            let s = Song::of(&chords, tempo).unwrap();
            assert_eq!(s.bars(), 4);
            assert!(told(&s.chords).starts_with(&names[..names.find('–').unwrap()]), "{tempo}: {} for {names}", told(&s.chords));
            let next = all(&s, &sound);
            assert!(next[0].what == "Drums that go with it" && next[1].what == "A bass under your chords", "{:?}", next.iter().map(|i| i.what).collect::<Vec<_>>());
            let beat = changed(&ideas[0]).clone();
            assert!(Song::of(&beat, tempo).unwrap().has(Kind::Drums));
        }
    }

    #[test]
    fn a_bass_follows_the_chords_and_the_kick() {
        let mut p = keys(8);
        beat(&mut p, 1, 8);
        let s = Song::of(&p, 90.0).unwrap();
        let ideas = all(&s, &sound);
        let bass = named(&ideas, "bass");
        assert_eq!(bass.with, "Am–F–C–G");
        let (q, bar, step) = (changed(bass), p.bar_ticks(), p.beat_ticks() / 4);
        let notes = new_notes(q, "Bass");
        let first: Vec<u16> = (0..4).map(|b| notes.iter().find(|n| n.at == b * bar).unwrap_or_else(|| panic!("bar {b}")).key % 12).collect();
        assert_eq!(first, [9, 5, 0, 7], "each chord begins with its root");
        assert!(notes.iter().all(|n| (28..=45).contains(&n.key)), "{:?}", notes.iter().map(|n| n.key).collect::<Vec<_>>());
        assert!(notes.iter().filter(|n| n.at < bar).any(|n| n.at == 10 * step), "with the second kick");
        // One voice: nothing begins while another note sounds, and no note is foreign to the song.
        assert!(notes.windows(2).all(|w| w[0].at + w[0].long <= w[1].at), "{notes:?}");
        assert!(notes.iter().all(|n| [9, 11, 0, 2, 4, 5, 7].contains(&(n.key % 12))), "{:?}", notes.iter().map(|n| n.key % 12).collect::<Vec<_>>());
        // The song as it is has not changed, and the new track has an insert of its own.
        let c = q.channels.last().unwrap();
        assert!(q.channels.len() == p.channels.len() + 1 && p.channels.iter().all(|d| d.mixer_track != c.mixer_track) && q.arrangement().unwrap().clips.len() == 6);
        assert_eq!(q.patterns.len(), 3, "the same four bars are one pattern");
    }

    #[test]
    fn what_is_there_is_not_offered_and_what_is_missing_comes_first() {
        let alone = keys(8);
        let s = Song::of(&alone, 124.0).unwrap();
        let ideas = all(&s, &sound);
        assert_eq!(ideas[0].what, "Drums that go with it");
        let drums = new_notes(changed(&ideas[0]), "Drums");
        let (bar, quarter) = (alone.bar_ticks(), alone.beat_ticks());
        let kicks: Vec<u32> = drums.iter().filter(|n| n.key == 36 && n.at < bar).map(|n| n.at).collect();
        assert_eq!(kicks, [0, quarter, 2 * quarter, 3 * quarter], "four to the floor at 124");
        assert!(ideas.iter().any(|i| i.what.contains("bass")) && !ideas.iter().any(|i| i.what.contains("breath") || i.what.contains("fill")));
        let mut whole = alone;
        beat(&mut whole, 1, 8);
        let s = Song::of(&whole, 124.0).unwrap();
        assert!(all(&s, &sound).iter().all(|i| !i.what.contains("Drums that")));
    }

    #[test]
    fn the_beat_breathes_fills_and_has_a_hand() {
        let mut p = keys(16);
        beat(&mut p, 1, 16);
        let (bar, step) = (p.bar_ticks(), p.beat_ticks() / 4);
        // A tune comes in at bar 9.
        p.channels.push(crate::app::sampler_channel(9, "Lead", 9));
        let mut q = Pattern { number: 7, ..Default::default() };
        (q.length, q.notes) = (Some(4 * bar), (0..8).map(|k| Note { position: k * 8 * step, length: 6 * step, key: [72, 76, 74, 72, 69, 72, 71, 67][k as usize], channel: 9, velocity: 100, ..Note::step(0, 0) }).collect());
        p.patterns.push(q);
        let number = p.arrangement().unwrap().number;
        let arr = p.arrangements.iter_mut().find(|a| a.number == number).unwrap();
        for k in 2..4 { arr.clips.push(Clip::new(4 * k * bar, 4 * bar, 2, ClipSource::Pattern(7))); }
        arr.clips.sort_by_key(|c| c.position);
        let s = Song::of(&p, 90.0).unwrap();
        assert_eq!(s.opens(), Some(8 * bar));
        let ideas = all(&s, &sound);
        let played = |p: &Project, from: u32, to: u32| { let s = Song::of(p, 90.0).unwrap(); s.tracks.iter().filter(|t| t.kind == Kind::Drums).flat_map(|t| t.notes.clone()).filter(|n| (from..to).contains(&n.at)).collect::<Vec<_>>() };
        let breath = named(&ideas, "breath");
        assert_eq!((breath.with.as_str(), breath.span), ("9", Some((u64::from(6 * bar), u64::from(10 * bar)))));
        assert!(played(changed(breath), 8 * bar - 4 * step, 8 * bar).is_empty() && !played(changed(breath), 8 * bar - 8 * step, 8 * bar - 4 * step).is_empty() && !played(&p, 8 * bar - 4 * step, 8 * bar).is_empty());
        let fill = changed(named(&ideas, "fill"));
        let snares: Vec<u32> = played(fill, 8 * bar - 4 * step, 8 * bar).iter().filter(|n| n.channel == 2).map(|n| n.at).collect();
        assert_eq!(snares, (0..4).map(|k| 8 * bar - 4 * step + k * step).collect::<Vec<_>>());
        assert_eq!(played(fill, 0, 7 * bar).len(), played(&p, 0, 7 * bar).len(), "only that one bar has a fill");
        let hats: Vec<u8> = played(changed(named(&ideas, "Hi-hats")), 0, bar).iter().filter(|n| n.channel == 3).map(|n| n.velocity).collect();
        assert!(hats.len() == 8 && hats.iter().step_by(2).all(|v| *v > 90) && hats.iter().skip(1).step_by(2).all(|v| *v < 85), "{hats:?}");
        let high = Song::of(changed(named(&ideas, "octave")), 90.0).unwrap();
        let tune = high.tracks.iter().find(|t| t.clips.iter().any(|c| c.track == 2)).unwrap();
        assert!(tune.notes.len() == 32 && tune.notes.iter().filter(|n| n.key >= 79).count() == 16);
        let pad = new_notes(changed(named(&ideas, "Strings")), "Strings");
        assert!(pad.iter().all(|n| (48..=76).contains(&n.key)) && pad.iter().filter(|n| n.at == 0).count() == 3, "{:?}", pad.iter().map(|n| n.key).collect::<Vec<_>>());
    }
}
