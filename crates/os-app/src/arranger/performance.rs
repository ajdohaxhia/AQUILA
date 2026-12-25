// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::{
    Section,
    music::{self, Phrase},
};
use os_model::Note;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

// Velocity trims measured with the same three compact patches across each genre.
const LEVEL_TRIMS: [[f32; 4]; 8] = [
    [1.058, 1.282, 0.945, 0.91],
    [0.939, 1.288, 0.858, 1.065],
    [0.938, 1.132, 0.969, 1.032],
    [0.731, 1.106, 0.928, 1.077],
    [0.997, 0.956, 1.003, 1.118],
    [1.009, 0.974, 0.991, 1.019],
    [1.014, 1.023, 0.986, 0.978],
    [0.966, 1.024, 1.0, 1.0],
];

type Event = [u32; 4]; // 96 PPQ source tick, MIDI key, attack velocity, gate in ticks
#[derive(Deserialize)]
pub struct Performance {
    pub name: String,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub family: String,
    #[serde(default)]
    pub bpm: u16,
    #[serde(default)]
    pub is_fill: bool,
    #[serde(default)]
    pub meter: String,
    pub(crate) drums: Vec<Event>,
    fill: Vec<Event>,
    #[serde(default)]
    bass: Vec<Event>,
    #[serde(default)]
    keys: Vec<Event>,
}
pub fn catalog() -> &'static [Performance] {
    static DATA: OnceLock<Vec<Performance>> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_slice(include_bytes!("../../assets/arranger/performances.json"))
            .expect("validated arrangement catalog")
    })
}
pub const RHYTHMS: &[u8] = include_bytes!("../../assets/arranger/rhythm-library.zip");
pub fn rhythm_library() -> &'static [Performance] {
    static LIBRARY: OnceLock<Vec<Performance>> = OnceLock::new();
    LIBRARY.get_or_init(|| {
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(RHYTHMS)).unwrap();
        let mut collection: Vec<Performance> = serde_json::from_reader(zip.by_name("performances.json").unwrap()).expect("validated rhythm library");
        collection.extend(original_grooves());
        collection
    })
}
pub(crate) fn original_grooves() -> Vec<Performance> {
    serde_json::from_slice(include_bytes!("../../assets/arranger/original-grooves.json")).expect("bundled original grooves")
}
pub fn rhythm(id: Option<&str>) -> Option<&'static Performance> {
    let id = id?;
    rhythm_library().iter().find(|p| p.id == id)
}
pub fn starter(genre: usize, section: &str) -> String {
    let lift = matches!(section, "Chorus" | "Drop" | "Build");
    let takes = match genre {
        0 => Some(("drummer9/session1/5_rock_100", "drummer9/session1/6_rock_100")),
        2 => Some(("drummer9/session1/2_rock_100", "drummer9/session1/1_rock_100")),
        3 => Some(("drummer8/session2/15_funk_95", "drummer8/session2/16_funk_95")),
        4 => Some(("drummer8/session2/9_hiphop_86", "drummer8/session2/10_hiphop_86")),
        _ => None,
    };
    if let Some((verse,chorus)) = takes {
        return format!("gmd/{}_beat_4-4.mid", if lift { chorus } else { verse });
    }
    let style = ["folk","pop","rock","funk","hip-hop","house","techno","drum-and-bass"][genre];
    let part = if lift { "variation" } else { "groove" };
    format!("starter/{style}-{part}.mid")
}
fn matching_fill(g: &Performance, accent: bool) -> Option<&'static Performance> {
    let variant = if accent { "accent.mid" } else { "light.mid" };
    rhythm_library().iter().filter(|p| p.is_fill && p.family == g.family)
        .min_by_key(|p| (p.meter != g.meter, p.id.starts_with("starter/") != g.id.starts_with("starter/"),
            g.id.starts_with("starter/") && !p.id.ends_with(variant),
            g.id.rsplit_once('/').map(|s|s.0) != p.id.rsplit_once('/').map(|s|s.0),
            p.bpm.abs_diff(g.bpm)))
}
pub fn groove_at(genre: usize, index: usize) -> &'static Performance {
    if index >= 12 {
        return band_phrase(genre, index - 12);
    }
    let slot = match (genre, index) {
        (5, 2) => 64,
        (6, 0) => 65,
        (6, 2) => 66,
        (0, 0) => 67,
        (0, 3) => 68,
        (_, 0..=3) => return &catalog()[genre * 4 + index],
        _ => genre * 8 + index.min(11) - 4,
    };
    static MORE: OnceLock<Vec<Performance>> = OnceLock::new();
    &MORE.get_or_init(|| {
        serde_json::from_slice(include_bytes!("../../assets/arranger/drum-grooves.json"))
            .expect("validated drum catalog")
    })[slot]
}
pub fn player_preset(genre: usize, role: usize, index: usize) -> &'static Performance {
    if role == 0 {
        return groove_at(genre, index);
    }
    if index < 4 {
        return &catalog()[genre * 4 + index];
    }
    band_phrase(genre, index - 4)
}
/// Compare the repeated pulse of a guide with the bundled player performances.
/// Score attacks on a sixteenth grid, then let Follow pull them toward the real hits.
pub(super) fn match_guide(role: usize, genre: usize, lines: &[u32], accents: &[u32]) -> Option<u8> {
    let mut pulses = Vec::new();
    for span in lines.windows(2) {
        let (start, end) = (span[0], span[1]);
        let mut hits = 0u16;
        let first = accents.partition_point(|&t| t < start);
        for &at in accents[first..].iter().take_while(|&&t| t < end) {
            hits |= 1 << super::rhythm_match::step(at - start, end - start, 16);
        }
        if hits != 0 { pulses.push(hits); }
    }
    if pulses.is_empty() { return None; }
    let mut best = None;
    for i in 0..if role == 0 { 14 } else { 6 } {
        let library = player_preset(genre, role, i);
        let events = match role { 0 => &library.drums, 1 => &library.bass, _ => &library.keys };
        let mut bars = vec![0u16; events.last().map_or(1, |e| (e[0] / 384 + 1) as usize)];
        for &[tick, key, _, _] in events {
            if role == 0 && !matches!(key, 35..=38 | 40) { continue; }
            bars[(tick / 384) as usize] |= 1 << super::rhythm_match::step(tick % 384, 384, 16);
        }
        if bars.len() > 1 && events.first().is_some_and(|e| role == 0 && e[0] >= 192) {
            bars.remove(0);
        }
        let score = pulses.iter().zip(bars.iter().cycle()).map(|(&actual, &played)| {
            200 * (actual & played).count_ones() / (actual.count_ones() + played.count_ones())
        }).sum::<u32>();
        if score > 0 && best.is_none_or(|(previous, _)| score > previous) {
            best = Some((score, i as u8));
        }
    }
    best.map(|(_, i)| i)
}

