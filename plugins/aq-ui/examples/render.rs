// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! Deterministic headless renderer for the AQ Suite design system.
//!
//! Renders every demo plugin (compact FX, standard FX, flagship EQ, instrument) from the *real* editor code — no GUI
//! window, no real user profile — at 1× and 1.5× in active-signal and bypass states, plus a 640 px Plugin Picker
//! thumbnail. Telemetry is driven through the same public API the audio thread uses (`observe_output`, `push_trace`,
//! `set_reduction_db`, `show_notes`, `set_spectrum`), so every meter, scope, spectrum and key highlight in the PNGs
//! comes from a deterministic "audio" run of that plugin's demonstration DSP model.
//!
//! ```text
//! cargo run -p aq-ui --example render --offline -- --out ../../risultati/aq-fase0
//! cargo run -p aq-ui --example render --offline -- --out target/aq-shots --only aq-analog-drive
//! ```
//!
//! Exit code is non-zero when any layout issue is reported (text overflow, cards that do not fit, crowded bars).

use std::f32::consts::TAU;
use std::path::{Path, PathBuf};

use aq_ui::aq_chrome;
use aq_ui::demo::{Demo, demos};
use aq_ui::{AqBinding, AqEditor, AqSpec, AqTarget, Model, SPECTRUM_BINS};
use os_ui::Canvas;

const RATE: f32 = 48_000.0;

fn lcg(state: &mut u32) -> f32 {
    *state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    ((*state >> 9) as f32 / (1u32 << 23) as f32) * 2.0 - 1.0
}

/// Log-spaced spectrum bins (30 Hz..16 kHz) from a real time-domain window, by direct DFT at the bin centres.
fn spectrum_bins(samples: &[f32]) -> Vec<f32> {
    let n = samples.len().min(8192).max(64);
    let window = &samples[..n];
    let mut out = Vec::with_capacity(SPECTRUM_BINS);
    for k in 0..SPECTRUM_BINS {
        let hz = 30.0 * (16_000.0f32 / 30.0).powf(k as f32 / (SPECTRUM_BINS - 1) as f32);
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (i, x) in window.iter().enumerate() {
            let t = i as f32 / RATE;
            let w = 0.5 - 0.5 * (TAU * i as f32 / n as f32).cos();
            let ph = TAU * hz * t;
            re += f64::from(*x) * f64::from(w) * f64::from(ph.cos());
            im -= f64::from(*x) * f64::from(w) * f64::from(ph.sin());
        }
        let mag = (re * re + im * im).sqrt() / n as f64;
        out.push((mag * 4.0).min(1.0) as f32);
    }
    let peak = out.iter().fold(0.0f32, |m, v| m.max(*v));
    if peak > 1e-6 { for v in &mut out { *v /= peak; } }
    out
}

fn peak_of(s: &[f32]) -> f32 { s.iter().fold(0.0f32, |m, v| m.max(v.abs())) }

/// The physical value of a parameter (Hz, dB, ms, %) from its stored step.
fn phys(spec: &AqSpec, model: &dyn Model, id: &str) -> f32 {
    spec.param(id).map_or(0.0, |p| p.value(model.plain(id).round() as i32))
}

