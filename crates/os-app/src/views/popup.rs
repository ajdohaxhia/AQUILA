// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The Studio skin's menus: the panel, its rows with their marks and shortcuts, and the names of its sections. The
//! drop-downs of the menu bar are made of the same parts.

use std::borrow::Cow;

use os_ui::kit::menu::Metrics;
use os_ui::{Color, Font, Rect};

use super::glyphs;
use crate::app::{Action, Ui};
use crate::playlist as pl;
use pl::{Cmd, Mark, PItem};

const WHITE: Color = Color::rgb(0xffffff);
const BLACK: Color = Color::rgb(0x000000);
const RADIUS: f32 = 9.0;
/// Where a row's words begin, with and without room for a tick before them.
const LEAD: (f32, f32) = (23.0, 11.0);
const END: f32 = 11.0;

/// The rows' heights, the same at every scale.
pub(super) fn metrics(scale: f32) -> Metrics {
    Metrics { row: 22.0, head: 21.0, sep: 11.0, sep_line: 5.0, line: 1.0 / scale.max(0.1), border: 5.0 }
}

fn font() -> Font { Font::new(13) }

/// A menu's panel and its shadow.
pub(super) fn panel(ui: &mut Ui, r: Rect) {
    let t = ui.t;
    let px = 1.0 / ui.c.scale;
    for (grow, drop, alpha) in [(14.0, 9.0, 9), (9.0, 7.0, 13), (5.0, 5.0, 18), (2.0, 2.0, 26)] {
        ui.c.fill_rrect(Rect::new(r.x, r.y + drop, r.w, r.h).outset(grow), RADIUS + grow, BLACK.with_alpha(alpha));
    }
    ui.c.fill_rrect(r.outset(px), RADIUS + px, BLACK.with_alpha(190));
    ui.c.fill_rrect(r, RADIUS, t.menu_pop_border);
    ui.c.fill_rrect(r.inset(px), RADIUS - px, t.menu_pop);
}

/// The row under the pointer.
pub(super) fn light(ui: &mut Ui, rr: Rect) {
    let main = ui.t.menu_pop_hi;
    ui.c.fill_rect_gradient(rr, main.shade(0.02), main.shade(-0.02), 5.0);
}

pub(super) fn separator(ui: &mut Ui, rr: Rect, m: &Metrics) {
    ui.c.fill_cell(Rect::new(rr.x + 6.0, rr.y + m.sep_line, rr.w - 12.0, m.line), WHITE.with_alpha(34));
}

/// A section's name.
pub(super) fn head(ui: &mut Ui, rr: Rect, label: &str) {
    let font = Font::new(11).bold();
    let y = rr.bottom() - 3.0 - ui.c.line_height(font);
    ui.c.text_clip(font, rr.x + LEAD.1, y, rr.w - LEAD.1 - 6.0, ui.t.menu_pop_head_text, label);
}

/// What stands on a row: whether it can be chosen, whether it is under the pointer, its mark, words, keys and arrow.
pub(super) struct Row<'a> {
    pub live: bool,
    pub lit: bool,
    pub ticked: bool,
    pub label: &'a str,
    pub keys: &'a str,
    pub more: bool,
    /// Room before the words: for the ticks of the menu, and for a picture of the row's own.
    pub ticks: bool,
    pub picture: f32,
    pub alpha: f32,
}

