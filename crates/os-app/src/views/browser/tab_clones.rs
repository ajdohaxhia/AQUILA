// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::{collections::{BTreeSet, HashSet}, path::PathBuf};

use serde::{Deserialize, Serialize};

use crate::app::State;
use super::{file_filter::Filter, OPT_SINGLE_FOLDER};

pub(crate) const VISIBILITY: &str = "visible_browser-clone-tabs";
const PREF: &str = "browser_tab_clones";
const FIRST: usize = 1 << 20;
const LIMIT: usize = 4;

#[derive(Clone, Serialize, Deserialize)]
struct View {
    source: usize,
    open: HashSet<String>,
    search: String,
    selection: Option<String>,
    scroll: f32,
    single_folder: bool,
    folders: [Option<PathBuf>; 2],
    filter: Filter,
    #[serde(skip)]
    selection_set: BTreeSet<String>,
    #[serde(skip)]
    selection_anchor: Option<String>,
    #[serde(skip)]
    history: Vec<String>,
    #[serde(skip)]
    history_position: usize,
}

impl View {
    fn capture(s: &State) -> Self {
        Self {
            source: s.browser_tab,
            open: s.browser_open.clone(),
            search: s.browser_search.as_str().to_owned(),
            selection: s.browser_sel.clone(),
            scroll: s.browser_scroll,
            single_folder: s.browser_opts.contains(OPT_SINGLE_FOLDER),
            folders: s.browser_single_folders.clone(),
            filter: s.browser_file_filter.clone(),
            selection_set: s.browser_samples.clone(),
            selection_anchor: s.browser_sample_anchor.clone(),
            history: s.browser_hist.clone(),
            history_position: s.browser_hist_pos,
        }
    }

    fn restore(self, s: &mut State) {
        s.browser_tab = self.source;
        s.browser_open = self.open;
        s.browser_search = self.search.as_str().into();
        s.browser_sel = self.selection;
        s.browser_scroll = self.scroll;
        s.browser_single_folders = self.folders;
        s.browser_file_filter = self.filter;
        if self.single_folder { s.browser_opts.insert(OPT_SINGLE_FOLDER); }
        else { s.browser_opts.remove(OPT_SINGLE_FOLDER); }
        s.browser_samples = self.selection_set;
        s.browser_sample_anchor = self.selection_anchor;
        s.browser_hist = self.history;
        s.browser_hist_pos = self.history_position;
        s.browser_search_focus = false;
        s.browser_extension_edit = None;
        s.browser_tag_edit = None;
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Copy {
    name: String,
    view: View,
}

#[derive(Default)]
pub struct Tabs {
    copies: Vec<Copy>,
    active: Option<usize>,
    original: Option<View>,
}

impl Tabs {
    pub(crate) fn load() -> Self {
        let mut copies: Vec<Copy> = crate::prefs::text(PREF)
            .and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
        copies.retain(|copy| builtin_name(copy.view.source).is_some());
        copies.truncate(LIMIT);
        Self { copies, ..Self::default() }
    }

    pub(crate) fn active_id(&self) -> Option<usize> {
        self.active.map(|index| FIRST + index)
    }

    pub(crate) fn active_name(&self) -> Option<&str> {
        self.active.map(|index| self.copies[index].name.as_str())
    }

    pub(crate) fn visible(&self) -> impl Iterator<Item = (usize, &str)> {
        let show = crate::workspace_visibility::shown(VISIBILITY);
        self.copies.iter().enumerate().filter(move |_| show).map(|(i, tab)| (FIRST + i, tab.name.as_str()))
    }

    pub(crate) fn name(&self, id: usize) -> Option<&str> {
        id.checked_sub(FIRST).and_then(|i| self.copies.get(i)).map(|copy| copy.name.as_str())
    }

    pub(crate) fn can_add(&self) -> bool {
        self.copies.len() < LIMIT
    }

    fn save(&self) {
        if let Ok(data) = serde_json::to_string(&self.copies) {
            crate::prefs::set_text(PREF, &data);
        }
    }
}

pub(crate) fn builtin_name(id: usize) -> Option<&'static str> {
    Some(match id {
        0 => "Samples",
        1 => "Current project",
        2 => "Plugin database",
        3 => "Favorites",
        4 => "Plugin presets",
        5 => "Downloads",
        super::PARAMETERS_TAB => "Parameters",
        super::library::ALL => "All",
        11 => "Plugins",
        12 => "Effects",
        13 => "Recent",
        _ => return None,
    })
}

pub(crate) fn flush(s: &mut State) {
    if let Some(i) = s.browser_tab_clones.active {
        s.browser_tab_clones.copies[i].view = View::capture(s);
        s.browser_tab_clones.save();
    }
}

pub(crate) fn leave(s: &mut State) -> bool {
    if let Some(original) = s.browser_tab_clones.original.take() {
        flush(s);
        s.browser_tab_clones.active = None;
        original.restore(s);
        return true;
    }
    false
}

pub(crate) fn select_base(s: &mut State, id: usize) {
    leave(s);
    s.browser_tab = id;
}

pub(crate) fn select(s: &mut State, id: usize) -> bool {
    let Some(i) = id.checked_sub(FIRST).filter(|&i| i < s.browser_tab_clones.copies.len()) else { return false };
    if s.browser_tab_clones.active != Some(i) {
        if s.browser_tab_clones.active.is_some() {
            flush(s);
        } else {
            s.browser_tab_clones.original = Some(View::capture(s));
        }
        let view = s.browser_tab_clones.copies[i].view.clone();
        s.browser_tab_clones.active = Some(i);
        view.restore(s);
    }
    true
}

pub(crate) fn clone_tab(s: &mut State, id: usize) -> bool {
    let tabs = &s.browser_tab_clones;
    if !tabs.can_add() { return false; }
    let view = if id == tabs.active_id().unwrap_or(s.browser_tab) {
        View::capture(s)
    } else if let Some(i) = id.checked_sub(FIRST) {
        let Some(copy) = tabs.copies.get(i) else { return false };
        copy.view.clone()
    } else {
        if builtin_name(id).is_none() { return false; }
        let mut view = tabs.original.clone().unwrap_or_else(|| View::capture(s));
        if view.source != id {
            view.source = id;
            view.search.clear();
            view.selection = None;
            view.scroll = 0.;
            view.selection_set.clear();
            view.selection_anchor = None;
            view.history.clear();
            view.history_position = 0;
        }
        view
    };
    let Some(source) = builtin_name(view.source) else { return false };
    let base = format!("{source} copy");
    let name = std::iter::once(base.clone()).chain((2..).map(|n| format!("{base} {n}")))
        .find(|name| tabs.copies.iter().all(|copy| &copy.name != name)).unwrap();
    let id = FIRST + tabs.copies.len();
    s.browser_tab_clones.copies.push(Copy { name, view });
    select(s, id);
    s.browser_tab_clones.save();
    true
}

pub(crate) fn close(s: &mut State, id: usize) -> bool {
    let Some(i) = id.checked_sub(FIRST).filter(|&i| i < s.browser_tab_clones.copies.len()) else { return false };
    if s.browser_tab_clones.active == Some(i) {
        leave(s);
    }
    s.browser_tab_clones.copies.remove(i);
    if let Some(active) = &mut s.browser_tab_clones.active && *active > i {
        *active -= 1;
    }
    s.browser_tab_clones.save();
    true
}
