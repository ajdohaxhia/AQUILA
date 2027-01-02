// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! Drums from the mouth. Who has a beat in the head can say it: p for the kick, k for the snare, ts for the hat. Of a
//! recording of that, every sound is found and lies on the line of its drum (`os_mouth`), to be put right with a click, and a
//! kit of ML Drums plays it. What was spoken stays where it is, muted.

use std::cell::Cell;
use std::sync::{mpsc, Arc};
use std::time::Instant;

use os_engine::Sample;
use os_model::{Clip, ClipSource, Note, SampleFx};
use os_mouth::{Hit as Heard, Kind, Mouth};
use os_ui::{Color, Font, Rect};

use crate::{
    app::{Action, App, State, Ui},
    dialog::{Answer, Body, DHit, Modal, Reply},
    history, patterns,
    playlist as pl,
    prefs::language::Language,
    views::dialog,
};

/// What it is called in the menu of a clip.
pub(crate) const LABEL: &str = "Beatbox to drums…";

/// The drums from the lowest line to the highest, with the key that plays each and its colour.
const LINES: [(Kind, u8, &str, u32); 4] = [
    (Kind::Kick, 36, "Kick", 0xff6a3d),
    (Kind::Snare, 38, "Snare", 0xffc04d),
    (Kind::Hat, 42, "Hi-hat", 0x45c8ff),
    (Kind::Open, 46, "Open hi-hat", 0x9a8cff),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hit {
    /// A press on the lines.
    Field,
    Kit(usize),
    Rail,
    /// The kit, or the mouth.
    Play(bool),
    Stop,
    Make,
}

/// The recording of a clip, as the clip plays it.
struct Voice {
    rate: u32,
    mono: Vec<f32>,
    peaks: Vec<f32>,
    hits: Vec<Heard>,
}

/// One sound of the mouth: when, which drum, how hard, and whether it is played.
#[derive(Clone, Copy, Debug)]
struct Blow {
    at: f64,
    line: usize,
    loud: f32,
    on: bool,
}

pub(crate) struct Form {
    clip: Clip,
    coming: Option<mpsc::Receiver<Result<Voice, String>>>,
    voice: Option<Voice>,
    blows: Vec<Blow>,
    kit: usize,
    /// How far each is moved to the next sixteenth, from 0 to 1.
    tight: f32,
    /// Seconds of the clip, and the ticks that one of them takes.
    ticks: f64,
    step: f64,
    status: String,
    playing: Option<(bool, Instant)>,
    field: Cell<Rect>,
    rail: Cell<Rect>,
}

fn read(path: &std::path::Path, window: (f64, f64), reversed: bool) -> Result<Voice, String> {
    let sample = os_engine::sample::load_shared(path).map_err(|e| e.to_string())?;
    let frame = |ms: f64| ((ms * f64::from(sample.rate) / 1_000.0).round().max(0.0) as usize).min(sample.frames());
    let (a, b) = (frame(window.0), frame(window.1));
    let (a, b) = if reversed { (sample.frames() - b, sample.frames() - a) } else { (a, b) };
    if b <= a || sample.rate == 0 { return Err("There is no sound in this clip.".into()); }
    let mut mono: Vec<f32> = (a..b).map(|i| 0.5 * (sample.left[i] + sample.right[i])).collect();
    if reversed { mono.reverse(); }
    // As loud as a voice should be: the ear of the engine was tuned for that.
    let peak = mono.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    if peak < 1e-4 { return Err("There is no sound in this clip.".into()); }
    mono.iter_mut().for_each(|x| *x *= 0.7 / peak);
    let wide = mono.len().div_ceil(900).max(1);
    let peaks = mono.chunks(wide).map(|c| c.iter().fold(0.0f32, |m, x| m.max(x.abs()))).collect();
    let hits = Mouth::new(f64::from(sample.rate)).hear(&mono, f64::from(sample.rate), None);
    Ok(Voice { rate: sample.rate, mono, peaks, hits })
}

pub(crate) fn open(app: &mut App, index: usize) -> Result<(), String> {
    if app.modal_open() { return Ok(()); }
    let s = &app.state;
    let clip = pl::clips(s).get(index).cloned().ok_or("Choose a recording in the Playlist first.")?;
    let ClipSource::Channel(id) = clip.source else { return Err("Choose a recording in the Playlist first.".into()) };
    let channel = s.project.channel(id).filter(|c| c.kind == os_model::ChannelKind::AudioClip).ok_or("Choose a recording in the Playlist first.")?;
    let path = channel.sample_path.as_deref().filter(|p| !p.is_empty()).map(crate::plugins::resolve_sample).ok_or("Relink the missing audio file first")?;
    let window = pl::play_window_for(s, &clip);
    let reversed = (channel.sound.fx.flags & SampleFx::REVERSE != 0) ^ clip.reversed();
    let (send, coming) = mpsc::channel();
    let path: std::path::PathBuf = path.into();
    std::thread::Builder::new().name("AQUILA mouth drums".into()).spawn(move || { let _ = send.send(read(&path, window, reversed)); os_host::wake(); }).map_err(|e| e.to_string())?;
    let ticks = pl::clip_ticks(s, &clip, 1_000.0);
    let form = Form {
        clip, coming: Some(coming), voice: None, blows: Vec::new(), kit: 1, tight: 1.0, ticks, step: f64::from(s.project.ppq) / 4.0,
        status: String::new(), playing: None, field: Cell::default(), rail: Cell::default(),
    };
    app.state.playlist.popup = None;
    app.show_form(Body::Mouth(Box::new(form)));
    Ok(())
}

fn form(app: &mut App) -> Option<&mut Form> {
    match &mut app.state.dialogs.last_mut()?.body { Body::Mouth(form) => Some(form), _ => None }
}

pub(crate) fn tick(app: &mut App) {
    let over = !app.transport.preview_status().0;
    let Some(f) = form(app) else { return };
    let ended = f.playing.is_some_and(|p| over && p.1.elapsed().as_millis() > 400);
    if ended { f.playing = None; }
    let came = f.coming.as_ref().and_then(|c| match c.try_recv() { Ok(v) => Some(v), Err(mpsc::TryRecvError::Empty) => None, Err(_) => Some(Err("The recording could not be read.".into())) });
    if let Some(came) = came {
        f.coming = None;
        match came {
            Ok(voice) => {
                let loudest = voice.hits.iter().map(|h| h.loud).fold(1e-3, f32::max);
                f.blows = voice.hits.iter().map(|h| Blow { at: h.at, line: LINES.iter().position(|l| l.0 == h.kind).unwrap_or(0), loud: h.loud / loudest, on: true }).collect();
                if f.blows.is_empty() { f.status = "No drums were heard. Say p for the kick, k for the snare and ts for the hi-hat, short and close to the microphone.".into(); }
                f.voice = Some(voice);
            }
            Err(why) => f.status = why,
        }
    }
    if ended || f.coming.is_some() || f.voice.is_some() && f.playing.is_some() { app.invalidate(); }
}

pub(crate) fn closed(app: &mut App, form: &Form) { if form.playing.is_some() { app.transport.stop_preview(); } }

impl Form {
    fn seconds(&self) -> f64 { self.voice.as_ref().map_or(1.0, |v| v.mono.len() as f64 / f64::from(v.rate)) }

    /// When a sound is played, in ticks from the beginning of the clip: on the sixteenths of the song, or as it was spoken.
    fn moment(&self, at: f64) -> f64 {
        let (spoken, from) = (at * self.ticks, f64::from(self.clip.position));
        let even = ((from + spoken) / self.step).round() * self.step - from;
        (spoken + (even - spoken) * f64::from(self.tight)).max(0.0)
    }

    /// The beat as the kit plays it.
    fn beat(&self) -> Option<Sample> {
        let v = self.voice.as_ref()?;
        let kit = ml_drums::kit_names().nth(self.kit)?;
        let sounds = ml_drums::kit_sounds(kit, &LINES.map(|l| l.1), v.rate as f32);
        let mut out = vec![0.0f32; v.mono.len() + v.rate as usize / 2];
        for b in self.blows.iter().filter(|b| b.on) {
            let from = (self.moment(b.at) / self.ticks * f64::from(v.rate)) as usize;
            for (o, x) in out.iter_mut().skip(from).zip(sounds.get(b.line)?) { *o += x * b.loud.powf(0.8); }
        }
        let peak = out.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        out.iter_mut().for_each(|x| *x *= 0.5 / peak.max(0.05));
        Some(Sample { rate: v.rate, left: out.clone(), right: out })
    }
}

pub(crate) fn command(app: &mut App, hit: Hit, x: f32, y: f32) {
    match hit {
        Hit::Stop => stop(app),
        Hit::Kit(k) => {
            let heard = form(app).is_some_and(|f| { f.kit = k; f.playing.is_some_and(|p| p.0) });
            if heard { play(app, true); }
        }
        Hit::Rail => { drag(app, x); app.drag = Some(crate::app::Drag::Mouth); }
        Hit::Play(kit) => play(app, kit),
        Hit::Make => if let Err(why) = make(app) { if let Some(f) = form(app) { f.status = why; } },
        Hit::Field => if let Some(f) = form(app) {
            // Of the sounds near the press the nearest: on another line it goes there, on its own it falls silent or comes back.
            let r = f.field.get();
            let (whole, line) = (f.seconds(), LINES.len() - 1 - (((y - r.y) / r.h * LINES.len() as f32) as usize).min(LINES.len() - 1));
            let far = |b: &Blow| (r.x + r.w * (b.at / whole) as f32 - x).abs();
            if let Some(b) = f.blows.iter_mut().min_by(|a, b| far(a).total_cmp(&far(b))).filter(|b| far(b) < 14.0) {
                if b.line == line { b.on = !b.on; } else { (b.line, b.on) = (line, true); }
            }
        },
    }
    app.invalidate();
}

pub(crate) fn drag(app: &mut App, x: f32) {
    if let Some(f) = form(app) { let r = f.rail.get(); f.tight = ((x - r.x - 5.0) / (r.w - 10.0).max(1.0)).clamp(0.0, 1.0); }
    app.invalidate();
}

fn stop(app: &mut App) {
    app.transport.stop_preview();
    if let Some(f) = form(app) { f.playing = None; }
}

fn play(app: &mut App, kit: bool) {
    stop(app);
    let Some(f) = form(app) else { return };
    let sample = if kit { f.beat() } else { f.voice.as_ref().map(|v| Sample { rate: v.rate, left: v.mono.clone(), right: v.mono.clone() }) };
    let Some(sample) = sample else { return };
    f.playing = Some((kit, Instant::now()));
    let project = crate::browser_preview::project("Beatbox.wav", sample.frames() as f64 / f64::from(sample.rate), 0.0, 120.0);
    app.transport.preview_for(project, None, Arc::new(sample));
}

/// A track with the kit, and the beat in a pattern where the mouth was: one step to undo.
fn make(app: &mut App) -> Result<(), String> {
    let Some(f) = form(app) else { return Ok(()) };
    let kit = ml_drums::kit_names().nth(f.kit).ok_or("This kit is not here.")?;
    let long = f.clip.length;
    let notes: Vec<(u32, u8, u8)> = f.blows.iter().filter(|b| b.on).map(|b| ((f.moment(b.at).round() as u32).min(long.saturating_sub(1)), LINES[b.line].1, (34.0 + 86.0 * b.loud.powf(0.7)).round().clamp(1.0, 127.0) as u8)).collect();
    if notes.is_empty() { return Err("There is no drum to play.".into()); }
    let (clip, step) = (f.clip.clone(), f.step as u32);
    stop(app);
    let previous = std::mem::take(&mut app.state.history);
    let before = app.state.project.channels.len();
    let made = crate::start_templates::track(app, "Drums", ml_drums::NAME, kit);
    let s = &mut app.state;
    if !made || s.project.channels.len() == before {
        history::end_sequence(s, previous, "Beatbox to drums");
        return Err("ML Drums could not be opened.".into());
    }
    pl::snapshot_as(s, "Beatbox to drums");
    let id = s.project.channels[before].index;
    let number = s.project.instrument_lanes.iter().rev().find(|lane| lane.0 == id).map(|lane| lane.3).ok_or("ML Drums could not be opened.")?;
    let held = pl::arr_mut(s);
    if let Some(c) = held.clips.iter_mut().find(|c| c.source == ClipSource::Pattern(number)) { (c.position, c.length, c.window) = (clip.position, long, None); }
    if let Some(c) = held.clips.iter_mut().find(|c| c.id == clip.id) { c.muted = true; }
    held.clips.sort_by_key(|c| c.position);
    let p = patterns::pat_mut(s, number);
    p.length = Some(long);
    p.notes = notes.into_iter().map(|(position, key, velocity)| Note { position, length: (step / 2).max(1), channel: id, key: u16::from(key), velocity, ..Note::step(0, 0) }).collect();
    p.notes.sort_by_key(|n| (n.position, n.key));
    // Two sounds of the mouth on the same sixteenth are one blow of the drum.
    p.notes.dedup_by_key(|n| (n.position, n.key));
    s.piano.dirty = true;
    s.message = Some("Your beat is on a track of its own now, and your voice is muted.".into());
    history::end_sequence(s, previous, "Beatbox to drums");
    app.sync_live();
    app.answer(Reply::Button(Answer::Ok));
    Ok(())
}

// ------------------------------------------------------------------------------------------------------ the window

fn tr(text: &str) -> &str { Language::current().text(text) }
fn act(hit: Hit) -> Action { Action::Dlg(DHit::Mouth(hit)) }
const WHITE: Color = Color::rgb(0xffffff);

fn button(ui: &mut Ui, r: Rect, label: &'static str, hit: Hit, enabled: bool, primary: bool) {
    if !enabled {
        ui.c.fill_rrect(r, 5.0, ui.t.button);
        ui.c.text_center(Font::new(13), r, ui.t.text_dim, tr(label));
        return;
    }
    let down = ui.down(r, &act(hit));
    let over = ui.hit(r, act(hit), "");
    dialog::button(ui, r, label, primary, over, down, false);
}

pub(crate) fn paint(ui: &mut Ui, state: &State, modal: &Modal, f: &Form) {
    let r = dialog::place(state, modal, (state.screen.0 - 24.0).clamp(560.0, 900.0), 372.0);
    dialog::frame(ui, r, "Beatbox to drums");
    let (x, right) = (r.x + 16.0, r.right() - 16.0);
    let field = Rect::new(x + 96.0, r.y + 42.0, right - x - 96.0, 208.0);
    f.field.set(field);
    ui.c.fill_rect_gradient(field, Color::rgb(0x14171d), Color::rgb(0x0a0c10), 6.0);
    let high = field.h / LINES.len() as f32;
    for (k, (_, _, name, ink)) in LINES.iter().enumerate() {
        let y = field.bottom() - (k as f32 + 0.5) * high;
        ui.c.fill_circle(x + 4.0, y, 4.0, Color::rgb(*ink));
        ui.c.text_clip(Font::new(13), x + 14.0, y - 8.0, 80.0, ui.t.text, tr(name));
        if k > 0 { ui.c.line(field.x, y + 0.5 * high, field.right(), y + 0.5 * high, 1.0, WHITE.with_alpha(14)); }
    }
    let Some(voice) = &f.voice else {
        let words = if f.status.is_empty() { "Listening to your beat…" } else { &f.status };
        ui.c.text_center(Font::new(15), field, ui.t.text, tr(words));
        return;
    };
    // What was spoken, behind the drums.
    let wide = field.w / voice.peaks.len() as f32;
    for (k, p) in voice.peaks.iter().enumerate() { let h = 0.46 * field.h * p; ui.c.fill_rect(Rect::new(field.x + k as f32 * wide, field.cy() - h, wide.max(1.0), 2.0 * h), WHITE.with_alpha(26)); }
    ui.hit(field, act(Hit::Field), "");
    let whole = f.seconds();
    let at = |seconds: f64| field.x + field.w * (seconds / whole).clamp(0.0, 1.0) as f32;
    for b in &f.blows {
        let (ink, y) = (Color::rgb(LINES[b.line].3), field.bottom() - (b.line as f32 + 0.5) * high);
        let to = at(f.moment(b.at) / f.ticks);
        if !b.on { ui.c.stroke_circle(at(b.at), y, 5.0, 1.2, ink.with_alpha(110)); continue; }
        ui.c.line(to, field.y, to, field.bottom(), 1.0, ink.with_alpha(34));
        ui.c.fill_circle(to, y, 11.0 + 5.0 * b.loud, ink.with_alpha(40));
        ui.c.fill_circle(to, y, 4.0 + 5.0 * b.loud, ink);
    }
    if let Some((_, begun)) = f.playing { let x = at(begun.elapsed().as_secs_f64()); ui.c.line(x, field.y, x, field.bottom(), 1.5, WHITE.with_alpha(200)); }
    // The kit that plays it, and how close to the beat.
    let y = field.bottom() + 12.0;
    let mut left = field.x;
    for (k, name) in ml_drums::kit_names().enumerate() {
        let w = ui.c.text_width(Font::new(13), name) + 24.0;
        let q = Rect::new(left, y, w, 25.0);
        let over = ui.hit(q, act(Hit::Kit(k)), "");
        let on = k == f.kit;
        ui.c.fill_rrect(q, 12.5, if on { WHITE.with_alpha(225) } else { WHITE.with_alpha(if over { 42 } else { 18 }) });
        ui.c.text_center(Font::new(13), q, if on { Color::rgb(0x101216) } else { ui.t.text }, name);
        left += w + 6.0;
    }
    let rail = Rect::new(right - 150.0, y + 4.0, 150.0, 18.0);
    f.rail.set(rail);
    let w = ui.c.text_width(Font::new(13), tr("On the beat"));
    ui.c.text(Font::new(13), rail.x - w - 12.0, y + 4.0, ui.t.text, tr("On the beat"));
    crate::views::pane::slider(ui, rail, f.tight, act(Hit::Rail), "");
    let (y, any) = (r.bottom() - 42.0, f.blows.iter().any(|b| b.on));
    let heard = f.playing.map(|p| p.0);
    let mut left = field.x;
    for (label, kit, wide) in [("Listen", true, 92.0), ("Your voice", false, 104.0)] {
        let on = heard == Some(kit);
        button(ui, Rect::new(left, y, wide, 28.0), if on { "Stop" } else { label }, if on { Hit::Stop } else { Hit::Play(kit) }, any || !kit, on);
        left += wide + 8.0;
    }
    button(ui, Rect::new(right - 130.0, y, 130.0, 28.0), "Make the beat", Hit::Make, any, true);
    if !f.status.is_empty() { ui.c.text_clip(Font::new(12), left + 8.0, y + 7.0, right - 146.0 - left, ui.t.text_dim, tr(&f.status)); }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two bars of a beat, said into a microphone in a room: an eighth apart, from the second beat of the clip on.
    const SAID: [Kind; 12] = [Kind::Kick, Kind::Hat, Kind::Snare, Kind::Hat, Kind::Kick, Kind::Kick, Kind::Snare, Kind::Open, Kind::Kick, Kind::Hat, Kind::Snare, Kind::Hat];

    fn wait(app: &mut App) {
        let begun = Instant::now();
        while form(app).is_some_and(|f| f.coming.is_some()) { tick(app); assert!(begun.elapsed().as_secs() < 30); std::thread::sleep(std::time::Duration::from_millis(5)); }
    }

    /// From a recording in the Playlist to a kit that plays it. `AQUILA_SHOTS=<dir>` saves the window.
    #[test]
    fn a_beat_that_was_said_is_played_by_a_kit() {
        let mut app = App::new(None);
        crate::prefs::set_check(&crate::dock::ONE_WINDOW, true);
        app.set_design(os_theme::design::Design::Lemon, false);
        app.plugins = crate::plugins::Plugins::builtins();
        app.start_no_tracks();
        app.state.screen = (1440.0, 900.0);
        (app.state.tempo, app.state.project.tempo) = (120.0, Some(120.0));
        let dir = tempfile::tempdir().unwrap();
        // Nobody speaks exactly on the beat: up to two hundredths of a second beside it.
        let mut any = os_mouth::synth::Rng::new(11);
        let mut said: Vec<f32> = os_mouth::synth::room(4.5, 48_000.0, 3).iter().map(|x| 0.02 * x).collect();
        for (k, kind) in SAID.iter().enumerate() {
            let from = ((0.5 + 0.25 * k as f64 + any.range(-0.02, 0.02)) * 48_000.0) as usize;
            for (o, x) in said[from..].iter_mut().zip(os_mouth::synth::hit(*kind, 48_000.0, &mut any)) { *o += 0.6 * x; }
        }
        let file = dir.path().join("mouth.wav");
        std::fs::write(&file, crate::export::pcm16_stereo(&Sample { rate: 48_000, left: said.clone(), right: said }).unwrap()).unwrap();
        let bar = app.state.project.bar_ticks();
        let clip = pl::add_audio_clip(&mut app.state, &file.to_string_lossy(), 2, bar).unwrap();
        let long = (bar * 2).min(pl::clips(&app.state)[clip].length);
        pl::arr_mut(&mut app.state).clips[clip].length = long;
        app.state.history = Default::default();
        let original = app.state.project.clone();
        let mut canvas = os_ui::Canvas::new(1440, 900, 1.0).unwrap();
        let mut look = |app: &mut App, name: &str| {
            app.invalidate();
            app.paint(&mut canvas, None);
            if let Some(dir) = std::env::var_os("AQUILA_SHOTS") { canvas.pixmap.save_png(std::path::Path::new(&dir).join(name)).unwrap(); }
        };
        assert_eq!(pl::run(&mut app, pl::Cmd::Beatbox(clip)), None);
        wait(&mut app);
        look(&mut app, "mouth.png");
        let f = form(&mut app).unwrap();
        let heard: Vec<Kind> = f.blows.iter().map(|b| LINES[b.line].0).collect();
        let right = heard.iter().zip(&SAID).filter(|(a, b)| a == b).count();
        assert!(f.blows.len() == SAID.len() && right >= 10, "{heard:?}");
        // Each on its eighth of the song, whatever the mouth did.
        let eighth = f64::from(app.state.project.ppq) / 2.0;
        let f = form(&mut app).unwrap();
        for (k, b) in f.blows.iter().enumerate() { assert!((f.moment(b.at) - (k as f64 + 2.0) * eighth).abs() < 1.0, "{k}: {}", f.moment(b.at)); }
        f.tight = 0.0;
        assert!(f.blows.iter().any(|b| (f.moment(b.at) / eighth - (f.moment(b.at) / eighth).round()).abs() > 1e-3), "as it was said");
        f.tight = 1.0;
        // What was heard wrong is put on its line, and a press on a drum silences it.
        let (r, whole) = (f.field.get(), f.seconds());
        let place = |line: usize, b: &Blow| (r.x + r.w * (b.at / whole) as f32, r.bottom() - (line as f32 + 0.5) * r.h / 4.0);
        for (k, kind) in SAID.iter().enumerate() {
            let line = LINES.iter().position(|l| l.0 == *kind).unwrap();
            let b = form(&mut app).unwrap().blows[k];
            if b.line != line { let (x, y) = place(line, &b); command(&mut app, Hit::Field, x, y); }
        }
        let b = form(&mut app).unwrap().blows[11];
        let (x, y) = place(2, &b);
        command(&mut app, Hit::Field, x, y);
        assert!(!form(&mut app).unwrap().blows[11].on);
        for kit in 0..5 { command(&mut app, Hit::Kit(kit), 0.0, 0.0); let s = form(&mut app).unwrap().beat().unwrap(); assert!(s.left.iter().fold(0.0f32, |m, x| m.max(x.abs())) > 0.3, "kit {kit} is silent"); }
        command(&mut app, Hit::Kit(2), 0.0, 0.0);
        command(&mut app, Hit::Play(true), 0.0, 0.0);
        assert!(form(&mut app).unwrap().playing.is_some());
        look(&mut app, "mouth-playing.png");
        command(&mut app, Hit::Make, 0.0, 0.0);
        assert!(!app.modal_open(), "{:?}", form(&mut app).map(|f| f.status.clone()));
        let s = &app.state;
        let channel = s.project.channels.last().unwrap();
        assert_eq!(channel.name.as_deref(), Some("Drums"));
        let beat = pl::clips(s).iter().find(|c| matches!(c.source, ClipSource::Pattern(n) if s.project.pattern(n).is_some_and(|p| p.notes.len() == 11))).expect("the beat");
        let ClipSource::Pattern(n) = beat.source else { panic!() };
        let notes: Vec<(u32, u16)> = s.project.pattern(n).unwrap().notes.iter().map(|n| (n.position, n.key)).collect();
        let want: Vec<(u32, u16)> = SAID.iter().take(11).enumerate().map(|(k, kind)| ((k as u32 + 2) * eighth as u32, u16::from(LINES.iter().find(|l| l.0 == *kind).unwrap().1))).collect();
        assert_eq!(notes, want);
        assert!((beat.position, beat.length, beat.muted) == (bar, long, false) && pl::clips(s).iter().filter(|c| c.muted).count() == 1);
        assert!(history::undo(&mut app.state).is_some());
        assert_eq!(app.state.project.arrangements, original.arrangements, "one step back");
    }
}
