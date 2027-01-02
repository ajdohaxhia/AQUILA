// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Headless, real-signal screenshots for every AQ plugin: 1×, 1.5×, bypass and a 640 px Plugin Picker thumbnail.
//!
//! The renderer runs the plugin's real DSP on a short deterministic phrase, drives the AQ telemetry with the measured
//! output (meters, scope, spectrum, lit notes), then paints the real editor off-screen through [`aq_ui::AqEditor`].
//! No window, no user profile and no fake animation are involved. Layout issues reported by the editor are returned so
//! the visual audit can fail on a clipped label or overflowing card.

use std::f64::consts::TAU;
use std::path::Path;

use aq_ui::{AqBinding, AqPresetBank, AqTarget, SPECTRUM_BINS};
use os_ui::Canvas;

use crate::bench::chord;
use crate::core::{AqEffect as _, ParamView, ProcessCtx};
use crate::runtime::{AqEffectPlugin, AqInstrumentPlugin};

const RATE: f32 = 48_000.0;

/// One rendered image and the layout issues found while painting it.
pub struct Shot {
    pub canvas: Canvas,
    pub issues: Vec<String>,
}

fn log_spectrum(samples: &[f32]) -> Vec<f32> {
    let n = samples.len().min(8192).max(256);
    let src = &samples[..n];
    let mut bins = Vec::with_capacity(SPECTRUM_BINS);
    for k in 0..SPECTRUM_BINS {
        let hz = 30.0 * (16_000.0f32 / 30.0).powf(k as f32 / (SPECTRUM_BINS - 1) as f32);
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (i, x) in src.iter().enumerate() {
            let w = 0.5 - 0.5 * (TAU * i as f64 / n as f64).cos();
            let ph = TAU * hz as f64 * i as f64 / f64::from(RATE);
            re += f64::from(*x) * w * ph.cos();
            im -= f64::from(*x) * w * ph.sin();
        }
        let mag = (re * re + im * im).sqrt() / n as f64;
        bins.push((mag * 4.0).min(1.0) as f32);
    }
    let peak = bins.iter().fold(0.0f32, |m, v| m.max(*v));
    if peak > 1e-6 {
        for b in &mut bins {
            *b = (*b / peak).sqrt();
        }
    }
    bins
}

fn push_audio(tm: &aq_ui::AqTelemetry, output: &[f32], input_peak: f32, reduction_db: f32, spectrum: &[f32]) {
    tm.set_input_peaks(input_peak, input_peak);
    for chunk in output.chunks(256) {
        tm.observe_output(chunk, chunk);
    }
    tm.set_reduction_db(reduction_db);
    let pk = output.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    tm.push_trace(20.0 * pk.max(1e-9).log10(), reduction_db);
    tm.set_spectrum(spectrum);
}

fn paint(binding: &AqBinding, scale: f32) -> Shot {
    let (w, h) = binding.editor.spec.size.dims();
    let pw = (w as f32 * scale).round().max(1.0) as u32;
    let ph = (h as f32 * scale).round().max(1.0) as u32;
    let mut canvas = Canvas::new(pw, ph, scale).expect("AQ screenshot canvas");
    let model = binding.model();
    let _ = binding.editor.render_view(&mut canvas, &model);
    Shot { canvas, issues: binding.editor.render_issues() }
}

fn paint_at_width(binding: &AqBinding, width: u32) -> Shot {
    let (w, h) = binding.editor.spec.size.dims();
    let scale = width as f32 / w as f32;
    let ph = (h as f32 * scale).round().max(1.0) as u32;
    let mut canvas = Canvas::new(width, ph, scale).expect("AQ picker canvas");
    let model = binding.model();
    let _ = binding.editor.render_view(&mut canvas, &model);
    Shot { canvas, issues: binding.editor.render_issues() }
}

fn save(canvas: &Canvas, path: &Path) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("screenshot folder");
    }
    canvas.pixmap.save_png(path).expect("save AQ screenshot PNG");
}

fn slug_of(clap_id: &str) -> &str {
    clap_id.strip_prefix("com.aquila.studio.").unwrap_or(clap_id)
}

