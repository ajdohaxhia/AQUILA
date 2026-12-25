// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;

// Opt-in hardware check. Input is generated in the output callback and never read from the device.
#[test]
#[ignore]
fn synthetic_monitor_on_asio() {
    let driver = std::env::var("ML_MONITOR_TEST_DRIVER").unwrap();
    let path = std::env::var("ML_MONITOR_TEST_FX").unwrap();
    let live = std::env::var_os("ML_MONITOR_TEST_SONG").is_none();
    let secs: u64 = std::env::var("ML_MONITOR_TEST_SECONDS").unwrap().parse().unwrap();
    let full = std::env::var_os("ML_MONITOR_TEST_FULL_EQ").is_some();
    let desktop = full.then(private_desktop);
    headless();
    crate::device::init_thread();
    let mut device = OutputDevice::default();
    crate::audio_cfg::AudioCfg { asio: true, device: Some(driver.clone()), rate: Some(48000), buffer: None, exclusive: false, input: None, jack: false }.apply();
    device.wait = true;
    let info = device.open().unwrap().info.clone();
    assert_eq!(info.name, driver);
    let block = info.fixed.unwrap() as usize;
    let rate = info.rate;
    let module = crate::plugins::load_file(std::path::Path::new(&path), os_host::Format::Vst3).unwrap();
    let desc = module.plugins().first().unwrap();
    let plugin = module.clone().create(&desc.id).unwrap();
    assert!(plugin.lock().unwrap().activate(rate));
    let file = os_flp::FlpFile::parse(include_bytes!("../assets/templates/Lemon Starter.flp")).unwrap();
    let mut project = os_flp::project::load(&file).unwrap();
    project.mixer[1].slots_enabled = true;
    let mut effects = vec![(1, 0, plugin.clone() as SharedEffect)];
    let mut editor = full.then(|| FullEq::new(rate));
    if let Some(editor) = &editor { effects.extend(editor.app.plugins.effects()); }
    let hosts = Arc::new(Mutex::new(Hosts { inst: vec![], fx: effects }));
    let mut e = engine(&project, &mut SampleLibrary::default(), rate, PlayMode::Song, &hosts, true);
    e.set_awake(true);
    if live { e.clear_schedule(); } else { e.set_looping(true); e.empty_song_transport(); }
    let shared = Arc::new(Shared::default());
    shared.sample_rate.store(rate, Ordering::Relaxed);
    if !live { shared.state.store(PLAYING, Ordering::Release); }
    let ctl = Arc::new(Ctl { consumed: 0.into(), paused: false.into(), held: false.into(), report: (!live).into() });
    e.set_mixer_input(Box::new(DeviceInput { shared: shared.clone(), ctl: ctl.clone(), kind: if live { Kind::Live } else { Kind::Song }, prime_remaining: 0, owner: 1 }));
    let monitor = crate::input_monitor::monitor();
    monitor.start(1, &crate::capture::Input { device: "Generated".into(), asio: false, first: 0, stereo: true });
    let queue = Arc::new(Queue::new());
    let mut feeder = Feeder::new(Arc::new(Mutex::new(e)), queue.clone(), shared.clone(), ctl.clone(), rate);
    feeder.live = live;
    feeder.prime(block);
    let mut feed = FeedThread::spawn(feeder);
    let mut renderer = Renderer::new(queue, ctl, Arc::new(false.into()), shared.clone(), rate);
    renderer.tap = true;
    renderer.wake = feed.thread();
    struct Generated { renderer: Renderer, cursor: usize, rate: u32, silent: Arc<AtomicU64>, peak: Arc<AtomicU32>, calls: Arc<AtomicU64> }
    impl Source for Generated {
        fn detached(&self) -> bool { false }
        fn play(&mut self, stereo: &mut [f32]) {
            let n = stereo.len()/2;
            crate::input_monitor::monitor().push(false, self.rate, n, |_, i| {
                let phase = ((self.cursor + i) % self.rate as usize) as f32 * 220. * std::f32::consts::TAU / self.rate as f32;
                0.15 * phase.sin() + 0.02 * (2. * phase).sin()
            });
            self.cursor += n;
            self.renderer.play(stereo);
            let peak = stereo.iter().fold(0f32, |m, v| m.max(v.abs()));
            self.peak.fetch_max(peak.to_bits(), Ordering::Relaxed);
            self.silent.fetch_add(u64::from(peak < 0.000001), Ordering::Relaxed);
            self.calls.fetch_add(1, Ordering::Relaxed);
            stereo.fill(0.);
        }
    }
    let calls = Arc::new(AtomicU64::new(0));
    let silent = Arc::new(AtomicU64::new(0));
    let peak = Arc::new(AtomicU32::new(0));
    device.add(Box::new(Generated { renderer, cursor: 0, rate, silent: silent.clone(), peak: peak.clone(), calls: calls.clone() })).unwrap();
    eprintln!("MONITOR driver={driver} rate={rate} frames={block} effect={} live={live} strips={}", desc.name, project.mixer.len());
    for second in 1..=secs {
        let end = Instant::now()+Duration::from_secs(1);
        while Instant::now() < end {
            crate::device::pump();
            if let Ok(mut ui) = plugin.try_lock() { ui.idle(); let _ = ui.take_param_events(); }
            if let Some(editor) = &mut editor {
                let t = second as f32 - end.saturating_duration_since(Instant::now()).as_secs_f32();
                editor.tick(t);
            }
            std::thread::sleep(Duration::from_millis(if full { 4 } else { 16 }));
        }
        let counts = shared.dropout_counts();
        eprintln!("MONITOR second={second} calls={} silent={} peak={:.5} missing={} queue={} plugin={} driver={} input={} load={:.4}",
            calls.load(Ordering::Relaxed), silent.load(Ordering::Relaxed), f32::from_bits(peak.load(Ordering::Relaxed)),
            shared.missing_frames.load(Ordering::Relaxed), counts[0], counts[1], device.take_xruns(), crate::input_monitor::visible_dropouts(), f32::from_bits(shared.load.load(Ordering::Relaxed)));
    }
    if let Some(editor) = &mut editor { editor.finish(); }
    device.close();
    feed.halt();
    monitor.stop();
    drop(editor);
    drop(desktop);
    assert!(calls.load(Ordering::Relaxed)>0 && f32::from_bits(peak.load(Ordering::Relaxed))>0.001);
}

