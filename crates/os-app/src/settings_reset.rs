// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use crate::dialog::{spans, Answer, Kind, Msg, Then};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

pub(crate) const LABEL: &str = "Reset all settings";
pub(crate) const VISIBILITY: &str = "visible_reset-all-settings";

const PENDING: &str = ".settings-reset-pending";
const LEASE: &str = ".settings-session.lock";

// The main store holds editor, device-independent, shortcut, menu, toolbar, visibility,
// theme and layout keys. These are the remaining per-profile preference stores and caches.
// Keep project media, named presets/themes/layouts, licence files and components in place.
const STORES: &[&str] = &[
    "settings.txt",
    "settings.txt.tmp",
    "audio.txt",
    "animations.txt",
    "autoscroll.txt",
    "browser.txt",
    "browser_folders.txt",
    "cables.txt",
    "cpu_panel.txt",
    "current.flstheme",
    "design.txt",
    "groups.txt",
    "metronome.txt",
    "monitor.txt",
    "pianoroll.txt",
    "plugins.json",
    "plugin_cache.json",
    "pure-player-library-folder.txt",
    "freesound-full-library.txt",
    "ml-eq-editor-size.json",
    "sampler-history.txt",
    "snap.txt",
    "tapper.txt",
    "theme.txt",
    "ML Drums/config.json",
    "Settings/arranger-library-v1.seen",
];

pub(crate) fn confirm(app: &mut crate::app::App) {
    if app.audio_rec.is_some() {
        app.tell(Kind::Info, LABEL, spans(&["Stop recording before resetting settings."]));
        return;
    }
    app.show_msg(Msg::new(
        Kind::Question,
        LABEL,
        spans(&["Restore the default appearance, audio and MIDI settings, shortcuts, menus, and workspace?\n\nAQUILA will close and apply the reset the next time it opens. Close any other ML Studio windows using this profile before reopening.\n\nProjects, presets, samples, and activation stay in place. A backup of your current settings is saved in your user data folder."]),
        &[Answer::Yes, Answer::Cancel],
        Then::ResetSettings,
    ).labelled(&["Reset settings", "Cancel"]));
}

pub(crate) fn queue() -> io::Result<()> {
    let profile = os_paths::user_dir()
        .ok_or_else(|| io::Error::other("The AQUILA user data folder is unavailable."))?;
    queue_in(&profile)
}

fn queue_in(profile: &Path) -> io::Result<()> {
    fs::create_dir_all(profile)?;
    let pending = fs::canonicalize(profile)?.join(PENDING);
    match fs::create_dir(&pending) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            checked_directory(&pending).map(|_| ())
        }
        Err(error) => Err(error),
    }
}

type Notice = Option<(Kind, String)>;

pub(crate) fn begin() -> io::Result<(Option<File>, Notice)> {
    let Some(profile) = os_paths::user_dir() else { return Ok((None, None)) };
    let (lease, notice) = begin_in(&profile)?;
    Ok((Some(lease), notice))
}

fn begin_in(profile: &Path) -> io::Result<(File, Notice)> {
    fs::create_dir_all(profile)?;
    // The launcher may use a compatibility junction. Resolve it once so leases and
    // backups follow the actual profile, including when Stock and Development share it.
    let profile = fs::canonicalize(profile)?;
    let lease = OpenOptions::new().create(true).truncate(false).read(true).write(true)
        .open(profile.join(LEASE))?;
    if !profile.join(PENDING).exists() {
        lease.lock_shared()?;
        return Ok((lease, None));
    }

    let notice = match lease.try_lock() {
        Ok(()) => {
            let result = apply(&profile);
            lease.unlock()?;
            match result {
                Ok(Some(backup)) => Some((Kind::Info, format!(
                    "Settings were reset to defaults. Your previous settings are in {} in your user data folder.",
                    backup.display()
                ))),
                Ok(None) => None,
                Err(error) => Some((Kind::Error, format!(
                    "Could not finish the settings reset: {error}\n\nClose AQUILA and reopen it to try again."
                ))),
            }
        }
        Err(TryLockError::WouldBlock) => None,
        Err(TryLockError::Error(error)) => return Err(error),
    };
    lease.lock_shared()?;
    let notice = notice.or_else(|| profile.join(PENDING).exists().then(|| (Kind::Info,
        "Settings reset is waiting. Close all AQUILA windows using this profile, then reopen AQUILA.".into())));
    Ok((lease, notice))
}

