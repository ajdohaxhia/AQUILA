// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use crate::dsp::{Freeze, Processor, Settings};
use std::f32::consts::TAU;

const RATE: f32 = 48_000.0;
const FREQ: f32 = 375.0;
const OTHER: f32 = 3000.0;
const SETTINGS: Settings = Settings {
    amount: 1.0,
    low_hz: 20.0,
    high_hz: 20_000.0,
    attack_ms: 2.0,
    release_ms: 65.0,
    pan: 0.0,
    mid_side: false,
    audition: false,
    freeze: false,
};

fn tone(freq: f32, frame: usize) -> f32 {
    (TAU * frame as f32 * freq / RATE).sin()
}

fn run(block: usize, settings: Settings, keyed: bool) -> (Vec<f32>, Vec<f32>) {
    let len = 96_000;
    let mut left: Vec<_> = (0..len)
        .map(|i| 0.2 * (tone(FREQ, i) + tone(OTHER, i)))
        .collect();
    let mut right: Vec<_> = left.iter().map(|&x| x * 0.5).collect();
    let key: Vec<_> = (0..len)
        .map(|i| if i < 48_000 { tone(FREQ, i) * 0.2 } else { 0.0 })
        .collect();
    let polarity: Vec<_> = key.iter().map(|&x| -x).collect();
    let mut processor = Processor::new(RATE);
    let freeze = Freeze::default();
    for start in (0..len).step_by(block) {
        let span = start..(start + block).min(len);
        processor.process(
            &mut left[span.clone()],
            &mut right[span.clone()],
            keyed.then(|| (&key[span.clone()], &polarity[span])),
            settings,
            &freeze,
        );
    }
    (left, right)
}

fn level(output: &[f32], range: std::ops::Range<usize>, freq: f32) -> f32 {
    let window = &output[range];
    let (a, b) = window
        .iter()
        .enumerate()
        .fold((0.0, 0.0), |(a, b), (i, &x)| {
            let (s, c) = (TAU * i as f32 * freq / RATE).sin_cos();
            (a + x * s, b + x * c)
        });
    2.0 * a.hypot(b) / window.len() as f32
}

#[test]
fn silent_key_and_zero_amount_are_exact_dry_with_reported_latency() {
    for rate in [8000.0, 44_100.0, RATE, 96_000.0, 192_000.0, 384_000.0] {
        let mut processor = Processor::new(rate);
        let delay = processor.latency();
        let size = delay + 71;
        for amount in [0.0, 1.0] {
            let mut l = vec![0.0; size];
            let mut r = l.clone();
            l[0] = 0.75;
            r[1] = -0.5;
            let source = if amount == 0.0 {
                vec![0.5; size]
            } else {
                vec![0.0; size]
            };
            processor.process(
                &mut l,
                &mut r,
                Some((&source, &source)),
                Settings { amount, ..SETTINGS },
                &Freeze::default(),
            );
            assert_eq!(l[delay], 0.75);
            assert_eq!(r[delay + 1], -0.5);
            assert_eq!(l.iter().filter(|&&x| x != 0.0).count(), 1);
            assert_eq!(r.iter().filter(|&&x| x != 0.0).count(), 1);
            processor.reset();
        }
    }
}

#[test]
fn matching_band_ducks_and_recovers_without_changing_stereo_balance() {
    let (left, right) = run(512, SETTINGS, true);
    let matching = level(&left, 24_000..36_000, FREQ);
    let unaffected = level(&left, 24_000..36_000, OTHER);
    let recovered = level(&left, 84_000..96_000, FREQ);
    assert!(matching < 0.05, "matching level {matching}");
    assert!(
        (unaffected - 0.2).abs() < 0.001,
        "unaffected level {unaffected}"
    );
    assert!(
        (recovered - 0.2).abs() < 0.001,
        "recovered level {recovered}"
    );
    assert!(
        left.iter()
            .zip(&right)
            .all(|(&l, &r)| l.is_finite() && r == l * 0.5)
    );
    assert_eq!((left, right), run(193, SETTINGS, true));
}

