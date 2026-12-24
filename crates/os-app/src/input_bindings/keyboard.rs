// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Action-first shortcut browser. Changes use the regular Controls profile store.
use std::{cell::RefCell, collections::HashSet, rc::Rc};

use super::{
    binding_id, bindings, effective_binding, extra_catalog, is_pointer, key_name, matching_scope,
    menu_catalog, modifiers, page_size, pick, popup, remember, Binding, CONTEXTS, STORE,
};
use crate::{app::{Action, App, State}, playlist::{Cmd, PItem}};
use winit::keyboard::{Key, NamedKey};

const LEGACY: &str = "keyboard.command:";
pub(super) const RECORD: &str = "keyboard.record";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Section {
    #[default]
    All,
    Recording,
    File,
    Edit,
    View,
    Piano,
    Playlist,
    Mixer,
    Rack,
    Browser,
    Other,
    Custom,
}

impl Section {
    const ALL: [Self; 12] = [
        Self::All, Self::Recording, Self::File, Self::Edit, Self::View, Self::Piano,
        Self::Playlist, Self::Mixer, Self::Rack, Self::Browser, Self::Other, Self::Custom,
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::All => "All sections",
            Self::Recording => "Recording & transport",
            Self::File => "Files & project",
            Self::Edit => "Editing & patterns",
            Self::View => "Views & windows",
            Self::Piano => "Piano Roll",
            Self::Playlist => "Playlist",
            Self::Mixer => "Mixer",
            Self::Rack => "Channel Rack",
            Self::Browser => "Browser",
            Self::Other => "Other commands",
            Self::Custom => "Custom bindings",
        }
    }

    fn from_action(scope: usize, path: &str) -> Self {
        match scope {
            1 => Self::Piano,
            2 => Self::Playlist,
            3 => Self::Mixer,
            4 => Self::Rack,
            5 => Self::Browser,
            _ if path.starts_with("OPTIONS/Recording / transport/") || path.starts_with("TOOLS/Recording/") => Self::Recording,
            _ if path.starts_with("FILE/") => Self::File,
            _ if path.starts_with("EDIT/") || path.starts_with("PATTERNS/") => Self::Edit,
            _ if path.starts_with("VIEW/") => Self::View,
            _ => Self::Other,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Chord {
    key: String,
    mods: u8,
}

impl Chord {
    fn parse(text: &str) -> Option<Self> {
        let control = text.trim().replace("Ctrl / Cmd", "Ctrl").replace("Alt / Option", "Alt");
        let mut mods = 0;
        let mut rest = control.as_str();
        while let Some((modifier, tail)) = rest.split_once('+') {
            let bit = match modifier.trim().to_ascii_lowercase().as_str() {
                "ctrl" | "cmd" | "command" => 1,
                "alt" | "option" => 2,
                "shift" => 4,
                _ => break,
            };
            mods |= bit;
            rest = tail;
        }
        let name = match rest.trim().to_ascii_lowercase().as_str() {
            "del" | "delete" => "Delete",
            "esc" | "escape" => "Escape",
            "return" | "enter" => "Enter",
            "space" | "spacebar" => "Space",
            "tab" => "Tab",
            "backspace" => "Backspace",
            "page up" | "pageup" | "pgup" => "PageUp",
            "page down" | "pagedown" | "pgdn" => "PageDown",
            "up" | "arrowup" | "↑" => "ArrowUp",
            "down" | "arrowdown" | "↓" => "ArrowDown",
            "left" | "arrowleft" | "←" => "ArrowLeft",
            "right" | "arrowright" | "→" => "ArrowRight",
            "home" => "Home",
            "end" => "End",
            "insert" | "ins" => "Insert",
            _ if rest.trim().chars().count() == 1 => return Some(Self { key: rest.trim().to_uppercase(), mods }),
            _ if rest.starts_with('F') && rest[1..].parse::<u8>().is_ok_and(|n| (1..=35).contains(&n)) => rest,
            _ => return None,
        };
        Some(Self { key: name.to_owned(), mods })
    }

    fn from_binding(binding: &Binding) -> Option<Self> {
        let key = binding.event.strip_prefix("Key ")?;
        if key.is_empty() { return None; }
        Some(Self { key: key.to_owned(), mods: binding.modifiers })
    }

    pub(super) fn label(&self) -> String {
        let key = match self.key.as_str() {
            "PageUp" => "Page Up", "PageDown" => "Page Down",
            "ArrowUp" => "↑", "ArrowDown" => "↓", "ArrowLeft" => "←", "ArrowRight" => "→",
            key => key,
        };
        format!("{}{}{}{key}",
            if self.mods & 1 == 0 { "" } else if cfg!(target_os = "macos") { "Cmd+" } else { "Ctrl+" },
            if self.mods & 2 == 0 { "" } else { "Alt+" },
            if self.mods & 4 == 0 { "" } else { "Shift+" })
    }

    fn event(&self) -> String {
        format!("Key {}", self.key)
    }

    fn matches(&self, binding: &Binding) -> bool {
        binding.modifiers == self.mods && binding.event.strip_prefix("Key ") == Some(self.key.as_str())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Action { scope: usize, id: String },
    Bound { scope: usize, chord: Chord },
}

impl Target {
    pub(super) fn scope(&self) -> usize {
        match self {
            Self::Action { scope, .. } | Self::Bound { scope, .. } => *scope,
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct Row {
    pub label: String,
    pub path: String,
    pub section: Section,
    pub target: Target,
    pub native: Option<Chord>,
    pub custom: Vec<Chord>,
    pub overridden: bool,
}

impl Row {
    fn action(scope: usize, id: String, section: Section, key: Option<Chord>) -> Self {
        let label = id.rsplit('/').next().unwrap_or(&id).trim().to_owned();
        let path = id.rsplit_once('/').map_or_else(
            || section.label().to_owned(), |(prefix, _)| prefix.replace("/", " › "));
        Self { label, path, section, target: Target::Action { scope, id }, native: key,
            custom: Vec::new(), overridden: false }
    }

    pub(super) fn keys(&self) -> String {
        let keys = self.native.iter().map(|chord| {
            let label = chord.label();
            if self.overridden { format!("{label} (overridden)") } else { label }
        }).chain(self.custom.iter().map(Chord::label)).collect::<Vec<_>>();
        if keys.is_empty() { "Unassigned".to_owned() } else { keys.join("  ·  ") }
    }

    fn assigned(&self) -> bool {
        self.native.is_some() && !self.overridden || !self.custom.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    Sections,
    Section(Section),
    Assigned,
    Capture(Target),
    Cancel,
    Confirm,
    Remove(Target),
    Page(i32),
    Scroll(i32),
}

#[derive(Debug)]
pub(super) struct Pending {
    pub target: Target,
    pub chord: Chord,
    pub conflicts: Vec<String>,
    previous: Rc<Vec<Binding>>,
}

#[derive(Debug, Default)]
pub(super) struct Editor {
    pub section: Section,
    pub assigned_only: bool,
    pub capturing: Option<Target>,
    pub pending: Option<Pending>,
    cached: RefCell<Option<(Rc<Vec<Binding>>, Vec<Row>)>>,
}

impl Editor {
    pub(super) fn cancel(&mut self) {
        self.capturing = None;
        self.pending = None;
        self.cached.get_mut().take();
    }
}

pub(super) fn scope_label(scope: usize) -> &'static str {
    if scope == 0 { "Everywhere" } else { CONTEXTS[scope] }
}

fn base_rows(s: &State, all: &[Binding]) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut registered = HashSet::new();
    let commands = crate::shortcuts::COMMANDS;
    for scope in 0..=5 {
        for (path, key, cmd) in menu_catalog(s, scope, true) {
            // Generated recent-project and pattern slot commands are tied to the current project.
            if path.contains("/Recent projects/") || path.contains("/Select pattern/")
                || matches!(cmd, Cmd::Piano(crate::piano_tools::NCmd::Transfer(..) | crate::piano_tools::NCmd::SessionPart(..))) { continue; }
            if !registered.insert((scope, path.clone())) { continue; }
            let native = Chord::parse(&key);
            // The core command table reads the profile's actual key. The menu
            // advertises some of those defaults in addition to that table.
            if scope == 0 && matches!(cmd, Cmd::MainMenu(..)) && native.is_some()
                && commands.iter().any(|(_, _, default)| Chord::parse(default) == native)
            {
                continue;
            }
            rows.push(Row::action(scope, path.clone(), Section::from_action(scope, &path), native));
        }
        for (id, label, _) in extra_catalog(scope, all) {
            if id == "ignore" || id.starts_with("binding:") || is_pointer(&id)
                || !registered.insert((scope, id.clone()))
                || scope != 0 && rows.iter().any(|row| row.target == (Target::Action { scope: 0, id: id.clone() })) { continue; }
            let mut row = Row::action(scope, id, Section::from_action(scope, &label), None);
            row.label = label;
            rows.push(row);
        }
    }
    for (id, label, default) in commands {
        let section = match *id {
            "play" | "pause" | "metronome" | "typing" => Section::Recording,
            "save" | "save_as" | "open" => Section::File,
            "undo" | "redo" => Section::Edit,
            _ => Section::View,
        };
        let mut row = Row::action(0, format!("{LEGACY}{id}"), section,
            Chord::parse(&crate::shortcuts::command_binding(id, default)));
        row.label = (*label).into();
        rows.push(row);
    }
    let mut record = Row::action(0, RECORD.into(), Section::Recording, Chord::parse("R"));
    record.label = "Record".into();
    rows.push(record);
    rows
}

fn rows(s: &State, all: &[Binding]) -> Vec<Row> {
    let mut rows = base_rows(s, all);
    for row in &mut rows {
        let Target::Action { scope, id } = &row.target else { continue };
        row.custom = all.iter().filter(|binding| binding.context == *scope && binding.actions == [id.clone()])
            .filter_map(Chord::from_binding).collect();
        if let Some(chord) = &row.native {
            row.overridden = effective_binding(all, *scope, &chord.event(), chord.mods)
                .is_some_and(|binding| binding.actions != [id.clone()]);
        }
    }
    for binding in all {
        let Some(chord) = Chord::from_binding(binding) else { continue };
        let scope = binding.context;
        rows.push(Row {
            label: binding_name(binding, all),
            path: scope_label(scope).into(),
            section: Section::Custom,
            target: Target::Bound { scope, chord: chord.clone() },
            native: None,
            custom: vec![chord],
            overridden: false,
        });
    }
    rows.sort_by(|a, b| b.assigned().cmp(&a.assigned()).then(a.section.cmp(&b.section))
        .then_with(|| a.label.to_lowercase().cmp(&b.label.to_lowercase())));
    rows
}

pub(super) fn label_for_id(id: &str) -> Option<String> {
    id.strip_prefix(LEGACY).and_then(|id| crate::shortcuts::COMMANDS.iter()
        .find(|(command, _, _)| *command == id).map(|(_, label, _)| (*label).to_owned()))
        .or_else(|| if id == RECORD { Some("Record".into()) } else { None })
}

fn binding_name(binding: &Binding, all: &[Binding]) -> String {
    if !binding.name.is_empty() { return binding.name.clone(); }
    let id = &binding.actions[0];
    let label = label_for_id(id)
        .unwrap_or_else(|| super::editor_ui::title(id, all, None)
            .rsplit('/').next().unwrap_or(id).to_owned());
    if binding.actions.len() == 1 { label } else { format!("{label} + {} more", binding.actions.len() - 1) }
}

pub(super) fn filtered(s: &State) -> Vec<Row> {
    let editor = &s.settings.input_editor;
    let query = editor.search.text.to_lowercase().replace("cmd+", "ctrl+");
    let all = bindings();
    let mut cached = editor.shortcuts.cached.borrow_mut();
    if cached.as_ref().is_none_or(|(previous, _)| !Rc::ptr_eq(previous, &all)) {
        *cached = Some((all.clone(), rows(s, &all)));
    }
    cached.as_ref().expect("populated shortcut catalog").1.iter().filter(|row| {
        if row.section != editor.shortcuts.section && editor.shortcuts.section != Section::All { return false; }
        if editor.shortcuts.assigned_only && !row.assigned() { return false; }
        if query.is_empty() { return true; }
        let text = format!("{} {} {} {}", row.label, row.path, scope_label(row.target.scope()), row.keys())
            .to_lowercase().replace("cmd+", "ctrl+");
        query.split_whitespace().all(|term| text.contains(term))
    }).cloned().collect()
}

pub(super) fn assigned_conflicts(s: &State, scope: usize, key: &str, mods: u8, id: &str) -> Vec<String> {
    if key.is_empty() { return Vec::new(); }
    let target = Target::Action { scope, id: id.into() };
    conflicts(s, &bindings(), &target, &Chord { key: key.into(), mods })
}

pub(super) fn target_label(s: &State, target: &Target) -> String {
    let all = bindings();
    match target {
        Target::Bound { scope, chord } => all.iter().find(|binding| binding.context == *scope && chord.matches(binding))
            .map_or_else(|| chord.label(), |binding| binding_name(binding, &all)),
        Target::Action { .. } => base_rows(s, &all).into_iter().find(|row| &row.target == target)
            .map_or_else(|| "Shortcut".into(), |row| row.label),
    }
}

fn overlaps(a: usize, b: usize) -> bool {
    matching_scope(a, b) || matching_scope(b, a)
}

fn conflicts(s: &State, all: &[Binding], target: &Target, chord: &Chord) -> Vec<String> {
    let scope = target.scope();
    let source = match target {
        Target::Action { id, .. } => Some(id.as_str()),
        _ => None,
    };
    let mut found = Vec::new();
    for binding in all {
        if !chord.matches(binding) || !overlaps(scope, binding.context) { continue; }
        if matches!(target, Target::Bound { scope, chord: old } if binding.context == *scope && old.matches(binding))
            || source.is_some_and(|id| binding.context == scope && binding.actions == [id])
        { continue; }
        found.push(format!("{} · {}", binding_name(binding, all), scope_label(binding.context)));
    }
    for row in base_rows(s, all) {
        let Target::Action { scope: existing, .. } = &row.target else { continue; };
        if &row.target != target && overlaps(scope, *existing) && row.native.as_ref() == Some(chord)
            && effective_binding(all, *existing, &chord.event(), chord.mods).is_none()
        {
            found.push(format!("{} · {}", row.label, scope_label(*existing)));
        }
    }
    found.sort_unstable();
    found.dedup();
    found
}

fn used_by_sequence(all: &[Binding], binding: &Binding) -> bool {
    let id = binding_id(binding);
    all.iter().any(|other| other.actions.contains(&id))
}

fn save(app: &mut App, all: &[Binding], message: &str) {
    let editor = &mut app.state.settings.input_editor;
    remember(editor);
    crate::prefs::set_text(STORE, &serde_json::to_string(all).expect("serializable Controls bindings"));
    editor.notice = message.into();
    app.invalidate();
}

fn apply(app: &mut App, target: Target, chord: Chord) {
    let scope = target.scope();
    let current = bindings();
    let mut next = current.as_ref().clone();
    let mut moved_from = None;
    let mut binding = match target {
        Target::Action { id, .. } => Binding {
            context: scope, event: chord.event(), modifiers: chord.mods, actions: vec![id],
            name: String::new(), pinned: false,
        },
        Target::Bound { chord: old, .. } => {
            let Some(index) = next.iter().position(|binding| binding.context == scope && old.matches(binding)) else {
                app.state.settings.input_editor.notice = "That binding changed. Select it again.".into();
                return;
            };
            let old = next.remove(index);
            moved_from = Some(binding_id(&old));
            old
        }
    };
    if next.iter().any(|old| chord.matches(old) && matching_scope(old.context, scope) && used_by_sequence(&current, old)) {
        app.state.settings.input_editor.notice = "That key runs a saved action used by another sequence. Move that binding first.".into();
        return;
    }
    next.retain(|old| !(chord.matches(old) && matching_scope(old.context, scope)));
    if next.len() >= 2048 {
        app.state.settings.input_editor.notice = "The profile already has 2,048 bindings.".into();
        return;
    }
    binding.event = chord.event();
    binding.modifiers = chord.mods;
    if let Some(old) = moved_from {
        let new = binding_id(&binding);
        for id in next.iter_mut().flat_map(|binding| &mut binding.actions) {
            if *id == old { id.clone_from(&new); }
        }
    }
    next.push(binding);
    save(app, &next, "Shortcut saved.");
}

pub(super) fn capture(app: &mut App, key: &Key, ctrl: bool, alt: bool) -> bool {
    let editor = &mut app.state.settings.input_editor;
    if editor.shortcuts.pending.is_some() {
        match key {
            Key::Named(NamedKey::Escape) => edit(app, Edit::Cancel),
            _ => {}
        }
        return true;
    }
    let Some(target) = editor.shortcuts.capturing.clone() else { return false; };
    if matches!(key, Key::Named(NamedKey::Escape)) {
        edit(app, Edit::Cancel);
        return true;
    }
    let Some(key) = key_name(key) else { return true; };
    let chord = Chord { key, mods: modifiers(ctrl, alt, app.shift) };
    if chord.key == "F4" && alt || chord.key == "Tab" && alt {
        editor.notice = "That shortcut belongs to the operating system. Try another one.".into();
        app.invalidate();
        return true;
    }
    editor.shortcuts.capturing = None;
    let previous = bindings();
    let unchanged = match &target {
        Target::Bound { chord: current, .. } => current == &chord,
        Target::Action { scope, id } => previous.iter().any(|binding| {
            binding.context == *scope && chord.matches(binding) && binding.actions == [id.clone()]
        }),
    };
    if unchanged {
        editor.notice = "That shortcut is already assigned.".into();
        app.invalidate();
        return true;
    }
    let conflicts = conflicts(&app.state, &previous, &target, &chord);
    if conflicts.is_empty() {
        apply(app, target, chord);
    } else {
        app.state.settings.input_editor.shortcuts.pending = Some(Pending { target, chord, conflicts, previous });
    }
    app.invalidate();
    true
}

pub(super) fn edit(app: &mut App, action: Edit) {
    if app.state.settings.input_editor.panel != super::Panel::Shortcuts
        || !crate::workspace_visibility::shown(super::SHORTCUT_BROWSER_VISIBILITY)
    { return; }
    match action {
        Edit::Sections => popup(app, Section::ALL.iter().map(|&section| {
            pick(section.label(), super::Edit::Shortcut(Edit::Section(section)))
        }).collect::<Vec<PItem>>()),
        Edit::Section(section) => {
            let editor = &mut app.state.settings.input_editor;
            editor.shortcuts.section = section;
            editor.page = 0;
        }
        Edit::Assigned => {
            let editor = &mut app.state.settings.input_editor;
            editor.shortcuts.assigned_only ^= true;
            editor.page = 0;
        }
        Edit::Capture(target) => {
            let editor = &mut app.state.settings.input_editor;
            editor.searching = false;
            editor.shortcuts.pending = None;
            editor.shortcuts.capturing = Some(target);
            editor.notice.clear();
        }
        Edit::Cancel => app.state.settings.input_editor.shortcuts.cancel(),
        Edit::Confirm => {
            if let Some(pending) = app.state.settings.input_editor.shortcuts.pending.take() {
                if Rc::ptr_eq(&pending.previous, &bindings()) {
                    apply(app, pending.target, pending.chord);
                } else {
                    app.state.settings.input_editor.notice = "The profile changed. Capture the shortcut again.".into();
                }
            }
        }
        Edit::Remove(Target::Bound { scope, chord }) => {
            let mut all = bindings().as_ref().clone();
            if let Some(index) = all.iter().position(|binding| binding.context == scope && chord.matches(binding)) {
                if used_by_sequence(&all, &all[index]) {
                    app.state.settings.input_editor.notice = "Another sequence uses this binding.".into();
                } else {
                    all.remove(index);
                    save(app, &all, "Shortcut removed.");
                }
            }
        }
        Edit::Remove(_) => {}
        Edit::Page(direction) | Edit::Scroll(direction) => {
            let rows = page_size(&app.state);
            let max = filtered(&app.state).len().saturating_sub(rows);
            let step = if matches!(action, Edit::Page(_)) { rows as i32 } else { 1 };
            let page = &mut app.state.settings.input_editor.page;
            *page = (*page as i32 + direction * step).clamp(0, max as i32) as usize;
        }
    }
    app.invalidate();
}

pub(super) fn run_command(app: &mut App, id: &str) -> bool {
    if id == RECORD {
        app.act(Action::Record);
        return true;
    }
    let Some(id) = id.strip_prefix(LEGACY) else { return false; };
    let Some(index) = crate::shortcuts::COMMANDS.iter().position(|(command, _, _)| *command == id) else {
        return false;
    };
    crate::shortcuts::run_command(app, index);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::Win, input_bindings::Panel, record::Opt, views::settings::CONTROLS};

    fn blend(s: &State) -> Target {
        base_rows(s, &[]).into_iter().find(|row| row.label == "Blend recorded notes")
            .expect("recording command in the live catalog").target
    }

    #[test]
    fn browse_search_bind_and_dispatch_recording_command() {
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        app.open_settings(CONTROLS);
        assert_eq!(app.state.settings.input_editor.panel, Panel::Shortcuts);
        let editor = &mut app.state.settings.input_editor;
        editor.search.set("blend ctrl+b");
        let rows = filtered(&app.state);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].section, Section::Recording);
        assert_eq!(rows[0].native, Chord::parse("Ctrl+B"));
        let target = rows[0].target.clone();
        edit(&mut app, Edit::Capture(target));
        app.shift = true;
        app.key(&Key::Character("b".into()), true, true);
        assert!(app.state.settings.input_editor.shortcuts.pending.is_none());
        assert_eq!(bindings().len(), 1);
        app.state.settings.open = false;
        app.state.z = vec![Win::PianoRoll];
        let previous = Opt::Blend.on();
        app.key(&Key::Character("b".into()), true, true);
        assert_eq!(Opt::Blend.on(), !previous);
    }

    #[test]
    fn conflict_review_cancels_or_replaces_and_undo_restores_the_profile() {
        let mut app = App::new(None);
        app.open_settings(CONTROLS);
        let target = blend(&app.state);
        let key = Key::Named(NamedKey::F6);
        edit(&mut app, Edit::Capture(target.clone()));
        app.key(&key, false, false);
        let pending = app.state.settings.input_editor.shortcuts.pending.as_ref().unwrap();
        assert!(pending.conflicts.iter().any(|entry| entry.contains("Channel rack")));
        assert!(bindings().is_empty());
        app.key(&Key::Named(NamedKey::Escape), false, false);
        assert!(bindings().is_empty());
        edit(&mut app, Edit::Capture(target));
        app.key(&key, false, false);
        edit(&mut app, Edit::Confirm);
        assert_eq!(bindings().len(), 1);
        super::super::edit(&mut app, super::super::Edit::Undo);
        assert!(bindings().is_empty());
    }

    #[test]
    fn sibling_editor_keys_do_not_conflict_and_global_conflicts_name_both() {
        let app = App::new(None);
        let chord = Chord::parse("Ctrl+B").unwrap();
        let target = Target::Action { scope: 4, id: "rack test action".into() };
        let scoped = conflicts(&app.state, &[], &target, &chord);
        assert!(scoped.iter().any(|entry| entry.contains("Blend recorded notes")));
        assert!(!scoped.iter().any(|entry| entry.contains("Duplicate")));
        let global = Target::Action { scope: 0, id: RECORD.into() };
        let conflicts = conflicts(&app.state, &[], &global, &chord);
        assert!(conflicts.iter().any(|entry| entry == "Duplicate · Piano Roll"));
        assert!(conflicts.iter().any(|entry| entry == "Duplicate · Playlist"));
    }

    #[test]
    fn moving_a_binding_preserves_saved_sequence_references() {
        let mut app = App::new(None);
        let old = Binding {
            context: 0, event: "Key F4".into(), modifiers: 1, actions: vec![RECORD.into()],
            name: "Record take".into(), pinned: true,
        };
        let reference = Binding {
            context: 0, event: "Key F10".into(), modifiers: 0, actions: vec![binding_id(&old)],
            name: "Recording sequence".into(), pinned: false,
        };
        save(&mut app, &[old, reference], "Test setup");
        let target = Target::Bound { scope: 0, chord: Chord::parse("Ctrl+F4").unwrap() };
        apply(&mut app, target, Chord::parse("Ctrl+Shift+F4").unwrap());
        let all = bindings();
        let moved = all.iter().find(|binding| binding.name == "Record take").unwrap();
        assert!(moved.pinned);
        assert_eq!(moved.modifiers, 5);
        assert!(all.iter().any(|binding| binding.actions == [binding_id(moved)]));
    }

    #[test]
    fn hiding_shortcut_browser_keeps_existing_bindings() {
        let mut app = App::new(None);
        let target = blend(&app.state);
        apply(&mut app, target, Chord::parse("Ctrl+Alt+B").unwrap());
        crate::workspace_visibility::toggle(super::super::SHORTCUT_BROWSER_VISIBILITY);
        app.open_settings(CONTROLS);
        assert_eq!(app.state.settings.input_editor.panel, Panel::Assign);
        assert_eq!(bindings().len(), 1);
    }

    #[test]
    fn manage_shortcuts_opens_the_browse_panel_and_its_visible_add_button() {
        use crate::views::settings::{MANAGE_SHORTCUTS, SAct};
        let mut app = App::new(None);
        app.act(Action::Settings(SAct::Button(MANAGE_SHORTCUTS)));
        assert_eq!(app.state.settings.tab, CONTROLS);
        assert_eq!(app.state.settings.input_editor.panel, Panel::Shortcuts);
        app.state.settings.input_editor.search.set("blend");
        let target = blend(&app.state);
        let mut canvas = os_ui::Canvas::new(1280, 900, 1.).unwrap();
        app.paint(&mut canvas, None);
        let action = Action::Settings(SAct::InputBindings(super::super::Edit::Shortcut(Edit::Capture(target.clone()))));
        let button = app.hits.iter().rev().find(|hit| hit.action == action).expect("visible Add button").rect;
        app.mouse_move(button.cx(), button.cy());
        app.mouse_down();
        app.mouse_up();
        assert_eq!(app.state.settings.input_editor.shortcuts.capturing, Some(target));
    }

    #[test]
    fn shortcut_scrollbar_drags_and_tracks_the_filtered_list() {
        use crate::app::Scroll;
        let mut app = App::new(None);
        app.open_settings(CONTROLS);
        let mut canvas = os_ui::Canvas::new(1280, 900, 1.).unwrap();
        let target = Scroll::ControlShortcuts;
        app.paint(&mut canvas, None);
        let bar = app.bar(target).expect("scrollable shortcut list");
        let x = bar.track.cx();
        app.mouse_move(x, bar.track.y + bar.thumb / 2.);
        app.mouse_down();
        app.mouse_move(x, bar.track.bottom() - bar.thumb / 2.);
        app.mouse_up();
        assert_eq!(app.scroll_get(target), bar.max);

        app.paint(&mut canvas, None);
        app.mouse_move(x, bar.track.y + 1.);
        app.mouse_down();
        app.mouse_up();
        assert_eq!(app.scroll_get(target), 0.);

        app.wheel(0., -1., false, false);
        assert_eq!(app.scroll_get(target), 1.);
        super::super::edit(&mut app, super::super::Edit::Search);
        app.key(&Key::Character("blend recorded notes".into()), false, false);
        app.paint(&mut canvas, None);
        assert_eq!(app.state.settings.input_editor.shortcut_scroll(), 0);
        assert!(app.bar(target).is_none());
        assert_eq!(filtered(&app.state).len(), 1);
    }
}
