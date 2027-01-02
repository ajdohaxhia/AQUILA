// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! What a musician sees on a stage: the set on the left, the sound that the keys play in letters to be read from two metres away,
//! its instruments, and the keyboard with the keys that each of them answers.

use os_live::{At, Layer, Song, Sound, Touch, TriggerMode};
use os_ui::tabler::{self, TablerIcon};
use os_ui::{Color, Font, Rect};
use winit::keyboard::{Key, NamedKey};

use crate::app::{Action, App, State, Ui};
use crate::knobs::KnobId;
use crate::live::LAct;
use crate::live_mics::{self, MicAct};
use crate::live_pads::PadAct;
use crate::live_remote::RemoteAct;
use crate::mixer;
use crate::live_sounds::{at, pick, row};
use crate::playlist::{Cmd, PItem, Popup};
use crate::prefs::language::Language;
use crate::views::track::{tile, Picture};
use crate::views::{glyphs, FrameInfo};

const WHITE: Color = Color::rgb(0xffffff);
const DARK: Color = Color::rgb(0x0b0c0f);
const RED: Color = Color::rgb(0xff5a4d);
const LEFT: TablerIcon = TablerIcon { filled: false, d: "M 15 6 L 9 12 L 15 18" };
const RIGHT: TablerIcon = TablerIcon { filled: false, d: "M 9 6 L 15 12 L 9 18" };
const UP: TablerIcon = TablerIcon { filled: false, d: "M 6 15 L 12 9 L 18 15" };
const DOWN: TablerIcon = TablerIcon { filled: false, d: "M 6 9 L 12 15 L 18 9" };
/// The keys of a piano: from the lowest A to the highest C.
const LOWEST: u8 = 21;
const HIGHEST: u8 = 108;
const WHITES: f32 = 52.0;
/// What the parts of a song are mostly called.
const NAMES: [&str; 6] = ["Intro", "Verse", "Chorus", "Bridge", "Solo", "Outro"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Pick(usize, usize),
    Go(bool),
    /// A pedal that goes back or on: it is pressed next, or forgotten.
    Teach(bool),
    Unteach(bool),
    NewSong,
    NewSound,
    /// The instruments that could join the sound, and one of them, by its number in the project.
    Add,
    Join(u16),
    /// One that is not in the project yet, from the plug-ins.
    New,
    Leave(usize),
    Mute(usize),
    Octave(usize, i8),
    Touch(usize),
    /// The lowest or the highest key of an instrument, in the hand.
    Edge(usize, bool),
    /// How loud a microphone is, in the hand.
    Fader(u16),
    /// Where it whistles, under the finger.
    Whistle,
    Name(usize, Option<usize>),
    Called(usize, usize, usize),
    Copy(usize, usize),
    Move(usize, Option<usize>, bool),
    Remove(usize, Option<usize>),
    /// A backing track for a song, and the button that starts and stops it.
    Backing(usize),
    Play,
    /// A pad: what it has to play, how it plays, and where.
    Fill(usize),
    Manner(usize),
    Way(usize),
}

/// The name that is being written: of a song, or of one of its sounds.
#[derive(Debug, Clone, PartialEq)]
pub struct Naming {
    song: usize,
    sound: Option<usize>,
    text: String,
    /// Nothing is written yet: the first letter takes the place of the old name.
    fresh: bool,
}

fn does(what: Act) -> Action { Action::Live(LAct::Stage(what)) }
fn tr(text: &str) -> &str { Language::current().text(text) }
fn font(px: f32) -> Font { Font::new(px.round().max(9.0) as u16) }
fn is_black(key: u8) -> bool { matches!(key % 12, 1 | 3 | 6 | 8 | 10) }

/// How a key is called: the middle C is C5 here, as everywhere in the program.
fn called(key: u8) -> String { crate::rack::key_name(u16::from(key)) }

/// Where a key is on a keyboard of so much width, from its left edge.
fn span(key: u8, width: f32) -> (f32, f32) {
    let white = width / WHITES;
    let before = |k: u8| (LOWEST..k).filter(|k| !is_black(*k)).count() as f32 * white;
    let key = key.clamp(LOWEST, HIGHEST);
    if is_black(key) { let c = before(key); (c - 0.3 * white, c + 0.3 * white) } else { (before(key), before(key) + white) }
}

/// The key under a place of the keyboard. At either end an instrument gets all the keys that are left.
fn key_at(x: f32, width: f32, high: bool) -> u8 {
    let key = (LOWEST..=HIGHEST).min_by(|a, b| {
        let far = |k: u8| { let (l, r) = span(k, width); (x - 0.5 * (l + r)).abs() };
        far(*a).total_cmp(&far(*b))
    }).unwrap_or(LOWEST);
    match key { LOWEST if !high => 0, HIGHEST if high => 127, k => k }
}

fn ink(s: &State, layer: &Layer) -> Color {
    row(s, layer).and_then(|k| s.project.channels[k].color).map_or(Color::rgb(0x6d8dff), |c| Color::rgb(u32::from(c.r) << 16 | u32::from(c.g) << 8 | u32::from(c.b)))
}

fn name_of(s: &State, layer: &Layer) -> String {
    row(s, layer).and_then(|k| s.project.channels[k].name.clone()).unwrap_or_else(|| layer.name.clone())
}

/// A set is never empty: the first song has one sound, with the instrument that was being played.
pub(crate) fn open(app: &mut App) {
    if app.state.live.setlist.songs.is_empty() { act(app, Act::NewSong); }
}

fn current(app: &mut App) -> Option<&mut Sound> {
    let at = at(&app.state);
    app.state.live.setlist.songs.get_mut(at.song)?.sounds.get_mut(at.sound)
}

fn new_sound(app: &App, song: usize) -> Sound {
    let s = &app.state;
    let have: Vec<&str> = s.live.setlist.songs.get(song).map(|g| g.sounds.iter().map(|x| x.name.as_str()).collect()).unwrap_or_default();
    let name = NAMES[1..5].iter().map(|n| tr(n)).find(|n| !have.contains(n)).map_or_else(|| format!("{}", have.len() + 1), str::to_owned);
    // The next sound begins as the one before: on a stage little changes at a time.
    let layers = s.live.setlist.sound(at(s)).map(|x| x.layers.clone()).filter(|l| !l.is_empty()).unwrap_or_else(|| {
        s.project.channels.get(s.selected_channel).filter(|c| plays(c)).map(|c| vec![Layer::new(c.index, c.name.clone().unwrap_or_default())]).unwrap_or_default()
    });
    Sound { name, layers }
}

/// Whether a channel is an instrument that keys can play.
fn plays(c: &os_model::Channel) -> bool { c.kind != os_model::ChannelKind::Automation && c.kind != os_model::ChannelKind::AudioClip }

