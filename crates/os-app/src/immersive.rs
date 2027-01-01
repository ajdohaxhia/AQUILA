// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Immersive mix: puts the mixer inserts that feed the Master in a room around the listener, and exports the result as
//! an ADM BWF master (`os_immersive`) or as a stereo file for headphones. An insert nobody placed stays in the stereo
//! front, so the mix starts as it was. The Master's own effects are not part of an immersive master.

use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use os_immersive::adm::Scene;
use os_immersive::binaural::Binaural;
use os_immersive::layout::Layout;
use os_immersive::loudness::Meter;
use os_immersive::pan;
use os_immersive::place::{BinauralMode, Object, Point, Position};
use os_model::Room;
use os_ui::{Color, Font, Rect};

use crate::app::{Action, App, Drag, State, Ui};
use crate::dialog::{Body, DHit, Modal};
use crate::export::{checkpoint, Cancel, Job};
use crate::history::{self, Snap};
use crate::mixer;

const RATE: u32 = os_immersive::bw64::SAMPLE_RATE;
/// The loudness and the true peak that streaming services accept of an immersive master, at most.
const LOUDNESS: f64 = -18.;
const PEAK: f64 = -1.;
/// Quieter than this an insert is silent (-96 dB).
const SILENT: f32 = 1.584_893_1e-5;
const BLOCK: usize = 1024;
/// The fixed speakers of the master: only the front left and right carry sound.
const BED: usize = 10;

/// What an export makes, for the audio thread.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// The master file; else the version for headphones.
    pub master: bool,
    /// Where everything comes together: the Master, or the one bus before it. What arrives there from anywhere but a
    /// placed insert is the stereo front.
    pub bus: u16,
    /// The inserts that feed the Master and where each sits (`None`: in the stereo front).
    pub places: Vec<(u16, Option<Room>)>,
}

/// One moving part of the master: a channel of an insert at its place.
struct Voice {
    samples: Vec<f32>,
    place: Position,
    size: f32,
    /// Its level at the ears of the version for headphones, where each voice reaches both: placed in front, an insert is
    /// as loud as it was in the stereo mix.
    ears: f32,
}

/// Everything at 48 kHz: the stereo front and what is placed.
struct Mix {
    front: [Vec<f32>; 2],
    voices: Vec<Voice>,
    frames: usize,
}

fn gather(plan: &Plan, rate: u32, mut tracks: Vec<Vec<f32>>, cancel: Cancel<'_>) -> Result<Mix, String> {
    let mut mix = Mix { front: [Vec::new(), Vec::new()], voices: Vec::new(), frames: 0 };
    for (insert, room) in std::iter::once((plan.bus, None)).chain(plan.places.iter().filter(|(_, room)| room.is_some()).copied()) {
        checkpoint(cancel)?;
        let Some(audio) = tracks.get_mut(usize::from(insert)).map(std::mem::take) else { continue };
        if audio.iter().all(|v| v.abs() < SILENT) {
            continue;
        }
        let audio = if rate == RATE { audio } else { crate::export::resample(&audio, 2, rate, RATE, 64) };
        mix.frames = mix.frames.max(audio.len() / 2);
        let side = |k: usize| audio.iter().skip(k).step_by(2).copied();
        let Some(room) = room else {
            for (k, front) in mix.front.iter_mut().enumerate() {
                front.resize(front.len().max(audio.len() / 2), 0.);
                front.iter_mut().zip(side(k)).for_each(|(sum, v)| *sum += v);
            }
            continue;
        };
        let place = |x: f32| Position::new(x.clamp(-1., 1.), room.y.clamp(-1., 1.), room.z.clamp(0., 1.));
        let size = room.size.clamp(0., 1.);
        if audio.chunks_exact(2).all(|f| (f[0] - f[1]).abs() < SILENT) {
            // The same sound on both sides is one source, as loud as the two were together.
            let ears = std::f32::consts::FRAC_1_SQRT_2;
            mix.voices.push(Voice { samples: side(0).map(|v| v * std::f32::consts::SQRT_2).collect(), place: place(room.x), size, ears });
        } else {
            let apart = 0.1 + 0.4 * size;
            // What the two sides have in common adds up at each ear.
            let (own, both) = audio.chunks_exact(2).fold((0f64, 0f64), |(own, both), f| {
                let (l, r) = (f64::from(f[0]), f64::from(f[1]));
                (own + (l * l + r * r) / 2., both + (l + r) * (l + r))
            });
            let ears = (own / both.max(f64::MIN_POSITIVE)).sqrt().clamp(0.5, std::f64::consts::FRAC_1_SQRT_2) as f32;
            for (k, x) in [(0, room.x - apart), (1, room.x + apart)] {
                mix.voices.push(Voice { samples: side(k).collect(), place: place(x), size, ears });
            }
        }
    }
    if mix.frames == 0 {
        return Err("Nothing to export: nothing that reaches the Master makes a sound".into());
    }
    let frames = mix.frames;
    mix.front.iter_mut().chain(mix.voices.iter_mut().map(|voice| &mut voice.samples)).for_each(|v| v.resize(frames, 0.));
    Ok(mix)
}

