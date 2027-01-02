// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! What AQUILA opens with. Who comes to work finds the last songs, templates and the rest of it, drawn in `start_studio`.
//! Who follows the story (a switch in Settings) finds a picture that moves with the pointer, large words and music.
//!
//! When the program starts, its own window is that small one (`alone`) and nothing of the studio is laid out in it; it
//! takes the studio's place on the screen once the way is chosen (`Shell::grow`). Asked for later (Help), it is a panel
//! in the middle of the studio. A song that is opened by itself goes past it, and a setting leaves it out.
//!
//! Who chooses the story for the first time sees its introduction (`os_journey::intro`) in the same window.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Instant;

use os_journey::intro::{self, Intro};
use os_journey::scene::{self, Scene};
use os_ui::{Color, Font, Rect};
use tiny_skia::Pixmap;
use winit::keyboard::{Key, NamedKey};

use crate::app::{Action, App, State, Ui};
use crate::prefs::{self, language::Language, Check};
use crate::start_studio::{self, Look, Page};

pub(crate) const SHOW: Check = Check { key: "start_page", label: "Show the opening window", default: true };
pub(crate) const MUSIC: Check = Check { key: "start_music", label: "Music in the opening window", default: true };

/// 36 bars that lead back to the first (made with ACE Music v1 Flash: `CREDITS.md`), and how long they are.
const THEME: &[u8] = include_bytes!("../assets/opening.ogg");
const LONG: f64 = 86.4;

/// How large it is, in the program's own units.
pub(crate) const SIZE: (f32, f32) = (1180.0, 700.0);
const ROUND: f32 = 12.0;

/// The sound of the introduction, and whether it has been seen.
const FILM: &[u8] = include_bytes!("../assets/eight-bars.ogg");
const SEEN: &str = "journey_seen";

/// The two colours of the pictures.
const FIRE: Color = Color::rgb(0xff6a1f);
const SEA: Color = Color::rgb(0x19dfe8);
const WHITE: Color = Color::rgb(0xffffff);
const BLACK: Color = Color::rgb(0x05060a);

/// How long the picture goes on moving by itself after the pointer did, in seconds.
const ALIVE: f32 = 40.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Do {
    Studio, Story, Tutorials, Together,
    /// The file dialog, one of the last songs.
    Open, Recent(usize),
    /// The places of the club, in the order of [`CLUB`].
    Club(usize),
    /// A new song; a template of ours (0: without tracks) or of one's own; a tutorial; a page of `start_studio`.
    New, Template(usize), Own(usize), Tour(usize), Page(Page),
    /// What stands on the shelf.
    Shelf(Shelf),
    /// Whether it opens the next time, and whether there is music.
    Keep, Mute,
    /// Past the introduction, to the story.
    Skip,
}

/// The last songs, or what one does in front of people.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shelf { Recent, Club }

/// What one does in front of people, with the week of the story whose picture is on its card: the club of the story is
/// under one's own room.
const CLUB: [(&str, usize); 3] = [("Karaoke", 17), ("Live", 35), ("DJ", 24)];

/// One of the last songs: where it stands on the list, its name, the day it was written.
pub(crate) struct Song { pub at: usize, pub name: String, pub day: u32 }

/// The introduction while it runs. A thread reads it; then picture and sound begin together, and the picture goes by what
/// has been heard (`late`: how far it is from the clock, `from`: where the sound was begun).
struct Film { coming: mpsc::Receiver<(Intro, Option<Arc<os_engine::Sample>>)>, here: Option<Intro>, sample: Option<Arc<os_engine::Sample>>, begun: Instant, late: f32, from: f32, sounds: bool }

impl Film { fn at(&self) -> f32 { (self.begun.elapsed().as_secs_f32() + self.late).max(0.0) } }

/// The studio behind the panel, darker, as it was when the panel came; and its four corners, clear where the panel is.
struct Behind { all: Pixmap, corners: [Pixmap; 4] }

pub(crate) struct Start {
    pub open: bool,
    /// The program's window holds nothing but this.
    alone: bool,
    begun: Instant,
    shelf: Shelf,
    /// There is a last song to go on with.
    goes_on: bool,
    pub songs: RefCell<Vec<Song>>,
    pub looking: RefCell<Option<mpsc::Receiver<Vec<Song>>>>,
    /// What `start_studio` shows: the page, how the last songs look (by their place on the list; none yet, or none at
    /// all), and the templates of one's own.
    pub page: Page,
    pub looks: RefCell<Vec<Option<Option<Look>>>>,
    pub reading: RefCell<Option<mpsc::Receiver<(usize, Option<Look>)>>>,
    pub own: Vec<(String, String)>,
    /// The entry the keys are on, and the first row of cards that is shown.
    pub at: Cell<Option<usize>>,
    pub row: Cell<usize>,
    /// Where one looks from, and where the pointer wants it, -1 to 1.
    eye: Cell<f32>,
    goal: Cell<f32>,
    /// When the pointer moved last, and when it was painted last.
    stirred: Cell<Instant>,
    drawn: Cell<Instant>,
    /// The week and the scale of the picture that was asked for; a thread of its own reads and scales it.
    asked: Cell<Option<(usize, u32)>>,
    coming: RefCell<Option<mpsc::Receiver<Option<Scene>>>>,
    picture: RefCell<Option<(Scene, Instant)>>,
    cards: RefCell<Vec<(usize, (u32, u32), Vec<u8>)>>,
    mark: RefCell<Option<(u32, Vec<u8>)>>,
    behind: RefCell<Option<Behind>>,
    /// The music plays as long as this is set.
    music: Option<Arc<AtomicBool>>,
    film: Option<Film>,
}

impl Default for Start {
    fn default() -> Self {
        let now = Instant::now();
        Start {
            open: false, alone: false, begun: now, shelf: Shelf::Recent, goes_on: false, songs: RefCell::default(), looking: RefCell::default(),
            page: Page::default(), looks: RefCell::default(), reading: RefCell::default(), own: Vec::new(), at: Cell::new(None), row: Cell::new(0), eye: Cell::new(0.0), goal: Cell::new(0.0), stirred: Cell::new(now), drawn: Cell::new(now),
            asked: Cell::new(None), coming: RefCell::default(), picture: RefCell::default(), cards: RefCell::default(), mark: RefCell::default(), behind: RefCell::default(), music: None, film: None,
        }
    }
}

/// The wheel over the opening window: its cards move by a row. Whether the window is there; nothing under it is reached.
pub(crate) fn wheel(app: &mut App, notches: f32) -> bool {
    if !app.state.start.open { return false; }
    if notches != 0.0 && start_studio::scroll(&app.state, if notches > 0.0 { -1 } else { 1 }) { app.invalidate(); }
    true
}

