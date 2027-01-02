// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Factory presets for the AQ Suite.
//!
//! A plugin declares its presets as musical names plus the settings they change, using the same readable values as
//! the host's parameter-list presets (`body=params`). This module resolves them to concrete parameter steps, writes
//! the `.ospreset` files the AQUILA factory browser embeds, and gives the in-window preset menu the exact steps to
//! apply. Unlisted settings return to their defaults so a preset always describes a complete sound.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use lemon_small_fx::Spec;

/// A preset as authored: its musical name and `(parameter id, readable value)` changes.
pub type PresetRow = (&'static str, &'static [(&'static str, &'static str)]);
/// A plugin's authored preset table.
pub type PresetTable = &'static [PresetRow];

/// A preset resolved against a plugin's parameter list: full steps, ready to apply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedPreset {
    pub name: String,
    pub steps: Vec<i32>,
}

/// Where the factory preset folders live in the checkout.
pub fn factory_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../crates/os-session/factory-presets")
}

/// Resolve a plugin's authored presets. Panics on a bad table at construction/test time: a preset that names a
/// missing parameter or an unparsable value is a build defect, never silently ignored.
pub fn resolve(spec: &Spec, table: PresetTable) -> Vec<ResolvedPreset> {
    let starts: Vec<i32> = spec.settings.iter().map(|s| s.start).collect();
    let mut out = Vec::with_capacity(table.len());
    for (name, changes) in table {
        assert!(!name.trim().is_empty(), "{}: preset with an empty name", spec.name);
        let mut steps = starts.clone();
        let mut seen = std::collections::BTreeSet::new();
        for (id, text) in *changes {
            let k = spec.index(id).unwrap_or_else(|| panic!("{}: preset {name} names missing setting {id}", spec.name));
            assert!(seen.insert(k), "{}: preset {name} sets {id} twice", spec.name);
            steps[k] = (spec.parse)(k, text).unwrap_or_else(|| panic!("{}: preset {name}: {id} cannot be {text}", spec.name));
        }
        out.push(ResolvedPreset { name: (*name).to_owned(), steps });
    }
    let unique: std::collections::BTreeSet<&str> = out.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(unique.len(), out.len(), "{}: two presets share a name", spec.name);
    out
}

/// Resolve a table against parameter declarations without needing a full `Spec` (used by DSP-only audits and tests).
pub fn resolve_params(defs: &'static [aquila_fx::control::Param], table: PresetTable) -> Vec<ResolvedPreset> {
    let starts: Vec<i32> = defs.iter().map(|p| p.start).collect();
    let mut out = Vec::with_capacity(table.len());
    for (name, changes) in table {
        assert!(!name.trim().is_empty(), "preset with an empty name");
        let mut steps = starts.clone();
        let mut seen = std::collections::BTreeSet::new();
        for (id, text) in *changes {
            let k = defs.iter().position(|p| p.id == *id).unwrap_or_else(|| panic!("preset {name} names missing setting {id}"));
            assert!(seen.insert(k), "preset {name} sets {id} twice");
            steps[k] = defs[k].parse(text).unwrap_or_else(|| panic!("preset {name}: {id} cannot be {text}"));
        }
        out.push(ResolvedPreset { name: (*name).to_owned(), steps });
    }
    let unique: std::collections::BTreeSet<&str> = out.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(unique.len(), out.len(), "two presets share a name");
    out
}

/// The `.ospreset` text for one resolved preset. Only settings that differ from the new-instance default are listed:
/// the host resets every other parameter to its default before applying a parameter-list preset.
pub fn preset_text(spec: &Spec, clap_id: &str, preset: &ResolvedPreset) -> String {
    let mut text = format!("OSPRESET 1\nplugin={0}\tid=clap:{clap_id}\tformat=clap\tbody=params\n", spec.name);
    for (k, setting) in spec.settings.iter().enumerate() {
        if preset.steps[k] != setting.start {
            text.push_str(&format!("{} = {}\n", setting.name, preset.steps[k]));
        }
    }
    text
}

/// A file path safe on every system: `/` in a preset name makes one subfolder, as the factory browser expects.
pub fn preset_path(plugin: &str, name: &str) -> PathBuf {
    let mut path = factory_root().join(plugin);
    let parts: Vec<&str> = name.split('/').filter(|p| !p.trim().is_empty()).collect();
    assert!(!parts.is_empty(), "{plugin}: empty preset name");
    assert!(parts.len() <= 2, "{plugin}: preset name {name} is deeper than one folder");
    for part in &parts[..parts.len() - 1] {
        path.push(safe_part(plugin, part));
    }
    path.push(format!("{}.ospreset", safe_part(plugin, parts[parts.len() - 1])));
    path
}

