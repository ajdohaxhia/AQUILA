// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Two helpers for recorded sound: filling the silences of a track with room tone, and finding the clips that will not
//! play as they look.

use os_model::audio_health::{audio_health, AudioInfo, Issue};
use os_model::room_tone::{fill_gaps, FillError, FillOptions};

use super::{arr_mut, clips, snapshot_as, track_info};
use crate::app::{App, State};
use crate::dialog::{spans, Answer, Kind, Msg, Then};

/// Fills the silences between the clips of clip `i`'s track with that clip, a stretch of plain room tone; a time
/// selection limits where. The new clips end up selected.
pub(super) fn fill(s: &mut State, i: usize) -> Option<String> {
    let tone = clips(s).get(i)?.clone();
    if track_info(s, tone.track).is_some_and(|track| track.locked || track.frozen.is_some()) {
        return Some("Unlock or unfreeze the track before filling its gaps".into());
    }
    let row: Vec<_> = clips(s).iter().filter(|clip| clip.track == tone.track).collect();
    let whole = row.iter().map(|clip| clip.position).min()?..row.iter().map(|clip| clip.end()).max()?;
    let range = s.project.playlist_loop.map_or(whole, |(from, to)| from..to);
    let found = if plays_plain(s, &tone) {
        fill_gaps(&s.project, &tone, clips(s), tone.track, range, s.tempo, FillOptions::default())
    } else {
        Err(FillError::InvalidTone)
    };
    match found {
        Ok(tiles) => {
            // A clip with effects needs an insert for each of its copies.
            if let Err(e) = crate::clip_effects::check_placements(s, tiles.iter().map(|clip| clip.source)) { return Some(e.into()); }
            snapshot_as(s, "Fill gaps with room tone");
            let first = clips(s).len();
            let added = tiles.len();
            arr_mut(s).clips.extend(tiles);
            s.playlist.sel = (first..first + added).collect();
            s.piano.dirty = true;
            Some(format!("Filled the gaps with {added} clips"))
        }
        Err(error) => Some(match error {
            FillError::NoGap | FillError::InvalidRange => "This track has no gap to fill",
            FillError::InvalidTone => "Room tone must be a plain audio clip, without stretching or a changed pitch",
            FillError::InvalidTiming => "The tempo changes in this passage: fill it one tempo at a time",
            FillError::TooManyClips => "This room tone is too short for the gaps: use a longer one",
        }.into()),
    }
}

/// Whether an audio clip plays as it was recorded: at its own speed and pitch, forwards.
fn plays_plain(s: &State, clip: &os_model::Clip) -> bool {
    let os_model::ClipSource::Channel(id) = clip.source else { return false };
    let Some(ch) = s.project.channel(id) else { return false };
    let (sound, own) = (&ch.sound, clip.props);
    sound.stretch_time().is_none() && sound.stretch[1] == 0 && sound.stretch[2] == 0 && ch.pitch_cents == 0
        && (own.semitones, own.cents, own.reverse) == (0, 0, false)
}

