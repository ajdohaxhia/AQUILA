// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use os_model::{Note, timeline::Chord};

pub const GENRES: [&str; 8] = [
    "Singer-songwriter",
    "Pop",
    "Rock",
    "Funk",
    "Hip-hop",
    "House",
    "Techno",
    "Drum & bass",
];
pub const NAMES: [&str; 12] = [
    "C", "Db", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B",
];
pub use ml_pure_player::catalog::{SOUNDS, pack_for, pack_role};
pub const ROLES: [&str; super::PLAYERS] = ["Drums", "Bass", "Keys", "Synth", "Guitar"];

// Shared Piano Roll scale IDs. These seven-note scales support stacked thirds.
pub(super) const SCALES: [(usize, &str); 9] = [
    (67,"Major"), (73,"Natural minor"), (70,"Harmonic minor"), (71,"Melodic minor"),
    (84,"Dorian"), (85,"Phrygian"), (86,"Lydian"), (87,"Mixolydian"), (88,"Locrian"),
];

pub(super) fn progression_in(key: usize, variant: usize, scale: Option<usize>) -> [String; 4] {
    let Some(&(id,_)) = scale.and_then(|i| SCALES.get(i)) else { return progression(key,variant) };
    let classes = os_model::chords::classes(id,0);
    let steps: Vec<_> = (0..12).filter(|&i| classes[i]).collect();
    let degree = |i: usize| steps[i % 7] + (i / 7) * 12;
    let opening = if degree(2) == 3 { [0,5,2,6] } else { [0,4,5,3] };
    [opening,[0,3,4,0],[0,2,3,4],[1,4,0,0]][variant % 4].map(|i| {
        let root = degree(i);
        let quality = match (degree(i+2)-root, degree(i+4)-root) {
            (3,6) => "dim", (4,8) => "aug", (3,_) => "m", _ => "",
        };
        format!("{}{quality}", NAMES[(key+root)%12])
    })
}

pub fn progression(key: usize, variant: usize) -> [String; 4] {
    let form = [
        [(0, false), (7, false), (9, true), (5, false)],
        [(9, true), (5, false), (0, false), (7, false)],
        [(0, true), (8, false), (3, false), (10, false)],
        [(2, true), (7, false), (0, false), (9, true)],
    ][variant % 4];
    form.map(|(step, minor)| {
        format!(
            "{}{}",
            NAMES[(step + key) % 12],
            if minor { "m" } else { "" }
        )
    })
}

pub(super) fn pitch(symbol: &str) -> Option<(i32, &str)> {
    let mut chars = symbol.char_indices();
    let (_, letter) = chars.next()?;
    let root = match letter.to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let (shift, skip) = match chars.next() {
        Some((i, '#')) => (1, i + 1),
        Some((i, 'b')) => (-1, i + 1),
        _ => (0, 1),
    };
    Some(((root + shift + 12) % 12, &symbol[skip..]))
}

pub fn edit_chord(symbol: &str, transpose: bool, quality: bool) -> String {
    let (root, q) = pitch(symbol).unwrap_or((0, ""));
    let qualities = ["", "m", "7", "maj7", "m7", "sus4", "dim"];
    let suffix = if quality {
        qualities[(qualities.iter().position(|v| *v == q).unwrap_or(0) + 1) % qualities.len()]
    } else {
        q
    };
    format!(
        "{}{}",
        NAMES[(root as usize + usize::from(transpose)) % 12],
        suffix
    )
}

pub(super) fn harmony(symbol: &str) -> Option<(i32, Vec<i32>)> {
    let (name, slash) = symbol
        .split_once('/')
        .map_or((symbol, None), |(a, b)| (a, Some(b)));
    let (root, q) = pitch(name.trim())?;
    let minor = q.starts_with('m') && !q.starts_with("maj") || q.starts_with("dim");
    let third = if q.contains("sus2") {
        2
    } else if q.contains("sus") {
        5
    } else if minor {
        3
    } else {
        4
    };
    let fifth = if q.contains("dim") || q.contains("b5") {
        6
    } else if q.contains("aug") || q.contains("#5") {
        8
    } else {
        7
    };
    let mut notes = vec![root, root + third, root + fifth];
    if q.contains("maj7") {
        notes.push(root + 11)
    } else if q.contains('7') || q == "9" {
        notes.push(root + 10)
    } else if q.contains('6') {
        notes.push(root + 9)
    }
    if q.contains('9') {
        notes.push(root + 14)
    }
    Some((
        slash.and_then(|s| pitch(s).map(|p| p.0)).unwrap_or(root),
        notes,
    ))
}

