// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The toolbar's layout: which panels its rows hold and in which order, the editor that changes it and the presets
//! that set it (spec: ui/toolbar-menu.md §8). The panels paint in `views::toolbar`. Each was measured where the classic
//! layout has it (its home, `Panel::home`) and paints wherever its row and place put it, moved by whole band px (`At`).
//!
//! App-wide, kept in `settings.txt` (`toolbar_layout`: the layout's text, lines joined by `; `). A user preset is a
//! `.lstoolbar` text file in the user folder's `Toolbar presets`: `row=` lines of panel keys, top row first, and
//! `logo=1` or `logo=0`.

use std::path::{Path, PathBuf};

use os_ui::Rect;

/// A row's height in band px (row 1's top edge to row 2's).
pub const ROW_H: f32 = 41.0;
/// Rows a layout has at most.
pub const MAX_ROWS: usize = 2;
/// The fixed space's width.
pub const SPACE_W: f32 = 20.0;
/// The clearance `Spacing::Vintage` and `Spacing::Tight` leave on each side of a slot.
const PANEL_PAD: f32 = 2.0;
pub const SEPARATORS_VISIBILITY: &str = "visible_toolbar-separators";
/// What the logo keeps free at the band's right end when flexible spaces share the rest.
pub const LOGO_ROOM: f32 = 92.0;
/// While editing, each row starts with a grip this wide.
pub const GRIP_W: f32 = 10.0;
/// While editing, a flexible space is at least this wide, to be taken hold of.
pub const FLEX_EDIT_W: f32 = 16.0;
/// The preset file's extension.
pub const EXT: &str = "lstoolbar";
/// The settings key of the layout.
const KEY: &str = "toolbar_layout";
pub const PROJECT_HINT_X: f32 = 1584.0;
pub const PROJECT_HINT_W: f32 = 252.0;
pub const PROJECT_HINT_VISIBILITY: &str = "visible_project-hint";
pub(crate) const TRANSPORT_TAPPER_WIDTH: f32 = 26.0;
pub(crate) const TAPPER_VISIBILITY: &str = "visible_win-tapper";
pub const HINT_SCROLL_VISIBILITY: &str = "visible_hint-scrolling";
pub(crate) const WINDOW_SHORTCUTS: std::ops::Range<usize> = 0..5;
pub(crate) const TOOL_SHORTCUTS: std::ops::Range<usize> = 5..9;

pub const MIDI_ACTIVITY_LABEL: &str = "MIDI Activity";
pub const MIDI_ACTIVITY_VISIBILITY: &str = "visible_midi-activity";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HintLine {
    Compact,
    ProjectName,
    ProjectHint,
}

impl HintLine {
    pub(crate) const COUNT: usize = 3;

    pub(crate) fn index(self) -> usize {
        self as usize
    }
}

/// How the panels stand in their slots, by the look that draws them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Spacing {
    /// Studio and Console: a slot is as wide as the place its panel was measured in.
    #[default]
    Whole,
    /// The 2005 skin: `PANEL_PAD` more on each side of the panel's artwork.
    Vintage,
    /// The ML designs: `PANEL_PAD` between the panel's own controls and each side of the slot.
    Tight,
}

/// What the toolbar can hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Panel {
    CustomActions,
    Caption,
    Hint,
    ProjectHint,
    Transport,
    Recording,
    Time,
    Monitor,
    Cpu,
    Ai,
    Update,
    Feedback,
    Utilities,
    Menu,
    Volume,
    Pitch,
    MidiActivity,
    SongPos,
    Modes,
    Snap,
    Pattern,
    Windows,
    Tools,
    /// A fixed space (`SPACE_W`).
    Space,
    /// A space that grows: the flexible spaces of a row share what the window leaves over.
    Flex,
    SeparatorSmall,
    SeparatorLarge,
}

/// Every panel, in the palette's order.
pub const PANELS: [Panel; 27] = [
    Panel::CustomActions,
    Panel::Menu,
    Panel::Hint,
    Panel::ProjectHint,
    Panel::Caption,
    Panel::Transport,
    Panel::Recording,
    Panel::Time,
    Panel::Monitor,
    Panel::Cpu,
    Panel::Ai,
    Panel::Update,
    Panel::Feedback,
    Panel::Utilities,
    Panel::Volume,
    Panel::Pitch,
    Panel::MidiActivity,
    Panel::SongPos,
    Panel::Modes,
    Panel::Snap,
    Panel::Pattern,
    Panel::Windows,
    Panel::Tools,
    Panel::Space,
    Panel::Flex,
    Panel::SeparatorSmall,
    Panel::SeparatorLarge,
];