pub(super) fn row(ui: &mut Ui, rr: Rect, row: Row) {
    let t = ui.t;
    let lit = row.lit && row.live;
    let ink = if lit { os_theme::design::ink_on(t.menu_pop_hi) } else if row.live { t.menu_pop_text } else { t.menu_pop_dim.with_alpha(170) };
    let ink = ink.with_alpha((f32::from(ink.a) * row.alpha) as u8);
    let cy = rr.cy();
    if row.ticked {
        let x = rr.x + 11.5;
        ui.c.polyline(&[(x - 4.0, cy + 0.2), (x - 1.3, cy + 3.2), (x + 4.2, cy - 3.6)], 1.6, ink);
    }
    let left = rr.x + if row.ticks { LEAD.0 } else { LEAD.1 } + row.picture;
    let font = font();
    let y = cy - ui.c.line_height(font) / 2.0;
    let mut right = rr.right() - END;
    if row.more {
        glyphs::draw(ui, &glyphs::RIGHT, Rect::new(right - 8.0, rr.y, 12.0, rr.h), 10.0, ink.with_alpha((f32::from(ink.a) * 0.8) as u8));
        right -= 14.0;
    }
    if !row.keys.is_empty() {
        let keys = shortcut(row.keys);
        let ink = if lit { ink.with_alpha(215) } else if row.live { t.menu_pop_shortcut } else { ink };
        ui.c.text_right(font, right, y, ink, &keys);
        right -= ui.c.text_width(font, &keys) + 8.0;
    }
    ui.c.text_clip(font, left, y, (right - left + 4.0).max(0.0), ink, row.label);
}

/// How wide a row's words make a menu.
pub(super) fn row_width(ui: &mut Ui, label: &str, keys: &str, more: bool, ticks: bool, picture: f32) -> f32 {
    let font = font();
    let keys = if keys.is_empty() { 0.0 } else { ui.c.text_width(font, &shortcut(keys)) + 30.0 };
    ui.c.text_width(font, label) + keys + if more { 22.0 } else { 0.0 } + if ticks { LEAD.0 } else { LEAD.1 } + END + picture
}

/// `Ctrl+Shift+Z` as this computer writes it: on a Mac with the signs of its keys.
pub(crate) fn shortcut(keys: &str) -> Cow<'_, str> {
    if !cfg!(target_os = "macos") { return Cow::Borrowed(keys); }
    let text = signs(keys);
    // A drag with keys held.
    Cow::Owned(match text.strip_suffix("drag") {
        Some(held) if !held.is_empty() => format!("{held}-{}", crate::prefs::language::Language::current().text("drag")),
        _ => text,
    })
}

fn signs(keys: &str) -> String {
    let mut rest = keys;
    let (mut control, mut option, mut shift) = (false, false, false);
    loop {
        let (name, after) = match rest.split_once('+') {
            Some((name, after)) if !after.is_empty() => (name.trim(), after.trim_start()),
            _ => break,
        };
        match name {
            "Ctrl" | "Cmd" => control = true,
            "Alt" | "Option" => option = true,
            "Shift" => shift = true,
            _ => break,
        }
        rest = after;
    }
    let key = match rest.trim() {
        // The key marked so on a Mac's own keyboard, where it deletes what is selected.
        "Del" | "Delete" if !(control || option || shift) => "⌫",
        "Del" | "Delete" => "⌦",
        "Backspace" => "⌫",
        "Enter" | "Return" => "⏎",
        "Esc" => "⎋",
        "Left" => "←",
        "Right" => "→",
        "Up" => "↑",
        "Down" => "↓",
        key => key,
    };
    format!("{}{key}", signs_of(control, option, shift))
}

fn signs_of(control: bool, option: bool, shift: bool) -> String {
    [(option, '⌥'), (shift, '⇧'), (control, '⌘')].into_iter().filter_map(|(held, sign)| held.then_some(sign)).collect()
}

