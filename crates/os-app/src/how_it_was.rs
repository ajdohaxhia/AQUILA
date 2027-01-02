// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! Hear how it was. While one works on a song AQUILA keeps copies of it (`crate::backup`). Here they stand one beside the other,
//! from the oldest to the song as it is now. The same bars of each are played out of sight, by instruments of their own, and
//! made equally loud; then one goes from one to another without losing the place (`crate::aside`). What was better comes back:
//! all of it, or one track beside the one of today.

use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc::{self, Receiver, TryRecvError}};
use std::time::{Duration, Instant};

use chrono::{Datelike, NaiveDate, NaiveDateTime, Timelike};
use os_engine::Sample;
use os_model::{Channel, Clip, ClipSource, Id, MixerTrack, Project};
use os_session::project_io;
use os_ui::{Color, Font, Rect};

use crate::{
    app::{Action, App, State, Ui},
    aside::aside,
    backup,
    dialog::{Answer, Body, DHit, Modal, Reply},
    out_of_sight::{self, Heard, Known, Work},
    prefs::language::Language,
    start_studio::Look,
    views::dialog,
};

/// What it is called in the menus.
pub(crate) const LABEL: &str = "Hear how it was…";
/// So many at most, the song as it is now among them.
const MANY: usize = 12;
/// The bars that are heard last so many seconds at most.
const LONGEST: f64 = 13.0;
/// How long the pointer rests on a moment before it is heard.
const REST: Duration = Duration::from_millis(110);

/// A track that was another one then.
#[derive(Clone, Debug, PartialEq)]
struct Change {
    /// Where it was then, and where its like is now.
    row: Option<u16>,
    now: Option<u16>,
    name: String,
    color: Color,
    what: Vec<&'static str>,
}

/// The song at one time; without a time it is now.
struct Moment {
    when: Option<NaiveDateTime>,
    path: PathBuf,
    project: Arc<Project>,
    look: Look,
    changes: Vec<Change>,
    heard: Heard,
    /// Plug-ins that are not here: what is heard is not quite what it was.
    missing: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hit {
    Moment(usize),
    Play,
    /// One track of that time comes back, beside the one of today.
    Back(usize),
    /// The whole song is as it was then.
    All,
}

pub(crate) struct Form {
    moments: Vec<Moment>,
    chosen: usize,
    over: Option<(usize, Instant)>,
    span: (u64, u64),
    bars: (u32, u32),
    coming: Option<Receiver<Vec<Moment>>>,
    work: Option<(usize, Work)>,
    /// How loud all of them are, in LUFS: that of the first that was heard.
    loud: Option<f64>,
    rate: u32,
    playing: bool,
    status: String,
    /// The song as it is now, in a file of its own while the window is open.
    here: PathBuf,
}

impl Drop for Form { fn drop(&mut self) { let _ = std::fs::remove_file(&self.here); } }

thread_local!(static CLOSED: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) });

fn tr(text: &str) -> &str { Language::current().text(text) }
fn act(hit: Hit) -> Action { Action::Dlg(DHit::HowItWas(hit)) }
const WHITE: Color = Color::rgb(0xffffff);

// ------------------------------------------------------------------------------------------------ the moments there are

/// The copies of a song in some folders, the newest first: when, and where.
fn copies(dirs: &[PathBuf], name: &str) -> Vec<(NaiveDateTime, PathBuf)> {
    let mut all: Vec<(NaiveDateTime, PathBuf)> = dirs.iter().filter_map(|d| std::fs::read_dir(d).ok()).flatten().flatten().filter_map(|e| {
        let file = e.file_name();
        let (y, m, d, h, min) = ["autosaved", "overwritten"].iter().find_map(|what| backup::saved_at(file.to_str()?, name, what))?;
        Some((NaiveDate::from_ymd_opt(y as i32, m, d)?.and_hms_opt(h, min, 0)?, e.path()))
    }).collect();
    all.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    all
}

/// Those that are worth a look: close together in the last hour, further and further apart before that.
fn spread(all: Vec<(NaiveDateTime, PathBuf)>, now: NaiveDateTime, most: usize) -> Vec<(NaiveDateTime, PathBuf)> {
    let mut out: Vec<(NaiveDateTime, PathBuf)> = Vec::new();
    for (when, path) in all {
        let ago = (now - when).num_minutes();
        let apart = match ago { ..60 => 4, 60..360 => 25, 360..1_440 => 90, 1_440..10_080 => 480, _ => 1_440 };
        if out.last().is_none_or(|(last, _)| (*last - when).num_minutes() >= apart) { out.push((when, path)); }
        if out.len() >= most { break; }
    }
    out
}

/// Whether two files hold the same song: one that was begun at another moment is another song of the same name.
fn same_song(a: &Project, b: &Project) -> bool {
    match (&a.work_time, &b.work_time) { (Some(a), Some(b)) => (a.started - b.started).abs() < 1.0 / 86_400.0, _ => true }
}

/// Reads the song as it is now and as it was, the oldest first. What sounds like the one after it is left out.
fn read(here: PathBuf, copies: Vec<(NaiveDateTime, PathBuf)>) -> Vec<Moment> {
    let open = |path: &Path| std::panic::catch_unwind(|| project_io::read(path).ok().map(|(_, p, _)| p)).ok().flatten();
    let Some(now) = open(&here).map(Arc::new) else { return Vec::new() };
    let moment = |when, path, project: Arc<Project>, changes| Moment { when, path, look: Look::of(&project), project, changes, heard: Heard::NotYet, missing: Vec::new() };
    let mut out = vec![moment(None, here, now.clone(), Vec::new())];
    for (when, path) in copies {
        if out.len() >= MANY { break; }
        let Some(then) = open(&path).filter(|p| same_song(p, &now)).map(Arc::new) else { continue };
        if same_sound(&then, &out[out.len() - 1].project) { continue; }
        let changes = changes(&then, &now);
        out.push(moment(Some(when), path, then, changes));
    }
    out.reverse();
    out
}

// --------------------------------------------------------------------------------------------- what was another one then

