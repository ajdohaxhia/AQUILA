// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use lemon_small_fx::{
    editor::Extension,
    view::{Model, Target, ViewState},
};
use os_host::{Format, Library};
use std::path::Path;

fn defaults<V: Voice>() -> [i32; crate::PARAM_COUNT] {
    settings(&FxParams::new(V::SPEC))
}

fn tone(rate: usize, hz: f32, volume: f32) -> Vec<f32> {
    (0..rate / 2)
        .map(|i| (std::f32::consts::TAU * hz * i as f32 / rate as f32).sin() * volume)
        .collect()
}

fn energy(samples: &[f32]) -> f32 {
    (samples.iter().map(|x| x * x).sum::<f32>() / samples.len() as f32).sqrt()
}

fn render(
    channel: Channel,
    rate: u32,
    p: &[i32; crate::PARAM_COUNT],
    left: &[f32],
    right: &[f32],
) -> (Vec<f32>, Vec<f32>) {
    let (mut l, mut r) = (left.to_vec(), right.to_vec());
    let mut engine = dsp::Engine::new(channel, rate as f32);
    for (l, r) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
        engine.process(l, r, p, false, Some(120.0));
    }
    assert!(l.iter().chain(&r).all(|x| x.is_finite() && x.abs() < 32.0));
    (l, r)
}

#[test]
fn profiles_and_processing_modes_audibly_change_the_signal() {
    let source = tone(48000, 115.0, 0.26);
    for (channel, mut p, count) in [
        (Channel::Guitar, defaults::<Guitars>(), 4),
        (Channel::Drum, defaults::<Drums>(), 6),
    ] {
        let mut previous: Vec<Vec<f32>> = Vec::new();
        for mode in 0..count {
            p[16] = mode;
            if channel == Channel::Guitar {
                p[17] = 1;
            }
            let (left, _) = render(channel, 48000, &p, &source, &source);
            assert!(energy(&left) > 0.001);
            for earlier in &previous {
                let difference: Vec<_> = left
                    .iter()
                    .zip(earlier)
                    .map(|(a, b): (&f32, &f32)| a - b)
                    .collect();
                assert!(energy(&difference) > 0.0007);
            }
            previous.push(left);
        }
    }

    let mut p = defaults::<Vocals>();
    let (base, _) = render(Channel::Vocal, 48000, &p, &source, &source);
    p[4] = 75;
    let (boost, _) = render(Channel::Vocal, 48000, &p, &source, &source);
    assert!(energy(&boost) > energy(&base) * 1.15);
    p[5] = 0;
    let (bypassed, _) = render(Channel::Vocal, 48000, &p, &source, &source);
    assert_ne!(boost, bypassed);
}

#[test]
fn cleanup_reduces_a_resonance_while_preserving_the_body_of_both_sources() {
    let ring = tone(48000, 3300., 0.26);
    let body = tone(48000, 210., 0.10);
    let mixed = ring.iter().zip(&body).map(|(ring, body)| ring + body).collect::<Vec<_>>();
    for (channel, mut settings, index) in [
        (Channel::Vocal, defaults::<Vocals>(), 19),
        (Channel::Guitar, defaults::<Guitars>(), 18),
    ] {
        settings[9] = 0;
        settings[11] = 0;
        settings[13] = 0;
        settings[15] = 0;
        let dry = render(channel, 48000, &settings, &mixed, &mixed).0;
        settings[index] = 80;
        let wet = render(channel, 48000, &settings, &mixed, &mixed).0;
        let energy_at = |signal: &[f32], hz: f32| {
            signal[12000..].iter().enumerate().fold([0.; 2], |[s, c], (i, &x)| {
                let (sin, cos) = (std::f32::consts::TAU * hz * i as f32 / 48000.).sin_cos();
                [s + x * sin, c + x * cos]
            }).into_iter().map(|x| x * x).sum::<f32>()
        };
        let ring_ratio = energy_at(&wet, 3300.) / energy_at(&dry, 3300.);
        let body_ratio = energy_at(&wet, 210.) / energy_at(&dry, 210.);
        eprintln!("{} resonance {:.2} dB, body {:.2} dB",
            if channel == Channel::Vocal { VOCALS } else { GUITARS },
            10. * ring_ratio.log10(), 10. * body_ratio.log10());
        assert!(ring_ratio < 0.45, "resonance energy ratio {ring_ratio}");
        assert!((0.85..1.15).contains(&body_ratio), "body energy ratio {body_ratio}");
    }
}

