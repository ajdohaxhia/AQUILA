// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! What the Studio skin says without a panel of its own for it: what a control does, in a tag beside the pointer that
//! rests on it (or its value while it is turned), and the program's messages, in a note over the workspace.

use std::cell::Cell;
use std::time::{Duration, Instant};

use os_ui::{Color, Font, Rect};

use crate::app::{Action, App, State, Ui};
use crate::prefs::language::Language;

pub(crate) const SHOWN: crate::prefs::Check = crate::prefs::Check { key: "studio_tips", label: "Tags with what controls do", default: true };

/// How long the pointer rests before the tag comes, and how soon after one the next comes at once.
const REST: Duration = Duration::from_millis(650);
const AGAIN: Duration = Duration::from_millis(900);
const WIDTH: f32 = 300.0;
const FONT: Font = Font::new(13);
const LINE: f32 = 15.0;

#[derive(Default)]
pub(crate) struct Tips {
    /// The control under the pointer with its hint, where the pointer stopped and when.
    on: Option<(Action, String, (f32, f32), Instant)>,
    tag: Option<Tag>,
    /// The control that was pressed: whoever uses it needs no tag, until the pointer has been elsewhere.
    pressed: Option<Action>,
    left: Option<Instant>,
    note: Option<Note>,
    /// The message shown last, by its place in memory: the same words again are a new message.
    said: Option<(usize, usize)>,
}

struct Tag {
    text: String,
    at: (f32, f32),
    /// Where it was painted.
    rect: Cell<Rect>,
}

struct Note {
    text: String,
    grave: bool,
    until: Instant,
    rect: Cell<Rect>,
}

/// Actions whose hint is no tag: the canvas, the menus' rows (their words are all there is to say) and text fields.
fn silent(action: &Action) -> bool {
    !crate::app::hover_is_visible(action)
        || matches!(action, Action::PlPopup(_) | Action::PlPopupSub(_) | Action::PlPopupDeep(..) | Action::MenuItem(..) | Action::MenuSub(..)
            | Action::Menu(_) | Action::NewTrack(_) | Action::Settings(crate::views::settings::SAct::Tab(_)) | Action::TextCaret(..) | Action::Step(..) | Action::PianoCommand(crate::piano_tools::NCmd::SessionPart(..)))
}

/// A button of the mouse went down.
pub(crate) fn pressed(app: &mut App) {
    if !app.state.studio { return; }
    app.tips.pressed = app.hover.clone();
    app.tips.on = None;
    hide(app);
    app.tips.left = None;
}

pub(crate) fn tick(app: &mut App) {
    if !app.state.studio || app.state.native_view.is_some() { return; }
    let now = Instant::now();
    message(app, now);

    // While a control is turned, its tag follows its value.
    if app.turning_knob() {
        let text = app.hint.trim().to_string();
        if text.is_empty() { return; }
        if app.tips.tag.as_ref().is_none_or(|tag| tag.text != text) {
            let at = app.tips.tag.as_ref().map_or(app.mouse, |tag| tag.at);
            hide(app);
            show(app, text, at);
        }
        return;
    }
    let busy = app.busy_pointer() || app.state.playlist.popup.is_some() || app.state.menu_open.is_some() || !crate::prefs::check(&SHOWN);
    if app.tips.pressed.is_some() && app.tips.pressed != app.hover { app.tips.pressed = None; }
    let under = app.hover.as_ref().filter(|a| !busy && !silent(a) && app.tips.pressed.is_none() && !app.hint.trim().is_empty());
    let Some(action) = under else {
        app.tips.on = None;
        return hide(app);
    };
    let same = app.tips.on.as_ref().is_some_and(|(on, hint, ..)| on == action && *hint == app.hint);
    if !same {
        let on = (action.clone(), app.hint.to_string(), app.mouse, now);
        app.tips.on = Some(on);
        hide(app);
    }
    if app.tips.tag.is_some() { return; }
    let soon = app.tips.left.is_some_and(|left| now.duration_since(left) < AGAIN);
    let Some((_, hint, at, since)) = &mut app.tips.on else { return };
    if (at.0 - app.mouse.0).hypot(at.1 - app.mouse.1) > 3.0 && !soon {
        (*at, *since) = (app.mouse, now);
        return;
    }
    if now.duration_since(*since) < if soon { Duration::from_millis(120) } else { REST } { return; }
    let (text, at) = (hint.trim().to_string(), app.mouse);
    show(app, text, at);
}

