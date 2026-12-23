// SPDX-License-Identifier: GPL-3.0-or-later
//! Merge selected placements into a fresh source, preserving other uses of the originals.
use super::{self as pl, Cmd, PItem, PickKind, Popup};
use crate::{
    app::{App, State},
    history::{RackSide, Snap},
};
use os_model::{Clip, ClipSource, ControlPoint, Pattern};
use std::collections::HashSet;

pub const VISIBILITY: &str = "visible_playlist-merge-clips";

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Links {
    First,
    All,
    None,
}

pub(super) fn item(automation: bool) -> PItem {
    if automation {
        PItem::new("Merge automation clips...", Cmd::MergeAutomation(None)).key("Ctrl+Alt+G")
    } else {
        PItem::new("Merge selected clips", Cmd::MergeSelected).key("Ctrl+G")
    }
}

fn link_menu((x, y): (f32, f32)) -> Popup {
    Popup {
        x,
        y,
        items: vec![
            PItem::head("Merged automation"),
            PItem::new(
                "Keep links from leftmost clip",
                Cmd::MergeAutomation(Some(Links::First)),
            ),
            PItem::new("Merge all links", Cmd::MergeAutomation(Some(Links::All))),
            PItem::new("Clear all links", Cmd::MergeAutomation(Some(Links::None))),
            PItem::sep(),
            PItem::new("Cancel", Cmd::Nothing),
        ],
        sub: None,
        scroll: [0; 2],
        cascade: Vec::new(),
    }
}

pub(super) fn run(app: &mut App, automation_only: bool, links: Option<Links>) -> Option<String> {
    let result = merge(app, automation_only, links);
    app.invalidate();
    match result {
        Ok(message) => message,
        Err(error) => Some(error.into()),
    }
}

fn merge(
    app: &mut App,
    automation_only: bool,
    links: Option<Links>,
) -> Result<Option<String>, &'static str> {
    let s = &mut app.state;
    let clips = pl::clips(s);
    let mut selected = s.playlist.sel.clone();
    if selected.iter().any(|&i| i >= clips.len()) {
        return Err("Select the clips again before merging.");
    }
    if automation_only {
        selected.retain(|&i| pl::source_kind(s, clips[i].source) == PickKind::Automation);
    }
    selected.sort_by_key(|&i| (clips[i].position, i));
    selected.dedup();
    if selected.len() < 2 {
        return Err(if automation_only {
            "Select at least two automation clips."
        } else {
            "Select at least two pattern clips or two automation clips."
        });
    }
    let first = &clips[selected[0]];
    let kind = pl::source_kind(s, first.source);
    let mut end = first.position;
    for &i in &selected {
        let c = &clips[i];
        if pl::source_kind(s, c.source) != kind || kind == PickKind::Audio {
            return Err(
                "Select only patterns or only automation. Use Ctrl+Alt+G to merge just the automation.",
            );
        }
        if pl::clip_position_locked(s, c) {
            return Err(pl::CLIP_LOCK_MESSAGE);
        }
        if pl::track_info(s, c.track).is_some_and(|t| t.locked || t.frozen.is_some() || t.folder) {
            return Err("Unlock or unfreeze the selected tracks before merging.");
        }
        if c.muted != first.muted || pl::track_on(s, c.track) != pl::track_on(s, first.track) {
            return Err("Match the mute states of the selected clips and tracks before merging.");
        }
        if c.length == 0 {
            return Err("A selected clip has no duration.");
        }
        end = end.max(
            c.position
                .checked_add(c.length)
                .ok_or("Selection exceeds the song timeline.")?,
        );
    }
    let mut merged = Clip::new(
        first.position,
        end - first.position,
        first.track,
        first.source,
    );
    merged.muted = first.muted;
    merged.color = first.color;
    merged.independent_automation = first.independent_automation;
    if selected.iter().all(|&i| clips[i].group() == first.group()) {
        merged.set_group(first.group());
    }
    if kind == PickKind::Automation {
        let Some(links) = links else {
            s.playlist.popup = Some(link_menu(app.mouse));
            return Ok(None);
        };
        merge_automation(s, &selected, &mut merged, links)?;
    } else {
        merge_patterns(s, &selected, &mut merged)?;
    }
    let count = selected.len();
    let row = merged.track;
    let source = merged.source;
    pl::delete(s, selected);
    let arr = pl::arr_mut(s);
    arr.clips.push(merged);
    s.playlist.sel = vec![arr.clips.len() - 1];
    s.playlist.selected_points = None;
    s.playlist.track = row;
    s.playlist.source = Some(source);
    s.playlist.picker = kind;
    Ok(Some(format!("Merged {count} clips")))
}

