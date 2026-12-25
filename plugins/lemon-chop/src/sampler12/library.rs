// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::{Engine, PAD_COUNT};
use serde::Deserialize;
use std::{
    fs,
    io::{self, Cursor},
    path::{Component, Path, PathBuf},
    sync::Mutex,
};

const PACK_MARKER: &str = ".ml12-factory-v1";
const CATALOG: &str = "catalog.json";

struct FactoryPack {
    archive: &'static [u8],
    uri: &'static str,
    folder: &'static str,
}

impl FactoryPack {
    fn for_engine(engine: Engine) -> Self {
        match engine {
            Engine::Sp1200 => Self {
                archive: include_bytes!("editor/sp1200-library.zip"),
                uri: "ml12-sp1200://",
                folder: "",
            },
            Engine::S950 => Self {
                archive: include_bytes!("editor/s950-library.zip"),
                uri: "ml12-s950://",
                folder: "Akai Factory",
            },
        }
    }

    fn open(&self, engine: Engine, library: &Path) -> Result<PathBuf, String> {
        let path = if self.folder.is_empty() {
            library.to_path_buf()
        } else {
            library.join(self.folder)
        };
        install_factory(&path, self.archive)
            .map_err(|e| format!("Could not install {} library: {e}", engine.name()))?;
        Ok(path)
    }
}

pub(super) struct Kit {
    pub name: String,
    pub samples: [String; PAD_COUNT],
}

#[derive(Deserialize)]
struct CatalogEntry {
    name: String,
    samples: Vec<PathBuf>,
}

pub(super) fn root(engine: Engine) -> Option<PathBuf> {
    let profile = os_paths::user_file("ML 12 Bit")?;
    let library = fs::read_to_string(profile.join("library_root.txt"))
        .ok()
        .map(|text| PathBuf::from(text.trim().trim_start_matches('\u{feff}')))
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| profile.join("Library"));
    Some(library.join(engine.name()))
}

pub(super) fn open(engine: Engine) -> Result<Vec<Kit>, String> {
    let library = root(engine).ok_or("No ML 12 Bit sample library folder.")?;
    kits_in(engine, &library)
}

fn kits_in(engine: Engine, library: &Path) -> Result<Vec<Kit>, String> {
    let pack = FactoryPack::for_engine(engine);
    let factory = pack.open(engine, library)?;
    let mut kits = read_catalog(&factory, Some(pack.uri))?;
    if engine == Engine::S950 {
        // Keep previously configured S950 catalogs and sample folders available.
        if library.join(CATALOG).is_file() {
            kits.extend(read_catalog(library, None)?);
        } else {
            let mut folders = fs::read_dir(library)
                .into_iter()
                .flatten()
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.is_dir() && p != &factory)
                .collect::<Vec<_>>();
            folders.sort();
            kits.extend(
                std::iter::once(library.to_path_buf())
                    .chain(folders)
                    .filter_map(|path| folder_kit(&path, None)),
            );
        }
    }
    Ok(kits)
}

fn read_catalog(root: &Path, uri: Option<&str>) -> Result<Vec<Kit>, String> {
    let json = fs::read(root.join(CATALOG))
        .map_err(|e| format!("Could not read the sample library catalog: {e}"))?;
    let entries: Vec<CatalogEntry> =
        serde_json::from_slice(&json).map_err(|_| "Could not read the sample library catalog.")?;
    Ok(entries
        .into_iter()
        .filter_map(|entry| {
            let mut samples = std::array::from_fn(|_| String::new());
            for (slot, path) in samples.iter_mut().zip(&entry.samples) {
                if !valid_relative(path) {
                    return None;
                }
                *slot = match uri {
                    Some(uri) => format!("{uri}{}", path.to_string_lossy().replace('\\', "/")),
                    None => root.join(path).to_string_lossy().into_owned(),
                };
            }
            (!entry.samples.is_empty()).then_some(Kit {
                name: entry.name,
                samples,
            })
        })
        .collect())
}

fn valid_relative(path: &Path) -> bool {
    !path.as_os_str().is_empty() && path.components().all(|c| matches!(c, Component::Normal(_)))
}

pub(super) fn folder_kit(path: &Path, name: Option<String>) -> Option<Kit> {
    let mut files = fs::read_dir(path)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension().and_then(|s| s.to_str()).is_some_and(|ext| {
                    ext.eq_ignore_ascii_case("wav")
                        || ext.eq_ignore_ascii_case("aiff")
                        || ext.eq_ignore_ascii_case("aif")
                        || ext.eq_ignore_ascii_case("flac")
                })
        })
        .collect::<Vec<_>>();
    files.sort();
    if files.is_empty() {
        return None;
    }
    let name = name.or_else(|| path.file_name().map(|s| s.to_string_lossy().into_owned()))?;
    let mut paths = files.into_iter();
    let samples = std::array::from_fn(|_| {
        paths
            .next()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    });
    Some(Kit { name, samples })
}