/// Drives the telemetry of a demo through its public audio-thread API with deterministic "audio".
fn drive_telemetry(slug: &str, binding: &AqBinding, bypass: bool) {
    let t = &binding.telemetry;
    let model = binding.model();
    let frames = 16_384usize;
    let mut rng = 0x1234_5678u32;
    match slug {
        "aq-auto-pan" => {
            let rate = phys(binding.spec, &model, "rate").clamp(0.05, 8.0);
            let depth = phys(binding.spec, &model, "depth") / 100.0;
            let mix = if bypass { 0.0 } else { phys(binding.spec, &model, "mix") / 100.0 };
            let (mut l, mut r, mut il, mut ir) = (vec![0.0f32; frames], vec![0.0f32; frames], vec![0.0f32; frames], vec![0.0f32; frames]);
            for i in 0..frames {
                let tt = i as f32 / RATE;
                let x = 0.5 * (TAU * 180.0 * tt).sin() + 0.18 * (TAU * 540.0 * tt).sin();
                let pan = (TAU * rate * tt).sin() * depth * 0.85;
                il[i] = x;
                ir[i] = x;
                l[i] = x * (1.0 - 0.4 * mix * (0.5 + 0.5 * pan));
                r[i] = x * (1.0 + 0.4 * mix * (0.5 + 0.5 * pan)) * 0.85;
            }
            t.set_input_peaks(peak_of(&il), peak_of(&ir));
            t.observe_output(&l, &r);
            t.set_reduction_db(0.0);
            t.push_trace(aq_chrome::dbfs(peak_of(&l)), 0.0);
            t.set_spectrum(&spectrum_bins(&l));
        }
        "aq-analog-drive" => {
            let drive = phys(binding.spec, &model, "drive") / 100.0;
            let mix = phys(binding.spec, &model, "mix") / 100.0;
            let (mut l, mut r, mut il, mut ir) = (vec![0.0f32; frames], vec![0.0f32; frames], vec![0.0f32; frames], vec![0.0f32; frames]);
            let gain = 1.0 + 5.0 * drive;
            let norm = gain.tanh();
            for i in 0..frames {
                let tt = i as f32 / RATE;
                let x = 0.38 * (TAU * 220.0 * tt).sin() + 0.2 * (TAU * 660.0 * tt).sin() + 0.12 * (TAU * 1320.0 * tt).sin() + 0.05 * lcg(&mut rng);
                let wet = if bypass { x } else { ((x * gain).tanh() / norm) * 0.85 };
                let y = if bypass { x } else { x * (1.0 - mix) + wet * mix };
                let (a, b) = (x, x * 0.97);
                il[i] = a;
                ir[i] = b;
                l[i] = y;
                r[i] = y * 0.97;
            }
            t.set_input_peaks(peak_of(&il), peak_of(&ir));
            t.observe_output(&l, &r);
            t.set_reduction_db(0.0);
            t.push_trace(aq_chrome::dbfs(peak_of(&l)), 0.0);
            t.set_spectrum(&spectrum_bins(&l));
        }
        "aq-dynamic-eq" => {
            let thresh = phys(binding.spec, &model, "threshold");
            let ratio_idx = model.plain("ratio").round().clamp(1.0, 3.0) as usize;
            let ratio = [2.0f32, 4.0, 8.0, 12.0][ratio_idx];
            let (mut l, mut r, mut il, mut ir) = (vec![0.0f32; frames], vec![0.0f32; frames], vec![0.0f32; frames], vec![0.0f32; frames]);
            let mut gr = 0.0f32;
            for i in 0..frames {
                let tt = i as f32 / RATE;
                let env = 0.5 + 0.35 * (TAU * 2.2 * tt).sin();
                let _ = env;
                let xl = 0.55 * (TAU * 220.0 * tt).sin() + 0.35 * (TAU * 1000.0 * tt).sin() + 0.12 * (TAU * 6500.0 * tt).sin();
                let level_db = aq_chrome::dbfs(peak_env(xl));
                let over = (level_db - thresh).max(0.0);
                let reduction = if bypass { 0.0 } else { over * (1.0 - 1.0 / ratio) };
                gr = gr.max(reduction);
                let g = 10f32.powf(-reduction / 20.0);
                let y = (if bypass { xl } else { xl }) * g;
                il[i] = xl;
                ir[i] = xl * 0.92;
                l[i] = y;
                r[i] = y * 0.92;
            }
            t.set_input_peaks(peak_of(&il), peak_of(&ir));
            t.observe_output(&l, &r);
            t.set_reduction_db(gr);
            t.push_trace(aq_chrome::dbfs(peak_of(&l)), gr);
            t.set_spectrum(&spectrum_bins(&l));
            t.set_loudness(f32::NAN, f32::NAN);
        }
        "aq-grand-piano" => {
            let notes: &[(u8, f32)] = &[(60, 0.82), (64, 0.70), (67, 0.76)];
            let mut bits = [0u64; 2];
            for (n, v) in notes {
                bits[(*n >> 6) as usize] |= 1u64 << (n & 63);
                t.set_velocity(*n, *v);
            }
            t.show_notes(bits);
            let (mut l, mut r) = (vec![0.0f32; frames], vec![0.0f32; frames]);
            for i in 0..frames {
                let tt = i as f32 / RATE;
                let decay = (-tt * 2.6).exp();
                let mut s = 0.0f32;
                for (k, (n, v)) in notes.iter().enumerate() {
                    let f0 = 440.0 * 2f32.powf((*n as f32 - 69.0) / 12.0);
                    let mut voice = 0.0f32;
                    for h in 1..=5 {
                        voice += (TAU * f0 * h as f32 * tt).sin() / (h as f32 * 1.6);
                    }
                    s += voice * *v * (0.55 + 0.15 * k as f32);
                }
                let y = 0.16 * s * decay;
                l[i] = y * (1.0 + 0.08 * (TAU * 0.6 * tt).sin());
                r[i] = y * (1.0 - 0.08 * (TAU * 0.6 * tt).sin());
            }
            t.observe_output(&l, &r);
            t.set_reduction_db(0.0);
            t.push_trace(aq_chrome::dbfs(peak_of(&l)), 0.0);
            t.set_spectrum(&spectrum_bins(&l));
        }
        _ => {}
    }
}