impl Panel {
    /// Its name in files.
    pub fn key(self) -> &'static str {
        match self {
            Panel::CustomActions => "custom-actions",
            Panel::Caption => "caption",
            Panel::Hint => "hint",
            Panel::ProjectHint => "project-hint",
            Panel::Transport => "transport",
            Panel::Recording => "recording",
            Panel::Time => "time",
            Panel::Monitor => "monitor",
            Panel::Cpu => "cpu",
            Panel::Ai => "ai",
            Panel::Update => "update",
            Panel::Feedback => "feedback",
            Panel::Utilities => "utilities",
            Panel::Menu => "menu",
            Panel::Volume => "volume",
            Panel::Pitch => "pitch",
            Panel::MidiActivity => "midi-activity",
            Panel::SongPos => "song-position",
            Panel::Modes => "modes",
            Panel::Snap => "snap",
            Panel::Pattern => "pattern",
            Panel::Windows => "windows",
            Panel::Tools => "tools",
            Panel::Space => "space",
            Panel::Flex => "flex",
            Panel::SeparatorSmall => "separator-small",
            Panel::SeparatorLarge => "separator-large",
        }
    }

    pub fn from_key(k: &str) -> Option<Panel> {
        PANELS.into_iter().find(|p| p.key() == k)
    }

    /// Its name in the editor.
    pub fn name(self) -> &'static str {
        match self {
            Panel::CustomActions => "Custom actions",
            Panel::Caption => "Caption buttons",
            Panel::Hint => "Hint panel",
            Panel::ProjectHint => "Project hint bar",
            Panel::Transport => "Transport",
            Panel::Recording => "Recording options",
            Panel::Time => "Time display",
            Panel::Monitor => "Output monitor",
            Panel::Cpu => "Audio load, CPU and memory",
            Panel::Ai => "AI assistant",
            Panel::Update => "Update",
            Panel::Feedback => "Report a bug",
            Panel::Utilities => "Utility buttons",
            Panel::Menu => "Menu bar",
            Panel::Volume => "Main volume",
            Panel::Pitch => "Varispeed",
            Panel::MidiActivity => MIDI_ACTIVITY_LABEL,
            Panel::SongPos => "Song position",
            Panel::Modes => "Mode buttons",
            Panel::Snap => "Global snap",
            Panel::Pattern => "Pattern picker",
            Panel::Windows => "Window buttons",
            Panel::Tools => "Pickers and tools",
            Panel::Space => "Space",
            Panel::Flex => "Flexible space",
            Panel::SeparatorSmall => "Separator (small)",
            Panel::SeparatorLarge => "Separator (large)",
        }
    }

    /// Spaces and separators can be inserted more than once.
    pub fn repeats(self) -> bool {
        matches!(self, Panel::Space | Panel::Flex) || self.separator()
    }

    /// Where the classic layout paints it: row and horizontal bounds in band px.
    /// Spaces and separators have no fixed location.
    pub fn home(self) -> (usize, f32, f32) {
        match self {
            Panel::CustomActions => (0, 1440., 1584.),
            Panel::Caption => (0, 0.0, 68.0),
            Panel::Hint => (0, 68.0, 379.0),
            Panel::ProjectHint => (0, PROJECT_HINT_X, PROJECT_HINT_X + PROJECT_HINT_W),
            Panel::Transport => (0, 379.0, 575.0),
            Panel::Recording => (0, 575.0, 743.0),
            Panel::Time => (0, 743.0, 876.0),
            Panel::Monitor => (0, 876.0, 1048.0),
            Panel::Cpu => (0, 1048.0, 1204.0),
            // Not in the classic layout: homes of their own past every other panel's, so what is given in another
            // panel's home px (`app::HINT_RECT`, `views::band_rects`) never lands on them.
            Panel::Ai => (0, 1836., 1869.),
            Panel::Update => (0, 1869., 1902.),
            Panel::Feedback => (0, 1902., 1935.),
            Panel::Utilities => (0, 1204.0, 1440.0),
            Panel::Menu => (1, 0.0, 298.0),
            Panel::Volume => (1, 298.0, 339.0),
            Panel::Pitch => (1, 339.0, 378.0),
            Panel::SongPos => (1, 378.0, 576.0),
            Panel::Modes => (1, 576.0, 743.0),
            Panel::Snap => (1, 743.0, 834.0),
            Panel::Pattern => (1, 834.0, 967.0),
            Panel::Windows => (1, 967.0, 1136.0),
            Panel::Tools => (1, 1136.0, 1270.0),
            Panel::MidiActivity => (1, 1270.0, 1309.0),
            Panel::Space => (0, 0.0, SPACE_W),
            Panel::Flex => (0, 0.0, 0.0),
            Panel::SeparatorSmall => (0, 0.0, 8.0),
            Panel::SeparatorLarge => (0, 0.0, 18.0),
        }
    }

    /// Its width when it does not grow.
    pub fn width(self) -> f32 {
        match self {
            Panel::Hint => return 130., Panel::Recording => return 168.,
            Panel::Transport if transport_tapper() => return 196.0 + TRANSPORT_TAPPER_WIDTH,
            Panel::Cpu => return if crate::settings_file::flag("toolbar_cpu_combined",true) {245.}
                else if crate::settings_file::flag("toolbar_cpu_classic",false) {crate::app::CPU_RECT.w+6.} else {54.},
            _ => {}
        }
        if self == Panel::Utilities {
            return if crate::workspace_visibility::shown(crate::command_search::VISIBILITY) { 105.0 } else { 72.0 };
        }
        let (_, x0, x1) = self.home();
        x1 - x0 + if self == Panel::Windows && crate::notation::shortcut_shown() { 33.0 } else { 0.0 }
    }

    /// Where (home x) its first part ends: the panel, or its first button, shows when that fits (`views::toolbar::room`).
    pub fn first_end(self) -> f32 {
        match self {
            Panel::CustomActions => 1472.,
            Panel::Caption => 63.0,
            Panel::Hint => 221.0,
            Panel::ProjectHint => PROJECT_HINT_X + 100.0,
            Panel::Transport => 572.0,
            Panel::Recording => 610.0,
            Panel::Time => 873.0,
            Panel::Monitor => 1045.0,
            Panel::Cpu => 1048.0 + self.width(),
            Panel::Ai | Panel::Update | Panel::Feedback => self.home().1 + self.width(),
            Panel::Utilities => 1239.0,
            Panel::Menu => 296.0,
            Panel::Volume => 337.0,
            Panel::Pitch => 376.0,
            Panel::MidiActivity => 1307.0,
            Panel::SongPos => 575.0,
            Panel::Modes => 610.0,
            Panel::Snap => 830.0,
            Panel::Pattern => 962.0,
            Panel::Windows => 1003.0,
            Panel::Tools => 1168.0,
            Panel::Space | Panel::Flex | Panel::SeparatorSmall | Panel::SeparatorLarge => 0.0,
        }
    }

    pub fn separator(self) -> bool {
        matches!(self, Panel::SeparatorSmall | Panel::SeparatorLarge)
    }

    /// Whether a group line comes before it (at its left edge), as the classic layout has them (spec:
    /// ui/toolbar-menu.md §2).
    pub fn group_line(self) -> bool {
        matches!(self, Panel::Transport | Panel::Recording | Panel::Monitor | Panel::Cpu | Panel::Utilities | Panel::Volume | Panel::SongPos | Panel::Modes | Panel::Windows)
    }

    /// The room its right end leaves empty while some of its buttons are not shown.
    fn spare(self, editing: bool, has_modes: bool) -> f32 {
        match self {
            Panel::CustomActions => match crate::input_bindings::pinned_count() {
                0 => 0.0,
                count => 144.0 - (36.0 * count as f32 - 4.0),
            },
            Panel::Utilities if has_modes => 33.0,
            Panel::Windows => {
                let buttons = |all| window_buttons(WINDOW_SHORTCUTS, all).count() as f32;
                33.0 * (buttons(true) - buttons(editing)).min(buttons(true) - 1.0)
            }
            _ => 0.0,
        }
    }

    /// The horizontal bounds of the control group within its original panel (`Spacing::Tight`).
    fn control_insets(self, editing: bool, has_modes: bool) -> (f32, f32) {
        match self {
            Panel::CustomActions => (0.0, self.spare(editing, has_modes)),
            Panel::Caption => (4.0, 5.0),
            Panel::Menu => (4.0, 2.0),
            Panel::Hint | Panel::ProjectHint | Panel::Transport => (4.0, 3.0),
            Panel::Time => (2.0, 3.0),
            Panel::Recording => (5.0, 1.0),
            Panel::Modes | Panel::Pattern => (4.0, 1.0),
            Panel::Cpu | Panel::Ai | Panel::Update | Panel::Feedback => (3.0, 3.0),
            Panel::Utilities => (5.0, if has_modes { 37.0 } else { 4.0 }),
            Panel::Volume => (5.0, 2.0),
            Panel::Pitch | Panel::MidiActivity => (1.0, 2.0),
            Panel::SongPos => (3.0, 1.0),
            Panel::Snap => (3.0, 4.0),
            Panel::Windows => {
                let (_, x0, _) = self.home();
                let count = window_buttons(0..5, editing).count();
                (6.0, x0 + self.width() - (973.0 + 33.0 * count.saturating_sub(1) as f32 + 30.0))
            }
            _ => (0.0, 0.0),
        }
    }

    /// Slot width and content offset, shared by wrapping, painting and hit testing.
    pub fn slot(self, spacing: Spacing, editing: bool, has_modes: bool, has_tools: bool) -> (f32, f32) {
        if self == Panel::Tools {
            let count = window_buttons(TOOL_SHORTCUTS, editing).count();
            return (if count == 0 { 0.0 } else { 33.0 * count as f32 + 1.0 }, 0.0);
        }
        let mut w = self.width();
        let tap = self == Panel::Transport && transport_tapper();
        if tap && has_tools {
            w -= TRANSPORT_TAPPER_WIDTH;
        }
        if self.repeats() || w == 0.0 {
            return (w, 0.0);
        }
        match spacing {
            // The Tap key stands before the tempo, which keeps its place at the time display: the keys left of it move.
            Spacing::Whole => (w - self.spare(editing, has_modes), if tap && !has_tools { TRANSPORT_TAPPER_WIDTH } else { 0.0 }),
            Spacing::Vintage => (w + 2.0 * PANEL_PAD, PANEL_PAD),
            Spacing::Tight => {
                let (left, right) = self.control_insets(editing, has_modes);
                (w - left - right + 2.0 * PANEL_PAD, PANEL_PAD - left)
            }
        }
    }

    /// The home panel whose slot holds band point (x, y) of the classic layout, for what is laid out in home px (the
    /// constants of `app`, `song_pos`, `patterns`).
    pub fn at_home(x: f32, y: f32) -> Option<Panel> {
        let row = usize::from(y >= ROW_H);
        PANELS.into_iter().filter(|p| !p.repeats()).find(|p| {
            let (r, x0, x1) = p.home();
            r == row && x >= x0 && x < x1
        })
    }
}

