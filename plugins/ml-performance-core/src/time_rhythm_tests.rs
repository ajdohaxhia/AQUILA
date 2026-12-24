// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::{time_rhythm::*, time_rhythm_dsp::Engine, time_rhythm_files as files, *};
use os_engine::sample::Sample;
use os_smf::Kind;

fn source(frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|i| {
            let phase = i as f32 * 0.071;
            (phase.sin() * 0.27 + (phase * 0.172).sin() * 0.17) * (0.2 + (i % 1301) as f32 * 0.003)
        })
        .collect()
}

fn render(patch: Patch, left: &[f32], block: usize, mix: i32) -> Vec<[f32; 2]> {
    let mut engine = Engine::default();
    engine.prepare(8000.);
    engine.use_patch(patch);
    let mut left = left.to_vec();
    let mut right = left.iter().map(|x| *x * -0.7).collect::<Vec<_>>();
    for (i, (l, r)) in left
        .chunks_mut(block)
        .zip(right.chunks_mut(block))
        .enumerate()
    {
        engine.synchronize(Some((i * block) as f64 / 4000.), 4000.);
        engine.process(l, r, 120., 4., [mix, 0], 0, None);
    }
    left.into_iter().zip(right).map(|(l, r)| [l, r]).collect()
}

#[test]
fn rhythm_sync_dry_split_and_effects_are_block_independent() {
    let input = source(22019);
    let mut full = Patch::default();
    full.multiband = true;
    full.bands.iter_mut().for_each(|band| band.bypass = true);
    let dry = render(full, &input, 71, 1000);
    for (&x, pair) in input.iter().zip(&dry) {
        assert!((x - pair[0]).abs() < 1e-6 && (x * -0.7 - pair[1]).abs() < 1e-6);
    }
    let default = Patch::default();
    let by_step = render(default, &input, 137, 1000);
    assert!(by_step[2500..2900].iter().all(|pair| pair[0].abs() < 1e-4));
    let mut patch = Patch::default();
    patch.multiband = true;
    patch.lanes[1].steps[1].action = Action::Repeat;
    patch.lanes[1].steps[1].ratchets = 3;
    patch.lanes[2].steps[2].offset = 17;
    patch.lanes[2].steps[3].action = Action::Reverse;
    patch.lanes[2].steps[4].action = Action::Grain;
    patch.bands[2].grain_pitch = 7;
    patch.lfos[3].route = Route {
        target: Target::Pan,
        depth: -44,
        bipolar: true,
    };
    patch.lanes[3].route = Route {
        target: Target::Cutoff,
        depth: -57,
        bipolar: false,
    };
    patch.fx = Effects {
        compressor: 42,
        upward: true,
        drive: 31,
        delay: 43,
        delay_rate: 2,
        feedback: 52,
        shift: 3,
        reverb: 27,
        shimmer: 55,
        ..Effects::default()
    };
    let whole = render(patch, &input, input.len(), 1000);
    let blocks = render(patch, &input, 137, 1000);
    let max_difference = whole
        .iter()
        .zip(&blocks)
        .map(|(a, b)| (a[0] - b[0]).abs().max((a[1] - b[1]).abs()))
        .fold(0f32, f32::max);
    assert!(
        max_difference < 2e-5,
        "maximum block-dependent difference {max_difference}"
    );
    assert!(blocks.iter().flatten().all(|x| x.is_finite()));
    let mix_zero = render(patch, &input, 59, 0);
    assert!(
        input
            .iter()
            .zip(&mix_zero)
            .all(|(&x, y)| y == &[x, x * -0.7])
    );
}

#[test]
fn rhythm_import_midi_and_bounce_round_trip() {
    let mut signal = vec![0.; 16000];
    for &offset in &[0, 4000, 11000] {
        signal[offset..offset + 120].fill(0.8);
    }
    let sample = Sample {
        rate: 8000,
        left: signal.clone(),
        right: signal,
    };
    let (mut lane, wave) = files::extract(&sample, Lane::default());
    assert!(wave.iter().any(|x| *x > 0.5));
    for i in 0..16 {
        assert_eq!(lane.steps[i].on, [0, 4, 11].contains(&i));
    }
    lane.steps[4].ratchets = 3;
    lane.steps[11].shape = Shape::Rise;
    let midi = files::midi(&lane, 120., 4., true);
    let song = os_smf::read(&midi).unwrap();
    let events = &song.tracks[0].events;
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event.kind, Kind::NoteOn { .. }))
            .count(),
        5
    );
    assert!(events.iter().any(|e| matches!(
        e.kind,
        Kind::Controller {
            number: 1,
            value: 120..=127,
            ..
        }
    )));
    let cc = os_smf::read(&files::midi(&lane, 120., 4., false)).unwrap();
    assert!(
        cc.tracks[0]
            .events
            .iter()
            .all(|event| !matches!(event.kind, Kind::NoteOn { .. } | Kind::NoteOff { .. }))
    );
    let file = std::env::temp_dir().join(format!("ml-time-rhythm-{}.wav", std::process::id()));
    let result =
        files::bounce(&file, &sample, Patch::default(), 0, 120., 4., [1000, 0]).and_then(|_| {
            let (loaded, _, _) =
                files::import(&file, Lane::default()).map_err(std::io::Error::other)?;
            assert_eq!(loaded.rate, 8000);
            assert_eq!(loaded.frames(), 16000);
            assert!(loaded.left[100..120].iter().any(|x| x.abs() > 0.5));
            Ok(())
        });
    let _ = std::fs::remove_file(file);
    result.unwrap();
}

