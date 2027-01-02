// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! What AQUILA opens with for who comes to work: the last songs as they look in the Playlist, templates, what one does in
//! front of people, a song with others, the tutorials. Nothing moves and nothing sounds. Who follows the story (a switch in
//! Settings) finds its window instead (`start_page`), which also holds what both of them share.

use std::path::{Path, PathBuf};
use std::sync::mpsc;

use os_ui::tabler::{self, TablerIcon};
use os_ui::{Color, Font, Rect};

use crate::app::{Action, State, Ui};
use crate::new_tracks::TINTS;
use crate::prefs::{self, language::Language};
use crate::start_page::{when, Do, Song, Start, SHOW};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page { #[default] Recent, Templates, Club, Together, Tutorials }

const PAGES: [(Page, &str, TablerIcon); 5] = [
    (Page::Recent, "Recent", CLOCK), (Page::Templates, "Templates", GRID), (Page::Club, "Club", tabler::MICROPHONE), (Page::Together, "Together", PEOPLE), (Page::Tutorials, "Tutorials", CAP),
];

// Outlines on the same grid of 24 as the others.
const CLOCK: TablerIcon = TablerIcon { filled: false, d: "M 21 12 C 21 16.971 16.971 21 12 21 C 7.029 21 3 16.971 3 12 C 3 7.029 7.029 3 12 3 C 16.971 3 21 7.029 21 12 Z M 12 7 L 12 12 L 15.5 14" };
const GRID: TablerIcon = TablerIcon { filled: false, d: "M 4 4 L 10 4 L 10 10 L 4 10 Z M 14 4 L 20 4 L 20 10 L 14 10 Z M 4 14 L 10 14 L 10 20 L 4 20 Z M 14 14 L 20 14 L 20 20 L 14 20 Z" };
const PEOPLE: TablerIcon = TablerIcon { filled: false, d: "M 12.5 7.5 C 12.5 9.433 10.933 11 9 11 C 7.067 11 5.5 9.433 5.5 7.5 C 5.5 5.567 7.067 4 9 4 C 10.933 4 12.5 5.567 12.5 7.5 Z M 2.5 20 C 2.5 16.5 5 14.5 9 14.5 C 13 14.5 15.5 16.5 15.5 20 M 15.5 4.4 C 17 4.9 18 6.1 18 7.6 C 18 9.1 17 10.3 15.5 10.8 M 18 14.9 C 20.2 15.7 21.5 17.5 21.5 20" };
const CAP: TablerIcon = TablerIcon { filled: false, d: "M 2 9.5 L 12 5 L 22 9.5 L 12 14 Z M 22 9.5 L 22 15 M 6 11.5 L 6 16 C 7.5 18 9.5 19 12 19 C 14.5 19 16.5 18 18 16 L 18 11.5" };

const SIDE: Color = Color::rgb(0x17181b);
const GROUND: Color = Color::rgb(0x1f2124);
const CARD: Color = Color::rgb(0x292b30);
const WELL: Color = Color::rgb(0x131417);
const TEXT: Color = Color::rgb(0xeff0f2);
const DIM: Color = Color::rgb(0xa4a8b0);
const WHITE: Color = Color::rgb(0xffffff);

/// Cards beside each other, and how many are shown.
const ACROSS: usize = 4;
const DOWN: usize = 3;
pub(crate) const MANY: usize = ACROSS * DOWN;

/// A song as it looks from far away.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Look {
    /// The lane, where it begins and ends in parts of the whole, the colour.
    clips: Vec<(u8, f32, f32, Color)>,
    lanes: u8,
    bpm: f64,
    key: Option<String>,
    seconds: f64,
    cover: Option<Sleeve>,
}

/// The cover of a song, small and with its words, and its colours alone: a few squares that are spread out behind it.
#[derive(Debug, Clone, PartialEq)]
struct Sleeve { cover: Vec<u8>, haze: Vec<u8> }

impl Sleeve {
    const SIDE: usize = 320;
    const HAZE: usize = 8;

    fn of(p: &os_model::Project) -> Option<Sleeve> {
        use crate::covers;
        let m = os_release::Metadata::from_store(p.info.release_metadata.as_deref()?)?;
        let cover = covers::Cover::read(&m.cover)?;
        let photo = covers::square(covers::PHOTOS[cover.picture?], Self::SIDE as u32)?;
        // Its colours come from the picture alone: words would leave a pale cloud.
        let (px, each) = (photo.data(), Self::SIDE / Self::HAZE);
        let haze = (0..Self::HAZE * Self::HAZE).flat_map(|k| {
            let (x, y) = (k % Self::HAZE * each, k / Self::HAZE * each);
            let mean = |c: usize| (0..each * each).map(|n| usize::from(px[((y + n / each) * Self::SIDE + x + n % each) * 4 + c])).sum::<usize>() / (each * each);
            [0, 1, 2].map(|c| (mean(c) * 17 / 10 + 14).min(210) as u8).into_iter().chain([255])
        }).collect();
        let cover = covers::make(photo, (&m.title, 1.0), (&m.artist, 1.0), cover.look).px;
        Some(Sleeve { cover: crate::help::round_pixels(cover, 9.0), haze })
    }

