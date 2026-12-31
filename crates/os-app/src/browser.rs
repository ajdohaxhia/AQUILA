// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Browser behaviour: tabs, tree open/close, selection, scrolling and drag and drop into the project, and the menu
//! bar's ways in.
// spec: ui/browser.md, ui/browser-commands.md

use os_model::{ChannelKind, ClipSource};

use crate::app::{Action, App, Drag, Win};
use crate::playlist::{Cmd, Mark, PItem, Popup};
use crate::playlist::{self as pl, PickKind};
use crate::views::browser::{self as view, file_filter, tab_clones, Item};

pub const HOVER_SAMPLE_VIEW: &str = "enabled_browser-hover-sample-view";

impl crate::app::State {
    pub(crate) fn browser_field(&self) -> &crate::dialog::Field {
        if let Some((_, field)) = &self.browser_library.edit { return field; }
        if let Some((_, field)) = &self.browser_tag_edit { return field; }
        if let Some((_, field)) = &self.browser_extension_edit { return field; }
        &self.browser_search
    }

    pub(crate) fn browser_field_mut(&mut self) -> &mut crate::dialog::Field {
        if let Some((_, field)) = &mut self.browser_library.edit { return field; }
        if let Some((_, field)) = &mut self.browser_tag_edit { return field; }
        if let Some((_, field)) = &mut self.browser_extension_edit { return field; }
        &mut self.browser_search
    }
}

/// Mouse travel before a press on an item becomes a drag (spec §3).
const DRAG_START: f32 = 4.0;
/// How long a clicked sample plays (spec §7).
pub(crate) const PREVIEW_LIMIT: std::time::Duration = std::time::Duration::from_secs(5);

impl App {
    pub(crate) fn browser_auto_hide(&mut self,x:f32,y:f32) {
        let s=&mut self.state;
        let enabled=s.native_view.is_none() && !s.native_detached.contains(&crate::app::Win::Browser) && s.show_browser && view::opt(s,view::OPT_AUTOHIDE);
        let x=if crate::views::browser_right(s) {s.screen.0-x} else {x};
        let width=s.browser_w.min(s.screen.0/2.).max(crate::views::BROWSER_W);
        let hidden=if !enabled {false} else if s.browser_auto_hidden {!(x>=0. && x<=8. && y>=crate::views::work_y(s))}
            else {s.browser_hovered && x>width && s.playlist.popup.is_none() && !s.browser_search_focus && self.drag.is_none()};
        if x>=0. && x<=width && y>=crate::views::work_y(s) {s.browser_hovered=true;}
        if hidden {s.browser_hovered=false;}
        if hidden!=s.browser_auto_hidden {s.browser_auto_hidden=hidden;self.invalidate();}
    }

    /// Browser actions; returns whether `a` was one.
    pub(crate) fn browser_act(&mut self, a: &Action) -> bool {
        if let Action::SharedTheme(control) = *a {
            crate::shared_themes::act(self, control);
            return true;
        }
        if *a == Action::BrowserTab(crate::shared_themes::TAB)
            || (*a == Action::BrowserReread && self.state.browser_tab == crate::shared_themes::TAB) {
            crate::shared_themes::act(self, crate::shared_themes::Control::Refresh);
        }
        if let Action::BrowserLibrary(control) = *a {
            view::library::act(self, control);
            return true;
        }
        if self.state.browser_tab==crate::plugin_downloads::TAB {
            if let Action::BrowserRow(i)=*a {
                if let Some(row)=crate::plugin_downloads::rows(&self.state).get(i) {
                    if crate::plugin_downloads::discovery_row(self,&row.key){return true;}
                }
            }
        }

        if let Action::BrowserPreview(cmd)=*a {crate::browser_preview::act(self,cmd);return true;}
        if let Action::BrowserPreviewVolume(rail) = *a {
            if self.alt {
                crate::browser_preview::reset_volume(self);
            } else {
                self.drag = Some(Drag::BrowserPreviewVolume { rail, x: self.mouse.0 });
                crate::browser_preview::drag_volume(self, rail, self.mouse.0);
            }
            return true;
        }
        if *a == Action::BrowserScroll {
            if let Some((_, thumb)) = view::scrollbar(&self.state) {
                let y = self.mouse.1;
                let offset = if y >= thumb.y && y <= thumb.bottom() { y - thumb.y } else { thumb.h / 2. };
                self.browser_scroll_drag(y, offset);
                self.drag = Some(Drag::BrowserScroll { offset });
            }
            return true;
        }
        if *a == Action::BrowserSplitter {
            self.browser_split_press();
            return true;
        }
        if *a == Action::BrowserSupportedFiles {
            self.browser_cmd(BCmd::SupportedFiles);
            return true;
        }
        if let Action::StarterPack(cmd)=*a {crate::starter_pack::act(self,cmd);return true;}
        if let Action::PluginDownload(i,cmd)=*a {crate::plugin_downloads::act(self,i,cmd);return true;}
        if matches!(a,Action::BrowserTab(_)|Action::BrowserCollapse) {crate::browser_preview::dismiss(self);}
        if *a == Action::BrowserTab(view::PARAMETERS_TAB) { self.params_tick(); }
        let s = &mut self.state;
        match *a {
            Action::BrowserTab(i) => {
                if tab_clones::select(s, i) {
                    s.browser_auto_hidden = false;
                    self.invalidate();
                    return true;
                }
                if tab_clones::leave(s) && s.browser_tab == i {
                    self.invalidate();
                    return true;
                }
                s.browser_tab = if i <= 5 || (i == crate::shared_themes::TAB && crate::shared_themes::visible()) || i == view::PARAMETERS_TAB || view::library::valid_tab(s,i) { i } else { 0 };
                view::library::tab_changed(s);
                s.browser_auto_hidden=false;
                if let Some(label)=match i {1=>Some("Current project"),2=>Some("Plugin database"),4=>Some("Plugin presets"),_=>None} {s.browser_open.insert(format!("{i}:{label}"));}
                s.browser_search.clear();
                s.browser_sel = None;s.browser_samples.clear();s.browser_sample_anchor=None;
                s.browser_scroll = 0.0;
            }
            Action::BrowserCollapse => {
                let tab = format!("{}:", s.browser_tab);
                s.browser_open.retain(|k| !k.starts_with(&tab));
                s.browser_scroll = 0.0;
            }
            Action::BrowserReread => reread(s),
            Action::BrowserList => {}
            Action::BrowserMenu => {
                let (x, y) = view::menu_at(s);
                let open = s.playlist.popup.as_ref().is_some_and(|p| p.x == x && p.y == y);
                s.playlist.popup = if open { None } else { Some(Popup { x, y, items: options_menu(s), sub: None, scroll: [0; 2], cascade: Vec::new() }) };
            }
            Action::BrowserSearch => s.browser_search_focus = true,
            Action::BrowserRow(i) => {
                let Some(mut row) = view::rows(s).into_iter().nth(i) else { return true };
                if let Some(control) = view::library::folder_row_action(s, &row) {
                    view::library::act(self, control);
                    return true;
                }
                if let Some(slot) = view::single_folder_slot(s) {
                    if row.key == "single:roots" || row.path.as_ref().is_some_and(|p| p.is_dir()) {
                        s.browser_single_folders[slot] = row.path;
                        s.browser_search.clear();s.browser_scroll=0.;s.browser_sel=None;
                        *s.browser_index.borrow_mut()=Default::default();self.invalidate();return true;
                    }
                }
                if row.open.is_some()&&row.key.starts_with("search:@") {
                    if let Some(path)=&row.path {
                        if s.browser_tab==view::library::ALL {s.browser_tab=0;}
                        let roots=if s.browser_tab==3{favorites()}else{view::library_roots(s)};
                        if let Some(root)=roots.iter().filter(|root|path.starts_with(root)).max_by_key(|root|root.components().count()) {
                            let mut key=if s.browser_tab==3{format!("3:@{}",root.display())}else{view::disk_key(root)};
                            s.browser_open.insert(key.clone());
                            if let Ok(relative)=path.strip_prefix(root){for part in relative.components(){key.push('/');key.push_str(&part.as_os_str().to_string_lossy());s.browser_open.insert(key.clone());}}
                            s.browser_search.clear();row.key=key;s.browser_open.remove(&row.key);s.browser_scroll=0.;
                        }
                    }
                }
                view::library::remember(s, &row);
                let selection=sample_selection(s,&row,self.ctrl,self.shift);
                select(s, &row.key);
                s.browser_samples=selection.0;s.browser_sample_anchor=selection.1;
                if row.open.is_some() && !s.browser_open.remove(&row.key) {
                    s.browser_open.insert(row.key.clone());
                    if let Some(path)=&row.path {s.browser_dirs.borrow_mut().remove(path);}
                }
                match row.item {
                    Item::Pattern(n) => {
                        s.pattern = n;
                    }
                    Item::Channel(c) => {
                        s.selected_channel = c;
                        s.rack.select_only(c);
                    }
                    Item::History(e) => s.message = crate::history::go_to(s, e),
                    _ => {}
                }
                if let Item::Sample(path) = &row.item {
                    self.preview_sample(path);
                } else if let Item::Preset(path)=&row.item {
                    let preview=crate::presets::preview_path(std::path::Path::new(path));
                    if preview.is_file(){self.preview_sample(&preview.to_string_lossy());}else{crate::browser_preview::dismiss(self);}
                } else {crate::browser_preview::dismiss(self);}
                let s = &mut self.state;
                s.browser_scroll = s.browser_scroll.min(view::max_scroll(s));
                let midi=matches!(&row.item,Item::File(path) if crate::midi_file::is_midi_path(std::path::Path::new(path)));
                if midi || !matches!(row.item, Item::None | Item::File(_) | Item::History(_)) {
                    let mut item=row.item;let mut label=row.label;
                    if matches!(item,Item::Sample(_)) && s.browser_samples.contains(&row.key) && s.browser_samples.len()>1 {
                        let paths:Vec<_>=view::rows(s).into_iter().filter(|r|s.browser_samples.contains(&r.key)).filter_map(|r|if let Item::Sample(p)=r.item{Some(p)}else{None}).collect();
                        if paths.len()>1{label=format!("{} samples",paths.len());item=Item::Samples(paths);}
                    }
                    self.drag = Some(Drag::Browser { item, label, m0: self.mouse, started: false });
                }
            }
            _ => return false,
        }
        self.invalidate();
        true
    }

    pub(crate) fn browser_scroll_drag(&mut self, y: f32, offset: f32) {
        if let Some((track, thumb, max)) = view::scroll_geometry(&self.state) {
            let travel = track.h - thumb.h;
            if travel > 0. {
                let scroll = ((y - offset - track.y) / travel).clamp(0., 1.) * max;
                if self.state.browser_scroll != scroll {
                    self.state.browser_scroll = scroll;
                    self.damage_browser_scroll();
                }
            }
        }
    }

    fn browser_sample_step(&mut self, down: bool) {
        let rows = view::rows(&self.state);
        if rows.is_empty() { return; }
        let current = rows.iter().position(|r| Some(&r.key) == self.state.browser_sel.as_ref());
        let i = match current { Some(i) if down => (i + 1).min(rows.len() - 1), Some(i) => i.saturating_sub(1), None if down => 0, None => rows.len() - 1 };
        if current == Some(i) { return; }
        let row = &rows[i];
        select(&mut self.state, &row.key);
        if let Item::Sample(path) = &row.item {
            self.preview_sample(path);
        }
        else if let Item::Preset(path)=&row.item {
            let preview=crate::presets::preview_path(std::path::Path::new(path));
            if preview.is_file(){self.preview_sample(&preview.to_string_lossy());}else{crate::browser_preview::dismiss(self);}
        }else { crate::browser_preview::dismiss(self); }
        reveal(&mut self.state);
        self.invalidate();
    }

    /// Clicking a sample plays it once (spec §7): cut off after `PREVIEW_LIMIT` unless "Full sample preview" is ticked.
    pub(crate) fn preview_sample(&mut self, path: &str) {
        crate::browser_preview::select(self,path);
    }

    /// A browser options-menu command (spec §4); returns a message.
    pub(crate) fn browser_cmd(&mut self, c: BCmd) -> Option<String> {
        if matches!(c, BCmd::Reread) && self.state.browser_tab == crate::shared_themes::TAB {
            crate::shared_themes::act(self, crate::shared_themes::Control::Refresh);
            return None;
        }
        if let BCmd::Library(control)=c { view::library::act(self,control);return None; }
        if let BCmd::CatalogFilter(i)=c {crate::plugin_downloads::act(self,i,7);return None;}
        self.invalidate();
        let s = &mut self.state;
        match c {
            BCmd::Detach => {
                if s.native_detached.contains(&crate::app::Win::Browser) {
                    s.native_detached.retain(|w| *w != crate::app::Win::Browser);
                } else {
                    s.native_detached.push(crate::app::Win::Browser);
                }
                s.browser_auto_hidden = false;
                s.show_browser = true;
                s.playlist.popup = None;
            }
            BCmd::StarterPack => crate::starter_pack::act(self,1),
            BCmd::Jump(j) => self.browser_jump(j),
            BCmd::Star(_) => self.state.message = Some("Favourites are kept in the sample browser".into()),
            BCmd::LoadSample => {
                let start=s.browser_folders.last().cloned();
                let dlg=crate::filedlg::FileDlg::new(crate::filedlg::Mode::Open,"Load sample in new channel","audio",crate::dialog::Then::BrowserSample)
                    .filter("Audio", file_filter::AUDIO_EXTENSIONS).start(start.as_deref());
                self.file_dialog(dlg);
            },
            BCmd::OpenFiles => {
                if let Some(dir)=s.browser_folders.last().cloned().or_else(os_paths::user_dir) { open_folder(&dir); }
            },
            BCmd::AddFolder => {let row=s.browser_folders.len();self.search_folder_pick(row);}
            BCmd::ConfigureFolders => self.open_settings(crate::views::settings::FILE),
            BCmd::Find(dir) => return find(s, dir),
            BCmd::Tabs(k) => {
                s.browser_opts.remove(view::OPT_TABS_ICONS);
                s.browser_opts.remove(view::OPT_TABS_TEXT);
                match k {
                    1 => drop(s.browser_opts.insert(view::OPT_TABS_ICONS)),
                    2 => drop(s.browser_opts.insert(view::OPT_TABS_TEXT)),
                    _ => {}
                }
                save_opts(&s.browser_opts);
            }
            BCmd::Sort(k) => {
                crate::browser_pick::set_sort(s, k);
                save_opts(&s.browser_opts);
            }
            BCmd::Toggle(k) => {
                if k==view::OPT_TREE_PLUGINS {s.browser_open.insert("0:Plugin database".into());}
                if !s.browser_opts.remove(k) {
                    s.browser_opts.insert(k);
                }
                if k != view::OPT_SINGLE_FOLDER || s.browser_tab_clones.active_id().is_none() {
                    crate::prefs::set_text(&format!("browser_option_{k}"), if view::opt(s,k) {"1"} else {"0"});
                }
                if k==view::OPT_RIGHT {s.browser_auto_hidden=false;s.browser_hovered=false;s.browser_split_click=None;}
                if !view::opt(s,view::OPT_AUTOHIDE) {s.browser_auto_hidden=false;}
                if [(view::OPT_PROJECT,1),(view::OPT_PLUGINS,2),(view::OPT_PRESETS,4),(view::OPT_PARAMETERS,view::PARAMETERS_TAB)].iter().any(|(key,id)|*key==k && *id==s.browser_tab && !view::opt(s,k)) {tab_clones::select_base(s, 0);}
                s.browser_scroll = s.browser_scroll.min(view::max_scroll(s));
                // Auto-hide: the browser stays until the mouse next leaves it (`autohide_move`).
                s.browser_tucked = false;
            }
            BCmd::SupportedFiles => {
                s.browser_file_filter.supported_only = !s.browser_file_filter.supported_only;
                self.browser_file_filters_changed();
            }
            BCmd::UseCustomFileFilters => {
                let filter = &mut s.browser_file_filter;
                filter.custom = filter.supported_only || !filter.custom;
                filter.supported_only = false;
                self.browser_file_filters_changed();
            }
            BCmd::FilterFileType(kind) => {
                s.browser_file_filter.toggle(kind);
                self.browser_file_filters_changed();
            }
            BCmd::EditFileExtensions(target) => {
                let text = s.browser_file_filter.extensions(target).join(", ");
                s.browser_extension_edit = Some((target, text.as_str().into()));
                s.browser_search_focus = true;
            }
            BCmd::ResetCustomFileFilters => {
                s.browser_file_filter.reset_custom();
                self.browser_file_filters_changed();
            }
            BCmd::CloneTab(id) => {
                if tab_clones::clone_tab(s, id) { crate::browser_preview::dismiss(self); }
            }
            BCmd::Tab(id) => self.act(Action::BrowserTab(id)),
            BCmd::CloseTabCopy(id) => {
                let active = s.browser_tab_clones.active_id() == Some(id);
                if tab_clones::close(s, id) && active { crate::browser_preview::dismiss(self); }
            }
            BCmd::CatalogFilter(_) | BCmd::Library(_) => unreachable!(),
            BCmd::History(dir) => {
                let pos = s.browser_hist_pos as isize + dir;
                let Some(key) = usize::try_from(pos).ok().and_then(|p| s.browser_hist.get(p)).cloned() else {
                    return Some("No more browser history".into());
                };
                s.browser_hist_pos = pos as usize;
                s.browser_sel = Some(key);
                reveal(s);
            }
            BCmd::Send(dir) => return send(s, dir),
            BCmd::Collapse => {
                let tab = format!("{}:", s.browser_tab);
                s.browser_open.retain(|k| !k.starts_with(&tab));
                s.browser_scroll = 0.0;
            }
            BCmd::Reread => reread(s),
            // A background scan (spec: ui/plugin-manager.md §4); plugins in use stay where they are.
            BCmd::Rescan => self.start_scan(crate::plugin_db::Mode::Changed),
            BCmd::Row(c) => return self.browser_row_cmd(c),
        }
        None
    }

