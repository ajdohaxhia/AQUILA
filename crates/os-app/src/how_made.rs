// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! How is it made? One likes a song, and would like to know why it carries one away. It is listened to (`os_dj::made`): its parts,
//! how full each bar is, and when the deep, the beat, the middle and the high come in. That can be looked at and heard from any
//! place, and then used: the loop of the open song takes its shape (`crate::energy`), or its plan lies empty in the Playlist, one
//! pattern for each thing that comes back, to be filled with music of one's own. Nothing of the song itself goes into it.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc::{self, Receiver, TryRecvError}};
use std::time::{Duration, Instant};

use os_dj::made::{self, LAYERS, Made, Name};
use os_engine::Sample;
use os_model::{Clip, ClipSource, TimeMarker};
use os_ui::{Color, Font, Rect};

use crate::{
    app::{Action, App, State, Ui},
    aside::aside,
    dialog::{Answer, Body, DHit, Modal, Reply},
    history::{self, Snap},
    patterns, playlist,
    prefs::language::Language,
    start_studio::Look,
    views::dialog,
};

/// What it is called in the menus.
pub(crate) const LABEL: &str = "How is it made?…";
/// Columns of the picture for each bar.
const FINE: usize = 12;

/// What was found out about a song.
struct Known {
    made: Made,
    bpm: f64,
    /// The root of its key, and whether that is a minor one.
    key: Option<(u8, bool)>,
    /// Where its first bar begins, and how long a bar is, in seconds.
    from: f64,
    bar: f64,
    sample: Arc<Sample>,
    picture: Vec<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hit {
    /// A press in the picture: it is heard from there.
    Field,
    Part(usize),
    Play,
    /// The loop of the open song takes its shape.
    Shape,
    /// Its plan lies in the Playlist, to be filled.
    Plan,
    Other,
}

pub(crate) struct Form {
    name: String,
    coming: Option<Receiver<Result<Known, String>>>,
    known: Option<Known>,
    playing: bool,
    /// The one of the two places beside the song in which it is heard: a jump goes over into the other.
    place: usize,
    rate: u32,
    status: String,
    field: Cell<Rect>,
}

fn tr(text: &str) -> &str { Language::current().text(text) }
fn act(hit: Hit) -> Action { Action::Dlg(DHit::HowMade(hit)) }
const WHITE: Color = Color::rgb(0xffffff);

thread_local!(static CLOSED: Cell<Option<Instant>> = const { Cell::new(None) });

fn word(name: Name) -> &'static str {
    match name { Name::Intro => "Intro", Name::Verse => "Verse", Name::Build => "Build", Name::Chorus => "Chorus", Name::Break => "Break", Name::Outro => "Outro" }
}

/// Opens the window, and asks for a song.
pub(crate) fn open(app: &mut App) {
    if app.modal_open() { return; }
    app.state.playlist.popup = None;
    app.act(Action::Stop);
    app.show_form(Body::HowMade(Box::new(Form::new(String::new(), None))));
    choose(app);
}

/// Chooses a song from the disk; then it is listened to.
fn choose(app: &mut App) {
    use crate::filedlg::{FileDlg, Mode};
    app.file_dialog(FileDlg::new(Mode::Open, "Choose a song", "songs", crate::dialog::Then::HowMade).filter("Songs", &crate::dj::shelf::KINDS));
}

pub(crate) fn song(app: &mut App, path: PathBuf) {
    if form(app).is_none() { if app.modal_open() { return; } app.show_form(Body::HowMade(Box::new(Form::new(String::new(), None)))); }
    app.act(Action::Stop);
    let (send, coming) = mpsc::channel();
    let name = path.file_stem().map(|n| n.to_string_lossy().replace('_', " ")).unwrap_or_default();
    std::thread::spawn(move || {
        let done = std::panic::catch_unwind(|| listen(&path)).unwrap_or_else(|_| Err("This song could not be read.".into()));
        let _ = send.send(done);
        os_clap::wake();
    });
    aside().forget();
    aside().sweep();
    if let Some(f) = form(app) { *f = Form::new(name, Some(coming)); }
    app.invalidate();
}