    /// The cover on a ground of its own colours, or that ground alone, where the song itself is to be seen.
    fn paint(&self, ui: &mut Ui, r: Rect, alone: bool) {
        let (k, round) = (ui.c.scale, ui.c.scale * 6.0);
        let (w, h) = ((r.w * ui.c.scale).round().max(1.0) as u32, (r.h * ui.c.scale).round().max(1.0) as u32);
        type Kept = Vec<((usize, u32, u32, bool), Vec<u8>)>;
        thread_local!(static KEPT: std::cell::RefCell<Kept> = const { std::cell::RefCell::new(Vec::new()) });
        let key = (self.cover.as_ptr() as usize, w, h, alone);
        KEPT.with_borrow_mut(|kept| {
            if !kept.iter().any(|q| q.0 == key) {
                kept.retain(|q| (q.0.1, q.0.2) == (w, h));
                if kept.len() >= 2 * MANY { kept.clear(); }
                let Ok(mut c) = os_ui::Canvas::new(w, h, 1.0) else { return };
                let all = Rect::new(0.0, 0.0, w as f32, h as f32);
                let wide = Rect::new(0.0, 0.5 * (all.h - all.w), all.w, all.w);
                c.image_rgba(wide, Self::HAZE, Self::HAZE, &self.haze);
                c.fill_rect(all, Color::rgb(0).with_alpha(if alone { 130 } else { 60 }));
                if !alone {
                    let side = (0.86 * all.h).round();
                    let at = Rect::new((0.5 * (all.w - side)).round(), (0.5 * (all.h - side)).round(), side, side);
                    for n in 1..=9 {
                        let f = n as f32 * k;
                        c.fill_rrect(Rect::new(at.x - f, at.y - f + 2.0 * k, at.w + 2.0 * f, at.h + 2.0 * f), 3.0 * k + f, Color::rgb(0).with_alpha(13));
                    }
                    c.image_rgba(at, Self::SIDE, Self::SIDE, &self.cover);
                    c.stroke_rrect(at, 3.0 * k, 0.5 * k, WHITE.with_alpha(40));
                }
                kept.push((key, crate::help::round_pixels(c.pixmap, round)));
            }
            if let Some((_, px)) = kept.iter().find(|q| q.0 == key) { ui.c.image_rgba(r, w as usize, h as usize, px); }
        });
    }
}

/// Lanes a card has room for.
const LANES: usize = 14;

fn color(c: os_model::Rgb) -> Color { Color::rgb(u32::from(c.r) << 16 | u32::from(c.g) << 8 | u32::from(c.b)) }

impl Look {
    pub(crate) fn of(p: &os_model::Project) -> Look {
        let mut look = Look { bpm: p.tempo.unwrap_or(0.0), key: crate::harmony::key_text(p.harmony), cover: Sleeve::of(p), ..Look::default() };
        let Some(a) = p.arrangement() else { return look };
        let end = a.clips.iter().map(|c| c.position.saturating_add(c.length)).max().unwrap_or(0);
        if end == 0 { return look; }
        if look.bpm > 0.0 { look.seconds = f64::from(end) / f64::from(p.ppq.max(1)) * 60.0 / look.bpm; }
        let mut rows: Vec<u16> = a.clips.iter().map(|c| c.track).collect();
        rows.sort_unstable();
        rows.dedup();
        rows.truncate(LANES);
        look.lanes = rows.len() as u8;
        for c in a.clips.iter().filter(|c| !c.muted) {
            let Ok(lane) = rows.binary_search(&c.track) else { continue };
            let source = match c.source {
                os_model::ClipSource::Pattern(n) => p.patterns.iter().find(|q| q.number == n).and_then(|q| q.color),
                os_model::ClipSource::Channel(n) => p.channels.iter().find(|q| q.index == n).and_then(|q| q.color),
            };
            let ink = c.color.or_else(|| a.tracks.get(usize::from(c.track)).and_then(|t| t.color)).or(source).map_or(Color::rgb(TINTS[lane % TINTS.len()]), color);
            look.clips.push((lane as u8, c.position as f32 / end as f32, c.position.saturating_add(c.length) as f32 / end as f32, ink));
        }
        look
    }