pub(crate) fn act(app: &mut App, what: Act) {
    (app.state.live.naming, app.state.live.teach) = (None, None);
    crate::live_sounds::keep_levels(&mut app.state);
    let here = at(&app.state);
    match what {
        Act::Pick(song, sound) => pick(app, At { song, sound }),
        Act::Go(on) => { crate::live_sounds::go(app, on); }
        Act::Teach(on) => app.state.live.teach = Some(on),
        Act::Unteach(on) => crate::live_sounds::forget_pedal(on),
        Act::NewSong => {
            let n = app.state.live.setlist.songs.len();
            let sound = new_sound(app, n);
            app.state.live.setlist.songs.push(Song { title: format!("{} {}", tr("Song"), n + 1), bpm: app.state.tempo, count_in_bars: 1, sounds: vec![sound], ..Default::default() });
            pick(app, At { song: n, sound: 0 });
        }
        Act::NewSound => {
            let sound = new_sound(app, here.song);
            let Some(song) = app.state.live.setlist.songs.get_mut(here.song) else { return act(app, Act::NewSong) };
            let to = (here.sound + 1).min(song.sounds.len());
            song.sounds.insert(to, sound);
            pick(app, At { sound: to, ..here });
        }
        Act::Add => {
            let have: Vec<u16> = app.state.live.setlist.sound(here).map(|x| x.layers.iter().filter_map(|l| row(&app.state, l)).map(|k| app.state.project.channels[k].index).collect()).unwrap_or_default();
            let items: Vec<PItem> = app.state.project.channels.iter().filter(|c| plays(c) && !have.contains(&c.index)).map(|c| item(c.name.clone().unwrap_or_else(|| format!("{}", c.index + 1)), Act::Join(c.index))).collect();
            let mut items = if items.is_empty() { vec![PItem::new(tr("There are no other instruments in this project").to_owned(), Cmd::Nothing).off()] } else { items };
            items.extend([PItem::sep(), item(tr("A new instrument…"), Act::New)]);
            menu(app, items);
        }
        Act::New => {
            app.state.live.coming = Some(app.state.project.channels.len());
            crate::plugin_picker::open(app, crate::plugin_menu::Target::Gen(None));
        }
        Act::Join(number) => {
            let name = app.state.project.channels.iter().find(|c| c.index == number).and_then(|c| c.name.clone()).unwrap_or_default();
            if app.state.live.setlist.sound(here).is_none() { act(app, Act::NewSound); }
            if let Some(x) = current(app) { x.layers.push(Layer::new(number, name)); }
        }
        Act::Leave(k) => if let Some(x) = current(app).filter(|x| k < x.layers.len()) { x.layers.remove(k); },
        Act::Mute(k) => if let Some(l) = current(app).and_then(|x| x.layers.get_mut(k)) { l.silent = !l.silent; },
        Act::Octave(k, by) => if let Some(l) = current(app).and_then(|x| x.layers.get_mut(k)) { l.shift = (l.shift + 12 * by).clamp(-36, 36); },
        Act::Touch(k) => if let Some(l) = current(app).and_then(|x| x.layers.get_mut(k)) { l.touch = Touch::ALL[(l.touch as usize + 1) % 4]; },
        Act::Edge(..) | Act::Fader(_) | Act::Whistle => {}
        Act::Backing(song) => { pick(app, At { song, sound: if song == here.song { here.sound } else { 0 } }); crate::live_pads::act(app, PadAct::Backing); }
        Act::Play => crate::live_pads::act(app, if app.state.live.backing.is_some() { PadAct::Stop } else { PadAct::Start }),
        Act::Fill(k) => { app.state.live.pad = k; crate::live_pads::act(app, PadAct::Assign); }
        Act::Manner(k) => { app.state.live.pad = k; crate::live_pads::act(app, PadAct::Mode); }
        Act::Way(k) => { app.state.live.pad = k; crate::live_pads::act(app, PadAct::Output); }
        Act::Name(song, sound) => {
            let Some(g) = app.state.live.setlist.songs.get(song) else { return };
            let text = sound.map_or_else(|| g.title.clone(), |k| g.sounds.get(k).map(|x| x.name.clone()).unwrap_or_default());
            app.state.live.naming = Some(Naming { song, sound, text, fresh: true });
        }
        Act::Called(song, sound, k) => if let Some(x) = app.state.live.setlist.songs.get_mut(song).and_then(|g| g.sounds.get_mut(sound)) { x.name = tr(NAMES[k]).to_owned(); },
        Act::Copy(song, sound) => if let Some(g) = app.state.live.setlist.songs.get_mut(song) && let Some(x) = g.sounds.get(sound).cloned() {
            g.sounds.insert(sound + 1, x);
            pick(app, At { song, sound: sound + 1 });
        },
        Act::Move(song, sound, down) => {
            let set = &mut app.state.live.setlist;
            let to = |k: usize, n: usize| if down { (k + 1 < n).then_some(k + 1) } else { k.checked_sub(1) };
            match sound {
                None => if let Some(t) = to(song, set.songs.len()) { set.move_song(song, t); if here.song == song { app.state.live.current = t; } else if here.song == t { app.state.live.current = song; } },
                Some(k) => if let Some(g) = set.songs.get_mut(song) && let Some(t) = to(k, g.sounds.len()) { g.sounds.swap(k, t); if here.sound == k { app.state.live.sound = t; } else if here.sound == t { app.state.live.sound = k; } },
            }
        }
        Act::Remove(song, sound) => {
            let live = &mut app.state.live;
            match sound {
                None if song < live.setlist.songs.len() => { live.setlist.songs.remove(song); if live.current > song || live.current >= live.setlist.songs.len() { live.current = live.current.saturating_sub(1); } if here.song == song { live.sound = 0; } }
                Some(k) => if let Some(g) = live.setlist.songs.get_mut(song).filter(|g| k < g.sounds.len()) { g.sounds.remove(k); if here.sound > k || here.sound >= g.sounds.len() { live.sound = here.sound.saturating_sub(1); } },
                None => {}
            }
            open(app);
        }
    }
    app.invalidate();
}

fn item(name: impl Into<String>, what: Act) -> PItem { PItem::new(name.into(), Cmd::Press(Box::new(does(what)))) }

fn menu(app: &mut App, items: Vec<PItem>) {
    let (x, y) = app.mouse;
    app.state.playlist.popup = Some(Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() });
    app.invalidate();
}

/// The other button on a song, a sound or an instrument: what can be done with it.
pub(crate) fn right(app: &mut App) -> bool {
    if !app.state.live.open || app.modal_open() || app.state.playlist.popup.is_some() { return false; }
    let what = match app.top_hit(app.mouse.0, app.mouse.1).map(|h| h.action.clone()) {
        Some(Action::Live(LAct::Stage(what))) => what,
        Some(Action::Live(LAct::Pad(PadAct::Play(k)))) => {
            let Some(pad) = app.state.live.soundboard.banks.first().and_then(|b| b.get(k)) else { return true };
            let items = vec![item(tr("Another file…"), Act::Fill(k)), PItem::sep(), item(format!("{}: {}", tr("It plays"), tr(manner(&pad.mode))), Act::Manner(k)), item(format!("{}: {}", tr("Output"), if pad.output == "Main" { "Master".to_owned() } else { format!("{} {}", tr("Mixer"), pad.output) }), Act::Way(k))];
            menu(app, items);
            return true;
        }
        _ => return false,
    };
    if let Act::Go(on) = what {
        let mut items = vec![item(tr("Teach it a pedal…"), Act::Teach(on))];
        if crate::live_sounds::has_pedal(on) { items.push(item(tr("Forget the pedal"), Act::Unteach(on))); }
        menu(app, items);
        return true;
    }
    let Act::Pick(song, sound) = what else { return true };
    let only = app.state.live.setlist.songs.get(song).is_none_or(|g| g.sounds.len() < 2);
    let is_song = song != app.state.live.current || app.hits.iter().any(|h| h.rect.contains(app.mouse.0, app.mouse.1) && h.hint == "song");
    let items = if is_song {
        vec![item(tr("Its backing track…"), Act::Backing(song)), PItem::sep(), item(tr("Rename…"), Act::Name(song, None)), item(tr("Move up"), Act::Move(song, None, false)), item(tr("Move down"), Act::Move(song, None, true)), PItem::sep(), item(tr("Take it out of the set"), Act::Remove(song, None))]
    } else {
        let mut v: Vec<PItem> = NAMES.iter().enumerate().map(|(k, n)| item(tr(n), Act::Called(song, sound, k))).collect();
        v.extend([item(tr("Another name…"), Act::Name(song, Some(sound))), PItem::sep(), item(tr("Duplicate"), Act::Copy(song, sound)), item(tr("Move up"), Act::Move(song, Some(sound), false)), item(tr("Move down"), Act::Move(song, Some(sound), true)), PItem::sep(), { let out = item(tr("Remove"), Act::Remove(song, Some(sound))); if only { out.off() } else { out } }]);
        v
    };
    menu(app, items);
    true
}

/// Something that is moved with the mouse: the edge of an instrument's keys.
pub(crate) fn press(app: &mut App) -> bool {
    if !app.state.live.open || app.modal_open() || app.state.playlist.popup.is_some() { return false; }
    if app.state.live.naming.is_some() { keep_name(app); }
    let at = app.mouse;
    match app.top_hit(at.0, at.1).map(|h| (h.action.clone(), h.rect)) {
        Some((Action::Live(LAct::Stage(Act::Edge(k, high))), _)) => { app.state.live.edge = Some((k, high)); true }
        Some((Action::Live(LAct::Stage(Act::Fader(t))), r)) => {
            if mixer::locked(&app.state, t) { app.state.live.message = mixer::LOCK_MESSAGE.into(); return true; }
            crate::history::fader(&mut app.state, t, false);
            app.state.live.fader = Some((t, at.1, mixer::volume(&app.state, t), r.h - 18.0));
            true
        }
        Some((Action::Live(LAct::Stage(Act::Whistle)), r)) => { app.state.live.whistle = Some(r); drag(app, at.0, at.1) }
        _ => false,
    }
}