fn steps_of(binding: &AqBinding) -> Vec<i32> {
    (0..binding.params.p.len()).map(|k| binding.params.v(k)).collect()
}

/// Run an effect's real DSP over a song and publish the measured result to its telemetry.
fn drive_fx<P: AqEffectPlugin>(binding: &AqBinding) {
    let steps = steps_of(binding);
    // Somewhere in the middle of a bar, with the voice in it.
    let frames = (4.93 * RATE) as usize;
    let stereo_in = crate::audit::song(RATE, frames);
    // Some effects declare MIDI: send one note so their note-triggered logic is visible in the screenshot.
    let events = if <P::Dsp as crate::core::AqEffect>::WANTS_MIDI {
        vec![
            crate::bench::TimedMidi { frame: 0, msg: crate::core::MidiMsg::NoteOn { key: 60, velocity: 0.9 } },
            crate::bench::TimedMidi { frame: 6000, msg: crate::core::MidiMsg::NoteOff { key: 60 } },
        ]
    } else {
        Vec::new()
    };
    // Drive the DSP with the binding's telemetry so analyzers can publish real spectrum/readouts, then overwrite the
    // output-derived visuals with the actual measured output.
    let mut dsp = P::Dsp::new(RATE);
    dsp.prepare(RATE);
    dsp.reset();
    let mut out = stereo_in.clone();
    let tm = &*binding.telemetry;
    let mut at = 0usize;
    let mut next = 0usize;
    let mut sample = 0u64;
    let mut column = (0usize, 0.0f32, 0.0f32);
    while at < frames {
        let mut here: Vec<crate::core::MidiMsg> = Vec::new();
        while next < events.len() && events[next].frame <= at {
            here.push(events[next].msg);
            next += 1;
        }
        let to = (at + 128).min(frames);
        let params = ParamView { steps: &steps, defs: P::SPEC.params };
        let mut cx = ProcessCtx { params, rate: RATE, tempo: 120.0, beats: Some(sample as f64 / f64::from(RATE) * 2.0), hq: false, sidechain: None, midi: &here, telemetry: tm, sample };
        dsp.process(&mut out.l[at..to], &mut out.r[at..to], &mut cx);
        column = (column.0 + to - at, out.l[at..to].iter().chain(&out.r[at..to]).fold(column.1, |a, x| a.max(x.abs())), column.2.max(tm.reduction_db()));
        if column.0 >= 600 {
            tm.push_trace(20.0 * column.1.max(1e-9).log10(), column.2);
            column = (0, 0.0, 0.0);
        }
        at = to;
        sample += 128;
    }
    let mono: Vec<f32> = out.l.iter().zip(&out.r).map(|(a, b)| 0.5 * (a + b)).collect();
    let red = binding.telemetry.reduction_db();
    push_audio(binding.telemetry.as_ref(), &mono, stereo_in.peak(), red, &log_spectrum(&mono));
}

/// Run an instrument's real DSP on a short chord and publish the measured output + lit notes to its telemetry.
fn drive_inst<P: AqInstrumentPlugin>(binding: &AqBinding) {
    let steps = steps_of(binding);
    let frames = 14_000usize;
    let keys = P::POSE;
    let mut ev = chord(keys, 0.82, 0, frames - 2500);
    ev.push(crate::bench::TimedMidi { frame: 100, msg: crate::core::MidiMsg::Control { cc: 1, value: 0.4 } });
    let out = crate::bench::watched_instrument::<P::Dsp>(RATE, &steps, frames, 128, &ev, Some((frames - 4_000, binding.telemetry.as_ref())));
    let mono: Vec<f32> = out.l.iter().zip(&out.r).map(|(a, b)| 0.5 * (a + b)).collect();
    let tm = binding.telemetry.as_ref();
    push_audio(tm, &mono, 0.0, 0.0, &log_spectrum(&mono));
    let mut lit = [0u64; 2];
    for &key in keys {
        lit[usize::from(key >> 6 & 1)] |= 1 << (key & 63);
        tm.set_velocity(key, 0.82);
    }
    tm.show_notes(lit);
}

