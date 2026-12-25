// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The built-in and hosted plugins as the app uses them, without opening a plugin window: every platform runs these.

use super::*;
use crate::editor_host::EditorHost;
use os_engine::instrument::SharedInstrument;
use os_host::{Library, SharedPlugin};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A plugin host at `rate` that offers nothing.
fn empty_at(rate: u32) -> Plugins {
    let mut plugins = Plugins::default();
    plugins.scale = 1.0;
    plugins.set_rate(rate);
    plugins
}

/// One offering the compiled-in instruments.
fn instruments_at(rate: u32) -> Plugins {
    let mut plugins = empty_at(rate);
    plugins.available = builtin();
    plugins
}

/// A JSON string literal of `s`, as a plugin's state holds one.
fn json_string(s: &str) -> String {
    serde_json::Value::from(s).to_string()
}

/// One offering the compiled-in effects.
fn effects_at(rate: u32) -> Plugins {
    let mut plugins = empty_at(rate);
    plugins.effects = builtin_effects();
    plugins
}

#[test]
#[ignore = "needs a SoundFont named by ML_PURE_TEST_FONT"]
fn ml_pure_player_stock_insert_midi_and_project_state() {
    let mut pl=instruments_at(48000);
    let index=pl.available.iter().position(|p|p.desc.name=="ML Pure Player").expect("stock instrument without a scan");
    assert_eq!(pl.available.iter().filter(|p|p.desc.name=="ML Pure Player").count(),1);
    pl.create(0,index).unwrap();
    let original=pl.state(0).unwrap();
    let json=if original[0]==b'{'{&original[..]}else{&original[8..]};
    let mut state:serde_json::Value=serde_json::from_slice(json).unwrap();
    state["fields"]["pure_soundfont"]=serde_json::Value::String(serde_json::json!({"path":std::env::var("ML_PURE_TEST_FONT").unwrap()}).to_string());
    let json=state.to_string();let mut blob=(json.len() as u64).to_le_bytes().to_vec();blob.extend_from_slice(json.as_bytes());
    let next=pl.prepare_preset(0,&blob).unwrap();pl.install_preset(0,next);
    let mut plugin=pl.hosted[&0].plugin.lock().unwrap();
    plugin.note_on(0,60,0.8);let mut l=[0.;4096];let mut r=l;plugin.process(48000,&mut l,&mut r);
    assert!(l.iter().any(|v|v.abs()>0.001));plugin.note_off(0,60);
    let saved=plugin.save_state().unwrap();drop(plugin);
    let next=pl.prepare_preset(0,&saved).unwrap();pl.install_preset(0,next);
    assert_eq!(pl.state(0).unwrap(),saved);
    let presets=crate::presets::factory("ML Pure Player");assert_eq!(presets.len(),8);
    for preset in presets {
        let (_,body)=crate::presets::load(&preset.path,&pl.descriptor(0).unwrap().uid()).unwrap();
        let crate::presets::Body::Params(values)=body else{panic!("parameter preset")};assert!(pl.apply_params(0,&values).unwrap().is_empty());
    }
    // Test the real project wrapper, not just the plugin's private state blob.
    assert!(crate::project_plugins::is_wrapped(&pl.descriptor(0).unwrap()));
    let reference=crate::project_plugins::plugin_ref(&pl.descriptor(0).unwrap(),pl.state(0).unwrap());
    assert!(reference.path.ends_with("ML Pure Player.clap"));
    let mut project=crate::app::test_project();project.channels[0].kind=os_model::ChannelKind::Plugin;
    crate::project_plugins::store_hosted(&mut project,&pl).unwrap();
    assert!(crate::project_plugins::wrapped_channel(&project.channels[0]).is_some());
    let folder=tempfile::tempdir().unwrap();let file=folder.path().join("Pure Player project test.lmn");
    let mut app=crate::app::App::new(None);*app.state.session.project = project;app.state.file=None;app.state.path=None;app.plugins=pl;app.state.hosted_rows.push(0);app.save_to(file.clone());
    let mut reopened=crate::app::App::new(None);reopened.plugins.available=builtin();reopened.open(file);reopened.sync_wrapped();
    assert!(reopened.plugins.hosted.contains_key(&0),"player reopens from a real project");
    assert_eq!(reopened.plugins.descriptor(0).unwrap().name,"ML Pure Player");
}

#[test]
fn video_player_stock_picker_audio_and_restore() {
    let mut pl = effects_at(48000);
    let index = pl.effect_index(ml_video_player::NAME).expect("stock video monitor");
    pl.create_effect(1, 0, index, None).unwrap();
    let key = fx_key(1, 0);
    assert_eq!(pl.descriptor(key).unwrap().id, ml_video_player::ID);
    let mut left = [0.125; 512];
    let mut right = [-0.25; 512];
    pl.hosted[&key].plugin.lock().unwrap().process_fx(48000, &mut left, &mut right);
    assert_eq!(left, [0.125; 512]);
    assert_eq!(right, [-0.25; 512]);
    let state = pl.state(key).unwrap();
    pl.create_effect(2, 0, index, Some(&state)).unwrap();
    assert_eq!(pl.state(fx_key(2,0)).unwrap(), state);
}

#[test]
fn compressorlab_stock_effects_roundtrip() {
    use crate::plugin_menu::{self, PlugCmd, Target};
    use crate::playlist::{self, Cmd, PItem};
    use ml_utility_core::compressorlab::{ml_la2aa, ml11766};

    fn find(items: &[PItem], cmd: &Cmd) -> bool {
        items.iter().any(|item| &item.cmd == cmd || find(&item.children, cmd))
    }

    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path();
    let mut app = crate::app::App::new(None);
    *app.state.session.project = crate::app::test_project();
    app.state.file = None;
    app.state.path = None;
    app.plugins = Plugins::builtins_for(crate::settings_file::store());
    app.state.plugdb.rebuild(&app.state.session.plugins);
    crate::mixer::select(&mut app.state, 0, false);
    let source = dir.join("compressorlab input.wav");
    let sine: Vec<_> = (0..48000).flat_map(|i| {
        let v = (std::f32::consts::TAU * 220. * i as f32 / 48000.).sin();
        let level = if i < 24000 { 0.06 } else { 0.6 };
        [v * level, v * level * 0.7]
    }).collect();
    os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&source).unwrap(), 48000, &sine).unwrap();
    playlist::add_audio_clip(&mut app.state, &source.to_string_lossy(), 0, 0).unwrap();
    app.save_to(dir.join("compressorlab dry.lmn"));
    let effects = [
        (ml11766::NAME, ml11766::VISIBILITY, 0, "Input", 0.9375),
        (ml_la2aa::NAME, ml_la2aa::VISIBILITY, 1, "Peak Reduction", 0.72),
    ];
    for (name, _, slot, _, _) in effects {
        let index = app.plugins.effect_index(name).expect("stock compressor");
        let cmd = Cmd::Plugin(PlugCmd::Effect { index, slot: Some(slot) });
        assert!(find(&plugin_menu::items(&app.state, Target::Fx(Some(slot)), false), &cmd));
        playlist::run(&mut app, cmd);
        app.tick();
    }
    let opto = fx_key(0, 1);
    assert!(app.plugins.hosted.contains_key(&opto));
    let enabled = |app: &crate::app::App| crate::mixer::track(&app.state, 0).unwrap().slot_on[1];
    assert!(enabled(&app));
    crate::mixer::hit(&mut app, crate::mixer::MHit::SlotLed(1));
    assert!(!enabled(&app));
    assert_eq!(crate::history::undo(&mut app.state).as_deref(), Some("Effect bypass"));
    assert!(enabled(&app));
    assert_eq!(crate::history::redo(&mut app.state).as_deref(), Some("Effect bypass"));
    assert!(!enabled(&app));
    assert_eq!(crate::history::undo(&mut app.state).as_deref(), Some("Effect bypass"));
    app.tick();

    let mut states = Vec::new();
    for (name, key, slot, parameter, normalized) in effects {
        let id = fx_key(0, slot);
        assert!(app.plugins.set_param_named(id, "Meter", 1.));
        {
            let mut plugin = app.plugins.hosted[&id].plugin.lock().unwrap();
            let info = (0..plugin.param_count()).filter_map(|i| plugin.param_info(i))
                .find(|i| i.name == parameter).unwrap();
            assert!(plugin.set_param(info.id, normalized));
            assert!(plugin.has_editor());
            let mut left = [0.; 512];
            let mut right = left;
            for _ in 0..15 {
                for (i, x) in left.iter_mut().enumerate() {
                    *x = (std::f32::consts::TAU * 220. * i as f32 / 48000.).sin() * 0.6;
                    right[i] = *x * 0.7;
                }
                plugin.process_fx(48000, &mut left, &mut right);
            }
            assert!(left.iter().all(|v| v.is_finite()));
            assert!(left.iter().any(|v| v.abs() > 0.01));
            assert_eq!(plugin.latency() > 0, slot == 0);
        }
        states.push(app.plugins.state(id).unwrap());
        crate::settings_file::set_flag(key, false);
        app.state.plugdb.rebuild(&app.state.session.plugins);
        let index = app.plugins.effect_index(name).unwrap();
        let cmd = Cmd::Plugin(PlugCmd::Effect { index, slot: Some(slot) });
        assert!(!find(&plugin_menu::items(&app.state, Target::Fx(Some(slot)), false), &cmd));
        assert_eq!(app.plugins.state(id).unwrap(), *states.last().unwrap());
    }
    let file = dir.join("compressorlab wet.lmn");
    app.save_to(file.clone());
    let mut reopened = crate::app::App::new(None);
    reopened.plugins = Plugins::builtins_for(crate::settings_file::store());
    reopened.open(file);
    reopened.sync_wrapped();
    for ((name, key, slot, parameter, normalized), state) in effects.into_iter().zip(states) {
        let id = fx_key(0, slot);
        assert_eq!(reopened.plugins.descriptor(id).unwrap().name, name);
        assert_eq!(reopened.plugins.state(id).unwrap(), state);
        let infos = reopened.plugins.param_infos(id);
        let param = infos.iter().find(|info| info.name == parameter).unwrap();
        let meter = infos.iter().find(|info| info.name == "Meter").unwrap();
        assert!((reopened.plugins.param_value(id, param.id).unwrap() - normalized).abs() < 1e-6);
        assert_eq!(reopened.plugins.param_value(id, meter.id), Some(0.5));
        crate::settings_file::set_flag(key, true);
    }
}

#[test]
fn ml_riser_stock_picker_presets_audio_and_reload() {
    let mut pl = effects_at(48000);
    let index = pl.effect_index("ML Riser").expect("bundled stock effect without plugin scan");
    pl.create_effect(1, 0, index, None).unwrap();
    let key = fx_key(1, 0);
    let presets = crate::presets::factory("ML Riser");
    assert_eq!(presets.len(), 8);
    for preset in presets {
        let descriptor = pl.descriptor(key).unwrap();
        let (_, body) = crate::presets::load(&preset.path, &descriptor.uid()).unwrap();
        let crate::presets::Body::Params(values) = body else { panic!("parameter preset") };
        assert!(pl.apply_params(key, &values).unwrap().is_empty());
        let mut plugin = pl.hosted[&key].plugin.lock().unwrap();
        let mut l = [0.1; 512];
        let mut r = l;
        plugin.process_fx(48000, &mut l, &mut r);
        let info = plugin.param_info(0).unwrap();
        assert_eq!((plugin.param_value(info.id).unwrap() * 100.).round(), values[0].1);
        let saved = plugin.save_state().unwrap();
        drop(plugin);
        pl.create_effect(2, 0, index, Some(&saved)).unwrap();
        assert_eq!(pl.state(fx_key(2, 0)).unwrap(), saved);
    }
}

#[test]
fn ml_phase_stock_picker_insert_and_reload() {
    let mut pl = effects_at(48000);
    let index = pl.effect_index("ML Phase").expect("ML Phase in stock effect picker without scanning files");
    assert_eq!(pl.effects.iter().filter(|x| x.desc.name == "ML Phase").count(), 1);
    pl.create_effect(1, 0, index, None).unwrap();
    let key = fx_key(1, 0);
    let descriptor = pl.descriptor(key).unwrap();
    assert_eq!(descriptor.name, "ML Phase");
    let state = pl.state(key).expect("stock plugin serializes for projects");
    pl.create_effect(2, 0, index, Some(&state)).unwrap();
    assert_eq!(pl.state(fx_key(2, 0)).unwrap(), state);
    assert_eq!(pl.effects().len(), 2);
}

#[test]
fn ml_vocal_tune_linked_host_latency_and_state_at_small_buffers() {
    let mut pl = effects_at(48000);
    let index = pl.effect_index("ML Vocal Tune").unwrap();
    let key = fx_key(1, 0);
    pl.create_effect(1, 0, index, None).unwrap();
    let fixture: Vec<f32> = (0..24_000).map(|i|
        0.2 * (std::f32::consts::TAU * 224. * i as f32 / 48000.).sin()).collect();
    let saved = pl.state(key).unwrap();
    for (track, frames) in [(2, 16), (3, 64)] {
        let key = fx_key(track, 0);
        pl.create_effect(track, 0, index, Some(&saved)).unwrap();
        assert_eq!(pl.state(key).unwrap(), saved);
        let mut hosted = pl.hosted[&key].plugin.lock().unwrap();
        assert_eq!(hosted.latency(), 130);
        let mut left = fixture.clone();
        let mut right = left.clone();
        for (l, r) in left.chunks_mut(frames).zip(right.chunks_mut(frames)) {
            hosted.process_fx(48000, l, r);
        }
        assert_eq!(left, right);
        assert!(left.iter().all(|sample| sample.is_finite()));
        let difference = left[4800..].iter().zip(&fixture[4670..]).map(|(a,b)| (a-b).abs()).sum::<f32>();
        assert!(difference > 1., "Correction should change the delayed input");
    }
}

#[test]
fn ml_tools_batch_stock_picker_insert_and_reload() {
    for name in ["ML De-Esser", "ML Meter", "ML Pitch Shift", "ML Space", "ML Vocoder", "ML Reference", "ML Split", "ML Waveshaper", "ML Frequency Shift", "ML Multiband Delay", "ML Time Shaper", "ML Vocal Tune", "ML Amp", "ML Riser"] {
        let mut pl = effects_at(48000);
        let index = pl.effect_index(name).expect("stock effect available without file scanning");
        assert_eq!(pl.effects.iter().filter(|x| x.desc.name == name).count(), 1);
        pl.create_effect(1, 0, index, None).unwrap();
        assert_eq!(pl.descriptor(fx_key(1, 0)).unwrap().name, name);
        let saved = pl.state(fx_key(1, 0)).unwrap();
        pl.create_effect(2, 0, index, Some(&saved)).unwrap();
        assert_eq!(pl.state(fx_key(2, 0)).unwrap(), saved);
        assert_eq!(pl.effects().len(), 2);
    }
}

