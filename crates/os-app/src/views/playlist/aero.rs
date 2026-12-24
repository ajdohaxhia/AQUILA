// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! FL Aero Playlist glass and timeline. Layout is in logical pixels.
use super::*;
use os_ui::aero::{ICE, SKY, WHITE, glass};

const EXTRA: f32 = 17.;

pub(super) fn expanded(s: &State, r: Rect) -> bool {
    s.fl_aero && r.w >= 790. && r.h >= 196.
}

// Both painting and the input geometry use the same inset, including detached windows.
pub(super) fn client(s: &State, r: Rect, client: Rect) -> Rect {
    if expanded(s, r) {
        Rect::new(client.x, client.y + EXTRA, client.w, client.h - EXTRA)
    } else {
        client
    }
}

pub(super) fn bar(ui: &mut Ui, r: Rect) -> Rect {
    let extra = Rect::new(r.x, r.y + 23., r.w, EXTRA);
    ui.hit(extra, Action::WinDrag(Win::Playlist), "Drag to move");
    let rail = Rect::new(r.x, r.y, r.w, 23. + EXTRA);
    ui.c.fill_rect_gradient(rail, ICE, Color::rgb(0x24a4eb), 0.);
    ui.c.fill_cell(Rect::new(rail.x, rail.y, rail.w, 1.), WHITE);
    ui.c.fill_cell(
        Rect::new(r.x, extra.bottom() - 1., r.w, 1.),
        WHITE.with_alpha(155),
    );
    // The detach control sits to the left of the three standard window buttons.
    let x = r.right() - 64.;
    super::super::window_buttons(
        ui,
        Win::Playlist,
        x,
        r.y + EXTRA * 0.5,
        ui.t.text_dim,
        ui.t.glyph,
    );
    Rect::new(
        r.x,
        r.y,
        x - super::super::WINDOW_DETACH_OFFSET - r.x,
        rail.h,
    )
    .inset(5.)
}

pub(super) fn face(ui: &mut Ui, b: Rect, active: bool, hot: bool) -> Color {
    let tint = match (active, hot) {
        (true, true) => Color::rgb(0x38eaff),
        (true, false) => Color::rgb(0x00c5fa),
        (false, true) => WHITE.mix(SKY, 0.26),
        _ => ICE,
    };
    glass(ui.c, b, tint, 7.);
    ui.t.text
}

pub(super) fn tool(ui: &mut Ui, b: Rect, icon: Icon, on: bool, hot: bool) {
    let ink = face(ui, b, on, hot);
    let r = Rect::new(b.cx() - 10., b.cy() - 10., 20., 20.);
    icons::draw(ui.c, icon, r, ink);
}

pub(super) fn dropdown(ui: &mut Ui, b: Rect, font: Font, label: &str, hot: bool) {
    let ink = face(ui, b, false, hot);
    let w = b.w - 29.;
    let font = ui.c.fit_font(font, label, w);
    let y = b.cy() - ui.c.line_height(font) * 0.5;
    ui.c.push_clip(b);
    ui.c.text_clip(font, b.x + 9., y, w, ink, label);
    icons::draw(
        ui.c,
        Icon::ArrowDown,
        Rect::new(b.right() - 17., b.cy() - 4., 11., 9.),
        ink,
    );
    ui.c.pop_clip();
}

// Align with the actual metrical grid, including time signature changes.
pub(super) fn ticks(ui: &mut Ui, g: &PGeom, r: Rect) {
    for (tick, end, _, _) in metered_lines(g, r.x, r.right(), 9.) {
        let x = g.x_of(tick as f32);
        ui.c.fill_cell(Rect::new(x, r.bottom() - 8., 1., 8.), WHITE.with_alpha(175));
        let span = g.x_of(end as f32) - x;
        let divisions = if g.mixed_meter() {
            1
        } else if span >= 40. {
            4
        } else if span >= 19. {
            2
        } else {
            1
        };
        for i in 1..divisions {
            let tx = x + span * i as f32 / divisions as f32;
            ui.c.fill_cell(
                Rect::new(tx, r.bottom() - 4., 1., 4.),
                WHITE.with_alpha(116),
            );
        }
    }
}

pub(super) fn marker(ui: &mut Ui, x: f32, r: Rect) {
    // Stay within the playback damage band. Keep the point on the playhead at the left edge.
    let y = r.bottom() - 1.;
    let (ink, _) = ui.t.appearance.details.head(ui.t, false, 1.5);
    for (w, top, bottom, color) in [
        (7.5, 10., -1., Color::rgb(0x005f74)),
        (7., 11., 0., WHITE),
        (6., 10., 1., ink),
        (4., 7., 1., ink.shade(-0.2)),
    ] {
        ui.c.fill_polygon(
            &[(x - w, y - top), (x + w, y - top), (x, y - bottom)],
            color,
        );
    }
}

pub(super) fn glow(ui: &mut Ui, grid: Rect, x: f32, color: Color) {
    for (radius, divisor) in [(6., 12), (4., 8), (2., 5)] {
        let band = Rect::new(x - radius, grid.y, radius * 2. + 1., grid.h);
        ui.c.fill_rect(band, color.with_alpha(color.a / divisor));
    }
}