/// With `AQ_TABS`, a picture of every page of the window's controls too.
fn tabs(slug: &str, binding: &AqBinding, out_dir: &Path) -> Vec<String> {
    let mut issues = Vec::new();
    if std::env::var_os("AQ_TABS").is_none() { return issues; }
    for (k, tab) in binding.editor.spec.tabs.iter().enumerate() {
        let _ = binding.editor.click_target(&AqTarget::Tab(k));
        let shot = paint(binding, 1.5);
        issues.extend(shot.issues.into_iter().map(|i| format!("{slug} {}: {i}", tab.name)));
        let name: String = tab.name.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
        save(&shot.canvas, &out_dir.join(format!("{slug}-tab-{}-{name}.png", k + 1)));
    }
    let _ = binding.editor.click_target(&AqTarget::Tab(0));
    issues
}

/// Render all required screenshots for one effect. Returns any layout issues (empty = clean).
pub fn shots_fx<P: AqEffectPlugin>(out_dir: &Path) -> Vec<String> {
    let slug = slug_of(P::CLAP_ID);
    let binding = AqBinding::new(P::SPEC, AqPresetBank::from_entries(P::SPEC, P::PRESETS));
    let _ = binding.editor.apply_preset(preset());
    drive_fx::<P>(&binding);
    if std::env::var_os("AQ_TIME").is_some() { time(&slug, &binding); }
    let mut issues = Vec::new();
    for (label, scale) in [("1x", 1.0f32), ("1.5x", 1.5)] {
        let shot = paint(&binding, scale);
        issues.extend(shot.issues.into_iter().map(|i| format!("{slug} {label}: {i}")));
        save(&shot.canvas, &out_dir.join(format!("{slug}-{label}.png")));
    }
    let pick = paint_at_width(&binding, 640);
    issues.extend(pick.issues.into_iter().map(|i| format!("{slug} picker: {i}")));
    save(&pick.canvas, &out_dir.join(format!("{slug}-picker-640.png")));
    issues.extend(tabs(&slug, &binding, out_dir));
    // Bypass state through the real chrome power ring.
    let _ = binding.editor.click_target(&AqTarget::Power);
    if !binding.editor.is_bypassed() {
        issues.push(format!("{slug}: power ring did not switch bypass"));
    }
    for (label, scale) in [("bypass-1x", 1.0f32), ("bypass-1.5x", 1.5)] {
        let shot = paint(&binding, scale);
        issues.extend(shot.issues.into_iter().map(|i| format!("{slug} {label}: {i}")));
        save(&shot.canvas, &out_dir.join(format!("{slug}-{label}.png")));
    }
    issues
}

/// How long a window at 2x takes: painted whole, and painted again while it sounds.
fn time(slug: &str, binding: &AqBinding) {
    let (w, h) = binding.editor.spec.size.dims();
    let mut canvas = Canvas::new(2 * w as u32, 2 * h as u32, 2.0).expect("canvas");
    let model = binding.model();
    let mut run = |whole: bool| {
        binding.editor.render_view(&mut canvas, &model);
        let clock = std::time::Instant::now();
        for _ in 0..12 { if whole { canvas.stamp = 0; } binding.editor.render_view(&mut canvas, &model); }
        clock.elapsed().as_secs_f64() * 1e3 / 12.0
    };
    println!("{slug}: {:.1} ms for the whole window, {:.1} ms for what moves", run(true), run(false));
}

/// Which factory preset is shown: the first, or `AQ_PRESET`.
fn preset() -> usize { std::env::var("AQ_PRESET").ok().and_then(|v| v.parse().ok()).unwrap_or(0) }

