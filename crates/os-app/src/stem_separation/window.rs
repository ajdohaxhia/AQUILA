// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! The window of the separation: the song as one wave that opens into its parts. Before the work the parts are ribbons that come out of it,
//! to be taken or left. While it goes on, the wave opens from left to right as far as the networks have come, and what one sees in every
//! lane is what was really found there.

use std::{
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

use os_model::Channel;
use os_stems::Stem;
use os_ui::{Color, Font, Rect};
use winit::keyboard::{Key, NamedKey};

use super::{tr, Options, SourceAction, CHOICES, OPENS, PARTS};
use crate::{
    app::{Action, App, State, Ui},
    dialog::{Body, DHit, Modal, PERCENT},
    stem_engine::{self, Progress, FINE},
    views::{dialog, pane},
};

const WHITE: Color = Color::rgb(0xffffff);
/// The song while it is whole.
const SONG: Color = Color::rgb(0xc4cedc);
/// So much of the picture is open before the work begins.
const AJAR: f32 = 0.6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hit {
    /// One of `CHOICES`.
    Parts(usize),
    /// This part gets a track, or stays in everything else.
    Part(usize),
    /// One of `OPENS`: it is divided further, or is one again.
    Open(usize),
    Source(SourceAction),
    Group,
    Route,
    LimitCpu,
    Best,
    Go,
    Stop,
    /// The window goes. What is at work goes on.
    Close,
}

/// A stem as one network makes it: what is left of the song gets less with each of them.
type Node = (usize, Stem);

struct Work {
    /// Since when the networks run.
    begun: Option<Instant>,
    words: &'static str,
    bar: (u64, u64),
    stopping: bool,
}

/// Where a part's wave is drawn, out of the height of the picture: its middle, its height, and how much of it there is to see.
#[derive(Clone, Copy, PartialEq)]
struct Lane { y: f32, h: f32, seen: f32 }

pub(crate) struct Form {
    pub clip: usize,
    name: String,
    pub options: Options,
    megabytes: u64,
    song: Vec<f32>,
    coming: Option<Receiver<Vec<f32>>>,
    heard: Vec<(Node, Vec<f32>)>,
    work: Option<Work>,
    lanes: [Lane; PARTS.len()],
    /// How far each node has opened, as it is drawn.
    fronts: Vec<(Node, f32)>,
    drawn: Instant,
}

fn act(hit: Hit) -> Action { Action::Dlg(DHit::Stems(hit)) }

pub(super) fn form(app: &mut App) -> Option<&mut Form> { form_in(&mut app.state.dialogs) }

pub(super) fn form_in(dialogs: &mut [Modal]) -> Option<&mut Form> {
    dialogs.iter_mut().rev().find_map(|m| match &mut m.body { Body::Stems(form) => Some(&mut **form), _ => None })
}

/// What a part is taken out of, one after the other, and itself.
fn road(part: usize) -> Vec<Node> { stem_engine::road(PARTS[part].stem) }

impl Form {
    pub fn new(clip: usize, channel: &Channel, options: Options) -> Self {
        let path = std::path::PathBuf::from(crate::plugins::resolve_sample(channel.sample_path.as_deref().unwrap_or_default()));
        let (send, coming) = mpsc::channel();
        std::thread::spawn(move || {
            let Ok(song) = os_engine::sample::load_shared(&path) else { return };
            let _ = send.send(loudness(&song));
            os_host::wake();
        });
        let name = channel.name.clone().or_else(|| channel.sample_path.as_deref().and_then(|p| Some(std::path::Path::new(p).file_stem()?.to_string_lossy().into_owned())));
        Form {
            clip, name: name.unwrap_or_default(), options, megabytes: options.to_download(), song: Vec::new(), coming: Some(coming), heard: Vec::new(), work: None,
            lanes: [Lane { y: 0.5, h: 0.05, seen: 0.0 }; PARTS.len()], fronts: Vec::new(), drawn: Instant::now(),
        }
    }

    pub fn at_work(&self) -> bool { self.work.is_some() }

    pub fn begin(&mut self) {
        self.heard.clear();
        self.work = Some(Work { begun: None, words: "Preparing stem separation...", bar: (0, PERCENT), stopping: false });
    }

    /// How much of the work is done.
    pub fn far(&self) -> f32 {
        let bar = self.work.as_ref().filter(|w| w.begun.is_some()).map_or((0, 1), |w| w.bar);
        bar.0 as f32 / bar.1.max(1) as f32
    }

    pub fn stop(&mut self) {
        if let Some(work) = &mut self.work { (work.words, work.stopping) = ("Stopping stem separation...", true); }
    }

    pub fn choose(&mut self, hit: Hit) {
        self.options.apply(hit);
        self.megabytes = self.options.to_download();
    }

    /// News of the work.
    pub fn hear(&mut self, news: Progress) {
        if let Progress::Heard(pass, stem, from, levels) = news {
            let node = (pass, stem);
            let k = self.heard.iter().position(|(n, _)| *n == node).unwrap_or_else(|| { self.heard.push((node, Vec::new())); self.heard.len() - 1 });
            let wave = &mut self.heard[k].1;
            if from == 0 { wave.clear(); }
            for (at, v) in (from..).zip(levels) {
                if at >= wave.len() { wave.resize(at + 1, 0.0); }
                wave[at] = wave[at].max(v);
            }
        } else if let (Some(work), Some((words, bar))) = (&mut self.work, news.told()) {
            if work.stopping { return; }
            if matches!(news, Progress::Separating(_)) && work.begun.is_none() { work.begun = Some(Instant::now()); }
            (work.words, work.bar) = (words, bar);
        }
    }

    fn shown(&self) -> Vec<usize> { (0..PARTS.len()).filter(|k| self.options.shown & (1 << k) != 0).collect() }

    /// Where the lanes belong.
    fn places(&self) -> [Lane; PARTS.len()] {
        let shown = self.shown();
        let h = 1.0 / shown.len().max(1) as f32;
        let mut lanes = [Lane { y: 0.5, h, seen: 0.0 }; PARTS.len()];
        for (row, k) in shown.iter().enumerate() { lanes[*k] = Lane { y: (row as f32 + 0.5) * h, h, seen: 1.0 }; }
        // One that is not there waits where its sound is: in its whole, in its pieces, or in everything else.
        for k in (0..PARTS.len()).filter(|k| !shown.contains(k)) {
            let of = |mask: u16| {
                let rows: Vec<f32> = shown.iter().filter(|s| mask & (1 << **s) != 0).map(|s| lanes[*s].y).collect();
                (!rows.is_empty()).then(|| rows.iter().sum::<f32>() / rows.len() as f32)
            };
            let family = OPENS.iter().find(|(whole, pieces)| (whole | pieces) & (1 << k) != 0).map_or(super::REST, |(whole, pieces)| whole | pieces);
            lanes[k].y = of(family).unwrap_or(0.5);
        }
        lanes
    }

    /// How far a node has come: to the end of what was heard, or as far as the picture is ajar.
    fn reached(&self, node: Node) -> f32 {
        match &self.work {
            None => AJAR,
            Some(_) => self.heard.iter().find(|(n, _)| *n == node).map_or(0.0, |(_, wave)| (1.0 + EDGE) * wave.len() as f32 / FINE as f32),
        }
    }

    fn front(&self, node: Node) -> f32 { self.fronts.iter().find(|(n, _)| *n == node).map_or(0.0, |(_, v)| *v) }

    /// Everything glides towards where it belongs. Whether something moved.
    fn glide(&mut self, seconds: f32) -> bool {
        let go = 1.0 - (-seconds * 9.0).exp();
        let mut moved = false;
        let mut to = |v: &mut f32, aim: f32| {
            if *v == aim { return; }
            *v += (aim - *v) * go;
            if (*v - aim).abs() < 0.001 { *v = aim; }
            moved = true;
        };
        let nodes: Vec<(Node, f32)> = (0..PARTS.len()).flat_map(road).map(|n| (n, self.reached(n))).collect();
        let places = self.places();
        for (lane, aim) in self.lanes.iter_mut().zip(places) {
            to(&mut lane.y, aim.y);
            to(&mut lane.h, aim.h);
            to(&mut lane.seen, aim.seen);
        }
        for (node, aim) in nodes {
            let k = self.fronts.iter().position(|(n, _)| *n == node).unwrap_or_else(|| { self.fronts.push((node, 0.0)); self.fronts.len() - 1 });
            to(&mut self.fronts[k].1, aim);
        }
        moved
    }
}

/// So much of the width a wave needs to open.
const EDGE: f32 = 0.09;

/// How loud each of the song's stretches is.
fn loudness(song: &os_engine::Sample) -> Vec<f32> {
    let frames = song.frames();
    (0..FINE).map(|k| {
        let (from, to) = (k * frames / FINE, ((k + 1) * frames / FINE).min(frames));
        song.left[from..to].iter().chain(&song.right[from..to]).fold(0.0f32, |m, v| m.max(v.abs()))
    }).collect()
}

pub(super) fn tick(app: &mut App) {
    let Some(form) = form(app) else { return };
    if let Some(song) = form.coming.as_ref().and_then(|c| c.try_recv().ok()) { (form.song, form.coming) = (song, None); }
    let passed = form.drawn.elapsed();
    if passed < Duration::from_millis(30) { return; }
    form.drawn = Instant::now();
    if form.glide(passed.as_secs_f32().min(0.1)) { app.invalidate(); }
}

pub(crate) fn key(app: &mut App, key: &Key) {
    let Some(form) = form(app) else { return };
    let now = CHOICES.iter().position(|c| *c == form.options.shown).unwrap_or(0);
    let hit = match key {
        Key::Named(NamedKey::Escape) => Hit::Close,
        _ if form.at_work() => return,
        Key::Named(NamedKey::Enter) => Hit::Go,
        Key::Named(NamedKey::ArrowLeft) => Hit::Parts(now.saturating_sub(1)),
        Key::Named(NamedKey::ArrowRight) => Hit::Parts((now + 1).min(CHOICES.len() - 1)),
        _ => return,
    };
    super::command(app, hit);
}

fn smooth(v: f32) -> f32 { let v = v.clamp(0.0, 1.0); v * v * (3.0 - 2.0 * v) }

fn mix(a: f32, b: f32, t: f32) -> f32 { a + (b - a) * t }

pub(crate) fn paint(ui: &mut Ui, state: &State, modal: &Modal, form: &Form) {
    let (w, h) = ((state.screen.0 - 24.0).clamp(620.0, 880.0), (state.screen.1 - 24.0).clamp(400.0, 560.0));
    let r = dialog::place(state, modal, w, h);
    dialog::frame(ui, r, "Stem separation");
    let (x, right) = (r.x + 16.0, r.right() - 16.0);
    let top = r.y + 40.0;
    let field = Rect::new(x, top + 38.0, right - x, h - 40.0 - 38.0 - if form.at_work() { 66.0 } else { 88.0 });
    let choices = if form.at_work() { 0.0 } else { 56.0 * CHOICES.len() as f32 };
    let best = if form.at_work() { 0.0 } else { ui.c.text_width(Font::new(13), tr("Best quality")).ceil() + 24.0 };
    ui.c.text_clip(Font::new(16).bold(), x, top + 3.0, right - x - choices - best - 40.0, ui.t.text, &form.name);
    if !form.at_work() {
        let many: Vec<String> = CHOICES.iter().map(|c| c.count_ones().to_string()).collect();
        let keys = many.iter().enumerate().map(|(n, name)| pane::Word { name, action: act(Hit::Parts(n)), hint: tr("How many parts the song is taken apart into"), on: form.options.shown == CHOICES[n] });
        pane::words_in(ui, Rect::new(right - choices, top, choices, 26.0), keys.collect());
        pane::check(ui, right - choices - best - 16.0, top + 13.0, best, tr("Best quality"), act(Hit::Best), tr("Cleaner parts, but it takes longer"), form.options.best);
    }
    picture(ui, field, form);
    match &form.work {
        Some(work) => at_work(ui, state, Rect::new(x, field.bottom() + 12.0, right - x, 40.0), work),
        None => below(ui, Rect::new(x, field.bottom() + 12.0, right - x, 62.0), form),
    }
}

/// The names of the parts at the left, and the song that opens into them.
fn picture(ui: &mut Ui, field: Rect, form: &Form) {
    ui.c.fill_rect_gradient(field, Color::rgb(0x161a21), Color::rgb(0x0b0d12), 8.0);
    let inner = Rect::new(field.x + 8.0, field.y + 8.0, field.w - 16.0, field.h - 16.0);
    let head = (inner.w * 0.24).clamp(150.0, 200.0);
    let wave = Rect::new(inner.x + head, inner.y, inner.w - head, inner.h);
    ui.c.push_clip(field);
    for (k, place) in form.places().iter().enumerate().filter(|(_, p)| p.seen > 0.0) {
        let row = Rect::new(inner.x, inner.y + (place.y - 0.5 * place.h) * inner.h, inner.w, place.h * inner.h);
        let (on, ink) = (form.options.selected & (1 << k) != 0, Color::rgb(PARTS[k].ink));
        let over = !form.at_work() && ui.hit(row, act(Hit::Part(k)), "");
        if over { ui.c.fill_rrect(row, 5.0, WHITE.with_alpha(14)); }
        let mark = Rect::new(row.x + 8.0, row.cy() - (0.32 * row.h).min(11.0), 4.0, (0.64 * row.h).min(22.0));
        ui.c.fill_rrect(mark, 2.0, if on { ink } else { WHITE.with_alpha(38) });
        let opens = OPENS.iter().position(|(whole, pieces)| !form.at_work() && (whole & (1 << k) != 0 || pieces.trailing_zeros() as usize == k));
        let text = if on { WHITE.with_alpha(if over { 255 } else { 226 }) } else { WHITE.with_alpha(if over { 150 } else { 96 }) };
        let font = ui.c.fit_font(Font::new(14), tr(PARTS[k].label), head - 30.0 - if opens.is_some() { 24.0 } else { 0.0 });
        let y = row.cy() - ui.c.line_height(font) / 2.0;
        ui.c.text(font, row.x + 20.0, y, text, tr(PARTS[k].label));
        if let Some(n) = opens {
            let b = Rect::new(inner.x + head - 30.0, row.cy() - 9.0, 18.0, 18.0);
            let whole = OPENS[n].0 & (1 << k) != 0;
            let over = ui.hit(b, act(Hit::Open(n)), tr(if whole { "Divide it further" } else { "Make it one track again" }));
            ui.c.fill_circle(b.cx(), b.cy(), 9.0, WHITE.with_alpha(if over { 70 } else { 30 }));
            ui.c.line(b.cx() - 4.0, b.cy(), b.cx() + 4.0, b.cy(), 1.5, WHITE.with_alpha(230));
            if whole { ui.c.line(b.cx(), b.cy() - 4.0, b.cx(), b.cy() + 4.0, 1.5, WHITE.with_alpha(230)); }
        }
    }
    let most = form.song.iter().fold(0.02f32, |m, v| m.max(*v));
    let level = |wave: &[f32], t: f32| {
        let at = t * (FINE - 1) as f32;
        let (k, f) = (at as usize, at.fract());
        let v = |k: usize| wave.get(k).copied().unwrap_or(0.0);
        (mix(v(k), v(k + 1), f) / most).clamp(0.0, 1.0).powf(0.75)
    };
    let steps = (wave.w / 2.0) as usize;
    // Which parts go along with a node, and where that is.
    let roads: Vec<Vec<Node>> = (0..PARTS.len()).map(road).collect();
    let along = |node: Node| {
        let (mut sum, mut seen, mut tall, mut ink) = (0.0, 1e-4, 0.0, (0.0, 0.0, 0.0));
        for (k, lane) in form.lanes.iter().enumerate().filter(|(k, _)| roads[*k].contains(&node)) {
            let c = Color::rgb(PARTS[k].ink);
            (sum, seen, tall) = (sum + lane.y * lane.seen, seen + lane.seen, tall + lane.h * lane.seen);
            ink = (ink.0 + f32::from(c.r) * lane.seen, ink.1 + f32::from(c.g) * lane.seen, ink.2 + f32::from(c.b) * lane.seen);
        }
        (sum / seen, tall, Color::rgb((((ink.0 / seen) as u32) << 16) | (((ink.1 / seen) as u32) << 8) | (ink.2 / seen) as u32))
    };
    let edge = if form.at_work() { EDGE } else { 0.34 };
    for (k, lane) in form.lanes.iter().enumerate().filter(|(_, l)| l.seen > 0.01) {
        let on = form.options.selected & (1 << k) != 0;
        let last = *roads[k].last().expect("a part is on its own road");
        let nodes: Vec<(f32, (f32, f32, Color), &[f32])> = roads[k].iter().map(|n| {
            let place = if *n == last { (lane.y, lane.h, Color::rgb(PARTS[k].ink)) } else { along(*n) };
            (form.front(*n), place, form.heard.iter().find(|(m, _)| m == n).map_or(&[][..], |(_, w)| w))
        }).collect();
        // For each column its middle, half its height, and its colour.
        let column = |t: f32| {
            let (mut y, mut a, mut c) = (0.5, 0.40 * level(&form.song, t), SONG);
            for (front, (to, tall, ink), heard) in &nodes {
                let s = smooth((front - t) / edge);
                if s <= 0.0 { break; }
                let own = if form.at_work() { 0.46 * tall * level(heard, t) } else { (0.012f32).min(0.1 * tall) };
                (y, a, c) = (mix(y, *to, s), mix(a, own, s), c.mix(*ink, s));
            }
            (y, a, c)
        };
        let points: Vec<(f32, f32, f32)> = (0..=steps).map(|i| {
            let t = i as f32 / steps as f32;
            let (y, a, _) = column(t);
            (wave.x + t * wave.w, wave.y + y * wave.h, (a * wave.h).max(0.6))
        }).collect();
        let outline: Vec<(f32, f32)> = points.iter().map(|(x, y, a)| (*x, y - a)).chain(points.iter().rev().map(|(x, y, a)| (*x, y + a))).collect();
        let strong = if on { 235.0 } else { 70.0 };
        ui.c.fill_polygon_columns(&outline, &mut |x| {
            let t = ((x - wave.x) / wave.w).clamp(0.0, 1.0);
            let whole = 1.0 - smooth((nodes[0].0 - t) / edge);
            column(t).2.with_alpha((mix(strong, 235.0, whole) * lane.seen) as u8)
        });
    }
    // Where the work is.
    if form.at_work() {
        for (node, front) in &form.fronts {
            let t = front / (1.0 + EDGE);
            if *front <= 0.0 || t >= 0.999 || !form.heard.iter().any(|(n, _)| n == node) { continue; }
            let x = wave.x + t * wave.w;
            ui.c.line(x, wave.y, x, wave.bottom(), 1.0, WHITE.with_alpha(40));
        }
    }
    ui.c.pop_clip();
}

/// What becomes of the clip and of the new tracks, and the way on.
fn below(ui: &mut Ui, r: Rect, form: &Form) {
    let o = form.options;
    let third = r.w / 3.0;
    for (n, (hit, name, on)) in [(Hit::Group, "Group Playlist tracks", o.grouped), (Hit::Route, "Assign to new Mixer tracks", o.route), (Hit::LimitCpu, "Limit CPU usage", o.limit_cpu)].into_iter().enumerate() {
        pane::check(ui, r.x + n as f32 * third, r.y + 9.0, third - 12.0, tr(name), act(hit), "", on);
    }
    let y = r.y + 32.0;
    let name = tr("Original");
    let lead = ui.c.text_width(Font::new(12), name).ceil() + 10.0;
    pane::before(ui, r.x + lead - 10.0, y + 14.0, name);
    let keys = [(SourceAction::MuteClip, "Mute clip"), (SourceAction::MuteTrack, "Mute track"), (SourceAction::Keep, "Do nothing")]
        .map(|(what, name)| pane::Word { name: tr(name), action: act(Hit::Source(what)), hint: "", on: o.source == what });
    let go = if form.megabytes > 0 { format!("{} ({} MB)", tr("Download and separate"), form.megabytes) } else { tr("Separate").to_owned() };
    let wide = (ui.c.text_width(Font::new(14), &go) + 32.0).max(110.0).ceil();
    let (b, no) = (Rect::new(r.right() - wide, y, wide, 28.0), Rect::new(r.right() - wide - 10.0 - 96.0, y, 96.0, 28.0));
    pane::words_in(ui, Rect::new(r.x + lead, y + 2.0, (no.x - r.x - lead - 18.0).min(330.0), 24.0), keys.into());
    let can = o.valid();
    let down = can && ui.down(b, &act(Hit::Go));
    let hover = can && ui.hit(b, act(Hit::Go), "");
    dialog::button(ui, b, &go, can, hover, down, false);
    let down = ui.down(no, &act(Hit::Close));
    let hover = ui.hit(no, act(Hit::Close), "");
    dialog::button(ui, no, "Cancel", false, hover, down, false);
}

/// How far the work is, how long it still takes, and a way to stop it.
fn at_work(ui: &mut Ui, state: &State, r: Rect, work: &Work) {
    let (done, all) = work.bar;
    let part = if all > 0 { (done as f32 / all as f32).clamp(0.0, 1.0) } else { 0.0 };
    let name = if state.stage.is_some() { "Use it as it is" } else { "Cancel" };
    let wide = (ui.c.text_width(Font::new(14), tr(name)) + 32.0).max(96.0).ceil();
    let mut b = Rect::new(r.right() - wide, r.y + 6.0, wide, 28.0);
    // On the stage there is nothing else to go back to.
    let back = state.stage.is_none().then(|| {
        let wide = (ui.c.text_width(Font::new(14), tr("Back to the song")) + 32.0).ceil();
        let back = Rect::new(r.right() - wide, b.y, wide, b.h);
        b.x = back.x - 10.0 - b.w;
        back
    });
    let bar = Rect::new(r.x, r.y + 24.0, b.x - 18.0 - r.x, 6.0);
    ui.c.text(Font::new(13), r.x, r.y + 2.0, ui.t.text, tr(work.words));
    if !work.stopping {
        ui.c.fill_rrect(bar, 3.0, WHITE.with_alpha(28));
        if part > 0.0 { ui.c.fill_rrect(Rect::new(bar.x, bar.y, (bar.w * part).max(6.0), bar.h), 3.0, ui.t.main()); }
        let told = if all != PERCENT { format!("{} / {} MB", done / 1_000_000, all.div_ceil(1_000_000)) } else { left(work, part).unwrap_or_default() };
        ui.c.text_right(Font::new(13), bar.right(), r.y + 2.0, ui.t.text_dim, &told);
        let down = ui.down(b, &act(Hit::Stop));
        let hover = ui.hit(b, act(Hit::Stop), "");
        dialog::button(ui, b, name, false, hover, down, false);
        if let Some(back) = back {
            let down = ui.down(back, &act(Hit::Close));
            let hover = ui.hit(back, act(Hit::Close), tr("It goes on by itself; the tracks appear when they are ready."));
            dialog::button(ui, back, "Back to the song", true, hover, down, false);
        }
    }
}

/// The time that is left, once there is something to reckon it by.
fn left(work: &Work, part: f32) -> Option<String> {
    let passed = work.begun?.elapsed().as_secs_f32();
    if part < 0.03 || passed < 3.0 || part >= 1.0 { return None; }
    let seconds = (passed * (1.0 - part) / part).ceil() as u32;
    Some(format!("-{}:{:02}", seconds / 60, seconds % 60))
}

#[cfg(test)]
impl Form {
    pub fn bar(&self) -> (u64, u64) { self.work.as_ref().expect("it works").bar }

    /// Everything where it belongs, without the way there.
    pub fn settle(&mut self) { while self.glide(0.1) {} }

    /// How much of the song a stem is open.
    pub fn opened(&self, stem: Stem) -> f32 { self.front(*stem_engine::road(stem).last().unwrap()) / (1.0 + EDGE) }

    /// A song that looks like one, divided as far as this by the first network, by that of the voices and by that of the instruments.
    pub fn example(&mut self, first: f32, voices: f32, instruments: f32) {
        let swing = |k: usize, a: f32, b: f32| (0.5 + 0.5 * (k as f32 * a).sin()) * (0.6 + 0.4 * (k as f32 * b).sin());
        let wave = |stem: Stem, k: usize| -> f32 {
            let t = k as f32 / FINE as f32;
            match stem {
                Stem::Drums => if t < 0.08 { 0.0 } else if k % 8 < 2 { 0.75 } else { 0.22 * swing(k, 1.3, 0.4) },
                Stem::Bass => if t < 0.08 { 0.0 } else { 0.42 * swing(k / 4, 1.9, 0.9) + 0.1 },
                Stem::Vocals => if (0.12..0.36).contains(&t) || (0.44..0.94).contains(&t) { 0.62 * swing(k, 0.33, 0.07) } else { 0.0 },
                Stem::Lead => if (0.12..0.36).contains(&t) || (0.44..0.94).contains(&t) { 0.58 * swing(k, 0.33, 0.07) } else { 0.0 },
                Stem::Backing => if (0.28..0.36).contains(&t) || (0.60..0.94).contains(&t) { 0.34 * swing(k, 0.21, 0.05) } else { 0.0 },
                Stem::Guitar => 0.3 * swing(k, 0.5, 0.02),
                Stem::Piano => 0.26 * swing(k, 0.8, 0.03),
                _ => 0.38 * swing(k, 0.12, 0.6) + 0.08,
            }
        };
        self.song = (0..FINE).map(|k| [Stem::Drums, Stem::Bass, Stem::Vocals, Stem::Other].into_iter().map(|s| wave(s, k).powi(2)).sum::<f32>().sqrt()).collect();
        for (pass, far, stems) in [(0, first, &[Stem::Drums, Stem::Bass, Stem::Vocals, Stem::Other][..]), (1, voices, &[Stem::Lead, Stem::Backing]), (2, instruments, &[Stem::Guitar, Stem::Piano, Stem::Other])] {
            let many = (far * FINE as f32) as usize;
            if many > 0 { for stem in stems { self.hear(Progress::Heard(pass, *stem, 0, (0..many).map(|k| wave(*stem, k)).collect())); } }
        }
        if first > 0.0 { self.hear(Progress::Separating(0.2 * first + 0.6 * voices + 0.2 * instruments)); }
        self.coming = None;
        self.settle();
    }
}
