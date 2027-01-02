// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! One background analysis job per Playlist, with a bounded, deduplicated request queue.
use super::*;
use std::{
    collections::{HashSet, HashMap},
    sync::{Arc, mpsc},
};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Kind {
    Peaks,
    Tones,
    Fine,
}
enum Data {
    Peaks(Wave),
    Tones(os_dsp::tone::Tones),
    Fine(Arc<os_engine::Sample>),
}
type Request = (String, Kind);
struct Done {
    path: String,
    kind: Kind,
    stable: bool,
    data: Option<Data>,
}

struct Worker {
    tx: mpsc::Sender<Request>,
    rx: mpsc::Receiver<Done>,
    _lifetime: Arc<()>,
}
impl Worker {
    fn start() -> Self {
        let (tx, requests) = mpsc::channel::<Request>();
        let (results, rx) = mpsc::channel();
        let lifetime = Arc::new(());
        let alive = Arc::downgrade(&lifetime);
        std::thread::spawn(move || {
            while let Ok((path, kind)) = requests.recv() {
                if alive.strong_count() == 0 { break; }
                let resolved = crate::plugins::resolve_sample(&path);
                let file = std::path::Path::new(&resolved);
                let stamp = || std::fs::metadata(file).ok().map(|m| (m.len(), m.modified().ok()));
                let before = stamp();
                let data = analyse(file, kind, &alive);
                let stable = before == stamp();
                if results.send(Done { path, kind, stable, data }).is_err() { break; }
                crate::wake_ui();
            }
        });
        Self { tx, rx, _lifetime: lifetime }
    }
}

fn long_pcm(file: &std::path::Path) -> Option<lemon_sampler::stream::Layout> {
    lemon_sampler::stream::Layout::of(file)
        .filter(|l| l.rate > 0 && l.frames / l.rate as usize >= 5)
}

/// Identical peak bins for Playlist painting and unprocessed file drags.
/// Short files, compressed audio and already decoded samples use the shared loader.
pub(crate) fn overview(file: &std::path::Path, mut keep_running: impl FnMut() -> bool) -> Option<Wave> {
    // Don't retain the full recording just to draw its overview. The partial
    // bin carries across disk reads, even with unusual channel counts.
    if !os_engine::sample::held(file) && let Some(l) = long_pcm(file) {
        let per = 64;
        let mut peaks = Vec::with_capacity(l.frames.div_ceil(per));
        let mut source_peak = 0.0_f32;
        let mut count = 0;
        let mut bin = (f32::MAX, f32::MIN);
        let ok = l.scan(file, |left, right| {
            for (&a, &b) in left.iter().zip(right) {
                source_peak = source_peak.max(a.abs()).max(b.abs());
                let mono = (a + b) * 0.5;
                bin = (bin.0.min(mono), bin.1.max(mono));
                count += 1;
                if count == per {
                    peaks.push(bin);
                    count = 0;
                    bin = (f32::MAX, f32::MIN);
                }
            }
            keep_running()
        });
        if !ok { return None; }
        if count > 0 { peaks.push(bin); }
        return Some(Wave::with_peaks(l.rate, l.frames, per, source_peak, peaks));
    }
    if !keep_running() { return None; }
    let sample = os_engine::sample::load_shared(file).ok()?;
    Some(Wave::from_sample(&sample))
}

fn analyse(file: &std::path::Path, kind: Kind, alive: &std::sync::Weak<()>) -> Option<Data> {
    if kind == Kind::Peaks {
        return overview(file, || alive.strong_count() > 0).map(Data::Peaks);
    }
    let sample = os_engine::sample::load_shared(file).ok()?;
    Some(match kind {
        Kind::Peaks => unreachable!(),
        Kind::Tones => Data::Tones(os_dsp::tone::Tones::analyse_stereo(
            &sample.left, &sample.right, sample.rate,
        )),
        Kind::Fine => Data::Fine(sample),
    })
}