/// Render all required screenshots for one instrument.
pub fn shots_inst<P: AqInstrumentPlugin>(out_dir: &Path) -> Vec<String> {
    let slug = slug_of(P::CLAP_ID);
    let binding = AqBinding::new(P::SPEC, AqPresetBank::from_entries(P::SPEC, P::PRESETS));
    let _ = binding.editor.apply_preset(preset());
    drive_inst::<P>(&binding);
    if std::env::var_os("AQ_TIME").is_some() { time(&slug, &binding); }
    let mut issues = Vec::new();
    for (label, scale) in [("1x", 1.0f32), ("1.5x", 1.5)] {
        let shot = paint(&binding, scale);
        issues.extend(shot.issues.into_iter().map(|i| format!("{slug} {label}: {i}")));
        save(&shot.canvas, &out_dir.join(format!("{slug}-{label}.png")));
    }
    let pick = paint_at_width(&binding, 640);
    issues.extend(pick.issues.into_iter().map(|i| format!("{slug} picker: {i}")));
    save(&pick.canvas, &out_dir.join(format!("{slug}-picker-640.png")));
    issues.extend(tabs(&slug, &binding, out_dir));
    let _ = binding.editor.click_target(&AqTarget::Power);
    if !binding.editor.is_bypassed() {
        issues.push(format!("{slug}: power ring did not switch bypass"));
    }
    for (label, scale) in [("bypass-1x", 1.0f32), ("bypass-1.5x", 1.5)] {
        let shot = paint(&binding, scale);
        issues.extend(shot.issues.into_iter().map(|i| format!("{slug} {label}: {i}")));
        save(&shot.canvas, &out_dir.join(format!("{slug}-{label}.png")));
    }
    issues
}