    pub(crate) fn browser_tab_menu(&mut self, id: usize, x: f32, y: f32) -> bool {
        let s = &mut self.state;
        if !crate::workspace_visibility::shown(tab_clones::VISIBILITY) { return false; }
        let copy = s.browser_tab_clones.name(id).is_some();
        if !copy && tab_clones::builtin_name(id).is_none() { return false; }
        let clone = PItem::new("Clone this tab", Cmd::Browser(BCmd::CloneTab(id)));
        let mut items = vec![if s.browser_tab_clones.can_add() { clone } else { clone.off() }];
        if copy {
            items.push(PItem::new("Close this tab", Cmd::Browser(BCmd::CloseTabCopy(id))));
        }
        s.playlist.popup = Some(Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() });
        self.invalidate();
        true
    }

    fn browser_file_filters_changed(&mut self) {
        let s = &mut self.state;
        if s.browser_tab_clones.active_id().is_none() { s.browser_file_filter.save(); }
        if s.browser_preview.path.as_ref().is_some_and(|p| !s.browser_file_filter.allows_path(std::path::Path::new(p))) {
            crate::browser_preview::dismiss(self);
        }
        let s = &mut self.state;
        if s.browser_sel.is_some() || !s.browser_samples.is_empty() || s.browser_sample_anchor.is_some() {
            let rows = view::rows(s);
            let keys: std::collections::HashSet<_> = rows.iter().map(|row| row.key.as_str()).collect();
            let visible = |key: &str| keys.contains(key);
            s.browser_sel = s.browser_sel.take().filter(|key| visible(key));
            s.browser_samples.retain(|key| visible(key));
            s.browser_sample_anchor = s.browser_sample_anchor.take().filter(|key| visible(key));
        }
        s.browser_scroll = 0.;
        tab_clones::flush(s);
        self.invalidate();
    }

    /// A way into the browser from the menu bar or its keys (spec: ui/browser-commands.md): the browser is shown first
    /// when hidden.
    pub(crate) fn browser_jump(&mut self, j: Jump) {
        self.state.show_browser = true;
        self.state.browser_auto_hidden = false;
        let j = match j {
            Jump::Installed | Jump::Presets | Jump::DbEffects => Jump::PluginDb,
            j => j,
        };
        let s = &mut self.state;
        if !matches!(j, Jump::Find) { tab_clones::leave(s); }
        match j {
            Jump::Installed | Jump::Presets | Jump::DbEffects => {}
            // §1: the Current project tab with that section alone open, and selected. The search is cleared so that it
            // shows (as Browse parameters does).
            Jump::Section(name) => {
                let Some(key) = view::section_key(name) else { return };
                if s.browser_tab != view::PROJECT_TAB {
                    s.browser_tab = view::PROJECT_TAB;
                    s.browser_scroll = 0.0;
                }
                s.browser_search.clear();
                for other in view::sections().filter(|&l| l != name).filter_map(view::section_key) {
                    s.browser_open.remove(&other);
                }
                s.browser_open.insert(view::project_root());
                s.browser_open.insert(key.clone());
                select(s, &key);
                reveal(s);
            }
            // §1-2: the tab as it was left, its open nodes and selection kept.
            Jump::PluginDb => {
                if s.browser_tab != view::PLUGIN_TAB {
                    s.browser_tab = view::PLUGIN_TAB;
                    s.browser_scroll = 0.0;
                }
            }
            // §3: exactly as a click in the search field.
            Jump::Find => {
                self.browser_act(&Action::BrowserSearch);
            }
            // §4-5: Patterns opened, the current pattern's row selected when listed (else the section's).
            Jump::Patterns => {
                let Some(key) = view::section_key("Patterns") else { return };
                if s.browser_tab != view::PROJECT_TAB {
                    s.browser_tab = view::PROJECT_TAB;
                    s.browser_scroll = 0.0;
                }
                s.browser_search.clear();
                s.browser_open.insert(view::project_root());
                s.browser_open.insert(key.clone());
                let cur = view::Item::Pattern(s.pattern);
                let row = view::rows(s).into_iter().find(|r| r.item == cur).map(|r| r.key);
                select(s, row.as_ref().unwrap_or(&key));
                reveal(s);
            }
        }
        self.invalidate();
    }

    /// Whether the mouse is over the docked browser.
    pub(crate) fn over_browser(&self) -> bool {
        let (x, y) = self.mouse;
        self.state.show_browser && (self.state.native_view.is_none() || self.state.native_view == Some(crate::app::Win::Browser)) && crate::views::browser_rect(&self.state).contains(x,y)
    }

    /// Whether typed letters belong to the browser search (the typing keyboard leaves them alone).
    pub(crate) fn browser_takes_typing(&self) -> bool {
        self.browser_has_focus() || (view::opt(&self.state, view::OPT_TYPE) && self.over_browser())
    }

    pub(crate) fn browser_has_focus(&self) -> bool {
        let s = &self.state;
        s.show_browser && s.browser_search_focus && (s.native_view == Some(Win::Browser) ||
            (s.native_view.is_none() && !s.native_detached.contains(&Win::Browser)))
    }

    /// Browser keys (spec §4, §5); returns whether the key was used.
    pub(crate) fn browser_key(&mut self, key: &winit::keyboard::Key, ctrl: bool, alt: bool) -> bool {
        use winit::keyboard::{Key, NamedKey};
        // The playlist's value box and the rack's fill box have the keys while open (their Enter is theirs).
        if self.state.playlist.edit.is_some() || self.state.rack.fill.is_some() {
            return false;
        }
        let focus = self.browser_has_focus();
        if focus && view::library::edit_key(self,key,ctrl,alt) {return true;}
        if focus && self.state.browser_extension_edit.is_some() {
            match key {
                Key::Named(NamedKey::Enter) => {
                    let (target, field) = self.state.browser_extension_edit.take().unwrap();
                    match self.state.browser_file_filter.set_extensions(target, field.as_str()) {
                        Ok(()) => {
                            self.state.browser_search_focus = false;
                            self.browser_file_filters_changed();
                        }
                        Err(message) => {
                            self.state.message = Some(message.into());
                            self.state.browser_extension_edit = Some((target, field));
                        }
                    }
                }
                Key::Named(NamedKey::Escape) => {
                    self.state.browser_extension_edit = None;
                    self.state.browser_search_focus = false;
                }
                _ => { self.state.browser_field_mut().key_limited(key, ctrl, alt, self.shift, 512); }
            }
            self.invalidate();
            return true;
        }
        if focus && self.state.browser_tag_edit.is_some() {
            match key {
                Key::Named(NamedKey::Escape)=>{self.state.browser_tag_edit=None;self.state.browser_search_focus=false;}
                Key::Named(NamedKey::Enter)=>{
                    let (path,text)=self.state.browser_tag_edit.take().unwrap();
                    let mut tags:Vec<String>=Vec::new();
                    for name in text.as_str().split(',').map(str::trim).filter(|t|!t.is_empty()){
                        if !tags.iter().any(|t|t.eq_ignore_ascii_case(name)){tags.push(name.into());}
                    }
                    if tags.is_empty(){self.state.browser_tags.remove(&path);}else{self.state.browser_tags.insert(path,tags);}
                    save_tags(&self.state);self.state.browser_search_focus=false;
                }
                _=>{self.state.browser_field_mut().key_limited(key, ctrl, alt, self.shift, 1024);}
            }
            self.invalidate();return true;
        }
        let shift = self.shift;
        let over = self.over_browser() || focus;
        if over && !focus && ctrl && !alt && !shift && matches!(key, Key::Named(NamedKey::Enter))
            && crate::workspace_visibility::shown("visible_browser-place-sequential")
            && let Some(message) = self.browser_row_cmd(RowCmd::PlaceSequential(false))
        {
            self.state.message = Some(message);
            self.invalidate();
            return true;
        }
        if over && !focus && !ctrl && !alt && !shift && matches!(key, Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowRight)) {
            let rows = view::rows(&self.state);
            if let Some(i) = rows.iter().position(|r| Some(&r.key) == self.state.browser_sel.as_ref()) {
                let row = &rows[i];
                if matches!(key,Key::Named(NamedKey::ArrowLeft)) {
                    if row.open == Some(true) { self.state.browser_open.remove(&row.key); }
                    else if let Some(parent) = rows[..i].iter().rev().find(|p|p.depth < row.depth) {
                        self.state.browser_sel = Some(parent.key.clone());
                        self.state.browser_open.remove(&parent.key);
                    }
                    reveal(&mut self.state); self.invalidate(); return true;
                } else if row.open.is_some() {
                    self.state.browser_open.insert(row.key.clone());
                    self.invalidate(); return true;
                }
            }
        }
        if over && !focus && !ctrl && !alt && !shift && matches!(key, Key::Named(NamedKey::ArrowRight)) {
            let rows = view::rows(&self.state);
            if let Some(Item::Sample(path)) = rows.iter().find(|r| Some(&r.key) == self.state.browser_sel.as_ref()).map(|r| &r.item) {
                crate::browser_preview::retrigger(self, path);
                return true;
            }
        }
        if over && !ctrl && !alt && !shift && (matches!(self.state.browser_tab, 0 | 3) || view::library::library_tab(self.state.browser_tab)) {
            if let Key::Named(k @ (NamedKey::ArrowUp | NamedKey::ArrowDown)) = key {
                self.browser_sample_step(*k == NamedKey::ArrowDown);
                return true;
            }
        }
        let cmd = match key {
            Key::Named(NamedKey::F2) if !self.state.browser_search.is_empty() => Some(BCmd::Find(-1)),
            Key::Named(NamedKey::F3) if !self.state.browser_search.is_empty() => Some(BCmd::Find(1)),
            Key::Named(NamedKey::ArrowUp) if over && ctrl => Some(BCmd::Collapse),
            Key::Named(NamedKey::ArrowUp) if over && shift => Some(BCmd::Send(-1)),
            Key::Named(NamedKey::ArrowDown) if over && shift => Some(BCmd::Send(1)),
            Key::Character(c) if over && ctrl && c.eq_ignore_ascii_case("r") => Some(BCmd::Reread),
            _ => None,
        };
        if let Some(c) = cmd {
            if let Some(m) = self.browser_cmd(c) {
                self.state.message = Some(m);
            }
            return true;
        }
        // Enter opens the selected project or MIDI file (spec §12).
        if !focus && over && !ctrl && !alt && matches!(key, Key::Named(NamedKey::Enter)) && self.browser_enter() {
            return true;
        }
        let s = &mut self.state;
        if focus {
            match key {
                Key::Named(NamedKey::Escape) => {
                    s.browser_search.clear();
                    s.browser_search_focus = false;
                }
                Key::Named(NamedKey::Enter) => {
                    if let Some(m) = find(s, 1) {
                        s.message = Some(m);
                    }
                }
                Key::Named(NamedKey::Tab) => {
                    s.browser_search_focus = false;
                    self.damage_browser_scroll();
                    return true;
                }
                _ => {
                    let before = s.browser_search.text.clone();
                    s.browser_search.key_limited(key, ctrl, alt, shift, 1024);
                    if s.browser_search.text == before {
                        self.damage_browser_scroll();
                        return true;
                    }
                }
            }
            s.browser_scroll = 0.0;
            if matches!(key, Key::Named(NamedKey::Enter)) {
                self.invalidate();
            } else {
                self.damage_browser_scroll();
            }
            return true;
        }
        // "Type to filter": letters typed over the browser start a search.
        if let Key::Character(c) = key {
            if !ctrl && !alt && view::opt(s, view::OPT_TYPE) && self.over_browser() {
                let s = &mut self.state;
                s.browser_search_focus = true;
                s.browser_search.place(s.browser_search.len(), false);
                s.browser_search.key_limited(key, ctrl, alt, shift, 1024);
                s.browser_scroll = 0.0;
                self.damage_browser_scroll();
                return true;
            }
        }
        false
    }

    /// A press on the browser's splitter: drags it; a double click gives the browser its default width (spec §9).
    fn browser_split_press(&mut self) {
        let now = crate::anim::now();
        let s = &mut self.state;
        let double = s.browser_split_click.is_some_and(|t| now.duration_since(t).as_millis() < 400);
        s.browser_split_click = if double { None } else { Some(now) };
        if double {
            s.browser_w = crate::views::BROWSER_W;
            save_width(s.browser_w);
            return self.invalidate();
        }
        let x=if crate::views::browser_right(s) {s.screen.0-self.mouse.0} else {self.mouse.0};
        self.drag = Some(Drag::BrowserSplit { dx: x - crate::views::browser_w(s) });
    }

    /// The splitter dragged so that the browser (its splitter included) ends at `right`: whole px, from its default width
    /// to half the window. Everything right of it moves, so the whole frame is repainted.
    pub(crate) fn browser_split_drag(&mut self, right: f32) {
        let s = &mut self.state;
        let w = right.min(s.screen.0 / 2.0).max(crate::views::BROWSER_W).round();
        if w != s.browser_w {
            s.browser_w = w;
            self.invalidate();
        }
    }

    /// A hovered row's scrolling label (spec §9): repainted whenever its offset moves; the scroll ends with the hover.
    pub(crate) fn marquee_tick(&mut self, now: std::time::Instant) {
        let hovered = self.state.browser_shown() && matches!(self.hover, Some(Action::BrowserRow(_)));
        let m = self.state.browser_marquee.get_mut();
        let Some(mq) = m.as_ref() else { return };
        if !hovered {
            *m = None;
            return;
        }
        let r = mq.rect;
        if view::marquee_offset(now.duration_since(mq.since).as_secs_f32(), mq.over) != mq.off {
            self.damage_rect(r);
        }
    }

    /// Include the splitter and scrollbar on either side of the workspace.
    pub(crate) fn damage_browser_scroll(&mut self) {
        let s = &self.state;
        if s.show_browser && (s.native_view.is_none() || s.native_view == Some(Win::Browser)) {
            self.damage_rect(crate::views::browser_rect(s));
        }
    }

    /// Wheel over the browser list.
    pub(crate) fn browser_wheel(&mut self, dy: f32) {
        let s = &mut self.state;
        s.catalog_hover = None;
        let max = view::max_scroll(s);
        self.smooth.browser_limit = Some(max);
        s.browser_scroll = (s.browser_scroll - dy * 3.0 * view::row_h(s)).clamp(0.0, max);
        if s.catalog_tooltip.take().is_some() {
            self.invalidate();
        } else {
            self.damage_browser_scroll();
        }
    }

    /// Mouse moved while an item is pressed: start the drag, move the label.
    pub(crate) fn browser_drag_move(&mut self, label: String, m0: (f32, f32), started: bool, item: Item) {
        let (x, y) = self.mouse;
        if !started && (x - m0.0).hypot(y - m0.1) < DRAG_START {
            return;
        }
        if let Some(Action::ToggleWin(win @ (Win::Playlist | Win::ChannelRack))) = self.top_hit(x, y).map(|h| &h.action) {
            let win = *win;
            let sample = matches!(item, Item::Sample(_) | Item::Samples(_));
            let switch = sample && crate::workspace_visibility::shown(HOVER_SAMPLE_VIEW);
            let open_playlist = win == Win::Playlist && !self.state.shown(win) && (sample || matches!(item, Item::File(_)));
            let restore = win.slot().filter(|&slot| switch && self.state.wins[slot].mini);
            // A floating window can cover the intended drop area even when the target is maximized.
            if (switch || open_playlist) && (restore.is_some() || self.state.z.last() != Some(&win)) {
                if let Some(slot) = restore { self.state.wins[slot].mini = false; }
                self.state.raise(win);
                self.invalidate();
            }
        }
        let paths=match &item{Item::Sample(p)=>vec![p.clone()],Item::Samples(p)=>p.clone(),_=>Vec::new()};
        if !paths.is_empty(){self.state.sample_drop.start(paths,false,self.state.native_view);crate::drop_preview::poll(self);}
        if !started {
            self.drag = Some(Drag::Browser { item, label: label.clone(), m0, started: true });
        }
        if let Some((_, ox, oy)) = self.state.browser_drag {
            self.damage_rect(view::ghost_rect(ox, oy));
        }
        self.state.browser_drag = Some((label, x, y));
        self.damage_rect(view::ghost_rect(x, y));
    }

    pub(crate) fn dragging_browser_samples(&self) -> bool {
        matches!(self.drag, Some(Drag::Browser { item: Item::Sample(_) | Item::Samples(_), .. }))
    }

    #[cfg(windows)]
    pub(crate) fn dragging_browser_effect(&self) -> bool {
        matches!(self.drag, Some(Drag::Browser {
            item: Item::Effect(_) | Item::Effects(_) | Item::EffectChains(_), ..
        }))
    }

    #[cfg(windows)]
    pub(crate) fn drop_browser_effect_at(&mut self, at: (f32, f32)) -> bool {
        if !self.dragging_browser_effect()
            || self.top_hit(at.0, at.1).and_then(|hit| hit.win) != Some(Win::Mixer)
        {
            return false;
        }
        if let Some(Drag::Browser { started, .. }) = &mut self.drag {
            *started = true;
        }
        self.mouse = at;
        self.mouse_up();
        true
    }

    /// Mouse capture can deliver a release to the detached Browser. The caller
    /// restores the main view so the drop uses its current hit targets.
    pub(crate) fn drop_browser_samples_on_main(&mut self, at: (f32, f32)) {
        debug_assert!(self.state.native_view.is_none());
        if self.dragging_browser_samples() {
            if let Some(Drag::Browser { started, .. }) = &mut self.drag {
                // Crossing into another window already constitutes a drag, even
                // when a move event was coalesced before the release.
                *started = true;
            }
            self.mouse = at;
            self.state.native_input = None;
            self.mouse_up();
        }
    }

    /// Release: drop the dragged item on whatever is under the mouse (spec §3).
    pub(crate) fn browser_drop(&mut self, item: Item, started: bool) {
        crate::browser_pick::release(&mut self.state, started);
        self.state.browser_drag = None;
        self.state.sample_drop.clear();
        self.invalidate();
        if !started {
            if !self.ctrl&&!self.shift {let key=self.state.browser_sel.clone();self.state.browser_samples.retain(|k|Some(k)==key.as_ref());}
            return;
        }
        // MIDI files use the same destination-aware import as external drops.
        if let Item::File(path)=&item {
            if crate::midi_file::is_midi_path(std::path::Path::new(path)) { return self.drop_file(path.into()); }
        }
        // A preset goes into the plugin under the mouse, or a new instance of its plugin (spec: plugins/presets.md).
        if let Item::Preset(path) = &item {
            self.state.message = crate::presets::dropped(self, std::path::Path::new(path));
            return;
        }
        // Plugin windows float above the main window: a sample released over one goes into that plugin.
        #[cfg(any(windows, target_os = "macos"))]
        if let Item::Sample(path) = &item {
            if self.sample_to_plugin_window(path) {
                return;
            }
        }
        #[cfg(any(windows, target_os = "macos"))]
        if matches!(&item, Item::Samples(_)) && self.plugin_window_under_cursor().is_some() {
            self.state.message = Some("Drop one sample at a time on this part of the plugin".into());
            return;
        }
        #[cfg(target_os = "linux")]
        {
            let paths = match &item {
                Item::Sample(p) => std::slice::from_ref(p),
                Item::Samples(paths) => paths.as_slice(),
                _ => &[],
            };
            if !paths.is_empty() {
                let frames: Vec<_> = self.editors.editors.iter().filter_map(|(&r,e)| Some((r,e.window.as_ref()?.hwnd() as u32))).collect();
                if !frames.is_empty() && let Some((row,sent)) = crate::plugin_window::drop_browser_files(&frames,paths) {
                    if sent { self.state.message = Some("Sent sample selection to the plugin".into()); }
                    else if paths.len() == 1 { self.file_on_plugin_window(row,paths[0].clone().into()); }
                    else { self.state.message = Some("This part of the plugin does not accept files".into()); }
                    self.invalidate();
                    return;
                }
            }
        }
        let samples = match &item {
            Item::Sample(path) => std::slice::from_ref(path),
            Item::Samples(paths) => paths.as_slice(),
            _ => &[],
        };
        if view::library::drop_samples(self, samples) { return; }
        if let Some(row)=crate::playlist_tracks::drops::header_at(self) {
            match &item {
                Item::Sample(path) => { crate::playlist_tracks::drops::sample(self,path.clone(),row);return; }
                Item::File(path) if view::file_icon(path)==crate::icons::Icon::FileAudio => { crate::playlist_tracks::drops::sample(self,path.clone(),row);return; }
                Item::Generator(index) => {
                    self.state.message=crate::playlist_tracks::drops::instrument(self,*index,row,self.state.playlist.pos,None);return;
                }
                Item::Samples(paths) => {crate::playlist_tracks::drops::samples(self,paths.clone(),row);return;}
                _=>{}
            }
        }
        // The other samples picked with this one go along (spec §12).
        let sounds: Vec<std::path::PathBuf> = match &item {
            Item::Sample(path) => std::iter::once(path.clone()).chain(crate::browser_pick::other_samples(&self.state, path)).map(Into::into).collect(),
            Item::Samples(paths) => paths.iter().map(Into::into).collect(),
            Item::File(path) if view::file_icon(path) == crate::icons::Icon::FileAudio => vec![path.into()],
            _ => Vec::new(),
        };
        if !sounds.is_empty() && let Some(strip) = self.mixer_drop_strip() {
            return crate::playlist_tracks::drops::on_mixer(self, sounds, strip);
        }
        let (x, y) = self.mouse;
        let win = self.top_hit(x, y).and_then(|h| h.win);
        let grid = self.pl_grid().filter(|g| g.contains(x, y) && win == Some(Win::Playlist));
        let placement_edge = grid.and_then(|_| self.playlist_placement_edge(x));
        let alt = self.alt;
        let s = &mut self.state;
        // Snapped playlist position under the mouse.
        let spot = grid.and_then(|grid| {
            let g = pl::PGeom::new(s, grid);
            // Under the last track of the attached mixer: a sound brings one with it, all else needs one that is there.
            let below = crate::attached_mixer::mirror_structure(s) && y >= g.y_of(pl::TRACKS);
            if below && !matches!(item, Item::Sample(_) | Item::Samples(_)) { return None; }
            Some((if below { pl::TRACKS } else { g.track_at(y) }, pl::snap_place(s, &g, g.tick_at(x), alt)))
        });
        match item {
            Item::Pattern(n) => {
                if let Some((track, tick)) = spot {
                    pl::snapshot_placement(s, "Playlist edit", [ClipSource::Pattern(n)]);
                    s.playlist.source = Some(ClipSource::Pattern(n));
                    s.playlist.picker = PickKind::Pattern;
                    let i = pl::place(s, track, tick);
                    s.playlist.remember_edge_placement(placement_edge, i);
                    s.playlist.sel = vec![i];
                } else if matches!(win, Some(Win::PianoRoll | Win::ChannelRack)) {
                    s.pattern = n;
                }
            }
            Item::Channel(c) => {
                let Some(ch) = s.project.channels.get(c) else { return };
                let (kind, index) = (ch.kind, ch.index);
                if let Some((track, tick)) = spot {
                    if matches!(kind, ChannelKind::AudioClip | ChannelKind::Automation) {
                        pl::snapshot_placement(s, "Playlist edit", [ClipSource::Channel(index)]);
                        s.playlist.source = Some(ClipSource::Channel(index));
                        s.playlist.picker = if kind == ChannelKind::AudioClip { PickKind::Audio } else { PickKind::Automation };
                        let i = pl::place(s, track, tick);
                        s.playlist.remember_edge_placement(placement_edge, i);
                        s.playlist.sel = vec![i];
                    } else {
                        s.message = Some("Only audio and automation channels go on the playlist; drop a pattern instead".into());
                    }
                } else if matches!(win, Some(Win::PianoRoll | Win::ChannelRack)) {
                    s.selected_channel = c;
                    s.rack.select_only(c);
                }
            }
            Item::Samples(paths)=>{
                if let Some((track,tick))=spot{self.import_stems(paths.into_iter().map(Into::into).collect(),track,tick);}
                else if win==Some(Win::ChannelRack){let row=crate::views::rack::row_at(s,y);self.samples_to_rack(paths,row);}
            }
            Item::Sample(path) => {
                // The other selected samples go along: each on the next track down, or as the next channel (spec §12).
                let more = crate::browser_pick::other_samples(s, &path);
                if let Some((track, tick)) = spot {
                    let name = path.rsplit(['/', '\\']).next().unwrap_or(&path).to_string();
                    s.message = Some(match pl::drop_audio_clip(s, &path, track, tick) {
                        Ok(i) => {
                            s.playlist.remember_edge_placement(placement_edge, i);
                            s.playlist.sel = vec![i];
                            s.raise(Win::Playlist);
                            format!("Added audio clip {name}")
                        }
                        Err(reason) => format!("{reason}: {name}"),
                    });
                } else if win == Some(Win::ChannelRack) {
                    let row = crate::views::rack::row_at(s, y);
                    self.samples_to_rack(std::iter::once(path).chain(more).collect(), row);
                }
            }
            Item::Generator(i) => {
                if spot.is_some() || win == Some(Win::ChannelRack) {
                    let replace = (win == Some(Win::ChannelRack)
                        && crate::views::rack::panel(&self.state).contains(x, y)
                        && crate::workspace_visibility::shown("enabled_rack-replace-on-browser-drop"))
                        .then(|| crate::views::rack::row_at(&self.state, y))
                        .flatten()
                        .filter(|&row| matches!(self.state.project.channels[row].kind, ChannelKind::Plugin | ChannelKind::Sampler));
                    let message = if let Some(row) = replace {
                        crate::plugin_menu::replace_generator(self, i, row)
                    } else {
                        crate::plugin_menu::add_generator(self, i, None)
                    };
                    if let Some(m) = message {
                        self.state.message = Some(m);
                    }
                }
            }
            // An effect dropped on the mixer goes into the slot under the mouse, else the current track's first free
            // slot (spec §3).
            Item::EffectChains(chains) => {
                if win == Some(Win::Mixer) {
                    let mut track = self.state.selected_mixer;
                    let mut slot = None;
                    for h in self.hits.iter().rev().filter(|h| h.win == Some(Win::Mixer) && h.rect.contains(x, y)) {
                        use crate::mixer::MHit;
                        match h.action {
                            Action::Mix(MHit::TrackSlot(t, k)) => { track = t; slot = Some(k); break; }
                            Action::Mix(MHit::Strip(t)) => { track = t; break; }
                            Action::Mix(MHit::SlotName(k) | MHit::SlotArrow(k)) => { slot = Some(k); break; }
                            _ => {}
                        }
                    }
                    crate::plugin_picker::chains::load_preset_chain(self, &chains, track, slot);
                }
            }
            Item::Effects(indices)=>{
                if win==Some(Win::Mixer){
                    let target=self.hits.iter().rev().find_map(|h|if h.rect.contains(x,y){match h.action{Action::Mix(crate::mixer::MHit::Strip(t)|crate::mixer::MHit::TrackSlot(t,_))=>Some(t),_=>None}}else{None});
                    if let Some(t)=target{crate::mixer::select(&mut self.state,t,false);}
                    let slot=match self.top_hit(x,y).map(|h|&h.action){Some(Action::Mix(crate::mixer::MHit::SlotName(k)|crate::mixer::MHit::SlotArrow(k)))=>Some(*k),Some(Action::Mix(crate::mixer::MHit::TrackSlot(t,k)))=>{let (t,k)=(*t,*k);crate::mixer::select(&mut self.state,t,false);Some(k)},_=>None};
                    self.state.message=crate::plugin_menu::add_effects(self,&indices,slot);
                }
            }
            Item::Effect(i) => {
                if win == Some(Win::Mixer) {
                    // A picker/database drop on a strip belongs to that track, even when another is selected.
                    if let Some(track)=self.hits.iter().rev().find_map(|h| {
                        if h.rect.contains(x,y) { if let Action::Mix(crate::mixer::MHit::Strip(t))=h.action {return Some(t);} } None
                    }) {crate::mixer::select(&mut self.state,track,false);}
                    let slot = match self.top_hit(x, y).map(|h| &h.action) {
                        Some(Action::Mix(crate::mixer::MHit::SlotName(k) | crate::mixer::MHit::SlotArrow(k))) => Some(*k),
                        Some(Action::Mix(crate::mixer::MHit::TrackSlot(t, k))) => {
                            let (track, slot) = (*t, *k);
                            crate::mixer::select(&mut self.state, track, false);
                            Some(slot)
                        }
                        _ => None,
                    };
                    if let Some(m) = crate::plugin_menu::add_effect(self, i, slot) {
                        self.state.message = Some(m);
                    }
                }
            }
            Item::Param(key, index) => {
                if let Some((track, tick)) = spot {
                    let msg = self.params_drop(key, index, track, tick);
                    self.state.message = msg;
                }
            }
            Item::None | Item::File(_) | Item::History(_) | Item::Preset(_) => {}
        }
    }

    /// A folder dropped on the window becomes an All-tab root, opened and selected (spec §6).
    pub(crate) fn locate_browser_sample(&mut self, path: std::path::PathBuf) {
        if !path.is_file() {
            self.state.message = Some(format!("Sample file unavailable: {}", path.display()));
            self.invalidate();
            return;
        }
        let Some(folder) = path.parent() else { return };
        let s = &mut self.state;
        s.show_browser = true;
        s.browser_auto_hidden = false;
        tab_clones::select_base(s, 0);
        s.browser_search.clear();
        if view::opt(s, view::OPT_SINGLE_FOLDER) {
            s.browser_single_folders[0] = Some(folder.into());
        }
        let roots = view::library_roots(s);
        let root = roots
            .into_iter()
            .filter(|r| path.starts_with(r))
            .max_by_key(|r| r.components().count())
            .unwrap_or_else(|| {
                let p = folder.to_owned();
                if !s.browser_folders.contains(&p) {
                    s.browser_folders.push(p.clone());
                }
                p
            });
        let base = if view::opt(s, view::OPT_SINGLE_FOLDER) {
            folder
        } else {
            root.as_path()
        };
        let mut key = view::disk_key(base);
        if let Ok(relative) = path.strip_prefix(base) {
            for part in relative.components() {
                s.browser_open.insert(key.clone());
                key.push('/');
                key.push_str(&part.as_os_str().to_string_lossy());
            }
        }
        *s.browser_index.borrow_mut() = Default::default();
        s.browser_dirs.borrow_mut().remove(folder);
        s.browser_sel = Some(key);
        reveal(s);
        self.invalidate();
    }

    pub(crate) fn add_browser_folder(&mut self, path: std::path::PathBuf) {
        let s = &mut self.state;
        if !s.browser_folders.contains(&path) {
            s.browser_folders.push(path.clone());
            save_folders(s);
        }
        tab_clones::select_base(s, 0);
        s.browser_single_folders[0] = None;
        s.browser_search.clear();
        let key = view::disk_key(&path);
        s.browser_open.insert(key.clone());
        select(s, &key);
        reveal(s);
        s.message = Some(format!("Browser: added {}", path.display()));
        self.invalidate();
    }

    pub(crate) fn browser_empty_menu(&mut self,x:f32,y:f32) {
        let mut items: Vec<_> = view::library::new_folder_item(&self.state).into_iter().collect();
        if crate::workspace_visibility::shown(EMPTY_ACTIONS) {
            if !items.is_empty() { items.push(PItem::sep()); }
            items.extend(empty_menu());
        }
        if items.is_empty() { return; }
        self.state.playlist.popup=Some(Popup {x,y,items,sub:None,scroll:[0;2],cascade:Vec::new()});
        self.invalidate();
    }

    /// Right click on row `i` (spec §8): selects it and opens its menu at the mouse; returns whether there was a row.
    pub(crate) fn browser_row_menu(&mut self, i: usize, x: f32, y: f32) -> bool {
        let s = &mut self.state;
        let Some(row) = view::rows(s).into_iter().nth(i) else { return false };
        if s.browser_samples.contains(&row.key) {
            focus_row(s, &row.key);
        } else {
            select(s, &row.key);
        }
        s.playlist.popup = Some(Popup { x, y, items: row_menu(s, &row), sub: None, scroll: [0; 2], cascade: Vec::new() });
        self.invalidate();
        true
    }

    /// Send the clicked sample, preset or MIDI file to the current instrument.
    pub(crate) fn browser_row_middle(&mut self, i: usize) -> bool {
        let Some(row) = view::rows(&self.state).into_iter().nth(i) else { return false };
        select(&mut self.state, &row.key);
        match row.item {
            Item::Sample(_) => self.state.message = self.browser_row_cmd(RowCmd::Send),
            Item::Preset(path) => {
                let target = sample_target(&self.state);
                self.state.message = if self.plugins.hosted.contains_key(&target) {
                    crate::presets::load_into(self, target, std::path::Path::new(&path))
                } else {
                    Some("Select a compatible plugin to load this preset".into())
                };
            }
            Item::File(path) if crate::midi_file::is_midi_path(std::path::Path::new(&path)) => {
                if crate::piano::channel(&self.state).is_some() {
                    self.midi_drop(path.into(), true, None);
                } else {
                    self.state.message = Some("Select a channel to receive these MIDI notes".into());
                }
            }
            _ => {}
        }
        self.invalidate();
        true
    }

    /// A row menu command on the selected row (spec §8); returns a message.
    fn browser_row_cmd(&mut self, c: RowCmd) -> Option<String> {
        let s = &mut self.state;
        let row = view::rows(s).into_iter().find(|r| s.browser_sel.as_ref() == Some(&r.key))?;
        let sample = match &row.item {
            Item::Sample(p) => Some(p.clone()),
            _ => None,
        };
        match c {
            RowCmd::OpenFile => {
                let path = crate::browser_pick::openable(&row)?;
                self.browser_open_file(path);
                return None;
            }
            RowCmd::Toggle => {
                if !s.browser_open.remove(&row.key) {
                    s.browser_open.insert(row.key);
                }
                s.browser_scroll = s.browser_scroll.min(view::max_scroll(s));
            }
            // What a click on the row does, without the click's open / close.
            RowCmd::Activate => match row.item {
                Item::Pattern(n) => s.pattern = n,
                Item::Channel(c) => {
                    s.selected_channel = c;
                    s.rack.select_only(c);
                }
                Item::History(e) => return crate::history::go_to(s, e),
                _ => {}
            },
            RowCmd::Pattern(pc) => {
                let Item::Pattern(n) = row.item else { return None };
                s.pattern = n;
                return self.pattern_cmd(pc);
            }
            RowCmd::ChannelWindow => {
                let Item::Channel(i) = row.item else { return None };
                if s.hosted_rows.contains(&i) {
                    s.pending_open = Some(i);
                } else {
                    self.open_channel_window(i);
                }
            }
            RowCmd::Preview => self.preview_sample(&sample?),
            RowCmd::PlaceSequential(separate) => {
                let path = sample?;
                let paths = if s.browser_samples.contains(&row.key) {
                    view::rows(s).into_iter().filter(|r| s.browser_samples.contains(&r.key))
                        .filter_map(|r| if let Item::Sample(path) = r.item { Some(path) } else { None })
                        .collect()
                } else {
                    vec![path]
                };
                return Some(match pl::place_audio_sequence(s, &paths, separate) {
                    Ok(count) => format!("Placed {count} audio files in sequence"),
                    Err(error) => error.into(),
                });
            }
            RowCmd::Send => {
                let p=sample?;
                let target=sample_target(s);
                if s.project.channels.get(target).is_some_and(|ch|ch.kind.is_sampler()){
                    return send_sample_to(s,target,&p,&row.label);
                }
                let ok=self.editors.browser_sample_to_plugin(&mut self.state.session.plugins,target,&crate::plugins::resolve_sample(&p));
                return Some(if ok {"Sample sent to plugin".into()} else {"The selected plugin did not accept this sample".into()});
            }
            RowCmd::NewChannel => {self.sample_to_channel(sample?,None); if !self.alt {self.open_channel_window(self.state.selected_channel);}}
            RowCmd::Instrument(index) => {
                let path=crate::plugins::resolve_sample(&sample?);
                if let Err(e)=os_engine::sample::load_shared(std::path::Path::new(&path)){return Some(format!("Cannot load sample: {e}"));}
                crate::plugin_menu::add_generator(self,index,None);
                if let Some((row,i))=self.state.pending_plugin {self.state.browser_plugin_sample=Some((row,i,path));}
            }
            RowCmd::AudioEditor => return self.browser_audio_editor(&crate::plugins::resolve_sample(&sample?)),
            RowCmd::PitchEditor => {
                let mut items: Vec<_> = crate::ara::choices(self).iter().enumerate()
                    .map(|(i, editor)| PItem::new(editor.name.clone(), Cmd::Browser(BCmd::Row(RowCmd::PitchWith(i)))))
                    .collect();
                if items.is_empty() { items.push(PItem::head("No ARA pitch editors found")); }
                items.push(PItem::new("Scan for ARA editors...", Cmd::AraScan));
                self.state.playlist.popup = Some(crate::playlist::Popup {
                    x: self.mouse.0, y: self.mouse.1, items, sub: None, scroll: [0; 2], cascade: Vec::new(),
                });
            }
            RowCmd::WarpEditor|RowCmd::PitchWith(_) => {
                let path=crate::plugins::resolve_sample(&sample?);
                let tick=s.playlist.pos;
                let ci=match crate::playlist::import_audio_clip(&mut self.state,&path,0,tick) {Ok(ci)=>ci,Err(e)=>return Some(e.into())};
                self.state.raise(crate::app::Win::Playlist);
                if let RowCmd::PitchWith(index) = c { return crate::ara::choose(self, ci, index); }
                return crate::warp::open(self,ci).err();
            }
            RowCmd::ParentFolder => {let p=std::path::PathBuf::from(crate::plugins::resolve_sample(&sample?));open_folder(p.parent()?);}
            RowCmd::Trash => {
                let path=std::path::PathBuf::from(crate::plugins::resolve_sample(&sample?));
                use crate::dialog::{Kind,Msg,Then,Answer};
                self.show_msg(Msg::new(Kind::Question,"Delete sample",vec![(format!("Move {} to the system trash?",path.display()),false)],&[Answer::Yes,Answer::Cancel],Then::TrashBrowserSample(path)));
            }
            RowCmd::ShellMenu => {
                #[cfg(windows)] {
                    let path=crate::plugins::resolve_sample(&sample?);
                    let result=crate::browser_files::shell_menu(std::path::Path::new(&path));
                    reread(s);
                    return result.err();
                }
            }
            RowCmd::EditTags(add) => {
                let key=crate::plugins::resolve_sample(&sample?);
                let mut text=s.browser_tags.get(&key).map_or_else(String::new,|v|v.join(", "));
                if add && !text.is_empty(){text.push_str(", ");}
                s.browser_tag_edit=Some((key,text.as_str().into()));s.browser_search_focus=true;
                return Some("Sample tags: separate with commas; Enter saves, Esc cancels".into());
            }
            RowCmd::ToggleTag(i) => {
                let tag=tag_list(s).get(i)?.clone();let key=crate::plugins::resolve_sample(&sample?);
                let v=s.browser_tags.entry(key).or_default();
                if v.contains(&tag){v.retain(|t|t!=&tag);}else{v.push(tag);}
                save_tags(s);
            }
            RowCmd::OpenFolder => open_folder(&row.path?),
            RowCmd::ShowInFolder => {
                let path = sample.as_ref().map(|p| std::path::PathBuf::from(crate::plugins::resolve_sample(p))).or(row.path)?;
                return crate::theme_library::show_in_folder(&path).err().map(|e| format!("Could not reveal this item: {e}"));
            }
            // File ▸ Browser extra search folders, the root's Browser name selected for typing.
            RowCmd::Rename => {
                let i = s.browser_folders.iter().position(|f| Some(f) == row.path.as_ref())?;
                self.open_settings(crate::views::settings::FILE);
                self.search_folder_cell(i, crate::search_folders::Col::Name);
            }
            RowCmd::Favorite => {
                let path = sample.as_ref().map(|p|std::path::PathBuf::from(crate::plugins::resolve_sample(p))).or(row.path)?;
                let mut paths = favorites();
                if paths.contains(&path) { paths.retain(|p| p != &path); } else { paths.push(path); }
                crate::prefs::set_text("browser_favorites", &serde_json::to_string(&paths).unwrap_or_default());
                s.browser_scroll = s.browser_scroll.min(view::max_scroll(s));
            }
            RowCmd::Remove => return Some(remove_root(s, &row.path?)),
        }
        None
    }
}

