// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! What a selection of pattern clips plays, written down as one pattern for the merge commands
//! (`crate::playlist_merge`): the engine's own reading of Channel Rack loops, of trimmed and stretched placements and
//! of the controls held at a clip's start.
use super::{self as pl};
use crate::app::State;
use os_model::{ControlPoint, Pattern};
use std::collections::HashSet;

pub const VISIBILITY: &str = "visible_playlist-merge-clips";

/// What keeps the clips `selected` from being replaced by a merged one.
pub(crate) fn refusal(s: &State, selected: &[usize]) -> Option<&'static str> {
    let clips = pl::clips(s);
    for c in selected.iter().filter_map(|&i| clips.get(i)) {
        if pl::track_info(s, c.track).is_some_and(|t| t.locked || t.frozen.is_some()) {
            return Some("Unlock or unfreeze the selected tracks before merging.");
        }
        if pl::clip_position_locked(s, c) {
            return Some(pl::CLIP_LOCK_MESSAGE);
        }
    }
    None
}

/// The notes, control points and time markers the pattern clips `selected` play, from the first one's position on.
pub(crate) fn pattern(s: &State, selected: &[usize]) -> Result<Pattern, &'static str> {
    let position = selected.iter().filter_map(|&i| pl::clips(s).get(i)).map(|c| c.position).min()
        .ok_or("Select the clips again before merging.")?;
    let mut pattern = Pattern::default();
    let mut end = 0;
    // Use the playback copy so Channel Rack loops and Playlist trim windows follow the engine.
    let mut project = s.project.clone();
    // Arranger has its own clip list. Appending it sorts the Playlist and invalidates selection indices.
    project
        .arrangement_mut()
        .ok_or("No active arrangement.")?
        .timeline
        .arranger_clips
        .clear();
    let mut project = crate::rack::play_project_with(s, project);
    let arr = project.arrangement_mut().ok_or("No active arrangement.")?;
    for &i in selected {
        let clip = &mut arr.clips[i];
        clip.muted = false;
        if let Some(track) = arr.tracks.get_mut(usize::from(clip.track)) {
            track.enabled = true;
        }
    }
    let indices: HashSet<_> = selected.iter().copied().collect();
    let start = u64::from(position);
    let mut count = 0;
    let plays = os_engine::engine::arrangement_pattern_plays(&project);
    // Taking away a later copy must not restart notes in an earlier, unselected placement.
    for pair in plays.windows(2) {
        let (earlier, later) = (pair[0], pair[1]);
        if earlier.pattern == later.pattern
            && earlier.starts_until < earlier.end
            && !indices.contains(&earlier.clip)
            && indices.contains(&later.clip)
        {
            return Err("Include the overlapping earlier copy of this pattern in the selection.");
        }
    }
    for play in plays {
        if !indices.contains(&play.clip) {
            continue;
        }
        count += 1;
        let source = project
            .pattern(play.pattern)
            .ok_or("A selected pattern is missing.")?;
        let length = u32::try_from(play.end - start).map_err(|_| "Merged pattern is too long.")?;
        end = end.max(length);
        let placed = |tick: u64| {
            if tick < play.from || tick >= play.from + play.len {
                return None;
            }
            let song = play.song_tick(tick);
            (song < play.starts_until).then(|| (song - start) as u32)
        };
        for mut note in source.notes.iter().copied() {
            let mut tick = u64::from(note.position);
            if project.play_truncated && tick < play.from {
                let remaining = (tick + u64::from(note.length)).saturating_sub(play.from);
                if remaining == 0 {
                    continue;
                }
                note.length = remaining as u32;
                tick = play.from;
            }
            let Some(at) = placed(tick) else {
                continue;
            };
            note.position = at;
            if note.length > 0 {
                note.length = (f64::from(note.length) / play.rate).round().max(1.) as u32;
                if project.play_truncated {
                    note.length = note.length.min(length - at);
                }
            }
            pattern.notes.push(note);
        }
        for marker in &source.markers {
            if let Some(at) = placed(u64::from(marker.position)) {
                pattern.markers.push(os_model::TimeMarker {
                    position: at,
                    ..marker.clone()
                });
            }
        }
    }
    if count != selected.len() {
        return Err("Separate simultaneous copies of the same pattern before merging.");
    }
    let end = position.checked_add(end).ok_or("Merged pattern exceeds the song timeline.")?;
    // The scheduler restores the sustain pedal at trims and releases it at clip boundaries.
    for (tick, kind, mut value) in
        os_engine::engine::selected_clip_controls(&project, &indices)
    {
        if tick >= u64::from(end) {
            continue;
        }
        let point = ControlPoint { kind, ..ControlPoint::new((tick - start) as u32, 0, ControlPoint::PAN, 0) };
        if ControlPoint::curve_cc(point.param()) {
            value &= !ControlPoint::RAMP;
        }
        pattern.controls.push(ControlPoint { value, ..point });
    }
    pattern.notes.sort_by_key(|n| (n.position, n.channel, n.key));
    pattern.controls.sort_by_key(|c| c.position);
    pattern.markers.sort_by_key(|m| m.position);
    Ok(pattern)
}

