// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! ML Arcade's synth catalogue and state for hosting the unmodified instruments.
use os_host::{Descriptor, Format, Library, SharedPlugin};
use serde::Deserialize;
pub mod instrument;
use std::sync::{Arc, OnceLock};

pub const NAME: &str = "ML Arcade";
const MAX_STATE: usize = 64 * 1024 * 1024;

#[derive(Debug, Deserialize)]
pub struct Synth {
    pub id: String,
    pub ml_name: String,
    pub upstream_name: String,
    pub author: String,
    pub repository: String,
    pub github_license: String,
    parameter_bank: u16,
    #[serde(default)]
    vst3_classes: Vec<String>,
}

impl Synth {
    fn has_vst3_class(&self, class_id: &str) -> bool {
        self.vst3_classes
            .iter()
            .any(|id| id.eq_ignore_ascii_case(class_id))
    }

    pub fn vst3_component(&self) -> Option<&str> {
        self.vst3_classes.first().map(String::as_str)
    }

    /// Check the component ID and vendor before opening an instrument.
    pub fn matches(&self, descriptor: &Descriptor) -> bool {
        descriptor.is_instrument()
            && descriptor.format == Format::Vst3
            && descriptor.vendor.eq_ignore_ascii_case("swtdr34mz")
            && self.has_vst3_class(&descriptor.id)
    }
}

pub fn catalogue() -> &'static [Synth] {
    #[derive(Deserialize)]
    struct Catalogue {
        synths: Vec<Synth>,
    }
    static CATALOGUE: OnceLock<Catalogue> = OnceLock::new();
    &CATALOGUE
        .get_or_init(|| {
            serde_json::from_str(include_str!("../catalogue.json"))
                .expect("bundled Arcade catalogue")
        })
        .synths
}

pub fn find(id: &str) -> Option<&'static Synth> {
    catalogue().iter().find(|synth| synth.id == id)
}

pub fn browse(query: &str) -> impl Iterator<Item = &'static Synth> + use<> {
    let query = query.trim().to_lowercase();
    catalogue().iter().filter(move |synth| {
        synth.ml_name.to_lowercase().contains(&query)
            || synth.upstream_name.to_lowercase().contains(&query)
    })
}

/// The child state stays in the upstream format and only goes back to the same class.
#[derive(Debug, PartialEq, Eq)]
pub struct Patch {
    pub synth_id: String,
    pub child_uid: String,
    pub state: Vec<u8>,
}

impl Patch {
    pub fn write(&self) -> Result<Vec<u8>, String> {
        if self.state.len() > MAX_STATE {
            return Err("ML Arcade patch exceeds the state size limit".into());
        }
        let mut bytes = b"MLAR\x01".to_vec();
        let synth_id = self.synth_id.as_bytes();
        let child_uid = self.child_uid.as_bytes();
        bytes.push(u8::try_from(synth_id.len()).map_err(|_| "Invalid synth ID")?);
        bytes.push(u8::try_from(child_uid.len()).map_err(|_| "Invalid plug-in ID")?);
        bytes.extend_from_slice(synth_id);
        bytes.extend_from_slice(child_uid);
        bytes.extend_from_slice(&self.state);
        Ok(bytes)
    }

    pub fn read(bytes: &[u8]) -> Result<Self, String> {
        fn decode(bytes: &[u8]) -> Option<Patch> {
            let bytes = bytes.strip_prefix(b"MLAR\x01")?;
            let [id_len, uid_len, rest @ ..] = bytes else {
                return None;
            };
            let (id, rest) = rest.split_at_checked(usize::from(*id_len))?;
            let (uid, state) = rest.split_at_checked(usize::from(*uid_len))?;
            if state.len() > MAX_STATE {
                return None;
            }
            let synth = find(std::str::from_utf8(id).ok()?)?;
            let child_uid = std::str::from_utf8(uid).ok()?;
            if !child_uid
                .strip_prefix("vst3:")
                .is_some_and(|id| synth.has_vst3_class(id))
            {
                return None;
            }
            Some(Patch {
                synth_id: synth.id.clone(),
                child_uid: child_uid.into(),
                state: state.into(),
            })
        }
        decode(bytes).ok_or_else(|| "Invalid or unsupported ML Arcade patch".into())
    }
}

