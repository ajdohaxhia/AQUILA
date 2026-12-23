// SPDX-License-Identifier: GPL-3.0-or-later
use crate::app::{App, empty_project};
use os_engine::instrument::{HostedEffect, Instrument};
use os_host::{Descriptor, Format, Kind, Library, Plugin, SharedPlugin};
use std::{
    ffi::c_void,
    path::Path,
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

struct DelayedLibrary {
    descriptors: [Descriptor; 1],
    create_delay: Duration,
    activation_delay: Duration,
    main_thread: thread::ThreadId,
    owner: mpsc::Sender<thread::ThreadId>,
}
impl Library for DelayedLibrary {
    fn path(&self) -> &Path {
        &self.descriptors[0].path
    }
    fn plugins(&self) -> &[Descriptor] {
        &self.descriptors
    }
    fn create(self: Arc<Self>, id: &str) -> Result<SharedPlugin, String> {
        assert_eq!(id, self.descriptors[0].id);
        assert_ne!(thread::current().id(), self.main_thread);
        let owner = thread::current().id();
        let _ = self.owner.send(owner);
        let started = Instant::now();
        thread::sleep(self.create_delay);
        println!("create ms = {}", started.elapsed().as_millis());
        Ok(Arc::new(Mutex::new(DelayedInstrument {
            descriptor: self.descriptors[0].clone(),
            delay: self.activation_delay,
            main_thread: owner,
            note: false,
        })))
    }
}

struct DelayedInstrument {
    note: bool,
    descriptor: Descriptor,
    delay: Duration,
    main_thread: thread::ThreadId,
}
impl Instrument for DelayedInstrument {
    fn note_on(&mut self, _: u32, _: u8, _: f32) {
        self.note = true;
    }
    fn note_off(&mut self, _: u32, _: u8) {
        self.note = false;
    }
    fn process(&mut self, _: u32, l: &mut [f32], r: &mut [f32]) {
        let sample = if self.note { 0.25 } else { 0. };
        l.fill(sample);
        r.fill(sample);
    }
}
impl HostedEffect for DelayedInstrument {
    fn process_fx(&mut self, _: u32, _: &mut [f32], _: &mut [f32]) {}
}
impl Plugin for DelayedInstrument {
    fn desc(&self) -> &Descriptor {
        &self.descriptor
    }
    fn activate(&mut self, _: u32) -> bool {
        assert_eq!(
            thread::current().id(),
            self.main_thread,
            "activation must keep its STA"
        );
        let started = Instant::now();
        thread::sleep(self.delay);
        println!("activate ms = {}", started.elapsed().as_millis());
        true
    }
    fn idle(&mut self) {}
    fn smart_disable_tail(&self) -> Option<u64> {
        Some(128)
    }
    fn has_editor(&self) -> bool {
        self.descriptor.name == "Slow Editor Fixture"
    }
    fn editor_open(&self) -> bool {
        false
    }
    fn open_editor(&mut self, _: *mut c_void, _: f32) -> Result<(u32, u32), String> {
        assert!(self.has_editor());
        assert_eq!(thread::current().id(), self.main_thread);
        thread::sleep(Duration::from_millis(3200));
        Ok((640, 360))
    }
    fn editor_size(&self) -> Option<(u32, u32)> {
        None
    }
    fn close_editor(&mut self) {}
    fn save_state(&self) -> Option<Vec<u8>> {
        assert_eq!(thread::current().id(), self.main_thread);
        Some(vec![1])
    }
    fn load_state(&mut self, _: &[u8]) -> bool {
        true
    }
}

fn app(millis: u64) -> (App, mpsc::Receiver<thread::ThreadId>) {
    crate::transport::headless();
    let mut app = App::new(None);
    app.state.project = empty_project();
    crate::app::add_channel(&mut app.state.project);
    app.plugins.set_rate(48_000);
    let desc = Descriptor {
        path: std::env::temp_dir().join("Slow Picker Fixture.vst3"),
        id: "0123456789ABCDEF1234567890ABCDEF".into(),
        name: "Slow Picker Fixture".into(),
        vendor: "ML Studio diagnostic".into(),
        version: "1".into(),
        features: vec!["Instrument".into()],
        format: Format::Vst3,
        kind: Kind::Instrument,
    };
    let (owner, started) = mpsc::channel();
    let lib = Arc::new(DelayedLibrary {
        descriptors: [desc.clone()],
        create_delay: Duration::from_millis(millis * 2 / 3),
        activation_delay: Duration::from_millis(millis / 3),
        main_thread: thread::current().id(),
        owner,
    });
    app.plugins.available = vec![crate::plugins::Available { lib, desc }];
    app.state.plugdb.rebuild(&app.plugins);
    (app, started)
}

fn choose(app: &mut App) -> usize {
    crate::plugin_picker::open(app, crate::plugin_menu::Target::Gen(None));
    crate::plugin_picker::act(app, crate::plugin_picker::Hit::Choose);
    assert!(!app.state.plugin_picker.open);
    app.state.pending_plugin.unwrap().0
}

#[cfg(plugin_windows)]
#[test]
fn project_save_captures_other_vst3_instruments_while_one_owner_is_busy() {
    let (mut app, _started) = app(0);
    let mut rows = Vec::new();
    for _ in 0..2 {
        let row = choose(&mut app);
        let deadline = Instant::now() + Duration::from_secs(3);
        while !app.plugins.hosted.contains_key(&row) {
            assert!(
                Instant::now() < deadline,
                "test instrument did not finish loading"
            );
            app.plugin_tick();
            thread::sleep(Duration::from_millis(4));
        }
        rows.push(row);
    }

    let busy = app.plugins.hosted[&rows[0]].vst3_owner.clone().unwrap();
    let (entered, ready) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    let finished = busy
        .request(Duration::from_secs(2), move |_| {
            let _ = entered.send(());
            let _ = wait.recv_timeout(Duration::from_secs(2));
        })
        .unwrap();
    ready.recv_timeout(Duration::from_secs(2)).unwrap();

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("Independent VST3 states.lmn");
    app.save_to(path.clone());
    release.send(()).unwrap();
    finished.recv_timeout(Duration::from_secs(2)).unwrap();
    let saved_file = os_flp::FlpFile::parse(&std::fs::read(path).unwrap()).unwrap();
    let project = os_flp::project::load(&saved_file).unwrap();
    let missed = crate::project_plugins::wrapped_channel(&project.channels[rows[0]]).unwrap();
    let saved = crate::project_plugins::wrapped_channel(&project.channels[rows[1]]).unwrap();
    assert!(
        missed.state.is_empty(),
        "the busy instrument has no earlier snapshot"
    );
    assert_eq!(
        saved.state,
        [1],
        "the healthy VST3 must save despite another owner's timeout"
    );
    let warning = app.state.message.as_deref().unwrap();
    assert!(warning.contains(&format!("(channel {})", rows[0] + 1)));
    assert!(!warning.contains(&format!("(channel {})", rows[1] + 1)));
}

#[test]
fn slow_vst3_picker_keeps_ui_responsive_and_hosts_the_native_instrument() {
    let (mut app, started) = app(6000);
    let row = choose(&mut app);
    let at = Instant::now();
    app.tick();
    let first = at.elapsed();
    assert!(
        first < Duration::from_millis(250),
        "first UI tick: {first:?}"
    );
    let thread = started
        .recv_timeout(Duration::from_secs(2))
        .expect("loader started");
    assert_ne!(thread, thread::current().id());
    assert!(app.plugins.instrument_starting(row, 0));
    assert!(!app.plugins.hosted.contains_key(&row));

    let mut saved = app.state.project.clone();
    crate::project_plugins::store_for_save(&mut saved, &app.plugins).unwrap();
    let file = os_flp::project::create(&saved).unwrap();
    let project = os_flp::project::load(&file).unwrap();
    let reference = crate::project_plugins::wrapped_channel(&project.channels[row])
        .expect("VST3 identity in save made during load");
    assert_eq!(reference.name, "Slow Picker Fixture");
    assert!(reference.state.is_empty());

    let deadline = Instant::now() + Duration::from_secs(14);
    let mut service_ticks = 0;
    while !app.plugins.hosted.contains_key(&row) {
        assert!(Instant::now() < deadline);
        let at = Instant::now();
        app.tick();
        assert!(
            at.elapsed() < Duration::from_millis(350),
            "UI tick held for {:?}",
            at.elapsed()
        );
        service_ticks += 1;
        thread::sleep(Duration::from_millis(20));
    }
    assert!(service_ticks > 50);
    assert_eq!(
        app.state
            .hosted_rows
            .iter()
            .filter(|&&key| key == row)
            .count(),
        1
    );
    let mut plugin = app.plugins.hosted[&row].plugin.lock().unwrap();
    plugin.note_on(0, 60, 1.);
    let (mut left, mut right) = ([0.; 16], [0.; 16]);
    plugin.process(48_000, &mut left, &mut right);
    assert_eq!((left, right), ([0.25; 16], [0.25; 16]));
    plugin.note_off(0, 60);
    plugin.process(48_000, &mut left, &mut right);
    assert_eq!((left, right), ([0.; 16], [0.; 16]));
    assert_eq!(plugin.save_state().as_deref(), Some(&[1][..]));
    assert_eq!(plugin.smart_disable_tail(), Some(128));
    println!(
        "picker UI tick = {} ms, {} subsequent ticks during six-second VST3 startup",
        first.as_millis(),
        service_ticks
    );
}

#[test]
fn undo_drops_a_pending_vst3_without_installing_it_in_a_reused_row() {
    let (mut app, started) = app(360);
    let row = choose(&mut app);
    app.tick();
    started.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(app.plugins.instrument_starting(row, 0));
    assert!(crate::history::undo(&mut app.state).is_some());
    assert_eq!(app.state.project.channels.len(), row);
    app.tick();
    assert!(!app.plugins.instrument_starting(row, 0));
    let reused = crate::app::add_channel(&mut app.state.project);
    assert_eq!(reused, row);
    thread::sleep(Duration::from_millis(500));
    app.tick();
    assert!(
        app.plugins
            .descriptor(row)
            .is_none_or(|d| d.name != "Slow Picker Fixture")
    );
}

#[test]
#[ignore = "requires an external VST3 instrument fixture"]
fn windows_picker_loads_and_plays_a_real_vst3_instrument() {
    const CHILD: &str = "ML_TEST_VST3_PICKER_CHILD";
    const READY: &str = "Picker playback, state capture and teardown completed";
    if std::env::var_os(CHILD).is_some() {
        check_real_vst3_picker();
        crate::plugins::sweep_retired();
        assert!(!os_host::guard::tripped(), "plug-in crashed during picker or teardown");
        eprintln!("{READY}");
        os_host::guard::exit(0);
    }

    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "--nocapture", "--test-threads=1",
            "plugins::vst3_start::tests::windows_picker_loads_and_plays_a_real_vst3_instrument"])
        .env(CHILD, "1")
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&output.stderr);
    assert!(log.contains(READY) && output.status.success(), "{}: {log}", output.status);
    print!("{}", String::from_utf8_lossy(&output.stdout));
    eprint!("{log}");
}

