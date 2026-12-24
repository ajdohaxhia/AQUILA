// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Profile-local layouts for the Playlist and Piano Roll title bars.

use crate::app::{Action, App, State, Ui, Win};
use crate::playlist::{Cmd, PItem, Popup};
use os_ui::{Font, Rect};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Playlist,
    Piano,
}

pub const PLAYLIST_VISIBILITY: &str = "visible_playlist-toolbar-edit";
pub const PIANO_VISIBILITY: &str = "visible_piano-toolbar-edit";

impl Kind {
    pub fn win(self) -> Win {
        match self {
            Self::Playlist => Win::Playlist,
            Self::Piano => Win::PianoRoll,
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Playlist => 0,
            Self::Piano => 1,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Playlist => "playlist_toolbar_layout",
            Self::Piano => "piano_toolbar_layout",
        }
    }

    fn edit_visible(self) -> bool {
        crate::workspace_visibility::shown(match self {
            Self::Playlist => PLAYLIST_VISIBILITY,
            Self::Piano => PIANO_VISIBILITY,
        })
    }

    // Aero groups the title with the menu. A saved custom layout always takes precedence.
    fn display_defaults(self, aero: bool) -> &'static [Module] {
        use Module::*;
        if aero && self == Self::Playlist {
            &[Menu, Arrangement, EditTools, Snap, Comp, Arranger, Clips, Space, Solo]
        } else {
            self.defaults()
        }
    }

    fn defaults(self) -> &'static [Module] {
        use Module::*;
        match self {
            Self::Playlist => &[
                Menu,
                Snap,
                Comp,
                Arranger,
                Clips,
                Arrangement,
                Space,
                EditTools,
                Solo,
            ],
            Self::Piano => &[
                Menu,
                Snap,
                Scale,
                Chords,
                EditTools,
                Audition,
                Zoom,
                PlacePattern,
                Target,
            ],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Module {
    Menu,
    Snap,
    Comp,
    Arranger,
    Clips,
    Arrangement,
    EditTools,
    Solo,
    Scale,
    Chords,
    Audition,
    Zoom,
    PlacePattern,
    Target,
    Space,
    Separator,
}

impl Module {
    fn label(self) -> &'static str {
        match self {
            Self::Menu => "Options",
            Self::Snap => "Snap",
            Self::Comp => "Comp",
            Self::Arranger => "Arranger",
            Self::Clips => "Clips",
            Self::Arrangement => "Arrangement",
            Self::EditTools => "Editing tools",
            Self::Solo => "Solo selected tracks",
            Self::Scale => "Key and scale",
            Self::Chords => "Chords",
            Self::Audition => "Mute and playback",
            Self::Zoom => "Zoom",
            Self::PlacePattern => "Place pattern",
            Self::Target => "Target channel",
            Self::Space => "Space",
            Self::Separator => "Separator",
        }
    }

    fn decoration(self) -> bool {
        matches!(self, Self::Space | Self::Separator)
    }
}

const MAX_DECORATIONS: usize = 24;

fn load(kind: Kind) -> Vec<Module> {
    let defaults = kind.defaults();
    let Some(text) = crate::settings_file::get(kind.key()) else {
        return defaults.to_vec();
    };
    let mut result = Vec::new();
    let mut decorations = 0;
    for label in text.split(',') {
        let Some(module) = defaults
            .iter()
            .copied()
            .chain([Module::Space, Module::Separator])
            .find(|module| module.label() == label)
        else {
            continue;
        };
        if module.decoration() {
            if decorations >= MAX_DECORATIONS {
                continue;
            }
            decorations += 1;
        } else if result.contains(&module) {
            continue;
        }
        result.push(module);
    }
    for module in defaults
        .iter()
        .copied()
        .filter(|module| !module.decoration())
    {
        if !result.contains(&module) {
            result.push(module);
        }
    }
    result
}

#[derive(Debug)]
struct Edit {
    kind: Kind,
    modules: Vec<Module>,
    caret: Option<(usize, bool)>,
}

pub struct Layouts {
    saved: [Vec<Module>; 2],
    offset: [f32; 2],
    edit: Option<Edit>,
}

impl Layouts {
    pub fn load() -> Self {
        Self {
            saved: [load(Kind::Playlist), load(Kind::Piano)],
            offset: [0.0; 2],
            edit: None,
        }
    }

    fn draft(&self, kind: Kind) -> Option<&Edit> {
        self.edit.as_ref().filter(|edit| edit.kind == kind)
    }

