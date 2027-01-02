// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use crate::midi_in::{Ev, Msg};
use os_engine::{
    Engine, PlayMode, SampleLibrary,
    instrument::{HostedEffect, Instrument, MidiEvent},
};
use std::sync::{Arc, Mutex};
fn fixture() -> App {
    crate::transport::headless();
    let mut a = App::new(None);
    *a.state.project = crate::app::test_project();
    a.state.selected_channel = 0;
    a.state.rack.select_only(0);
    crate::midi_cfg::Switch::Remote.set(true);
    a
}
fn reopen(p: &Project) -> Project {
    let data = os_flp::project::create(p).unwrap().to_bytes().unwrap();
    os_flp::project::load(&os_flp::FlpFile::parse(&data).unwrap()).unwrap()
}
fn device(d: &str, id: u16) -> Link {
    Link {
        from: Source::Device(d.into()),
        to: Owner::Channel(id),
        filter: Filter::default(),
    }
}
#[test]
fn midi_routing_split_layers_record_and_release() {
    let mut a = fixture();
    let mut low = device("Keys", 1);
    low.filter.high = 59;
    low.filter.transpose = 12;
    let mut high = device("Keys", 2);
    high.filter.low = 60;
    high.filter.min = 60;
    high.filter.channel = 3;
    let layer = device("Keys", 3);
    commit(&mut a, vec![low, high, layer, device("Pads", 4)]).unwrap();
    let send = |a: &mut App, d: &str, msg: Msg| a.midi_events(vec![Ev { arrived: None, dev: d.into(), msg }]);
    let on = |key, vel| Msg::On { ch: 2, key, vel };
    let off = |key| Msg::Off {
        ch: 2,
        key,
        vel: 64,
    };
    send(&mut a, "Keys", on(50, 90));
    send(&mut a, "Pads", on(50, 90));
    assert_eq!(
        a.midi_play.lit().collect::<Vec<_>>(),
        [(1, 62), (3, 50), (4, 50)]
    );
    a.state.selected_channel = 4;
    send(&mut a, "Keys", off(50));
    assert_eq!(a.midi_play.lit().collect::<Vec<_>>(), [(4, 50)]);
    send(&mut a, "Keys", on(62, 50));
    assert_eq!(a.midi_play.lit().count(), 2);
    send(&mut a, "Keys", off(62));
    send(&mut a, "Pads", off(50));
    assert_eq!(a.midi_play.lit().count(), 0);
    a.state.rec.armed = true;
    crate::mixer_recording::flag(crate::record::Opt::Notes, true);
    a.transport.pretend_at(0., true);
    send(&mut a, "Keys", on(62, 100));
    assert_eq!(a.midi_play.lit().collect::<Vec<_>>(), [(2, 62), (3, 62)]);
    a.transport.pretend_at(24., true);
    send(&mut a, "Keys", off(62));
    a.end_take();
    assert_eq!(a.state.selected_channel, 4);
    let p = reopen(&a.state.project);
    assert_eq!(p.midi_links, a.state.project.midi_links);
    for id in [2, 3] {
        assert!(
            p.patterns
                .iter()
                .flat_map(|p| &p.notes)
                .any(|n| n.channel == id && n.key == 62)
        );
    }
    send(&mut a, "Keys", on(52, 100));
    commit(&mut a, vec![]).unwrap();
    assert_eq!(a.midi_play.lit().count(), 0);
    send(&mut a, "Keys", on(52, 100));
    assert_eq!(a.midi_play.lit().next(), Some((4, 52)));
}
#[test]
fn midi_routing_presets_cycle_ports_and_remap() {
    let mut a = fixture();
    let src = Source::Plugin(Owner::Channel(0));
    connect(&mut a, src.clone(), Owner::Channel(1)).unwrap();
    assert!(connect(&mut a, src.clone(), Owner::Channel(1)).is_err());
    assert!(connect(&mut a, Source::Plugin(Owner::Channel(1)), Owner::Channel(0)).is_err());
    a.state.project.channels[2].misc.midi.output = Some(0);
    a.state.project.channels[3].misc.midi.input = Some(0);
    assert!(connect(&mut a, Source::Plugin(Owner::Channel(3)), Owner::Channel(2)).is_err());
    presets::save(&a.state, "Test studio").unwrap();
    let saved = presets::all().pop().unwrap();
    commit(&mut a, vec![]).unwrap();
    a.state.project.channels[2].misc.midi.output = None;
    presets::recall(&mut a, &saved).unwrap();
    assert_eq!(a.state.project.channels[2].misc.midi.output, Some(0));
    crate::rack::reorder_state(&mut a.state, &[1, 0, 2, 3, 4]);
    assert_eq!(a.state.project.midi_links[0].to, Owner::Channel(0));
    assert_eq!(
        a.state.project.midi_links[0].from,
        Source::Plugin(Owner::Channel(1))
    );
    assert_eq!(
        reopen(&a.state.project).midi_links,
        a.state.project.midi_links
    );
}
#[derive(Default)]
struct Receiver(Vec<[u8; 3]>);
impl Instrument for Receiver {
    fn note_on(&mut self, _: u32, _: u8, _: f32) {}
    fn note_off(&mut self, _: u32, _: u8) {}
    fn process(&mut self, _: u32, _: &mut [f32], _: &mut [f32]) {}
    fn route_midi(&mut self, e: MidiEvent) {
        self.0.push(e.bytes);
    }
}
impl HostedEffect for Receiver {
    fn process_fx(&mut self, _: u32, _: &mut [f32], _: &mut [f32]) {}
    fn route_midi_fx(&mut self, e: MidiEvent) {
        self.0.push(e.bytes);
    }
}
#[test]
fn midi_routing_parts_undo_reopen_and_render() {
    let mut a = fixture();
    a.load_plugins();
    let start = a.state.project.channels.len();
    parts(&mut a, Owner::Channel(0), 3, 5, true).unwrap();
    assert_eq!(a.state.project.instrument_lanes.len(), 3);
    assert_eq!(a.state.project.midi_links.len(), 3);
    history::undo(&mut a.state).unwrap();
    a.plugin_tick();
    assert_eq!(a.state.project.channels.len(), start);
    assert!(a.state.project.midi_links.is_empty());
    history::redo(&mut a.state).unwrap();
    a.plugin_tick();
    assert_eq!(a.state.project.channels.len(), start + 3);
    assert_eq!(a.state.project.midi_links.len(), 3);
    for r in start..start + 3 {
        assert!(a.state.hosted_rows.contains(&r));
    }
    let id = a.state.project.channels[start].index;
    a.state.project.patterns[0].notes.push(os_model::Note {
        key: 60,
        length: 4,
        ..os_model::Note::step(id, 0)
    });
    a.state.project.midi_links[0].filter.transpose = 7;
    a.state.project.midi_links[0].filter.output = 9;
    let mut rejected = a.state.project.midi_links[0].clone();
    rejected.filter.min = 127;
    rejected.filter.transpose = -7;
    a.state.project.midi_links.push(rejected);
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("parts.lmn");
    a.save_to(file.clone());
    let mut p =
        os_flp::project::load(&os_flp::FlpFile::parse(&std::fs::read(file).unwrap()).unwrap())
            .unwrap();
    assert_eq!(p.midi_links, a.state.project.midi_links);
    assert_eq!(p.instrument_lanes.len(), 3);
    p.mixer[1].slots[0] = Some(os_model::SlotPlugin { id: os_model::Id::NONE,
        name: "FX".into(),
        state: vec![],
        midi: Default::default(),
    });
    p.mixer[1].slots_enabled = true;
    p.mixer[1].slot_on[0] = true;
    p.midi_links.push(Link {
        from: Source::Plugin(Owner::Channel(id)),
        to: Owner::Effect(1, 0),
        filter: Default::default(),
    });
    let mut b = fixture();
    b.load_plugins();
    *b.state.project = p;
    b.sync_native();
    let mut e = Engine::new(
        &b.state.project,
        &mut SampleLibrary::default(),
        48000,
        PlayMode::Pattern(1),
    );
    e.set_instrument(
        start,
        b.plugins
            .instruments()
            .into_iter()
            .find(|(i, _)| *i == start)
            .unwrap()
            .1,
    );
    let r = Arc::new(Mutex::new(Receiver::default()));
    let fx = Arc::new(Mutex::new(Receiver::default()));
    e.set_instrument(0, r.clone());
    e.set_effect(1, 0, fx.clone());
    let mut audio = vec![0.; 4096];
    e.process(&mut audio);
    e.process(&mut audio);
    for (target, ch, k) in [(r, 8, 67), (fx, 4, 60)] {
        let got = target.lock().unwrap();
        assert_eq!(
            got.0
                .iter()
                .filter(|v| v[0] == 0x90 | ch && v[1] == k)
                .count(),
            1,
            "{:?}",
            got.0
        );
        assert!(!got.0.iter().any(|e| e[1] == 53));
        assert!(got.0.contains(&[0x80 | ch, k, 0]), "{:?}", got.0);
    }
    assert!(os_engine::engine::midi_link_activity(0) > 0);
}
#[test]
fn midi_routing_filters_boundaries() {
    let mut f = Filter {
        channel: 4,
        output: 12,
        low: 30,
        high: 100,
        min: 20,
        max: 90,
        transpose: 12,
        gain: 200,
        ..Default::default()
    };
    assert_eq!(f.apply([0x93, 60, 90]), Some([0x9b, 72, 127]));
    assert_eq!(f.apply([0x83, 60, 1]), Some([0x8b, 72, 1]));
    for msg in [
        [0x90, 60, 90],
        [0x93, 60, 19],
        [0x93, 60, 91],
        [0x93, 29, 60],
        [0x93, 101, 60],
    ] {
        assert_eq!(f.apply(msg), None);
    }
    f.enabled = 1;
    for msg in [
        [0xb3, 64, 127],
        [0xb3, 1, 1],
        [0xb3, 74, 1],
        [0xe3, 0, 0],
        [0xd3, 64, 0],
        [0xc3, 1, 0],
    ] {
        assert_eq!(f.apply(msg), None);
    }
}

