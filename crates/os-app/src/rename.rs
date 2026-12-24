// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Shared name/color editing; explicit color-only menus retain their existing immediate behavior.

use crate::{
    app::State,
    patterns::{BoxTarget, NameBox},
    playlist as pl,
};
use os_model::Rgb;

pub(crate) const COLORS_VISIBLE: &str = "visible_rename-colors";
pub(crate) const AUTO_NAME_VISIBLE: &str = "visible_playlist-auto-name";
const RECENT_COLOR: &str = "rename_recent_color";

fn row_editable(s: &State, row: u16) -> bool {
    !pl::track_info(s, row).is_some_and(|t| t.locked || t.frozen.is_some())
        && crate::playlist_links::name_output(s, row).is_none_or(|n| !crate::mixer::locked(s, n))
}

pub(crate) fn editable(s: &State, target: BoxTarget) -> bool {
    match target {
        BoxTarget::PlaylistTrack(row) => row_editable(s, row),
        BoxTarget::MixerTrack(n) => {
            !crate::mixer::locked(s, n)
                && (0..pl::track_count(s)).all(|row| {
                    crate::playlist_links::name_output(s, row) != Some(n) || row_editable(s, row)
                })
        }
        _ => true,
    }
}

pub(crate) fn colors_editable(s: &State, target: BoxTarget) -> bool {
    match target {
        BoxTarget::PlaylistTrack(row) => {
            !s.playlist.header_selection.contains(&row)
                || s.playlist
                    .header_selection
                    .iter()
                    .all(|&r| row_editable(s, r))
        }
        BoxTarget::MixerTrack(n) => crate::mixer::targets(s, n)
            .iter()
            .all(|&n| !crate::mixer::locked(s, n)),
        _ => true,
    }
}

pub(crate) fn remember_color(c: Rgb) {
    crate::prefs::set_text(RECENT_COLOR, &format!("{:02X}{:02X}{:02X}", c.r, c.g, c.b));
}

fn recent_color() -> Option<Rgb> {
    let c = crate::prefs::text(RECENT_COLOR).and_then(|s| crate::theme_adjust::parse_hex(&s))?;
    Some(Rgb::new((c >> 16) as u8, (c >> 8) as u8, c as u8))
}

pub(crate) fn color(s: &State, b: &NameBox) -> Option<Rgb> {
    b.color.or_else(|| match b.target {
        BoxTarget::Name(n) => s.project.pattern(n).and_then(|p| p.color),
        BoxTarget::MixerTrack(n) => crate::mixer::track(s, n).and_then(|t| t.color),
        BoxTarget::PlaylistTrack(n) => pl::track_info(s, n).and_then(|t| t.color),
        BoxTarget::Rack(crate::rack::RBox::Channel(r)) => {
            s.project.channels.get(r).and_then(|c| c.color)
        }
        BoxTarget::AudioClip(i) => pl::clips(s)
            .get(i)
            .and_then(|c| c.color.or_else(|| pl::clip_tint(s, c.source))),
        _ => None,
    })
}

pub(crate) fn cycle_color(s: &mut State) {
    let Some(b) = s.pat_ui.name_box.as_ref() else {
        return;
    };
    if !matches!(
        b.target,
        BoxTarget::Name(_)
            | BoxTarget::MixerTrack(_)
            | BoxTarget::PlaylistTrack(_)
            | BoxTarget::AudioClip(_)
            | BoxTarget::Rack(crate::rack::RBox::Channel(_))
    ) || (!b.live_color && !crate::workspace_visibility::shown(COLORS_VISIBLE))
    {
        return;
    }
    let previous = color(s, b);
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64)
        ^ b.color_cycle.wrapping_mul(0x9e37_79b9);
    let mut next = (b.color_cycle == 0).then(recent_color).flatten();
    if next.is_none() {
        let mut seed = seed;
        loop {
            let candidate = crate::patterns::random_color(seed);
            if Some(candidate) != previous {
                next = Some(candidate);
                break;
            }
            seed = seed.wrapping_add(1);
        }
    }
    let b = s.pat_ui.name_box.as_mut().unwrap();
    b.color_cycle += 1;
    b.color = next;
    b.palette = false;
    b.custom = None;
    b.hex.cancel();
}