#[test]
fn stereo_mono_balance_and_drum_polarity_work() {
    let signal = tone(44100, 185.0, 0.1);
    let silence = vec![0.0; signal.len()];
    let mut p = defaults::<Drums>();
    p[11] = 0;
    let (l, r) = render(Channel::Drum, 44100, &p, &signal, &silence);
    assert!(energy(&l) > 0.01);
    assert_eq!(energy(&r), 0.0);
    p[17] = 1;
    let (inverted, _) = render(Channel::Drum, 44100, &p, &signal, &silence);
    assert!(inverted.iter().zip(&l).all(|(a, b)| (a + b).abs() < 1e-6));
    p[3] = 1;
    let (l, r) = render(Channel::Drum, 44100, &p, &signal, &silence);
    assert_eq!(l, r);
}

#[test]
fn channel_strip_meters_track_each_side_and_report_reduction_before_makeup() {
    let rate = 48_000.0;
    for (channel, mut params) in [
        (Channel::Vocal, defaults::<Vocals>()),
        (Channel::Guitar, defaults::<Guitars>()),
        (Channel::Drum, defaults::<Drums>()),
    ] {
        let mut engine = dsp::Engine::new(channel, rate);
        params[9] = 3;
        params[8] = 85;
        for i in [11, 13, 15] { params[i] = 0; }
        if channel == Channel::Vocal { params[17] = 1; }
        let mut left = tone(rate as usize, 125.0, 0.7);
        let mut right = vec![0.0; left.len()];
        let meter = engine.process(&mut left, &mut right, &params, false, None);
        assert!(meter.input[0] > 0.69 && meter.input[1] == 0.0);
        let peak = left.iter().map(|x| x.abs()).fold(0.0, f32::max);
        assert_eq!(meter.output, [peak, 0.0]);
        assert!(meter.compression > 0.0 && meter.compression < 0.65);
        engine.reset();
        params[9] = 0;
        let meter = engine.process(&mut left, &mut right, &params, false, None);
        assert_eq!(meter.compression, 1.0);
    }
}

#[test]
fn tempo_echo_is_a_quarter_at_120_bpm_and_cowbell_enables_it() {
    let rate = 48000;
    let mut signal = vec![0.0; rate];
    signal[1024] = 0.2;
    let mut p = defaults::<Drums>();
    for selector in [5, 7, 9, 11, 15] {
        p[selector] = 0;
    }
    p[12] = 100;
    p[13] = 3;
    let (kick, _) = render(Channel::Drum, rate as u32, &p, &signal, &signal);
    assert!(energy(&kick[24800..25500]) < 0.000001);
    p[16] = 5;
    let (enabled, _) = render(Channel::Drum, rate as u32, &p, &signal, &signal);
    p[13] = 0;
    let (disabled, _) = render(Channel::Drum, rate as u32, &p, &signal, &signal);
    let onset = enabled
        .iter()
        .zip(disabled)
        .enumerate()
        .find(|(_, (a, b))| (*a - b).abs() > 0.00001)
        .unwrap()
        .0;
    assert_eq!(onset, 1024 + rate / 2);
}

