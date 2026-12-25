// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Plug-ins by others that come with AQUILA (`packaging/plugins`). Each lies packed beside the program, and an index says
//! what all of them hold: nothing is loaded, or even unpacked, to list them. The first time one is used it is unpacked
//! into the profile and loaded from there. A copy that the user has installed goes before the one that came along.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use os_host::{Descriptor, Format, Kind};
use serde::Deserialize;
use sha2::{Digest, Sha256};

/// One project's plug-ins.
#[derive(Clone, Debug, Deserialize)]
pub struct Pack {
    pub id: String,
    pub name: String,
    /// Who made it.
    pub by: String,
    /// What it is, in a line: it is found by that as well.
    #[serde(default)]
    pub about: String,
    pub licence: String,
    /// Where the source of exactly this version is.
    pub source: String,
    pub version: String,
    /// What its plug-ins are, as one of the words that `plugin_db::category` knows; empty where they say it themselves.
    pub kind: String,
    file: String,
    sha256: String,
    bundles: Vec<Bundle>,
}

#[derive(Clone, Debug, Deserialize)]
struct Bundle { path: String, format: String, plugins: Vec<Held> }

#[derive(Clone, Debug, Deserialize)]
struct Held { id: String, name: String, #[serde(default)] vendor: String, #[serde(default)] version: String, #[serde(default)] features: Vec<String>, kind: String }

/// Off: the user wants only their own and AQUILA's.
pub const SETTING: &str = "included_plugins";

/// Where the packs lie: beside the program, in the app's own resources on a Mac.
fn folder() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("AQUILA_INCLUDED_PLUGINS") { return Some(dir.into()); }
    let program = std::env::current_exe().ok()?;
    let beside = program.parent()?;
    Some(if cfg!(target_os = "macos") { beside.parent()?.join("Resources/Plugins") } else { beside.join("Plugins") })
}

fn read(folder: &Path) -> Vec<Pack> {
    std::fs::read(folder.join("index.json")).ok().and_then(|index| serde_json::from_slice(&index).map_err(|e| eprintln!("[plugins] the index of the included ones: {e}")).ok()).unwrap_or_default()
}

/// What came with this copy of the program.
pub fn packs() -> &'static [Pack] {
    static PACKS: OnceLock<Vec<Pack>> = OnceLock::new();
    PACKS.get_or_init(|| folder().map(|f| read(&f)).unwrap_or_default())
}

/// The project that the plug-in `uid` came with, if it did.
pub fn of(uid: &str) -> Option<&'static Pack> {
    static BY_UID: OnceLock<std::collections::HashMap<String, &'static Pack>> = OnceLock::new();
    BY_UID.get_or_init(|| packs().iter().flat_map(|pack| pack.files().into_iter().flat_map(|(_, _, held)| held).map(move |d| (d.uid(), pack))).collect()).get(uid).copied()
}

impl Pack {
    /// Its place in the profile. Another version gets another one, so that a song that is open keeps its own.
    fn home(&self) -> Option<PathBuf> { os_paths::user_file(&format!("Included plug-ins/{}-{}", self.id, self.sha256.get(..12)?)) }

    /// Its files, with what each holds.
    pub(super) fn files(&'static self) -> Vec<(PathBuf, Format, Vec<Descriptor>)> {
        let Some(home) = self.home() else { return Vec::new() };
        self.bundles.iter().filter_map(|bundle| {
            let (format, path) = (Format::parse(&bundle.format)?, home.join(&bundle.path));
            let descriptor = |held: &Held| Descriptor {
                format, id: held.id.clone(), name: held.name.clone(), version: held.version.clone(), path: path.clone(),
                features: held.features.iter().chain((!self.kind.is_empty()).then_some(&self.kind)).cloned().collect(),
                vendor: if held.vendor.is_empty() { self.by.clone() } else { held.vendor.clone() },
                kind: if held.kind == "instrument" { Kind::Instrument } else { Kind::Effect },
            };
            Some((path.clone(), format, bundle.plugins.iter().map(descriptor).collect()))
        }).collect()
    }

    /// Unpacks it into the profile, if that has not been done.
    pub(super) fn unpack(&self) -> Result<(), String> { self.unpack_from(&folder().ok_or("the included plug-ins are not there")?, &self.home().ok_or("there is no profile folder")?) }

    fn unpack_from(&self, from: &Path, home: &Path) -> Result<(), String> {
        let done = home.join("SOURCE.txt");
        if done.is_file() { return Ok(()); }
        let wrong = |e: &dyn std::fmt::Display| format!("{} could not be unpacked: {e}", self.name);
        let packed = std::fs::read(from.join(&self.file)).map_err(|e| wrong(&e))?;
        let sum: String = Sha256::digest(&packed).iter().map(|b| format!("{b:02x}")).collect();
        if sum != self.sha256 { return Err(wrong(&"its file is damaged. Download AQUILA again.")); }
        let above = home.parent().ok_or_else(|| wrong(&"no folder for it"))?;
        std::fs::create_dir_all(above).map_err(|e| wrong(&e))?;
        // Aside first, then into its place at once: half of a plug-in must never be found there.
        let aside = tempfile::tempdir_in(above).map_err(|e| wrong(&e))?;
        extract(&packed, aside.path()).map_err(|e| wrong(&e))?;
        let _ = std::fs::remove_dir_all(home);
        let aside = aside.keep();
        std::fs::rename(&aside, home).map_err(|e| { let _ = std::fs::remove_dir_all(&aside); wrong(&e) })
    }
}

