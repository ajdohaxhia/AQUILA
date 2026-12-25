// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Rename the standard profile while preserving the absolute paths already stored in songs and settings.

use crate::{APP_NAME, LEGACY_APP};
use std::{
    fs::{self, Metadata, OpenOptions},
    io,
    path::{Path, PathBuf},
};

const WORK: &str = ".ml-studio-profile-migration";
const STAGED_LINK: &str = "legacy-profile";

fn metadata(path: &Path) -> io::Result<Option<Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn ordinary_directory(meta: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & REPARSE_POINT != 0 { return false; }
    }
    meta.is_dir()
}

#[cfg(windows)]
fn make_link(target: &Path, link: &Path) -> io::Result<()> {
    junction::create(target, link)
}

#[cfg(unix)]
fn make_link(target: &Path, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

#[cfg(windows)]
fn read_link(link: &Path) -> io::Result<PathBuf> {
    junction::get_target(link)
}

#[cfg(unix)]
fn read_link(link: &Path) -> io::Result<PathBuf> {
    fs::read_link(link)
}

pub(super) fn migrate(root: &Path) -> io::Result<()> {
    let legacy = root.join(LEGACY_APP);
    let current = root.join(APP_NAME);
    let work = root.join(WORK);
    let staged = work.join(STAGED_LINK);

    let old = metadata(&legacy)?;
    let new = metadata(&current)?;
    let starting = old.as_ref().is_some_and(ordinary_directory) && new.is_none();
    if !starting && metadata(&staged)?.is_none() { return Ok(()); }

    if let Err(error) = fs::create_dir(&work)
        && error.kind() != io::ErrorKind::AlreadyExists
    {
        return Err(error);
    }
    if !metadata(&work)?.as_ref().is_some_and(ordinary_directory) {
        return Err(io::Error::other("the profile migration workspace is unavailable"));
    }
    let lock_path = work.join("lock");
    if metadata(&lock_path)?.is_some_and(|entry| !entry.is_file()) {
        return Err(io::Error::other("the profile migration lock is unavailable"));
    }
    let lock = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(lock_path)?;
    lock.lock()?;

    // Recheck after another launch may have completed the rename.
    let old = metadata(&legacy)?;
    let new = metadata(&current)?;
    let mut moved = false;
    if old.as_ref().is_some_and(ordinary_directory) && new.is_none() {
        // Prepare the compatibility path first. Unsupported permissions or
        // filesystems leave the original directory available.
        if metadata(&staged)?.as_ref().is_some_and(ordinary_directory) {
            fs::remove_dir(&staged)?;
        }
        if metadata(&staged)?.is_none() {
            if let Err(error) = make_link(&current, &staged) {
                // Junction creation can leave an empty directory behind.
                if metadata(&staged)?.as_ref().is_some_and(ordinary_directory) {
                    let _ = fs::remove_dir(&staged);
                }
                return Err(error);
            }
        }
        verify_link(&staged, &current)?;
        fs::rename(&legacy, &current)?;
        moved = true;
    } else {
        if old.is_some() || !new.as_ref().is_some_and(ordinary_directory) || metadata(&staged)?.is_none() {
            return Ok(());
        }
        // Finish a move interrupted before the legacy link was put in place.
        verify_link(&staged, &current)?;
    }

    // A staged link, with the old name absent and the new directory in place,
    // also completes an interrupted migration on the next launch.
    if let Err(error) = fs::rename(&staged, &legacy) {
        if moved && metadata(&legacy)?.is_none() {
            fs::rename(&current, &legacy)?;
        }
        return Err(error);
    }
    Ok(())
}

fn verify_link(link: &Path, target: &Path) -> io::Result<()> {
    if read_link(link)? == target {
        Ok(())
    } else {
        Err(io::Error::other("the staged profile link points to a different directory"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("ml-studio-{name}-{}", std::process::id()));
            fs::create_dir(&root).unwrap();
            Self(root)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn profile_migration_keeps_settings_presets_activation_and_absolute_paths() {
        let root = Fixture::new("profile-migration");
        let legacy = root.0.join(LEGACY_APP);
        let current = root.0.join(APP_NAME);
        let files = [
            "settings.txt", "Mixer Presets/Track States/Vocal.mltrack",
            "Licenses/ML Studio Supporter.mlsupport", "Samples/old reference.wav",
        ];
        for name in files {
            let path = legacy.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, name).unwrap();
        }
        migrate(&root.0).unwrap();
        migrate(&root.0).unwrap();
        assert!(ordinary_directory(&fs::symlink_metadata(&current).unwrap()));
        assert!(!ordinary_directory(&fs::symlink_metadata(&legacy).unwrap()));
        assert_eq!(crate::profile_dir(&root.0, false), current);
        for name in files {
            assert_eq!(fs::read_to_string(current.join(name)).unwrap(), name);
            assert_eq!(fs::read_to_string(legacy.join(name)).unwrap(), name);
        }
    }

    #[test]
    fn profile_migration_preserves_distinct_profiles_and_skips_fresh_installs() {
        let root = Fixture::new("profile-migration-distinct");
        migrate(&root.0).unwrap();
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 0);
        for name in [LEGACY_APP, APP_NAME] {
            let folder = root.0.join(name);
            fs::create_dir(&folder).unwrap();
            fs::write(folder.join("settings.txt"), name).unwrap();
        }
        migrate(&root.0).unwrap();
        for name in [LEGACY_APP, APP_NAME] {
            assert_eq!(fs::read_to_string(root.0.join(name).join("settings.txt")).unwrap(), name);
        }
    }

    #[test]
    fn profile_migration_recovers_after_the_directory_move() {
        let root = Fixture::new("profile-migration-interrupted");
        let current = root.0.join(APP_NAME);
        let legacy = root.0.join(LEGACY_APP);
        let work = root.0.join(WORK);
        fs::create_dir(&work).unwrap();
        fs::create_dir(&legacy).unwrap();
        fs::write(legacy.join("settings.txt"), "saved").unwrap();
        let staged = work.join(STAGED_LINK);
        make_link(&current, &staged).unwrap();
        fs::rename(&legacy, &current).unwrap();
        migrate(&root.0).unwrap();
        assert_eq!(fs::read_to_string(legacy.join("settings.txt")).unwrap(), "saved");
        assert!(metadata(&staged).unwrap().is_none());
    }

    #[test]
    fn profile_migration_preserves_the_original_if_the_link_cannot_be_prepared() {
        let root = Fixture::new("profile-migration-conflict");
        let legacy = root.0.join(LEGACY_APP);
        let work = root.0.join(WORK);
        fs::create_dir(&legacy).unwrap();
        fs::create_dir(&work).unwrap();
        fs::write(legacy.join("settings.txt"), "saved").unwrap();
        fs::write(work.join(STAGED_LINK), "occupied").unwrap();
        assert!(migrate(&root.0).is_err());
        assert_eq!(fs::read_to_string(legacy.join("settings.txt")).unwrap(), "saved");
        assert!(!root.0.join(APP_NAME).exists());
    }

    #[test]
    fn concurrent_starts_complete_one_profile_migration() {
        let root = Fixture::new("profile-migration-concurrent");
        let legacy = root.0.join(LEGACY_APP);
        fs::create_dir(&legacy).unwrap();
        fs::write(legacy.join("settings.txt"), "saved").unwrap();
        std::thread::scope(|scope| {
            for _ in 0..4 { scope.spawn(|| migrate(&root.0).unwrap()); }
        });
        assert_eq!(fs::read_to_string(legacy.join("settings.txt")).unwrap(), "saved");
        assert_eq!(fs::read_to_string(root.0.join(APP_NAME).join("settings.txt")).unwrap(), "saved");
    }
}