struct Groove {
    kick: &'static [u8],
    snare: &'static [u8],
    hat: u8,
    bass: &'static [u8],
    keys: &'static [u8],
    swing: f64,
}
const GROOVES: [Groove; 8] = [
    Groove {
        kick: &[0, 8],
        snare: &[4, 12],
        hat: 2,
        bass: &[0, 8],
        keys: &[0, 6, 12],
        swing: 0.03,
    },
    Groove {
        kick: &[0, 6, 8, 14],
        snare: &[4, 12],
        hat: 2,
        bass: &[0, 6, 8, 11, 14],
        keys: &[0, 6, 10],
        swing: 0.02,
    },
    Groove {
        kick: &[0, 8, 10],
        snare: &[4, 12],
        hat: 2,
        bass: &[0, 2, 4, 6, 8, 10, 12, 14],
        keys: &[0, 8],
        swing: 0.0,
    },
    Groove {
        kick: &[0, 3, 7, 10],
        snare: &[4, 12],
        hat: 1,
        bass: &[0, 3, 6, 9, 10, 15],
        keys: &[2, 7, 10, 15],
        swing: 0.12,
    },
    Groove {
        kick: &[0, 7, 11],
        snare: &[4, 12],
        hat: 2,
        bass: &[0, 7, 11],
        keys: &[0, 11],
        swing: 0.23,
    },
    Groove {
        kick: &[0, 4, 8, 12],
        snare: &[4, 12],
        hat: 2,
        bass: &[2, 6, 10, 14],
        keys: &[2, 6, 10, 14],
        swing: 0.08,
    },
    Groove {
        kick: &[0, 4, 8, 12],
        snare: &[4, 12],
        hat: 2,
        bass: &[1, 3, 6, 9, 11, 14],
        keys: &[3, 11],
        swing: 0.0,
    },
    Groove {
        kick: &[0, 10],
        snare: &[4, 12],
        hat: 1,
        bass: &[0, 6, 10, 14],
        keys: &[0, 10],
        swing: 0.03,
    },
];

/// Four-bar excerpts retain the drummer's velocity and sub-step placement.
fn recorded_groove(genre: usize) -> Option<&'static [(f64, u8, u8)]> {
    use std::sync::OnceLock;
    static CACHE: OnceLock<[Vec<(f64, u8, u8)>; 5]> = OnceLock::new();
    let sounds = CACHE.get_or_init(|| {
        let files: [&[u8]; 5] = [
            include_bytes!("../../assets/arranger/folk.mid"),
            include_bytes!("../../assets/arranger/pop.mid"),
            include_bytes!("../../assets/arranger/rock.mid"),
            include_bytes!("../../assets/arranger/funk.mid"),
            include_bytes!("../../assets/arranger/hiphop.mid"),
        ];
        files.map(|bytes| {
            let file = os_smf::read(bytes).expect("bundled groove MIDI");
            let ticks = f64::from(file.ppq) * 4.;
            file.tracks
                .iter()
                .flat_map(|t| &t.events)
                .filter_map(|e| {
                    let os_smf::Kind::NoteOn { key, velocity, .. } = e.kind else {
                        return None;
                    };
                    let key = match key {
                        35 | 36 => 36,
                        37..=40 => 38,
                        22 | 42 | 44 => 42,
                        26 | 46 => 46,
                        49 | 52 | 55 | 57 => 49,
                        51 | 53 | 59 => 51,
                        _ => return None,
                    };
                    (velocity > 0).then_some((f64::from(e.tick) / ticks, key, velocity))
                })
                .collect()
        })
    });
    sounds.get(genre).map(Vec::as_slice)
}

