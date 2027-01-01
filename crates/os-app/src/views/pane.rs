// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! What the bars of the Studio skin's editors are made of: menus, tools, fields and sliders, in one size.

use os_ui::tabler::TablerIcon;
use os_ui::{Color, Font, Rect};

use super::glyphs;
use crate::app::{Action, Ui};

/// Height of an editor's bar.
pub(crate) const BAR: f32 = 32.0;
/// Height of what stands on it.
const H: f32 = 22.0;
const RADIUS: f32 = 5.0;
const WHITE: Color = Color::rgb(0xffffff);
const BLACK: Color = Color::rgb(0x000000);

/// The bar's own face, a hairline under it.
pub(crate) fn bar(ui: &mut Ui, r: Rect) {
    let t = ui.t;
    ui.c.fill_rect_gradient(r, t.window_title.shade(0.022), t.window_title.shade(-0.012), 0.0);
    ui.c.fill_cell(Rect::new(r.x, r.bottom() - 1.0 / ui.c.scale, r.w, 1.0 / ui.c.scale), t.window_border);
}

/// The face under a control: lit from above.
pub(crate) fn face(ui: &mut Ui, r: Rect, color: Color) {
    let px = 1.0 / ui.c.scale;
    let light = ui.t.window_title.hsl().2 > 0.5;
    ui.c.fill_rrect(r.outset(px), RADIUS + px, BLACK.with_alpha(if light { 32 } else { 80 }));
    ui.c.fill_rect_gradient(r, color.shade(0.045), color.shade(-0.03), RADIUS);
    ui.c.fill_rect(Rect::new(r.x + RADIUS, r.y, r.w - 2.0 * RADIUS, px), WHITE.with_alpha(if light { 70 } else { 40 }));
}

fn words(ui: &mut Ui, font: Font, x: f32, cy: f32, color: Color, text: &str) {
    let y = cy - ui.c.line_height(font) / 2.0;
    ui.c.text(font, x, y, color, text);
}

/// A menu's name with its arrow, bare until the pointer is on it. Returns its right end.
pub(crate) fn menu(ui: &mut Ui, x: f32, cy: f32, label: &str, action: Action, hint: &str) -> f32 {
    let font = Font::new(13);
    let w = ui.c.text_width(font, label);
    let r = Rect::new(x, cy - H / 2.0, w + 28.0, H);
    let hover = ui.hit(r, action, hint.to_owned());
    if hover { ui.c.fill_rrect(r, RADIUS, ui.t.button); }
    let ink = if hover { ui.t.glyph } else { ui.t.text };
    words(ui, font, r.x + 8.0, cy, ink, label);
    glyphs::draw(ui, &glyphs::DOWN, Rect::new(r.x + 10.0 + w, r.y + 0.5, 12.0, H), 10.0, ink.with_alpha(170));
    r.right()
}

/// A field that opens a list: its colour if it has one, its text and the arrows. Returns its right end.
pub(crate) fn field(ui: &mut Ui, r: Rect, chip: Option<Color>, icon: Option<&TablerIcon>, label: &str, action: Action, hint: &str) -> f32 {
    let r = Rect::new(r.x, r.cy() - H / 2.0, r.w, H);
    let hover = ui.hit(r, action, hint.to_owned());
    let base = if hover { ui.t.button_hi } else { ui.t.button };
    face(ui, r, base);
    let mut x = r.x + 8.0;
    if let Some(color) = chip {
        ui.c.fill_rrect(Rect::new(x, r.cy() - 4.5, 9.0, 9.0), 2.5, color);
        x += 15.0;
    }
    if let Some(icon) = icon {
        glyphs::draw(ui, icon, Rect::new(x - 2.0, r.y, 14.0, r.h), 13.0, ui.t.text_dim);
        x += 16.0;
    }
    let font = Font::new(13);
    let y = r.cy() - ui.c.line_height(font) / 2.0;
    ui.c.text_clip(font, x, y, r.right() - 20.0 - x, ui.t.text, label);
    glyphs::draw(ui, &glyphs::UP_DOWN, Rect::new(r.right() - 17.0, r.y, 12.0, r.h), 11.0, ui.t.text_dim);
    r.right()
}

/// How wide `field` is around its text.
pub(crate) fn field_width(ui: &mut Ui, chip: bool, icon: bool, label: &str) -> f32 {
    let extra = 30.0 + if chip { 15.0 } else { 0.0 } + if icon { 16.0 } else { 0.0 };
    (ui.c.text_width(Font::new(13), label) + extra).ceil()
}

/// One of a row of keys on a shared face: its sign, what it does, what the hint says and whether it is on.
pub(crate) struct Tool<'a> {
    pub icon: &'a TablerIcon,
    pub action: Action,
    pub hint: String,
    pub on: bool,
}

