// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! AQ Audit Gate 1 — functional, DSP and robustness checks shared by every plugin.
//!
//! A plugin's own `#[test]` calls [`audit_effect`] or [`audit_instrument`] with its declared parameters, presets and a
//! profile stating its expected contract (latency, tails, pass-through meters). The independent auditor also runs
//! these benches and its own signal-specific measurements. Every failure names the plugin, rate, block and reason.

use std::collections::BTreeSet;

use aquila_fx::control::{Param, Scale};

use crate::audit::{Stereo, finite_below, has_subnormal, impulse, null_db, peak_db, peak_frequency, rms, sine, white_noise};
use crate::bench::{TimedMidi, chord, render_instrument, run_effect_events};
use crate::core::{AqEffect, AqSynth, MidiMsg, NoTelemetry};
use crate::presets::{PresetTable, ResolvedPreset, resolve_params};

pub const RATES: [f32; 5] = [44_100.0, 48_000.0, 88_200.0, 96_000.0, 192_000.0];
pub const BLOCKS: [usize; 8] = [32, 64, 128, 512, 2048, 1, 7, 137];

/// What an effect declares about its intended behaviour, so generic checks do not mistake a clean meter or a
/// deliberately delayed linear-phase EQ for a broken effect.
#[derive(Clone, Copy, Debug)]
pub struct FxProfile {
    /// Default settings leave the signal untouched (pure meter, flat EQ, unity matrix, ...).
    pub transparent: bool,
    /// Block-size independent processing is expected; FFT-based effects may vary slightly per host block.
    pub block_dependent: bool,
    /// Largest acceptable peak at extreme settings (linear).
    pub max_peak: f32,
    /// Seconds of silence after which the tail must be below 2e-4.
    pub tail_s: f32,
    /// Latency declared at 48 kHz with default settings.
    pub latency_48k: u32,
    /// Factory preset bounds for this effect (owner requirement: 12–20 distinct presets).
    pub presets: (usize, usize),
    /// MIDI-driven effects should react to at least one note event; checked only when true.
    pub midi: bool,
    /// Maximum adjacent-sample jump allowed when a preset is applied mid-signal.
    pub click_limit: f32,
    /// The tempo of the song that plays during the audit, for an effect that only works while one does.
    pub song: Option<f32>,
    /// How many frames of each preset are compared.
    pub probe: usize,
    /// It opens doing nothing, as an equalizer does, and its first preset goes back to that.
    pub opens_flat: bool,
    /// It moves the sound in time on purpose: an impulse comes out when its wobble has it, which is no latency.
    pub wavers: bool,
    /// Presets are told apart by what they do to a song with whistles in it, low to high and on both sides, for an
    /// effect that has nothing to do in noise.
    pub musical: bool,
}

impl FxProfile {
    pub const BASE: FxProfile = FxProfile {
        transparent: false, block_dependent: false, max_peak: 8.0, tail_s: 4.0, latency_48k: 0, presets: (12, 20), midi: false,
        click_limit: 1.5, song: None, probe: 16_384, opens_flat: false, wavers: false, musical: false,
    };
}

impl Default for FxProfile {
    fn default() -> Self {
        FxProfile::BASE
    }
}

/// What an instrument declares about its intended behaviour.
#[derive(Clone, Copy, Debug)]
pub struct InstProfile {
    /// Pitched instruments must follow pitch bend in the expected direction and show a measurable fundamental.
    pub pitched: bool,
    /// Largest acceptable peak on a 16-note chord at full velocity.
    pub max_peak: f32,
    /// Seconds after all notes off (and pedal up) before the sound must be silent.
    pub tail_s: f32,
    /// Factory preset bounds for this instrument (25–40, or ≥60 for AQ Workstation / AQ Club Synth).
    pub presets: (usize, usize),
    /// Lowest expected RMS of a single middle-C note at velocity 0.8 (linear), to catch silent models.
    pub min_rms: f64,
    pub latency_48k: u32,
}

impl Default for InstProfile {
    fn default() -> Self {
        InstProfile { pitched: true, max_peak: 1.0, tail_s: 6.0, presets: (25, 40), min_rms: 0.002, latency_48k: 0 }
    }
}

fn check_finite(tag: &str, out: &Stereo, limit: f32) {
    if !out.iter().all(|v| v.is_finite()) {
        panic!("{tag}: non-finite sample (NaN/inf)");
    }
    if has_subnormal(out) {
        panic!("{tag}: subnormal sample produced (bad for realtime CPUs)");
    }
    let p = out.peak();
    assert!(p <= limit, "{tag}: peak {p:.3} exceeds safe limit {limit:.3}");
}

fn starts(defs: &'static [Param]) -> Vec<i32> {
    defs.iter().map(|p| p.start).collect()
}

fn step_bounds(p: &Param) -> (i32, i32) {
    match p.scale {
        Scale::Even { steps, .. } => (0, steps),
        Scale::Ratio { .. } => (0, 600),
        Scale::Names(names) => (0, names.len() as i32 - 1),
    }
}

fn check_texts(name: &str, defs: &'static [Param]) {
    let mut names = BTreeSet::new();
    for p in defs {
        assert!(names.insert(p.name), "{name}: two parameters share the name {:?} (preset files are keyed by name)", p.name);
        let (lo, hi) = step_bounds(p);
        for step in lo..=hi {
            let text = p.text(step);
            let back = p.parse(&text).unwrap_or_else(|| panic!("{name}: {} step {step} text {text:?} does not parse back", p.id));
            // Even/choice scales must be lossless through the displayed text (a 0.5 Hz rate must not display "1 Hz").
            // A 600-step ratio scale rounds its display (e.g. 1.00 s ↔ 998 ms at the boundary); allow only a tiny
            // quantization distance there, never the 69-step error of an integer-formatted sub-1 Hz rate.
            if matches!(p.scale, Scale::Ratio { .. }) {
                assert!((back - step).abs() <= 8, "{name}: {} step {step} displays as {text:?} but reads back {back} steps away", p.id);
                assert_eq!(p.text(back).is_empty(), false);
            } else {
                assert_eq!(p.text(back), text, "{name}: {} text round-trip at step {step}", p.id);
                assert_eq!(back, step, "{name}: {} step {step} displays as {text:?} but reads back as step {back}", p.id);
            }
        }
        assert!(p.parse("nonsense").is_none(), "{name}: {} parses nonsense", p.id);
    }
}