#[test]
fn rhythm_editor_updates_state_undo_and_restores_legacy() {
    use lemon_small_fx::view::{Model, ViewState};
    struct ModelDefaults;
    impl Model for ModelDefaults {
        fn norm(&self, id: &str) -> f32 {
            if id == "mix" { 1. } else { 0. }
        }
        fn plain(&self, id: &str) -> f32 {
            if id == "mix" { 1000. } else { 0. }
        }
        fn text(&self, id: &str) -> String {
            match id {
                "mix" => "100%".into(),
                "output" => "+0.0 dB".into(),
                _ => String::new(),
            }
        }
    }
    let params = Arc::new(FxParams::new(&specs::TIME));
    let time = time::Time::default();
    let panel = time.panel(params.clone());
    let render = |label: &str| {
        for scale in [1., 1.5, 2.] {
            let (w, h) = time_view::SIZE;
            let mut canvas =
                Canvas::new((w as f32 * scale) as u32, (h as f32 * scale) as u32, scale).unwrap();
            panel
                .render(&mut canvas, &ModelDefaults, &ViewState::default(), "")
                .unwrap();
            if let Ok(path) = std::env::var("ML_TOOLS_RENDER_DIR") {
                canvas
                    .pixmap
                    .save_png(
                        std::path::Path::new(&path)
                            .join(format!("Time Shaper Rhythm {label} {scale}.png")),
                    )
                    .unwrap();
            }
        }
    };
    render("Pattern");
    assert!(panel.click(640., 137., None)); // Step 1 action menu
    render("Action menu");
    assert!(panel.click(655., 242., None)); // Grain
    assert_eq!(time.rhythm.read().lanes[0].steps[0].action, Action::Grain);
    assert!(panel.click(140., 134., None)); // Lane 1 mod handle
    assert!(panel.moved(240., 417.)); // Cutoff
    assert!(panel.release(None));
    assert_eq!(time.rhythm.read().lanes[0].route.target, Target::Cutoff);
    assert!(panel.click(363., 63., None)); // Undo
    assert_eq!(time.rhythm.read().lanes[0].route.target, Target::None);
    assert!(panel.click(420., 63., None)); // Redo
    assert_eq!(time.rhythm.read().lanes[0].route.target, Target::Cutoff);
    assert_eq!(panel.take_state_edits().len(), 4);
    assert!(panel.click(176., 63., None));
    render("Modulation");
    assert!(panel.click(278., 63., None));
    render("Effects");
    let state = time.plugin_params(params.clone()).serialize_fields();
    let rebuilt = time::Time::default();
    let rebuilt_params = rebuilt.plugin_params(params);
    rebuilt_params.deserialize_fields(&state);
    assert_eq!(rebuilt.rhythm.read(), time.rhythm.read());
    let mut previous = state;
    previous.remove(FIELD);
    rebuilt_params.deserialize_fields(&previous);
    assert!(!rebuilt.rhythm.enabled());
}

