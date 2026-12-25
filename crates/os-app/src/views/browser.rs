// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Sample browser: Pro Samples library and persistent file/folder favorites.
// spec: ui/main-window.md §4, ui/browser.md (§4 options menu, §5 search, §6 dropped folders)

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use os_ui::{Color, Rect};

use crate::app::{Action, State, Ui};
use crate::icons::{self, Icon};
use crate::prefs::language::Language;

/// Row pitch and indent per depth level (spec: ui/browser.md §2).
pub const ROW_H: f32 = 23.0;
mod aero;
pub(crate) mod file_filter;
pub(crate) mod library;
pub(crate) mod studio;
pub(crate) mod tab_clones;
pub(crate) const REFRESH_VISIBILITY: &str = "visible_browser-refresh";
const REFRESH_HINT: &str = "Refresh Browser (Ctrl+R)";

fn refresh_icon(canvas: &mut os_ui::Canvas, rect: Rect, color: Color) {
    let (x, y) = (rect.cx(), rect.cy());
    let radius = rect.w.min(rect.h) * 0.32;
    let angle = std::f32::consts::FRAC_PI_4;
    canvas.arc(x, y, radius, 0., std::f32::consts::TAU - angle, 1.25, color);
    let tip = (x + radius * angle.cos(), y - radius * angle.sin());
    canvas.line(tip.0 - 3., tip.1, tip.0, tip.1, 1.25, color);
    canvas.line(tip.0, tip.1 - 3., tip.0, tip.1, 1.25, color);
}
const INDENT: f32 = 13.0;
/// Top of the list area.
pub const LIST_Y: f32 = 142.0;
/// Footer height below the list.
pub const FOOTER_H: f32 = 28.0;
/// The Studio skin's lists go down to the preview: what they are stands over them.
pub fn footer_h(s: &State) -> f32 {
    if s.studio && library::enabled() { 0.0 } else { FOOTER_H }
}

/// Category colour indices (`cat_color`); 255 = folder.
const FOLDER: u8 = 255;
/// Category index of files in dropped folders (text colour, spec §6).
const FILE: u8 = 254;
/// Height of the info panel above the footer (spec §6).
pub const INFO_H: f32 = 84.0;

/// (label, icon, category colour index). Only the roots with content: FL's other disk-folder roots (Recent files,
/// Channel presets, Packs...) are left out until Lemon Studio has content for them (owner decision); dropped folders
/// follow these. Plugin presets: the preset store, user and factory (spec: plugins/presets.md "Browser").
const ROOTS: &[(&str, Icon, u8)] = &[("Current project", Icon::Page, 0), ("Plugin database", Icon::Speaker, 1), (PLUGIN_PRESETS, Icon::FilePreset, 1)];
pub const PLUGIN_PRESETS: &str = "Plugin presets";

/// Tree key of the All tab's Plugin presets root; a plugin's node is `<this>/<plugin folder name>`.
pub fn presets_key() -> String {
    format!("4:{PLUGIN_PRESETS}")
}

/// The "Current project" tree's sections, in screenshot order (spec §2). History: the undo history (spec:
/// ui/settings-choices.md "Undo history: the four checks
/// (2026-10-16)"). Initialized controls: the project's initial values, shown only while there are some (spec:
/// ui/settings-choices.md "Advanced: Initialize controls automatically"). Project data: the project's data folder, opened
/// like a folder, shown only while the project has one (spec: ui/data-folder.md §3).
const PROJECT: &[(&str, Icon)] = &[
    ("History", Icon::Undo),
    ("Patterns", Icon::Note),
    ("Effects", Icon::Speaker),
    ("Generators", Icon::Plug),
    (INITIALIZED_CONTROLS, Icon::Slide),
    (REMOTE_CONTROL, Icon::MidiControl),
    (PROJECT_DATA, Icon::Folder),
    ("Samples", Icon::Wave),
];
pub const INITIALIZED_CONTROLS: &str = "Initialized controls";
pub const PROJECT_DATA: &str = "Project data";

/// The Current project and Plugin database tabs (spec §1).
pub const PROJECT_TAB: usize = 1;
pub const PLUGIN_TAB: usize = 2;
pub const PARAMETERS_TAB: usize = 7;

/// Tree key of the Current project tab's root.
pub fn project_root() -> String {
    format!("{PROJECT_TAB}:{}", ROOTS[0].0)
}

/// The Current project tree's sections, in order.
pub fn sections() -> impl Iterator<Item = &'static str> {
    PROJECT.iter().map(|&(l, _)| l)
}

/// Tree key of section `name` of the Current project tab; `None` for a section the tree does not list.
pub fn section_key(name: &str) -> Option<String> {
    sections().any(|l| l == name).then(|| format!("{}/{name}", project_root()))
}

/// What a row stands for; everything but `None`, `File` and `History` can be dragged (spec §3).
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    None,
    /// 1-based pattern number.
    Pattern(u16),
    /// Rack row.
    Channel(usize),
    /// Sample file path.
    Sample(String),
    Samples(Vec<String>),
    /// A generator (index into `Plugins::available`).
    Generator(usize),
    /// An effect (index into `Plugins::effects`).
    Effect(usize),
    Effects(Vec<usize>),
    EffectChains(std::sync::Arc<[crate::plugin_picker::chains::Chain]>),
    /// A non-audio file in a dropped folder; MIDI files can be dragged to import.
    File(String),
    /// A parameter of a hosted plugin: hosted key, parameter index (spec: plugins/plugin-parameters.md §6).
    Param(usize, usize),
    /// An entry of the undo history, 0 = "Last reset" (`History::entries`): a click goes back or forward to it; not
    /// draggable.
    History(usize),
    /// A plugin preset file (any `presets::IMPORT_EXTS` type) or factory preset path: dropped, it loads (spec:
    /// plugins/presets.md "Drag and drop").
    Preset(String),
}

#[derive(Debug, Clone)]
pub struct Row {
    /// Open/closed state key (tab-qualified path).
    pub key: String,
    pub depth: u8,
    pub label: String,
    pub icon: Icon,
    pub cat: u8,
    /// `Some(open)` for an expandable row.
    pub open: Option<bool>,
    /// Drawn brighter (current pattern, opened roots).
    pub bright: bool,
    pub item: Item,
    /// Disk entry (dropped folders, spec §6): shown in the info panel.
    pub path: Option<PathBuf>,
}

/// Keys of the rows that start opened (the project tab shows Patterns, like the screenshot).
pub fn default_open() -> std::collections::HashSet<String> {
    ["11:source/0", "12:source/0", "1:Current project", "1:Current project/Patterns", "2:Plugin database"].iter().map(|k| k.to_string()).collect()
}

/// Options-menu toggles (spec §4); `DEFAULT_OPTS` are on in a fresh browser.
pub const OPT_PARENTS: &str = "parents";
pub const OPT_EXPAND: &str = "expand";
pub const OPT_FOLDERS: &str = "folders";
pub const OPT_TOP: &str = "top";
pub const OPT_TYPE: &str = "type";
pub const OPT_TAGS: &str = "tags";
pub const OPT_INDEX: &str = "index";
pub const OPT_REINDEX: &str = "reindex";
pub const OPT_RIGHT: &str = "dock_right";
pub const OPT_AUTOHIDE: &str = "autohide";
pub const OPT_HIDEDRAG: &str = "hidedrag";
pub const OPT_CONTRAST: &str = "contrast";
pub const OPT_PREVIEW: &str = "preview";
pub const OPT_PANEL: &str = "preview_panel";
pub const OPT_TREE_PLUGINS: &str = "sample_plugins";
pub const OPT_PROJECT: &str = "project_tab";
pub const OPT_PLUGINS: &str = "plugins_tab";
pub const OPT_PRESETS: &str = "presets_tab";
pub const OPT_SINGLE_FOLDER: &str = "single_folder";
pub const OPT_PARAMETERS: &str = "parameters_tab";
pub const DEFAULT_OPTS: &[&str] = &[OPT_FOLDERS, OPT_TAGS, OPT_INDEX, OPT_REINDEX, OPT_HIDEDRAG, OPT_PREVIEW, OPT_PANEL];
pub fn saved_opts()->std::collections::HashSet<&'static str> {
    if crate::prefs::text("browser_preset_drop_v1").as_deref()!=Some("1") {
        crate::prefs::set_text("browser_option_presets_tab","1");
        crate::prefs::set_text("browser_preset_drop_v1","1");
    }
    if crate::prefs::text("browser_full_preview_v2").as_deref()!=Some("1") {
        crate::prefs::set_text("browser_option_preview","1");
        crate::prefs::set_text("browser_full_preview_v2","1");
    }
    [OPT_RIGHT,OPT_PANEL,OPT_TREE_PLUGINS,OPT_PARENTS,OPT_EXPAND,OPT_FOLDERS,OPT_TOP,OPT_TYPE,OPT_TAGS,OPT_INDEX,OPT_REINDEX,OPT_AUTOHIDE,OPT_HIDEDRAG,OPT_CONTRAST,OPT_PREVIEW,OPT_PROJECT,OPT_PLUGINS,OPT_PRESETS,OPT_PARAMETERS,OPT_SINGLE_FOLDER].into_iter().filter(|k| {
        crate::prefs::text(&format!("browser_option_{k}")).map_or(DEFAULT_OPTS.contains(k),|v|v=="1")
    }).collect()
}
pub fn tabs(s:&State)->Vec<(usize,Icon,&'static str)> {
    let mut tabs = vec![
        (0, Icon::Wave, "Samples"),
        (3, Icon::Star, "Favorites"),
        (5, Icon::Download, "Plugin Downloads"),
    ];
    tabs.retain(|(id, _, _)| *id == s.browser_tab || match *id {
        3 => crate::workspace_visibility::shown("visible_browser-favorites"),
        5 => crate::workspace_visibility::shown("visible_browser-downloads"),
        _ => true,
    });
    for (key,id,icon,label) in [(OPT_PROJECT,1,Icon::Page,"Current project"),(OPT_PLUGINS,2,Icon::Plug,"Plugin database"),(OPT_PRESETS,4,Icon::FilePreset,"Plugin presets"),(OPT_PARAMETERS,PARAMETERS_TAB,Icon::Slide,"Parameters")] {
        if opt(s,key) || s.browser_tab==id {tabs.push((id,icon,label));}
    }
    if crate::shared_themes::visible() {
        let current = tabs.iter().position(|t| t.0 == 1).map(|p| tabs.remove(p));
        let i = tabs.iter().position(|t| t.0 == 5).unwrap_or(tabs.len());
        if let Some(tab) = current { tabs.insert(i, tab); }
        tabs.insert(i + usize::from(current.is_some()), (crate::shared_themes::TAB, Icon::Brush, "Themes"));
    }
    tabs
}
/// Sort files by Type, by Date (neither: by Name), and Group off (`crate::browser_pick`).
pub const OPT_SORT_TYPE: &str = "sort_type";
pub const OPT_SORT_DATE: &str = "sort_date";
pub const OPT_NOGROUP: &str = "nogroup";
/// Show icons and text on tabs ▸ Icons / Text; neither is Auto.
pub const OPT_TABS_ICONS: &str = "tabicons";
pub const OPT_TABS_TEXT: &str = "tabtext";