#[test]
fn vocal_ping_pong_alternates_and_vocal_reduction_targets_its_band() {
    let rate = 48000;
    let mut p = defaults::<Vocals>();
    for selector in [5, 7, 9, 11, 15] { p[selector] = 0; }
    p[12] = 100;
    p[13] = 2;
    p[16] = 2;
    let mut impulse = vec![0.0; rate];
    impulse[1024] = 0.6;
    let (left, right) = render(Channel::Vocal, rate as u32, &p, &impulse, &impulse);
    assert!(energy(&left[13024..13088]) > 0.001 && energy(&right[13024..13088]) < 0.00001);
    assert!(energy(&right[25024..25088]) > 0.0001 && energy(&left[25024..25088]) < 0.00001);

    p[13] = 0;
    for (control, center) in [(18, 7200.0), (19, 2500.0), (19, 5100.0)] {
        let low = tone(rate, 180.0, 0.25);
        for amplitude in [0.012, 0.25] {
            let focused = tone(rate, center, amplitude);
            p[control] = 0;
            let (reference, _) = render(Channel::Vocal, rate as u32, &p, &focused, &focused);
            p[control] = 100;
            let (processed, _) = render(Channel::Vocal, rate as u32, &p, &focused, &focused);
            let ratio = energy(&processed[4000..]) / energy(&reference[4000..]);
            assert!(ratio < 0.65, "control {control}, {center} Hz at {amplitude}: {ratio}");
        }
        let (unaffected, _) = render(Channel::Vocal, rate as u32, &p, &low, &low);
        assert!(energy(&unaffected[4000..]) > 0.94 * energy(&low[4000..]));
        p[control] = 0;
    }

    p[9] = 2;
    p[8] = 60;
    let steady = vec![0.5; rate * 2];
    let (manual, _) = render(Channel::Vocal, rate as u32, &p, &steady, &steady);
    p[17] = 1;
    let (auto, _) = render(Channel::Vocal, rate as u32, &p, &steady, &steady);
    assert!(energy(&manual[rate..]) < energy(&steady[rate..]));
    assert!(energy(&auto[rate..]) > energy(&manual[rate..]) * 1.05);
    assert!(energy(&auto[rate..]) > energy(&steady[rate..]));
}

#[test]
fn all_linked_entries_restore_automatable_parameters_and_render() {
    let entries: [(&str, *const std::ffi::c_void); 3] = [
        (VOCALS, &vocals::LINKED_CLAP_ENTRY as *const _ as _),
        (GUITARS, &guitars::LINKED_CLAP_ENTRY as *const _ as _),
        (DRUM_MIX, &drum_mix::LINKED_CLAP_ENTRY as *const _ as _),
    ];
    for (name, entry) in entries {
        let library =
            unsafe { os_clap::Library::from_entry(entry, Path::new("ml-channel-mix.clap")) }
                .unwrap();
        let desc = &library.plugins[0];
        assert_eq!((desc.name.as_str(), desc.format), (name, Format::Clap));
        let instance = library.clone().create(&desc.id).unwrap();
        let mut fx = instance.lock().unwrap();
        assert!(fx.has_editor() && fx.activate(48000));
        let parameter = (0..fx.param_count())
            .filter_map(|i| fx.param_info(i))
            .find(|p| p.name == "Output")
            .unwrap();
        assert!(fx.set_param(parameter.id, 0.8));
        let deharsh = (0..fx.param_count())
            .filter_map(|i| fx.param_info(i))
            .find(|p| p.name == "De-harsh");
        assert_eq!(deharsh.is_some(), name != DRUM_MIX);
        if let Some(p) = &deharsh {
            assert!(p.automatable && fx.set_param(p.id, 0.6));
            assert_eq!(fx.latency(), 0);
        }
        let mut left = tone(48000, 420.0, 0.2);
        let mut right = left.clone();
        let before = left.clone();
        for (l, r) in left.chunks_mut(128).zip(right.chunks_mut(128)) {
            fx.process_fx(48000, l, r);
        }
        assert_ne!(left, before);
        let blob = fx.save_state().unwrap();
        let copy = library.clone().create(&desc.id).unwrap();
        let mut copy = copy.lock().unwrap();
        assert!(copy.load_state(&blob));
        if let Some(p) = &deharsh {
            assert!((copy.param_value(p.id).unwrap() - 0.6).abs() < 0.00001);
        }
        assert!(
            (copy.param_value(parameter.id).unwrap() - fx.param_value(parameter.id).unwrap()).abs()
                < 0.00001
        );
    }
}

