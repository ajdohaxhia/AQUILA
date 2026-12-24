// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Non-destructive audio punch-in. Only finished takes edit the Playlist.
use crate::{
    app::State,
    history::{Snap, Tail},
    mixer_recording::Destination,
    playlist as pl,
};
use os_model::{ChannelKind, Clip, ClipSource, PlaylistTrack, PlaylistTrackMode, Project};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

pub(crate) struct Take {
    pub destination: Destination,
    pub path: PathBuf,
    pub frames: u64,
}

fn writable(s: &State, row: u16, mixer: u16) -> bool {
    crate::playlist_tracks::writable(s, row)
        && !crate::mixer::locked(s, mixer)
        && crate::comping::parent(s, row).is_none()
        && pl::track_info(s, row).is_none_or(|t| {
            t.enabled
                && t.mode != PlaylistTrackMode::Instrument
                && t.attached_mixer.or(t.comp).is_none_or(|n| n == mixer)
        })
        && !s.project.instrument_lanes.iter().any(|lane| {
            lane.2 == row && s.project.arrangement().is_some_and(|a| a.number == lane.1)
        })
}

fn audio(s: &State, c: &Clip) -> Option<u16> {
    let ClipSource::Channel(ch) = c.source else {
        return None;
    };
    s.project
        .channel(ch)
        .filter(|channel| channel.kind == ChannelKind::AudioClip)
        .map(|_| ch)
}

/// Resolve once, before capture. The live waveform and the final edit use the same lane.
/// Prefer an explicitly armed lane. Never guess between overlapping layers on one insert.
pub(crate) fn target(s: &State, mixer: u16, start: u32, taken: &[u16]) -> Result<u16, String> {
    let selected = s.playlist.track;
    let available = |row| !taken.contains(&row) && writable(s, row, mixer);
    let linked =
        |row| pl::track_info(s, row).and_then(|t| t.attached_mixer.or(t.comp)) == Some(mixer);
    let routes: HashMap<_, _> = s
        .project
        .channels
        .iter()
        .filter(|channel| channel.kind == ChannelKind::AudioClip)
        .map(|channel| (channel.index, channel.mixer_track))
        .collect();
    let mut candidates = HashMap::<u16, bool>::new();
    let mut other_routes = HashSet::new();
    let mut occupied = HashSet::new();
    for c in pl::clips(s) {
        occupied.insert(c.track);
        let ClipSource::Channel(ch) = c.source else {
            continue;
        };
        let Some(&route) = routes.get(&ch) else {
            continue;
        };
        if route == mixer {
            let at_cursor = c.position <= start && start < c.end();
            *candidates.entry(c.track).or_default() |= at_cursor;
        } else {
            other_routes.insert(c.track);
        }
    }
    if linked(selected) || candidates.contains_key(&selected) {
        if other_routes.contains(&selected) {
            return Err(
                "Choose a Playlist track with a single audio output for Replace recording".into(),
            );
        }
        return available(selected)
            .then_some(selected)
            .ok_or_else(|| "Select an enabled, unlocked audio track for Replace recording".into());
    }
    candidates.retain(|&row, _| available(row) && !other_routes.contains(&row));
    if candidates.values().any(|&hit| hit) {
        candidates.retain(|_, hit| *hit);
    }
    if candidates.keys().any(|&row| linked(row)) {
        candidates.retain(|&row, _| linked(row));
    }
    if candidates.len() > 1 {
        return Err(format!(
            "Select the Playlist track to replace for {}",
            crate::mixer::name(s, mixer)
        ));
    }
    if let Some(row) = candidates.into_keys().next() {
        return Ok(row);
    }
    if let Some(row) =
        crate::attached_mixer::lane(s, mixer).filter(|&r| available(r) && !occupied.contains(&r))
    {
        return Ok(row);
    }
    (0..pl::TRACKS)
        .find(|row| {
            !occupied.contains(row)
                && available(*row)
                && !s.playlist.automation_views.contains_key(row)
                && !s
                    .playlist
                    .automation_owners
                    .values()
                    .any(|owner| owner == row)
                && !pl::is_group_track(s, *row)
                && pl::track_info(s, *row).is_none_or(|t| *t == PlaylistTrack::new(t.number))
        })
        .ok_or_else(|| "No writable Playlist track for Replace recording".into())
}