use windows_sys::Win32::Foundation::{GENERIC_ALL, HWND, RECT};
use windows_sys::Win32::System::StationsAndDesktops::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

struct Desktop { previous: HDESK, private: HDESK }

fn private_desktop() -> Desktop {
    unsafe {
        let previous = GetThreadDesktop(windows_sys::Win32::System::Threading::GetCurrentThreadId());
        let name: Vec<u16> = format!("MlEqMonitor{}\0", std::process::id()).encode_utf16().collect();
        let private = CreateDesktopW(name.as_ptr(), std::ptr::null(), std::ptr::null(), 0, GENERIC_ALL, std::ptr::null());
        assert!(!private.is_null() && SetThreadDesktop(private) != 0);
        Desktop { previous, private }
    }
}
impl Drop for Desktop {
    fn drop(&mut self) { unsafe { SetThreadDesktop(self.previous); CloseDesktop(self.private); } }
}

struct FullEq {
    app: crate::app::App,
    owner: HWND,
    window: HWND,
    start: (i32, i32),
    initial: f64,
    moved: f64,
    events: usize,
    next_tick: Instant,
}

impl FullEq {
    fn new(rate: u32) -> Self {
        let mut app = crate::app::App::new(None);
        app.plugins.effects = crate::plugins::builtin_effects();
        app.plugins.set_rate(rate);
        app.state.selected_mixer = 1;
        let slot = crate::mini_eq::ensure(&mut app, 1).unwrap();
        let key = crate::plugins::fx_key(1, slot);
        // Give an existing band a visible node in a fresh, flat EQ.
        assert!(app.plugins.set_param_named(key, "Band 4 level", 0.625));
        app.plugins.hosted[&key].plugin.lock().unwrap().idle();
        let settings = lemon_parametric_eq_2::params::settings_at(&app.plugins.eq_file_state(key).unwrap(), 1);
        let band = settings.bands[3];
        assert!(band.db.abs() > 1.);
        unsafe {
            let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
            let owner = CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), std::ptr::null(), WS_POPUP | WS_VISIBLE,
                0, 0, 1100, 700, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null());
            assert!(!owner.is_null());
            app.plugins.owner = owner as isize;
            app.open_fx(1, slot);
            let frame = app.editors.editors[&key].window.as_ref().expect("full stock EQ window");
            let window = GetWindow(frame.area() as HWND, GW_CHILD);
            assert!(!window.is_null());
            let mut r = RECT::default();
            assert_ne!(GetClientRect(window, &mut r), 0);
            let scale = frame.scale();
            let layout = lemon_parametric_eq_2::view::Layout::new((r.right as f32/scale,r.bottom as f32/scale), 1.);
            let (x,y) = layout.node(&settings,3);
            Self { app, owner, window, start: ((x*scale).round() as i32,(y*scale).round() as i32),
                initial: band.freq, moved: 0., events: 0, next_tick: Instant::now() }
        }
    }
    fn mouse(&self, msg:u32, x:i32, y:i32) {
        let point = ((y as u16 as u32) << 16) | x as u16 as u32;
        unsafe { SendMessageW(self.window, msg, usize::from(msg != WM_LBUTTONUP), point as isize); }
    }
    fn tick(&mut self, seconds:f32) {
        let (x,y)=self.start;
        if seconds >= 3. {
            if self.events == 0 { self.mouse(WM_LBUTTONDOWN,x,y); }
            self.mouse(WM_MOUSEMOVE, x + (85.*(seconds-3.).sin()) as i32, y + (30.*(seconds-3.).sin()) as i32);
            self.events+=1;
        }
        if Instant::now() >= self.next_tick {
            self.next_tick = Instant::now() + Duration::from_millis(16);
            self.app.editors.idle(&mut self.app.state.session.plugins, |_|None);
            self.app.params_tick();
            crate::mini_eq::sync(&mut self.app,1);
            let state = crate::mini_eq::settings(&self.app.state,1);
            self.moved = self.moved.max((state.bands[3].freq-self.initial).abs());
        }
    }
    fn finish(&mut self) {
        self.mouse(WM_LBUTTONUP,self.start.0,self.start.1);
        eprintln!("FULL EQ band 4 events={} frequency excursion={:.4}",self.events,self.moved);
        assert!(self.events > 0 && self.moved > 0.025, "gesture must move the actual band");
    }
}
impl Drop for FullEq {
    fn drop(&mut self) {
        self.app.editors.close_window(&mut self.app.state.session.plugins, crate::plugins::fx_key(1,crate::mini_eq::SLOT));
        unsafe { DestroyWindow(self.owner); }
    }
}

