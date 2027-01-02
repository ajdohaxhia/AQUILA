// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! What now? One has something that is good, and does not know how to go on. The song is looked at (`ideas`), and three things
//! that it could do next lie on the table, each to be heard before one decides: with it and without it, the same bars and equally
//! loud (`crate::out_of_sight`, `crate::aside`). One that is kept is one step to undo, and the next three are made of the new song.

mod ideas;

use std::sync::Arc;
use std::time::{Duration, Instant};

use os_engine::Sample;
use os_model::Project;
use os_ui::{Color, Font, Rect};

use crate::{
    app::{Action, App, State, Ui},
    aside::aside,
    dialog::{Answer, Body, DHit, Modal, Reply},
    out_of_sight::{self, Heard, Work},
    prefs::language::Language,
    start_studio::Look,
    views::dialog,
};
use ideas::{Idea, Song, Way};

/// What it is called in the menus.
pub(crate) const LABEL: &str = "What now?";
/// So many lie on the table at once.
const TABLE: usize = 3;
/// The bars that are heard last so many seconds at most.
const LONGEST: f64 = 13.0;
/// How long the pointer rests on an idea before it is heard.
const REST: Duration = Duration::from_millis(110);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hit {
    Idea(usize),
    Play,
    /// Hear the song with the idea, or as it is.
    With(bool),
    Keep,
    /// Three others.
    Others,
}

/// An idea on the table: what it looks like, and the same bars with it and without it.
struct Card { idea: Idea, look: Option<Look>, span: (u64, u64), heard: [Heard; 2] }

pub(crate) struct Form {
    /// The song as it is, with what its plug-ins are set to, and its speed.
    base: Project,
    tempo: f64,
    now: Look,
    cards: Vec<Card>,
    /// The first idea on the table, and the one that is chosen.
    first: usize,
    chosen: usize,
    with: bool,
    over: Option<(usize, Instant)>,
    /// What was played without an idea, by its bars, and how loud each of these bars are to be.
    plain: Vec<((u64, u64), Arc<Sample>)>,
    loud: Vec<((u64, u64), Option<f64>)>,
    work: Option<(usize, bool, Work)>,
    rate: u32,
    playing: bool,
    status: String,
}

fn tr(text: &str) -> &str { Language::current().text(text) }
fn act(hit: Hit) -> Action { Action::Dlg(DHit::WhatNow(hit)) }
const WHITE: Color = Color::rgb(0xffffff);

thread_local!(static CLOSED: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) });

pub(crate) fn open(app: &mut App) {
    if app.modal_open() { return; }
    app.state.playlist.popup = None;
    app.act(Action::Stop);
    match look(app, String::new()) {
        Ok(form) => app.show_form(Body::WhatNow(Box::new(form))),
        Err(why) => app.say(tr(&why).to_owned()),
    }
    app.invalidate();
}

/// Looks at the song and lays out what it could do next.
fn look(app: &mut App, status: String) -> Result<Form, String> {
    const WAIT: &str = "Wait until the song is open and nothing is recorded.";
    if app.loading() || app.state.rec.recording() || app.audio_rec.is_some() || app.state.collaborating { return Err(WAIT.into()); }
    let base = crate::project_merge::whole(app)?;
    let tempo = app.state.tempo;
    let most = crate::mix_lens::passage(&base, LONGEST).unwrap_or((0, 4 * u64::from(base.bar_ticks())));
    let host = std::cell::RefCell::new({
        let mut host = crate::plugins::Plugins::builtins();
        (host.available, host.effects) = out_of_sight::known(app);
        host
    });
    let sound = |plugin: &str, preset: &str| crate::presets::sound(&mut host.borrow_mut(), plugin, preset);
    let mut found = Song::of(&base, tempo).map(|song| ideas::all(&song, &sound)).unwrap_or_default();
    // Nothing plays yet, or nothing that says what it is.
    if found.is_empty() { found = ideas::begin(&Song::empty(&base, tempo), tempo, &sound); }
    let cards: Vec<Card> = found.into_iter().map(|idea| {
        let look = match &idea.way { Way::Changed(p) => Some(Look::of(p)), _ => None };
        Card { span: idea.span.unwrap_or(most), look, idea, heard: [Heard::NotYet, Heard::NotYet] }
    }).collect();
    aside().forget();
    aside().sweep();
    Ok(Form {
        now: Look::of(&base), base, tempo, cards, first: 0, chosen: 0, with: true, over: None, plain: Vec::new(), loud: Vec::new(), work: None,
        rate: crate::transport::Transport::device_rate().unwrap_or(44_100), playing: false, status,
    })
}

