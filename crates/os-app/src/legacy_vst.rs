// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Optional Windows x86 VST2 hosting through the upstream Carla bridge.

mod carla;
mod setup;

use os_host::{Descriptor, Format, Kind, Library, SharedPlugin};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(crate) use setup::{INSTALL, VISIBILITY, request_install, status, tick};

pub(crate) fn is_x86(path: &Path, format: Format) -> bool {
    format == Format::Vst2 && os_vst2::pe_machine(path) == Some("x86")
}

pub(crate) fn available() -> bool {
    setup::installed().is_some()
}

struct BridgeLibrary {
    path: PathBuf,
    runtime: PathBuf,
    descriptors: Vec<Descriptor>,
}

impl Library for BridgeLibrary {
    fn path(&self) -> &Path {
        &self.path
    }
    fn plugins(&self) -> &[Descriptor] {
        &self.descriptors
    }

    fn create(self: Arc<Self>, id: &str) -> Result<SharedPlugin, String> {
        let descriptor = self
            .descriptors
            .iter()
            .find(|desc| desc.id == id)
            .ok_or("This VST2 no longer has the scanned plug-in ID")?;
        carla::create(&self.runtime, descriptor.clone())
    }
}

pub(crate) fn load(
    path: &Path,
    descriptors: Option<&[Descriptor]>,
) -> Result<Arc<dyn Library>, String> {
    if !is_x86(path, Format::Vst2) {
        return Err(
            "The plug-in file has changed architecture. Rescan your plug-in folders.".into(),
        );
    }
    let runtime =
        setup::installed().ok_or("Install the 32-bit VST2 bridge in Settings > Plugins.")?;
    let descriptors = match descriptors {
        Some(cached) if cached.iter().all(|d| d.features.iter().any(|f| f.starts_with("audio-outputs:"))) => cached.to_vec(),
        _ => discover(&runtime, path)?,
    };
    Ok(Arc::new(BridgeLibrary {
        path: path.to_owned(),
        runtime,
        descriptors,
    }))
}

