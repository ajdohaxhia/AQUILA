// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use crate::app::App;
use os_engine::{
    Sample,
    live_pads::{BACKING, Command, STATE_DONE, STATE_PENDING, STATE_PLAYING},
};
use os_live::{Song, TriggerMode};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
        mpsc,
    },
    thread,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PadAct {
    Assign,
    Mode,
    Output,
    Play(usize),
    Release(usize),
    StopAll,
    Add,
    /// A backing track for the song that is played.
    Backing,
    Start,
    Stop,
}

enum Request {
    Assign(usize),
    Append,
    Song(usize),
    /// The backing of a song, to be there when it is asked for.
    Ready,
}
struct Decode(Request, PathBuf, mpsc::Receiver<Result<Arc<Sample>, String>>);
#[derive(Default)]
pub struct Pads {
    clips: [Option<Arc<Sample>>; BACKING],
    loading: Option<Decode>,
    held: Option<usize>,
    status: [Arc<AtomicU8>; BACKING + 1],
    title: Option<String>,
    ready: Option<(PathBuf, Arc<Sample>)>,
}
impl Pads {
    pub fn busy(&self) -> bool {
        self.loading.is_some() || self.title.is_some()
    }
}

fn request(app: &mut App, what: Request, path: PathBuf) {
    if app.pads.loading.is_some() {
        app.state.live.message = "Wait for the current audio file to load.".into();
        return;
    }
    let (tx, rx) = mpsc::channel();
    let source = path.clone();
    match thread::Builder::new().spawn(move || {
        let result = decode(&source);
        let _ = tx.send(result);
    }) {
        Ok(_) => {
            app.pads.loading = Some(Decode(what, path, rx));
            app.state.live.message = "Loading audio…".into();
        }
        Err(e) => app.state.live.message = e.to_string(),
    }
}

fn decode(path: &std::path::Path) -> Result<Arc<Sample>, String> {
    let file = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if !file.is_file() || file.len() > 256 * 1024 * 1024 {
        return Err("Choose a WAV under 256 MiB.".into());
    }
    let sample = os_engine::sample::load_shared(path).map_err(|e| e.to_string())?;
    if sample.rate == 0 || sample.frames() == 0 || sample.frames() != sample.right.len() {
        return Err("Invalid audio".into());
    }
    Ok(sample)
}

pub fn load(app: &mut App, slot: Option<usize>, path: PathBuf) {
    if slot == Some(BACKING) {
        let live = &mut app.state.live;
        let Some(song) = live.setlist.songs.get_mut(live.current) else { return };
        song.backing_track = Some(path.to_string_lossy().into_owned());
        return request(app, Request::Ready, path);
    }
    if slot.is_some_and(|i| i >= BACKING) {
        return;
    }
    request(app, slot.map_or(Request::Append, Request::Assign), path);
}

pub fn invalidate_setlist(app: &mut App) {
    if matches!(app.pads.loading, Some(Decode(Request::Song(_) | Request::Append, _, _))) {
        app.pads.loading = None
    }
}

/// The backing of a song is read ahead, so that it begins at once when it is asked for. Nothing is heard of it until then.
pub(crate) fn prepare(app: &mut App, index: usize) {
    let Some(file) = app.state.live.setlist.songs.get(index).and_then(|s| s.backing_track.as_ref()).map(PathBuf::from) else { return };
    if app.pads.loading.is_none() && app.pads.ready.as_ref().is_none_or(|r| r.0 != file) { request(app, Request::Ready, file); }
}

/// Starts the backing of a song.
pub fn song(app: &mut App, index: usize) {
    let Some(path) = app.state.live.setlist.songs.get(index).and_then(|s| s.backing_track.as_ref()) else {
        app.state.live.message = "No backing file for this song".into();
        return;
    };
    let file = PathBuf::from(path);
    if crate::journey::on() { crate::story::live_song(index); }
    if let Some(sample) = app.pads.ready.as_ref().filter(|r| r.0 == file).map(|r| r.1.clone()) {
        if let Err(e) = finish(app, Request::Song(index), file, sample) { app.state.live.message = e; }
        return;
    }
    request(app, Request::Song(index), file);
}

fn trigger(app: &mut App, slot: usize, sample: Arc<Sample>, output: usize, mode: TriggerMode) -> Result<(), String> {
    let active = Arc::new(AtomicU8::new(STATE_PENDING));
    app.pads.status[slot] = active.clone();
    app.transport.live_pad(Command::Play {
        slot,
        sample,
        output,
        active,
        looping: mode == TriggerMode::Loop,
        toggle: matches!(mode, TriggerMode::Toggle | TriggerMode::Loop),
    })
}

