// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Optional offline copy of the original Freesound collection.
use super::*;
use serde::{Deserialize, Serialize};
use std::io::{self, BufWriter, Seek, SeekFrom};

const SHA256: &str = "c74f3c5e5535241b20cc5c3f9ba4764c7508afbdf1436f9b9eb00ea134524ddf";
const NAME: &str = "Freesound Loop Dataset";
const MEDIA: &str = "Freesound Loops";
const ZIP_PART: &str = "FSL10K.zip.part";
const INDEX: &str = "library-v1.json";
const RANGE: u64 = 96 * 1024 * 1024;
const ARCHIVE_SIZE_LABEL: &str = "8.8 GB";

#[derive(Deserialize)]
struct Meta {
    #[serde(default)]
    name: String,
    #[serde(default)]
    username: String,
    #[serde(default)]
    license: String,
    #[serde(default)]
    tags: Vec<String>,
    pack_name: Option<String>,
    annotations: Option<serde_json::Value>,
}

#[derive(Serialize, Deserialize)]
struct Indexed {
    id: u32,
    title: String,
    author: String,
    license: String,
    bpm: u16,
    beats: u32,
    roles: BTreeMap<String, Vec<String>>,
}

pub(in crate::loop_starter) struct Library {
    pub folder: PathBuf,
    pub assets: Vec<Asset>,
}

static LIBRARY: OnceLock<Library> = OnceLock::new();
static CHECKED: OnceLock<()> = OnceLock::new();

fn location_file() -> Option<PathBuf> {
    os_paths::user_file("freesound-full-library.txt")
}

pub(in crate::loop_starter) fn selected() -> Option<PathBuf> {
    Some(PathBuf::from(fs::read_to_string(location_file()?).ok()?))
}

pub(in crate::loop_starter) fn select(parent: &Path) -> Result<PathBuf, String> {
    let base = parent.canonicalize().map_err(|e| e.to_string())?.join(NAME);
    let file = location_file().ok_or("Could not find this profile's settings folder.")?;
    fs::create_dir_all(file.parent().unwrap()).map_err(|e| e.to_string())?;
    let mut temp =
        tempfile::NamedTempFile::new_in(file.parent().unwrap()).map_err(|e| e.to_string())?;
    temp.write_all(base.to_string_lossy().as_bytes())
        .map_err(|e| e.to_string())?;
    temp.persist(file).map_err(|e| e.to_string())?;
    Ok(base)
}

fn license_group(license: &str) -> &'static str {
    if license == CC0 {
        "CC0"
    } else if license == CC_BY {
        "Attribution"
    } else if license.contains("/by-nc/") {
        "Noncommercial"
    } else {
        "Other licenses"
    }
}

fn filename(title: &str, id: u32) -> String {
    let safe: String = title
        .chars()
        .take(64)
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let text = safe.trim().trim_matches('.').trim();
    format!(
        "{} [FSL-{id}].wav",
        if text.is_empty() { "Loop" } else { text }
    )
}

fn sample_path(folder: &Path, title: &str, id: u32, license: &str) -> PathBuf {
    folder
        .join(license_group(license))
        .join(filename(title, id))
}

pub(in crate::loop_starter) fn activate(base: &Path) -> Result<(), String> {
    let rows: Vec<Indexed> =
        serde_json::from_reader(fs::File::open(base.join(INDEX)).map_err(|e| e.to_string())?)
            .map_err(|e| format!("Could not read the installed Freesound index: {e}"))?;
    let folder = base.join(MEDIA);
    if !folder.is_dir() {
        return Err("The Freesound Loops folder is missing.".into());
    }
    let mut assets = curated().to_vec();
    for row in rows {
        let path = sample_path(&folder, &row.title, row.id, &row.license);
        if let Ok(i) = curated().binary_search_by_key(&row.id, |entry| entry.id) {
            assets[i].full_path = Some(path);
        } else if !row.roles.is_empty()
            && matches!(row.license.as_str(), CC0 | CC_BY)
            && matches!(row.beats, 1 | 2 | 4 | 8 | 16 | 32)
        {
            assets.push(Asset {
                id: row.id,
                title: row.title,
                author: row.author,
                license: Some(row.license),
                bpm: row.bpm,
                beats: row.beats,
                roles: row.roles,
                peaks: Vec::new(),
                sha256: String::new(),
                start: 0,
                compressed: 0,
                deflated: false,
                size: 0,
                full_path: Some(path),
            });
        }
    }
    let _ = LIBRARY.set(Library { folder, assets });
    Ok(())
}

