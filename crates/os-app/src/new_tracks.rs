// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! What a new track is. A song without tracks offers the kinds in the middle of the arrangement, until one of them or
//! none is chosen or something is dropped there, and the + over the tracks' heads offers them on a sheet. Each kind leaves the track ready: an instrument with a pattern that already
//! stands in the song and is open in the piano roll, drums the same in the step sequencer, a voice or an instrument to
//! record with its channel and input, a file as a clip.

use os_model::{Clip, ClipSource, PlaylistTrackMode, Rgb};
use os_ui::{Color, Font, Rect};

use crate::app::{Action, App, State, Ui, Win};
use crate::playlist as pl;
use crate::plugin_menu::{PlugCmd, Target};
use crate::prefs::language::Language;
use crate::views::glyphs;
use crate::views::track::{self, Picture};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind { Instrument, Record, Drums, File, Split, Karaoke, Empty }

const KINDS: [(Kind, &str, Picture, Color); 7] = [
    (Kind::Instrument, "Instrument", Picture::Keys, Color::rgb(0x4fae6a)),
    (Kind::Record, "Record", Picture::Voice, Color::rgb(0x4a86e0)),
    (Kind::Drums, "Drums", Picture::Drum, Color::rgb(0xe0a63a)),
    (Kind::File, "Audio file", Picture::Audio, Color::rgb(0x9a6ce0)),
    (Kind::Split, "Split song", Picture::Bus, Color::rgb(0xd46a4e)),
    (Kind::Karaoke, "Karaoke", Picture::Voice, Color::rgb(0xe85f9f)),
    (Kind::Empty, "Empty track", Picture::Folder, Color::rgb(0x7c8590)),
];

/// Whether the arrangement holds nothing yet.
pub(crate) fn empty(s: &State) -> bool {
    pl::track_count(s) == 0 && pl::clips(s).is_empty()
}

pub(crate) fn open(app: &mut App) {
    app.state.new_tracks = !app.state.new_tracks;
    app.invalidate();
}

/// None of the kinds: the empty arrangement stays free until another song.
pub(crate) fn none(app: &mut App) {
    app.state.start_free = true;
    app.invalidate();
}

/// Whether an empty song asks how to go on: not over what is just being dragged to it.
fn asks(s: &State) -> bool {
    empty(s) && !(s.new_tracks || s.start_free || s.sample_drop.active() || s.browser_drag.is_some())
}

/// What new tracks are coloured with, one after the other.
pub(crate) const TINTS: [u32; 10] = [0x4a86e0, 0x4fb37a, 0xe08a3a, 0x8a63d2, 0x35a5b8, 0xd55b5b, 0xd6a830, 0xcf5f9f, 0x6fae3f, 0x6b78d6];

/// The colour a new track comes with in the Studio skin, unlike its neighbours'.
pub(crate) fn tint(s: &State, row: u16) -> Option<Rgb> {
    let hex = TINTS[usize::from(row) % TINTS.len()];
    s.studio.then(|| Rgb::new((hex >> 16) as u8, (hex >> 8) as u8, hex as u8))
}

/// The row the next track takes.
pub(crate) fn next_row(app: &mut App) -> Option<u16> {
    let count = pl::track_count(&app.state);
    if count >= pl::TRACKS {
        app.state.message = Some("The arrangement has no room for another track".into());
        return None;
    }
    // From here on the project counts its tracks.
    let arr = pl::arr_mut(&mut app.state);
    arr.visible_tracks.get_or_insert(count);
    Some(count)
}

/// A track to record on, with a mixer insert of its own, which is what comes back.
pub(crate) fn record_track(app: &mut App, name: Option<&str>) -> Option<u16> {
    let row = next_row(app)?;
    Some(record_track_at(app, row, name))
}

fn record_track_at(app: &mut App, row: u16, name: Option<&str>) -> u16 {
    let s = &mut app.state;
    let before = s.history.begin_sequence();
    let (tracks, selected) = (pl::capture(s), s.selected_mixer);
    let n = crate::mixer::add_track(s, None);
    let name = name.map_or_else(|| format!("Audio {}", row + 1), str::to_owned);
    let color = tint(s, row);
    if let Some(m) = crate::mixer::track_mut(s, n) { (m.name, m.color) = (Some(name.clone()), color); }
    crate::attached_mixer::bind(s, row, n);
    let track = &mut pl::arr_mut(s).tracks[usize::from(row)];
    (track.name, track.color) = (Some(name), color);
    track.mode = PlaylistTrackMode::Audio;
    s.playlist.track = row;
    s.selected_mixer = n;
    s.song_mode = true;
    // One step with its mixer insert.
    crate::history::wrap_attached_instrument(s, tracks, n, selected);
    crate::history::end_sequence(s, before, "New audio track");
    n
}

pub(crate) fn choose(app: &mut App, kind: Kind) {
    if kind == Kind::Karaoke { return crate::stage::act(app, crate::stage::Act::Open); }
    if kind == Kind::Empty {
        app.state.new_tracks = false;
        let count = pl::track_count(&app.state);
        if count >= pl::TRACKS {
            app.state.message = Some("The arrangement has no room for another track".into());
            app.invalidate();
            return;
        }
        pl::snapshot_as(&mut app.state, "New empty track");
        pl::arr_mut(&mut app.state).visible_tracks = Some(count + 1);
        app.state.playlist.track = count;
        app.state.start_free = true;
        app.invalidate();
        return;
    }
    app.state.new_tracks = false;
    let Some(row) = next_row(app) else { return };
    match kind {
        Kind::Instrument => { crate::plugin_menu::run(app, PlugCmd::Picker(Target::PlaylistInstrument(row))); }
        Kind::Drums => {
            let find = |name: &str| app.plugins.available.iter().position(|p| p.desc.name == name);
            let Some(index) = find("ML Drums").or_else(|| find(crate::plugins::LEMON_SAMPLER)) else { return };
            app.state.message = crate::playlist_tracks::insert_with_pattern(app, index, row);
            app.state.pending_open = None;
            app.state.raise(Win::ChannelRack);
        }
        Kind::Record => {
            record_track_at(app, row, None);
            app.state.message = crate::playlist_tracks::input_menu(app, row);
        }
        // They have gone already.
        Kind::Karaoke | Kind::Empty => {}
        Kind::File => {
            use crate::filedlg::{FileDlg, Mode};
            let dialog = FileDlg::new(Mode::Open, "Add an audio or MIDI file", "track file", crate::dialog::Then::TrackFile)
                .filter("Audio and MIDI", &["wav", "aif", "aiff", "flac", "mp3", "ogg", "m4a", "mid", "midi"]);
            app.file_dialog(dialog);
        }
        Kind::Split => {
            use crate::filedlg::{FileDlg, Mode};
            let dialog = FileDlg::new(Mode::Open, "Split song", "song file", crate::dialog::Then::SplitSongFile)
                .filter("Audio", &["wav", "aif", "aiff", "flac", "mp3", "ogg", "m4a"]);
            app.file_dialog(dialog);
        }
    }
    app.invalidate();
}

/// Tempo, first beat and estimated key of an imported song.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SongFacts {
    pub bpm: Option<f64>,
    pub first_beat_s: Option<f64>,
    pub key: Option<(u8, u8, f64)>,
    pub chroma: [f64; 12],
}

pub(crate) fn detect_song_facts(sample: &os_engine::Sample) -> SongFacts {
    detect_song_facts_lr(&sample.left, &sample.right, sample.rate)
}

pub(crate) fn detect_song_facts_lr(left: &[f32], right: &[f32], rate: u32) -> SongFacts {
    let beats = os_dsp::transients::find_beats(left, right, rate);
    let chroma = os_dsp::snaptune::chroma_profile(left, right, rate);
    SongFacts {
        bpm: beats.map(|b| (b.bpm * 10.0).round() / 10.0),
        first_beat_s: beats.map(|b| b.first as f64 / f64::from(rate.max(1))),
        key: os_dsp::snaptune::estimate_key_with_confidence(chroma),
        chroma,
    }
}

/// Imports a song at bar 1 in Song mode, detects its tempo and key, fits it so slowing BPM slows the stems together,
/// and opens the stem separation sheet with mixer routing and grouping turned on.
pub(crate) fn split_song(app: &mut App, path: std::path::PathBuf) {
    let Some((clip, notes)) = import(app, &path) else { return };
    // The new song can be practised.
    crate::practice::show_controls(true);
    crate::stem_separation::request_practice(app, clip);
    app.state.message = Some(if notes.is_empty() {
        "Choose stems to split this song.".into()
    } else {
        format!("{} — choose stems to split.", notes.join(" · "))
    });
    app.invalidate();
}

/// The same without the sheet: its clip.
pub(crate) fn import_song(app: &mut App, path: &std::path::Path) -> Option<usize> { import(app, path).map(|(clip, _)| clip) }

/// Tempo, and root and scale.
pub(crate) type Known = (Option<f64>, Option<(u8, u8)>);

