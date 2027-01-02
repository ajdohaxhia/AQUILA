// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! Frozen-API contract tests for the AQ Suite design system: chrome controls, presets, A/B compare, bypass drawing,
//! layout bounds at every size and scale, keyboard notes, real-signal telemetry, screenshots and the custom-draw hook.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use aq_ui::aq_chrome;
use aq_ui::demo::demos;
use aq_ui::lemon_small_fx::editor::{Btn, Extension as _, Mods};
use aq_ui::lemon_small_fx::view::{Hit as FxHit, Model, Target as FxTarget};
use aq_ui::{
    AqBinding, AqDimRule, AqEditor, AqPaint, AqPreset, AqPresetBank, AqSpec, AqTarget, Family, SizeClass, StepModel,
    Visualizer,
};
use aquila_synths::nih_plug::prelude::{Editor as NihEditor, GuiContext, ParamPtr, Params, PluginApi, PluginState};
use os_ui::{Canvas, Color, Rect};

// ---------------------------------------------------------------------------------------------------------------
// Helpers

fn paint(ed: &AqEditor, model: &dyn Model, scale: f32) -> Canvas {
    let (w, h) = ed.spec.size.dims();
    let mut c = Canvas::new((w as f32 * scale).round() as u32, (h as f32 * scale).round() as u32, scale).expect("canvas");
    ed.render_view(&mut c, model);
    c
}

fn paint_binding(ed: &AqEditor, b: &AqBinding, scale: f32) -> Canvas {
    let m = b.model();
    paint(ed, &m, scale)
}

/// Paints at `scale` and returns both the canvas and the parameter-menu hits (`Target`) the paint published.
fn paint_hits(ed: &AqEditor, b: &AqBinding, scale: f32) -> (Canvas, Vec<FxHit>) {
    let (w, h) = ed.spec.size.dims();
    let mut c = Canvas::new((w as f32 * scale).round() as u32, (h as f32 * scale).round() as u32, scale).expect("canvas");
    let m = b.model();
    let hits = ed.render_view(&mut c, &m);
    (c, hits)
}

fn rgb(c: &Canvas, x: u32, y: u32) -> (u8, u8, u8) {
    let p = c.pixmap.pixel(x, y).expect("pixel");
    (p.red(), p.green(), p.blue())
}

fn luma(c: &Canvas, x: u32, y: u32) -> u32 {
    let (r, g, b) = rgb(c, x, y);
    u32::from(r) + u32::from(g) + u32::from(b)
}

/// Sum of |luma difference| over a logical rect at `scale`.
fn region_diff(a: &Canvas, b: &Canvas, r: Rect, scale: f32) -> u64 {
    let x0 = (r.x * scale).floor().max(0.0) as u32;
    let y0 = (r.y * scale).floor().max(0.0) as u32;
    let x1 = ((r.right() * scale).ceil() as u32).min(a.pixmap.width()).min(b.pixmap.width());
    let y1 = ((r.bottom() * scale).ceil() as u32).min(a.pixmap.height()).min(b.pixmap.height());
    let mut sum = 0u64;
    for y in y0..y1 {
        for x in x0..x1 {
            sum += u64::from(luma(a, x, y).abs_diff(luma(b, x, y)));
        }
    }
    sum
}

/// Number of pixels in a logical rect whose luma differs between two renders.
fn region_changed_pixels(a: &Canvas, b: &Canvas, r: Rect, scale: f32) -> usize {
    let x0 = (r.x * scale).floor().max(0.0) as u32;
    let y0 = (r.y * scale).floor().max(0.0) as u32;
    let x1 = ((r.right() * scale).ceil() as u32).min(a.pixmap.width()).min(b.pixmap.width());
    let y1 = ((r.bottom() * scale).ceil() as u32).min(a.pixmap.height()).min(b.pixmap.height());
    let mut n = 0usize;
    for y in y0..y1 {
        for x in x0..x1 {
            if rgb(a, x, y) != rgb(b, x, y) { n += 1; }
        }
    }
    n
}

fn mean_luma(c: &Canvas, r: Rect, scale: f32, mask: impl Fn(f32, f32) -> bool) -> f64 {
    let x0 = (r.x * scale).floor().max(0.0) as i32;
    let y0 = (r.y * scale).floor().max(0.0) as i32;
    let x1 = ((r.right() * scale).ceil() as u32).min(c.pixmap.width()) as i32;
    let y1 = ((r.bottom() * scale).ceil() as u32).min(c.pixmap.height()) as i32;
    let (mut sum, mut n) = (0u64, 0u64);
    for y in y0..y1 {
        for x in x0..x1 {
            if mask(x as f32 / scale, y as f32 / scale) {
                sum += u64::from(luma(c, x as u32, y as u32));
                n += 1;
            }
        }
    }
    if n == 0 { 0.0 } else { sum as f64 / n as f64 }
}

#[derive(Default)]
struct FakeHost {
    sets: Mutex<Vec<f32>>,
    begins: AtomicUsize,
    ends: AtomicUsize,
    resizes: AtomicUsize,
}

impl FakeHost {
    fn take(&self) -> Vec<f32> { std::mem::take(&mut *self.sets.lock().unwrap()) }
}

impl GuiContext for FakeHost {
    fn plugin_api(&self) -> PluginApi { PluginApi::Clap }
    fn request_resize(&self) -> bool {
        self.resizes.fetch_add(1, Ordering::Relaxed);
        true
    }
    unsafe fn raw_begin_set_parameter(&self, _: ParamPtr) { self.begins.fetch_add(1, Ordering::Relaxed); }
    unsafe fn raw_set_parameter_normalized(&self, _: ParamPtr, normalized: f32) { self.sets.lock().unwrap().push(normalized); }
    unsafe fn raw_end_set_parameter(&self, _: ParamPtr) { self.ends.fetch_add(1, Ordering::Relaxed); }
    fn get_state(&self) -> PluginState {
        PluginState { version: String::new(), params: Default::default(), fields: Default::default() }
    }
    fn set_state(&self, _: PluginState) {}
}

const MODS: Mods = Mods { ctrl: false, shift: false, alt: false };

fn click(ed: &AqEditor, target: &AqTarget, host: Option<&Arc<dyn GuiContext>>) {
    let (x, y) = ed.hit_center(target).unwrap_or_else(|| panic!("no hit for {target:?}; frame hits: {:?}", ed.frame_hits().iter().map(|h| h.target.clone()).collect::<Vec<_>>()));
    let _ = ed.down(x, y, Btn::Left, MODS, false, host);
    let _ = ed.up(Btn::Left, host);
}

fn click_plain(ed: &AqEditor, target: &AqTarget) {
    assert!(ed.click_target(target), "click on {target:?} was not handled");
}

fn step_of(b: &AqBinding, id: &str) -> i32 {
    let k = b.spec.setting_index(id).unwrap();
    b.steps()[k]
}

fn norm_of_step(spec: &AqSpec, k: usize, step: i32) -> f32 {
    let (lo, hi) = spec.def.settings[k].range;
    ((step - lo) as f32 / (hi - lo) as f32).clamp(0.0, 1.0)
}

fn has_param(ed: &AqEditor, id: &str) -> bool {
    ed.frame_hits().iter().any(|h| match &h.target {
        AqTarget::Param(p) => p == id,
        AqTarget::ParamStep(p, _) => p == id,
        _ => false,
    })
}

fn instrument() -> AqBinding { aq_ui::demo::instrument::binding() }
fn standard() -> AqBinding { aq_ui::demo::standard::binding() }
fn flagship() -> AqBinding { aq_ui::demo::flagship::binding() }
fn compact() -> AqBinding { aq_ui::demo::compact::binding() }

// ---------------------------------------------------------------------------------------------------------------
// Specs, sizes and coverage

#[test]
fn demos_validate_and_cover_all_four_formats() {
    let all = demos();
    assert_eq!(all.len(), 4);
    let sizes: Vec<SizeClass> = all.iter().map(|d| d.spec.size).collect();
    assert_eq!(sizes, vec![SizeClass::Compact, SizeClass::Standard, SizeClass::Flagship, SizeClass::Instrument]);
    let dims: Vec<(u32, u32)> = all.iter().map(|d| d.spec.size.dims()).collect();
    assert_eq!(dims, vec![(540, 360), (680, 440), (860, 520), (920, 580)]);
    let families: Vec<Family> = all.iter().map(|d| d.spec.family).collect();
    assert_eq!(families, vec![Family::Modulation, Family::Color, Family::Eq, Family::Piano]);
    for d in &all {
        d.spec.validate().unwrap_or_else(|e| panic!("{}: {e:?}", d.spec.name));
        assert!(d.spec.name.starts_with("AQ "));
        assert_eq!(d.spec.def.name, d.spec.name);
        assert_eq!(d.spec.params.len(), d.spec.def.settings.len());
        assert_ne!(d.spec.effective_visualizer(), Visualizer::None, "{}: every plugin must show a real visualiser", d.spec.name);
        // Every parameter is reachable: controls of some tab, a macro, a diagnostic, HQ or power.
        let mut shown: BTreeSet<&str> = BTreeSet::new();
        for (i, _) in d.spec.tabs.iter().enumerate().chain(std::iter::once((0, &aq_ui::AqTab::new("", &[]))).take(usize::from(d.spec.tabs.is_empty()))) {
            for id in d.spec.controls_of(i) { assert!(shown.insert(id), "{}: `{id}` shown twice", d.spec.name); }
        }
        for id in d.spec.macros.iter().chain(d.spec.diagnostics.iter()) { assert!(shown.insert(id)); }
        for p in d.spec.params { if d.spec.is_diagnostic(p.id) { shown.insert(p.id); } }
        if let Some(id) = d.spec.hq_param { assert!(shown.insert(id)); }
        if let Some(id) = d.spec.power_param { assert!(shown.insert(id)); }
        for p in d.spec.params {
            assert!(shown.contains(p.id), "{}: parameter `{}` is not reachable in the UI", d.spec.name, p.id);
        }
        // Preset minimums of the AQ brief: 8 for FX, 20 for instruments.
        let n = d.binding.editor.presets().len();
        if d.spec.keyboard { assert!(n >= 20, "{}: only {n} presets", d.spec.name); } else { assert!(n >= 8, "{}: only {n} presets", d.spec.name); }
        assert!(d.spec.family.accent() != Color::rgb(0) && d.spec.family.accent() != d.spec.family.secondary());
    }
    // Family accents follow the brief's table.
    assert_eq!(Family::Eq.accent(), Color::rgb(0x4ea8ff));
    assert_eq!(Family::Eq.secondary(), Color::rgb(0x5ad2ff));
    assert_eq!(Family::Dynamics.accent(), Color::rgb(0x3ecf8e));
    assert_eq!(Family::Dynamics.secondary(), Color::rgb(0xf27d8b));
    assert_eq!(Family::Color.accent(), Color::rgb(0xf0a35a));
    assert_eq!(Family::Space.accent(), Color::rgb(0x9d8cff));
    assert_eq!(Family::Modulation.accent(), Color::rgb(0xee7bc1));
    assert_eq!(Family::Stereo.accent(), Color::rgb(0x6aa8ff));
    assert_eq!(Family::Piano.accent(), Color::rgb(0x7fb2f0));
    assert_eq!(Family::Mello.accent(), Color::rgb(0xe8c484));
    assert_eq!(Family::Mello.secondary(), Color::rgb(0x7bbf9c));
    assert_eq!(Family::from_catalog("Space"), Some(Family::Space));
    assert!(Family::Dynamics.deep());
    assert!(!Family::Color.deep());
}

#[test]
fn spec_validation_catches_broken_declarations() {
    let mut s = aq_ui::demo::compact::AQ;
    assert!(s.validate().is_ok());
    s.power_param = Some("nope");
    assert!(s.validate().is_err());
    let mut s = aq_ui::demo::compact::AQ;
    s.macros = &["rate", "rate"];
    assert!(s.validate().is_err());
    let mut s = aq_ui::demo::compact::AQ;
    let mut l = s.layout;
    l.key_range = (61, 40);
    s.layout = l;
    // compact has no keyboard, so a bad range is ignored; the instrument validates it.
    assert!(s.validate().is_ok());
    let mut i = aq_ui::demo::instrument::AQ;
    assert!(i.validate().is_ok());
    let mut l = i.layout;
    l.key_range = (61, 40);
    i.layout = l;
    assert!(i.validate().is_err());
}

// ---------------------------------------------------------------------------------------------------------------
// Layout bounds and no overlap / no clipping at 1x, 1.25x, 1.5x, 2x

#[test]
fn layout_hit_regions_are_in_bounds_without_overlap_for_all_sizes_and_scales() {
    for d in demos() {
        d.binding.editor.apply_preset(0);
        let (w, h) = d.spec.size.dims();
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            let _ = paint_binding(&d.binding.editor, &d.binding, scale);
            let issues = d.binding.editor.render_issues();
            assert!(issues.is_empty(), "{} @ {scale}x: {issues:?}", d.spec.name);
            let hits = d.binding.editor.frame_hits();
            assert!(hits.len() > 8, "{}: too few hits", d.spec.name);
            for hit in &hits {
                let r = hit.r;
                assert!(r.x >= -0.01 && r.y >= -0.01 && r.right() <= w as f32 + 0.01 && r.bottom() <= h as f32 + 0.01, "{} @ {scale}x: {:?} outside {w}x{h}: {:?}", d.spec.name, hit.target, r);
                assert!(r.w > 0.0 && r.h > 0.0, "{}: empty hit {:?}", d.spec.name, hit.target);
            }
            // Non-overlap of all controls (keyboard keys intentionally overlap whites/blacks, so keys are checked apart).
            let solid: Vec<_> = hits.iter().filter(|h| !matches!(h.target, AqTarget::Key(_))).collect();
            for (i, a) in solid.iter().enumerate() {
                for b in &solid[i + 1..] {
                    let overlap_w = a.r.right().min(b.r.right()) - a.r.x.max(b.r.x);
                    let overlap_h = a.r.bottom().min(b.r.bottom()) - a.r.y.max(b.r.y);
                    assert!(overlap_w <= 0.75 || overlap_h <= 0.75, "{} @ {scale}x: {:?} {:?} overlaps {:?} {:?}", d.spec.name, a.target, a.r, b.target, b.r);
                }
            }
            // Header controls live inside the 44 px bar.
            for t in [AqTarget::Power, AqTarget::PresetPrev, AqTarget::PresetNext, AqTarget::PresetOpen, AqTarget::AbA, AqTarget::AbB, AqTarget::AbCopy] {
                let r = hits.iter().find(|h| h.target == t).unwrap_or_else(|| panic!("{}: no {t:?}", d.spec.name)).r;
                assert!(r.y >= 0.0 && r.bottom() <= 44.0 + 0.01, "{}: {t:?} {:?} outside header", d.spec.name, r);
            }
            // Scale is a three-way segmented control on roomy widths and one cycling pill on compact.
            let scale_hits = hits.iter().filter(|h| matches!(h.target, AqTarget::Scale(_) | AqTarget::ScaleCycle)).count();
            if w < 620 { assert_eq!(scale_hits, 1, "{}", d.spec.name); } else { assert_eq!(scale_hits, 3, "{}", d.spec.name); }
            // The preset menu is centred (within a few px of the window centre when it fits between the other controls).
            let menu = hits.iter().find(|h| h.target == AqTarget::PresetOpen).unwrap().r;
            assert!((menu.cx() - w as f32 * 0.5).abs() <= 36.0, "{}: preset menu centre {} vs window centre {}", d.spec.name, menu.cx(), w as f32 * 0.5);
            // The plot, when there is one, sits inside the body.
            if let Some(plot) = d.binding.editor.frame().plot {
                assert!(plot.x >= 20.0 && plot.y >= 44.0 && plot.right() <= w as f32 - 20.0 && plot.bottom() <= h as f32 - 20.0, "{}: plot {:?}", d.spec.name, plot);
            }
        }
    }
}