#[test]
fn midi_routing_keyboard_to_effect_and_preset_channel() {
    let mut a = fixture();
    a.load_plugins();
    let n = a.state.project.channels.len();
    a.state.project.mixer[1].slots[0] = Some(os_model::SlotPlugin { id: os_model::Id::NONE,
        name: "Gate".into(),
        state: vec![],
        midi: Default::default(),
    });
    let target = Owner::Effect(1, 0);
    let input = Source::Device("Pad".into());
    connect(&mut a, input.clone(), target).unwrap();
    assert_eq!(a.state.project.channels.len(), n + 1);
    assert_eq!(a.state.project.midi_links.len(), 2);
    assert!(connect(&mut a, input, target).is_err());
    a.params_tick();
    a.params_cmd(crate::params::PCmd::Set(n, 0, 6. / 15.));
    presets::save(&a.state, "Performance").unwrap();
    let saved = presets::all().pop().unwrap();
    a.params_cmd(crate::params::PCmd::Set(n, 0, 1. / 15.));
    presets::recall(&mut a, &saved).unwrap();
    assert_eq!(crate::params::param_value(&a.state, n, 0), Some(6. / 15.));
    history::undo(&mut a.state).unwrap();
    assert_eq!(crate::params::param_value(&a.state, n, 0), Some(1. / 15.));
    crate::mixer::clear_slot(&mut a.state, 1, 0);
    assert!(a.state.project.midi_links.iter().all(|l| l.to != target));
}