fn form(app: &mut App) -> Option<&mut Form> {
    match &mut app.state.dialogs.last_mut()?.body { Body::WhatNow(form) => Some(form), _ => None }
}

/// Whether the window is open: the sound device stays open for it.
pub(crate) fn is_open(s: &State) -> bool { s.dialogs.iter().any(|d| matches!(d.body, Body::WhatNow(_))) }

pub(crate) fn tick(app: &mut App) {
    if !is_open(&app.state) {
        if let Some(closed) = CLOSED.get() {
            if closed.elapsed() > Duration::from_millis(700) { aside().forget(); }
            if aside().sweep() { CLOSED.set(None); }
        }
        return;
    }
    let pointer = app.hits.iter().rev().find(|h| h.rect.contains(app.mouse.0, app.mouse.1)).and_then(|h| match h.action { Action::Dlg(DHit::WhatNow(Hit::Idea(k))) => Some(k), _ => None });
    let begins = form(app).is_some_and(|f| f.work.is_none() && f.next().is_some());
    let known = begins.then(|| out_of_sight::known(app));
    let changed = form(app).is_some_and(|f| f.tick(pointer, known));
    if changed || form(app).is_some_and(|f| f.playing || f.work.is_some()) { app.invalidate(); }
}

pub(crate) fn closed(app: &mut App, mut form: Box<Form>) {
    aside().hear(None, form.rate);
    CLOSED.set(Some(Instant::now()));
    if let Some((_, _, work)) = form.work.take() { work.leave(); }
    app.invalidate();
}

/// Where the bars of an idea stand beside the song, with it and without it.
fn place(k: usize, with: bool) -> usize { 2 * k + usize::from(!with) }

impl Form {
    fn table(&self) -> std::ops::Range<usize> { self.first..(self.first + TABLE).min(self.cards.len()) }
    fn ready(&self, k: usize, with: bool) -> bool { self.cards.get(k).is_some_and(|c| c.heard[usize::from(!with)] == Heard::Ready) }

    /// What is played out of sight next: the chosen idea and the song without it, then the others on the table.
    fn next(&self) -> Option<(usize, bool)> {
        let waits = |k: usize, with: bool| matches!(self.cards[k].idea.way, Way::Changed(_)) && self.cards[k].heard[usize::from(!with)] == Heard::NotYet;
        std::iter::once(self.chosen).chain(self.table()).flat_map(|k| [(k, true), (k, false)]).chain(self.table().map(|k| (k, true))).find(|(k, with)| waits(*k, *with))
    }

    fn tick(&mut self, pointer: Option<usize>, known: Option<out_of_sight::Known>) -> bool {
        let mut news = false;
        if let Some((k, with, work)) = &mut self.work {
            let (k, with) = (*k, *with);
            if let Some(done) = work.step(self.cards[k].span, self.rate) {
                self.work = None;
                self.heard(k, with, done);
                news = true;
            }
        } else if let (Some((k, with)), Some(known)) = (self.next(), known) {
            news = true;
            let span = self.cards[k].span;
            if let Some(plain) = self.plain.iter().find(|p| !with && p.0 == span).map(|p| p.1.clone()) {
                aside().put(place(k, false), plain);
                self.cards[k].heard[1] = Heard::Ready;
            } else {
                let song = match &self.cards[k].idea.way { Way::Changed(p) if with => Project::clone(p), _ => self.base.clone() };
                match Work::begin(out_of_sight::From::Song(Project { tempo: Some(self.tempo), ..song }), self.rate, known) {
                    Ok(work) => self.work = Some((k, with, work)),
                    Err(why) => self.cards[k].heard[usize::from(!with)] = Heard::Failed(why),
                }
            }
        }
        self.over = match (pointer, self.over) { (Some(k), Some(o)) if o.0 == k => Some(o), (Some(k), _) => Some((k, Instant::now())), _ => None };
        let want = if self.playing {
            let over = self.over.filter(|o| o.0 != self.chosen && o.1.elapsed() >= REST && self.ready(o.0, true)).map(|o| place(o.0, true));
            over.or_else(|| self.ready(self.chosen, self.with).then(|| place(self.chosen, self.with)))
        } else { None };
        if want != aside().heard() { aside().hear(want, self.rate); news = true; }
        news
    }

