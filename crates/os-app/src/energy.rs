// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! Draw the energy. One has a loop, and a loop is not a song yet. A line is drawn from the beginning of the song to its end,
//! high where it should be full, and the tracks of the loop come in and go out to follow it (`os_energy`). Nothing is added
//! to what was played: it is only taken away and brought back. The result lies in the Playlist, one step to undo, and every
//! part of it can be moved by hand.

use std::cell::Cell;

use os_energy::{Part, PartKind, Plan, Rules, SectionKind};
use os_model::{Clip, ClipSource, Pattern, TimeMarker};
use os_ui::{Color, Font, Rect};

use crate::{
    app::{Action, App, State, Ui},
    dialog::{Answer, Body, DHit, Modal, Reply},
    history::{self, Snap},
    patterns,
    playlist::{self, PickKind},
    prefs::language::Language,
    views::dialog,
};

/// What it is called in the menus.
pub(crate) const LABEL: &str = "Draw the energy…";
/// So many tracks at most take part: more than the plan can weigh against each other would not be heard either.
const MOST: usize = 12;
/// A loop is so many bars at most.
const LOOP: u32 = 16;

/// One track of the loop.
struct Row {
    track: u16,
    name: String,
    color: Color,
    part: Part,
    /// What it plays in the loop, cut at its edges. Of a pattern that several instruments share, only this channel's notes.
    clips: Vec<Clip>,
    channel: Option<u16>,
}

