// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! What the right button opens in the Studio skin, over the arrangement and in the piano roll: the menu of the clip or
//! the note under it, or of the empty place. It deletes nothing there; in the other skins it stays the original's
//! eraser.

use crate::app::{Action, App, State};
use crate::piano::{self, Tool};
use crate::piano_tools::{self, NCmd};
use crate::playlist::{self as pl, Cmd, Mark, PItem, PlTool, Popup};

/// Whether the key marked "delete" on a Mac's keyboard deletes what is selected: the original has the snap there.
pub(crate) fn backspace_deletes(s: &State) -> bool {
    cfg!(target_os = "macos") && s.studio
}

fn popup(x: f32, y: f32, items: Vec<PItem>) -> Popup {
    Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() }
}

fn when(on: bool, item: PItem) -> PItem {
    if on { item } else { item.off() }
}

/// The right button over the arrangement, on clip `hit` or on an empty place. `false`: the tool in hand has its own use
/// for it.
pub(crate) fn arrangement(app: &mut App, hit: Option<usize>) -> bool {
    let (x, y) = app.mouse;
    let s = &mut app.state;
    if !s.studio || s.playlist.tool == PlTool::Zoom { return false; }
    let menu = if let Some(i) = hit {
        if !s.playlist.sel.contains(&i) { s.playlist.sel = pl::with_groups(s, vec![i]); }
        s.playlist.last_clip = None;
        clip(s, i, x, y)
    } else {
        popup(x, y, vec![
            when(!s.playlist.clipboard.is_empty(), PItem::new("Paste", Cmd::Paste).key("Ctrl+V")),
            when(!pl::clips(s).is_empty(), PItem::new("Select all", Cmd::SelectAll).key("Ctrl+A")),
        ])
    };
    s.playlist.popup = Some(menu);
    app.invalidate();
    true
}

/// A clip's menu: what acts on every selected one, then its own.
fn clip(s: &State, i: usize, x: f32, y: f32) -> Popup {
    let locked = pl::clips(s)[i].position_locked;
    let mut items = vec![
        when(!locked, PItem::new("Cut", Cmd::Cut).key("Ctrl+X")),
        PItem::new("Copy", Cmd::Copy).key("Ctrl+C"),
        PItem::new("Duplicate", Cmd::Duplicate).key("Ctrl+B"),
        when(!locked, PItem::new("Delete", Cmd::Delete).key("Del")),
        PItem::sep(),
    ];
    let several = s.playlist.sel.len() > 1;
    // What it is, the pointer on it says; it is deleted above.
    items.extend(pl::clip_menu(s, i, x, y).items.into_iter().skip_while(|item| item.head).filter(|item| item.cmd != Cmd::ClipDelete(i)).map(|mut item| {
        if several && item.cmd == Cmd::ClipMute(i) { item.cmd = Cmd::Mute(!pl::clips(s)[i].muted); }
        item
    }));
    // The line that was before it.
    items.dedup_by(|b, a| a.sep && b.sep);
    popup(x, y, items)
}

/// The right button in the piano roll, on a note or on an empty place. `false`: a held key, the tool in hand or the
/// stretch mode has its own use for it.
pub(crate) fn notes(app: &mut App, hit: &Action) -> bool {
    let (x, y) = app.mouse;
    let s = &app.state;
    let empty = *hit == Action::PianoGrid;
    if !s.studio || app.ctrl || app.alt || s.piano.tool == Tool::Zoom || (empty && s.piano.stretch) { return false; }
    if empty && app.ghost_row_at(x, y).is_some() {
        // Another channel's note: a double click goes to that channel.
        app.ghost_double(x, y);
        return true;
    }
    let s = &mut app.state;
    // The rows of this menu are keys of the piano roll, which the lane below takes while its events have the focus.
    s.piano.event_focus = false;
    let menu = if let Action::PianoNote(i) = *hit {
        let channel = piano::channel(s);
        if !s.piano.selection(s.pattern, channel).contains(&i) && let Some(channel) = channel {
            let picked = crate::note_groups::with_groups(&piano::notes(s), vec![i]);
            let pattern = s.pattern;
            s.piano.select_notes(pattern, channel, picked);
        }
        note(s, i, x, y)
    } else {
        popup(x, y, vec![
            when(!s.piano.clipboard.is_empty(), press("Paste", "v", true, false, "Ctrl+V")),
            when(!piano::notes(s).is_empty(), press("Select all", "a", true, false, "Ctrl+A")),
        ])
    };
    s.playlist.popup = Some(menu);
    app.invalidate();
    true
}