#[test]
fn time_shaper_catalog_and_legacy_project_reopen() {
    let mut app = crate::app::App::new(None);
    app.plugins.effects = builtin_effects();
    let lists = crate::plugin_db::lists(&[], &app.plugins.effects, &Default::default(), &Default::default());
    let names = |name| lists.fx.iter().filter(|e| e.name == name).count();
    for name in ["ML Time Shaper", "ML Filter", "ML Vocal Tune", "ML Pitch Shift"] {
        assert_eq!(names(name), 1, "{name}");
    }
    let table = crate::plugin_db::table(&[], &app.plugins.effects, &Default::default(), &Default::default(), &Default::default());
    let legacy = ["ML Tuner", "TIME-12"];
    for (slot, name) in legacy.into_iter().enumerate() {
        assert_eq!(names(name), 0);
        assert!(!table.iter().any(|row| row.name == name));
        let i = app.plugins.effect_index(name).expect("retained for project recall");
        let slot = slot as u8;
        app.state.selected_mixer = 2;
        assert!(crate::mixer::run(&mut app, crate::mixer::MCmd::AddEffect(slot, i)).is_some());
        assert!(app.state.project.mixer[2].slots[usize::from(slot)].is_none());
        app.state.project.mixer[2].slots[usize::from(slot)] = Some(new_slot(name));
        app.plugins.create_effect(2, slot, i, None).unwrap();
    }
    let time_shaper = app.plugins.effect_index("ML Time Shaper").unwrap();
    app.state.project.mixer[2].slots[2] = Some(new_slot("ML Time Shaper"));
    app.plugins.create_effect(2, 2, time_shaper, None).unwrap();
    let key = fx_key(2, 2);
    assert!(app.plugins.set_param_named(key, "Sequence length", 6.));
    app.plugins.hosted[&key].plugin.lock().unwrap().idle();
    let sequence = app.plugins.param_infos(key).into_iter().find(|p| p.name == "Sequence length").unwrap().id;
    let sequence_value = app.plugins.param_value(key, sequence).unwrap();
    let performance = app.plugins.param_infos(key).into_iter().find(|p| p.name == "Performance mode").unwrap().id;
    let pad = app.plugins.param_infos(key).into_iter().find(|p| p.name == "Performance pad").unwrap().id;
    assert!(app.plugins.set_param_named(key, "Performance mode", 1.));
    assert!(app.plugins.set_param_named(key, "Performance pad", 5.));
    app.plugins.hosted[&key].plugin.lock().unwrap().idle();
    let performance_value = app.plugins.param_value(key, performance).unwrap();
    let pad_value = app.plugins.param_value(key, pad).unwrap();
    let rhythm_lane = app.plugins.param_infos(key).into_iter().find(|p| p.name == "Rhythm lane").unwrap().id;
    assert!(app.plugins.set_param_named(key, "Rhythm lane", 6.));
    app.plugins.hosted[&key].plugin.lock().unwrap().idle();
    let rhythm_value = app.plugins.param_value(key, rhythm_lane).unwrap();
    let filter = app.plugins.effect_index("ML Filter").unwrap();
    assert_eq!(app.plugins.effect_index("ML Pulp Filter"), Some(filter));
    // Earlier native ML Pulp Filter instances used the Love Philter file ID.
    use os_engine::effects::love_philter::state::{MASTER, State};
    let mut saved_filter = State::new_default();
    saved_filter.globals[MASTER] = 77;
    let filter_state = saved_filter.to_bytes();
    app.state.project.mixer[2].slots[3] = Some(os_model::SlotPlugin {
        id: os_model::Id::NONE, midi: Default::default(),
        name: LOVE_PHILTER_FILE_NAME.into(),
        state: filter_state.clone(),
    });
    app.sync_effects();
    assert_eq!(app.plugins.love_philter_file_state(fx_key(2, 3)).as_deref(), Some(filter_state.as_slice()));

    let scratch = tempfile::tempdir().unwrap();
    let path = scratch.path().join("time-shaper-compatibility.flp");
    app.save_to(path.clone());
    assert!(path.exists(), "{:?}", app.state.message);
    let mut reopened = crate::app::App::new(None);
    reopened.plugins.effects = builtin_effects();
    reopened.open(path);
    reopened.sync_wrapped();
    reopened.sync_effects();
    for (slot, name) in ["ML Tuner", "TIME-12", "ML Time Shaper", "ML Filter"].into_iter().enumerate() {
        let key = fx_key(2, slot as u8);
        assert_eq!(reopened.plugins.descriptor(key).map(|d| d.name), Some(name.to_string()));
    }
    assert_eq!(reopened.plugins.param_value(key, sequence), Some(sequence_value));
    assert_eq!(reopened.plugins.param_value(key, performance), Some(performance_value));
    assert_eq!(reopened.plugins.param_value(key, pad), Some(pad_value));
    assert_eq!(reopened.plugins.param_value(key, rhythm_lane), Some(rhythm_value));
    assert_eq!(reopened.plugins.state(key), app.plugins.state(key));
    assert_eq!(reopened.plugins.love_philter_file_state(fx_key(2, 3)), Some(filter_state));
}

#[test]
fn recovery_mode_blocks_external_library_before_loading() {
    let mut app = crate::app::App::new(None);
    assert!(crate::views::settings::plugin_check(crate::views::settings::SAFE_PLUGIN_CHECK));
    assert!(crate::views::settings::LIVE.contains(&crate::views::settings::SAFE_PLUGIN_CHECK));
    app.plugin_check(crate::views::settings::SAFE_PLUGIN_CHECK);
    let desc = os_host::Descriptor { path: "missing-recovery-fixture.vst3".into(), format: os_host::Format::Vst3, ..builtin_effects()[0].desc.clone() };
    let library = os_session::plugins::lazy_available(&crate::settings_file::store(), desc).lib;
    let Err(message) = library.create("fixture") else { panic!("external library loaded"); };
    assert!(message.contains("disabled for recovery"));
    app.plugin_check(crate::views::settings::SAFE_PLUGIN_CHECK);
    assert!(!crate::settings_file::flag("external_plugins_disabled", false));
}

fn fixture_mp3() -> String {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../os-engine/tests/data/click_sine.mp3");
    p.canonicalize().unwrap().to_string_lossy().trim_start_matches(r"\\?\").to_string()
}

#[test]
fn ml_wave_stock_pattern_remains_audible_on_the_second_loop() {
    let mut plugins = instruments_at(48000);
    let wave = plugins.index_of("ML Wave").unwrap();
    plugins.create_with(0, wave, None).unwrap();
    let mut project = crate::app::test_project();
    project.tempo = Some(120.0);
    project.channels.truncate(1);
    project.channels[0].kind = os_model::ChannelKind::Plugin;
    project.channels[0].plugin = Some("ML Wave".into());
    project.patterns[0].notes = vec![os_model::Note { key: 60, length: 96, ..os_model::Note::step(0, 0) }];
    let mut engine = os_engine::Engine::with_instruments(&project, &mut os_engine::SampleLibrary::default(),
        48000, os_engine::PlayMode::Pattern(1), &plugins.instruments());
    engine.set_looping(true);
    let mut audio = vec![0.0; 48000 * 2 * 6];
    for block in audio.chunks_mut(960) { engine.process(block); }
    for start in [0, 2, 4] {
        let samples = &audio[start * 96000..start * 96000 + 32000];
        assert!(samples.iter().any(|sample| sample.abs() > 0.001), "loop {} was silent", start / 2 + 1);
    }
}

#[test]
fn piano_pitch_draw_plays_through_ml_wave_without_mpe() {
    assert_pitch_draw_octave("ML Wave");
}

#[test]
fn instrument_gear_note_effects_render_in_ml_citrus_and_reopen() {
    use crate::misc_page::{self, Hit, M};
    let render = |enabled: bool| {
        let mut plugins = instruments_at(48000);
        let citrus = plugins.index_of("ML Citrus").unwrap();
        plugins.create_with(0, citrus, None).unwrap();
        let mut project = crate::app::test_project();
        project.channels.truncate(1);
        let channel = &mut project.channels[0];
        channel.kind = os_model::ChannelKind::Plugin;
        channel.plugin = Some("ML Citrus".into());
        let values = crate::misc::vals_of(channel);
        for hit in [Hit::ArpDir(1), Hit::TrackTab(false), Hit::TrackTab(true), Hit::Value(M::FatMode)] {
            assert!(misc_page::off_name(hit, &values).is_none());
        }
        if enabled {
            crate::misc::put(&mut channel.misc, M::ArpDir, 1.0);
            crate::misc::put(&mut channel.misc, M::ArpRange, 2.0);
            crate::misc::put(&mut channel.misc, M::FatMode, 1.0);
            crate::misc::put(&mut channel.misc, M::KeyPan, 1.0);
        }
        let direction = channel.misc.arp.direction;
        let range = channel.misc.arp.range;
        let fat = channel.misc.echo.fat;
        let pan = channel.misc.tracking[1].pan;
        project.patterns = vec![os_model::Pattern {
            number: 1,
            notes: vec![os_model::Note { key: 69, length: 192, ..os_model::Note::step(0, 0) }],
            ..Default::default()
        }];
        let file = os_flp::project::create(&project).unwrap();
        let reopened = os_flp::project::load(&file).unwrap();
        let misc = &reopened.channels[0].misc;
        assert_eq!((misc.arp.direction, misc.arp.range, misc.echo.fat), (direction, range, fat));
        assert!((misc.tracking[1].pan - pan).abs() < 0.01);
        let mut engine = os_engine::Engine::with_instruments(&reopened, &mut os_engine::SampleLibrary::default(),
            48000, os_engine::PlayMode::Pattern(1), &plugins.instruments());
        let mut audio = vec![0.0; 48000 * 2];
        for block in audio.chunks_mut(960) { engine.process(block); }
        assert!(audio.iter().all(|sample| sample.is_finite()));
        assert!(audio.iter().any(|sample| sample.abs() > 0.001));
        audio
    };
    let plain = render(false);
    let effected = render(true);
    assert!(plain.iter().zip(effected).filter(|(a,b)| (*a-*b).abs() > 0.001).count() > 4800);
}

#[test]
fn piano_pitch_draw_plays_through_citrus_without_mpe() {
    assert_pitch_draw_octave("ML Citrus");
}

fn assert_pitch_draw_octave(name: &str) {
    let render = |bent: bool| {
        let mut pl = instruments_at(48000);
        pl.create_with(0, pl.index_of(name).unwrap(), None).unwrap();
        let mut p = crate::app::test_project();
        p.channels.truncate(1);
        p.channels[0].kind = os_model::ChannelKind::Plugin;
        p.tempo = Some(120.);
        let mut curve = os_model::mpe::Expression::default();
        curve.set(0, 0., 0., false);
        curve.set(0, 0.5, 12., true);
        let expression = if bent { p.mpe.add(curve) } else { 0 };
        let note = os_model::Note { key: 69, length: 192, expression, ..os_model::Note::step(0, 0) };
        p.patterns = vec![os_model::Pattern { number: 1, notes: vec![note], ..Default::default() }];
        assert!(!p.mpe.config(0).enabled);
        let mut e = os_engine::Engine::with_instruments(
            &p, &mut os_engine::SampleLibrary::default(), 48000, os_engine::PlayMode::Pattern(1), &pl.instruments(),
        );
        let mut audio = vec![0.; 48000 * 2];
        for block in audio.chunks_mut(960) { e.process(block); }
        audio
    };
    let dry = render(false);
    let bent = render(true);
    let energy = |audio: &[f32], hz: f32, start: usize| {
        let omega = std::f32::consts::TAU * hz / 48000.;
        let sum = audio.chunks_exact(2).skip(start).take(9600).enumerate().fold((0., 0.), |(r, i), (n, x)| {
            let (sin, cos) = (omega * n as f32).sin_cos();
            (r + x[0] * cos, i + x[0] * sin)
        });
        sum.0.hypot(sum.1)
    };
    let pitch = (435..=445).max_by(|&a, &b|
        energy(&dry, a as f32, 30000).total_cmp(&energy(&dry, b as f32, 30000))
    ).unwrap() as f32;
    let (low, high) = (energy(&dry, pitch, 30000), energy(&bent, pitch * 2., 30000));
    assert!(low > 1. && high > 1., "fundamental {pitch} Hz, levels {low:.2} / {high:.2}");
    assert!(high > 3. * energy(&bent, pitch, 30000), "{name} must follow the drawn octave");
    assert!(high > 1.2 * energy(&dry, pitch * 2., 30000), "the octave must grow relative to the dry synth's harmonics");
    let early = energy(&dry, pitch, 4800);
    assert!(early > 1. && (energy(&bent, pitch, 4800) / early - 1.).abs() < 0.08,
        "the unbent section retains the original fundamental");
}

#[test]
fn piano_pitch_draw_uses_a_shared_midi_wheel_and_recenters() {
    use os_engine::{Engine, Instrument, PlayMode, SampleLibrary};
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct Receiver {
        wheel: Vec<(u32, u16)>,
        notes: Vec<u8>,
    }
    impl Instrument for Receiver {
        fn note_on(&mut self, _: u32, key: u8, _: f32) { self.notes.push(key); }
        fn note_off(&mut self, _: u32, _: u8) {}
        fn midi(&mut self, frame: u32, [status, lo, hi]: [u8; 3]) {
            assert_eq!(status, 0xE0);
            self.wheel.push((frame, u16::from(lo) | u16::from(hi) << 7));
        }
        fn process(&mut self, _: u32, left: &mut [f32], right: &mut [f32]) {
            left.fill(0.);
            right.fill(0.);
        }
    }

    let mut project = crate::app::test_project();
    project.channels.truncate(1);
    project.channels[0].kind = os_model::ChannelKind::Plugin;
    let mut curve = os_model::mpe::Expression::default();
    curve.set(0, 0., 0.5, true);
    curve.set(0, 1., 1., false);
    let expression = project.mpe.add(curve);
    project.patterns = vec![os_model::Pattern {
        number: 1,
        notes: vec![
            os_model::Note { key: 60, length: 96, expression, ..os_model::Note::step(0, 0) },
            os_model::Note { key: 64, position: 24, length: 96, ..os_model::Note::step(0, 0) },
        ],
        ..Default::default()
    }];
    let receiver = Arc::new(Mutex::new(Receiver::default()));
    let mut engine = Engine::with_instruments(
        &project, &mut SampleLibrary::default(), 48000, PlayMode::Pattern(1), &[(0, receiver.clone())],
    );
    let mut block = [0.; 960];
    for _ in 0..150 { engine.process(&mut block); }
    let receiver = receiver.lock().unwrap();
    assert_eq!(receiver.notes, [60, 64]);
    assert_eq!(receiver.wheel.first(), Some(&(0, 10240)));
    assert!(receiver.wheel.iter().any(|&(frame, value)| frame > 0 && value > 10240));
    assert_eq!(receiver.wheel.last(), Some(&(0, 8192)));
}

#[test]
fn piano_pitch_draw_reaches_an_external_vst3_instrument() {
    use os_host::Library as _;

    let Some(path) = std::env::var_os("ML_PITCH_DRAW_TEST_VST3") else { return };
    let library = os_vst3::Module::load(std::path::Path::new(&path)).unwrap();
    let instrument = library.plugins().iter().find(|desc| desc.is_instrument()).unwrap();
    let render = |bend: bool| {
        let plugin = library.clone().create(&instrument.id).unwrap();
        assert!(plugin.lock().unwrap().activate(48000));
        let mut project = crate::app::test_project();
        project.channels.truncate(1);
        project.channels[0].kind = os_model::ChannelKind::Plugin;
        let mut curve = os_model::mpe::Expression::default();
        curve.set(0, 0., 0., false);
        curve.set(0, 0.45, 2., false);
        let expression = if bend { project.mpe.add(curve) } else { 0 };
        project.patterns = vec![os_model::Pattern {
            number: 1,
            notes: vec![os_model::Note { key: 69, length: 192, expression, ..os_model::Note::step(0, 0) }],
            ..Default::default()
        }];
        let mut engine = os_engine::Engine::with_instruments(
            &project, &mut os_engine::SampleLibrary::default(), 48000, os_engine::PlayMode::Pattern(1),
            &[(0, plugin as SharedInstrument)],
        );
        let mut audio = vec![0.; 48000 * 2];
        for block in audio.chunks_mut(960) { engine.process(block); }
        audio
    };
    let spectrum = |samples: &[f32], hz: f32| {
        let (real, imag) = samples.chunks_exact(2).skip(30000).take(9600).enumerate()
            .fold((0., 0.), |(r, i), (frame, sample)| {
                let (sin, cos) = (std::f32::consts::TAU * hz * frame as f32 / 48000.).sin_cos();
                (r + cos * sample[0], i + sin * sample[0])
            });
        real.hypot(imag)
    };
    let dry = render(false);
    let bent = render(true);
    let dry_level = spectrum(&dry, 440.);
    let bent_level = spectrum(&bent, 440. * 2f32.powf(2. / 12.));
    assert!(dry_level > 1. && bent_level > 1., "{} pitch levels {dry_level} / {bent_level}", instrument.name);
    assert!(bent_level > 4. * spectrum(&bent, 440.), "{} should bend two semitones", instrument.name);
}

#[test]
fn piano_pitch_draw_wheel_range_survives_a_project_roundtrip() {
    let mut project = crate::app::test_project();
    let channel = project.channels[0].index;
    let original = os_flp::project::load(&os_flp::project::create(&project).unwrap()).unwrap();
    assert_eq!(original.mpe.config(channel).wheel_bend, 2);
    let config = os_model::mpe::Config { wheel_bend: 24, ..Default::default() };
    project.mpe.set_config(channel, config);
    let result = os_flp::project::load(&os_flp::project::create(&project).unwrap()).unwrap();
    assert_eq!(result.mpe.config(channel), config);
}

#[test]
fn piano_pitch_draw_plays_through_the_stock_sampler() {
    let wav = std::env::temp_dir().join(format!("ml-pitch-draw-{}.wav", std::process::id()));
    let samples: Vec<_> = (0..144000).flat_map(|i| {
        let v = (std::f32::consts::TAU * 220. * i as f32 / 48000.).sin() * 0.15;
        [v, v]
    }).collect();
    os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 48000, &samples).unwrap();
    let mut pl = instruments_at(48000);
    let mut p = crate::app::test_project();
    p.channels.truncate(1);
    p.tempo = Some(120.);
    let mut curve = os_model::mpe::Expression::default();
    curve.set(0, 0., 0., false);
    curve.set(0, 0.5, 12., true);
    let expression = p.mpe.add(curve);
    let left = os_model::Note { length: 192, pan: 0, expression, ..os_model::Note::step(0, 0) };
    let right = os_model::Note { length: 192, pan: 128, ..os_model::Note::step(0, 0) };
    p.patterns = vec![os_model::Pattern { number: 1, notes: vec![left, right], ..Default::default() }];
    pl.create_with(0, pl.index_of(LEMON_SAMPLER).unwrap(), Some(&sampler_state(&p.channels[0]))).unwrap();
    assert!(pl.load_sample(0, &wav.to_string_lossy()));
    let inst = pl.hosted[&0].plugin.clone() as SharedInstrument;
    let mut e = os_engine::Engine::new(&p, &mut os_engine::SampleLibrary::default(), 48000, os_engine::PlayMode::Pattern(1));
    e.set_instrument(0, inst);
    let mut audio = vec![0.; 48000 * 2];
    for block in audio.chunks_mut(960) { e.process(block); }
    let hz = |channel, start: usize| {
        let n = 9600;
        audio[start * 2 + channel..(start + n) * 2].iter().step_by(2).copied()
            .collect::<Vec<_>>().windows(2).filter(|v| v[0] <= 0. && v[1] > 0.).count() as f32 * 5.
    };
    let (left_before, right_before, left_after, right_after) = (hz(0, 4800), hz(1, 4800), hz(0, 30000), hz(1, 30000));
    let _ = std::fs::remove_file(wav);
    assert!(left_before > 100. && right_before > 100.);
    assert!((left_after / left_before - 2.).abs() < 0.06, "{left_before} -> {left_after}");
    assert!((right_after / right_before - 1.).abs() < 0.06, "the unison voice stays at {right_before}, got {right_after}");
}