fn safe_part(plugin: &str, part: &str) -> String {
    let s: String = part
        .trim()
        .chars()
        .map(|c| if "\\/:*?\"<>|".contains(c) || (c as u32) < 0x20 { '_' } else { c })
        .collect();
    assert!(!s.is_empty() && s != "." && s != "..", "{plugin}: invalid preset name part {part:?}");
    s
}

/// Every `.ospreset` file of a plugin's authored table, keyed by path under the factory root.
pub fn files(spec: &Spec, clap_id: &str, table: PresetTable) -> BTreeMap<String, String> {
    let root = factory_root();
    let mut out = BTreeMap::new();
    for preset in resolve(spec, table) {
        let path = preset_path(spec.name, &preset.name);
        let rel = path.strip_prefix(&root).expect("factory preset under the root").to_string_lossy().replace('\\', "/");
        out.insert(rel, preset_text(spec, clap_id, &preset));
    }
    out
}

/// Whether a factory file tree for `spec.name` matches the authored table exactly (names and bytes).
pub fn check_files(spec: &Spec, clap_id: &str, table: PresetTable) -> Result<(), String> {
    let want = files(spec, clap_id, table);
    let dir = factory_root().join(spec.name);
    let mut found = BTreeMap::new();
    if dir.is_dir() {
        for entry in walk(&dir)? {
            let rel = entry.strip_prefix(&factory_root()).unwrap().to_string_lossy().replace('\\', "/");
            let text = std::fs::read_to_string(&entry).map_err(|e| format!("{}: {e}", entry.display()))?;
            found.insert(rel, text.replace("\r\n", "\n"));
        }
    }
    if want == found {
        return Ok(());
    }
    let extra: Vec<_> = found.keys().filter(|k| !want.contains_key(*k)).collect();
    let missing: Vec<_> = want.keys().filter(|k| !found.contains_key(*k)).collect();
    let changed: Vec<_> = want.keys().filter(|k| found.get(*k).is_some_and(|v| v != &want[*k])).collect();
    Err(format!("{}: factory presets differ: {missing:?} missing, {extra:?} extra, {changed:?} changed", spec.name))
}

/// Write (or overwrite) every factory preset of a plugin from its authored table.
pub fn write_files(spec: &Spec, clap_id: &str, table: PresetTable) -> Result<usize, String> {
    let want = files(spec, clap_id, table);
    for (rel, text) in &want {
        let path = factory_root().join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(want.len())
}

fn walk(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if path.is_dir() {
            out.extend(walk(&path)?);
        } else if path.is_file() {
            out.push(path);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aquila_fx::control::{self, Param, Scale};

    const PARAMS: [Param; 2] = [
        Param { id: "gain", name: "Gain", scale: Scale::Even { min: -12.0, max: 12.0, steps: 240, digits: 1, unit: " dB", low: "" }, start: 120 },
        control::switch("wide", "Wide", false),
    ];
    const SETTINGS: [lemon_small_fx::Setting; 2] = control::settings(&PARAMS);
    const SPEC: Spec = control::spec("AQ Test", "test", &SETTINGS, (540, 360), |k, s| PARAMS[k].text(s), |k, t| PARAMS[k].parse(t));
    const TABLE: PresetTable = &[
        ("Init", &[]),
        ("Loud/Wide", &[("gain", "6"), ("wide", "On")]),
        ("Quiet", &[("gain", "-9")]),
    ];

    #[test]
    fn presets_resolve_to_complete_steps_and_list_only_changes() {
        let bank = resolve(&SPEC, TABLE);
        assert_eq!(bank.len(), 3);
        assert_eq!(bank[0].steps, vec![120, 0]);
        assert_eq!(bank[1].steps, vec![180, 1]);
        let text = preset_text(&SPEC, "com.aquila.studio.test", &bank[1]);
        assert!(text.starts_with("OSPRESET 1\nplugin=AQ Test\tid=clap:com.aquila.studio.test\tformat=clap\tbody=params\n"));
        assert!(text.contains("Gain = 180\n"));
        assert!(text.contains("Wide = 1\n"));
        assert!(!text.contains("Gain = 120"));
    }

    #[test]
    fn preset_names_map_to_safe_one_level_folders() {
        assert!(preset_path("AQ Test", "Bass/Deep").ends_with("AQ Test/Bass/Deep.ospreset"));
        assert!(preset_path("AQ Test", "A:B").ends_with("AQ Test/A_B.ospreset"));
    }

    #[test]
    #[should_panic(expected = "names missing setting nope")]
    fn a_missing_setting_is_a_defect() {
        let _ = resolve(&SPEC, &[("Bad", &[("nope", "1")])]);
    }

    #[test]
    #[should_panic(expected = "two presets share a name")]
    fn duplicate_names_are_a_defect() {
        let _ = resolve(&SPEC, &[("Same", &[]), ("Same", &[])]);
    }
}