/// Where the song ends, in ticks.
pub(crate) fn end(p: &Project) -> f32 { clips(p).iter().map(|c| c.position.saturating_add(c.length)).max().unwrap_or(0).max(1) as f32 }

fn clips(p: &Project) -> &[Clip] { p.arrangement().map_or(&[], |a| a.clips.as_slice()) }

/// A channel or an insert without what only says where it stands and how it looks.
fn sound(c: &Channel) -> Channel {
    Channel { id: Id::NONE, index: 0, name: None, color: None, lemon_icon: None, mixer_track: 0, volume: 0.0, pan: 0.0, enabled: true, rack: Default::default(), layer_children: Vec::new(), ..c.clone() }
}

fn strip(m: &MixerTrack) -> (Vec<Option<(String, Vec<u8>)>>, Vec<bool>, Vec<u32>) {
    let on: Vec<bool> = m.slots.iter().zip(&m.slot_on).map(|(s, on)| s.is_some() && *on).collect();
    (m.slots.iter().map(|s| s.as_ref().map(|s| (s.name.clone(), s.state.clone()))).collect(), on, m.slots.iter().zip(&m.slot_mix).map(|(s, mix)| if s.is_some() { (*mix as f32).to_bits() } else { 0 }).collect())
}

/// The channels that play on a track, by their identity.
fn players(p: &Project, row: u16) -> Vec<&Channel> {
    let mut ids: Vec<u16> = clips(p).iter().filter(|c| c.track == row && !c.muted).flat_map(|c| match c.source {
        ClipSource::Channel(k) => vec![k],
        ClipSource::Pattern(n) => p.pattern(n).map_or_else(Vec::new, |q| q.notes.iter().map(|n| n.channel).collect()),
    }).collect();
    ids.sort_unstable();
    ids.dedup();
    ids.into_iter().filter_map(|k| p.channel(k)).collect()
}

/// The same channel in another version: by its identity, or where files have none, by its place and its name.
fn like<'a>(c: &Channel, p: &'a Project) -> Option<&'a Channel> {
    p.channels.iter().find(|d| d.id == c.id && c.id != Id::NONE).or_else(|| p.channels.iter().find(|d| d.index == c.index && d.name == c.name))
}

/// What a clip plays, in words that hold in every version: the name of an identity, not a place in a list.
fn source(p: &Project, c: &Clip) -> (u8, String) {
    match c.source {
        ClipSource::Pattern(n) => (0, n.to_string()),
        ClipSource::Channel(k) => p.channel(k).map_or((2, k.to_string()), |ch| if ch.id == Id::NONE { (2, k.to_string()) } else { (1, format!("{:?}", ch.id)) }),
    }
}

fn rows(p: &Project) -> Vec<u16> {
    let mut rows: Vec<u16> = clips(p).iter().filter(|c| !c.muted).map(|c| c.track).collect();
    rows.sort_unstable();
    rows.dedup();
    rows
}

/// Where the track `row` of `a` is in `b`: the one that plays most of the same things.
fn same_row(a: &Project, row: u16, b: &Project) -> Option<u16> {
    let plays: Vec<_> = clips(a).iter().filter(|c| c.track == row && !c.muted).map(|c| source(a, c)).collect();
    let shared = |r: u16| clips(b).iter().filter(|c| c.track == r && !c.muted && plays.contains(&source(b, c))).count();
    rows(b).into_iter().map(|r| (shared(r), r == row, r)).filter(|s| s.0 > 0).max_by_key(|s| (s.0, s.1)).map(|s| s.2)
}

/// What a track is called, and its colour, as in the picture of its song.
fn track_name(p: &Project, row: u16) -> (String, Color) {
    let of = |c: os_model::Rgb| Color::rgb(u32::from(c.r) << 16 | u32::from(c.g) << 8 | u32::from(c.b));
    let track = p.arrangement().and_then(|a| a.tracks.get(usize::from(row)));
    let first = clips(p).iter().find(|c| c.track == row && !c.muted);
    let played = players(p, row);
    let own = track.and_then(|t| t.name.clone()).filter(|n| !n.trim().is_empty());
    let pattern = first.and_then(|c| match c.source { ClipSource::Pattern(n) => p.pattern(n), _ => None });
    let name = own.or_else(|| (played.len() == 1).then(|| played[0].name.clone()).flatten()).or_else(|| pattern.and_then(|q| q.name.clone()))
        .or_else(|| played.first().and_then(|c| c.name.clone())).unwrap_or_else(|| format!("{} {}", tr("Track"), row + 1));
    let ink = first.and_then(|c| c.color).or_else(|| track.and_then(|t| t.color)).or_else(|| pattern.and_then(|q| q.color)).or_else(|| first.and_then(|c| match c.source { ClipSource::Channel(k) => p.channel(k)?.color, _ => None }));
    (name, ink.map_or_else(|| Look::tint(rows(p).iter().position(|r| *r == row).unwrap_or(0)), of))
}

