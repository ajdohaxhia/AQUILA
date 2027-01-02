// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! The frozen per-plugin declaration: metadata, layout template and hooks. A plugin author writes only a `PARAMS`
//! table plus an [`AqSpec`] (usually through [`aq_spec!`](crate::aq_spec)) and gets the full AQ chrome, controls,
//! presets, A/B, bypass, scaling and keyboard with no per-plugin chrome code.

use aquila_fx::control::Param;
use aquila_fx::aq_chrome::{self, AqFamily, AqSize};

/// Family alias (the palette and accent pair live in `aquila_fx::aq_chrome`).
pub type Family = AqFamily;
/// Size-class alias.
pub type SizeClass = AqSize;

/// Parameter ids the editor always shows as high-visibility diagnostics (`Delta`, `Listen`, `Solo`, `Mute`), in
/// amber / coral. `AqSpec::diagnostics` adds to this list.
pub const DEFAULT_DIAGNOSTICS: &[&str] = &["delta", "listen", "solo", "mute"];

/// How the body of the editor is arranged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Template {
    /// Visualiser card on top, control cards below (FX default).
    Stacked,
    /// Visualiser on the left, control cards on the right (flagship EQ / metering).
    Split,
    /// Easy View macro row, tabs, controls + optional visualiser, keyboard at the foot.
    Instrument,
    /// A picture of the instrument from edge to edge, that plays and is played; one desk of controls below; the keys.
    Stage,
}

/// Which real-signal graph the main card shows. Every AQ plugin shows a visualiser: `None` is the automatic
/// fallback — the editor substitutes [`Visualizer::auto`] (meter for effects, oscilloscope for instruments) so no
/// plugin ever has an empty visualiser card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visualizer {
    /// Automatic: family fallback (`Meter` for effects, `Scope` for instruments). Never draws a blank card.
    None,
    /// Stereo output meter with input ghosts, clip indication and GR bar.
    Meter,
    /// Scrolling input-level / gain-reduction trace.
    Trace,
    /// Oscilloscope from the audio-thread sample ring.
    Scope,
    /// Log-spaced spectrum bars from the audio-thread bins.
    Spectrum,
    /// EQ response curve computed from the band parameters, with live spectrum behind it.
    EqCurve,
}

impl Visualizer {
    /// The family-appropriate real visualiser used whenever a layout asks for [`Visualizer::None`].
    pub const fn auto(family: Family) -> Visualizer {
        match family {
            Family::Piano | Family::Keys | Family::Drums | Family::Bass | Family::Strings | Family::Guitar
            | Family::World | Family::Vocal | Family::Mello | Family::Synth | Family::Workstation => Visualizer::Scope,
            _ => Visualizer::Meter,
        }
    }
}

/// A floating readout pill in the visualiser card. Values come from [`crate::AqTelemetry`] or from a parameter's
/// formatted value text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Readout {
    /// No pill at all: the picture says it already.
    Nothing,
    /// Gain reduction in dB (only when > 0.05 dB).
    Gr,
    /// Output peak in dBFS.
    OutLevel,
    /// Input peak in dBFS.
    InLevel,
    /// Loudness in LUFS (hidden until `set_loudness` provides it).
    Lufs,
    /// True peak in dBTP (hidden until `set_loudness` provides it).
    TruePeak,
    /// Stereo correlation.
    Correlation,
    /// A parameter's current value text with its name as the badge label (e.g. `FREQ 1.20 kHz`).
    Param(&'static str),
}

/// A card of the automatic control grid.
#[derive(Clone, Copy, Debug)]
pub struct AqCard {
    /// Card heading (empty: no heading).
    pub title: &'static str,
    /// Parameter ids shown in this card, in order. Diagnostics, macros, power and HQ are always excluded from the
    /// grid and shown by the chrome / Easy View row instead.
    pub params: &'static [&'static str],
    /// Columns for this card (0 = automatic, balanced to the available width).
    pub columns: u8,
    /// Its numbers are low sliders instead of knobs: for a table with many rows.
    pub sliders: bool,
}

