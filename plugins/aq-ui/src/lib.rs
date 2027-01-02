// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! # AQ Suite design system (frozen Phase 0 API)
//!
//! The shared visual and UX foundation for the 91 AQ plugins: the unified Logic-style 44 px chrome, family palette and
//! materials, the complete control kit (knobs, segmented choices, switches, readout badges, tabs, Easy View macros,
//! keyboard), real-signal visualisers and a generic editor ([`AqEditor`]) that turns one [`AqSpec`] declaration into a
//! complete, working plugin window with presets, A/B compare, HQ, bypass, window scaling and keyboard.
//!
//! A plugin author writes only:
//! 1. a `PARAMS` table (`aq_ui::control::{decibels, percent, hertz, names, power, ...}`);
//! 2. [`aq_spec!`] with metadata, layout template and hooks;
//! 3. a preset table (`&[(&str, &[(&str, &str)])]`) passed to [`AqPresetBank::from_entries`];
//! 4. `AqBinding::new(&AQ, presets)` and the standard `Plugin` glue (`binding.params`, `binding.editor_box()`).
//!
//! See `plugins/aq-ui/API.md` for the frozen contract, ownership rules, layout constraints and screenshot commands.

#![forbid(unsafe_code)]

pub mod dsp_audit;
pub mod editor;
pub mod model;
pub mod paint;
pub mod preset;
pub mod spec;
pub mod telemetry;
pub mod tour;

/// The canonical demonstration specs (one per size class: compact FX, standard FX, flagship EQ, instrument).
pub mod demo;

/// Re-exported so a plugin crate needs only `aq-ui` as a dependency for the AQ framework.
pub use aquila_fx;
/// Re-exported for `aq_spec!` expansions and direct use.
pub use lemon_small_fx;

pub use aquila_fx::aq_chrome::{self, AqFamily as Family, AqSize as SizeClass};
pub use aquila_fx::control;
pub use aquila_fx::control::{Param, Scale};

pub use editor::{AqAct, AqBinding, AqEditor, AqHit, AqTarget, AqMouse, DragState, FrameInfo, KNOB_PX, WidgetInfo};
pub use model::{AqModel, StepModel};
pub use paint::{AqPaint, eq_curve, eq_curve_db};
pub use preset::{AqPreset, AqPresetBank};
pub use spec::{AqCard, AqDimRule, AqLayout, AqSpec, AqTab, EqBand, AqTool, EqKind, Readout, Template, Visualizer};
pub use telemetry::{AqTelemetry, CURVE_LEN, KeyPoll, SCOPE_LEN, SPECTRUM_BINS, TRACE_LEN};

/// The `Model` trait the editor paints from (`lemon_small_fx::view::Model`), re-exported for custom draw hooks.
pub use lemon_small_fx::view::Model;

/// The standard AQ power / bypass parameter: step 0 = active (processing), step 1 = bypassed. Declare it as
/// `power("bypass")` in `PARAMS` and pass `power: Some("bypass")` to [`aq_spec!`]; the AQ wrapper reads the same step
/// to run a true latency-compensated bypass (null test) and the chrome ring toggles it.
pub const fn power(id: &'static str) -> Param {
    Param { id, name: "Power", scale: Scale::Names(&["On", "Bypass"]), start: 0 }
}

/// Declares a complete AQ plugin description from a `PARAMS` table.
///
/// Expands to `pub const SPEC: lemon_small_fx::Spec` (the base description used by parameters, state and the editor)
/// and `pub static AQ: AqSpec` (the frozen AQ declaration: metadata, layout, macros, tabs, HQ/power parameters).
/// `family` names an [`Family`] variant without the path (`Eq`, `Color`, `Synth`, …); `size` names a [`SizeClass`]
/// variant (`Compact`, `Standard`, `Flagship`, `Instrument`).
///
/// ```ignore
/// pub const PARAMS: [Param; 8] = [
///     decibels("drive", "Drive", 0, 30, 8),
///     names("character", "Character", &["Valve", "Tape", "Console", "Preamp"], 0),
///     power("bypass"),
/// ];
/// pub const PRESETS: &[(&str, &[(&str, &str)])] = &[
///     ("Warm Tape", &[("drive", "12"), ("character", "Tape")]),
/// ];
/// aq_ui::aq_spec! {
///     name: "AQ Analog Drive",
///     short: "Analog Drive",
///     about: "Five-model analog saturation",
///     category: "Color",
///     family: Color,
///     size: Standard,
///     params: PARAMS,
///     layout: AqLayout::stacked(Visualizer::Scope).with_columns(4),
///     macros: &[],
///     tabs: &[],
///     hq: Some("hq"),
///     power: Some("bypass"),
///     keyboard: false,
///     diagnostics: &[],
/// }
/// ```
#[macro_export]
macro_rules! aq_spec {
    (
        name: $name:literal,
        short: $short:literal,
        about: $about:literal,
        category: $category:literal,
        family: $family:ident,
        size: $size:ident,
        params: $params:ident,
        layout: $layout:expr,
        macros: $macros:expr,
        tabs: $tabs:expr,
        hq: $hq:expr,
        power: $power:expr,
        keyboard: $keyboard:expr,
        diagnostics: $diagnostics:expr $(,)?
    ) => {
        const AQ_SETTINGS: [$crate::lemon_small_fx::Setting; $params.len()] = $crate::control::settings(&$params);
        /// The `lemon-small-fx` description used by parameters, saved state and the generic editor.
        pub const SPEC: $crate::lemon_small_fx::Spec = $crate::control::spec(
            $name,
            $about,
            &AQ_SETTINGS,
            $crate::SizeClass::$size.dims(),
            |k, step| $params[k].text(step),
            |k, text| $params[k].parse(text),
        );
        /// The frozen AQ description of this plugin.
        pub static AQ: $crate::AqSpec = $crate::AqSpec {
            def: &SPEC,
            name: $name,
            short: $short,
            category: $category,
            family: $crate::Family::$family,
            size: $crate::SizeClass::$size,
            params: &$params,
            layout: $layout,
            macros: $macros,
            tabs: $tabs,
            hq_param: $hq,
            power_param: $power,
            keyboard: $keyboard,
            diagnostics: $diagnostics,
        };
    };
}
