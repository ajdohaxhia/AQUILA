use super::*;
use os_host::Library;
use std::{path::PathBuf, thread};

#[test]
#[ignore = "uses an explicit VST3 and Development worker executable, no audio device or editor"]
fn worker_audio_state_and_recovery() {
    let path = PathBuf::from(std::env::var_os("ML_TEST_ISOLATION_VST3").unwrap());
    let lib = os_vst3::Module::load(&path).unwrap();
    let desc = lib.plugins()[0].clone();
    let mut fx = build(&desc).unwrap();
    assert!(fx.activate(48000));
    let state = fx.save_state().unwrap();
    assert!(!state.is_empty());
    assert_ne!(fx.io.child.id(), std::process::id());
    let mut direct = os_vst3::Plugin::new(&lib, &desc.id).unwrap();
    assert!(direct.load_state(&state));
    assert!(direct.activate(48000));
    assert_eq!(fx.latency(), direct.latency() + 2 * N as u32);
    let params = fx.params.len();
    assert!(params > 0);
    // Compare the entire returned waveform, with the helper's reported transport delay.
    for size in [64, 128, 240, 480] {
        assert!(fx.load_state(&state));
        assert!(direct.load_state(&state));
        fx.reset_fx();
        direct.reset_fx();
        fx.set_offline(true);
        direct.set_offline(true);
        let mut a = vec![];
        let mut b = vec![];
        let mut costs = vec![];
        for block in 0..96 {
            let frame = block * size;
            let mut l: Vec<_> = (0..size)
                .map(|k| ((frame + k) as f32 * 0.031).sin() * 0.1)
                .collect();
            let mut r = l.clone();
            let mut dl = l.clone();
            let mut dr = r.clone();
            let start = Instant::now();
            fx.process_fx(48000, &mut l, &mut r);
            costs.push(start.elapsed().as_micros());
            direct.process_fx(48000, &mut dl, &mut dr);
            a.extend(l);
            b.extend(dl);
        }
        let skipped = 2 * N;
        let err = a[skipped..]
            .iter()
            .zip(&b)
            .map(|(x, y)| (x - y).abs())
            .fold(0f32, f32::max);
        costs.sort_unstable();
        println!(
            "size={size} added_frames={skipped} max_error={err} parent_p95_us={}",
            costs[95 * costs.len() / 100]
        );
        assert!(b.iter().any(|s| s.abs() > 0.01));
        assert!(err < 0.00005, "size {size}, aligned error {err}");
    }
    fx.set_offline(false);
    let (param, _) = fx
        .params
        .iter()
        .find(|(p, _)| p.automatable && !p.read_only && !p.hidden && p.steps == 0)
        .unwrap()
        .clone();
    assert!(fx.set_param(param.id, 0.42));
    // Deliver the edit to the processor before saving, just as playing the insert does.
    let mut l = [0.; N];
    let mut r = l;
    for _ in 0..12 {
        fx.process_fx(48000, &mut l, &mut r);
        thread::sleep(Duration::from_millis(3));
    }
    let checkpoint = fx.save_state().unwrap();
    let dir = std::env::var_os("ML_TEST_ISOLATION_STALL_DIR").map(PathBuf::from);
    if let Some(dir) = dir {
        std::fs::write(dir.join("worker.pid"), fx.io.child.id().to_string()).unwrap();
        let start = Instant::now();
        while !dir.join("suspended").exists() {
            assert!(start.elapsed() < Duration::from_secs(8));
            thread::sleep(Duration::from_millis(3));
        }
        let at = Instant::now();
        assert!(fx.save_project_state(Duration::from_millis(24)).is_none());
        assert!(at.elapsed() < Duration::from_millis(120));
        let mut worst = Duration::ZERO;
        for _ in 0..30 {
            l.fill(0.1);
            r.fill(0.1);
            let at = Instant::now();
            fx.process_fx(48000, &mut l, &mut r);
            worst = worst.max(at.elapsed());
            thread::sleep(Duration::from_millis(3));
        }
        println!(
            "suspended_worker worst_parent_block_us={}",
            worst.as_micros()
        );
        let start = Instant::now();
        while !dir.join("resumed").exists() {
            assert!(start.elapsed() < Duration::from_secs(8));
            thread::sleep(Duration::from_millis(5));
        }
        for _ in 0..24 {
            fx.process_fx(48000, &mut l, &mut r);
            thread::sleep(Duration::from_millis(3));
        }
        assert!(fx.capture(CONTROL).is_some());
    }
    fx.io.child.kill().unwrap();
    fx.io.child.wait().unwrap();
    fx.idle();
    assert!(fx.stopped().is_some());
    assert!(fx.save_state().is_some());
    let mut replacement = build(&desc).unwrap();
    assert!(replacement.load_state(&checkpoint));
    assert!(replacement.activate(48000));
    assert_eq!(replacement.param_count(), params);
    let restored = replacement.param_value(param.id).unwrap();
    println!("restored_parameter={} normalized={restored}", param.name);
    assert!((restored - 0.42).abs() < 0.001);
}