/// Show icons and text on tabs ▸: 0 Auto (names when the tabs are wide enough for them, else icons), 1 Icons, 2 Text.
pub fn tabs_mode(s: &State) -> u8 {
    if opt(s, OPT_TABS_ICONS) { 1 } else if opt(s, OPT_TABS_TEXT) { 2 } else { 0 }
}

pub const ALL_OPTS: &[&str] = &[OPT_TABS_ICONS, OPT_TABS_TEXT, OPT_PARENTS, OPT_EXPAND, OPT_FOLDERS, OPT_TOP, OPT_TYPE, OPT_TAGS, OPT_INDEX, OPT_REINDEX, OPT_AUTOHIDE, OPT_HIDEDRAG, OPT_CONTRAST, OPT_PREVIEW, OPT_SORT_TYPE, OPT_SORT_DATE, OPT_NOGROUP];

pub fn opt(s: &State, k: &str) -> bool {
    s.browser_opts.contains(k)
}

/// Whether `row` matches the search text `q` (lower case), spec §5.
pub fn matches(s: &State, row: &Row, q: &str) -> bool {
    if q.is_empty() || (!opt(s, OPT_FOLDERS) && row.open.is_some() && matches!(row.item,Item::None)) { return false; }
    if row.label.to_lowercase().contains(q) { return true; }
    let Item::Sample(path) = &row.item else { return false };
    if s.browser_tags.is_empty() { return false; }
    let tags = s.browser_tags.get(path).or_else(|| {
        if std::path::Path::new(path).is_absolute() { return None; }
        s.browser_tags.get(&crate::plugins::resolve_sample(path))
    });
    tags.is_some_and(|names| names.iter().any(|tag| tag.to_lowercase().contains(q)))
}

/// A node is open when the user opened it, or always while searching (search covers the whole tree).
fn is_open(s: &State, key: &str) -> bool {
    !s.browser_search.is_empty() || s.browser_open.contains(key)
}

/// The visible rows of the active tab, top to bottom (filtered while searching, spec §5).
#[derive(Default)]
pub struct SearchIndex {
    roots: Vec<PathBuf>,
    data: std::sync::Arc<std::sync::Mutex<SearchData>>,
    started: bool,
    hits: SearchHits,
    /// The samples counted, as shown: they change with the tick that repaints the browser.
    counted: std::cell::Cell<Option<usize>>,
}

/// Positions within the current order. While indexing, each tick checks only
/// newly appended rows. A narrower query only needs to check previous hits.
#[derive(Default)]
struct SearchHits {
    query: String,
    folders: bool,
    sorted: bool,
    scanned: usize,
    positions: Vec<usize>,
}

impl SearchIndex {
    pub(crate) fn clear_hits(&mut self) {
        self.hits = SearchHits::default();
    }

    fn matching(&mut self, s: &State, query: &str) -> Vec<Row> {
        let data = self.data.lock().unwrap();
        let hits = &mut self.hits;
        let folders = opt(s, OPT_FOLDERS);
        let keep = |&i: &usize| matches(s, data.rows.at(i), query);
        if hits.sorted != data.done || hits.folders != folders || !query.starts_with(&hits.query) {
            hits.positions.clear();
            hits.scanned = 0;
        } else if hits.query != query {
            hits.positions.retain(keep);
        }
        hits.folders = folders;
        hits.sorted = data.done;
        if hits.query != query { hits.query = query.to_owned(); }
        hits.positions.extend((hits.scanned..data.rows.entries.len()).filter(keep));
        hits.scanned = data.rows.entries.len();
        hits.positions.iter().map(|&i| data.rows.at(i).clone()).collect()
    }
}

#[derive(Default)]
struct SearchData { rows: SearchRows, samples:usize, done: bool, changed: bool }

/// Keep partial results readable while the worker sorts. Publishing the final
/// permutation only moves a Vec, even for a library with hundreds of thousands of files.
#[derive(Default)]
struct SearchRows {
    entries: Vec<Row>,
    order: Vec<usize>,
}

impl SearchRows {
    fn at(&self, i: usize) -> &Row {
        &self.entries[self.order.get(i).copied().unwrap_or(i)]
    }

    fn iter(&self) -> impl Iterator<Item = &Row> {
        (0..self.entries.len()).map(|i| self.at(i))
    }
}

pub fn search_busy(s: &State) -> bool {
    let index = s.browser_index.borrow();
    index.started && index.data.try_lock().map_or(true, |d| !d.done || d.changed)
}
pub fn search_changed(s: &State) -> bool {
    let index = s.browser_index.borrow();
    let Ok(mut d) = index.data.try_lock() else { return false };
    if d.done { index.counted.set(Some(d.samples)); }
    std::mem::take(&mut d.changed)
}

pub fn rows(s: &State) -> Vec<Row> {
    if s.browser_tab==crate::shared_themes::TAB {return crate::shared_themes::rows(s)}
    if s.browser_tab==5 {return crate::plugin_downloads::rows(s)}
    let mut rows = unfiltered_rows(s);
    if s.browser_file_filter.active() {
        rows.retain(|row| s.browser_file_filter.allows_row(row));
    }
    rows
}

fn unfiltered_rows(s: &State) -> Vec<Row> {
    if library::library_tab(s.browser_tab) {return library::rows(s);}
    if let Some(slot) = single_folder_slot(s) {
        let roots = if slot == 0 { library_roots(s) } else { crate::browser::favorites() };
        let in_roots = |path: &Path| roots.iter().any(|root| path.starts_with(root));
        if let Some(folder) = s.browser_single_folders[slot].as_deref().filter(|p| in_roots(p)) {
            let mut shallow=Vec::new();
            disk_rows(s,folder,&disk_key(folder),0,&mut shallow);
            shallow.retain(|r|r.depth==0);
            for r in &mut shallow {if r.open.is_some(){r.open=Some(false);}}
            let q=s.browser_search.as_str().to_lowercase();
            if !q.is_empty(){shallow.retain(|r|r.label.to_lowercase().contains(&q));}
            let parent = folder.parent().filter(|path| in_roots(path));
            let (key, label) = parent.map_or_else(
                || ("single:roots".into(), "Back to folders"),
                |path| (format!("single:up:{}", path.display()), ".. (Parent folder)"),
            );
            shallow.insert(0, Row { key, depth: 0, label: label.into(), icon: Icon::Folder, cat: FOLDER,
                open: Some(false), bright: true, item: Item::None, path: parent.map(PathBuf::from) });
            return shallow;
        }
    }
    if s.browser_search.is_empty() { return tree(s); }
    if [1,2,4,PARAMETERS_TAB].contains(&s.browser_tab) {
        let q=s.browser_search.as_str().to_lowercase();
        let all=tree(s);
        let hit:Vec<_>=all.iter().map(|r|matches(s,r,&q)).collect();
        if !opt(s,OPT_PARENTS) {return all.into_iter().zip(hit).filter(|(_,keep)|*keep).map(|(mut r,_)|{r.depth=0;r}).collect();}
        let mut keep=hit.clone();
        let mut stack:Vec<usize>=Vec::new();
        for (i,r) in all.iter().enumerate() {
            while stack.last().is_some_and(|&p|all[p].depth>=r.depth) {stack.pop();}
            if hit[i] {for &p in &stack {keep[p]=true;}}
            stack.push(i);
        }
        return all.into_iter().zip(keep).filter(|(_,k)|*k).map(|(r,_)|r).collect();
    }
    let roots = if s.browser_tab == 3 { crate::browser::favorites() } else { library_roots(s) };
    let mut index = s.browser_index.borrow_mut();
    ensure_index(&mut index, roots);
    let query = s.browser_search.as_str().to_lowercase();
    let mut result = index.matching(s, &query);
    drop(index);
    if s.browser_tab==3 {result.extend(library::saved_rows(s,true));}
    if s.browser_tab==0 && opt(s,OPT_TREE_PLUGINS) {
        let mut plugins=Vec::new();plugin_rows(s,"0:Plugin database",1,&mut plugins);
        result.extend(plugins.into_iter().filter(|r|matches!(r.item,Item::Generator(_)|Item::Effect(_))&&r.label.to_lowercase().contains(&query)).map(|mut r|{r.depth=0;r}));
    }
    result
}

pub(crate) fn single_folder_slot(s: &State) -> Option<usize> {
    opt(s, OPT_SINGLE_FOLDER).then_some(match s.browser_tab { 0 => 0, 3 => 1, _ => return None })
}