fn check_real_vst3_picker() {
    let path = std::env::var_os("ML_STUDIO_VST3_TEST_PLUGIN")
        .map(std::path::PathBuf::from)
        .expect("set ML_STUDIO_VST3_TEST_PLUGIN to the standalone Lemon Wave VST3 bundle");
    let lib = crate::plugins::open_library(&path, Format::Vst3).unwrap();
    let desc = lib
        .plugins()
        .iter()
        .find(|desc| desc.is_instrument())
        .unwrap()
        .clone();
    assert!(!crate::project_plugins::is_builtin(&desc));
    let (mut app, _) = app(0);
    app.plugins.available = vec![crate::plugins::Available { lib, desc }];
    app.state.plugdb.rebuild(&app.plugins);

    let row = choose(&mut app);
    app.state.selected_channel = 0; // Keep this test headless even though the fixture has an editor.
    app.tick();
    assert!(
        app.plugins.instrument_starting(row, 0),
        "{:?}",
        app.state.message
    );
    let deadline = Instant::now() + Duration::from_secs(30);
    while !app.plugins.hosted.contains_key(&row) {
        assert!(
            app.plugins.instrument_starting(row, 0),
            "{:?}",
            app.state.message
        );
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(20));
        app.tick();
    }

    let mut plugin = app.plugins.hosted[&row].plugin.lock().unwrap();
    plugin.note_on(0, 60, 0.75);
    let mut peak: f32 = 0.;
    let (mut left, mut right) = ([0.; 256], [0.; 256]);
    for _ in 0..32 {
        plugin.process(48_000, &mut left, &mut right);
        peak = left
            .iter()
            .chain(right.iter())
            .fold(peak, |v, s| v.max(s.abs()));
    }
    assert!(peak > 0.001 && peak.is_finite(), "VST3 output peak: {peak}");
    plugin.note_off(0, 60);
    assert!(plugin.save_state().is_some_and(|state| !state.is_empty()));
    println!("{} produced an audio peak of {peak}", plugin.desc().name);
    drop(plugin);

    #[cfg(plugin_windows)]
    if std::env::var_os("ML_TEST_HIDDEN_EDITOR").is_some() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{GW_CHILD, GetWindow};
        for pass in 1..=2 {
            let info = crate::app::channel_info(&app.state.project, row).unwrap();
            app.plugins
                .open_window_with_visibility(row, info, false)
                .unwrap();
            let deadline = Instant::now() + Duration::from_secs(30);
            loop {
                assert!(Instant::now() < deadline);
                crate::device::pump();
                if let Some((key, result)) = app.plugins.poll_vst3_editors().pop() {
                    assert_eq!((key, result), (row, Ok(false)));
                    break;
                }
                thread::sleep(Duration::from_millis(8));
            }
            let frame = app.plugins.hosted[&row].window.as_ref().unwrap();
            assert!(!unsafe { GetWindow(frame.area() as _, GW_CHILD) }.is_null());
            assert!(app.plugins.close_if_open(row));
            while super::frames::closing_count() != 0 {
                assert!(Instant::now() < deadline);
                crate::device::pump();
                super::frames::sweep();
                thread::sleep(Duration::from_millis(8));
            }
            println!("Hidden native editor attached and detached on pass {pass}");
        }
    }
}

