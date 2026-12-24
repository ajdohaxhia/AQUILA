// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use serde::{Deserialize, Serialize};
const KEY: &str = "midi_routing_presets_v1";
#[derive(Serialize, Deserialize, Clone)]
pub(super) struct Preset {
    pub title: String,
    links: Vec<Link>,
    names: Vec<(Owner, String)>,
    ports: Vec<(Owner, os_model::PluginMidiPorts)>,
    #[serde(default)]
    notes: Vec<(Owner, Owner)>,
    #[serde(default)]
    parts: Vec<(Owner, u8)>,
    #[serde(default)]
    hardware: Vec<(Owner, Option<String>, u8)>,
}
pub(super) fn all() -> Vec<Preset> {
    crate::settings_file::get(KEY)
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default()
}
pub(super) fn save(s: &State, title: &str) -> Result<(), String> {
    let p = &s.project;
    let title = title.trim();
    if title.is_empty() {
        return Err("Enter a preset name.".into());
    }
    let mut list = all();
    if list.iter().any(|e| e.title.eq_ignore_ascii_case(title)) {
        return Err("Choose a new name to keep the existing preset.".into());
    }
    let ports: Vec<_> = destinations(p)
        .into_iter()
        .filter_map(|o| Some((o, crate::plugin_midi::ports(p, key(p, o)?)?)))
        .filter(|(_, v)| !v.is_off())
        .collect();
    let mut notes = Vec::new();
    let mut parts = Vec::new();
    let mut hardware = Vec::new();
    for (r, c) in p.channels.iter().enumerate() {
        let o = Owner::Channel(c.index);
        if let Some(id) = c.misc.note_destination {
            notes.push((o, Owner::Channel(id)));
        }
        if crate::midi_out_instrument::is(c) {
            let v = crate::params::param_value(s, r, 0)
                .ok_or("Wait for ML MIDI Out to finish loading.")?;
            parts.push((o, (v * 15.).round() as u8));
        }
        if crate::hardware_synth::is(c) {
            let (port, ch) = crate::hardware_synth::midi_assignment(c);
            hardware.push((o, port, ch));
        }
    }
    let mut names = Vec::new();
    for o in ports
        .iter()
        .map(|(o, _)| *o)
        .chain(notes.iter().flat_map(|(a, b)| [*a, *b]))
        .chain(parts.iter().map(|t| t.0))
        .chain(hardware.iter().map(|t| t.0))
        .chain(p.midi_links.iter().flat_map(|l| {
            std::iter::once(l.to).chain(match l.from {
                Source::Plugin(a) => Some(a),
                _ => None,
            })
        }))
    {
        if !names.iter().any(|(x, _)| *x == o) {
            names.push((o, name(p, o)));
        }
    }
    list.push(Preset {
        title: title.into(),
        links: p.midi_links.clone(),
        names,
        ports,
        notes,
        parts,
        hardware,
    });
    store(&list)
}
fn key(p: &Project, o: Owner) -> Option<usize> {
    match o {
        Owner::Channel(id) => row(p, id),
        Owner::Effect(t, k) => Some(crate::plugins::fx_key(t, k)),
    }
}
pub(super) fn store(list: &[Preset]) -> Result<(), String> {
    let data = serde_json::to_string(list).map_err(|e| e.to_string())?;
    if data.len() > 4 * 1024 * 1024 {
        return Err("The MIDI preset library is full.".into());
    }
    crate::settings_file::write(KEY, &data);
    Ok(())
}
pub(super) fn recall(app: &mut App, preset: &Preset) -> Result<(), String> {
    app.params_tick();
    let s = &mut app.state;
    let mut map = std::collections::HashMap::new();
    let all = destinations(&s.project);
    for (o, n) in &preset.names {
        let mut candidates = all.iter().copied().filter(|v| {
            std::mem::discriminant(v) == std::mem::discriminant(o) && name(&s.project, *v) == *n
        });
        let a = candidates
            .next()
            .ok_or_else(|| format!("Add or rename the missing destination “{n}” first."))?;
        let target = if candidates.next().is_none() {
            a
        } else if all.contains(o) && name(&s.project, *o) == *n {
            *o
        } else {
            return Err(format!(
                "Multiple destinations named {n}. Give them unique names."
            ));
        };
        if map.values().any(|v| *v == target) {
            return Err("Ambiguous preset destinations.".into());
        }
        map.insert(*o, target);
    }
    let mut links = preset.links.clone();
    patch::remap(&mut links, |o| map.get(&o).copied());
    if links.len() != preset.links.len() {
        return Err("Incomplete preset.".into());
    }
    let mut undo = vec![Snap::MidiLinks(s.project.midi_links.clone())];
    let mut note_edits = Vec::new();
    let mut part_edits = Vec::new();
    let mut synth_edits = Vec::new();
    let mut used = std::collections::HashSet::new();
    for (r, c) in s.project.channels.iter().enumerate() {
        let o = Owner::Channel(c.index);
        let note = preset
            .notes
            .iter()
            .find_map(|(a, b)| match (map.get(a), map.get(b)) {
                (Some(src), Some(Owner::Channel(id))) if *src == o => Some(*id),
                _ => None,
            });
        if c.misc.note_destination != note {
            if locked(s, o) {
                return Err(crate::mixer::LOCK_MESSAGE.into());
            }
            undo.push(Snap::NoteDestination(r, c.misc.note_destination));
            note_edits.push((r, c.misc.note_destination, note));
        }
        if let Some((_, ch)) = preset.parts.iter().find(|t| map.get(&t.0) == Some(&o)) {
            if !crate::midi_out_instrument::is(c) || *ch > 15 {
                return Err("ML MIDI Out part mismatch.".into());
            }
            let v = crate::params::param_value(s, r, 0)
                .ok_or("Wait for ML MIDI Out to finish loading.")?;
            let next = f64::from(*ch) / 15.;
            if (v - next).abs() > 1e-6 {
                if locked(s, o) {
                    return Err(crate::mixer::LOCK_MESSAGE.into());
                }
                undo.push(Snap::Param(r, 0, v));
                part_edits.push((r, v, next));
            }
        }
        let target = preset.hardware.iter().find(|t| map.get(&t.0) == Some(&o));
        if target.is_some() && !crate::hardware_synth::is(c) {
            return Err("ML Hardware Synth mismatch.".into());
        }
        if crate::hardware_synth::is(c) {
            let old = crate::hardware_synth::midi_assignment(c);
            let next = target.map_or_else(|| old.clone(), |(_, port, ch)| (port.clone(), *ch));
            if next.1 > 15 || next.0.is_some() && !used.insert(next.clone()) {
                return Err("Conflicting hardware MIDI output channels.".into());
            }
            if old != next {
                if locked(s, o) {
                    return Err(crate::mixer::LOCK_MESSAGE.into());
                }
                undo.push(Snap::Replace(Box::new(history::Replaced {
                    row: r,
                    ch: c.clone(),
                    host: None,
                    other: None,
                    modulation: s.project.plugin_modulation.clone(),
                })));
                synth_edits.push((r, next));
            }
        }
    }
    let mut edits = Vec::new();
    for o in all {
        let Some(k) = key(&s.project, o) else {
            continue;
        };
        let Some(prev) = crate::plugin_midi::ports(&s.project, k) else {
            continue;
        };
        let next = preset
            .ports
            .iter()
            .find_map(|(id, v)| (map.get(id) == Some(&o)).then_some(*v))
            .unwrap_or_default();
        if next != prev {
            if locked(s, o) {
                return Err(crate::mixer::LOCK_MESSAGE.into());
            }
            undo.push(Snap::PluginMidi(k, prev));
            edits.push((k, prev, next));
        }
    }
    if links
        .iter()
        .chain(&s.project.midi_links)
        .any(|l| blocked(s, l))
    {
        return Err(crate::mixer::LOCK_MESSAGE.into());
    }
    for &(k, _, v) in &edits {
        crate::plugin_midi::put(&mut s.project, k, v);
    }
    for &(k, _, v) in &note_edits {
        s.project.channels[k].misc.note_destination = v;
    }
    let checked = validate(s, &links).and_then(|_| {
        let edges = patch::manual(&s.project);
        if edges.iter().any(|&(a, b)| patch::cycle(&edges, a, b)) {
            Err("Preset contains a feedback loop.".into())
        } else {
            Ok(())
        }
    });
    for &(k, v, _) in &note_edits {
        s.project.channels[k].misc.note_destination = v;
    }
    for &(k, v, _) in &edits {
        crate::plugin_midi::put(&mut s.project, k, v);
    }
    checked?;
    for &(k, _, next) in &part_edits {
        if !crate::params::set_param_value(s, k, 0, next) {
            for &(r, prev, _) in &part_edits {
                crate::params::set_param_value(s, r, 0, prev);
            }
            return Err("ML MIDI Out is unavailable.".into());
        }
    }
    history::record(s, "Load MIDI routing preset", Snap::Several(undo));
    for (r, _, v) in note_edits {
        s.project.channels[r].misc.note_destination = v;
    }
    for (r, (port, ch)) in synth_edits {
        crate::hardware_synth::restore_assignment(&mut s.project.channels[r], port, ch);
    }
    for (k, _, v) in edits {
        crate::plugin_midi::put(&mut s.project, k, v);
    }
    s.project.midi_links = links;
    s.piano.dirty = true;
    app.sync_midi_links();
    app.sync_live();
    Ok(())
}