#[test]
#[ignore = "uses an explicit VST3 and Development worker executable, no audio device or editor"]
fn mixer_switch_save_reopen_and_undo() {
    use crate::{
        app::App,
        history,
        mixer::{self, MCmd},
        plugins, project_plugins,
    };
    use os_flp::wrapper;
    let path = PathBuf::from(std::env::var_os("ML_TEST_ISOLATION_VST3").unwrap());
    let lib = crate::plugins::load_file(&path, os_host::Format::Vst3).unwrap();
    let desc = lib.plugins()[0].clone();
    let mut app = App::new(None);
    app.state.project = crate::app::test_project();
    app.plugins.effects = vec![plugins::Available {
        desc: desc.clone(),
        lib: lib.clone(),
    }];
    app.plugins.set_rate(48000);
    app.plugins.create_effect(1, 0, 0, None).unwrap();
    mixer::track_mut(&mut app.state, 1).unwrap().slots[0] = Some(plugins::new_slot(&desc.name));
    let err = mixer::run(&mut app, MCmd::IsolateVst3(1, 0, true));
    assert!(err.is_none(), "{err:?}");
    let key = plugins::fx_key(1, 0);
    assert!(app.plugins.hosted[&key].isolated);
    let route = |app: &App| {
        wrapper::isolated(
            &mixer::track(&app.state, 1).unwrap().slots[0]
                .as_ref()
                .unwrap()
                .state,
        )
    };
    assert!(route(&app));
    let project =
        PathBuf::from(std::env::var_os("OPENSTUDIO_USER_DIR").unwrap()).join("isolated.lmn");
    app.save_to(project.clone());
    let bytes = std::fs::read(&project).unwrap();
    let saved = os_flp::project::load(&os_flp::FlpFile::parse(&bytes).unwrap()).unwrap();
    let slot = saved.mixer.iter().find(|t| t.index == 1).unwrap().slots[0]
        .as_ref()
        .unwrap();
    assert!(wrapper::isolated(&slot.state));
    assert!(
        !project_plugins::wrapped_slot(slot)
            .unwrap()
            .state
            .is_empty()
    );
    history::undo(&mut app.state);
    assert!(!route(&app));
    history::redo(&mut app.state);
    assert!(route(&app));
    app.plugins.drop_key(key);
    app.state.project = saved;
    app.sync_wrapped();
    assert!(app.plugins.hosted[&key].isolated);
    assert!(mixer::run(&mut app, MCmd::IsolateVst3(1, 0, false)).is_none());
    assert!(!route(&app));
    assert!(!app.plugins.hosted[&key].isolated);
}

#[test]
#[ignore = "uses the explicit two-channel gain fixture and its disposable worker"]
fn independent_mixer_route_survives_worker_stall() {
    use os_engine::{Engine, PlayMode, SampleLibrary, engine::MixerInput};
    use os_model::{MixerTrack, Project};
    struct Source;
    impl MixerInput for Source {
        fn render(&mut self, _: u32, tracks: &mut [Vec<f32>]) {
            for frame in tracks[1].chunks_exact_mut(2) {
                frame.copy_from_slice(&[0.1, 0.]);
            }
            for frame in tracks[2].chunks_exact_mut(2) {
                frame.copy_from_slice(&[0., 0.2]);
            }
        }
    }
    let dir = PathBuf::from(std::env::var_os("ML_TEST_ISOLATION_STALL_DIR").unwrap());
    let path = PathBuf::from(std::env::var_os("ML_TEST_ISOLATION_VST3").unwrap());
    let lib = os_vst3::Module::load(&path).unwrap();
    let mut fx = build(&lib.plugins()[0]).unwrap();
    assert!(fx.activate(48000));
    assert!(fx.set_param(7, 0.25));
    let pid = fx.io.child.id();
    let fx = std::sync::Arc::new(Mutex::new(fx));
    let p = Project {
        ppq: 96,
        tempo: Some(125.),
        mixer: (0..3).map(MixerTrack::new).collect(),
        ..Default::default()
    };
    let mut e = Engine::new(&p, &mut SampleLibrary::new(None), 48000, PlayMode::Song);
    e.clear_schedule();
    e.set_awake(true);
    e.set_mixer_input(Box::new(Source));
    e.set_effect(1, 0, fx.clone());
    let audio = |e: &mut Engine, n| {
        let block = e.next_device_block(0, n).unwrap().0;
        let f = &block[block.len() - 2..];
        (f[0], f[1])
    };
    for _ in 0..40 {
        audio(&mut e, 128);
        thread::sleep(Duration::from_millis(3));
    }
    let reference = audio(&mut e, 128);
    assert!(
        (reference.0 - 0.05).abs() < 0.002 && (reference.1 - 0.2).abs() < 0.002,
        "{reference:?}"
    );
    std::fs::write(dir.join("worker.pid"), pid.to_string()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(8);
    while !dir.join("suspended").exists() {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(2));
    }
    let mut calls = 0u32;
    while !dir.join("resumed").exists() {
        assert!(Instant::now() < deadline);
        let sample = audio(&mut e, 128);
        assert!(
            (sample.1 - reference.1).abs() < 0.0001,
            "independent mixer route changed: {sample:?}"
        );
        calls += 1;
        thread::sleep(Duration::from_millis(3));
    }
    assert!(calls > 30);
    let mut wet = 0;
    for _ in 0..40 {
        let (l, _) = audio(&mut e, 128);
        if (l - reference.0).abs() < 0.001 {
            wet += 1;
        }
        thread::sleep(Duration::from_millis(3));
    }
    assert!(wet >= 36, "only {wet} recovered blocks were wet");
    println!(
        "independent_audio_blocks={calls} independent_peak={} recovered_wet={wet}/40",
        reference.1
    );
}