fn finish(app: &mut App, what: Request, path: PathBuf, sample: Arc<Sample>) -> Result<(), String> {
    let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let file = path.to_str().ok_or("Invalid audio path")?.to_owned();
    match what {
        Request::Assign(i) => {
            let pad = &mut app.state.live.soundboard.banks[0][i];
            pad.file = Some(file);
            pad.name = name;
            app.pads.clips[i] = Some(sample);
        }
        Request::Append => {
            let set = &mut app.state.live.setlist;
            set.songs.push(Song {
                title: name,
                duration_secs: sample.frames() as f64 / sample.rate as f64,
                backing_track: Some(file),
                ..Default::default()
            });
        }
        Request::Ready => app.pads.ready = Some((path, sample)),
        Request::Song(i) => {
            let r = &app.state.live;
            if r.setlist.songs.get(i).and_then(|s| s.backing_track.as_deref()) != Some(file.as_str()) {
                return Err("Setlist changed".into());
            }
            trigger(app, BACKING, sample, 0, TriggerMode::OneShot)?;
            app.pads.title = Some(name);
            if app.state.live.current != i { (app.state.live.current, app.state.live.sound, app.state.live.lyric_line) = (i, 0, 0); }
        }
    }
    Ok(())
}

pub fn tick(app: &mut App) {
    let ready = app.pads.loading.as_ref().and_then(|job| match job.2.try_recv() {
        Ok(v) => Some(v),
        Err(mpsc::TryRecvError::Disconnected) => Some(Err("Audio loading failed".into())),
        Err(mpsc::TryRecvError::Empty) => None,
    });
    if let Some(result) = ready
        && let Some(Decode(what, path, _)) = app.pads.loading.take()
    {
        app.state.live.message = result.and_then(|sample| finish(app, what, path, sample)).err().unwrap_or_default();
        app.invalidate();
    }
    let lit = (0..BACKING).filter(|k| app.pads.status[*k].load(Ordering::Acquire) == STATE_PLAYING).fold(0u32, |v, k| v | 1 << k);
    if app.state.live.lit != lit { app.state.live.lit = lit; app.invalidate(); }
    // A transport request is not evidence of playback. Only the engine moves this state.
    // Retain the previous title while the command is still pending in the transport queue.
    let flag = &app.pads.status[BACKING];
    let state = flag.load(Ordering::Acquire);
    if state == STATE_PENDING && Arc::strong_count(flag) > 1 {
        return;
    }
    if state == STATE_DONE && Arc::strong_count(flag) > 1 {
        let _ = app.transport.live_pad(Command::Reap);
    }
    let now = app.pads.title.as_ref().filter(|_| state == STATE_PLAYING).cloned();
    if app.state.live.backing != now {
        app.state.live.backing = now;
        if app.state.live.backing.is_none() {
            app.pads.title = None;
        }
        app.invalidate();
    }
}

pub fn release(app: &mut App) {
    if let Some(i) = app.pads.held.take() {
        act(app, PadAct::Release(i));
    }
}

fn run(app: &mut App, a: PadAct) -> Result<(), String> {
    let i = app.state.live.pad.min(BACKING - 1);
    let inserts = crate::mixer::inserts(&app.state) as usize;
    let r = &mut app.state.live;
    if matches!(a, PadAct::Play(_) | PadAct::Mode | PadAct::Output) {
        r.message.clear();
    }
    match a {
        PadAct::Assign | PadAct::Add | PadAct::Backing => {
            use crate::filedlg::{FileDlg, Mode};
            let slot = match a { PadAct::Assign => Some(i), PadAct::Backing => Some(BACKING), _ => None };
            let dlg = FileDlg::new(Mode::Open, "Choose audio", "live", crate::dialog::Then::LiveFile(slot))
                .filter("WAV audio", &["wav"]);
            app.file_dialog(dlg);
        }
        PadAct::Mode => {
            let pad = &mut r.soundboard.banks[0][i];
            pad.mode = match pad.mode {
                TriggerMode::OneShot => TriggerMode::Hold,
                TriggerMode::Hold => TriggerMode::Toggle,
                TriggerMode::Toggle => TriggerMode::Loop,
                TriggerMode::Loop => TriggerMode::OneShot,
            };
            if app.pads.held == Some(i) { app.pads.held = None; }
            app.transport.live_pad(Command::Stop(i))?;
        }
        PadAct::Output => {
            let pad = &mut r.soundboard.banks[0][i];
            let next = pad.output.parse::<usize>().unwrap_or(0) + 1;
            pad.output = if next > inserts { "Main".into() } else { next.to_string() };
        }
        PadAct::Play(j) if j < BACKING => {
            r.pad = j;
            let pad = &r.soundboard.banks[0][j];
            let Some(sample) = app.pads.clips[j].clone() else { return Err("Choose a file for this pad".into()) };
            let output = pad.output.parse::<usize>().unwrap_or(0);
            if output > inserts {
                return Err("Choose an available mixer insert".into());
            }
            let mode = pad.mode.clone();
            if mode == TriggerMode::Hold
                && let Some(previous) = app.pads.held.replace(j)
                && previous != j
            {
                app.transport.live_pad(Command::Stop(previous))?;
            }
            trigger(app, j, sample, output, mode)?;
        }
        PadAct::Release(j) if j < BACKING => {
            if r.soundboard.banks[0][j].mode == TriggerMode::Hold {
                app.transport.live_pad(Command::Stop(j))?
            }
        }
        PadAct::Start => {
            let index = r.current;
            song(app, index)
        }
        PadAct::Stop | PadAct::StopAll => {
            invalidate_setlist(app);
            app.transport.live_pad(if a == PadAct::Stop { Command::Stop(BACKING) } else { Command::StopAll })?;
        }
        _ => return Err("Unknown pad".into()),
    }
    Ok(())
}

