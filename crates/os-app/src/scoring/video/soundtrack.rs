// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Extract the trimmed audio of a reference video without writing the source movie.

use super::{App, State, Video, data, pl};
use os_engine::sample::VideoPcm;
use std::{
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

pub(crate) const VISIBILITY: &str = "visible_video-extract-soundtrack";

struct Job {
    arrangement: usize,
    clip: Video,
    canceled: Arc<AtomicBool>,
    result: mpsc::Receiver<Result<tempfile::NamedTempFile, String>>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.canceled.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub(in crate::scoring) struct Task(Option<Job>);

impl Task {
    pub(in crate::scoring) fn running(&self) -> bool {
        self.0.is_some()
    }
}

pub(in crate::scoring) fn start(app: &mut App, index: usize) -> Option<String> {
    if app.state.playlist.scoring.video.soundtrack.running() {
        return Some("Wait for the current soundtrack extraction or cancel it first.".into());
    }
    let clip = data(&app.state).videos.get(index)?.clone();
    if super::tool().is_err() {
        super::setup::offer(app, None);
        return None;
    }
    let arrangement = app.state.project.arrangement_index();
    let folder = crate::pattern_render::folder(&app.state);
    let (sender, result) = mpsc::sync_channel(1);
    let source = clip.clone();
    let canceled = Arc::new(AtomicBool::new(false));
    let worker_stop = canceled.clone();
    std::thread::spawn(move || {
        let output = (|| {
            let bytes = requested_bytes(source.duration)?;
            std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
            let pcm = super::audio_with_cancel(
                Path::new(&source.path),
                source.source_in,
                source.duration,
                Some((&worker_stop, &folder)),
            )?;
            if worker_stop.load(Ordering::Relaxed) {
                return Err("Soundtrack extraction canceled.".to_string());
            }
            let mut wav =
                tempfile::NamedTempFile::new_in(&folder).map_err(|error| error.to_string())?;
            write_wav(wav.as_file_mut(), &pcm.0, bytes, &worker_stop)
                .map_err(|error| error.to_string())?;
            Ok(wav)
        })();
        let _ = sender.send(output);
    });
    app.state.playlist.scoring.video.soundtrack.0 = Some(Job {
        arrangement,
        clip,
        canceled,
        result,
    });
    app.invalidate();
    Some("Extracting video soundtrack...".into())
}

pub(in crate::scoring) fn cancel(app: &mut App) -> Option<String> {
    app.state.playlist.scoring.video.soundtrack.0.take()?;
    app.invalidate();
    Some("Soundtrack extraction canceled.".into())
}

fn requested_bytes(seconds: f64) -> Result<u32, String> {
    if !seconds.is_finite() || !(0.001..=86_400.0).contains(&seconds) {
        return Err("Choose a video clip with a valid soundtrack range.".into());
    }
    let frames = (seconds * f64::from(VideoPcm::RATE)).ceil() as u64;
    let bytes = frames * VideoPcm::FRAME_BYTES as u64;
    if bytes > u64::from(u32::MAX - 36) {
        return Err(
            "This soundtrack is too long for a WAV. Try extracting shorter video clips.".into(),
        );
    }
    Ok(bytes as u32)
}

fn write_wav(out: &mut impl Write, pcm: &[u8], bytes: u32, cancel: &AtomicBool) -> io::Result<()> {
    let rate = VideoPcm::RATE;
    let align = VideoPcm::FRAME_BYTES as u16;
    out.write_all(b"RIFF")?;
    out.write_all(&(36 + bytes).to_le_bytes())?;
    out.write_all(b"WAVEfmt ")?;
    out.write_all(&16u32.to_le_bytes())?;
    out.write_all(&1u16.to_le_bytes())?;
    out.write_all(&2u16.to_le_bytes())?;
    out.write_all(&rate.to_le_bytes())?;
    out.write_all(&(rate * u32::from(align)).to_le_bytes())?;
    out.write_all(&align.to_le_bytes())?;
    out.write_all(&16u16.to_le_bytes())?;
    out.write_all(b"data")?;
    out.write_all(&bytes.to_le_bytes())?;
    let covered = pcm.len().min(bytes as usize);
    for data in pcm[..covered].chunks(64 * 1024) {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::Error::other("Soundtrack extraction canceled."));
        }
        out.write_all(data)?;
    }
    // Audio that ends before the picture still occupies the complete trimmed clip.
    let silence = [0; 8192];
    let mut remaining = bytes as usize - covered;
    while remaining > 0 {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::Error::other("Soundtrack extraction canceled."));
        }
        let size = remaining.min(silence.len());
        out.write_all(&silence[..size])?;
        remaining -= size;
    }
    out.flush()
}