fn listen(path: &Path) -> Result<Known, String> {
    let track = crate::dj::shelf::read(path)?;
    let (_, song) = crate::dj::shelf::listen(&track);
    if song.bpm <= 0.0 { return Err("There is no beat to count by in this song.".into()); }
    let bar = 240.0 / song.bpm;
    let (left, right) = (&track.audio[0], &track.audio[1]);
    let hz = f64::from(track.rate);
    // The bar that the music begins in, however softly.
    let first = song.first;
    let most = left.iter().zip(right.iter()).fold(0.0f32, |m, (l, r)| m.max(l.abs()).max(r.abs()));
    let sounds = left.iter().zip(right.iter()).position(|(l, r)| l.abs().max(r.abs()) > 0.006 * most).unwrap_or(0) as f64 / hz;
    let start = first + ((sounds - first + 0.05) / bar).floor() * bar;
    let made = made::listen(left, right, track.rate, start, bar);
    if made.parts.is_empty() { return Err("This song is too short.".into()); }
    let bars = made.line.len();
    let picture: Vec<f32> = (0..bars * FINE).map(|k| {
        let at = |k: usize| (((start + k as f64 * bar / FINE as f64) * hz).max(0.0) as usize).min(left.len());
        let w = &left[at(k)..at(k + 1)];
        (w.iter().map(|x| x * x).sum::<f32>() / w.len().max(1) as f32).sqrt()
    }).collect();
    let most = picture.iter().fold(1e-6f32, |m, x| m.max(*x));
    let picture = picture.into_iter().map(|v| (v / most).powf(0.8)).collect();
    Ok(Known { made, bpm: song.bpm, key: song.key, from: start, bar, sample: Arc::new(Sample { rate: track.rate, left: left.to_vec(), right: right.to_vec() }), picture })
}

fn form(app: &mut App) -> Option<&mut Form> {
    match &mut app.state.dialogs.last_mut()?.body { Body::HowMade(form) => Some(form), _ => None }
}

/// Whether the window is open: the sound device stays open for it.
pub(crate) fn is_open(s: &State) -> bool { s.dialogs.iter().any(|d| matches!(d.body, Body::HowMade(_))) }

pub(crate) fn tick(app: &mut App) {
    if !is_open(&app.state) {
        if let Some(closed) = CLOSED.get() {
            if closed.elapsed() > Duration::from_millis(700) { aside().forget(); }
            if aside().sweep() { CLOSED.set(None); }
        }
        return;
    }
    let Some(f) = form(app) else { return };
    let mut news = f.playing;
    if let Some(coming) = &f.coming {
        match coming.try_recv() {
            Ok(Ok(known)) => {
                for k in 0..2 { aside().put(k, known.sample.clone()); }
                (f.known, f.coming, news) = (Some(known), None, true);
            }
            Ok(Err(why)) => (f.status, f.coming, news) = (why, None, true),
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => (f.coming, news) = (None, true),
        }
    }
    if news { app.invalidate(); }
}

pub(crate) fn closed(app: &mut App, form: &Form) {
    aside().hear(None, form.rate);
    CLOSED.set(Some(Instant::now()));
    app.invalidate();
}

impl Form {
    fn new(name: String, coming: Option<Receiver<Result<Known, String>>>) -> Self {
        Self { name, coming, known: None, playing: false, place: 0, rate: crate::transport::Transport::device_rate().unwrap_or(44_100), status: String::new(), field: Cell::default() }
    }

    /// It is heard from so many bars on.
    fn from(&mut self, bars: f64) {
        let Some(k) = &self.known else { return };
        let long = k.sample.frames() as f64 / f64::from(k.sample.rate.max(1));
        let at = ((k.from + bars * k.bar) / long.max(1e-9)).clamp(0.0, 0.999);
        if self.playing { self.place = 1 - self.place; }
        aside().hear_from(self.place, self.rate, at);
        self.playing = true;
    }

    /// Where it is, in bars.
    fn at(&self) -> f64 {
        let Some(k) = &self.known else { return 0.0 };
        (aside().place_fine() * k.sample.frames() as f64 / f64::from(k.sample.rate.max(1)) - k.from) / k.bar
    }
}