/// Warning red fill used when the Delete / Erase tool is active so it cannot be mistaken for Select or Brush.
pub(crate) const DELETE_ACCENT: Color = Color::rgb(0xd94848);

/// Keys side by side on one face, from `x`. Returns their right end.
pub(crate) fn tools(ui: &mut Ui, x: f32, cy: f32, keys: Vec<Tool>) -> f32 {
    const W: f32 = 28.0;
    let r = Rect::new(x, cy - H / 2.0, W * keys.len() as f32, H);
    let base = ui.t.button;
    face(ui, r, base);
    let count = keys.len();
    for (i, key) in keys.into_iter().enumerate() {
        let cell = Rect::new(r.x + W * i as f32, r.y, W, H);
        let danger = matches!(
            key.action,
            Action::PlTool(crate::playlist::PlTool::Delete)
                | Action::PianoTool(crate::piano::Tool::Delete)
                | Action::Events(crate::events::EvAct::Tool(crate::events::Tool::Erase))
        );
        let active = if danger { DELETE_ACCENT } else { ui.t.main() };
        let hover = ui.hit(cell, key.action, key.hint);
        if key.on || hover {
            let color = if key.on { active } else { ui.t.button_hi };
            ui.c.push_clip(cell);
            ui.c.fill_rect_gradient(r, color.shade(0.045), color.shade(-0.035), RADIUS);
            ui.c.pop_clip();
        }
        if i + 1 < count {
            ui.c.fill_cell(Rect::new(cell.right() - 1.0 / ui.c.scale, cell.y, 1.0 / ui.c.scale, H), BLACK.with_alpha(85));
        }
        let ink = if key.on { os_theme::design::ink_on(active) } else { ui.t.glyph };
        glyphs::draw(ui, key.icon, cell, 15.0, ink);
    }
    r.right()
}

/// One of a row of words on a shared face.
pub(crate) struct Word<'a> {
    pub name: &'a str,
    pub action: Action,
    pub hint: &'a str,
    pub on: bool,
}

/// Words side by side on one face, over the whole of `r`: a choice among a few.
pub(crate) fn words_in(ui: &mut Ui, r: Rect, keys: Vec<Word>) {
    let base = ui.t.button;
    face(ui, r, base);
    let (count, px) = (keys.len(), 1.0 / ui.c.scale);
    let w = r.w / count.max(1) as f32;
    let lit = keys.iter().position(|k| k.on);
    for (i, key) in keys.into_iter().enumerate() {
        let cell = Rect::new(r.x + w * i as f32, r.y, w, r.h);
        let hover = ui.hit(cell, key.action, key.hint.to_owned());
        if key.on || hover {
            let color = if key.on { ui.t.main() } else { ui.t.button_hi };
            ui.c.push_clip(cell);
            ui.c.fill_rect_gradient(r, color.shade(0.045), color.shade(-0.035), RADIUS);
            ui.c.pop_clip();
        }
        if i + 1 < count && lit != Some(i) && lit != Some(i + 1) {
            ui.c.fill_cell(Rect::new(cell.right() - px, cell.y + 4.0, px, cell.h - 8.0), WHITE.with_alpha(40));
        }
        let ink = if key.on { os_theme::design::ink_on(ui.t.main()) } else { ui.t.text };
        let font = ui.c.fit_font(Font::new(13), key.name, w - 10.0);
        ui.c.text_center(font, cell, ink, key.name);
    }
}

/// A key with words. Returns its right end.
pub(crate) fn button(ui: &mut Ui, x: f32, cy: f32, label: &str, action: Action, hint: &str, on: bool) -> f32 {
    let font = Font::new(13);
    let r = Rect::new(x, cy - H / 2.0, ui.c.text_width(font, label).ceil() + 20.0, H);
    let hover = ui.hit(r, action, hint.to_owned());
    let color = if on { ui.t.main() } else if hover { ui.t.button_hi } else { ui.t.button };
    face(ui, r, color);
    let ink = if on { os_theme::design::ink_on(color) } else { ui.t.text };
    ui.c.text_center(font, r, ink, label);
    r.right()
}

/// How wide `button` is.
pub(crate) fn button_width(ui: &mut Ui, label: &str) -> f32 {
    ui.c.text_width(Font::new(13), label).ceil() + 20.0
}

