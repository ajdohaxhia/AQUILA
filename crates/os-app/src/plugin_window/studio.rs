// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! A plug-in's window in the Studio skin: the light that closes it, its settings and its menu at the left, its name in
//! the middle, its preset at the right; under them, when they are asked for, its pages and its channel's controls.

use super::*;
use crate::views::glyphs;
use os_ui::tabler::TablerIcon;

const WHITE: Color = Color::rgb(0xffffff);
const BLACK: Color = Color::rgb(0x000000);
const RADIUS: f32 = 5.0;

pub(super) fn on(st: &State) -> bool { st.frame_palette.style.studio() }

fn tr(text: &str) -> &str { crate::prefs::language::Language::current().text(text) }

// ---------------------------------------------------------------- places

pub(super) const CLOSE: Rect = Rect { x: 5.0, y: 4.0, w: 20.0, h: 20.0 };
pub(super) const GEAR: Rect = Rect { x: 31.0, y: 4.0, w: 26.0, h: 20.0 };
pub(super) const MENU: Rect = Rect { x: 60.0, y: 4.0, w: 26.0, h: 20.0 };
/// Where what follows the menu may begin.
pub(super) const LEAD: f32 = 92.0;

/// The window's own keys at the right end: hide, and grow for an editor that can.
pub(super) fn minimize(st: &State) -> Rect { Rect::new(st.size().0 - 25.0 - max_w(st), 5.0, 18.0, 18.0) }
pub(super) fn maximize(st: &State) -> Rect { Rect::new(st.size().0 - 25.0, 5.0, 18.0, 18.0) }

/// The preset's menu with the keys to the one before and the one after.
pub(super) fn presets(st: &State) -> Rect {
    let right = st.size().0 - 31.0 - max_w(st) - if st.show_detach { DETACH_SPACE } else { 0.0 };
    let w = ((right - LEAD) * 0.42).clamp(PRESETS_W, 176.0);
    let left = (right - w).max(LEAD);
    Rect::new(left, 4.0, (right - left).max(0.0), 20.0)
}

/// The key that turns the plug-in on and off.
fn power(dx: f32) -> Rect { Rect::new(337.0 + dx, TITLE_H + 7.0, 24.0, 20.0) }

// ---------------------------------------------------------------- parts

fn face(c: &mut Canvas, r: Rect, color: Color) {
    let px = 1.0 / c.scale;
    c.fill_rrect(r.outset(px), RADIUS + px, BLACK.with_alpha(80));
    c.fill_rect_gradient(r, color.shade(0.045), color.shade(-0.03), RADIUS);
    c.fill_rect(Rect::new(r.x + RADIUS, r.y, r.w - 2.0 * RADIUS, px), WHITE.with_alpha(40));
}

fn sign(c: &mut Canvas, icon: &TablerIcon, r: Rect, size: f32, ink: Color) {
    let width = (size * 0.092).clamp(1.15, 2.0);
    c.icon_stroke(icon, Rect::new(r.cx() - size / 2.0, r.cy() - size / 2.0, size, size), ink, width);
}

fn middle(c: &mut Canvas, f: Font, cx: f32, cy: f32, ink: Color, text: &str) {
    let w = c.text_width(f, text);
    let y = cy - c.line_height(f) / 2.0;
    c.text(f, cx - w / 2.0, y, ink, text);
}

/// The frame's ground, under everything.
pub(super) fn ground(c: &mut Canvas, st: &State, w: f32, h: f32) {
    let p = &st.frame_palette;
    let px = 1.0 / c.scale;
    c.fill_rect(Rect::new(0.0, 0.0, w, h), p.menu_panel);
    c.fill_rect_gradient(Rect::new(0.0, 0.0, w, TITLE_H), p.window_title.shade(0.03), p.window_title.shade(-0.01), 0.0);
    c.fill_rect(Rect::new(0.0, TITLE_H - px, w, px), p.window_border);
}

