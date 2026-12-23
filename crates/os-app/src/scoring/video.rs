// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Reference video is decoded off-thread using a local FFmpeg executable.
pub(crate) mod setup;
pub(crate) mod soundtrack;
use super::*;
use os_model::timeline::Video;
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

pub const SOUND_VISIBILITY: &str = "visible_video-sound";
pub(crate) const FILE_NAME_FILTER: &str = "enabled_video-file-name-filter";
pub(crate) const LEVEL_VISIBILITY: &str = "visible_video-clip-level";
pub const EXTENSIONS: &[&str] = &["mp4", "mov", "mkv", "avi", "webm", "m4v", "mpg", "mpeg"];
use ml_video_player::{ClipVolume, HEIGHT, Picture, Request, WIDTH};
use std::collections::VecDeque;

const PAGE: u64 = 12;
type Frame = Arc<[u32]>;

type FrameResult = Result<Vec<Frame>, String>;
type Decode = (u64, u64, mpsc::Receiver<FrameResult>);
type Import = (usize, Option<Video>, mpsc::Receiver<Result<Video, String>>);

pub struct Player {
    pub open: bool,
    source: Option<(String, f64, f64)>,
    generation: u64,
    requested: Option<u64>,
    image: Option<Frame>,
    pages: VecDeque<(u64, Vec<Frame>)>,
    decode: Option<Decode>,
    import: Option<Import>,
    last: Option<Instant>,
    error: Option<String>,
    setup: Option<setup::Run>,
    pub(super) soundtrack: soundtrack::Task,
}

impl Default for Player {
    fn default() -> Self {
        Self {
            open: true,
            source: None,
            generation: 0,
            requested: None,
            image: None,
            pages: VecDeque::new(),
            decode: None,
            import: None,
            last: None,
            error: None,
            setup: None,
            soundtrack: Default::default(),
        }
    }
}

pub(super) fn tool() -> Result<PathBuf, String> {
    let custom = std::env::var_os("ML_STUDIO_FFMPEG")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute());
    let name = if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    };
    let exe = std::env::current_exe().ok();
    let beside_app = exe.as_deref().and_then(Path::parent);
    let path = std::env::var_os("PATH");
    custom
        .into_iter()
        .chain(
            beside_app
                .into_iter()
                .flat_map(|dir| [dir.join(name), dir.join("Sample Exchange").join(name)]),
        )
        .chain(setup::installed())
        .chain(
            path.as_deref()
                .into_iter()
                .flat_map(std::env::split_paths)
                .filter(|dir| dir.is_absolute())
                .map(|dir| dir.join(name)),
        )
        .find(|path| path.is_file())
        .ok_or_else(|| {
            "Right-click the Video track header and choose Set up video playback.".into()
        })
}

fn decode_command(ffmpeg: &Path) -> Command {
    let mut cmd = Command::new(ffmpeg);
    cmd.args([
        "-hide_banner",
        "-nostdin",
        "-protocol_whitelist",
        "file,pipe",
        "-format_whitelist",
        "mov,matroska,webm,avi,mpeg,mpegts",
        "-threads",
        "2",
        "-filter_threads",
        "1",
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd
}

fn bounded_output(cmd: &mut Command, timeout: Duration, limit: usize) -> Result<Output, String> {
    run_decoder(cmd, timeout, Stdio::piped(), limit)
}

fn run_decoder(cmd: &mut Command, timeout: Duration, out: Stdio, limit: usize) -> Result<Output, String> {
    run_decoder_cancel(cmd, timeout, out, limit, None)
}

fn run_decoder_cancel(
    cmd: &mut Command, timeout: Duration, out: Stdio, limit: usize,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> Result<Output, String> {
    use std::io::Read;
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Could not start FFmpeg: {e}"))?;
    let stdout = child.stdout.take();
    let mut stderr = child.stderr.take().unwrap();
    let read = |pipe: &mut dyn Read, limit: usize| {
        let mut buf = [0u8; 4096];
        let mut result = Vec::new();
        while let Ok(n) = pipe.read(&mut buf) {
            if n == 0 {
                break;
            }
            result.extend_from_slice(&buf[..n.min(limit.saturating_sub(result.len()))]);
        }
        result
    };
    let a = stdout.map(|mut stdout| std::thread::spawn(move || read(&mut stdout, limit)));
    let b = std::thread::spawn(move || read(&mut stderr, 64 * 1024));
    let deadline = Instant::now() + timeout;
    let status = loop {
        if cancel.is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Relaxed)) {
            let _ = child.kill();
            let _ = child.wait();
            break Err("Soundtrack extraction canceled.".to_string());
        }
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(8)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break Err("FFmpeg did not finish decoding in time.".to_string());
            }
        }
    };
    let stdout = a.and_then(|worker| worker.join().ok()).unwrap_or_default();
    let stderr = b.join().unwrap_or_default();
    Ok(Output {
        status: status?,
        stdout,
        stderr,
    })
}