struct ReadModel(Arc<FxParams>, Option<i32>);
impl Model for ReadModel {
    fn norm(&self, id: &str) -> f32 {
        let index = self.0.spec.index(id).unwrap();
        self.0.p[index].preview_normalized(self.plain(id) as i32)
    }
    fn plain(&self, id: &str) -> f32 {
        if id == "drum_mode"
            && let Some(mode) = self.1
        {
            return mode as f32;
        }
        self.0.v(self.0.spec.index(id).unwrap()) as f32
    }
    fn text(&self, id: &str) -> String {
        (self.0.spec.text)(self.0.spec.index(id).unwrap(), self.plain(id) as i32)
    }
}

#[test]
fn editor_draws_all_controls_and_exchanges_gate_for_cowbell_echo() {
    for (channel, spec) in [
        (Channel::Vocal, Vocals::SPEC),
        (Channel::Guitar, Guitars::SPEC),
        (Channel::Drum, Drums::SPEC),
    ] {
        let panel = panel::Panel::new(channel, spec);
        for mode in if channel == Channel::Drum {
            &[None, Some(5)][..]
        } else {
            &[None][..]
        } {
            let model = ReadModel(panel.params.clone(), *mode);
            let mut canvas = os_ui::Canvas::new(spec.size.0, spec.size.1, 1.0).unwrap();
            let hits = panel
                .render(&mut canvas, &model, &ViewState::default(), "")
                .unwrap();
            let expected = spec.settings.iter().filter(|s| {
                channel != Channel::Drum
                    || if mode.is_some() {
                        !s.id.starts_with("gate")
                    } else {
                        !s.id.starts_with("delay")
                    }
            });
            for s in expected {
                assert!(hits.iter().any(|h| h.t.id() == s.id), "{}", s.id);
            }
            assert!(hits.iter().all(|h| h.r.x >= 0.0
                && h.r.y >= 0.0
                && h.r.right() <= spec.size.0 as f32
                && h.r.bottom() <= spec.size.1 as f32));
            let faders: Vec<_> = hits.iter().filter(|h| matches!(h.t, Target::Fader(_, _))).collect();
            assert!(faders.iter().all(|h| (h.r.bottom() - faders[0].r.bottom()).abs() < 0.01));
            let last_row = hits.iter().filter(|h| matches!(&h.t, Target::Choice(id, _) if id == "input_mode"))
                .map(|h| h.r.y).next().unwrap();
            for hit in hits.iter().filter(|h| matches!(h.t, Target::Choice(_, _)) && h.r.y > last_row - 75.0) {
                let row = (last_row - hit.r.y) / 25.0;
                assert!((row - row.round()).abs() < 0.01, "unbalanced row for {:?}", hit.t);
            }
            for (i, a) in hits.iter().enumerate() {
                for b in &hits[i + 1..] {
                    assert!(a.r.right() <= b.r.x || b.r.right() <= a.r.x
                        || a.r.bottom() <= b.r.y || b.r.bottom() <= a.r.y,
                        "overlapping controls for {channel_name}: {:?} and {:?}", a.t, b.t,
                        channel_name = spec.name);
                }
            }
            assert_eq!(
                hits.iter()
                    .filter(|h| matches!(h.t, Target::Knob(_) | Target::Fader(_, _)))
                    .count(),
                match channel { Channel::Drum => 8, Channel::Guitar => 10, Channel::Vocal => 11 }
            );
            if let Some(dir) = std::env::var_os("ML_CHANNEL_MIX_TEST_IMAGES") {
                let rate = 48_000.0;
                let mut engine = dsp::Engine::new(channel, rate);
                let mut left = tone(rate as usize, 141.0, 0.63);
                let mut right = tone(rate as usize, 193.0, 0.46);
                let mut values = settings(&panel.params);
                if let Some(mode) = mode { values[16] = *mode; }
                let frame = engine.process(&mut left, &mut right, &values, false, Some(120.0));
                panel.meters.update(frame, left.len(), rate);
                panel.render(&mut canvas, &model, &ViewState::default(), "").unwrap();
                let suffix = if mode.is_some() { " cowbell" } else { "" };
                canvas
                    .pixmap
                    .save_png(
                        std::path::PathBuf::from(dir).join(format!("{}{suffix}.png", spec.name)),
                    )
                    .unwrap();
            }
        }
    }
}

