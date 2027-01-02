// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The function search (AQUILA's design): Ctrl+Shift+F, or the toolbar's magnifier, opens the plugin palette's window
//! with the functions of every menu in it instead of the plugins. Words of a function's name find it, in the interface
//! language or in English, and Enter runs it on the selection. One that cannot run now is greyed, and says why when it
//! is picked.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use os_ui::Rect;

use crate::app::{Action, App, State, Win};
use crate::icons::Icon;
use crate::menu_layout::Menu;
use crate::playlist::{self, Cmd, Mark, PItem, PickKind, Popup};
use crate::plugin_palette::{self as pal, Row};
use crate::prefs::language::Language;
use crate::views::menus;

/// Workspace visibility: the toolbar's button (the shortcut stays).
pub const VISIBILITY: &str = "visible_function-search";
/// What the empty search field and the shortcut's row say, and the toolbar's button.
pub const LABEL: &str = "Search functions";
pub const HINT: &str = "Search functions (Ctrl+Shift+F)";
/// The setting that keeps the ids of the functions picked last, the latest first, and how many it keeps.
const RECENT: &str = "function_search_recent";
const KEEP: usize = 8;
/// The window: as wide as a long name needs, near the top of the workspace.
const W: f32 = 480.0;
const H: f32 = 440.0;
const MARGIN: f32 = 16.0;
/// What stands between an entry and the submenu it is in.
const IN: &str = " › ";

/// Where a function acts: its heading and its icon in the list, and the window it works in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Area {
    AudioClip,
    PatternClip,
    AutomationClip,
    CompoundClip,
    Track,
    Playlist,
    Piano,
    Channel,
    Rack,
    MixerTrack,
    Mixer,
    Plugin,
    Browser,
    Transport,
    /// A menu of the menu bar.
    Main(usize),
}

impl Area {
    pub fn label(self) -> &'static str {
        match self {
            Area::AudioClip => "Audio clip",
            Area::PatternClip => "Pattern clip",
            Area::AutomationClip => "Automation clip",
            Area::CompoundClip => "Compound clip",
            Area::Track => "Track",
            Area::Playlist => "Playlist",
            Area::Piano => "Piano Roll",
            Area::Channel => "Channel",
            Area::Rack => "Channel Rack",
            Area::MixerTrack => "Mixer track",
            Area::Mixer => "Mixer",
            Area::Plugin => "Plugin window",
            Area::Browser => "Browser",
            Area::Transport => "Transport",
            Area::Main(i) => menus::VINTAGE_TITLES[i],
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Area::AudioClip => Icon::Wave,
            Area::PatternClip => Icon::Note,
            Area::AutomationClip => Icon::Envelope,
            Area::CompoundClip | Area::Track | Area::Playlist => Icon::Playlist,
            Area::Piano => Icon::PianoRoll,
            Area::Channel | Area::Rack => Icon::ChannelRack,
            Area::MixerTrack | Area::Mixer => Icon::Mixer,
            Area::Plugin => Icon::Plug,
            Area::Browser => Icon::Browser,
            Area::Transport => Icon::Play,
            Area::Main(i) => {
                [Icon::FileProject, Icon::Undo, Icon::Plus, Icon::Note, Icon::Restore, Icon::Gear, Icon::Wrench, Icon::Help][i]
            }
        }
    }

    fn is_clip(self) -> bool {
        matches!(self, Area::AudioClip | Area::PatternClip | Area::AutomationClip | Area::CompoundClip)
    }

    /// The window its functions act in, brought to the front for them.
    fn window(self) -> Option<Win> {
        match self {
            Area::AudioClip | Area::PatternClip | Area::AutomationClip | Area::CompoundClip | Area::Track | Area::Playlist => Some(Win::Playlist),
            Area::Piano => Some(Win::PianoRoll),
            Area::Channel | Area::Rack => Some(Win::ChannelRack),
            Area::MixerTrack | Area::Mixer => Some(Win::Mixer),
            Area::Browser => Some(Win::Browser),
            Area::Plugin | Area::Transport | Area::Main(_) => None,
        }
    }

    /// Whether a name always says where it is: these menus' entries are named for the menu they are in ("Add › Layer").
    fn named(self) -> bool {
        matches!(self, Area::Plugin | Area::Browser | Area::Main(menus::ADD_MENU | menus::PATTERNS))
    }
}

/// A function the search finds.
#[derive(Debug, Clone)]
pub struct Function {
    /// What it is known by in every language and project: its menu, the submenus and its label in English.
    pub id: String,
    pub area: Area,
    /// Its name under its heading, and where no heading says what it acts on.
    pub label: String,
    pub full: String,
    /// Where the menus keep it.
    pub path: String,
    pub key: &'static str,
    pub mark: Mark,
    pub cmd: Cmd,
    /// Why it cannot run now (a greyed row).
    pub why: Option<&'static str>,
    /// One value of a choice ("Snap › Bar"): only a search lists it.
    pub value: bool,
    /// Its place among the functions picked last.
    pub recent: Option<usize>,
    /// What a search compares, in the interface language and in English.
    texts: [Text; 2],
}

/// A function's texts in one language, folded.
#[derive(Debug, Clone)]
struct Text {
    /// Its own label, the name the list shows, and everything else known about it.
    own: String,
    name: String,
    other: String,
}

/// The functions the search lists. Two lists are the same when they are one: they are only ever made anew.
#[derive(Debug, Clone)]
pub struct Functions(Rc<Vec<Function>>);

impl PartialEq for Functions {
    fn eq(&self, o: &Self) -> bool {
        Rc::ptr_eq(&self.0, &o.0)
    }
}

impl std::ops::Deref for Functions {
    type Target = [Function];
    fn deref(&self) -> &[Function] {
        &self.0
    }
}

/// `text` as a search compares it: lower case, without accents, a space for all that is neither a letter nor a digit nor
/// the sign of a number.
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().flat_map(char::to_lowercase).peekable();
    while let Some(c) = chars.next() {
        let signed = matches!(c, '+' | '-') && chars.peek().is_some_and(char::is_ascii_digit) && (out.is_empty() || out.ends_with(' '));
        let plain = match c {
            'à'..='å' | 'ā' | 'ă' | 'ą' => "a",
            'æ' => "ae",
            'ç' | 'ć' | 'č' => "c",
            'ď' | 'đ' => "d",
            'è'..='ë' | 'ē' | 'ė' | 'ę' | 'ě' => "e",
            'ğ' => "g",
            'ì'..='ï' | 'ī' | 'į' | 'ı' => "i",
            'ł' => "l",
            'ñ' | 'ń' | 'ň' => "n",
            'ò'..='ö' | 'ø' | 'ō' | 'ő' => "o",
            'œ' => "oe",
            'ř' => "r",
            'ß' => "ss",
            'ś' | 'ş' | 'š' | 'ș' => "s",
            'ť' | 'ţ' | 'ț' => "t",
            'ù'..='ü' | 'ū' | 'ů' | 'ű' => "u",
            'ý' | 'ÿ' => "y",
            'ź' | 'ż' | 'ž' => "z",
            // An accent typed on its own, after its letter.
            '\u{300}'..='\u{36f}' => "",
            c if c.is_alphanumeric() || c == '#' || signed => {
                out.push(c);
                continue;
            }
            _ => {
                if !out.is_empty() && !out.ends_with(' ') {
                    out.push(' ');
                }
                continue;
            }
        };
        out.push_str(plain);
    }
    out.truncate(out.trim_end().len());
    out
}

/// A label as the list shows it and in English.
#[derive(Debug, Clone)]
struct Label {
    shown: String,
    english: String,
    /// Not one of the program's own names: a vendor, a plugin group.
    given: bool,
}

impl Label {
    /// A menu's label: the program's own is translated, a name the user gave stays as it is.
    fn of(label: &Cow<'static, str>, language: Language) -> Label {
        let shown = match label {
            Cow::Borrowed(text) => language.text(text),
            Cow::Owned(text) => text,
        };
        Label { shown: shown.into(), english: label.to_string(), given: matches!(label, Cow::Owned(_)) }
    }

    fn text(text: &'static str, language: Language) -> Label {
        Label { shown: language.text(text).into(), english: text.into(), given: false }
    }

    /// As the submenu of something: without the dots of a label that opens a box.
    fn bare(&self) -> Label {
        let bare = |t: &str| t.trim_end_matches(['.', '…', ' ']).to_string();
        Label { shown: bare(&self.shown), english: bare(&self.english), given: self.given }
    }

