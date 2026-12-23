// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! FL Aero surfaces. Layout and targets stay in the shared editor.
use super::*;
use os_ui::aero::{self as glass, ICE, SKY, WHITE};
pub(super) use os_theme::fl_aero::INK;

pub(super) const DIM: Color = Color::rgb(0x18517c);
pub(super) const WAVES: [Color; 2] = [Color::rgb(0x35faff), Color::rgb(0xb4ff32)];
pub(super) const GRID: Color = Color::rgb(0x75eaff).with_alpha(43);

pub(super) fn button(c: &mut Canvas, r: Rect, st: State) -> Color {
    glass::button(c, r.inset(0.5), st);
    if st.disabled { DIM.with_alpha(136) } else { INK }
}

pub(super) fn toolbar(c: &mut Canvas, lay: &Layout) {
    glass::panel(c, Rect::new(2., 1., lay.w - 18., TOOLBAR_H - 2.), SKY, 8.);
    // Curl of light behind the menu row.
    let points: [_; 61] = std::array::from_fn(|i| {
        let t = i as f32 / 60.;
        (5. + t * (lay.grid_x - 12.), 52. + 19. * (t * 6. - 2.6).cos())
    });
    c.polyline(&points, 9., WHITE.with_alpha(41));
    c.polyline(&points, 1.2, WHITE.with_alpha(168));
    glass::glass(c, Rect::new(15., 59., 246., 28.), ICE, 12.);
    for (x, y, radius) in [(0., 0., 6.), (11., -12., 3.5), (1., -19., 2.)] {
        glass::orb(c, lay.grid_x - 28. + x, 72. + y, radius, SKY);
    }
}

pub(super) fn screen(c: &mut Canvas, r: Rect) {
    c.fill_rect_gradient(r, Color::rgb(0x02223e), Color::rgb(0x016685), 6.);
    c.stroke_rrect(r.inset(0.5), 6., 1., WHITE);
    c.stroke_rrect(r.inset(1.5), 5., 1., INK);
}

pub(super) fn empty(c: &mut Canvas, r: Rect) {
    // Abstract reflections only on the empty screen. Never mix them with audio.
    c.push_clip(r.inset(3.));
    for (phase, ink) in [(0., SKY), (1.4, WAVES[0])] {
        let line: [_; 101] = std::array::from_fn(|i| {
            let t = i as f32 * 0.01;
            (r.x + t * r.w, r.bottom() - r.h * (0.16 + 0.09 * (t * 5.2 + phase).cos()))
        });
        c.polyline(&line, 21., ink.with_alpha(17));
        c.polyline(&line, 7., ink.with_alpha(28));
        c.polyline(&line, 1., ink.with_alpha(130));
    }
    for (u, v, radius) in [(0.12, 0.61, 8.), (0.14, 0.52, 4.), (0.84, 0.74, 11.), (0.87, 0.66, 5.), (0.85, 0.59, 2.)] {
        glass::orb(c, r.x + r.w * u, r.y + r.h * v, radius, Color::rgb(0x059cc9));
    }
    let cx = r.cx();
    let cy = r.cy() - 13.;
    glass::orb(c, cx, cy, 22., Color::rgb(0x02baff));
    c.icon_stroke(&tabler::FOLDER, Rect::new(cx - 14., cy - 14., 28., 28.), WHITE, 1.9);
    c.text_center(Font::new(16).bold(), Rect::new(r.x, cy + 26., r.w, 24.), Color::rgb(0xe4faff), "Click to load a sample");
    c.pop_clip();
}