/// Main swing delays an off-beat step played by a hosted Lemon Sampler (spec: flp/events/project-info.md "Swing timing").
#[test]
fn swing_reaches_hosted_sampler() {
    let wav = std::env::temp_dir().join(format!("os-swing-click-{}.wav", std::process::id()));
    let click: Vec<f32> = (0..48000).flat_map(|i| { let v = if i < 200 { 0.8 } else { 0.0 }; [v, v] }).collect();
    os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 48000, &click).unwrap();
    let onsets = |swing: u8| -> Vec<usize> {
        let mut pl = { let mut p = Plugins::default(); p.available = builtin(); p.scale = 1.0; p.set_rate(48000); p };
        let index = pl.index_of(LEMON_SAMPLER).unwrap();
        let mut p = crate::projects::test_project();
        p.channels.truncate(1);
        p.patterns = vec![os_model::Pattern { number: 1, notes: vec![os_model::Note::step(0, 0), os_model::Note::step(0, 24)], ..Default::default() }];
        p.swing = Some(swing);
        pl.create_with(0, index, Some(&sampler_state(&p.channels[0]))).unwrap();
        assert!(pl.load_sample(0, &wav.to_string_lossy()));
        let inst = pl.hosted[&0].plugin.clone() as SharedInstrument;
        let mut lib = os_engine::SampleLibrary::default();
        let mut e = os_engine::Engine::new(&p, &mut lib, 48000, os_engine::PlayMode::Pattern(1));
        e.set_instrument(0, inst);
        let mut out = Vec::new();
        let mut buf = vec![0.0f32; 480 * 2];
        for _ in 0..40 {
            e.process(&mut buf);
            out.extend(buf.iter().step_by(2).copied());
        }
        let mut on = Vec::new();
        let mut quiet = 1000;
        for (i, v) in out.iter().enumerate() {
            if v.abs() > 0.05 {
                if quiet > 500 {
                    on.push(i);
                }
                quiet = 0;
            } else {
                quiet += 1;
            }
        }
        on
    };
    let straight = onsets(0);
    let swung = onsets(128);
    let _ = std::fs::remove_file(&wav);
    eprintln!("straight {straight:?} swung {swung:?}");
    assert_eq!(straight.len(), 2);
    assert_eq!(swung.len(), 2);
    // Half a step at 130 BPM, 48 kHz: 24 ticks = 5538 frames, so about 2769 frames later.
    let shift = swung[1] as i64 - straight[1] as i64;
    assert!((shift - 2769).abs() < 20, "{shift}");
}

/// Exercise each registered stock plug-in's displayed name and published parameter labels
/// through the Clean editor font path, without opening native windows.
#[test]
#[ignore = "workstation stock catalog check"]
fn clean_stock_editor_catalog_labels() {
    let base = crate::clean_preview::graphite_palette();
    stock_catalog_labels(&os_theme::design::graphite_colors(base, Some(os_theme::Color::rgb(0xea8d71)), None));
}

#[test]
#[ignore = "workstation stock catalog check"]
fn fl_aero_stock_editor_catalog_labels() {
    stock_catalog_labels(os_theme::fl_aero::palette());
}

#[test]
#[ignore = "workstation stock catalog check"]
fn smooth_stock_editor_catalog_labels() {
    stock_catalog_labels(os_theme::ml_smooth::palette());
}

#[test]
#[ignore = "workstation stock catalog check"]
fn clear_stock_editor_catalog_labels() {
    stock_catalog_labels(os_theme::ml_clear::palette());
}

#[test]
#[ignore = "workstation stock catalog check"]
fn neon_stock_editor_catalog_labels() {
    let neon = crate::vintage::NeonColors::load();
    assert!(neon.palette.style.stock_editor.is_some());
    stock_catalog_labels(&neon.palette);
}

fn stock_catalog_labels(base: &os_theme::Palette) {
    let before = os_theme::current();
    os_theme::set_current(base);
    let mut catalog = builtin();
    catalog.extend(builtin_effects());
    if base.style.fl_aero {
        catalog.extend(crate::master_assistant::available());
    }
    // The workstation may keep native stock modules alongside the installed app.
    if let Some(paths) = std::env::var_os("ML_AUDIT_MODULES") {
        for path in std::env::split_paths(&paths) {
            let format = if path.extension().is_some_and(|ext| ext == "clap") { os_host::Format::Clap } else { os_host::Format::Vst3 };
            let lib = load_file(&path, format).unwrap();
            catalog.extend(lib.plugins().iter().map(|d| Available { lib: lib.clone(), desc: d.clone() }));
        }
    }
    for a in &catalog {
        let handle = a.lib.clone().create(&a.desc.id).expect("stock plug-in");
        let plugin = handle.lock().unwrap();
        let mut labels = vec![a.desc.name.clone()];
        labels.extend((0..plugin.param_count()).filter_map(|i| plugin.param_info(i)).map(|p| p.name));
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let mut canvas = os_ui::Canvas::new(280, 50, scale).unwrap();
            assert!(canvas.sync_stock_editor_theme());
            assert_eq!(canvas.ml_smooth, base.style.ml_smooth);
            assert_eq!(canvas.aero_editor(), base.style.fl_aero);
            assert_eq!(canvas.ml_clear, base.style.ml_clear);
            assert_eq!(canvas.neon_3036, base.style.neon_3036);
            for label in labels.iter().filter(|l| !l.trim().is_empty()) {
                let font = canvas.fit_font(os_ui::Font::new(12), label, 145.);
                assert!(font.natural && font.width == 0 && canvas.text_width(font, label) > 0.);
                canvas.text_clip(font, 1., 1., 145., base.text, label);
            }
            let mut pixels = vec![0; 280 * 50];
            canvas.copy_to_xrgb(&mut pixels);
            assert!(pixels.iter().any(|&pixel| pixel != pixels[0]));
        }
        println!("{}: {} labels", a.desc.name, labels.len());
        if base.style.fl_aero {
            println!("AERO_ENTRY\t{}\t{}\t{}\t{}", a.desc.name, a.desc.format.as_str(), a.desc.id, labels.len());
        }
    }
    os_theme::set_current(&before);
}

/// Run each catalog entry in a separate, time-bounded process. Report its
/// first block separately from the sustained cost against the device period.
#[test]
#[ignore]
fn audio_block_catalog_probe() {
    let mut catalog = builtin();
    catalog.extend(builtin_effects());
    if let Some(path) = std::env::var_os("ML_AUDIT_MODULE") {
        let path = Path::new(&path);
        let format = if path.extension().is_some_and(|ext| ext == "clap") { os_host::Format::Clap } else { os_host::Format::Vst3 };
        let lib = load_file(path, format).unwrap();
        catalog.extend(lib.plugins().iter().map(|d| Available { lib: lib.clone(), desc: d.clone() }));
    }
    let Ok(name) = std::env::var("ML_AUDIT_PLUGIN") else {
        for a in catalog { eprintln!("CATALOG {}",a.desc.name); }
        return;
    };
    let a = catalog.iter().find(|a|a.desc.name == name).expect("registered plugin");
    let handle = a.lib.clone().create(&a.desc.id).unwrap();
    let mut p = handle.lock().unwrap();
    let rate = 48000;
    assert!(p.activate(rate));
    if a.desc.name == LEMON_SAMPLER {
        let sample = fixture_mp3();
        let mut ch = crate::app::test_project().channels.remove(0);
        ch.sample_path = Some(sample);
        assert!(p.load_state(&sampler_state(&ch)));
    }
    for size in [16usize,32,64,128,256,512,1024,2048,4096,8192] {
        let mut left = vec![0.;size];
        let mut right = left.clone();
        let mut elapsed = Vec::with_capacity(96);
        let mut peak = 0.0f32;
        if a.desc.is_instrument() {
            for key in [36,60,64,67] { p.note_on(0,key,0.6); }
        }
        for i in 0..96 {
            if a.desc.is_instrument() {
                left.fill(0.);
                right.fill(0.);
                if i==80 { for key in [36,60,64,67] { p.note_off(0,key); } }
            } else {
                for (j,(l,r)) in left.iter_mut().zip(&mut right).enumerate() {
                    *l = 0.15 * ((i*size+j) as f32*0.039).sin();
                    *r = *l;
                }
            }
            let start = Instant::now();
            if a.desc.is_instrument() { p.process(rate,&mut left,&mut right); }
            else { p.process_fx(rate,&mut left,&mut right); }
            elapsed.push(start.elapsed().as_nanos());
            for v in left.iter().chain(&right) { assert!(v.is_finite(),"{name} {size}"); peak=peak.max(v.abs()); }
        }
        let first = elapsed.remove(0);
        elapsed.sort_unstable();
        eprintln!("DSP name={name} frames={size} first_ns={first} p99_ns={} max_ns={} peak={peak:.5}",elapsed[93],elapsed[94]);
    }
}

/// Lemon Sampler is compiled in: no `.clap` file is needed, and a sample loads into a running instance without
/// touching its other settings.
#[test]
fn builtin_lemon_sampler_takes_a_sample() {
    let mut pl = { let mut p = Plugins::default(); p.available = builtin(); p.scale = 1.0; p.set_rate(48000); p };
    let index = pl.index_of(LEMON_SAMPLER).expect("built-in Lemon Sampler");
    let mut ch = crate::projects::test_project().channels.remove(0);
    ch.envelopes[1].enabled = true;
    ch.envelopes[1].attack = 65536 / 2;
    pl.create_with(0, index, Some(&sampler_state(&ch))).unwrap();
    assert_eq!(pl.sampler_path(0).as_deref(), Some(""));
    let mp3 = fixture_mp3();
    assert!(pl.load_sample(0, &mp3));
    assert_eq!(pl.sampler_path(0).as_deref(), Some(mp3.as_str()));
    let st = pl.hosted[&0].plugin.lock().unwrap().save_state().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&st[8..]).unwrap();
    assert_eq!(v["params"]["envvol_on"], serde_json::json!({"bool": true}), "other settings kept");
    // And it sounds.
    let inst = pl.hosted[&0].plugin.clone() as SharedInstrument;
    let mut i = inst.lock().unwrap();
    i.note_on(0, 60, 0.8);
    let mut peak = 0.0f32;
    for _ in 0..50 {
        let (mut l, mut r) = (vec![0.0f32; 480], vec![0.0f32; 480]);
        i.process(48000, &mut l, &mut r);
        peak = l.iter().fold(peak, |m, v| m.max(v.abs()));
    }
    // The 0.5 s volume attack kept from the channel still fades the click (0.9 at 0.1 s) in.
    assert!(peak > 0.01 && peak < 0.3, "the mp3 plays through the kept envelope (peak {peak})");
}

