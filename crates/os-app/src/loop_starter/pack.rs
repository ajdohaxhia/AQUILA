// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Pinned original WAV entries from the Freesound Loop Dataset ZIP64 archive.
pub(super) mod full;

use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, atomic::{AtomicBool, Ordering}},
    time::Duration,
};

const ARCHIVE: &str = "https://zenodo.org/api/records/3967852/files/FSL10K.zip/content";
pub(super) const ARCHIVE_BYTES: u64 = 8_841_802_341;
const MAX_WAV: u64 = 12_000_000;
const MAX_REQUESTS: usize = 96;
const CC0: &str = "https://creativecommons.org/publicdomain/zero/1.0/";
const CC_BY: &str = "https://creativecommons.org/licenses/by/3.0/";
const DATA: &str = include_str!("../../assets/loop-starter/catalog.json");

#[derive(Debug, Clone, serde::Deserialize)]
pub(super) struct Asset {
    pub id: u32,
    pub title: String,
    pub author: String,
    #[serde(default)]
    license: Option<String>,
    pub bpm: u16,
    pub beats: u32,
    pub peaks: Vec<u8>,
    pub roles: BTreeMap<String, Vec<String>>,
    start: u64,
    compressed: u64,
    deflated: bool,
    size: u64,
    sha256: String,
    #[serde(skip)]
    full_path: Option<PathBuf>,
}

impl Asset {
    fn curated_path(&self, root: &Path) -> PathBuf {
        root.join(format!("FSL-{}-{}.wav", self.id, &self.sha256[..12]))
    }

    pub fn path(&self, root: &Path) -> PathBuf {
        if let Some(path) = &self.full_path {
            if self.sha256.is_empty() || !self.curated_path(root).is_file() {
                return path.clone();
            }
        }
        self.curated_path(root)
    }

    pub fn matches_filename(&self, name: &str) -> bool {
        (!self.sha256.is_empty()
            && self.curated_path(Path::new("")).file_name().is_some_and(|file| file == name))
            || self.full_path.as_ref().and_then(|p| p.file_name()).is_some_and(|file| file == name)
    }

    pub fn source(&self) -> String {
        format!("https://freesound.org/s/{}/", self.id)
    }

    fn license_url(&self) -> &str {
        self.license.as_deref().unwrap_or(CC0)
    }

    pub fn was_in_starter(&self) -> bool {
        self.license.is_none()
    }

    fn end(&self) -> u64 {
        self.start + self.compressed
    }

    fn valid(&self) -> bool {
        self.id > 0 && !self.title.is_empty() && !self.author.is_empty()
            && (65..=185).contains(&self.bpm)
            && matches!(self.beats, 1 | 2 | 4 | 8 | 16 | 32)
            && matches!(self.license_url(), CC0 | CC_BY)
            && self.peaks.len() == 64 && self.peaks.iter().any(|peak| *peak > 0)
            && (44..=MAX_WAV).contains(&self.size)
            && (1..=MAX_WAV).contains(&self.compressed)
            && self.start.checked_add(self.compressed).is_some_and(|end| end <= ARCHIVE_BYTES)
            && self.sha256.len() == 64 && self.sha256.bytes().all(|b| b.is_ascii_hexdigit())
    }
}

pub(super) fn catalog() -> &'static [Asset] {
    full::library().map_or_else(curated, |library| library.assets.as_slice())
}

pub(super) fn curated() -> &'static [Asset] {
    static PARSED: OnceLock<Vec<Asset>> = OnceLock::new();
    PARSED.get_or_init(|| {
        let assets: Vec<Asset> = serde_json::from_str(DATA).expect("valid Loop Starter catalog");
        assert!(!assets.is_empty() && assets.iter().all(Asset::valid), "invalid loop catalog entry");
        assets
    })
}

pub(super) fn location() -> Option<PathBuf> {
    Some(os_paths::user_dir()?.join("Samples").join("ML Studio Loop Starter").join("v1"))
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn cached(path: &Path, asset: &Asset) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() == asset.size)
}

fn verified(path: &Path, asset: &Asset) -> bool {
    cached(path, asset) && fs::read(path).is_ok_and(|bytes| digest(&bytes) == asset.sha256)
}

fn credits() -> String {
    let mut text = String::from(concat!(
        "ML Studio Loop Starter · Electronic drums\n",
        "Original recordings are supplied unmodified. Each line identifies the creator, source and licence.\n",
        "For Creative Commons Attribution recordings, use the title, creator, source and licence to give credit when required.\n",
        "WAV archive from the Freesound Loop Dataset.\n",
        "https://doi.org/10.5281/zenodo.3967852\n\n",
    ));
    for asset in curated() {
        use std::fmt::Write;
        let _ = writeln!(text, "{} | {} | {} | {} | {}", asset.id, asset.title, asset.author, asset.source(), asset.license_url());
    }
    text
}

