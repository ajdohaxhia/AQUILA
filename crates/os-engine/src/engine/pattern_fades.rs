// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Clip-local gain for pattern voices, with an output envelope for instruments
//! that mix their voices internally and do not expose per-note volume.
use super::{ChannelState, ClipFx, ClipShape, PlayMode, Trigger, pattern_plays};
use os_model::{ClipSource, Project};
use std::collections::BTreeSet;

#[derive(Clone, Copy)]
struct Placement {
    key: (u16, u32, ClipSource),
    start: u64,
    end: u64,
    frame: u64,
    shape: Option<ClipShape>,
}

#[derive(Default, Clone)]
struct InstrumentSpans {
    ordered: Vec<usize>,
    shared: BTreeSet<usize>,
}

#[derive(Default)]
pub(super) struct Bank {
    placements: Vec<Option<Placement>>,
    instruments: Vec<InstrumentSpans>,
}

impl Bank {
    pub fn new(
        project: &Project,
        mode: PlayMode,
        channels: &[ChannelState],
        triggers: &[Trigger],
        frame: impl Fn(u64) -> u64,
        rate: u32,
    ) -> Self {
        let Some(arr) = project.arrangement().filter(|_| mode == PlayMode::Song) else {
            return Self::default();
        };
        let mut placements = vec![None; arr.clips.len()];
        let milliseconds = |value: f32| (f64::from(value) * f64::from(rate) / 1000.0).round() as u64;
        for play in pattern_plays(project, &arr.clips) {
            let clip = &arr.clips[play.clip];
            let start = u64::from(clip.position);
            let first = frame(start);
            let total = frame(play.end).saturating_sub(first);
            // Pattern clips only have manual fades. Audio crossfades are a separate operation.
            let shape = ClipFx::of(clip, (clip.fade_in(), clip.fade_out())).map(|fx| ClipShape {
                since: 0,
                age_origin: 0,
                total,
                fade_in: milliseconds(fx.fade_in.0).min(total),
                fade_out: milliseconds(fx.fade_out.0).min(total),
                tension_in: f64::from(fx.fade_in.1),
                tension_out: f64::from(fx.fade_out.1),
                gain: fx.gain,
                gain_regions: None,
                declick: 0,
            });
            placements[play.clip] = Some(Placement {
                key: (clip.track, clip.position, clip.source),
                start,
                end: play.end,
                frame: first,
                shape,
            });
        }

        let mut instruments = vec![InstrumentSpans::default(); channels.len()];
        if placements.iter().flatten().any(|clip| clip.shape.is_some()) {
            let mut note_ends = vec![std::collections::BTreeMap::new(); channels.len()];
            let mut mixed = vec![false; channels.len()];
            for note in triggers.iter().filter(|note| !note.slide) {
                let ch = &channels[note.channel];
                let layers = ch.layer.iter().flat_map(|layer| layer.children.iter());
                let destinations = std::iter::once(&note.channel).chain(&ch.stack).chain(layers);
                for &row in destinations.filter(|&&row| channels.get(row).is_some_and(|c| c.plugin)) {
                    if let Some(clip) = note.pattern_clip {
                        let end = note.end.unwrap_or(note.tick + 1);
                        let latest = note_ends[row].entry(clip).or_insert(end);
                        *latest = (*latest).max(end);
                    } else {
                        mixed[row] = true;
                    }
                }
            }
            for (row, ends) in note_ends.into_iter().enumerate() {
                if mixed[row] {
                    continue;
                }
                let span = &mut instruments[row];
                span.ordered = ends.keys().copied().collect();
                let placement = |i: usize| placements[i].as_ref().unwrap();
                span.ordered.sort_by_key(|&i| placement(i).start);
                let mut furthest = None;
                for &clip in &span.ordered {
                    let end = ends[&clip].max(placement(clip).end);
                    if let Some((other, other_end)) = furthest {
                        if placement(clip).start < other_end {
                            span.shared.extend([other, clip]);
                        }
                        if end <= other_end {
                            continue;
                        }
                    }
                    furthest = Some((clip, end));
                }
            }
        }
        Self {
            placements,
            instruments,
        }
    }

    pub fn find_from(&self, old: &Self, index: usize) -> Option<usize> {
        let key = old.placements.get(index)?.as_ref()?.key;
        if self
            .placements
            .get(index)
            .is_some_and(|p| p.is_some_and(|p| p.key == key))
        {
            return Some(index);
        }
        self.placements
            .iter()
            .rposition(|p| p.is_some_and(|p| p.key == key))
    }

    pub fn voice(&self, index: Option<usize>, frame: u64, age: u64) -> Option<ClipShape> {
        let clip = self.placements.get(index?)?.as_ref()?;
        clip.shape.map(|shape| ClipShape {
            since: frame.saturating_sub(clip.frame),
            age_origin: age,
            ..shape
        })
    }

    pub fn channel(&self, row: usize, tick: u64, frame: impl FnOnce() -> u64) -> Option<ClipShape> {
        let spans = self.instruments.get(row)?;
        let slot = spans
            .ordered
            .partition_point(|&i| self.placements[i].unwrap().start <= tick);
        let &index = spans.ordered.get(slot.checked_sub(1)?)?;
        if spans.shared.contains(&index) {
            return None;
        }
        // An unshaped instrument never needs a song-position lookup, even on tempo changes.
        self.placements[index]?.shape?;
        self.voice(Some(index), frame(), 0)
    }

    pub fn velocity(&self, clip: Option<usize>, row: usize, velocity: u8, shape: ClipShape) -> u8 {
        if self.instruments.get(row).is_none_or(|spans| {
            spans.ordered.is_empty() || clip.is_some_and(|clip| spans.shared.contains(&clip))
        }) {
            (f32::from(velocity) * shape.at(0)).round().clamp(1.0, 127.0) as u8
        } else {
            velocity
        }
    }
}
