// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Resolve the Browser preview input to the selected insert, with Master as the default.
// spec: ui/settings-choices.md "Mixer: Browser preview track"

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_project;

    #[test]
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