pub fn act(app: &mut App, a: PadAct) {
    if let Err(e) = run(app, a) {
        app.state.live.message = e
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pad_play_modes_render_and_stop_on_the_real_mixer() {
        let mut project = crate::app::test_project();
        project.channels.clear();
        let mut samples = os_engine::SampleLibrary::default();
        let mut e = os_engine::Engine::new(&project, &mut samples, 48_000, os_engine::PlayMode::Song);
        e.clear_schedule();
        e.set_awake(true);
        let sample = Arc::new(Sample {rate:48_000,left:vec![0.3;1024],right:vec![-0.4;1024]});
        let mut block = vec![0.;4096];
        for (looping,toggle) in [(false,false),(true,true)] {
            let cmd = || Command::Play {
                slot:0, sample:sample.clone(), output:1, looping, toggle, active:Arc::default(),
            };
            e.live_pad(cmd());
            e.process(&mut block);
            assert!(block[900]>0.01 && block[901] < -0.01);
            assert_eq!(block[3900].abs()>0.01, looping);
            if looping {
                e.live_pad(cmd());
                e.process(&mut block);
                assert!(block[960..].iter().all(|v|v.abs()<1e-6));
            }
        }
        e.live_pad(Command::Play{slot:0,sample,output:1,looping:false,toggle:false,active:Arc::default()});
        e.process(&mut block[..512]);
        assert!(block[450]>0.01);
        e.live_pad(Command::Stop(0));
        e.process(&mut block);
        assert!(block[960..].iter().all(|v|v.abs()<1e-6));
    }

    /// Going to a song says nothing aloud: its backing is read, and waits for its button.
    #[test]
    fn the_backing_of_the_next_song_gets_ready_and_waits() {
        let mut app = App::new(None);
        let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let path = dir.path().join("base.wav");
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), 8000, &[0.3, -0.5, 0.2, 0.4]).unwrap();
        let songs = &mut app.state.live.setlist.songs;
        *songs = vec![Song { title: "One".into(), ..Default::default() }, Song { title: "Two".into(), backing_track: Some(path.display().to_string()), ..Default::default() }];
        crate::live::act(&mut app, crate::live::LAct::Next);
        assert_eq!(app.state.live.current, 1);
        let until = |app: &mut App| while app.pads.loading.is_some() { tick(app); thread::yield_now() };
        until(&mut app);
        assert!(app.pads.ready.as_ref().is_some_and(|r| r.0 == path) && app.pads.title.is_none(), "{}", app.state.live.message);
        // Its button finds it ready: nothing is read again.
        act(&mut app, PadAct::Start);
        assert!(app.pads.loading.is_none() && app.pads.title.as_deref() == Some("base"), "{}", app.state.live.message);
        // Another one for the same song takes its place.
        let other = dir.path().join("altra.wav");
        std::fs::copy(&path, &other).unwrap();
        load(&mut app, Some(BACKING), other.clone());
        until(&mut app);
        assert!(app.state.live.setlist.songs[1].backing_track == Some(other.display().to_string()) && app.pads.ready.as_ref().is_some_and(|r| r.0 == other));
    }

    #[test]
    fn failed_song_load_preserves_the_previous_backing() {
        let mut app = App::new(None);
        let dir = tempfile::tempdir_in(env!("CARGO_MANIFEST_DIR")).unwrap();
        let path = dir.path().join("live.wav");
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), 8000, &[0.3, -0.5, 0.2, 0.4])
            .unwrap();
        let sample = decode(&path).unwrap();
        assert_eq!(sample.left[0], 0.3);
        assert_eq!(sample.right[0], -0.5);
        finish(&mut app, Request::Append, path, sample).unwrap();
        app.state.live.setlist.songs.push(Song {
            backing_track: Some(dir.path().join("missing.wav").display().to_string()),
            ..Default::default()
        });
        app.pads.title = Some("live".into());
        app.pads.status[BACKING].store(STATE_PLAYING, Ordering::Release);
        song(&mut app, 1);
        while app.pads.loading.is_some() {
            tick(&mut app);
            thread::yield_now()
        }
        assert_eq!(app.state.live.current, 0);
        assert_eq!(app.state.live.backing.as_deref(), Some("live"));
        assert_eq!(app.pads.status[BACKING].load(Ordering::Acquire), STATE_PLAYING);
    }
}