/// The original transport shortcut stays available until the user removes
/// the dedicated Tools panel. Removing it must not resurrect its Tap button.
pub(crate) fn transport_tapper_available() -> bool {
    crate::settings_file::get(&Panel::Tools.removed_slot_key()).is_none()
}

pub(crate) fn transport_tapper() -> bool {
    transport_tapper_available() && crate::workspace_visibility::shown(TAPPER_VISIBILITY)
}

/// Keep the width of the window panel in sync with the buttons it paints.
pub fn window_buttons(which: std::ops::Range<usize>, all: bool) -> impl Iterator<Item = usize> {
    use crate::workspace_visibility::{shown, WINDOW_BUTTONS};
    let declutter = crate::settings_file::flag("declutter_toolbar", false);
    let score = (which.start == 0 && crate::notation::shortcut_shown()).then_some(9);
    which.filter(move |&i| {
        (!declutter || ![5, 6, 8].contains(&i)) && (all || shown(WINDOW_BUTTONS[i]))
    }).chain(score)
}

/// A freshly added Tools panel should expose its shortcuts. Keep partial
/// visibility selections so moving or re-adding the panel preserves them.
fn reveal_shortcuts(which: std::ops::Range<usize>) {
    use crate::workspace_visibility::WINDOW_BUTTONS;
    if window_buttons(which.clone(), false).next().is_none() {
        let changes: Vec<_> = window_buttons(which, true)
            .map(|index| (WINDOW_BUTTONS[index].into(), "1".into()))
            .collect();
        crate::settings_file::write_all(&changes);
    }
}

impl Panel {
    fn removed_slot_key(self) -> String {
        let panel = if self.separator() { Panel::SeparatorSmall } else { self };
        format!("toolbar_removed_slot_{}", panel.key())
    }

    pub(crate) fn remember_removed_slot(self, row: usize, index: usize) {
        crate::settings_file::write(&self.removed_slot_key(), &format!("{} {row} {index}", self.key()));
    }

    fn visibility_key(self) -> Option<String> {
        match self {
            Self::Caption | Self::Menu | Self::Transport | Self::Windows | Self::Tools
            | Self::Space | Self::Flex => None,
            panel if panel.separator() => Some(SEPARATORS_VISIBILITY.into()),
            panel => Some(format!("visible_{}", panel.key())),
        }
    }

    fn hidden_by_visibility(self) -> bool {
        match self {
            Self::Tools => window_buttons(TOOL_SHORTCUTS, false).next().is_none(),
            Self::Windows => window_buttons(WINDOW_SHORTCUTS, false).next().is_none(),
            _ => self.visibility_key().is_some_and(|key| !crate::workspace_visibility::shown(&key)),
        }
    }

    fn reveal(self) {
        use crate::settings_file;
        match self {
            Self::Tools => reveal_shortcuts(TOOL_SHORTCUTS),
            Self::Windows => reveal_shortcuts(WINDOW_SHORTCUTS),
            _ => {
                if let Some(key) = self.visibility_key() {
                    if !crate::workspace_visibility::shown(&key) {
                        settings_file::set_flag(&key, true);
                    }
                }
            }
        }
        if self == Self::Cpu && !settings_file::flag("toolbar_cpu_visible", true) {
            settings_file::set_flag("toolbar_cpu_visible", true);
        }
    }
}

/// How far a panel is drawn from its home, in whole band px: what it paints and registers at home x / y goes to `x(..)`
/// / `y(..)`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct At {
    pub dx: f32,
    pub dy: f32,
}

impl At {
    pub fn x(self, x: f32) -> f32 {
        x + self.dx
    }
    pub fn y(self, y: f32) -> f32 {
        y + self.dy
    }
    pub fn r(self, r: Rect) -> Rect {
        Rect::new(r.x + self.dx, r.y + self.dy, r.w, r.h)
    }
    pub fn span(self, x0: f32, x1: f32, y0: f32, y1: f32) -> Rect {
        self.r(Rect::span(x0, x1, y0, y1))
    }
}