#[test]
fn rack_click_while_starting_waits_for_the_instrument_and_retries_timeout() {
    let (mut app, started) = app(400);
    let row = choose(&mut app);
    app.tick();
    started.recv_timeout(Duration::from_secs(2)).unwrap();
    let pending = app.plugins.instrument_starts.get_mut(&row).unwrap();
    pending.since -= Duration::from_secs(70);
    assert!(pending.poll().is_none());
    app.open_channel_window(row);
    assert_eq!(app.plugins.instrument_starts[&row].requested, Some(true));
    app.close_windows(crate::app::CloseAll::Plugins);
    assert_eq!(app.plugins.instrument_starts[&row].requested, Some(false));
    assert!(!app.state.shown(crate::app::Win::Plugin));
    let pending = app.plugins.instrument_starts.get_mut(&row).unwrap();
    pending.since -= Duration::from_secs(25);
    app.tick();
    assert!(app.wrap_failed.contains(&row));
    app.open_channel_window(row);
    assert_eq!(app.state.pending_plugin, Some((row, 0)));
    app.tick();
    started.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(!app.wrap_failed.contains(&row));
    assert!(app.plugins.instrument_starting(row, 0));
    app.state.selected_channel = 0;
    for _ in 0..100 {
        thread::sleep(Duration::from_millis(20));
        app.tick();
        if app.plugins.hosted.contains_key(&row) {
            return;
        }
    }
    panic!("retry did not complete");
}