fn ensure_index(index:&mut SearchIndex, roots:Vec<PathBuf>) {
    if !index.started || index.roots != roots {
        *index = SearchIndex { roots: roots.clone(), started: true, ..SearchIndex::default() };
        let data = index.data.clone();
        std::thread::spawn(move || {
            let mut pending = roots;
            let mut visited = std::collections::HashSet::new();
            let mut keys = Vec::new();
            let mut publish = |row: Row| {
                keys.push((row.label.to_lowercase(), row.key.clone(), keys.len()));
                let mut d = data.lock().unwrap();
                d.samples += usize::from(matches!(row.item, Item::Sample(_)));
                d.rows.entries.push(row);
                d.changed = true;
            };
            while let Some(path) = pending.pop() {
                if std::sync::Arc::strong_count(&data) == 1 { return; }
                let Ok(canonical) = path.canonicalize() else { continue };
                if !visited.insert(canonical) { continue; }
                if path.is_dir() {
                    let name=folder_name(&path);
                    let text=path.to_string_lossy().into_owned();
                    let row=Row{key:format!("search:@{text}"),depth:0,label:name,icon:Icon::Folder,cat:FOLDER,open:Some(false),bright:false,item:Item::None,path:Some(path.clone())};
                    publish(row);
                    if let Ok(entries) = std::fs::read_dir(&path) {
                        pending.extend(entries.flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.')).map(|e| e.path()));
                    }
                } else {
                    let name = folder_name(&path);
                    let icon = file_icon(&name);
                    let label = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                    let text = path.to_string_lossy().into_owned();
                    let row = Row { key: format!("search:@{text}"), depth: 0, label, icon, cat: FILE, open: None, bright: false,
                        item: if icon == Icon::FileAudio { Item::Sample(text) } else if crate::presets::is_preset_file(&path) {Item::Preset(text)} else { Item::File(text) }, path: Some(path) };
                    publish(row);
                }
            }
            keys.sort_unstable();
            let order = keys.into_iter().map(|(_, _, i)| i).collect();
            let mut d = data.lock().unwrap();
            d.rows.order = order;
            d.done = true; d.changed = true;
        });
    }
}

fn tree(s: &State) -> Vec<Row> {
    let mut out = Vec::new();
    let tab = s.browser_tab;
    if tab == PARAMETERS_TAB { return parameter_rows(s); }
    if [1,2,4].contains(&tab) {
        let root=match tab {1=>0,2=>1,_=>2};
        let (label,icon,cat)=ROOTS[root];
        let key=format!("{tab}:{label}");
        let open=is_open(s,&key);
        out.push(Row{key:key.clone(),depth:0,label:label.into(),icon,cat,open:Some(open),bright:open,item:Item::None,path:None});
        if open {match root {0=>project_rows(s,&key,cat,&mut out),1=>plugin_rows(s,&key,cat,&mut out),_=>preset_rows(s,&key,cat,&mut out)}}
        return out;
    }
    if tab == 3 {
        out.extend(library::saved_rows(s,true));
        for path in crate::browser::favorites() {
            let key = format!("3:@{}", path.display());
            let label = folder_name(&path);
            let dir = path.is_dir();
            let open = dir && is_open(s, &key);
            let icon = if dir { if open { Icon::FolderOpen } else { Icon::Folder } } else { file_icon(&label) };
            let name = path.to_string_lossy().into_owned();
            let item = if dir { Item::None } else if icon == Icon::FileAudio { Item::Sample(name) }
                else if crate::presets::is_preset_file(&path) { Item::Preset(name) } else { Item::File(name) };
            out.push(Row { key: key.clone(), depth: 0, label, icon, cat: if dir { FOLDER } else { FILE }, open: dir.then_some(open), bright: true, item, path: Some(path.clone()) });
            if open { disk_rows(s, &path, &key, 1, &mut out); }
        }
        return out;
    }
    if tab==0 && opt(s,OPT_TREE_PLUGINS) {
        let key="0:Plugin database";
        let open=is_open(s,key);
        out.push(Row{key:key.into(),depth:0,label:"Plugin database".into(),icon:Icon::Plug,cat:1,open:Some(open),bright:open,item:Item::None,path:None});
        if open {plugin_rows(s,key,1,&mut out);}
    }
    // Samples opens directly at the user's library contents, with no redundant root row.
    let root = samples_root();
    disk_rows(s, &root, &disk_key(&root), 0, &mut out);
    for path in library_roots(s).into_iter().filter(|p| *p != root) {
        let key=disk_key(&path);
        if path.is_file() && file_icon(&path.to_string_lossy())==Icon::FileAudio {
            out.push(Row {key,depth:0,label:root_label(s,&path),icon:Icon::FileAudio,cat:FILE,open:None,bright:true,
                item:Item::Sample(path.to_string_lossy().into_owned()),path:Some(path)});
            continue;
        }
        let open=is_open(s,&key);
        out.push(Row {key:key.clone(),depth:0,label:root_label(s,&path),icon:if open {Icon::FolderOpen}else{Icon::Folder},cat:FOLDER,open:Some(open),bright:open,item:Item::None,path:Some(path.clone())});
        if open {disk_rows(s,&path,&key,1,&mut out);}
    }
    out
}

/// Stable instance keys keep equally named plugins and their automation targets separate.
pub fn parameter_node_key(key: usize) -> String { format!("{PARAMETERS_TAB}:plugin/{key}") }

fn parameter_rows(s: &State) -> Vec<Row> {
    let mut out = Vec::new();
    for &key in s.params.lists.keys() {
        if !s.params.has_params(key) { continue; }
        let (label, icon) = if let Some((track, slot)) = crate::plugins::fx_of(key) {
            let Some(label) = crate::params::effect_label(s, track, slot) else { continue; };
            (format!("{label} - Slot {}", slot + 1), Icon::Speaker)
        } else {
            let Some(label) = channel_label(s, key) else { continue; };
            (format!("{label} - Channel {}", key + 1), Icon::Plug)
        };
        let node = parameter_node_key(key);
        let open = is_open(s, &node);
        out.push(Row { key: node.clone(), depth: 0, label, icon, cat: 1, open: Some(open), bright: open, item: Item::None, path: None });
        if open {
            for (index, entry) in s.params.visible(key) {
                out.push(Row { key: format!("{node}/{index}"), depth: 1, label: entry.name.clone(), icon: Icon::Slide, cat: 1, open: None, bright: false, item: Item::Param(key, index), path: None });
            }
        }
    }
    out
}

fn section(s: &State, parent: &str, label: &str, icon: Icon, cat: u8, out: &mut Vec<Row>) -> bool {
    let key = format!("{parent}/{label}");
    let open = is_open(s, &key);
    out.push(Row { key, depth: 1, label: label.into(), icon, cat, open: Some(open), bright: open, item: Item::None, path: None });
    open
}

fn leaf(out: &mut Vec<Row>, parent: &str, label: String, icon: Icon, cat: u8, bright: bool, item: Item) {
    out.push(Row { key: format!("{parent}/{label}"), depth: 2, label, icon, cat, open: None, bright, item, path: None });
}

/// Tree key of a dropped folder root (All tab).
pub fn disk_key(path: &Path) -> String {
    format!("0:@{}", path.display())
}

/// A dropped folder's label: its name (the whole path for a drive root).
pub fn folder_name(path: &Path) -> String {
    path.file_name().map(|n| crate::starter_pack::display_name(&n.to_string_lossy()).to_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// A dropped folder root's label: its Browser name (File ▸ Browser extra search folders, `crate::search_folders`),
/// else the folder's name.
pub fn root_label(s: &State, path: &Path) -> String {
    s.browser_names.get(path).filter(|n| !n.is_empty())
        .map(|name| crate::starter_pack::display_name(name).to_owned())
        .unwrap_or_else(|| folder_name(path))
}

/// One directory entry of a dropped folder (spec §6).
#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub dir: bool,
    pub size: u64,
    pub modified: Option<std::time::SystemTime>,
    /// When the file was made: Sort files by ▸ Date (`crate::browser_pick`).
    pub created: Option<std::time::SystemTime>,
}

/// The listing of `dir`: subfolders, then files, each sorted by name, hidden/system entries left out
/// (spec §6). Cached until the structure is reread (Ctrl+R).
pub fn list_dir(s: &State, dir: &Path) -> Rc<Vec<Entry>> {
    if let Some(v) = s.browser_dirs.borrow().get(dir) {
        return v.clone();
    }
    let Ok(entries)=std::fs::read_dir(dir) else {return Rc::new(Vec::new());};
    let mut v: Vec<Entry> = {
            let rd=entries;
            rd.flatten()
                .filter_map(|e| {
                    let md = crate::browser_index::listed_metadata(&e)?;
                    let name = e.file_name().to_string_lossy().into_owned();
                    let low = name.to_ascii_lowercase();
                    #[cfg(windows)]
                    {
                        use std::os::windows::fs::MetadataExt;
                        // FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM
                        if md.file_attributes() & 0x6 != 0 {
                            return None;
                        }
                    }
                    if name.starts_with('.') || low == "desktop.ini" || low == "thumbs.db" {
                        return None;
                    }
                    Some(Entry { name, path: e.path(), dir: md.is_dir(), size: md.len(), modified: md.modified().ok(), created: md.created().ok() })
                })
                .collect()
        };
    crate::browser_pick::sort(s, &mut v);
    let v = Rc::new(v);
    s.browser_dirs.borrow_mut().insert(dir.to_path_buf(), v.clone());
    v
}

/// Icon for a file by extension (spec §6 table).
pub fn file_icon(name: &str) -> Icon {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        ext if file_filter::AUDIO_EXTENSIONS.contains(&ext) => Icon::FileAudio,
        "mid" | "midi" => Icon::PianoRoll,
        "lmn" | "lemon" | "mls" | "flp" => Icon::FileProject,
        "txt" | "url" | "pdf" | "nfo" | "rtf" | "htm" | "html" | "md" => Icon::FileText,
        "fxp" | "fxb" | "fst" | "vstpreset" | "nmsv" | "spf" | "h2p" | "clap-preset" | "ospreset" => Icon::FilePreset,
        "zip" | "rar" | "7z" => Icon::FileZip,
        _ => Icon::FileBlank,
    }
}

/// Rows of an opened disk folder: its subfolders (recursing into opened ones), then its files.
fn disk_rows(s: &State, dir: &Path, key: &str, depth: u8, out: &mut Vec<Row>) {
    for e in list_dir(s, dir).iter() {
        let k = format!("{key}/{}", e.name);
        if e.dir {
            let open = is_open(s, &k);
            let icon = if open { Icon::FolderOpen } else { Icon::Folder };
            out.push(Row { key: k.clone(), depth, label: crate::starter_pack::display_name(&e.name).to_owned(), icon, cat: FOLDER, open: Some(open), bright: open, item: Item::None, path: Some(e.path.clone()) });
            if open {
                disk_rows(s, &e.path, &k, depth.saturating_add(1), out);
            }
        } else {
            let icon = file_icon(&e.name);
            let p = e.path.to_string_lossy().into_owned();
            let stem = || e.name.rsplit_once('.').map_or(e.name.as_str(), |(a, _)| a).to_string();
            let (label, item) = if icon == Icon::FileAudio {
                (stem(), Item::Sample(p))
            } else if crate::presets::is_preset_file(&e.path) {
                (stem(), Item::Preset(p))
            } else {
                (e.name.clone(), Item::File(p))
            };
            out.push(Row { key: k, depth, label, icon, cat: FILE, open: None, bright: false, item, path: Some(e.path.clone()) });
        }
    }
}

fn project_rows(s: &State, root: &str, cat: u8, out: &mut Vec<Row>) {
    let p = &s.project;
    for &(name, icon) in PROJECT {
        if name == INITIALIZED_CONTROLS && p.init_controls.is_empty() {
            continue;
        }
        if name == PROJECT_DATA {
            if let Some(dir) = crate::data_folder::folder(s) {
                data_folder_rows(s, root, &dir, cat, out);
            }
            continue;
        }
        if !section(s, root, name, icon, cat, out) {
            continue;
        }
        let parent = format!("{root}/{name}");
        match name {
            // Undone steps grey, their arrow mirrored (spec: ui/settings-choices.md "Undo history: the four checks").
            "History" => {
                for (e, step) in s.history.entries(&crate::settings_file::store()) {
                    let icon = if s.history.undone(e) { Icon::Redo } else { Icon::Undo };
                    let (bright, item) = (s.history.current(e), Item::History(e));
                    out.push(Row { key: format!("{parent}/{e}"), depth: 2, label: step.into(), icon, cat, open: None, bright, item, path: None });
                }
            }
            "Patterns" => {
                let mut pats: Vec<_> = p.patterns.iter().collect();
                pats.sort_by_key(|p| p.number);
                for pat in pats {
                    let label = pat.name.clone().unwrap_or_else(|| format!("Pattern {}", pat.number));
                    leaf(out, &parent, label, Icon::Note, cat, pat.number == s.pattern, Item::Pattern(pat.number));
                }
            }
            // Hosted plugins open into their parameters (spec: plugins/plugin-parameters.md §6).
            "Generators" => {
                for i in 0..p.channels.len() {
                    let label = channel_label(s, i).unwrap_or_default();
                    plugin_node(s, out, &parent, label, Icon::Plug, cat, i == s.selected_channel, Item::Channel(i), i);
                }
            }
            "Effects" => {
                for m in &p.mixer {
                    for k in (0..m.slots.len()).filter(|&k| m.slots[k].is_some()) {
                        let label = crate::params::effect_label(s, m.index, k as u8).unwrap_or_default();
                        plugin_node(s, out, &parent, label, Icon::Speaker, cat, false, Item::None, crate::plugins::fx_key(m.index, k as u8));
                    }
                }
            }
            // "<owner> - <setting>", as the automation clip on the control is named.
            INITIALIZED_CONTROLS => {
                for c in &p.init_controls {
                    leaf(out, &parent, crate::init::name(s, c.target), Icon::Slide, cat, false, Item::None);
                }
            }
            REMOTE_CONTROL => {
                for link in crate::remote::links() {
                    leaf(out, &parent, crate::remote::label(s, &link), Icon::MidiControl, cat, false, Item::None);
                }
            }
            "Samples" => {
                for c in &p.channels {
                    if let Some(path) = c.sample_path.as_ref().filter(|p| !p.is_empty()) {
                        let file = path.rsplit(['/', '\\']).next().unwrap_or(path).to_string();
                        leaf(out, &parent, file, Icon::Wave, cat, false, Item::Sample(path.clone()));
                    }
                }
            }
            _ => {}
        }
    }
}

/// The Project data section: the data folder `dir`, opened like a folder (its subfolders, then its files).
fn data_folder_rows(s: &State, root: &str, dir: &Path, cat: u8, out: &mut Vec<Row>) {
    let key = format!("{root}/{PROJECT_DATA}");
    let open = is_open(s, &key);
    let icon = if open { Icon::FolderOpen } else { Icon::Folder };
    out.push(Row { key: key.clone(), depth: 1, label: PROJECT_DATA.into(), icon, cat, open: Some(open), bright: open, item: Item::None, path: Some(dir.to_path_buf()) });
    // All indexes the project folder with the sample libraries on its search worker.
    if open && !(s.browser_tab==library::ALL && !s.browser_search.is_empty()) {
        disk_rows(s, dir, &key, 2, out);
    }
}

/// A channel's row label under Generators.
pub fn channel_label(s: &State, i: usize) -> Option<String> {
    let c = s.project.channels.get(i)?;
    Some(c.name.clone().or_else(|| crate::project_plugins::plugin_title(c)).unwrap_or_else(|| format!("Channel {}", i + 1)))
}

/// A generator / effect row: a leaf, or a node listing its parameters when it is a hosted plugin that has some.
#[allow(clippy::too_many_arguments)]
fn plugin_node(s: &State, out: &mut Vec<Row>, parent: &str, label: String, icon: Icon, cat: u8, bright: bool, item: Item, key: usize) {
    if !s.params.has_params(key) {
        return leaf(out, parent, label, icon, cat, bright, item);
    }
    let k = format!("{parent}/{label}");
    let open = is_open(s, &k);
    out.push(Row { key: k.clone(), depth: 2, label, icon, cat, open: Some(open), bright: bright || open, item, path: None });
    if open {
        for (index, e) in s.params.visible(key) {
            out.push(Row { key: format!("{k}/{index}"), depth: 3, label: e.name.clone(), icon: Icon::Slide, cat, open: None, bright: false, item: Item::Param(key, index), path: None });
        }
    }
}

/// Plugin presets: a folder per plugin with presets (the user's preset folders and the factory presets' plugins, by
/// name), each listing the user's presets (sub-folders as folders), then a "Factory" folder with the factory ones.
fn preset_rows(s: &State, root: &str, cat: u8, out: &mut Vec<Row>) {
    let user_root = crate::presets::root();
    let mut plugins: Vec<String> = user_root.as_deref().map(|r| list_dir(s, r).iter().filter(|e| e.dir).map(|e| e.name.clone()).collect()).unwrap_or_default();
    for f in crate::presets::factory_plugins() {
        if !plugins.iter().any(|p| p == f) {
            plugins.push(f.to_string());
        }
    }
    plugins.sort_by_key(|p| p.to_lowercase());
    let preset = |out: &mut Vec<Row>, parent: &str, depth: u8, label: String, path: &Path| {
        let disk = (!crate::presets::is_factory(path)).then(|| path.to_path_buf());
        out.push(Row { key: format!("{parent}/{label}"), depth, label, icon: Icon::FilePreset, cat, open: None, bright: false, item: Item::Preset(path.to_string_lossy().into_owned()), path: disk });
    };
    let folder = |out: &mut Vec<Row>, key: &str, depth: u8, label: &str| -> bool {
        let open = is_open(s, key);
        let icon = if open { Icon::FolderOpen } else { Icon::Folder };
        out.push(Row { key: key.to_string(), depth, label: label.into(), icon, cat: FOLDER, open: Some(open), bright: open, item: Item::None, path: None });
        open
    };
    for plugin in plugins {
        let pk = format!("{root}/{plugin}");
        if !folder(out, &pk, 1, &plugin) {
            continue;
        }
        if let Some(dir) = user_root.as_ref().map(|r| r.join(&plugin)) {
            let entries = list_dir(s, &dir);
            for e in entries.iter().filter(|e| e.dir) {
                let k = format!("{pk}/{}", e.name);
                if folder(out, &k, 2, &e.name) {
                    for f in list_dir(s, &e.path).iter().filter(|f| !f.dir && crate::presets::is_preset_file(&f.path)) {
                        preset(out, &k, 3, crate::presets::shown_name(&f.path), &f.path);
                    }
                }
            }
            for e in entries.iter().filter(|e| !e.dir && crate::presets::is_preset_file(&e.path)) {
                preset(out, &pk, 2, crate::presets::shown_name(&e.path), &e.path);
            }
        }
        let fac = crate::presets::factory(&plugin);
        if fac.is_empty() {
            continue;
        }
        let fk = format!("{pk}/<factory>");
        if folder(out, &fk, 2, "Factory") {
            for p in &fac {
                preset(out, &fk, 3, p.name.clone(), &p.path);
            }
        }
    }
}

/// The plugin menus' generators and effects (spec: ui/plugin-menu.md §5).
fn plugin_rows(s: &State, root: &str, cat: u8, out: &mut Vec<Row>) {
    for (effect, title, icon, list) in [(false, "Generators", Icon::Plug, &s.plugdb.lists.gens), (true, "Effects", Icon::Speaker, &s.plugdb.lists.fx)] {
        if !section(s, root, title, icon, cat, out) { continue; }
        let parent = format!("{root}/{title}");
        let groups: std::collections::BTreeMap<String, Vec<String>> = crate::prefs::text(if effect { "fl_effect_groups" } else { "fl_generator_groups" }).and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_default();
        let mut used = std::collections::HashSet::new();
        for (group, names) in groups {
            let entries: Vec<_> = list.iter().filter(|e| names.iter().any(|n| crate::plugin_menu::normalized(n) == crate::plugin_menu::normalized(&e.name))).collect();
            if entries.is_empty() { continue; }
            let key = format!("{parent}/{group}");
            let open = is_open(s, &key);
            out.push(Row { key: key.clone(), depth: 2, label: group, icon: Icon::Folder, cat, open: Some(open), bright: open, item: Item::None, path: None });
            for e in entries {
                used.insert(e.uid.clone());
                if open {
                    leaf(out, &key, e.label.clone(), icon, cat, false, if effect { Item::Effect(e.index) } else { Item::Generator(e.index) });
                    if let Some(row) = out.last_mut() { row.depth = 3; }
                }
            }
        }
        for e in list.iter().filter(|e| !used.contains(&e.uid)) {
            leaf(out, &parent, e.label.clone(), icon, cat, false, if effect { Item::Effect(e.index) } else { Item::Generator(e.index) });
        }
    }
}

/// Height of the list viewport for a browser of height `h` (from `WORK_Y`).
pub fn list_h(s: &State) -> f32 {
    if s.browser_tab == 5 || s.browser_sel.is_none() { return list_h_for(s, &[]); }
    list_h_for(s, &rows(s))
}

fn list_h_for(s: &State, rows: &[Row]) -> f32 {
    let panel = if s.browser_tab == crate::shared_themes::TAB { crate::shared_themes::HEADER } else if s.browser_tab == 5 { crate::plugin_downloads::detail_height(s) } else { info_h(rows, s) };
    (s.screen.1 - list_top(s) - footer_h(s) - panel).max(0.0)
}

/// The selected disk entry, shown in the info panel (spec §6).
fn info_path(rows: &[Row], s: &State) -> Option<PathBuf> {
    if !crate::workspace_visibility::shown("visible_browser-info") { return None; }
    let k = s.browser_sel.as_deref()?;
    rows.iter().find(|r| r.key == k)?.path.clone()
}

fn info_h(rows: &[Row], s: &State) -> f32 {
    if crate::browser_preview::visible(s) {crate::browser_preview::height(s)} else if info_path(rows, s).is_some() { INFO_H } else { 0.0 }
}

/// `35 B`, `12.4 KB`, `2.29 MB` (spec §6).
pub fn size_text(n: u64) -> String {
    let f = n as f64;
    if n < 1024 {
        format!("{n} B")
    } else if f < 1024.0 * 1024.0 {
        format!("{:.2} KB", f / 1024.0)
    } else if f < 1024.0 * 1024.0 * 1024.0 {
        format!("{:.2} MB", f / 1024.0 / 1024.0)
    } else {
        format!("{:.2} GB", f / 1024.0 / 1024.0 / 1024.0)
    }
}

/// Local `M/D/YYYY h:mm:ss AM` (spec §6).
pub fn date_text(t: std::time::SystemTime) -> String {
    let Some((y, mo, d, h, mi, se)) = local_time(t) else { return String::new() };
    let (h12, ap) = match h {
        0 => (12, "AM"),
        1..=11 => (h, "AM"),
        12 => (12, "PM"),
        _ => (h - 12, "PM"),
    };
    format!("{mo}/{d}/{y} {h12}:{mi:02}:{se:02} {ap}")
}

/// A file time in the local time zone: (year, month, day, hour, minute, second).
fn local_time(t: std::time::SystemTime) -> Option<(u16, u16, u16, u16, u16, u16)> {
    use chrono::{Datelike, Timelike};
    let l = chrono::DateTime::<chrono::Local>::from(t);
    let n = |v: u32| u16::try_from(v).ok();
    Some((u16::try_from(l.year()).ok()?, n(l.month())?, n(l.day())?, n(l.hour())?, n(l.minute())?, n(l.second())?))
}

/// The info panel above the footer: title, date, size, path of the selected disk entry (spec §6).
fn paint_info(ui: &mut Ui, s: &State, path: &Path, r: Rect) {
    let t = ui.t;
    ui.c.fill_rect(r, t.browser_tabs);
    icons::draw(ui.c, Icon::FolderPlus, Rect::new(r.right() - 52.0, r.bottom() - 50.0, 44.0, 44.0), t.browser_tabs.shade(0.1));
    let md = std::fs::metadata(path).ok();
    let dir = md.as_ref().is_some_and(|m| m.is_dir());
    let size = if dir { list_dir(s, path).iter().filter(|e| !e.dir).map(|e| e.size).sum() } else { md.as_ref().map_or(0, |m| m.len()) };
    let date = md.and_then(|m| m.modified().ok()).map(date_text).unwrap_or_default();
    let f = os_ui::Font::new(13);
    let language = Language::current();
    let labels = ["Title", "Date", "Size", "Path"].map(|label| language.text(label));
    let label_width = labels.iter().map(|label| ui.c.text_width(f, label))
        .fold(30.0, f32::max).min(r.w * 0.4);
    let (lx, vx, lh) = (r.x + 5.0, r.x + label_width + 10.0, 15.0);
    let vw = r.right() - vx - 4.0;
    let mut y = r.y + 3.0;
    let title = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string());
    for (label, value) in labels.into_iter().zip([title, date, size_text(size)]) {
        ui.c.text_clip(f, lx, y, label_width, t.text_dim, label);
        ui.c.text_clip(f, vx, y, vw, t.text, &value);
        y += lh;
    }
    ui.c.text_clip(f, lx, y, label_width, t.text_dim, labels[3]);
    // Wrap the path at any character (FL breaks mid-word too).
    let mut line = String::new();
    for ch in path.display().to_string().chars() {
        line.push(ch);
        if ui.c.text_width(f, &line) > vw {
            let last = line.pop().unwrap_or(' ');
            ui.c.text(f, vx, y, t.text, &line);
            y += lh;
            line = last.to_string();
            if y + lh > r.bottom() {
                return;
            }
        }
    }
    ui.c.text(f, vx, y, t.text, &line);
}

