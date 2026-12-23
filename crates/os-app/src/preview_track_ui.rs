// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

<<<<<<< HEAD:crates/os-app/src/preview_track_ui.rs
//! The interface's side of `crate::preview_track` (step 9: the session's side stays there).
||||||| 1e1823b5:crates/os-app/src/preview_track.rs
//! Audio ▸ Mixer ▸ Browser preview track (`prefs::BROWSER_PREVIEW_TRACK`): the browser's previews enter the open
//! project's mixer at the chosen insert track, as a channel routed there would, and reach the master through that
//! track's routing, so its effects, volume and pan apply. "---" (the default) and a track the open project lacks play
//! the preview straight into a master of its own, as before.
//!
//! The preview plays on its own stream (`Transport::preview_for`), which hosts no plugin instance (one instance must
//! not be processed by two streams): the effects the engine runs itself apply, hosted effect plugins in the slots on
//! the way are passed by, dry. The preview stream lights no mixer meter.
// spec: ui/settings-choices.md "Mixer: Browser preview track"
=======
//! Resolve the Browser preview input to the selected insert, with Master as the default.
// spec: ui/settings-choices.md "Mixer: Browser preview track"
>>>>>>> ml-new:crates/os-app/src/preview_track.rs

<<<<<<< HEAD:crates/os-app/src/preview_track_ui.rs
#![allow(unused_imports)]
use crate::preview_track::*;
||||||| 1e1823b5:crates/os-app/src/preview_track.rs
use os_model::Project;

/// Routes the preview project `p` (`app::preview_project`) into insert `track` of the open project `open`: `p` takes
/// `open`'s mixer and panning law, and its channels play into `track`. 0 ("---") or a track `open` lacks leaves `p` as
/// it is.
pub fn route(p: &mut Project, open: &Project, track: u16) {
    if !has_insert(open, track) {
        return;
    }
    p.mixer = open.mixer.clone();
    p.panning_law = open.panning_law;
    for c in &mut p.channels {
        c.mixer_track = track;
    }
}

/// Whether `open` has insert track `n`: one of the inserts its mixer shows (not the master, not the hidden last
/// track; `mixer::inserts`), stored at its own place (the engine finds a channel's track by place).
fn has_insert(open: &Project, n: u16) -> bool {
    n >= 1 && usize::from(n) + 2 <= open.mixer.len() && open.mixer.get(usize::from(n)).is_some_and(|m| m.index == n)
}
=======
use os_model::Project;

pub fn destination(project: &Project, track: u16) -> usize {
    let index = usize::from(track);
    if index + 2 <= project.mixer.len() && project.mixer[index].index == track {
        index
    } else {
        0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source { Browser, Metronome }

impl Source {
    fn preference(self) -> &'static crate::prefs::Number {
        match self {
            Self::Browser => &crate::prefs::BROWSER_PREVIEW_TRACK,
            Self::Metronome => &crate::prefs::METRONOME_TRACK,
        }
    }

    pub fn choices(self, s: &crate::app::State) -> Vec<crate::playlist::PItem> {
        use crate::playlist::{Cmd, Mark, PItem};
        let current = destination(&s.project, crate::prefs::number(self.preference()));
        let item = |n: u16| {
            let name = crate::mixer::name(s, n);
            let label = if n == 0 { "Master".into() } else { format!("{n} · {name}") };
            PItem::new(label, Cmd::AuditionRoute(self, n)).mark(Mark::Radio(usize::from(n) == current))
        };
        let mut items = vec![item(0)];
        let last = crate::mixer::inserts(s).min(self.preference().max);
        for start in (1..=last).step_by(16) {
            let end = last.min(start + 15);
            items.push(PItem::sub(format!("Tracks {start}–{end}"), (start..=end).map(item).collect()));
        }
        items
    }

    pub fn select(self, app: &mut crate::app::App, track: u16) {
        let track = destination(&app.state.project, track) as u16;
        crate::prefs::set_number(self.preference(), track);
        match self {
            Self::Metronome => crate::metronome::switch().set_track(track),
            Self::Browser => crate::browser_preview::refresh_route(app),
        }
        app.invalidate();
    }
}
>>>>>>> ml-new:crates/os-app/src/preview_track.rs

#[cfg(test)]
mod tests {
    use super::*;
    use os_model::Project;
    use crate::app::test_project;

<<<<<<< HEAD:crates/os-app/src/preview_track_ui.rs
    /// The preview of a short sine file (`wav`), routed to `track` of `open`.
    fn preview(open: &Project, track: u16) -> Project {
        let mut p = preview_project(&crate::settings_file::store(), &wav().to_string_lossy());
        route(&mut p, open, track);
        p
    }

    fn wav() -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("os-preview-track-{}.wav", std::process::id()));
        if !path.exists() {
            let audio: Vec<f32> = (0..48_000).map(|i| ((i / 2) as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.5).collect();
            os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), 48_000, &audio).unwrap();
        }
        path
    }

    /// The first half second of `p`: the peaks of the left and right channels.
    fn peaks(p: &Project) -> (f32, f32) {
        let mut library = os_engine::SampleLibrary::default();
        let mut e = os_engine::Engine::new(p, &mut library, 48_000, os_engine::PlayMode::Pattern(1));
        let mut buf = vec![0.0f32; 48_000];
        e.process(&mut buf);
        let peak = |side: usize| buf.iter().skip(side).step_by(2).fold(0.0f32, |m, v| m.max(v.abs()));
        (peak(0), peak(1))
    }

    // spec: ui/settings-choices.md "Mixer: Browser preview track (2026-10-16)"
    /// An insert the open project has: the preview takes its mixer and plays into that track. "---", the master, the
    /// hidden last track and tracks past the inserts leave the preview as it was (straight into its own master).
