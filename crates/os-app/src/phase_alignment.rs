// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Non-destructive Mixer alignment using the same estimator and delay as ML Phase.
use crate::{
    app::{App, State},
    history, mixer, pattern_render,
    playlist::{self, Cmd, Mark, PItem, Popup},
};
use ml_phase::{AnalysisResult, RejectReason};
use os_engine::Sample;
use os_model::{ChannelKind, ClipSource, Project, SlotPlugin};
use std::{
    borrow::Cow,
    collections::BTreeMap,
    path::PathBuf,
    sync::{Arc, mpsc},
};

pub(crate) const VISIBILITY: &str = "visible_mixer-phase-alignment";
const MAX_TRACKS: usize = 16;
const MAX_SECONDS: f64 = 5.0;
const HISTORY: &str = "Align related tracks";
const PLUGIN: &str = "ML Phase";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Open,
    Analyze(u16),
    Toggle(u16),
    Listen(bool),
    Stop,
    Apply,
    Discard,
}

#[derive(Default)]
pub(crate) struct Session {
    pub(crate) capture: Option<Capture>,
    worker: Option<mpsc::Receiver<Result<Ready, String>>>,
    ready: Option<Ready>,
    auditioning: bool,
}

impl Session {
    pub(crate) fn analyzing(&self) -> bool {
        self.worker.is_some()
    }
}

pub(crate) struct Capture {
    _scratch: tempfile::TempDir,
    source: Source,
    reference: u16,
    targets: Vec<u16>,
}

struct Source {
    project: Project,
    tempo: f64,
}

impl Source {
    fn new(s: &State) -> Self {
        Self {
            project: s.project.clone(),
            tempo: s.tempo,
        }
    }

    fn matches(&self, s: &State) -> bool {
        self.tempo == s.tempo && self.project == s.project
    }
}

struct Ready {
    source: Source,
    reference_track: u16,
    reference: Sample,
    targets: Vec<Target>,
}

struct Target {
    track: u16,
    original: Option<Sample>,
    suggestion: Result<AnalysisResult, RejectReason>,
    corrected: Option<Sample>,
    checked: bool,
}

fn scope(s: &State, playhead: u32) -> (u32, u32) {
    let (start, end) = s.project.playlist_loop.unwrap_or((playhead, u32::MAX));
    let map = s.project.tempo_map(s.project.tick_tempo(s.tempo));
    let limit = map.tick(map.seconds(f64::from(start)) + MAX_SECONDS).ceil() as u32;
    (start, end.min(limit))
}

fn recorded_tracks(s: &State, (start, end): (u32, u32)) -> Vec<u16> {
    let mut tracks: Vec<_> = playlist::clips(s)
        .iter()
        .filter_map(|clip| {
            if clip.muted
                || clip.end() <= start
                || clip.position >= end
                || !playlist::track_on(s, clip.track)
            {
                return None;
            }
            let ClipSource::Channel(id) = clip.source else {
                return None;
            };
            let channel = s.project.channel(id)?;
            (channel.kind == ChannelKind::AudioClip
                && channel.enabled
                && channel.sample_path.is_some())
            .then_some(channel.mixer_track)
        })
        .collect();
    tracks.sort_unstable();
    tracks.dedup();
    mixer::selected(s)
        .into_iter()
        .filter(|&track| {
            track != 0
                && tracks.contains(&track)
                && mixer::audible(s, track)
                && mixer::track(s, track).is_some_and(|m| !m.clip_fx)
        })
        .collect()
}

fn playhead(app: &App) -> u32 {
    if app.transport.song() && app.transport.playing() {
        app.transport.tick().floor() as u32
    } else {
        app.state.playlist.pos
    }
}

fn final_slot(s: &State, track: u16) -> Option<u8> {
    let mixer_track = mixer::track(s, track)?;
    if mixer::locked(s, track)
        || !mixer::audible(s, track)
        || (!mixer_track.slots_enabled && mixer_track.slots.iter().any(Option::is_some))
    {
        return None;
    }
    let last = mixer::user_slots(s, track)
        .filter(|&slot| mixer_track.slots[usize::from(slot)].is_some())
        .last();
    mixer::user_slots(s, track).find(|slot| last.is_none_or(|last| *slot > last))
}

