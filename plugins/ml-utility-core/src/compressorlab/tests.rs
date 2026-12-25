// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;

const RATE: f32 = 48000.;
const BLOCK: usize = 240;

fn tone(offset: usize) -> [f32; BLOCK] {
    std::array::from_fn(|i| {
        (std::f32::consts::TAU * 220. * (offset + i) as f32 / RATE).sin() * 0.65
    })
}

#[test]
fn adapters_match_both_pinned_donor_engines() {
    let mut fet = Fet::default();
    let mut opto = Opto::default();
    let fet_params = FxParams::new(Fet::SPEC);
    let opto_params = FxParams::new(Opto::SPEC);
    fet.prepare(RATE, &fet_params);
    opto.prepare(RATE, &opto_params);
    let mut reference_fet = fet::Compressor::new(RATE);
    let mut reference_opto = opto::Compressor::new(RATE);
    reference_fet.configure(&fet::Settings {
        input: 27., output: 26., attack: 3.6, release: 4.8, ..Default::default()
    });
    reference_opto.configure(opto::Settings {
        gain: 35., peak_reduction: 48., ..Default::default()
    });
    reference_opto.reset();
    for block in 0..80 {
        let input = tone(block * BLOCK);
        let right = input.map(|v| v * 0.7);
        let (mut l, mut r) = (input, right);
        let (mut reference_l, mut reference_r) = (input, right);
        reference_fet.process(&mut reference_l, &mut reference_r);
        fet.audio(&mut l, &mut r, &fet_params);
        assert_eq!((l, r), (reference_l, reference_r));
        let (mut l, mut r) = (input, right);
        let (mut reference_l, mut reference_r) = (input, right);
        reference_opto.process_block(&mut reference_l, &mut reference_r);
        opto.audio(&mut l, &mut r, &opto_params);
        assert_eq!((l, r), (reference_l, reference_r));
    }
    assert!(reference_fet.gr_db() < -0.5);
    assert!(reference_opto.gain_reduction_db(0) > 0.5);
    assert_eq!(fet.latency(), reference_fet.latency() as u32);
    fet.prepare(96000., &fet_params);
    assert_eq!(fet.latency(), 0);
}

#[test]
fn visible_meter_switch_parks_then_responds_without_affecting_audio() {
    let mut movement = Movement::default();
    movement.reset(0);
    movement.advance(0, -6., 14400);
    assert!((movement.needle.value() + 6.).abs() < 0.3);
    movement.advance(1, 0., 0);
    assert_eq!(movement.needle.value(), -20.);
    movement.advance(1, 0., 14400);
    assert!(movement.needle.value().abs() < 0.6);
    let reading = movement.reading.load(Ordering::Relaxed);
    assert_eq!(reading >> 32, 1);
    assert_eq!(f32::from_bits(reading as u32), movement.needle.value());

    let mut a = fet::Compressor::new(RATE);
    let mut b = fet::Compressor::new(RATE);
    let settings = fet::Settings {
        meter: fet::MeterMode::Plus4,
        ..Default::default()
    };
    b.configure(&settings);
    let input = tone(0);
    let (mut al, mut ar) = (input, input);
    let (mut bl, mut br) = (input, input);
    a.process(&mut al, &mut ar);
    b.process(&mut bl, &mut br);
    assert_eq!((al, ar), (bl, br));
}

#[test]
fn compressor_meter_faces_keep_ink_inside_the_frame_at_each_dpi() {
    use lemon_small_fx::{Shared, editor::{Btn, Logic, Mods}, view::Target};

    let pairs = [
        (Fet::SPEC, Fet::default().meter),
        (Opto::SPEC, Opto::default().meter),
    ];
    for (spec, meter) in pairs {
        let params = Arc::new(FxParams::new(spec));
        let mut shared = Shared::default();
        shared.extension = Some(meter.panel());
        let mut editor = Logic::new(spec, params, Arc::new(shared), None);
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let (w, h) = spec.size;
            let (width, height) = ((w as f32 * scale).round() as u32, (h as f32 * scale).round() as u32);
            let mut canvas = Canvas::new(width, height, scale).unwrap();
            let mut pixels = vec![0; (width * height) as usize];
            let palette = os_plugkit::palette();
            editor.paint(&mut canvas, &palette);
            for mode in 0..3 {
                let target = Target::Choice("meter".into(), mode);
                let bounds = editor.hits.iter().find(|h| h.t == target).unwrap().r;
                editor.down(bounds.cx(), bounds.cy(), Btn::Left, Mods::default(), false);
                assert_eq!(editor.vals.plain("meter"), mode as f32);
                let level = if mode == 0 { -5.0f32 } else { 1.0f32 };
                meter.reading.store(((mode as u64) << 32) | u64::from(level.to_bits()), Ordering::Relaxed);
                editor.paint(&mut canvas, &palette);
                canvas.copy_to_xrgb(&mut pixels);

                let mut visible_ink = 0;
                let x_min = (424.0 * scale).round() as usize;
                let x_max = (632.0 * scale).round() as usize;
                let y_min = (39.0 * scale).round() as usize;
                let y_max = (177.0 * scale).round() as usize;
                for y in y_min..y_max {
                    for x in x_min..x_max {
                        let ink = pixels[y * width as usize + x] & 0x00ff_ffff;
                        if matches!(ink, 0x3a3330 | 0x9f3828) {
                            assert!((52.0..169.0).contains(&(y as f32 / scale)),
                                "{} mode {mode} at {scale} scale, ink outside the padded face at {y}", spec.name);
                            visible_ink += 1;
                        }
                    }
                }
                assert!(visible_ink > 30, "{} mode {mode} at {scale} scale", spec.name);
                if scale == 1.0 && mode != 1 && let Some(dir) = std::env::var_os("ML_COMPRESSOR_METER_PNG") {
                    let label = if mode == 0 { "Gain reduction" } else { "Output VU" };
                    canvas.pixmap.save_png(std::path::Path::new(&dir).join(format!("{} - {label}.png", spec.name))).unwrap();
                }
            }
        }
    }
}
