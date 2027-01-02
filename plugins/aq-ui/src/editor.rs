// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! The generic AQ editor. One `AqEditor` implements `lemon_small_fx::editor::Extension` for any [`AqSpec`]: it paints
//! the full window (chrome, body, visualiser, controls, keyboard, popups), owns all chrome / preset / A-B / scale /
//! keyboard gestures, and writes every change to the real host parameters through `ParamSetter` + live edits so the
//! sound follows immediately. Plugin authors write no chrome code at all.

use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use aquila_synths::nih_plug::prelude::{GuiContext, IntParam, IntRange, Param, ParamSetter};
use lemon_small_fx::editor::{Btn, Extension, FxEditor, Mods};
use lemon_small_fx::params::FxParams;
use lemon_small_fx::view::{Hit, Model, ViewState};
use lemon_small_fx::Shared;
use os_ui::{Canvas, Rect};

use crate::model::AqModel;
use crate::preset::AqPresetBank;
use crate::spec::AqSpec;
use crate::telemetry::AqTelemetry;

pub use crate::paint::AqPaint;

/// Pixels of vertical drag for a knob's whole range (the same travel the existing AQ panels use).
pub const KNOB_PX: f32 = 200.0;
/// Fine-drag factor (Shift or Ctrl held): quarter speed.
pub const FINE: f32 = 0.25;

/// What a clickable region of the AQ editor does. Parameter regions also have a `lemon_small_fx::view::Target` so the
/// generic parameter menu (reset, copy/paste, type-in, automation) still works on right click.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AqTarget {
    /// Power / bypass ring.
    Power,
    /// Previous preset `<`.
    PresetPrev,
    /// Next preset `>`.
    PresetNext,
    /// Open / close the in-window preset popup.
    PresetOpen,
    /// A row of the preset popup.
    PresetRow(usize),
    /// Compare slot A.
    AbA,
    /// Compare slot B.
    AbB,
    /// Copy A → B.
    AbCopy,
    /// HQ / oversampling toggle.
    Hq,
    /// Segmented scale button `0..=2` (100 / 125 / 150 %).
    Scale(usize),
    /// Compact width: one pill cycling the scale.
    ScaleCycle,
    /// Show / hide the instrument keyboard.
    KeyboardToggle,
    /// Tab `i`.
    Tab(usize),
    /// Knob (or numeric control) of parameter `id`.
    Param(String),
    /// Set a choice/switch to a plain step.
    ParamStep(String, i32),
    /// Diagnostic pill (`Delta`, `Listen`, `Solo`, `Mute`): cycles its states.
    Diagnostic(String),
    /// A key of the on-screen keyboard.
    Key(u8),
    /// Click on the popup backdrop (closes it).
    PopupDismiss,
    /// Popup close button.
    PopupClose,
    /// A row of the choice popup for parameter `param`: select `value`.
    ChoiceRow { param: String, value: i32 },
    /// Open the choice popup of a parameter with more than four options.
    ChoiceOpen(String),
    /// The `?` beside the name, and the buttons of what it begins ([`crate::tour`]).
    Tour(crate::tour::Button),
}

/// One clickable region of the editor in logical px.
#[derive(Clone, Debug)]
pub struct AqHit {
    pub r: Rect,
    pub target: AqTarget,
}

/// What the mouse does in the plot of an [`crate::AqTool`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AqMouse {
    Press { double: bool },
    Drag,
    Release,
    /// The right button.
    Menu,
    /// Notches up.
    Wheel(f32),
}

/// One thing the mouse does to what an [`crate::AqTool`] draws.
pub struct AqAct<'a> {
    pub mouse: AqMouse,
    pub x: f32,
    pub y: f32,
    pub mods: Mods,
    pub plot: Rect,
    pub model: &'a dyn Model,
    /// What the sound tells the window.
    pub telemetry: &'a AqTelemetry,
    /// A file that was dropped on the window; the mouse has nothing to do with this call then.
    pub file: Option<&'a std::path::Path>,
    /// The tool's own bytes in the saved state: what it changes here is heard at once.
    pub tail: &'a mut Vec<u8>,
    /// What the tool holds from a press to its release.
    pub hand: &'a mut [i32; 4],
    /// Settings to move: their ids and steps.
    pub set: Vec<(&'static str, i32)>,
    /// The tab whose controls are shown.
    pub tab: usize,
    /// A key to play, and how hard: it sounds until the button is up or another one takes its place.
    pub play: Option<(u8, f32)>,
}

/// A press in the plot that has not been released yet.
#[derive(Clone, Debug)]
pub struct PlotHold {
    pub at: (f32, f32),
    pub hand: [i32; 4],
    /// The saved state as it was at the press, for the host's Undo.
    before: Vec<u8>,
    /// The parameters this press moves: one gesture each, from the first move to the release.
    open: Vec<usize>,
}

