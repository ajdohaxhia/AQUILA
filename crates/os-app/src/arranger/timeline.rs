// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Read-only harmony for independent players, in absolute Playlist ticks.
use super::*;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::hash::{Hash, Hasher};

#[derive(Default)]
pub(super) struct Tracker {
    pub song: Option<(usize, usize, usize)>,
    pub stamp: Option<u64>,
    pub pending: Option<Hit>,
    pub checked: Option<std::time::Instant>,
    pub cache: Option<(u64, guide::Guide)>,
}

pub(super) fn sync_key(f: &mut Form) {
    f.timeline.song = f
        .cfg
        .scale
        .map(|scale| (f.cfg.key, scale, f.cfg.progression));
    f.chord_editor.key = f.cfg.key;
    if let Some(scale) = f.cfg.scale {
        let intervals = os_model::chords::classes(music::SCALES[scale].0, 0);
        f.chord_editor.quality = if intervals[6] && intervals[3] {
            5
        } else {
            usize::from(intervals[3])
        };
    }
}

pub(super) fn available(f: &Form) -> bool {
    f.independent && f.edit_role != 0 && f.cfg.mode != 1
}

pub(super) fn active(f: &Form) -> bool {
    available(f) && !f.cfg.chart_only
}

pub(super) fn pinned(cfg: &Settings) -> Option<u16> {
    cfg.source.filter(|_| cfg.clip_guides.is_empty())
}

pub(super) fn generated(project: &Project) -> HashSet<u16> {
    session_data(project)
        .and_then(|d| serde_json::from_str::<PlayerSessions>(d).ok())
        .into_iter()
        .flat_map(|sessions| sessions.players.into_iter().flatten())
        .flat_map(|cfg| cfg.links)
        .map(|link| link.number)
        .collect()
}

pub(super) fn eligible(s: &State, c: &Clip, generated: &HashSet<u16>) -> bool {
    if c.muted || c.length == 0 || !pl::track_on(s, c.track) {
        return false;
    }
    match c.source {
        ClipSource::Pattern(id) => {
            !generated.contains(&id)
                && s.project
                    .pattern(id)
                    .is_some_and(|p| p.notes.iter().any(|n| !n.muted() && n.length > 0))
        }
        ClipSource::Channel(id) => s
            .project
            .channel(id)
            .is_some_and(|ch| ch.enabled && ch.kind.is_sampler() && ch.sample_path.is_some()),
    }
}

pub(super) fn rows(s: &State) -> BTreeSet<u16> {
    let owned = generated(&s.project);
    pl::clips(s)
        .iter()
        .filter(|c| eligible(s, c, &owned))
        .map(|c| c.track)
        .collect()
}

// The floating window can stay open across a recording, trim, mute, MIDI edit,
// Undo or Redo. Ignore changes to the Arranger's own generated clips and drafts.
pub(super) fn stamp(s: &State, cfg: &Settings) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.tempo.to_bits().hash(&mut h);
    cfg.rhythm.hash(&mut h);
    if let Some(arr) = s.project.arrangement() {
        for p in &arr.timeline.tempo {
            (
                p.tick,
                p.bpm.to_bits(),
                p.ramp,
                p.ramp_end.map(f64::to_bits),
            )
                .hash(&mut h);
        }
    }
    s.project.ppq.hash(&mut h);
    s.project.bar_ticks().hash(&mut h);
    meter::Grid::of(&s.project).0.hash(&mut h);
    let owned = generated(&s.project);
    let mut patterns = HashSet::new();
    pinned(cfg).hash(&mut h);
    let mut tracks = HashSet::new();
    for c in pl::clips(s).iter().filter(|c| eligible(s, c, &owned)) {
        if pinned(cfg).is_some_and(|t| t != c.track) {
            continue;
        }
        c.track.hash(&mut h);
        c.position.hash(&mut h);
        c.length.hash(&mut h);
        cfg.clip_guides
            .contains(&(c.track, c.source, c.position, c.length))
            .hash(&mut h);
        let (a, b) = pl::window(s, c);
        a.to_bits().hash(&mut h);
        b.to_bits().hash(&mut h);
        c.pattern_rate().to_bits().hash(&mut h);
        match c.source {
            ClipSource::Pattern(id) => {
                (0, id).hash(&mut h);
                if patterns.insert(id)
                    && let Some(p) = s.project.pattern(id)
                {
                    for n in &p.notes {
                        (n.channel, n.position, n.length, n.key, n.muted()).hash(&mut h);
                        tracks.insert(n.channel);
                    }
                }
            }
            ClipSource::Channel(id) => {
                (1, id).hash(&mut h);
                tracks.insert(id);
            }
        }
    }
    for ch in s
        .project
        .channels
        .iter()
        .filter(|c| tracks.contains(&c.index))
    {
        (&ch.name, &ch.sample_path, ch.enabled).hash(&mut h);
    }
    h.finish()
}