fn merge_patterns(
    s: &mut State,
    selected: &[usize],
    merged: &mut Clip,
) -> Result<(), &'static str> {
    let number = crate::patterns::vacant_slot(s).ok_or("No empty pattern slot available.")?;
    let ClipSource::Pattern(first) = merged.source else {
        unreachable!()
    };
    let mut pattern = Pattern {
        number,
        name: Some(format!("{} (merged)", crate::patterns::name_of(s, first))),
        color: merged
            .color
            .or_else(|| s.project.pattern(first).and_then(|p| p.color)),
        ..Default::default()
    };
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
    let start = u64::from(merged.position);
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
        merged.length = merged.length.max(length);
        let position = |tick: u64| {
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
            let Some(at) = position(tick) else {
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
            if let Some(at) = position(u64::from(marker.position)) {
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
    merged
        .position
        .checked_add(merged.length)
        .ok_or("Merged pattern exceeds the song timeline.")?;
    // The scheduler restores the sustain pedal at trims and releases it at clip boundaries.
    for (tick, channel, param, mut value) in
        os_engine::engine::selected_clip_controls(&project, &indices)
    {
        if tick >= u64::from(merged.end()) {
            continue;
        }
        if ControlPoint::curve_cc(param) {
            value &= !ControlPoint::RAMP;
        }
        pattern.controls.push(ControlPoint::new(
            (tick - start) as u32,
            channel as u16,
            param,
            value,
        ));
    }
    pattern.notes.sort_by_key(|n| n.position);
    pattern.controls.sort_by_key(|c| c.position);
    pattern.markers.sort_by_key(|m| m.position);
    pattern.length = Some(merged.length);
    pl::snapshot_with(s, "Merge pattern clips", Snap::pattern_slot(s, number));
    *crate::patterns::pat_mut(s, number) = pattern;
    crate::patterns::select(s, number);
    s.piano.clear_selection();
    merged.source = ClipSource::Pattern(number);
    Ok(())
}

fn merge_automation(
    s: &mut State,
    selected: &[usize],
    merged: &mut Clip,
    links: Links,
) -> Result<(), &'static str> {
    let ClipSource::Channel(first) = merged.source else {
        unreachable!()
    };
    let mut channel = s
        .project
        .channel(first)
        .ok_or("Automation channel is missing.")?
        .clone();
    let id = s
        .project
        .channels
        .iter()
        .map(|ch| ch.index)
        .max()
        .unwrap_or(0)
        .checked_add(1)
        .filter(|&n| n < 0x5000)
        .ok_or("No free automation channel available.")?;
    let mut targets = Vec::new();
    let mut layers = Vec::new();
    for &i in selected {
        let clip = &pl::clips(s)[i];
        let ClipSource::Channel(ch) = clip.source else {
            unreachable!()
        };
        let curve = s
            .project
            .automation(ch)
            .filter(|a| !a.points.is_empty())
            .ok_or("A selected automation curve is empty.")?;
        if links == Links::All || (links == Links::First && i == selected[0]) {
            for &target in &curve.targets {
                if !targets.contains(&target) {
                    targets.push(target);
                }
            }
        }
        layers.push((clip, curve));
    }
    let mut points = crate::recording_merge::merge_placements(&layers, s.project.ppq, merged);
    let first_point = points
        .first_mut()
        .ok_or("The selection contains no automation points.")?;
    first_point.flag = 0;
    let initial = first_point.value;
    let beats = f64::from(merged.length) / f64::from(s.project.ppq.max(1));
    let mut curve = match targets.first() {
        Some(&target) => os_flp::project::new_automation(id, target, initial, beats),
        None => os_flp::project::untargeted_automation(id, initial, beats),
    };
    curve.targets = targets;
    curve.points = points;
    channel.index = id;
    channel.name = Some(pl::unique_channel_name(
        s,
        &format!(
            "{} (merged)",
            channel.name.as_deref().unwrap_or("Automation")
        ),
    ));
    channel.color = merged.color.or(channel.color);
    let rack = RackSide::now(s, s.project.channels.len());
    pl::snapshot_with(s, "Merge automation clips", Snap::Rack(Box::new(rack)));
    s.project.channels.push(channel);
    s.project.automations.push(curve);
    s.playlist.original_values.insert(id, initial);
    let row = merged.track;
    if !merged.independent_automation && s.playlist.automation_views.contains_key(&row) {
        s.playlist.automation_last.insert(row, id);
        s.playlist.automation_views.insert(row, id);
        s.playlist.automation_owners.insert(id, row);
    }
    crate::rack::organize_channels(s);
    merged.source = ClipSource::Channel(id);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use os_model::{AutoPoint, Note, Project, target};
    use winit::keyboard::Key;

    fn session() -> App {
        let mut app = App::new(None);
        app.state.project = crate::app::test_project();
        app.state.z = vec![crate::app::Win::Playlist];
        pl::arr_mut(&mut app.state).clips.clear();
        app.state.history.reset();
        app
    }

    fn check_history(app: &mut App, before: &Project, name: &'static str) {
        let after = app.state.project.clone();
        assert_eq!(crate::history::undo(&mut app.state), Some(name));
        assert_eq!(&app.state.project, before);
        assert_eq!(crate::history::redo(&mut app.state), Some(name));
        assert_eq!(app.state.project, after);
    }

    fn reopen(app: &mut App) -> App {
        let path = std::env::temp_dir().join("merged.mls");
        app.save_to(path.clone());
        assert!(path.exists(), "{:?}", app.state.message);
        let mut reopened = App::new(None);
        reopened.open(path);
        reopened
    }

    fn render(project: &Project) -> Vec<f32> {
        let mut lib = os_engine::SampleLibrary::new(None);
        let pulse: Vec<_> = (0..4800).map(|i| (i as f32 * 0.053).sin() * 0.3).collect();
        let sample = os_engine::sample::Sample {
            rate: 48000,
            left: pulse.clone(),
            right: pulse,
        };
        lib.insert_buffer("merge.wav".into(), std::sync::Arc::new(sample));
        let mut engine =
            os_engine::Engine::new(project, &mut lib, 48000, os_engine::PlayMode::Song);
        engine.render_all(512)
    }

    #[test]
    fn playlist_merge_patterns_shortcut_preserves_playback_and_edits() {
        let mut app = session();
        let p = &mut app.state.project;
        p.channels[0].sample_path = Some("merge.wav".into());
        p.patterns[0].notes = vec![
            Note {
                length: 48,
                ..Note::step(0, 0)
            },
            Note {
                length: 24,
                ..Note::step(0, 72)
            },
        ];
        p.patterns[0].controls = vec![ControlPoint::new(72, 0, ControlPoint::PAN, 6400)];
        p.patterns.push(Pattern {
            number: 2,
            length: Some(96),
            notes: vec![Note {
                length: 24,
                ..Note::step(0, 24)
            }],
            ..Default::default()
        });
        let mut trimmed = Clip::new(48, 96, 2, ClipSource::Pattern(1));
        trimmed.window = Some((24., 120.));
        trimmed.pattern_speed = 1.;
        let mut stretched = Clip::new(240, 192, 3, ClipSource::Pattern(2));
        stretched.window = Some((0., 96.));
        stretched.pattern_speed = 0.5;
        let other = Clip::new(480, 96, 1, ClipSource::Pattern(2));
        pl::arr_mut(&mut app.state).clips = vec![other.clone(), stretched, trimmed];
        app.state.playlist.sel = vec![1, 2, 1];
        let before = app.state.project.clone();
        app.key(&Key::Character("g".into()), true, false);
        assert_eq!(pl::clips(&app.state).len(), 2, "{:?}", app.state.message);
        assert_eq!(app.state.playlist.sel, [1]);
        assert_eq!(pl::clips(&app.state)[0], other);
        let clip = &pl::clips(&app.state)[1];
        assert_eq!((clip.position, clip.length, clip.track), (48, 384, 2));
        let ClipSource::Pattern(n) = clip.source else {
            panic!()
        };
        assert!(n > 2);
        let pattern = app.state.project.pattern(n).unwrap().clone();
        assert_eq!(
            pattern
                .notes
                .iter()
                .map(|n| (n.position, n.length))
                .collect::<Vec<_>>(),
            [(0, 24), (48, 24), (240, 48)]
        );
        assert_eq!(pattern.controls[0].position, 48);
        assert_eq!(app.state.project.patterns[..2], before.patterns);
        let audio = render(&before);
        assert!(audio.iter().any(|v| v.abs() > 0.001));
        let merged = render(&app.state.project);
        assert_eq!(audio.len(), merged.len());
        assert!(audio == merged, "merge changed playback");
        check_history(&mut app, &before, "Merge pattern clips");
        app.state.project.channels[0].sample_path = None;
        let reopened = reopen(&mut app);
        let saved = reopened.state.project.pattern(n).unwrap();
        assert_eq!(saved.notes, pattern.notes);
        assert_eq!(saved.controls, pattern.controls);
        assert_eq!(saved.length, pattern.length);
    }

    fn automation_session() -> App {
        let mut app = session();
        let s = &mut app.state;
        let volume = target::channel(0, target::CHANNEL_VOLUME);
        let pan = target::channel(0, target::CHANNEL_PAN);
        let later = pl::recorded_automation_on_row(s, pan, "Later", 288, 384, 0.2, 3);
        s.project
            .automation_mut(later)
            .unwrap()
            .targets
            .push(volume);
        let early = pl::recorded_automation_on_row(s, volume, "Earlier", 96, 192, 0.5, 2);
        s.project.automation_mut(early).unwrap().points =
            vec![AutoPoint::new(0., 0.), AutoPoint::new(2., 1.)];
        pl::arr_mut(s).clips[1].window = Some((0.5, 1.5));
        s.playlist.sel = vec![0, 1];
        s.history.reset();
        app
    }

    #[test]
    fn playlist_merge_automation_links_gap_undo_and_reopen() {
        for links in [Links::First, Links::All, Links::None] {
            let mut app = automation_session();
            let before = app.state.project.clone();
            app.key(&Key::Character("g".into()), true, true);
            let popup = app.state.playlist.popup.as_ref().expect("link chooser");
            let cmd = popup
                .items
                .iter()
                .find(|i| i.cmd == Cmd::MergeAutomation(Some(links)))
                .unwrap()
                .cmd
                .clone();
            pl::run(&mut app, cmd);
            let s = &app.state;
            assert_eq!(pl::clips(s).len(), 1);
            let clip = &pl::clips(s)[0];
            assert_eq!((clip.position, clip.length, clip.track), (96, 288, 2));
            let ClipSource::Channel(ch) = clip.source else {
                panic!()
            };
            let curve = s.project.automation(ch).unwrap().clone();
            let volume = target::channel(0, target::CHANNEL_VOLUME);
            let pan = target::channel(0, target::CHANNEL_PAN);
            assert_eq!(
                curve.targets,
                match links {
                    Links::First => vec![volume],
                    Links::All => vec![volume, pan],
                    Links::None => vec![],
                }
            );
            for (beat, value) in [(0., 0.25), (0.5, 0.5), (1.5, 0.75), (2., 0.2), (2.5, 0.2)] {
                assert!(
                    (curve.value_at(beat).unwrap() - value).abs() < 1e-5,
                    "{beat}"
                );
            }
            assert_eq!(s.project.automations[..2], before.automations);
            check_history(&mut app, &before, "Merge automation clips");
            let reopened = reopen(&mut app);
            let saved = reopened.state.project.automation(ch).unwrap();
            assert_eq!(saved.targets, curve.targets);
            let mut engine = os_engine::Engine::new(
                &reopened.state.project,
                &mut os_engine::SampleLibrary::default(),
                48000,
                os_engine::PlayMode::Song,
            );
            engine.seek_tick(336);
            engine.next_tick();
            let mut values = Vec::new();
            engine.automation_values(&mut values);
            for raw in [volume, pan] {
                assert_eq!(
                    values
                        .iter()
                        .any(|&(t, value)| t == target::decode(raw) && (value - 0.2).abs() < 1e-5),
                    curve.targets.contains(&raw)
                );
            }
            assert!((saved.value_at(2.5).unwrap() - 0.2).abs() < 1e-5);
        }
    }

    #[test]
    fn playlist_merge_overlap_preserves_other_clips_and_curve_shape() {
        let mut app = automation_session();
        let s = &mut app.state;
        let other = Clip::new(0, 384, 0, ClipSource::Pattern(1));
        let arr = pl::arr_mut(s);
        arr.clips[0].position = 144;
        arr.clips[0].length = 24;
        arr.clips.push(other.clone());
        let ClipSource::Channel(ch) = arr.clips[1].source else {
            panic!()
        };
        s.project.automation_mut(ch).unwrap().points[1].tension = 0.4;
        let original = s.project.automation(ch).unwrap().clone();
        s.playlist.sel.push(2);
        let before = s.project.clone();
        pl::run(&mut app, Cmd::MergeSelected);
        assert_eq!(app.state.project, before);
        let menu = pl::clip_menu(&app.state, 0, 0., 0.);
        let item = menu
            .items
            .iter()
            .find(|item| item.cmd == Cmd::MergeAutomation(None))
            .unwrap();
        pl::run(&mut app, item.cmd.clone());
        pl::run(&mut app, Cmd::MergeAutomation(Some(Links::All)));
        assert_eq!(pl::clips(&app.state)[0], other);
        let ClipSource::Channel(id) = pl::clips(&app.state)[1].source else {
            panic!()
        };
        let result = app.state.project.automation(id).unwrap();
        for tick in 0..96 {
            let beat = tick as f64 / 96.;
            let expected = if (48..72).contains(&tick) {
                0.2
            } else {
                original.value_at(beat + 0.5).unwrap()
            };
            assert!(
                (result.value_at(beat).unwrap() - expected).abs() < 0.00001,
                "tick {tick}"
            );
        }
    }

    #[test]
    fn playlist_merge_pattern_loops_events_and_arranger_indices() {
        let mut app = session();
        let s = &mut app.state;
        let mut pattern = Pattern {
            number: 2,
            length: Some(96),
            ..Default::default()
        };
        pattern.notes.push(Note::step(1, 0));
        pattern.loops = vec![(1, 2)];
        pattern
            .controls
            .push(ControlPoint::new(24, 1, ControlPoint::SUSTAIN, 127));
        s.project.patterns.push(pattern);
        let arr = pl::arr_mut(s);
        arr.clips = vec![
            Clip::new(192, 96, 0, ClipSource::Pattern(2)),
            Clip::new(0, 96, 1, ClipSource::Pattern(2)),
        ];
        let outside = Clip::new(96, 96, 2, ClipSource::Pattern(1));
        arr.timeline.arranger_clips.push(outside.clone());
        s.playlist.sel = vec![0, 1];
        pl::run(&mut app, Cmd::MergeSelected);
        let s = &app.state;
        let pat = s.project.pattern(s.pattern).unwrap();
        assert_eq!(
            pat.notes.iter().map(|n| n.position).collect::<Vec<_>>(),
            [0, 48, 192, 240]
        );
        assert_eq!(
            pat.controls
                .iter()
                .map(|c| (c.position, c.value))
                .collect::<Vec<_>>(),
            [(24, 127), (96, 0), (216, 127)]
        );
        assert_eq!(
            s.project.arrangement().unwrap().timeline.arranger_clips,
            [outside]
        );
    }

    #[test]
    fn playlist_merge_menu_cancel_visibility_and_locked_selection() {
        let mut app = automation_session();
        let before = app.state.project.clone();
        let menu = pl::options_menu(&app.state, 0., 0.);
        let command = menu
            .items
            .iter()
            .flat_map(|i| &i.children)
            .find(|i| i.cmd == Cmd::MergeSelected)
            .unwrap()
            .cmd
            .clone();
        pl::run(&mut app, command);
        assert!(app.state.playlist.popup.is_some());
        app.key(&Key::Named(winit::keyboard::NamedKey::Escape), false, false);
        assert!(app.state.playlist.popup.is_none());
        assert_eq!(app.state.project, before);
        crate::settings_file::set_flag(VISIBILITY, false);
        assert!(
            pl::options_menu(&app.state, 0., 0.)
                .items
                .iter()
                .flat_map(|i| &i.children)
                .all(|i| !matches!(i.cmd, Cmd::MergeSelected | Cmd::MergeAutomation(_)))
        );
        assert_eq!(app.state.project, before);
        crate::settings_file::set_flag(VISIBILITY, true);
        let arr = pl::arr_mut(&mut app.state);
        arr.tracks = (1..=4).map(os_model::PlaylistTrack::new).collect();
        arr.tracks[2].locked = true;
        let locked = app.state.project.clone();
        assert!(
            pl::run(&mut app, Cmd::MergeAutomation(Some(Links::All)))
                .unwrap()
                .contains("Unlock")
        );
        assert_eq!(app.state.project, locked);
    }
}