impl Mix {
    /// The largest sample of any channel.
    fn peak(&self) -> f32 {
        self.front.iter().chain(self.voices.iter().map(|voice| &voice.samples)).flatten().fold(0., |peak: f32, v| peak.max(v.abs()))
    }

    /// The gain of the whole master: it is only ever turned down, to the loudness and peak services accept.
    fn gain(&self, cancel: Cancel<'_>) -> Result<f32, String> {
        let layout = Layout::FiveOne;
        let speakers = layout.speakers().len();
        let gains: Vec<_> = self.voices.iter().map(|voice| pan::gains(layout, voice.place, voice.size)).collect();
        let mut meter = Meter::new(layout);
        let mut out = vec![0f32; BLOCK * speakers];
        for start in (0..self.frames).step_by(BLOCK) {
            checkpoint(cancel)?;
            let n = BLOCK.min(self.frames - start);
            for (i, frame) in out[..n * speakers].chunks_exact_mut(speakers).enumerate() {
                frame.fill(0.);
                frame[0] = self.front[0][start + i];
                frame[1] = self.front[1][start + i];
                for (voice, gains) in self.voices.iter().zip(&gains) {
                    let v = voice.samples[start + i];
                    frame.iter_mut().zip(gains).for_each(|(out, gain)| *out += v * gain);
                }
            }
            meter.process(&out[..n * speakers])?;
        }
        let over = [LOUDNESS - meter.integrated_lkfs(), PEAK - meter.true_peak_dbtp(), PEAK - 20. * f64::from(self.peak()).log10()];
        Ok(10f64.powf(over.into_iter().filter(|db| db.is_finite()).fold(0., f64::min) / 20.) as f32)
    }

    fn write_master(&self, path: &Path, cancel: Cancel<'_>) -> Result<(), String> {
        let gain = self.gain(cancel)?;
        let objects = self.voices.iter()
            .map(|voice| Object { points: vec![Point { seconds: 0., position: voice.place }], size: voice.size, mode: BinauralMode::Near }).collect();
        let scene = Scene { bed: Layout::SevenOneTwo, objects };
        let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
        let mut writer = scene.writer(BufWriter::new(file), self.frames as u64).map_err(|e| e.to_string())?;
        let channels = BED + self.voices.len();
        let mut out = vec![0i32; BLOCK * channels];
        for start in (0..self.frames).step_by(BLOCK) {
            checkpoint(cancel)?;
            let n = BLOCK.min(self.frames - start);
            for (i, frame) in out[..n * channels].chunks_exact_mut(channels).enumerate() {
                let whole = |v: f32| (f64::from(v * gain) * 8_388_608.).round().clamp(-8_388_608., 8_388_607.) as i32;
                frame[0] = whole(self.front[0][start + i]);
                frame[1] = whole(self.front[1][start + i]);
                for (out, voice) in frame[BED..].iter_mut().zip(&self.voices) {
                    *out = whole(voice.samples[start + i]);
                }
            }
            writer.write_samples(&out[..n * channels]).map_err(|e| e.to_string())?;
        }
        writer.finish().map_err(|e| e.to_string())?.flush().map_err(|e| e.to_string())
    }

    fn write_headphones(&self, path: &Path, cancel: Cancel<'_>) -> Result<(), String> {
        let mut out: Vec<f32> = self.front[0].iter().zip(&self.front[1]).flat_map(|(l, r)| [*l, *r]).collect();
        let mut ears = vec![[0f32; 2]; BLOCK];
        for voice in &self.voices {
            let mut head = Binaural::new(RATE).ok_or("Unsupported sample rate")?;
            for (samples, out) in voice.samples.chunks(BLOCK).zip(out.chunks_mut(BLOCK * 2)) {
                checkpoint(cancel)?;
                let ears = &mut ears[..samples.len()];
                head.process(samples, ears, voice.place, BinauralMode::Near).map_err(|_| "Unequal audio blocks")?;
                out.iter_mut().zip(ears.iter().flatten()).for_each(|(sum, v)| *sum += v * voice.ears);
            }
        }
        let peak = out.iter().fold(0f32, |peak, v| peak.max(v.abs()));
        let limit = 10f32.powf(PEAK as f32 / 20.);
        if peak > limit {
            out.iter_mut().for_each(|v| *v *= limit / peak);
        }
        let mut file = std::fs::File::create(path).map_err(|e| e.to_string())?;
        os_engine::wav::write_f32_stereo(&mut file, RATE, &out).map_err(|e| e.to_string())
    }
}

/// Writes the file of `plan` from the inserts' outputs, whole or not at all.
pub fn write(plan: &Plan, job: &Job, rate: u32, tracks: Vec<Vec<f32>>, cancel: Cancel<'_>) -> Result<Vec<PathBuf>, String> {
    let mix = gather(plan, rate, tracks, cancel)?;
    std::fs::create_dir_all(&job.folder).map_err(|e| format!("{}: {e}", job.folder.display()))?;
    let path = job.folder.join(format!("{}.wav", job.name));
    let part = job.folder.join(format!(".{}.part", job.name));
    let written = if plan.master { mix.write_master(&part, cancel) } else { mix.write_headphones(&part, cancel) };
    if let Err(error) = written.and_then(|()| std::fs::rename(&part, &path).map_err(|e| e.to_string())) {
        let _ = std::fs::remove_file(&part);
        return Err(error);
    }
    Ok(vec![path])
}

