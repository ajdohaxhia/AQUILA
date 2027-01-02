// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::content::{Block, menu_groups};
use super::{Hit, Page, View, button, chapters, hit, results, topics, wrap_lines};
use crate::app::{Action, Scroll, State, Ui};
use crate::views::{dialog::studio as sheet, glyphs, settings::SAct};
use os_ui::{Color, Font, Rect};
use std::sync::OnceLock;

const BG: Color = Color::rgb(0x171b22);
const SIDEBAR: Color = Color::rgb(0x1e242e);
const PANEL: Color = Color::rgb(0x232b36);
const HOVER: Color = Color::rgb(0x2d3b4b);
const SELECTED: Color = Color::rgb(0x29425a);
const TEXT: Color = Color::rgb(0xf3f6fa);
const COPY: Color = Color::rgb(0xd9e1eb);
const MUTED: Color = Color::rgb(0xaab9ca);
const LINK: Color = Color::rgb(0x99caff);
const RULE: Color = Color::rgb(0x344154);
const HEADER: f32 = 69.;
const SIDE: f32 = 221.;
const READING_WIDTH: f32 = 792.;

/// What the guide is drawn in: its own colours, or in the Studio skin those of the rest of the program.
#[derive(Clone, Copy)]
pub(super) struct Look {
    studio: bool,
    bg: Color,
    sidebar: Color,
    pub(super) panel: Color,
    hover: Color,
    selected: Color,
    pub(super) text: Color,
    pub(super) copy: Color,
    pub(super) muted: Color,
    link: Color,
    rule: Color,
}

fn look(ui: &Ui) -> Look {
    let t = ui.t;
    if !t.style.studio() {
        return Look { studio: false, bg: BG, sidebar: SIDEBAR, panel: PANEL, hover: HOVER, selected: SELECTED, text: TEXT, copy: COPY, muted: MUTED, link: LINK, rule: RULE };
    }
    let lift = |k| t.menu_panel.mix(t.text, k);
    Look { studio: true, bg: t.menu_panel, sidebar: t.sunken_dark, panel: lift(0.045), hover: lift(0.1), selected: t.main().with_alpha(120), text: t.text, copy: t.text.mix(t.menu_panel, 0.1), muted: t.text_dim, link: t.main().mix(t.text, 0.3), rule: lift(0.12) }
}

fn tr(text: &str) -> &str { crate::prefs::language::Language::current().text(text) }

fn rect((w, h): (f32, f32), detached: bool) -> Rect {
    if detached {
        return Rect::new(0., 0., w, h);
    }
    let width = (w - 24.).clamp(270., 1180.);
    let height = (h - 36.).clamp(205., 860.);
    Rect::new(
        ((w - width) / 2.).max(0.).round(),
        ((h - height) / 2.).max(0.).round(),
        width,
        height,
    )
}

fn sidebar(r: Rect) -> f32 {
    if r.w >= 820. && r.h >= HEADER + 77. + 28. * chapters().len() as f32 {
        SIDE
    } else {
        0.
    }
}

pub(super) fn body(screen: (f32, f32), detached: bool) -> Rect {
    let r = rect(screen, detached);
    let available = (r.w - sidebar(r) - 52.).max(60.);
    let width = available.min(READING_WIDTH);
    let x = r.x + sidebar(r) + 22. + (available - width) * 0.5;
    Rect::new(x, r.y + HEADER + 15., width, (r.h - HEADER - 30.).max(1.))
}

type Picture = (usize, usize, Vec<u32>);
type PictureEntry = (&'static str, &'static [u8], OnceLock<Option<Picture>>);
macro_rules! shot {
    ($key:literal, $file:literal) => {
        ($key, include_bytes!($file) as &[u8], OnceLock::new())
    };
}