/// A key of the piano roll as a menu's row.
fn press(label: &'static str, key: &'static str, ctrl: bool, shift: bool, shortcut: &'static str) -> PItem {
    PItem::new(label, Cmd::Piano(NCmd::MenuKey(key, ctrl, shift, false))).key(shortcut)
}

/// The menu of the selected notes, note `i` among them.
fn note(s: &State, i: usize, x: f32, y: f32) -> Popup {
    let row = |label: &'static str, cmd: NCmd| PItem::new(label, Cmd::Piano(cmd));
    let muted = piano::notes(s).get(i).is_some_and(|n| n.muted());
    popup(x, y, vec![
        press("Cut", "x", true, false, "Ctrl+X"),
        press("Copy", "c", true, false, "Ctrl+C"),
        row("Duplicate", NCmd::Duplicate).key("Ctrl+B"),
        press("Delete", "Delete", false, false, "Del"),
        PItem::sep(),
        row("Muted", NCmd::Mute(!muted)).mark(Mark::Check(muted)),
        row("Quick quantize", NCmd::Quantize { strength: 100, starts_only: false }),
        row("Quick legato", NCmd::Legato).key("Ctrl+L"),
        row("Glue", NCmd::Glue).key("Ctrl+G"),
        row("Quick chop", NCmd::QuickChop).key("Ctrl+U"),
        PItem::sub("Transpose", vec![
            press("Octave up", "Up", true, false, "Ctrl+Up"),
            press("Octave down", "Down", true, false, "Ctrl+Down"),
            press("Transpose up", "Up", false, true, "Shift+Up"),
            press("Transpose down", "Down", false, true, "Shift+Down"),
        ]),
        PItem::sub("Functions", piano_tools::tools_menu(s, x, y).items),
        PItem::sep(),
        row("Note color...", NCmd::NoteColorMenu),
        row("Note properties...", NCmd::Properties(i)),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Win;
    use os_model::{Clip, ClipSource};
    use os_theme::design::Design;
    use os_ui::Canvas;
    use winit::keyboard::{Key, NamedKey};

    fn app(design: Design, win: Win) -> (App, Canvas) {
        let mut app = App::new(None);
        app.set_design(design, false);
        app.state.z = vec![win];
        app.state.wins[win.slot().unwrap()].maxed = true;
        let mut c = Canvas::new(1500, 900, 1.0).unwrap();
        app.paint(&mut c, None);
        (app, c)
    }

    /// Three clips side by side on the first track.
    fn song(design: Design) -> (App, Canvas) {
        let (mut app, mut c) = app(design, Win::Playlist);
        let bar = app.state.project.bar_ticks();
        for n in 0..3 { pl::arr_mut(&mut app.state).clips.push(Clip::new(2 * n * bar, bar, 0, ClipSource::Pattern(1))); }
        app.paint(&mut c, None);
        (app, c)
    }

    /// A place in clip `i`'s body, clear of its handles.
    fn body(app: &App, i: usize) -> (f32, f32) {
        let r = pl::PGeom::new(&app.state, app.pl_grid().unwrap()).clip_rect(&pl::clips(&app.state)[i]);
        (r.x + r.w * 0.25, r.y + r.h * 0.6)
    }

    /// Two notes of the first channel.
    fn part(design: Design) -> (App, Canvas) {
        let (mut app, mut c) = app(design, Win::PianoRoll);
        let channel = piano::channel(&app.state).expect("a channel");
        for (at, key) in [(0, 60), (96, 62)] {
            let i = piano::add_note(&mut app.state, channel, at, key);
            piano::pattern_mut(&mut app.state).notes[i].length = 48;
        }
        app.state.piano.clear_notes_selection();
        app.paint(&mut c, None);
        (app, c)
    }

    fn middle(app: &App, i: usize) -> (f32, f32) {
        let r = app.piano_geom().unwrap().note_rect(&piano::notes(&app.state)[i]).unwrap();
        (r.cx(), r.cy())
    }

    /// A press of the right button at `from`, dragged to `to`.
    fn right(app: &mut App, from: (f32, f32), to: (f32, f32)) {
        app.mouse_move(from.0, from.1);
        app.mouse_down_right();
        app.mouse_move(to.0, to.1);
        app.right_down = false;
        app.mouse_up();
    }

    fn labels(app: &App) -> Vec<String> {
        app.state.playlist.popup.as_ref().map_or(Vec::new(), |p| p.items.iter().filter(|i| !i.sep).map(|i| i.label.to_string()).collect())
    }

    fn choose(app: &mut App, label: &str) {
        let item = app.state.playlist.popup.take().unwrap().items.into_iter().find(|i| i.label == label).unwrap();
        assert!(item.enabled, "{label}");
        pl::run(app, item.cmd);
    }

    const FIRST: [&str; 4] = ["Cut", "Copy", "Duplicate", "Delete"];

    /// The rows of a note's menu are about the notes, also when the lane below was the last thing worked on.
    #[test]
    fn a_notes_menu_leaves_the_lane_below_alone() {
        let (mut app, _) = part(Design::Lemon);
        let channel = piano::channel(&app.state).unwrap();
        let point = os_model::ControlPoint::new(0, channel, os_model::ControlPoint::MODULATION, 100);
        piano::pattern_mut(&mut app.state).controls.push(point);
        app.state.piano.event_focus = true;
        let at = middle(&app, 0);
        right(&mut app, at, at);
        choose(&mut app, "Delete");
        assert_eq!(piano::notes(&app.state).len(), 1);
        assert_eq!(piano::pattern_mut(&mut app.state).controls.len(), 1);
    }

    /// In the arrangement an empty place's menu leaves the marked part of the song as it is.
    #[test]
    fn an_empty_places_menu_keeps_the_marked_part() {
        let (mut app, _) = song(Design::Lemon);
        let bar = app.state.project.bar_ticks();
        app.state.project.playlist_loop = Some((0, bar));
        let g = pl::PGeom::new(&app.state, app.pl_grid().unwrap());
        let at = (g.x_of(bar as f32 * 1.5), body(&app, 0).1);
        right(&mut app, at, at);
        assert!(app.state.playlist.popup.is_some());
        assert_eq!(app.state.project.playlist_loop, Some((0, bar)));
    }

    /// With every tool the right button on a clip opens its menu, and dragged over others deletes none.
    #[test]
    fn a_clip_opens_its_menu() {
        for tool in [PlTool::Draw, PlTool::Paint, PlTool::Select, PlTool::Slice, PlTool::Mute, PlTool::Delete] {
            let (mut app, _) = song(Design::Lemon);
            app.state.playlist.tool = tool;
            let (from, to) = (body(&app, 0), body(&app, 2));
            right(&mut app, from, to);
            assert_eq!(pl::clips(&app.state).len(), 3, "{tool:?}");
            assert_eq!(labels(&app)[..4], FIRST, "{tool:?}");
            assert_eq!(labels(&app).iter().filter(|l| *l == "Delete").count(), 1);
            assert_eq!(app.state.playlist.sel, [0], "{tool:?}");
        }
    }

    #[test]
    fn a_clips_menu_acts_on_the_selection_it_is_in() {
        let (mut app, _) = song(Design::Lemon);
        app.state.playlist.tool = PlTool::Paint;
        app.state.playlist.sel = vec![0, 1];
        let at = body(&app, 1);
        right(&mut app, at, at);
        assert_eq!(app.state.playlist.sel, [0, 1]);
        choose(&mut app, "Muted");
        assert_eq!(pl::clips(&app.state).iter().map(|c| c.muted).collect::<Vec<_>>(), [true, true, false]);
        right(&mut app, at, at);
        choose(&mut app, "Delete");
        assert_eq!(pl::clips(&app.state).len(), 1);
        // On one outside it, on that one alone.
        app.state.playlist.sel.clear();
        let at = body(&app, 0);
        right(&mut app, at, at);
        assert_eq!(app.state.playlist.sel, [0]);
    }

    #[test]
    fn an_empty_place_offers_to_paste_and_deletes_nothing_on_the_way() {
        let (mut app, _) = song(Design::Lemon);
        app.state.playlist.tool = PlTool::Paint;
        let (first, last) = (body(&app, 0), body(&app, 2));
        let empty = (body(&app, 1).0 + (last.0 - first.0) / 4.0, first.1);
        right(&mut app, empty, first);
        assert_eq!(pl::clips(&app.state).len(), 3);
        assert_eq!(labels(&app), ["Paste", "Select all"]);
        assert!(!app.state.playlist.popup.as_ref().unwrap().items[0].enabled, "nothing to paste yet");
        choose(&mut app, "Select all");
        pl::run(&mut app, Cmd::Copy);
        // Under the last track too.
        let grid = app.pl_grid().unwrap();
        right(&mut app, (empty.0, grid.bottom() - 4.0), (empty.0, grid.bottom() - 4.0));
        assert_eq!(labels(&app), ["Paste", "Select all"]);
        assert!(app.state.playlist.popup.as_ref().unwrap().items[0].enabled);
    }

    #[test]
    fn a_note_opens_its_menu() {
        for tool in [Tool::Draw, Tool::Paint, Tool::Select, Tool::Slice, Tool::Mute, Tool::Delete] {
            let (mut app, _) = part(Design::Lemon);
            app.state.piano.tool = tool;
            let (from, to) = (middle(&app, 0), middle(&app, 1));
            right(&mut app, from, to);
            assert_eq!(piano::notes(&app.state).len(), 2, "{tool:?}");
            assert_eq!(labels(&app)[..4], FIRST, "{tool:?}");
            let channel = piano::channel(&app.state);
            assert_eq!(app.state.piano.selection(app.state.pattern, channel), [0], "{tool:?}");
        }
        let (mut app, _) = part(Design::Lemon);
        app.state.piano.tool = Tool::Draw;
        let at = middle(&app, 1);
        right(&mut app, at, at);
        choose(&mut app, "Delete");
        assert_eq!(piano::notes(&app.state).iter().map(|n| n.key).collect::<Vec<_>>(), [60]);
        let (empty, other) = ((at.0 + 200.0, at.1), middle(&app, 0));
        right(&mut app, empty, other);
        assert_eq!((labels(&app), piano::notes(&app.state).len()), (vec!["Paste".to_owned(), "Select all".to_owned()], 1));
    }

    /// The other skins keep the original's eraser.
    #[test]
    fn elsewhere_the_right_button_still_deletes() {
        let (mut app, _) = song(Design::Citrus);
        app.state.playlist.tool = PlTool::Paint;
        let (from, to) = (body(&app, 0), body(&app, 2));
        right(&mut app, from, to);
        assert!(pl::clips(&app.state).is_empty() && app.state.playlist.popup.is_none());
        let (mut app, _) = part(Design::Citrus);
        app.state.piano.tool = Tool::Draw;
        let at = middle(&app, 0);
        right(&mut app, at, at);
        assert_eq!(piano::notes(&app.state).len(), 1);
    }

    /// A Mac's delete key deletes what is selected, and only that; it leaves the snap alone.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_macs_delete_key_deletes_the_selection() {
        let back = Key::Named(NamedKey::Backspace);
        let (mut app, _) = song(Design::Lemon);
        let snap = app.state.message.clone();
        app.key(&back, false, false);
        assert_eq!((pl::clips(&app.state).len(), app.state.message.clone()), (3, snap));
        app.state.playlist.sel = vec![1];
        app.key(&back, false, false);
        assert_eq!(pl::clips(&app.state).len(), 2);

        let (mut app, _) = part(Design::Lemon);
        app.key(&back, false, false);
        assert_eq!(piano::notes(&app.state).len(), 2, "with nothing selected it does nothing");
        let channel = piano::channel(&app.state).unwrap();
        let pattern = app.state.pattern;
        app.state.piano.select_notes(pattern, channel, vec![0]);
        app.key(&back, false, false);
        assert_eq!(piano::notes(&app.state).iter().map(|n| n.key).collect::<Vec<_>>(), [62]);
        // In the other skins it stays the snap's key.
        let (mut app, _) = part(Design::Citrus);
        let pattern = app.state.pattern;
        app.state.piano.select_notes(pattern, channel, vec![0]);
        app.key(&back, false, false);
        assert_eq!(piano::notes(&app.state).len(), 2);
    }
}