/// A prepared synth. The caller publishes this to the audio graph only after loading
/// and activation have succeeded. Switching a patch can therefore leave the current
/// instrument playing if a file is missing or the child rejects its saved state.
pub struct HostedSynth {
    pub synth: &'static Synth,
    pub plugin: SharedPlugin,
    child_uid: String,
}

impl HostedSynth {
    fn matches_patch(&self, patch: &Patch) -> bool {
        self.child_uid == patch.child_uid
    }

    fn wrap_state(&self, state: Vec<u8>) -> Patch {
        Patch {
            synth_id: self.synth.id.clone(),
            child_uid: self.child_uid.clone(),
            state,
        }
    }

    pub fn prepare(
        synth: &'static Synth,
        library: Arc<dyn Library>,
        rate: u32,
        patch: Option<&Patch>,
    ) -> Result<Self, String> {
        let descriptor = library
            .plugins()
            .iter()
            .find(|descriptor| {
                synth.matches(descriptor)
                    && patch.is_none_or(|patch| patch.child_uid == descriptor.uid())
            })
            .ok_or_else(|| format!("{} · instrument is unavailable", synth.ml_name))?
            .clone();
        if patch.is_some_and(|patch| patch.synth_id != synth.id || patch.state.len() > MAX_STATE) {
            return Err(
                "ML Arcade patch belongs to another instrument or exceeds the size limit".into(),
            );
        }
        let plugin = library.create(&descriptor.id)?;
        {
            let mut child = plugin.lock().map_err(|_| "ML Arcade instrument is busy")?;
            if !synth.matches(child.desc()) {
                return Err("The loaded plug-in differs from the Arcade catalogue".into());
            }
            if let Some(patch) = patch {
                if !child.load_state(&patch.state) {
                    return Err(format!("{} could not restore the patch", synth.ml_name));
                }
            }
            if !child.activate(rate) {
                return Err(format!("{} could not start", synth.ml_name));
            }
        }
        Ok(Self {
            synth,
            plugin,
            child_uid: descriptor.uid(),
        })
    }