fn band_phrase(genre: usize, variant: usize) -> &'static Performance {
    static PARTS: OnceLock<Vec<Performance>> = OnceLock::new();
    &PARTS.get_or_init(|| {
        serde_json::from_slice(include_bytes!("../../assets/arranger/player-phrases.json"))
            .expect("validated melodic phrases")
    })[genre * 2 + variant.min(1)]
}
impl Performance {
    #[cfg(test)]
    pub(super) fn hits(&self) -> &[[u32; 4]] {
        &self.drums
    }
    pub fn feel(&self) -> &'static str {
        let name = self.name.to_lowercase();
        if ["shuffle", "swing"].iter().any(|s| name.contains(s)) {
            "Swing / shuffle"
        } else if name.contains("half") {
            "Half-time"
        } else if ["break", "broken", "skip", "chop", "jungle", "ragged"]
            .iter()
            .any(|s| name.contains(s))
        {
            "Broken beat"
        } else {
            "Straight"
        }
    }
    pub(super) fn fill_pattern(&self, ppq: u16) -> os_model::Pattern {
        let notes = self.fill.iter().map(|&[tick, key, velocity, duration]| {
            Note {
                key: key as u16,
                velocity: velocity as u8,
                length: os_model::rescale_tick(duration, 96, ppq),
                ..Note::step(0, os_model::rescale_tick(tick, 96, ppq))
            }
        }).collect();
        os_model::Pattern { notes, ..Default::default() }
    }

    pub fn song_part(&self) -> &'static str {
        let hits = self.drums.len() as u32;
        let bars = self.drums.last().map_or(1, |v| v[0] / 384 + 1);
        if hits < 12 * bars {
            "Intro / breakdown"
        } else if hits < 19 * bars {
            "Verse"
        } else {
            "Chorus / build"
        }
    }
}
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Direction {
    #[serde(deserialize_with = "super::player_array")]
    pub player_grooves: [Option<u8>; super::PLAYERS],
    #[serde(deserialize_with = "super::player_array")]
    pub strength: [u8; super::PLAYERS],
    pub fills: u8,
    #[serde(skip_serializing_if="Option::is_none")]
    pub(super) drums: Option<super::drums::Style>,
    pub rhythm_id: Option<String>,
    pub groove_genres: [Option<u8>; super::PLAYERS],
    pub fill_genre: Option<u8>,
    pub fill_id: Option<String>,
    pub fill_groove: Option<u8>,
    pub activity: [i8; 3],
    pub ghosts: u8,
    pub edits: Vec<CellEdit>,
    pub performance: u8,
    #[serde(deserialize_with = "super::player_array")]
    pub techniques: [u8; super::PLAYERS],
    #[serde(deserialize_with = "super::player_array")]
    pub dynamics: [i8; super::PLAYERS],
    #[serde(deserialize_with = "super::player_array")]
    pub density: [i8; super::PLAYERS],
    #[serde(deserialize_with = "super::player_array")]
    pub keep: [bool; super::PLAYERS],
    // A placed rhythm may retain its timing while following new chord positions.
    pub follow_harmony: bool,
    // A section-relative bar, sixteenth and cue (1 = accent; 2 = stop through the bar line).
    pub cues: Vec<(u32, u8, u8)>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub(super) band: Option<super::band::Player>,
    #[serde(skip_serializing_if="Vec::is_empty")]
    pub(super) protected: Vec<(u32,u32)>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CellEdit {
    pub role: usize,
    pub bar: u32,
    pub step: u8,
    pub key: u16,
    pub on: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub velocity: Option<u8>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moved: Vec<Note>,
}
impl CellEdit {
    pub fn apply(&self, notes: &mut Vec<Note>, channel: u16, from: u32, size: u32, stop: u32) {
        let tick = from + (u32::from(self.step) * size).div_ceil(16);
        let in_cell = |n: &Note| {
            n.position >= from
                && n.position < stop
                && n.key == self.key
                && ((n.position - from) as u64 * 16 / u64::from(size.max(1))) as u8 == self.step
        };
        if let Some(velocity) = self.velocity.filter(|_| self.on) {
            let mut touched = false;
            for n in notes.iter_mut().filter(|n| in_cell(n)) {
                n.velocity = velocity.clamp(1, 127);
                touched = true;
            }
            if touched {
                return;
            }
        }
        notes.retain(|n| !in_cell(n));
        if self.on && !self.moved.is_empty() {
            for src in &self.moved {
                let mut n = *src;
                n.key = self.key;
                n.channel = channel;
                n.position = tick.saturating_add(src.position);
                if n.position < stop {
                    n.length = n.length.min(stop - n.position);
                    notes.push(n);
                }
            }
            return;
        }
        if self.on && tick < stop {
            notes.push(hit(
                channel,
                tick,
                self.key,
                self.velocity.unwrap_or(96).clamp(1, 127),
                (size / 8).max(1).min(stop - tick),
            ));
        }
    }
}
impl Direction {
    pub fn genre(&self, role: usize, base: usize) -> usize {
        self.groove_genres[role].map_or(base, |v| usize::from(v).min(7))
    }
    pub fn groove(&self, role: usize) -> u8 {
        self.player_grooves[role]
            .unwrap_or(self.performance)
            .min(if role == 0 { 13 } else { 5 })
    }
}
pub const FILLS: [&str; 5] = ["Auto", "Off", "Every 8 bars", "Every 4 bars", "Section end"];
pub const GHOSTS: [&str; 4] = ["As played", "Off", "Sparse", "Busy"];
pub fn technique(role: usize, id: u8) -> &'static str {
    [
        ["As played", "Rim pocket", "Open ride", "Half-time"],
        ["As played", "Muted", "Octaves", "Long roots"],
        [
            "As played",
            "Broken chord",
            "Offbeat chops",
            "Wide voicings",
        ],
    ][role][usize::from(id) % 4]
}
fn hit(channel: u16, position: u32, key: u16, velocity: u8, length: u32) -> Note {
    Note {
        key,
        velocity,
        length: length.max(1),
        ..Note::step(channel, position)
    }
}
fn compact_key(k: u32) -> u16 {
    match k {
        35 | 36 => 36,
        22 | 42 | 44 => 42,
        26 | 46 => 46,
        49 | 52 | 55 | 57 => 49,
        51 | 53 | 59 => 51,
        _ => 38,
    }
}
/// Choose the snare strokes once, before the guitar can pull a ghost note
/// toward a backbeat and accent both. Use the same measure for matching and
/// playback. Imported takes, explicit fills and edits use their own events.
pub(super) fn steady_measure(events: &[Event], measure: u32, compact: bool) -> Vec<Event> {
    spaced_groove(events, measure, 1, compact)
}

