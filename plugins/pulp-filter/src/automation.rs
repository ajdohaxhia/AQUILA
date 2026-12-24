// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::sync::Arc;

use nih_plug::prelude::*;
use os_dsp::curve::{Curve, SYNCED};
use os_engine::effects::love_philter::state::*;
use os_plugkit::state_controls::Bank;

// Keep the imported automation indices first, including filter 8's shorter parameter block.
pub const OVERSAMPLING: usize = PARAMS;
pub const SMOOTH: usize = PARAMS + 1;
pub const DC: usize = PARAMS + 2;
pub const HQ_ENVELOPES: usize = PARAMS + 3;
pub const FOLLOW_FILTER: usize = PARAMS + 4;
pub const SYNC: usize = PARAMS + 5;
pub const MIDI: usize = PARAMS + 6;
pub const HQ_WAVESHAPER: usize = PARAMS + 7;
pub const SOLO: usize = PARAMS + 8;
const FILTER_BASE: usize = PARAMS + 9;
const CURVE_BASE: usize = FILTER_BASE + 6 * FILTERS;
const PER_TARGET: usize = 2 * (PATTERNS + 1) + 3;
pub const COUNT: usize = CURVE_BASE + FILTERS * TARGETS * PER_TARGET;

#[derive(Clone, Copy)]
pub enum FilterControl { Enable, Kind, Order, Alt, Waveshaper, Bipolar }

pub fn filter_index(filter: usize, control: FilterControl) -> usize {
    FILTER_BASE + 6 * filter + control as usize
}

pub fn curve_index(f: usize, t: usize, part: usize, pattern: usize, tempo: bool) -> Option<usize> {
    let offset = match part {
        0 => 2 * pattern + usize::from(tempo),
        1 => 2 * PATTERNS + usize::from(tempo),
        2..=4 if !tempo => 2 * (PATTERNS + 1) + part - 2,
        _ => return None,
    };
    Some(CURVE_BASE + (f * TARGETS + t) * PER_TARGET + offset)
}

fn curve_slot(index: usize) -> (usize, usize, usize) {
    let index = index - CURVE_BASE;
    (index / PER_TARGET / TARGETS, index / PER_TARGET % TARGETS, index % PER_TARGET)
}

fn part(art: &Articulator, offset: usize) -> (&Curve, bool) {
    if offset < 2 * PATTERNS {
        (&art.patterns[offset / 2], offset % 2 != 0)
    } else if offset < 2 * (PATTERNS + 1) {
        (&art.lfo, offset % 2 != 0)
    } else {
        (&art.maps[offset - 2 * (PATTERNS + 1)], false)
    }
}

pub fn value(st: &State, index: usize) -> i32 {
    match index {
        0..PARAMS => st.param(index).unwrap_or(0),
        OVERSAMPLING => st.oversampling() as i32,
        SMOOTH => i32::from(st.smooth()),
        DC => i32::from(st.dc()),
        HQ_ENVELOPES => i32::from(st.hq_envelopes()),
        FOLLOW_FILTER => i32::from(st.follow_filter1),
        SYNC => i32::from(st.switches[SW_SYNC] != 0),
        MIDI => i32::from(st.switches[SW_MIDI] != 0),
        HQ_WAVESHAPER => i32::from(st.hq_ws),
        SOLO => st.solo().map_or(-1, |f| f as i32),
        FILTER_BASE..CURVE_BASE => {
            let f = &st.filters[(index - FILTER_BASE) / 6];
            match (index - FILTER_BASE) % 6 {
                0 => i32::from(f.enabled),
                1 => f.kind,
                2 => f.order,
                3 => i32::from(f.alt),
                4 => i32::from(f.ws),
                _ => i32::from(f.ws_bipolar != 0),
            }
        }
        _ => {
            let (f, t, offset) = curve_slot(index);
            let (curve, tempo) = part(&st.filters[f].arts[t], offset);
            i32::from(if tempo { curve.flags & SYNCED != 0 } else { curve.enabled })
        }
    }
}

