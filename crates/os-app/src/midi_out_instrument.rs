// SPDX-License-Identifier: GPL-3.0-or-later
//! A silent in-process instrument that sends notes and controllers to numbered project ports.
use crate::app::{App, State, Win};
use crate::piano::Lane;
use crate::playlist::{Cmd, Mark, PItem, Popup};
use os_engine::instrument::{HostedEffect, Instrument, MidiEvent, TransportInfo};
use os_host::{Descriptor, Format, Kind, Library, ParamInfo, Plugin, SharedPlugin};
use os_model::{Channel, ChannelKind};

mod cc_map;
pub(crate) use cc_map::{Command as MapCommand, Field as MapField, label as mapped_label, visible as cc_map_visible};
use std::path::Path;
use std::sync::{Arc, Mutex};

pub const CC_MAP_VISIBILITY: &str = cc_map::VISIBILITY;
pub(crate) mod lfo;

pub const NAME: &str = "ML MIDI Out";
pub const VISIBILITY: &str = "visible_midi-out-instrument";
const MIDI_CHANNEL: u32 = 0;
const MAX_EVENTS: usize = 1024;

pub(crate) fn part_state(channel:u8)->Vec<u8>{lfo::Settings::default().save(channel)}

pub fn is(channel: &Channel) -> bool {
    channel.kind == ChannelKind::Plugin && channel.plugin.as_deref() == Some(NAME)
}

pub fn builtin() -> Option<crate::plugins::Available> {
    let desc = Descriptor {
        format: Format::Native,
        // Native channel recall uses the stored plugin name as the file identity.
        id: NAME.into(),
        name: NAME.into(),
        vendor: "ML Studio".into(),
        version: "1.0".into(),
        features: vec!["MIDI".into()],
        kind: Kind::Instrument,
        path: std::env::current_exe().ok()?,
    };
    Some(crate::plugins::Available {
        lib: Arc::new(Builtin([desc.clone()])),
        desc,
    })
}

struct Builtin([Descriptor; 1]);
impl Library for Builtin {
    fn path(&self) -> &Path {
        &self.0[0].path
    }
    fn plugins(&self) -> &[Descriptor] {
        &self.0
    }
    fn create(self: Arc<Self>, id: &str) -> Result<SharedPlugin, String> {
        if id != NAME {
            return Err("Unknown internal MIDI instrument".into());
        }
        Ok(Arc::new(Mutex::new(Output {
            desc: self.0[0].clone(),
            channel: 0,
            routed: false,
            events: Vec::with_capacity(MAX_EVENTS),
            releases: Vec::with_capacity(130),
            sounding: 0,
            sustain: false,
            overflow: false,
            lfo: Default::default(),
            lfo_playback: Default::default(),
        })))
    }
}

struct Output {
    desc: Descriptor,
    channel: u8,
    routed: bool,
    events: Vec<MidiEvent>,
    releases: Vec<MidiEvent>,
    /// State of notes already sent to a receiver, used after a channel change or queue overflow.
    sounding: u128,
    sustain: bool,
    overflow: bool,
    lfo: lfo::Settings,
    lfo_playback: lfo::Playback,
}

impl Output {
    fn queue(&mut self, offset: u32, kind: u8, a: u8, b: u8) {
        if !self.routed || self.overflow {
            return;
        }
        if self.events.len() == MAX_EVENTS {
            self.events.clear();
            self.overflow = true;
            return;
        }
        self.events.push(MidiEvent {
            offset,
            bytes: [kind | self.channel, a.min(127), b.min(127)],
        });
    }