fn checked_directory(path: &Path) -> io::Result<PathBuf> {
    let resolved = fs::canonicalize(path)?;
    if resolved != path || !fs::metadata(path)?.is_dir() {
        return Err(io::Error::other(format!("Unexpected profile directory: {}", path.display())));
    }
    Ok(resolved)
}

fn plain_file(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(info) if info.is_file() && !info.file_type().is_symlink() => Ok(true),
        Ok(_) => Err(io::Error::other(format!("Unexpected settings file: {}", path.display()))),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn apply(profile: &Path) -> io::Result<Option<PathBuf>> {
    let pending = profile.join(PENDING);
    if !pending.exists() { return Ok(None); }
    checked_directory(&pending)?;

    let mut moves = Vec::new();
    for relative in STORES {
        let source = profile.join(relative);
        let backup = pending.join(relative);
        let has_source = plain_file(&source)?;
        let has_backup = plain_file(&backup)?;
        if has_source { checked_directory(source.parent().unwrap())?; }
        if has_backup { checked_directory(backup.parent().unwrap())?; }
        if has_source && has_backup {
            return Err(io::Error::other(format!("Two copies of {} were found. Both were kept.", relative)));
        }
        if has_source {
            let parent = backup.parent().unwrap();
            fs::create_dir_all(parent)?;
            checked_directory(parent)?;
            moves.push((source, backup));
        }
    }

    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map_err(io::Error::other)?.as_nanos();
    let name = PathBuf::from(format!("Settings reset backup {stamp}"));
    let mut moved = 0;
    let result = (|| {
        for (source, backup) in &moves {
            fs::rename(source, backup)?;
            moved += 1;
        }
        fs::rename(&pending, profile.join(&name))
    })();
    if let Err(error) = result {
        for (source, backup) in moves[..moved].iter().rev() {
            if let Err(restore) = fs::rename(backup, source) {
                return Err(io::Error::other(format!("{error}. Could not restore {}: {restore}", source.display())));
            }
        }
        return Err(error);
    }
    Ok(Some(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_reset_waits_for_other_windows_and_backs_up_configuration() {
        let temp = tempfile::tempdir().unwrap();
        let profile = fs::canonicalize(temp.path()).unwrap();
        for path in STORES.iter().copied().chain([
            "Projects/Mix.lmn", "Samples/Take.wav", "Recorded/Take.wav",
            "Presets/Synth.fst", "Templates/My template.lmn", "themes/My theme.flstheme",
            "Window layouts/My layout.lslayout", "Licenses/ML Studio Supporter.mlsupport",
            "ML Drums/Exports/Beat.wav", "Stem separation/ready.txt",
        ]) {
            let path = profile.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, path.file_name().unwrap().as_encoded_bytes()).unwrap();
        }

        let (first, _) = begin_in(&profile).unwrap();
        queue_in(&profile).unwrap();
        assert!(profile.join("settings.txt").is_file());

        let (second, notice) = begin_in(&profile).unwrap();
        assert!(notice.unwrap().1.contains("waiting"));
        assert!(profile.join("settings.txt").is_file());
        drop((first, second));

        // Simulate an interrupted reset that had already moved a settings file.
        fs::rename(profile.join("audio.txt"), profile.join(PENDING).join("audio.txt")).unwrap();
        let (lease, notice) = begin_in(&profile).unwrap();
        assert!(notice.unwrap().1.contains("reset to defaults"));
        let backup = fs::read_dir(&profile).unwrap().filter_map(Result::ok)
            .find(|entry| entry.file_name().to_string_lossy().starts_with("Settings reset backup ")).unwrap().path();
        assert!(!profile.join(PENDING).exists());
        for path in STORES {
            assert!(!profile.join(path).exists(), "{path}");
            assert!(backup.join(path).is_file(), "{path}");
        }
        for path in ["Projects/Mix.lmn", "Samples/Take.wav", "Recorded/Take.wav",
            "Presets/Synth.fst", "Templates/My template.lmn", "themes/My theme.flstheme",
            "Window layouts/My layout.lslayout", "Licenses/ML Studio Supporter.mlsupport",
            "ML Drums/Exports/Beat.wav", "Stem separation/ready.txt"] {
            assert!(profile.join(path).is_file(), "{path}");
        }
        drop(lease);
        assert!(begin_in(&profile).unwrap().1.is_none());
    }
}