fn peak_env(x: f32) -> f32 { x.abs() }

fn render_at(ed: &AqEditor, binding: &AqBinding, scale: f32) -> Canvas {
    let (w, h) = ed.spec.size.dims();
    let pw = (w as f32 * scale).round().max(1.0) as u32;
    let ph = (h as f32 * scale).round().max(1.0) as u32;
    let mut canvas = Canvas::new(pw, ph, scale).expect("canvas");
    let model = binding.model();
    let _ = ed.render_view(&mut canvas, &model);
    canvas
}

fn save(canvas: &Canvas, path: &Path, manifest: &mut Vec<String>, label: &str) {
    canvas.pixmap.save_png(path).expect("save PNG");
    manifest.push(format!("{}\t{}x{}\t{}", path.file_name().and_then(|s| s.to_str()).unwrap_or("?"), canvas.pixmap.width(), canvas.pixmap.height(), label));
}

fn render_demo(demo: &Demo, out: &Path, manifest: &mut Vec<String>) -> Vec<String> {
    let mut issues = Vec::new();
    let ed = &demo.binding.editor;
    // First open is already clean preset 0: `AqBinding::new` rebases the host parameters to preset 0 before the audio
    // side or editor can see them. Render exactly what the user sees on first open (no `apply_preset` call).
    assert_eq!(ed.preset_index(), 0, "{}: first-open preset index", demo.slug);
    assert!(!ed.is_dirty(), "{}: first open must be clean (no `*`)", demo.slug);
    // Active signal.
    drive_telemetry(demo.slug, &demo.binding, false);
    let active_1x = render_at(ed, &demo.binding, 1.0);
    issues.extend(ed.render_issues().into_iter().map(|i| format!("{} @1x: {i}", demo.slug)));
    save(&active_1x, &out.join(format!("{}-1x.png", demo.slug)), manifest, "active 1x");
    let active_15 = render_at(ed, &demo.binding, 1.5);
    issues.extend(ed.render_issues().into_iter().map(|i| format!("{} @1.5x: {i}", demo.slug)));
    save(&active_15, &out.join(format!("{}-1.5x.png", demo.slug)), manifest, "active 1.5x");
    // 640 px picker thumbnail from the real UI code (active signal).
    {
        let (w, h) = ed.spec.size.dims();
        let scale = 640.0 / w as f32;
        let ph = (h as f32 * scale).round().max(1.0) as u32;
        let mut canvas = Canvas::new(640, ph, scale).expect("canvas");
        let model = demo.binding.model();
        let _ = ed.render_view(&mut canvas, &model);
        issues.extend(ed.render_issues().into_iter().map(|i| format!("{} @640: {i}", demo.slug)));
        save(&canvas, &out.join(format!("{}-picker-640.png", demo.slug)), manifest, "picker 640px");
    }
    // Bypass state: click the real power ring, then render.
    ed.click_target(&AqTarget::Power);
    assert!(ed.is_bypassed(), "{}: power ring did not bypass", demo.slug);
    drive_telemetry(demo.slug, &demo.binding, true);
    let bypass_1x = render_at(ed, &demo.binding, 1.0);
    issues.extend(ed.render_issues().into_iter().map(|i| format!("{} bypass @1x: {i}", demo.slug)));
    save(&bypass_1x, &out.join(format!("{}-bypass-1x.png", demo.slug)), manifest, "bypass 1x");
    let bypass_15 = render_at(ed, &demo.binding, 1.5);
    issues.extend(ed.render_issues().into_iter().map(|i| format!("{} bypass @1.5x: {i}", demo.slug)));
    save(&bypass_15, &out.join(format!("{}-bypass-1.5x.png", demo.slug)), manifest, "bypass 1.5x");
    issues
}

