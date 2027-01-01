// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The plug-in picker in the Studio skin: what there is to choose from down the left side, the plug-ins or the
//! ready-made chains as cards beside it, and under them the one that is picked.

use super::*;
use crate::playlist::{Cmd, Mark, PItem, Popup};
use crate::plugin_db as db;
use crate::prefs::language::Language;
use crate::views::{dialog::studio as sheet, glyphs, pane};
use os_ui::{tabler::TablerIcon, Color};

const SIDE: f32 = 186.0;
const TOP: f32 = 84.0;
const FOOT: f32 = 60.0;
const PAD: f32 = 18.0;
const WHITE: Color = Color::rgb(0xffffff);
const BLACK: Color = Color::rgb(0x000000);
/// A plug-in's card, a chain's card and what is left between them.
const CARD: (f32, f32) = (158.0, 126.0);
const CHAIN: (f32, f32) = (330.0, 112.0);
const GAP: f32 = 10.0;

/// Where the cards stand.
fn body(r: Rect) -> Rect { Rect::span(r.x + SIDE + PAD, r.right() - PAD, r.y + TOP, r.bottom() - FOOT) }

/// How many cards fit beside and under each other in each of `panes` lists.
pub(super) fn grid(r: Rect, panes: usize, chains: bool) -> (usize, usize) {
    let b = body(r);
    let (w, h) = if chains { CHAIN } else { CARD };
    let room = (b.w - GAP * (panes - 1) as f32) / panes as f32;
    let head = if panes > 1 { 22.0 } else { 0.0 };
    ((((room + GAP) / (w + GAP)).floor() as usize).max(1), (((b.h - head + GAP) / (h + GAP)).floor() as usize).max(1))
}

fn hit(ui: &mut Ui, r: Rect, hit: Hit, hint: impl Into<std::borrow::Cow<'static, str>>) -> bool {
    ui.hit(r, Action::PluginPicker(hit), hint)
}

pub(super) fn paint(ui: &mut Ui, s: &State) {
    let v = &s.plugin_picker;
    let t = ui.t;
    let px = 1.0 / ui.c.scale;
    let language = Language::current();
    let (r, cols, rows) = geometry(s);
    let panes = panes(s);
    let chain_mode = v.filter == chains::FILTER;
    hit(ui, r, Hit::Background, "");
    hit(ui, Rect::new(r.x, r.y, r.w, 40.0), Hit::ChainMovePanel, "");
    crate::views::sheet(ui, r);
    side(ui, s, r, &panes);

    // Over the cards: the search and the order.
    let b = body(r);
    let title = if panes == [true] { "Effects" } else if panes == [false] { "Instruments" } else { "Plugins" };
    let font = Font::new(20).bold();
    let y = r.y + 24.0 - ui.c.line_height(font) / 2.0;
    ui.c.text(font, b.x, y, t.text, language.text(if chain_mode { "Effect Chains" } else { title }));
    let order = if chain_mode { ["Name", "Favorites", "Category"] } else { ["Name", "Vendor", "Category"] }[v.sort as usize % 3];
    let w = pane::field_width(ui, false, false, language.text(order)).max(96.0);
    let sort = Rect::new(b.right() - w, r.y + 44.0, w, 28.0);
    pane::field(ui, sort, None, None, language.text(order), Action::PluginPicker(Hit::Sort), language.text("Sort by"));
    let search = Rect::new(b.x, r.y + 46.0, sort.x - 10.0 - b.x, 24.0);
    if !chains::editing(v) {
        let focused = v.search_focused && v.chains.focused;
        sheet::well(ui, search, focused);
        glyphs::draw(ui, &glyphs::SEARCH, Rect::new(search.x + 5.0, search.y, 16.0, search.h), 13.0, t.text_dim);
        let font = Font::new(14);
        let inner = Rect::new(search.x + 25.0, search.y, (search.w - 50.0).max(1.0), search.h);
        let placeholder = language.text(if chain_mode { "Search chains..." } else { "Search plugins..." });
        let origin = text::paint(ui, inner, &v.query, focused, font, t.text, t.main().with_alpha(120), placeholder);
        text::carets(ui, search, &v.query, font, origin, |i| Action::TextCaret(text::Target::PickerSearch, i), placeholder);
        if !v.query.is_empty() {
            let key = Rect::new(search.right() - 22.0, search.y, 20.0, search.h);
            let hot = hit(ui, key, Hit::Clear, language.text("Clear"));
            glyphs::draw(ui, &glyphs::CLOSE, key, 10.0, if hot { t.glyph } else { t.text_dim });
        }
    }
    ui.c.fill_cell(Rect::new(r.x + SIDE, r.bottom() - FOOT, r.w - SIDE, px), BLACK.with_alpha(110));

    if chain_mode { chains::paint_studio(ui, s, b, Rect::span(b.x, b.right(), r.bottom() - FOOT, r.bottom())); }
    else { plugins(ui, s, b, &panes, cols, rows); foot(ui, s, r, rows, cols); }
    let grip = Rect::new(r.right() - 14.0, r.bottom() - 14.0, 14.0, 14.0);
    hit(ui, grip, Hit::ChainResizePanel, "");
}