fn image(name: &str) -> Option<&'static Picture> {
    static SHOTS: [PictureEntry; 15] = [
        shot!("workspace", "../../../../docs/assets/guide/workspace.jpg"),
        shot!("audio", "../../../../docs/assets/guide/audio.jpg"),
        shot!("midi", "../../../../docs/assets/guide/midi.jpg"),
        shot!("browser", "../../../../docs/assets/guide/browser.jpg"),
        shot!("controls", "../../../../docs/assets/guide/controls.jpg"),
        shot!("visibility", "../../../../docs/assets/guide/visibility.jpg"),
        shot!("mixer", "../../../../docs/assets/guide/mixer.jpg"),
        shot!("piano", "../../../../docs/assets/guide/piano.jpg"),
        shot!("playlist", "../../../../docs/assets/guide/playlist.jpg"),
        shot!("arranger", "../../../../docs/assets/guide/arranger.jpg"),
        shot!("rack", "../../../../docs/assets/guide/rack.jpg"),
        shot!("picker", "../../../../docs/assets/guide/picker.jpg"),
        shot!("warp", "../../../../docs/assets/guide/warp.jpg"),
        shot!(
            "playlist-menu",
            "../../../../docs/assets/guide/playlist-menu.jpg"
        ),
        shot!("piano-menu", "../../../../docs/assets/guide/piano-menu.jpg"),
    ];
    SHOTS
        .iter()
        .find(|(key, ..)| *key == name)
        .and_then(|(_, bytes, cache)| {
            cache
                .get_or_init(|| crate::wallpaper::decode(bytes))
                .as_ref()
        })
        .or_else(|| crate::plugin_artwork::stock(name))
}

pub(super) fn picture_for(name: &str) -> Option<&'static Picture> {
    image(name.split_once(" | ").map_or(name, |(key, _)| key))
}

fn caption(name: &str) -> &str {
    name.split_once(" | ").map_or(name, |(_, caption)| caption)
}

pub(super) fn paint(ui: &mut Ui, s: &State, detached: bool) {
    let view = &s.guide;
    let r = rect(s.screen, detached);
    let body = body(s.screen, detached);
    let side = sidebar(r);
    ui.hit(r, Action::Settings(SAct::Body), "");
    let look = look(ui);
    if look.studio {
        if detached { ui.c.fill_rect(r, look.bg); } else { crate::views::sheet(ui, r); }
        // What there is to read runs down the whole left side, under the light that closes the sheet.
        let px = 1. / ui.c.scale;
        let line = Color::rgb(0).with_alpha(110);
        if side > 0. {
            let rail = if detached { Rect::new(r.x, r.y, side, r.h) } else { Rect::new(r.x + px, r.y + px, side - px, r.h - 2. * px) };
            ui.c.push_clip(rail);
            ui.c.fill_rrect(Rect::new(rail.x, rail.y, rail.w + 20., rail.h), if detached { 0. } else { 12. }, Color::rgb(0).with_alpha(38));
            ui.c.pop_clip();
            ui.c.fill_cell(Rect::new(rail.right(), rail.y, px, rail.h), line);
            navigation(ui, view, Rect::span(rail.x, rail.right(), r.y + 31., rail.bottom()), look);
        }
        ui.c.fill_cell(Rect::new(r.x + side, r.y + HEADER - 1., r.w - side - px, px), line);
        header(ui, view, r, detached, look);
    } else {
        if !detached {
            ui.c.fill_rrect(r.outset(5.), 12., Color::rgb(0).with_alpha(105));
        }
        ui.c.fill_rrect(r, if detached { 0. } else { 8. }, look.bg);
        ui.c.fill_rect(Rect::new(r.x, r.y + HEADER - 1., r.w, 1.), look.rule);
        header(ui, view, r, detached, look);
        if side > 0. {
            let rail = Rect::new(r.x + 1., r.y + HEADER, side - 1., r.h - HEADER - 1.);
            ui.c.fill_rect(rail, look.sidebar);
            ui.c.fill_rect(Rect::new(rail.right(), rail.y, 1., rail.h), look.rule);
            navigation(ui, view, rail, look);
        }
    }

    let offset = view
        .scroll
        .clamp(0., (view.search.content_height.get() - body.h).max(0.));
    ui.c.push_clip(body);
    ui.clip_hit_rect(body, |ui| {
        let mut reader = Reader {
            ui,
            look,
            body,
            y: body.y - offset,
        };
        if view.searching() {
            reader.search_results(view);
        } else {
            match view.page {
                Page::Home => reader.home(),
                Page::Tours => reader.tours(),
                Page::Story => reader.story(s),
                Page::Chapter(index) => reader.chapter(index),
                Page::Topic(index) => reader.article(index),
            }
        }
        view.search
            .content_height
            .set((reader.y - body.y + offset + 6.).max(0.));
    });
    ui.c.pop_clip();

    let total = view.search.content_height.get();
    if total > body.h {
        crate::views::scrollbar(
            ui,
            Rect::new(r.right() - 14., body.y, 8., body.h),
            true,
            offset.min(total - body.h),
            body.h,
            total,
            Scroll::Guide,
        );
    }
    if view.picture
        && let Some(name) = view.topic().and_then(|index| topics()[index].picture)
    {
        lightbox(ui, r, name, look);
    }
}