/// Which popup overlay is open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PopupKind {
    None,
    Presets,
    Choice(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PopupState {
    pub kind: PopupKind,
    pub scroll: usize,
    /// Render snaps the scroll so the selected row is visible, then clears this.
    pub ensure: bool,
}

impl Default for PopupState {
    fn default() -> Self { PopupState { kind: PopupKind::None, scroll: 0, ensure: false } }
}

/// Editor UI state (owned by the editor thread, behind a mutex because `Extension` methods take `&self`).
#[derive(Clone, Debug)]
pub struct UiState {
    pub popup: PopupState,
    /// Index of the displayed preset.
    pub preset: usize,
    pub dirty: bool,
    /// UI-only bypass when the spec has no bypass parameter.
    pub bypass_ui: bool,
    /// Active compare slot: 0 = A, 1 = B.
    pub ab_slot: u8,
    /// Real parameter-step snapshots of A and B.
    pub ab: [Vec<i32>; 2],
    /// Scale index (0..=2) and last applied scale.
    pub zoom: u8,
    pub zoom_applied: f32,
    /// Active tab.
    pub tab: usize,
    pub keyboard_open: bool,
    pub pressed: Option<AqTarget>,
    pub mouse: Option<(f32, f32)>,
    pub key_down: Option<(u8, f32)>,
    pub baseline: Vec<i32>,
    pub drag: Option<DragState>,
    pub hold: Option<PlotHold>,
    /// The step of the tour that is shown.
    pub tour: Option<usize>,
    /// The drawing that goes with each compare slot.
    ab_tail: [Vec<u8>; 2],
}

#[derive(Clone, Debug)]
pub struct DragState {
    pub id: String,
    /// Current normalised value of the drag (independent of the host's snapping).
    pub norm: f32,
    /// Last absolute pointer pos, for the unlocked fallback (`moved` instead of `delta`).
    pub last: (f32, f32),
}

impl UiState {
    fn new(start: Vec<i32>, baseline: Vec<i32>, keyboard_open: bool) -> UiState {
        UiState {
            popup: PopupState::default(),
            preset: 0,
            dirty: false,
            bypass_ui: false,
            ab_slot: 0,
            ab: [start.clone(), start.clone()],
            zoom: 0,
            zoom_applied: 1.0,
            tab: 0,
            keyboard_open,
            pressed: None,
            mouse: None,
            key_down: None,
            baseline,
            drag: None,
            hold: None,
            tour: None,
            ab_tail: Default::default(),
        }
    }
}

/// The parameter steps a plugin starts with: preset 0 when the bank is not empty, otherwise the spec defaults. Values
/// are clamped to each parameter's range, so even a hand-built preset cannot leave a host parameter out of range.
fn first_open_steps(spec: &AqSpec, bank: &AqPresetBank) -> Vec<i32> {
    let mut steps = spec.def.start();
    if let Some(p0) = bank.get(0) {
        for (k, slot) in steps.iter_mut().enumerate() {
            if let Some(&s) = p0.steps.get(k) {
                let (lo, hi) = spec.def.settings[k].range;
                *slot = s.clamp(lo, hi);
            }
        }
    }
    steps
}

/// Rebuilds `params.p` with `steps` as the host-visible default values. This is the only public way to change an
/// `IntParam`'s value (nih-plug keeps its setter crate-private), so the editor constructs the parameters instead of
/// writing preset 0 through the host later. The parameters keep the spec's names, ranges and value texts; the
/// persisted state is then rewritten so the saved bytes agree with the new defaults. Returns whether anything
/// changed. Call it only on a fresh `FxParams` (before the audio side can see it).
fn rebase_defaults(params: &mut FxParams, spec: &AqSpec, steps: &[i32]) -> bool {
    let values: Vec<i32> = spec
        .def
        .settings
        .iter()
        .enumerate()
        .map(|(k, s)| steps.get(k).copied().unwrap_or(s.start).clamp(s.range.0, s.range.1))
        .collect();
    if params.p.iter().zip(&values).all(|(p, v)| p.value() == *v) {
        return false;
    }
    let old = std::mem::replace(&mut params.p, Vec::with_capacity(values.len()));
    drop(old);
    let (text, parse) = (spec.def.text, spec.def.parse);
    params.p = spec
        .def
        .settings
        .iter()
        .enumerate()
        .map(|(k, s)| {
            IntParam::new(s.name, values[k], IntRange::Linear { min: s.range.0, max: s.range.1 })
                .with_value_to_string(Arc::new(move |v| text(k, v)))
                .with_string_to_value(Arc::new(move |t| parse(k, t)))
        })
        .collect();
    // A fresh params object has no editor edits; clear any live overrides keyed by the old parameter pointers before
    // the new ones can reuse their addresses, then rewrite the saved state from the new values.
    params.live.clear();
    let state = params.fl_state();
    params.set_raw(state);
    true
}

/// One widget of a control card, as laid out by the last paint (for row / alignment audits and tests).
#[derive(Clone, Debug, PartialEq)]
pub struct WidgetInfo {
    pub id: &'static str,
    /// Index of the card in `FrameInfo::cards`.
    pub card: usize,
    /// Row inside the card (0-based).
    pub row: usize,
    /// First grid column (0-based).
    pub col: usize,
    /// Columns occupied (knobs usually 1, choices/menus as many as their text needs).
    pub span: usize,
    /// The widget's cell in logical px.
    pub rect: Rect,
}

/// Regions computed by the last paint.
#[derive(Clone, Debug, Default)]
pub struct FrameInfo {
    pub hits: Vec<AqHit>,
    pub issues: Vec<String>,
    pub popup_card: Option<Rect>,
    pub popup_visible: usize,
    pub popup_rows: usize,
    pub keys_area: Option<Rect>,
    pub plot: Option<Rect>,
    /// Glass card rectangles of the control cards (logical px, in draw order).
    pub cards: Vec<Rect>,
    /// The visualiser card rectangle when one is drawn (always, with the automatic fallback).
    pub visualizer: Option<Rect>,
    /// The keyboard card rectangle when the instrument keyboard is open.
    pub keyboard: Option<Rect>,
    /// Grid widgets of the control cards (macros and diagnostics are not included).
    pub widgets: Vec<WidgetInfo>,
    /// What moves with the sound: painted again with every picture.
    pub live: Vec<Rect>,
    /// The card of the tour, and what its light falls on.
    pub tour: Option<(Rect, Option<Rect>)>,
}

/// What the window showed after its last paint, so that the next one repaints only what is different.
#[derive(Default)]
pub(crate) struct Shown {
    /// The number left on the canvas ([`Canvas::stamp`]).
    pub stamp: u64,
    /// Everything that moves or recolours the whole window.
    pub whole: u64,
    /// How each control and each key looked, in the order of the last frame's widgets and hits.
    pub parts: Vec<u64>,
}

/// The AQ editor: chrome, presets, A-B, scale, keyboard, popups and real parameter writes for one plugin.
pub struct AqEditor {
    pub spec: &'static AqSpec,
    params: Arc<FxParams>,
    presets: AqPresetBank,
    telemetry: Arc<AqTelemetry>,
    shared: Mutex<Option<Weak<Shared>>>,
    host: Mutex<Option<Arc<dyn GuiContext>>>,
    pub(crate) ui: Mutex<UiState>,
    pub(crate) frame: Mutex<FrameInfo>,
    /// Finished drawings the host has to make an Undo step of.
    edits: Mutex<Vec<String>>,
    pub(crate) shown: Mutex<Shown>,
    /// The parts of a picture that do not move, as they were last painted, and what they were painted for.
    pub(crate) still: crate::paint::Kept,
    /// [`AqEditor::print`] at the last paint of the window.
    painted: std::sync::atomic::AtomicU64,
}

impl std::fmt::Debug for AqEditor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AqEditor").field("spec", &self.spec.name).field("presets", &self.presets.len()).finish()
    }
}

impl AqEditor {
    /// Builds the editor for `spec`. `params` must be the very `Arc<FxParams>` the plugin's audio side reads (the
    /// same one returned by `Plugin::params()`), `presets` any [`AqPresetBank`] (or `Vec<AqPreset>`, `Arc<[AqPreset]>`,
    /// `&[AqPreset]`), `telemetry` the bridge the audio thread writes. Returns an `Arc` ready to be installed in
    /// `Shared::extension` (see [`AqBinding`], which does all of this for you).
    ///
    /// First open is **clean and truthful**: when `params` is still uniquely owned (a freshly built `FxParams`), the
    /// host parameters' defaults are rebased to preset 0 and the saved state is rewritten to match, so the audio, the
    /// host's parameter values, the saved state, the chrome and `is_dirty()` all agree. `AqBinding::new` does this
    /// before sharing the `Arc`; when a caller passes an already shared `Arc<FxParams>` whose values differ from
    /// preset 0, the editor cannot mutate it (nih-plug has no public `IntParam` setter) and truthfully reports preset
    /// 0 as modified instead of pretending it is loaded.
    pub fn new(spec: &'static AqSpec, mut params: Arc<FxParams>, presets: impl Into<AqPresetBank>, telemetry: Arc<AqTelemetry>) -> Arc<AqEditor> {
        if let Err(issues) = spec.validate() {
            debug_assert!(false, "invalid AqSpec `{}`: {issues:?}", spec.name);
        }
        debug_assert_eq!(params.p.len(), spec.params.len(), "{}: FxParams and AqSpec disagree on the parameter count", spec.name);
        let bank = presets.into();
        let baseline = first_open_steps(spec, &bank);
        let mut current: Vec<i32> = params.p.iter().map(|p| p.value()).collect();
        if current != baseline
            && let Some(p) = Arc::get_mut(&mut params)
        {
            rebase_defaults(p, spec, &baseline);
            current = p.p.iter().map(|p| p.value()).collect();
        }
        let mut ui = UiState::new(current, baseline, spec.keyboard);
        // Normally false (the canonical AqBinding path rebases before sharing); true only when a pre-shared params
        // object really differs from preset 0, so the chrome never claims a preset the audio is not playing.
        ui.dirty = spec.steps_differ(&ui.ab[0], &ui.baseline);
        Arc::new(AqEditor {
            spec,
            params,
            presets: bank,
            telemetry,
            shared: Mutex::new(None),
            host: Mutex::new(None),
            ui: Mutex::new(ui),
            frame: Mutex::new(FrameInfo::default()),
            edits: Mutex::default(),
            shown: Mutex::default(),
            still: Mutex::default(),
            painted: Default::default(),
        })
    }