#[test]
fn midi_workspace_numbered_port_and_direct_activity() {
    struct Tx;
    impl Instrument for Tx {
        fn note_on(&mut self, _: u32, _: u8, _: f32) {}
        fn note_off(&mut self, _: u32, _: u8) {}
        fn process(&mut self, _: u32, _: &mut [f32], _: &mut [f32]) {}
        fn take_midi_output(&mut self, visit: &mut dyn FnMut(MidiEvent)) {
            visit(MidiEvent {
                offset: 0,
                bytes: [0x92, 64, 76],
            });
        }
    }
    let mut a = fixture();
    let p = &mut a.state.project;
    p.channels[0].kind = ChannelKind::Plugin;
    p.channels[0].misc.midi.output = Some(255);
    p.channels[1].misc.midi.input = Some(255);
    p.channels[2].misc.midi.input = Some(0);
    p.midi_links.push(Link {
        from: Source::Plugin(Owner::Channel(0)),
        to: Owner::Channel(3),
        filter: Filter {
            channel: 5,
            ..Filter::default()
        },
    });
    let labels = strip_labels(p, 0).unwrap();
    assert!(labels[1].contains("Snare") && labels[1].contains("+1"));
    crate::settings_file::set_flag(STRIP, false);
    assert!(strip_labels(p, 0).is_none());
    crate::settings_file::set_flag(STRIP, true);
    let mut e = Engine::new(
        p,
        &mut SampleLibrary::default(),
        48000,
        PlayMode::Pattern(1),
    );
    e.set_instrument(0, Arc::new(Mutex::new(Tx)));
    let r = Arc::new(Mutex::new(Receiver::default()));
    e.set_instrument(1, r.clone());
    let before = os_engine::engine::port_trace(0, None, false);
    e.process(&mut vec![0.; 4096]);
    let v = os_engine::engine::port_trace(0, None, false);
    assert_ne!(before, v);
    assert_eq!(&v.to_le_bytes()[..4], &[0x92, 64, 76, 255]);
    assert!(r.lock().unwrap().0.contains(&[0x92, 64, 76]));
    assert_eq!(
        &os_engine::engine::midi_trace(0).to_le_bytes()[..4],
        &[0x92, 64, 76, 0]
    );
}