/// The inserts that make up the mix, in mixer order: those whose sound goes straight to the Master. Where all of it goes
/// through one bus first, as in the template's MIX BUS, those that feed that bus, unless the bus itself has a place.
pub fn sources(s: &State) -> Vec<u16> { parts_of(s).1 }

/// Where the mix comes together (the Master or that one bus) and the `sources` that feed it.
fn parts_of(s: &State) -> (u16, Vec<u16>) {
    let played = |n: u16| s.project.channels.iter().any(|ch| ch.kind != os_model::ChannelKind::Automation && ch.mixer_track == n);
    let split_to = |n: u16| s.project.channels.iter().any(|ch| ch.kind != os_model::ChannelKind::Automation && ch.misc.split_outputs && ch.mixer_track > 0 && ch.mixer_track < n);
    let fed = |n: u16| played(n) || s.project.mixer.iter().any(|m| m.index != n && m.routes.contains(&n));
    let feeding = |to: u16| -> Vec<u16> {
        s.project.mixer.iter().filter(|m| m.index > 0 && m.index != to && !m.clip_fx && m.routes.contains(&to) && fed(m.index)).map(|m| m.index).collect()
    };
    let video = s.project.arrangement().is_some_and(|a| a.timeline.videos.iter().any(|v| v.audio));
    // Stop at `to` when anything besides `bus` reaches it (a channel, a clip-effect or split-output insert, or video sound).
    let extra_to = |to: u16, bus: u16| {
        played(to)
            || split_to(to)
            || (to == 0 && video)
            || s.project.mixer.iter().any(|m| {
                m.index > 0 && m.index != to && m.index != bus && m.routes.contains(&to)
                    && ((m.clip_fx && fed(m.index)) || split_to(m.index))
            })
    };
    let (mut to, mut found) = (0, feeding(0));
    // Each bus is passed once: a mixer has no more of them than inserts.
    for _ in 0..s.project.mixer.len() {
        let [bus] = found[..] else { break };
        let before = feeding(bus);
        if extra_to(to, bus) || played(bus) || before.is_empty() || room(s, bus).is_some() { break; }
        (to, found) = (bus, before);
    }
    (to, found)
}

fn room(s: &State, insert: u16) -> Option<Room> { mixer::track(s, insert)?.room }

#[derive(Debug, Clone, Default)]
pub struct View {
    selected: u16,
    /// The first insert of the list in view.
    first: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Room,
    Height,
    Size,
    Row(u16),
    Toggle(u16),
    Master,
    Headphones,
}

pub const SIZE: (f32, f32) = (690., 462.);
const ROW: f32 = 27.;
const DOT: f32 = 11.;

struct Parts {
    room: Rect,
    height: Rect,
    size: Rect,
    list: Rect,
}

fn parts(r: Rect) -> Parts {
    let room = Rect::new(r.x + 20., r.y + 44., 324., 324.);
    let height = Rect::new(room.right() + 18., room.y, 20., room.h);
    let size = Rect::new(room.x + 76., room.bottom() + 16., room.w - 76., 20.);
    let list = Rect::new(height.right() + 26., room.y, r.right() - 20. - height.right() - 26., ROW * 12.);
    Parts { room, height, size, list }
}

/// Where a place is drawn in the room seen from above, the front at the top.
fn dot(room: Rect, place: Room) -> (f32, f32) {
    let r = room.inset(DOT + 3.);
    (r.cx() + place.x * r.w / 2., r.cy() - place.y * r.h / 2.)
}

pub fn open(app: &mut App) {
    let Some(&selected) = sources(&app.state).first() else {
        app.state.message = Some("Send a channel to a mixer insert first: the room holds the inserts that feed the Master".into());
        return app.invalidate();
    };
    app.state.dialogs.push(Modal::new(Body::Immersive(View { selected, first: 0 })));
    app.invalidate();
}

fn view(app: &mut App) -> Option<&mut View> {
    match &mut app.state.dialogs.last_mut()?.body {
        Body::Immersive(view) => Some(view),
        _ => None,
    }
}

fn record(s: &mut State, insert: u16, name: &'static str) {
    if let Some(copy) = mixer::channel_copy(s, insert) {
        history::record(s, name, Snap::MixerChannel(Box::new(copy)));
    }
}

fn set(s: &mut State, insert: u16, place: Option<Room>) {
    if let Some(track) = mixer::track_mut(s, insert) {
        track.room = place;
    }
}

/// Where an insert starts in the room: in front, as far aside as its pan.
fn start(s: &State, insert: u16) -> Room {
    let pan = mixer::track(s, insert).and_then(|m| m.pan).unwrap_or(0.);
    Room { x: pan.clamp(-1., 1.) as f32, y: 1., z: 0., size: 0.2 }
}