fn check_preset_texts(name: &str, defs: &'static [Param], table: PresetTable) {
    for (pname, changes) in table {
        for (id, text) in *changes {
            let k = defs.iter().position(|p| p.id == *id).unwrap_or_else(|| panic!("{name}: preset {pname:?} names unknown setting {id}"));
            let step = defs[k].parse(text).unwrap_or_else(|| panic!("{name}: preset {pname:?}: {id} cannot be {text:?}"));
            let shown = defs[k].text(step);
            let back = defs[k].parse(&shown).unwrap_or_else(|| panic!("{name}: preset {pname:?}: displayed {id} {shown:?} does not parse"));
            let tolerance = if matches!(defs[k].scale, Scale::Ratio { .. }) { 8 } else { 0 };
            assert!(
                (back - step).abs() <= tolerance,
                "{name}: preset {pname:?}: {id} value {text:?} displays as {shown:?} and reads back as step {back} instead of {step}"
            );
        }
    }
}

/// A smooth low-frequency probe for click detection: its own adjacent-sample motion is small, so an abrupt gain or
/// filter jump at a preset boundary stands out clearly.
fn smooth_probe(frames: usize) -> Stereo {
    let f = |hz: f64, amp: f64, ph: f64| -> Vec<f32> {
        (0..frames).map(|i| (amp * (std::f64::consts::TAU * hz * i as f64 / 48_000.0 + ph).sin()) as f32).collect()
    };
    let l = f(110.0, 0.42, 0.0);
    let r = f(110.0, 0.42, 0.0);
    let (t, x) = (f(330.0, 0.18, 0.7), f(997.0, 0.08, 1.3));
    Stereo { l: l.iter().zip(&t).zip(&x).map(|((a, b), c)| a + b + c).collect(), r: r.iter().zip(&t).zip(&x).map(|((a, b), c)| a + b + c * 0.9).collect() }
}

/// Index into `[default, preset_0, preset_1, ...]` for the destination of switch segment `s`, following the sequence
/// layout shared by the FX and instrument preset-switch benches: default, all presets, default, then default/preset
/// pairs for every preset. Segment 0 is the initial default and has no destination check.
fn preset_destination_index(segment_index: usize, presets: usize) -> usize {
    if segment_index <= presets {
        segment_index
    } else if segment_index == presets + 1 {
        0
    } else {
        let k = segment_index - (presets + 2);
        if k % 2 == 0 { 0 } else { k / 2 + 1 }
    }
}

pub fn program_noise(rate: f32, frames: usize) -> Stereo {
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

/// Result summary written into audit reports.
#[derive(Clone, Debug)]
pub struct FxAudit {
    pub name: String,
    pub latency_48k: u32,
    pub default_peak_db: f64,
    pub default_rms: f64,
    pub presets: usize,
    pub preset_click_step: f32,
}

/// Result summary for an instrument audit.
#[derive(Clone, Debug)]
pub struct InstAudit {
    pub name: String,
    pub latency_48k: u32,
    pub note_rms: f64,
    pub preset_count: usize,
    pub bend: f32,
    pub sustain_gain: f64,
}

/// Minimum measured difference (dB, null test) between two factory presets / a preset and the default. A preset that
/// only differs in inert parameters is caught here before it can reach users.
pub const PRESET_MIN_DIFF_DB: f64 = -30.0;

fn distinct_presets(name: &str, starts: &[i32], presets: &[ResolvedPreset]) {
    for (i, p) in presets.iter().enumerate() {
        assert!(p.steps != starts, "{name}: preset {:?} is identical to the default parameters (no Default-only bank)", p.name);
        for q in &presets[..i] {
            assert!(p.steps != q.steps, "{name}: presets {:?} and {:?} have identical parameter values", q.name, p.name);
        }
    }
}

fn probe_fx<E: AqEffect>(defs: &'static [Param], steps: &[i32], profile: &FxProfile) -> Stereo {
    let input = if profile.musical {
        let mut v = crate::audit::song(48_000.0, profile.probe);
        for (i, hz) in [75.0, 170.0, 310.0, 720.0, 1_480.0, 3_150.0, 6_400.0, 11_500.0].into_iter().enumerate() {
            let tone = sine(hz, 0.07, profile.probe, 48_000.0);
            for k in 0..profile.probe {
                v.l[k] += tone[k];
                v.r[k] += if i % 3 == 2 { -tone[k] } else { tone[k] };
            }
        }
        v
    } else {
        program_noise(48_000.0, profile.probe)
    };
    run_effect_events::<E>(48_000.0, defs, steps, &input, 128, None, &[], &NoTelemetry)
}

fn probe_inst<I: AqSynth>(defs: &'static [Param], steps: &[i32]) -> Stereo {
    // A broad, musical probe: low and high keys (also covers Workstation split zones and the drum map), several
    // velocities, mod wheel and a held sustain pedal, so presets that differ in those dimensions are measured fairly.
    let keys: [(u8, f32); 7] = [(48, 0.55), (55, 0.7), (60, 0.9), (64, 0.82), (67, 0.88), (72, 0.76), (76, 0.95)];
    let mut ev = Vec::new();
    for (key, velocity) in keys {
        ev.push(TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key, velocity } });
    }
    ev.push(TimedMidi { frame: 100, msg: MidiMsg::Control { cc: 64, value: 1.0 } });
    ev.push(TimedMidi { frame: 200, msg: MidiMsg::Control { cc: 1, value: 0.45 } });
    for (key, _) in keys {
        ev.push(TimedMidi { frame: 7_680, msg: MidiMsg::NoteOff { key } });
    }
    ev.push(TimedMidi { frame: 8_000, msg: MidiMsg::Control { cc: 64, value: 0.0 } });
    render_instrument::<I>(48_000.0, defs, steps, 15_360, 128, &ev)
}