fn timestamp(s: &str) -> Option<f64> {
    let mut fields = s.split(':');
    let h = fields.next()?.parse::<f64>().ok()?;
    let m = fields.next()?.parse::<f64>().ok()?;
    let s = fields.next()?.parse::<f64>().ok()?;
    Some(h * 3600.0 + m * 60.0 + s)
}

fn probe(path: PathBuf, start: f64) -> Result<Video, String> {
    let ffmpeg = tool()?;
    let path = path
        .canonicalize()
        .map_err(|e| format!("Video file could not be opened: {e}"))?;
    let output = bounded_output(
        decode_command(&ffmpeg).arg("-i").arg(&path),
        Duration::from_secs(12),
        0,
    )?;
    let info = String::from_utf8_lossy(&output.stderr);
    let duration = info
        .lines()
        .find_map(|line| {
            let tail = line.trim_start().strip_prefix("Duration: ")?;
            timestamp(tail.split(',').next()?.trim())
        })
        .filter(|t| (0.001..=86400.0).contains(t))
        .ok_or("Could not read the video's duration.")?;
    let fps = info
        .lines()
        .filter(|l| l.contains("Video:") && !l.contains("attached pic"))
        .find_map(|line| {
            line.split(',')
                .find_map(|item| item.trim().strip_suffix(" fps")?.parse::<f64>().ok())
        })
        .filter(|t| (1.0..=240.0).contains(t))
        .ok_or("Could not read a supported video frame rate.")?;
    // FFmpeg's human-readable probe rounds common fractional frame rates.
    let fps = [
        (23.98, 24_000.0 / 1001.0),
        (29.97, 30_000.0 / 1001.0),
        (47.95, 48_000.0 / 1001.0),
        (59.94, 60_000.0 / 1001.0),
        (119.88, 120_000.0 / 1001.0),
    ]
    .into_iter()
    .find(|(rounded, _)| (fps - rounded).abs() < 1e-6)
    .map_or(fps, |(_, exact)| exact);
    let path = path
        .to_str()
        .ok_or("The video path cannot be saved as text.")?
        .to_owned();
    let video = Video {
        path,
        start: (start * fps).round() / fps,
        duration,
        fps,
        source_in: 0.0,
        source_duration: Some(duration),
        audio: false,
        audio_db: 0,
    };
    frames(&video.path, 0, fps, 1)?;
    Ok(video)
}

pub(crate) fn audio(path: &Path, from: f64, duration: f64) -> Result<os_engine::sample::VideoPcm, String> {
    audio_with_cancel(path, from, duration, None)
}

fn audio_with_cancel(
    path: &Path, from: f64, duration: f64, extraction: Option<(&std::sync::atomic::AtomicBool, &Path)>,
) -> Result<os_engine::sample::VideoPcm, String> {
    use os_engine::sample::VideoPcm;
    if !path.is_absolute() || !path.is_file() || !from.is_finite() || !(0.001..=86_400.).contains(&duration) {
        return Err("Video soundtrack needs an existing local file and a valid clip range.".into());
    }
    let tool = tool()?;
    let frames = (duration * f64::from(VideoPcm::RATE)).ceil() as u64;
    let limit = (frames + u64::from(VideoPcm::RATE)) * VideoPcm::FRAME_BYTES as u64;
    // Keep long, seekable soundtracks off the heap. The anonymous file is reclaimed
    // when the cached mapping and any playback or export engines release it.
    let scratch = match extraction {
        Some((_, folder)) => tempfile::tempfile_in(folder),
        None => tempfile::tempfile(),
    }.map_err(|e| format!("Could not create temporary soundtrack storage: {e}"))?;
    let output_file = scratch.try_clone().map_err(|e| format!("Could not open temporary soundtrack storage: {e}"))?;
    let timeout = Duration::from_secs_f64(60. + duration / 16.);
    let output = run_decoder_cancel(
        decode_command(&tool)
            .args(["-loglevel", "error", "-ss"]).arg(format!("{from:.6}")).arg("-i").arg(path)
            .args(["-map", "0:a:0", "-vn", "-sn", "-dn", "-t"]).arg(format!("{duration:.6}"))
            .args(["-af", "aresample=async=1:first_pts=0", "-ac", "2", "-ar", "48000", "-f", "s16le", "-fs"])
            .arg(limit.to_string()).arg("pipe:1"),
        timeout, Stdio::from(output_file), 0, extraction.map(|(cancel, _)| cancel),
    )?;
    let bytes = scratch.metadata().map_err(|e| format!("Could not read the decoded soundtrack: {e}"))?.len();
    if !output.status.success() || bytes < VideoPcm::FRAME_BYTES as u64 || bytes % VideoPcm::FRAME_BYTES as u64 != 0 || bytes >= limit {
        let detail = String::from_utf8_lossy(&output.stderr);
        let reason = detail.lines().find(|line| !line.trim().is_empty()).unwrap_or("No supported audio stream could be decoded.");
        return Err(format!("Video soundtrack: {reason}"));
    }
    // SAFETY: This file was created for this invocation. The only other writer
    // was FFmpeg, which has exited. No code mutates or truncates it afterward.
    unsafe { memmap2::MmapOptions::new().map(&scratch) }
        .map(VideoPcm)
        .map_err(|e| format!("Could not map the decoded soundtrack: {e}"))
}