/// The toolbar's rows and whether the logo shows at the band's right end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub rows: Vec<Vec<Panel>>,
    pub logo: bool,
}

impl Default for Layout {
    fn default() -> Self {
        Layout::single_row()
    }
}

impl Layout {
    pub fn single_row() -> Layout {
        use Panel::*;
        Layout{rows:vec![vec![Caption,Menu,Utilities,Windows,Flex,Transport,Time,Recording,Flex,Volume,Pitch,Snap,Pattern,Cpu,Ai,Update,Feedback,Hint]],logo:false}
    }

    /// The default before the transport and its display moved to the middle (2026-12-23), still the ML Aero one.
    pub(crate) fn uncentred() -> Layout {
        use Panel::*;
        Layout{rows:vec![vec![Caption,Menu,Transport,Recording,Time,Volume,Pitch,Snap,Pattern,Utilities,Windows,Cpu,Ai,Update,Feedback,Hint]],logo:false}
    }

    /// Whether the time display follows the transport's tempo directly: the two are then one display.
    pub fn one_display(&self) -> bool {
        self.rows.iter().any(|row| row.windows(2).any(|pair| pair == [Panel::Transport, Panel::Time]))
    }
    /// The layout of spec ui/main-window.md §1-3.
    pub fn classic() -> Layout {
        PRESETS[0].layout()
    }

    /// The panels' band height, its bottom edge excepted: 81 px for two rows, 40 for one.
    pub fn height(&self) -> f32 {
        ROW_H * self.rows.len().max(1) as f32 - 1.0
    }

    /// The band's height with its 2 px bottom edge (`views::band_h` at Main): 83 px for two rows.
    pub fn band_h(&self) -> f32 {
        self.height() + 2.0
    }

    /// Top and bottom of row `r` (band px): rows meet at a 1 px line.
    pub fn row_span(&self, r: usize) -> (f32, f32) {
        let top = if r == 0 { 0.0 } else { ROW_H * r as f32 + 1.0 };
        let bottom = if r + 1 >= self.rows.len() { self.height() } else { ROW_H * (r + 1) as f32 };
        (top, bottom)
    }

    pub fn has(&self, p: Panel) -> bool {
        self.rows.iter().flatten().any(|&q| q == p)
    }

    /// Reinsert a panel switched on in Visibility. Preserve the last slot
    /// after a deliberate removal, limiting it to the current rows and items.
    pub(crate) fn restore_tile(&mut self, tile: Tile) {
        if tile.is_placed(self) {
            return;
        }
        let Tile::Panel(panel) = tile else {
            self.logo = true;
            return;
        };
        let saved = crate::settings_file::get(&panel.removed_slot_key()).and_then(|value| {
            let mut fields = value.split_whitespace();
            let saved = Panel::from_key(fields.next()?)?;
            let row = fields.next()?.parse::<usize>().ok()?;
            let index = fields.next()?.parse::<usize>().ok()?;
            (saved == panel || saved.separator() && panel.separator()).then_some((saved, row, index))
        });
        let (panel, row, index) = saved.unwrap_or_else(|| (panel, panel.home().0, usize::MAX));
        let row = row.min(self.rows.len() - 1);
        let index = index.min(self.rows[row].len());
        self.rows[row].insert(index, panel);
    }

    /// The text kept in files: a `row=` line per row, top first, with its panels' keys, and the logo switch.
    pub fn text(&self) -> String {
        let mut s = String::from("version=3\n");
        for row in &self.rows {
            let keys: Vec<&str> = row.iter().map(|p| p.key()).collect();
            s.push_str(&format!("row={}\n", keys.join(" ")));
        }
        s.push_str(if self.logo { "logo=1\n" } else { "logo=0\n" });
        s
    }

    /// A layout from its text (lines, or `;`-separated as in `settings.txt`). Unknown keys and panels are skipped, rows
    /// past `MAX_ROWS` and second copies of a panel (but the spaces) dropped; `None` without a row.
    pub fn parse(text: &str) -> Option<Layout> {
        let mut rows: Vec<Vec<Panel>> = Vec::new();
        let mut logo = false;
        for line in text.split(['\n', ';']) {
            let Some((k, v)) = line.split_once('=') else { continue };
            match k.trim() {
                "row" if rows.len() < MAX_ROWS => rows.push(v.split_whitespace().filter_map(Panel::from_key).collect()),
                "logo" => logo = v.trim() == "1",
                _ => {}
            }
        }
        if rows.is_empty() {
            return None;
        }
        let mut seen = Vec::new();
        for row in &mut rows {
            row.retain(|&p| {
                let first = p.repeats() || !seen.contains(&p);
                seen.push(p);
                first
            });
        }
        let mut layout = Layout { rows, logo };
        let current = text.split(['\n', ';']).any(|line| line.trim() == "version=3");
        if !current {
            // Previous layouts could contain an inert Output monitor entry.
            for row in &mut layout.rows {
                row.retain(|panel| *panel != Panel::Monitor);
                // They drew the utility buttons before the window buttons wherever the row held them.
                if row.contains(&Panel::Utilities) && row.contains(&Panel::Windows) {
                    row.retain(|panel| *panel != Panel::Utilities);
                    let at = row.iter().position(|panel| *panel == Panel::Windows).unwrap_or(0);
                    row.insert(at, Panel::Utilities);
                }
            }
            if !text.split(['\n', ';']).any(|line| line.trim() == "version=2") {
                layout.add_actions();
            }
        }
        Some(layout)
    }

    fn add_actions(&mut self) {
        for panel in [Panel::Cpu, Panel::Ai, Panel::Update, Panel::Feedback] {
            if !self.has(panel) { self.rows[0].push(panel); }
        }
    }

    /// The layout kept in `settings.txt`; the classic one when there is none or it cannot be read.
    pub fn load() -> Layout {
        if !crate::settings_file::flag("single_row_toolbar_v1",false) {
            let l=Layout::single_row();l.save();crate::settings_file::set_flag("single_row_toolbar_v1",true);return l;
        }
        let saved = crate::settings_file::get(KEY).and_then(|v| Layout::parse(&v)).unwrap_or_else(Layout::single_row);
        // A toolbar that was never rearranged takes the new default, once.
        if !crate::settings_file::flag("centred_toolbar_v1", false) {
            crate::settings_file::set_flag("centred_toolbar_v1", true);
            if saved == Layout::uncentred() {
                let l = Layout::single_row();
                l.save();
                return l;
            }
        }
        saved
    }