fn header(ui: &mut Ui, view: &View, r: Rect, detached: bool, look: Look) {
    let roomy = r.w >= 660.;
    let show_detach = detached || crate::workspace_visibility::shown(super::DETACH_VISIBILITY);
    let dock = if detached { tr("Dock") } else { tr("Detach") };
    if look.studio {
        // The light, the name of the guide, and at the right the search and the window's key, all on one line.
        sheet::close(ui, Rect::new(r.x + 8., r.y + 8., 24., 22.), hit(Hit::Close));
        let line = r.y + HEADER / 2.;
        let mut right = r.right() - 18.;
        if show_detach {
            let w = ui.c.text_width(Font::new(13), dock) + 22.;
            button(ui, Rect::new(right - w, line - 13., w, 26.), dock, Hit::Detach);
            right -= w + 10.;
        }
        let left = r.x + if sidebar(r) > 0. { sidebar(r) + 22. } else { 40. };
        let font = Font::new(20).bold();
        let name = tr("User Guide");
        let wide = ui.c.text_width(font, name).min((right - left) * 0.4);
        let home = Rect::new(left, line - 14., wide, 28.);
        ui.hit(home, hit(Hit::Home), tr("User Guide home"));
        let y = line - ui.c.line_height(font) / 2.;
        ui.c.text_clip(font, left, y, wide + 1., look.text, name);
        let from = (right - 300.).max(home.right() + 14.);
        search_field(ui, view, Rect::new(from, line - 13., (right - from).max(60.), 26.), look);
        return;
    }
    let left = r.x + 16.;
    let close = Rect::new(r.right() - 68., r.y + 11., 52., 26.);
    let detach = Rect::new(close.x - 79., close.y, 71., close.h);
    button(ui, close, tr("Close"), Hit::Close);
    if show_detach {
        button(ui, detach, dock, Hit::Detach);
    }
    let home = Rect::new(
        left,
        r.y + 10.,
        if roomy { 185. } else { (r.w - 162.).max(75.) },
        29.,
    );
    ui.hit(home, hit(Hit::Home), tr("User Guide home"));
    ui.c.text_clip(
        Font::new(if roomy { 22 } else { 19 }).bold(),
        left,
        home.y - 1.,
        home.w,
        look.text,
        tr("User Guide"),
    );
    let sx = if roomy {
        r.x + sidebar(r).max(180.) + 17.
    } else {
        left
    };
    let sy = r.y + if roomy { 15. } else { 40. };
    let right = if roomy {
        if show_detach {
            detach.x - 17.
        } else {
            close.x - 17.
        }
    } else {
        r.right() - 16.
    };
    search_field(ui, view, Rect::new(
        sx,
        sy,
        (right - sx).max(60.).min(625.),
        if roomy { 37. } else { 23. },
    ), look);
}

fn search_field(ui: &mut Ui, view: &View, search: Rect, look: Look) {
    let clear = Rect::new(search.right() - 33., search.y, 33., search.h);
    ui.hit(search, hit(Hit::Search), tr("Search the User Guide (Ctrl+K)"));
    let mut lead = 9.;
    if look.studio {
        sheet::well(ui, search, view.search.focused);
        glyphs::draw(ui, &glyphs::SEARCH, Rect::new(search.x + 5., search.y, 16., search.h), 13., look.muted);
        lead = 25.;
    } else {
        ui.c.fill_rrect(search, 5., if view.search.focused { look.link } else { look.rule });
        ui.c.fill_rrect(search.inset(1.), 4., look.sidebar);
    }
    let font = Font::new(14);
    let line = ui.c.line_height(font);
    let y = (search.cy() - line / 2.).round();
    let field = &view.search.text;
    let empty = field.text.is_empty();
    let text = Rect::new(
        search.x + lead,
        search.y + 1.,
        search.w - lead - if empty { 9. } else { 33. },
        search.h - 2.,
    );
    ui.c.push_clip(text);
    if empty {
        ui.c.text_clip(
            font,
            text.x,
            y,
            text.w,
            look.muted,
            tr("Search articles, tools and shortcuts"),
        );
    } else {
        let caret = ui.c.text_width(font, field.before_caret());
        let x = text.x - (caret - text.w + 2.).max(0.);
        if view.search.focused && field.all {
            let width = ui.c.text_width(font, &field.text);
            ui.c.fill_rect(Rect::new(x, y, width, line), look.selected);
        }
        ui.c.text(font, x, y, look.text, &field.text);
        if view.search.focused && !field.all {
            ui.c.fill_rect(Rect::new(x + caret, y, 1., line), look.text);
        }
    }
    if empty && view.search.focused {
        ui.c.fill_rect(Rect::new(text.x, y, 1., line), look.link);
    }
    ui.c.pop_clip();
    if empty { return; }
    if look.studio {
        let hot = ui.hit(clear, hit(Hit::Clear), tr("Clear"));
        glyphs::draw(ui, &glyphs::CLOSE, clear, 10., if hot { ui.t.glyph } else { look.muted });
    } else {
        button(ui, clear.inset(2.), "×", Hit::Clear);
    }
}