pub(crate) fn open(app: &mut App) {
    let list = crate::recent::list();
    let (tx, rx) = mpsc::channel();
    app.state.start = Start { open: true, alone: app.state.start.alone, goes_on: !list.is_empty(), looking: RefCell::new(Some(rx)), ..Start::default() };
    if !cinema(&app.state) {
        let p = &mut app.state.start;
        p.row.set(0);
        (p.page, p.own) = (if list.is_empty() { Page::Templates } else { Page::Recent }, start_studio::own());
        p.looks = RefCell::new(vec![None; list.len().min(start_studio::MANY)]);
        p.reading = RefCell::new((!list.is_empty()).then(|| start_studio::read(&list)));
    }
    // A disk can be slow to answer.
    std::thread::spawn(move || { let _ = tx.send(songs(&list)); });
    play(app);
    app.invalidate();
}

/// Whether it is the window of the story: only for who switched that on.
pub(crate) fn cinema(s: &State) -> bool { crate::journey::on() || s.start.film.is_some() }

/// The music, round and round, beside the song and at the level of a room one talks in; nothing if it is switched off.
fn play(app: &mut App) {
    hush(app);
    if !app.state.start.open || !cinema(&app.state) || !prefs::check(&MUSIC) || app.transport.playing() { return; }
    let path = std::env::temp_dir().join("aquila-opening.ogg");
    if path.metadata().map_or(0, |m| m.len()) != THEME.len() as u64 && std::fs::write(&path, THEME).is_err() { return; }
    let mut project = crate::browser_preview::project(&path.to_string_lossy(), LONG, 0.0, 100.0);
    project.channels[0].volume = 0.45;
    let on = Arc::new(AtomicBool::new(true));
    app.transport.preview_picker(project, on.clone(), false, true);
    app.state.start.music = Some(on);
}

fn hush(app: &mut App) {
    if let Some(on) = app.state.start.music.take() { on.store(false, Ordering::Release); }
    if app.state.start.film.as_ref().is_some_and(|f| f.sounds) { app.transport.stop_preview(); }
}

fn film_file() -> PathBuf { std::env::temp_dir().join("aquila-eight-bars.ogg") }

/// The introduction of the story, in this window; the story comes after it.
pub(crate) fn show_film(app: &mut App) {
    hush(app);
    let (tx, coming) = mpsc::channel();
    let words = crate::story::opening();
    std::thread::spawn(move || {
        let path = film_file();
        if path.metadata().map_or(0, |m| m.len()) != FILM.len() as u64 { let _ = std::fs::write(&path, FILM); }
        let _ = tx.send((Intro::new(&words), os_engine::sample::load_shared(&path).ok()));
    });
    let alone = app.state.start.alone;
    if !app.state.start.open { app.state.start = Start { open: true, alone, ..Start::default() }; }
    app.state.start.film = Some(Film { coming, here: None, sample: None, begun: Instant::now(), late: 0.0, from: 0.0, sounds: false });
    app.invalidate();
}

/// Its sound from where the picture is, or none if there is to be none.
fn sing(app: &mut App) {
    let wanted = prefs::check(&MUSIC) && !app.transport.playing();
    let Some(f) = app.state.start.film.as_mut().filter(|f| f.here.is_some()) else { return };
    if f.sounds { app.transport.stop_preview(); }
    (f.from, f.sounds) = (f.at(), wanted && f.sample.is_some());
    let Some(sample) = f.sample.clone().filter(|_| f.sounds) else { return };
    let mut project = crate::browser_preview::project(&film_file().to_string_lossy(), f64::from(intro::LONG), f64::from(f.from), 120.0);
    project.channels[0].volume = 0.78;
    app.transport.preview_for(project, None, sample);
}

/// A moment of it has gone by.
fn roll(app: &mut App) {
    let (heard, at) = app.transport.preview_status();
    let Some(f) = app.state.start.film.as_mut() else { return };
    if f.here.is_none() {
        match f.coming.try_recv() {
            Ok((intro, sample)) => { (f.here, f.sample, f.begun) = (Some(intro), sample, Instant::now()); sing(app); }
            Err(mpsc::TryRecvError::Disconnected) => act(app, Do::Skip),
            Err(mpsc::TryRecvError::Empty) => {}
        }
        return app.invalidate();
    }
    if f.sounds && heard && at > 0.0 {
        let off = f.from + at as f32 - f.begun.elapsed().as_secs_f32();
        // A small difference is made up without being seen, a large one at once.
        f.late = if (off - f.late).abs() > 0.15 { off } else { f.late + 0.08 * (off - f.late) };
    }
    if f.at() >= intro::LONG { act(app, Do::Skip); } else { app.invalidate(); }
}

/// The program has started: its window is this one until the way is chosen.
pub(crate) fn open_alone(app: &mut App) {
    app.state.start.alone = true;
    open(app);
}

pub(crate) fn close(app: &mut App) {
    hush(app);
    // The pictures are as large as the window: they go with it. The program's window is the small one still until the
    // shell has seen to it (`grown`).
    app.state.start = Start { alone: app.state.start.alone, ..Start::default() };
    app.invalidate();
}

pub(crate) fn shown(s: &State) -> bool { s.start.open && s.native_view.is_none() }

/// Whether the program's window is the small one: nothing of the studio may be laid out for its size.
pub(crate) fn alone(s: &State) -> bool { s.start.alone }

/// The program's window has the studio's size.
pub(crate) fn grown(app: &mut App) {
    app.state.start.alone = false;
    app.invalidate();
}

/// The last songs that are still there.
fn songs(list: &[PathBuf]) -> Vec<Song> {
    list.iter().take(start_studio::MANY).enumerate().filter_map(|(at, f)| {
        let day = crate::project_info::day_of(f.metadata().ok()?.modified().ok()?);
        Some(Song { at, name: Path::file_stem(f)?.to_string_lossy().into_owned(), day })
    }).collect()
}

/// How long ago a day was.
pub(crate) fn when(day: u32) -> String {
    let language = Language::current();
    match crate::project_info::today().saturating_sub(day) {
        0 => language.text("Today").to_owned(),
        1 => language.text("Yesterday").to_owned(),
        n => language.text("{} days ago").replace("{}", &n.to_string()),
    }
}

/// The large words.
fn menu(s: &State) -> Vec<(&'static str, Do)> {
    let last = s.start.goes_on.then(|| ("Continue", Do::Recent(s.start.songs.borrow().first().map_or(0, |f| f.at))));
    last.into_iter().chain([("Studio", Do::Studio), ("Story", Do::Story), ("Club", Do::Shelf(Shelf::Club)), ("Tutorials", Do::Tutorials), ("Together", Do::Together)]).collect()
}

/// Whether something on it moves.
pub(crate) fn animating(s: &State) -> bool {
    let p = &s.start;
    if !cinema(s) { return shown(s) && start_studio::waits(p); }
    shown(s) && (p.film.is_some() || p.coming.borrow().is_some() || p.looking.borrow().is_some() || !crate::anim::instant() && p.stirred.get().elapsed().as_secs_f32() < ALIVE)
}

/// Asks for the next picture: as often as the screen can while one moves about, half as often while it only breathes.
pub(crate) fn tick(app: &mut App) {
    if !animating(&app.state) { return; }
    if app.state.start.film.is_some() {
        if app.state.start.drawn.get().elapsed().as_millis() >= 14 { roll(app); }
        return;
    }
    let p = &app.state.start;
    let quick = p.stirred.get().elapsed().as_secs_f32() < 1.6;
    if p.drawn.get().elapsed().as_millis() >= if quick { 14 } else { 32 } { app.invalidate(); }
}

