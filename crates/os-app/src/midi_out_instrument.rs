// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! ML MIDI Out's menus. The instrument is the session's (`os_session::midi_out_instrument`): silent, in process, sending
//! notes and controllers to numbered project ports.
use crate::app::{App, State, Win};
use crate::piano::Lane;
use crate::playlist::{Cmd, Mark, PItem, Popup};

mod cc_map;
pub(crate) use cc_map::{Command as MapCommand, Field as MapField, label as mapped_label, visible as cc_map_visible};
pub use os_session::midi_out_instrument::{NAME, VISIBILITY, is, part_state};

pub const CC_MAP_VISIBILITY: &str = cc_map::VISIBILITY;
pub(crate) mod lfo;

pub fn visible() -> bool {
    crate::workspace_visibility::shown(VISIBILITY)
}

pub fn edit(app: &mut App, row: usize, lane: Lane) {
    if !app.state.project.channels.get(row).is_some_and(is) {
        return;
    }
    app.focus_channel(row);
    app.state.piano.select_lane(lane);
    app.state.piano.event_focus = lane != Lane::Velocity;
    app.state.raise(Win::PianoRoll);
    app.invalidate();
}

pub fn shortcuts(s: &State, row: usize) -> Vec<PItem> {
    let entry = |label, lane| PItem::new(label, Cmd::MidiOutEdit(row, lane));
    let numbers = (0..128)
        .step_by(16)
        .map(|start| {
            PItem::sub(
                format!("CC {start}–{}", start + 15),
                (start..start + 16)
                    .map(|cc| {
                        let label = mapped_label(s, row, cc).unwrap_or_else(|| format!("CC {cc}"));
                        PItem::new(label, Cmd::MidiOutEdit(row, controller_lane(cc)))
                    })
                    .collect(),
            )
        })
        .collect();
    let named = |default: &'static str, number| {
        let label = mapped_label(s, row, number).map_or(std::borrow::Cow::Borrowed(default), std::borrow::Cow::Owned);
        PItem::new(label, Cmd::MidiOutEdit(row, controller_lane(number)))
    };
    vec![
        entry("Edit notes", Lane::Velocity),
        named("CC1 Modulation", 1),
        named("CC7 Volume", 7),
        named("CC11 Expression", 11),
        named("CC64 Sustain", 64),
        PItem::sub("Other MIDI CC", numbers),
    ]
}

pub(crate) fn controller_lane(number: u8) -> Lane {
    match number {
        1 => Lane::Modulation,
        2 => Lane::Breath,
        11 => Lane::Expression,
        64 => Lane::Sustain,
        _ => Lane::MidiCc(number),
    }
}

pub(crate) fn controller_number(lane: Lane) -> Option<u8> {
    match lane {
        Lane::Modulation => Some(1),
        Lane::Breath => Some(2),
        Lane::Expression => Some(11),
        Lane::Sustain => Some(64),
        Lane::MidiCc(number) => Some(number),
        _ => None,
    }
}

fn settings(s: &State, row: usize) -> Vec<PItem> {
    let port = crate::plugin_midi::ports(&s.project, row).and_then(|ports| ports.output);
    let channel = crate::params::param_value(s, row, 0).unwrap_or(0.);
    let ports = crate::plugin_midi::items(&s.project, row, true);
    let channels = (0..16)
        .map(|i| {
            let value = f64::from(i) / 15.;
            PItem::new(
                format!("Channel {}", i + 1),
                Cmd::Param(crate::params::PCmd::Set(row, 0, value)),
            )
            .mark(Mark::Radio((channel - value).abs() < 0.001))
        })
        .collect();
    vec![
        PItem::sub(
            port.map_or_else(
                || "MIDI Out · Off".into(),
                |port| format!("MIDI Out · Port {port}"),
            ),
            ports,
        ),
        PItem::sub(
            format!("MIDI channel · {}", (channel * 15.).round() as u8 + 1),
            channels,
        ),
    ]
}