pub fn press(app: &mut App, hit: Hit, x: f32, y: f32) {
    let Some(selected) = view(app).map(|view| view.selected) else { return };
    match hit {
        Hit::Row(insert) => {
            if let Some(view) = view(app) { view.selected = insert; }
        }
        Hit::Toggle(insert) => {
            let now = room(&app.state, insert);
            record(&mut app.state, insert, if now.is_some() { "Take out of the room" } else { "Place in the room" });
            let place = if now.is_some() { None } else { Some(start(&app.state, insert)) };
            set(&mut app.state, insert, place);
            if let Some(view) = view(app) { view.selected = insert; }
        }
        Hit::Room | Hit::Height | Hit::Size => {
            let Some(r) = app.state.dialogs.last().map(|m| m.rect.get()) else { return };
            let mut insert = selected;
            if hit == Hit::Room {
                let area = parts(r).room;
                let near = |n: &u16| room(&app.state, *n).map(|place| { let (dx, dy) = dot(area, place); (dx - x).hypot(dy - y) });
                let close = sources(&app.state).into_iter().filter_map(|n| near(&n).map(|d| (n, d))).filter(|(_, d)| *d <= DOT + 4.).min_by(|a, b| a.1.total_cmp(&b.1));
                if let Some((n, _)) = close {
                    insert = n;
                    if let Some(view) = view(app) { view.selected = n; }
                }
            }
            record(&mut app.state, insert, "Move in the room");
            if room(&app.state, insert).is_none() {
                let place = start(&app.state, insert);
                set(&mut app.state, insert, Some(place));
            }
            app.drag = Some(Drag::Immersive(hit));
            drag(app, hit, x, y);
        }
        Hit::Master => export(app, true),
        Hit::Headphones => export(app, false),
    }
    app.invalidate();
}

pub fn drag(app: &mut App, hit: Hit, x: f32, y: f32) {
    let Some(r) = app.state.dialogs.last().map(|m| m.rect.get()) else { return };
    let Some(insert) = view(app).map(|view| view.selected) else { return };
    let Some(mut place) = room(&app.state, insert) else { return };
    let p = parts(r);
    match hit {
        Hit::Room => {
            let area = p.room.inset(DOT + 3.);
            let snap = |v: f32| { let v = v.clamp(-1., 1.); if v.abs() < 0.04 { 0. } else { v } };
            (place.x, place.y) = (snap((x - area.cx()) / (area.w / 2.)), snap((area.cy() - y) / (area.h / 2.)));
        }
        Hit::Height => place.z = ((p.height.bottom() - 10. - y) / (p.height.h - 20.)).clamp(0., 1.),
        Hit::Size => place.size = ((x - p.size.x - 10.) / (p.size.w - 20.)).clamp(0., 1.),
        _ => return,
    }
    set(&mut app.state, insert, Some(place));
    app.invalidate();
}

pub fn wheel(app: &mut App, dy: f32) -> bool {
    let last = sources(&app.state).len().saturating_sub(12);
    let Some(view) = view(app) else { return false };
    view.first = if dy > 0. { view.first.saturating_sub(1) } else { (view.first + 1).min(last) };
    app.invalidate();
    true
}

fn export(app: &mut App, master: bool) {
    let s = &app.state;
    let (bus, found) = parts_of(s);
    let places: Vec<_> = found.into_iter().map(|insert| (insert, room(s, insert))).collect();
    let folder = crate::playlist::render_dir(s);
    let song = s.path.as_ref().and_then(|p| p.file_stem()).map_or_else(|| "Untitled".into(), |name| name.to_string_lossy().into_owned());
    let base = format!("{song} {}", if master { "immersive master" } else { "for headphones" });
    let name = crate::export::available_name(&base, |name| folder.join(format!("{name}.wav")).try_exists());
    let name = match name {
        Ok(name) => name,
        Err(error) => {
            app.state.message = Some(format!("Immersive mix: {error}"));
            return;
        }
    };
    let mut job = crate::pattern_render::job(s, &folder, &name);
    job.options.split = true;
    job.options.split_master = false;
    job.options.reveal = !cfg!(test);
    job.immersive = Some(Plan { master, bus, places });
    app.state.dialogs.pop();
    app.drag = None;
    app.start_export(job, true);
}