pub(crate) fn drag(app: &mut App, x: f32, y: f32) -> bool {
    if let Some(r) = app.state.live.whistle {
        app.state.live.notch_hz = hertz((x - r.x) / r.w.max(1.0));
        app.invalidate();
        return true;
    }
    if let Some((t, from, was, tall)) = app.state.live.fader {
        // From where it was taken: a touch alone moves nothing.
        let level = mixer::volume(&app.state, t);
        let to = (was + f64::from((from - y) / tall.max(20.0))).clamp(0.0, 1.0);
        mixer::move_faders(&mut app.state, &[(t, level)], t, level, to - level);
        app.invalidate();
        return true;
    }
    let Some((k, high)) = app.state.live.edge else { return false };
    let board = app.state.live.board.get();
    let key = key_at(x - board.x, board.w.max(1.0), high);
    if let Some(l) = current(app).and_then(|s| s.layers.get_mut(k)) {
        if high { l.high = key.max(l.low); } else { l.low = key.min(l.high); }
    }
    app.invalidate();
    true
}

pub(crate) fn release(app: &mut App) -> bool {
    let other = app.state.live.fader.take().is_some() | app.state.live.whistle.take().is_some();
    app.state.live.edge.take().is_some() || other
}

fn keep_name(app: &mut App) {
    let Some(n) = app.state.live.naming.take() else { return };
    let text = n.text.trim();
    if !text.is_empty() && let Some(g) = app.state.live.setlist.songs.get_mut(n.song) {
        match n.sound { None => g.title = text.to_owned(), Some(k) => if let Some(x) = g.sounds.get_mut(k) { x.name = text.to_owned(); } }
    }
    app.invalidate();
}

/// What is written while a name is open; true if the key was for it.
pub(crate) fn write(app: &mut App, key: &Key) -> bool {
    let Some(n) = app.state.live.naming.as_mut() else { return false };
    match key {
        Key::Named(NamedKey::Enter | NamedKey::Tab) => keep_name(app),
        Key::Named(NamedKey::Escape) => app.state.live.naming = None,
        Key::Named(NamedKey::Backspace) => { if std::mem::take(&mut n.fresh) { n.text.clear(); } else { n.text.pop(); } }
        Key::Named(NamedKey::Space) => { n.fresh = false; n.text.push(' '); }
        Key::Named(NamedKey::ArrowRight | NamedKey::End) => n.fresh = false,
        Key::Character(c) if n.text.chars().count() < 60 => { if std::mem::take(&mut n.fresh) { n.text.clear(); } n.text.push_str(c); }
        _ => {}
    }
    app.invalidate();
    true
}

/// Words on one line, halfway up `cy`, as long as there is room.
fn line(ui: &mut Ui, f: Font, x: f32, cy: f32, w: f32, ink: Color, text: &str) {
    let y = cy - 0.5 * ui.c.line_height(f);
    ui.c.text_clip(f, x, y, w, ink, text);
}

fn pill(ui: &mut Ui, r: Rect, what: Action, words: &str, on: bool, ink: Color) {
    let hot = ui.hit(r, what, String::new());
    ui.c.fill_rrect(r, 0.5 * r.h, if on { ink.with_alpha(if hot { 255 } else { 232 }) } else { WHITE.with_alpha(if hot { 40 } else { 18 }) });
    let f = ui.c.fit_font(font((0.44 * r.h).clamp(11.0, 16.0)).bold(), words, r.w - 14.0);
    ui.c.text_center(f, r, if on { WHITE } else { WHITE.with_alpha(215) }, words);
}

fn round(ui: &mut Ui, r: Rect, what: Action, icon: &TablerIcon, on: bool, ink: Color, hint: &str) {
    let hot = ui.hit(r, what, hint.to_owned());
    ui.c.fill_circle(r.cx(), r.cy(), 0.5 * r.w, if on { ink.with_alpha(if hot { 255 } else { 235 }) } else { WHITE.with_alpha(if hot { 44 } else { 22 }) });
    glyphs::draw(ui, icon, r, 0.46 * r.w, WHITE.with_alpha(if on { 255 } else { 225 }));
}

pub(crate) fn paint(ui: &mut Ui, s: &State, _f: &FrameInfo) {
    let l = &s.live;
    let (w, h) = ui.c.size();
    let all = Rect::new(0.0, 0.0, w, h);
    ui.hit(all, Action::Swallow, "");
    ui.c.fill_rect_gradient(all, Color::rgb(0x15171d), DARK, 0.0);
    // The top: the pages, and what saves a concert.
    let accent = ui.t.accent;
    let (mut x, y) = (22.0, 16.0);
    for (k, name) in ["Sounds", "Pads", "Microphones", "Feedback", "Words", "Phone"].into_iter().enumerate() {
        let wide = ui.c.text_width(font(15.0).bold(), tr(name)) + 34.0;
        pill(ui, Rect::new(x, y, wide, 34.0), Action::Live(LAct::Page(k)), tr(name), l.page == k, accent);
        x += wide + 6.0;
    }
    let safe = crate::live_safety::switch();
    let mut right = w - 22.0 - 34.0;
    round(ui, Rect::new(right, y, 34.0, 34.0), Action::Live(LAct::Close), &tabler::X, false, accent, tr("Close"));
    right -= 52.0;
    for (icon, what, on, hint) in [(&tabler::VOLUME, LAct::MuteMaster, safe.master_muted(), "Mute everything"), (&tabler::MUSIC, LAct::MuteBacking, safe.backing_muted(), "Mute the backing"), (&tabler::MICROPHONE, LAct::MuteMics, safe.mics_muted(), "Mute the microphones")] {
        round(ui, Rect::new(right, y, 34.0, 34.0), Action::Live(if on { LAct::Restore } else { what }), icon, on, RED, tr(hint));
        // What is silent is crossed out.
        if on { ui.c.line(right + 10.0, y + 10.0, right + 24.0, y + 24.0, 2.0, WHITE); }
        right -= 42.0;
    }
    let body = Rect::new(22.0, 70.0, w - 44.0, h - 70.0 - 22.0);
    if l.page == 0 { return sounds(ui, s, body); }
    match l.page {
        1 => pads(ui, s, body),
        2 => microphones(ui, s, body),
        3 => whistles(ui, s, body),
        4 => words(ui, s, body),
        _ => phones(ui, s, body),
    }
    message(ui, s, body);
}

fn message(ui: &mut Ui, s: &State, body: Rect) {
    ui.c.text_clip(font(13.0), body.x, body.bottom() - 16.0, body.w, WHITE.with_alpha(150), tr(&s.live.message));
}

/// How loud something is: a fader as on a desk, and beside it what comes out.
fn fader(ui: &mut Ui, rail: Rect, v: f32, c: Color, hot: bool) {
    let (top, high) = (rail.y + 9.0, rail.h - 18.0);
    let y = top + (1.0 - v) * high;
    ui.c.fill_rrect(Rect::new(rail.cx() - 2.5, top, 5.0, high), 2.5, WHITE.with_alpha(30));
    ui.c.fill_rrect(Rect::new(rail.cx() - 2.5, y, 5.0, (top + high - y).max(0.0)), 2.5, c);
    ui.c.fill_rrect(Rect::new(rail.cx() - 15.0, y - 7.0, 30.0, 16.0), 5.0, Color::rgb(0).with_alpha(120));
    ui.c.fill_rrect(Rect::new(rail.cx() - 15.0, y - 9.0, 30.0, 17.0), 5.0, Color::rgb(if hot { 0xffffff } else { 0xd9dbe2 }));
    ui.c.fill_rect(Rect::new(rail.cx() - 10.0, y - 1.0, 20.0, 1.5), Color::rgb(0x3a3d46));
}

/// A place between the lowest and the highest pitch that can whistle, as a frequency, and back.
fn hertz(part: f32) -> u16 { (80.0 * 125f32.powf(part.clamp(0.0, 1.0))).round() as u16 }
fn part(hz: f32) -> f32 { (hz / 80.0).ln() / 125f32.ln() }