/// A small slider at `value` (0..1) between the signs of less and more. `r` is the rail with its thumb's reach.
pub(crate) fn slider(ui: &mut Ui, r: Rect, value: f32, action: Action, hint: &str) {
    let hover = ui.hit(r, action, hint.to_owned());
    let rail = Rect::new(r.x, r.cy() - 1.5, r.w, 3.0);
    ui.c.fill_rrect(rail, 1.5, ui.t.sunken_dark);
    let x = r.x + 5.0 + value.clamp(0.0, 1.0) * (r.w - 10.0);
    ui.c.fill_circle(x, r.cy() + 0.75, 5.5, BLACK.with_alpha(80));
    ui.c.fill_circle(x, r.cy(), 5.0, if hover { WHITE } else { Color::rgb(0xcfcfd4) });
}

/// A zoom slider that ends at `right`, with the arrows of its direction before it. Returns where they begin.
pub(crate) fn zoom(ui: &mut Ui, right: f32, cy: f32, value: f32, vertical: bool, action: Action) -> f32 {
    let r = Rect::new(right - 74.0, cy - 8.0, 74.0, 16.0);
    slider(ui, r, value, action, if vertical { "Height" } else { "Zoom" });
    let (cx, ink) = (r.x - 10.0, ui.t.text_dim);
    if vertical {
        ui.c.line(cx, cy - 5.0, cx, cy + 5.0, 1.2, ink);
        for d in [-1.0, 1.0] { ui.c.polyline(&[(cx - 2.6, cy + d * 2.6), (cx, cy + d * 5.2), (cx + 2.6, cy + d * 2.6)], 1.2, ink); }
    } else {
        ui.c.line(cx - 5.0, cy, cx + 5.0, cy, 1.2, ink);
        for d in [-1.0, 1.0] { ui.c.polyline(&[(cx + d * 2.6, cy - 2.6), (cx + d * 5.2, cy), (cx + d * 2.6, cy + 2.6)], 1.2, ink); }
    }
    r.x - 27.0
}

/// A mute, solo or record key: its letter, in the colour that it lights up in.
pub(crate) fn letter(ui: &mut Ui, r: Rect, name: &str, lit: Option<Color>, action: Action, hint: &str) {
    let hover = ui.hit(r, action, hint.to_owned());
    let color = match lit { Some(color) => color, None if hover => ui.t.button_hi, None => ui.t.button };
    let px = 1.0 / ui.c.scale;
    ui.c.fill_rrect(r.outset(px), 4.0 + px, BLACK.with_alpha(70));
    ui.c.fill_rect_gradient(r, color.shade(0.05), color.shade(-0.035), 4.0);
    let ink = lit.map_or(ui.t.text, os_theme::design::ink_on);
    ui.c.text_center(Font::new(if r.h < 15.0 { 10 } else { 11 }).bold(), r, ink, name);
}

/// The name over a control, its value at the other end.
pub(crate) fn caption(ui: &mut Ui, r: Rect, name: &str, value: &str) {
    let font = Font::new(12);
    let y = r.cy() - ui.c.line_height(font) / 2.0;
    let room = ui.c.text_width(font, value);
    if !value.is_empty() { ui.c.text_right(font, r.right(), y, ui.t.text, value); }
    ui.c.text_clip(font, r.x, y, (r.w - room - 6.0).max(0.0), ui.t.text_dim, name);
}

/// A control's name before it, up to `right`. Returns where it begins.
pub(crate) fn before(ui: &mut Ui, right: f32, cy: f32, name: &str) -> f32 {
    let font = Font::new(12);
    let (w, y) = (ui.c.text_width(font, name), cy - ui.c.line_height(font) / 2.0);
    ui.c.text(font, right - w, y, ui.t.text_dim, name);
    right - w
}

/// A key with words over the whole of `r`.
pub(crate) fn wide(ui: &mut Ui, r: Rect, label: &str, action: Action, hint: &str, on: bool) {
    let hover = ui.hit(r, action, hint.to_owned());
    let color = if on { ui.t.main() } else if hover { ui.t.button_hi } else { ui.t.button };
    face(ui, r, color);
    let ink = if on { os_theme::design::ink_on(color) } else { ui.t.text };
    let font = ui.c.fit_font(Font::new(13), label, r.w - 10.0);
    ui.c.text_center(font, r, ink, label);
}

/// A key with a sign over the whole of `r`.
pub(crate) fn sign(ui: &mut Ui, r: Rect, icon: &TablerIcon, action: Action, hint: &str, on: bool) {
    let hover = ui.hit(r, action, hint.to_owned());
    let color = if on { ui.t.main() } else if hover { ui.t.button_hi } else { ui.t.button };
    face(ui, r, color);
    let ink = if on { os_theme::design::ink_on(color) } else { ui.t.glyph };
    glyphs::draw(ui, icon, r, 15.0_f32.min(r.h - 6.0), ink);
}