/// Portamento and slide notes reach the built-in synths through the CLAP host as a key's tuning (spec:
/// audio/channel-voices.md): a note tuned an octave up sounds twice as high, and back at 0 as it started.
#[test]
fn builtin_synths_follow_the_hosts_tuning() {
    for name in [crate::osc3::LEMON_TRIO, crate::citrus::CITRUS] {
        let mut pl = { let mut p = Plugins::default(); p.available = builtin(); p.scale = 1.0; p.set_rate(48000); p };
        let index = pl.index_of(name).unwrap();
        pl.create_with(0, index, None).unwrap();
        let inst = pl.hosted[&0].plugin.clone() as SharedInstrument;
        let mut i = inst.lock().unwrap();
        // Rising zero crossings per second over 0.2 s.
        let rate = |i: &mut dyn os_engine::Instrument| {
            let mut all = Vec::new();
            for _ in 0..20 {
                let (mut l, mut r) = (vec![0.0f32; 480], vec![0.0f32; 480]);
                i.process(48000, &mut l, &mut r);
                all.extend(l);
            }
            all.windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count() as f64 / 0.2
        };
        i.note_on(0, 60, 0.8);
        rate(&mut *i);
        let plain = rate(&mut *i);
        i.tune(0, 60, 12.0);
        rate(&mut *i);
        let up = rate(&mut *i);
        i.tune(0, 60, 0.0);
        rate(&mut *i);
        let back = rate(&mut *i);
        assert!(plain > 50.0, "{name} sounds ({plain} Hz)");
        assert!((up / plain - 2.0).abs() < 0.1, "{name}: an octave up ({plain} -> {up})");
        assert!((back / plain - 1.0).abs() < 0.05, "{name}: back ({plain} -> {back})");
    }
}

#[test]
fn lemon_trio_glides_on_a_mono_portamento_channel() {
    let mut pl = { let mut p = Plugins::default(); p.available = builtin(); p.scale = 1.0; p.set_rate(48000); p };
    pl.create_with(0, pl.index_of(crate::osc3::LEMON_TRIO).unwrap(), None).unwrap();
    let inst = pl.hosted[&0].plugin.clone() as SharedInstrument;
    let misc = os_model::ChannelMisc { mono: true, porta: true, slide: 1.0, ..Default::default() };
    let mut ch = crate::projects::test_project().channels.remove(0);
    (ch.kind, ch.plugin, ch.misc, ch.sample_path) = (os_model::ChannelKind::Plugin, Some(crate::osc3::FILE_NAME.into()), misc, None);
    let project = os_model::Project { ppq: 96, tempo: Some(130.0), channels: vec![ch], ..Default::default() };
    let mut slib = os_engine::SampleLibrary::default();
    let mut e = os_engine::Engine::new(&project, &mut slib, 48000, os_engine::PlayMode::Pattern(1));
    e.clear_schedule();
    e.set_instrument(0, inst);
    let block = 480;
    let mut out = Vec::new();
    for b in 0..(48000 * 3 / block) {
        match b {
            10 => e.note_on(0, 48, 100),
            100 => e.note_on(0, 60, 100),
            _ => {}
        }
        let mut buf = vec![0.0f32; block * 2];
        e.process(&mut buf);
        out.extend(buf.chunks_exact(2).map(|f| f[0]));
    }
    let rate = |from: f32, to: f32| {
        let w = &out[(from * 48000.0) as usize..(to * 48000.0) as usize];
        w.windows(2).filter(|p| p[0] <= 0.0 && p[1] > 0.0).count() as f32 / (to - from)
    };
    let glide_s = (os_engine::laws::glide_ticks(1.0, 96) + 1) as f32 * 60.0 / (130.0 * 96.0);
    let (before, mid, after) = (rate(0.5, 0.95), rate(1.0 + glide_s * 0.4, 1.0 + glide_s * 0.6), rate(1.0 + glide_s + 0.05, 2.0));
    assert!(before > 50.0, "sounds: {before}");
    assert!((after / before - 2.0).abs() < 0.05, "glides to the octave: {before} -> {after}");
    assert!(mid / before > 1.15 && mid / before < 1.85, "between the keys mid-glide: {before} -> {mid}");
}

/// Hosted instruments' voices (spec: audio/voices.md §2-§5): Lemon Sampler counts a voice until its sample ends (the
/// plugin reports the end), Lemon Trio until its release is over; a reset (Stop) ends every voice at once. The
/// counts reach `Plugins::voices` through the instances' meters, without locking them.
#[test]
fn hosted_instrument_voices_follow_the_plugins() {
    let mut pl = { let mut p = Plugins::default(); p.available = builtin(); p.scale = 1.0; p.set_rate(48000); p };
    let sampler = pl.index_of(LEMON_SAMPLER).unwrap();
    pl.create_with(0, sampler, None).unwrap();
    // A tenth of a second of sound.
    let wav = std::env::temp_dir().join(format!("os-app-voices-{}.wav", std::process::id()));
    let frames: Vec<f32> = (0..4800).flat_map(|_| [0.25f32; 2]).collect();
    os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 48000, &frames).unwrap();
    assert!(pl.load_sample(0, &wav.to_string_lossy()));
    let osc = pl.index_of(crate::osc3::LEMON_TRIO).unwrap();
    pl.create_with(1, osc, None).unwrap();
    let run = |pl: &Plugins, key: usize, blocks: usize| {
        let inst = pl.hosted[&key].plugin.clone() as SharedInstrument;
        let mut i = inst.lock().unwrap();
        for _ in 0..blocks {
            let (mut l, mut r) = (vec![0.0f32; 480], vec![0.0f32; 480]);
            i.process(48000, &mut l, &mut r);
        }
    };
    let with = |pl: &Plugins, key: usize, f: &dyn Fn(&mut dyn os_engine::Instrument)| {
        let inst = pl.hosted[&key].plugin.clone() as SharedInstrument;
        f(&mut *inst.lock().unwrap());
    };
    assert_eq!(pl.voices(), 0);
    // Three sampler notes and a chord on the synth.
    with(&pl, 0, &|i| (60..63).for_each(|k| i.note_on(0, k, 0.8)));
    with(&pl, 1, &|i| [48, 52, 55].into_iter().for_each(|k| i.note_on(0, k, 0.8)));
    run(&pl, 0, 1);
    run(&pl, 1, 1);
    assert_eq!(pl.voices(), 6, "3 sampler voices + 3 synth voices");
    // The sample ends while the keys are still held: its voices end with it.
    run(&pl, 0, 20);
    assert_eq!(pl.hosted[&0].meter.as_ref().unwrap().voices(), 0, "the sampler's voices ended with the sample");
    assert_eq!(pl.voices(), 3);
    // Released: the synth's voices ring out, then end.
    with(&pl, 1, &|i| i.note_off(0, 48));
    run(&pl, 1, 200);
    assert_eq!(pl.voices(), 2, "the released voice ended after its release");
    // Stop resets the instruments: nothing sounds.
    with(&pl, 0, &|i| i.note_on(0, 60, 0.8));
    run(&pl, 0, 1);
    assert_eq!(pl.voices(), 3);
    for key in [0, 1] {
        with(&pl, key, &|i| i.reset());
    }
    assert_eq!(pl.voices(), 0, "Stop ends every voice");
    let _ = std::fs::remove_file(&wav);
}

/// A channel's stretch settings reach its Lemon Sampler (spec: audio/time-stretch.md "Fields"), which plays them:
/// in Stretch, twice as long with the pitch moved by PITCH alone.
#[test]
fn hosted_sampler_fitted_loop_stays_with_metronome() {
    let source_rate=44100u32;
    let frames=(16.0*60.0/126.0*source_rate as f64).round() as usize;
    let mut data=vec![0.0f32;frames*2];
    for beat in 0..16 {let at=(beat as f64*60.0/126.0*source_rate as f64).round() as usize;
        for j in 0..440 {let v=(j as f32*0.8).sin()*(-(j as f32)/60.0).exp()*0.8;data[(at+j)*2]=v;data[(at+j)*2+1]=v;}
    }
    let path=std::env::temp_dir().join(format!("lemon-hosted-126-{}.wav",std::process::id()));
    os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(),source_rate,&data).unwrap();
    for rate in [44100,48000] {
        let mut pl=instruments_at(rate);
        let index=pl.index_of(LEMON_SAMPLER).unwrap();
        let mut ch=crate::app::test_project().channels.remove(0);
        ch.kind=os_model::ChannelKind::AudioClip;ch.sample_path=Some(path.to_string_lossy().into_owned());
        ch.sound.set_stretch_time(16.0);ch.sound.stretch[3]=os_model::stretch_mode::AUTO as u32;
        let mut fitted=ch.sound;
        crate::loop_fit::set_fitted_time(&mut fitted,16.0);
        ch.sound.stretch=[0;4];
        pl.create_with(0,index,Some(&sampler_state(&ch))).unwrap();
        assert!(pl.set_sampler_stretch(0,&fitted));
        let inst=pl.hosted[&0].plugin.clone() as SharedInstrument;
        let mut inst=inst.lock().unwrap();
        let info=os_engine::TransportInfo{playing:true,tempo:120.0,frame:0,beats:0.0,bar_start:0.0,bar:0,numerator:4,denominator:4,looping:None};
        inst.note_on(0,60,1.0);
        let mut out=Vec::new();
        while out.len()<rate as usize*8 {let (mut l,mut r)=(vec![0.0;256],vec![0.0;256]);inst.transport(&info.advanced(out.len() as u64,rate));inst.process(rate,&mut l,&mut r);out.extend(l);}
        for beat in 1..16 {let target=beat*rate as usize/2;let radius=rate as usize/5;
            let peak=(target-radius..target+radius).max_by(|a,b|out[*a].abs().total_cmp(&out[*b].abs())).unwrap();
            let ms=(peak as f64-target as f64)*1000.0/rate as f64;
            eprintln!("rate {rate}, beat {beat}, offset {ms:.2} ms");
            assert!(out[peak].abs()>0.01,"missing beat {beat}");
            assert!(ms.abs()<20.0,"hosted playback drift at rate {rate}, beat {beat}: {ms} ms");
        }
    }
    let _=std::fs::remove_file(path);
}

/// A channel's stretch settings reach its Lemon Sampler (spec: audio/time-stretch.md "Fields"), which plays them:
/// in Stretch, twice as long with the pitch moved by PITCH alone.
#[test]
fn builtin_lemon_sampler_takes_the_stretch_settings() {
    let mut pl = { let mut p = Plugins::default(); p.available = builtin(); p.scale = 1.0; p.set_rate(48000); p };
    let index = pl.index_of(LEMON_SAMPLER).expect("built-in Lemon Sampler");
    let wav = std::env::temp_dir().join(format!("os-app-sampler-stretch-{}.wav", std::process::id()));
    let tone: Vec<f32> = (0..48000)
        .flat_map(|i| {
            let v = ((f64::from(i) * 440.0 * std::f64::consts::TAU / 48000.0).sin() * 0.5) as f32;
            [v, v]
        })
        .collect();
    os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 48000, &tone).unwrap();
    let mut ch = crate::projects::test_project().channels.remove(0);
    // Stretch (a realtime method), twice as long, 300 cents up.
    ch.sound.stretch = [0, 300, 10000, (-1i32) as u32];
    pl.create_with(0, index, Some(&sampler_state(&ch))).unwrap();
    assert!(pl.load_sample(0, &wav.to_string_lossy()));
    let params = |pl: &Plugins| {
        let st = pl.hosted[&0].plugin.lock().unwrap().save_state().unwrap();
        serde_json::from_slice::<serde_json::Value>(&st[8..]).unwrap()["params"].clone()
    };
    let f = |v: &serde_json::Value| v["f32"].as_f64().unwrap();
    let p = params(&pl);
    assert_eq!(p["ts_mode"], serde_json::json!({"i32": 1}), "Stretch");
    assert!((f(&p["ts_mul"]) - 0.75).abs() < 1e-6, "x2");
    assert!((f(&p["ts_pitch"]) - 0.625).abs() < 1e-6, "+300 cents");
    let mut out = Vec::new();
    {
        let inst = pl.hosted[&0].plugin.clone() as SharedInstrument;
        let mut i = inst.lock().unwrap();
        i.note_on(0, 60, 0.8);
        for _ in 0..250 {
            let (mut l, mut r) = (vec![0.0f32; 480], vec![0.0f32; 480]);
            i.process(48000, &mut l, &mut r);
            out.extend_from_slice(&l);
        }
    }
    let mid = &out[24000..72000];
    let ups: Vec<usize> = mid.windows(2).enumerate().filter(|(_, w)| w[0] < 0.0 && w[1] >= 0.0).map(|(i, _)| i).collect();
    let hz = (ups.len() - 1) as f64 * 48000.0 / (ups[ups.len() - 1] - ups[0]) as f64;
    assert!((hz - 440.0 * 2f64.powf(0.25)).abs() < 4.0, "{hz} Hz");
    let late = &out[80000..92000];
    assert!(late.iter().map(|v| v * v).sum::<f32>() / late.len() as f32 > 0.0025, "still playing after the sample's own length");
    // A stretch time set from the playlist: 4 beats = 16 steps, the multiplier back at 1.
    let mut sound = ch.sound;
    sound.set_stretch_time(4.0);
    assert!(pl.set_sampler_stretch(0, &sound));
    let p = params(&pl);
    assert!((lemon_sampler::params::time_steps(f(&p["ts_time"]) as f32) - 16.0).abs() < 1e-3);
    assert!((f(&p["ts_mul"]) - 0.5).abs() < 1e-6);
    assert_eq!(p["ts_mode"], serde_json::json!({"i32": 1}), "the method kept");
    let _ = std::fs::remove_file(&wav);
}