    /// Reads a song that is not opened. One that cannot be read has no look, and its card says nothing of it.
    fn read(path: &Path) -> Option<Look> {
        if path.metadata().ok()?.len() > 64 << 20 { return None; }
        let bytes = std::fs::read(path).ok()?;
        std::panic::catch_unwind(|| {
            let mut f = os_flp::FlpFile::parse(&bytes).ok()?;
            os_flp::project::upgrade(&mut f).ok()?;
            Some(Look::of(&os_flp::project::load(&f).ok()?))
        }).ok().flatten()
    }

    #[cfg(test)]
    pub(crate) fn has_cover(&self) -> bool { self.cover.is_some() }

    /// The colour that a lane has in these pictures when its track has none of its own.
    pub(crate) fn tint(lane: usize) -> Color { Color::rgb(TINTS[lane % TINTS.len()]) }

    /// Its Playlist, small, on a ground that is there; `light` is how much of it is to be seen.
    pub(crate) fn small(&self, ui: &mut Ui, r: Rect, light: f32) { arrangement(ui, r, self, light); }

    /// The same, beside another version of the song: what is new in it stands out.
    pub(crate) fn beside(&self, ui: &mut Ui, r: Rect, other: &Look) {
        let (new, old): (Vec<_>, Vec<_>) = self.clips.iter().cloned().partition(|c| !other.clips.contains(c));
        if new.is_empty() { return arrangement(ui, r, self, 1.0); }
        arrangement(ui, r, &Look { clips: old, lanes: self.lanes, ..Look::default() }, 0.34);
        arrangement(ui, r, &Look { clips: new, lanes: self.lanes, ..Look::default() }, 1.0);
    }

    /// What one wants to know before opening it.
    pub(crate) fn words(&self) -> String {
        let mut out = Vec::new();
        if self.bpm > 0.0 { out.push(format!("{} BPM", (self.bpm * 100.0).round() / 100.0)); }
        out.extend(self.key.clone());
        if self.seconds > 0.0 { out.push(format!("{}:{:02}", self.seconds as u32 / 60, self.seconds as u32 % 60)); }
        out.join("  \u{b7}  ")
    }
}

/// Reads the last songs one after the other: a card fills when its song is there.
pub(crate) fn read(list: &[PathBuf]) -> mpsc::Receiver<(usize, Option<Look>)> {
    let (tx, rx) = mpsc::channel();
    let list: Vec<PathBuf> = list.iter().take(MANY).cloned().collect();
    std::thread::spawn(move || for (k, path) in list.iter().enumerate() { if tx.send((k, Look::read(path))).is_err() { return; } });
    rx
}

/// Templates of one's own: the pick that opens it, and its name.
pub(crate) fn own() -> Vec<(String, String)> {
    let Some(root) = crate::templates::root() else { return Vec::new() };
    crate::templates::scan(&root).into_iter().flat_map(|c| c.templates.into_iter().map(move |t| (format!("{}/{t}", c.name), t))).collect()
}

fn hit(what: Do) -> Action { Action::Start(what) }

/// The title over the cards, and everything one may choose on this page, in the order of the keys.
pub(crate) fn choices(s: &State) -> Vec<Do> {
    let p = &s.start;
    match p.page {
        Page::Recent => p.songs.borrow().iter().take(MANY).map(|f| Do::Recent(f.at)).collect(),
        Page::Templates => (0..=crate::start_templates::TEMPLATES.len()).map(Do::Template).chain((0..p.own.len()).map(Do::Own)).collect(),
        Page::Club => vec![Do::Club(0), Do::Club(1), Do::Club(2)],
        Page::Together => vec![Do::Together],
        Page::Tutorials => (0..crate::help::tour_list().len()).map(Do::Tour).collect(),
    }
}

/// From one choice to another with the arrows.
pub(crate) fn step(s: &State, across: i32, down: i32) {
    let many = choices(s).len() as i32;
    if many == 0 { return; }
    let wide = match s.start.page { Page::Tutorials => 1, _ => ACROSS as i32 };
    let at = s.start.at.get().map_or(-1, |k| k as i32);
    let to = if at < 0 { 0 } else { at + across + down * wide };
    if !(0..many).contains(&to) { return; }
    s.start.at.set(Some(to as usize));
    let (row, first) = (to as usize / ACROSS, s.start.row.get());
    if s.start.page == Page::Templates { s.start.row.set(first.clamp((row + 1).saturating_sub(DOWN), row)); }
}

