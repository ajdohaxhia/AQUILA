// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use lemon_small_fx::{editor::Extension, params::FxParams};
use nih_plug::prelude::*;
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
};
struct Alloc;
thread_local! {static COUNT:Cell<Option<usize>>=const{Cell::new(None)};}
#[global_allocator]
static ALLOC: Alloc = Alloc;
unsafe impl GlobalAlloc for Alloc {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        COUNT.with(|c| {
            if let Some(n) = c.get() {
                c.set(Some(n + 1))
            }
        });
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        COUNT.with(|c| {
            if let Some(n) = c.get() {
                c.set(Some(n + 1))
            }
        });
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        COUNT.with(|c| {
            if let Some(n) = c.get() {
                c.set(Some(n + 1))
            }
        });
        unsafe { System.realloc(p, l, n) }
    }
}
fn no_alloc(f: impl FnOnce()) {
    COUNT.with(|c| c.set(Some(0)));
    f();
    let n = COUNT.with(|c| c.replace(None).unwrap());
    assert_eq!(n, 0, "audio thread allocation or free");
}
fn set(p: &FxParams, i: usize, v: i32) {
    p.live.set(p.p[i].as_ptr(), p.p[i].preview_normalized(v));
}
fn energy(a: &[f32]) -> f64 {
    a.iter().map(|x| f64::from(*x).powi(2)).sum()
}
fn signal(n: usize) -> Vec<f32> {
    let mut seed = 17u32;
    (0..n)
        .map(|_| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed as i32 as f32 / i32::MAX as f32 * 0.1
        })
        .collect()
}
fn ir(rate: u32, n: usize) -> impulse::Impulse {
    let mut l = vec![0.; n];
    let mut r = l.clone();
    l[0] = 0.5;
    r[0] = 0.25;
    if n > 300 {
        l[237] = 0.2;
        r[257] = -0.15;
    }
    if n > 5000 {
        l[4901] = -0.1;
        r[4888] = 0.08;
    }
    impulse::Impulse {
        name: "Test IR".into(),
        rate,
        left: l,
        right: r,
    }
}
#[test]
fn convolution_matches_direct_reference_across_partitions_and_reset() {
    for rate in [44100, 48000, 96000, 192000] {
        let source = ir(rate, 6000);
        let mut c = convolver::Convolver::default();
        c.params.shared.replace(Some(source.clone()), false);
        set(&c.params.fx, 0, 1000);
        assert!(c.prepare(rate));
        let input = signal(8000);
        let mut left = input.clone();
        let mut right = input.clone();
        for (l, r) in left.chunks_mut(73).zip(right.chunks_mut(73)) {
            no_alloc(|| c.audio(l, r));
        }
        for (out, impulse) in [(&left, &source.left), (&right, &source.right)] {
            for i in 0..out.len() {
                let expected: f32 = impulse
                    .iter()
                    .enumerate()
                    .filter(|(_, v)| **v != 0.)
                    .map(|(j, h)| if i >= j { input[i - j] * h } else { 0. })
                    .sum();
                assert!(
                    (out[i] - expected).abs() < 2e-6,
                    "{rate} {i} {} {expected}",
                    out[i]
                );
            }
        }
        no_alloc(|| c.reset());
        left.fill(0.);
        right.fill(0.);
        no_alloc(|| c.audio(&mut left, &mut right));
        assert!(left.iter().chain(&right).all(|x| x.abs() < 1e-7));
        set(&c.params.fx, 0, 0);
        c.reset();
        left.copy_from_slice(&input);
        right.copy_from_slice(&input);
        c.audio(&mut left, &mut right);
        assert_eq!(left, input);
    }
}
#[test]
fn convolution_predelay_resample_and_tone() {
    let mut c = convolver::Convolver::default();
    let mut source = ir(48000, 4800);
    source.left.fill(0.);
    source.right.fill(0.);
    source.left[2400] = 0.5;
    source.right[2400] = 0.25;
    let resampled = source.at_rate(96000);
    let peak = resampled[0]
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
        .unwrap()
        .0;
    assert_eq!(peak, 4800);
    assert!((resampled[0].iter().sum::<f32>() - 0.5).abs() < 0.005);
    c.params.shared.replace(Some(source), false);
    set(&c.params.fx, 0, 1000);
    set(&c.params.fx, 1, 100);
    assert!(c.prepare(48000));
    let mut l = vec![0.; 4096];
    let mut r = l.clone();
    l[0] = 1.;
    r[0] = 1.;
    c.audio(&mut l, &mut r);
    assert!((l[2880] - 0.5).abs() < 1e-6);
    assert!((r[2880] - 0.25).abs() < 1e-6);
    set(&c.params.fx, 1, 0);
    set(&c.params.fx, 2, 200);
    set(&c.params.fx, 3, 2000);
    c.reset();
    l = signal(8192);
    r = l.clone();
    no_alloc(|| c.audio(&mut l, &mut r));
    assert!(l.iter().all(|v| v.is_finite()));
    assert!(energy(&l) > 0.);
}
fn wav() -> Vec<u8> {
    let mut b = b"RIFF".to_vec();
    b.extend(40u32.to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(1u16.to_le_bytes());
    b.extend(2u16.to_le_bytes());
    b.extend(48000u32.to_le_bytes());
    b.extend(192000u32.to_le_bytes());
    b.extend(4u16.to_le_bytes());
    b.extend(16u16.to_le_bytes());
    b.extend(b"data");
    b.extend(4u32.to_le_bytes());
    b.extend(16384i16.to_le_bytes());
    b.extend((-8192i16).to_le_bytes());
    b
}
#[test]
fn impulse_import_embedded_reload_undo_and_invalid_files() {
    let bytes = wav();
    let impulse = impulse::Impulse::decode(&bytes, "Stereo test.wav".into()).unwrap();
    assert_eq!(impulse.left, [0.5]);
    assert_eq!(impulse.right, [-0.25]);
    assert!(impulse::Impulse::decode(&bytes[..30], "bad".into()).is_err());
    let mut bad = bytes.clone();
    bad[32] = 0;
    assert!(impulse::Impulse::decode(&bad, "bad".into()).is_err());
    let saved = impulse.save();
    let restore = impulse::Impulse::load(&saved).unwrap();
    assert_eq!(restore.left, impulse.left);
    let mut c = convolver::Convolver::default();
    let panel = convolver::Panel {
        shared: c.params.shared.clone(),
    };
    let before = c.params.serialize_fields();
    c.params.shared.replace(Some(impulse), true);
    let changes = panel.take_state_edits();
    assert_eq!(changes.len(), 1);
    let patch: serde_json::Value = serde_json::from_str(&changes[0]).unwrap();
    assert_eq!(patch["fields"]["impulse"], "null");
    let state = c.params.serialize_fields();
    c.params.deserialize_fields(&before);
    assert!(panel.take_state_edits().is_empty());
    assert_eq!(c.params.serialize_fields(), before);
    c.params.deserialize_fields(&state);
    assert_eq!(c.params.serialize_fields(), state);
    set(&c.params.fx, 0, 1000);
    assert!(c.prepare(48000));
    let mut l = [1., 0., 0.];
    let mut r = l;
    no_alloc(|| c.audio(&mut l, &mut r));
    assert!((l[0] - 0.5).abs() < 1e-6);
    assert!((r[0] + 0.25).abs() < 1e-6);
}
#[test]
fn live_ir_replacement_does_not_allocate_or_destroy_on_audio_thread() {
    let mut c = convolver::Convolver::default();
    set(&c.params.fx, 0, 1000);
    c.prepare(48000);
    for generation in 0..5 {
        let mut source = ir(48000, 10);
        source.left[0] = generation as f32 * 0.1;
        source.right[0] = source.left[0];
        c.params.shared.replace(Some(source), true);
        std::thread::sleep(std::time::Duration::from_millis(60));
        let mut l = [0.1; 2048];
        let mut r = l;
        no_alloc(|| c.audio(&mut l, &mut r));
        assert!(l.iter().all(|v| v.is_finite() && v.abs() <= 0.101));
    }
    // A busy computer prepares the last one later.
    let last = (0..200).any(|_| {
        std::thread::sleep(std::time::Duration::from_millis(40));
        let mut l = [0.1; 2048];
        let mut r = l;
        no_alloc(|| c.audio(&mut l, &mut r));
        (l[2047] - 0.04).abs() < 1e-5
    });
    assert!(last, "the last impulse is heard");
}
#[test]
fn vocoder_carrier_modulator_routing_and_automation() {
    for rate in [8000., 44100., 48000., 96000., 192000.] {
        let mut v = vocoder::Vocoder::default();
        set(&v.params, 9, 0);
        v.prepare(rate);
        let input = signal(8192);
        let mut l = input.clone();
        let mut r = l.clone();
        no_alloc(|| v.audio(&mut l, &mut r, None));
        assert!(energy(&l) > 1e-6);
        assert_eq!(l, r);
        no_alloc(|| v.reset());
        l.fill(0.);
        r.fill(0.);
        v.audio(&mut l, &mut r, None);
        assert_eq!(energy(&l), 0.);
        set(&v.params, 0, 1);
        set(&v.params, 6, 0);
        v.reset();
        l.copy_from_slice(&input);
        r.copy_from_slice(&input);
        v.audio(&mut l, &mut r, None);
        assert_eq!(
            energy(&l),
            0.,
            "no carrier without sibilance must be silent"
        );
        let carrier = signal(8192);
        let silent = vec![0.; 8192];
        v.reset();
        l.copy_from_slice(&input);
        r.copy_from_slice(&input);
        no_alloc(|| v.audio(&mut l, &mut r, Some((&carrier, &silent))));
        assert!(energy(&l) > 1e-6);
        assert_eq!(energy(&r), 0.);
        for step in 0..24 {
            set(&v.params, 0, step % 2);
            set(&v.params, 2, step % 2);
            set(&v.params, 3, if step % 2 == 0 { 50 } else { 1000 });
            set(&v.params, 4, if step % 2 == 0 { 0 } else { 1000 });
            set(&v.params, 5, if step % 2 == 0 { 0 } else { 1000 });
            l.copy_from_slice(&input);
            r.copy_from_slice(&input);
            no_alloc(|| v.audio(&mut l, &mut r, Some((&carrier, &carrier))));
            assert!(l.iter().all(|x| x.is_finite() && x.abs() <= 1.001));
        }
        set(&v.params, 7, 0);
        v.reset();
        l.copy_from_slice(&input);
        r.copy_from_slice(&input);
        v.audio(&mut l, &mut r, None);
        assert_eq!(l, input);
    }
}
mod a {
    type Effect = super::convolver::Convolver;
    os_plugkit::linked_clap_entry!(Effect);
}
mod b {
    type Effect = super::vocoder::Vocoder;
    os_plugkit::linked_clap_entry!(Effect);
}
#[test]
fn actual_host_state_and_sidechain() {
    use os_engine::HostedEffect as _;
    use os_host::Plugin as _;
    for (entry, name) in [
        (&a::LINKED_CLAP_ENTRY, "ML Space"),
        (&b::LINKED_CLAP_ENTRY, "ML Vocoder"),
    ] {
        let lib = unsafe {
            os_clap::Library::from_entry(
                entry as *const _ as *const std::ffi::c_void,
                std::path::Path::new("ML space.clap"),
            )
        }
        .unwrap();
        assert_eq!(lib.plugins[0].name, name);
        let mut p = os_clap::Plugin::new(&lib, &lib.plugins[0].id).unwrap();
        assert!(p.activate(48000));
        assert_eq!(p.latency(), 0);
        let id = p.param_info(0).unwrap().id;
        p.set_param(id, 1.);
        if name == "ML Vocoder" {
            p.set_param(p.param_info(6).unwrap().id, 0.);
        }
        let mut l = signal(4096);
        let mut r = l.clone();
        let key = signal(4096);
        let silent = vec![0.; 4096];
        p.process_fx_keyed(48000, &mut l, &mut r, (&key, &silent));
        p.idle();
        assert!(energy(&l) > 1e-6);
        if name == "ML Vocoder" {
            assert_eq!(energy(&r), 0., "host must preserve stereo carrier routing");
        }
        let saved = p.save_state().unwrap();
        let mut restored = os_clap::Plugin::new(&lib, &lib.plugins[0].id).unwrap();
        assert!(restored.load_state(&saved));
        assert!(restored.activate(48000));
        assert_eq!(restored.param_value(id), p.param_value(id));
    }
}
#[test]
fn editor_controls_and_actual_renders() {
    struct Model(&'static lemon_small_fx::Spec);
    impl lemon_small_fx::view::Model for Model {
        fn norm(&self, id: &str) -> f32 {
            let s = &self.0.settings[self.0.index(id).unwrap()];
            (s.start - s.range.0) as f32 / (s.range.1 - s.range.0) as f32
        }
        fn plain(&self, id: &str) -> f32 {
            self.0.settings[self.0.index(id).unwrap()].start as f32
        }
        fn text(&self, id: &str) -> String {
            let i = self.0.index(id).unwrap();
            (self.0.text)(i, self.0.settings[i].start)
        }
    }
    for spec in [&specs::CONVOLVER, &specs::VOCODER] {
        for (i, s) in spec.settings.iter().enumerate() {
            for v in [s.range.0, s.start, s.range.1] {
                assert_eq!(
                    (spec.parse)(i, &(spec.text)(i, v)),
                    Some(v),
                    "{} {}",
                    spec.name,
                    s.id
                );
            }
        }
        let c = convolver::Convolver::default();
        let mut v = vocoder::Vocoder::default();
        let panel: Box<dyn Extension> = if spec.name == "ML Space" {
            Box::new(convolver::Panel {
                shared: c.params.shared.clone(),
            })
        } else {
            Box::new(vocoder::Panel::new(v.params.clone(), v.readings.clone()))
        };
        if let Ok(dir) = std::env::var("ML_TOOLS_RENDER_DIR") {
            for scale in [1., 1.5, 2.] {
                let mut canvas = os_ui::Canvas::new(
                    (spec.size.0 as f32 * scale) as u32,
                    (spec.size.1 as f32 * scale) as u32,
                    scale,
                )
                .unwrap();
                let model = Model(spec);
                if spec.name == "ML Vocoder" {
                    v.prepare(48000.);
                    if scale == 1. {
                        panel.click(995. * 1008. / 1536., 35. * 1008. / 1536., None);
                    }
                    // Synthetic vowel with a low fundamental and three formant peaks.
                    let mut l: Vec<f32> = (0..8192)
                        .map(|i| {
                            let phase = i as f32 * std::f32::consts::TAU * 120. / 48000.;
                            (1..=92)
                                .map(|k| {
                                    let hz = k as f32 * 120.;
                                    let gain = 0.024 / (k as f32).sqrt()
                                        + [320., 1240., 2850.]
                                            .iter()
                                            .map(|&center| {
                                                0.044 * (-((hz - center) / 190.).powi(2)).exp()
                                            })
                                            .sum::<f32>();
                                    gain * (phase * k as f32 + k as f32 * k as f32).sin()
                                })
                                .sum()
                        })
                        .collect();
                    let mut r = l.clone();
                    v.audio(&mut l, &mut r, None);
                }
                if let Some(hits) = panel.render(&mut canvas, &model, &Default::default(), "") {
                    assert!(hits.len() >= 7);
                } else {
                    let hits = lemon_small_fx::view::paint(
                        spec,
                        &mut canvas,
                        &os_theme::Palette::default(),
                        &model,
                        &Default::default(),
                        "",
                    );
                    assert!(hits.len() >= spec.settings.len());
                    panel.paint(&mut canvas, &model);
                }
                canvas
                    .pixmap
                    .save_png(std::path::Path::new(&dir).join(format!("{} {scale}.png", spec.name)))
                    .unwrap();
            }
        }
    }
}

#[test]
fn factory_spaces_have_distinct_finite_stereo_responses() {
    let mut names=std::collections::HashSet::new();
    for family in 0..6 {
        for variant in 0..4 {
            let ir=impulse::Impulse::factory(family,variant);
            assert!(names.insert(ir.name));
            assert!(!ir.left.is_empty() && ir.left.len()==ir.right.len());
            assert_ne!(ir.left,ir.right);
            assert!(ir.left.iter().chain(&ir.right).all(|x|x.is_finite()));
        }
    }
}

#[test]
fn vocoder_engines_freeze_reset_and_alignment() {
    for rate in [8000., 44100., 48000., 96000., 192000.] {
        let mut v = vocoder::Vocoder::default();
        v.prepare(rate);
        for engine in [1, 2] {
            for res in [0, 1] {
                for (i, n) in [
                    (9, engine),
                    (11, res),
                    (17, 0),
                    (7, 1000),
                    (23, 10),
                    (19, 3),
                    (15, 0),
                ] {
                    set(&v.params, i, n);
                }
                no_alloc(|| v.reset());
                let mut l = signal(8192);
                let mut r = l.clone();
                no_alloc(|| v.audio(&mut l, &mut r, None));
                assert!(energy(&l) > 1e-6 && energy(&r) > 1e-6);
                set(&v.params, 17, 1);
                l.fill(0.);
                r.fill(0.);
                no_alloc(|| v.audio(&mut l, &mut r, None));
                assert!(
                    energy(&l[4096..]) > 1e-6,
                    "frozen vowel lost {rate} {engine}"
                );
                set(&v.params, 17, 0);
                set(&v.params, 7, 0);
                no_alloc(|| v.reset());
                l.fill(0.);
                r.fill(0.);
                l[0] = 0.5;
                no_alloc(|| v.audio(&mut l, &mut r, None));
                assert_eq!(l[if engine == 2 { 512 } else { 0 }], 0.5);
                assert_eq!(energy(&l), 0.25);
            }
        }
    }
}

#[test]
fn vocoder_clap_piano_roll_chords_sustain_and_recall() {
    use os_engine::{HostedEffect as _, instrument::MidiEvent};
    use os_host::Plugin as _;
    let lib = unsafe {
        os_clap::Library::from_entry(
            &b::LINKED_CLAP_ENTRY as *const _ as *const std::ffi::c_void,
            std::path::Path::new("ML Vocoder.clap"),
        )
    }
    .unwrap();
    let mut fx = os_clap::Plugin::new(&lib, &lib.plugins[0].id).unwrap();
    assert!(fx.activate(48000));
    let source = fx.param_info(10).unwrap().id;
    let chord = fx.param_info(23).unwrap().id;
    fx.set_param(source, 0.5);
    fx.set_param(chord, 10. / 17.);
    let run = |fx: &mut os_clap::Plugin| {
        let mut l = signal(1024);
        let mut r = l.clone();
        fx.process_fx(48000, &mut l, &mut r);
        fx.idle();
        l
    };
    assert_eq!(energy(&run(&mut fx)), 0.);
    fx.route_midi_fx(MidiEvent {
        offset: 320,
        bytes: [0x90, 60, 115],
    });
    let audio = run(&mut fx);
    assert_eq!(energy(&audio[..320]), 0.);
    assert!(energy(&audio[320..]) > 1e-6);
    fx.route_midi_fx(MidiEvent {
        offset: 0,
        bytes: [0xb0, 64, 127],
    });
    fx.route_midi_fx(MidiEvent {
        offset: 7,
        bytes: [0x80, 60, 0],
    });
    for _ in 0..15 {
        run(&mut fx);
    }
    assert!(energy(&run(&mut fx)) > 1e-6);
    fx.route_midi_fx(MidiEvent {
        offset: 0,
        bytes: [0xb0, 64, 0],
    });
    for _ in 0..24 {
        run(&mut fx);
    }
    assert!(energy(&run(&mut fx)) < 1e-8);
    let saved = fx.save_state().unwrap();
    let mut restored = os_clap::Plugin::new(&lib, &lib.plugins[0].id).unwrap();
    assert!(restored.load_state(&saved));
    assert!(restored.activate(48000));
    for id in [chord, source] {
        assert_eq!(restored.param_value(id), fx.param_value(id));
    }
    assert_eq!(energy(&run(&mut restored)), 0.);
    restored.route_midi_fx(MidiEvent {
        offset: 0,
        bytes: [0x90, 60, 127],
    });
    assert!(energy(&run(&mut restored)) > 1e-6);
}
