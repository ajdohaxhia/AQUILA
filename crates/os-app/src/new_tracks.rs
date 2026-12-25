// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! What a new track is. A song without tracks offers the kinds in the middle of the arrangement, and the + over the
//! tracks' heads offers them on a sheet. Each kind leaves the track ready: an instrument with a pattern that already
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
pub enum Kind { Instrument, Record, Drums, File }

const KINDS: [(Kind, &str, Picture, Color); 4] = [
    (Kind::Instrument, "Instrument", Picture::Keys, Color::rgb(0x4fae6a)),
    (Kind::Record, "Record", Picture::Voice, Color::rgb(0x4a86e0)),
    (Kind::Drums, "Drums", Picture::Drum, Color::rgb(0xe0a63a)),
    (Kind::File, "Audio file", Picture::Audio, Color::rgb(0x9a6ce0)),
];

/// Whether the arrangement holds nothing yet.
pub(crate) fn empty(s: &State) -> bool {
    pl::track_count(s) == 0 && pl::clips(s).is_empty()
}

pub(crate) fn open(app: &mut App) {
    app.state.new_tracks = !app.state.new_tracks;
    app.invalidate();
}

/// The colour a new track comes with in the Studio skin, unlike its neighbours'.
pub(crate) fn tint(s: &State, row: u16) -> Option<Rgb> {
    const TINTS: [u32; 10] = [0x4a86e0, 0x4fb37a, 0xe08a3a, 0x8a63d2, 0x35a5b8, 0xd55b5b, 0xd6a830, 0xcf5f9f, 0x6fae3f, 0x6b78d6];
    let hex = TINTS[usize::from(row) % TINTS.len()];
    s.studio.then(|| Rgb::new((hex >> 16) as u8, (hex >> 8) as u8, hex as u8))
}

/// The row the next track takes.
fn next_row(app: &mut App) -> Option<u16> {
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

pub(crate) fn choose(app: &mut App, kind: Kind) {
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
            let s = &mut app.state;
            let before = s.history.begin_sequence();
            let (tracks, selected) = (pl::capture(s), s.selected_mixer);
            let n = crate::mixer::add_track(s, None);
            let name = format!("Audio {}", row + 1);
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
            app.state.message = crate::playlist_tracks::input_menu(app, row);
        }
        Kind::File => {
            use crate::filedlg::{FileDlg, Mode};
            let dialog = FileDlg::new(Mode::Open, "Add an audio or MIDI file", "track file", crate::dialog::Then::TrackFile)
                .filter("Audio and MIDI", &["wav", "aif", "aiff", "flac", "mp3", "ogg", "m4a", "mid", "midi"]);
            app.file_dialog(dialog);
        }
    }
    app.invalidate();
}