/// What there is to choose from.
fn side(ui: &mut Ui, s: &State, r: Rect, panes: &[bool]) {
    let v = &s.plugin_picker;
    let t = ui.t;
    let px = 1.0 / ui.c.scale;
    let language = Language::current();
    let area = Rect::new(r.x + px, r.y + px, SIDE, r.h - 2.0 * px);
    ui.c.push_clip(area);
    ui.c.fill_rrect(Rect::new(area.x, area.y, area.w + 20.0, area.h), 12.0, BLACK.with_alpha(38));
    ui.c.pop_clip();
    ui.c.fill_cell(Rect::new(area.right(), area.y, px, area.h), BLACK.with_alpha(110));
    sheet::close(ui, Rect::new(r.x + 8.0, r.y + 8.0, 24.0, 22.0), Action::PluginPicker(Hit::Close));

    let chain_mode = v.filter == chains::FILTER;
    let one = (panes.len() == 1).then(|| panes[0]);
    let category = one.and_then(|fx| category_filter(s, fx));
    let mut rows: Vec<(Option<&TablerIcon>, String, Hit, bool, Option<usize>)> = Vec::new();
    let named = |label: &'static str| language.text(label).to_string();
    rows.push((Some(&glyphs::EFFECT), named("All"), Hit::Filter(0), v.filter == 0 && category.is_none(), None));
    if v.target == Target::All {
        rows.push((Some(&glyphs::KEYS), named("Instruments"), Hit::Filter(1), v.filter == 1 && category.is_none(), None));
        rows.push((Some(&glyphs::EFFECT), named("Effects"), Hit::Filter(2), v.filter == 2 && category.is_none(), None));
    }
    rows.push((Some(&glyphs::STAR), named("Favorites"), Hit::Filter(3), v.filter == 3, None));
    if chains::allowed(v.target) { rows.push((Some(&glyphs::TRACKS), named("Effect Chains"), Hit::Filter(chains::FILTER), chain_mode, None)); }
    let first = rows.len();
    if chain_mode {
        for (label, group, count, open) in chains::groups(&v.chains) {
            rows.push((None, named(label), Hit::ChainGroup(group), open, Some(count)));
        }
    } else if let Some(fx) = one.filter(|_| crate::workspace_visibility::shown(CATEGORY_VISIBILITY)) {
        let list = if fx { &s.plugdb.lists.fx } else { &s.plugdb.lists.gens };
        for (i, name) in db::categories(fx).enumerate() {
            let count = list.iter().filter(|e| e.category == name).count();
            if count > 0 || category == Some(name) { rows.push((None, named(name), Hit::Category(fx, i as u8), category == Some(name), Some(count))); }
        }
    }
    let font = Font::new(14);
    let last = r.bottom() - 44.0;
    let mut y = r.y + 40.0;
    for (i, (icon, label, act, open, count)) in rows.into_iter().enumerate() {
        if i == first { y += 10.0; }
        let row = Rect::new(r.x + 10.0, y, SIDE - 20.0, 26.0);
        if row.bottom() > last { break; }
        let hot = hit(ui, row, act, "");
        if open { ui.c.fill_rrect(row, 6.0, t.main()); } else if hot { ui.c.fill_rrect(row, 6.0, WHITE.with_alpha(16)); }
        let ink = if open { os_theme::design::ink_on(t.main()) } else { t.text };
        let x = if let Some(icon) = icon {
            glyphs::draw(ui, icon, Rect::new(row.x + 7.0, row.y, 18.0, row.h), 15.0, if open { ink } else { t.main().mix(WHITE, 0.25) });
            row.x + 31.0
        } else { row.x + 12.0 };
        let ty = row.cy() - ui.c.line_height(font) / 2.0;
        let mut right = row.right() - 9.0;
        if let Some(count) = count {
            let count = count.to_string();
            let y = row.cy() - ui.c.line_height(Font::new(12)) / 2.0;
            ui.c.text_right(Font::new(12), right, y, if open { ink } else { t.text_faint }, &count);
            right -= ui.c.text_width(Font::new(12), &count) + 8.0;
        }
        ui.c.text_clip(font, x, ty, (right - x).max(0.0), ink, &label);
        y += 27.0;
    }
    // What was put away.
    let sep = Rect::new(r.x + 12.0, r.bottom() - 44.0, SIDE - 24.0, 1.0 / ui.c.scale);
    ui.c.fill_cell(sep, ui.t.window_border);
    let row = Rect::new(r.x + 10.0, r.bottom() - 36.0, SIDE - 20.0, 26.0);
    let open = v.filter == 5;
    let hot = hit(ui, row, Hit::Filter(5), "");
    if open { ui.c.fill_rrect(row, 6.0, t.main()); } else if hot { ui.c.fill_rrect(row, 6.0, WHITE.with_alpha(16)); }
    let ink = if open { os_theme::design::ink_on(t.main()) } else { t.text_dim };
    let ty = row.cy() - ui.c.line_height(font) / 2.0;
    ui.c.text_clip(font, row.x + 12.0, ty, row.w - 20.0, ink, language.text("Hidden"));
}