pub(super) fn title(c: &mut Canvas, st: &State, w: f32) {
    let p = &st.frame_palette;
    // The light.
    let red = Color::rgb(0xff5f57);
    c.fill_circle(CLOSE.cx(), CLOSE.cy(), 6.5, red.mix(BLACK, 0.25));
    c.fill_circle(CLOSE.cx(), CLOSE.cy(), 6.0, red);
    // Its settings, lit while they show, and its menu.
    if st.strip { face(c, GEAR, p.main()); }
    let ink = if st.strip { os_theme::design::ink_on(p.main()) } else { p.glyph };
    icon_at(c, crate::icons::Icon::Gear, GEAR.cx(), GEAR.cy(), 15.0, ink);
    let patch = st.info.target == "ML Patch";
    if !patch { sign(c, &glyphs::MORE, MENU, 15.0, p.glyph); }
    let mut lead = if patch { MENU.x } else { LEAD };
    if let Some(r) = proportional_size_handle(st) {
        face(c, r, p.button);
        let text = st.sizing.as_ref().map(|s| {
            let (rx, ry) = (s.asked.0 as f32 / s.editor.0.max(1.0), s.asked.1 as f32 / s.editor.1.max(1.0));
            format!("{:.0}%", if (rx - 1.0).abs() > (ry - 1.0).abs() { rx } else { ry } * 100.0)
        });
        middle(c, Font::new(11), r.cx(), r.cy(), p.text, text.as_deref().unwrap_or(tr("Drag to size")));
        lead = r.right() + 6.0;
    }
    // The preset.
    let b = presets(st);
    if !patch && b.w >= 60.0 {
        let menu = Rect::new(b.x, b.y, b.w - 38.0, b.h);
        face(c, menu, p.button);
        let f = Font::new(12);
        let y = menu.cy() - c.line_height(f) / 2.0;
        c.text_clip(f, menu.x + 8.0, y, menu.w - 24.0, p.text, st.preset.as_deref().unwrap_or(tr("Presets")));
        sign(c, &glyphs::UP_DOWN, Rect::new(menu.right() - 15.0, menu.y, 11.0, menu.h), 10.0, p.text_dim);
        sign(c, &glyphs::LEFT, Rect::new(b.right() - 34.0, b.y, 16.0, b.h), 13.0, p.glyph);
        sign(c, &glyphs::RIGHT, Rect::new(b.right() - 16.0, b.y, 16.0, b.h), 13.0, p.glyph);
    }
    let mut end = if patch { w - 31.0 - max_w(st) } else { b.x };
    if let Some(r) = export_rect(st) {
        face(c, r, p.main());
        middle(c, Font::new(12), r.cx(), r.cy(), os_theme::design::ink_on(p.main()), tr("Export MP4"));
        end = r.x;
    }
    if st.show_detach {
        // A window that leaves its place.
        let r = detach_rect(st);
        let ink = if !st.can_attach { p.text_faint } else if st.hover_detach || st.detached { p.main() } else { p.glyph };
        let (x, y) = (r.cx() - 5.0, r.cy() - 5.0);
        c.polyline(&[(x + 4.0, y + 1.5), (x + 0.5, y + 1.5), (x + 0.5, y + 9.5), (x + 8.5, y + 9.5), (x + 8.5, y + 6.0)], 1.2, ink);
        c.line(x + 4.5, y + 5.5, x + 10.0, y, 1.2, ink);
        c.polyline(&[(x + 6.6, y), (x + 10.0, y), (x + 10.0, y + 3.4)], 1.2, ink);
    }
    sign(c, &glyphs::MINIMIZE, minimize(st), 12.0, p.glyph);
    if max_w(st) > 0.0 { sign(c, &glyphs::GROW, maximize(st), 12.0, p.glyph); }

    // Its name, or for as long as there is something to say, that.
    let off = st.off_hint.map(crate::app::off_text).or_else(|| st.box_hint.map(|k| st.box_text(k)));
    let hint = if st.hover_detach && st.show_detach {
        if !st.can_attach { "This editor is detached under Wayland" } else if st.detached { "Attach plugin window" } else { "Detach plugin window" }
    } else if let Some(off) = &off {
        off
    } else if st.misc {
        &st.misc_ui.hint
    } else {
        &st.hint
    };
    let room = (end - 10.0 - lead).max(0.0);
    let (text, f, ink) = if hint.trim().is_empty() {
        (st.info.name.clone(), Font::new(13).bold(), p.text)
    } else {
        (tr(hint).replace('\t', "   "), Font::new(12), p.text_dim)
    };
    let f = c.fit_font(f, &text, room);
    let tw = c.text_width(f, &text).min(room);
    // In the middle of the window when it fits there, else of what is left.
    let x = (w / 2.0 - tw / 2.0).clamp(lead, (lead + room - tw).max(lead));
    let y = CLOSE.cy() + 0.5 - c.line_height(f) / 2.0;
    c.text_clip(f, x, y, room.min(tw + 1.0), ink, &text);
}