pub(crate) fn command(app: &mut App, hit: Hit, x: f32) {
    let Some(f) = form(app) else { return };
    match hit {
        Hit::Field => {
            let (r, bars) = (f.field.get(), f.known.as_ref().map_or(0, |k| k.made.line.len()));
            if r.w > 0.0 { f.from(f64::from((x - r.x) / r.w).clamp(0.0, 1.0) * bars as f64); }
        }
        Hit::Part(n) => if let Some(at) = f.known.as_ref().and_then(|k| k.made.parts.get(n)).map(|p| p.at) { f.from(at as f64); },
        Hit::Play => if f.playing { aside().hear(None, f.rate); f.playing = false; } else { let at = f.at().max(0.0); let bars = f.known.as_ref().map_or(0, |k| k.made.line.len()) as f64; f.from(if at < bars { at } else { 0.0 }); },
        Hit::Shape => {
            let Some(line) = f.known.as_ref().map(|k| k.made.line.clone()) else { return };
            app.answer(Reply::Button(Answer::Ok));
            crate::energy::open_like(app, &line);
        }
        Hit::Plan => if let Err(why) = plan(app) { if let Some(f) = form(app) { f.status = why; } },
        Hit::Other => { aside().hear(None, f.rate); f.playing = false; choose(app); }
    }
    app.invalidate();
}

pub(crate) fn key(app: &mut App, key: &winit::keyboard::Key) {
    use winit::keyboard::{Key, NamedKey};
    match key {
        Key::Named(NamedKey::Escape) => app.answer(Reply::Button(Answer::Cancel)),
        Key::Named(NamedKey::Space) => command(app, Hit::Play, 0.0),
        Key::Named(NamedKey::Enter) => { let hit = if form(app).is_some_and(|f| f.known.is_some()) { Hit::Plan } else { Hit::Other }; command(app, hit, 0.0); }
        Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowRight) => {
            let Some(f) = form(app) else { return };
            let at = f.at() + 0.05;
            let Some(k) = &f.known else { return };
            let now = k.made.parts.iter().rposition(|p| (p.at as f64) <= at).unwrap_or(0);
            let to = if matches!(key, Key::Named(NamedKey::ArrowRight)) { (now + 1).min(k.made.parts.len() - 1) } else { now.saturating_sub(1) };
            command(app, Hit::Part(to), 0.0);
        }
        _ => {}
    }
}

/// What one writes oneself where the song has something deep, a beat or something in the middle.
const ROLES: [(usize, &str, u32); 3] = [(1, "Drums", 0xe2574c), (0, "Bass", 0x58b368), (2, "Chords", 0x4a90d9)];

/// The plan of the song lies in the Playlist: the names of its parts over the bars, and below them empty clips of four bars where
/// drums, bass and chords play. What comes back is the same pattern, so it is written once. An empty song takes its speed too.
fn plan(app: &mut App) -> Result<(), String> {
    let Some(f) = form(app) else { return Ok(()) };
    let Some((made, bpm, key)) = f.known.as_ref().map(|k| (k.made.clone(), k.bpm, k.key)) else { return Ok(()) };
    let s = &mut app.state;
    let empty = playlist::clips(s).is_empty();
    let first = playlist::clips(s).iter().map(|c| c.track + 1).max().unwrap_or(0);
    if first + ROLES.len() as u16 > playlist::TRACKS { return Err("There are no Playlist tracks left for the instruments of this pattern.".into()); }
    let previous = s.history.begin_sequence();
    if empty { crate::loop_fit::follow(s, Some((bpm * 10.0).round() / 10.0), key.map(|(root, minor)| crate::loop_key::Key { root, minor: Some(minor) })); }
    playlist::snapshot_as(s, "Lay the plan of a song");
    history::amend_step(s, vec![Snap::Patterns { patterns: s.project.patterns.clone(), current: s.pattern }]);
    let bar = s.project.bar_ticks();
    for (row, (layer, role, ink)) in (first..).zip(ROLES) {
        let color = Some(os_model::Rgb { r: (ink >> 16) as u8, g: (ink >> 8) as u8, b: ink as u8 });
        if let Some(t) = playlist::arr_mut(s).tracks.get_mut(usize::from(row)) { (t.name, t.color) = (Some(tr(role).to_owned()), color); }
        let mut made_of: Vec<(usize, u16)> = Vec::new();
        for p in &made.parts {
            let there = made.layers[layer][p.at..p.at + p.long].iter().sum::<f32>() / p.long as f32;
            if there < 0.42 { continue; }
            let number = match made_of.iter().find(|m| m.0 == p.like) {
                Some(m) => m.1,
                None => {
                    let number = patterns::first_empty(s);
                    let q = patterns::pat_mut(s, number);
                    (q.name, q.color, q.length) = (Some(format!("{} · {}", tr(role), tr(word(p.name)))), color, Some(4 * bar));
                    made_of.push((p.like, number));
                    number
                }
            };
            for k in (0..p.long).step_by(4) {
                let long = (p.long - k).min(4) as u32 * bar;
                let mut clip = Clip::new((p.at + k) as u32 * bar, long, row, ClipSource::Pattern(number));
                // A part that ends within four bars plays only the first of them.
                if long < 4 * bar { clip.window = Some((0.0, f64::from(long))); }
                playlist::arr_mut(s).clips.push(clip);
            }
        }
    }
    playlist::arr_mut(s).clips.sort_by_key(|c| c.position);
    playlist::clip_ids(s);
    playlist::arr_mut(s).markers.retain(|m| m.kind != TimeMarker::PLAIN);
    for p in &made.parts { playlist::add_marker(s, TimeMarker::new(p.at as u32 * bar, tr(word(p.name)))); }
    s.piano.dirty = true;
    history::end_sequence(s, previous, "Lay the plan of a song");
    app.sync_live();
    app.answer(Reply::Button(Answer::Ok));
    app.say(tr("The plan lies in your Playlist. What comes back is one pattern: you write it once.").to_owned());
    Ok(())
}