pub(in crate::scoring) fn poll(app: &mut App) {
    let s = &mut app.state;
    let task = &mut s.playlist.scoring.video.soundtrack.0;
    let result = task.as_ref().and_then(|job| match job.result.try_recv() {
        Ok(result) => Some(result),
        Err(mpsc::TryRecvError::Disconnected) => Some(Err("Soundtrack extraction stopped.".into())),
        Err(mpsc::TryRecvError::Empty) => None,
    });
    let Some(result) = result else { return };
    let Some(job) = task.take() else { return };
    s.message = Some(match result.and_then(|wav| {
        if s.project.arrangement_index() != job.arrangement || !data(s).videos.contains(&job.clip) {
            return Err("The reference clip changed during soundtrack extraction. Try again on the current clip.".into());
        }
        place(s, &job.clip, wav)
    }) {
        Ok(()) => "Added the extracted soundtrack to the Playlist.".into(),
        Err(error) => error,
    });
    app.invalidate();
}

fn place(s: &mut State, clip: &Video, wav: tempfile::NamedTempFile) -> Result<(), String> {
    let map = s.project.tempo_map(s.tempo);
    let tick = map.tick(clip.start).round() as u32;
    let end = (map.tick(clip.end()).round() as u32).max(tick.saturating_add(1));
    let length = end
        .checked_sub(tick)
        .filter(|length| *length > 0)
        .ok_or("The soundtrack is beyond the Playlist time limit.")?;
    let blocked = (0..pl::TRACKS)
        .filter(|&row| {
            pl::track_info(s, row).is_some_and(|track| track.folder || track.comp.is_some())
                || crate::comping::parent(s, row).is_some()
                || crate::playlist_links::instrument(s, row).is_some()
                || s.playlist.automation_views.contains_key(&row)
                || s.mixer.recording.live.iter().any(|take| take.row == row)
        })
        .collect::<Vec<_>>();
    let track = pl::audio_drop_track(s, 0, tick, length, &blocked)
        .ok_or("No available Playlist lane for this soundtrack.")?;
    let directory = wav
        .path()
        .parent()
        .ok_or("Could not find the soundtrack output folder.")?;
    let name = Path::new(&clip.path)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("Reference video");
    let stem = crate::pattern_render::file_stem(directory, &format!("{name} - Soundtrack"));
    let path: PathBuf = directory.join(format!("{stem}.wav"));
    let text = path
        .to_str()
        .ok_or("The soundtrack path cannot be saved as text.")?;
    wav.persist_noclobber(&path)
        .map_err(|error| format!("Could not save the extracted soundtrack: {}", error.error))?;
    let Some(index) = pl::add_audio_clip_as(s, text, track, tick, "Extract video soundtrack")
    else {
        let _ = std::fs::remove_file(&path);
        return Err("Could not place the extracted soundtrack on the Playlist.".into());
    };
    let audio = &mut pl::arr_mut(s).clips[index];
    audio.length = length;
    audio.window = Some((0.0, clip.duration * 1000.0));
    audio.set_gain(10.0_f32.powf(f32::from(clip.audio_db) / 20.0));
    Ok(())
}

