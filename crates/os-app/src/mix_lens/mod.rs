// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

pub(crate) mod audio;
mod routing;
mod view;

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{Receiver, TryRecvError},
};
use std::time::Instant;

use os_dsp::mix_lens::{BandOverlap, BandReport};
use os_engine::{Sample, SharedEffect};
use os_model::{Id, MixerTrack, Project, SlotPlugin};
use serde_json::{Value, json};

use crate::{
    app::App,
    dialog::{Answer, Body, Reply},
    history::{self, Snap},
    mixer, mix_assistant, project_plugins,
};

pub(crate) use view::{Form, Hit, open, paint};
use view::{form, update};

const EFFECT_NAME: &str = ml_spectral_duck::NAME;

#[derive(Default)]
pub(crate) struct Session {
    next_id: u64,
    job: Option<Job>,
    pending: Option<Pending>,
    audition: Option<Instant>,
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
    Preview { before: mix_assistant::Render, proposal: Box<Proposal>, bands: [Arc<Sample>; 2] },
}

enum Outcome {
    Working,
    Empty,
    Failed(String),
    Stale,
    Ready(Box<Review>),
}

struct Review {
    proposal: Box<Proposal>,
    samples: [Arc<Sample>; 4],
}

struct Proposal {
    slot: u8,
    port: usize,
    effect: SlotPlugin,
    state: Vec<u8>,
    band: BandOverlap,
    threshold_db: f32,
}

impl Job {
    fn stale(&self, app: &App) -> bool {
        self.context != context(app)
            || self.snapshot != app.state.project
            || insert_ids(app, self.input) != Some(self.insert_ids)
    }
}

pub(crate) fn start_mcp(app: &mut App, source: u16, target: u16, span: (u64, u64)) -> Result<u64, String> {
    if app.modal_open() {
        return Err("Close the open dialog before starting Mix Lens.".into());
    }
    start(app, Input { source, target, span }, true)
}

fn start(app: &mut App, input: Input, mcp: bool) -> Result<u64, String> {
    if app.loading() || app.state.rec.recording() || app.audio_rec.is_some() {
        return Err("Finish the current render, load or recording before using Mix Lens.".into());
    }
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
    let insert_ids = insert_ids(app, input).ok_or("The selected inserts changed.")?;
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
        outcome: Outcome::Working,
    });
    stop(app);
    crate::browser_preview::dismiss(app);
    app.state.playlist.picker_ui.stop_previews();
    set_offline(app, true);
    queue(
        app,
        &playback,
        rate,
        audio::Request { span: input.span, pair: Some([input.source, input.target]), effect: None },
        Stage::Measure,
    );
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

fn prepare(app: &mut App, job: &Job, band: BandOverlap) -> Result<(Proposal, Project, SharedEffect), String> {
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
    let state = ml_spectral_duck::preset_state(band.frequency_hz, band.width_octaves, threshold_db);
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
    Ok((Proposal { slot, port, effect, state, band, threshold_db }, playback, plugin))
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
}