/// Top of the rows: below the search box when "Search box on top" is on (spec §4).
pub fn list_top(s: &State) -> f32 {
    if s.studio && library::enabled() { return super::work_y(s) + studio::HEAD; }
    if library::enabled() { return super::work_y(s) + if s.fl_aero { aero::header_height(s) } else { 59. }; }
    let lift = super::work_y(s) - super::WORK_Y;
    lift + if s.vintage_2005 {128.0}else{LIST_Y} + if opt(s,OPT_TOP) {SEARCH_ROW} else {0.}
}

/// Height of the search row above the list ("Search box on top").
const SEARCH_ROW: f32 = 27.0;

pub fn row_h(s:&State)->f32 {if s.browser_tab==crate::shared_themes::TAB {crate::shared_themes::HEIGHT}else if s.browser_tab==5 {crate::plugin_downloads::ROW_H}else if s.vintage_2005 {if s.params.generic_editor.is_some(){17.0}else{13.0}}else if s.fl_aero && s.browser_tab==0 {36.}else{ROW_H}}

/// Scroll geometry shared by painting and pointer handling.
pub fn scrollbar(s: &State) -> Option<(Rect, Rect)> {
    scroll_geometry(s).map(|(track, thumb, _)| (track, thumb))
}

pub(crate) fn scroll_geometry(s: &State) -> Option<(Rect, Rect, f32)> {
    let rows = rows(s);
    let h = list_h_for(s, &rows);
    let (track, thumb) = scrollbar_for(s, h, rows.len())?;
    Some((track, thumb, rows.len() as f32 * row_h(s) - h))
}