fn plugins(ui: &mut Ui, s: &State, b: Rect, panes: &[bool], cols: usize, rows: usize) {
    let v = &s.plugin_picker;
    let t = ui.t;
    let language = Language::current();
    let first = v.first.min(max_first(s));
    let width = (b.w - GAP * (panes.len() - 1) as f32) / panes.len() as f32;
    let card_w = (width - GAP * (cols - 1) as f32) / cols as f32;
    for (n, &fx) in panes.iter().enumerate() {
        let list = entries(s, fx);
        let x = b.x + n as f32 * (width + GAP);
        let mut y = b.y;
        if panes.len() > 1 {
            ui.c.text_clip(Font::new(14).bold(), x, y, width, t.text, language.text(if fx { "Effects" } else { "Instruments" }));
            y += 22.0;
        }
        if list.is_empty() { ui.c.text_clip(Font::new(14), x, y + 8.0, width, t.text_dim, language.text("No matching plugins")); }
        for (n, e) in list.iter().skip(first * cols).take(rows * cols).enumerate() {
            let card = Rect::new(x + (n % cols) as f32 * (card_w + GAP), y + (n / cols) as f32 * (CARD.1 + GAP), card_w, CARD.1);
            let hot = hit(ui, card, Hit::Tile(fx, e.index), "");
            let picked = v.multi.contains(&(fx, e.index));
            face(ui, card, picked, hot);
            let picture = Rect::new(card.x + 10.0, card.y + 9.0, card.w - 20.0, 78.0);
            if let Some(p) = v.images.get(&e.uid) { crate::plugin_artwork::draw(ui, picture, p); } else { symbol(ui, picture, fx, &e.label, e.category); }
            let key = Rect::new(card.right() - 27.0, card.y + 4.0, 23.0, 23.0);
            if e.favorite || hot || card.contains(ui.mouse.0, ui.mouse.1) {
                let over = hit(ui, key, Hit::Favorite(fx, e.index), language.text("Favorites"));
                glyphs::draw(ui, &glyphs::STAR, key, 14.0, if e.favorite { Color::rgb(0xf5c542) } else if over { t.glyph } else { t.text_dim });
            }
            let name = Rect::new(card.x + 8.0, card.bottom() - 34.0, card.w - 16.0, 15.0);
            let font = ui.c.fit_font(Font::new(14).bold(), &e.label, name.w);
            ui.c.text_center(font, name, t.text, &e.label);
            let maker = if e.builtin { "AQUILA" } else { e.vendor.as_str() };
            let font = ui.c.fit_font(Font::new(11), maker, name.w);
            ui.c.text_center(font, Rect::new(name.x, name.bottom() + 1.0, name.w, 12.0), t.text_dim, maker);
        }
    }
}