#[derive(Default)]
pub(super) struct Jobs {
    worker: Option<Worker>,
    pending: HashSet<Request>,
    durations: HashMap<String, f64>,
    failed_fine: HashSet<String>,
}
impl Jobs {
    pub(super) fn request(&mut self, path: &str, kind: Kind) {
        if self.pending.len() >= 64 || (kind == Kind::Fine && self.failed_fine.contains(path))
            || self.pending.iter().any(|(p, k)| p == path && *k == kind) {
            return;
        }
        let request = (path.to_owned(), kind);
        let w = self.worker.get_or_insert_with(Worker::start);
        if w.tx.send(request.clone()).is_ok() { self.pending.insert(request); }
    }
}
impl PlaylistState {
    /// Long PCM clips can be placed at their exact duration before any
    /// waveform exists. The existing decoder validates other formats.
    pub fn audio_duration(&self, path: &str) -> Option<f64> {
        if let Some(w) = self.waves.borrow().get(path) {
            return w.as_ref().map(|w| w.secs());
        }
        if self.wave_wait { return None; }
        if let Some(&secs) = self.wave_jobs.borrow().durations.get(path) { return Some(secs); }
        let resolved = crate::plugins::resolve_sample(path);
        if let Some(l) = long_pcm(std::path::Path::new(&resolved)) {
            let secs = l.frames as f64 / f64::from(l.rate);
            let mut jobs = self.wave_jobs.borrow_mut();
            jobs.request(path, Kind::Peaks);
            if jobs.pending.iter().any(|(p,k)| p == path && *k == Kind::Peaks) {
                jobs.durations.insert(path.to_owned(), secs);
            }
            return Some(secs);
        }
        self.wave(path).map(|w| w.secs())
    }
    pub fn request_wave(&self, path: &str) -> Option<Rc<Wave>> {
        if let Some(w) = self.waves.borrow().get(path) {
            return w.clone();
        }
        if !self.wave_wait {
            self.wave_jobs.borrow_mut().request(path, Kind::Peaks);
        }
        None
    }
    pub fn request_fine(&self, path: &str) {
        self.wave_jobs.borrow_mut().request(path, Kind::Fine);
    }
    pub fn poll_waves(&self) -> bool {
        let mut jobs = self.wave_jobs.borrow_mut();
        let mut changed = false;
        while let Some(worker) = &jobs.worker {
            let job = match worker.rx.try_recv() {
                Ok(job) => job,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    *jobs = Jobs::default();
                    return true;
                }
            };
            changed = true;
            jobs.pending.remove(&(job.path.clone(), job.kind));
            if job.kind == Kind::Peaks { jobs.durations.remove(&job.path); }
            if !job.stable { continue; }
            let data = job.data;
            match data {
                Some(Data::Peaks(w)) => {
                    self.waves.borrow_mut().insert(job.path, Some(Rc::new(w)));
                }
                Some(Data::Tones(t)) => {
                    self.tones.borrow_mut().insert(job.path, Some(Rc::new(t)));
                }
                Some(Data::Fine(s)) => {
                    if wave_detail() > 0 && let Some(Some(w)) = self.waves.borrow().get(&job.path) {
                        *w.fine.borrow_mut() = Some(s);
                    }
                }
                None => match job.kind {
                    Kind::Peaks => {
                        self.waves.borrow_mut().insert(job.path, None);
                    }
                    Kind::Tones => {
                        self.tones.borrow_mut().insert(job.path, None);
                    }
                    Kind::Fine => {
                        jobs.failed_fine.insert(job.path);
                    }
                },
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overview_preserves_short_transients_and_unaligned_edges() {
        let mut peaks = vec![(0.0, 0.0); 8193];
        peaks[1] = (0.0, 1.0);
        peaks[820] = (-0.75, 0.0);
        peaks[8192] = (-0.25, 0.25);
        let wave = Wave::with_peaks(48000, 8193 * 64, 64, 1.0, peaks);
        assert_eq!(wave.peak_range(0,128), (0.0,1.0));
        for start in [0,1,2,7,8,31,819,820,821,8189] {
            for end in (start+1..=8193).step_by(53).chain([8193]) {
                assert_eq!(wave.peak_range(start,end),
                    Wave::reduce(&wave.peaks[start..end], (f32::MAX,f32::MIN)));
            }
        }
    }

    #[test]
    fn long_pcm_drop_queues_overview_without_retaining_a_decode() {
        let path = std::env::temp_dir().join(format!("long-drop-{}.wav", std::process::id()));
        let mut sample = os_engine::Sample {
            rate: 24000, left: vec![0.25; 240013], right: vec![0.5; 240013],
        };
        sample.left[65] = -1.;
        sample.right[16383] = -0.75;
        sample.left[16384] = 0.875;
        sample.right[240012] = -0.375;
        crate::vocal::incremental::write_audio(&path, &sample).unwrap();
        let playlist = PlaylistState::default();
        let name = path.to_str().unwrap();
        let mut chunks = 0;
        assert!(overview(&path, || { chunks += 1; chunks < 2 }).is_none());
        assert_eq!(chunks, 2, "cancellation is checked between reads");
        assert_eq!(playlist.audio_duration(name), Some(240013. / 24000.));
        assert!(playlist.waves.borrow().is_empty());
        assert_eq!(playlist.audio_duration(name), Some(240013. / 24000.));
        assert_eq!(playlist.wave_jobs.borrow().pending.len(), 1);
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !playlist.poll_waves() {
            assert!(std::time::Instant::now() < until);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let wave = playlist.request_wave(name).unwrap();
        assert_eq!(wave.peaks, Wave::from_sample(&sample).peaks);
        assert_eq!(wave.source_peak, 1.);
        assert!(!os_engine::sample::held(&path));
        let layout = long_pcm(&path).unwrap();
        std::fs::OpenOptions::new().write(true).open(&path).unwrap().set_len(64).unwrap();
        assert!(!layout.scan(&path, |_, _| true), "truncated audio is not silence");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn drawing_queues_analysis_and_publishes_matching_peaks() {
        let path = std::env::temp_dir().join(format!("playlist-worker-{}.wav", std::process::id()));
        let sample = os_engine::Sample {
            rate: 24000,
            left: vec![0.25; 48000],
            right: vec![0.5; 48000],
        };
        crate::vocal::incremental::write_audio(&path, &sample).unwrap();
        let playlist = PlaylistState::default();
        let path_text = path.to_str().unwrap();
        assert!(playlist.request_wave(path_text).is_none());
        for _ in 0..100 {
            assert!(playlist.request_wave(path_text).is_none());
        }
        assert_eq!(playlist.wave_jobs.borrow().pending.len(), 1);
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !playlist.poll_waves() {
            assert!(std::time::Instant::now() < until);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let wave = playlist.request_wave(path_text).unwrap();
        assert_eq!(wave.peaks, vec![(0.375, 0.375); sample.frames().div_ceil(wave.per)]);
        assert_eq!(wave.source_peak, 0.5);
        assert_eq!(wave.frames, sample.frames());
        let _ = std::fs::remove_file(path);
    }
}