    /// Remote control handle for the shared `Shared` (used to apply the scale control). Called by [`AqBinding::new`];
    /// safe to leave unset in headless tests (the zoom stays a local state).
    pub fn bind_shared(&self, shared: &Arc<Shared>) {
        if let Ok(mut s) = self.shared.lock() { *s = Some(Arc::downgrade(shared)); }
    }

    /// The parameters object the editor writes to (the plugin's own `Arc<FxParams>`).
    pub fn params(&self) -> &Arc<FxParams> { &self.params }

    /// The preset bank.
    pub fn presets(&self) -> &AqPresetBank { &self.presets }

    /// The telemetry bridge.
    pub fn telemetry(&self) -> &Arc<AqTelemetry> { &self.telemetry }

    /// A number for everything the window shows: the sound, the settings, the mouse and what is open.
    fn print(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        self.telemetry.print().hash(&mut h);
        for k in 0..self.params.p.len() { self.params.v(k).hash(&mut h); }
        if self.spec.layout.tool.is_some() { self.tail().hash(&mut h); }
        let ui = self.lock_ui();
        ui.mouse.map(|(x, y)| (x.to_bits(), y.to_bits())).hash(&mut h);
        ui.key_down.map(|(k, _)| k).hash(&mut h);
        ui.hold.as_ref().map(|v| (v.hand, v.at.0.to_bits(), v.at.1.to_bits())).hash(&mut h);
        (ui.popup.scroll, ui.popup.ensure, ui.popup.kind == PopupKind::None, ui.preset, ui.dirty, ui.bypass_ui, ui.ab_slot).hash(&mut h);
        (ui.zoom, ui.tab, ui.keyboard_open, ui.drag.is_some(), ui.pressed.is_some()).hash(&mut h);
        h.finish()
    }

    /// The hits and layout issues of the last paint.
    pub fn frame(&self) -> FrameInfo { self.frame.lock().map(|f| f.clone()).unwrap_or_default() }

    /// Paints the full window into `canvas` (already sized and scaled for the wanted DPI / zoom) with a model reading
    /// the live parameters. This is the headless entry point used by the visual harness and tests; the real editor
    /// calls the same renderer through `Extension::render`.
    pub fn render_view(&self, canvas: &mut Canvas, model: &dyn Model) -> Vec<Hit> {
        crate::paint::render(self, canvas, model, &ViewState::default())
    }

    /// Clickable regions of the last paint (for the visual harness and layout tests).
    pub fn frame_hits(&self) -> Vec<AqHit> { self.frame().hits }

    /// Layout issues of the last paint (text overflow, cards that do not fit, crowded bars). Empty is the goal.
    pub fn render_issues(&self) -> Vec<String> { self.frame().issues }

    /// Centre of the first hit with `target` from the last paint.
    pub fn hit_center(&self, target: &AqTarget) -> Option<(f32, f32)> {
        let f = self.frame();
        f.hits.iter().find(|h| &h.target == target).map(|h| (h.r.cx(), h.r.cy()))
    }

    /// The current parameter steps, as the sound hears them (live edits included).
    pub fn current_steps(&self) -> Vec<i32> {
        (0..self.params.p.len()).map(|k| self.params.v(k)).collect()
    }

    /// Whether the plugin is bypassed (from the power parameter, or the UI-only flag when the spec has none).
    pub fn is_bypassed(&self) -> bool {
        match self.spec.power_param.and_then(|id| self.spec.setting_index(id)) {
            Some(k) => {
                let s = &self.spec.def.settings[k];
                self.params.v(k) > s.range.0
            }
            None => self.ui.lock().map(|u| u.bypass_ui).unwrap_or(false),
        }
    }

    /// Active compare slot (0 = A, 1 = B).
    pub fn active_slot(&self) -> u8 { self.ui.lock().map(|u| u.ab_slot).unwrap_or(0) }

    /// Current scale index (0 = 100 %, 1 = 125 %, 2 = 150 %).
    pub fn scale_index(&self) -> u8 { self.ui.lock().map(|u| u.zoom).unwrap_or(0) }

    /// Current logical zoom (1.0, 1.25 or 1.5).
    pub fn zoom(&self) -> f32 { crate::aq_chrome::SCALES[self.scale_index().min(2) as usize] as f32 / 100.0 }

    /// Active tab index.
    pub fn tab(&self) -> usize { self.ui.lock().map(|u| u.tab).unwrap_or(0) }

    /// Whether the on-screen keyboard is open.
    pub fn keyboard_open(&self) -> bool { self.ui.lock().map(|u| u.keyboard_open).unwrap_or(false) }

    /// Index of the displayed preset.
    pub fn preset_index(&self) -> usize { self.ui.lock().map(|u| u.preset).unwrap_or(0) }

    /// Name of the displayed preset (`None` when the bank is empty and the chrome shows "Default").
    pub fn preset_name(&self) -> Option<String> {
        let ui = self.ui.lock().ok()?;
        self.presets.get(ui.preset).map(|p| p.name.clone())
    }

    /// Marks the preset modified: the chrome then shows `*`. Call this after a host/parameter edit that the automatic
    /// comparison against the applied preset cannot see (it does see every changed parameter step).
    pub fn mark_dirty(&self) { if let Ok(mut ui) = self.ui.lock() { ui.dirty = true; } }

    /// Sets the modified flag explicitly. `false` makes the current parameter values the new clean baseline.
    pub fn set_dirty(&self, dirty: bool) {
        if let Ok(mut ui) = self.ui.lock() {
            if dirty {
                ui.dirty = true;
            } else {
                ui.baseline = self.current_steps();
                ui.dirty = false;
            }
        }
    }

    /// Whether the preset is marked modified.
    pub fn is_dirty(&self) -> bool { self.ui.lock().map(|u| u.dirty).unwrap_or(false) }