    /// Keeps the layout for the next start.
    pub fn save(&self) {
        crate::settings_file::write(KEY, self.text().trim_end().replace('\n', "; ").as_str());
    }

    /// One or two rows. Panels of rows taken away go to the end of the last row left; a new row is empty.
    pub fn set_rows(&mut self, n: usize) {
        let n = n.clamp(1, MAX_ROWS);
        while self.rows.len() > n {
            let gone = self.rows.pop().unwrap_or_default();
            if let Some(last) = self.rows.last_mut() {
                last.extend(gone);
            }
        }
        while self.rows.len() < n {
            self.rows.push(Vec::new());
        }
    }

    /// The factory preset with this layout, if any.
    pub fn factory(&self) -> Option<usize> {
        PRESETS.iter().position(|p| p.layout() == *self)
    }
}

/// A panel as laid out: its row, its index in the row, its left edge and width (band px).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    pub panel: Panel,
    pub row: usize,
    pub idx: usize,
    pub x: f32,
    pub w: f32,
    /// How far into its slot its home's left edge is.
    pub(crate) offset: f32,
}

impl Placed {
    /// How far it is from its home.
    pub fn at(&self) -> At {
        let (row, x0, _) = self.panel.home();
        At { dx: self.x + self.offset - x0, dy: ROW_H * (self.row as f32 - row as f32) }
    }

    /// Its slot: its width, its row's height.
    pub fn rect(&self, l: &Layout) -> Rect {
        let (top, bottom) = l.row_span(self.row);
        Rect::new(self.x, top, self.w, bottom - top)
    }
}

/// Where rows start and how narrow a flexible space gets: the editor's grips and spaces to take hold of.
fn edit_sizes(editing: bool) -> (f32, f32) {
    if editing { (GRIP_W, FLEX_EDIT_W) } else { (0.0, 0.0) }
}

/// Row `row`'s width with its flexible spaces as narrow as they get.
fn row_width(row: &[Panel], editing: bool, spacing: Spacing, has_modes: bool, has_tools: bool) -> f32 {
    let (lead, flex) = edit_sizes(editing);
    lead + row.iter().map(|&p| if p == Panel::Flex { flex } else { p.slot(spacing, editing, has_modes, has_tools).0 }).sum::<f32>()
}

/// The panels of `l` laid out in a band `width` px wide, each row after its grip while editing. The flexible spaces of
/// a row share what the band leaves over (whole px), the logo's room excepted.
pub fn place(l: &Layout, width: f32, editing: bool, spacing: Spacing) -> Vec<Placed> {
    let has_modes = l.has(Panel::Modes);
    let has_tools = l.has(Panel::Tools);
    let (lead, min_flex) = edit_sizes(editing);
    let avail = width - if l.logo { LOGO_ROOM } else { 0.0 };
    let mut out = Vec::new();
    for (r, row) in l.rows.iter().enumerate() {
        let flexes = row.iter().filter(|&&p| p == Panel::Flex).count();
        let share = if flexes == 0 { 0.0 } else { ((avail - row_width(row, editing, spacing, has_modes, has_tools)).max(0.0) / flexes as f32).floor() };
        let mut x = lead;
        for (idx, &panel) in row.iter().enumerate() {
            let (mut w, offset) = panel.slot(spacing, editing, has_modes, has_tools);
            if panel == Panel::Flex { w = min_flex + share; }
            out.push(Placed { panel, row: r, idx, x, w, offset });
            x += w;
        }
    }
    out
}

/// The band width from which every panel shows: the longest row, its flexible spaces as narrow as they get.
pub fn natural_width(l: &Layout, editing: bool, spacing: Spacing) -> f32 {
    let has_modes = l.has(Panel::Modes);
    let has_tools = l.has(Panel::Tools);
    l.rows.iter().map(|row| row_width(row, editing, spacing, has_modes, has_tools)).fold(edit_sizes(editing).0, f32::max)
}

/// A factory preset (spec: ui/toolbar-menu.md §8).
pub struct Preset {
    pub name: &'static str,
    pub rows: &'static [&'static [Panel]],
    pub logo: bool,
}

impl Preset {
    pub fn layout(&self) -> Layout {
        let mut layout = Layout { rows: self.rows.iter().map(|r| r.to_vec()).collect(), logo: self.logo };
        layout.add_actions();
        layout
    }
}

use Panel::*;

/// The factory presets, in the Toolbars menu's order.
pub const PRESETS: [Preset; 8] = [
    Preset {
        name: "Classic",
        rows: &[&[Caption, Hint, Transport, Recording, Time, Cpu, Utilities], &[Menu, Volume, Pitch, SongPos, Modes, Snap, Pattern, Windows, Tools]],
        logo: true,
    },
    Preset {
        name: "Hint first",
        rows: &[&[Hint, Volume, Transport, Recording, Time, Cpu, Utilities, Flex, Caption], &[Menu, Pitch, SongPos, Modes, Snap, Pattern, Windows, Tools]],
        logo: false,
    },
    Preset {
        name: "Menu first",
        rows: &[&[Menu, Volume, Transport, Recording, Time, Cpu, Utilities, Flex, Caption], &[Hint, Pitch, SongPos, Modes, Snap, Pattern, Windows, Tools]],
        logo: false,
    },
    Preset {
        name: "Menu first, caption left",
        rows: &[&[Caption, Menu, Volume, Transport, Recording, Time, Cpu, Utilities], &[Hint, Pitch, SongPos, Modes, Snap, Pattern, Windows, Tools]],
        logo: true,
    },
    Preset {
        name: "Streamlined",
        rows: &[&[Menu, Transport, Time, Recording, Cpu, Flex, Caption], &[Hint, Windows, Tools, Snap, Pattern]],
        logo: false,
    },
    Preset { name: "Compact", rows: &[&[Menu, Transport, Time, Pattern, Flex, Caption], &[Hint, SongPos, Windows, Snap]], logo: false },
    Preset { name: "One row", rows: &[&[Menu, Hint, Transport, Time, Pattern, Snap, Windows, Cpu, Flex, Caption]], logo: false },
    Preset { name: "One row, centered", rows: &[&[Menu, Flex, Transport, Time, Pattern, Windows, Flex, Hint, Caption]], logo: false },
];

/// Where the user's presets are: the user folder's `Toolbar presets` (in tests the thread's folder, `app::theme_dir`).
pub fn user_dir() -> Option<PathBuf> {
    crate::app::theme_dir().map(|d| d.join("Toolbar presets"))
}