/// Where a microphone whistles: a finger on the place, and a narrow cut takes it out.
fn whistles(ui: &mut Ui, s: &State, body: Rect) {
    use crate::live_feedback::{filters, frequency, FeedbackAct};
    let tracks = live_mics::tracks(s);
    if tracks.is_empty() { return; }
    let accent = ui.t.accent;
    let pos = tracks.iter().position(|t| *t == s.selected_mixer);
    let first = pos.unwrap_or(0) / 4 * 4;
    let w = (body.w - 3.0 * 12.0 - if tracks.len() > 4 { 124.0 } else { 0.0 }) / 4.0;
    for (k, &t) in tracks.iter().skip(first).take(4).enumerate() {
        pill(ui, Rect::new(body.x + k as f32 * (w + 12.0), body.y, w, 46.0), Action::Live(LAct::Mic(MicAct::Select(t))), &mixer::name(s, t), pos == Some(first + k), accent);
    }
    if tracks.len() > 4 {
        for (to, x, icon) in [(first.saturating_sub(4), body.right() - 104.0, &LEFT), (if first + 4 < tracks.len() { first + 4 } else { first }, body.right() - 46.0, &RIGHT)] {
            round(ui, Rect::new(x, body.y, 46.0, 46.0), Action::Live(LAct::Mic(MicAct::Select(tracks[to]))), icon, false, accent, "");
        }
    }
    let r = Rect::new(body.x, body.y + 64.0, body.w, body.h - 64.0 - 84.0);
    let Some(track) = pos.map(|k| tracks[k]) else {
        return ui.c.text_center(font(17.0), r, WHITE.with_alpha(140), tr("Select a microphone insert"));
    };
    let (cuts, hz) = (filters(s, track), frequency(s));
    ui.hit(r, does(Act::Whistle), tr("Put your finger where it whistles").to_owned());
    ui.c.fill_rrect(r, 16.0, Color::rgb(0x14161b));
    let x_of = |f: f32| r.x + part(f) * r.w;
    for (f, name) in [(100.0, "100"), (200.0, "200"), (500.0, "500"), (1000.0, "1k"), (2000.0, "2k"), (5000.0, "5k")] {
        ui.c.fill_rect(Rect::new(x_of(f), r.y + 10.0, 1.0, r.h - 44.0), WHITE.with_alpha(16));
        ui.c.text_center(font(13.0), Rect::new(x_of(f) - 30.0, r.bottom() - 30.0, 60.0, 20.0), WHITE.with_alpha(110), name);
    }
    // What is left of the voice: flat, with a notch for every cut.
    let (zero, deep) = (r.y + 0.34 * r.h, 0.36 * r.h);
    let line_of: Vec<(f32, f32)> = (0..=1600).map(|k| {
        let p = k as f32 / 1600.0;
        let down: f32 = cuts.iter().filter(|c| c.2).map(|c| (-((p - part(f32::from(c.1))) / 0.012).powi(2)).exp()).sum();
        (r.x + p * r.w, zero + down.min(1.3) * deep)
    }).collect();
    ui.c.polyline(&line_of, 3.0, accent);
    for &(_, f, on) in &cuts {
        let (x, c) = (x_of(f32::from(f)), if on { accent } else { WHITE.with_alpha(90) });
        if !on { ui.c.line(x, zero, x, zero + deep, 2.0, c); }
        ui.c.fill_circle(x, zero + deep + 10.0, 5.0, c);
        ui.c.text_center(font(14.0).bold(), Rect::new(x - 50.0, zero + deep + 20.0, 100.0, 20.0), c, &pitch(f));
    }
    // The finger.
    let x = x_of(f32::from(hz)).clamp(r.x + 1.0, r.right() - 1.0);
    ui.c.fill_rect(Rect::new(x - 1.0, r.y + 52.0, 2.0, r.h - 90.0), WHITE.with_alpha(200));
    let tag = Rect::new((x - 56.0).clamp(r.x + 8.0, r.right() - 120.0), r.y + 14.0, 112.0, 38.0);
    ui.c.fill_rrect(tag, 19.0, WHITE);
    ui.c.text_center(font(19.0).bold(), tag, Color::rgb(0x111318), &pitch(hz));
    // Three cuts are as many as a voice can bear.
    let y = r.bottom() + 20.0;
    let b = Rect::new(body.cx() - 130.0, y, 260.0, 52.0);
    let full = cuts.len() >= 3;
    pill(ui, b, Action::Live(LAct::Feedback(FeedbackAct::Cut(hz))), tr("Cut it here"), !full, accent);
    for k in 0..3 { ui.c.fill_circle(b.cx() + (k as f32 - 1.0) * 16.0, b.bottom() + 9.0, 3.5, if k < cuts.len() { accent } else { WHITE.with_alpha(40) }); }
    if !cuts.is_empty() {
        let paused = cuts.iter().all(|c| !c.2);
        pill(ui, Rect::new(b.x - 216.0, y + 4.0, 200.0, 44.0), Action::Live(LAct::Feedback(FeedbackAct::Bypass)), tr(if paused { "Enable cuts" } else { "Bypass cuts" }), paused, accent);
        pill(ui, Rect::new(b.right() + 16.0, y + 4.0, 200.0, 44.0), Action::Live(LAct::Feedback(FeedbackAct::Reset)), tr("Remove cuts"), false, accent);
    }
}

/// The phones that follow the set, and what each of them may touch.
fn phones(ui: &mut Ui, s: &State, body: Rect) {
    let does = |a: RemoteAct| Action::Live(LAct::Remote(a));
    let (accent, remote) = (ui.t.accent, &s.remote);
    let pair = tr("Pair a phone…");
    if remote.devices.is_empty() || remote.server.is_none() {
        // A phone, and the button that brings one.
        let p = Rect::new(body.cx() - 46.0, body.cy() - 150.0, 92.0, 168.0);
        ui.c.stroke_rrect(p, 18.0, 3.0, WHITE.with_alpha(130));
        ui.c.fill_rrect(Rect::new(p.cx() - 14.0, p.bottom() - 16.0, 28.0, 4.0), 2.0, WHITE.with_alpha(130));
        glyphs::draw(ui, &tabler::MUSIC, Rect::new(p.x, p.y, p.w, p.h - 10.0), 38.0, accent);
        return pill(ui, Rect::new(body.cx() - 120.0, p.bottom() + 34.0, 240.0, 52.0), does(RemoteAct::Pair), pair, true, accent);
    }
    let now = remote.live_index.min(remote.devices.len() - 1);
    let n = (remote.devices.len() + 1) as f32;
    let w = ((body.w - 12.0 * (n - 1.0)) / n).min(320.0);
    for (k, d) in remote.devices.iter().enumerate() {
        pill(ui, Rect::new(body.x + k as f32 * (w + 12.0), body.y, w, 46.0), does(RemoteAct::Choose(k)), &d.name, k == now, accent);
    }
    pill(ui, Rect::new(body.x + (n - 1.0) * (w + 12.0), body.y, w, 46.0), does(RemoteAct::Pair), pair, false, accent);
    let device = &remote.devices[now];
    let r = Rect::new(body.x, body.y + 70.0, body.w, (body.h - 110.0).min(420.0));
    let (w, h) = ((r.w - 3.0 * 14.0) / 4.0, (r.h - 14.0) / 2.0);
    for (k, name) in ["Lyrics", "Setlist", "Playback", "Mic levels", "Mute", "Effects", "Pads", "Recording"].into_iter().enumerate() {
        let b = Rect::new(r.x + (k % 4) as f32 * (w + 14.0), r.y + (k / 4) as f32 * (h + 14.0), w, h);
        let on = device.permissions.iter().any(|p| p == os_remote::LIVE_PERMISSIONS[k]);
        let hot = ui.hit(b, does(RemoteAct::Toggle(device.connected_at, k)), String::new());
        ui.c.fill_rrect(b, 16.0, if on { accent.with_alpha(if hot { 255 } else { 225 }) } else { WHITE.with_alpha(if hot { 36 } else { 14 }) });
        ui.c.text_center(font(20.0).bold(), b, WHITE.with_alpha(if on { 255 } else { 170 }), tr(name));
    }
}

fn pitch(hz: u16) -> String { if hz < 1000 { format!("{hz} Hz") } else { format!("{:.1} kHz", f32::from(hz) / 1000.0) } }

/// Whether one hears a microphone in the loudspeakers.
fn heard(how: os_model::InputMonitoring) -> &'static str {
    use os_model::InputMonitoring::*;
    match how { Off => "Not heard", Armed => "Heard when armed", On => "Heard" }
}