    fn join<'a>(steps: impl IntoIterator<Item = &'a Label>) -> Label {
        let mut all = Label { shown: String::new(), english: String::new(), given: false };
        for step in steps {
            for (text, step) in [(&mut all.shown, &step.shown), (&mut all.english, &step.english)] {
                if !text.is_empty() {
                    text.push_str(IN);
                }
                text.push_str(step);
            }
        }
        all
    }
}

/// Submenus that only sort a menu: the entries in them are named without them.
const SORTING: &[&str] = &[
    // The clip, track and playlist menus.
    "Time / stretching",
    "Tempo / stretching",
    "Fit to bars",
    "Audio processing",
    "Select & organize",
    "Bounce audio",
    "Edit",
    "Select",
    "Group",
    "Clip options",
    "Audio clip options",
    "View",
    "Zoom",
    "Tools",
    "Track cleanup",
    // The piano roll, the channel rack, the mixer and the browser.
    "File",
    "Helpers",
    "Edit channels",
    "Organize",
    "Mixer routing",
    "Audio tools",
    "Selected channels",
    "Options",
    "Pattern editing",
    "Consolidate / Bounce to Audio",
    "Channel routing",
    "Attached inspector layout",
    "Content",
    "Audio preview",
    "Appearance",
    "Search",
    "Navigation",
    // The menu bar.
    "Save",
    "Import / export",
    "Project maintenance",
    "Find empty pattern",
    "Render",
    "Window layout",
    "Background",
    "Settings",
    "Project",
    "MIDI",
    "Recording / transport",
    "Recording",
    "Audio clips",
    "Project cleanup",
    "Plugin windows",
];

/// Lists that sort one submenu's entries, which are named for that submenu ("Stamp › Major Seventh"). So are the lists
/// of a vendor's or a group's plugins.
const LISTS: &[&str] = &["Triads / suspended", "Sixths", "Sevenths", "Ninths", "Elevenths / thirteenths", "Presets", "All effects"];

/// Submenus and choices that say nothing without what they are in ("Performance settings › Motion › Random").
const NESTED: &[&str] = &[
    "Add one every",
    "Root note",
    "Press",
    "Motion",
    "Trigger sync",
    "Position sync",
    "Zone",
    "Member channels",
    "Pitch bend range",
    "Pitch sensitivity",
    "Pressure response",
    "Slide response",
    "Control size",
    "EQ",
    "Insert Effects",
    "Sends",
    "Keep the last",
];

/// Submenus that list the values of one setting. While browsing they are one function that opens the list, as are the
/// submenus of nothing but a choice's dots; a search finds the values too.
const VALUES: &[&str] = &[
    "Color",
    "Change color...",
    "Change icon...",
    "This track height",
    "Set background color...",
    "Add key marker",
    "Stamp",
    "Note length",
    "Draw mode",
    "Channel width",
    "All effects",
    "Audio track",
    "Instrument track",
];

/// Whether submenu `label` lists the values of one setting; some names tell the value there is now.
fn is_values(label: &str) -> bool {
    VALUES.contains(&label) || label.starts_with("Input level ")
}

/// Whether submenu `label` only sorts its menu. A channel's Color holds functions; the mixer's Select needs its name.
fn sorts(area: Area, label: &str) -> bool {
    match label {
        "Color" => area == Area::Channel,
        "Select" if area == Area::MixerTrack => false,
        _ => SORTING.contains(&label),
    }
}

/// The heading over a menu-bar entry that says nothing without it.
fn heading(area: Area, label: &str) -> Option<&'static str> {
    match (area, label) {
        (Area::Main(menus::TOOLS_MENU), menus::CLEAR_LOG_LABEL) => Some("MIDI capture"),
        (Area::Main(menus::TOOLS_MENU), menus::LOGGER_ON_LABEL | menus::LOGGER_SETTINGS_LABEL) => Some(menus::LOGGER_HEAD),
        _ => None,
    }
}

/// A menu's entries, where they act and why none of them can run now.
struct Source {
    at: Place,
    items: Vec<PItem>,
    /// The entries its menu has at other times, listed greyed with it.
    rest: bool,
}

#[derive(Clone, Copy)]
struct Place {
    area: Area,
    menu: &'static str,
    why: Option<&'static str>,
}

/// A function before its name is settled: its labels from its menu down to its own, and which of them its name has.
struct Draft {
    f: Function,
    steps: Vec<Label>,
    named: Vec<bool>,
    /// The other functions of this name act elsewhere.
    twin: bool,
}

impl Draft {
    fn new(f: Function, steps: Vec<Label>) -> Draft {
        let mut named = vec![false; steps.len()];
        // Whether what the name has so far says nothing on its own.
        let mut open = false;
        for (i, step) in steps.iter().enumerate().rev() {
            let label = step.english.as_str();
            if i + 1 == steps.len() {
                named[i] = true;
            } else if step.given || LISTS.contains(&label) {
                open = true;
            } else if !sorts(f.area, label) {
                named[i] = true;
                open = NESTED.contains(&label);
                if !open {
                    break;
                }
            } else if !open {
                break;
            }
        }
        Draft { f, steps, named, twin: false }
    }

    fn name(&self) -> Label {
        Label::join(self.steps.iter().zip(&self.named).filter(|(_, named)| **named).map(|(step, _)| step))
    }

    /// Takes the nearest submenu that its name leaves out into it.
    fn widen(&mut self) -> bool {
        let left = self.named.iter().rposition(|named| !named);
        if let Some(i) = left {
            self.named[i] = true;
        }
        left.is_some()
    }
}

struct Builder<'a> {
    app: &'a App,
    language: Language,
    drafts: Vec<Draft>,
    /// The drafts by their English label, to find one that is in two menus.
    seen: HashMap<String, Vec<usize>>,
    ids: HashSet<String>,
}

