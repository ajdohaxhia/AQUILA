// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Portable kit-piece overrides. Sample extraction and SFZ assembly run on the
//! instrument loader, never in the audio callback.
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Cursor, Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};

pub const ID: &str = "ml-arranger:drummer-v1";
pub const NAMES: [&str; 4] = ["Studio", "Club", "Rusty", "Electronic"];
pub const KEYS: [u8; 9] = [36, 38, 42, 46, 41, 45, 48, 49, 51];
pub const MAX_STATE_BYTES: usize = 128 * 1024 * 1024;
const WAVE_LIMIT: usize = 8 * 1024 * 1024;
const DATA: &[u8] = include_bytes!("../arranger/Drummer-v1.zip");
static LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Piece {
    Factory(u8),
    Wave { name: String, audio: String },
}
pub type Pieces = BTreeMap<u8, Piece>;

pub fn pick_wave() -> Result<Option<Piece>, String> {
    let Some(path) = rfd::FileDialog::new()
        .set_directory(super::library::folder())
        .add_filter("Drum sample", &["wav"])
        .pick_file()
    else {
        return Ok(None);
    };
    wave(&path).map(Some)
}
pub fn wave(path: &Path) -> Result<Piece, String> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(WAVE_LIMIT as u64 + 1).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    validate_wave(&bytes)?;
    Ok(Piece::Wave {
        name: path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        audio: STANDARD.encode(bytes),
    })
}
fn validate_wave(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() > WAVE_LIMIT
        || bytes.len() < 44
        || !bytes.starts_with(b"RIFF")
        || bytes.get(8..12) != Some(b"WAVE")
    {
        return Err("Choose a WAV drum sample up to 8 MiB.".into());
    }
    let mut cursor = 12usize;
    let mut format_ok = false;
    let mut has_samples = false;
    while let Some(header) = bytes.get(cursor..cursor + 8) {
        let size = u32::from_le_bytes(header[4..8].try_into().unwrap()) as usize;
        cursor += 8;
        let tail = cursor
            .checked_add(size)
            .filter(|n| *n <= bytes.len())
            .ok_or("Incomplete WAV drum sample")?;
        let block = &bytes[cursor..tail];
        if &header[..4] == b"fmt " && size >= 16 {
            let mut format = u16::from_le_bytes(block[..2].try_into().unwrap());
            if format == 0xfffe && size >= 40 {
                format = u16::from_le_bytes(block[24..26].try_into().unwrap());
            }
            let channels = u16::from_le_bytes(block[2..4].try_into().unwrap());
            let bits = u16::from_le_bytes(block[14..16].try_into().unwrap());
            format_ok = (1..=2).contains(&channels)
                && (format == 1 && matches!(bits, 8 | 16 | 24 | 32)
                    || format == 3 && matches!(bits, 32 | 64));
        } else if &header[..4] == b"data" {
            has_samples |= size > 0;
        }
        cursor = tail + (size & 1);
    }
    if !format_ok || !has_samples {
        return Err("Choose a mono or stereo PCM or floating-point WAV with audio.".into());
    }
    Ok(())
}
pub fn folder() -> PathBuf {
    super::library::folder()
        .join("ML Arranger")
        .join("Drummer-v1")
}
fn store(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if fs::read(path).is_ok_and(|v| v == bytes) {
        return Ok(());
    }
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    tmp.write_all(bytes)?;
    tmp.persist(path)?;
    Ok(())
}
pub fn prepare(kit: u8, pieces: &Pieces) -> Result<PathBuf, String> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = folder();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(Cursor::new(DATA)).map_err(|e| e.to_string())?;
    let mut sfz = String::from("<global> ampeg_release=0.12 loop_mode=one_shot\n");
    for key in KEYS {
        let hat = match key {
            42 => " group=1 off_by=1",
            46 => " group=1 off_by=1",
            _ => "",
        };
        match pieces.get(&key) {
            Some(Piece::Wave { audio, .. }) => {
                if audio.len() > WAVE_LIMIT.div_ceil(3) * 4 {
                    return Err("WAV exceeds the drum sample limit".into());
                }
                let bytes = STANDARD.decode(audio).map_err(|e| e.to_string())?;
                validate_wave(&bytes)?;
                let file = format!("{:x}.wav", Sha256::digest(&bytes));
                store(&dir.join(&file), &bytes).map_err(|e| e.to_string())?;
                sfz.push_str(&format!(
                    "<region> key={key}{hat} amp_veltrack=70 sample={file}\n"
                ));
            }
            source => {
                let bank = match source {
                    Some(Piece::Factory(i)) => *i,
                    _ => kit,
                };
                for (layer, low, high) in [(50, 1, 63), (85, 64, 99), (115, 100, 127)] {
                    let file = format!("{bank}-{key}-{layer}.wav");
                    let mut entry = archive
                        .by_name(&file)
                        .map_err(|_| format!("Missing factory articulation {file}"))?;
                    let mut bytes = Vec::new();
                    entry.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
                    store(&dir.join(&file), &bytes).map_err(|e| e.to_string())?;
                    sfz.push_str(&format!("<region> key={key}{hat} lovel={low} hivel={high} volume=15 amp_veltrack=55 sample={file}\n"));
                }
            }
        }
    }
    let path = dir.join(format!("{:x}.sfz", Sha256::digest(sfz.as_bytes())));
    store(&path, sfz.as_bytes()).map_err(|e| e.to_string())?;
    store(
        &dir.join("Recording credits.txt"),
        include_bytes!("../arranger/Credits.txt"),
    )
    .map_err(|e| e.to_string())?;
    Ok(path)
}