/// Explicit Auto name command: each selected lane derives its own name/color from its first timeline clip.
pub(crate) fn auto_name(s: &mut State, row: u16) -> Option<String> {
    let rows = if s.playlist.header_selection.contains(&row) {
        s.playlist.header_selection.clone()
    } else {
        vec![row]
    };
    let target: Vec<_> = rows
        .into_iter()
        .filter(|&r| row_editable(s, r))
        .filter_map(|row| {
            let clip = pl::clips(s)
                .iter()
                .filter(|c| c.track == row)
                .min_by_key(|c| c.position)?;
            Some((
                row,
                pl::clip_name(s, clip).into_owned(),
                clip.color.or_else(|| pl::clip_tint(s, clip.source)),
            ))
        })
        .collect();
    if target.is_empty() {
        return Some("Auto name: the selected editable tracks contain no clips".into());
    }
    let sequence = s.history.begin_sequence();
    for (row, name, color) in target {
        pl::rename_track(s, row, &name);
        if pl::track_info(s, row).and_then(|t| t.color) != color {
            pl::snapshot_as(s, "Auto name Playlist tracks");
            if let Some(track) = pl::arr_mut(s).tracks.get_mut(usize::from(row)) {
                track.color = color;
            }
        }
    }
    crate::history::end_sequence(s, sequence, "Auto name Playlist tracks");
    s.piano.dirty = true;
    None
}