    /// Applies preset `index` to all parameters (bypass and HQ included), using the last host context seen by a
    /// pointer event when there is one. Returns false for an out-of-range index.
    pub fn apply_preset(&self, index: usize) -> bool {
        let ctx = self.host.lock().ok().and_then(|h| h.clone());
        let mut ui = self.ui.lock().unwrap_or_else(|e| e.into_inner());
        self.apply_preset_inner(&mut ui, index, ctx.as_ref())
    }

    // ------------------------------------------------------------------------------------------- parameter writes

    fn norm_of_step(spec: &AqSpec, k: usize, step: i32) -> f32 {
        let (lo, hi) = spec.def.settings[k].range;
        if hi > lo { ((step - lo) as f32 / (hi - lo) as f32).clamp(0.0, 1.0) } else { 0.0 }
    }

    fn step_of_norm(spec: &AqSpec, k: usize, norm: f32) -> i32 {
        let (lo, hi) = spec.def.settings[k].range;
        lo + (norm.clamp(0.0, 1.0) * (hi - lo) as f32).round() as i32
    }

    fn begin(&self, ctx: Option<&Arc<dyn GuiContext>>, k: usize) {
        if let Some(ctx) = ctx {
            let setter = ParamSetter::new(&**ctx);
            setter.begin_set_parameter(&self.params.p[k]);
        }
    }

    fn set_norm_only(&self, ctx: Option<&Arc<dyn GuiContext>>, k: usize, norm: f32) {
        let norm = norm.clamp(0.0, 1.0);
        let p = &self.params.p[k];
        if let Some(ctx) = ctx {
            let setter = ParamSetter::new(&**ctx);
            setter.set_parameter_normalized(p, norm);
        }
        // The sound hears the edit at once even when the host only echoes it later (`os_plugkit::live`).
        self.params.live.set(p.as_ptr(), norm);
    }

    fn end(&self, ctx: Option<&Arc<dyn GuiContext>>, k: usize) {
        if let Some(ctx) = ctx {
            let setter = ParamSetter::new(&**ctx);
            setter.end_set_parameter(&self.params.p[k]);
        }
    }

    /// One complete parameter write: begin → set → end, plus the live edit for the audio thread.
    fn write_step(&self, ctx: Option<&Arc<dyn GuiContext>>, k: usize, step: i32) {
        let step = step.clamp(self.spec.def.settings[k].range.0, self.spec.def.settings[k].range.1);
        let norm = Self::norm_of_step(self.spec, k, step);
        self.begin(ctx, k);
        self.set_norm_only(ctx, k, norm);
        self.end(ctx, k);
    }

    /// Shows a step of the tour, or none: the tab of its setting, and the keys for the first of an instrument.
    fn tour_to(&self, ui: &mut UiState, step: Option<usize>) {
        ui.tour = step;
        let Some(at) = step.and_then(|k| crate::tour::of(self.spec.name).get(k)).map(|s| s.at) else { return };
        if at == "-" && step == Some(0) && self.spec.keyboard { ui.keyboard_open = true; }
        if !self.spec.macros.contains(&at)
            && let Some(tab) = (0..self.spec.tabs.len()).find(|t| self.spec.tab_params(*t).contains(&at)) { ui.tab = tab; }
    }

    /// The same for who has no mouse: pictures and tests.
    pub fn show_tour(&self, step: Option<usize>) { self.tour_to(&mut self.lock_ui(), step); }

    fn apply_preset_inner(&self, ui: &mut UiState, index: usize, ctx: Option<&Arc<dyn GuiContext>>) -> bool {
        let Some(preset) = self.presets.get(index).cloned() else { return false };
        // A preset is complete: every parameter (bypass and HQ included) is written, so nothing from the previous
        // state leaks through.
        for k in 0..self.params.p.len() {
            let step = preset.steps.get(k).copied().unwrap_or(self.spec.def.settings[k].start);
            self.write_step(ctx, k, step);
        }
        ui.preset = index;
        ui.baseline = preset.steps.clone();
        ui.dirty = false;
        ui.ab = [preset.steps.clone(), preset.steps.clone()];
        ui.ab_slot = 0;
        true
    }

    fn switch_slot(&self, ui: &mut UiState, slot: u8, ctx: Option<&Arc<dyn GuiContext>>) {
        if ui.ab_slot == slot { return; }
        let cur = self.current_steps();
        ui.ab[ui.ab_slot as usize] = cur;
        ui.ab_tail[ui.ab_slot as usize] = self.tail();
        let target = ui.ab[slot as usize].clone();
        if self.spec.layout.tool.is_some() { self.set_tail(&ui.ab_tail[slot as usize].clone()); }
        for k in 0..target.len().min(self.params.p.len()) {
            self.write_step(ctx, k, target[k]);
        }
        ui.ab_slot = slot;
        ui.dirty = self.spec.steps_differ(&target, &ui.baseline);
    }

    fn copy_a_to_b(&self, ui: &mut UiState, ctx: Option<&Arc<dyn GuiContext>>) {
        if ui.ab_slot == 0 {
            ui.ab[0] = self.current_steps();
        }
        ui.ab[1] = ui.ab[0].clone();
        ui.ab_tail = if ui.ab_slot == 0 { [self.tail(), self.tail()] } else { [ui.ab_tail[0].clone(), ui.ab_tail[0].clone()] };
        if self.spec.layout.tool.is_some() { self.set_tail(&ui.ab_tail[1].clone()); }
        let target = ui.ab[1].clone();
        for k in 0..target.len().min(self.params.p.len()) {
            self.write_step(ctx, k, target[k]);
        }
        ui.ab_slot = 1;
        ui.dirty = self.spec.steps_differ(&target, &ui.baseline);
    }

    fn apply_zoom(&self, ui: &mut UiState, index: u8, ctx: Option<&Arc<dyn GuiContext>>) {
        let index = index.min(2);
        ui.zoom = index;
        let z = crate::aq_chrome::SCALES[index as usize] as f32 / 100.0;
        ui.zoom_applied = z;
        if let Ok(s) = self.shared.lock()
            && let Some(shared) = s.as_ref().and_then(|w| w.upgrade())
        {
            shared.set_ui_scale(z);
            // Best effort: CLAP/VST3 hosts resize the outer window; embedded hosts that follow `editor.size()` /
            // host-link metrics do so on their next tick. The editor backends also resize their own surface.
            if let Some(ctx) = ctx { let _ = ctx.request_resize(); }
        }
    }

    fn read_step(&self, k: usize) -> i32 { self.params.v(k) }

    fn toggle_step(&self, ctx: Option<&Arc<dyn GuiContext>>, k: usize, forward: bool) {
        let (lo, hi) = self.spec.def.settings[k].range;
        let cur = self.read_step(k).clamp(lo, hi);
        let count = hi - lo + 1;
        let next = if forward { lo + (cur - lo + 1) % count } else { lo + (cur - lo - 1).rem_euclid(count) };
        self.write_step(ctx, k, next);
    }

    // ------------------------------------------------------------------------------------------- pointer handling

    fn lock_ui(&self) -> std::sync::MutexGuard<'_, UiState> { self.ui.lock().unwrap_or_else(|e| e.into_inner()) }

