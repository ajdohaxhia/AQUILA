// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! The journey in the program (`os_journey`): the switch, what the opening screen shows, and the picture over the
//! tutorials. Nothing is said while somebody works. The story itself is in [`crate::story`].

use std::cell::RefCell;

use os_journey::PLACES;
use os_ui::{Color, Font, Rect};

use crate::app::Ui;
use crate::prefs::{self, language::Language, Check};

/// Off until somebody asks for it: AQUILA is a program for music, and this a way to learn it. With it AQUILA opens with the
/// story's own window (`start_page::cinema`).
pub(crate) const ON: Check = Check { key: "journey", label: "Story mode", default: false };

pub(crate) fn on() -> bool { prefs::check(&ON) }

/// What the opening screen shows: the week one has come to, the name of the place and the money, or nothing when it is
/// switched off.
pub(crate) fn opening() -> Option<(usize, String, String)> {
    if !on() { return None; }
    let p = crate::story::progress();
    let place = PLACES[os_journey::place(p.cash)].name;
    Some((p.week(), Language::current().text(place).to_owned(), os_journey::money(p.cash)))
}

struct Banner { place: (usize, usize), size: (u32, u32), px: Vec<u8> }

/// The place one has come to, over `r`, with the money and the way to the next one.
pub(crate) fn banner(ui: &mut Ui, r: Rect) {
    thread_local! { static KEPT: RefCell<Option<Banner>> = const { RefCell::new(None) }; }
    let Some((place, name, money)) = opening() else { return };
    let week = crate::story::progress().week();
    let k = ui.c.scale;
    let size = ((r.w * k).round().max(1.0) as u32, (r.h * k).round().max(1.0) as u32);
    KEPT.with_borrow_mut(|kept| {
        if kept.as_ref().is_none_or(|b| b.place != (place, week) || b.size != size) { *kept = picture(week, size, 12.0 * k).map(|px| Banner { place: (place, week), size, px }); }
        match kept { Some(b) => ui.c.image_rgba(r, size.0 as usize, size.1 as usize, &b.px), None => ui.c.fill_rrect(r, 12.0, Color::rgb(0x0b1016)) }
    });
    let white = Color::rgb(0xffffff);
    ui.c.text(Font::new(26).bold(), r.x + 20.0, r.bottom() - 54.0, white, &name);
    let font = Font::new(20).bold();
    let w = ui.c.text_width(font, &money);
    ui.c.text(font, r.right() - 20.0 - w, r.bottom() - 49.0, MONEY, &money);
    let line = Rect::new(r.x + 20.0, r.bottom() - 16.0, r.w - 40.0, 4.0);
    ui.c.fill_rrect(line, 2.0, white.with_alpha(70));
    let way = os_journey::way(crate::story::progress().cash);
    if way > 0.0 { ui.c.fill_rrect(Rect::new(line.x, line.y, (line.w * way).max(4.0), line.h), 2.0, MONEY); }
}

pub(crate) const MONEY: Color = Color::rgb(0x8df0a4);

/// The picture of `week` as wide as `size`, darker below, with round corners; not premultiplied.
fn picture(week: usize, (w, h): (u32, u32), radius: f32) -> Option<Vec<u8>> { Some(crate::help::story_pixels(os_journey::scene::of_week(week, w, h)?, radius)) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_off_until_it_is_asked_for_and_follows_the_story() {
        assert!(!on() && opening().is_none());
        prefs::set_check(&ON, true);
        assert_eq!(opening(), Some((0, "Bedroom".into(), "€0".into())));
        crate::story::keep(&os_journey::Progress { done: 21, cash: 3_390, ..Default::default() });
        assert_eq!(opening(), Some((21, "Studio".into(), "€3,390".into())));
        prefs::set_check(&ON, false);
        assert!(opening().is_none());
    }
}