#[cfg(test)]
mod tests {
    use crate::{
        app::{App, Win},
        patterns::{self, BoxTarget, Hit},
        playlist::RenameFocus,
    };
    use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey};

    fn app() -> App {
        let mut app = App::new(None);
        app.transport.shutdown();
        *app.state.project = crate::app::test_project();
        crate::playlist::arr_mut(&mut app.state);
        app.state.show_browser = false;
        app.state.startup_layout_pending = false;
        app
    }

    fn key(app: &mut App, key: Key) {
        let code = match key {
            Key::Named(NamedKey::F2) => Some(KeyCode::F2),
            _ => None,
        };
        crate::native_key_press(app, &key, code, ModifiersState::empty(), false, false);
    }

    #[test]
    fn rename_dialogs_hold_name_and_color_until_accept_and_undo_both_together() {
        for (window, focus, target) in [
            (
                Win::Playlist,
                RenameFocus::Track,
                BoxTarget::PlaylistTrack(2),
            ),
            (Win::Mixer, RenameFocus::Track, BoxTarget::MixerTrack(3)),
            (Win::PianoRoll, RenameFocus::Pattern, BoxTarget::Name(2)),
            (Win::ChannelRack, RenameFocus::Pattern, BoxTarget::Name(2)),
            (
                Win::ChannelRack,
                RenameFocus::Clips,
                BoxTarget::Rack(crate::rack::RBox::Channel(0)),
            ),
        ] {
            let mut app = app();
            app.state.z = vec![window];
            app.state.playlist.rename_focus = focus;
            app.state.playlist.track = 2;
            app.state.selected_mixer = 3;
            app.state.pattern = 2;
            app.state.selected_channel = 0;
            let original = app.state.project.clone();
            key(&mut app, Key::Named(NamedKey::F2));
            assert_eq!(
                app.state.pat_ui.name_box.as_ref().map(|b| b.target),
                Some(target)
            );
            key(&mut app, Key::Character("Renamed".into()));
            patterns::hit(&mut app.state, Hit::Color);
            patterns::hit(&mut app.state, Hit::Swatch(3));
            assert_eq!(app.state.project.clone(), original);
            key(&mut app, Key::Named(NamedKey::Escape));
            assert!(app.state.pat_ui.name_box.is_none());
            assert_eq!(app.state.project.clone(), original);
            key(&mut app, Key::Named(NamedKey::F2));
            key(&mut app, Key::Character("Renamed".into()));
            patterns::hit(&mut app.state, Hit::Swatch(3));
            key(&mut app, Key::Named(NamedKey::Enter));
            let renamed = app.state.project.clone();
            assert_ne!(renamed, original);
            crate::history::undo(&mut app.state);
            assert_eq!(app.state.project.clone(), original);
            crate::history::redo(&mut app.state);
            assert_eq!(app.state.project.clone(), renamed);
            let file = os_flp::project::create(&renamed).unwrap();
            *app.state.project = os_flp::project::load(&file).unwrap();
            patterns::open_name_box(&mut app.state, target, (200., 200.));
            let b = app.state.pat_ui.name_box.as_ref().unwrap();
            assert_eq!(b.text, "Renamed");
            let c = patterns::SWATCHES[3];
            assert_eq!(
                super::color(&app.state, b),
                Some(os_model::Rgb::new((c >> 16) as u8, (c >> 8) as u8, c as u8))
            );
        }
    }

    #[test]
    fn rack_f2_follows_channel_selection_and_pattern_selector_focus() {
        let mut app = app();
        app.state.z = vec![Win::ChannelRack];
        app.act(crate::app::Action::PatternDirect(2));
        app.act(crate::app::Action::RackSelection(1));
        key(&mut app, Key::Named(NamedKey::F2));
        assert_eq!(
            app.state.pat_ui.name_box.as_ref().unwrap().target,
            BoxTarget::Rack(crate::rack::RBox::Channel(1))
        );
        key(&mut app, Key::Named(NamedKey::Escape));
        app.act(crate::app::Action::PatternDirect(2));
        key(&mut app, Key::Named(NamedKey::F2));
        assert_eq!(
            app.state.pat_ui.name_box.as_ref().unwrap().target,
            BoxTarget::Name(2)
        );
    }

    #[test]
    fn name_only_rename_allows_another_locked_selection_but_group_color_is_atomic() {
        let mut app = app();
        app.state.z = vec![Win::Mixer];
        app.state.selected_mixer = 3;
        app.state.mixer.sel = vec![3, 4];
        crate::mixer::track_mut(&mut app.state, 4)
            .unwrap()
            .edit_locked = true;
        let original = app.state.project.clone();
        key(&mut app, Key::Named(NamedKey::F2));
        key(&mut app, Key::Character("Editable insert".into()));
        key(&mut app, Key::Named(NamedKey::Enter));
        assert_eq!(crate::mixer::name(&app.state, 3), "Editable insert");
        assert_eq!(
            crate::mixer::track(&app.state, 4),
            original.mixer.iter().find(|t| t.index == 4)
        );
        crate::history::undo(&mut app.state);
        assert_eq!(app.state.project, original);
        key(&mut app, Key::Named(NamedKey::F2));
        key(&mut app, Key::Character("Both fields".into()));
        patterns::hit(&mut app.state, Hit::Swatch(3));
        key(&mut app, Key::Named(NamedKey::Enter));
        assert_eq!(app.state.project, original);
        assert!(
            app.state
                .message
                .as_ref()
                .is_some_and(|s| s.contains("Unlock"))
        );
    }

    #[test]
    fn coloring_an_unused_pattern_can_be_cancelled_undone_and_reopened() {
        let mut app = app();
        app.state.z = vec![Win::PianoRoll];
        app.state.pattern = 99;
        let original = app.state.project.clone();
        assert!(app.state.project.pattern(99).is_none());
        key(&mut app, Key::Named(NamedKey::F2));
        patterns::hit(&mut app.state, Hit::Swatch(3));
        key(&mut app, Key::Named(NamedKey::Escape));
        assert_eq!(app.state.project, original);
        key(&mut app, Key::Named(NamedKey::F2));
        patterns::hit(&mut app.state, Hit::Swatch(3));
        key(&mut app, Key::Named(NamedKey::Enter));
        assert!(app.state.project.pattern(99).unwrap().color.is_some());
        let colored = app.state.project.clone();
        crate::history::undo(&mut app.state);
        assert_eq!(app.state.project, original);
        crate::history::redo(&mut app.state);
        assert_eq!(app.state.project, colored);
        let file = os_flp::project::create(&colored).unwrap();
        let reopened = os_flp::project::load(&file).unwrap();
        assert_eq!(
            reopened.pattern(99).unwrap().color,
            colored.pattern(99).unwrap().color
        );
    }

    #[test]
    fn repeated_f2_uses_the_last_accepted_color_then_distinct_random_colors() {
        let mut app = app();
        app.state.z = vec![Win::Playlist];
        app.state.playlist.rename_focus = RenameFocus::Track;
        app.state.playlist.track = 2;
        key(&mut app, Key::Named(NamedKey::F2));
        patterns::hit(&mut app.state, Hit::Swatch(7));
        key(&mut app, Key::Named(NamedKey::Enter));
        let recent = crate::playlist::track_info(&app.state, 2)
            .unwrap()
            .color
            .unwrap();
        app.state.playlist.rename_focus = RenameFocus::Pattern;
        app.state.pattern = 2;
        key(&mut app, Key::Named(NamedKey::F2));
        key(&mut app, Key::Character("Melody".into()));
        let before = app.state.project.clone();
        key(&mut app, Key::Named(NamedKey::F2));
        assert_eq!(
            app.state.pat_ui.name_box.as_ref().unwrap().color,
            Some(recent)
        );
        key(&mut app, Key::Named(NamedKey::F2));
        let random1 = app.state.pat_ui.name_box.as_ref().unwrap().color.unwrap();
        assert_ne!(random1, recent);
        key(&mut app, Key::Named(NamedKey::F2));
        let b = app.state.pat_ui.name_box.as_ref().unwrap();
        let random2 = b.color.unwrap();
        assert_ne!(random2, random1);
        assert_eq!(b.text, "Melody");
        assert_eq!(app.state.project.clone(), before);
        key(&mut app, Key::Named(NamedKey::Enter));
        assert_eq!(app.state.project.pattern(2).unwrap().color, Some(random2));
        assert_eq!(super::recent_color(), Some(random2));
        crate::history::undo(&mut app.state);
        assert_eq!(app.state.project.clone(), before);
    }

    #[test]
    fn auto_name_uses_each_tracks_first_timeline_clip_and_preserves_clips_and_links() {
        use crate::playlist::{self as pl, Cmd};
        use os_model::{Clip, ClipSource, Rgb};
        let mut app = app();
        app.state.z = vec![Win::Playlist];
        crate::prefs::set_check(&crate::prefs::DETACHED_NAMES, true);
        app.state.project.patterns[0].name = Some("Intro".into());
        let first = Clip::new(0, 384, 2, ClipSource::Pattern(1));
        let mut first = first;
        first.color = Some(Rgb::new(24, 150, 210));
        let mut audio = Clip::new(
            0,
            384,
            3,
            ClipSource::Channel(app.state.project.channels[0].index),
        );
        audio.name = Some("Recorded vocal".into());
        audio.color = Some(Rgb::new(150, 24, 210));
        pl::arr_mut(&mut app.state).clips =
            vec![Clip::new(900, 384, 2, ClipSource::Pattern(2)), audio, first];
        app.state.playlist.header_selection = vec![2, 3, 4];
        let original = app.state.project.clone();
        let clips = pl::clips(&app.state).to_vec();
        let empty = pl::track_info(&app.state, 4).cloned();
        let menu = pl::track_menu(&app.state, 2, 100., 160.);
        let i = menu
            .items
            .iter()
            .position(|i| i.cmd == Cmd::TrackAutoName(2))
            .unwrap();
        app.state.playlist.popup = Some(menu);
        app.act(crate::app::Action::PlPopup(i));
        assert_eq!(pl::track_name(&app.state, 2), "Intro");
        assert_eq!(pl::track_name(&app.state, 3), "Recorded vocal");
        assert_eq!(crate::mixer::name(&app.state, 3), "Intro");
        assert_eq!(crate::mixer::name(&app.state, 4), "Recorded vocal");
        assert_eq!(
            pl::track_info(&app.state, 2).unwrap().color,
            Some(Rgb::new(24, 150, 210))
        );
        assert_eq!(
            pl::track_info(&app.state, 3).unwrap().color,
            Some(Rgb::new(150, 24, 210))
        );
        assert_eq!(pl::track_info(&app.state, 4), empty.as_ref());
        assert_eq!(pl::clips(&app.state), clips);
        let renamed = app.state.project.clone();
        crate::history::undo(&mut app.state);
        assert_eq!(app.state.project.clone(), original);
        crate::history::redo(&mut app.state);
        assert_eq!(app.state.project.clone(), renamed);
        let file = os_flp::project::create(&renamed).unwrap();
        *app.state.project = os_flp::project::load(&file).unwrap();
        assert_eq!(pl::track_name(&app.state, 3), "Recorded vocal");
        let before = app.state.project.clone();
        pl::arr_mut(&mut app.state).tracks[2].locked = true;
        app.state.playlist.header_selection = vec![2];
        let locked = app.state.project.clone();
        assert!(super::auto_name(&mut app.state, 2).is_some());
        assert_eq!(app.state.project.clone(), locked);
        pl::arr_mut(&mut app.state).tracks[2].locked = false;
        assert_eq!(app.state.project.clone(), before);
        crate::workspace_visibility::toggle(super::AUTO_NAME_VISIBLE);
        assert!(
            !pl::track_menu(&app.state, 2, 100., 160.)
                .items
                .iter()
                .any(|i| i.cmd == Cmd::TrackAutoName(2))
        );
    }

    #[test]
    fn hiding_rename_colors_keeps_text_editing_and_existing_color_commands() {
        let mut app = app();
        app.state.z = vec![Win::Playlist];
        crate::workspace_visibility::toggle(super::COLORS_VISIBLE);
        patterns::open_name_box(&mut app.state, BoxTarget::PlaylistTrack(2), (200., 200.));
        let mut canvas = os_ui::Canvas::new(1400, 900, 1.).unwrap();
        app.paint(&mut canvas, None);
        assert!(
            !app.hits
                .iter()
                .any(|h| h.action == crate::app::Action::Pat(Hit::Color))
        );
        key(&mut app, Key::Named(NamedKey::F2));
        assert!(app.state.pat_ui.name_box.as_ref().unwrap().color.is_none());
        key(&mut app, Key::Character("Hidden color control".into()));
        key(&mut app, Key::Named(NamedKey::Enter));
        assert_eq!(
            crate::playlist::track_name(&app.state, 2),
            "Hidden color control"
        );
        crate::playlist::run(&mut app, crate::playlist::Cmd::TrackCustomColor(2));
        assert!(app.state.pat_ui.name_box.as_ref().unwrap().live_color);
        app.paint(&mut canvas, None);
        assert!(
            app.hits
                .iter()
                .any(|h| h.action == crate::app::Action::Pat(Hit::Color))
        );
        patterns::hit(&mut app.state, Hit::Swatch(4));
        assert!(
            crate::playlist::track_info(&app.state, 2)
                .unwrap()
                .color
                .is_some()
        );
        key(&mut app, Key::Named(NamedKey::Escape));
        crate::workspace_visibility::toggle(super::COLORS_VISIBLE);
        patterns::open_name_box(&mut app.state, BoxTarget::PlaylistTrack(2), (200., 200.));
        app.paint(&mut canvas, None);
        assert!(
            app.hits
                .iter()
                .any(|h| h.action == crate::app::Action::Pat(Hit::Color))
        );
    }
}