/// Moves the cards by so many rows, if there are more than fit. Whether they moved.
pub(crate) fn scroll(s: &State, by: i32) -> bool {
    if s.start.page != Page::Templates { return false; }
    let last = choices(s).len().div_ceil(ACROSS).saturating_sub(DOWN);
    let (was, now) = (s.start.row.get(), s.start.row.get().saturating_add_signed(by as isize).min(last));
    s.start.row.set(now);
    was != now
}

pub(crate) fn next_page(page: Page, by: i32) -> Page {
    let at = PAGES.iter().position(|p| p.0 == page).unwrap_or(0) as i32;
    PAGES[(at + by).rem_euclid(PAGES.len() as i32) as usize].0
}

pub(crate) fn paint(ui: &mut Ui, s: &State, r: Rect) {
    let p = &s.start;
    let language = Language::current();
    let accent = ui.t.main();
    while let Some(Ok((k, look))) = p.reading.borrow().as_ref().map(mpsc::Receiver::try_recv) { if let Some(to) = p.looks.borrow_mut().get_mut(k) { *to = Some(look); } }
    if p.looks.borrow().iter().take(p.songs.borrow().last().map_or(0, |f| f.at + 1)).all(Option::is_some) && p.looking.borrow().is_none() { *p.reading.borrow_mut() = None; }

    ui.c.fill_rect(r, GROUND);
    let side = Rect::new(r.x, r.y, 222.0f32.min(0.32 * r.w), r.h);
    ui.c.fill_rect(side, SIDE);
    ui.c.fill_rect(Rect::new(side.right(), r.y, 1.0, r.h), Color::rgb(0x000000).with_alpha(110));
    crate::start_page::frame_buttons(ui, s, r, false);
    crate::start_page::mark(ui, p, side.x + 22.0, r.y + 44.0, 34.0, 19);

    // A new song, at once.
    let b = Rect::new(side.x + 16.0, r.y + 102.0, side.w - 32.0, 36.0);
    let hot = ui.hit(b, hit(Do::New), "");
    ui.c.fill_rrect(b, 8.0, if hot { accent.mix(WHITE, 0.16) } else { accent });
    ui.c.icon_stroke(&tabler::PLUS, Rect::new(b.x + 12.0, b.cy() - 8.0, 16.0, 16.0), WHITE, 2.4);
    ui.c.text_mid(Font::new(14).bold(), b.x + 36.0, b.cy(), WHITE, language.text("New project"));
    for (k, (page, name, icon)) in PAGES.iter().enumerate() {
        let b = Rect::new(side.x + 10.0, r.y + 158.0 + 38.0 * k as f32, side.w - 20.0, 34.0);
        let (on, hot) = (p.page == *page, ui.hit(b, hit(Do::Page(*page)), ""));
        if on { ui.c.fill_rrect(b, 7.0, WHITE.with_alpha(30)); } else if hot { ui.c.fill_rrect(b, 7.0, WHITE.with_alpha(14)); }
        ui.c.icon_stroke(icon, Rect::new(b.x + 13.0, b.cy() - 9.0, 18.0, 18.0), if on { accent.mix(WHITE, 0.25) } else { DIM }, 1.8);
        ui.c.text_mid(Font::new(14), b.x + 42.0, b.cy(), if on || hot { TEXT } else { DIM }, language.text(name));
    }
    // Whether it is there the next time.
    let words = language.text(SHOW.label);
    let b = Rect::new(side.x + 18.0, r.bottom() - 36.0, side.w - 28.0, 22.0);
    let hot = ui.hit(b, hit(Do::Keep), "");
    let c = Rect::new(b.x, b.y + 3.5, 15.0, 15.0);
    let on = prefs::check(&SHOW);
    ui.c.fill_rrect(c, 3.5, if on { accent } else { WHITE.with_alpha(34) });
    if on { ui.c.polyline(&[(c.x + 3.5, c.cy()), (c.x + 6.4, c.cy() + 3.0), (c.x + 11.6, c.cy() - 3.4)], 1.9, WHITE); }
    ui.c.text_clip(Font::new(12), b.x + 22.0, b.y + 3.0, b.w - 22.0, if hot { TEXT } else { DIM }, words);

    // The page.
    let pad = (0.032 * r.w).clamp(20.0, 40.0);
    let main = Rect::new(side.right() + pad, r.y, r.right() - side.right() - 2.0 * pad, r.h);
    let title = PAGES.iter().find(|q| q.0 == p.page).map_or("", |q| q.1);
    ui.c.text(Font::new(26).bold(), main.x, r.y + 40.0, TEXT, language.text(title));
    let area = Rect::new(main.x, r.y + 92.0, main.w, r.h - 92.0 - 76.0);
    let said = match p.page {
        Page::Recent => recent(ui, s, area, accent),
        Page::Templates => templates(ui, s, area, accent),
        Page::Club => club(ui, s, area, accent),
        Page::Together => together(ui, s, area, accent),
        Page::Tutorials => tutorials(ui, s, area, accent),
    };

    // Along the foot: what lies under the pointer, or what it is heard on; and the song that is somewhere else.
    let foot = Rect::new(side.right() + 1.0, r.bottom() - 58.0, r.right() - side.right() - 1.0, 58.0);
    ui.c.fill_rect(Rect::new(foot.x, foot.y, foot.w, 1.0), WHITE.with_alpha(16));
    let (font, words) = (Font::new(13).bold(), language.text("Open..."));
    let wide = ui.c.text_width(font, words) + 34.0;
    let b = Rect::new(main.right() - wide, foot.cy() - 15.0, wide, 30.0);
    let hot = ui.hit(b, hit(Do::Open), "");
    ui.c.fill_rrect(b, 7.0, WHITE.with_alpha(if hot { 46 } else { 26 }));
    ui.c.text_center(font, b, TEXT, words);
    let room = b.x - main.x - 20.0;
    match said {
        Some(said) => ui.c.text_clip(Font::new(13), main.x, foot.cy() - 8.0, room, TEXT, &said),
        None => if let Some(d) = crate::device::last() {
            ui.c.icon_stroke(&tabler::VOLUME, Rect::new(main.x, foot.cy() - 8.0, 16.0, 16.0), DIM, 1.8);
            let khz = f64::from(d.rate) / 1_000.0;
            ui.c.text_clip(Font::new(13), main.x + 24.0, foot.cy() - 8.0, room - 24.0, DIM, &format!("{}  \u{b7}  {khz} kHz", d.name));
        },
    }
}