/// A channel's sample settings reach its Lemon Sampler (spec: audio/precomputed-effects.md "Settings",
/// audio/channel-filter.md, audio/declick.md): the knobs stand where the file's values put them, the file's own
/// values travel whole, and the sample is played as they build it.
#[test]
fn builtin_lemon_sampler_takes_the_sample_settings() {
    use lemon_sampler::params::fx_from_text;
    use os_model::SampleFx;
    let mut pl = { let mut p = Plugins::default(); p.available = builtin(); p.scale = 1.0; p.set_rate(48000); p };
    let index = pl.index_of(LEMON_SAMPLER).expect("built-in Lemon Sampler");
    let saved = |pl: &Plugins, row| {
        let st = pl.hosted[&row].plugin.lock().unwrap().save_state().unwrap();
        serde_json::from_slice::<serde_json::Value>(&st[8..]).unwrap()
    };
    let f = |v: &serde_json::Value| v["f32"].as_f64().unwrap();
    let mut ch = crate::projects::test_project().channels.remove(0);
    let fx = SampleFx {
        flags: SampleFx::REVERSE | SampleFx::SWAP,
        boost: 128,
        stereo_delay: 1024,
        trim: 32768,
        normalize: true,
        start_bits: 0.25f64.to_bits(),
        loop_follows_reverse: true,
        ..SampleFx::default()
    };
    ch.sound.fx = fx;
    (ch.sound.cutoff, ch.sound.resonance, ch.sound.filter_type, ch.sound.declick, ch.sound.sampler_flags) = (128, 64, 3, 2, Some(2));
    pl.create_with(0, index, Some(&sampler_state(&ch))).unwrap();
    let v = saved(&pl, 0);
    let p = &v["params"];
    assert_eq!((&p["fx_reverse"], &p["fx_swap"], &p["fx_normalize"]), (&serde_json::json!({"bool": true}), &serde_json::json!({"bool": true}), &serde_json::json!({"bool": true})));
    assert_eq!((&p["fx_clip"], &p["fx_fade_stereo"]), (&serde_json::json!({"bool": false}), &serde_json::json!({"bool": false})));
    assert!((f(&p["fx_boost"]) - 0.5).abs() < 1e-6 && (f(&p["fx_sdelay"]) + 0.5).abs() < 1e-6 && f(&p["fx_trim"]) == 1.0);
    assert!((f(&p["fx_start"]) - 0.25).abs() < 1e-9 && f(&p["fx_length"]) == 1.0);
    assert!((f(&p["f_cut"]) - 0.5).abs() < 1e-9 && (f(&p["f_res"]) - 0.25).abs() < 1e-9);
    assert_eq!((&p["f_type"], &p["declick"]), (&serde_json::json!({"i32": 3}), &serde_json::json!({"i32": 2})));
    assert_eq!(p["loop_use"], serde_json::json!({"bool": false}), "sampler flags without 8");
    // The file's values whole: the trim threshold beyond the knob's range is kept.
    let field: String = serde_json::from_str(v["fields"]["file-settings"].as_str().unwrap()).unwrap();
    assert_eq!(fx_from_text(&field), Some(fx));

    // The sound: reversed and swapped, nothing else.
    let wav = std::env::temp_dir().join(format!("os-app-sampler-fx-{}.wav", std::process::id()));
    let frames: Vec<f32> = (0..1000).flat_map(|i| [i as f32 / 1000.0, -(i as f32) / 2000.0]).collect();
    os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 48000, &frames).unwrap();
    let mut ch = crate::projects::test_project().channels.remove(0);
    ch.sound.fx = SampleFx { flags: SampleFx::REVERSE | SampleFx::SWAP, ..SampleFx::default() };
    pl.create_with(1, index, Some(&sampler_state(&ch))).unwrap();
    assert!(pl.load_sample(1, &wav.to_string_lossy()));
    let inst = pl.hosted[&1].plugin.clone() as SharedInstrument;
    let mut i = inst.lock().unwrap();
    let (mut l, mut r) = (vec![0.0f32; 480], vec![0.0f32; 480]);
    for _ in 0..20 {
        // The processed sample is built in the background: wait for it.
        i.process(48000, &mut l, &mut r);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    i.note_on(0, 60, 100.0 / 128.0);
    let (mut l, mut r) = (vec![0.0f32; 480], vec![0.0f32; 480]);
    i.process(48000, &mut l, &mut r);
    assert!((l[0] + 999.0 / 2000.0).abs() < 1e-6 && (r[0] - 0.999).abs() < 1e-6, "{} {}", l[0], r[0]);
    assert!((l[10] + 989.0 / 2000.0).abs() < 1e-6 && (r[10] - 0.989).abs() < 1e-6, "{} {}", l[10], r[10]);
    drop(i);
    let _ = std::fs::remove_file(&wav);
}

/// Lemon Sampler's root note page edits reach the channel as they happen (`misc_param`): the engine plays the main
/// pitch switch; the key zone's top key is FL's "no zone".
#[test]
fn lemon_sampler_root_page_edits_give_the_channel_settings() {
    use lemon_sampler::params::KEY_MAX;
    let mut m = os_model::ChannelMisc::default();
    assert!(misc_param("Affected by the main pitch", 0.0, &mut m) && !m.main_pitch);
    assert!(misc_param("Add root note to key", 1.0, &mut m) && m.add_key);
    assert!(misc_param("Root note", 48.0 / f64::from(KEY_MAX), &mut m) && m.root == 48);
    assert!(misc_param("Fine tuning", 0.4, &mut m) && m.fine == -20);
    assert!(misc_param("Zone low key", 37.0 / f64::from(KEY_MAX), &mut m) && misc_param("Zone high key", 1.0, &mut m));
    assert_eq!(m.key_range, [37, 256]);
    assert!(!misc_param("Pitch shift", 0.5, &mut m));
}

/// A Lemon Sampler state that names no sample (an undone load into an empty channel, `history`) leaves it with
/// none: a note plays nothing.
#[test]
fn sampler_save_includes_edits_before_the_next_audio_or_idle_tick() {
    let mut pl=instruments_at(48000);
    let index=pl.index_of(LEMON_SAMPLER).unwrap();pl.create_with(0,index,None).unwrap();
    for (name,value) in [("Sample end",0.6),("Quick fade in",0.25),("Quick fade out",0.5)] {
        assert!(pl.set_param_named(0,name,value));
    }
    let saved=pl.state(0).unwrap();
    let v:serde_json::Value=serde_json::from_slice(&saved[8..]).unwrap();
    for (id,value) in [("fx_length",0.6),("fx_in",0.25),("fx_out",0.5)] {
        assert!((v["params"][id]["f32"].as_f64().unwrap()-value).abs()<1e-6,"{id}: {}",v["params"][id]);
    }
    pl.create_with(1,index,Some(&saved)).unwrap();
    let reopened=pl.state(1).unwrap();
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&reopened[8..]).unwrap()["params"],v["params"]);
}

/// A Lemon Sampler state that names no sample (an undone load into an empty channel, `history`) leaves it with
/// none: a note plays nothing.
#[test]
fn lemon_sampler_state_without_a_sample_plays_nothing() {
    let mut pl = { let mut p = Plugins::default(); p.available = builtin(); p.scale = 1.0; p.set_rate(48000); p };
    let index = pl.index_of(LEMON_SAMPLER).expect("built-in Lemon Sampler");
    let wav = std::env::temp_dir().join(format!("os-app-sampler-cleared-{}.wav", std::process::id()));
    let tone: Vec<f32> = (0..9600).flat_map(|i| [((i as f32) * 0.0576).sin() * 0.5; 2]).collect();
    os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 48000, &tone).unwrap();
    pl.create_with(0, index, None).unwrap();
    assert!(pl.load_sample(0, &wav.to_string_lossy()));
    let peak = |pl: &Plugins| {
        let inst = pl.hosted[&0].plugin.clone() as SharedInstrument;
        let mut i = inst.lock().unwrap();
        i.reset();
        i.note_on(0, 60, 0.8);
        let mut m = 0f32;
        for _ in 0..10 {
            let (mut l, mut r) = (vec![0.0f32; 480], vec![0.0f32; 480]);
            i.process(48000, &mut l, &mut r);
            m = l.iter().chain(&r).fold(m, |a, v| a.max(v.abs()));
        }
        m
    };
    assert!(peak(&pl) > 0.05, "the sample plays");
    assert!(pl.set_sampler(0, Some(""), &[]));
    assert_eq!(pl.sampler_path(0).as_deref(), Some(""));
    assert_eq!(peak(&pl), 0.0, "nothing plays");
    let _ = std::fs::remove_file(&wav);
}

/// Lemon Sampler's time-stretch parameters read back into the channel's stretch settings (`stretch_param`, the
/// inverse of `stretch_params`): what the app does with the editor's edits (spec: ui/playlist.md §9c).
#[test]
fn lemon_sampler_stretch_parameters_give_the_channel_settings() {
    let mut pl = { let mut p = Plugins::default(); p.available = builtin(); p.scale = 1.0; p.set_rate(48000); p };
    let index = pl.index_of(LEMON_SAMPLER).expect("built-in Lemon Sampler");
    let mut ch = crate::projects::test_project().channels.remove(0);
    let read = |pl: &Plugins| {
        let p = pl.hosted[&0].plugin.lock().unwrap();
        let mut st = [0u32; 4];
        let n = (0..p.param_count()).filter_map(|i| p.param_info(i)).filter(|i| stretch_param(&i.name, p.param_value(i.id).unwrap(), &mut st)).count();
        assert_eq!(n, 4, "the four stretch parameters by name");
        st
    };
    // Stretch, x2, +300 cents.
    ch.sound.stretch = [0, 300, 10000, (-1i32) as u32];
    pl.create_with(0, index, Some(&sampler_state(&ch))).unwrap();
    assert_eq!(read(&pl), ch.sound.stretch);
    // A time of 4 beats (768 / 192), the multiplier back at 1; e2 speech, -1200 cents.
    ch.sound.stretch = [768f32.to_bits(), (-1200i32) as u32, 0, 9];
    assert!(pl.set_sampler_stretch(0, &ch.sound));
    assert_eq!(read(&pl), ch.sound.stretch);
    // Resample, x0.25.
    ch.sound.stretch = [0, 0, (-20000i32) as u32, 0];
    assert!(pl.set_sampler_stretch(0, &ch.sound));
    assert_eq!(read(&pl), ch.sound.stretch);
}

/// The built-in Lemon Parametric EQ starts from a project file's EQ state, plays it, and gives the state back
/// (spec: plugins/lemon-parametric-eq-2.md §8).
#[test]
#[cfg(feature = "stock-parametric-eq-2")]
fn builtin_parametric_eq_takes_and_gives_the_file_state() {
    use lemon_parametric_eq_2::params::{default_state, field, plugin_state_from_fl, set_field};
    let mut pl = { let mut p = Plugins::default(); p.effects = builtin_effects(); p.scale = 1.0; p.set_rate(48000); p };
    let index = pl.effect_index(LEMON_EQ).expect("built-in EQ");
    // Band 4 (default frequency: the middle of the scale) at +12 dB.
    let mut fl = default_state();
    set_field(&mut fl, 4, 1200);
    pl.create_effect(3, 2, index, Some(&plugin_state_from_fl(&fl))).unwrap();
    let key = fx_key(3, 2);
    let back = pl.eq_file_state(key).expect("EQ state");
    assert_eq!(field(&back, 4), 1200);
    assert_eq!(back, fl, "the whole file state comes back");
    // A sine at the band's frequency comes out about 4 times louder.
    let hz = os_engine::effects::eq::freq_hz(os_engine::effects::eq::default_freq(3));
    let fx = pl.hosted[&key].plugin.clone() as SharedEffect;
    let mut f = fx.lock().unwrap();
    let mut peak = 0.0f32;
    for block in 0..40 {
        let mut l: Vec<f32> = (0..480).map(|i| (0.1 * (std::f64::consts::TAU * hz * f64::from(block * 480 + i) / 48000.0).sin()) as f32).collect();
        let mut r = l.clone();
        f.process_fx(48000, &mut l, &mut r);
        if block > 20 {
            peak = l.iter().fold(peak, |m, v| m.max(v.abs()));
        }
    }
    assert!((peak - 0.398).abs() < 0.03, "+12 dB at the band (peak {peak})");
    assert_eq!(slot_label(EQ_FILE_NAME), LEMON_EQ);
    assert_eq!(new_slot(LEMON_EQ).name, EQ_FILE_NAME);
    assert_eq!(slot_label(LOVE_PHILTER_FILE_NAME), PULP_FILTER);
    assert_eq!(new_slot(PULP_FILTER).name, LOVE_PHILTER_FILE_NAME);
    assert_eq!(slot_label(MAXIMUS_FILE_NAME), PRESS);
    assert_eq!(new_slot(PRESS).name, MAXIMUS_FILE_NAME);
}

/// Playlist clips through Lemon Sampler (spec: plugins/lemon-sampler.md §7): a note can start partway into the sample
/// (per-note modulation of the start offset) and a choke ends it at once.
#[test]
fn lemon_sampler_starts_late_and_chokes() {
    let mut pl = { let mut p = Plugins::default(); p.available = builtin(); p.scale = 1.0; p.set_rate(48000); p };
    let index = pl.index_of(LEMON_SAMPLER).unwrap();
    pl.create_with(0, index, None).unwrap();
    // One second: silent first half, 0.5 in the second.
    let wav = std::env::temp_dir().join(format!("os-app-start-late-{}.wav", std::process::id()));
    let frames: Vec<f32> = (0..48000).flat_map(|i| if i < 24000 { [0.0; 2] } else { [0.5; 2] }).collect();
    os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 48000, &frames).unwrap();
    assert!(pl.load_sample(0, &wav.to_string_lossy()));
    let inst = pl.hosted[&0].plugin.clone() as SharedInstrument;
    let mut i = inst.lock().unwrap();
    let mut block = |i: &mut dyn os_engine::Instrument| {
        let (mut l, mut r) = (vec![0.0f32; 480], vec![0.0f32; 480]);
        i.process(48000, &mut l, &mut r);
        l.iter().fold(0.0f32, |m, v| m.max(v.abs()))
    };
    // From the top: the first 100 ms are silent.
    i.note_on(0, 60, 0.78);
    assert!((0..10).all(|_| block(&mut *i) < 1e-4), "plays from the top");
    i.choke(0, 60);
    for _ in 0..10 {
        block(&mut *i);
    }
    // Started halfway: sound at once (after the declick fade-in).
    i.note_on_from(0, 60, 0.78, 0.5);
    let first: Vec<f32> = (0..5).map(|_| block(&mut *i)).collect();
    assert!(first.iter().any(|&p| p > 0.1), "starts in the loud half: {first:?}");
    // A choke silences it within the declick out time.
    i.choke(0, 60);
    let after: Vec<f32> = (0..10).map(|_| block(&mut *i)).collect();
    assert!(after[3..].iter().all(|&p| p < 1e-4), "choked: {after:?}");
}

/// `<target>/bundled/<file>` of this test's build folder (`cargo run -p bundle-plugins`), if built.
fn bundled(file: &str) -> Option<PathBuf> {
    let target = std::env::current_exe().ok()?.parent()?.parent()?.parent()?.to_path_buf();
    Some(target.join("bundled").join(file)).filter(|p| p.exists())
}

/// A VST3 instrument hosts like a CLAP one (spec: plugins/vst3-hosting.md): created, given state bytes, played;
/// the same plugin in both formats gets format labels in the picker and each label finds its own entry.
#[test]
fn vst3_plugins_host_like_clap_ones() {
    let (Some(clap), Some(vst3)) = (bundled("Lemon Sampler.clap"), bundled("Lemon Sampler.vst3")) else { return };
    let available = |p: &std::path::Path, load: fn(&std::path::Path) -> Result<Arc<dyn Library>, String>| {
        let lib = load(p).unwrap();
        Available { desc: lib.plugins()[0].clone(), lib }
    };
    let mut pl = { let mut p = Plugins::default(); p.available = vec![
            available(&clap, |p| os_clap::Library::load(p).map(|l| l as Arc<dyn Library>)),
            available(&vst3, |p| os_vst3::Module::load(p).map(|l| l as Arc<dyn Library>)),
        ]; p.scale = 1.0; p.set_rate(48000); p };
    assert_eq!(pl.index_of("Lemon Sampler"), Some(0), "a name finds the first");
    pl.create(0, 1).unwrap();
    let d = pl.descriptor(0).unwrap();
    assert_eq!(d.format, os_host::Format::Vst3);
    assert!(d.uid().starts_with("vst3:") && d.uid().len() == 5 + 32);
    let wav = std::env::temp_dir().join(format!("os-app-vst3-{}.wav", std::process::id()));
    os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 48000, &[0.5; 9600]).unwrap();
    // A VST3 instance takes a bare component state too (here Lemon Sampler's JSON with the sample).
    let json = format!("{{\"version\":\"0.0.1\",\"params\":{{}},\"fields\":{{\"sample-path\":{}}}}}", json_text(&json_text(&wav.to_string_lossy())));
    assert!(pl.set_state(0, json.as_bytes()), "the sample reaches the VST3 instance");
    let state = pl.state(0).unwrap();
    assert!(os_vst3::fl_state::FlState::parse(&state).is_some(), "state bytes are in FL Studio's wrapper layout");
    assert!(pl.set_state(0, &state));
    let (_, inst) = pl.instruments().pop().unwrap();
    let mut i = inst.lock().unwrap();
    let (mut l, mut r) = (vec![0.0f32; 512], vec![0.0f32; 512]);
    i.note_on(0, 60, 0.8);
    i.process(48000, &mut l, &mut r);
    assert!(l.iter().any(|v| v.abs() > 0.1), "plays");
}