impl AqCard {
    /// A card with `title` and `params`; columns are chosen automatically.
    pub const fn new(title: &'static str, params: &'static [&'static str]) -> AqCard { AqCard { title, params, columns: 0, sliders: false } }
    /// Override the number of grid columns for this card.
    pub const fn columns(mut self, columns: u8) -> AqCard { self.columns = columns; self }
    /// Draw this card's numbers as low sliders instead of knobs.
    pub const fn sliders(mut self) -> AqCard { self.sliders = true; self }
}

/// A tab of the control area (instruments use `Edit` / `Mod` / `FX`; FX may use any tabs).
#[derive(Clone, Copy, Debug)]
pub struct AqTab {
    pub name: &'static str,
    pub params: &'static [&'static str],
}

impl AqTab {
    pub const fn new(name: &'static str, params: &'static [&'static str]) -> AqTab { AqTab { name, params } }
}

/// The biquad family of an [`EqBand`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EqKind {
    Peaking,
    LowShelf,
    HighShelf,
    LowPass,
    HighPass,
}

/// One band of a parameter-driven EQ response curve (`Visualizer::EqCurve`). `freq`, `gain` and `q` are parameter ids;
/// `gain`/`q` may be empty for filter kinds that do not use them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EqBand {
    pub kind: EqKind,
    pub freq: &'static str,
    pub gain: &'static str,
    pub q: &'static str,
}

impl EqBand {
    pub const fn peaking(freq: &'static str, gain: &'static str, q: &'static str) -> EqBand {
        EqBand { kind: EqKind::Peaking, freq, gain, q }
    }
    pub const fn low_shelf(freq: &'static str, gain: &'static str) -> EqBand {
        EqBand { kind: EqKind::LowShelf, freq, gain, q: "" }
    }
    pub const fn high_shelf(freq: &'static str, gain: &'static str) -> EqBand {
        EqBand { kind: EqKind::HighShelf, freq, gain, q: "" }
    }
    pub const fn low_pass(freq: &'static str, q: &'static str) -> EqBand {
        EqBand { kind: EqKind::LowPass, freq, gain: "", q }
    }
    pub const fn high_pass(freq: &'static str, q: &'static str) -> EqBand {
        EqBand { kind: EqKind::HighPass, freq, gain: "", q }
    }
}

/// A conditional-control rule: the control of parameter `param` is visibly attenuated (label, value, arc / pill at
/// [`crate::aq_chrome::CONTROL_DIM`]) while `depends_on`'s integer step equals `equals_step`. The control remains
/// fully operable (clicks, drags, wheel and the host parameter are unchanged).
///
/// Example: `AqDimRule::when("division", "sync", 0)` dims `Division` while `Sync` is `Free` (step 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AqDimRule {
    /// Parameter id of the control to attenuate.
    pub param: &'static str,
    /// Parameter id whose step controls the attenuation.
    pub depends_on: &'static str,
    /// The step of `depends_on` at which `param` is dimmed.
    pub equals_step: i32,
}

impl AqDimRule {
    /// A rule dimming `param` while `depends_on` stands on `equals_step`.
    pub const fn when(param: &'static str, depends_on: &'static str, equals_step: i32) -> AqDimRule {
        AqDimRule { param, depends_on, equals_step }
    }
}

/// Layout hooks: everything a worker can customise without writing chrome code.
///
/// Defaults are produced by [`AqLayout::stacked`], [`AqLayout::split`], [`AqLayout::rack`] and
/// [`AqLayout::instrument`] and tweaked with the `with_*` builders (all `const`).
#[derive(Clone, Copy, Debug)]
pub struct AqLayout {
    pub template: Template,
    pub visualizer: Visualizer,
    /// Columns of the automatic control grid (0 = automatic: balanced to the card width; clamped so text never clips).
    pub columns: u8,
    /// Left share of the visualiser in `Template::Split` (0.30..0.62).
    pub split: f32,
    /// Readout pills. Empty = family default (see [`AqLayout::default_readouts`]).
    pub readouts: &'static [Readout],
    /// Keyboard range, inclusive MIDI notes (e.g. `(36, 84)` = C2..C6). Only used when the spec has a keyboard.
    pub key_range: (u8, u8),
    /// Explicit control cards (FX). Empty = one automatic card per tab with parameter order.
    pub cards: &'static [AqCard],
    /// Optional custom visualiser draw hook: it receives the plot rectangle and draws instead of the built-in
    /// visualiser. The card, readouts, diagnostics and controls are still drawn by the template.
    pub custom: Option<fn(&mut crate::editor::AqPaint)>,
    /// Bands used by `Visualizer::EqCurve` (empty = flat 0 dB line until a custom hook draws).
    pub eq_bands: &'static [EqBand],
    /// Optional visualiser title override (empty = automatic title from the visualiser kind, e.g. `OUTPUT`,
    /// `WAVEFORM`, `RESPONSE`). Custom visualisers use this for their plot caption.
    pub title: &'static str,
    /// Conditional controls: controls attenuated (but still operable) while another parameter stands on a step.
    pub dim_when: &'static [AqDimRule],
    /// Pages that are numbered are there only up to a number that a setting tells: its step and so many more. A compressor with
    /// four bands has no page for its fifth.
    pub numbered: Option<(&'static str, i32)>,
    /// The mouse works on the custom visualiser too.
    pub tool: Option<AqTool>,
    /// A file dropped on the window goes to the tool, as [`crate::editor::AqAct::file`].
    pub files: bool,
}

/// What makes a custom visualiser a thing to draw on. What it draws is its own: bytes that follow the settings in the
/// saved state, which the sound reads through `AqEffect::load` and the host's Undo brings back.
#[derive(Clone, Copy, Debug)]
pub struct AqTool {
    /// The parameters it shows itself: no card has them.
    pub params: &'static [&'static str],
    /// What the mouse does in the plot.
    pub act: fn(&mut crate::editor::AqAct),
}

