// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! One instrument channel sending MIDI to external hardware and monitoring its Mixer input.
use crate::{app::{App, State}, capture::Input, history::{self, Snap}, mixer, playlist::{Cmd, Mark, PItem, Popup}};
use os_engine::instrument::{Instrument, SharedInstrument};
use os_model::{Channel, ChannelKind, Project};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, LazyLock, Mutex, Weak};

pub(crate) const NAME: &str = "ML Hardware Synth";
pub(crate) const VISIBILITY: &str = "visible_hardware-synth";

#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
struct Setup {
    port: Option<String>,
    midi: u8,
    input: Option<String>,
    monitor: bool,
}
impl Setup {
    fn of(channel: &Channel) -> Self {
        channel.plugin_state.as_deref().filter(|state| state.len() <= 16_384)
            .and_then(|state| serde_json::from_slice::<Self>(state).ok()).unwrap_or_default()
    }
    fn save(self, channel: &mut Channel) {
        channel.plugin_state = serde_json::to_vec(&self).ok();
    }
}

pub(crate) fn midi_assignment(channel:&Channel)->(Option<String>,u8){
    let setup=Setup::of(channel);
    (setup.port,setup.midi)
}
pub(crate) fn restore_assignment(channel:&mut Channel,port:Option<String>,midi:u8){
    let mut setup=Setup::of(channel);
    setup.port=port;setup.midi=midi;setup.save(channel);
}
pub(crate) fn routing_port(channel:&Channel)->Option<String>{Setup::of(channel).port}

pub(crate) fn is(channel: &Channel) -> bool {
    channel.kind == ChannelKind::Plugin && channel.plugin.as_deref() == Some(NAME)
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Command {
    Add,
    Port(usize, Option<String>),
    Channel(usize, u8),
    Return(usize, Option<String>),
    Monitor(usize),
    Arm(usize),
}
pub(crate) fn menu(app: &mut App, row: usize) {
    let Some(channel) = app.state.project.channels.get(row).filter(|channel| is(channel)) else { return };
    let setup = Setup::of(channel);
    let command = |label, command| PItem::new(label, Cmd::HardwareSynth(command));
    let mut ports = vec![command("Off".to_string(), Command::Port(row, None)).mark(Mark::Radio(setup.port.is_none()))];
    for port in &app.midi.outputs {
        ports.push(command(port.clone(), Command::Port(row, Some(port.clone())))
            .mark(Mark::Radio(setup.port.as_ref() == Some(port))));
    }
    let channels = (0..16).map(|midi| command(format!("Channel {}", midi + 1), Command::Channel(row, midi))
        .mark(Mark::Radio(setup.midi == midi))).collect();
    let mut inputs = vec![command("Off".to_string(), Command::Return(row, None)).mark(Mark::Radio(setup.input.is_none()))];
    for (device, asio, count) in crate::one_click::devices() {
        let options: Vec<_> = Input::of(&device, asio, count).into_iter().map(|input| {
            let key = input.key();
            let current = setup.input.as_ref() == Some(&key);
            command(input.label(), Command::Return(row, Some(key))).mark(Mark::Radio(current))
        }).collect();
        if !options.is_empty() { inputs.push(PItem::sub(device, options)); }
    }
    let mut items = vec![
        PItem::head(NAME),
        PItem::sub(format!("MIDI output · {}", setup.port.as_deref().unwrap_or("Off")), ports),
        PItem::sub(format!("MIDI channel · {}", setup.midi.min(15) + 1), channels),
        PItem::sub("Audio return", inputs),
        command("Monitor audio return".into(), Command::Monitor(row)).mark(Mark::Check(setup.monitor)),
        command("Arm audio return for recording".into(), Command::Arm(row))
            .mark(Mark::Check(app.state.mixer.recording.armed.contains(&channel.mixer_track))),
    ];
    items.extend(crate::midi_routing::items(&app.state,row));
    if !crate::midi_cfg::Switch::Output.on() { items.push(PItem::head("Enable MIDI output in Settings > MIDI")); }
    let (x, y) = app.mouse;
    app.state.playlist.popup = Some(Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() });
    app.invalidate();
}

