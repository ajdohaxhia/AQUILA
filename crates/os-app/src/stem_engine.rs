// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Stem separation without Python: an audio file goes in; aligned WAV files, progress and cancelling come out.
//! `os_stems` runs the networks inside the program, one after the other: the first takes the song apart into voices, drums, bass and the
//! rest, and others go on with what it made. This module downloads each network once, checks it and writes the files.
//! It knows nothing of clips, tracks and windows, which are `stem_separation`'s. No audio leaves the computer.
use crate::dialog::PERCENT;
use crate::model_file::{ModelFile, check, io, megabytes};
use os_engine::Sample;
use os_stems::{Network, Stem};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Progress {
    /// Bytes of the networks so far, and in all.
    Downloading(u64, u64),
    /// How much of the work is done, from 0 to 1.
    Separating(f32),
    /// How loud a stem is that this pass makes, from this one of the song's [`FINE`] stretches on.
    Heard(usize, Stem, usize, Vec<f32>),
}

/// A song is this many stretches long where its loudness is told.
pub(crate) const FINE: usize = 600;

impl Progress {
    /// What is going on, and how much of it is done out of how much: bytes, or hundredths (`dialog::PERCENT`).
    pub(crate) fn told(&self) -> Option<(&'static str, (u64, u64))> {
        match *self {
            Progress::Downloading(done, all) => Some(("Downloading the separation model...", (done, all))),
            Progress::Separating(done) => Some(("Separating...", ((done * 100.0) as u64, PERCENT))),
            Progress::Heard(..) => None,
        }
    }
}

/// Separates the audio file at `input`. The folder it returns holds `<part>.wav` for each of `parts`, at the file's own rate and length.
/// "other" is what the other parts leave, so all of them together add up to the file. The folder goes when it is dropped;
/// `job_scratch::unmark` and `keep` make it last.
///
/// With `best` the first division is made by a network that hears far more, and takes five times as long.
/// Downloads missing networks only if `download` says so. It takes minutes, so call it on a thread of its own; it gives up soon after
/// `stop` is set.
pub(crate) fn separate(
    input: &Path,
    parts: &[Stem],
    best: bool,
    threads: usize,
    download: bool,
    stop: &AtomicBool,
    progress: impl FnMut(Progress),
) -> Result<tempfile::TempDir> {
    Engine { root: root()?, passes: passes(best), threads }.separate(input, parts, download, stop, progress)
}

/// How many megabytes have to be downloaded before a song can be taken apart into `parts`.
pub(crate) fn to_download(parts: &[Stem], best: bool) -> u64 {
    let Ok(root) = root() else { return 0 };
    let engine = Engine { root, passes: passes(best), threads: 1 };
    megabytes(engine.missing(&engine.plan(parts, |_, _| false)).iter().map(|m| m.size).sum())
}

/// What `stem` is taken out of, one pass after the other, and itself. What is left of a song gets less with every pass that leaves something.
pub(crate) fn road(stem: Stem) -> Vec<(usize, Stem)> {
    let leaves = |n: &usize| PASSES[*n].makes.contains(&Stem::Other);
    if stem == Stem::Other { return (0..PASSES.len()).filter(leaves).map(|n| (n, stem)).collect(); }
    let own = PASSES.iter().position(|p| p.makes.contains(&stem)).unwrap_or(0);
    let mut road = PASSES[own].hears.first().map_or_else(Vec::new, |heard| road(*heard));
    road.retain(|(n, _)| *n < own);
    road.push((own, stem));
    road
}

/// Whether `recognize` needs no download.
pub(crate) fn can_recognize() -> bool { root().is_ok_and(|root| PASSES[2].models.iter().all(|m| m.installed(&root.join("models")))) }

/// Which one thing each of the `sounds` is, as the network for six parts hears it: "vocals", "drums", "bass", "guitar" or "piano", or nothing if it is
/// several things, or another. Each sound is a few excerpts, which have to agree.
pub(crate) fn recognize(sounds: &[Vec<Sample>], download: bool, stop: &AtomicBool, mut progress: impl FnMut(Progress)) -> Result<Vec<&'static str>> {
    let engine = Engine { root: root()?, passes: &PASSES, threads: 2 };
    let pass = &PASSES[2];
    if download { engine.download(&pass.models.iter().collect::<Vec<_>>(), stop, &mut progress)?; }
    let mut network = engine.open(pass, stop)?;
    sounds.iter().map(|excerpts| {
        let mut votes = excerpts.iter().map(|sound| what(sound, &mut *network, stop)).collect::<Result<Vec<_>>>()?;
        votes.dedup();
        Ok(if votes.len() == 1 { votes[0] } else { "" })
    }).collect()
}

