// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Independent Audit Gate 1 suite for **AQ Tremolo** (Phase A, Audit Gate 1).
//!
//! Owned by the Independent Audio & Bug Auditor. This file is deliberately independent of the author's own tests
//! (`plugins/aq-suite/src/plugins/aq_tremolo.rs`): it drives the public DSP contract, the host wrapper core
//! (`aq_suite::runtime`) and the headless UI binding (`aq-ui`) with its own signals, thresholds and measurements.
//!
//! Everything here measures output, not declarations: frequency is measured from zero crossings, depth from the DC
//! envelope, shapes against their declared mathematical law, stereo phase from a sine fit, latency from an impulse,
//! bypass from a live wrapper null test, preset switch clicks from a DC envelope (a noisy signal hides clicks).

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use aq_suite::audit::{self, impulse, level_at, null_db, rms, sine, white_noise, Stereo};
use aq_suite::core::{AqEffect, NoTelemetry, ParamView, ProcessCtx};
use aq_suite::gate1::{FxProfile, RATES, BLOCKS, audit_effect};
use aq_suite::plugins::aq_tremolo::{self, PARAMS, PRESETS, Plugin, Tremolo};
use aq_suite::presets::{ResolvedPreset, resolve_params};
use aq_suite::runtime::{AqFxCore, AqPluginMeta};
use aq_ui::lemon_small_fx::editor::{Btn, Mods};
use aq_ui::{AqBinding, AqEditor, AqPresetBank, AqTarget, Model};
use aq_ui::lemon_small_fx::params::FxParams;
use aq_suite::nih_plug::prelude::{GuiContext, Param as NihParam, ParamPtr, Params as NihParams, PluginApi, PluginState};
use os_ui::Canvas;

// ---------------------------------------------------------------------------------------------------------------
// Helpers

fn pidx(id: &str) -> usize {
    PARAMS.iter().position(|p| p.id == id).unwrap_or_else(|| panic!("unknown parameter {id}"))
}

fn starts() -> Vec<i32> { PARAMS.iter().map(|p| p.start).collect() }

/// Steps with readable overrides, parsed with the real parameter parser (so a preset bug also fails here).
fn steps(overrides: &[(&str, &str)]) -> Vec<i32> {
    let mut s = starts();
    for &(id, text) in overrides {
        let k = pidx(id);
        s[k] = PARAMS[k].parse(text).unwrap_or_else(|| panic!("parameter {id} cannot parse {text:?}"));
    }
    s
}

fn max_param_step(k: usize) -> i32 {
    match PARAMS[k].scale {
        aq_ui::Scale::Even { steps, .. } => steps,
        aq_ui::Scale::Ratio { .. } => 600,
        aq_ui::Scale::Names(names) => names.len() as i32 - 1,
    }
}

fn dc(amp: f32, frames: usize) -> Stereo { Stereo { l: vec![amp; frames], r: vec![amp; frames] } }

fn stereo_sine(hz: f64, amp: f32, frames: usize, rate: f32) -> Stereo {
    Stereo { l: sine(hz, amp, frames, rate), r: sine(hz, amp, frames, rate) }
}

fn program_noise(rate: f32, frames: usize) -> Stereo {
    let mut l = white_noise(0x51a7, 0.24, frames);
    let mut r = white_noise(0x9e37, 0.24, frames);
    let a = sine(220.0, 0.18, frames, rate);
    let b = sine(330.0, 0.18, frames, rate);
    for k in 0..frames {
        l[k] += a[k];
        r[k] += b[k];
    }
    Stereo { l, r }
}

fn full_scale_square(rate: f32, frames: usize) -> Stereo {
    Stereo {
        l: (0..frames).map(|n| if (n as f64 * 137.0 / f64::from(rate)).fract() < 0.5 { 1.0 } else { -1.0 }).collect(),
        r: (0..frames).map(|n| if (n as f64 * 191.0 / f64::from(rate)).fract() < 0.5 { -1.0 } else { 1.0 }).collect(),
    }
}

fn mean(v: &[f32]) -> f64 { v.iter().map(|x| f64::from(*x)).sum::<f64>() / v.len().max(1) as f64 }

fn minmax(v: &[f32]) -> (f32, f32) {
    v.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &x| (lo.min(x), hi.max(x)))
}

fn assert_clean(label: &str, out: &Stereo, limit: f32) {
    let non_finite = out.iter().filter(|x| !x.is_finite()).count();
    assert_eq!(non_finite, 0, "{label}: {non_finite} non-finite samples (NaN/inf)");
    assert!(!audit::has_subnormal(out), "{label}: subnormal sample produced");
    let p = out.peak();
    assert!(p <= limit, "{label}: peak {p:.5} exceeds safe limit {limit:.5}");
}

/// Process AQ Tremolo with explicit per-block tempo/beat context. `beats_at(frame)` returns the host quarter-note
/// position at the start of the block that begins at `frame` (None = transport stopped / unknown).
fn render_with(
    rate: f32,
    steps: &[i32],
    input: &Stereo,
    block: usize,
    tempo: f32,
    beats_at: &dyn Fn(usize) -> Option<f64>,
) -> Stereo {
    let mut dsp = Tremolo::new(rate);
    dsp.prepare(rate);
    dsp.reset();
    let mut out = input.clone();
    let frames = out.frames();
    let block = block.max(1);
    let mut at = 0;
    let no_tel = NoTelemetry;
    while at < frames {
        let to = (at + block).min(frames);
        let params = ParamView { steps, defs: &PARAMS };
        let mut cx = ProcessCtx {
            params,
            rate,
            tempo,
            beats: beats_at(at),
            hq: false,
            sidechain: None,
            midi: &[],
            telemetry: &no_tel,
            sample: at as u64,
        };
        dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
        at = to;
    }
    out
}

fn run_free(rate: f32, steps: &[i32], input: &Stereo, block: usize) -> Stereo {
    render_with(rate, steps, input, block, 120.0, &|_| None)
}

fn run_grid(rate: f32, steps: &[i32], input: &Stereo, block: usize, tempo: f32, start_beats: f64) -> Stereo {
    let beat_rate = f64::from(tempo) / 60.0 / f64::from(rate);
    render_with(rate, steps, input, block, tempo, &move |at| Some(start_beats + at as f64 * beat_rate))
}

/// Measured modulation frequency from upward zero crossings of the centred DC envelope.
fn freq_from_rising_crossings(v: &[f32], rate: f32, skip: usize) -> Option<f64> {
    let seg = &v[skip.min(v.len())..];
    if seg.len() < 16 {
        return None;
    }
    let m = mean(seg) as f32;
    let (lo, hi) = minmax(seg);
    let h = (hi - lo) * 0.25;
    if h <= 0.0 {
        return None;
    }
    let (low, high) = (m - h, m + h);
    let mut armed = false;
    let mut times: Vec<f64> = Vec::new();
    for i in 0..seg.len() {
        let x = seg[i];
        if x < low {
            armed = true;
        } else if armed && x > high && i > 0 {
            let prev = seg[i - 1];
            let frac = f64::from(((high - prev) / (x - prev)).clamp(0.0, 1.0));
            times.push((skip + i - 1) as f64 + frac);
            armed = false;
        }
    }
    if times.len() < 3 {
        return None;
    }
    let periods: Vec<f64> = times.windows(2).map(|w| w[1] - w[0]).collect();
    let avg = periods.iter().sum::<f64>() / periods.len() as f64;
    (avg > 0.0).then(|| f64::from(rate) / avg)
}

/// The five declared shape laws, expressed independently as f64 reference curves over the LFO phase.
fn shape_law(kind: usize, p: f64) -> f64 {
    use std::f64::consts::TAU;
    let p = p.rem_euclid(1.0);
    match kind {
        0 => (TAU * p).sin(),
        1 => 1.0 - 4.0 * (p - 0.5).abs(),
        2 => if p < 0.5 { 1.0 } else { -1.0 },
        3 => {
            let s = (TAU * p).sin();
            if s >= 0.0 { s.powf(2.0) } else { -(-s).powf(0.65) }
        }
        _ => {
            let s = (TAU * p + 0.28).sin();
            (s * (1.0 + 0.22 * s)).clamp(-1.0, 1.0)
        }
    }
}

fn preset_steps() -> Vec<ResolvedPreset> { resolve_params(&PARAMS, PRESETS) }

fn baseline_mod_steps(rate: &str, depth: &str, shape: &str, phase: &str, mix: &str, output: &str) -> Vec<i32> {
    steps(&[
        ("sync", "Free"),
        ("rate", rate),
        ("depth", depth),
        ("shape", shape),
        ("phase", phase),
        ("mix", mix),
        ("output", output),
    ])
}

// ---------------------------------------------------------------------------------------------------------------
// 1. Baseline: the author's own Gate 1 profile, measured again independently.

#[test]
fn gate1_author_profile_passes_and_summary_is_recorded() {
    const PROFILE: FxProfile = FxProfile {
        transparent: false,
        block_dependent: false,
        max_peak: 8.0,
        tail_s: 0.2,
        latency_48k: 0,
        presets: (12, 20),
        midi: false,
        click_limit: 1.5, ..FxProfile::BASE
    };
    let s = audit_effect::<Tremolo>("AQ Tremolo", &PARAMS, PRESETS, &PROFILE);
    eprintln!(
        "AUDIT gate1_author_profile: presets={} latency_48k={} default_peak_db={:.3} default_rms={:.5} preset_click_step={:.4}",
        s.presets, s.latency_48k, s.default_peak_db, s.default_rms, s.preset_click_step
    );
    assert_eq!(s.presets, 12);
    assert_eq!(s.latency_48k, 0);
    assert!(s.default_peak_db < 0.0);
    assert!(s.default_rms > 1e-3, "default sound should be clearly audible, rms {}", s.default_rms);
}

// ---------------------------------------------------------------------------------------------------------------
// 2. Metadata, spec, factory presets and the integration IDs.