/// The microphones, four at a time: where each comes in, how loud it is, and what helps the voice.
fn microphones(ui: &mut Ui, s: &State, body: Rect) {
    let mic = |a: MicAct| Action::Live(LAct::Mic(a));
    let tracks = live_mics::tracks(s);
    if tracks.is_empty() { return; }
    let accent = ui.t.accent;
    let first = tracks.iter().position(|t| *t == s.selected_mixer).unwrap_or(0) / 4 * 4;
    let foot = 46.0;
    let gap = 16.0;
    let w = (body.w - 3.0 * gap) / 4.0;
    let h = (body.h - foot - 40.0).min(600.0);
    for (k, &t) in tracks.iter().skip(first).take(4).enumerate() {
        let Some(m) = mixer::track(s, t) else { continue };
        let r = Rect::new(body.x + k as f32 * (w + gap), body.y, w, h);
        let input = s.mixer.recording.inputs.get(&t);
        let on = input.is_some() && m.enabled;
        ui.c.fill_rrect(r, 16.0, Color::rgb(0x1d2027));
        ui.c.fill_rect_gradient(Rect::new(r.x, r.y, r.w, 0.4 * r.h), accent.with_alpha(if on { 50 } else { 12 }), accent.with_alpha(0), 16.0);
        let side = 50.0;
        tile(ui, Rect::new(r.x + 16.0, r.y + 16.0, side, side), Picture::Voice, Some(accent), on);
        line(ui, font(18.0).bold(), r.x + side + 30.0, r.y + 16.0 + 0.5 * side, r.w - side - 46.0, WHITE.with_alpha(if m.enabled { 255 } else { 130 }), &mixer::name(s, t));
        let b = Rect::new(r.x + 16.0, r.y + side + 30.0, r.w - 32.0, 36.0);
        pill(ui, b, mic(MicAct::Input(t)), &input.map_or_else(|| tr("Choose an input").to_owned(), |i| i.label()), false, accent);
        let low = r.bottom() - 52.0;
        let rail = Rect::new(r.right() - 48.0, b.bottom() + 18.0, 32.0, low - 16.0 - b.bottom() - 18.0);
        // What comes out, beside the fader.
        let db = s.mixer.meters.get(usize::from(t)).map_or(crate::meters::SILENT, |m| m.db[0].max(m.db[1]));
        let part = ((db + 54.0) / 54.0).clamp(0.0, 1.0);
        let bar = Rect::new(rail.x - 14.0, rail.y + 9.0, 6.0, rail.h - 18.0);
        ui.c.fill_rrect(bar, 3.0, WHITE.with_alpha(22));
        if part > 0.0 { ui.c.fill_rrect(Rect::new(bar.x, bar.bottom() - part * bar.h, bar.w, part * bar.h), 3.0, if db > -3.0 { RED } else if db > -12.0 { Color::rgb(0xffc24a) } else { Color::rgb(0x57d08a) }); }
        let hot = ui.hit(rail, does(Act::Fader(t)), tr("Volume").to_owned());
        fader(ui, rail, mixer::volume(s, t) as f32, if m.enabled { accent } else { accent.with_alpha(80) }, hot);
        // Eight helpers, two by two.
        let left = Rect::new(r.x + 16.0, rail.y, bar.x - r.x - 32.0, rail.h);
        let (cw, ch) = ((left.w - 8.0) / 2.0, ((left.h - 24.0) / 4.0).min(110.0));
        for (i, name) in ["HP + EQ", "Gate", "Denoise", "Compressor", "De-esser", "Tune", "Reverb", "Delay"].into_iter().enumerate() {
            let lit = live_mics::slot(s, t, live_mics::EFFECTS[i]).is_some_and(|k| m.slot_on[usize::from(k)]) && m.slots_enabled;
            let b = Rect::new(left.x + (i % 2) as f32 * (cw + 8.0), left.y + (i / 2) as f32 * (ch + 8.0), cw, ch);
            let hot = ui.hit(b, mic(MicAct::Effect(t, i as u8)), String::new());
            ui.c.fill_rrect(b, 10.0, if lit { accent.with_alpha(if hot { 255 } else { 225 }) } else { WHITE.with_alpha(if hot { 36 } else { 16 }) });
            let f = ui.c.fit_font(font(14.0).bold(), tr(name), b.w - 12.0);
            ui.c.text_center(f, b, WHITE.with_alpha(if lit { 255 } else { 185 }), tr(name));
        }
        // To be recorded, to hear it, and silence.
        let armed = s.mixer.recording.armed.contains(&t);
        let a = Rect::new(r.x + 16.0, low, 36.0, 36.0);
        let hot = ui.hit(a, mic(MicAct::Arm(t)), tr("Arm").to_owned());
        ui.c.fill_circle(a.cx(), a.cy(), 18.0, WHITE.with_alpha(if hot { 44 } else { 20 }));
        ui.c.fill_circle(a.cx(), a.cy(), 7.5, if armed { RED } else { WHITE.with_alpha(120) });
        let half = (r.w - 32.0 - 36.0 - 16.0) / 2.0;
        pill(ui, Rect::new(a.right() + 8.0, low, half, 36.0), mic(MicAct::Monitor(t)), tr(heard(m.recording.monitor)), m.recording.monitor.audible(armed), accent);
        pill(ui, Rect::new(a.right() + 16.0 + half, low, half, 36.0), mic(MicAct::Mute(t)), tr("Mute"), !m.enabled, RED);
    }
    let y = body.y + h + 18.0;
    let records = s.rec.audio;
    let b = Rect::new(body.cx() - 90.0, y, 180.0, foot);
    pill(ui, b, mic(if records { MicAct::Stop } else { MicAct::Record }), tr(if records { "Stop" } else { "Record" }), records, RED);
    for (to, x, icon) in [(first.checked_sub(4), b.x - 62.0, &LEFT), ((first + 4 < tracks.len()).then_some(first + 4), b.right() + 16.0, &RIGHT)] {
        if let Some(to) = to { round(ui, Rect::new(x, y, foot, foot), mic(MicAct::Select(tracks[to])), icon, false, accent, ""); }
    }
}

/// How a pad answers the finger.
fn manner(mode: &TriggerMode) -> &'static str {
    match mode { TriggerMode::OneShot => "One shot", TriggerMode::Hold => "Hold", TriggerMode::Toggle => "Toggle", TriggerMode::Loop => "Loop" }
}

/// Sixteen pads for the whole hand. One that is empty asks for its sound; one that sounds is lit.
fn pads(ui: &mut Ui, s: &State, body: Rect) {
    const INKS: [u32; 4] = [0x4a90d9, 0xb06ae0, 0x4fb37a, 0xe08a3a];
    let Some(bank) = s.live.soundboard.banks.first() else { return };
    let across = if body.w > 2.4 * body.h { 8 } else { 4 };
    let down = 16usize.div_ceil(across);
    let gap = 14.0;
    let (w, h) = ((body.w - gap * (across - 1) as f32) / across as f32, (body.h - 26.0 - gap * (down - 1) as f32) / down as f32);
    for (k, pad) in bank.iter().take(16).enumerate() {
        let r = Rect::new(body.x + (k % across) as f32 * (w + gap), body.y + (k / across) as f32 * (h + gap), w, h);
        let c = Color::rgb(INKS[k / 4]);
        if pad.file.is_none() {
            let hot = ui.hit(r, does(Act::Fill(k)), tr("Choose a sound for this pad").to_owned());
            ui.c.fill_rrect(r, 16.0, WHITE.with_alpha(if hot { 20 } else { 8 }));
            ui.c.stroke_rrect(r, 16.0, 1.5, c.with_alpha(if hot { 200 } else { 70 }));
            glyphs::draw(ui, &tabler::PLUS, r, 28.0, WHITE.with_alpha(if hot { 230 } else { 110 }));
            continue;
        }
        let (hot, lit) = (ui.hit(r, Action::Live(LAct::Pad(PadAct::Play(k))), String::new()), s.live.lit >> k & 1 == 1);
        ui.c.fill_rect_gradient(r, c.with_alpha(if lit { 255 } else if hot { 150 } else { 110 }), c.with_alpha(if lit { 215 } else { 60 }), 16.0);
        if lit { ui.c.stroke_rrect(r.outset(3.0), 19.0, 3.0, c.with_alpha(120)); }
        let f = ui.c.fit_font(font((0.17 * r.h).clamp(15.0, 26.0)).bold(), &pad.name, r.w - 28.0);
        ui.c.text_center(f, r, WHITE, &pad.name);
        let f = font(13.0);
        line(ui, f, r.x + 14.0, r.bottom() - 18.0, r.w - 28.0, WHITE.with_alpha(if lit { 220 } else { 130 }), tr(manner(&pad.mode)));
    }
}

/// The words of the song, as large as the screen allows.
fn words(ui: &mut Ui, s: &State, body: Rect) {
    let l = &s.live;
    let Some(song) = l.setlist.songs.get(l.current).filter(|g| !g.lyrics.is_empty()) else {
        return ui.c.text_center(font(17.0), body, WHITE.with_alpha(140), tr("No lyrics in this entry"));
    };
    let high = (body.h / 7.5).clamp(40.0, 96.0);
    for (k, line) in song.lyrics.iter().enumerate().skip(l.lyric_line.saturating_sub(1)).take(6) {
        let now = k == l.lyric_line;
        let y = body.y + 30.0 + (k + 1 - l.lyric_line.max(1).min(k + 1)) as f32 * high;
        let f = ui.c.fit_font(font(high * if now { 0.62 } else { 0.48 }).bold(), line, body.w - 40.0);
        ui.c.text_center(f, Rect::new(body.x, y, body.w, high), WHITE.with_alpha(if now { 255 } else if k < l.lyric_line { 60 } else { 130 }), line);
    }
    for (on, x) in [(LAct::LyricPrev, body.x), (LAct::LyricNext, body.right() - 64.0)] {
        let icon = if on == LAct::LyricPrev { &UP } else { &DOWN };
        round(ui, Rect::new(x, body.cy() - 32.0, 64.0, 64.0), Action::Live(on), icon, false, ui.t.accent, "");
    }
}

