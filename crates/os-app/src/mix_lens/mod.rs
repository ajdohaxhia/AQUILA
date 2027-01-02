// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Hear the clash. The tracks of a passage are heard one by one, and the pairs that get in each other's way are found
//! (`os_clash`). Of each one sees and hears where, and lets one of the two step aside there while the other one plays.

pub(crate) mod audio;
mod routing;
mod shown;
mod view;

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{Receiver, TryRecvError},
};
use std::time::Instant;

use os_dsp::mix_lens::{BandOverlap, BandReport};
use os_engine::{Sample, SharedEffect};
use os_model::{Clip, Id, MixerTrack, Project, SlotPlugin};
use serde_json::{Value, json};

use crate::{
    app::App,
    dialog::{Answer, Body, Reply},
    history::{self, Snap},
    mixer, mix_assistant, project_plugins,
};

use audio::Heard;
pub(crate) use shown::rank;
use shown::Shown;
pub(crate) use view::{Form, Hit, paint};
use view::Phase;

const EFFECT_NAME: &str = ml_spectral_duck::NAME;

#[derive(Default)]
pub(crate) struct Session {
    next_id: u64,
    job: Option<Job>,
    pending: Option<Pending>,
    audition: Option<Instant>,
    /// What is played as soon as it is there: the passage without the change (0) or with it (1).
    wants: Option<usize>,
}

