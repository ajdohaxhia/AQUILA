// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Stem separation without Python: an audio file and a model go in; aligned WAV files, progress and cancelling come out.
//! `os_stems` runs the model inside the program. This module downloads the model once, checks it and writes the files.
//! It knows nothing of clips, tracks and dialogs, which are `stem_separation`'s. No audio leaves the computer.
use os_stems::{Network, Stem};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

type Result<T> = std::result::Result<T, String>;

/// HTDemucs (Demucs 4) as exported to ONNX by StemSplit; MIT.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Model {
    /// "vocals", "drums", "bass" and "other".
    Four,
    /// The same with "guitar" and "piano".
    #[allow(dead_code, reason = "ML Studio 1.2 brings the chooser that offers it")]
    Six,
}

impl Model {
    fn asset(self) -> &'static Asset {
        match self {
            Model::Four => &FOUR,
            Model::Six => &SIX,
        }
    }

    /// Whether the model is on this computer, so that separating needs no download.
    pub(crate) fn installed(self) -> bool {
        root().is_ok_and(|root| self.asset().installed(&root))
    }

    /// The size of the download.
    pub(crate) fn megabytes(self) -> u64 {
        megabytes(self.asset().size)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Progress {
    /// Bytes of the model so far, and in all.
    Downloading(u64, u64),
    /// How much of the audio is done, from 0 to 1.
    Separating(f32),
}

impl std::fmt::Display for Progress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Progress::Downloading(done, all) => {
                write!(f, "Downloading the separation model: {} / {} MB", megabytes(done), megabytes(all))
            }
            Progress::Separating(done) => write!(f, "Separating: {}%", (done * 100.0) as u32),
        }
    }
}

/// Separates the audio file at `input`. The folder it returns holds `<stem>.wav` for each of `stems`, at the file's own
/// rate and length. "other" is what the other stems leave, so all the stems together add up to the file. The folder goes
/// when it is dropped; `job_scratch::unmark` and `keep` make it last.
///
/// Downloads a missing model only if `download` says so. It takes minutes, so call it on a thread of its own; it gives up
/// soon after `stop` is set.
pub(crate) fn separate(
    input: &Path,
    model: Model,
    stems: &[&str],
    threads: usize,
    download: bool,
    stop: &AtomicBool,
    progress: impl FnMut(Progress),
) -> Result<tempfile::TempDir> {
    let engine = Engine { root: root()?, asset: model.asset(), threads, open: os_stems::open };
    engine.separate(input, stems, download, stop, progress)
}

/// The models are in `models`, the finished stems in `Separated`.
fn root() -> Result<PathBuf> {
    Ok(os_paths::user_dir().ok_or("No user data folder")?.join("Stem separation"))
}

/// Every stem's file, for clearing up after a job that never ended.
const FILES: [&str; 6] = ["vocals.wav", "drums.wav", "bass.wav", "other.wav", "guitar.wav", "piano.wav"];

struct Engine {
    root: PathBuf,
    asset: &'static Asset,
    threads: usize,
    open: fn(Vec<u8>, &'static [Stem], usize) -> std::result::Result<Box<dyn Network>, os_stems::Error>,
}

impl Engine {
    fn separate(
        &self,
        input: &Path,
        stems: &[&str],
        download: bool,
        stop: &AtomicBool,
        mut progress: impl FnMut(Progress),
    ) -> Result<tempfile::TempDir> {
        check(stop)?;
        let stems = stems.iter().map(|&name| self.asset.stem(name)).collect::<Result<Vec<_>>>()?;
        let separated = self.root.join("Separated");
        io(fs::create_dir_all(&separated))?;
        let lock = io(fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.root.join("separation.lock")))?;
        lock.try_lock().map_err(|_| "Stem separation is already running")?;

        if !self.asset.installed(&self.root) {
            if !download {
                return Err("The separation model is missing. Choose Stem separation again to download it.".into());
            }
            let (size, mut told) = (self.asset.size, 0);
            self.asset.download(&self.root, stop, |count| {
                if count >= told + size / 200 || count == size {
                    told = count;
                    progress(Progress::Downloading(count, size));
                }
            })?;
        }