impl Builder<'_> {
    /// `off`: they are in a greyed submenu. `values`: they are a setting's values.
    fn walk(&mut self, at: Place, items: &[PItem], steps: &mut Vec<Label>, off: bool, values: bool) {
        let s = &self.app.state;
        // The heading over the entries, which names the choice their dots are for.
        let mut head: Option<Label> = None;
        for item in items {
            if item.head {
                head = Some(Label::of(&item.label, self.language));
                continue;
            }
            if item.sep {
                head = None;
            }
            if item.sep || item.col || matches!(item.cmd, Cmd::NotYet(_)) || hidden(s, at.area, item) {
                continue;
            }
            // EDIT has the project's undo and redo.
            if at.area != Area::Main(menus::EDIT_MENU) && matches!(item.label.as_ref(), "Undo" | "Redo") {
                continue;
            }
            let off = off || !item.enabled;
            let sorted = steps.iter().all(|l| sorts(at.area, &l.english));
            let over = heading(at.area, &item.label).filter(|_| sorted).map(|h| Label::text(h, self.language));
            let over = over.or_else(|| head.clone().filter(|_| matches!(item.mark, Mark::Radio(_))));
            let under = over.is_some();
            steps.extend(over);
            let list = || Cmd::PopupBack(Box::new(Popup { x: 0.0, y: 0.0, items: item.children.clone(), sub: None, scroll: [0; 2], cascade: Vec::new() }));
            if crate::menu_layout::opaque(item) && item.label != "Toolbars" {
                // A list of the project's own things is one function: it opens where the search was.
                if !item.children.is_empty() {
                    self.add(at, item, list(), steps, off, values);
                }
            } else {
                if item.cmd != Cmd::Nothing {
                    self.add(at, item, item.cmd.clone(), steps, off, values);
                }
                if !item.children.is_empty() {
                    let from = self.drafts.len();
                    steps.push(Label::of(&item.label, self.language));
                    self.walk(at, &item.children, steps, off, values || is_values(&item.label) && !sorts(at.area, &item.label));
                    steps.pop();
                    let choice = self.drafts.len() > from && self.drafts[from..].iter().all(|d| d.f.value);
                    if choice && !values && item.cmd == Cmd::Nothing {
                        self.add(at, item, list(), steps, off, false);
                    }
                }
            }
            if under {
                steps.pop();
            }
        }
    }

    fn add(&mut self, at: Place, item: &PItem, cmd: Cmd, above: &[Label], off: bool, value: bool) {
        let own = Label::of(&item.label, self.language);
        let twins = self.seen.entry(own.english.clone()).or_default();
        if twins.iter().any(|&i| same(&self.drafts[i].f.cmd, &cmd)) {
            return;
        }
        let steps: Vec<Label> = above.iter().map(Label::bare).chain([own]).collect();
        let id = format!("{}{IN}{}", at.menu, Label::join(&steps).english);
        if !self.ids.insert(id.clone()) {
            return;
        }
        twins.push(self.drafts.len());
        let f = Function {
            id,
            area: at.area,
            label: String::new(),
            full: String::new(),
            path: String::new(),
            key: item.key,
            mark: item.mark,
            why: at.why.filter(|why| *why != UNAVAILABLE).or_else(|| refusal(self.app, &cmd)).or_else(|| (off || at.why.is_some()).then(|| needs(self.app, &cmd))),
            cmd,
            value: value || matches!(item.mark, Mark::Radio(_)),
            recent: None,
            texts: std::array::from_fn(|_| Text { own: String::new(), name: String::new(), other: String::new() }),
        };
        self.drafts.push(Draft::new(f, steps));
    }

    /// The names: where two are the same, the submenu they are in tells them apart, else what they act on.
    fn finish(mut self) -> Vec<Function> {
        for _ in 0..4 {
            let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
            for (i, d) in self.drafts.iter().enumerate() {
                by_name.entry(fold(&d.name().shown)).or_default().push(i);
            }
            let mut changed = false;
            for same in by_name.values().filter(|v| v.len() > 1) {
                for &i in same {
                    let here = same.iter().filter(|&&k| self.drafts[k].f.area == self.drafts[i].f.area).count();
                    let d = &mut self.drafts[i];
                    changed |= here > 1 && d.widen();
                    d.twin |= here < same.len();
                }
            }
            if !changed {
                break;
            }
        }
        let recent = recent();
        let language = self.language;
        self.drafts
            .into_iter()
            .map(|d| {
                let name = d.name();
                let area = Label::text(d.f.area.label(), language);
                let path = Label::join(std::iter::once(&area).chain(&d.steps));
                let full = if d.twin || d.f.area.named() { Label::join([&area, &name]) } else { name.clone() };
                let own = d.steps.last().unwrap_or(&name);
                let mut f = d.f;
                f.recent = recent.iter().position(|id| *id == f.id);
                // The menu's own name says the same in other words ("Playlist · Audio clip").
                let texts = |own: &str, name: &str, path: &str| Text { own: fold(own), name: fold(name), other: fold(&format!("{path} {}", f.id)) };
                f.texts = [texts(&own.shown, &full.shown, &path.shown), texts(&own.english, &full.english, &path.english)];
                f.label = name.shown;
                f.full = full.shown;
                f.path = path.shown;
                f
            })
            .collect()
    }
}

/// Entries the menus leave out as the program is set up now, or that name something of this project or profile only.
fn hidden(s: &State, area: Area, item: &PItem) -> bool {
    match (&item.cmd, area) {
        (Cmd::MainMenu(menu, i), _) => menus::item_at(*menu, *i).is_none_or(|it| !menus::in_menu(s, *menu, it)),
        (Cmd::WorkspaceLayout(crate::workspace_layout::Command::Load(_)), _) => true,
        // VIEW has it on its own too.
        (Cmd::Arrange(crate::arrange::Layout::Into), _) => true,
        (_, Area::Main(menus::VIEW)) if item.label == "Arrange windows" => !crate::workspace_visibility::shown(crate::workspace_layout::VISIBILITY),
        (Cmd::Visual(crate::visual_scenes::Command::Open), _) => !crate::visual_scenes::available(),
        // The track menu has it twice, as "Insert Multiple Tracks" too.
        (Cmd::Mixer(crate::mixer::MCmd::InsertMultiple(_)), _) => item.label == "Insert multiple...",
        // The second "Note grid highlights" of the piano roll's Helpers: nothing reads what it sets.
        (Cmd::Piano(crate::piano_tools::NCmd::View("piano_grid_highlights")), _) => true,
        _ => false,
    }
}

/// Whether two entries do the same: the menu bar has some of its commands twice.
fn same(a: &Cmd, b: &Cmd) -> bool {
    if a == b {
        return true;
    }
    let (Cmd::MainMenu(m, i), Cmd::MainMenu(n, k)) = (a, b) else { return false };
    let (Some(x), Some(y)) = (menus::item_at(*m, *i), menus::item_at(*n, *k)) else { return false };
    x.cmd == y.cmd && x.cmd != menus::MenuCmd::None
}

const UNAVAILABLE: &str = "Not available now";
const NO_AUDIO_CLIP: &str = "Select an audio clip";
const NO_AUDIO_CLIPS: &str = "Select two audio clips";
const NO_PATTERN_CLIP: &str = "Select a pattern clip";
const NO_AUTOMATION_CLIP: &str = "Select an automation clip";
const NO_TAKE: &str = "Select a clip in take lanes";
const NO_CLIP: &str = "Select a clip";
const NO_CHANNEL: &str = "Add a channel";
const NO_CHANNEL_PICKED: &str = "Select a channel";
const NO_SAMPLE: &str = "Load a sample in the channel";
const NO_PLUGIN: &str = "Open a plugin window";
const NO_COPY: &str = "Nothing copied yet";
const NO_RANGE: &str = "Select a time range";
const NO_MARKER: &str = "No time markers";
const NO_REGIONS: &str = "The sample has no regions";
const NO_STRETCH: &str = "The clip is not stretched";
const NO_PITCH: &str = "The clip's pitch is not changed";
const NO_NOTES: &str = "The channel has no notes in this pattern";
const NO_FOLDER: &str = "Select a folder track";
const NO_FROZEN: &str = "Select a frozen track";
const NO_GROUPS: &str = "No grouped tracks";
const NO_GROUP: &str = "The track is not in a group";
const NO_TRACK_CLIPS: &str = "The track has no clips";
const NO_TRACK: &str = "Select a track";
const NO_TRACK_PATTERNS: &str = "Put two pattern clips on the track";
const NO_TRACKS: &str = "Select more than one mixer track";
const NO_CHANNELS: &str = "Select more than one channel";
const ONE_CHANNEL: &str = "Only one channel plays in the pattern";
const FIRST_TRACK: &str = "No track above";
const LAST_TRACK: &str = "No track below";
const NO_UNDO: &str = "Nothing to undo";
const NO_REDO: &str = "Nothing to redo";
const STEMS_RUNNING: &str = "Stems are being separated";
/// All of them.
#[cfg(test)]
const REASONS: [&str; 33] = [
    UNAVAILABLE, NO_AUDIO_CLIP, NO_AUDIO_CLIPS, NO_PATTERN_CLIP, NO_AUTOMATION_CLIP, NO_TAKE, NO_CLIP, NO_CHANNEL, NO_CHANNEL_PICKED, NO_SAMPLE,
    NO_PLUGIN, NO_COPY, NO_RANGE, NO_MARKER, NO_REGIONS, NO_STRETCH, NO_PITCH, NO_NOTES, NO_FOLDER, NO_FROZEN, NO_GROUPS, NO_GROUP, NO_TRACK_CLIPS, NO_TRACK, NO_TRACK_PATTERNS,
    NO_TRACKS, NO_CHANNELS, ONE_CHANNEL, FIRST_TRACK, LAST_TRACK, NO_UNDO, NO_REDO, STEMS_RUNNING,
];