/// The one thing that `sound` is. It has to be louder by far than everything else in it, and nearly all of it.
fn what(sound: &Sample, network: &mut dyn Network, stop: &AtomicBool) -> Result<&'static str> {
    let whole = sound.left.iter().chain(&sound.right).map(|v| f64::from(v * v)).sum::<f64>();
    let mut heard: Vec<(Stem, f64, f64)> = network.stems().iter().map(|s| (*s, 0.0, 0.0)).collect();
    let mut at = vec![0; heard.len()];
    os_stems::separate(os_stems::Audio { rate: sound.rate, left: &sound.left, right: &sound.right }, network, stop, |_| {}, |stem, audio| {
        let k = heard.iter().position(|h| h.0 == stem).expect("one of its stems");
        for frame in audio.chunks_exact(2) {
            let (l, r) = (f64::from(frame[0]), f64::from(frame[1]));
            heard[k].1 += l * l + r * r;
            heard[k].2 += l * f64::from(sound.left[at[k]]) + r * f64::from(sound.right[at[k]]);
            at[k] += 1;
        }
        Ok(())
    }).map_err(|e| e.to_string())?;
    let all: f64 = heard.iter().map(|h| h.1).sum();
    heard.sort_by(|a, b| b.1.total_cmp(&a.1));
    let [(stem, loud, alike), (_, second, _), ..] = heard[..] else { return Ok("") };
    // What is left of the sound without the best copy of it that this stem can give.
    let explained = alike * alike / (loud * whole + 1e-30);
    Ok(if stem != Stem::Other && loud > 0.0 && loud >= 2.5 * second && loud >= 0.63 * all && explained >= 0.70 { stem.name() } else { "" })
}

/// The networks are in `models`, the finished stems in `Separated`.
fn root() -> Result<PathBuf> {
    Ok(os_paths::user_dir().ok_or("No user data folder")?.join("Stem separation"))
}

