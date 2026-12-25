// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! A silent in-process instrument that sends notes and controllers to numbered project ports. Its menus are the
//! interface's (`os_app::midi_out_instrument`). Lemon's own MIDI Out, which plays FL's plugin of that name to a device
//! port, is `crate::lemon_midi_out`.
use os_engine::instrument::{HostedEffect, Instrument, MidiEvent, TransportInfo};
use os_host::{Descriptor, Format, Kind, Library, ParamInfo, Plugin, SharedPlugin};
use os_model::{Channel, ChannelKind};
use std::path::Path;
use std::sync::{Arc, Mutex};

pub mod lfo;

pub const NAME: &str = "ML MIDI Out";
pub const VISIBILITY: &str = "visible_midi-out-instrument";
const MIDI_CHANNEL: u32 = 0;
const MAX_EVENTS: usize = 1024;

pub fn part_state(channel:u8)->Vec<u8>{lfo::Settings::default().save(channel)}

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

#[cfg(test)]
mod tests {
    use super::*;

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
}