/// A preset as the menus name it: a factory one by its place in `PRESETS`, the user's by its file.
#[derive(Debug, Clone, PartialEq)]
pub enum PresetId {
    Factory(usize),
    User(PathBuf),
}

/// A preset the user saved.
#[derive(Debug, Clone, PartialEq)]
pub struct UserPreset {
    pub name: String,
    pub path: PathBuf,
    pub layout: Layout,
}

/// The user's presets, by name: every `.lstoolbar` in `user_dir` that holds a layout.
pub fn user_presets() -> Vec<UserPreset> {
    let Some(dir) = user_dir() else { return Vec::new() };
    let Ok(rd) = std::fs::read_dir(&dir) else { return Vec::new() };
    let mut v: Vec<UserPreset> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXT)))
        .filter_map(|path| {
            let layout = Layout::parse(&std::fs::read_to_string(&path).ok()?)?;
            Some(UserPreset { name: preset_name(&path), path, layout })
        })
        .collect();
    v.sort_by_key(|p| p.name.to_lowercase());
    v
}

/// A preset file's name as listed: its file name without the extension.
pub fn preset_name(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Writes `l` to `path` (its extension added when missing).
pub fn write_preset(path: &Path, l: &Layout) -> std::io::Result<PathBuf> {
    let path = if path.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXT)) { path.to_path_buf() } else { path.with_extension(EXT) };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&path, l.text())?;
    Ok(path)
}

const FLOATING_HINT: &str = "toolbar_floating_hint";

/// The toolbar layout, editor state and optional floating hint bar.
#[derive(Debug, Clone, Default)]
pub struct Bar {
    pub layout: Layout,
    pub editing: bool,
    pub user: Vec<UserPreset>,
    pub floating_hint: Option<Rect>,
    pub hint_text_size: u8,
    /// Set with the look (`views::toolbar::refresh_layout`).
    pub spacing: Spacing,
}

impl Bar {
    pub fn load() -> Bar {
        let floating_hint = crate::settings_file::get(FLOATING_HINT).and_then(|value| {
            let values: Vec<f32> = value.split(',').map(str::parse).collect::<Result<_, _>>().ok()?;
            let [x, y, w, h] = values.as_slice() else { return None };
            (values.iter().all(|v| v.is_finite()) && *w > 0.0 && *h > 0.0)
                .then_some(Rect::new(*x, *y, *w, *h))
        });
        let hint_text_size = crate::settings_file::get("toolbar_hint_text_size")
            .and_then(|v| v.parse::<u8>().ok()).filter(|v| (9..=24).contains(v)).unwrap_or(11);
        Bar { layout: Layout::load(), editing: false, user: user_presets(), floating_hint, hint_text_size, spacing: Spacing::default() }
    }
    pub fn hint_font_size(&self) -> u8 { if (9..=24).contains(&self.hint_text_size) {self.hint_text_size} else {11} }

    pub fn save_hint(&self) {
        let value = self.floating_hint.map_or_else(String::new, |r| format!("{},{},{},{}", r.x, r.y, r.w, r.h));
        crate::settings_file::write(FLOATING_HINT, &value);
    }

    /// The user preset with the current layout, if any.
    pub fn user_current(&self) -> Option<&UserPreset> {
        self.user.iter().find(|p| p.layout == self.layout)
    }

    /// The name the editor shows for the layout: its preset's, else "Custom".
    pub fn name(&self) -> String {
        match (self.layout.factory(), self.user_current()) {
            (Some(i), _) => PRESETS[i].name.to_string(),
            (None, Some(p)) => p.name.clone(),
            (None, None) => "Custom".to_string(),
        }
    }
}

/// What the editor's controls are (`app::Action::Bar`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarHit {
    /// A panel on the toolbar: row, index.
    Item(usize, usize),
    /// A row's grip.
    Grip(usize),
    /// The logo on the toolbar.
    Logo,
    /// A palette tile.
    Tile(Tile),
    /// The palette's preset name: its menu.
    Presets,
    /// The rows switch.
    Rows(usize),
    /// Ends editing.
    Done,
    /// The palette elsewhere (a tile already on the toolbar, the background): nothing.
    Palette,
}

/// A palette tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tile {
    Panel(Panel),
    Logo,
}

impl Tile {
    pub(crate) fn from_visibility_key(key: &str) -> Option<Self> {
        use crate::workspace_visibility::WINDOW_BUTTONS;
        let panel = match key {
            "visible_logo" => return Some(Self::Logo),
            SEPARATORS_VISIBILITY => Panel::SeparatorSmall,
            crate::notation::SHORTCUT_VISIBILITY => Panel::Windows,
            key if WINDOW_BUTTONS[..WINDOW_SHORTCUTS.end].contains(&key) => Panel::Windows,
            key if WINDOW_BUTTONS[TOOL_SHORTCUTS].contains(&key) => Panel::Tools,
            key => Panel::from_key(key.strip_prefix("visible_")?)?,
        };
        Some(Self::Panel(panel))
    }

    pub(crate) fn is_placed(self, layout: &Layout) -> bool {
        match self {
            Self::Logo => layout.logo,
            Self::Panel(panel) if panel.separator() => layout.rows.iter().flatten().any(|panel| panel.separator()),
            Self::Panel(panel) => layout.has(panel),
        }
    }

    pub(crate) fn hidden_by_visibility(self) -> bool {
        match self {
            Self::Panel(panel) => panel.hidden_by_visibility(),
            Self::Logo => !crate::workspace_visibility::shown("visible_logo"),
        }
    }

    pub(crate) fn reveal(self) {
        match self {
            Self::Panel(panel) => panel.reveal(),
            Self::Logo => crate::settings_file::set_flag("visible_logo", true),
        }
    }
}

/// What an editor drag carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moving {
    /// A panel on the toolbar: row, index.
    Item(usize, usize),
    /// A palette tile, onto the toolbar.
    Tile(Tile),
    /// The logo, off the toolbar.
    Logo,
    /// A whole row, by its grip: it swaps places with the row it is dropped on.
    Row(usize),
}

/// An editor drag: what it carries and where the mouse holds it (band px from its top-left).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarDrag {
    pub moving: Moving,
    pub grab: (f32, f32),
}

impl BarDrag {
    pub(crate) fn source_item(&self, layout: &Layout) -> Option<(usize, usize)> {
        match self.moving {
            Moving::Item(row, index) => Some((row, index)),
            Moving::Tile(Tile::Panel(panel)) if !panel.repeats() && panel.hidden_by_visibility() => {
                layout.rows.iter().enumerate().find_map(|(row, panels)| {
                    panels.iter().position(|&item| item == panel).map(|index| (row, index))
                })
            }
            _ => None,
        }
    }
}

