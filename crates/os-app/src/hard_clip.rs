// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use crate::{
    app::App,
    history, mixer, pattern_render,
    playlist::{Cmd, Mark, PItem},
};
use os_engine::effects::clipper;
use std::path::PathBuf;
pub const VISIBILITY: &str = "visible_mixer-hard-clip";
const OPTIONS: [(&str, &str, bool); 4] = [
    ("Include group buses", "clip_everything_groups", false),
    ("Include FX returns", "clip_everything_returns", false),
    ("Include Master", "clip_everything_master", false),
    ("Auto threshold", "clip_everything_auto", true),
];
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Toggle(usize),
    Apply,
}
pub(crate) fn menu() -> Vec<PItem> {
    let mut items = vec![PItem::new(
        "Apply hard clippers",
        Cmd::Mixer(mixer::MCmd::HardClip(Command::Apply)),
    )];
    items.extend(OPTIONS.iter().enumerate().map(|(i, &(label, key, d))| {
        PItem::new(label, Cmd::Mixer(mixer::MCmd::HardClip(Command::Toggle(i))))
            .mark(Mark::Check(crate::settings_file::flag(key, d)))
    }));
    items
}
pub struct Pending {
    _scratch: tempfile::TempDir,
    source: os_model::Project,
    tracks: Vec<u16>,
    auto: bool,
}
pub fn run(app: &mut App, c: Command) -> Result<(), String> {
    if let Command::Toggle(i) = c {
        if let Some(&(_, key, d)) = OPTIONS.get(i) {
            crate::settings_file::set_flag(key, !crate::settings_file::flag(key, d));
        }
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
    let s = &app.state;
    let p = crate::rack::play_project(s);
    let [groups, returns, master, auto] =
        OPTIONS.map(|(_, key, d)| crate::settings_file::flag(key, d));
    let mut tracks = crate::mix_assistant::clipper_sources(s, &p, groups, returns);
    if master {
        tracks.push(0);
    }
    tracks.retain(|&t| {
        !mixer::locked(s, t)
            && mixer::track(s, t).is_some_and(|m| {
                m.slots.iter().any(Option::is_none)
                    && (m.slots_enabled || m.slots.iter().all(Option::is_none))
                    && !m.slots.iter().flatten().any(|fx| {
                        fx.name.eq_ignore_ascii_case("Fruity Limiter")
                            && clipper::settings(&fx.state).is_some_and(|(active, _)| active)
                    })
            })
    });
    if tracks.is_empty() {
        return Err("No eligible routed tracks. Locked tracks, bypassed chains, full racks and existing hard clippers are skipped.".into());
    }
    let folder = pattern_render::folder(s);
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let scratch = tempfile::Builder::new()
        .prefix(".ml-clip-analysis-")
        .tempdir_in(&folder)
        .map_err(|e| e.to_string())?;
    let mut job = pattern_render::job(s, scratch.path(), "Analysis");
    job.capture_tracks = Some(tracks.iter().map(|&t| t as usize).collect());
    job.options.insert_fx = true;
    job.options.master_fx = true;
    job.options.split = true;
    job.options.split_master = master;
    job.options.tail = crate::export::Tail::Cut;
    let source = s.project.clone();
    app.start_project_export(p, job, s.song_mode);
    if app.export.is_none() && app.state.playlist.vocal.pending_output.is_none() {
        return Err("Could not start Mixer analysis.".into());
    }
    app.hard_clip_job = Some(Pending {
        _scratch: scratch,
        source,
        tracks,
        auto,
    });
    Ok(())
}

// Choose a ceiling at or above the loudest 0.2% of active sample frames.
// Limit the cut on the single highest peak to 1.5 dB.
fn threshold(sample: &os_engine::Sample, fader: f64) -> Option<i32> {
    let gain = os_engine::laws::fader_gain(fader) as f32;
    if gain <= 0.00001 {
        return None;
    }
    let mut histogram = [0usize; 1025];
    let mut count = 0usize;
    let mut peak = 0f32;
    for (&l, &r) in sample.left.iter().zip(&sample.right) {
        let v = l.abs().max(r.abs()) / gain;
        if !v.is_finite() || v < 0.0001 {
            continue;
        }
        peak = peak.max(v);
        count += 1;
        histogram[((20. * v.log10() + 80.) * 10.).round().clamp(0., 1024.) as usize] += 1;
    }
    if count == 0 {
        return None;
    }
    let mut tail = 0;
    let mut bin = 0;
    for i in (0..histogram.len()).rev() {
        tail += histogram[i];
        if tail >= count.div_ceil(500) {
            bin = i as i32;
            break;
        }
    }
    Some(
        (bin - 800)
            .max((200. * peak.log10()).round() as i32 - 15)
            .clamp(-480, 0),
    )
}
pub fn finish(
    app: &mut App,
    pending: Pending,
    result: Result<(f64, Vec<PathBuf>), String>,
) -> Result<(), String> {
    let files = result?.1;
    if app.state.project != pending.source {
        return Err("The mix changed during analysis. Run Clip everything again.".into());
    }
    let mut edits = Vec::new();
    for file in files.iter().skip(1) {
        let Some(t) = file
            .file_name()
            .and_then(|v| v.to_str())
            .and_then(|v| v.split_once(' '))
            .and_then(|(v, _)| v.parse::<u16>().ok())
        else {
            continue;
        };
        if !pending.tracks.contains(&t) || mixer::locked(&app.state, t) {
            continue;
        }
        let sample = os_engine::sample::load(file).map_err(|e| e.to_string())?;
        let m = mixer::track(&app.state, t).ok_or("Mixer track was removed")?;
        let Some(value) = threshold(&sample, m.volume.unwrap_or(0.8)) else {
            continue;
        };
        let start = m
            .slots
            .iter()
            .rposition(Option::is_some)
            .map_or(0, |i| i + 1);
        if start < m.slots.len() {
            edits.push((t, start, if pending.auto { value } else { -10 }));
        }
    }
    if edits.is_empty() {
        return Err("No signal found on eligible tracks with a free final slot.".into());
    }
    let snapshots = edits
        .iter()
        .filter_map(|(t, _, _)| mixer::channel_copy(&app.state, *t))
        .map(|m| history::Snap::MixerChannel(Box::new(m)))
        .collect();
    history::record(
        &mut app.state,
        "Clip everything",
        history::Snap::Several(snapshots),
    );
    for &(track, slot, value) in &edits {
        let m = app
            .state
            .project
            .mixer
            .iter_mut()
            .find(|m| m.index == track)
            .unwrap();
        let mut state = lemon_limiter::params::default_state();
        let mut values = clipper::DEFAULT;
        values[1] = value;
        values[2] = 0;
        clipper::store(&mut state, true, values);
        m.slots[slot] = Some(os_model::SlotPlugin { id: os_model::Id::NONE,
            midi: Default::default(),
            name: "Fruity Limiter".into(),
            state,
        });
        m.slots_enabled = true;
        m.slot_on[slot] = true;
        m.slot_mix[slot] = 1.;
    }
    app.state.piano.dirty = true;
    app.sync_effects();
    app.sync_live();
    app.say(format!(
        "Added hard clippers to {} Mixer tracks.",
        edits.len()
    ));
    Ok(())
}
