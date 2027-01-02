// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! Tutorials: a card that says one thing at a time, while the control it speaks of is lit and the rest of the window
//! grows dark. Next, Back and Skip are on the card; a step that asks for something goes on by itself once it is done.
//!
//! What they say stands in `docs/tutorials.md` (and `-fr`, `-it`, `-es`, `-de`, `-pt`), one line a step:
//! `- where > until :: words`. `where` is `key:` and a name of [`spotlight::Target`], `hint:` and the words a control
//! says under the pointer, `win:` and a window, `menu:` and a menu, `run:` and a function of the function search, which
//! the card then offers to open, or `-`; of several with `|` between them, the first that is on the screen; those with `&`
//! between them are lit as one. `until` is what the step waits for ([`Until`]); without it, for Next. The words say where a thing is, so that
//! they still help on a screen that hides it. `{Name}` in them is a name of the program as it shows it in its language;
//! shortcuts are written with Ctrl and become the signs of a Mac there.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use os_ui::{Color, Font, Rect};

use super::{spotlight, Hit};
use crate::app::{Action, App, State, Ui, Win};
use crate::prefs::language::Language;

/// How long a finished step stays before the next one comes.
const REST: Duration = Duration::from_millis(900);
const WIDTH: f32 = 348.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum At {
    Nowhere,
    Key(spotlight::Target),
    Hint(&'static str),
    Window(Win),
    Menu(usize),
    Run(&'static str),
}

/// What somebody does in a step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Until {
    Next,
    /// The song plays, or stands still.
    Plays,
    Stops,
    /// There are so many more of them than when the step began.
    Notes(usize),
    Clips,
    Channels,
    Tracks,
    Effects,
    /// Something was changed that Undo can take back.
    Edits,
    /// The window is in front.
    Shows(Win),
}

#[derive(Debug)]
pub(super) struct Step {
    /// Places to light: the first of them that is on the screen, each made of one control or several.
    pub at: Vec<Vec<At>>,
    pub until: Until,
    pub text: &'static str,
}

#[derive(Debug)]
pub(crate) struct Tour { pub id: &'static str, pub title: &'static str, pub minutes: u32, pub steps: Vec<Step> }

pub(super) struct Group { pub title: &'static str, pub tours: Vec<Tour> }

/// The tutorial under way.
#[derive(Debug)]
pub(crate) struct Walk {
    id: &'static str,
    step: usize,
    /// The song as it was when the step began, and since when the step is done.
    before: Count,
    done: Option<Instant>,
    /// The function the step opens, and its name in the interface language.
    run: Option<(&'static str, String)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Count { notes: usize, clips: usize, channels: usize, tracks: usize, effects: usize, edits: usize }

impl Count {
    fn of(s: &State) -> Count {
        let p = &s.project;
        Count {
            notes: p.patterns.iter().map(|p| p.notes.len()).sum(),
            clips: p.arrangement().map_or(0, |a| a.clips.len()),
            channels: p.channels.len(),
            tracks: usize::from(crate::playlist::track_count(s)),
            effects: p.mixer.iter().map(|m| m.slots.len()).sum(),
            edits: s.history.done,
        }
    }
}

fn window(name: &str) -> Option<Win> {
    Some(match name {
        "playlist" => Win::Playlist,
        "mixer" => Win::Mixer,
        "rack" => Win::ChannelRack,
        "piano" => Win::PianoRoll,
        "browser" => Win::Browser,
        _ => return None,
    })
}

fn place(text: &'static str) -> Option<At> {
    match text.split_once(':') {
        None if text == "-" => Some(At::Nowhere),
        Some(("key", name)) => spotlight::Target::from_key(name).map(At::Key),
        Some(("hint", words)) => Some(At::Hint(words)),
        Some(("win", name)) => window(name).map(At::Window),
        Some(("menu", name)) => crate::views::menus::VINTAGE_TITLES.iter().position(|t| t.eq_ignore_ascii_case(name)).map(At::Menu),
        Some(("run", name)) => Some(At::Run(name)),
        _ => None,
    }
}

fn until(text: &str) -> Option<Until> {
    Some(match text {
        "plays" => Until::Plays,
        "stops" => Until::Stops,
        "notes" => Until::Notes(1),
        "clips" => Until::Clips,
        "channels" => Until::Channels,
        "tracks" => Until::Tracks,
        "effects" => Until::Effects,
        "edits" => Until::Edits,
        _ => match text.strip_prefix("notes ") {
            Some(many) => Until::Notes(many.parse().ok()?),
            None => return text.strip_prefix("shows ").and_then(window).map(Until::Shows),
        },
    })
}

/// Reads the tutorials; what is not written as it should be is said with its line.
fn parse(source: &'static str) -> Result<Vec<Group>, String> {
    let mut groups: Vec<Group> = Vec::new();
    for (n, line) in source.lines().enumerate().map(|(n, l)| (n + 1, l.trim())) {
        let wrong = |what: &str| format!("line {n}: {what}: {line}");
        if let Some(title) = line.strip_prefix("## ") {
            groups.push(Group { title, tours: Vec::new() });
        } else if let Some(head) = line.strip_prefix("### ") {
            let mut part = head.split(" | ").map(str::trim);
            let (Some(id), Some(title), Some(minutes)) = (part.next(), part.next(), part.next().and_then(|m| m.parse().ok())) else { return Err(wrong("not `id | title | minutes`")) };
            groups.last_mut().ok_or_else(|| wrong("no group before it"))?.tours.push(Tour { id, title, minutes, steps: Vec::new() });
        } else if let Some(step) = line.strip_prefix("- ") {
            let (head, text) = step.split_once(" :: ").ok_or_else(|| wrong("no words"))?;
            let (at, wait) = head.split_once(" > ").map_or((head, None), |(a, u)| (a, Some(u)));
            let at = at.split('|').map(|a| a.split('&').map(|a| place(a.trim())).collect()).collect::<Option<Vec<Vec<_>>>>().ok_or_else(|| wrong("no such place"))?;
            let until = wait.map_or(Some(Until::Next), |u| until(u.trim())).ok_or_else(|| wrong("nothing to wait for"))?;
            let tour = groups.last_mut().and_then(|g| g.tours.last_mut()).ok_or_else(|| wrong("no tutorial before it"))?;
            tour.steps.push(Step { at, until, text: text.trim() });
        }
    }
    Ok(groups)
}

const ENGLISH: &str = include_str!("../../../../docs/tutorials.md");
const OTHERS: [(&str, &str); 5] = [
    ("fr", include_str!("../../../../docs/tutorials-fr.md")),
    ("it", include_str!("../../../../docs/tutorials-it.md")),
    ("es", include_str!("../../../../docs/tutorials-es.md")),
    ("de", include_str!("../../../../docs/tutorials-de.md")),
    ("pt", include_str!("../../../../docs/tutorials-pt.md")),
];

pub(super) fn groups() -> &'static [Group] {
    static ALL: [OnceLock<Vec<Group>>; OTHERS.len() + 1] = [const { OnceLock::new() }; OTHERS.len() + 1];
    let tag = crate::prefs::language::Language::current().tag();
    let (k, source) = OTHERS.iter().position(|o| o.0 == tag).map_or((0, ENGLISH), |k| (k + 1, OTHERS[k].1));
    ALL[k].get_or_init(|| parse(source).unwrap_or_default())
}

pub(crate) fn find(id: &str) -> Option<&'static Tour> { groups().iter().flat_map(|g| &g.tours).find(|t| t.id == id) }

fn key(id: &str) -> String { format!("tutorial_{id}") }
pub(super) fn finished(id: &str) -> bool { crate::settings_file::flag(&key(id), false) }

pub(crate) fn active(s: &State) -> bool { s.guide.walk.is_some() }

/// Begins tutorial `index` of the whole list.
pub(super) fn start(app: &mut App, index: usize) {
    let Some(tour) = groups().iter().flat_map(|g| &g.tours).nth(index) else { return };
    begin(app, tour.id);
}

pub(crate) fn begin(app: &mut App, id: &'static str) {
    if find(id).is_none() { return; }
    spotlight::dismiss(app);
    if super::detached_open(&app.state) { super::close_detached(app); }
    app.state.settings.open = false;
    app.state.guide.walk = Some(Walk { id, step: 0, before: Count::default(), done: None, run: None });
    enter(app);
}

/// Brings what the step speaks of in front, and counts what is there.
fn enter(app: &mut App) {
    let Some(at) = app.state.guide.walk.as_ref().and_then(|w| find(w.id)?.steps.get(w.step)?.at.first()?.first().copied()) else { return };
    let show = |app: &mut App, win: Win| {
        if let Some(slot) = win.slot() { app.state.wins[slot].mini = false; }
        app.state.raise(win);
    };
    match at {
        At::Window(win) => show(app, win),
        At::Key(target) => match target.destination() {
            spotlight::Destination::Editor(win) => { app.state.settings.open = false; show(app, win) }
            spotlight::Destination::Settings(tab) => app.open_settings(tab),
            spotlight::Destination::Toolbar => app.state.settings.open = false,
        },
        At::Hint(_) => {}
        At::Nowhere | At::Menu(_) | At::Run(_) => app.state.settings.open = false,
    }
    let run = match at {
        At::Run(name) => crate::command_search::named(app, name).filter(|f| f.why.is_none()).map(|f| (name, bare(&f.label).to_owned())),
        _ => None,
    };
    let count = Count::of(&app.state);
    if let Some(w) = &mut app.state.guide.walk { (w.before, w.done, w.run) = (count, None, run); }
    app.invalidate();
}

pub(super) fn act(app: &mut App, hit: Hit) {
    let Some(w) = &mut app.state.guide.walk else { return };
    let last = find(w.id).map_or(0, |t| t.steps.len());
    match hit {
        Hit::TourNext if w.step + 1 >= last => {
            crate::settings_file::set_flag(&key(w.id), true);
            app.state.guide.walk = None;
            app.state.settings.open = false;
        }
        Hit::TourNext => { w.step += 1; return enter(app); }
        Hit::TourBack if w.step > 0 => { w.step -= 1; return enter(app); }
        Hit::TourSkip => app.state.guide.walk = None,
        Hit::TourRun => if let Some((name, _)) = w.run { crate::command_search::run_named(app, name); },
        _ => {}
    }
    app.invalidate();
}

/// Goes on once the step is done and has been seen to be done.
pub(crate) fn tick(app: &mut App) {
    let Some(w) = &app.state.guide.walk else { return };
    let Some(step) = find(w.id).and_then(|t| t.steps.get(w.step)) else { app.state.guide.walk = None; return app.invalidate() };
    if step.until == Until::Next { return; }
    if let Some(at) = w.done {
        if at.elapsed() >= REST { act(app, Hit::TourNext); }
        return;
    }
    let (s, was) = (&app.state, w.before);
    let now = Count::of(s);
    let done = match step.until {
        Until::Next => false,
        Until::Plays => app.transport.playing(),
        Until::Stops => !app.transport.playing(),
        Until::Notes(many) => now.notes >= was.notes + many,
        Until::Clips => now.clips > was.clips,
        Until::Channels => now.channels > was.channels,
        Until::Tracks => now.tracks > was.tracks,
        Until::Effects => now.effects > was.effects,
        Until::Edits => now.edits > was.edits,
        Until::Shows(win) => s.shown(win) && s.z.last() == Some(&win),
    };
    if done {
        if let Some(w) = &mut app.state.guide.walk { w.done = Some(Instant::now()); }
        app.invalidate();
    }
}

/// Where the step's control is on the screen that was just painted.
pub(super) fn target(ui: &Ui, s: &State, at: At) -> Option<Rect> {
    let (w, h) = ui.c.size();
    let screen = Rect::new(0.0, 0.0, w, h);
    match at {
        At::Nowhere | At::Run(_) => None,
        At::Menu(i) => ui.hits().iter().find(|h| h.action == Action::Menu(i)).map(|h| h.rect),
        At::Key(target) => spotlight::control(ui, s, target, screen).map(|(r, _)| r),
        At::Window(Win::Browser) => ui.hits().iter().find(|h| h.action == Action::BrowserList).map(|h| h.rect.intersect(&screen)),
        At::Window(win) => s.shown(win).then(|| s.win_rect(win).intersect(&screen)).filter(|r| !r.is_empty()),
        At::Hint(words) => {
            let said = Language::current().text(words);
            let hits = ui.hits();
            hits.iter().enumerate().filter(|(_, h)| h.hint == words || h.hint == said).map(|(i, h)| (i, h.rect.intersect(&screen)))
                .find(|(i, r)| !r.is_empty() && !hits[i + 1..].iter().any(|h| h.rect.contains(r.cx(), r.cy()))).map(|(_, r)| r)
        }
    }
}

/// A name without what stands behind it: the dots of a command that asks more, the shortcut in a hint.
fn bare(name: &str) -> &str {
    name.split(" (").next().unwrap_or(name).trim_end_matches(['.', '…', ' '])
}

/// The words of a step as they are shown: names in the interface's language, shortcuts as the computer writes them.
fn words(text: &str) -> String {
    let language = Language::current();
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, name, after)) = rest.split_once('{').and_then(|(b, r)| r.split_once('}').map(|(n, a)| (b, n, a))) {
        out.push_str(before);
        out.push_str(bare(language.text(name)));
        rest = after;
    }
    out.push_str(rest);
    crate::views::popup::sentence(&out).into_owned()
}

pub(crate) fn paint(ui: &mut Ui, s: &State) {
    let Some(w) = &s.guide.walk else { return };
    if super::is_open(s) { return; }
    let Some(tour) = find(w.id) else { return };
    let Some(step) = tour.steps.get(w.step) else { return };
    let (sw, sh) = ui.c.size();
    let spot = step.at.iter().find_map(|all| all.iter().filter_map(|at| target(ui, s, *at)).reduce(|a, b| Rect::span(a.x.min(b.x), a.right().max(b.right()), a.y.min(b.y), a.bottom().max(b.bottom())))).map(|r| r.outset(5.0).intersect(&Rect::new(1.0, 1.0, sw - 2.0, sh - 2.0)));
    s.guide.lit.set(spot.is_some());
    let main = ui.t.main();
    if let Some(r) = spot {
        // All but the control grows dark; clicks go through.
        let dark = Color::rgb(0).with_alpha(128);
        for d in [Rect::new(0.0, 0.0, sw, r.y), Rect::new(0.0, r.bottom(), sw, sh - r.bottom()), Rect::new(0.0, r.y, r.x, r.h), Rect::new(r.right(), r.y, sw - r.right(), r.h)] {
            if d.w > 0.0 && d.h > 0.0 { ui.c.fill_rect(d, dark); }
        }
        ui.c.stroke_rrect(r.outset(1.5), 7.0, 2.0, main);
    }

    let (pad, font, lead) = (18.0, Font::new(15), 21.0);
    let width = WIDTH.min(sw - 16.0);
    let lines = super::wrap_lines(ui, font, &words(step.text), width - 2.0 * pad);
    let opens = if w.run.is_some() { 44.0 } else { 0.0 };
    let height = pad + lines.len() as f32 * lead + opens + 16.0 + 30.0 + 14.0;
    // A menu opens under its name, and the squares of a row are pressed one after the other: the card leaves both in sight.
    let clear = spot.map(|r| {
        let rack = s.win_rect(Win::ChannelRack);
        if step.at.iter().flatten().any(|at| matches!(at, At::Menu(_))) && r.y < 40.0 { Rect::new(r.x, r.bottom(), 300.0, 420.0) }
        else if r.w < 64.0 && s.shown(Win::ChannelRack) && rack.contains(r.cx(), r.cy()) { rack }
        else { r }
    });
    let card = beside(clear.zip(spot), (width, height), (sw, sh));
    ui.hit(card, Action::Swallow, "");
    ui.c.fill_rrect(Rect::new(card.x - 1.0, card.y + 5.0, card.w + 2.0, card.h + 4.0), 14.0, Color::rgb(0).with_alpha(90));
    let face = ui.t.menu_panel;
    ui.c.fill_rrect(card, 13.0, face);
    ui.c.stroke_rrect(card, 13.0, 1.0, face.mix(ui.t.text, 0.16));
    if let Some(r) = spot { pointer(ui, card, r, face); }
    for (k, line) in lines.iter().enumerate() {
        ui.c.text(font, card.x + pad, card.y + pad - 3.0 + k as f32 * lead, ui.t.text, line);
    }

    if let Some((_, name)) = &w.run {
        let r = Rect::new(card.x + pad, card.y + pad + lines.len() as f32 * lead + 8.0, card.w - 2.0 * pad, 32.0);
        let hover = ui.hit(r, super::hit(Hit::TourRun), name.clone());
        ui.c.fill_rrect(r, 8.0, if hover { ui.t.button_hi } else { ui.t.button });
        let font = ui.c.fit_font(Font::new(14).bold(), name, r.w - 20.0);
        ui.c.text_center(font, r, if hover { ui.t.glyph } else { ui.t.text }, name);
    }

    // How far it is, and the three keys.
    let y = card.bottom() - 14.0 - 30.0;
    let language = Language::current();
    let end = w.step + 1 == tour.steps.len();
    let mut x = card.x + pad;
    for k in 0..tour.steps.len() {
        let here = k == w.step;
        let wide = if here { 14.0 } else { 5.0 };
        ui.c.fill_rrect(Rect::new(x, y + 12.5, wide, 5.0), 2.5, if k <= w.step { main } else { ui.t.text.with_alpha(60) });
        x += wide + 4.0;
    }
    let next = language.text(if end { "Done" } else { "Next ›" });
    let nw = ui.c.text_width(Font::new(13).bold(), next) + 30.0;
    let r = Rect::new(card.right() - 14.0 - nw, y, nw, 30.0);
    let hover = ui.hit(r, super::hit(Hit::TourNext), next);
    let fill = if w.done.is_some() { Color::rgb(0x34b36a) } else if hover { main.shade(0.08) } else { main };
    ui.c.fill_rrect(r, 8.0, fill);
    ui.c.text_center(Font::new(13).bold(), r, os_theme::design::ink_on(fill), if w.done.is_some() { "✓" } else { next });
    let mut right = r.x - 6.0;
    if w.step > 0 { right = quiet(ui, right, y, language.text("Back"), Hit::TourBack); }
    if !end { quiet(ui, right, y, language.text("Skip"), Hit::TourSkip); }
}

/// A key of words alone, its right end at `right`; returns where the next one to its left ends.
fn quiet(ui: &mut Ui, right: f32, y: f32, label: &str, hit: Hit) -> f32 {
    let w = ui.c.text_width(Font::new(13), label) + 20.0;
    let r = Rect::new(right - w, y, w, 30.0);
    let hover = ui.hit(r, super::hit(hit), label.to_owned());
    if hover { ui.c.fill_rrect(r, 8.0, ui.t.text.with_alpha(26)); }
    ui.c.text_center(Font::new(13), r, if hover { ui.t.text } else { ui.t.text_dim }, label);
    r.x - 2.0
}

/// The card stands beside what has to stay in sight, close to what it speaks of, where there is room; and low in the middle
/// if it speaks of nothing.
fn beside(spot: Option<(Rect, Rect)>, (w, h): (f32, f32), (sw, sh): (f32, f32)) -> Rect {
    const GAP: f32 = 16.0;
    let Some((r, of)) = spot else { return Rect::new(((sw - w) * 0.5).round(), (sh - h - 72.0).max(8.0).round(), w, h) };
    let (x, y) = ((of.cx() - 0.5 * w).clamp(8.0, (sw - w - 8.0).max(8.0)), (r.cy() - 0.5 * h).clamp(8.0, (sh - h - 8.0).max(8.0)));
    let all = [
        (r.right() + GAP + w + 8.0 <= sw, Rect::new(r.right() + GAP, y, w, h)),
        (r.bottom() + GAP + h + 8.0 <= sh, Rect::new(x, r.bottom() + GAP, w, h)),
        (r.x - GAP - w >= 8.0, Rect::new(r.x - GAP - w, y, w, h)),
        (r.y - GAP - h >= 8.0, Rect::new(x, r.y - GAP - h, w, h)),
    ];
    // A control that fills the window holds the card inside it, low at the right.
    let c = all.into_iter().find(|(fits, _)| *fits).map_or(Rect::new(r.right() - w - 24.0, r.bottom() - h - 24.0, w, h), |(_, c)| c);
    Rect::new(c.x.clamp(8.0, (sw - w - 8.0).max(8.0)).round(), c.y.clamp(8.0, (sh - h - 8.0).max(8.0)).round(), w, h)
}

/// The corner of the card that points at the control.
fn pointer(ui: &mut Ui, card: Rect, r: Rect, face: Color) {
    let (x, y) = (r.cx().clamp(card.x + 22.0, card.right() - 22.0), r.cy().clamp(card.y + 22.0, card.bottom() - 22.0));
    let tip = if r.right() <= card.x { [(card.x + 0.5, y - 9.0), (card.x - 9.0, y), (card.x + 0.5, y + 9.0)] }
        else if r.x >= card.right() { [(card.right() - 0.5, y - 9.0), (card.right() + 9.0, y), (card.right() - 0.5, y + 9.0)] }
        else if r.bottom() <= card.y { [(x - 9.0, card.y + 0.5), (x, card.y - 9.0), (x + 9.0, card.y + 0.5)] }
        else if r.y >= card.bottom() { [(x - 9.0, card.bottom() - 0.5), (x, card.bottom() + 9.0), (x + 9.0, card.bottom() - 0.5)] }
        else { return };
    ui.c.fill_polygon(&tip, face);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_leaves_in_sight_what_is_to_be_pressed() {
        let (size, screen) = ((346.0, 98.0), (1440.0, 900.0));
        let apart = |a: Rect, b: Rect| a.right() <= b.x || b.right() <= a.x || a.bottom() <= b.y || b.bottom() <= a.y;
        // The first square of a row in a rack at the foot of the window, and a menu in the corner.
        let (rack, square) = (Rect::new(252.0, 522.0, 1188.0, 370.0), Rect::new(520.0, 578.0, 62.0, 40.0));
        let (menu, name) = (Rect::new(10.0, 30.0, 300.0, 420.0), Rect::new(10.0, 2.0, 36.0, 28.0));
        for (clear, spot) in [(rack, square), (menu, name), (square, square)] {
            let card = beside(Some((clear, spot)), size, screen);
            assert!(apart(card, clear) && apart(card, spot), "{card:?} over {clear:?}");
            assert!(card.x >= 8.0 && card.right() <= 1432.0 && card.y >= 8.0 && card.bottom() <= 892.0, "{card:?}");
        }
    }

    #[test]
    fn all_languages_tell_the_same_tutorials() {
        let of = |s: &'static str| parse(s).unwrap();
        let (en, others) = (of(ENGLISH), OTHERS.map(|o| of(o.1)));
        assert!(en.iter().map(|g| g.tours.len()).sum::<usize>() >= 20);
        for other in &others {
            assert_eq!(en.len(), other.len());
            for (a, b) in en.iter().zip(other) {
                assert_eq!(a.tours.iter().map(|t| (t.id, t.minutes)).collect::<Vec<_>>(), b.tours.iter().map(|t| (t.id, t.minutes)).collect::<Vec<_>>(), "{}", a.title);
                for (a, b) in a.tours.iter().zip(&b.tours) {
                    assert_eq!(a.steps.iter().map(|s| (s.at.clone(), s.until)).collect::<Vec<_>>(), b.steps.iter().map(|s| (s.at.clone(), s.until)).collect::<Vec<_>>(), "{}", a.id);
                }
            }
        }
        let mut ids: Vec<_> = en.iter().flat_map(|g| &g.tours).map(|t| t.id).collect();
        ids.sort_unstable();
        let many = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), many, "two tutorials with one name");
        for t in std::iter::once(&en).chain(&others).flatten().flat_map(|g| &g.tours) {
            assert!((3..=9).contains(&t.steps.len()), "{}: {} steps", t.id, t.steps.len());
            for s in &t.steps { assert!(s.text.chars().count() <= 230, "{}: too long for a card: {}", t.id, s.text); }
        }
    }

    /// AQUILA as somebody meets it who just installed it: the Studio look, Simple mode, an empty song.
    fn newcomer() -> (App, os_ui::Canvas) {
        let mut app = App::new(None);
        crate::prefs::set_check(&crate::dock::ONE_WINDOW, true);
        crate::simple::begin();
        app.set_design(os_theme::design::Design::Lemon, false);
        app.plugins = crate::plugins::Plugins::builtins();
        app.start_no_tracks();
        app.state.startup_layout_pending = false;
        let mut c = os_ui::Canvas::new(1440, 900, 1.0).unwrap();
        for _ in 0..2 { app.paint(&mut c, None); }
        (app, c)
    }

    fn save(c: &os_ui::Canvas, name: &str) {
        let Some(dir) = std::env::var_os("AQUILA_SHOTS").map(std::path::PathBuf::from) else { return };
        let _ = std::fs::create_dir_all(&dir);
        c.pixmap.save_png(dir.join(format!("{name}.png"))).unwrap();
    }

    /// Pictures of the first steps of somebody new, for whoever writes a tutorial: `AQUILA_SHOTS=<dir>`.
    #[test]
    fn what_a_newcomer_sees() {
        use crate::new_tracks::Kind;
        if std::env::var_os("AQUILA_SHOTS").is_none() { return; }
        let look = |app: &mut App, c: &mut os_ui::Canvas, name: &str| {
            for _ in 0..3 { app.plugin_tick(); app.paint(c, None); }
            save(c, &format!("new-{name}"));
        };
        let (mut app, mut c) = newcomer();
        look(&mut app, &mut c, "0-empty");
        app.act(Action::NewTrack(Kind::Drums));
        look(&mut app, &mut c, "1-drums");
        for w in [Win::Mixer, Win::ChannelRack, Win::PianoRoll] {
            app.state.raise(w);
            look(&mut app, &mut c, &format!("2-{w:?}"));
        }
        let (mut app, mut c) = newcomer();
        app.act(Action::NewTrack(Kind::Instrument));
        look(&mut app, &mut c, "3-instrument");
        let (mut app, mut c) = newcomer();
        let index = app.plugins.available.iter().position(|p| p.desc.name == "ML Keys").unwrap();
        crate::playlist_tracks::insert_with_pattern(&mut app, index, 0);
        app.state.pending_open = None;
        look(&mut app, &mut c, "4-keys");
        let (mut app, mut c) = newcomer();
        app.act(Action::NewTrack(Kind::Record));
        look(&mut app, &mut c, "5-record");
        app.state.playlist.popup = None;
        look(&mut app, &mut c, "6-recording-track");
        super::super::open_tours(&mut app);
        look(&mut app, &mut c, "7-tours");
    }

    /// Every control a tutorial speaks of is on the screen of somebody new who has a few tracks.
    #[test]
    fn every_step_finds_its_control() {
        use crate::new_tracks::Kind;
        let (mut app, mut canvas) = newcomer();
        app.act(Action::NewTrack(Kind::Drums));
        let keys = app.plugins.available.iter().position(|p| p.desc.name == "ML Keys").unwrap();
        crate::playlist_tracks::insert_with_pattern(&mut app, keys, 1);
        app.state.pending_open = None;
        let mut lost = Vec::new();
        for tour in groups().iter().flat_map(|g| &g.tours) {
            begin(&mut app, tour.id);
            for (k, step) in tour.steps.iter().enumerate() {
                app.state.guide.lit.set(false);
                for _ in 0..2 { app.paint(&mut canvas, None); }
                assert_eq!(app.state.guide.walk.as_ref().map(|w| w.step), Some(k));
                let next = app.hits.iter().rposition(|h| h.action == super::super::hit(Hit::TourNext)).expect("the card");
                let key = app.hits[next].rect;
                assert!(!app.hits[next + 1..].iter().any(|h| h.rect.contains(key.cx(), key.cy())), "{} step {}: something lies over Next", tour.id, k + 1);
                if !step.at.iter().flatten().any(|at| matches!(at, At::Nowhere | At::Run(_))) && !app.state.guide.lit.get() { lost.push(format!("{} step {}: {:?}", tour.id, k + 1, step.at)); }
                save(&canvas, &format!("{}-{}", tour.id, k + 1));
                act(&mut app, Hit::TourNext);
            }
            assert!(app.state.guide.walk.is_none() && finished(tour.id));
        }
        assert!(lost.is_empty(), "{} steps light nothing:\n{}", lost.len(), lost.join("\n"));
    }

    /// What the program calls things: its functions, what its controls say, its cards and its menus.
    fn names(app: &mut App, canvas: &mut os_ui::Canvas, out: &mut String) -> std::collections::BTreeSet<String> {
        use crate::new_tracks::Kind;
        let mut all: std::collections::BTreeSet<String> = ["Drums", "Instrument", "Record", "Karaoke", "Audio file", "Split song"].map(str::to_owned).into();
        all.extend(crate::views::menus::VINTAGE_TITLES.map(str::to_owned));
        for f in crate::command_search::index(app) {
            *out += &format!("F|{:?}|{}|{}|{}\n", f.area, f.label, f.path, f.why.unwrap_or(""));
            all.extend(f.path.split(" › ").map(str::to_owned));
            all.insert(f.label);
        }
        app.act(Action::NewTrack(Kind::Record));
        app.state.playlist.popup = None;
        for win in [Win::Playlist, Win::ChannelRack, Win::PianoRoll, Win::Mixer, Win::Browser] {
            app.state.raise(win);
            for _ in 0..3 { app.paint(canvas, None); }
            for h in app.hits.iter().filter(|h| !h.hint.is_empty()) {
                if all.insert(h.hint.to_string()) {
                    *out += &format!("{win:?}|{}|{:.0},{:.0} {:.0}x{:.0}|{}\n", format!("{:?}", h.action).chars().take(60).collect::<String>(), h.rect.x, h.rect.y, h.rect.w, h.rect.h, h.hint);
                }
            }
        }
        all
    }

    /// A tutorial calls nothing by a name that the program does not have: `{Name}` in its words is a function, what a
    /// control says, or one of the words of the windows below. `AQUILA_HINTS=<file>` writes them all down.
    #[test]
    fn every_name_is_one_the_program_has() {
        // Words on dialogs and sheets that are not open here.
        const ELSEWHERE: [&str; 17] = ["+ Sound", "With it", "Without it", "Keep it", "Hear how it was…", "Lay its plan in the Playlist", "Easy", "Correct", "Insert notes", "Just sing", "Fit to the song", "Apply", "Quantize", "Highlight it", "Quick Sidechain",
            "Time / stretching", "Slice at transients…"];
        let (mut app, mut canvas) = newcomer();
        app.act(Action::NewTrack(crate::new_tracks::Kind::Drums));
        let mut out = String::new();
        let all = names(&mut app, &mut canvas, &mut out);
        if let Some(path) = std::env::var_os("AQUILA_HINTS") { std::fs::write(path, out).unwrap(); }
        let of = |text: &'static str| text.split('{').skip(1).filter_map(|t| t.split('}').next()).collect::<Vec<_>>();
        let (en, others) = (parse(ENGLISH).unwrap(), OTHERS.map(|o| parse(o.1).unwrap()));
        let mut wrong = Vec::new();
        for (n, a) in en.iter().flat_map(|g| &g.tours).enumerate() {
            for (k, step) in a.steps.iter().enumerate() {
                for name in of(step.text) { if !all.contains(name) && !ELSEWHERE.contains(&name) { wrong.push(format!("{} step {}: {name}", a.id, k + 1)); } }
                for at in step.at.iter().flatten() { if let At::Run(name) = at && !all.contains(*name) { wrong.push(format!("{} step {}: run:{name}", a.id, k + 1)); } }
                let sorted = |t: &'static str| { let mut v = of(t); v.sort_unstable(); v };
                for other in others.iter().filter_map(|o| o.iter().flat_map(|g| &g.tours).nth(n)) { assert_eq!(sorted(step.text), sorted(other.steps[k].text), "{} step {}", a.id, k + 1); }
            }
        }
        assert!(wrong.is_empty(), "no such name:\n{}", wrong.join("\n"));
    }

    /// The key of a step opens what the step speaks of, also in Simple mode, which hides some of it from the menus.
    #[test]
    fn what_a_step_offers_to_open_opens() {
        for (tour, name) in parse(ENGLISH).unwrap().iter().flat_map(|g| &g.tours).flat_map(|t| t.steps.iter().flat_map(|s| s.at.iter().flatten()).filter_map(|at| if let At::Run(name) = at { Some((t.id, *name)) } else { None })) {
            let (mut app, mut canvas) = newcomer();
            app.act(Action::NewTrack(crate::new_tracks::Kind::Drums));
            begin(&mut app, tour);
            while app.state.guide.walk.as_ref().is_some_and(|w| w.run.is_none()) { act(&mut app, Hit::TourNext); }
            app.paint(&mut canvas, None);
            let seen = |app: &App| app.hits.iter().map(|h| format!("{:?}", h.action)).collect::<std::collections::BTreeSet<_>>();
            let (before, toggles) = (seen(&app), app.state.toggles.len());
            let key = app.hits.iter().find(|h| h.action == super::super::hit(Hit::TourRun)).unwrap_or_else(|| panic!("{tour}: no key for {name}")).rect;
            assert!(key.w > 200.0);
            act(&mut app, Hit::TourRun);
            for _ in 0..3 { app.plugin_tick(); app.paint(&mut canvas, None); }
            save(&canvas, &format!("open-{tour}"));
            assert!(seen(&app).difference(&before).count() > 0 || app.state.toggles.len() != toggles, "{tour}: {name} opens nothing");
            assert!(app.state.guide.walk.is_some(), "{tour} ended");
        }
    }

    #[test]
    fn a_step_goes_on_by_itself_once_it_is_done() {
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        app.state.guide.walk = Some(Walk { id: "first-beat", step: 0, before: Count::of(&app.state), done: None, run: None });
        let steps = &find("first-beat").unwrap().steps;
        let k = steps.iter().position(|s| s.until == Until::Notes(1)).unwrap();
        app.state.guide.walk.as_mut().unwrap().step = k;
        enter(&mut app);
        tick(&mut app);
        assert!(app.state.guide.walk.as_ref().unwrap().done.is_none());
        let ch = app.state.project.channels[0].index;
        app.state.project.patterns[0].notes.push(os_model::Note::step(ch, 0));
        tick(&mut app);
        assert!(app.state.guide.walk.as_ref().unwrap().done.is_some());
        app.state.guide.walk.as_mut().unwrap().done = Some(Instant::now() - REST);
        tick(&mut app);
        assert_eq!(app.state.guide.walk.as_ref().unwrap().step, k + 1);
        act(&mut app, Hit::TourBack);
        assert_eq!(app.state.guide.walk.as_ref().unwrap().step, k);
        act(&mut app, Hit::TourSkip);
        assert!(app.state.guide.walk.is_none());
    }
}