    fn change_channel(&mut self, channel: u8) {
        if self.channel == channel {
            return;
        }
        self.events.clear();
        let prior = self.channel;
        let sustain = std::mem::take(&mut self.sustain);
        if sustain {
            self.releases.push(MidiEvent {
                offset: 0,
                bytes: [0xb0 | prior, 64, 0],
            });
        }
        if let Some(cc) = self.lfo_playback.release().filter(|&cc| cc != 64 || !sustain) {
            self.releases.push(MidiEvent { offset: 0, bytes: [0xb0 | prior, cc, 0] });
        }
        for key in 0..128 {
            if self.sounding & (1u128 << key) != 0 {
                self.releases.push(MidiEvent {
                    offset: 0,
                    bytes: [0x80 | prior, key, 0],
                });
            }
        }
        self.sounding = 0;
        self.overflow = false;
        self.channel = channel;
    }
}

impl Instrument for Output {
    fn set_midi_output(&mut self, routed: bool) {
        self.routed = routed;
        if !routed {
            self.reset();
        }
    }

    fn take_midi_output(&mut self, send: &mut dyn FnMut(MidiEvent)) {
        self.releases.drain(..).for_each(&mut *send);
        if std::mem::take(&mut self.overflow) {
            self.lfo_playback.refresh();
            if std::mem::take(&mut self.sustain) {
                send(MidiEvent {
                    offset: 0,
                    bytes: [0xb0 | self.channel, 64, 0],
                });
            }
            for key in 0..128 {
                if self.sounding & (1u128 << key) != 0 {
                    send(MidiEvent {
                        offset: 0,
                        bytes: [0x80 | self.channel, key, 0],
                    });
                }
            }
            self.sounding = 0;
        }
        for event in self.events.drain(..) {
            let [status, a, b] = event.bytes;
            if status & 15 == self.channel {
                match status & 0xf0 {
                    0x90 if b != 0 => self.sounding |= 1u128 << a,
                    0x80 | 0x90 => self.sounding &= !(1u128 << a),
                    0xb0 if a == 64 => self.sustain = b >= 64,
                    0xb0 if a == 120 || a == 123 => self.sounding = 0,
                    0xb0 if a == 121 => self.sustain = false,
                    _ => {}
                }
            }
            send(event);
        }
    }

    fn note_on(&mut self, offset: u32, key: u8, velocity: f32) {
        self.queue(
            offset,
            0x90,
            key,
            (127. * velocity).round().clamp(1., 127.) as u8,
        );
    }
    fn note_off(&mut self, offset: u32, key: u8) {
        self.queue(offset, 0x80, key, 0);
    }
    fn key_based_note_releases(&self) -> bool {
        true
    }
    fn midi(&mut self, offset: u32, [status, a, b]: [u8; 3]) {
        if (0xa0..0xf0).contains(&status) {
            self.queue(offset, status & 0xf0, a, b);
        }
    }
    fn route_midi(&mut self, event: MidiEvent) {
        let [status, a, b] = event.bytes;
        if (0x80..0xf0).contains(&status) {
            self.queue(event.offset, status & 0xf0, a, b);
        }
    }
    fn follows_grid_transport(&self) -> bool {
        true
    }
    fn transport(&mut self, info: &TransportInfo) {
        self.lfo_playback.transport = Some(*info);
    }
    fn process(&mut self, rate: u32, left: &mut [f32], right: &mut [f32]) {
        left.fill(0.);
        right.fill(0.);
        if self.routed && !self.overflow {
            let mut playback = std::mem::take(&mut self.lfo_playback);
            playback.process(self.lfo, rate, left.len(), |offset, cc, value| self.queue(offset, 0xb0, cc, value));
            self.lfo_playback = playback;
        }
    }
    fn reset(&mut self) {
        self.events.clear();
        self.releases.clear();
        self.sounding = 0;
        self.sustain = false;
        self.overflow = false;
        self.lfo_playback = Default::default();
    }
}

impl HostedEffect for Output {
    fn process_fx(&mut self, _: u32, _: &mut [f32], _: &mut [f32]) {}
}