// Treat the whole phrase as a circle. Applying a one-bar filter independently
// to each measure both loses syncopation and misses flams across bar lines.
fn spaced_groove(events: &[Event], start: u32, bars: u32, compact: bool) -> Vec<Event> {
    let first = events.partition_point(|e| e[0] / 384 < start);
    let end = events.partition_point(|e| e[0] / 384 < start + bars);
    let mut notes = Vec::with_capacity(end - first);
    let mut snares = Vec::new();
    for &event in &events[first..end] {
        let key = event[1];
        if matches!(key, 37..=40) || (compact && compact_key(key) == 38) {
            snares.push(event);
        } else {
            notes.push(event);
        }
    }

    // The strongest attack wins even when a quieter stroke comes first.
    // The end and start of the repeating bar are neighbours too.
    snares.sort_by_key(|e| std::cmp::Reverse(e[2]));
    let start = notes.len();
    for stroke in snares {
        let separate = notes[start..].iter().all(|other| {
            let distance = stroke[0].abs_diff(other[0]);
            distance.min(384 * bars - distance) >= 64
        });
        if separate {
            notes.push(stroke);
        }
    }
    notes.sort_by_key(|e| e[0]);
    notes
}

fn pitch(chord: &str, source: u32, bass: bool) -> Option<i32> {
    let (root, tones) = music::harmony(chord)?;
    let reference = source as i32;
    let pc = reference % 12;
    let degree = match pc {
        0 => 0,
        4 => 1,
        7 => 2,
        11 | 10 if tones.len() > 3 => 3,
        _ => usize::MAX,
    };
    let tonic = tones[0];
    let interval = tones.get(degree).map_or(pc, |k| k - tonic);
    let mut key = reference - pc + if bass && pc == 0 { root } else { tonic } + interval;
    let (low, high) = if bass { (28, 55) } else { (47, 85) };
    while key > high {
        key -= 12;
    }
    while key < low {
        key += 12;
    }
    Some(key)
}
pub fn player_technique(role: usize, id: u8) -> &'static str {
    match role {
        3 => ["Poly chords", "Pulse", "Offbeat", "Octave arp"][usize::from(id) % 4],
        4 => ["Strum", "Palm mute", "Fingerpick", "Power chords"][usize::from(id) % 4],
        _ => technique(role, id),
    }
}