#[test]
fn instrument_keyboard_and_tabs_layout_holds_at_every_scale() {
    let b = instrument();
    let ed = &b.editor;
    ed.apply_preset(0);
    for tab in 0..3 {
        let _ = ed.click_target(&AqTarget::Tab(tab));
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            let _ = paint_binding(ed, &b, scale);
            assert!(ed.render_issues().is_empty(), "tab {tab} @ {scale}x: {:?}", ed.render_issues());
            let hits = ed.frame_hits();
            assert!(hits.iter().any(|h| matches!(h.target, AqTarget::Key(_))), "keyboard missing on tab {tab}");
            let keys: Vec<_> = hits.iter().filter(|h| matches!(h.target, AqTarget::Key(_))).collect();
            assert_eq!(keys.len(), 49, "keyboard 36..=84 must draw exactly 49 semitone keys, got {}", keys.len());
            for k in &keys {
                let AqTarget::Key(note) = k.target else { unreachable!() };
                assert!((36..=84).contains(&note), "key {note} outside 36..=84");
                assert!(k.r.x >= 20.0 && k.r.y >= 44.0 && k.r.right() <= 900.0 + 0.01 && k.r.bottom() <= 580.0, "key {:?} outside", k.target);
            }
            let c2 = keys.iter().find(|k| k.target == AqTarget::Key(36)).expect("C2 key").r;
            assert!(c2.w > 25.0, "white keys must be ~29 px wide at 1x (36..84), got {}", c2.w);
        }
    }
    // Collapsing the keyboard gives the controls the extra height.
    ed.click_target(&AqTarget::Tab(0));
    let _ = paint_binding(ed, &b, 1.0);
    let open_plot = ed.frame().plot;
    click_plain(ed, &AqTarget::KeyboardToggle);
    assert!(!ed.keyboard_open());
    let _ = paint_binding(ed, &b, 1.0);
    assert!(!ed.frame_hits().iter().any(|h| matches!(h.target, AqTarget::Key(_))), "keys still drawn when collapsed");
    assert!(ed.render_issues().is_empty(), "{:?}", ed.render_issues());
    let closed_plot = ed.frame().plot;
    assert!(open_plot.is_some() && closed_plot.is_some());
    assert!(closed_plot.unwrap().h > open_plot.unwrap().h, "collapsing the keyboard did not free vertical room");
    click_plain(ed, &AqTarget::KeyboardToggle);
    assert!(ed.keyboard_open());
}

// ---------------------------------------------------------------------------------------------------------------
// Chrome controls

#[test]
fn every_chrome_control_changes_expected_state_or_parameters() {
    let b = standard();
    let ed = &b.editor;
    let host: Arc<FakeHost> = Arc::new(FakeHost::default());
    let dynhost: Arc<dyn GuiContext> = host.clone();
    ed.apply_preset(0);
    let _ = paint_binding(ed, &b, 1.0);

    // Power / bypass: real parameter step, host write, and audible live value.
    let bypass_idx = b.spec.param_index("bypass").unwrap();
    assert_eq!(b.steps()[bypass_idx], 0);
    click(ed, &AqTarget::Power, Some(&dynhost));
    assert!(ed.is_bypassed());
    assert_eq!(b.steps()[bypass_idx], 1, "bypass step did not change");
    assert_eq!(host.begins.load(Ordering::Relaxed), host.ends.load(Ordering::Relaxed));
    assert!(host.take().len() >= 1, "power did not write the host parameter");
    assert!(!ed.is_dirty(), "bypass must not mark the preset modified");
    click(ed, &AqTarget::Power, Some(&dynhost));
    assert!(!ed.is_bypassed());
    assert_eq!(b.steps()[bypass_idx], 0);

    // HQ / oversampling with three steps (1×/2×/4×): every value is reachable, the header shows the current one and
    // the pill widens to make room for it.
    let hq_idx = b.spec.param_index("hq").unwrap();
    assert_eq!(b.steps()[hq_idx], 0);
    let _ = paint_binding(ed, &b, 1.0);
    let hq_pill = ed.frame_hits().iter().find(|h| h.target == AqTarget::Hq).expect("HQ button").r;
    assert!(hq_pill.w >= 38.0, "three-step HQ must show its value and widen the pill, got {:.1}px", hq_pill.w);
    let hq_1x = paint_binding(ed, &b, 1.0);
    click(ed, &AqTarget::Hq, Some(&dynhost));
    assert_eq!(b.steps()[hq_idx], 1, "HQ should step 1× -> 2×");
    assert!(ed.is_dirty(), "HQ is a real setting: the preset becomes modified");
    let _ = paint_binding(ed, &b, 1.0);
    let hq_2x = paint_binding(ed, &b, 1.0);
    assert!(region_changed_pixels(&hq_1x, &hq_2x, hq_pill, 1.0) > 10, "HQ label did not show the new value (1× -> 2×)");
    click(ed, &AqTarget::Hq, Some(&dynhost));
    assert_eq!(b.steps()[hq_idx], 2, "HQ should step 2× -> 4×");
    let _ = paint_binding(ed, &b, 1.0);
    let hq_4x = paint_binding(ed, &b, 1.0);
    assert!(region_changed_pixels(&hq_2x, &hq_4x, hq_pill, 1.0) > 10, "HQ label did not show the new value (2× -> 4×)");
    click(ed, &AqTarget::Hq, Some(&dynhost));
    assert_eq!(b.steps()[hq_idx], 0, "HQ should wrap 4× -> 1×");
    // A two-state HQ (flagship Off/On) still toggles and keeps the compact "HQ" pill.
    let fb = flagship();
    let fed = &fb.editor;
    let _ = paint_binding(fed, &fb, 1.0);
    let fhq = fed.frame_hits().iter().find(|h| h.target == AqTarget::Hq).expect("flagship HQ button").r;
    assert_eq!(fhq.w, 32.0, "two-state HQ keeps the compact pill");
    let fhq_idx = fb.spec.param_index("hq").unwrap();
    let fhq_before = fb.steps()[fhq_idx];
    click(fed, &AqTarget::Hq, Some(&dynhost));
    assert_eq!(fb.steps()[fhq_idx], if fhq_before == 0 { 1 } else { 0 }, "two-state HQ must toggle");
    let _ = paint_binding(fed, &fb, 1.0);
    click(fed, &AqTarget::Hq, Some(&dynhost));
    assert_eq!(fb.steps()[fhq_idx], fhq_before, "two-state HQ must toggle back");

    // Scale: segmented buttons on standard width, Shared::ui_scale + FxEditor::size follow.
    ed.apply_preset(0);
    let _ = paint_binding(ed, &b, 1.0);
    assert_eq!(ed.zoom(), 1.0);
    assert_eq!(b.editor_box().size(), (680, 440));
    click(ed, &AqTarget::Scale(1), Some(&dynhost));
    assert_eq!(ed.zoom(), 1.25);
    assert_eq!(b.shared.ui_scale(), 1.25);
    assert_eq!(b.editor_box().size(), (850, 550));
    assert!(host.resizes.load(Ordering::Relaxed) >= 1, "host was not asked to resize");
    let _ = paint_binding(ed, &b, 1.0);
    click(ed, &AqTarget::Scale(2), Some(&dynhost));
    assert_eq!(ed.zoom(), 1.5);
    assert_eq!(b.shared.ui_scale(), 1.5);
    let _ = paint_binding(ed, &b, 1.0);
    click(ed, &AqTarget::Scale(0), Some(&dynhost));
    assert_eq!(ed.zoom(), 1.0);
    assert_eq!(b.shared.ui_scale(), 1.0);
    assert_eq!(b.editor_box().size(), (680, 440));

    // Compact width cycles the scale through one pill.
    let cb = compact();
    let ced = &cb.editor;
    ced.apply_preset(0);
    let _ = paint_binding(ced, &cb, 1.0);
    assert!(ced.frame_hits().iter().any(|h| h.target == AqTarget::ScaleCycle));
    click_plain(ced, &AqTarget::ScaleCycle);
    assert_eq!(ced.zoom(), 1.25);
    assert_eq!(cb.shared.ui_scale(), 1.25);
    let _ = paint_binding(ced, &cb, 1.0);
    click_plain(ced, &AqTarget::ScaleCycle);
    assert_eq!(ced.zoom(), 1.5);
    let _ = paint_binding(ced, &cb, 1.0);
    click_plain(ced, &AqTarget::ScaleCycle);
    assert_eq!(ced.zoom(), 1.0);
    assert_eq!(cb.shared.ui_scale(), 1.0);
}

#[test]
fn knobs_reset_drag_fine_wheel_and_right_click_menu_fallback() {
    let b = standard();
    let ed = &b.editor;
    let host: Arc<FakeHost> = Arc::new(FakeHost::default());
    let dynhost: Arc<dyn GuiContext> = host.clone();
    ed.apply_preset(0);
    let _ = paint_binding(ed, &b, 1.0);
    let drive = AqTarget::Param("drive".into());
    // Preset 0 ("Warm Tape") sets Drive to 12 % on a 0..100 range; the parameter default is 20 %.
    assert_eq!(step_of(&b, "drive"), 12);
    assert!(ed.drag_target(&drive, 40.0, false), "drag failed");
    let after = step_of(&b, "drive");
    assert!((after - 32).abs() <= 1, "200 px = full range: +40 px from 12 should be ~32, got {after}");
    assert!(ed.is_dirty());
    // Fine drag: 40 px at quarter speed = +5.
    ed.apply_preset(0);
    let _ = paint_binding(ed, &b, 1.0);
    let _ = ed.down(ed.hit_center(&drive).unwrap().0, ed.hit_center(&drive).unwrap().1, Btn::Left, MODS, false, Some(&dynhost));
    let _ = ed.drag_delta(0.0, -40.0, Mods { ctrl: false, shift: true, alt: false });
    let _ = ed.up(Btn::Left, Some(&dynhost));
    let fine = step_of(&b, "drive");
    assert!((fine - 17).abs() <= 1, "shift fine drag should move 12 -> ~17, got {fine}");
    // Ctrl is fine too (the existing editor convention).
    ed.apply_preset(0);
    let _ = paint_binding(ed, &b, 1.0);
    let _ = ed.down(ed.hit_center(&drive).unwrap().0, ed.hit_center(&drive).unwrap().1, Btn::Left, MODS, false, Some(&dynhost));
    let _ = ed.drag_delta(0.0, -40.0, Mods { ctrl: true, shift: false, alt: false });
    let _ = ed.up(Btn::Left, Some(&dynhost));
    let ctrl = step_of(&b, "drive");
    assert!((ctrl - 17).abs() <= 1, "ctrl fine drag should move 12 -> ~17, got {ctrl}");
    // The host saw begin/set/end for the gestures.
    assert!(host.begins.load(Ordering::Relaxed) >= 2 && host.begins.load(Ordering::Relaxed) == host.ends.load(Ordering::Relaxed));
    // Wheel.
    ed.apply_preset(0);
    let _ = paint_binding(ed, &b, 1.0);
    for _ in 0..3 { assert!(ed.wheel_target(&drive, 1.0)); }
    assert!((step_of(&b, "drive") - 15).abs() <= 1, "wheel +3 should move 12 -> 15, got {}", step_of(&b, "drive"));
    assert!(ed.wheel_target(&drive, -1.0));
    assert!((step_of(&b, "drive") - 14).abs() <= 1);
    // Double-click reset to the default step.
    let _ = paint_binding(ed, &b, 1.0);
    assert!(ed.double_click_target(&drive));
    assert_eq!(step_of(&b, "drive"), 20, "double-click did not reset to the parameter's start value");
    // Right click on a knob is left to the generic parameter menu (returns false and changes nothing).
    let (x, y) = ed.hit_center(&drive).unwrap();
    let before = step_of(&b, "drive");
    assert!(!ed.down(x, y, Btn::Right, MODS, false, Some(&dynhost)));
    assert_eq!(step_of(&b, "drive"), before);
}