pub(crate) fn load_tags()->std::collections::BTreeMap<String,Vec<String>> {
    crate::prefs::text("browser_sample_tags").and_then(|v|serde_json::from_str(&v).ok()).unwrap_or_default()
}
fn save_tags(s:&crate::app::State) {
    s.browser_index.borrow_mut().clear_hits();
    if let Ok(text)=serde_json::to_string(&s.browser_tags){crate::prefs::set_text("browser_sample_tags",&text);}
}
fn tag_list(s:&crate::app::State)->Vec<String>{
    s.browser_tags.values().flatten().cloned().collect::<std::collections::BTreeSet<_>>().into_iter().collect()
}
impl App {
    fn browser_audio_editor(&mut self,path:&str)->Option<String>{
        let file=std::path::Path::new(path);
        let wav=file.extension().is_some_and(|ext|ext.eq_ignore_ascii_case("wav"));
        let sample=wav.then(||std::fs::read(file).ok().and_then(|b|tesla::wav::read(&b).ok())).flatten().or_else(||{
            let s=os_engine::sample::load_shared(file).ok()?;
            Some(tesla::sample::Sample::from_channels(s.rate,vec![s.left.clone(),s.right.clone()],tesla::sample::Format::Float32))
        });
        let Some(sample)=sample else {return Some("Unable to read this audio file".into())};
        if self.tesla_for_recording(0, |s| { s.sample = sample; s.path = path.into(); }) {
            Some(format!("Opened {} in Tesla", file.display()))
        } else {
            self.state.message.clone()
        }
    }
    pub(crate) fn browser_trash_sample(&mut self,path:&std::path::Path) {
        self.state.message=Some(match crate::browser_files::trash(path) {
            Ok(())=>{
                self.state.browser_tags.remove(&path.to_string_lossy().into_owned());save_tags(&self.state);
                let mut f=favorites();f.retain(|p|p!=path);
                crate::prefs::set_text("browser_favorites",&serde_json::to_string(&f).unwrap_or_default());
                reread(&mut self.state);format!("Moved {} to trash",path.display())
            }
            Err(e)=>e,
        }); self.invalidate();
    }
}

