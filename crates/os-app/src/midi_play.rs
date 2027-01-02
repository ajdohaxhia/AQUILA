// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! What the input devices' messages do (spec: ui/midi-settings.md §3, §4, §8): notes play the selected channel through
//! the velocity curve and links, the foot pedal holds them, the channels set on Settings > MIDI preview, jump and mute,
//! pitch bend bends, linked controllers drive their knobs (`crate::remote`), the rest goes to the hosted instrument,
//! and the external sync device's Start / Continue / Stop / position drive playback. Also what Settings > MIDI shows
//! of the devices (`Page`) and what master sync sends (`App::midi_out_tick`).
// spec: ui/midi-settings.md

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::app::App;
use crate::midi_cfg::{self as cfg, CurveOf, Offset, Switch};
use crate::midi_in::{Ev, InPort, Msg};
use crate::prefs;
use crate::record::Extra;
use crate::step_edit::{MidiLane, Src};
use crate::views::midi_page::{CurveEdit, MAct};

pub(crate) const HINT_ACTIVITY: &str = "visible_hint-midi";
pub(crate) const RACK_ACTIVITY: &str = "visible_rack-midi";

#[derive(Default)]
pub(crate) struct Activity {
    input: Option<Pulse>,
    rows: std::collections::BTreeMap<u16, Pulse>,
}

struct Pulse {
    since: Instant,
    held: bool,
    level: u8,
}

impl Pulse {
    fn new(since: Instant) -> Self {
        Self { since, held: false, level: 0 }
    }

    fn advance(&mut self, now: Instant, held: bool) -> bool {
        if self.held && !held {
            self.since = now;
        }
        self.held = held;
        let age = now.saturating_duration_since(self.since).as_millis();
        let level = if held { 12 } else { (12 * (220 - age.min(220)).min(150) / 150) as u8 };
        std::mem::replace(&mut self.level, level) != level
    }
}

impl Activity {
    pub(crate) fn input(&self) -> f32 {
        self.input.as_ref().map_or(0.0, |p| f32::from(p.level) / 12.0)
    }

    pub(crate) fn row(&self, id: u16) -> f32 {
        self.rows.get(&id).map_or(0.0, |p| f32::from(p.level) / 12.0)
    }

    pub(crate) fn fading(&self) -> bool {
        self.input.iter().chain(self.rows.values()).any(|p| !p.held)
    }
}

/// What Settings > MIDI shows of the devices, kept up to date by `App::midi_tick`.
#[derive(Debug, Default, Clone)]
pub struct Page {
    /// The full set of controls is opt-in for the current session.
    pub advanced: bool,
    pub inputs: Vec<InPort>,
    pub outputs: Vec<String>,
    /// The device each list has selected (its options show under it).
    pub input: usize,
    pub output: usize,
    pub input_top: usize,
    pub output_top: usize,
    pub learning: Option<(String, crate::controller::Transport)>,
    pub monitor: bool,
    pub trace: VecDeque<crate::controller::Trace>,
    /// External sync's status line ("Status: off").
    pub status: String,
    /// The mapping curve window, while open.
    pub curve: Option<crate::views::midi_page::CurveEdit>,
}

impl Page {
    pub fn selected_input(&self) -> Option<&InPort> {
        self.inputs.get(self.input)
    }

    pub fn selected_output(&self) -> Option<&String> {
        self.outputs.get(self.output)
    }
}

/// A note held from an input device.
#[derive(Debug, Clone, Copy)]
struct Held {
    src: Src,
    /// The rack row sounding and the key it sounds at (key 60 for an omni preview).
    row: usize,
    play: u16,
    /// Released while the foot pedal holds it: its release velocity.
    up: Option<u8>,
}

#[derive(Debug, Clone, Copy)]
struct Pedal {
    row: usize,
    /// When AQUILA does not hold the note itself, the pedal is the instrument's.
    raw: bool,
}

/// The input side's state.
#[derive(Debug, Default)]
pub struct Play {
    pub(crate) arrival: Option<Instant>,
    pub(crate) surface_banks: std::collections::HashMap<String, u16>,
    pub(crate) surface_touched: std::collections::HashMap<std::sync::Arc<str>, u16>,
    pub(crate) launchkey_encoder_mode: std::collections::HashMap<std::sync::Arc<str>, u8>,
    pub(crate) surface_frame_at: Option<Instant>,
    surface_frames: Vec<crate::midi_out::SurfaceFrame>,
    pub(crate) transport_bindings: std::collections::HashMap<std::sync::Arc<str>, crate::controller::Bindings>,
    pub(crate) transport_held: std::collections::HashSet<(std::sync::Arc<str>, crate::controller::Binding)>,
    held: Vec<Held>,
    routes:Vec<os_model::midi_patch::Link>,
    devices: Vec<std::sync::Arc<str>>,
    pedals: std::collections::BTreeMap<MidiLane, Pedal>,
    bends:std::collections::BTreeSet<(usize,u8)>,
    pub(crate) activity:std::collections::BTreeMap<usize,Instant>,
    pub(crate) trace:std::collections::BTreeMap<usize,(Instant,[u8;3],u8)>,
    pub(crate) received:std::collections::BTreeMap<String,Instant>,
    /// The row bent by pitch bend, while off centre.
    bend_row: Option<usize>,
    /// When the external clock's tempo was last applied.
    tempo_at: Option<Instant>,
    /// External sync messages waiting out a positive offset.
    pending: VecDeque<(Instant, Msg)>,
    /// Momentary mute keys, with the original rack row.
    muted: Vec<(Src, usize)>,
}

impl Play {
    fn lane(&mut self, device: &std::sync::Arc<str>, ch: u8) -> MidiLane {
        let id = self.devices.iter().position(|d| d == device).unwrap_or_else(|| {
            self.devices.push(device.clone());
            self.devices.len() - 1
        });
        MidiLane::Device(id, ch)
    }

    /// Rows and keys sounding from the devices (the piano roll's keyboard lights them).
    pub fn lit(&self) -> impl Iterator<Item = (usize, u16)> + '_ {
        self.held.iter().filter(|h| h.up.is_none()).map(|h| (h.row, h.play))
    }

    /// How many notes sound, held by a key or by the pedal.
    #[cfg(test)]
    pub(crate) fn ringing(&self) -> usize { self.held.len() }

    /// The rows that the pitch wheel has bent.
    #[cfg(test)]
    pub(crate) fn bent(&self) -> Vec<usize> { self.bends.iter().map(|b| b.0).collect() }

    /// Something waits for its time: the shell keeps ticking.
    pub fn busy(&self) -> bool {
        !self.pending.is_empty() || !self.surface_frames.is_empty()
    }
}

/// The 0-based MIDI channel set in value box `n` (1..16; "---" = none).
fn channel_of(n: &prefs::Number) -> Option<u8> {
    match prefs::number(n) {
        0 => None,
        v => Some((v - 1) as u8),
    }
}

/// The white key's place from MIDI key 48 up: 48 → 0, 50 → 1, 52 → 2, 53 → 3... (spec §3); black keys and keys under
/// 48 have none.
pub fn white_index(key: u8) -> Option<usize> {
    let rel = key.checked_sub(48)?;
    let place = [0, 2, 4, 5, 7, 9, 11].iter().position(|&w| w == rel % 12)?;
    Some(usize::from(rel / 12) * 7 + place)
}

/// Velocity `v` (1..127) through curve `of`, 1..127.
fn curved(of: CurveOf, v: u8) -> u8 {
    let c = cfg::curve(of);
    if c.is_line() {
        return v;
    }
    (c.map(f32::from(v) / 127.0) * 127.0).round().clamp(1.0, 127.0) as u8
}

/// A Mod X / Mod Y value for velocity `v` (spec §3): twice the velocity up to 64 (the centre, 128), then the 63
/// velocities above it spread over 129..253.
pub fn mod_of(v: u8) -> u8 {
    let v = u32::from(v.min(127));
    if v <= 64 { (2 * v) as u8 } else { (128 + ((v - 64) * 125 + 31) / 63) as u8 }
}

/// What a note's velocity gives (spec §3): the velocity it plays at, and its Mod X / Mod Y.
pub fn linked(v: u8) -> (u8, Extra) {
    let v = curved(CurveOf::Velocity, v);
    match prefs::index(&prefs::VELOCITY_LINK) {
        0 => (100, Extra::default()),
        2 => (100, Extra { mod_x: Some(mod_of(v)), ..Extra::default() }),
        3 => (100, Extra { mod_y: Some(mod_of(v)), ..Extra::default() }),
        _ => (v, Extra::default()),
    }
}

/// A note-off's release velocity (spec §3).
pub fn release_of(v: u8) -> u8 {
    match prefs::index(&prefs::RELEASE_LINK) {
        0 => 64,
        _ => curved(CurveOf::Release, v.max(1)),
    }
}

/// The external tempo is applied when it moved more than this, at most every `TEMPO_EVERY` (spec §8).
const TEMPO_STEP: f64 = 0.05;
const TEMPO_EVERY: Duration = Duration::from_millis(250);

impl App {
    /// The input devices' messages, the device lists, the external clock and what master sync sends: on every tick.
    pub(crate) fn midi_tick(&mut self) {
        self.sync_midi_links();
        if self.midi.take_changed() {
            self.midi_refresh(false);
        }
        self.dispatch_midi_input(self.midi.poll());
        self.midi_activity_tick(Instant::now());
        self.midi_pending();
        self.ext_sync_tick();
        self.remote_tick();
        self.center_previous_bend();
        self.midi_out_tick();
    }

    fn center_previous_bend(&mut self) {
        // The bent row returns to the centre when another is selected (spec §4).
        if let Some(row) = self.midi_play.bend_row.filter(|&r| r != self.state.selected_channel) {
            self.midi_play.bend_row = None;
            self.transport.midi(row, [0xe0, 0, 64], 200.0);
            self.record_performance(row, [0xe0, 0, 64]);
        }
    }

    /// Service the driver's wake before the next housekeeping tick. A pending project or device change must
    /// still be applied first so notes are sent to the correct rows and disconnected devices release their notes.
    pub(crate) fn service_midi_input(&mut self) {
        if !self.project_windows_ready() || !self.state.rows_moved.is_empty() || self.state.retimed
            || self.midi.devices_changed()
        {
            return;
        }
        let events = self.midi.poll();
        if !events.is_empty() {
            self.mpe_tick();
            self.dispatch_midi_input(events);
        }
    }