/// Every factory preset must be genuinely audible. Two floors apply together: an absolute −46 dBFS floor, and a
/// relative floor of 8 % of the same probe's default output. On the shared Gate probe the tightest real Wave 1
/// ratios (preset RMS / default RMS) are Strings Pizzicato Basses 0.2331, Workstation Cinematic/Strings Rise 0.3048,
/// Piano Pop Anthem 0.5899, Mello Cello Section 0.6940, Bass Compressed Studio 0.6968, Tremolo Slow Swell 0.8338 and
/// Drums Tight Studio 0.9298: 0.08 keeps a 2.9× margin for the quietest legitimate preset while rejecting a
/// "Whisper" preset at 5 % of its default (and the old −100 dBFS "NearSilence" preset).
pub const MIN_PRESET_RMS: f64 = 0.005;
pub const MIN_PRESET_DEFAULT_RATIO: f64 = 0.08;

/// Late-window click bound: a switch's late slope may not exceed this factor times the larger of the pre-switch slope
/// and the destination patch's own natural slope (plus a small constant margin). It is tighter than the 1.8 factor of
/// the early 128-sample check because the reference is the destination's natural slope; measured on the Wave 1 real
/// presets, the worst late/bound ratio with 1.4 is Studio Drums 0.61, Mello 0.49, Strings 0.47, Tremolo 0.39, Bass 0.38,
/// Workstation 0.25 and Grand Piano 0.14, while a +0.80 one-sample click on Electric Bass at 128/256/1000 samples is
/// rejected.
const LATE_SLOPE_FACTOR: f32 = 1.4;
const LATE_SLOPE_MARGIN: f32 = 0.03;

fn audio_distinct(name: &str, labels: &[String], outputs: &[Stereo]) {
    assert_eq!(labels.len(), outputs.len());
    assert_eq!(labels.first().map(String::as_str), Some("default"), "{name}: the first preset probe must be the default");
    let default_rms = outputs.first().map(|o| o.rms()).unwrap_or(0.0);
    let relative_floor = default_rms * MIN_PRESET_DEFAULT_RATIO;
    let floor = MIN_PRESET_RMS.max(relative_floor);
    for (label, out) in labels.iter().zip(outputs) {
        assert!(
            out.rms() > floor,
            "{name}: preset {label:?} is inaudible (rms {:.4}; default {:.4}; need > max({MIN_PRESET_RMS:.3} = −46 dBFS, {MIN_PRESET_DEFAULT_RATIO:.2} × default = {:.4}))",
            out.rms(),
            default_rms,
            relative_floor
        );
    }
    for i in 0..outputs.len() {
        for j in (i + 1)..outputs.len() {
            let d = null_db(&outputs[i].l, &outputs[j].l).max(null_db(&outputs[i].r, &outputs[j].r));
            assert!(
                d > PRESET_MIN_DIFF_DB,
                "{name}: presets {:?} and {:?} sound too similar ({d:.1} dB difference; need > {PRESET_MIN_DIFF_DB:.0} dB)",
                labels[i],
                labels[j]
            );
        }
    }
}

