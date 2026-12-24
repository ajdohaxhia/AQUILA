// SPDX-License-Identifier: GPL-3.0-or-later

use super::{self as pl, PickKind};
use crate::{
    app::{App, State},
    export, pattern_render,
};
use os_model::{Clip, ClipSource, MixerTrack, PlaylistTrackMode, Project};
use std::path::{Path, PathBuf};

const NAME: &str = "Consolidate Playlist selection";
const MASTER: &str = "Bounce Master mix to Playlist";
pub(crate) const MASTER_VISIBILITY: &str = "visible_playlist-master-bounce";

#[derive(Debug)]
pub(crate) struct Pending {
    source: Project,
    clips: Vec<usize>,
    start: u32,
    end: u32,
    row: u16,
    master: bool,
    /// The file made to hold the render's number (`claim`).
    claimed: Option<PathBuf>,
}

/// Where a render of the selection goes: `Rendered` in the project's data folder, else beside the project file.
fn output_folder(s: &State) -> PathBuf {
    crate::data_folder::folder(s).map_or_else(|| pl::render_dir(s), |dir| dir.join(pattern_render::FOLDER))
}

/// The first free `Consolidated N.wav` in `dir`, created empty for the render to write into. A clip may still play
/// any earlier render, so the number is never taken from a count of the folder (a deleted render leaves a gap that
/// count lands on); the file is created only if it is not there, which also keeps two renders into the same folder at
/// once (two projects, two AQUILAs) apart.
fn claim(dir: &Path) -> std::io::Result<PathBuf> {
    let mut n = 1u32;
    loop {
        let path = dir.join(format!("Consolidated {n}.wav"));
        match std::fs::File::create_new(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < u32::MAX => n += 1,
            Err(e) => return Err(e),
        }
    }
}

/// A claimed file nothing was written into goes, so it does not take a number.
fn release(claimed: Option<PathBuf>) {
    if let Some(file) = claimed && std::fs::metadata(&file).is_ok_and(|m| m.len() == 0) {
        let _ = std::fs::remove_file(file);
    }
}

fn prepare(s: &State) -> Result<(Project, Pending), String> {
    let source = pl::clips(s);
    let audible = |clip: &os_model::Clip| {
        !clip.muted
            && pl::track_on(s, clip.track)
            && pl::source_kind(s, clip.source) != PickKind::Automation
    };
    let active_range = pl::active_consolidation_range(s);
    let span = active_range.or_else(|| s.playlist.sel.is_empty().then_some(s.project.playlist_loop).flatten());
    let (clips, start, end): (Vec<usize>, _, _) = if let Some((start, end)) = span.filter(|(a, b)| a < b) {
        let all_in_range = s.playlist.sel.is_empty() && (active_range.is_none()
            || !crate::workspace_visibility::shown("visible_playlist-select-range-clips"));
        let selected: std::collections::HashSet<_> = s.playlist.sel.iter().copied().collect();
        let indices = source
            .iter()
            .enumerate()
        .filter(|(i, clip)| (all_in_range || selected.contains(i))
            && audible(clip) && clip.position < end && clip.end() > start)
            .map(|(i, _)| i)
            .collect();
        (indices, start, end)
    } else {
        // A saved playback loop does not limit a later, separate clip selection.
        if s.playlist.sel.is_empty() { return Err("Select clips or a time range first.".into()); }
        let mut indices: Vec<_> = s
            .playlist
            .sel
            .iter()
            .copied()
            .filter(|&i| source.get(i).is_some_and(audible))
            .collect();
        indices.sort_unstable();
        indices.dedup();
        let start = indices
            .iter()
            .map(|&i| source[i].position)
            .min()
            .unwrap_or(0);
        let end = indices.iter().map(|&i| source[i].end()).max().unwrap_or(0);
        (indices, start, end)
    };
    if clips.is_empty() || start >= end {
        return Err("The selection contains no audible audio or pattern clips.".into());
    }
    if clips
        .iter()
        .any(|&i| pl::track_info(s, source[i].track).is_some_and(|track| track.locked))
    {
        return Err("Unlock the selected tracks before consolidating.".into());
    }
    let row = destination(s, start, end)?;

    let mut render = crate::rack::play_project(s);
    let arr = render
        .arrangement_mut()
        .ok_or("There is no Playlist to render.")?;
    // Stay on the song timeline so arrangement automation and tempo retain their original timing.
    arr.clips = source
        .iter()
        .enumerate()
        .filter(|(i, clip)| {
            clips.binary_search(i).is_ok()
                || pl::source_kind(s, clip.source) == PickKind::Automation
                    && !clip.muted
                    && pl::track_on(s, clip.track)
        })
        .map(|(_, clip)| clip.clone())
        .collect();
    for track in &mut arr.tracks {
        track.frozen = None;
    }
    // The resulting clip plays through the live Master. Bake insert and bus processing once.
    if let Some(master) = render.mixer.iter_mut().find(|track| track.index == 0) {
        *master = MixerTrack::new(0);
        master.strip_bypassed = true;
    }
    let keep = |target| crate::channel_bounce::mixer_target(target) != Some(0);
    for automation in &mut render.automations {
        automation.targets.retain(|&target| keep(target));
    }
    for pattern in &mut render.patterns {
        pattern.controls.retain(|point| keep(point.kind));
    }
    render.init_controls.retain(|point| keep(point.target));
    render.peak_links.retain(|link| link.source != 0);

    Ok((
        render,
        Pending {
            source: s.project.clone(),
            clips,
            start,
            end,
            row,
            master: false,
            claimed: None,
        },
    ))
}