/// Quiet the old material only in the transport copy, keeping the lead-in audible.
pub(crate) fn monitor(s: &State, project: &mut Project, lanes: &[(u16, u32)]) {
    let Some(arr) = project.arrangement_mut() else {
        return;
    };
    for c in &mut arr.clips {
        let Some(&(_, start)) = lanes.iter().find(|&&(row, _)| row == c.track) else {
            continue;
        };
        if c.end() <= start || audio(s, c).is_none() {
            continue;
        }
        if c.position >= start {
            c.muted = true;
        } else {
            *c = trim(s, c, c.position, start);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Span {
    start: u32,
    end: u32,
    offset: u32,
}

/// Only the last revolution can be audible. Even thousands of loop passes reduce
/// to at most two windows of the one recorded WAV, including a partial final pass.
fn spans(start: u32, len: u32, looping: Option<(u32, u32)>) -> Result<Vec<Span>, String> {
    if let Some((a, b)) = looping.filter(|&(a, b)| a <= start && start < b && len > b - start) {
        let width = b - a;
        let skip = len.saturating_sub(width);
        let from = a + ((u64::from(start - a) + u64::from(skip)) % u64::from(width)) as u32;
        let first = b - from;
        let rest = len - skip - first;
        let mut result = Vec::with_capacity(2);
        if rest > 0 {
            result.push(Span {
                start: a,
                end: a + rest,
                offset: skip + first,
            });
        }
        result.push(Span {
            start: from,
            end: b,
            offset: skip,
        });
        Ok(result)
    } else {
        Ok(vec![Span {
            start,
            end: start
                .checked_add(len)
                .ok_or("Recording exceeds the Playlist length")?,
            offset: 0,
        }])
    }
}

fn edge(s: &State, ticks: u32) -> (f32, f32) {
    let ms = 60000.0 / (s.tempo.max(1.) * f64::from(s.project.ppq.max(1)));
    ((ms * f64::from(ticks) * 0.5).min(3.) as f32, 0.)
}

/// Use the same source-time conversion as Playlist Slice, including slip and stretch.
/// Only the cut edge gets a short fade. Outer fades, gain and other clip properties survive.
fn trim(s: &State, c: &Clip, a: u32, b: u32) -> Clip {
    let mut part = c.clone();
    let (left, right) = pl::window(s, c);
    let at = |tick| left + pl::to_src(s, c.source, f64::from(tick - c.position));
    part.position = a;
    part.length = b - a;
    part.window = Some((
        if a == c.position { left } else { at(a) },
        if b == c.end() { right } else { at(b) },
    ));
    if a != c.position {
        part.set_fade_in(Some(edge(s, part.length)));
    }
    if b != c.end() {
        part.set_fade_out(Some(edge(s, part.length)));
    }
    part
}

pub(crate) fn place(
    s: &mut State,
    takes: Vec<Take>,
    rate: u32,
    start: u32,
    looping: Option<(u32, u32)>,
) -> Result<(), String> {
    let mut by_row = HashMap::new();
    for take in &takes {
        let d = &take.destination;
        if !writable(s, d.row, d.mixer) || by_row.contains_key(&d.row) {
            return Err("The recording destination changed or is no longer writable".into());
        }
        let path = take.path.to_string_lossy();
        s.playlist
            .wave(&path)
            .ok_or("Could not read the recorded WAV")?;
        let length =
            pl::audio_drop_length_for_window(s, take.frames as f64 / f64::from(rate), None);
        by_row.insert(d.row, spans(start, length, looping)?);
    }
    let mut keep = Vec::with_capacity(pl::clips(s).len() + takes.len() * 2);
    let mut edited = Vec::new();
    let mut copies = Vec::new();
    for c in pl::clips(s) {
        let Some(windows) = by_row
            .get(&c.track)
            .filter(|v| v.iter().any(|w| w.start < c.end() && c.position < w.end))
        else {
            keep.push(c.clone());
            continue;
        };
        let Some(ch) = audio(s, c) else {
            keep.push(c.clone());
            continue;
        };
        if !takes.iter().any(|take| {
            take.destination.row == c.track
                && s.project
                    .channel(ch)
                    .is_some_and(|channel| channel.mixer_track == take.destination.mixer)
        }) {
            return Err("The recording track's routing changed".into());
        }
        let mut pos = c.position;
        let mut push = |a, b, first: bool| {
            let mut part = trim(s, c, a, b);
            if !first {
                part.set_id(0);
                copies.push(c.source);
            }
            if s.project.audio_edits.iter().any(|d| d.channel == ch) {
                edited.push(keep.len());
            }
            keep.push(part);
        };
        let mut first = true;
        for w in windows {
            if w.start >= c.end() {
                break;
            }
            if w.end <= pos {
                continue;
            }
            if pos < w.start {
                push(pos, w.start, first);
                first = false;
            }
            pos = w.end;
        }
        if pos < c.end() {
            push(pos, c.end(), first);
        }
    }
    crate::clip_effects::check_placements(s, copies)?;
    let next = s
        .project
        .channels
        .iter()
        .map(|c| usize::from(c.index) + 1)
        .max()
        .unwrap_or(0);
    if next + takes.len() + edited.len() > usize::from(u16::MAX) + 1 {
        return Err("No free channels for the recording".into());
    }

    // All fallible work precedes the single history entry shared by simultaneous inputs.
    let tail = Snap::Tail(Box::new(Tail::now(s, s.project.channels.len())));
    pl::snapshot_with(s, crate::one_click::RECORDED, tail);
    pl::arr_mut(s).clips = keep;
    for i in edited {
        crate::audio_edits::isolate(s, i);
        crate::audio_edits::restrict(s, i);
    }
    s.playlist.sel.clear();
    for take in takes {
        let d = take.destination;
        let row = d.row;
        let id = s
            .project
            .channels
            .iter()
            .map(|c| c.index)
            .max()
            .map_or(0, |n| n + 1);
        pl::push_audio_source(
            s,
            &take.path.to_string_lossy(),
            id,
            format!("{} - take", d.name),
            d.mixer,
        );
        s.project.channels.last_mut().unwrap().color = d.color;
        if d.attached || crate::attached_mixer::active(s) {
            crate::attached_mixer::bind(s, row, d.mixer);
        }
        pl::reveal_track(s, row);
        let arr = pl::arr_mut(s);
        while arr.tracks.len() <= usize::from(row) {
            arr.tracks
                .push(PlaylistTrack::new(arr.tracks.len() as u32 + 1));
        }
        let lane = &mut arr.tracks[usize::from(row)];
        if lane.name.is_none() {
            lane.name = Some(d.name);
        }
        if lane.color.is_none() {
            lane.color = d.color;
        }
        let src = ClipSource::Channel(id);
        for span in &by_row[&row] {
            let mut c = Clip::new(span.start, span.end - span.start, row, src);
            c.set_gain(1.);
            c.window = Some((
                pl::to_src(s, src, f64::from(span.offset)),
                pl::to_src(s, src, f64::from(span.offset + c.length)),
            ));
            c.set_fade_in(Some(edge(s, c.length)));
            c.set_fade_out(Some(edge(s, c.length)));
            s.playlist.sel.push(pl::clips(s).len());
            pl::arr_mut(s).clips.push(c);
        }
        s.playlist.source = Some(src);
    }
    s.playlist.picker = pl::PickKind::Audio;
    s.playlist.brush = None;
    s.playlist.brush_whole = false;
    crate::rack::autosize(s);
    crate::attached_mixer::clear(s);
    s.piano.dirty = true;
    Ok(())
}

/// Exercise the recording menu and finished-take placement in an isolated packaged-app profile.
#[cfg(plugin_windows)]
pub(crate) fn verify_packaged() {
    use crate::{
        app::App,
        record::{AudioMode, RecCmd},
    };
    use std::fs::{File, remove_file};

    // Both the installer checks and the Linux guest set an isolated profile.
    let Some(profile) = std::env::var_os("OPENSTUDIO_USER_DIR") else {
        return;
    };
    let folder = PathBuf::from(profile);
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = App::new(None);
    *app.state.project = crate::app::default_project();
    app.state.project.tempo = Some(120.);
    app.state.tempo = 120.;
    let previous = AudioMode::current();
    app.record_menu(10., 10.);
    let menu = app.state.playlist.popup.take().unwrap();
    let audio = menu
        .items
        .iter()
        .find(|item| item.label == "Audio recording")
        .unwrap();
    let modes = audio
        .children
        .iter()
        .find(|item| item.label == "Recording mode")
        .unwrap();
    let mode = modes
        .children
        .iter()
        .find(|item| item.label == AudioMode::REPLACE_LABEL)
        .unwrap();
    pl::run(&mut app, mode.cmd.clone());
    assert_eq!(AudioMode::current(), AudioMode::ReplaceRecording);
    app.rec_cmd(RecCmd::AudioMode(previous));

    let row = target(&app.state, 1, 0, &[]).unwrap();
    let make_take = |file: &str, frames: usize, level| {
        let path = folder.join(format!("packaged-{}-{file}.wav", std::process::id()));
        os_engine::wav::write_f32_stereo(
            &mut File::create_new(&path).unwrap(),
            48_000,
            &vec![level; frames * 2],
        )
        .unwrap();
        Take {
            destination: Destination {
                row,
                mixer: 1,
                name: "Synthetic input".into(),
                start: 0,
                length: 1,
                attached: false,
                color: None,
            },
            path,
            frames: frames as u64,
        }
    };
    let first = make_take("original", 48_000, 0.125);
    let punch = make_take("replace", 24_000, 0.375);
    let files = [first.path.clone(), punch.path.clone()];
    place(&mut app.state, vec![first], 48_000, 0, None).unwrap();
    let original = pl::clips(&app.state).to_vec();
    let start = original[0].length / 4;
    assert_eq!(target(&app.state, 1, start, &[]).unwrap(), row);
    place(&mut app.state, vec![punch], 48_000, start, None).unwrap();
    let clips = pl::clips(&app.state);
    assert_eq!(clips.len(), 3);
    assert_eq!(clips[0].end(), clips[2].position);
    assert_eq!(clips[1].position, clips[2].end());
    let mut library = os_engine::sample::SampleLibrary::default();
    let audio = os_engine::Engine::new(
        &app.state.project,
        &mut library,
        48_000,
        os_engine::PlayMode::Song,
    )
    .render_all(256);
    let sample = |frame: usize| audio[2 * frame];
    assert!(sample(6000).abs() > 0.01);
    assert!((sample(24_000) / sample(6000) - 3.).abs() < 0.01);
    assert!((sample(42_000) - sample(6000)).abs() < 0.001);
    crate::history::undo(&mut app.state).unwrap();
    assert_eq!(pl::clips(&app.state), original);
    for file in files {
        remove_file(file).unwrap();
    }
    println!("Replace recording menu, punch playback and undo verified");
}

#[test]
fn replace_recording_loop_windows_match_latest_tick() {
    for start in 10..17 {
        for len in (1..=35).chain([7001]) {
            let mut expected = [None; 7];
            let mut actual = [None; 7];
            for t in 0..len {
                expected[((start - 10 + t) % 7) as usize] = Some(t);
            }
            for w in spans(start, len, Some((10, 17))).unwrap() {
                for tick in w.start..w.end {
                    let slot = &mut actual[(tick - 10) as usize];
                    assert!(slot.is_none());
                    *slot = Some(w.offset + tick - w.start);
                }
            }
            assert_eq!(actual, expected);
        }
    }
}
