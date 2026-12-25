// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use os_model::{PluginMidiPorts, Project};

use crate::app::App;
use crate::playlist::{Cmd, Mark, PItem};

pub const VISIBILITY: &str = "visible_plugin-midi-ports";

pub fn ports(project: &Project, key: usize) -> Option<PluginMidiPorts> {
    if let Some((track, slot)) = crate::plugins::fx_of(key) {
        return project.mixer.iter().find(|t| t.index == track)?.slots.get(usize::from(slot))?
            .as_ref().map(|plugin| plugin.midi);
    }
    project.channels.get(key).filter(|channel| channel.kind.hosted_note_effects())
        .map(|channel| channel.misc.midi)
}

pub fn put(project: &mut Project, key: usize, ports: PluginMidiPorts) {
    if let Some((track, slot)) = crate::plugins::fx_of(key) {
        if let Some(plugin) = project.mixer.iter_mut().find(|t| t.index == track)
            .and_then(|t| t.slots.get_mut(usize::from(slot))).and_then(Option::as_mut)
        {
            plugin.midi = ports;
        }
    } else if let Some(channel) = project.channels.get_mut(key) {
        channel.misc.midi = ports;
    }
}

pub fn set(app: &mut App, key: usize, output: bool, port: Option<u8>) {
    if crate::mixer::locked_effect(&app.state, key)
        || crate::plugins::fx_of(key).is_none()
            && app.state.project.channels.get(key).is_some_and(|c| crate::mixer::locked(&app.state, c.mixer_track))
    {
        app.state.message = Some(crate::mixer::LOCK_MESSAGE.into());
        app.invalidate();
        return;
    }
    let Some(previous) = ports(&app.state.project, key) else { return };
    let mut next = previous;
    if output { next.output = port; } else { next.input = port; }
    if next == previous { return; }
    crate::history::record(&mut app.state, "Set plug-in MIDI port", crate::history::Snap::PluginMidi(key, previous));
    put(&mut app.state.project, key, next);
    app.state.piano.dirty = true;
    app.invalidate();
}

pub fn menu_items(project: &Project, key: usize) -> Vec<PItem> {
    if !crate::workspace_visibility::shown(VISIBILITY) || ports(project, key).is_none() {
        return Vec::new();
    }
    vec![PItem::sub("MIDI In", items(project, key, false)), PItem::sub("MIDI Out", items(project, key, true))]
}

pub fn items(project: &Project, key: usize, output: bool) -> Vec<PItem> {
    let Some(ports) = ports(project, key) else { return Vec::new() };
    let active = if output { ports.output } else { ports.input };
    let option = |label: String, port| {
        PItem::new(label, Cmd::PluginMidi(key, output, port)).mark(Mark::Radio(port == active))
    };
    let label = if output { "MIDI output port" } else { "MIDI input port" };
    let mut items = vec![PItem::head(label), option("Off".into(), None)];
    items.extend((0..=255u8).step_by(16).map(|first| {
        let last = first + 15;
        PItem::sub(
            format!("Ports {first}–{last}"),
            (first..=last).map(|n| option(n.to_string(), Some(n))).collect(),
        ).mark(Mark::Check(active.is_some_and(|port| (first..=last).contains(&port))))
    }));
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menus_edit_and_preserve_distinct_midi_ports() {
        let mut app = App::new(None);
        assert!(!app.state.project.channels.is_empty());
        let row = app.state.project.channels.iter().position(|ch|
            ch.kind.hosted_note_effects()
        ).unwrap();
        let output = items(&app.state.project, row, true);
        assert_eq!(output.len(), 18);
        assert!(matches!(output[1].cmd, Cmd::PluginMidi(_, true, None)));
        crate::playlist::run(&mut app, Cmd::PluginMidi(row, false, Some(0)));
        crate::playlist::run(&mut app, Cmd::PluginMidi(row, true, Some(255)));
        assert_eq!(ports(&app.state.project, row), Some(PluginMidiPorts { input: Some(0), output: Some(255) }));
        assert_eq!(items(&app.state.project, row, true).last().unwrap().mark, Mark::Check(true));
        crate::playlist::run(&mut app, Cmd::PluginMidi(row, true, None));
        assert_eq!(ports(&app.state.project, row), Some(PluginMidiPorts { input: Some(0), output: None }));
        crate::history::undo(&mut app.state).unwrap();
        assert_eq!(ports(&app.state.project, row).unwrap().output, Some(255));
        crate::history::redo(&mut app.state).unwrap();
        assert_eq!(ports(&app.state.project, row).unwrap().output, None);
    }
}
