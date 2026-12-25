// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Playlist -> Tesla -> same clip. Return links are session-local and one-use.
use crate::{
    app::{App, State},
    playlist as pl,
};
use os_model::{Channel, Clip, ClipSource};
use std::{
    path::PathBuf,
    sync::{atomic::Ordering, mpsc, Arc},
};
use tesla::{cleanup_link::Tool, editor::ToolCmd};
struct Target {
    index: usize,
    clips: Vec<Clip>,
    channel: Channel,
    arrangement: usize,
    path: String,
    stamp: (u64, Option<std::time::SystemTime>),
}
impl Target {
    fn current(&self, s: &State) -> bool {
        s.project.arrangement_index() == self.arrangement
            && pl::clips(s) == self.clips.as_slice()
            && s.project
                .channels
                .iter()
                .find(|c| c.index == self.channel.index)
                == Some(&self.channel)
            && std::fs::metadata(&self.path)
                .ok()
                .map(|m| (m.len(), m.modified().ok()))
                == Some(self.stamp)
    }
}
pub struct Session {
    target: Target,
    link: Arc<tesla::cleanup_link::Session>,
    id: u64,
    loading: Option<mpsc::Receiver<Result<tesla::sample::Sample, String>>>,
    writing: Option<mpsc::Receiver<Result<PathBuf, String>>>,
    shape: Option<(u32, usize)>,
    /// The loaded audio's peak, and that of what came back.
    peaks: (f32, f32),
}
impl Drop for Session {
    fn drop(&mut self) {
        self.link.active.store(false, Ordering::Release);
        if self.link.pending.load(Ordering::Acquire) {
            self.link
                .finish("The project or return session closed. Original clip preserved.");
        }
    }
}
pub fn request(app: &mut App, index: usize) {
    open(app, index, None);
}

/// What a clip can be sent to Tesla for besides Repair: only the function search lists them (`command_search`).
pub const TOOLS: [(&str, Tool); 8] = [
    ("Declip in Tesla...", Tool::Declip),
    ("Declick in Tesla...", Tool::Declick),
    ("Isolate vocals in Tesla...", Tool::Menu(ToolCmd::VocalIsolate)),
    ("Equalize in Tesla...", Tool::Menu(ToolCmd::Equalize)),
    ("Blur in Tesla...", Tool::Menu(ToolCmd::Blur)),
    ("Convolution reverb in Tesla...", Tool::Menu(ToolCmd::Reverb)),
    ("Time stretch / pitch shift in Tesla...", Tool::Menu(ToolCmd::Stretch)),
    ("Drum loop stretch in Tesla...", Tool::Menu(ToolCmd::DrumStretch)),
];

/// Opens clip `index` in Tesla at `tool`.
pub fn request_tool(app: &mut App, index: usize, tool: Tool) {
    open(app, index, Some(tool));
}