fn show(app: &mut App, text: String, at: (f32, f32)) {
    app.damage_rect(Rect::new(at.0 - WIDTH, at.1 - 90.0, 2.0 * WIDTH + 40.0, 200.0));
    app.tips.tag = Some(Tag { text, at, rect: Cell::new(Rect::default()) });
}

fn hide(app: &mut App) {
    if let Some(tag) = app.tips.tag.take() {
        app.tips.left = Some(Instant::now());
        app.damage_rect(tag.rect.get().outset(8.0));
    }
}

/// A new message of the program becomes a note; the one in sight leaves in time.
fn message(app: &mut App, now: Instant) {
    let said = app.state.message.as_ref().filter(|m| !m.trim().is_empty()).map(|m| (m.as_ptr() as usize, m.len()));
    if said != app.tips.said {
        app.tips.said = said;
        if let Some(old) = app.tips.note.take() { app.damage_rect(old.rect.get().outset(24.0)); }
        if let Some(text) = app.state.message.clone().filter(|_| said.is_some()) {
            let low = text.to_lowercase();
            let grave = ["could not", "couldn't", "failed", "error", "cannot", "can't"].iter().any(|word| low.contains(word));
            let time = Duration::from_millis(1800 + 35 * text.chars().count().min(160) as u64 + if grave { 2500 } else { 0 });
            app.tips.note = Some(Note { text, grave, until: now + time, rect: Cell::new(Rect::default()) });
            let (w, h) = app.state.screen;
            app.damage_rect(Rect::new(w / 2.0 - 320.0, h - 150.0, 640.0, 150.0));
        }
    } else if app.tips.note.as_ref().is_some_and(|note| now >= note.until) {
        let old = app.tips.note.take().expect("a note");
        app.damage_rect(old.rect.get().outset(24.0));
    }
}

/// Shows both at once, for a picture.
#[cfg(any(test, feature = "shots"))]
pub(crate) fn demo(app: &mut App) {
    tick(app);
    if let Some(on) = &mut app.tips.on { on.3 -= REST; }
    tick(app);
}

/// Breaks `text` into lines at most `width` wide.
fn lines(ui: &mut Ui, font: Font, text: &str, width: f32, most: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in text.lines() {
        let mut line = String::new();
        for word in part.split_whitespace() {
            let longer = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if !line.is_empty() && ui.c.text_width(font, &longer) > width { out.push(std::mem::replace(&mut line, word.to_string())); } else { line = longer; }
        }
        if !line.is_empty() { out.push(line); }
    }
    if out.len() > most {
        out.truncate(most);
        if let Some(last) = out.last_mut() { last.push('…'); }
    }
    out
}