/// The loop that becomes a song.
struct Loop {
    from: u32,
    bar: u32,
    bars: u32,
    rows: Vec<Row>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hit {
    /// A song of so many half minutes.
    Long(u8),
    Shape(Shape),
    Field,
    Apply,
}

/// Lines to begin with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shape { Song, Club, Rise, Waves }

const SHAPES: [(Shape, &str); 4] = [(Shape::Song, "Song"), (Shape::Club, "Club"), (Shape::Rise, "Rise"), (Shape::Waves, "Waves")];

pub(crate) struct Form {
    of: Option<Loop>,
    /// Half minutes.
    long: u8,
    bars: u32,
    /// The energy of every bar, from 0 to 1.
    line: Vec<f32>,
    plan: Option<Plan>,
    status: String,
    field: Cell<Rect>,
    /// Where the pencil was last, while it draws: the bar and the height.
    pencil: Option<(f32, f32)>,
}

impl Shape {
    /// The line over `bars` bars.
    fn line(self, bars: u32) -> Vec<f32> {
        // So many parts of the whole, and how full each of them is at its beginning and end.
        let steps: &[(f32, f32, f32)] = match self {
            Shape::Song => &[(1.0, 0.18, 0.22), (2.0, 0.50, 0.55), (1.0, 0.62, 0.72), (2.0, 1.0, 1.0), (2.0, 0.52, 0.60), (2.0, 1.0, 1.0), (1.0, 0.30, 0.45), (2.0, 1.0, 1.0), (1.0, 0.20, 0.10)],
            Shape::Club => &[(2.0, 0.15, 0.40), (2.0, 0.45, 0.70), (3.0, 1.0, 1.0), (1.5, 0.15, 0.20), (1.5, 0.35, 0.75), (3.0, 1.0, 1.0), (2.0, 0.55, 0.15)],
            Shape::Rise => &[(1.0, 0.08, 1.0)],
            Shape::Waves => &[(1.0, 0.15, 0.55), (1.0, 0.75, 0.75), (1.0, 0.55, 0.25), (1.0, 0.25, 0.70), (1.0, 1.0, 1.0), (1.0, 0.60, 0.20), (1.0, 0.45, 0.80), (1.0, 1.0, 1.0), (1.0, 0.5, 0.1)],
        };
        let whole: f32 = steps.iter().map(|s| s.0).sum();
        // The edges of the parts lie on four bars, where tracks may come and go.
        let mut out = Vec::with_capacity(bars as usize);
        let mut done = 0.0;
        for (long, from, to) in steps {
            let (a, b) = ((done / whole * bars as f32 / 4.0).round() * 4.0, ((done + long) / whole * bars as f32 / 4.0).round() * 4.0);
            for bar in a as u32..(b as u32).min(bars) { out.push(from + (to - from) * (bar as f32 + 0.5 - a) / (b - a)); }
            done += long;
        }
        out.resize(bars as usize, steps[steps.len() - 1].2);
        out
    }
}

/// What a name says about a track: what it is, and how much it weighs.
fn kind(name: &str) -> (PartKind, f32) {
    match crate::mix_lens::rank(name) {
        0 => (PartKind::Voice, 0.9),
        1..=3 => (PartKind::Drums, 1.0),
        4 => (PartKind::Melody, 0.7),
        5 => (PartKind::Bass, 0.8),
        7 => (PartKind::Extra, 0.35),
        _ => (PartKind::Chords, 0.55),
    }
}

/// How much of every bar of the loop its clips fill.
fn busy(clips: &[Clip], from: u32, bar: u32, bars: u32) -> Vec<f32> {
    (0..bars).map(|k| {
        let (a, b) = (from + k * bar, from + (k + 1) * bar);
        let filled: u32 = clips.iter().map(|c| c.end().min(b).saturating_sub(c.position.max(a))).sum();
        (filled as f32 / bar as f32).clamp(0.0, 1.0)
    }).collect()
}

/// A clip as it is between two moments of the song; `None` where it is not.
fn between(s: &State, c: &Clip, from: u32, to: u32) -> Option<Clip> {
    if c.end() <= from || c.position >= to { return None; }
    let mut c = c.clone();
    if c.position < from { c = playlist::split_placements(s, &c, from).1; }
    if c.end() > to { c = playlist::split_placements(s, &c, to).0; }
    Some(c)
}

/// The loop of the song: what the loop markers hold, or the first bars that play.
fn find(s: &State) -> Result<Loop, String> {
    let bar = s.project.bar_ticks();
    let heard: Vec<&Clip> = playlist::clips(s).iter().filter(|c| !c.muted && c.length > 0 && playlist::track_on(s, c.track) && playlist::source_kind(s, c.source) != PickKind::Automation).collect();
    let (Some(first), Some(end)) = (heard.iter().map(|c| c.position).min(), heard.iter().map(|c| c.end()).max()) else {
        return Err("Put a loop into the Playlist first: a few bars that you like.".into());
    };
    let (from, to) = match s.project.playlist_loop.map(|(a, b)| (a.min(b), a.max(b))).filter(|(a, b)| b - a >= bar && heard.iter().any(|c| c.position < *b && c.end() > *a)) {
        Some(held) => held,
        None => (first / bar * bar, end),
    };
    let bars = (to - from).div_ceil(bar).clamp(1, LOOP);
    let to = from + bars * bar;
    let mut rows: Vec<Row> = Vec::new();
    let mut tracks: Vec<u16> = heard.iter().filter(|c| c.position < to && c.end() > from).map(|c| c.track).collect();
    tracks.sort_unstable();
    tracks.dedup();
    for track in tracks {
        let clips: Vec<Clip> = heard.iter().filter(|c| c.track == track).filter_map(|c| between(s, c, from, to)).collect();
        let own = playlist::track_info(s, track).and_then(|t| t.color);
        let tint = own.or_else(|| clips.iter().find_map(|c| match c.source { ClipSource::Pattern(n) => s.project.pattern(n).and_then(|p| p.color), _ => playlist::clip_tint(s, c.source) }))
            .map_or(Color::rgb(crate::new_tracks::TINTS[rows.len() % crate::new_tracks::TINTS.len()]), |c| Color::rgb(u32::from(c.r) << 16 | u32::from(c.g) << 8 | u32::from(c.b)));
        // A whole beat in one pattern is as many tracks as it has instruments.
        let sharing = channels(s, &clips);
        if sharing.len() > 1 {
            for (k, channel) in sharing.into_iter().enumerate() {
                let Some(row) = s.project.channels.iter().position(|c| c.index == channel) else { continue };
                let name = crate::rack::channel_name(s, row);
                let clips: Vec<Clip> = clips.iter().filter(|c| matches!(c.source, ClipSource::Pattern(n) if plays(s, n, channel))).cloned().collect();
                let (kind, weight) = kind(&name);
                rows.push(Row { track, name, color: tint.mix(Color::rgb([0xffffff, 0x000000][k % 2]), 0.10 * (k % 5) as f32), part: Part::new(kind, weight, busy(&clips, from, bar, bars)), clips, channel: Some(channel) });
            }
            continue;
        }
        let mut name = playlist::track_name_for_edit(s, track);
        // A track without a name of its own is called after what lies on it.
        if name == format!("Track {}", track + 1) { if let Some(c) = clips.first() { name = playlist::clip_name(s, c).into_owned(); } }
        let (kind, weight) = kind(&name);
        rows.push(Row { track, name, color: tint, part: Part::new(kind, weight, busy(&clips, from, bar, bars)), clips, channel: None });
    }
    if rows.len() < 2 { return Err("It takes two tracks at least: one comes in while the other plays.".into()); }
    rows.truncate(MOST);
    Ok(Loop { from, bar, bars, rows })
}

/// The channels that play in the patterns of some clips.
fn channels(s: &State, clips: &[Clip]) -> Vec<u16> {
    let mut out: Vec<u16> = clips.iter().filter_map(|c| match c.source { ClipSource::Pattern(n) => s.project.pattern(n), _ => None }).flat_map(|p| p.notes.iter().map(|n| n.channel)).collect();
    out.sort_unstable();
    out.dedup();
    out
}

fn plays(s: &State, pattern: u16, channel: u16) -> bool { s.project.pattern(pattern).is_some_and(|p| p.notes.iter().any(|n| n.channel == channel)) }

impl Form {
    fn new(s: &State) -> Self {
        let (of, status) = match find(s) { Ok(of) => (Some(of), String::new()), Err(why) => (None, why) };
        let mut form = Form { of, long: 5, bars: 0, line: Vec::new(), plan: None, status, field: Cell::default(), pencil: None };
        form.last(s, 5);
        form.shape(Shape::Song);
        form
    }