fn open(app: &mut App, index: usize, tool: Option<Tool>) {
    let result = (|| -> Result<Session, String> {
        if !crate::workspace_visibility::shown(tesla::repair::VISIBILITY) {
            return Err("Turn on Repair in Settings > Visibility.".into());
        }
        let clip = pl::clips(&app.state)
            .get(index)
            .ok_or("Choose an audio clip first")?.clone();
        let ClipSource::Channel(id) = clip.source else {
            return Err("Choose an audio clip first".into());
        };
        let channel = app
            .state
            .project
            .channels
            .iter()
            .find(|c| c.index == id && c.kind == os_model::ChannelKind::AudioClip)
            .ok_or("Choose an audio clip first")?
            .clone();
        if crate::ara::is(&channel) {
            return Err("Render the ARA edits to an audio clip before repairing it.".into());
        }
        if crate::mixer::locked(&app.state, channel.mixer_track) {
            return Err("Unlock this clip's Mixer channel before repairing it.".into());
        }
        if app.clip_cleanups.len() >= 8 {
            return Err(
                "Apply a repair or remove an unused Tesla instance before opening another.".into(),
            );
        }
        let path = crate::plugins::resolve_sample(
            channel
                .sample_path
                .as_deref()
                .ok_or("This clip has no audio file")?,
        );
        let metadata = std::fs::metadata(&path).map_err(|e| e.to_string())?;
        if metadata.len() > 1_000_000_000 {
            return Err("This audio file is too large to repair.".into());
        }
        let target = Target {
            index,
            clips: pl::clips(&app.state).to_vec(),
            channel,
            arrangement: app.state.project.arrangement_index(),
            path: path.clone(),
            stamp: (metadata.len(), metadata.modified().ok()),
        };
        let (id, link) = tesla::cleanup_link::create();
        *link.tool.lock().unwrap() = tool;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(|| tesla::editor::load_file(&path))
                .unwrap_or_else(|_| Err("Could not load this clip's audio.".into()));
            let _ = tx.send(result);
        });
        Ok(Session {
            target,
            link,
            id,
            loading: Some(rx),
            writing: None,
            shape: None,
            peaks: (0.0, 0.0),
        })
    })();
    match result {
        Ok(session) => {
            app.clip_cleanups.push(session);
            app.state.message = Some("Opening the clip in Tesla…".into());
        }
        Err(e) => app.state.message = Some(e),
    }
    app.invalidate();
}
/// Has the clip play the file `path`, and tells what it was turned down by. `peaks`: its audio's before, and the file's.
fn apply(s: &mut State, target: &Target, path: &std::path::Path, peaks: (f32, f32)) -> Result<f32, String> {
    if !target.current(s) {
        return Err(
            "The Playlist or source changed. Open Repair from the clip again; nothing was replaced."
                .into(),
        );
    }
    if crate::mixer::locked(s, target.channel.mixer_track) {
        return Err("The Mixer channel is locked. Nothing was replaced.".into());
    }
    let id = s
        .project
        .channels
        .iter()
        .map(|c| c.index)
        .max()
        .unwrap_or(0)
        .checked_add(1)
        .ok_or("No channel IDs available")?;
    let row = s.project.channels.len();
    let before = crate::history::Snap::Tail(Box::new(crate::history::Tail::now(s, row)));
    pl::snapshot_with(s, "Repair audio clip", before);
    let mut channel = target.channel.clone();
    channel.index = id;
    channel.sample_path = Some(path.to_string_lossy().into_owned());
    let name = channel.name.as_deref().unwrap_or("Audio");
    channel.name = Some(format!("{} (repaired)", name.trim_end_matches(" (repaired)")));
    // Only the selected occurrence changes. Same frame count/rate preserves every trim, fade and stretch setting.
    // Current source may already contain rendered tuning/warp: retain that sound, without reattaching stale editors.
    s.project.channels.push(channel);
    let clip = &mut pl::arr_mut(s).clips[target.index];
    clip.source = ClipSource::Channel(id);
    // Restored tops pass the ceiling they were cut at: the clip is turned down for them instead of cutting them again.
    let gain = clip.gain();
    let turned = tesla::repair::gain(peaks.0 * gain, peaks.1 * gain);
    clip.set_gain(gain * turned);
    s.selected_channel = row;
    s.playlist.sel = vec![target.index];
    s.piano.dirty = true;
    crate::rack::autosize(s);
    Ok(turned)
}
pub fn tick(app: &mut App) {
    let mut keep = Vec::new();
    for mut session in std::mem::take(&mut app.clip_cleanups) {
        if !session.link.active.load(Ordering::Acquire) {
            continue;
        }
        if let Some(rx) = session.loading.as_ref() {
            let result = match rx.try_recv() {
                Ok(r) => Some(r),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(_) => Some(Err("Audio loading stopped.".into())),
            };
            if let Some(result) = result {
                session.loading = None;
                match result {
                    Ok(sample) if session.target.current(&app.state) => {
                        session.shape = Some((sample.rate, sample.frames()));
                        session.peaks.0 = tesla::repair::peak(&sample);
                        if sample.is_empty()
                            || sample.frames() > sample.rate as usize * 60 * 20
                            || sample.frames() * sample.channels() > 120_000_000
                        {
                            session.link.active.store(false, Ordering::Release);
                            app.state.message=Some("Repair takes audio of up to 20 minutes / 120 million samples.".into());
                            app.invalidate();
                            continue;
                        }
                        *session.link.source.lock().unwrap() =
                            Some((sample, session.target.path.clone()));
                        let saved = tesla::state::Saved::default();
                        if !app.add_tesla(
                            0,
                            Some(tesla::cleanup_link::plugin_state(&saved, session.id)),
                        ) {
                            session.link.active.store(false, Ordering::Release);
                        } else {
                            app.state.message=Some("Repair it in Tesla, then Apply to track. Rendered tuning and timing are part of the audio.".into());
                        }
                    }
                    Ok(_) => {
                        session.link.active.store(false, Ordering::Release);
                        app.state.message =
                            Some("The clip changed while loading. Open Repair again.".into());
                    }
                    Err(e) => {
                        session.link.active.store(false, Ordering::Release);
                        app.state.message = Some(e);
                    }
                }
                app.invalidate();
            }
        }
        let request = session.link.request.lock().unwrap().take();
        if let Some(sample) = request {
            if !session.target.current(&app.state) {
                session
                    .link
                    .finish("The Playlist changed. Open Repair from the clip again.");
                session.link.active.store(false, Ordering::Release);
            } else if session.shape != Some((sample.rate, sample.frames())) {
                session.link.finish(
                    "Sample length or rate changed. Undo those edits before Apply to track.",
                );
            } else {
                session.peaks.1 = tesla::repair::peak(&sample);
                let dir = crate::pattern_render::folder(&app.state).join("Repaired");
                let (tx, rx) = mpsc::channel();
                session.writing = Some(rx);
                let id = session.id;
                std::thread::spawn(move || {
                    let result = (|| {
                        use std::io::Write;
                        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                        let stamp = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .unwrap_or_default()
                            .as_nanos();
                        let path =
                            dir.join(format!("Repaired-{}-{id}-{stamp}.wav", std::process::id()));
                        let mut f = std::fs::OpenOptions::new()
                            .write(true)
                            .create_new(true)
                            .open(&path)
                            .map_err(|e| e.to_string())?;
                        f.write_all(&tesla::wav::write(&sample, tesla::wav::Depth::Own))
                            .map_err(|e| e.to_string())?;
                        f.flush().map_err(|e| e.to_string())?;
                        Ok(path)
                    })();
                    let _ = tx.send(result);
                });
            }
        }
        if let Some(rx) = session.writing.as_ref() {
            let result = match rx.try_recv() {
                Ok(r) => Some(r),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(_) => Some(Err("Writing stopped. Original clip preserved.".into())),
            };
            if let Some(result) = result {
                session.writing = None;
                match result.and_then(|path| apply(&mut app.state, &session.target, &path, session.peaks)) {
                    Ok(turned) => {
                        session.link.applied.store(true, Ordering::Release);
                        session.link.active.store(false, Ordering::Release);
                        let mut done = "Applied to the original clip".to_string();
                        if turned < 1.0 {
                            let db = -20.0 * turned.log10();
                            done += &format!(", {db:.1} dB lower to make room for the peaks");
                        }
                        session.link.finish(&(done + ". Playlist Undo restores it."));
                    }
                    Err(e) => session.link.finish(&e),
                }
                app.state.message = Some(session.link.message());
                app.invalidate();
            }
        }
        if session.link.active.load(Ordering::Acquire) {
            keep.push(session);
        }
    }
    app.clip_cleanups = keep;
}

