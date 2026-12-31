// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Plug-ins by others that come with AQUILA (`packaging/plugins`). Each lies packed beside the program, and an index says
//! what all of them hold: nothing is loaded, or even unpacked, to list them. The first time one is used it is unpacked
//! into the profile and loaded from there. A copy that the user has installed goes before the one that came along.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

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
    /// Folders of the pack that its plug-ins look for elsewhere, and where: sounds, pictures.
    #[serde(default)]
    places: Vec<(String, String)>,
}

#[derive(Clone, Debug, Deserialize)]
struct Bundle {
    path: String,
    format: String,
    /// The macOS it needs at least, as "13.3": AQUILA itself runs on older ones than some.
    #[serde(default)]
    system: String,
    plugins: Vec<Held>,
}

#[derive(Clone, Debug, Deserialize)]
struct Held { id: String, name: String, #[serde(default)] vendor: String, #[serde(default)] version: String, #[serde(default)] features: Vec<String>, kind: String }

/// Every pack holds it, and it appears in its place with all the rest at once.
const DONE: &str = "SOURCE.txt";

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
    PACKS.get_or_init(|| {
        let packs = folder().map(|f| read(&f)).unwrap_or_default();
        // One that the user has installed since has its folders of its own, and must find those.
        for (_, place) in packs.iter().flat_map(|pack| &pack.places) { if let Some(place) = Place::of(place) { place.give_way(); } }
        packs
    })
}

/// The project that the plug-in `uid` came with, if it did.
pub fn of(uid: &str) -> Option<&'static Pack> {
    static BY_UID: OnceLock<std::collections::HashMap<String, &'static Pack>> = OnceLock::new();
    BY_UID.get_or_init(|| packs().iter().flat_map(|pack| pack.files().into_iter().flat_map(|(_, _, held)| held).map(move |d| (d.uid(), pack))).collect()).get(uid).copied()
}

/// "13.3" as numbers that compare; nothing is less than any.
fn version(text: &str) -> (u32, u32) {
    let mut numbers = text.trim().split('.').map(|n| n.parse().unwrap_or(0));
    (numbers.next().unwrap_or(0), numbers.next().unwrap_or(0))
}

/// If a bundled plugin named `name` was skipped because it needs a newer macOS than `running`, returns that version.
pub fn required_macos_in<'a>(packs: &'a [Pack], name: &str, running: (u32, u32)) -> Option<&'a str> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    packs.iter().flat_map(|pack| &pack.bundles).find_map(|bundle| {
        (version(&bundle.system) > running
            && bundle.plugins.iter().any(|held| held.name.eq_ignore_ascii_case(name)))
        .then_some(bundle.system.as_str())
    })
}

/// If `name` is an included plugin skipped on this macOS version, returns the minimum macOS version string.
pub fn missing_for_system(name: &str) -> Option<&'static str> {
    required_macos_in(packs(), name, system())
}

/// This macOS; elsewhere nothing is asked for.
fn system() -> (u32, u32) {
    #[cfg(target_os = "macos")]
    {
        static SYSTEM: OnceLock<(u32, u32)> = OnceLock::new();
        *SYSTEM.get_or_init(|| {
            let (mut text, mut length) = ([0u8; 32], 32usize);
            // SAFETY: the name ends in a zero, and the answer is at most as long as it is told.
            let wrong = unsafe { libc::sysctlbyname(c"kern.osproductversion".as_ptr(), text.as_mut_ptr().cast(), &mut length, std::ptr::null_mut(), 0) };
            if wrong != 0 { return (u32::MAX, 0); }
            version(std::str::from_utf8(&text[..length.min(text.len())]).unwrap_or("").trim_end_matches('\0'))
        })
    }
    #[cfg(not(target_os = "macos"))]
    (u32::MAX, 0)
}

/// The pack whose own file `d` is: not a copy that the user has installed.
pub(super) fn holding(d: &Descriptor) -> Option<&'static Pack> {
    of(&d.uid()).filter(|pack| pack.home().is_some_and(|home| d.path.starts_with(home)))
}

impl Pack {
    /// Its place in the profile. Another version gets another one, so that a song that is open keeps its own.
    fn home(&self) -> Option<PathBuf> { os_paths::user_file(&format!("Included plug-ins/{}-{}", self.id, self.sha256.get(..12)?)) }