/// A VST3 instrument channel and a VST3 effect in a mixer slot are saved as wrapped plugins naming the class id, and
/// the reopened project hosts the same classes with the saved state (spec: plugins/vst3-hosting.md §8,
/// flp/events/plugins.md §4).
#[test]
#[allow(deprecated)]
fn vst3_plugins_save_and_reopen() {
    let (Some(smp), Some(eq)) = (bundled("Lemon Sampler.vst3"), bundled("Lemon Parametric EQ.vst3")) else { return };
    let load = |p: &std::path::Path| {
        let lib = os_vst3::Module::load(p).map(|l| l as Arc<dyn Library>).unwrap();
        Available { desc: lib.plugins()[0].clone(), lib }
    };
    let path = std::env::temp_dir().join(format!("openstudio-vst3-{}.flp", std::process::id()));
    let wav = std::env::temp_dir().join(format!("os-app-vst3-save-{}.wav", std::process::id()));
    os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 48000, &[0.25; 4800]).unwrap();
    let mut a = crate::app::App::new(None);
    a.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
    a.state.session.file = None;
    a.state.session.path = None;
    a.state.session.plugins.available = vec![load(&smp)];
    a.state.session.plugins.effects = vec![load(&eq)];
    let row = crate::projects::add_plugin_channel(a.state.session.project.get_mut(), "Lemon Sampler");
    a.state.session.plugins.create(row, 0).unwrap();
    a.state.session.hosted_rows.push(row);
    let json = format!("{{\"version\":\"0.0.1\",\"params\":{{}},\"fields\":{{\"sample-path\":{}}}}}", json_text(&json_text(&wav.to_string_lossy())));
    assert!(a.state.session.plugins.set_state(row, json.as_bytes()));
    a.state.session.project.get_mut().mixer[3].slots[2] = Some(os_model::SlotPlugin { id: os_model::Id::NONE, name: "Lemon Parametric EQ".into(), state: Vec::new(), midi: Default::default() });
    a.state.session.plugins.create_effect(3, 2, 0, None).unwrap();
    // An edit of the effect, through the hosting layer, flushed into its processor.
    {
        let mut fx = a.state.session.plugins.hosted[&fx_key(3, 2)].plugin.lock().unwrap();
        let id = (0..fx.param_count()).filter_map(|i| fx.param_info(i)).find(|p| !p.read_only && !p.hidden && p.automatable).unwrap().id;
        assert!(fx.set_param(id, 0.3));
        assert!(fx.activate(48000));
        fx.idle();
        std::thread::sleep(Duration::from_millis(60));
        fx.idle();
    }
    let (ch_state, fx_state) = (a.state.session.plugins.state(row).unwrap(), a.state.session.plugins.state(fx_key(3, 2)).unwrap());
    let fl = |b: &[u8]| os_vst3::fl_state::FlState::parse(b).is_some();
    assert!(fl(&ch_state) && fl(&fx_state), "saved in FL Studio's wrapper layout");
    a.save_to(path.clone());
    assert!(a.state.message.as_deref().is_some_and(|m| m.starts_with("Saved")), "{:?}", a.state.message);

    // The file names each class by its id.
    let saved = os_flp::project::load(&os_flp::FlpFile::parse(&std::fs::read(&path).unwrap()).unwrap()).unwrap();
    let r = crate::project_plugins::wrapped_channel(&saved.channels[row]).unwrap();
    assert_eq!((r.format.as_str(), r.id.as_str(), r.name.as_str()), ("vst3", a.state.session.plugins.available[0].desc.id.as_str(), "Lemon Sampler"));
    assert_eq!(r.state, ch_state);
    let s = crate::project_plugins::wrapped_slot(saved.mixer[3].slots[2].as_ref().unwrap()).unwrap();
    assert_eq!((s.format.as_str(), s.id.as_str()), ("vst3", a.state.session.plugins.effects[0].desc.id.as_str()));
    assert_eq!(s.state, fx_state);

    // Reopened: found by class id even when the plugin file is named differently now.
    let mut b = crate::app::App::new(None);
    let (mut i, mut e) = (load(&smp), load(&eq));
    i.desc.path = "D:/moved/Renamed.vst3".into();
    e.desc.path = "D:/moved/Other.vst3".into();
    b.state.session.plugins.available = vec![i];
    b.state.session.plugins.effects = vec![e];
    b.open(path.clone());
    b.sync_wrapped();
    let _ = std::fs::remove_file(&path);
    assert!(b.state.session.hosted_rows.contains(&row), "{:?}", b.state.message);
    assert_eq!(b.state.session.plugins.descriptor(row).unwrap().format, os_host::Format::Vst3);
    assert_eq!(b.state.session.plugins.state(row).as_deref(), Some(&ch_state[..]));
    assert_eq!(b.state.session.plugins.state(fx_key(3, 2)).as_deref(), Some(&fx_state[..]));
    assert_eq!(crate::edit::mixer::slot_name(&b.state.session, 3, 2).as_deref(), Some("Lemon Parametric EQ"));
}

/// An instance that records the thread it is destroyed on.
struct Tracked(os_host::Descriptor, Arc<Mutex<Option<std::thread::ThreadId>>>);
impl Drop for Tracked {
    fn drop(&mut self) {
        *self.1.lock().unwrap() = Some(std::thread::current().id());
    }
}
impl os_engine::Instrument for Tracked {
    fn note_on(&mut self, _: u32, _: u8, _: f32) {}
    fn note_off(&mut self, _: u32, _: u8) {}
    fn process(&mut self, _: u32, _: &mut [f32], _: &mut [f32]) {}
}
impl os_engine::HostedEffect for Tracked {
    fn process_fx(&mut self, _: u32, _: &mut [f32], _: &mut [f32]) {}
}
impl os_host::Plugin for Tracked {
    fn editor_layout_job(&mut self, size: Option<(u32, u32)>) -> Option<os_host::EditorLayoutJob> {
        let ui_thread = std::thread::current().id();
        let size = size?;
        Some(Box::new(move || {
            assert_eq!(std::thread::current().id(), ui_thread);
            std::thread::sleep(Duration::from_millis(32));
            Some(os_host::EditorLayout { size, resizable: true })
        }))
    }
    fn take_ui_job(&mut self) -> Option<os_host::UiJob> {
        let thread = std::thread::current().id();
        Some(Box::new(move || {
            assert_eq!(std::thread::current().id(), thread);
            std::thread::sleep(std::time::Duration::from_millis(50));
        }))
    }
    fn editor_session(&mut self) -> Option<os_host::EditorSession> {
        let thread = std::thread::current().id();
        Some(Box::new(move |_| {
            assert_eq!(std::thread::current().id(), thread, "editor stays on UI thread");
            std::thread::sleep(std::time::Duration::from_millis(50));
            Ok((320, 240))
        }))
    }
    fn desc(&self) -> &os_host::Descriptor {
        &self.0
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
    fn open_editor(&mut self, _: *mut c_void, _: f32) -> Result<(u32, u32), String> {
        Err(String::new())
    }
    fn editor_size(&self) -> Option<(u32, u32)> {
        None
    }
    fn close_editor(&mut self) {}
    fn save_state(&self) -> Option<Vec<u8>> {
        None
    }
    fn load_state(&mut self, _: &[u8]) -> bool {
        false
    }
}

#[test]
#[cfg(plugin_windows)]
fn editorless_plugin_uses_host_body_without_any_vendor_open_action(){
    let plugin:SharedPlugin=Arc::new(Mutex::new(Tracked(builtin_effects()[0].desc.clone(),Arc::new(Mutex::new(None)))));
    assert_eq!(crate::editor_host::open_editor_body(&plugin,std::ptr::null_mut(),1.).unwrap(),None);
}

#[test]
fn slow_editor_updates_leave_audio_instance_available() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    let plugin: SharedPlugin = Arc::new(Mutex::new(Tracked(
        builtin_effects()[0].desc.clone(), Arc::new(Mutex::new(None)),
    )));
    let mut plugins = Plugins::default();
    plugins.hosted.insert(0, Hosted::new(plugin.clone()));
    let stop = Arc::new(AtomicBool::new(false));
    let blocks = Arc::new(AtomicUsize::new(0));
    let done = stop.clone();
    let count = blocks.clone();
    let worker = std::thread::spawn(move || {
        let (mut left, mut right) = ([0.1; 64], [0.1; 64]);
        while !done.load(Ordering::Acquire) {
            if let Ok(mut p) = plugin.try_lock() {
                p.process_fx(48000, &mut left, &mut right);
                count.fetch_add(1, Ordering::Release);
            }
            std::thread::sleep(Duration::from_micros(1333));
        }
    });
    // The best of three: a busy computer may hold the audio thread back for a moment.
    let progress = [(); 3].map(|()| {
        let before = blocks.load(Ordering::Acquire);
        EditorHost::default().idle(&mut plugins, |_| None);
        blocks.load(Ordering::Acquire) - before
    });
    stop.store(true, Ordering::Release);
    worker.join().unwrap();
    assert!(progress.iter().any(|&blocks| blocks > 2), "slow editor blocked audio for 50 ms: {progress:?} blocks");
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn rack_measure_open_and_close_release_the_processor() {
    let plugin: SharedPlugin = Arc::new(Mutex::new(Tracked(
        builtin_effects()[0].desc.clone(), Arc::new(Mutex::new(None)),
    )));
    let mut actions = RackEditorActions::new(&plugin, plugin.try_lock().unwrap());
    let _audio = plugin.try_lock().expect("rack measurements must release the instance");
    let parent = std::ptr::null_mut();
    assert_eq!(actions.probe(parent, 1.).unwrap(), (320, 240));
    assert_eq!(actions.open(parent, 1.25).unwrap(), (320, 240));
    actions.close();
}

#[test]
fn editor_lifecycle_keeps_processing_at_64_samples() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    let plugin: SharedPlugin = Arc::new(Mutex::new(Tracked(
        builtin_effects()[0].desc.clone(), Arc::new(Mutex::new(None)),
    )));
    let stop = Arc::new(AtomicBool::new(false));
    let blocks = Arc::new(AtomicUsize::new(0));
    let audio = plugin.clone();
    let done = stop.clone();
    let count = blocks.clone();
    let worker = std::thread::spawn(move || {
        let mut left = [0.1; 64];
        let mut right = [0.1; 64];
        while !done.load(Ordering::Acquire) {
            if let Ok(mut instance) = audio.try_lock() {
                instance.process_fx(48000, &mut left, &mut right);
                assert!(left.iter().chain(&right).all(|&v| v == 0.1));
                count.fetch_add(1, Ordering::Release);
            }
            std::thread::sleep(std::time::Duration::from_micros(1333));
        }
    });
    let mut progress = Vec::new();
    for _ in 0..10 {
        for action in [os_host::EditorAction::Open { parent: std::ptr::null_mut(), scale: 1.0 }, os_host::EditorAction::Close] {
            let before = blocks.load(Ordering::Acquire);
            editor_action(&plugin, action).unwrap();
            progress.push(blocks.load(Ordering::Acquire) - before);
        }
    }
    stop.store(true, Ordering::Release);
    worker.join().unwrap();
    // An editor holding the plug-in leaves room for one block before it and one after. A busy computer may hold the
    // audio thread back for a moment too, but not every time.
    let free = progress.iter().filter(|&&blocks| blocks > 2).count();
    assert!(free * 4 >= progress.len() * 3, "audio progress during the editor operations: {progress:?}");
}

#[cfg(plugin_windows)]
#[test]
fn slow_editor_resize_keeps_processing_at_64_samples() {
    let fx = &builtin_effects()[0];
    let plugin: SharedPlugin = Arc::new(Mutex::new(Tracked(fx.desc.clone(), Arc::new(Mutex::new(None)))));
    for (request, expected) in [((800, 450), (1000, 563)), ((1280, 720), (1600, 900)), ((640, 360), (800, 450))] {
        let job = prepare_editor_layout(&mut *plugin.lock().unwrap(), Some(request), 1.25).unwrap();
        let audio = plugin.clone();
        let (start, go) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            let mut left = [0.1; 64];
            let mut right = [0.1; 64];
            let mut instance = audio.try_lock().expect("the resize work must release the processing lock");
            start.send(()).unwrap();
            for _ in 0..24 {
                instance.process_fx(48000, &mut left, &mut right);
                std::thread::sleep(Duration::from_micros(1333));
            }
            assert!(left.iter().chain(&right).all(|&sample| sample == 0.1));
        });
        go.recv_timeout(Duration::from_secs(2)).unwrap();
        let layout = job().unwrap();
        worker.join().unwrap();
        assert!(layout.resizable);
        assert_eq!(layout.size, expected);
    }
}

/// The UI locks an instance for its per-tick jobs only when it has work: its attention count moved, its editor is
/// open, or `PLUGIN_LOOK_EVERY` passed; an instance without a count is looked at on every tick (spec:
/// audio/implementing.md "Playing live").
#[test]
fn instances_are_looked_at_when_they_ask() {
    let fx = &builtin_effects()[0];
    let h = Hosted::new(fx.lib.clone().create(&fx.desc.id).unwrap());
    let a = h.attention.clone().expect("a built-in plugin has a count");
    let first = h.due(Look::never(), false).expect("a new instance is looked at");
    assert!(h.due(first, false).is_none(), "nothing new: left alone");
    a.raise();
    let next = h.due(first, false).expect("it asked");
    assert!(next.count > first.count);
    assert!(h.due(next, false).is_none());
    assert!(h.due(Look { at: next.at - std::time::Duration::from_millis(250), ..next }, false).is_some(), "looked at after a while anyway");
    let untracked = Hosted::new(Arc::new(Mutex::new(Tracked(fx.desc.clone(), Arc::new(Mutex::new(None))))));
    assert!(untracked.attention.is_none());
    let seen = untracked.due(Look::never(), false).unwrap();
    assert!(untracked.due(seen, false).is_some(), "no count: every tick");
}