/// Why a command its menu offers would do nothing now: the menus leave these to be found out.
fn refusal(app: &App, cmd: &Cmd) -> Option<&'static str> {
    use crate::mixer::MCmd;
    use crate::patterns::Cmd as PatCmd;
    use crate::piano_tools::NCmd;
    use crate::rack::RCmd;
    let s = &app.state;
    let pl = &s.playlist;
    let clips = playlist::clips(s);
    let picked = !pl.sel.is_empty();
    let plays = |channel: u16| crate::piano::notes(s).iter().any(|n| n.channel == channel);
    let silent = |row: usize| !s.project.channels.get(row).is_some_and(|c| plays(c.index));
    let attached = crate::attached_mixer::active(s);
    let no_track = |t: u16, delta: i32| if attached { crate::attached_mixer::adjacent_lane(s, t, delta).is_none() } else { !(0..i32::from(playlist::TRACKS)).contains(&(i32::from(t) + delta)) };
    let why = |refused: bool, why| refused.then_some(why);
    match cmd {
        Cmd::SeparateStems(_) => why(app.stem_job.is_some(), STEMS_RUNNING),
        Cmd::VocalAlign(i) => why(!crate::vocal_align::available(s, *i), NO_AUDIO_CLIPS),
        Cmd::Cut | Cmd::Copy | Cmd::Duplicate | Cmd::Delete => why(!picked, NO_CLIP),
        Cmd::Paste => why(pl.clipboard.is_empty() && !attached, NO_COPY),
        Cmd::PitchSelected(_) | Cmd::PitchSelectedCents(_) | Cmd::ReverseSelected => why(crate::clip_props::selected_audio(s).is_empty(), NO_AUDIO_CLIP),
        Cmd::ResetPatternStretch(i) => why(playlist::clips(s).get(*i).is_some_and(|c| c.pattern_rate() == 1.0), NO_STRETCH),
        Cmd::AddTwoMarkers => why(s.project.playlist_loop.is_none(), NO_RANGE),
        Cmd::DeleteMarkers | Cmd::ToMarkerLoop => why(s.project.arrangement().is_none_or(|a| a.markers.is_empty()), NO_MARKER),
        Cmd::TrackUp(t) => why(no_track(*t, -1), FIRST_TRACK),
        Cmd::TrackGroup(t) => why(*t == 0, FIRST_TRACK),
        Cmd::TrackDown(t) => why(no_track(*t, 1), LAST_TRACK),
        Cmd::TrackMuteClips(t, _) => why(!clips.iter().any(|c| c.track == *t), NO_TRACK_CLIPS),
        Cmd::MergeTrack(t) => why(clips.iter().filter(|c| c.track == *t && matches!(c.source, os_model::ClipSource::Pattern(_))).count() < 2, NO_TRACK_PATTERNS),
        Cmd::GroupCollapse(t) => why(playlist::group_track(s, *t).is_none() && !playlist::is_group_track(s, *t), NO_GROUP),
        Cmd::CollapseAll(_) => why(!(0..playlist::TRACKS).any(|t| playlist::is_group_track(s, t)), NO_GROUPS),
        // The piano roll's own keys: all but its undo and redo change or pick notes.
        Cmd::Piano(NCmd::MenuKey("z", ..)) => None,
        Cmd::Piano(NCmd::MenuKey("v", ..)) => why(s.piano.clipboard.is_empty(), NO_COPY),
        Cmd::Piano(
            NCmd::MenuKey(..)
            | NCmd::Quantize { .. }
            | NCmd::Legato
            | NCmd::QuickChop
            | NCmd::Mute(_)
            | NCmd::Glue
            | NCmd::DiscardLengths
            | NCmd::Duplicate
            | NCmd::Group
            | NCmd::Ungroup
            | NCmd::Transfer(..),
        ) => why(silent(s.selected_channel), NO_NOTES),
        Cmd::Rack(RCmd::Cut(r) | RCmd::Copy(r) | RCmd::Rotate(r, _)) => why(silent(*r), NO_NOTES),
        Cmd::Rack(RCmd::ColorGradient) => why(s.rack.sel.len() < 2, NO_CHANNELS),
        Cmd::Rack(RCmd::ColorRandom) => why(s.rack.sel.is_empty(), NO_CHANNEL_PICKED),
        Cmd::Mixer(MCmd::MoveLeft(n)) => why(*n < 2, UNAVAILABLE),
        Cmd::Mixer(MCmd::MoveRight(n)) => why(*n == 0 || *n >= crate::mixer::inserts(s), UNAVAILABLE),
        Cmd::Rack(RCmd::MoveSel(d)) => {
            let end = if *d < 0 { 0 } else { s.project.channels.len().saturating_sub(1) };
            why(s.rack.sel.contains(&end), UNAVAILABLE)
        }
        Cmd::Pattern(PatCmd::MoveUp) => why(s.pattern < 2, UNAVAILABLE),
        Cmd::Pattern(PatCmd::SplitByChannel) => why(s.project.channels.iter().filter(|c| plays(c.index)).take(2).count() < 2, ONE_CHANNEL),
        _ => match menu_cmd(cmd)? {
            menus::MenuCmd::Pattern(c) => refusal(app, &Cmd::Pattern(c)),
            _ => None,
        },
    }
}

/// What a menu-bar entry does.
fn menu_cmd(cmd: &Cmd) -> Option<menus::MenuCmd> {
    if let Cmd::MainMenu(menu, i) = cmd { menus::item_at(*menu, *i).map(|item| item.cmd) } else { None }
}

/// What a command that its menu greys, or offers at other times, is waiting for.
fn needs(app: &App, cmd: &Cmd) -> &'static str {
    use crate::mixer::MCmd;
    use crate::rack::RCmd;
    use menus::MenuCmd;
    match cmd {
        Cmd::CompUse(_, true) => NO_RANGE,
        Cmd::CompUse(..) => NO_TAKE,
        Cmd::Chop(..) => NO_REGIONS,
        Cmd::ClipResetPitch(_) => NO_PITCH,
        Cmd::DissolveFolder(_) => NO_FOLDER,
        Cmd::UnfreezeTrack(_) => NO_FROZEN,
        Cmd::Rack(RCmd::FitSample(..) | RCmd::WavePreview(_)) => NO_SAMPLE,
        Cmd::Rack(RCmd::Paste(_)) => NO_COPY,
        Cmd::Rack(_) if app.state.rack.sel.is_empty() => NO_CHANNEL_PICKED,
        Cmd::Mixer(MCmd::Route { .. }) => NO_TRACKS,
        Cmd::Mixer(MCmd::SelectGroup(_) | MCmd::AutoColorGroup(_)) => NO_GROUP,
        Cmd::WorkspaceLayout(crate::workspace_layout::Command::Previous) => NO_UNDO,
        _ => match menu_cmd(cmd) {
            Some(MenuCmd::Undo) => NO_UNDO,
            Some(MenuCmd::Redo) => NO_REDO,
            Some(MenuCmd::SaveMidiClip | MenuCmd::SaveAudioClip) => NO_COPY,
            _ => UNAVAILABLE,
        },
    }
}

/// The first selected clip of a kind that is not hidden inside a closed compound block.
fn selected_clip(s: &State, kind: PickKind) -> Option<usize> {
    let clips = playlist::clips(s);
    s.playlist.sel.iter().copied().find(|&i| clips.get(i).is_some_and(|c| !playlist::compound::is_collapsed(s, c) && playlist::source_kind(s, c.source) == kind))
}

/// The window in front of the others, the search itself left out.
fn front(s: &State) -> Option<Win> {
    s.z.iter().rev().copied().find(|&w| w != Win::PluginPalette)
}