/// The set: every song, and under the one that is played its sounds. It moves by itself, so what comes next is always in sight.
fn list(ui: &mut Ui, s: &State, r: Rect) {
    const SONG: f32 = 46.0;
    const SOUND: f32 = 36.0;
    let (l, here) = (&s.live, at(s));
    let accent = ui.t.accent;
    let rows = Rect::new(r.x, r.y, r.w, r.h - 92.0);
    let tall = l.setlist.songs.len() as f32 * SONG + l.setlist.songs.get(here.song).map_or(0.0, |g| g.sounds.len() as f32 * SOUND);
    let now = here.song as f32 * SONG + SONG + here.sound as f32 * SOUND;
    let mut y = rows.y - (now - 0.5 * rows.h).clamp(0.0, (tall - rows.h).max(0.0));
    ui.c.push_clip(rows);
    let writing = |song: usize, sound: Option<usize>| l.naming.as_ref().filter(|n| (n.song, n.sound) == (song, sound)).map(|n| format!("{}|", n.text));
    for (k, song) in l.setlist.songs.iter().enumerate() {
        let b = Rect::new(rows.x, y, rows.w, SONG - 4.0);
        y += SONG;
        if b.bottom() > rows.y && b.y < rows.bottom() {
            let hot = ui.hit(b, does(Act::Pick(k, 0)), "song");
            let on = k == here.song;
            if hot || on { ui.c.fill_rrect(b, 9.0, WHITE.with_alpha(if on { 20 } else { 12 })); }
            ui.c.text_center(font(14.0), Rect::new(b.x, b.y, 38.0, b.h), WHITE.with_alpha(110), &format!("{}", k + 1));
            let f = font(17.0).bold();
            let title = writing(k, None).unwrap_or_else(|| song.title.clone());
            let backing = on && song.backing_track.is_some();
            if backing {
                let (p, plays) = (Rect::new(b.right() - 37.0, b.cy() - 15.0, 30.0, 30.0), l.backing.is_some());
                round(ui, p, does(Act::Play), if plays { &tabler::PLAYER_STOP } else { &tabler::PLAYER_PLAY }, plays, accent, tr("The backing of this song"));
            }
            line(ui, f, b.x + 38.0, b.cy(), b.w - if backing { 84.0 } else { 48.0 }, WHITE.with_alpha(if on { 255 } else { 190 }), &title);
        }
        if k != here.song { continue; }
        for (j, sound) in song.sounds.iter().enumerate() {
            let b = Rect::new(rows.x + 30.0, y, rows.w - 30.0, SOUND - 4.0);
            y += SOUND;
            if b.bottom() <= rows.y || b.y >= rows.bottom() { continue; }
            let hot = ui.hit(b, does(Act::Pick(k, j)), "");
            let on = j == here.sound;
            ui.c.fill_rrect(b, 8.0, if on { accent } else { WHITE.with_alpha(if hot { 26 } else { 0 }) });
            let f = font(15.5);
            let name = writing(k, Some(j)).unwrap_or_else(|| sound.name.clone());
            line(ui, if on { f.bold() } else { f }, b.x + 12.0, b.cy(), b.w - 20.0, WHITE.with_alpha(if on { 255 } else { 190 }), &name);
        }
    }
    ui.c.pop_clip();
    let half = 0.5 * (r.w - 8.0);
    for (k, (words, what)) in [("+ Sound", does(Act::NewSound)), ("+ Song", does(Act::NewSong)), ("Open a set…", Action::Live(LAct::LoadSetlist)), ("Save the set…", Action::Live(LAct::SaveSetlist))].into_iter().enumerate() {
        pill(ui, Rect::new(r.x + (k % 2) as f32 * (half + 8.0), r.bottom() - 80.0 + (k / 2) as f32 * 42.0, half, 34.0), what, tr(words), false, accent);
    }
}

fn sounds(ui: &mut Ui, s: &State, body: Rect) {
    let wide = (0.22 * body.w).clamp(230.0, 330.0);
    list(ui, s, Rect::new(body.x, body.y, wide, body.h));
    let r = Rect::new(body.x + wide + 30.0, body.y, body.w - wide - 30.0, body.h);
    let here = at(s);
    let set = &s.live.setlist;
    let Some(sound) = set.sound(here) else {
        pill(ui, Rect::new(r.cx() - 90.0, r.cy() - 24.0, 180.0, 48.0), does(Act::NewSound), tr("+ Sound"), true, ui.t.accent);
        return;
    };
    // Its name, with the way back and the way on at the sides. What comes next stands where one goes to it.
    let head = Rect::new(r.x, r.y, r.w, (0.19 * r.h).clamp(84.0, 150.0));
    let d = (0.55 * head.h).clamp(52.0, 76.0);
    let (back, on) = (set.before(here), set.next(here));
    let accent = ui.t.accent;
    let b = Rect::new(r.x, head.cy() - 0.5 * d, d, d);
    let end = Rect::new(r.right() - d, b.y, d, d);
    let teach = tr("Right-click: teach it a pedal");
    for (b, icon, there, on) in [(b, &LEFT, back.is_some(), false), (end, &RIGHT, on.is_some(), true)] {
        if there { round(ui, b, does(Act::Go(on)), icon, on, accent, teach); } else {
            ui.hit(b, does(Act::Go(on)), teach.to_owned());
            ui.c.fill_circle(b.cx(), b.cy(), 0.5 * d, WHITE.with_alpha(8));
            glyphs::draw(ui, icon, b, 0.46 * d, WHITE.with_alpha(50));
        }
        if s.live.teach == Some(on) { ui.c.stroke_circle(b.cx(), b.cy(), 0.5 * d + 5.0, 2.5, WHITE); }
    }
    if let Some(to) = on {
        let name = set.sound(to).map(|x| x.name.as_str()).unwrap_or_default();
        let name = if to.song == here.song { name.to_owned() } else { set.songs[to.song].title.clone() };
        let f = ui.c.fit_font(font(20.0), &name, 0.2 * r.w);
        let y = head.cy() - 0.5 * ui.c.line_height(f);
        ui.c.text_right(f, r.right() - d - 16.0, y, WHITE.with_alpha(140), &name);
    }
    let name = if s.live.teach.is_some() { tr("Press the pedal") } else { &sound.name };
    let f = ui.c.fit_font(font(0.62 * head.h).bold(), name, 0.5 * r.w);
    line(ui, f, r.x + d + 26.0, head.cy(), 0.56 * r.w, if s.live.teach.is_some() { accent } else { WHITE }, name);
    // The keyboard at the bottom, its zones above it.
    let keys = (0.2 * r.h).clamp(90.0, 150.0);
    let board = Rect::new(r.x, r.bottom() - keys, r.w, keys);
    let bar = 20.0;
    let zones = sound.layers.len().min(7) as f32 * (bar + 5.0);
    keyboard(ui, s, sound, board);
    s.live.board.set(board);
    for (k, l) in sound.layers.iter().enumerate().take(7) {
        let y = board.y - 10.0 - zones + k as f32 * (bar + 5.0);
        let (a, b) = (if l.low < LOWEST { 0.0 } else { span(l.low, board.w).0 }, if l.high > HIGHEST { board.w } else { span(l.high, board.w).1 });
        let z = Rect::new(board.x + a, y, (b - a).max(14.0), bar);
        let c = ink(s, l);
        ui.c.fill_rrect(Rect::new(board.x, y + 0.5 * bar - 1.0, board.w, 2.0), 1.0, WHITE.with_alpha(14));
        ui.c.fill_rrect(z, 6.0, c.with_alpha(if l.silent { 60 } else { 205 }));
        for high in [false, true] {
            let e = Rect::new(if high { z.right() - 12.0 } else { z.x - 4.0 }, y - 2.0, 16.0, bar + 4.0);
            let hot = ui.hit(e, does(Act::Edge(k, high)), tr("Drag it: these are the keys that it answers").to_owned());
            let held = s.live.edge == Some((k, high));
            let x = if high { z.right() - 6.0 } else { z.x + 4.0 };
            ui.c.fill_rrect(Rect::new(x, y + 4.0, 2.5, bar - 8.0), 1.2, WHITE.with_alpha(if hot || held { 255 } else { 130 }));
            let (cut, key) = if high { (l.high < 127, l.high) } else { (l.low > 0, l.low) };
            if (cut || held) && z.w > 70.0 {
                let (f, name) = (font(12.5).bold(), called(key));
                let y = z.cy() - 0.5 * ui.c.line_height(f);
                if high { ui.c.text_right(f, z.right() - 12.0, y, WHITE, &name); } else { ui.c.text(f, z.x + 12.0, y, WHITE, &name); }
            }
        }
    }
    // Between them the instruments.
    let room = Rect::new(r.x, head.bottom() + 6.0, r.w, board.y - 10.0 - zones - 18.0 - head.bottom() - 6.0);
    let n = sound.layers.len() as f32;
    let plus = 84.0;
    let card = ((room.w - plus - 14.0 * n) / n.max(1.0)).clamp(128.0, 232.0);
    let tall = room.h.min(272.0);
    for (k, l) in sound.layers.iter().enumerate() {
        instrument(ui, s, Rect::new(room.x + k as f32 * (card + 14.0), room.y + 0.5 * (room.h - tall), card, tall), k, l);
    }
    let p = Rect::new((room.x + n * (card + 14.0)).min(room.right() - plus), room.y + 0.5 * (room.h - tall), plus, tall);
    let hot = ui.hit(p, does(Act::Add), tr("Add an instrument").to_owned());
    ui.c.stroke_rrect(p, 14.0, 1.5, WHITE.with_alpha(if hot { 120 } else { 46 }));
    glyphs::draw(ui, &tabler::PLUS, p, 30.0, WHITE.with_alpha(if hot { 255 } else { 150 }));
    let text = if s.live.message.is_empty() { "" } else { &s.live.message };
    if !text.is_empty() { ui.c.text_clip(font(13.0), r.x, head.bottom() - 14.0, r.w, WHITE.with_alpha(150), tr(text)); }
}