#[test]
fn low_and_high_cuts_exclude_the_key_band() {
    for settings in [
        Settings {
            low_hz: 700.0,
            ..SETTINGS
        },
        Settings {
            high_hz: 150.0,
            ..SETTINGS
        },
        Settings {
            low_hz: 4000.0,
            high_hz: 1000.0,
            ..SETTINGS
        },
    ] {
        let (l, _) = run(256, settings, true);
        let output = level(&l, 24_000..36_000, FREQ);
        assert!((output - 0.2).abs() < 0.001, "excluded band level {output}");
    }
}

#[test]
fn pan_preserves_the_unselected_stereo_lane_or_mid_side_component() {
    let (left, right) = run(
        512,
        Settings {
            pan: -1.0,
            ..SETTINGS
        },
        true,
    );
    assert!(level(&left, 24_000..36_000, FREQ) < 0.05);
    assert!((level(&right, 24_000..36_000, FREQ) - 0.1).abs() < 0.001);
    for pan in [-1.0, 1.0] {
        let (left, right) = run(
            512,
            Settings {
                pan,
                mid_side: true,
                ..SETTINGS
            },
            true,
        );
        let mid: Vec<_> = left
            .iter()
            .zip(&right)
            .map(|(l, r)| (l + r) * 0.5)
            .collect();
        let side: Vec<_> = left
            .iter()
            .zip(&right)
            .map(|(l, r)| (l - r) * 0.5)
            .collect();
        let mid = level(&mid, 24_000..36_000, FREQ);
        let side = level(&side, 24_000..36_000, FREQ);
        if pan < 0.0 {
            assert!(
                mid < 0.05 && (side - 0.05).abs() < 0.001,
                "mid {mid}, side {side}"
            );
        } else {
            assert!(
                side < 0.02 && (mid - 0.15).abs() < 0.001,
                "mid {mid}, side {side}"
            );
        }
    }
}

#[test]
fn audition_replaces_program_with_filtered_stereo_key() {
    let (left, right) = run(
        512,
        Settings {
            low_hz: 200.0,
            high_hz: 1000.0,
            audition: true,
            ..SETTINGS
        },
        true,
    );
    assert!((level(&left, 24_000..36_000, FREQ) - 0.2).abs() < 0.001);
    assert!(level(&left, 24_000..36_000, OTHER) < 0.001);
    assert!(
        left.iter()
            .zip(&right)
            .all(|(&l, &r)| (l + r).abs() < 0.00001 || (l.abs() < 0.00001 && r.abs() < 0.00001))
    );
    let (left, _) = run(
        512,
        Settings {
            low_hz: 900.0,
            audition: true,
            ..SETTINGS
        },
        true,
    );
    assert!(level(&left, 24_000..36_000, FREQ) < 0.001);
}