fn navigation(ui: &mut Ui, view: &View, rail: Rect, look: Look) {
    let mut row = Rect::new(rail.x + 10., rail.y + 9., rail.w - 20., 27.);
    nav_row(
        ui,
        row,
        if crate::prefs::language::Language::current().english() { "Home" } else { tr("Overview") },
        Hit::Home,
        view.page == Page::Home && !view.searching(),
        look,
    );
    row.y += 28.;
    nav_row(ui, row, tr("Tutorials"), Hit::Tours, view.page == Page::Tours && !view.searching(), look);
    if crate::journey::on() {
        row.y += 28.;
        nav_row(ui, row, crate::story::text().word("story"), Hit::Story(crate::story::Do::Here), view.page == Page::Story && !view.searching(), look);
    }
    row.y += 38.;
    if !look.studio {
        ui.c.text_clip(
            Font::new(11).bold(),
            row.x + 8.,
            row.y,
            row.w - 16.,
            look.muted,
            tr("CONTENTS"),
        );
        row.y += 19.;
    }
    let current = match view.page {
        Page::Home | Page::Tours | Page::Story => None,
        Page::Chapter(index) => Some(index),
        Page::Topic(index) => Some(topics()[index].chapter),
    };
    for (index, chapter) in chapters().iter().enumerate() {
        nav_row(
            ui,
            row,
            chapter.title,
            Hit::Section(index),
            current == Some(index),
            look,
        );
        row.y += 28.;
    }
}

fn nav_row(ui: &mut Ui, r: Rect, title: &'static str, action: Hit, active: bool, look: Look) {
    let hover = ui.hit(r, hit(action), title);
    if look.studio {
        let main = ui.t.main();
        if active { ui.c.fill_rrect(r, 6., main); } else if hover { ui.c.fill_rrect(r, 6., look.hover); }
        let ink = if active { os_theme::design::ink_on(main) } else { look.text };
        let font = Font::new(14);
        let y = r.cy() - ui.c.line_height(font) / 2.;
        ui.c.text_clip(font, r.x + 10., y, r.w - 16., ink, title);
        return;
    }
    if active || hover {
        ui.c.fill_rrect(r, 5., if active { look.selected } else { look.hover });
    }
    if active {
        ui.c.fill_rrect(Rect::new(r.x, r.y + 5., 2., r.h - 10.), 1., look.link);
    }
    ui.c.text_clip(
        Font::new(13),
        r.x + 8.,
        r.cy() - 8.,
        r.w - 13.,
        if active { look.text } else { look.copy },
        title,
    );
}

pub(super) struct Reader<'a, 'ui> {
    pub(super) ui: &'a mut Ui<'ui>,
    pub(super) look: Look,
    pub(super) body: Rect,
    pub(super) y: f32,
}

impl Reader<'_, '_> {
    pub(super) fn text(&mut self, value: &str, font: Font, color: Color, indent: f32, leading: f32) {
        let width = (self.body.w - indent).max(1.);
        for line in wrap_lines(self.ui, font, value, width) {
            if self.y + leading > self.body.y && self.y < self.body.bottom() {
                self.ui
                    .c
                    .text_clip(font, self.body.x + indent, self.y, width, color, &line);
            }
            self.y += leading;
        }
    }