pub fn menu(app: &mut App, row: usize) {
    if !app.state.project.channels.get(row).is_some_and(is) {
        return;
    }
    app.params_tick();
    let mut items = vec![PItem::head(NAME)];
    items.extend(crate::midi_routing::items(&app.state,row));
    items.extend(settings(&app.state, row));
    if crate::workspace_visibility::shown(lfo::VISIBILITY) {
        items.push(lfo::menu(&app.state, row));
    }
    if visible() {
        items.extend([PItem::sep(), PItem::sub("Edit MIDI", shortcuts(&app.state, row))]);
    }
    if let Some(item) = cc_map::menu(&app.state, row) { items.push(item); }
    let (x, y) = app.mouse;
    app.state.playlist.popup = Some(Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
        cascade: Vec::new(),
    });
    app.invalidate();
}

#[cfg(test)]
mod tests {
    use super::*;
    use os_engine::instrument::{HostedEffect, Instrument, MidiEvent};
    use os_engine::{Engine, PlayMode, SampleLibrary};
    use os_model::{PluginMidiPorts, SlotPlugin};
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct Receiver(Vec<MidiEvent>);
    impl Instrument for Receiver {
        fn note_on(&mut self, _: u32, _: u8, _: f32) {}
        fn note_off(&mut self, _: u32, _: u8) {}
        fn process(&mut self, _: u32, _: &mut [f32], _: &mut [f32]) {}
        fn route_midi(&mut self, event: MidiEvent) {
            self.0.push(event);
        }
    }
    impl HostedEffect for Receiver {
        fn process_fx(&mut self, _: u32, _: &mut [f32], _: &mut [f32]) {}
        fn route_midi_fx(&mut self, event: MidiEvent) {
            self.0.push(event);
        }
    }

