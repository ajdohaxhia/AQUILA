// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Drafts {
    pub players: [Option<Draft>; PLAYERS],
    pub focus: Option<usize>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Draft {
    pub(super) cfg: Settings,
    held: Vec<Option<Pattern>>,
    normalized: Vec<usize>,
    deleted: Vec<Link>,
    touched: Vec<(usize, performance::CellEdit)>,
    guide: guide::Guide,
    section: usize,
    bar: u32,
    style_genre: usize,
}

pub(super) fn read(project: &Project) -> Drafts {
    project.arrangement().and_then(|a| a.timeline.arranger_drafts.as_deref())
        .and_then(|value| serde_json::from_str::<Drafts>(value).ok())
        .unwrap_or_default()
}

fn encode(drafts: &Drafts) -> Result<Option<String>, String> {
    if drafts.players.iter().all(Option::is_none) { return Ok(None); }
    serde_json::to_string(drafts).map(Some).map_err(|e| e.to_string())
}

pub(super) fn remove(project: &mut Project, role: usize) -> Result<(), String> {
    let mut drafts = read(project);
    drafts.players[role] = None;
    drafts.focus = Some(role);
    if let Some(arr) = project.arrangement_mut() { arr.timeline.arranger_drafts = encode(&drafts)?; }
    Ok(())
}

pub(crate) fn save(app: &mut App, form: &mut Form) {
    if !form.independent || !form.draft_dirty { return; }
    let s = &mut app.state;
    let Some(arr) = s.project.arrangement().filter(|a| a.number == form.origin) else { return };
    if s.project.ppq != form.cfg.ppq { return; }
    let mut drafts = read(&s.project);
    let role = form.edit_role;
    drafts.focus = Some(role);
    drafts.players[role] = Some(Draft {
        cfg: form.cfg.clone(),
        held: form.cfg.sections.iter().map(|part| part.held[role].clone()).collect(),
        normalized: form.cfg.links.iter().enumerate().filter_map(|(i, l)| l.normalize.then_some(i)).collect(),
        deleted: form.deleted.clone(),
        touched: form.touched.clone(),
        guide: form.guide.clone(),
        section: form.section,
        bar: form.bar_index,
        style_genre: form.style_genre,
    });
    match encode(&drafts) {
        Ok(value) => {
            if value != arr.timeline.arranger_drafts {
                let undo = Snap::ScoreArrangement(s.project.arrangements.clone(), s.project.current_arrangement, s.song_mode);
                history::record(s, "Edit ML Arranger draft", undo);
                s.project.arrangement_mut().unwrap().timeline.arranger_drafts = value;
                s.piano.dirty = true;
            }
            form.draft_dirty = false;
        }
        Err(error) => form.message = format!("Could not save the Arranger draft. {error}"),
    }
}

// Keep song transport on the same analysis as the editor. This is derived
// data for an existing draft, not a second user edit or Undo step.
pub(super) fn refresh_guide(state: &mut State, f: &Form) {
    if !timeline::active(f) || f.worker.is_some() || f.analysis_error.is_some()
        || !state.project.arrangement().is_some_and(|a| a.number == f.origin) { return; }
    let mut drafts = read(&state.project);
    let Some(d) = &mut drafts.players[f.edit_role] else { return };
    if d.cfg.chart_only || d.cfg.source != f.cfg.source || d.cfg.clip_guides != f.cfg.clip_guides
        || d.cfg.ppq != f.cfg.ppq { return; }
    d.guide = f.guide.clone();
    d.cfg.key = f.cfg.key;
    d.cfg.progression = f.cfg.progression;
    if let Ok(value) = encode(&drafts) {
        state.project.arrangement_mut().unwrap().timeline.arranger_drafts = value;
    }
}

impl Draft {
    pub(super) fn has_parts(&self) -> bool {
        !self.cfg.no_parts || !self.cfg.links.is_empty() || !self.deleted.is_empty()
    }

    pub(super) fn prepare(&mut self, project: &Project, role: usize) -> bool {
        if !self.cfg.valid() || self.cfg.mask != (1 << role) { return false; }
        for (part, notes) in self.cfg.sections.iter_mut().zip(self.held.drain(..)) {
            part.held[role] = notes;
        }
        for &i in &self.normalized {
            if let Some(link) = self.cfg.links.get_mut(i) { link.normalize = true; }
        }
        if self.cfg.ppq != project.ppq {
            let old = self.cfg.ppq;
            if old != 0 {
                let to = project.ppq.max(1);
                for part in &mut self.cfg.sections {
                    if let Some(p) = &mut part.held[role] {
                        for n in &mut p.notes { n.rescale(old, to); }
                        for c in &mut p.controls { c.rescale(old, to); }
                        p.length = p.length.map(|n| os_model::rescale_tick(n, old, to).max(1));
                    }
                }
                self.guide = Default::default();
            }
        }
        self.cfg.refresh_timebase(project);
        self.section = self.section.min(self.cfg.sections.len() - 1);
        true
    }
}

pub(super) fn restore(state: &State, form: &mut Form, mut draft: Draft) {
    if !draft.prepare(&state.project, form.edit_role) {
        refresh_sources(state, form);
        return;
    }
    form.cfg = draft.cfg;
    form.deleted = draft.deleted;
    form.touched = draft.touched;
    form.section = draft.section;
    form.bar_index = draft.bar;
    form.style_genre = draft.style_genre.min(styles::ALL);
    form.needs_score = !form.cfg.no_parts;
    refresh_sources(state, form);
    if !timeline::available(form) {
        form.guide = draft.guide;
    }
    form.reveal_bar();
}

pub(crate) fn playing(project: &Project) -> bool {
    project.arrangement().and_then(|a| a.timeline.arranger_playback).unwrap_or(true)
}

pub(crate) fn project_for_song(app: &App) -> Project {
    let original: &Project = &app.state.project;
    let mut project = original.clone();
    if !playing(original) {
        if let Some(arr) = project.arrangement_mut() { arr.timeline.arranger_clips.clear(); }
        return project;
    }
    let drafts = read(original);
    for (role, working) in drafts.players.into_iter().enumerate() {
        let Some(mut draft) = working else { continue };
        if !draft.prepare(original, role) { continue; }
        draft.cfg.output[role] = Destination::Internal;
        // Generation works on a copy, so the current Playlist always remains editable.
        let context = Generation {
            capture_drums: false,
            scope: Scope::All,
            cfg: &draft.cfg, edit_role: role, section: draft.section, independent: true,
            updating: read_settings(session_data(original), Some(role)).is_some(),
            guide: &draft.guide, deleted: &draft.deleted, touched: &draft.touched,
            bar: original.bar_ticks().max(1), style_genre: draft.style_genre, sequences: &[],
        };
        if let Ok(generated) = generate(app, project.clone(), &context) {
            project = generated;
        }
    }
    let channels = project.channels.iter().skip(original.channels.len()).map(|c| c.index).collect();
    if let Some(arr) = project.arrangement_mut() { arr.timeline.arranger_playback_channels = channels; }
    project
}