fn scrollbar_for(s:&State,h:f32,count:usize)->Option<(Rect,Rect)> {
    let max=(count as f32*row_h(s)-h).max(0.);
    if max <= 0. || h <= 0. { return None; }
    let track = Rect::new(super::browser_content(s).right() - 11., list_top(s) + if s.browser_tab == crate::shared_themes::TAB { crate::shared_themes::HEADER } else { 0. }, 11., h);
    let thumb_h = (h * h / (h + max)).max(24.).min(h);
    let y = track.y + s.browser_scroll.clamp(0., max) / max * (h - thumb_h);
    Some((track, Rect::new(track.x + 2., y, 7., thumb_h)))
}

pub fn max_scroll(s: &State) -> f32 {
    let rows = rows(s);
    (rows.len() as f32 * row_h(s) - list_h_for(s, &rows)).max(0.0)
}

/// A hovered row whose label does not fit scrolls it slowly to its end and back (spec §9): the row, when the hover
/// began, the label's rect, how much of the label is cut and the offset last painted.
#[derive(Debug, Clone, PartialEq)]
pub struct Marquee {
    pub key: String,
    pub since: std::time::Instant,
    pub rect: Rect,
    pub over: f32,
    pub off: f32,
}

/// The scroll's pause at either end (s) and speed (px/s).
const MARQUEE_WAIT: f32 = 1.0;
const MARQUEE_SPEED: f32 = 30.0;

/// How far a label cut by `over` px is scrolled `t` s into the hover: still, to its end, still, back to its start, and
/// again; whole px.
pub fn marquee_offset(t: f32, over: f32) -> f32 {
    if over <= 0.0 {
        return 0.0;
    }
    let run = over / MARQUEE_SPEED;
    let p = t.max(0.0) % (2.0 * (MARQUEE_WAIT + run));
    let out = (p - MARQUEE_WAIT).clamp(0.0, run);
    let back = (p - 2.0 * MARQUEE_WAIT - run).clamp(0.0, run);
    ((out - back) * MARQUEE_SPEED).round()
}

/// Whether `row` is one of those selected.
fn picked(s: &State, row: &Row) -> bool {
    s.browser_sel.as_deref() == Some(row.key.as_str()) || s.browser_samples.contains(&row.key) || crate::browser_pick::selected(s, &row.key)
}