    fn remember_host(&self, ctx: Option<&Arc<dyn GuiContext>>) {
        if let Some(ctx) = ctx
            && let Ok(mut h) = self.host.lock()
        {
            *h = Some(ctx.clone());
        }
    }

    fn host_ctx(&self) -> Option<Arc<dyn GuiContext>> { self.host.lock().ok().and_then(|h| h.clone()) }

    /// Logical pointer press (used by `Extension::pointer_down`, tests and the visual harness). Returns true when the
    /// editor consumed the event; right clicks on parameters are left to the generic parameter menu.
    #[allow(clippy::too_many_arguments)]
    pub fn down(&self, x: f32, y: f32, button: Btn, mods: Mods, double: bool, ctx: Option<&Arc<dyn GuiContext>>) -> bool {
        if button == Btn::Left { self.remember_host(ctx); }
        // Use the host context of this event, or the one remembered from earlier events (so clicks with no context —
        // tests, the headless harness — still write real host parameters once the host has been seen).
        let host_owned = ctx.cloned().or_else(|| self.host_ctx());
        let ctx = host_owned.as_ref();
        let mut ui = self.lock_ui();
        let frame = self.frame();
        // Popup overlay intercepts everything while open.
        if ui.popup.kind != PopupKind::None {
            if button != Btn::Left {
                ui.popup = PopupState::default();
                return true;
            }
            let hit = frame.hits.iter().rev().find(|h| h.r.contains(x, y)).cloned();
            match hit.map(|h| h.target) {
                Some(AqTarget::PresetRow(i)) => {
                    self.apply_preset_inner(&mut ui, i, ctx);
                    ui.popup = PopupState::default();
                }
                Some(AqTarget::ChoiceRow { param, value }) => {
                    if let Some(k) = self.spec.param_index(&param) { self.write_step(ctx, k, value); ui.dirty = true; }
                    ui.popup = PopupState::default();
                }
                Some(AqTarget::PopupClose) => ui.popup = PopupState::default(),
                Some(AqTarget::PopupDismiss) => {
                    // Clicking the preset pill again closes; clicking outside the card closes; inside the card keeps.
                    let inside = frame.popup_card.is_some_and(|c| c.contains(x, y));
                    let pill = frame.hits.iter().find(|h| h.target == AqTarget::PresetOpen).is_some_and(|h| h.r.contains(x, y));
                    if !inside || pill { ui.popup = PopupState::default(); }
                }
                _ => {
                    if let Some(c) = frame.popup_card {
                        if !c.contains(x, y) { ui.popup = PopupState::default(); }
                    } else {
                        ui.popup = PopupState::default();
                    }
                }
            }
            return true;
        }
        let Some(hit) = frame.hits.iter().rev().find(|h| h.r.contains(x, y)).cloned() else {
            if self.spec.layout.tool.is_none() || !frame.plot.is_some_and(|p| p.contains(x, y)) { return false; }
            let mut hold = PlotHold { at: (x, y), hand: [-1; 4], before: self.params.raw_copy(), open: Vec::new() };
            if button != Btn::Left {
                let taken = self.act(&mut ui, &mut hold, AqMouse::Menu, mods, ctx);
                self.done(&hold, ctx);
                return taken;
            }
            self.act(&mut ui, &mut hold, AqMouse::Press { double }, mods, ctx);
            ui.hold = Some(hold);
            return true;
        };
        // Right / middle click on a parameter control is not an edit: leave the event to the generic `FxEditor`, which
        // opens its real parameter menu (reset, copy/paste, type-in, automation) from the `Target` hits the paint
        // publishes for knobs, choices, switches, menus, diagnostics and the HQ button. Only a left click toggles a
        // switch, picks a choice segment or opens the choice popup; keys never play on a non-left click either.
        if button != Btn::Left
            && matches!(
                &hit.target,
                AqTarget::Param(_)
                    | AqTarget::ParamStep(..)
                    | AqTarget::Diagnostic(_)
                    | AqTarget::ChoiceOpen(_)
                    | AqTarget::Hq
                    | AqTarget::Key(_)
            )
        {
            return false;
        }
        match hit.target {
            AqTarget::Power => {
                if let Some(id) = self.spec.power_param
                    && let Some(k) = self.spec.param_index(id)
                {
                    let (lo, hi) = self.spec.def.settings[k].range;
                    let cur = self.read_step(k);
                    let next = if cur > lo + 0 { lo } else { (lo + 1).min(hi) };
                    self.write_step(ctx, k, next);
                } else {
                    ui.bypass_ui = !ui.bypass_ui;
                }
                true
            }
            AqTarget::PresetPrev | AqTarget::PresetNext => {
                let n = self.presets.len();
                if n == 0 { return true; }
                let cur = ui.preset.min(n - 1);
                let next = if hit.target == AqTarget::PresetPrev { (cur + n - 1) % n } else { (cur + 1) % n };
                self.apply_preset_inner(&mut ui, next, ctx);
                true
            }
            AqTarget::PresetOpen => {
                if self.presets.is_empty() && ui.popup.kind == PopupKind::None {
                    // Still show the popup ("No presets") so the control never feels dead; toggling closes it.
                }
                ui.popup = if ui.popup.kind == PopupKind::Presets {
                    PopupState::default()
                } else {
                    PopupState { kind: PopupKind::Presets, scroll: 0, ensure: true }
                };
                true
            }
            AqTarget::AbA => { self.switch_slot(&mut ui, 0, ctx); true }
            AqTarget::AbB => { self.switch_slot(&mut ui, 1, ctx); true }
            AqTarget::AbCopy => { self.copy_a_to_b(&mut ui, ctx); true }
            AqTarget::Hq => {
                if let Some(id) = self.spec.hq_param
                    && let Some(k) = self.spec.param_index(id)
                {
                    let (lo, hi) = self.spec.def.settings[k].range;
                    let cur = self.read_step(k);
                    // Cycle through every oversampling step (1× → 2× → 4× → 1×, or Off → On → Off for two states).
                    let next = if cur >= hi { lo } else { (cur + 1).clamp(lo, hi) };
                    self.write_step(ctx, k, next);
                    ui.dirty = true;
                }
                true
            }
            AqTarget::Scale(i) => { self.apply_zoom(&mut ui, i as u8, ctx); true }
            AqTarget::ScaleCycle => {
                let next = (ui.zoom + 1) % 3;
                self.apply_zoom(&mut ui, next, ctx);
                true
            }
            AqTarget::KeyboardToggle => { ui.keyboard_open = !ui.keyboard_open; true }
            AqTarget::Tour(does) => {
                use crate::tour::{Button, Step};
                if button != Btn::Left { return true; }
                let (steps, at) = (crate::tour::of(self.spec.name), ui.tour.unwrap_or(0));
                match does {
                    Button::Begin => { let to = if ui.tour.is_some() { None } else { Some(0) }; self.tour_to(&mut ui, to); }
                    Button::Next => self.tour_to(&mut ui, (at + 1 < steps.len()).then_some(at + 1)),
                    Button::Back => self.tour_to(&mut ui, Some(at.saturating_sub(1))),
                    Button::Load => if let Some(k) = steps.get(at).and_then(Step::preset).and_then(|n| self.presets.iter().position(|p| p.name == n)) { self.apply_preset_inner(&mut ui, k, ctx); },
                    Button::End => ui.tour = None,
                    Button::Card => {}
                }
                true
            }
            AqTarget::Tab(i) => { ui.tab = i; true }
            AqTarget::Param(id) => {
                let Some(k) = self.spec.param_index(&id) else { return true };
                if button != Btn::Left { return false; }
                if double {
                    let start = self.spec.def.settings[k].start;
                    self.write_step(ctx, k, start);
                    ui.dirty = true;
                    ui.pressed = None;
                    ui.drag = None;
                    return true;
                }
                let norm = Self::norm_of_step(self.spec, k, self.read_step(k));
                self.begin(ctx, k);
                ui.drag = Some(DragState { id: id.clone(), norm, last: (x, y) });
                ui.pressed = Some(AqTarget::Param(id));
                ui.mouse = Some((x, y));
                true
            }
            AqTarget::ParamStep(id, value) => {
                if let Some(k) = self.spec.param_index(&id) {
                    self.write_step(ctx, k, value);
                    ui.dirty = true;
                }
                true
            }
            AqTarget::Diagnostic(id) => {
                if let Some(k) = self.spec.param_index(&id) {
                    self.toggle_step(ctx, k, true);
                    ui.dirty = true;
                }
                true
            }
            AqTarget::ChoiceOpen(id) => {
                ui.popup = PopupState { kind: PopupKind::Choice(id), scroll: 0, ensure: true };
                true
            }
            AqTarget::Key(_) => {
                let Some(area) = frame.keys_area else { return false };
                let Some((note, vel)) = crate::aq_chrome::key_at(area, self.spec.layout.key_range, x, y) else { return false };
                self.telemetry.key_down(note, vel);
                self.telemetry.set_velocity(note, vel);
                ui.key_down = Some((note, vel));
                true
            }
            _ => true,
        }
    }

