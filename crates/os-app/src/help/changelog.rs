// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::{Hit, button, hit};
use crate::app::{Action, Scroll, State, Ui};
use crate::views::settings::{self, SAct};
use os_ui::{Color, Font, Rect};

fn changelog_rect(s: &State) -> Rect {
    let (width, height) = s.screen;
    let w = (width - 24.).clamp(220., 840.);
    let h = (height - 36.).clamp(180., 740.);
    Rect::new(
        ((width - w) / 2.).max(0.).round(),
        ((height - h) / 2.).max(0.).round(),
        w,
        h,
    )
}

pub fn changelog_body(s: &State) -> Rect {
    let r = changelog_rect(s);
    if s.studio { return Rect::new(r.x + 40., r.y + 82., r.w - 80., r.h - 96.); }
    Rect::new(r.x + 16., r.y + 117., r.w - 38., r.h - 130.)
}

pub(super) fn paint(ui: &mut Ui, s: &State) {
    let r = changelog_rect(s);
    let body = changelog_body(s);
    let st = &s.settings;
    let view = &st.help;
    let t = ui.t;

    ui.hit(r, Action::Settings(SAct::Body), "");
    if t.style.studio() { return studio(ui, s, r, body); }
    ui.c.fill_rrect(r.outset(4.), 10., Color::rgb(0x000000).with_alpha(80));
    ui.c.fill_rrect(r, 8., t.window_title);
    ui.c.fill_rrect(r.inset(1.), 7., t.s(0x25282b));

    ui.c.text_clip(
        Font::new(21).bold(),
        r.x + 16.,
        r.y + 12.,
        r.w - 98.,
        t.text,
        crate::change_log::LABEL,
    );
    button(
        ui,
        Rect::new(r.right() - 75., r.y + 12., 59., 26.),
        "Close",
        Hit::Close,
    );
    ui.c.text_clip(
        Font::new(12),
        r.x + 16.,
        r.y + 41.,
        r.w - 32.,
        t.text_dim,
        "Michael Lane Edition release history · available offline",
    );

    let search = Rect::new(r.x + 16., r.y + 61., r.w - 100., 30.);
    let hover = ui.hit(search, hit(Hit::Search), "Search the Change Log");
    crate::views::sunken(ui, search, t.sunken);
    settings::cell_text(
        ui,
        search,
        &view.text.text,
        view.focused.then_some(&view.text),
        hover,
    );
    if view.text.text.is_empty() {
        ui.c.text_clip(
            Font::new(12),
            search.x + 7.,
            search.y + 7.,
            search.w - 14.,
            t.text_dim,
            "Search by date or change",
        );
    }
    button(
        ui,
        Rect::new(search.right() + 7., search.y, 61., search.h),
        "Clear",
        Hit::Clear,
    );

    ui.c.text_clip(
        Font::new(12),
        body.x,
        r.y + 98.,
        body.w,
        t.text_dim,
        "Newest changes first",
    );
    rows(ui, s, body);
}

fn rows(ui: &mut Ui, s: &State, body: Rect) {
    let view = &s.settings.help;
    let offset = s.settings
        .scroll
        .clamp(0., (view.content_height.get() - body.h).max(0.));
    ui.c.push_clip(body);
    let total = crate::change_log::paint_rows(ui, body, offset, &view.text.text);
    ui.c.pop_clip();
    view.content_height.set(total);
    if total > body.h {
        crate::views::scrollbar(
            ui,
            Rect::new(body.right() + 7., body.y, 8., body.h),
            true,
            offset.min(total - body.h),
            body.h,
            total,
            Scroll::Settings,
        );
    }
}

/// The Studio skin: the light, the name and the search on one line over the list.
fn studio(ui: &mut Ui, s: &State, r: Rect, body: Rect) {
    use crate::views::{dialog::studio as sheet, glyphs};
    let t = ui.t;
    let view = &s.settings.help;
    let language = crate::prefs::language::Language::current();
    crate::views::sheet(ui, r);
    sheet::close(ui, Rect::new(r.x + 8., r.y + 8., 24., 22.), hit(Hit::Close));
    let line = r.y + 34.;
    let font = Font::new(20).bold();
    let name = language.text(crate::change_log::LABEL);
    let y = line - ui.c.line_height(font) / 2.;
    ui.c.text(font, r.x + 40., y, t.text, name);
    let left = r.x + 40. + ui.c.text_width(font, name) + 16.;
    let search = Rect::span((r.right() - 18. - 280.).max(left), r.right() - 18., line - 13., line + 13.);
    ui.hit(search, hit(Hit::Search), language.text("Search the Change Log"));
    sheet::well(ui, search, view.focused);
    glyphs::draw(ui, &glyphs::SEARCH, Rect::new(search.x + 5., search.y, 16., search.h), 13., t.text_dim);
    let font = Font::new(14);
    let high = ui.c.line_height(font);
    let y = (search.cy() - high / 2.).round();
    let area = Rect::span(search.x + 25., search.right() - 28., search.y, search.bottom());
    let field = &view.text;
    ui.c.push_clip(area);
    if field.text.is_empty() {
        ui.c.text_clip(font, area.x, y, area.w, t.text_faint, language.text("Search by date or change"));
    } else {
        let wide = ui.c.text_width(font, &field.text);
        if view.focused && field.all { ui.c.fill_rect(Rect::new(area.x, y, wide, high), t.main().with_alpha(120)); }
        ui.c.text(font, area.x, y, t.text, &field.text);
    }
    if view.focused && !field.all {
        let caret = ui.c.text_width(font, field.before_caret());
        ui.c.fill_rect(Rect::new(area.x + caret, y, 1., high), t.text);
    }
    ui.c.pop_clip();
    if !field.text.is_empty() {
        let clear = Rect::new(search.right() - 24., search.y, 22., search.h);
        let hot = ui.hit(clear, hit(Hit::Clear), language.text("Clear"));
        glyphs::draw(ui, &glyphs::CLOSE, clear, 10., if hot { t.glyph } else { t.text_dim });
    }
    ui.c.fill_cell(Rect::new(r.x + 1., r.y + 68., r.w - 2., 1. / ui.c.scale), Color::rgb(0).with_alpha(110));
    rows(ui, s, body);
}