/// The shortcuts inside a sentence, as this computer writes them.
pub(crate) fn sentence(text: &str) -> Cow<'_, str> {
    if !cfg!(target_os = "macos") || !["Ctrl", "Alt+", "Shift+"].iter().any(|key| text.contains(key)) { return Cow::Borrowed(text); }
    let mut out = String::with_capacity(text.len());
    for (i, word) in text.split(' ').enumerate() {
        if i > 0 { out.push(' '); }
        // The word without what stands around it: "(Ctrl+Z)," has a bracket on each side.
        let from = word.find(|c: char| c.is_alphanumeric()).unwrap_or(0);
        let to = word.rfind(|c: char| c.is_alphanumeric()).map_or(word.len(), |i| i + word[i..].chars().next().map_or(1, char::len_utf8));
        let core = &word[from..to];
        let known = ["Ctrl+", "Alt+", "Shift+", "Cmd+"].iter().any(|key| core.starts_with(key));
        out.push_str(&word[..from]);
        if known {
            // "Ctrl+drag" is a gesture with the key held.
            let last = core.rsplit('+').next().unwrap_or("");
            let gesture = last.len() > 2 && last.chars().all(|c| c.is_lowercase() || c == '-');
            let text = signs(core);
            if gesture { out.push_str(&text.replacen(last, &format!("-{last}"), 1)); } else { out.push_str(&text); }
        } else {
            out.push_str(match core { "Ctrl" | "Ctrl/Cmd" => "⌘", core => core });
        }
        out.push_str(&word[to..]);
    }
    Cow::Owned(out)
}