    fn title(&mut self, title: &str) {
        self.text(title, Font::new(28).bold(), self.look.text, 0., 33.);
        self.y += 8.;
    }

    fn copy(&mut self, value: &str) {
        self.text(
            &value.replace("**", "").replace('`', ""),
            Font::new(15),
            self.look.copy,
            0.,
            21.,
        );
        self.y += 12.;
    }

    fn label(&mut self, value: &str) {
        self.text(value, Font::new(13), self.look.muted, 0., 18.);
        self.y += 6.;
    }

    fn card(&mut self, r: Rect, title: &str, description: &str, action: Hit) {
        if r.bottom() <= self.body.y || r.y >= self.body.bottom() {
            return;
        }
        let hover = self.ui.hit(r, hit(action), title.to_owned());
        let look = self.look;
        let face = if hover { look.hover } else { look.panel };
        if look.studio {
            sheet::card_in(self.ui, r, Some(face), None);
        } else {
            self.ui.c.fill_rrect(r, 6., look.rule);
            self.ui.c.fill_rrect(r.inset(1.), 5., face);
        }
        let font = Font::new(15).bold();
        let title_lines = wrap_lines(self.ui, font, title, r.w - 25.);
        for (index, line) in title_lines.iter().take(2).enumerate() {
            self.ui.c.text_clip(
                font,
                r.x + 12.,
                r.y + 7. + 18. * index as f32,
                r.w - 24.,
                if look.studio { look.text } else { look.link },
                line,
            );
        }
        let dy = 9. + 18. * title_lines.len().min(2) as f32;
        let small = Font::new(12);
        let lines = wrap_lines(self.ui, small, description, r.w - 25.);
        for (index, line) in lines
            .iter()
            .take(((r.h - dy - 5.) / 16.).max(0.) as usize)
            .enumerate()
        {
            self.ui.c.text_clip(
                small,
                r.x + 12.,
                r.y + dy + 16. * index as f32,
                r.w - 24.,
                self.look.muted,
                line,
            );
        }
    }

    fn row(&mut self, index: usize, description: &str) {
        let topic = &topics()[index];
        let height = if self.body.w < 425. { 70. } else { 53. };
        let row = Rect::new(self.body.x, self.y, self.body.w, height);
        self.card(row, topic.title, description, Hit::Topic(index));
        self.y += height + 7.;
    }

    fn home(&mut self) {
        self.title(tr("Learn AQUILA"));
        self.copy(tr("Make a first beat, record a performance or look up a tool while you work. The whole guide is available offline."));
        let columns = if self.body.w >= 555. { 2 } else { 1 };
        let width = (self.body.w - 10. * (columns - 1) as f32) / columns as f32;
        for (index, chapter) in chapters().iter().enumerate() {
            let x = self.body.x + (index % columns) as f32 * (width + 10.);
            let y = self.y + (index / columns) as f32 * 84.;
            self.card(
                Rect::new(x, y, width, 75.),
                chapter.title,
                chapter.intro,
                Hit::Section(index),
            );
        }
        self.y += chapters().len().div_ceil(columns) as f32 * 84.;
    }

    /// The tutorials: a click on one begins it over the window.
    fn tours(&mut self) {
        self.title(tr("Tutorials"));
        if crate::journey::on() {
            let r = Rect::new(self.body.x, self.y + 2., self.body.w, 168.);
            if r.bottom() > self.body.y && r.y < self.body.bottom() { crate::journey::banner(self.ui, r); super::story::door(self.ui, r); }
            self.y += 188.;
        }
        let columns = if self.body.w >= 555. { 2 } else { 1 };
        let width = (self.body.w - 10. * (columns - 1) as f32) / columns as f32;
        let mut index = 0;
        for group in super::tour::groups() {
            self.text(group.title, Font::new(17).bold(), self.look.text, 0., 24.);
            self.y += 6.;
            for (k, tour) in group.tours.iter().enumerate() {
                let r = Rect::new(self.body.x + (k % columns) as f32 * (width + 10.), self.y + (k / columns) as f32 * 50., width, 42.);
                self.tour(r, tour, index);
                index += 1;
            }
            self.y += group.tours.len().div_ceil(columns) as f32 * 50. + 14.;
        }
    }

