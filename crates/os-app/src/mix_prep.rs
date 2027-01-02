// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Review offline stem analysis before changing the current arrangement.
use crate::{
    app::{Action, App, State, Ui},
    dialog::{Answer, Body, DHit, Field, Kind, Modal, Reply},
    history::{self, Snap},
    mix_assistant::Role,
    mixer, playlist as pl,
    sound_role::{self, Stretch},
    strip_silence::{self, BLOCK_MS},
};
use os_model::{Channel, ChannelKind, Clip, ClipSource};
use os_ui::{Font, Rect};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::SystemTime,
};
use winit::keyboard::{Key, NamedKey};

pub(crate) const VISIBILITY: &str = "visible_playlist-mix-prep";
pub(crate) mod routing;
use routing::{Mode, plan as plan_routes};
pub(crate) const ROUTING_VISIBILITY: &str = "visible_mix-prep-routing";
const TITLE: &str = "Mix Prep";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hit {
    Names,
    Routes,
    Routing(Mode),
    Bus(usize),
    Reassign,
    Gain,
    Silence,
    Split,
    Detect,
    Include(usize),
    Destination(usize),
    Edit(Edit),
    Page(bool),
    Cancel,
    Apply,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Destination {
    Auto,
    New,
    Track(u16),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Edit {
    Name(usize),
    Role(usize),
    Target,
    Ceiling,
    Threshold,
    Fade,
}

#[derive(Clone)]
struct Source {
    index: usize,
    clip: Clip,
    channel: Channel,
    file: Stretch,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct FileStamp(u64, SystemTime);
impl FileStamp {
    fn read(path: &str) -> Option<Self> {
        let info = std::fs::metadata(path).ok()?;
        info.is_file()
            .then_some(Self(info.len(), info.modified().ok()?))
    }
}

struct Levels {
    peak: f64,
    rms: f64,
    blocks: Vec<f32>,
    stamp: FileStamp,
}

struct Row {
    source: Source,
    original_name: String,
    name: String,
    role: String,
    role_source: &'static str,
    manual_name: bool,
    manual_role: bool,
    include: bool,
    levels: Option<Result<Levels, String>>,
}

enum Event {
    Levels(usize, Result<Levels, String>),
    AnalysisDone,
    DetectorProgress(String),
    DetectionDone(Result<Vec<(usize, String)>, String>),
}

pub(crate) struct Form {
    rows: Vec<Row>,
    arrangement: u16,
    tempo: f64,
    ppq: u16,
    stop: Arc<AtomicBool>,
    events: mpsc::Receiver<Event>,
    send: mpsc::Sender<Event>,
    measuring: bool,
    detecting: bool,
    detector_ready: bool,
    detector_stop: Option<Arc<AtomicBool>>,
    names: bool,
    mode: Mode,
    buses: [bool; 4],
    reassign: bool,
    overrides: BTreeMap<u16, Destination>,
    gain: bool,
    silence: bool,
    split: bool,
    target: f64,
    ceiling: f64,
    threshold: Option<f64>,
    fade: f64,
    edit: Option<(Edit, Field)>,
    offset: usize,
    visible_rows: std::cell::Cell<usize>,
    message: String,
    skipped: usize,
}
impl Drop for Form {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(stop) = &self.detector_stop {
            stop.store(true, Ordering::Relaxed);
        }
    }
}

fn send(tx: &mpsc::Sender<Event>, event: Event) {
    if tx.send(event).is_ok() {
        os_host::wake();
    }
}

pub(crate) fn from_playlist(app: &mut App, anchor: usize) {
    let selected = &app.state.playlist.sel;
    let indices = if selected.contains(&anchor) {
        selected.clone()
    } else {
        vec![anchor]
    };
    open(app, indices, true, false);
}

pub(crate) fn from_assistant(app: &mut App, inserts: Option<&[u16]>) -> bool {
    let indices = pl::clips(&app.state)
        .iter()
        .enumerate()
        .filter_map(|(i, clip)| {
            let ClipSource::Channel(n) = clip.source else {
                return None;
            };
            let route = app.state.project.channel(n)?.mixer_track;
            (route > 0 && inserts.is_none_or(|selected| selected.contains(&route))).then_some(i)
        })
        .collect();
    open(app, indices, false, true)
}

fn protected(s: &State, track: u16) -> bool {
    pl::track_info(s, track).is_some_and(|t| t.locked || t.frozen.is_some() || t.comp.is_some())
        || crate::comping::parent(s, track).is_some()
}

fn label_role(name: &str) -> Option<&'static str> {
    let role = Role::guess(name, false);
    match role {
        Role::Unknown | Role::General => None,
        _ => Some(role.label()),
    }
}

fn clean_name(name: &str) -> String {
    name.split_whitespace()
        .map(|word| word.trim_matches('_'))
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn open(app: &mut App, mut indices: Vec<usize>, routes: bool, assistant: bool) -> bool {
    if !crate::workspace_visibility::shown(VISIBILITY) {
        return false;
    }
    let s = &app.state;
    let Some(arrangement) = s.project.arrangement().map(|a| a.number) else {
        return false;
    };
    indices.sort_unstable();
    indices.dedup();
    let mut skipped = 0;
    let rows = indices
        .into_iter()
        .filter_map(|index| {
            let clip = pl::clips(s).get(index)?;
            let ClipSource::Channel(id) = clip.source else {
                return None;
            };
            let channel = s.project.channel(id)?;
            if channel.kind != ChannelKind::AudioClip {
                return None;
            }
            let (start_ms, end_ms) = pl::window(s, clip);
            let path = channel.sample_path.as_deref().filter(|p| !p.is_empty());
            if protected(s, clip.track) || crate::ara::is(channel) || path.is_none() {
                skipped += 1;
                return None;
            }
            let path = path?;
            let original_name = pl::clip_name(s, clip).into_owned();
            let file_name = Path::new(path)
                .file_stem()
                .and_then(|p| p.to_str())
                .unwrap_or_default();
            let (role, role_source) = label_role(&original_name)
                .map(|name| (name, "Label"))
                .or_else(|| label_role(file_name).map(|name| (name, "Filename")))
                .unwrap_or(("", ""));
            let name = clean_name(&original_name);
            Some(Row {
                source: Source {
                    index,
                    clip: clip.clone(),
                    channel: channel.clone(),
                    file: Stretch {
                        path: crate::plugins::resolve_sample(path),
                        start_ms,
                        end_ms,
                    },
                },
                original_name,
                name,
                role: role.to_owned(),
                role_source,
                manual_name: false,
                manual_role: false,
                include: true,
                levels: None,
            })
        })
        .collect::<Vec<_>>();
    if rows.is_empty() {
        if !assistant {
            app.tell(Kind::Info, TITLE, vec![("Select editable audio clips with their sample files linked. Locked, frozen, comp and ARA clips are skipped.".into(), false)]);
        }
        return false;
    }

    let (tx, rx) = mpsc::channel();
    let mut form = Form {
        rows,
        arrangement,
        tempo: s.tempo,
        ppq: s.project.ppq,
        stop: Arc::new(AtomicBool::new(false)),
        events: rx,
        send: tx,
        measuring: true,
        detecting: false,
        detector_ready: crate::stem_engine::can_recognize(),
        detector_stop: None,
        names: true,
        mode: if routes { Mode::New } else { Mode::Keep },
        buses: [false; 4],
        reassign: false,
        overrides: BTreeMap::new(),
        gain: true,
        silence: false,
        split: true,
        target: -18.,
        ceiling: -1.,
        threshold: None,
        fade: 5.,
        edit: None,
        offset: 0,
        visible_rows: std::cell::Cell::new(1),
        message: "Measuring clip levels…".into(),
        skipped,
    };
    let (tx, stop) = (form.send.clone(), Arc::clone(&form.stop));
    let sources = form
        .rows
        .iter()
        .map(|r| {
            // Measured at the song's own tempo.
            let length = pl::length_out_of_place(&app.state, &r.source.clip);
            Source { clip: Clip { length, ..r.source.clip.clone() }, ..r.source.clone() }
        })
        .collect::<Vec<_>>();
    let (tempo, ppq) = (form.tempo, form.ppq);
    std::thread::spawn(move || {
        let mut library = os_engine::sample::SampleLibrary::new(None);
        for (i, source) in sources.iter().enumerate() {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            send(
                &tx,
                Event::Levels(i, measure(source, tempo, ppq, &stop, &mut library)),
            );
        }
        send(&tx, Event::AnalysisDone);
    });
    if form.detector_ready {
        start_detector(&mut form, false);
    }
    if assistant {
        app.answer(Reply::Button(Answer::Cancel));
    }
    app.show_form(Body::MixPrep(Box::new(form)));
    true
}

fn measure(
    source: &Source,
    tempo: f64,
    ppq: u16,
    stop: &AtomicBool,
    library: &mut os_engine::sample::SampleLibrary,
) -> Result<Levels, String> {
    let stamp = FileStamp::read(&source.file.path).ok_or("Missing source file")?;
    let (mut engine, rate) = crate::clip_normalize::analysis_engine(
        source.clip.clone(),
        &source.channel,
        &source.file.path,
        tempo,
        ppq,
        library,
    )?;
    let size = (f64::from(rate) * BLOCK_MS / 1000.).round().max(1.) as usize;
    let (mut peaks, mut power) = (Vec::new(), Vec::new());
    let (mut frames, mut peak, mut square) = (0, 0_f32, 0_f64);
    let gain = source.clip.gain();
    while let Some((audio, tick, ..)) = engine.next_tick() {
        if tick >= f64::from(source.clip.length) {
            break;
        }
        if stop.load(Ordering::Relaxed) {
            return Err("Analysis cancelled".into());
        }
        for pair in audio.chunks_exact(2) {
            let (left, right) = (pair[0] * gain, pair[1] * gain);
            peak = peak.max(left.abs().max(right.abs()));
            square += (f64::from(left).powi(2) + f64::from(right).powi(2)) * 0.5;
            frames += 1;
            if frames == size {
                peaks.push(peak);
                power.push((square, frames));
                (frames, peak, square) = (0, 0., 0.);
            }
        }
    }
    if frames > 0 {
        peaks.push(peak);
        power.push((square, frames));
    }
    if FileStamp::read(&source.file.path) != Some(stamp) {
        return Err("Source file changed during analysis".into());
    }
    let peak = peaks.iter().copied().fold(0., f32::max);
    let active = (peak * 0.03162).max(0.0003162);
    let (square, frames) = peaks
        .iter()
        .zip(power)
        .filter(|(p, _)| **p >= active)
        .fold((0., 0), |(sum, n), (_, (sq, count))| (sum + sq, n + count));
    let rms = if frames == 0 {
        0.
    } else {
        (square / frames as f64).sqrt()
    };
    Ok(Levels {
        peak: db(f64::from(peak)),
        rms: db(rms),
        blocks: peaks,
        stamp,
    })
}

fn db(value: f64) -> f64 {
    if value > 0. {
        20. * value.log10()
    } else {
        f64::NEG_INFINITY
    }
}

fn start_detector(f: &mut Form, allow_install: bool) {
    f.detecting = true;
    f.message = if allow_install {
        "Preparing the local instrument detector…"
    } else {
        "Detecting instruments locally…"
    }
    .into();
    let mut indices = Vec::new();
    let mut inputs = Vec::new();
    for (i, row) in f.rows.iter().enumerate().filter(|(_, row)| row.include) {
        indices.push(i);
        inputs.push(row.source.file.clone());
    }
    let stop = Arc::new(AtomicBool::new(false));
    f.detector_stop = Some(Arc::clone(&stop));
    let tx = f.send.clone();
    std::thread::spawn(move || {
        let result = sound_role::detect(&inputs, allow_install, &stop, |message| {
            send(&tx, Event::DetectorProgress(message));
        })
        .map(|roles| indices.into_iter().zip(roles).collect());
        send(&tx, Event::DetectionDone(result));
    });
}

fn audio_role(label: &str) -> Option<&'static str> {
    match label {
        "vocals" => Some("Vocals"),
        "drums" => Some("Drums"),
        "bass" => Some("Bass"),
        "guitar" => Some("Guitar"),
        "piano" => Some("Piano"),
        _ => None,
    }
}

fn compatible(role: &str, detected: &str) -> bool {
    role == detected
        || match detected {
            "Drums" => ["Kick", "Snare", "Snare top", "Snare bottom", "Overheads"].contains(&role),
            "Guitar" => role.ends_with("guitar"),
            "Vocals" => role == "Lead vocal" || role == "Backing vocals",
            _ => false,
        }
}

fn apply_detection(row: &mut Row, classified: &str) {
    if row.manual_role {
        return;
    }
    if let Some(role) = audio_role(classified) {
        if !compatible(&row.role, role) {
            row.role = role.into();
            if !row.manual_name {
                row.name = role.into();
            }
        }
        row.role_source = "Audio";
    } else {
        row.role_source = if row.role.is_empty() {
            "Uncertain"
        } else {
            "Label only"
        };
    }
}

pub(crate) fn poll(app: &mut App) {
    let Some(Modal {
        body: Body::MixPrep(f),
        ..
    }) = app.state.dialogs.last_mut()
    else {
        return;
    };
    let mut changed = false;
    while let Ok(event) = f.events.try_recv() {
        changed = true;
        match event {
            Event::Levels(i, result) => f.rows[i].levels = Some(result),
            Event::AnalysisDone => {
                f.measuring = false;
                if !f.detecting && f.message == "Measuring clip levels…" {
                    f.message.clear();
                }
            }
            Event::DetectorProgress(message) => f.message = message,
            Event::DetectionDone(result) => {
                f.detecting = false;
                let cancelled = f
                    .detector_stop
                    .take()
                    .is_some_and(|stop| stop.load(Ordering::Relaxed));
                f.detector_ready = crate::stem_engine::can_recognize();
                if cancelled {
                    f.message = "Audio detection cancelled.".into();
                    continue;
                }
                match result {
                    Ok(roles) => {
                        let found = roles
                            .iter()
                            .filter(|(_, r)| audio_role(r).is_some())
                            .count();
                        let count = roles.len();
                        for (i, role) in roles {
                            apply_detection(&mut f.rows[i], &role);
                        }
                        f.message = format!(
                            "Audio detection suggested {found} of {count} roles. Review before applying."
                        );
                    }
                    Err(e) => {
                        f.message = format!(
                            "Instrument detection unavailable. {}",
                            e.lines().next().unwrap_or_default()
                        )
                    }
                }
            }
        }
    }
    if changed {
        app.invalidate();
    }
}

fn ready(row: &Row) -> Option<&Levels> {
    row.levels.as_ref()?.as_ref().ok()
}

fn adjustment(levels: &Levels, target: f64, ceiling: f64) -> f64 {
    if levels.rms.is_finite() {
        (target - levels.rms).min(12.).min(ceiling - levels.peak)
    } else {
        0.
    }
}

fn silence_settings(f: &Form, levels: &Levels) -> strip_silence::Settings {
    let mut settings = strip_silence::automatic(&levels.blocks, f.split);
    if let Some(threshold) = f.threshold {
        settings.values[0] = threshold;
        settings.values[1] = threshold - 6.;
    }
    settings.edge_fades = Some([f.fade, f.fade]);
    settings
}

fn pieces(s: &State, f: &Form, row: &Row, levels: &Levels) -> Vec<Clip> {
    if f.silence {
        let split = strip_silence::pieces(
            s,
            &row.source.clip,
            &levels.blocks,
            silence_settings(f, levels),
            f.tempo,
            f.ppq,
        );
        if !split.is_empty() {
            return split;
        }
    }
    vec![row.source.clip.clone()]
}

fn apply(app: &mut App) {
    let s = &mut app.state;
    let Some(Modal {
        body: Body::MixPrep(f),
        ..
    }) = s.dialogs.last()
    else {
        return;
    };
    if f.measuring || f.detecting {
        return;
    }
    let included = f
        .rows
        .iter()
        .filter_map(|r| ready(r).filter(|_| r.include).map(|l| (r, l)))
        .collect::<Vec<_>>();
    if included.is_empty() {
        return;
    }
    let valid = s
        .project
        .arrangement()
        .is_some_and(|a| a.number == f.arrangement)
        && s.tempo == f.tempo
        && s.project.ppq == f.ppq
        && included.iter().all(|(row, levels)| {
            let source = &row.source;
            pl::clips(s).get(source.index) == Some(&source.clip)
                && s.project.channel(source.channel.index) == Some(&source.channel)
                && !protected(s, source.clip.track)
                && FileStamp::read(&source.file.path) == Some(levels.stamp)
        });
    if !valid {
        if let Some(Modal {
            body: Body::MixPrep(f),
            ..
        }) = s.dialogs.last_mut()
        {
            f.message = "Clips or source files changed. Reopen Mix Prep for a fresh review.".into();
        }
        app.invalidate();
        return;
    }

    let routing::Plan { tracks: mut routes, names: routed_names, outputs, error, .. } = plan_routes(s, f);
    routes.retain(|&id, target| s.project.channel(id).is_some_and(|c| c.mixer_track != *target));
    let recording = app.audio_rec.is_some() || s.rec.recording() || !s.mixer.recording.live.is_empty();
    if let Some(reason) = error.or_else(|| (recording && !routes.is_empty())
        .then(|| "Stop recording before changing mixer routing.".into())) {
        if let Some(Modal { body: Body::MixPrep(f), .. }) = s.dialogs.last_mut() {
            f.message = reason;
        }
        app.invalidate();
        return;
    }
    let mut edited = Vec::new();
    for (row, levels) in included {
        let source = &row.source;
        let mut clips = pieces(s, f, row, levels);
        let name = row.name.trim();
        let change_name = f.names && !name.is_empty() && name != row.original_name;
        let delta = if f.gain {
            adjustment(levels, f.target, f.ceiling)
        } else {
            0.
        };
        for clip in &mut clips {
            if change_name {
                clip.name = Some(name.into());
            }
            if delta.abs() >= 0.05 {
                clip.set_gain(clip.gain() * 10_f32.powf(delta as f32 / 20.));
            }
        }
        if clips.len() != 1 || clips[0] != source.clip {
            edited.push((source.index, clips));
        }
    }
    if edited.is_empty() && routes.is_empty() {
        if let Some(Modal {
            body: Body::MixPrep(f),
            ..
        }) = s.dialogs.last_mut()
        {
            f.message = "The selected options produce no changes.".into();
        }
        app.invalidate();
        return;
    }

    let last = mixer::inserts(s);
    let count = routed_names
        .keys()
        .max()
        .copied()
        .unwrap_or(last)
        .saturating_sub(last);
    let mut snapshots = Vec::new();
    if !edited.is_empty() {
        snapshots.push(Snap::Playlist(Box::new(pl::capture(s))));
    }
    for (index, ch) in s.project.channels.iter().enumerate() {
        if routes.contains_key(&ch.index) {
            snapshots.push(Snap::ChannelRoute(index, ch.mixer_track));
        }
    }
    for &route in routed_names.keys() {
        let old = (route <= last)
            .then(|| mixer::track(s, route).and_then(|t| t.name.clone()))
            .flatten();
        snapshots.push(Snap::TrackName(route, old));
    }
    for &source in outputs.keys() {
        snapshots.push(if source <= last {
            Snap::mixer_routes(s, source).expect("planned mixer source")
        } else {
            Snap::MixerRoutes(source, vec![0], Vec::new(), Vec::new())
        });
    }
    let edit = Snap::Several(snapshots);
    let snapshot = if count > 0 {
        Snap::WithMixerInsert {
            insert: Box::new(Snap::MixerInsert {
                n: last + 1,
                count,
                remove: true,
                previous: s.selected_mixer,
                selection: s.mixer.sel.clone(),
            }),
            edit: Box::new(edit),
        }
    } else {
        edit
    };
    s.dialogs.pop();
    history::record(s, "Mix Prep", snapshot);

    if count > 0 {
        let selected = s.selected_mixer;
        let selection = s.mixer.sel.clone();
        mixer::insert_tracks(s, None, count);
        s.selected_mixer = selected;
        s.mixer.sel = selection;
    }
    for ch in &mut s.project.channels {
        if let Some(route) = routes.get(&ch.index) {
            ch.mixer_track = *route;
        }
    }
    for (route, name) in routed_names {
        if let Some(track) = mixer::track_mut(s, route) {
            track.name = Some(name);
        }
    }
    for (source, output) in outputs {
        // Only fresh inserts may change outputs. Replace the unity Master
        // send so a grouped signal cannot reach Master twice.
        if let Some(track) = mixer::track_mut(s, source) {
            track.routes = vec![output];
            track.send_levels.clear();
            track.pre_sends.clear();
        }
    }
    // Keep the clip list and its active selection in the same relative order.
    let mut selected = std::mem::take(&mut s.playlist.sel);
    for (i, replacement) in edited.into_iter().rev() {
        let extra = replacement.len() - 1;
        for i_sel in &mut selected {
            if *i_sel > i {
                *i_sel += extra;
            }
        }
        if selected.contains(&i) {
            selected.extend(i + 1..=i + extra);
        }
        pl::arr_mut(s).clips.splice(i..i + 1, replacement);
    }
    selected.sort_unstable();
    s.playlist.sel = selected;
    s.piano.dirty = true;
    crate::attached_mixer::clear(s);
    s.message = Some("Mix Prep applied. Undo restores the previous clips and routing.".into());
    app.sync_live();
    app.modal_changed();
}

fn commit_edit(f: &mut Form) -> bool {
    let Some((edit, field)) = f.edit.take() else {
        return true;
    };
    let value = field.text.trim();
    match edit {
        Edit::Name(i) => {
            f.rows[i].name = value.into();
            f.rows[i].manual_name = true;
        }
        Edit::Role(i) => {
            let row = &mut f.rows[i];
            row.role = value.into();
            row.role_source = "Manual";
            row.manual_role = true;
            if !row.manual_name {
                row.name = if value.is_empty() {
                    clean_name(&row.original_name)
                } else {
                    value.into()
                };
            }
        }
        _ => {
            let (low, high, units) = match edit {
                Edit::Target => (-48., -6., "dBFS"),
                Edit::Ceiling => (-24., 0., "dBFS"),
                Edit::Threshold => (-90., -6., "dBFS"),
                Edit::Fade => (0., 100., "ms"),
                _ => unreachable!(),
            };
            if edit == Edit::Threshold && (value.is_empty() || value.eq_ignore_ascii_case("auto")) {
                f.threshold = None;
                return true;
            }
            let parsed = value
                .parse::<f64>()
                .ok()
                .filter(|v| (low..=high).contains(v));
            let Some(number) = parsed else {
                f.message = format!("Enter a value between {low} and {high} {units}.");
                f.edit = Some((edit, field));
                return false;
            };
            match edit {
                Edit::Target => f.target = number,
                Edit::Ceiling => f.ceiling = number,
                Edit::Threshold => f.threshold = Some(number),
                Edit::Fade => f.fade = number,
                _ => unreachable!(),
            }
        }
    }
    true
}

impl Form {
    fn value(&self, edit: Edit) -> String {
        match edit {
            Edit::Name(i) => self.rows[i].name.clone(),
            Edit::Role(i) => self.rows[i].role.clone(),
            Edit::Target => self.target.to_string(),
            Edit::Ceiling => self.ceiling.to_string(),
            Edit::Threshold => self
                .threshold
                .map_or_else(|| "Auto".into(), |v| v.to_string()),
            Edit::Fade => self.fade.to_string(),
        }
    }
    fn scroll(&mut self, step: isize) {
        self.offset = self
            .offset
            .saturating_add_signed(step)
            .min(self.rows.len().saturating_sub(self.visible_rows.get()));
    }
}

fn open_destination(app: &mut App, index: usize) {
    let s = &app.state;
    let Some(Modal { body: Body::MixPrep(f), .. }) = s.dialogs.last() else { return };
    let Some(row) = f.rows.get(index).filter(|r| r.include && ready(r).is_some()) else { return };
    let source = row.source.channel.index;
    let plan = plan_routes(s, f);
    if !plan.selectable.contains(&source) { return; }
    let Some(channel) = s.project.channels.iter().position(|ch| ch.index == source) else { return };
    let Some(mut picker) = crate::route_picker::for_channel(s, channel) else { return };
    let choice = f.overrides.get(&source).copied().unwrap_or(Destination::Auto);
    picker.channel = row.original_name.clone();
    picker.prep = Some((source, choice));
    if let Some(&next) = plan.tracks.get(&source) { picker.current = next; }
    let reachable = crate::mix_assistant::reach_master(&crate::mix_assistant::edges(&s.project));
    for t in &mut picker.tracks {
        t.unavailable = routing::unavailable(s, t.index, &reachable);
    }
    crate::route_picker::show(app, picker);
}

pub(crate) fn pick_destination(app: &mut App, choice: Destination) {
    let Some(Modal { body: Body::RoutePicker(picker), .. }) = app.state.dialogs.last() else { return };
    let Some((source, _)) = picker.prep else { return };
    if let Destination::Track(id) = choice
        && !picker.tracks.iter().any(|t| t.index == id && t.unavailable.is_none())
    {
        return;
    }
    app.answer(Reply::Button(Answer::Ok));
    let Some(Modal { body: Body::MixPrep(f), .. }) = app.state.dialogs.last_mut() else { return };
    if choice == Destination::Auto {
        f.overrides.remove(&source);
    } else {
        f.overrides.insert(source, choice);
    }
    app.invalidate();
}

pub(crate) fn command(app: &mut App, hit: Hit) {
    if hit == Hit::Cancel {
        app.answer(Reply::Button(Answer::Cancel));
        return;
    }
    let Some(Modal {
        body: Body::MixPrep(f),
        ..
    }) = app.state.dialogs.last_mut()
    else {
        return;
    };
    if !commit_edit(f) {
        app.invalidate();
        return;
    }
    match hit {
        Hit::Names => f.names = !f.names,
        Hit::Routes => f.mode = if f.mode == Mode::Keep { Mode::New } else { Mode::Keep },
        Hit::Routing(mode) => f.mode = mode,
        Hit::Bus(i) if i < 4 && f.mode == Mode::New => f.buses[i] = !f.buses[i],
        Hit::Bus(_) => {},
        Hit::Reassign => f.reassign = !f.reassign,
        Hit::Gain => f.gain = !f.gain,
        Hit::Silence => f.silence = !f.silence,
        Hit::Split => f.split = !f.split,
        Hit::Include(i) => f.rows[i].include = !f.rows[i].include,
        Hit::Destination(index) => return open_destination(app, index),
        Hit::Edit(edit) => f.edit = Some((edit, Field::selected(&f.value(edit)))),
        Hit::Page(next) => f.scroll(f.visible_rows.get() as isize * if next { 1 } else { -1 }),
        Hit::Detect if f.detecting => {
            if let Some(stop) = &f.detector_stop {
                stop.store(true, Ordering::Relaxed);
                f.message = "Stopping audio detection…".into();
            }
        }
        Hit::Detect if !f.detecting && f.rows.iter().any(|r| r.include) => start_detector(f, true),
        Hit::Apply => return apply(app),
        Hit::Cancel | Hit::Detect => {}
    }
    app.invalidate();
}

pub(crate) fn key(app: &mut App, key: &Key, ctrl: bool, alt: bool, shift: bool) {
    let Some(Modal {
        body: Body::MixPrep(f),
        ..
    }) = app.state.dialogs.last_mut()
    else {
        return;
    };
    if let Some((_, field)) = &mut f.edit {
        match key {
            Key::Named(NamedKey::Escape) => f.edit = None,
            Key::Named(NamedKey::Enter) => {
                commit_edit(f);
            }
            _ => {
                field.key_limited(key, ctrl, alt, shift, 100);
            }
        }
    } else {
        match key {
            Key::Named(NamedKey::Escape) => return command(app, Hit::Cancel),
            Key::Named(NamedKey::PageUp) => return command(app, Hit::Page(false)),
            Key::Named(NamedKey::PageDown) => return command(app, Hit::Page(true)),
            _ => return,
        }
    }
    app.invalidate();
}

pub(crate) fn wheel(app: &mut App, ticks: f32) {
    if let Some(Modal {
        body: Body::MixPrep(f),
        ..
    }) = app.state.dialogs.last_mut()
    {
        if f.edit.is_none() {
            f.scroll(if ticks > 0. { -3 } else { 3 });
            app.invalidate();
        }
    }
}

fn hit(ui: &mut Ui, r: Rect, command: Hit, hint: &str) -> bool {
    ui.hit(r, Action::Dlg(DHit::MixPrep(command)), hint.to_owned())
}

fn button(ui: &mut Ui, r: Rect, label: &str, action: Hit, selected: bool, enabled: bool) {
    let hint = match action {
        Hit::Routing(Mode::Template) => "Use available named inputs in the loaded mixer. Unmatched stems get new inserts.",
        Hit::Routing(Mode::New) => "Give each unrouted source a fresh mixer insert. Choose optional buses on the right.",
        Hit::Reassign => "Also move already routed sources. Their previous insert effects and sends will stay behind.",
        Hit::Bus(3) => "Send all new stems and group buses through the Mix Bus to Master.",
        Hit::Bus(_) => "Group matching stems on this bus when there are matching roles.",
        _ => label,
    };
    let hover = enabled && hit(ui, r, action, hint);
    let fill = if selected {
        ui.t.button.mix(ui.t.accent, 0.30)
    } else {
        ui.t.button
    };
    ui.c.fill_rrect(r, 4., fill);
    if hover {
        ui.c.stroke_rrect(r, 4., 1., ui.t.glyph);
    }
    let mut font = Font::new(12);
    while font.size > 10 && ui.c.text_width(font, label) > r.w - 6. { font.size -= 1; }
    ui.c.text_center(font, r, if enabled { ui.t.text } else { ui.t.text_dim }, label);
}

fn cell(ui: &mut Ui, r: Rect, label: &str, dim: bool) {
    ui.c.text_clip(
        Font::new(12),
        r.x + 5.,
        r.y + 7.,
        (r.w - 8.).max(1.),
        if dim { ui.t.text_dim } else { ui.t.text },
        label,
    );
}

fn field(ui: &mut Ui, r: Rect, f: &Form, edit: Edit, value: &str, enabled: bool) {
    if let Some((target, field)) = &f.edit
        && *target == edit
    {
        ui.c.fill_rrect(r, 3., ui.t.menu_panel);
        ui.c.stroke_rrect(r, 3., 1., ui.t.glyph);
        crate::dialog::text::paint(
            ui,
            r.inset(4.),
            field,
            true,
            Font::new(12),
            ui.t.text,
            ui.t.button.mix(ui.t.accent, 0.30),
            "",
        );
    } else {
        let over = enabled && hit(ui, r, Hit::Edit(edit), value);
        if enabled {
            ui.c.fill_rrect(r, 3., ui.t.menu_panel);
        }
        if over {
            ui.c.stroke_rrect(r, 3., 1., ui.t.glyph);
        }
        cell(ui, r, value, !enabled);
    }
}

fn routing_controls(ui: &mut Ui, area: Rect, f: &Form, plan: &routing::Plan) -> f32 {
    let second_line = area.w < 760.;
    let spacing = 5.;
    let modes = if second_line { area.w } else { (area.w * 0.44).min(410.) };
    let w = (modes - spacing * 2.) / 3.;
    for (i, (label, mode)) in [("Keep routes", Mode::Keep), ("New tracks", Mode::New), ("Use template", Mode::Template)].into_iter().enumerate() {
        let r = Rect::new(area.x + i as f32 * (w + spacing), area.y, w, area.h);
        button(ui, r, label, Hit::Routing(mode), f.mode == mode, true);
    }
    let right = if second_line {
        Rect::new(area.x, area.bottom() + 4., area.w, area.h)
    } else {
        Rect::new(area.x + modes + 16., area.y, area.w - modes - 16., area.h)
    };
    if f.mode == Mode::New {
        let w = (right.w - 3. * spacing) / 4.;
        for (i, label) in routing::BUSES.iter().enumerate() {
            let r = Rect::new(right.x + i as f32 * (w + spacing), right.y, w, right.h);
            button(ui, r, label, Hit::Bus(i), f.buses[i], true);
        }
    } else {
        let hint = if f.mode == Mode::Template {
            let matched = plan.tracks.values().filter(|n| !plan.names.contains_key(n)).count();
            format!("{matched} matched · {} new · Click a destination to choose a mixer track", plan.tracks.len() - matched)
        } else {
            "Only the destinations you choose manually will change.".to_owned()
        };
        ui.c.text_clip(Font::new(12), right.x, right.cy() - 7., right.w, ui.t.text, &hint);
    }
    right.bottom() + 7.
}

pub(crate) fn paint(ui: &mut Ui, s: &State, modal: &Modal, f: &Form) {
    let panel = crate::views::dialog::place(
        s,
        modal,
        (s.screen.0 - 20.).clamp(460., 1040.),
        (s.screen.1 - 20.).clamp(375., 672.),
    );
    crate::views::dialog::frame(ui, panel, TITLE);
    let left = panel.x + 16.;
    let right = panel.right() - 16.;
    let width = right - left;
    let muted = ui.t.text_dim;
    let font = Font::new(12);
    let advanced = crate::workspace_visibility::shown(ROUTING_VISIBILITY);
    let routed = f.rows.iter().any(|row| row.source.channel.mixer_track != 0);
    let record = [
        ("Rename clips", Hit::Names, f.names),
        if advanced { ("Reassign", Hit::Reassign, f.reassign && f.mode != Mode::Keep) }
        else { ("Route unrouted", Hit::Routes, f.mode != Mode::Keep) },
        ("Gain stage", Hit::Gain, f.gain),
        ("Strip silence", Hit::Silence, f.silence),
        (
            if f.split { "Split gaps" } else { "Trim edges" },
            Hit::Split,
            f.split,
        ),
    ];
    let button_w = (width - 24.) / 5.;
    for (i, (text, action, on)) in record.into_iter().enumerate() {
        button(
            ui,
            Rect::new(
                left + (button_w + 6.) * i as f32,
                panel.y + 40.,
                button_w,
                28.,
            ),
            text,
            action,
            on,
            (action != Hit::Split || f.silence) && (action != Hit::Reassign || (routed && f.mode != Mode::Keep)),
        );
    }
    let settings = [
        ("Target dBFS", Edit::Target, f.gain),
        ("Peak dBFS", Edit::Ceiling, f.gain),
        ("Silence dBFS", Edit::Threshold, f.silence),
        ("Edge fade ms", Edit::Fade, f.silence),
    ];
    let setting_w = (width - 18.) / 4.;
    for (i, (label, edit, enabled)) in settings.into_iter().enumerate() {
        let x = left + i as f32 * (setting_w + 6.);
        ui.c.text(font, x + 3., panel.y + 78., muted, label);
        field(
            ui,
            Rect::new(x, panel.y + 95., setting_w, 26.),
            f,
            edit,
            &f.value(edit),
            enabled,
        );
    }
    let detector = if f.detecting {
        "Stop detection"
    } else if f.detector_ready {
        "Detect instruments"
    } else {
        "Set up detection…"
    };
    button(
        ui,
        Rect::new(left, panel.y + 132., 144., 28.),
        detector,
        Hit::Detect,
        false,
        f.detecting || f.rows.iter().any(|r| r.include),
    );
    ui.c.text_clip(
        font,
        left + 152.,
        panel.y + 139.,
        width - 152.,
        muted,
        if f.detector_ready {
            "Audio is analyzed on this computer."
        } else {
            "Downloads the separation model (136 MB). Audio stays on this computer."
        },
    );

    let plan = plan_routes(s, f);
    let header = if advanced {
        routing_controls(ui, Rect::new(left, panel.y + 165., width, 26.), f, &plan)
    } else { panel.y + 172. };
    let headings = [
        "Original clip",
        "Prepared name",
        "Role · source",
        "Destination",
        "RMS / gain",
        "Silence",
    ];
    let sizes = [0.17, 0.16, 0.17, 0.26, 0.14, 0.10];
    let xcell = |i: usize, y: f32, h: f32| {
        let x = left + 27. + (width - 27.) * sizes[..i].iter().sum::<f32>();
        Rect::new(x, y, (width - 27.) * sizes[i], h)
    };
    let start = header + 25.;
    let bottom = panel.bottom() - 98.;
    let row_h = 31.;
    let count = (((bottom - start) / row_h).floor() as usize).max(1);
    f.visible_rows.set(count);
    let offset = f.offset.min(f.rows.len().saturating_sub(count));

    ui.c.fill_rrect(
        Rect::new(left, header, width, bottom.max(start + row_h) - header),
        4.,
        ui.t.menu_panel,
    );
    for (i, heading) in headings.into_iter().enumerate() {
        cell(ui, xcell(i, header, 25.), heading, true);
    }
    for (index, row) in f.rows.iter().enumerate().skip(offset).take(count) {
        let y = start + (index - offset) as f32 * row_h;
        ui.c.fill_rect(Rect::new(left, y, width, 1.), ui.t.button);
        let levels = ready(row);
        let state = match &row.levels {
            Some(Err(e)) => e.as_str(),
            _ => "Include this clip",
        };
        let check = Rect::new(left + 3., y + 3., 22., 24.);
        let hovered = levels.is_some() && hit(ui, check, Hit::Include(index), state);
        ui.c.fill_rrect(
            check,
            3.,
            if hovered || row.include && levels.is_some() {
                ui.t.button.mix(ui.t.accent, 0.30)
            } else {
                ui.t.button
            },
        );
        ui.c.text_center(
            font,
            check,
            if levels.is_some() { ui.t.text } else { muted },
            if row.include && levels.is_some() {
                "✓"
            } else {
                "–"
            },
        );
        cell(ui, xcell(0, y, row_h), &row.original_name, !row.include);
        field(
            ui,
            xcell(1, y + 2., row_h - 4.).inset(1.),
            f,
            Edit::Name(index),
            &row.name,
            f.names && row.include,
        );
        let role = if row.role.is_empty() {
            if row.role_source == "Uncertain" {
                "Uncertain".into()
            } else {
                "Choose…".into()
            }
        } else {
            format!("{} · {}", row.role, row.role_source)
        };
        field(
            ui,
            xcell(2, y + 2., row_h - 4.).inset(1.),
            f,
            Edit::Role(index),
            &role,
            row.include,
        );
        let source = row.source.channel.index;
        let next = plan.tracks.get(&source);
        let id = next.copied().unwrap_or(row.source.channel.mixer_track);
        let path = plan.path(s, id);
        let output = if next.is_none() && row.include && levels.is_some() && f.mode != Mode::Keep {
            format!("Keep · {path}")
        } else { path };
        let rect = xcell(3, y + 2., row_h - 4.).inset(1.);
        if advanced && row.include && levels.is_some() && plan.selectable.contains(&source) {
            let manual = f.overrides.contains_key(&source);
            let hover = hit(ui, rect, Hit::Destination(index), &format!("{output} · Choose mixer track"));
            let fill = if manual { ui.t.button.mix(ui.t.accent, 0.20) } else { ui.t.button };
            ui.c.fill_rrect(rect, 3., fill);
            if hover { ui.c.stroke_rrect(rect, 3., 1., ui.t.glyph); }
            let x = rect.right() - 10.;
            let y = rect.cy();
            let ink = if manual { ui.t.accent } else { ui.t.text };
            ui.c.line(x - 3.5, y - 1.5, x, y + 2., 1.5, ink);
            ui.c.line(x, y + 2., x + 3.5, y - 1.5, 1.5, ink);
            cell(ui, Rect::new(rect.x, rect.y, rect.w - 15., rect.h), &output, false);
        } else {
            cell(ui, rect, &output, !row.include);
            ui.hit(rect, Action::Dlg(DHit::Body), output);
        }
        let report = match &row.levels {
            Some(Ok(levels)) if levels.rms.is_finite() => {
                let delta = if f.gain {
                    adjustment(levels, f.target, f.ceiling)
                } else {
                    0.
                };
                format!("{:.1} / {delta:+.1}", levels.rms)
            }
            Some(Ok(_)) => "Quiet".into(),
            Some(Err(e)) => e.clone(),
            None => "Measuring…".into(),
        };
        cell(ui, xcell(4, y, row_h), &report, !row.include);
        if let Some(levels) = levels.filter(|_| f.silence && row.include) {
            let ranges = pieces(s, f, row, levels);
            let label = if ranges.len() == 1 && ranges[0] == row.source.clip {
                "Keep".into()
            } else if ranges.len() == 1 {
                "Trim".into()
            } else {
                format!("{} clips", ranges.len())
            };
            cell(ui, xcell(5, y, row_h), &label, false);
        }
    }
    let offset_y = panel.bottom() - 73.;
    let included = f
        .rows
        .iter()
        .filter(|r| r.include && ready(r).is_some())
        .count();
    let failed = f
        .rows
        .iter()
        .filter(|r| matches!(r.levels, Some(Err(_))))
        .count();
    let footer = format!(
        "{} included · {}–{} of {} · {} skipped",
        included,
        offset + 1,
        (offset + count).min(f.rows.len()),
        f.rows.len(),
        f.skipped + failed
    );
    ui.c.text_clip(font, left, offset_y + 4., width - 150., muted, &footer);
    if f.rows.len() > count {
        button(
            ui,
            Rect::new(right - 138., offset_y, 64., 24.),
            "Previous",
            Hit::Page(false),
            false,
            offset > 0,
        );
        button(
            ui,
            Rect::new(right - 66., offset_y, 66., 24.),
            "Next",
            Hit::Page(true),
            false,
            offset + count < f.rows.len(),
        );
    }
    ui.c.text_clip(
        font,
        left,
        panel.bottom() - 94.,
        width,
        ui.t.text,
        plan.error.as_deref().unwrap_or(&f.message),
    );
    let y = panel.bottom() - 41.;
    button(
        ui,
        Rect::new(left, y, 92., 29.),
        "Cancel",
        Hit::Cancel,
        false,
        true,
    );
    button(
        ui,
        Rect::new(right - 130., y, 130., 29.),
        "Apply Mix Prep",
        Hit::Apply,
        true,
        !f.measuring && !f.detecting && included > 0 && plan.error.is_none(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn wait(app: &mut App) {
        let until = Instant::now() + Duration::from_secs(30);
        loop {
            poll(app);
            let Some(Modal {
                body: Body::MixPrep(form),
                ..
            }) = app.state.dialogs.last()
            else {
                panic!("Mix Prep must be open");
            };
            if !form.measuring && !form.detecting {
                return;
            }
            assert!(Instant::now() < until, "{}", form.message);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn sample(path: &Path) {
        let rate = 48000;
        let audio: Vec<f32> = (0..rate * 3)
            .flat_map(|i| {
                let time = i as f32 / rate as f32;
                let on = (0.32..0.9).contains(&time) || (1.65..2.2).contains(&time);
                let level = if on {
                    0.075 * (time * 220. * std::f32::consts::TAU).sin()
                } else {
                    0.
                };
                [level, level]
            })
            .collect();
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(path).unwrap(), rate, &audio)
            .unwrap();
    }

    fn prepare(app: &mut App, dir: &Path, names: &[&str]) -> Vec<u16> {
        let mut ids = Vec::new();
        let mut selected = Vec::new();
        for (i, name) in names.iter().enumerate() {
            let path = dir.join(format!("{name}.wav"));
            sample(&path);
            let ix = pl::add_audio_clip(&mut app.state, path.to_str().unwrap(), i as u16, 0).unwrap();
            let ClipSource::Channel(ch) = pl::clips(&app.state)[ix].source else { panic!() };
            ids.push(ch);
            selected.push(ix);
        }
        let first = selected[0];
        app.state.playlist.sel = selected;
        pl::run(app, pl::Cmd::MixPrep(first));
        wait(app);
        ids
    }

    fn review(app: &App) -> &Form {
        let Body::MixPrep(f) = &app.state.dialogs.last().unwrap().body else { panic!() };
        f
    }

    #[test]
    fn stem_prep_uses_loaded_template_and_manual_inputs_without_changing_chains() {
        let mut app = App::new(None);
        *app.state.project = crate::app::mix_template_project();
        let dir = tempfile::tempdir().unwrap();
        let ids = prepare(&mut app, dir.path(), &["Kick", "Lead Vocal", "Piano", "Acoustic Guitar", "Track 026", "Bass"]);
        let before = app.state.project.clone();
        let insert = |name: &str| before.mixer.iter().find(|t| t.name.as_deref() == Some(name)).unwrap().index;
        command(&mut app, Hit::Routing(Mode::Template));
        let p = plan_routes(&app.state, review(&app));
        for (i, &id) in ids.iter().enumerate() {
            eprintln!("{i} -> {}", p.path(&app.state, p.tracks[&id]));
        }
        for (i, expected) in [(0, "Kick"), (1, "Main Vox"), (2, "Keys/Piano"), (3, "Acoustic Git"), (5, "Bass 1")] {
            assert_eq!(p.tracks[&ids[i]], insert(expected), "{expected}");
        }
        assert!(p.names.contains_key(&p.tracks[&ids[4]]));
        assert_eq!(p.outputs[&p.tracks[&ids[4]]], insert("MIX BUS"));
        command(&mut app, Hit::Destination(4));
        app.dialog_click(DHit::RoutePick(insert("MIX BUS")));
        let direct = plan_routes(&app.state, review(&app));
        assert_eq!(direct.tracks[&ids[4]], insert("MIX BUS"));
        assert!(!direct.outputs.contains_key(&insert("MIX BUS")));
        assert_eq!(app.state.project, before);
        command(&mut app, Hit::Destination(4));
        app.dialog_key(&Key::Character("E-Git".into()), false, false);
        app.dialog_key(&Key::Named(NamedKey::Enter), false, false);
        command(&mut app, Hit::Apply);
        assert_eq!(app.state.project.mixer, before.mixer);
        assert_eq!(app.state.project.channel(ids[4]).unwrap().mixer_track, insert("E-Git"));
        assert_eq!(history::undo(&mut app.state).as_deref(), Some("Mix Prep"));
        assert_eq!(app.state.project.channels, before.channels);
        assert_eq!(history::redo(&mut app.state).as_deref(), Some("Mix Prep"));
        assert_eq!(app.state.project.mixer, before.mixer);
        assert_eq!(app.state.project.channel(ids[1]).unwrap().mixer_track, insert("Main Vox"));
    }

    #[test]
    fn mix_prep_picker_search_cancel_manual_and_undo() {
        let mut app = App::new(None);
        *app.state.project = crate::app::default_project();
        app.state.project.mixer = (0..102).map(os_model::MixerTrack::new).collect();
        app.state.project.mixer[70].name = Some("Harmony Sub".into());
        app.state.project.mixer[70].routes = vec![71];
        app.state.project.mixer[71].name = Some("Vocal Bus".into());
        app.state.project.mixer[72].edit_locked = true;
        let dir = tempfile::tempdir().unwrap();
        let ids = prepare(&mut app, dir.path(), &["Lead Vocal", "Kick"]);
        let before = app.state.project.clone();
        let depth = app.state.history.len();
        let mut canvas = os_ui::Canvas::new(1080, 750, 1.).unwrap();
        let click = |app: &mut App, canvas: &mut os_ui::Canvas, h| {
            app.paint(canvas, None);
            let action = Action::Dlg(h);
            let rect = app.hits.iter().rev().find(|r| r.action == action)
                .unwrap_or_else(|| panic!("Missing {h:?}")).rect;
            app.mouse_move(rect.cx(), rect.cy());
            app.mouse_down();
            app.mouse_up();
        };
        let open = DHit::MixPrep(Hit::Destination(0));
        let plan = |a: &App| plan_routes(&a.state, review(a));
        let auto = plan(&app).tracks[&ids[0]];
        click(&mut app, &mut canvas, open);
        app.dialog_wheel(-4.);
        let Body::RoutePicker(f) = &app.state.dialogs.last().unwrap().body else {panic!()};
        assert!(f.first > 0);
        assert_eq!(f.tracks.len(), 101);
        assert_eq!(f.current, auto);
        assert!(f.tracks.iter().find(|t| t.index == 72).unwrap().unavailable.is_some());
        app.dialog_click(DHit::RoutePick(72));
        app.dialog_key(&Key::Named(NamedKey::Escape), false, false);
        assert_eq!(plan(&app).tracks[&ids[0]], auto);
        click(&mut app, &mut canvas, open);
        app.dialog_key(&Key::Character("Harmony".into()), false, false);
        let Body::RoutePicker(f) = &app.state.dialogs.last().unwrap().body else {panic!()};
        assert_eq!(f.shown.len(), 1);
        click(&mut app, &mut canvas, DHit::RoutePick(70));
        assert_eq!(plan(&app).tracks[&ids[0]], 70);
        click(&mut app, &mut canvas, open);
        click(&mut app, &mut canvas, DHit::Cancel);
        assert_eq!(plan(&app).tracks[&ids[0]], 70);
        click(&mut app, &mut canvas, open);
        click(&mut app, &mut canvas, DHit::PrepDestination(Destination::Auto));
        assert_eq!(plan(&app).tracks[&ids[0]], auto);
        command(&mut app, Hit::Routing(Mode::Keep));
        click(&mut app, &mut canvas, open);
        click(&mut app, &mut canvas, DHit::PrepDestination(Destination::New));
        assert_eq!(plan(&app).tracks.len(), 1);
        assert_eq!(plan(&app).tracks[&ids[0]], auto);
        command(&mut app, Hit::Routing(Mode::New));
        command(&mut app, Hit::Bus(0));
        command(&mut app, Hit::Bus(3));
        click(&mut app, &mut canvas, open);
        click(&mut app, &mut canvas, DHit::RoutePick(3));
        let p = plan(&app);
        assert_eq!(p.tracks[&ids[0]], 3);
        assert!(!p.names.contains_key(&3) && !p.outputs.contains_key(&3));
        assert_ne!(p.tracks[&ids[1]], 3);
        click(&mut app, &mut canvas, open);
        app.dialog_key(&Key::Character("70".into()), false, false);
        app.dialog_key(&Key::Named(NamedKey::Enter), false, false);
        let p = plan(&app);
        assert_eq!(p.tracks[&ids[0]], 70);
        assert!(!p.outputs.contains_key(&70));
        assert!(p.outputs.contains_key(&p.tracks[&ids[1]]));
        assert_eq!(app.state.history.len(), depth);
        assert_eq!(app.state.project, before);
        click(&mut app, &mut canvas, DHit::MixPrep(Hit::Apply));
        let after = app.state.project.clone();
        assert_eq!(after.channel(ids[0]).unwrap().mixer_track, 70);
        assert_eq!(after.mixer[70], before.mixer[70]);
        assert_eq!(app.state.history.len(), depth + 1);
        assert_eq!(history::undo(&mut app.state).as_deref(), Some("Mix Prep"));
        assert_eq!(app.state.project.channels, before.channels);
        assert_eq!(app.state.project.mixer, before.mixer);
        assert_eq!(history::redo(&mut app.state).as_deref(), Some("Mix Prep"));
        assert_eq!(app.state.project.channels, after.channels);
        assert_eq!(app.state.project.mixer, after.mixer);

        // A single explicit move never requires the bulk Reassign switch.
        pl::run(&mut app, pl::Cmd::MixPrep(0));
        wait(&mut app);
        command(&mut app, Hit::Routing(Mode::Keep));
        click(&mut app, &mut canvas, open);
        let Body::RoutePicker(picker) = &app.state.dialogs.last().unwrap().body else {panic!()};
        assert_eq!(picker.current, 70);
        assert!(picker.first > 0);
        app.dialog_key(&Key::Character("Master".into()), false, false);
        click(&mut app, &mut canvas, DHit::RoutePick(0));
        assert_eq!(plan(&app).tracks[&ids[0]], 0);
        command(&mut app, Hit::Cancel);
        assert_eq!(app.state.project, after);
    }

    #[test]
    fn stem_prep_reassignment_is_opt_in_and_respects_recording_and_capacity() {
        let mut app = App::new(None);
        *app.state.project = crate::app::default_project();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Lead Vocal.wav");
        sample(&path);
        let id = pl::add_audio_clip(&mut app.state, path.to_str().unwrap(), 0, 0).unwrap();
        let ClipSource::Channel(ch) = pl::clips(&app.state)[id].source else { panic!() };
        app.state.project.channels.iter_mut().find(|c| c.index == ch).unwrap().mixer_track = 3;
        let mx = &mut app.state.project.mixer;
        mx[3].name = Some("Previous".into());
        mx[4].name = Some("Main Vox".into());
        mx[5].name = Some("Vox REC".into());
        mx[5].routes = vec![4];
        mx[6].name = Some("Vocal Bus".into());
        mx[4].routes = vec![6];
        mx[7].routes = vec![6];
        let before = app.state.project.clone();
        pl::run(&mut app, pl::Cmd::MixPrep(id));
        wait(&mut app);
        command(&mut app, Hit::Routing(Mode::Template));
        let plan = |a: &App| plan_routes(&a.state, review(a));
        assert!(plan(&app).tracks.is_empty());
        command(&mut app, Hit::Reassign);
        assert_eq!(plan(&app).tracks[&ch], 4);
        app.state.mixer.recording.armed.insert(5);
        assert_ne!(plan(&app).tracks[&ch], 4);
        app.state.mixer.recording.armed.remove(&5);
        command(&mut app, Hit::Destination(0));
        app.dialog_key(&Key::Character("7".into()), false, false);
        app.dialog_key(&Key::Named(NamedKey::Enter), false, false);
        assert_eq!(plan(&app).tracks[&ch], 7);
        command(&mut app, Hit::Apply);
        assert_eq!(app.state.project.channel(ch).unwrap().mixer_track, 7);
        assert_eq!(app.state.project.mixer, before.mixer);
        assert_eq!(history::undo(&mut app.state).as_deref(), Some("Mix Prep"));
        assert_eq!(app.state.project.channels, before.channels);
        app.state.project.mixer = (0..=os_model::target::MAX_MIXER_INSERT + 1)
            .map(|n| { let mut m = os_model::MixerTrack::new(n); m.name = Some("Used".into()); m }).collect();
        pl::run(&mut app, pl::Cmd::MixPrep(id));
        wait(&mut app);
        command(&mut app, Hit::Reassign);
        command(&mut app, Hit::Bus(3));
        assert!(plan(&app).error.is_some());
        let before = app.state.project.clone();
        command(&mut app, Hit::Apply);
        assert_eq!(app.state.project, before);
        command(&mut app, Hit::Cancel);
    }

    #[test]
    fn stem_prep_new_tracks_group_buses_master_roundtrip_and_visibility() {
        let mut app = App::new(None);
        *app.state.project = crate::app::default_project();
        app.state.project.mixer = (0..2).map(os_model::MixerTrack::new).collect();
        let dir = tempfile::tempdir().unwrap();
        let ids = prepare(&mut app, dir.path(), &["Kick", "Lead Vox", "Bass", "Guitar", "Track 026"]);
        let before = app.state.project.clone();
        let base = plan_routes(&app.state, review(&app));
        assert_eq!(base.names.len(), 5);
        assert!(base.outputs.is_empty());
        let mut canvas = os_ui::Canvas::new(1080, 750, 1.).unwrap();
        crate::settings_file::set_flag(ROUTING_VISIBILITY, false);
        app.paint(&mut canvas, None);
        let control = |a: &App, h| a.hits.iter().find(|v| v.action == Action::Dlg(DHit::MixPrep(h))).map(|v| v.rect);
        assert!(control(&app, Hit::Routes).is_some());
        assert!(control(&app, Hit::Bus(0)).is_none());
        crate::settings_file::set_flag(ROUTING_VISIBILITY, true);
        app.paint(&mut canvas, None);
        assert!(control(&app, Hit::Routing(Mode::Template)).is_some());
        for i in [3, 0, 1, 2] {
            let r = control(&app, Hit::Bus(i)).unwrap();
            app.mouse_move(r.cx(), r.cy());
            app.mouse_down();
            app.mouse_up();
            let p = plan_routes(&app.state, review(&app));
            assert_eq!(p.names.len(), if i == 3 { 6 } else { 7 + i });
            if i == 3 {
                assert!(p.tracks.values().all(|n| p.outputs[n] == 6));
            }
        }
        command(&mut app, Hit::Bus(3));
        let p = plan_routes(&app.state, review(&app));
        assert_eq!(p.outputs.len(), 4);
        assert!(!p.outputs.contains_key(&p.tracks[&ids[4]]));
        command(&mut app, Hit::Bus(3));
        assert_eq!(app.state.project, before);
        command(&mut app, Hit::Apply);
        let check = |state: &State| {
            for (&id, bus) in ids.iter().zip(["Drum Bus", "Vocal Bus", "Instrument Bus", "Instrument Bus", "Mix Bus"]) {
                let source = state.project.channel(id).unwrap().mixer_track;
                let output = |n| {
                    let t = mixer::track(state, n).unwrap();
                    assert_eq!(t.routes.len(), 1);
                    assert!(t.send_levels.is_empty());
                    t.routes[0]
                };
                let group = output(source);
                assert_eq!(mixer::name(state, group), bus);
                let mix = if bus == "Mix Bus" { group } else { output(group) };
                assert_eq!(mixer::name(state, mix), "Mix Bus");
                assert_eq!(output(mix), 0);
            }
        };
        check(&app.state);
        let after = app.state.project.clone();
        assert_eq!(history::undo(&mut app.state).as_deref(), Some("Mix Prep"));
        assert_eq!(app.state.project.mixer, before.mixer);
        assert_eq!(app.state.project.channels, before.channels);
        assert_eq!(history::redo(&mut app.state).as_deref(), Some("Mix Prep"));
        assert_eq!(app.state.project.mixer, after.mixer);
        check(&app.state);
        let file = dir.path().join("buses.lmn");
        app.save_to(file.clone());
        let mut reopened = App::new(None);
        reopened.open(file);
        check(&reopened.state);
    }

    #[test]
    fn playlist_review_preserves_files_and_existing_routes_and_is_one_undo() {
        let mut app = App::new(None);
        *app.state.project = crate::app::default_project();
        app.state.project.mixer = (0..2).map(os_model::MixerTrack::new).collect();
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("Audio 001.wav");
        let shared = dir.path().join("Audio 002.wav");
        sample(&source);
        sample(&shared);
        let source_bytes = std::fs::read(&source).unwrap();
        let index = pl::add_audio_clip(&mut app.state, source.to_str().unwrap(), 0, 0).unwrap();
        let second = pl::add_audio_clip(&mut app.state, shared.to_str().unwrap(), 1, 960).unwrap();
        let reused = pl::clips(&app.state)[second].clone();
        let mut elsewhere = app.state.project.arrangement().unwrap().clone();
        elsewhere.number += 1;
        elsewhere.clips = vec![reused];
        app.state.project.arrangements.push(elsewhere);
        let before = app.state.project.clone();
        let menu = pl::clip_menu_items(
            pl::PickKind::Audio,
            index,
            false,
            false,
            false,
            false,
            false,
        );
        assert!(
            menu.iter()
                .any(|entry| entry.cmd == pl::Cmd::MixPrep(index))
        );
        let depth = app.state.history.len();
        app.state.playlist.sel = vec![index, second];
        pl::run(&mut app, pl::Cmd::MixPrep(index));
        wait(&mut app);
        command(&mut app, Hit::Cancel);
        assert_eq!(app.state.history.len(), depth);
        assert_eq!(app.state.project.arrangement(), before.arrangement());

        pl::run(&mut app, pl::Cmd::MixPrep(index));
        wait(&mut app);
        let Some(Modal {
            body: Body::MixPrep(form),
            ..
        }) = app.state.dialogs.last_mut()
        else {
            panic!()
        };
        form.rows[0].role = "Snare".into();
        apply_detection(&mut form.rows[0], "guitar");
        assert_eq!(form.rows[0].role, "Guitar");
        assert_eq!(form.rows[0].name, "Guitar");
        assert_eq!(form.rows[0].role_source, "Audio");
        apply_detection(&mut form.rows[1], "");
        assert_eq!(form.rows[1].role_source, "Uncertain");
        command(&mut app, Hit::Edit(Edit::Role(0)));
        key(
            &mut app,
            &Key::Character("Lead guitar".into()),
            false,
            false,
            false,
        );
        key(&mut app, &Key::Named(NamedKey::Enter), false, false, false);
        command(&mut app, Hit::Silence);
        let mut canvas = os_ui::Canvas::new(1280, 900, 1.).unwrap();
        app.paint(&mut canvas, None);
        let Some(Modal {
            body: Body::MixPrep(form),
            ..
        }) = app.state.dialogs.last()
        else {
            panic!()
        };
        assert_eq!(form.rows[0].role, "Lead guitar");
        assert_eq!(plan_routes(&app.state, form).tracks.len(), 1);
        assert!(ready(&form.rows[0]).is_some());
        assert_eq!(
            pieces(
                &app.state,
                form,
                &form.rows[0],
                ready(&form.rows[0]).unwrap()
            )
            .len(),
            2
        );

        command(&mut app, Hit::Apply);
        assert_eq!(app.state.history.len(), depth + 1);
        let after = app.state.project.clone();
        assert_eq!(after.mixer.len(), 3);
        assert_eq!(after.mixer[1].name.as_deref(), Some("Lead guitar"));
        let clips = &after.arrangement().unwrap().clips;
        let prepared = &clips[..2];
        assert_eq!(clips.len(), 4);
        assert!(
            prepared
                .iter()
                .all(|c| c.name.as_deref() == Some("Lead guitar") && c.gain() > 1.)
        );
        assert!(prepared[0].position > 0);
        assert!(prepared[0].position + prepared[0].length < prepared[1].position);
        let source_channel = |clip: &Clip| match clip.source {
            ClipSource::Channel(id) => id,
            _ => panic!(),
        };
        assert_eq!(
            after
                .channel(source_channel(&prepared[0]))
                .unwrap()
                .mixer_track,
            1
        );
        assert_eq!(
            after
                .channel(source_channel(&clips[2]))
                .unwrap()
                .mixer_track,
            0
        );
        assert_eq!(after.arrangements[1], before.arrangements[1]);
        assert_eq!(std::fs::read(&source).unwrap(), source_bytes);
        assert_eq!(history::undo(&mut app.state).as_deref(), Some("Mix Prep"));
        assert_eq!(app.state.project.mixer, before.mixer);
        assert_eq!(app.state.project.channels, before.channels);
        assert_eq!(app.state.project.arrangements, before.arrangements);
        assert_eq!(history::redo(&mut app.state).as_deref(), Some("Mix Prep"));
        assert_eq!(app.state.project.mixer, after.mixer);
        assert_eq!(app.state.project.channels, after.channels);
        assert_eq!(app.state.project.arrangements, after.arrangements);

        let file = dir.path().join("prepared.lmn");
        app.save_to(file.clone());
        let mut reopened = App::new(None);
        reopened.open(file);
        let clips = pl::clips(&reopened.state);
        assert_eq!(clips.len(), 4);
        assert_eq!(clips[0].name.as_deref(), Some("Lead guitar"));
        assert_eq!(clips[0].gain(), prepared[0].gain());
        assert_eq!(
            reopened
                .state
                .project
                .channel(source_channel(&clips[0]))
                .unwrap()
                .mixer_track,
            1
        );

        crate::mix_assistant::open(&mut reopened);
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            crate::mix_assistant::tick(&mut reopened);
            crate::mix_assistant::command(&mut reopened, crate::mix_assistant::Hit::MixPrep);
            if matches!(
                reopened.state.dialogs.last().map(|m| &m.body),
                Some(Body::MixPrep(_))
            ) {
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
        let Some(Modal {
            body: Body::MixPrep(form),
            ..
        }) = reopened.state.dialogs.last()
        else {
            panic!()
        };
        assert_eq!(form.rows.len(), 2);
        assert_eq!(form.mode, Mode::Keep);
    }
}