/// The file chosen for a new track, at the song position: audio, or a MIDI file's notes on instruments of their own.
pub(crate) fn file(app: &mut App, path: std::path::PathBuf) {
    let midi = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mid") || e.eq_ignore_ascii_case("midi"));
    let Some(row) = next_row(app) else { return };
    let at = app.state.playlist.pos;
    app.state.song_mode = true;
    if midi {
        app.midi_drop(path, false, Some((row, at)));
        pl::reveal_track(&mut app.state, row);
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
    pl::arr_mut(s).clips.push(Clip::new(at, 4 * bar, row, ClipSource::Pattern(pattern)));
    s.song_mode = true;
    s.raise(Win::PianoRoll);
    let height = app.piano_height();
    crate::piano::center_keys(&mut app.state, height);
}

/// Another track like the selected one: its name, colour and height, and an instrument of its own that sounds the same.
pub(crate) fn duplicate(app: &mut App) {
    let row = app.state.playlist.track;
    let instrument = crate::playlist_tracks::header_instrument(&app.state, row).map(|ch| app.state.project.channels[ch].index);
    let Some(new) = next_row(app) else { return };
    let info = pl::track_info(&app.state, row).cloned();
    let before = app.state.history.begin_sequence();
    app.state.message = pl::run(app, pl::Cmd::TrackInsert(new));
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
    crate::history::end_sequence(s, before, "Duplicate track");
    if !made {
        // Without its instrument it would not be like the other one.
        crate::history::undo(s);
        s.playlist.track = row;
    }
    app.invalidate();
}

// ---- What it shows ------------------------------------------------------------------------------------------------

const CARD: (f32, f32) = (132.0, 116.0);
const GAP: f32 = 12.0;

fn width() -> f32 {
    KINDS.len() as f32 * CARD.0 + (KINDS.len() - 1) as f32 * GAP
}

fn cards(ui: &mut Ui, x: f32, y: f32) {
    let t = ui.t;
    let language = Language::current();
    for (i, (kind, name, picture, color)) in KINDS.into_iter().enumerate() {
        let r = Rect::new(x + i as f32 * (CARD.0 + GAP), y, CARD.0, CARD.1);
        let hot = ui.hit(r, Action::NewTrack(kind), language.text(name));
        let face = if hot { t.button_hi } else { t.button };
        ui.c.fill_rrect(Rect::new(r.x, r.y + 1.5, r.w, r.h), 10.0, Color::rgb(0).with_alpha(80));
        ui.c.fill_rect_gradient(r, face.shade(0.03), face.shade(-0.04), 10.0);
        ui.c.fill_rect(Rect::new(r.x + 10.0, r.y, r.w - 20.0, 1.0 / ui.c.scale), Color::rgb(0xffffff).with_alpha(50));
        let side = 50.0;
        let tile = Rect::new(r.cx() - side / 2.0, r.y + 19.0, side, side);
        track::picture(ui, tile, picture, Some(color), true, hot);
        let label = Rect::new(r.x + 6.0, tile.bottom() + 11.0, r.w - 12.0, 22.0);
        ui.c.text_center(Font::new(15).bold(), label, if hot { t.glyph } else { t.text }, language.text(name));
    }
}

/// In the middle of an arrangement without tracks.
pub(crate) fn welcome(ui: &mut Ui, s: &State, area: Rect) {
    if s.new_tracks || area.w < width() + 24.0 || area.h < CARD.1 + 24.0 { return; }
    let (x, y) = ((area.cx() - width() / 2.0).round(), (area.cy() - CARD.1 / 2.0).round());
    if area.h > CARD.1 + 110.0 {
        let title = Language::current().text("How do you want to start?");
        ui.c.text_center(Font::new(22).bold(), Rect::new(area.x, y - 56.0, area.w, 30.0), ui.t.text, title);
    }
    cards(ui, x, y);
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
    let r = Rect::new((work.cx() - width() / 2.0 - 22.0).round(), (work.y + work.h * 0.22).round(), width() + 44.0, CARD.1 + 86.0);
    crate::views::sheet(ui, r);
    ui.hit(r, Action::Swallow, "");
    ui.c.text_center(Font::new(17).bold(), Rect::new(r.x, r.y + 14.0, r.w, 24.0), t.text, Language::current().text("New track"));
    let close = Rect::new(r.right() - 36.0, r.y + 14.0, 22.0, 22.0);
    let hot = ui.hit(close, Action::NewTracks, "Close");
    ui.c.fill_circle(close.cx(), close.cy(), 10.0, if hot { t.button_hi } else { t.button });
    glyphs::draw(ui, &glyphs::CLOSE, close, 10.0, t.glyph);
    cards(ui, r.x + 22.0, r.y + 54.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use os_ui::Canvas;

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

    #[test]
    fn drums_begin_with_a_pattern_in_the_song_and_the_step_sequencer() {
        let (mut app, mut c) = studio();
        app.act(Action::NewTrack(Kind::Drums));
        app.paint(&mut c, None);
        assert_eq!(pl::track_count(&app.state), 1);
        let clip = &pl::clips(&app.state)[0];
        assert!(matches!(clip.source, ClipSource::Pattern(n) if n == app.state.pattern));
        assert_eq!((clip.track, clip.length), (0, 4 * app.state.project.bar_ticks()));
        assert_eq!(crate::dock::editor(&app.state), Some(Win::ChannelRack));
        assert!(app.state.song_mode);
        // Its colour goes with it, and Play does not record by itself.
        let color = pl::track_info(&app.state, 0).unwrap().color;
        assert!(color.is_some() && app.state.project.pattern(app.state.pattern).unwrap().color == color);
        assert!(!app.state.rec.armed);
        assert!(!empty(&app.state));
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
}