/// A removed instance the engine still plays is destroyed on the UI thread once the engine lets go of it on its own
/// thread, never on the engine's (spec: plugins/plugin-formats.md, "Destroying instances").
#[test]
fn removed_plugins_are_destroyed_on_the_ui_thread() {
    let gone = Arc::new(Mutex::new(None));
    let desc = builtin()[0].desc.clone();
    let plugin: SharedPlugin = Arc::new(Mutex::new(Tracked(desc, gone.clone())));
    let mut pl = { let mut p = Plugins::default(); p.scale = 1.0; p.set_rate(48000); p };
    let mut host = EditorHost::default();
    pl.hosted.insert(3, Hosted::new(plugin));
    let engine = pl.instruments();
    pl.drop_key(3);
    assert_eq!(retired_count(), 1);
    sweep_retired();
    assert_eq!(retired_count(), 1, "kept while the engine holds it");
    std::thread::spawn(move || drop(engine)).join().unwrap();
    assert_eq!(*gone.lock().unwrap(), None, "not destroyed by the engine's release");
    host.idle(&mut pl, |_| None);
    assert_eq!(*gone.lock().unwrap(), Some(std::thread::current().id()));
    assert_eq!(retired_count(), 0);
}

#[cfg(windows)]
#[test]
fn retired_plugin_does_not_run_its_destructor_during_process_exit() {
    const CHILD: &str = "ML_TEST_RETIRED_PLUGIN_EXIT";
    const READY: &str = "Exiting with a retired ML Limiter";
    if std::env::var_os(CHILD).is_some() {
        let mut plugins = Plugins::builtins();
        plugins.set_rate(48_000);
        let effect = plugins.effect_index("ML Limiter").unwrap();
        plugins.create_effect(0, 0, effect, None).unwrap();
        plugins.drop_key(fx_key(0, 0));
        assert_eq!(retired_count(), 1);
        eprintln!("{READY}");
        // Model a retired instance that the UI has not been able to sweep before exit.
        std::process::exit(0);
    }

    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "--nocapture", "--test-threads=1",
            "plugins::tests::retired_plugin_does_not_run_its_destructor_during_process_exit"])
        .env(CHILD, "1")
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(log.contains(READY) && output.status.success(), "{}: {log}", output.status);
}

/// An effect whose processing faults once `FAULT` is set, as one with a bad pointer does.
struct Faulty(os_host::Descriptor, Arc<std::sync::atomic::AtomicBool>);
impl os_engine::Instrument for Faulty {
    fn note_on(&mut self, _: u32, _: u8, _: f32) {}
    fn note_off(&mut self, _: u32, _: u8) {}
    fn process(&mut self, _: u32, _: &mut [f32], _: &mut [f32]) {}
}
impl os_engine::HostedEffect for Faulty {
    fn process_fx(&mut self, _: u32, l: &mut [f32], _: &mut [f32]) {
        if self.1.load(std::sync::atomic::Ordering::Relaxed) {
            // SAFETY: deliberately not: the read faults and the crash guard catches it.
            l[0] = unsafe { std::ptr::read_volatile(8 as *const f32) };
        }
    }
}
impl os_host::Plugin for Faulty {
    fn desc(&self) -> &os_host::Descriptor {
        &self.0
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
    fn open_editor(&mut self, _: *mut c_void, _: f32) -> Result<(u32, u32), String> {
        Err(String::new())
    }
    fn editor_size(&self) -> Option<(u32, u32)> {
        None
    }
    fn close_editor(&mut self) {}
    fn save_state(&self) -> Option<Vec<u8>> {
        Some(vec![4, 5, 6])
    }
    fn load_state(&mut self, _: &[u8]) -> bool {
        true
    }
}

/// A hosted effect that crashes while the engine plays it is stopped, not the app: the user is told once, the slot
/// passes the sound through and a save keeps the state it last gave (spec: plugins/plugin-formats.md, "Crash
/// containment").
#[test]
fn a_crashed_plugin_is_stopped_and_reported_once() {
    if !os_host::guard::contained() {
        return;
    }
    let fault = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut desc = builtin_effects()[0].desc.clone();
    desc.name = "Faulty".into();
    let plugin = os_host::share(Faulty(desc, fault.clone()), Arc::new(os_host::guard::Module::default()));
    let mut pl = { let mut p = Plugins::default(); p.scale = 1.0; p.set_rate(48000); p };
    let mut host = EditorHost::default();
    let key = fx_key(1, 0);
    pl.hosted.insert(key, Hosted::new(plugin));
    assert_eq!(pl.state(key), Some(vec![4, 5, 6]));
    let (_, _, fx) = pl.effects().pop().unwrap();
    fault.store(true, std::sync::atomic::Ordering::Relaxed);
    // The engine's thread runs into the crash.
    let engine = fx.clone();
    std::thread::spawn(move || engine.lock().unwrap().process_fx(48000, &mut [0.5; 8], &mut [0.5; 8])).join().unwrap();
    let told: Vec<String> = host.idle(&mut pl, |_| None).into_iter().filter_map(|r| if let Request::Stopped(k, t) = r { Some(format!("{k}: {t}")) } else { None }).collect();
    assert_eq!(told, [format!("{key}: Faulty stopped after a memory error: its slot passes the sound through. Save your project and restart Lemon Studio to use it again")]);
    assert!(!host.idle(&mut pl, |_| None).iter().any(|r| matches!(r, Request::Stopped(..))), "told once");
    let (mut l, mut r) = ([0.5f32; 8], [0.5f32; 8]);
    fx.lock().unwrap().process_fx(48000, &mut l, &mut r);
    assert_eq!((l, r), ([0.5; 8], [0.5; 8]), "passed through");
    assert_eq!(pl.state(key), Some(vec![4, 5, 6]), "the state it last gave");
}

/// The four plugin window checks as found in FL; "Open new plugin windows floating": an instance the user adds takes the
/// check's state as its window mode, one that exists keeps its own (spec: ui/settings-choices.md "Miscellaneous:
/// naming, detached plugins and startup").
#[test]
fn new_plugins_take_the_detach_check() {
    use crate::prefs::{check, DETACHED_WITH_MAIN, DETACH_NEW, LIMIT_EDITORS, TYPING_PRIORITY_OFF};
    assert_eq!((check(&DETACH_NEW), check(&DETACHED_WITH_MAIN), check(&TYPING_PRIORITY_OFF), check(&LIMIT_EDITORS)), (false, false, false, true));
    let mut pl = { let mut p = Plugins::default(); p.effects = builtin_effects(); p.scale = 1.0; p.set_rate(48000); p };
    let mut host = EditorHost::default();
    let index = pl.effect_index(LEMON_EQ).expect("built-in EQ");
    pl.create_effect(1, 0, index, None).unwrap();
    assert!(!host.editors.get(&fx_key(1, 0)).is_some_and(|e| e.detached), "a project's instance opens docked");
    pl.added(&crate::settings_file::store(), fx_key(1, 0));
    host.idle(&mut pl, |_| None);
    assert!(!host.editors.get(&fx_key(1, 0)).is_some_and(|e| e.detached), "check off: docked");
    crate::prefs::set_check(&DETACH_NEW, true);
    pl.create_effect(1, 1, index, None).unwrap();
    pl.added(&crate::settings_file::store(), fx_key(1, 1));
    host.idle(&mut pl, |_| None);
    assert!(host.editors.get(&fx_key(1, 1)).is_some_and(|e| e.detached), "check on: detached");
    assert!(!host.editors.get(&fx_key(1, 0)).is_some_and(|e| e.detached), "an existing plugin keeps its mode");
}

/// "Limit the number of open plugin editors": with 25 open, the one opened earliest closes before another opens
/// (spec: as above).
#[test]
fn the_earliest_editor_closes_past_the_limit() {
    assert_eq!(MAX_EDITORS, 25);
    // Key 24 opened earliest.
    let open: Vec<(usize, u64)> = (0..25).map(|i| (i, 50 - i as u64)).collect();
    assert_eq!(crate::editor_host::earliest_over(open[..24].iter().copied(), MAX_EDITORS), None, "24 open: the 25th opens beside them");
    assert_eq!(crate::editor_host::earliest_over(open.iter().copied(), MAX_EDITORS), Some(24));
    assert_eq!(crate::editor_host::earliest_over(std::iter::empty(), MAX_EDITORS), None);
}

#[test]
fn ml_12_bit_fx_mixer_insert_processes_stereo_and_restores_state() {
    let mut plugins = effects_at(48_000);
    let index = plugins.effect_index(lemon_chop::sampler12::fx::NAME).unwrap();
    plugins.create_effect(1, 0, index, None).unwrap();
    let key = fx_key(1, 0);
    assert_eq!(plugins.descriptor(key).unwrap().id, lemon_chop::sampler12::fx::ID);
    let state = plugins.state(key).unwrap();
    plugins.create_effect(2, 0, index, Some(&state)).unwrap();
    assert_eq!(plugins.state(fx_key(2, 0)).unwrap(), state);
    let render = |plugins: &Plugins, key| {
        let input: Vec<_> = (0..4096).map(|i| (i as f32 * 0.21).sin() * 0.3).collect();
        let mut left = input.clone();
        let mut right = vec![0.0; input.len()];
        let mut fx = plugins.hosted[&key].plugin.lock().unwrap();
        fx.process_fx(48_000, &mut left, &mut right);
        assert!(left.iter().all(|v| v.is_finite()));
        assert!(left.iter().zip(input).any(|(out, dry)| (out - dry).abs() > 0.1));
        assert!(right.iter().all(|&v| v == 0.0));
        left
    };
    let sp = render(&plugins, key);
    assert_eq!(sp, render(&plugins, fx_key(2, 0)));
    assert!(plugins.set_param_named(key, "Engine", 1.0));
    let s950 = render(&plugins, key);
    assert!(sp.iter().zip(&s950).any(|(a, b)| (a - b).abs() > 0.1));
    let saved = plugins.state(key).unwrap();
    plugins.create_effect(3, 0, index, Some(&saved)).unwrap();
    assert_eq!(render(&plugins, fx_key(3, 0)), s950);
}

#[test]
fn ml_12_bit_picker_browser_drop_midi_and_project_reopen() {
    crate::transport::headless();
    let dir = tempfile::tempdir().unwrap();
    let sample = dir.path().join("Kit voice.wav");
    let frames: Vec<f32> = (0..24_000).flat_map(|n| {
        let v = 0.32 * (n as f32 * 220.0 * std::f32::consts::TAU / 48_000.0).sin();
        [v, v]
    }).collect();
    os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&sample).unwrap(), 48_000, &frames).unwrap();
    let mut app = crate::app::App::new(None);
    *app.state.session.project = crate::app::test_project();
    app.plugins = Plugins::builtins();
    app.plugins.set_rate(48_000);
    let name = lemon_chop::sampler12::NAME;
    let index = app.plugins.index_of(name).expect("stock instrument is available");
    let row = crate::app::add_plugin_channel(&mut app.state.project, name);
    app.plugins.create(row, index).unwrap();
    app.state.hosted_rows.push(row);
    assert!(crate::project_plugins::is_wrapped(&app.plugins.descriptor(row).unwrap()));
    assert!(app.editors.browser_sample_to_plugin(&mut app.state.session.plugins, row, sample.to_str().unwrap()));
    let state = app.plugins.state(row).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&state[8..]).unwrap();
    let doc: serde_json::Value = serde_json::from_str(json["fields"]["ml-12-bit-document"].as_str().unwrap()).unwrap();
    assert_eq!(doc["media"]["drums"][0].as_str(), sample.to_str());
    let strike = |p: &Plugins, key| {
        let mut host = p.hosted[&row].plugin.lock().unwrap();
        host.note_on(0, key, 1.0);
        let (mut left, mut right) = (vec![0.0; 8192], vec![0.0; 8192]);
        host.process(48_000, &mut left, &mut right);
        assert_eq!(left, right);
        assert!(left.iter().all(|v| v.is_finite()));
        left.iter().fold(0.0_f32, |p, v| p.max(v.abs()))
    };
    assert!(strike(&app.plugins, 44) < 0.0001);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while strike(&app.plugins, 36) <= 0.025 {
        assert!(std::time::Instant::now() < deadline, "imported pad must become playable");
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    let mut doc = doc;
    doc["pads"][0][0]["use_s950"] = serde_json::json!(true);
    doc["pads"][0][0]["s950"] = serde_json::json!(40);
    doc["pads"][0][1]["use_s950"] = serde_json::json!(true);
    doc["pads"][0][1]["s950"] = serde_json::json!(87);
    for path in doc["media"]["drums"].as_array_mut().unwrap() {
        *path = serde_json::json!(sample);
    }
    doc["pads"][0][31]["attack"] = serde_json::json!(0.025);
    doc["names"][0][31] = serde_json::json!("Last drum");
    app.state.project.channels[row].misc.split_outputs = true;
    let mut patch = json;
    patch["fields"]["ml-12-bit-document"] = serde_json::json!(doc.to_string());
    let payload = serde_json::to_vec(&patch).unwrap();
    let mut saved = (payload.len() as u64).to_le_bytes().to_vec();
    saved.extend(&payload);
    assert!(app.plugins.hosted[&row].plugin.lock().unwrap().load_state(&saved));
    let path = dir.path().join("ML 12 Bit.lmn");
    app.save_to(path.clone());
    let mut reopened = crate::app::App::new(None);
    reopened.plugins.available = builtin();
    reopened.plugins.set_rate(48_000);
    reopened.open(path);
    reopened.sync_wrapped();
    assert_eq!(reopened.plugins.descriptor(row).unwrap().id, lemon_chop::sampler12::ID);
    let state = reopened.plugins.state(row).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&state[8..]).unwrap();
    let restored: serde_json::Value = serde_json::from_str(json["fields"]["ml-12-bit-document"].as_str().unwrap()).unwrap();
    assert_eq!(restored, doc);
    assert!(strike(&reopened.plugins, 36) > 0.025);
    assert!(reopened.state.project.channels[row].misc.split_outputs);
    let mut plugin = reopened.plugins.hosted[&row].plugin.lock().unwrap();
    plugin.set_split_outputs(true);
    assert_eq!(plugin.extra_outputs(), 32);
    let (mut l, mut r) = (vec![0.0; 8192], vec![0.0; 8192]);
    for pad in 0..32 {
        plugin.reset();
        plugin.note_on(0, 36 + pad as u8, 1.0);
        plugin.process(48_000, &mut l, &mut r);
        assert!(l.iter().chain(&r).all(|x| x.abs() < 1e-6));
        for output in 0..32 {
            assert!(plugin.extra_output(output, &mut l, &mut r));
            if output == pad {
                assert!(l.iter().any(|x| x.abs() > 0.025), "pad {} has a dedicated bus", pad + 1);
            } else {
                assert!(l.iter().all(|x| x.abs() < 1e-6), "pad {} leaked into bus {}", pad + 1, output + 1);
            }
        }
    }
    plugin.set_split_outputs(false);
    assert_eq!(plugin.extra_outputs(), 0);
    plugin.note_on(0, 67, 1.0);
    plugin.process(48_000, &mut l, &mut r);
    assert!(l.iter().any(|x| x.abs() > 0.025), "pad 32 folds into the main output");
    drop(plugin);

    let mut s950 = restored.clone();
    s950["engine"] = serde_json::json!("S950");
    for field in ["mode", "media", "pads", "selected", "names", "instrument", "bpm", "beats"] {
        s950["other"][field] = restored[field].clone();
    }
    s950["media"]["drums"][0] = serde_json::json!(sample);
    s950["pads"][0][0]["use_s950"] = serde_json::json!(false);
    let mut alternate = json;
    alternate["fields"]["ml-12-bit-document"] = serde_json::json!(s950.to_string());
    let payload = serde_json::to_vec(&alternate).unwrap();
    let mut state = (payload.len() as u64).to_le_bytes().to_vec();
    state.extend(payload);
    let mut plugin = Plugins::builtins();
    plugin.set_rate(48_000);
    plugin.create_with(row, index, Some(&state)).unwrap();
    assert!(strike(&plugin, 36) > 0.025, "S950 engine is playable immediately after host restore");
    let saved = plugin.state(row).unwrap();
    let document: serde_json::Value = serde_json::from_slice(&saved[8..]).unwrap();
    let document: serde_json::Value =
        serde_json::from_str(document["fields"]["ml-12-bit-document"].as_str().unwrap()).unwrap();
    assert_eq!(document, s950);

    for engine in ["Sp1200", "S950"] {
        let mut instrument = s950.clone();
        instrument["engine"] = serde_json::json!(engine);
        instrument["mode"] = serde_json::json!("Instrument");
        instrument["instrument"]["root"] = serde_json::json!(62);
        instrument["media"]["instrument_path"] = serde_json::json!("");
        let mut alternate: serde_json::Value = serde_json::from_slice(&saved[8..]).unwrap();
        alternate["fields"]["ml-12-bit-document"] = serde_json::json!(instrument.to_string());
        let payload = serde_json::to_vec(&alternate).unwrap();
        let mut state = (payload.len() as u64).to_le_bytes().to_vec();
        state.extend(payload);
        let mut host = Plugins::builtins();
        host.set_rate(48_000);
        host.create_with(row, index, Some(&state)).unwrap();
        assert!(EditorHost::default().browser_sample_to_plugin(&mut host, row, sample.to_str().unwrap()));
        let saved = host.state(row).unwrap();
        let state_json: serde_json::Value = serde_json::from_slice(&saved[8..]).unwrap();
        let choice: serde_json::Value = serde_json::from_str(state_json["fields"]["ml-12-bit-document"].as_str().unwrap()).unwrap();
        assert_eq!(choice["mode"], "Instrument");
        assert_eq!(choice["media"]["instrument_path"].as_str(), sample.to_str());
        host.create_with(row, index, Some(&saved)).unwrap();

        let mut h = host.hosted[&row].plugin.lock().unwrap();
        let (mut l, mut r) = (vec![0.0; 4096], vec![0.0; 4096]);
        h.note_on(0, 37, 1.0);
        h.process(48_000, &mut l, &mut r);
        assert!(l.iter().all(|v| v.abs() < 1e-6));
        for (note, hz) in [(38, 55.0), (62, 220.0), (86, 880.0)] {
            h.reset();
            h.note_on(0, note, 1.0);
            h.process(48_000, &mut l, &mut r);
            let rising: Vec<_> = l.windows(2).enumerate().skip(650)
                .filter(|(_, s)| s[0] <= 0.0 && s[1] > 0.0).map(|(i, _)| i).collect();
            assert!(rising.len() >= 3, "{engine} MIDI {note}");
            let measured = (rising.len() - 1) as f32 * 48_000.0 / (rising.last().unwrap() - rising[0]) as f32;
            assert!((measured - hz).abs() < hz * 0.035, "{engine} MIDI {note}: {measured} Hz != {hz}");
        }
    }
}

