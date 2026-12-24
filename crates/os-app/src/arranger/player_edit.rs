// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::{Section, meter::Grid};
use os_model::{Note, Pattern};

pub(super) fn slice(pattern: &mut Pattern, start: u32, end: u32) {
    pattern.length = Some(end - start);
    pattern.notes.retain_mut(|n| {
        if n.length == 0 {
            if !(start..end).contains(&n.position) {
                return false;
            }
            n.position -= start;
            return true;
        }
        let a = n.position.max(start);
        let b = n.position.saturating_add(n.length).min(end);
        if b <= a {
            return false;
        }
        n.position = a - start;
        n.length = b - a;
        true
    });
    pattern.controls.retain_mut(|c| {
        if !(start..end).contains(&c.position) {
            return false;
        }
        c.position -= start;
        true
    });
}

pub(super) fn prepend(pattern: &mut Pattern, cycle: u32, prefix: u32, length: u32) {
    let phase=(cycle-prefix%cycle)%cycle;
    let mut fill=pattern.clone();
    // Generate the lead-in at the same phase as the existing performance.
    repeat_to(&mut fill,cycle,prefix+phase);
    slice(&mut fill,phase,prefix+phase);
    slice(pattern,0,length-prefix);
    for note in &mut pattern.notes {note.position+=prefix;}
    for control in &mut pattern.controls {control.position+=prefix;}
    fill.notes.append(&mut pattern.notes);
    fill.controls.append(&mut pattern.controls);
    pattern.notes=fill.notes;
    pattern.controls=fill.controls;
    pattern.length=Some(length);
}

pub(super) fn repeat_to(pattern: &mut Pattern, cycle: u32, end: u32) {
    if cycle == 0 || end <= cycle { return; }
    slice(pattern, 0, cycle);
    let notes = pattern.notes.clone();
    let controls = pattern.controls.clone();
    for offset in (cycle..end).step_by(cycle as usize) {
        let room = end - offset;
        pattern.notes.extend(notes.iter().filter(|n| n.position < room).map(|n| Note {
            position: offset + n.position,
            length: n.length.min(room - n.position),
            ..*n
        }));
        pattern.controls.extend(controls.iter().filter(|c| c.position < room).map(|c| os_model::ControlPoint {
            position: offset + c.position, ..*c
        }));
    }
    pattern.length = Some(end);
}

pub(super) fn shape_drums(
    notes: &mut Vec<Note>,
    generated: &[Note],
    section: &Section,
    grid: &Grid,
    start: u32,
    end: u32,
    bar: u32,
    fill_changed: bool,
    channel: u16,
) {
    let d = &section.direction;
    if !fill_changed && d.activity == [0; 3] && d.ghosts == 0 {
        return;
    }
    let bars = grid.lines(start, end, bar);
    for (index, &abs) in bars.iter().enumerate() {
        let a = abs - start;
        let b = grid.advance(abs, 1, bar).min(end) - start;
        let len = b - a;
        let fill = fill_changed
            && match d.fills {
                0 => index + 1 == bars.len(),
                2 => (index + 1) % 8 == 0,
                3 => (index + 1) % 4 == 0,
                _ => false,
            };
        let fill_start = a + len * 3 / 4;
        notes.retain(|n| {
            if !(a..b).contains(&n.position) {
                return true;
            }
            if fill && n.position >= fill_start {
                return false;
            }
            let slot = u64::from(n.position - a) * 16 / u64::from(len.max(1));
            let limb = match n.key {
                35 | 36 => 0,
                37 | 38 | 40 => 1,
                42 | 44 | 46 | 49 | 51 => 2,
                _ => return true,
            };
            if limb == 1 && n.velocity < 64 && (d.ghosts == 1 || d.ghosts == 2 && slot % 2 != 0) {
                return false;
            }
            !(d.activity[limb] < 0 && slot % 4 != 0 && (n.velocity < 82 || slot % 2 != 0))
        });
        if fill {
            notes.extend(
                generated
                    .iter()
                    .filter(|n| (fill_start..b).contains(&n.position))
                    .cloned(),
            );
        }
        for (key, step, velocity, on) in [
            (36, 10, 84, d.activity[0] > 0),
            (38, 14, 82, d.activity[1] > 0),
            (42, 3, 73, d.activity[2] > 0),
            (38, 7, 43, d.ghosts == 3),
        ] {
            let at = a + len * step / 16;
            if on
                && at < b
                && !notes
                    .iter()
                    .any(|n| n.key == key && n.position.abs_diff(at) <= (len / 64).max(1))
            {
                notes.push(Note {
                    key,
                    velocity,
                    length: (len / 32).max(1).min(b - at),
                    ..Note::step(channel, at)
                });
            }
        }
    }
    notes.sort_by_key(|n| (n.position, n.key));
}

pub(super) fn placed(source: &Pattern, clip: &os_model::Clip) -> Pattern {
    let mut visible = source.clone();
    let (offset, rate) = (clip.window.map_or(0., |p| p.0.max(0.)), clip.pattern_rate());
    let pos = |tick: u32| ((f64::from(tick) - offset) / rate).round();
    visible.length = Some(clip.length);
    visible.notes.retain_mut(|n| {
        let t = pos(n.position);
        if t < 0. || t >= f64::from(clip.length) {
            return false;
        }
        n.position = t as u32;
        if n.length > 0 {
            n.length =
                ((f64::from(n.length) / rate).round().max(1.) as u32).min(clip.length - n.position);
        }
        true
    });
    visible.controls.retain_mut(|c| {
        let t = pos(c.position);
        if t < 0. || t >= f64::from(clip.length) {
            return false;
        }
        c.position = t as u32;
        true
    });
    visible
}

pub(super) fn normalize(
    cfg: &mut super::Settings,
    project: &os_model::Project,
    index: usize,
    role: usize,
) {
    let Some(link) = cfg
        .links
        .iter_mut()
        .find(|l| l.role == role && l.section == index && !l.normalize)
    else {
        return;
    };
    let Some(clip) = link
        .clip
        .as_ref()
        .filter(|c| c.window.is_some() || c.pattern_rate() != 1.)
    else {
        return;
    };
    if let Some(source) = project.pattern(link.number) {
        cfg.sections[index].held[role] = Some(placed(source, clip));
        cfg.sections[index].direction.keep[role] = true;
        cfg.sections[index].drum_source = None;
        link.normalize = true;
    }
}