/// The pointer moved.
pub(crate) fn stir(s: &State) { if shown(s) { s.start.stirred.set(Instant::now()); } }

pub(crate) fn act(app: &mut App, what: Do) {
    match what {
        Do::Shelf(shelf) => app.state.start.shelf = shelf,
        Do::Keep => prefs::set_check(&SHOW, !prefs::check(&SHOW)),
        Do::Mute => { prefs::set_check(&MUSIC, !prefs::check(&MUSIC)); if app.state.start.film.is_some() { sing(app); } else { play(app); } }
        Do::Studio => close(app),
        Do::Story => {
            // Who chooses the story wants it: from here on it is there, and Settings puts it away again.
            if !crate::journey::on() { prefs::set_check(&crate::journey::ON, true); }
            if prefs::text(SEEN).is_none() { return show_film(app); }
            close(app);
            crate::help::open_story(app);
        }
        Do::Skip => { prefs::set_text(SEEN, "1"); close(app); crate::help::open_story(app); }
        Do::Tutorials => { close(app); crate::help::open_tours(app); }
        Do::Together => { close(app); crate::collaboration::open(app); }
        Do::Club(0) => { close(app); crate::stage::act(app, crate::stage::Act::Open); }
        Do::Club(1) => { close(app); crate::live::open(app); }
        Do::Club(_) => { close(app); crate::dj::open(app); }
        // The song that opens closes it: one that is not chosen after all leaves it there.
        Do::Open => app.ask_discard("opening another project", crate::dialog::Next::OpenDialog),
        Do::Recent(k) => app.open_recent(k),
        Do::New => app.ask_discard("starting a new project", crate::dialog::Next::NewProject),
        Do::Template(k) => crate::start_templates::begin(app, k),
        Do::Own(k) => if let Some((pick, _)) = app.state.start.own.get(k).cloned() { app.pick_new_template(&pick); },
        Do::Tour(k) => { close(app); crate::help::begin_tour(app, k); }
        Do::Page(page) => { app.state.start.page = page; app.state.start.at.set(None); app.state.start.row.set(0); }
    }
    app.invalidate();
}

/// Arrows and Enter on the large words; Escape goes to the studio.
pub(crate) fn key(app: &mut App, key: &Key) -> bool {
    if !shown(&app.state) || !app.state.dialogs.is_empty() { return false; }
    let Key::Named(key) = key else { return true };
    if app.state.start.film.is_some() {
        if matches!(key, NamedKey::Escape | NamedKey::Enter | NamedKey::Space) { act(app, Do::Skip); }
        return true;
    }
    if !cinema(&app.state) {
        let (s, page) = (&app.state, app.state.start.page);
        match key {
            NamedKey::Escape => act(app, Do::Studio),
            NamedKey::Tab => act(app, Do::Page(start_studio::next_page(page, 1))),
            NamedKey::ArrowLeft => start_studio::step(s, -1, 0),
            NamedKey::ArrowRight => start_studio::step(s, 1, 0),
            NamedKey::ArrowUp => start_studio::step(s, 0, -1),
            NamedKey::ArrowDown => start_studio::step(s, 0, 1),
            NamedKey::Enter => { let to = s.start.at.get().and_then(|k| start_studio::choices(s).get(k).copied()); if let Some(to) = to { act(app, to); } }
            _ => {}
        }
        app.invalidate();
        return true;
    }
    let words = menu(&app.state);
    let at = app.state.start.at.get();
    match key {
        NamedKey::Escape => act(app, Do::Studio),
        NamedKey::ArrowDown => app.state.start.at.set(Some(at.map_or(0, |k| (k + 1) % words.len()))),
        NamedKey::ArrowUp => app.state.start.at.set(Some(at.map_or(0, |k| (k + words.len() - 1) % words.len()))),
        NamedKey::Enter => act(app, words[at.unwrap_or(0).min(words.len() - 1)].1),
        _ => {}
    }
    app.invalidate();
    true
}

/// The week whose cover is shown: the one the story has come to, and another one each day for who does not follow it.
fn week() -> usize { if crate::journey::on() { crate::story::progress().week() } else { 4 * (crate::project_info::today() as usize % 12) } }

fn hit(what: Do) -> Action { Action::Start(what) }

/// A number that belongs to a name: the same lines on its card every time.
fn seed(name: &str) -> u32 { name.bytes().fold(0x811c_9dc5, |h: u32, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193)).max(1) }

/// Where it stands: all of its own window, or the middle of the studio's.
fn frame(s: &State, (w, h): (f32, f32)) -> Rect {
    if s.start.alone { return Rect::new(0.0, 0.0, w, h); }
    let (wide, high) = (SIZE.0.min(w - 32.0).max(1.0), SIZE.1.min(h - 32.0).max(1.0));
    Rect::new(((w - wide) / 2.0).round(), ((h - high) / 2.0).round(), wide, high)
}

/// Whether what is under it need not be painted: it is alone, or the studio behind it is kept.
pub(crate) fn covers(ui: &Ui, s: &State) -> bool {
    let all = &ui.c.pixmap;
    s.start.alone || shown(s) && s.start.behind.borrow().as_ref().is_some_and(|b| (b.all.width(), b.all.height()) == (all.width(), all.height()))
}

/// The panel comes over the studio that has just been painted: it is kept as it is now, darker.
pub(crate) fn come(ui: &mut Ui, s: &State, whole: bool) {
    if !shown(s) || s.start.alone { return; }
    let (w, h) = ui.c.size();
    let r = frame(s, (w, h));
    ui.c.fill_rect(Rect::new(0.0, 0.0, w, h), BLACK.with_alpha(128));
    for k in 0..14 { let by = 26.0 - 1.8 * k as f32; ui.c.fill_rrect(Rect::new(r.x - by, r.y - by + 12.0, r.w + 2.0 * by, r.h + 2.0 * by), ROUND + by, BLACK.with_alpha(11)); }
    if whole { *s.start.behind.borrow_mut() = corners(&ui.c.pixmap, r, ui.c.scale).map(|corners| Behind { all: ui.c.pixmap.clone(), corners }); }
    paint(ui, s);
}

/// What `all` has at the corners of `r`, outside of their curve.
fn corners(all: &Pixmap, r: Rect, k: f32) -> Option<[Pixmap; 4]> {
    let side = (ROUND * k).ceil() as u32;
    let [x0, y0, x1, y1] = [r.x, r.y, r.right(), r.bottom()].map(|v| (v * k).round() as u32);
    let cut = |x0: u32, y0: u32, (cx, cy): (f32, f32)| {
        let mut out = Pixmap::new(side, side)?;
        for (i, to) in out.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (i as u32 % side, i as u32 / side);
            let from = all.pixel(x0 + x, y0 + y)?;
            let far = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt() - ROUND * k;
            let much = ((far + 0.5).clamp(0.0, 1.0) * 255.0).round() as u32;
            let by = |c: u8| ((u32::from(c) * much + 127) / 255) as u8;
            *to = [by(from.red()), by(from.green()), by(from.blue()), by(from.alpha())];
        }
        Some(out)
    };
    let (near, far) = (ROUND * k, side as f32 - ROUND * k);
    Some([cut(x0, y0, (near, near))?, cut(x1.checked_sub(side)?, y0, (far, near))?, cut(x0, y1.checked_sub(side)?, (near, far))?, cut(x1 - side, y1 - side, (far, far))?])
}