pub(in crate::loop_starter) fn library() -> Option<&'static Library> {
    CHECKED.get_or_init(|| {
        if let Some(base) = selected() {
            let _ = activate(&base);
        }
    });
    LIBRARY.get()
}

pub(in crate::loop_starter) fn start(base: PathBuf) -> Download {
    spawn(move |cancel, progress| install(&base, cancel, progress))
}

fn library_dir(path: &Path) -> Result<(), String> {
    fs::create_dir_all(path).map_err(|e| format!("Could not create {}: {e}", path.display()))?;
    let folder = path.canonicalize().map_err(|e| e.to_string())?;
    let parent = path
        .parent()
        .unwrap()
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if folder != parent.join(path.file_name().unwrap()) {
        return Err(format!(
            "The library folder redirects to another location: {}",
            path.display()
        ));
    }
    Ok(())
}

fn local_file(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        _ => Err(format!(
            "The library needs a regular file at {}.",
            path.display()
        )),
    }
}

fn install(
    base: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(), String> {
    library_dir(base)?;
    let lock_path = base.join(".ml-library.lock");
    local_file(&lock_path)?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(lock_path)
        .map_err(|e| e.to_string())?;
    lock.try_lock()
        .map_err(|_| "Another AQUILA instance is installing this library.".to_owned())?;
    let archive = base.join(ZIP_PART);
    local_file(&archive)?;
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(30))
        .build();
    receive(&archive, ARCHIVE_BYTES, cancel, progress, |start, end| {
        fetch(&agent, start, end, cancel)
    })?;
    check_cancel(cancel)?;
    let mut input = io::BufReader::with_capacity(
        1024 * 1024,
        fs::File::open(&archive).map_err(|e| e.to_string())?,
    );
    let mut sha = Sha256::new();
    let mut buf = vec![0; 1024 * 1024];
    loop {
        check_cancel(cancel)?;
        let n = input.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        sha.update(&buf[..n]);
    }
    drop(input);
    if format!("{:x}", sha.finalize()) != SHA256 {
        return Err(format!(
            "The {ARCHIVE_SIZE_LABEL} archive checksum failed. Remove FSL10K.zip.part from {} before retrying.",
            base.display()
        ));
    }
    index_zip(&archive, base, cancel, progress)?;
    activate(base)?;
    let _ = fs::remove_file(archive);
    Ok(())
}

fn receive(
    archive: &Path,
    total: u64,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
    mut open: impl FnMut(u64, u64) -> Result<Box<dyn Read>, String>,
) -> Result<(), String> {
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(archive)
        .map_err(|e| e.to_string())?;
    let mut done = file.metadata().map_err(|e| e.to_string())?.len();
    if done > total {
        return Err("The partial Freesound download is larger than the original archive.".into());
    }
    let mut reported = done;
    progress(done, total);
    let mut buf = vec![0; 128 * 1024];
    while done < total {
        check_cancel(cancel)?;
        let end = (done + RANGE).min(total);
        let mut source = open(done, end)?;
        while done < end {
            check_cancel(cancel)?;
            let max = (end - done).min(buf.len() as u64) as usize;
            let n = source
                .read(&mut buf[..max])
                .map_err(|e| format!("The archive transfer stopped: {e}"))?;
            if n == 0 {
                return Err("The archive transfer stopped. Download again to resume.".into());
            }
            file.write_all(&buf[..n])
                .map_err(|e| format!("Could not save the archive: {e}"))?;
            done += n as u64;
            if done == total || done - reported >= (total / 500).max(128 * 1024) {
                progress(done, total);
                reported = done;
            }
        }
    }
    file.sync_all().map_err(|e| e.to_string())
}

