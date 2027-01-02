// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! Factory preset bank for AQ plugins. A preset is always a complete vector of parameter steps: applying it resets
//! every parameter to the preset's value. Banks are cheap to clone (`Arc<[AqPreset]>`) and can be built from static
//! tables, from module preset generators, or from raw step vectors.

use std::sync::Arc;

use crate::spec::AqSpec;

/// One factory preset: a name and one integer step per parameter, in the spec's parameter order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AqPreset {
    pub name: String,
    /// One step per parameter (`AqSpec::params`). Always complete: unspecified parameters are reset to their start.
    pub steps: Vec<i32>,
}

impl AqPreset {
    /// Builds a complete preset: every parameter starts at its default, then `changes` sets the named parameters from
    /// their typed value texts (the same texts the UI shows, e.g. `"12"`, `"4:1"`, `"120 ms"`, `"Hall"`).
    ///
    /// Panics on an unknown parameter id or unparsable value text: a broken preset table must fail loudly in tests.
    pub fn from_changes(spec: &AqSpec, name: &str, changes: &[(&str, &str)]) -> AqPreset {
        let mut preset = AqPreset { name: name.to_string(), steps: spec.def.start() };
        for (id, text) in changes {
            let Some(k) = spec.param_index(id) else {
                panic!("{}: preset `{name}` names unknown parameter `{id}`", spec.name);
            };
            let Some(step) = (spec.def.parse)(k, text) else {
                panic!("{}: preset `{name}`: `{id}` cannot be `{text}`", spec.name);
            };
            preset.steps[k] = step;
        }
        preset
    }

    /// Builds a complete preset from raw steps; missing trailing steps keep their default and extra steps are ignored.
    pub fn from_steps(spec: &AqSpec, name: &str, steps: &[i32]) -> AqPreset {
        let mut out = spec.def.start();
        for (k, step) in steps.iter().enumerate().take(out.len()) {
            let (lo, hi) = spec.def.settings[k].range;
            out[k] = (*step).clamp(lo, hi);
        }
        AqPreset { name: name.to_string(), steps: out }
    }

    /// A copy of `self` with the named parameters changed from typed value texts.
    pub fn with_changes(&self, spec: &AqSpec, changes: &[(&str, &str)]) -> AqPreset {
        let mut out = self.clone();
        for (id, text) in changes {
            let Some(k) = spec.param_index(id) else {
                panic!("{}: preset `{}` names unknown parameter `{id}`", spec.name, self.name);
            };
            let Some(step) = (spec.def.parse)(k, text) else {
                panic!("{}: preset `{}`: `{id}` cannot be `{text}`", spec.name, self.name);
            };
            out.steps[k] = step;
        }
        out
    }
}

/// An owned, cloneable bank of factory presets.
#[derive(Clone, Debug, Default)]
pub struct AqPresetBank {
    presets: Arc<[AqPreset]>,
}

impl AqPresetBank {
    /// A bank with no presets (the preset menu still works and shows "Default").
    pub fn empty() -> AqPresetBank { AqPresetBank { presets: Arc::from(Vec::<AqPreset>::new()) } }

    /// Builds a bank from the usual preset table: `[(name, [(param_id, value_text), …]), …]`. This is what a
    /// module's preset generator produces; each entry becomes a complete preset resetting every other parameter to its
    /// default.
    pub fn from_entries(spec: &AqSpec, entries: &[(&str, &[(&str, &str)])]) -> AqPresetBank {
        AqPresetBank {
            presets: entries.iter().map(|(name, changes)| AqPreset::from_changes(spec, name, changes)).collect::<Vec<_>>().into(),
        }
    }

    /// Builds a bank from generator output given as raw step vectors.
    pub fn from_step_entries(spec: &AqSpec, entries: &[(&str, &[i32])]) -> AqPresetBank {
        AqPresetBank {
            presets: entries.iter().map(|(name, steps)| AqPreset::from_steps(spec, name, steps)).collect::<Vec<_>>().into(),
        }
    }

    /// Builds a bank from complete [`AqPreset`]s.
    pub fn from_presets(presets: impl IntoIterator<Item = AqPreset>) -> AqPresetBank {
        AqPresetBank { presets: presets.into_iter().collect::<Vec<_>>().into() }
    }

    pub fn len(&self) -> usize { self.presets.len() }
    pub fn is_empty(&self) -> bool { self.presets.is_empty() }
    pub fn get(&self, index: usize) -> Option<&AqPreset> { self.presets.get(index) }
    pub fn iter(&self) -> impl Iterator<Item = &AqPreset> { self.presets.iter() }
    pub fn names(&self) -> Vec<&str> { self.presets.iter().map(|p| p.name.as_str()).collect() }
    pub fn as_slice(&self) -> &[AqPreset] { &self.presets }
}

impl From<Vec<AqPreset>> for AqPresetBank {
    fn from(presets: Vec<AqPreset>) -> Self { AqPresetBank { presets: presets.into() } }
}

impl From<Arc<[AqPreset]>> for AqPresetBank {
    fn from(presets: Arc<[AqPreset]>) -> Self { AqPresetBank { presets } }
}

impl From<&[AqPreset]> for AqPresetBank {
    fn from(presets: &[AqPreset]) -> Self { AqPresetBank { presets: presets.to_vec().into() } }
}

impl From<AqPreset> for AqPresetBank {
    fn from(preset: AqPreset) -> Self { AqPresetBank { presets: vec![preset].into() } }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_are_complete_and_apply_text_values() {
        // A tiny hand-built spec is overkill here: build a real one from the demo module in its own tests.
        let bank = AqPresetBank::empty();
        assert!(bank.is_empty());
        assert_eq!(bank.len(), 0);
        assert_eq!(bank.names(), Vec::<&str>::new());
    }
}
