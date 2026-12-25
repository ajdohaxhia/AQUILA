// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! One window. In the Studio skin the arrangement stays in place and one editor at a time (the mixer, the piano roll or
//! the step sequencer) opens in a pane under it, which a drag of the line between them makes taller. The other skins
//! keep the editors' own windows, as Studio does with "Editors in one window" off; an editor in a native window of its
//! own leaves the pane until it comes back.

use os_ui::Rect;

use crate::app::{State, Win, WinState};
use crate::prefs::Check;

pub(crate) const ONE_WINDOW: Check = Check { key: "studio_one_window", label: "Editors in one window", default: true };
const HEIGHT: &str = "studio_editor_height";
const EDITOR: &str = "studio_editor";

/// The editors that share the pane.
pub(crate) const PANES: [Win; 3] = [Win::Mixer, Win::PianoRoll, Win::ChannelRack];
/// The line between the arrangement and the editor, and how far around it a drag begins.
pub(crate) const LINE: f32 = 1.0;
const GRIP: f32 = 4.0;
/// What the arrangement and the editor keep of the workspace.
const LEAST: (f32, f32) = (170.0, 190.0);

#[derive(Debug, Clone, Default)]
pub struct Dock {
    /// The pane is in use: the windows as they were before it, for when it goes.
    before: Option<[(Rect, bool, bool); 3]>,
    /// The editor's part of the workspace as dragged; 0 before that.
    height: f32,
    /// The editor covers the arrangement.
    pub(crate) wide: bool,
    /// The editor F5 brings back.
    last: Option<Win>,
    /// The part of the song the cycle key marks again (`toggle_cycle`).
    cycle: Option<(u32, u32)>,
}

/// Whether the arrangement and the editors share the main window now.
pub(crate) fn active(s: &State) -> bool {
    s.studio && s.dock.before.is_some() && s.native_view.is_none()
}

fn away(s: &State, w: Win) -> bool {
    s.native_detached.contains(&w) || s.is_detached(w)
}

/// Whether `w` stands in the one window: the arrangement, or an editor in its pane.
pub(crate) fn holds(s: &State, w: Win) -> bool {
    active(s) && (w == Win::Playlist || PANES.contains(&w)) && !away(s, w)
}

/// The editor in the pane.
pub(crate) fn editor(s: &State) -> Option<Win> {
    if !active(s) { return None; }
    s.z.iter().rev().copied().find(|w| PANES.contains(w) && !away(s, *w))
}

/// The user's choice. The tests that look at windows of their own were written before there was one.
fn wanted() -> bool {
    if cfg!(test) { crate::prefs::text(ONE_WINDOW.key).as_deref() == Some("1") } else { crate::prefs::check(&ONE_WINDOW) }
}

/// Before each paint: takes the windows in, or puts them back where they were.
pub(crate) fn settle(s: &mut State) {
    if s.native_view.is_some() { return; }
    let wanted = s.studio && wanted();
    let slots = [Win::Playlist, Win::Mixer, Win::PianoRoll].map(|w| w.slot().expect("a framed window"));
    if !wanted {
        if let Some(before) = s.dock.before.take() {
            for (slot, (rect, maxed, mini)) in slots.into_iter().zip(before) {
                s.wins[slot] = WinState { rect, maxed, mini };
            }
        }
        return;
    }
    if s.dock.before.is_none() {
        s.dock.before = Some(slots.map(|i| (s.wins[i].rect, s.wins[i].maxed, s.wins[i].mini)));
        s.startup_layout_pending = false;
        // Room for a track's name over its keys and its level.
        if s.playlist.row_h == crate::playlist::ROW_H { s.playlist.row_h = 64.0; }
        s.dock.height = crate::prefs::text(HEIGHT).and_then(|v| v.parse().ok()).filter(|v: &f32| v.is_finite()).unwrap_or(0.0);
        let saved = crate::prefs::text(EDITOR).and_then(|v| v.parse::<usize>().ok()).and_then(|i| PANES.get(i).copied());
        s.dock.last = saved;
        // The pane opens with the program only where the user left it open.
        let keep = saved.filter(|w| !away(s, *w));
        s.z.retain(|w| !PANES.contains(w) || Some(*w) == keep);
        if let Some(w) = keep && !s.z.contains(&w) { s.z.insert(0, w); }
    }
    for slot in slots {
        (s.wins[slot].maxed, s.wins[slot].mini) = (true, false);
    }
    if !away(s, Win::Playlist) && !s.z.contains(&Win::Playlist) { s.z.insert(0, Win::Playlist); }
    let front = editor(s);
    let gone: Vec<Win> = PANES.into_iter().filter(|&w| Some(w) != front && !away(s, w)).collect();
    s.z.retain(|w| !gone.contains(w));
    if front.is_none() { s.dock.wide = false; }
}