pub fn set(st: &mut State, index: usize, value: i32) {
    let enabled = value != 0;
    match index {
        0..PARAMS => st.set_param(index, value),
        OVERSAMPLING => st.set_switch_int(SW_OVERSAMPLING, value),
        SMOOTH => st.switches[SW_SMOOTH] = value as u8,
        DC => st.switches[SW_DC] = value as u8,
        HQ_ENVELOPES => st.set_switch_int(SW_HQ_ENV, value),
        FOLLOW_FILTER => st.follow_filter1 = enabled,
        SYNC => st.switches[SW_SYNC] = value as u8,
        MIDI => st.switches[SW_MIDI] = value as u8,
        HQ_WAVESHAPER => st.hq_ws = enabled,
        SOLO => st.set_switch_int(SW_SOLO, value),
        FILTER_BASE..CURVE_BASE => {
            let f = &mut st.filters[(index - FILTER_BASE) / 6];
            match (index - FILTER_BASE) % 6 {
                0 => f.enabled = enabled,
                1 => f.kind = value,
                2 => f.order = value,
                3 => f.alt = enabled,
                4 => f.ws = enabled,
                _ => f.ws_bipolar = value as u8,
            }
        }
        _ => {
            let (f, t, offset) = curve_slot(index);
            let art = &mut st.filters[f].arts[t];
            let (curve, tempo) = if offset < 2 * PATTERNS {
                (&mut art.patterns[offset / 2], offset % 2 != 0)
            } else if offset < 2 * (PATTERNS + 1) {
                (&mut art.lfo, offset % 2 != 0)
            } else {
                (&mut art.maps[offset - 2 * (PATTERNS + 1)], false)
            };
            if tempo {
                if enabled { curve.flags |= SYNCED; } else { curve.flags &= !SYNCED; }
            } else {
                curve.enabled = enabled;
            }
        }
    }
}

pub fn limits(index: usize) -> (i32, i32) {
    match index {
        0..PARAMS => range(index),
        OVERSAMPLING => (0, 4),
        SOLO => (-1, FILTERS as i32 - 1),
        FILTER_BASE..CURVE_BASE if (index - FILTER_BASE) % 6 == 1 => (0, TYPES - 1),
        FILTER_BASE..CURVE_BASE if (index - FILTER_BASE) % 6 == 2 => (0, 5),
        _ => (0, 1),
    }
}

const TARGET_NAMES: [&str; TARGETS] = ["Pan", "Volume", "Cutoff", "Resonance", "Low", "Band", "High", "Waveshaper mix"];

pub fn name(st: &State, index: usize) -> String {
    match index {
        0..PARAMS => {
            let name = crate::ctl::name(st, index);
            match filter_param(index) {
                Some((f, FilterParam::Lfo(t, _))) => format!("Filter {} {} {}", f + 1, TARGET_NAMES[t], name),
                Some((f, _)) => format!("Filter {} {}", f + 1, name),
                None => name,
            }
        }
        OVERSAMPLING => "Oversampling".into(),
        SMOOTH => "Smooth up modulation".into(),
        DC => "DC offset removal".into(),
        HQ_ENVELOPES => "High quality envelopes".into(),
        FOLLOW_FILTER => "Follow filter 1".into(),
        SYNC => "Sync pattern changes".into(),
        MIDI => "Note input".into(),
        HQ_WAVESHAPER => "High quality waveshaper".into(),
        SOLO => "Solo filter".into(),
        FILTER_BASE..CURVE_BASE => {
            let id = index - FILTER_BASE;
            let control = ["Enabled", "Type", "Order", "Alternate resonance", "Waveshaper", "Bipolar waveshaper"][id % 6];
            format!("Filter {} {control}", id / 6 + 1)
        }
        _ => {
            let (f, t, offset) = curve_slot(index);
            let curve = if offset < 2 * PATTERNS {
                format!("Pattern {} {}", offset / 2 + 1, if offset % 2 == 0 { "enabled" } else { "tempo sync" })
            } else if offset < 2 * (PATTERNS + 1) {
                if offset % 2 == 0 { "LFO enabled" } else { "LFO tempo sync" }.into()
            } else {
                ["Mod X map", "Mod Y map", "Follower map"][offset - 2 * (PATTERNS + 1)].into()
            };
            format!("Filter {} {} {curve}", f + 1, TARGET_NAMES[t])
        }
    }
}

pub fn bank() -> Bank {
    let default = Arc::new(State::new_default());
    Bank::new((0..COUNT).map(|index| {
        let (min, max) = limits(index);
        let p = IntParam::new(name(&default, index), value(&default, index).clamp(min, max), IntRange::Linear { min, max });
        if index < PARAMS {
            let default = default.clone();
            p.with_value_to_string(Arc::new(move |v| crate::ctl::text(&default, index, v)))
        } else if (min, max) == (0, 1) {
            p.with_value_to_string(Arc::new(|v| if v == 0 { "Off" } else { "On" }.into()))
        } else if index == OVERSAMPLING {
            p.with_value_to_string(Arc::new(|v| crate::view::OVERSAMPLING_LABELS[v as usize].into()))
        } else if (FILTER_BASE..CURVE_BASE).contains(&index) && (index - FILTER_BASE) % 6 == 1 {
            p.with_value_to_string(Arc::new(|v| crate::view::TYPE_NAMES[v as usize].into()))
        } else {
            p
        }
    }))
}

pub fn merge(st: &mut State, bank: &Bank) -> bool {
    let mut changed = false;
    for index in 0..COUNT {
        if let Some(v) = bank.override_of(index, value(st, index)) {
            set(st, index, v);
            changed = true;
        }
    }
    changed
}