pub(crate) fn paint(ui: &mut Ui, s: &State) {
    let p = &s.start;
    let (w, h) = ui.c.size();
    let all = Rect::new(0.0, 0.0, w, h);
    ui.hit(all, Action::Swallow, "");
    let r = frame(s, (w, h));
    let behind = p.behind.borrow();
    if let Some(b) = &*behind { ui.c.lay(&b.all, 0, 0); }
    if p.alone { ui.c.fill_rect(all, BLACK); }
    // The way is chosen: the window is about to be the studio's.
    if !p.open { return; }
    ui.c.push_clip(r);
    ui.c.fill_rect(r, BLACK);
    window(ui, s, r);
    ui.c.pop_clip();
    if let Some(b) = &*behind {
        let k = ui.c.scale;
        let side = b.corners[0].width() as i32;
        let [x0, y0, x1, y1] = [r.x, r.y, r.right(), r.bottom()].map(|v| (v * k).round() as i32);
        for (c, (x, y)) in b.corners.iter().zip([(x0, y0), (x1 - side, y0), (x0, y1 - side), (x1 - side, y1 - side)]) { ui.c.lay(c, x, y); }
    }
}

fn window(ui: &mut Ui, s: &State, r: Rect) {
    let p = &s.start;
    let language = Language::current();
    let still = crate::anim::instant();
    let t = p.begun.elapsed().as_secs_f32();
    if let Some(rx) = &*p.looking.borrow() && let Ok(found) = rx.try_recv() { *p.songs.borrow_mut() = found; }
    if !p.songs.borrow().is_empty() || t > 30.0 { *p.looking.borrow_mut() = None; }
    if let Some(f) = &p.film { return film(ui, s, r, f); }
    if !cinema(s) { return start_studio::paint(ui, s, r); }
    scenery(ui, s, r, still, t);

    // Darker where words stand.
    let pad = (0.045 * r.w).clamp(28.0, 84.0);
    let side = 0.5 * r.w;
    // Bands that end where the next begins, on a whole pixel: two of them over each other would be a line.
    let scale = ui.c.scale;
    let edge = |k: i32| (side * k as f32 / 64.0 * scale).round() / scale;
    for k in 0..64 { ui.c.fill_rect(Rect::new(r.x + edge(k), r.y, edge(k + 1) - edge(k), r.h), BLACK.with_alpha((185.0 * (1.0 - k as f32 / 64.0).powf(1.5)) as u8)); }
    let foot = 236.0f32.min(0.42 * r.h);
    let (from, solid) = (r.bottom() - foot - 90.0, 190.0f32.min(foot + 90.0));
    ui.c.fill_rect_gradient(Rect::new(r.x, from, r.w, solid), BLACK.with_alpha(0), BLACK.with_alpha(238), 0.0);
    ui.c.fill_rect(Rect::new(r.x, from + solid, r.w, r.bottom() - from - solid), BLACK.with_alpha(238));

    frame_buttons(ui, s, r, true);
    mark(ui, p, r.x + pad, r.y + 34.0, 52.0, 26);
    if let Some((_, _, money)) = crate::journey::opening() {
        let font = Font::new(22).bold();
        let wide = ui.c.text_width(font, &money);
        ui.c.text_mid(font, r.right() - pad - wide, r.y + 60.0, crate::journey::MONEY, &money);
    }

    // The large words come in one after the other.
    let words = menu(s);
    let room = r.h - foot - 104.0 - 12.0;
    let step = (room / words.len() as f32).clamp(30.0, 68.0);
    let size = (0.74 * step) as u16;
    let top = r.y + 104.0 + 0.5 * (room - step * words.len() as f32).max(0.0);
    for (k, (name, what)) in words.iter().enumerate() {
        let come = if still { 1.0 } else { let u = ((t - 0.12 - 0.07 * k as f32) / 0.45).clamp(0.0, 1.0); 1.0 - (1.0 - u).powi(3) };
        let font = Font::new(size).bold();
        let words = language.text(name).to_uppercase();
        let y = top + step * k as f32;
        let wide = ui.c.text_width(font, &words);
        let b = Rect::new(r.x + pad - 24.0, y, wide + 62.0, step);
        if ui.hit(b, hit(*what), "") { p.at.set(Some(k)); }
        let on = p.at.get() == Some(k) || *what == Do::Shelf(Shelf::Club) && p.shelf == Shelf::Club;
        let x = r.x + pad + if on { 14.0 } else { 0.0 } - 40.0 * (1.0 - come);
        let line = y + 0.5 * (step - ui.c.line_height(font));
        if on { ui.c.fill_rect(Rect::new(r.x + pad - 8.0, y + 0.16 * step, 6.0, 0.68 * step), FIRE); }
        ui.c.text(font, x + 2.0, line + 2.0, BLACK.with_alpha((150.0 * come) as u8), &words);
        ui.c.text(font, x, line, WHITE.with_alpha((if on { 255.0 } else { 205.0 } * come) as u8), &words);
    }

    shelf(ui, s, Rect::new(r.x + pad, r.bottom() - foot, r.w - 2.0 * pad, foot - 46.0));

    // Whether it is there the next time.
    let words = language.text(SHOW.label);
    let font = Font::new(13);
    let wide = ui.c.text_width(font, words);
    let b = Rect::new(r.right() - pad - wide - 24.0, r.bottom() - 36.0, wide + 24.0, 22.0);
    let hot = ui.hit(b, hit(Do::Keep), "");
    let c = Rect::new(b.x, b.y + 3.0, 16.0, 16.0);
    let on = prefs::check(&SHOW);
    ui.c.fill_rrect(c, 4.0, if on { SEA } else { WHITE.with_alpha(40) });
    if on { ui.c.polyline(&[(c.x + 3.8, c.cy()), (c.x + 6.9, c.cy() + 3.2), (c.x + 12.4, c.cy() - 3.6)], 2.0, BLACK); }
    ui.c.text_mid(font, b.x + 24.0, b.cy(), WHITE.with_alpha(if hot { 255 } else { 170 }), words);
}