pub struct Phrase<'a> {
    pub grid: &'a super::meter::Grid,
    pub genre: usize,
    pub bar: u32,
    pub start: u32,
    pub length: u32,
    pub channel: u16,
    pub role: usize,
    pub chords: &'a [Chord],
    pub accents: &'a [u32],
    pub melody: &'a [(u32, u16)],
    pub follow: u8,
    pub seed: u32,
    pub energy: usize,
}
impl Phrase<'_> {
    pub fn notes(&self) -> Vec<Note> {
        let g = &GROOVES[self.genre];
        let mut out = Vec::new();
        let end = self.start.saturating_add(self.length);
        let bars = self.grid.lines(self.start, end, self.bar);
        let mut previous = vec![55, 60, 64];
        for (index, &at_bar) in bars.iter().enumerate() {
            let b = index as u32;
            let bar_size = self.grid.advance(at_bar, 1, self.bar) - at_bar;
            let step = f64::from(bar_size) / 16.;
            let mut add = |slot: u8, key: i32, vel: u8, duration: f64, offset: f64| {
                let stagger = if slot % 2 == 1 { g.swing } else { 0. };
                let at = (at_bar - self.start)
                    + ((f64::from(slot) + stagger + offset) * step)
                        .round()
                        .max(0.) as u32;
                if at < self.length {
                    out.push(Note {
                        key: key.clamp(0, 127) as u16,
                        velocity: vel,
                        length: ((duration * step) as u32).max(1).min(self.length - at),
                        ..Note::step(self.channel, at)
                    });
                }
            };
            let last = index + 1 == bars.len();
            let variation = b.wrapping_add(self.seed) % 4;
            let performance = recorded_groove(self.genre).filter(|v| !v.is_empty());
            if self.role == 0 {
                if let Some(notes) = performance {
                    let available = (notes.iter().map(|n| n.0).fold(0.0_f64, f64::max).floor()
                        as u32)
                        .clamp(1, 16);
                    let source = f64::from(b.wrapping_add(self.seed) % available);
                    for &(at, key, v) in notes.iter().filter(|n| n.0 >= source && n.0 < source + 1.)
                    {
                        let pos = 16. * (at - source);
                        add(
                            pos.floor() as u8,
                            i32::from(key),
                            v,
                            if key == 49 { 8. } else { 1.3 },
                            pos.fract(),
                        );
                    }
                }
            }
            for slot in 0..16u8 {
                let tick = at_bar.saturating_add((f64::from(slot) * step).round() as u32);
                let tolerance = (step as u32 / 3).max(1);
                let first = self
                    .accents
                    .partition_point(|&t| t < tick.saturating_sub(tolerance));
                let guide = self
                    .accents
                    .get(first)
                    .is_some_and(|&t| t.abs_diff(tick) <= tolerance);
                let follow = guide && (self.follow == 2 || self.follow == 1 && slot % 2 == 0);
                if self.role == 0 {
                    if (performance.is_none() && g.kick.contains(&slot))
                        || (guide && slot % 2 == 0 && slot % 4 != 0)
                    {
                        add(slot, 36, if guide { 110 } else { 99 }, 2., 0.)
                    }
                    if performance.is_none() && g.snare.contains(&slot) {
                        add(slot, 38, if self.energy > 0 { 108 } else { 90 }, 2., 0.03)
                    } else if (variation == 2 && slot == 11)
                        || (last && self.energy > 0 && slot >= 13)
                    {
                        add(slot, 38, 42 + 3 * slot, 0.8, 0.02)
                    }
                    if performance.is_none() && slot % g.hat == 0 && !(last && slot >= 14) {
                        add(
                            slot,
                            if slot == 14 && self.energy > 0 {
                                46
                            } else {
                                42
                            },
                            if slot % 4 == 0 {
                                84
                            } else {
                                54 + variation as u8 * 3
                            },
                            1.8,
                            0.,
                        )
                    }
                    if b == 0 && slot == 0 && self.energy > 0 {
                        add(slot, 49, 90, 8., 0.)
                    }
                    continue;
                }
                let chord = self.chords.iter().rev().find(|c| c.tick <= tick);
                let Some((root, tones)) = chord.and_then(|c| harmony(&c.symbol)) else {
                    continue;
                };
                if self.role == 1 && (g.bass.contains(&slot) || follow) {
                    let low = 28 + (root + 8) % 12;
                    let arrival = self
                        .chords
                        .iter()
                        .find(|c| {
                            c.tick > tick && c.tick <= tick.saturating_add((step * 3.) as u32)
                        })
                        .and_then(|c| harmony(&c.symbol));
                    let key = if let Some((next, _)) =
                        arrival.filter(|(r, _)| *r != root && self.genre != 0)
                    {
                        let target = 28 + (next + 8) % 12;
                        if target >= low {
                            target - 1
                        } else {
                            target + 1
                        }
                    } else if (slot >= 14 || (self.seed % 2 == 1 && slot == 8))
                        && variation % 2 == 1
                    {
                        low + 7
                    } else if self.energy > 0 && variation == 2 && slot == 10 {
                        low + 12
                    } else {
                        low
                    };
                    let next = g.bass.iter().copied().find(|&v| v > slot).unwrap_or(16);
                    add(
                        slot,
                        key,
                        if guide { 105 } else { 88 + (slot % 3) * 4 },
                        f64::from(next - slot) * 0.82,
                        0.,
                    );
                }
                let keys_slot = if self.seed % 2 == 1 {
                    (slot + 15) % 16
                } else {
                    slot
                };
                if self.role == 2 && g.keys.contains(&keys_slot) {
                    let melody = self
                        .melody
                        .get(
                            self.melody
                                .partition_point(|(t, _)| *t <= tick)
                                .wrapping_sub(1),
                        )
                        .filter(|(t, _)| tick - *t < bar_size / 2)
                        .map(|(_, k)| i32::from(*k));
                    let ceiling = melody.map_or(79, |k| (k - 2).clamp(61, 79));
                    let mut voicing = Vec::new();
                    for (i, pc) in tones.iter().enumerate() {
                        let dest = previous.get(i).copied().unwrap_or(67)
                            + if self.seed % 4 >= 2 && i == 0 { 5 } else { 0 };
                        if let Some(k) = ((ceiling - 28).max(44)..ceiling)
                            .filter(|k| k % 12 == pc % 12)
                            .min_by_key(|k| (k - dest).abs())
                        {
                            voicing.push(k)
                        }
                    }
                    voicing.sort_unstable();
                    previous = voicing.clone();
                    let next = g.keys.iter().copied().find(|&v| v > slot).unwrap_or(16);
                    for (i, k) in voicing.into_iter().enumerate() {
                        add(
                            slot,
                            k,
                            62 + 8 * self.energy as u8 + 3 * i as u8,
                            f64::from(next - slot)
                                * if self.genre >= 5 {
                                    0.36
                                } else if self.genre == 0 {
                                    1.03
                                } else {
                                    0.84
                                },
                            i as f64 * 0.021,
                        )
                    }
                }
            }
        }
        out.sort_by_key(|n| n.position);
        out
    }
}
