// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::{controller_lane, is};
use crate::app::{App, State};
use crate::playlist::{self, Cmd, EditTarget, PItem};
use os_model::MidiCcMap;

pub const VISIBILITY: &str = "visible_midi-out-cc-map";
const PRESETS: &str = "midi_out_cc_maps";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Edit(Field),
    Recall(usize),
    DeletePreset(usize),
    Remove(u8),
    Clear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Assign,
    Rename(u8),
    Value(u8),
    Save,
}

pub fn visible() -> bool {
    crate::workspace_visibility::shown(VISIBILITY)
}

fn current(s: &State, row: usize) -> Option<&MidiCcMap> {
    s.project.channels.get(row).filter(|channel| is(channel))?.midi_out_cc_map.as_ref()
}

pub fn label(s: &State, row: usize, number: u8) -> Option<String> {
    if !visible() { return None; }
    let alias = current(s, row)?.labels.get(&number)?;
    Some(format!("CC{number} · {alias}"))
}

fn presets() -> Vec<MidiCcMap> {
    let mut maps: Vec<MidiCcMap> = crate::prefs::text(PRESETS)
        .and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default();
    for map in &mut maps { map.clean(); }
    maps.retain(|map| !map.name.is_empty() && !map.labels.is_empty());
    maps.sort_by_key(|map| map.name.to_lowercase());
    maps
}

fn store(maps: &[MidiCcMap]) {
    if let Ok(json) = serde_json::to_string(maps) {
        crate::prefs::set_text(PRESETS, &json);
    }
}

fn update(s: &mut State, row: usize, mut after: Option<MidiCcMap>) {
    let Some(channel) = s.project.channels.get(row).filter(|channel| is(channel)) else { return };
    if let Some(after) = &mut after { after.clean(); }
    let after = after.filter(|map| !map.labels.is_empty());
    if channel.midi_out_cc_map == after { return; }
    let before = channel.midi_out_cc_map.clone();
    crate::history::record(s, "MIDI Out CC map", crate::history::Snap::MidiOutCcMap(row, before));
    s.project.channels[row].midi_out_cc_map = after;
}

pub(super) fn menu(s: &State, row: usize) -> Option<PItem> {
    if !visible() { return None; }
    let item = |name, command| PItem::new(name, Cmd::MidiOutMap(row, command));
    let mut items = vec![item("Assign controller number and name…", Command::Edit(Field::Assign))];
    if let Some(map) = current(s, row) {
        for &number in map.labels.keys() {
            items.push(PItem::sub(label(s, row, number).unwrap(), vec![
                PItem::new("Edit in Piano Roll", Cmd::MidiOutEdit(row, controller_lane(number))),
                item("Set starting value…", Command::Edit(Field::Value(number))),
                item("Rename…", Command::Edit(Field::Rename(number))),
                item("Remove from map", Command::Remove(number)),
            ]));
        }
        items.push(PItem::sep());
        items.push(item("Save map as…", Command::Edit(Field::Save)));
        items.push(item("Clear current map", Command::Clear));
    }
    let maps = presets();
    if !maps.is_empty() {
        let options = |command: fn(usize) -> Command| maps.iter().enumerate()
            .map(|(index, map)| PItem::new(map.name.clone(), Cmd::MidiOutMap(row, command(index))))
            .collect();
        items.push(PItem::sub("Recall saved map", options(Command::Recall)));
        items.push(PItem::sub("Delete saved map", options(Command::DeletePreset)));
    }
    let heading = current(s, row).filter(|map| !map.name.is_empty())
        .map_or_else(|| "CC maps".into(), |map| format!("CC maps · {}", map.name));
    Some(PItem::sub(heading, items))
}

impl Command {
    pub fn run(self, app: &mut App, row: usize) {
        if !visible() || !app.state.project.channels.get(row).is_some_and(is) { return; }
        let s = &mut app.state;
        match self {
            Self::Edit(field) => {
                if let Field::Value(number) = field {
                    super::edit(app, row, controller_lane(number));
                }
                playlist::start_edit(&mut app.state, EditTarget::MidiOutMap(row, field), app.mouse);
            }
            Self::Recall(index) => {
                if let Some(map) = presets().into_iter().nth(index) { update(s, row, Some(map)); }
            }
            Self::DeletePreset(index) => {
                let mut maps = presets();
                if index < maps.len() {
                    maps.remove(index);
                    store(&maps);
                }
            }
            Self::Remove(number) => {
                if let Some(mut map) = current(s, row).cloned() {
                    map.labels.remove(&number);
                    update(s, row, Some(map));
                }
            }
            Self::Clear => update(s, row, None),
        }
        app.invalidate();
    }
}

