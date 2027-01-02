// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! A `lemon_small_fx::view::Model` reading live parameter values from the shared `FxParams`. The real `FxEditor`
//! passes its own `Vals` model; this one is for the headless harness, tests and custom draw hooks that need to read
//! the same values the sound hears.

use lemon_small_fx::params::FxParams;
use lemon_small_fx::view::Model;

use crate::spec::AqSpec;

/// Reads parameter values (live edits included) for `spec`.
pub struct AqModel<'a> {
    spec: &'static AqSpec,
    params: &'a FxParams,
}

impl<'a> AqModel<'a> {
    pub fn new(spec: &'static AqSpec, params: &'a FxParams) -> AqModel<'a> { AqModel { spec, params } }
}

impl Model for AqModel<'_> {
    fn norm(&self, id: &str) -> f32 {
        let Some(k) = self.spec.param_index(id) else { return 0.0 };
        let (lo, hi) = self.spec.def.settings[k].range;
        if hi > lo { ((self.params.v(k) - lo) as f32 / (hi - lo) as f32).clamp(0.0, 1.0) } else { 0.0 }
    }

    fn plain(&self, id: &str) -> f32 {
        let Some(k) = self.spec.param_index(id) else { return 0.0 };
        self.params.v(k) as f32
    }

    fn text(&self, id: &str) -> String {
        let Some(k) = self.spec.param_index(id) else { return String::new() };
        (self.spec.def.text)(k, self.params.v(k))
    }
}

/// A `Model` over explicit steps (for tests and offline fallbacks).
pub struct StepModel {
    spec: &'static AqSpec,
    steps: Vec<i32>,
}

impl StepModel {
    pub fn new(spec: &'static AqSpec, steps: Vec<i32>) -> StepModel { StepModel { spec, steps } }
}

impl Model for StepModel {
    fn norm(&self, id: &str) -> f32 {
        let Some(k) = self.spec.param_index(id) else { return 0.0 };
        let (lo, hi) = self.spec.def.settings[k].range;
        if hi > lo { ((self.steps.get(k).copied().unwrap_or(lo) - lo) as f32 / (hi - lo) as f32).clamp(0.0, 1.0) } else { 0.0 }
    }
    fn plain(&self, id: &str) -> f32 {
        let Some(k) = self.spec.param_index(id) else { return 0.0 };
        self.steps.get(k).copied().unwrap_or_else(|| self.spec.def.settings[k].start) as f32
    }
    fn text(&self, id: &str) -> String {
        let Some(k) = self.spec.param_index(id) else { return String::new() };
        (self.spec.def.text)(k, self.steps.get(k).copied().unwrap_or(self.spec.def.settings[k].start))
    }
}