#[cfg(test)]
mod tests {
    use super::*;
    use tesla::sample::{Format, Sample};
    fn wait(a: &mut App, done: impl Fn(&App) -> bool) {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !done(a) {
            assert!(std::time::Instant::now() < end);
            tick(a);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
    /// A clip of a clipped 16-bit file, the whole way through Tesla's repair and back.
    #[test]
    fn repaired_tops_come_back_whole_and_the_clip_is_turned_down() {
        let path = std::env::temp_dir().join(format!("aquila-repair-{}.wav", std::process::id()));
        let clean = |i: i32| 0.9 * (i as f32 * 0.029).sin() + 0.6 * (i as f32 * 0.0433).sin();
        let clipped = (0..24000).map(|i| clean(i).clamp(-1., 1.)).collect();
        let sample = Sample::from_channels(48000, vec![clipped], Format::Int16);
        std::fs::write(&path, tesla::wav::write(&sample, tesla::wav::Depth::Own)).unwrap();
        let mut a = App::new(None);
        a.state.session.project = crate::locked::Locked::new(crate::app::default_project());
        a.plugins.effects = crate::plugins::builtin_effects();
        let i = pl::add_audio_clip(&mut a.state, path.to_str().unwrap(), 0, 0).unwrap();
        let original = pl::clips(&a.state)[i].clone();
        request(&mut a, i);
        wait(&mut a, |a| a.clip_cleanups.iter().all(|s| s.loading.is_none()));
        let link = a.clip_cleanups[0].link.clone();
        let (sample, _) = link.source.lock().unwrap().take().unwrap();
        let (sample, range) = (Arc::new(sample), (0, 23999));
        let made = tesla::repair::render(&sample, range, &Default::default(), None, None, &Default::default()).unwrap();
        assert!(tesla::repair::peak(&made.sample) > 1.3);
        assert!(link.submit(made.sample.clone()));
        wait(&mut a, |_| link.applied.load(Ordering::Acquire));
        // The new file holds the tops over full scale; the clip's gain makes room for them.
        let clip = pl::clips(&a.state)[i].clone();
        let channel = a.state.project.channels.last().unwrap().clone();
        assert_eq!(clip.source, ClipSource::Channel(channel.index));
        assert!(channel.name.unwrap().ends_with(" (repaired)"));
        let file = PathBuf::from(channel.sample_path.unwrap());
        let loaded = os_engine::sample::load(&file).unwrap();
        assert!(loaded.left == made.sample.ch[0]);
        assert_eq!(clip.gain(), made.gain);
        assert!(link.message().contains(&format!(", {:.1} dB lower", -20. * made.gain.log10())), "{}", link.message());
        crate::history::undo(&mut a.state);
        assert_eq!(pl::clips(&a.state)[i], original);
        for path in [path, file] {
            std::fs::remove_file(path).unwrap();
        }
    }
    /// Cut at the level first and turned down after, they would look clipped still.
    #[test]
    fn the_playlist_draws_tops_over_full_scale_whole() {
        let draw = |peak: f32, gain: f32| {
            let name = format!("aquila-tops-{}-{peak}.wav", std::process::id());
            let path = std::env::temp_dir().join(name);
            let tone = (0..96000).map(|i| peak * (i as f32 * 0.0005).sin()).collect();
            let sample = Sample::from_channels(48000, vec![tone], Format::Float32);
            std::fs::write(&path, tesla::wav::write(&sample, tesla::wav::Depth::Own)).unwrap();
            let mut a = App::new(None);
            a.state.session.project = crate::locked::Locked::new(crate::app::default_project());
            a.state.z = vec![crate::app::Win::Playlist];
            let i = pl::add_audio_clip(&mut a.state, path.to_str().unwrap(), 0, 0).unwrap();
            pl::arr_mut(&mut a.state).clips[i].set_gain(gain);
            assert!(a.state.playlist.request_wave(path.to_str().unwrap()).is_some());
            let mut c = os_ui::Canvas::new(1280, 800, 1.).unwrap();
            a.paint(&mut c, None);
            std::fs::remove_file(path).unwrap();
            let body = pl::PGeom::new(&a.state, a.pl_grid().unwrap()).body(&pl::clips(&a.state)[i]);
            let (xs, ys) = (body.x as u32..body.right() as u32, body.y as u32..body.bottom() as u32);
            let dots: Vec<_> = ys.flat_map(|y| xs.clone().map(move |x| (x, y))).map(|(x, y)| c.pixmap.pixel(x, y)).collect();
            dots
        };
        let full = draw(0.9, 1.);
        assert!(full == draw(1.8, 0.5));
        assert!(full != draw(1., 0.5));
    }
    #[test]
    fn cleanup_clip_return_isolated_undo_stale_and_saved() {
        let dir = std::env::temp_dir().join(format!("lemon-cleanup-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let original = dir.join("Original.wav");
        let cleaned = dir.join("Cleaned.wav");
        let input = tesla::sample::Sample::from_channels(
            48000,
            vec![vec![0.2; 48000]],
            tesla::sample::Format::Float32,
        );
        let raw = tesla::wav::write(&input, tesla::wav::Depth::Own);
        std::fs::write(&original, &raw).unwrap();
        let mut output = input.clone();
        output.ch[0].fill(0.05);
        std::fs::write(&cleaned, tesla::wav::write(&output, tesla::wav::Depth::Own)).unwrap();
        let mut a = App::new(None);
        a.state.session.project = crate::locked::Locked::new(crate::app::default_project());
        let i = pl::add_audio_clip(&mut a.state, original.to_str().unwrap(), 2, 384).unwrap();
        let mut clip = pl::clips(&a.state)[i].clone();
        clip.window = Some((125., 750.));
        clip.length = 100;
        clip.set_gain(0.7);
        pl::arr_mut(&mut a.state).clips = vec![clip.clone(), clip.clone()];
        let ClipSource::Channel(id) = clip.source else {
            panic!()
        };
        let ch = a
            .state
            .project
            .channels
            .iter_mut()
            .find(|c| c.index == id)
            .unwrap();
        ch.mixer_track = 4;
        let ch = ch.clone();
        let meta = std::fs::metadata(&original).unwrap();
        let target = Target {
            index: 1,
            clips: pl::clips(&a.state).to_vec(),
            channel: ch.clone(),
            arrangement: a.state.project.arrangement_index(),
            path: original.to_str().unwrap().into(),
            stamp: (meta.len(), meta.modified().ok()),
        };
        let before = a.state.project.clone();
        // No louder than before: the clip's gain stays.
        assert_eq!(apply(&mut a.state, &target, &cleaned, (0.2, 0.05)), Ok(1.0));
        let after = a.state.project.clone();
        assert_eq!(pl::clips(&a.state)[0], clip);
        let mut expected = clip;
        expected.source = pl::clips(&a.state)[1].source;
        assert_eq!(pl::clips(&a.state)[1], expected);
        assert_eq!(a.state.project.channels.last().unwrap().mixer_track, 4);
        assert_eq!(
            a.state.project.channels.iter().find(|c| c.index == id),
            Some(&ch)
        );
        assert_eq!(std::fs::read(&original).unwrap(), raw);
        crate::history::undo(&mut a.state);
        assert_eq!(a.state.project.channels, before.channels);
        assert_eq!(a.state.project.arrangements, before.arrangements);
        crate::history::redo(&mut a.state);
        assert_eq!(a.state.project.channels, after.channels);
        assert_eq!(a.state.project.arrangements, after.arrangements);
        assert!(apply(&mut a.state, &target, &cleaned, (0.2, 0.05)).is_err());
        let bytes = os_flp::project::create(&a.state.project)
            .unwrap()
            .to_bytes()
            .unwrap();
        let reopened = os_flp::project::load(&os_flp::FlpFile::parse(&bytes).unwrap()).unwrap();
        assert_eq!(
            reopened.channels.last().unwrap().sample_path,
            a.state.project.channels.last().unwrap().sample_path
        );
        crate::history::undo(&mut a.state);
        // Louder than full scale with the clip's gain of 0.7: turned down to it. Over full scale before: down to that.
        for (peaks, gain) in [((1., 1.6), 1. / 1.6), ((2., 4.), 0.35), ((1., 1.4), 0.7)] {
            let turned = apply(&mut a.state, &target, &cleaned, peaks).unwrap();
            let clip = &pl::clips(&a.state)[1];
            assert!((clip.gain() - gain).abs() < 1e-6 && (turned - gain / 0.7).abs() < 1e-6, "{peaks:?}");
            crate::history::undo(&mut a.state);
            assert_eq!(pl::clips(&a.state)[1].gain(), 0.7);
        }
        pl::arr_mut(&mut a.state).clips.remove(0);
        assert!(
            apply(&mut a.state, &target, &cleaned, (0.2, 0.05)).is_err(),
            "identical remaining clip must not be mistaken for the target"
        );
        for path in [original, cleaned] {
            std::fs::remove_file(path).unwrap();
        }
        let _ = std::fs::remove_dir(dir);
    }
    #[test]
    fn cleanup_loading_return_link_and_visibility() {
        let path =
            std::env::temp_dir().join(format!("lemon-cleanup-link-{}.wav", std::process::id()));
        let sample = tesla::sample::Sample::from_channels(
            48000,
            vec![vec![0.; 4800]],
            tesla::sample::Format::Float32,
        );
        std::fs::write(&path, tesla::wav::write(&sample, tesla::wav::Depth::Own)).unwrap();
        let mut a = App::new(None);
        a.state.session.project = crate::locked::Locked::new(crate::app::default_project());
        a.plugins.effects = crate::plugins::builtin_effects();
        let i = pl::add_audio_clip(&mut a.state, path.to_str().unwrap(), 0, 0).unwrap();
        // One entry, right in the clip's menu.
        for shown in [false, true] {
            crate::settings_file::set_flag(tesla::repair::VISIBILITY, shown);
            let menu = pl::clip_menu(&a.state, i, 0., 0.);
            let own = menu.items.iter().filter(|x| x.cmd == pl::Cmd::CleanupAudio(i)).count();
            assert_eq!(own, usize::from(shown));
        }
        request(&mut a, i);
        wait(&mut a, |a| a.clip_cleanups.iter().all(|s| s.loading.is_none()));
        assert_eq!(a.clip_cleanups.len(), 1);
        assert_eq!(a.clip_cleanups[0].shape, Some((48000, 4800)));
        assert!(a.clip_cleanups[0].link.source.lock().unwrap().is_some());
        let link = a.clip_cleanups[0].link.clone();
        a.reset_hosted();
        assert!(!link.active.load(Ordering::Acquire));
        assert!(!link.submit(Arc::new(sample)));
        assert!(a.clip_cleanups.is_empty());
        std::fs::remove_file(path).unwrap();
    }
}