/// A dropped folder root out of the browser (spec §6, §8), with its Browser name and its open nodes.
fn remove_root(s: &mut crate::app::State, path: &std::path::Path) -> String {
    let key = view::disk_key(path);
    s.browser_folders.retain(|f| f != path);
    s.browser_names.remove(path);
    save_folders(s);
    let below = format!("{key}/");
    s.browser_open.retain(|k| *k != key && !k.starts_with(&below));
    s.browser_scroll = s.browser_scroll.min(view::max_scroll(s));
    format!("Removed {} from the browser", path.display())
}

/// Opens folder `dir` in the system's file manager (tests: nothing).
fn open_folder(dir: &std::path::Path) {
    if cfg!(test) {
        return;
    }
    #[cfg(windows)]
    let _ = std::process::Command::new("explorer").arg(dir).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(dir).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
}

/// `browser.txt` in the user folder: `width=` the browser's width in px (anything else, or missing, = the default).
fn width_file() -> Option<std::path::PathBuf> {
    if cfg!(test) {
        return None;
    }
    os_paths::user_file("browser.txt")
}

fn parse_width(text: &str) -> f32 {
    let w = text.lines().filter_map(|l| l.split_once('=')).find(|(k, _)| k.trim() == "width").and_then(|(_, v)| v.trim().parse::<f32>().ok());
    w.filter(|w| w.is_finite()).map_or(crate::views::BROWSER_W, |w| w.max(crate::views::BROWSER_W))
}

/// The browser's width kept from the last run (spec §9; tests: the default).
pub(crate) fn load_width() -> f32 {
    width_file().and_then(|p| std::fs::read_to_string(p).ok()).map_or(crate::views::BROWSER_W, |t| parse_width(&t))
}

/// Keeps the browser's width for the next run.
pub(crate) fn save_width(w: f32) {
    let Some(p) = width_file() else { return };
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(p, format!("width={w}\n"));
}

/// `browser_folders.txt` in the user folder (`os_paths::user_dir`): one dropped folder per line (spec §6), its Browser
/// name after a tab when it has one (`crate::search_folders::file_text`).
fn folders_file() -> Option<std::path::PathBuf> {
    if cfg!(test) {
        return None;
    }
    os_paths::user_file("browser_folders.txt")
}

fn read_folders_from(path: &std::path::Path) -> Vec<(std::path::PathBuf, String)> {
    std::fs::read_to_string(path).map(|text|crate::search_folders::parse_file(&text)).unwrap_or_default()
}
fn read_folders() -> Vec<(std::path::PathBuf, String)> {
    folders_file().map(|p|read_folders_from(&p)).unwrap_or_default()
}

pub(crate) fn load_folders() -> Vec<std::path::PathBuf> {
    read_folders().into_iter().map(|f| f.0).collect()
}

/// The dropped folders' Browser names.
pub(crate) fn load_names() -> std::collections::BTreeMap<std::path::PathBuf, String> {
    read_folders().into_iter().filter(|f| !f.1.is_empty()).collect()
}

/// Keeps the dropped folders and their names.
pub(crate) fn save_folders(s: &crate::app::State) {
    let Some(p) = folders_file() else { return };
    let _ = write_folders_to(&p,s);
}
fn write_folders_to(p: &std::path::Path, s: &crate::app::State) -> std::io::Result<()> {
    if let Some(d)=p.parent() {std::fs::create_dir_all(d)?;}
    std::fs::write(p,crate::search_folders::file_text(&s.browser_folders,&s.browser_names))
}