    fn tour(&mut self, r: Rect, tour: &super::tour::Tour, index: usize) {
        if r.bottom() <= self.body.y || r.y >= self.body.bottom() { return; }
        let hover = self.ui.hit(r, hit(Hit::Tour(index)), tour.title);
        let look = self.look;
        let face = if hover { look.hover } else { look.panel };
        if look.studio { sheet::card_in(self.ui, r, Some(face), None); } else { self.ui.c.fill_rrect(r, 6., face); }
        let main = self.ui.t.main();
        let dot = (r.x + 22., r.cy());
        if super::tour::finished(tour.id) {
            self.ui.c.fill_circle(dot.0, dot.1, 9., Color::rgb(0x34b36a));
            self.ui.c.polyline(&[(dot.0 - 4., dot.1), (dot.0 - 1., dot.1 + 3.2), (dot.0 + 4.2, dot.1 - 3.4)], 1.8, Color::rgb(0xffffff));
        } else {
            self.ui.c.fill_circle(dot.0, dot.1, 9., main);
            self.ui.c.fill_polygon(&[(dot.0 - 2.6, dot.1 - 4.2), (dot.0 + 4.4, dot.1), (dot.0 - 2.6, dot.1 + 4.2)], os_theme::design::ink_on(main));
        }
        let time = format!("{}′", tour.minutes);
        let tw = self.ui.c.text_width(Font::new(12), &time);
        let font = Font::new(15);
        let y = r.cy() - self.ui.c.line_height(font) / 2.;
        self.ui.c.text_clip(font, r.x + 42., y, r.w - 42. - tw - 22., look.text, tour.title);
        let y = r.cy() - self.ui.c.line_height(Font::new(12)) / 2.;
        self.ui.c.text(Font::new(12), r.right() - tw - 12., y, look.muted, &time);
    }

    fn chapter(&mut self, index: usize) {
        let chapter = &chapters()[index];
        self.toolbar(&[("‹ Home", Hit::Home)]);
        self.title(chapter.title);
        self.copy(chapter.intro);
        for index in chapter.topics.clone() {
            let topic = &topics()[index];
            let description = if super::content::translated() {
                topic.blocks.iter().find_map(|block| match block { Block::Paragraph(s) => Some(*s), _ => None })
            } else { None };
            self.row(index, description.unwrap_or(topic.keywords));
        }
    }

    fn search_results(&mut self, view: &View) {
        let matches = results(&view.search.text.text);
        self.title(tr("Search results"));
        if matches.is_empty() {
            self.copy(tr("No matching articles. Try a shorter phrase, a control name or a shortcut."));
            return;
        }
        let suffix = if matches.len() == 1 {
            "article"
        } else {
            "articles"
        };
        self.label(&format!(
            "{} {suffix} · {}",
            matches.len(), tr("Enter opens the first result")
        ));
        for index in matches {
            self.row(index, chapters()[topics()[index].chapter].title);
        }
    }

    fn toolbar(&mut self, buttons: &[(&str, Hit)]) {
        let mut x = self.body.x;
        for &(label, action) in buttons {
            let label = tr(label);
            let width =
                (self.ui.c.text_width(Font::new(13), label) + 18.).min(self.body.right() - x);
            if width < 25. {
                break;
            }
            if self.y + 25. > self.body.y && self.y < self.body.bottom() {
                button(self.ui, Rect::new(x, self.y, width, 25.), label, action);
            }
            x += width + 8.;
        }
        self.y += 33.;
    }