pub fn paint(ui: &mut Ui, s: &State, r: Rect) {
    let t = ui.t;
    let language = Language::current();
    if s.browser_auto_hidden && s.native_view != Some(crate::app::Win::Browser) {
        ui.c.fill_rect(r,t.browser_title);
        ui.hit(r,Action::Swallow,"Move here to show the browser");
        ui.c.fill_rect(Rect::new(r.x+2.,r.y+8.,3.,28.),t.text_dim);
        return;
    }
    // Measured with the browser top at `WORK_Y`; it moves up with a hidden toolbar (spec: ui/toolbar-menu.md §5).
    let dy = r.y - super::WORK_Y;
    // The panel left of the splitter: 201 px measured, wider as the splitter is dragged (§9).
    let content = super::browser_content(s);
    let (bx, bw) = (content.x, content.w);
    ui.hit(r, Action::Swallow, "");
    let library = library::enabled();
    let glass_dock = s.fl_aero && library;
    let filter_button = crate::workspace_visibility::shown(file_filter::VISIBILITY) && !matches!(s.browser_tab, 5 | crate::shared_themes::TAB);
    let studio_head = s.studio && library;
    if studio_head {
        ui.c.fill_cell(content, t.browser_list);
        studio::head(ui, s, Rect::new(bx, r.y, bw, studio::HEAD));
    } else if glass_dock {
        aero::backdrop(ui, s, r);
        aero::header(ui,s,filter_button);
    } else {
    // Title bar.
    let title=Rect::span(bx, bx + bw - 1.0, 83.0 + dy, 105.0 + dy);
    if s.fl_aero {os_ui::aero::glass(ui.c,title,t.browser_title,7.);}
    else {ui.c.fill_rect(title,t.browser_title);}
    if s.vintage_2005 {crate::vintage_rack_art::header_middle(ui.c,Rect::new(bx,83.+dy,bw,23.));}
    let at = menu_at(s);
    let menu_open = s.playlist.popup.as_ref().is_some_and(|p| p.x == at.0 && p.y == at.1);
    let mhov = ui.hit(Rect::new(bx + 2.0, 85.0 + dy, 16.0, 18.0), Action::BrowserMenu, language.text("Browser options"));
    if mhov || menu_open {
        ui.c.stroke_rrect(Rect::new(bx + 3.0, 86.0 + dy, 15.0, 16.0), 2.0, 1.2, t.browser_tab_outline);
    }
    icons::draw(ui.c, Icon::ArrowRight, Rect::new(bx + 5.0, 87.0 + dy, 12.0, 14.0), if mhov || menu_open { t.glyph } else { t.text_dim });
    let tools_x=if s.ml_smooth || s.ml_clear || s.fl_aero {(bx+bw-44.).max(bx+17.)}else{bx+17.};
    // Both folder actions use the same hover treatment as the Browser menu.
    for (r, icon, action, hint) in [
        (Rect::new(tools_x, 85.0 + dy, 16.0, 18.0), Some(Icon::ArrowUp), Action::BrowserCollapse, "Collapse structure (Ctrl+Up)"),
        (Rect::new(tools_x+16., 85.0 + dy, 15.0, 18.0), None, Action::BrowserReread, REFRESH_HINT),
    ] {
        if icon.is_none() && !crate::workspace_visibility::shown(REFRESH_VISIBILITY) {
            continue;
        }
        let hov = ui.hit(r, action, language.text(hint));
        if hov {
            ui.c.stroke_rrect(Rect::new(r.x + 1.0, 86.0 + dy, r.w - 1.0, 16.0), 2.0, 1.2, t.browser_tab_outline);
        }
        let icon_rect = Rect::new(r.x + 1.0, 87.0 + dy, 12.0, 14.0);
        let ink = if hov { t.glyph } else { t.text_dim };
        if let Some(icon) = icon {
            icons::draw(ui.c, icon, icon_rect, ink);
        } else {
            refresh_icon(ui.c, icon_rect, ink);
        }
    }
    let filter_x = if s.ml_smooth || s.ml_clear || s.fl_aero { tools_x - 68. } else { bx + bw - 68. };
    if filter_button {
        let rect = Rect::new(filter_x, 85. + dy, 64., 18.);
        let active = s.browser_file_filter.supported_only;
        let hovered = ui.hit(rect, Action::BrowserSupportedFiles, language.text("Supported files only"));
        if active || hovered {
            ui.c.stroke_rrect(rect, 3., 1., t.browser_tab_outline);
        }
        let label = language.text("Supported");
        let font = ui.c.fit_font(os_ui::Font::new(11), label, rect.w - 6.0);
        ui.c.text_center(font, rect, if active { t.accent } else { t.text }, label);
    }
    if s.ml_smooth || s.ml_clear || s.fl_aero {
        let label = crate::prefs::language::Language::current().text(if s.ml_clear || s.fl_aero { "Browser" } else { "Library" });
        let end = if filter_button { filter_x } else { tools_x };
        let room = (end - bx - 25.).max(0.);
        let font = if s.fl_aero {
            (10..=17).rev().map(|size|os_ui::Font::new(size).bold())
                .find(|&font|ui.c.text_width(font,label)<=room).unwrap_or(os_ui::Font::new(10))
        } else { ui.c.fit_font(os_ui::Font::new(13).bold(), label, room - 1.) };
        let top = 94. + dy - ui.c.line_height(font) / 2.;
        if s.fl_aero {
            ui.c.text_clip(font,bx+22.,top,room,t.text,label);
        } else if ui.c.text_width(font, label) <= room {
            ui.c.text(font, bx + 22., top, t.text, label);
        }
    } else {
        let end = if filter_button { filter_x } else { bx + bw };
        ui.c.text_clip(os_ui::Font::new(if s.graphite {12}else{14}),bx+52.,85.+dy,(end-bx-56.).max(0.),t.text_dim,crate::prefs::language::Language::current().text("Browser"));
    }
    if library {
        let bar=Rect::new(bx,106.+dy,bw,36.);
        ui.c.fill_rect(bar,t.browser_tabs);
        let field=Rect::new(bx+5.,bar.y+4.,(bw-10.).max(1.),28.);
        search_box(ui,s,field);
        icons::draw(ui.c,Icon::Search,Rect::new(field.x+6.,field.cy()-7.,14.,14.),t.text_dim);
    } else {
    // Tabs (spec ui/browser.md §1): FL's five without Online content, sharing the strip.
    ui.c.fill_rect(Rect::span(bx, bx + bw - 1.0, 106.0 + dy, (if s.vintage_2005 {127.0}else{141.0}) + dy), t.browser_tabs);
    let builtins = tabs(s);
    let copies: Vec<_> = s.browser_tab_clones.visible().collect();
    let step = ((bw - 6.) / (builtins.len() + copies.len()) as f32).min(50.);
    let active_tab = s.browser_tab_clones.active_id().unwrap_or(s.browser_tab);
    let items = builtins.into_iter().map(|(i, icon, name)| (i, icon, name, None))
        .chain(copies.into_iter().enumerate().map(|(slot, (i, name))| (i, Icon::Page, name, Some(slot + 1))));
    for (slot, (i, icon, tip, copy)) in items.enumerate() {
        let cx = bx + 3. + step*(slot as f32+0.5);
        let tab_w=(step-2.).min(36.);
        let rr = Rect::new(cx - tab_w/2., 108.0 + dy, tab_w, if s.vintage_2005 {18.0}else{30.0});
        let hov = ui.hit(rr, Action::BrowserTab(i), if copy.is_some() { tip } else { language.text(tip) }.to_owned());
        let active = active_tab == i;
        let studio = super::lemon(ui);
        if active && studio { os_ui::kit::lemon::raised_face(ui.c, rr, 6.0, t.button); }
        else if active { ui.c.stroke_rrect(rr, 4.0, 1.5, t.browser_tab_outline); }
        let c = if active && studio { t.main() } else if hov || active { t.glyph } else if studio { t.text_dim } else { t.glyph.shade(-0.1) };
        let size = (if s.vintage_2005 { 12. } else { 18_f32 }).min(tab_w - 2.).max(1.);
        if let Some(number) = copy {
            ui.c.text_center(os_ui::Font::new(11), rr, c, &number.to_string());
        } else {
            icons::draw(ui.c, icon, Rect::new(cx - size / 2., rr.cy() - size / 2., size, size), c);
        }
    }
    }
    }
    // List.
    let top = list_top(s);
    let search_on_top = opt(s,OPT_TOP);
    if search_on_top && !library {
        ui.c.fill_rect(Rect::new(bx, (if s.vintage_2005 {128.0}else{LIST_Y}) + dy, bw, SEARCH_ROW), t.browser_footer);
        search_box(ui, s, Rect::new(bx + 13.0, (if s.vintage_2005 {128.0}else{LIST_Y}) + dy + 4.0, bw - 38.0, 20.0));
    }
    let body_inset=if library {library::content_inset(s)}else{0.};
    {
    let (bx,bw)=(bx+body_inset,bw-body_inset);
    if s.browser_tab == crate::shared_themes::TAB {
        let list = Rect::new(bx, top, bw, (r.bottom() - footer_h(s) - top).max(0.));
        ui.c.push_clip(list);
        ui.clip_hit_rect(list, |ui| crate::shared_themes::paint(ui, s, list));
        ui.c.pop_clip();
    } else if s.browser_tab==5 {
        let list = Rect::new(bx, top, (bw - 4.).max(0.), (r.bottom() - footer_h(s) - top).max(0.));
        ui.c.fill_rect(Rect { w: bw, ..list }, t.browser_list);
        ui.c.push_clip(list);
        ui.clip_hit_rect(list, |ui| crate::plugin_downloads::paint(ui, s, list));
        ui.c.pop_clip();
    } else {
    let rows = rows(s);
    let info = info_path(&rows, s);
    let ih = info_h(&rows,s);
    let list = Rect::span(bx + 13.0, bx + bw - 1.0, top, r.bottom() - footer_h(s) - ih);
    if !glass_dock {
    ui.c.fill_rect(Rect::new(bx, top, 13.0, list.h), if super::lemon(ui) { t.browser_list } else { t.browser_tabs.shade(0.02) });
    if s.fl_aero {
        ui.c.push_clip(list);
        crate::wallpaper::aero(ui);
        os_ui::aero::panel(ui.c,list,os_ui::aero::ICE.with_alpha(132),8.);
        ui.c.pop_clip();
    } else { ui.c.fill_rect(list, t.browser_list); }
    }
    ui.hit(Rect::new(bx, top, bw, list.h), Action::BrowserList, "");
    ui.c.push_clip(Rect::new(bx, top, bw, list.h));
    let cats: [Color; 2] = [t.cat_project, t.cat_plugin_db];
    let rh=row_h(s);
    let scroll = s.browser_scroll.min((rows.len() as f32 * rh - list.h).max(0.0)).max(0.0);
    let sel = s.browser_sel.as_deref();
    let favorite_files=if library {crate::browser::favorites()}else{Vec::new()};
    let mut marquee = None;
    let first = (scroll / rh).floor() as usize;
    for (i, row) in rows.iter().enumerate().skip(first.saturating_sub(1)) {
        let y = top + rh * i as f32 - scroll;
        if y > list.bottom() { break; }
        if y + rh < list.y { continue; }
        let x = bx + 13.0 + INDENT * f32::from(row.depth)
            + if glass_dock && s.browser_tab==0 {16.} else {0.};
        let rect = Rect::new(bx + 13.0, y, bw - 13.0, rh);
        // Translate only rows whose identity comes from a built-in section.
        let key = row.key.as_str();
        let static_row = matches!(key, "1:Current project" | "0:Plugin database" | "2:Plugin database"
            | "4:Plugin presets" | "single:roots" | "collection:parent")
            || key.ends_with("/<factory>")
            || key.strip_prefix("1:Current project/").is_some_and(|part| PROJECT.iter().any(|(name, _)| part == *name))
            || matches!(key, "2:Plugin database/Generators" | "2:Plugin database/Effects"
                | "0:Plugin database/Generators" | "0:Plugin database/Effects");
        let caption = if static_row { language.text(&row.label) } else { row.label.as_str() };
        // A parameter row's hint carries its value (spec: plugins/plugin-parameters.md §6); read for the hovered row only.
        let hint = match row.item {
            Item::Param(key, index) if ui.hovering(rect) => crate::params::row_hint(s, key, index),
            _ => caption.to_owned(),
        };
        if t.style.vintage_2005 {
            ui.c.fill_rect(Rect::new(rect.x, rect.y, rect.w - 3.0, 1.0), Color::rgb(0x4b565c));
            ui.c.fill_rect(Rect::new(rect.x, rect.bottom()-1., rect.w - 3.0, 1.0), Color::rgb(0x242e34));
            ui.c.fill_rect(Rect::new(rect.right()-4.0, rect.y, 1.0, rect.h), Color::rgb(0x4b565c));
        }
        let hov = ui.hit(rect.intersect(&list), Action::BrowserRow(i), hint);
        if sel == Some(row.key.as_str()) || s.browser_samples.contains(&row.key) || hov || crate::browser_pick::selected(s, &row.key) {
            if glass_dock {
                let hi=Rect::new(rect.x+1.,rect.y+1.,(rect.w-9.).max(0.),rect.h-2.);
                os_ui::aero::glass(ui.c,hi,if hov {os_ui::aero::ICE} else {os_ui::aero::SKY},7.);
            } else if s.studio {
                let face = if picked(s, row) { t.main() } else { t.browser_row_hi };
                ui.c.fill_rrect(Rect::new(rect.x - 6.0, rect.y + 0.5, rect.w - 2.0, rect.h - 1.0), 5.0, face);
            } else if super::lemon(ui) { ui.c.fill_rrect(Rect::new(rect.x - 7.0, rect.y, rect.w + 3.0, rect.h), 5.0, t.browser_row_hi); }
            else { ui.c.fill_rect(rect, t.browser_row_hi); }
        }
        let base = match row.cat {
            FOLDER => t.browser_folder,
            FILE => t.text.shade(-0.08),
            c => cats[usize::from(c).min(1)],
        };
        let base = if s.fl_aero { t.text } else if s.vintage_2005 && row.depth == 0 && row.open.is_some() {
            match row.label.as_str() {
                "Automation" | "Channel presets" | "Mixer presets" | "Packs" | "Scores" | "Plugin presets" => Color::rgb(0xaa879c),
                "Current project" | "Projects" | "Projects bones" => Color::rgb(0xb38c77),
                _ => Color::rgb(0x91aab3),
            }
        } else { base };
        let c = if row.bright { base.shade(0.12) } else if row.depth > 0 { base.shade(-0.06) } else { base };
        let c = if opt(s,OPT_CONTRAST) {t.text} else {c};
        let c = if matches!(row.item, Item::History(e) if s.history.undone(e)) { t.text_faint } else { c };
        let on = s.studio && picked(s, row);
        let c = if on { t.on_main() } else { c };
        // Expander: only an opened node shows its ▾ in the gutter (FL screenshots, spec §2).
        if s.studio && row.open.is_some() && s.browser_search.is_empty() {
            let dir = if row.open == Some(true) { os_ui::kit::Dir::Down } else { os_ui::kit::Dir::Right };
            os_ui::kit::chevron(ui.c, x - 4.0, y + rh / 2.0, 3.2, dir, if on { c } else { t.text_dim });
        } else if !s.fl_aero && row.open == Some(true) && s.browser_search.is_empty() {
            let (ax, cy) = (x - 9.0, y + rh / 2.0);
            for k in 0..4 {
                let k = k as f32;
                ui.c.fill_rect(Rect::new(ax + k, cy - 2.0 + k, 7.0 - 2.0 * k, 1.0), t.text_dim);
            }
        }
        if library && !s.studio && library::library_tab(s.browser_tab) && row.depth>0 && s.browser_search.is_empty() {
            ui.c.fill_rect(Rect::new(x-10.,y,1.,rh),t.splitter);
            ui.c.fill_rect(Rect::new(x-10.,y+rh*0.5,5.,1.),t.splitter);
        }
        // File-type tints (spec §6): audio / project orange, MIDI blue.
        let ic = match row.icon {
            Icon::FileAudio | Icon::FileProject => t.browser_search,
            Icon::PianoRoll if row.cat == FILE => t.cat_plugin_db,
            _ => c,
        };
        let label_x=x+if s.vintage_2005 {17.}else if s.fl_aero && row.open.is_some() {36.}else{25.};
        let original_tree = s.vintage_2005 && row.open.is_some() &&
            crate::vintage_skin::native(ui.c, "SBItem", usize::from(row.open == Some(true)), x, y);
        if s.fl_aero && row.open.is_some() {
            aero::folder(ui,x,y+rh*0.5,row,!s.browser_search.is_empty());
        } else if s.studio {
            let place = Rect::new(x + 5.0, y, 17.0, rh);
            if matches!(row.icon, Icon::Folder | Icon::FolderOpen | Icon::FolderPlus) {
                super::glyphs::draw(ui, &super::glyphs::FOLDER, place, 15.0, if on { c } else { Color::rgb(0x6aa9ec) });
            } else {
                icons::draw(ui.c, row.icon, Rect::new(place.x + 1.0, place.cy() - 7.5, 15.0, 15.0), if on { c } else { t.text_dim });
            }
        } else if !original_tree {
            icons::draw(ui.c,row.icon,if s.vintage_2005 {Rect::new(x+3.,y+1.,10.,10.)}else{Rect::new(x+6.,y+(rh-17.)*0.5,17.,17.)},ic);
        }
        let (f,w)=(if s.vintage_2005 {os_ui::Font::vintage(11)}else{os_ui::Font::new(if s.fl_aero || s.studio { 14 } else if s.graphite { 12 } else { 17 })},bx+bw-15.-label_x);
        let f=if s.fl_aero && row.open.is_some() {os_ui::Font::new(if s.browser_tab==0 {16} else {15}).bold()} else {f};
        let label_y=if s.fl_aero || s.studio {y+(rh-ui.c.line_height(f))*0.5} else {y+if s.vintage_2005 {1.}else{0.}};
        let star_rect=Rect::new(rect.right()-32.,y,19.,rh);
        let w=if library && rect.bottom()<=list.bottom()+0.1 && rect.y>=list.y &&
            library::paint_star(ui,s,row,i,star_rect,&favorite_files){(w-20.).max(1.)}else{w};
        let w=if let Item::Param(key,index)=row.item {
            if s.params.generic_editor==Some(key) {
                let width=(w*0.42).clamp(25.,65.);
                let value=Rect::new(rect.right()-width-12.,y+2.,width,rh-4.);
                if let Some(list)=s.params.lists.get(&key) && let Some(entry)=list.params.get(index){
                    let v=list.values.get(&entry.id).copied().unwrap_or(entry.default);
                    ui.c.fill_rrect(value,3.,t.sunken);
                    ui.c.text_center(os_ui::Font::new(11),value,t.text,&format!("{:.1}%",100.*v));
                    if !entry.read_only {
                        let hint = if crate::workspace_visibility::shown(crate::params::GENERIC_GESTURES_VISIBILITY) {
                            "Click to type • Drag to adjust • Alt-click to reset"
                        } else {
                            "Edit parameter value"
                        };
                        ui.hit(value, Action::GenericValue(key, index), hint);
                    }
                }
                (w-width-12.).max(0.)
            }else{w}
        }else if s.params.generic_editor.is_some_and(|key|row.key==parameter_node_key(key) || crate::params::node_key(s,key).as_ref()==Some(&row.key)) {
            let button=Rect::new(rect.right()-71.,y+2.,58.,rh-4.);
            ui.c.fill_rrect(button,3.,t.button_hi);
            let presets = language.text("Presets");
            let font = ui.c.fit_font(os_ui::Font::new(11), presets, button.w - 4.0);
            ui.c.text_center(font, button, t.text, presets);
            ui.hit(button, Action::GenericPresets(s.params.generic_editor.unwrap()), language.text("Plugin presets"));
            let key = s.params.generic_editor.unwrap();
            if crate::plugin_midi::ports(&s.project, key).is_some()
                && crate::workspace_visibility::shown(crate::plugin_midi::VISIBILITY) && w >= 134.0
            {
                let routing = Rect::new(button.x-58.,y+2.,54.,rh-4.);
                ui.c.fill_rrect(routing,3.,t.button_hi);
                let label = language.text("Routing");
                let font = ui.c.fit_font(os_ui::Font::new(11), label, routing.w - 4.0);
                ui.c.text_center(font, routing, t.text, label);
                ui.hit(routing, Action::GenericRouting(key), language.text("MIDI routing"));
                (w-132.).max(0.)
            } else { (w-72.).max(0.) }
        }else{w};
        let w=w.max(0.);
        let over = ui.c.text_width(f, caption) - w;
        // Hovered, a label that does not fit scrolls (§9) rather than being cut.
        if hov && over > 0.0 {
            let now = crate::anim::now();
            let since = s.browser_marquee.borrow().as_ref().filter(|m| m.key == row.key).map_or(now, |m| m.since);
            let off = marquee_offset(now.duration_since(since).as_secs_f32(), over);
            let lr = Rect::new(label_x, y, w, rh);
            ui.c.push_clip(lr);
            ui.c.text(f, lr.x - off, if s.fl_aero || s.studio {label_y}else{y}, c, caption);
            ui.c.pop_clip();
            marquee = Some(Marquee { key: row.key.clone(), since, rect: lr, over, off });
            continue;
        }
        let label = if row.path.is_some() { Cow::Owned(middle_cut(ui, f, caption, w)) } else { Cow::Borrowed(caption) };
        if glass_dock && row.open.is_some() {
            ui.c.text_clip(f,label_x,label_y+1.,w,os_ui::aero::WHITE.with_alpha(187),&label);
        }
        ui.c.text_clip(f, label_x, label_y, w, c, &label);
    }
    *s.browser_marquee.borrow_mut() = marquee;
    let empty = if !s.browser_search.is_empty() { if search_busy(s) { "Searching samples..." } else { "No matches" } } else if s.browser_tab == PARAMETERS_TAB { "Load a plugin to browse parameters" } else if s.browser_tab == 3 { "No favorites yet" } else if s.browser_tab>=100 {"Right-click an item to add it here"} else if library::library_tab(s.browser_tab) {"No items yet"} else { "No samples yet" };
    if rows.is_empty() {
        if s.browser_tab == 0 && s.browser_search.is_empty() {
            crate::starter_pack::paint_empty(ui, list);
        } else { ui.c.text(os_ui::Font::new(14).italic(), bx + 22.0, top + 6.0, t.text_faint, language.text(empty)); }
    } else if s.browser_tab == 0 { crate::starter_pack::paint_status(ui, list); }
    ui.c.pop_clip();
    if let Some((track, thumb)) = scrollbar_for(s,list.h,rows.len()) {
        ui.c.fill_rect(track, t.browser_list);
        let hover = ui.hit(track, Action::BrowserScroll, "Drag to scroll samples");
        ui.c.fill_rrect(thumb, 3., if hover { t.text_dim } else { t.splitter.shade(0.15) });
    }
    if crate::browser_preview::visible(s) {crate::browser_preview::paint(ui,s,Rect::new(bx,list.bottom(),bw,ih));}
    else if let Some(p) = &info {
        paint_info(ui, s, p, Rect::new(bx, list.bottom(), bw, ih));
    }
    }
    }
    if studio_head {
        if s.native_view == Some(crate::app::Win::Browser) { return; }
        let x = if super::browser_right(s) { r.x } else { bx + bw };
        ui.c.fill_cell(Rect::new(x, r.y, 1.0, r.h), t.window_border);
        ui.hit(Rect::new(x - 3.0, r.y, 7.0, r.h), Action::BrowserSplitter, "");
        return;
    }
    // Footer: the search field takes the width the splitter adds.
    let fy = r.bottom() - 27.0;
    if glass_dock {
        os_ui::aero::panel(ui.c,Rect::new(bx+5.,fy,(bw-9.).max(0.),25.),os_ui::aero::ICE.with_alpha(191),8.);
    } else { ui.c.fill_rect(Rect::new(bx, fy, bw, 27.0), t.browser_footer); }
    let studio = super::lemon(ui);
    let field = if studio && !search_on_top { Rect::new(bx + 6.0, fy + 3.0, bw - 13.0, 21.0) } else { Rect::new(bx + 13.0, fy + 4.0, bw - 38.0, 20.0) };
    if library {
        let footer = Rect::new(bx, fy, bw, 27.);
        let action_width = library::folder_button(ui, s, footer);
        ui.c.text_clip(os_ui::Font::new(13),bx+18.,fy+5.,(bw-26.-action_width).max(0.),t.text_dim,&library::title(s));
    } else {
    if !search_on_top {
        search_box(ui, s, field);
    } else {
        ui.c.fill_rrect(field, 3.0, t.sunken);
    }
    if !studio { icons::draw(ui.c, Icon::Folder, Rect::new(field.right() - 18.0, fy + 7.0, 14.0, 14.0), t.text_faint); }
    let glass = if studio && !search_on_top { Rect::new(field.x + 2.0, fy + 3.0, 21.0, 21.0) } else { Rect::new(bx + bw - 23.0, fy + 3.0, 21.0, 21.0) };
    let hov = ui.hit(glass, Action::BrowserSearch, "Search the browser (Enter = find next, Esc = clear)");
    if studio {
        icons::draw(ui.c, Icon::Search, Rect::new(glass.x + 3.5, fy + 7.0, 13.0, 13.0), if hov { t.text } else { t.text_dim });
    } else {
        icons::draw(ui.c, Icon::Search, Rect::new(glass.x + 2.0, fy + 5.0, 17.0, 17.0), if hov { t.browser_search.shade(0.2) } else { t.browser_search });
    }
    }
    if library {library::paint(ui,s);}
    if t.style.vintage_2005 {
        let frame = Rect::new(bx + 1., r.y+1., bw-2., r.h-2.);
        ui.c.stroke_rrect(frame,0.,1.,t.window_border);
        ui.c.stroke_rrect(frame.inset(1.),0.,1.,t.toolbar_edge);
        ui.c.stroke_rrect(frame.inset(3.),0.,1.,t.window_border);
    }
    if s.native_view == Some(crate::app::Win::Browser) { return; }
    let split_x = if super::browser_right(s) { r.x } else { bx + bw };
    // Splitter: drags the browser's width (§9).
    if glass_dock {
        // The Aero dock draws its own edge.
    } else if studio {
        ui.c.fill_rect(Rect::new(split_x, r.y, SPLITTER, r.h), t.splitter_dark);
    } else {
        ui.c.fill_rect(Rect::new(split_x, r.y, 6.0, r.h), t.splitter);
        ui.c.fill_rect(Rect::new(split_x + 6.0, r.y, 2.0, r.h), t.splitter_dark);
    }
    ui.hit(Rect::new(split_x, r.y, SPLITTER, r.h), Action::BrowserSplitter, "Browser: drag to resize, double-click for the default width");
}