    /// A song of so many half minutes: as many bars as fit, in eights. What was drawn is stretched over them.
    fn last(&mut self, s: &State, long: u8) {
        let Some(of) = &self.of else { return };
        let tempo = s.project.tempo_map(s.tempo);
        let seconds = tempo.seconds(f64::from(of.from + of.bar)) - tempo.seconds(f64::from(of.from));
        let bars = ((f64::from(long) * 30.0 / seconds.max(0.1) / 8.0).round() as u32 * 8).clamp(16, 256);
        self.line = (0..bars).map(|k| self.line.get((k as usize * self.line.len()) / bars as usize).copied().unwrap_or(0.5)).collect();
        (self.long, self.bars) = (long, bars);
        self.think();
    }

    fn shape(&mut self, shape: Shape) { self.line = shape.line(self.bars); self.think(); }

    /// Who plays when.
    fn think(&mut self) {
        let Some(of) = &self.of else { return };
        let parts: Vec<Part> = of.rows.iter().map(|r| {
            let once = &r.part.busy;
            Part::new(r.part.kind, r.part.weight, (0..self.bars as usize).map(|k| once[k % once.len()]).collect())
        }).collect();
        self.plan = Some(os_energy::plan(&parts, self.bars, &self.line, Rules { grid: if self.bars > 128 { 8 } else { 4 }, section_bars: 16, ..Rules::default() }));
    }