pub(crate) fn run(app: &mut App, command: Command) -> Option<String> {
    let s = &mut app.state;
    let row = match command {
        Command::Add => {
            if s.project.channels.iter().any(|c| c.index == u16::MAX) {
                return Some("No Channel Rack slots are available".into());
            }
            let insert = match crate::bounce_route::free_insert(s) {
                Ok(insert) => insert, Err(error) => return Some(error),
            };
            let mut undo = vec![Snap::Tail(Box::new(history::Tail::now(s, s.project.channels.len())))];
            if let Some(mixer) = mixer::channel_copy(s, insert) { undo.push(Snap::MixerChannel(Box::new(mixer))); }
            let undo = crate::bounce_route::with_insert(s, Some(insert), Snap::Several(undo));
            history::record(s, "Add hardware synth", undo);
            crate::bounce_route::ensure(s, insert);
            let name = crate::playlist::unique_channel_name(s, NAME);
            if let Some(mixer) = mixer::track_mut(s, insert) { mixer.name = Some(name.clone()); }
            let row = crate::app::add_plugin_channel(&mut s.project, NAME);
            s.project.channels[row].name = Some(name);
            s.project.channels[row].mixer_track = insert;
            s.selected_channel = row;
            s.piano.dirty = true;
            menu(app, row);
            return None;
        }
        Command::Port(row, _) | Command::Channel(row, _) | Command::Return(row, _)
        | Command::Monitor(row) | Command::Arm(row) => row,
    };
    let channel = s.project.channels.get(row)?.clone();
    if !is(&channel) { return None; }
    let insert = channel.mixer_track;
    if matches!(command, Command::Arm(_)) {
        if s.mixer.recording.armed.contains(&insert) { return app.arm_mixer_disk(insert); }
        let Some(input) = Setup::of(&channel).input.as_deref().and_then(Input::parse) else {
            return Some("Choose an audio return first.".into());
        };
        let result = app.set_mixer_input(insert, Some(input));
        if app.state.mixer.recording.armed.contains(&insert) {
            crate::mixer_recording::flag(crate::record::Opt::Notes, true);
        }
        return result;
    }
    if app.audio_rec.is_some() { return Some("Stop recording before changing the hardware route.".into()); }
    let before = Setup::of(&channel);
    let mut after = before.clone();
    match command {
        Command::Port(_, port) => after.port = port,
        Command::Channel(_, midi) => after.midi = midi.min(15),
        Command::Return(_, input) => { after.monitor = input.is_some(); after.input = input; }
        Command::Monitor(_) => after.monitor = after.input.is_some() && !after.monitor,
        _ => return None,
    }
    if after == before { return None; }
    if after.port.is_some() && s.project.channels.iter().enumerate().any(|(i, other)| {
        i != row && is(other) && {
            let setup = Setup::of(other);
            setup.port == after.port && setup.midi == after.midi
        }
    }) {
        return Some("Another hardware synth is using that MIDI output and channel.".into());
    }
    if let Some(input) = after.input.as_deref().and_then(Input::parse) {
        if let Err(error) = crate::mixer_recording::check_input(s, Some(insert), &input) {
            return Some(error.into());
        }
        if after.monitor && monitor_inputs(s).iter().any(|(track, other)| {
            *track != insert && (input.device != other.device || input.asio != other.asio)
        }) {
            return Some("Monitor hardware returns from the same audio interface.".into());
        }
    }
    history::record(s, "Set hardware synth routing", Snap::Replace(Box::new(history::Replaced {
        row, ch: channel, host: None, other: None,modulation:s.project.plugin_modulation.clone(),
    })));
    if before.input != after.input && s.mixer.recording.inputs.get(&insert).map(Input::key) == before.input && before.input.is_some() {
        s.mixer.recording.inputs.remove(&insert);
        s.mixer.recording.armed.remove(&insert);
    }
    after.save(&mut s.project.channels[row]);
    s.piano.dirty = true;
    app.input_monitor.retry();
    app.invalidate();
    app.sync_input_monitor().err()
}

pub(crate) fn monitor_inputs(state: &State) -> BTreeMap<u16, Input> {
    state.project.channels.iter().filter(|channel| is(channel) && channel.enabled).filter_map(|channel| {
        let setup = Setup::of(channel);
        if !setup.monitor { return None; }
        Some((channel.mixer_track, Input::parse(setup.input.as_deref()?)?))
    }).collect()
}