    fn heard(&mut self, k: usize, with: bool, done: Result<Sample, String>) {
        let span = self.cards[k].span;
        if !self.loud.iter().any(|l| l.0 == span) { self.loud.push((span, None)); }
        self.cards[k].heard[usize::from(!with)] = match done {
            Err(why) => Heard::Failed(why),
            Ok(sample) => match out_of_sight::even(sample, self.loud.iter_mut().find(|l| l.0 == span).map(|l| &mut l.1).expect("these bars")) {
                None => Heard::Silent,
                Some(sample) => {
                    if !with { self.plain.push((span, sample.clone())); }
                    aside().put(place(k, with), sample);
                    Heard::Ready
                }
            },
        };
    }
}

pub(crate) fn command(app: &mut App, hit: Hit) {
    let Some(f) = form(app) else { return };
    match hit {
        Hit::Idea(k) if k < f.cards.len() => {
            (f.chosen, f.with, f.playing) = (k, true, matches!(f.cards[k].idea.way, Way::Changed(_)));
            f.status.clear();
        }
        Hit::Idea(_) => {}
        Hit::Play => f.playing = !f.playing && matches!(f.cards[f.chosen].idea.way, Way::Changed(_)),
        Hit::With(with) => (f.with, f.playing) = (with, true),
        Hit::Others => {
            f.first = if f.first + TABLE < f.cards.len() { f.first + TABLE } else { 0 };
            (f.chosen, f.with, f.playing) = (f.first, true, false);
            f.status.clear();
        }
        Hit::Keep => if let Err(why) = keep(app) { if let Some(f) = form(app) { f.status = why; } },
    }
    app.invalidate();
}

pub(crate) fn key(app: &mut App, key: &winit::keyboard::Key) {
    use winit::keyboard::{Key, NamedKey};
    let Some(f) = form(app) else { return };
    match key {
        Key::Named(NamedKey::Escape) => app.answer(Reply::Button(Answer::Cancel)),
        Key::Named(NamedKey::Space) => command(app, Hit::Play),
        Key::Named(NamedKey::Tab) => { let with = !f.with; command(app, Hit::With(with)); }
        Key::Named(NamedKey::Enter) => command(app, Hit::Keep),
        Key::Named(NamedKey::ArrowLeft) => { let k = f.chosen.saturating_sub(1).max(f.first); command(app, Hit::Idea(k)); }
        Key::Named(NamedKey::ArrowRight) => { let k = (f.chosen + 1).min(f.table().end - 1); command(app, Hit::Idea(k)); }
        Key::Character(c) => if let Some(n) = c.parse::<usize>().ok().filter(|n| (1..=f.table().len()).contains(n)) { let k = f.first + n - 1; command(app, Hit::Idea(k)); },
        _ => {}
    }
}

/// The chosen idea is in the song: one step to undo. Then the song is looked at again. An idea that needs more than a yes opens
/// the window it is done in.
fn keep(app: &mut App) -> Result<(), String> {
    let Some(f) = form(app) else { return Ok(()) };
    let after = match &f.cards[f.chosen].idea.way {
        Way::Changed(p) => Project::clone(p),
        Way::Energy => { app.answer(Reply::Button(Answer::Ok)); crate::energy::open(app); return Ok(()); }
        Way::Clash => { app.answer(Reply::Button(Answer::Ok)); crate::mix_lens::open(app, None); return Ok(()); }
        Way::Study => { app.answer(Reply::Button(Answer::Ok)); crate::how_made::open(app); return Ok(()); }
    };
    let what = f.cards[f.chosen].idea.what;
    let base = f.base.clone();
    let Some(window) = app.state.dialogs.pop() else { return Ok(()) };
    let done = crate::project_merge::replace(app, base, after, "What now?");
    if let Err(why) = done { app.state.dialogs.push(window); return Err(why); }
    if let Body::WhatNow(form) = window.body { closed(app, form); }
    app.modal_changed();
    let said = format!("{}: {}", tr(what), tr("it is in your song. Undo takes it out again."));
    app.say(said.clone());
    // And what now?
    if let Ok(next) = look(app, said) { app.show_form(Body::WhatNow(Box::new(next))); }
    Ok(())
}