/// The splitter's width right of the browser panel.
const SPLITTER: f32 = 8.0;

/// A long disk name shortened in the middle with ".." to fit `w` (FL screenshots, spec §6).
fn middle_cut(ui: &mut Ui, f: os_ui::Font, text: &str, w: f32) -> String {
    if ui.c.text_width(f, text) <= w {
        return text.to_string();
    }
    let ch: Vec<char> = text.chars().collect();
    for keep in (1..ch.len()).rev() {
        let head = keep.div_ceil(2);
        let s: String = ch[..head].iter().chain([&'.', &'.']).chain(&ch[ch.len() - (keep - head)..]).collect();
        if ui.c.text_width(f, &s) <= w {
            return s;
        }
    }
    String::new()
}

/// The primary library plus all user-added folders; shared by browsing and recursive search.
pub(crate) fn library_roots(s: &State) -> Vec<PathBuf> {
    let mut roots=vec![samples_root()];
    if let Some(folder) = crate::loop_starter::library_folder().filter(|p| p.is_dir() && !roots[0].eq(*p)) {
        roots.push(folder.to_path_buf());
    }
    for path in &s.browser_folders {if !roots.contains(path) {roots.push(path.clone());}}
    roots[1..].sort_by_key(|p|root_label(s,p).to_lowercase());
    roots
}