        progress(Progress::Separating(0.0));
        let sample =
            os_engine::sample::load_shared(input).map_err(|e| format!("Could not decode the sample: {e}"))?;
        let mut network = {
            let model = self.asset.read(&self.root)?;
            check(stop)?;
            (self.open)(model, self.asset.stems, self.threads).map_err(|e| e.to_string())?
        };
        let out = io(crate::job_scratch::create(&separated, "stems", &FILES))?;
        let mut files = Vec::new();
        for stem in stems {
            let path = out.path().join(format!("{}.wav", stem.name()));
            let mut file = std::io::BufWriter::new(io(fs::File::create(path))?);
            io(os_engine::wav::write_f32_stereo_header(&mut file, sample.rate, sample.frames() as u64))?;
            files.push((stem, file));
        }
        os_stems::separate(
            os_stems::Audio { rate: sample.rate, left: &sample.left, right: &sample.right },
            &mut *network,
            stop,
            |done| progress(Progress::Separating(done)),
            |stem, audio| match files.iter_mut().find(|(s, _)| *s == stem) {
                Some((_, file)) => audio.iter().try_for_each(|v| file.write_all(&v.to_le_bytes())),
                None => Ok(()),
            },
        )
        .map_err(|e| e.to_string())?;
        for (_, file) in &mut files {
            io(file.flush())?;
        }
        Ok(out)
    }
}

/// A model on Hugging Face, at a fixed revision.
struct Asset {
    file: &'static str,
    url: &'static str,
    size: u64,
    sha256: &'static str,
    /// Its stems, in the order of its answer.
    stems: &'static [Stem],
}

static FOUR: Asset = Asset {
    file: "htdemucs_fp16weights.onnx",
    url: "https://huggingface.co/StemSplitio/htdemucs-onnx/resolve/d54ed9eb60e258ea82131c6ee14578628816456a/htdemucs_fp16weights.onnx",
    size: 165_612_636,
    sha256: "d05c269d0178d2a72ad484b10b11dd370193fc923201c3b27a99f848745db70a",
    stems: &[Stem::Drums, Stem::Bass, Stem::Other, Stem::Vocals],
};

static SIX: Asset = Asset {
    file: "htdemucs_6s_fp16weights.onnx",
    url: "https://huggingface.co/StemSplitio/htdemucs-6s-onnx/resolve/49df9b6989cf2150840ea65b0bef77a2e471b678/htdemucs_6s_fp16weights.onnx",
    size: 136_428_532,
    sha256: "7ce55792e2231c93fbf92de95f5fd5b3a5e6c89f7db690dfd693e8f1dce56869",
    stems: &[Stem::Drums, Stem::Bass, Stem::Other, Stem::Vocals, Stem::Guitar, Stem::Piano],
};

impl Asset {
    fn stem(&self, name: &str) -> Result<Stem> {
        self.stems.iter().copied().find(|s| s.name() == name).ok_or_else(|| format!("This model has no \"{name}\" stem"))
    }

    fn path(&self, root: &Path) -> PathBuf {
        root.join("models").join(self.file)
    }

    fn installed(&self, root: &Path) -> bool {
        fs::metadata(self.path(root)).is_ok_and(|m| m.is_file() && m.len() == self.size)
    }

    /// The model, once its SHA-256 is right. A damaged file goes, so that the next try downloads it again.
    fn read(&self, root: &Path) -> Result<Vec<u8>> {
        let path = self.path(root);
        let bytes = io(fs::read(&path))?;
        if format!("{:x}", Sha256::digest(&bytes)) != self.sha256 {
            let _ = fs::remove_file(path);
            return Err("The separation model was damaged. Choose Stem separation again to download it.".into());
        }
        Ok(bytes)
    }

