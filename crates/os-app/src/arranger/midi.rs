// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Standard MIDI phrases for the independent player workspaces.
use super::*;
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::LazyLock;

const DATA: &[u8] = include_bytes!("../../assets/arranger-midi.zip");
const LIMIT: u64 = 4 * 1024 * 1024;

struct Phrase {
    name: String,
    search: String,
}

fn archive() -> Result<zip::ZipArchive<Cursor<&'static [u8]>>, String> {
    zip::ZipArchive::new(Cursor::new(DATA)).map_err(|error| error.to_string())
}

static PHRASES: LazyLock<[Vec<Phrase>; 3]> = LazyLock::new(|| {
    let mut groups: [Vec<Phrase>; 3] = Default::default();
    if let Ok(archive) = archive() {
        for path in archive.file_names().flatten() {
            if let Some((folder, name)) = path.split_once('/')
                && let Some(name) = name.strip_suffix(".mid")
                && let Some(role) = ["Drums", "Bass", "Keys"].iter().position(|&group| group == folder)
            {
                groups[role].push(Phrase {
                    name: name.to_owned(),
                    search: name.to_ascii_lowercase(),
                });
            }
        }
        for group in &mut groups {
            group.sort_by(|a, b| a.name.cmp(&b.name));
        }
    }
    groups
});

pub(super) fn choices(role: usize, query: &str) -> impl Iterator<Item = (usize, &'static str)> {
    let query = query.to_ascii_lowercase().replace('/', "-");
    PHRASES[role.min(2)]
        .iter()
        .enumerate()
        .filter(move |(_, phrase)| query.split_whitespace().all(|word| phrase.search.contains(word)))
        .map(|(index, phrase)| (index, phrase.name.as_str()))
}

pub(super) fn bundled(role: usize, index: usize) -> Result<(String, Vec<u8>), String> {
    let role = role.min(2);
    let phrase = PHRASES[role].get(index).ok_or("MIDI phrase unavailable")?;
    let name = format!("{}/{}.mid", ["Drums", "Bass", "Keys"][role], phrase.name);
    let mut archive = archive()?;
    let entry = archive.by_name(&name).map_err(|error| error.to_string())?;
    read_midi(entry).map(|data| (phrase.name.clone(), data))
}

fn read_midi(reader: impl Read) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    reader.take(LIMIT + 1).read_to_end(&mut bytes).map_err(|error| error.to_string())?;
    if bytes.len() as u64 > LIMIT {
        return Err("Choose a MIDI phrase smaller than 4 MiB.".into());
    }
    Ok(bytes)
}

pub(super) fn file(path: &Path) -> Result<Vec<u8>, String> {
    read_midi(std::fs::File::open(path).map_err(|error| error.to_string())?)
}

pub(super) fn drum_piece(key: u16) -> u16 {
    match key {
        35 | 36 => 36,
        37..=40 => 38,
        42 | 44 | 54 | 69 | 70 | 82 => 42,
        46 => 46,
        41 | 43 => 41,
        45 | 47 => 45,
        48 | 50 => 48,
        49 | 52 | 55 | 57 => 49,
        51 | 53 | 56 | 59 => 51,
        _ => key,
    }
}

pub(super) fn for_each_drum(mut add: impl FnMut(usize, &'static str, os_smf::Smf)) -> Result<(), String> {
    let mut archive = archive()?;
    for (index, phrase) in PHRASES[0].iter().enumerate() {
        let path = format!("Drums/{}.mid", phrase.name);
        let entry = archive.by_name(&path).map_err(|error| error.to_string())?;
        let data = read_midi(entry)?;
        if let Ok(smf) = os_smf::read(&data) {
            add(index, &phrase.name, smf);
        }
    }
    Ok(())
}

pub(super) fn parse(data: &[u8], ppq: u16, map_drums: bool) -> Result<Pattern, String> {
    let smf = os_smf::read(data).map_err(|error| error.to_string())?;
    let options = crate::midi_file::Options { realign: false, ..Default::default() };
    let imported = crate::midi_file::convert(&smf, &options, ppq);
    let mut pattern = Pattern::default();
    for part in imported.parts {
        pattern.notes.extend(part.notes);
        pattern.controls.extend(part.controls);
    }
    if pattern.notes.is_empty() {
        return Err("This MIDI file has no playable notes.".into());
    }
    if map_drums {
        for note in &mut pattern.notes {
            note.key = drum_piece(note.key);
        }
    }
    pattern.notes.sort_by_key(|note| note.position);
    pattern.controls.sort_by_key(|point| point.position);
    Ok(pattern)
}

pub(super) fn load(app: &mut App, form: &mut Form, name: String, data: &[u8], stock: bool) -> Result<(), String> {
    let role = form.edit_role;
    let pattern = parse(data, app.state.project.ppq, role == 0 && form.cfg.external[0].is_none())?;
    let end = pattern.notes.iter().map(|note| note.position.saturating_add(note.length.max(1)))
        .max().ok_or("This MIDI file has no playable notes.")?;
    let start = form.cfg.ranges(form.bar)[form.section].0;
    let new_end = start.checked_add(end).ok_or("MIDI phrase exceeds the timeline.")?;
    let bars = form.cfg.grid.lines(start, new_end, form.bar).len();
    if !(1..=128).contains(&bars) {
        return Err("Choose a MIDI phrase from 1 to 128 bars.".into());
    }
    app.transport.stop_preview();
    form.preview_from = None;
    form.preview_tick = None;
    form.queued_take = None;
    form.picker = None;
    if let Some(before) = form.draft.take() {
        form.previous = Some((form.cfg.clone(), before));
    }
    if form.cfg.fits_guide() {
        for (section, bars) in form.cfg.bar_counts(form.bar).into_iter().enumerate() {
            form.cfg.sections[section].bars = bars;
        }
    }
    form.cfg.manual_bars = true;
    let first_part = form.cfg.no_parts;
    form.cfg.no_parts = false;
    let locked = form.cfg.locate_locked_chords(form.bar);
    form.cfg.set_section_bars(form.section, bars as u32, form.bar);
    let section = &mut form.cfg.sections[form.section];
    section.repeat_cycle = None;
    if first_part {
        section.name = "Verse".into();
    }
    section.drum_source = None;
    section.direction.follow_harmony = stock && role > 0;
    section.held[role] = Some(pattern);
    section.midi_phrase = Some(name.clone());
    section.direction.keep[role] = true;
    if role==0 {super::drums::midi_source(section);}
    section.mask |= 1 << role;
    form.cfg.detached.retain(|pair| *pair != (form.section, role));
    form.cfg.restore_locked_chords(locked, form.bar, Hit::SetBars(bars as u32), form.section);
    form.bar_index = 0;
    form.reveal_bar();
    form.message = format!("Loaded {name} · Preview or Apply to Playlist");
    if form.worker.is_none() && form.analysis_error.is_none() {
        form.draft = Some(generation(app, form)?);
        form.index_draft();
        form.needs_score = false;
    }
    form.draft_dirty = true;
    super::drafts::save(app, form);
    Ok(())
}