/// A pop-up menu at (`x`, `y`), kept on the screen beside those it came from; see `views::playlist::popup_list`.
#[allow(clippy::too_many_arguments)]
pub(super) fn list(ui: &mut Ui, items: &[pl::PItem], x: f32, y: f32, screen: (f32, f32), open: Option<usize>, depth: usize, scroll: usize,
    occupied: &[Rect], top: f32,
) -> (Rect, Vec<Rect>) {
    let language = crate::prefs::language::Language::current();
    let t = ui.t;
    let m = metrics(ui.c.scale);
    let ticks = items.iter().any(|it| matches!(it.mark, Mark::Check(_) | Mark::Radio(_)) || matches!(it.cmd, pl::Cmd::Tool(_)));
    let picture = |it: &pl::PItem| {
        if super::playlist::desk_thumbnail(it).is_some() { super::playlist::DESK_PREVIEW_WIDTH }
        else if it.instrument_icon.is_some() { 23.0 }
        else if matches!(it.cmd, pl::Cmd::Piano(crate::piano_tools::NCmd::NoteColor(_))) { 18.0 } else { 0.0 }
    };
    let mut widest = 110.0_f32;
    for it in items.iter().filter(|it| !it.sep && !it.col) {
        widest = widest.max(row_width(ui, it.display_label(language), it.key, !it.children.is_empty(), ticks, picture(it)));
    }
    let cw = widest.ceil() + 2.0 * m.border;
    let max_h = (screen.1 - top - 8.0).max(m.row);
    let (mut layout, mut cols, mut body_h) = super::playlist::popup_layout(&m, items, max_h - 2.0 * m.border, true);
    // Wider than the screen: the columns wrap a scroll bar's height sooner, and as many as fit are shown.
    let room = screen.0 - 2.0;
    let bar_h = if cols > 1 && cw * cols as f32 > room { 14.0 } else { 0.0 };
    if bar_h > 0.0 { (layout, cols, body_h) = super::playlist::popup_layout(&m, items, (max_h - 2.0 * m.border - bar_h).max(m.row), true); }
    let shown = if bar_h > 0.0 { ((room / cw) as usize).clamp(1, cols) } else { cols };
    let first = scroll.min(cols - shown);
    let (w, h) = (cw * shown as f32, body_h + 2.0 * m.border + bar_h);
    let x = if let Some(parent) = occupied.last() {
        let left = occupied.iter().map(|r| r.x).fold(parent.x, f32::min);
        let right = occupied.iter().map(|r| r.right()).fold(parent.right(), f32::max);
        // A little over its parent, as if it slid out from under it.
        [parent.right() - 3.0, parent.x - w + 3.0, right - 3.0, left - w + 3.0].into_iter()
            .find(|&at| at >= 0.0 && at + w <= screen.0 - 2.0 && occupied.iter().all(|r| at + w <= r.x + 3.1 || at >= r.right() - 3.1))
            .unwrap_or_else(|| if parent.x >= w { parent.x - w } else { x.min(screen.0 - w - 2.0).max(0.0) })
    } else { x.min(screen.0 - w - 2.0).max(0.0) };
    let y = y.min(screen.1 - h - 4.0).max(top);
    let r = Rect::new(x, y, w, h);
    let menu = match depth { 0 => crate::app::MENU_POPUP, 1 => crate::app::MENU_SUB, d => crate::app::MENU_DEEP + (d - 2) as u8 };
    panel(ui, r);
    ui.hit(r, Action::Swallow, "");
    let away = !r.contains(ui.mouse.0, ui.mouse.1);
    let mut rows = Vec::with_capacity(items.len());
    for (i, it) in items.iter().enumerate() {
        let (col, off, gap) = layout[i];
        // A column out of view is placed beside the shown ones.
        let at = |col: usize| r.x + m.border + (col as f32 - first as f32) * cw;
        let rr = Rect::new(at(col), r.y + m.border + off, cw - 2.0 * m.border, super::playlist::item_h(&m, it) + gap);
        rows.push(rr);
        let action = match depth { 0 => Action::PlPopup(i), 1 => Action::PlPopupSub(i), d => Action::PlPopupDeep(d, i) };
        if col < first || col >= first + shown {
            // The wheel still steps to its rows: where the scroll that shows the column puts them.
            if it.enabled && !it.head && !it.sep && !it.col {
                let reveal = if col < first { col } else { col + 1 - shown };
                ui.hidden_menu_row(Rect { x: at(col + first - reveal), ..rr }, action, menu, reveal);
            }
            continue;
        }
        if col > first && (i == 0 || layout[i - 1].0 != col) {
            ui.c.fill_cell(Rect::new(rr.x - m.border, r.y + m.border + 3.0, m.line, body_h - 6.0), WHITE.with_alpha(26));
        }
        if it.col { continue; }
        if it.sep { separator(ui, rr, &m); continue; }
        if it.head {
            if gap > 0.0 { ui.c.fill_cell(Rect::new(rr.x + 6.0, rr.y + 3.0, rr.w - 12.0, m.line), WHITE.with_alpha(34)); }
            head(ui, rr, it.display_label(language));
            continue;
        }
        // Greyed out: a disabled entry, or a submenu with nothing available in it (it still opens, to show what is
        // planned). Disabled entries never light up.
        let live = it.enabled && (it.children.is_empty() || super::playlist::any_enabled(&it.children));
        let mut lit = false;
        if it.enabled {
            lit = ui.hit(rr, action, it.display_label(language).to_string()) || (away && open == Some(i));
            ui.menu_row(menu);
            if lit { light(ui, rr); }
        } else if matches!(it.cmd, pl::Cmd::NotYet(_)) {
            ui.hit(rr, action, crate::app::off_text(it.display_label(language)));
        } else {
            // Disabled here and now (nothing to merge, the last arrangement), not missing.
            ui.hit(rr, action, it.display_label(language).to_string());
        }
        let start = rr.x + if ticks { LEAD.0 } else { LEAD.1 };
        if let Some(index) = super::playlist::desk_thumbnail(it) {
            crate::analog_console::desk_thumbnail(ui, Rect::new(start, rr.cy() - 15.0, 49.0, 30.0), index, it.mark == Mark::Radio(true));
        } else if let Some(id) = it.instrument_icon {
            crate::channel_icons::draw(ui.c, id, Rect::new(start, rr.cy() - 8.0, 16.0, 16.0), t.menu_pop_text);
        } else if let pl::Cmd::Piano(crate::piano_tools::NCmd::NoteColor(n)) = it.cmd {
            ui.c.fill_rrect(Rect::new(start, rr.cy() - 5.0, 10.0, 10.0), 3.0, crate::piano_note_mode::color(t, n));
        }
        let ticked = matches!(it.mark, Mark::Check(true) | Mark::Radio(true));
        row(ui, rr, Row { live: live && !it.dim, lit, ticked, label: it.display_label(language), keys: it.key, more: !it.children.is_empty(),
            ticks, picture: picture(it), alpha: 1.0 });
    }
    if bar_h > 0.0 {
        // In whole columns.
        let track = Rect::new(r.x + m.border + 2.0, r.bottom() - m.border - bar_h + 2.0, r.w - 2.0 * m.border - 4.0, bar_h - 4.0);
        let target = match depth { 0 => crate::app::Scroll::Popup, 1 => crate::app::Scroll::PopupSub, d => crate::app::Scroll::PopupDeep(d) };
        super::scrollbar(ui, track, false, first as f32, shown as f32, cols as f32, target);
    }
    (r, rows)
}