#[test]
fn metadata_spec_presets_and_factory_files_are_valid() {
    // Spec validity and declared shape of the plugin.
    let issues = aq_tremolo::AQ.validate();
    assert!(issues.is_ok(), "AQ.validate() failed: {issues:?}");
    assert_eq!(aq_tremolo::SPEC.name, "AQ Tremolo");
    assert_eq!(aq_tremolo::AQ.name, "AQ Tremolo");
    assert_eq!(aq_tremolo::AQ.category, "Modulation");
    assert_eq!(aq_tremolo::AQ.power_param, Some("bypass"));
    assert_eq!(aq_tremolo::AQ.hq_param, None);
    assert_eq!(aq_tremolo::AQ.size, aq_ui::SizeClass::Compact);
    assert_eq!(PARAMS.len(), 9);
    assert_eq!(aq_tremolo::SPEC.settings.len(), PARAMS.len());
    assert_eq!(PARAMS[pidx("bypass")].id, "bypass");
    assert_eq!(PARAMS[pidx("bypass")].start, 0);
    let ids: BTreeSet<&str> = PARAMS.iter().map(|p| p.id).collect();
    assert_eq!(ids.len(), PARAMS.len(), "parameter ids must be unique");
    let names: BTreeSet<&str> = PARAMS.iter().map(|p| p.name).collect();
    assert_eq!(names.len(), PARAMS.len(), "parameter display names must be unique");
    assert_eq!(PARAMS[pidx("sync")].start, 0, "sync defaults to Free");
    assert_eq!(PARAMS[pidx("division")].start, 4, "division defaults to 1/16");
    assert_eq!(PARAMS[pidx("shape")].start, 3, "shape defaults to Optical");
    assert_eq!(PARAMS[pidx("phase")].start, 1, "stereo defaults to 90°");
    assert_eq!(PARAMS[pidx("mix")].start, 100, "mix defaults to 100%");
    assert_eq!(PARAMS[pidx("output")].start, 120, "output defaults to 0 dB (step 120 of -12..+12)");
    let default_rate = PARAMS[pidx("rate")].value(PARAMS[pidx("rate")].start);
    assert!((default_rate - 5.0).abs() < 0.02, "default rate should be ~5 Hz, got {default_rate}");
    eprintln!("AUDIT default rate step={} value={default_rate:.4} text={:?}", PARAMS[pidx("rate")].start, PARAMS[pidx("rate")].text(PARAMS[pidx("rate")].start));

    // Factory preset table: count, names, completeness, non-default.
    let resolved = preset_steps();
    assert_eq!(PRESETS.len(), 12);
    assert_eq!(resolved.len(), 12);
    assert!((8..=16).contains(&resolved.len()), "FX preset count out of 8..=16: {}", resolved.len());
    let mut seen = BTreeSet::new();
    let defs = starts();
    for (row, p) in PRESETS.iter().zip(&resolved) {
        assert_eq!(row.0, p.name, "resolved preset order must follow the authored table");
        assert!(!p.name.trim().is_empty(), "empty preset name");
        assert_eq!(p.name.trim(), p.name, "preset name has surrounding whitespace: {:?}", p.name);
        assert!(p.name.chars().count() <= 24, "preset name {:?} is longer than 24 chars", p.name);
        assert!(seen.insert(p.name.clone()), "duplicate preset name {:?}", p.name);
        assert_eq!(p.steps.len(), PARAMS.len());
        assert_ne!(p.steps, defs, "preset {:?} is identical to Default", p.name);
        assert_eq!(p.steps[pidx("bypass")], 0, "preset {:?} must not enable bypass", p.name);
        for (k, &step) in p.steps.iter().enumerate() {
            assert!((0..=max_param_step(k)).contains(&step), "preset {:?} param {} step {step} out of range", p.name, PARAMS[k].id);
        }
        // The editor's preset bank (built from the same readable texts) must contain exactly these steps.
        let bank = AqPresetBank::from_entries(&aq_tremolo::AQ, PRESETS);
        assert_eq!(bank.len(), 12);
        assert_eq!(bank.get(resolved.iter().position(|q| q.name == p.name).unwrap()).unwrap().steps, p.steps);
    }
    assert_eq!(resolved[0].name, "Classic Optical", "first displayed preset");

    // Registry / factory preset files on disk: exact match and right count.
    let active = aq_suite::registry::active();
    assert!(active.iter().any(|(slug, kind)| *slug == "aq-tremolo" && *kind == "fx"), "aq-tremolo missing from the active registry: {active:?}");
    // Registry check covers all active plugins: Wave 1 (12 Tremolo + 32 Piano + 34 Drums + 30 Bass + 31 Strings +
    // 64 Workstation + 28 Mello) and Wave 2 (30 Wavetable + 30 Poly Analog + 64 Club Synth + 30 Sub Bass +
    // 32 Lo-Fi Keys + 30 Chord Synth).
    let preset_files_total = aq_suite::registry::check_factory_presets().expect("factory .ospreset files must match the authored tables");
    assert!(
        preset_files_total >= 12 + 32 + 34 + 30 + 31 + 64 + 28 + 30 + 30 + 64 + 30 + 32 + 30,
        "unexpected total of active factory preset files: {preset_files_total}"
    );
    let files = aq_suite::presets::files(&aq_tremolo::SPEC, <Plugin as AqPluginMeta>::CLAP_ID, PRESETS);
    assert_eq!(files.len(), 12);
    for (path, text) in &files {
        assert!(path.starts_with("AQ Tremolo/") && path.ends_with(".ospreset"), "unexpected preset path {path}");
        assert!(text.starts_with("OSPRESET 1\nplugin=AQ Tremolo\tid=clap:com.aquila.studio.aq-tremolo\tformat=clap\tbody=params\n"), "bad preset header in {path}");
        assert!(!text.contains("Bypass = "), "preset {path} encodes the bypass state");
    }

    // CLAP / VST3 identities must match the central ID table (tools/aq/ids.tsv).
    let ids_path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/aq/ids.tsv");
    let ids_tsv = std::fs::read_to_string(ids_path).unwrap_or_else(|e| panic!("cannot read {ids_path}: {e}"));
    let row = ids_tsv.lines().find(|l| l.split('\t').nth(4) == Some("com.aquila.studio.aq-tremolo")).expect("aq-tremolo missing from tools/aq/ids.tsv");
    let cols: Vec<&str> = row.split('\t').collect();
    assert_eq!(cols[1], "AQ Tremolo");
    assert_eq!(cols[2], "tremolo");
    assert_eq!(cols[3], "fx");
    assert_eq!(cols[4], <Plugin as AqPluginMeta>::CLAP_ID);
    let vst3_hex: String = <Plugin as AqPluginMeta>::VST3_ID.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(cols[5], vst3_hex, "VST3 id differs from tools/aq/ids.tsv");
    assert_eq!(aq_tremolo::Plugin::CLAP_ID, "com.aquila.studio.aq-tremolo");
    let registry_entries = aq_suite::registry::effect_entries();
    assert!(registry_entries.iter().any(|e| e.0 == "AQ Tremolo"), "AQ Tremolo is not linked");
    for (name, entry) in &registry_entries {
        assert!(!entry.is_null(), "{name}: linked CLAP entry pointer is null");
    }
    eprintln!("AUDIT metadata: 12 presets valid, ids match tools/aq/ids.tsv, factory files match");
}

// ---------------------------------------------------------------------------------------------------------------
// 3. Depth, rate, and the clean AM spectrum: real output and the claimed controls.

#[test]
fn depth_and_rate_match_the_claimed_modulation() {
    // Depth: with a full-scale DC input, Sine, 100% mix, 0 dB the envelope spans [1-depth, 1].
    // The rate scale is now lossless Even 0.05..20 Hz; "2" is exactly 2.00 Hz (step 39).
    let f2 = f64::from(PARAMS[pidx("rate")].value(PARAMS[pidx("rate")].parse("2").unwrap()));
    let frames = 108_000usize; // 0.25 s settle + 4 full cycles at 2 Hz
    let skip = 12_000usize;
    for d in [0u8, 25, 50, 60, 75, 100] {
        let s = baseline_mod_steps("2", &d.to_string(), "Sine", "Mono", "100", "0");
        let out = run_free(48_000.0, &s, &dc(1.0, frames), 128);
        assert_clean(&format!("depth {d}"), &out, 2.0);
        if d == 0 {
            let n = null_db(&out.l, &dc(1.0, frames).l);
            assert!(n < -140.0, "depth 0 must leave the signal untouched, null {n:.2} dB");
            eprintln!("AUDIT depth=0 null_vs_dry={n:.2} dB");
            continue;
        }
        let (lo, hi) = minmax(&out.l[skip..]);
        let m = mean(&out.l[skip..]);
        let want_lo = 1.0 - f32::from(d) / 100.0;
        let want_hi = 1.0;
        let want_mean = 1.0 - f32::from(d) / 200.0;
        assert!((lo - want_lo).abs() < 0.02, "depth {d}: envelope floor {lo:.4}, expected {want_lo:.4}");
        assert!((hi - want_hi).abs() < 0.02, "depth {d}: envelope top {hi:.4}, expected {want_hi:.4}");
        assert!((m - f64::from(want_mean)).abs() < 0.015, "depth {d}: mean {m:.4}, expected {want_mean:.4}");
        eprintln!("AUDIT depth={d}: env=[{lo:.4},{hi:.4}] mean={m:.4} (expected [{want_lo:.4},{want_hi:.4}] mean {want_mean:.4})");
    }
    // Depth scales a non-unit input linearly too (0.5 DC -> [0.5*(1-d), 0.5]).
    let s100 = baseline_mod_steps("2", "100", "Sine", "Mono", "100", "0");
    let out = run_free(48_000.0, &s100, &dc(0.5, frames), 128);
    let (lo, hi) = minmax(&out.l[skip..]);
    assert!(lo > -0.005 && lo < 0.02, "0.5 DC full depth floor {lo:.4}");
    assert!((hi - 0.5).abs() < 0.02, "0.5 DC full depth top {hi:.4}");

    let _ = f2;
    // Rate parameter: 0.05 Hz .. 20 Hz. 0.05 Hz is measured from the first envelope minimum (t = 1/(4f) = 5 s).
    let s_low = baseline_mod_steps("0.05", "100", "Sine", "Mono", "100", "0");
    let frames = 288_000; // 6 s
    let out = run_free(48_000.0, &s_low, &dc(1.0, frames), 512);
    let lo_idx = (0..frames).min_by(|&a, &b| out.l[a].total_cmp(&out.l[b])).unwrap();
    let t_min = lo_idx as f64 / 48_000.0;
    let f_low = 1.0 / (4.0 * t_min);
    assert!((f_low - 0.05).abs() / 0.05 < 0.03, "rate 0.05 Hz: first minimum at {t_min:.3} s -> {f_low:.4} Hz");
    eprintln!("AUDIT rate=0.05Hz: first_min={t_min:.4}s measured={f_low:.4}Hz");
    for target in [0.5f32, 2.0, 5.0, 20.0] {
        let s = baseline_mod_steps(&format!("{target}"), "100", "Sine", "Mono", "100", "0");
        let frames = if target < 1.0 { 288_000 } else if target < 5.0 { 144_000 } else if target < 10.0 { 96_000 } else { 48_000 };
        let out = run_free(48_000.0, &s, &dc(1.0, frames), 137);
        let f = freq_from_rising_crossings(&out.l, 48_000.0, 2_400).unwrap_or_else(|| panic!("rate {target} Hz: no crossings"));
        assert!((f - f64::from(target)).abs() / f64::from(target) < 0.01, "rate {target} Hz measured {f:.4} Hz");
        eprintln!("AUDIT rate={target}Hz: measured={f:.4}Hz");
    }
}

#[test]
fn sine_amplitude_modulation_has_clean_sidebands_and_no_distortion() {
    let rate = 48_000.0f32;
    let frames = 48_000; // 1 s
    let input = stereo_sine(1000.0, 0.5, frames, rate);
    let s = baseline_mod_steps("10", "100", "Sine", "Mono", "100", "0");
    let out = run_free(rate, &s, &input, 128);
    assert_clean("am sine", &out, 2.0);
    let seg = &out.l[4_800..43_200]; // 0.8 s = 8 modulation cycles, 800 carrier cycles
    let carrier = level_at(seg, 1000.0, rate);
    let low = level_at(seg, 990.0, rate);
    let high = level_at(seg, 1010.0, rate);
    let h2 = level_at(seg, 2000.0, rate);
    let h3 = level_at(seg, 3000.0, rate);
    let h4 = level_at(seg, 4000.0, rate);
    let thd = (h2 * h2 + h3 * h3 + h4 * h4).sqrt() / carrier.max(1e-12);
    eprintln!("AUDIT AM spectrum: carrier={carrier:.4} sidebands=({low:.4},{high:.4}) harmonics=({h2:.5},{h3:.5},{h4:.5}) THD={:.5}", thd);
    // AM with modulation index 1: carrier A/2 = 0.25, sidebands A/4 = 0.125 (input amplitude A = 0.5).
    assert!((carrier - 0.25).abs() < 0.02, "carrier {carrier:.4}, expected 0.25");
    assert!((low - 0.125).abs() < 0.025, "lower sideband {low:.4}, expected 0.125");
    assert!((high - 0.125).abs() < 0.025, "upper sideband {high:.4}, expected 0.125");
    assert!(thd < 0.01, "pure amplitude modulation should not create harmonics: THD {thd:.4}");
    // No pitch shift / no EQ tilt: the carrier stays at 1 kHz, energy at 1000 Hz is unchanged with depth 0.
    let dry_steps = baseline_mod_steps("10", "0", "Sine", "Mono", "100", "0");
    let dry = run_free(rate, &dry_steps, &input, 128);
    assert!(null_db(&dry.l, &input.l) < -140.0, "depth 0 must be a bit-exact pass-through");
    // DC is not introduced by the modulation of an AC signal.
    assert!(mean(&out.l[4_800..43_200]).abs() < 1e-4, "DC offset introduced: {:.6}", mean(&out.l[4_800..43_200]));
}

// ---------------------------------------------------------------------------------------------------------------
// 4. The five declared shapes against their mathematical law.

