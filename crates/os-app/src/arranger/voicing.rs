// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use os_model::Note;

pub(super) const QUALITIES: [&str; 16] = [
    "", "m", "7", "maj7", "m7", "sus2", "sus4", "dim", "dim7", "aug", "6", "m6", "9", "maj9", "m9",
    "add9",
];

pub(super) fn chord(f: &Form, tick: u32) -> &str {
    f.chart
        .iter()
        .rev()
        .find(|c| c.tick <= tick)
        .map_or("C", |c| c.symbol.as_str())
}

pub(super) fn follow(pattern: &mut Pattern, start: u32, chords: &[Chord], bass: bool) {
    let at = |pos: u32| chords.partition_point(|c| c.tick <= start.saturating_add(pos)).checked_sub(1);
    if !bass {
        transpose_with(pattern, false, true, |pos| at(pos).map(|i| chords[i].symbol.as_str()));
        return;
    }
    pattern.notes.sort_by_key(|n| n.position);
    let mut previous = None;
    for n in pattern.notes.iter_mut().filter(|n| !n.muted()) {
        let Some(i) = at(n.position) else { continue };
        let Some((root, tones)) = music::harmony(&chords[i].symbol) else { continue };
        let anchor = previous != Some(i);
        previous = Some(i);
        if let Some(key) = (28..=55u16).filter(|k| {
            let pc = i32::from(*k % 12);
            if anchor { root.rem_euclid(12) == pc } else { tones.iter().any(|t| t.rem_euclid(12) == pc) }
        }).min_by_key(|k| k.abs_diff(n.key)) {
            n.key = key;
        }
    }
}

pub(super) fn transpose(
    pattern: &mut Pattern,
    f: &Form,
    range: (u32, u32),
    override_chord: Option<&str>,
    keep_top: bool,
) {
    let (a, b) = f.cfg.ranges(f.bar)[f.section];
    let (from, to) = range;
    transpose_with(pattern, keep_top, true, |position| {
        let tick = a.saturating_add(position);
        (from..to.min(b)).contains(&tick)
            .then(|| override_chord.unwrap_or_else(|| chord(f, tick)))
    });
}

pub(super) fn transpose_with<'a>(
    pattern: &mut Pattern,
    keep_top: bool,
    voice_leading: bool,
    mut chord_at: impl FnMut(u32) -> Option<&'a str>,
) -> bool {
    let mut changed = false;
    pattern.notes.sort_by_key(|n| n.position);
    let mut previous = Vec::new();
    let mut i = 0;
    while i < pattern.notes.len() {
        let start = i;
        let position = pattern.notes[i].position;
        i += 1;
        while i < pattern.notes.len() && pattern.notes[i].position == pattern.notes[start].position
        {
            i += 1;
        }
        let Some(symbol) = chord_at(position) else { continue };
        let Some((bass, tones)) = music::harmony(symbol) else {
            continue;
        };
        let mut group: Vec<_> = pattern.notes[start..i]
            .iter_mut()
            .filter(|n| !n.muted())
            .collect();
        group.sort_by_key(|n| n.key);
        let count = group.len();
        let top = group.last().map_or(127, |n| n.key);
        let slash = symbol.contains('/');
        let mut picked = Vec::with_capacity(count);
        for (voice, note) in group.into_iter().enumerate() {
            if keep_top && voice + 1 == count {
                picked.push(note.key);
                continue;
            }
            let low = picked.last().map_or(0, |key: &u16| key.saturating_add(1));
            let high = if keep_top { top.saturating_sub(1) } else { 127 };
            let target = i32::from(note.key);
            let mut candidates = (low..=high).filter(|k| {
                let pc = i32::from(*k) % 12;
                if voice == 0 && slash {
                    return pc == bass.rem_euclid(12);
                }
                tones.iter().any(|t| t.rem_euclid(12) == pc)
            });
            let prior = previous.get(voice).copied().unwrap_or(note.key);
            if let Some(key) = candidates.by_ref().min_by_key(|&key| {
                (i32::from(key) - target).abs() * 3 + (i32::from(key) - i32::from(prior)).abs()
            }) {
                changed |= note.key != key;
                note.key = key;
            }
            picked.push(note.key);
        }
        if voice_leading { previous = picked; }
    }
    changed
}

pub(super) fn fit(mut phrase: Pattern, f: &Form) -> Pattern {
    let (a, b) = f.cfg.ranges(f.bar)[f.section];
    let length = b - a;
    let last = phrase.notes.iter().map(|n| n.position).max().unwrap_or(0);
    let cycle = f
        .cfg
        .grid
        .lines(a, b, f.bar)
        .into_iter()
        .map(|tick| f.cfg.grid.advance(tick, 1, f.bar).min(b) - a)
        .find(|&end| end > last)
        .unwrap_or(length)
        .max(1);
    let notes = std::mem::take(&mut phrase.notes);
    let controls = std::mem::take(&mut phrase.controls);
    for offset in (0..length).step_by(cycle as usize) {
        for note in &notes {
            let position = offset.saturating_add(note.position);
            if position < length {
                phrase.notes.push(Note {
                    position,
                    length: note.length.min(length - position),
                    ..*note
                });
            }
        }
        for point in &controls {
            let position = offset.saturating_add(point.position);
            if position < length {
                phrase
                    .controls
                    .push(os_model::ControlPoint { position, ..*point });
            }
        }
    }
    phrase.notes.sort_by_key(|n| n.position);
    phrase.controls.sort_by_key(|n| n.position);
    phrase.length = Some(length);
    phrase
}