fn compared(slug: &str, binding: &AqBinding) -> Vec<String> {
    use aq_ui::AqTarget as T;
    const SCALE: f32 = 1.5;
    let (editor, tm) = (&binding.editor, binding.telemetry.as_ref());
    let (w, h) = editor.spec.size.dims();
    let new = || Canvas::new((w as f32 * SCALE) as u32, (h as f32 * SCALE) as u32, SCALE).expect("canvas");
    let (mut kept, mut wrong, mut partly) = (new(), Vec::new(), 0);
    // A sound that was just chosen is on its way for a moment: the pictures are taken when it is there. To look for it is to
    // paint the window elsewhere, and what is painted next is then painted whole: so only when another one was chosen.
    let sound = (slug == "aq-granular").then(|| editor.spec.params.iter().position(|p| p.id == "sound")).flatten();
    let arrived = || {
        let mut look = new();
        for _ in 0..400 { editor.render_view(&mut look, &binding.model()); if crate::kit::samples::idle() { break; } std::thread::sleep(std::time::Duration::from_millis(5)); }
    };
    if sound.is_some() { arrived(); }
    let mut after = |what: &str, change: &dyn Fn()| {
        let model = binding.model();
        // Painted whole, then changed, then painted again on the same canvas: against the same moment painted whole.
        kept.stamp = 0;
        editor.render_view(&mut kept, &model);
        let (stamp, was) = (kept.stamp, sound.map(|k| binding.params.v(k)));
        change();
        if sound.map(|k| binding.params.v(k)) != was { arrived(); }
        editor.render_view(&mut kept, &model);
        partly += usize::from(kept.stamp == stamp);
        let mut fresh = new();
        editor.render_view(&mut fresh, &model);
        let wide = fresh.pixmap.width() as usize;
        let off: Vec<(usize, usize)> = kept.pixmap.pixels().iter().zip(fresh.pixmap.pixels()).enumerate().filter(|(_, (a, b))| a != b).map(|(i, _)| (i % wide, i / wide)).collect();
        if let (Some(x0), Some(x1), Some(y0), Some(y1)) = (off.iter().map(|q| q.0).min(), off.iter().map(|q| q.0).max(), off.iter().map(|q| q.1).min(), off.iter().map(|q| q.1).max()) {
            let at = |v: usize| (v as f32 / SCALE).round();
            if let Some(dir) = std::env::var_os("AQ_DIFFERENT") { for (c, of) in [(&kept, "part"), (&fresh, "whole")] { save(c, &Path::new(&dir).join(format!("{slug}-{of}.png"))); } }
            wrong.push(format!("{slug}, {what}: {} pixels are not those of the whole picture, from {},{} to {},{}", off.len(), at(x0), at(y0), at(x1), at(y1)));
        }
    };
    let hits = |editor: &aq_ui::AqEditor| editor.frame_hits();
    after("nothing new", &|| {});
    after("another sound", &|| {
        let half = tm.curve(0).map(|v| 0.4 * v);
        tm.set_curve(0, &half);
        tm.set_curve(1, &half);
        tm.set_meters(0.3, 0.2, 0.5, 0.4);
        tm.set_reduction_db(4.0);
        tm.set_loudness(-18.0, -2.0);
        (0..40).for_each(|k| tm.push_trace(-30.0 + 0.5 * k as f32, 3.0));
        (0..90).for_each(|k| tm.push_scope(0.5 * (0.2 * k as f32).sin(), 0.3 * (0.31 * k as f32).cos()));
        tm.set_velocity(61, 0.7);
        tm.show_notes([1 << 50 | 1 << 61, 1 << 3]);
    });
    after("silence", &|| { tm.show_notes([0, 0]); tm.set_curve(0, &[0.0; aq_ui::CURVE_LEN]); tm.set_meters(0.0, 0.0, 0.0, 0.0); });
    for tab in 0..editor.spec.tabs.len().max(1) {
        let _ = editor.click_target(&T::Tab(tab));
        let all = hits(editor);
        for (k, hit) in all.iter().enumerate() {
            let what = format!("tab {tab}, {:?}", hit.target);
            match &hit.target {
                T::Param(_) | T::ChoiceOpen(_) => { after(&format!("{what} turned"), &|| { for _ in 0..9 { editor.wheel_target(&hit.target, if k % 2 == 0 { 1.0 } else { -1.0 }); } }); }
                T::ParamStep(..) => { after(&format!("{what} chosen"), &|| { editor.click_target(&hit.target); }); }
                _ => {}
            }
            if k % 3 == 0 && !matches!(hit.target, T::Key(_)) { after(&format!("{what} under the mouse"), &|| { let _ = aq_ui::lemon_small_fx::editor::Extension::moved(editor.as_ref(), hit.r.cx(), hit.r.cy()); }); }
        }
    }
    editor.show_tour(Some(2));
    after("another sound under the tour", &|| { tm.set_meters(0.5, 0.4, 0.3, 0.2); tm.set_curve(0, &[0.2; aq_ui::CURVE_LEN]); tm.show_notes([1 << 52, 0]); });
    let buttons: Vec<_> = hits(editor).into_iter().filter(|h| matches!(h.target, T::Tour(_))).collect();
    for b in buttons { after(&format!("{:?} under the mouse", b.target), &|| { let _ = aq_ui::lemon_small_fx::editor::Extension::moved(editor.as_ref(), b.r.cx(), b.r.cy()); }); }
    editor.show_tour(None);
    // The graphic equalizer has one knob beside its plot: seven times is all there is.
    if partly < 6 { wrong.push(format!("{slug}: painted in part only {partly} times")); }
    wrong
}