#[cfg(plugin_windows)]
#[test]
fn slow_vst3_editor_can_reopen_and_cancel_without_blocking_the_host() {
    let (mut app, _) = app(0);
    let mut desc = app.plugins.available[0].desc.clone();
    desc.name = "Slow Editor Fixture".into();
    app.plugins.available[0] = crate::plugins::Available {
        desc: desc.clone(),
        lib: Arc::new(DelayedLibrary {
            descriptors: [desc],
            create_delay: Duration::ZERO,
            activation_delay: Duration::ZERO,
            main_thread: thread::current().id(),
            owner: mpsc::channel().0,
        }),
    };
    let row = choose(&mut app);
    app.state.selected_channel = 0;
    let deadline = Instant::now() + Duration::from_secs(20);
    while !app.plugins.hosted.contains_key(&row) {
        assert!(Instant::now() < deadline);
        app.tick();
        thread::sleep(Duration::from_millis(5));
    }
    for pass in 0..3 {
        let start = Instant::now();
        for _ in 0..2 {
            let info = crate::app::channel_info(&app.state.project, row).unwrap();
            app.plugins
                .open_window_with_visibility(row, info, false)
                .unwrap();
        }
        assert!(start.elapsed() < Duration::from_millis(500));
        assert!(app.plugins.hosted[&row].opening.is_some());
        if pass == 2 {
            app.close_windows(crate::app::CloseAll::Plugins);
            assert!(app.plugins.hosted[&row].opening.is_none());
            assert!(start.elapsed() < Duration::from_millis(600));
            break;
        }
        let mut ticks = 0;
        loop {
            assert!(Instant::now() < deadline);
            crate::device::pump();
            if let Some((key, result)) = app.plugins.poll_vst3_editors().pop() {
                assert_eq!((key, result), (row, Ok(false)));
                break;
            }
            ticks += 1;
            thread::sleep(Duration::from_millis(10));
        }
        assert!(ticks > 100);
        assert!(app.plugins.hosted[&row].window.is_some());
        assert!(app.plugins.close_if_open(row));
    }
    while super::frames::closing_count() != 0 {
        assert!(Instant::now() < deadline);
        crate::device::pump();
        assert!(app.plugins.poll_vst3_editors().is_empty());
        thread::sleep(Duration::from_millis(10));
    }
    assert!(app.plugins.hosted[&row].window.is_none());
}
