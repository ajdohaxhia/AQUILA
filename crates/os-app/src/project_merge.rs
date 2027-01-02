// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Selective import into the open project. The source and destination keep separate identities.
mod model;
#[cfg(test)]
mod tests;

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::Arc,
};

use os_model::Project;
use winit::keyboard::{Key, NamedKey};

use crate::{
    app::{Action, App, Drag, State, Win},
    dialog::{Answer, Body, DHit, Kind, Reply, Then, spans},
    filedlg::{FileDlg, Mode},
    project_forms::Form as ProjectForm,
};

pub(crate) const VISIBILITY: &str = "enabled_project_merge";
pub(crate) const LABEL: &str = "Merge project";
pub(crate) const TITLE: &str = "Import from Project";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Category {
    Mixer,
    Channels,
    Patterns,
    Arrangements,
    Automation,
}

impl Category {
    pub(crate) const ALL: [Self; 5] = [
        Self::Mixer,
        Self::Channels,
        Self::Patterns,
        Self::Arrangements,
        Self::Automation,
    ];
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Mixer => "Mixer Channels",
            Self::Channels => "Channel Rack Channels",
            Self::Patterns => "Patterns",
            Self::Arrangements => "Arrangements",
            Self::Automation => "Automations",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Entry {
    pub(crate) id: u16,
    pub(crate) name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Source {
    pub(crate) path: PathBuf,
    pub(crate) project: Project,
    pub(crate) entries: [Vec<Entry>; 5],
}

impl Source {
    fn open(path: PathBuf) -> Result<Self, String> {
        let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
        let file = os_flp::FlpFile::parse(&bytes).map_err(|e| e.to_string())?;
        let (project, _) = os_flp::project::load_for_open(&file).map_err(|e| e.to_string())?;
        let entries = model::entries(&project);
        Ok(Self {
            path,
            project,
            entries,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OptionKey {
    Reuse,
    Append,
    Timing,
    Effects,
    Samples,
    Reveal,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Options {
    pub(crate) routing: bool,
    pub(crate) reuse: bool,
    pub(crate) append: bool,
    pub(crate) timing: bool,
    pub(crate) effects: bool,
    pub(crate) samples: bool,
    pub(crate) reveal: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            routing: true,
            reuse: false,
            append: true,
            timing: false,
            effects: false,
            samples: true,
            reveal: false,
        }
    }
}

impl Options {
    pub(crate) fn value(&self, key: OptionKey) -> bool {
        match key {
            OptionKey::Reuse => self.reuse,
            OptionKey::Append => self.append,
            OptionKey::Timing => self.timing,
            OptionKey::Effects => self.effects,
            OptionKey::Samples => self.samples,
            OptionKey::Reveal => self.reveal,
        }
    }

    fn toggle(&mut self, key: OptionKey) {
        let value = match key {
            OptionKey::Reuse => &mut self.reuse,
            OptionKey::Append => &mut self.append,
            OptionKey::Timing => &mut self.timing,
            OptionKey::Effects => &mut self.effects,
            OptionKey::Samples => &mut self.samples,
            OptionKey::Reveal => &mut self.reveal,
        };
        *value = !*value;
    }
}

type Selection = [BTreeSet<u16>; 5];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Hit {
    Browse,
    Routing,
    Option(OptionKey),
    All(Category, bool),
    Item(Category, u16),
    List(Category, usize),
    Scroll(Category, os_ui::Rect, os_ui::Rect, usize),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Form {
    pub(crate) source: Option<Arc<Source>>,
    pub(crate) selected: Selection,
    pub(crate) included: Selection,
    pub(crate) options: Options,
    pub(crate) scroll: [usize; 5],
    pub(crate) warning: Option<String>,
}

impl Form {
    fn new() -> Self {
        Self {
            source: None,
            selected: Default::default(),
            included: Default::default(),
            options: Options::default(),
            scroll: [0; 5],
            warning: None,
        }
    }

    fn refresh(&mut self) {
        if let Some(source) = &self.source {
            self.included = model::dependencies(&source.project, &self.selected, &self.options);
        }
    }

    pub(crate) fn ready(&self) -> bool {
        self.source.is_some() && self.included.iter().any(|items| !items.is_empty())
    }
}

fn top(app: &mut App) -> Option<&mut Form> {
    match &mut app.state.dialogs.last_mut()?.body {
        Body::Project(ProjectForm::Merge(form)) => Some(form),
        _ => None,
    }
}

fn blocked(app: &App) -> Option<&'static str> {
    if app.state.collaborating || app.collaboration.active() {
        Some("Project merge is available in local projects. Leave the collaboration session first.")
    } else if app.audio_rec.is_some() || !app.state.mixer.recording.live.is_empty() {
        Some("Stop recording before merging a project.")
    } else {
        None
    }
}

pub(crate) fn open(app: &mut App) {
    if !crate::workspace_visibility::shown(VISIBILITY) {
        return;
    }
    if let Some(message) = blocked(app) {
        app.tell(Kind::Info, TITLE, spans(&[message]));
        return;
    }
    app.show_form(Body::Project(ProjectForm::Merge(Box::new(Form::new()))));
}

pub(crate) fn file_chosen(app: &mut App, path: PathBuf) {
    let result = Source::open(path);
    let Some(form) = top(app) else { return };
    match result {
        Ok(source) => {
            form.selected = std::array::from_fn(|i| {
                source.entries[i]
                    .iter()
                    .filter(|item| i != Category::Mixer as usize || item.id != 0)
                    .map(|item| item.id)
                    .collect()
            });
            form.source = Some(Arc::new(source));
            form.scroll = [0; 5];
            form.warning = None;
            form.refresh();
        }
        Err(error) => {
            form.warning = Some(format!("Could not read the source project. {error}"));
        }
    }
    app.invalidate();
}

pub(crate) fn click(app: &mut App, hit: Hit) {
    if hit == Hit::Browse {
        app.file_dialog(
            FileDlg::new(
                Mode::Open,
                "Choose source project",
                "merge-project",
                Then::MergeProject,
            )
            .filter("AQUILA, ML Studio and FL Studio projects", &[crate::project_files::EXT, crate::project_files::LEMON_EXT, crate::project_files::MLS_EXT, "mlp", "flp"]),
        );
        return;
    }
    if let Hit::Scroll(category, rail, thumb, max) = hit {
        let grab = if thumb.contains(app.mouse.0, app.mouse.1) {
            app.mouse.1 - thumb.y
        } else {
            thumb.h / 2.
        };
        let travel = (rail.h - thumb.h).max(1.);
        let start = rail.y + grab;
        app.drag = Some(Drag::MergeScroll {
            category,
            start,
            travel,
            max,
        });
        scroll_to(app, category, start, travel, max, app.mouse.1);
        return;
    }
    let Some(form) = top(app) else { return };
    form.warning = None;
    match hit {
        Hit::All(category, on) => {
            let i = category as usize;
            form.selected[i].clear();
            if on && let Some(source) = &form.source {
                form.selected[i].extend(source.entries[i].iter().map(|item| item.id));
            }
        }
        Hit::Item(category, id) => {
            let items = &mut form.selected[category as usize];
            if !items.remove(&id) {
                items.insert(id);
            }
        }
        Hit::Routing => form.options.routing = !form.options.routing,
        Hit::Option(key) => form.options.toggle(key),
        Hit::Scroll(..) | Hit::List(..) | Hit::Browse => return,
    }
    form.refresh();
    app.invalidate();
}

pub(crate) fn scroll_to(
    app: &mut App,
    category: Category,
    start: f32,
    travel: f32,
    max: usize,
    y: f32,
) {
    let offset = (((y - start) / travel).clamp(0., 1.) * max as f32).round() as usize;
    if let Some(form) = top(app)
        && form.scroll[category as usize] != offset
    {
        form.scroll[category as usize] = offset;
        app.invalidate();
    }
}

pub(crate) fn wheel(app: &mut App, dy: f32) -> bool {
    if top(app).is_none() {
        return false;
    }
    let target = app.hits.iter().rev().find_map(|hit| {
        if hit.rect.contains(app.mouse.0, app.mouse.1)
            && let Action::Dlg(DHit::Form(crate::project_forms::FHit::Merge(Hit::List(
                category,
                max,
            )))) = hit.action
        {
            return Some((category, max));
        }
        None
    });
    if let Some((category, max)) = target
        && dy != 0.
    {
        let form = top(app).expect("merge form is open");
        let offset = &mut form.scroll[category as usize];
        *offset = offset
            .saturating_add_signed(if dy > 0. { -3 } else { 3 })
            .min(max);
        app.invalidate();
    }
    true
}

pub(crate) fn key(app: &mut App, key: &Key) -> Option<Reply> {
    match key {
        Key::Named(NamedKey::Escape) => Some(Reply::Button(Answer::Cancel)),
        Key::Named(NamedKey::Enter) if top(app).is_some_and(|f| f.ready()) => {
            Some(Reply::Button(Answer::Ok))
        }
        _ => None,
    }
}

pub(crate) fn accept(app: &mut App, mut form: Form, reply: Reply) {
    if reply != Reply::Button(Answer::Ok) || !form.ready() {
        return;
    }
    let result = (|| {
        let source = form.source.as_ref().expect("ready form has source");
        let summary = take_in(app, source, &form.included, &form.options, "Merge project", |_| {})?;
        if form.options.reveal && !form.included[Category::Arrangements as usize].is_empty() {
            app.state.raise(Win::Playlist);
        }
        app.say(summary);
        Ok::<(), String>(())
    })();
    if let Err(message) = result {
        form.warning = Some(message);
        app.show_form(Body::Project(ProjectForm::Merge(Box::new(form))));
    }
    app.invalidate();
}

/// What was chosen of `source` comes into the open project, and `more` is done to it then: one step to undo, called `step`.
fn take_in(
    app: &mut App,
    source: &Source,
    items: &Selection,
    options: &Options,
    step: &'static str,
    more: impl FnOnce(&mut Project),
) -> Result<String, String> {
    if let Some(message) = blocked(app) {
        return Err(message.into());
    }
    app.mixer_tick();
    let prepared = model::prepare(&app.state, source, items, options)?;
    let current = whole(app)?;
    let (mut project, summary) = model::merge(&app.state, current.clone(), source, prepared, options)?;
    more(&mut project);
    let tempo = if options.timing { project.tempo.unwrap_or(app.state.tempo) } else { app.state.tempo };
    put(app, current, project, tempo, step);
    Ok(summary)
}

/// The open project with what its plug-ins are set to now, as a file of it would have it.
pub(crate) fn whole(app: &mut App) -> Result<Project, String> {
    app.mixer_tick();
    app.store_builtin_states();
    let mut current = app.state.project.clone();
    crate::project_plugins::store_hosted(&mut current, &app.plugins)?;
    Ok(current)
}

fn put(app: &mut App, before: Project, after: Project, tempo: f64, step: &'static str) {
    let before = Snapshot { project: before, tempo: app.state.tempo };
    crate::history::record(&mut app.state, step, crate::history::Snap::ProjectMerge(Box::new(before)));
    app.transport.stop();
    Snapshot { project: after, tempo }.put(&mut app.state);
    crate::history::settle(&mut app.state);
    crate::data_folder::reread(&app.state);
}

/// `after` takes the place of the open project, which is `before` (see `whole`): one step to undo, called `step`.
pub(crate) fn replace(app: &mut App, before: Project, after: Project, step: &'static str) -> Result<(), String> {
    if let Some(message) = blocked(app) { return Err(message.into()); }
    let tempo = app.state.tempo;
    put(app, before, after, tempo, step);
    Ok(())
}

/// A track of another version of the song (`from`, the file at `path`) comes into the open one, with its instruments, notes,
/// samples and effects, called `name` and on a row of its own; the one of `today` is silent from then on. One step to undo.
pub(crate) fn bring_track(app: &mut App, from: &Project, path: PathBuf, row: u16, name: &str, today: Option<u16>) -> Result<u16, String> {
    let mut project = from.clone();
    let number = project.arrangement().ok_or("This version has no such track.")?.number;
    project.arrangements.retain(|a| a.number == number);
    project.instrument_lanes.clear();
    let arr = project.arrangements.first_mut().ok_or("This version has no such track.")?;
    let mut track = arr.tracks.get(usize::from(row)).cloned().unwrap_or_else(|| os_model::PlaylistTrack::new(1));
    (track.number, track.name, track.enabled) = (1, Some(name.to_owned()), true);
    (track.grouped, track.collapsed, track.folder, track.attached_mixer, track.comp) = (false, false, false, None, None);
    let mut clips = std::mem::take(&mut arr.clips);
    clips.retain(|c| c.track == row);
    for c in &mut clips { c.track = 0; }
    *arr = os_model::Arrangement { number, name: arr.name.clone(), clips, tracks: vec![track], ..Default::default() };
    let source = Source { entries: model::entries(&project), path, project };
    let options = Options { effects: true, samples: false, ..Options::default() };
    let mut wanted = Selection::default();
    wanted[Category::Arrangements as usize].insert(number);
    let items = model::dependencies(&source.project, &wanted, &options);
    let mut there = None;
    take_in(app, &source, &items, &options, "Bring a track back", |project| {
        let current = project.current_arrangement;
        let Some(arr) = project.arrangements.iter_mut().find(|a| current.is_none_or(|n| a.number == n)) else { return };
        there = arr.tracks.iter().rposition(|t| t.name.as_deref() == Some(name)).map(|k| k as u16);
        if let Some(t) = today.and_then(|t| arr.tracks.get_mut(usize::from(t))) { t.enabled = false; }
    })?;
    let there = there.ok_or("This version has no such track.")?;
    app.state.raise(Win::Playlist);
    Ok(there)
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Snapshot {
    project: Project,
    tempo: f64,
}

impl Snapshot {
    pub(crate) fn now(s: &State) -> Self {
        Self {
            project: s.project.clone(),
            tempo: s.tempo,
        }
    }

    pub(crate) fn rescale(&mut self, ppq: u16) {
        self.project.set_ppq(ppq);
    }

    pub(crate) fn put(self, s: &mut State) {
        for track in &s.session.project.mixer {
            let next = self.project.mixer.iter().find(|m| m.index == track.index);
            for (slot, plugin) in track.slots.iter().enumerate() {
                if plugin.is_some() && next.is_none_or(|m| m.slots[slot].is_none()) {
                    s.mixer.pending.push(crate::mixer::FxReq::Delete {
                        track: track.index,
                        slot: slot as u8,
                    });
                }
            }
        }
        let arrangement_changed = s.project.current_arrangement != self.project.current_arrangement;
        *s.project = self.project;
        s.tempo = self.tempo;
        s.selected_channel = s
            .selected_channel
            .min(s.project.channels.len().saturating_sub(1));
        let rows = s.project.channels.len();
        s.rack.sel.retain(|&row| row < rows);
        if s.project.pattern(s.pattern).is_none() {
            s.pattern = s.project.current_pattern.unwrap_or(1);
        }
        let count = crate::playlist::clips(s).len();
        s.playlist.sel.retain(|&i| i < count);
        if arrangement_changed {
            s.playlist.sel.clear();
            s.playlist_scroll = (0., 0.);
            s.playlist.folder_motion.clear();
            s.playlist.header_selection.clear();
            s.playlist.header_anchor = None;
            s.playlist.hover_clip = None;
            s.playlist.hover_handle = None;
            s.playlist.automation_views.clear();
            s.playlist.automation_owners.clear();
        }
        s.playlist.picker_ui.selected.clear();
        s.playlist_motion.borrow_mut().clear();
        crate::rack::from_model(s);
        crate::attached_mixer::clear(s);
        s.piano.clear_notes_selection();
        s.piano.dirty = true;
    }
}

pub(crate) fn basename(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}