pub(crate) fn paint(ui: &mut Ui, state: &State, modal: &Modal, f: &Form) {
    let w = (state.screen.0 - 24.0).clamp(600.0, 980.0);
    let r = dialog::place(state, modal, w, if f.known.is_some() { 372.0 } else { 190.0 });
    dialog::frame(ui, r, "How is it made?");
    let (x, right) = (r.x + 16.0, r.right() - 16.0);
    let Some(k) = &f.known else {
        let words = match (&f.coming, f.status.is_empty()) { (Some(_), _) => "Listening to the song…", (_, true) => "Choose a song that you like. AQUILA listens to it and shows its parts.", _ => &f.status };
        let top = if f.name.is_empty() { r.y + 62.0 } else { r.y + 78.0 };
        if !f.name.is_empty() { ui.c.text_center(Font::new(15).bold(), Rect::new(x, r.y + 52.0, right - x, 22.0), ui.t.text, &f.name); }
        ui.c.text_center(Font::new(14), Rect::new(x, top, right - x, 22.0), ui.t.text_dim, tr(words));
        if f.coming.is_none() {
            let go = Rect::new(r.cx() - 100.0, r.bottom() - 56.0, 200.0, 30.0);
            let down = ui.down(go, &act(Hit::Other));
            let hover = ui.hit(go, act(Hit::Other), "");
            dialog::button(ui, go, "Choose a song…", true, hover, down, false);
        }
        return;
    };
    let bars = k.made.line.len() as f32;
    // What it is called, how fast it is, in which key and how long.
    let long = k.sample.frames() as f64 / f64::from(k.sample.rate.max(1));
    let mut facts = vec![format!("{} BPM", (k.bpm * 10.0).round() / 10.0)];
    facts.extend(k.key.map(|(root, minor)| format!("{} {}", ["C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B"][usize::from(root % 12)], if minor { "min" } else { "maj" })));
    facts.push(format!("{}:{:02}", long as u32 / 60, long as u32 % 60));
    let facts = facts.join(" · ");
    let wide = ui.c.text_width(Font::new(13), &facts);
    ui.c.text_clip(Font::new(16).bold(), x, r.y + 42.0, right - x - wide - 24.0, ui.t.text, &f.name);
    ui.c.text(Font::new(13), right - wide, r.y + 45.0, ui.t.text_dim, &facts);
    let field = Rect::new(x + 66.0, r.y + 72.0, right - x - 66.0, 148.0);
    f.field.set(field);
    let of_bar = |b: f32| field.x + field.w * b / bars;
    ui.c.fill_rect_gradient(field, Color::rgb(0x14171d), Color::rgb(0x0a0c10), 6.0);
    ui.hit(field, act(Hit::Field), "");
    // Its parts, those that are alike in one colour.
    for (n, p) in k.made.parts.iter().enumerate() {
        let (a, b) = (of_bar(p.at as f32), of_bar((p.at + p.long) as f32));
        let ink = Look::tint(p.like);
        ui.c.fill_rect(Rect::new(a, field.y + 22.0, b - a, field.h - 22.0), ink.with_alpha(20));
        let head = Rect::new(a + 1.0, field.y + 2.0, b - a - 2.0, 19.0);
        let over = ui.hit(head, act(Hit::Part(n)), "");
        ui.c.fill_rrect(head, 4.0, if over { ink.mix(WHITE, 0.18) } else { ink.with_alpha(215) });
        ui.c.text_clip(Font::new(12).bold(), head.x + 6.0, head.y + 2.5, head.w - 8.0, Color::rgb(0x0b0d11), tr(word(p.name)));
    }
    // How loud it is, and over that how full.
    let (top, low) = (field.y + 28.0, field.bottom() - 6.0);
    let middle = 0.5 * (top + low);
    let step = field.w / k.picture.len() as f32;
    for (n, v) in k.picture.iter().enumerate() {
        let h = (0.5 * (low - top) * v).max(0.6);
        ui.c.fill_rect(Rect::new(field.x + n as f32 * step, middle - h, (step - 0.4).max(0.6), 2.0 * h), WHITE.with_alpha(58));
    }
    let pts: Vec<(f32, f32)> = std::iter::once((field.x, k.made.line[0])).chain(k.made.line.iter().enumerate().map(|(b, v)| (of_bar(b as f32 + 0.5), *v))).chain(std::iter::once((field.right(), k.made.line[k.made.line.len() - 1])))
        .map(|(x, v)| (x, low - (low - top) * v)).collect();
    let hot = |x: f32| crate::energy::heat(k.made.line[(((x - field.x) / field.w * bars) as usize).min(k.made.line.len() - 1)]);
    ui.c.polyline_columns(&pts, 6.0, &mut |x| hot(x).with_alpha(60));
    ui.c.polyline_columns(&pts, 2.4, &mut |x| hot(x));
    // What sounds in it, bar by bar.
    for (n, (layer, name)) in [(3, "Highs"), (2, "Mids"), (1, "Rhythm"), (0, "Lows")].into_iter().enumerate() {
        debug_assert!(layer < LAYERS);
        let y = field.bottom() + 8.0 + 17.0 * n as f32;
        ui.c.text_clip(Font::new(12), x, y - 1.0, 62.0, ui.t.text_dim, tr(name));
        for (b, v) in k.made.layers[layer].iter().enumerate() {
            let (a, c) = (of_bar(b as f32), of_bar(b as f32 + 1.0));
            ui.c.fill_rect(Rect::new(a + 0.4, y, (c - a - 0.8).max(0.8), 13.0), if *v > 0.12 { Color::rgb(0x6db7ff).with_alpha((28.0 + 200.0 * v * v) as u8) } else { WHITE.with_alpha(8) });
        }
    }
    if f.playing || aside().heard().is_some() {
        let at = of_bar(f.at() as f32).clamp(field.x, field.right());
        ui.c.line(at, field.y + 22.0, at, field.bottom() + 74.0, 1.6, WHITE.with_alpha(235));
    }
    let y = r.bottom() - 52.0;
    let ball = Rect::new(x, y, 36.0, 36.0);
    let over = ui.hit(ball, act(Hit::Play), tr("Play or stop (Space)"));
    ui.c.fill_rrect(ball, 18.0, if f.playing { ui.t.accent } else { WHITE.with_alpha(if over { 52 } else { 28 }) });
    let (cx, cy) = (ball.cx(), ball.cy());
    if f.playing { ui.c.fill_rrect(Rect::new(cx - 6.0, cy - 6.0, 12.0, 12.0), 2.0, WHITE); } else { ui.c.fill_polygon(&[(cx - 4.5, cy - 7.5), (cx - 4.5, cy + 7.5), (cx + 8.0, cy)], WHITE); }
    let pill = |ui: &mut Ui, at: f32, words: &str, hit: Hit| {
        let w = ui.c.text_width(Font::new(13), words) + 30.0;
        let b = Rect::new(at - w, y + 5.0, w, 26.0);
        let over = ui.hit(b, act(hit), "");
        ui.c.fill_rrect(b, 13.0, WHITE.with_alpha(if over { 44 } else { 20 }));
        ui.c.text_center(Font::new(13), b, ui.t.text, words);
        b.x - 8.0
    };
    let go = Rect::new(right - 210.0, y + 4.0, 210.0, 28.0);
    let down = ui.down(go, &act(Hit::Plan));
    let hover = ui.hit(go, act(Hit::Plan), "");
    dialog::button(ui, go, "Lay its plan in the Playlist", true, hover, down, false);
    let mut end = go.x - 12.0;
    if crate::energy::has_loop(state) { end = pill(ui, end, tr("Give my loop this shape"), Hit::Shape); }
    end = pill(ui, end, tr("Another song…"), Hit::Other);
    if !f.status.is_empty() { ui.c.text_clip(Font::new(12), ball.right() + 12.0, y + 11.0, end - ball.right() - 20.0, ui.t.text_dim, tr(&f.status)); }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A song of parts at 120 beats a minute: how many bars, and how loud its chords, its bass, its drums and its tune are.
    fn write(file: &Path, parts: &[(usize, [f32; 4])]) {
        let (rate, beat, tau) = (44_100.0f64, 0.5f64, std::f64::consts::TAU);
        let chords = [[57, 60, 64], [53, 57, 60], [48, 55, 64], [55, 59, 62]];
        let hz = |k: i32| 440.0 * 2f64.powf(f64::from(k - 69) / 12.0);
        let (mut out, mut noise): (Vec<f32>, u32) = (Vec::new(), 7);
        for (n, mix) in parts.iter().flat_map(|(bars, mix)| (0..*bars).map(move |_| mix)).enumerate() {
            let chord = chords[n % 4];
            let [pad, bass, drums, tune] = mix.map(f64::from);
            for i in 0..(4.0 * beat * rate) as usize {
                let t = i as f64 / rate;
                let b = t % beat;
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let hiss = f64::from(noise >> 16) / 32_768.0 - 1.0;
                let v = pad * 0.07 * chord.iter().map(|k| (tau * hz(*k) * t).sin()).sum::<f64>() + bass * 0.2 * (tau * hz(chord[0] - 24) * t).sin()
                    + drums * (0.5 * (-b * 18.0).exp() * (tau * 50.0 * b).sin() + 0.14 * (-(t % 0.25) * 60.0).exp() * hiss) + tune * 0.08 * (tau * hz(chord[(t / beat) as usize % 3] + 12) * t).sin().signum();
                out.push(v as f32);
            }
        }
        std::fs::write(file, crate::export::pcm16_stereo(&Sample { rate: 44_100, left: out.clone(), right: out }).unwrap()).unwrap();
    }

    fn studio() -> App {
        let mut app = App::new(None);
        crate::prefs::set_check(&crate::dock::ONE_WINDOW, true);
        app.set_design(os_theme::design::Design::Lemon, false);
        app.start_no_tracks();
        app.state.screen = (1440.0, 900.0);
        app
    }

    fn wait(app: &mut App) {
        let begun = Instant::now();
        while form(app).is_some_and(|f| f.coming.is_some()) { tick(app); assert!(begun.elapsed().as_secs() < 90, "it is still being listened to"); std::thread::sleep(Duration::from_millis(3)); }
    }

    fn look_at(app: &mut App, name: &str) {
        let mut canvas = os_ui::Canvas::new(2880, 1800, 2.0).unwrap();
        app.invalidate();
        app.paint(&mut canvas, None);
        if let Some(dir) = std::env::var_os("AQUILA_SHOTS") { canvas.pixmap.save_png(Path::new(&dir).join(name)).unwrap(); }
    }

    #[test]
    fn a_song_shows_its_parts_and_its_plan_can_be_filled() {
        let _alone = crate::aside::alone();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("A song I like.wav");
        let (quiet, verse, chorus) = ([1.0, 0.0, 0.0, 0.0], [0.7, 0.8, 0.8, 0.0], [1.0, 1.0, 1.0, 1.0]);
        write(&file, &[(8, quiet), (16, verse), (8, chorus), (16, verse), (16, chorus)]);
        let mut app = studio();
        song(&mut app, file);
        assert!(is_open(&app.state));
        wait(&mut app);
        let f = form(&mut app).unwrap();
        let k = f.known.as_ref().unwrap_or_else(|| panic!("{}", f.status));
        assert!((k.bpm - 120.0).abs() < 0.1 && k.from.abs() < 0.06, "{} {}", k.bpm, k.from);
        assert_eq!(k.made.parts.iter().map(|p| (p.at, p.long, p.name)).collect::<Vec<_>>(), [(0, 8, Name::Intro), (8, 16, Name::Verse), (24, 8, Name::Chorus), (32, 16, Name::Verse), (48, 16, Name::Chorus)]);
        // A part that is pressed is heard from its beginning, and so is another one after it.
        let mut out = crate::device::Loudspeakers::new();
        for (part, bar) in [(2usize, 24.0f64), (1, 8.0)] {
            command(&mut app, Hit::Part(part), 0.0);
            for _ in 0..20 { out.play(480); }
            let at = form(&mut app).unwrap().at();
            assert!((at - bar - 0.1).abs() < 0.06, "{at} bars for {bar}");
        }
        look_at(&mut app, "how-made.png");
        // Its plan: three tracks, a pattern for each thing that comes back, and the names of the parts.
        command(&mut app, Hit::Plan, 0.0);
        assert!(!is_open(&app.state), "{}", form(&mut app).map(|f| f.status.clone()).unwrap_or_default());
        let s = &app.state;
        let arr = s.project.arrangement().unwrap();
        assert!((s.tempo - 120.0).abs() < 0.11, "{}", s.tempo);
        let bar = s.project.bar_ticks();
        assert_eq!(arr.markers.iter().map(|m| (m.position / bar, m.name.clone())).collect::<Vec<_>>(), [(0, "Intro".to_owned()), (8, "Verse".into()), (24, "Chorus".into()), (32, "Verse".into()), (48, "Chorus".into())]);
        let of = |name: &str| { let row = arr.tracks.iter().position(|t| t.name.as_deref() == Some(name)).unwrap() as u16; arr.clips.iter().filter(|c| c.track == row).collect::<Vec<_>>() };
        let (drums, chords) = (of("Drums"), of("Chords"));
        assert_eq!((drums.len(), drums[0].position, chords.len(), chords[0].position), (14, 8 * bar, 16, 0), "the drums come in with the verse, the chords are there from the beginning");
        assert!(drums[0].source == drums[6].source && drums[0].source != drums[4].source, "both verses are one pattern, the chorus another one");
        let ClipSource::Pattern(n) = drums[4].source else { panic!("a pattern") };
        assert_eq!(s.project.pattern(n).and_then(|p| p.name.as_deref()), Some("Drums · Chorus"));
        assert!(history::undo(&mut app.state).is_some() && playlist::clips(&app.state).is_empty(), "one step takes it away");
    }

    #[test]
    fn a_loop_takes_the_shape_of_another_song() {
        let _alone = crate::aside::alone();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Shape.wav");
        write(&file, &[(8, [1.0, 0.0, 0.0, 0.0]), (16, [1.0, 1.0, 1.0, 1.0])]);
        let mut app = studio();
        let s = &mut app.state;
        let bar = s.project.bar_ticks();
        for k in 0..2u16 {
            let p = patterns::pat_mut(s, k + 1);
            (p.name, p.length) = (Some(["Beat", "Bass"][usize::from(k)].into()), Some(4 * bar));
            p.notes = (0..8).map(|n| os_model::Note { position: n * bar / 2, ..os_model::Note::step(0, 0) }).collect();
            playlist::arr_mut(s).clips.push(Clip::new(0, 4 * bar, k, ClipSource::Pattern(k + 1)));
        }
        playlist::clip_ids(s);
        song(&mut app, file);
        wait(&mut app);
        command(&mut app, Hit::Shape, 0.0);
        assert!(matches!(app.state.dialogs.last().map(|d| &d.body), Some(Body::Energy(_))));
        // What cannot be listened to says why.
        app.answer(Reply::Button(Answer::Cancel));
        song(&mut app, dir.path().join("nothing.wav"));
        wait(&mut app);
        assert!(form(&mut app).is_some_and(|f| f.known.is_none() && !f.status.is_empty()));
    }

    /// A real song, to look at: `AQUILA_SONG=<file> AQUILA_SHOTS=<dir>`.
    #[test]
    #[ignore]
    fn a_real_song_for_the_eye() {
        let Some(file) = std::env::var_os("AQUILA_SONG").map(PathBuf::from) else { return };
        let mut app = studio();
        song(&mut app, file);
        wait(&mut app);
        let parts = form(&mut app).unwrap().known.as_ref().map_or(0, |k| k.made.parts.len());
        command(&mut app, Hit::Part(parts / 2), 0.0);
        let mut out = crate::device::Loudspeakers::new();
        for _ in 0..180 { out.play(480); }
        look_at(&mut app, "how-made-real.png");
        command(&mut app, Hit::Plan, 0.0);
        look_at(&mut app, "how-made-plan.png");
    }
}