/// The windows as the other skins left them, for the saved layout.
pub(crate) fn kept(s: &State, slot: usize) -> WinState {
    match (&s.dock.before, slot) {
        (Some(before), 0..=2) => WinState { rect: before[slot].0, maxed: before[slot].1, mini: before[slot].2 },
        _ => s.wins[slot],
    }
}

/// How tall the editor's pane is in a workspace `h` tall.
fn height(s: &State, h: f32) -> f32 {
    let wanted = if s.dock.height > 0.0 { s.dock.height } else { (h * 0.46).round() };
    // The chord panel comes on top of what the notes had.
    let chords = s.piano.harmony.open && editor(s) == Some(Win::PianoRoll);
    let wanted = if chords { wanted.max(s.piano.harmony.dock_height + 320.0) } else { wanted };
    wanted.min(h - LEAST.0).max(LEAST.1.min(h * 0.6)).round()
}

/// Where `w` stands in the one window.
pub(crate) fn rect(s: &State, w: Win) -> Option<Rect> {
    if !holds(s, w) { return None; }
    let work = s.work_rect();
    let editor = editor(s);
    if w == Win::Playlist {
        let h = editor.map_or(0.0, |_| if s.dock.wide { work.h } else { height(s, work.h) + LINE });
        return Some(Rect::new(work.x, work.y, work.w, (work.h - h).max(0.0)));
    }
    (editor == Some(w)).then(|| {
        let h = if s.dock.wide { work.h } else { height(s, work.h) };
        Rect::new(work.x, work.bottom() - h, work.w, h)
    }).or(Some(Rect::new(work.x, work.bottom(), work.w, 0.0)))
}

/// Where a drag of the line between the arrangement and the editor begins.
pub(crate) fn grip(s: &State) -> Option<Rect> {
    let pane = rect(s, editor(s)?)?;
    (!s.dock.wide).then(|| Rect::new(pane.x, pane.y - LINE - GRIP / 2.0, pane.w, LINE + GRIP))
}

/// The line follows the mouse at `y`.
pub(crate) fn drag(s: &mut State, y: f32) {
    let work = s.work_rect();
    s.dock.height = (work.bottom() - y).min(work.h - LEAST.0).max(LEAST.1);
}

pub(crate) fn save_height(s: &State) {
    crate::prefs::set_text(HEIGHT, &format!("{:.0}", s.dock.height));
}

/// A double click on the line: the height the pane has at first.
pub(crate) fn reset_height(s: &mut State) {
    s.dock.height = 0.0;
    save_height(s);
}

/// The order the windows are painted and clicked in: those of the one window lie under every other.
pub(crate) fn stack(s: &State) -> Vec<Win> {
    let mut stack = s.z.clone();
    if active(s) {
        stack.sort_by_key(|&w| if !holds(s, w) { 2 } else { u8::from(w != Win::Playlist) });
    }
    stack
}

/// Shows editor `w` in the pane in place of the one there.
pub(crate) fn show(s: &mut State, w: Win) {
    if !PANES.contains(&w) { return; }
    let gone: Vec<Win> = PANES.into_iter().filter(|&o| o != w && !away(s, o)).collect();
    s.z.retain(|o| !gone.contains(o));
    s.dock.last = Some(w);
    remember(Some(w));
}

/// The pane closes; the arrangement takes its room.
pub(crate) fn close(s: &mut State) {
    s.dock.wide = false;
    s.dock.last = editor(s).or(s.dock.last);
    let gone: Vec<Win> = PANES.into_iter().filter(|&o| !away(s, o)).collect();
    s.z.retain(|o| !gone.contains(o));
    remember(None);
}

fn remember(w: Option<Win>) {
    let at = w.and_then(|w| PANES.iter().position(|p| *p == w));
    crate::prefs::set_text(EDITOR, &at.map(|i| i.to_string()).unwrap_or_default());
}

/// The arrangement's own switch: the arrangement alone, or with the editor that was open last.
pub(crate) fn toggle_arrangement(s: &mut State) {
    if s.dock.wide {
        s.dock.wide = false;
    } else if editor(s).is_some() {
        close(s);
    } else {
        s.raise(s.dock.last.unwrap_or(Win::Mixer));
    }
}

impl Dock {
    /// The part of the song that was marked last.
    pub(crate) fn cycle(&self) -> Option<(u32, u32)> {
        self.cycle
    }

    /// Another song has parts of its own.
    pub(crate) fn forget_cycle(&mut self) { self.cycle = None; }
}