/// The tour of a plug-in in the language that is set: what it speaks of is there, the light falls on it, and the card lies
/// in the window and beside the light. With a folder, pictures of it.
#[doc(hidden)]
pub fn tour<P: crate::AqPluginMeta>(out: Option<&Path>) -> Vec<String> {
    let binding = AqBinding::new(P::SPEC, AqPresetBank::from_entries(P::SPEC, P::PRESETS));
    let (ed, name, steps) = (&binding.editor, P::SPEC.name, aq_ui::tour::of(P::SPEC.name));
    let (w, h) = (P::SPEC.size.dims().0 as f32, P::SPEC.size.dims().1 as f32);
    let mut wrong = Vec::new();
    if steps.len() != 5 { wrong.push(format!("{name}: {} steps", steps.len())); }
    for (k, step) in steps.iter().enumerate() {
        let known = step.preset().map_or_else(|| matches!(step.at, "-" | "plot" | "ab") || P::SPEC.param(step.at).is_some(), |p| ed.presets().iter().any(|q| q.name == p));
        if !known { wrong.push(format!("{name}, step {k}: there is no {}", step.at)); }
        let mut c = Canvas::new(w as u32, h as u32, 1.0).expect("canvas");
        ed.show_tour(Some(k));
        ed.render_view(&mut c, &binding.model());
        let Some((card, light)) = ed.frame().tour else { wrong.push(format!("{name}, step {k}: no card")); continue };
        if light.is_none() && step.at != "-" { wrong.push(format!("{name}, step {k}: no light on {}", step.at)); }
        if card.x < 0.0 || card.y < aq_ui::aq_chrome::HEADER_H || card.right() > w || card.bottom() > h { wrong.push(format!("{name}, step {k}: the card goes out of the window")); }
        // A picture may be too large for a card beside it: then a third of it at most is hidden. A control never is.
        if let Some(l) = light {
            let o = l.intersect(&card);
            let hidden = if o.is_empty() { 0.0 } else { o.w * o.h / (l.w * l.h) };
            if hidden > if Some(l.w * l.h) > ed.frame().plot.map(|p| 0.9 * p.w * p.h) { 0.34 } else { 0.0 } { wrong.push(format!("{name}, step {k}: the card covers {hidden:.2} of {} ({:.0} by {:.0})", step.at, l.w, l.h)); }
        }
        wrong.extend(ed.render_issues().into_iter().map(|i| format!("{name}, step {k}: {i}")));
        if let Some(out) = out { save(&c, &out.join(format!("{}-{k}.png", slug_of(P::CLAP_ID)))); }
        if step.preset().is_some() { ed.click_target(&AqTarget::Tour(aq_ui::tour::Button::Load)); }
    }
    wrong
}

#[doc(hidden)]
pub fn repaints_fx<P: AqEffectPlugin>() -> Vec<String> {
    let binding = AqBinding::new(P::SPEC, AqPresetBank::from_entries(P::SPEC, P::PRESETS));
    drive_fx::<P>(&binding);
    compared(&slug_of(P::CLAP_ID), &binding)
}

#[doc(hidden)]
pub fn repaints_inst<P: AqInstrumentPlugin>() -> Vec<String> {
    let binding = AqBinding::new(P::SPEC, AqPresetBank::from_entries(P::SPEC, P::PRESETS));
    drive_inst::<P>(&binding);
    compared(&slug_of(P::CLAP_ID), &binding)
}

#[cfg(test)]
mod tests {
    /// The language is the same for all windows: who sets it and who compares pictures take turns.
    static TONGUE: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// One language after the other: it is the same for all windows.
    #[test]
    fn every_plug_in_has_a_tour_that_fits_its_window() {
        let _turn = TONGUE.lock();
        let mut wrong = Vec::new();
        for language in [1, 2, 3, 4, 5, 0] {
            aq_ui::tour::speak(language);
            let jobs = std::sync::Mutex::new(crate::registry::tours());
            wrong.extend(std::thread::scope(|s| {
                let hands: Vec<_> = (0..4).map(|_| s.spawn(|| { let mut all = Vec::new(); while let Some((_, job)) = { let j = jobs.lock().unwrap().pop(); j } { all.extend(job(None).into_iter().map(|w| format!("{w} ({language})"))); } all })).collect();
                hands.into_iter().flat_map(|h| h.join().unwrap()).collect::<Vec<String>>()
            }));
        }
        assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.iter().take(60).cloned().collect::<Vec<_>>().join("\n"));
    }

    /// What changes between two pictures is painted alone; the window must look as if it had been painted whole.
    #[test]
    fn a_window_painted_in_part_is_the_whole_picture() {
        let _turn = TONGUE.lock();
        crate::kit::scene::hold(true);
        let jobs = std::sync::Mutex::new(crate::registry::repaint_checks());
        let wrong: Vec<String> = std::thread::scope(|s| {
            let hands: Vec<_> = (0..4).map(|_| s.spawn(|| { let mut all = Vec::new(); while let Some(job) = { let j = jobs.lock().unwrap().pop(); j } { all.extend(job()); } all })).collect();
            hands.into_iter().flat_map(|h| h.join().unwrap()).collect()
        });
        crate::kit::scene::hold(false);
        assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.iter().take(40).cloned().collect::<Vec<_>>().join("\n"));
    }
}
