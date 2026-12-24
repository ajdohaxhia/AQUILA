// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::{
    fs,
    io::Read,
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};
pub use os_plugkit::visibility::VERSILIAN_STRINGS;

/// Where the packs are downloaded from. ML Studio's packs are on ML Studio's own server, which AQUILA never contacts,
/// so AQUILA has none: a pack is installed from its archive on this computer (`local_archive`).
const SERVER: Option<&str> = None;

#[derive(serde::Deserialize)]
pub struct Pack {
    pub id: &'static str,
    pub name: &'static str,
    pub role: &'static str,
    pub core: bool,
    pub size: u64,
    pub file: &'static str,
    pub pin: &'static str,
    /// Recorded MIDI note range for instruments with limited sample coverage.
    pub key_range: Option<[u16; 2]>,
    sha: &'static str,
    entry: &'static str,
}
pub static PACKS: std::sync::LazyLock<Vec<Pack>> = std::sync::LazyLock::new(|| {
    let mut packs: Vec<Pack> =
        serde_json::from_str(include_str!("../arranger/studio-library.json"))
            .expect("validated Studio library");
    packs.extend(serde_json::from_str::<Vec<Pack>>(include_str!("../arranger/versilian-strings.json"))
        .expect("validated Versilian strings library"));
    packs.sort_by_key(|p| match p.id {
        "ml-arranger:naked-drums-v1" => 0,
        "ml-arranger:black-bass-v1" => 1,
        "ml-arranger:salamander-v1" => 2,
        _ => 3,
    });
    packs
});
/// The first pack of every archive that is installed or can be installed (`available`).
pub fn archives() -> Vec<usize> {
    all_archives().into_iter().filter(|&i| available(i)).collect()
}
fn all_archives() -> Vec<usize> {
    let mut seen = std::collections::BTreeSet::new();
    PACKS
        .iter()
        .enumerate()
        .filter(|(_, p)| seen.insert(p.file))
        .map(|(i, _)| i)
        .collect()
}
pub fn archive_index(index: usize) -> usize {
    PACKS
        .iter()
        .position(|p| p.file == PACKS[index].file)
        .unwrap()
}
impl Pack {
    pub fn is_versilian(&self) -> bool { self.pin == "versilian-strings-v1" }
    pub fn install_folder(&self) -> PathBuf { self.folder() }
    fn folder(&self) -> PathBuf {
        super::library::folder().join("ML Arranger").join(self.pin)
    }
    // Upstream Git checkout names can add 100 characters before a sample
    // filename. Keep relative includes intact under a short installation root.
    fn relative(&self, name: &std::path::Path) -> PathBuf {
        if !self.entry.starts_with("Instruments/") {
            return name.to_owned();
        }
        let entry = std::path::Path::new(self.entry);
        let mut prefix: PathBuf = entry.components().take(3).collect();
        if let Some(component) = entry.components().nth(3) {
            let name = component.as_os_str().to_string_lossy();
            if name
                .rsplit('-')
                .next()
                .is_some_and(|hash| hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
            {
                prefix.push(component);
            }
        }
        name.strip_prefix(prefix).unwrap_or(name).to_owned()
    }
    pub fn path(&self) -> PathBuf {
        self.folder()
            .join(self.relative(std::path::Path::new(self.entry)))
    }
    pub fn installed(&self) -> bool {
        let path = self.path();
        path.is_file()
            && self.folder().join("verified-pack").is_file()
            && (!matches!(self.name, "Muldjord" | "Synthesized Percussion")
                || path.with_extension("mlkit.sfz").is_file())
            && (!(self.role == "guitar" && self.id.starts_with("ml-arranger:studio-meta-"))
                || path.with_extension("mlstrings.sfz").is_file())
    }
}
#[derive(Default)]
struct Job {
    active: AtomicBool,
    queued: AtomicBool,
    cancel: AtomicBool,
    bytes: AtomicU64,
    error: Mutex<String>,
}
fn job(i: usize) -> &'static Arc<Job> {
    static JOBS: OnceLock<Vec<Arc<Job>>> = OnceLock::new();
    &JOBS.get_or_init(|| PACKS.iter().map(|_| Arc::default()).collect())[archive_index(i)]
}
pub fn status(i: usize) -> String {
    let j = job(i);
    let p = &PACKS[i];
    if j.active.load(Ordering::Acquire) {
        if j.queued.load(Ordering::Acquire) {
            return "Queued · Cancel".into();
        }
        return format!(
            "Cancel · {}%",
            j.bytes.load(Ordering::Relaxed) * 100 / p.size
        );
    }
    if p.installed() {
        return "Installed".into();
    }
    let e = j.error.lock().unwrap();
    if !e.is_empty() {
        return format!("Retry · {e}");
    }
    if !available(i) {
        return "Not available".into();
    }
    format!("{} · {} MB", if local_archive(p).is_some() { "Install" } else { "Download" }, p.size / 1_000_000)
}
/// The pack's archive in the folder "Instrument Packs", beside the application or in the player's library folder.
fn local_archive(p: &Pack) -> Option<PathBuf> {
    let beside = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|dir| dir.join("Instrument Packs")));
    beside.into_iter().chain([super::library::folder().join("Instrument Packs")])
        .map(|dir| dir.join(p.file)).find(|file| file.is_file())
}
/// Whether pack `i` is installed or can be: sound lists leave the others out.
pub fn available(i: usize) -> bool {
    let p = &PACKS[i];
    SERVER.is_some() || p.installed() || local_archive(p).is_some()
}
#[derive(Default)]
struct Queue {
    waiting: std::collections::VecDeque<usize>,
    running: bool,
}
fn queue_state() -> &'static Mutex<Queue> {
    static STATE: OnceLock<Mutex<Queue>> = OnceLock::new();
    STATE.get_or_init(Default::default)
}
pub fn toggle(index: usize) {
    let i = archive_index(index);
    let mut q = queue_state().lock().unwrap();
    let j = job(i);
    if let Some(pos) = q.waiting.iter().position(|&queued| queued == i) {
        q.waiting.remove(pos);
        *j.error.lock().unwrap() = "Cancelled".into();
        j.queued.store(false, Ordering::Release);
        j.active.store(false, Ordering::Release);
    } else if j.active.load(Ordering::Acquire) {
        j.cancel.store(true, Ordering::Release);
    } else {
        drop(q);
        queue(&[i]);
    }
}
pub fn queue(indices: &[usize]) {
    let mut q = queue_state().lock().unwrap();
    for &index in indices {
        let i = archive_index(index);
        let j = job(i);
        if PACKS[i].installed() || j.active.swap(true, Ordering::AcqRel) {
            continue;
        }
        j.cancel.store(false, Ordering::Release);
        j.queued.store(true, Ordering::Release);
        j.bytes.store(0, Ordering::Relaxed);
        q.waiting.push_back(i);
    }
    if q.running || q.waiting.is_empty() {
        return;
    }
    q.running = true;
    std::thread::spawn(|| {
        loop {
            let i = {
                let mut q = queue_state().lock().unwrap();
                let Some(i) = q.waiting.pop_front() else {
                    q.running = false;
                    break;
                };
                job(i).queued.store(false, Ordering::Release);
                i
            };
            let j = job(i);
            let result = install(i, j);
            *j.error.lock().unwrap() = result.err().map(|e| e.to_string()).unwrap_or_default();
            j.active.store(false, Ordering::Release);
        }
    });
}
fn install(i: usize, j: &Job) -> Result<(), Box<dyn std::error::Error>> {
    let p = &PACKS[i];
    let dest = p.folder();
    let parent = dest.parent().unwrap();
    fs::create_dir_all(parent)?;
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(parent.join(format!("{}.lock", p.pin)))?;
    lock.try_lock().map_err(|_| "Pack is already installing")?;
    if p.installed() {
        return Ok(());
    }
    // The archive's size and checksum are verified, wherever it comes from.
    if let Some(local) = local_archive(p) {
        return install_stream(i, j, &mut fs::File::open(local)?);
    }
    let url = format!("{}{}.zip", SERVER.ok_or("Not available in AQUILA")?, p.sha);
    let mut input = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(12))
        .timeout_read(Duration::from_secs(30))
        .build()
        .get(&url)
        .call()?
        .into_reader();
    install_stream(i, j, &mut input)
}
fn install_stream(
    i: usize,
    j: &Job,
    input: &mut impl Read,
) -> Result<(), Box<dyn std::error::Error>> {
    let p = &PACKS[i];
    let dest = p.folder();
    let parent = dest.parent().unwrap();
    fs::create_dir_all(parent)?;
    let mut archive = tempfile::tempfile_in(parent)?;
    super::library::transfer_expected(
        input,
        &mut archive,
        &j.bytes,
        &|| j.cancel.load(Ordering::Acquire),
        p.size,
        p.sha,
        Duration::from_secs(7200),
    )?;
    let mut zip = zip::ZipArchive::new(archive)?;
    let tmp = tempfile::tempdir_in(parent)?;
    let tree = tmp.path().join("library");
    fs::create_dir(&tree)?;
    for index in 0..zip.len() {
        if j.cancel.load(Ordering::Acquire) {
            return Err("Cancelled".into());
        }
        let mut e = zip.by_index(index)?;
        let safe = e.enclosed_name().ok_or("Invalid pack entry")?;
        let relative: PathBuf = safe.components().skip(1).collect();
        if relative.as_os_str().is_empty() {
            continue;
        }
        let out = tree.join(p.relative(&relative));
        if e.is_dir() {
            fs::create_dir_all(out)?;
        } else {
            fs::create_dir_all(out.parent().unwrap())?;
            std::io::copy(&mut e, &mut fs::File::create(out)?)?;
        }
    }
    for patch in PACKS.iter().filter(|patch| patch.file == p.file) {
        let path = tree.join(patch.relative(std::path::Path::new(patch.entry)));
        if !path.is_file() {
            return Err(format!("Missing instrument: {}", patch.name).into());
        }
        if matches!(patch.name, "Muldjord" | "Synthesized Percussion") {
            let sfz = fs::read_to_string(&path)?;
            let mut mapped = String::new();
            for line in sfz.lines() {
                mapped.push_str(line);
                mapped.push('\n');
                if matches!(line.trim(), "key=52" | "key=53")
                    || patch.name == "Synthesized Percussion" && line.trim() == "key=54"
                {
                    mapped.push_str("group=9701 off_by=9701 off_mode=fast\n");
                }
            }
            fs::write(path.with_extension("mlkit.sfz"), mapped)?;
        }
        if patch.role == "guitar" && patch.id.starts_with("ml-arranger:studio-meta-") {
            super::guitar_strings::prepare(&path)?;
        }
        if patch.id == "ml-arranger:black-bass-v1" {
            let text = fs::read_to_string(&path)?;
            fs::write(
                path,
                text.replace(
                    "#include \"controls/filter.sfz\"",
                    "// ARIA filter omitted for dry sfizz playback",
                ),
            )?;
        }
    }
    fs::write(tree.join("verified-pack"), p.sha)?;
    // An interrupted first install never exposes a partial library.
    if dest.exists() {
        fs::rename(&dest, tmp.path().join("previous"))?;
    }
    if let Err(e) = fs::rename(&tree, &dest) {
        let _ = fs::rename(tmp.path().join("previous"), &dest);
        return Err(e.into());
    }
    Ok(())
}