/// The places of the cards: four beside each other, as high as three rows of them have room for.
fn cell(area: Rect, k: usize) -> Rect {
    let (gap, down) = (18.0, DOWN as f32);
    let (w, h) = ((area.w - gap * (ACROSS as f32 - 1.0)) / ACROSS as f32, ((area.h - gap * (down - 1.0)) / down).clamp(90.0, 190.0));
    Rect::new(area.x + (w + gap) * (k % ACROSS) as f32, area.y + (h + gap) * (k / ACROSS) as f32, w, h)
}

/// A card: its ground, a ring where the pointer or the keys are, its name under what it shows. Returns where that is, and
/// whether it is looked at.
fn card(ui: &mut Ui, s: &State, c: Rect, k: usize, what: Do, accent: Color, name: &str, small: &str) -> (Rect, bool) {
    let hot = ui.hit(c, hit(what), "");
    let keyed = s.start.at.get() == Some(k);
    ui.c.fill_rrect(c, 10.0, if hot { CARD.mix(WHITE, 0.05) } else { CARD });
    let foot = if small.is_empty() { 32.0 } else { 46.0 };
    let well = Rect::new(c.x + 7.0, c.y + 7.0, c.w - 14.0, c.h - foot - 9.0);
    ui.c.fill_rrect(well, 6.0, WELL);
    ui.c.text_clip(Font::new(13).bold(), c.x + 11.0, c.bottom() - if small.is_empty() { 25.0 } else { foot - 5.0 }, c.w - 22.0, TEXT, name);
    if !small.is_empty() { ui.c.text_clip(Font::new(12), c.x + 11.0, c.bottom() - 22.0, c.w - 22.0, DIM, small); }
    if hot || keyed { ui.c.stroke_rrect(c, 10.0, 2.0, accent); }
    (well, hot || keyed)
}

fn recent(ui: &mut Ui, s: &State, area: Rect, accent: Color) -> Option<String> {
    let (songs, looks) = (s.start.songs.borrow(), s.start.looks.borrow());
    let mut said = None;
    for (k, f) in songs.iter().take(MANY).enumerate() {
        let Song { at, name, day } = f;
        let (well, over) = card(ui, s, cell(area, k), k, Do::Recent(*at), accent, name, &when(*day));
        let look = looks.get(*at).and_then(Option::as_ref);
        match look {
            Some(Some(look)) if !look.clips.is_empty() || look.cover.is_some() => {
                // Who looks at it sees the song.
                if let Some(cover) = &look.cover { cover.paint(ui, well, over && !look.clips.is_empty()); }
                if look.cover.is_none() || over { arrangement(ui, well, look, 1.0); }
                if over { said = Some(look.words()); }
            }
            _ => ui.c.icon_stroke(&tabler::FILE_MUSIC, Rect::new(well.cx() - 13.0, well.cy() - 13.0, 26.0, 26.0), WHITE.with_alpha(52), 1.6),
        }
    }
    said
}