// A bounded page amortizes process startup and leaves all decode work off the audio thread.
fn frames(path: &str, first: u64, fps: f64, count: u64) -> FrameResult {
    let ffmpeg = tool()?;
    let path = Path::new(path);
    if !path.is_absolute() || !path.is_file() {
        return Err("Reference video is missing. Right-click its clip to relink it.".into());
    }
    let sec = (first as f64 / fps - 0.000002).max(0.0);
    let filter = format!(
        "fps={fps:.9}:round=near,scale={WIDTH}:{HEIGHT}:force_original_aspect_ratio=decrease,pad={WIDTH}:{HEIGHT}:(ow-iw)/2:(oh-ih)/2,setsar=1"
    );
    let stride = WIDTH * HEIGHT * 3;
    let output = bounded_output(
        decode_command(&ffmpeg)
            .args(["-loglevel", "error", "-ss", &format!("{sec:.6}"), "-i"])
            .arg(path)
            .args([
                "-map",
                "0:V:0",
                "-frames:v",
                &count.to_string(),
                "-an",
                "-sn",
                "-dn",
                "-vf",
                &filter,
                "-pix_fmt",
                "rgb24",
                "-c:v",
                "rawvideo",
                "-threads",
                "1",
                "-f",
                "rawvideo",
                "pipe:1",
            ]),
        Duration::from_secs(12),
        stride * count as usize + 1,
    )?;
    if !output.status.success() || output.stdout.is_empty() || output.stdout.len() % stride != 0 {
        return Err("FFmpeg could not decode a frame here.".into());
    }
    Ok(output
        .stdout
        .chunks_exact(stride)
        .map(|frame| {
            frame
                .chunks_exact(3)
                .map(|p| u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2]))
                .collect()
        })
        .collect())
}

pub fn snap(seconds: f64, fps: f64) -> f64 {
    (seconds * fps).round() / fps
}

fn fits(clips: &[Video], clip: &Video, except: Option<usize>) -> bool {
    clips.iter().enumerate().all(|(i, other)| {
        Some(i) == except || clip.end() <= other.start + 1e-9 || clip.start >= other.end() - 1e-9
    })
}

pub fn adjust(clips: &mut [Video], index: usize, edge: VideoEdge, delta: f64) -> bool {
    let Some(mut clip) = clips.get(index).cloned() else {
        return false;
    };
    let length = clip.source_length();
    let frame = (1.0 / clip.fps).min(clip.duration);
    match edge {
        VideoEdge::Body => clip.start = snap(clip.start + delta, clip.fps).clamp(0.0, 86400.0),
        VideoEdge::Left => {
            let previous_end = clips.get(index.wrapping_sub(1)).map_or(0.0, Video::end);
            let lower = (-clip.source_in).max(previous_end - clip.start).min(0.0);
            let offset = snap(clip.source_in + delta, clip.fps) - clip.source_in;
            let offset = offset.clamp(lower, (clip.duration - frame).max(0.0));
            clip.start += offset;
            clip.source_in += offset;
            clip.duration -= offset;
        }
        VideoEdge::Right => {
            let room = clips
                .get(index + 1)
                .map_or(length, |next| next.start - clip.start);
            let extent = (length - clip.source_in).min(room).max(frame);
            let out = snap(clip.source_in + clip.duration + delta, clip.fps);
            clip.duration = (out - clip.source_in).clamp(frame, extent);
        }
    }
    clip.source_duration = Some(length);
    if !fits(clips, &clip, Some(index)) || clip.start > 86400.0 {
        return false;
    }
    clips[index] = clip;
    true
}

pub fn split(s: &mut State, index: usize, seconds: f64) {
    let Some(clip) = data(s).videos.get(index) else {
        return;
    };
    let cut = snap(clip.source_in + seconds - clip.start, clip.fps) - clip.source_in;
    let frame = 1.0 / clip.fps;
    if cut < frame - 1e-9 || clip.duration - cut < frame - 1e-9 {
        return;
    }
    let mut right = clip.clone();
    let length = Some(clip.source_length());
    right.start += cut;
    right.source_in += cut;
    right.duration -= cut;
    right.source_duration = length;
    update(s, "Split video clip", |timeline| {
        let left = &mut timeline.videos[index];
        left.duration = cut;
        left.source_duration = length;
        timeline.videos.insert(index + 1, right);
    });
}