#[test]
fn rhythm_detail_two_bands_chaos_and_opt_in_output_capture() {
    let input = source(16000);
    let mut unity = Patch::default();
    unity.set_bands(2);
    for band in &mut unity.bands {
        band.bypass = true;
    }
    let output = render(unity, &input, 193, 1000);
    for (&source, pair) in input.iter().zip(&output) {
        assert!((source - pair[0]).abs() <= 1e-6);
    }
    let mut patch = Patch::default();
    patch.set_bands(2);
    patch.chaos_amount = 80;
    patch.chaos_scope = 31;
    patch.bands[0].cutoff = 75;
    patch.bands[0].filter = 2;
    patch.bands[1].grit = 22;
    patch.bands[1].depth = 45;
    patch.fx.ott = true;
    patch.fx.compressor = 70;
    patch.fx.heat_mode = 6;
    patch.fx.drive = 28;
    patch.fx.delay = 22;
    patch.fx.delay_feel = 2;
    patch.fx.delay_tone = 50;
    patch.fx.ping = false;
    patch.fx.reverb = 45;
    patch.fx.shimmer = 35;
    patch.fx.shimmer_pitch = -12;
    patch.fx.gated_room = true;
    patch.extra_routes[LANES][1] = Route {
        target: Target::Lfo2Rate,
        depth: 20,
        bipolar: true,
    };
    patch.extra_routes[LANES + 1][2] = Route {
        target: Target::Pan,
        depth: 30,
        bipolar: true,
    };
    let a = render(patch, &input, input.len(), 1000);
    let b = render(patch, &input, 149, 1000);
    for (a, b) in a.iter().zip(&b) {
        assert!(a.iter().all(|x| x.is_finite()));
        assert!((a[0] - b[0]).abs().max((a[1] - b[1]).abs()) < 2e-5);
    }
    let unchanged = render(
        Patch {
            chaos_amount: 0,
            ..patch
        },
        &input,
        149,
        1000,
    );
    assert_ne!(a, unchanged);
    let shared = super::time_rhythm::Shared::default();
    let mut left = input.clone();
    let mut right = input.clone();
    let mut engine = Engine::default();
    engine.prepare(8000.);
    engine.use_patch(patch);
    engine.process(
        &mut left[..1000],
        &mut right[..1000],
        120.,
        4.,
        [1000, 0],
        0,
        Some(&shared),
    );
    assert!(shared.capture.snapshot().is_none());
    shared.capture.set_armed(true);
    engine.process(
        &mut left[1000..],
        &mut right[1000..],
        120.,
        4.,
        [1000, 0],
        0,
        Some(&shared),
    );
    shared.capture.set_armed(false);
    let sample = shared.capture.snapshot().unwrap();
    assert_eq!(sample.rate, 8000);
    assert_eq!(sample.left, left[1000..]);
    assert_eq!(sample.right, right[1000..]);
}

#[test]
fn rhythm_detail_direct_gestures_commit_one_edit_and_restore_older_fields() {
    use lemon_small_fx::{
        editor::{Btn, Mods},
        view::{Model, ViewState},
    };
    struct Defaults;
    impl Model for Defaults {
        fn norm(&self, _: &str) -> f32 {
            0.
        }
        fn plain(&self, _: &str) -> f32 {
            0.
        }
        fn text(&self, _: &str) -> String {
            String::new()
        }
    }
    let time = time::Time::default();
    let editor = time.panel(Arc::new(FxParams::new(&specs::TIME)));
    let mut canvas = Canvas::new(836, 506, 1.).unwrap();
    editor
        .render(&mut canvas, &Defaults, &ViewState::default(), "")
        .unwrap();
    let initial = time.rhythm.read();
    let left = |x, y, mods| assert!(editor.pointer_down(x, y, Btn::Left, mods, false, None));
    left(179., 188., Mods::default());
    assert!(editor.moved(211., 188.));
    assert!(editor.release(None));
    assert!(time.rhythm.read().lanes[0].steps[0].ratchets > 1);
    left(
        179.,
        188.,
        Mods {
            shift: true,
            ..Default::default()
        },
    );
    assert!(editor.moved(192., 188.));
    assert!(editor.release(None));
    assert!(time.rhythm.read().lanes[0].steps[0].offset > 0);
    left(
        179.,
        188.,
        Mods {
            alt: true,
            ..Default::default()
        },
    );
    assert!(editor.moved(242., 188.));
    assert!(editor.release(None));
    let edited = time.rhythm.read();
    assert_eq!(edited.lanes[0].steps[0], edited.lanes[0].steps[1]);
    assert_eq!(editor.take_state_edits().len(), 3);
    assert!(editor.click(288., 351., None));
    assert_eq!(time.rhythm.read().band_count(), 2);

    let mut old = serde_json::to_value(initial).unwrap();
    for key in ["two_band", "chaos_amount", "chaos_scope", "extra_routes"] {
        old.as_object_mut().unwrap().remove(key);
    }
    old["multiband"] = true.into();
    for band in old["bands"].as_array_mut().unwrap() {
        for key in ["filter", "grit", "depth", "mix"] {
            band.as_object_mut().unwrap().remove(key);
        }
    }
    old["fx"] = serde_json::json!({"compressor":0,"upward":false,"drive":11,"delay":0,
        "delay_rate":3,"feedback":32,"shift":0,"reverb":0,"shimmer":0});
    time.rhythm.load(Some(&old.to_string()));
    let upgraded = time.rhythm.read();
    assert_eq!(upgraded.band_count(), 3);
    assert_eq!(upgraded.lanes, initial.lanes);
    assert_eq!(upgraded.fx.drive, 11);
    assert_eq!(upgraded.bands[0].mix, 100);
    assert!(upgraded.fx.ping);
}

#[cfg(windows)]
#[test]
fn rhythm_detail_export_drag_writes_standard_midi() {
    let bytes = files::midi(&Patch::default().lanes[0], 120., 4., true);
    let path = files::midi_for_drag(&bytes).unwrap();
    let saved = std::fs::read(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(saved, bytes);
    assert!(os_smf::read(&saved).is_ok());
}