    pub fn editing(&self, kind: Kind) -> bool {
        self.draft(kind).is_some()
    }

    fn display(&self, kind: Kind, aero: bool) -> &[Module] {
        let modules = self.modules(kind);
        if !self.editing(kind) && modules == kind.defaults() {
            kind.display_defaults(aero)
        } else {
            modules
        }
    }

    pub fn modules(&self, kind: Kind) -> &[Module] {
        self.draft(kind)
            .map_or(&self.saved[kind.index()], |edit| &edit.modules)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hit {
    Area,
    Item(usize),
    Scroll(f32),
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Command {
    Edit,
    Done,
    Cancel,
    Reset,
    Insert(usize, Module),
    Remove(usize),
    Move(usize, usize),
}

pub fn context(app: &mut App) -> bool {
    let (x, y) = app.mouse;
    let Some(hit) = app.top_hit(x, y) else {
        return false;
    };
    let kind = match hit.win {
        Some(Win::Playlist) => Kind::Playlist,
        Some(Win::PianoRoll) => Kind::Piano,
        _ => return false,
    };
    let editing = app.state.editor_toolbars.editing(kind);
    if (!editing
        && (!kind.edit_visible()
            || matches!(hit.action, Action::PianoTarget | Action::PianoSnapMenu)))
        || matches!(
            hit.action,
            Action::CloseWin(_)
                | Action::MinWin(_)
                | Action::MaxWin(_)
                | Action::DetachWin(_)
                | Action::WinResize(..)
        )
        || !app.hits.iter().any(|target| {
            target.action == Action::WinDrag(kind.win()) && target.rect.contains(x, y)
        })
    {
        return false;
    }
    let cmd = |label, choice| PItem::new(label, Cmd::EditorToolbar(kind, choice));
    let items = if editing {
        let modules = app.state.editor_toolbars.modules(kind);
        let index = match hit.action {
            Action::EditorToolbar(_, Hit::Item(index)) => Some(index),
            _ => None,
        };
        let insert = index.map_or(modules.len(), |index| index + 1);
        let mut items = Vec::new();
        if let Some(i) = index {
            if i > 0 {
                items.push(cmd("Move left", Command::Move(i, i - 1)));
            }
            if i + 1 < modules.len() {
                items.push(cmd("Move right", Command::Move(i, i + 1)));
            }
            if modules.get(i).is_some_and(|module| module.decoration()) {
                items.push(cmd("Remove", Command::Remove(i)));
            }
        }
        if modules.iter().filter(|module| module.decoration()).count() < MAX_DECORATIONS {
            items.push(cmd("Add space", Command::Insert(insert, Module::Space)));
            items.push(cmd(
                "Add separator",
                Command::Insert(insert, Module::Separator),
            ));
        }
        items.extend([
            cmd("Reset to default", Command::Reset),
            cmd("Done", Command::Done),
            cmd("Cancel", Command::Cancel),
        ]);
        items
    } else {
        vec![cmd("Edit", Command::Edit)]
    };
    app.state.playlist.popup = Some(Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
        cascade: Vec::new(),
    });
    app.invalidate();
    true
}

/// A draft is saved only with Done. Cancel and Escape restore the active profile layout.
pub fn run(app: &mut App, kind: Kind, command: Command) {
    let aero = app.state.fl_aero;
    let layout = &mut app.state.editor_toolbars;
    if command == Command::Edit {
        if !layout.editing(kind) {
            layout.edit = Some(Edit {
                kind,
                modules: layout.display(kind, aero).to_vec(),
                caret: None,
            });
        }
        layout.offset[kind.index()] = 0.0;
    } else if let Some(edit) = layout.edit.as_mut().filter(|edit| edit.kind == kind) {
        match command {
            Command::Edit => unreachable!(),
            Command::Cancel | Command::Done => {
                let mut edit = layout.edit.take().unwrap();
                if command == Command::Done {
                    // Saving the untouched factory layout must not reorder other themes.
                    if aero && edit.modules == kind.display_defaults(true) {
                        edit.modules = kind.defaults().to_vec();
                    }
                    let value = edit
                        .modules
                        .iter()
                        .map(|module| module.label())
                        .collect::<Vec<_>>()
                        .join(",");
                    crate::settings_file::write(kind.key(), &value);
                    layout.saved[kind.index()] = edit.modules;
                }
                layout.offset[kind.index()] = 0.0;
            }
            Command::Reset => {
                edit.modules = kind.display_defaults(aero).to_vec();
                layout.offset[kind.index()] = 0.0;
            }
            Command::Insert(index, module) => {
                edit.modules.insert(index.min(edit.modules.len()), module)
            }
            Command::Remove(index) => {
                edit.modules.remove(index);
            }
            Command::Move(from, to) => {
                let module = edit.modules.remove(from);
                edit.modules.insert(to, module);
            }
        }
    }
    app.invalidate();
}

pub fn cancel(app: &mut App) -> bool {
    if let Some(edit) = &app.state.editor_toolbars.edit {
        run(app, edit.kind, Command::Cancel);
        true
    } else {
        false
    }
}

fn destination(app: &App, kind: Kind) -> Option<(usize, bool)> {
    let (x, y) = app.mouse;
    let area = Action::EditorToolbar(kind, Hit::Area);
    if !app
        .hits
        .iter()
        .any(|hit| hit.action == area && hit.rect.contains(x, y))
    {
        return None;
    }
    if !matches!(app.top_hit(x, y)?.action, Action::EditorToolbar(k, Hit::Area | Hit::Item(_)) if k == kind)
    {
        return None;
    }
    let mut last = None;
    for hit in &app.hits {
        if let Action::EditorToolbar(k, Hit::Item(index)) = hit.action
            && k == kind
            && !hit.rect.is_empty()
        {
            if x < hit.rect.cx() {
                return Some((index, false));
            }
            last = Some((index, true));
        }
    }
    last
}

pub fn motion(app: &mut App, kind: Kind) {
    let caret = destination(app, kind);
    if let Some(edit) = app
        .state
        .editor_toolbars
        .edit
        .as_mut()
        .filter(|edit| edit.kind == kind)
        && edit.caret != caret
    {
        edit.caret = caret;
        app.damage_win(kind.win());
    }
}

pub fn drop_module(app: &mut App, kind: Kind, from: usize) {
    let target = destination(app, kind);
    if let Some(edit) = app
        .state
        .editor_toolbars
        .edit
        .as_mut()
        .filter(|edit| edit.kind == kind)
    {
        edit.caret = None;
        if let Some((index, after)) = target {
            let slot = index + usize::from(after);
            let to = slot - usize::from(slot > from);
            if to != from {
                run(app, kind, Command::Move(from, to));
                return;
            }
        }
    }
    app.damage_win(kind.win());
}

pub fn click(app: &mut App, kind: Kind, hit: Hit) {
    match hit {
        Hit::Area => {}
        Hit::Done => run(app, kind, Command::Done),
        Hit::Scroll(offset) => {
            app.state.editor_toolbars.offset[kind.index()] = offset;
            app.damage_win(kind.win());
        }
        Hit::Item(index) => {
            app.drag = Some(crate::app::Drag::EditorToolbar(kind, index));
        }
    }
}

const DONE_WIDTH: f32 = 44.0;
const ARROW_WIDTH: f32 = 17.0;

impl Layouts {
    /// Whether the user arranged this bar, or is doing so.
    pub fn customized(&self, kind: Kind) -> bool {
        self.editing(kind) || self.modules(kind) != kind.defaults()
    }
}

pub fn capacity(state: &State, kind: Kind, bounds: Rect) -> f32 {
    (bounds.w
        - if state.editor_toolbars.editing(kind) {
            DONE_WIDTH
        } else {
            0.0
        })
    .max(0.0)
}

fn module_width(module: Module, editing: bool, width: impl Fn(Module) -> f32) -> f32 {
    match module {
        Module::Space => 24.0,
        Module::Separator => 7.0,
        _ => {
            let width = width(module);
            if width == 0.0 && editing { 74.0 } else { width }
        }
    }
}

pub fn row_width(state: &State, kind: Kind, gap: f32, width: impl Fn(Module) -> f32) -> f32 {
    let editing = state.editor_toolbars.editing(kind);
    let mut count = 0;
    let sum = state
        .editor_toolbars
        .modules(kind)
        .iter()
        .copied()
        .map(|module| {
            let w = module_width(module, editing, &width);
            count += usize::from(w > 0.0);
            w
        })
        .sum::<f32>();
    sum + gap * count.saturating_sub(1) as f32
}

/// Draw and clip the same rectangles for paint and pointer input, including detached windows.
pub fn paint(
    ui: &mut Ui,
    state: &State,
    kind: Kind,
    bounds: Rect,
    gap: f32,
    width: impl Fn(Module) -> f32,
    mut controls: impl FnMut(&mut Ui, Module, Rect),
) {
    let edit = state.editor_toolbars.draft(kind);
    let capacity = capacity(state, kind, bounds);
    let total = row_width(state, kind, gap, &width);
    let scrolling = total > capacity && capacity > 2.0 * ARROW_WIDTH;
    let arrow = if scrolling { ARROW_WIDTH } else { 0.0 };
    let area = Rect::new(
        bounds.x + arrow,
        bounds.y,
        (capacity - 2.0 * arrow).max(0.0),
        bounds.h,
    );
    let max_offset = (total - area.w).max(0.0);
    let offset = if scrolling {
        state.editor_toolbars.offset[kind.index()].min(max_offset)
    } else {
        0.0
    };

    if edit.is_some() {
        ui.hit(
            area,
            Action::EditorToolbar(kind, Hit::Area),
            "Drag modules · right-click for spaces and separators",
        );
    }
    let mut x = area.x - offset;
    let mut caret = None;
    ui.c.push_clip(area);
    ui.clip_hit_rect(area, |ui| {
        for (index, module) in state
            .editor_toolbars
            .display(kind, state.fl_aero)
            .iter()
            .copied()
            .enumerate()
        {
            let w = module_width(module, edit.is_some(), &width);
            if w == 0.0 {
                continue;
            }
            let rect = Rect::new(x, area.y, w, area.h);
            x = rect.right() + gap;
            if rect.intersect(&area).is_empty() {
                continue;
            }
            if module == Module::Separator {
                ui.c.line(
                    rect.cx(),
                    rect.y + 3.0,
                    rect.cx(),
                    rect.bottom() - 3.0,
                    1.0,
                    ui.t.text_faint,
                );
            } else if module != Module::Space {
                let mark = ui.mark();
                if width(module) > 0.0 {
                    controls(ui, module, rect);
                } else {
                    ui.c.text_center(Font::new(10), rect, ui.t.text_dim, module.label());
                }
                if edit.is_some() {
                    ui.forget(mark);
                }
            }
            if let Some(edit) = edit {
                let hovered = ui.hit(
                    rect,
                    Action::EditorToolbar(kind, Hit::Item(index)),
                    module.label(),
                );
                ui.c.stroke_rrect(
                    rect.inset(0.5),
                    3.0,
                    1.0,
                    if hovered {
                        ui.t.accent
                    } else {
                        ui.t.text_faint
                    },
                );
                if module == Module::Space {
                    ui.c.text_center(Font::new(9), rect, ui.t.text_dim, "Space");
                }
                if let Some((at, after)) = edit.caret
                    && index == at
                {
                    caret = Some(if after {
                        rect.right() + 1.5
                    } else {
                        rect.x - 1.5
                    });
                }
            }
        }
    });
    if let Some(caret) = caret {
        let x = caret.clamp(area.x + 1.0, (area.right() - 1.0).max(area.x + 1.0));
        ui.c.line(x, area.y, x, area.bottom(), 2.0, ui.t.accent);
    }
    ui.c.pop_clip();

    if scrolling {
        let step = (area.w * 0.65).max(28.0);
        use os_ui::kit::{Dir, State, flat_button, triangle};
        for (x, dest, dir, hint) in [
            (
                bounds.x,
                (offset - step).max(0.0),
                Dir::Left,
                "Scroll toolbar left",
            ),
            (
                area.right(),
                (offset + step).min(max_offset),
                Dir::Right,
                "Scroll toolbar right",
            ),
        ] {
            let b = Rect::new(x, bounds.y, arrow, bounds.h);
            let hover = ui.hit(b, Action::EditorToolbar(kind, Hit::Scroll(dest)), hint);
            flat_button(ui.c, ui.t, b, State::hover(hover));
            triangle(
                ui.c,
                b.cx(),
                b.cy(),
                3.0,
                dir,
                if dest != offset {
                    ui.t.text
                } else {
                    ui.t.text_faint
                },
            );
        }
    }
    if edit.is_some() {
        let b = Rect::new(
            bounds.right() - DONE_WIDTH + 3.0,
            bounds.y,
            DONE_WIDTH - 5.0,
            bounds.h,
        );
        let hover = ui.hit(
            b,
            Action::EditorToolbar(kind, Hit::Done),
            "Save toolbar layout",
        );
        ui.c.fill_rrect(b, 3.0, if hover { ui.t.accent } else { ui.t.button_hi });
        ui.c.text_center(
            Font::new(11),
            b,
            if hover { ui.t.sunken } else { ui.t.text },
            "Done",
        );
    }
}