#[test]
fn lemon_chop_builtin_state_roundtrip_and_audio() {
    use lemon_chop::params::{Document,Cue};
    let file=std::env::temp_dir().join(format!("lemon-chop-host-{}.wav",std::process::id()));
    let mut bytes=Vec::new();os_engine::wav::write_f32_stereo_header(&mut bytes,48000,48000).unwrap();
    for i in 0..48000 {let v=(std::f32::consts::TAU*220.*i as f32/48000.).sin()*0.2;bytes.extend_from_slice(&v.to_le_bytes());bytes.extend_from_slice(&v.to_le_bytes());}std::fs::write(&file,bytes).unwrap();
    let mut p=Plugins::builtins();p.set_rate(48000);let index=p.index_of("ML Chop").expect("instrument offered");p.create(0,index).unwrap();
    let state=p.state(0).unwrap();let mut json:serde_json::Value=serde_json::from_slice(&state[8..]).unwrap();
    let mut doc=Document{path:file.to_string_lossy().into_owned(),..Default::default()};doc.cues[0]=Cue{start:0.,end:0.25,enabled:true,name:"Test cue".into(),..Default::default()};
    json["fields"]["chop-document"]=serde_json::json!(serde_json::to_string(&doc).unwrap());
    let payload=serde_json::to_vec(&json).unwrap();let mut state=(payload.len() as u64).to_le_bytes().to_vec();state.extend(payload);p.create_with(0,index,Some(&state)).unwrap();
    assert!(crate::project_plugins::is_wrapped(&p.descriptor(0).unwrap()));
    let inst=p.hosted[&0].plugin.clone();let deadline=std::time::Instant::now()+std::time::Duration::from_secs(5);let mut peak=0f32;
    while std::time::Instant::now()<deadline {std::thread::sleep(std::time::Duration::from_millis(40));let mut i=inst.lock().unwrap();i.note_on(0,36,1.);let(mut l,mut r)=(vec![0.;512],vec![0.;512]);i.process(48000,&mut l,&mut r);peak=l.iter().fold(peak,|a,b|a.max(b.abs()));if peak>0.01{break;}}
    assert!(peak>0.01,"MIDI pad reaches host audio");let saved=p.state(0).unwrap();let json:serde_json::Value=serde_json::from_slice(&saved[8..]).unwrap();let restored:Document=serde_json::from_str(json["fields"]["chop-document"].as_str().unwrap()).unwrap();assert_eq!(restored,doc);
    let mut project=crate::app::test_project();project.channels[0].kind=os_model::ChannelKind::Plugin;crate::project_plugins::store_hosted(&mut project,&p).unwrap();assert!(crate::project_plugins::wrapped_channel(&project.channels[0]).is_some());
    let project_file=file.with_extension("flp");let mut app=crate::app::App::new(None);*app.state.session.project = project;app.state.file=None;app.state.path=None;app.plugins=p;app.state.hosted_rows.push(0);app.save_to(project_file.clone());
    let mut reopened=crate::app::App::new(None);reopened.plugins.available=builtin();reopened.open(project_file.clone());reopened.sync_wrapped();assert!(reopened.plugins.hosted.contains_key(&0),"Chop reopens from the saved project");
    let state=reopened.plugins.state(0).unwrap();let restored:serde_json::Value=serde_json::from_slice(&state[8..]).unwrap();let restored:Document=serde_json::from_str(restored["fields"]["chop-document"].as_str().unwrap()).unwrap();assert_eq!(restored,doc);
    // The linked instrument sends a pad exclusively to the requested auxiliary bus.
    let mut routed:serde_json::Value=serde_json::from_slice(&saved[8..]).unwrap();
    routed["params"]["pad1_output"]=serde_json::json!({"f32":1.0});
    let payload=serde_json::to_vec(&routed).unwrap();let mut state=(payload.len() as u64).to_le_bytes().to_vec();state.extend(payload);
    let mut routed=Plugins::builtins();routed.set_rate(48000);routed.create_with(0,index,Some(&state)).unwrap();
    let i=routed.hosted[&0].plugin.clone();let mut i=i.lock().unwrap();
    assert_eq!(i.extra_outputs(),15);i.note_on(0,36,1.);
    let(mut l,mut r)=(vec![0.;8192],vec![0.;8192]);i.process(48000,&mut l,&mut r);
    assert!(l.iter().chain(&r).all(|v|v.abs()<1e-6),"aux pad must not double into main");
    assert!(i.extra_output(0,&mut l,&mut r));
    assert!(l.iter().any(|v|v.abs()>0.01),"aux bus contains real pad audio");
    assert!(i.extra_output(1,&mut l,&mut r));assert!(l.iter().all(|v|v.abs()<1e-6));
    let _=std::fs::remove_file(project_file);let _=std::fs::remove_file(file);
}

#[test]
fn chop_browser_and_frame_drops_load_audio_without_sampler_channel() {
    use lemon_chop::params::Document;
    let dir=std::env::temp_dir().join(format!("lemon-chop-drop-{}",std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file=dir.join("sample ü space.wav");
    let second=dir.join("second.wav");
    let mut wav=Vec::new();os_engine::wav::write_f32_stereo_header(&mut wav,48000,4800).unwrap();
    for i in 0..4800 {let v=(std::f32::consts::TAU*220.*i as f32/48000.).sin()*0.2;wav.extend_from_slice(&v.to_le_bytes());wav.extend_from_slice(&v.to_le_bytes());}
    std::fs::write(&file,&wav).unwrap();std::fs::write(&second,&wav).unwrap();
    let mut app=crate::app::App::new(None);
    app.plugins=Plugins::builtins();
    let row=crate::app::add_plugin_channel(&mut app.state.project,"ML Chop");
    let chop=app.plugins.index_of("ML Chop").unwrap();
    app.plugins.create(row,chop).unwrap();
    app.state.hosted_rows.push(row);
    assert!(!app.state.project.channels[row].kind.is_sampler());
    // The browser handler uses this exact entry point; no native window or mouse access needed.
    #[cfg(any(windows,target_os="macos"))]
    assert!(app.editors.drop_file(&mut app.state.session.plugins, row, 0, 0, file.to_str().unwrap(), false));
    #[cfg(not(any(windows,target_os="macos")))]
    app.file_on_plugin_window(row,file.clone());
    assert_eq!(app.plugins.sampler_path(row).as_deref(),file.to_str());
    // Explorer/OLE arrives at the MAIN window, not the plugin frame. The
    // native target resolver supplies Chop even when the rack lies underneath.
    let channels = app.state.project.channels.len();
    let clips = app.state.project.arrangements.clone();
    app.mouse = (250., 200.);
    app.drop_file_at_plugin(second.clone(), Some(row));
    assert_eq!(app.state.project.channels.len(), channels, "no extra rack sampler");
    assert_eq!(app.state.project.arrangements, clips, "no playlist import underneath");
    assert_eq!(app.plugins.sampler_path(row).as_deref(), second.to_str());
    // Direct frame drops still work, including a repeated source.
    app.file_on_plugin_window(row,second.clone());
    app.file_on_plugin_window(row,second.clone());
    assert_eq!(app.plugins.sampler_path(row).as_deref(),second.to_str());
    let state=app.plugins.state(row).unwrap();let state:serde_json::Value=serde_json::from_slice(&state[8..]).unwrap();
    let doc:Document=serde_json::from_str(state["fields"]["chop-document"].as_str().unwrap()).unwrap();
    assert_eq!(doc.path,second.to_string_lossy());assert!(doc.cues.iter().all(|c|!c.enabled));assert!(doc.stems.iter().all(String::is_empty));
    // Imported files start without pads. Map a cue before playing a MIDI pad.
    let mut mapped = doc;
    mapped.cues[0] = lemon_chop::params::Cue {
        start: 0., end: 0.08, enabled: true, ..Default::default()
    };
    let mut state = state;
    state["fields"]["chop-document"] = serde_json::json!(serde_json::to_string(&mapped).unwrap());
    let payload = serde_json::to_vec(&state).unwrap();
    let mut bytes = (payload.len() as u64).to_le_bytes().to_vec();
    bytes.extend(payload);
    let chop = app.plugins.index_of("ML Chop").unwrap();
    app.plugins.create_with(row, chop, Some(&bytes)).unwrap();
    let instrument=app.plugins.hosted[&row].plugin.clone();let until=std::time::Instant::now()+std::time::Duration::from_secs(5);let mut peak=0f32;
    while std::time::Instant::now()<until {std::thread::sleep(std::time::Duration::from_millis(40));let mut i=instrument.lock().unwrap();i.note_on(0,36,1.);let(mut l,mut r)=([0.;512],[0.;512]);i.process(48000,&mut l,&mut r);peak=l.iter().fold(peak,|a,b|a.max(b.abs()));if peak>0.01{break;}}
    assert!(peak>0.01,"dropped source is decoded and audible, not just saved as a path");
    app.plugins.clear();drop(instrument);let _=std::fs::remove_file(file);let _=std::fs::remove_file(second);let _=std::fs::remove_dir(dir);
}

#[test]
fn audio_pass_sampler_formant_is_preserved_in_native_projects() {
    let mut project = crate::app::test_project();
    let channel = &mut project.channels[0];
    let target = -450;
    channel.sound.stretch[3] = os_model::stretch_mode::STRETCH_PRO as u32;
    channel.sound.stretch_formant = target;
    let state = super::sampler_state(channel);
    channel.sound.stretch_formant = 0;
    super::store_sampler(channel, &state);
    assert_eq!(channel.sound.stretch_formant, target);
    let file = os_flp::project::create(&project).unwrap();
    let reopened = os_flp::project::load(&file).unwrap();
    assert_eq!(reopened.channels[0].sound.stretch_formant, target);

    use lemon_sampler::dsp::{Block, Engine};
    let rate = 48_000;
    let signal: Vec<f32> = (0..rate / 2).map(|i| {
        let time = i as f32 / rate as f32;
        (1..=28).map(|harmonic| {
            let hz = harmonic as f32 * 120.;
            let envelope = (-((hz - 1500.) / 400.).powi(2)).exp();
            (time * hz * std::f32::consts::TAU).sin() * envelope * 0.024
        }).sum()
    }).collect();
    let sample = std::sync::Arc::new(os_engine::Sample { rate, left: signal.clone(), right: signal });
    let render = |formant| {
        let mut engine = Engine::new(rate as f32);
        engine.sample = Some(sample.clone());
        let settings = Block { realtime: true, ts_ratio: 1.15, formant, ..Default::default() };
        engine.note_on(60, 0.8, &settings);
        let mut left = vec![0.; rate as usize / 2];
        let mut right = left.clone();
        for (l, r) in left.chunks_mut(480).zip(right.chunks_mut(480)) {
            engine.render(l, r, &settings);
        }
        left
    };
    let plain = render(0);
    let shifted = render(target);
    assert!(shifted.iter().all(|sample| sample.is_finite()));
    let distance = plain.iter().zip(&shifted).map(|(a, b)| (a - b).abs()).sum::<f32>() / plain.len() as f32;
    assert!(distance > 0.0005, "a different formant changes the output, measured difference {distance}");
}

#[test]
fn ml_ott_is_stock_and_in_dynamics() {
    let available = builtin_effects();
    let plugin = available.iter().find(|p| p.desc.id == ml_utility_core::ott::ID).expect("linked effect");
    assert_eq!(plugin.desc.name, ml_utility_core::ott::NAME);
    assert!(crate::project_plugins::is_builtin(&plugin.desc));
    let groups: std::collections::BTreeMap<String, Vec<String>> =
        serde_json::from_str(include_str!("../../assets/native-effects-groups.json")).unwrap();
    assert!(groups["Dynamics"].iter().any(|name| name == ml_utility_core::ott::NAME));
}

/// A JSON string literal of `s` (as the session writes plugin fields).
fn json_text(s: &str) -> String {
    serde_json::to_string(s).unwrap()
}