/// Where a drag would land.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// Before item `idx` of row `row` (the dragged item left out of the count).
    Insert { row: usize, idx: usize },
    /// Off the toolbar (onto the palette).
    Remove,
    /// Nowhere: the drag is let go.
    Nothing,
}

/// Where a drag released at band point (x, y) lands, the palette from `palette_top` down to `palette_bottom`.
pub fn drop_at(b: &Bar, width: f32, d: &BarDrag, (x, y): (f32, f32), palette: (f32, f32), vintage: bool) -> Target {
    let l = &b.layout;
    if (0.0..l.band_h()).contains(&y) {
        let row = ((y / ROW_H) as usize).min(l.rows.len().saturating_sub(1));
        if let Moving::Row(_) = d.moving {
            return Target::Insert { row, idx: 0 };
        }
        let skip = d.source_item(l);
        // Use the stored slot index because some saved entries have no visible editor tile.
        let next = if x >= width - crate::views::toolbar::MORE_W {
            None // The edge also reaches the end of an overflowing row.
        } else {
            place(l, width, b.editing, if vintage { Spacing::Vintage } else { b.spacing }).into_iter().find(|p| p.row == row
                && Some((row, p.idx)) != skip && x <= p.x + p.w / 2.0)
        };
        let slot = next.map_or(l.rows[row].len(), |p| p.idx);
        let idx = slot - usize::from(skip.is_some_and(|(r, i)| r == row && i < slot));
        return Target::Insert { row, idx };
    }
    if (palette.0..palette.1).contains(&y) {
        return Target::Remove;
    }
    Target::Nothing
}

