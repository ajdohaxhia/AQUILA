// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Piecewise MIDI timing edits for the Piano Roll.

use os_model::Note;

use crate::app::State;
use crate::{piano, piano_snap, workspace_visibility};

pub(crate) const VISIBILITY: &str = "visible_piano-midi-warp";

pub(crate) fn available(s: &State) -> bool {
    workspace_visibility::shown(VISIBILITY) && piano::active_clip(s).is_none()
}

pub(crate) fn shown(s: &State) -> bool {
    s.piano.midi_warp && available(s)
}

pub(crate) fn add(s: &mut State, g: &piano::Geom, x: f32, alt: bool) {
    if !shown(s) {
        return;
    }
    let tick = piano_snap::place(s, g, g.tick_at(x), alt);
    let at = s
        .project
        .pattern(s.pattern)
        .map_or(Err(0), |p| p.midi_warp.binary_search(&tick));
    let Err(index) = at else { return };
    piano::snapshot_as(s, "Add MIDI warp marker");
    piano::pattern_mut(s).midi_warp.insert(index, tick);
    piano::finish_edit(s);
}

pub(crate) fn remove(s: &mut State, index: usize) {
    if shown(s)
        && s.project
            .pattern(s.pattern)
            .is_some_and(|p| index < p.midi_warp.len())
    {
        piano::snapshot_as(s, "Remove MIDI warp marker");
        piano::pattern_mut(s).midi_warp.remove(index);
        piano::finish_edit(s);
    }
}

/// A pin and the two fixed neighbors in the currently edited pattern.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Shape {
    pub(crate) index: usize,
    pub(crate) from: u32,
    pub(crate) to: u32,
    left: u32,
    right: u32,
}

impl Shape {
    pub(crate) fn from_pins(pins: &[u32], index: usize) -> Option<Self> {
        let left = *pins.get(index.checked_sub(1)?)?;
        let from = *pins.get(index)?;
        let right = *pins.get(index.checked_add(1)?)?;
        (left < from && from < right).then_some(Self {
            index,
            from,
            to: from,
            left,
            right,
        })
    }

    pub(crate) fn moved(self, delta: i64) -> Self {
        let to = i64::from(self.from)
            .saturating_add(delta)
            .clamp(i64::from(self.left + 1), i64::from(self.right - 1)) as u32;
        Self { to, ..self }
    }

    pub(crate) fn tick(self, tick: u32) -> u32 {
        if tick <= self.left || tick >= self.right {
            return tick;
        }
        let (input, output) = if tick <= self.from {
            ((self.left, self.from), (self.left, self.to))
        } else {
            ((self.from, self.right), (self.to, self.right))
        };
        let span = u64::from(input.1 - input.0);
        let offset = u64::from(tick - input.0);
        let length = u64::from(output.1 - output.0);
        output.0 + ((offset * length + span / 2) / span) as u32
    }

    pub(crate) fn note(self, original: Note) -> Note {
        let position = self.tick(original.position);
        let original_end = original.position.saturating_add(original.length);
        let end = self.tick(original_end);
        let length =
            if original.length == 0 || (position == original.position && end == original_end) {
                original.length
            } else {
                end.saturating_sub(position).max(1)
            };
        Note {
            position,
            length,
            ..original
        }
    }
}

pub(crate) fn preview(s: &State) -> Option<Shape> {
    let (number, shape) = s.piano.warp_preview?;
    (number == s.pattern && shape.to != shape.from && shown(s)).then_some(shape)
}

pub(crate) fn commit(s: &mut State) {
    let shape = preview(s);
    s.piano.warp_preview = None;
    let Some(shape) = shape else { return };
    let Some(pattern) = s.project.pattern(s.pattern) else {
        return;
    };
    if Shape::from_pins(&pattern.midi_warp, shape.index).is_none_or(|now| now != shape.moved(0)) {
        return;
    }
    piano::snapshot_as(s, "Warp MIDI timing");
    let pattern = piano::pattern_mut(s);
    pattern.midi_warp[shape.index] = shape.to;
    pattern
        .notes
        .iter_mut()
        .for_each(|note| *note = shape.note(*note));
    pattern
        .controls
        .iter_mut()
        .for_each(|point| point.position = shape.tick(point.position));
    piano::finish_edit(s);
    s.piano.dirty = true;
}