/// The Playlist of a song as it is, small.
fn arrangement(ui: &mut Ui, r: Rect, look: &Look, light: f32) {
    let r = r.inset(7.0);
    let step = (r.h / f32::from(look.lanes.max(1))).min(13.0);
    let top = r.y + 0.5 * (r.h - step * f32::from(look.lanes));
    for (lane, a, b, ink) in &look.clips {
        let (x, end) = (r.x + r.w * a, r.x + r.w * b);
        ui.c.fill_rrect(Rect::new(x, top + step * f32::from(*lane) + 0.5, (end - x - 0.8).max(1.2), (step - 1.4).max(1.2)), 1.6f32.min(0.3 * step), ink.with_alpha((225.0 * light) as u8));
    }
}

/// Where each of the templates is at home, in their order.
const ROOMS: [Option<&[u8]>; 11] = {
    macro_rules! room { ($name:literal) => { Some(include_bytes!(concat!("../assets/start/", $name, ".jpg"))) }; }
    [room!("hip-hop"), room!("trap"), room!("lo-fi"), room!("pop"), room!("vocals"), room!("rock"), room!("film"), room!("house"), room!("ambient"), room!("latin"), room!("podcast")]
};

/// The room of a template over all of `r`, with its corners; whether there is one.
fn room(ui: &mut Ui, r: Rect, n: usize, light: f32) -> bool {
    type Kept = Vec<((usize, u32, u32), Vec<u8>)>;
    thread_local!(static KEPT: std::cell::RefCell<Kept> = const { std::cell::RefCell::new(Vec::new()) });
    let Some(photo) = ROOMS.get(n).copied().flatten() else { return false };
    let k = ui.c.scale;
    let key = (n, (r.w * k).round().max(1.0) as u32, (r.h * k).round().max(1.0) as u32);
    KEPT.with_borrow_mut(|kept| {
        if !kept.iter().any(|q| q.0 == key) {
            kept.retain(|q| (q.0.1, q.0.2) == (key.1, key.2));
            let Some(px) = os_journey::scene::cut(photo, key.1, key.2, 0.35) else { return false };
            kept.push((key, crate::help::round_pixels(px, 6.0 * k)));
        }
        if let Some((_, px)) = kept.iter().find(|q| q.0 == key) { ui.c.image_rgba(r, key.1 as usize, key.2 as usize, px); }
        if light < 1.0 { ui.c.fill_rrect(r, 6.0, WELL.with_alpha((255.0 * (1.0 - light)) as u8)); }
        true
    })
}

fn templates(ui: &mut Ui, s: &State, area: Rect, accent: Color) -> Option<String> {
    let language = Language::current();
    let all = crate::start_templates::TEMPLATES;
    let mut said = None;
    let all_of_them = choices(s);
    let rows = all_of_them.len().div_ceil(ACROSS);
    let first = s.start.row.get().min(rows.saturating_sub(DOWN));
    if rows > DOWN {
        let track = Rect::new(area.right() + 10.0, area.y, 4.0, cell(area, MANY - 1).bottom() - area.y);
        ui.c.fill_rrect(track, 2.0, WHITE.with_alpha(18));
        ui.c.fill_rrect(Rect::new(track.x, track.y + track.h * first as f32 / rows as f32, 4.0, track.h * DOWN as f32 / rows as f32), 2.0, WHITE.with_alpha(90));
    }
    for (k, what) in all_of_them.into_iter().enumerate().skip(first * ACROSS).take(MANY) {
        let c = cell(area, k - first * ACROSS);
        match what {
            Do::Template(0) => {
                let (well, _) = card(ui, s, c, k, what, accent, language.text("Empty"), "");
                ui.c.icon_stroke(&tabler::PLUS, Rect::new(well.cx() - 14.0, well.cy() - 14.0, 28.0, 28.0), WHITE.with_alpha(70), 1.6);
            }
            Do::Template(n) => {
                let t = &all[n - 1];
                let (well, over) = card(ui, s, c, k, what, accent, language.text(t.name), "");
                // Where such songs are made; and, under the pointer, the tracks one gets.
                if room(ui, well, n - 1, if over { 0.24 } else { 1.0 }) && !over { continue; }
                let rows = t.tracks().count();
                let (r, step) = (well.inset(8.0), ((well.h - 12.0) / rows as f32).min(19.0));
                let top = r.y + 0.5 * (r.h - step * rows as f32);
                for (j, (name, sings)) in t.tracks().enumerate() {
                    let y = top + step * j as f32;
                    let ink = Color::rgb(TINTS[j % TINTS.len()]);
                    ui.c.fill_rrect(Rect::new(r.x, y + 1.0, r.w, step - 2.0), 3.0, WHITE.with_alpha(12));
                    ui.c.fill_rrect(Rect::new(r.x, y + 1.0, 3.0, step - 2.0), 1.5, ink);
                    let size = 11;
                    ui.c.text_mid(Font::new(size), r.x + 10.0, y + 0.5 * step, TEXT.with_alpha(215), language.text(name));
                    if sings { ui.c.icon_stroke(&tabler::MICROPHONE, Rect::new(r.right() - 16.0, y + 0.5 * step - 5.5, 11.0, 11.0), DIM, 1.9); }
                }
                if over { said = Some(std::iter::once(format!("{} BPM", t.bpm)).chain(t.sounds().map(str::to_owned)).collect::<Vec<_>>().join("  \u{b7}  ")); }
            }
            Do::Own(n) => if let Some((_, name)) = s.start.own.get(n) {
                let (well, _) = card(ui, s, c, k, what, accent, name, "");
                ui.c.icon_stroke(&tabler::FILE_STAR, Rect::new(well.cx() - 13.0, well.cy() - 13.0, 26.0, 26.0), WHITE.with_alpha(70), 1.6);
            },
            _ => {}
        }
    }
    said
}