pub fn import(app: &mut App, path: PathBuf, start: f64, relink: Option<Video>) {
    let s = &mut app.state;
    if !(0.0..=86400.0).contains(&start) {
        s.message = Some("Choose a video start within the first 24 hours.".into());
        app.invalidate();
        return;
    }
    if s.playlist.scoring.video.import.is_some() {
        s.message = Some("Wait for the current video import to finish.".into());
        app.invalidate();
        return;
    }
    let arrangement = s.project.arrangement_index();
    if tool().is_err() {
        setup::offer(
            app,
            Some(setup::ImportFile {
                arrangement,
                path,
                start,
                relink,
            }),
        );
        return;
    }
    let (tx, rx) = mpsc::sync_channel(1);
    s.playlist.scoring.video.import = Some((arrangement, relink, rx));
    s.message = Some("Reading reference video...".into());
    std::thread::spawn(move || {
        let _ = tx.send(probe(path, start));
    });
    app.invalidate();
}

fn finish_import(
    s: &mut State,
    mut video: Video,
    relink: Option<Video>,
) -> Result<&'static str, &'static str> {
    let mut timeline = data(s).clone();
    let label = if let Some(original) = relink {
        let Some(i) = timeline.videos.iter().position(|v| *v == original) else {
            return Err("The video clip changed while the replacement was loading.");
        };
        if video.source_length() + 1e-9 < original.source_in + original.duration {
            return Err("The replacement video is too short for this clip.");
        }
        video.start = original.start;
        video.source_in = original.source_in;
        video.duration = original.duration;
        video.audio = original.audio;
        video.audio_db = original.audio_db;
        timeline.videos[i] = video;
        "Relink video clip"
    } else {
        if !fits(&timeline.videos, &video, None) {
            return Err("The video would overlap another clip. Import it at an open position.");
        }
        timeline.videos.push(video);
        "Import video"
    };
    timeline.normalize();
    apply(s, label, timeline);
    s.playlist.scoring.video.open = true;
    Lane::Video.show(true);
    Ok(if label == "Relink video clip" {
        "Video clip relinked."
    } else {
        "Reference video added to the Playlist."
    })
}

fn position(app: &App) -> f64 {
    let s = &app.state;
    if app.transport.song() && app.transport.state() != crate::transport::State::Stopped {
        app.transport.seconds()
    } else {
        s.project
            .tempo_map(s.tempo)
            .seconds(f64::from(s.playlist.pos))
    }
}

fn level_key(arrangement: usize, video: &Video) -> u64 {
    let mut hash = DefaultHasher::new();
    (
        arrangement, &video.path, video.start.to_bits(), video.source_in.to_bits(), video.duration.to_bits(),
    ).hash(&mut hash);
    hash.finish()
}

fn set_clip_level(s: &mut State, clip: u64, db: i8) {
    let arrangement = s.project.arrangement_index();
    let Some(index) = data(s).videos.iter().position(|v| level_key(arrangement, v) == clip) else { return };
    super::update(s, "Set video soundtrack level", |timeline| {
        timeline.videos[index].audio_db = db.clamp(Video::MIN_AUDIO_DB, Video::MAX_AUDIO_DB);
    });
}

fn player_controls(app: &mut App) {
    for cmd in ml_video_player::take_requests() {
        let now = position(app);
        match cmd {
            Request::Import => {
                super::run(app, super::Command::ImportVideoAt(now));
            }
            Request::Toggle => {
                if app.transport.playing() || app.transport.song() {
                    app.state.song_mode = true;
                    app.act(Action::Play);
                } else {
                    app.play_song_from(app.state.playlist.pos);
                }
            }
            Request::ToggleSound => {
                if crate::workspace_visibility::shown(SOUND_VISIBILITY)
                    && let Some(i) = data(&app.state).videos.iter().position(|v| v.source_time(now).is_some())
                {
                    super::run(app, super::Command::VideoSound(i));
                }
            }
            Request::SetVolume { clip, db } => {
                if crate::workspace_visibility::shown(SOUND_VISIBILITY)
                    && crate::workspace_visibility::shown(LEVEL_VISIBILITY)
                {
                    set_clip_level(&mut app.state, clip, db);
                    app.invalidate();
                }
            }
            Request::Step(_) | Request::Seek(_) => {
                let s = &app.state;
                let target = match cmd {
                    Request::Step(delta) => {
                        let clip = data(s).videos.iter().find(|v| v.source_time(now).is_some());
                        let (fps, origin) =
                            clip.map_or((30.0, 0.0), |v| (v.fps, v.start - v.source_in));
                        // Pick the center so rounding to a Playlist tick stays on the intended frame.
                        origin
                            + (((now - origin) * fps + 1e-5).floor() + f64::from(delta) + 0.5) / fps
                    }
                    Request::Seek(target) => target,
                    _ => unreachable!(),
                };
                let tick = s.project.tempo_map(s.tempo).tick(target.max(0.0)).round() as u32;
                if app.transport.state() == crate::transport::State::Paused {
                    app.transport.stop();
                }
                super::seek(app, tick);
                app.invalidate();
            }
        }
    }
}