/// An instrument: its picture and name, how loud it is, and how it answers the hand.
fn instrument(ui: &mut Ui, s: &State, r: Rect, k: usize, l: &Layer) {
    let c = ink(s, l);
    let missing = row(s, l).is_none();
    let quiet = l.silent || missing;
    ui.c.fill_rrect(r, 14.0, Color::rgb(0x1d2027));
    ui.c.fill_rect_gradient(Rect::new(r.x, r.y, r.w, 0.5 * r.h), c.with_alpha(if quiet { 14 } else { 46 }), c.with_alpha(0), 14.0);
    let name = name_of(s, l);
    let side = (0.2 * r.h).clamp(36.0, 54.0);
    tile(ui, Rect::new(r.x + 14.0, r.y + 14.0, side, side), Picture::named(&name).unwrap_or(Picture::Keys), Some(c), !quiet);
    let f = ui.c.fit_font(font(17.0).bold(), &name, r.w - side - 56.0);
    line(ui, f, r.x + side + 24.0, r.y + 14.0 + 0.5 * side, r.w - side - 54.0, WHITE.with_alpha(if quiet { 120 } else { 255 }), &name);
    let x = Rect::new(r.right() - 30.0, r.y + 8.0, 22.0, 22.0);
    if ui.hit(x, does(Act::Leave(k)), tr("Take it out of this sound").to_owned()) { ui.c.fill_circle(x.cx(), x.cy(), 11.0, WHITE.with_alpha(40)); }
    glyphs::draw(ui, &tabler::X, x, 13.0, WHITE.with_alpha(120));
    let low = Rect::new(r.x + 14.0, r.bottom() - 46.0, r.w - 28.0, 32.0);
    if missing { return ui.c.text_center(font(14.0), Rect::new(r.x + 8.0, r.y + side + 20.0, r.w - 16.0, r.h - side - 70.0), WHITE.with_alpha(150), tr("It is not in this project")); }
    let row = row(s, l).unwrap_or_default();
    // How loud: a fader as on a desk.
    let rail = Rect::new(r.right() - 44.0, r.y + side + 30.0, 30.0, low.y - r.y - side - 44.0);
    if rail.h > 40.0 {
        let id = KnobId::ChanVol(row);
        let v = s.knob(id).clamp(0.0, 1.0);
        let hot = ui.hit(rail, Action::Knob(id), tr("Volume").to_owned());
        fader(ui, rail, v, c.with_alpha(if quiet { 90 } else { 255 }), hot);
    }
    // Octaves up and down, and the hand.
    let left = Rect::new(r.x + 14.0, rail.y, rail.x - r.x - 24.0, rail.h);
    if left.h > 74.0 {
        let b = 34.0;
        let o = Rect::new(left.x, left.y + 2.0, left.w.min(132.0), b);
        ui.c.fill_rrect(o, 0.5 * b, WHITE.with_alpha(18));
        for (by, x) in [(-1, o.x), (1, o.right() - b)] { round(ui, Rect::new(x, o.y, b, b), does(Act::Octave(k, by)), if by < 0 { &tabler::MINUS } else { &tabler::PLUS }, false, c, tr("Octave")); }
        let n = l.shift / 12;
        ui.c.text_center(font(16.0).bold(), o, WHITE, &if n > 0 { format!("+{n}") } else { format!("{n}") });
        pill(ui, Rect::new(left.x, o.bottom() + 10.0, o.w, b), does(Act::Touch(k)), tr(l.touch.name()), false, c);
    }
    pill(ui, low, does(Act::Mute(k)), tr("Mute"), l.silent, RED);
}