/// Every menu's entries for what is selected now, what is closest at hand first: the window in front, the selected
/// clip, everything else, and last what nothing is selected for.
fn sources(app: &mut App) -> Vec<Source> {
    let mut v = Vec::new();
    let s = &app.state;
    let mut add = |area, menu, why, items| v.push(Source { at: Place { area, menu, why }, items, rest: false });
    let mut rest = Vec::new();
    for (kind, menu, area, none) in [
        (PickKind::Audio, Menu::AudioClip, Area::AudioClip, NO_AUDIO_CLIP),
        (PickKind::Pattern, Menu::PatternClip, Area::PatternClip, NO_PATTERN_CLIP),
        (PickKind::Automation, Menu::AutomationClip, Area::AutomationClip, NO_AUTOMATION_CLIP),
    ] {
        let clip = selected_clip(s, kind);
        let mut all = menu.catalog(s);
        if kind == PickKind::Audio {
            let i = clip.unwrap_or(0);
            all.extend([PItem::new("Reverse", Cmd::ClipReverse(i)).key("9"), PItem::new("Reset pitch", Cmd::ClipResetPitch(i))]);
            all.extend(crate::clip_chop::menu_items(&s.session, i));
            all.push(crate::auto_targets::automate_item(i));
            if crate::workspace_visibility::shown(tesla::repair::VISIBILITY) {
                all.extend(crate::clip_cleanup::TOOLS.map(|(label, tool)| PItem::new(label, Cmd::TeslaTool(i, tool))));
            }
        }
        let Some(clip) = clip else {
            add(area, menu.label(), Some(none), all);
            continue;
        };
        let mut items = playlist::default_clip_menu(s, clip).1;
        // The tools in Tesla's window are in no menu.
        items.extend(all.extract_if(.., |item| matches!(item.cmd, Cmd::TeslaTool(..))));
        add(area, menu.label(), None, items);
        rest.push((area, menu.label(), all));
    }
    if let Some(i) = s.playlist.sel.iter().copied().find(|&i| playlist::clips(s).get(i).is_some_and(|c| playlist::compound::is_collapsed(s, c)))
        && let Some(menu) = playlist::compound::block_menu(s, i, 0.0, 0.0)
    {
        add(Area::CompoundClip, "Compound clip", None, menu.items);
    }
    // Prefer an explicit header choice, then the Studio highlight, then the first selected clip's track.
    let track = if !s.playlist.header_selection.is_empty() || s.studio {
        Some(s.playlist.track)
    } else {
        s.playlist.sel.iter().find_map(|&i| playlist::clips(s).get(i).map(|c| c.track))
    };
    let t = track.unwrap_or(s.playlist.track);
    add(Area::Track, "Playlist · Track", track.is_none().then_some(NO_TRACK), playlist::default_track_menu(s, t, 0.0, 0.0).items);
    rest.push((Area::Track, "Playlist · Track", vec![PItem::new("Dissolve folder (keep tracks)", Cmd::DissolveFolder(t)), PItem::new("Unfreeze track (resume editing)", Cmd::UnfreezeTrack(t))]));
    let channel = s.project.channels.get(s.selected_channel).is_some();
    for menu in Menu::menus() {
        let area = match menu {
            // Taken already, but for the simple menu of effects, which names plugins.
            Menu::AudioClip | Menu::PatternClip | Menu::AutomationClip | Menu::MixerSlot | Menu::PlaylistTrack | Menu::SimpleEffects => continue,
            Menu::Playlist => Area::Playlist,
            Menu::Piano | Menu::PianoTools | Menu::PianoSelection => Area::Piano,
            Menu::Rack => Area::Rack,
            Menu::RackChannel => Area::Channel,
            Menu::Mixer => Area::Mixer,
            Menu::MixerTrack => Area::MixerTrack,
            Menu::Browser => Area::Browser,
            Menu::Main(i) => Area::Main(i),
        };
        let mut items = menu.catalog(s);
        if menu == Menu::RackChannel && channel {
            rest.push((area, menu.label(), std::mem::replace(&mut items, crate::rack::default_channel_menu(s, s.selected_channel, 0.0, 0.0, false).items)));
        }
        if menu == Menu::Playlist {
            items.push(PItem::sub("Arrangements", playlist::arrangement_menu(s, 0.0, 0.0).items));
        }
        add(area, menu.label(), (menu == Menu::RackChannel && !channel).then_some(NO_CHANNEL), items);
    }
    add(Area::Transport, "Transport", None, transport(app));
    let plugin = plugin_source(app);
    if plugin.at.why.is_none() {
        rest.push((plugin.at.area, plugin.at.menu, Menu::MixerSlot.catalog(&app.state)));
    }
    v.push(plugin);
    v.extend(rest.into_iter().map(|(area, menu, items)| Source { at: Place { area, menu, why: Some(UNAVAILABLE) }, items, rest: true }));
    let front = front(&app.state);
    // A mixer track's and a channel's own functions stand before those of the window they are in, which lists some again.
    v.sort_by_key(|x| {
        let Place { area, why, .. } = x.at;
        let at_hand = match front {
            Some(Win::Hosted(_)) => area == Area::Plugin,
            w => w.is_some() && area.window() == w,
        };
        let class = if why.is_some() && !x.rest { 3 } else if at_hand { 0 } else if area.is_clip() { 1 } else { 2 };
        (class, matches!(area, Area::Rack | Area::Mixer))
    });
    v
}

/// The transport's functions, which are only buttons and keys.
fn transport(app: &App) -> Vec<PItem> {
    use crate::tempo_menu::TCmd;
    let press = |label: &'static str, action| PItem::new(label, Cmd::Press(Box::new(action)));
    let song = app.state.song_mode;
    vec![
        press("Play / stop", if app.transport.playing() { Action::Stop } else { Action::Play }).key("Space"),
        press("Play / pause", Action::Play).key("Ctrl+Space"),
        press("Record", Action::Record).key("R"),
        press("Pattern mode", Action::PatSong(false)).key("L").mark(Mark::Check(!song)),
        press("Song mode", Action::PatSong(true)).key("L").mark(Mark::Check(song)),
        PItem::new("Type in BPM...", Cmd::TypeTempo),
        PItem::new("Half speed", Cmd::Tempo(TCmd::HalfSpeed)).mark(Mark::Check(crate::tempo_menu::half_speed())),
        press(crate::stage::NAME, Action::Stage(crate::stage::Act::Open)),
        press("Practice speed and key", Action::PracticeShow).mark(Mark::Check(crate::practice::controls_enabled())),
    ]
}

/// The functions of the plugin whose window is in front: its window's menu, and its slot's for an effect.
fn plugin_source(app: &mut App) -> Source {
    let menu = Menu::MixerSlot.label();
    let active = match front(&app.state) {
        Some(Win::Hosted(key)) => Some(key),
        _ => app.last_detached_plugin.filter(|&key| app.editors.window_of(key).is_some_and(|w| w.1)),
    };
    let Some(key) = active else {
        return Source { at: Place { area: Area::Plugin, menu, why: Some(NO_PLUGIN) }, items: Menu::MixerSlot.catalog(&app.state), rest: false };
    };
    let detached = app.editors.window_of(key).is_some_and(|w| w.1);
    let mut window = playlist::plugin_window_menu(key, detached, 0.0, 0.0);
    crate::presets::fill_window_menu(app, key, &mut window);
    playlist::fill_plugin_window_menu(&app.state, key, &mut window);
    let mut items = window.items;
    if let Some((track, slot)) = crate::plugins::fx_of(key) {
        // The slot's menu is the selected track's: this one's track is selected to build it, and to run it.
        let selected = std::mem::replace(&mut app.state.selected_mixer, track);
        let mut of_slot = crate::mixer::default_slot_menu(&app.state, Some(app), slot, 0.0, 0.0).items;
        app.state.selected_mixer = selected;
        on_track(track, &mut of_slot);
        items.push(PItem::sep());
        items.append(&mut of_slot);
    }
    Source { at: Place { area: Area::Plugin, menu, why: None }, items, rest: false }
}

/// Every command of `items` runs with mixer track `t` selected.
fn on_track(t: u16, items: &mut [PItem]) {
    for item in items {
        if !matches!(item.cmd, Cmd::Nothing | Cmd::NotYet(_)) {
            item.cmd = Cmd::SlotWin(t, Box::new(std::mem::replace(&mut item.cmd, Cmd::Nothing)));
        }
        on_track(t, &mut item.children);
    }
}

/// Every function, as the menus would offer it now.
pub fn index(app: &mut App) -> Vec<Function> { crate::simple::whole(|| index_whole(app)) }

fn index_whole(app: &mut App) -> Vec<Function> {
    let sources = sources(app);
    let mut b = Builder { app, language: Language::current(), drafts: Vec::new(), seen: HashMap::new(), ids: HashSet::new() };
    for source in sources {
        b.walk(source.at, &source.items, &mut Vec::new(), false, false);
    }
    b.finish()
}

/// The function whose English name is `name`, one that can run now before one that cannot.
pub(crate) fn named(app: &mut App, name: &str) -> Option<Function> {
    let name = fold(name);
    let mut all: Vec<Function> = index(app).into_iter().filter(|f| f.texts[1].own == name).collect();
    all.sort_by_key(|f| f.why.is_some());
    all.into_iter().next()
}

/// Runs it, as a pick from the list would; false where there is none that can run now.
pub(crate) fn run_named(app: &mut App, name: &str) -> bool {
    let Some(f) = named(app, name).filter(|f| f.why.is_none()) else { return false };
    app.run_function(&f, None);
    true
}

/// How well a search finds function `f`: as [`pal::rank`], by its name in either language, then by where it is.
fn rank(f: &Function, words: &[&str]) -> Option<u8> {
    let by_name = f.texts.iter().flat_map(|t| [pal::rank(&t.own, "", words), pal::rank(&t.name, "", words)]).flatten().min();
    by_name.or_else(|| pal::rank("", &format!("{} {}", f.texts[0].other, f.texts[1].other), words))
}