/// Run the full Gate 1 bench for one effect. Panics with a precise message on the first failure.
pub fn audit_effect<E: AqEffect>(name: &str, defs: &'static [Param], table: PresetTable, profile: &FxProfile) -> FxAudit {
    let _song = crate::bench::Playing::at(profile.song);
    let starts = starts(defs);
    let mut presets = resolve_params(defs, table);
    if profile.opens_flat { assert_eq!(presets.remove(0).steps, starts, "{name}: the first preset is how it opens"); }
    assert!(
        presets.len() >= profile.presets.0 && presets.len() <= profile.presets.1,
        "{name}: {} factory presets, expected {}..={}",
        presets.len(),
        profile.presets.0,
        profile.presets.1
    );
    check_texts(name, defs);
    check_preset_texts(name, defs, table);

    // 1. Factory presets: every preset must differ in parameters from the default, sound measurably different from
    // the default and from every other preset, stay finite and stay inside the safe peak.
    distinct_presets(name, &starts, &presets);
    let mut labels: Vec<String> = vec!["default".into()];
    let mut outputs: Vec<Stereo> = Vec::new();
    let default_probe = probe_fx::<E>(defs, &starts, profile);
    check_finite(&format!("{name} default preset probe"), &default_probe, profile.max_peak);
    outputs.push(default_probe);
    for p in &presets {
        let out = probe_fx::<E>(defs, &p.steps, profile);
        check_finite(&format!("{name} preset {:?} @48k", p.name), &out, profile.max_peak);
        labels.push(p.name.clone());
        outputs.push(out);
    }
    if !profile.transparent {
        audio_distinct(name, &labels, &outputs);
    } else {
        // Transparent analyzers/meters do not change audio by contract: the output must be a null of the input
        // (<= -120 dB) on every preset at every rate, never a hidden gain or filter. A plugin that is unity at
        // 48 kHz but changes the signal at another rate is still a liar and must fail.
        for rate in RATES {
            let input = program_noise(rate, 16_384);
            for (label, steps) in std::iter::once(("default", starts.as_slice())).chain(presets.iter().map(|p| (p.name.as_str(), p.steps.as_slice()))) {
                let out = run_effect_events::<E>(rate, defs, steps, &input, 128, None, &[], &NoTelemetry);
                let d = null_db(&input.l, &out.l).max(null_db(&input.r, &out.r));
                assert!(d <= -120.0, "{name}: declares itself transparent but preset {label:?} at {rate} Hz changes the audio by {d:.1} dB (need <= -120 dB)");
            }
        }
    }

    // 2. Sample rates × buffer sizes; hostile square and impulse.
    for rate in RATES {
        let input = program_noise(rate, 2048);
        for block in BLOCKS {
            let out = run_effect_events::<E>(rate, defs, &starts, &input, block, None, &[], &NoTelemetry);
            check_finite(&format!("{name} default @{rate}Hz block {block}"), &out, profile.max_peak);
        }
        let frames = 2048;
        let sq = Stereo {
            l: (0..frames).map(|n| if (n as f64 * 137.0 / f64::from(rate)).fract() < 0.5 { 0.8 } else { -0.8 }).collect(),
            r: (0..frames).map(|n| if (n as f64 * 191.0 / f64::from(rate)).fract() < 0.5 { -0.65 } else { 0.65 }).collect(),
        };
        let out = run_effect_events::<E>(rate, defs, &starts, &sq, 137, None, &[], &NoTelemetry);
        check_finite(&format!("{name} square @{rate}"), &out, profile.max_peak);
        let imp = Stereo { l: impulse(frames, 64, 0.9), r: impulse(frames, 64, -0.9) };
        let out = run_effect_events::<E>(rate, defs, &starts, &imp, 32, None, &[], &NoTelemetry);
        check_finite(&format!("{name} impulse @{rate}"), &out, profile.max_peak);
    }

    // 3. Determinism after reset and buffer independence.
    let input = program_noise(48_000.0, 4096);
    let a = run_effect_events::<E>(48_000.0, defs, &starts, &input, 64, None, &[], &NoTelemetry);
    let b = run_effect_events::<E>(48_000.0, defs, &starts, &input, 64, None, &[], &NoTelemetry);
    assert_eq!(a.l, b.l, "{name}: two runs from reset differ (non-deterministic DSP state)");
    assert_eq!(a.r, b.r, "{name}: two runs from reset differ (non-deterministic DSP state)");
    let odd = run_effect_events::<E>(48_000.0, defs, &starts, &input, 137, None, &[], &NoTelemetry);
    if !profile.block_dependent {
        let d = null_db(&a.l, &odd.l).max(null_db(&a.r, &odd.r));
        assert!(d < -45.0, "{name}: block size 64 vs 137 changes the sound by {d:.1} dB (block-boundary bug)");
    }

    // 4. Every parameter at both ends, and the whole bank at all min / all max, while a signal runs.
    for (k, param) in defs.iter().enumerate() {
        let (lo, hi) = step_bounds(param);
        for step in [lo, hi, param.start] {
            let mut steps = starts.clone();
            steps[k] = step;
            let input = program_noise(48_000.0, 1024);
            let out = run_effect_events::<E>(48_000.0, defs, &steps, &input, 128, None, &[], &NoTelemetry);
            check_finite(&format!("{name} {} = step {step}", param.id), &out, profile.max_peak);
        }
    }
    for (label, pick) in [("all-min", 0), ("all-max", 1)] {
        let steps: Vec<i32> = defs
            .iter()
            .map(|p| {
                let (lo, hi) = step_bounds(p);
                if pick == 0 { lo } else { hi }
            })
            .collect();
        let input = program_noise(48_000.0, 1024);
        let out = run_effect_events::<E>(48_000.0, defs, &steps, &input, 128, None, &[], &NoTelemetry);
        check_finite(&format!("{name} {label} settings"), &out, profile.max_peak);
    }

    // 5. Silence in, silence out after the declared tail.
    let frames = (profile.tail_s * 48_000.0).ceil() as usize;
    let silence = Stereo::silence(frames);
    let out = run_effect_events::<E>(48_000.0, defs, &starts, &silence, 512, None, &[], &NoTelemetry);
    check_finite(&format!("{name} silence tail"), &out, profile.max_peak);
    let last = frames * 4 / 5;
    let p = out.l[last..].iter().chain(&out.r[last..]).fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(p < 2e-4, "{name}: silence fed in still gives {p:.6} at the end of {:.1}s (tail/reset bug)", profile.tail_s);

    // 5b. A real signal followed by silence: after the declared tail nothing may still be sounding (a hidden echo
    // or reverb past `tail_s` fails here). We render 0.25 s beyond the declaration so a late echo is visible.
    {
        let burst = 4_096usize;
        let tail = (profile.tail_s * 48_000.0).ceil() as usize;
        let frames = burst + tail + 12_000;
        let mut input = Stereo::silence(frames);
        for i in 0..burst {
            let v = ((i as f32 * 0.031).sin() * 0.7).clamp(-1.0, 1.0);
            input.l[i] = v;
            input.r[i] = v;
        }
        let out = run_effect_events::<E>(48_000.0, defs, &starts, &input, 512, None, &[], &NoTelemetry);
        check_finite(&format!("{name} signal tail"), &out, profile.max_peak);
        let after_tail = burst + tail;
        let p = out.l[after_tail..].iter().chain(&out.r[after_tail..]).fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(
            p < 3e-4,
            "{name}: still sounding at peak {p:.6} after the declared {:.2}s tail (a late echo/reverb or wrong tail_s)",
            profile.tail_s
        );
    }

    // 6. Default audibility (unless transparent by contract), as long as an echo may take to come.
    let frames = profile.probe;
    let input = program_noise(48_000.0, frames);
    let a = run_effect_events::<E>(48_000.0, defs, &starts, &input, 64, None, &[], &NoTelemetry);
    let default_peak_db = peak_db(&a.l);
    let default_rms = a.rms();
    if !profile.transparent && !profile.opens_flat {
        assert!(default_rms > 1e-4, "{name}: default settings produce silence");
        let diff = null_db(&input.l, &a.l);
        assert!(diff > -70.0, "{name}: default settings leave the input untouched ({diff:.1} dB): no audible effect");
    }

    // 7. Latency declaration at 48 kHz.
    let mut dsp = E::new(48_000.0);
    dsp.prepare(48_000.0);
    dsp.reset();
    let measured_latency = dsp.latency();
    assert_eq!(measured_latency, profile.latency_48k, "{name}: declarations disagree: DSP says {measured_latency} frames, profile says {}", profile.latency_48k);
    {
        // A declared latency (zero included) must be real: the dry impulse response's main peak sits at the
        // declared offset, so a plugin cannot hide a delayed path behind a zero declaration.
        // An effect that moves the sound about in a playing song leaves it where it was in a stopped one.
        let _stopped = crate::bench::Playing::at(None);
        let start = 64usize;
        let frames = start + measured_latency as usize + 2048;
        let imp = Stereo { l: impulse(frames, start, 1.0), r: impulse(frames, start, 1.0) };
        let out = run_effect_events::<E>(48_000.0, defs, &starts, &imp, 64, None, &[], &NoTelemetry);
        let peak_idx = out.l.iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).map(|(k, _)| k).unwrap_or(0);
        let want = start + measured_latency as usize;
        assert!(
            profile.wavers || (peak_idx as i64 - want as i64).abs() <= 2,
            "{name}: declares {measured_latency} samples of latency but the impulse response peaks at frame {peak_idx} (expected {want})"
        );
    }

    // 8. Every preset change while the audio plays: finite, bounded and click-free at each boundary. We test the
    // sequential journey (default -> P0 -> P1 -> ... -> default) and every default <-> preset jump on a smooth
    // low-frequency probe, so a click cannot hide behind the signal's own noise.
    let mut dsp = E::new(48_000.0);
    dsp.prepare(48_000.0);
    dsp.reset();
    let segment = 3072usize;
    let mut seq: Vec<&[i32]> = Vec::new();
    let mut labels: Vec<String> = Vec::new();
    seq.push(starts.as_slice());
    labels.push("default".into());
    for p in &presets {
        seq.push(p.steps.as_slice());
        labels.push(p.name.clone());
    }
    seq.push(starts.as_slice());
    labels.push("default".into());
    for p in &presets {
        seq.push(starts.as_slice());
        labels.push("default".into());
        seq.push(p.steps.as_slice());
        labels.push(p.name.clone());
    }
    let frames = segment * seq.len();
    let input = smooth_probe(frames);
    let mut out = input.clone();
    let mut preset_click_step = 0.0f32;
    // Natural adjacent-sample slope of each destination patch on the same smooth probe: a fresh instance is fed four
    // probe segments with the destination steps from the start, covering slow modulation phases and settling. This is
    // the reference for the late window [2400, segment): the old `steady` window (2400..2880) sits inside that late
    // region, so a click at 2400 would raise `steady` and mask itself.
    let natural_slope = |steps: &[i32]| -> f32 {
        let mut ref_dsp = E::new(48_000.0);
        ref_dsp.prepare(48_000.0);
        ref_dsp.reset();
        // What follows a song is heard through a whole loop of it.
        let frames_ref = if profile.song.is_some() { profile.probe.next_multiple_of(128) } else { segment * 4 };
        let probe = smooth_probe(frames_ref);
        let mut ref_out = probe.clone();
        for at in (0..frames_ref).step_by(128) {
            let params = crate::core::ParamView { steps, defs };
            let mut cx = crate::core::ProcessCtx { params, rate: 48_000.0, tempo: crate::bench::song(48_000.0, at as u64).0, beats: crate::bench::song(48_000.0, at as u64).1, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
            ref_dsp.process(&mut ref_out.l[at..at + 128], &mut ref_out.r[at..at + 128], &mut cx);
        }
        crate::audit::max_step(&ref_out)
    };
    let preset_count = presets.len();
    let mut natural = Vec::with_capacity(preset_count + 1);
    natural.push(natural_slope(&starts));
    for p in &presets {
        natural.push(natural_slope(&p.steps));
    }
    let mut worst_late = (0.0f32, 0.0f32, String::new());
    for (s, steps) in seq.iter().enumerate() {
        let base = s * segment;
        for at in (base..base + segment).step_by(128) {
            let params = crate::core::ParamView { steps, defs };
            let mut cx = crate::core::ProcessCtx { params, rate: 48_000.0, tempo: crate::bench::song(48_000.0, at as u64).0, beats: crate::bench::song(48_000.0, at as u64).1, hq: false, sidechain: None, midi: &[], telemetry: &NoTelemetry, sample: at as u64 };
            dsp.process(&mut out.l[at..at + 128], &mut out.r[at..at + 128], &mut cx);
        }
        check_finite(&format!("{name} preset switch to {:?}", labels[s]), &out, profile.max_peak);
        if s > 0 {
            // The last moment may be a flat top of a sound that is steep elsewhere: it counts with its whole.
            let before = crate::audit::max_step(&Stereo { l: out.l[base - 128..base].to_vec(), r: out.r[base - 128..base].to_vec() })
                .max(natural[preset_destination_index(s - 1, preset_count)]);
            // 50 ms boundary window (covers a click injected tens of samples after the switch), compared
            // against the settled part of the new preset.
            let after = crate::audit::max_step(&Stereo { l: out.l[base..base + 2400].to_vec(), r: out.r[base..base + 2400].to_vec() });
            let steady = crate::audit::max_step(&Stereo { l: out.l[base + 2400..base + 2880].to_vec(), r: out.r[base + 2400..base + 2880].to_vec() });
            preset_click_step = preset_click_step.max(after);
            // What follows a song may run the sound faster for a moment by itself, as a scratch does.
            let steady = if profile.song.is_some() { steady.max(natural[preset_destination_index(s, preset_count)]) } else { steady };
            assert!(
                after <= before.max(steady) * 1.8 + 0.03 && after <= profile.click_limit * 2.0,
                "{name}: switching to preset {:?} clicks (jump {after:.3} vs before {before:.3} / steady {steady:.3}; limit {:.3})",
                labels[s],
                before.max(steady) * 1.8 + 0.03
            );
            // Late window: samples [2400, 3072) after the switch (50 ms .. end of the 64 ms segment). The reference is
            // the destination patch's own natural slope and the pre-switch slope, never the in-segment `steady`
            // window (a click at 2400 would inflate it and mask itself).
            let late = crate::audit::max_step(&Stereo { l: out.l[base + 2400..base + segment].to_vec(), r: out.r[base + 2400..base + segment].to_vec() });
            let dest = preset_destination_index(s, preset_count);
            let late_bound = before.max(natural[dest]) * LATE_SLOPE_FACTOR + LATE_SLOPE_MARGIN;
            if late > worst_late.0 {
                worst_late = (late, late_bound, labels[s].clone());
            }
            assert!(
                late <= late_bound,
                "{name}: switching to preset {:?} has a late click in samples 2400..{segment}: jump {late:.3} vs before {before:.3} / natural {:.3} (limit {late_bound:.3})",
                labels[s], natural[dest]
            );
        }
    }
    eprintln!("GATE {name}: late-window worst {:.3}/{:.3} (ratio {:.2}) at {:?}", worst_late.0, worst_late.1, worst_late.0 / worst_late.1.max(1e-9), worst_late.2);

    // 9. MIDI-driven effects react to NoteOn/NoteOff when they declare MIDI.
    if profile.midi {
        let input = program_noise(48_000.0, 8192);
        let dry = run_effect_events::<E>(48_000.0, defs, &starts, &input, 128, None, &[], &NoTelemetry);
        let events = [
            TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.9 } },
            TimedMidi { frame: 3000, msg: MidiMsg::NoteOff { key: 60 } },
        ];
        let wet = run_effect_events::<E>(48_000.0, defs, &starts, &input, 128, None, &events, &NoTelemetry);
        let d = null_db(&dry.l, &wet.l).max(null_db(&dry.r, &wet.r));
        assert!(d > -60.0, "{name}: declared MIDI-driven but a note changed nothing ({d:.1} dB)");
    }

    FxAudit { name: name.to_owned(), latency_48k: measured_latency, default_peak_db, default_rms, presets: presets.len(), preset_click_step }
}

