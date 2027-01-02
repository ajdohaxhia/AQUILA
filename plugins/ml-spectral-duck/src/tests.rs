// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use std::f32::consts::TAU;

const RATE: u32 = 48_000;

fn tone(hz: f32, len: usize) -> Vec<f32> {
    (0..len).map(|i| (TAU * hz * i as f32 / RATE as f32).sin() * 0.5).collect()
}

fn gain_db(original: &[f32], rendered: &[f32]) -> f32 {
    let power = |xs: &[f32]| xs.iter().map(|x| x * x).sum::<f32>();
    10. * (power(rendered) / power(original)).log10()
}

fn render(target: &[f32], key: &[f32], opposite_phase: bool) -> Vec<f32> {
    let right_key = key.iter().map(|x| if opposite_phase { -*x } else { *x }).collect::<Vec<_>>();
    let mut left = target.to_vec();
    let mut right = target.to_vec();
    let mut dsp = Ducker::new(RATE as f32, Settings::default());
    dsp.process(&mut left, &mut right, Some((key, &right_key)));
    assert_eq!(left, right);
    left
}

#[test]
fn missing_key_is_bit_exact_even_immediately_after_ducking() {
    let input = tone(80., 24_000);
    let mut left = input.clone();
    let mut right = input.clone();
    let mut dsp = Ducker::new(RATE as f32, Settings::default());
    dsp.process(&mut left, &mut right, Some((&input, &input)));
    assert!(gain_db(&input[12_000..], &left[12_000..]) < -2.8);
    left.copy_from_slice(&input);
    right.copy_from_slice(&input);
    dsp.process(&mut left, &mut right, None);
    assert_eq!(left, input);
    assert_eq!(right, input);
    dsp.process(&mut left, &mut right, Some((&vec![0.; input.len()], &vec![0.; input.len()])));
    assert_eq!(left, input);
    assert_eq!(right, input);
}

#[test]
fn linked_stereo_detector_limits_cut_to_depth_and_leaves_distant_frequencies() {
    let input = tone(80., 48_000);
    let result = render(&input, &input, true);
    let gain = gain_db(&input[24_000..], &result[24_000..]);
    assert!((-3.05..=-2.90).contains(&gain), "{gain} dB");

    let distant = tone(1800., input.len());
    let result = render(&distant, &input, false);
    let gain = gain_db(&distant[24_000..], &result[24_000..]);
    assert!(gain.abs() < 0.1, "{gain} dB");

    let distant_key = tone(8000., input.len());
    let result = render(&input, &distant_key, false);
    let gain = gain_db(&input[24_000..], &result[24_000..]);
    assert!(gain.abs() < 0.1, "{gain} dB");
}

#[test]
fn attack_release_and_reset_follow_the_key() {
    let input = tone(80., 96_000);
    let key = input.iter().enumerate().map(|(i, &x)| if i < 48_000 { x } else { 0. }).collect::<Vec<_>>();
    let out = render(&input, &key, false);
    let gain_at = |start, end| gain_db(&input[start..end], &out[start..end]);
    assert!(gain_at(0, 600) > -2.);
    assert!(gain_at(42_000, 48_000) < -2.9);
    assert!(gain_at(48_000, 54_000) < -1.5);
    assert!(gain_at(90_000, 96_000).abs() < 0.1);

    let mut dsp = Ducker::new(RATE as f32, Settings::default());
    let mut left = input.clone();
    let mut right = input.clone();
    dsp.process(&mut left, &mut right, Some((&input, &input)));
    dsp.reset();
    left.copy_from_slice(&input);
    right.copy_from_slice(&input);
    let silence = vec![0.; input.len()];
    dsp.process(&mut left, &mut right, Some((&silence, &silence)));
    assert_eq!(left, input);
    assert_eq!(right, input);
}

#[test]
fn linked_clap_round_trips_the_proposal_state() {
    use os_engine::HostedEffect as _;
    use os_host::Plugin as _;

    let library = unsafe {
        os_clap::Library::from_entry(
            &LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void,
            std::path::Path::new("Spectral Duck.clap"),
        )
    }
    .unwrap();
    let descriptor = &library.plugins[0];
    assert_eq!(descriptor.name, "Spectral Duck");
    assert_eq!(descriptor.id, "com.aquila.studio.spectral-duck");
    let mut plugin = os_clap::Plugin::new(&library, &descriptor.id).unwrap();
    assert!(plugin.load_state(&preset_state(117., 1.7, -32., 9.)));
    assert!(plugin.activate(RATE));
    assert_eq!(plugin.param_count(), 6);
    let configured = plugin.save_state().unwrap();
    let value = |data: &[u8], id: &str| {
        let json: serde_json::Value = serde_json::from_slice(&data[8..]).unwrap();
        json["params"][id]["f32"].as_f64().unwrap()
    };
    assert!((value(&configured, "frequency") - 117.).abs() < 0.01);
    assert!((value(&configured, "width") - 1.7).abs() < 0.01);
    assert_eq!(value(&configured, "threshold"), -32.);
    assert_eq!(value(&configured, "depth"), 9.);

    let mut restored = os_clap::Plugin::new(&library, &descriptor.id).unwrap();
    assert!(restored.load_state(&configured));
    assert!(restored.activate(RATE));
    assert_eq!(restored.save_state().unwrap(), configured);

    // Verify the linked entry and CLAP host really deliver the auxiliary inputs.
    let tone = tone(117., 24_000);
    let mut left = tone.clone();
    let mut right = tone.clone();
    plugin.process_fx(RATE, &mut left, &mut right);
    assert_eq!(left, tone);
    assert_eq!(right, tone);
    plugin.process_fx_keyed(RATE, &mut left, &mut right, (&tone, &tone));
    let cut = gain_db(&tone[12_000..], &left[12_000..]);
    assert!((-9.1..=-8.5).contains(&cut), "as deep as it was asked for: {cut}");
    assert_eq!(left, right);
}