/// Imports multiple user-supplied stems at bar 1 on tracks of their own, detects tempo and key without heavy models,
/// aligns MP3 encoder priming silence when mixed with non-MP3 stems, and returns `(channel_index, path)` for each stem.
/// `known`: their tempo and key were found before (`stage_setlist::preload_song`).
pub(crate) fn import_own_stems(app: &mut App, paths: &[std::path::PathBuf], known: Option<Known>) -> Vec<(u16, std::path::PathBuf)> {
    if paths.is_empty() { return Vec::new(); }
    app.state.song_mode = true;
    let before = app.state.history.begin_sequence();
    let old_tempo = app.state.tempo;
    let old_harmony = app.state.project.harmony;
    crate::practice::switch().reset();

    let has_non_mp3 = paths.iter().any(|p| !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp3")));
    struct Imported {
        clip_idx: usize,
        channel: u16,
        path: std::path::PathBuf,
        delay_ms: f64,
        total_ms: f64,
        effective_secs: f64,
    }
    let mut imported: Vec<Imported> = Vec::new();
    let mut mix_rate = 0u32;
    let mut mix_l: Vec<f32> = Vec::new();
    let mut mix_r: Vec<f32> = Vec::new();

    for path in paths {
        let Some(row) = next_row(app) else { break };
        let Ok(clip_idx) = pl::drop_audio_clip(&mut app.state, &path.to_string_lossy(), row, 0) else { continue };
        let Some(ClipSource::Channel(ch_id)) = pl::clips(&app.state).get(clip_idx).map(|c| c.source) else { continue };
        if let Some(stem_name) = path.file_stem().map(|s| s.to_string_lossy().into_owned()) {
            if let Some(ch) = app.state.project.channels.iter_mut().find(|c| c.index == ch_id) {
                ch.name = Some(stem_name.clone());
            }
            if let Some(track) = pl::arr_mut(&mut app.state).tracks.get_mut(usize::from(row)) {
                track.name = Some(stem_name);
            }
        }
        let mut delay_ms = 0.0;
        let mut total_ms = 0.0;
        let mut effective_secs = 0.0;
        if std::fs::metadata(path).is_ok_and(|m| m.len() <= 256 * 1024 * 1024)
            && let Ok(sample) = os_engine::sample::load_shared(path)
        {
            let rate = sample.rate.max(1);
            let total_frames = sample.frames();
            let mut delay_frames = 0usize;
            if has_non_mp3 && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp3"))
                && let Ok(bytes) = std::fs::read(path)
            {
                delay_frames = os_live::karaoke::mp3_leading_delay_frames(&bytes).min(total_frames.saturating_sub(1));
            }
            delay_ms = delay_frames as f64 * 1000.0 / f64::from(rate);
            total_ms = total_frames as f64 * 1000.0 / f64::from(rate);
            effective_secs = (total_frames.saturating_sub(delay_frames)) as f64 / f64::from(rate);
            if delay_frames > 0
                && let Some(clip) = pl::arr_mut(&mut app.state).clips.get_mut(clip_idx)
            {
                clip.window = Some((delay_ms, total_ms));
            }
            // Accumulate up to 90 s into a lightweight mix for BPM and key detection (nearest-rate resampling).
            if mix_rate == 0 { mix_rate = rate; }
            let cap = if known.is_some() { 0 } else { (u64::from(mix_rate) * 90) as usize };
            let src_len = total_frames.saturating_sub(delay_frames);
            let mapped_len = ((src_len as f64 * f64::from(mix_rate) / f64::from(rate)) as usize).min(cap);
            if mix_l.len() < mapped_len {
                mix_l.resize(mapped_len, 0.0);
                mix_r.resize(mapped_len, 0.0);
            }
            let ratio = f64::from(rate) / f64::from(mix_rate);
            for i in 0..mapped_len {
                let src_i = delay_frames + ((i as f64 * ratio) as usize).min(src_len.saturating_sub(1));
                mix_l[i] += sample.left[src_i];
                mix_r[i] += sample.right[src_i];
            }
        }
        imported.push(Imported { clip_idx, channel: ch_id, path: path.clone(), delay_ms, total_ms, effective_secs });
    }

    let known = known.or_else(|| (mix_rate > 0 && !mix_l.is_empty()).then(|| {
        let facts = detect_song_facts_lr(&mix_l, &mix_r, mix_rate);
        (facts.bpm.filter(|b| b.is_finite() && (30.0..=300.0).contains(b)), facts.key.map(|(root, mode, _)| (root, if mode == 2 { 73u8 } else { 67u8 })))
    }));
    if let Some((bpm, key)) = known {
        if let Some(bpm) = bpm {
            let s = &mut app.state;
            crate::history::record(s, "Tempo", crate::history::Snap::Tempo(old_tempo));
            s.tempo = bpm;
            s.project.tempo = Some(bpm);
            s.playlist.pos = 0;
        }
        if let Some((root, scale)) = key {
            let s = &mut app.state;
            crate::history::record(s, "Key", crate::history::Snap::Harmony(old_harmony));
            s.project.harmony = Some((root, scale, 0));
            crate::harmony::restore(s);
        }
    }
    let bpm = app.state.tempo.max(20.0);
    let ppq = f64::from(app.state.project.ppq.max(1));
    for item in &imported {
        if item.effective_secs > 0.0
            && let Some(clip) = pl::arr_mut(&mut app.state).clips.get_mut(item.clip_idx)
        {
            clip.position = 0;
            clip.length = (item.effective_secs * bpm / 60.0 * ppq).round().max(1.0) as u32;
            if item.delay_ms > 0.0 {
                clip.window = Some((item.delay_ms, item.total_ms));
            }
        }
    }
    crate::history::end_sequence(&mut app.state, before, "Import stems");
    imported.into_iter().map(|i| (i.channel, i.path)).collect()
}

/// The clip of a song at bar 1, and what was found out about it.
fn import(app: &mut App, path: &std::path::Path) -> Option<(usize, Vec<String>)> {
    let row = next_row(app)?;
    app.state.song_mode = true;
    let before = app.state.history.begin_sequence();
    let old_tempo = app.state.tempo;
    let old_harmony = app.state.project.harmony;
    let clip_idx = match pl::drop_audio_clip(&mut app.state, &path.to_string_lossy(), row, 0) {
        Ok(i) => i,
        Err(reason) => {
            crate::history::end_sequence(&mut app.state, before, "Split song");
            app.state.message = Some(format!("{}: {reason}", path.display()));
            app.invalidate();
            return None;
        }
    };
    // A slowed or transposed song must not carry its speed or key into this one.
    crate::practice::switch().reset();
    let mut notes = Vec::new();
    if std::fs::metadata(path).is_ok_and(|m| m.len() <= 256 * 1024 * 1024)
        && let Ok(sample) = os_engine::sample::load_shared(path)
    {
        let facts = detect_song_facts(&sample);
        if let Some(bpm) = facts.bpm.filter(|b| b.is_finite() && (30.0..=300.0).contains(b)) {
            let s = &mut app.state;
            crate::history::record(s, "Tempo", crate::history::Snap::Tempo(old_tempo));
            s.tempo = bpm;
            s.project.tempo = Some(bpm);
            let secs = sample.frames() as f64 / f64::from(sample.rate.max(1));
            let beats = (secs * bpm / 60.0).max(0.25);
            if let Some(ClipSource::Channel(ch_id)) = pl::clips(s).get(clip_idx).map(|c| c.source)
                && let Some(ch) = s.project.channels.iter_mut().find(|c| c.index == ch_id)
            {
                crate::loop_fit::set_fitted_time(&mut ch.sound, beats);
            }
            let ppq = f64::from(s.project.ppq.max(1));
            let beat_ticks = f64::from(s.project.beat_ticks().max(1));
            let offset_ticks = facts
                .first_beat_s
                .filter(|&t| t.is_finite() && t > 0.02)
                .map(|t| {
                    let rem = (t * bpm / 60.0 * ppq) % beat_ticks;
                    if rem > beat_ticks * 0.04 && beat_ticks - rem > beat_ticks * 0.04 {
                        (beat_ticks - rem).round() as u32
                    } else {
                        0
                    }
                })
                .unwrap_or(0);
            if let Some(clip) = pl::arr_mut(s).clips.get_mut(clip_idx) {
                clip.position = offset_ticks;
                clip.length = (beats * ppq).round().max(1.0) as u32;
            }
            s.playlist.pos = 0;
            notes.push(format!("{bpm:.1} BPM"));
        }
        if let Some((root, mode, score)) = facts.key {
            let scale = if mode == 2 { 73u8 } else { 67u8 };
            let s = &mut app.state;
            crate::history::record(s, "Key", crate::history::Snap::Harmony(old_harmony));
            s.project.harmony = Some((root, scale, 0));
            crate::harmony::restore(s);
            let mode_name = if mode == 2 { "minor" } else { "major" };
            notes.push(format!("{} {mode_name} ({:.0}%)", crate::harmony::ROOTS[usize::from(root) % 12], score * 100.0));
        }
    }
    crate::history::end_sequence(&mut app.state, before, "Split song");
    Some((clip_idx, notes))
}

/// The file chosen for a new track, at the song position: audio, or a MIDI file's notes on instruments of their own.
pub(crate) fn file(app: &mut App, path: std::path::PathBuf) {
    let midi = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mid") || e.eq_ignore_ascii_case("midi"));
    let Some(row) = next_row(app) else { return };
    let at = app.state.playlist.pos;
    app.state.song_mode = true;
    if midi {
        app.midi_drop(path, false, Some((row, at)));
        return app.invalidate();
    }
    if let Err(reason) = pl::drop_audio_clip(&mut app.state, &path.to_string_lossy(), row, at) {
        app.state.message = Some(format!("{}: {reason}", path.display()));
    }
    app.invalidate();
}

/// In the Studio skin the pattern a new instrument starts with stands in the song at once, at the song position, and
/// opens in the piano roll.
pub(crate) fn instrument_added(app: &mut App, row: u16, pattern: u16) {
    if !app.state.studio { return; }
    let s = &mut app.state;
    let color = pl::track_info(s, row).and_then(|t| t.color);
    let channel = crate::playlist_tracks::header_instrument(s, row);
    if let Some(channel) = channel { s.project.channels[channel].color = s.project.channels[channel].color.or(color); }
    let notes = crate::patterns::pat_mut(s, pattern);
    notes.color = notes.color.or(color);
    let bar = s.project.bar_ticks();
    let at = s.playlist.pos / bar.max(1) * bar;
    let drums = channel.is_some_and(|ch| crate::rack::is_drum_kit(s, ch));
    if drums {
        // ML Drums opens the 1-bar step sequencer: place four 1-bar clips so the engine plays every bar.
        for i in 0..4u32 {
            pl::arr_mut(s).clips.push(Clip::new(at + i * bar, bar, row, ClipSource::Pattern(pattern)));
        }
    } else {
        pl::arr_mut(s).clips.push(Clip::new(at, 4 * bar, row, ClipSource::Pattern(pattern)));
    }
    s.song_mode = true;
    s.raise(Win::PianoRoll);
    let height = app.piano_height();
    crate::piano::center_keys(&mut app.state, height);
}

/// Another track like the selected one: its name, colour and height, and an instrument of its own that sounds the same.
pub(crate) fn duplicate(app: &mut App) {
    if app.state.rec.recording() || app.audio_rec.is_some() {
        app.state.message = Some("Finish recording before changing the track layout".into());
        return app.invalidate();
    }
    let row = app.state.playlist.track;
    let instrument = crate::playlist_tracks::header_instrument(&app.state, row).map(|ch| app.state.project.channels[ch].index);
    let Some(new) = next_row(app) else { return };
    let info = pl::track_info(&app.state, row).cloned();
    let before = app.state.history.begin_sequence();
    if let Some(reason) = pl::run(app, pl::Cmd::TrackInsert(new)) {
        crate::history::end_sequence(&mut app.state, before, "Duplicate track");
        app.state.message = Some(reason);
        return app.invalidate();
    }
    let s = &mut app.state;
    pl::reveal_track(s, new);
    if let (Some(info), Some(track)) = (info, pl::arr_mut(s).tracks.get_mut(usize::from(new))) {
        (track.name, track.color, track.height) = (info.name, info.color, info.height);
    }
    let channels = app.state.project.channels.len();
    if let Some(id) = instrument { app.state.message = crate::playlist_tracks::clone_instrument(app, row, id, new); }
    let made = instrument.is_none() || app.state.project.channels.len() > channels;
    let s = &mut app.state;
    s.playlist.track = new;
    // Check inside the open sequence: once history is full, comparing done() across end_sequence misses new steps.
    let recorded = s.history.done() > 0;
    crate::history::end_sequence(s, before, "Duplicate track");
    if !made && recorded {
        // Without its instrument it would not be like the other one.
        crate::history::undo(s);
        s.playlist.track = row;
    }
    app.invalidate();
}

// ---- What it shows ------------------------------------------------------------------------------------------------

const CARD: (f32, f32) = (132.0, 116.0);
const GAP: f32 = 12.0;

/// How many columns, card dimensions, and total box size fit inside `room`.
fn grid_sized(room: f32) -> (usize, f32, f32, f32, f32, f32) {
    let wide = |n: usize, cw: f32, gap: f32| n as f32 * cw + (n - 1) as f32 * gap;
    let across = if wide(KINDS.len(), CARD.0, GAP) + 24.0 <= room {
        KINDS.len()
    } else if wide(KINDS.len().div_ceil(2), CARD.0, GAP) + 24.0 <= room {
        KINDS.len().div_ceil(2)
    } else if room >= 250.0 {
        2
    } else {
        1
    };
    let rows = KINDS.len().div_ceil(across);
    let gap = if room < 560.0 { 8.0 } else { GAP };
    let max_cw = ((room - 24.0 - (across - 1) as f32 * gap) / across as f32).clamp(92.0, CARD.0);
    let cw = max_cw.min(CARD.0);
    let ch = (CARD.1 * (cw / CARD.0)).max(82.0).round();
    (across, cw, ch, gap, wide(across, cw, gap), rows as f32 * ch + (rows - 1) as f32 * gap)
}

/// All the cards side by side where they fit into `room`, else in two rows: how many in one, and what they take.
fn grid(room: f32) -> (usize, f32, f32) {
    let wide = |n: usize| n as f32 * CARD.0 + (n - 1) as f32 * GAP;
    let across = if wide(KINDS.len()) + 24.0 <= room { KINDS.len() } else { KINDS.len().div_ceil(2) };
    let rows = KINDS.len().div_ceil(across);
    (across, wide(across), rows as f32 * CARD.1 + (rows - 1) as f32 * GAP)
}

fn cards_sized(ui: &mut Ui, x: f32, y: f32, across: usize, cw: f32, ch: f32, gap: f32) {
    let t = ui.t;
    let language = Language::current();
    let compact = cw < 118.0;
    let side = if compact { 38.0 } else { 50.0 };
    let top_pad = if compact { 12.0 } else { 19.0 };
    let label_font = if compact { Font::new(13).bold() } else { Font::new(15).bold() };
    for (i, (kind, name, picture, color)) in KINDS.into_iter().enumerate() {
        let r = Rect::new(x + (i % across) as f32 * (cw + gap), y + (i / across) as f32 * (ch + gap), cw, ch);
        let hot = ui.hit(r, Action::NewTrack(kind), language.text(name));
        let face = if hot { t.button_hi } else { t.button };
        ui.c.fill_rrect(Rect::new(r.x, r.y + 1.5, r.w, r.h), 10.0, Color::rgb(0).with_alpha(80));
        ui.c.fill_rect_gradient(r, face.shade(0.03), face.shade(-0.04), 10.0);
        ui.c.fill_rect(Rect::new(r.x + 10.0, r.y, r.w - 20.0, 1.0 / ui.c.scale), Color::rgb(0xffffff).with_alpha(50));
        let tile = Rect::new(r.cx() - side / 2.0, r.y + top_pad, side, side);
        track::picture(ui, tile, picture, Some(color), true, hot);
        let label = Rect::new(r.x + 6.0, tile.bottom() + if compact { 8.0 } else { 11.0 }, r.w - 12.0, 22.0);
        let text = language.text(name);
        let font = ui.c.fit_font(label_font, text, label.w);
        ui.c.text_center(font, label, if hot { t.glyph } else { t.text }, text);
    }
}

fn cards(ui: &mut Ui, x: f32, y: f32, across: usize) {
    cards_sized(ui, x, y, across, CARD.0, CARD.1, GAP);
}

/// In the middle of an arrangement without tracks, with the way past them under the cards.
pub(crate) fn welcome(ui: &mut Ui, s: &State, area: Rect) {
    const NONE: f32 = 34.0;
    if !asks(s) || area.w < 200.0 { return; }
    let (across, cw, ch, gap, wide, cards_h) = grid_sized(area.w);
    let tall = cards_h + 18.0 + NONE;
    if area.w < wide + 16.0 || area.h < tall + 16.0 { return; }
    let title_gap = if area.h > tall + 110.0 { 56.0 } else if area.h > tall + 64.0 { 38.0 } else { 0.0 };
    let block_h = tall + title_gap;
    let block_y = (area.cy() - block_h / 2.0).max(area.y + 8.0).round();
    let (x, y) = ((area.cx() - wide / 2.0).round(), block_y + title_gap);
    if title_gap > 0.0 {
        let title = Language::current().text("How do you want to start?");
        let tf = ui.c.fit_font(Font::new(if title_gap > 48.0 { 22 } else { 18 }).bold(), title, area.w - 24.0);
        ui.c.text_center(tf, Rect::new(area.x, block_y, area.w, 30.0), ui.t.text, title);
    }
    cards_sized(ui, x, y, across, cw, ch, gap);
    let (t, font) = (ui.t, Font::new(14).bold());
    let language = Language::current();
    let mut keys = vec![(language.text("None of these"), Action::NewTrackNone), (language.text("Tutorials"), crate::help::hit(crate::help::Hit::Tours))];
    if crate::journey::on() { keys.push((crate::story::text().word("story"), crate::help::hit(crate::help::Hit::Story(crate::story::Do::Here)))); }
    let wide: Vec<f32> = keys.iter().map(|(name, _)| (ui.c.text_width(font, name) + 44.0).round()).collect();
    let all = |n: usize| wide[..n].iter().sum::<f32>() + gap * (n - 1) as f32;
    // As many as there is room for, and always the way past the cards.
    let shown = (1..=keys.len()).rev().find(|n| all(*n) + 16.0 <= area.w).unwrap_or(1);
    let mut x = (area.cx() - all(shown) / 2.0).round();
    for ((text, action), w) in keys.into_iter().zip(&wide).take(shown) {
        let r = Rect::new(x, y + tall - NONE, *w, NONE);
        let hot = ui.hit(r, action, text);
        ui.c.fill_rrect(r, NONE / 2.0, if hot { t.button_hi } else { t.button });
        ui.c.text_center(font, r, if hot { t.glyph } else { t.text }, text);
        x += w + gap;
    }
}

/// The sheet under the + of the tracks' heads.
pub(crate) fn paint(ui: &mut Ui, s: &State) {
    if !s.new_tracks { return; }
    let t = ui.t;
    let (w, h) = ui.c.size();
    let shade = Rect::new(0.0, 0.0, w, h);
    ui.hit(shade, Action::NewTracks, "");
    ui.c.fill_rect(shade, Color::rgb(0).with_alpha(90));
    let work = s.work_rect();
    let (across, wide, tall) = grid(work.w - 44.0);
    let r = Rect::new((work.cx() - wide / 2.0 - 22.0).round(), (work.y + work.h * 0.22).round(), wide + 44.0, tall + 86.0);
    crate::views::sheet(ui, r);
    ui.hit(r, Action::Swallow, "");
    ui.c.text_center(Font::new(17).bold(), Rect::new(r.x, r.y + 14.0, r.w, 24.0), t.text, Language::current().text("New track"));
    let close = Rect::new(r.right() - 36.0, r.y + 14.0, 22.0, 22.0);
    let hot = ui.hit(close, Action::NewTracks, "Close");
    ui.c.fill_circle(close.cx(), close.cy(), 10.0, if hot { t.button_hi } else { t.button });
    glyphs::draw(ui, &glyphs::CLOSE, close, 10.0, t.glyph);
    cards(ui, r.x + 22.0, r.y + 54.0, across);
}

#[cfg(test)]
mod tests {
    use super::*;
    use os_ui::Canvas;

    /// A song that was just made sounds as soon as it has an instrument, whichever way that came in. While its window is
    /// open every turn of the program asks whether the engine has the song: it is built once, not on every turn.
    #[test]
    fn a_new_song_sounds_as_soon_as_it_has_an_instrument() {
        use std::time::{Duration, Instant};
        type Way = fn(&mut App, usize);
        let card: Way = |a, i| drop(crate::playlist_tracks::insert_with_pattern(a, i, 0));
        let menu: Way = |a, i| drop(crate::plugin_menu::add_generator(a, i, None));
        let attached: Way = |a, i| drop(crate::attached_mixer::add_instrument(a, i));
        let bare = || {
            let (mut app, _) = studio();
            app.act(Action::NewTrackNone);
            app
        };
        let classic = || {
            let mut app = App::new(None);
            app.plugins = crate::plugins::Plugins::builtins();
            app.empty_project();
            app
        };
        // One program after another: each is large.
        for (at, way) in [card, menu, attached, menu].into_iter().enumerate() {
            let mut app = if at < 3 { bare() } else { classic() };
            let index = app.plugins.available.iter().position(|p| p.desc.name == "ML Analog").unwrap();
            way(&mut app, index);
            app.tick();
            let row = app.state.selected_channel;
            app.sync_live();
            app.transport.note_on(row, 60, 100);
            let (start, mut peak) = (Instant::now(), 0f32);
            while peak < 0.01 && start.elapsed() < Duration::from_secs(10) {
                app.sync_live();
                app.tick();
                std::thread::sleep(Duration::from_millis(4));
                peak = app.transport.peaks().0;
            }
            assert!(peak >= 0.01, "way {at}: silent");
            let built = app.transport.engines_rebuilt();
            for _ in 0..50 {
                app.sync_live();
                app.tick();
                std::thread::sleep(Duration::from_millis(2));
            }
            let more = app.transport.engines_rebuilt() - built;
            assert!(more <= 2, "way {at}: {more} engines in 50 turns");
            app.transport.note_off(row, 60);
        }
    }


    fn studio() -> (App, Canvas) {
        let mut app = App::new(None);
        crate::prefs::set_check(&crate::dock::ONE_WINDOW, true);
        app.set_design(os_theme::design::Design::Lemon, false);
        app.plugins = crate::plugins::Plugins::builtins();
        app.start_no_tracks();
        let mut c = Canvas::new(1600, 1000, 1.0).unwrap();
        app.paint(&mut c, None);
        (app, c)
    }

    fn place(app: &App, kind: Kind) -> Rect {
        app.hits.iter().rev().find(|h| h.action == Action::NewTrack(kind)).expect("a card").rect
    }

    #[test]
    fn an_empty_song_offers_the_kinds_and_the_plus_offers_them_again() {
        let (mut app, mut c) = studio();
        assert!(empty(&app.state));
        for (kind, ..) in KINDS { place(&app, kind); }
        app.act(Action::NewTracks);
        app.paint(&mut c, None);
        assert!(app.state.new_tracks);
        for (kind, ..) in KINDS { place(&app, kind); }
    }

    fn asked(app: &App) -> bool {
        app.hits.iter().any(|h| matches!(h.action, Action::NewTrack(_) | Action::NewTrackNone))
    }

    /// A picture of the window for whoever looks at it, in the folder `AQUILA_SHOTS`.
    fn shot(c: &Canvas, name: &str) {
        let Ok(dir) = std::env::var("AQUILA_SHOTS") else { return };
        c.pixmap.save_png(std::path::Path::new(&dir).join(format!("{name}.png"))).unwrap();
    }

    fn click(app: &mut App, x: f32, y: f32) {
        app.mouse_move(x, y);
        app.mouse_down();
        app.mouse_up();
    }

    #[test]
    fn none_of_these_leaves_the_arrangement_free_until_another_song() {
        let (mut app, _) = studio();
        // In a window of any size: the way past the cards is there wherever they are.
        for (w, h) in [(1600, 1000), (1280, 760), (1024, 640), (900, 560)] {
            let mut c = Canvas::new(w, h, 1.0).unwrap();
            app.paint(&mut c, None);
            if !asked(&app) { continue; }
            let grid = app.pl_grid().unwrap();
            let none = app.hits.iter().rev().find(|h| h.action == Action::NewTrackNone).expect("a way past them").rect;
            assert!(none.bottom() <= grid.bottom() && none.x >= grid.x, "{w} x {h}");
            for (kind, ..) in KINDS {
                let card = place(&app, kind);
                assert!(card.y >= grid.y && card.bottom() < none.y, "{w} x {h}");
            }
        }
        let mut c = Canvas::new(1600, 1000, 1.0).unwrap();
        app.paint(&mut c, None);
        if let Ok(out) = std::env::var("AQUILA_P2_SHOT") {
            let _ = std::fs::create_dir_all(&out);
            c.pixmap.save_png(std::path::Path::new(&out).join("start.png")).unwrap();
        }
        let none = app.hits.iter().rev().find(|h| h.action == Action::NewTrackNone).unwrap().rect;
        click(&mut app, none.cx(), none.cy());
        app.paint(&mut c, None);
        assert!(!asked(&app) && empty(&app.state));
        // The + has them still.
        app.act(Action::NewTracks);
        app.paint(&mut c, None);
        for (kind, ..) in KINDS { place(&app, kind); }
        app.act(Action::NewTracks);
        app.paint(&mut c, None);
        assert!(!asked(&app));
        // Another song asks again.
        app.start_no_tracks();
        app.paint(&mut c, None);
        assert!(asked(&app));
    }

    #[test]
    fn new_track_sheet_includes_empty_track_with_single_undo() {
        let (mut app, mut c) = studio();
        assert_eq!(pl::track_count(&app.state), 0);
        let channels_before = app.state.project.channels.len();
        let mixer_before = app.state.project.mixer.len();
        app.act(Action::NewTracks);
        app.paint(&mut c, None);
        let empty_hit = app.hits.iter().rev()
            .find(|h| h.hint == "Empty track")
            .expect("New track sheet must offer an 'Empty track' card")
            .rect;
        click(&mut app, empty_hit.cx(), empty_hit.cy());
        app.paint(&mut c, None);
        assert!(!app.state.new_tracks, "choosing Empty track closes the sheet");
        assert_eq!(pl::track_count(&app.state), 1, "Empty track adds one empty track");
        assert_eq!(app.state.project.channels.len(), channels_before, "Empty track adds no channel");
        assert_eq!(app.state.project.mixer.len(), mixer_before, "Empty track adds no mixer insert");
        assert!(crate::history::undo(&mut app.state).is_some(), "Empty track supports single Undo");
        assert_eq!(pl::track_count(&app.state), 0, "single Undo removes the empty track");
    }

    /// A sound let go on an empty song was refused with the mixer attached, and in any song that was still loading its
    /// plug-ins, "could not read the file": the cards stayed as if nothing had been dropped.
    #[test]
    fn a_sound_dropped_on_an_empty_song_is_its_first_track() {
        use crate::views::browser::Item;
        let dir = tempfile::tempdir().unwrap();
        let paths: Vec<String> = (1..=3).map(|k| {
            let path = dir.path().join(format!("Loop {k}.wav"));
            os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), 48_000, &[0.2; 48_000 * 2]).unwrap();
            path.to_string_lossy().into_owned()
        }).collect();
        for how in 0..12 {
            let (attached, loading, way) = (how % 2 == 1, how / 2 % 2 == 1, how / 4);
            let (mut app, mut c) = studio();
            if attached { crate::attached_mixer::toggle(&mut app); }
            app.paint(&mut c, None);
            app.state.playlist.wave_wait = loading;
            let (card, grid) = (place(&app, Kind::Drums), app.pl_grid().unwrap());
            // On a card, or beside them.
            app.mouse = if loading { (card.cx(), card.cy()) } else { (grid.x + 40.0, grid.bottom() - 30.0) };
            let before = app.state.project.clone();
            // Its disk was away when it was looked for first.
            if way == 1 { app.state.playlist.waves.borrow_mut().insert(paths[0].clone(), None); }
            match way {
                0 => app.browser_drop(Item::Sample(paths[0].clone()), true),
                1 => app.drop_file(paths[0].clone().into()),
                _ => app.browser_drop(Item::Samples(paths.clone()), true),
            }
            app.paint(&mut c, None);
            let said = format!("way {way}, attached {attached}, loading {loading}: {:?}", app.state.message);
            let s = &app.state;
            let count = if way == 2 { 3 } else { 1 };
            assert_eq!(pl::clips(s).iter().map(|c| c.track).collect::<Vec<_>>(), (0..count).collect::<Vec<u16>>(), "{said}");
            assert!(pl::clips(s).iter().all(|c| c.length > s.project.beat_ticks()), "{said}");
            assert_eq!(pl::track_count(s), count, "{said}");
            assert!(!asked(&app), "{said}");
            // Each came with a mixer track that bears its name.
            for (k, channel) in s.project.channels.iter().enumerate() {
                assert_eq!((channel.mixer_track, crate::mixer::name(s, k as u16 + 1)), (k as u16 + 1, format!("Loop {}", k + 1)), "{said}");
            }
            let after = s.project.clone();
            crate::history::undo(&mut app.state).unwrap();
            assert_eq!(app.state.project, before, "{said}");
            crate::history::redo(&mut app.state).unwrap();
            assert_eq!(app.state.project, after, "{said}");
        }
    }

    /// The pencil and the brush did nothing in a new song: it has no tracks, and every place was under the last one.
    #[test]
    fn what_is_drawn_under_the_last_track_brings_a_track() {
        use crate::playlist::PlTool;
        for how in 0..8 {
            let (attached, free, tool) = (how % 2 == 1, how / 2 % 2 == 1, if how < 4 { PlTool::Paint } else { PlTool::Draw });
            let said = format!("{tool:?}, attached {attached}, cards away {free}");
            let (mut app, mut c) = studio();
            if attached { crate::attached_mixer::toggle(&mut app); }
            if free { app.act(Action::NewTrackNone); }
            app.state.playlist.tool = tool;
            app.paint(&mut c, None);
            let grid = app.pl_grid().unwrap();
            let before = app.state.project.clone();
            // Beside the cards.
            click(&mut app, grid.x + 40.0, grid.y + 60.0);
            app.paint(&mut c, None);
            let clip = pl::clips(&app.state).first().unwrap_or_else(|| panic!("{said}")).clone();
            assert_eq!((clip.source, clip.track, pl::track_count(&app.state)), (ClipSource::Pattern(app.state.pattern), 0, 1), "{said}");
            assert!(!asked(&app), "{said}");
            // Another lower down is on the next track, one beside the first on its own.
            let g = pl::PGeom::new(&app.state, grid);
            let (low, beside) = (g.y_of(pl::TRACKS) + 30.0, (g.x_of(clip.end() as f32 * 3.0), g.y_of(0) + 12.0));
            click(&mut app, grid.x + 40.0, low);
            app.paint(&mut c, None);
            click(&mut app, beside.0, beside.1);
            app.paint(&mut c, None);
            assert_eq!(pl::clips(&app.state).iter().map(|c| c.track).collect::<Vec<_>>(), [0, 1, 0], "{said}");
            assert_eq!(pl::track_count(&app.state), 2, "{said}");
            for _ in 0..3 { crate::history::undo(&mut app.state).unwrap(); }
            assert_eq!((pl::clips(&app.state).len(), pl::track_count(&app.state)), (0, 0), "{said}");
            assert_eq!(app.state.project.mixer.len(), before.mixer.len(), "{said}");
            // The pointer draws nothing there, and the right button only has its menu.
            app.state.playlist.tool = PlTool::Select;
            app.paint(&mut c, None);
            click(&mut app, grid.x + 40.0, grid.y + 60.0);
            assert!(pl::clips(&app.state).is_empty(), "{said}");
        }
    }

    /// A pattern was put in the song and Play still played the pattern alone.
    #[test]
    fn play_plays_what_is_being_worked_on() {
        use crate::playlist::PlTool;
        let start = || {
            let (mut app, mut c) = studio();
            app.act(Action::NewTrackNone);
            app.state.playlist.tool = PlTool::Paint;
            app.paint(&mut c, None);
            assert!(!app.state.song_mode);
            (app, c)
        };
        let brush = |app: &mut App, c: &mut Canvas, x: f32| {
            let grid = app.pl_grid().unwrap();
            let before = pl::clips(&app.state).len();
            click(app, grid.x + x, grid.y + 12.0);
            app.paint(c, None);
            assert_eq!(pl::clips(&app.state).len(), before + 1);
        };
        let note = |app: &mut App| {
            let n = app.state.pattern;
            crate::patterns::pat_mut(&mut app.state, n).notes.push(os_model::Note::step(0, 0));
        };
        let (mut app, mut c) = start();
        note(&mut app);
        app.tick();
        assert!(!app.state.song_mode, "nothing is in the song yet");
        brush(&mut app, &mut c, 40.0);
        app.tick();
        assert!(app.state.song_mode);
        // A pattern of its own, written before it is in the song, is heard alone; then in the song.
        app.state.pattern = 2;
        app.tick();
        assert!(app.state.song_mode, "still empty");
        note(&mut app);
        app.tick();
        assert!(!app.state.song_mode);
        // The song's ruler is the song's.
        app.state.song_mode = true;
        app.tick();
        app.tick();
        assert!(app.state.song_mode);
        // What is chosen in the display stays.
        app.act(Action::PatSong(false));
        brush(&mut app, &mut c, 400.0);
        app.tick();
        assert!(!app.state.song_mode);

        // What plays goes on; the next Play is the song's.
        let (mut app, mut c) = start();
        note(&mut app);
        app.act(Action::Play);
        assert!(app.transport.playing() && !app.transport.song());
        brush(&mut app, &mut c, 40.0);
        app.tick();
        assert!(!app.state.song_mode && app.transport.playing());
        app.act(Action::Stop);
        app.act(Action::Play);
        assert!(app.state.song_mode && app.transport.song());
        app.act(Action::Stop);
        // Another project begins as before.
        app.leave_project();
        assert_eq!(app.state.playlist.plays, pl::Plays::AsItWas);
        // The other skins do as FL Studio does.
        let (mut app, mut c) = start();
        app.state.studio = false;
        app.state.playlist.placed = true;
        app.tick();
        assert!(!app.state.song_mode);
        app.paint(&mut c, None);
    }

    #[test]
    fn the_pattern_is_pulled_out_of_its_box_into_the_song() {
        for attached in [false, true] {
            let (mut app, mut c) = studio();
            if attached { crate::attached_mixer::toggle(&mut app); }
            app.paint(&mut c, None);
            app.paint(&mut c, None);
            // It is named once, in the bar at the top; over the tracks stands only what else the brush would paint.
            let boxes = |app: &App| [Action::PatternPrev, Action::PlClips].map(|action| app.hits.iter().filter(|h| h.action == action).count());
            assert_eq!(boxes(&app), [1, 0]);
            app.state.playlist.source = Some(ClipSource::Pattern(2));
            app.paint(&mut c, None);
            assert_eq!(boxes(&app), [1, 1]);
            app.state.playlist.source = None;
            app.paint(&mut c, None);
            let bx = app.hits.iter().find(|h| h.action == Action::PatternPrev).unwrap().rect;
            // Where it was pressed it is its menu, as ever.
            click(&mut app, bx.cx(), bx.cy());
            assert_eq!(app.state.menu_open.take(), Some(crate::views::menus::PATTERNS));
            app.paint(&mut c, None);
            let grid = app.pl_grid().unwrap();
            let pull = |app: &mut App, c: &mut Canvas, y: f32| {
                app.mouse_move(bx.cx(), bx.cy());
                app.mouse_down();
                app.mouse_move(bx.cx() + 2.0, bx.cy() + 20.0);
                app.mouse_move(grid.x + 40.0, y);
                app.paint(c, None);
                assert!(app.state.menu_open.is_none());
                assert_eq!(app.state.browser_drag.as_ref().map(|d| d.0.as_str()), Some("Pattern 1"));
                shot(c, "pattern");
                assert!(!asked(app));
            };
            pull(&mut app, &mut c, grid.y + 60.0);
            app.key(&winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape), false, false);
            app.mouse_up();
            assert!(pl::clips(&app.state).is_empty() && app.state.browser_drag.is_none() && app.state.menu_open.is_none());
            let before = app.state.project.clone();
            pull(&mut app, &mut c, grid.y + 60.0);
            let at = app.playlist_drop_position().unwrap().1;
            app.mouse_up();
            app.tick();
            app.paint(&mut c, None);
            let clip = pl::clips(&app.state).first().cloned().unwrap_or_else(|| panic!("attached {attached}: {:?}", app.state.message));
            assert_eq!((clip.source, clip.position), (ClipSource::Pattern(1), at));
            assert_eq!(pl::track_count(&app.state), clip.track + 1);
            assert!(app.state.song_mode && app.state.browser_drag.is_none());
            // Another beside it, on the same track.
            let row = pl::PGeom::new(&app.state, grid).y_of(clip.track) + 12.0;
            app.mouse_move(bx.cx(), bx.cy());
            app.mouse_down();
            app.mouse_move(grid.x + 500.0, row);
            app.mouse_up();
            assert_eq!(pl::clips(&app.state).len(), 2);
            assert_eq!(pl::clips(&app.state)[1].track, clip.track);
            crate::history::undo(&mut app.state).unwrap();
            crate::history::undo(&mut app.state).unwrap();
            assert_eq!((pl::clips(&app.state).len(), app.state.project.mixer.len()), (0, before.mixer.len()));
            // Let go outside the arrangement it changes nothing.
            app.paint(&mut c, None);
            app.mouse_move(bx.cx(), bx.cy());
            app.mouse_down();
            app.mouse_move(bx.cx() + 30.0, bx.cy());
            app.mouse_up();
            assert!(pl::clips(&app.state).is_empty() && app.state.menu_open.is_none() && app.state.browser_drag.is_none());
        }
    }

    #[test]
    fn the_cards_make_room_for_what_is_dragged_over_them() {
        use crate::views::browser::Item;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Loop.wav");
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), 48_000, &[0.2; 48_000 * 2]).unwrap();
        let (mut app, mut c) = studio();
        let card = place(&app, Kind::Record);
        app.drag = Some(crate::app::Drag::Browser {
            item: Item::Sample(path.to_string_lossy().into_owned()), label: "Loop".into(), m0: (60.0, 300.0), started: false,
        });
        app.mouse_move(100.0, 320.0);
        app.mouse_move(card.cx(), card.cy());
        app.paint(&mut c, None);
        assert!(!asked(&app));
        app.mouse_up();
        app.paint(&mut c, None);
        assert_eq!(pl::clips(&app.state).len(), 1, "{:?}", app.state.message);
        // Let go outside, it changes nothing: they are back.
        let (mut app, mut c) = studio();
        app.state.browser_drag = Some(("Loop".into(), 200.0, 200.0));
        app.paint(&mut c, None);
        assert!(!asked(&app));
        app.state.browser_drag = None;
        app.paint(&mut c, None);
        assert!(asked(&app));
    }

    /// A double click on an audio clip opened ML Sampler: what one wants there are the clip's own settings.
    #[test]
    fn an_audio_clips_settings_are_in_the_inspector() {
        use crate::clip_props::Setting;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Loop.wav");
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), 48_000, &[0.2; 48_000 * 8]).unwrap();
        let (mut app, mut c) = studio();
        crate::prefs::set_check(&crate::inspector::OPEN, false);
        app.act(Action::NewTrackNone);
        app.paint(&mut c, None);
        let clip = pl::drop_audio_clip(&mut app.state, &path.to_string_lossy(), 0, 0).unwrap();
        app.paint(&mut c, None);
        let of = |app: &App, action: Action| app.hits.iter().rev().find(|h| h.action == action).map(|h| h.rect);
        let double = |app: &mut App, c: &mut Canvas, alt: bool| {
            let grid = app.pl_grid().unwrap();
            let g = pl::PGeom::new(&app.state, grid);
            app.alt = alt;
            app.state.playlist.last_clip = None;
            for _ in 0..2 { click(app, grid.x + 60.0, g.y_of(0) + 40.0); }
            app.alt = false;
            app.paint(c, None);
        };
        double(&mut app, &mut c, false);
        assert!(app.state.pending_open.take().is_some() && of(&app, Action::ClipMuted).is_none());
        double(&mut app, &mut c, true);
        assert!(app.state.pending_open.is_none() && crate::inspector::shown(&app.state));
        for setting in Setting::ALL { assert!(of(&app, Action::ClipSetting(setting)).is_some(), "{setting:?}"); }
        let now = |app: &App| pl::clips(&app.state)[clip].clone();
        let pull = |app: &mut App, setting: Setting, px: f32| {
            let r = of(app, Action::ClipSetting(setting)).unwrap();
            app.state.playlist.last_setting = None;
            app.mouse_move(r.cx(), r.cy());
            app.mouse_down();
            for step in 1..=4 { app.mouse_move(r.cx() + px * step as f32 / 4.0, r.cy()); }
            app.mouse_up();
        };
        // Each a drag and one step back.
        for (setting, px, said) in [(Setting::Gain, 40.0, "+6.0 dB"), (Setting::Pitch, -30.0, "-5"), (Setting::Fine, 25.0, "+25"),
            (Setting::FadeIn, 80.0, "500 ms"), (Setting::FadeOut, 80.0, "500 ms")] {
            let before = now(&app);
            pull(&mut app, setting, px);
            assert_eq!(setting.text(&now(&app)), said);
            assert_eq!(crate::history::undo(&mut app.state).as_deref(), Some(crate::clip_props::SETTINGS_STEP));
            assert_eq!(now(&app), before, "{setting:?}");
            crate::history::redo(&mut app.state).unwrap();
        }
        pull(&mut app, Setting::Pan, -50.0);
        assert_eq!(now(&app).clip_pan(), -0.5);
        app.paint(&mut c, None);
        shot(&c, "clip");
        // A press alone changes nothing, two put it back.
        let (done, r) = (app.state.history.done(), of(&app, Action::ClipSetting(Setting::Gain)).unwrap());
        app.state.playlist.last_setting = None;
        click(&mut app, r.cx(), r.cy());
        assert_eq!((app.state.history.done(), Setting::Gain.text(&now(&app)).as_str()), (done, "+6.0 dB"));
        click(&mut app, r.cx(), r.cy());
        assert_eq!(Setting::Gain.text(&now(&app)), "0.0 dB");
        // The fades meet, they do not cross.
        pull(&mut app, Setting::FadeIn, 900.0);
        let (c1, room) = (now(&app), crate::clip_props::room(&app.state, &now(&app)));
        assert!((Setting::FadeIn.of(&c1) + Setting::FadeOut.of(&c1) - room).abs() < 1.0);
        for (action, on) in [(Action::ClipMuted, true), (Action::ClipMuted, false), (Action::ClipReversed, true)] {
            let r = of(&app, action.clone()).unwrap();
            click(&mut app, r.cx(), r.cy());
            assert_eq!(if action == Action::ClipMuted { now(&app).muted } else { now(&app).reversed() }, on);
        }
        // Under a pattern's name there is nothing of the kind, and a locked track keeps its clip.
        app.paint(&mut c, None);
        pl::arr_mut(&mut app.state).tracks[0].locked = true;
        let before = now(&app);
        pull(&mut app, Setting::Gain, 40.0);
        assert_eq!(now(&app), before);
        pl::arr_mut(&mut app.state).tracks[0].locked = false;
        pl::arr_mut(&mut app.state).clips.push(Clip::new(0, 384, 1, ClipSource::Pattern(1)));
        app.state.playlist.sel = vec![clip + 1];
        app.paint(&mut c, None);
        assert!(of(&app, Action::ClipMuted).is_none());
        // Its name folds them away.
        app.state.playlist.sel = vec![clip];
        app.paint(&mut c, None);
        let r = of(&app, Action::InspectRegion(clip)).unwrap();
        click(&mut app, r.cx(), r.cy());
        app.paint(&mut c, None);
        assert!(of(&app, Action::ClipMuted).is_none() && app.state.playlist.popup.is_none());
    }

    #[test]
    fn drums_begin_with_a_pattern_in_the_song_and_the_step_sequencer() {
        let (mut app, mut c) = studio();
        app.act(Action::NewTrack(Kind::Drums));
        app.paint(&mut c, None);
        assert_eq!(pl::track_count(&app.state), 1);
        let bar = app.state.project.bar_ticks();
        let clips = pl::clips(&app.state);
        assert_eq!(clips.len(), 4);
        for (i, clip) in clips.iter().enumerate() {
            assert!(matches!(clip.source, ClipSource::Pattern(n) if n == app.state.pattern));
            assert_eq!((clip.track, clip.position, clip.length), (0, i as u32 * bar, bar));
        }
        // The engine plays every bar without silent gaps.
        let plays = os_engine::engine::arrangement_pattern_plays(&app.state.project);
        assert_eq!(plays.len(), 4);
        for i in 0..4u32 {
            let tick = f64::from(i * bar + bar / 2);
            assert_eq!(os_engine::engine::arrangement_pattern_tick(&app.state.project, app.state.pattern, tick), Some(f64::from(bar / 2)));
        }
        assert_eq!(crate::dock::editor(&app.state), Some(Win::ChannelRack));
        assert!(app.state.song_mode);
        // The step sequencer exposes kick, snare and hat pad rows for ML Drums.
        for (key, step) in [(36, 0), (36, 4), (36, 8), (36, 12), (37, 4), (37, 12), (38, 2), (38, 6), (38, 10), (38, 14)] {
            assert!(app.hits.iter().any(|h| h.action == Action::PadStep(0, key, step)), "missing pad {key} step {step}");
            app.act(Action::PadStep(0, key, step));
        }
        app.paint(&mut c, None);
        if let Ok(out) = std::env::var("AQUILA_P2_SHOT") {
            let _ = std::fs::create_dir_all(&out);
            c.pixmap.save_png(std::path::Path::new(&out).join("drums.png")).unwrap();
        }
        let ps = crate::rack::per_step(&app.state);
        let pat = app.state.project.pattern(app.state.pattern).unwrap();
        assert!(pat.notes.iter().any(|n| n.key == 36 && n.position == 0));
        assert!(pat.notes.iter().any(|n| n.key == 37 && n.position == 4 * ps));
        assert!(pat.notes.iter().any(|n| n.key == 38 && n.position == 2 * ps));
        assert!(app.hits.iter().any(|h| h.action == Action::PadStep(0, 36, 0)), "pad rows stay visible after adding steps");
        assert!(app.hits.iter().any(|h| h.action == Action::PadStep(0, 37, 0)));
        assert!(app.hits.iter().any(|h| h.action == Action::PadStep(0, 38, 0)));
        // Non-core drum notes fall back cleanly to the single preview row instead of hiding notes.
        let mut tom = os_model::Note::step(0, 0);
        tom.key = 41;
        let pattern = app.state.pattern;
        crate::patterns::pat_mut(&mut app.state, pattern).notes.push(tom);
        app.paint(&mut c, None);
        assert!(!app.hits.iter().any(|h| matches!(h.action, Action::PadStep(..))));
        // Its colour goes with it, and Play does not record by itself.
        let color = pl::track_info(&app.state, 0).unwrap().color;
        assert!(color.is_some() && app.state.project.pattern(app.state.pattern).unwrap().color == color);
        assert!(!app.state.rec.armed);
        assert!(!empty(&app.state));
    }

    /// The step sequencer shows Kick, Snare and Hat under one another, and a click on step `step` of each gives its pad
    /// a note there.
    fn click_pads(app: &mut App, c: &mut Canvas, step: u32, when: &str) {
        app.state.raise(Win::ChannelRack);
        app.paint(c, None);
        let rows = crate::rack::DRUM_PADS.map(|(key, name)| {
            let hit = app.hits.iter().rev().find(|h| h.action == Action::PadStep(0, key, step));
            hit.unwrap_or_else(|| panic!("{name} has no row {when}")).rect
        });
        assert!(rows[0].bottom() <= rows[1].y && rows[1].bottom() <= rows[2].y, "{when}: {rows:?}");
        for ((key, name), r) in crate::rack::DRUM_PADS.into_iter().zip(rows) {
            app.mouse_move(r.cx(), r.cy());
            app.mouse_down();
            app.mouse_up();
            app.paint(c, None);
            let at = step * crate::rack::per_step(&app.state);
            let notes = &app.state.project.pattern(app.state.pattern).unwrap().notes;
            assert!(notes.iter().any(|n| (n.key, n.position) == (key, at)), "{name} takes no step {when}: {notes:?}");
        }
    }

    /// The Drums card's kit in a new song, with the first step of each pad on, saved from the window as `song`.
    fn saved_drums(song: &std::path::Path) -> (App, Canvas) {
        let (mut app, mut c) = studio();
        app.act(Action::NewTrack(Kind::Drums));
        let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !app.plugins.hosted.contains_key(&0) {
            app.tick();
            app.plugin_tick();
            assert!(std::time::Instant::now() < until, "{:?}", app.state.message);
        }
        click_pads(&mut app, &mut c, 0, "in a new song");
        app.save_to(song.to_path_buf());
        assert!(app.state.message.as_deref().is_some_and(|m| m.starts_with("Saved")), "{:?}", app.state.message);
        (app, c)
    }

    /// A save puts ML Drums in the wrapper, and the open song takes what the file holds: its channel no longer says "ML
    /// Drums" by itself.
    #[test]
    fn saving_a_song_leaves_the_drum_kits_rows() {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, mut c) = saved_drums(&dir.path().join("Beat.lmn"));
        click_pads(&mut app, &mut c, 1, "after the save");
    }

    /// Whoever saved it: the window, or a session without one (`--serve`), which does not write the kit's CLAP id.
    #[test]
    fn a_song_opened_again_has_the_drum_kits_rows() {
        let dir = tempfile::tempdir().unwrap();
        let [window, served] = ["Window.lmn", "Served.lmn"].map(|name| dir.path().join(name));
        saved_drums(&window);
        let transport = os_session::transport::Transport::new(None);
        let mut s = crate::session::Session::new(crate::app::test_project(), transport, crate::settings_file::store());
        s.plugins = crate::plugins::Plugins::builtins();
        crate::project_io::open_headless(&mut s, &window).unwrap();
        for _ in 0..2000 {
            crate::control::server::serve_tick(&mut s);
            if s.loading.is_none() { break; }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(s.plugins.hosted.contains_key(&0), "the kit plays without a window");
        crate::project_io::save(&mut s, &served).0.unwrap();
        for (song, when) in [(window, "in a song the window saved"), (served, "in a song saved without a window")] {
            let (mut app, mut c) = studio();
            app.open(song);
            app.sync_wrapped();
            assert_eq!(app.plugins.descriptor(0).map(|d| d.name).as_deref(), Some("ML Drums"), "{when}");
            let notes = app.state.project.pattern(app.state.pattern).unwrap().notes.iter();
            let steps: Vec<_> = notes.map(|n| (n.key, n.position)).collect();
            assert_eq!(steps, [(36, 0), (37, 0), (38, 0)], "{when}");
            click_pads(&mut app, &mut c, 1, when);
        }
    }

    /// The first instrument of a song that began with none goes with its undo, channel and plug-in too.
    #[test]
    fn undoing_the_first_instrument_leaves_an_empty_song() {
        let (mut app, _) = studio();
        let hosted = |app: &mut App, wanted: bool| {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while app.plugins.hosted.contains_key(&0) != wanted {
                app.tick();
                app.plugin_tick();
                assert!(std::time::Instant::now() < until, "{:?}", app.state.message);
            }
        };
        for _ in 0..2 {
            app.act(Action::NewTrack(Kind::Drums));
            assert_eq!(app.state.project.channels.len(), 1);
            hosted(&mut app, true);
            crate::history::undo(&mut app.state).unwrap();
            assert_eq!((app.state.project.channels.len(), pl::track_count(&app.state)), (0, 0));
            hosted(&mut app, false);
        }
    }

    #[test]
    fn a_track_to_record_has_its_own_channel() {
        let (mut app, _) = studio();
        let before = crate::mixer::inserts(&app.state);
        app.act(Action::NewTrack(Kind::Record));
        assert_eq!(crate::mixer::inserts(&app.state), before + 1);
        let n = crate::playlist_tracks::owner(&app.state, 0).expect("a channel");
        assert_eq!(crate::mixer::name(&app.state, n), "Audio 1");
        assert!(app.state.playlist.popup.is_some(), "its input is asked for");
        // One step back takes all of it away again.
        crate::history::undo(&mut app.state).unwrap();
        assert_eq!((crate::mixer::inserts(&app.state), pl::track_count(&app.state)), (before, 0));
        crate::history::redo(&mut app.state).unwrap();
        assert_eq!((crate::mixer::inserts(&app.state), pl::track_name(&app.state, 0).as_str()), (before + 1, "Audio 1"));
    }

    #[test]
    fn a_track_like_an_instruments_has_an_instrument_of_its_own() {
        let (mut app, _) = studio();
        app.act(Action::NewTrack(Kind::Drums));
        let first = crate::playlist_tracks::header_instrument(&app.state, 0).unwrap();
        let clips = pl::clips(&app.state).len();
        // Before the instrument is there it cannot be copied, and no empty track is left behind.
        app.act(Action::PlDuplicateTrack);
        assert_eq!((pl::track_count(&app.state), app.state.playlist.track), (1, 0));
        let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !app.plugins.hosted.contains_key(&first) {
            app.tick();
            app.plugin_tick();
            assert!(std::time::Instant::now() < until, "{:?}", app.state.message);
        }
        app.act(Action::PlDuplicateTrack);
        assert_eq!(pl::track_count(&app.state), 2, "{:?}", app.state.message);
        let second = crate::playlist_tracks::header_instrument(&app.state, 1).unwrap_or_else(|| panic!("{:?} {:?}", app.state.message, app.state.project.instrument_lanes));
        assert!(second != first && crate::playlist_tracks::header_instrument(&app.state, 0) == Some(first));
        let lanes = &app.state.project.instrument_lanes;
        assert!(lanes.iter().any(|l| l.2 == 1 && !lanes.iter().any(|o| o.2 == 0 && o.3 == l.3)), "with a pattern of its own: {lanes:?}");
        assert_eq!((pl::clips(&app.state).len(), app.state.playlist.track), (clips, 1));
        crate::history::undo(&mut app.state).unwrap();
        assert_eq!(pl::track_count(&app.state), 1);
    }

    #[test]
    fn duplicating_a_track_while_recording_keeps_the_take() {
        let (mut app, _) = studio();
        app.act(Action::NewTrack(Kind::Drums));
        let first = crate::playlist_tracks::header_instrument(&app.state, 0).unwrap();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while !app.plugins.hosted.contains_key(&first) {
            app.tick();
            app.plugin_tick();
            assert!(std::time::Instant::now() < until, "{:?}", app.state.message);
        }
        app.state.rec.armed = true;
        app.transport.pretend_at(10., true);
        app.record_down_with(crate::step_edit::Src::Midi(60), 60, 100, crate::record::Extra::default());
        app.transport.pretend_at(60., true);
        app.record_up_with(crate::step_edit::Src::Midi(60), None);
        let pattern = app.state.pattern;
        let notes = app.state.project.pattern(pattern).unwrap().notes.len();
        assert_eq!(notes, 1);
        app.act(Action::PlDuplicateTrack);
        assert_eq!(app.state.project.pattern(pattern).unwrap().notes.len(), 1);
        assert_eq!(app.state.history.newest_done(), Some(crate::record::RECORDED));
        assert_eq!((pl::track_count(&app.state), app.state.playlist.track), (1, 0));
    }

    #[test]
    fn an_unreadable_midi_file_adds_no_track() {
        let (mut app, _) = studio();
        let before = (pl::track_count(&app.state), app.state.history.done());
        let dir = tempfile::tempdir().unwrap();
        let empty_track = b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk\0\0\0\x04\0\xff\x2f\0";
        for (name, bytes) in [("empty.mid", &empty_track[..]), ("bad.mid", b"not midi bytes")] {
            app.state.dialogs.clear();
            let path = dir.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            file(&mut app, path);
            assert_eq!((pl::track_count(&app.state), app.state.history.done()), before, "{name}");
            assert!(!app.state.dialogs.is_empty(), "{name}");
        }
    }

    #[test]
    fn a_midi_file_makes_a_track_wherever_the_pointer_is() {
        let (mut app, mut c) = studio();
        app.act(Action::NewTrack(Kind::Drums));
        app.paint(&mut c, None);
        let bar = app.state.project.bar_ticks();
        app.state.playlist.pos = 2 * bar;
        let before = pl::clips(&app.state).to_vec();
        // Over the first track's clip.
        let r = pl::PGeom::new(&app.state, app.pl_grid().unwrap()).clip_rect(&before[0]);
        app.mouse = (r.cx(), r.cy());
        let mut track = vec![0, 0x90, 60, 100, 96, 0x80, 60, 0, 0, 0xff, 0x2f, 0];
        let mut midi = b"MThd\0\0\0\x06\0\0\0\x01\0\x60MTrk".to_vec();
        midi.extend((track.len() as u32).to_be_bytes());
        midi.append(&mut track);
        let path = std::env::temp_dir().join(format!("aquila-track-{}.mid", std::process::id()));
        std::fs::write(&path, midi).unwrap();
        file(&mut app, path.clone());
        let clips = pl::clips(&app.state);
        assert_eq!(clips.len(), before.len() + 1, "{:?}", app.state.message);
        let new = clips.last().unwrap();
        assert_eq!((new.track, new.position, &clips[..before.len()] == &before[..]), (1, 2 * bar, true));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn split_song_detects_tempo_and_key_fits_clip_and_opens_practice_stems() {
        let (mut app, _) = studio();
        let old_tempo = app.state.tempo;
        let old_harmony = app.state.project.harmony;
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("Practice.wav");
        let rate = 44100u32;
        let secs = 8.0f64;
        let frames = (secs * f64::from(rate)) as usize;
        // 120 BPM pulsed A minor progression (Am -> F -> Em -> Am) so tempo and key profiles are unambiguous.
        let chords: [[f64; 3]; 4] = [
            [220.0, 261.63, 329.63],
            [174.61, 220.0, 261.63],
            [164.81, 246.94, 329.63],
            [220.0, 261.63, 329.63],
        ];
        let mut samples = Vec::with_capacity(frames);
        for i in 0..frames {
            let t = i as f64 / f64::from(rate);
            let beat = (t * 2.0) as usize;
            let chord = chords[(beat / 4) % chords.len()];
            let beat_pos = (t * 2.0).fract();
            let env = (-beat_pos * 5.0).exp();
            let wave = chord.iter().map(|&f| (std::f64::consts::TAU * f * t).sin()).sum::<f64>()
                + (std::f64::consts::TAU * (chord[0] * 0.5) * t).sin() * 0.7;
            samples.push((wave * 0.14 * env) as f32);
        }
        let sample = tesla::sample::Sample::from_channels(rate, vec![samples], tesla::sample::Format::Float32);
        std::fs::write(&wav, tesla::wav::write(&sample, tesla::wav::Depth::Own)).unwrap();

        split_song(&mut app, wav);
        assert!(app.state.song_mode);
        assert!((app.state.tempo - 120.0).abs() < 1.5, "tempo={}", app.state.tempo);
        let clip = &pl::clips(&app.state)[0];
        let ClipSource::Channel(ch_id) = clip.source else { panic!("expected audio clip") };
        let ch = app.state.project.channel(ch_id).unwrap();
        assert_eq!(ch.sound.stretch[3], os_model::stretch_mode::STRETCH_PRO as u32);
        assert!(ch.sound.stretch_time().is_some_and(|b| b > 0.0));
        // Key detected as A minor (root 9, scale 73 = Minor Natural) or relative C major (0, 67).
        assert_eq!(app.state.project.harmony, Some((9, 73, 0)));
        assert!(matches!(
            &app.state.dialogs.last().unwrap().body,
            crate::dialog::Body::Stems(form) if (form.clip, form.options) == (0, crate::stem_separation::practice_options())
        ));
        crate::history::undo(&mut app.state).unwrap();
        assert_eq!(pl::track_count(&app.state), 0);
        assert!((app.state.tempo - old_tempo).abs() < 1e-6);
        assert_eq!(app.state.project.harmony, old_harmony);
        // Distinct stem colours in Studio mode.
        assert_ne!(crate::stem_separation::stem_color(os_stems::Stem::Vocals), crate::stem_separation::stem_color(os_stems::Stem::Drums));
        assert_ne!(crate::stem_separation::stem_color(os_stems::Stem::Bass), crate::stem_separation::stem_color(os_stems::Stem::Other));
    }

    #[test]
    fn split_song_aligns_delayed_first_beat_onto_the_metronome_beat_grid() {
        let (mut app, _) = studio();
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("Pickup.wav");
        let rate = 44100u32;
        let secs = 6.0f64;
        let delay = 0.25f64; // half a beat at 120 BPM
        let frames = (secs * f64::from(rate)) as usize;
        let mut samples = vec![0.0f32; frames];
        for i in 0..frames {
            let t = i as f64 / f64::from(rate) - delay;
            if t < 0.0 { continue; }
            let env = (-(t * 2.0).fract() * 14.0).exp();
            samples[i] = ((std::f64::consts::TAU * 220.0 * t).sin() * 0.6 * env) as f32;
        }
        let sample = tesla::sample::Sample::from_channels(rate, vec![samples], tesla::sample::Format::Float32);
        std::fs::write(&wav, tesla::wav::write(&sample, tesla::wav::Depth::Own)).unwrap();

        split_song(&mut app, wav);
        let clip = &pl::clips(&app.state)[0];
        let beat_ticks = f64::from(app.state.project.beat_ticks().max(1));
        let ppq = f64::from(app.state.project.ppq.max(1));
        let first_beat_tick = f64::from(clip.position) + delay * app.state.tempo / 60.0 * ppq;
        let rem = first_beat_tick % beat_ticks;
        assert!(clip.position > 0, "delayed first beat shifts clip forward onto a beat");
        assert!(rem < 2.0 || (beat_ticks - rem) < 2.0, "first beat tick {first_beat_tick} off beat {beat_ticks}");
        assert_eq!(app.state.playlist.pos, 0);
    }

    use os_host::{Descriptor, Library, Plugin, SharedPlugin};
    use std::ffi::c_void;
    use std::path::Path;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    struct SlowSynth {
        desc: Descriptor,
        phase: f32,
        amp: f32,
        active: bool,
        warm_sleep_ms: u64,
        blocks: u32,
    }
    impl os_engine::Instrument for SlowSynth {
        fn note_on(&mut self, _: u32, _: u8, vel: f32) {
            self.active = true;
            self.amp = vel.max(0.5);
        }
        fn note_off(&mut self, _: u32, _: u8) {
            self.active = false;
        }
        fn process(&mut self, rate: u32, l: &mut [f32], r: &mut [f32]) {
            self.blocks += 1;
            if self.blocks == 1 && self.warm_sleep_ms > 0 {
                std::thread::sleep(Duration::from_millis(self.warm_sleep_ms));
            }
            for i in 0..l.len() {
                if !self.active && self.amp < 1e-6 {
                    l[i] = 0.0;
                    r[i] = 0.0;
                    continue;
                }
                self.phase = (self.phase + 440.0 / rate as f32) % 1.0;
                let s = (self.phase * std::f32::consts::TAU).sin() * self.amp * 0.4;
                if !self.active {
                    self.amp *= 0.99;
                }
                l[i] = s;
                r[i] = s;
            }
        }
        fn parallel_processing(&self) -> bool { true }
    }
    impl os_engine::HostedEffect for SlowSynth {
        fn process_fx(&mut self, _: u32, _: &mut [f32], _: &mut [f32]) {}
    }
    impl Plugin for SlowSynth {
        fn desc(&self) -> &Descriptor { &self.desc }
        fn activate(&mut self, _: u32) -> bool { true }
        fn idle(&mut self) {}
        fn has_editor(&self) -> bool { false }
        fn editor_open(&self) -> bool { false }
        fn open_editor(&mut self, _: *mut c_void, _: f32) -> Result<(u32, u32), String> { Err("no ui".into()) }
        fn editor_size(&self) -> Option<(u32, u32)> { None }
        fn close_editor(&mut self) {}
        fn save_state(&self) -> Option<Vec<u8>> { Some(vec![]) }
        fn load_state(&mut self, _: &[u8]) -> bool { true }
    }
    struct SlowLib { desc: Descriptor, create_ms: u64, warm_ms: u64 }
    impl Library for SlowLib {
        fn path(&self) -> &Path { &self.desc.path }
        fn plugins(&self) -> &[Descriptor] { std::slice::from_ref(&self.desc) }
        fn create(self: Arc<Self>, _: &str) -> Result<SharedPlugin, String> {
            if self.create_ms > 0 {
                std::thread::sleep(Duration::from_millis(self.create_ms));
            }
            Ok(Arc::new(Mutex::new(SlowSynth {
                desc: self.desc.clone(),
                phase: 0.0,
                amp: 0.0,
                active: false,
                warm_sleep_ms: self.warm_ms,
                blocks: 0,
            })))
        }
    }
    fn slow_available(id: &str, name: &str, create_ms: u64, warm_ms: u64) -> crate::plugins::Available {
        let desc = Descriptor {
            format: os_host::Format::Vst3,
            id: id.into(),
            name: name.into(),
            vendor: "Test".into(),
            version: "1.0".into(),
            features: vec!["Instrument".into()],
            kind: os_host::Kind::Instrument,
            path: format!("{id}.vst3").into(),
        };
        crate::plugins::Available { desc: desc.clone(), lib: Arc::new(SlowLib { desc, create_ms, warm_ms }) }
    }

    /// A slow external plug-in is made on the UI thread: the frame with "Loading <name>…" at the bottom must be painted
    /// and presented before that call blocks, and the shell may tick again before it paints.
    #[test]
    fn slow_plugin_shows_loading_frame_before_blocking_on_the_main_thread() {
        let (mut app, mut canvas) = studio();
        let index = app.plugins.available.len();
        app.plugins.available.push(slow_available("test-slow-frame", "Slow Frame Synth", 300, 0));
        crate::playlist_tracks::insert_with_pattern(&mut app, index, 0);
        app.tick();
        assert_eq!(app.state.message.as_deref(), Some("Loading Slow Frame Synth…"));
        assert_eq!(app.hint.as_ref(), "Loading Slow Frame Synth…");
        // A second tick before the paint must not block on the slow create.
        let started = Instant::now();
        app.tick();
        assert!(
            started.elapsed() < Duration::from_millis(150),
            "main thread blocked before painting the Loading frame: {} ms",
            started.elapsed().as_millis()
        );
        assert!(app.state.session.plugins.hosted.is_empty(), "plug-in was hosted before its Loading frame was painted");
        // Paint the frame, then the next tick may host the plug-in.
        app.paint(&mut canvas, None);
        assert_eq!(app.state.message.as_deref(), Some("Loading Slow Frame Synth…"));
        app.tick();
        assert!(!app.state.session.plugins.hosted.is_empty(), "plug-in was not hosted after the Loading frame was painted");
    }

    #[test]
    fn slow_instrument_add_measures_ui_stall_and_stopped_silence() {
        let make_avail = slow_available;

        // 6a: Measure UI thread stall breakdown for slow fake plugin (3 s create, and separately 2.5 s warm_up) + real ML Analog.
        let mut pl_bench = crate::plugins::Plugins::builtins();
        pl_bench.set_rate(48_000);
        let b_ai = pl_bench.available.iter().position(|p| p.desc.name == "ML Analog").unwrap();
        let b_slow_idx = pl_bench.available.len();
        pl_bench.available.push(make_avail("test-slow-bench-c", "Slow Create 3s", 3000, 0));
        let b_warm_idx = pl_bench.available.len();
        pl_bench.available.push(make_avail("test-slow-bench-w", "Slow Warm 2.5s", 0, 2500));

        let t = Instant::now();
        pl_bench.create(0, b_ai).unwrap();
        eprintln!("[6a] breakdown ML Analog create(): {:.2} ms", t.elapsed().as_secs_f64() * 1000.0);

        let t = Instant::now();
        pl_bench.create(1, b_slow_idx).unwrap();
        eprintln!("[6a] breakdown Slow Create 3s create(): {:.2} ms (includes Library::create + activate + warm_up)", t.elapsed().as_secs_f64() * 1000.0);

        let t = Instant::now();
        pl_bench.create(2, b_warm_idx).unwrap();
        let warm_stall_ms = t.elapsed().as_secs_f64() * 1000.0;
        eprintln!("[6a] breakdown Slow Warm 2.5s create(): {warm_stall_ms:.2} ms (should be capped by WARMS_UP=2000ms)");

        let (mut app, mut canvas) = studio();
        let analog_idx = app.plugins.available.iter().position(|p| p.desc.name == "ML Analog").unwrap();
        let slow_idx = app.plugins.available.len();
        app.plugins.available.push(make_avail("test-slow-3s", "Slow 3s Synth", 3000, 0));

        // Real built-in ML Analog (track 0)
        crate::playlist_tracks::insert_with_pattern(&mut app, analog_idx, 0);
        let t0 = Instant::now();
        app.tick();
        let analog_tick_ms = t0.elapsed().as_secs_f64() * 1000.0;
        eprintln!("[6a] ML Analog add+tick UI stall: {analog_tick_ms:.2} ms (pending={:?})", app.state.session.pending_plugin);

        // Slow fake VST3 (3000 ms in Library::create) via App::tick()
        crate::playlist_tracks::insert_with_pattern(&mut app, slow_idx, 1);
        let t1 = Instant::now();
        app.tick(); // slow_to_load message first
        let slow_msg_ms = t1.elapsed().as_secs_f64() * 1000.0;
        app.paint(&mut canvas, None); // the Loading frame is drawn and presented before the blocking create
        let t2 = Instant::now();
        app.tick(); // actual plugins.create() on UI thread
        let slow_create_ms = t2.elapsed().as_secs_f64() * 1000.0;
        let t3 = Instant::now();
        app.transport.set_instruments(app.state.session.plugins.instruments());
        let set_inst_ms = t3.elapsed().as_secs_f64() * 1000.0;
        eprintln!(
            "[6a] Slow 3s VST3 tick1 (msg): {slow_msg_ms:.2} ms, tick2 (create+warm_up+set_instruments+open): {slow_create_ms:.2} ms, set_instruments alone: {set_inst_ms:.2} ms (pending={:?})",
            app.state.session.pending_plugin
        );

        // 6b: Two already-loaded instruments played then silenced while song is stopped.
        let rate = 48_000u32;
        let mut proj = crate::app::test_project();
        proj.channels.truncate(2);
        for pat in &mut proj.patterns { pat.notes.clear(); }
        let mut lib = os_engine::SampleLibrary::default();
        let mut pl = crate::plugins::Plugins::builtins();
        let ai = pl.available.iter().position(|p| p.desc.name == "ML Analog").unwrap();
        pl.set_rate(rate);
        pl.create(0, ai).unwrap();
        pl.create(1, ai).unwrap();
        let slow_avail_idx = pl.available.len();
        pl.available.push(make_avail("test-slow-6b", "Slow 6b Synth", 300, 0));

        let mut eng = os_engine::Engine::with_instruments(&proj, &mut lib, rate, os_engine::PlayMode::Pattern(1), &pl.instruments());
        eng.clear_schedule();
        eng.set_awake(true);
        let mut buf = [0.0f32; 512];
        eng.note_on(0, 60, 100);
        eng.note_on(1, 64, 100);
        for _ in 0..20 {
            eng.process(&mut buf);
        }
        let loud_peak = buf.iter().fold(0.0f32, |m, &x| m.max(x.abs()));
        eng.note_off(0, 60);
        eng.note_off(1, 64);
        let mut tail_peak = 1.0f32;
        for _ in 0..1200 {
            eng.process(&mut buf);
            tail_peak = buf.iter().fold(0.0f32, |m, &x| m.max(x.abs()));
            if tail_peak < 3.162e-6 { break; }
        }
        eprintln!("[6b] ML Analog x2 loud={loud_peak:.3}, tail before add: peak={tail_peak:.8} ({:.1} dB)", 20.0 * tail_peak.max(1e-12).log10());

        // Add 3rd instrument and swap engine via continue_from (exact Transport::swap path while stopped).
        let mut ch2 = proj.channels[0].clone();
        ch2.index = 2;
        proj.channels.push(ch2);
        pl.create(2, slow_avail_idx).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        let mut eng2 = os_engine::Engine::with_instruments(&proj, &mut lib, rate, os_engine::PlayMode::Pattern(1), &pl.instruments());
        eng2.clear_schedule();
        eng2.continue_from(&mut eng);
        let mut max_peak = 0.0f32;
        let mut max_jump = 0.0f32;
        let mut prev = 0.0f32;
        for b in 0..40 {
            eng2.process(&mut buf);
            for &s in &buf {
                max_peak = max_peak.max(s.abs());
                max_jump = max_jump.max((s - prev).abs());
                prev = s;
            }
            if b == 0 {
                let b0 = buf.iter().fold(0.0f32, |m, &x| m.max(x.abs()));
                eprintln!("[6b] live stopped first block after swap: peak={b0:.8} ({:.1} dB)", 20.0 * b0.max(1e-12).log10());
            }
        }
        eprintln!(
            "[6b] live stopped after add (40 blocks): max_peak={max_peak:.8} ({:.1} dB), max_jump={max_jump:.8}",
            20.0 * max_peak.max(1e-12).log10()
        );
        // Case 2: fake SlowSynth x2 (resembling third-party VST3) played, silenced, swapped with 3rd slow plugin.
        let mut pl_f = crate::plugins::Plugins::builtins();
        pl_f.set_rate(rate);
        let fi = pl_f.available.len();
        pl_f.available.push(make_avail("test-fake-6b-a", "Fake A", 0, 0));
        pl_f.available.push(make_avail("test-fake-6b-b", "Fake B", 0, 0));
        pl_f.available.push(make_avail("test-fake-6b-c", "Fake Slow C", 300, 0));
        pl_f.create(0, fi).unwrap();
        pl_f.create(1, fi + 1).unwrap();
        let mut proj_f = crate::app::test_project();
        proj_f.channels.truncate(2);
        for pat in &mut proj_f.patterns { pat.notes.clear(); }
        let mut eng_f = os_engine::Engine::with_instruments(&proj_f, &mut lib, rate, os_engine::PlayMode::Pattern(1), &pl_f.instruments());
        eng_f.clear_schedule();
        eng_f.set_awake(true);
        eng_f.note_on(0, 60, 100);
        eng_f.note_on(1, 64, 100);
        for _ in 0..10 { eng_f.process(&mut buf); }
        eng_f.note_off(0, 60);
        eng_f.note_off(1, 64);
        let mut f_tail = 1.0f32;
        for _ in 0..400 {
            eng_f.process(&mut buf);
            f_tail = buf.iter().fold(0.0f32, |m, &x| m.max(x.abs()));
            if f_tail < 3.162e-5 { break; }
        }
        let mut ch2f = proj_f.channels[0].clone();
        ch2f.index = 2;
        proj_f.channels.push(ch2f);
        pl_f.create(2, fi + 2).unwrap();
        let mut eng_f2 = os_engine::Engine::with_instruments(&proj_f, &mut lib, rate, os_engine::PlayMode::Pattern(1), &pl_f.instruments());
        eng_f2.clear_schedule();
        eng_f2.continue_from(&mut eng_f);
        let mut f_max = 0.0f32;
        for _ in 0..40 {
            eng_f2.process(&mut buf);
            for &s in &buf { f_max = f_max.max(s.abs()); }
        }
        eprintln!(
            "[6b] fake VST3 x2 tail={f_tail:.8} ({:.1} dB) -> after add: max_peak={f_max:.8} ({:.1} dB)",
            20.0 * f_tail.max(1e-12).log10(),
            20.0 * f_max.max(1e-12).log10()
        );
        // Case 3: song plays, pauses mid-note (release_instruments), then swaps with 3rd instrument.
        let mut proj_p = proj.clone();
        proj_p.patterns[0].notes.push(os_model::Note { key: 60, length: 960, ..os_model::Note::step(0, 0) });
        let mut eng_p = os_engine::Engine::with_instruments(&proj_p, &mut lib, rate, os_engine::PlayMode::Pattern(1), &pl.instruments());
        for _ in 0..20 {
            eng_p.process(&mut buf);
        }
        let playing_peak = buf.iter().fold(0.0f32, |m, &x| m.max(x.abs()));
        eng_p.release_instruments();
        for _ in 0..400 {
            eng_p.process(&mut buf);
            tail_peak = buf.iter().fold(0.0f32, |m, &x| m.max(x.abs()));
            if tail_peak < 3.162e-5 { break; }
        }
        let mut eng_p2 = os_engine::Engine::with_instruments(&proj_p, &mut lib, rate, os_engine::PlayMode::Pattern(1), &pl.instruments());
        eng_p2.continue_from(&mut eng_p);
        let mut p_max = 0.0f32;
        for _ in 0..40 {
            eng_p2.process(&mut buf);
            for &s in &buf { p_max = p_max.max(s.abs()); }
        }
        eprintln!(
            "[6b] paused-pattern (playing_peak={playing_peak:.3}, released_tail={tail_peak:.8}) after swap: max_peak={p_max:.8} ({:.1} dB)",
            20.0 * p_max.max(1e-12).log10()
        );
        // Case 4: Transport live stream directly (real audio callback path) — play, silence, then add 3rd slow instrument.
        let mut app_t = App::new(None);
        app_t.plugins = crate::plugins::Plugins::builtins();
        *app_t.state.session.project = proj.clone();
        app_t.state.session.project.channels.truncate(2);
        app_t.plugins.set_rate(rate);
        app_t.plugins.create(0, ai).unwrap();
        app_t.plugins.create(1, ai).unwrap();
        let t_slow = app_t.plugins.available.len();
        app_t.plugins.available.push(make_avail("test-slow-t", "Slow T", 300, 0));
        app_t.transport.set_instruments(app_t.plugins.instruments());
        app_t.sync_live();
        app_t.transport.listen(true);
        app_t.transport.note_on(0, 60, 100);
        app_t.transport.note_on(1, 64, 100);
        let note_wait = std::time::Instant::now();
        while note_wait.elapsed() < Duration::from_secs(2) {
            let (l, r) = app_t.transport.peaks();
            if l.max(r) > 1e-3 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(80));
        app_t.transport.note_off(0, 60);
        app_t.transport.note_off(1, 64);
        // On loaded CI runners, let the live audio thread finish rendering the release tail before swapping.
        let settle = std::time::Instant::now();
        let mut before_peak = app_t.transport.peaks().0.max(app_t.transport.peaks().1);
        let mut quiet = 0u8;
        while settle.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
            before_peak = app_t.transport.peaks().0.max(app_t.transport.peaks().1);
            if before_peak < 3.162e-5 {
                quiet = quiet.saturating_add(1);
                if settle.elapsed() >= Duration::from_millis(400) && quiet >= 2 {
                    break;
                }
            } else {
                quiet = 0;
            }
        }
        app_t.state.session.pending_plugin = None;
        let mut ch_t = app_t.state.session.project.channels[0].clone();
        ch_t.index = 2;
        app_t.state.session.project.channels.push(ch_t);
        app_t.plugins.create(2, t_slow).unwrap();
        app_t.transport.set_instruments(app_t.plugins.instruments());
        app_t.sync_live();
        let mut t_max = 0.0f32;
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(15));
            let (l, r) = app_t.transport.peaks();
            t_max = t_max.max(l).max(r);
        }
        eprintln!(
            "[6b] live Transport before={before_peak:.8} ({:.1} dB) -> after add: max_peak={t_max:.8} ({:.1} dB)",
            20.0 * before_peak.max(1e-12).log10(),
            20.0 * t_max.max(1e-12).log10()
        );
        assert!(max_peak < 3.162e-5, "[6b] stopped live output exceeded -90 dB: {max_peak}");
        assert!(f_max < 3.162e-5, "[6b] fake VST3 stopped live output exceeded -90 dB: {f_max}");
        assert!(p_max < 3.162e-5, "[6b] paused pattern output exceeded -90 dB: {p_max}");
        assert!(t_max < 3.162e-5, "[6b] live Transport output exceeded -90 dB: {t_max}");
        assert!(warm_stall_ms < 2250.0, "[6a] Hosted::new locked plugin after warm_up timeout, blocking UI for {warm_stall_ms:.1} ms");
    }
}