#[cfg(test)]
#[test]
fn extracted_video_soundtrack_keeps_trimmed_duration_placement_and_undo() {
    let mut app = App::new(None);
    *app.state.project = crate::app::test_project();
    app.state.tempo = 120.0;
    app.state.project.tempo = Some(120.0);
    let dir = tempfile::tempdir().unwrap();
    let mut wav = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
    let size = requested_bytes(0.5).unwrap();
    write_wav(
        wav.as_file_mut(),
        &[0, 64, 0, 192],
        size,
        &AtomicBool::new(false),
    )
    .unwrap();
    let video = Video {
        path: "test-reference.mp4".into(),
        start: 2.0,
        source_in: 3.0,
        duration: 0.5,
        fps: 24.0,
        source_duration: Some(5.0),
        audio: false,
        audio_db: -6,
    };
    pl::arr_mut(&mut app.state)
        .timeline
        .videos
        .push(video.clone());
    place(&mut app.state, &video, wav).unwrap();
    let clip = &pl::clips(&app.state)[0];
    assert_eq!(
        (clip.position, clip.length, clip.window),
        (384, 96, Some((0.0, 500.0)))
    );
    assert!((clip.gain() - 0.501187).abs() < 0.00001);
    let audio = app
        .state
        .project
        .channels
        .last()
        .unwrap()
        .sample_path
        .clone()
        .unwrap();
    let written = std::fs::read(&audio).unwrap();
    assert_eq!(&written[44..48], &[0, 64, 0, 192]);
    assert_eq!(written.len(), 44 + size as usize);
    assert_eq!(
        crate::history::undo(&mut app.state).as_deref(),
        Some("Extract video soundtrack")
    );
    assert!(pl::clips(&app.state).is_empty());
    assert_eq!(data(&app.state).videos, [video]);
    assert_eq!(
        crate::history::redo(&mut app.state).as_deref(),
        Some("Extract video soundtrack")
    );
    assert_eq!(pl::clips(&app.state).len(), 1);
    assert!(Path::new(&audio).is_file());
}

#[cfg(test)]
#[test]
fn video_soundtrack_command_extracts_the_source_window_with_ffmpeg() {
    let Ok(tool) = super::tool() else { return };
    let dir = tempfile::tempdir().unwrap();
    let movie = dir.path().join("tone.mov");
    let output = super::bounded_output(
        std::process::Command::new(tool)
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=black:s=32x32:r=24:d=1",
                "-f",
                "lavfi",
                "-i",
                r"aevalsrc=0.25*sin(2*PI*440*t)*gte(t\,0.5):s=48000:d=1",
                "-c:v",
                "mpeg4",
                "-c:a",
                "pcm_s16le",
            ])
            .arg(&movie),
        std::time::Duration::from_secs(30),
        0,
    )
    .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let mut app = App::new(None);
    *app.state.project = crate::app::test_project();
    app.state.tempo = 120.0;
    app.state.project.tempo = Some(120.0);
    app.state.project.data_folder = Some(os_model::DataFolder {
        choice: os_model::DataFolder::SPECIFIED,
        folder: crate::data_folder::folder_text(dir.path()),
    });
    let clip = Video {
        path: movie.to_str().unwrap().into(),
        start: 2.0,
        source_in: 0.5,
        duration: 0.25,
        fps: 24.0,
        source_duration: Some(1.0),
        audio: false,
        audio_db: 0,
    };
    pl::arr_mut(&mut app.state)
        .timeline
        .videos
        .push(clip.clone());
    assert!(super::super::run(&mut app, super::super::Command::ExtractSoundtrack(0)).is_some());
    let stop = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while app.state.playlist.scoring.video.soundtrack.running() {
        assert!(std::time::Instant::now() < stop);
        std::thread::sleep(std::time::Duration::from_millis(5));
        poll(&mut app);
    }
    assert_eq!(pl::clips(&app.state).len(), 1, "{:?}", app.state.message);
    let extracted = &pl::clips(&app.state)[0];
    assert_eq!(
        (extracted.position, extracted.length, extracted.window),
        (384, 48, Some((0.0, 250.0)))
    );
    let path = app
        .state
        .project
        .channels
        .last()
        .unwrap()
        .sample_path
        .as_ref()
        .unwrap();
    let wave = os_engine::sample::load(Path::new(path)).unwrap();
    assert_eq!(wave.frames(), 12_000);
    assert!(wave.left[..1000].iter().any(|sample| sample.abs() > 0.01));
    assert_eq!(data(&app.state).videos, [clip]);
}