/// Read the original PCM for percussion presets from the two pinned SoundFonts.
/// The offsets in the manifest refer to their SF2 sample headers (16-bit mono).
pub fn bank_folder(name: &str) -> PathBuf {
    folder().parent().unwrap().join("Drum samples").join(name)
}
pub fn prepare_bank_samples() -> Result<(),String> {
    use std::io::{Seek, SeekFrom};
    type Entry = (String,u64,u32,u32);
    let banks: BTreeMap<String,Vec<Entry>> = serde_json::from_str(include_str!("../arranger/drum-samples.json")).map_err(|e|e.to_string())?;
    for (name,entries) in banks {
        let dest = bank_folder(&name);
        if entries.iter().all(|(file,_,bytes,_)|dest.join(file).metadata().is_ok_and(|m|m.len()==44+u64::from(*bytes))) {continue;}
        let source = if name=="Studio" {
            super::arranger::prepare().map_err(|e|e.to_string())?
        } else {
            let path=super::library::folder().join(super::library::FILE);
            if !super::library::verified(&path) {continue;}
            path
        };
        fs::create_dir_all(&dest).map_err(|e|e.to_string())?;
        let mut input=fs::File::open(source).map_err(|e|e.to_string())?;
        for (file,offset,bytes,rate) in entries {
            let mut wav=Vec::with_capacity(44+bytes as usize);
            wav.extend_from_slice(b"RIFF");
            wav.extend_from_slice(&(36+bytes).to_le_bytes());
            wav.extend_from_slice(b"WAVEfmt ");
            wav.extend_from_slice(&16u32.to_le_bytes());
            wav.extend_from_slice(&1u16.to_le_bytes());
            wav.extend_from_slice(&1u16.to_le_bytes());
            wav.extend_from_slice(&rate.to_le_bytes());
            wav.extend_from_slice(&(rate*2).to_le_bytes());
            wav.extend_from_slice(&2u16.to_le_bytes());
            wav.extend_from_slice(&16u16.to_le_bytes());
            wav.extend_from_slice(b"data");
            wav.extend_from_slice(&bytes.to_le_bytes());
            wav.resize(44+bytes as usize,0);
            input.seek(SeekFrom::Start(offset)).and_then(|_|input.read_exact(&mut wav[44..])).map_err(|e|e.to_string())?;
            store(&dest.join(file),&wav).map_err(|e|e.to_string())?;
        }
    }
    Ok(())
}