    #[test]
    fn midi_out_add_edit_notes_and_cc_scene_save_reopen_and_deliver_to_rack_and_effect() {
        crate::transport::headless();
        let mut app = App::new(None);
        app.load_plugins();
        *app.state.project = crate::app::test_project();
        let row = app.state.project.channels.len();
        let add =
            crate::plugin_menu::items(&app.state, crate::plugin_menu::Target::Gen(None), false);
        fn item(items: &[PItem]) -> Option<Cmd> {
            for entry in items {
                if entry.label == NAME {
                    return Some(entry.cmd.clone());
                }
                if let Some(cmd) = item(&entry.children) {
                    return Some(cmd);
                }
            }
            None
        }
        crate::playlist::run(
            &mut app,
            item(&add).expect("ML MIDI Out in Channel Rack Add"),
        );
        app.plugin_tick();
        assert!(is(&app.state.project.channels[row]));
        assert!(
            app.state.hosted_rows.contains(&row),
            "{:?}",
            app.state.message
        );
        assert!(
            app.state
                .playlist
                .popup
                .as_ref()
                .unwrap()
                .items
                .iter()
                .any(|item| item.label == "Edit MIDI")
        );
        crate::playlist::run(&mut app, Cmd::PluginMidi(row, true, Some(17)));
        crate::playlist::run(
            &mut app,
            Cmd::Param(crate::params::PCmd::Set(row, 0, 5. / 15.)),
        );
        assert_eq!(
            crate::params::param_value(&app.state, row, 0),
            Some(5. / 15.)
        );
        crate::history::undo(&mut app.state).unwrap();
        app.host_commands();
        assert_eq!(crate::params::param_value(&app.state, row, 0), Some(0.));
        crate::history::redo(&mut app.state).unwrap();
        app.host_commands();
        let edit = shortcuts(&app.state, row);
        crate::playlist::run(&mut app, edit[0].cmd.clone());
        assert!(app.state.shown(Win::PianoRoll));
        assert_eq!(app.state.selected_channel, row);
        let cc = edit.last().unwrap().children[4].children[10].cmd.clone();
        crate::playlist::run(&mut app, cc);
        assert_eq!(app.state.piano.lane, Lane::MidiCc(74));
        assert!(app.state.piano.event_focus);
        let channel = app.state.project.channels[row].index;
        app.state.project.patterns[0].notes.push(os_model::Note {
            key: 60,
            length: 4,
            ..os_model::Note::step(channel, 0)
        });
        let param = app.state.piano.lane.param().unwrap();
        crate::piano::set_control(&mut app.state, channel, param, 1, 91);

        let saved = tempfile::tempdir().unwrap();
        let path = saved.path().join("MIDI Out fixture.lmn");
        app.save_to(path.clone());
        let data = std::fs::read(path).unwrap();
        let mut project = os_flp::project::load(&os_flp::FlpFile::parse(&data).unwrap()).unwrap();
        assert!(is(&project.channels[row]));
        assert_eq!(
            project.channels[row].plugin_state.as_deref(),
            Some(&[1, 5][..])
        );
        assert_eq!(project.channels[row].misc.midi.output, Some(17));
        let point = project.patterns[0].controls[0];
        assert_eq!(point.position, 1);
        assert_eq!(point.channel(), channel);
        assert_eq!(
            os_model::ControlPoint::performance_bytes(point.param(), point.value),
            Some([0xb0, 74, 91]),
        );

        project.channels[0].misc.midi.input = Some(17);
        project.mixer[1].slots[0] = Some(SlotPlugin { id: os_model::Id::NONE,
            name: "MIDI-capable test effect".into(),
            state: Vec::new(),
            midi: PluginMidiPorts {
                input: Some(17),
                output: None,
            },
        });
        project.mixer[1].slots_enabled = true;
        project.mixer[1].slot_on[0] = true;
        let mut reopened = App::new(None);
        reopened.load_plugins();
        *reopened.state.project = project;
        reopened.host_native();
        let source = reopened
            .plugins
            .instruments()
            .into_iter()
            .find(|(i, _)| *i == row)
            .unwrap()
            .1;
        let receiver = Arc::new(Mutex::new(Receiver::default()));
        let effect = Arc::new(Mutex::new(Receiver::default()));
        let mut engine = Engine::new(
            &reopened.state.project,
            &mut SampleLibrary::default(),
            48_000,
            PlayMode::Pattern(1),
        );
        engine.set_instrument(row, source);
        engine.set_instrument(0, receiver.clone());
        engine.set_effect(1, 0, effect.clone());
        let mut audio = vec![0.; 4096];
        engine.process(&mut audio);
        engine.process(&mut audio);
        for result in [receiver, effect] {
            let got = result.lock().unwrap();
            assert!(
                got.0
                    .iter()
                    .any(|e| e.bytes[0] == 0x95 && e.bytes[1] == 60 && e.bytes[2] > 0),
                "{:?}",
                got.0
            );
            assert!(
                got.0.iter().any(|e| e.bytes == [0xb5, 74, 91]),
                "{:?}",
                got.0
            );
            assert!(
                got.0.iter().any(|e| e.bytes == [0x85, 60, 0]),
                "{:?}",
                got.0
            );
        }
    }

    #[test]
    fn midi_out_main_add_command_respects_visibility_and_opens_port_choices() {
        use crate::views::menus::{ADD_MENU, organized_items};

        crate::transport::headless();
        let mut app = App::new(None);
        app.load_plugins();
        *app.state.project = crate::app::test_project();
        let add = |s: &State| {
            organized_items(s, ADD_MENU)
                .into_iter()
                .find(|item| item.label == NAME)
        };
        crate::settings_file::set_flag(VISIBILITY, false);
        assert!(add(&app.state).is_none());
        crate::settings_file::set_flag(VISIBILITY, true);
        let command = add(&app.state).unwrap();
        assert!(command.enabled);
        let row = app.state.project.channels.len();
        crate::playlist::run(&mut app, command.cmd);
        app.plugin_tick();
        assert!(is(&app.state.project.channels[row]));
        let menu = app.state.playlist.popup.as_ref().unwrap();
        assert!(menu.items.iter().any(|item| item.label == "MIDI Out · Off"));
    }