pub(super) fn ready(root: &Path) -> bool {
    root.join("Credits and Sources.txt").is_file()
        && curated().iter().all(|asset| cached(&asset.path(root), asset))
}

pub(super) fn starter_ready(root: &Path) -> bool {
    root.join("Credits and Sources.txt").is_file()
        && curated().iter().filter(|asset| asset.was_in_starter())
            .all(|asset| cached(&asset.path(root), asset))
}

pub(super) fn size() -> u64 {
    static SIZE: OnceLock<u64> = OnceLock::new();
    *SIZE.get_or_init(|| transfer_bytes(&groups(curated().iter().collect())))
}

#[derive(Default)]
pub(super) struct Progress {
    pub done: u64,
    pub total: u64,
    pub result: Option<Result<(), String>>,
    pub changed: bool,
}

pub(super) struct Download {
    pub progress: Arc<Mutex<Progress>>,
    pub cancel: Arc<AtomicBool>,
}

impl Drop for Download {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

pub(super) fn start(root: PathBuf) -> Download {
    spawn(move |cancel, progress| install(&root, cancel, progress))
}

fn spawn(job: impl FnOnce(&AtomicBool, &mut dyn FnMut(u64, u64)) -> Result<(), String> + Send + 'static) -> Download {
    let run = job;
    let job = Download { progress: Arc::default(), cancel: Arc::default() };
    let progress = job.progress.clone();
    let cancel = job.cancel.clone();
    std::thread::spawn(move || {
        let result = run(&cancel, &mut |done, total| {
            if let Ok(mut p) = progress.lock() {
                p.done = done;
                p.total = total;
                p.changed = true;
            }
            os_host::wake();
        });
        if let Ok(mut p) = progress.lock() {
            p.result = Some(result);
            p.changed = true;
        }
        os_host::wake();
    });
    job
}

fn check_cancel(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        Err("Download cancelled. Download again to resume.".into())
    } else {
        Ok(())
    }
}

fn decode(asset: &Asset, bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.len() as u64 != asset.compressed {
        return Err("The audio transfer was incomplete.".into());
    }
    let wav = if asset.deflated {
        let mut wav = Vec::with_capacity(asset.size as usize);
        flate2::read::DeflateDecoder::new(bytes).take(asset.size + 1)
            .read_to_end(&mut wav).map_err(|_| "The archive entry could not be read.")?;
        wav
    } else {
        bytes.to_vec()
    };
    if wav.len() as u64 != asset.size || digest(&wav) != asset.sha256 {
        return Err("The audio checksum did not match. Retry the download.".into());
    }
    Ok(wav)
}

/// Keep only the largest gaps between selected files. This limits archive requests
/// while avoiding most of the space occupied by other recordings.
fn groups(mut assets: Vec<&Asset>) -> Vec<Vec<&Asset>> {
    assets.sort_unstable_by_key(|asset| asset.start);
    let mut gaps: Vec<_> = assets.windows(2).enumerate().map(|(i, pair)| {
        assert!(pair[0].end() <= pair[1].start, "overlapping loop archive entries");
        (pair[1].start - pair[0].end(), i + 1)
    }).filter(|(gap, _)| *gap > 65_536).collect();
    gaps.sort_unstable_by(|a, b| b.cmp(a));
    gaps.truncate(MAX_REQUESTS - 1);
    let mut split: Vec<usize> = gaps.into_iter().map(|(_, at)| at).collect();
    split.sort_unstable();
    split.push(assets.len());
    let mut start = 0;
    split.into_iter().filter_map(|end| {
        let group = &assets[start..end];
        start = end;
        (!group.is_empty()).then(|| group.to_vec())
    }).collect()
}

fn transfer_bytes(groups: &[Vec<&Asset>]) -> u64 {
    groups.iter().map(|group| group.last().unwrap().end() - group[0].start).sum()
}

fn fetch(agent: &ureq::Agent, start: u64, end: u64, cancel: &AtomicBool) -> Result<Box<dyn Read>, String> {
    let range = format!("{start}-{}", end - 1);
    let mut attempts = 0;
    let response = loop {
        check_cancel(cancel)?;
        let response = agent.get(&format!("{ARCHIVE}?range={range}"))
            .set("Range", &format!("bytes={range}"))
            .set("User-Agent", "MLStudio-LoopStarter/2")
            .call();
        match response {
            Ok(response) => break response,
            Err(ureq::Error::Status(429 | 503, response)) if attempts < 2 => {
                attempts += 1;
                let seconds = response.header("Retry-After").and_then(|value| value.parse::<u64>().ok()).unwrap_or(5);
                for _ in 0..seconds.clamp(1, 60) * 4 {
                    check_cancel(cancel)?;
                    std::thread::sleep(Duration::from_millis(250));
                }
            }
            Err(error) => return Err(format!("The audio archive could not be reached. Retry to resume. ({error})")),
        }
    };
    let content_range = format!("bytes {range}/{ARCHIVE_BYTES}");
    if response.status() != 206 || response.header("Content-Range") != Some(content_range.as_str()) {
        return Err("The audio archive returned the wrong range. Retry to resume.".into());
    }
    Ok(Box::new(response.into_reader().take(end - start)))
}