/// The list's rows (`pal::rows`): what the search finds, best first, the functions picked last before the others; with
/// nothing typed, those and then all of them under their headings.
pub fn rows(list: &[Function], query: &str) -> Vec<Row> {
    let language = Language::current();
    let typed = fold(query);
    let words: Vec<&str> = typed.split(' ').filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        let head = |label| Row::Head { label: language.text(label).into(), major: false };
        let mut recent: Vec<usize> = (0..list.len()).filter(|&i| list[i].recent.is_some()).collect();
        recent.sort_by_key(|&i| list[i].recent);
        let mut v = Vec::new();
        if !recent.is_empty() {
            v.push(head("Recent"));
            v.extend(recent.into_iter().map(Row::Function));
        }
        let mut area = None;
        for (i, f) in list.iter().enumerate().filter(|(_, f)| f.recent.is_none() && !f.value) {
            if area != Some(f.area) {
                area = Some(f.area);
                v.push(head(f.area.label()));
            }
            v.push(Row::Function(i));
        }
        return v;
    }
    let mut hits: Vec<_> = list
        .iter()
        .enumerate()
        .filter_map(|(i, f)| {
            let rank = rank(f, &words)?;
            let works = f.why.is_none();
            let class = match rank {
                _ if works && rank < 3 && f.recent.is_some() => 0,
                _ if works && f.texts.iter().any(|t| t.own == typed) => 1,
                0 => 2,
                // What the selected clip can do comes before what only starts with the same word.
                1 if works && f.area.is_clip() => 2,
                _ => rank + 2,
            };
            Some(((class, f.recent.unwrap_or(usize::MAX), !works), i))
        })
        .collect();
    hits.sort();
    if hits.is_empty() {
        return vec![Row::Note(language.text("No function matches"))];
    }
    hits.into_iter().map(|(_, i)| Row::Function(i)).collect()
}

/// The search's window: in the middle, near the top of the workspace.
pub fn rect(work: Rect) -> Rect {
    let w = W.min(work.w - 2.0 * MARGIN).max(240.0);
    let h = H.min(work.h - 2.0 * MARGIN).max(crate::views::plugin_palette::MIN_H);
    let y = ((work.h - h) * 0.25).clamp(0.0, 90.0);
    Rect::new((work.x + (work.w - w) / 2.0).round(), (work.y + y).round(), w.round(), h.round())
}