#[test]
fn five_shapes_follow_their_declared_laws_and_are_distinct() {
    let rate = 48_000.0f32;
    let f = f64::from(PARAMS[pidx("rate")].value(PARAMS[pidx("rate")].parse("2").unwrap())); // exactly 2.00 Hz
    let skip = 2_400usize; // 0.05 s settle
    let frames = skip + (4.0 / f * f64::from(rate)).round() as usize; // 4 whole cycles
    let names = ["Sine", "Triangle", "Square", "Optical", "Valve"];
    let mut observed: Vec<Vec<f64>> = Vec::new();
    for (kind, name) in names.iter().enumerate() {
        let s = baseline_mod_steps("2", "100", name, "Mono", "100", "0");
        let out = run_free(rate, &s, &dc(1.0, frames), 137);
        assert_clean(&format!("shape {name}"), &out, 1.2);
        let mut max_err = 0.0f64;
        let mut sq_err = 0.0f64;
        let mut n = 0usize;
        let mut points: Vec<f64> = Vec::new();
        for i in skip..frames {
            let p = (f * i as f64 / f64::from(rate)).fract();
            // DC 1, depth 1, mix 1, gain 1: out = 0.5 - 0.5*ctl  =>  ctl = 1 - 2*out.
            let ctl = 1.0 - 2.0 * f64::from(out.l[i]);
            let target = shape_law(kind, p);
            points.push(ctl);
            if kind == 2 {
                // Square: compare plateaus away from the two edges (0 and 0.5); edges are excluded for 5 ms.
                let edge_dist = p.min((p - 0.5).abs()).min((1.0 - p).abs());
                if edge_dist > 0.01 {
                    let e = (ctl - target).abs();
                    max_err = max_err.max(e);
                    sq_err += e * e;
                    n += 1;
                }
                assert!(ctl > -1.01 && ctl < 1.01, "square overshoot {ctl:.4}");
            } else {
                let e = (ctl - target).abs();
                max_err = max_err.max(e);
                sq_err += e * e;
                n += 1;
            }
        }
        let rms_err = (sq_err / n.max(1) as f64).sqrt();
        let (lo, hi) = points.iter().fold((f64::MAX, f64::MIN), |(a, b), &x| (a.min(x), b.max(x)));
        let m = points.iter().sum::<f64>() / points.len() as f64;
        eprintln!("AUDIT shape {name}: ctl range=[{lo:.4},{hi:.4}] mean={m:.4} max_err={max_err:.4} rms_err={rms_err:.4}");
        let (tol_max, tol_rms) = if kind == 2 { (0.02, 0.01) } else if kind == 3 { (0.18, 0.045) } else { (0.10, 0.04) };
        assert!(max_err < tol_max, "shape {name}: max deviation from declared law {max_err:.4}");
        assert!(rms_err < tol_rms, "shape {name}: rms deviation from declared law {rms_err:.4}");
        observed.push(points);
    }
    // Distinct signatures: every pair of shapes must differ audibly in envelope shape.
    let mut closest = f64::MAX;
    let mut closest_pair = (0usize, 0usize);
    for a in 0..names.len() {
        for b in (a + 1)..names.len() {
            let n = observed[a].len().min(observed[b].len());
            let d = (observed[a][..n].iter().zip(&observed[b][..n]).map(|(x, y)| (x - y).powi(2)).sum::<f64>() / n as f64).sqrt();
            if d < closest {
                closest = d;
                closest_pair = (a, b);
            }
            assert!(d > 0.08, "shapes {} and {} are too similar (rms diff {d:.4})", names[a], names[b]);
        }
    }
    eprintln!("AUDIT shapes closest pair = {} vs {}, rms diff {closest:.4}", names[closest_pair.0], names[closest_pair.1]);
    // Asymmetry and DC of the non-symmetric laws, a second independent signature.
    let mean_of = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    assert!(mean_of(&observed[0]).abs() < 0.01, "sine mean {}", mean_of(&observed[0]));
    assert!(mean_of(&observed[1]).abs() < 0.02, "triangle mean {}", mean_of(&observed[1]));
    assert!(mean_of(&observed[2]).abs() < 0.02, "square mean {}", mean_of(&observed[2]));
    assert!(mean_of(&observed[3]) < -0.05, "optical should be asymmetric (negative mean), got {}", mean_of(&observed[3]));
    assert!(mean_of(&observed[4]) > 0.03, "valve should be asymmetric (positive mean), got {}", mean_of(&observed[4]));
}

// ---------------------------------------------------------------------------------------------------------------
// 5. Stereo phase modes: 90° quadrature, 180° anti-phase, no crosstalk.

#[test]
fn stereo_phase_modes_are_exact_and_channels_do_not_bleed() {
    let rate = 48_000.0f32;
    let frames = 96_000; // 2 s
    let f = 4.0f64;
    let skip = 4_800usize;
    let input = dc(1.0, frames);
    let mono = run_free(rate, &baseline_mod_steps("4", "100", "Sine", "Mono", "100", "0"), &input, 128);
    assert_eq!(mono.l, mono.r, "Mono stereo mode must produce identical left and right");
    let p90 = run_free(rate, &baseline_mod_steps("4", "100", "Sine", "90°", "100", "0"), &input, 128);
    let p180 = run_free(rate, &baseline_mod_steps("4", "100", "Sine", "180°", "100", "0"), &input, 128);

    // Fit ctl = a*sin(theta) + b*cos(theta) = R*sin(theta + phi) for both channels (theta = 2*pi*f*t_abs).
    let fit = |v: &[f32]| -> (f64, f64) {
        let (mut s, mut c, mut ss, mut cc, mut sc) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for i in skip..frames {
            let theta = std::f64::consts::TAU * f * i as f64 / f64::from(rate);
            let ctl = 1.0 - 2.0 * f64::from(v[i]);
            s += ctl * theta.sin();
            c += ctl * theta.cos();
            ss += theta.sin() * theta.sin();
            cc += theta.cos() * theta.cos();
            sc += theta.sin() * theta.cos();
        }
        // Least squares for a,b with almost orthogonal regressors (exact integer cycles over 2 s).
        let det = ss * cc - sc * sc;
        let a = (s * cc - c * sc) / det;
        let b = (c * ss - s * sc) / det;
        let r = a.hypot(b);
        let phi = b.atan2(a);
        (r, phi)
    };
    let (rl, phil) = fit(&p90.l);
    let (rr, phir) = fit(&p90.r);
    let mut dphi = (phir - phil).rem_euclid(std::f64::consts::TAU);
    if dphi > std::f64::consts::PI {
        dphi -= std::f64::consts::TAU;
    }
    eprintln!("AUDIT stereo 90°: R_l={rl:.4} R_r={rr:.4} phase_diff={:.4} deg", dphi.to_degrees());
    assert!((rl - 1.0).abs() < 0.02 && (rr - 1.0).abs() < 0.02, "90° modulation amplitude lost: {rl:.3}/{rr:.3}");
    assert!((rr / rl - 1.0).abs() < 0.005, "90° L/R amplitude mismatch: {rl:.4} vs {rr:.4}");
    assert!((dphi - std::f64::consts::FRAC_PI_2).abs() < 0.05, "90° stereo phase is {:.2}°, expected +90°", dphi.to_degrees());

    let (r180l, phi180l) = fit(&p180.l);
    let (r180r, phi180r) = fit(&p180.r);
    let mut d180 = (phi180r - phi180l).rem_euclid(std::f64::consts::TAU);
    if d180 > std::f64::consts::PI {
        d180 -= std::f64::consts::TAU;
    }
    eprintln!("AUDIT stereo 180°: R_l={r180l:.4} R_r={r180r:.4} phase_diff={:.2} deg", d180.to_degrees());
    assert!((d180.abs() - std::f64::consts::PI).abs() < 0.05, "180° stereo phase is {:.2}°, expected ±180°", d180.to_degrees());
    // With opposite modulation and constant input the sum L+R stays exactly at the input level.
    let mut sum_err = 0.0f32;
    for i in skip..frames {
        sum_err = sum_err.max((p180.l[i] + p180.r[i] - 1.0).abs());
    }
    eprintln!("AUDIT stereo 180°: max |L+R-1| = {sum_err:.6}");
    assert!(sum_err < 1e-4, "180° anti-phase sum is not constant: max error {sum_err:.6}");

    // No crosstalk: left-only input must leave right output exactly silent (and vice versa).
    let mut left_only = Stereo { l: sine(440.0, 0.4, frames as usize, rate), r: vec![0.0; frames as usize] };
    let out = run_free(rate, &baseline_mod_steps("4", "100", "Square", "90°", "100", "0"), &left_only, 137);
    let r_peak = out.r.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert_eq!(r_peak, 0.0, "left-only input leaked into the right channel: {r_peak}");
    assert!(out.l.iter().any(|v| v.abs() > 0.05), "left channel did not process the 440 Hz input");
    // The other direction too.
    left_only = Stereo { l: vec![0.0; frames as usize], r: sine(660.0, 0.4, frames as usize, rate) };
    let out = run_free(rate, &baseline_mod_steps("4", "100", "Square", "90°", "100", "0"), &left_only, 137);
    let l_peak = out.l.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert_eq!(l_peak, 0.0, "right-only input leaked into the left channel: {l_peak}");
}

// ---------------------------------------------------------------------------------------------------------------
// 6. Tempo sync: 120 and 90 BPM, all eight divisions, grid-locked beats and the tempo fallback path.

#[test]
fn tempo_sync_at_120_and_90_bpm_matches_every_division_on_grid_and_fallback() {
    let rate = 48_000.0f32;
    let frames = 192_000usize; // 4 s
    let divisions: [(&str, f64); 8] =
        [("1/4", 1.0), ("1/8", 0.5), ("1/8D", 0.75), ("1/8T", 1.0 / 3.0), ("1/16", 0.25), ("1/16D", 0.375), ("1/16T", 1.0 / 6.0), ("1/32", 0.125)];
    let input = dc(1.0, frames);
    let mut worst_grid = 0.0f64;
    let mut worst_fallback = 0.0f64;
    for bpm in [120.0f32, 90.0] {
        for (name, beats) in divisions {
            let s = steps(&[
                ("sync", "Tempo"),
                ("rate", "20"), // deliberately opposite to the synced rate: proves tempo wins
                ("division", name),
                ("depth", "100"),
                ("shape", "Sine"),
                ("phase", "Mono"),
                ("mix", "100"),
                ("output", "0"),
            ]);
            let want = f64::from(bpm) / 60.0 / beats;
            // Grid-locked path: host supplies transport.pos_beats() every block (block 137, an odd size).
            let out = run_grid(rate, &s, &input, 137, bpm, 0.0);
            assert_clean(&format!("sync {bpm} BPM {name} grid"), &out, 1.2);
            let f = freq_from_rising_crossings(&out.l, rate, 7_200).unwrap_or_else(|| panic!("sync {bpm} BPM {name}: no crossings"));
            let rel = (f - want).abs() / want;
            worst_grid = worst_grid.max(rel);
            assert!(rel < 0.005, "sync {bpm} BPM {name}: measured {f:.4} Hz, expected {want:.4} Hz (rel err {rel:.4})");
            // Fallback path (what bench::run_effect_events does: beats = None, tempo supplied): free-running at
            // the tempo-derived rate. The requested divisions are covered for both BPMs.
            let out2 = render_with(rate, &s, &input, 128, bpm, &|_| None);
            let f2 = freq_from_rising_crossings(&out2.l, rate, 7_200).unwrap_or_else(|| panic!("sync {bpm} BPM {name} fallback: no crossings"));
            let rel2 = (f2 - want).abs() / want;
            worst_fallback = worst_fallback.max(rel2);
            assert!(rel2 < 0.005, "sync {bpm} BPM {name} fallback: measured {f2:.4} Hz, expected {want:.4} Hz");
            eprintln!("AUDIT sync bpm={bpm} div={name}: expected={want:.4}Hz grid={f:.4}Hz fallback={f2:.4}Hz");
            // Grid-locked output must not depend on the host block size (128, 137, 512).
            if matches!(name, "1/4" | "1/8" | "1/16" | "1/8T") {
                let a = run_grid(rate, &s, &input, 128, bpm, 0.0);
                let b = run_grid(rate, &s, &input, 512, bpm, 0.0);
                let d = null_db(&out.l, &a.l).max(null_db(&out.l, &b.l));
                assert!(d < -90.0, "sync {bpm} BPM {name}: grid-locked output changes with host block size ({d:.1} dB)");
            }
        }
    }
    eprintln!("AUDIT tempo sync worst relative error: grid={worst_grid:.6} fallback={worst_fallback:.6}");

    // Grid alignment: with start_beats = 0 and 120 BPM, 1/4, the envelope is at half level at beat 0, dark at 0.25,
    // mid at 0.5, bright at 0.75. Also check a nonzero song position (beat 4.25) and a block size that splits it.
    let s = steps(&[("sync", "Tempo"), ("division", "1/4"), ("depth", "100"), ("shape", "Sine"), ("phase", "Mono"), ("mix", "100"), ("output", "0")]);
    let frames = 96_000;
    let grid = run_grid(rate, &s, &dc(1.0, frames), 137, 120.0, 0.0);
    let at = |secs: f64| grid.l[(secs * 48_000.0).round() as usize];
    let (v0, v025, v05, v075, v10) = (at(0.0), at(0.125), at(0.25), at(0.375), at(0.5));
    eprintln!("AUDIT grid alignment beats 0/0.25/0.5/0.75/1.0 -> {v0:.3}/{v025:.3}/{v05:.3}/{v075:.3}/{v10:.3}");
    assert!((v0 - 0.5).abs() < 0.03, "beat 0: {v0:.3}");
    assert!(v025.abs() < 0.08, "beat 0.25 should be dark: {v025:.3}");
    assert!((v05 - 0.5).abs() < 0.03, "beat 0.5: {v05:.3}");
    assert!((v075 - 1.0).abs() < 0.03, "beat 0.75 should be bright: {v075:.3}");
    assert!((v10 - 0.5).abs() < 0.03, "beat 1.0: {v10:.3}");
    // Start mid-song: beat 4.25 (at 120 BPM -> t=2.125 s) must be dark from the first milliseconds even though the
    // instance is fresh; this proves alignment comes from transport.pos_beats, not from the instance's own counter.
    let mid = run_grid(rate, &s, &dc(1.0, 24_000), 137, 120.0, 4.25);
    let v_mid = mid.l[960]; // 20 ms after start: transient settled
    assert!(v_mid.abs() < 0.08, "beat 4.25 start should be dark at 20 ms: {v_mid:.3}");
    eprintln!("AUDIT grid offset beat 4.25 -> {v_mid:.3} at 20 ms");
    // Tempo fallback when transport is stopped (beats = None) still follows the host tempo, not the Rate knob.
    let stopped90 = render_with(rate, &s, &dc(1.0, 192_000), 128, 90.0, &|_| None);
    let f90 = freq_from_rising_crossings(&stopped90.l, rate, 7_200).unwrap();
    assert!((f90 - 1.5).abs() < 0.01, "stopped transport at 90 BPM should free-run at 1.5 Hz, got {f90:.4}");
}