#[test]
fn choices_switches_diagnostics_and_menus_edit_real_params() {
    // Standard: Character is a 5-option compact menu, Delta is a diagnostic pill.
    let b = standard();
    let ed = &b.editor;
    ed.apply_preset(0);
    let _ = paint_binding(ed, &b, 1.0);
    let char_idx = b.spec.param_index("character").unwrap();
    assert_eq!(b.steps()[char_idx], 1, "preset 0 uses the Tape character");
    click_plain(ed, &AqTarget::ChoiceOpen("character".into()));
    let _ = paint_binding(ed, &b, 1.0);
    let row = ed.frame_hits().into_iter().find(|h| h.target == AqTarget::ChoiceRow { param: "character".into(), value: 3 }).expect("choice row");
    assert!(row.r.w > 60.0 && row.r.h > 10.0);
    click_plain(ed, &AqTarget::ChoiceRow { param: "character".into(), value: 3 });
    assert_eq!(b.steps()[char_idx], 3);
    let _ = paint_binding(ed, &b, 1.0);
    assert!(ed.is_dirty());
    // No choice popup rows remain after the pick.
    assert!(!ed.frame_hits().iter().any(|h| matches!(h.target, AqTarget::ChoiceRow { .. })), "choice popup did not close");

    // Diagnostic pill: delta is a global diagnostic, shown in the visualiser top bar and always reachable.
    let delta_idx = b.spec.param_index("delta").unwrap();
    assert_eq!(b.steps()[delta_idx], 0);
    let _ = paint_binding(ed, &b, 1.0);
    click_plain(ed, &AqTarget::Diagnostic("delta".into()));
    assert_eq!(b.steps()[delta_idx], 1, "diagnostic pill did not toggle its parameter");
    let _ = paint_binding(ed, &b, 1.0);
    click_plain(ed, &AqTarget::Diagnostic("delta".into()));
    assert_eq!(b.steps()[delta_idx], 0);

    // Compact: Shape is a 4-segment pill, Mode a 2-segment pill, Sync a switch.
    let cb = compact();
    let ced = &cb.editor;
    ced.apply_preset(0);
    let _ = paint_binding(ced, &cb, 1.0);
    click_plain(ced, &AqTarget::ParamStep("shape".into(), 2));
    assert_eq!(step_of(&cb, "shape"), 2, "segmented choice did not set the step");
    let _ = paint_binding(ced, &cb, 1.0);
    click_plain(ced, &AqTarget::ParamStep("mode".into(), 1));
    assert_eq!(step_of(&cb, "mode"), 1, "2-option choice (Mode) did not set the step");
    let _ = paint_binding(ced, &cb, 1.0);
    click_plain(ced, &AqTarget::ParamStep("sync".into(), 1));
    assert_eq!(step_of(&cb, "sync"), 1, "switch did not toggle");
    let _ = paint_binding(ced, &cb, 1.0);
    click_plain(ced, &AqTarget::ParamStep("sync".into(), 0));
    assert_eq!(step_of(&cb, "sync"), 0);
    // Wheel over a choice cycles it.
    let _ = paint_binding(ced, &cb, 1.0);
    let shape_at = |ed: &AqEditor, t: &AqTarget| ed.frame_hits().into_iter().find(|h| &h.target == t).map(|h| (h.r.cx(), h.r.cy()));
    let (sx, sy) = shape_at(ced, &AqTarget::ParamStep("shape".into(), 2)).unwrap();
    assert!(ced.wheel(sx, sy, 1.0));
    assert_eq!(step_of(&cb, "shape"), 3, "wheel over a choice should advance it by one option");
}

#[test]
fn tabs_and_macros_show_the_right_controls() {
    let b = instrument();
    let ed = &b.editor;
    ed.apply_preset(0);
    let _ = paint_binding(ed, &b, 1.0);
    assert_eq!(ed.tab(), 0);
    for id in ["hammer", "felt", "lid", "strings", "resonance", "pedal", "velocity", "stretch", "room", "damper", "noise", "output"] {
        assert!(has_param(ed, id), "Edit tab misses {id}");
    }
    for id in b.spec.macros {
        assert!(ed.frame_hits().iter().any(|h| h.target == AqTarget::Param((*id).into())), "Easy View misses macro {id}");
    }
    assert!(!ed.frame_hits().iter().any(|h| h.target == AqTarget::Param("mod_wheel".into())), "Mod params visible on Edit");
    // Switch to Mod.
    click_plain(ed, &AqTarget::Tab(1));
    assert_eq!(ed.tab(), 1);
    let _ = paint_binding(ed, &b, 1.0);
    assert!(ed.frame_hits().iter().any(|h| h.target == AqTarget::Param("mod_wheel".into())));
    assert!(ed.frame_hits().iter().any(|h| h.target == AqTarget::Param("lfo_rate".into())));
    assert!(!ed.frame_hits().iter().any(|h| h.target == AqTarget::Param("hammer".into())));
    // Switch to FX.
    click_plain(ed, &AqTarget::Tab(2));
    assert_eq!(ed.tab(), 2);
    let _ = paint_binding(ed, &b, 1.0);
    assert!(ed.frame_hits().iter().any(|h| h.target == AqTarget::Param("reverb".into())));
    assert!(!ed.frame_hits().iter().any(|h| h.target == AqTarget::Param("mod_wheel".into())));
    // A macro knob edits the real parameter, like any other knob.
    click_plain(ed, &AqTarget::Tab(0));
    let _ = paint_binding(ed, &b, 1.0);
    let tone = AqTarget::Param("tone".into());
    ed.drag_target(&tone, 50.0, false);
    assert!(step_of(&b, "tone") > 0, "macro drag did not change the tone parameter");
}

// ---------------------------------------------------------------------------------------------------------------
// Presets

#[test]
fn preset_apply_resets_all_parameters_and_reads_back() {
    let b = standard();
    let ed = &b.editor;
    let host: Arc<FakeHost> = Arc::new(FakeHost::default());
    let dynhost: Arc<dyn GuiContext> = host.clone();
    ed.apply_preset(0);
    let _ = paint_binding(ed, &b, 1.0);
    assert_eq!(ed.preset_index(), 0);
    assert_eq!(ed.preset_name().as_deref(), Some("Warm Tape"));
    assert!(!ed.is_dirty());
    // Change several things: bypass, HQ, a knob, a menu, a diagnostic.
    click(ed, &AqTarget::Power, Some(&dynhost));
    click(ed, &AqTarget::Hq, Some(&dynhost));
    ed.drag_target(&AqTarget::Param("drive".into()), 80.0, false);
    ed.wheel_target(&AqTarget::Param("output".into()), 4.0);
    let _ = paint_binding(ed, &b, 1.0);
    assert!(ed.is_dirty());
    assert!(ed.is_bypassed());
    host.take();

    // Apply preset 1 ("Valve Glow") through the real click path: every setting must be reset to the preset's values,
    // including bypass and oversampling.
    let next = AqPreset::from_changes(&b.spec, "Valve Glow", &[("drive", "22"), ("character", "Valve"), ("bias", "62"), ("warmth", "75")]);
    for (i, p) in b.editor.presets().iter().enumerate() {
        if p.name == "Valve Glow" {
            assert_eq!(i, 1);
            assert_eq!(&p.steps, &next.steps);
        }
    }
    let _ = paint_binding(ed, &b, 1.0);
    let first_row = ed.frame_hits().into_iter().find(|h| h.target == AqTarget::PresetRow(0));
    assert!(first_row.is_none(), "popup must be closed before opening it");
    click_plain(ed, &AqTarget::PresetNext);
    assert_eq!(ed.preset_index(), 1);
    assert_eq!(b.steps(), next.steps, "preset apply did not reset every parameter");
    assert_eq!(step_of(&b, "bypass"), 0, "bypass was not reset by the preset");
    assert_eq!(step_of(&b, "hq"), 0, "hq was not reset by the preset");
    assert!(!ed.is_dirty(), "dirty flag not cleared by preset apply");
    assert!(!ed.is_bypassed());
    // Host received one begin/set/end per parameter, with the exact normalised steps.
    let sets = host.take();
    assert_eq!(sets.len(), b.spec.params.len(), "host did not receive all {n} parameter updates", n = b.spec.params.len());
    for (k, got) in sets.iter().enumerate() {
        let want = norm_of_step(&b.spec, k, next.steps[k]);
        assert!((got - want).abs() < 1e-5, "param {}: host got {got}, want {want}", b.spec.params[k].id);
    }
    assert_eq!(host.begins.load(Ordering::Relaxed), host.ends.load(Ordering::Relaxed));
    // Read-back through the live model and the formatted text.
    let m = b.model();
    for (k, p) in b.spec.params.iter().enumerate() {
        assert_eq!(m.plain(p.id).round() as i32, next.steps[k], "model read-back of {}", p.id);
        assert_eq!(m.text(p.id), (b.spec.def.text)(k, next.steps[k]));
    }
    // Changing the preset while audio would play changes the live steps at once (even without a host echo).
    ed.apply_preset(2);
    assert_eq!(b.steps(), b.editor.presets().get(2).unwrap().steps);
    assert_eq!(ed.preset_name().as_deref(), Some("Console Push"));
    // Cycling: next then previous, and wrap-around.
    let n = b.editor.presets().len();
    let _ = paint_binding(ed, &b, 1.0);
    click_plain(ed, &AqTarget::PresetPrev);
    assert_eq!(ed.preset_index(), 1);
    let _ = paint_binding(ed, &b, 1.0);
    click_plain(ed, &AqTarget::PresetPrev);
    assert_eq!(ed.preset_index(), 0);
    let _ = paint_binding(ed, &b, 1.0);
    click_plain(ed, &AqTarget::PresetPrev);
    assert_eq!(ed.preset_index(), n - 1, "previous on the first preset must wrap to the last");
    assert_eq!(b.steps(), b.editor.presets().get(n - 1).unwrap().steps);
    let _ = paint_binding(ed, &b, 1.0);
    click_plain(ed, &AqTarget::PresetNext);
    assert_eq!(ed.preset_index(), 0, "next on the last preset must wrap to the first");
}

#[test]
fn preset_popup_lists_scrolls_and_applies_rows() {
    let b = instrument();
    let ed = &b.editor;
    ed.apply_preset(0);
    let _ = paint_binding(ed, &b, 1.0);
    assert!(b.editor.presets().len() >= 20);
    click_plain(ed, &AqTarget::PresetOpen);
    let _ = paint_binding(ed, &b, 1.0);
    let hits = ed.frame_hits();
    let rows: Vec<_> = hits.iter().filter(|h| matches!(h.target, AqTarget::PresetRow(_))).collect();
    assert!(rows.len() >= 8 && rows.len() < b.editor.presets().len(), "popup should show a scrollable window of rows, got {}", rows.len());
    // Rows do not overlap and stay inside the card.
    let card = ed.frame().popup_card.expect("popup card");
    for r in &rows { assert!(r.r.x >= card.x && r.r.y >= card.y && r.r.right() <= card.right() + 0.5 && r.r.bottom() <= card.bottom() + 0.5, "row {:?} outside popup {:?}", r.r, card); }
    assert!(hits.iter().any(|h| h.target == AqTarget::PopupClose));
    // Wheel scrolls the list; the visible rows change.
    let (wx, wy) = (rows[0].r.cx(), rows[0].r.cy());
    assert!(ed.wheel(wx, wy, -12.0));
    let _ = paint_binding(ed, &b, 1.0);
    let rows2: Vec<_> = ed.frame_hits().into_iter().filter(|h| matches!(h.target, AqTarget::PresetRow(_))).collect();
    assert_ne!(rows[0].target, rows2[0].target, "wheel did not scroll the preset popup");
    // Click a visible row: it becomes the current preset and the popup closes.
    let pick = rows2[3].clone();
    let Some(AqTarget::PresetRow(index)) = Some(pick.target.clone()) else { panic!("not a row") };
    let _ = paint_binding(ed, &b, 1.0);
    click_plain(ed, &AqTarget::PresetRow(index));
    assert_eq!(ed.preset_index(), index);
    assert_eq!(b.steps(), b.editor.presets().get(index).unwrap().steps);
    assert!(!ed.is_dirty());
    let _ = paint_binding(ed, &b, 1.0);
    assert!(!ed.frame_hits().iter().any(|h| matches!(h.target, AqTarget::PresetRow(_))), "popup stayed open after picking a row");
    // Clicking outside closes; clicking the preset pill toggles closed; Escape-equivalent (right click) closes.
    click_plain(ed, &AqTarget::PresetOpen);
    let _ = paint_binding(ed, &b, 1.0);
    assert!(ed.frame_hits().iter().any(|h| matches!(h.target, AqTarget::PresetRow(_))));
    ed.click_at(10.0, 300.0);
    let _ = paint_binding(ed, &b, 1.0);
    assert!(!ed.frame_hits().iter().any(|h| matches!(h.target, AqTarget::PresetRow(_))), "outside click did not close the popup");
    click_plain(ed, &AqTarget::PresetOpen);
    let _ = paint_binding(ed, &b, 1.0);
    click_plain(ed, &AqTarget::PresetOpen);
    let _ = paint_binding(ed, &b, 1.0);
    assert!(!ed.frame_hits().iter().any(|h| matches!(h.target, AqTarget::PresetRow(_))), "preset pill did not toggle the popup closed");
}

#[test]
fn host_parameter_edits_mark_dirty_and_can_be_cleared() {
    let b = standard();
    let ed = &b.editor;
    ed.apply_preset(0);
    let _ = paint_binding(ed, &b, 1.0);
    assert!(!ed.is_dirty());
    // A host/automation edit moves the live parameter step; the next paint notices it.
    ed.mark_dirty();
    assert!(ed.is_dirty());
    let _ = paint_binding(ed, &b, 1.0);
    assert!(ed.is_dirty(), "explicit mark_dirty must survive the next paint");
    ed.set_dirty(false);
    assert!(!ed.is_dirty());
    let _ = paint_binding(ed, &b, 1.0);
    assert!(!ed.is_dirty());
    // A real parameter change (through the editor) is caught automatically.
    ed.wheel_target(&AqTarget::Param("drive".into()), 2.0);
    assert!(ed.is_dirty());
    ed.set_dirty(false);
    let _ = paint_binding(ed, &b, 1.0);
    assert!(!ed.is_dirty(), "set_dirty(false) makes the current values the clean baseline");
}

// ---------------------------------------------------------------------------------------------------------------
// A / B compare