/// What one network hears, and what it makes of it.
struct Pass {
    /// The first of these, less the others; the song itself, if there is none.
    hears: &'static [Stem],
    /// In the order of its answer. Where two make the same stem, the first one's counts.
    makes: &'static [Stem],
    models: &'static [ModelFile],
    /// Opens the network in these files, on so many threads.
    open: fn(&[PathBuf], &'static [Stem], usize) -> std::result::Result<Box<dyn Network>, os_stems::Error>,
    /// How long it takes next to the others.
    work: f32,
}

static PASSES: [Pass; 3] = [FOUR, VOICES, SIX];
static BEST: [Pass; 3] = [FISSION, VOICES, SIX];

fn passes(best: bool) -> &'static [Pass] { if best { &BEST } else { &PASSES } }

fn htdemucs(files: &[PathBuf], makes: &'static [Stem], threads: usize) -> std::result::Result<Box<dyn Network>, os_stems::Error> {
    os_stems::open(fs::read(&files[0]).map_err(|e| os_stems::Error::Model(e.to_string()))?, makes, threads)
}

/// HTDemucs (Demucs 4) as exported to ONNX by StemSplit; MIT.
const FOUR: Pass = Pass {
    hears: &[],
    makes: &[Stem::Drums, Stem::Bass, Stem::Other, Stem::Vocals],
    models: &[ModelFile {
        file: "htdemucs_fp16weights.onnx",
        url: "https://huggingface.co/StemSplitio/htdemucs-onnx/resolve/d54ed9eb60e258ea82131c6ee14578628816456a/htdemucs_fp16weights.onnx",
        size: 165_612_636,
        sha256: "d05c269d0178d2a72ad484b10b11dd370193fc923201c3b27a99f848745db70a",
    }],
    open: htdemucs,
    work: 1.0,
};

/// Meta's Stem Fission in its small form; MIT.
const FISSION: Pass = Pass {
    hears: &[],
    makes: &[Stem::Drums, Stem::Bass, Stem::Other, Stem::Vocals],
    models: &[
        ModelFile {
            file: "stem-fission-v1-Small-encoder-da2aaa09.pt",
            url: "https://huggingface.co/facebook/stem-fission/resolve/42d524af9997186360cc6a5dcc227c6100ac178a/stem-fission-v1-Small-encoder-da2aaa09.pt",
            size: 1_612_655_987,
            sha256: "da2aaa09c546e89a4cb7329797e0dc8c7430befb42652e62fe184f6b71b3ceee",
        },
        ModelFile {
            file: "stem-fission-v1-Small-separator-967e9642.pt",
            url: "https://huggingface.co/facebook/stem-fission/resolve/42d524af9997186360cc6a5dcc227c6100ac178a/stem-fission-v1-Small-separator-967e9642.pt",
            size: 161_745_483,
            sha256: "967e9642af28005e741453542be00846cccb0dbd58bff67c0164514f60ebcef3",
        },
    ],
    open: |files, _, threads| os_stems::fission::open(&files[0], &files[1], threads),
    work: 5.0,
};

/// anvuew's BS-RoFormer, learned on becruily's data; GPL-3.0.
const VOICES: Pass = Pass {
    hears: &[Stem::Vocals],
    makes: &[Stem::Lead, Stem::Backing],
    models: &[ModelFile {
        file: "karaoke_bs_roformer_anvuew.ckpt",
        url: "https://huggingface.co/anvuew/karaoke_bs_roformer/resolve/0d4423d42e12cf2ba39ae09171028507b8a2a7be/karaoke_bs_roformer_anvuew.ckpt",
        size: 204_486_925,
        sha256: "206d04757cb5f75ca3b55f8a0a48f5c26aa2351d4ff3c7adbfc9affa30ea3ae4",
    }],
    open: |files, _, threads| os_stems::voices::open(&files[0], threads),
    work: 2.9,
};

/// HTDemucs for six stems, of which two count here. It hears only what is neither voice nor drums nor bass.
const SIX: Pass = Pass {
    hears: &[Stem::Other],
    makes: &[Stem::Drums, Stem::Bass, Stem::Other, Stem::Vocals, Stem::Guitar, Stem::Piano],
    models: &[ModelFile {
        file: "htdemucs_6s_fp16weights.onnx",
        url: "https://huggingface.co/StemSplitio/htdemucs-6s-onnx/resolve/49df9b6989cf2150840ea65b0bef77a2e471b678/htdemucs_6s_fp16weights.onnx",
        size: 136_428_532,
        sha256: "7ce55792e2231c93fbf92de95f5fd5b3a5e6c89f7db690dfd693e8f1dce56869",
    }],
    open: htdemucs,
    work: 0.9,
};

struct Engine {
    root: PathBuf,
    passes: &'static [Pass],
    threads: usize,
}

/// A pass, and those of its stems that are of use: to who asked, or to a later pass.
type Step = (&'static Pass, Vec<Stem>);

fn file(stem: Stem) -> String { format!("{}.wav", stem.name()) }

fn names(stems: &[Stem]) -> Vec<&'static str> { stems.iter().map(|s| s.name()).collect() }

impl Engine {
    /// Whose work `stem` is.
    fn maker(&self, stem: Stem) -> usize { self.passes.iter().position(|p| p.makes.contains(&stem)).expect("a stem of a pass") }

    /// The passes that `parts` need, in their turn. What is `there` already needs none.
    fn plan(&self, parts: &[Stem], there: impl Fn(&Pass, &[Stem]) -> bool) -> Vec<Step> {
        let mut wanted: Vec<Stem> = parts.iter().copied().filter(|p| *p != Stem::Other).collect();
        let mut plan = Vec::new();
        for (n, pass) in self.passes.iter().enumerate().rev() {
            let makes: Vec<Stem> = pass.makes.iter().copied().filter(|s| wanted.contains(s) && self.maker(*s) == n).collect();
            if makes.is_empty() || there(pass, &makes) { continue; }
            wanted.extend(pass.hears);
            plan.insert(0, (pass, makes));
        }
        plan
    }

    /// What a song's stems are remembered by: the network, after those that it builds on.
    fn key(&self, pass: &Pass) -> String {
        let own = pass.models.iter().map(|m| &m.sha256[..m.sha256.len().min(12)]).collect::<Vec<_>>().join("-");
        pass.hears.first().map_or_else(String::new, |heard| self.key(&self.passes[self.maker(*heard)]) + "-") + &own
    }

    fn missing(&self, plan: &[Step]) -> Vec<&'static ModelFile> {
        plan.iter().flat_map(|(pass, _)| pass.models).filter(|m| !m.installed(&self.root.join("models"))).collect()
    }

    fn download(&self, models: &[&ModelFile], stop: &AtomicBool, progress: &mut impl FnMut(Progress)) -> Result<()> {
        let folder = self.root.join("models");
        let missing: Vec<_> = models.iter().filter(|m| !m.installed(&folder)).collect();
        let (all, mut before, mut told) = (missing.iter().map(|m| m.size).sum::<u64>(), 0, 0);
        for model in missing {
            model.download(&folder, true, stop, |count| {
                let count = before + count;
                if count >= told + all / 200 || count == all {
                    told = count;
                    progress(Progress::Downloading(count, all));
                }
            })?;
            before += model.size;
        }
        Ok(())
    }

    fn open(&self, pass: &Pass, stop: &AtomicBool) -> Result<Box<dyn Network>> {
        let models = self.root.join("models");
        for model in pass.models { model.check(&models, stop)?; }
        (pass.open)(&pass.models.iter().map(|m| m.path(&models)).collect::<Vec<_>>(), pass.makes, self.threads).map_err(|e| e.to_string())
    }

    fn separate(
        &self,
        input: &Path,
        parts: &[Stem],
        download: bool,
        stop: &AtomicBool,
        mut progress: impl FnMut(Progress),
    ) -> Result<tempfile::TempDir> {
        check(stop)?;
        let separated = self.root.join("Separated");
        io(fs::create_dir_all(&separated))?;
        let files: Vec<String> = self.passes.iter().flat_map(|p| p.makes).map(|s| file(*s)).collect();
        let out = io(crate::job_scratch::create(&separated, "stems", &files.iter().map(String::as_str).collect::<Vec<_>>()))?;
        // What was made of the same song before is taken from there, and the networks need not even be here.
        let memory = crate::song_memory::song(input, stop);
        // A part that was made here before is that part already: it is not looked for again in itself.
        let itself = input.starts_with(&separated).then(|| {
            self.passes.iter().flat_map(|p| p.makes).copied().find(|stem| *stem != Stem::Other && input.file_name().is_some_and(|name| name == file(*stem).as_str()))
        }).flatten();
        let plan = self.plan(parts, |pass, makes| {
            itself.is_some_and(|own| makes == [own] && fs::copy(input, out.path().join(file(own))).is_ok())
                || memory.as_ref().is_some_and(|m| m.stems(&self.key(pass), &names(makes), out.path()))
        });
        let lock = io(fs::OpenOptions::new().create(true).truncate(false).write(true).open(self.root.join("separation.lock")))?;
        if !plan.is_empty() { lock.try_lock().map_err(|_| "Stem separation is already running")?; }
        if !download && !self.missing(&plan).is_empty() {
            return Err("The separation model is missing. Choose Stem separation again to download it.".into());
        }
        self.download(&plan.iter().flat_map(|(pass, _)| pass.models).collect::<Vec<_>>(), stop, &mut progress)?;

        progress(Progress::Separating(0.0));
        let song = os_engine::sample::load_shared(input).map_err(|e| format!("Could not decode the sample: {e}"))?;
        let (all, mut before) = (plan.iter().map(|(pass, _)| pass.work).sum::<f32>(), 0.0);
        for (pass, makes) in &plan {
            check(stop)?;
            let turn = self.passes.iter().position(|p| std::ptr::eq(p, *pass)).expect("a pass of the plan");
            let heard = match pass.hears {
                [] => None,
                [first, others @ ..] => Some(less(load(out.path(), *first)?, out.path(), others)?),
            };
            let heard = heard.as_ref().unwrap_or(&song);
            let mut network = self.open(pass, stop)?;
            // What nobody asked for is only listened to: it shows how the song comes apart.
            let of_use = |s: &&Stem| **s == Stem::Other || self.maker(**s) == turn;
            let mut files = pass.makes.iter().filter(of_use).map(|s| Writer::new(makes.contains(s).then(|| out.path()), turn, *s, heard)).collect::<Result<Vec<_>>>()?;
            let news = std::cell::RefCell::new(Vec::new());
            os_stems::separate(
                os_stems::Audio { rate: heard.rate, left: &heard.left, right: &heard.right },
                &mut *network,
                stop,
                |done| {
                    news.borrow_mut().drain(..).for_each(&mut progress);
                    progress(Progress::Separating((before + done * pass.work) / all));
                },
                |stem, audio| match files.iter_mut().find(|f| f.stem == stem) {
                    Some(file) => file.write(audio).map(|heard| news.borrow_mut().push(heard)),
                    None => Ok(()),
                },
            )
            .map_err(|e| e.to_string())?;
            for file in files { file.end()?; }
            if let Some(memory) = &memory { memory.keep_stems(&self.key(pass), &names(makes), out.path()); }
            before += pass.work;
        }
        if parts.contains(&Stem::Other) {
            let others: Vec<Stem> = parts.iter().copied().filter(|p| *p != Stem::Other).collect();
            let rest = less(Sample::clone(&song), out.path(), &others)?;
            let last = self.passes.iter().rposition(|p| p.makes.contains(&Stem::Other) && plan.iter().any(|(q, _)| std::ptr::eq(p, *q)));
            let mut file = Writer::new(Some(out.path()), last.unwrap_or(0), Stem::Other, &rest)?;
            let audio: Vec<f32> = rest.left.iter().zip(&rest.right).flat_map(|(l, r)| [*l, *r]).collect();
            progress(io(file.write(&audio))?);
            file.end()?;
        }
        // What only a later pass has heard goes.
        for stem in self.passes.iter().flat_map(|p| p.makes).filter(|s| !parts.contains(s)) { let _ = fs::remove_file(out.path().join(file(*stem))); }
        progress(Progress::Separating(1.0));
        Ok(out)
    }
}

/// Puts what is not really in the song back into everything else: an empty track is of no use. It answers with the parts that are left of `parts`.
/// The singer stays, whoever asked for one.
pub(crate) fn tidy(song: &Path, folder: &Path, parts: &[Stem]) -> Result<Vec<Stem>> {
    if !parts.contains(&Stem::Other) { return Ok(parts.to_vec()); }
    let song = os_engine::sample::load_shared(song).map_err(|e| e.to_string())?;
    let (mut left, mut back) = (Vec::new(), Vec::new());
    for stem in parts {
        let stays = matches!(stem, Stem::Other | Stem::Vocals | Stem::Lead) || is_there(&load(folder, *stem)?, &song);
        if stays { left.push(*stem) } else { back.push(*stem) }
    }
    if back.is_empty() || left.len() < 2 { return Ok(parts.to_vec()); }
    let others: Vec<Stem> = left.iter().copied().filter(|s| *s != Stem::Other).collect();
    let rest = less(Sample::clone(&song), folder, &others)?;
    let mut file = Writer::new(Some(folder), 0, Stem::Other, &rest)?;
    io(file.write(&rest.left.iter().zip(&rest.right).flat_map(|(l, r)| [*l, *r]).collect::<Vec<_>>()))?;
    file.end()?;
    for stem in back { let _ = fs::remove_file(folder.join(self::file(stem))); }
    Ok(left)
}

/// Whether a part is heard for a twentieth of the song, or for four seconds: louder than 28 decibels under the song's loudest half second.
fn is_there(part: &Sample, song: &Sample) -> bool {
    let long = (song.rate as usize / 2).max(1);
    let loud = |s: &Sample| -> Vec<f32> {
        (0..s.frames().div_ceil(long)).map(|k| {
            let at = k * long..((k + 1) * long).min(s.frames());
            s.left[at.clone()].iter().chain(&s.right[at]).map(|v| v * v).sum::<f32>() / long as f32
        }).collect()
    };
    let most = loud(song).into_iter().fold(0.0, f32::max);
    let part = loud(part);
    part.iter().filter(|v| **v > most * 0.0016).count() >= part.len().div_ceil(20).min(8)
}

fn load(folder: &Path, stem: Stem) -> Result<Sample> {
    os_engine::sample::load(&folder.join(file(stem))).map_err(|e| e.to_string())
}

/// `sound` without the `stems` in `folder`.
fn less(mut sound: Sample, folder: &Path, stems: &[Stem]) -> Result<Sample> {
    for stem in stems {
        let stem = load(folder, *stem)?;
        for (side, part) in [(&mut sound.left, &stem.left), (&mut sound.right, &stem.right)] {
            for (v, p) in side.iter_mut().zip(part) { *v -= p; }
        }
    }
    Ok(sound)
}

/// A stem on its way to the disk, if it is to be kept.
struct Writer {
    stem: Stem,
    turn: usize,
    file: Option<std::io::BufWriter<fs::File>>,
    frames: usize,
    written: usize,
}

impl Writer {
    fn new(folder: Option<&Path>, turn: usize, stem: Stem, like: &Sample) -> Result<Self> {
        let file = folder.map(|folder| {
            let mut file = std::io::BufWriter::new(io(fs::File::create(folder.join(file(stem))))?);
            io(os_engine::wav::write_f32_stereo_header(&mut file, like.rate, like.frames() as u64)).map(|()| file)
        });
        Ok(Writer { stem, turn, file: file.transpose()?, frames: like.frames(), written: 0 })
    }