/// The menu bar's ways into the browser (spec: ui/browser-commands.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Jump {
    /// VIEW's Browser section: this section of the Current project tree (§1).
    Section(&'static str),
    /// VIEW > Plugin database (Shift+F8), ADD > Browse plugin database: the Plugin database tab (§1, §2).
    PluginDb,
    /// TOOLS > Browser find... (Ctrl+F): the keyboard goes to the search field (§3).
    Find,
    /// PATTERNS > Open in project browser (Shift+Ctrl+P): the Patterns section, the other sections left as they are (§4).
    Patterns,
    /// Upstream's plugin library entries (all installed plugins, presets, effects only): the Plugin database tab here.
    Installed,
    Presets,
    DbEffects,
}

impl Jump {
    /// Whether the jump has somewhere to go: a section the tree does not list has not, and its entry stays greyed out.
    pub fn available(self) -> bool {
        match self {
            Jump::Section(name) => view::section_key(name).is_some(),
            _ => true,
        }
    }

    /// The jump behind entry `label` of menu `menu`. `None` for other entries or sections the tree does not list.
    pub fn from_label(menu: usize, label: &str) -> Option<Jump> {
        use crate::views::menus::{ADD_MENU, TOOLS_MENU, VIEW};
        let j = match (menu, label) {
            (VIEW | crate::views::menus::EDIT_MENU, "Undo history") => Jump::Section("History"),
            (VIEW, "Patterns") => Jump::Section("Patterns"),
            (VIEW, "Generators in use") => Jump::Section("Generators"),
            (VIEW, "Effects in use") => Jump::Section("Effects"),
            (VIEW, "Remote control") => Jump::Section("Remote control"),
            (VIEW, "Plugin database") | (ADD_MENU, "Browse plugin database") => Jump::PluginDb,
            (TOOLS_MENU, "Browser find...") => Jump::Find,
            _ => return None,
        };
        match j {
            Jump::Section(name) => view::section_key(name).map(|_| j),
            _ => Some(j),
        }
    }
}

/// Options-menu commands (spec §4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BCmd {
    /// Sort files by ▸ Name (0), Type (1), Date (2); 3 turns Group over (`crate::browser_pick`, spec §12).
    Sort(u8),
    /// Show icons and text on tabs ▸ Auto (0), Icons (1), Text (2) (spec §4).
    Tabs(u8),
    /// A way into the browser (`browser_jump`).
    Jump(Jump),
    /// Upstream's plugin star (favourites): not kept by this browser.
    Star(usize),
    LoadSample,
    OpenFiles,
    CatalogFilter(usize),
    Library(view::library::Control),
    /// Find previous (-1) / next (1).
    AddFolder,
    StarterPack,
    ConfigureFolders,
    SupportedFiles,
    UseCustomFileFilters,
    FilterFileType(file_filter::Kind),
    EditFileExtensions(file_filter::Extensions),
    ResetCustomFileFilters,
    /// The list `n` (`Action::BrowserTab`).
    Tab(usize),
    CloneTab(usize),
    CloseTabCopy(usize),
    Detach,
    Find(isize),
    Toggle(&'static str),
    /// Navigation history back (-1) / forward (1).
    History(isize),
    /// Send previous (-1) / next (1) sample to the selected channel.
    Send(isize),
    Collapse,
    Reread,
    Rescan,
    /// A row menu command (spec §8), on the selected row (the right click selected it).
    Row(RowCmd),
}

/// What a row menu entry does (spec §8).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RowCmd {
    /// Open / close the node.
    Toggle,
    /// What a click on the row does: the pattern or channel selected, the project taken to the history step.
    Activate,
    /// The row's pattern made current, then this PATTERNS command.
    Pattern(crate::patterns::Cmd),
    /// The channel's window (its plugin's, Lemon Sampler's, or the channel settings).
    ChannelWindow,
    /// A sample played (§7), loaded into the selected channel, or into a new Lemon Sampler channel.
    Preview,
    PlaceSequential(bool),
    Send,
    NewChannel,
    AudioEditor, WarpEditor, PitchEditor, PitchWith(usize), Instrument(usize),
    ParentFolder, Trash, EditTags(bool), ToggleTag(usize), ShellMenu,
    /// A disk folder opened in the system's file manager; a disk file shown there, selected in its folder.
    OpenFolder,
    ShowInFolder,
    /// A dropped folder root: its Browser name typed in File ▸ Browser extra search folders; out of the browser.
    Rename,
    Remove,
    Favorite,
    /// A project or MIDI file opened, as a double click or Enter opens it (spec §12).
    OpenFile,
}

/// The row menu's way to the system's file manager: a folder, a file.
#[cfg(windows)]
const FILE_MANAGER: [&str; 2] = ["Open in Explorer", "Show in Explorer"];
#[cfg(target_os = "macos")]
const FILE_MANAGER: [&str; 2] = ["Open in Finder", "Show in Finder"];
#[cfg(all(unix, not(target_os = "macos")))]
const FILE_MANAGER: [&str; 2] = ["Open in file manager", "Show in file manager"];

/// A row's menu (spec §8): Open / Close for a node, what the row's kind offers, the file manager for a disk entry, then
/// the structure commands every row has.
pub fn row_menu(s: &crate::app::State, row: &view::Row) -> Vec<PItem> {
    use crate::patterns::Cmd as P;
    use crate::rack::RCmd;
    let r = |label: &'static str, c: RowCmd| PItem::new(label, Cmd::Browser(BCmd::Row(c)));
    let sep = |items: &mut Vec<PItem>| {
        if items.last().is_some_and(|i| !i.sep) {
            items.push(PItem::sep());
        }
    };
    let mut items = view::library::row_menu(s,row);
    if let Some(open) = row.open {
        // While searching every node shows open.
        let it = r(if open { "Close" } else { "Open" }, RowCmd::Toggle);
        items.push(if s.browser_search.is_empty() { it } else { it.off() });
    }
    match row.item {
        Item::Pattern(_) => {
            let p = |label: &'static str, c: P| r(label, RowCmd::Pattern(c));
            items.extend([
                r("Select pattern", RowCmd::Activate),
                PItem::sep(),
                p("Rename and color...", P::Rename),
                p("Change color...", P::ChangeColor),
                p("Clone", P::Clone),
                p("Delete", P::Delete),
                PItem::sep(),
                p("Select in playlist", P::SelectInPlaylist),
            ]);
            if crate::workspace_visibility::shown(crate::patterns::SPLIT_VISIBILITY) {
                items.push(p("Split by channel", P::SplitByChannel));
            }
        }
        Item::Channel(c) => {
            let k = |label: &'static str, rc: RCmd| PItem::new(label, Cmd::Rack(rc));
            items.extend([
                r("Select channel", RowCmd::Activate),
                r("Show window", RowCmd::ChannelWindow),
                k("Piano roll", RCmd::PianoRoll(c)),
                PItem::sep(),
                k("Rename, color and icon...", RCmd::Rename(c)),
                k("Clone", RCmd::Clone(c)),
                k("Delete...", RCmd::Delete(c)),
            ]);
        }
        Item::Sample(_) => {
            let send = r("Send to selected channel or focused plugin", RowCmd::Send);
            let target=sample_target(s);
            let accepts=s.project.channels.get(target).is_some_and(|c| c.kind.is_sampler()) || s.hosted_rows.contains(&target) || target>=crate::plugins::FX_KEY;
            items.extend([if accepts {send} else {send.off()},r("Open in new channel",RowCmd::NewChannel),
                r("Preview",RowCmd::Preview),PItem::sep(),r("Edit in audio editor (Tesla)",RowCmd::AudioEditor),
                r("Edit in pitch corrector (ARA)...",RowCmd::PitchEditor),r("Edit audio timing in Playlist...",RowCmd::WarpEditor),
                r("Open in new sampler channel",RowCmd::NewChannel)]);
            if crate::workspace_visibility::shown("visible_browser-place-sequential") {
                items.push(PItem::sub("Place in Playlist sequence", vec![
                    r("On one track", RowCmd::PlaceSequential(false)).key("Ctrl+Enter"),
                    r("Across separate tracks", RowCmd::PlaceSequential(true)),
                ]));
            }
            for e in &s.plugdb.lists.gens {
                let name=e.name.to_lowercase();
                let chop=crate::plugins::canonical_name(&e.name)=="ML Chop";
                let ext=cfg!(windows) && ["fruity granulizer","fruity slicer","fruity slicer 2","slicex"].iter().any(|n| name==*n);
                if chop||ext {items.push(PItem::new(format!("Open in new {} channel",e.label),Cmd::Browser(BCmd::Row(RowCmd::Instrument(e.index)))));}
            }
            let mut system=vec![r("Open parent folder",RowCmd::ParentFolder),r("Locate file",RowCmd::ShowInFolder),r("Delete file...",RowCmd::Trash)];
            if cfg!(windows) {system.insert(0,r("Windows shell menu...",RowCmd::ShellMenu));}
            items.push(PItem::sub("System",system));
            if let Item::Sample(ref path)=row.item {
                let key=crate::plugins::resolve_sample(path);
                let tagged=s.browser_tags.get(&key);
                let fav=favorites().contains(&std::path::PathBuf::from(&key));
                let mut tags=vec![r("Favorite",RowCmd::Favorite).mark(crate::playlist::Mark::Check(fav)),PItem::sep()];
                for (i,tag) in tag_list(s).into_iter().enumerate(){
                    tags.push(PItem::new(tag.clone(),Cmd::Browser(BCmd::Row(RowCmd::ToggleTag(i)))).mark(crate::playlist::Mark::Check(tagged.is_some_and(|v|v.contains(&tag)))));
                }
                tags.extend([r("Add tags...",RowCmd::EditTags(true)),r("Edit tags...",RowCmd::EditTags(false))]);
                items.push(PItem::sub("Tags",tags));
            }
        }
        Item::Generator(index) => items.push(PItem::new("Add to channel rack", Cmd::Plugin(crate::plugin_menu::PlugCmd::Generator { index, after: None }))),
        Item::Effect(index) => items.push(PItem::new("Add to selected mixer track", Cmd::Plugin(crate::plugin_menu::PlugCmd::Effect { index, slot: None }))),
        Item::History(_) => items.push(r("Go to this step", RowCmd::Activate)),
        // Into the selected channel's plugin (spec: plugins/presets.md "Browser").
        Item::Preset(ref p) => {
            let key = s.selected_channel;
            let it = PItem::new("Load into selected channel", Cmd::Preset(crate::presets::PCmd::Load(key, p.into())));
            items.push(if s.hosted_rows.contains(&key) { it } else { it.off() });
        }
        Item::None | Item::File(_) | Item::Param(..) | Item::Effects(_) | Item::EffectChains(_) | Item::Samples(_) => {}
    }
    if let Some(path) = row.path.as_ref().filter(|_| !matches!(row.item,Item::Sample(_))) {
        sep(&mut items);
        items.push(r(if favorites().contains(path) { "Remove from Favorites" } else { "Add to Favorites" }, RowCmd::Favorite));
        items.push(if row.open.is_some() { r(FILE_MANAGER[0], RowCmd::OpenFolder) } else { r(FILE_MANAGER[1], RowCmd::ShowInFolder) });
        if s.browser_folders.contains(path) && row.key == view::disk_key(path) {
            items.extend([r("Rename...", RowCmd::Rename), r("Remove from browser", RowCmd::Remove)]);
        }
    }
    sep(&mut items);
    items.extend([
        PItem::new("Collapse structure", Cmd::Browser(BCmd::Collapse)).key("Ctrl+Up"),
        PItem::new("Refresh Browser", Cmd::Browser(BCmd::Reread)).key("Ctrl+R"),
    ]);
    items
}

/// How far right of the browser the mouse goes before Auto-hide puts it away.
const AUTOHIDE_MARGIN: f32 = 24.0;

/// Browser options > Auto-hide (spec §4), on a mouse move to (`x`, `y`): the browser goes away once the mouse is well
/// right of it, and comes back when the mouse reaches the window's left edge under the toolbar. It stays while its
/// search box has the keys or one of its menus is open. Returns whether it came or went.
pub fn autohide_move(s: &mut crate::app::State, x: f32, y: f32) -> bool {
    let was = s.browser_tucked;
    if !s.show_browser || !view::opt(s, view::OPT_AUTOHIDE) {
        s.browser_tucked = false;
    } else if was {
        s.browser_tucked = !(x <= 1.0 && y >= crate::views::work_y(s));
    } else {
        let busy = s.browser_search_focus || s.playlist.popup.is_some() || s.menu_open.is_some();
        s.browser_tucked = !busy && x > crate::views::browser_w(s) + AUTOHIDE_MARGIN;
    }
    s.browser_tucked != was
}

/// The browser options menu, from the FL screenshot (spec §4).
pub fn options_menu(s: &crate::app::State) -> Vec<PItem> {
    crate::menu_layout::Menu::Browser.apply(default_options_menu(s))
}

pub(crate) fn default_options_menu(s: &crate::app::State) -> Vec<PItem> {
    let b = |label: &'static str, c: BCmd| PItem::new(label, Cmd::Browser(c));
    let t = |label: &'static str, k: &'static str| b(label, BCmd::Toggle(k)).mark(Mark::Check(view::opt(s, k)));
    let searching=!s.browser_search.is_empty();
    let find=|label,key,dir| {let item=b(label,BCmd::Find(dir)).key(key);if searching {item}else{item.off()}};
    let mut optional_tabs=vec![t("Plugin database",view::OPT_PLUGINS),t("Plugin presets",view::OPT_PRESETS),t("Parameters",view::OPT_PARAMETERS)];
    let mut appearance=vec![t("Dock on right",view::OPT_RIGHT),t("Auto-hide browser",view::OPT_AUTOHIDE)];
    if !view::library::enabled() {
        optional_tabs.insert(0,t("Current project",view::OPT_PROJECT));
        appearance.push(t("Search box on top",view::OPT_TOP));
    }
    appearance.push(t("High contrast text",view::OPT_CONTRAST));
    let mut items = vec![
        // On every platform, as the empty browser's menu offers it (`empty_menu`): the folder picker is the program's own.
        b("Add sample folder...",BCmd::AddFolder),
        PItem::sub("Content",vec![
            t("Single Folder View",view::OPT_SINGLE_FOLDER),
            t("Show generators and effects in Samples",view::OPT_TREE_PLUGINS),
            PItem::sub("Browser tabs",optional_tabs),
            b("Configure sample folders...",BCmd::ConfigureFolders),
            b("Refresh plugin list",BCmd::Rescan),
            b(if crate::starter_pack::busy(){"Cancel Starter Pack download"}else{"Download Starter Pack"},BCmd::StarterPack),
        ]),
        PItem::sub("Audio preview",vec![t("Show preview panel",view::OPT_PANEL),t("Play full sample / track",view::OPT_PREVIEW)]),
        b(if s.native_detached.contains(&crate::app::Win::Browser) {"Dock Browser"} else {"Detach Browser"}, BCmd::Detach),
        PItem::sub("Appearance",appearance),
        PItem::sub("Search",vec![find("Find previous","F2",-1),find("Find next","F3",1),PItem::sep(),t("Type to filter",view::OPT_TYPE),t("Show parent folders",view::OPT_PARENTS),t("Include folders",view::OPT_FOLDERS)]),
        PItem::sub("Navigation",vec![b("Back",BCmd::History(-1)),b("Forward",BCmd::History(1)),PItem::sep(),b("Collapse folders",BCmd::Collapse).key("Ctrl+Up"),b("Refresh folders",BCmd::Reread).key("Ctrl+R")]),
        PItem::sub("Send to selected channel",vec![b("Previous sample",BCmd::Send(-1)).key("Shift+Up"),b("Next sample",BCmd::Send(1)).key("Shift+Down")]),
    ];
    if crate::workspace_visibility::shown(tab_clones::VISIBILITY) {
        let id = s.browser_tab_clones.active_id().unwrap_or(s.browser_tab);
        if tab_clones::builtin_name(id).is_some() || s.browser_tab_clones.name(id).is_some() {
            let item = b("Clone this tab", BCmd::CloneTab(id));
            items.insert(0, if s.browser_tab_clones.can_add() { item } else { item.off() });
        }
        if s.browser_tab_clones.name(id).is_some() {
            items.insert(1, b("Close this tab", BCmd::CloseTabCopy(id)));
        }
    }
    if crate::workspace_visibility::shown(file_filter::VISIBILITY) {
        let filter = &s.browser_file_filter;
        let mut custom = vec![
            b("Use custom filters", BCmd::UseCustomFileFilters).mark(Mark::Check(filter.custom && !filter.supported_only)),
            PItem::sep(),
        ];
        custom.extend(file_filter::Kind::CHOICES.into_iter().map(|(kind, name)| {
            b(name, BCmd::FilterFileType(kind)).mark(Mark::Check(filter.shown(kind)))
        }));
        custom.push(PItem::sep());
        custom.extend([file_filter::Extensions::Show, file_filter::Extensions::Hide].map(|target| {
            let extensions = filter.extensions(target);
            let label = if extensions.is_empty() { format!("{}…", target.label()) }
                else { format!("{} ({})…", target.label(), extensions.len()) };
            PItem::new(label, Cmd::Browser(BCmd::EditFileExtensions(target)))
        }));
        custom.push(b("Reset custom filters", BCmd::ResetCustomFileFilters));
        items.insert(0, PItem::sub("Custom filters", custom));
        items.insert(0, b("Supported files only", BCmd::SupportedFiles).mark(Mark::Check(filter.supported_only)));
    }
    items
}