impl Plugin for Output {
    fn desc(&self) -> &Descriptor {
        &self.desc
    }
    fn activate(&mut self, _: u32) -> bool {
        true
    }
    fn idle(&mut self) {}
    fn has_editor(&self) -> bool {
        false
    }
    fn editor_open(&self) -> bool {
        false
    }
    fn open_editor(&mut self, _: *mut std::ffi::c_void, _: f32) -> Result<(u32, u32), String> {
        Err("Open ML MIDI Out from the Channel Rack".into())
    }
    fn editor_size(&self) -> Option<(u32, u32)> {
        None
    }
    fn close_editor(&mut self) {}
    fn save_state(&self) -> Option<Vec<u8>> {
        Some(self.lfo.save(self.channel))
    }
    fn load_state(&mut self, state: &[u8]) -> bool {
        let Some((channel, lfo)) = lfo::Settings::load(state) else {
            return false;
        };
        self.change_channel(channel);
        self.lfo = lfo;
        self.lfo_playback.refresh();
        true
    }
    fn param_count(&self) -> usize {
        lfo::PARAMS
    }
    fn param_info(&self, index: usize) -> Option<ParamInfo> {
        if index != 0 { return lfo::param_info(index); }
        (index == 0).then(|| ParamInfo {
            id: MIDI_CHANNEL,
            name: "MIDI channel".into(),
            group: String::new(),
            unit: String::new(),
            min: 1.,
            max: 16.,
            default: 0.,
            steps: 15,
            automatable: false,
            read_only: false,
            hidden: false,
            bypass: false,
            enumerated: true,
        })
    }
    fn param_value(&self, id: u32) -> Option<f64> {
        if id == MIDI_CHANNEL { Some(f64::from(self.channel) / 15.) } else { self.lfo.value(id as usize) }
    }
    fn param_text(&self, id: u32, value: f64) -> Option<String> {
        if id == MIDI_CHANNEL { Some(((value.clamp(0., 1.) * 15.).round() as u8 + 1).to_string()) }
        else { lfo::param_text(id as usize, value) }
    }
    fn set_param(&mut self, id: u32, value: f64) -> bool {
        if !value.is_finite() {
            return false;
        }
        if id == MIDI_CHANNEL {
            self.change_channel((value.clamp(0., 1.) * 15.).round() as u8);
            return true;
        }
        let before = self.lfo;
        let updated = self.lfo.set(id as usize, value);
        if self.lfo != before { self.lfo_playback.refresh(); }
        updated
    }
}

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
    use os_engine::{Engine, PlayMode, SampleLibrary};
    use os_model::{PluginMidiPorts, SlotPlugin};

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
        app.state.project = crate::app::test_project();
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
        assert_eq!(crate::params::param_value(&app.state, row, 0), Some(0.));
        crate::history::redo(&mut app.state).unwrap();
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
        project.mixer[1].slots[0] = Some(SlotPlugin {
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
        reopened.state.project = project;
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
        app.state.project = crate::app::test_project();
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
    fn midi_out_channel_changes_release_old_notes_and_sustain() {
        let stock = builtin().unwrap();
        let inst = stock.lib.create(NAME).unwrap();
        let mut inst = inst.lock().unwrap();
        inst.set_midi_output(true);
        let mut got = Vec::new();
        inst.note_on(5, 64, 0.8);
        inst.midi(7, [0xb0, 64, 127]);
        inst.take_midi_output(&mut |event| got.push(event.bytes));
        inst.set_param(0, 3. / 15.);
        inst.set_param(0, 5. / 15.);
        inst.note_on(0, 69, 0.8);
        inst.take_midi_output(&mut |event| got.push(event.bytes));
        assert_eq!(
            got,
            [
                [0x90, 64, 102],
                [0xb0, 64, 127],
                [0xb0, 64, 0],
                [0x80, 64, 0],
                [0x95, 69, 102]
            ]
        );
    }

    #[test]
    fn midi_out_lfo_menu_save_reopen_and_route_during_transport() {
        use os_model::{Clip, ClipSource, timeline::TempoPoint};
        crate::transport::headless();
        let mut app = App::new(None);
        app.load_plugins();
        app.state.project = crate::app::test_project();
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
        opened.state.project = project;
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