    /// Writes a stretch of it, and tells how loud that is.
    fn write(&mut self, audio: &[f32]) -> std::io::Result<Progress> {
        let of = |frame: usize| frame * FINE / self.frames.max(1);
        let first = of(self.written);
        if audio.is_empty() { return Ok(Progress::Heard(self.turn, self.stem, first, Vec::new())); }
        let mut loud = vec![0.0f32; of(self.written + audio.len() / 2 - 1) + 1 - first];
        for (n, frame) in audio.chunks_exact(2).enumerate() {
            let v = &mut loud[of(self.written + n) - first];
            *v = v.max(frame[0].abs()).max(frame[1].abs());
        }
        if let Some(file) = &mut self.file { audio.iter().try_for_each(|v| file.write_all(&v.to_le_bytes()))?; }
        self.written += audio.len() / 2;
        Ok(Progress::Heard(self.turn, self.stem, first, loud))
    }

    fn end(self) -> Result<()> { self.file.map_or(Ok(()), |mut file| io(file.flush())) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::{io::Read, net::TcpListener, sync::atomic::Ordering, time::Duration};

    const FIRST: [Stem; 4] = [Stem::Vocals, Stem::Drums, Stem::Bass, Stem::Other];
    const ALL: [Stem; 7] = [Stem::Lead, Stem::Backing, Stem::Drums, Stem::Bass, Stem::Guitar, Stem::Piano, Stem::Other];

    /// Hands every stem a tenth of what it hears.
    struct Tenths(&'static [Stem]);
    impl Network for Tenths {
        fn stems(&self) -> &[Stem] {
            self.0
        }
        fn rest(&self) -> Stem {
            if self.0.contains(&Stem::Other) { Stem::Other } else { Stem::Backing }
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

    /// A model whose download is `sent`, said to be `claimed` bytes long. It is served once.
    fn served(file: &'static str, sent: &'static [u8], claimed: usize) -> ModelFile {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/{file}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 4096]);
            let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {claimed}\r\nConnection: close\r\n\r\n");
            let _ = stream.write_all(sent);
        });
        let sha256 = format!("{:x}", Sha256::digest(PAYLOAD)).leak();
        ModelFile { file, url: url.leak(), size: PAYLOAD.len() as u64, sha256 }
    }
    fn good(file: &'static str) -> ModelFile { served(file, PAYLOAD, PAYLOAD.len()) }
    /// The real passes, with tenths in place of the networks.
    fn passes(models: [ModelFile; 3]) -> Vec<Pass> {
        PASSES.iter().zip(models).map(|(pass, model)| Pass {
            hears: pass.hears, makes: pass.makes, models: vec![model].leak(), work: pass.work,
            open: |files, stems, threads| {
                assert_eq!((&fs::read(&files[0]).unwrap()[..], threads), (PAYLOAD, 2));
                Ok(Box::new(Tenths(stems)))
            },
        }).collect()
    }
    fn engine(dir: &tempfile::TempDir, passes: Vec<Pass>) -> Engine { Engine { root: dir.path().join("Stem separation"), passes: passes.leak(), threads: 2 } }
    fn small(dir: &tempfile::TempDir) -> Engine { engine(dir, passes([good("one"), good("two"), good("three")])) }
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
    /// How far the sum of the folder's stems is from the song, at worst.
    fn off_by(song: &Path, out: &Path, stems: &[Stem]) -> f64 {
        let song = os_engine::sample::load_shared(song).unwrap();
        let mut rest = [&song.left, &song.right].map(|side| side.iter().map(|v| f64::from(*v)).collect::<Vec<_>>());
        for stem in stems {
            let stem = load(out, *stem).unwrap();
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
    fn loudest(sample: &Sample) -> f32 { sample.left.iter().fold(0.0, |m, v| m.max(v.abs())) }

    #[test]
    fn any_parts_with_everything_else_add_up_to_the_song() {
        let dir = tempfile::tempdir().unwrap();
        let (song, engine, go) = (song(&dir), small(&dir), AtomicBool::new(false));
        for parts in [&FIRST[..], &ALL, &[Stem::Vocals, Stem::Other], &[Stem::Backing, Stem::Other], &[Stem::Guitar, Stem::Drums, Stem::Other], &[Stem::Lead, Stem::Backing]] {
            let out = engine.separate(&song, parts, true, &go, |_| {}).unwrap();
            let mut names: Vec<String> = parts.iter().map(|s| file(*s)).collect();
            names.sort();
            assert_eq!(files(out.path()), names, "only what was asked for stays");
            if parts.contains(&Stem::Other) { assert!(off_by(&song, out.path(), parts) < 1e-6, "{parts:?}"); }
        }
        assert_eq!(files(&engine.root), ["Separated", "models", "separation.lock"]);
        assert_eq!(files(&engine.root.join("models")), ["one", "three", "two"], "each is downloaded once: its server is gone");
        // A network that divides a stem hears that stem, and not the song.
        let out = engine.separate(&song, &ALL, false, &go, |_| {}).unwrap();
        let level = |stem| loudest(&load(out.path(), stem).unwrap());
        assert!((level(Stem::Drums) - 0.01).abs() < 1e-4);
        assert!((level(Stem::Lead) - 0.001).abs() < 1e-4, "a tenth of the vocals: {}", level(Stem::Lead));
        assert!((level(Stem::Guitar) - 0.007).abs() < 1e-4, "a tenth of what voices, drums and bass leave: {}", level(Stem::Guitar));
    }

    #[test]
    fn what_is_not_in_the_song_makes_no_track() {
        let dir = tempfile::tempdir().unwrap();
        let (song, engine, go) = (song(&dir), small(&dir), AtomicBool::new(false));
        let out = engine.separate(&song, &ALL, true, &go, |_| {}).unwrap();
        let mut hush = load(out.path(), Stem::Piano).unwrap();
        for v in hush.left.iter_mut().chain(&mut hush.right) { *v *= 0.1; }
        let mut piano = Writer::new(Some(out.path()), 0, Stem::Piano, &hush).unwrap();
        piano.write(&hush.left.iter().zip(&hush.right).flat_map(|(l, r)| [*l, *r]).collect::<Vec<_>>()).unwrap();
        piano.end().unwrap();
        let left = tidy(&song, out.path(), &ALL).unwrap();
        assert_eq!(left, [Stem::Lead, Stem::Backing, Stem::Drums, Stem::Bass, Stem::Guitar, Stem::Other], "the lead is forty decibels down too, but it is the singer");
        assert!(off_by(&song, out.path(), &left) < 1e-6 && !out.path().join("piano.wav").exists());
        // Without everything else there is nowhere to put it.
        let few = [Stem::Lead, Stem::Backing];
        let out = engine.separate(&song, &few, true, &go, |_| {}).unwrap();
        assert_eq!(tidy(&song, out.path(), &few).unwrap(), few);
        // A few loud moments are something, a single one is a slip.
        let tone = |from: usize, to: usize, level: f32| { let side: Vec<f32> = (0..60_000).map(|k| if (from..to).contains(&k) { level * (k as f32 * 0.3).sin() } else { 0.0 }).collect(); Sample { rate: 1000, left: side.clone(), right: side } };
        let whole = tone(0, 60_000, 0.5);
        assert!(is_there(&tone(20_000, 24_000, 0.1), &whole) && !is_there(&tone(20_000, 21_000, 0.1), &whole) && !is_there(&tone(0, 60_000, 0.01), &whole));
    }

    #[test]
    fn only_the_networks_that_are_needed_run() {
        let engine = Engine { root: PathBuf::new(), passes: &PASSES, threads: 1 };
        let plan = |parts: &[Stem]| -> Vec<(usize, Vec<Stem>)> {
            engine.plan(parts, |_, _| false).into_iter().map(|(pass, makes)| (PASSES.iter().position(|p| std::ptr::eq(p, pass)).unwrap(), makes)).collect()
        };
        assert_eq!(plan(&FIRST), [(0, vec![Stem::Drums, Stem::Bass, Stem::Vocals])]);
        assert_eq!(plan(&[Stem::Lead, Stem::Other]), [(0, vec![Stem::Vocals]), (1, vec![Stem::Lead])]);
        assert_eq!(plan(&[Stem::Piano]), [(0, vec![Stem::Other]), (2, vec![Stem::Piano])]);
        assert_eq!(plan(&ALL).iter().map(|p| p.0).collect::<Vec<_>>(), [0, 1, 2]);
        assert_eq!([0, 1, 2].map(|n| engine.key(&PASSES[n])), ["d05c269d0178", "d05c269d0178-206d04757cb5", "d05c269d0178-7ce55792e223"]);
        // The best first division changes nothing in what comes after it, and what it makes is remembered by itself.
        assert!(PASSES.iter().zip(&BEST).all(|(a, b)| (a.hears, a.makes) == (b.hears, b.makes)));
        let best = Engine { root: PathBuf::new(), passes: &BEST, threads: 1 };
        assert_eq!([0, 1].map(|n| best.key(&BEST[n])), ["da2aaa09c546-967e9642af28", "da2aaa09c546-967e9642af28-206d04757cb5"]);
        assert_eq!(road(Stem::Lead), [(0, Stem::Vocals), (1, Stem::Lead)]);
        assert_eq!(road(Stem::Guitar), [(0, Stem::Other), (2, Stem::Guitar)]);
        assert_eq!(road(Stem::Other), [(0, Stem::Other), (2, Stem::Other)]);
    }

    #[test]
    fn the_work_tells_how_far_it_is_and_what_it_finds() {
        let dir = tempfile::tempdir().unwrap();
        let (song, engine) = (song(&dir), small(&dir));
        let mut news = Vec::new();
        engine.separate(&song, &ALL, true, &AtomicBool::new(false), |p| news.push(p)).unwrap();
        let size = 3 * PAYLOAD.len() as u64;
        let bytes: Vec<_> = news.iter().filter_map(|p| match p { Progress::Downloading(done, all) => Some((*done, *all)), _ => None }).collect();
        assert!(bytes.is_sorted() && bytes.last() == Some(&(size, size)), "{bytes:?}");
        let far: Vec<f32> = news.iter().filter_map(|p| match p { Progress::Separating(v) => Some(*v), _ => None }).collect();
        assert!(far.is_sorted() && far[0] == 0.0 && *far.last().unwrap() == 1.0 && far.len() >= 4, "{far:?}");
        // Every stretch of the song is told of, for each stem that a pass makes, and at last for everything else.
        for (pass, stem) in ALL.into_iter().flat_map(road) {
            let mut wave = vec![0.0f32; FINE];
            for p in &news { if let Progress::Heard(n, s, from, levels) = p && (*n, *s) == (pass, stem) { for (v, level) in wave[*from..].iter_mut().zip(levels) { *v = level.max(*v); } } }
            assert!(wave.iter().all(|v| *v > 0.0005), "{pass} {stem:?}");
        }
        assert_eq!(Progress::Downloading(41, 99).told(), Some(("Downloading the separation model...", (41, 99))));
        assert_eq!(Progress::Separating(0.429).told(), Some(("Separating...", (42, PERCENT))));
        assert_eq!(Progress::Heard(0, Stem::Bass, 0, vec![]).told(), None);
    }

    #[test]
    fn a_bad_download_is_reported_and_leaves_nothing_wrong() {
        for (sent, claimed, left) in [
            (&b"a model of a mOdel"[..], PAYLOAD.len(), false), // damaged: the same length, another SHA-256
            (b"a model of a model and then some", 32, false),   // too long
            (b"a model", PAYLOAD.len(), true),                  // the connection breaks off: what came waits for the next try
        ] {
            let dir = tempfile::tempdir().unwrap();
            let engine = engine(&dir, passes([served("one", sent, claimed), good("two"), good("three")]));
            let result = engine.separate(&song(&dir), &[Stem::Vocals], true, &AtomicBool::new(false), |p| {
                assert!(matches!(p, Progress::Downloading(..)), "nothing is separated");
            });
            assert!(result.is_err());
            assert!(!engine.passes[0].models[0].installed(&engine.root.join("models")));
            assert_eq!(files(&engine.root.join("models")), if left { vec!["one.part"] } else { vec![] });
            assert_eq!(files(&engine.root.join("Separated")), [""; 0]);
        }
    }

    #[test]
    fn a_song_separated_before_needs_no_network() {
        let dir = tempfile::tempdir().unwrap();
        crate::song_memory::PLACE.set(Some(dir.path().join("memory")));
        let (engine, song, go) = (small(&dir), song(&dir), AtomicBool::new(false));
        let parts = [Stem::Lead, Stem::Bass, Stem::Other];
        let first = engine.separate(&song, &parts, true, &go, |_| {}).unwrap();
        fs::remove_dir_all(engine.root.join("models")).unwrap();
        let renamed = dir.path().join("renamed.wav");
        fs::rename(&song, &renamed).unwrap();
        let again = engine.separate(&renamed, &parts, false, &go, |_| {}).unwrap();
        for stem in parts { assert_eq!(fs::read(first.path().join(file(stem))).unwrap(), fs::read(again.path().join(file(stem))).unwrap()); }
        assert!(engine.separate(&renamed, &[Stem::Drums], false, &go, |_| {}).unwrap_err().contains("missing"), "that one was never made");
        crate::song_memory::PLACE.set(None);
    }

    #[test]
    fn a_part_is_not_looked_for_again_in_itself() {
        let dir = tempfile::tempdir().unwrap();
        let (engine, song, go) = (small(&dir), song(&dir), AtomicBool::new(false));
        let first = engine.separate(&song, &[Stem::Vocals, Stem::Other], true, &go, |_| {}).unwrap();
        let voice = first.path().join("vocals.wav");
        let at_once = engine.separate(&song, &[Stem::Lead, Stem::Backing], true, &go, |_| {}).unwrap();
        // Without the first network, which it has no need of any more.
        fs::remove_file(engine.passes[0].models[0].path(&engine.root.join("models"))).unwrap();
        let apart = engine.separate(&voice, &[Stem::Lead, Stem::Backing], false, &go, |_| {}).unwrap();
        for stem in [Stem::Lead, Stem::Backing] { assert_eq!(fs::read(apart.path().join(file(stem))).unwrap(), fs::read(at_once.path().join(file(stem))).unwrap(), "{stem:?}"); }
        assert!(!apart.path().join("vocals.wav").exists() && !at_once.path().join("vocals.wav").exists());
        // A file of somebody's own may be called like that, and is a song like any other.
        let own = dir.path().join("vocals.wav");
        fs::copy(&voice, &own).unwrap();
        assert!(engine.separate(&own, &[Stem::Lead], false, &go, |_| {}).unwrap_err().contains("missing"));
    }

    #[test]
    fn a_model_damaged_on_disk_is_downloaded_again() {
        let dir = tempfile::tempdir().unwrap();
        let (engine, song, go) = (small(&dir), song(&dir), AtomicBool::new(false));
        let (models, model) = (engine.root.join("models"), &engine.passes[0].models[0]);
        fs::create_dir_all(&models).unwrap();
        fs::write(model.path(&models), b"a model of a mOdel").unwrap();
        assert!(model.installed(&models), "its length is right");
        assert!(engine.separate(&song, &[Stem::Vocals], true, &go, |_| {}).unwrap_err().contains("damaged"));
        assert!(!model.installed(&models));
        engine.separate(&song, &[Stem::Vocals], true, &go, |_| {}).unwrap();
    }

    #[test]
    fn nothing_is_downloaded_unasked() {
        let dir = tempfile::tempdir().unwrap();
        let nowhere = |file| ModelFile { file, url: "http://127.0.0.1:1/", size: 1, sha256: "" };
        let engine = engine(&dir, passes(["one", "two", "three"].map(nowhere)));
        let result = engine.separate(&song(&dir), &FIRST, false, &AtomicBool::new(false), |_| panic!("nothing runs"));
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
        let long = ModelFile { file: "long", url: url.leak(), size: 1_000_000, sha256: "" };
        let downloading = engine(&dir, passes([long, good("two"), good("three")]));
        let stop = AtomicBool::new(false);
        let result = downloading.separate(&song, &FIRST, true, &stop, |p| {
            assert!(matches!(p, Progress::Downloading(..)));
            stop.store(true, Ordering::Relaxed);
        });
        assert_eq!(result.unwrap_err(), "Cancelled");
        assert_eq!(files(&downloading.root.join("models")), [""; 0]);
        server.join().unwrap();

        let mut endless = passes([good("one"), good("two"), good("three")]);
        endless[0].open = |_, stems, _| Ok(Box::new(Endless(stems)));
        let separating = engine(&dir, endless);
        let stop = AtomicBool::new(false);
        let begun = AtomicBool::new(false);
        std::thread::scope(|scope| {
            let (begun, stop) = (&begun, &stop);
            scope.spawn(move || {
                while !begun.load(Ordering::Relaxed) { std::thread::sleep(Duration::from_millis(1)); }
                std::thread::sleep(Duration::from_millis(20));
                stop.store(true, Ordering::Relaxed);
            });
            let result = separating.separate(&song, &FIRST, true, stop, |p| if p == Progress::Separating(0.0) { begun.store(true, Ordering::Relaxed); });
            assert_eq!(result.unwrap_err(), "Cancelled");
        });
        assert_eq!(files(&separating.root.join("Separated")), [""; 0]);
        assert!(separating.passes[0].models[0].installed(&separating.root.join("models")), "the model stays for the next time");
    }

    #[test]
    fn two_jobs_never_run_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let (engine, song, go) = (small(&dir), song(&dir), AtomicBool::new(false));
        engine.separate(&song, &FIRST, true, &go, |p| {
            if p == Progress::Separating(0.0) {
                let second = engine.separate(&song, &FIRST, false, &go, |_| {});
                assert_eq!(second.unwrap_err(), "Stem separation is already running");
            }
        })
        .unwrap();
    }

    #[test]
    fn one_thing_is_known_and_a_mixture_is_not() {
        /// Says that so much of what it hears is a voice, and so much a guitar.
        struct Says(f32, f32);
        impl Network for Says {
            fn stems(&self) -> &[Stem] { &[Stem::Vocals, Stem::Guitar, Stem::Other] }
            fn run(&mut self, mix: &[f32], answer: &mut [f32], _: &AtomicBool) -> std::result::Result<(), os_stems::Error> {
                for (out, share) in answer.chunks_exact_mut(mix.len()).zip([self.0, self.1, 0.0]) { out.iter_mut().zip(mix).for_each(|(o, m)| *o = m * share); }
                Ok(())
            }
        }
        let side: Vec<f32> = (0..44_100).map(|n| (n as f32 * 0.06).sin() * 0.2).collect();
        let sound = Sample { rate: 44_100, left: side.clone(), right: side };
        let go = AtomicBool::new(false);
        for (voice, guitar, role) in [(0.95, 0.02, "vocals"), (0.1, 0.9, "guitar"), (0.5, 0.45, ""), (0.2, 0.1, "")] {
            assert_eq!(what(&sound, &mut Says(voice, guitar), &go).unwrap(), role, "{voice} {guitar}");
        }
    }

    #[test]
    fn the_models_are_pinned() {
        for (model, megabytes) in BEST.iter().chain(&PASSES[..1]).flat_map(|p| p.models).zip([1613, 162, 204, 136, 166]) {
            assert!(model.url.starts_with("https://huggingface.co/") && model.url.ends_with(model.file));
            assert!(!model.url.contains("/main/"), "a revision, not a branch");
            assert_eq!(model.sha256.len(), 64);
            assert_eq!(super::megabytes(model.size), megabytes);
        }
    }

    /// The real networks on a real song. `AQUILA_STEMS_ROOT` is a scratch folder for the models, which are downloaded
    /// (507 MB, or 2.1 GB with `AQUILA_STEMS_BEST`) if they are not there, and for the stems; `AQUILA_STEMS_SONG` is an audio file.
    #[test]
    #[ignore = "downloads the models"]
    fn a_real_song_comes_apart() {
        let root = PathBuf::from(std::env::var_os("AQUILA_STEMS_ROOT").expect("AQUILA_STEMS_ROOT"));
        let song = PathBuf::from(std::env::var_os("AQUILA_STEMS_SONG").expect("AQUILA_STEMS_SONG"));
        let engine = Engine { root, passes: super::passes(std::env::var_os("AQUILA_STEMS_BEST").is_some()), threads: 6 };
        let start = std::time::Instant::now();
        let out = engine.separate(&song, &ALL, true, &AtomicBool::new(false), |p| if let Progress::Separating(v) = p { println!("{:3.0} % after {:.1} s", v * 100.0, start.elapsed().as_secs_f32()); }).unwrap().keep();
        let worst = off_by(&song, &out, &ALL);
        println!("off by {worst:.1e}, in {}", out.display());
        assert!(worst < 1e-6);
    }
}