fn index_zip(
    path: &Path,
    base: &Path,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<(), String> {
    let mut zip = zip::ZipArchive::new(fs::File::open(path).map_err(|e| e.to_string())?)
        .map_err(|e| format!("Could not read the Freesound archive: {e}"))?;
    let metadata: BTreeMap<u32, Meta> = serde_json::from_reader(
        zip.by_name("metadata.json")
            .map_err(|e| e.to_string())?
            .take(64 * 1024 * 1024),
    )
    .map_err(|e| format!("Could not read the Freesound sample metadata: {e}"))?;
    let folder = base.join(MEDIA);
    library_dir(&folder)?;
    for group in ["CC0", "Attribution", "Noncommercial", "Other licenses"] {
        library_dir(&folder.join(group))?;
    }
    let mut entries = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut index_temp = tempfile::NamedTempFile::new_in(base).map_err(|e| e.to_string())?;
    let mut credits = tempfile::NamedTempFile::new_in(&folder).map_err(|e| e.to_string())?;
    let mut credit = BufWriter::new(&mut credits);
    writeln!(credit, "Freesound Loop Dataset, https://doi.org/10.5281/zenodo.3967852\nID\tTitle\tCreator\tSource\tLicense")
        .map_err(|e| e.to_string())?;
    let total = zip.len();
    for i in 0..total {
        check_cancel(cancel)?;
        if i % 64 == 0 {
            progress(i as u64, total as u64);
        }
        let mut entry = zip.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().map_err(|e| e.to_string())?;
        let Some(id) = name.strip_prefix("audio/wav/").and_then(|name| {
            if name.contains('/') {
                return None;
            }
            name.strip_suffix(".wav")?
                .split('_')
                .next()?
                .parse::<u32>()
                .ok()
        }) else {
            continue;
        };
        if entry.is_dir() || !(44..=512 * 1024 * 1024).contains(&entry.size()) || !seen.insert(id) {
            continue;
        }
        let meta = metadata.get(&id);
        let title = meta
            .map_or("Freesound loop", |m| m.name.as_str())
            .trim_end_matches(".wav");
        let author = meta.map_or("", |m| m.username.as_str());
        let license = meta.map_or_else(String::new, |m| m.license.replace("http://", "https://"));
        let target = sample_path(&folder, title, id, &license);
        let parent = target.parent().unwrap();
        if !fs::symlink_metadata(&target)
            .is_ok_and(|info| info.is_file() && info.len() == entry.size())
        {
            let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
            let mut buf = [0; 65536];
            let mut remaining = entry.size();
            while remaining > 0 {
                check_cancel(cancel)?;
                let cap = (buf.len() as u64).min(remaining) as usize;
                entry
                    .read_exact(&mut buf[..cap])
                    .map_err(|e| e.to_string())?;
                temp.write_all(&buf[..cap]).map_err(|e| e.to_string())?;
                remaining -= cap as u64;
            }
            if entry.read(&mut buf[..1]).map_err(|e| e.to_string())? != 0 {
                return Err("Unexpected data at the end of a WAV entry.".into());
            }
            temp.persist(&target).map_err(|e| e.to_string())?;
        }
        let sanitize = |s: &str| s.replace(['\r', '\n', '\t'], " ");
        writeln!(
            credit,
            "{id}\t{}\t{}\thttps://freesound.org/s/{id}/\t{}",
            sanitize(title),
            sanitize(author),
            if license.is_empty() {
                "See source"
            } else {
                &license
            }
        )
        .map_err(|e| e.to_string())?;
        let bpm = meta
            .and_then(|m| {
                let bpm = m.annotations.as_ref()?.get("bpm")?;
                bpm.as_f64().or_else(|| bpm.as_str()?.parse().ok())
            })
            .unwrap_or(0.);
        let mut beats = 0;
        let mut roles = BTreeMap::new();
        if matches!(license.as_str(), CC0 | CC_BY)
            && (65. ..=185.).contains(&bpm)
            && let Some(m) = meta
            && let Some((role, genres)) = drum_roles(m, bpm)
            && let Some(duration) = wav_seconds(&target)
        {
            let natural = duration * bpm / 60.;
            if let Some(count) = [1u32, 2, 4, 8, 16, 32]
                .into_iter()
                .find(|count| (f64::from(*count) - natural).abs() < 0.28)
            {
                beats = count;
                roles.insert(role.into(), genres);
            }
        }
        entries.push(Indexed {
            id,
            title: title.into(),
            author: author.into(),
            license,
            bpm: bpm.round() as u16,
            beats,
            roles,
        });
    }
    if entries.is_empty() {
        return Err("The archive did not contain any WAV loops.".into());
    }
    credit.flush().map_err(|e| e.to_string())?;
    drop(credit);
    credits
        .persist(folder.join("Freesound sample credits.tsv"))
        .map_err(|e| e.to_string())?;
    serde_json::to_writer(&mut index_temp, &entries).map_err(|e| e.to_string())?;
    check_cancel(cancel)?;
    index_temp
        .persist(base.join(INDEX))
        .map_err(|e| e.to_string())?;
    progress(total as u64, total as u64);
    Ok(())
}

fn wav_seconds(path: &Path) -> Option<f64> {
    let mut file = fs::File::open(path).ok()?;
    let mut head = [0; 12];
    file.read_exact(&mut head).ok()?;
    if &head[..4] != b"RIFF" || &head[8..] != b"WAVE" {
        return None;
    }
    let size = file.metadata().ok()?.len();
    let mut bytes_per_sec = None;
    for _ in 0..64 {
        let mut chunk = [0; 8];
        file.read_exact(&mut chunk).ok()?;
        let len = u64::from(u32::from_le_bytes(chunk[4..].try_into().ok()?));
        let pos = file.stream_position().ok()?;
        if len > size.saturating_sub(pos) {
            return None;
        }
        if &chunk[..4] == b"fmt " && len >= 16 {
            let mut fmt = [0; 16];
            file.read_exact(&mut fmt).ok()?;
            let rate = u32::from_le_bytes(fmt[4..8].try_into().ok()?);
            let align = u16::from_le_bytes(fmt[12..14].try_into().ok()?);
            bytes_per_sec = Some(f64::from(rate) * f64::from(align));
        }
        if &chunk[..4] == b"data"
            && let Some(bps) = bytes_per_sec.filter(|x| *x > 0.)
        {
            return Some(len as f64 / bps);
        }
        file.seek(SeekFrom::Start(pos + len + len % 2)).ok()?;
    }
    None
}

fn words(text: &str) -> String {
    let body: String = text
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' })
        .collect();
    format!(
        " {} ",
        body.split_whitespace().collect::<Vec<_>>().join(" ")
    )
}

fn drum_roles(meta: &Meta, bpm: f64) -> Option<(&'static str, Vec<String>)> {
    let title = words(&meta.name);
    let description = words(&format!(
        "{} {} {}",
        meta.name,
        meta.pack_name.as_deref().unwrap_or(""),
        meta.tags.join(" ")
    ));
    let any =
        |text: &str, terms: &[&str]| terms.iter().any(|word| text.contains(&format!(" {word} ")));
    if any(
        &description,
        &[
            "synth",
            "melody",
            "piano",
            "guitar",
            "vocals",
            "vocal",
            "bassline",
            "chords",
            "strings",
            "atmosphere",
        ],
    ) {
        return None;
    }
    let kick = any(&title, &["kick", "kicks", "bass drum"]);
    let top = any(
        &title,
        &[
            "hat",
            "hats",
            "hihat",
            "hi hat",
            "shaker",
            "top loop",
            "ride",
            "cymbal",
            "tambourine",
        ],
    );
    let perc = any(
        &title,
        &[
            "snare",
            "clap",
            "claps",
            "percussion",
            "perc",
            "conga",
            "bongo",
            "djembe",
            "rim",
        ],
    );
    let drum = any(
        &description,
        &[
            "drums",
            "drum",
            "drumloop",
            "percussion",
            "drum machine",
            "breakbeat",
            "drum break",
        ],
    );
    if !kick && !top && !perc && !drum {
        return None;
    }
    let role = match (kick, top, perc) {
        (true, false, false) if !any(&title, &["full", "drums", "beat"]) => "kick",
        (false, true, false) if !any(&title, &["full", "drums", "beat"]) => "tops",
        (false, false, true) if !any(&title, &["full", "drums", "beat"]) => "percussion",
        _ if drum => "beat",
        _ => return None,
    };
    let mut genres = Vec::new();
    for (genre, labels) in [
        (
            "Afrobeats",
            &[
                "afrobeats",
                "afrobeat",
                "afro house",
                "djembe",
                "african percussion",
            ][..],
        ),
        ("Drill", &["drill"][..]),
        ("Dubstep", &["dubstep", "brostep", "drumstep"][..]),
        (
            "EDM",
            &["edm", "electro", "electronic", "dance", "hardstyle"][..],
        ),
        ("Hip-hop", &["hip hop", "hiphop", "boom bap", "rap"][..]),
        ("House", &["house", "garage", "deep house"][..]),
        ("Techno", &["techno", "acid techno"][..]),
        ("Trance", &["trance", "psytrance", "goa"][..]),
        ("Trap", &["trap", "trapstep"][..]),
    ] {
        if any(&description, labels) {
            genres.push(genre.to_string());
        }
    }
    // Instrumental drum components work across related tempos. Complete beats
    // still require a genre tag or an explicit electronic drum-machine cue.
    if genres.is_empty()
        && (role != "beat"
            || any(
                &description,
                &["808", "909", "drum machine", "707", "digital drums"],
            ))
    {
        if (65. ..=112.).contains(&bpm) {
            genres.extend(["Hip-hop", "Trap"].map(str::to_string));
        }
        if (110. ..=150.).contains(&bpm) {
            genres.extend(["EDM", "House", "Techno", "Trance"].map(str::to_string));
        }
        if (130. ..=165.).contains(&bpm) || bpm <= 82. {
            genres.extend(["Drill", "Dubstep"].map(str::to_string));
        }
    }
    (!genres.is_empty()).then_some((role, genres))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loop_starter_full_download_resumes_at_the_existing_byte() {
        let folder = tempfile::tempdir().unwrap();
        let dest = folder.path().join(ZIP_PART);
        fs::write(&dest, b"first ").unwrap();
        let cancel = AtomicBool::new(true);
        let failed = receive(&dest, 11, &cancel, &mut |_, _| {}, |_, _| {
            panic!("cancelled")
        });
        assert!(failed.is_err());
        assert_eq!(fs::read(&dest).unwrap(), b"first ");
        cancel.store(false, Ordering::Relaxed);
        let mut progress = Vec::new();
        receive(
            &dest,
            11,
            &cancel,
            &mut |done, total| progress.push((done, total)),
            |start, end| {
                assert_eq!((start, end), (6, 11));
                Ok(Box::new(io::Cursor::new(b"audio")))
            },
        )
        .unwrap();
        assert_eq!(fs::read(&dest).unwrap(), b"first audio");
        assert_eq!(progress, [(6, 11), (11, 11)]);
    }

    #[test]
    fn loop_starter_full_zip_keeps_all_loops_and_limits_automatic_choices() {
        let folder = tempfile::tempdir().unwrap();
        let archive = folder.path().join("source.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("metadata.json", options).unwrap();
        write!(zip, "{}", serde_json::json!({
            "1": {"name": "House drums", "username": "A", "license": CC0, "tags": ["house", "drums"], "annotations": {"bpm": 120}},
            "2": {"name": "House drums", "username": "B", "license": "https://creativecommons.org/licenses/by-nc/3.0/", "tags": ["house", "drums"], "annotations": {"bpm": 120}},
            "3": {"name": "House keys", "username": "C", "license": CC_BY, "tags": ["house", "piano"], "annotations": {"bpm": 120}}
        })).unwrap();
        let mut audio = Vec::new();
        os_engine::wav::write_f32_stereo(&mut audio, 48_000, &vec![0.2; 48_000 * 4]).unwrap();
        for id in 1..=3 {
            zip.start_file(format!("audio/wav/{id}_1.wav"), options)
                .unwrap();
            zip.write_all(&audio).unwrap();
        }
        zip.start_file("audio/wav/../../outside.wav", options)
            .unwrap();
        zip.write_all(&audio).unwrap();
        zip.finish().unwrap();
        let base = folder.path().join("Freesound");
        fs::create_dir_all(&base).unwrap();
        index_zip(&archive, &base, &AtomicBool::new(false), &mut |_, _| {}).unwrap();
        let index: Vec<Indexed> =
            serde_json::from_reader(fs::File::open(base.join(INDEX)).unwrap()).unwrap();
        assert_eq!(index.len(), 3);
        assert_eq!(index[0].beats, 4);
        assert_eq!(index[0].roles["beat"], ["House"]);
        assert!(index[1].roles.is_empty() && index[2].roles.is_empty());
        for row in index {
            assert!(sample_path(&base.join(MEDIA), &row.title, row.id, &row.license).is_file());
        }
        assert!(!folder.path().join("outside.wav").exists());
    }

    #[test]
    fn loop_starter_indexes_the_original_full_library() {
        let Some(archive) = std::env::var_os("ML_LOOP_STARTER_REAL_ARCHIVE").map(PathBuf::from)
        else {
            return;
        };
        let base = tempfile::Builder::new()
            .prefix("full-index-")
            .tempdir()
            .unwrap();
        let destination = select(base.path()).unwrap();
        fs::create_dir_all(&destination).unwrap();
        fs::hard_link(&archive, destination.join(ZIP_PART)).unwrap();
        let mut progress = Vec::new();
        install(&destination, &AtomicBool::new(false), &mut |done, total| {
            progress.push((done, total));
        })
        .unwrap();
        assert_eq!(progress.first(), Some(&(ARCHIVE_BYTES, ARCHIVE_BYTES)));
        let last = progress.last().unwrap();
        assert!(last.0 == last.1 && last.0 > 9_455);
        assert!(!destination.join(ZIP_PART).exists());
        assert!(archive.is_file());
        assert_eq!(selected().as_deref(), Some(destination.as_path()));
        let index: Vec<Indexed> =
            serde_json::from_reader(fs::File::open(destination.join(INDEX)).unwrap()).unwrap();
        let extra = index
            .iter()
            .filter(|row| {
                !row.roles.is_empty() && curated().binary_search_by_key(&row.id, |a| a.id).is_err()
            })
            .count();
        assert!(index.len() >= 9_455);
        assert!(
            extra > 0,
            "the original archive should expand the automatic choices"
        );
        assert_eq!(catalog().len(), curated().len() + extra);
        let library_dir = &library().unwrap().folder;
        assert!(library_dir.is_dir());
        let mut app = crate::app::App::new(None);
        assert!(crate::views::browser::library_roots(&app.state).contains(library_dir));
        crate::loop_starter::select_genre(&mut app, 3);
        assert_eq!(
            app.state
                .project
                .channels
                .iter()
                .filter(|c| c
                    .sample_path
                    .as_ref()
                    .is_some_and(|path| Path::new(path).starts_with(library_dir)))
                .count(),
            4,
            "EDM loads four sampler channels using only the full library"
        );
        for asset in catalog() {
            assert!(
                asset.path(Path::new("missing-curated-pack")).is_file(),
                "missing {}",
                asset.id
            );
        }
        println!(
            "Indexed {} WAV loops with {extra} additional electronic drum choices",
            index.len()
        );
    }
}