    #[test]
    fn midi_out_lfo_menu_save_reopen_and_route_during_transport() {
        use os_model::{Clip, ClipSource, timeline::TempoPoint};
        crate::transport::headless();
        let mut app = App::new(None);
        app.load_plugins();
        *app.state.project = crate::app::test_project();
        app.state.project.tempo = Some(120.0);
        let row = app.state.project.channels.len();
        let add = crate::views::menus::organized_items(&app.state, crate::views::menus::ADD_MENU)
            .into_iter().find(|item| item.label == NAME).unwrap();
        crate::playlist::run(&mut app, add.cmd);
        app.plugin_tick();
        crate::playlist::run(&mut app, Cmd::PluginMidi(row, true, Some(11)));
        crate::playlist::run(&mut app, Cmd::Param(crate::params::PCmd::Set(row, 0, 5. / 15.)));
        menu(&mut app, row);
        let modulation = app.state.playlist.popup.as_ref().unwrap().items.iter()
            .find(|it| it.label == "Tempo-synced LFO").unwrap().children.clone();
        for (index, label) in [(0, "Enabled"), (3, "1 beat"), (4, "50%")] {
            let item = &modulation[index];
            let item = if index == 0 { item } else { item.children.iter().find(|it| it.label == label).unwrap() };
            crate::playlist::run(&mut app, item.cmd.clone());
        }
        let cc = modulation[1].children[4].children.iter().find(|it| it.label == "CC 74").unwrap();
        crate::playlist::run(&mut app, cc.cmd.clone());
        assert!(crate::history::undo(&mut app.state).is_some());
        assert!(crate::history::redo(&mut app.state).is_some());
        let ppq = u32::from(app.state.project.ppq);
        let arrangement = crate::playlist::arr_mut(&mut app.state);
        arrangement.clips.push(Clip::new(0, 4 * ppq, 0, ClipSource::Pattern(1)));
        arrangement.timeline.tempo = vec![
            TempoPoint { tick: 0, bpm: 120., ramp: false, ramp_end: None },
            TempoPoint { tick: ppq, bpm: 60., ramp: false, ramp_end: None },
        ];
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("MIDI modulation.lmn");
        app.save_to(path.clone());
        let file = os_flp::FlpFile::parse(&std::fs::read(path).unwrap()).unwrap();
        let mut project = os_flp::project::load(&file).unwrap();
        assert_eq!(project.channels[row].plugin_state.as_deref(), Some(&[2, 5, 1, 74, 4, 3, 50][..]));
        assert_eq!(project.arrangement().unwrap().timeline.tempo[1].bpm, 60.0);
        project.channels[0].misc.midi.input = Some(11);
        let mut opened = App::new(None);
        opened.load_plugins();
        *opened.state.project = project;
        opened.host_native();
        let sender = opened.plugins.instruments().into_iter().find(|(i, _)| *i == row).unwrap().1;
        let receiver = Arc::new(Mutex::new(Receiver::default()));
        let mut engine = Engine::new(&opened.state.project, &mut SampleLibrary::default(), 48000, PlayMode::Song);
        engine.set_instrument(row, sender);
        engine.set_instrument(0, receiver.clone());
        let mut audio = [0.; 1024];
        let take = || std::mem::take(&mut receiver.lock().unwrap().0);
        engine.process(&mut audio);
        assert_eq!(take()[0].bytes, [0xb5, 74, 0]);
        engine.seek_tick(u64::from(ppq + ppq / 2));
        engine.process(&mut audio);
        let after_seek = take();
        assert_eq!(after_seek[0], MidiEvent { offset: 0, bytes: [0xb5, 74, 64] }, "{after_seek:?}");
        engine.pause();
        for _ in 0..4 { engine.process(&mut audio); }
        assert_eq!(take().last().unwrap().bytes, [0xb5, 74, 0]);
        engine.process(&mut audio);
        assert!(take().is_empty());
        engine.resume();
        engine.process(&mut audio);
        assert!(take().iter().any(|event| event.bytes[0] == 0xb5 && event.bytes[1] == 74 && event.bytes[2] > 0));
    }
}