    fn article(&mut self, index: usize) {
        let topic = &topics()[index];
        let chapter = &chapters()[topic.chapter];
        let show = topic.destination.is_some() && super::spotlight::enabled();
        let buttons = [("‹ Back", Hit::Back), ("Show me where", Hit::ShowWhere)];
        self.toolbar(&buttons[..if show { 2 } else { 1 }]);
        self.label(chapter.title);
        self.title(topic.title);
        for (position, block) in topic.blocks.iter().enumerate() {
            match *block {
                Block::Paragraph(value) => self.copy(value),
                Block::Heading(value) => {
                    self.y += 5.;
                    self.text(value, Font::new(18).bold(), self.look.text, 0., 23.);
                    self.y += 5.;
                }
                Block::ListItem(value, numbered) => {
                    let value = value.replace("**", "").replace('`', "");
                    let (marker, text) = if numbered {
                        value
                            .split_once(". ")
                            .map_or((String::new(), value.as_str()), |(n, text)| {
                                (format!("{n}."), text)
                            })
                    } else {
                        ("•".to_owned(), value.as_str())
                    };
                    if self.y + 22. > self.body.y && self.y < self.body.bottom() {
                        self.ui.c.text_clip(
                            Font::new(14).bold(),
                            self.body.x + 1.,
                            self.y,
                            23.,
                            self.look.link,
                            &marker,
                        );
                    }
                    self.text(text, Font::new(15), self.look.copy, 25., 21.);
                    self.y += 5.;
                }
                Block::MenuReference(filter) => {
                    self.text(tr("Command reference"), Font::new(18).bold(), self.look.text, 0., 27.);
                    for (_, menu, items) in
                        menu_groups().filter(|(index, ..)| filter.is_none_or(|menu| menu == *index))
                    {
                        if filter.is_none() {
                            self.text(tr(menu), Font::new(16).bold(), self.look.text, 0., 24.);
                        }
                        for item in items {
                            let shortcut = if item.shortcut.is_empty() {
                                String::new()
                            } else {
                                format!("  ·  {}", item.shortcut)
                            };
                            self.text(
                                &format!("{}{}", tr(item.label), shortcut),
                                Font::new(14),
                                self.look.copy,
                                8.,
                                20.,
                            );
                        }
                        self.y += 14.;
                    }
                }
            }
            if position == 0
                && let Some(name) = topic.picture
            {
                self.figure(name, 342.);
            }
        }
        let links: Vec<_> = topic
            .related
            .iter()
            .filter_map(|title| super::content::topic_index(title))
            .collect();
        if !links.is_empty() {
            self.y += 12.;
            self.text(tr("Related articles"), Font::new(18).bold(), self.look.text, 0., 27.);
            for related in links {
                self.row(related, chapters()[topics()[related].chapter].title);
            }
        }
        self.y += 8.;
        let mut neighbors = Vec::new();
        if index > chapter.topics.start {
            neighbors.push(("‹ Previous article", Hit::Topic(index - 1)));
        }
        if index + 1 < chapter.topics.end {
            neighbors.push(("Next article ›", Hit::Topic(index + 1)));
        }
        if !neighbors.is_empty() {
            self.toolbar(&neighbors);
        }
    }

    fn figure(&mut self, name: &str, limit: f32) {
        let Some(picture) = picture_for(name) else {
            return;
        };
        let (w, h, pixels) = picture;
        let scale = (self.body.w / *w as f32).min(limit / *h as f32).min(1.);
        let width = (*w as f32 * scale).round();
        let height = (*h as f32 * scale).round();
        let r = Rect::new(self.body.x, self.y + 2., width, height);
        if r.bottom() > self.body.y && r.y < self.body.bottom() {
            let hover = self.ui.hit(r, hit(Hit::Picture), tr("Enlarge picture"));
            self.ui
                .c
                .fill_rect(r.outset(1.), if hover { self.look.link } else { self.look.rule });
            self.ui.c.image(r, *w, *h, pixels);
        }
        self.y += height + 9.;
        if self.look.studio { self.label(caption(name)); } else { self.label(&format!("{} · Click to enlarge", caption(name))); }
        self.y += 9.;
    }
}

fn lightbox(ui: &mut Ui, r: Rect, name: &str, look: Look) {
    let Some((w, h, pixels)) = picture_for(name) else {
        return;
    };
    ui.hit(r, hit(Hit::Picture), tr("Close picture"));
    if look.studio { ui.c.fill_rrect(r.inset(1.), 11., look.bg); } else { ui.c.fill_rect(r, look.bg); }
    let scale = ((r.w - 36.) / *w as f32).min((r.h - 86.) / *h as f32);
    let width = (*w as f32 * scale).round();
    let height = (*h as f32 * scale).round();
    let image = Rect::new(
        r.cx() - width / 2.,
        r.cy() - height / 2. + 2.,
        width,
        height,
    );
    ui.c.fill_rect(image.outset(1.), look.rule);
    ui.c.image(image, *w, *h, pixels);
    ui.c.text_clip(
        Font::new(13),
        r.x + 16.,
        r.bottom() - 26.,
        r.w - 32.,
        look.copy,
        caption(name),
    );
    button(
        ui,
        Rect::new(r.right() - 114., r.y + 9., 98., 26.),
        tr("Close picture"),
        Hit::Picture,
    );
}
