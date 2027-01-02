// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Independent Wave 2 Round 1 matrix: Gate 1 generic checks for the six new synths, preset-bank margins on the Gate
//! probe, factory/registry integration, state round-trip and robustness. Plugin-specific promises are in
//! `audit_wave2_claims.rs`.
//!
//! The auditor does not edit plugin modules: this file drives the public `AqSynth` / `AqSpec` / factory contracts with
//! its own probes and thresholds.

use std::collections::BTreeSet;

use aq_dsp::testutil::dominant_frequency_in_band;
use aq_suite::audit::{null_db, Stereo};
use aq_suite::bench::{chord, render_instrument, TimedMidi};
use aq_suite::core::{AqSynth, MidiMsg};
use aq_suite::gate1::RATES;
use aq_suite::presets::{PresetTable, resolve_params};
use aq_ui::{AqSpec, Param, Scale};
use aquila_synths::Song;

const RATE: f32 = 48_000.0;

fn default_steps(defs: &'static [Param]) -> Vec<i32> { defs.iter().map(|p| p.start).collect() }

fn steps(defs: &'static [Param], changes: &[(&str, &str)]) -> Vec<i32> {
    let mut s = default_steps(defs);
    for &(id, text) in changes {
        let k = defs.iter().position(|p| p.id == id).unwrap_or_else(|| panic!("missing param {id}"));
        s[k] = defs[k].parse(text).unwrap_or_else(|| panic!("{id} cannot be {text:?}"));
    }
    s
}

fn pidx(defs: &'static [Param], id: &str) -> usize {
    defs.iter().position(|p| p.id == id).unwrap_or_else(|| panic!("missing param {id}"))
}

fn max_step_of(defs: &'static [Param], k: usize) -> i32 {
    match defs[k].scale {
        Scale::Even { steps, .. } => steps,
        Scale::Ratio { .. } => 600,
        Scale::Names(names) => names.len() as i32 - 1,
    }
}

fn play<I: AqSynth>(rate: f32, defs: &'static [Param], steps: &[i32], keys: &[u8], vel: f32, hold_s: f32, total_s: f32, block: usize) -> Stereo {
    render_instrument::<I>(rate, defs, steps, (rate * total_s) as usize, block.max(1), &chord(keys, vel, 0, (rate * hold_s) as usize))
}

fn assert_clean(label: &str, out: &Stereo, limit: f32) -> (f32, f64) {
    let nonfinite = out.iter().filter(|v| !v.is_finite()).count();
    assert_eq!(nonfinite, 0, "{label}: {nonfinite} non-finite samples");
    assert!(!aq_suite::audit::has_subnormal(out), "{label}: subnormal samples");
    let p = out.peak();
    assert!(p <= limit, "{label}: peak {p:.4} exceeds {limit:.4}");
    (p, out.rms())
}

/// The exact Gate 1 instrument probe (seven notes, CC1, CC64), reproduced independently for preset-bank margins.
fn gate_probe<I: AqSynth>(defs: &'static [Param], steps: &[i32]) -> Stereo {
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

fn check_catalog(name: &str, slug: &str, clap_id: &str, aq: &'static AqSpec, defs: &'static [Param], table: PresetTable, expected_presets: usize, bounds: (usize, usize)) -> usize {
    assert!(aq.validate().is_ok(), "{name}: AQ.validate() failed: {:?}", aq.validate());
    assert_eq!(aq.name, name);
    assert_eq!(aq.size, aq_ui::SizeClass::Instrument, "{name}: size");
    assert!(aq.keyboard, "{name}: keyboard");
    assert!((4..=8).contains(&aq.macros.len()), "{name}: macros {}", aq.macros.len());
    assert!(aq.tabs.len() >= 2, "{name}: tabs");
    assert_eq!(aq.power_param, Some("bypass"));
    assert!(aq.layout.readouts.iter().any(|r| matches!(r, aq_ui::Readout::OutLevel)), "{name}: OUT (dB) readout missing");
    let byp = pidx(defs, "bypass");
    assert_eq!(defs[byp].start, 0, "{name}: bypass must default to active");
    assert!((12..=48).contains(&defs.len()), "{name}: parameter count {} outside 12..=48", defs.len());
    let resolved = resolve_params(defs, table);
    assert_eq!(resolved.len(), expected_presets, "{name}: preset count");
    assert_eq!(table.len(), expected_presets);
    assert!(resolved.len() >= bounds.0 && resolved.len() <= bounds.1, "{name}: presets outside {bounds:?}");
    let mut names = BTreeSet::new();
    let starts = default_steps(defs);
    for p in &resolved {
        assert!(!p.name.trim().is_empty() && p.name.trim() == p.name, "{name}: bad preset name {:?}", p.name);
        assert!(p.name.chars().count() <= 24, "{name}: preset name {:?} over 24 chars", p.name);
        assert!(names.insert(p.name.clone()), "{name}: duplicate preset name {:?}", p.name);
        assert_ne!(p.steps, starts, "{name}: preset {:?} equals default parameters", p.name);
        assert_eq!(p.steps[byp], 0, "{name}: preset {:?} enables bypass", p.name);
        for (k, &step) in p.steps.iter().enumerate() {
            assert!((0..=max_step_of(defs, k)).contains(&step), "{name}: preset {:?} {} step {step} out of range", p.name, defs[k].id);
        }
    }
    let files = aq_suite::presets::files(&aq.def, clap_id, table);
    assert_eq!(files.len(), expected_presets, "{name}: factory files");
    for (path, text) in &files {
        assert!(path.starts_with(&format!("{name}/")) && path.ends_with(".ospreset"), "{name}: unexpected preset path {path}");
        assert!(text.starts_with(&format!("OSPRESET 1\nplugin={name}\tid=clap:{clap_id}\tformat=clap\tbody=params\n")), "{name}: bad preset header in {path}");
        assert!(!text.contains("Bypass = "), "{name}: {path} stores bypass");
    }
    let ids_tsv = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/aq/ids.tsv")).expect("ids.tsv");
    let row = ids_tsv.lines().find(|l| l.split('\t').nth(4) == Some(clap_id)).unwrap_or_else(|| panic!("{name}: {clap_id} missing from tools/aq/ids.tsv"));
    let cols: Vec<&str> = row.split('\t').collect();
    assert_eq!(cols[1], name);
    assert_eq!(format!("aq-{}", cols[2]), slug, "{name}: ids.tsv slug");
    assert_eq!(cols[3], "instrument", "{name}: ids.tsv kind");
    assert_eq!(cols[4], clap_id);
    assert!(aq_suite::registry::active().iter().any(|(s, kind)| *s == slug && *kind == "instrument"), "{name}: {slug} missing from active registry");
    let registry_names: Vec<&str> = aq_suite::registry::instrument_entries().iter().map(|(n, _)| *n).collect();
    assert!(registry_names.contains(&name), "{name}: missing from instrument_entries: {registry_names:?}");
    eprintln!("AUDIT W2 {name}: spec ok, {} params, {} presets, factory files + ids.tsv + registry ok", defs.len(), resolved.len());
    files.len()
}

#[test]
fn wave2_catalog_factory_presets_registry_order_and_genre_banks() {
    use aq_suite::plugins::{aq_chord_synth, aq_club_synth, aq_lo_fi_keys, aq_poly_analog, aq_sub_bass, aq_wavetable};
    let mut files = 0;
    files += check_catalog("AQ Wavetable", "aq-wavetable", "com.aquila.studio.aq-wavetable", &aq_wavetable::AQ, &aq_wavetable::PARAMS, aq_wavetable::PRESETS, 30, (25, 40));
    files += check_catalog("AQ Poly Analog", "aq-poly-analog", "com.aquila.studio.aq-poly-analog", &aq_poly_analog::AQ, &aq_poly_analog::PARAMS, aq_poly_analog::PRESETS, 30, (25, 40));
    files += check_catalog("AQ Club Synth", "aq-club-synth", "com.aquila.studio.aq-club-synth", &aq_club_synth::AQ, &aq_club_synth::PARAMS, aq_club_synth::PRESETS, 64, (60, 80));
    files += check_catalog("AQ Sub Bass", "aq-sub-bass", "com.aquila.studio.aq-sub-bass", &aq_sub_bass::AQ, &aq_sub_bass::PARAMS, aq_sub_bass::PRESETS, 30, (25, 40));
    files += check_catalog("AQ Lo-Fi Keys", "aq-lo-fi-keys", "com.aquila.studio.aq-lo-fi-keys", &aq_lo_fi_keys::AQ, &aq_lo_fi_keys::PARAMS, aq_lo_fi_keys::PRESETS, 32, (25, 40));
    files += check_catalog("AQ Chord Synth", "aq-chord-synth", "com.aquila.studio.aq-chord-synth", &aq_chord_synth::AQ, &aq_chord_synth::PARAMS, aq_chord_synth::PRESETS, 30, (25, 40));
    assert_eq!(files, 216, "Wave 2 factory files = 30+30+64+30+32+30");
    let total = aq_suite::registry::check_factory_presets().expect("all factory .ospreset files must match their tables");
    assert!(total >= 447, "factory preset total: 231 Wave 1 + 216 Wave 2, {total}");
    let entries = aq_suite::registry::instrument_entries();
    assert!(entries.len() >= 12, "the twelve instruments of Waves 1 and 2 are linked");
    let names: Vec<&str> = entries.iter().map(|(n, _)| *n).collect();
    let tail = &names[6..12];
    assert_eq!(tail, ["AQ Wavetable", "AQ Poly Analog", "AQ Club Synth", "AQ Sub Bass", "AQ Lo-Fi Keys", "AQ Chord Synth"], "Wave 2 registry order must match LINKED_INSTRUMENTS");
    assert!(aq_suite::registry::effect_entries().iter().any(|(name, _)| *name == "AQ Tremolo"));

    // Club Synth genre banks: 8 each for seven genres plus 8 Classic, all names unique; parameter sets unique.
    let resolved = resolve_params(&aq_club_synth::PARAMS, aq_club_synth::PRESETS);
    let genres = ["Trap ", "Hip-Hop ", "Pop ", "R&B ", "House ", "Lo-Fi ", "Cinematic "];
    for g in genres {
        let rows: Vec<_> = resolved.iter().filter(|p| p.name.starts_with(g)).collect();
        assert_eq!(rows.len(), 8, "genre {g:?} must have exactly 8 presets, got {}", rows.len());
        let sets: BTreeSet<&Vec<i32>> = rows.iter().map(|p| &p.steps).collect();
        assert_eq!(sets.len(), 8, "genre {g:?} has duplicate parameter sets");
    }
    let classic: Vec<_> = resolved.iter().filter(|p| p.name.starts_with("Classic ")).collect();
    assert_eq!(classic.len(), 8, "Classic must have exactly 8 presets, got {}", classic.len());
    let all_names: BTreeSet<&str> = resolved.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(all_names.len(), 64, "64 unique preset names");
    eprintln!("AUDIT W2 integration: 216 Wave 2 factory files, {total} total; the twelve instruments in their order; Club Synth 7×8 + 8 Classic = 64");
}

fn preset_stats<I: AqSynth>(name: &str, defs: &'static [Param], table: PresetTable) {
    let starts = default_steps(defs);
    let resolved = resolve_params(defs, table);
    let default_out = gate_probe::<I>(defs, &starts);
    let default_rms = default_out.rms();
    let floor = 0.005f64.max(default_rms * 0.08);
    assert!(default_rms > floor, "{name}: default probe too quiet ({default_rms:.4})");
    let mut outs: Vec<(&str, Stereo)> = vec![("default", default_out)];
    let mut min_ratio = (f64::MAX, "", 0.0f64);
    let mut weakest = (f64::MAX, "");
    for p in &resolved {
        let out = gate_probe::<I>(defs, &p.steps);
        let (peak, level) = assert_clean(&format!("{name} preset {:?}", p.name), &out, 8.0);
        assert!(level > floor, "{name}: preset {:?} below floor {floor:.4} (rms {level:.4}, default {default_rms:.4}, peak {peak:.3})", p.name);
        let ratio = level / default_rms.max(1e-15);
        if ratio < min_ratio.0 { min_ratio = (ratio, p.name.as_str(), level); }
        let dd = null_db(&out.l, &outs[0].1.l).max(null_db(&out.r, &outs[0].1.r));
        assert!(dd > -30.0, "{name}: preset {:?} sounds like the default ({dd:.1} dB)", p.name);
        if dd < weakest.0 { weakest = (dd, p.name.as_str()); }
        outs.push((p.name.as_str(), out));
    }
    let mut closest = (f64::MAX, "", "");
    for i in 0..outs.len() {
        for j in (i + 1)..outs.len() {
            let d = null_db(&outs[i].1.l, &outs[j].1.l).max(null_db(&outs[i].1.r, &outs[j].1.r));
            if d < closest.0 { closest = (d, outs[i].0, outs[j].0); }
            assert!(d > -30.0, "{name}: presets {:?} and {:?} too similar ({d:.1} dB)", outs[i].0, outs[j].0);
        }
    }
    eprintln!(
        "AUDIT W2 {name}: default rms {default_rms:.4}; min preset/default ratio {:.4} at {:?} (rms {:.4}, {:.2}x floor 0.08); weakest vs default {:.1} dB at {:?}; closest pair {:?} / {:?} {:.1} dB",
        min_ratio.0, min_ratio.1, min_ratio.2, min_ratio.0 / 0.08, weakest.0, weakest.1, closest.1, closest.2, closest.0
    );
}

#[test]
fn wave2_preset_banks_on_gate_probe_meet_relative_floor_and_are_distinct() {
    use aq_suite::plugins::{aq_chord_synth, aq_club_synth, aq_lo_fi_keys, aq_poly_analog, aq_sub_bass, aq_wavetable};
    preset_stats::<aq_wavetable::WavetableDsp>("AQ Wavetable", &aq_wavetable::PARAMS, aq_wavetable::PRESETS);
    preset_stats::<aq_poly_analog::PolyDsp>("AQ Poly Analog", &aq_poly_analog::PARAMS, aq_poly_analog::PRESETS);
    preset_stats::<aq_club_synth::ClubDsp>("AQ Club Synth", &aq_club_synth::PARAMS, aq_club_synth::PRESETS);
    preset_stats::<aq_sub_bass::SubDsp>("AQ Sub Bass", &aq_sub_bass::PARAMS, aq_sub_bass::PRESETS);
    preset_stats::<aq_lo_fi_keys::LoFiKeysDsp>("AQ Lo-Fi Keys", &aq_lo_fi_keys::PARAMS, aq_lo_fi_keys::PRESETS);
    preset_stats::<aq_chord_synth::ChordDsp>("AQ Chord Synth", &aq_chord_synth::PARAMS, aq_chord_synth::PRESETS);
}

fn matrix_one<I: AqSynth>(name: &str, defs: &'static [Param], keys: &[u8], pitch_changes: &[(&str, &str)]) {
    let starts = default_steps(defs);
    let blocks = [1usize, 2, 7, 16, 32, 64, 128, 512, 2048];
    let (mut peak_max, mut min_rms, mut at_rate, mut at_block) = (0.0f32, f64::MAX, 0.0f32, 0usize);
    for rate in RATES {
        for &block in &blocks {
            let out = play::<I>(rate, defs, &starts, keys, 0.8, 0.07, 0.11, block);
            let (p, r) = assert_clean(&format!("{name} @{rate} block {block}"), &out, 8.0);
            peak_max = peak_max.max(p);
            assert!(r > 1e-4, "{name}: default @{rate} block {block} too quiet/silent (rms {r:.3e})");
            if r < min_rms { min_rms = r; at_rate = rate; at_block = block; }
        }
    }
    let mut max_err = 0.0f64;
    let pitch_steps = steps(defs, pitch_changes);
    for rate in RATES {
        let out = play::<I>(rate, defs, &pitch_steps, &[69], 0.8, 0.55, 0.65, 128);
        let a = (rate * 0.38) as usize;
        let b = (rate * 0.62) as usize;
        let f = f64::from(dominant_frequency_in_band(&out.l[a..b], rate, 400.0, 480.0));
        let err = ((f - 440.0) / 440.0).abs() * 100.0;
        assert!(err < 2.0, "{name}: A4 pitch @{rate} measured {f:.2} Hz (err {err:.2}%)");
        max_err = max_err.max(err);
    }
    let a = play::<I>(RATE, defs, &starts, keys, 0.8, 0.25, 0.35, 64);
    let b = play::<I>(RATE, defs, &starts, keys, 0.8, 0.25, 0.35, 2048);
    let d = null_db(&a.l, &b.l).max(null_db(&a.r, &b.r));
    assert!(d < -80.0, "{name}: block 64 vs 2048 changes the sound by {d:.1} dB");
    eprintln!("AUDIT W2 {name}: 5 rates × 9 buffers clean; peak {peak_max:.3}; min rms {min_rms:.4} @{at_rate}/{at_block}; pitch A4 max err {max_err:.2}%; block 64 vs 2048 null {d:.1} dB");
}

#[test]
fn wave2_rates_buffers_pitch_small_blocks_and_block_independence() {
    use aq_suite::plugins::{aq_chord_synth, aq_club_synth, aq_lo_fi_keys, aq_poly_analog, aq_sub_bass, aq_wavetable};
    matrix_one::<aq_wavetable::WavetableDsp>("AQ Wavetable", &aq_wavetable::PARAMS, &[60, 64, 67], &[("unison", "1"), ("lfo_depth", "0"), ("mseg_depth", "0"), ("motion", "0"), ("detune", "0")]);
    matrix_one::<aq_poly_analog::PolyDsp>("AQ Poly Analog", &aq_poly_analog::PARAMS, &[57, 60, 64], &[("lfo_pitch", "0"), ("drift", "0"), ("lfo_pwm", "0"), ("lfo_amp", "0")]);
    matrix_one::<aq_club_synth::ClubDsp>("AQ Club Synth", &aq_club_synth::PARAMS, &[60, 64, 67], &[("lfo_depth", "0"), ("detune", "0")]);
    matrix_one::<aq_sub_bass::SubDsp>("AQ Sub Bass", &aq_sub_bass::PARAMS, &[45, 52], &[("pitch_env", "0.0 st"), ("glide", "Off"), ("legato", "Off"), ("wheel", "0")]);
    matrix_one::<aq_lo_fi_keys::LoFiKeysDsp>("AQ Lo-Fi Keys", &aq_lo_fi_keys::PARAMS, &[60, 64, 67], &[("wobble", "0"), ("vibrato", "0"), ("mod_wheel", "0"), ("drift", "0"), ("flutter", "0")]);
    matrix_one::<aq_chord_synth::ChordDsp>("AQ Chord Synth", &aq_chord_synth::PARAMS, &[60], &[("motion", "0"), ("vibrato", "0"), ("fm", "0"), ("mix", "0"), ("wave", "Sine"), ("lock", "Off")]);
}

fn robust_one<I: AqSynth>(name: &str, defs: &'static [Param], small_keys: &[u8], max_peak_16: f32) {
    let starts = default_steps(defs);
    // Every parameter at both extremes, plus all-min/all-max.
    for (k, p) in defs.iter().enumerate() {
        for step in [0, max_step_of(defs, k)] {
            let mut s = starts.clone();
            s[k] = step;
            let out = render_instrument::<I>(RATE, defs, &s, 4_320, 128, &chord(small_keys, 0.85, 0, 2_400));
            check_clean(&format!("{name} {} = {step}", p.id), &out, 8.0);
        }
    }
    for (label, pick) in [("all-min", 0usize), ("all-max", 1usize)] {
        let s: Vec<i32> = defs.iter().enumerate().map(|(k, _)| if pick == 0 { 0 } else { max_step_of(defs, k) }).collect();
        let out = render_instrument::<I>(RATE, defs, &s, 4_320, 128, &chord(small_keys, 0.85, 0, 2_400));
        check_clean(&format!("{name} {label}"), &out, 8.0);
    }
    // 16-note chord bounded and audible.
    let keys: Vec<u8> = (48..64).collect();
    let big = render_instrument::<I>(RATE, defs, &starts, 16_800, 128, &chord(&keys, 1.0, 0, 14_400));
    let (peak16, rms16) = assert_clean(&format!("{name} 16-note chord"), &big, 8.0);
    assert!(peak16 <= max_peak_16, "{name}: 16-note chord peak {peak16:.3} exceeds {max_peak_16:.2}");
    assert!(rms16 > 0.02, "{name}: 16-note chord too quiet ({rms16:.5})");
    // Reset mid-note -> exact silence -> new note sounds.
    let mut dsp = I::new(RATE);
    dsp.set(&starts, &Song::default());
    dsp.reset();
    {
        let (player, patch) = dsp.player();
        player.note_on(60, 0, None, 0.85, patch);
    }
    let mut a = Stereo::silence(6_400);
    for at in (0..6_400).step_by(64) {
        let to = (at + 64).min(6_400);
        dsp.render(&mut a.l[at..to], &mut a.r[at..to]);
    }
    assert!(a.rms() > 1e-5, "{name}: note before reset is silent ({:.3e})", a.rms());
    dsp.reset();
    let mut z = Stereo::silence(3_200);
    for at in (0..3_200).step_by(64) {
        let to = (at + 64).min(3_200);
        dsp.render(&mut z.l[at..to], &mut z.r[at..to]);
    }
    let zp = z.l.iter().chain(&z.r).fold(0.0f32, |m, v| m.max(v.abs()));
    assert_eq!(zp, 0.0, "{name}: reset mid-note did not produce exact silence (peak {zp:.3e})");
    {
        let (player, patch) = dsp.player();
        player.note_on(64, 0, None, 0.85, patch);
    }
    let mut b = Stereo::silence(6_400);
    for at in (0..6_400).step_by(64) {
        let to = (at + 64).min(6_400);
        dsp.render(&mut b.l[at..to], &mut b.r[at..to]);
    }
    assert!(b.rms() > 1e-5, "{name}: new note after reset is silent ({:.3e})", b.rms());
    // AllNotesOff tail: silent in the last 0.8 s of an 8 s tail.
    let ev = [TimedMidi { frame: 0, msg: MidiMsg::NoteOn { key: 60, velocity: 0.9 } }, TimedMidi { frame: 4_800, msg: MidiMsg::AllNotesOff }];
    let tail_out = render_instrument::<I>(RATE, defs, &starts, 8 * RATE as usize, 256, &ev);
    let tail_peak = tail_out.l[tail_out.l.len() - (RATE * 0.8) as usize..].iter().chain(&tail_out.r[tail_out.r.len() - (RATE * 0.8) as usize..]).fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(tail_peak < 3e-4, "{name}: a stuck note remains 8 s after AllNotesOff (peak {tail_peak:.3e})");
    // Latency 0 and sample-accurate onset at 1000 vs 1007.
    let dsp0 = I::new(RATE);
    assert_eq!(dsp0.latency(), 0, "{name}: declares non-zero latency");
    let ev_at = |frame: usize| [TimedMidi { frame, msg: MidiMsg::NoteOn { key: 60, velocity: 0.85 } }, TimedMidi { frame: 2_400, msg: MidiMsg::NoteOff { key: 60 } }];
    let o1 = render_instrument::<I>(RATE, defs, &starts, 4_000, 128, &ev_at(1000));
    let o2 = render_instrument::<I>(RATE, defs, &starts, 4_000, 128, &ev_at(1007));
    let pre = o1.l[..1000].iter().chain(&o1.r[..1000]).fold(0.0f32, |m, v| m.max(v.abs()));
    assert_eq!(pre, 0.0, "{name}: energy before note-on (latency/preroll) peak {pre:.2e}");
    let first1 = o1.l.iter().enumerate().find(|(_, v)| **v != 0.0).map(|(i, _)| i).unwrap_or(usize::MAX);
    let first2 = o2.l.iter().enumerate().find(|(_, v)| **v != 0.0).map(|(i, _)| i).unwrap_or(usize::MAX);
    assert!(first1 >= 1000 && first1 <= 1016, "{name}: first sample at {first1} for note-on at 1000");
    assert!(first2 >= 1007 && first2 <= 1023, "{name}: first sample at {first2} for note-on at 1007");
    eprintln!("AUDIT W2 {name}: extremes clean; 16-note peak {peak16:.3} (limit {max_peak_16}), rms {rms16:.4}; reset exact 0; tail {tail_peak:.2e}; onset {first1}/{first2}");
}

fn check_clean(label: &str, out: &Stereo, limit: f32) {
    assert!(out.iter().all(|v| v.is_finite()), "{label}: non-finite sample");
    assert!(!aq_suite::audit::has_subnormal(out), "{label}: subnormal sample");
    assert!(out.peak() <= limit, "{label}: peak {:.3} over {limit}", out.peak());
}

#[test]
fn wave2_extremes_sixteen_notes_reset_tail_and_zero_onset_latency() {
    use aq_suite::plugins::{aq_chord_synth, aq_club_synth, aq_lo_fi_keys, aq_poly_analog, aq_sub_bass, aq_wavetable};
    robust_one::<aq_wavetable::WavetableDsp>("AQ Wavetable", &aq_wavetable::PARAMS, &[60, 64], 4.0);
    robust_one::<aq_poly_analog::PolyDsp>("AQ Poly Analog", &aq_poly_analog::PARAMS, &[60, 64], 4.0);
    robust_one::<aq_club_synth::ClubDsp>("AQ Club Synth", &aq_club_synth::PARAMS, &[60, 64], 4.0);
    robust_one::<aq_sub_bass::SubDsp>("AQ Sub Bass", &aq_sub_bass::PARAMS, &[45], 2.0);
    robust_one::<aq_lo_fi_keys::LoFiKeysDsp>("AQ Lo-Fi Keys", &aq_lo_fi_keys::PARAMS, &[60, 64], 4.0);
    robust_one::<aq_chord_synth::ChordDsp>("AQ Chord Synth", &aq_chord_synth::PARAMS, &[60, 64], 2.0);
}

fn state_one(name: &str, aq: &'static AqSpec, defs: &'static [Param], table: PresetTable) {
    use aq_suite::nih_plug::prelude::{Param as NihParam, Params as NihParams};
    use aq_ui::{AqBinding, AqPresetBank, Model};
    let resolved = resolve_params(defs, table);
    let binding = AqBinding::new(aq, AqPresetBank::from_entries(aq, table));
    for (k, p) in binding.params.p.iter().enumerate() {
        for step in 0..=max_step_of(defs, k) {
            let norm = NihParam::preview_normalized(p, step);
            assert_eq!(NihParam::preview_plain(p, norm), step, "{name}: {} host-normalized round-trip lost step {step}", defs[k].id);
        }
    }
    for (i, preset) in resolved.iter().enumerate() {
        let fresh = AqBinding::new(aq, AqPresetBank::from_entries(aq, table));
        assert!(fresh.editor.apply_preset(i), "{name}: apply_preset({i}) failed");
        assert_eq!(fresh.editor.preset_index(), i);
        assert_eq!(fresh.editor.preset_name().as_deref(), Some(preset.name.as_str()));
        assert_eq!(fresh.steps(), preset.steps, "{name}: preset {:?} applied wrong steps", preset.name);
        assert!(!fresh.editor.is_dirty(), "{name}: preset apply left dirty");
        let model = fresh.model();
        for (k, p) in defs.iter().enumerate() {
            assert_eq!(model.text(&p.id), p.text(preset.steps[k]), "{name}: model text of {} for preset {:?}", p.id, preset.name);
        }
        let saved: Vec<f32> = (0..defs.len()).map(|k| NihParam::preview_normalized(&binding.params.p[k], preset.steps[k])).collect();
        let loaded = AqBinding::new(aq, AqPresetBank::from_entries(aq, table));
        for (k, p) in loaded.params.p.iter().enumerate() {
            loaded.params.live.set(NihParam::as_ptr(p), saved[k]);
        }
        assert_eq!(loaded.steps(), preset.steps, "{name}: save/load round-trip failed for preset {:?}", preset.name);
    }
    let fields = NihParams::serialize_fields(&*binding.params);
    assert!(fields.contains_key("state"), "{name}: state field missing");
    let fresh_params = aq_ui::lemon_small_fx::params::FxParams::new(aq.def);
    NihParams::deserialize_fields(&fresh_params, &fields);
    assert_eq!(NihParams::serialize_fields(&fresh_params), fields, "{name}: state fields changed on round-trip");
    eprintln!("AUDIT W2 {name}: state ok; {} parameters host round-trip; {} presets apply/restore exactly; state fields identical", defs.len(), resolved.len());
}

#[test]
fn wave2_instruments_state_and_preset_apply_roundtrip() {
    use aq_suite::plugins::{aq_chord_synth, aq_club_synth, aq_lo_fi_keys, aq_poly_analog, aq_sub_bass, aq_wavetable};
    state_one("AQ Wavetable", &aq_wavetable::AQ, &aq_wavetable::PARAMS, aq_wavetable::PRESETS);
    state_one("AQ Poly Analog", &aq_poly_analog::AQ, &aq_poly_analog::PARAMS, aq_poly_analog::PRESETS);
    state_one("AQ Club Synth", &aq_club_synth::AQ, &aq_club_synth::PARAMS, aq_club_synth::PRESETS);
    state_one("AQ Sub Bass", &aq_sub_bass::AQ, &aq_sub_bass::PARAMS, aq_sub_bass::PRESETS);
    state_one("AQ Lo-Fi Keys", &aq_lo_fi_keys::AQ, &aq_lo_fi_keys::PARAMS, aq_lo_fi_keys::PRESETS);
    state_one("AQ Chord Synth", &aq_chord_synth::AQ, &aq_chord_synth::PARAMS, aq_chord_synth::PRESETS);
}