/// What every track was then that it is not now.
fn changes(then: &Project, now: &Project) -> Vec<Change> {
    let mut out = Vec::new();
    let mut met = Vec::new();
    for row in rows(then) {
        let (name, color) = track_name(then, row);
        let Some(there) = same_row(then, row, now) else {
            out.push(Change { row: Some(row), now: None, name, color, what: vec!["Gone since then"] });
            continue;
        };
        met.push(there);
        let mut what = Vec::new();
        let laid = |p: &Project, r: u16| {
            let mut all: Vec<_> = clips(p).iter().filter(|c| c.track == r && !c.muted).map(|c| (c.position, c.length, source(p, c), c.window.map(|w| (w.0.to_bits(), w.1.to_bits())), c.pattern_speed.to_bits())).collect();
            all.sort_unstable();
            all
        };
        if laid(then, row) != laid(now, there) { what.push("Arranged another way"); }
        let notes = |p: &Project, r: u16| {
            let mut numbers: Vec<u16> = clips(p).iter().filter(|c| c.track == r && !c.muted).filter_map(|c| match c.source { ClipSource::Pattern(n) => Some(n), _ => None }).collect();
            numbers.sort_unstable();
            numbers.dedup();
            numbers.into_iter().filter_map(|n| p.pattern(n)).map(|q| {
                let mut all: Vec<_> = q.notes.iter().map(|n| (n.position, n.length, n.key, n.velocity, p.channel(n.channel).map(|c| format!("{:?}{:?}", c.id, c.name)))).collect();
                all.sort_unstable();
                (q.number, all)
            }).collect::<Vec<_>>()
        };
        if notes(then, row) != notes(now, there) { what.push("Other notes"); }
        let (mut other, mut chain, mut up) = (false, false, 0.0f64);
        for a in players(then, row) {
            let Some(b) = like(a, now) else { other = true; continue };
            other |= sound(a) != sound(b);
            let of = |p: &Project, c: &Channel| p.mixer.iter().find(|m| m.index == c.mixer_track && m.index != 0).cloned();
            if let (Some(x), Some(y)) = (of(then, a), of(now, b)) {
                chain |= strip(&x) != strip(&y);
                let level = |m: &MixerTrack, c: &Channel| m.volume.unwrap_or(0.8) * c.volume;
                let step = level(&x, a) - level(&y, b);
                if step.abs() > up.abs() { up = step; }
            }
        }
        if other { what.push("Another sound"); }
        if chain { what.push("Other effects"); }
        if up > 0.01 { what.push("Louder"); } else if up < -0.01 { what.push("Quieter"); }
        if !what.is_empty() { out.push(Change { row: Some(row), now: Some(there), name, color, what }); }
    }
    for row in rows(now).into_iter().filter(|r| !met.contains(r)) {
        let (name, color) = track_name(now, row);
        out.push(Change { row: None, now: Some(row), name, color, what: vec!["Not there yet"] });
    }
    let master = |p: &Project| p.mixer.iter().find(|m| m.index == 0).map(|m| (strip(m), m.volume.map(f64::to_bits)));
    if master(then) != master(now) { out.push(Change { row: None, now: None, name: "Master".into(), color: Color::rgb(0x9aa0aa), what: vec!["Other effects"] }); }
    out
}

/// Whether two versions play the same: the same tracks in the same way, at the same speed.
fn same_sound(a: &Project, b: &Project) -> bool { a.tempo == b.tempo && changes(a, b).is_empty() && changes(b, a).is_empty() }

// ---------------------------------------------------------------------------------------------------------- the window

pub(crate) fn open(app: &mut App) {
    if app.modal_open() { return; }
    app.state.playlist.popup = None;
    app.act(Action::Stop);
    if let Err(why) = begin(app) { app.say(tr(&why).to_owned()); }
    app.invalidate();
}

fn begin(app: &mut App) -> Result<(), String> {
    if app.loading() || app.state.rec.recording() || app.audio_rec.is_some() { return Err("Wait until the song is open and nothing is recorded.".into()); }
    let span = crate::mix_lens::passage(&app.state.project, LONGEST)?;
    let here = std::env::temp_dir().join(format!("aquila-now-{}-{}.{}", std::process::id(), chrono::Local::now().timestamp_millis(), crate::project_files::EXT));
    app.save_copy(here.clone()).unwrap_or_else(|| Err("Wait until the song is open and nothing is recorded.".into()))?;
    let path = app.state.path.clone();
    let name = backup::project_name(path.as_deref());
    let mut dirs: Vec<PathBuf> = crate::data_folder::backup_folder(&app.state, path.as_deref()).into_iter().collect();
    dirs.extend(backup::folder().filter(|d| !dirs.contains(d)));
    let found = spread(copies(&dirs, &name), chrono::Local::now().naive_local(), 3 * MANY);
    let (send, coming) = mpsc::channel();
    let read_here = here.clone();
    std::thread::spawn(move || { let _ = send.send(read(read_here, found)); os_clap::wake(); });
    let bar = u64::from(app.state.project.bar_ticks());
    let bars = ((span.0 / bar) as u32 + 1, span.1.div_ceil(bar) as u32);
    let rate = crate::transport::Transport::device_rate().unwrap_or(44_100);
    aside().forget();
    aside().sweep();
    app.show_form(Body::HowItWas(Box::new(Form {
        moments: Vec::new(), chosen: 0, over: None, span, bars, coming: Some(coming), work: None, loud: None, rate, playing: false, status: String::new(), here,
    })));
    Ok(())
}

fn form(app: &mut App) -> Option<&mut Form> {
    match &mut app.state.dialogs.last_mut()?.body { Body::HowItWas(form) => Some(form), _ => None }
}

/// Whether the window is open: the sound device stays open for it.
pub(crate) fn is_open(s: &State) -> bool { s.dialogs.iter().any(|d| matches!(d.body, Body::HowItWas(_))) }

pub(crate) fn tick(app: &mut App) {
    if !is_open(&app.state) {
        // Nothing is left behind once the last of it was heard, also by a device that is closed.
        if let Some(closed) = CLOSED.get() {
            if closed.elapsed() > Duration::from_millis(700) { aside().forget(); }
            if aside().sweep() { CLOSED.set(None); }
        }
        return;
    }
    // What the pointer rests on is heard, as long as anything is.
    let pointer = app.hits.iter().rev().find(|h| h.rect.contains(app.mouse.0, app.mouse.1)).and_then(|h| match h.action { Action::Dlg(DHit::HowItWas(Hit::Moment(k))) => Some(k), _ => None });
    let begins = form(app).is_some_and(|f| f.work.is_none() && f.next().is_some());
    let known = begins.then(|| out_of_sight::known(app));
    let changed = form(app).is_some_and(|f| f.tick(pointer, known));
    if changed || form(app).is_some_and(|f| f.playing || f.work.is_some()) { app.invalidate(); }
}

pub(crate) fn closed(app: &mut App, mut form: Box<Form>) {
    aside().hear(None, form.rate);
    CLOSED.set(Some(Instant::now()));
    if let Some((_, work)) = form.work.take() { work.leave(); }
    app.invalidate();
}