/// Nothing lands outside `into`, wherever a name or a link in the archive points.
fn extract(packed: &[u8], into: &Path) -> Result<(), String> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(packed)).map_err(|e| e.to_string())?;
    for k in 0..archive.len() {
        let mut item = archive.by_index(k).map_err(|e| e.to_string())?;
        let name = item.enclosed_name().ok_or("a name that leads out of it")?;
        let path = into.join(&name);
        if item.is_dir() { std::fs::create_dir_all(&path).map_err(|e| e.to_string())?; continue; }
        std::fs::create_dir_all(path.parent().unwrap_or(into)).map_err(|e| e.to_string())?;
        let mut bytes = Vec::with_capacity(item.size() as usize);
        item.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if item.is_symlink() {
                let target = PathBuf::from(String::from_utf8_lossy(&bytes).as_ref());
                let depth = name.components().count() as isize - 1;
                let ends = target.components().try_fold(depth, |at, part| match part {
                    std::path::Component::ParentDir => (at > 0).then_some(at - 1),
                    std::path::Component::Normal(_) => Some(at + 1),
                    std::path::Component::CurDir => Some(at),
                    _ => None,
                });
                if ends.is_none() { return Err("a link that leads out of it".into()); }
                std::os::unix::fs::symlink(&target, &path).map_err(|e| e.to_string())?;
                continue;
            }
            std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
            let mode = item.unix_mode().unwrap_or(0o644) & 0o777 | 0o600;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).map_err(|e| e.to_string())?;
        }
        #[cfg(not(unix))]
        std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn packed(items: &[(&str, &str, u32)]) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, text, mode) in items {
            let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).unix_permissions(*mode & 0o777);
            if *mode & 0o170000 == 0o120000 { zip.add_symlink(*name, *text, options).unwrap(); } else { zip.start_file(*name, options).unwrap(); zip.write_all(text.as_bytes()).unwrap(); }
        }
        zip.finish().unwrap().into_inner()
    }

    fn pack(bytes: &[u8]) -> Pack {
        let sum: String = Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect();
        serde_json::from_str(&format!(r#"{{"id":"try","name":"Try","by":"Somebody","licence":"MIT","source":"https://example.org/try","version":"1","kind":"synthesizer","file":"try.zip","sha256":"{sum}",
            "bundles":[{{"path":"Try.clap","format":"clap","plugins":[{{"id":"org.example.try","name":"Try","kind":"instrument","features":["synthesizer"]}},{{"id":"org.example.fx","name":"Try FX","vendor":"Else","kind":"effect"}}]}}]}}"#)).unwrap()
    }

    #[test]
    fn a_pack_is_unpacked_once_and_whole() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = packed(&[("Try.clap/Contents/MacOS/Try", "code", 0o100755), ("Try.clap/Contents/Info.plist", "text", 0o100644), ("Try.clap/Contents/Now", "MacOS/Try", 0o120777), ("SOURCE.txt", "where", 0o100644)]);
        std::fs::write(dir.path().join("try.zip"), &bytes).unwrap();
        let (pack, home) = (pack(&bytes), dir.path().join("profile/try"));
        pack.unpack_from(dir.path(), &home).unwrap();
        assert_eq!(std::fs::read_to_string(home.join("Try.clap/Contents/MacOS/Try")).unwrap(), "code");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |name: &str| std::fs::metadata(home.join(name)).unwrap().permissions().mode() & 0o777;
            assert_eq!((mode("Try.clap/Contents/MacOS/Try"), mode("Try.clap/Contents/Info.plist")), (0o755, 0o644));
            assert_eq!(std::fs::read_to_string(home.join("Try.clap/Contents/Now")).unwrap(), "code");
        }
        // Once there, the pack is not needed any more, and nothing is left beside it.
        std::fs::remove_file(dir.path().join("try.zip")).unwrap();
        pack.unpack_from(dir.path(), &home).unwrap();
        assert_eq!(std::fs::read_dir(dir.path().join("profile")).unwrap().count(), 1);
    }

    #[test]
    fn a_damaged_pack_or_one_that_reaches_out_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("profile/try");
        for (items, damaged) in [(vec![("SOURCE.txt", "where", 0o100644)], true), (vec![("../out.txt", "no", 0o100644)], false), (vec![("a/link", "../../out", 0o120777), ("SOURCE.txt", "where", 0o100644)], false)] {
            let mut bytes = packed(&items);
            let pack = pack(&bytes);
            if damaged { bytes[10] ^= 1; }
            std::fs::write(dir.path().join("try.zip"), &bytes).unwrap();
            assert!(pack.unpack_from(dir.path(), &home).is_err() || cfg!(not(unix)), "{items:?}");
            assert!(!home.exists() || cfg!(not(unix)) && !damaged);
            assert!(!dir.path().join("profile/out.txt").exists() && !dir.path().join("out").exists());
        }
    }

    #[test]
    fn an_index_says_what_there_is_without_a_file_being_opened() {
        let pack: &'static Pack = Box::leak(Box::new(pack(b"")));
        let files = pack.files();
        let (path, format, held) = &files[0];
        assert!(path.ends_with("Try.clap") && *format == Format::Clap);
        assert_eq!((held[0].kind, held[0].vendor.as_str(), held[1].kind, held[1].vendor.as_str()), (Kind::Instrument, "Somebody", Kind::Effect, "Else"));
        assert!(!path.exists());
        assert_eq!(crate::plugin_db::category(&held[0]), "Synth");
    }
}