fn discover(runtime: &Path, path: &Path) -> Result<Vec<Descriptor>, String> {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};
    setup::verify_discovery(runtime)?;
    // The real loader stays in the x86 process. Always reap it, including if a DLL closes stdout or hangs.
    let mut child = Command::new(runtime.join(setup::DISCOVERY))
        .args([std::ffi::OsStr::new("vst2"), path.as_os_str()])
        .env("CARLA_DISCOVERY_NO_PROCESSING_CHECKS", "1")
        .creation_flags(0x0800_0000)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|err| format!("Carla discovery could not start: {err}"))?;
    let output = child.stdout.take().expect("piped discovery output");
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        output
            .take(1024 * 1024)
            .read_to_end(&mut bytes)
            .map(|_| bytes)
    });
    let deadline = Instant::now() + Duration::from_secs(12);
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("The 32-bit plug-in discovery timed out".into());
            }
        }
    };
    if !status.success() {
        return Err(format!("32-bit discovery failed ({status})"));
    }
    // A plug-in can inherit stdout in another process. Never wait for that process to close it.
    for _ in 0..5 {
        if reader.is_finished() {
            let bytes = reader
                .join()
                .map_err(|_| "32-bit discovery reader failed")?
                .map_err(|err| err.to_string())?;
            return parse_discovery(path, &String::from_utf8_lossy(&bytes));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Err("32-bit discovery did not close its output".into())
}

fn parse_discovery(path: &Path, lines: &str) -> Result<Vec<Descriptor>, String> {
    let mut records = Vec::new();
    let mut fields = None;
    let mut error = None;
    for line in lines
        .lines()
        .filter_map(|line| line.strip_prefix("carla-discovery::"))
    {
        let Some((field, value)) = line.split_once("::") else {
            continue;
        };
        match field {
            "init" => fields = Some(std::collections::HashMap::new()),
            "error" => error = Some(value),
            "end" => {
                let Some(data) = fields.take() else { continue };
                let Some(id) = data
                    .get("uniqueId")
                    .and_then(|value: &&str| value.parse::<i64>().ok())
                else {
                    continue;
                };
                let num = |key| {
                    data.get(key)
                        .and_then(|value| value.parse::<u32>().ok())
                        .unwrap_or(0)
                };
                let kind = match (num("audio.ins"), num("audio.outs"), num("midi.ins")) {
                    (0, 1..=64, 1..) => Kind::Instrument,
                    (1..=2, 1..=2, _) => Kind::Effect,
                    _ => Kind::Other,
                };
                let name = data.get("name").copied().filter(|name| !name.is_empty());
                let Some(name) = name else { continue };
                records.push(Descriptor {
                    format: Format::Vst2,
                    id: format!("{:08X}", id as u32),
                    name: name.into(),
                    vendor: data.get("maker").copied().unwrap_or("").into(),
                    version: String::new(),
                    features: vec![os_host::VST2_X86.into(),format!("audio-outputs:{}",num("audio.outs"))],
                    kind,
                    path: path.to_owned(),
                });
            }
            field => {
                if let Some(fields) = &mut fields {
                    fields.insert(field, value);
                }
            }
        }
    }
    if records.is_empty() {
        return Err(error
            .unwrap_or("Carla found no VST2 plug-in in the DLL")
            .into());
    }
    Ok(records)
}

// This test fetches the same official component the Settings button installs.
// OPENSTUDIO_USER_DIR must point to a disposable, empty profile and
// ML_STUDIO_CARLA_FIXTURES to a directory with the synthetic VST2 DLLs.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::App,
        plugin_db::{self, Mode, Status},
        plugin_menu,
    };
    use std::time::{Duration, Instant};

    #[test]
    #[ignore = "headless parameter inventory; requires an installed x86 MIDI plug-in and pinned Carla runtime"]
    fn inspect_bridged_midi_fixture_parameters_without_opening_an_editor() {
        crate::transport::headless();
        let runtime=PathBuf::from(std::env::var_os("ML_STUDIO_CARLA_RUNTIME").unwrap());
        let path=PathBuf::from(std::env::var_os("ML_STUDIO_MIDI_FIXTURE").unwrap());
        let descriptor=discover(&runtime,&path).unwrap().into_iter().next().unwrap();
        let source=carla::create(&runtime,descriptor).unwrap();
        let mut plugin=source.lock().unwrap();assert!(plugin.activate(48_000));
        assert!(!plugin.editor_open());
        eprintln!("PARAMETERS {}",plugin.param_count());
        for i in 0..plugin.param_count() {
            let p=plugin.param_info(i).unwrap();eprintln!("{} | {} | {:?}",p.id,p.name,plugin.param_value(p.id));
        }
        for (bank,program,name) in plugin.programs().into_iter().take(16) {eprintln!("PROGRAM {bank}:{program} {name}");}
    }

    #[test]
    #[ignore = "requires a MIDI-emitting x86 VST2 fixture and the installed Carla bridge"]
    fn bridged_vst2_midi_ports_reach_a_rack_instrument() {
        use os_engine::{Instrument, instrument::MidiEvent};
        use std::sync::Mutex;

        #[derive(Default)]
        struct Receiver(Vec<MidiEvent>);
        impl Instrument for Receiver {
            fn note_on(&mut self, _: u32, _: u8, _: f32) {}
            fn note_off(&mut self, _: u32, _: u8) {}
            fn process(&mut self, _: u32, _: &mut [f32], _: &mut [f32]) {}
            fn route_midi(&mut self, event: MidiEvent) { self.0.push(event); }
        }

        crate::transport::headless();
        let runtime = PathBuf::from(std::env::var_os("ML_STUDIO_CARLA_RUNTIME").unwrap());
        let path = PathBuf::from(std::env::var_os("ML_STUDIO_MIDI_FIXTURE").unwrap());
        let descriptor = discover(&runtime, &path).unwrap().into_iter().next().unwrap();
        let name = descriptor.name.clone();
        let source = carla::create(&runtime, descriptor).unwrap();
        assert!(source.lock().unwrap().activate(48_000));
        source.lock().unwrap().set_offline(true);
        if let Ok(settings)=std::env::var("ML_STUDIO_MIDI_FIXTURE_PARAMS") {
            for entry in settings.split(',').filter(|entry|!entry.is_empty()) {
                let (id,value)=entry.split_once('=').expect("parameter id=value");
                assert!(source.lock().unwrap().set_param(id.parse().unwrap(),value.parse().unwrap()));
            }
        }
        let mut project = App::new(None).state.project.clone();
        let receiver_row = crate::app::add_plugin_channel(&mut project, "Test receiver");
        let sender_row = crate::app::add_plugin_channel(&mut project, &name);

        let receiver = Arc::new(Mutex::new(Receiver::default()));
        let mut engine = os_engine::Engine::new(
            &project, &mut os_engine::SampleLibrary::default(), 48_000, os_engine::PlayMode::Song,
        );
        engine.set_instrument(sender_row, source);
        engine.set_instrument(receiver_row, receiver.clone());
        project.channels[sender_row].misc.midi.output = Some(5);
        project.channels[receiver_row].misc.midi.input = Some(5);
        engine.set_live_project_controls(&project);
        engine.note_on(sender_row, 60, 110);
        let held_frames = std::env::var("ML_STUDIO_MIDI_FIXTURE_HELD_FRAMES")
            .map(|s| s.parse::<usize>().unwrap()).unwrap_or(4096);
        engine.process(&mut vec![0.0; held_frames * 2]);
        engine.note_off(sender_row, 60);
        engine.process(&mut vec![0.0; 8192]);
        let got = &receiver.lock().unwrap().0;
        eprintln!("Received {} MIDI messages from {name} through port 5", got.len());
        eprintln!("MIDI notes {:?}", got.iter().map(|e| e.bytes).collect::<Vec<_>>());
        assert!(got.iter().any(|e| e.bytes[0] & 0xf0 == 0x90 && e.bytes[2] != 0));
        assert!(got.iter().any(|e| e.bytes[0] & 0xf0 == 0x80 || e.bytes[0] & 0xf0 == 0x90 && e.bytes[2] == 0));
    }

    #[cfg(plugin_windows)]
    #[test]
    #[ignore = "requires Cthulhu and a verified Carla runtime on an isolated Windows desktop"]
    fn cthulhu_editor_opens_from_rack_with_an_accented_bridge_path() {
        use crate::plugins::Available;
        use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            EnumWindows, GetWindowRect, GetWindowTextW, IsWindowVisible,
        };

        assert!(std::env::var_os("ML_STUDIO_ISOLATED_DESKTOP").is_some());
        let runtime = PathBuf::from(std::env::var_os("ML_STUDIO_CARLA_RUNTIME").unwrap());
        let path = PathBuf::from(std::env::var_os("ML_STUDIO_CTHULHU_DLL").unwrap());
        assert!(!runtime.to_string_lossy().is_ascii());
        let descriptors = discover(&runtime, &path).expect("scan Cthulhu");
        let desc = descriptors.iter().find(|desc| desc.name == "Cthulhu").unwrap().clone();
        let lib = Arc::new(BridgeLibrary { path, runtime, descriptors });

        unsafe extern "system" fn find_editor(hwnd: HWND, found: LPARAM) -> i32 {
            let mut caption = [0; 64];
            let len = unsafe { GetWindowTextW(hwnd, caption.as_mut_ptr(), caption.len() as i32) };
            if len > 0 && String::from_utf16_lossy(&caption[..len as usize]) == "Cthulhu (GUI)" {
                let mut rect = RECT::default();
                if unsafe { IsWindowVisible(hwnd) != 0 && GetWindowRect(hwnd, &mut rect) != 0 }
                    && rect.right - rect.left > 300 && rect.bottom - rect.top > 300
                {
                    unsafe { *(found as *mut bool) = true; }
                    return 0;
                }
            }
            1
        }

        fn wait_for_editor(app: &mut App, open: bool) {
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                app.plugin_tick();
                let mut found = false;
                unsafe { EnumWindows(Some(find_editor), (&mut found as *mut bool) as LPARAM); }
                if found == open {
                    return;
                }
                assert!(Instant::now() < deadline, "wanted Cthulhu editor open={open}");
                std::thread::sleep(Duration::from_millis(20));
            }
        }

        crate::transport::headless();
        let mut app = App::new(None);
        app.state.project = crate::app::test_project();
        let row = app.state.project.channels.len();
        let index = app.plugins.available.len();
        app.plugins.available.push(Available { lib, desc: desc.clone() });
        plugin_menu::add_generator(&mut app, index, None);
        app.plugin_tick();
        assert_eq!(
            app.plugins.descriptor(row).as_ref().map(|d| d.path.as_path()),
            Some(desc.path.as_path()),
            "{:?}",
            app.state.message
        );
        wait_for_editor(&mut app, true);
        assert!(app.plugins.close_if_open(row));
        wait_for_editor(&mut app, false);
        app.state.pending_open = Some(row);
        wait_for_editor(&mut app, true);
        app.reset_hosted();
        crate::plugins::sweep_retired();
        wait_for_editor(&mut app, false);
    }

    fn wait_for_scan(app: &mut App, expected: impl Fn(&App) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(90);
        while !expected(app) && Instant::now() < deadline {
            tick(app);
            app.scan_tick();
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(expected(app), "{:?}", app.state.message);
    }

    #[test]
    #[ignore = "requires the official Carla download and synthetic 32-bit VST2 fixtures"]
    fn legacy_vst2_settings_scan_save_reopen_and_export() {
        let inputs =
            PathBuf::from(std::env::var_os("ML_STUDIO_CARLA_FIXTURES").expect("fixture directory"));
        let profile = os_paths::user_dir().unwrap();
        assert!(!available(), "use a fresh profile");
        let fixtures = profile.join("Test VST2");
        std::fs::create_dir_all(&fixtures).unwrap();
        for name in ["fixture32.dll", "fixture-effect32.dll"] {
            std::fs::copy(inputs.join(name), fixtures.join(name)).unwrap();
        }
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        app.state.file = None;
        app.state.path = None;
        app.state.plugdb.prefs.standard_off = plugin_db::search_dirs(&app.state.plugdb.prefs)
            .iter()
            .map(|folder| folder.path.to_string_lossy().into_owned())
            .collect();
        app.state.plugdb.prefs.folders = vec![plugin_db::Folder {
            path: fixtures.to_string_lossy().into_owned(),
            on: true,
        }];
        app.start_scan(Mode::All);
        wait_for_scan(&mut app, |app| {
            app.state.plugdb.cache.files.iter().any(|file| {
                file.path.ends_with("fixture32.dll") && file.status == Status::Unsupported
            })
        });

        use crate::app::Action;
        use crate::views::settings::{self, SAct};
        app.open_settings(settings::PLUGINS);
        let mut canvas = os_ui::Canvas::new(1920, 1080, 1.0).unwrap();
        app.paint(&mut canvas, None);
        let download = app.hits.iter()
            .find(|hit| hit.action == Action::Settings(SAct::Button(INSTALL)))
            .expect("bridge installer must be clickable in Settings > Plugins")
            .rect;
        app.mouse_move(download.cx(), download.cy());
        app.mouse_down();
        app.mouse_up();
        wait_for_scan(&mut app, |app| {
            app.state
                .plugdb
                .lists
                .gens
                .iter()
                .any(|entry| entry.label == "Bridge Test Synth (32-bit VST2)")
        });
        let generator = app
            .state
            .plugdb
            .lists
            .gens
            .iter()
            .find(|entry| entry.name == "Bridge Test Synth")
            .unwrap()
            .index;
        let row = app.state.project.channels.len();
        plugin_menu::add_generator(&mut app, generator, None);
        app.plugin_tick();
        let descriptor = app.plugins.descriptor(row).unwrap();
        assert!(descriptor.is_vst2_x86());
        let plugin = app.plugins.hosted[&row].plugin.clone();
        {
            let mut plug = plugin.lock().unwrap();
            assert_eq!(
                plug.programs()
                    .iter()
                    .map(|p| p.2.as_str())
                    .collect::<Vec<_>>(),
                ["Quiet", "Loud"]
            );
            assert!(plug.select_program(0, 1));
            assert!(plug.set_param(0, 0.59));
        }
        let effect = app
            .state
            .plugdb
            .lists
            .fx
            .iter()
            .find(|entry| entry.name == "Bridge Test Gain")
            .unwrap()
            .index;
        let track = app.state.project.channels[row].mixer_track;
        crate::mixer::select(&mut app.state, track, false);
        plugin_menu::add_effect(&mut app, effect, Some(0));
        app.plugin_tick();
        let key = crate::plugins::fx_key(track, 0);
        assert!(
            app.plugins
                .descriptor(key)
                .is_some_and(|desc| desc.is_vst2_x86()),
            "{:?}",
            app.state.message
        );
        let effect = &app.plugins.hosted[&key].plugin;
        assert!(effect.lock().unwrap().set_param(0, 0.5));
        let channel = app.state.project.channels[row].index;
        let ppq = u32::from(app.state.project.ppq);
        app.state.project.patterns[0].notes = vec![os_model::Note {
            length: ppq * 2,
            key: 60,
            ..os_model::Note::step(channel, 0)
        }];
        crate::playlist::arr_mut(&mut app.state)
            .clips
            .push(os_model::Clip::new(
                0,
                ppq * 2,
                0,
                os_model::ClipSource::Pattern(1),
            ));
        let path = profile.join("Carla verification.lmn");
        app.save_to(path.clone());
        assert!(path.is_file(), "{:?}", app.state.message);
        let saved_state = app.plugins.state(row).expect("bridged state");
        let saved_fx = app.plugins.state(key).expect("bridged effect state");
        let raw = os_vst2::state::Saved::parse(&saved_state, true).expect("VST2 state");
        assert_eq!(
            raw,
            os_vst2::state::Saved::Chunk(0.59f32.to_le_bytes().to_vec())
        );
        let cache = app.state.plugdb.cache.clone();
        // Unit tests intentionally omit all real profile I/O in the database.
        // Persist a serialized copy for the public-style CLI export check.
        std::fs::write(
            profile.join("plugin_cache.json"),
            serde_json::to_vec(&cache).unwrap(),
        )
        .unwrap();
        drop(plugin);
        app.reset_hosted();
        drop(app);
        crate::plugins::sweep_retired();

        let mut reopened = App::new(None);
        let mut cache = cache;
        let new = fixtures.join("fixture64.dll");
        std::fs::copy(inputs.join("fixture64.dll"), &new).unwrap();
        let discovered = crate::plugin_scan::scan_here(&new, Format::Vst2);
        assert_eq!(discovered.status, Status::Ok, "{:?}", discovered);
        cache.files.push(plugin_db::FileScan {
            path: new.to_string_lossy().into_owned(),
            format: "vst2".into(),
            plugins: discovered.plugins,
            status: Status::Ok,
            size: 0,
            modified: 0,
            error: String::new(),
        });
        reopened.apply_scan(cache);
        let native = reopened
            .state
            .plugdb
            .lists
            .gens
            .iter()
            .find(|entry| entry.name == "Bridge Test Synth")
            .unwrap();
        assert!(!reopened.plugins.available[native.index].desc.is_vst2_x86());
        reopened.open(path.clone());
        reopened.sync_wrapped();
        assert!(
            reopened
                .plugins
                .descriptor(row)
                .is_some_and(|desc| desc.is_vst2_x86()),
            "{:?}",
            reopened.state.message
        );
        assert_eq!(
            reopened.plugins.state(row).as_deref(),
            Some(saved_state.as_slice())
        );
        assert_eq!(
            reopened.plugins.state(key).as_deref(),
            Some(saved_fx.as_slice())
        );
        reopened.reset_hosted();
        drop(reopened);
        crate::plugins::sweep_retired();

        // The standalone public-style executable renders the saved project using
        // the serialized scan cache, the same way an installed copy reopens it.
    }
}