/// A card's face: ringed when it is picked.
pub(super) fn face(ui: &mut Ui, card: Rect, picked: bool, hot: bool) {
    if picked { ui.c.fill_rrect(card.outset(2.0), 11.0, ui.t.main()); }
    sheet::card(ui, card);
    if picked { ui.c.fill_rrect(card, 9.0, ui.t.main().with_alpha(46)); } else if hot { ui.c.fill_rrect(card, 9.0, WHITE.with_alpha(12)); }
}

const fn line(d: &'static str) -> TablerIcon { TablerIcon { filled: false, d } }
const EQ: TablerIcon = line("M 3 15.5 C 7.5 15.5 8 7 12 7 C 16 7 16.5 15.5 21 15.5");
const DYNAMICS: TablerIcon = line("M 4 12 L 20 12 M 12 2.8 L 12 8.6 M 9.2 6 L 12 8.8 L 14.8 6 M 12 21.2 L 12 15.4 M 9.2 18 L 12 15.2 L 14.8 18");
const FILTER: TablerIcon = line("M 3 8 L 11 8 C 15.5 8 16 18 21 18");
const DRIVE: TablerIcon = line("M 3 16.5 L 6.5 7.5 L 10.5 7.5 L 13.5 16.5 L 17.5 16.5 L 21 7.5");
const WAVES: TablerIcon = line("M 3 12 C 4.8 6 7.2 6 9 12 C 10.8 18 13.2 18 15 12 C 16.8 6 19.2 6 21 12");
const DELAY: TablerIcon = line("M 4.5 4.5 L 4.5 19.5 M 9.5 7.5 L 9.5 16.5 M 14.5 9.8 L 14.5 14.2 M 19.5 11.4 L 19.5 12.6");
const REVERB: TablerIcon = line("M 5 9.5 C 6.2 11 6.2 13 5 14.5 M 9.5 7 C 12.3 9.8 12.3 14.2 9.5 17 M 14 4.5 C 18.4 8.6 18.4 15.4 14 19.5");
const PITCH: TablerIcon = line("M 4 18 L 9 18 L 9 13 L 14 13 L 14 8 L 19 8 M 16.4 5.2 L 19.4 8 L 16.4 10.8");
const RIDER: TablerIcon = line("M 6 6 L 6 18 M 12 4 L 12 20 M 18 8 L 18 16 M 4 10 L 8 10 M 10 14 L 14 14 M 16 11 L 20 11");
const BREATH: TablerIcon = line("M 3 10 C 6 7 9 7 12 10 C 15 13 18 13 21 10 M 4 15 C 7 12 10 12 13 15 C 16 17.5 18.5 17 20 15.5");
const DENOISE: TablerIcon = line("M 4 16 L 6 10 L 8 18 L 10.5 7 L 13 14 L 16 12 L 20 12");
const DEESS: TablerIcon = line("M 16.5 7 C 14.5 5.2 9 5.5 8 8.8 C 7.2 11.4 15.8 12.1 15 15.4 C 14.2 18.6 8.8 18.8 6.8 16.6");
const AIR: TablerIcon = line("M 3 16 L 10 16 C 13.5 16 16 10 21 6.5 M 16.5 6.2 L 21 6.2 L 21 10.7");
const DOUBLER: TablerIcon = line("M 4 10 C 6 6.5 8 6.5 10 10 C 12 13.5 14 13.5 16 10 M 8 14 C 10 10.5 12 10.5 14 14 C 16 17.5 18 17.5 20 14");
const LIMITER: TablerIcon = line("M 3.5 7 L 20.5 7 M 4 17.5 L 8.5 10.5 L 11.5 10.5 L 14.5 17.5 L 17.5 11.5 L 20 11.5");
const GATE: TablerIcon = line("M 3 16 L 8 16 L 8 8 L 14 8 L 14 16 L 21 16");
const CLIPPER: TablerIcon = line("M 3 16 L 6.5 9 L 11 9 L 13 15 L 17.5 15 L 21 8");

/// In place of a picture of the plug-in's window: what kind it is, in the kind's own colour.
pub(super) fn symbol(ui: &mut Ui, r: Rect, fx: bool, name: &str, category: &str) {
    use crate::views::track::{self, Picture};
    let side = r.h.min(r.w).min(46.0);
    let tile = Rect::new(r.cx() - side / 2.0, r.cy() - side / 2.0, side, side);
    if !fx {
        let color = Color::rgb([0x5f8fd8, 0x8d6fd0, 0x4fae92, 0xc9865a, 0xb8607f][name.bytes().map(usize::from).sum::<usize>() % 5]);
        return track::tile(ui, tile, Picture::named(name).unwrap_or(Picture::Keys), Some(color), true);
    }
    let key = name.to_ascii_lowercase();
    let (icon, color) = if key.contains("vocal rider") {
        (&RIDER, 0xd8962e)
    } else if key.contains("breath") {
        (&BREATH, 0x3b9fb0)
    } else if key.contains("denoise") {
        (&DENOISE, 0x5c7296)
    } else if key.contains("de-esser") || key.contains("deesser") {
        (&DEESS, 0xc87450)
    } else if key == "ml air" || key.ends_with(" air") {
        (&AIR, 0x4ea8de)
    } else if key.contains("doubler") {
        (&DOUBLER, 0x7c5fd6)
    } else if key.contains("limiter") {
        (&LIMITER, 0xc4584c)
    } else if key.contains("gate") {
        (&GATE, 0x628096)
    } else if key.contains("clipper") {
        (&CLIPPER, 0xc86442)
    } else {
        match category {
            "EQ" => (&EQ, 0x4a90e2),
            "Dynamics" => (&DYNAMICS, 0xe0813a),
            "Filter" => (&FILTER, 0x2fa8a0),
            "Distortion" => (&DRIVE, 0xd6504a),
            "Modulation" => (&WAVES, 0x9462d6),
            "Delay" => (&DELAY, 0x4a78d8),
            "Reverb" => (&REVERB, 0x3aa06a),
            "Pitch" => (&PITCH, 0xc9559a),
            "Analyzer" => (&glyphs::LEVELS, 0x7d8a2e),
            _ => (&glyphs::MIXER, 0x74747c),
        }
    };
    let color = Color::rgb(color);
    let radius = side * 0.24;
    ui.c.fill_rrect(Rect::new(tile.x, tile.y + 1.0, side, side), radius, BLACK.with_alpha(80));
    ui.c.fill_rect_gradient(tile, color.mix(WHITE, 0.20), color.mix(BLACK, 0.16), radius);
    let at = side * 0.62;
    ui.c.icon_stroke(icon, Rect::new(tile.cx() - at / 2.0, tile.cy() - at / 2.0, at, at), WHITE, 1.8);
}

/// The picked plug-in, and what to do with it.
fn foot(ui: &mut Ui, s: &State, r: Rect, rows: usize, cols: usize) {
    let v = &s.plugin_picker;
    let t = ui.t;
    let language = Language::current();
    let b = body(r);
    let line = Rect::span(b.x, b.right(), r.bottom() - FOOT, r.bottom());
    let cy = line.cy();
    let picked = choices(s).get(v.selected).copied();
    let entry = picked.and_then(|(fx, index)| entries(s, fx).into_iter().find(|e| e.index == index));
    let mut right = line.right();
    let key = |ui: &mut Ui, right: f32, label: &str, act: Hit, main: bool| {
        let w = (pane::button_width(ui, label) + 12.0).max(84.0);
        let place = Rect::new(right - w, cy - 13.0, w, 26.0);
        pane::wide(ui, place, label, Action::PluginPicker(act), "", main);
        place.x - 8.0
    };
    if entry.is_some() && v.filter != 5 { right = key(ui, right, language.text("Choose"), Hit::Choose, true); }
    let more = Rect::new(right - 30.0, cy - 13.0, 30.0, 26.0);
    pane::sign(ui, more, &glyphs::MORE, Action::PluginPicker(Hit::More), language.text("More"), false);
    right = more.x - 14.0;
    // The pages, when there is more than fits.
    let max = max_first(s);
    if max > 0 && rows > 0 && cols > 0 {
        let first = v.first.min(max);
        let next = Rect::new(right - 22.0, cy - 11.0, 22.0, 22.0);
        let label = format!("{} / {}", first / rows + 1, max.div_ceil(rows) + 1);
        let w = ui.c.text_width(Font::new(13), &label) + 14.0;
        let page = Rect::new(next.x - w, next.y, w, next.h);
        let back = Rect::new(page.x - 22.0, next.y, 22.0, 22.0);
        ui.c.text_center(Font::new(13), page, t.text_dim, &label);
        for (place, step, icon) in [(back, -1, &glyphs::LEFT), (next, 1, &glyphs::RIGHT)] {
            let hot = hit(ui, place, Hit::Page(step), "");
            if hot { ui.c.fill_rrect(place, 5.0, t.button); }
            glyphs::draw(ui, icon, place, 11.0, if hot { t.glyph } else { t.text_dim });
        }
        right = back.x - 12.0;
    }
    let Some(e) = entry else { return };
    let w = (right - line.x).max(0.0);
    ui.c.text_clip(Font::new(15).bold(), line.x, cy - 17.0, w, t.text, &e.label);
    let maker = if e.builtin { "AQUILA" } else { e.vendor.as_str() };
    let about = [language.text(e.category), maker, db::format_label(e.format)].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("  ·  ");
    ui.c.text_clip(Font::new(13), line.x, cy + 2.0, w, t.text_dim, &about);
}

/// The order of the cards, to choose from.
pub(super) fn sort_menu(app: &mut App) {
    let v = &app.state.plugin_picker;
    let names = if v.filter == chains::FILTER { ["Name", "Favorites", "Category"] } else { ["Name", "Vendor", "Category"] };
    let now = v.sort as usize;
    let items = names.into_iter().enumerate()
        .map(|(i, name)| PItem::new(name, Cmd::Picker(Hit::SortBy(i as u8))).mark(Mark::Radio(i == now))).collect();
    open_menu(app, items);
}

/// What else can be done with the picked plug-ins.
pub(super) fn more_menu(app: &mut App) {
    let s = &app.state;
    let v = &s.plugin_picker;
    let some = !v.multi.is_empty();
    let item = |label: &'static str, hit: Hit, on: bool| {
        let item = PItem::new(label, Cmd::Picker(hit));
        if on { item } else { item.off() }
    };
    if v.filter == chains::FILTER {
        let one = chains::picked_one(v);
        let items = vec![
            item("New chain", Hit::ChainNew, true),
            item("Duplicate", Hit::ChainDuplicate, one.is_some()),
            item("Delete", Hit::ChainDelete, one == Some(true)),
            PItem::sep(),
            item("Import Chain…", Hit::ChainImport, true),
            item("Export Selected…", Hit::ChainExport, one.is_some()),
        ];
        return open_menu(app, items);
    }
    let hidden = v.filter == 5;
    let mut items = vec![
        item("Add to favorites", Hit::BulkFavorite(true), some),
        item("Remove from favorites", Hit::BulkFavorite(false), some),
        item(if hidden { "Show again" } else { "Hide" }, Hit::BulkBlacklist(!hidden), some),
    ];
    if !hidden && chains::allowed(v.target) { items.push(item("Save as chain", Hit::ChainCreate, v.multi.iter().any(|&(fx, _)| fx))); }
    items.push(PItem::sep());
    if let Some(&(fx, index)) = choices(s).get(v.selected) { items.push(item("Choose picture...", Hit::Picture(fx, index), true)); }
    let progress = crate::plugin_previews::progress();
    if cfg!(windows) {
        items.push(if progress.running { item("Cancel generation", Hit::CancelGeneration, true) } else { item("Generate previews", Hit::Generate, true) });
    }
    if progress.failed > 0 { items.push(item("Preview report", Hit::PreviewReport, true)); }
    items.push(item("Manage plugins", Hit::Manage, true));
    open_menu(app, items);
}

fn open_menu(app: &mut App, items: Vec<PItem>) {
    let (x, y) = app.top_hit(app.mouse.0, app.mouse.1).map_or(app.mouse, |h| (h.rect.x, h.rect.bottom() + 4.0));
    app.state.playlist.popup = Some(Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() });
}
