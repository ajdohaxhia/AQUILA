// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The library's head in the Studio skin: what it shows, as keys, over the search field. The rest of its lists, the
//! collections and the options stand behind the last key.

use super::*;
use crate::browser::BCmd;
use crate::playlist::{Cmd, Mark, PItem};
use crate::views::{glyphs, pane};
use os_ui::tabler::TablerIcon;
use os_ui::Font;

const SEARCH: f32 = 38.0;
/// What stands over the list.
pub(crate) const HEAD: f32 = pane::BAR + SEARCH;

const KEYS: [(usize, &TablerIcon, &str); 5] = [
    (0, &glyphs::WAVE, "Samples"),
    (library::PLUGINS, &glyphs::KEYS, "Instruments"),
    (library::EFFECTS, &glyphs::EFFECT, "Effects"),
    (3, &glyphs::STAR, "Favorites"),
    (library::RECENT, &glyphs::CLOCK, "Recent"),
];

pub(super) fn head(ui: &mut Ui, s: &State, r: Rect) {
    let t = ui.t;
    let language = Language::current();
    let bar = Rect::new(r.x, r.y, r.w, pane::BAR);
    pane::bar(ui, bar);
    let active = s.browser_tab_clones.active_id().unwrap_or(s.browser_tab);
    let keys = KEYS.len() as f32 + 1.0;
    let w = ((bar.w - 16.0) / keys).floor();
    let known = KEYS.iter().any(|key| key.0 == active);
    for i in 0..=KEYS.len() {
        let cell = Rect::new(bar.x + 8.0 + i as f32 * w, bar.y + 4.0, w, pane::BAR - 9.0);
        let (on, hot, icon) = match KEYS.get(i) {
            Some(&(id, icon, name)) => (active == id, ui.hit(cell, Action::BrowserTab(id), language.text(name)), icon),
            None => (!known, ui.hit(cell, Action::BrowserMore, language.text("More")), &glyphs::MORE),
        };
        if on { ui.c.fill_rrect(cell.inset(0.5), 5.0, t.button_hi); }
        let active_ink = if t.button_hi.hsl().2 > 0.55 { t.main().shade(-0.22) } else { t.main().mix(Color::rgb(0xffffff), 0.35) };
        glyphs::draw(ui, icon, cell, 15.0, if on { active_ink } else if hot { t.glyph } else { t.text_dim });
    }
    // The search field, with what it searches named in it and its filter at the end.
    let row = Rect::new(r.x, bar.bottom(), r.w, SEARCH);
    ui.c.fill_cell(row, t.browser_list);
    let add = library::folder_button(ui, s, Rect::new(row.x, row.y + 4.0, row.w - 6.0, 28.0));
    let add = if add > 0.0 || active != 0 { add } else {
        let b = Rect::new(row.right() - 33.0, row.y + 7.0, 24.0, 24.0);
        let hot = ui.hit(b, Action::StarterPack(0), language.text("Add my sample folder"));
        if hot { ui.c.fill_rrect(b, 6.0, t.button); }
        glyphs::draw(ui, &glyphs::PLUS, b, 13.0, if hot { t.glyph } else { t.text_dim });
        26.0
    };
    let field = Rect::new(row.x + 9.0, row.y + 7.0, row.w - 18.0 - add, 24.0);
    let px = 1.0 / ui.c.scale;
    ui.c.fill_rrect(field.outset(px), 6.0 + px, Color::rgb(0).with_alpha(70));
    ui.c.fill_rrect(field, 6.0, t.sunken_dark);
    if s.browser_search_focus { ui.c.stroke_rrect(field.outset(1.5), 7.0, 2.0, t.main().with_alpha(170)); }
    glyphs::draw(ui, &glyphs::SEARCH, Rect::new(field.x + 5.0, field.y, 16.0, field.h), 13.0, t.text_dim);
    let filter = crate::workspace_visibility::shown(file_filter::VISIBILITY) && !matches!(s.browser_tab, 5 | crate::shared_themes::TAB);
    let end = field.right() - if filter { 26.0 } else { 6.0 };
    super::search_field(ui, s, Rect::span(field.x + 22.0, end, field.y, field.bottom()));
    if filter {
        let b = Rect::new(end + 1.0, field.y, 24.0, field.h);
        let on = s.browser_file_filter.supported_only;
        let hot = ui.hit(b, Action::BrowserSupportedFiles, language.text("Supported files only"));
        glyphs::draw(ui, &glyphs::FILTER, b, 14.0, if on { t.main() } else if hot { t.glyph } else { t.text_dim });
    }
}

/// The lists that have no key of their own, the collections, and the options.
pub(crate) fn more(s: &State) -> Vec<PItem> {
    let active = s.browser_tab_clones.active_id().unwrap_or(s.browser_tab);
    let entry = |id: usize, name: &str| PItem::new(name.to_owned(), Cmd::Browser(BCmd::Tab(id))).mark(Mark::Radio(active == id));
    let mut items: Vec<PItem> = library::sections(s).into_iter().filter(|(id, ..)| !KEYS.iter().any(|key| key.0 == *id))
        .map(|(id, _, name)| entry(id, name)).collect();
    items.extend(s.browser_tab_clones.visible().map(|(id, name)| entry(id, name)));
    items.push(PItem::head("Collections"));
    items.extend(library::collections(s).map(|(id, name)| entry(id, name)));
    items.push(PItem::new("New collection...", Cmd::Browser(BCmd::Library(library::Control::New))));
    items.push(PItem::sep());
    items.extend(crate::browser::options_menu(s));
    items
}