fn pill(ui: &mut Ui, r: Rect, words: &str, on: bool, hit: Hit) {
    let over = ui.hit(r, act(hit), "");
    ui.c.fill_rrect(r, 0.5 * r.h, if on { WHITE.with_alpha(225) } else { WHITE.with_alpha(if over { 44 } else { 20 }) });
    ui.c.text_center(Font::new(13), r, if on { Color::rgb(0x101216) } else { ui.t.text }, words);
}

pub(crate) fn paint(ui: &mut Ui, state: &State, modal: &Modal, f: &Form) {
    let w = (state.screen.0 - 24.0).clamp(600.0, 960.0);
    let r = dialog::place(state, modal, w, 330.0);
    dialog::frame(ui, r, "What now?");
    let (x, right) = (r.x + 16.0, r.right() - 16.0);
    let wide = (right - x - 12.0 * (TABLE - 1) as f32) / TABLE as f32;
    let heard = if f.playing { aside().heard() } else { None };
    for (n, k) in f.table().enumerate() {
        let c = &f.cards[k];
        let card = Rect::new(x + n as f32 * (wide + 12.0), r.y + 42.0, wide, 208.0);
        let over = ui.hit(card, act(Hit::Idea(k)), "");
        let is = k == f.chosen;
        ui.c.fill_rrect(card, 9.0, if is { ui.t.accent.with_alpha(46) } else { WHITE.with_alpha(if over { 26 } else { 13 }) });
        let well = Rect::new(card.x + 7.0, card.y + 7.0, card.w - 14.0, 104.0);
        ui.c.fill_rrect(well, 5.0, Color::rgb(0x0d0f13));
        match (&c.look, &c.idea.way) {
            (Some(look), _) => {
                look.beside(ui, well, &f.now);
                let sounds = [true, false].into_iter().find(|with| heard == Some(place(k, *with)));
                let end = crate::how_it_was::end(match &c.idea.way { Way::Changed(p) => p, _ => &f.base });
                let inner = well.inset(7.0);
                let (a, b) = ((c.span.0 as f32 / end).min(1.0), (c.span.1 as f32 / end).min(1.0));
                let band = Rect::new(inner.x + inner.w * a, well.y + 1.0, (inner.w * (b - a)).max(3.0), well.h - 2.0);
                if a > 0.0 || b < 1.0 { ui.c.fill_rrect(band, 2.0, WHITE.with_alpha(30)); }
                if sounds.is_some() { let at = band.x + band.w * aside().place(); ui.c.line(at, band.y, at, band.bottom(), 1.6, WHITE.with_alpha(235)); }
                if let Some((_, _, work)) = f.work.as_ref().filter(|w| w.0 == k && w.1) { ui.c.fill_rrect(Rect::new(well.x, well.bottom() - 2.5, well.w * work.far(), 2.5), 1.2, ui.t.accent); }
            }
            (_, Way::Energy) => curve(ui, well),
            (_, Way::Study) => blocks(ui, well),
            _ => rings(ui, well),
        }
        let top = well.bottom() + 10.0;
        let ball = Rect::new(card.x + 10.0, top, 20.0, 20.0);
        ui.c.fill_rrect(ball, 10.0, if is { ui.t.accent } else { WHITE.with_alpha(34) });
        ui.c.text_center(Font::new(12).bold(), ball, WHITE, &(n + 1).to_string());
        let (left, room) = (ball.right() + 8.0, card.right() - ball.right() - 18.0);
        let (ink, dim) = (ui.t.text, ui.t.text_dim);
        let mut y = top + 1.0;
        for line in crate::help::wrap_lines(ui, Font::new(15).bold(), tr(c.idea.what), room).iter().take(2) { ui.c.text(Font::new(15).bold(), left, y, ink, line); y += 19.0; }
        y += 4.0;
        for line in crate::help::wrap_lines(ui, Font::new(13), &tr(c.idea.why).replace("{}", &c.idea.with), room).iter().take(4) { ui.c.text(Font::new(13), left, y, dim, line); y += 17.0; }
        if is { ui.c.stroke_rrect(card, 9.0, 1.6, ui.t.accent); }
    }
    let y = r.bottom() - 62.0;
    let c = &f.cards[f.chosen];
    let hears = matches!(c.idea.way, Way::Changed(_));
    let mut at = x;
    if hears {
        let ball = Rect::new(x, y, 36.0, 36.0);
        let over = ui.hit(ball, act(Hit::Play), tr("Play or stop (Space)"));
        ui.c.fill_rrect(ball, 18.0, if f.playing { ui.t.accent } else { WHITE.with_alpha(if over { 52 } else { 28 }) });
        let (cx, cy) = (ball.cx(), ball.cy());
        if f.playing { ui.c.fill_rrect(Rect::new(cx - 6.0, cy - 6.0, 12.0, 12.0), 2.0, WHITE); } else { ui.c.fill_polygon(&[(cx - 4.5, cy - 7.5), (cx - 4.5, cy + 7.5), (cx + 8.0, cy)], WHITE); }
        at = ball.right() + 12.0;
        for (words, with) in [("With it", true), ("Without it", false)] {
            let w = ui.c.text_width(Font::new(13), tr(words)) + 28.0;
            pill(ui, Rect::new(at, y + 5.0, w, 26.0), tr(words), f.with == with, Hit::With(with));
            at += w + 6.0;
        }
    }
    let go = Rect::new(right - 170.0, y + 4.0, 170.0, 28.0);
    let down = ui.down(go, &act(Hit::Keep));
    let hover = ui.hit(go, act(Hit::Keep), "");
    dialog::button(ui, go, if hears { "Keep it" } else { "Open" }, true, hover, down, false);
    let mut end = go.x - 12.0;
    if f.cards.len() > TABLE {
        let w = ui.c.text_width(Font::new(13), tr("Other ideas")) + 30.0;
        pill(ui, Rect::new(end - w, y + 5.0, w, 26.0), tr("Other ideas"), false, Hit::Others);
        end -= w + 12.0;
    }
    let words = match &c.heard[usize::from(!f.with)] {
        _ if !f.status.is_empty() => tr(&f.status).to_owned(),
        Heard::NotYet if hears && f.playing => tr("It is being played out of sight…").to_owned(),
        Heard::Silent => tr("nothing plays here").to_owned(),
        Heard::Failed(why) => tr(why).to_owned(),
        _ => String::new(),
    };
    if !words.is_empty() { ui.c.text_clip(Font::new(12), at + 8.0, y + 11.0, end - at - 12.0, ui.t.text_dim, &words); }
}

