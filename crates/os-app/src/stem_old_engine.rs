// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The separation engine of earlier versions: Python and PyTorch in a folder of their own. `stem_engine` has taken over
//! its work. Its folder is left alone; AQUILA asks once whether the engine may go.
use crate::{
    app::App,
    dialog::{spans, Answer, Kind, Msg, Then},
};
use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

/// The setting that remembers a "Keep".
const KEPT: &str = "stem_old_engine_kept";

/// What `look` found and `offer` has not asked about yet: the engine's folder and its size in bytes.
static FOUND: Mutex<Option<(PathBuf, u64)>> = Mutex::new(None);

/// Looks for an engine in `folder` that nothing needs any more. It has thousands of files, so this is for a worker's
/// thread.
pub(crate) fn look(folder: &Path) {
    if crate::settings_file::flag(KEPT, false) || needed(folder) {
        return;
    }
    let bytes = parts(folder).iter().map(|part| size(part)).sum();
    // A leftover log or lock is not worth a question.
    if bytes >= 1_000_000 {
        *FOUND.lock().unwrap_or_else(PoisonError::into_inner) = Some((folder.into(), bytes));
    }
}

/// Asks about the engine that `look` found, if any.
pub(crate) fn offer(app: &mut App) {
    let Some((folder, bytes)) = FOUND.lock().unwrap_or_else(PoisonError::into_inner).take() else { return };
    let question =
        format!("Remove the old separation engine ({:.1} GB)? The stems it made are kept.", bytes as f64 / 1e9);
    app.show_msg(
        Msg::new(Kind::Question, "Stem separation", spans(&[&question]), &[Answer::Yes, Answer::No],
            Then::StemOldEngine(folder))
            .labelled(&["Remove", "Keep"]),
    );
}

pub(crate) fn answer(app: &mut App, folder: PathBuf, remove: bool) {
    if remove {
        std::thread::spawn(move || clear(&folder));
        app.state.message = Some("Removing the old separation engine".into());
    } else {
        crate::settings_file::set_flag(KEPT, true);
    }
}

/// AQUILA only ever installed the engine with this model. With any other in the folder, something newer uses the engine,
/// as the drum pieces of ML Studio 1.2 do.
const MODEL: &str = "955717e8-8726e21a";

fn needed(folder: &Path) -> bool {
    entries(&folder.join("models")).any(|(name, _)| !name.to_string_lossy().starts_with(MODEL))
}

/// The engine's own files and folders. "Separated" is not one: projects use the stems in it.
fn parts(folder: &Path) -> Vec<PathBuf> {
    let ours = |name: &str| {
        matches!(name, "environment" | "python" | "torch" | "models" | "uv" | "uv.exe" | "separate.py"
            | "constraints.txt" | "ready.txt" | "setup.log" | "setup.previous.log" | "runtime.lock")
            || name.starts_with("uv-") && [".zip", ".gz", ".download"].iter().any(|end| name.ends_with(end))
    };
    entries(folder).filter(|(name, _)| name.to_str().is_some_and(ours)).map(|(_, path)| path).collect()
}

fn entries(folder: &Path) -> impl Iterator<Item = (OsString, PathBuf)> {
    fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| (entry.file_name(), entry.path()))
}

fn size(path: &Path) -> u64 {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => entries(path).map(|(_, path)| size(&path)).sum(),
        Ok(m) => m.len(),
        Err(_) => 0,
    }
}

fn clear(folder: &Path) {
    for part in parts(folder) {
        let is_dir = fs::symlink_metadata(&part).is_ok_and(|m| m.is_dir());
        let _ = if is_dir { fs::remove_dir_all(part) } else { fs::remove_file(part) };
    }
    // Goes only if it is empty.
    let _ = fs::remove_dir(folder);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialog::{Body, DHit};

    #[test]
    fn only_the_engine_itself_goes_and_only_when_asked() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("demucs");
        let put = |file: &str, bytes: u64| {
            let file = old.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::File::create(file).unwrap().set_len(bytes).unwrap();
        };
        let question = |app: &App| match &app.state.dialogs.last()?.body {
            Body::Msg(m) => Some(m.plain()),
            _ => None,
        };
        let mut app = App::new(None);
        let ask = |app: &mut App| {
            look(&old);
            offer(app);
            question(app)
        };
        assert_eq!(ask(&mut app), None, "there is no engine");
        for file in ["python/lib.so", "models/955717e8-8726e21a.th", "uv", "uv-x86_64.zip", "ready.txt",
            "Separated/.ml-stems-1-a/vocals.wav", "my notes.txt"]
        {
            put(file, 100);
        }
        assert_eq!(ask(&mut app), None, "a leftover is not worth a question");
        put("environment/lib/torch.so", 2_300_000_000);
        put("models/drums.ckpt", 100);
        assert_eq!(ask(&mut app), None, "the drum pieces need the engine");
        fs::remove_file(old.join("models/drums.ckpt")).unwrap();
        let text = "Remove the old separation engine (2.3 GB)? The stems it made are kept.";
        assert_eq!(ask(&mut app).as_deref(), Some(text));
        app.dialog_click(DHit::Button(1));
        assert!(old.join("environment/lib/torch.so").is_file(), "Keep keeps it");
        assert_eq!(ask(&mut app), None, "and AQUILA does not ask again");

        clear(&old);
        let mut left: Vec<_> = entries(&old).map(|(name, _)| name).collect();
        left.sort();
        assert_eq!(left, ["Separated", "my notes.txt"]);
        assert!(old.join("Separated/.ml-stems-1-a/vocals.wav").is_file());
    }
}