#[test]
fn freeze_holds_through_silence_reset_and_state_reload() {
    use nih_plug::prelude::Params;
    use os_plugkit::vals::Vals;
    let plugin = crate::Spacer::default();
    let mut processor = Processor::new(RATE);
    let signal: Vec<_> = (0..24_000).map(|i| tone(FREQ, i) * 0.2).collect();
    let mut left = signal.clone();
    let mut right = signal.clone();
    processor.process(
        &mut left,
        &mut right,
        Some((&signal, &signal)),
        SETTINGS,
        &plugin.params.freeze,
    );
    let mut vals = Vals::new(&*plugin.params, plugin.params.controls.live.clone(), None);
    vals.set("freeze", 1.0);
    let hold = Settings {
        freeze: true,
        ..SETTINGS
    };
    processor.process(&mut left, &mut right, None, hold, &plugin.params.freeze);
    let held = level(&left, 12_000..24_000, FREQ);
    assert!(held < 0.015, "{held}");

    let restored = crate::Spacer::default();
    restored
        .params
        .deserialize_fields(&plugin.params.serialize_fields());
    processor.reset();
    left.clone_from(&signal);
    right.clone_from(&signal);
    let new_range = Settings {
        low_hz: 1000.0,
        ..hold
    };
    processor.process(
        &mut left,
        &mut right,
        None,
        new_range,
        &restored.params.freeze,
    );
    let held_after_reopen = level(&left, 12_000..24_000, FREQ);
    assert!(held_after_reopen < 0.05, "{held_after_reopen}");
    for _ in 0..3 {
        left.clone_from(&signal);
        right.clone_from(&signal);
        processor.process(
            &mut left,
            &mut right,
            None,
            SETTINGS,
            &restored.params.freeze,
        );
    }
    assert!((level(&left, 12_000..24_000, FREQ) - 0.2).abs() < 0.001);
    assert!(restored.params.freeze.read().is_none());
}

#[test]
fn editor_displays_both_traces_and_exposes_the_advanced_controls() {
    use lemon_small_fx::{editor::Extension, view::ViewState};
    use os_plugkit::vals::Vals;

    let plugin = crate::Spacer::default();
    let vals = Vals::new(&*plugin.params, plugin.params.controls.live.clone(), None);
    let spec = &crate::panel::SPEC;
    let mut processor = Processor::new(RATE);
    let mut l = vec![0.0; 8192];
    let mut r = l.clone();
    let tone: Vec<_> = (0..l.len()).map(|i| tone(FREQ, i) * 0.2).collect();
    let settings = crate::panel::settings(std::array::from_fn(|i| plugin.params.controls.v(i)));
    processor.process(
        &mut l,
        &mut r,
        Some((&tone, &tone)),
        settings,
        &plugin.params.freeze,
    );

    for (width, height, scale) in [(708, 390, 1.0), (1062, 585, 1.5)] {
        let render = |advanced: bool| {
            let mut canvas = os_ui::Canvas::new(width, height, scale).unwrap();
            let hits = plugin
                .readings
                .render(&mut canvas, &vals, &ViewState::default(), "")
                .unwrap();
            let ids = hits.iter().map(|hit| hit.t.id()).collect::<Vec<_>>();
            assert_eq!(&ids[..4], ["amount", "low_cut", "high_cut", "freeze"]);
            if advanced {
                assert_eq!(
                    &ids[4..10],
                    ["attack", "release", "pan", "mode", "mode", "audition"]
                );
            } else {
                assert_eq!(ids.len(), 5);
            }
            assert!(hits.iter().all(|hit| hit.r.x >= 0.0
                && hit.r.y >= 0.0
                && hit.r.right() <= spec.size.0 as f32
                && hit.r.bottom() <= spec.size.1 as f32));
            canvas
        };
        plugin.readings.clear();
        let idle = render(false);
        plugin.readings.update(&processor);
        let active = render(false);
        let changes = (110..270)
            .flat_map(|y| (255..626).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let point = ((x as f32 * scale) as u32, (y as f32 * scale) as u32);
                idle.pixmap.pixel(point.0, point.1) != active.pixmap.pixel(point.0, point.1)
            })
            .count();
        assert!(changes > 200, "{changes} plot pixels changed at {scale}×");
        assert!(plugin.readings.click(610.0, 35.0, None));
        let advanced = render(true);
        assert!(plugin.readings.click(610.0, 35.0, None));
        if let Some(dir) = std::env::var_os("ML_SPACER_PREVIEWS") {
            let dir = std::path::PathBuf::from(dir);
            active
                .pixmap
                .save_png(dir.join(format!("ML Spacer {scale}x.png")))
                .unwrap();
            advanced
                .pixmap
                .save_png(dir.join(format!("ML Spacer Advanced {scale}x.png")))
                .unwrap();
        }
    }
}