#[test]
#[ignore = "optional reference measurement using a licensed, locally installed WaveShell"]
fn measure_waves_reference() {
    let shell = std::env::var_os("ML_CHANNEL_REFERENCE_SHELL")
        .expect("supply the installed WaveShell VST3");
    let shell = os_vst3::Module::load(Path::new(&shell)).unwrap();
    let rate = 48000;
    for name in [
        "CLA Vocals Stereo",
        "CLA Guitars Stereo",
        "CLA Drums Stereo",
    ] {
        let desc = shell.plugins().iter().find(|d| d.name == name).unwrap();
        let instance = shell.clone().create(&desc.id).unwrap();
        let mut fx = instance.lock().unwrap();
        assert!(fx.activate(rate));
        println!("{name}");
        for info in (0..fx.param_count()).filter_map(|i| fx.param_info(i)) {
            let value = fx.param_value(info.id).unwrap_or_default();
            if fx
                .param_text(info.id, value)
                .is_some_and(|s| !s.trim().is_empty())
            {
                println!(
                    "  {} {value:.4} {:?}",
                    info.name,
                    fx.param_text(info.id, value)
                );
            }
        }
        let mix_tone: Vec<_> = (0..48000)
            .map(|i| {
                let n = i as f32 / rate as f32;
                0.12 * (n * 130.0 * std::f32::consts::TAU).sin()
                    + 0.033 * (n * 667.0 * std::f32::consts::TAU).sin()
            })
            .collect();
        let mut l = mix_tone.clone();
        let mut r = mix_tone.clone();
        for (l, r) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
            fx.process_fx(rate, l, r);
        }
        println!(
            "  Probe RMS in={:.5} out={:.5} stereo_diff={:.5}",
            energy(&mix_tone),
            energy(&l),
            energy(&l.iter().zip(&r).map(|(l, r)| l - r).collect::<Vec<_>>())
        );
        let parameters: Vec<_> = (0..fx.param_count())
            .filter_map(|i| fx.param_info(i))
            .collect();
        let disabled = [
            "Bass Color",
            "Treble Color",
            "Compress Color",
            "Reverb Color",
            "Delay Color",
            "Pitch Color",
            "Gate Color",
        ];
        for info in parameters
            .iter()
            .filter(|p| disabled.contains(&p.name.as_str()))
        {
            assert!(fx.set_param(info.id, 0.0));
        }
        let mode = parameters
            .iter()
            .find(|p| p.name == "Drum Mode" || p.name == "Guitar Mode");
        let count = if name.contains("Drums") {
            6
        } else if mode.is_some() {
            4
        } else {
            1
        };
        for index in 0..count {
            let mode_text = mode
                .and_then(|m| {
                    let value = index as f64 / (count - 1) as f64;
                    assert!(fx.set_param(m.id, value));
                    fx.param_text(m.id, value)
                })
                .unwrap_or_else(|| "Vocals".to_string());
            let mut curve = Vec::<f32>::new();
            for frequency in [55.0, 130.0, 350.0, 1000.0, 3300.0, 8200.0] {
                let input = tone(rate as usize, frequency, 0.05);
                let mut l = input.clone();
                let mut r = input.clone();
                for (l, r) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
                    fx.process_fx(rate, l, r);
                }
                curve.push(20.0 * (energy(&l[12000..]) / energy(&input[12000..])).log10());
            }
            println!(
                "  Neutral controls {mode_text}: dB {curve:.2?} at 55, 130, 350, 1k, 3.3k, 8.2k"
            );
        }
    }
}