#[test]
fn ab_compare_snapshots_and_copy_use_real_parameter_steps() {
    let b = standard();
    let ed = &b.editor;
    let host: Arc<FakeHost> = Arc::new(FakeHost::default());
    let dynhost: Arc<dyn GuiContext> = host.clone();
    ed.apply_preset(0);
    let state0 = b.steps();
    let _ = paint_binding(ed, &b, 1.0);
    assert_eq!(ed.active_slot(), 0);
    // Edit in A: drive 12 -> 24 (12 wheel notches).
    for _ in 0..12 { ed.wheel_target(&AqTarget::Param("drive".into()), 1.0); }
    let edited = b.steps();
    let drive_idx = b.spec.param_index("drive").unwrap();
    assert!((edited[drive_idx] - (state0[drive_idx] + 12)).abs() <= 1, "drive went {} -> {}", state0[drive_idx], edited[drive_idx]);
    assert_ne!(edited, state0);
    assert!(ed.is_dirty());
    host.take();
    // Switch to B: the stored B snapshot (the preset's steps) is applied to all real parameters.
    let _ = paint_binding(ed, &b, 1.0);
    click(ed, &AqTarget::AbB, Some(&dynhost));
    assert_eq!(ed.active_slot(), 1);
    assert_eq!(b.steps(), state0, "switching to B did not restore B's parameter snapshot");
    assert!(!ed.is_dirty(), "B snapshot equals the preset, so it is clean");
    assert!(host.take().len() == b.spec.params.len(), "switching slots must write every real parameter to the host");
    // Back to A: the edit is restored.
    let _ = paint_binding(ed, &b, 1.0);
    click(ed, &AqTarget::AbA, Some(&dynhost));
    assert_eq!(ed.active_slot(), 0);
    assert_eq!(b.steps(), edited, "switching back to A lost its edit");
    // A -> B copies A's steps into B and selects B; B now holds the edited steps.
    let _ = paint_binding(ed, &b, 1.0);
    click(ed, &AqTarget::AbCopy, Some(&dynhost));
    assert_eq!(ed.active_slot(), 1);
    assert_eq!(b.steps(), edited, "A->B did not copy A's snapshot into B");
    // Edit B further, then check A and B are independent snapshots.
    ed.wheel_target(&AqTarget::Param("drive".into()), 5.0);
    let edited_b = b.steps();
    assert_ne!(edited_b, edited);
    let _ = paint_binding(ed, &b, 1.0);
    click(ed, &AqTarget::AbA, Some(&dynhost));
    assert_eq!(b.steps(), edited, "A snapshot changed when B was edited");
    let _ = paint_binding(ed, &b, 1.0);
    click(ed, &AqTarget::AbB, Some(&dynhost));
    assert_eq!(b.steps(), edited_b, "B snapshot was not kept");
    // A->B while B is active copies the stored A snapshot (not the current B).
    let _ = paint_binding(ed, &b, 1.0);
    click(ed, &AqTarget::AbCopy, Some(&dynhost));
    assert_eq!(b.steps(), edited, "A->B while on B must copy A's snapshot");
    // Applying a preset resets both compare slots to the preset and selects A.
    ed.apply_preset(3);
    assert_eq!(ed.active_slot(), 0);
    let p3 = b.editor.presets().get(3).unwrap().steps.clone();
    let _ = paint_binding(ed, &b, 1.0);
    click(ed, &AqTarget::AbB, Some(&dynhost));
    assert_eq!(b.steps(), p3, "B slot was not reset by preset apply");
}

// ---------------------------------------------------------------------------------------------------------------
// Bypass drawing

#[test]
fn bypass_dims_arcs_and_curves_but_keeps_labels_readable() {
    let b = standard();
    let ed = &b.editor;
    ed.apply_preset(0);
    // Pick the Bias knob (55 % travel: a clearly visible active arc).
    let _ = paint_binding(ed, &b, 1.0);
    let bias = ed.frame_hits().into_iter().find(|h| h.target == AqTarget::Param("bias".into())).expect("bias knob").r;
    let r = (bias.h - 46.0) * 0.5;
    let (cx, cy) = (bias.cx(), bias.y + r + 24.0);
    let label_rect = Rect::new(bias.x + 4.0, bias.y + 1.0, bias.w - 8.0, 13.0);
    let value_rect = Rect::new(bias.x + 4.0, bias.y + 2.0 * r + 31.0, bias.w - 8.0, 15.0);
    let ring = Rect::new(cx - r - 6.0, cy - r - 6.0, 2.0 * r + 12.0, 2.0 * r + 12.0);
    let arc_mask = |x: f32, y: f32| {
        let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
        d >= r + 0.6 && d <= r + 5.0
    };
    for scale in [1.0f32, 1.5] {
        let active = paint_binding(ed, &b, scale);
        assert!(!ed.is_bypassed());
        click_plain(ed, &AqTarget::Power);
        assert!(ed.is_bypassed());
        let bypass = paint_binding(ed, &b, scale);
        assert!(ed.render_issues().is_empty(), "bypass @ {scale}x: {:?}", ed.render_issues());
        // Knob arc is dimmed (35 % instead of 100 %).
        let a_mean = mean_luma(&active, ring, scale, arc_mask);
        let b_mean = mean_luma(&bypass, ring, scale, arc_mask);
        assert!(a_mean > 15.0, "test knob arc has no visible active pixels ({a_mean:.1})");
        assert!(b_mean < a_mean * 0.72, "@ {scale}x: bypass arc is not dimmed: active {a_mean:.1}, bypass {b_mean:.1}");
        // Labels and value text are untouched by bypass (100 % readable).
        assert_eq!(region_diff(&active, &bypass, label_rect, scale), 0, "@ {scale}x: knob label changed in bypass");
        assert_eq!(region_diff(&active, &bypass, value_rect, scale), 0, "@ {scale}x: knob value text changed in bypass");
        // The scope trace is dimmed to ~35 % while its axis labels stay.
        let plot = ed.frame().plot.expect("plot");
        let wave = mean_luma(&active, plot, scale, |_, _| true);
        let wave_b = mean_luma(&bypass, plot, scale, |_, _| true);
        assert!(wave_b < wave - 2.0, "@ {scale}x: visualiser trace was not dimmed ({wave:.1} -> {wave_b:.1})");
        // The power ring turns gray (saturation drops).
        let power = ed.frame_hits().into_iter().find(|h| h.target == AqTarget::Power).unwrap().r;
        let sat = |c: &Canvas| {
            let mut s = 0u64;
            for y in (power.y * scale) as u32..(power.bottom() * scale) as u32 {
                for x in (power.x * scale) as u32..(power.right() * scale) as u32 {
                    let (r, g, b) = rgb(c, x, y);
                    s += u64::from(r.max(g).max(b) - r.min(g).min(b));
                }
            }
            s
        };
        assert!(sat(&bypass) < sat(&active), "@ {scale}x: power ring is not gray in bypass");
        // Back to active for the next scale.
        click_plain(ed, &AqTarget::Power);
        assert!(!ed.is_bypassed());
    }
    assert_eq!(aq_chrome::dim(Color::rgb(0xffffff), true).a, 89, "35% of 255");
    assert_eq!(aq_chrome::dim(Color::rgb(0xffffff), false), Color::rgb(0xffffff));
}

// ---------------------------------------------------------------------------------------------------------------
// Keyboard

#[test]
fn keyboard_plays_real_notes_with_velocity_and_shows_midi_state() {
    let b = instrument();
    let ed = &b.editor;
    let t = &b.telemetry;
    ed.apply_preset(0);
    let _ = paint_binding(ed, &b, 1.0);
    let frames = ed.frame_hits();
    let key60 = frames.iter().find(|h| h.target == AqTarget::Key(60)).expect("C4 key").r;
    assert!(key60.w > 10.0 && key60.h > 20.0);
    // Press: velocity comes from the y position in the key; the audio side polls the real note.
    let (x, y) = (key60.cx(), key60.y + key60.h * 0.8);
    assert!(ed.down(x, y, Btn::Left, MODS, false, None));
    let p = t.key_poll();
    assert_eq!(p.key, 60);
    assert!(p.held, "held flag not set");
    assert!(p.velocity > 0.7 && p.velocity <= 1.0, "front-of-key velocity should be high, got {}", p.velocity);
    assert!(ed.keyboard_open());
    // Dragging over another key slides the note.
    let key64 = frames.iter().find(|h| h.target == AqTarget::Key(64)).expect("E4 key").r;
    let _ = ed.moved(key64.cx(), key64.cy());
    let p = t.key_poll();
    assert_eq!(p.key, 64, "sliding the pointer did not slide the note");
    assert!(p.held);
    // Release stops the note.
    let _ = ed.up(Btn::Left, None);
    assert!(!t.key_poll().held);
    assert!(!t.key_held());
    // A quick click (press+release between two blocks) still carries its key and velocity.
    let before = t.key_poll().count;
    let _ = ed.click_at(key60.cx(), key60.y + key60.h * 0.35);
    let p = t.key_poll();
    assert_eq!(p.count, before.wrapping_add(1));
    assert_eq!(p.key, 60);
    assert!(!p.held);
    assert!(p.velocity > 0.4 && p.velocity < 0.8, "upper part velocity expected ~0.57, got {}", p.velocity);
    // MIDI state from the audio thread lights the real keys with velocity shading, and changes pixels in the keyboard.
    let mut bits = [0u64; 2];
    for n in [60u8, 64, 67] { bits[(n >> 6) as usize] |= 1u64 << (n & 63); }
    t.set_velocity(60, 0.9);
    t.set_velocity(64, 0.5);
    t.set_velocity(67, 0.7);
    let dark = paint_binding(ed, &b, 1.0);
    t.show_notes(bits);
    let lit = paint_binding(ed, &b, 1.0);
    let kb = Rect::new(20.0, 580.0 - 20.0 - 76.0, 880.0, 76.0);
    let changed = region_changed_pixels(&dark, &lit, kb, 1.0);
    assert!(changed > 1500, "lit notes did not repaint the keyboard ({changed} px)");
    // Without notes, no key is lit: the keyboard returns to the dark render.
    t.clear_notes();
    let cleared = paint_binding(ed, &b, 1.0);
    assert_eq!(region_diff(&dark, &cleared, kb, 1.0), 0, "keyboard did not return to the unlit state");
    // Bypass does not hide the played notes.
    ed.click_target(&AqTarget::Power);
    t.show_notes(bits);
    let _ = paint_binding(ed, &b, 1.0);
    assert!(t.note_active(60) && t.note_active(64) && t.note_active(67));
}

// ---------------------------------------------------------------------------------------------------------------
// Real-signal telemetry

#[test]
fn real_signal_telemetry_drives_meters_without_fake_animation() {
    let b = compact();
    let ed = &b.editor;
    let t = &b.telemetry;
    ed.apply_preset(0);
    let a = paint_binding(ed, &b, 1.0);
    let plot = ed.frame().plot.expect("meter plot");
    // Exporting a static frame twice is pixel-identical: no idle animation anywhere.
    assert_eq!(a.pixmap.data(), paint_binding(ed, &b, 1.0).pixmap.data(), "an idle UI frame changed: fake animation");
    // A real signal through the public telemetry API moves the meter.
    let left: Vec<f32> = (0..2048).map(|i| 0.62 * (i as f32 * 0.07).sin()).collect();
    let right: Vec<f32> = (0..2048).map(|i| 0.31 * (i as f32 * 0.07).cos()).collect();
    t.observe_output(&left, &right);
    t.set_input_peaks(0.8, 0.7);
    let loud = paint_binding(ed, &b, 1.0);
    let changed = region_changed_pixels(&a, &loud, plot, 1.0);
    assert!(changed > 800, "telemetry signal did not drive the meter ({changed} px changed)");
    // Constant telemetry stays pixel-identical (the visualiser is a function of the signal, not of a timer).
    assert_eq!(loud.pixmap.data(), paint_binding(ed, &b, 1.0).pixmap.data(), "meter animates with constant telemetry");
    // Silence returns to the idle meter.
    t.reset();
    assert_eq!(region_diff(&a, &paint_binding(ed, &b, 1.0), plot, 1.0), 0, "reset did not return the meter to silence");
    // Gain reduction is real telemetry too: the readout and GR bar change with `set_reduction_db`.
    t.set_input_peaks(0.9, 0.9);
    t.observe_output(&left, &right);
    let gr0 = paint_binding(ed, &b, 1.0);
    t.set_reduction_db(9.0);
    let gr9 = paint_binding(ed, &b, 1.0);
    let changed = region_changed_pixels(&gr0, &gr9, plot, 1.0);
    assert!(changed > 40, "gain reduction did not move the GR bar ({changed} px)");
    // And the top-bar GR readout pill changed as well.
    let vis_card = Rect::new(20.0, 56.0, 500.0, 96.0);
    assert!(region_changed_pixels(&gr0, &gr9, vis_card, 1.0) > 60);
}