fn linked(s: &State, tracks: &[u16]) -> bool {
    tracks.iter().any(|&source| {
        let mut seen = Vec::new();
        let mut next = vec![source];
        while let Some(track) = next.pop() {
            if seen.contains(&track) {
                continue;
            }
            if track != source && tracks.contains(&track) {
                return true;
            }
            seen.push(track);
            if let Some(track) = mixer::track(s, track) {
                next.extend(track.routes.iter().filter(|&&route| route != 0).copied());
            }
        }
        false
    })
}

fn cmd(label: impl Into<Cow<'static, str>>, command: Command) -> PItem {
    PItem::new(label, Cmd::Mixer(mixer::MCmd::PhaseAlignment(command)))
}

pub(crate) fn entry() -> PItem {
    cmd("Align related tracks…", Command::Open)
}

fn reject_text(reason: RejectReason) -> &'static str {
    match reason {
        RejectReason::Silence => "no audible recording",
        RejectReason::TooShort => "capture too short",
        RejectReason::NonFinite => "unusable audio from the effects chain",
        RejectReason::LowConfidence => "low confidence",
    }
}

fn open(app: &mut App) {
    let s = &app.state;
    let session = &app.phase_alignment;
    let mut items = Vec::new();
    if session.capture.is_some() || session.worker.is_some() {
        items.push(PItem::head("Analyzing related recordings…"));
    } else if let Some(ready) = &session.ready {
        items.push(PItem::head(format!(
            "Reference: {} · {} Hz",
            mixer::name(s, ready.reference_track),
            ready.reference.rate
        )));
        for target in &ready.targets {
            let name = mixer::name(s, target.track);
            match target.suggestion {
                Ok(result) => {
                    let polarity = if result.inverted {
                        "reverse polarity"
                    } else {
                        "normal polarity"
                    };
                    let summary = format!(
                        "{name} · {:+.2} samples ({:+.3} ms) · {polarity} · {:.0}%",
                        result.offset_samples,
                        1000. * result.offset_samples / f64::from(ready.reference.rate),
                        100. * result.confidence
                    );
                    if target.corrected.is_some() {
                        items.push(
                            cmd(summary, Command::Toggle(target.track))
                                .mark(Mark::Check(target.checked)),
                        );
                    } else {
                        items.push(PItem::head(summary));
                    }
                }
                Err(reason) => items.push(PItem::head(format!("{name} · {}", reject_text(reason)))),
            }
        }
        items.extend([
            cmd("Listen to original", Command::Listen(false)),
            cmd("Listen to proposed alignment", Command::Listen(true)),
            cmd("Stop listening", Command::Stop),
        ]);
        if ready.targets.iter().any(|t| t.checked) {
            items.push(cmd("Apply checked corrections", Command::Apply));
        }
        items.push(cmd("Discard analysis", Command::Discard));
    } else {
        let tracks = recorded_tracks(s, scope(s, playhead(app)));
        if tracks.len() < 2 {
            items.push(PItem::head(
                "Select two or more Mixer inserts playing audio clips in the same Playlist passage",
            ));
        } else if tracks.len() > MAX_TRACKS {
            items.push(PItem::head(format!(
                "Select up to {MAX_TRACKS} recording inserts"
            )));
        } else {
            items.push(PItem::head("Choose the reference track"));
            items.extend(
                tracks
                    .into_iter()
                    .map(|track| cmd(mixer::name(s, track), Command::Analyze(track))),
            );
        }
    }
    let (x, y) = app.mouse;
    app.state.playlist.popup = Some(Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
        cascade: Vec::new(),
    });
    app.invalidate();
}

pub(crate) fn run(app: &mut App, command: Command) -> Result<(), String> {
    match command {
        Command::Open => open(app),
        Command::Analyze(reference) => start(app, reference)?,
        Command::Toggle(track) => {
            stop(app);
            if let Some(target) = app
                .phase_alignment
                .ready
                .as_mut()
                .and_then(|r| r.targets.iter_mut().find(|t| t.track == track))
                && target.corrected.is_some()
            {
                target.checked = !target.checked;
            }
            open(app);
        }
        Command::Listen(corrected) => {
            listen(app, corrected)?;
            open(app);
        }
        Command::Stop => {
            stop(app);
            open(app);
        }
        Command::Apply => apply(app)?,
        Command::Discard => {
            stop(app);
            app.phase_alignment.ready = None;
            app.invalidate();
        }
    }
    Ok(())
}