fn store(root: &Path, asset: &Asset, bytes: &[u8]) -> Result<(), String> {
    let final_path = asset.path(root);
    let mut pending = tempfile::NamedTempFile::new_in(root).map_err(|e| e.to_string())?;
    pending.write_all(bytes).map_err(|e| e.to_string())?;
    pending.as_file().sync_all().map_err(|e| e.to_string())?;
    // The filenames include the original checksum. Replace only our own managed cache entry.
    match pending.persist(&final_path) {
        Ok(_) => Ok(()),
        Err(_) if verified(&final_path, asset) => Ok(()),
        Err(err) => Err(err.to_string()),
    }
}

pub(super) fn install(root: &Path, cancel: &AtomicBool, progress: impl FnMut(u64, u64)) -> Result<(), String> {
    #[cfg(test)]
    if let Some(archive) = std::env::var_os("ML_LOOP_STARTER_ARCHIVE_TEST") {
        use std::io::{Seek, SeekFrom};
        return install_from(root, cancel, progress, |start, end| {
            let mut file = fs::File::open(&archive).map_err(|error| error.to_string())?;
            file.seek(SeekFrom::Start(start)).map_err(|error| error.to_string())?;
            Ok(Box::new(file.take(end - start)))
        });
    }
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(30))
        .build();
    install_from(root, cancel, progress, |start, end| fetch(&agent, start, end, cancel))
}

fn install_from(
    root: &Path,
    cancel: &AtomicBool,
    mut progress: impl FnMut(u64, u64),
    mut open: impl FnMut(u64, u64) -> Result<Box<dyn Read>, String>,
) -> Result<(), String> {
    check_cancel(cancel)?;
    fs::create_dir_all(root).map_err(|e| format!("Could not create the loop library. {e}"))?;
    let mut missing = Vec::new();
    for asset in curated() {
        check_cancel(cancel)?;
        if !verified(&asset.path(root), asset) {
            missing.push(asset);
        }
    }
    let plan = groups(missing);
    let total = transfer_bytes(&plan);
    let mut done = 0;
    let mut last_reported = 0;
    let mut buffer = [0u8; 65_536];
    let mut read = |source: &mut dyn Read, destination: &mut [u8]| -> Result<(), String> {
        for chunk in destination.chunks_mut(65_536) {
            check_cancel(cancel)?;
            source.read_exact(chunk).map_err(|e| format!("The download was interrupted. Retry to resume. ({e})"))?;
            done += chunk.len() as u64;
            if done == total || done - last_reported >= (total / 1000).max(65_536) {
                progress(done, total);
                last_reported = done;
            }
        }
        Ok(())
    };
    for group in plan {
        check_cancel(cancel)?;
        let mut offset = group[0].start;
        let mut source = open(offset, group.last().unwrap().end())?;
        for asset in group {
            let mut skip = asset.start - offset;
            while skip > 0 {
                let n = skip.min(buffer.len() as u64);
                read(&mut source, &mut buffer[..n as usize])?;
                skip -= n;
            }
            let mut bytes = vec![0; asset.compressed as usize];
            read(&mut source, &mut bytes)?;
            let wav = decode(asset, &bytes)?;
            check_cancel(cancel)?;
            store(root, asset, &wav)?;
            offset = asset.end();
        }
    }
    check_cancel(cancel)?;
    fs::write(root.join("Credits and Sources.txt"), credits()).map_err(|e| e.to_string())
}

#[cfg(test)]
#[test]
fn loop_starter_live_range_validates_archive_bytes() {
    if std::env::var_os("ML_LOOP_STARTER_LIVE_TEST").is_none() { return; }
    let group = groups(curated().iter().collect()).into_iter()
        .min_by_key(|group| group.last().unwrap().end() - group[0].start).unwrap();
    let start = group[0].start;
    let end = group.last().unwrap().end();
    let cancel = AtomicBool::new(false);
    let agent = ureq::AgentBuilder::new().redirects(0).timeout(Duration::from_secs(45)).build();
    let mut source = fetch(&agent, start, end, &cancel).unwrap();
    let mut bytes = Vec::new();
    source.read_to_end(&mut bytes).unwrap();
    assert_eq!(bytes.len() as u64, end - start);
    for asset in &group {
        let from = (asset.start - start) as usize;
        let to = (asset.end() - start) as usize;
        assert!(decode(asset, &bytes[from..to]).is_ok());
    }
    println!("Verified {} WAV entries from a {} byte public archive range.", group.len(), bytes.len());
}