pub(crate) fn refresh_preset_folders(s:&mut crate::app::State) {
    s.browser_dirs.borrow_mut().clear();
    s.browser_library.presets.borrow_mut().clear();
}

/// Reread structure (spec §4): folders are read from disk again; open nodes and the selection stay.
fn reread(s: &mut crate::app::State) {
    refresh_preset_folders(s);
    *s.browser_index.borrow_mut() = Default::default();
    s.browser_scroll = s.browser_scroll.min(view::max_scroll(s));
}

/// Select a row and record it in the navigation history (spec §4).
pub(crate) fn select(s: &mut crate::app::State, key: &str) {
    s.browser_samples.clear();s.browser_sample_anchor=Some(key.to_string());
    focus_row(s, key);
}

fn focus_row(s: &mut crate::app::State, key: &str) {
    s.browser_sel = Some(key.to_string());
    s.browser_pick.more.clear();
    if s.browser_hist.get(s.browser_hist_pos).map(String::as_str) != Some(key) {
        let keep = if s.browser_hist.is_empty() { 0 } else { s.browser_hist_pos + 1 };
        s.browser_hist.truncate(keep);
        s.browser_hist.push(key.to_string());
        s.browser_hist_pos = s.browser_hist.len() - 1;
    }
}

/// Ctrl+Z with "Show undo history in the browser when undoing changes": the browser shows Current project ▸ History,
/// opened, where the project now is selected (spec: ui/settings-choices.md "Undo history: the four checks
/// (2026-10-16)"). The All tab shows it too; the others switch to the project's.
pub(crate) fn show_history(s: &mut crate::app::State) {
    s.show_browser = true;
    s.browser_auto_hidden = false;
    tab_clones::select_base(s, 1);
    s.browser_search.clear();
    let root = format!("{}:Current project", s.browser_tab);
    let folder = format!("{root}/History");
    s.browser_sel = Some(format!("{folder}/{}", s.history.at()));
    s.browser_open.extend([root, folder]);
    reveal(s);
}

/// Scroll the selected row into view.
pub(crate) fn reveal(s: &mut crate::app::State) {
    let rows = view::rows(s);
    let Some(i) = rows.iter().position(|r| Some(&r.key) == s.browser_sel.as_ref()) else { return };
    let y = i as f32 * view::row_h(s);
    let h = view::list_h(s);
    if y < s.browser_scroll {
        s.browser_scroll = y;
    } else if y + view::row_h(s) > s.browser_scroll + h {
        s.browser_scroll = y + view::row_h(s) - h;
    }
    s.browser_scroll = s.browser_scroll.clamp(0.0, view::max_scroll(s));
}

/// Index of the next row after the selection (wrapping) for which `ok` holds.
fn step(s: &crate::app::State, rows: &[view::Row], dir: isize, ok: impl Fn(&view::Row) -> bool) -> Option<usize> {
    let n = rows.len() as isize;
    let cur = rows.iter().position(|r| Some(&r.key) == s.browser_sel.as_ref()).map_or(if dir > 0 { -1 } else { n }, |i| i as isize);
    (1..=n).map(|k| (cur + dir * k).rem_euclid(n.max(1)) as usize).find(|&i| ok(&rows[i]))
}

/// Find previous / next match of the search text.
fn find(s: &mut crate::app::State, dir: isize) -> Option<String> {
    let q = s.browser_search.as_str().to_lowercase();
    if q.is_empty() {
        return None;
    }
    let rows = view::rows(s);
    let Some(i) = step(s, &rows, dir, |r| view::matches(s, r, &q)) else {
        return Some(format!("\"{}\" not found", s.browser_search.as_str()));
    };
    let key = rows[i].key.clone();
    select(s, &key);
    reveal(s);
    None
}

/// Send the previous / next sample row to the selected channel (`send_sample`).
fn send(s: &mut crate::app::State, dir: isize) -> Option<String> {
    let rows = view::rows(s);
    let Some(i) = step(s, &rows, dir, |r| matches!(r.item, Item::Sample(_))) else {
        return Some("No samples in the browser to send".into());
    };
    let Item::Sample(path) = rows[i].item.clone() else { return None };
    let key = rows[i].key.clone();
    select(s, &key);
    reveal(s);
    send_sample(s, &path, &rows[i].label)
}