/// What the window has at its upper edge: the way out, and the music where there is some.
pub(crate) fn frame_buttons(ui: &mut Ui, s: &State, r: Rect, music: bool) {
    let p = &s.start;
    // The program's own window is moved by its upper edge. The system's lights are there on a Mac.
    if p.alone { ui.hit(Rect::new(r.x, r.y, r.w, 34.0), Action::DragWindow, ""); }
    let mut b = Rect::new(r.right() - 42.0, r.y + 10.0, 30.0, 26.0);
    if !(p.alone && cfg!(target_os = "macos") && s.studio) {
        let hot = ui.hit(b, if p.alone { Action::Close } else { hit(Do::Studio) }, "");
        if hot { ui.c.fill_rrect(b, 6.0, WHITE.with_alpha(46)); }
        for d in [-4.5, 4.5] { ui.c.line(b.cx() - 4.5, b.cy() - d, b.cx() + 4.5, b.cy() + d, 1.6, WHITE.with_alpha(if hot { 255 } else { 170 })); }
        b.x -= 36.0;
    }
    if !music { return; }
    let hot = ui.hit(b, hit(Do::Mute), "");
    if hot { ui.c.fill_rrect(b, 6.0, WHITE.with_alpha(46)); }
    let sounds = prefs::check(&MUSIC);
    ui.c.icon(if sounds { &os_ui::tabler::VOLUME } else { &os_ui::tabler::VOLUME_OFF }, Rect::new(b.cx() - 9.0, b.cy() - 9.0, 18.0, 18.0), WHITE.with_alpha(if hot { 255 } else if sounds { 170 } else { 110 }));
}

/// The introduction. A click goes past it; where that is done can be seen while the pointer moves.
fn film(ui: &mut Ui, s: &State, r: Rect, f: &Film) {
    let p = &s.start;
    p.drawn.set(Instant::now());
    ui.hit(r, hit(Do::Skip), "");
    if let Some(intro) = &f.here { intro.paint(ui.c, r, f.at()); }
    let much = 1.0 - ((p.stirred.get().elapsed().as_secs_f32() - 1.6) / 0.5).clamp(0.0, 1.0);
    if much <= 0.0 { return; }
    frame_buttons(ui, s, r, true);
    let (font, words) = (Font::new(13).bold(), Language::current().text("Skip"));
    let wide = ui.c.text_width(font, words) + 30.0;
    let b = Rect::new(r.right() - 24.0 - wide, r.bottom() - 50.0, wide, 28.0);
    let hot = ui.hit(b, hit(Do::Skip), "");
    ui.c.fill_rrect(b, 14.0, BLACK.with_alpha((150.0 * much) as u8));
    ui.c.fill_rrect(b, 14.0, WHITE.with_alpha((if hot { 90.0 } else { 46.0 } * much) as u8));
    ui.c.text_center(font, b, WHITE.with_alpha((255.0 * much) as u8), words);
}

/// The picture over all of `r`, and where one looks from: it follows the pointer a little late, and breathes.
fn scenery(ui: &mut Ui, s: &State, r: Rect, still: bool, t: f32) {
    let p = &s.start;
    let now = Instant::now();
    let step = now.duration_since(p.drawn.replace(now)).as_secs_f32().min(0.1);
    if !still { p.goal.set(0.85 * (1.0 - 2.0 * (ui.mouse.0 - r.x) / r.w.max(1.0)).clamp(-1.0, 1.0) + 0.15 * (0.33 * t).sin()); }
    p.eye.set(p.eye.get() + (p.goal.get() - p.eye.get()) * (1.0 - (-step / 0.16).exp()));
    let scale = ui.c.scale * (r.w / scene::SIZE.0).max(r.h / scene::SIZE.1);
    let wanted = (week(), (scale * 100.0) as u32);
    let mut coming = p.coming.borrow_mut();
    if p.asked.get() != Some(wanted) && coming.is_none() {
        p.asked.set(Some(wanted));
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || { let _ = tx.send(Scene::new(wanted.0, scale)); });
        *coming = Some(rx);
    }
    let mut picture = p.picture.borrow_mut();
    match coming.as_ref().map(|rx| rx.try_recv()) {
        // One of another size takes the place of the one that is there without coming out of the dark again.
        Some(Ok(new)) => { if let Some(new) = new { let since = picture.as_ref().map_or(now, |p| p.1); *picture = Some((new, since)); } *coming = None; }
        Some(Err(mpsc::TryRecvError::Disconnected)) => *coming = None,
        Some(Err(mpsc::TryRecvError::Empty)) | None => {}
    }
    if let Some((scene, since)) = &*picture {
        scene.seen(ui.c, r, if still { 9.0 } else { t }, p.eye.get());
        let veil = 1.0 - (since.elapsed().as_secs_f32() / 0.7).min(1.0);
        if veil > 0.0 && !still { ui.c.fill_rect(r, BLACK.with_alpha((veil * 255.0) as u8)); }
    }
}

/// The record with the eagles, and the name.
pub(crate) fn mark(ui: &mut Ui, p: &Start, x: f32, y: f32, side: f32, size: u16) {
    let px = (side * ui.c.scale).round() as u32;
    let mut kept = p.mark.borrow_mut();
    if kept.as_ref().is_none_or(|k| k.0 != px) { *kept = crate::splash::mark(px).map(|m| (px, m)); }
    if let Some((_, m)) = &*kept { ui.c.image_rgba(Rect::new(x - 6.0, y, side, side), px as usize, px as usize, m); }
    ui.c.text_mid(Font::new(size).bold(), x + side + 8.0, y + 0.5 * side, WHITE, "AQUILA");
}

/// The last songs, or the places of the club, as cards beside each other.
fn shelf(ui: &mut Ui, s: &State, r: Rect) {
    let p = &s.start;
    let language = Language::current();
    let songs = p.songs.borrow();
    if p.goes_on {
        let (font, words) = (Font::new(16).bold(), language.text("Recent"));
        let wide = ui.c.text_width(font, words);
        let hot = ui.hit(Rect::new(r.x, r.y, wide + 6.0, 28.0), hit(Do::Shelf(Shelf::Recent)), "");
        let on = p.shelf == Shelf::Recent;
        ui.c.text(font, r.x, r.y + 2.0, WHITE.with_alpha(if on { 255 } else if hot { 220 } else { 150 }), words);
        if on { ui.c.fill_rect(Rect::new(r.x, r.y + 25.0, wide, 2.5), FIRE); }
    }
    let (font, words) = (Font::new(13).bold(), language.text("Open..."));
    let wide = ui.c.text_width(font, words) + 30.0;
    let k = Rect::new(r.right() - wide, r.y - 2.0, wide, 28.0);
    let hot = ui.hit(k, hit(Do::Open), "");
    ui.c.fill_rrect(k, 14.0, WHITE.with_alpha(if hot { 70 } else { 34 }));
    ui.c.text_center(font, k, WHITE, words);

    let tall = r.h - 40.0;
    if tall < 56.0 { return; }
    let gap = 12.0;
    let many = if p.shelf == Shelf::Club { CLUB.len() } else { crate::recent::SHOWN };
    let fit = ((r.w + gap) / (140.0 + gap)).floor().clamp(1.0, 7.0);
    let wide = (r.w - gap * (fit - 1.0)) / fit;
    for k in 0..many.min(fit as usize) {
        let song = if p.shelf != Shelf::Recent { None } else { let Some(f) = songs.get(k) else { break }; Some(f) };
        let c = Rect::new(r.x + (wide + gap) * k as f32, r.y + 40.0, wide, tall);
        let (what, name, small) = match song {
            Some(f) => (Do::Recent(f.at), f.name.clone(), when(f.day)),
            None => (Do::Club(k), language.text(CLUB[k].0).to_owned(), String::new()),
        };
        if song.is_some() { lines(ui, c, &name); } else { picture(ui, p, c, CLUB[k].1); }
        // The song that is gone on with is the first of them.
        if ui.hit(c, hit(what), "") || song.is_some() && k == 0 && p.at.get() == Some(0) { ui.c.stroke_rrect(c, 10.0, 2.0, if song.is_some() { FIRE } else { SEA }); }
        ui.c.text_clip(Font::new(15).bold(), c.x + 12.0, c.bottom() - if small.is_empty() { 30.0 } else { 44.0 }, c.w - 24.0, WHITE, &name);
        ui.c.text_clip(Font::new(12), c.x + 12.0, c.bottom() - 23.0, c.w - 24.0, WHITE.with_alpha(165), &small);
    }
}