pub(super) fn strip(c: &mut Canvas, st: &State, w: f32) {
    let p = &st.frame_palette;
    let px = 1.0 / c.scale;
    let dx = w - STRIP_RIGHT;
    c.fill_rect(Rect::new(0.0, TITLE_H, w, STRIP_H), p.menu_panel);
    c.fill_rect(Rect::new(0.0, TITLE_H + STRIP_H - px, w, px), p.window_border);
    // Its pages, the last one the settings: keys on one face.
    let n = st.pages.len();
    let (first, last) = (st.routing_strip().tab(0), st.routing_strip().tab(n));
    let group = Rect::span(first.x + 2.0, last.right() - 4.0, first.y + 9.0, first.y + 35.0);
    face(c, group, p.button);
    let cell_w = group.w / (n + 1) as f32;
    for i in 0..=n {
        let cell = Rect::new(group.x + cell_w * i as f32, group.y, cell_w, group.h);
        let active = if i == n { st.misc } else { !st.misc && st.page == i };
        if active {
            c.push_clip(cell);
            c.fill_rect_gradient(group, p.main().shade(0.045), p.main().shade(-0.035), RADIUS);
            c.pop_clip();
        }
        if i < n { c.fill_cell(Rect::new(cell.right() - px, cell.y, px, cell.h), BLACK.with_alpha(85)); }
        let ink = if active { os_theme::design::ink_on(p.main()) } else { p.glyph };
        let icon = if i == n { crate::icons::Icon::Wrench } else { page_icon(st.pages[i]) };
        icon_at(c, icon, cell.cx(), cell.cy(), 17.0, ink);
    }
    paint_routing(c, st);
    if let Some(r) = st.modulation_toggle() {
        let on = st.modulation_shown();
        face(c, r, if on { p.main() } else { p.button });
        middle(c, Font::new(11), r.cx(), r.cy(), if on { os_theme::design::ink_on(p.main()) } else { p.text }, "Mod");
    }
    if st.on_visible() {
        let r = power(dx);
        face(c, r, if st.info.enabled { p.main() } else { p.button });
        sign(c, &glyphs::POWER, r, 13.0, if st.info.enabled { os_theme::design::ink_on(p.main()) } else { p.glyph });
    }
    // An effect has no channel of its own.
    if !st.channel() { return; }
    for (k, x, name) in [(Knob::Pan, 383.0, "Pan"), (Knob::Vol, 417.0, "Vol"), (Knob::Pitch, 451.0, "Pitch")] {
        let look = os_ui::kit::KnobLook::Mixer { halo: 13.0, arc: true };
        os_ui::kit::knob(c, p, x + dx, TITLE_H + 17.0, 10.0, st.knob_value(k), k != Knob::Vol, look, os_ui::kit::State::NORMAL);
        note(c, x + dx, name);
    }
    let track = match st.displayed_track() { 0 => "\u{2013}".to_owned(), t => t.to_string() };
    for (r, text, name) in [(range_rect(dx), st.info.range.to_string(), "Range"), (track_rect(dx), track, "Track")] {
        well(c, p, r, &text);
        note(c, r.cx(), if name == "Track" { tr(name) } else { name });
    }
}

/// A menu over the whole of `r`.
pub(super) fn menu(c: &mut Canvas, st: &State, r: Rect, text: &str) {
    let p = &st.frame_palette;
    face(c, r, p.button);
    let f = Font::new(12);
    let y = r.cy() - c.line_height(f) / 2.0;
    c.text_clip(f, r.x + 8.0, y, r.w - 26.0, p.text, text);
    sign(c, &glyphs::UP_DOWN, Rect::new(r.right() - 16.0, r.y, 11.0, r.h), 10.0, p.text_dim);
}

/// A sunken box with a number.
pub(super) fn well(c: &mut Canvas, p: &os_theme::Palette, r: Rect, text: &str) {
    let r = Rect::new(r.x, r.y - 1.0, r.w, 20.0_f32.min(r.h));
    let px = 1.0 / c.scale;
    c.fill_rrect(r.outset(px), RADIUS + px, WHITE.with_alpha(22));
    c.fill_rrect(r, RADIUS, p.sunken_dark);
    middle(c, Font::new(13), r.cx(), r.cy(), p.text, text);
}

/// A control's name under it.
pub(super) fn note(c: &mut Canvas, cx: f32, name: &str) {
    let f = c.fit_font(Font::new(10), name, 44.0);
    middle(c, f, cx, TITLE_H + 38.5, os_theme::current().text_dim, name);
}