fn club(ui: &mut Ui, s: &State, area: Rect, accent: Color) -> Option<String> {
    let wide = ((area.w - 40.0) / 3.0).min(400.0);
    for (k, name) in ["Karaoke", "Live", "DJ"].into_iter().enumerate() {
        let c = Rect::new(area.x + (wide + 20.0) * k as f32, area.y, wide, (0.66 * wide).min(area.h));
        let (well, over) = card(ui, s, c, k, Do::Club(k), accent, Language::current().text(name), "");
        let ink = if over { accent.mix(WHITE, 0.2) } else { accent };
        let r = well.inset(20.0);
        if k == 0 {
            // The words one sings, and where one is.
            let lines = [(0.50f32, 0.0f32), (0.72, 0.0), (0.58, 1.0), (0.66, 0.0), (0.44, 0.0)];
            let (step, room) = (r.h / lines.len() as f32, r.w - 92.0);
            for (j, (w, now)) in lines.iter().enumerate() {
                let (y, h) = (r.y + step * (j as f32 + 0.5), if *now > 0.0 { 12.0 } else { 7.0 });
                let x = r.x + 0.5 * room * (1.0 - w);
                let bar = Rect::new(x, y - 0.5 * h, room * w, h);
                ui.c.fill_rrect(bar, 0.5 * h, WHITE.with_alpha(if *now > 0.0 { 120 } else if j < 2 { 26 } else { 44 }));
                if *now > 0.0 { ui.c.fill_rrect(Rect::new(bar.x, bar.y, 0.56 * bar.w, h), 0.5 * h, ink); }
            }
            ui.c.icon_stroke(&tabler::MICROPHONE, Rect::new(r.right() - 68.0, r.cy() - 34.0, 68.0, 68.0), ink, 1.3);
        } else if k == 2 {
            // Two records, and the fader between them.
            let d = (0.38 * r.w).min(r.h - 26.0);
            for (n, x) in [r.x + 0.5 * d, r.right() - 0.5 * d].into_iter().enumerate() {
                let y = r.y + 0.5 * d;
                ui.c.fill_circle(x, y, 0.5 * d, Color::rgb(0x0a0b0e));
                for g in 0..4 { ui.c.stroke_circle(x, y, 0.5 * d * (0.5 + 0.13 * g as f32), 1.0, WHITE.with_alpha(18)); }
                ui.c.stroke_circle(x, y, 0.5 * d - 1.0, 1.5, if n == 0 { ink } else { WHITE.with_alpha(90) });
                ui.c.fill_circle(x, y, 0.18 * d, if n == 0 { ink } else { WHITE.with_alpha(120) });
                ui.c.fill_circle(x, y, 2.0, Color::rgb(0x0a0b0e));
            }
            let line = Rect::new(r.cx() - 0.22 * r.w, r.bottom() - 9.0, 0.44 * r.w, 4.0);
            ui.c.fill_rrect(line, 2.0, WHITE.with_alpha(34));
            ui.c.fill_rrect(Rect::new(line.x + 0.3 * line.w - 6.0, line.y - 7.0, 12.0, 18.0), 3.0, WHITE.with_alpha(210));
        } else {
            // Pads, and the songs of the evening.
            let side = ((r.h - 3.0 * 7.0) / 4.0).min(0.14 * r.w);
            for i in 0..16usize {
                let q = Rect::new(r.x + (side + 7.0) * (i % 4) as f32, r.cy() - 2.0 * side - 10.5 + (side + 7.0) * (i / 4) as f32, side, side);
                let lit = matches!(i, 1 | 6 | 7 | 12);
                ui.c.fill_rrect(q, 4.0, if lit { if i == 6 { ink } else { ink.with_alpha(130) } } else { WHITE.with_alpha(24) });
            }
            let x = r.x + 4.0 * (side + 7.0) + 22.0;
            for j in 0..6 {
                let q = Rect::new(x, r.cy() - 0.5 * r.h + r.h / 6.0 * j as f32 + 3.0, r.right() - x, r.h / 6.0 - 6.0);
                ui.c.fill_rrect(q, 4.0, if j == 2 { ink.with_alpha(95) } else { WHITE.with_alpha(16) });
                ui.c.fill_rrect(Rect::new(q.x + 8.0, q.cy() - 2.0, q.w * [0.5, 0.36, 0.58, 0.44, 0.52, 0.3][j], 4.0), 2.0, WHITE.with_alpha(if j == 2 { 210 } else { 80 }));
            }
        }
    }
    None
}