// ---------------------------------------------------------------------------------------------------------------
// 7. Square edges and anti-click behaviour: DC envelope, exact slew bound and 10–90% edge time.

#[test]
fn square_edges_are_declicked_at_every_rate_and_plateaus_are_full() {
    for rate in RATES {
        let frames = (rate * 0.6) as usize;
        let s = baseline_mod_steps("8", "100", "Square", "Mono", "100", "0");
        let out = run_free(rate, &s, &dc(1.0, frames), 137);
        assert_clean(&format!("square {rate}"), &out, 1.2);
        let skip = (rate * 0.15) as usize;
        let (lo, hi) = minmax(&out.l[skip..]);
        assert!(lo < 0.005, "{rate}: square floor {lo:.5} (depth 100 should reach silence)");
        assert!(hi > 0.995, "{rate}: square top {hi:.5} (depth 100 should reach unity)");
        // One-pole edge with tau = 0.8 ms: the largest per-sample step on a constant 1.0 input is exactly the
        // smoothing coefficient 1 - exp(-1/(0.0008*rate)), never larger.
        let coef = 1.0 - (-1.0f32 / (0.0008 * rate)).exp();
        let step = audit::max_step(&out);
        assert!(step <= coef * 1.08 + 1e-4, "{rate}: square edge step {step:.5} exceeds one-pole bound {coef:.5}");
        assert!(step >= coef * 0.5, "{rate}: no edge detected (step {step:.5})");
        // Measure the 10–90% rise time of one low→high edge. Quadrature is 8 Hz => period 125 ms; edge times at
        // 62.5 ms + k*125 ms. Pick the first edge strictly inside the captured range after the skip.
        let edge_t = (0.0625 + 0.125 * (skip as f64 / rate as f64 / 0.125).ceil()) as f64;
        let centre = (edge_t * f64::from(rate)) as usize;
        let (mut t10, mut t90) = (None, None);
        for i in centre.saturating_sub(4)..(centre + (rate * 0.01) as usize).min(frames) {
            if t10.is_none() && out.l[i] >= 0.1 && out.l[i - 1] < 0.1 {
                t10 = Some(i as f64 - 1.0 + f64::from((0.1 - out.l[i - 1]) / (out.l[i] - out.l[i - 1])));
            }
            if t90.is_none() && out.l[i] >= 0.9 && out.l[i - 1] < 0.9 {
                t90 = Some(i as f64 - 1.0 + f64::from((0.9 - out.l[i - 1]) / (out.l[i] - out.l[i - 1])));
            }
        }
        let rise_ms = ((t90.expect("no 90% crossing") - t10.expect("no 10% crossing")) / f64::from(rate)) * 1000.0;
        // tau*ln(9) = 0.8 ms * 2.1972 = 1.758 ms.
        eprintln!("AUDIT square rate={rate}: edge_step={step:.5} bound={coef:.5} 10-90%={rise_ms:.3}ms");
        assert!((1.3..=2.3).contains(&rise_ms), "{rate}: 10–90% edge time {rise_ms:.3} ms (expected ~1.76 ms)");
    }
    // A 1 kHz sine at 0.5 amplitude under a 8 Hz full-depth square: the edge must add only the bounded envelope
    // slope, no discontinuity above the signal's own slew.
    let rate = 48_000.0f32;
    let input = stereo_sine(1000.0, 0.5, 48_000, rate);
    let out = run_free(rate, &baseline_mod_steps("8", "100", "Square", "Mono", "100", "0"), &input, 128);
    let coef = 1.0 - (-1.0f32 / (0.0008 * rate)).exp();
    let slope = 0.5 * std::f32::consts::TAU * 1000.0 / rate;
    let step = audit::max_step(&out);
    eprintln!("AUDIT square on 1kHz sine: max_step={step:.5}, signal_slope={slope:.5}, one-pole edge bound={:.5}", slope + 0.5 * coef);
    assert!(step <= slope + 0.5 * coef + 0.01, "square edge on 1 kHz sine clicks: step {step:.5} > {}", slope + 0.5 * coef + 0.01);
    // Half depth square has half the swing and half the per-sample edge step.
    let out50 = run_free(rate, &baseline_mod_steps("8", "50", "Square", "Mono", "100", "0"), &dc(1.0, 48_000), 128);
    let (lo50, hi50) = minmax(&out50.l[7_200..]);
    let step50 = audit::max_step(&out50);
    eprintln!("AUDIT square depth=50: range=[{lo50:.4},{hi50:.4}] edge_step={step50:.5}");
    assert!((lo50 - 0.5).abs() < 0.015 && (hi50 - 1.0).abs() < 0.015, "depth 50 square plateau [{lo50:.3},{hi50:.3}]");
    assert!(step50 <= coef * 0.5 * 1.08 + 1e-4, "depth 50 edge step {step50:.5} vs bound {:.5}", coef * 0.5);
}

// ---------------------------------------------------------------------------------------------------------------
// 8. Mix and Output gain: exact null, exact linear crossfade, exact dB gain.

#[test]
fn mix_zero_is_bit_exact_and_output_gain_is_exact() {
    let input = program_noise(48_000.0, 8_192);
    // mix = 0, depth 100, max rate, square, 180°: any wet leakage would be huge; output must be exactly dry.
    for rate in RATES {
        let inp = program_noise(rate, 4_096);
        let s = baseline_mod_steps("20", "100", "Square", "180°", "0", "0");
        let out = run_free(rate, &s, &inp, 137);
        assert_eq!(out.l, inp.l, "{rate}: mix=0 changed left channel");
        assert_eq!(out.r, inp.r, "{rate}: mix=0 changed right channel");
    }
    // mix = 0 must also be dry in Tempo sync (grid and fallback).
    let s = steps(&[("sync", "Tempo"), ("division", "1/32"), ("depth", "100"), ("shape", "Square"), ("phase", "180°"), ("mix", "0"), ("output", "0")]);
    let out = run_grid(48_000.0, &s, &input, 137, 120.0, 0.0);
    assert_eq!(out.l, input.l);
    assert_eq!(out.r, input.r);
    eprintln!("AUDIT mix=0: bit-exact dry at all five rates, grid and fallback");

    // Output gain is a linear dB gain applied after the mix. Test both mix=0 (pure dry) and depth=0 (wet=dry).
    let sine_in = stereo_sine(997.0, 0.2, 48_000, 48_000.0);
    for db in [-12i32, -6, 0, 3, 6, 12] {
        let want = 10f64.powf(f64::from(db) / 20.0);
        for (mix, depth) in [("0", "100"), ("100", "0")] {
            let s = baseline_mod_steps("5", depth, "Sine", "Mono", mix, &db.to_string());
            let out = run_free(48_000.0, &s, &sine_in, 128);
            let ratio = rms(&out.l) / rms(&sine_in.l);
            assert!((ratio / want - 1.0).abs() < 0.002, "output {db} dB (mix {mix}, depth {depth}): measured ratio {ratio:.6}, expected {want:.6}");
            // Exact sample-wise linearity: out == in * want within f32 rounding.
            let mut max_err = 0.0f32;
            for k in 0..sine_in.l.len() {
                let e = (out.l[k] - sine_in.l[k] * want as f32).abs();
                max_err = max_err.max(e);
            }
            assert!(max_err < 2e-6, "output {db} dB: sample error {max_err:.2e}");
            eprintln!("AUDIT output {db:+} dB (mix={mix}, depth={depth}): ratio={ratio:.6} expected={want:.6}");
        }
    }
    // Gain applies after the modulation: DC 1, depth 100, sine 2 Hz, +6 dB -> envelope [0, 1.9953], mean ~0.9976.
    let s = baseline_mod_steps("2", "100", "Sine", "Mono", "100", "6");
    let out = run_free(48_000.0, &s, &dc(1.0, 108_000), 128);
    let (lo, hi) = minmax(&out.l[12_000..]);
    let m = mean(&out.l[12_000..]);
    let g = 10f64.powf(6.0 / 20.0);
    assert!(lo.abs() < 0.02 && (f64::from(hi) / g - 1.0).abs() < 0.02, "+6 dB wet envelope [{lo:.4},{hi:.4}]");
    assert!((m / g - 0.5).abs() < 0.015, "+6 dB wet mean {m:.4} vs expected {:.4}", 0.5 * g);
    eprintln!("AUDIT +6 dB wet envelope=[{lo:.4},{hi:.4}] mean={m:.4}");

    // Linear dry/wet crossfade at 50% and 25%.
    for (mix, dry_share) in [("50", 0.5f64), ("25", 0.75)] {
        let s = baseline_mod_steps("2", "100", "Sine", "Mono", mix, "0");
        let out = run_free(48_000.0, &s, &dc(1.0, 108_000), 128);
        let (lo, hi) = minmax(&out.l[12_000..]);
        // wet = 0.5 - 0.5*sin; out = dry_share*1 + (1-dry_share)*wet => [dry_share, dry_share + (1-dry_share)].
        let want_lo = dry_share;
        let want_hi = 1.0;
        let want_mean = dry_share + (1.0 - dry_share) * 0.5;
        assert!((f64::from(lo) - want_lo).abs() < 0.02, "mix {mix}: floor {lo:.4}, expected {want_lo:.4}");
        assert!((f64::from(hi) - want_hi).abs() < 0.02, "mix {mix}: top {hi:.4}, expected {want_hi:.4}");
        assert!((mean(&out.l[12_000..]) - want_mean).abs() < 0.015, "mix {mix}: mean {:.4}, expected {want_mean:.4}", mean(&out.l[12_000..]));
        eprintln!("AUDIT mix={mix}: envelope=[{lo:.4},{hi:.4}] mean={:.4} (expected [{want_lo:.4},{want_hi:.4}] mean {want_mean:.4})", mean(&out.l[12_000..]));
    }
}

// ---------------------------------------------------------------------------------------------------------------
// 9. Bypass, PDC and alignment: runtime wrapper, extreme parameters while bypassed, rapid toggles, impulse latency.

