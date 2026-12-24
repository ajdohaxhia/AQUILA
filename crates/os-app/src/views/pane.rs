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
fn face(ui: &mut Ui, r: Rect, color: Color) {
    let px = 1.0 / ui.c.scale;
    ui.c.fill_rrect(r.outset(px), RADIUS + px, BLACK.with_alpha(80));
    ui.c.fill_rect_gradient(r, color.shade(0.045), color.shade(-0.03), RADIUS);
    ui.c.fill_rect(Rect::new(r.x + RADIUS, r.y, r.w - 2.0 * RADIUS, px), WHITE.with_alpha(40));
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

/// Keys side by side on one face, from `x`. Returns their right end.
pub(crate) fn tools(ui: &mut Ui, x: f32, cy: f32, keys: Vec<Tool>) -> f32 {
    const W: f32 = 28.0;
    let r = Rect::new(x, cy - H / 2.0, W * keys.len() as f32, H);
    let base = ui.t.button;
    face(ui, r, base);
    let count = keys.len();
    for (i, key) in keys.into_iter().enumerate() {
        let cell = Rect::new(r.x + W * i as f32, r.y, W, H);
        let hover = ui.hit(cell, key.action, key.hint);
        if key.on || hover {
            let color = if key.on { ui.t.main() } else { ui.t.button_hi };
            ui.c.push_clip(cell);
            ui.c.fill_rect_gradient(r, color.shade(0.045), color.shade(-0.035), RADIUS);
            ui.c.pop_clip();
        }
        if i + 1 < count {
            ui.c.fill_cell(Rect::new(cell.right() - 1.0 / ui.c.scale, cell.y, 1.0 / ui.c.scale, H), BLACK.with_alpha(85));
        }
        let ink = if key.on { os_theme::design::ink_on(ui.t.main()) } else { ui.t.glyph };
        glyphs::draw(ui, key.icon, cell, 15.0, ink);
    }
    r.right()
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