/// The ids of the functions picked last, the latest first.
fn recent() -> Vec<String> {
    crate::prefs::text(RECENT).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn remember(id: &str) {
    let mut ids = recent();
    ids.retain(|o| o != id);
    ids.insert(0, id.into());
    ids.truncate(KEEP);
    if let Ok(text) = serde_json::to_string(&ids) {
        crate::prefs::set_text(RECENT, &text);
    }
}

/// Whether the function search is open.
pub fn is_open(s: &State) -> bool {
    s.palette.functions.is_some() && s.shown(Win::PluginPalette)
}

impl App {
    /// Ctrl+Shift+F and the toolbar's magnifier: opens the function search, or closes it.
    pub fn toggle_function_search(&mut self) {
        if is_open(&self.state) && pal::has_keys(&self.state) {
            self.close_plugin_palette();
        } else if crate::input_bindings::available(self) {
            let list = index(self);
            self.show_functions(list);
        }
    }

    fn show_functions(&mut self, list: Vec<Function>) {
        let s = &mut self.state;
        s.menu_open = None;
        s.playlist.popup = None;
        // The plugin palette's place and kind stay for its next opening.
        let p = &mut s.palette;
        p.functions = Some(Functions(Rc::new(list)));
        (p.target, p.track, p.refused) = (crate::plugin_menu::Target::All, None, None);
        p.query.clear();
        pal::reset(s);
        s.raise(Win::PluginPalette);
        self.invalidate();
    }

    /// Picks row `row` of the function search: its function runs on the selection, its window in front; one that cannot
    /// run now says why and the search stays. What it opens at the mouse opens at `at`, the row, for a pick by keyboard.
    pub(crate) fn function_pick(&mut self, row: usize, at: Option<(f32, f32)>) {
        let Some(&Row::Function(i)) = pal::rows(&self.state).get(row) else { return };
        let Some(id) = self.state.palette.functions.as_ref().and_then(|l| l.get(i)).map(|f| f.id.clone()) else { return };
        // The project may have changed since the list was made.
        let list = index(self);
        let Some(f) = list.iter().find(|f| f.id == id).filter(|f| f.why.is_none()) else {
            let why = list.iter().find(|f| f.id == id).and_then(|f| f.why).unwrap_or(UNAVAILABLE);
            self.state.palette.sel = row;
            self.state.palette.refused = Some(why);
            self.say(Language::current().text(why).to_string());
            self.damage_win(Win::PluginPalette);
            return;
        };
        remember(&id);
        let f = f.clone();
        self.run_function(&f, at);
    }

    /// Runs `f` on the selection, its window in front.
    fn run_function(&mut self, f: &Function, at: Option<(f32, f32)>) {
        let (cmd, window) = (f.cmd.clone(), f.area.window());
        // Closed first: some functions are the keys of the window they act in.
        self.state.hide(Win::PluginPalette);
        if let Some(w) = window {
            self.bring_to_front(w);
        }
        // MenuKey runs through App::key, which follows State::z.last() even while a docked Piano Roll is shown.
        if matches!(cmd, Cmd::Piano(crate::piano_tools::NCmd::MenuKey(..))) {
            self.state.raise(Win::PianoRoll);
        }
        let mouse = self.mouse;
        self.mouse = at.unwrap_or(mouse);
        let cmd = match cmd {
            Cmd::PopupBack(mut popup) => {
                (popup.x, popup.y) = self.mouse;
                Cmd::PopupBack(popup)
            }
            cmd => cmd,
        };
        if let Some(m) = playlist::run(self, cmd) {
            self.say(m);
        }
        self.mouse = mouse;
        self.invalidate();
    }

    /// A press on `action`: outside the function search it closes it, as it does a menu. Gives whether that is all it
    /// does: menu titles, the windows' buttons and other native windows take the press too.
    pub(crate) fn press_ends_search(&mut self, action: Option<&Action>) -> bool {
        let s = &self.state;
        let (x, y) = self.mouse;
        let inside = s.surface.is_none() && rect(s.work_rect()).contains(x, y);
        if !is_open(s) || inside || action == Some(&Action::Palette(pal::PalAct::Functions)) {
            return false;
        }
        let ends = s.surface.is_none() && !matches!(action, Some(Action::Menu(_) | Action::ToggleWin(_) | Action::ProjectPicker | Action::PickerOpen));
        self.close_plugin_palette();
        ends
    }

    /// Shows window `w` in front, if it is not there already.
    fn bring_to_front(&mut self, w: Win) {
        let s = &self.state;
        // The attached mixer shows the selected track beside the playlist.
        if w == Win::Mixer && crate::attached_mixer::active(s) && s.shown(Win::Playlist) {
            return;
        }
        let there = if w == Win::Browser { s.show_browser } else { s.shown(w) && s.in_front(w) };
        if !there {
            self.act(Action::ToggleWin(w));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // `App::key` takes the window system's keys, as the shell gives them.
    use winit::keyboard::{Key, NamedKey};

    const ITALIAN: usize = 5;

    fn language(i: usize) {
        crate::prefs::set_choice(&crate::prefs::INTERFACE_LANGUAGE, i);
    }

    /// A project with one audio clip, a second of clicks at 120 BPM, selected when `selected`.
    fn app(selected: bool) -> (App, usize, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Loop.wav");
        let beat = |i: usize| if i % 24000 < 600 { 0.8 * (i as f32 * 0.3).sin() } else { 0.0 };
        let sample = tesla::sample::Sample::from_channels(48000, vec![(0..192_000).map(beat).collect()], tesla::sample::Format::Float32);
        std::fs::write(&path, tesla::wav::write(&sample, tesla::wav::Depth::Own)).unwrap();
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(crate::app::default_project());
        app.state.session.plugins = crate::plugins::Plugins::builtins();
        app.state.plugdb.rebuild(&app.state.session.plugins);
        let clip = playlist::add_audio_clip(&mut app.state, path.to_str().unwrap(), 2, 384).unwrap();
        app.state.playlist.sel = if selected { vec![clip] } else { Vec::new() };
        app.state.z = vec![Win::Playlist];
        (app, clip, dir)
    }

    fn open(app: &mut App) {
        app.shift = true;
        app.key(&Key::Character("F".into()), true, false);
        app.shift = false;
        assert!(is_open(&app.state) && pal::has_keys(&app.state), "Ctrl+Shift+F opens the search");
    }

    fn type_text(app: &mut App, text: &str) {
        for c in text.chars() {
            let key = if c == ' ' { Key::Named(NamedKey::Space) } else { Key::Character(c.to_string().into()) };
            app.key(&key, false, false);
        }
    }

    fn enter(app: &mut App) {
        app.key(&Key::Named(NamedKey::Enter), false, false);
    }

    /// The functions listed now.
    fn listed(app: &App) -> Vec<Function> {
        let list = app.state.palette.functions.clone().unwrap();
        pal::rows(&app.state).iter().filter_map(|r| if let Row::Function(i) = r { Some(list[*i].clone()) } else { None }).collect()
    }

    fn dialog(app: &App) -> &str {
        match app.state.dialogs.last().map(|m| &m.body) {
            Some(crate::dialog::Body::Msg(m)) => &m.title,
            Some(crate::dialog::Body::Stems(_)) => "Stem separation",
            _ => "",
        }
    }

    /// With an audio clip selected, a word of what it can do finds that first, in the interface language and in English,
    /// and Enter starts it: the mouse is never needed.
    #[test]
    fn the_keyboard_alone_finds_and_starts_what_the_clip_can_do() {
        for lang in [0, ITALIAN] {
            language(lang);
            let (mut app, clip, _dir) = app(true);
            open(&mut app);
            type_text(&mut app, "stem");
            assert_eq!(listed(&app)[0].cmd, Cmd::SeparateStems(clip));
            enter(&mut app);
            assert!(!is_open(&app.state));
            assert_eq!(dialog(&app), "Stem separation");
            app.state.dialogs.clear();
            for typed in if lang == ITALIAN { ["chords", "accordi", "ACCORDI estr"] } else { ["chords", "extract", "Chords EXTR"] } {
                open(&mut app);
                type_text(&mut app, typed);
                assert_eq!(listed(&app)[0].cmd, Cmd::Scoring(crate::scoring::Command::Extract(clip)), "{typed}");
                enter(&mut app);
                assert_eq!(app.state.message.as_deref(), Some("Extracting chords in the background..."), "{typed}");
                // It is over before the next one: two at once are refused.
                while app.state.message.as_deref() == Some("Extracting chords in the background...") {
                    crate::scoring::tick(&mut app);
                    std::thread::yield_now();
                }
            }
            open(&mut app);
            type_text(&mut app, "tempo");
            assert_eq!(listed(&app)[0].cmd, Cmd::FitLoop(clip, crate::loop_fit::Fit::Detect));
            enter(&mut app);
            assert_eq!(dialog(&app), "Detect tempo and key");
        }
    }

    /// What nothing is selected for is greyed: picking it says why and leaves the search open, and it runs once there is
    /// a clip for it. One that stopped being possible since the list was made says so too.
    #[test]
    fn a_greyed_function_says_why_and_never_just_fails() {
        for lang in [0, ITALIAN] {
            language(lang);
            let (mut app, clip, _dir) = app(false);
            open(&mut app);
            type_text(&mut app, "stem");
            assert_eq!(listed(&app)[0].why, Some(NO_AUDIO_CLIP));
            enter(&mut app);
            assert!(is_open(&app.state) && app.state.dialogs.is_empty());
            assert_eq!(app.state.palette.refused, Some(NO_AUDIO_CLIP));
            assert_eq!(app.state.message.as_deref(), Some(Language::current().text(NO_AUDIO_CLIP)));
            app.key(&Key::Named(NamedKey::ArrowDown), false, false);
            assert_eq!(app.state.palette.refused, None, "the next key takes the reason away");
            app.key(&Key::Named(NamedKey::Home), false, false);
            app.state.playlist.sel = vec![clip];
            enter(&mut app);
            assert_eq!(dialog(&app), "Stem separation");
            app.state.dialogs.clear();

            open(&mut app);
            type_text(&mut app, "stem");
            assert_eq!(listed(&app)[0].why, None);
            app.state.playlist.sel.clear();
            enter(&mut app);
            assert!(is_open(&app.state) && app.state.dialogs.is_empty());
            assert_eq!(app.state.palette.refused, Some(NO_AUDIO_CLIP));
        }
    }

    /// The runnable come before the greyed, the exact name first; what is found only by where it is comes last.
    #[test]
    fn the_best_match_is_first() {
        language(0);
        let (mut app, _, _dir) = app(false);
        open(&mut app);
        type_text(&mut app, "tempo");
        let found = listed(&app);
        assert!(found[0].why.is_none() && found[0].area.is_clip() == false);
        let greyed = found.iter().position(|f| matches!(f.cmd, Cmd::FitLoop(_, crate::loop_fit::Fit::Detect))).expect("greyed, but there");
        assert!(greyed > 0 && found[greyed].why.is_some());
        app.key(&Key::Named(NamedKey::Escape), false, false);
        type_text(&mut app, "mixer");
        assert_eq!(fold(&listed(&app)[0].label), "mixer");
        app.key(&Key::Named(NamedKey::Escape), false, false);
        type_text(&mut app, "qwxz");
        assert_eq!(pal::rows(&app.state), vec![Row::Note("No function matches")]);
        enter(&mut app);
        assert!(is_open(&app.state), "there is nothing to pick");
    }

    #[test]
    fn a_search_ignores_case_accents_signs_and_the_order_of_words() {
        assert_eq!(fold("  Rinomina e COLORA...  "), "rinomina e colora");
        assert_eq!(fold("Qualit\u{e0} / Gr\u{f6}\u{df}e"), "qualita grosse");
        assert_eq!(fold("Qualita\u{300}"), "qualita");
        assert_eq!(fold("C#5 (L\u{2019}audio)"), "c#5 l audio");
        let rank = |name: &str, typed: &str| pal::rank(&fold(name), "audio clip", &fold(typed).split(' ').collect::<Vec<_>>());
        assert_eq!(rank("Stem separation...", "Stem sep"), Some(0));
        assert_eq!(rank("Stem separation...", "separation"), Some(1));
        assert_eq!(rank("Stem separation...", "sep st"), Some(1));
        assert_eq!(rank("Piano Roll", "pianoroll"), Some(0));
        assert_eq!(rank("Stem separation...", "tem"), Some(2));
        assert_eq!(rank("Stem separation...", "clip stem"), Some(3));
        assert_eq!(rank("Stem separation...", "stem xyz"), None);
    }

    /// The functions picked last come first, under a heading of their own while nothing is typed; the list keeps so
    /// many, and knows them by the same ids in every language.
    #[test]
    fn the_last_picks_come_first() {
        language(0);
        let (mut app, clip, _dir) = app(true);
        let detect = Cmd::FitLoop(clip, crate::loop_fit::Fit::Detect);
        open(&mut app);
        assert!(!pal::rows(&app.state).contains(&Row::Head { label: "Recent".into(), major: false }));
        type_text(&mut app, "tempo and key");
        enter(&mut app);
        app.state.dialogs.clear();
        language(ITALIAN);
        open(&mut app);
        assert_eq!(pal::rows(&app.state)[0], Row::Head { label: "Recenti".into(), major: false });
        assert_eq!(listed(&app)[0].cmd, detect);
        assert_eq!(listed(&app).iter().filter(|f| f.cmd == detect).count(), 1, "it is not under its own heading too");
        // "Tempo" starts other names; this one was picked last.
        app.state.playlist.sel.clear();
        app.close_plugin_palette();
        open(&mut app);
        assert!(listed(&app)[0].why.is_some(), "greyed, it stays among them");
        type_text(&mut app, "tempo");
        assert_ne!(listed(&app)[0].cmd, detect, "but what runs comes first");

        for i in 0..2 * KEEP {
            remember(&format!("function {i}"));
        }
        remember("function 12");
        let ids = recent();
        assert_eq!(ids.len(), KEEP);
        assert_eq!(ids[..3], ["function 12", "function 15", "function 14"]);
    }

    /// The tools of Tesla's window, which no menu here has, open the selected clip there.
    #[test]
    fn what_is_in_a_plugins_window_opens_the_clip_there() {
        use tesla::cleanup_link::Tool;
        for (lang, typed) in [(0, "declip"), (ITALIAN, "clipping"), (ITALIAN, "declip")] {
            language(lang);
            let (mut app, clip, _dir) = app(true);
            open(&mut app);
            type_text(&mut app, typed);
            assert_eq!(listed(&app)[0].cmd, Cmd::TeslaTool(clip, Tool::Declip), "{typed}");
            enter(&mut app);
            assert!(!is_open(&app.state));
            assert_eq!(app.clip_cleanups.len(), 1);
            open(&mut app);
            type_text(&mut app, "tesla");
            let tools = listed(&app);
            for (label, tool) in crate::clip_cleanup::TOOLS {
                assert!(tools.iter().any(|f| f.cmd == Cmd::TeslaTool(clip, tool)), "{label}");
            }
        }
    }

    /// A press outside closes the search and does nothing else there. Its button and its shortcut close it too, another
    /// window that comes in front does, and F8 turns it into the plugin palette.
    #[test]
    fn it_closes_like_a_menu() {
        language(0);
        let (mut app, clip, _dir) = app(true);
        let Ok(mut c) = os_ui::Canvas::new(1280, 800, 1.0) else { return };
        fn press(app: &mut App, c: &mut os_ui::Canvas, (x, y): (f32, f32)) {
            app.mouse_move(x, y);
            app.mouse_down();
            app.mouse_up();
            app.paint(c, None);
        }
        app.paint(&mut c, None);
        open(&mut app);
        app.paint(&mut c, None);
        let r = rect(app.state.work_rect());
        press(&mut app, &mut c, (r.cx(), r.bottom() + 40.0));
        assert!(!is_open(&app.state));
        assert_eq!(app.state.playlist.sel, [clip], "the playlist under it was not clicked");

        let button = |app: &App| {
            let hit = app.hits.iter().rev().find(|h| h.action == Action::Palette(pal::PalAct::Functions)).expect("the toolbar's button");
            (hit.rect.cx(), hit.rect.cy())
        };
        let at = button(&app);
        press(&mut app, &mut c, at);
        assert!(is_open(&app.state) && pal::has_keys(&app.state));
        let at = button(&app);
        press(&mut app, &mut c, at);
        assert!(!is_open(&app.state));

        open(&mut app);
        app.shift = true;
        app.key(&Key::Character("F".into()), true, false);
        app.shift = false;
        assert!(!is_open(&app.state));

        open(&mut app);
        app.state.raise(Win::Mixer);
        assert!(!is_open(&app.state) && app.state.in_front(Win::Mixer));

        open(&mut app);
        app.key(&Key::Named(NamedKey::F8), false, false);
        assert!(app.state.shown(Win::PluginPalette) && !is_open(&app.state));
    }

    /// The search speaks the interface's language: its own words, the reasons, and what the clips can do.
    #[test]
    fn its_words_are_in_every_language() {
        let tools = crate::clip_cleanup::TOOLS.map(|(label, _)| label);
        let clip = ["Stem separation...", "Extract Chords", "Detect tempo and key", "Make it fit", "Fit to 4 bar(s)", "Strip silence..."];
        for lang in 1..6 {
            language(lang);
            for text in REASONS.iter().chain(&tools).chain(&clip).chain(&[LABEL, "Recent", "No function matches"]) {
                assert_ne!(Language::current().text(text), *text, "language {lang}");
            }
        }
    }

    /// Every entry of the menus is listed, each under a name that no other has, in every language.
    #[test]
    fn every_function_of_the_menus_has_a_name_of_its_own() {
        let mut doubles: Vec<String> = Vec::new();
        for lang in 0..6 {
            language(lang);
            let (mut app, _, _dir) = app(true);
            let list = index(&mut app);
            let (mut names, mut ids, mut twice) = (HashMap::new(), HashMap::new(), Vec::new());
            for f in &list {
                assert!(!f.label.is_empty());
                if let Some(other) = names.insert(fold(&f.full), &f.id) {
                    twice.push(format!("{} is {} and {other}", f.full, f.id));
                }
                assert!(ids.insert(&f.id, ()).is_none(), "{} twice", f.id);
            }
            doubles.extend(twice.into_iter().map(|t| format!("{lang}: {t}")));
            fn walk(s: &State, list: &[Function], area: Area, items: &[PItem]) {
                for item in items.iter().filter(|i| !i.sep && !i.col && !i.head && !hidden(s, area, i)) {
                    let english = Label::of(&item.label, Language::current()).bare().english;
                    if !matches!(item.cmd, Cmd::Nothing | Cmd::NotYet(_)) && !matches!(item.label.as_ref(), "Undo" | "Redo") {
                        let there = |f: &Function| same(&f.cmd, &item.cmd) || f.area == area && f.id.trim_end_matches(['.', '…']).ends_with(&english);
                        assert!(list.iter().any(there), "{area:?}: {} is missing", item.label);
                    }
                    if !crate::menu_layout::opaque(item) || item.label == "Toolbars" {
                        walk(s, list, area, &item.children);
                    }
                }
            }
            let s = &app.state;
            for i in 0..menus::MENUS.len() {
                walk(s, &list, Area::Main(i), &Menu::Main(i).catalog(s));
            }
            walk(s, &list, Area::AudioClip, &playlist::default_clip_menu(s, s.playlist.sel[0]).1);
            walk(s, &list, Area::Playlist, &Menu::Playlist.catalog(s));
            walk(s, &list, Area::Piano, &Menu::Piano.catalog(s));
            walk(s, &list, Area::Rack, &Menu::Rack.catalog(s));
            walk(s, &list, Area::Mixer, &Menu::Mixer.catalog(s));
        }
        assert!(doubles.is_empty(), "{doubles:#?}");
    }

    #[test]
    fn search_piano_keys_hit_the_piano_roll_in_studio_mode() {
        language(0);
        let (mut app, _, _dir) = app(true);
        crate::prefs::set_check(&crate::dock::ONE_WINDOW, true);
        app.set_design(os_theme::design::Design::Lemon, false);
        let mut canvas = os_ui::Canvas::new(1600, 1000, 1.0).unwrap();
        app.paint(&mut canvas, None);
        let pat = app.state.pattern;
        let note = os_model::Note { length: 96, key: 60, ..os_model::Note::step(0, 0) };
        crate::patterns::pat_mut(&mut app.state, pat).notes.push(note);
        app.state.selected_channel = 0;
        let clip_track = playlist::clips(&app.state)[app.state.playlist.sel[0]].track;
        app.act(Action::ToggleWin(Win::PianoRoll));
        app.state.raise(Win::Playlist);
        app.paint(&mut canvas, None);
        assert!(app.piano_grid.is_some());
        open(&mut app);
        type_text(&mut app, "transpose up");
        enter(&mut app);
        assert_eq!(app.state.project.pattern(pat).unwrap().notes[0].key, 61);
        assert_eq!(playlist::clips(&app.state)[app.state.playlist.sel[0]].track, clip_track);
    }

    #[test]
    fn track_functions_follow_selected_clip_and_refuse_without_selection() {
        language(0);
        let (mut app, clip, _dir) = app(true);
        let clip_track = playlist::clips(&app.state)[clip].track;
        assert_ne!(clip_track, 0);
        app.state.studio = false;
        open(&mut app);
        type_text(&mut app, "delete track");
        assert_eq!(listed(&app)[0].cmd, Cmd::TrackDelete(clip_track));
        assert_eq!(listed(&app)[0].why, None);
        app.close_plugin_palette();
        app.state.playlist.sel.clear();
        open(&mut app);
        type_text(&mut app, "delete track");
        assert_eq!(listed(&app)[0].why, Some(NO_TRACK));
    }

    #[test]
    fn recent_projects_is_one_entry_in_every_language() {
        let keep = crate::recent::list();
        let (mut app, _, dir) = app(false);
        let song = dir.path().join("UniqueRecentName.lmn");
        app.save_to(song);
        for lang in 0..6 {
            language(lang);
            let list = index(&mut app);
            assert!(list.iter().any(|f| f.id.ends_with("Recent projects")), "lang {lang}");
            assert!(list.iter().all(|f| !f.label.contains("UniqueRecentName")), "lang {lang}");
        }
        crate::recent::restore(&keep);
    }
}