// Standard tuning, one fretted note per string within a four-fret hand position.
fn guitar_voicing(tones: &[i32], root: i32, power: bool) -> Vec<u16> {
    let pcs: Vec<_> = tones.iter().map(|n| n.rem_euclid(12)).collect();
    let mut best = Vec::new();
    let mut score = i32::MIN;
    for fret in 0..=7 {
        let mut notes = Vec::new();
        for string in [40, 45, 50, 55, 59, 64] {
            if let Some(key) = (fret..=fret + 3).map(|n| string + n).find(|k| {
                let pc = *k % 12;
                (if power {
                    pc == root % 12 || pc == (root + 7) % 12
                } else {
                    pcs.contains(&pc)
                }) && (notes.len() > 0 || pc == root % 12)
            }) {
                notes.push(key as u16);
            }
        }
        let coverage = pcs
            .iter()
            .filter(|pc| notes.iter().any(|n| i32::from(*n) % 12 == **pc))
            .count();
        let quality = (coverage * 10 + notes.len() * 2) as i32 - fret;
        if quality > score {
            score = quality;
            best = notes;
        }
    }
    if power {
        best.truncate(3);
    }
    best
}
fn shape_melodic(
    notes: &mut Vec<Note>,
    p: &Phrase<'_>,
    from: u32,
    stop: u32,
    size: u32,
    part: usize,
    tech: u8,
    internal_strummer: bool,
) {
    notes.sort_by_key(|n| n.position);
    let source = std::mem::take(notes);
    let mut i = 0;
    while i < source.len() {
        let first = source[i];
        let t = first.position;
        let grouped =
            source[i..].partition_point(|n| n.position <= t.saturating_add((size / 96).max(1)));
        let group = &source[i..i + grouped];
        i += grouped;
        let next = source.get(i).map_or(stop, |n| n.position.min(stop));
        if next <= t {
            continue;
        }
        let Some((root, tones)) = p
            .chords
            .iter()
            .rev()
            .find(|ch| ch.tick <= p.start + t)
            .and_then(|ch| music::harmony(&ch.symbol))
        else {
            continue;
        };
        let v = group
            .iter()
            .map(|n| n.velocity)
            .max()
            .unwrap_or(first.velocity);
        let mut emit = |key: u16, pos: u32, len: u32, vel: u8| {
            if pos < next {
                notes.push(hit(p.channel, pos, key, vel, len.min(next - pos).max(1)));
            }
        };
        if part == 2 && internal_strummer {
            let switch = if tech == 3 { 33 } else if tones.iter().any(|p| (p - root).rem_euclid(12) == 3) { 34 } else { 35 };
            emit(switch,t,1,85);
            let at = (t+1).min(next-1);
            emit((40+(root-40).rem_euclid(12)) as u16,at,next-at,v);
        } else if part == 2 {
            let mut keys = guitar_voicing(&tones, root, tech == 3);
            let up = (t - from) * 8 / size % 2 == 1;
            if up {
                keys.reverse();
            }
            let delay = if tech == 2 {
                (size / 16).max(1)
            } else {
                (size / 192).max(1)
            };
            for (j, key) in keys.into_iter().enumerate() {
                let at = t + j as u32 * delay;
                let length = if tech == 1 { size / 28 } else { next - t };
                emit(
                    key,
                    at,
                    length,
                    v.saturating_sub(if up { 7 } else { 2 })
                        .saturating_sub(j as u8)
                        .max(1),
                );
            }
        } else {
            match tech {
                0 => notes.extend_from_slice(group),
                1 | 3 => {
                    let subdivision = (size / 8).max(1);
                    let mut pos = t;
                    let mut j = 0;
                    while pos < next {
                        let mut key = group[j % group.len()].key;
                        if tech == 3 && j % 2 == 1 {
                            key = (key + 12).min(100);
                        }
                        emit(key, pos, subdivision * 2 / 3, v);
                        pos = pos.saturating_add(subdivision);
                        j += 1;
                    }
                }
                _ => {
                    let beat = (size / 4).max(1);
                    let pos = from
                        .saturating_add(((t - from) / beat) * beat + beat / 2)
                        .max(t);
                    for n in group {
                        emit(n.key, pos, beat / 3, n.velocity);
                    }
                }
            }
        }
    }
}
pub(super) fn drum_fill(d: &Direction, genre: usize, accent: bool) -> &'static [Event] {
    let source = rhythm(d.rhythm_id.as_deref());
    let selected = rhythm(d.fill_id.as_deref())
        .or_else(|| {
            d.fill_groove
                .map(|i| groove_at(d.fill_genre.map_or(genre, |g| g.min(7) as usize), usize::from(i)))
        })
        .or_else(|| source.and_then(|g| matching_fill(g, accent)))
        .unwrap_or_else(|| groove_at(d.genre(0, genre), usize::from(d.groove(0))));
    &selected.fill
}