/// Sample `path` (shown as `label`) into the selected channel, which takes the file's name while "Auto name channels"
/// is on (`rack::auto_name`). One history step (`history::load_sample`).
fn sample_target(s:&crate::app::State)->usize {
    match s.z.last() {Some(crate::app::Win::Hosted(row))=>*row,_=>s.selected_channel}
}
fn send_sample(s: &mut crate::app::State, path: &str, label: &str) -> Option<String> {
    send_sample_to(s,s.selected_channel,path,label)
}
fn send_sample_to(s:&mut crate::app::State,row:usize,path:&str,label:&str)->Option<String>{
    if !s.project.channels.get(row)?.kind.is_sampler() {
        return Some("The selected channel is not a sampler".into());
    }
    // With Copy used samples to the project folder: the sample's copy in the data folder (`data_folder::adopt`).
    let path = crate::data_folder::adopt(s, path);
    crate::sample_route::begin(s, Some(row), std::path::Path::new(&path));
    let ch = &mut s.project.channels[row];
    crate::rack::auto_name(ch, std::path::Path::new(&path));
    crate::rack::read_tags(ch, std::path::Path::new(&path));
    ch.sample_path = Some(path.clone());
    s.sample_loads.push((row, path));
    s.piano.dirty = true;
    Some(format!("Sent {label} to the selected channel"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn workflow_pass_generator_drop_replaces_existing_rack_row() {
        let mut app = App::new(None);
        app.state.z = vec![Win::ChannelRack];
        app.plugins = crate::plugins::Plugins::builtins();
        crate::app::add_channel(&mut app.state.project);
        let before = app.state.project.channels.len();
        let row = app.state.project.channels[0].index;
        app.state.project.channels[0].mixer_track = 3;
        let index = app.plugins.available.iter().position(|p| p.desc.name == crate::osc3::LEMON_TRIO).unwrap();
        let mut canvas = os_ui::Canvas::new(1600, 1000, 1.0).unwrap();
        app.paint(&mut canvas, None);
        let panel = crate::views::rack::panel(&app.state);
        let y = (0..panel.h as i32).map(|offset| panel.y + offset as f32 + 0.5)
            .find(|&y| crate::views::rack::row_at(&app.state, y) == Some(0)).unwrap();
        app.mouse = (panel.x + 2.0, y);
        app.browser_drop(Item::Generator(index), true);
        assert_eq!(app.state.project.channels.len(), before);
        let channel = &app.state.project.channels[0];
        assert_eq!(channel.index, row);
        assert_eq!(channel.mixer_track, 3);
        assert_eq!(channel.name.as_deref(), Some(crate::osc3::LEMON_TRIO));
        crate::history::undo(&mut app.state).unwrap();
        assert_eq!(app.state.project.channels[0].kind, ChannelKind::Sampler);
    }

    use super::*;

    /// `browser.txt` (spec: ui/browser.md §9): the dragged width, never below the default; anything else is the default.
    #[test]
    fn kept_width() {
        assert_eq!(parse_width("width=359\n"), 359.0);
        assert_eq!(parse_width("width=120"), crate::views::BROWSER_W);
        assert_eq!(parse_width("width=wide\n"), crate::views::BROWSER_W);
        assert_eq!(parse_width(""), crate::views::BROWSER_W);
    }
    #[test]
    fn sample_menu_tags_and_editors_use_the_selected_file() {
        use winit::keyboard::{Key, NamedKey};
        let folder = std::env::temp_dir().join(format!("lemon-sample-menu-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("tone.wav");
        let mut wav = Vec::new();
        os_engine::wav::write_f32_stereo_header(&mut wav, 48000, 4800).unwrap();
        wav.resize(wav.len() + 4800 * 8, 0);
        std::fs::write(&file, wav).unwrap();
        let mut app = App::new(None);
        app.add_browser_folder(folder.clone());
        let row = view::rows(&app.state).into_iter().find(|r| r.label == "tone.wav" || matches!(&r.item, Item::Sample(p) if std::path::Path::new(p) == file)).unwrap();
        app.state.browser_sel = Some(row.key.clone());
        app.browser_row_cmd(RowCmd::EditTags(false));
        assert!(app.browser_key(&Key::Character("Dry, Kick, dry".into()), false, false));
        assert!(app.browser_key(&Key::Named(NamedKey::Enter), false, false));
        assert_eq!(load_tags()[file.to_str().unwrap()], ["Dry", "Kick"]);
        assert!(view::matches(&app.state, &row, "kick"));
        app.browser_row_cmd(RowCmd::PitchEditor);
        assert!(app.state.playlist.popup.is_some());
        app.state.playlist.popup = None;
        let count = crate::playlist::clips(&app.state).len();
        assert_eq!(app.browser_row_cmd(RowCmd::WarpEditor), None);
        assert_eq!(crate::playlist::clips(&app.state).len(), count + 1);
        assert!(app.state.playlist.warp_loading.is_some());
        app.browser_row_cmd(RowCmd::Trash);
        assert!(file.exists());
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(folder).unwrap();
    }

}

/// Favorites are paths, so folders and samples keep working after a restart.
pub(crate) fn favorites() -> Vec<std::path::PathBuf> {
    crate::prefs::text("browser_favorites").and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default()
}

#[cfg(test)]
mod favorite_tests {
    use super::*;

    #[test]
    fn browser_m4a_aac_and_alac_preview_place_and_reopen() {
        use winit::keyboard::{Key, NamedKey};

        crate::transport::headless();
        let dir = tempfile::tempdir().unwrap();
        let samples: [(&str, &[u8]); 2] = [
            ("Tone-AAC.M4A", include_bytes!("../tests/fixtures/tone-aac.m4a")),
            ("Tone-ALAC.m4a", include_bytes!("../tests/fixtures/tone-alac.m4a")),
        ];
        for (name, bytes) in samples {
            std::fs::write(dir.path().join(name), bytes).unwrap();
        }

        let mut app = App::new(None);
        app.state.screen = (1000., 650.);
        app.state.show_browser = true;
        app.state.browser_tab = 0;
        app.add_browser_folder(dir.path().to_owned());
        app.browser_act(&Action::BrowserSupportedFiles);
        assert!(app.state.browser_file_filter.supported_only);
        app.mouse = (30., view::list_top(&app.state) + 10.);
        app.state.playlist.track = 3;
        let before = pl::clips(&app.state).len();
        for (index, (name, _)) in samples.iter().enumerate() {
            let file = dir.path().join(name);
            let row = view::rows(&app.state).iter().position(|row| {
                matches!(&row.item, Item::Sample(path) if std::path::Path::new(path) == file)
            }).expect("M4A should be a sample with the supported-files filter on");
            app.browser_act(&Action::BrowserRow(row));
            app.mouse_up();
            let started = std::time::Instant::now();
            while app.state.browser_preview.duration <= 0.0 && started.elapsed().as_secs() < 5 {
                crate::browser_preview::tick(&mut app);
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert!(app.state.browser_preview.duration > 0.1, "preview failed for {name}");
            app.state.playlist.pos = 192 * (index as u32 + 1);
            assert!(app.browser_key(&Key::Named(NamedKey::Enter), true, false));
        }
        assert_eq!(pl::clips(&app.state).len(), before + 2);
        assert!(crate::history::undo(&mut app.state).is_some());
        assert_eq!(pl::clips(&app.state).len(), before + 1);
        assert!(crate::history::redo(&mut app.state).is_some());

        let project = dir.path().join("M4A samples.mls");
        app.save_to(project.clone());
        let mut reopened = App::new(None);
        reopened.open(project);
        for (clip, (name, _)) in pl::clips(&reopened.state).iter().skip(before).zip(samples) {
            let os_model::ClipSource::Channel(channel) = clip.source else { panic!("expected audio clip") };
            let path = reopened.state.project.channel(channel).unwrap().sample_path.as_deref().unwrap();
            assert_eq!(std::path::Path::new(path), dir.path().join(name));
        }
        assert_eq!(pl::clips(&reopened.state).len(), before + 2);
    }

    #[test]
    fn browser_ctrl_enter_places_selected_sample_at_playhead() {
        use winit::keyboard::{Key, NamedKey};
        let dir = std::env::temp_dir().join(format!("ml-browser-place-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("place.wav");
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&file).unwrap(), 48_000, &[0.1; 2048]).unwrap();
        let mut app = App::new(None);
        app.state.screen = (1000., 650.);
        app.state.browser_tab = 0;
        app.add_browser_folder(dir.clone());
        let row = view::rows(&app.state).into_iter().find(|r| matches!(&r.item, Item::Sample(path) if std::path::Path::new(path) == file)).unwrap();
        app.state.show_browser = true;
        app.mouse = (30., view::list_top(&app.state) + 10.);
        app.state.browser_sel = Some(row.key);
        app.state.playlist.pos = 192;
        app.state.playlist.track = 3;
        let key = Key::Named(NamedKey::Enter);
        let before = pl::clips(&app.state).len();
        assert!(app.browser_key(&key, true, false));
        let clip = pl::clips(&app.state).last().unwrap();
        assert_eq!((clip.position, clip.track), (192, 3));
        assert_eq!(pl::clips(&app.state).len(), before + 1);
        crate::history::undo(&mut app.state);
        assert_eq!(pl::clips(&app.state).len(), before);
        crate::history::redo(&mut app.state);
        assert_eq!(pl::clips(&app.state).len(), before + 1);
        crate::settings_file::set_flag("visible_browser-place-sequential", false);
        assert!(!app.browser_key(&key, true, false));
        assert!(file.is_file());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn browser_wheel_and_glide_damage_only_the_dock() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..80 {
            std::fs::write(dir.path().join(format!("Sample{i:03}.wav")), []).unwrap();
        }
        let mut app = App::new(None);
        crate::prefs::set_slider(&crate::prefs::SMOOTHING, 128);
        app.state.show_browser = true;
        app.state.browser_tab = 0;
        app.state.browser_library.open = false;
        app.state.browser_folders = vec![dir.path().to_owned()];
        app.state.browser_open.insert(view::disk_key(dir.path()));
        let mut canvas = os_ui::Canvas::new(1280, 800, 1.).unwrap();
        app.paint(&mut canvas, None);
        let list = app.hits.iter().find(|h| h.action == Action::BrowserList).unwrap().rect;
        app.mouse_move(list.cx(), list.cy());
        let _ = app.take_damage();
        let dock = crate::views::browser_rect(&app.state);
        app.wheel(0., -1., false, false);
        assert_eq!(app.take_damage(), Some(Some(vec![dock])));
        app.ease_step(16.);
        assert!(app.state.browser_scroll > 0.);
        assert_eq!(app.take_damage(), Some(Some(vec![dock])));
        let (track, thumb) = view::scrollbar(&app.state).unwrap();
        app.browser_scroll_drag(track.bottom(), thumb.h * 0.5);
        assert_eq!(app.take_damage(), Some(Some(vec![dock])));
        assert_eq!(app.state.browser_scroll, view::max_scroll(&app.state));
    }

    #[test]
    fn sample_browser_scrollbar_and_arrow_preview() {
        use winit::keyboard::{Key, NamedKey};
        let dir = std::env::temp_dir().join(format!("lemon-browser-arrows-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for i in 0..80 { std::fs::write(dir.join(format!("Sample{i:03}.wav")), []).unwrap(); }
        let mut app = App::new(None);
        app.state.screen = (1000., 650.);
        app.state.show_browser = true;
        app.state.browser_tab = 0;
        app.add_browser_folder(dir.clone());
        app.mouse = (30., view::list_top(&app.state) + 10.);
        let rows = view::rows(&app.state);
        let first = rows.iter().find(|r| matches!(r.item, Item::Sample(_))).unwrap();
        app.state.browser_sel = Some(first.key.clone());
        assert!(app.browser_key(&Key::Named(NamedKey::ArrowDown), false, false));
        assert_ne!(app.state.browser_sel.as_ref(), Some(&first.key));
        assert!(app.state.browser_preview.path.as_ref().unwrap().ends_with("Sample001.wav"));
        assert!(app.drag.is_none());
        assert!(app.browser_key(&Key::Named(NamedKey::ArrowUp), false, false));
        assert!(app.state.browser_preview.path.as_ref().unwrap().ends_with("Sample000.wav"));
        app.state.browser_preview.position=1.0;
        assert!(app.browser_key(&Key::Named(NamedKey::ArrowRight),false,false));
        assert_eq!(app.state.browser_preview.position,0.0);
        app.shift=true;
        let row=app.state.selected_channel;
        assert!(app.browser_key(&Key::Named(NamedKey::ArrowDown),false,false));
        assert!(app.state.project.channels[row].sample_path.as_ref().unwrap().ends_with("Sample001.wav"));
        assert!(app.browser_key(&Key::Named(NamedKey::ArrowUp),false,false));
        assert!(app.state.project.channels[row].sample_path.as_ref().unwrap().ends_with("Sample000.wav"));
        app.shift=false;
        let (track, thumb) = view::scrollbar(&app.state).unwrap();
        app.browser_scroll_drag(track.bottom() + 500., thumb.h / 2.);
        assert_eq!(app.state.browser_scroll, view::max_scroll(&app.state));
        app.browser_scroll_drag(track.y - 500., 0.);
        assert_eq!(app.state.browser_scroll, 0.);
        let selected=app.state.browser_sel.clone();
        assert!(app.browser_key(&Key::Named(NamedKey::ArrowLeft),false,false));
        assert_ne!(app.state.browser_sel,selected);
        let parent=app.state.browser_sel.clone().unwrap();
        assert!(!app.state.browser_open.contains(&parent));
        assert!(app.browser_key(&Key::Named(NamedKey::ArrowRight),false,false));
        assert!(app.state.browser_open.contains(&parent));
        app.mouse.0 = 700.;
        assert!(!app.browser_key(&Key::Named(NamedKey::ArrowDown), false, false));
        // No device is opened: preview decoding is asynchronous and is not pumped.
        app.state.browser_folders.clear();
        std::thread::sleep(std::time::Duration::from_millis(100));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "opens File Explorer on two explicitly supplied test files"]
    fn explorer_reveal_from_both_browser_menu_commands() {
        fn command(items: &[PItem], label: &str) -> Option<BCmd> {
            for item in items {
                if item.label == label && let Cmd::Browser(command) = &item.cmd {
                    return Some(*command);
                }
                if let Some(command) = command(&item.children, label) {
                    return Some(command);
                }
            }
            None
        }

        let mut app = App::new(None);
        for (variable, label) in [
            ("ML_EXPLORER_LOCATE_SAMPLE", "Locate file"),
            ("ML_EXPLORER_SHOW_FILE", "Show in Explorer"),
        ] {
            let path = std::path::PathBuf::from(std::env::var_os(variable).expect("temporary Explorer file"));
            app.add_browser_folder(path.parent().unwrap().to_path_buf());
            let row = view::rows(&app.state).into_iter().find(|r| r.path.as_ref() == Some(&path)).unwrap();
            let command = command(&row_menu(&app.state, &row), label).expect(label);
            app.state.browser_sel = Some(row.key);
            assert_eq!(app.browser_cmd(command), None, "{label}");
        }
    }

    #[test]
    fn personal_library_browsing_search_and_restart() {
        let dir=std::env::temp_dir().join(format!("lemon-personal-library-{}",std::process::id()));
        let primary=dir.join("Primary");let added=dir.join("My Samples ü");
        std::fs::create_dir_all(&primary).unwrap();
        std::fs::create_dir_all(added.join("Closed/Deep")).unwrap();
        let sample=added.join("Closed/Deep/Unique Snare.wav");std::fs::write(&sample,[]).unwrap();
        let mut app=App::new(None);crate::prefs::set_text("browser_samples_root",&primary.to_string_lossy());
        app.add_browser_folder(added.clone());app.state.browser_names.insert(added.clone(),"My drum library".into());
        let rows=view::rows(&app.state);let root=rows.iter().find(|r|r.path.as_ref()==Some(&added)).unwrap();
        assert_eq!(root.label,"My drum library");assert_eq!(root.open,Some(true));
        let file=dir.join("settings/browser_folders.txt");write_folders_to(&file,&app.state).unwrap();
        let saved=read_folders_from(&file);assert_eq!(saved,vec![(added.clone(),"My drum library".into())]);
        let mut restarted=App::new(None);restarted.state.browser_folders=saved.iter().map(|v|v.0.clone()).collect();restarted.state.browser_names=saved.into_iter().collect();
        assert!(view::rows(&restarted.state).iter().any(|r|r.label=="My drum library" && r.open==Some(false)));
        restarted.state.browser_search="unique snare".into();
        let start=std::time::Instant::now();
        let found=loop {let rows=view::rows(&restarted.state);view::search_changed(&restarted.state);if !view::search_busy(&restarted.state){break rows;}assert!(start.elapsed().as_secs()<10);std::thread::sleep(std::time::Duration::from_millis(10));};
        assert_eq!(found.len(),1);assert_eq!(found[0].path.as_ref(),Some(&sample));assert!(matches!(found[0].item,Item::Sample(_)));
        restarted.state.browser_folders.clear();
        let start=std::time::Instant::now();
        loop {let rows=view::rows(&restarted.state);view::search_changed(&restarted.state);if !view::search_busy(&restarted.state){assert!(rows.is_empty());break;}assert!(start.elapsed().as_secs()<10);std::thread::sleep(std::time::Duration::from_millis(10));}
        assert!(options_menu(&app.state).iter().any(|p|matches!(p.cmd,Cmd::Browser(BCmd::AddFolder))));
        app.browser_cmd(BCmd::ConfigureFolders);assert_eq!(app.state.settings.tab,crate::views::settings::FILE);
        crate::prefs::set_text("browser_samples_root","");std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn sample_name_search_finds_closed_folders_and_favorites() {
        let dir=std::env::temp_dir().join(format!("lemon-name-search-{}",std::process::id()));
        std::fs::create_dir_all(dir.join("closed/deep")).unwrap();
        std::fs::write(dir.join("closed/deep/Warm Kick.wav"),[]).unwrap();
        std::fs::write(dir.join("closed/deep/KICK Notes.txt"),[]).unwrap();
        let mut app=App::new(None);
        crate::prefs::set_text("browser_samples_root",&dir.to_string_lossy());
        app.state.browser_search="kIcK".into();
        fn wait(s:&crate::app::State) -> Vec<view::Row> {
            let start=std::time::Instant::now();
            loop {let rows=view::rows(s);view::search_changed(s);if !view::search_busy(s) {return rows;}assert!(start.elapsed().as_secs()<10);std::thread::sleep(std::time::Duration::from_millis(10));}
        }
        let audio = |s: &crate::app::State| wait(s).into_iter().filter(|r| matches!(r.item, Item::Sample(_))).collect::<Vec<_>>();
        let rows = audio(&app.state);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].label, "Warm Kick");
        assert!(matches!(rows[0].item,Item::Sample(_)));assert!(app.state.browser_open.is_empty() || !app.state.browser_open.contains(&view::disk_key(&dir)));
        crate::prefs::set_text("browser_favorites",&serde_json::to_string(&vec![dir.join("closed")]).unwrap());
        app.state.browser_tab=3;assert_eq!(audio(&app.state).len(),1);
        app.state.browser_opts.insert(view::OPT_TOP.into());
        app.state.show_browser=true;
        let mut c=os_ui::Canvas::new(1280,900,1.25).unwrap();app.paint(&mut c,None);
        assert!(app.hits.iter().any(|h|h.action==Action::BrowserSearch && h.rect.y<200.0));
        if let Some(out)=std::env::var_os("OS_SHOT_DIR") {c.pixmap.save_png(std::path::PathBuf::from(out).join("sample-name-search.png")).unwrap();}
        crate::prefs::set_text("browser_samples_root","");crate::prefs::set_text("browser_favorites","[]");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn browser_file_filters_work_in_folders_search_and_favorites() {
        use winit::keyboard::{Key, NamedKey};

        let mut app = App::new(None);
        let root = std::env::temp_dir().join(format!("browser-file-filters-{}", std::process::id()));
        std::fs::create_dir_all(root.join("Nested")).unwrap();
        let names = ["Filter.WAV", "Filter.flac", "Filter.mid", "Filter.vstpreset", "Filter.fxp",
            "Filter.fxb", "Filter.ospreset", "Filter.mls", "Filter.mp4", "Filter.txt", "Filter.zip",
            "Filter.h2p", "Filter.SerumPreset", "Filter"];
        for name in names { std::fs::write(root.join(name), []).unwrap(); }
        std::fs::write(root.join("Nested/Filter.aiff"), []).unwrap();
        crate::prefs::set_text("browser_samples_root", &root.to_string_lossy());
        app.state.browser_tab = 0;
        app.state.browser_open.insert(view::disk_key(&root));
        app.state.show_browser = true;
        app.state.screen = (1024., 640.);

        fn files(s: &crate::app::State) -> std::collections::BTreeSet<String> {
            let start = std::time::Instant::now();
            let rows = loop {
                let rows = view::rows(s);
                view::search_changed(s);
                if !view::search_busy(s) || s.browser_search.is_empty() { break rows; }
                assert!(start.elapsed().as_secs() < 10);
                std::thread::sleep(std::time::Duration::from_millis(10));
            };
            rows.into_iter().filter(|row| row.open.is_none())
                .filter_map(|row| Some(row.path?.file_name()?.to_str()?.to_owned())).collect()
        }
        let named = |names: &[&str]| names.iter().map(|&name| name.to_owned()).collect::<std::collections::BTreeSet<_>>();
        assert_eq!(files(&app.state), named(&names));
        let txt = view::rows(&app.state).into_iter().find(|row| row.label.ends_with(".txt")).unwrap();
        app.state.browser_sel = Some(txt.key);

        let mut canvas = os_ui::Canvas::new(1280, 800, 1.25).unwrap();
        app.paint(&mut canvas, None);
        let button = app.hits.iter().find(|hit| hit.action == Action::BrowserSupportedFiles).unwrap().rect;
        app.mouse_move(button.cx(), button.cy());
        app.mouse_down();
        app.mouse_up();
        assert!(app.state.browser_file_filter.supported_only);
        assert!(app.state.browser_sel.is_none());
        let supported = named(&names[..9]);
        assert_eq!(files(&app.state), supported);
        assert!(view::rows(&app.state).iter().any(|row| row.label == "Nested" && row.open == Some(false)));

        app.state.browser_search = "filter".into();
        let mut recursive = supported.clone();
        recursive.insert("Filter.aiff".into());
        assert_eq!(files(&app.state), recursive);
        assert!(app.state.browser_file_filter == App::new(None).state.browser_file_filter);

        app.browser_cmd(BCmd::FilterFileType(file_filter::Kind::Audio));
        assert!(!app.state.browser_file_filter.supported_only);
        assert!(!files(&app.state).contains("Filter.flac"));
        assert!(files(&app.state).contains("Filter.txt"));
        app.browser_cmd(BCmd::EditFileExtensions(file_filter::Extensions::Show));
        app.state.browser_extension_edit.as_mut().unwrap().1 = "*.WAV, aiff".into();
        assert!(app.browser_key(&Key::Named(NamedKey::Enter), false, false));
        app.browser_cmd(BCmd::EditFileExtensions(file_filter::Extensions::Hide));
        app.state.browser_extension_edit.as_mut().unwrap().1 = ".AIFF, txt; h2p".into();
        assert!(app.browser_key(&Key::Named(NamedKey::Enter), false, false));
        let custom = files(&app.state);
        assert!(custom.contains("Filter.WAV") && custom.contains("Filter.fxb"));
        for hidden in ["Filter.aiff", "Filter.flac", "Filter.txt", "Filter.h2p"] {
            assert!(!custom.contains(hidden), "{hidden}");
        }
        assert!(app.state.browser_file_filter == App::new(None).state.browser_file_filter);

        crate::prefs::set_text("browser_favorites", &serde_json::to_string(&vec![root.clone()]).unwrap());
        app.browser_act(&Action::BrowserTab(3));
        app.state.browser_open.insert(format!("3:@{}", root.display()));
        let mut visible_favorites = custom.clone();
        visible_favorites.remove("Filter.aiff");
        assert_eq!(files(&app.state), visible_favorites);
        app.browser_act(&Action::BrowserSupportedFiles);
        assert_eq!(files(&app.state), supported);
        app.browser_act(&Action::BrowserSupportedFiles);
        assert_eq!(files(&app.state), visible_favorites);
        app.browser_cmd(BCmd::EditFileExtensions(file_filter::Extensions::Hide));
        app.state.browser_extension_edit.as_mut().unwrap().1 = "*.txt/path".into();
        app.browser_key(&Key::Named(NamedKey::Enter), false, false);
        assert!(app.state.browser_extension_edit.is_some());
        app.browser_key(&Key::Named(NamedKey::Escape), false, false);
        assert_eq!(files(&app.state), visible_favorites);
        app.browser_cmd(BCmd::ResetCustomFileFilters);
        assert_eq!(files(&app.state), named(&names));

        crate::prefs::set_text("browser_samples_root", "");
        crate::prefs::set_text("browser_favorites", "[]");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn browser_tab_clones_keep_independent_views_and_reopen_from_profile() {
        let root = std::env::temp_dir().join(format!("browser-tab-clones-{}", std::process::id()));
        let folder = root.join("Beats");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("Beat.wav"), []).unwrap();
        let other = root.join("Bass");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("Bass.txt"), []).unwrap();
        crate::prefs::set_text("browser_samples_root", &root.to_string_lossy());

        let mut app = App::new(None);
        app.browser_act(&Action::BrowserTab(0));
        app.browser_cmd(BCmd::Toggle(view::OPT_SINGLE_FOLDER));
        app.state.browser_single_folders[0] = Some(folder.clone());
        app.state.browser_search = "beat".into();
        app.browser_cmd(BCmd::SupportedFiles);
        let original = app.state.browser_file_filter.clone();
        let rows = view::rows(&app.state);
        let beat = rows.iter().find(|row| row.label == "Beat").unwrap();
        select(&mut app.state, &beat.key);

        assert!(app.browser_tab_menu(0, 40., 110.));
        let menu = app.state.playlist.popup.take().unwrap();
        assert_eq!(menu.items[0].label.as_ref(), "Clone this tab");
        let Cmd::Browser(command) = menu.items[0].cmd else { panic!("missing Browser command") };
        app.browser_cmd(command);
        let first = app.state.browser_tab_clones.active_id().unwrap();
        assert_eq!(app.state.browser_tab_clones.name(first), Some("Samples copy"));
        assert_eq!(app.state.browser_search.as_str(), "beat");
        assert_eq!(app.state.browser_single_folders[0].as_ref(), Some(&folder));
        assert_eq!(app.state.browser_file_filter, original);
        assert!(view::rows(&app.state).iter().any(|row| row.label == "Beat"));

        app.state.browser_single_folders[0] = Some(other.clone());
        app.state.browser_search = "bass".into();
        app.browser_cmd(BCmd::SupportedFiles);
        assert!(view::rows(&app.state).iter().any(|row| row.label == "Bass.txt"));
        app.browser_act(&Action::BrowserTab(0));
        assert_eq!(app.state.browser_search.as_str(), "beat");
        assert_eq!(app.state.browser_single_folders[0].as_ref(), Some(&folder));
        assert_eq!(app.state.browser_file_filter, original);
        assert_eq!(app.state.browser_sel.as_ref(), Some(&beat.key));

        app.browser_act(&Action::BrowserTab(first));
        assert_eq!(app.state.browser_search.as_str(), "bass");
        assert_eq!(app.state.browser_single_folders[0].as_ref(), Some(&other));
        assert!(!app.state.browser_file_filter.supported_only);
        app.browser_cmd(BCmd::CloneTab(first));
        let second = app.state.browser_tab_clones.active_id().unwrap();
        assert_ne!(second, first);
        assert_eq!(app.state.browser_tab_clones.name(second), Some("Samples copy 2"));
        app.browser_cmd(BCmd::CloseTabCopy(second));
        assert!(app.state.browser_tab_clones.active_id().is_none());
        assert_eq!(app.state.browser_tab_clones.name(first), Some("Samples copy"));

        let mut reopened = App::new(None);
        assert!(reopened.state.browser_file_filter.supported_only);
        reopened.browser_act(&Action::BrowserTab(first));
        assert_eq!(reopened.state.browser_search.as_str(), "bass");
        assert_eq!(reopened.state.browser_single_folders[0].as_ref(), Some(&other));
        assert!(!reopened.state.browser_file_filter.supported_only);
        reopened.browser_jump(Jump::PluginDb);
        assert!(reopened.state.browser_tab_clones.active_id().is_none());
        assert_eq!(reopened.state.browser_tab, view::PLUGIN_TAB);
        reopened.browser_cmd(BCmd::CloseTabCopy(first));
        assert_eq!(App::new(None).state.browser_tab_clones.visible().count(), 0);

        crate::prefs::set_text("browser_samples_root", "");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test] fn batch2_single_folder_view_navigates_and_preserves_tree(){
        let root=std::env::temp_dir().join(format!("lemon-single-folder-{}",std::process::id()));
        std::fs::create_dir_all(root.join("A/Sub")).unwrap();std::fs::create_dir_all(root.join("B")).unwrap();
        std::fs::write(root.join("A/one.wav"),[]).unwrap();std::fs::write(root.join("B/two.wav"),[]).unwrap();
        let mut app=App::new(None);app.state.browser_folders=vec![root.clone()];
        app.browser_cmd(BCmd::Toggle(view::OPT_SINGLE_FOLDER));app.state.browser_single_folders[0]=Some(root.join("A"));
        let rows=view::rows(&app.state);assert!(rows.iter().any(|r|r.label=="one"));assert!(!rows.iter().any(|r|r.label=="two"));
        let sub=rows.iter().position(|r|r.label=="Sub").unwrap();app.browser_act(&Action::BrowserRow(sub));
        assert_eq!(app.state.browser_single_folders[0],Some(root.join("A/Sub")));
        app.browser_act(&Action::BrowserRow(0));assert_eq!(app.state.browser_single_folders[0],Some(root.join("A")));
        crate::prefs::set_text("browser_favorites", &serde_json::to_string(&[root.join("B")]).unwrap());
        app.browser_act(&Action::BrowserTab(3));
        assert_eq!(view::rows(&app.state)[0].label, "B");
        app.browser_act(&Action::BrowserRow(0));
        assert_eq!(view::rows(&app.state)[0].label, "Back to folders");
        assert!(view::rows(&app.state).iter().any(|r| r.label == "two"));
        app.browser_act(&Action::BrowserTab(0));
        assert!(view::rows(&app.state).iter().any(|r| r.label == "one"));
        app.browser_act(&Action::BrowserRow(0));
        assert_eq!(view::rows(&app.state)[0].key, "single:roots");
        app.browser_act(&Action::BrowserRow(0));
        assert!(app.state.browser_single_folders[0].is_none());
        app.state.browser_single_folders[0] = root.parent().map(std::path::PathBuf::from);
        assert!(view::rows(&app.state).iter().all(|r| !r.key.starts_with("single:")));
        crate::prefs::set_text("browser_favorites", "[]");
        app.browser_cmd(BCmd::Toggle(view::OPT_SINGLE_FOLDER));assert!(!view::opt(&App::new(None).state,view::OPT_SINGLE_FOLDER));
        // Test-owned scratch fixture only.
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn browser_menu_restores_tabs_and_auto_hide() {
        let mut app=App::new(None);
        app.state.show_browser=true;
        let tab_ids = |state: &crate::app::State| view::tabs(state).into_iter().map(|tab| tab.0).collect::<Vec<_>>();
        // The optional Themes tab precedes Downloads. Current project moves
        // immediately before Themes when both are shown.
        let themes = crate::shared_themes::visible();
        let fixed = if themes { vec![0, 3, crate::shared_themes::TAB, 5] } else { vec![0, 3, 5] };
        assert_eq!(tab_ids(&app.state), [fixed.as_slice(), &[4]].concat());
        for retired in [6, 8] {
            app.browser_act(&Action::BrowserTab(retired));
            assert_eq!(app.state.browser_tab, 0);
        }
        app.browser_cmd(BCmd::Toggle(view::OPT_PRESETS));
        assert_eq!(tab_ids(&app.state), fixed);
        app.browser_act(&Action::BrowserMenu);
        assert!(app.state.playlist.popup.is_some());
        for key in [view::OPT_PROJECT,view::OPT_PLUGINS,view::OPT_PRESETS] {app.browser_cmd(BCmd::Toggle(key));}
        let expanded = if themes {
            vec![0, 3, 1, crate::shared_themes::TAB, 5, 2, 4]
        } else {
            vec![0, 3, 5, 1, 2, 4]
        };
        assert_eq!(tab_ids(&app.state), expanded);
        let restarted=App::new(None);
        assert_eq!(tab_ids(&restarted.state), expanded);
        for (tab,label) in [(1,"Current project"),(2,"Plugin database"),(4,"Plugin presets")] {
            app.browser_act(&Action::BrowserTab(tab));
            assert!(view::rows(&app.state).iter().any(|r|r.label==label && r.open==Some(true)));
        }
        app.browser_cmd(BCmd::Toggle(view::OPT_PRESETS));
        assert_eq!(app.state.browser_tab,0);
        app.state.playlist.popup=None;
        assert!(!view::opt(&app.state,view::OPT_AUTOHIDE));
        app.browser_cmd(BCmd::Toggle(view::OPT_AUTOHIDE));
        app.browser_auto_hide(100.,300.);
        app.browser_auto_hide(900.,300.);
        assert!(app.state.browser_auto_hidden);
        assert_eq!(crate::views::browser_w(&app.state),8.);
        app.browser_auto_hide(3.,300.);
        assert!(!app.state.browser_auto_hidden);
        app.browser_cmd(BCmd::Toggle(view::OPT_AUTOHIDE));
        app.browser_auto_hide(900.,300.);
        assert!(!app.state.browser_auto_hidden);
    }

    #[test]
    fn legacy_samples_browser_keeps_its_configured_tabs() {
        crate::prefs::set_check(&crate::prefs::LEGACY_BROWSER,true);
        let mut app=App::new(None);
        let fixture = tempfile::tempdir().unwrap();
        for name in ["FX", "GO TO KIT", "FILLZ"] {
            std::fs::create_dir(fixture.path().join(name)).unwrap();
        }
        crate::prefs::set_text("browser_samples_root", &fixture.path().to_string_lossy());
        assert_eq!(view::samples_root(), fixture.path());
        let rows=view::rows(&app.state);
        for label in ["FX","GO TO KIT","FILLZ"] {assert!(rows.iter().any(|r|r.label==label),"{label}");}
        assert!(rows.iter().all(|r|r.path.as_ref().is_some_and(|p|p.starts_with(view::samples_root()))));
        let mut c=os_ui::Canvas::new(1280,900,1.25).unwrap();
        if view::opt(&app.state, view::OPT_PRESETS) {
            app.browser_cmd(BCmd::Toggle(view::OPT_PRESETS));
        }
        app.state.show_browser=true;app.paint(&mut c,None);
        let tabs:Vec<_>=app.hits.iter().filter_map(|h|if let Action::BrowserTab(i)=h.action {Some(i)}else{None}).collect();
        assert_eq!(tabs,vec![0,3,5]);
        app.state.browser_search="nothing".into();app.browser_act(&Action::BrowserTab(0));
        assert!(app.state.browser_search.is_empty());
        if let Some(dir)=std::env::var_os("OS_SHOT_DIR") {app.paint(&mut c,None);c.pixmap.save_png(std::path::PathBuf::from(dir).join("samples-browser.png")).unwrap();}
    }

    #[test]
    fn favorite_folder_and_sample_support_preview_and_removal() {
        let dir = std::env::temp_dir().join(format!("lemon-favorites-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let sample = dir.join("kick.wav");
        std::fs::write(&sample, []).unwrap();
        let mut app = App::new(None);
        crate::prefs::set_text("browser_samples_root", &dir.to_string_lossy());
        crate::prefs::set_text("browser_favorites", "[]");
        app.state.browser_open.insert(view::disk_key(&dir));
        let row = view::rows(&app.state).into_iter().find(|r| r.path.as_ref() == Some(&sample)).unwrap();
        app.state.browser_sel = Some(row.key);
        app.browser_row_cmd(RowCmd::Favorite);
        assert_eq!(favorites(), vec![sample.clone()]);
        app.state.browser_tab = 3;
        let rows = view::rows(&app.state);
        assert_eq!(rows.len(), 1);
        assert!(matches!(rows[0].item, Item::Sample(_)));
        assert_eq!(rows[0].path.as_ref(), Some(&sample));
        app.state.browser_sel = Some(rows[0].key.clone());
        app.browser_row_cmd(RowCmd::Favorite);
        assert!(favorites().is_empty());
        crate::prefs::set_text("browser_favorites", &serde_json::to_string(&vec![dir.clone()]).unwrap());
        let row = view::rows(&app.state).remove(0);
        app.state.browser_open.insert(row.key);
        assert!(view::rows(&app.state).iter().any(|r| r.path.as_ref() == Some(&sample)));
        crate::prefs::set_text("browser_samples_root", "");
        crate::prefs::set_text("browser_favorites", "[]");
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[cfg(test)] mod community_update_browser_tests {
 use super::*;
 #[test] fn community_update_browser_refresh_and_preview_lifecycle(){
  let dir=std::env::temp_dir().join(format!("lemon-refresh-{}",std::process::id()));let folder=dir.join("New drums");std::fs::create_dir_all(&folder).unwrap();
  let mut app=App::new(None);app.state.browser_tab=0;app.state.browser_folders=vec![dir.clone()];crate::prefs::set_text("browser_samples_root",&dir.to_string_lossy());
  let key=view::disk_key(&dir);app.state.browser_open.insert(format!("{key}/New drums"));
  assert!(view::list_dir(&app.state,&folder).is_empty());
  std::fs::write(folder.join("new.wav"),b"fixture").unwrap();std::fs::write(dir.join("readme.txt"),b"fixture").unwrap();
  let i=view::rows(&app.state).iter().position(|r|r.path.as_ref()==Some(&folder)).unwrap();
  app.state.browser_preview.path=Some("selected.wav".into());
  app.browser_act(&Action::BrowserRow(i));assert!(!crate::browser_preview::visible(&app.state));
  app.browser_act(&Action::BrowserRow(i));assert!(view::rows(&app.state).iter().any(|r|r.label=="new"));
  assert!(view::rows(&app.state).iter().any(|r|r.label=="readme.txt"));
  std::fs::write(folder.join("another.wav"),b"fixture").unwrap();app.browser_cmd(BCmd::Reread);assert!(view::rows(&app.state).iter().any(|r|r.label=="another"));
  let missing=dir.join("Later");assert!(view::list_dir(&app.state,&missing).is_empty());std::fs::create_dir(&missing).unwrap();std::fs::write(missing.join("now.wav"),b"fixture").unwrap();assert_eq!(view::list_dir(&app.state,&missing).len(),1);
  app.state.browser_opts.insert(view::OPT_FOLDERS);app.state.browser_search="New drums".into();
  let start=std::time::Instant::now();loop {let _=view::rows(&app.state);view::search_changed(&app.state);if !view::search_busy(&app.state){break;}assert!(start.elapsed().as_secs()<10);std::thread::sleep(std::time::Duration::from_millis(10));}
  let i=view::rows(&app.state).iter().position(|r|r.path.as_ref()==Some(&folder)).unwrap();app.browser_act(&Action::BrowserRow(i));assert!(app.state.browser_search.is_empty());assert!(view::rows(&app.state).iter().any(|r|r.label=="another"));
  app.state.browser_preview.path=Some("selected.wav".into());app.browser_act(&Action::BrowserTab(3));assert!(!crate::browser_preview::visible(&app.state));
  crate::prefs::set_text("browser_samples_root","");std::fs::remove_dir_all(dir).unwrap();
 }
}

/// Ctrl toggles individual audio files; Shift extends a contiguous range in visible Browser order.
fn sample_selection(s:&crate::app::State,row:&view::Row,ctrl:bool,shift:bool)->(std::collections::BTreeSet<String>,Option<String>){
    let mut selected=s.browser_samples.clone();let anchor=s.browser_sample_anchor.clone().or_else(||s.browser_sel.clone());
    if !matches!(row.item,Item::Sample(_)){return(Default::default(),Some(row.key.clone()));}
    if shift {
        let rows=view::rows(s);let a=anchor.as_ref().and_then(|k|rows.iter().position(|r|&r.key==k));let b=rows.iter().position(|r|r.key==row.key);
        if !ctrl{selected.clear();}
        if let (Some(a),Some(b))=(a,b){for r in &rows[a.min(b)..=a.max(b)]{if matches!(r.item,Item::Sample(_)){selected.insert(r.key.clone());}}}
        else{selected.insert(row.key.clone());}
        (selected,anchor)
    }else if ctrl{
        if !selected.remove(&row.key){selected.insert(row.key.clone());}(selected,Some(row.key.clone()))
    }else{
        if !selected.contains(&row.key){selected.clear();selected.insert(row.key.clone());}
        (selected,Some(row.key.clone()))
    }
}

/// Extra entry points only; hiding these never removes folders or project data.
pub const EMPTY_ACTIONS: &str = "visible_browser-file-actions";
pub(crate) fn empty_menu() -> Vec<PItem> {
    vec![PItem::new("Load sample in new channel...",Cmd::Browser(BCmd::LoadSample)),
        PItem::new("Add sample folder...",Cmd::Browser(BCmd::AddFolder)),
        PItem::new("Open sample folder in file manager",Cmd::Browser(BCmd::OpenFiles)),
        PItem::sep(),PItem::new("Configure folders...",Cmd::Browser(BCmd::ConfigureFolders)),
        PItem::new("Refresh",Cmd::Browser(BCmd::Reread))]
}

/// Keeps the browser options that are on, each as AQUILA's `browser_option_<key>` setting.
fn save_opts(opts: &std::collections::HashSet<&'static str>) {
    for k in view::ALL_OPTS {
        crate::prefs::set_text(&format!("browser_option_{k}"), if opts.contains(k) { "1" } else { "0" });
    }
}