fn advance(app: &mut App, stage: Stage, result: Result<audio::Rendered, String>) -> bool {
    let Some(mut job) = app.mix_lens.job.take() else { return false };
    job.outcome = if job.stale(app) {
        Outcome::Stale
    } else {
        match (stage, result) {
            (_, Err(error)) => Outcome::Failed(error),
            (Stage::Measure, Ok(rendered)) => {
                let tracks = rendered.tracks.expect("measurement includes both tracks");
                let proposal = tracks.report.candidate.map(|band| {
                    let samples = tracks.audition(band);
                    prepare(app, &job, band).map(|prepared| (prepared, samples))
                });
                job.report = Some(tracks.report);
                match proposal {
                    None => Outcome::Empty,
                    Some(Err(error)) => Outcome::Failed(error),
                    Some(Ok(((proposal, playback, effect), bands))) => {
                        let rate = job.rate;
                        let target = job.input.target;
                        let span = job.input.span;
                        let port = proposal.port;
                        let slot = proposal.slot;
                        app.mix_lens.job = Some(job);
                        queue(
                            app,
                            &playback,
                            rate,
                            audio::Request { span, pair: None, effect: Some((target, slot, port, effect)) },
                            Stage::Preview { before: rendered.master, proposal: Box::new(proposal), bands },
                        );
                        return true;
                    }
                }
            }
            (Stage::Preview { before, proposal, bands }, Ok(rendered)) => {
                match mix_assistant::compare(&before, &rendered.master) {
                    Some(pair) => {
                        let [a, b] = pair.samples;
                        let [source, target] = bands;
                        Outcome::Ready(Box::new(Review { proposal, samples: [a, b, source, target] }))
                    }
                    None => Outcome::Failed("The Master is silent or the comparison could not be matched.".into()),
                }
            }
        }
    };
    app.mix_lens.job = Some(job);
    false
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
        Outcome::Working => json!({"status":"running","progress":app.transport.offline_progress()}),
        Outcome::Empty => json!({"status":"no_proposal"}),
        Outcome::Failed(error) => json!({"status":"failed","message":error}),
        Outcome::Ready(review) => {
            let p = &review.proposal;
            json!({"status":"ready","proposal":{
                "effect":EFFECT_NAME,"frequency_hz":p.band.frequency_hz,
                "width_octaves":p.band.width_octaves,"threshold_db":p.threshold_db,
                "depth_db":3.0,"attack_ms":10.0,"release_ms":120.0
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
    let input = job.input;
    if form(app).is_some_and(|form| form.job == Some(id)) {
        return Ok(());
    }
    if app.modal_open() {
        return Err("Close the open dialog before presenting Mix Lens.".into());
    }
    app.show_form(Body::MixLens(Box::new(Form::new(input, Some(id)))));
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
        app.invalidate();
    }
}

fn listen(app: &mut App, index: usize) -> Result<(), String> {
    let id = form(app).and_then(|form| form.job).ok_or("Analyze the selection first.")?;
    let job = app
        .mix_lens
        .job
        .as_ref()
        .filter(|job| job.id == id && !job.stale(app))
        .ok_or("The project changed. Run Mix Lens again.")?;
    let Outcome::Ready(review) = &job.outcome else { return Err("No Mix Lens preview is ready.".into()) };
    let sample = review.samples.get(index).ok_or("Unknown Mix Lens audition.")?.clone();
    let duration = sample.frames() as f64 / f64::from(sample.rate);
    let project = crate::browser_preview::project("Mix Lens.wav", duration, 0.0, 120.0);
    app.transport.preview_for(project, None, sample);
    app.mix_lens.audition = Some(Instant::now());
    Ok(())
}

fn apply(app: &mut App) -> Result<(), String> {
    let id = form(app).and_then(|form| form.job).ok_or("Analyze the selection first.")?;
    let job = app
        .mix_lens
        .job
        .as_ref()
        .filter(|job| job.id == id && !job.stale(app))
        .ok_or("The project changed. Run Mix Lens again.")?;
    let Outcome::Ready(review) = &job.outcome else { return Err("Preview the proposal first.".into()) };
    let p = &review.proposal;
    let ids = [job.input.source, job.input.target];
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
    let key = crate::plugins::fx_key(job.input.target, p.slot);
    let tracks = routing::route(&saved, ids[0], ids[1], p.slot, p.port, p.effect.clone())?;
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
    app.state.message = Some("Mix Lens applied Spectral Duck.".into());
    discard(app);
    app.answer(Reply::Button(Answer::Ok));
    Ok(())
}

pub(crate) fn command(app: &mut App, hit: Hit) {
    let result = match hit {
        Hit::Analyze => view::analyze(app),
        Hit::Listen(which) => listen(app, usize::from(which)),
        Hit::Stop => {
            stop(app);
            Ok(())
        }
        Hit::Apply => apply(app),
        Hit::Pick(..) | Hit::Page(..) | Hit::Track(..) => {
            view::select(app, hit);
            Ok(())
        }
    };
    if let Err(error) = result {
        if let Some(form) = form(app) {
            form.status = error;
        }
    }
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
}