/// Over everything else.
pub(crate) fn paint(ui: &mut Ui, tips: &Tips, s: &State) {
    if !s.studio || s.native_view.is_some() { return; }
    let px = 1.0 / ui.c.scale;
    let language = Language::current();
    if let Some(note) = &tips.note {
        let font = Font::new(14);
        let text = lines(ui, font, language.text(&note.text), 520.0, 4);
        let sign = if note.grave { 24.0 } else { 0.0 };
        let w = text.iter().map(|line| ui.c.text_width(font, line)).fold(0.0, f32::max).ceil() + 32.0 + sign;
        let h = text.len() as f32 * 17.0 + 17.0;
        let r = Rect::new(((s.screen.0 - w) / 2.0).round(), s.screen.1 - h - 26.0, w, h);
        note.rect.set(r);
        let radius = 11.0;
        for (grow, drop, alpha) in [(12.0, 8.0, 10), (7.0, 5.0, 16), (3.0, 3.0, 26)] {
            ui.c.fill_rrect(Rect::new(r.x, r.y + drop, r.w, r.h).outset(grow), radius + grow, Color::rgb(0).with_alpha(alpha));
        }
        ui.c.fill_rrect(r.outset(px), radius + px, Color::rgb(0).with_alpha(190));
        ui.c.fill_rrect(r, radius, ui.t.menu_pop_border);
        ui.c.fill_rrect(r.inset(px), radius - px, ui.t.menu_pop);
        if note.grave {
            let (x, y) = (r.x + 24.0, r.cy());
            ui.c.fill_circle(x, y, 8.0, Color::rgb(0xf0524b));
            ui.c.text_center(Font::new(13).bold(), Rect::new(x - 8.0, y - 8.0, 16.0, 16.0), Color::rgb(0xffffff), "!");
        }
        for (i, line) in text.iter().enumerate() {
            ui.c.text(font, r.x + 16.0 + sign, r.y + 8.0 + i as f32 * 17.0, ui.t.text, line);
        }
    }
    if let Some(tag) = &tips.tag {
        let words = crate::views::popup::sentence(language.text(&tag.text)).into_owned();
        let text = lines(ui, FONT, &words, WIDTH, 5);
        let w = text.iter().map(|line| ui.c.text_width(FONT, line)).fold(0.0, f32::max).ceil() + 14.0;
        let h = text.len() as f32 * LINE + 7.0;
        let x = (tag.at.0 + 4.0).min(s.screen.0 - w - 6.0).max(6.0);
        let under = tag.at.1 + 20.0;
        let y = if under + h > s.screen.1 - 6.0 { tag.at.1 - h - 8.0 } else { under };
        let r = Rect::new(x.round(), y.round(), w, h);
        tag.rect.set(r);
        ui.c.fill_rrect(Rect::new(r.x, r.y + 2.0, r.w, r.h).outset(2.5), 7.0, Color::rgb(0).with_alpha(46));
        ui.c.fill_rrect(r.outset(px), 5.0 + px, Color::rgb(0).with_alpha(170));
        ui.c.fill_rrect(r, 5.0, Color::rgb(0x5b5b61));
        ui.c.fill_rrect(r.inset(px), 5.0 - px, Color::rgb(0x434348));
        for (i, line) in text.iter().enumerate() {
            ui.c.text(FONT, r.x + 7.0, r.y + 3.5 + i as f32 * LINE, ui.t.text, line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn studio() -> (App, os_ui::Canvas) {
        let mut app = App::new(None);
        crate::prefs::set_check(&crate::dock::ONE_WINDOW, true);
        app.set_design(os_theme::design::Design::Lemon, false);
        let mut canvas = os_ui::Canvas::new(1500, 900, 1.0).unwrap();
        app.paint(&mut canvas, None);
        (app, canvas)
    }

    #[test]
    fn a_tag_comes_when_the_pointer_rests_and_leaves_with_it() {
        let (mut app, mut canvas) = studio();
        let play = app.hits.iter().find(|h| h.action == Action::Play).expect("the play key").rect;
        app.mouse_move(play.cx(), play.cy());
        tick(&mut app);
        assert!(app.tips.tag.is_none(), "not at once");
        app.tips.on.as_mut().expect("the play key is under the pointer").3 -= REST;
        tick(&mut app);
        assert!(app.tips.tag.is_some());
        app.paint(&mut canvas, None);
        assert!(app.tips.tag.as_ref().unwrap().rect.get().w > 10.0);
        app.mouse_move(play.right() + 400.0, 700.0);
        tick(&mut app);
        assert!(app.tips.tag.is_none());
    }

    #[test]
    fn the_same_words_twice_are_two_notes() {
        let (mut app, _) = studio();
        app.state.message = Some("Saved project".into());
        tick(&mut app);
        assert!(app.tips.note.is_some());
        app.tips.note.as_mut().unwrap().until -= Duration::from_secs(60);
        tick(&mut app);
        assert!(app.tips.note.is_none(), "it leaves in time");
        tick(&mut app);
        assert!(app.tips.note.is_none(), "and stays away");
        app.state.message = Some("Saved project".into());
        tick(&mut app);
        assert!(app.tips.note.is_some());
    }

    /// A click sends the tag away, and none comes back for the same control.
    #[test]
    fn a_press_ends_the_tag_of_its_control() {
        let mut app = App::new(None);
        app.set_design(os_theme::design::Design::Lemon, false);
        let mut c = os_ui::Canvas::new(1600, 1000, 1.0).unwrap();
        app.paint(&mut c, None);
        let key = |app: &App, action: Action| app.hits.iter().rev().find(|h| h.action == action).expect("a key").rect;
        let stop = key(&app, Action::Stop);
        app.mouse_move(stop.cx(), stop.cy());
        demo(&mut app);
        assert!(app.tips.tag.is_some());
        app.mouse_down();
        app.mouse_up();
        assert!(app.tips.tag.is_none());
        demo(&mut app);
        assert!(app.tips.tag.is_none(), "it was just used");
        let start = key(&app, Action::ToStart);
        app.mouse_move(start.cx(), start.cy());
        demo(&mut app);
        assert!(app.tips.tag.is_some(), "another one says what it does");
    }
}