    /// Downloads the model. It takes its place only when it is whole and its SHA-256 is right.
    fn download(&self, root: &Path, stop: &AtomicBool, mut progress: impl FnMut(u64)) -> Result<()> {
        let path = self.path(root);
        let part = path.with_extension("part");
        let mut fetch = || {
            let response = ureq::AgentBuilder::new()
                .timeout_connect(Duration::from_secs(30))
                .timeout_read(Duration::from_secs(30))
                .build()
                .get(self.url)
                .call()
                .map_err(|e| format!("The download failed: {e}"))?;
            let mut input = response.into_reader();
            let mut out = io(fs::File::create(&part))?;
            let (mut hash, mut count, mut buf) = (Sha256::new(), 0, vec![0; 1 << 16]);
            while count <= self.size {
                check(stop)?;
                let n = input.read(&mut buf).map_err(|e| format!("The download failed: {e}"))?;
                if n == 0 {
                    break;
                }
                io(out.write_all(&buf[..n]))?;
                hash.update(&buf[..n]);
                count += n as u64;
                progress(count);
            }
            if count != self.size || format!("{:x}", hash.finalize()) != self.sha256 {
                return Err("The downloaded model failed verification. Please try again.".into());
            }
            io(out.sync_all())
        };
        let result = io(fs::create_dir_all(root.join("models"))).and_then(|()| fetch());
        if result.is_err() {
            let _ = fs::remove_file(&part);
        }
        result.and_then(|()| io(fs::rename(part, path)))
    }
}

fn megabytes(bytes: u64) -> u64 {
    (bytes + 500_000) / 1_000_000
}

fn check(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::Relaxed) { Err("Cancelled".into()) } else { Ok(()) }
}