fn start(app: &mut App, reference: u16) -> Result<(), String> {
    if app.transport.playing() {
        return Err("Stop song playback before analyzing related recordings.".into());
    }
    if app.export.is_some()
        || app.mix_assistant.busy()
        || app.phase_alignment.worker.is_some()
        || app.state.playlist.vocal.pending_output.is_some()
    {
        return Err("Wait for the current render or analysis to finish.".into());
    }
    if app.state.mixer.all_fx_bypassed {
        return Err("Turn off All FX bypass before analyzing alignment.".into());
    }
    stop(app);
    crate::clip_effects::normalize(app)?;
    let s = &app.state;
    let span = scope(s, playhead(app));
    let mut tracks = recorded_tracks(s, span);
    if !tracks.contains(&reference) || tracks.len() < 2 || tracks.len() > MAX_TRACKS {
        return Err(
            "Select two to sixteen recording inserts with audio in the current Playlist passage."
                .into(),
        );
    }
    tracks.retain(|&t| t == reference || final_slot(s, t).is_some());
    if tracks.len() < 2 {
        return Err("Unlock another recording's insert and give it an enabled effect chain with a free final slot.".into());
    }
    if linked(s, &tracks) {
        return Err("Select recording inserts that do not send to each other. A shared destination bus is fine.".into());
    }
    let mut project = crate::rack::play_project(s);
    project.set_varispeed_cents(0);
    // Analyze the current effects states, including edits made in a hosted plug-in editor.
    crate::project_plugins::store_mixer_slots(&mut project, &app.plugins, &tracks)?;
    let folder = pattern_render::folder(s);
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let scratch = tempfile::Builder::new()
        .prefix(".ml-phase-alignment-")
        .tempdir_in(folder)
        .map_err(|e| e.to_string())?;
    let mut job = pattern_render::job(s, scratch.path(), "Align related tracks");
    job.capture_tracks = Some(tracks.iter().map(|&track| usize::from(track)).collect());
    job.span = Some((span.0.into(), span.1.into()));
    job.options.insert_fx = true;
    job.options.master_fx = true;
    job.options.split = true;
    job.options.tail = crate::export::Tail::Cut;
    let source = Source::new(s);
    app.phase_alignment.ready = None;
    app.start_project_export(project, job, true);
    if app.export.is_none() && app.state.playlist.vocal.pending_output.is_none() {
        return Err("Could not capture the Mixer tracks.".into());
    }
    tracks.retain(|&t| t != reference);
    app.phase_alignment.capture = Some(Capture {
        _scratch: scratch,
        source,
        reference,
        targets: tracks,
    });
    Ok(())
}

pub(crate) fn finish(
    app: &mut App,
    capture: Capture,
    result: Result<(f64, Vec<PathBuf>), String>,
) -> Result<(), String> {
    let files = result?.1;
    let (send, receive) = mpsc::channel();
    std::thread::Builder::new()
        .name("mixer-phase-analysis".into())
        .spawn(move || {
            let _ = send.send(analyze_capture(capture, &files));
        })
        .map_err(|e| e.to_string())?;
    app.phase_alignment.worker = Some(receive);
    app.say("Analyzing related recordings…".into());
    Ok(())
}

pub(crate) fn poll(app: &mut App) {
    let Some(worker) = &app.phase_alignment.worker else {
        return;
    };
    let result = match worker.try_recv() {
        Ok(result) => result,
        Err(mpsc::TryRecvError::Empty) => return,
        Err(mpsc::TryRecvError::Disconnected) => {
            Err("Mixer alignment analysis ended unexpectedly.".into())
        }
    };
    app.phase_alignment.worker = None;
    match result {
        Ok(ready) if ready.source.matches(&app.state) => {
            app.phase_alignment.ready = Some(ready);
            app.say("Alignment analysis is ready in Mixer Options > Align related tracks.".into());
        }
        Ok(_) => {
            app.say("The project changed during alignment analysis. Run the analysis again.".into())
        }
        Err(error) => app.say(error),
    }
    app.invalidate();
}

fn analyze_capture(capture: Capture, files: &[PathBuf]) -> Result<Ready, String> {
    let mut stems = BTreeMap::new();
    for path in files.iter().skip(1) {
        let Some(track) = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.split_once(' '))
            .and_then(|(n, _)| n.parse::<u16>().ok())
        else {
            continue;
        };
        stems.insert(
            track,
            os_engine::sample::load(path).map_err(|e| e.to_string())?,
        );
    }
    let reference = stems
        .remove(&capture.reference)
        .ok_or("The reference track was silent in this passage.")?;
    let mono = analysis_signal(&reference);
    let targets = capture
        .targets
        .into_iter()
        .map(|track| analyze_target(track, stems.remove(&track), &mono, reference.rate))
        .collect();
    Ok(Ready {
        source: capture.source,
        reference_track: capture.reference,
        reference,
        targets,
    })
}