/// A line that rises and falls, for the window in which one draws it.
fn curve(ui: &mut Ui, r: Rect) {
    const LINE: [f32; 13] = [0.18, 0.22, 0.45, 0.50, 0.72, 0.95, 0.95, 0.48, 0.55, 0.78, 1.0, 1.0, 0.25];
    let r = r.inset(12.0);
    let pts: Vec<(f32, f32)> = LINE.iter().enumerate().map(|(k, v)| (r.x + r.w * k as f32 / 12.0, r.bottom() - r.h * v)).collect();
    let mut under = pts.clone();
    under.extend([(r.right(), r.bottom()), (r.x, r.bottom())]);
    let hot = |x: f32| crate::energy::heat(LINE[(((x - r.x) / r.w * 12.0) as usize).min(12)]);
    ui.c.fill_polygon_columns(&under, &mut |x| hot(x).with_alpha(64));
    ui.c.polyline_columns(&pts, 2.6, &mut |x| hot(x));
}

/// The parts of a song, those that are alike in one colour.
fn blocks(ui: &mut Ui, r: Rect) {
    const PARTS: [(f32, usize, f32); 7] = [(1.0, 0, 0.30), (2.0, 1, 0.55), (1.0, 2, 1.0), (2.0, 1, 0.60), (1.0, 2, 1.0), (1.0, 3, 0.35), (2.0, 2, 1.0)];
    let r = r.inset(12.0);
    let whole: f32 = PARTS.iter().map(|p| p.0).sum();
    let mut x = r.x;
    for (long, like, full) in PARTS {
        let w = r.w * long / whole;
        ui.c.fill_rrect(Rect::new(x + 1.0, r.bottom() - r.h * full, w - 2.0, r.h * full), 3.0, Look::tint(like).with_alpha(200));
        x += w;
    }
}