pub fn paint(ui: &mut Ui, s: &State, r: Rect, view: &View) {
    let p = parts(r);
    let t = ui.t;
    let (panel, line, dim) = (t.menu_panel, t.text_dim.with_alpha(70), t.text_dim);
    let hit = |ui: &mut Ui, r: Rect, h: Hit, hint: &str| ui.hit(r, Action::Dlg(DHit::Immersive(h)), hint.to_owned());
    // The room from above: the front at the top, the listener in the middle.
    ui.c.fill_rrect(p.room, 8., panel);
    ui.c.stroke_rrect(p.room, 8., 1., line);
    ui.c.line(p.room.cx() - 70., p.room.y + 1.5, p.room.cx() + 70., p.room.y + 1.5, 3., dim);
    let (cx, cy) = (p.room.cx(), p.room.cy());
    for share in [0.33, 0.66] {
        ui.c.stroke_circle(cx, cy, p.room.w / 2. * share, 1., line);
    }
    ui.c.fill_circle(cx, cy, 8., dim);
    ui.c.line(cx - 3., cy - 7., cx, cy - 11.5, 2., dim);
    ui.c.line(cx, cy - 11.5, cx + 3., cy - 7., 2., dim);
    hit(ui, p.room, Hit::Room, "Drag an insert around the listener");
    let inserts = sources(s);
    let color = |n: u16| mixer::track(s, n).and_then(|m| m.color).map_or(t.main(), |c| Color::rgb(u32::from(c.r) << 16 | u32::from(c.g) << 8 | u32::from(c.b)));
    let ink = |c: Color| if 3 * u32::from(c.r) + 6 * u32::from(c.g) + u32::from(c.b) > 1500 { Color::rgb(0x101010) } else { Color::rgb(0xffffff) };
    let mut placed: Vec<u16> = inserts.iter().copied().filter(|&n| room(s, n).is_some()).collect();
    placed.sort_by_key(|&n| n == view.selected);
    for &n in &placed {
        let place = room(s, n).unwrap();
        let (x, y) = dot(p.room, place);
        let face = color(n);
        ui.c.fill_circle(x, y, DOT + 26. * place.size, face.with_alpha(40));
        ui.c.fill_circle(x, y, DOT, face);
        if n == view.selected {
            ui.c.stroke_circle(x, y, DOT + 2.5, 2., t.text);
        }
        ui.c.text_center(Font::new(11), Rect::new(x - DOT, y - DOT, 2. * DOT, 2. * DOT), ink(face), &n.to_string());
    }
    // The selected insert's height and size.
    let chosen = room(s, view.selected);
    let knob = |ui: &mut Ui, x: f32, y: f32| ui.c.fill_circle(x, y, 8., if chosen.is_some() { t.text } else { dim.with_alpha(90) });
    let place = chosen.unwrap_or(Room { x: 0., y: 1., z: 0., size: 0. });
    let small = Font::new(12);
    ui.c.fill_rrect(Rect::new(p.height.cx() - 2., p.height.y + 10., 4., p.height.h - 20.), 2., panel);
    let level = p.height.bottom() - 10. - place.z * (p.height.h - 20.);
    if chosen.is_some() {
        ui.c.fill_rrect(Rect::new(p.height.cx() - 2., level, 4., p.height.bottom() - 10. - level), 2., t.main());
    }
    knob(ui, p.height.cx(), level);
    hit(ui, p.height, Hit::Height, "Height of the selected insert");
    let lang = crate::prefs::language::Language::current();
    ui.c.text_center(small, Rect::new(p.height.cx() - 30., p.size.y, 60., p.size.h), dim, lang.text("Height"));
    let size_label = lang.text("Size");
    let size_font = ui.c.fit_font(small, size_label, 70.);
    let sy = p.size.cy() - ui.c.line_height(size_font) / 2.;
    ui.c.text_clip(size_font, p.room.x, sy, 70., dim, size_label);
    ui.c.fill_rrect(Rect::new(p.size.x + 10., p.size.cy() - 2., p.size.w - 20., 4.), 2., panel);
    let along = p.size.x + 10. + place.size * (p.size.w - 20.);
    if chosen.is_some() {
        ui.c.fill_rrect(Rect::new(p.size.x + 10., p.size.cy() - 2., along - p.size.x - 10., 4.), 2., t.main());
    }
    knob(ui, along, p.size.cy());
    hit(ui, p.size, Hit::Size, "Size of the selected insert");
    // The inserts: a dot takes one into the room or back to the stereo front.
    for (k, &n) in inserts.iter().skip(view.first).take(12).enumerate() {
        let row = Rect::new(p.list.x, p.list.y + k as f32 * ROW, p.list.w, ROW - 3.);
        if n == view.selected {
            ui.c.fill_rrect(row, 5., t.main().with_alpha(60));
        }
        hit(ui, row, Hit::Row(n), "Select this insert");
        let (x, y) = (row.x + 16., row.cy());
        if room(s, n).is_some() { ui.c.fill_circle(x, y, 7., color(n)); } else { ui.c.stroke_circle(x, y, 6.5, 1.5, color(n)); }
        hit(ui, Rect::new(row.x, row.y, 32., row.h), Hit::Toggle(n), "In the room, or in the stereo front");
        let high = ui.c.line_height(Font::new(13));
        ui.c.text_clip(Font::new(13), row.x + 34., (row.cy() - high / 2.).round(), row.w - 42., t.text, &mixer::name(s, n));
    }
    let button = |ui: &mut Ui, rect: Rect, label: &str, h: Hit, main: bool| {
        ui.c.fill_rrect(rect, 5., if main { t.main() } else { t.button });
        ui.c.text_center(Font::new(13), rect, if main { t.on_main() } else { t.text }, crate::prefs::language::Language::current().text(label));
        hit(ui, rect, h, label);
    };
    let y = r.bottom() - 44.;
    button(ui, Rect::new(r.right() - 20. - 150., y, 150., 30.), "Export master", Hit::Master, true);
    button(ui, Rect::new(r.right() - 20. - 150. - 10. - 170., y, 170., 30.), "Export for headphones", Hit::Headphones, false);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, seconds: f32, left: f32, right: f32) -> Vec<f32> {
        (0..(seconds * RATE as f32) as usize).flat_map(|i| { let v = (std::f32::consts::TAU * hz * i as f32 / RATE as f32).sin(); [v * left, v * right] }).collect()
    }

    fn job(dir: &Path) -> Job {
        let mut job = Job::wav(&dir.join("Song immersive master.wav"));
        job.folder = dir.to_path_buf();
        job
    }

    #[test]
    fn the_master_holds_the_front_and_each_placed_sound() {
        let dir = tempfile::tempdir().unwrap();
        let behind = Room { x: -0.8, y: -1., z: 0.5, size: 0. };
        let plan = Plan { master: true, bus: 0, places: vec![(1, None), (2, Some(behind)), (3, Some(Room { x: 1., y: 0., z: 1., size: 1. })), (4, None)] };
        // What arrives at the Master from elsewhere, then insert 2, insert 3 in stereo, and two that are not asked for.
        let tracks = vec![tone(440., 2., 0.5, 0.5), vec![], tone(300., 1., 0.25, 0.25), tone(700., 2., 0.2, 0.1), vec![0.; 100], tone(99., 3., 1., 1.)];
        let files = write(&plan, &job(dir.path()), RATE, tracks, None).unwrap();
        assert_eq!(files, [dir.path().join("Song immersive master.wav")]);
        let (scene, mut reader) = os_immersive::adm::open(std::fs::File::open(&files[0]).unwrap()).unwrap();
        assert_eq!((scene.bed, scene.objects.len(), reader.channels, reader.frames), (Layout::SevenOneTwo, 3, 13, 96000));
        let place = |k: usize| scene.objects[k].points[0].position;
        assert!((place(0).x + 0.8).abs() < 1e-3 && (place(0).y + 1.).abs() < 1e-3 && (place(0).z - 0.5).abs() < 1e-3, "{:?}", place(0));
        assert!((place(1).x - 0.5).abs() < 1e-3 && (place(2).x - 1.).abs() < 1e-3, "a stereo sound is two objects side by side");
        let mut samples = vec![0; 13 * 96000];
        let mut read = 0;
        while read < samples.len() {
            let n = reader.read_samples(&mut samples[read..]).unwrap();
            assert!(n > 0);
            read += n;
        }
        let level = |k: usize| (samples.iter().skip(k).step_by(13).map(|v| f64::from(*v).powi(2)).sum::<f64>()).sqrt();
        assert!((2..10).all(|k| level(k) == 0.), "only the front of the bed sounds");
        // The mono sound became one object of the same power; the stereo one kept its sides.
        assert!((level(10) / level(0) - 0.25 * 2f64.sqrt() / 0.5 / 2f64.sqrt()).abs() < 0.01 && (level(11) / level(12) - 2.).abs() < 0.01);
        // Turned down to what services accept, and no file left half written.
        let mut meter = Meter::new(Layout::FiveOne);
        let gains: Vec<_> = scene.objects.iter().map(|o| pan::gains(Layout::FiveOne, o.points[0].position, o.size)).collect();
        for frame in samples.chunks_exact(13) {
            let v = |k: usize| frame[k] as f32 / 8_388_608.;
            let mut out = [v(0), v(1), 0., 0., 0., 0.];
            for (k, gains) in gains.iter().enumerate() { out.iter_mut().zip(gains).for_each(|(o, g)| *o += v(10 + k) * g); }
            meter.process(&out).unwrap();
        }
        assert!((meter.integrated_lkfs() - LOUDNESS).abs() < 0.1 && meter.true_peak_dbtp() <= PEAK + 0.1, "{} {}", meter.integrated_lkfs(), meter.true_peak_dbtp());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn headphones_hear_the_side_a_sound_is_on() {
        let dir = tempfile::tempdir().unwrap();
        let right = Room { x: 1., y: 0., z: 0., size: 0. };
        for (places, louder) in [(vec![(1, Some(right))], true), (vec![(1, None)], false)] {
            let mut tracks = vec![vec![], tone(2000., 1., 0.9, 0.9)];
            if !louder { tracks.swap(0, 1); }
            let files = write(&Plan { master: false, bus: 0, places }, &job(dir.path()), RATE, tracks, None).unwrap();
            let sound = os_engine::sample::load(&files[0]).unwrap();
            let energy = |v: &[f32]| v.iter().map(|v| v * v).sum::<f32>();
            let sides = (energy(&sound.left), energy(&sound.right));
            assert_eq!(sides.1 > 1.5 * sides.0, louder, "{sides:?}");
            assert!(sound.left.iter().chain(sound.right.iter()).all(|v| v.abs() <= 0.892));
        }
        assert!(write(&Plan { master: false, bus: 0, places: vec![(1, None)] }, &job(dir.path()), RATE, vec![vec![0.; 9], vec![]], None).is_err());
    }

    #[test]
    fn a_sound_placed_in_front_keeps_its_level_in_headphones() {
        let dir = tempfile::tempdir().unwrap();
        let front = Room { x: 0., y: 1., z: 0., size: 0.2 };
        for (left, right) in [(0.3, 0.3), (0.3, 0.27), (0.3, 0.)] {
            let level = |place: Option<Room>| {
                let mut tracks = vec![vec![], tone(100., 1., left, right)];
                if place.is_none() { tracks.swap(0, 1); }
                let files = write(&Plan { master: false, bus: 0, places: vec![(1, place)] }, &job(dir.path()), RATE, tracks, None).unwrap();
                let sound = os_engine::sample::load(&files[0]).unwrap();
                10. * (sound.left.iter().chain(sound.right.iter()).map(|v| v * v).sum::<f32>() / sound.left.len() as f32).log10()
            };
            let (plain, placed) = (level(None), level(Some(front)));
            assert!((plain - placed).abs() < 1., "{left} {right}: {plain} and {placed} dB");
        }
    }

    #[test]
    fn the_buttons_export_the_song_from_its_mixer_inserts() {
        use os_model::{ChannelKind, Clip, ClipSource};
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("Source.wav");
        let wave: Vec<f32> = (0..44100).flat_map(|i| { let v = (i as f32 * 0.073).sin() * 0.3; [v, v * 0.7] }).collect();
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 44100, &wave).unwrap();
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        app.state.tempo = 120.;
        app.state.path = Some(dir.path().join("Film.lmn"));
        crate::playlist::arr_mut(&mut app.state).clips.clear();
        for i in 0..2u16 {
            let ch = &mut app.state.project.channels[usize::from(i)];
            (ch.kind, ch.mixer_track, ch.sample_path) = (ChannelKind::AudioClip, i + 1, Some(wav.to_string_lossy().into_owned()));
            ch.sound.sampler_flags = Some(os_model::ChannelSound::AUDIO_CLIP_FLAGS);
            let source = ClipSource::Channel(ch.index);
            crate::playlist::arr_mut(&mut app.state).clips.push(Clip::new(192 * u32::from(i), 192, i, source));
        }
        set(&mut app.state, 2, Some(Room { x: -1., y: 0., z: 0., size: 0. }));
        for master in [true, false] {
            open(&mut app);
            press(&mut app, if master { Hit::Master } else { Hit::Headphones }, 0., 0.);
            assert!(app.state.dialogs.is_empty() && app.export.is_some(), "{:?}", app.state.message);
            let started = std::time::Instant::now();
            while app.export.is_some() {
                assert!(started.elapsed().as_secs() < 60);
                app.export_tick();
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        let made = dir.path().join("Rendered");
        let (scene, mut reader) = os_immersive::adm::open(std::fs::File::open(made.join("Film immersive master.wav")).unwrap()).unwrap();
        let sides: Vec<_> = scene.objects.iter().map(|o| (o.points[0].position.x * 10.).round()).collect();
        assert_eq!(sides, [-10., -9.], "the insert at the left wall, its two sides next to each other");
        // Two seconds of song at 48 kHz: the front plays in the first, the placed insert in the second.
        assert!((96000..200_000).contains(&reader.frames), "{}", reader.frames);
        let mut samples = vec![0; 12 * 96000];
        let mut read = 0;
        while read < samples.len() { read += reader.read_samples(&mut samples[read..]).unwrap(); }
        let level = |channel: usize, second: usize| samples[12 * 48000 * second..12 * 48000 * (second + 1)].iter().skip(channel).step_by(12).map(|v| f64::from(*v).powi(2)).sum::<f64>().sqrt();
        assert!(level(0, 0) > 100. * level(0, 1) && level(10, 1) > 100. * level(10, 0), "{} {} {} {}", level(0, 0), level(0, 1), level(10, 0), level(10, 1));
        assert!((level(11, 1) / level(10, 1) - 0.7).abs() < 0.02);
        let sound = os_engine::sample::load(&made.join("Film for headphones.wav")).unwrap();
        let energy = |v: &[f32]| v[48000..96000].iter().map(|v| v * v).sum::<f32>();
        assert!(energy(&sound.left) > 1.5 * energy(&sound.right), "heard on the left");
    }

    /// A sound that no insert carries, a new track's file, is in the front; one sent at nothing is not heard at all.
    #[test]
    fn the_front_holds_all_that_reaches_the_master() {
        use os_model::{ChannelKind, Clip, ClipSource};
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("Source.wav");
        let wave: Vec<f32> = (0..44100).flat_map(|i| { let v = (i as f32 * 0.073).sin() * 0.3; [v, v] }).collect();
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 44100, &wave).unwrap();
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        app.state.tempo = 120.;
        app.state.path = Some(dir.path().join("Film.lmn"));
        crate::playlist::arr_mut(&mut app.state).clips.clear();
        // One second each: into the Master, a placed insert, an insert whose send is a sidechain only.
        for (i, insert) in [(0u16, 0u16), (1, 2), (2, 3)] {
            let ch = &mut app.state.project.channels[usize::from(i)];
            (ch.kind, ch.mixer_track, ch.sample_path) = (ChannelKind::AudioClip, insert, Some(wav.to_string_lossy().into_owned()));
            ch.sound.sampler_flags = Some(os_model::ChannelSound::AUDIO_CLIP_FLAGS);
            let source = ClipSource::Channel(ch.index);
            crate::playlist::arr_mut(&mut app.state).clips.push(Clip::new(192 * u32::from(i), 192, i, source));
        }
        set(&mut app.state, 2, Some(Room { x: 0., y: 1., z: 0., size: 0. }));
        mixer::track_mut(&mut app.state, 3).unwrap().send_levels = vec![(0, 0.)];
        open(&mut app);
        press(&mut app, Hit::Headphones, 0., 0.);
        let started = std::time::Instant::now();
        while app.export.is_some() {
            assert!(started.elapsed().as_secs() < 60);
            app.export_tick();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let sound = os_engine::sample::load(&dir.path().join("Rendered/Film for headphones.wav")).unwrap();
        let level = |second: usize| (sound.left.iter().skip(48000 * second + 2400).take(43200).map(|v| v * v).sum::<f32>() / 43200.).sqrt();
        let (master, placed, sidechain) = (level(0), level(1), level(2));
        assert!(master > 0.05 && sidechain < 1e-4, "{master} {placed} {sidechain}");
        assert!((20. * (placed / master).log10()).abs() < 1.5, "in front it is as loud as in the stereo mix: {master} {placed}");
    }

    #[test]
    fn a_single_bus_before_the_master_gives_way_to_what_feeds_it() {
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        for ch in app.state.project.channels.iter_mut() { ch.mixer_track = 4; }
        app.state.project.channels[0].mixer_track = 2;
        app.state.project.channels[1].mixer_track = 3;
        for (insert, to) in [(2, 1), (3, 1), (4, 1), (1, 0)] { mixer::track_mut(&mut app.state, insert).unwrap().routes = vec![to]; }
        assert_eq!(sources(&app.state), [2, 3, 4], "all of it goes through insert 1");
        // A place that the bus already has keeps it whole, and so does a sound that plays right into it.
        set(&mut app.state, 1, Some(Room { x: 0., y: 1., z: 0., size: 0.2 }));
        assert_eq!(sources(&app.state), [1]);
        set(&mut app.state, 1, None);
        // A channel on the Master stops at the Master, unless it is only automation.
        let saved = app.state.project.channels[0].mixer_track;
        app.state.project.channels[0].mixer_track = 0;
        assert_eq!(sources(&app.state), [1]);
        let kind = std::mem::replace(&mut app.state.project.channels[0].kind, os_model::ChannelKind::Automation);
        assert_eq!(sources(&app.state), [3, 4]);
        app.state.project.channels[0].kind = kind;
        app.state.project.channels[0].mixer_track = saved;
        // A clip-effect insert fed by a channel and routed to the Master stops there too.
        mixer::track_mut(&mut app.state, 5).unwrap().clip_fx = true;
        mixer::track_mut(&mut app.state, 5).unwrap().routes = vec![0];
        app.state.project.channels[0].mixer_track = 5;
        assert_eq!(sources(&app.state), [1]);
        mixer::track_mut(&mut app.state, 5).unwrap().clip_fx = false;
        app.state.project.channels[0].mixer_track = saved;
        app.state.project.channels[1].mixer_track = 1;
        assert_eq!(sources(&app.state), [1]);
        // Two ways to the Master: both are parts of the mix.
        mixer::track_mut(&mut app.state, 2).unwrap().routes = vec![0];
        assert_eq!(sources(&app.state), [1, 2]);
    }

    #[test]
    fn the_room_places_moves_saves_and_undoes() {
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        app.state.project.channels[0].mixer_track = 2;
        app.state.project.channels[1].mixer_track = 3;
        open(&mut app);
        let inserts = sources(&app.state);
        assert!(inserts.contains(&2) && inserts.contains(&3) && !inserts.contains(&0), "{inserts:?}");
        let Ok(mut c) = os_ui::Canvas::new(1280, 800, 1.) else { return };
        app.paint(&mut c, None);
        let area = parts(app.state.dialogs.last().unwrap().rect.get()).room;
        press(&mut app, Hit::Toggle(3), 0., 0.);
        assert_eq!(room(&app.state, 3), Some(Room { x: 0., y: 1., z: 0., size: 0.2 }));
        // Taken by its dot at the front and let go at the right wall, a little behind.
        press(&mut app, Hit::Row(2), 0., 0.);
        let (x, y) = dot(area, room(&app.state, 3).unwrap());
        press(&mut app, Hit::Room, x + 3., y);
        drag(&mut app, Hit::Room, area.right() + 50., area.cy() + (area.h / 2. - DOT - 3.) / 2.);
        let place = room(&app.state, 3).unwrap();
        assert!(place.x == 1. && (place.y + 0.5).abs() < 0.01 && room(&app.state, 2).is_none(), "{place:?}");
        app.paint(&mut c, None);
        if let Some(dir) = std::env::var_os("OS_SHOT_DIR") {
            for (n, x, y, z) in [(2, -0.6, 0.7, 0.), (3, 0.9, -0.5, 0.6)] { set(&mut app.state, n, Some(Room { x, y, z, size: 0.3 })); }
            app.paint(&mut c, None);
            c.pixmap.save_png(PathBuf::from(dir).join("immersive-mix.png")).unwrap();
            for n in [2, 3] { set(&mut app.state, n, (n == 3).then_some(place)); }
        }
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Room.lmn");
        app.state.dialogs.clear();
        app.state.path = Some(path.clone());
        app.save(false);
        app.open(path);
        assert_eq!((room(&app.state, 2), room(&app.state, 3)), (None, Some(place)));
    }
}
