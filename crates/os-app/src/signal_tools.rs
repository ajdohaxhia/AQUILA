// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use crate::{
    app::{App, State},
    export, history, pattern_render, playlist as pl,
};
use os_model::{Clip, ClipSource, Project};
use std::path::PathBuf;

pub const AFTER: &str = "visible_processed-waveform";
pub const DELTA: &str = "visible_clip-fx-delta";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Before,
    After,
    Delta,
}
pub struct Preview {
    pub arrangement: usize,
    pub clip: Clip,
    pub wave: pl::Wave,
}
pub struct Pending {
    scratch: tempfile::TempDir,
    source: Project,
    clip: Clip,
    mode: Mode,
    tempo: f64,
    track: u16,
    wet: Option<PathBuf>,
}
fn target(s: &State, i: usize) -> Result<(Clip, u16), String> {
    let c = pl::clips(s).get(i).ok_or("Clip no longer exists.")?;
    let ClipSource::Channel(id) = c.source else {
        return Err("Choose an audio clip.".into());
    };
    let ch = s.project.channel(id).ok_or("Source channel is missing.")?;
    if c.muted || !ch.enabled || !pl::track_on(s, c.track) {
        return Err("Unmute the source clip and track first.".into());
    }
    Ok((c.clone(), ch.mixer_track))
}
pub fn start(app: &mut App, i: usize, mode: Mode) -> Result<(), String> {
    if mode == Mode::Before {
        app.state.playlist.after_wave = None;
        app.invalidate();
        return Ok(());
    }
    if app.export.is_some()
        || app.mix_assistant.busy()
        || app.state.playlist.vocal.pending_output.is_some()
    {
        return Err("Wait for the current render.".into());
    }
    crate::clip_effects::normalize(app)?;
    let (clip, track) = target(&app.state, i)?;
    if mode == Mode::Delta {
        crate::track_render::destination(&app.state, clip.track)?;
    }
    let folder = pattern_render::folder(&app.state);
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let scratch = tempfile::Builder::new()
        .prefix(".ml-signal-")
        .tempdir_in(folder)
        .map_err(|e| e.to_string())?;
    let pending = Pending {
        scratch,
        clip,
        track,
        source: app.state.project.clone(),
        tempo: app.state.tempo,
        mode,
        wet: None,
    };
    render(app, pending)
}
fn render(app: &mut App, pending: Pending) -> Result<(), String> {
    let s = &app.state;
    let clip = &pending.clip;
    let mut p = crate::rack::play_project(s);
    let mut job = pattern_render::job(
        s,
        pending.scratch.path(),
        if pending.wet.is_some() {
            "Dry"
        } else {
            "Processed"
        },
    );
    let capture = if pending.mode == Mode::After {
        pending.track
    } else {
        0
    };
    job.primary_track = Some(export::PrimaryTrack {
        index: capture.into(),
        trim_before: clip.position.into(),
        master_input: false,
        allow_silence: true,
    });
    job.capture_tracks = Some(vec![capture.into()]);
    job.span = Some((0, u64::from(clip.end())));
    job.options.master_fx = pending.mode == Mode::After;
    job.options.insert_fx = true;
    job.options.tail = if pending.mode == Mode::After {
        export::Tail::Cut
    } else {
        export::Tail::Ring
    };
    if pending.mode == Mode::Delta {
        let automations: std::collections::BTreeSet<_> =
            p.automations.iter().map(|a| a.channel).collect();
        let arr = p.arrangement_mut().ok_or("Arrangement unavailable")?;
        arr.clips
            .retain(|c| matches!(c.source,ClipSource::Channel(id) if automations.contains(&id)));
        arr.clips.push(clip.clone());
        arr.clips.sort_by_key(|c| c.position);
        if pending.wet.is_some() {
            if let Some(m) = p
                .mixer
                .iter_mut()
                .find(|m| m.index == pending.track && m.index != 0)
            {
                m.slots_enabled = false;
                m.slots.fill(None);
                m.strip_bypassed = true;
                m.eq = os_model::EQ_DEFAULT;
                m.routes = vec![0];
                m.send_levels.clear();
            }
            p.analog_console = Default::default();
        }
    }
    crate::clip_effects::validate(&p)?;
    app.start_project_export(p, job, true);
    if app.export.is_none() && app.state.playlist.vocal.pending_output.is_none() {
        return Err("Could not start signal render.".into());
    }
    app.signal_job = Some(pending);
    Ok(())
}

pub fn finish(
    app: &mut App,
    mut pending: Pending,
    result: Result<(f64, Vec<PathBuf>), String>,
) -> Result<(), String> {
    let file = result?
        .1
        .into_iter()
        .next()
        .ok_or("Signal render returned no audio.")?;
    if app.state.project != pending.source || app.state.tempo != pending.tempo {
        return Err("Project changed during the render. Run the command again.".into());
    }
    if pending.mode == Mode::After {
        let sample = os_engine::sample::load(&file).map_err(|e| e.to_string())?;
        app.state.playlist.after_wave = Some(Preview {
            arrangement: app.state.project.arrangement_index(),
            clip: pending.clip,
            wave: pl::Wave::from_sample(&sample),
        });
        app.say("Showing processed Mixer output. Choose Show processed waveform again to refresh after edits.".into());
        return Ok(());
    }
    let Some(wet) = pending.wet.take() else {
        pending.wet = Some(file);
        return render(app, pending);
    };
    let wet = os_engine::sample::load(&wet).map_err(|e| e.to_string())?;
    let dry = os_engine::sample::load(&file).map_err(|e| e.to_string())?;
    if wet.rate != dry.rate {
        return Err("Sample rate changed between passes.".into());
    }
    let row = crate::track_render::destination(&app.state, pending.clip.track)?;
    let frames = wet.frames().max(dry.frames());
    let mut delta = Vec::with_capacity(frames * 2);
    for i in 0..frames {
        for (w, d) in [(&wet.left, &dry.left), (&wet.right, &dry.right)] {
            delta.push(w.get(i).copied().unwrap_or(0.) - d.get(i).copied().unwrap_or(0.));
        }
    }
    let s = &mut app.state;
    let folder = pattern_render::folder(s);
    let label = format!("{} - FX delta", pl::source_name(s, pending.clip.source));
    let stem = pattern_render::file_stem(&folder, &label);
    let mut job = pattern_render::job(s, &folder, &stem);
    job.options.dither = false;
    let path = export::write(&job, wet.rate, delta, Vec::new(), frames as u64)?
        .into_iter()
        .next()
        .ok_or("Could not save FX delta.")?;
    let tail = history::Snap::Tail(Box::new(history::Tail::now(s, s.project.channels.len())));
    pl::snapshot_with(s, "Bounce FX delta only", tail);
    pl::insert_track(s, row);
    let id = pattern_render::add_channel(s, &path.to_string_lossy(), s.pattern);
    s.project.channels.last_mut().unwrap().name = Some(label.clone());
    let tempo = s.project.tempo_map(s.tempo);
    let start = pending.clip.position;
    let end = tempo
        .tick(tempo.seconds(f64::from(start)) + frames as f64 / f64::from(wet.rate))
        .ceil() as u32;
    let arr = pl::arr_mut(s);
    arr.tracks[usize::from(row)].name = Some(label);
    let i = arr.clips.len();
    arr.clips.push(Clip::new(
        start,
        end.saturating_sub(start).max(1),
        row,
        ClipSource::Channel(id),
    ));
    s.playlist.sel = vec![i];
    s.playlist.track = row;
    app.say("FX delta added below the source clip.".into());
    Ok(())
}