||||||| 1e1823b5:crates/os-app/src/preview_track.rs
    /// The preview of a short sine file (`wav`), routed to `track` of `open`.
    fn preview(open: &Project, track: u16) -> Project {
        let mut p = preview_project(&wav().to_string_lossy());
        route(&mut p, open, track);
        p
    }

    fn wav() -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("os-preview-track-{}.wav", std::process::id()));
        if !path.exists() {
            let audio: Vec<f32> = (0..48_000).map(|i| ((i / 2) as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.5).collect();
            os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), 48_000, &audio).unwrap();
        }
        path
    }

    /// The first half second of `p`: the peaks of the left and right channels.
    fn peaks(p: &Project) -> (f32, f32) {
        let mut library = os_engine::SampleLibrary::default();
        let mut e = os_engine::Engine::new(p, &mut library, 48_000, os_engine::PlayMode::Pattern(1));
        let mut buf = vec![0.0f32; 48_000];
        e.process(&mut buf);
        let peak = |side: usize| buf.iter().skip(side).step_by(2).fold(0.0f32, |m, v| m.max(v.abs()));
        (peak(0), peak(1))
    }

    // spec: ui/settings-choices.md "Mixer: Browser preview track (2026-10-16)"
    /// An insert the open project has: the preview takes its mixer and plays into that track. "---", the master, the
    /// hidden last track and tracks past the inserts leave the preview as it was (straight into its own master).
=======
>>>>>>> ml-new:crates/os-app/src/preview_track.rs
    #[test]
<<<<<<< HEAD:crates/os-app/src/preview_track_ui.rs
    fn the_preview_enters_the_chosen_insert() {
        let mut open = test_project();
        open.mixer[5].volume = Some(0.3);
        open.mixer[5].name = Some("Drums bus".into());
        open.panning_law = Some(2);
        let before = preview_project(&crate::settings_file::store(), "kick.wav");
        let mut p = before.clone();
        route(&mut p, &open, 5);
        assert_eq!(p.mixer, open.mixer, "the open project's mixer");
        assert_eq!(p.panning_law, Some(2));
        assert_eq!(p.channels.iter().map(|c| c.mixer_track).collect::<Vec<_>>(), vec![5]);
        assert_eq!((p.channels[0].sample_path.clone(), p.patterns.clone()), (before.channels[0].sample_path.clone(), before.patterns.clone()));
        let inserts = open.mixer.len() as u16 - 2;
        route(&mut p, &open, inserts);
        assert_eq!(p.channels[0].mixer_track, inserts, "the last insert");
        for track in [0, inserts + 1, inserts + 2, 125, u16::MAX] {
            let mut p = before.clone();
            route(&mut p, &open, track);
            assert_eq!(p, before, "track {track}: as before");
        }
        // A project with no mixer has no insert.
        let mut p = before.clone();
        route(&mut p, &Project::default(), 1);
        assert_eq!(p, before);
||||||| 1e1823b5:crates/os-app/src/preview_track.rs
    fn the_preview_enters_the_chosen_insert() {
        let mut open = test_project();
        open.mixer[5].volume = Some(0.3);
        open.mixer[5].name = Some("Drums bus".into());
        open.panning_law = Some(2);
        let before = preview_project("kick.wav");
        let mut p = before.clone();
        route(&mut p, &open, 5);
        assert_eq!(p.mixer, open.mixer, "the open project's mixer");
        assert_eq!(p.panning_law, Some(2));
        assert_eq!(p.channels.iter().map(|c| c.mixer_track).collect::<Vec<_>>(), vec![5]);
        assert_eq!((p.channels[0].sample_path.clone(), p.patterns.clone()), (before.channels[0].sample_path.clone(), before.patterns.clone()));
        let inserts = open.mixer.len() as u16 - 2;
        route(&mut p, &open, inserts);
        assert_eq!(p.channels[0].mixer_track, inserts, "the last insert");
        for track in [0, inserts + 1, inserts + 2, 125, u16::MAX] {
            let mut p = before.clone();
            route(&mut p, &open, track);
            assert_eq!(p, before, "track {track}: as before");
        }
        // A project with no mixer has no insert.
        let mut p = before.clone();
        route(&mut p, &Project::default(), 1);
        assert_eq!(p, before);
=======
    fn audition_routing_menus_select_independent_tracks() {
        let mut app = crate::app::App::new(None);
        app.state.project = test_project();
        crate::browser_preview::act(&mut app, 8);
        let items = &app.state.playlist.popup.as_ref().unwrap().items;
        let browser = items[1].children[1].cmd.clone();
        crate::playlist::run(&mut app, browser);
        app.metronome_menu(10., 10.);
        let route = app.state.playlist.popup.as_ref().unwrap().items.iter()
            .find(|i| i.label == "Mixer track").unwrap();
        let metro = route.children[1].children[2].cmd.clone();
        crate::playlist::run(&mut app, metro);
        assert_eq!(crate::prefs::number(Source::Browser.preference()), 2);
        assert_eq!(crate::prefs::number(Source::Metronome.preference()), 3);
        assert_eq!(crate::metronome::switch().track(), 3);
        Source::Metronome.select(&mut app, 0);
        Source::Browser.select(&mut app, 0);
>>>>>>> ml-new:crates/os-app/src/preview_track.rs
    }

    #[test]
    fn browser_preview_route_resolves_master_and_existing_inserts() {
        let project = test_project();
        let last = project.mixer.len() as u16 - 2;
        for track in [0, 2, last] { assert_eq!(destination(&project, track), usize::from(track)); }
        for track in [last + 1, 125, u16::MAX] { assert_eq!(destination(&project, track), 0); }
        assert_eq!(destination(&Project::default(), 2), 0);
    }
}