/// Set ML_AUDIT_ASIO to the driver and ML_AUDIT_FRAMES to its buffer size.
/// This explicitly opens hardware input 1. No recording or physical playback.
#[test]
#[ignore]
fn monitored_transport_transitions_on_asio() {
    let driver = std::env::var("ML_AUDIT_ASIO").unwrap();
    let block: u32 = std::env::var("ML_AUDIT_FRAMES").unwrap().parse().unwrap();
    headless();
    crate::audio_cfg::AudioCfg { asio: true, device: Some(driver.clone()), rate: Some(48000),
        buffer: Some(block), exclusive: false, input: None, jack: false }.apply();
    let file = os_flp::FlpFile::parse(include_bytes!("../assets/templates/Lemon Starter.flp")).unwrap();
    let mut project = os_flp::project::load(&file).unwrap();
    project.main_volume = Some(0);
    let monitor = crate::input_monitor::monitor();
    monitor.start(1, &crate::capture::Input { device: driver.clone(), asio: true, first: 0, stereo: false });
    let transport = Transport::new(None);
    transport.update(&project);
    transport.listen(true);
    let start = Instant::now();
    while transport.opened().is_none() && start.elapsed() < Duration::from_secs(4) {
        std::thread::sleep(Duration::from_millis(10));
    }
    let info = transport.opened().expect("input monitor opened");
    assert_eq!(info.name, driver);
    assert!(info.inputs > 0);
    eprintln!("ASIO requested={block} actual={:?} rate={} inputs={} supported={:?}",info.fixed,info.rate,info.inputs,info.sizes);
    assert_eq!(info.fixed, Some(block));
    std::thread::sleep(Duration::from_millis(600));
    let first = transport.shared.dropout_counts();
    let input = crate::input_monitor::visible_dropouts();
    let missing = transport.shared.missing_frames.load(Ordering::Relaxed);
    let callbacks = crate::device::blocks();
    let mut max_start = 0;
    for n in 0..16 {
        let mode = if n % 2 == 0 { PlayMode::Song } else { PlayMode::Pattern(1) };
        let start = Instant::now();
        transport.play(&project, mode, 0.);
        while transport.seconds() == 0. && start.elapsed() < Duration::from_millis(500) {
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(transport.seconds() > 0., "playback did not advance");
        max_start = max_start.max(start.elapsed().as_millis());
        std::thread::sleep(Duration::from_millis(150));
        transport.stop();
        std::thread::sleep(Duration::from_millis(185));
    }
    let d = transport.shared.dropout_counts();
    let d: [u64;3] = std::array::from_fn(|i|d[i]-first[i]);
    let lost = transport.shared.missing_frames.load(Ordering::Relaxed)-missing;
    let monitor_drops = crate::input_monitor::visible_dropouts()-input;
    let blocks = crate::device::blocks()-callbacks;
    eprintln!("TRANSITIONS frames={block} cycles=16 callbacks={blocks} queue={} plugin={} driver={} missing={lost} monitor={monitor_drops} max_start_ms={max_start}",d[0],d[1],d[2]);
    if let Some(ahead) = transport.shared.ahead.take() {
        eprintln!("QUEUE ahead_min={} ahead_max={} callback_min_us={} callback_max_us={}", ahead.min, ahead.max, ahead.min_gap, ahead.gap);
    }
    for (kind, counter) in [("trim", &crate::input_monitor::LAST_TRIM), ("shortage", &crate::input_monitor::LAST_SHORTAGE)] {
        let frames = counter.load(Ordering::Relaxed);
        if frames != 0 { eprintln!("MONITOR {kind} available={} target={}", frames >> 32, frames as u32); }
    }
    monitor.stop();
    assert!(blocks >= u64::from(info.rate / block), "at least one second of device callbacks");
    assert_eq!((d, lost, monitor_drops), ([0;3], 0, 0));
}

/// Muted hardware output. Exercise the Playlist wheel and renderer while the
/// stock instruments and analog mixer process the armed hardware input.
#[test]
#[ignore]
fn trio_kick_playlist_on_asio() {
    use crate::app::{App, Win};
    use os_model::{Clip, ClipSource, Note, Pattern};
    let driver = std::env::var("ML_AUDIT_ASIO").unwrap();
    let block: u32 = std::env::var("ML_AUDIT_FRAMES").unwrap().parse().unwrap();
    headless();
    let mut app = App::new(None);
    crate::audio_cfg::AudioCfg { asio: true, device: Some(driver.clone()), rate: Some(48000),
        buffer: Some(block), exclusive: false, input: None, jack: false }.apply();
    *app.state.project = crate::app::test_project();
    app.state.project.channels.clear();
    app.plugins.available = crate::plugins::builtin();
    for name in ["ML Drums", "ML Trio"] {
        let row = crate::app::add_plugin_channel(&mut app.state.project, name);
        let index = app.plugins.index_of(name).unwrap();
        app.plugins.create_with(row, index, None).unwrap();
        app.state.project.channels[row].mixer_track = row as u16 + 1;
    }
    let p = &mut app.state.project;
    p.main_volume = Some(0);
    p.analog_console.enabled = true;
    p.analog_console.channel_drive = 35;
    p.analog_console.summing = true;
    p.analog_console.summing_drive = 20;
    if let Some(bank) = std::env::var_os("ML_AUDIT_CAPTURE_BANK") {
        let capture = |name: &str| os_model::ConsoleCapture {
            name: name.to_owned(), input_tenth_db: 0,
            model: std::fs::read_to_string(std::path::Path::new(&bank).join(format!("{name}.json"))).unwrap().into(),
        };
        p.console_desk = Some(os_model::ConsoleDesk { name: "E Desk".into(),
            channel: capture("Console Black - Line"), summing: capture("Console Black and Gray - Master") });
    }
    p.patterns = (0..2u16).map(|row| Pattern { number:row+1,notes:(0..4).map(|i|Note {
        key:if row==0 {36} else {60+i as u16},length:80,..Note::step(row,i*96)
    }).collect(),..Default::default() }).collect();
    crate::playlist::arr_mut(&mut app.state).clips=(0..64).flat_map(|bar|(0..2u16).map(move |row|
        Clip::new(bar*384,384,row,ClipSource::Pattern(row+1)))).collect();
    app.state.z=vec![Win::Playlist];
    let mut canvas = os_ui::Canvas::new(1280,800,1.).unwrap();
    app.paint(&mut canvas,None);
    let g = app.pl_grid().unwrap();
    app.mouse_move(g.x+110.,g.y+45.);
    app.transport.set_instruments(app.plugins.instruments());
    app.set_mixer_input(1, Some(crate::capture::Input { device:driver.clone(), asio:true, first:0, stereo:false }));
    // Keep monitoring input 1 and never write microphone audio to a file.
    app.state.rec.armed = false;
    // The normal headless guard skips opening hardware. This explicit diagnostic
    // has selected a particular physical device and can now configure it.
    app.configure_input_monitor().expect("start selected ASIO input");
    assert!(crate::input_monitor::monitor().on());
    app.state.song_mode = true;
    let space = winit::keyboard::Key::Named(winit::keyboard::NamedKey::Space);
    app.key(&space, false, false);
    std::thread::sleep(Duration::from_millis(500));
    let info=app.transport.opened().unwrap();
    assert_eq!((info.name,info.fixed),(driver,Some(block)));
    let first=app.transport.shared.dropout_counts();
    let input=crate::input_monitor::visible_dropouts();
    assert!(app.transport.playing());
    for _ in 0..8 {
        app.key(&space, false, false);
        assert!(!app.transport.playing());
        std::thread::sleep(Duration::from_millis(170));
        app.key(&space, false, false);
        std::thread::sleep(Duration::from_millis(170));
        assert!(app.transport.seconds()>0.);
    }
    assert!(!crate::capture::capture().on());
    let before=app.transport.seconds();
    let mut renders=Vec::new();
    for i in 0..125 {
        let start=Instant::now();
        if i%3==0 { app.wheel(if i%60<30 {-1.} else {1.},0.,false,false); }
        app.ease_step(16.);
        if let Some(damage)=app.take_damage() {
            app.paint_region(&mut canvas,damage.as_deref());
            app.take_moved();
            renders.push(start.elapsed().as_micros());
        }
        std::thread::sleep(Duration::from_millis(16).saturating_sub(start.elapsed()));
    }
    let d=app.transport.shared.dropout_counts();
    let delta:[u64;3]=std::array::from_fn(|i|d[i]-first[i]);
    renders.sort();
    assert!(renders.len()>10 && app.transport.seconds()>before);
    eprintln!("SCROLL frames={block} paints={} p50_us={} p95_us={} max_us={} dropouts={delta:?} monitor={}",renders.len(),renders[renders.len()/2],renders[renders.len()*95/100],renders.last().unwrap(),crate::input_monitor::visible_dropouts()-input);
    let monitor_drops = crate::input_monitor::visible_dropouts() - input;
    if monitor_drops > 0 {
        for (name, counter) in [("trim", &crate::input_monitor::LAST_TRIM), ("shortage", &crate::input_monitor::LAST_SHORTAGE)] {
            let sample = counter.load(Ordering::Relaxed);
            eprintln!("MONITOR {name} available={} target={}", sample >> 32, sample as u32);
        }
    }
    assert!(crate::input_monitor::monitor().on());
    crate::input_monitor::monitor().stop();
    app.transport.stop();
    assert_eq!((delta, monitor_drops), ([0;3], 0));
}