fn destination(s: &State, start: u32, end: u32) -> Result<u16, String> {
    if s.project.channels.iter().any(|c| c.index == u16::MAX) {
        return Err("The project has reached its channel limit.".into());
    }
    let after = pl::track_after_used(s);
    (after..pl::TRACKS).chain(0..after)
        .find(|&row| {
            pl::track_info(s, row).is_none_or(|track| {
                track.enabled && !track.locked && !track.folder && !track.grouped
                    && track.comp.is_none() && track.frozen.is_none()
                    && matches!(track.mode, PlaylistTrackMode::Legacy | PlaylistTrackMode::Free)
            }) && !s.mixer.recording.live.iter().any(|recording| recording.row == row)
                && !pl::clips(s).iter().any(|clip| clip.track == row && clip.position < end && clip.end() > start)
                && !s.playlist.automation_views.contains_key(&row)
        })
        .ok_or_else(|| "There is no available Playlist row for the rendered audio.".into())
}

fn prepare_master(s: &State) -> Result<(Project, Pending), String> {
    let project = crate::rack::play_project(s);
    let arrangement = project.arrangement().ok_or("There is no Playlist to render.")?;
    let (start, end) = pl::active_consolidation_range(s).unwrap_or_else(|| {
        (0, arrangement.clips.iter().map(Clip::end).max().unwrap_or(0))
    });
    if start >= end {
        return Err("Add audio or patterns to the Playlist first.".into());
    }
    Ok((project, Pending {
        source: s.project.clone(),
        clips: Vec::new(),
        start,
        end,
        row: destination(s, start, end)?,
        master: true,
        claimed: None,
    }))
}