pub(crate) fn outputs(project: &Project) -> Vec<(String, u16)> {
    let mut outputs = BTreeMap::new();
    for channel in project.channels.iter().filter(|channel| is(channel) && channel.enabled) {
        let setup = Setup::of(channel);
        if let Some(port) = setup.port { *outputs.entry(port).or_insert(0) |= 1 << setup.midi.min(15); }
    }
    outputs.into_iter().collect()
}

struct Synth {
    port: Arc<str>,
    channel: u8,
    notes: [bool; 128],
}
impl Synth {
    fn send(&self, status: u8, data1: u8, data2: u8) {
        crate::midi_out::synth_message(&self.port, [status | self.channel, data1.min(127), data2.min(127)]);
    }
}
impl Instrument for Synth {
    fn note_on(&mut self, _: u32, key: u8, velocity: f32) {
        self.notes[usize::from(key.min(127))] = true;
        self.send(0x90, key, (127. * velocity.clamp(0., 1.)).round().max(1.) as u8);
    }
    fn note_off(&mut self, _: u32, key: u8) {
        self.notes[usize::from(key.min(127))] = false;
        self.send(0x80, key, 0);
    }
    fn process(&mut self, _: u32, left: &mut [f32], right: &mut [f32]) {
        left.fill(0.);
        right.fill(0.);
    }
    fn midi(&mut self, _: u32, bytes: [u8; 3]) {
        if (0xa0..0xf0).contains(&bytes[0]) { self.send(bytes[0] & 0xf0, bytes[1], bytes[2]); }
    }
    fn reset(&mut self) {
        for key in 0..128 {
            if self.notes[key] { self.note_off(0, key as u8); }
        }
        self.send(0xb0, 64, 0);
    }
}
impl Drop for Synth {
    fn drop(&mut self) { self.reset(); }
}
type LiveInstruments = HashMap<(String, u8), Weak<Mutex<dyn Instrument>>>;
static LIVE: LazyLock<Mutex<LiveInstruments>> = LazyLock::new(Default::default);

pub(crate) fn attach(engine: &mut os_engine::Engine, project: &Project) {
    if crate::transport::is_headless() { return; }
    let Ok(mut live) = LIVE.lock() else { return };
    live.retain(|_, instrument| instrument.strong_count() > 0);
    let mut assigned = std::collections::BTreeSet::new();
    for (row, channel) in project.channels.iter().enumerate().filter(|(_, channel)| is(channel) && channel.enabled) {
        let setup = Setup::of(channel);
        let Some(port) = setup.port else { continue };
        let midi = setup.midi.min(15);
        let route = (port, midi);
        if !assigned.insert(route.clone()) { continue; }
        let instrument = live.get(&route).and_then(Weak::upgrade).unwrap_or_else(|| {
            let instrument: SharedInstrument = Arc::new(Mutex::new(Synth {
                port: Arc::from(route.0.as_str()), channel: midi, notes: [false; 128],
            }));
            live.insert(route, Arc::downgrade(&instrument));
            instrument
        });
        engine.set_instrument(row, instrument);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_pass_hardware_synth_owns_a_mixer_route_and_reopens() {
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        assert_eq!(run(&mut app, Command::Add), None);
        let row = app.state.selected_channel;
        assert!(is(&app.state.project.channels[row]));
        let return_track = app.state.project.channels[row].mixer_track;
        assert!(return_track > 0);
        let port = "Synthetic MIDI output".to_string();
        assert_eq!(run(&mut app, Command::Port(row, Some(port.clone()))), None);
        assert_eq!(run(&mut app, Command::Channel(row, 6)), None);
        let input = Input { device: "Synthetic interface".into(), asio: false, first: 2, stereo: true };
        assert_eq!(run(&mut app, Command::Return(row, Some(input.key()))), None);
        assert_eq!(monitor_inputs(&app.state).get(&return_track), Some(&input));
        let file = os_flp::project::create(&app.state.project).unwrap();
        let reopened = os_flp::project::load(&file).unwrap();
        assert_eq!(outputs(&reopened), [(port, 1 << 6)]);
        assert_eq!(Setup::of(&reopened.channels[row]).input, Some(input.key()));
        assert_eq!(reopened.channels[row].mixer_track, return_track);
        history::undo(&mut app.state).unwrap();
        assert!(!monitor_inputs(&app.state).contains_key(&return_track));
    }
}