/// Eighty-eight keys. Those that are pressed have the colour of the instrument that answers them.
fn keyboard(ui: &mut Ui, s: &State, sound: &Sound, r: Rect) {
    ui.c.fill_rrect(r.outset(4.0), 8.0, Color::rgb(0x050608));
    let pressed = |key: u8| -> Vec<Color> { sound.layers.iter().filter(|l| !l.silent && (l.low..=l.high).contains(&key)).filter(|l| {
        row(s, l).is_some_and(|k| s.piano.typed.contains(&(s.project.channels[k].index, i32::from(key) + i32::from(l.shift))))
    }).map(|l| ink(s, l)).collect() };
    for black in [false, true] {
        for key in (LOWEST..=HIGHEST).filter(|k| is_black(*k) == black) {
            let (a, b) = span(key, r.w);
            let k = Rect::new(r.x + a + if black { 0.0 } else { 0.6 }, r.y, b - a - if black { 0.0 } else { 1.2 }, if black { 0.62 * r.h } else { r.h });
            let answered = sound.layers.iter().any(|l| !l.silent && (l.low..=l.high).contains(&key));
            let lit = pressed(key);
            let face = match (lit.last(), black) {
                (Some(c), _) => *c,
                (None, true) => Color::rgb(if answered { 0x1a1c21 } else { 0x101114 }),
                (None, false) => Color::rgb(if answered { 0xe9eaee } else { 0x6c6f78 }),
            };
            ui.c.fill_rrect(k, if black { 2.0 } else { 3.0 }, face);
            // Each instrument that answers has its part of the key.
            for (n, c) in lit.iter().enumerate().rev().skip(1) {
                let high = k.h / lit.len() as f32;
                ui.c.fill_rect(Rect::new(k.x, k.y + n as f32 * high, k.w, high), *c);
            }
            if !black { ui.c.fill_rect(Rect::new(k.x, k.bottom() - 7.0, k.w, 4.0), Color::rgb(0).with_alpha(26)); }
            if !black && key % 12 == 0 && k.w > 13.0 { ui.c.text_center(font(10.5), Rect::new(k.x - 6.0, k.bottom() - 24.0, k.w + 12.0, 14.0), Color::rgb(0x4a4d56), &called(key)); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::midi_in::Msg;

    /// A piano, strings and a bass, each in its colour.
    fn band() -> App {
        let mut app = App::new(None);
        crate::prefs::set_check(&crate::dock::ONE_WINDOW, true);
        app.set_design(os_theme::design::Design::Lemon, false);
        app.plugins = crate::plugins::Plugins::builtins();
        let s = &mut app.state;
        s.project.channels.clear();
        for (name, plugin, c) in [("Grand Piano", "AQ Grand Piano", (0x4a, 0x90, 0xd9)), ("Strings", "AQ Strings", (0xb0, 0x6a, 0xe0)), ("Upright Bass", "AQ Acoustic Bass", (0x4f, 0xb3, 0x7a))] {
            let row = os_session::projects::add_plugin_channel(s.project.get_mut(), plugin);
            let ch = &mut s.project.channels[row];
            (ch.name, ch.color) = (Some(name.into()), Some(os_model::Rgb { r: c.0, g: c.1, b: c.2 }));
        }
        s.screen = (1440.0, 900.0);
        s.selected_channel = 0;
        app
    }

    fn press_at(app: &mut App, what: Act) -> Rect {
        let r = app.hits.iter().rev().find(|h| h.action == does(what)).unwrap_or_else(|| panic!("{what:?} is not on the screen")).rect;
        app.mouse = (r.cx(), r.cy());
        r
    }

    fn draw(app: &mut App, name: &str) {
        let mut canvas = os_ui::Canvas::new(2880, 1800, 2.0).unwrap();
        app.invalidate();
        app.paint(&mut canvas, None);
        if let Ok(dir) = std::env::var("AQUILA_SHOTS") { canvas.pixmap.save_png(std::path::Path::new(&dir).join(format!("{name}.png"))).unwrap(); }
    }

    /// `AQUILA_SHOTS=<dir>` saves the screen.
    #[test]
    fn a_set_is_made_and_played_from_one_screen() {
        let mut app = band();
        crate::live::open(&mut app);
        // Nothing to set up: the first song plays the instrument that was being played.
        let sound = app.state.live.setlist.sound(at(&app.state)).cloned().expect("a sound");
        assert_eq!((sound.name.as_str(), sound.layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>()), ("Verse", vec!["Grand Piano"]));
        let number = |app: &App, k: usize| app.state.project.channels[k].index;
        let (strings, bass) = (number(&app, 1), number(&app, 2));
        act(&mut app, Act::Join(strings));
        act(&mut app, Act::Join(bass));
        act(&mut app, Act::Octave(1, 1));
        act(&mut app, Act::Octave(2, -1));
        draw(&mut app, "concert");
        // The bass gets the left hand: its upper edge is drawn down to the B below the middle C, and the piano begins there.
        let board = app.state.live.board.get();
        for (k, high, key) in [(2, true, 47u8), (0, false, 48)] {
            press_at(&mut app, Act::Edge(k, high));
            assert!(press(&mut app));
            let (a, b) = span(key, board.w);
            assert!(drag(&mut app, board.x + 0.5 * (a + b), 0.0) && release(&mut app));
        }
        let ranges = |app: &App| app.state.live.setlist.sound(at(&app.state)).unwrap().layers.iter().map(|l| (l.low, l.high, l.shift)).collect::<Vec<_>>();
        assert_eq!(ranges(&app), [(48, 127, 0), (0, 127, 12), (0, 47, -12)]);
        // The next sound begins as this one; each is its own from then on.
        act(&mut app, Act::NewSound);
        assert_eq!((at(&app.state), ranges(&app).len()), (At { song: 0, sound: 1 }, 3));
        act(&mut app, Act::Leave(2));
        act(&mut app, Act::Pick(0, 0));
        assert_eq!(ranges(&app).len(), 3);
        act(&mut app, Act::NewSong);
        act(&mut app, Act::Name(1, None));
        for k in ["N", "o", "t", "t", "e"] { assert!(crate::live_sounds::key(&mut app, &Key::Character(k.into()))); }
        assert!(crate::live_sounds::key(&mut app, &Key::Named(NamedKey::Enter)));
        assert_eq!(app.state.live.setlist.songs[1].title, "Notte", "the first letter takes the place of the old name");
        for (k, title) in ["Notte sul Naviglio", "Fuori dal giro"].into_iter().enumerate() { app.state.live.setlist.songs[k].title = title.into(); }
        act(&mut app, Act::NewSong);
        app.state.live.setlist.songs[2].title = "Ultima metro".into();
        act(&mut app, Act::Pick(0, 0));
        app.midi_notes([36u8, 60, 64, 67].map(|key| Msg::On { ch: 0, key, vel: 96 }).to_vec());
        draw(&mut app, "concert-playing");
        app.midi_notes([36u8, 60, 64, 67].map(|key| Msg::Off { ch: 0, key, vel: 64 }).to_vec());
        for (k, name) in ["Intro pioggia", "Coro largo", "Tram 9", "Colpo", "Applausi", "Sirena"].into_iter().enumerate() {
            let pad = &mut app.state.live.soundboard.banks[0][[0, 1, 2, 4, 9, 14][k]];
            (pad.name, pad.file, pad.mode) = (name.into(), Some("x.wav".into()), if k == 1 { TriggerMode::Loop } else { TriggerMode::OneShot });
        }
        app.state.live.lit = 1 << 1;
        app.state.selected_mixer = 1;
        for hz in [630, 2500] { crate::live_feedback::act(&mut app, crate::live_feedback::FeedbackAct::Cut(hz)); }
        for (page, name) in [(1, "concert-pads"), (2, "concert-microphones"), (3, "concert-feedback"), (5, "concert-phone"), (4, "concert-words")] {
            if page == 4 { app.state.live.setlist.songs[0].lyrics = ["La prima riga", "La seconda, che si canta adesso", "Quella dopo", "E quella dopo ancora"].map(String::from).to_vec(); app.state.live.lyric_line = 1; }
            crate::live::act(&mut app, LAct::Page(page));
            draw(&mut app, name);
        }
    }

    #[test]
    fn songs_and_sounds_change_places_and_go_and_the_set_is_never_empty() {
        let mut app = band();
        crate::live::open(&mut app);
        act(&mut app, Act::NewSound);
        act(&mut app, Act::NewSound);
        let names = |app: &App| app.state.live.setlist.songs[0].sounds.iter().map(|s| s.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&app), ["Verse", "Chorus", "Bridge"]);
        act(&mut app, Act::Move(0, Some(2), false));
        assert_eq!((names(&app), at(&app.state).sound), (vec!["Verse".into(), "Bridge".into(), "Chorus".into()], 1), "the one that plays is still the one that plays");
        act(&mut app, Act::Called(0, 1, 4));
        act(&mut app, Act::Copy(0, 1));
        assert_eq!(names(&app), ["Verse", "Solo", "Solo", "Chorus"]);
        for _ in 0..4 { act(&mut app, Act::Remove(0, Some(0))); }
        assert!(app.state.live.setlist.songs[0].sounds.is_empty());
        draw(&mut app, "concert-no-sound");
        act(&mut app, Act::Remove(0, None));
        assert_eq!((app.state.live.setlist.songs.len(), names(&app)), (1, vec!["Verse".to_owned()]));
    }

    /// The finger on the picture is a frequency, and a fader moves from where it was taken.
    #[test]
    fn a_finger_finds_the_whistle_and_moves_a_microphone() {
        let mut app = band();
        crate::live::open(&mut app);
        app.state.selected_mixer = 1;
        crate::live::act(&mut app, LAct::Page(3));
        draw(&mut app, "concert-feedback-empty");
        let r = press_at(&mut app, Act::Whistle);
        assert!(press(&mut app));
        assert_eq!(app.state.live.notch_hz, 894, "the middle, as the ear hears it");
        assert!(drag(&mut app, r.x - 40.0, r.y) && app.state.live.notch_hz == 80 && drag(&mut app, r.right() + 40.0, r.y) && app.state.live.notch_hz == 10_000 && release(&mut app));
        for hz in [80u16, 440, 1000, 10_000] { assert_eq!(hertz(part(f32::from(hz))), hz); }
        crate::live::act(&mut app, LAct::Page(2));
        draw(&mut app, "concert-microphones-empty");
        let r = press_at(&mut app, Act::Fader(1));
        let was = mixer::volume(&app.state, 1);
        assert!(press(&mut app));
        assert!(drag(&mut app, r.cx(), r.cy()) && mixer::volume(&app.state, 1) == was, "a touch moves nothing");
        assert!(drag(&mut app, r.cx(), r.cy() + 0.25 * (r.h - 18.0)) && (mixer::volume(&app.state, 1) - (was - 0.25)).abs() < 0.01 && release(&mut app));
        assert!(!drag(&mut app, 0.0, 0.0));
    }

    #[test]
    fn every_key_has_its_place_and_either_end_takes_what_is_left() {
        for width in [700.0, 1100.0] {
            for key in LOWEST + 1..HIGHEST { let (a, b) = span(key, width); assert!(a < b && key_at(0.5 * (a + b), width, false) == key, "{key}"); }
            assert_eq!((key_at(-5.0, width, false), key_at(-5.0, width, true), key_at(width + 9.0, width, true), key_at(width + 9.0, width, false)), (0, LOWEST, 127, HIGHEST));
            assert!((span(HIGHEST, width).1 - width).abs() < 0.01);
        }
    }
}