#[cfg(test)]
mod tests {
    use crate::app::App;
    use crate::playlist::{self as pl, Cmd};
    use os_model::{Clip, ClipSource, ControlPoint, Note, Pattern, Project};
    use winit::keyboard::Key;

    fn session() -> App {
        let mut app = App::new(None);
        *app.state.session.project = crate::app::test_project();
        app.state.z = vec![crate::app::Win::Playlist];
        pl::arr_mut(&mut app.state).clips.clear();
        app
    }

    /// The project with its ids given, as the commands find it.
    fn settled(app: &mut App) -> Project {
        crate::control_ui::settle_ids(&mut app.state);
        app.state.history.reset();
        (*app.state.session.project).clone()
    }

    fn render(project: &Project) -> Vec<f32> {
        let mut lib = os_engine::SampleLibrary::new(None);
        let pulse: Vec<_> = (0..4800).map(|i| (i as f32 * 0.053).sin() * 0.3).collect();
        let sample = os_engine::sample::Sample { rate: 48000, left: pulse.clone(), right: pulse };
        lib.insert_buffer("merge.wav".into(), std::sync::Arc::new(sample));
        os_engine::Engine::new(project, &mut lib, 48000, os_engine::PlayMode::Song).render_all(512)
    }

    /// A trimmed and a stretched clip merge into a pattern that sounds the same; undo, redo and a saved project keep it.
    #[test]
    fn playlist_merge_patterns_shortcut_preserves_playback_and_edits() {
        let mut app = session();
        {
            let p = &mut *app.state.session.project;
            p.channels[0].sample_path = Some("merge.wav".into());
            p.patterns[0].notes = vec![Note { length: 48, ..Note::step(0, 0) }, Note { length: 24, ..Note::step(0, 72) }];
            p.patterns[0].controls = vec![ControlPoint::new(72, 0, ControlPoint::PAN, 6400)];
            p.patterns.push(Pattern { number: 2, length: Some(96), notes: vec![Note { length: 24, ..Note::step(0, 24) }], ..Default::default() });
        }
        let mut trimmed = Clip::new(48, 96, 2, ClipSource::Pattern(1));
        trimmed.window = Some((24., 120.));
        trimmed.pattern_speed = 1.;
        let mut stretched = Clip::new(240, 192, 3, ClipSource::Pattern(2));
        stretched.window = Some((0., 96.));
        stretched.pattern_speed = 0.5;
        let other = Clip::new(480, 96, 1, ClipSource::Pattern(2));
        pl::arr_mut(&mut app.state).clips = vec![other, stretched, trimmed];
        app.state.playlist.sel = vec![1, 2, 1];
        let before = settled(&mut app);
        app.key(&Key::Character("g".into()), true, false);
        assert_eq!(pl::clips(&app.state).len(), 2, "{:?}", app.state.message);
        let &[merged] = &app.state.playlist.sel[..] else { panic!("the merged clip is selected") };
        let clip = pl::clips(&app.state)[merged].clone();
        assert_eq!((clip.position, clip.length, clip.track), (48, 384, 2));
        let ClipSource::Pattern(n) = clip.source else { panic!() };
        assert!(n > 2);
        let pattern = app.state.project.pattern(n).unwrap().clone();
        assert_eq!(pattern.notes.iter().map(|n| (n.position, n.length)).collect::<Vec<_>>(), [(0, 24), (48, 24), (240, 48)]);
        assert_eq!(pattern.controls[0].position, 48);
        assert_eq!(app.state.project.patterns[..2], before.patterns);
        let audio = render(&before);
        assert!(audio.iter().any(|v| v.abs() > 0.001));
        assert!(audio == render(&app.state.project), "merge changed playback");
        let after = (*app.state.session.project).clone();
        assert_eq!(crate::history::undo(&mut app.state).as_deref(), Some("Merge pattern clips"));
        assert_eq!(*app.state.session.project, before);
        assert_eq!(crate::history::redo(&mut app.state).as_deref(), Some("Merge pattern clips"));
        assert_eq!(*app.state.session.project, after);
        app.state.session.project.channels[0].sample_path = None;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("merged.lmn");
        app.save_to(path.clone());
        assert!(path.exists(), "{:?}", app.state.message);
        let mut reopened = App::new(None);
        reopened.open(path);
        let saved = reopened.state.project.pattern(n).unwrap();
        let shape = |p: &Pattern| p.notes.iter().map(|n| (n.position, n.length, n.key)).collect::<Vec<_>>();
        assert_eq!(shape(saved), shape(&pattern));
        assert_eq!(saved.controls.iter().map(|c| (c.position, c.value)).collect::<Vec<_>>(), pattern.controls.iter().map(|c| (c.position, c.value)).collect::<Vec<_>>());
    }