impl Session {
    pub(crate) fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub(crate) fn auditioning(&self) -> bool {
        self.audition.is_some()
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Input {
    source: u16,
    target: u16,
    span: (u64, u64),
}

struct Job {
    id: u64,
    mcp: bool,
    input: Input,
    snapshot: Project,
    insert_ids: [u64; 2],
    playback: Project,
    context: RenderContext,
    rate: u32,
    report: Option<BandReport>,
    /// Every track of the passage on its own, and the passage as it is.
    heard: Option<Heard>,
    before: Option<mix_assistant::Render>,
    outcome: Outcome,
}

#[derive(Clone, Copy, PartialEq)]
struct RenderContext {
    tempo: f64,
    plugin_revision: u64,
    bypassed: bool,
    pattern: u16,
    playlist_solo: Option<usize>,
}

fn context(app: &App) -> RenderContext {
    RenderContext {
        tempo: app.state.tempo,
        plugin_revision: app.plugins.edit_revision,
        bypassed: app.state.mixer.all_fx_bypassed,
        pattern: app.state.pattern,
        playlist_solo: app.state.playlist.solo.as_ref().map(|(row, _)| usize::from(*row)),
    }
}

struct Pending {
    cancel: Arc<AtomicBool>,
    receive: Receiver<Result<audio::Rendered, String>>,
    stage: Stage,
}

enum Stage {
    Measure,
    Preview { proposal: Box<Proposal> },
}

enum Outcome {
    Working,
    /// The pairs are known, and one of them is looked at.
    Heard,
    Empty,
    Failed(String),
    Stale,
    Ready(Box<Review>),
}

struct Review {
    proposal: Box<Proposal>,
    /// The passage without the change and with it, equally loud.
    samples: [Arc<Sample>; 2],
}

struct Proposal {
    source: u16,
    target: u16,
    slot: u8,
    port: usize,
    effect: SlotPlugin,
    state: Vec<u8>,
    band: BandOverlap,
    threshold_db: f32,
    depth_db: f32,
}

impl Job {
    fn stale(&self, app: &App) -> bool {
        self.context != context(app)
            || self.snapshot != app.state.project
            || self.input.source != 0 && insert_ids(app, self.input) != Some(self.insert_ids)
    }
}

/// How deep the cut is that the control socket proposes, in dB.
const GENTLE: f32 = 3.0;
/// So long a passage is listened to, in seconds: what one can have in one's ear.
const LONGEST: f64 = 24.0;

pub(crate) fn start_mcp(app: &mut App, source: u16, target: u16, span: (u64, u64)) -> Result<u64, String> {
    if app.modal_open() {
        return Err("Close the open dialog before starting Mix Lens.".into());
    }
    start(app, Input { source, target, span })
}

fn start(app: &mut App, input: Input) -> Result<u64, String> {
    if input.span.0 >= input.span.1 || input.span.1 > u64::from(u32::MAX) {
        return Err("Select a non-empty Playlist time range.".into());
    }
    for id in [input.source, input.target] {
        if id == 0 || !mixer::track(&app.state, id).is_some_and(|track| !track.clip_fx) {
            return Err("Choose two mixer inserts other than the Master.".into());
        }
    }
    if input.source == input.target {
        return Err("Choose two different inserts.".into());
    }
    let insert_ids = insert_ids(app, input).ok_or("The selected inserts changed.")?;
    let request = audio::Request { span: input.span, pair: Some([input.source, input.target]), listen: vec![input.source, input.target], ..Default::default() };
    begin(app, input, insert_ids, request, true)
}

/// Every insert that something plays into, and which of them play into each other.
fn playing(project: &Project) -> (Vec<u16>, Vec<(u16, u16)>) {
    let strip = |id: u16| project.mixer.iter().find(|m| m.index == id && !m.clip_fx);
    // Where the sound of an insert goes on to, all the way. A route at nothing is only a key.
    let onward = |id: u16| {
        let (mut open, mut seen) = (vec![id], Vec::new());
        while let Some(m) = open.pop().and_then(strip) {
            for to in &m.routes {
                let silent = m.send_levels.iter().any(|(t, level)| t == to && *level <= 0.0);
                if *to != 0 && !silent && !seen.contains(to) && *to != id { seen.push(*to); open.push(*to); }
            }
        }
        seen
    };
    let mut ids: Vec<u16> = project.channels.iter().map(|c| c.mixer_track).filter(|id| *id != 0 && strip(*id).is_some()).collect();
    let buses: Vec<u16> = ids.iter().flat_map(|id| onward(*id)).filter(|id| strip(*id).is_some()).collect();
    ids.extend(buses);
    ids.sort_unstable();
    ids.dedup();
    let joined = ids.iter().flat_map(|id| onward(*id).into_iter().map(move |to| (*id, to))).collect();
    (ids, joined)
}

/// What is listened to: the loop, and where there is none, or a long one, the bars in which most is going on.
pub(crate) fn passage(project: &Project, longest: f64) -> Result<(u64, u64), String> {
    let clips: Vec<&Clip> = project.arrangement().map_or(&[][..], |a| a.clips.as_slice()).iter().filter(|c| !c.muted).collect();
    let end = clips.iter().map(|c| u64::from(c.position) + u64::from(c.length)).max().unwrap_or(0);
    let looped = project.playlist_loop.map(|(a, b)| (u64::from(a.min(b)), u64::from(a.max(b)).min(end))).filter(|(a, b)| a < b);
    let (from, to) = looped.unwrap_or((0, end));
    if from >= to {
        return Err("There is nothing in the Playlist to listen to yet.".into());
    }
    let tempo = project.tempo_map(project.tempo.unwrap_or(140.0));
    let speed = 2.0_f64.powf(f64::from(project.varispeed_cents.clamp(-1200, 1200)) / 1200.0);
    let seconds = |tick: u64| tempo.seconds(tick as f64) / speed;
    if seconds(to) - seconds(from) <= longest && seconds(to) <= audio::MAX_RENDER_SECONDS as f64 {
        return Ok((from, to));
    }
    let bar = u64::from(project.bar_ticks());
    let mut wide = 8 * bar;
    while wide > bar && seconds(from + wide) - seconds(from) > longest {
        wide /= 2;
    }
    let busy = |start: u64| -> u64 {
        clips.iter().map(|c| { let a = u64::from(c.position); (a + u64::from(c.length)).min(start + wide).saturating_sub(a.max(start)) }).sum()
    };
    let mut best = (busy(from), from);
    let mut start = from;
    while start + wide <= to && seconds(start + wide) <= audio::MAX_RENDER_SECONDS as f64 {
        let much = busy(start);
        if much > best.0 { best = (much, start); }
        start += wide / 2;
    }
    Ok((best.1, (best.1 + wide).min(to)))
}

/// What it is called in the menu of a track.
pub(crate) const LABEL: &str = "Hear what clashes…";

/// Opens the lens: with a track, on who gets in its way.
pub(crate) fn open(app: &mut App, track: Option<u16>) {
    if app.modal_open() {
        return;
    }
    let selected: Vec<u16> = mixer::selected(&app.state).into_iter().filter(|id| *id != 0).take(2).collect();
    let wanted = track.map_or(if selected.len() == 2 { selected } else { Vec::new() }, |t| vec![t]);
    app.state.playlist.popup = None;
    app.show_form(Body::MixLens(Box::new(Form::new(wanted, None))));
    again(app);
}

/// Listens to the song, or says why not.
fn again(app: &mut App) {
    let begun = listen_to_all(app);
    let Some(form) = form(app) else { return };
    form.shown = None;
    form.pairs.clear();
    form.status.clear();
    form.progress = 0.0;
    form.phase = Phase::Listening;
    match begun {
        Ok(id) => form.job = Some(id),
        Err(error) => { form.status = error; form.phase = Phase::Ready; }
    }
    app.invalidate();
}

fn listen_to_all(app: &mut App) -> Result<u64, String> {
    let (listen, joined) = playing(&app.state.project);
    if listen.len() < 2 {
        return Err("It takes two tracks to get in each other's way.".into());
    }
    let span = passage(&app.state.project, LONGEST)?;
    let request = audio::Request { span, listen, joined, ..Default::default() };
    begin(app, Input { source: 0, target: 0, span }, [0; 2], request, false)
}

fn begin(app: &mut App, input: Input, insert_ids: [u64; 2], request: audio::Request, mcp: bool) -> Result<u64, String> {
    if app.loading() || app.state.rec.recording() || app.audio_rec.is_some() {
        return Err("Finish the current render, load or recording before using Mix Lens.".into());
    }
    let playback = crate::rack::play_project(&app.state);
    validate_duration(&playback, input.span)?;
    if crate::audio_edits::pending(&playback) {
        return Err("Wait for the current audio edits to finish.".into());
    }
    crate::clip_effects::validate(&playback)?;
    let rate = crate::transport::Transport::device_rate().unwrap_or(44_100);
    app.mix_lens.next_id = app.mix_lens.next_id.wrapping_add(1).max(1);
    let id = app.mix_lens.next_id;
    let snapshot = app.state.project.clone();
    app.mix_lens.wants = None;
    app.mix_lens.job = Some(Job {
        id,
        mcp,
        input,
        snapshot,
        insert_ids,
        playback: playback.clone(),
        context: context(app),
        rate,
        report: None,
        heard: None,
        before: None,
        outcome: Outcome::Working,
    });
    stop(app);
    crate::browser_preview::dismiss(app);
    app.state.playlist.picker_ui.stop_previews();
    set_offline(app, true);
    queue(app, &playback, rate, request, Stage::Measure);
    Ok(id)
}

fn insert_ids(app: &App, input: Input) -> Option<[u64; 2]> {
    Some([mixer::track(&app.state, input.source)?.runtime_id, mixer::track(&app.state, input.target)?.runtime_id])
}

fn validate_duration(project: &Project, span: (u64, u64)) -> Result<(), String> {
    let tempo = project.tempo_map(project.tempo.unwrap_or(140.0));
    let speed = 2.0_f64.powf(f64::from(project.varispeed_cents.clamp(-1200, 1200)) / 1200.0);
    let seconds = |tick| tempo.seconds(tick as f64) / speed;
    let end = seconds(span.1);
    if !end.is_finite() || end > audio::MAX_RENDER_SECONDS as f64 {
        return Err("Mix Lens supports passages in the first 15 minutes of the song.".into());
    }
    if end - seconds(span.0) > audio::MAX_SELECTION_SECONDS as f64 {
        return Err("Select up to 30 seconds for a full-length Mix Lens A/B preview.".into());
    }
    Ok(())
}

fn effect_index(app: &App) -> Result<usize, String> {
    app.plugins
        .effects
        .iter()
        .position(|effect| effect.desc.format == os_host::Format::Clap && effect.desc.id == ml_spectral_duck::ID)
        .ok_or_else(|| "Spectral Duck is unavailable.".into())
}

fn set_offline(app: &mut App, offline: bool) {
    app.plugins.set_offline(offline);
    if offline {
        lemon_sampler::stream::export_started();
    } else {
        lemon_sampler::stream::export_finished();
    }
    lemon_parametric_eq_2::set_exporting(offline);
}

fn queue(app: &mut App, project: &Project, rate: u32, request: audio::Request, stage: Stage) {
    let cancel = Arc::new(AtomicBool::new(false));
    let receive = app.transport.render_mix_lens(project, rate, request, cancel.clone());
    app.mix_lens.pending = Some(Pending { cancel, receive, stage });
    app.invalidate();
}

fn prepare(app: &mut App, job: &Job, band: BandOverlap, depth_db: f32) -> Result<(Proposal, Project, SharedEffect), String> {
    let Input { source, target, .. } = job.input;
    for id in [source, target] {
        if mixer::locked(&app.state, id) {
            return Err(mixer::LOCK_MESSAGE.into());
        }
    }
    let track = mixer::track(&app.state, target).ok_or("The destination changed.")?;
    if job.context.bypassed || !track.slots_enabled && track.slots.iter().any(Option::is_some) {
        return Err("Enable the destination effects before preparing the proposal.".into());
    }
    let capacity = mixer::user_slot_capacity(&app.state, target);
    let logical = (0..capacity)
        .rfind(|&i| track.slots[usize::from(mixer::visible_user_slot(&app.state, target, i))].is_some())
        .map_or(0, |i| i + 1);
    if logical == capacity {
        return Err("The destination effect chain is full.".into());
    }
    let slot = mixer::visible_user_slot(&app.state, target, logical);
    let threshold_db = (band.source_dbfs - 6.0).clamp(-72.0, 0.0);
    let state = ml_spectral_duck::preset_state(band.frequency_hz, band.width_octaves, threshold_db, depth_db);
    let index = effect_index(app)?;
    let port = routing::port(&job.snapshot, source, target);
    let reference = project_plugins::plugin_ref(&app.plugins.effects[index].desc, state.clone());
    let wrapper = os_flp::wrapper::set_input_port(&os_flp::wrapper::encode(None, &reference), 1, port as i32)
        .ok_or("Could not assign the Spectral Duck sidechain.")?;
    let effect = SlotPlugin { id: Id::NONE, name: os_flp::wrapper::WRAPPER.into(), state: wrapper, midi: Default::default() };
    let mut saved = job.snapshot.clone();
    project_plugins::store_mixer_slots(&mut saved, &app.plugins, &[source, target])?;
    let tracks = routing::route(&saved, source, target, slot, port, effect.clone())?;
    let mut playback = job.playback.clone();
    for changed in &tracks {
        let track = playback
            .mixer
            .iter_mut()
            .find(|track| track.index == changed.index)
            .ok_or("The mixer changed while preparing the proposal.")?;
        *track = MixerTrack { enabled: track.enabled, ..changed.clone() };
    }
    let hosted = app.plugins.prepare_effect(index, Some(&state), true)?;
    let plugin = hosted.plugin.clone();
    let mut locked = plugin.lock().map_err(|_| "Spectral Duck is unavailable.")?;
    locked.set_offline(true);
    drop(locked);
    Ok((Proposal { source, target, slot, port, effect, state, band, threshold_db, depth_db }, playback, plugin))
}

pub(crate) fn tick(app: &mut App) {
    if app.mix_lens.audition.is_some_and(|a| a.elapsed().as_millis() > 400) && !app.transport.preview_status().0 {
        stop(app);
    }
    let Some(pending) = app.mix_lens.pending.as_ref() else { return };
    if app.mix_lens.job.as_ref().is_none_or(|job| job.stale(app)) {
        pending.cancel.store(true, Ordering::Release);
    }
    let result = match pending.receive.try_recv() {
        Ok(result) => result,
        Err(TryRecvError::Disconnected) => Err("The Mix Lens renderer stopped.".into()),
        Err(TryRecvError::Empty) => {
            let progress = app.transport.offline_progress();
            if let Some(form) = form(app) {
                if (progress - form.progress).abs() >= 0.01 {
                    form.progress = progress;
                    app.invalidate();
                }
            }
            return;
        }
    };
    let pending = app.mix_lens.pending.take().unwrap();
    let continuing = advance(app, pending.stage, result);
    if !continuing {
        set_offline(app, false);
    }
    update(app);
    if let Some(which) = app.mix_lens.wants.take_if(|_| !continuing) {
        if let Err(error) = play_mix(app, which) { say(app, error); }
    }
}

fn advance(app: &mut App, stage: Stage, result: Result<audio::Rendered, String>) -> bool {
    let Some(mut job) = app.mix_lens.job.take() else { return false };
    job.outcome = if job.stale(app) {
        Outcome::Stale
    } else {
        match (stage, result) {
            (_, Err(error)) => Outcome::Failed(error),
            (Stage::Measure, Ok(rendered)) => {
                let candidate = rendered.report.as_ref().and_then(|report| report.candidate);
                (job.report, job.heard, job.before) = (rendered.report, rendered.heard, Some(rendered.master));
                match candidate {
                    _ if !job.mcp => Outcome::Heard,
                    None => Outcome::Empty,
                    Some(band) => match attempt(app, job, band, GENTLE) {
                        Ok(()) => return true,
                        Err((back, error)) => { job = *back; Outcome::Failed(error) }
                    },
                }
            }
            (Stage::Preview { proposal }, Ok(rendered)) => {
                match job.before.as_ref().and_then(|before| mix_assistant::compare(before, &rendered.master)) {
                    Some(pair) => Outcome::Ready(Box::new(Review { proposal, samples: pair.samples })),
                    None => Outcome::Failed("The Master is silent or the comparison could not be matched.".into()),
                }
            }
        }
    };
    app.mix_lens.job = Some(job);
    false
}

/// Plays the passage once more, out of hearing, with the change in it. The job comes back when that is not possible.
fn attempt(app: &mut App, mut job: Job, band: BandOverlap, depth_db: f32) -> Result<(), (Box<Job>, String)> {
    let (proposal, playback, effect) = match prepare(app, &job, band, depth_db) {
        Ok(prepared) => prepared,
        Err(error) => return Err((Box::new(job), error)),
    };
    let (rate, span) = (job.rate, job.input.span);
    let request = audio::Request { span, effect: Some((job.input.target, proposal.slot, proposal.port, effect)), ..Default::default() };
    job.outcome = Outcome::Working;
    app.mix_lens.job = Some(job);
    queue(app, &playback, rate, request, Stage::Preview { proposal: Box::new(proposal) });
    Ok(())
}

fn ticket(app: &App, id: u64) -> Result<&Job, String> {
    app.mix_lens.job.as_ref().filter(|job| job.mcp && job.id == id).ok_or_else(|| "Unknown Mix Lens request.".into())
}

fn band_json(band: BandOverlap) -> Value {
    json!({
        "frequency_hz": band.frequency_hz, "width_octaves": band.width_octaves,
        "source_dbfs": band.source_dbfs, "target_dbfs": band.target_dbfs, "overlap": band.overlap,
    })
}

pub(crate) fn status_mcp(app: &mut App, id: u64) -> Result<Value, String> {
    let job = ticket(app, id)?;
    if job.stale(app) || matches!(job.outcome, Outcome::Stale) {
        return Ok(json!({"status":"stale"}));
    }
    let mut response = match &job.outcome {
        Outcome::Working | Outcome::Heard => json!({"status":"running","progress":app.transport.offline_progress()}),
        Outcome::Empty => json!({"status":"no_proposal"}),
        Outcome::Failed(error) => json!({"status":"failed","message":error}),
        Outcome::Ready(review) => {
            let p = &review.proposal;
            json!({"status":"ready","proposal":{
                "effect":EFFECT_NAME,"frequency_hz":p.band.frequency_hz,
                "width_octaves":p.band.width_octaves,"threshold_db":p.threshold_db,
                "depth_db":p.depth_db,"attack_ms":10.0,"release_ms":120.0
            }})
        }
        Outcome::Stale => unreachable!(),
    };
    response["source"] = json!(job.input.source);
    response["target"] = json!(job.input.target);
    response["span_ticks"] = json!([job.input.span.0, job.input.span.1]);
    if let Some(report) = &job.report {
        response["measurement_point"] = json!("post_fader");
        response["bands"] = json!(report.bands.iter().copied().map(band_json).collect::<Vec<_>>());
    }
    Ok(response)
}

pub(crate) fn present_mcp(app: &mut App, id: u64) -> Result<(), String> {
    let job = ticket(app, id)?;
    if job.stale(app) || !matches!(job.outcome, Outcome::Ready(_)) {
        return Err("Mix Lens has no current proposal to present.".into());
    }
    if form(app).is_some_and(|form| form.job == Some(id)) {
        return Ok(());
    }
    if app.modal_open() {
        return Err("Close the open dialog before presenting Mix Lens.".into());
    }
    app.show_form(Body::MixLens(Box::new(Form::new(Vec::new(), Some(id)))));
    update(app);
    Ok(())
}

pub(crate) fn revoke_mcp(app: &mut App, id: u64) {
    if ticket(app, id).is_ok() {
        if form(app).is_some_and(|form| form.job == Some(id)) {
            if let Some(job) = app.mix_lens.job.as_mut() {
                job.mcp = false;
            }
        } else {
            discard(app);
        }
    }
}

fn discard(app: &mut App) {
    if let Some(pending) = &app.mix_lens.pending {
        pending.cancel.store(true, Ordering::Release);
    }
    app.mix_lens.job = None;
}

pub(crate) fn leave_project(app: &mut App) {
    discard(app);
    stop(app);
    update(app);
}

pub(crate) fn closed(app: &mut App, form: &Form) {
    stop(app);
    if app.mix_lens.job.as_ref().is_some_and(|job| Some(job.id) == form.job && !job.mcp) {
        discard(app);
    }
}

fn stop(app: &mut App) {
    if app.mix_lens.audition.take().is_some() {
        app.transport.stop_preview();
        if let Some(form) = form(app) { form.playing = None; }
        app.invalidate();
    }
}

fn form(app: &mut App) -> Option<&mut Form> {
    match &mut app.state.dialogs.last_mut()?.body {
        Body::MixLens(form) => Some(form),
        _ => None,
    }
}

fn say(app: &mut App, words: String) {
    if let Some(form) = form(app) { form.status = words; }
    app.invalidate();
}

/// The job of the window, as long as the song is the one that was heard.
fn current(app: &mut App) -> Result<&mut Job, String> {
    let id = form(app).and_then(|form| form.job).ok_or("Listen to the song first.")?;
    if app.mix_lens.job.as_ref().is_none_or(|job| job.id != id || job.stale(app)) {
        return Err("The song has changed. Listen again.".into());
    }
    app.mix_lens.job.as_mut().ok_or_else(|| "Listen to the song first.".into())
}

/// Brings the window up to what is known.
fn update(app: &mut App) {
    let id = form(app).and_then(|form| form.job);
    let Some(job) = app.mix_lens.job.as_ref().filter(|job| Some(job.id) == id) else { return };
    let stale = job.stale(app) || matches!(job.outcome, Outcome::Stale);
    let status = match &job.outcome {
        _ if stale => "The song has changed. Listen again.".into(),
        Outcome::Failed(error) => error.clone(),
        _ => String::new(),
    };
    let phase = match &job.outcome {
        Outcome::Working if !stale => if job.heard.is_some() { Phase::Trying } else { Phase::Listening },
        _ => Phase::Ready,
    };
    let pairs = job.heard.as_ref().map_or_else(Vec::new, |h| h.pairs.iter().map(|p| ([h.tracks[p.a].id, h.tracks[p.b].id], p.much)).collect::<Vec<_>>());
    let pairs = pairs.into_iter().map(|(ids, much)| (ordered(app, ids), much)).collect::<Vec<_>>();
    let Some(form) = form(app) else { return };
    (form.status, form.phase, form.progress, form.pairs) = (status, phase, 0.0, pairs);
    // The selected strips first, if they are in each other's way; or the worst pair of the song.
    let begin = (form.shown.is_none() && !form.pairs.is_empty()).then(|| form.pairs.iter().position(|(ids, _)| form.wanted.iter().all(|id| ids.contains(id))).unwrap_or(0));
    if let Some(pair) = begin { choose(app, pair, None); }
    app.invalidate();
}

/// Who of two stays, and who makes room, as their names tell.
fn ordered(app: &App, ids: [u16; 2]) -> [u16; 2] {
    let rank = |id: u16| (shown::rank(&mixer::name(&app.state, id)), id);
    if rank(ids[0]) <= rank(ids[1]) { ids } else { [ids[1], ids[0]] }
}

/// Looks at one of the pairs; `front`: who stays, if it is not as their names tell.
fn choose(app: &mut App, pair: usize, front: Option<u16>) {
    let Some(ids) = app.mix_lens.job.as_ref().and_then(|job| job.heard.as_ref()).and_then(|h| h.pairs.get(pair).map(|p| [h.tracks[p.a].id, h.tracks[p.b].id])) else { return };
    let ids = match front { Some(front) if front == ids[1] => [ids[1], ids[0]], Some(_) => ids, None => ordered(app, ids) };
    let Some(inserts) = insert_ids(app, Input { source: ids[0], target: ids[1], span: (0, 0) }) else { return };
    let Some(job) = app.mix_lens.job.as_mut() else { return };
    let Some(heard) = job.heard.as_ref() else { return };
    let who = ids.map(|id| heard.tracks.iter().position(|t| t.id == id).unwrap_or(0));
    let mut shown = Shown::of(heard, pair, who);
    // What was proposed for another pair, or the other way round, is no longer it.
    if (job.input.source, job.input.target) != (ids[0], ids[1]) {
        (job.input.source, job.input.target, job.insert_ids) = (ids[0], ids[1], inserts);
        if matches!(job.outcome, Outcome::Ready(_)) { job.outcome = Outcome::Heard; }
    }
    if let Some(form) = form(app) {
        if let Some(old) = form.shown.as_ref().filter(|old| old.pair == pair) { shown.spot = old.spot.min(shown.spots.len().saturating_sub(1)); }
        form.shown = Some(shown);
    }
    app.invalidate();
}

/// Forgets what was tried: something else is asked for now.
fn undecided(app: &mut App) {
    if let Some(job) = app.mix_lens.job.as_mut() { if matches!(job.outcome, Outcome::Ready(_) | Outcome::Failed(_)) { job.outcome = Outcome::Heard; } }
    if let Some(form) = form(app) { form.status.clear(); }
}

fn play(app: &mut App, sample: Arc<Sample>, what: Hit) {
    stop(app);
    let duration = sample.frames() as f64 / f64::from(sample.rate);
    let project = crate::browser_preview::project("Mix Lens.wav", duration, 0.0, 120.0);
    app.transport.preview_for(project, None, sample);
    app.mix_lens.audition = Some(Instant::now());
    if let Some(form) = form(app) { form.playing = Some(what); }
}

/// Plays only what clashes: that band of both tracks, and only while they do.
fn play_clash(app: &mut App) -> Result<(), String> {
    current(app)?;
    let Some((who, spot)) = form(app).and_then(|f| f.shown.as_ref()).and_then(|s| Some((s.who, s.spots.get(s.spot)?.clone()))) else { return Err("Nothing gets in the way here.".into()) };
    let heard = current(app)?.heard.as_ref().ok_or("Listen to the song first.")?;
    let [a, b] = who.map(|k| heard.tracks[k].mono.as_slice());
    let sample = audio::sample(os_clash::listen(a, b, &spot, heard.rate), heard.rate);
    play(app, sample, Hit::Clash);
    Ok(())
}

/// Plays the passage without the change (0) or with it (1); it is made first when it is not there yet.
fn play_mix(app: &mut App, which: usize) -> Result<(), String> {
    if let Outcome::Ready(review) = &current(app)?.outcome {
        let sample = review.samples[which].clone();
        play(app, sample, Hit::Mix(which == 1));
        return Ok(());
    }
    let (band, depth) = asked(app)?;
    stop(app);
    let job = app.mix_lens.job.take().ok_or("Listen to the song first.")?;
    set_offline(app, true);
    if let Err((job, error)) = attempt(app, job, band, depth) {
        set_offline(app, false);
        app.mix_lens.job = Some(*job);
        return Err(error);
    }
    app.mix_lens.wants = Some(which);
    update(app);
    Ok(())
}

/// Where one of the two steps aside, and how far, as the window has it.
fn asked(app: &mut App) -> Result<(BandOverlap, f32), String> {
    current(app)?;
    let depth = form(app).map_or(0.0, |form| form.depth());
    let Some(Body::MixLens(form)) = app.state.dialogs.last().map(|d| &d.body) else { return Err("Open Mix Lens first.".into()) };
    let heard = app.mix_lens.job.as_ref().and_then(|job| job.heard.as_ref());
    let band = form.shown.as_ref().zip(heard).and_then(|(shown, heard)| shown.band(heard)).ok_or("Nothing gets in the way here.")?;
    Ok((band, depth))
}

fn apply(app: &mut App) -> Result<(), String> {
    if !matches!(current(app)?.outcome, Outcome::Ready(_)) {
        let (band, depth) = asked(app)?;
        let job = app.mix_lens.job.take().ok_or("Listen to the song first.")?;
        let prepared = prepare(app, &job, band, depth);
        app.mix_lens.job = Some(job);
        return keep(app, &prepared?.0);
    }
    let Some(Job { outcome: Outcome::Ready(review), .. }) = app.mix_lens.job.take_if(|_| true) else { return Err("Listen to the song first.".into()) };
    keep(app, &review.proposal)
}

/// Puts the change into the mixer: one step to undo.
fn keep(app: &mut App, p: &Proposal) -> Result<(), String> {
    let (source, target) = (p.source, p.target);
    let ids = [source, target];
    if ids.into_iter().any(|id| mixer::locked(&app.state, id)) {
        return Err(mixer::LOCK_MESSAGE.into());
    }
    let mut saved = app.state.project.clone();
    project_plugins::store_mixer_slots(&mut saved, &app.plugins, &ids)?;
    let snapshots = ids
        .into_iter()
        .map(|id| {
            let mut copy = mixer::channel_copy(&app.state, id).ok_or("The mixer changed.")?;
            copy.track = saved.mixer.iter().find(|track| track.index == id).ok_or("The mixer changed.")?.clone();
            Ok(copy)
        })
        .collect::<Result<Vec<_>, &str>>()?;
    let key = crate::plugins::fx_key(target, p.slot);
    let tracks = routing::route(&saved, source, target, p.slot, p.port, p.effect.clone())?;
    let index = effect_index(app)?;
    let state = p.state.clone();
    let hosted = app.plugins.prepare_effect(index, Some(&state), true)?;
    history::record(&mut app.state, "Mix Lens · Spectral Duck", Snap::RackStrips(snapshots));
    for changed in tracks {
        let track = mixer::track_mut(&mut app.state, changed.index).expect("validated mixer track");
        *track = changed;
    }
    app.plugins.hosted.insert(key, hosted);
    app.transport.set_effects(app.plugins.effects());
    app.state.piano.dirty = true;
    app.sync_live();
    app.state.message = Some(format!("{} makes room for {}.", mixer::name(&app.state, target), mixer::name(&app.state, source)));
    discard(app);
    app.answer(Reply::Button(Answer::Ok));
    Ok(())
}

pub(crate) fn command(app: &mut App, hit: Hit, x: f32, y: f32) {
    let busy = app.mix_lens.busy();
    let result = match hit {
        Hit::Stop => { stop(app); Ok(()) }
        // While something is made, only the sound can be stopped.
        _ if busy => return,
        Hit::Again => { discard(app); stop(app); again(app); Ok(()) }
        Hit::Pair(pair) => { stop(app); undecided(app); choose(app, pair, None); play_clash(app) }
        Hit::Swap => {
            let now = form(app).and_then(|f| f.shown.as_ref()).map(|s| (s.pair, s.ids[1]));
            if let Some((pair, front)) = now { stop(app); undecided(app); choose(app, pair, Some(front)); }
            Ok(())
        }
        Hit::Spot(_) | Hit::Field => {
            let spot = form(app).and_then(|f| { let field = f.field(); let shown = f.shown.as_mut()?; let k = match hit { Hit::Spot(k) => k, _ => shown.nearest(field, x, y)? }; let other = k != shown.spot; shown.spot = k.min(shown.spots.len().saturating_sub(1)); Some(other) });
            if spot == Some(true) { undecided(app); }
            play_clash(app)
        }
        Hit::Room => { drag(app, x); app.drag = Some(crate::app::Drag::MixLens); Ok(()) }
        Hit::Clash => play_clash(app),
        Hit::Mix(with) => play_mix(app, usize::from(with)),
        Hit::Apply => apply(app),
    };
    if let Err(error) = result { say(app, error); }
    app.invalidate();
}

/// The slider follows the mouse.
pub(crate) fn drag(app: &mut App, x: f32) {
    if app.mix_lens.busy() { return; }
    let Some(form) = form(app) else { return };
    let room = (form.room_at(x) * view::MOST).round() / view::MOST;
    if room == form.room { return; }
    form.room = room;
    stop(app);
    undecided(app);
    app.invalidate();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_spans_beyond_the_audition_and_render_budgets() {
        let project = Project { tempo: Some(120.0), ppq: 96, ..Project::default() };
        assert!(validate_duration(&project, (0, 96 * 16)).is_ok());
        assert!(validate_duration(&project, (0, 96 * 62)).is_err());
        assert!(validate_duration(&project, (96 * 1801, 96 * 1805)).is_err());
        let slower = Project { varispeed_cents: -1200, ..project };
        assert!(validate_duration(&slower, (0, 96 * 40)).is_err());
    }

    /// A song of four tracks that lasts four bars: a kick on a bass, and a voice in the middle of a pad.
    fn song() -> (App, tempfile::TempDir) {
        use os_model::{Arrangement, ChannelKind, ChannelSound, ClipSource};
        const RATE: usize = 48_000;
        let dir = tempfile::tempdir().unwrap();
        let tone = |hz: f32, t: f32| (std::f32::consts::TAU * hz * t).sin();
        let parts: [(&str, Box<dyn Fn(f32) -> f32>); 4] = [
            ("Bass", Box::new(move |t| 0.22 * tone(61.0, t) + 0.10 * tone(122.0, t) + 0.05 * tone(183.0, t))),
            ("Warm Pad", Box::new(move |t| [261.6, 329.6, 392.0, 784.0, 1_318.5].iter().map(|hz| 0.05 * tone(*hz, t)).sum())),
            ("Lead Vocal", Box::new(move |t| { let on = ((t % 2.0) / 0.05).min((1.4 - t % 2.0) / 0.1).clamp(0.0, 1.0); on * (1..9).map(|k| 0.16 / k as f32 * tone(262.0 * k as f32, t + 0.0004 * tone(5.0, t))).sum::<f32>() })),
            ("Kick 1", Box::new(move |t| { let t = t % 0.5; 0.8 * (-9.0 * t).exp() * tone(58.0 + 90.0 * (-60.0 * t).exp(), t) })),
        ];
        let mut app = App::new(None);
        let mut project = crate::app::test_project();
        project.tempo = Some(120.0);
        let bars = 4 * project.bar_ticks();
        for (k, (name, play)) in parts.iter().enumerate() {
            let samples: Vec<f32> = (0..8 * RATE).map(|i| play(i as f32 / RATE as f32)).collect();
            let path = dir.path().join(format!("{name}.wav"));
            std::fs::write(&path, crate::export::pcm16_stereo(&Sample { rate: RATE as u32, right: samples.clone(), left: samples }).unwrap()).unwrap();
            let channel = &mut project.channels[k];
            (channel.kind, channel.volume, channel.mixer_track) = (ChannelKind::AudioClip, 1.0, k as u16 + 1);
            channel.sound.sampler_flags = Some(ChannelSound::AUDIO_CLIP_FLAGS);
            channel.sample_path = Some(path.to_string_lossy().into_owned());
            project.mixer.iter_mut().find(|m| m.index == k as u16 + 1).unwrap().name = Some((*name).to_owned());
        }
        project.arrangements = vec![Arrangement { clips: (0..4).map(|k| Clip::new(0, bars, k, ClipSource::Channel(k))).collect(), ..Default::default() }];
        app.state.tempo = 120.0;
        app.state.session.project = crate::locked::Locked::new(project);
        app.plugins.effects = crate::plugins::builtin_effects();
        (app, dir)
    }

    fn wait(app: &mut App) {
        let begun = Instant::now();
        while app.mix_lens.busy() {
            tick(app);
            assert!(begun.elapsed().as_secs() < 60, "the render does not end");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// Without a loop, and with a long one, the part of the song in which most is going on.
    #[test]
    fn the_busiest_bars_are_listened_to() {
        let (mut app, _files) = song();
        let project = &mut *app.state.session.project;
        let bar = u64::from(project.bar_ticks());
        assert_eq!(passage(project, LONGEST).unwrap(), (0, 4 * bar));
        let clip = |from: u64, long: u64, track: u16| Clip::new((from * bar) as u32, (long * bar) as u32, track, os_model::ClipSource::Channel(track));
        project.arrangements[0].clips = vec![clip(0, 64, 0), clip(32, 8, 1), clip(32, 8, 2), clip(36, 4, 3)];
        assert_eq!(passage(project, LONGEST).unwrap(), (32 * bar, 40 * bar));
        project.playlist_loop = Some(((40 * bar) as u32, (44 * bar) as u32));
        assert_eq!(passage(project, LONGEST).unwrap(), (40 * bar, 44 * bar));
        project.playlist_loop = None;
        project.arrangements[0].clips.clear();
        assert!(passage(project, LONGEST).is_err());
    }

    /// A bus is made of what plays into it, and a key at nothing is no sound.
    #[test]
    fn a_bus_and_its_tracks_are_one_sound() {
        let (mut app, _files) = song();
        let project = &mut *app.state.session.project;
        for m in project.mixer.iter_mut() {
            match m.index { 1 | 4 => m.routes = vec![6], 6 => m.routes = vec![0], 2 => { m.routes = vec![0, 3]; m.send_levels = vec![(3, 0.0)]; } _ => {} }
        }
        let (ids, joined) = playing(project);
        assert!([1, 2, 3, 4, 6].iter().all(|id| ids.contains(id)), "{ids:?}");
        assert!(joined.contains(&(1, 6)) && joined.contains(&(4, 6)) && !joined.iter().any(|j| j.0 == 2), "{joined:?}");
    }

    /// From the menu of a track to a song in which the kick is heard. `AQUILA_SHOTS=<dir>` saves the window.
    #[test]
    fn who_clashes_is_found_heard_and_put_right() {
        let (mut app, _files) = song();
        crate::prefs::set_check(&crate::dock::ONE_WINDOW, true);
        app.set_design(os_theme::design::Design::Lemon, false);
        app.state.screen = (1440.0, 900.0);
        let mut canvas = os_ui::Canvas::new(1440, 900, 1.0).unwrap();
        let mut look = |app: &mut App, name: &str| {
            app.invalidate();
            app.paint(&mut canvas, None);
            if let Some(dir) = std::env::var_os("AQUILA_SHOTS") { canvas.pixmap.save_png(std::path::Path::new(&dir).join(name)).unwrap(); }
        };
        let original = app.state.project.clone();
        mixer::run(&mut app, mixer::MCmd::Clash(3));
        look(&mut app, "lens-listening.png");
        wait(&mut app);
        let pairs: Vec<_> = form(&mut app).unwrap().pairs.iter().map(|p| p.0).collect();
        // Who stays comes first: the kick before the bass, and the voice before the pad.
        assert!(pairs.len() >= 2 && pairs[..2].contains(&[4, 1]) && pairs[..2].contains(&[3, 2]), "{pairs:?}");
        let ids = |app: &mut App| form(app).unwrap().shown.as_ref().unwrap().ids;
        assert_eq!(ids(&mut app), [3, 2], "one asked about the voice");
        look(&mut app, "lens-voice.png");
        command(&mut app, Hit::Swap, 0.0, 0.0);
        assert_eq!(ids(&mut app), [2, 3]);
        command(&mut app, Hit::Pair(pairs.iter().position(|p| *p == [4, 1]).unwrap()), 0.0, 0.0);
        assert!(ids(&mut app) == [4, 1] && app.mix_lens.auditioning(), "a pair is heard when it is chosen");
        let spot = form(&mut app).unwrap().shown.as_ref().unwrap().spots[0].clone();
        assert!((45.0..90.0).contains(&spot.center_hz()) && spot.times.len() >= 12, "{spot:?}");
        // All the way down, and back where it was.
        look(&mut app, "lens-kick.png");
        let end = form(&mut app).unwrap().field().right() + 200.0;
        drag(&mut app, end);
        assert_eq!(form(&mut app).unwrap().depth(), view::MOST);
        command(&mut app, Hit::Mix(true), 0.0, 0.0);
        assert!(app.mix_lens.busy() && app.state.project == original);
        look(&mut app, "lens-trying.png");
        wait(&mut app);
        assert!(app.mix_lens.auditioning(), "{}", form(&mut app).unwrap().status);
        look(&mut app, "lens-after.png");
        let Some(Outcome::Ready(review)) = app.mix_lens.job.as_ref().map(|j| &j.outcome) else { panic!("nothing was tried") };
        // While the kick sounds there is less of the two in that place, and it is the bass that went.
        let low = |s: &Sample| os_clash::level(&s.left, &spot, s.rate);
        let [before, after] = [0, 1].map(|k| low(&review.samples[k]));
        assert!(after < before - 0.8, "{before} {after}");
        command(&mut app, Hit::Apply, 0.0, 0.0);
        assert!(!app.modal_open(), "{:?}", app.state.message);
        assert_eq!(app.state.message.as_deref(), Some("Bass makes room for Kick 1."));
        assert!(project_plugins::slot_title(app.state.project.mixer.iter().find(|m| m.index == 1).unwrap().slots[0].as_ref().unwrap()).contains("Spectral Duck"));
        assert!(history::undo(&mut app.state).is_some());
        assert_eq!(app.state.project, original);
    }
}