impl Form {
    fn tick(&mut self, pointer: Option<usize>, known: Option<Known>) -> bool {
        let mut news = false;
        if let Some(coming) = &self.coming {
            match coming.try_recv() {
                Ok(moments) => {
                    self.chosen = moments.len().saturating_sub(1);
                    (self.moments, self.coming, news) = (moments, None, true);
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => (self.coming, news) = (None, true),
            }
        }
        if let Some((of, work)) = &mut self.work {
            if let Some(done) = work.step(self.span, self.rate) {
                let of = *of;
                self.moments[of].missing = work.missing();
                self.work = None;
                self.heard(of, done);
                news = true;
            }
        } else if let (Some(next), Some(known)) = (self.next(), known) {
            match Work::begin(out_of_sight::From::File(&self.moments[next].path), self.rate, known) {
                Ok(work) => self.work = Some((next, work)),
                Err(why) => self.moments[next].heard = Heard::Failed(why),
            }
            news = true;
        }
        self.over = match (pointer, self.over) { (Some(k), Some(o)) if o.0 == k => Some(o), (Some(k), _) => Some((k, Instant::now())), _ => None };
        let want = if self.playing { Some(self.over.filter(|o| o.1.elapsed() >= REST && self.ready(o.0)).map_or(self.chosen, |o| o.0)).filter(|k| self.ready(*k)) } else { None };
        if want != aside().heard() { aside().hear(want, self.rate); news = true; }
        news
    }

    fn ready(&self, k: usize) -> bool { self.moments.get(k).is_some_and(|m| m.heard == Heard::Ready) }

    /// Who is played out of sight next: now, which sets how loud all are; then the one that is chosen; then back in time.
    fn next(&self) -> Option<usize> {
        let waits = |k: &usize| self.moments.get(*k).is_some_and(|m| m.heard == Heard::NotYet);
        let last = self.moments.len().checked_sub(1)?;
        Some(last).filter(waits).or(Some(self.chosen).filter(waits)).or_else(|| (0..last).rev().find(waits))
    }

    /// A moment was played: it is made as loud as the others, and has its place beside the song.
    fn heard(&mut self, of: usize, done: Result<Sample, String>) {
        self.moments[of].heard = match done {
            Err(why) => Heard::Failed(why),
            Ok(sample) => match out_of_sight::even(sample, &mut self.loud) {
                None => Heard::Silent,
                Some(sample) => {
                    aside().put(of, sample);
                    Heard::Ready
                }
            },
        };
    }
}

pub(crate) fn command(app: &mut App, hit: Hit) {
    match hit {
        Hit::Moment(k) => if let Some(f) = form(app) {
            (f.chosen, f.playing) = (k, true);
            f.status.clear();
        },
        Hit::Play => if let Some(f) = form(app) { f.playing = !f.playing; },
        Hit::Back(n) => if let Err(why) = back(app, n) { if let Some(f) = form(app) { f.status = why; } },
        Hit::All => if let Err(why) = all(app) { if let Some(f) = form(app) { f.status = why; } },
    }
    app.invalidate();
}

pub(crate) fn key(app: &mut App, key: &winit::keyboard::Key) {
    use winit::keyboard::{Key, NamedKey};
    let Some(f) = form(app) else { return };
    let last = f.moments.len().saturating_sub(1);
    match key {
        Key::Named(NamedKey::Escape) => app.answer(Reply::Button(Answer::Cancel)),
        Key::Named(NamedKey::Space) => command(app, Hit::Play),
        Key::Named(NamedKey::ArrowLeft) => { let k = f.chosen.saturating_sub(1); command(app, Hit::Moment(k)); }
        Key::Named(NamedKey::ArrowRight) => { let k = (f.chosen + 1).min(last); command(app, Hit::Moment(k)); }
        _ => {}
    }
}

/// When it was, as one would say it today.
fn when(t: Option<NaiveDateTime>, now: NaiveDateTime) -> String {
    let Some(t) = t else { return tr("Now").to_owned() };
    let clock = format!("{}:{:02}", t.hour(), t.minute());
    match (now.date() - t.date()).num_days() {
        0 => clock,
        1 => format!("{} {clock}", tr("Yesterday")),
        ..300 => format!("{}/{} {clock}", t.day(), t.month()),
        _ => format!("{}/{}/{}", t.day(), t.month(), t.year()),
    }
}

/// One track of the chosen moment comes back, under a name that says from when, and the one of today is silent.
fn back(app: &mut App, n: usize) -> Result<(), String> {
    let Some(f) = form(app) else { return Ok(()) };
    let Some(m) = f.moments.get(f.chosen) else { return Ok(()) };
    let Some((change, row)) = m.changes.get(n).and_then(|c| Some((c.clone(), c.row?))) else { return Ok(()) };
    let (project, path) = (m.project.clone(), m.path.clone());
    let name = format!("{} · {}", change.name, when(m.when, chrono::Local::now().naive_local()));
    // A project comes into another one only while no window stands over them.
    let Some(window) = app.state.dialogs.pop() else { return Ok(()) };
    let done = crate::project_merge::bring_track(app, &project, path, row, &name, change.now);
    app.state.dialogs.push(window);
    done?;
    app.answer(Reply::Button(Answer::Ok));
    app.say(format!("{name} {}", tr("is back, and the track of today is silent. Undo takes it away again.")));
    Ok(())
}

/// The whole song is as it was at the chosen moment. How it is now is kept first, and stands in this window from then on.
fn all(app: &mut App) -> Result<(), String> {
    let Some(f) = form(app) else { return Ok(()) };
    let Some(m) = f.moments.get(f.chosen).filter(|m| m.when.is_some()) else { return Ok(()) };
    let (path, said) = (m.path.clone(), when(m.when, chrono::Local::now().naive_local()));
    if app.state.path.is_none() { return Err("Save the song first.".into()); }
    if app.changed_since_backup() { app.write_backup(chrono::Local::now().naive_local()).unwrap_or_else(|| Err("Wait until the song is open and nothing is recorded.".into()))?; }
    app.answer(Reply::Button(Answer::Ok));
    app.revert_from(path);
    app.say(format!("{} {said}. {}", tr("The song is as it was:"), tr("How it was before is in the same window.")));
    Ok(())
}

fn layout(state: &State, modal: &Modal, form: &Form) -> (Rect, usize, f32, f32) {
    let w = (state.screen.0 - 24.0).clamp(560.0, 960.0);
    let across = ((w - 32.0 + 10.0) / 158.0).floor().max(3.0) as usize;
    let rows = form.moments.len().max(1).div_ceil(across);
    let card = (w - 32.0 - 10.0 * (across - 1) as f32) / across as f32;
    let high = 0.52 * card + 24.0;
    // As high as the moment with the most to tell needs: nothing moves away from under the pointer.
    let told = form.moments.iter().map(|m| m.changes.len()).max().unwrap_or(0).clamp(1, 7);
    let tall = if form.moments.len() < 2 { 190.0 } else { 42.0 + rows as f32 * (high + 10.0) + 56.0 + 30.0 * told as f32 + 30.0 };
    (dialog::place(state, modal, w, tall), across, card, high)
}

pub(crate) fn paint(ui: &mut Ui, state: &State, modal: &Modal, form: &Form) {
    let (r, across, wide, high) = layout(state, modal, form);
    dialog::frame(ui, r, "Hear how it was");
    let (x, right, now) = (r.x + 16.0, r.right() - 16.0, chrono::Local::now().naive_local());
    let middle = |ui: &mut Ui, words: &str| {
        let at = Rect::new(x + 40.0, r.y + 40.0, right - x - 80.0, r.h - 60.0);
        let lines = crate::help::wrap_lines(ui, Font::new(15), tr(words), at.w);
        let top = at.cy() - 11.0 * lines.len() as f32;
        let dim = ui.t.text_dim;
        for (k, line) in lines.iter().enumerate() { ui.c.text_center(Font::new(15), Rect::new(at.x, top + 22.0 * k as f32, at.w, 22.0), dim, line); }
    };
    if form.coming.is_some() { return middle(ui, "Looking for the song as it was…"); }
    if form.moments.len() < 2 { return middle(ui, "There is nothing from before yet. While you work AQUILA keeps a copy of the song every few minutes, and one at every save: they will be here."); }
    let heard = if form.playing { aside().heard() } else { None };
    for (k, m) in form.moments.iter().enumerate() {
        let c = Rect::new(x + (k % across) as f32 * (wide + 10.0), r.y + 42.0 + (k / across) as f32 * (high + 10.0), wide, high);
        let over = ui.hit(c, act(Hit::Moment(k)), "");
        let (is, sounds) = (k == form.chosen, heard == Some(k));
        ui.c.fill_rrect(c, 7.0, if is { ui.t.accent.with_alpha(46) } else { WHITE.with_alpha(if over { 26 } else { 13 }) });
        let well = Rect::new(c.x + 5.0, c.y + 5.0, c.w - 10.0, c.h - 29.0);
        ui.c.fill_rrect(well, 4.0, Color::rgb(0x0d0f13));
        let there = matches!(m.heard, Heard::Ready);
        m.look.small(ui, well, if there { 1.0 } else { 0.45 });
        // The bars that are heard, and where in them one is.
        let end = end(&m.project);
        let (a, b) = ((form.span.0 as f32 / end).min(1.0), (form.span.1 as f32 / end).min(1.0));
        let inner = well.inset(7.0);
        let whole = a <= 0.0 && b >= 1.0;
        if b > a {
            let band = Rect::new(inner.x + inner.w * a, well.y + 1.0, (inner.w * (b - a)).max(3.0), well.h - 2.0);
            if !whole { ui.c.fill_rrect(band, 2.0, WHITE.with_alpha(if there { 40 } else { 18 })); }
            if sounds { let at = band.x + band.w * aside().place(); ui.c.line(at, band.y, at, band.bottom(), 1.6, WHITE.with_alpha(235)); }
        }
        if let Some((_, work)) = form.work.as_ref().filter(|w| w.0 == k) {
            let bar = Rect::new(well.x, well.bottom() - 2.5, well.w * work.far(), 2.5);
            ui.c.fill_rrect(bar, 1.2, ui.t.accent);
        }
        let words = when(m.when, now);
        ui.c.text_center(Font::new(13).bold(), Rect::new(c.x, c.bottom() - 22.0, c.w, 18.0), if there || is { ui.t.text } else { ui.t.text_dim }, &words);
        if is { ui.c.stroke_rrect(c, 7.0, 1.6, ui.t.accent); } else if sounds { ui.c.stroke_rrect(c, 7.0, 1.2, WHITE.with_alpha(150)); }
    }
    let Some(m) = form.moments.get(form.chosen) else { return };
    let mut y = r.y + 42.0 + form.moments.len().div_ceil(across) as f32 * (high + 10.0) + 6.0;
    // Play, and what is heard.
    let ball = Rect::new(x, y, 36.0, 36.0);
    let ready = form.ready(form.chosen);
    let over = ui.hit(ball, act(Hit::Play), tr("Play or stop (Space)"));
    ui.c.fill_rrect(ball, 18.0, if form.playing { ui.t.accent } else { WHITE.with_alpha(if over { 52 } else { 28 }) });
    let (cx, cy) = (ball.cx(), ball.cy());
    if form.playing { ui.c.fill_rrect(Rect::new(cx - 6.0, cy - 6.0, 12.0, 12.0), 2.0, WHITE); } else { ui.c.fill_polygon(&[(cx - 4.5, cy - 7.5), (cx - 4.5, cy + 7.5), (cx + 8.0, cy)], WHITE); }
    let bars = if form.bars.1 <= form.bars.0 { format!("{} {}", tr("Bar"), form.bars.0) } else { format!("{} {}–{}", tr("Bars"), form.bars.0, form.bars.1) };
    let state_of = match &m.heard {
        Heard::Ready if !m.missing.is_empty() => format!("{bars} · {} {}", tr("without"), m.missing.join(", ")),
        Heard::Ready => bars,
        Heard::NotYet => tr("It is being played out of sight…").to_owned(),
        Heard::Silent => format!("{bars} · {}", tr("nothing plays here")),
        Heard::Failed(why) => tr(why).to_owned(),
    };
    ui.c.text_clip(Font::new(15).bold(), ball.right() + 12.0, y + 1.0, right - ball.right() - 200.0, ui.t.text, &when(m.when, now));
    ui.c.text_clip(Font::new(12), ball.right() + 12.0, y + 20.0, right - ball.right() - 200.0, if ready { ui.t.text_dim } else { ui.t.text }, &state_of);
    if m.when.is_some() {
        let go = Rect::new(right - 170.0, y + 4.0, 170.0, 28.0);
        let down = ui.down(go, &act(Hit::All));
        let hover = ui.hit(go, act(Hit::All), "");
        dialog::button(ui, go, "Go back to this", true, hover, down, false);
    }
    y += 50.0;
    // What was another one then.
    if m.when.is_some() && m.changes.is_empty() { ui.c.text(Font::new(13), x, y + 6.0, ui.t.text_dim, tr("Every track was as it is now.")); }
    if m.when.is_none() { ui.c.text(Font::new(13), x, y + 6.0, ui.t.text_dim, tr("Rest the pointer on another moment while it plays: the same bars, equally loud.")); }
    for (n, change) in m.changes.iter().take(7).enumerate() {
        let line = Rect::new(x, y + 30.0 * n as f32, right - x, 28.0);
        ui.c.fill_rrect(Rect::new(line.x, line.y + 7.0, 5.0, 14.0), 2.5, change.color);
        ui.c.text_clip(Font::new(13).bold(), line.x + 14.0, line.y + 6.0, 210.0, ui.t.text, &change.name);
        let what: Vec<&str> = change.what.iter().map(|w| tr(w)).collect();
        ui.c.text_clip(Font::new(13), line.x + 236.0, line.y + 6.0, line.w - 236.0 - 140.0, ui.t.text_dim, &what.join(" · "));
        if change.row.is_some() {
            let b = Rect::new(line.right() - 126.0, line.y + 2.0, 126.0, 24.0);
            let over = ui.hit(b, act(Hit::Back(n)), "");
            ui.c.fill_rrect(b, 12.0, WHITE.with_alpha(if over { 46 } else { 22 }));
            ui.c.text_center(Font::new(12), b, ui.t.text, tr("Bring it back"));
        }
    }
    let more = m.changes.len().saturating_sub(7);
    let words = if !form.status.is_empty() { tr(&form.status).to_owned() } else if more > 0 { format!("+ {more}") } else { String::new() };
    if !words.is_empty() { ui.c.text_clip(Font::new(12), x, r.bottom() - 26.0, right - x, ui.t.text_dim, &words); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{patterns, playlist};
    use os_model::Note;

    /// A song in a folder of its own, with sounds that can be heard: a bass, and later more.
    struct Studio { app: App, dir: tempfile::TempDir }

    impl Studio {
        fn new() -> Studio {
            let dir = tempfile::tempdir().unwrap();
            let sound = |name: &str, hz: f64, long: f64| {
                let wave: Vec<f32> = (0..(44_100.0 * long) as usize).map(|n| { let t = n as f64 / 44_100.0; (0.5 * (-t * 5.0 / long).exp() * (std::f64::consts::TAU * hz * t).sin()) as f32 }).collect();
                let file = dir.path().join(format!("{name}.wav"));
                std::fs::write(&file, crate::export::pcm16_stereo(&Sample { rate: 44_100, left: wave.clone(), right: wave }).unwrap()).unwrap();
                file.to_string_lossy().into_owned()
            };
            let mut app = App::new(None);
            crate::prefs::set_check(&crate::dock::ONE_WINDOW, true);
            app.set_design(os_theme::design::Design::Lemon, false);
            app.plugins = crate::plugins::Plugins::builtins();
            let files = [("Bass", 110.0, 0.7), ("Hat", 5_200.0, 0.06), ("Lead", 660.0, 0.4)].map(|(name, hz, long)| (name, sound(name, hz, long)));
            let s = &mut app.state;
            s.project.channels = files.iter().zip(0..).map(|((name, file), k)| { let mut c = crate::app::sampler_channel(k, name, k + 1); c.sample_path = Some(file.clone()); c }).collect();
            (s.tempo, s.project.tempo) = (120.0, Some(120.0));
            crate::backup::TEST_DIR.with(|d| *d.borrow_mut() = Some(dir.path().join("Backup")));
            std::fs::create_dir_all(dir.path().join("Backup")).unwrap();
            s.path = Some(dir.path().join("Song.lmn"));
            Studio { app, dir }
        }

        /// A pattern of one instrument on a track, four bars of it: notes as (sixteenth, key).
        fn lay(&mut self, k: u16, notes: &[(u32, u16)]) {
            let s = &mut self.app.state;
            let (bar, step, name) = (s.project.bar_ticks(), u32::from(s.project.ppq) / 4, s.project.channels[usize::from(k)].name.clone());
            let p = patterns::pat_mut(s, k + 1);
            (p.name, p.length) = (name, Some(bar));
            p.notes = notes.iter().map(|(at, key)| Note { position: at * step, key: *key, channel: k, ..Note::step(0, 0) }).collect();
            let arr = playlist::arr_mut(s);
            arr.clips.retain(|c| c.track != k);
            for n in 0..4 { arr.clips.push(Clip::new(n * bar, bar, k, ClipSource::Pattern(k + 1))); }
            arr.clips.sort_by_key(|c| c.position);
            playlist::clip_ids(s);
        }

        /// The copy that is made while one works, so many minutes ago.
        fn copy(&mut self, minutes: i64) -> NaiveDateTime {
            let t = chrono::Local::now().naive_local() - chrono::Duration::minutes(minutes);
            let to = self.dir.path().join("Backup").join(backup::file_name("Song", "autosaved", t));
            self.app.save_copy(to).unwrap().unwrap();
            t
        }

        fn form(&mut self) -> &mut Form { form(&mut self.app).expect("the window") }

        fn wait(&mut self, what: &str, until: impl Fn(&Form) -> bool) {
            let begun = Instant::now();
            while !until(self.form()) {
                tick(&mut self.app);
                assert!(begun.elapsed().as_secs() < 60, "{what}: {:?}", self.form().moments.iter().map(|m| m.heard.clone()).collect::<Vec<_>>());
                std::thread::sleep(Duration::from_millis(2));
            }
        }

        fn look(&mut self, name: &str) {
            self.app.state.screen = (1440.0, 900.0);
            let mut canvas = os_ui::Canvas::new(2880, 1800, 2.0).unwrap();
            self.app.invalidate();
            self.app.paint(&mut canvas, None);
            if let Some(dir) = std::env::var_os("AQUILA_SHOTS") { canvas.pixmap.save_png(Path::new(&dir).join(name)).unwrap(); }
        }
    }

    /// What comes out of the loudspeakers for so many seconds.
    fn hear(seconds: f64) -> Sample {
        let mut out = crate::device::Loudspeakers::new();
        let (mut left, mut right) = (Vec::new(), Vec::new());
        for _ in 0..(seconds * 48_000.0 / 480.0) as usize { for f in out.play(480).chunks_exact(2) { left.push(f[0]); right.push(f[1]); } }
        Sample { rate: 48_000, left, right }
    }

    /// `AQUILA_SHOTS=<dir>` saves the window.
    #[test]
    fn the_same_bars_are_heard_as_they_were_and_what_was_better_comes_back() {
        let _alone = crate::aside::alone();
        let mut room = Studio::new();
        room.lay(0, &[(0, 48), (6, 48), (8, 51)]);
        let first = room.copy(60 * 26);
        room.lay(1, &[(2, 60), (6, 60), (10, 60), (14, 60)]);
        room.copy(50);
        // Nothing changed after that: it is not shown twice.
        room.copy(20);
        room.lay(0, &[(0, 41), (4, 41), (8, 44), (12, 39)]);
        room.lay(2, &[(0, 60), (3, 63), (6, 67)]);
        if let Some(t) = room.app.state.project.mixer.iter_mut().find(|m| m.index == 2) { t.volume = Some(0.3); }
        let now = room.app.state.project.clone();
        open(&mut room.app);
        room.wait("the versions", |f| f.coming.is_none());
        let f = room.form();
        assert_eq!((f.moments.len(), f.chosen, f.bars), (3, 2, (1, 4)), "the oldest first, now last");
        assert!(f.moments[2].when.is_none() && f.moments[0].when.unwrap() <= first && (first - f.moments[0].when.unwrap()).num_minutes() < 1);
        let what = |f: &Form, k: usize| f.moments[k].changes.iter().map(|c| format!("{}: {}", c.name, c.what.join(", "))).collect::<Vec<_>>();
        assert_eq!(what(f, 0), ["Bass: Other notes", "Hat: Not there yet", "Lead: Not there yet"]);
        assert_eq!(what(f, 1), ["Bass: Other notes", "Hat: Louder", "Lead: Not there yet"]);
        room.wait("every version played", |f| f.moments.iter().all(|m| m.heard != Heard::NotYet) && f.work.is_none());
        let f = room.form();
        assert!(f.moments.iter().all(|m| m.heard == Heard::Ready && m.missing.is_empty()), "{:?}", f.moments.iter().map(|m| &m.heard).collect::<Vec<_>>());
        // Each of them alone, equally loud, and not the same.
        let mut takes = Vec::new();
        for k in 0..3 {
            command(&mut room.app, Hit::Moment(k));
            tick(&mut room.app);
            assert_eq!(aside().heard(), Some(k));
            hear(0.1);
            takes.push(hear(8.0));
        }
        let loud: Vec<f64> = takes.iter().map(|t| out_of_sight::loudness(t).expect("it is heard").0).collect();
        assert!(loud.iter().all(|l| (l - loud[0]).abs() < 0.4), "{loud:?}");
        // While it plays, what the pointer rests on is heard, and after that the chosen one again.
        command(&mut room.app, Hit::Moment(0));
        room.look("how-it-was.png");
        let card = |app: &App, k: usize| app.hits.iter().rev().find(|h| h.action == act(Hit::Moment(k))).map(|h| h.rect).expect("a card");
        let r = card(&room.app, 1);
        (room.app.mouse, room.form().playing) = ((r.cx(), r.cy()), true);
        tick(&mut room.app);
        std::thread::sleep(REST + Duration::from_millis(20));
        tick(&mut room.app);
        assert_eq!((aside().heard(), room.form().chosen), (Some(1), 0));
        room.app.mouse = (2.0, 2.0);
        tick(&mut room.app);
        assert_eq!(aside().heard(), Some(0));
        command(&mut room.app, Hit::Play);
        tick(&mut room.app);
        assert_eq!(aside().heard(), None);
        // The bass of yesterday comes back beside the one of today, which is silent; one step takes it away again.
        assert!(*room.app.state.project == now, "only listening changes nothing");
        command(&mut room.app, Hit::Back(0));
        assert!(!is_open(&room.app.state), "{}", room.form().status);
        let arr = room.app.state.project.arrangement().unwrap().clone();
        let row = arr.tracks.iter().position(|t| t.name.as_deref().is_some_and(|n| n.starts_with("Bass · Yesterday"))).expect("the track");
        let laid: Vec<&Clip> = arr.clips.iter().filter(|c| usize::from(c.track) == row).collect();
        assert!(laid.len() == 4 && !arr.tracks[0].enabled, "{} clips on {row}", laid.len());
        let ClipSource::Pattern(n) = laid[0].source else { panic!("a pattern") };
        assert_eq!(room.app.state.project.pattern(n).unwrap().notes.iter().map(|n| n.key).collect::<Vec<_>>(), [48, 48, 51]);
        assert!(crate::history::undo(&mut room.app.state).is_some());
        assert!(room.app.state.project.arrangement().unwrap().clips.len() == 12 && room.app.state.project.arrangement().unwrap().tracks[0].enabled);
        // And all of it: the song keeps its name, and how it was a moment ago is among its copies.
        open(&mut room.app);
        room.wait("the versions", |f| f.coming.is_none());
        command(&mut room.app, Hit::Moment(0));
        command(&mut room.app, Hit::All);
        assert!(!is_open(&room.app.state), "{}", room.form().status);
        let s = &room.app.state;
        assert!(s.path.as_deref() == Some(&room.dir.path().join("Song.lmn")) && rows(&s.project) == [0], "{:?} {:?}", s.path, s.message);
        let kept = copies(&[room.dir.path().join("Backup")], "Song");
        assert!(kept.len() == 4 && (chrono::Local::now().naive_local() - kept[0].0).num_minutes() < 3, "{kept:?}");
        // Nothing of it is left behind.
        std::thread::sleep(Duration::from_millis(750));
        tick(&mut room.app);
        assert!(aside().heard().is_none() && CLOSED.get().is_none() && out_of_sight::idle());
    }

    /// A week of work on a song, to look at: `AQUILA_SHOTS=<dir>`.
    #[test]
    #[ignore]
    fn a_week_of_a_song_for_the_eye() {
        let mut room = Studio::new();
        let names = ["Cassa", "Rullante", "Piatti", "Basso", "Piano", "Voce", "Archi", "Coro"];
        let (bass, hat) = (room.app.state.project.channels[0].sample_path.clone(), room.app.state.project.channels[1].sample_path.clone());
        room.app.state.project.channels = names.iter().zip(0..).map(|(n, k)| { let mut c = crate::app::sampler_channel(k, n, k + 1); c.sample_path = if k < 3 { hat.clone() } else { bass.clone() }; c }).collect();
        let colors = [0xe2574c, 0xf0a13a, 0xe9cf4a, 0x58b368, 0x4a90d9, 0xd95f9b, 0x8f6fd1, 0x49b6b0u32];
        let days: [(i64, usize, u32); 9] = [(60 * 24 * 6, 2, 8), (60 * 24 * 5, 3, 12), (60 * 24 * 3, 4, 16), (60 * 24 * 2, 5, 20), (60 * 26, 6, 24), (60 * 5, 6, 28), (170, 7, 32), (55, 7, 32), (18, 8, 32)];
        for (n, (ago, many, bars)) in days.into_iter().enumerate() {
            let s = &mut room.app.state;
            let (bar, beat) = (s.project.bar_ticks(), u32::from(s.project.ppq));
            playlist::arr_mut(s).clips.clear();
            for k in 0..many as u16 {
                let p = patterns::pat_mut(s, k + 1);
                (p.name, p.length, p.color) = (Some(names[usize::from(k)].into()), Some(4 * bar), Some(os_model::Rgb { r: (colors[usize::from(k)] >> 16) as u8, g: (colors[usize::from(k)] >> 8) as u8, b: colors[usize::from(k)] as u8 }));
                p.notes = (0..8 + u32::from(k)).map(|i| Note { position: i * beat * if k < 3 { 1 } else { 2 } % (4 * bar), key: 48 + ((i * 5 + n as u32 * u32::from(k == 3)) % 12) as u16, channel: k, ..Note::step(0, 0) }).collect();
                let from = match k { 0 | 3 => 4, 2 => 8, 5 => 8, 6 => 12, 7 => 20, _ => 0 };
                let clips: Vec<Clip> = (from..bars).step_by(4).filter(|b| !(k < 3 && b % 16 == 12 && bars > 16)).map(|b| Clip::new(b * bar, 4 * bar, k, ClipSource::Pattern(k + 1))).collect();
                playlist::arr_mut(s).clips.extend(clips);
            }
            playlist::arr_mut(s).clips.sort_by_key(|c| c.position);
            playlist::clip_ids(s);
            if let Some(t) = s.project.mixer.iter_mut().find(|m| m.index == 6) { t.volume = Some(0.5 + 0.05 * n as f64); }
            room.copy(ago);
        }
        room.app.state.project.channels[3].sample_path = hat;
        room.app.state.project.playlist_loop = Some((16 * room.app.state.project.bar_ticks(), 20 * room.app.state.project.bar_ticks()));
        open(&mut room.app);
        room.wait("the versions", |f| f.coming.is_none());
        room.wait("most of them played", |f| f.moments.iter().filter(|m| m.heard == Heard::Ready).count() > 6);
        let k = room.form().moments.len() - 5;
        command(&mut room.app, Hit::Moment(k));
        tick(&mut room.app);
        hear(2.2);
        room.look("how-it-was-week.png");
    }

    #[test]
    fn versions_are_spread_over_the_time_there_was() {
        let now = NaiveDate::from_ymd_opt(2027, 1, 2).unwrap().and_hms_opt(16, 0, 0).unwrap();
        let ago = |m: i64| (now - chrono::Duration::minutes(m), PathBuf::from(format!("{m}")));
        // Every minute of the last two hours, then every day of two months.
        let all: Vec<_> = (0..120).map(ago).chain((1..60).map(|d| ago(d * 1_440))).collect();
        let some = spread(all, now, 36);
        let took: Vec<i64> = some.iter().map(|s| (now - s.0).num_minutes()).collect();
        assert!(took.len() == 36 && took[..4] == [0, 4, 8, 12] && took.iter().filter(|m| **m >= 1_440).count() > 15, "{took:?}");
        let (today, before, long) = (now - chrono::Duration::hours(2), now - chrono::Duration::hours(20), now - chrono::Duration::days(400));
        assert_eq!([when(None, now), when(Some(today), now), when(Some(before), now), when(Some(now - chrono::Duration::days(3)), now), when(Some(long), now)], ["Now", "14:00", "Yesterday 20:00", "30/12 16:00", "28/11/2025"]);
    }

    #[test]
    fn a_song_without_a_past_says_so() {
        let mut room = Studio::new();
        open(&mut room.app);
        assert!(!is_open(&room.app.state) && room.app.state.message.is_some(), "an empty song has no bars to hear");
        room.lay(0, &[(0, 48)]);
        open(&mut room.app);
        room.wait("the versions", |f| f.coming.is_none());
        assert_eq!(room.form().moments.len(), 1);
        room.look("how-it-was-empty.png");
        room.app.answer(Reply::Button(Answer::Cancel));
        assert!(!is_open(&room.app.state));
    }
}