    /// The tool's own bytes in the saved state.
    pub fn tail(&self) -> Vec<u8> {
        let mut raw = self.params.raw_copy();
        raw.drain(..lemon_small_fx::params::state_len(self.spec.def).min(raw.len()));
        raw
    }

    fn set_tail(&self, tail: &[u8]) {
        let mut raw = self.params.raw_copy();
        raw.truncate(lemon_small_fx::params::state_len(self.spec.def));
        raw.extend_from_slice(tail);
        self.params.set_raw(raw);
    }

    /// Lets the tool answer the mouse. True when it changed something.
    fn act(&self, ui: &mut UiState, hold: &mut PlotHold, mouse: AqMouse, mods: Mods, ctx: Option<&Arc<dyn GuiContext>>) -> bool {
        let (Some(tool), Some(plot)) = (self.spec.layout.tool, self.frame().plot) else { return false };
        hold.at = (hold.at.0.clamp(plot.x, plot.right()), hold.at.1.clamp(plot.y, plot.bottom()));
        let before = self.tail();
        let mut tail = before.clone();
        let model = AqModel::new(self.spec, &self.params);
        let mut act = AqAct { mouse, x: hold.at.0, y: hold.at.1, mods, plot, model: &model, telemetry: &self.telemetry, file: None, tail: &mut tail, hand: &mut hold.hand, set: Vec::new(), tab: ui.tab, play: None };
        (tool.act)(&mut act);
        ui.tab = act.tab;
        let (set, play) = (act.set, act.play);
        if let Some((key, velocity)) = play {
            match ui.key_down {
                Some((held, _)) if held == key && mouse == AqMouse::Drag => {}
                Some(_) if mouse == AqMouse::Drag => self.telemetry.key_slide(key, velocity),
                _ => self.telemetry.key_down(key, velocity),
            }
            self.telemetry.set_velocity(key, velocity);
            ui.key_down = Some((key, velocity));
        }
        for (id, step) in &set {
            let Some(k) = self.spec.param_index(id) else { continue };
            if matches!(mouse, AqMouse::Press { .. } | AqMouse::Drag) {
                if !hold.open.contains(&k) {
                    self.begin(ctx, k);
                    hold.open.push(k);
                }
                let (lo, hi) = self.spec.def.settings[k].range;
                self.set_norm_only(ctx, k, Self::norm_of_step(self.spec, k, (*step).clamp(lo, hi)));
            } else {
                self.write_step(ctx, k, *step);
            }
        }
        if tail != before { self.set_tail(&tail); }
        let changed = tail != before || !set.is_empty();
        ui.dirty |= changed;
        changed
    }

    /// A drawing is finished: the host makes one Undo step of it.
    fn done(&self, hold: &PlotHold, ctx: Option<&Arc<dyn GuiContext>>) {
        hold.open.iter().for_each(|k| self.end(ctx, *k));
        if self.params.raw_copy() == hold.before { return; }
        let hex: String = hold.before.iter().map(|b| format!("{b:02x}")).collect();
        let patch = format!("{{\"fields\":{{\"{}\":\"\\\"{hex}\\\"\"}}}}", lemon_small_fx::params::STATE_FIELD);
        if let Ok(mut edits) = self.edits.lock() { edits.push(patch); }
    }

    /// How far a drag goes up: a knob by its height, a slider to the right as well.
    fn travel(spec: &AqSpec, id: &str, dx: f32, dy: f32) -> f32 {
        let slider = spec.layout.cards.iter().any(|c| c.sliders && c.params.contains(&id));
        if slider { dx - dy } else { -dy }
    }

    /// Pointer movement of a drag (incremental pixels; fine with Shift or Ctrl).
    fn apply_drag(&self, ui: &mut UiState, dx: f32, dy: f32, mods: Mods) -> bool {
        if let Some(mut hold) = ui.hold.take() {
            hold.at = (hold.at.0 + dx, hold.at.1 + dy);
            self.act(ui, &mut hold, AqMouse::Drag, mods, self.host_ctx().as_ref());
            ui.hold = Some(hold);
            return true;
        }
        let Some(drag) = ui.drag.as_mut() else { return false };
        let Some(k) = self.spec.param_index(&drag.id) else { return false };
        let fine = mods.shift || mods.ctrl;
        let delta = Self::travel(self.spec, &drag.id, dx, dy) * if fine { FINE } else { 1.0 } / KNOB_PX;
        drag.norm = (drag.norm + delta).clamp(0.0, 1.0);
        let norm = drag.norm;
        let step = Self::step_of_norm(self.spec, k, norm);
        let ctx = self.host_ctx();
        // During a drag we keep the host gesture open (begun on pointer down) and only set values.
        self.set_norm_only(ctx.as_ref(), k, Self::norm_of_step(self.spec, k, step));
        ui.dirty = true;
        true
    }