pub(super) fn start(app: &mut App, master: bool) -> Result<(), String> {
    if app.export.is_some()
        || app.mix_assistant.busy()
        || app.state.playlist.vocal.pending_output.is_some()
    {
        return Err("Wait for the current render to finish.".into());
    }
    if crate::audio_edits::pending(&app.state.project)
        || crate::plugins::sampler_loads_pending(&app.state)
    {
        return Ok(defer(app, master));
    }
    crate::clip_effects::normalize(app)?;
    let (render, mut pending) = if master { prepare_master(&app.state)? } else { prepare(&app.state)? };
    if !crate::plugins::prepare_sampler_playback(&render) {
        return Ok(defer(app, master));
    }
    let folder = output_folder(&app.state);
    std::fs::create_dir_all(&folder)
        .map_err(|e| format!("Cannot create {}: {e}", folder.display()))?;
    let name = if master { pattern_render::file_stem(&folder, "Master Mix") } else {
        let file = claim(&folder).map_err(|e| format!("Cannot write to {}: {e}", folder.display()))?;
        let name = file.file_stem().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        pending.claimed = Some(file);
        name
    };
    let mut job = pattern_render::job(&app.state, &folder, &name);
    job.span = Some((u64::from(pending.start), u64::from(pending.end)));
    job.warm_up_selection = true;
    job.options.tail = export::Tail::Cut;
    job.options.master_fx = master;
    app.start_project_export(render, job, true);
    if app.export.is_some() {
        app.consolidation = Some(pending);
    } else {
        release(pending.claimed);
        if app.state.playlist.vocal.pending_output.is_some() {
            defer(app, master);
        }
    }
    Ok(())
}

fn defer(app: &mut App, master: bool) {
    let s = &mut app.state;
    use crate::audio_edits::Output;
    s.playlist.vocal.pending_output = Some(if master {
        Output::MasterBounce(s.project.clone(), pl::active_consolidation_range(s))
    } else {
        Output::Consolidate(s.project.clone(), s.playlist.sel.clone(), s.project.playlist_loop)
    });
    s.message = Some("Preparing current audio edits and samples before rendering...".into());
}

fn place(s: &mut State, pending: Pending, file: &Path) -> Result<String, String> {
    if s.project != pending.source {
        return Err("The project changed during rendering. The WAV was saved without changing the Playlist.".into());
    }
    let path = file.to_str().ok_or("The render path could not be read.")?;
    let sample = os_engine::sample::load_shared(file)
        .map_err(|e| format!("The rendered file could not be opened: {e}"))?;
    let samples = || sample.left.iter().chain(&sample.right);
    if samples().any(|v| !v.is_finite())
        || !samples().any(|v| *v != 0.)
        || s.playlist.wave(path).is_none()
    {
        return Err(
            "The render produced no usable audio. The original clips were preserved.".into(),
        );
    }
    let stem = file
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or("Consolidated");
    let title = pl::unique_channel_name(s, stem);
    crate::playlist_links::snapshot(s, if pending.master { MASTER } else { NAME });
    let channel = pattern_render::add_channel(s, path, s.pattern);
    let rendered = s.project.channels.last_mut().expect("new audio channel");
    rendered.name = Some(title);
    rendered.misc.main_pitch = false;
    let mut clip = Clip::new(
        pending.start,
        pending.end - pending.start,
        pending.row,
        ClipSource::Channel(channel),
    );
    // Keep the live mix playing without summing it with the rendered Master.
    clip.muted = pending.master;
    let added = pl::push_placement(s, clip, false);
    s.playlist.track = pending.row;
    s.playlist.sel = vec![added];
    for i in pending.clips {
        let mut inner = i;
        if pl::clips(s)[i].position < pending.start {
            inner = pl::split_at(s, i, pending.start);
        }
        if pl::clips(s)[inner].end() > pending.end {
            pl::split_at(s, inner, pending.end);
        }
        pl::arr_mut(s).clips[inner].muted = true;
    }
    s.piano.dirty = true;
    Ok(format!(
        "{} {}",
        if pending.master { "Added a muted Master mix clip from" } else { "Consolidated to" },
        file.display()
    ))
}