/// Takes out of a menu what the program cannot do yet, with the lines and headings that are then left over nothing.
pub(crate) fn tidy(items: &mut Vec<PItem>) {
    for item in items.iter_mut() { if !item.children.is_empty() { tidy(&mut item.children); } }
    let dead = |item: &PItem| matches!(item.cmd, Cmd::NotYet(_)) && item.children.is_empty() && !item.head && !item.sep;
    if !items.iter().any(dead) || items.iter().all(|item| dead(item) || item.sep || item.head) { return; }
    let mut kept: Vec<PItem> = Vec::with_capacity(items.len());
    for item in std::mem::take(items).into_iter().filter(|item| !dead(item)) {
        if item.sep || item.head {
            // A heading or a line right after another one has nothing of its own.
            while kept.last().is_some_and(|last| last.head || (last.sep && item.sep)) { kept.pop(); }
            if item.sep && kept.is_empty() { continue; }
        }
        kept.push(item);
    }
    while kept.last().is_some_and(|last| last.sep || last.head) { kept.pop(); }
    *items = kept;
}

#[cfg(test)]
mod tests {
    use super::signs;

    #[test]
    fn shortcuts_read_as_on_a_mac() {
        for (keys, mac) in [
            ("Ctrl+Z", "⌘Z"), ("Ctrl+Shift+Z", "⇧⌘Z"), ("Shift+Alt+M", "⌥⇧M"), ("Ctrl+Alt+Home", "⌥⌘Home"), ("F7", "F7"), ("Del", "⌫"), ("Ctrl+Del", "⌘⌦"),
            ("Shift+Left", "⇧←"), ("Ctrl++", "⌘+"), ("+", "+"), ("Alt+Del", "⌥⌦"),
        ] {
            assert_eq!(signs(keys), mac, "{keys}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn sentences_keep_their_words() {
        assert_eq!(super::shortcut("Cmd+Option+drag"), "⌥⌘-drag");
        for (text, mac) in [
            ("Undo (Ctrl+Z)", "Undo (⌘Z)"), ("Select (E): drag a box, Ctrl adds", "Select (E): drag a box, ⌘ adds"),
            ("Click: open; Ctrl+drag: move rows", "Click: open; ⌘-drag: move rows"), ("No keys here", "No keys here"),
        ] {
            assert_eq!(super::sentence(text), mac);
        }
    }

    #[test]
    fn a_menu_keeps_only_what_works() {
        use super::{Cmd, PItem, tidy};
        let item = |label: &'static str| PItem::new(label, Cmd::Nothing);
        let mut items = vec![PItem::not_yet("a"), PItem::sep(), PItem::head("Files"), PItem::not_yet("b"), PItem::sep(), item("c"),
            PItem::head("More"), PItem::not_yet("d"), PItem::head("Other"), PItem::sub("e", vec![item("f"), PItem::not_yet("g")]), PItem::sep(), PItem::not_yet("h")];
        tidy(&mut items);
        assert_eq!(items.iter().map(|i| i.label.as_ref()).collect::<Vec<_>>(), ["c", "Other", "e"]);
        assert_eq!(items[2].children.len(), 1);
        // One that only says what is missing still says it.
        let mut items = vec![PItem::head("Presets"), PItem::not_yet("(none)")];
        tidy(&mut items);
        assert_eq!(items.len(), 2);
    }
}