fn main() {
    let mut out: Option<PathBuf> = None;
    let mut only: Option<String> = None;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--out" => out = args.next().map(PathBuf::from),
            "--only" => only = args.next(),
            "--help" | "-h" => {
                println!("usage: render [--out DIR] [--only SLUG]");
                println!("  --out DIR    output directory (default: <workspace>/target/aq-shots)");
                println!("  --only SLUG  one of: aq-auto-pan, aq-analog-drive, aq-dynamic-eq, aq-grand-piano");
                return;
            }
            other => {
                eprintln!("unknown argument: {other}");
                std::process::exit(2);
            }
        }
    }
    let out = out.unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/aq-shots"));
    if let Err(e) = std::fs::create_dir_all(&out) {
        eprintln!("cannot create {}: {e}", out.display());
        std::process::exit(2);
    }
    let out = out.canonicalize().unwrap_or(out);
    let mut manifest: Vec<String> = Vec::new();
    let mut issues = Vec::new();
    let mut rendered = 0usize;
    for demo in demos() {
        if let Some(only) = &only
            && only != demo.slug
        {
            continue;
        }
        if let Err(e) = demo.spec.validate() {
            issues.extend(e.into_iter().map(|i| format!("{} spec: {i}", demo.slug)));
        }
        let before = manifest.len();
        issues.extend(render_demo(&demo, &out, &mut manifest));
        rendered += manifest.len() - before;
        println!("{}: {} files", demo.slug, manifest.len() - before);
    }
    if rendered == 0 {
        eprintln!("no demo matched --only");
        std::process::exit(2);
    }
    manifest.sort();
    let manifest_path = out.join("manifest.tsv");
    let mut text = String::from("file\tpixels\tstate\n");
    for line in &manifest {
        text.push_str(line);
        text.push('\n');
    }
    if let Err(e) = std::fs::write(&manifest_path, text) {
        eprintln!("cannot write {}: {e}", manifest_path.display());
        std::process::exit(2);
    }
    println!("\nrendered {} screenshots into {}", manifest.len(), out.display());
    println!("manifest: {}", manifest_path.display());
    if issues.is_empty() {
        println!("layout issues: none");
    } else {
        println!("layout issues: {}", issues.len());
        for i in &issues {
            eprintln!("  - {i}");
        }
        std::process::exit(1);
    }
}