/// Lists the audio clips that are missing their sound or play past its end, and selects them.
pub(super) fn check(app: &mut App) -> Option<String> {
    let s = &app.state;
    let sound = |index: u16| {
        let path = s.project.channel(index)?.sample_path.as_deref()?;
        let sample = os_engine::sample::load_shared(std::path::Path::new(&crate::plugins::resolve_sample(path))).ok()?;
        Some(AudioInfo { sample_rate: sample.rate, channel_frames: vec![sample.frames()] })
    };
    let reports = audio_health(&s.project, s.tempo, sound);
    if reports.is_empty() {
        return Some("All audio clips are in order".into());
    }
    let current = s.project.arrangements.iter().position(|a| Some(a.number) == s.project.current_arrangement).unwrap_or(0);
    let mut lines = Vec::new();
    let mut found = Vec::new();
    for report in &reports {
        let name = report.clip.name.as_deref().map_or_else(|| super::source_name(s, report.clip.source), str::to_owned);
        let why = report.issues.iter().map(|issue| match issue {
            Issue::MissingAudio => "its file is missing",
            Issue::EmptyAudio => "its file is empty",
            Issue::UnevenChannels => "its two sides differ in length",
            Issue::SourceBounds => "it plays past the end of its file",
            Issue::InvalidClip => "its length is not valid",
        }).collect::<Vec<_>>().join(", ");
        lines.push(format!("{name}: {why}\n"));
        if report.arrangement_index == current {
            found.extend(clips(s).iter().position(|clip| std::ptr::eq(clip, report.clip)));
        }
    }
    let more = lines.len().saturating_sub(12);
    lines.truncate(12);
    if more > 0 {
        lines.push(format!("and {more} more"));
    }
    let parts: Vec<&str> = lines.iter().map(String::as_str).collect();
    let message = Msg::new(Kind::Warning, "Audio clips to check", spans(&parts), &[Answer::Ok], Then::Nothing);
    app.state.playlist.sel = found;
    app.show_msg(message);
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::playlist as pl;
    use os_model::{Clip, ClipSource};

    /// A two-second sound at 120 BPM (384 ticks), its clip at the start of row 0.
    fn song(name: &str) -> (App, std::path::PathBuf) {
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        app.state.tempo = 120.;
        let path = std::env::temp_dir().join(format!("aquila-audio-{name}-{}.wav", std::process::id()));
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), 48000, &[0.1; 192000]).unwrap();
        arr_mut(&mut app.state).clips.clear();
        pl::add_audio_clip(&mut app.state, &path.to_string_lossy(), 0, 0).unwrap();
        let fits = pl::audio_fits(&app.state).unwrap();
        pl::fit_clips(&mut (*app.state.session.project).arrangements, &fits);
        (app, path)
    }

    #[test]
    fn room_tone_fills_the_silences_of_its_track() {
        let (mut app, path) = song("tone");
        let s = &mut app.state;
        assert_eq!(fill(s, 0).as_deref(), Some("This track has no gap to fill"));
        let tone = clips(s)[0].clone();
        arr_mut(s).clips.push(Clip { position: 1536, ..tone.clone() });
        arr_mut(s).clips.push(Clip { position: 700, track: 1, ..tone });
        let steps = s.session.history.done();
        assert!(fill(s, 0).unwrap().starts_with("Filled the gaps with "));
        let mut row: Vec<_> = clips(s).iter().filter(|clip| clip.track == 0).map(|clip| (clip.position, clip.end())).collect();
        row.sort_unstable();
        assert!(row.len() > 3 && row.windows(2).all(|w| w[1].0 <= w[0].1), "no silence left: {row:?}");
        assert!(s.playlist.sel.iter().all(|&i| i >= 3) && s.session.history.done() == steps + 1);
        crate::history::undo(s).unwrap();
        assert_eq!(clips(s).len(), 3);
        std::fs::remove_file(path).unwrap();
    }

    /// A tone that plays faster, or one whose effects have no insert left for its copies, fills nothing.
    #[test]
    fn a_tone_that_cannot_be_laid_side_by_side_is_refused() {
        let (mut app, path) = song("refused");
        let s = &mut app.state;
        let tone = clips(s)[0].clone();
        arr_mut(s).clips.push(Clip { position: 1536, ..tone });
        let ClipSource::Channel(id) = clips(s)[0].source else { panic!() };
        let row = s.project.channels.iter().position(|ch| ch.index == id).unwrap();
        let plain = s.project.channels[row].sound;
        (*s.session.project).channels[row].sound.set_stretch_multiplier(0.8);
        assert!(fill(s, 0).unwrap().starts_with("Room tone must be a plain audio clip"));
        (*s.session.project).channels[row].sound = plain;
        arr_mut(s).clips[0].set_reversed(true);
        assert!(fill(s, 0).unwrap().starts_with("Room tone must be a plain audio clip"));
        arr_mut(s).clips[0].set_reversed(false);
        s.project.clip_fx_channels.push(id);
        for m in s.project.mixer.iter_mut() { m.name = Some("Taken".into()); }
        let steps = s.session.history.done();
        assert_eq!(fill(s, 0).as_deref(), Some("Clip Effects: add empty mixer inserts before duplicating more processed clips"));
        assert_eq!((clips(s).len(), s.session.history.done()), (2, steps));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn the_check_names_the_clips_that_will_not_sound_right() {
        let (mut app, path) = song("check");
        assert_eq!(check(&mut app).as_deref(), Some("All audio clips are in order"));
        let ClipSource::Channel(id) = clips(&app.state)[0].source else { panic!() };
        arr_mut(&mut app.state).clips[0].window = Some((1000., 5000.));
        assert_eq!(check(&mut app), None);
        assert_eq!(app.state.playlist.sel, [0]);
        let text = |app: &App| match &app.state.dialogs.last().unwrap().body { crate::dialog::Body::Msg(m) => m.plain(), _ => panic!() };
        assert!(text(&app).contains("plays past the end of its file"), "{}", text(&app));
        let row = app.state.project.channels.iter().position(|ch| ch.index == id).unwrap();
        (*app.state.session.project).channels[row].sample_path = Some("/nowhere/lost.wav".into());
        app.state.dialogs.clear();
        assert_eq!(check(&mut app), None);
        assert!(text(&app).contains("its file is missing"), "{}", text(&app));
        std::fs::remove_file(path).unwrap();
    }
}