impl AqLayout {
    /// Takes files that are dropped on the window.
    pub const fn takes_files(self) -> AqLayout { AqLayout { files: true, ..self } }

    /// Standard stacked layout: visualiser on top, controls below. `columns` 0 = automatic.
    pub const fn stacked(visualizer: Visualizer) -> AqLayout {
        AqLayout {
            template: Template::Stacked, visualizer, columns: 0, split: 0.5, readouts: &[], key_range: (36, 84),
            cards: &[], custom: None, eq_bands: &[], title: "", dim_when: &[], numbered: None, tool: None, files: false,
        }
    }

    /// Split layout: visualiser left, controls right. `split` is the visualiser's share of the width (0.30..0.62).
    pub const fn split(visualizer: Visualizer, split: f32) -> AqLayout {
        AqLayout {
            template: Template::Split, visualizer, columns: 0, split, readouts: &[], key_range: (36, 84),
            cards: &[], custom: None, eq_bands: &[], title: "", dim_when: &[], numbered: None, tool: None, files: false,
        }
    }

    /// No explicit visualiser: the family fallback is drawn (meter for effects, oscilloscope for instruments), so
    /// the window still shows a real signal visualiser instead of an empty card.
    pub const fn rack() -> AqLayout {
        AqLayout {
            template: Template::Stacked, visualizer: Visualizer::None, columns: 0, split: 0.5, readouts: &[],
            key_range: (36, 84), cards: &[], custom: None, eq_bands: &[], title: "", dim_when: &[], numbered: None, tool: None, files: false,
        }
    }

    /// Instrument layout: Easy View macro row, Edit/Mod/FX tabs, controls (+ optional visualiser), keyboard.
    pub const fn instrument(key_range: (u8, u8)) -> AqLayout {
        AqLayout {
            template: Template::Instrument, visualizer: Visualizer::Scope, columns: 0, split: 0.5, readouts: &[],
            key_range, cards: &[], custom: None, eq_bands: &[], title: "", dim_when: &[], numbered: None, tool: None, files: false,
        }
    }

    /// An instrument one sees: `scene` draws it over the whole width, `tool` is what the mouse does on it. The macros are
    /// one row of the desk below, the tabs another.
    pub const fn stage(key_range: (u8, u8), scene: fn(&mut crate::editor::AqPaint), tool: AqTool) -> AqLayout {
        AqLayout {
            template: Template::Stage, visualizer: Visualizer::Scope, columns: 0, split: 0.5, readouts: &[],
            key_range, cards: &[], custom: Some(scene), eq_bands: &[], title: "", dim_when: &[], numbered: None, tool: Some(tool), files: false,
        }
    }