    pub fn save(&self) -> Result<Patch, String> {
        let state = self
            .plugin
            .lock()
            .map_err(|_| "ML Arcade instrument is busy")?
            .save_state()
            .ok_or("The instrument could not save its patch")?;
        if state.len() > MAX_STATE {
            return Err("ML Arcade patch exceeds the state size limit".into());
        }
        Ok(Patch {
            synth_id: self.synth.id.clone(),
            child_uid: self.child_uid.clone(),
            state,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::BTreeSet, path::Path};

    #[test]
    fn arcade_catalogue_uses_distinct_ml_names_and_keeps_attribution() {
        let mut ids = BTreeSet::new();
        let mut names = BTreeSet::new();
        let mut class_ids = BTreeSet::new();
        assert_eq!(catalogue().len(), 39);
        for synth in catalogue() {
            assert!(ids.insert(&synth.id));
            assert!(names.insert(&synth.ml_name));
            assert!(synth.ml_name.starts_with("ML "));
            assert!(synth.author.contains("swtdr34mz"));
            let [class_id] = synth.vst3_classes.as_slice() else {
                panic!("one component per synth")
            };
            assert!(class_ids.insert(class_id));
            assert_eq!(class_id.len(), 32);
            assert!(
                synth
                    .repository
                    .starts_with("https://github.com/swtdr34mz-afk/")
            );
        }
        let by_original = browse("yr-1998").next().unwrap();
        let by_ml_name = browse("  skyline  ").next().unwrap();
        assert_eq!(by_original.id, by_ml_name.id);
        assert!(browse("missing synth name").next().is_none());
    }

    #[test]
    fn arcade_rejects_bad_patch_versions_classes_and_lengths() {
        let patch = Patch {
            synth_id: "swtd.yr-1998".into(),
            child_uid: "vst3:ABCDEF019182FAEB537774644A703838".into(),
            state: vec![0, 0x80, 0xFF],
        };
        let bytes = patch.write().unwrap();
        assert_eq!(Patch::read(&bytes), Ok(patch));
        assert!(Patch::read(&bytes[..8]).is_err());
        let mut invalid_version = bytes;
        invalid_version[4] = 2;
        assert!(Patch::read(&invalid_version).is_err());
        let mut wrong_class = invalid_version;
        wrong_class[4] = 1;
        wrong_class[25] = b'Z';
        assert!(Patch::read(&wrong_class).is_err());
    }

    #[test]
    #[ignore = "requires ML_ARCADE_FOUNDRY_TEST_VST3 pointing to the verified original VST3"]
    fn foundry_resolves_its_own_original_instrument() {
        let path = std::env::var_os("ML_ARCADE_FOUNDRY_TEST_VST3").expect("required original VST3");
        let lib = os_vst3::Module::load(Path::new(&path)).unwrap();
        let other = find("swtd.yr-1998").unwrap();
        assert!(HostedSynth::prepare(other, lib.clone(), 48_000, None).is_err());
        let synth = find("swtd.problem-6-vst").unwrap();
        let hosted = HostedSynth::prepare(synth, lib, 48_000, None).unwrap();
        assert_eq!(hosted.synth.ml_name, "ML Foundry");
        let mut plugin = hosted.plugin.lock().unwrap();
        assert_eq!(plugin.desc().name, "PROBLEM 6");
        plugin.note_on(0, 60, 0.8);
        let mut left = vec![0.0; 4096];
        let mut right = left.clone();
        plugin.process(48_000, &mut left, &mut right);
        assert!(left.iter().chain(&right).all(|sample| sample.is_finite()));
        assert!(left.iter().any(|sample| sample.abs() > 0.001));
    }

    #[test]
    #[ignore = "requires ML_ARCADE_SKYLINE_TEST_VST3 pointing to the verified original VST3"]
    fn skyline_plays_original_vst3_and_reopens_a_patch() {
        let path = std::env::var_os("ML_ARCADE_SKYLINE_TEST_VST3").expect("required original VST3");
        let lib = os_vst3::Module::load(Path::new(&path)).unwrap();
        let synth = find("swtd.yr-1998").unwrap();
        let skyline = HostedSynth::prepare(synth, lib.clone(), 48_000, None).unwrap();
        let mut plugin = skyline.plugin.lock().unwrap();
        assert_eq!(plugin.desc().name, "YR-1998");
        assert_eq!(skyline.synth.ml_name, "ML Skyline");
        assert!(plugin.has_editor());
        let parameter = (0..plugin.param_count())
            .filter_map(|index| plugin.param_info(index))
            .find(|parameter| parameter.name.eq_ignore_ascii_case("CUTOFF"))
            .unwrap();
        assert!(plugin.set_param(parameter.id, 0.41));
        plugin.note_on(128, 60, 0.8);
        let mut left = vec![0.0; 4096];
        let mut right = left.clone();
        plugin.process(48_000, &mut left, &mut right);
        assert!(left[..128].iter().all(|sample| sample.abs() < 1e-6));
        assert!(left.iter().chain(&right).all(|sample| sample.is_finite()));
        assert!(left[128..].iter().any(|sample| sample.abs() > 0.001));
        plugin.note_off(0, 60);
        let expected = plugin.param_value(parameter.id).unwrap();
        drop(plugin);

        let stored = Patch::read(&skyline.save().unwrap().write().unwrap()).unwrap();
        let reopened = HostedSynth::prepare(synth, lib, 48_000, Some(&stored)).unwrap();
        let mut plugin = reopened.plugin.lock().unwrap();
        let actual = plugin.param_value(parameter.id).unwrap();
        assert!(
            (actual - expected).abs() < 0.001,
            "saved cutoff {expected}, reopened {actual}"
        );
        assert!(plugin.param_count() > 50);
        plugin.note_on(0, 64, 0.8);
        plugin.process(48_000, &mut left, &mut right);
        assert!(left.iter().any(|sample| sample.abs() > 0.001));
    }
}