    /// The pencil goes to a place of the field: what it passes takes its height.
    fn draw(&mut self, x: f32, y: f32) {
        let r = self.field.get();
        if r.w <= 0.0 || self.line.is_empty() { return; }
        let (bar, tall) = (((x - r.x) / r.w * self.bars as f32).clamp(0.0, self.bars as f32 - 0.01), (1.0 - (y - r.y - 8.0) / (r.h - 16.0)).clamp(0.0, 1.0));
        let (from, was) = self.pencil.unwrap_or((bar, tall));
        let (a, b) = (from.min(bar).floor() as usize, from.max(bar).floor() as usize);
        for k in a..=b {
            let t = if (bar - from).abs() < 1e-3 { 1.0 } else { ((k as f32 + 0.5 - from) / (bar - from)).clamp(0.0, 1.0) };
            self.line[k] = was + (tall - was) * t;
        }
        self.pencil = Some((bar, tall));
    }
}

pub(crate) fn open(app: &mut App) {
    if app.modal_open() { return; }
    app.state.playlist.popup = None;
    let form = Form::new(&app.state);
    app.show_form(Body::Energy(Box::new(form)));
}

/// Whether there is a loop that could become a song.
pub(crate) fn has_loop(s: &State) -> bool { find(s).is_ok() }

/// Opens it with the line of another song, whose bars are as full as `line` says.
pub(crate) fn open_like(app: &mut App, line: &[f32]) {
    open(app);
    let Some(f) = form(app).filter(|f| f.of.is_some() && !line.is_empty()) else { return };
    f.bars = (line.len() as u32).div_ceil(8).clamp(2, 32) * 8;
    // Where the other song ends, this one is as full as it was at the last.
    f.line = (0..f.bars as usize).map(|k| line[k.min(line.len() - 1)]).collect();
    f.long = 0;
    f.think();
    app.invalidate();
}

fn form(app: &mut App) -> Option<&mut Form> {
    match &mut app.state.dialogs.last_mut()?.body { Body::Energy(form) => Some(form), _ => None }
}

pub(crate) fn command(app: &mut App, hit: Hit, x: f32, y: f32) {
    if let Hit::Long(long) = hit {
        let Some(mut f) = form(app).map(|f| std::mem::replace(f, Form { of: None, long, bars: 0, line: Vec::new(), plan: None, status: String::new(), field: Cell::default(), pencil: None })) else { return };
        f.last(&app.state, long);
        if let Some(to) = form(app) { *to = f; }
    }
    match hit {
        Hit::Long(_) => {}
        Hit::Shape(shape) => if let Some(f) = form(app) { f.shape(shape) },
        Hit::Field => {
            let Some(f) = form(app) else { return };
            f.pencil = None;
            f.draw(x, y);
            f.think();
            app.drag = Some(crate::app::Drag::Energy);
        }
        Hit::Apply => if let Err(why) = apply(app) { if let Some(f) = form(app) { f.status = why; } },
    }
    app.invalidate();
}

pub(crate) fn drag(app: &mut App, x: f32, y: f32) {
    let Some(f) = form(app) else { return };
    f.draw(x, y);
    f.think();
    app.invalidate();
}

/// The parts of the song: from which bar on, how long, and what they are called by how full they are and what comes next.
/// What is called the same and lies side by side is one.
fn parts(plan: &Plan) -> Vec<(u32, u32, &'static str)> {
    let mut out: Vec<(u32, u32, &'static str)> = Vec::new();
    let all = &plan.sections;
    for (k, section) in all.iter().enumerate() {
        let name = match section.kind {
            SectionKind::Peak => "Chorus",
            _ if k == 0 => "Intro",
            _ if k + 1 == all.len() => "Outro",
            SectionKind::Build if all[k + 1].kind == SectionKind::Peak => "Build",
            SectionKind::Calm => "Break",
            _ => "Verse",
        };
        match out.last_mut() {
            Some(last) if last.2 == name => last.1 += section.bars,
            _ => out.push((section.at, section.bars, name)),
        }
    }
    out
}

/// Lays the song into the Playlist, from where the loop begins: one step to undo.
fn apply(app: &mut App) -> Result<(), String> {
    let Some(f) = form(app) else { return Ok(()) };
    let (Some(of), Some(plan)) = (f.of.take(), f.plan.take()) else { return Err(String::new()) };
    let bars = f.bars;
    let s = &mut app.state;
    playlist::snapshot_as(s, "Draw the energy");
    history::amend_step(s, vec![Snap::Patterns { patterns: s.project.patterns.clone(), current: s.pattern }]);
    let (whole, turn) = (bars * of.bar, of.bars * of.bar);
    // Instruments that shared a pattern and a row get one of their own each.
    let free = playlist::clips(s).iter().map(|c| c.track + 1).max().unwrap_or(0);
    let mut next = free;
    let mut own: Vec<(u16, u16, u16)> = Vec::new();
    let mut laid: Vec<Clip> = Vec::new();
    let mut names: Vec<(u16, String)> = Vec::new();
    let mut taken: Vec<u16> = Vec::new();
    for (k, row) in of.rows.iter().enumerate() {
        let track = if row.channel.is_none() || !taken.contains(&row.track) { row.track } else { next += 1; next - 1 };
        taken.push(row.track);
        if track >= playlist::TRACKS { return Err("There are no Playlist tracks left for the instruments of this pattern.".into()); }
        // A track that is called by its number gets the name of what it plays.
        if row.channel.is_some() || playlist::track_name_for_edit(s, track) == format!("Track {}", track + 1) { names.push((track, row.name.clone())); }
        let clips: Vec<Clip> = row.clips.iter().map(|c| {
            let mut c = c.clone();
            if let (Some(channel), ClipSource::Pattern(n)) = (row.channel, c.source) { c.source = ClipSource::Pattern(alone(s, n, channel, &row.name, &mut own)); }
            c.track = track;
            c
        }).collect();
        for (from, to) in plan.part_spans(k) {
            let (a, b) = (of.from + from * of.bar, of.from + (to * of.bar).min(whole));
            for round in (from / of.bars)..to.div_ceil(of.bars) {
                for c in &clips {
                    let mut c = c.clone();
                    c.position += round * turn;
                    c.id = os_model::Id::NONE;
                    if let Some(c) = between(s, &c, a, b) { laid.push(c); }
                }
            }
        }
    }
    let (from, to) = (of.from, of.from + whole);
    let rows: Vec<u16> = of.rows.iter().map(|r| r.track).collect();
    let held = playlist::arr_mut(s);
    held.clips.retain(|c| !(rows.contains(&c.track) && c.position >= from && c.position < to));
    held.clips.extend(laid);
    held.clips.sort_by_key(|c| c.position);
    held.markers.retain(|m| m.kind != TimeMarker::PLAIN || m.position < from || m.position >= to);
    playlist::clip_ids(s);
    for (track, name) in names { if let Some(t) = playlist::arr_mut(s).tracks.get_mut(usize::from(track)) { t.name = Some(name); } }
    for (at, _, name) in parts(&plan) { playlist::add_marker(s, TimeMarker::new(from + at * of.bar, tr(name))); }
    s.project.playlist_loop = None;
    s.piano.dirty = true;
    s.message = Some(format!("Your loop is a song of {bars} bars now."));
    app.sync_live();
    app.answer(Reply::Button(Answer::Ok));
    Ok(())
}

/// A pattern with only one channel's notes of another, made once.
fn alone(s: &mut State, of: u16, channel: u16, name: &str, made: &mut Vec<(u16, u16, u16)>) -> u16 {
    if let Some(m) = made.iter().find(|m| (m.0, m.1) == (of, channel)) { return m.2; }
    let Some(mut p) = s.project.pattern(of).cloned() else { return of };
    let number = patterns::first_empty(s);
    p.notes.retain(|n| n.channel == channel);
    p.controls.retain(|c| c.channel() == channel);
    (p.number, p.name) = (number, Some(name.to_owned()));
    let long = p.length;
    let slot: &mut Pattern = patterns::pat_mut(s, number);
    *slot = p;
    slot.length = long;
    made.push((of, channel, number));
    number
}

// ------------------------------------------------------------------------------------------------------ the window

fn tr(text: &str) -> &str { Language::current().text(text) }
fn act(hit: Hit) -> Action { Action::Dlg(DHit::Energy(hit)) }
const WHITE: Color = Color::rgb(0xffffff);

/// The line is cold where it is calm, and burns where everything plays.
pub(crate) fn heat(v: f32) -> Color {
    let (cold, warm, hot) = (Color::rgb(0x3f8cff), Color::rgb(0xffb13d), Color::rgb(0xff4b2e));
    if v < 0.5 { cold.mix(warm, 2.0 * v) } else { warm.mix(hot, 2.0 * v - 1.0) }
}

fn choice(ui: &mut Ui, r: Rect, words: &str, on: bool, hit: Hit) {
    let over = ui.hit(r, act(hit), "");
    ui.c.fill_rrect(r, 0.5 * r.h, if on { WHITE.with_alpha(225) } else { WHITE.with_alpha(if over { 42 } else { 18 }) });
    ui.c.text_center(Font::new(13), r, if on { Color::rgb(0x101216) } else { ui.t.text }, words);
}

pub(crate) fn paint(ui: &mut Ui, state: &State, modal: &Modal, form: &Form) {
    let rows = form.of.as_ref().map_or(0, |of| of.rows.len());
    let high = (22.0f32).min(260.0 / rows.max(1) as f32);
    let r = dialog::place(state, modal, (state.screen.0 - 24.0).clamp(560.0, 940.0), if rows == 0 { 190.0 } else { 348.0 + high * rows as f32 });
    dialog::frame(ui, r, "Draw the energy");
    let (x, right) = (r.x + 16.0, r.right() - 16.0);
    let (Some(of), Some(plan)) = (&form.of, &form.plan) else {
        ui.c.text_center(Font::new(16), Rect::new(x, r.cy() - 10.0, right - x, 24.0), ui.t.text, tr(&form.status));
        return;
    };
    // Lines to begin with on the left, and how long the song is on the right.
    let mut at = x + 108.0;
    for (shape, name) in SHAPES {
        let w = ui.c.text_width(Font::new(13), tr(name)) + 26.0;
        choice(ui, Rect::new(at, r.y + 40.0, w, 25.0), tr(name), false, Hit::Shape(shape));
        at += w + 6.0;
    }
    let mut end = right;
    for long in [8u8, 7, 6, 5, 4, 3] {
        let words = format!("{}:{:02}", long / 2, u32::from(long % 2) * 30);
        choice(ui, Rect::new(end - 50.0, r.y + 40.0, 50.0, 25.0), &words, form.long == long, Hit::Long(long));
        end -= 55.0;
    }
    // The line, over the bars of the song.
    let field = Rect::new(x + 108.0, r.y + 76.0, right - x - 108.0, 176.0);
    form.field.set(field);
    ui.hit(field, act(Hit::Field), "");
    ui.c.fill_rect_gradient(field, Color::rgb(0x14171d), Color::rgb(0x0a0c10), 6.0);
    let of_bar = |k: f32| field.x + field.w * k / form.bars as f32;
    let of_line = |v: f32| field.y + 8.0 + (field.h - 16.0) * (1.0 - v);
    for k in (0..form.bars).step_by(4) { ui.c.line(of_bar(k as f32), field.y, of_bar(k as f32), field.bottom(), 1.0, WHITE.with_alpha(if k % 16 == 0 { 30 } else { 11 })); }
    let pts: Vec<(f32, f32)> = std::iter::once((field.x, of_line(form.line[0]))).chain(form.line.iter().enumerate().map(|(k, v)| (of_bar(k as f32 + 0.5), of_line(*v)))).chain(std::iter::once((field.right(), of_line(form.line[form.line.len() - 1])))).collect();
    let mut under = pts.clone();
    under.extend([(field.right(), field.bottom()), (field.x, field.bottom())]);
    let hot = |x: f32| heat(form.line[(((x - field.x) / field.w * form.bars as f32) as usize).min(form.line.len() - 1)]);
    ui.c.fill_polygon_columns(&under, &mut |x| hot(x).with_alpha(64));
    ui.c.polyline_columns(&pts, 7.0, &mut |x| hot(x).with_alpha(60));
    ui.c.polyline_columns(&pts, 2.6, &mut |x| hot(x));
    // What its parts are called.
    for (k, (at, long, name)) in parts(plan).into_iter().enumerate() {
        let (a, b) = (of_bar(at as f32), of_bar((at + long) as f32));
        if k > 0 { ui.c.line(a, field.y, a, field.bottom() + 20.0 + high * rows as f32, 1.0, WHITE.with_alpha(46)); }
        ui.c.text_clip(Font::new(12), a + 5.0, field.bottom() + 3.0, b - a - 6.0, ui.t.text_dim, tr(name));
    }
    // Who plays when.
    let top = field.bottom() + 22.0;
    for (k, row) in of.rows.iter().enumerate() {
        let y = top + k as f32 * high;
        ui.c.text_clip(Font::new(if high < 18.0 { 11 } else { 13 }), x, y + 0.5 * high - 8.0, 100.0, ui.t.text, &row.name);
        for (from, to) in plan.part_spans(k) {
            let q = Rect::new(of_bar(*from as f32) + 1.0, y + 2.0, of_bar(*to as f32) - of_bar(*from as f32) - 2.0, high - 4.0);
            ui.c.fill_rrect(q, 3.0, row.color.with_alpha(215));
            // Every round of the loop.
            for bar in (*from..*to).filter(|b| b % of.bars == 0 && b != from) { let x = of_bar(bar as f32); ui.c.line(x, q.y, x, q.bottom(), 1.0, Color::rgb(0x000000).with_alpha(70)); }
        }
    }
    let (y, go) = (r.bottom() - 42.0, Rect::new(right - 130.0, r.bottom() - 42.0, 130.0, 28.0));
    let down = ui.down(go, &act(Hit::Apply));
    let hover = ui.hit(go, act(Hit::Apply), "");
    dialog::button(ui, go, "Make the song", true, hover, down, false);
    if !form.status.is_empty() { ui.c.text_clip(Font::new(12), x, y + 7.0, go.x - x - 12.0, ui.t.text_dim, tr(&form.status)); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use os_model::Note;

    /// A loop of `bars` bars: a beat of three instruments in one pattern, and a bass, chords and a melody in their own.
    fn studio(bars: u32) -> App {
        let mut app = App::new(None);
        crate::prefs::set_check(&crate::dock::ONE_WINDOW, true);
        app.set_design(os_theme::design::Design::Lemon, false);
        let s = &mut app.state;
        s.project.channels = ["Kick", "Snare", "Hat", "Bass", "Piano", "Lead"].iter().zip(0..).map(|(n, k)| crate::app::sampler_channel(k, n, k + 1)).collect();
        (s.tempo, s.project.tempo) = (120.0, Some(120.0));
        let (bar, beat) = (s.project.bar_ticks(), u32::from(s.project.ppq));
        let mut lay = |n: u16, name: &str, notes: &[(u16, u32)]| {
            let p = patterns::pat_mut(s, n);
            (p.name, p.length) = (Some(name.to_owned()), Some(bars * bar));
            p.notes = notes.iter().map(|(channel, at)| Note { position: at * beat / 2, channel: *channel, ..Note::step(0, 0) }).collect();
            playlist::arr_mut(s).clips.push(Clip::new(0, bars * bar, n - 1, ClipSource::Pattern(n)));
        };
        let eighths = 8 * bars;
        lay(1, "Beat", &(0..eighths).flat_map(|k| [(k % 4 == 0).then_some((0, k)), (k % 8 == 4).then_some((1, k)), Some((2, k))].into_iter().flatten()).collect::<Vec<_>>());
        lay(2, "Bass", &[(3, 0), (3, 3), (3, 8)]);
        lay(3, "Piano", &[(4, 0), (4, 8)]);
        lay(4, "Lead", &[(5, 2), (5, 5)]);
        playlist::clip_ids(s);
        app
    }

    fn look(app: &mut App, name: &str) {
        app.state.screen = (1440.0, 900.0);
        let mut canvas = os_ui::Canvas::new(1440, 900, 1.0).unwrap();
        app.invalidate();
        app.paint(&mut canvas, None);
        if let Some(dir) = std::env::var_os("AQUILA_SHOTS") { canvas.pixmap.save_png(std::path::Path::new(&dir).join(name)).unwrap(); }
    }

    /// The song plays what the loop plays, at every moment, and nothing twice. `AQUILA_SHOTS=<dir>` saves the window.
    #[test]
    fn a_line_turns_a_loop_into_a_song() {
        let mut app = studio(4);
        let original = app.state.project.clone();
        assert!(playlist::options_menu(&app.state, 0.0, 0.0).items.iter().any(|i| i.label == "Tools"));
        open(&mut app);
        let f = form(&mut app).unwrap();
        let names: Vec<_> = f.of.as_ref().unwrap().rows.iter().map(|r| r.name.clone()).collect();
        assert_eq!(names, ["Kick", "Snare", "Hat", "Bass", "Piano", "Lead"], "a beat in one pattern is three tracks");
        // Two minutes and a half of bars of two seconds, in eights.
        assert_eq!((f.bars, f.line.len()), (72, 72));
        look(&mut app, "energy-song.png");
        let active = |f: &Form, bar: u32| f.plan.as_ref().unwrap().active_count(bar);
        let f = form(&mut app).unwrap();
        let full = (0..72).find(|b| f.line[*b as usize] == 1.0).unwrap();
        assert!(active(f, full) == 6 && active(f, 0) <= 3, "{} {}", active(f, full), active(f, 0));
        // The pencil takes the middle away.
        let r = f.field.get();
        command(&mut app, Hit::Field, r.x + 0.44 * r.w, r.bottom());
        assert!(matches!(app.drag, Some(crate::app::Drag::Energy)));
        drag(&mut app, r.x + 0.57 * r.w, r.bottom());
        let f = form(&mut app).unwrap();
        assert!(f.line[33..40].iter().all(|v| *v == 0.0) && active(f, 36) <= 2, "{:?}", &f.line[30..44]);
        look(&mut app, "energy-drawn.png");
        for shape in [Shape::Club, Shape::Rise, Shape::Waves] { command(&mut app, Hit::Shape(shape), 0.0, 0.0); let f = form(&mut app).unwrap(); assert_eq!(f.line.len(), 72); assert!(f.plan.as_ref().unwrap().sections.len() >= 3); }
        command(&mut app, Hit::Shape(Shape::Song), 0.0, 0.0);
        command(&mut app, Hit::Long(6), 0.0, 0.0);
        let f = form(&mut app).unwrap();
        let (bars, plan) = (f.bars, f.plan.clone().unwrap());
        assert_eq!(bars, 88);
        command(&mut app, Hit::Apply, 0.0, 0.0);
        assert!(!app.modal_open());
        look(&mut app, "energy-playlist.png");
        let s = &app.state;
        let bar = s.project.bar_ticks();
        let clips = playlist::clips(s);
        assert_eq!(clips.iter().map(|c| c.end()).max(), Some(bars * bar));
        // Every row holds one of them and is heard exactly when the plan says so, with the loop going round below it.
        let rows = [0u16, 4, 5, 1, 2, 3];
        for (k, row) in rows.iter().enumerate() {
            for b in 0..bars {
                let at = b * bar + bar / 2;
                let here: Vec<&Clip> = clips.iter().filter(|c| c.track == *row && c.position <= at && c.end() > at).collect();
                assert_eq!(here.len(), usize::from(plan.active_at(k as u32, b)), "{} in bar {b}", names[k]);
                if let Some(c) = here.first() { assert!((playlist::clip_source_at(s, c, f64::from(at)) - f64::from(b % 4 * bar + bar / 2)).abs() < 1.0, "{} in bar {b}", names[k]); }
            }
        }
        // The three of the beat have a pattern each now, with their notes and no others; the beat is as it was.
        let beat = original.pattern(1).unwrap();
        assert_eq!(s.project.pattern(1).unwrap().notes, beat.notes);
        for (k, row) in rows[..3].iter().enumerate() {
            let c = clips.iter().find(|c| c.track == *row).unwrap();
            let ClipSource::Pattern(n) = c.source else { panic!() };
            let p = s.project.pattern(n).unwrap();
            assert!(n > 4 && p.notes == beat.notes.iter().filter(|n| n.channel == k as u16).cloned().collect::<Vec<_>>(), "{}", names[k]);
        }
        let marks: Vec<&str> = playlist::markers(s).iter().map(|m| m.name.as_str()).collect();
        assert!(marks[0] == "Intro" && marks.contains(&"Chorus") && marks.contains(&"Verse") && marks.last() == Some(&"Outro"), "{marks:?}");
        assert!(history::undo(&mut app.state).is_some());
        assert_eq!(app.state.project, original, "one step back");
    }

    /// Where the tracks change is every four bars; a loop of three is cut there, and goes on where it was.
    #[test]
    fn a_loop_of_three_bars_goes_on_where_it_was() {
        let mut app = studio(3);
        open(&mut app);
        command(&mut app, Hit::Shape(Shape::Waves), 0.0, 0.0);
        command(&mut app, Hit::Apply, 0.0, 0.0);
        let s = &app.state;
        let bar = s.project.bar_ticks();
        for c in playlist::clips(s) {
            for at in [c.position + 1, c.end() - 1] { assert!((playlist::clip_source_at(s, c, f64::from(at)) - f64::from(at % (3 * bar))).abs() < 1.0, "{} at {at}", c.track); }
        }
        // Somebody without a loop is told what is missing.
        let mut app = App::new(None);
        app.start_no_tracks();
        open(&mut app);
        assert!(form(&mut app).unwrap().status.contains("loop"));
        look(&mut app, "energy-empty.png");
    }
}