pub fn poll(app: &mut App) {
    setup::poll(app);
    player_controls(app);
    soundtrack::poll(app);
    let s = &mut app.state;
    let player = &mut s.playlist.scoring.video;
    let result = player
        .import
        .as_ref()
        .and_then(|(_, _, rx)| match rx.try_recv() {
            Ok(v) => Some(v),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("Video import stopped.".into())),
        });
    if let Some(result) = result {
        let (arrangement, relink, _) = player.import.take().unwrap();
        if s.project.arrangement_index() == arrangement {
            let message = match result {
                Ok(video) => match finish_import(s, video, relink) {
                    Ok(ok) | Err(ok) => ok.to_owned(),
                },
                Err(error) => error,
            };
            s.message = Some(message);
        }
        app.invalidate();
    }
    refresh_picture(app, ml_video_player::monitoring());
}

fn refresh_picture(app: &mut App, monitor: bool) {
    let s = &app.state;
    let overlay = overlay_visible(s) && s.shown(Win::Playlist);
    let visible = overlay || monitor;
    let playing = app.transport.playing() && app.transport.song();
    let seconds = if visible { position(app) } else { 0.0 };
    let s = &mut app.state;
    let clips = s
        .project
        .arrangement()
        .map_or(&[][..], |a| &a.timeline.videos[..]);
    let end = clips.last().map_or(0.0, Video::end);
    let active = visible
        .then(|| {
<<<<<<< HEAD
            let seconds = if playing {
                app.transport.seconds()
            } else {
                s.project
                    .tempo_map(s.tempo)
                    .seconds(f64::from(s.playlist.pos))
            };
            let clips = &s.session.project.arrangement()?.timeline.videos;
            clips.iter().rev().find_map(|clip| {
                clip.source_time(seconds)
                    .map(|source_time| (clip.clone(), source_time))
            })
||||||| 1e1823b5
            let seconds = if playing {
                app.transport.seconds()
            } else {
                s.project
                    .tempo_map(s.tempo)
                    .seconds(f64::from(s.playlist.pos))
            };
            let clips = &s.project.arrangement()?.timeline.videos;
            clips.iter().rev().find_map(|clip| {
                clip.source_time(seconds)
                    .map(|source_time| (clip, source_time))
            })
=======
            clips
                .iter()
                .rev()
                .find_map(|v| v.source_time(seconds).map(|t| (v, t)))
>>>>>>> ml-new
        })
        .flatten();
    let player = &mut s.playlist.scoring.video;
    let same = match (&player.source, &active) {
        (None, None) => true,
        (Some((path, start, offset)), Some((v, _))) => {
            *path == v.path && *start == v.start && *offset == v.source_in
        }
        _ => false,
    };
    let mut repaint = !same;
    if !same {
        player.source = active.map(|(v, _)| (v.path.clone(), v.start, v.source_in));
        player.generation = player.generation.wrapping_add(1);
        player.pages.clear();
        player.requested = None;
        player.image = None;
        player.error = None;
        player.last = None;
    }
    if let Some((generation, first, rx)) = &player.decode {
        match rx.try_recv() {
            Ok(result) => {
                if *generation == player.generation {
                    match result {
                        Ok(page) => {
                            if player.pages.len() >= 3 {
                                player.pages.pop_front();
                            }
                            player.pages.push_back((*first, page));
                            player.error = None;
                        }
                        Err(error) => {
                            player.error = Some(error);
                            player.last = Some(Instant::now());
                        }
                    }
                    repaint = true;
                }
                player.decode = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                player.decode = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
    if let Some((v, local)) = active {
        let target = (local * v.fps + 1e-5).floor() as u64;
        let first = target / PAGE * PAGE;
        let page = player.pages.iter().find(|(start, _)| *start == first);
        // Container durations can extend past the final video sample. Hold its last picture.
        let image = page
            .and_then(|(_, frames)| {
                frames
                    .get((target - first) as usize)
                    .or_else(|| frames.last())
            })
            .cloned();
        let new_picture = image.as_ref().is_some_and(|next| {
            player.image.as_ref().is_none_or(|shown| !Arc::ptr_eq(shown, next))
        });
        if player.requested != Some(target) || new_picture || (!playing && image.is_none() && player.image.is_some()) {
            player.requested = Some(target);
            // Keep the last picture from this clip while its next page is decoding.
            // A paused seek clears it so the preview cannot be mistaken for the seek result.
            if image.is_some() || !playing {
                player.image = image;
            }
            repaint = true;
        }
        let wanted = if page.is_none() {
            Some(first)
        } else if playing
            && ((first + PAGE) as f64 / v.fps) < v.source_in + v.duration
            && !player.pages.iter().any(|(start, _)| *start == first + PAGE)
        {
            Some(first + PAGE)
        } else {
            None
        };
        if let Some(first) = wanted.filter(|_| {
            player.decode.is_none()
                && (player.error.is_none()
                    || player
                        .last
                        .is_none_or(|t| t.elapsed() >= Duration::from_secs(2)))
        }) {
            let (tx, rx) = mpsc::sync_channel(1);
            player.decode = Some((player.generation, first, rx));
            let path = v.path.clone();
            let fps = v.fps;
            std::thread::spawn(move || {
                let _ = tx.send(frames(&path, first, fps, PAGE));
            });
        }
    }
    if monitor {
        let message = if let Some(error) = &player.error {
            error.as_str()
        } else if end == 0.0 {
            "Open a video to add reference picture"
        } else if active.is_none() {
            "No video at this position"
        } else {
            "Reading video…"
        };
        ml_video_player::publish(Picture {
            pixels: player.image.clone(),
            seconds,
            end,
            playing,
            audio: active.filter(|_| crate::workspace_visibility::shown(SOUND_VISIBILITY)).map(|(video, _)| video.audio),
            volume: active.filter(|_| crate::workspace_visibility::shown(SOUND_VISIBILITY)
                    && crate::workspace_visibility::shown(LEVEL_VISIBILITY))
                .map(|(video, _)| ClipVolume {
                    clip: level_key(s.project.arrangement_index(), video),
                    db: video.audio_db,
                    minimum: Video::MIN_AUDIO_DB,
                    maximum: Video::MAX_AUDIO_DB,
                }),
            title: active
                .and_then(|(v, _)| Path::new(&v.path).file_name())
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
            fps: active.map_or(0.0, |(v, _)| v.fps),
            message: message.to_owned(),
        });
    }
    if repaint && overlay {
        if let Some(grid) = app.pl_grid() {
            if let Some(image) = overlay_rect(grid) {
                app.damage_rect(Rect::new(image.x, image.y - 23.0, image.w, image.h + 23.0).outset(2.0));
            }
        } else {
            app.damage_win(Win::Playlist);
        }
    }
}

pub fn overlay_visible(s: &State) -> bool {
    Lane::Video.shown(s) && s.playlist.scoring.video.open && !data(s).videos.is_empty()
}

fn overlay_rect(grid: Rect) -> Option<Rect> {
    if grid.w < 190.0 || grid.h < 150.0 {
        return None;
    }
    let w = (grid.w * 0.36)
        .clamp(178.0, 416.0)
        .min((grid.h - 45.0) * 16.0 / 9.0);
    let h = w * 9.0 / 16.0;
    Some(Rect::new(grid.right() - w - 12.0, grid.bottom() - h - 12.0, w, h))
}

pub fn paint(ui: &mut Ui, s: &State, grid: Rect) {
    if !overlay_visible(s) { return; }
    let Some(image) = overlay_rect(grid) else { return };
    let (w,h) = (image.w,image.h);
    let player = &s.playlist.scoring.video;
    let title = Rect::new(image.x, image.y - 23.0, w, 23.0);
    ui.hit(
        Rect::new(title.x, title.y, w, h + 23.0),
        Action::Swallow,
        "Reference video preview",
    );
    ui.c.fill_rect(title, ui.t.track_header);
    ui.c.fill_rect(image, os_ui::Color::rgb(0x121419));
    ui.c.text_clip(
        Font::new(12),
        title.x + 7.0,
        title.y + 4.0,
        title.w - 34.0,
        ui.t.text,
        "Reference video",
    );
    let close = Rect::new(title.right() - 23.0, title.y, 23.0, 23.0);
    ui.hit(close, Action::ScoringVideoClose, "Hide video preview");
    ui.c.text_center(Font::new(13), close, ui.t.text, "x");
    if let Some(pixels) = &player.image {
        ui.c.image(image, WIDTH, HEIGHT, pixels);
    } else if let Some(error) = &player.error {
        ui.c.text_clip(
            Font::new(12),
            image.x + 8.0,
            image.cy(),
            image.w - 16.0,
            ui.t.text,
            error,
        );
    } else {
        ui.c.text_center(
            Font::new(12),
            image,
            ui.t.text_dim,
            "Seek inside the video clip",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_pass_plays_video_sound_only_inside_its_timeline_window() {
        let Some(path) = std::env::var_os("ML_TEST_REFERENCE_VIDEO").map(PathBuf::from) else { return };
        let mut project = crate::app::test_project();
        project.tempo = Some(120.);
        let video = Video {
            path: path.to_str().unwrap().into(), start: 0.5, duration: 1., source_in: 0.75,
            fps: 24., source_duration: Some(3.), audio: true, audio_db: 0,
        };
        let mut arrangement = os_model::Arrangement::default();
        arrangement.timeline.videos.push(video);
        project.arrangements = vec![arrangement];
        let count = 48_000 * 4;
        let mut samples = vec![0.; count];
        let mut library = crate::transport::host_library(None);
        let mut engine = os_engine::Engine::new(&project, &mut library, 48_000, os_engine::PlayMode::Song);
        engine.process(&mut samples);
        let peak = |wave: &[f32]| wave.iter().fold(0.0f32, |p, x| p.max(x.abs()));
        assert!(peak(&samples[..48_000]) < 0.00001);
        assert!(peak(&samples[52_000..140_000]) > 0.01);
        assert!(peak(&samples[147_000..]) < 0.00001);
        let dry = samples.clone();
        let mut plugins = crate::plugins::Plugins::builtins();
        plugins.set_rate(48_000);
        let index = plugins.effect_index(ml_video_player::NAME).unwrap();
        plugins.create_effect(2, 0, index, None).unwrap();
        project.mixer[2].slots_enabled = true;
        project.mixer[2].slot_on[0] = true;
        project.mixer[2].slots[0] = Some(crate::plugins::new_slot(ml_video_player::NAME));
        let mut routed = os_engine::Engine::new(&project, &mut library, 48_000, os_engine::PlayMode::Song);
        crate::project_plugins::attach_effects(&mut routed, &project, plugins.effects());
        routed.process(&mut samples);
        let mut peaks = Vec::new();
        routed.take_track_peaks(&mut peaks);
        assert!(peaks[2][0] > 0.01, "{peaks:?}");
        assert!(peaks[0][0] > 0.01, "{peaks:?}");
        assert!((peak(&samples) - peak(&dry)).abs() < 0.001, "soundtrack should reach Master once");
        let file = os_flp::project::create(&project).unwrap();
        if let Some(dir) = std::env::var_os("ML_TOOLS_RENDER_DIR") {
            std::fs::write(PathBuf::from(dir).join("soundtrack-fixture.lmn"), file.to_bytes().unwrap()).unwrap();
        }
        let mut reopened = os_flp::project::load(&file).unwrap();
        assert!(reopened.arrangements[0].timeline.videos[0].audio);
        assert_eq!(reopened.arrangements[0].timeline.videos[0].audio_db, 0);
        let mut app = App::new(None);
        app.state.project = reopened;
        let clip = level_key(0, &data(&app.state).videos[0]);
        set_clip_level(&mut app.state, clip, -6);
        assert_eq!(data(&app.state).videos[0].audio_db, -6);
        crate::history::undo(&mut app.state).unwrap();
        assert_eq!(data(&app.state).videos[0].audio_db, 0);
        crate::history::redo(&mut app.state).unwrap();
        let saved = os_flp::project::create(&app.state.project).unwrap();
        if let Some(dir) = std::env::var_os("ML_TOOLS_RENDER_DIR") {
            std::fs::write(PathBuf::from(dir).join("soundtrack-level-fixture.lmn"), saved.to_bytes().unwrap()).unwrap();
        }
        reopened = os_flp::project::load(&saved).unwrap();
        assert_eq!(reopened.arrangements[0].timeline.videos[0].audio_db, -6);
        set_clip_level(&mut app.state, clip, 6);
        let boosted = os_flp::project::load(&os_flp::project::create(&app.state.project).unwrap()).unwrap();
        assert_eq!(boosted.arrangements[0].timeline.videos[0].audio_db, 6);
        let mut louder = os_engine::Engine::new(&boosted, &mut library, 48_000, os_engine::PlayMode::Song);
        crate::project_plugins::attach_effects(&mut louder, &boosted, plugins.effects());
        louder.process(&mut samples);
        assert!((peak(&samples) / peak(&dry) - 1.995262).abs() < 0.003);
        assert!(crate::history::undo(&mut app.state).is_some());
        let mut lower = os_engine::Engine::new(&reopened, &mut library, 48_000, os_engine::PlayMode::Song);
        crate::project_plugins::attach_effects(&mut lower, &reopened, plugins.effects());
        lower.process(&mut samples);
        assert!((peak(&samples) / peak(&dry) - 0.501187).abs() < 0.002);
        split(&mut app.state, 0, 1.0);
        assert_eq!(data(&app.state).videos.iter().map(|v| v.audio_db).collect::<Vec<_>>(), vec![-6, -6]);
        set_clip_level(&mut app.state, clip, -12);
        assert_eq!(data(&app.state).videos[0].audio_db, -6, "stale clip key");
        let first = level_key(0, &data(&app.state).videos[0]);
        set_clip_level(&mut app.state, first, -12);
        assert_eq!(data(&app.state).videos[1].audio_db, -6);
        reopened.arrangements[0].timeline.videos[0].audio = false;
        let mut silent = os_engine::Engine::new(&reopened, &mut library, 48_000, os_engine::PlayMode::Song);
        silent.process(&mut samples);
        assert!(peak(&samples) < 0.00001);
    }

    #[test]
    #[ignore = "requires FFmpeg and a long video with a test tone"]
    fn long_video_import_and_soundtrack_seek() {
        let path = PathBuf::from(std::env::var_os("ML_TEST_LONG_REFERENCE_VIDEO").expect("long video fixture"));
        let mut video = probe(path.clone(), 0.).expect("import long MP4");
        assert!(video.duration > 1205., "need more than 20 minutes");
        let tail = video.duration - 2.;
        video.audio = true;
        let mut app = App::new(None);
        app.state.project = crate::app::test_project();
        app.state.project.tempo = Some(120.);
        finish_import(&mut app.state, video, None).expect("reference clip");
        let project = &app.state.project;
        let map = project.tempo_map(120.);
        let report_peak = |engine: &mut os_engine::Engine| {
            let mut out = vec![0.; 48_000];
            engine.process(&mut out);
            out.into_iter().fold(0f32, |peak, sample| peak.max(sample.abs()))
        };
        let mut library = crate::transport::host_library(None);
        let mut engine = os_engine::Engine::new(project, &mut library, 48_000, os_engine::PlayMode::Song);
        assert!(library.failures.is_empty(), "{:?}", library.failures);
        assert!(report_peak(&mut engine) > 0.01);
        engine.seek_tick(map.tick(tail).round() as u64);
        assert!(report_peak(&mut engine) > 0.01, "must play beyond 20 minutes");
        engine.seek_tick(map.tick(10.).round() as u64);
        assert!(report_peak(&mut engine) > 0.01, "must seek back to earlier sound");

        let path = std::env::var_os("ML_TOOLS_RENDER_DIR").map(PathBuf::from);
        if let Some(dir) = path {
            let file = os_flp::project::create(project).unwrap();
            std::fs::write(dir.join("long-video.lmn"), file.to_bytes().unwrap()).unwrap();
        }
    }

    #[test]
    fn decodes_reference_frame_when_fixture_is_supplied() {
        let Some(path) = std::env::var_os("ML_TEST_REFERENCE_VIDEO") else {
            return;
        };
        let video = probe(path.into(), 2.0).unwrap();
        assert_eq!(video.start, 2.0);
        assert_eq!(video.fps, 24.0);
        assert_ne!(
            frames(&video.path, 0, video.fps, 1).unwrap(),
            frames(&video.path, 30, video.fps, 1).unwrap()
        );
    }

    fn frame_id(image: &Frame) -> usize {
        (0..6).fold(0, |id, bit| {
            let x = (bit * 2 + 1) * WIDTH / 12;
            id | (usize::from(image[HEIGHT / 2 * WIDTH + x] & 255 > 128) << bit)
        })
    }

    #[test]
    fn video_player_numbered_frames_and_transport() {
        let Some(path) = std::env::var_os("ML_TEST_NUMBERED_VIDEO") else {
            return;
        };
        let mut video = probe(path.into(), 0.0).unwrap();
        for first in [0, 24, 12, 36, 0] {
            let batch = frames(&video.path, first, video.fps, PAGE).unwrap();
            assert_eq!(batch.len(), PAGE as usize);
            for (offset, image) in batch.iter().enumerate() {
                assert_eq!(frame_id(image), first as usize + offset);
            }
        }
        let mut app = App::new(None);
        app.state.project = crate::app::test_project();
        app.state.tempo = 120.;
        video.source_in = 0.25;
        video.duration = 1.5;
        finish_import(&mut app.state, video, None).unwrap();
        app.state.playlist.scoring.video.open = false;
        fn expect(app: &mut App, number: usize) {
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                refresh_picture(app, true);
                if app.state.playlist.scoring.video.image.as_ref()
                    .is_some_and(|image| frame_id(image) == number)
                {
                    return;
                }
                assert!(
                    Instant::now() < deadline,
                    "timed out waiting for frame {number}"
                );
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        app.take_damage();
        expect(&mut app, 6);
        assert!(app.take_damage().is_none(), "plugin-only frames must not repaint the DAW");
        app.transport.pretend_at(96., true);
        app.transport.pretend_seconds(0.5);
        refresh_picture(&mut app, true);
        assert_eq!(frame_id(app.state.playlist.scoring.video.image.as_ref().unwrap()), 6,
            "playback keeps the current clip visible until the next page arrives");
        for (seconds, number) in [(0.5, 18), (1., 30), (0.5, 18)] {
            app.transport.pretend_seconds(seconds);
            expect(&mut app, number);
        }
        app.transport.pause();
        expect(&mut app, 18);
        refresh_picture(&mut app, false);
        assert!(app.state.playlist.scoring.video.image.is_none());
        expect(&mut app, 18);
        app.transport.stop();
        expect(&mut app, 6);
        let tempo = app
            .state
            .project
            .tempo_map(120.)
            .warp(&[], 96, 1.0)
            .unwrap();
        update(&mut app.state, "Warp tempo", |map| map.tempo = tempo);
        app.state.playlist.pos = 96;
        expect(&mut app, 30);
        app.state.playlist.pos = 5000;
        refresh_picture(&mut app, true);
        assert!(app.state.playlist.scoring.video.image.is_none());
    }
}