fn analysis_signal(sample: &Sample) -> Vec<f32> {
    let mut peak = [0.0f64; 3];
    let mut mid = Vec::with_capacity(sample.frames());
    for (&left, &right) in sample.left.iter().zip(&sample.right) {
        let average = left * 0.5 + right * 0.5;
        for (total, value) in peak.iter_mut().zip([left, right, average]) {
            *total += f64::from(value).powi(2);
        }
        mid.push(average);
    }
    if peak[2] < peak[0].max(peak[1]) * 0.2 {
        return if peak[0] >= peak[1] {
            sample.left.clone()
        } else {
            sample.right.clone()
        };
    }
    mid
}

fn offset_us(result: AnalysisResult, rate: u32) -> i32 {
    (result.offset_samples * 1e6 / f64::from(rate))
        .round()
        .clamp(-50000., 50000.) as i32
}

fn analyze_target(track: u16, original: Option<Sample>, reference: &[f32], rate: u32) -> Target {
    let mut corrected = None;
    let suggestion = original
        .as_ref()
        .ok_or(RejectReason::Silence)
        .and_then(|sample| {
            if sample.rate != rate {
                return Err(RejectReason::NonFinite);
            }
            let signal = analysis_signal(sample);
            let result =
                ml_phase::analyze_detailed(&signal, reference, (rate as usize).div_ceil(20))
                    .outcome?;
            let offset = offset_us(result, rate);
            if offset != 0 || result.inverted {
                let mut sample = sample.clone();
                ml_phase::audition(
                    rate,
                    &mut sample.left,
                    &mut sample.right,
                    offset,
                    result.inverted,
                );
                corrected = Some(sample);
            }
            Ok(result)
        });
    Target {
        track,
        original,
        suggestion,
        checked: corrected.is_some(),
        corrected,
    }
}

fn stop(app: &mut App) {
    if std::mem::take(&mut app.phase_alignment.auditioning) {
        app.transport.stop_preview();
    }
}

fn listen(app: &mut App, corrected: bool) -> Result<(), String> {
    if app.transport.playing() {
        return Err("Stop song playback before listening to the alignment preview.".into());
    }
    let ready = app
        .phase_alignment
        .ready
        .as_ref()
        .ok_or("Analyze the recordings first.")?;
    if !ready.source.matches(&app.state) {
        return Err("The project changed. Discard these suggestions and analyze again.".into());
    }
    let sample = Arc::new(preview_mix(ready, corrected));
    let duration = sample.frames() as f64 / f64::from(sample.rate);
    let project = crate::browser_preview::project("mixer-phase-preview.wav", duration, 0.0, 120.0);
    app.state.playlist.picker_ui.stop_previews();
    app.transport.preview_for(project, None, sample);
    app.phase_alignment.auditioning = true;
    Ok(())
}

fn preview_mix(ready: &Ready, corrected: bool) -> Sample {
    let mut result = ready.reference.clone();
    let peak = |sample: &Sample| {
        sample
            .left
            .iter()
            .chain(&sample.right)
            .filter(|v| v.is_finite())
            .fold(0.0f32, |peak, value| peak.max(value.abs()))
    };
    let mut headroom = peak(&result);
    for target in &ready.targets {
        let Some(original) = &target.original else {
            continue;
        };
        let proposed = target
            .corrected
            .as_ref()
            .filter(|_| target.checked)
            .unwrap_or(original);
        headroom += peak(original).max(peak(proposed));
        let source = if corrected { proposed } else { original };
        for (v, s) in result
            .left
            .iter_mut()
            .zip(&source.left)
            .chain(result.right.iter_mut().zip(&source.right))
        {
            if s.is_finite() {
                *v += s;
            }
        }
    }
    let gain = 0.9 / headroom.max(0.9);
    for value in result.left.iter_mut().chain(&mut result.right) {
        *value = if value.is_finite() {
            *value * gain
        } else {
            0.0
        };
    }
    result
}