/// One of the pictures of the story on a card, darker under the words.
fn picture(ui: &mut Ui, p: &Start, c: Rect, week: usize) {
    let k = ui.c.scale;
    let size = ((c.w * k).round().max(1.0) as u32, (c.h * k).round().max(1.0) as u32);
    let mut cards = p.cards.borrow_mut();
    let at = cards.iter().position(|q| q.0 == week && q.1 == size).unwrap_or_else(|| {
        cards.retain(|q| q.1 == size);
        cards.push((week, size, scene::of_week(week, size.0, size.1).map_or_else(Vec::new, |px| crate::help::story_pixels(px, 10.0 * k))));
        cards.len() - 1
    });
    if cards[at].2.is_empty() { ui.c.fill_rrect(c, 10.0, Color::rgb(0x10131a)); } else { ui.c.image_rgba(c, size.0 as usize, size.1 as usize, &cards[at].2); }
}

/// The card of a song of one's own: bars that belong to its name.
fn lines(ui: &mut Ui, c: Rect, name: &str) {
    ui.c.fill_rrect(c, 10.0, Color::rgb(0x0d1017).with_alpha(232));
    let mut roll = seed(name);
    let mut any = || { roll ^= roll << 13; roll ^= roll >> 17; roll ^= roll << 5; (roll >> 8) as f32 / 16_777_216.0 };
    let ink = if any() < 0.5 { FIRE } else { SEA };
    let (high, step) = (c.h - 62.0, 5.0);
    if high < 12.0 { return; }
    let many = ((c.w - 24.0) / step) as usize;
    let (a, b) = (3.0 + 5.0 * any(), any() * 6.0);
    for k in 0..many {
        let u = k as f32 / many as f32;
        let tall = high * (0.16 + 0.84 * (0.5 + 0.5 * (u * a * std::f32::consts::TAU + b).sin()) * (0.35 + 0.65 * any()));
        ui.c.fill_rrect(Rect::new(c.x + 12.0 + step * k as f32, c.y + 12.0 + 0.5 * (high - tall), 3.0, tall), 1.5, ink.with_alpha(215));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(app: &mut App, c: &mut os_ui::Canvas) { app.tick(); app.paint(c, None); }
    fn has(app: &App, what: Do) -> bool { app.hits.iter().any(|h| h.action == hit(what)) }
    /// Painted until the picture and the songs are there and have come out of the dark.
    fn settle(app: &mut App, c: &mut os_ui::Canvas) {
        let begun = Instant::now();
        loop {
            frame(app, c);
            let p = &app.state.start;
            // Without a song it goes on looking for one: that is not waited for.
            let looked = p.looking.borrow().is_none() || begun.elapsed().as_secs_f32() > 2.5;
            let seen = if cinema(&app.state) { p.picture.borrow().as_ref().is_some_and(|q| q.1.elapsed().as_secs_f32() > 0.8) } else { !start_studio::waits(p) };
            if looked && seen || begun.elapsed().as_secs() > 20 { break; }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        frame(app, c);
    }
    fn save(c: &os_ui::Canvas, name: &str) { if let Some(dir) = std::env::var_os("AQUILA_SHOTS") { c.pixmap.save_png(Path::new(&dir).join(name)).unwrap(); } }

    /// A song to open later that plays in parts, like a real one.
    fn song(dir: &Path, name: &str, bpm: f64, key: (u8, u8), turn: usize) -> PathBuf {
        const PARTS: [[u32; 7]; 3] = [[4, 8, 8, 4, 8, 8, 4], [8, 16, 8, 2, 16, 8, 8], [2, 8, 4, 8, 4, 8, 2]];
        // 1: one clip for the whole part. 2: takes with a breath between them.
        const PLAY: [[u8; 7]; 9] = [[0, 1, 1, 0, 1, 1, 0], [0, 1, 1, 0, 1, 1, 1], [1, 1, 1, 1, 1, 1, 1], [0, 2, 2, 0, 2, 2, 0], [0, 0, 1, 0, 0, 1, 1], [0, 0, 2, 0, 0, 2, 0], [1, 0, 0, 1, 0, 0, 1], [0, 0, 1, 1, 0, 1, 0], [2, 0, 1, 0, 0, 1, 0]];
        let mut app = App::new(None);
        app.start_no_tracks();
        let s = &mut app.state;
        (s.tempo, s.project.tempo, s.project.harmony) = (bpm, Some(bpm), Some((key.0, key.1, 0)));
        let bar = s.project.bar_ticks();
        for row in 0..5 + turn * 3 % 5 {
            let (number, ink) = (row as u16 + 1, crate::new_tracks::TINTS[(row + turn) % 10]);
            let p = crate::patterns::pat_mut(s, number);
            p.color = Some(os_model::Rgb::new((ink >> 16) as u8, (ink >> 8) as u8, ink as u8));
            p.notes.push(os_model::Note::step(0, 0));
            let mut at = 0;
            for (part, long) in PARTS[turn % 3].into_iter().enumerate() {
                let whole = PLAY[(row + turn * 2 * (row / 2)) % 9][part];
                let takes: Vec<(u32, u32)> = match whole { 0 => Vec::new(), 1 => vec![(at, long)], _ => (0..long).step_by(4).map(|k| (at + k, 3)).collect() };
                for (at, long) in takes { crate::playlist::arr_mut(s).clips.push(os_model::Clip::new(at * bar, long * bar, row as u16, os_model::ClipSource::Pattern(number))); }
                at += long;
            }
        }
        // Every other one has its cover.
        if turn % 2 == 0 {
            let look = ["big", "film", "small"][turn / 2 % 3];
            let m = os_release::Metadata { title: name.into(), artist: "Ade".into(), cover: format!("{:02} {look}", [13, 8, 2, 17, 11][turn / 2 % 5]), ..os_release::Metadata::default() };
            app.state.project.info.release_metadata = Some(m.to_store());
        }
        let file = dir.join(format!("{name}.lmn"));
        app.save_to(file.clone());
        file
    }

    fn over(app: &mut App, c: &mut os_ui::Canvas, what: Do) {
        let r = app.hits.iter().find(|h| h.action == hit(what)).unwrap().rect;
        app.mouse_move(r.cx(), r.cy());
        app.invalidate();
        frame(app, c);
    }

    /// Templates of one's own come after ours: with the wheel and with the keys one gets to all of them.
    #[test]
    fn a_row_of_cards_further_down_are_the_templates_of_ones_own() {
        let mut app = App::new(None);
        app.plugins = crate::plugins::Plugins::builtins();
        let mut c = os_ui::Canvas::new(1180, 700, 1.0).unwrap();
        open_alone(&mut app);
        app.state.start.own = (1..=6).map(|k| (format!("Mine/{k}"), format!("Mine {k}"))).collect();
        settle(&mut app, &mut c);
        let ours = crate::start_templates::TEMPLATES.len();
        assert!(has(&app, Do::Template(0)) && !has(&app, Do::Own(5)), "the last does not fit");
        app.mouse_move(700.0, 300.0);
        for _ in 0..9 { app.wheel(0.0, -1.0, false, false); }
        app.invalidate();
        frame(&mut app, &mut c);
        assert!(has(&app, Do::Own(5)) && has(&app, Do::Template(ours)) && !has(&app, Do::Template(0)));
        save(&c, "studio-own.png");
        for _ in 0..9 { app.wheel(0.0, 1.0, false, false); }
        app.mouse_move(2.0, 2.0);
        for _ in 0..5 { key(&mut app, &Key::Named(NamedKey::ArrowDown)); }
        app.invalidate();
        frame(&mut app, &mut c);
        assert!(app.state.start.at.get().is_some_and(|k| k >= 12) && has(&app, Do::Own(3)), "{:?}", app.state.start.at.get());
    }

    /// Who comes to work finds their songs as they are, what to begin from and the rest, and no story, picture or music.
    /// `AQUILA_SHOTS=<dir>` saves it.
    #[test]
    fn without_the_story_it_is_a_window_to_work_from() {
        let mut app = App::new(None);
        prefs::set_check(&crate::dock::ONE_WINDOW, true);
        app.plugins = crate::plugins::Plugins::builtins();
        let mut c = os_ui::Canvas::new(2360, 1400, 2.0).unwrap();
        // Without a song it is there with what to begin from.
        open_alone(&mut app);
        settle(&mut app, &mut c);
        let all = [Page::Recent, Page::Templates, Page::Club, Page::Together, Page::Tutorials];
        assert!(!cinema(&app.state) && app.state.start.page == Page::Templates && app.state.start.music.is_none());
        for what in [Do::New, Do::Open, Do::Keep, Do::Template(0), Do::Template(crate::start_templates::TEMPLATES.len())].into_iter().chain(all.map(Do::Page)) { assert!(has(&app, what), "{what:?}"); }
        assert!(!has(&app, Do::Story) && !has(&app, Do::Mute) && app.hits.iter().any(|h| h.action == Action::DragWindow));
        over(&mut app, &mut c, Do::Template(1));
        save(&c, "studio-templates.png");
        act(&mut app, Do::Studio);
        // With songs they are what it shows, each as it is, and one that cannot be read has a card all the same.
        let dir = tempfile::tempdir().unwrap();
        let bad = dir.path().join("Broken.lmn");
        std::fs::write(&bad, b"not a song").unwrap();
        crate::recent::add(&bad);
        for (k, (name, bpm, key)) in [("Ottavo piano", 128.0, (2, 67)), ("Colazione", 88.0, (5, 67)), ("Intro live", 120.0, (7, 73)), ("Demo voce 3", 76.0, (0, 67)), ("Tram 2", 140.0, (6, 73)), ("Boom bap", 92.5, (4, 73)), ("Navigli di notte", 90.0, (9, 73))].into_iter().enumerate() {
            crate::recent::add(&song(dir.path(), name, bpm, key, k));
        }
        open_alone(&mut app);
        settle(&mut app, &mut c);
        assert_eq!(app.state.start.page, Page::Recent);
        assert!((0..8).all(|k| has(&app, Do::Recent(k))) && !has(&app, Do::Recent(8)));
        {
            let looks = app.state.start.looks.borrow();
            assert_eq!(looks[0].as_ref().unwrap().as_ref().unwrap().words(), "90 BPM  \u{b7}  A min  \u{b7}  1:57");
            assert!(looks[7] == Some(None), "what cannot be read has no look");
            let covers: Vec<bool> = looks.iter().take(7).map(|l| l.as_ref().unwrap().as_ref().unwrap().has_cover()).collect();
            assert_eq!(covers, [true, false, true, false, true, false, true], "a song that has a cover shows it");
        }
        over(&mut app, &mut c, Do::Recent(0));
        save(&c, "studio-recent.png");
        let begun = Instant::now();
        for _ in 0..10 { app.invalidate(); frame(&mut app, &mut c); }
        println!("{:.1} ms for one picture", begun.elapsed().as_secs_f32() * 100.0);
        // The other pages, each with what it has.
        for (page, what, name) in [(Page::Club, Do::Club(1), "club"), (Page::Together, Do::Together, "together"), (Page::Tutorials, Do::Tour(2), "tutorials")] {
            act(&mut app, Do::Page(page));
            app.invalidate();
            frame(&mut app, &mut c);
            over(&mut app, &mut c, what);
            save(&c, &format!("studio-{name}.png"));
        }
        // With the keys: a page further, the next card, and it opens.
        app.mouse_move(2.0, 2.0);
        key(&mut app, &Key::Named(NamedKey::Tab));
        assert_eq!(app.state.start.page, Page::Recent);
        for k in [NamedKey::ArrowRight, NamedKey::ArrowRight, NamedKey::ArrowDown, NamedKey::ArrowLeft] { key(&mut app, &Key::Named(k)); }
        assert_eq!(app.state.start.at.get(), Some(4));
        key(&mut app, &Key::Named(NamedKey::Enter));
        assert!(!app.state.start.open && app.state.session.path.as_ref().is_some_and(|p| p.ends_with("Intro live.lmn")), "{:?}", app.state.session.path);
        // A template begins with its tracks, and a tutorial with its first card.
        open(&mut app);
        act(&mut app, Do::Template(1));
        assert!(!app.state.start.open && app.state.project.channels.len() == 5 && app.state.session.path.is_none());
        open(&mut app);
        act(&mut app, Do::Tour(0));
        assert!(!app.state.start.open && app.state.guide.walk.is_some());
        // Small, everything is still there.
        open(&mut app);
        let mut small = os_ui::Canvas::new(760, 520, 1.0).unwrap();
        settle(&mut app, &mut small);
        for what in [Do::New, Do::Open, Do::Keep, Do::Recent(0), Do::Recent(7)].into_iter().chain(all.map(Do::Page)) { assert!(has(&app, what), "{what:?} in a small window"); }
        save(&small, "studio-small.png");
        // The story is a switch away, and has its own window.
        prefs::set_check(&crate::journey::ON, true);
        open(&mut app);
        assert!(cinema(&app.state));
    }

    /// The window of the story. Each way leads where its word says, the switch leaves it out, and a song that is opened goes past it.
    /// `AQUILA_SHOTS=<dir>` saves it.
    #[test]
    fn it_opens_and_leads_to_each_place() {
        let mut app = App::new(None);
        // The look the program starts with: a test has the other one by itself.
        prefs::set_check(&crate::dock::ONE_WINDOW, true);
        prefs::set_check(&crate::journey::ON, true);
        app.set_design(os_theme::design::Design::Lemon, false);
        app.state.screen = (1440.0, 900.0);
        let mut c = os_ui::Canvas::new(1440, 900, 1.0).unwrap();
        frame(&mut app, &mut c);
        assert!(!has(&app, Do::Studio), "it is not there by itself");
        // Over the studio, no song yet.
        open(&mut app);
        settle(&mut app, &mut c);
        for what in [Do::Studio, Do::Story, Do::Tutorials, Do::Together, Do::Open, Do::Keep] { assert!(has(&app, what), "{what:?}"); }
        assert!(!has(&app, Do::Recent(0)) && covers_now(&app, &c));
        save(&c, "start-first.png");
        // The music is there until it is switched off, and that is remembered.
        assert!(app.state.start.music.is_some() && has(&app, Do::Mute));
        act(&mut app, Do::Mute);
        assert!(app.state.start.music.is_none() && !prefs::check(&MUSIC));
        open(&mut app);
        assert!(app.state.start.music.is_none());
        act(&mut app, Do::Mute);
        let on = app.state.start.music.clone().unwrap();
        act(&mut app, Do::Shelf(Shelf::Club));
        settle(&mut app, &mut c);
        assert!(has(&app, Do::Club(0)) && has(&app, Do::Club(1)));
        save(&c, "start-club.png");
        act(&mut app, Do::Club(0));
        assert!(crate::stage::shown(&app.state) && !app.state.start.open && !on.load(Ordering::Acquire), "the music stays in the window");
        crate::stage::act(&mut app, crate::stage::Act::Open);
        // Songs of one's own, one of them gone: the last that is there is gone on with.
        let dir = tempfile::tempdir().unwrap();
        for name in ["Forty dollars", "Number 37", "Night at the harbour", "Gone"] { let f = dir.path().join(format!("{name}.lmn")); if name != "Gone" { std::fs::write(&f, b"x").unwrap(); } crate::recent::add(&f); }
        open(&mut app);
        settle(&mut app, &mut c);
        key(&mut app, &Key::Named(NamedKey::ArrowDown));
        assert_eq!((app.state.start.at.get(), menu(&app.state)[0]), (Some(0), ("Continue", Do::Recent(1))));
        for _ in 0..3 { app.invalidate(); frame(&mut app, &mut c); }
        assert!(has(&app, Do::Recent(3)) && !has(&app, Do::Recent(0)) && !has(&app, Do::Recent(4)));
        save(&c, "start-recent.png");
        key(&mut app, &Key::Named(NamedKey::Escape));
        assert!(!app.state.start.open);
        // The story begins with its introduction the first time, which a click or a key goes past.
        open(&mut app);
        act(&mut app, Do::Story);
        assert!(crate::journey::on() && app.state.start.open && app.state.start.music.is_none());
        let begun = Instant::now();
        while app.state.start.film.as_ref().is_some_and(|f| f.here.is_none() || f.at() < 0.3) && begun.elapsed().as_secs() < 20 { std::thread::sleep(std::time::Duration::from_millis(20)); frame(&mut app, &mut c); }
        // Half a minute into it, however long the pictures took to come.
        let film = app.state.start.film.as_mut().unwrap();
        film.late += 27.0 - film.at();
        app.invalidate();
        frame(&mut app, &mut c);
        save(&c, "start-film.png");
        assert!(has(&app, Do::Skip) && has(&app, Do::Mute) && !has(&app, Do::Studio) | !app.state.start.alone);
        key(&mut app, &Key::Named(NamedKey::Escape));
        assert!(!app.state.start.open && crate::help::is_open(&app.state) && prefs::text(SEEN).is_some());
        app.state.settings.open = false;
        // From then on the story at once; and the film ends by itself.
        open(&mut app);
        act(&mut app, Do::Story);
        assert!(!app.state.start.open && crate::help::is_open(&app.state));
        app.state.settings.open = false;
        show_film(&mut app);
        let begun = Instant::now();
        while app.state.start.film.as_ref().is_some_and(|f| f.here.is_none()) && begun.elapsed().as_secs() < 20 { std::thread::sleep(std::time::Duration::from_millis(20)); frame(&mut app, &mut c); }
        // Silent, or the picture would go back to where its sound is.
        let film = app.state.start.film.as_mut().unwrap();
        (film.late, film.sounds) = (intro::LONG, false);
        std::thread::sleep(std::time::Duration::from_millis(20));
        frame(&mut app, &mut c);
        assert!(!app.state.start.open && crate::help::is_open(&app.state), "it ended");
        app.state.settings.open = false;
        open(&mut app);
        act(&mut app, Do::Tutorials);
        assert!(crate::help::on_tours(&app.state));
        app.state.settings.open = false;
        assert!(prefs::check(&SHOW));
        open(&mut app);
        act(&mut app, Do::Keep);
        assert!(!prefs::check(&SHOW) && app.state.start.open);
        // Small, it still has the words and the shelf.
        let mut small = os_ui::Canvas::new(760, 520, 1.0).unwrap();
        settle(&mut app, &mut small);
        for what in [Do::Recent(1), Do::Studio, Do::Story, Do::Tutorials, Do::Together] { assert!(has(&app, what), "{what:?} in a small window"); }
        save(&small, "start-small.png");
    }

    fn covers_now(app: &App, c: &os_ui::Canvas) -> bool { app.state.start.behind.borrow().as_ref().is_some_and(|b| b.all.width() == c.pixmap.width()) }

    /// When the program starts its window holds nothing else, and nothing of the studio moves to fit that size. The
    /// studio comes once the window has its own (`grown`).
    #[test]
    fn the_first_window_is_its_own_and_leaves_the_studio_as_it_was() {
        let mut app = App::new(None);
        let mut large = os_ui::Canvas::new(1440, 900, 1.0).unwrap();
        frame(&mut app, &mut large);
        app.state.raise(crate::app::Win::Mixer);
        app.invalidate();
        frame(&mut app, &mut large);
        let places = |app: &App| app.state.wins.map(|w| (w.rect, w.maxed, w.mini));
        let before = places(&app);
        open_alone(&mut app);
        let mut c = os_ui::Canvas::new(2360, 1400, 2.0).unwrap();
        settle(&mut app, &mut c);
        assert!(has(&app, Do::New) && app.hits.iter().any(|h| h.action == Action::DragWindow) && app.hits.iter().all(|h| !matches!(h.action, Action::MenuItem(..) | Action::Menu(_))));
        save(&c, "start-alone.png");
        let begun = Instant::now();
        for _ in 0..10 { app.invalidate(); frame(&mut app, &mut c); }
        println!("{:.1} ms for one picture", begun.elapsed().as_secs_f32() * 100.0);
        act(&mut app, Do::Studio);
        frame(&mut app, &mut c);
        assert!(alone(&app.state) && app.hits.iter().all(|h| h.action == Action::Swallow), "the studio waits for its window");
        assert_eq!(places(&app), before);
        grown(&mut app);
        frame(&mut app, &mut large);
        assert!(places(&app) == before && !alone(&app.state) && app.hits.iter().any(|h| matches!(h.action, Action::Menu(_))));
    }
}