pub(super) fn resolve_sample(path: &str) -> Result<PathBuf, String> {
    for engine in [Engine::Sp1200, Engine::S950] {
        let pack = FactoryPack::for_engine(engine);
        if let Some(relative) = path.strip_prefix(pack.uri) {
            let relative = Path::new(relative);
            if !valid_relative(relative) {
                return Err("Invalid bundled sample path.".into());
            }
            let library = root(engine).ok_or("No ML 12 Bit sample library folder.")?;
            return Ok(pack.open(engine, &library)?.join(relative));
        }
    }
    Ok(PathBuf::from(path))
}

fn install_factory(root: &Path, bytes: &[u8]) -> io::Result<()> {
    static INSTALL: Mutex<()> = Mutex::new(());
    let _guard = INSTALL
        .lock()
        .map_err(|e| io::Error::other(e.to_string()))?;
    if root.join(PACK_MARKER).is_file() && root.join(CATALOG).is_file() {
        return Ok(());
    }
    let parent = root
        .parent()
        .ok_or_else(|| io::Error::other("Missing library parent"))?;
    fs::create_dir_all(parent)?;
    let stage = tempfile::Builder::new()
        .prefix(".ml12-pack-")
        .tempdir_in(parent)?;
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let relative = entry
            .enclosed_name()
            .ok_or_else(|| io::Error::other("Invalid bundled sample path"))?;
        let destination = stage.path().join(relative);
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = fs::File::create(destination)?;
        io::copy(&mut entry, &mut out)?;
    }
    fs::write(stage.path().join(PACK_MARKER), [])?;
    // A second process can finish installing the same library while this one extracts it.
    match fs::rename(stage.path(), root) {
        Ok(()) => Ok(()),
        Err(_) if root.join(PACK_MARKER).is_file() && root.join(CATALOG).is_file() => Ok(()),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_archive_extracts_and_contains_complete_portable_library() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("SP-1200");
        let pack = FactoryPack::for_engine(Engine::Sp1200);
        install_factory(&path, pack.archive).unwrap();
        install_factory(&path, pack.archive).unwrap();
        let catalog: Vec<CatalogEntry> =
            serde_json::from_slice(&fs::read(path.join("catalog.json")).unwrap()).unwrap();
        assert_eq!(catalog.len(), 29);
        assert!(
            catalog
                .iter()
                .flat_map(|kit| &kit.samples)
                .all(|file| path.join(file).is_file())
        );
        let mut stack = vec![path];
        let (mut wav, mut hfe, mut nov) = (0, 0, 0);
        while let Some(folder) = stack.pop() {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    stack.push(path);
                } else if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
                    match ext.to_ascii_lowercase().as_str() {
                        "wav" => wav += 1,
                        "hfe" => hfe += 1,
                        "nov" => nov += 1,
                        _ => {}
                    }
                }
            }
        }
        assert_eq!((wav, hfe, nov), (1030, 20, 30));
    }

    #[test]
    fn s950_bank_installs_alongside_user_files_and_maps_every_wav() {
        let temp = tempfile::tempdir().unwrap();
        let library = temp.path().join("S950");
        let custom = library.join("Personal");
        fs::create_dir_all(&custom).unwrap();
        fs::write(custom.join("custom.wav"), b"personal file").unwrap();
        let pack = FactoryPack::for_engine(Engine::S950);
        let path = pack.open(Engine::S950, &library).unwrap();
        assert_eq!(pack.open(Engine::S950, &library).unwrap(), path);
        assert_eq!(
            fs::read(custom.join("custom.wav")).unwrap(),
            b"personal file"
        );
        let mut kits = kits_in(Engine::S950, &library).unwrap();
        let personal = kits.pop().unwrap();
        assert_eq!(personal.name, "Personal");
        assert_eq!(Path::new(&personal.samples[0]), custom.join("custom.wav"));
        assert_eq!(kits.len(), 117);
        assert_eq!(kits[0].name, "Akai Studio Drums");
        let files = kits
            .iter()
            .flat_map(|kit| &kit.samples)
            .filter(|sample| !sample.is_empty())
            .map(|sample| sample.strip_prefix("ml12-s950://").unwrap())
            .collect::<std::collections::HashSet<_>>();
        assert_eq!(files.len(), 874);
        assert!(files.iter().all(|file| path.join(file).is_file()));
        let sample = os_engine::sample::load(
            &path.join(files.iter().find(|f| f.ends_with("BASS DRUM.wav")).unwrap()),
        )
        .unwrap();
        assert!(sample.frames() > 8 && sample.left.iter().any(|x| x.abs() > 0.05));
        let archive = zip::ZipArchive::new(Cursor::new(pack.archive)).unwrap();
        assert_eq!(
            archive
                .file_names()
                .map(Result::unwrap)
                .filter(|name| name.ends_with(".exs"))
                .count(),
            234
        );
    }
}