#[derive(Default)]
pub(super) struct Map {
    // At an overlap an explicitly picked guide wins, then polyphonic MIDI,
    // then recorded audio. A shorter overlay releases the underlying chord.
    events: BTreeMap<u32, Vec<((u8, std::cmp::Reverse<u16>, u32, usize), Option<String>)>>,
    serial: usize,
}

impl Map {
    pub fn add(&mut self, start: u32, end: u32, track: u16, priority: u8, symbol: String) {
        if end <= start || music::harmony(&symbol).is_none() {
            return;
        }
        self.serial += 1;
        let key = (priority, std::cmp::Reverse(track), start, self.serial);
        self.events
            .entry(start)
            .or_default()
            .push((key, Some(symbol)));
        self.events.entry(end).or_default().push((key, None));
    }

    pub fn finish(self, result: &mut guide::Guide) {
        let mut active = BTreeMap::new();
        let mut last = 0;
        for (at, changes) in self.events {
            if let Some(((_, std::cmp::Reverse(row), _, _), symbol)) = active.last_key_value() {
                if let Some((_, end, track)) = result.spans.last_mut()
                    && *end == last
                    && *track == *row
                    && result.chords.last().is_some_and(|c| &c.symbol == symbol)
                {
                    *end = at;
                } else {
                    result.spans.push((last, at, *row));
                    result.chords.push(Chord {
                        tick: last,
                        symbol: String::clone(symbol),
                    });
                }
            }
            for (key, value) in changes {
                if let Some(v) = value {
                    active.insert(key, v);
                } else {
                    active.remove(&key);
                }
            }
            last = at;
        }
    }
}

pub(super) fn at(g: &guide::Guide, tick: u32) -> Option<&Chord> {
    let i = g
        .chords
        .partition_point(|c| c.tick <= tick)
        .checked_sub(1)?;
    if g.spans.get(i).is_some_and(|&(_, end, _)| tick >= end) {
        return None;
    }
    g.chords
        .get(i)
        .filter(|c| music::harmony(&c.symbol).is_some())
}

pub(super) fn infer(f: &mut Form) {
    if !active(f) {
        return;
    }
    let end = f.guide.spans.last().map_or_else(
        || {
            f.guide
                .melody
                .last()
                .map_or(0, |v| v.0.saturating_add(f.bar))
        },
        |v| v.1,
    );
    let _ = quick::infer_harmony(&mut f.cfg, &f.guide, end);
}

pub(super) fn refresh_if_changed(s: &State, f: &mut Form) {
    f.timeline.checked = Some(std::time::Instant::now());
    if f.origin != s.project.arrangement().map_or(0, |a| a.number)
        || f.cfg.ppq != s.project.ppq
        || f.timeline.stamp == Some(stamp(s, &f.cfg))
    {
        return;
    }
    let pending = f.timeline.pending.take();
    f.cfg.grid = meter::Grid::of(&s.project);
    f.bar = s.project.bar_ticks().max(1);
    refresh_sources(s, f);
    f.timeline.pending = pending;
    f.draft = None;
    f.draft_links.clear();
    f.needs_score = !f.cfg.no_parts;
    update_chart(f, &s.project);
}