/// Run the full Gate 1 bench for one instrument. Panics with a precise message on the first failure.
pub fn audit_instrument<I: AqSynth>(name: &str, defs: &'static [Param], table: PresetTable, profile: &InstProfile) -> InstAudit {
    let starts = starts(defs);
    let presets = resolve_params(defs, table);
    assert!(
        presets.len() >= profile.presets.0 && presets.len() <= profile.presets.1,
        "{name}: {} factory presets, expected {}..={}",
        presets.len(),
        profile.presets.0,
        profile.presets.1
    );
    check_texts(name, defs);
    check_preset_texts(name, defs, table);

    // 1. Factory presets: distinct parameters, measurable sound differences (vs default and pairwise), finite, bounded.
    distinct_presets(name, &starts, &presets);
    let mut labels: Vec<String> = vec!["default".into()];
    let mut outputs: Vec<Stereo> = Vec::new();
    let default_probe = probe_inst::<I>(defs, &starts);
    check_finite(&format!("{name} default preset probe"), &default_probe, profile.max_peak);
    outputs.push(default_probe);
    for p in &presets {
        let out = probe_inst::<I>(defs, &p.steps);
        check_finite(&format!("{name} preset {:?}", p.name), &out, profile.max_peak);
        labels.push(p.name.clone());
        outputs.push(out);
    }
    audio_distinct(name, &labels, &outputs);

    // 2. Rates × buffers: chord from C4 to E5.
    for rate in RATES {
        let hold = (rate * 0.06) as usize;
        let total = (rate * 0.16) as usize;
        let ev = chord(&[60, 64, 67, 72, 76], 0.8, 0, hold);
        for block in BLOCKS {
            let out = render_instrument::<I>(rate, defs, &starts, total, block, &ev);
            check_finite(&format!("{name} default @{rate}Hz block {block}"), &out, profile.max_peak);
            // A tiny host buffer must not silence the voice: every rate × buffer combination has to sound.
            assert!(
                out.rms() > 1e-5,
                "{name}: default chord @{rate}Hz block {block} is silent (rms {:.2e}; a voice was freed before its attack rose)",
                out.rms()
            );
        }
    }

    // 3. Determinism and host-buffer independence.
    let rate = 48_000.0;
    let hold = rate as usize / 20;
    let total = rate as usize / 4;
    let ev = chord(&[60, 67], 0.8, 0, hold);
    let a = render_instrument::<I>(rate, defs, &starts, total, 64, &ev);
    let b = render_instrument::<I>(rate, defs, &starts, total, 64, &ev);
    assert_eq!(a.l, b.l, "{name}: two runs from reset differ (non-deterministic voices)");
    assert_eq!(a.r, b.r, "{name}: two runs from reset differ (non-deterministic voices)");
    let big = render_instrument::<I>(rate, defs, &starts, total, 2048, &ev);
    let d = null_db(&a.l, &big.l).max(null_db(&a.r, &big.r));
    assert!(d < -80.0, "{name}: host buffer 64 vs 2048 changes the sound by {d:.1} dB");

    // 4. A single middle-C note is audible.
    let total = rate as usize * 55 / 100;
    let one = render_instrument::<I>(rate, defs, &starts, total, 128, &chord(&[60], 0.8, 0, rate as usize * 35 / 100));
    check_finite(&format!("{name} middle C"), &one, profile.max_peak);
    let note_rms = rms(&one.l[..rate as usize * 35 / 100]);
    assert!(note_rms >= profile.min_rms, "{name}: middle C too quiet/silent (rms {note_rms:.6} < {:.6})", profile.min_rms);

    // 5. Velocity matters: high is clearly louder and/or brighter.
    let soft = render_instrument::<I>(rate, defs, &starts, rate as usize / 4, 128, &chord(&[60], 0.25, 0, rate as usize / 8));
    let hard = render_instrument::<I>(rate, defs, &starts, rate as usize / 4, 128, &chord(&[60], 0.95, 0, rate as usize / 8));
    let (sr, hr) = (soft.rms(), hard.rms());
    assert!(sr > 1e-6, "{name}: velocity 0.25 is silent");
    assert!(hr > sr * 1.03, "{name}: velocity 0.95 is not louder than 0.25 ({hr:.4} vs {sr:.4})");

    // 6. Pitch bend.
    let total = rate as usize * 3 / 10;
    let ev_up = [
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 69, velocity: 0.8 } },
        TimedMidi { frame: 400, msg: MidiMsg::PitchBend { value: 0.9 } },
        TimedMidi { frame: rate as usize * 25 / 100, msg: MidiMsg::NoteOff { key: 69 } },
    ];
    let ev_dn = [
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 69, velocity: 0.8 } },
        TimedMidi { frame: 400, msg: MidiMsg::PitchBend { value: 0.1 } },
        TimedMidi { frame: rate as usize * 25 / 100, msg: MidiMsg::NoteOff { key: 69 } },
    ];
    let up = render_instrument::<I>(rate, defs, &starts, total, 128, &ev_up);
    let dn = render_instrument::<I>(rate, defs, &starts, total, 128, &ev_dn);
    check_finite(&format!("{name} pitch bend"), &up, profile.max_peak);
    let bend_diff = null_db(&up.l, &dn.l).max(null_db(&up.r, &dn.r));
    assert!(bend_diff > -50.0, "{name}: pitch bend changed nothing ({bend_diff:.1} dB)");
    let window = &up.l[rate as usize / 10..rate as usize * 24 / 100];
    let dn_window = &dn.l[rate as usize / 10..rate as usize * 24 / 100];
    let bend = if profile.pitched {
        let f_up = peak_frequency(window, rate, 300.0, 1200.0).unwrap_or(0.0);
        let f_dn = peak_frequency(dn_window, rate, 300.0, 1200.0).unwrap_or(0.0);
        assert!(f_dn > 0.0 && f_up / f_dn > 1.07, "{name}: pitch bend does not move pitch the right way ({f_up:.1} Hz up vs {f_dn:.1} Hz down)");
        (f_up / f_dn) as f32
    } else {
        0.0
    };

    // 7. Mod wheel CC1 changes the sound.
    let ev_w0 = [
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.8 } },
        TimedMidi { frame: rate as usize * 2 / 10, msg: MidiMsg::NoteOff { key: 60 } },
    ];
    let ev_w1 = [
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.8 } },
        TimedMidi { frame: 300, msg: MidiMsg::Control { cc: 1, value: 1.0 } },
        TimedMidi { frame: rate as usize * 2 / 10, msg: MidiMsg::NoteOff { key: 60 } },
    ];
    let w0 = render_instrument::<I>(rate, defs, &starts, rate as usize / 4, 128, &ev_w0);
    let w1 = render_instrument::<I>(rate, defs, &starts, rate as usize / 4, 128, &ev_w1);
    let wheel_diff = null_db(&w0.l, &w1.l).max(null_db(&w0.r, &w1.r));
    assert!(wheel_diff > -45.0, "{name}: mod wheel CC1 changed nothing ({wheel_diff:.1} dB)");

    // 8. Sustain pedal CC64 holds a released note, then lets it go.
    let ev_no = chord(&[60], 0.9, 0, rate as usize * 12 / 100);
    let ev_ped = [
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.9 } },
        TimedMidi { frame: 100, msg: MidiMsg::Control { cc: 64, value: 1.0 } },
        TimedMidi { frame: rate as usize * 12 / 100, msg: MidiMsg::NoteOff { key: 60 } },
        TimedMidi { frame: rate as usize * 38 / 100, msg: MidiMsg::Control { cc: 64, value: 0.0 } },
    ];
    let no = render_instrument::<I>(rate, defs, &starts, rate as usize * 5 / 10, 128, &ev_no);
    let ped = render_instrument::<I>(rate, defs, &starts, rate as usize * 5 / 10, 128, &ev_ped);
    let (a0, a1) = (rate as usize * 18 / 100, rate as usize * 32 / 100);
    let no_rms = rms(&no.l[a0..a1]);
    let ped_rms = rms(&ped.l[a0..a1]);
    // A drum rings on by itself.
    let held = ped_rms > no_rms * 1.15 || !profile.pitched && no_rms > 1e-3;
    assert!(held && ped_rms > 1e-4, "{name}: sustain pedal does not hold a released note ({ped_rms:.5} vs {no_rms:.5})");
    let sustain_gain = ped_rms / no_rms.max(1e-9);

    // 9. 16-note chord stays finite, bounded and leaves no notes stuck.
    let keys: Vec<u8> = (48..64).collect();
    let total = rate as usize * 3 / 5;
    let ev_big = chord(&keys, 1.0, 0, rate as usize / 10);
    let big = render_instrument::<I>(rate, defs, &starts, total, 128, &ev_big);
    check_finite(&format!("{name} 16-note chord"), &big, profile.max_peak);

    // 10. All notes off and the tail: silence after tail_s.
    let tail_frames = (profile.tail_s * rate).ceil() as usize;
    let ev_off = [
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.9 } },
        TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 64, velocity: 0.9 } },
        TimedMidi { frame: rate as usize / 10, msg: MidiMsg::AllNotesOff },
    ];
    let out = render_instrument::<I>(rate, defs, &starts, tail_frames, 256, &ev_off);
    let last = tail_frames * 4 / 5;
    let p = out.l[last..].iter().chain(&out.r[last..]).fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(p < 3e-4, "{name}: a stuck note remains after {:.1}s (peak {p:.6})", profile.tail_s);

    // 11. Parameter extremes while a note is held.
    for (k, param) in defs.iter().enumerate() {
        let (lo, hi) = step_bounds(param);
        for step in [lo, hi, param.start] {
            let mut steps = starts.clone();
            steps[k] = step;
            let ev = chord(&[60, 64], 0.9, 0, 2048);
            let out = render_instrument::<I>(rate, defs, &steps, 2880, 128, &ev);
            check_finite(&format!("{name} {} = step {step}", param.id), &out, profile.max_peak);
        }
    }
    for (label, pick) in [("all-min", 0), ("all-max", 1)] {
        let steps: Vec<i32> = defs
            .iter()
            .map(|p| {
                let (lo, hi) = step_bounds(p);
                if pick == 0 { lo } else { hi }
            })
            .collect();
        let out = render_instrument::<I>(rate, defs, &steps, 2880, 128, &chord(&[60, 64], 0.9, 0, 2048));
        check_finite(&format!("{name} {label} settings"), &out, profile.max_peak);
    }

    // 11b. Every preset change while a chord is held: finite and click-free at each boundary (smooth probe of the
    // synth itself; sequential journey plus every default <-> preset jump).
    {
        let seg = 2_400usize; // 50 ms per preset at 48 kHz
        let mut seq: Vec<&[i32]> = Vec::new();
        let mut labels: Vec<String> = Vec::new();
        seq.push(starts.as_slice());
        labels.push("default".into());
        for p in &presets {
            seq.push(p.steps.as_slice());
            labels.push(p.name.clone());
        }
        seq.push(starts.as_slice());
        labels.push("default".into());
        for p in &presets {
            seq.push(starts.as_slice());
            labels.push("default".into());
            seq.push(p.steps.as_slice());
            labels.push(p.name.clone());
        }
        let mut sw = I::new(48_000.0);
        let song = aquila_synths::Song::default();
        sw.set(&starts, &song);
        sw.reset();
        let keys = [60u8, 64, 67];
        for key in keys {
            let (player, patch) = sw.player();
            player.note_on(key, 0, None, 0.72, patch);
        }
        let mut out = Stereo::silence(seg * seq.len());
        // Natural adjacent-sample slope of each destination patch for the same held chord: a fresh instance starts the
        // chord with the destination steps and renders one segment. This is the reference for the late window
        // [128, seg): it catches a one-sample click at 128/256/1000 samples without mistaking the held waveform's own
        // later peaks (e.g. Electric Bass frame 256) for a click, and it is not inflated by the click itself.
        let natural_slope = |steps: &[i32]| -> f32 {
            let mut ref_sw = I::new(48_000.0);
            ref_sw.set(steps, &song);
            ref_sw.reset();
            let (player, patch) = ref_sw.player();
            for key in keys {
                player.note_on(key, 0, None, 0.72, patch);
            }
            let mut o = Stereo::silence(seg);
            for at in (0..seg).step_by(128) {
                let to = (at + 128).min(seg);
                ref_sw.set(steps, &song);
                ref_sw.render(&mut o.l[at..to], &mut o.r[at..to]);
            }
            // A sound that comes in slowly is not at its height yet: how steep it is once it stands counts as well.
            let first = crate::audit::max_step(&o);
            for _ in 0..20 {
                for at in (0..seg).step_by(128) {
                    let to = (at + 128).min(seg);
                    ref_sw.set(steps, &song);
                    ref_sw.render(&mut o.l[at..to], &mut o.r[at..to]);
                }
            }
            first.max(crate::audit::max_step(&o))
        };
        let preset_count = presets.len();
        let mut natural = Vec::with_capacity(preset_count + 1);
        natural.push(natural_slope(&starts));
        for p in &presets {
            natural.push(natural_slope(&p.steps));
        }
        let mut worst_late = (0.0f32, 0.0f32, String::new());
        for (s, steps) in seq.iter().enumerate() {
            let base = s * seg;
            for at in (base..base + seg).step_by(128) {
                let to = (at + 128).min(base + seg);
                sw.set(steps, &song);
                sw.render(&mut out.l[at..to], &mut out.r[at..to]);
            }
            check_finite(&format!("{name} preset switch to {:?}", labels[s]), &out, profile.max_peak);
            if s > 0 {
                let before = crate::audit::max_step(&Stereo { l: out.l[base - 128..base].to_vec(), r: out.r[base - 128..base].to_vec() });
                // 128 samples (2.7 ms) around the switch: long enough to catch a click injected a few dozen samples
                // after the boundary, short enough that the held chord's own later waveform peaks are not mistaken
                // for one (measured on Electric Bass: a natural 0.26 peak sits at frame 256, not at the boundary).
                let after = crate::audit::max_step(&Stereo { l: out.l[base..base + 128].to_vec(), r: out.r[base..base + 128].to_vec() });
                let steady = crate::audit::max_step(&Stereo { l: out.l[base + 128..base + 2048].to_vec(), r: out.r[base + 128..base + 2048].to_vec() });
                assert!(
                    after <= before.max(steady) * 1.8 + 0.03,
                    "{name}: switching to preset {:?} while a chord is held clicks (jump {after:.3} vs before {before:.3} / steady {steady:.3}; limit {:.3})",
                    labels[s],
                    before.max(steady) * 1.8 + 0.03
                );
                // Late window [128, 2400) (2.7 ms .. 50 ms after the switch): the old 128-sample window and its
                // in-segment `steady` window missed a click injected at 128/256/1000 samples, because such a click
                // inflates `steady` and masks itself. Compare against the destination patch's natural slope and the
                // pre-switch slope instead.
                let late = crate::audit::max_step(&Stereo { l: out.l[base + 128..base + seg].to_vec(), r: out.r[base + 128..base + seg].to_vec() });
                let dest = preset_destination_index(s, preset_count);
                // For a moment it is still what it was: a loud preset may go on into a soft one.
                let from = preset_destination_index(s - 1, preset_count);
                let late_bound = before.max(natural[dest]).max(natural[from]) * LATE_SLOPE_FACTOR + LATE_SLOPE_MARGIN;
                if late > worst_late.0 {
                    worst_late = (late, late_bound, labels[s].clone());
                }
                assert!(
                    late <= late_bound,
                    "{name}: switching to preset {:?} has a late click in samples 128..{seg}: jump {late:.3} vs before {before:.3} / natural {:.3} (limit {late_bound:.3})",
                    labels[s], natural[dest]
                );
            }
        }
        eprintln!("GATE {name}: instrument late-window worst {:.3}/{:.3} (ratio {:.2}) at {:?}", worst_late.0, worst_late.1, worst_late.0 / worst_late.1.max(1e-9), worst_late.2);
        let (player, patch) = sw.player();
        for key in keys {
            player.note_off(key, 0, None, patch);
        }
    }

    // 12. Latency declaration.
    let mut dsp = I::new(rate);
    dsp.set(&starts, &aquila_synths::Song::default());
    dsp.reset();
    let measured_latency = dsp.latency();
    assert_eq!(measured_latency, profile.latency_48k, "{name}: declarations disagree: DSP says {measured_latency} frames, profile says {}", profile.latency_48k);

    InstAudit { name: name.to_owned(), latency_48k: measured_latency, note_rms, preset_count: presets.len(), bend, sustain_gain }
}

// Keep `finite_below` referenced for plugin tests that want a simple assertion helper.
#[allow(dead_code)]
pub fn bounded(out: &Stereo, limit: f32) -> bool {
    finite_below(out, limit)
}

#[allow(dead_code)]
fn _unused(_: &ResolvedPreset, _: &BTreeSet<usize>) {}