/// Two that cover each other.
fn rings(ui: &mut Ui, r: Rect) {
    let (y, s) = (r.cy(), 0.34 * r.h);
    ui.c.fill_circle(r.cx() - 0.55 * s, y, s, Color::rgb(0x3f8cff).with_alpha(150));
    ui.c.fill_circle(r.cx() + 0.55 * s, y, s, Color::rgb(0xff9a3d).with_alpha(150));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{patterns, playlist};
    use os_model::{Clip, ClipSource, Note};

    /// Four chords on a piano of AQUILA's own, eight bars of them.
    fn studio() -> App {
        let mut app = App::new(None);
        crate::prefs::set_check(&crate::dock::ONE_WINDOW, true);
        app.set_design(os_theme::design::Design::Lemon, false);
        app.plugins = crate::plugins::Plugins::builtins();
        let state = crate::presets::sound(&mut crate::plugins::Plugins::builtins(), "AQ Upright", "Pop Upright").expect("the piano");
        let s = &mut app.state;
        s.project.channels.clear();
        let row = os_session::projects::add_plugin_channel(s.project.get_mut(), "AQ Upright");
        let piano = &mut s.project.channels[row];
        (piano.name, piano.plugin, piano.plugin_state) = (Some("Piano".into()), Some(os_flp::wrapper::WRAPPER.into()), Some(state));
        (s.tempo, s.project.tempo) = (90.0, Some(90.0));
        let (bar, beat) = (s.project.bar_ticks(), u32::from(s.project.ppq));
        let p = patterns::pat_mut(s, 1);
        (p.name, p.length, p.color) = (Some("Piano".into()), Some(4 * bar), Some(os_model::Rgb { r: 0x4a, g: 0x90, b: 0xd9 }));
        let chords: [[u16; 3]; 4] = [[57, 60, 64], [53, 57, 60], [55, 60, 64], [55, 59, 62]];
        p.notes = chords.iter().zip(0u32..).flat_map(|(c, k)| c.map(|key| Note { position: k * bar, length: 4 * beat - 20, key, channel: 0, velocity: 92, ..Note::step(0, 0) })).collect();
        for k in 0..2 { playlist::arr_mut(s).clips.push(Clip::new(4 * k * bar, 4 * bar, 0, ClipSource::Pattern(1))); }
        playlist::clip_ids(s);
        app.state.screen = (1440.0, 900.0);
        app
    }

    fn wait(app: &mut App, what: &str, until: impl Fn(&Form) -> bool) {
        let begun = Instant::now();
        while !until(form(app).expect("the window")) {
            tick(app);
            assert!(begun.elapsed().as_secs() < 60, "{what}: {:?}", form(app).unwrap().cards.iter().map(|c| c.heard.clone()).collect::<Vec<_>>());
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn look_at(app: &mut App, name: &str) {
        let mut canvas = os_ui::Canvas::new(2880, 1800, 2.0).unwrap();
        app.invalidate();
        app.paint(&mut canvas, None);
        if let Some(dir) = std::env::var_os("AQUILA_SHOTS") { canvas.pixmap.save_png(std::path::Path::new(&dir).join(name)).unwrap(); }
    }

    fn hear(seconds: f64) -> Sample {
        let mut out = crate::device::Loudspeakers::new();
        let (mut left, mut right) = (Vec::new(), Vec::new());
        for _ in 0..(seconds * 48_000.0 / 480.0) as usize { for f in out.play(480).chunks_exact(2) { left.push(f[0]); right.push(f[1]); } }
        Sample { rate: 48_000, left, right }
    }

    /// `AQUILA_SHOTS=<dir>` saves the window.
    #[test]
    fn three_ideas_are_heard_and_one_is_kept() {
        let _alone = crate::aside::alone();
        let mut app = studio();
        open(&mut app);
        let f = form(&mut app).expect("the window");
        assert_eq!(f.cards.iter().take(3).map(|c| c.idea.what).collect::<Vec<_>>(), ["Drums that go with it", "A bass under your chords", "Strings behind it"]);
        let before = app.state.project.clone();
        wait(&mut app, "what lies on the table", |f| f.work.is_none() && f.next().is_none());
        let f = form(&mut app).unwrap();
        assert!(f.ready(0, true) && f.ready(0, false) && f.ready(1, true) && f.ready(1, false), "{:?}", f.cards.iter().map(|c| c.heard.clone()).collect::<Vec<_>>());
        command(&mut app, Hit::Idea(1));
        tick(&mut app);
        assert_eq!(aside().heard(), Some(place(1, true)));
        hear(0.1);
        let with = hear(6.0);
        command(&mut app, Hit::With(false));
        tick(&mut app);
        hear(0.1);
        let plain = hear(6.0);
        let loud = [&with, &plain].map(|s| out_of_sight::loudness(s).expect("it is heard").0);
        assert!((loud[0] - loud[1]).abs() < 1.0, "{loud:?}");
        // What the bass adds lies below 200 Hz.
        let deep = |s: &Sample| { let (mut low, mut sum, mut all) = (0.0f32, 0.0f64, 0.0f64); for x in &s.left { low += 0.02 * (x - low); sum += f64::from(low * low); all += f64::from(x * x); } sum / all };
        assert!(deep(&with) > 1.25 * deep(&plain), "{} {}", deep(&with), deep(&plain));
        command(&mut app, Hit::Idea(0));
        tick(&mut app);
        hear(1.3);
        look_at(&mut app, "what-now.png");
        assert!(*app.state.project == before, "only listening changes nothing");
        command(&mut app, Hit::Keep);
        let drums = |app: &App| app.state.project.arrangement().unwrap().tracks.iter().position(|t| t.name.as_deref() == Some("Drums"));
        let row = drums(&app).expect("the drums are in the song");
        assert!(app.state.project.arrangement().unwrap().clips.iter().filter(|c| usize::from(c.track) == row).count() == 2 && is_open(&app.state));
        let f = form(&mut app).unwrap();
        assert!(f.cards.iter().all(|c| c.idea.what != "Drums that go with it") && !f.status.is_empty(), "the next ideas are made of the new song");
        look_at(&mut app, "what-now-next.png");
        // An idea that needs a window opens it.
        let whole = form(&mut app).unwrap().cards.iter().position(|c| matches!(c.idea.way, Way::Energy)).expect("eight bars are no song yet");
        command(&mut app, Hit::Idea(whole));
        command(&mut app, Hit::Keep);
        assert!(matches!(app.state.dialogs.last().map(|d| &d.body), Some(Body::Energy(_))));
        app.answer(Reply::Button(Answer::Cancel));
        assert!(crate::history::undo(&mut app.state).is_some() && drums(&app).is_none() && app.state.project.channels.len() == before.channels.len());
    }

    /// What is taken away is not heard: the last beat before the song opens has no drums in it.
    #[test]
    fn a_breath_is_a_silence_one_can_hear() {
        let _alone = crate::aside::alone();
        let mut app = studio();
        open(&mut app);
        command(&mut app, Hit::Keep);
        let f = form(&mut app).expect("and what now?");
        let k = f.cards.iter().position(|c| c.idea.what.contains("breath")).expect("there is a beat that can stop");
        (f.chosen, f.first) = (k, k / TABLE * TABLE);
        wait(&mut app, "the breath", |f| f.ready(f.chosen, true) && f.ready(f.chosen, false));
        let high = |s: &Sample, from: f64, to: f64| { let (mut low, mut sum) = (0.0f32, 0.0f64); for (n, x) in s.left.iter().enumerate() { low += 0.5 * (x - low); let t = n as f64 / 48_000.0; if (from..to).contains(&t) { sum += f64::from((x - low) * (x - low)); } } sum };
        let mut takes = Vec::new();
        for with in [true, false] {
            aside().forget();
            aside().hear(Some(place(k, with)), 48_000);
            takes.push(hear(10.6));
        }
        // Two bars lie before the place, at ninety beats a minute: its last beat is the eighth.
        let beat = 60.0 / 90.0;
        let (from, to) = (7.06 * beat, 7.9 * beat);
        assert!(high(&takes[0], from, to) < 0.2 * high(&takes[1], from, to), "{} {}", high(&takes[0], from, to), high(&takes[1], from, to));
        assert!(high(&takes[0], 2.0 * beat, 6.0 * beat) > 0.5 * high(&takes[1], 2.0 * beat, 6.0 * beat), "the rest is as it was");
    }

    /// The ideas for a few songs, as files to listen to: `AQUILA_ASCOLTO=<dir>`. Each is kept before the next, as somebody would who
    /// goes on and on.
    #[test]
    #[ignore]
    fn ideas_to_listen_to() {
        let Some(dir) = std::env::var_os("AQUILA_ASCOLTO").map(std::path::PathBuf::from) else { return };
        for (name, tempo, chords) in [
            ("swung", 90.0, [[57, 60, 64], [53, 57, 60], [55, 60, 64], [55, 59, 62]]),
            ("half", 140.0, [[62, 65, 69], [58, 62, 65], [57, 60, 65], [57, 60, 64]]),
            ("dance", 124.0, [[60, 63, 67], [56, 60, 63], [58, 63, 67], [58, 62, 65]]),
            ("slow", 74.0, [[62, 66, 69], [59, 62, 66], [55, 59, 62], [57, 61, 64u16]]),
        ] {
            let mut app = studio();
            app.state.tempo = tempo;
            app.state.project.tempo = Some(tempo);
            let p = patterns::pat_mut(&mut app.state, 1);
            for (k, c) in chords.iter().enumerate() { for (n, key) in c.iter().enumerate() { p.notes[3 * k + n].key = *key; } }
            let save = |what: &str, s: &Sample| std::fs::write(dir.join(format!("{name}-{what}.wav")), crate::export::pcm16_stereo(s).unwrap()).unwrap();
            for round in 0..4 {
                open(&mut app);
                let Some(f) = form(&mut app) else { break };
                let Some(k) = f.cards.iter().position(|c| matches!(c.idea.way, Way::Changed(_))) else { break };
                f.chosen = k;
                wait(&mut app, "the idea", |f| f.ready(f.chosen, true) && f.ready(f.chosen, false));
                let what = form(&mut app).unwrap().cards[k].idea.what.to_lowercase().replace(' ', "-");
                for with in [false, true] {
                    command(&mut app, Hit::With(with));
                    tick(&mut app);
                    aside().forget();
                    aside().hear(Some(place(k, with)), 48_000);
                    let long = 4.0 * 240.0 / tempo;
                    save(&format!("{round}-{}", if with { what.as_str() } else { "as-it-is" }), &hear(long));
                }
                println!("{name} {round}: {what}");
                command(&mut app, Hit::Keep);
                app.answer(Reply::Button(Answer::Cancel));
            }
        }
    }

    #[test]
    fn an_empty_song_has_three_ways_to_begin() {
        let _alone = crate::aside::alone();
        let mut app = studio();
        let s = &mut app.state;
        s.project.channels.clear();
        s.project.patterns.clear();
        playlist::arr_mut(s).clips.clear();
        open(&mut app);
        let f = form(&mut app).expect("the window");
        assert_eq!(f.cards.iter().map(|c| c.idea.what).collect::<Vec<_>>(), ["Begin with a beat", "Begin with four chords", "Learn from a song you like"]);
        wait(&mut app, "the beat and the chords", |f| f.ready(0, true) && f.ready(1, true));
        command(&mut app, Hit::Idea(1));
        tick(&mut app);
        hear(1.0);
        look_at(&mut app, "what-now-empty.png");
        command(&mut app, Hit::Keep);
        let f = form(&mut app).expect("and what now?");
        assert_eq!(f.cards[0].idea.what, "Drums that go with it");
        assert!(!playlist::clips(&app.state).is_empty());
    }
}
