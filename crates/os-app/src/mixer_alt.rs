// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Independently saved strip sections for the two Traditional Alt layouts.

use crate::app::State;
use crate::mixer::{self, MCmd};
use crate::playlist::{Cmd, Mark, PItem};
use serde::{Deserialize, Serialize};

pub(crate) const VISIBILITY: &str = "visible_mixer-alt-strip-sections";
const KEY: &str = "mixer_alt_strip_sections";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Section { Eq, Inserts, Sends, Receives }

impl Section {
    const ALL: [Self; 4] = [Self::Eq, Self::Inserts, Self::Sends, Self::Receives];

    fn label(self) -> &'static str {
        match self { Self::Eq => "EQ", Self::Inserts => "Inserts", Self::Sends => "Sends", Self::Receives => "Receives" }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
struct Setting {
    shown: Option<bool>,
    size: Option<u8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) struct Layout([Setting; 4]);

impl Layout {
    pub(crate) fn enabled(self, section: Section, default: bool) -> bool {
        let setting = self.0[section as usize];
        setting.shown.unwrap_or(default || setting.size.is_some())
    }

    pub(crate) fn size(self, section: Section) -> Option<u8> {
        self.0[section as usize].size
    }

    pub(crate) fn has_explicit_sizes(self) -> bool {
        self.0.iter().any(|setting| setting.size.is_some())
    }
}

pub(crate) fn load() -> [Layout; 2] {
    crate::prefs::text(KEY).and_then(|value| serde_json::from_str(&value).ok()).unwrap_or_default()
}

pub(crate) fn active_index(s: &State) -> Option<usize> {
    if s.vintage_2005 || !mixer::traditional(s) { return None; }
    match s.mixer.traditional_layout {
        mixer::ALT_1_LAYOUT => Some(0),
        mixer::ALT_2_LAYOUT => Some(1),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Command {
    Toggle(Section, bool),
    Size(Section, Option<u8>),
    Reset,
}

pub(crate) fn run(s: &mut State, command: Command) {
    let Some(index) = active_index(s) else { return };
    let layout = &mut s.mixer.alt_modules[index];
    match command {
        Command::Toggle(section, on) => layout.0[section as usize].shown = Some(on),
        Command::Size(section, size) => {
            let setting = &mut layout.0[section as usize];
            setting.size = size;
            if size.is_some() { setting.shown = Some(true); }
        }
        Command::Reset => *layout = Layout::default(),
    }
    if let Ok(value) = serde_json::to_string(&s.mixer.alt_modules) {
        crate::prefs::set_text(KEY, &value);
    }
}

pub(crate) fn menu(s: &State) -> Option<PItem> {
    if !crate::workspace_visibility::shown(VISIBILITY) { return None; }
    let index = active_index(s)?;
    let layout = s.mixer.alt_modules[index];
    let item = |label, command| PItem::new(label, Cmd::Mixer(MCmd::AltModules(command)));
    let mut items: Vec<_> = Section::ALL.into_iter().map(|section| {
        let current = layout.enabled(section, match section {
            Section::Eq => index == 0,
            Section::Inserts | Section::Sends => true,
            Section::Receives => false,
        });
        let mut choices = vec![
            item(format!("Show {}", section.label()), Command::Toggle(section, !current)).mark(Mark::Check(current)),
            item("Automatic size".into(), Command::Size(section, None)).mark(Mark::Radio(layout.size(section).is_none())),
        ];
        let sizes: &[(u8, &str)] = if section == Section::Eq {
            &[(32, "Small"), (48, "Medium"), (64, "Large"), (80, "Extra large")]
        } else {
            &[(1, "1 row"), (2, "2 rows"), (3, "3 rows"), (4, "4 rows"), (5, "5 rows"), (6, "6 rows"), (8, "8 rows")]
        };
        choices.extend(sizes.iter().map(|&(size, label)| {
            item(label.into(), Command::Size(section, Some(size))).mark(Mark::Radio(layout.size(section) == Some(size)))
        }));
        PItem::sub(section.label(), choices)
    }).collect();
    items.push(PItem::new("Reset strip sections", Cmd::Mixer(MCmd::AltModules(Command::Reset))));
    Some(PItem::sub("Strip sections", items))
}