    pub const fn with_columns(mut self, columns: u8) -> AqLayout { self.columns = columns; self }
    pub const fn with_readouts(mut self, readouts: &'static [Readout]) -> AqLayout { self.readouts = readouts; self }
    pub const fn with_cards(mut self, cards: &'static [AqCard]) -> AqLayout { self.cards = cards; self }
    pub const fn with_custom(mut self, custom: fn(&mut crate::editor::AqPaint)) -> AqLayout { self.custom = Some(custom); self }
    pub const fn with_tool(mut self, tool: AqTool) -> AqLayout { self.tool = Some(tool); self }
    pub const fn with_eq_bands(mut self, bands: &'static [EqBand]) -> AqLayout { self.eq_bands = bands; self }
    pub const fn with_key_range(mut self, lo: u8, hi: u8) -> AqLayout { self.key_range = (lo, hi); self }
    pub const fn with_visualizer(mut self, visualizer: Visualizer) -> AqLayout { self.visualizer = visualizer; self }
    pub const fn with_split(mut self, split: f32) -> AqLayout { self.split = split; self }
    /// Its numbered pages are there up to the step of `setting` and `least` more.
    pub const fn with_numbered(mut self, setting: &'static str, least: i32) -> AqLayout {
        self.numbered = Some((setting, least));
        self
    }

    pub const fn with_title(mut self, title: &'static str) -> AqLayout { self.title = title; self }
    pub const fn with_dimmed_when(mut self, rules: &'static [AqDimRule]) -> AqLayout { self.dim_when = rules; self }

    /// Family default readout pills when `readouts` is empty.
    pub const fn default_readouts(&self, family: Family) -> &'static [Readout] {
        if !self.readouts.is_empty() { return self.readouts; }
        match family {
            Family::Dynamics => &[Readout::Gr, Readout::OutLevel],
            Family::Stereo => &[Readout::OutLevel, Readout::TruePeak, Readout::Lufs],
            Family::Eq | Family::Color | Family::Space | Family::Modulation => &[Readout::OutLevel],
            _ => &[],
        }
    }
}

/// The frozen description of one AQ plugin: metadata, layout and the parameter list. Everything the editor, the
/// headless renderer and the AQ Suite runtime need is reachable from here.
#[derive(Clone, Copy)]
pub struct AqSpec {
    /// The `lemon-small-fx` description (`name`, `about`, settings, value texts, size). Built by [`aq_spec!`].
    pub def: &'static lemon_small_fx::Spec,
    /// Full name, always `"AQ <Nome>"`.
    pub name: &'static str,
    /// Short name without the `AQ ` prefix (preset popup, picker).
    pub short: &'static str,
    /// Muted category under the name (e.g. `"EQ"`, `"Dynamics"`, `"Synth"`).
    pub category: &'static str,
    /// Family (palette, accent pair, default readouts).
    pub family: Family,
    /// Window size class.
    pub size: SizeClass,
    /// Parameter table, exactly the order of `def.settings` (the macro guarantees this).
    pub params: &'static [Param],
    /// Layout template and hooks.
    pub layout: AqLayout,
    /// Easy View macro knobs (4–8 ids for instruments; may be empty).
    pub macros: &'static [&'static str],
    /// Control tabs; empty = one implicit page with every non-chrome, non-diagnostic parameter.
    pub tabs: &'static [AqTab],
    /// HQ / oversampling parameter id (`None` = no HQ button).
    pub hq_param: Option<&'static str>,
    /// Bypass / power parameter id. Convention: step 0 = active (processing), step ≥ 1 = bypassed. `None` = the
    /// power ring toggles a UI-only bypass flag (no host parameter).
    pub power_param: Option<&'static str>,
    /// Instrument keyboard (collapsible, at the foot of the window).
    pub keyboard: bool,
    /// Extra diagnostic parameter ids (in addition to [`DEFAULT_DIAGNOSTICS`]).
    pub diagnostics: &'static [&'static str],
}

impl AqSpec {
    /// Index of the parameter with id `id` in the parameter table.
    pub fn param_index(&self, id: &str) -> Option<usize> { self.params.iter().position(|p| p.id == id) }

    /// The parameter with id `id`.
    pub fn param(&self, id: &str) -> Option<&'static Param> { self.param_index(id).map(|k| &self.params[k]) }

    /// Index of a parameter in `def.settings` (identical order to `params`).
    pub fn setting_index(&self, id: &str) -> Option<usize> { self.def.settings.iter().position(|s| s.id == id) }

    /// Whether `id` is shown as an amber/coral diagnostic pill rather than in the control grid.
    pub fn is_diagnostic(&self, id: &str) -> bool {
        self.diagnostics.contains(&id) || DEFAULT_DIAGNOSTICS.contains(&id)
    }

    /// Whether `id` is an Easy View macro.
    pub fn is_macro(&self, id: &str) -> bool { self.macros.contains(&id) }

    /// Ids hidden from the control grid because the chrome or the Easy View row draws them.
    pub fn is_chrome_param(&self, id: &str) -> bool {
        self.is_diagnostic(id) || self.is_macro(id) || self.hq_param == Some(id) || self.power_param == Some(id)
            || self.layout.tool.is_some_and(|t| t.params.contains(&id))
    }

    /// Whether the HQ / oversampling control is on for the current parameter values.
    pub fn hq_on(&self, plain: &dyn Fn(&str) -> f32) -> bool {
        let Some(id) = self.hq_param else { return false };
        let lo = self.setting_index(id).map_or(0.0, |k| self.def.settings[k].range.0 as f32);
        plain(id) > lo + 0.5
    }

    /// Whether the plugin is bypassed for the current parameter values (power ring gray, curves at 35%).
    pub fn bypassed(&self, plain: &dyn Fn(&str) -> f32) -> bool {
        let Some(id) = self.power_param else { return false };
        let lo = self.setting_index(id).map_or(0.0, |k| self.def.settings[k].range.0 as f32);
        plain(id) > lo + 0.5
    }

    /// The visualiser actually drawn: `Visualizer::None` resolves to the family fallback (never an empty card).
    pub const fn effective_visualizer(&self) -> Visualizer {
        match self.layout.visualizer {
            Visualizer::None => Visualizer::auto(self.family),
            v => v,
        }
    }

    /// Whether the control of `id` is conditionally attenuated by an [`AqDimRule`] for the current parameters.
    pub fn is_dimmed(&self, model: &dyn lemon_small_fx::view::Model, id: &str) -> bool {
        self.layout.dim_when.iter().any(|rule| {
            rule.param == id && model.plain(rule.depends_on).round() as i32 == rule.equals_step
        })
    }

    /// Parameters shown in tab `tab`: the tab's list, plus any control parameter not named in any tab (so nothing is
    /// ever hidden). Macros, diagnostics, HQ and power are excluded.
    pub fn tab_params(&self, tab: usize) -> Vec<&'static str> {
        if self.tabs.is_empty() {
            return self.params.iter().map(|p| p.id).filter(|id| !self.is_chrome_param(id)).collect();
        }
        let tab = tab.min(self.tabs.len() - 1);
        let mut out: Vec<&'static str> = Vec::new();
        let named = |id: &str| self.tabs.iter().any(|t| t.params.contains(&id));
        for id in self.tabs[tab].params {
            if !self.is_chrome_param(id) && !out.contains(id) { out.push(id); }
        }
        if tab == 0 {
            for p in self.params {
                if !self.is_chrome_param(p.id) && !named(p.id) && !out.contains(&p.id) { out.push(p.id); }
            }
        }
        out
    }

    /// Whether two step vectors differ in a way that marks the preset modified. The power / bypass parameter is a
    /// performance state, not a preset edit, so it is ignored here (it is still reset by applying a preset).
    pub fn steps_differ(&self, a: &[i32], b: &[i32]) -> bool {
        let skip = self.power_param.and_then(|id| self.param_index(id));
        (0..self.params.len()).any(|k| Some(k) != skip && a.get(k) != b.get(k))
    }

    /// All parameter ids shown in the control grid of tab `tab`, in order (for validation and tests).
    pub fn controls_of(&self, tab: usize) -> Vec<&'static str> { self.tab_params(tab) }

    /// Structural validation of the declaration. Call it from tests; `AqEditor::new` debug-asserts it.
    pub fn validate(&self) -> Result<(), Vec<String>> {
        let mut issues = Vec::new();
        if !self.name.starts_with("AQ ") { issues.push(format!("name `{}` must start with `AQ `", self.name)); }
        if self.def.name != self.name { issues.push(format!("def.name `{}` differs from name `{}`", self.def.name, self.name)); }
        if self.def.size != self.size.dims() {
            issues.push(format!("def.size {:?} differs from {:?} ({:?})", self.def.size, self.size.dims(), self.size));
        }
        if self.params.len() != self.def.settings.len() {
            issues.push(format!("{} params but {} settings", self.params.len(), self.def.settings.len()));
        }
        for (k, p) in self.params.iter().enumerate() {
            if let Some(s) = self.def.settings.get(k) {
                if s.id != p.id { issues.push(format!("param {k}: `{}` vs setting `{}`", p.id, s.id)); }
                if !(s.range.0..=s.range.1).contains(&s.start) { issues.push(format!("param `{}`: start {} out of range", p.id, s.start)); }
                if s.start != p.start { issues.push(format!("param `{}`: start {} vs param start {}", p.id, s.start, p.start)); }
            }
        }
        let mut unique = |ids: &[&'static str]| {
            let mut seen = std::collections::BTreeSet::new();
            for id in ids { if !seen.insert(*id) { issues.push(format!("parameter `{id}` listed twice")); } }
        };
        unique(self.macros);
        if self.macros.len() > 8 { issues.push(format!("{} macros (max 8)", self.macros.len())); }
        for id in self.macros {
            if self.param_index(id).is_none() { issues.push(format!("macro `{id}` is not a parameter")); }
            if self.is_diagnostic(id) { issues.push(format!("macro `{id}` is also a diagnostic")); }
        }
        for tab in self.tabs {
            if tab.name.is_empty() { issues.push("a tab has no name".into()); }
            for id in tab.params {
                if self.param_index(id).is_none() { issues.push(format!("tab `{}`: `{id}` is not a parameter", tab.name)); }
            }
        }
        for (k, id) in self.hq_param.into_iter().chain(self.power_param).chain(self.diagnostics.iter().copied()).enumerate() {
            if self.param_index(id).is_none() { issues.push(format!("chrome parameter #{k} `{id}` is not a parameter")); }
        }
        if let Some(id) = self.power_param
            && let Some(p) = self.param(id)
        {
            if !matches!(p.scale, aquila_fx::control::Scale::Names(n) if n.len() >= 2) {
                issues.push(format!("power parameter `{id}` must be a named switch (Names, ≥2 options)"));
            }
        }
        for band in self.layout.eq_bands {
            for id in [band.freq, band.gain, band.q] {
                if !id.is_empty() && self.param_index(id).is_none() { issues.push(format!("EQ band parameter `{id}` is not a parameter")); }
            }
        }
        for card in self.layout.cards {
            for id in card.params {
                if self.param_index(id).is_none() { issues.push(format!("card `{}`: `{id}` is not a parameter", card.title)); }
            }
        }
        for rule in self.layout.dim_when {
            if self.param_index(rule.param).is_none() {
                issues.push(format!("dim rule: `{}` is not a parameter", rule.param));
            }
            if rule.param == rule.depends_on {
                issues.push(format!("dim rule: `{}` depends on itself", rule.param));
            }
            match self.param_index(rule.depends_on) {
                Some(k) => {
                    let (lo, hi) = self.def.settings[k].range;
                    if !(lo..=hi).contains(&rule.equals_step) {
                        issues.push(format!("dim rule `{}` -> `{}`: step {} outside {}..={}", rule.param, rule.depends_on, rule.equals_step, lo, hi));
                    }
                }
                None => issues.push(format!("dim rule `{}` depends on unknown parameter `{}`", rule.param, rule.depends_on)),
            }
            if self.is_chrome_param(rule.param) {
                issues.push(format!("dim rule: `{}` is drawn by the chrome / Easy View row, not the control grid", rule.param));
            }
        }
        let (lo, hi) = self.layout.key_range;
        if self.keyboard {
            if lo > hi || hi > 127 { issues.push(format!("keyboard range {lo}..{hi} is invalid")); }
            let whites = (lo..=hi.min(127)).filter(|n| !aq_chrome::is_black(*n)).count();
            // At most the 88 keys of a piano, 52 of them white.
            if !(7..=52).contains(&whites) { issues.push(format!("keyboard range {lo}..={hi} has {whites} white keys (7..=52)")); }
            if aq_chrome::is_black(lo) { issues.push(format!("keyboard range must start on a white key (got {lo})")); }
        }
        if self.layout.template == Template::Instrument && !self.keyboard {
            issues.push("Template::Instrument without keyboard: use another template or set keyboard: true".into());
        }
        if self.layout.template == Template::Split && !(0.25..=0.7).contains(&self.layout.split) {
            issues.push(format!("split {} outside 0.25..=0.70", self.layout.split));
        }
        if issues.is_empty() { Ok(()) } else { Err(issues) }
    }
}

/// Used by [`aq_spec!`](crate::aq_spec) for the optional diagnostics list (kept for forward compatibility).
pub const fn diagnostics_slice(d: &'static [&'static str]) -> &'static [&'static str] { d }