    fn dispatch_midi_input(&mut self, events: Vec<Ev>) {
        // In the DJ mode a console plays the records.
        let events = crate::dj::midi(self, events);
        if self.state.vintage_2005 && !events.is_empty() {
            self.state.vintage_midi_until = Some(Instant::now() + Duration::from_millis(120));
            self.damage_live(crate::app::Live::VintageMidi);
        }
        self.midi_events(events);
    }

    /// Lists the devices again (Refresh device list, the watcher, a device switched on or off); `said` names what
    /// changed in the hint bar.
    pub(crate) fn midi_refresh(&mut self, said: bool) {
        let before: Vec<String> = self.midi_page().inputs.iter().map(|i| i.name.clone()).collect();
        let previous_inputs: Vec<_> = self.midi_page().inputs.iter().filter(|i| i.open).map(|i| i.name.clone()).collect();
        let opened = self.midi.refresh();
        if previous_inputs.iter().any(|name| !self.midi.inputs.iter().any(|i| i.open && &i.name == name)) {
            self.midi_release_all();
            // The closed driver may already have queued an attack with no future release.
            let events = self.midi.poll().into_iter()
                .filter(|ev| self.midi.inputs.iter().any(|i| i.open && i.name == ev.dev.as_ref()))
                .collect();
            self.dispatch_midi_input(events);
            if cfg::ext_sync().is_some_and(|dev| !self.midi.inputs.iter().any(|i| i.open && i.name == dev)) {
                self.midi_play.pending.clear();
                self.midi.set_ext_sync(None);
            }
        }
        self.midi.set_ext_sync(cfg::ext_sync().as_deref());
        self.midi_play.surface_frame_at = None;
        let p = &mut self.state.midi;
        let input = p.selected_input().map(|i| i.name.clone());
        let output = p.selected_output().cloned();
        p.inputs = self.midi.inputs.clone();
        p.outputs = self.midi.outputs.clone();
        p.input = p.inputs.iter().position(|i| Some(&i.name) == input.as_ref())
            .unwrap_or_else(|| p.input.min(p.inputs.len().saturating_sub(1)));
        p.output = p.outputs.iter().position(|name| Some(name) == output.as_ref())
            .unwrap_or_else(|| p.output.min(p.outputs.len().saturating_sub(1)));
        use crate::views::midi_page::{IN_ROWS, OUT_ROWS};
        p.input_top = p.input_top.min(p.inputs.len().saturating_sub(IN_ROWS));
        p.output_top = p.output_top.min(p.outputs.len().saturating_sub(OUT_ROWS));
        let connected = |dev: &str| p.inputs.iter().any(|i| i.open && i.name == dev);
        self.midi_play.transport_held.retain(|(dev, _)| connected(dev));
        self.midi_play.surface_touched.retain(|dev, _| connected(dev));
        self.midi_play.launchkey_encoder_mode.retain(|dev, _| connected(dev));
        if p.selected_input().map(|i| &i.name) != input.as_ref() {
            p.trace.clear();
        }
        if p.learning.as_ref().is_some_and(|(dev, _)| !p.selected_input().is_some_and(|i| i.open && &i.name == dev)) {
            p.learning = None;
        }
        let failed: Vec<&str> = p.inputs.iter().filter(|i| i.failed).map(|i| i.name.as_str()).collect();
        let added: Vec<&String> = opened.iter().filter(|n| !before.contains(n)).collect();
        let msg = if !failed.is_empty() {
            Some(format!("MIDI input in use by another program: {}", failed.join(", ")))
        } else if !added.is_empty() {
            Some(format!("MIDI input: {}", added.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")))
        } else if said {
            Some(format!("MIDI devices: {} input(s), {} output(s)", p.inputs.len(), p.outputs.len()))
        } else {
            None
        };
        if let Some(m) = msg {
            self.state.message = Some(m);
        }
        self.invalidate();
    }

    fn midi_page(&self) -> &Page {
        &self.state.midi
    }

    /// Messages received, oldest first (spec §3, §4, §8). With Enable MIDI remote control off, all are ignored.
    pub(crate) fn midi_events(&mut self, mut evs: Vec<Ev>) {
        if evs.is_empty() { return; }
        if !Switch::Remote.on() {
            for ev in &evs { self.trace_midi(ev, "Remote MIDI disabled"); }
            return;
        }
        // Snap incoming MIDI ▸ Snap all devices (spec: ui/piano-scale-snap.md §4).
        crate::scale_snap::devices(&self.state, &mut evs);
        self.sync_midi_links();
        let ext = cfg::ext_sync();
        let mut notes = false;
        let row=self.state.selected_channel;
        let chop_slab=evs.iter().any(|e|e.dev.to_ascii_lowercase().contains("slab")) && self.plugins.descriptor(row).is_some_and(|d| d.name=="ML Chop" && crate::project_plugins::is_builtin(&d)) &&
            self.plugins.state(row).and_then(|b|serde_json::from_slice::<serde_json::Value>(b.get(8..)?).ok())
            .and_then(|v|v["fields"]["chop-document"].as_str().and_then(|s|serde_json::from_str::<lemon_chop::params::Document>(s).ok())).is_some_and(|d|d.slab);
        use crate::controller::Role;
        let previous = self.midi_play.arrival;
        for mut ev in evs {
            if crate::memory::enabled() {
                if let Some(kind) = crate::memory::midi_kind(ev.msg) {
                    if !matches!(kind, os_memory::MidiEventKind::NoteOn { .. } | os_memory::MidiEventKind::NoteOff { .. }) {
                        self.memory_midi_control(kind);
                    }
                }
            }
            self.midi_play.arrival = ev.arrived;
            if matches!(ev.msg, Msg::On { vel: 1.., .. }) {
                let now = Instant::now();
                if let Some(t)=self.midi_play.received.get_mut(ev.dev.as_ref()){*t=now;}
                else{self.midi_play.received.insert(ev.dev.to_string(),now);}
                self.state.midi_activity.input.get_or_insert_with(|| Pulse::new(now)).since = now;
            }
            if matches!(ev.msg, Msg::Start | Msg::Continue | Msg::Stop | Msg::Spp(_)) {
                if ext.as_deref() == Some(ev.dev.as_ref()) {
                    self.trace_midi(&ev, "External sync");
                    self.ext_message(ev.msg);
                } else {
                    self.trace_midi(&ev, "External sync inactive");
                }
                continue;
            }
            if crate::live_sounds::pedal(self, &ev) {
                self.trace_midi(&ev, "Live pedal");
                continue;
            }
            let role = crate::controller::role(&ev.dev);
            if role != Role::Instrument && self.controller_event(&ev) {
                self.trace_midi(&ev, "DAW controller");
                continue;
            }
            if role == Role::Control {
                let handled = match ev.msg {
                    Msg::Cc { ch, n, v } => self.remote_cc(&ev.dev, ch, n, v),
                    _ => false,
                };
                self.trace_midi(&ev, if handled { "Linked control" } else { "Unmapped DAW input" });
                continue;
            }
            if self.midi_play.routes.iter().any(|l|matches!(&l.from,os_model::midi_patch::Source::Device(d) if d==ev.dev.as_ref())) {
                if let Msg::Cc{ch,n,v}=ev.msg {
                    if role!=Role::Instrument && self.remote_cc(&ev.dev,ch,n,v){
                        self.trace_midi(&ev,"Linked control"); continue;
                    }
                }
                let sent=self.route_device(&ev);
                notes |= sent;
                self.trace_midi(&ev,if sent{"Project MIDI route"}else{"MIDI routing filter"});
                continue;
            }
            // Dispatch a release to its original owner even if the selected instrument,
            // special-channel setting or SLAB pad map changed during the note.
            let (ch, original_key) = match ev.msg {
                Msg::On { ch, key, .. } | Msg::Off { ch, key, .. } => (ch, key),
                Msg::Cc { ch, .. } => (ch, 0),
                _ => (0, 0),
            };
            let lane = self.midi_play.lane(&ev.dev, ch);
            let src = Src::Input(lane, original_key);
            if let Msg::Off { vel, .. } = ev.msg {
                if self.midi_note_off(src, vel) {
                    self.trace_midi(&ev, "Instrument path");
                    notes = true;
                    continue;
                }
            }
            let owns_pedal = matches!(ev.msg, Msg::Cc { n: 64, .. }) && self.midi_play.pedals.contains_key(&lane);
            if !owns_pedal && self.mpe_input(&ev.dev,ev.msg){
                self.trace_midi(&ev, "MPE instrument");
                continue;
            }
            if chop_slab && ev.dev.to_ascii_lowercase().contains("slab") {
                match ev.msg {
                    Msg::On{ch,key,vel} if lemon_chop::controller::pad_note(ch,key).is_some()=>ev.msg=Msg::On{ch:0,key:lemon_chop::controller::pad_note(ch,key).unwrap(),vel},
                    Msg::Off{ch,key,vel} if lemon_chop::controller::pad_note(ch,key).is_some()=>ev.msg=Msg::Off{ch:0,key:lemon_chop::controller::pad_note(ch,key).unwrap(),vel},
                    Msg::On{ch,key,..}|Msg::Off{ch,key,..} if lemon_chop::controller::button(ch,key).is_some()=>{self.trace_midi(&ev, "ML Chop");self.midi_forward(ev.msg);continue;},
                    Msg::Cc{ch,n,v} if lemon_chop::controller::cc(ch,n,v).is_some()=>{self.trace_midi(&ev, "ML Chop");self.midi_forward(ev.msg);continue;},
                    _=>{},
                }
            }
            match ev.msg {
                Msg::Start | Msg::Continue | Msg::Stop | Msg::Spp(_) => unreachable!("sync is handled above"),
                Msg::Machine(_) => self.trace_midi(&ev, "MMC mode inactive"),
                Msg::On { ch, key, vel } => {
                    self.trace_midi(&ev, "Instrument path");
                    notes = true;
                    self.midi_note_on(src, ch, key, vel);
                }
                Msg::Off { .. } => self.trace_midi(&ev, "Instrument path"),
                Msg::Cc { n: 64, v, .. } if owns_pedal || prefs::check(&prefs::FOOT_PEDAL) => {
                    self.trace_midi(&ev, "Sustain pedal");
                    notes = true;
                    self.midi_pedal(lane, self.state.selected_channel, v, true);
                }
                Msg::Cc { ch, n, v } => {
                    if role != Role::Instrument && self.remote_cc(&ev.dev, ch, n, v) {
                        self.trace_midi(&ev, "Linked control");
                    } else {
                        self.trace_midi(&ev, "Instrument path");
                        match n {
                            64 => self.midi_pedal(lane, self.state.selected_channel, v, true),
                            120 | 121 | 123..=127 => {
                                self.midi_channel_mode(lane, n, self.state.selected_channel);
                                notes = true;
                            }
                            _ => self.play_and_record_control(ev.msg),
                        }
                    }
                }
                Msg::Bend { v, .. } => {
                    self.trace_midi(&ev, "Instrument path");
                    let row = self.state.selected_channel;
                    if row < self.state.project.channels.len() {
                        self.center_previous_bend();
                        self.play_and_record_control(ev.msg);
                        self.midi_play.bend_row = (v != 8192).then_some(row);
                    }
                }
                Msg::Program { p, .. } if self.state.live.open && crate::live_sounds::program(self, p) => self.trace_midi(&ev, "Live sound"),
                Msg::Pressure { .. } | Msg::Poly { .. } | Msg::Program { .. } => {
                    self.trace_midi(&ev, "Instrument path");
                    self.play_and_record_control(ev.msg);
                }
            }
        }
        self.midi_play.arrival = previous;
        if notes {
            self.typing_lit_changed();
        }
    }

    fn trace_midi(&mut self, ev: &Ev, route: &'static str) {
        let p = &mut self.state.midi;
        if !p.monitor || !self.state.settings.open || self.state.settings.tab != crate::views::settings::MIDI
            || !p.selected_input().is_some_and(|i| i.name == ev.dev.as_ref())
            || !crate::workspace_visibility::shown(crate::controller::VISIBILITY)
        {
            return;
        }
        if p.trace.len() == 4 { p.trace.pop_front(); }
        p.trace.push_back(crate::controller::Trace { msg: ev.msg, route });
        self.invalidate();
    }

    /// Tests: messages from a device named "Test".
    #[cfg(test)]
    pub(crate) fn midi_notes(&mut self, msgs: Vec<Msg>) {
        let dev: std::sync::Arc<str> = std::sync::Arc::from("Test");
        self.midi_events(msgs.into_iter().map(|msg| Ev { arrived: None, dev: dev.clone(), msg }).collect());
    }

    /// A message for the selected channel's hosted instrument, on MIDI channel 1 (spec §4).
    fn midi_forward(&mut self, m: Msg) -> Option<[u8; 3]> {
        // On a stage the wheels move every instrument of the sound, and nothing of it is written down.
        if let Some(rows) = crate::live_sounds::rows(&self.state) {
            let bytes = m.bytes()?;
            self.sync_live();
            for row in rows {
                if bytes[0] & 0xf0 == 0xe0 {
                    if bytes[1..] == [0, 64] { self.midi_play.bends.remove(&(row, 0)); } else { self.midi_play.bends.insert((row, 0)); }
                }
                self.transport.midi(row, [bytes[0] & 0xf0, bytes[1], bytes[2]], 200.0);
            }
            return None;
        }
        let row = self.state.selected_channel;
        let bytes = m.bytes().filter(|_| row < self.state.project.channels.len())?;
        self.sync_live();
        self.transport.midi(row, bytes, 200.0);
        Some(bytes)
    }

    fn play_and_record_control(&mut self, msg: Msg) {
        if let Some(bytes) = self.midi_forward(msg) {
            self.record_performance(self.state.selected_channel, bytes);
        }
    }

    fn midi_note_on(&mut self, src: Src, ch: u8, key: u8, vel: u8) {
        self.key_tap();
        let n = self.state.project.channels.len();
        let (vel, mut extra) = linked(vel);
        // The channels set on Settings > MIDI (spec §3): their notes are not played on the selected channel.
        if Some(ch) == channel_of(&prefs::OMNI_CHANNEL) {
            let Some(row) = white_index(key).filter(|&r| r < n) else { return };
            extra.channel = Some(self.state.project.channels[row].index);
            return self.midi_start(src, row, 60, vel, extra, 0);
        }
        if Some(ch) == channel_of(&prefs::MARKER_CHANNEL) {
            if let Some(i) = white_index(key) {
                self.marker_jump(i);
            }
            return;
        }
        if Some(ch) == channel_of(&prefs::PERFORMANCE_CHANNEL) {
            return self.perform_note(key, vel, true);
        }
        if Some(ch) == channel_of(&prefs::MUTING_CHANNEL) {
            if let Some(row) = white_index(key).filter(|&r| r < n) {
                if prefs::check(&prefs::TOGGLE_ON_RELEASE) {
                    if self.midi_play.muted.iter().any(|&(s, _)| s == src) { return; }
                    self.midi_play.muted.push((src, row));
                    if self.midi_play.muted.iter().filter(|m| m.1 == row).count() > 1 { return; }
                }
                crate::rack::toggle_mute(&mut self.state, row);
                self.invalidate();
            }
            return;
        }
        if let Some(notes) = crate::live_sounds::notes(&self.state, key, vel) { return self.midi_layers(src, &notes); }
        let row = self.state.selected_channel;
        if row >= n {
            return;
        }
        let play=if self.state.piano.harmony.midi_snap {self.state.piano.harmony.snap(i32::from(key),127)}else{u16::from(key)};
        // MIDI channel through (spec: ui/channel-rack.md §18): the plugin gets the note on the channel it came on, and a
        // recorded note takes that channel as its colour; unticked, channel 1.
        let midi = if crate::rack::through(&self.state, row) { ch & 15 } else { 0 };
        if midi > 0 {
            extra.group = Some(midi);
        }
        self.midi_start(src, row, play, vel, extra, midi);
    }

    /// Starts a note, on MIDI channel `midi` for a hosted plugin; a key the pedal still holds ends its earlier note
    /// first (spec §3).
    fn midi_start(&mut self, src: Src, row: usize, play: u16, vel: u8, extra: Extra, midi: u8) {
        while let Some(i) = self.midi_play.held.iter().position(|h| h.src == src) {
            let h = self.midi_play.held.remove(i);
            self.midi_end(h, h.up.unwrap_or(64));
        }
        self.sync_live();
        if !self.midi_play.held.iter().any(|h|h.row==row&&h.play==play){self.transport.note_on_midi(row, play, vel, midi);}
        self.midi_play.held.push(Held { src, row, play, up: None });
        self.midi_row_activity(self.state.project.channels[row].index);
        self.step_edit_down_with(src, play, vel, extra);
    }

    /// Starts all the notes of one key: each instrument of the sound that answers it.
    fn midi_layers(&mut self, src: Src, notes: &[(usize, u16, u8)]) {
        while let Some(i) = self.midi_play.held.iter().position(|h| h.src == src) {
            let h = self.midi_play.held.remove(i);
            self.midi_end(h, h.up.unwrap_or(64));
        }
        self.sync_live();
        for &(row, play, vel) in notes {
            if !self.midi_play.held.iter().any(|h| h.row == row && h.play == play) { self.transport.note_on_midi(row, play, vel, 0); }
            self.midi_play.held.push(Held { src, row, play, up: None });
            self.midi_row_activity(self.state.project.channels[row].index);
        }
    }

    /// The pitch wheel goes back to the middle for the instruments that it bent: those of a sound that has just gone.
    pub(crate) fn live_wheels_rest(&mut self) {
        for (row, ch) in std::mem::take(&mut self.midi_play.bends) { self.transport.midi(row, [0xe0 | ch, 0, 64], 200.0); }
    }

    pub(crate) fn midi_row_activity(&mut self, id: u16) {
        let now = Instant::now();
        self.state.midi_activity.rows.entry(id).or_insert_with(|| Pulse::new(now)).since = now;
    }

    pub(crate) fn midi_activity_tick(&mut self, now: Instant) {
        if self.state.midi_activity.input.is_none() && self.state.midi_activity.rows.is_empty() {
            return;
        }
        let held: Vec<_> = self.midi_play.lit().map(|(row, _)| row)
            .chain(self.state.mpe.held_rows())
            .filter_map(|row| self.state.project.channels.get(row).map(|channel| channel.index))
            .collect();
        let activity = &mut self.state.midi_activity;
        let input_changed = activity.input.as_mut().is_some_and(|pulse| pulse.advance(now, !held.is_empty()));
        if activity.input.as_ref().is_some_and(|pulse| pulse.level == 0) {
            activity.input = None;
        }
        let mut changed = Vec::new();
        activity.rows.retain(|id, pulse| {
            if pulse.advance(now, held.contains(id)) {
                changed.push(*id);
            }
            pulse.level != 0
        });
        if input_changed {
            self.damage_live(crate::app::Live::MidiInput);
        }
        for id in changed {
            self.damage_live(crate::app::Live::MidiRack(id));
        }
    }

    fn midi_end(&mut self, h: Held, release: u8) {
        if !self.midi_play.held.iter().any(|other|other.row==h.row&&other.play==h.play){self.transport.note_off(h.row, h.play);}
        self.step_edit_up_with(h.src, Some(release));
    }

    /// A key of the Performance mode MIDI channel (spec: ui/performance-mode.md §3).
    pub(crate) fn perform_note(&mut self, key: u8, vel: u8, down: bool) {
        let now = self.transport.playing().then(|| self.transport.tick().max(0.0) as u32);
        if let Some(m) = crate::perform::midi_note(&mut self.state, key, vel, down, now) {
            self.state.message = Some(m);
        }
        self.invalidate();
    }

    fn release_mute(&mut self, i: usize) {
        let (_, row) = self.midi_play.muted.remove(i);
        if !self.midi_play.muted.iter().any(|m| m.1 == row) {
            crate::rack::toggle_mute(&mut self.state, row);
            self.invalidate();
        }
    }

    /// Ends the note `src` started, wherever it plays; false when it started none.
    fn midi_note_off(&mut self, src: Src, vel: u8) -> bool {
        if let Src::Input(MidiLane::Device(_, ch), key) = src
            && Some(ch) == channel_of(&prefs::PERFORMANCE_CHANNEL)
            && !self.midi_play.held.iter().any(|h| h.src == src)
        {
            self.perform_note(key, vel, false);
            return true;
        }
        if let Some(i) = self.midi_play.muted.iter().position(|m| m.0 == src) {
            self.release_mute(i);
            return true;
        }
        let Src::Input(lane, _) = src else { return false };
        if !self.midi_play.held.iter().any(|h| h.src == src) { return false; }
        let release = release_of(vel);
        if self.midi_play.pedals.get(&lane).is_some_and(|p| !p.raw) {
            for h in self.midi_play.held.iter_mut().filter(|h| h.src == src) { h.up.get_or_insert(release); }
        } else {
            while let Some(i) = self.midi_play.held.iter().position(|h| h.src == src) {
                let h = self.midi_play.held.remove(i);
                self.midi_end(h, release);
            }
        }
        true
    }

    fn release_lane(&mut self, lane: MidiLane, sustained_only: bool) {
        let mut i = 0;
        while i < self.midi_play.held.len() {
            let h = self.midi_play.held[i];
            if matches!(h.src, Src::Input(l, _) if l == lane) && (!sustained_only || h.up.is_some()) {
                self.midi_play.held.remove(i);
                self.midi_end(h, h.up.unwrap_or(64));
            } else {
                i += 1;
            }
        }
    }

    /// Each split owns its notes. Only send/record one CC for overlapping splits
    /// on the same instrument, and return pedal-up to the original destination.
    fn midi_pedal(&mut self, lane: MidiLane, row: usize, value: u8, emit: bool) {
        let pedal = self.midi_play.pedals.get(&lane).copied()
            // On a stage AQUILA holds the notes itself: every instrument of a sound then rings as long as the next.
            .unwrap_or(Pedal { row, raw: !prefs::check(&prefs::FOOT_PEDAL) && crate::live_sounds::playing(&self.state).is_none() });
        if value >= 64 {
            self.midi_play.pedals.insert(lane, pedal);
        } else {
            self.midi_play.pedals.remove(&lane);
            self.release_lane(lane, true);
        }
        if !emit { return; }
        let bytes = [0xb0, 64, value];
        if pedal.raw {
            self.sync_live();
            self.transport.midi(pedal.row, bytes, 200.);
        }
        self.record_performance(pedal.row, bytes);
    }

    fn midi_channel_mode(&mut self, lane: MidiLane, control: u8, row: usize) {
        if control == 121 {
            if self.midi_play.pedals.contains_key(&lane) {
                self.midi_pedal(lane, row, 0, true);
            }
            self.transport.midi(row, [0xe0, 0, 64], 200.);
            self.record_performance(row, [0xe0, 0, 64]);
            if self.midi_play.bend_row == Some(row) { self.midi_play.bend_row = None; }
            self.midi_play.bends.remove(&(row, 0));
        } else {
            while let Some(i) = self.midi_play.muted.iter().position(|m| matches!(m.0, Src::Input(l, _) if l == lane)) {
                self.release_mute(i);
            }
            if control != 120 && self.midi_play.pedals.get(&lane).is_some_and(|p| !p.raw) {
                for h in &mut self.midi_play.held {
                    if matches!(h.src, Src::Input(l, _) if l == lane) { h.up.get_or_insert(64); }
                }
            } else {
                self.release_lane(lane, false);
            }
        }
        // A shared base channel must not silence another keyboard's active notes.
        if !self.midi_play.held.iter().any(|h| h.row == row) {
            self.sync_live();
            self.transport.midi(row, [0xb0, control, 0], 200.);
        }
    }

    pub(crate) fn midi_panic(&mut self) {
        self.midi_play.pending.clear();
        // Drain driver messages that predate Stop sound.
        drop(self.midi.poll());
        self.midi_release_all();
    }

    /// Every device note ends (the device list changed, remote control switched off).
    pub(crate) fn midi_release_all(&mut self) {
        for pedal in std::mem::take(&mut self.midi_play.pedals).into_values().filter(|p| p.raw) {
            self.transport.midi(pedal.row, [0xb0, 64, 0], 200.);
        }
        if let Some(row) = self.midi_play.bend_row.take() {
            self.transport.midi(row, [0xe0, 0, 64], 200.);
        }
        for (row, ch) in std::mem::take(&mut self.midi_play.bends) {
            self.transport.midi(row, [0xe0 | ch, 0, 64], 200.);
        }
        while !self.midi_play.muted.is_empty() { self.release_mute(0); }
        self.mpe_release_all();
        self.midi_play.devices.clear();
        while let Some(h) = self.midi_play.held.pop() {
            self.midi_end(h, h.up.unwrap_or(64));
        }
        self.typing_lit_changed();
    }

    /// Song marker jump (spec §3): the `i`-th of the playlist's time markers, in SONG mode.
    fn marker_jump(&mut self, i: usize) {
        if !self.state.song_mode {
            self.state.message = Some("Song marker jump: in SONG mode".into());
            return self.invalidate();
        }
        let mut at: Vec<u32> = self
            .state
            .project
            .arrangement()
            .map(|a| a.markers.iter().filter(|m| m.kind != os_model::TimeMarker::SIGNATURE).map(|m| m.position).collect())
            .unwrap_or_default();
        at.sort_unstable();
        if let Some(&t) = at.get(i) {
            self.set_song_pos(t, true);
        }
    }

    /// The external sync device's transport message (spec §8): with a positive offset it waits that long.
    fn ext_message(&mut self, m: Msg) {
        let off = cfg::offset(Offset::External);
        if off > 0 {
            self.midi_play.pending.push_back((Instant::now() + Duration::from_millis(off as u64), m));
        } else {
            self.ext_apply(m, (-off) as u32);
        }
    }

    fn midi_pending(&mut self) {
        let now = Instant::now();
        while self.midi_play.pending.front().is_some_and(|p| p.0 <= now) {
            let Some((_, m)) = self.midi_play.pending.pop_front() else { break };
            self.ext_apply(m, 0);
        }
    }

    /// Start plays from the beginning, Continue resumes, Stop pauses, Song Position Pointer moves the position;
    /// `ahead_ms` starts that far into the song (a negative offset).
    fn ext_apply(&mut self, m: Msg, ahead_ms: u32) {
        use crate::transport::State as T;
        let ppq = u32::from(self.state.project.ppq.max(1));
        let ahead = (f64::from(ahead_ms) / 1000.0 * self.state.tempo / 60.0 * f64::from(ppq)).round() as u32;
        match m {
            Msg::Start => {
                self.transport.stop();
                self.ext_position(ahead);
                self.start_playback();
            }
            Msg::Continue => match self.transport.state() {
                T::Paused => self.transport.resume(),
                T::Stopped => {
                    if ahead > 0 {
                        let at = if self.state.song_mode { self.state.playlist.pos } else { self.state.piano.marker };
                        self.ext_position(at + ahead);
                    }
                    self.start_playback();
                }
                T::Playing => {}
            },
            Msg::Stop => {
                if self.transport.state() == T::Playing {
                    self.transport.pause();
                }
            }
            Msg::Spp(sixteenths) => {
                let t = u32::from(sixteenths) * ppq / 4;
                let running = self.transport.state() == T::Playing;
                // The position counts from a stop: a paused playback would resume where it paused.
                self.transport.stop();
                self.ext_position(t);
                if running {
                    self.start_playback();
                }
            }
            _ => {}
        }
        self.invalidate();
    }

    /// Puts the song position (SONG) or the play-start marker (PAT) at `t` without restarting.
    fn ext_position(&mut self, t: u32) {
        let s = &mut self.state;
        if s.song_mode {
            s.playlist.pos = t;
            crate::init::apply(s);
        } else {
            s.piano.marker = t;
        }
    }

    /// The external clock's tempo and the status line (spec §8).
    fn ext_sync_tick(&mut self) {
        let st = self.midi.ext_status();
        let text = st.text();
        if self.state.midi.status != text {
            self.state.midi.status = text;
            if self.state.settings.open && self.state.settings.tab == crate::views::settings::MIDI {
                self.invalidate();
            }
        }
        if !Switch::Remote.on() { return; }
        let Some(bpm) = st.tempo else { return };
        let bpm = (bpm * 100.0).round() / 100.0;
        let due = self.midi_play.tempo_at.is_none_or(|t| t.elapsed() >= TEMPO_EVERY);
        if due && (bpm - self.state.tempo).abs() > TEMPO_STEP {
            self.midi_play.tempo_at = Some(Instant::now());
            self.set_tempo(bpm);
        }
    }

    /// Master sync (spec §7): the outputs with Send master sync while Enable MIDI output and master sync are on; and
    /// while Enable MIDI output is on, the outputs with a port, for Lemon MIDI Out (spec: plugins/midi-out.md §6.4).
    fn midi_out_tick(&mut self) {
        let send = Switch::Output.on() && Switch::MasterSync.on();
        let sync = if send {
            self.midi
                .outputs
                .iter()
                .filter_map(|name| {
                    let c = cfg::output(name);
                    c.sync.then(|| (name.clone(), c.notes_off))
                })
                .collect()
        } else {
            Vec::new()
        };
        if !Switch::Output.on() || !Switch::Remote.on() {
            self.midi_play.surface_frames.clear();
            self.midi_play.surface_frame_at = None;
        } else if self.midi_play.surface_frame_at.is_none_or(|at| at.elapsed() >= Duration::from_millis(40)) {
            self.midi_play.surface_frames = self.controller_frames();
            self.midi_play.surface_frame_at = Some(Instant::now());
        }
        let (mut ports, mut ports_off) = (Vec::new(), Vec::new());
        if Switch::Output.on() {
            for name in &self.midi.outputs {
                let c = cfg::output(name);
                if let Some(p) = c.port {
                    ports.push((name.clone(), p));
                    if c.notes_off {
                        ports_off.push(name.clone());
                    }
                }
            }
        }
        let c = crate::midi_out::Config {
            sync,
            synths: if Switch::Output.on() { crate::hardware_synth::outputs(&self.state.project) } else { Vec::new() },
            surfaces: self.midi_play.surface_frames.clone(),
            ports,
            ports_off,
            kind: crate::midi_out::SyncKind::of(prefs::index(&prefs::SYNC_TYPE)),
            offset_ms: cfg::offset(Offset::MasterSync),
            ppq: self.state.project.ppq.max(1),
            tempo: self.state.tempo,
        };
        self.midi_out.configure(c);
    }

    /// After an export: all notes off to the outputs that want it (spec §2).
    pub(crate) fn midi_after_export(&mut self) {
        if Switch::Output.on() {
            self.midi_out.notes_off();
        }
    }
}

/// Settings > MIDI's controls (`views::midi_page`) and the OPTIONS menu's MIDI switches.
impl App {
    /// Settings > MIDI opened: the device lists are read again (spec §1).
    pub(crate) fn midi_page_opened(&mut self) {
        self.state.midi.learning = None;
        self.midi_refresh(false);
    }

    fn midi_list_scroll(&mut self, input: bool, rows: i32) -> bool {
        use crate::views::midi_page::{IN_ROWS, OUT_ROWS};
        let p = &mut self.state.midi;
        let (top, max) = if input {
            (&mut p.input_top, p.inputs.len().saturating_sub(IN_ROWS))
        } else {
            (&mut p.output_top, p.outputs.len().saturating_sub(OUT_ROWS))
        };
        let next = top.saturating_add_signed(rows as isize).min(max);
        if next == *top { return false; }
        *top = next;
        self.invalidate();
        true
    }

    pub(crate) fn midi_page_act(&mut self, m: MAct) {
        let p = &self.state.midi;
        let out = p.selected_output().cloned();
        let inp = p.selected_input().map(|i| i.name.clone());
        match m {
            MAct::View(advanced) => {
                self.state.midi.advanced = advanced;
                self.state.midi.learning = None;
                self.state.midi.curve = None;
                self.state.settings.scroll = 0.0;
            }
            MAct::ToggleController(i) => {
                if let Some(name) = p.inputs.get(i).map(|d| d.name.clone()) {
                    self.midi_enable(&name);
                }
            }
            MAct::Output(i) => self.state.midi.output = i,
            MAct::Input(i) | MAct::Power(i) => {
                let Some(name) = p.inputs.get(i).map(|d| d.name.clone()) else { return };
                if p.input != i {
                    self.state.midi.learning = None;
                    self.state.midi.trace.clear();
                }
                self.state.midi.input = i;
                if matches!(m, MAct::Power(_)) {
                    self.midi_enable(&name);
                }
            }
            MAct::Enable => {
                if let Some(name) = inp {
                    self.midi_enable(&name);
                }
            }
            MAct::ListScroll(input, rows) => { self.midi_list_scroll(input, i32::from(rows)); }
            MAct::Preset(save) => {
                if let Some(device) = inp {
                    self.state.midi.learning = None;
                    self.controller_preset_dialog(device, save);
                }
            }
            MAct::Monitor => {
                self.state.midi.monitor = !p.monitor;
                self.state.midi.trace.clear();
            }
            MAct::InputRole => {
                let Some(device) = inp else { return };
                self.midi_release_all();
                self.state.midi.learning = None;
                self.midi_play.transport_held.retain(|(dev, _)| dev.as_ref() != device);
                crate::controller::set_role(&device, crate::controller::role(&device).next());
                self.midi_play.surface_touched.remove(device.as_str());
                self.midi_play.surface_frame_at = None;
            }
            MAct::OneShot => {
                let Some(device) = inp else { return };
                self.midi_play.transport_held.retain(|(dev, _)| dev.as_ref() != device);
                crate::controller::set_one_shot(&device, !crate::controller::one_shot(&device));
            }
            MAct::PairOutput(on) => {
                let Some(device) = inp else { return };
                if on && out.is_none() { return; }
                if on && p.inputs.iter().any(|other| other.name != device
                    && crate::controller::feedback_output(&other.name) == out)
                {
                    self.state.message = Some("That feedback output is already paired with another MIDI input.".into());
                } else {
                    crate::controller::set_feedback_output(&device, if on { out.as_deref() } else { None });
                    self.midi_play.surface_frame_at = None;
                }
            }
            MAct::Learn(action) => {
                let Some(device) = inp else { return };
                if !p.selected_input().is_some_and(|i| i.open) || !Switch::Remote.on()
                    || crate::controller::role(&device) == crate::controller::Role::Instrument
                { return; }
                let target = (device, action);
                if p.learning.as_ref() == Some(&target) {
                    self.state.midi.learning = None;
                } else {
                    self.state.midi.learning = Some(target);
                }
            }
            MAct::ClearBinding(action) => {
                let Some(device) = inp else { return };
                self.state.midi.learning = None;
                self.clear_transport_binding(&device, action);
            }
            MAct::OutSync | MAct::OutNotesOff => {
                let Some(name) = out else { return };
                let mut c = cfg::output(&name);
                let (what, on) = if m == MAct::OutSync {
                    c.sync = !c.sync;
                    ("Send master sync", c.sync)
                } else {
                    c.notes_off = !c.notes_off;
                    ("Send all notes off", c.notes_off)
                };
                cfg::set_output(&name, c);
                let mut msg = format!("{name}: {what} {}", if on { "on" } else { "off" });
                if m == MAct::OutSync && on && !(Switch::MasterSync.on() && Switch::Output.on()) {
                    msg.push_str(" (OPTIONS > Enable MIDI master sync is off)");
                }
                self.state.message = Some(msg);
            }
            MAct::Curve(of) => self.state.midi.curve = Some(CurveEdit { of, curve: cfg::curve(of) }),
            MAct::CurveClose => self.state.midi.curve = None,
            MAct::CurveReset => {
                if let Some(e) = self.state.midi.curve.as_mut() {
                    e.curve = cfg::Curve::LINE;
                }
            }
            MAct::CurveAccept => {
                if let Some(e) = self.state.midi.curve.take() {
                    cfg::set_curve(e.of, e.curve);
                    self.state.message = Some(format!("{}: kept", e.of.title()));
                }
            }
            MAct::CurveHandle(i) => self.drag = Some(crate::app::Drag::MidiCurve(i)),
            MAct::ExtSync(x, y) => return self.ext_sync_menu(x, y),
            MAct::CurveBody | MAct::OutPort | MAct::InPort | MAct::Offset(_) => {
                if m.is_value() {
                    self.drag = Some(crate::app::Drag::MidiBox { part: m, y0: self.mouse.1, steps: 0 });
                }
            }
        }
        self.invalidate();
    }

    /// A curve handle dragged to `y` (`Drag::MidiCurve`).
    pub(crate) fn midi_curve_drag(&mut self, which: u8, y: f32) {
        let win = crate::views::settings::rect(&self.state);
        let (_, graph, ..) = crate::views::midi_page::curve_rects(win);
        if let Some(e) = self.state.midi.curve.as_mut() {
            e.curve = crate::views::midi_page::drag_handle(graph, e.curve, which, y);
            self.invalidate();
        }
    }

    /// Switches input `name` on or off; it opens or closes at once (spec §2).
    pub(crate) fn midi_enable(&mut self, name: &str) {
        let mut c = cfg::input(name);
        c.enabled = !c.enabled;
        cfg::set_input(name, c);
        if !c.enabled {
            self.midi_release_all();
        }
        self.midi_refresh(false);
        let failed = self.state.midi.inputs.iter().any(|i| i.name == name && i.failed);
        self.state.message = Some(match (c.enabled, failed) {
            (true, true) => format!("{name}: in use by another program"),
            (true, false) => format!("{name}: enabled"),
            (false, _) => format!("{name}: off"),
        });
    }

    /// The wheel (or a drag, or right-click with `reset`) on a value box of the page: `steps` up or down.
    pub(crate) fn midi_page_wheel(&mut self, m: MAct, steps: i32) -> bool {
        match m {
            MAct::Input(_) | MAct::Power(_) | MAct::ListScroll(true, _) => self.midi_list_scroll(true, -steps),
            MAct::Output(_) | MAct::ListScroll(false, _) => self.midi_list_scroll(false, -steps),
            m if m.is_value() => {
                self.midi_page_step(m, Some(steps));
                true
            }
            _ => false,
        }
    }

    pub(crate) fn midi_page_reset(&mut self, m: MAct) {
        self.midi_page_step(m, None);
    }

    fn midi_page_step(&mut self, m: MAct, steps: Option<i32>) {
        // "---" sits below 0.
        let port = |p: Option<u8>| -> Option<u8> {
            let s = steps?;
            let n = p.map_or(-1, i32::from) + s;
            (n >= 0).then(|| n.min(255) as u8)
        };
        let p = &self.state.midi;
        let msg = match m {
            MAct::OutPort => {
                let Some(name) = p.selected_output().cloned() else { return };
                let mut c = cfg::output(&name);
                c.port = port(c.port);
                cfg::set_output(&name, c);
                format!("{name}: port {}", c.port.map_or_else(|| "---".into(), |p| p.to_string()))
            }
            MAct::InPort => {
                let Some(name) = p.selected_input().map(|i| i.name.clone()) else { return };
                let mut c = cfg::input(&name);
                c.port = port(c.port);
                cfg::set_input(&name, c);
                format!("{name}: port {}", c.port.map_or_else(|| "---".into(), |p| p.to_string()))
            }
            MAct::Offset(o) => {
                let v = steps.map_or(0, |s| cfg::offset(o) + s);
                cfg::set_offset(o, v);
                let what = if o == Offset::MasterSync { "Master sync offset" } else { "External sync offset" };
                format!("{what}: {} ms", cfg::offset(o))
            }
            _ => return,
        };
        self.state.message = Some(msg);
        self.invalidate();
    }

    /// External clock sync's menu: Off and the input devices (spec §8).
    fn ext_sync_menu(&mut self, x: f32, y: f32) {
        use crate::playlist::{Cmd, Mark, PItem, Popup};
        let now = cfg::ext_sync();
        let mut items = vec![PItem::new("Off", Cmd::MidiExt(None)).mark(Mark::Radio(now.is_none()))];
        for d in &self.state.midi.inputs {
            let on = now.as_deref() == Some(d.name.as_str());
            let it = PItem::new(d.name.clone(), Cmd::MidiExt(Some(d.name.clone()))).mark(Mark::Radio(on));
            items.push(if cfg::input(&d.name).enabled { it } else { it.off() });
        }
        self.state.playlist.popup = Some(Popup { x, y: y + 1.0, items, sub: None, scroll: [0; 2], cascade: Vec::new() });
        self.invalidate();
    }

    /// External clock sync chosen (`Cmd::MidiExt`).
    pub(crate) fn set_ext_sync(&mut self, device: Option<String>) -> Option<String> {
        if cfg::ext_sync() != device { self.midi_play.pending.clear(); }
        cfg::set_ext_sync(device.as_deref());
        self.midi.set_ext_sync(device.as_deref());
        self.invalidate();
        Some(format!("External clock sync: {}", device.as_deref().unwrap_or("Off")))
    }

    /// An OPTIONS menu MIDI switch (spec §5).
    pub(crate) fn toggle_midi_switch(&mut self, sw: Switch) {
        let on = !sw.on();
        sw.set(on);
        if sw == Switch::Remote && !on {
            self.state.midi.learning = None;
            self.midi_play.transport_held.clear();
            self.midi_play.pending.clear();
            self.midi_release_all();
        }
        self.state.message = Some(format!("{}: {}", sw.label(), if on { "on" } else { "off" }));
        self.invalidate();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_keys_from_48() {
        assert_eq!([48, 50, 52, 53, 55, 57, 59, 60].map(white_index), [0, 1, 2, 3, 4, 5, 6, 7].map(Some));
        assert_eq!((white_index(49), white_index(47), white_index(62)), (None, None, Some(8)));
    }

    #[test]
    fn velocity_links() {
        assert_eq!([1, 32, 64, 100, 127].map(mod_of), [2, 64, 128, 199, 253]);
        assert_eq!(linked(90), (90, Extra::default()), "Velocity is the default");
        prefs::set_choice(&prefs::VELOCITY_LINK, 2);
        assert_eq!(linked(64), (100, Extra { mod_x: Some(128), ..Extra::default() }));
        prefs::set_choice(&prefs::VELOCITY_LINK, 0);
        assert_eq!(linked(20).0, 100);
        prefs::set_choice(&prefs::RELEASE_LINK, 0);
        assert_eq!(release_of(10), 64);
    }

    #[test]
    fn driver_wake_dispatches_midi_before_the_regular_tick_and_respects_pending_changes() {
        crate::transport::headless();
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        let source = |msg| Ev { arrived: None, dev: "Test keyboard".into(), msg };

        app.state.retimed = true;
        app.midi.queue_for_test(source(on(60)));
        app.service_midi_input();
        assert!(app.midi_play.held.is_empty(), "the project edit must be processed first");
        app.state.retimed = false;
        app.service_midi_input();
        assert_eq!(app.midi_play.held.len(), 1);
        assert_eq!(app.midi_play.held[0].play, 60);

        app.midi_tick();
        assert_eq!(app.midi_play.held.len(), 1, "the next regular tick must not replay the note");
        app.midi.queue_for_test(source(off(60)));
        app.service_midi_input();
        assert!(app.midi_play.held.is_empty());
    }

    #[test]
    fn delayed_midi_batch_crosses_song_tempo_change() {
        crate::transport::headless();
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        app.state.tempo = 120.;
        app.state.project.tempo = Some(120.);
        app.state.song_mode = true;
        crate::playlist::arr_mut(&mut app.state).timeline.tempo = vec![os_model::timeline::TempoPoint {
            tick: 96, bpm: 60., ramp: false, ramp_end: None,
        }];
        app.transport.pretend_at(144., true);
        app.state.rec.armed = true;
        crate::piano::pattern_mut(&mut app.state).notes.clear();
        let now = Instant::now();
        // Tick 144 is 1 s into the song. The note spans 0.375 to 0.75 s.
        for (msg, age) in [(on(60), 625), (off(60), 250)] {
            app.midi.queue_for_test(Ev { dev: "Test keyboard".into(), msg,
                arrived: Some(now - Duration::from_millis(age)) });
        }
        app.service_midi_input();
        let n = &crate::piano::notes(&app.state)[0];
        assert!((70..=73).contains(&n.position), "start {}", n.position);
        assert!((46..=50).contains(&n.length), "duration {}", n.length);
        assert!(app.midi_play.arrival.is_none());
    }

    #[test]
    fn delayed_midi_batch_preserves_duration_and_clears_timestamp() {
        crate::transport::headless();
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        app.state.project.ppq = 96;
        app.state.tempo = 120.;
        app.transport.pretend_at(192., false);
        app.state.rec.armed = true;
        crate::piano::pattern_mut(&mut app.state).notes.clear();
        let now = Instant::now();
        for (msg, age) in [(on(60), 250), (off(60), 125)] {
            app.midi.queue_for_test(Ev { dev: "Test keyboard".into(), msg,
                arrived: Some(now - Duration::from_millis(age)) });
        }
        app.service_midi_input();
        let n = &crate::piano::notes(&app.state)[0];
        assert!((23..=25).contains(&n.length), "duration {}", n.length);
        assert!(app.midi_play.arrival.is_none());
    }

    #[test]
    fn harmony_midi_snaps_heard_and_recorded_notes_and_releases_original_keys() {
        let mut app=App::new(None);app.state.session.project=crate::locked::Locked::new(crate::app::test_project());
        app.state.piano.harmony.midi_snap=true;
        app.transport.pretend_at(0.,false);app.toggle_record();
        app.midi_notes(vec![on(61),on(60)]);
        assert_eq!(app.midi_play.held.len(),2);assert!(app.midi_play.held.iter().all(|h|h.play==60));
        app.state.piano.harmony.root=2; // release still uses mapped pitch captured at note-on
        app.transport.pretend_at(96.,false);app.midi_notes(vec![off(61)]);
        assert_eq!(app.midi_play.held.len(),1);assert_eq!(app.midi_play.held[0].play,60);
        app.midi_notes(vec![off(60)]);assert!(app.midi_play.held.is_empty());
        assert!(crate::piano::notes(&app.state).iter().any(|n|n.key==60&&n.length>0));
        assert!(!crate::piano::notes(&app.state).iter().any(|n|n.key==61));
    }

    #[test]
    fn keyboard_performance_records_reopens_undoes_and_exports() {
        use crate::record::Opt;
        use os_model::ControlPoint;
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        app.state.selected_channel = 0;
        let pattern = app.state.pattern;
        let bar = app.state.project.bar_ticks();
        crate::playlist::arr_mut(&mut app.state).clips.clear();
        crate::piano::pattern_mut(&mut app.state).controls.clear();
        app.state.rec.armed = true;
        crate::mixer_recording::flag(Opt::Notes, true);
        crate::mixer_recording::flag(Opt::Automation, false);
        app.transport.pretend_at(f64::from(bar), true);
        app.midi_notes(vec![cc(1, 2)]);
        assert!(crate::piano::controls(&app.state).is_empty());
        crate::mixer_recording::flag(Opt::Automation, true);
        app.midi_notes(vec![on(60), cc(1, 95), cc(21, 27)]);
        let later = vec![Msg::Bend { ch: 2, v: 10003 }, Msg::Poly { ch: 2, key: 60, v: 57 },
            Msg::Pressure { ch: 2, v: 34 }, Msg::Program { ch: 2, p: 11 }, cc(64, 127), off(60), cc(64, 0)];
        app.transport.pretend_at(f64::from(bar + 24), true);
        app.midi_notes(later);
        app.end_take();

        let file = os_flp::project::create(&app.state.project).unwrap().to_bytes().unwrap();
        let project = os_flp::project::load(&os_flp::FlpFile::parse(&file).unwrap()).unwrap();
        let points = &project.pattern(pattern).unwrap().controls;
        let decoded: Vec<_> = points.iter().map(|c|
            (c.position, ControlPoint::performance_bytes(c.param(), c.value).unwrap())).collect();
        assert_eq!(decoded, [(0, [0xb0,1,95]), (0, [0xb0,21,27]), (24, [0xe0,19,78]),
            (24, [0xa0,60,57]), (24, [0xd0,34,0]), (24, [0xc0,11,0]), (24, [0xb0,64,127]), (24, [0xb0,64,0])]);
        assert!(project.pattern(pattern).unwrap().notes.iter().any(|n| n.key == 60 && n.length > 0));
        for (file, offset) in [(crate::midi_file::pattern_file(&project, pattern, 0, 120.), 0),
            (crate::midi_file::project_file(&project, true, pattern, 120.), bar)] {
            let file = os_smf::read(&os_smf::write(&file)).unwrap();
            assert!(file.tracks.iter().flat_map(|t| &t.events).any(|e| e.tick == offset + 24 &&
                matches!(e.kind, os_smf::Kind::PitchBend { value: 1811, .. })));
        }
        crate::history::undo(&mut app.state);
        assert!(crate::piano::controls(&app.state).is_empty());
        crate::history::redo(&mut app.state);
        assert_eq!(crate::piano::controls(&app.state), points);
    }

    #[test]
    fn keyboard_performance_controller_only_pass_keeps_destination_and_length() {
        use crate::record::Opt;
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        app.state.selected_channel = 1;
        let bar = app.state.project.bar_ticks();
        app.state.rec.armed = true;
        crate::mixer_recording::flag(Opt::Notes, false);
        crate::mixer_recording::flag(Opt::Automation, true);
        app.transport.pretend_at(f64::from(2 * bar), false);
        app.midi_notes(vec![cc(22, 100)]);
        app.end_take();
        assert!(crate::piano::notes(&app.state).is_empty());
        assert_eq!(app.state.project.pattern_length(app.state.pattern), 3 * bar);
        let point = os_model::ControlPoint::performance(2 * bar, 1, [0xb0, 22, 100]);
        assert_eq!(crate::piano::controls(&app.state), &[point]);
        let file = crate::midi_file::project_file(&app.state.project, false, app.state.pattern, 120.);
        assert_eq!(file.tracks.len(), 2);
        let mut project = app.state.project.clone();
        project.reorder_channels(&[1, 0]);
        assert_eq!(project.pattern(app.state.pattern).unwrap().controls[0].channel(), 0);
        app.state.rec.armed = false;
        app.midi_notes(vec![cc(22, 0)]);
        assert_eq!(crate::piano::controls(&app.state), &[point]);
    }

    fn on(key: u8) -> Msg {
        Msg::On { ch: 0, key, vel: 100 }
    }

    fn off(key: u8) -> Msg {
        Msg::Off { ch: 0, key, vel: 64 }
    }

    fn cc(n: u8, v: u8) -> Msg {
        Msg::Cc { ch: 0, n, v }
    }

    fn app() -> App {
        let mut app = App::new(None);
        app.state.selected_channel = 0;
        assert!(app.state.project.channels.len() >= 2, "the new project has channels");
        app
    }

    #[test]
    fn chop_slab_notes_keep_recording_and_release_after_channel_change() {
        let mut a=app();a.plugins=crate::plugins::Plugins::builtins();
        let idx=a.plugins.index_of("ML Chop").unwrap();a.plugins.create(0,idx).unwrap();
        let state=a.plugins.state(0).unwrap();let mut j:serde_json::Value=serde_json::from_slice(&state[8..]).unwrap();
        let doc=lemon_chop::params::Document{slab:true,..Default::default()};j["fields"]["chop-document"]=serde_json::json!(serde_json::to_string(&doc).unwrap());
        let body=serde_json::to_vec(&j).unwrap();let mut state=(body.len() as u64).to_le_bytes().to_vec();state.extend(body);a.plugins.create_with(0,idx,Some(&state)).unwrap();
        let ev=|msg|Ev{arrived:None,dev:std::sync::Arc::from("SLAB"),msg};
        a.midi_events(vec![ev(Msg::On{ch:7,key:12,vel:100})]);
        assert_eq!(a.midi_play.held.len(),1);assert_eq!(a.midi_play.held[0].play,36);
        a.state.selected_channel=1;a.midi_events(vec![ev(Msg::Off{ch:7,key:12,vel:0})]);assert!(a.midi_play.held.is_empty());
        a.state.selected_channel=0;a.midi_events(vec![ev(Msg::On{ch:0,key:81,vel:127})]);assert!(a.midi_play.held.is_empty(),"controller undo must not become a recorded note");
    }

    /// spec §3 Foot pedal controls note off.
    fn input(app: &mut App, dev: &str, bytes: [u8; 3]) {
        app.midi_events(vec![Ev { dev: dev.into(), arrived: None, msg: crate::midi_in::parse(&bytes).unwrap() }]);
    }

    #[test]
    fn midi_guard_panic_clears_queued_attacks_clock_and_pitch() {
        let mut a = app();
        a.midi_notes(vec![Msg::Bend { ch: 0, v: 15000 }, cc(64, 127), on(65)]);
        a.midi.queue_for_test(Ev { dev: "Test".into(), arrived: None, msg: on(60) });
        a.midi_play.pending.push_back((Instant::now(), Msg::Start));
        a.key(&winit::keyboard::Key::Character("h".into()), true, false);
        assert!(a.midi_play.pending.is_empty());
        assert!(a.midi_play.bend_row.is_none());
        assert!(a.midi_play.pedals.is_empty());
        a.service_midi_input();
        assert!(a.midi_play.held.is_empty());
    }

    #[test]
    fn midi_guard_independent_keys_and_recording() {
        let mut a = app();
        *a.state.project = crate::app::test_project();
        crate::piano::pattern_mut(&mut a.state).notes.clear();
        a.state.rec.armed = true;
        crate::mixer_recording::flag(crate::record::Opt::Notes, true);
        crate::settings_file::set_flag("rec_q_start", false);
        crate::settings_file::set_flag("rec_q_end", false);
        a.transport.pretend_at(0., false);
        input(&mut a, "Keys", [0x90, 60, 100]);
        a.state.selected_channel = 1;
        a.transport.pretend_at(12., false);
        input(&mut a, "Pads", [0x90, 60, 80]);
        input(&mut a, "Pads", [0x91, 60, 80]);
        assert_eq!(a.midi_play.lit().collect::<Vec<_>>(), [(0, 60), (1, 60), (1, 60)]);
        a.transport.pretend_at(24., false);
        input(&mut a, "Pads", [0x91, 60, 0]);
        assert_eq!(a.midi_play.lit().count(), 2);
        input(&mut a, "Pads", [0x80, 60, 64]);
        assert_eq!(a.midi_play.lit().collect::<Vec<_>>(), [(0, 60)]);
        a.transport.pretend_at(48., false);
        input(&mut a, "Keys", [0x80, 60, 64]);
        a.end_take();
        assert!(a.midi_play.held.is_empty());
        assert!(crate::piano::pattern_mut(&mut a.state).notes.iter().any(|n| n.channel == 0 && n.key == 60 && n.length == 48));
    }

    #[test]
    fn midi_guard_pedal_is_local_and_tracks_original_instrument() {
        let mut a = app();
        *a.state.project = crate::app::test_project();
        crate::piano::pattern_mut(&mut a.state).controls.clear();
        a.state.rec.armed = true;
        crate::mixer_recording::flag(crate::record::Opt::Automation, true);
        a.transport.pretend_at(0., false);
        input(&mut a, "Keys", [0xb0, 64, 127]);
        a.midi_notes(vec![on(65), off(65)]);
        input(&mut a, "Keys", [0x91, 66, 100]);
        input(&mut a, "Keys", [0x81, 66, 64]);
        assert!(a.midi_play.held.is_empty());
        input(&mut a, "Keys", [0x90, 60, 80]);
        input(&mut a, "Keys", [0x80, 60, 64]);
        a.state.selected_channel = 1;
        a.transport.pretend_at(36., false);
        input(&mut a, "Keys", [0xb0, 64, 0]);
        assert!(a.midi_play.held.is_empty());
        a.end_take();
        let points = &crate::piano::pattern_mut(&mut a.state).controls;
        assert!(points.iter().any(|c| c.channel() == 0 && c.param() == os_model::ControlPoint::SUSTAIN && c.value == 0 && c.position == 36));
    }

    #[test]
    fn midi_guard_layered_splits_hold_and_release_each_route() {
        use os_model::{midi_patch::{Filter, Link, Source}, modulation::Owner};
        let mut a = app();
        let link = |low, high| Link { from: Source::Device("Test".into()),
            to: Owner::Channel(a.state.project.channels[0].index), filter: Filter { low, high, ..Default::default() } };
        a.state.project.midi_links = vec![link(0, 59), link(60, 127)];
        a.midi_notes(vec![cc(64, 127), on(48), on(72), off(48), off(72)]);
        assert_eq!(a.midi_play.held.len(), 2);
        a.midi_notes(vec![cc(64, 0)]);
        assert!(a.midi_play.held.is_empty());
        a.midi_notes(vec![on(48), on(72), cc(123, 0)]);
        assert!(a.midi_play.held.is_empty());
    }

    #[test]
    fn midi_guard_reset_and_channel_mode_release() {
        let mut a = app();
        a.midi_notes(vec![on(60), cc(64, 127), off(60), on(65), cc(121, 0)]);
        assert_eq!(a.midi_play.held.len(), 1);
        input(&mut a, "Other", [0x90, 67, 100]);
        a.midi_notes(vec![cc(64, 127), cc(123, 0)]);
        assert_eq!(a.midi_play.held.len(), 2);
        assert_eq!(a.midi_play.lit().collect::<Vec<_>>(), [(0, 67)]);
        a.midi_notes(vec![cc(64, 0)]);
        assert_eq!(a.midi_play.held.len(), 1);
        a.midi_notes(vec![cc(64, 127), on(60), off(60), cc(120, 0)]);
        assert_eq!(a.midi_play.held.len(), 1);
        a.midi_release_all();
        assert!(a.midi_play.held.is_empty());
    }

    #[test]
    fn midi_guard_selection_change_to_mpe_does_not_swallow_release() {
        let mut a = app();
        a.midi_notes(vec![on(60)]);
        a.state.selected_channel = 1;
        let id = a.state.project.channels[1].index;
        a.state.project.mpe.set_config(id, os_model::mpe::Config { enabled: true, ..Default::default() });
        a.midi_notes(vec![off(60)]);
        assert!(a.midi_play.held.is_empty());
    }

    #[test]
    fn midi_guard_momentary_mute_restored_on_disconnect() {
        let mut a = app();
        prefs::set_number(&prefs::MUTING_CHANNEL, 4);
        prefs::set_check(&prefs::TOGGLE_ON_RELEASE, true);
        let before = a.state.project.channels[0].enabled;
        input(&mut a, "Keys", [0x93, 48, 100]);
        assert_ne!(a.state.project.channels[0].enabled, before);
        a.midi_release_all();
        assert_eq!(a.state.project.channels[0].enabled, before);
    }

    #[test]
    fn the_foot_pedal_holds_released_keys() {
        let mut app = app();
        app.midi_notes(vec![on(60), off(60)]);
        assert!(app.midi_play.held.is_empty());
        app.midi_notes(vec![cc(64, 127), on(60), off(60)]);
        assert_eq!(app.midi_play.held.len(), 1, "held by the pedal");
        assert_eq!(app.midi_play.lit().count(), 0, "not lit: the key is up");
        app.midi_notes(vec![on(60)]);
        assert_eq!(app.midi_play.held.len(), 1, "struck again: the earlier note ended");
        app.midi_notes(vec![off(60), cc(64, 0)]);
        assert!(app.midi_play.held.is_empty(), "the pedal's release ends it");
        // Off: the pedal goes to the instrument and the keys end at once.
        prefs::set_check(&prefs::FOOT_PEDAL, false);
        app.midi_notes(vec![cc(64, 127), on(62), off(62)]);
        assert!(app.midi_play.held.is_empty());
    }

    /// spec §3: the omni preview and generator muting channels.
    #[test]
    fn special_channels() {
        let mut app = app();
        prefs::set_number(&prefs::OMNI_CHANNEL, 3);
        app.midi_notes(vec![Msg::On { ch: 2, key: 50, vel: 90 }]);
        let h = app.midi_play.held[0];
        assert_eq!((h.row, h.play), (1, 60), "white key 50 previews channel 2 at C5");
        app.midi_notes(vec![Msg::Off { ch: 2, key: 50, vel: 64 }, Msg::On { ch: 2, key: 49, vel: 90 }]);
        assert!(app.midi_play.held.is_empty(), "black keys do nothing");
        prefs::set_number(&prefs::MUTING_CHANNEL, 4);
        let was = app.state.project.channels[0].enabled;
        app.midi_notes(vec![Msg::On { ch: 3, key: 48, vel: 90 }, Msg::Off { ch: 3, key: 48, vel: 64 }]);
        assert_eq!(app.state.project.channels[0].enabled, !was, "toggled");
        prefs::set_check(&prefs::TOGGLE_ON_RELEASE, true);
        app.midi_notes(vec![Msg::On { ch: 3, key: 48, vel: 90 }]);
        assert_eq!(app.state.project.channels[0].enabled, was);
        app.midi_notes(vec![Msg::Off { ch: 3, key: 48, vel: 64 }]);
        assert_eq!(app.state.project.channels[0].enabled, !was, "momentary");
        assert!(app.midi_play.held.is_empty(), "nothing played on the selected channel");
    }

    /// spec §5: remote control off ignores every message.
    #[test]
    fn disabling_remote_releases_momentary_mutes() {
        let mut app = app();
        prefs::set_number(&prefs::MUTING_CHANNEL, 4);
        prefs::set_check(&prefs::TOGGLE_ON_RELEASE, true);
        let before = app.state.project.channels[0].enabled;
        app.midi_notes(vec![Msg::On { ch: 3, key: 48, vel: 90 }]);
        assert_ne!(app.state.project.channels[0].enabled, before);
        app.toggle_midi_switch(Switch::Remote);
        assert_eq!(app.state.project.channels[0].enabled, before);
        app.toggle_midi_switch(Switch::Remote);
        app.midi_notes(vec![Msg::Off { ch: 3, key: 48, vel: 64 }]);
        assert_eq!(app.state.project.channels[0].enabled, before);
    }

    #[test]
    fn remote_control_off() {
        let mut app = app();
        app.toggle_midi_switch(Switch::Remote);
        app.midi_notes(vec![on(60)]);
        assert!(app.midi_play.held.is_empty());
        app.toggle_midi_switch(Switch::Remote);
        app.midi_notes(vec![on(60)]);
        assert_eq!(app.midi_play.held.len(), 1);
    }

    /// ui/remote-control.md: the box's auto accept, a link driving its knob, pickup, Multilink.
    #[test]
    fn controller_links() {
        use crate::knobs::KnobId;
        use crate::remote::RCmd;
        use crate::typein::Target;
        let mut app = app();
        let vol = Target::Knob(KnobId::ChanVol(0));
        app.remote_cmd(RCmd::Link(vol));
        assert!(app.state.link_box.is_some());
        app.midi_notes(vec![cc(21, 5)]);
        assert!(app.state.link_box.is_none(), "auto accepted");
        assert_eq!(crate::remote::link_of(vol).map(|l| (l.ch, l.cc)), Some((0, 21)));
        app.midi_notes(vec![cc(21, 127)]);
        assert!((app.state.knob(KnobId::ChanVol(0)) - 1.0).abs() < 1e-4);
        app.midi_notes(vec![cc(21, 0)]);
        assert!(app.state.knob(KnobId::ChanVol(0)).abs() < 1e-4);
        // Pickup: after a change elsewhere the controller waits until it crosses the knob.
        prefs::set_check(&prefs::PICKUP, true);
        app.state.set_knob(KnobId::ChanVol(0), 0.5);
        app.midi_notes(vec![cc(21, 10), cc(21, 30)]);
        assert!((app.state.knob(KnobId::ChanVol(0)) - 0.5).abs() < 1e-4, "not picked up yet");
        app.midi_notes(vec![cc(21, 80)]);
        assert!((app.state.knob(KnobId::ChanVol(0)) - 80.0 / 127.0).abs() < 1e-4, "crossed: taken over");
        // Multilink: knobs queued in order, then the next unlinked controllers.
        let pan = Target::Knob(KnobId::ChanPan(1));
        app.toggle_multilink();
        app.multilink_knob(pan);
        app.multilink_knob(Target::Knob(KnobId::MasterVol));
        app.midi_notes(vec![cc(30, 64), cc(31, 64)]);
        assert_eq!(crate::remote::link_of(pan).map(|l| l.cc), Some(30));
        assert_eq!(crate::remote::link_of(Target::Knob(KnobId::MasterVol)).map(|l| l.cc), Some(31));
        assert!(!app.state.multilink.on, "the queue is empty: off");
        // An unlinked controller goes to the instrument; Remove link drops the link.
        assert!(!app.remote_cc("Test", 0, 99, 1));
        app.remote_cmd(RCmd::Unlink(pan));
        assert!(crate::remote::link_of(pan).is_none());
    }
    /// Master sync to a real loopback port (loopMIDI's "LemonKeys" here): Start, then clocks at 24 a quarter, then Stop
    /// (needs the port and an audio device): `cargo test -p os-app master_clock_loopback -- --ignored`.
    #[test]
    #[ignore]
    fn master_clock_loopback() {
        use std::sync::{Arc, Mutex};
        let mut app = App::new(None);
        app.midi = crate::midi_in::MidiIn::open(|| {}, || {});
        app.midi_out = crate::midi_out::MidiOut::start(app.transport.watch());
        let name = app.midi.outputs.iter().find(|n| n.contains("LemonKeys")).cloned().expect("a LemonKeys output");
        let input = midir::MidiInput::new("AQUILA clock test").unwrap();
        let port = input.ports().into_iter().find(|p| input.port_name(p).is_ok_and(|n| n.contains("LemonKeys")));
        let got: Arc<Mutex<Vec<u8>>> = Arc::default();
        let sink = got.clone();
        let mut input = midir::MidiInput::new("AQUILA clock test").unwrap();
        input.ignore(midir::Ignore::None);
        let _conn = input
            .connect(&port.expect("a LemonKeys input"), "clock", move |_, b, _| sink.lock().unwrap().push(b[0]), ())
            .unwrap();
        cfg::set_output(&name, cfg::OutCfg { sync: true, ..cfg::OutCfg::default() });
        Switch::Output.set(true);
        Switch::MasterSync.set(true);
        app.midi_out_tick();
        std::thread::sleep(Duration::from_millis(300));
        app.act(crate::app::Action::Play);
        std::thread::sleep(Duration::from_millis(1000));
        app.act(crate::app::Action::Stop);
        std::thread::sleep(Duration::from_millis(300));
        let got = got.lock().unwrap().clone();
        let clocks = got.iter().filter(|b| **b == 0xf8).count();
        assert!(got.contains(&0xfa) && got.contains(&0xfc), "start and stop: {got:x?}");
        // 1 s at the tempo: 24 clocks a beat.
        let want = app.state.tempo / 60.0 * 24.0;
        assert!((clocks as f64 - want).abs() < want * 0.25, "{clocks} clocks, want about {want}");
    }
}

impl App {
    pub(crate) fn sync_midi_links(&mut self) {
        if self.midi_play.routes == self.state.project.midi_links { return; }
        if self.midi_play.routes.iter().any(|l| matches!(l.from, os_model::midi_patch::Source::Device(_)))
            || self.state.project.midi_links.iter().any(|l| matches!(l.from, os_model::midi_patch::Source::Device(_))) {
            self.midi_release_all();
        }
        self.midi_play.activity.clear();
        self.midi_play.trace.clear();
        self.midi_play.routes.clone_from(&self.state.project.midi_links);
    }

    fn route_device(&mut self, ev: &Ev) -> bool {
        use os_model::{midi_patch::Source, modulation::Owner};
        let (ch, mut raw) = match ev.msg {
            Msg::On{ch,key,vel} => (ch,[0x90,key,vel]),
            Msg::Off{ch,key,vel} => (ch,[0x80,key,vel]),
            Msg::Pressure{ch,..}|Msg::Poly{ch,..}|Msg::Cc{ch,..}|Msg::Program{ch,..}|Msg::Bend{ch,..}
                => (ch,ev.msg.bytes().unwrap()),
            _=>return false,
        };
        raw[0] |= ch;
        let now=Instant::now();
        if let Some(t)=self.midi_play.received.get_mut(ev.dev.as_ref()){*t=now;}
        else{self.midi_play.received.insert(ev.dev.to_string(),now);}
        let mut sent=false;
        for i in 0..self.midi_play.routes.len() {
            let l=&self.midi_play.routes[i];
            if !matches!(&l.from,Source::Device(d) if d==ev.dev.as_ref()) {continue}
            let Owner::Channel(id)=l.to else {continue};
            let Some(row)=self.state.project.channels.iter().position(|c|c.index==id) else {continue};
            let attack = raw[0]&0xf0!=0x80 && !(raw[0]&0xf0==0x90 && raw[2]==0);
            let result=l.filter.apply(raw);
            if attack { self.midi_play.trace.insert(i,(now,raw,u8::from(result.is_some()))); }
            let Some(mut bytes)=result else {continue};
            let duplicate = !matches!(raw[0] & 0xf0, 0x80 | 0x90)
                && self.midi_play.routes[..i].iter().any(|other| {
                    other.from == l.from && other.to == l.to && other.filter.apply(raw) == Some(bytes)
                });
            let expressive = self.state.project.mpe.config(id).enabled;
            if duplicate && !expressive && !matches!(bytes, [0xb0..=0xbf, 64 | 120 | 121 | 123..=127, _]) {
                self.midi_play.trace.insert(i, (now, raw, 2));
                continue;
            }
            let [status,a,b]=bytes;
            self.midi_play.activity.insert(i,now);
            sent=true;
            if expressive {
                if let Some(msg)=crate::midi_in::parse(&bytes) {
                    self.mpe_input_row(&format!("{}#route{}",ev.dev,i),msg,row);
                }
                continue;
            }
            let lane = MidiLane::Route(i, ch);
            let src = Src::Input(lane, raw[1]);
            match status&0xf0 {
                0x90 if b>0=>{
                    let (v,mut extra)=linked(b);
                    extra.channel=Some(id);
                    let play=if self.state.piano.harmony.midi_snap {self.state.piano.harmony.snap(i32::from(a),127)}else{u16::from(a)};
                    self.midi_start(src, row, play, v, extra, 0);
                }
                0x80 | 0x90 => { self.midi_note_off(src, b); }
                0xb0 if a == 64 => self.midi_pedal(lane, row, b, !duplicate),
                0xb0 if matches!(a, 120 | 121 | 123..=127) => self.midi_channel_mode(lane, a, row),
                _=>{
                    // Live rack notes use the instrument's base channel. ML MIDI Out
                    // and ML Hardware Synth select their own outgoing channel.
                    bytes[0]&=0xf0;
                    if bytes[0]==0xe0 {self.midi_play.bends.insert((row,0));}
                    self.sync_live();
                    self.transport.midi(row,bytes,200.);
                    self.record_performance(row,bytes);
                }
            }
        }
        sent
    }
}