    /// Its files, with what each holds.
    pub(super) fn files(&'static self) -> Vec<(PathBuf, Format, Vec<Descriptor>)> {
        let Some(home) = self.home() else { return Vec::new() };
        self.bundles.iter().filter(|bundle| version(&bundle.system) <= system()).filter_map(|bundle| {
            let (format, path) = (Format::parse(&bundle.format)?, bundle.path.split('/').fold(home.clone(), |at, part| at.join(part)));
            let descriptor = |held: &Held| Descriptor {
                format, id: held.id.clone(), name: held.name.clone(), version: held.version.clone(), path: path.clone(),
                features: held.features.iter().chain((!self.kind.is_empty()).then_some(&self.kind)).cloned().collect(),
                vendor: if held.vendor.is_empty() { self.by.clone() } else { held.vendor.clone() },
                kind: if held.kind == "instrument" { Kind::Instrument } else { Kind::Effect },
            };
            Some((path.clone(), format, bundle.plugins.iter().map(descriptor).collect()))
        }).collect()
    }

    /// Whether it can be loaded without waiting for it to be unpacked. The first question sets about that beside the
    /// program; when it has ended, well or not, the answer is yes, and loading says what went wrong.
    pub(super) fn ready(&'static self) -> bool {
        let Some(home) = self.home() else { return true };
        home.join(DONE).is_file() || self.beside(|| self.unpack())
    }

    fn beside(&'static self, unpack: impl FnOnce() -> Result<(), String> + Send + 'static) -> bool {
        static ENDED: Mutex<BTreeMap<&str, bool>> = Mutex::new(BTreeMap::new());
        let set = |ended| { ENDED.lock().unwrap_or_else(|e| e.into_inner()).insert(self.sha256.as_str(), ended); };
        if let Some(&ended) = ENDED.lock().unwrap_or_else(|e| e.into_inner()).get(self.sha256.as_str()) { return ended; }
        set(false);
        let started = std::thread::Builder::new().name("unpack a plug-in".into()).spawn(move || { let _ = unpack(); set(true); });
        if started.is_err() { set(true); }
        started.is_err()
    }

    /// Unpacks it into the profile, if that has not been done.
    pub(super) fn unpack(&self) -> Result<(), String> {
        let home = self.home().ok_or("there is no profile folder")?;
        self.unpack_from(&folder().ok_or("the included plug-ins are not there")?, &home)?;
        for (inside, place) in &self.places {
            let Some(place) = Place::of(place) else { continue };
            // It can play without, only with fewer sounds or another face.
            if let Err(e) = place.lead_to(&home.join(inside)) { eprintln!("[plugins] {}: {inside}: {e}", self.name); }
        }
        Ok(())
    }

