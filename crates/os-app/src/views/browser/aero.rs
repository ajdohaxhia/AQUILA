// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! FL Aero library dock. Geometry is shared with the scroll and popup code.
use super::*;
use os_ui::{
    Font,
    aero::{self as glass, BLUE, ICE, SKY, WHITE},
};

pub(super) fn header_height(s: &State) -> f32 {
    if super::super::browser_content(s).h >= 600. {
        94.
    } else {
        72.
    }
}
pub(super) fn title(s: &State) -> Rect {
    let c = super::super::browser_content(s);
    let tall = header_height(s) > 72.;
    Rect::new(
        c.x + 5.,
        c.y + if tall { 17. } else { 3. },
        (c.w - 9.).max(1.),
        if tall { 36. } else { 31. },
    )
}
// Carry the glass under the resize target. Controls still use browser_content,
// so the splitter has its full width even when only a narrow seam is visible.
fn panel_rect(r: Rect, detached: bool, right: bool) -> Rect {
    let (left, trailing) = match (detached, right) {
        (true, _) => (5., 4.),
        (false, true) => (2., 4.),
        (false, false) => (5., 2.),
    };
    Rect::new(r.x + left, r.y + 1., (r.w - left - trailing).max(0.), (r.h - 3.).max(0.))
}

pub(super) fn backdrop(ui: &mut Ui, s: &State, r: Rect) {
    ui.c.push_clip(r);
    crate::wallpaper::aero(ui);
    // Keep the horizon clear under the lower edge of the tree and soften
    // the sky behind the text. Repaint from the wallpaper on partial damage.
    let panel = panel_rect(r, s.native_view == Some(crate::app::Win::Browser), super::super::browser_right(s));
    if panel.h > 8. {
        ui.c.fill_rect_gradient(
            panel,
            ICE.with_alpha(187),
            Color::rgb(0x9feefb).with_alpha(42),
            10.,
        );
        ui.c.stroke_rrect(panel.inset(0.5), 10., 1., Color::rgb(0x225784));
        ui.c.stroke_rrect(panel.inset(1.5), 9., 1., WHITE.with_alpha(236));
    }
    ui.c.pop_clip();
}
pub(super) fn header(ui: &mut Ui, s: &State, filter: bool) {
    let language = Language::current();
    let r = title(s);
    glass::glass(ui.c, r, SKY, 10.);
    let at = menu_at(s);
    let open = s
        .playlist
        .popup
        .as_ref()
        .is_some_and(|p| p.x == at.0 && p.y == at.1);
    let menu = Rect::new(r.right() - 28., r.y + 3., 25., r.h - 6.);
    let hot = ui.hit(menu, Action::BrowserMenu, language.text("Browser options"));
    if hot || open {
        glass::glass(ui.c, menu, ICE, 7.);
    }
    icons::draw(
        ui.c,
        Icon::ArrowDown,
        Rect::new(menu.cx() - 9., menu.cy() - 8., 18., 17.),
        ui.t.text,
    );
    let mut x = menu.x - 2.;
    for (icon, action, hint) in [
        (None, Action::BrowserReread, super::REFRESH_HINT),
        (
            Some(Icon::ArrowUp),
            Action::BrowserCollapse,
            "Collapse structure (Ctrl+Up)",
        ),
        (None, Action::BrowserSupportedFiles, "Supported files only"),
    ] {
        let refresh = action == Action::BrowserReread;
        let files = action == Action::BrowserSupportedFiles;
        if (refresh && !crate::workspace_visibility::shown(super::REFRESH_VISIBILITY)) || (files && !filter) {
            continue;
        }
        x -= 22.;
        let b = Rect::new(x, r.cy() - 11., 22., 22.);
        let hot = ui.hit(b, action, language.text(hint));
        let active = files && s.browser_file_filter.supported_only;
        if hot || active {
            let tint = if active { glass::lime(ui.c) } else { ICE };
            glass::glass(ui.c, b, tint, 6.);
        }
        if let Some(icon) = icon {
            icons::draw(ui.c, icon, b.inset(3.), ui.t.text);
        } else if refresh {
            super::refresh_icon(ui.c, b.inset(3.), ui.t.text);
        } else {
            let (x, y) = (b.cx(), b.cy());
            ui.c.fill_polygon(
                &[
                    (x - 6., y - 5.),
                    (x + 6., y - 5.),
                    (x + 1.5, y),
                    (x + 1.5, y + 4.),
                    (x - 1.5, y + 6.),
                    (x - 1.5, y),
                ],
                ui.t.text,
            );
        }
    }
    let label = language.text("Browser");
    let w = (x - r.x - 14.).max(0.);
    let font = (10..=20)
        .rev()
        .map(|n| Font::new(n).bold())
        .find(|&f| ui.c.text_width(f, label) <= w)
        .unwrap_or(Font::new(10).bold());
    let y = r.cy() - ui.c.line_height(font) * 0.5;
    ui.c.text_clip(font, r.x + 12., y + 1., w, WHITE.with_alpha(196), label);
    ui.c.text_clip(font, r.x + 12., y, w, ui.t.text, label);

    let field = Rect::new(r.x + 8., r.bottom() + 6., (r.w - 16.).max(1.), 28.);
    search_box(ui, s, field);
    icons::draw(
        ui.c,
        Icon::Search,
        Rect::new(field.x + 7., field.cy() - 8., 16., 16.),
        ui.t.text,
    );
}