    /// Ends a drag or a held key. Returns true when something was released.
    pub fn up(&self, _btn: Btn, ctx: Option<&Arc<dyn GuiContext>>) -> bool {
        let mut ui = self.lock_ui();
        let mut handled = false;
        if let Some(drag) = ui.drag.take() {
            if let Some(k) = self.spec.param_index(&drag.id) {
                let ctx = ctx.cloned().or_else(|| self.host_ctx());
                self.end(ctx.as_ref(), k);
            }
            ui.pressed = None;
            handled = true;
        }
        if let Some(mut hold) = ui.hold.take() {
            let mods = Mods { ctrl: false, shift: false, alt: false };
            let host = ctx.cloned().or_else(|| self.host_ctx());
            self.act(&mut ui, &mut hold, AqMouse::Release, mods, host.as_ref());
            self.done(&hold, host.as_ref());
            handled = true;
        }
        if ui.key_down.take().is_some() {
            self.telemetry.key_up();
            handled = true;
        }
        handled
    }

    /// Direct click at logical coordinates (press + release) with no host context; used by tests and the renderer.
    pub fn click_at(&self, x: f32, y: f32) -> bool {
        let mods = Mods { ctrl: false, shift: false, alt: false };
        let hit = self.down(x, y, Btn::Left, mods, false, None);
        self.up(Btn::Left, None);
        hit
    }

    /// Clicks the centre of the first hit region for `target`. Returns false when the target is not on screen.
    pub fn click_target(&self, target: &AqTarget) -> bool {
        let Some((x, y)) = self.hit_center(target) else { return false };
        self.click_at(x, y)
    }

    /// Double-clicks the centre of `target` (knob reset).
    pub fn double_click_target(&self, target: &AqTarget) -> bool {
        let Some((x, y)) = self.hit_center(target) else { return false };
        let mods = Mods { ctrl: false, shift: false, alt: false };
        let hit = self.down(x, y, Btn::Left, mods, true, None);
        self.up(Btn::Left, None);
        hit
    }

    /// Drags the knob `target` upward by `dy` logical px (`fine` = Shift/Ctrl). Returns false when not on screen.
    pub fn drag_target(&self, target: &AqTarget, dy: f32, fine: bool) -> bool {
        let Some((x, y)) = self.hit_center(target) else { return false };
        let mods = Mods { ctrl: false, shift: fine, alt: false };
        if !self.down(x, y, Btn::Left, mods, false, None) { return false; }
        let ctx = self.host_ctx();
        {
            let mut ui = self.lock_ui();
            let _ = self.apply_drag(&mut ui, 0.0, -dy, mods);
        }
        let _ = ctx;
        self.up(Btn::Left, None);
        true
    }

    /// Wheel over `target`'s centre (`notches` > 0 = up).
    pub fn wheel_target(&self, target: &AqTarget, notches: f32) -> bool {
        let Some((x, y)) = self.hit_center(target) else { return false };
        self.wheel(x, y, notches)
    }
}