impl App {
    pub(crate) fn consolidation_done(
        &mut self,
        pending: Pending,
        result: Result<(f64, Vec<PathBuf>), String>,
    ) {
        let action = if pending.master { MASTER } else { NAME };
        let claimed = pending.claimed.clone();
        self.state.message = Some(
            match result.and_then(|(_, files)| {
                let file = files.first().ok_or("No audio file was written.")?;
                place(&mut self.state, pending, file)
            }) {
                Ok(msg) => msg,
                Err(err) => format!("{action}: {err}"),
            },
        );
        release(claimed);
        self.invalidate();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use os_model::Note;
    use std::{
        sync::{Arc, Mutex},
        time::{Duration, Instant},
    };

    struct Tone(bool);

    impl os_engine::Instrument for Tone {
        fn note_on(&mut self, _: u32, _: u8, _: f32) {
            self.0 = true;
        }
        fn note_off(&mut self, _: u32, _: u8) {
            self.0 = false;
        }
        fn reset(&mut self) {
            self.0 = false;
        }
        fn process(&mut self, _: u32, left: &mut [f32], right: &mut [f32]) {
            left.fill(if self.0 { 0.1 } else { 0.0 });
            right.copy_from_slice(left);
        }
    }

    fn session(dir: &Path) -> App {
        let mut app = App::new(None);
        *app.state.project = crate::app::test_project();
        app.state.tempo = 120.;
        app.state.z = vec![crate::app::Win::Playlist];
        app.state.project.data_folder = Some(os_model::DataFolder {
            choice: os_model::DataFolder::SPECIFIED,
            folder: crate::data_folder::folder_text(dir),
        });
        let ch = &mut app.state.project.channels[0];
        ch.kind = os_model::ChannelKind::Plugin;
        ch.plugin = Some("Test hosted instrument".into());
        ch.mixer_track = 1;
        let id = ch.index;
        app.state.project.patterns[0].notes = vec![Note {
            length: 60,
            ..Note::step(id, 0)
        }];
        app.transport
            .set_instruments(vec![(0, Arc::new(Mutex::new(Tone(false))))]);
        app
    }

    fn finish(app: &mut App) {
        let time = Instant::now();
        while app.export.is_some() {
            assert!(time.elapsed() < Duration::from_secs(60), "render timed out");
            app.export_tick();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.consolidation.is_none());
    }

    #[test]
    fn master_bounce_renders_master_gain_at_the_selected_time_without_changing_sources() {
        let dir = std::env::temp_dir().join("master-mix-bounce");
        let mut app = session(&dir);
        pl::arr_mut(&mut app.state).clips = vec![Clip::new(192, 96, 0, ClipSource::Pattern(1))];
        app.state.project.playlist_loop = Some((204, 288));
        app.state.playlist.consolidation_range = Some((app.state.project.arrangement().unwrap().number, (204, 288)));
        let bounce = |app: &mut App, gain| {
            crate::mixer::track_mut(&mut app.state, 0).unwrap().volume = Some(gain);
            let before = app.state.project.clone();
            let message = pl::run(app, pl::Cmd::MasterBounce);
            assert!(app.consolidation.is_some(), "{message:?}");
            finish(app);
            let clips = pl::clips(&app.state);
            assert_eq!(clips.len(), 2, "{:?}", app.state.message);
            assert_eq!(clips[0], before.arrangement().unwrap().clips[0]);
            assert!(clips[1].muted);
            assert_eq!((clips[1].position, clips[1].length), (204, 84));
            let path = app.state.project.channels.last().unwrap().sample_path.as_ref().unwrap();
            let wave = os_engine::sample::load_shared(Path::new(path)).unwrap();
            assert!(wave.left.first().unwrap().abs() > 0.0001);
            let after = app.state.project.clone();
            crate::history::undo(&mut app.state).unwrap();
            assert_eq!(app.state.project, before);
            crate::history::redo(&mut app.state).unwrap();
            assert_eq!(app.state.project, after);
            crate::history::undo(&mut app.state).unwrap();
            wave.left.iter().map(|v| v.abs()).fold(0., f32::max)
        };
        assert!(bounce(&mut app, 0.8) > 2. * bounce(&mut app, 0.4));
    }

    #[test]
    fn playlist_consolidation_shortcut_renders_hosted_patterns_and_keeps_gaps() {
        let dir = std::env::temp_dir().join("consolidation-hosted");
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = session(&dir);
        pl::arr_mut(&mut app.state).clips = vec![
            Clip::new(192, 96, 0, ClipSource::Pattern(1)),
            Clip::new(384, 96, 1, ClipSource::Pattern(1)),
            Clip::new(310, 64, 2, ClipSource::Pattern(1)),
        ];
        app.state.playlist.sel = vec![0, 1];
        app.state.project.playlist_loop = Some((0, 48));
        crate::prefs::set_check(&crate::prefs::DETACHED_DROPS, true);
        let before = app.state.project.clone();
        let (render, pending) = prepare(&app.state).unwrap();
        let mut library = os_engine::SampleLibrary::new(None);
        let mut legacy =
            os_engine::Engine::new(&render, &mut library, 44100, os_engine::PlayMode::Song);
        legacy.set_span(u64::from(pending.start), u64::from(pending.end));
        assert!(
            legacy.render_all(512).iter().all(|v| *v == 0.),
            "the former bare engine loses hosted audio"
        );

        app.key(&winit::keyboard::Key::Character("c".into()), true, true);
        assert!(app.export.is_some(), "{:?}", app.state.message);
        assert_eq!(app.state.project, before);
        finish(&mut app);
        let clips = pl::clips(&app.state);
        assert_eq!(clips.len(), 4, "{:?}", app.state.message);
        assert_eq!(
            clips.iter().map(|c| c.muted).collect::<Vec<_>>(),
            [true, true, false, false]
        );
        assert_eq!(
            (clips[3].position, clips[3].length, clips[3].track),
            (192, 288, 3)
        );
        let source = app.state.project.channels.last().unwrap();
        let sample =
            os_engine::sample::load(Path::new(source.sample_path.as_deref().unwrap())).unwrap();
        let beat = sample.rate as usize / 2;
        assert_eq!(sample.frames(), beat * 3);
        assert!(sample.left[0..beat / 3].iter().any(|v| v.abs() > 0.01));
        assert!(
            sample.left[beat..beat + beat / 2]
                .iter()
                .all(|v| v.abs() < 0.00001)
        );
        assert!(
            sample.left[2 * beat..2 * beat + beat / 3]
                .iter()
                .any(|v| v.abs() > 0.01)
        );
        assert_eq!(source.mixer_track, 0);
        let after = app.state.project.clone();
        assert_eq!(crate::history::undo(&mut app.state).as_deref(), Some(NAME));
        assert_eq!(app.state.project, before);
        assert_eq!(crate::history::redo(&mut app.state).as_deref(), Some(NAME));
        assert_eq!(app.state.project, after);

        let file = dir.join("consolidated.lmn");
        app.save_to(file.clone());
        let mut reopened = App::new(None);
        reopened.open(file);
        assert_eq!(pl::clips(&reopened.state).len(), 4);
        let audio = pl::clips(&reopened.state)
            .iter()
            .find(|clip| matches!(clip.source, ClipSource::Channel(_)))
            .unwrap();
        assert_eq!(
            (audio.position, audio.length, audio.track, audio.muted),
            (192, 288, 3, false)
        );
        assert_eq!(
            pl::clips(&reopened.state)
                .iter()
                .filter(|clip| clip.muted)
                .count(),
            2
        );
    }

    #[test]
    fn playlist_consolidation_preserves_originals_on_failure_and_outside_time_range() {
        let dir = std::env::temp_dir().join("consolidation-range");
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = session(&dir);
        pl::arr_mut(&mut app.state).clips = vec![Clip::new(0, 384, 0, ClipSource::Pattern(1))];
        app.state.project.playlist_loop = Some((96, 192));
        let before = app.state.project.clone();
        let history = app.state.history.done();
        let (_, pending) = prepare(&app.state).unwrap();
        let missing = dir.join("missing.wav");
        assert!(place(&mut app.state, pending, &missing).is_err());
        assert_eq!(app.state.project, before);
        assert_eq!(app.state.history.done(), history);

        let file = dir.join("output.wav");
        os_engine::wav::write_f32_stereo(
            &mut std::fs::File::create(&file).unwrap(),
            44100,
            &vec![0.1; 44100],
        )
        .unwrap();
        let (_, pending) = prepare(&app.state).unwrap();
        app.state.project.arrangement_mut().unwrap().tracks[0].name = Some("New track name".into());
        assert!(place(&mut app.state, pending, &file).is_err());
        assert_eq!(app.state.history.done(), history);
        *app.state.project = before.clone();
        let (_, pending) = prepare(&app.state).unwrap();
        place(&mut app.state, pending, &file).unwrap();
        let mut patterns: Vec<_> = pl::clips(&app.state)
            .iter()
            .filter(|c| c.source == ClipSource::Pattern(1))
            .map(|c| (c.position, c.length, c.muted))
            .collect();
        patterns.sort_unstable();
        assert_eq!(
            patterns,
            [(0, 96, false), (96, 96, true), (192, 192, false)]
        );
        assert_eq!(app.state.history.done(), history + 1);
        crate::history::undo(&mut app.state).unwrap();
        assert_eq!(app.state.project, before);
    }

    #[test]
    fn playlist_ruler_selection_consolidates_only_the_chosen_clips_inside_the_range() {
        use crate::app::Action;
        let dir = std::env::temp_dir().join("ruler-consolidation");
        let mut app = session(&dir);
        app.state.startup_layout_pending = false;
        app.state.show_browser = false;
        app.state.playlist.snap = crate::snap::EditorSnap::Grid(pl::Snap::None);
        pl::arr_mut(&mut app.state).clips = vec![
            Clip::new(0, 384, 0, ClipSource::Pattern(1)),
            Clip::new(24, 288, 1, ClipSource::Pattern(1)),
            Clip::new(192, 96, 2, ClipSource::Pattern(1)),
        ];
        app.state.playlist.sel = vec![2];
        let mut canvas = os_ui::Canvas::new(1440, 900, 1.).unwrap();
        app.paint(&mut canvas, None);
        let grid = app.pl_grid().unwrap();
        let geom = pl::PGeom::new(&app.state, grid);
        let (start, end) = (geom.x_of(12.), geom.x_of(192.));
        let to_remove = geom.clip_rect(&pl::clips(&app.state)[1]);
        let ruler = app.hits.iter().find(|h| h.action == Action::PlRuler).unwrap().rect;
        app.mouse_move(start, ruler.cy());
        app.mouse_down_right();
        app.mouse_move(end, ruler.cy());
        app.mouse_up();
        assert_eq!(app.state.project.playlist_loop, Some((12, 192)));
        assert_eq!(app.state.playlist.sel, [0, 1]);
        app.paint(&mut canvas, None);
        app.ctrl = true;
        app.mouse_move(to_remove.cx(), to_remove.cy());
        app.mouse_down();
        app.mouse_up();
        app.ctrl = false;
        assert_eq!(app.state.playlist.sel, [0]);
        let (render, pending) = prepare(&app.state).unwrap();
        assert_eq!((pending.start, pending.end, pending.clips.as_slice()), (12, 192, &[0][..]));
        assert_eq!(render.arrangement().unwrap().clips.len(), 1);
        let before = app.state.project.clone();
        assert!(!pl::consolidate(&mut app).starts_with("Consolidate:"));
        assert!(app.consolidation.is_some());
        finish(&mut app);
        let audio = pl::clips(&app.state).iter().find(|clip| matches!(clip.source, ClipSource::Channel(_)))
            .unwrap_or_else(|| panic!("Consolidation did not add audio: {:?}", app.state.message));
        assert_eq!((audio.position, audio.length), (12, 180));
        let ClipSource::Channel(index) = audio.source else { unreachable!() };
        let path = app.state.project.channels.iter().find(|ch| ch.index == index).unwrap().sample_path.as_ref().unwrap();
        let wave = os_engine::sample::load_shared(Path::new(path)).unwrap();
        let frames = (f64::from(wave.rate) * 90. / f64::from(app.state.project.ppq)).round() as usize;
        assert!(wave.left.len().abs_diff(frames) <= 1, "{} vs {frames}", wave.left.len());
        assert!(wave.left[0].abs() > 0.01, "the already-sounding note is audible at the range boundary");
        assert!(!pl::clips(&app.state)[1].muted);
        crate::history::undo(&mut app.state).unwrap();
        assert_eq!(app.state.project, before);
    }
}