/// A key that adds what it names. Returns its right end.
pub(crate) fn add(ui: &mut Ui, x: f32, cy: f32, label: &str, action: Action) -> f32 {
    let label = crate::prefs::language::Language::current().text(label);
    let font = Font::new(11);
    let r = Rect::new(x, cy - 10.0, ui.c.text_width(font, label).ceil() + 34.0, 20.0);
    let hover = ui.hit(r, action, label.to_owned());
    face(ui, r, if hover { ui.t.button_hi } else { ui.t.button });
    glyphs::draw(ui, &glyphs::PLUS, Rect::new(r.x + 6.0, r.y, 16.0, r.h), 12.0, ui.t.glyph);
    let y = cy - ui.c.line_height(font) / 2.0;
    ui.c.text(font, r.x + 25.0, y, ui.t.text, label);
    r.right()
}

/// The box of something that is on or off.
pub(crate) fn tick(ui: &mut Ui, r: Rect, on: bool, hover: bool) {
    let px = 1.0 / ui.c.scale;
    let light = ui.t.window_title.hsl().2 > 0.5;
    let color = if on { ui.t.main() } else if hover { ui.t.button_hi } else { ui.t.button };
    ui.c.fill_rrect(r.outset(px), 3.5 + px, BLACK.with_alpha(if light { 34 } else { 90 }));
    ui.c.fill_rect_gradient(r, color.shade(0.05), color.shade(-0.03), 3.5);
    if on {
        let ink = os_theme::design::ink_on(color);
        let (cx, cy, d) = (r.cx(), r.cy(), r.w / 13.0);
        ui.c.polyline(&[(cx - 3.2 * d, cy + 0.2 * d), (cx - 1.0 * d, cy + 2.6 * d), (cx + 3.4 * d, cy - 2.8 * d)], 1.7 * d, ink);
    }
}

/// A box with its words, both of them the button.
#[allow(clippy::too_many_arguments)]
pub(crate) fn check(ui: &mut Ui, x: f32, cy: f32, w: f32, label: &str, action: Action, hint: &str, on: bool) {
    let r = Rect::new(x, cy - 9.0, w, 18.0);
    let hover = ui.hit(r, action, hint.to_owned());
    tick(ui, Rect::new(x, cy - 6.5, 13.0, 13.0), on, hover);
    let font = Font::new(13);
    let y = cy - ui.c.line_height(font) / 2.0;
    ui.c.text_clip(font, x + 20.0, y, w - 20.0, ui.t.text, label);
}

/// The playhead's handle in a ruler: a slim Logic-style tab pointing down, from `top` to `foot`.
pub(crate) fn playhead_tab(ui: &mut Ui, x: f32, top: f32, foot: f32) {
    let x = x.round() + 0.5;
    let shoulder = (top + 6.0).min(foot - 2.0);
    let shape = |d: f32| [(x - 5.0 - d, top - d), (x + 5.0 + d, top - d), (x + 5.0 + d, shoulder), (x, foot + d), (x - 5.0 - d, shoulder)];
    ui.c.fill_polygon(&shape(1.0), BLACK.with_alpha(95));
    ui.c.fill_polygon(&shape(0.0), Color::rgb(0xe9e9ec));
}

/// What a scroll bar looks like: its lane, and a round thumb in it from `at` over `len` when there is more to see.
pub(crate) fn thumb(ui: &mut Ui, lane: Rect, vertical: bool, at: f32, len: f32, more: bool, state: os_ui::kit::State) {
    thumb_in(ui, lane, vertical, at, len, more, state, None, None);
}

/// `thumb` with the colours a theme gives this lane and its thumb.
#[allow(clippy::too_many_arguments)]
pub(crate) fn thumb_in(
    ui: &mut Ui, lane: Rect, vertical: bool, at: f32, len: f32, more: bool, state: os_ui::kit::State, rail: Option<Color>, face: Option<Color>,
) {
    ui.c.fill_cell(lane, rail.unwrap_or(ui.t.scrollbar));
    if !more { return; }
    let thick = 7.0_f32.min(if vertical { lane.w } else { lane.h } - 2.0).max(2.0);
    let r = if vertical {
        Rect::new(lane.cx() - thick / 2.0, lane.y + at + 1.0, thick, (len - 2.0).max(8.0))
    } else {
        Rect::new(lane.x + at + 1.0, lane.cy() - thick / 2.0, (len - 2.0).max(8.0), thick)
    };
    let ink = if state.pressed { ui.t.text } else if state.hover || os_ui::kit::high_visibility() { ui.t.text_dim } else { ui.t.text_faint };
    ui.c.fill_rrect(r, thick / 2.0, face.map_or(ink, |face| if state.pressed || state.hover { face.mix(WHITE, 0.25) } else { face }));
}