/// Extension implementation: the hooks `FxEditor` / `Logic` call.
impl Extension for AqEditor {
    fn animation_interval(&self) -> Duration { Duration::from_millis(30) }
    /// A silent plug-in that nobody touches is not painted again and again.
    fn animation_pending(&self) -> bool {
        self.telemetry.sounding() || self.print() != self.painted.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn render(&self, canvas: &mut Canvas, model: &dyn Model, state: &ViewState, _hint: &str) -> Option<Vec<Hit>> {
        // Taken before the paint: what changes meanwhile is painted next time.
        self.painted.store(self.print(), std::sync::atomic::Ordering::Relaxed);
        Some(crate::paint::render(self, canvas, model, state))
    }

    fn pointer_down(&self, x: f32, y: f32, button: Btn, mods: Mods, double: bool, context: Option<&Arc<dyn GuiContext>>) -> bool {
        self.down(x, y, button, mods, double, context)
    }

    fn accepts_files(&self) -> bool { self.spec.layout.files && self.spec.layout.tool.is_some() }

    fn file_dropped(&self, path: &std::path::Path) {
        let (Some(tool), Some(plot)) = (self.spec.layout.tool, self.frame().plot) else { return };
        let mut hold = PlotHold { at: (plot.cx(), plot.cy()), hand: [-1; 4], before: self.params.raw_copy(), open: Vec::new() };
        let (model, old, tab) = (AqModel::new(self.spec, &self.params), self.tail(), self.lock_ui().tab);
        let mut tail = old.clone();
        let mut act = AqAct {
            mouse: AqMouse::Release, x: hold.at.0, y: hold.at.1, mods: Mods { ctrl: false, shift: false, alt: false }, plot, model: &model, telemetry: &self.telemetry, file: Some(path), tail: &mut tail, hand: &mut hold.hand, set: Vec::new(), tab,
            play: None,
        };
        (tool.act)(&mut act);
        let set = std::mem::take(&mut act.set);
        if tail != old { self.set_tail(&tail); }
        let ctx = self.host_ctx();
        for (id, step) in set {
            if let Some(k) = self.spec.param_index(id) { self.write_step(ctx.as_ref(), k, step); }
        }
        self.done(&hold, ctx.as_ref());
        self.lock_ui().dirty = true;
    }

    fn take_state_edits(&self) -> Vec<String> { self.edits.lock().map(|mut e| std::mem::take(&mut *e)).unwrap_or_default() }

    fn moved(&self, x: f32, y: f32) -> bool {
        let mut ui = self.lock_ui();
        ui.mouse = Some((x, y));
        if let Some((ax, ay)) = ui.hold.as_ref().map(|h| h.at) {
            return self.apply_drag(&mut ui, x - ax, y - ay, Mods { ctrl: false, shift: false, alt: false });
        }
        // Fallback for hosts / tests that report an unlocked drag as absolute moves.
        if let Some(drag) = ui.drag.as_mut() {
            let (dx, dy) = (x - drag.last.0, y - drag.last.1);
            drag.last = (x, y);
            // Apply incremental travel through the same path as drag_delta (without extra fine).
            let Some(k) = self.spec.param_index(&drag.id) else { return true };
            let delta = Self::travel(self.spec, &drag.id, dx, dy) / KNOB_PX;
            drag.norm = (drag.norm + delta).clamp(0.0, 1.0);
            let norm = drag.norm;
            let step = Self::step_of_norm(self.spec, k, norm);
            let ctx = self.host_ctx();
            self.set_norm_only(ctx.as_ref(), k, Self::norm_of_step(self.spec, k, step));
            ui.dirty = true;
            return true;
        }
        // Slide the held on-screen key onto another key.
        if let Some((held, _)) = ui.key_down {
            let frame = self.frame();
            if let Some(area) = frame.keys_area
                && let Some((note, vel)) = crate::aq_chrome::key_at(area, self.spec.layout.key_range, x, y)
                && note != held
            {
                self.telemetry.key_slide(note, vel);
                self.telemetry.set_velocity(note, vel);
                ui.key_down = Some((note, vel));
                return true;
            }
        }
        false
    }

    fn drag_delta(&self, dx: f32, dy: f32, mods: Mods) -> bool {
        let mut ui = self.lock_ui();
        self.apply_drag(&mut ui, dx, dy, mods)
    }

    fn release(&self, context: Option<&Arc<dyn GuiContext>>) -> bool { self.up(Btn::Left, context) }

    fn dragging(&self) -> bool {
        let ui = self.lock_ui();
        ui.drag.is_some() || ui.key_down.is_some() || ui.hold.is_some()
    }

    fn wheel(&self, x: f32, y: f32, notches: f32) -> bool {
        if !notches.is_finite() || notches == 0.0 { return false; }
        let mut ui = self.lock_ui();
        let frame = self.frame();
        let ctx = self.host_ctx();
        // Popup open: wheel scrolls the list.
        if ui.popup.kind != PopupKind::None {
            let step = notches.abs().ceil() as usize;
            ui.popup.scroll = if notches > 0.0 { ui.popup.scroll.saturating_sub(step) } else { ui.popup.scroll.saturating_add(step) };
            return true;
        }
        // Scrolling turns nothing by accident.
        if !lemon_small_fx::control_input::turning() { return false; }
        let Some(hit) = frame.hits.iter().rev().find(|h| h.r.contains(x, y)).cloned() else {
            if self.spec.layout.tool.is_none() || !frame.plot.is_some_and(|p| p.contains(x, y)) { return false; }
            let mut hold = PlotHold { at: (x, y), hand: [-1; 4], before: self.params.raw_copy(), open: Vec::new() };
            let mods = Mods { ctrl: false, shift: false, alt: false };
            let moved = self.act(&mut ui, &mut hold, AqMouse::Wheel(notches), mods, ctx.as_ref());
            self.done(&hold, ctx.as_ref());
            return moved;
        };
        match hit.target {
            AqTarget::Param(id) => {
                let Some(k) = self.spec.param_index(&id) else { return true };
                let (lo, hi) = self.spec.def.settings[k].range;
                let range = hi - lo;
                let step = if range > 128 { (range as f32 / 128.0).round().max(1.0) as i32 } else { 1 };
                let cur = self.read_step(k);
                let next = (cur + notches.signum() as i32 * step).clamp(lo, hi);
                if next != cur {
                    self.write_step(ctx.as_ref(), k, next);
                    ui.dirty = true;
                }
                true
            }
            AqTarget::ParamStep(id, _) | AqTarget::Diagnostic(id) => {
                if let Some(k) = self.spec.param_index(&id) {
                    self.toggle_step(ctx.as_ref(), k, notches > 0.0);
                    ui.dirty = true;
                }
                true
            }
            AqTarget::PresetOpen | AqTarget::PresetPrev | AqTarget::PresetNext => {
                let n = self.presets.len();
                if n == 0 { return true; }
                let cur = ui.preset.min(n - 1);
                let next = if notches > 0.0 { (cur + n - 1) % n } else { (cur + 1) % n };
                self.apply_preset_inner(&mut ui, next, ctx.as_ref());
                true
            }
            _ => false,
        }
    }

    fn editor_closed(&self) {
        let mut ui = self.lock_ui();
        if ui.drag.take().is_some() {
            if let Some(k) = ui.pressed.as_ref().and_then(|t| match t { AqTarget::Param(id) => self.spec.param_index(id), _ => None }) {
                let ctx = self.host_ctx();
                self.end(ctx.as_ref(), k);
            }
            ui.pressed = None;
        }
        if ui.key_down.take().is_some() { self.telemetry.key_up(); }
        ui.popup = PopupState::default();
    }

    fn paint(&self, _canvas: &mut Canvas, _model: &dyn Model) {}
    fn click(&self, x: f32, y: f32, context: Option<&Arc<dyn GuiContext>>) -> bool {
        let mods = Mods { ctrl: false, shift: false, alt: false };
        self.down(x, y, Btn::Left, mods, false, context)
    }
}

/// Everything a plugin wrapper needs: the shared parameters, the shared `Shared` (with the editor installed), the
/// editor handle and the telemetry bridge.
///
/// ```ignore
/// pub struct MyPlugin { binding: AqBinding, synth: Option<MyDsp> }
/// impl Default for MyPlugin {
///     fn default() -> Self {
///         MyPlugin { binding: AqBinding::new(&AQ, AqPresetBank::from_entries(&AQ, PRESETS)), synth: None }
///     }
/// }
/// impl Plugin for MyPlugin {
///     fn params(&self) -> Arc<dyn Params> { self.binding.params.clone() }
///     fn editor(&mut self, _: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> { Some(self.binding.editor_box()) }
///     fn process(&mut self, buffer: &mut Buffer, _: &mut AuxiliaryBuffers, _: &mut impl ProcessContext<Self>) -> ProcessStatus {
///         let steps = self.binding.steps(); // live-aware: editor edits are heard at once
///         // ... run DSP with steps, then:
///         self.binding.telemetry.observe_output(left, right);
///         self.binding.telemetry.set_reduction_db(gr_db);
///         ProcessStatus::KeepAlive
///     }
/// }
/// ```
pub struct AqBinding {
    pub spec: &'static AqSpec,
    pub params: Arc<FxParams>,
    pub shared: Arc<Shared>,
    pub editor: Arc<AqEditor>,
    pub telemetry: Arc<AqTelemetry>,
}

impl AqBinding {
    /// Creates the `Arc<FxParams>`, the `Arc<AqTelemetry>`, the `Arc<AqEditor>` and the `Arc<Shared>` with
    /// `extension = Some(editor)`, and wires the editor's scale control to `Shared::ui_scale`.
    pub fn new(spec: &'static AqSpec, presets: impl Into<AqPresetBank>) -> AqBinding {
        let bank: AqPresetBank = presets.into();
        // First open plays preset 0: rebase the freshly built host parameters *before* the Arc is shared with the
        // audio side / host / editor, then persist the same values in the saved state.
        let mut params = FxParams::new(spec.def);
        let first = first_open_steps(spec, &bank);
        rebase_defaults(&mut params, spec, &first);
        let params = Arc::new(params);
        let telemetry = Arc::new(AqTelemetry::default());
        let editor = AqEditor::new(spec, params.clone(), bank, telemetry.clone());
        let shared = Arc::new(Shared { extension: Some(editor.clone()), ..Shared::default() });
        editor.bind_shared(&shared);
        AqBinding { spec, params, shared, editor, telemetry }
    }

    /// The host editor object to return from `Plugin::editor`: the existing `FxEditor` with the AQ editor installed
    /// as its extension.
    pub fn editor_box(&self) -> Box<dyn aquila_synths::nih_plug::prelude::Editor> {
        Box::new(FxEditor::new(self.spec.def, self.params.clone(), self.shared.clone()))
    }

    /// The current parameter steps, as the sound hears them (editor edits included, lock-free).
    pub fn steps(&self) -> Vec<i32> { (0..self.params.p.len()).map(|k| self.params.v(k)).collect() }

    /// A `Model` reading the live parameters, for custom draw hooks / headless rendering.
    pub fn model(&self) -> AqModel<'_> { AqModel::new(self.spec, &self.params) }

    /// Applies preset `index` through the editor (all parameters, live edits + last host context if any).
    pub fn apply_preset(&self, index: usize) -> bool { self.editor.apply_preset(index) }
}
