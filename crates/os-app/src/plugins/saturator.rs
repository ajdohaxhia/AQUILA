// SPDX-License-Identifier: GPL-3.0-or-later
use super::Available;
use os_host::{Descriptor, Format};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const NAME: &str = "ML Saturator";
pub const ID: &str = "de.michaellane.ml-saturator";
pub const VISIBILITY: &str = "visible_plugin-saturator";
const BUNDLED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ml-saturator.clap"));
const FILE: &str = "ML Saturator.clap";

fn module() -> Option<PathBuf> {
    if BUNDLED.is_empty() {
        return Some(std::env::current_exe().ok()?.parent()?.join("Builtin Plugins").join(FILE));
    }
    use sha2::{Digest, Sha256};
    let hash = format!("{:x}", Sha256::digest(BUNDLED));
    let dir = os_paths::user_dir()?.join("Builtin Plugins").join(hash);
    let path = dir.join(FILE);
    static EXTRACTED: OnceLock<Option<()>> = OnceLock::new();
    EXTRACTED.get_or_init(|| {
        install(&dir, &path).map_err(|error| eprintln!("ML Saturator: {error}")).ok()
    }).as_ref()?;
    Some(path)
}

#[cfg(not(target_os = "macos"))]
fn install(dir: &Path, path: &Path) -> std::io::Result<()> {
    use std::io::Write;
    if std::fs::read(path).is_ok_and(|bytes| bytes == BUNDLED) {
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(BUNDLED)?;
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt;
        file.as_file().set_permissions(std::fs::Permissions::from_mode(0o700))?;
    }
    file.persist(path)?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn install(dir: &Path, path: &Path) -> std::io::Result<()> {
    if path.is_dir() {
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    let scratch = tempfile::tempdir_in(dir)?;
    zip::ZipArchive::new(std::io::Cursor::new(BUNDLED))?.extract(scratch.path())?;
    match std::fs::rename(scratch.path().join(FILE), path) {
        Err(_) if path.is_dir() => Ok(()), // Another process installed the same bundle.
        result => result,
    }
}

pub fn is_builtin(d: &Descriptor) -> bool {
    d.format == Format::Clap
        && d.id == ID
        && d.vendor == "ML Studio"
        && module().is_some_and(|p| p == d.path)
}
#[cfg(test)]
pub(crate) fn is_installed() -> bool {
    !BUNDLED.is_empty() || module().is_some_and(|path| path.exists())
}

pub(super) fn available() -> Option<Available> {
    static EFFECT: OnceLock<Option<Available>> = OnceLock::new();
    EFFECT
        .get_or_init(|| {
            let path = module()?;
            if !path.exists() {
                return None;
            }
            let lib = super::load_file(&path, Format::Clap)
                .map_err(|e| eprintln!("ML Saturator: {e}"))
                .ok()?;
            let desc = lib
                .plugins()
                .iter()
                .find(|d| d.name == NAME && is_builtin(d))?
                .clone();
            Some(Available { lib, desc })
        })
        .clone()
}
