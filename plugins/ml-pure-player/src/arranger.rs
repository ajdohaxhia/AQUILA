// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};

pub const ID: &str = "ml-arranger:studio-v1";
const SIZE: u64 = 90_745_568;
const SHA: &str = "da520fb6f2e1f74efc6bc510b0d1c6cc590c894cbd79a853ff0c253aedbffd29";
const BANK: &[u8] = include_bytes!("../arranger/Studio.sf2.gz");
static CHECKED: Mutex<Option<PathBuf>> = Mutex::new(None);

fn digest(path: &Path) -> io::Result<String> {
    let mut r = File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = [0; 65536];
    loop {
        let n = r.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(format!("{:x}", h.finalize()))
}
pub fn path() -> PathBuf {
    super::library::folder()
        .join("ML Arranger")
        .join("Studio-v1.sf2")
}
pub fn prepare() -> io::Result<PathBuf> {
    let path = path();
    let mut checked = CHECKED.lock().unwrap_or_else(|p| p.into_inner());
    let dir = path.parent().unwrap();
    let credits = dir.join("Recording credits.txt");
    if path.metadata().is_ok_and(|m| m.len() == SIZE)
        && (checked.as_ref() == Some(&path) || digest(&path)? == SHA)
    {
        if !credits.is_file() {
            std::fs::write(&credits, include_str!("../arranger/Credits.txt"))?;
        }
        *checked = Some(path.clone());
        return Ok(path);
    }
    std::fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    let size = io::copy(&mut flate2::read::GzDecoder::new(BANK), tmp.as_file_mut())?;
    tmp.flush()?;
    if size != SIZE || digest(tmp.path())? != SHA {
        return Err(io::Error::other("Incomplete ML Arranger sound library"));
    }
    tmp.persist(&path)?;
    std::fs::write(credits, include_str!("../arranger/Credits.txt"))?;
    *checked = Some(path.clone());
    Ok(path)
}

pub const GUITAR_ID: &str = "ml-arranger:guitars-v1";
pub fn guitar_path() -> PathBuf {
    super::library::folder().join("ML Arranger").join("Guitars-v1.sf2")
}
pub fn prepare_guitars() -> io::Result<PathBuf> {
    const DATA: &[u8] = include_bytes!("../arranger/Guitars.sf2");
    const SUM: &str = "ebddf8a0b3d858781d011c3a960e7637ed9d26397da016cb459d2194747551f9";
    let _guard = CHECKED.lock().unwrap_or_else(|p| p.into_inner());
    let path = guitar_path();
    let dir = path.parent().unwrap();
    std::fs::create_dir_all(dir)?;
    if !path.metadata().is_ok_and(|m| m.len()==DATA.len() as u64) || digest(&path)? != SUM {
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        file.write_all(DATA)?;
        file.flush()?;
        file.persist(&path)?;
    }
    let credits=dir.join("Guitar recording credits.txt");
    if !credits.is_file(){ std::fs::write(credits, include_str!("../GENERALUSER-LICENSE.txt"))?; }
    Ok(path)
}