    fn unpack_from(&self, from: &Path, home: &Path) -> Result<(), String> {
        // One at a time: who comes second finds it done.
        static ONE: Mutex<()> = Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        if home.join(DONE).is_file() { return Ok(()); }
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

/// Where a plug-in looks for its folder: the user's own place for it, and those where its maker's installer puts it for
/// everybody. A link in the first leads to the pack's folder, so nothing is there twice.
struct Place { own: PathBuf, all: Vec<PathBuf> }

impl Place {
    /// `{data}/…` and, on Windows, `{roaming}/…` begin where programs keep their data on this system.
    fn of(place: &str) -> Option<Place> {
        let (root, name) = place.split_once('/')?;
        let var = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
        let (own, all) = if cfg!(target_os = "macos") {
            (var("HOME")?.join("Library/Application Support"), vec![PathBuf::from("/Library/Application Support")])
        } else if cfg!(windows) {
            (var(if root == "{roaming}" { "APPDATA" } else { "LOCALAPPDATA" })?, var("PROGRAMDATA").into_iter().collect())
        } else {
            (var("XDG_DATA_HOME").or_else(|| Some(var("HOME")?.join(".local/share")))?, vec!["/usr/share".into(), "/usr/local/share".into()])
        };
        Some(Place { own: own.join(name), all: all.into_iter().map(|p| p.join(name)).collect() })
    }

    /// Where the link there leads, if there is one and it was made here.
    fn ours(&self) -> Option<PathBuf> {
        let to = link::read(&self.own)?;
        to.components().any(|c| c.as_os_str() == "Included plug-ins").then_some(to)
    }

    /// Takes the link away where the maker's installer has been since. Whether it has.
    fn give_way(&self) -> bool {
        let installed = self.all.iter().any(|p| p.is_dir());
        if installed && self.ours().is_some() { let _ = link::remove(&self.own); }
        installed
    }

    /// Leads to `folder`. What is there already is the user's, and stays.
    fn lead_to(&self, folder: &Path) -> std::io::Result<()> {
        if !folder.is_dir() || self.give_way() { return Ok(()); }
        match self.ours() {
            Some(to) if to == folder => return Ok(()),
            Some(_) => link::remove(&self.own)?,
            None if self.own.symlink_metadata().is_ok() => return Ok(()),
            None => {}
        }
        if let Some(above) = self.own.parent() { std::fs::create_dir_all(above)?; }
        link::make(folder, &self.own)
    }
}

/// Links to folders: on Windows the kind that needs no special rights.
mod link {
    use std::io::Result;
    use std::path::{Path, PathBuf};
    #[cfg(unix)]
    pub fn make(to: &Path, at: &Path) -> Result<()> { std::os::unix::fs::symlink(to, at) }
    #[cfg(unix)]
    pub fn read(at: &Path) -> Option<PathBuf> { std::fs::read_link(at).ok() }
    #[cfg(unix)]
    pub fn remove(at: &Path) -> Result<()> { std::fs::remove_file(at) }
    #[cfg(windows)]
    pub fn make(to: &Path, at: &Path) -> Result<()> { junction::create(to, at) }
    #[cfg(windows)]
    pub fn read(at: &Path) -> Option<PathBuf> { junction::get_target(at).ok() }
    #[cfg(windows)]
    pub fn remove(at: &Path) -> Result<()> { std::fs::remove_dir(at) }
    #[cfg(not(any(unix, windows)))]
    pub fn make(_: &Path, _: &Path) -> Result<()> { Ok(()) }
    #[cfg(not(any(unix, windows)))]
    pub fn read(_: &Path) -> Option<PathBuf> { None }
    #[cfg(not(any(unix, windows)))]
    pub fn remove(_: &Path) -> Result<()> { Ok(()) }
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
    fn a_pack_is_unpacked_beside_the_program_once() {
        let dir: &'static Path = Box::leak(Box::new(tempfile::tempdir().unwrap().keep()));
        let bytes = packed(&[("Try.clap", "code beside", 0o100755), ("SOURCE.txt", "where", 0o100644)]);
        std::fs::write(dir.join("try.zip"), &bytes).unwrap();
        let mut damaged = pack(&bytes);
        damaged.sha256 = "0".repeat(64);
        for (pack, whole) in [(pack(&bytes), true), (damaged, false)] {
            let pack: &'static Pack = Box::leak(Box::new(pack));
            let home = dir.join(format!("profile/{whole}"));
            let ask = { let home = home.clone(); move || { let home = home.clone(); pack.beside(move || pack.unpack_from(dir, &home)) } };
            assert!(!ask(), "it is only begun");
            let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while !ask() { assert!(std::time::Instant::now() < until); std::thread::yield_now(); }
            assert_eq!(home.join("Try.clap").is_file(), whole);
        }
        std::fs::remove_dir_all(dir).unwrap();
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
    fn a_folder_that_a_plug_in_looks_for_elsewhere_is_found_there_unless_there_is_one() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        let place = Place { own: at("user/Maker/Synth"), all: vec![at("all/Maker/Synth")] };
        for version in ["1", "2"] {
            let folder = at("profile/Included plug-ins").join(format!("synth-{version}/Sounds"));
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("which"), version).unwrap();
            place.lead_to(&folder).unwrap();
            // A new version's takes the place of the last one's.
            assert_eq!(std::fs::read_to_string(place.own.join("which")).unwrap(), version);
        }
        // Its maker's own gets the way, and nothing of the pack is lost with the link.
        std::fs::create_dir_all(at("all/Maker/Synth")).unwrap();
        assert!(place.give_way() && !place.own.exists());
        assert!(at("profile/Included plug-ins/synth-2/Sounds/which").is_file());
        std::fs::remove_dir_all(at("all")).unwrap();
        // The user's own folder is not touched.
        std::fs::create_dir_all(&place.own).unwrap();
        std::fs::write(place.own.join("which"), "mine").unwrap();
        place.lead_to(&at("profile/Included plug-ins/synth-2/Sounds")).unwrap();
        assert_eq!(std::fs::read_to_string(place.own.join("which")).unwrap(), "mine");
    }

    #[test]
    fn one_that_needs_a_newer_system_is_not_listed() {
        assert!(version("") < version("9") && version("10.15") < version("11.0") && version("13.3") < version("13.10") && version("12") == version("12.0.1"));
        assert!(system() >= (10, 13), "{:?}", system());
        let mut late = pack(b"");
        late.bundles[0].system = "10.13".into();
        let mut never = late.clone();
        never.bundles[0].system = "999.0".into();
        let count = |pack: Pack| Box::leak(Box::new(pack)).files().len();
        assert_eq!((count(late), count(never)), (1, if cfg!(target_os = "macos") { 0 } else { 1 }));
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

    #[test]
    fn required_macos_in_reports_skipped_included_plugins() {
        let mut p = pack(b"");
        p.bundles[0].system = "14.2".into();
        let packs = [p];
        let want = cfg!(target_os = "macos").then_some("14.2");
        assert_eq!(required_macos_in(&packs, "try", (12, 0)), want);
        assert_eq!(required_macos_in(&packs, "Try FX", (14, 1)), want);
        assert_eq!(required_macos_in(&packs, "Try", (14, 2)), None);
        assert_eq!(required_macos_in(&packs, "Other", (12, 0)), None);
    }
}