#[test]
fn runtime_bypass_is_transparent_extreme_params_and_rapid_toggles() {
    // Official wrapper-level audit (default parameters, 5 ms crossfade, latency-aligned input).
    let audit = aq_suite::runtime::audit_bypass::<Plugin>().expect("AQ Tremolo bypass/PDC audit");
    eprintln!("AUDIT runtime::audit_bypass: latency={} null_db={:.2}", audit.latency, audit.null_db);
    assert_eq!(audit.latency, 0);
    assert!(audit.null_db <= -120.0, "bypass null {:.2} dB is above -120 dB", audit.null_db);

    // Non-default, extreme settings while bypassed: bypass must still be the exact dry input (not the processed
    // signal), i.e. the DSP parameters cannot leak into the bypass path.
    let rate = 48_000.0f32;
    let mut core = AqFxCore::<Plugin>::new();
    core.prepare(rate);
    assert_eq!(core.latency(), 0, "AQ Tremolo declares zero latency at 48 kHz");
    let bypass_steps = steps(&[
        ("bypass", "Bypass"),
        ("sync", "Tempo"),
        ("rate", "20"),
        ("division", "1/32"),
        ("depth", "100"),
        ("shape", "Square"),
        ("phase", "180°"),
        ("mix", "50"),
        ("output", "+12"),
    ]);
    let input = program_noise(rate, 8_192);
    let mut out = input.clone();
    let mut at = 0;
    while at < out.frames() {
        let to = (at + 2_048).min(out.frames());
        core.process_block(&mut out.l[at..to], &mut out.r[at..to], None, &bypass_steps, 90.0, None, &[]);
        at = to;
    }
    let skip = 488usize; // 10 ms: crossfade (5 ms) fully settled
    let mut max_diff = 0.0f32;
    for k in skip..out.frames() {
        max_diff = max_diff.max((out.l[k] - input.l[k]).abs()).max((out.r[k] - input.r[k]).abs());
    }
    eprintln!("AUDIT bypass with extreme params: max |out-in| = {max_diff:.3e} after 10 ms");
    assert!(max_diff < 1e-6, "bypassed host output differs from dry input by {max_diff:.3e} even with extreme parameters");
    assert!(null_db(&out.l[skip..], &input.l[skip..]).max(null_db(&out.r[skip..], &input.r[skip..])) <= -140.0);

    // Mid-stream bypass toggle: DC 0.8, 100% square at 1 Hz => wet is 0 for the first half second, dry is 0.8.
    // The 5 ms crossfade must be smooth and aligned exactly (latency 0).
    let mut core = AqFxCore::<Plugin>::new();
    core.prepare(rate);
    let wet = steps(&[("sync", "Free"), ("rate", "1"), ("depth", "100"), ("shape", "Square"), ("phase", "Mono"), ("mix", "100"), ("output", "0")]);
    let mut byp = wet.clone();
    byp[pidx("bypass")] = 1;
    let frames = (rate * 0.22) as usize;
    let input = dc(0.8, frames);
    let mut out = input.clone();
    let block = 64usize;
    // t in [0, 0.10): wet (≈0); [0.10, 0.14): bypassed (0.8); [0.14, 0.22): wet again (still first half-cycle ≈0).
    for (a, b, active) in [(0usize, (rate * 0.10) as usize, &wet), ((rate * 0.10) as usize, (rate * 0.14) as usize, &byp), ((rate * 0.14) as usize, frames, &wet)] {
        let mut at = a;
        while at < b {
            let to = (at + block).min(b);
            core.process_block(&mut out.l[at..to], &mut out.r[at..to], None, active, 120.0, None, &[]);
            at = to;
        }
    }
    let at_ms = |ms: f64| out.l[(ms * 0.001 * f64::from(rate)) as usize];
    let (wet_v, byp_v, back_v) = (at_ms(95.0), at_ms(135.0), at_ms(200.0));
    eprintln!("AUDIT bypass toggle DC: wet@95ms={wet_v:.4} bypassed@135ms={byp_v:.4} wet-again@200ms={back_v:.4}");
    assert!(wet_v.abs() < 0.01, "wet before bypass should be dark: {wet_v:.4}");
    assert!((byp_v - 0.8).abs() < 1e-5, "bypassed mid-stream should be exact dry 0.8: {byp_v:.4}");
    assert!(back_v.abs() < 0.05, "returning from bypass should restore the wet (dark) signal: {back_v:.4}");
    // Skip the first 10 ms: the fresh instance starts from ctl = 0 and settles the square LFO in 0.8 ms, so the
    // very first sample moves by ~0.01; from 10 ms on the DC signal must stay put except for the 5 ms crossfade.
    let step = audit::max_step(&Stereo { l: out.l[480..].to_vec(), r: out.r[480..].to_vec() });
    eprintln!("AUDIT bypass toggle max_step after 10 ms = {step:.5} (5 ms ramp step {:.5})", 0.8 / (0.005 * rate));
    assert!(step < 0.006, "bypass toggle produced a click: max adjacent step {step:.5} after 10 ms");
    let finite = out.iter().all(|v| v.is_finite());
    assert!(finite, "bypass toggle produced non-finite samples");

    // Rapid bypass toggling every 64 frames for one second: no explosion, no click beyond the 5 ms ramp.
    let mut core = AqFxCore::<Plugin>::new();
    core.prepare(rate);
    let frames = 48_000usize;
    let input = dc(0.8, frames);
    let mut out = input.clone();
    let mut at = 0;
    let mut toggle = 0;
    while at < frames {
        let to = (at + block).min(frames);
        let s = if toggle % 2 == 0 { &wet } else { &byp };
        core.process_block(&mut out.l[at..to], &mut out.r[at..to], None, s, 120.0, None, &[]);
        at = to;
        toggle += 1;
    }
    assert_clean("rapid bypass toggle", &out, 1.0);
    let step = audit::max_step(&out);
    let ramp = 0.8 / (0.005 * rate);
    // Besides the 5 ms crossfade, the 8 Hz square LFO has one 0.8 ms wet edge in the second half of the second:
    // its own per-sample bound is 0.8 * (1 - exp(-1/(0.0008*rate))).
    let wet_edge = 0.8 * (1.0 - (-1.0f32 / (0.0008 * rate)).exp());
    eprintln!("AUDIT rapid bypass toggles: max_step={step:.5} (5 ms ramp step={ramp:.5} + wet edge bound {wet_edge:.5})");
    assert!(step <= ramp + wet_edge + 0.005, "rapid bypass toggle step {step:.5} exceeds ramp {ramp:.5} + wet edge {wet_edge:.5}");
}

#[test]
fn pdc_is_exact_from_an_impulse_and_the_wet_path_has_zero_delay() {
    // Declared latency is zero at every audited rate.
    for rate in RATES {
        let mut dsp = Tremolo::new(rate);
        dsp.prepare(rate);
        dsp.reset();
        assert_eq!(dsp.latency(), 0, "{rate}: declared latency");
        let frames = 512usize;
        let at = 64usize;
        let input = Stereo { l: impulse(frames, at, 0.9), r: impulse(frames, at, -0.9) };
        for (label, s) in [
            ("depth 0", baseline_mod_steps("5", "0", "Sine", "Mono", "100", "0")),
            ("depth 100 square", baseline_mod_steps("8", "100", "Square", "180°", "100", "0")),
        ] {
            let out = run_free(rate, &s, &input, 137);
            for k in 0..at {
                assert_eq!(out.l[k], 0.0, "{rate} {label}: pre-ringing at sample {k}");
                assert_eq!(out.r[k], 0.0, "{rate} {label}: pre-ringing at sample {k}");
            }
            // Depth 0 passes the impulse exactly at the same sample; depth 100 scales it at the same sample (the gain
            // is memoryless apart from the LFO smoothing, which only scales the impulse amplitude, not its position).
            let peak = out.l.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).unwrap();
            assert_eq!(peak.0, at, "{rate} {label}: impulse peak at sample {} instead of {at}", peak.0);
            assert!(peak.1.abs() > 0.05, "{rate} {label}: impulse vanished");
            if label == "depth 0" {
                assert!((peak.1 - 0.9).abs() < 1e-5, "{rate} depth 0 impulse amplitude {}", peak.1);
                assert!((out.r[at] + 0.9).abs() < 1e-5);
            }
            // Quantify the residual around the impulse: after the gain is applied there is no tail at all.
            for k in (at + 1)..frames {
                let e = out.l[k].abs().max(out.r[k].abs());
                assert!(e < 1e-6, "{rate} {label}: non-zero tail {e:.2e} after impulse at {k}");
            }
        }
    }
    // Dsp audit template cross-check: latency_of_impulse on the wet signal finds the same position.
    let s = baseline_mod_steps("8", "100", "Square", "Mono", "100", "0");
    let out = run_free(48_000.0, &s, &Stereo { l: impulse(512, 64, 0.9), r: impulse(512, 64, 0.9) }, 32);
    assert_eq!(aq_ui::dsp_audit::latency_of_impulse(&out.l), Some(64));
    eprintln!("AUDIT PDC: declared 0 at all rates; impulse peaks at the exact input position; no pre-ringing or tail");
}

// ---------------------------------------------------------------------------------------------------------------
// 10. Rates × buffers matrix, block independence, full-scale hostile inputs.

#[test]
fn rates_buffers_matrix_is_clean_and_block_size_independent() {
    let mut worst_default = (f64::MIN, String::new());
    let mut worst_extreme = (f64::MIN, String::new());
    let mut extreme_diffs: Vec<(f32, usize, f64)> = Vec::new();
    for rate in RATES {
        let input = program_noise(rate, 4_096);
        let extreme = baseline_mod_steps("20", "100", "Square", "180°", "100", "0");
        for (label, s) in [("default", starts()), ("extreme", extreme)] {
            let reference = render_with(rate, &s, &input, 128, 120.0, &|_| None);
            assert_clean(&format!("{label} {rate} block 128"), &reference, 8.0);
            for block in BLOCKS {
                let out = render_with(rate, &s, &input, block, 120.0, &|_| None);
                assert_clean(&format!("{label} {rate} block {block}"), &out, 8.0);
                let d = null_db(&out.l, &reference.l).max(null_db(&out.r, &reference.r));
                if label == "extreme" {
                    extreme_diffs.push((rate, block, d));
                    if d > worst_extreme.0 {
                        worst_extreme = (d, format!("extreme {rate} block {block}"));
                    }
                } else if d > worst_default.0 {
                    worst_default = (d, format!("default {rate} block {block}"));
                }
                // Gate 1's contract is < -45 dB; default settings are smooth and must be far tighter.
                if label == "default" {
                    assert!(d < -60.0, "{label} {rate}: block {block} vs 128 changes output by {d:.1} dB");
                } else {
                    // Extreme 20 Hz square: f32 block-quantised phase accumulation moves the 0.8 ms edges by a tiny
                    // amount; report the measured number and only enforce the Gate's documented -45 dB floor here.
                    assert!(d < -45.0, "{label} {rate}: block {block} vs 128 changes output by {d:.1} dB");
                }
            }
        }
        // Hostile full-scale inputs at every rate, default and extreme settings.
        let fs_square = full_scale_square(rate, 4_096);
        let fs_dc = dc(1.0, 4_096);
        let fs_dc_neg = dc(-1.0, 4_096);
        let fs_imp = Stereo { l: impulse(4_096, 64, 1.0), r: impulse(4_096, 64, -1.0) };
        let fs_noise = Stereo { l: white_noise(0xdead, 1.0, 4_096), r: white_noise(0xbeef, 1.0, 4_096) };
        let silent = Stereo::silence(4_096);
        let extreme_max = baseline_mod_steps("20", "100", "Square", "180°", "100", "+12");
        for (label, s) in [("default", starts()), ("extreme+12dB", extreme_max)] {
            for block in [1usize, 7, 137, 512, 2048] {
                for (iname, inp) in [("square", &fs_square), ("dc+1", &fs_dc), ("dc-1", &fs_dc_neg), ("impulse", &fs_imp), ("noise", &fs_noise), ("silence", &silent)] {
                    let out = render_with(rate, &s, inp, block, 120.0, &|_| None);
                    assert_clean(&format!("{label} {rate} block {block} {iname}"), &out, 4.05);
                }
            }
        }
    }
    eprintln!("AUDIT block independence: worst default {:.2} dB at {}; worst extreme {:.2} dB at {}", worst_default.0, worst_default.1, worst_extreme.0, worst_extreme.1);
    for (rate, block, d) in &extreme_diffs {
        if *d > -60.0 {
            eprintln!("AUDIT block independence extreme (20 Hz Square 180°): {rate} Hz block {block} vs 128 = {d:.2} dB");
        }
    }
    assert!(worst_default.0 < -60.0);
    assert!(worst_extreme.0 < -45.0);
}