    #[test]
    fn playlist_merge_pattern_loops_events_and_arranger_indices() {
        let mut app = session();
        let mut pattern = Pattern { number: 2, length: Some(96), ..Default::default() };
        pattern.notes.push(Note::step(1, 0));
        pattern.loops = vec![(1, 2)];
        pattern.controls.push(ControlPoint::new(24, 1, ControlPoint::SUSTAIN, 127));
        app.state.session.project.patterns.push(pattern);
        let outside = Clip::new(96, 96, 2, ClipSource::Pattern(1));
        let arr = pl::arr_mut(&mut app.state);
        arr.clips = vec![Clip::new(192, 96, 0, ClipSource::Pattern(2)), Clip::new(0, 96, 1, ClipSource::Pattern(2))];
        arr.timeline.arranger_clips.push(outside);
        app.state.playlist.sel = vec![0, 1];
        let before = settled(&mut app);
        pl::run(&mut app, Cmd::MergeClips(false));
        let s = &app.state;
        let pat = s.project.pattern(3).expect("the merged pattern");
        assert_eq!(pat.notes.iter().map(|n| n.position).collect::<Vec<_>>(), [0, 48, 192, 240]);
        assert_eq!(pat.controls.iter().map(|c| (c.position, c.value)).collect::<Vec<_>>(), [(24, 127), (96, 0), (216, 127)]);
        assert_eq!(s.project.arrangement().unwrap().timeline.arranger_clips, before.arrangement().unwrap().timeline.arranger_clips);
    }

    /// Locked clips and tracks are left alone; the entries hide with their option.
    #[test]
    fn playlist_merge_menu_visibility_and_locked_selection() {
        let mut app = session();
        pl::arr_mut(&mut app.state).clips = vec![Clip::new(0, 96, 2, ClipSource::Pattern(1)), Clip::new(96, 96, 2, ClipSource::Pattern(1))];
        app.state.playlist.sel = vec![0, 1];
        let merges = |app: &App| pl::options_menu(&app.state, 0., 0.).items.iter().flat_map(|i| &i.children)
            .filter(|i| matches!(i.cmd, Cmd::MergeClips(_) | Cmd::MergeAutomation)).count();
        assert_eq!(merges(&app), 3);
        crate::settings_file::set_flag(super::VISIBILITY, false);
        assert_eq!(merges(&app), 0);
        crate::settings_file::set_flag(super::VISIBILITY, true);
        pl::arr_mut(&mut app.state).tracks[2].locked = true;
        let locked = settled(&mut app);
        assert!(pl::run(&mut app, Cmd::MergeClips(false)).unwrap().contains("Unlock"));
        assert_eq!(*app.state.session.project, locked);
        pl::arr_mut(&mut app.state).tracks[2].locked = false;
        pl::arr_mut(&mut app.state).clips[1].position_locked = true;
        assert!(pl::run(&mut app, Cmd::MergeClips(false)).unwrap().contains("Unlock"));
        assert_eq!(pl::clips(&app.state).len(), 2);
    }
}