pub(super) fn search(ui: &mut Ui, r: Rect, focused: bool) {
    let radius = (r.h / 2.).min(13.);
    ui.c.fill_rect_gradient(r, Color::rgb(0x7ab8e2), Color::rgb(0xdffaff), radius);
    ui.c.stroke_rrect(r.inset(0.5), radius, 1., WHITE);
    ui.c.stroke_rrect(
        r.inset(1.5),
        radius - 1.,
        if focused { 2. } else { 1. },
        if focused { BLUE } else { Color::rgb(0x3977a1) },
    );
    ui.c.fill_rect_gradient(
        r.inset(3.),
        ICE.with_alpha(98),
        WHITE.with_alpha(62),
        radius - 2.,
    );
}

pub(super) fn folder(ui: &mut Ui, x: f32, cy: f32, row: &Row, searching: bool) {
    let open = row.open == Some(true);
    if !searching {
        let points = if open {
            [(x - 10., cy - 3.), (x, cy - 3.), (x - 5., cy + 4.)]
        } else {
            [(x - 8., cy - 5.), (x - 8., cy + 5.), (x - 1., cy)]
        };
        ui.c.fill_polygon(&points.map(|(x, y)| (x, y + 1.)), WHITE.with_alpha(200));
        ui.c.fill_polygon(&points, ui.t.text);
    }
    // Main folders and expandable categories are blue, leaf groups are gold.
    let gold = row.depth >= 2 || row.key == "1:Current project";
    let (tint, edge) = if gold {
        (Color::rgb(0xffc510), Color::rgb(0x9e5700))
    } else {
        (BLUE, Color::rgb(0x03468a))
    };
    let body = Rect::new(x + 5., cy - 6., 22., 16.);
    let tab = Rect::new(body.x, body.y - 4., 11., 8.);
    ui.c.fill_rrect(
        Rect::new(body.x + 1., body.y + 2., body.w, body.h),
        3.,
        Color::rgb(0x003554).with_alpha(93),
    );
    ui.c.fill_rrect(tab, 2.5, edge);
    ui.c.fill_rect_gradient(tab.inset(1.), WHITE, tint, 2.);
    ui.c.fill_rrect(body, 3., edge);
    ui.c.fill_rrect(body.inset(1.), 2., WHITE);
    let front = if open {
        Rect::new(body.x - 1., body.y + 3., body.w + 2., body.h - 3.)
    } else {
        body
    };
    glass::glass(ui.c, front, tint, 3.);
    ui.c.stroke_rrect(front.inset(0.5), 3., 1., edge);
}

#[test]
fn glass_dock_keeps_a_narrow_seam_on_both_sides() {
    let dock = Rect::new(120., 35., 215., 800.);
    let left = panel_rect(dock, false, false);
    let right = panel_rect(dock, false, true);
    let floating = panel_rect(dock, true, false);
    assert_eq!(dock.right() - left.right(), 2.);
    assert_eq!(right.x - dock.x, 2.);
    assert_eq!((left.x, right.right()), (floating.x, floating.right()));
    assert_eq!((floating.x - dock.x, dock.right() - floating.right()), (5., 4.));
}