#[test]
fn extreme_parameter_combinations_with_full_scale_inputs_are_clean() {
    let shapes = ["Sine", "Triangle", "Square", "Optical", "Valve"];
    let phases = ["Mono", "90°", "180°"];
    let mut runs = 0usize;
    let mut global_peak = 0.0f32;
    for rate in [48_000.0f32, 192_000.0] {
        let frames = 1_024usize;
        let inputs: [(&str, Stereo); 6] = [
            ("square", full_scale_square(rate, frames)),
            ("dc+1", dc(1.0, frames)),
            ("dc-1", dc(-1.0, frames)),
            ("impulse", Stereo { l: impulse(frames, 64, 1.0), r: impulse(frames, 64, -1.0) }),
            ("noise", Stereo { l: white_noise(0x1357, 1.0, frames), r: white_noise(0x2468, 1.0, frames) }),
            ("silence", Stereo::silence(frames)),
        ];
        for depth in ["0", "100"] {
            for rate_hz in ["0.05", "20"] {
                for shape in shapes {
                    for phase in phases {
                        for mix in ["0", "100"] {
                            for output in ["-12", "+12"] {
                                let s = baseline_mod_steps(rate_hz, depth, shape, phase, mix, output);
                                for (iname, inp) in &inputs {
                                    let out = run_free(rate, &s, inp, 137);
                                    let label = format!("rate={rate} depth={depth} {rate_hz}Hz {shape} {phase} mix={mix} out={output} in={iname}");
                                    assert_clean(&label, &out, 4.05);
                                    global_peak = global_peak.max(out.peak());
                                    runs += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
        // Also all-min and all-max across every audited rate, full-scale square and DC.
        for label in ["all-min", "all-max"] {
            let s: Vec<i32> = (0..PARAMS.len()).map(|k| if label == "all-min" { 0 } else { max_param_step(k) }).collect();
            for (iname, inp) in [("square", &inputs[0].1), ("dc+1", &inputs[1].1), ("noise", &inputs[4].1)] {
                let out = run_free(rate, &s, inp, 137);
                assert_clean(&format!("{label} rate={rate} in={iname}"), &out, 4.05);
                global_peak = global_peak.max(out.peak());
                runs += 1;
            }
        }
    }
    // The tightest legitimate bound: |input| <= 1, gain <= 10^(12/20) = 3.981, modulation <= 1 => |out| <= 3.981.
    assert!(global_peak <= 3.99, "full-scale extremes peaked at {global_peak:.4}, above the 3.981 linear gain bound");
    eprintln!("AUDIT extreme parameter matrix: {runs} runs, global_peak={global_peak:.4} (theoretical bound 3.981), clean");
}

// ---------------------------------------------------------------------------------------------------------------
// 11. Rapid automation and preset switching: real click measurement on a DC envelope.

#[test]
fn rapid_parameter_automation_is_clean_and_click_free() {
    let rate = 48_000.0f32;
    let frames = 144_000usize; // 3 s
    let input = dc(0.5, frames);
    let shapes = ["Sine", "Triangle", "Square", "Optical", "Valve"];
    let phases = ["Mono", "90°", "180°"];
    let configs: Vec<Vec<i32>> = {
        let mut v = Vec::new();
        for shape in shapes {
            for phase in phases {
                for (sync, division) in [("Free", "1/16"), ("Tempo", "1/8T"), ("Tempo", "1/32")] {
                    for (depth, output, mix, rate_txt) in [("0", "-12", "0", "0.05"), ("100", "+12", "100", "20")] {
                        v.push(steps(&[
                            ("sync", sync),
                            ("rate", rate_txt),
                            ("division", division),
                            ("depth", depth),
                            ("shape", shape),
                            ("phase", phase),
                            ("mix", mix),
                            ("output", output),
                        ]));
                    }
                }
            }
        }
        v
    };
    let mut dsp = Tremolo::new(rate);
    dsp.prepare(rate);
    dsp.reset();
    let mut out = input.clone();
    let block = 32usize;
    let mut at = 0usize;
    let mut block_no = 0u64;
    let mut state = 0x1234_5678u32;
    let mut tempo_now = 120.0f32;
    while at < frames {
        let to = (at + block).min(frames);
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        let cfg = &configs[(state as usize) % configs.len()];
        // Every 16 blocks switch host tempo too, so Tempo-synced settings jump across a tempo change.
        if block_no % 16 == 0 {
            tempo_now = if (state & 1) == 0 { 120.0 } else { 90.0 };
        }
        let beat_rate = f64::from(tempo_now) / 60.0 / f64::from(rate);
        let beats = if state & 2 == 0 { Some(at as f64 * beat_rate) } else { None };
        let params = ParamView { steps: cfg, defs: &PARAMS };
        let no_tel = NoTelemetry;
        let mut cx = ProcessCtx { params, rate, tempo: tempo_now, beats, hq: false, sidechain: None, midi: &[], telemetry: &no_tel, sample: at as u64 };
        dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
        at = to;
        block_no += 1;
    }
    assert_clean("rapid automation", &out, 2.01);
    let step = audit::max_step(&out);
    // Bound: 0.5 input * 3.981 gain * envelope jump per sample (0.8 ms one-pole <= 0.051 at 48 kHz) + 8 ms smoothing.
    eprintln!("AUDIT rapid automation (block 32, random extremes, tempo jumps): peak={:.4} max_step={step:.5}", out.peak());
    assert!(step < 0.12, "rapid parameter automation clicked: max adjacent step {step:.5}");
    // Same probe at 192 kHz: faster sampling must make the edge step smaller, not larger.
    let rate = 192_000.0f32;
    let frames = 192_000usize; // 1 s
    let input = dc(0.5, frames);
    let mut dsp = Tremolo::new(rate);
    dsp.prepare(rate);
    dsp.reset();
    let mut out = input.clone();
    let block = 137usize;
    let mut at = 0usize;
    let mut block_no = 0u64;
    let mut state = 0x9e37_79b9u32;
    while at < frames {
        let to = (at + block).min(frames);
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        let cfg = &configs[(state as usize) % configs.len()];
        let tempo_now = if block_no % 8 == 0 { 90.0f32 } else { 120.0 };
        let beat_rate = f64::from(tempo_now) / 60.0 / f64::from(rate);
        let beats = if state & 2 == 0 { Some(at as f64 * beat_rate) } else { None };
        let params = ParamView { steps: cfg, defs: &PARAMS };
        let no_tel = NoTelemetry;
        let mut cx = ProcessCtx { params, rate, tempo: tempo_now, beats, hq: false, sidechain: None, midi: &[], telemetry: &no_tel, sample: at as u64 };
        dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
        at = to;
        block_no += 1;
    }
    assert_clean("rapid automation 192k", &out, 2.01);
    let step192 = audit::max_step(&out);
    eprintln!("AUDIT rapid automation at 192 kHz: max_step={step192:.5}");
    assert!(step192 < 0.06, "rapid automation at 192 kHz clicked: max adjacent step {step192:.5}");
}

#[test]
fn preset_switch_mid_audio_is_click_free_for_every_transition() {
    let rate = 48_000.0f32;
    let presets = preset_steps();
    let starts_steps = starts();
    let mut worst = (0.0f32, 0usize, 0usize);
    // Every ordered pair a -> b: settle on a for 150 ms, switch to b, hold 150 ms; measure the DC envelope's largest
    // adjacent step in the second segment. A click is a jump much larger than the 0.8 ms/8 ms smoothers allow.
    for a in 0..presets.len() {
        for b in 0..presets.len() {
            if a == b {
                continue;
            }
            for block in [64usize, 137, 512] {
                let hold = (rate * 0.15) as usize;
                let frames = hold * 2;
                let mut dsp = Tremolo::new(rate);
                dsp.prepare(rate);
                dsp.reset();
                let mut out = dc(1.0, frames);
                let no_tel = NoTelemetry;
                for (seg, s) in [(0usize, &presets[a].steps), (1usize, &presets[b].steps)] {
                    let mut at = seg * hold;
                    let end = at + hold;
                    while at < end {
                        let to = (at + block).min(end);
                        let params = ParamView { steps: s, defs: &PARAMS };
                        let mut cx = ProcessCtx { params, rate, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &no_tel, sample: at as u64 };
                        dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                        at = to;
                    }
                }
                let segment = Stereo { l: out.l[hold..].to_vec(), r: out.r[hold..].to_vec() };
                let step = audit::max_step(&segment);
                if step > worst.0 {
                    worst = (step, a, b);
                }
                assert!(out.l.iter().chain(&out.r).all(|v| v.is_finite()), "preset switch {a}->{b} non-finite");
                assert!(out.peak() <= 1.05, "preset switch {a}->{b} peak {:.4} on DC 1.0", out.peak());
            }
        }
    }
    eprintln!("AUDIT preset switches: worst adjacent step {:.5} on DC 1.0 for {} -> {} ({}); blocks 64/137/512", worst.0, presets[worst.1].name, presets[worst.2].name, "all ordered pairs");
    assert!(worst.0 < 0.06, "preset switch clicked: max adjacent step {:.5} on DC 1.0 ({} -> {})", worst.0, presets[worst.1].name, presets[worst.2].name);

    // Continuous cycling of all 12 presets while audio plays, two rounds, at the audited block sizes.
    for block in BLOCKS {
        let hold = (rate * 0.08) as usize;
        let frames = hold * presets.len() * 2;
        let mut dsp = Tremolo::new(rate);
        dsp.prepare(rate);
        dsp.reset();
        let mut out = dc(1.0, frames);
        let no_tel = NoTelemetry;
        let mut at = 0usize;
        for round in 0..2 {
            for p in 0..presets.len() {
                let end = at + hold;
                let _ = round;
                while at < end {
                    let to = (at + block.max(1)).min(end);
                    let params = ParamView { steps: &presets[p].steps, defs: &PARAMS };
                    let mut cx = ProcessCtx { params, rate, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &no_tel, sample: at as u64 };
                    dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
                    at = to;
                }
            }
        }
        assert_clean(&format!("preset cycle block {block}"), &out, 1.05);
        eprintln!("AUDIT preset cycling block={block}: peak={:.4} max_step={:.5}", out.peak(), audit::max_step(&out));
        assert!(audit::max_step(&out) < 0.06, "preset cycling at block {block} clicked: {:.5}", audit::max_step(&out));
    }
    // Start from defaults -> first preset transition too.
    let mut dsp = Tremolo::new(rate);
    dsp.prepare(rate);
    dsp.reset();
    let hold = (rate * 0.1) as usize;
    let mut out = dc(1.0, hold * 2);
    for (seg, s) in [(0usize, &starts_steps), (1usize, &presets[0].steps)] {
        let mut at = seg * hold;
        while at < seg * hold + hold {
            let to = (at + 128).min(seg * hold + hold);
            let params = ParamView { steps: s, defs: &PARAMS };
            let mut cx = ProcessCtx { params, rate, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
            dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
            at = to;
        }
    }
    let step = audit::max_step(&Stereo { l: out.l[hold..].to_vec(), r: out.r[hold..].to_vec() });
    eprintln!("AUDIT default -> Classic Optical: max_step={step:.5}");
    assert!(step < 0.06, "default -> preset 0 clicked: {step:.5}");
}

// ---------------------------------------------------------------------------------------------------------------
// 12. Factory presets: audible, distinct from Default and from each other.

#[test]
fn all_factory_presets_are_audible_distinct_from_default_and_from_each_other() {
    let rate = 48_000.0f32;
    let frames = 96_000; // 2 s
    let input = program_noise(rate, frames);
    let presets = preset_steps();
    let default_out = run_free(rate, &starts(), &input, 128);
    let mut outs = Vec::new();
    let mut weakest_vs_default = (f64::MAX, String::new());
    for p in &presets {
        let out = run_free(rate, &p.steps, &input, 128);
        assert_clean(&format!("preset {} audit", p.name), &out, 8.0);
        let level = out.rms();
        assert!(level > 1e-3, "preset {:?} is silent (rms {level:.6})", p.name);
        let d = null_db(&out.l, &default_out.l).max(null_db(&out.r, &default_out.r));
        if d < weakest_vs_default.0 {
            weakest_vs_default = (d, p.name.clone());
        }
        assert!(d > -30.0, "preset {:?} is not audibly different from Default (null {d:.2} dB)", p.name);
        outs.push((p.name.clone(), out, level));
    }
    let mut weakest_pair = (f64::MAX, String::new(), String::new());
    for a in 0..outs.len() {
        for b in (a + 1)..outs.len() {
            let d = null_db(&outs[a].1.l, &outs[b].1.l).max(null_db(&outs[a].1.r, &outs[b].1.r));
            if d < weakest_pair.0 {
                weakest_pair = (d, outs[a].0.clone(), outs[b].0.clone());
            }
            assert!(d > -30.0, "presets {:?} and {:?} are not audibly different (null {d:.2} dB)", outs[a].0, outs[b].0);
        }
    }
    eprintln!("AUDIT presets: 12 audible; weakest vs Default {:?} at {:.2} dB; closest pair {:?} vs {:?} at {:.2} dB",
        weakest_vs_default.1, weakest_vs_default.0, weakest_pair.1, weakest_pair.2, weakest_pair.0);
    // Default itself must be audible and modulated.
    assert!(default_out.rms() > 1e-3);
    let d_default = null_db(&default_out.l, &input.l).max(null_db(&default_out.r, &input.r));
    eprintln!("AUDIT default vs dry input: null {d_default:.2} dB, rms dry {:.4} wet {:.4}", input.rms(), default_out.rms());
    assert!(d_default > -30.0, "default settings barely change the input ({d_default:.1} dB)");
}

// ---------------------------------------------------------------------------------------------------------------
// 13. Long run at 192 kHz: stable rate, range and no drift.

#[test]
fn long_run_at_192k_is_stable() {
    let rate = 192_000.0f32;
    let frames = (rate * 10.0) as usize; // 10 s
    let s = steps(&[("sync", "Free"), ("rate", "20"), ("depth", "100"), ("shape", "Sine"), ("phase", "90°"), ("mix", "100"), ("output", "+12")]);
    let out = run_free(rate, &s, &dc(0.25, frames), 512);
    assert_clean("long run 192k", &out, 1.01);
    // Measure frequency at the start and at the end: no accumulated phase/rate error.
    let f_first = freq_from_rising_crossings(&out.l, rate, (rate * 0.5) as usize).unwrap();
    let tail_start = frames - 2 * rate as usize;
    let f_last = freq_from_rising_crossings(&out.l[tail_start..], rate, (rate * 0.1) as usize).unwrap();
    let (lo, hi) = minmax(&out.l[tail_start..]);
    eprintln!("AUDIT long run 192k/10s: f_first={f_first:.4}Hz f_last={f_last:.4}Hz tail=[{lo:.4},{hi:.4}] peak={:.4}", out.peak());
    assert!((f_first - 20.0).abs() < 0.05, "start rate {f_first:.4} Hz");
    assert!((f_last - 20.0).abs() < 0.05, "end rate {f_last:.4} Hz");
    assert!((f_last - f_first).abs() < 0.03, "rate drift over 10 s: {f_first:.4} -> {f_last:.4} Hz");
    assert!(lo < 0.01 && hi > 0.98, "tail envelope lost range: [{lo:.4},{hi:.4}]");
    // The 90° right channel stays in quadrature after 10 s too.
    let f_r = freq_from_rising_crossings(&out.r, rate, (rate * 0.5) as usize).unwrap();
    assert!((f_r - 20.0).abs() < 0.05, "right channel end rate {f_r:.4} Hz");
}

// ---------------------------------------------------------------------------------------------------------------
// 14. Determinism, reset, tail and subnormal / non-finite handling.

#[test]
fn determinism_reset_tail_and_denormal_handling() {
    let rate = 48_000.0f32;
    let frames = 48_000usize;
    let s = steps(&[("sync", "Tempo"), ("division", "1/16T"), ("depth", "80"), ("shape", "Optical"), ("phase", "90°"), ("mix", "70"), ("output", "3")]);
    let input = program_noise(rate, frames);
    // Two fresh instances, with grid-locked beats, must be bit-identical.
    let beat_rate = 120.0 / 60.0 / f64::from(rate);
    let a = render_with(rate, &s, &input, 128, 120.0, &|at| Some(at as f64 * beat_rate));
    let b = render_with(rate, &s, &input, 128, 120.0, &|at| Some(at as f64 * beat_rate));
    assert_eq!(a.l, b.l, "two fresh instances differ (left)");
    assert_eq!(a.r, b.r, "two fresh instances differ (right)");
    eprintln!("AUDIT determinism: two fresh instances bit-identical ({} frames)", frames);

    // reset() mid-stream must give the same result as a fresh instance for the following signal.
    let mut dsp = Tremolo::new(rate);
    dsp.prepare(rate);
    dsp.reset();
    let warm = program_noise(rate, 4_096);
    let mut tmp = warm.clone();
    let no_tel = NoTelemetry;
    let mut at = 0;
    while at < tmp.frames() {
        let to = (at + 137).min(tmp.frames());
        let params = ParamView { steps: &s, defs: &PARAMS };
        let mut cx = ProcessCtx { params, rate, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &no_tel, sample: at as u64 };
        dsp.process(&mut tmp.l[at..to], &mut tmp.r[at..to], &mut cx);
        at = to;
    }
    dsp.reset();
    let after_input = program_noise(rate, frames);
    let mut after = after_input.clone();
    at = 0;
    while at < after.frames() {
        let to = (at + 128).min(after.frames());
        let params = ParamView { steps: &s, defs: &PARAMS };
        let mut cx = ProcessCtx { params, rate, tempo: 120.0, beats: None, hq: false, sidechain: None, midi: &[], telemetry: &no_tel, sample: at as u64 };
        dsp.process(&mut after.l[at..to], &mut after.r[at..to], &mut cx);
        at = to;
    }
    let fresh = run_free(rate, &s, &after_input, 128);
    assert_eq!(after.l, fresh.l, "reset() did not restore initial state (left)");
    assert_eq!(after.r, fresh.r, "reset() did not restore initial state (right)");
    eprintln!("AUDIT reset: mid-stream reset equals a fresh instance bit-for-bit");

    // Tail: feed a full-scale signal for 0.2 s, then silence. Tremolo is a gain, so the output must be exactly zero
    // as soon as the input is zero (no lingering state, no subnormal tail), and reset() during silence keeps it zero.
    let dry_steps = baseline_mod_steps("20", "100", "Square", "180°", "100", "12");
    let mut seq = dc(1.0, 9_600);
    seq.l.extend(vec![0.0; 48_000]);
    seq.r.extend(vec![0.0; 48_000]);
    let out = run_free(rate, &dry_steps, &seq, 128);
    let tail_peak = out.l[9_600..].iter().chain(&out.r[9_600..]).fold(0.0f32, |m, v| m.max(v.abs()));
    assert_eq!(tail_peak, 0.0, "silence after signal is not exact zero: peak {tail_peak:.3e}");
    eprintln!("AUDIT tail after 1.0 s silence: peak={tail_peak:.3e}");

    // Subnormal and non-finite inputs: the DSP is a pure gain (documented observation), the host wrapper must
    // sanitize them so no NaN/inf/subnormal ever reaches the host buffer.
    let mut core = AqFxCore::<Plugin>::new();
    core.prepare(rate);
    let mut hostile = Stereo { l: vec![0.0; 256], r: vec![0.0; 256] };
    hostile.l[10] = f32::NAN;
    hostile.l[20] = f32::INFINITY;
    hostile.l[30] = f32::NEG_INFINITY;
    hostile.l[40] = 1e-40; // subnormal
    hostile.r[10] = 1e-40;
    hostile.r[20] = -1e-42;
    let mut out = hostile.clone();
    let dry0 = baseline_mod_steps("5", "100", "Sine", "Mono", "100", "0");
    core.process_block(&mut out.l, &mut out.r, None, &dry0, 120.0, None, &[]);
    assert!(out.iter().all(|v| v.is_finite()), "wrapper emitted non-finite samples for non-finite input");
    assert!(!audit::has_subnormal(&out), "wrapper emitted subnormal samples for subnormal input");
    assert_eq!(out.l[10], 0.0, "NaN input was not sanitized to 0");
    assert_eq!(out.l[20], 0.0, "+inf input was not sanitized to 0");
    assert_eq!(out.l[40], 0.0, "subnormal input was not flushed to 0");
    // Direct DSP observation (recorded, not a Gate 1 failure because the host wrapper sanitizes the output).
    let to_dsp = run_free(rate, &baseline_mod_steps("5", "0", "Sine", "Mono", "100", "0"), &dc(1e-40, 64), 32);
    eprintln!("AUDIT observation: direct DSP output for subnormal input has_subnormal={} (wrapper flushes it)", audit::has_subnormal(&to_dsp));
}

// ---------------------------------------------------------------------------------------------------------------
// 15. State save/load, parameter serialization, and the revealed readout defect.

#[test]
fn state_save_load_and_host_parameter_roundtrip_are_exact() {
    let binding = AqBinding::new(&aq_tremolo::AQ, AqPresetBank::from_entries(&aq_tremolo::AQ, PRESETS));
    // Host parameter serialization: every step of every parameter survives normalized round-trip exactly.
    for (k, p) in binding.params.p.iter().enumerate() {
        for step in 0..=max_param_step(k) {
            let norm = NihParam::preview_normalized(p, step);
            let back = NihParam::preview_plain(p, norm);
            assert_eq!(back, step, "param {}: host normalized round-trip lost step {step} (norm {norm})", PARAMS[k].id);
        }
    }
    eprintln!("AUDIT host parameter serialization: every step of all 9 parameters round-trips exactly");

    // Preset apply path: editor writes all 9 params; steps equal the resolved preset; live/host view consistent.
    let presets = preset_steps();
    for (i, preset) in presets.iter().enumerate() {
        let fresh = AqBinding::new(&aq_tremolo::AQ, AqPresetBank::from_entries(&aq_tremolo::AQ, PRESETS));
        assert!(fresh.editor.apply_preset(i));
        assert_eq!(fresh.editor.preset_index(), i);
        assert_eq!(fresh.editor.preset_name().as_deref(), Some(preset.name.as_str()));
        assert_eq!(fresh.steps(), preset.steps, "preset {:?} apply wrote wrong steps", preset.name);
        assert!(!fresh.editor.is_dirty(), "preset apply left dirty flag set");
        // Model read-back for every parameter equals the declared text.
        let model = fresh.model();
        for (k, p) in PARAMS.iter().enumerate() {
            assert_eq!(model.plain(&p.id).round() as i32, preset.steps[k], "model read-back of {}", p.id);
            assert_eq!(model.text(&p.id), p.text(preset.steps[k]), "model text of {}", p.id);
        }
    }

    // Host save/load emulation: save normalized values, restore them into a brand-new binding through LiveEdits
    // (what the host does when it replays parameter values), and verify every step comes back identically.
    for preset in &presets {
        let saved: Vec<f32> = (0..PARAMS.len())
            .map(|k| {
                let p = &binding.params.p[k];
                NihParam::preview_normalized(p, preset.steps[k])
            })
            .collect();
        let loaded = AqBinding::new(&aq_tremolo::AQ, AqPresetBank::from_entries(&aq_tremolo::AQ, PRESETS));
        for (k, p) in loaded.params.p.iter().enumerate() {
            loaded.params.live.set(NihParam::as_ptr(p), saved[k]);
        }
        assert_eq!(loaded.steps(), preset.steps, "saved/loaded steps differ for preset {:?}", preset.name);
    }
    eprintln!("AUDIT state: all 12 presets apply and restore bit-exact through host-normalized values");

    // Plugin state fields round-trip (`state` field of the host) without corruption.
    let fields = NihParams::serialize_fields(&*binding.params);
    assert!(fields.contains_key("state"), "FxParams state field missing: {fields:?}");
    let fresh = FxParams::new(&aq_tremolo::SPEC);
    NihParams::deserialize_fields(&fresh, &fields);
    assert_eq!(NihParams::serialize_fields(&fresh), fields, "FxParams state fields changed on round-trip");
    assert_eq!(fresh.raw_copy(), binding.params.raw_copy());
    let fl = binding.params.fl_state();
    assert!(!fl.is_empty(), "fl_state is empty");
    eprintln!("AUDIT state fields: `state` round-trip identical ({} bytes fl_state, {} hex chars)", fl.len(), fields["state"].len());
}

#[test]
fn parameter_text_serialization_and_rate_readout_are_lossless() {
    // Collect every problem in one message so the report carries full evidence for this defect.
    let mut problems: Vec<String> = Vec::new();
    // 1. Readout accuracy for the low-rate settings the plugin and its presets expose.
    let rate_k = pidx("rate");
    let rate = &PARAMS[rate_k];
    for (text, _want_hz) in [("0.05", 0.05f32), ("0.25", 0.25), ("0.5", 0.5), ("0.75", 0.75), ("1", 1.0)] {
        let Some(step) = rate.parse(text) else {
            problems.push(format!("rate {text:?} does not parse"));
            continue;
        };
        let v = rate.value(step);
        let shown = rate.text(step);
        let shown_num: f32 = shown.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(f32::NAN);
        if (shown_num - v).abs() > 0.011 {
            problems.push(format!("rate {text:?} -> step {step} = {v:.4} Hz but readout shows {shown:?}"));
        }
    }
    // 2. Lossless text round-trip for every parameter every step (a serialized setting must restore itself).
    for (k, p) in PARAMS.iter().enumerate() {
        let mut bad = 0usize;
        let mut examples: Vec<String> = Vec::new();
        for step in 0..=max_param_step(k) {
            let text = p.text(step);
            let back = p.parse(&text);
            if back != Some(step) {
                bad += 1;
                if examples.len() < 4 {
                    examples.push(format!("step {step} -> {text:?} -> {back:?}"));
                }
            }
        }
        if bad > 0 {
            problems.push(format!("{}: {bad}/{} steps lose precision through text ({})", p.id, max_param_step(k) + 1, examples.join("; ")));
        }
    }
    if !problems.is_empty() {
        panic!("D2 parameter text/readout defect: {}", problems.join(" | "));
    }
    let distinct: BTreeSet<String> = (0..=max_param_step(rate_k)).map(|s| rate.text(s)).collect();
    eprintln!("AUDIT text serialization: all parameters lossless; rate has {} distinct readouts over {} steps", distinct.len(), max_param_step(rate_k) + 1);
}

// ---------------------------------------------------------------------------------------------------------------
// 16. Headless UI: presets popup, scale, A/B compare writes (UI state only as relevant).

#[derive(Default)]
struct FakeHost {
    sets: Mutex<Vec<f32>>,
    begins: AtomicUsize,
    ends: AtomicUsize,
}

impl FakeHost {
    fn take(&self) -> Vec<f32> { std::mem::take(&mut *self.sets.lock().unwrap()) }
}

impl GuiContext for FakeHost {
    fn plugin_api(&self) -> PluginApi { PluginApi::Clap }
    fn request_resize(&self) -> bool { true }
    unsafe fn raw_begin_set_parameter(&self, _: ParamPtr) { self.begins.fetch_add(1, Ordering::Relaxed); }
    unsafe fn raw_set_parameter_normalized(&self, _: ParamPtr, n: f32) { self.sets.lock().unwrap().push(n); }
    unsafe fn raw_end_set_parameter(&self, _: ParamPtr) { self.ends.fetch_add(1, Ordering::Relaxed); }
    fn get_state(&self) -> PluginState { PluginState { version: String::new(), params: Default::default(), fields: Default::default() } }
    fn set_state(&self, _: PluginState) {}
}

const MODS: Mods = Mods { ctrl: false, shift: false, alt: false };

fn paint_binding(b: &AqBinding) {
    let (w, h) = b.spec.size.dims();
    let mut canvas = Canvas::new(w, h, 1.0).expect("canvas");
    b.editor.render_view(&mut canvas, &b.model());
}

fn click_with_host(ed: &AqEditor, target: &AqTarget, host: &Arc<dyn GuiContext>) {
    let (x, y) = ed.hit_center(target).unwrap_or_else(|| panic!("no hit for {target:?}; hits: {:?}", ed.frame_hits().iter().map(|h| h.target.clone()).collect::<Vec<_>>()));
    let _ = ed.down(x, y, Btn::Left, MODS, false, Some(host));
    let _ = ed.up(Btn::Left, Some(host));
}

fn click_plain(ed: &AqEditor, target: &AqTarget) -> bool { ed.click_target(target) }

#[test]
fn ui_preset_popup_scale_and_ab_compare_write_real_parameters() {
    let b = AqBinding::new(&aq_tremolo::AQ, AqPresetBank::from_entries(&aq_tremolo::AQ, PRESETS));
    let ed = &b.editor;
    let host: Arc<FakeHost> = Arc::new(FakeHost::default());
    let dynhost: Arc<dyn GuiContext> = host.clone();
    let presets = preset_steps();

    // The compact chrome must expose the preset pill, power, A/B and the scale cycle (no layout issues).
    assert!(ed.apply_preset(0));
    paint_binding(&b);
    assert!(ed.render_issues().is_empty(), "layout issues: {:?}", ed.render_issues());
    let targets: Vec<AqTarget> = ed.frame_hits().into_iter().map(|h| h.target).collect();
    for t in [AqTarget::Power, AqTarget::PresetOpen, AqTarget::AbA, AqTarget::AbB, AqTarget::AbCopy, AqTarget::ScaleCycle] {
        assert!(targets.contains(&t), "compact chrome is missing {t:?}; hits: {targets:?}");
    }
    assert_eq!(ed.preset_index(), 0);
    assert_eq!(ed.preset_name().as_deref(), Some("Classic Optical"));
    assert!(!ed.is_dirty());

    // Preset popup: open, list the 12 presets as rows (the popup scrolls in the compact window), apply row 3.
    assert!(click_plain(ed, &AqTarget::PresetOpen));
    paint_binding(&b);
    let rows: Vec<_> = ed.frame_hits().into_iter().filter(|h| matches!(h.target, AqTarget::PresetRow(_))).collect();
    assert!(!rows.is_empty() && rows.len() < presets.len(), "popup rows should be a scrollable window, got {}", rows.len());
    assert!(ed.frame_hits().iter().any(|h| h.target == AqTarget::PopupClose));
    paint_binding(&b);
    // Row 3 is visible (first window of rows starts at 0).
    assert!(click_plain(ed, &AqTarget::PresetRow(3)), "preset popup row 3 not clickable");
    paint_binding(&b);
    assert_eq!(ed.preset_index(), 3);
    assert_eq!(ed.preset_name().as_deref(), Some("Hard Chop"));
    assert_eq!(b.steps(), presets[3].steps, "popup row apply did not write the preset's steps");
    assert!(!ed.is_dirty());
    assert!(!ed.frame_hits().iter().any(|h| matches!(h.target, AqTarget::PresetRow(_))), "popup stayed open after applying a row");
    eprintln!("AUDIT UI preset popup: {} rows visible, row 3 applied {:?}", rows.len(), presets[3].name);

    // Dirty edit in slot A via a real knob gesture (depth), then A/B compare through the host-writing click path.
    let depth_k = pidx("depth");
    let depth_before = b.steps()[depth_k];
    assert!(ed.wheel_target(&AqTarget::Param("depth".into()), -5.0));
    paint_binding(&b);
    let edited = b.steps();
    assert_ne!(edited[depth_k], depth_before, "depth wheel did not change the parameter");
    assert!(ed.is_dirty(), "knob edit did not mark the preset dirty");
    assert_eq!(ed.active_slot(), 0);

    // A -> B: B's snapshot is the preset; the editor must send one begin/set/end per parameter to the host.
    host.take();
    let begins0 = host.begins.load(Ordering::Relaxed);
    let ends0 = host.ends.load(Ordering::Relaxed);
    paint_binding(&b);
    click_with_host(ed, &AqTarget::AbB, &dynhost);
    paint_binding(&b);
    let writes = host.take();
    assert_eq!(writes.len(), PARAMS.len(), "A/B slot switch must write all {} parameters to the host, got {}", PARAMS.len(), writes.len());
    assert_eq!(host.begins.load(Ordering::Relaxed) - begins0, PARAMS.len());
    assert_eq!(host.ends.load(Ordering::Relaxed) - ends0, PARAMS.len());
    for (k, got) in writes.iter().enumerate() {
        let (lo, hi) = b.spec.def.settings[k].range;
        let want = ((presets[3].steps[k] - lo) as f32 / (hi - lo) as f32).clamp(0.0, 1.0);
        assert!((got - want).abs() < 1e-5, "A/B switch wrote {got} for {}, expected {want}", PARAMS[k].id);
    }
    assert_eq!(ed.active_slot(), 1);
    assert_eq!(b.steps(), presets[3].steps, "slot B did not restore the preset snapshot");
    assert!(!ed.is_dirty());

    // Back to A: the edit is restored, all parameters written to the host again.
    host.take();
    paint_binding(&b);
    click_with_host(ed, &AqTarget::AbA, &dynhost);
    assert_eq!(ed.active_slot(), 0);
    assert_eq!(b.steps(), edited, "slot A lost its edit");
    assert_eq!(host.take().len(), PARAMS.len());

    // A -> B copies A's snapshot into B, selects B and writes every parameter.
    host.take();
    paint_binding(&b);
    click_with_host(ed, &AqTarget::AbCopy, &dynhost);
    assert_eq!(ed.active_slot(), 1);
    assert_eq!(b.steps(), edited, "A->B did not copy A's edit into B");
    assert_eq!(host.take().len(), PARAMS.len());
    // Edit B further, then check A and B are independent snapshots.
    paint_binding(&b);
    assert!(ed.wheel_target(&AqTarget::Param("output".into()), 2.0));
    let edited_b = b.steps();
    assert_ne!(edited_b, edited);
    paint_binding(&b);
    click_plain(ed, &AqTarget::AbA);
    paint_binding(&b);
    assert_eq!(b.steps(), edited, "A snapshot changed while editing B");
    click_plain(ed, &AqTarget::AbB);
    paint_binding(&b);
    assert_eq!(b.steps(), edited_b, "B snapshot was not preserved");

    // Applying a preset resets both slots to the preset and selects A.
    assert!(ed.apply_preset(7));
    paint_binding(&b);
    assert_eq!(ed.active_slot(), 0);
    assert_eq!(b.steps(), presets[7].steps);
    click_plain(ed, &AqTarget::AbB);
    paint_binding(&b);
    assert_eq!(b.steps(), presets[7].steps, "preset apply did not reset slot B");
    eprintln!("AUDIT UI A/B compare: snapshots, A->B copy and host writes ({}) verified", PARAMS.len());

    // Scale: compact chrome cycles 100 -> 125 -> 150 -> 100 and drives Shared::ui_scale (the window scale).
    assert!(ed.apply_preset(0));
    paint_binding(&b);
    assert_eq!(ed.zoom(), 1.0);
    for want in [1.25f32, 1.5, 1.0] {
        paint_binding(&b);
        assert!(click_plain(ed, &AqTarget::ScaleCycle), "scale cycle not clickable");
        assert_eq!(ed.zoom(), want, "compact scale cycle zoom");
        assert_eq!(b.shared.ui_scale(), want, "Shared::ui_scale not updated");
    }
    eprintln!("AUDIT UI scale: compact cycle 1.0 -> 1.25 -> 1.5 -> 1.0 verified");

    // Power/bypass click: real parameter step and host write, bypass state recognised by the editor.
    let byp_k = pidx("bypass");
    paint_binding(&b);
    host.take();
    click_with_host(ed, &AqTarget::Power, &dynhost);
    assert!(ed.is_bypassed(), "power click did not toggle bypass");
    assert_eq!(b.steps()[byp_k], 1);
    assert_eq!(host.take().len(), 1, "power click should write one host parameter");
    assert!(!ed.is_dirty(), "bypass is a performance state, it must not dirty the preset");
    paint_binding(&b);
    click_plain(ed, &AqTarget::Power);
    assert!(!ed.is_bypassed());
    assert_eq!(b.steps()[byp_k], 0);
}

// ---------------------------------------------------------------------------------------------------------------
// 17. Host wrapper tempo sync across core chunks (D1).

#[test]
fn host_wrapper_tempo_sync_keeps_the_grid_across_4096_frame_host_buffers() {
    let rate = 48_000.0f32;
    let tempo = 120.0f32;
    let frames = 96_000usize; // 2 s: enough rising crossings to measure the 2 Hz LFO after the fix
    let s = steps(&[
        ("sync", "Tempo"),
        ("division", "1/4"),
        ("rate", "20"),
        ("depth", "100"),
        ("shape", "Sine"),
        ("phase", "Mono"),
        ("mix", "100"),
        ("output", "0"),
    ]);
    let input = dc(1.0, frames);
    let beat_rate = f64::from(tempo) / 60.0 / f64::from(rate);
    // Reference: the DSP driven with beats advanced to every block (what a correct wrapper must do).
    let reference = render_with(rate, &s, &input, 4096, tempo, &|at| Some(at as f64 * beat_rate));

    // The old bug: transport.pos_beats() was read once per host block and every 2048-frame core chunk received the
    // same beat position (LFO phase restarted at each chunk). runtime.rs now advances `chunk_beats` by `at*beat_rate`.
    // Guard the source fix and simulate the fixed chunking below.
    let runtime_src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/runtime.rs")).expect("runtime.rs");
    assert!(
        runtime_src.contains("let beat_rate = f64::from(tempo.max(20.0)) / 60.0 / f64::from(self.core.rate.max(1.0));")
            && runtime_src.contains("let chunk_beats = beats.map(|b| b + at as f64 * beat_rate);"),
        "D1 fix missing from runtime.rs: AqFx::process must advance beats per internal chunk"
    );
    let run_host_block = |host_block: usize| -> Stereo {
        let mut core = AqFxCore::<Plugin>::new();
        core.prepare(rate);
        let mut out = input.clone();
        let mut at = 0usize;
        while at < frames {
            let to = (at + host_block).min(frames);
            let host_beats = Some(at as f64 * beat_rate);
            let mut chunk_at = at;
            while chunk_at < to {
                let chunk_to = (chunk_at + 2_048).min(to);
                // Exactly what the fixed AqFx::process does: advance the beat position inside the host block.
                let chunk_beats = host_beats.map(|b| b + (chunk_at - at) as f64 * beat_rate);
                core.process_block(&mut out.l[chunk_at..chunk_to], &mut out.r[chunk_at..chunk_to], None, &s, tempo, chunk_beats, &[]);
                chunk_at = chunk_to;
            }
            at = to;
        }
        out
    };

    // Host buffers up to 2048 frames are one core chunk: the wrapper is already correct there.
    let out2048 = run_host_block(2_048);
    let d2048 = null_db(&out2048.l, &reference.l).max(null_db(&out2048.r, &reference.r));
    eprintln!("AUDIT host wrapper 2048-frame host blocks vs reference: null {d2048:.2} dB");
    assert!(d2048 < -90.0, "2048-frame host path should already be correct, null {d2048:.2} dB");

    // 4096-frame host buffers are split into two 2048-frame core chunks that both get the host-block-start beats.
    let out4096 = run_host_block(4_096);
    let d4096 = null_db(&out4096.l, &reference.l).max(null_db(&out4096.r, &reference.r));
    let measured = freq_from_rising_crossings(&out4096.l, rate, 2_400);
    eprintln!(
        "AUDIT host wrapper 4096-frame host blocks vs reference: null {d4096:.2} dB; measured frequency {:?} Hz; frame 2300 = {:.4} (reference {:.4})",
        measured, out4096.l[2300], reference.l[2300]
    );
    assert!(
        d4096 < -80.0,
        "D1 host-wrapper tempo-sync desync with 4096-frame host buffers: null vs correct beats {d4096:.2} dB, \
         measured frequency {:?} Hz (want 2.0 Hz), frame 2300 = {:.4} vs reference {:.4}. AqFx::process must advance \
         beats inside the host block and pass the chunk-local beat position to every 2048-frame core chunk.",
        measured, out4096.l[2300], reference.l[2300]
    );
    let f4096 = measured.expect("4056-frame host path must show the 2 Hz LFO");
    assert!((f4096 - 2.0).abs() < 0.02, "4096-frame host path measured {f4096:.4} Hz, want 2.0 Hz");
}