#[test]
fn scope_trace_and_spectrum_visualisers_use_real_telemetry() {
    // Instrument scope: silent = flat; real samples = waveform; differential.
    let b = instrument();
    let ed = &b.editor;
    ed.apply_preset(0);
    let _ = paint_binding(ed, &b, 1.0);
    let plot = ed.frame().plot.expect("scope plot");
    let silent = paint_binding(ed, &b, 1.0);
    let wave: Vec<f32> = (0..4096).map(|i| 0.7 * (i as f32 * 0.11).sin()).collect();
    b.telemetry.observe_output(&wave, &wave);
    let live = paint_binding(ed, &b, 1.0);
    assert!(region_changed_pixels(&silent, &live, plot, 1.0) > 300, "scope did not draw the real samples");
    b.telemetry.reset();
    assert_eq!(region_diff(&silent, &paint_binding(ed, &b, 1.0), plot, 1.0), 0, "scope did not return to silence");

    // Flagship EQ: spectrum behind the parameter-driven curve; curve responds to real parameters.
    let fb = flagship();
    let fed = &fb.editor;
    fed.apply_preset(0);
    let _ = paint_binding(fed, &fb, 1.0);
    let fplot = fed.frame().plot.expect("eq plot");
    let without_spec = paint_binding(fed, &fb, 1.0);
    fb.telemetry.set_spectrum(&{
        let mut bins = vec![0.0f32; aq_ui::SPECTRUM_BINS];
        for (k, v) in bins.iter_mut().enumerate() { *v = (0.2 + 0.8 * ((k * 7 % 13) as f32 / 13.0)).powi(2) * if k % 3 == 0 { 1.0 } else { 0.25 }; }
        bins
    });
    let with_spec = paint_binding(fed, &fb, 1.0);
    assert!(region_changed_pixels(&without_spec, &with_spec, fplot, 1.0) > 300, "spectrum telemetry did not draw behind the EQ curve");

    // Parameter-driven EQ curve: a +12 dB bell at 1 kHz really lifts the response around 1 kHz, and a flat setting is 0 dB.
    let flat = StepModel::new(&fb.spec, AqPreset::from_changes(&fb.spec, "flat", &[("low_gain", "0"), ("bell_gain", "0"), ("high_gain", "0")]).steps);
    let lifted = StepModel::new(&fb.spec, AqPreset::from_changes(&fb.spec, "lift", &[("low_gain", "0"), ("bell_gain", "12"), ("low_freq", "80"), ("high_gain", "0")]).steps);
    let at_1k_flat = aq_ui::eq_curve_db(&fb.spec, fb.spec.layout.eq_bands, &flat, 1000.0, 48_000.0);
    let at_1k_lift = aq_ui::eq_curve_db(&fb.spec, fb.spec.layout.eq_bands, &lifted, 1000.0, 48_000.0);
    assert!(at_1k_flat.abs() < 0.7, "flat EQ curve should be 0 dB at 1 kHz, got {at_1k_flat}");
    assert!(at_1k_lift > 8.0, "+12 dB bell at 1 kHz should lift the curve, got {at_1k_lift}");
    let curve = aq_ui::eq_curve(&fb.spec, fb.spec.layout.eq_bands, &lifted, 48);
    assert_eq!(curve.len(), 48);
    assert!(curve.windows(2).all(|w| w[1].0 > w[0].0));
    assert!(curve.iter().any(|(hz, db)| (*hz - 1000.0).abs() < 300.0 && *db > 7.0));
    // Rendering with the lifted preset changes the curve pixels.
    fed.apply_preset(0);
    let _ = paint_binding(fed, &fb, 1.0);
    let before = paint_binding(fed, &fb, 1.0);
    // Edit the bell gain in the live model via the editor (wheel over the knob to the top).
    let bell = AqTarget::Param("bell_gain".into());
    for _ in 0..40 { let _ = fed.wheel_target(&bell, 1.0); }
    assert!(step_of(&fb, "bell_gain") > 100, "bell gain did not move: {}", step_of(&fb, "bell_gain"));
    let after = paint_binding(fed, &fb, 1.0);
    assert!(region_changed_pixels(&before, &after, fplot, 1.0) > 100, "EQ curve did not follow the bell gain parameter");
}

// ---------------------------------------------------------------------------------------------------------------
// Custom draw hook

static CUSTOM_CALLS: AtomicUsize = AtomicUsize::new(0);

fn custom_plot(p: &mut AqPaint) {
    CUSTOM_CALLS.fetch_add(1, Ordering::Relaxed);
    let r = p.plot;
    let accent = p.accent;
    let gain = p.value("drive");
    let h = r.h * (gain / 100.0);
    p.c.fill_rrect(Rect::new(r.x + 10.0, r.bottom() - h, r.w - 20.0, h), 6.0, p.ink(accent));
}

#[test]
fn custom_draw_hook_replaces_the_visualiser_inside_the_template() {
    let base = aq_ui::demo::standard::AQ;
    let mut spec = base;
    spec.layout = spec.layout.with_custom(custom_plot);
    let spec: &'static AqSpec = Box::leak(Box::new(spec));
    let b = AqBinding::new(spec, AqPresetBank::from_entries(spec, aq_ui::demo::standard::PRESETS));
    let ed = &b.editor;
    ed.apply_preset(0);
    let before = CUSTOM_CALLS.load(Ordering::Relaxed);
    let c1 = paint_binding(ed, &b, 1.0);
    assert_eq!(CUSTOM_CALLS.load(Ordering::Relaxed), before + 1, "custom draw hook was not called");
    assert!(ed.render_issues().is_empty(), "{:?}", ed.render_issues());
    // The hook reads live parameter values: moving Drive changes the drawn pixels inside the plot.
    let plot = ed.frame().plot.expect("plot");
    let drive = AqTarget::Param("drive".into());
    ed.drag_target(&drive, 80.0, false);
    let c2 = paint_binding(ed, &b, 1.0);
    assert!(region_changed_pixels(&c1, &c2, plot, 1.0) > 200, "custom plot did not follow the parameter");
    // Bypass is visible to the hook through `AqPaint::bypassed` / `ink` and dims what it draws.
    let _ = ed.click_target(&AqTarget::Power);
    let c3 = paint_binding(ed, &b, 1.0);
    let m1 = mean_luma(&c2, plot, 1.0, |_, _| true);
    let m3 = mean_luma(&c3, plot, 1.0, |_, _| true);
    assert!(m3 < m1, "custom plot ignored bypass dimming ({m1:.1} -> {m3:.1})");
}

// ---------------------------------------------------------------------------------------------------------------
// Screenshots at 1x, 1.5x and 640 px picker

fn decode_dims(path: &std::path::Path) -> (u32, u32) {
    let bytes = std::fs::read(path).expect("read PNG");
    let (w, h, _) = Canvas::decode_png(&bytes).expect("valid PNG");
    (w as u32, h as u32)
}