fn plugin_state(result: AnalysisResult, rate: u32) -> Vec<u8> {
    use lemon_small_fx::params::{default_state, plugin_state_from_fl, to_fl};
    let spec = &ml_phase::SPEC;
    let values = [offset_us(result, rate), i32::from(result.inverted)];
    let state = to_fl(spec, &values, &default_state(spec));
    plugin_state_from_fl(spec, &state)
}

fn apply(app: &mut App) -> Result<(), String> {
    let ready = app
        .phase_alignment
        .ready
        .as_ref()
        .ok_or("Analyze the recordings first.")?;
    if !ready.source.matches(&app.state) {
        return Err("The project changed. Discard these suggestions and analyze again.".into());
    }
    if app.state.mixer.all_fx_bypassed {
        return Err("Turn off All FX bypass before applying corrections.".into());
    }
    let index = app
        .plugins
        .effect_index(PLUGIN)
        .ok_or("The stock ML Phase insert is unavailable.")?;
    let desc = app.plugins.effects[index].desc.clone();
    let mut changes = Vec::new();
    for target in ready.targets.iter().filter(|t| t.checked) {
        let slot = final_slot(&app.state, target.track)
            .ok_or("A selected track no longer has a free enabled final effect slot.")?;
        let result = target.suggestion.map_err(reject_text)?;
        let snapshot = mixer::channel_copy(&app.state, target.track)
            .ok_or("A selected track is unavailable.")?;
        let state = plugin_state(result, ready.reference.rate);
        let hosted = app.state.session.plugins.prepare_effect(index, Some(&state), true)?;
        let saved =
            os_flp::wrapper::encode(None, &crate::project_plugins::plugin_ref(&desc, state));
        changes.push((
            target.track,
            slot,
            saved,
            hosted,
            history::Snap::MixerChannel(Box::new(snapshot)),
        ));
    }
    if changes.is_empty() {
        return Err("Check at least one correction to apply.".into());
    }
    let count = changes.len();
    let (edits, snapshots): (Vec<_>, Vec<_>) = changes
        .into_iter()
        .map(|(track, slot, state, host, snap)| ((track, slot, state, host), snap))
        .unzip();
    stop(app);
    history::record(&mut app.state, HISTORY, history::Snap::Several(snapshots));
    for (track_id, slot, state, hosted) in edits {
        let key = crate::plugins::fx_key(track_id, slot);
        app.plugins.hosted.insert(key, hosted);
        let track = mixer::track_mut(&mut app.state, track_id)
            .expect("tracks were validated before committing");
        let slot = usize::from(slot);
        track.slots[slot] = Some(SlotPlugin { id: os_model::Id::NONE,
            name: os_flp::wrapper::WRAPPER.into(),
            state,
            midi: Default::default(),
        });
        track.slots_enabled = true;
        track.slot_on[slot] = true;
        track.slot_mix[slot] = 1.0;
    }
    app.phase_alignment.ready = None;
    app.transport.set_effects(app.plugins.effects());
    app.state.piano.dirty = true;
    app.sync_live();
    app.say(format!(
        "Aligned {count} Mixer tracks. Undo reverts all corrections together."
    ));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(seed: u32) -> Vec<f32> {
        let mut seed = seed;
        (0..16000)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed as i32 as f32 / i32::MAX as f32) * 0.25
            })
            .collect()
    }

    #[test]
    fn mixer_alignment_capture_review_apply_and_project_roundtrip() {
        let mut app = App::new(None);
        app.load_plugins();
        let dir = tempfile::tempdir().unwrap();
        *app.state.project = crate::app::empty_project();
        app.state.project.data_folder = Some(os_model::DataFolder {
            choice: os_model::DataFolder::SPECIFIED,
            folder: dir.path().to_string_lossy().into_owned(),
        });
        let impulse_train = noise(17);
        let unrelated = noise(71);
        for (track, lead_in, sign, signal) in [
            (1, 200, 1., &impulse_train),
            (2, 170, -1., &impulse_train),
            (3, 224, 1., &impulse_train),
            (4, 200, 1., &unrelated),
        ] {
            let path = dir.path().join(format!("track-{track}.wav"));
            let audio = std::iter::repeat_n(0., lead_in * 2)
                .chain(signal.iter().flat_map(|&v| [sign * v; 2]))
                .collect();
            crate::export::write(
                &crate::export::Job::wav(&path),
                44100,
                audio,
                Vec::new(),
                (lead_in + signal.len()) as u64,
            )
            .unwrap();
            let mut channel =
                crate::browser_preview::project(&path.to_string_lossy(), 1., 0., 120.)
                    .channels
                    .remove(0);
            channel.index = track - 1;
            channel.mixer_track = track;
            app.state.project.channels.push(channel);
            playlist::arr_mut(&mut app.state)
                .clips
                .push(os_model::Clip::new(
                    0,
                    192,
                    track - 1,
                    ClipSource::Channel(track - 1),
                ));
        }
        app.state.selected_mixer = 1;
        app.state.mixer.sel = vec![2, 3, 4];
        let command =
            |app: &mut App, command| mixer::run(app, mixer::MCmd::PhaseAlignment(command));
        assert_eq!(command(&mut app, Command::Open), None);
        assert!(app.state.playlist.popup.is_some());
        assert_eq!(command(&mut app, Command::Analyze(1)), None);
        let start = std::time::Instant::now();
        while app.phase_alignment.ready.is_none()
            && (app.export.is_some() || app.phase_alignment.analyzing())
            && start.elapsed() < std::time::Duration::from_secs(8)
        {
            app.export_tick();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let ready = app
            .phase_alignment
            .ready
            .as_ref()
            .unwrap_or_else(|| panic!("{:?}", app.state.message));
        let rate = ready.reference.rate;
        assert_eq!(ready.reference_track, 1);
        assert_eq!(ready.targets.len(), 3);
        let lead = ready.targets[0].suggestion.unwrap();
        let lag = ready.targets[1].suggestion.unwrap();
        assert!(
            (lead.offset_samples * 44100. / f64::from(rate) - 30.).abs() < 1.0 && lead.inverted,
            "{lead:?}"
        );
        assert!(
            (lag.offset_samples * 44100. / f64::from(rate) + 24.).abs() < 1.0 && !lag.inverted,
            "{lag:?}"
        );
        assert_eq!(
            ready.targets[2].suggestion,
            Err(RejectReason::LowConfidence)
        );
        assert_ne!(preview_mix(ready, true), preview_mix(ready, false));

        let before = app.state.project.clone();
        assert_eq!(command(&mut app, Command::Toggle(3)), None);
        assert_eq!(app.state.project, before);
        assert_eq!(command(&mut app, Command::Apply), None);
        let assert_hosted = |app: &App| {
            let key = crate::plugins::fx_key(2, 0);
            let plugin = app.plugins.hosted[&key].plugin.lock().unwrap();
            let param = |name| {
                let info = (0..plugin.param_count())
                    .filter_map(|i| plugin.param_info(i))
                    .find(|p| p.name == name)
                    .unwrap();
                plugin.param_value(info.id).unwrap()
            };
            let expected = 0.5 + f64::from(offset_us(lead, rate)) / 100_000.0;
            let timing = param("Timing offset");
            assert!(
                (timing - expected).abs() < 1e-5,
                "hosted timing {timing} != {expected}"
            );
            assert_eq!(param("Polarity"), 1.0);
        };
        assert_hosted(&app);
        let saved = app.state.project.clone();
        let state = |project: &Project| {
            let slot = project.mixer[2].slots[0].as_ref().unwrap();
            let plugin = os_flp::wrapper::decode(&slot.state).unwrap();
            assert_eq!(plugin.name, PLUGIN);
            lemon_small_fx::params::fl_from_plugin_state(&ml_phase::SPEC, &plugin.state).unwrap()
        };
        for track in [1, 3, 4] {
            assert_eq!(before.mixer[track], saved.mixer[track]);
        }
        let bytes = os_flp::project::create(&saved).unwrap().to_bytes().unwrap();
        let file = os_flp::FlpFile::parse(&bytes).unwrap();
        let loaded = os_flp::project::load(&file).unwrap();
        use lemon_small_fx::params::setting;
        let reopened = state(&loaded);
        assert_eq!(
            setting(&ml_phase::SPEC, &reopened, 0),
            offset_us(lead, rate)
        );
        assert_eq!(setting(&ml_phase::SPEC, &reopened, 1), 1);
        let mut opened = App::new(None);
        opened.load_plugins();
        *opened.state.project = loaded;
        opened.sync_wrapped();
        assert_hosted(&opened);
        assert_eq!(history::undo(&mut app.state).as_deref(), Some(HISTORY));
        assert_eq!(app.state.project, before);
        assert_eq!(history::redo(&mut app.state).as_deref(), Some(HISTORY));
        assert_eq!(app.state.project, saved);
    }
}