pub fn play(
    p: &Phrase<'_>,
    section: &Section,
    kicks: &[u32],
    slot: usize,
    strength: Option<u8>,
    bass_active: bool,
    full_kit: bool,
    playable_kit: bool,
    new_library: bool,
    next_section: Option<&str>,
    internal_strummer: bool,
) -> Vec<Note> {
    let melodic_part = slot.saturating_sub(2);
    let d = &section.direction;
    let index = usize::from(d.groove(slot));
    let genre = d.genre(slot, p.genre);
    let imported = if slot == 0 {
        rhythm(d.rhythm_id.as_deref())
    } else {
        None
    };
    let lib = if let Some(g) = imported {
        g
    } else if slot == 0 && (new_library || index >= 4) {
        groove_at(genre, index)
    } else {
        player_preset(genre, slot, index)
    };
    let arranged = slot == 0 && section.direction.drums.is_some();
    let fill_events: &[Event] = if slot == 0 && !arranged {
        drum_fill(d, p.genre, matches!(next_section, Some("Chorus" | "Drop")))
    } else {
        &[]
    };
    let role = p.role;
    let technique = if role == 2 && melodic_part != 0 {
        0
    } else {
        d.techniques[slot] % 4
    };
    let density = d.density[slot].clamp(-1, 1);
    let dynamic = d.dynamics[slot].clamp(-1, 1);
    let mut out = Vec::new();
    let end = p.start + p.length;
    let bars = p.grid.lines(p.start, end, p.bar);
    let section_name = section.name.to_lowercase();
    let sparse = section_name == "intro" || section_name == "breakdown";
    let events = match role {
        0 => &lib.drums,
        1 => &lib.bass,
        _ => &lib.keys,
    };
    let source_bars = events.last().map_or(1, |e| e[0] / 384 + 1);
    let steady = d.drums
        .filter(|_| slot == 0)
        .and_then(|style| style.steady_bar)
        .map(|index| u32::from(index).min(source_bars - 1));
    // Several human performances open with a pickup. Cycle their complete bars.
    let first_bar = u32::from(
        role == 0
            && strength.is_some()
            && source_bars > 1
            && events.first().is_some_and(|e| e[0] >= 192),
    );
    let cycle_bars = source_bars - first_bar;
    let compact = !full_kit && !playable_kit;
    let style_groove = arranged && !d.keep[0] && section.midi_phrase.is_some();
    // Programmed electronic patterns have deliberate consecutive steps.
    // Preserve those and restrict the roll filter to acoustic takes.
    let clean_snare = steady.is_some() || style_groove;
    let phrase = if let Some(index) = steady {
        Some(steady_measure(events, index, compact))
    } else if style_groove && (imported.is_some() || genre < 5) {
        Some(spaced_groove(events, first_bar, cycle_bars, compact))
    } else {
        None
    };
    let events = phrase.as_deref().unwrap_or(events);
    // Preserve backbeats in soft performances. Measure the snare against its own
    // accents, so a brushed or lightly played backbeat survives Ghosts Off.
    let snare_reference = |phrase: &[Event]| phrase.iter()
        .filter(|e| matches!(e[1], 37..=40)).map(|e| e[2]).max().unwrap_or(100);
    let snare_peak = snare_reference(events);
    let fill_peak = snare_reference(fill_events);
    let first_fill_beat = fill_events.first().map_or(288, |e| e[0].min(383) / 96 * 96);
    let fill_start = if d.fill_id.is_some() || d.fill_groove.is_some() {
        first_fill_beat
    } else if imported.is_some() && matches!(next_section, Some("Chorus" | "Drop")) {
        first_fill_beat.max(192)
    } else {
        288
    };
    for (i, &abs) in bars.iter().enumerate() {
        let size = p.grid.advance(abs, 1, p.bar) - abs;
        let from = abs - p.start;
        let to = (from + size).min(p.length);
        let at = |v: u32| from + (u64::from(v) * u64::from(size) / 384) as u32;
        // A guide can start on (for example) beat three. Play the remaining
        // beats at project tempo instead of fitting four beats into two.
        // Grid edits and cues still address the visible part of that bar.
        let pickup = if arranged { abs - p.grid.floor(abs, p.bar) } else { 0 };
        let measure = size + pickup;
        let performance_at = |v: u32| {
            let tick = (u64::from(v) * u64::from(measure) / 384) as u32;
            tick.checked_sub(pickup).map(|offset| from + offset)
        };
        let boundary = out.len();
        let phase = if style_groove { 0 } else { p.seed % cycle_bars };
        let b = steady.unwrap_or_else(|| first_bar + (i as u32 + phase) % cycle_bars);
        let fill = role == 0 && !arranged
            && (if d.fill_id.is_some() {
                !fill_events.is_empty()
            } else {
                fill_events.iter().any(|e| e[0] >= 288)
            })
            && match d.fills {
                1 => false,
                2 => (i + 1) % 8 == 0,
                3 => (i + 1) % 4 == 0,
                _ => {
                    i + 1 == bars.len()
                        && (!sparse || d.fill_id.is_some() || d.fill_groove.is_some())
                }
            }
            && density >= 0;
        let mut emit = |e: &Event, is_fill: bool| {
            let [pos, key, velocity, len] = *e;
            let offset = pos % 384;
            if !is_fill && pos / 384 != b {
                return;
            }
            if fill && ((is_fill && offset < fill_start) || (!is_fill && offset >= fill_start)) {
                return;
            }
            if (density < 0 || sparse && (role != 0 || imported.is_none()))
                && offset % 96 > 12
                && offset % 96 < 84
                && (velocity < 88 || sparse && role != 0)
            {
                return;
            }
            let Some(mut t) = performance_at(offset) else { return };
            let mut length = ((u64::from(len) * u64::from(measure) / 384) as u32).max(1);
            let mut v = velocity as i32
                + 12 * i32::from(dynamic)
                + if sparse {
                    -9
                } else if p.energy > 0 {
                    7
                } else {
                    0
                };
            if role == 0 {
                let peak = if is_fill { fill_peak } else { snare_peak };
                let backbeat = [96u32,288].iter().any(|beat| offset.abs_diff(*beat) <= 14);
                let ghost = !backbeat && velocity * 100 < peak * 70;
                if !clean_snare && imported.is_none() && p.seed % 2 == 1 && offset % 96 > 40 && velocity < 82 {
                    t = t.saturating_add(size / 48);
                }
                let mut k = if playable_kit {
                    match key {
                        35 | 36 => 36,
                        37 | 38 | 39 | 40 => 38,
                        41 | 43 => 41,
                        45 | 47 => 45,
                        48 | 50 => 48,
                        22 | 42 | 44 => 42,
                        26 | 46 => 46,
                        49 | 52 | 55 | 57 => 49,
                        51 | 53 | 59 => 51,
                        _ => return,
                    }
                } else if full_kit {
                    match key {
                        22 => 42,
                        26 => 46,
                        35 => 36,
                        40 => 38,
                        _ => key as u16,
                    }
                } else {
                    compact_key(key)
                };
                let limb = match k {
                    36 => 0,
                    37 | 38 | 40 => 1,
                    _ => 2,
                };
                if (limb < 2 || matches!(k, 42 | 44 | 46 | 49 | 51))
                    && d.activity[limb] < 0
                    && offset % 96 != 0
                    && (velocity < 82 || offset % 48 != 0)
                {
                    return;
                }
                if playable_kit {
                    v = match k {
                        36 => 65 + v * 45 / 110,
                        42 | 46 | 49 | 51 => 44 + v * 59 / 110,
                        38 if !ghost => (94 + (velocity as i32 - peak as i32) / 2
                            + (v - velocity as i32)).clamp(65, 121),
                        38 => (v * 62 / peak.max(1) as i32).clamp(16, 66),
                        _ => v,
                    };
                }
                // The compact kits share a hat sample between stick and pedal.
                // Retain the soft foot pulse under a played ride pattern.
                if playable_kit && imported.is_some() && key==44 { v = (v-22).max(20); }
                if matches!(k, 37 | 38 | 40)
                    && ghost
                    && (d.ghosts == 1 || d.ghosts == 2 && (pos / 24) % 2 != 0)
                {
                    return;
                }
                if technique == 1 && k == 38 {
                    if full_kit {
                        k = 37;
                    }
                    v -= 18;
                }
                if technique == 2 && k == 42 {
                    k = 51;
                }
                if technique == 3 && k == 38 && offset < 168 {
                    return;
                }
                if section_name == "breakdown" && k == 36 && i + 1 < bars.len() {
                    return;
                }
                if t < to {
                    out.push(hit(
                        p.channel,
                        t,
                        k,
                        v.clamp(1, 124) as u8,
                        length.min(to - t),
                    ));
                }
                return;
            }
            if role == 1 && p.follow != 0 {
                let radius = size / (if p.follow == 2 { 12 } else { 32 });
                let lo = kicks.partition_point(|tick| *tick < t.saturating_sub(radius).max(from));
                let hi =
                    kicks.partition_point(|tick| *tick <= t.saturating_add(radius).min(to - 1));
                let nearest = kicks[lo..hi]
                    .iter()
                    .copied()
                    .min_by_key(|tick| tick.abs_diff(t));
                if let Some(actual) = nearest {
                    t = actual;
                }
            }
            if p.seed % 2 == 1 && offset >= 240 && (offset % 96 > 4 || offset == 288) {
                t = t.saturating_add(size / 32);
                length = (length * 3 / 4).max(1);
            }
            if t >= to {
                return;
            }
            let absolute = p.start + t;
            let Some(ch) = p.chords.iter().rev().find(|c| c.tick <= absolute) else {
                return;
            };
            let Some(mut k) = pitch(&ch.symbol, key, role == 1) else {
                return;
            };
            if role == 1 {
                match technique {
                    1 => length = length.min(size / 14),
                    2 if offset % 96 >= 36 => k = (k + 12).min(62),
                    3 => {
                        if offset >= 16 {
                            return;
                        }
                        k = pitch(&ch.symbol, 36, true).unwrap_or(k);
                        length = size;
                    }
                    _ => {}
                }
            } else {
                if bass_active {
                    while k < 53 {
                        k += 12;
                    }
                }
                if technique == 1 {
                    t = t.saturating_add((key % 12) * size / 192);
                }
                if technique == 2 {
                    t = at((offset / 96 * 96 + 48).min(383));
                    length = size / 12;
                }
                if technique == 3 && key % 12 == 7 {
                    k += 12;
                }
                if let Some(&(_, melody)) = p
                    .melody
                    .iter()
                    .rev()
                    .find(|(tick, _)| *tick <= absolute && absolute - *tick < size / 2)
                {
                    while k >= i32::from(melody) - 1 && k >= 60 {
                        k -= 12;
                    }
                }
            }
            if t >= to {
                return;
            }
            // Retrigger held parts at mid-bar harmonic changes.
            let mut cursor = t;
            let finish = t + length.min(to - t);
            for change in p
                .chords
                .iter()
                .filter(|c| c.tick > p.start + t && c.tick < p.start + finish)
            {
                let next = change.tick - p.start;
                out.push(hit(
                    p.channel,
                    cursor,
                    k as u16,
                    v.clamp(1, 124) as u8,
                    next - cursor,
                ));
                k = pitch(&change.symbol, key, role == 1).unwrap_or(k);
                cursor = next;
            }
            out.push(hit(
                p.channel,
                cursor,
                k as u16,
                v.clamp(1, 124) as u8,
                finish - cursor,
            ));
        };
        for e in events {
            emit(e, false);
        }
        if fill {
            for e in fill_events {
                emit(e, true);
            }
        }
        if role == 0 {
            for (limb, key, offsets) in [
                (0, 36, &[168, 336][..]),
                (1, 38, &[72, 264][..]),
                (2, 42, &[24, 120, 216, 312][..]),
            ] {
                if d.activity[limb] > 0 {
                    for &off in offsets {
                        let Some(t) = performance_at(off) else { continue };
                        if t < to
                            && !out[boundary..].iter().any(|n| {
                                n.key == key && n.position.abs_diff(t) < (size / 32).max(1)
                            })
                        {
                            out.push(hit(
                                p.channel,
                                t,
                                key,
                                [91, 52, 72][limb],
                                (size / 32).max(1),
                            ));
                        }
                    }
                }
            }
        }
        let mut extra = vec![];
        if density > 0 || (!arranged && section_name == "build" && i + 1 == bars.len()) {
            if role == 0 {
                for slot in [9, 13, 15] {
                    let Some(t) = performance_at(slot * 24) else { continue };
                    if t < to {
                        extra.push(hit(
                            p.channel,
                            t,
                            38,
                            58 + slot as u8,
                            (to - t).min(size / 32),
                        ));
                    }
                }
            } else if let Some(n) = out[boundary..].last().copied() {
                let t = at(360);
                if t < to && n.position < t {
                    extra.push(hit(
                        p.channel,
                        t,
                        if role == 1 { n.key + 7 } else { n.key },
                        70,
                        to - t,
                    ));
                }
            }
        }
        if role == 0 && d.ghosts == 3 {
            for step in [3, 11] {
                let Some(t) = performance_at(step * 24) else { continue };
                if t < to {
                    extra.push(hit(p.channel, t, 38, 48, (to - t).min(size / 32)));
                }
            }
        }
        if let Some(amount) = strength {
            // Keep the groove through sustained notes and gaps. Displace eligible attacks
            // towards a nearby performed onset without changing the selected style.
            let amount = f32::from(amount.min(100)) / 100.;
            for n in &mut out[boundary..] {
                if amount == 0. || role == 0 && !matches!(n.key, 36 | 37 | 38 | 40) {
                    continue;
                }
                // Allow at most 8 of 384 ticks of snare movement in a matched
                // loop. Even at full follow this leaves 48 ticks between hits.
                let snare = clean_snare && matches!(n.key, 37..=40);
                let radius = if snare { size / 48 } else { (size / 12).max(1) };
                let target = p.start + n.position;
                let k = p.accents.partition_point(|t| *t < target);
                if let Some(&accent) = p.accents[k.saturating_sub(1)..(k + 1).min(p.accents.len())]
                    .iter()
                    .filter(|&&t| t >= abs && t < p.start + to && t.abs_diff(target) <= radius)
                    .min_by_key(|&&t| t.abs_diff(target))
                {
                    let shifted = (i64::from(accent) - i64::from(target)) as f32 * amount;
                    n.position = (i64::from(n.position) + shifted.round() as i64) as u32;
                    // Preserve the snare dynamics of the take, including ghost notes.
                    if !snare {
                        n.velocity = (f32::from(n.velocity)
                            + (103. - f32::from(n.velocity)).max(0.) * amount)
                            .round() as u8;
                    }
                }
            }
        } else {
            for &accent in p.accents.iter().filter(|&&a| a >= abs && a < p.start + to) {
                let t = accent - p.start;
                if role == 0
                    && !sparse
                    && out[boundary..]
                        .iter()
                        .any(|n| n.position.abs_diff(t) < size / 16 && n.key == 36)
                {
                    if let Some(n) = out[boundary..]
                        .iter_mut()
                        .find(|n| n.key == 36 && n.position.abs_diff(t) < size / 16)
                    {
                        n.position = t;
                        n.velocity = n.velocity.max(98);
                    }
                }
            }
        }
        let last_bar = i + 1 == bars.len();
        let landing = matches!(next_section, Some("Chorus" | "Drop"));
        if last_bar && landing && role == 1 && density >= 0 && technique != 3 {
            if let Some(next) = p
                .chords
                .iter()
                .rev()
                .find(|c| c.tick <= end)
                .and_then(|ch| pitch(&ch.symbol, 36, true))
            {
                let t = at(360);
                if t < to {
                    extra.push(hit(p.channel, t, (next - 1).max(28) as u16, 86, to - t));
                }
            }
        }
        if !arranged && last_bar && next_section == Some("Breakdown") {
            let breath = at(336);
            extra.retain(|n| n.position < breath);
            let mut ending = out.split_off(boundary);
            ending.retain(|n| n.position < breath);
            for n in &mut ending {
                n.length = n.length.min(breath - n.position);
            }
            out.extend(ending);
        }
        if !arranged && i == 0 && matches!(section_name.as_str(), "drop" | "chorus") && role == 0 {
            extra.push(hit(p.channel, from, 49, 101, (to - from).min(size / 2)));
        }
        out.extend(extra);
        for &(_, step, kind) in d.cues.iter().filter(|(bar, _, _)| *bar == i as u32) {
            let t = at(u32::from(step.min(15)) * 24);
            if t >= to {
                continue;
            }
            if kind == 1 {
                let k = if role == 0 {
                    Some(36)
                } else {
                    p.chords
                        .iter()
                        .rev()
                        .find(|c| c.tick <= p.start + t)
                        .and_then(|c| pitch(&c.symbol, if role == 1 { 36 } else { 60 }, role == 1))
                        .map(|k| k as u16)
                };
                if let Some(k) = k {
                    out.push(hit(p.channel, t, k, 115, (to - t).min(size / 8)));
                }
            }
        }
        let stop = d
            .cues
            .iter()
            .filter(|(bar, _, kind)| *bar == i as u32 && *kind == 2)
            .map(|(_, s, _)| at(u32::from(*s) * 24))
            .min()
            .unwrap_or(to);
        let mut bar_notes = out.split_off(boundary);
        if role == 2 && melodic_part != 0 {
            shape_melodic(
                &mut bar_notes,
                p,
                from,
                stop,
                size,
                melodic_part,
                d.techniques[slot] % 4,
                internal_strummer,
            );
        }
        bar_notes.retain(|n| n.position < stop);
        for n in &mut bar_notes {
            n.length = n.length.min(stop - n.position);
        }
        for edit in d
            .edits
            .iter()
            .filter(|e| e.role == slot && e.bar == i as u32 && e.step < 16 && e.key < 128)
        {
            edit.apply(&mut bar_notes, p.channel, from, size, stop);
        }
        out.extend(bar_notes);
    }
    out.sort_by_key(|n| (n.position, n.key, std::cmp::Reverse(n.velocity)));
    out.dedup_by_key(|n| (n.position, n.key));
    // Avoid overlapping repeated attacks on the same pitch after timing adaptation.
    let mut next = [u32::MAX; 128];
    for n in out.iter_mut().rev() {
        if slot != 0 || !playable_kit && imported.is_none() {
            n.velocity = (f32::from(n.velocity)
                * LEVEL_TRIMS[genre][usize::from(d.groove(slot)).min(3)])
            .round()
            .clamp(1.0, 127.0) as u8;
        }
        let k = usize::from(n.key);
        n.length = n.length.min(next[k] - n.position);
        next[k] = n.position;
    }
    out
}

pub fn pedal(
    notes: &[Note],
    channel: u16,
    grid: &super::meter::Grid,
    start: u32,
    stop: u32,
    bar: u32,
    d: &Direction,
) -> Vec<os_model::ControlPoint> {
    use os_model::ControlPoint;
    let mut pts = vec![];
    if d.techniques[2] == 2 {
        return pts;
    }
    for (i, a) in grid.lines(start, stop, bar).into_iter().enumerate() {
        let length = grid.advance(a, 1, bar) - a;
        let from = a - start;
        let mut end = (from + length).min(stop - start);
        for &(_, step, _) in d.cues.iter().filter(|(b, _, k)| *b == i as u32 && *k == 2) {
            end = end.min(from + length * u32::from(step) / 16);
        }
        if let Some(n) = notes
            .iter()
            .find(|n| n.position >= from && n.position + 2 < end && n.length > length / 12)
        {
            pts.push(ControlPoint::new(
                n.position,
                channel,
                ControlPoint::SUSTAIN,
                127,
            ));
            pts.push(ControlPoint::new(
                end - 1,
                channel,
                ControlPoint::SUSTAIN,
                0,
            ));
        }
    }
    pts
}