#[test]
fn screenshots_are_produced_at_both_scales_bypass_and_640px_picker() {
    let dir = std::env::temp_dir().join(format!("aq-ui-contract-shots-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (slug, binding) in [("aq-analog-drive", standard()), ("aq-grand-piano", instrument())] {
        let ed = &binding.editor;
        ed.apply_preset(0);
        let (w, h) = ed.spec.size.dims();
        // Active signal at 1x and 1.5x.
        binding.telemetry.observe_output(&(0..4096).map(|i| 0.5 * (i as f32 * 0.09).sin()).collect::<Vec<_>>(), &(0..4096).map(|i| 0.4 * (i as f32 * 0.09).cos()).collect::<Vec<_>>());
        for (scale, name) in [(1.0f32, format!("{slug}-1x.png")), (1.5, format!("{slug}-1.5x.png"))] {
            let c = paint_binding(ed, &binding, scale);
            assert_eq!((c.pixmap.width(), c.pixmap.height()), (((w as f32 * scale).round() as u32), ((h as f32 * scale).round() as u32)));
            c.pixmap.save_png(dir.join(&name)).expect("save PNG");
            assert_eq!(decode_dims(&dir.join(&name)), (((w as f32 * scale).round() as u32), ((h as f32 * scale).round() as u32)));
        }
        // 640 px picker thumbnail from the same real UI code.
        let picker = {
            let scale = 640.0 / w as f32;
            let ph = (h as f32 * scale).round() as u32;
            let mut c = Canvas::new(640, ph, scale).expect("canvas");
            let m = binding.model();
            ed.render_view(&mut c, &m);
            c.pixmap.save_png(dir.join(format!("{slug}-picker-640.png"))).expect("save PNG");
            c
        };
        assert_eq!(decode_dims(&dir.join(format!("{slug}-picker-640.png"))).0, 640);
        assert_eq!(picker.pixmap.width(), 640);
        assert_eq!(picker.pixmap.height(), (h as f32 * 640.0 / w as f32).round() as u32);
        let active_view = paint_binding(ed, &binding, 1.0).pixmap.data().to_vec();
        // Bypass at both scales, visibly different from active.
        ed.click_target(&AqTarget::Power);
        assert!(ed.is_bypassed());
        for (scale, name) in [(1.0f32, format!("{slug}-bypass-1x.png")), (1.5, format!("{slug}-bypass-1.5x.png"))] {
            let c = paint_binding(ed, &binding, scale);
            c.pixmap.save_png(dir.join(&name)).expect("save PNG");
            assert_eq!(decode_dims(&dir.join(&name)), (((w as f32 * scale).round() as u32), ((h as f32 * scale).round() as u32)));
        }
        let bypass_view = paint_binding(ed, &binding, 1.0).pixmap.data().to_vec();
        // The bypass screenshot differs in the body (power ring + arcs + trace) from the active 1× one.
        assert!(active_view != bypass_view, "bypass screenshot is identical to the active one");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------------------------------------------
// Binding / integration glue

#[test]
fn binding_exposes_live_steps_and_editor_box_matches_shared_state() {
    let b = standard();
    let ed = &b.editor;
    ed.apply_preset(0);
    // editor_box is the real FxEditor with the AQ editor installed as extension.
    let boxed: Box<dyn NihEditor> = b.editor_box();
    assert_eq!(boxed.size(), (680, 440));
    // Edits without a host context are applied to the live edits, so the sound (which reads params.v) hears them.
    let _ = paint_binding(ed, &b, 1.0);
    let drive = AqTarget::Param("drive".into());
    ed.drag_target(&drive, 60.0, false);
    let steps = b.steps();
    assert!(steps[b.spec.param_index("drive").unwrap()] > 40, "live steps did not follow the drag: {:?}", steps);
    assert_eq!(steps, ed.current_steps());
    // Shared::extension is the AQ editor; Shared::ui_scale follows the scale control.
    assert!(b.shared.extension.is_some());
    let _ = paint_binding(ed, &b, 1.0);
    ed.click_target(&AqTarget::Scale(2));
    assert_eq!(b.shared.ui_scale(), 1.5);
    assert_eq!(b.editor_box().size(), (1020, 660));
}

#[test]
fn telemetry_bridge_and_model_are_consistent() {
    let b = instrument();
    let t = &b.telemetry;
    t.reset();
    assert_eq!(t.output_peaks(), (0.0, 0.0));
    assert_eq!(t.lufs(), None);
    assert!(t.trace().iter().all(|(l, g)| *l == -120.0 && *g == 0.0));
    let left: Vec<f32> = (0..1024).map(|i| 0.5 * (i as f32 * 0.2).sin()).collect();
    t.observe_output(&left, &left);
    let (l, r) = t.output_peaks();
    assert!(l > 0.3 && r > 0.3);
    assert!(t.scope().iter().any(|(l, _)| l.abs() > 0.1));
    t.set_loudness(-14.0, -1.0);
    assert_eq!(t.lufs(), Some(-14.0));
    assert_eq!(t.true_peak_db(), Some(-1.0));
    t.set_reduction_db(4.5);
    assert_eq!(t.reduction_db(), 4.5);
    t.push_trace(-12.0, 3.0);
    let tr = t.trace();
    assert!((tr[tr.len() - 1].0 + 12.0).abs() < 0.02 && (tr[tr.len() - 1].1 - 3.0).abs() < 0.02);
    // Presets are complete: an entry only naming one parameter resets the rest to their defaults.
    let p = AqPreset::from_changes(&b.spec, "only tone", &[("tone", "40")]);
    let mut expect = b.spec.def.start();
    expect[b.spec.param_index("tone").unwrap()] = p.steps[b.spec.param_index("tone").unwrap()];
    assert_eq!(p.steps, expect);
    // Preset banks accept owned and borrowed collections.
    let presets = vec![p.clone()];
    let bank: AqPresetBank = presets.clone().into();
    assert_eq!(bank.len(), 1);
    let bank2: AqPresetBank = presets.as_slice().into();
    assert_eq!(bank2.names(), vec!["only tone"]);
    let arc: Arc<[AqPreset]> = presets.into();
    let bank3: AqPresetBank = arc.into();
    assert_eq!(bank3.len(), 1);
    // AqModel mirrors the live FxParams.
    b.editor.apply_preset(0);
    let m = b.model();
    for (k, param) in b.spec.params.iter().enumerate() {
        let step = b.steps()[k];
        assert_eq!(m.plain(param.id).round() as i32, step);
        assert_eq!(m.text(param.id), (b.spec.def.text)(k, step));
        let (lo, hi) = b.spec.def.settings[k].range;
        assert!((m.norm(param.id) - (step - lo) as f32 / (hi - lo) as f32).abs() < 1e-5);
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Keyboard range (visual-audit fix: key_rects clamped hi to 127)

#[test]
fn keyboard_range_36_84_draws_29_white_and_20_black_keys_in_range() {
    let area = Rect::new(20.0, 500.0, 880.0, 60.0);
    let rects = aq_chrome::key_rects(area, (36, 84));
    let whites: Vec<_> = rects.iter().filter(|k| !k.black).collect();
    let blacks: Vec<_> = rects.iter().filter(|k| k.black).collect();
    assert_eq!(whites.len(), 29, "C2..C6 has 29 white keys");
    assert_eq!(blacks.len(), 20, "C2..C6 has 20 black keys");
    assert_eq!(rects.len(), 49, "36..=84 is 49 semitone keys (29 white + 20 black)");
    assert_eq!(whites.first().unwrap().note, 36);
    assert_eq!(whites.last().unwrap().note, 84);
    let mut notes: Vec<u8> = rects.iter().map(|k| k.note).collect();
    notes.sort_unstable();
    notes.dedup();
    assert_eq!(notes.len(), 49, "notes must be unique and complete");
    for n in 36u8..=84 { assert!(notes.contains(&n), "note {n} missing from the keyboard"); }
    for k in &rects {
        assert!((36..=84).contains(&k.note), "key {} outside 36..=84", k.note);
        assert!(k.r.x >= area.x - 0.01 && k.r.right() <= area.right() + 0.01, "key {} outside the keyboard area: {:?}", k.note, k.r);
    }
    // 29 white keys across 880 px: each white key is ~30 px wide, not squeezed to ~16 px.
    let each = 880.0f32 / 29.0;
    let white_w = whites[0].r.w;
    assert!((white_w - (each - 1.6)).abs() < 0.05, "white key width {white_w} != {}", each - 1.6);
    assert!(white_w > 25.0, "white keys must be ~29 px wide at 1x, got {white_w}");
    for b in &blacks { assert!(b.r.w < white_w && b.r.h < area.h, "black key geometry {:?}", b.r); }
    // Hit testing honours the range and the velocity falls towards the back of the key.
    let c2 = whites[0].r;
    let (note, vel) = aq_chrome::key_at(area, (36, 84), c2.cx(), c2.y + c2.h * 0.5).expect("C2 hit");
    assert_eq!(note, 36);
    assert!((vel - 0.675).abs() < 0.03, "mid-key velocity {vel}");
    let c6 = whites[28].r;
    assert_eq!(aq_chrome::key_at(area, (36, 84), c6.cx(), c6.y + 10.0).expect("C6 hit").0, 84);
    assert!(aq_chrome::key_at(area, (36, 84), area.x + area.w + 5.0, area.y + 10.0).is_none());
    // Reversed / out-of-range requests are clamped and never panic or escape 0..=127.
    assert_eq!(aq_chrome::key_rects(area, (84, 36)).len(), 49);
    let wide = aq_chrome::key_rects(area, (0, 127));
    assert!(wide.iter().all(|k| k.note <= 127));
    assert_eq!(wide.iter().filter(|k| !k.black).count(), 75, "0..=127 has 75 white keys");
    // An instrument at 1× really shows 49 key regions in its frame (29 white + 20 black), all inside 36..=84.
    let b = instrument();
    let ed = &b.editor;
    ed.apply_preset(0);
    let _ = paint_binding(ed, &b, 1.0);
    let keys: Vec<_> = ed.frame_hits().into_iter().filter(|h| matches!(h.target, AqTarget::Key(_))).collect();
    assert_eq!(keys.len(), 49);
    assert!(keys.iter().any(|k| k.target == AqTarget::Key(36)) && keys.iter().any(|k| k.target == AqTarget::Key(84)));
    assert!(!keys.iter().any(|k| matches!(k.target, AqTarget::Key(n) if n < 36 || n > 84)));
    let c2_hit = keys.iter().find(|k| k.target == AqTarget::Key(36)).unwrap();
    assert!(c2_hit.r.w > 25.0, "C2 must be ~29 px wide in the frame, got {}", c2_hit.r.w);
}

// ---------------------------------------------------------------------------------------------------------------
// Layout fill, symmetric rows and the header hairline (owner review fixes)

fn check_card_rows(ed: &AqEditor, label: &str, expect_cols: &[usize]) {
    let f = ed.frame();
    assert!(!f.cards.is_empty(), "{label}: no control card");
    let mut checked = 0usize;
    for (ci, card) in f.cards.iter().enumerate() {
        let ws: Vec<_> = f.widgets.iter().filter(|w| w.card == ci).collect();
        if ws.is_empty() { continue; }
        let rows = ws.iter().map(|w| w.row).max().unwrap_or(0) + 1;
        let mut totals = Vec::new();
        for r in 0..rows {
            let row: Vec<_> = ws.iter().filter(|w| w.row == r).collect();
            let mut col = 0usize;
            for w in &row {
                assert_eq!(w.col, col, "{label}: card {ci} row {r} has a hole before `{}`", w.id);
                col += w.span;
            }
            totals.push(col);
            let max_right = row.iter().map(|w| w.rect.right()).fold(0.0f32, f32::max);
            assert!((max_right - (card.right() - 12.0)).abs() <= 1.0, "{label}: card {ci} row {r} stops at {max_right:.1} instead of {:.1}", card.right() - 12.0);
        }
        assert!(totals.windows(2).all(|w| w[0] == w[1]), "{label}: card {ci} rows have unequal widths {totals:?}");
        if let Some(want) = expect_cols.get(checked) {
            assert_eq!(totals[0], *want, "{label}: card {ci} should have {want} columns, got {totals:?}");
        }
        checked += 1;
        let cols = totals[0];
        let unit = (card.w - 20.0) / cols as f32;
        for w in &ws {
            let want_x = card.x + 10.0 + w.col as f32 * unit + 2.0;
            let want_w = w.span as f32 * unit - 4.0;
            assert!((w.rect.x - want_x).abs() <= 0.8, "{label}: `{}` x {:.1} != {want_x:.1}", w.id, w.rect.x);
            assert!((w.rect.w - want_w).abs() <= 0.8, "{label}: `{}` w {:.1} != {want_w:.1}", w.id, w.rect.w);
        }
        // Columns are aligned across rows.
        for w in &ws {
            for o in &ws {
                if o.col == w.col { assert!((o.rect.x - w.rect.x).abs() <= 0.6, "{label}: column {} misaligned between `{}` and `{}`", w.col, w.id, o.id); }
            }
        }
    }
    assert_eq!(checked, expect_cols.len(), "{label}: expected {} control cards", expect_cols.len());
}

#[test]
fn all_four_formats_fill_the_bottom_margin_with_aligned_full_rows() {
    for d in demos() {
        let ed = &d.binding.editor;
        let (_, h) = d.spec.size.dims();
        let expected: &[usize] = match d.spec.short {
            "Auto Pan" => &[4],
            "Analog Drive" => &[4],
            "Dynamic EQ" => &[4],
            "Grand Piano" => &[7, 5, 5],
            other => panic!("unexpected demo {other}"),
        };
        for tab in 0..d.spec.tabs.len().max(1) {
            ed.apply_preset(0);
            let _ = ed.click_target(&AqTarget::Tab(tab));
            for scale in [1.0f32, 1.25, 1.5, 2.0] {
                let _ = paint_binding(ed, &d.binding, scale);
                let label = format!("{} tab {tab} @ {scale}x", d.spec.name);
                assert!(ed.render_issues().is_empty(), "{label}: {:?}", ed.render_issues());
                let f = ed.frame();
                let vis = f.visualizer.unwrap_or_else(|| panic!("{label}: visualiser card missing"));
                let plot = f.plot.unwrap_or_else(|| panic!("{label}: visualiser plot missing"));
                assert!(plot.h > 20.0, "{label}: plot too small: {:?}", plot);
                // The bottom-most content (card, visualiser or keyboard) ends exactly on the 20 px bottom margin.
                let mut bottom = vis.bottom();
                for c in &f.cards { bottom = bottom.max(c.bottom()); }
                if let Some(k) = f.keyboard { bottom = bottom.max(k.bottom()); }
                assert!((bottom - (h as f32 - 20.0)).abs() <= 0.6, "{label}: content ends at {bottom:.1}, bottom margin should be {:.1}", h as f32 - 20.0);
                // Cards share one bottom: the body bottom in Stacked/Split, or the keyboard edge in Instrument.
                let card_bottom = f.cards.iter().map(|c| c.bottom()).fold(0.0f32, f32::max);
                if let Some(k) = f.keyboard {
                    assert!((card_bottom - (k.y - 12.0)).abs() <= 0.6, "{label}: control cards end at {card_bottom:.1}, keyboard starts at {:.1}", k.y);
                    assert!((vis.bottom() - (k.y - 12.0)).abs() <= 0.6, "{label}: visualiser ends at {:.1}, keyboard starts at {:.1}", vis.bottom(), k.y);
                    assert!((k.bottom() - (h as f32 - 20.0)).abs() <= 0.6, "{label}: keyboard does not end on the bottom margin");
                } else {
                    assert!((card_bottom - (h as f32 - 20.0)).abs() <= 0.6, "{label}: last control card ends at {card_bottom:.1}, leaving a gap above the bottom margin");
                }
                check_card_rows(ed, &label, if d.spec.tabs.is_empty() { expected } else { &expected[tab..=tab] });
            }
        }
    }
}

#[test]
fn conditional_controls_are_attenuated_but_still_operable() {
    const RULES: &[AqDimRule] = &[
        AqDimRule::when("mode", "sync", 0),
        AqDimRule::when("mix", "sync", 1),
    ];
    const BAD_UNKNOWN_PARAM: &[AqDimRule] = &[AqDimRule::when("nope", "sync", 0)];
    const BAD_UNKNOWN_DEP: &[AqDimRule] = &[AqDimRule::when("mode", "nope", 0)];
    const BAD_STEP: &[AqDimRule] = &[AqDimRule::when("mode", "sync", 7)];
    const BAD_SELF: &[AqDimRule] = &[AqDimRule::when("sync", "sync", 0)];
    const BAD_CHROME: &[AqDimRule] = &[AqDimRule::when("bypass", "sync", 0)];
    let base = aq_ui::demo::compact::AQ;
    let mut spec = base;
    spec.layout = spec.layout.with_dimmed_when(RULES);
    let spec: &'static AqSpec = Box::leak(Box::new(spec));
    spec.validate().expect("dim rules are valid");
    let b = AqBinding::new(spec, AqPresetBank::from_entries(spec, aq_ui::demo::compact::PRESETS));
    let ed = &b.editor;
    ed.apply_preset(0);
    let render = || { let m = b.model(); paint(ed, &m, 1.0) };
    let a = render();
    let hits = ed.frame_hits();
    // The Mode pill (all segments) and the Mix knob cell.
    let mode_segs: Vec<_> = hits.iter().filter(|h| matches!(&h.target, AqTarget::ParamStep(id, _) if id == "mode")).collect();
    assert_eq!(mode_segs.len(), 2);
    let mode_pill = Rect::new(mode_segs[0].r.x, mode_segs[0].r.y, mode_segs[1].r.right() - mode_segs[0].r.x, mode_segs[0].r.h);
    let mode_label = Rect::new(mode_pill.x, mode_pill.y - 16.0, mode_pill.w, 14.0);
    let mix_cell = hits.iter().find(|h| h.target == AqTarget::Param("mix".into())).expect("mix knob").r;
    let r = (mix_cell.h - 46.0) * 0.5;
    let mix_value = Rect::new(mix_cell.x, mix_cell.y + 2.0 * r + 31.0, mix_cell.w, 15.0);
    // Text is antialiased over a dark card, so compare the brightest ink pixel of each region (the text peak) rather
    // than the mean, which is dominated by the card background.
    let peak_of = |c: &Canvas, rect: Rect| -> u32 {
        let x0 = rect.x.max(0.0) as u32;
        let y0 = rect.y.max(0.0) as u32;
        let x1 = (rect.right().ceil() as u32).min(c.pixmap.width());
        let y1 = (rect.bottom().ceil() as u32).min(c.pixmap.height());
        let mut peak = 0u32;
        for y in y0..y1 { for x in x0..x1 { peak = peak.max(luma(c, x, y)); } }
        peak
    };
    let model = b.model();
    assert!(spec.is_dimmed(&model, "mode"), "Mode must be dimmed while Sync = Free");
    assert!(!spec.is_dimmed(&model, "mix"), "Mix must not be dimmed while Sync = Free");
    // Mode is visibly attenuated (label + pill), Mix is normal.
    let mode_dim = peak_of(&a, mode_label);
    let mix_normal = peak_of(&a, mix_value);
    // Still operable while dimmed: clicking the dimmed Mode segment changes the real parameter.
    assert!(ed.click_target(&AqTarget::ParamStep("mode".into(), 1)));
    assert_eq!(step_of(&b, "mode"), 1, "a dimmed control must stay operable");
    ed.apply_preset(0);
    let _ = render();
    // Switch Sync to Tempo: Mode becomes normal, Mix becomes dimmed.
    assert!(ed.click_target(&AqTarget::ParamStep("sync".into(), 1)));
    assert_eq!(step_of(&b, "sync"), 1);
    let b2 = render();
    let model = b.model();
    assert!(!spec.is_dimmed(&model, "mode"), "Mode must be normal while Sync = Tempo");
    assert!(spec.is_dimmed(&model, "mix"), "Mix must be dimmed while Sync = Tempo");
    let mode_normal = peak_of(&b2, mode_label);
    let mix_dim = peak_of(&b2, mix_value);
    assert!(mode_dim * 100 < mode_normal * 80, "dimmed Mode label is not clearly attenuated: peak {mode_dim} vs {mode_normal}");
    assert!(mix_dim * 100 < mix_normal * 80, "dimmed Mix value is not clearly attenuated: peak {mix_dim} vs {mix_normal}");
    // The dimmed Mix knob still responds to the wheel.
    assert!(ed.wheel_target(&AqTarget::Param("mix".into()), -1.0));
    assert_eq!(step_of(&b, "mix"), 99, "a dimmed knob must stay operable");
    // Validation rejects broken rules.
    let bad = |rules: &'static [AqDimRule], label: &str| {
        let mut s = aq_ui::demo::compact::AQ;
        s.layout = s.layout.with_dimmed_when(rules);
        assert!(s.validate().is_err(), "{label} should fail validation");
    };
    bad(BAD_UNKNOWN_PARAM, "unknown dimmed param");
    bad(BAD_UNKNOWN_DEP, "unknown dependency");
    bad(BAD_STEP, "step outside range");
    bad(BAD_SELF, "self dependency");
    bad(BAD_CHROME, "chrome parameter dimmed");
}

#[test]
fn visualizer_none_falls_back_to_a_real_meter_or_scope() {
    // FX: `Visualizer::None` draws the automatic family meter and never an empty card.
    let mut spec = aq_ui::demo::standard::AQ;
    spec.layout = spec.layout.with_visualizer(Visualizer::None);
    spec.validate().expect("None is the automatic fallback and validates");
    let spec: &'static AqSpec = Box::leak(Box::new(spec));
    assert_eq!(spec.effective_visualizer(), Visualizer::Meter);
    let b = AqBinding::new(spec, AqPresetBank::from_entries(spec, aq_ui::demo::standard::PRESETS));
    let ed = &b.editor;
    ed.apply_preset(0);
    let m = b.model();
    let idle = paint(ed, &m, 1.0);
    assert!(ed.render_issues().is_empty(), "{:?}", ed.render_issues());
    let f = ed.frame();
    assert!(f.visualizer.is_some(), "fallback visualiser card missing");
    let plot = f.plot.expect("fallback meter plot");
    assert!(plot.h > 40.0, "fallback meter plot too small: {:?}", plot);
    // A real signal drives the fallback meter; constant telemetry stays pixel-identical (no fake animation).
    let left: Vec<f32> = (0..2048).map(|i| 0.7 * (i as f32 * 0.08).sin()).collect();
    let right: Vec<f32> = (0..2048).map(|i| 0.5 * (i as f32 * 0.08).cos()).collect();
    b.telemetry.observe_output(&left, &right);
    b.telemetry.set_input_peaks(0.8, 0.7);
    let live = paint(ed, &m, 1.0);
    assert!(region_changed_pixels(&idle, &live, plot, 1.0) > 400, "fallback meter did not draw the real signal");
    assert_eq!(live.pixmap.data(), paint(ed, &m, 1.0).pixmap.data(), "fallback visualiser animates without new signal");
    // Instrument: the fallback is the oscilloscope.
    let mut ispec = aq_ui::demo::instrument::AQ;
    ispec.layout = ispec.layout.with_visualizer(Visualizer::None);
    ispec.validate().expect("instrument None fallback validates");
    let ispec: &'static AqSpec = Box::leak(Box::new(ispec));
    assert_eq!(ispec.effective_visualizer(), Visualizer::Scope);
    let ib = AqBinding::new(ispec, AqPresetBank::from_entries(ispec, aq_ui::demo::instrument::PRESETS));
    let ied = &ib.editor;
    ied.apply_preset(0);
    let im = ib.model();
    let silent = paint(ied, &im, 1.0);
    assert!(ied.render_issues().is_empty(), "{:?}", ied.render_issues());
    let iplot = ied.frame().plot.expect("fallback scope plot");
    let wave: Vec<f32> = (0..4096).map(|i| 0.6 * (i as f32 * 0.1).sin()).collect();
    ib.telemetry.observe_output(&wave, &wave);
    let live = paint(ied, &im, 1.0);
    assert!(region_changed_pixels(&silent, &live, iplot, 1.0) > 200, "fallback scope did not draw the real samples");
    // `AqLayout::rack()` keeps working and resolves to the same automatic visualiser.
    let mut rspec = aq_ui::demo::compact::AQ;
    rspec.layout = aq_ui::AqLayout::rack();
    assert_eq!(rspec.effective_visualizer(), Visualizer::Meter);
    rspec.validate().expect("rack layout validates");
}

#[test]
fn header_hairline_is_continuous_and_not_a_progress_bar() {
    let b = standard();
    let ed = &b.editor;
    ed.apply_preset(0);
    let c = paint_binding(ed, &b, 1.0);
    let mean = |x0: u32, x1: u32, y0: u32, y1: u32| -> f64 {
        let (mut s, mut n) = (0u64, 0u64);
        for y in y0..y1 { for x in x0..x1 { s += u64::from(luma(&c, x, y)); n += 1; } }
        s as f64 / n as f64
    };
    // The old partial accent underline sat at the left edge of the header bottom; compare that band with the
    // middle and the right side across the content width (x = 20..660).
    let left = mean(24, 62, 40, 44);
    let mid = mean(300, 380, 40, 44);
    let right = mean(618, 656, 40, 44);
    assert!((left - mid).abs() < 6.0, "left header band {left:.1} differs from the middle {mid:.1}: partial underline?");
    assert!((right - mid).abs() < 6.0, "right header band {right:.1} differs from the middle {mid:.1}");
    // The hairline is continuous and subtle: a faint accent-tinted 1 px rule, far dimmer than the old accent bar.
    let row_max = (42..46).map(|y| (300..380).map(|x| luma(&c, x, y)).max().unwrap()).max().unwrap();
    let row_min = (42..46).map(|y| (300..380).map(|x| luma(&c, x, y)).min().unwrap()).min().unwrap();
    assert!(row_max >= 130 && row_max <= 300, "accent hairline missing or too loud (max luma {row_max}, min {row_min})");
    // Header geometry stays 44 px: every header target is inside the bar.
    for t in [AqTarget::Power, AqTarget::PresetPrev, AqTarget::PresetNext, AqTarget::PresetOpen, AqTarget::AbA, AqTarget::AbB, AqTarget::AbCopy, AqTarget::Hq] {
        let r = ed.frame_hits().into_iter().find(|h| h.target == t).unwrap_or_else(|| panic!("no {t:?}")).r;
        assert!(r.y >= 0.0 && r.bottom() <= 44.0 + 0.01, "{t:?} outside the 44 px header: {:?}", r);
    }
    // And the accent rule spans exactly the content width: tinted at both ends, untinted in the outer margin.
    let margin = mean(2, 10, 40, 46);
    let edge = mean(22, 60, 40, 46);
    assert!(edge > margin + 2.0, "content-width hairline missing at the left edge ({edge:.1} vs margin {margin:.1})");
}

#[test]
fn custom_draw_hook_can_read_extra_telemetry_readouts() {
    static EXTRA_CALLS: AtomicUsize = AtomicUsize::new(0);
    fn marker(p: &mut AqPaint) {
        EXTRA_CALLS.fetch_add(1, Ordering::Relaxed);
        let phase = p.telemetry.extra_readout(0).unwrap_or(0.0).clamp(0.0, 1.0);
        let r = p.plot;
        let x = r.x + r.w * phase;
        p.c.line(x, r.y + 4.0, x, r.bottom() - 4.0, 2.0, p.ink(p.accent));
        p.c.fill_circle(x, r.cy(), 4.0, p.ink(p.accent));
    }
    let mut spec = aq_ui::demo::compact::AQ;
    spec.layout = spec.layout.with_visualizer(Visualizer::None).with_custom(marker);
    let spec: &'static AqSpec = Box::leak(Box::new(spec));
    let b = AqBinding::new(spec, AqPresetBank::from_entries(spec, aq_ui::demo::compact::PRESETS));
    let ed = &b.editor;
    ed.apply_preset(0);
    b.telemetry.set_extra_readout(0, 0.2);
    let before = EXTRA_CALLS.load(Ordering::Relaxed);
    let m = b.model();
    let a = paint(ed, &m, 1.0);
    assert_eq!(EXTRA_CALLS.load(Ordering::Relaxed), before + 1, "custom hook not called");
    let plot = ed.frame().plot.expect("plot");
    b.telemetry.set_extra_readout(0, 0.8);
    let c = paint(ed, &m, 1.0);
    assert!(region_changed_pixels(&a, &c, plot, 1.0) > 20, "custom hook did not follow the extra readout slot");
    assert!(ed.render_issues().is_empty(), "{:?}", ed.render_issues());
}

// ---------------------------------------------------------------------------------------------------------------
// First-open state (D-07): preset 0 is applied to the real parameters at construction, with no `apply_preset` call

#[test]
fn first_open_is_clean_and_plays_preset_zero_in_every_demo() {
    for d in demos() {
        let b = &d.binding;
        let ed = &b.editor;
        let p0 = ed.presets().get(0).expect("preset 0").steps.clone();
        assert!(!ed.is_dirty(), "{}: first open must be clean (no `*`)", d.spec.name);
        assert_eq!(ed.preset_index(), 0, "{}: first-open preset index", d.spec.name);
        assert_eq!(b.steps(), p0, "{}: live steps (audio) differ from preset 0 on first open", d.spec.name);
        for (k, p) in d.spec.params.iter().enumerate() {
            assert_eq!(b.params.p[k].value(), p0[k], "{}: host default of `{}` differs from preset 0", d.spec.name, p.id);
            assert_eq!(b.params.v(k), p0[k], "{}: live value of `{}` differs from preset 0", d.spec.name, p.id);
            assert_eq!((d.spec.def.text)(k, p0[k]), b.model().text(p.id), "{}: value text of `{}`", d.spec.name, p.id);
        }
        // The saved raw state and the exported state agree with the host parameters.
        let raw = b.params.raw_copy();
        let exported = b.params.fl_state();
        for k in 0..p0.len() {
            let id = d.spec.params[k].id;
            assert_eq!(aq_ui::lemon_small_fx::params::setting(d.spec.def, &raw, k), p0[k], "{}: saved state of `{id}`", d.spec.name);
            assert_eq!(aq_ui::lemon_small_fx::params::setting(d.spec.def, &exported, k), p0[k], "{}: exported state of `{id}`", d.spec.name);
        }
        // First paint keeps it clean and reports no layout issue.
        let _ = paint_binding(ed, b, 1.0);
        assert!(!ed.is_dirty(), "{}: first paint marked the preset modified", d.spec.name);
        assert!(ed.render_issues().is_empty(), "{}: {:?}", d.spec.name, ed.render_issues());
    }
}

#[test]
fn first_open_render_is_identical_to_explicitly_applying_preset_zero() {
    for d in demos() {
        let ed = &d.binding.editor;
        let (w, h) = d.spec.size.dims();
        let a = paint_binding(ed, &d.binding, 1.0);
        assert!(d.binding.apply_preset(0), "{}: apply_preset(0) failed", d.spec.name);
        let b = paint_binding(ed, &d.binding, 1.0);
        let diff = region_diff(&a, &b, Rect::new(0.0, 0.0, w as f32, h as f32), 1.0);
        assert_eq!(diff, 0, "{}: first open differs from applying preset 0 explicitly", d.spec.name);
    }
}

#[test]
fn first_open_host_state_is_valid_and_parameter_writes_still_reach_the_host() {
    use aquila_synths::nih_plug::wrapper::state::ParamValue;
    let b = standard();
    let ed = &b.editor;
    let p0 = ed.presets().get(0).expect("preset 0").steps.clone();
    // What a host saves: one plain value per parameter plus the persisted raw-state field.
    let mut saved = PluginState { version: String::new(), params: Default::default(), fields: Default::default() };
    for (k, s) in b.spec.def.settings.iter().enumerate() {
        saved.params.insert(s.id.to_string(), ParamValue::I32(b.params.p[k].value()));
    }
    saved.fields = Params::serialize_fields(&*b.params);
    assert!(saved.fields.get("state").is_some_and(|hex| hex.len() > 2), "serialize_fields must persist the raw state");
    for (k, s) in b.spec.def.settings.iter().enumerate() {
        assert!(
            matches!(saved.params.get(s.id), Some(ParamValue::I32(v)) if *v == p0[k]),
            "saved host parameter `{}` must be preset 0 ({})",
            s.id,
            p0[k]
        );
        assert_eq!(aq_ui::lemon_small_fx::params::setting(b.spec.def, &b.params.raw_copy(), k), p0[k]);
    }
    // Loading those fields into a fresh instance restores the same raw state, and its defaults agree with it.
    let b2 = standard();
    Params::deserialize_fields(&*b2.params, &saved.fields);
    assert_eq!(b2.params.raw_copy(), b.params.raw_copy(), "saved raw state did not round-trip");
    for (k, s) in b.spec.def.settings.iter().enumerate() {
        assert_eq!(b2.params.p[k].value(), p0[k], "loaded instance default of `{}`", s.id);
        assert_eq!(aq_ui::lemon_small_fx::params::setting(b.spec.def, &b2.params.raw_copy(), k), p0[k]);
    }
    assert!(!b2.editor.is_dirty());
    assert_eq!(b2.editor.preset_index(), 0);

    // Host parameter write: picking a Character choice writes the real normalized value (3 on 0..=4 = 0.75) with a
    // balanced begin/end gesture, and the live audio value follows at once.
    let host: Arc<FakeHost> = Arc::new(FakeHost::default());
    let dynhost: Arc<dyn GuiContext> = host.clone();
    let _ = paint_binding(ed, &b, 1.0);
    let k_char = b.spec.param_index("character").unwrap();
    click(ed, &AqTarget::ChoiceOpen("character".into()), Some(&dynhost));
    let _ = paint_binding(ed, &b, 1.0);
    click(ed, &AqTarget::ChoiceRow { param: "character".into(), value: 3 }, Some(&dynhost));
    assert_eq!(b.steps()[k_char], 3, "the live value must follow the edit");
    assert_eq!(b.params.p[k_char].value(), p0[k_char], "the host-visible default stays preset 0 until the host echoes the edit");
    assert!(ed.is_dirty(), "an edit must mark the preset modified");
    let sets = host.take();
    assert_eq!(sets.len(), 1, "expected one host parameter write, got {sets:?}");
    assert!((sets[0] - 0.75).abs() < 1e-4, "host must receive normalized 0.75 for Character = 3, got {}", sets[0]);
    assert!(host.begins.load(Ordering::Relaxed) >= 1 && host.begins.load(Ordering::Relaxed) == host.ends.load(Ordering::Relaxed), "host gesture not balanced");
    assert_eq!(b.model().text("character"), "Preamp");
    // Saving after the edit still yields a loadable raw state.
    let fields = Params::serialize_fields(&*b.params);
    assert!(fields.get("state").is_some_and(|hex| hex.len() > 2));
}

#[test]
fn direct_editor_construction_rebases_fresh_params_and_pre_shared_params_stay_truthful() {
    use aq_ui::lemon_small_fx::params::FxParams;
    use aq_ui::AqTelemetry;
    let spec = &aq_ui::demo::standard::AQ;
    let p0 = AqPreset::from_changes(spec, aq_ui::demo::standard::PRESETS[0].0, aq_ui::demo::standard::PRESETS[0].1).steps;
    let k_drive = spec.param_index("drive").unwrap();
    // Fresh, uniquely owned params: AqEditor::new rebases the host defaults itself.
    let params = Arc::new(FxParams::new(spec.def));
    assert_eq!(params.p[k_drive].value(), 20, "sanity: the spec default of Drive");
    let bank = AqPresetBank::from_entries(spec, aq_ui::demo::standard::PRESETS);
    // Pass the only Arc: `AqEditor::new` sees a uniquely owned params object and rebases it.
    let ed = AqEditor::new(spec, params, bank.clone(), Arc::new(AqTelemetry::default()));
    let params = ed.params().clone();
    assert_eq!(params.p[k_drive].value(), p0[k_drive], "AqEditor::new did not rebase a fresh params object");
    assert!(!ed.is_dirty());
    assert_eq!(ed.preset_index(), 0);
    assert!((0..p0.len()).all(|k| params.v(k) == p0[k]), "fresh params must start at preset 0");
    // Already shared (the audio side exists): nih-plug's public API cannot change an IntParam value, so the editor
    // must not pretend preset 0 is loaded; it starts truthfully marked modified instead.
    let shared = Arc::new(FxParams::new(spec.def));
    let audio_side = shared.clone();
    let ed2 = AqEditor::new(spec, shared, bank, Arc::new(AqTelemetry::default()));
    assert_eq!(audio_side.p[k_drive].value(), 20, "a pre-shared params object must not be mutated");
    assert_eq!(ed2.preset_index(), 0);
    assert!(ed2.is_dirty(), "a pre-shared params object whose values differ from preset 0 must be shown as modified");
}

// ---------------------------------------------------------------------------------------------------------------
// Right click on parameter controls (D-08): left to the generic parameter menu, never a silent toggle

#[test]
fn right_click_on_parameter_controls_is_left_to_the_host_menu() {
    let b = compact();
    let ed = &b.editor;
    let host: Arc<FakeHost> = Arc::new(FakeHost::default());
    let dynhost: Arc<dyn GuiContext> = host.clone();
    let (_, hits) = paint_hits(ed, &b, 1.0);
    let has_target = |hits: &[FxHit], t: &FxTarget| hits.iter().any(|h| &h.t == t);
    let rc = |target: &AqTarget| -> bool {
        let (x, y) = ed.hit_center(target).unwrap_or_else(|| panic!("no hit for {target:?}"));
        ed.down(x, y, Btn::Right, MODS, false, Some(&dynhost))
    };
    // Choice segment (Mode: Normal/Inverted).
    assert!(has_target(&hits, &FxTarget::Choice("mode".into(), 1)), "choice segment must publish a Target for the menu");
    let before = step_of(&b, "mode");
    assert!(!rc(&AqTarget::ParamStep("mode".into(), 1)), "right click on a choice segment must be left to the host");
    assert_eq!(step_of(&b, "mode"), before, "right click toggled a choice");
    // Switch (Sync).
    assert!(has_target(&hits, &FxTarget::Choice("sync".into(), 1)), "switch must publish a Target for the menu");
    let before = step_of(&b, "sync");
    assert!(!rc(&AqTarget::ParamStep("sync".into(), 1)), "right click on a switch must be left to the host");
    assert_eq!(step_of(&b, "sync"), before, "right click toggled a switch");
    // Four-option choice (Shape) and knob (Rate).
    assert!(has_target(&hits, &FxTarget::Choice("shape".into(), 2)));
    let before = step_of(&b, "shape");
    assert!(!rc(&AqTarget::ParamStep("shape".into(), 2)));
    assert_eq!(step_of(&b, "shape"), before);
    assert!(has_target(&hits, &FxTarget::Knob("rate".into())));
    let before = step_of(&b, "rate");
    assert!(!rc(&AqTarget::Param("rate".into())));
    assert_eq!(step_of(&b, "rate"), before);
    // Diagnostic pill (Delta).
    assert!(has_target(&hits, &FxTarget::Choice("delta".into(), 0)), "diagnostic must publish a Target for the menu");
    let before = step_of(&b, "delta");
    assert!(!rc(&AqTarget::Diagnostic("delta".into())), "right click on a diagnostic must be left to the host");
    assert_eq!(step_of(&b, "delta"), before, "right click toggled Delta");
    assert!(host.take().is_empty(), "a right click on a parameter control must not write any parameter");
    assert!(ed.frame().popup_card.is_none(), "a right click opened an in-window popup");
    // Left click still acts on all of them.
    click_plain(ed, &AqTarget::ParamStep("mode".into(), 1));
    assert_eq!(step_of(&b, "mode"), 1);
    click_plain(ed, &AqTarget::ParamStep("sync".into(), 1));
    assert_eq!(step_of(&b, "sync"), 1);
    click_plain(ed, &AqTarget::ParamStep("shape".into(), 2));
    assert_eq!(step_of(&b, "shape"), 2);
    click_plain(ed, &AqTarget::Diagnostic("delta".into()));
    assert_eq!(step_of(&b, "delta"), 1);
    // Right click on the power ring and on preset controls stays owned by the chrome.
    let (x, y) = ed.hit_center(&AqTarget::Power).expect("power");
    assert!(ed.down(x, y, Btn::Right, MODS, false, Some(&dynhost)), "right click on power must still toggle bypass");
    assert!(ed.is_bypassed(), "right click on power did not toggle bypass");
    let (x, y) = ed.hit_center(&AqTarget::Power).expect("power");
    assert!(ed.down(x, y, Btn::Right, MODS, false, Some(&dynhost)));
    assert!(!ed.is_bypassed(), "right click on power did not toggle bypass back");
    // Preset list: right click toggles it open/closed without changing the preset.
    let (x, y) = ed.hit_center(&AqTarget::PresetOpen).expect("preset menu");
    assert!(ed.down(x, y, Btn::Right, MODS, false, Some(&dynhost)));
    let _ = paint_binding(ed, &b, 1.0);
    assert!(ed.frame().popup_visible > 0, "right click on the preset pill did not open the list");
    let (x, y) = ed.hit_center(&AqTarget::PresetOpen).expect("preset menu under popup");
    assert!(ed.down(x, y, Btn::Right, MODS, false, Some(&dynhost)), "right click while the preset list is open must close it");
    let _ = paint_binding(ed, &b, 1.0);
    assert_eq!(ed.frame().popup_visible, 0);
    // PresetNext via right click still steps presets.
    let current = ed.preset_index();
    let (x, y) = ed.hit_center(&AqTarget::PresetNext).expect("preset next");
    assert!(ed.down(x, y, Btn::Right, MODS, false, Some(&dynhost)));
    assert_eq!(ed.preset_index(), (current + 1) % ed.presets().len(), "right click on preset next must step the preset");

    // Standard: Character is a five-option menu; right click must not open the in-window choice list.
    let sb = standard();
    let sed = &sb.editor;
    let (_, shits) = paint_hits(sed, &sb, 1.0);
    assert!(shits.iter().any(|h| h.t == FxTarget::Choice("character".into(), 1)), "menu must publish a Target for the menu");
    assert!(shits.iter().any(|h| h.t == FxTarget::Choice("hq".into(), 0)), "HQ must publish a Target for the menu");
    let (x, y) = sed.hit_center(&AqTarget::ChoiceOpen("character".into())).expect("character menu");
    let before = step_of(&sb, "character");
    assert!(!sed.down(x, y, Btn::Right, MODS, false, Some(&dynhost)), "right click on a menu must be left to the host");
    assert_eq!(step_of(&sb, "character"), before);
    assert!(sed.frame().popup_card.is_none() && sed.frame().popup_visible == 0, "right click on a menu opened the choice popup");
    // Left click opens the real in-window choice list; clicking the backdrop closes it without selecting.
    click_plain(sed, &AqTarget::ChoiceOpen("character".into()));
    let _ = paint_binding(sed, &sb, 1.0);
    assert!(sed.frame().popup_visible >= 5, "left click on the character menu did not open its five choices");
    assert!(sed.down(4.0, 4.0, Btn::Left, MODS, false, Some(&dynhost)));
    sed.up(Btn::Left, Some(&dynhost));
    let _ = paint_binding(sed, &sb, 1.0);
    assert_eq!(sed.frame().popup_visible, 0, "clicking the backdrop did not close the choice popup");
    assert_eq!(step_of(&sb, "character"), before, "closing the popup must not change the choice");
    // HQ: right click opens the parameter menu; left click still cycles the step.
    let hq_idx = sb.spec.param_index("hq").unwrap();
    let (x, y) = sed.hit_center(&AqTarget::Hq).expect("HQ");
    assert!(!sed.down(x, y, Btn::Right, MODS, false, Some(&dynhost)), "right click on HQ must be left to the host");
    assert_eq!(sb.steps()[hq_idx], 0, "right click on HQ changed the oversampling");
    let (x, y) = sed.hit_center(&AqTarget::Hq).expect("HQ after paint");
    assert!(sed.down(x, y, Btn::Left, MODS, false, Some(&dynhost)));
    sed.up(Btn::Left, Some(&dynhost));
    assert_eq!(sb.steps()[hq_idx], 1, "left click on HQ must advance the oversampling");
}

// ---------------------------------------------------------------------------------------------------------------
// Contrast (D-09): axis ticks, readout labels and channel legend clear WCAG AA for small text

fn wcag_lin(v: u8) -> f64 {
    let c = f64::from(v) / 255.0;
    if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn wcag_lum(rgb: (u8, u8, u8)) -> f64 {
    0.2126 * wcag_lin(rgb.0) + 0.7152 * wcag_lin(rgb.1) + 0.0722 * wcag_lin(rgb.2)
}

fn wcag(a: (u8, u8, u8), b: (u8, u8, u8)) -> f64 {
    let (la, lb) = (wcag_lum(a), wcag_lum(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

fn c3(c: Color) -> (u8, u8, u8) { (c.r, c.g, c.b) }

/// `fg` composited over `bg` with its alpha (sRGB 8-bit, like the canvas does).
fn over(fg: Color, bg: (u8, u8, u8)) -> (u8, u8, u8) {
    let a = f64::from(fg.a) / 255.0;
    let ch = |f: u8, b: u8| (f64::from(f) * a + f64::from(b) * (1.0 - a)).round() as u8;
    (ch(fg.r, bg.0), ch(fg.g, bg.1), ch(fg.b, bg.2))
}

/// Brightest pixel (by summed luma) inside a logical rect at 1×.
fn peak_rgb(c: &Canvas, r: Rect) -> (u8, u8, u8) {
    let x0 = r.x.max(0.0) as u32;
    let y0 = r.y.max(0.0) as u32;
    let x1 = (r.right().ceil() as u32).min(c.pixmap.width());
    let y1 = (r.bottom().ceil() as u32).min(c.pixmap.height());
    let mut best = (0u32, (0u8, 0u8, 0u8));
    for y in y0..y1 {
        for x in x0..x1 {
            let p = c.pixmap.pixel(x, y).expect("pixel");
            let rgb = (p.red(), p.green(), p.blue());
            let l = u32::from(rgb.0) + u32::from(rgb.1) + u32::from(rgb.2);
            if l > best.0 { best = (l, rgb); }
        }
    }
    best.1
}

#[test]
fn axis_labels_and_channel_legend_clear_the_wcag_contrast_floor() {
    let card = c3(aq_chrome::GLASS_TOP);
    let card2 = c3(aq_chrome::GLASS_BOTTOM);
    let badge = c3(Color::rgb(0x151922));
    for bg in [card, card2] {
        let axis = wcag(c3(aq_chrome::TEXT_AXIS), bg);
        assert!(axis >= 4.5, "TEXT_AXIS contrast {axis:.2}:1 on {bg:?}");
        assert!(wcag(c3(aq_chrome::TEXT_SECONDARY), bg) >= 4.5, "TEXT_SECONDARY contrast on {bg:?}");
    }
    // Readout badge label: secondary at 210 alpha over the badge fill.
    let label = over(aq_chrome::TEXT_SECONDARY.with_alpha(210), badge);
    assert!(wcag(label, badge) >= 4.5, "readout label contrast {:.2}:1", wcag(label, badge));
    // The old disabled grey is clearly below the floor, so the change is real and the test guards it.
    let old = wcag(c3(aq_chrome::TEXT_DISABLED), card);
    assert!(old < 4.5, "TEXT_DISABLED was expected to be below 4.5:1 on glass, got {old:.2}:1");
    assert!(wcag(c3(aq_chrome::TEXT_AXIS), card) > old * 1.5, "TEXT_AXIS must be clearly lighter than the old axis grey");
    // L/R scope legend: every family's accent (L) and secondary (R) clear 4.5:1 on both glass tones.
    for family in Family::ALL {
        for (role, ink) in [("accent", family.accent()), ("secondary", family.secondary())] {
            for bg in [card, card2] {
                let r = wcag(c3(ink), bg);
                assert!(r >= 4.5, "{} {role} on glass: {r:.2}:1", family.label());
            }
        }
    }
}

#[test]
fn rendered_axis_ticks_and_scope_legend_are_bright_enough_in_pixels() {
    let bg = aq_chrome::GLASS_TOP;
    let accent = Family::Modulation.accent();
    let secondary = Family::Modulation.secondary();
    // Wide meter: dB tick labels along the bottom of the plot.
    let mut c = Canvas::new(480, 140, 1.0).expect("canvas");
    c.begin_frame(None);
    c.clear(bg);
    let plot = Rect::new(20.0, 16.0, 420.0, 104.0);
    aq_chrome::draw_meter(&mut c, plot, accent, secondary, false, (0.4, 0.4), (0.4, 0.4), 0.0);
    let strip = Rect::new(plot.x, plot.bottom() - 14.0, plot.w, 14.0);
    let peak = peak_rgb(&c, strip);
    let ratio = wcag(peak, c3(bg));
    assert!(ratio >= 4.5, "rendered meter dB labels peak at {peak:?} ({ratio:.2}:1 on glass)");
    // Scope: L/R legend at the top right of the plot (flat input keeps the waveform at mid-height, away from it).
    let mut c = Canvas::new(420, 160, 1.0).expect("canvas");
    c.begin_frame(None);
    c.clear(bg);
    let plot = Rect::new(20.0, 20.0, 380.0, 120.0);
    aq_chrome::draw_scope(&mut c, plot, accent, secondary, false, &[(0.0, 0.0), (0.0, 0.0)]);
    let legend = Rect::new(plot.right() - 22.0, plot.y + 1.0, 22.0, 30.0);
    let peak = peak_rgb(&c, legend);
    let ratio = wcag(peak, c3(bg));
    assert!(ratio >= 4.5, "rendered scope legend peak at {peak:?} ({ratio:.2}:1 on glass)");
}

// ---------------------------------------------------------------------------------------------------------------
// Layout chrome (P3): the header shares the 20 px side margin of the body grid at every size

#[test]
fn header_and_body_hits_respect_the_20px_side_margins_at_every_size() {
    for d in demos() {
        let ed = &d.binding.editor;
        let (w, _) = d.spec.size.dims();
        for scale in [1.0f32, 1.5] {
            let _ = paint_binding(ed, &d.binding, scale);
            assert!(ed.render_issues().is_empty(), "{} @ {scale}x: {:?}", d.spec.name, ed.render_issues());
            let hits = ed.frame_hits();
            for hit in &hits {
                assert!(hit.r.x >= 20.0 - 1e-3, "{} @ {scale}x: {:?} starts at {:.2} (left of the 20 px margin)", d.spec.name, hit.target, hit.r.x);
                assert!(hit.r.right() <= w as f32 - 20.0 + 1e-3, "{} @ {scale}x: {:?} ends at {:.2} (right of the 20 px margin)", d.spec.name, hit.target, hit.r.right());
            }
            let power = hits.iter().find(|h| h.target == AqTarget::Power).expect("power hit").r;
            assert!((power.x - 20.0).abs() < 1e-3, "{}: header left padding is {:.2}px", d.spec.name, power.x);
            let rightmost = hits.iter().map(|h| h.r.right()).fold(0.0f32, f32::max);
            // Compact has one cycling scale pill ending on the margin; wider sizes use a segmented scale pill whose
            // outer frame ends at w − 20 and whose last segment is inset 2 px, so the rightmost hit ends at w − 22.
            let expected = if (w as f32) < 620.0 { w as f32 - 20.0 } else { w as f32 - 22.0 };
            assert!((rightmost - expected).abs() < 1e-3, "{}: rightmost control ends at {:.2}, expected {:.2}", d.spec.name, rightmost, expected);
        }
    }
}