/// The cycle key: the marked part of the song repeats, or plays on; the part marked last comes back, else the bars from
/// the song position.
pub(crate) fn toggle_cycle(s: &mut State) {
    if let Some(range) = s.project.playlist_loop.take() {
        s.dock.cycle = Some(range);
        return;
    }
    let bar = s.project.bar_ticks();
    let from = s.playlist.pos / bar.max(1) * bar;
    s.project.playlist_loop = s.dock.cycle.or(Some((from, from + 4 * bar)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Action, App};
    use os_ui::Canvas;

    fn studio() -> (App, Canvas) {
        let mut app = App::new(None);
        crate::prefs::set_check(&ONE_WINDOW, true);
        app.set_design(os_theme::design::Design::Lemon, false);
        let mut c = Canvas::new(1600, 1000, 1.0).unwrap();
        app.paint(&mut c, None);
        (app, c)
    }

    #[test]
    fn a_new_song_does_not_know_the_last_ones_cycle() {
        let (mut app, _) = studio();
        app.state.project.playlist_loop = Some((96, 480));
        toggle_cycle(&mut app.state);
        assert_eq!((app.state.project.playlist_loop, app.state.dock.cycle()), (None, Some((96, 480))));
        app.empty_project();
        assert_eq!(app.state.dock.cycle(), None);
    }

    #[test]
    fn the_editors_share_a_pane_under_the_arrangement() {
        let (mut app, mut c) = studio();
        assert!(active(&app.state));
        assert_eq!(editor(&app.state), None, "the arrangement opens alone");
        let work = app.state.work_rect();
        assert_eq!(app.state.win_rect(Win::Playlist), work);
        for w in PANES {
            app.act(Action::ToggleWin(w));
            app.paint(&mut c, None);
            assert_eq!(editor(&app.state), Some(w));
            assert!(PANES.iter().all(|&o| o == w || !app.state.shown(o)), "one editor at a time");
            let (top, pane) = (app.state.win_rect(Win::Playlist), app.state.win_rect(w));
            assert_eq!((pane.x, pane.right(), pane.bottom()), (work.x, work.right(), work.bottom()));
            assert_eq!(top.bottom() + LINE, pane.y);
        }
        // The same switch closes it.
        app.act(Action::ToggleWin(Win::ChannelRack));
        app.paint(&mut c, None);
        assert_eq!(app.state.win_rect(Win::Playlist), work);
        // F5 brings the last editor back, then the arrangement alone.
        app.act(Action::ToggleWin(Win::Playlist));
        assert_eq!(editor(&app.state), Some(Win::ChannelRack));
        app.act(Action::ToggleWin(Win::Playlist));
        assert_eq!(editor(&app.state), None);
        assert!(app.state.shown(Win::Playlist));
    }

    #[test]
    fn a_drag_of_the_line_keeps_room_for_both() {
        let (mut app, mut c) = studio();
        app.act(Action::ToggleWin(Win::Mixer));
        app.paint(&mut c, None);
        for y in [0.0, 5000.0, 600.0] {
            drag(&mut app.state, y);
            let (top, pane) = (app.state.win_rect(Win::Playlist), app.state.win_rect(Win::Mixer));
            assert!(top.h >= LEAST.0 - 2.0 && pane.h >= LEAST.1, "{y}: {top:?} {pane:?}");
        }
        assert_eq!(app.state.win_rect(Win::Mixer).y, 600.0);
    }

    #[test]
    fn floating_windows_lie_over_the_one_window_whatever_has_focus() {
        let (mut app, _) = studio();
        app.act(Action::ToggleWin(Win::PianoRoll));
        app.state.raise(Win::Tapper);
        app.state.raise(Win::Playlist);
        assert_eq!(app.state.z.last(), Some(&Win::Playlist), "the arrangement has the keys");
        assert_eq!(stack(&app.state), [Win::Playlist, Win::PianoRoll, Win::Tapper]);
    }

    #[test]
    fn other_skins_get_their_windows_back() {
        let mut app = App::new(None);
        crate::prefs::set_check(&ONE_WINDOW, true);
        let slot = Win::Mixer.slot().unwrap();
        app.state.wins[slot] = WinState { rect: Rect::new(300.0, 200.0, 900.0, 600.0), maxed: false, mini: false };
        let mut c = Canvas::new(1600, 1000, 1.0).unwrap();
        app.set_design(os_theme::design::Design::Lemon, false);
        app.paint(&mut c, None);
        assert!(app.state.wins[slot].maxed);
        assert!(!kept(&app.state, slot).maxed);
        app.set_design(os_theme::design::Design::Citrus, false);
        app.paint(&mut c, None);
        assert!(!active(&app.state));
        assert!(!app.state.wins[slot].maxed);
        assert_eq!(app.state.wins[slot].rect.w, 900.0);
    }
}