/// Libraries belong to the current profile. Personal locations are explicit preferences, never machine-wide guesses.
pub fn samples_root() -> PathBuf {
    crate::prefs::text("browser_samples_root").filter(|p| !p.trim().is_empty()).map(PathBuf::from)
        .unwrap_or_else(|| os_paths::user_dir().unwrap_or_else(|| PathBuf::from(".")).join("Samples"))
}

/// Where the options menu opens (just below the title bar's ▸, spec §4).
pub fn menu_at(s: &State) -> (f32, f32) {
    if s.fl_aero && library::enabled() {
        let title=aero::title(s);
        return (title.x,title.bottom());
    }
    (super::browser_content(s).x + 1.0, 105.0 + super::work_y(s) - super::WORK_Y)
}

/// The search field (spec §5): typed text, a caret while focused; click focuses.
fn search_box(ui: &mut Ui, s: &State, r: Rect) {
    let t = ui.t;
    let language = Language::current();
    let editing_extensions = s.browser_extension_edit.as_ref().map(|(target, _)| *target);
    let hint = if editing_extensions.is_some() {
        "Enter file extensions separated by commas (Enter to apply, Esc to cancel)"
    } else { "Search the browser (Enter = find next, Esc = clear)" };
    ui.hit(r, Action::BrowserSearch, hint);
    let modern = library::enabled();
    let studio = super::lemon(ui);
    if s.fl_aero {
        aero::search(ui,r,s.browser_search_focus);
    } else {
    let radius = if studio { r.h / 2.0 } else { 3.0 };
    ui.c.fill_rrect(r, radius, t.sunken);
    if s.browser_search_focus {
        ui.c.stroke_rrect(r, radius, 1.0, t.browser_search);
    }
    }
    // The Studio skin's magnifier sits inside the field; the library's has its own place.
    let r = if studio && !modern && !opt(s, OPT_TOP) { Rect::new(r.x + 18.0, r.y, r.w - 18.0, r.h) } else { r };
    search_field_in(ui, s, r, modern, hint);
}

/// The search field's text in `r`, for a head that draws the field itself.
fn search_field(ui: &mut Ui, s: &State, r: Rect) {
    let hint = if s.browser_extension_edit.is_some() {
        "Enter file extensions separated by commas (Enter to apply, Esc to cancel)"
    } else { "Search the browser (Enter = find next, Esc = clear)" };
    ui.hit(r, Action::BrowserSearch, hint);
    search_field_in(ui, s, Rect::new(r.x - 5.0, r.y + 2.0, r.w + 26.0, r.h - 4.0), false, hint);
}

fn search_field_in(ui: &mut Ui, s: &State, r: Rect, modern: bool, hint: &'static str) {
    let t = ui.t;
    let language = Language::current();
    let editing_extensions = s.browser_extension_edit.as_ref().map(|(target, _)| *target);
    let f = os_ui::Font::new(if s.graphite { 11 } else { 14 });
    let edit_tags=s.browser_tag_edit.is_some();
    let inset=if modern{24.}else{0.};
    let r=Rect::new(r.x+inset,r.y+if modern{4.}else{0.},r.w-inset,r.h-if modern{8.}else{0.});
    let collection=s.browser_library.edit.as_ref();
    let label_w=if collection.is_some(){40.}else if edit_tags || editing_extensions.is_some() {34.} else {0.};
    if let Some(target) = editing_extensions {
        let label = match target { file_filter::Extensions::Show => "Show", file_filter::Extensions::Hide => "Hide" };
        ui.c.text_clip(f, r.x + 5., r.y + 1., label_w, t.accent, language.text(label));
    }
    if collection.is_some(){ui.c.text_clip(f,r.x+5.,r.y+1.,label_w,t.accent,language.text("Name"));}
    if edit_tags { ui.c.text_clip(f,r.x+5.,r.y+1.,label_w,t.accent,"Tags:"); }
    if s.browser_tag_edit.is_some(){ui.c.stroke_rrect(r,3.,1.,t.accent);}
    let inner = Rect::new(r.x + 5.0 + label_w, r.y, (r.w - 26.0 - label_w).max(1.0), r.h);
    let placeholder = if editing_extensions.is_some() { "e.g. wav, flac" } else if s.browser_tab == crate::shared_themes::TAB { "Search themes or authors..." } else if s.browser_tab == 5 { "Search plugins..." } else if s.browser_tab == PARAMETERS_TAB {
        "Search parameters..."
    } else if modern { "Search..." } else { "Search samples..." };
    use crate::dialog::text;
    let field = s.browser_field();
    let origin = text::paint(ui, inner, field, s.browser_search_focus, f, t.glyph, t.accent.with_alpha(90), language.text(placeholder));
    text::carets(ui, r, field, f, origin, |i| Action::TextCaret(text::Target::Browser, i),
        hint);
}

/// Rect of the drag label at mouse position (x, y).
pub fn ghost_rect(x: f32, y: f32) -> Rect {
    Rect::new(x + 12.0, y + 6.0, 190.0, 22.0)
}

/// The label that follows the cursor during a browser drag (spec §3).
pub fn paint_ghost(ui: &mut Ui, s: &State) {
    let Some((label, x, y)) = &s.browser_drag else { return };
    let t = ui.t;
    let r = ghost_rect(*x, *y);
    let f = os_ui::Font::new(15);
    let w = (ui.c.text_width(f, label) + 14.0).min(r.w);
    let r = Rect::new(r.x, r.y, w, r.h);
    ui.c.fill_rrect(r, 3.0, t.browser_row_hi.shade(0.08));
    ui.c.stroke_rrect(r, 3.0, 1.0, t.browser_tab_outline);
    ui.c.text_clip(f, r.x + 7.0, r.y + 2.0, r.w - 10.0, t.glyph, label);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_search_updates_partial_hits_after_sort_typing_and_tag_edits() {
        let mut app = crate::app::App::new(None);
        let s = &mut app.state;
        let mut index = SearchIndex::default();
        let sample = |name: &str| Row {
            key: name.to_owned(), depth: 0, label: name.to_owned(), icon: Icon::FileAudio,
            cat: FILE, open: None, bright: false, item: Item::Sample(name.to_owned()), path: None,
        };
        let labels = |index: &mut SearchIndex, s: &State, query: &str| {
            index.matching(s, query).into_iter().map(|r| r.label).collect::<Vec<_>>()
        };
        index.data.lock().unwrap().rows.entries.push(sample("Kick B"));
        assert_eq!(labels(&mut index, s, "ki"), ["Kick B"]);
        index.data.lock().unwrap().rows.entries.push(sample("Kick A"));
        assert_eq!(labels(&mut index, s, "ki"), ["Kick B", "Kick A"]);
        {
            let mut data = index.data.lock().unwrap();
            data.rows.order = vec![1, 0];
            data.done = true;
        }
        assert_eq!(labels(&mut index, s, "ki"), ["Kick A", "Kick B"]);
        assert_eq!(labels(&mut index, s, "kick b"), ["Kick B"]);
        assert_eq!(labels(&mut index, s, "ki"), ["Kick A", "Kick B"]);
        assert!(labels(&mut index, s, "drum").is_empty());
        s.browser_tags.insert("Kick B".into(), vec!["Drum".into()]);
        index.clear_hits();
        assert_eq!(labels(&mut index, s, "drum"), ["Kick B"]);
    }

    #[test]
    fn search_index_publishes_all_rows_in_case_insensitive_order() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["Zulu.wav", "alpha.wav", "Beta.txt"] {
            std::fs::write(dir.path().join(name), []).unwrap();
        }
        let mut index = SearchIndex::default();
        ensure_index(&mut index, vec![dir.path().to_owned()]);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let data = index.data.lock().unwrap();
            if data.done {
                assert_eq!(data.samples, 2);
                assert_eq!(data.rows.order.len(), 4);
                let files: Vec<_> = data.rows.iter().filter(|r| r.open.is_none()).map(|r| r.label.as_str()).collect();
                assert_eq!(files, ["alpha", "Beta", "Zulu"]);
                break;
            }
            drop(data);
            assert!(std::time::Instant::now() < deadline, "index did not finish");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    #[test]
    fn sample_library_defaults_to_active_profile_and_keeps_explicit_choice() {
        crate::prefs::set_text("browser_samples_root", "");
        assert_eq!(samples_root(),os_paths::user_dir().unwrap().join("Samples"));
        crate::prefs::set_text("browser_samples_root", "D:/My Samples");
        assert_eq!(samples_root(),PathBuf::from("D:/My Samples"));
    }

    /// File dates read in the local time zone on every platform (spec §6): within a day of the UTC date.
    #[test]
    fn dates_are_local_and_twelve_hour() {
        let t = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000); // 2023-11-14 22:13:20 UTC
        let text = date_text(t);
        assert!(text.contains("/2023 ") && (text.starts_with("11/14/") || text.starts_with("11/15/")), "{text}");
        assert!(text.ends_with(" AM") || text.ends_with(" PM"), "{text}");
        assert_eq!(size_text(1536), "1.50 KB");
    }

    /// A long label's scroll (§9): still for a second, 30 px/s to its end, still, back to its start, and again.
    #[test]
    fn long_labels_scroll_to_the_end_and_back() {
        let over = 60.0;
        let at = |t: f32| marquee_offset(t, over);
        assert_eq!([at(0.5), at(2.0), at(3.5), at(5.0), at(6.0), at(8.0)], [0.0, 30.0, 60.0, 30.0, 0.0, 30.0]);
        assert_eq!(marquee_offset(3.0, 0.0), 0.0, "a label that fits stays");
    }
}

/// The Remote control section's name in the Current project tree (upstream's menu entry jumps to it).
pub const REMOTE_CONTROL: &str = "Remote control";

/// The tree key of the channel presets folder (`channel_states::root`), opened when a channel state is saved.
pub fn channel_presets_key() -> String {
    crate::channel_states::root().map_or_else(String::new, |d| disk_key(&d))
}