impl Field {
    pub fn text(self, s: &State, row: usize) -> String {
        match self {
            Self::Assign => "74 Filter cutoff".into(),
            Self::Rename(number) => current(s, row).and_then(|map| map.labels.get(&number)).cloned().unwrap_or_default(),
            Self::Save => current(s, row).map(|map| map.name.clone()).filter(|name| !name.is_empty())
                .unwrap_or_else(|| "My MIDI CC map".into()),
            Self::Value(number) => {
                let lane = controller_lane(number);
                let param = lane.param().unwrap();
                let point = s.project.channels.get(row).and_then(|channel| crate::piano::controls(s).iter()
                    .find(|point| point.channel() == channel.index && point.position == 0 && crate::piano::control_matches(point, param)));
                point.map_or_else(|| lane.control_default(), crate::piano::control_value).to_string()
            }
        }
    }

    pub fn commit(self, s: &mut State, row: usize, text: &str) {
        let Some(channel) = s.project.channels.get(row).filter(|channel| is(channel)) else { return };
        let channel_id = channel.index;
        let mut map = channel.midi_out_cc_map.clone().unwrap_or_default();
        match self {
            Self::Assign => {
                let Some((number, name)) = text.split_once(char::is_whitespace) else {
                    s.message = Some("Enter a controller number and name, for example 74 Filter cutoff".into());
                    return;
                };
                let Some(number) = number.parse::<u8>().ok().filter(|number| *number < 128) else {
                    s.message = Some("A MIDI controller number must be from 0 to 127".into());
                    return;
                };
                if !name.trim().is_empty() {
                    map.labels.insert(number, name.to_owned());
                    update(s, row, Some(map));
                }
            }
            Self::Rename(number) => {
                if !text.is_empty() && map.labels.contains_key(&number) {
                    map.labels.insert(number, text.into());
                    update(s, row, Some(map));
                }
            }
            Self::Value(number) => {
                let Some(value) = text.parse::<i32>().ok().filter(|value| (0..=127).contains(value)) else {
                    s.message = Some("A MIDI controller value must be from 0 to 127".into());
                    return;
                };
                let param = controller_lane(number).param().unwrap();
                if crate::piano::controls(s).iter().any(|point| point.channel() == channel_id && point.position == 0
                    && crate::piano::control_matches(point, param) && crate::piano::control_value(point) == value) { return; }
                crate::piano::snapshot_as(s, "MIDI controller starting value");
                crate::piano::set_control(s, channel_id, param, 0, value);
            }
            Self::Save => {
                if text.is_empty() || map.labels.is_empty() { return; }
                map.name = text.into();
                map.clean();
                let mut maps = presets();
                maps.retain(|preset| !preset.name.eq_ignore_ascii_case(&map.name));
                maps.push(map.clone());
                store(&maps);
                update(s, row, Some(map));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use os_model::{ControlPoint, Pattern};

    #[test]
    fn midi_out_cc_map_menu_saves_recalls_labels_and_persists_the_pattern_value() {
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        let first = crate::app::add_plugin_channel(&mut app.state.project, super::super::NAME);
        let second = crate::app::add_plugin_channel(&mut app.state.project, super::super::NAME);
        let saved_preferences = crate::prefs::text(PRESETS).unwrap_or_else(|| "[]".into());
        crate::prefs::set_text(PRESETS, "[]");
        let command = |app: &mut App, row, command| { playlist::run(app, Cmd::MidiOutMap(row, command)); };
        let enter = |app: &mut App, text: &str| {
            app.state.playlist.edit.as_mut().unwrap().text = text.into();
            playlist::commit_edit(&mut app.state);
        };
        let assign = menu(&app.state, first).unwrap().children[0].cmd.clone();
        playlist::run(&mut app, assign);
        enter(&mut app, "74 Filter cutoff");
        assert_eq!(label(&app.state, first, 74).as_deref(), Some("CC74 · Filter cutoff"));
        command(&mut app, first, Command::Edit(Field::Assign));
        enter(&mut app, "1 Vibrato");
        command(&mut app, first, Command::Edit(Field::Save));
        enter(&mut app, "Game synth");
        command(&mut app, second, Command::Recall(0));
        assert_eq!(current(&app.state, second), current(&app.state, first));
        crate::history::undo(&mut app.state).unwrap();
        assert!(current(&app.state, second).is_none());
        crate::history::redo(&mut app.state).unwrap();
        let pattern = Pattern { number: app.state.pattern, ..Default::default() };
        if app.state.project.pattern(pattern.number).is_none() {
            app.state.project.patterns.push(pattern);
        }
        command(&mut app, second, Command::Edit(Field::Value(74)));
        enter(&mut app, "91");
        assert_eq!(app.state.piano.lane, crate::piano::Lane::MidiCc(74));
        let project_file = os_flp::project::create(&app.state.project).unwrap();
        let reopened = os_flp::project::load(&project_file).unwrap();
        assert_eq!(reopened.channels[second].midi_out_cc_map, app.state.project.channels[second].midi_out_cc_map);
        let point = reopened.pattern(app.state.pattern).unwrap().controls.iter()
            .find(|point| point.channel() == reopened.channels[second].index).unwrap();
        assert_eq!(ControlPoint::performance_bytes(point.param(), point.value), Some([0xb0, 74, 91]));
        crate::prefs::set_text(PRESETS, &saved_preferences);
    }
}