fn together(ui: &mut Ui, s: &State, area: Rect, accent: Color) -> Option<String> {
    let wide = ((area.w - 20.0) / 2.0).min(440.0);
    let c = Rect::new(area.x, area.y, wide, (0.66 * wide).min(area.h));
    let (well, over) = card(ui, s, c, 0, Do::Together, accent, Language::current().text("One song, many hands"), "");
    let ink = if over { accent.mix(WHITE, 0.2) } else { accent };
    // Two screens with the same song on them.
    let r = well.inset(26.0);
    let (w, h) = (0.40 * r.w, 0.62 * r.h);
    for x in [r.x, r.right() - w] {
        let q = Rect::new(x, r.cy() - 0.5 * h - 6.0, w, h);
        ui.c.stroke_rrect(q, 6.0, 1.6, WHITE.with_alpha(110));
        ui.c.fill_rrect(Rect::new(q.cx() - 0.34 * w, q.bottom() + 7.0, 0.68 * w, 3.0), 1.5, WHITE.with_alpha(110));
        for (j, (a, b)) in [(0.0f32, 0.55f32), (0.2, 1.0), (0.0, 0.8), (0.45, 1.0)].into_iter().enumerate() {
            let i = q.inset(9.0);
            ui.c.fill_rrect(Rect::new(i.x + i.w * a, i.y + i.h / 4.0 * j as f32 + 1.5, i.w * (b - a), i.h / 4.0 - 3.0), 2.0, Color::rgb(TINTS[j]).with_alpha(210));
        }
    }
    let y = r.cy() - 6.0;
    for k in 0..3 { ui.c.fill_circle(r.cx() + 15.0 * (k as f32 - 1.0), y, 3.2, ink); }
    None
}

fn tutorials(ui: &mut Ui, s: &State, area: Rect, accent: Color) -> Option<String> {
    let all = crate::help::tour_list();
    let rows = all.len().div_ceil(2).max(1);
    let (gap, high) = (26.0, (area.h / rows as f32).min(38.0));
    let wide = 0.5 * (area.w - gap);
    for (k, (title, minutes, done)) in all.into_iter().enumerate() {
        let b = Rect::new(area.x + (wide + gap) * (k / rows) as f32, area.y + high * (k % rows) as f32, wide, high - 3.0);
        let hot = ui.hit(b, hit(Do::Tour(k)), "") || s.start.at.get() == Some(k);
        if hot { ui.c.fill_rrect(b, 6.0, WHITE.with_alpha(18)); }
        let (x, y) = (b.x + 15.0, b.cy());
        if done {
            ui.c.fill_circle(x, y, 8.0, accent);
            ui.c.polyline(&[(x - 3.6, y), (x - 0.9, y + 2.8), (x + 3.8, y - 3.0)], 1.7, WHITE);
        } else { ui.c.stroke_circle(x, y, 7.4, 1.5, DIM.with_alpha(150)); }
        ui.c.text_mid(Font::new(14), b.x + 34.0, y, if hot { TEXT } else { TEXT.with_alpha(220) }, title);
        let small = format!("{minutes} min");
        let w = ui.c.text_width(Font::new(12), &small);
        ui.c.text_mid(Font::new(12), b.right() - 10.0 - w, y, DIM, &small);
    }
    None
}

/// Whether something is still on its way.
pub(crate) fn waits(p: &Start) -> bool { p.looking.borrow().is_some() || p.reading.borrow().is_some() }