/// Applies drag `d` dropped at `to`; whether the layout changed.
pub fn apply(l: &mut Layout, d: &BarDrag, to: Target) -> bool {
    let before = l.clone();
    match (d.moving, to) {
        (Moving::Item(r, i), Target::Insert { row, idx }) if i < l.rows.get(r).map_or(0, Vec::len) => {
            let p = l.rows[r].remove(i);
            let idx = idx.min(l.rows[row].len());
            l.rows[row].insert(idx, p);
        }
        (Moving::Item(r, i), Target::Remove) if i < l.rows.get(r).map_or(0, Vec::len) => {
            l.rows[r].remove(i);
        }
        (Moving::Tile(Tile::Panel(panel)), Target::Insert { row, idx }) => {
            if let Some((old_row, old_index)) = d.source_item(l) {
                l.rows[old_row].remove(old_index);
            } else if !panel.repeats() && l.has(panel) {
                return false;
            }
            let index = idx.min(l.rows[row].len());
            l.rows[row].insert(index, panel);
        }
        (Moving::Tile(Tile::Logo), Target::Insert { .. }) => l.logo = true,
        (Moving::Logo, Target::Remove) => l.logo = false,
        (Moving::Row(r), Target::Insert { row, .. }) if r < l.rows.len() => l.rows.swap(r, row),
        _ => {}
    }
    *l != before
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_preset_tiles_visible_panels() {
        let layout = Layout::classic();
        assert!(natural_width(&layout, false, Spacing::Whole) >= 1136.0);
        assert_eq!((layout.band_h(), layout.logo), (83.0, true));
        let panels = place(&layout, 1920.0, false, Spacing::Whole);
        for row in 0..layout.rows.len() {
            let placed: Vec<_> = panels.iter().filter(|panel| panel.row == row).collect();
            assert_eq!(placed[0].x, 0.0);
            for pair in placed.windows(2) {
                assert_eq!(pair[0].x + pair[0].w, pair[1].x);
            }
        }
        assert!(panels.iter().any(|p| p.panel == Panel::Transport && p.row == 0));
        assert!(panels.iter().any(|p| p.panel == Panel::Menu && p.row == 1));
    }

    #[test]
    fn movable_panel_and_separator_padding() {
        let layout = Layout::parse(
            "version=2\nrow=menu separator-small time separator-large recording separator-small space",
        ).unwrap();
        assert_eq!(Layout::parse(&layout.text()), Some(layout.clone()));
        for spacing in [Spacing::Whole, Spacing::Vintage, Spacing::Tight] {
            let placed = place(&layout, 1920.0, true, spacing);
            assert_eq!((placed[1].w, placed[3].w, placed[5].w), (8.0, 18.0, 8.0));
            for (index, first, last) in [(0, 4.0, 296.0), (2, 745.0, 873.0), (4, 580.0, 742.0)] {
                let p = placed[index];
                let (_, left, right) = p.panel.home();
                let (first, last, pad) = match spacing {
                    Spacing::Whole => (left, right, 0.0),
                    Spacing::Vintage => (left, right, PANEL_PAD),
                    Spacing::Tight => (first, last, PANEL_PAD),
                };
                assert_eq!(p.at().x(first) - p.x, pad, "{spacing:?}");
                assert_eq!(p.x + p.w - p.at().x(last), pad, "{spacing:?}");
            }
        }
    }

    /// The Tap key widens the transport to the left of the tempo, which stays next to the time display.
    #[test]
    fn tap_key_stands_before_the_tempo() {
        let layout = Layout { rows: vec![vec![Panel::Transport, Panel::Time]], logo: false };
        let at = |layout: &Layout| {
            let p = place(layout, 1920.0, false, Spacing::Whole);
            (p[0].at().x(575.0), p[1].at().x(743.0), p[0].w)
        };
        let (tempo, time, w) = at(&layout);
        assert_eq!((tempo, time, w), (196.0 + TRANSPORT_TAPPER_WIDTH, 196.0 + TRANSPORT_TAPPER_WIDTH, 196.0 + TRANSPORT_TAPPER_WIDTH));
        // The Tools panel has its own.
        let tools = Layout { rows: vec![vec![Panel::Transport, Panel::Time, Panel::Tools]], logo: false };
        assert_eq!(at(&tools), (196.0, 196.0, 196.0));
    }

    /// Layouts saved while the utility buttons always came before the window buttons keep that picture; since then
    /// their order is the user's.
    #[test]
    fn saved_layouts_keep_their_picture() {
        let old = "version=2; row=caption menu windows utilities flex transport time recording flex volume pitch snap pattern cpu ai update feedback hint; logo=0";
        assert_eq!(Layout::parse(old), Some(Layout::single_row()));
        let old = "version=2; row=caption menu transport recording time volume pitch snap pattern windows utilities cpu ai update feedback hint; logo=0";
        assert_eq!(Layout::parse(old), Some(Layout::uncentred()));
        let own = Layout::parse("version=3; row=windows utilities; logo=0").unwrap();
        assert_eq!(own.rows[0], [Panel::Windows, Panel::Utilities]);
    }

    #[test]
    fn text_round_trip() {
        for p in &PRESETS {
            let l = p.layout();
            assert_eq!(Layout::parse(&l.text()), Some(l.clone()), "{}", p.name);
            assert_eq!(Layout::parse(&l.text().replace('\n', "; ")), Some(l), "{}", p.name);
        }
        // Unknown panels and keys are skipped, second copies and a third row dropped; spaces repeat.
        let l = Layout::parse("version=2\nname=x\nrow=menu wobble hint space space menu\nrow=time\nrow=cpu\nlogo=0").expect("a layout");
        assert_eq!(l, Layout { rows: vec![vec![Panel::Menu, Panel::Hint, Panel::Space, Panel::Space], vec![Panel::Time]], logo: false });
        assert_eq!(Layout::parse("logo=1"), None);
    }

    /// Every factory preset holds each panel once at most and fits its rows; the names are Lemon Studio's own.
    #[test]
    fn presets_are_valid() {
        for p in &PRESETS {
            let l = p.layout();
            assert!((1..=MAX_ROWS).contains(&l.rows.len()), "{}", p.name);
            assert_eq!(Layout::parse(&l.text()).as_ref(), Some(&l), "{}: no copies", p.name);
            assert!(!p.name.contains("FL") && !p.name.contains("Studio"), "{}", p.name);
        }
        assert_eq!(PRESETS.iter().filter(|p| p.rows.len() == 1).count(), 2);
    }

    /// Flexible spaces share the band left over (the logo's room excepted when it shows), in whole px.
    #[test]
    fn flexible_spaces_share_the_rest() {
        let l = PRESETS[7].layout();
        let p = place(&l, 1920.0, false, Spacing::Whole);
        let flex: Vec<&Placed> = p.iter().filter(|p| p.panel == Panel::Flex).collect();
        let natural = natural_width(&l, false, Spacing::Whole);
        assert_eq!(flex.len(), 2);
        assert_eq!(flex[0].w, ((1920.0 - natural) / 2.0).floor());
        assert_eq!(flex[0].w, flex[1].w);
        let last = p.last().expect("caption");
        assert!(last.x + last.w <= 1920.0 && last.x + last.w > 1918.0, "{last:?}");
        // Too narrow: nothing to share.
        assert!(place(&l, 900.0, false, Spacing::Whole).iter().filter(|p| p.panel == Panel::Flex).all(|p| p.w == 0.0));
    }

    /// Dragging moves a panel within and between rows, takes it off onto the palette and puts a tile back.
    #[test]
    fn drops_move_remove_and_add() {
        let mut b = Bar { layout: Layout::classic(), editing: true, ..Bar::default() };
        let palette = (b.layout.band_h(), 400.0);
        let original_len = b.layout.rows[0].len();
        // The hint panel (row 1, second) dropped right of the transport: after it.
        let d = BarDrag { moving: Moving::Item(0, 1), grab: (5.0, 5.0) };
        let right_of_transport = place(&b.layout, 1920.0, true, Spacing::Whole).iter()
            .find(|panel| panel.panel == Panel::Transport).map(|panel| panel.x + panel.w).unwrap();
        let to = drop_at(&b, 1920.0, &d, (right_of_transport, 20.0), palette, false);
        assert_eq!(to, Target::Insert { row: 0, idx: 2 });
        assert!(apply(&mut b.layout, &d, to));
        assert_eq!(&b.layout.rows[0][..3], &[Panel::Caption, Panel::Transport, Panel::Hint]);
        // To row 2's start.
        let d = BarDrag { moving: Moving::Item(0, 2), grab: (5.0, 5.0) };
        let to = drop_at(&b, 1920.0, &d, (12.0, 60.0), palette, false);
        assert_eq!(to, Target::Insert { row: 1, idx: 0 });
        apply(&mut b.layout, &d, to);
        assert_eq!((b.layout.rows[1][0], b.layout.rows[0].len()), (Panel::Hint, original_len - 1));
        // Onto the palette: off the toolbar.
        let d = BarDrag { moving: Moving::Item(1, 0), grab: (5.0, 5.0) };
        assert_eq!(drop_at(&b, 1920.0, &d, (300.0, 200.0), palette, false), Target::Remove);
        apply(&mut b.layout, &d, Target::Remove);
        assert!(!b.layout.has(Panel::Hint));
        // Its tile back at row 1's end; a tile of a panel already there changes nothing.
        let d = BarDrag { moving: Moving::Tile(Tile::Panel(Panel::Hint)), grab: (0.0, 0.0) };
        assert!(apply(&mut b.layout, &d, Target::Insert { row: 0, idx: 99 }));
        assert_eq!(b.layout.rows[0].last(), Some(&Panel::Hint));
        assert!(!apply(&mut b.layout, &d, Target::Insert { row: 1, idx: 0 }));
        // The logo off and on; the rows swapped by a grip; below the palette: nothing.
        assert!(apply(&mut b.layout, &BarDrag { moving: Moving::Logo, grab: (0.0, 0.0) }, Target::Remove) && !b.layout.logo);
        assert!(apply(&mut b.layout, &BarDrag { moving: Moving::Tile(Tile::Logo), grab: (0.0, 0.0) }, Target::Insert { row: 0, idx: 0 }) && b.layout.logo);
        let top = b.layout.rows[0].clone();
        assert!(apply(&mut b.layout, &BarDrag { moving: Moving::Row(0), grab: (0.0, 0.0) }, Target::Insert { row: 1, idx: 0 }));
        assert_eq!(b.layout.rows[1], top);
        assert_eq!(drop_at(&b, 1920.0, &d, (300.0, 500.0), palette, false), Target::Nothing);
    }

    #[test]
    fn rows_come_and_go() {
        let mut l = Layout::classic();
        let panels = l.rows.concat();
        l.set_rows(1);
        assert_eq!(l.rows, vec![panels], "merging rows preserves every panel in order");
        assert_eq!((l.band_h(), l.row_span(0)), (42.0, (0.0, 40.0)));
        l.set_rows(2);
        assert_eq!((l.rows[1].len(), l.band_h(), l.row_span(1)), (0, 83.0, (42.0, 81.0)));
    }
}
