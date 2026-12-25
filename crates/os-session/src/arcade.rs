// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! ML Arcade in the session: the built-in instrument, its bank of synths (the ones a release carries, or the user's own
//! installed copies) and new instances. Its browser is the interface's (`os_app::arcade`).
use crate::plugins::{Available, Plugins};
use ml_arcade::{
    NAME, Synth,
    instrument::{Factory, Instance},
};
use os_host::{Descriptor, Library};
use os_model::{Channel, ChannelKind};
use std::sync::Arc;

pub const VISIBILITY: &str = "visible_ml-arcade";

pub fn is(channel: &Channel) -> bool {
    channel.kind == ChannelKind::Plugin && channel.plugin.as_deref() == Some(NAME)
}

pub fn is_builtin(desc: &Descriptor) -> bool {
    desc.id == NAME && crate::project_plugins::is_builtin(desc)
}

pub fn builtin() -> Option<Available> {
    let desc = ml_arcade::instrument::descriptor(std::env::current_exe().ok()?);
    Some(Available {
        lib: Arc::new(Factory(desc.clone())),
        desc,
    })
}

// Keep the bytes in one code generation unit. Expanding this as a constant at
// multiple call sites can put two entire banks into a release executable.
#[inline(never)]
fn embedded_bank() -> &'static [u8] {
    include_bytes!(concat!(env!("OUT_DIR"), "/ml-arcade-bank.zip"))
}

fn bank_dir() -> Option<std::path::PathBuf> {
    if !embedded_bank().is_empty() {
        static BANK: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
        return BANK.get_or_init(|| {
            use sha2::{Digest, Sha256};
            let content_id = format!("{:x}", Sha256::digest(embedded_bank()));
            let directory = os_paths::user_dir()?.join("Builtin Plugins").join(NAME);
            install_bank(&directory, &content_id, embedded_bank())
                .inspect_err(|error| eprintln!("{NAME}: Could not install built-in instruments: {error}"))
                .ok()
        }).clone();
    }
    let exe = std::env::current_exe().ok()?;
    let directory = exe.parent()?;
    #[cfg(target_os = "macos")]
    let directory = directory.parent()?.join("Resources");
    Some(directory.join("Builtin Plugins").join(NAME))
}

/// Publish an extracted bank only after every file has been written. Concurrent
/// starts may finish the same extraction, but neither will see a partial bank.
fn install_bank(root: &std::path::Path, content_id: &str, data: &[u8]) -> std::io::Result<std::path::PathBuf> {
    use std::{fs, io};
    let bank = root.join(content_id);
    if bank.is_dir() {
        return Ok(bank);
    }
    let mut archive = zip::ZipArchive::new(io::Cursor::new(data))?;
    fs::create_dir_all(root)?;
    let staging = tempfile::tempdir_in(root)?;
    archive.extract(staging.path())?;
    for synth in ml_arcade::catalogue() {
        if bundles(staging.path().join(&synth.id)).len() != 1 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, format!("missing or ambiguous {} bundle", synth.upstream_name)));
        }
    }
    match fs::rename(staging.path(), &bank) {
        Ok(()) => Ok(bank),
        Err(_) if bank.is_dir() => Ok(bank),
        Err(error) => Err(error),
    }
}

/// The VST3 bundles in `folder` (none in a build that does not host VST3).
fn bundles(folder: std::path::PathBuf) -> Vec<std::path::PathBuf> {
    #[cfg(feature = "vst3")]
    return os_vst3::find_bundles(&[folder]);
    #[cfg(not(feature = "vst3"))]
    {
        let _ = folder;
        Vec::new()
    }
}

/// Whether `desc` is one of the bank's synths (never replaced by a scan's findings: `Plugins::merge`).
pub fn is_managed(desc: &Descriptor) -> bool {
    desc.vendor == "swtdr34mz"
        && ml_arcade::catalogue()
            .iter()
            .any(|synth| synth.matches(desc))
        && bank_dir().is_some_and(|root| desc.path.starts_with(root))
}

/// The bank's synths, each opened on its first use.
pub fn bundled(settings: &crate::settings_file::SettingsStore) -> Vec<Available> {
    let Some(folder) = bank_dir() else {
        return Vec::new();
    };
    ml_arcade::catalogue()
        .iter()
        .filter_map(|synth| {
            // The original bundle name must match the executable inside it.
            // Several release filenames differ from their displayed titles.
            let directory = folder.join(&synth.id);
            let [bundle]: [std::path::PathBuf; 1] = bundles(directory).try_into().ok()?;
            let desc = Descriptor {
                format: os_host::Format::Vst3,
                id: synth.vst3_component()?.into(),
                name: synth.upstream_name.clone(),
                vendor: "swtdr34mz".into(),
                version: String::new(),
                kind: os_host::Kind::Instrument,
                features: vec!["Instrument".into(), "Synth".into()],
                path: bundle,
            };
            Some(crate::plugins::lazy_available(settings, desc))
        })
        .collect()
}

/// Whether the bank this program carries is installed whole (`--verify-arcade-bank`, for a release's checks).
pub fn verify_bank() -> bool {
    if embedded_bank().is_empty() {
        return false;
    }
    let installed = bundled(&crate::settings_file::SettingsStore::user());
    if installed.len() != ml_arcade::catalogue().len() {
        return false;
    }
    let Some(root) = bank_dir() else { return false };
    let Ok(mut expected) = zip::ZipArchive::new(std::io::Cursor::new(embedded_bank())) else { return false };
    for index in 0..expected.len() {
        let Ok(mut file) = expected.by_index(index) else { return false };
        let Some(name) = file.enclosed_name() else { return false };
        let Ok(mut actual) = std::fs::File::open(root.join(name)) else { return false };
        if !same_contents(&mut file, &mut actual).unwrap_or(false) {
            return false;
        }
    }
    println!("Verified all {} installed ML Arcade instruments", installed.len());
    true
}

fn same_contents(expected: &mut impl std::io::Read, actual: &mut impl std::io::Read) -> std::io::Result<bool> {
    use sha2::{Digest, Sha256};
    let mut expected_digest = Sha256::new();
    let mut actual_digest = Sha256::new();
    let expected_len = std::io::copy(expected, &mut expected_digest)?;
    let actual_len = std::io::copy(actual, &mut actual_digest)?;
    Ok(expected_len == actual_len && expected_digest.finalize() == actual_digest.finalize())
}

/// The installed synths of the catalogue that ML Arcade can play.
pub fn sources(plugins: &Plugins) -> impl Iterator<Item = (&Available, &'static Synth)> {
    let safe_mode = plugins.settings.flag("external_plugins_disabled", false);
    plugins.available.iter().filter_map(move |available| {
        if safe_mode || plugins.missing.contains(&available.desc.uid()) {
            return None;
        }
        let synth = ml_arcade::catalogue()
            .iter()
            .find(|synth| synth.matches(&available.desc))?;
        Some((available, synth))
    })
}

pub fn instance(plugins: &Plugins, descriptor: Descriptor) -> Instance {
    let libraries = sources(plugins)
        .map(|(available, _)| available.lib.clone())
        .collect::<Vec<Arc<dyn Library>>>();
    Instance::new(descriptor, libraries)
}