#[cfg(test)]
pub fn install_fixture(i: usize, source: &std::path::Path) {
    install_stream(i, &Job::default(), &mut fs::File::open(source).unwrap()).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn staged_archives_restore_and_sound() {
        let Some(root) = std::env::var_os("ML_STUDIO_PACK_ARCHIVES") else {
            return;
        };
        assert!(
            std::env::var_os("ML_PURE_LIBRARY_DIR").is_some(),
            "Use a disposable library"
        );
        let root = PathBuf::from(root);
        let mut failures = Vec::new();
        let only = std::env::var("ML_STUDIO_TEST_PACK_FILES").ok();
        let mut checked = 0;
        for index in all_archives() {
            let pack = &PACKS[index];
            if only.as_ref().is_some_and(|names| !names.split(',').any(|name|name==pack.file)) { continue; }
            checked += 1;
            if !pack.installed() {
                let job = Job::default();
                assert!(install_stream(index, &job, &mut &b"broken"[..]).is_err());
                assert!(!pack.installed());
                job.cancel.store(true, Ordering::Release);
                assert!(install_stream(index, &job, &mut &b"cancel"[..]).is_err());
                assert!(!pack.installed());
                install_fixture(index, &root.join(pack.file));
            }
            for p in PACKS.iter().filter(|p| p.pin == pack.pin) {
                assert!(p.installed());
                let mut synth = crate::native::Synth::studio(&p.path(), p.name, 48000).unwrap();
                synth.offline();
                let keys: &[u8] = match p.role {
                    "drums" => &[36, 37, 38, 42, 44, 46, 41, 45, 48, 49, 51],
                    "bass" => &[40, 45],
                    "guitar" => &[43, 52, 59],
                    _ if p.is_versilian() && p.name.starts_with("Cello") => &[45, 48, 52],
                    _ if p.is_versilian() && p.name.starts_with("Viola") => &[53, 58, 60],
                    _ if p.is_versilian() => &[58, 60, 67],
                    _ => &[48, 60, 67],
                };
                for &key in keys {
                    let mut peaks = Vec::new();
                    for vel in [0.36, 0.89] {
                        synth.reset();
                        if p.name == "Emily Chords" {
                            synth.note(35, 0.8, true);
                        }
                        synth.note(key, vel, true);
                        let (mut l, mut r) = (vec![0.; 12000], vec![0.; 12000]);
                        synth.render(&mut l, &mut r);
                        synth.note(key, 0., false);
                        let peak = l.iter().chain(&r).map(|v| v.abs()).fold(0., f32::max);
                        if !peak.is_finite() || peak < 0.00005 {
                            failures.push(format!("{} {key} {vel} {peak}", p.name));
                        }
                        peaks.push(peak);
                    }
                    if matches!(
                        (p.name, key),
                        ("Muldjord", 38)
                            | ("YR Picked", 40)
                            | ("Meta Upright WAV", 60)
                            | ("Salamander Grand", 60)
                    ) {
                        assert!(
                            peaks[1] > peaks[0] * 1.25,
                            "{} velocity layers: {peaks:?}",
                            p.name
                        );
                    }
                    eprintln!("{} key {key}: {peaks:?}", p.name);
                }
                if let Some(key) = match p.id {
                    "ml-arranger:naked-drums-v1" => Some(38),
                    "ml-arranger:black-bass-v1" => Some(40),
                    "ml-arranger:salamander-v1" => Some(64),
                    _ => None,
                } {
                    let strike = |s: &mut crate::native::Synth| {
                        s.note(key, 0.8, true);
                        let (mut l, mut r) = (vec![0.; 9600], vec![0.; 9600]);
                        s.render(&mut l, &mut r);
                        s.note(key, 0., false);
                        l
                    };
                    assert_ne!(
                        strike(&mut synth),
                        strike(&mut synth),
                        "{} repeated notes",
                        p.name
                    );
                    if key == 64 {
                        synth.cc(64, 1.);
                        strike(&mut synth);
                        let (mut l, mut r) = (vec![0.; 12000], vec![0.; 12000]);
                        synth.render(&mut l, &mut r);
                        assert!(
                            l[6000..].iter().any(|v| v.abs() > 0.001),
                            "Sustained piano release"
                        );
                        synth.cc(64, 0.);
                    }
                }
            }
        }
        assert!(checked > 0, "No matching Studio pack archives");
        assert!(failures.is_empty(), "Silent voices: {failures:?}");
    }
}