fn io<T>(r: std::io::Result<T>) -> Result<T> {
    r.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    /// Hands every stem a tenth of what it hears.
    struct Tenths(&'static [Stem]);
    impl Network for Tenths {
        fn stems(&self) -> &[Stem] {
            self.0
        }
        fn run(&mut self, mix: &[f32], answer: &mut [f32], _: &AtomicBool) -> std::result::Result<(), os_stems::Error> {
            for out in answer.chunks_exact_mut(mix.len()) {
                out.iter_mut().zip(mix).for_each(|(o, m)| *o = m * 0.1);
            }
            Ok(())
        }
    }

    /// Runs until it is told to stop.
    struct Endless(&'static [Stem]);
    impl Network for Endless {
        fn stems(&self) -> &[Stem] {
            self.0
        }
        fn run(&mut self, _: &[f32], _: &mut [f32], stop: &AtomicBool) -> std::result::Result<(), os_stems::Error> {
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(os_stems::Error::Cancelled)
        }
    }

    const PAYLOAD: &[u8] = b"a model of a model";

    /// A model of `stems` whose download is `sent`, served once.
    fn served(stems: &'static [Stem], sent: &'static [u8], claimed: usize) -> &'static Asset {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/model.onnx", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 4096]);
            let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {claimed}\r\nConnection: close\r\n\r\n");
            let _ = stream.write_all(sent);
        });
        Box::leak(Box::new(Asset {
            file: "model.onnx",
            url: url.leak(),
            size: PAYLOAD.len() as u64,
            sha256: format!("{:x}", Sha256::digest(PAYLOAD)).leak(),
            stems,
        }))
    }
    fn engine(dir: &tempfile::TempDir, asset: &'static Asset) -> Engine {
        Engine { root: dir.path().join("Stem separation"), asset, threads: 2, open: |model, stems, threads| {
            assert_eq!((&model[..], threads), (PAYLOAD, 2));
            Ok(Box::new(Tenths(stems)))
        } }
    }
    /// A second of a tone that is not the same on both sides.
    fn song(dir: &tempfile::TempDir) -> PathBuf {
        let path = dir.path().join("song.wav");
        let audio: Vec<f32> = (0..48_000)
            .flat_map(|n| {
                let v = (n as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.1;
                [v, v * 0.5]
            })
            .collect();
        os_engine::wav::write_f32_stereo(&mut fs::File::create(&path).unwrap(), 48_000, &audio).unwrap();
        path
    }
    fn names(asset: &Asset) -> Vec<&'static str> {
        asset.stems.iter().map(|s| s.name()).collect()
    }
    /// How far the sum of the folder's stems is from the song, at worst.
    fn off_by(song: &Path, out: &Path, stems: &[&str]) -> f64 {
        let song = os_engine::sample::load_shared(song).unwrap();
        let mut rest = [&song.left, &song.right].map(|side| side.iter().map(|v| f64::from(*v)).collect::<Vec<_>>());
        for stem in stems {
            let stem = os_engine::sample::load_shared(&out.join(format!("{stem}.wav"))).unwrap();
            assert_eq!((stem.rate, stem.frames()), (song.rate, song.frames()));
            for (rest, side) in rest.iter_mut().zip([&stem.left, &stem.right]) {
                rest.iter_mut().zip(side.iter()).for_each(|(r, v)| *r -= f64::from(*v));
            }
        }
        rest.iter().flatten().fold(0.0, |worst, r| r.abs().max(worst))
    }
    fn files(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir).into_iter().flatten()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|name| name != ".ml-studio-job")
            .collect();
        names.sort();
        names
    }

    #[test]
    fn four_or_six_stems_add_up_to_the_song_and_the_model_is_downloaded_once() {
        for asset in [&FOUR, &SIX] {
            let dir = tempfile::tempdir().unwrap();
            let song = song(&dir);
            let stems = names(asset);
            let engine = engine(&dir, served(asset.stems, PAYLOAD, PAYLOAD.len()));
            let mut news = Vec::new();
            let out = engine.separate(&song, &stems, true, &AtomicBool::new(false), |p| news.push(p)).unwrap();
            assert_eq!(files(out.path()).len(), stems.len());
            assert!(off_by(&song, out.path(), &stems) < 1e-6);
            let size = PAYLOAD.len() as u64;
            assert_eq!(news, [Progress::Downloading(size, size), Progress::Separating(0.0), Progress::Separating(1.0)]);

            // The server is gone: the second time runs from the disk. Only the stems asked for are written.
            let out = engine.separate(&song, &["vocals", "bass"], false, &AtomicBool::new(false), |_| {}).unwrap();
            assert_eq!(files(out.path()), ["bass.wav", "vocals.wav"]);
            drop(out);
            assert_eq!(files(&engine.root), ["Separated", "models", "separation.lock"]);
        }
    }

    #[test]
    fn a_bad_download_is_reported_and_leaves_nothing() {
        for (sent, claimed) in [
            (&b"a model of a mOdel"[..], PAYLOAD.len()), // damaged: the same length, another SHA-256
            (b"a model", 7),                             // too short
            (b"a model", PAYLOAD.len()),                 // the connection breaks off
            (b"a model of a model and then some", 32),   // too long
        ] {
            let dir = tempfile::tempdir().unwrap();
            let engine = engine(&dir, served(FOUR.stems, sent, claimed));
            let result = engine.separate(&song(&dir), &["vocals"], true, &AtomicBool::new(false), |p| {
                assert!(matches!(p, Progress::Downloading(..)), "nothing is separated");
            });
            assert!(result.is_err());
            assert!(!engine.asset.installed(&engine.root));
            assert_eq!(files(&engine.root.join("models")), [""; 0]);
            assert_eq!(files(&engine.root.join("Separated")), [""; 0]);
        }
    }

    #[test]
    fn a_model_damaged_on_disk_is_downloaded_again() {
        let dir = tempfile::tempdir().unwrap();
        let engine = engine(&dir, served(FOUR.stems, PAYLOAD, PAYLOAD.len()));
        let (song, go) = (song(&dir), AtomicBool::new(false));
        fs::create_dir_all(engine.root.join("models")).unwrap();
        fs::write(engine.asset.path(&engine.root), b"a model of a mOdel").unwrap();
        assert!(engine.asset.installed(&engine.root), "its length is right");
        assert!(engine.separate(&song, &["vocals"], true, &go, |_| {}).unwrap_err().contains("damaged"));
        assert!(!engine.asset.installed(&engine.root));
        engine.separate(&song, &["vocals"], true, &go, |_| {}).unwrap();
    }

    #[test]
    fn nothing_is_downloaded_unasked() {
        let dir = tempfile::tempdir().unwrap();
        let asset = Asset { file: "model.onnx", url: "http://127.0.0.1:1/", size: 1, sha256: "", stems: FOUR.stems };
        let engine = engine(&dir, Box::leak(Box::new(asset)));
        let result = engine.separate(&song(&dir), &["vocals"], false, &AtomicBool::new(false), |_| panic!("nothing runs"));
        assert!(result.unwrap_err().contains("missing"));
    }

    #[test]
    fn cancelling_a_download_or_a_separation_leaves_nothing() {
        // The server sends a part and then more and more, until nobody listens.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/model.onnx", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 4096]);
            let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: 1000000\r\n\r\n");
            while stream.write_all(&[7; 1000]).is_ok() {
                std::thread::sleep(Duration::from_millis(1));
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let song = song(&dir);
        let asset = Asset { file: "model.onnx", url: url.leak(), size: 1_000_000, sha256: "", stems: FOUR.stems };
        let downloading = engine(&dir, Box::leak(Box::new(asset)));
        let stop = AtomicBool::new(false);
        let result = downloading.separate(&song, &["vocals"], true, &stop, |p| {
            assert!(matches!(p, Progress::Downloading(..)));
            stop.store(true, Ordering::Relaxed);
        });
        assert_eq!(result.unwrap_err(), "Cancelled");
        assert_eq!(files(&downloading.root.join("models")), [""; 0]);
        server.join().unwrap();

        let separating = Engine {
            open: |_, stems, _| Ok(Box::new(Endless(stems))),
            ..engine(&dir, served(FOUR.stems, PAYLOAD, PAYLOAD.len()))
        };
        let stop = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while files(&separating.root.join("Separated")).is_empty() {
                    std::thread::sleep(Duration::from_millis(1));
                }
                stop.store(true, Ordering::Relaxed);
            });
            let result = separating.separate(&song, &["vocals"], true, &stop, |_| {});
            assert_eq!(result.unwrap_err(), "Cancelled");
        });
        assert_eq!(files(&separating.root.join("Separated")), [""; 0]);
        assert!(separating.asset.installed(&separating.root), "the model stays for the next time");
    }

    #[test]
    fn two_jobs_never_run_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let engine = engine(&dir, served(FOUR.stems, PAYLOAD, PAYLOAD.len()));
        let (song, go) = (song(&dir), AtomicBool::new(false));
        engine.separate(&song, &["vocals"], true, &go, |p| {
            if p == Progress::Separating(0.0) {
                let second = engine.separate(&song, &["vocals"], false, &go, |_| {});
                assert_eq!(second.unwrap_err(), "Stem separation is already running");
            }
        })
        .unwrap();
    }

    #[test]
    fn the_models_are_pinned_and_have_the_stems_the_choosers_name() {
        for (model, stems, size) in [
            (Model::Four, &["vocals", "drums", "bass", "other"][..], 166),
            (Model::Six, &["vocals", "drums", "bass", "other", "guitar", "piano"], 136),
        ] {
            let asset = model.asset();
            assert!(asset.url.starts_with("https://huggingface.co/") && asset.url.ends_with(asset.file));
            assert!(!asset.url.contains("/main/"), "a revision, not a branch");
            assert_eq!(asset.sha256.len(), 64);
            assert_eq!(model.megabytes(), size);
            assert_eq!(asset.stems.len(), stems.len());
            for stem in stems {
                assert!(asset.stem(stem).is_ok());
                assert!(FILES.contains(&format!("{stem}.wav").as_str()));
            }
            assert!(asset.stem("kick").is_err());
        }
        assert_eq!(Progress::Downloading(41_000_000, FOUR.size).to_string(), "Downloading the separation model: 41 / 166 MB");
        assert_eq!(Progress::Separating(0.429).to_string(), "Separating: 42%");
    }

    /// The real models on a real song. `AQUILA_STEMS_ROOT` is a scratch folder for the models, which are downloaded
    /// (302 MB) if they are not there, and for the stems; `AQUILA_STEMS_SONG` is an audio file.
    #[test]
    #[ignore = "downloads the models"]
    fn a_real_song_becomes_four_and_six_stems() {
        let root = PathBuf::from(std::env::var_os("AQUILA_STEMS_ROOT").expect("AQUILA_STEMS_ROOT"));
        let song = PathBuf::from(std::env::var_os("AQUILA_STEMS_SONG").expect("AQUILA_STEMS_SONG"));
        for asset in [&FOUR, &SIX] {
            let engine = Engine { root: root.clone(), asset, threads: 4, open: os_stems::open };
            let stems = names(asset);
            let start = std::time::Instant::now();
            let out = engine.separate(&song, &stems, true, &AtomicBool::new(false), |_| {}).unwrap().keep();
            let took = start.elapsed().as_secs_f32();
            let worst = off_by(&song, &out, &stems);
            println!("{} stems: {took:.1} s, off by {worst:.1e}, in {}", stems.len(), out.display());
            assert!(worst < 1e-6);
        }
    }
}
