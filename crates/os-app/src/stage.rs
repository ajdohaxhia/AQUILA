// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Karaoke: a song without its singer, its words large in the middle, the notes to sing going by, and a voice that
//! comes back at once and in tune (`os_session::live_voice`). Underneath it is an ordinary song: the stems lie in the
//! arrangement, the voice is recorded on a track of its own, and leaving the stage leaves all of it there.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Instant;

use crate::heard_words;
use os_model::lyrics::{self, Phrase, Read};
use os_model::{Clip, ClipSource};
use os_session::live_voice::{self, Sound, Told};
use os_ui::{Color, Font, Rect};

use crate::app::{Action, App, State, Ui};
use crate::playlist::{self as pl, Cmd, PItem, Popup};
use crate::prefs::language::Language;
use crate::transport::State as Moves;
use crate::views::{FrameInfo, glyphs};
use crate::voice_out;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// Goes on the stage, or leaves it.
    Open,
    /// The song to sing.
    Song,
    /// Stops stem separation and keeps the song as it is.
    UseAsIs,
    /// Picks one or more own audio/lyrics files (or a folder) without running heavy models.
    OwnFiles,
    /// Chooses which stem is the original singer (`None`: no singer stem).
    PickSinger(Option<u16>),
    /// Sings without one: the music comes from another device.
    Alone,
    /// Starts to sing, or stops.
    Sing,
    /// Sings it anew: the last take goes.
    Again,
    /// Plays what was sung.
    Listen,
    Save,
    Tune(u8),
    Echo(u8),
    Singer(u8),
    Ears(u8),
    Key(i8),
    /// The key to stay in without a song: the list of them.
    Keys,
    /// Which microphone: the list, one of it, and the optional second channel on the same device.
    Microphone,
    Input(u8),
    SecondInput(u8),
    /// The slider beside the microphone: how loud the voice is.
    Voice,
    /// Where the voice comes out: with the song (0), or on one of `voice_out::places`.
    Out(u8),
    /// Where the music comes out: the system's own output (0), or one of `music_outputs`.
    Music(u8),
    /// Toggles splitting voice 1 left and voice 2 right on a dedicated voice output.
    Split,
    /// Toggles the 32-frame karaoke buffer target.
    LowLatency,
    /// Settings > Audio, over the stage.
    Settings,
    /// Measures the round-trip delay with a quiet sweep.
    Measure,
    /// The words: their menu, from the clipboard, from a file, into a file, gone.
    Words,
    /// The picture behind the words: the list of them, and one of it, as `stage_places::choose` has it.
    Places,
    Scene(u8),
    /// Setlist drawer actions.
    Setlist(crate::stage_setlist::SAct),
    Paste,
    WordsFile,
    WordsSave,
    Forget,
    /// Writes them by ear, in one of `heard_words::LANGUAGES`; no longer.
    Write(u8),
    Unwrite,
    /// Corrects a line.
    Line(u16),
    /// Finds the place of each line in what the singer sings; by hand, a key for each line.
    Place,
    Tap,
}

/// A note of the song's own singer, in ticks, and how much of it was met.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Note { start: f64, end: f64, pitch: f32, met: f64 }

/// What was heard in the singer's own track: the notes and the phrases, in seconds.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Heard { notes: Vec<(f64, f64, f32)>, phrases: Vec<Phrase> }

/// What invalidates a measured round-trip delay when changed: song output, voice output pair, mic, buffer.
type MeasureKey = (String, Option<voice_out::Place>, String, u32);

#[derive(Default)]
pub(crate) struct Stage {
    /// The mixer insert of whoever sings here, and the optional second singer's insert.
    insert: Option<u16>,
    insert2: Option<u16>,
    microphone: Option<crate::capture::Input>,
    /// Optional second microphone channel on the same device.
    second_microphone: Option<crate::capture::Input>,
    /// The microphone's own stream, until a track records from it.
    stream: Option<crate::capture::InputStream>,
    /// The output that is the voice's own.
    out: Option<voice_out::Playing>,
    /// The microphone or the headphones are reached over the air: how late they are nobody tells.
    air: bool,
    tune: u8,
    echo: u8,
    singer: u8,
    ears: u8,
    /// The clip of the song's own singer, and what was heard in it.
    original: Option<(u16, Clip)>,
    listening: Option<mpsc::Receiver<(u16, Option<(u64, u64)>, Heard)>>,
    heard: Heard,
    /// Pending lyrics file waiting for the user to choose which stem is the singer.
    pending_lyrics: Option<PathBuf>,
    /// The words are being written by ear; `wanted`: as soon as it is known where the singer sings, in this language.
    writing: Option<heard_words::Job>,
    wanted: Option<u8>,
    notes: Vec<Note>,
    low: f32,
    high: f32,
    /// The pitch that is sung: where, which, and whether it was the right one.
    trail: VecDeque<(f64, f32, bool)>,
    trail2: VecDeque<(f64, f32, bool)>,
    /// Seconds in which there was a note, and those in which each singer met it.
    asked: f64,
    met: f64,
    met2: f64,
    now: Told,
    now2: Told,
    at: Option<Instant>,
    before: f64,
    began: Option<Instant>,
    /// The line that the next tap begins.
    taps: Option<usize>,
    /// The singer is being taken out of the song.
    splitting: bool,
    /// Loaded from the user's own files: never auto-split, transcribe, or download models.
    own: bool,
    /// There is no song: somebody sings to what another device plays.
    alone: bool,
    /// What the voice was told to sound like last, and the last note it sang.
    sounds: Option<Sound>,
    note: Option<i32>,
    sings: bool,
    /// A take was sung to its end or stopped.
    over: bool,
    leaving: bool,
    /// Where the voice's slider stands, and whether it is held.
    voice: f32,
    dragging: bool,
    dressed: Option<(u8, u8, i8)>,
    dressed2: Option<(u8, u8, i8)>,
    /// The output it was opened on, and its rate: headphones that are plugged in are another one.
    output: (String, u32),
    /// How loud the song's own voices were before.
    was: Vec<(u16, Option<f64>)>,
    /// A voice was recorded.
    kept: bool,
    /// Active background delay measurement (dropped to cancel).
    measuring: Option<os_session::delay_probe::Job>,
    /// Measured total round-trip delay in seconds, valid while the device/output/mic/buffer match.
    measured: Option<(MeasureKey, f32)>,
    /// Calculated delay in ms captured when measurement began (to report loudspeaker share).
    calculated_ms: Option<f64>,
    /// Minimum karaoke buffer floor after automatic step-ups during this evening (never drops back down).
    floor_block: u32,
    /// Last seen hole count and Reader margin from `LiveVoice`.
    last_holes: u64,
    last_margin: u32,
    /// Recent hole timestamps within the 10-second crackle window.
    hole_times: VecDeque<Instant>,
    /// Karaoke setlist drawer and entries.
    pub(crate) setlist: crate::stage_setlist::SetlistUi,
    /// Current background setlist preparation stage (pauses automatically while singing).
    prepare_step: PrepareStep,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum PrepareStep {
    #[default]
    Idle,
    Splitting,
    Listening,
    Transcribing,
    Saving,
}

impl Drop for Stage {
    fn drop(&mut self) {
        crate::keep_awake::set(crate::keep_awake::Source::Karaoke, false);
    }
}

const TUNES: [f32; 3] = [0.0, 0.55, 1.0];
const ECHOES: [f32; 3] = [0.0, 0.42, 0.75];
/// The song's own singer: gone, gone but for the backing voices, soft, or as he is.
const SINGERS: [f64; 4] = [0.0, 0.0, 0.42, 0.8];
/// And the backing voices, where they are by themselves.
const BACKING: [f64; 4] = [0.0, 0.8, 0.42, 0.8];
/// The choice of `SINGERS` in which only the backing voices stay.
const ONLY_BACKING: u8 = 1;
/// Whoever wants the backing voices wants them in the next songs too.
const BACKING_STAYS: &str = "karaoke_backing_voices";
/// Buffers while somebody sings: as short as a computer of today plays without a break.
const BLOCK: u32 = 128;
/// Target buffer when Super low latency is switched on.
const SUPER_LOW_BLOCK: u32 = 32;

/// The microphone that was picked on the stage, by name.
const PICKED: &str = "karaoke_microphone";
/// The optional second microphone channel on the same device, by name.
const PICKED_SECOND: &str = "karaoke_second_microphone";
/// The output of its own that the voice was given there, by name; none: it is with the song.
const OUT: &str = "karaoke_voice_output";
/// Whether voice 1 goes left and voice 2 goes right on a dedicated voice output.
const SPLIT: &str = "karaoke_voice_split";
/// Where the voice's slider stands.
const LOUD: &str = "karaoke_voice_level";
/// Whether the karaoke requests 32-frame buffers.
const LOW_LATENCY: &str = "karaoke_low_latency";

fn split_pref() -> bool { crate::prefs::text(SPLIT).is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true")) }
fn set_split_pref(on: bool) { crate::prefs::set_text(SPLIT, if on { "1" } else { "0" }); }

const HOLE_WINDOW: std::time::Duration = std::time::Duration::from_secs(10);
const HOLE_LIMIT: usize = 3;

fn low_latency_pref() -> bool { crate::prefs::text(LOW_LATENCY).is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true")) }
fn set_low_latency_pref(on: bool) { crate::prefs::set_text(LOW_LATENCY, if on { "1" } else { "0" }); }
fn wanted_block() -> u32 { if low_latency_pref() { SUPER_LOW_BLOCK } else { BLOCK } }
fn effective_block(stage: Option<&Stage>) -> u32 { wanted_block().max(stage.map_or(0, |stage| stage.floor_block)) }

/// Asks for the buffers the stage wants. Whether they were others.
fn shorten(app: &App) -> bool {
    let stage = app.state.stage.as_deref();
    crate::audio_cfg::short(Some(effective_block(stage)), stage.map_or(0, |stage| stage.floor_block))
}

fn next_block(current: u32) -> Option<u32> {
    match current {
        ..=32 => Some(64),
        33..=64 => Some(128),
        _ => None,
    }
}

/// `OPEN`'s name everywhere: the card of a new song, the function search.
pub(crate) const NAME: &str = "Karaoke with Autotune";

fn stage(app: &mut App) -> Option<&mut Stage> { app.state.stage.as_deref_mut() }

fn say(app: &mut App, text: impl Into<String>) { app.state.message = Some(text.into()); }

pub(crate) fn act(app: &mut App, act: Act) {
    match act {
        Act::Open if app.state.stage.is_some() => leave(app),
        Act::Open => enter(app),
        Act::Song => {
            use crate::filedlg::{FileDlg, Mode};
            let dialog = FileDlg::new(Mode::Open, NAME, "song file", crate::dialog::Then::StageSong)
                .filter("Audio", &["wav", "aif", "aiff", "flac", "mp3", "ogg", "m4a"]);
            app.file_dialog(dialog);
        }
        Act::UseAsIs => use_as_is(app),
        Act::OwnFiles => {
            use crate::filedlg::{FileDlg, Mode};
            let dialog = FileDlg::new(Mode::Open, "My own files", "own files", crate::dialog::Then::StageOwnFiles)
                .filter("Audio and words", &["wav", "aif", "aiff", "flac", "mp3", "ogg", "m4a", "lrc", "txt"])
                .multi();
            app.file_dialog(dialog);
        }
        Act::PickSinger(ch) => {
            app.state.project.karaoke_vocal = Some(os_model::KaraokeVocal { channel: ch, ..Default::default() });
            let lyrics = stage(app).and_then(|stage| stage.pending_lyrics.take());
            arrive(app);
            if let Some(path) = lyrics { words_file(app, &path); }
        }
        Act::Alone => alone(app),
        Act::Keys => {
            let at = app.hits.iter().rev().find(|hit| hit.action == Action::Stage(Act::Keys)).map_or((0.0, 0.0), |hit| (hit.rect.x, hit.rect.bottom() + 6.0));
            let items = crate::harmony::song_key_menu(&app.state);
            app.state.playlist.popup = Some(Popup { x: at.0, y: at.1, items, sub: None, scroll: [0; 2], cascade: Vec::new() });
        }
        Act::Sing => sing(app),
        Act::Again => again(app),
        Act::Listen => listen(app),
        Act::Save => { if !busy(app) { leave(app); app.act(Action::MenuItem(0, crate::views::menus::FILE_EXPORT)); } }
        Act::Tune(v) => { if let Some(stage) = stage(app) { stage.tune = v.min(2); } sound(app); }
        Act::Echo(v) => { if let Some(stage) = stage(app) { stage.echo = v.min(2); } sound(app); }
        Act::Ears(v) => { if let Some(stage) = stage(app) { stage.ears = v.min(2); } sound(app); }
        Act::Singer(v) => {
            if let Some(stage) = stage(app) { stage.singer = v.min(SINGERS.len() as u8 - 1); }
            crate::prefs::set_text(BACKING_STAYS, if v == ONLY_BACKING { "1" } else { "" });
            singer(app);
            if v == ONLY_BACKING { part_voices(app); }
        }
        Act::Key(delta) => { crate::practice::step_key(delta); sound(app); }
        Act::Microphone => microphones(app),
        Act::Input(k) => {
            if let Some((name, input)) = inputs().into_iter().nth(k.into()) {
                crate::prefs::set_text(PICKED, &name);
                listen_to(app, input);
            }
        }
        // Not in the middle of a take, like the first.
        Act::SecondInput(_) if app.audio_rec.is_some() => {}
        Act::SecondInput(k) => {
            let Some(first) = app.state.stage.as_ref().and_then(|stage| stage.microphone.clone()) else { return };
            let insert2 = app.state.stage.as_ref().and_then(|stage| stage.insert2);
            if k == 0 {
                crate::prefs::set_text(PICKED_SECOND, "");
                if let Some(stage) = stage(app) { stage.second_microphone = None; }
                if let Some(insert2) = insert2 {
                    let _ = app.arm_to_record(&[insert2], false);
                    app.state.rec.armed = false;
                }
            } else if let Some((name, second)) = second_candidates(&inputs(), &first).into_iter().nth(usize::from(k - 1)) {
                crate::prefs::set_text(PICKED_SECOND, &name);
                if let Some(stage) = stage(app) { stage.second_microphone = Some(second.clone()); }
                if let Some(insert2) = insert2 { arm(app, insert2, &second); }
            } else {
                return;
            }
            let_out(app, &first);
            sound(app);
        }
        Act::Out(k) => {
            let name = usize::from(k).checked_sub(1).and_then(|k| voice_out::places().into_iter().nth(k)).map(|(name, _)| name);
            crate::prefs::set_text(OUT, name.as_deref().unwrap_or_default());
            // Whoever gives his voice an output wants to hear it there.
            if let Some(stage) = stage(app) && name.is_some() && stage.ears == 2 { stage.ears = 1; }
            if let Some(input) = app.state.stage.as_ref().and_then(|stage| stage.microphone.clone()) { let_out(app, &input); }
            sound(app);
        }
        // It is dragged (`voice_drag`).
        Act::Voice => {}
        // The take would lose its clock.
        Act::Music(_) if app.audio_rec.is_some() => {}
        // Whoever sings hears of it by `tick`, as when headphones are plugged in.
        Act::Music(k) => {
            let device = usize::from(k).checked_sub(1).and_then(|k| music_outputs().into_iter().nth(k));
            if k == 0 || device.is_some() { app.set_audio(crate::audio_cfg::Set::Device(device)); }
        }
        Act::Split => {
            set_split_pref(!split_pref());
            sound(app);
        }
        Act::LowLatency => toggle_low_latency(app),
        Act::Settings => app.open_settings(crate::views::settings::AUDIO),
        Act::Measure => measure(app),
        Act::Words => words_menu(app),
        Act::Setlist(sact) => crate::stage_setlist::act(app, sact),
        Act::Places => places_menu(app),
        Act::Scene(k) => crate::stage_places::choose(k),
        Act::Paste => {
            let text = crate::dialog::text::clipboard_text().unwrap_or_default();
            take_words(app, &text);
        }
        Act::WordsFile => {
            use crate::filedlg::{FileDlg, Mode};
            app.file_dialog(FileDlg::new(Mode::Open, "Words", "words file", crate::dialog::Then::StageWords).filter("Words", &["lrc", "txt"]));
        }
        Act::WordsSave => {
            use crate::filedlg::{FileDlg, Mode};
            let name = format!("{}.lrc", title(&app.state));
            app.file_dialog(FileDlg::new(Mode::Save, "Words", "words file", crate::dialog::Then::StageWordsSave).filter("Words", &["lrc"]).name(&name));
        }
        Act::Forget => { edit_words(app, Vec::new()); }
        Act::Write(language) => write(app, language),
        Act::Unwrite => { if let Some(stage) = stage(app) { (stage.writing, stage.wanted) = (None, None); } }
        Act::Line(line) => {
            let at = app.hits.iter().rev().find(|hit| hit.action == Action::Stage(act)).map_or((0.0, 0.0), |hit| (hit.rect.cx(), hit.rect.cy()));
            pl::start_edit(&mut app.state, pl::EditTarget::StageWords(line), at);
        }
        Act::Place => place(app),
        Act::Tap => tap(app),
    }
    app.invalidate();
}

/// Whether playback, a take or a separation still needs what the stage has.
fn busy(app: &App) -> bool { app.audio_rec.is_some() || app.stem_job.is_some() }

fn enter(app: &mut App) {
    app.state.new_tracks = false;
    app.state.playlist.popup = None;
    if app.transport.state() != Moves::Stopped { app.act(Action::Stop); }
    let output = output(app);
    let mut created = Stage::default();
    created.tune = 2;
    created.echo = 1;
    created.voice = crate::prefs::text(LOUD).and_then(|at| at.parse().ok()).filter(|at| (0.0..=1.0).contains(at)).unwrap_or(EVEN);
    created.ears = ears(&output.0, &over_air());
    created.output = output;
    created.low = 48.0;
    created.high = 72.0;
    app.state.stage = Some(Box::new(created));
    crate::keep_awake::set(crate::keep_awake::Source::Karaoke, true);
    app.state.song_mode = true;
    if !crate::new_tracks::empty(&app.state) { arrive(app); }
}

fn output(app: &App) -> (String, u32) {
    (app.transport.opened().map(|device| device.name).unwrap_or_default(), crate::transport::Transport::device_rate().unwrap_or(48_000))
}

/// The sound devices over the air, by name.
fn over_air() -> Vec<String> { crate::audio_cfg::wireless(&crate::audio_cfg::AudioCfg::current()) }

/// A loudspeaker is heard by the microphone too, and over the air one's own voice comes too late to sing to: whoever has
/// one of these hears the song and not himself, until he wants to.
fn ears(output: &str, air: &[String]) -> u8 {
    if air.iter().any(|name| name == output) { return 2; }
    let output = output.to_lowercase();
    let names = ["headphone", "headset", "earphone", "cuffie", "kopfhörer", "casque", "écouteurs", "auriculares", "fones", "наушники", "ヘッドフォン", "耳机", "헤드폰"];
    if names.iter().any(|name| output.contains(name)) { 0 } else { 1 }
}

fn leave(app: &mut App) {
    if app.transport.state() != Moves::Stopped { app.act(Action::Stop); }
    if app.stem_job.is_some() { crate::stem_separation::cancel(app); }
    if let Some(stage) = stage(app) { stage.leaving = true; }
    go(app);
}

/// Leaves as soon as the take that was sung is in the song.
fn go(app: &mut App) {
    if busy(app) { return; }
    let Some(stage) = app.state.stage.take() else { return };
    if let Some(insert) = stage.insert {
        let _ = app.arm_to_record(&[insert], false);
        app.state.rec.armed = false;
    }
    if let Some(insert2) = stage.insert2 {
        let _ = app.arm_to_record(&[insert2], false);
        app.state.rec.armed = false;
    }
    // Nobody sang in his place: the singer of the song is back.
    for &(insert, level) in stage.was.iter().filter(|_| !stage.kept) {
        let Some(track) = crate::mixer::track_mut(&mut app.state, insert) else { continue };
        track.volume = level;
        app.state.mixer.level_edits.insert(insert);
        app.state.piano.dirty = true;
    }
    close(app);
    app.invalidate();
}

/// The microphone no longer goes to the output, whose buffers are as they were.
fn close(app: &mut App) {
    if !std::mem::take(&mut app.on_stage) { return; }
    live_voice::voice().stop();
    if crate::audio_cfg::short(None, 0) { app.transport.reopen(); }
    let _ = app.sync_input_monitor();
}

/// Only the microphone, with its sound: the music plays somewhere else in the room. Whoever sings so has nothing to hear
/// but himself, so a loudspeaker is played too, with care for what the microphone hears of it. Over the air the voice
/// would still come too late.
fn alone(app: &mut App) {
    let air = over_air();
    let Some(stage) = stage(app) else { return };
    stage.alone = true;
    if stage.ears == 2 && !air.contains(&stage.output.0) { stage.ears = 1; }
    open_voice(app);
}

/// Stops separation if running and keeps the loaded song as it is (never starts transcription or downloads).
fn use_as_is(app: &mut App) {
    if app.stem_job.is_some() { crate::stem_separation::cancel(app); }
    if let Some(stage) = stage(app) {
        (stage.splitting, stage.own, stage.wanted) = (false, true, None);
    }
    arrive(app);
    app.invalidate();
}

/// Marks a splitting stage as "use as it is" when the separation dialog's button is pressed.
pub(crate) fn use_as_is_if_splitting(app: &mut App) {
    if app.state.stage.as_ref().is_some_and(|stage| stage.splitting) {
        if let Some(stage) = stage(app) { (stage.own, stage.wanted) = (true, None); }
    }
}

/// What a song is taken apart into here.
fn parts() -> crate::stem_separation::Options {
    if crate::prefs::text(BACKING_STAYS).as_deref() == Some("1") { crate::stem_separation::two_voices_options() } else { crate::stem_separation::practice_options() }
}

/// The song that was chosen: its singer is taken out of it unless its name or a sibling `.lrc` says it is already a backing track.
pub(crate) fn song(app: &mut App, path: PathBuf) {
    if app.state.stage.is_none() { enter(app); }
    if os_live::karaoke::should_skip_separation(&path) {
        let lrc = os_live::karaoke::sibling_lrc(&path);
        let mut files = vec![path];
        if let Some(lrc) = lrc { files.push(lrc); }
        return own_files(app, &files);
    }
    let Some(clip) = crate::new_tracks::import_song(app, &path) else { return };
    if let Some(stage) = stage(app) { (stage.splitting, stage.alone, stage.own, stage.setlist.holds) = (true, false, false, false); }
    crate::stem_separation::selected(app, clip, parts());
    app.invalidate();
}

/// Something was dropped on the stage: a song, or its words. `false`: neither.
pub(crate) fn dropped(app: &mut App, path: &std::path::Path) -> bool {
    if app.state.stage.is_none() { return false; }
    if path.is_dir() && crate::new_tracks::empty(&app.state) {
        own_files(app, &[path.to_owned()]);
        return true;
    }
    match path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "lrc" | "txt" => words_file(app, path),
        "wav" | "aif" | "aiff" | "flac" | "mp3" | "ogg" | "m4a" if crate::new_tracks::empty(&app.state) => song(app, path.to_owned()),
        _ => return false,
    }
    true
}

/// Multiple files or a folder dropped onto an empty stage are classified together as own files.
pub(crate) fn dropped_many(app: &mut App, paths: &[PathBuf]) -> bool {
    if app.state.stage.is_none() || !crate::new_tracks::empty(&app.state) { return false; }
    if paths.len() == 1 && paths[0].is_file() { return dropped(app, &paths[0]); }
    if paths.is_empty() { return false; }
    own_files(app, paths);
    true
}

/// Loads user-supplied backing track (+ optional lyrics) or stems without ever splitting, transcribing, or downloading.
pub(crate) fn own_files(app: &mut App, paths: &[PathBuf]) {
    use os_live::karaoke::{OwnFiles, classify};
    let classified = classify(paths);
    if classified == OwnFiles::Empty {
        return say(app, "No audio files found");
    }
    if app.state.stage.is_none() { enter(app); }
    if let Some(stage) = stage(app) { (stage.splitting, stage.alone, stage.own, stage.writing, stage.wanted, stage.setlist.holds) = (false, false, true, None, None, false); }
    let lyrics = match classified {
        OwnFiles::Backing { audio, lyrics } => {
            if crate::new_tracks::import_song(app, &audio).is_none() { return; }
            app.state.project.karaoke_vocal = Some(os_model::KaraokeVocal { channel: None, ..Default::default() });
            lyrics
        }
        OwnFiles::Stems { audio, lyrics } => {
            let imported = crate::new_tracks::import_own_stems(app, &audio, None);
            if imported.is_empty() { return; }
            let vocal_hits = os_live::karaoke::vocal_stem_indices(&audio);
            if vocal_hits.len() == 1 {
                let ch = imported.get(vocal_hits[0]).map(|(ch, _)| *ch);
                app.state.project.karaoke_vocal = Some(os_model::KaraokeVocal { channel: ch, ..Default::default() });
                lyrics
            } else {
                // None or more than one stem looks like the singer: ask once, with None among the choices.
                if let Some(stage) = stage(app) { stage.pending_lyrics = lyrics; }
                let (w, h) = (720.0, 420.0);
                let mut items: Vec<PItem> = imported.iter().map(|(ch, path)| {
                    let label = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                    PItem::new(label, Cmd::Press(Box::new(Action::Stage(Act::PickSinger(Some(*ch))))))
                }).collect();
                items.push(PItem::sep());
                items.push(PItem::new("None", Cmd::Press(Box::new(Action::Stage(Act::PickSinger(None))))));
                app.state.playlist.popup = Some(Popup { x: w * 0.5 - 90.0, y: h * 0.35, items, sub: None, scroll: [0; 2], cascade: Vec::new() });
                say(app, "Which stem is the singer?");
                return app.invalidate();
            }
        }
        OwnFiles::Empty => return,
    };
    arrive(app);
    // Load lyrics AFTER tempo detection so ticks match the song's tempo.
    if let Some(path) = lyrics { words_file(app, &path); }
    app.invalidate();
}

/// File signature `(size_bytes, mtime_secs)` used to detect when a vocal stem changed on disk.
pub(crate) fn vocal_sig(path: &std::path::Path) -> Option<(u64, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    let mtime = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some((meta.len(), mtime))
}

/// The clip of the song's own singer: remembers the explicit choice saved in `project.karaoke_vocal`,
/// and keeps recognizing an exact `vocals` filename for older projects. When his voice was taken apart it is the lead.
fn original(s: &State) -> Option<(u16, Clip)> {
    let sounding = || pl::clips(s).iter().filter(|clip| !clip.muted).filter_map(|clip| match clip.source { ClipSource::Channel(index) => Some((index, clip)), _ => None });
    if let Some(kv) = &s.project.karaoke_vocal {
        let wanted = kv.channel?;
        if let Some((_, clip)) = sounding().find(|(index, _)| *index == wanted) { return Some((wanted, clip.clone())); }
    }
    sounding().filter(|(index, _)| made_here(s, *index, "vocals", false) || made_here(s, *index, "lead", true))
        .max_by_key(|(_, clip)| clip.length).map(|(index, clip)| (index, clip.clone()))
}

/// Whether what channel `index` plays is called `name`; with `ours` only where the separation has put it, as others call other things so.
fn made_here(s: &State, index: u16, name: &str, ours: bool) -> bool {
    let Some(path) = s.project.channel(index).and_then(|channel| channel.sample_path.as_deref()).map(std::path::Path::new) else { return false };
    path.file_stem().is_some_and(|stem| stem.eq_ignore_ascii_case(name))
        && (!ours || path.parent().and_then(|folder| folder.file_name()).is_some_and(|folder| folder.to_string_lossy().starts_with(".ml-stems-")))
}

/// The backing voices that were taken from beside the singer `lead`.
fn backing(s: &State, lead: u16) -> Option<u16> {
    let folder = |index: u16| s.project.channel(index)?.sample_path.as_deref().map(|path| std::path::Path::new(path).parent().map(std::path::Path::to_owned));
    pl::clips(s).iter().filter(|clip| !clip.muted).find_map(|clip| {
        let ClipSource::Channel(index) = clip.source else { return None };
        (index != lead && made_here(s, index, "backing", false) && folder(index) == folder(lead)).then_some(index)
    })
}

/// Takes the singer's track apart, if the backing voices are still in it.
fn part_voices(app: &mut App) {
    if busy(app) { return; }
    let Some((lead, clip)) = app.state.stage.as_ref().and_then(|stage| stage.original.clone()) else { return };
    if backing(&app.state, lead).is_some() || made_here(&app.state, lead, "lead", true) { return; }
    let Some(at) = pl::clips(&app.state).iter().position(|other| *other == clip) else { return };
    if app.transport.state() != Moves::Stopped { app.act(Action::Stop); }
    if let Some(stage) = stage(app) { stage.splitting = true; }
    crate::stem_separation::selected(app, at, crate::stem_separation::voices_options());
}

/// There is a song: its singer is listened to, and the microphone opened.
fn arrive(app: &mut App) {
    hear_singer(app);
    let apart = app.state.stage.as_ref().and_then(|stage| stage.original.as_ref()).is_some_and(|(lead, _)| backing(&app.state, *lead).is_some());
    let stays = crate::prefs::text(BACKING_STAYS).as_deref() == Some("1");
    if let Some(stage) = stage(app) {
        // Without backing voices of their own nothing of the singer stays.
        if apart && stays { stage.singer = ONLY_BACKING; } else if stage.singer == ONLY_BACKING { stage.singer = 0; }
    }
    singer(app);
    open_voice(app);
}

/// What the song's own singer sings, as the project remembers it or heard anew.
fn hear_singer(app: &mut App) {
    let found = original(&app.state);
    if let Some(stage) = stage(app) { stage.original = found.clone(); }
    if let Some((index, _)) = found
        && let Some(path) = app.state.project.channel(index).and_then(|channel| channel.sample_path.clone())
    {
        let path = PathBuf::from(crate::plugins::resolve_sample(&path));
        let sig = vocal_sig(&path);
        let cached = app.state.project.karaoke_vocal.as_ref().filter(|kv| {
            kv.channel == Some(index) && sig.is_some() && kv.file_sig == sig && !kv.notes.is_empty()
        }).cloned();
        if let Some(kv) = cached {
            let heard = Heard {
                notes: kv.notes,
                phrases: kv.phrases.into_iter().map(|(start, end)| Phrase { start, end }).collect(),
            };
            return listened(app, index, sig, heard);
        }
        let (tell, heard) = mpsc::channel();
        std::thread::spawn(move || {
            let Ok(sample) = os_engine::sample::load_shared(&path) else { return };
            let _ = tell.send((index, sig, hear(&sample.left, &sample.right, sample.rate)));
        });
        if let Some(stage) = stage(app) { stage.listening = Some(heard); }
    }
}

/// What a voice sings, and when.
pub(crate) fn hear(left: &[f32], right: &[f32], rate: u32) -> Heard {
    const BLOCK: usize = 256;
    let mut tuner = os_dsp::snaptune::SnapTune::new(rate, [u16::MAX, 0, 0, 0], 0);
    let seconds = |frame: usize| frame as f64 / f64::from(rate.max(1));
    // It tells a pitch this long after it was sung.
    let late = 0.024;
    let (mut heard, mut pitches, mut levels) = (Heard::default(), Vec::<(f64, Option<f32>)>::new(), Vec::new());
    let mut block = [0.0f32; 2 * BLOCK];
    for from in (0..left.len()).step_by(BLOCK) {
        let to = (from + BLOCK).min(left.len());
        block.fill(0.0);
        for (two, (l, r)) in block.chunks_exact_mut(2).zip(left[from..to].iter().zip(&right[from..to])) { (two[0], two[1]) = (*l, *r); }
        levels.push((block.iter().map(|x| x * x).sum::<f32>() / block.len() as f32).max(1e-12));
        if let Some(pitch) = tuner.process_with_pitch(&mut block) { pitches.push((seconds(to) - late, pitch.voiced().then_some(pitch.input))); }
    }
    // Phrases: where the voice is no more than 32 dB under its loud moments, over gaps in which nobody breathes.
    let mut sorted = levels.clone();
    sorted.sort_by(f32::total_cmp);
    let loud = sorted.get(sorted.len() * 19 / 20).copied().unwrap_or(0.0);
    let floor = (loud * 6e-4).max(1e-6);
    let step = seconds(BLOCK);
    for (k, _) in levels.iter().enumerate().filter(|(_, level)| **level > floor) {
        let (start, end) = (k as f64 * step, (k + 1) as f64 * step);
        match heard.phrases.last_mut() {
            Some(last) if start - last.end < 0.22 => last.end = end,
            _ => heard.phrases.push(Phrase { start, end }),
        }
    }
    heard.phrases.retain(|phrase| phrase.end - phrase.start > 0.15);
    // Notes: a pitch that stays within a little more than half a semitone, for a twelfth of a second at least.
    let mut run: Option<(f64, f64, f32, f32)> = None;
    let mut close = |run: Option<(f64, f64, f32, f32)>| if let Some((start, end, sum, count)) = run && end - start > 0.08 { heard.notes.push((start, end, sum / count)); };
    for (at, pitch) in pitches {
        let Some(pitch) = pitch else { if run.is_some_and(|run| at - run.1 > 0.05) { close(run.take()); } continue };
        run = match run {
            Some((start, _, sum, count)) if (pitch - sum / count).abs() < 0.65 => Some((start, at, sum + pitch, count + 1.0)),
            other => { close(other); Some((at, at, pitch, 1.0)) }
        };
    }
    close(run);
    heard
}

/// Where a second of `clip`'s sample lies in the song, in ticks.
fn tick_of(s: &State, clip: &Clip, seconds: f64) -> f64 {
    let from = pl::play_window_for(s, clip).0;
    f64::from(clip.position) + pl::clip_ticks(s, clip, seconds * 1000.0 - from)
}

/// The clip that a file's seconds are counted in: the singer's own, else the first that sounds.
fn clock(s: &State) -> Option<Clip> {
    s.stage.as_ref().and_then(|stage| stage.original.as_ref()).map(|(_, clip)| clip.clone())
        .or_else(|| pl::clips(s).iter().filter(|clip| matches!(clip.source, ClipSource::Channel(_)) && pl::source_kind(s, clip.source) == pl::PickKind::Audio).min_by_key(|clip| clip.position).cloned())
}

fn title(s: &State) -> String {
    let name = clock(s).and_then(|clip| match clip.source { ClipSource::Channel(index) => s.project.channel(index)?.name.clone(), _ => None });
    let name = name.or_else(|| s.project_name().map(|name| name.into_owned())).unwrap_or_default();
    crate::stem_separation::whole_name(&name).trim_end_matches(".lmn").to_owned()
}

/// Every microphone there is, as it is called: one channel at a time, then pairs.
fn inputs() -> Vec<(String, crate::capture::Input)> {
    let mut all = Vec::new();
    for (name, asio, channels) in crate::one_click::devices() {
        let mut of = crate::capture::Input::of(&name, asio, channels);
        of.sort_by_key(|input| input.stereo);
        all.extend(of.into_iter().map(|input| (if channels > 1 { format!("{name}  ·  {}", input.label()) } else { name.clone() }, input)));
    }
    all
}

/// The microphone to begin with: the one picked on the stage, else that of the track (`before`) or the one that recorded
/// last, else the first. A wireless one only if it was picked or there is no other: as soon as it opens, its headset
/// plays the song as a telephone would.
fn microphone(all: &[(String, crate::capture::Input)], picked: Option<&str>, before: Option<crate::capture::Input>, air: &[String]) -> Option<crate::capture::Input> {
    let wired = |input: &crate::capture::Input| !air.contains(&input.device);
    let there = |input: &crate::capture::Input| all.iter().any(|(_, there)| there == input);
    all.iter().find(|(name, _)| Some(name.as_str()) == picked).map(|(_, input)| input.clone())
        .or_else(|| before.clone().filter(there).filter(wired))
        .or_else(|| all.iter().map(|(_, input)| input).find(|input| wired(input)).cloned())
        .or_else(|| before.filter(there))
        .or_else(|| all.first().map(|(_, input)| input.clone()))
}

/// Opens the microphone (`microphone`).
fn open_voice(app: &mut App) {
    if app.state.stage.is_none() || app.audio_rec.is_some() { return; }
    let name = Language::current().text("Karaoke voice");
    let name2 = Language::current().text("Karaoke voice 2");
    let insert = (1..=crate::mixer::inserts(&app.state)).find(|n| crate::mixer::name(&app.state, *n) == name);
    let insert2 = (1..=crate::mixer::inserts(&app.state)).find(|n| crate::mixer::name(&app.state, *n) == name2);
    // Without the first one's track the microphone has a stream of its own: from two places the voices would come twice.
    let insert2 = insert.and(insert2);
    if let Some(stage) = stage(app) { (stage.insert, stage.insert2) = (insert, insert2); }
    let before = insert.and_then(|insert| app.state.mixer.recording.inputs.get(&insert).cloned()).or_else(crate::capture::last_input);
    let picked = crate::prefs::text(PICKED);
    let Some(input) = microphone(&inputs(), picked.as_deref(), before, &over_air()) else { return say(app, "Connect a microphone to sing") };
    listen_to(app, input);
}

fn second_candidates(all: &[(String, crate::capture::Input)], first: &crate::capture::Input) -> Vec<(String, crate::capture::Input)> {
    all.iter()
        .filter(|(_, input)| {
            !input.stereo
                && input.device == first.device
                && input.asio == first.asio
                && input.first != first.first
                && !(first.stereo && input.first == first.first + 1)
        })
        .cloned()
        .collect()
}

fn saved_second(all: &[(String, crate::capture::Input)], first: &crate::capture::Input) -> Option<crate::capture::Input> {
    let name = crate::prefs::text(PICKED_SECOND).filter(|name| !name.is_empty())?;
    second_candidates(all, first).into_iter().find(|(cand, _)| *cand == name).map(|(_, input)| input)
}

fn listen_to(app: &mut App, input: crate::capture::Input) {
    if app.audio_rec.is_some() { return; }
    crate::capture::set_last_input(&input);
    app.on_stage = true;
    if shorten(app) { app.transport.reopen(); }
    let second = saved_second(&inputs(), &input);
    if let Some(stage) = stage(app) { (stage.microphone, stage.second_microphone, stage.stream) = (Some(input.clone()), second.clone(), None); }
    let (insert, insert2) = app.state.stage.as_ref().map_or((None, None), |stage| (stage.insert, stage.insert2));
    if let Some(insert) = insert {
        arm(app, insert, &input);
    } else if !input.asio && !crate::transport::is_headless() {
        // Nothing is recorded yet, so no track is needed: the song stays as it is until somebody sings.
        match crate::capture::open_input(&input.device) {
            Ok(stream) => { if let Some(stage) = stage(app) { stage.stream = Some(stream); } }
            Err(reason) => say(app, reason),
        }
    }
    if let Some(insert2) = insert2 {
        match second {
            Some(sec) => arm(app, insert2, &sec),
            None => { let _ = app.arm_to_record(&[insert2], false); app.state.rec.armed = false; }
        }
    }
    let _ = app.sync_input_monitor();
    let_out(app, &input);
    dress(app);
}

/// Lets the voice out, on the output it was given or with the song.
fn let_out(app: &mut App, input: &crate::capture::Input) {
    let (song, rate) = output(app);
    let picked = crate::prefs::text(OUT).filter(|name| !name.is_empty());
    let place = picked.and_then(|picked| voice_out::places().into_iter().find(|(name, _)| *name == picked)).map(|(_, place)| place);
    // The old one goes first: some devices open only once.
    if let Some(stage) = stage(app) { stage.out = None; }
    let out = match place.map(|place| voice_out::open(&place, &song)) {
        Some(Err(reason)) => { say(app, reason); None }
        out => out.and_then(Result::ok),
    };
    let now = sound_of(&app.state);
    let second = app.state.stage.as_ref().and_then(|stage| stage.second_microphone.as_ref()).map(|m| m.first);
    live_voice::voice().aside(out.is_some());
    live_voice::voice().start_duet(input, second, out.as_ref().map_or(rate, |out| out.rate), now);
    let air = over_air();
    if let Some(stage) = stage(app) {
        stage.air = air.contains(&input.device) || air.contains(out.as_ref().map_or(&song, |out| &out.place.device));
        (stage.sounds, stage.out) = (Some(now), out);
        stage.last_holes = live_voice::voice().holes();
        stage.last_margin = live_voice::voice().margin();
    }
}

/// The track takes over the microphone.
fn arm(app: &mut App, insert: u16, input: &crate::capture::Input) {
    if let Some(track) = crate::mixer::track_mut(&mut app.state, insert) { track.recording.monitor = os_model::InputMonitoring::Off; }
    let said = app.set_mixer_input(insert, Some(input.clone()));
    // It only says what it did when that went well.
    app.state.message = said.filter(|said| !said.contains(" ready: "));
    app.state.rec.armed = false;
}

/// The track(s) of whoever sings here, made for the first take.
fn make_track(app: &mut App) {
    if let Some(input) = app.state.stage.as_ref().filter(|stage| stage.insert.is_none()).and_then(|stage| stage.microphone.clone()) {
        if let Some(insert) = crate::new_tracks::record_track(app, Some(Language::current().text("Karaoke voice"))) {
            // Its own stream goes first: the voice would come twice.
            if let Some(stage) = stage(app) { (stage.insert, stage.stream) = (Some(insert), None); }
            arm(app, insert, &input);
        }
    }
    if let Some(sec) = app.state.stage.as_ref().filter(|stage| stage.insert2.is_none()).and_then(|stage| stage.second_microphone.clone()) {
        if let Some(insert2) = crate::new_tracks::record_track(app, Some(Language::current().text("Karaoke voice 2"))) {
            if let Some(stage) = stage(app) { stage.insert2 = Some(insert2); }
            arm(app, insert2, &sec);
        }
    }
    dress(app);
}

fn sound_of(s: &State) -> Sound {
    let Some(stage) = s.stage.as_ref() else { return Sound::default() };
    let (key, scale) = crate::plugin_picker::chains::song_key(s);
    // Only a song of the program's is played higher or lower.
    let moved = if stage.alone { 0 } else { crate::practice::semitones() };
    let key = (i16::from(key) + i16::from(moved)).rem_euclid(12) as u8;
    let beat = 60.0 / (s.tempo.max(20.0) * crate::practice::speed().max(0.1));
    Sound {
        tune: TUNES[usize::from(stage.tune)], key, scale: scale as u8, heard: stage.ears != 2, open: stage.ears == 1,
        split: stage.out.is_some() && split_pref(),
        level: loudness(stage.voice), echo: ECHOES[usize::from(stage.echo)], beat: beat as f32,
    }
}

/// Where the slider stands for a voice as loud as it comes.
const EVEN: f32 = 0.7;

/// The voice's `Sound::level` for a place of its slider: 30 dB from end to end, and nothing at the very left.
fn loudness(at: f32) -> f32 { if at <= 0.0 { 0.0 } else { 0.8 * 10f32.powf((at - EVEN) * 30.0 / 40.0) } }

fn voice_place(r: Rect, x: f32) -> f32 {
    let at = ((x - r.x - 8.0) / (r.w - 16.0)).clamp(0.0, 1.0);
    // It rests where the voice is as it comes.
    if (at - EVEN).abs() < 0.03 { EVEN } else { at }
}

/// The slider was pressed, or the mouse moves while it is held.
pub(crate) fn voice_drag(app: &mut App, x: f32, pressed: bool) -> bool {
    if !pressed && app.state.stage.as_ref().is_none_or(|stage| !stage.dragging) { return false; }
    let Some(r) = app.hits.iter().rev().find(|hit| hit.action == Action::Stage(Act::Voice)).map(|hit| hit.rect) else { return false };
    if let Some(stage) = stage(app) { (stage.voice, stage.dragging) = (voice_place(r, x), true); }
    let now = sound_of(&app.state);
    live_voice::voice().set(now);
    if let Some(stage) = stage(app) { stage.sounds = Some(now); }
    app.invalidate();
    true
}

pub(crate) fn voice_drag_end(app: &mut App) -> bool {
    let Some(stage) = stage(app).filter(|stage| stage.dragging) else { return false };
    stage.dragging = false;
    crate::prefs::set_text(LOUD, &format!("{:.3}", stage.voice));
    true
}

fn sound(app: &mut App) {
    let now = sound_of(&app.state);
    live_voice::voice().set(now);
    if let Some(stage) = stage(app) { stage.sounds = Some(now); }
    dress(app);
}

/// The effects of the recorded voice(s), as the live one sounds.
fn dress(app: &mut App) {
    use crate::plugin_picker::chains::vocals::{self, Band, Step, Time};
    let Some(stage) = app.state.stage.as_ref() else { return };
    if app.transport.playing() || app.audio_rec.is_some() { return; }
    let wanted = (stage.tune, stage.echo, crate::practice::semitones());
    let need1 = stage.insert.filter(|_| stage.dressed != Some(wanted));
    let need2 = stage.insert2.filter(|_| stage.second_microphone.is_some() && stage.dressed2 != Some(wanted));
    if need1.is_none() && need2.is_none() { return; }
    let sound = sound_of(&app.state);
    let mut steps = vec![Step::Hush(40.0)];
    if sound.tune > 0.0 { steps.push(Step::Tune(f64::from(sound.tune) * 100.0)); }
    steps.extend([Step::Eq(&[Band::LowCut(85.0), Band::High(2.0, 9000.0)]), Step::Level { threshold: -26.0, ratio: 3.0, attack: 4.0, release: 120.0, gain: 8.0 }, Step::DeEss(70.0)]);
    if sound.echo > 0.0 {
        let much = f64::from(sound.echo);
        steps.push(Step::Echo { time: Time::Beats(0.75), feedback: 25.0, mix: much * 26.0, style: vocals::Echoes::PingPong });
        steps.push(Step::Space { kind: vocals::Room::Hall, seconds: 1.8, gap: 15.0, mix: much * 34.0 });
    }
    let key = [("Key", f64::from(sound.key)), ("Scale", f64::from(sound.scale))];
    if let Some(insert) = need1 {
        match crate::plugin_picker::chains::wear(app, insert, NAME, &steps, &key) {
            Ok(()) => { if let Some(stage) = self::stage(app) { stage.dressed = Some(wanted); } }
            Err(reason) => say(app, reason),
        }
    }
    if let Some(insert2) = need2 {
        match crate::plugin_picker::chains::wear(app, insert2, NAME, &steps, &key) {
            Ok(()) => { if let Some(stage) = self::stage(app) { stage.dressed2 = Some(wanted); } }
            Err(reason) => say(app, reason),
        }
    }
}

/// How loud the song's own singer is.
fn singer(app: &mut App) {
    let Some(stage) = app.state.stage.as_ref() else { return };
    let (Some((lead, _)), k) = (stage.original.as_ref(), usize::from(stage.singer)) else { return };
    for (index, level) in [(Some(*lead), SINGERS[k]), (backing(&app.state, *lead), BACKING[k])] {
        let Some(insert) = index.and_then(|index| app.state.project.channel(index)).map(|channel| channel.mixer_track).filter(|n| *n > 0) else { continue };
        let was = crate::mixer::track(&app.state, insert).map(|track| (insert, track.volume));
        if let Some(track) = crate::mixer::track_mut(&mut app.state, insert) { track.volume = Some(level); }
        if let Some(stage) = self::stage(app) && !stage.was.iter().any(|(n, _)| *n == insert) { stage.was.extend(was); }
        app.state.mixer.level_edits.insert(insert);
        app.state.piano.dirty = true;
    }
}

fn sing(app: &mut App) {
    if app.transport.state() != Moves::Stopped { return app.act(Action::Stop); }
    if app.audio_rec.is_some() || app.state.stage.as_ref().is_none_or(|stage| stage.splitting || !stage.alone && crate::new_tracks::empty(&app.state)) { return; }
    if app.state.stage.as_ref().is_some_and(|stage| stage.microphone.is_none()) { open_voice(app); }
    make_track(app);
    begin(app, true);
}

/// From the top, with or without a take.
fn begin(app: &mut App, take: bool) {
    let (insert, insert2) = app.state.stage.as_ref().map_or((None, None), |stage| (stage.insert, stage.insert2.filter(|_| stage.second_microphone.is_some())));
    let mut armed = Vec::new();
    if let Some(i1) = insert { armed.push(i1); }
    if let Some(i2) = insert2 { armed.push(i2); }
    if !armed.is_empty() { let _ = app.arm_to_record(&armed, take); }
    app.state.rec.armed = take && !armed.is_empty();
    app.state.song_mode = true;
    app.state.playlist.pos = 0;
    if let Some(stage) = stage(app) {
        stage.trail.clear();
        stage.trail2.clear();
        for note in &mut stage.notes { note.met = 0.0; }
        (stage.asked, stage.met, stage.met2, stage.at, stage.before, stage.over, stage.sings, stage.began) = (0.0, 0.0, 0.0, None, 0.0, false, take, Some(Instant::now()));
    }
    app.act(Action::Play);
}

fn again(app: &mut App) {
    if busy(app) { return; }
    if app.transport.state() != Moves::Stopped { app.act(Action::Stop); }
    let rows: Vec<u16> = app.state.stage.as_ref().map(|stage| {
        [stage.insert, stage.insert2].into_iter().flatten().filter_map(|insert| crate::attached_mixer::lane(&app.state, insert)).collect()
    }).unwrap_or_default();
    if !rows.is_empty() && pl::clips(&app.state).iter().any(|clip| rows.contains(&clip.track)) {
        pl::snapshot_as(&mut app.state, "Sing again");
        pl::arr_mut(&mut app.state).clips.retain(|clip| !rows.contains(&clip.track));
        app.state.playlist.sel.clear();
        app.state.piano.dirty = true;
    }
    sing(app);
}

fn listen(app: &mut App) {
    if app.transport.state() != Moves::Stopped { return app.act(Action::Stop); }
    if !busy(app) { begin(app, false); if let Some(stage) = stage(app) { stage.over = true; } }
}

/// The devices the music can go to.
fn music_outputs() -> Vec<String> {
    if crate::transport::is_headless() { return Vec::new(); }
    crate::audio_cfg::devices(&crate::audio_cfg::AudioCfg::chosen()).0
}

fn music_output_items(devices: Vec<String>, own: Option<&str>) -> Vec<PItem> {
    let place = |name: String, k: u8, on: bool| PItem::new(name, Cmd::Press(Box::new(Action::Stage(Act::Music(k))))).mark(crate::playlist::Mark::Radio(on));
    let mut items = vec![place("Default device".into(), 0, own.is_none())];
    items.extend((1u8..).zip(devices).map(|(k, name)| { let on = own == Some(name.as_str()); place(name, k, on) }));
    items
}

fn voice_output_items(places: Vec<(String, voice_out::Place)>, own: Option<&voice_out::Place>, split: bool) -> Vec<PItem> {
    let place = |name: String, k: u8, on: bool| PItem::new(name, Cmd::Press(Box::new(Action::Stage(Act::Out(k))))).mark(crate::playlist::Mark::Radio(on));
    let mut outs = vec![place("With the song".into(), 0, own.is_none())];
    outs.extend((1u8..).zip(places).map(|(k, (name, at))| place(name, k, own == Some(&at))));
    if own.is_some() {
        outs.push(PItem::sep());
        outs.push(PItem::new("One voice per side", Cmd::Press(Box::new(Action::Stage(Act::Split)))).mark(crate::playlist::Mark::Check(split)));
    }
    outs
}

fn microphones(app: &mut App) {
    let at = app.hits.iter().rev().find(|hit| hit.action == Action::Stage(Act::Microphone)).map_or((0.0, 0.0), |hit| (hit.rect.x, hit.rect.bottom() + 6.0));
    let now = app.state.stage.as_ref().and_then(|stage| stage.microphone.clone());
    let all_inputs = inputs();
    let mut items: Vec<PItem> = (0u8..).zip(all_inputs.iter().cloned()).map(|(k, (name, input))| {
        PItem::new(name, Cmd::Press(Box::new(Action::Stage(Act::Input(k))))).mark(crate::playlist::Mark::Radio(now.as_ref() == Some(&input)))
    }).collect();
    if items.is_empty() { return say(app, "Connect a microphone to sing"); }
    if let Some(first) = now.as_ref() {
        let seconds = second_candidates(&all_inputs, first);
        if !seconds.is_empty() {
            let cur2 = app.state.stage.as_ref().and_then(|stage| stage.second_microphone.clone());
            let mut sub = vec![
                PItem::new("None", Cmd::Press(Box::new(Action::Stage(Act::SecondInput(0)))))
                    .mark(crate::playlist::Mark::Radio(cur2.is_none())),
            ];
            sub.extend((1u8..).zip(seconds).map(|(k, (_, input))| {
                PItem::new(input.label(), Cmd::Press(Box::new(Action::Stage(Act::SecondInput(k)))))
                    .mark(crate::playlist::Mark::Radio(cur2.as_ref() == Some(&input)))
            }));
            items.push(PItem::sub("Second microphone", sub));
        }
    }
    let places = voice_out::places();
    if places.len() > 1 {
        let own = app.state.stage.as_ref().and_then(|stage| stage.out.as_ref()).map(|out| out.place.clone());
        let outs = voice_output_items(places, own.as_ref(), split_pref());
        items.extend([PItem::sep(), PItem::sub("Voice output", outs)]);
    } else {
        items.push(PItem::sep());
    }
    let (music, chosen) = (music_outputs(), crate::audio_cfg::AudioCfg::chosen());
    // An ASIO driver is chosen in Settings, with its panel.
    if music.len() > 1 && chosen.asio_driver().is_none() { items.push(PItem::sub("Music output", music_output_items(music, chosen.device.as_deref()))); }
    items.push(PItem::new("Super low latency", Cmd::Press(Box::new(Action::Stage(Act::LowLatency)))).mark(crate::playlist::Mark::Check(low_latency_pref())));
    items.push(PItem::new("Measure the delay", Cmd::Press(Box::new(Action::Stage(Act::Measure)))));
    items.push(PItem::new("Audio settings", Cmd::Press(Box::new(Action::Stage(Act::Settings)))));
    app.state.playlist.popup = Some(Popup { x: at.0, y: at.1, items, sub: None, scroll: [0; 2], cascade: Vec::new() });
}

fn toggle_low_latency(app: &mut App) {
    let on = !low_latency_pref();
    set_low_latency_pref(on);
    if !app.on_stage { return; }
    reopen_stage_block(app);
}

fn reopen_stage_block(app: &mut App) {
    if shorten(app) { app.transport.reopen(); }
    if let Some(input) = app.state.stage.as_ref().and_then(|stage| stage.microphone.clone()) {
        if app.state.stage.as_ref().is_some_and(|stage| stage.insert.is_none()) && !input.asio && !crate::transport::is_headless() {
            if let Some(stage) = stage(app) { stage.stream = None; }
            match crate::capture::open_input(&input.device) {
                Ok(stream) => { if let Some(stage) = stage(app) { stage.stream = Some(stream); } }
                Err(reason) => say(app, reason),
            }
        }
        let_out(app, &input);
    }
}

fn measure_key(s: &State) -> Option<MeasureKey> {
    let stage = s.stage.as_ref()?;
    let mic = stage.microphone.as_ref()?.device.clone();
    let out_place = stage.out.as_ref().map(|out| out.place.clone());
    let eff = effective_block(Some(stage));
    let block = crate::audio_cfg::AudioCfg::current().buffer.unwrap_or(eff).max(eff);
    Some((stage.output.0.clone(), out_place, mic, block))
}

fn measure(app: &mut App) {
    if app.transport.state() != Moves::Stopped { return say(app, "Stop playback before measuring the delay"); }
    if app.state.stage.as_ref().is_none_or(|stage| stage.microphone.is_none()) { return say(app, "Connect a microphone to sing"); }
    if app.state.stage.as_ref().is_some_and(|stage| stage.measuring.is_some()) { return say(app, "Measuring the delay..."); }
    let calculated_ms = Some(f64::from(live_voice::voice().told().delay) * 1000.0).filter(|&ms| ms > 0.0);
    match live_voice::voice().start_delay_probe() {
        Ok(job) => {
            if let Some(stage) = stage(app) {
                stage.measuring = Some(job);
                stage.calculated_ms = calculated_ms;
            }
            say(app, "Measuring the delay...");
        }
        Err(reason) => say(app, reason),
    }
}

// The words.

fn words(s: &State) -> &[lyrics::Line] { s.project.arrangement().map_or(&[], |arrangement| &arrangement.timeline.lyrics) }

/// The words as they are, for one step back.
fn remember(s: &mut State) {
    pl::arr_mut(s);
    let step = crate::history::Snap::Scoring(s.project.arrangement_index(), crate::scoring::data(s).clone());
    crate::history::record(s, "Words", step);
}

fn edit_words(app: &mut App, lines: Vec<lyrics::Line>) {
    // Whoever has the words needs no ear for them.
    if let Some(stage) = stage(app) { (stage.taps, stage.writing, stage.wanted) = (None, None, None); }
    if words(&app.state) == lines.as_slice() { return; }
    remember(&mut app.state);
    pl::arr_mut(&mut app.state).timeline.lyrics = lines;
}

/// Writes the words by ear. What that needs is downloaded the first time.
fn write(app: &mut App, language: u8) {
    let Some(on) = app.state.stage.as_deref() else { return };
    // Where the singer sings is about to be known.
    if on.listening.is_some() || on.splitting {
        if let Some(stage) = stage(app) { stage.wanted = Some(language); }
        return;
    }
    let file = |index: u16| app.state.project.channel(index).and_then(|channel| channel.sample_path.as_deref()).map(|path| PathBuf::from(crate::plugins::resolve_sample(path)));
    let singer = on.original.as_ref().and_then(|(index, _)| file(*index));
    let clip = clock(&app.state);
    // The song as it was before its singer was taken out of it: its clip lies there still, muted.
    let whole = clip.as_ref().and_then(|clip| pl::clips(&app.state).iter()
        .find(|other| other.muted && (other.position, other.length) == (clip.position, clip.length))
        .and_then(|other| match other.source { ClipSource::Channel(index) => file(index), _ => None }));
    let first = clip.and_then(|clip| match clip.source { ClipSource::Channel(index) => file(index), _ => None });
    let Some(song) = whole.clone().or(first) else { return };
    let request = heard_words::Request {
        song,
        singer: singer.filter(|_| whole.is_some()),
        voice: on.heard.phrases.iter().map(|phrase| (phrase.start, phrase.end)).collect(),
        language: heard_words::LANGUAGES.get(usize::from(language)).and_then(|language| language.0),
        likely: Language::current().tag(),
    };
    if let Some(stage) = stage(app) { (stage.writing, stage.wanted, stage.taps) = (Some(heard_words::start(request)), None, None); }
}

/// The lines come one after the other, while the song may be sung already.
fn written(app: &mut App) {
    let go = app.stem_job.is_none();
    let Some(job) = app.state.stage.as_deref_mut().and_then(|stage| stage.writing.as_mut()) else { return };
    let (before, first) = ((job.lines.len(), job.done, job.download), job.lines.is_empty());
    let news = job.news(go);
    if news.is_none() && before == (job.lines.len(), job.done, job.download) { return; }
    let lines = match &news { Some(Ok(lines)) => lines.clone(), _ => job.lines.clone() };
    if !lines.is_empty() {
        if first { remember(&mut app.state); }
        let lines = in_ticks(&app.state, &lines);
        pl::arr_mut(&mut app.state).timeline.lyrics = lines;
    }
    if let Some(news) = news {
        if let Some(stage) = stage(app) { stage.writing = None; }
        if let Err(reason) = news { say(app, reason); }
    }
    app.invalidate();
}

/// What was typed for line `line`. Its words keep their times if there are as many as before; nothing takes it away.
pub(crate) fn correct(s: &mut State, line: u16, text: &str) {
    let text = text.trim();
    let Some(old) = words(s).get(usize::from(line)) else { return };
    if old.text == text { return; }
    let count = text.split_whitespace().count();
    let times = match (old.start, old.end) {
        _ if old.words.len() == count => old.words.clone(),
        (Some(start), Some(end)) if count > 1 && !old.words.is_empty() => {
            // Longer words take longer.
            let all = text.chars().count().max(1) as f64;
            let mut before = 0;
            text.split_whitespace().map(|word| {
                let at = f64::from(start) + f64::from(end.saturating_sub(start)) * before as f64 / all;
                before += word.chars().count() + 1;
                at as u32
            }).collect()
        }
        _ => Vec::new(),
    };
    remember(s);
    let lines = &mut pl::arr_mut(s).timeline.lyrics;
    if text.is_empty() { lines.remove(line.into()); return; }
    (lines[usize::from(line)].text, lines[usize::from(line)].words) = (text.to_owned(), times);
}

pub(crate) fn line(s: &State, line: u16) -> String { words(s).get(usize::from(line)).map(|line| line.text.clone()).unwrap_or_default() }

fn words_menu(app: &mut App) {
    let at = app.hits.iter().rev().find(|hit| hit.action == Action::Stage(Act::Words)).map_or((0.0, 0.0), |hit| (hit.rect.x, hit.rect.bottom() + 6.0));
    let press = |label: &'static str, act| PItem::new(label, Cmd::Press(Box::new(Action::Stage(act))));
    let by_ear = if app.state.stage.as_ref().is_some_and(|stage| stage.writing.is_some()) { press("Stop writing", Act::Unwrite) } else {
        PItem::sub(by_ear(Language::current()), heard_words::LANGUAGES.iter().enumerate().map(|(k, language)| press(language.1, Act::Write(k as u8))).collect())
    };
    let mut items = vec![by_ear, press("Paste the words", Act::Paste), press("Open .lrc or .txt...", Act::WordsFile)];
    if !words(&app.state).is_empty() {
        items.extend([press("Find their place in the song", Act::Place), press("Time them by hand", Act::Tap), press("Save as .lrc...", Act::WordsSave), press("Remove the words", Act::Forget)]);
    }
    app.state.playlist.popup = Some(Popup { x: at.0, y: at.1, items, sub: None, scroll: [0; 2], cascade: Vec::new() });
}

fn places_menu(app: &mut App) {
    let at = app.hits.iter().rev().find(|hit| hit.action == Action::Stage(Act::Places)).map_or((0.0, 0.0), |hit| (hit.rect.x, hit.rect.bottom() + 6.0));
    let items = crate::stage_places::items(|k| Cmd::Press(Box::new(Action::Stage(Act::Scene(k)))));
    app.state.playlist.popup = Some(Popup { x: at.0, y: at.1, items, sub: None, scroll: [0; 2], cascade: Vec::new() });
}

/// The first time it says how much is downloaded.
fn by_ear(language: Language) -> String {
    let text = language.text("Write the words by ear");
    if heard_words::installed() { text.to_owned() } else { format!("{text}  ·  {} MB", heard_words::megabytes()) }
}

pub(crate) fn words_file(app: &mut App, path: &std::path::Path) {
    match std::fs::read(path) {
        Ok(bytes) => take_words(app, &String::from_utf8_lossy(&bytes)),
        Err(reason) => say(app, format!("{}: {reason}", path.display())),
    }
}

pub(crate) fn save_words(app: &mut App, path: PathBuf) {
    let path = if path.extension().is_some() { path } else { path.with_extension("lrc") };
    let Some(clip) = clock(&app.state) else { return };
    let map = app.state.project.tempo_map(app.state.tempo.max(1.0));
    let start = map.seconds(f64::from(clip.position));
    let seconds = |tick: u32| (map.seconds(f64::from(tick)) - start).max(0.0);
    let lines: Vec<Read> = words(&app.state).iter().map(|line| Read { text: line.text.clone(), start: line.start.map(seconds), end: line.end.map(seconds), words: line.words.iter().map(|word| seconds(*word)).collect() }).collect();
    if let Err(reason) = std::fs::write(&path, lyrics::write(&lines)) { say(app, format!("{}: {reason}", path.display())); }
}

/// Words that were pasted or opened. Without times they look for their place by themselves when a singer track exists.
fn take_words(app: &mut App, text: &str) {
    let read = lyrics::read(text);
    if read.is_empty() { return say(app, "Copy the words of the song first: one line for each line that is sung"); }
    let timed = read.iter().any(|line| line.start.is_some());
    let has_singer = app.state.stage.as_ref().is_some_and(|stage| stage.original.is_some());
    let lines = in_ticks(&app.state, &read);
    let before = app.state.history.begin_sequence();
    edit_words(app, lines);
    if !timed {
        if has_singer {
            place(app);
        } else {
            say(app, "No singer track to place the words — use Words > Time them by hand");
        }
    }
    crate::history::end_sequence(&mut app.state, before, "Words");
}

fn in_ticks(s: &State, lines: &[Read]) -> Vec<lyrics::Line> {
    let clip = clock(s);
    let tick = |seconds: f64| clip.as_ref().map_or(0.0, |clip| tick_of(s, clip, seconds)).round().max(0.0) as u32;
    lines.iter().map(|line| lyrics::Line { text: line.text.clone(), start: line.start.map(tick), end: line.end.map(tick), words: line.words.iter().map(|word| tick(*word)).collect() }).collect()
}

/// Each line where the singer sings it.
fn place(app: &mut App) {
    let Some(stage) = app.state.stage.as_ref() else { return };
    if stage.heard.phrases.is_empty() || words(&app.state).is_empty() { return; }
    let mut lines: Vec<Read> = words(&app.state).iter().map(|line| Read { text: line.text.clone(), ..Read::default() }).collect();
    lyrics::place(&mut lines, &stage.heard.phrases);
    let lines = in_ticks(&app.state, &lines);
    edit_words(app, lines);
}

/// The next line begins now. The first tap of all plays the song from its beginning.
fn tap(app: &mut App) {
    if words(&app.state).is_empty() || busy(app) && app.state.stage.as_ref().is_none_or(|stage| stage.taps.is_none()) { return; }
    let Some(taps) = app.state.stage.as_ref().map(|stage| stage.taps) else { return };
    let Some(line) = taps else {
        if app.transport.state() != Moves::Stopped { app.act(Action::Stop); }
        begin(app, false);
        if let Some(stage) = stage(app) { stage.taps = Some(0); }
        return;
    };
    if !app.transport.playing() { return; }
    // A hand is a little later than the ear.
    let map = app.state.project.tempo_map(app.state.tempo.max(1.0));
    let now = map.ticks_in(0, (map.seconds(app.transport.tick()) - 0.08).max(0.0)).round() as u32;
    if line == 0 { remember(&mut app.state); }
    let lines = &mut pl::arr_mut(&mut app.state).timeline.lyrics;
    if line > 0 && lines[line - 1].end.is_none_or(|end| end > now || end <= lines[line - 1].start.unwrap_or(0)) { lines[line - 1].end = Some(now); }
    lines[line] = lyrics::Line { text: std::mem::take(&mut lines[line].text), start: Some(now), ..lyrics::Line::default() };
    let last = line + 1 == lines.len();
    if let Some(stage) = stage(app) { stage.taps = (!last).then_some(line + 1); }
}

/// Space, Enter and Escape on the stage. `false`: the key is somebody else's.
pub(crate) fn key(app: &mut App, key: &winit::keyboard::Key) -> bool {
    use winit::keyboard::{Key, NamedKey};
    if app.state.stage.is_none() || app.modal_open() || app.state.settings.open || app.state.playlist.popup.is_some() || app.state.playlist.edit.is_some() { return false; }
    match key {
        Key::Named(NamedKey::Escape) if app.state.stage.as_ref().is_some_and(|stage| stage.taps.is_some()) => {
            if let Some(stage) = stage(app) { stage.taps = None; }
            app.act(Action::Stop);
        }
        Key::Named(NamedKey::Escape) => act(app, Act::Open),
        Key::Named(NamedKey::Space) => act(app, Act::Sing),
        Key::Named(NamedKey::Enter) if app.state.stage.as_ref().is_some_and(|stage| stage.taps.is_some()) => act(app, Act::Tap),
        _ => {}
    }
    true
}

pub(crate) fn tick(app: &mut App) {
    // Another song was opened under it.
    if app.state.stage.is_none() { return close(app); }
    if app.state.stage.as_ref().is_some_and(|stage| stage.leaving) { return go(app); }
    if app.state.stage.as_ref().is_some_and(|stage| stage.splitting) && app.stem_job.is_none() && !app.modal_open() {
        if let Some(stage) = stage(app) { stage.splitting = false; }
        arrive(app);
        app.invalidate();
    }
    let heard = app.state.stage.as_ref().and_then(|stage| stage.listening.as_ref()).and_then(|heard| heard.try_recv().ok());
    if let Some((index, sig, heard)) = heard { listened(app, index, sig, heard); }
    written(app);
    // Headphones were plugged in, or pulled out.
    let now = output(app);
    if app.on_stage && !now.0.is_empty() && app.audio_rec.is_none() && app.state.stage.as_ref().is_some_and(|stage| stage.output != now) {
        let input = app.state.stage.as_ref().and_then(|stage| stage.microphone.clone());
        if let Some(stage) = stage(app) {
            if stage.output.0 != now.0 {
                let air = over_air();
                stage.ears = ears(&now.0, &air);
                stage.air = air.contains(&now.0) || input.as_ref().is_some_and(|input| air.contains(&input.device));
            }
            stage.output = now.clone();
        }
        if let Some(input) = input { let_out(app, &input); }
    }
    // The voice's own output was pulled out: it goes with the song again.
    if app.state.stage.as_ref().and_then(|stage| stage.out.as_ref()).is_some_and(voice_out::Playing::failed)
        && let Some(input) = app.state.stage.as_ref().and_then(|stage| stage.microphone.clone()) { let_out(app, &input); }
    tick_prepare(app);
    if let Some(stage) = stage(app) { stage.setlist.tick_preload(); }
    let raised = if app.on_stage {
        let (holes, margin) = (live_voice::voice().holes(), live_voice::voice().margin());
        stage(app).and_then(|stage| stage.watch_holes(holes, margin, Instant::now()))
    } else {
        None
    };
    if let Some(next) = raised {
        reopen_stage_block(app);
        say(app, format!("Buffer raised to {next} frames"));
    }
    let current_key = measure_key(&app.state);
    let mut expired = false;
    if let Some(stage) = stage(app)
        && stage.measured.as_ref().is_some_and(|(key, _)| current_key.as_ref() != Some(key))
    {
        stage.measured = None;
        live_voice::voice().set_measured_delay(None);
        expired = true;
    }
    let measured_outcome = app.state.stage.as_ref().and_then(|stage| stage.measuring.as_ref()).and_then(os_session::delay_probe::Job::try_recv);
    let mut finished_probe = false;
    if let Some(outcome) = measured_outcome {
        finished_probe = true;
        let calc = app.state.stage.as_ref().and_then(|stage| stage.calculated_ms);
        let text = outcome.message(calc);
        if let os_session::delay_probe::Outcome::Measured { total_ms, .. } = outcome {
            let secs = (total_ms / 1000.0) as f32;
            live_voice::voice().set_measured_delay(Some(secs));
            if let Some(stage) = stage(app) {
                stage.measuring = None;
                stage.measured = current_key.map(|key| (key, secs));
            }
        } else {
            live_voice::voice().set_measured_delay(None);
            if let Some(stage) = stage(app) {
                stage.measuring = None;
                stage.measured = None;
            }
        }
        say(app, text);
    }
    let playing = app.transport.state() == Moves::Playing;
    let (at, told, told2) = (app.transport.tick(), live_voice::voice().told(), live_voice::voice().told_second());
    let end = f64::from(pl::clips(&app.state).iter().filter(|clip| !clip.muted).map(|clip| clip.end()).max().unwrap_or(0) + app.state.project.beat_ticks());
    let shown_delay = app.state.stage.as_ref().and_then(|stage| stage.measured.as_ref().map(|(_, s)| *s)).unwrap_or(told.delay);
    // What is heard now was sung a moment ago, and its pitch took another to be found.
    let late = f64::from(shown_delay.max(0.0)) * 0.5 + 0.03;
    let sung = (at - late * app.state.tempo / 60.0 * f64::from(app.state.project.ppq)).max(0.0);
    let Some(stage) = stage(app) else { return };
    let duet = stage.second_microphone.is_some();
    let shown = stage.now != told || (duet && stage.now2 != told2) || playing;
    stage.now = told;
    stage.now2 = told2;
    if playing && stage.sings { stage.follow_pair(sung, told, duet.then_some(told2), Instant::now()); }
    let stopped = !playing && stage.sings;
    if stopped {
        let long = stage.began.is_some_and(|began| began.elapsed().as_secs() > 2);
        (stage.sings, stage.over, stage.kept) = (false, long, stage.kept || long);
    }
    if told.sung > 0.0 { stage.note = Some((if told.tuned > 0.0 { told.tuned } else { told.sung }).round() as i32); }
    let (insert, insert2, endless, sounds) = (stage.insert, stage.insert2.filter(|_| duet), stage.alone && stage.sings, stage.sounds);
    // Without a song a take ends when its singer says so.
    if playing && at >= end && end > 0.0 && !endless { app.act(Action::Stop); }
    // The song's key was changed under the voice.
    if sounds.is_some_and(|sounds| sounds != sound_of(&app.state)) { sound(app); }
    if !playing && !busy(app) {
        dress(app);
        // After listening the microphone(s) are open again.
        if app.on_stage {
            let mut rearm = Vec::new();
            if let Some(insert) = insert && !app.state.mixer.recording.armed.contains(&insert) { rearm.push(insert); }
            if let Some(insert2) = insert2 && !app.state.mixer.recording.armed.contains(&insert2) { rearm.push(insert2); }
            if !rearm.is_empty() {
                let _ = app.arm_to_record(&rearm, true);
                app.state.rec.armed = false;
            }
        }
    }
    if shown || stopped || expired || finished_probe || raised.is_some() { app.invalidate(); }
}

fn listened(app: &mut App, index: u16, sig: Option<(u64, u64)>, heard: Heard) {
    let Some((_, clip)) = app.state.stage.as_ref().and_then(|stage| stage.original.clone()) else { return };
    app.state.project.karaoke_vocal = Some(os_model::KaraokeVocal {
        channel: Some(index),
        file_sig: sig,
        notes: heard.notes.clone(),
        phrases: heard.phrases.iter().map(|phrase| (phrase.start, phrase.end)).collect(),
    });
    let notes: Vec<Note> = heard.notes.iter().map(|(start, end, pitch)| Note { start: tick_of(&app.state, &clip, *start), end: tick_of(&app.state, &clip, *end), pitch: *pitch, met: 0.0 }).collect();
    let Some(stage) = stage(app) else { return };
    let mut pitches: Vec<f32> = notes.iter().map(|note| note.pitch).collect();
    pitches.sort_by(f32::total_cmp);
    if !pitches.is_empty()
        && let (Some(low), Some(high)) = (pitches.get(pitches.len() / 40), pitches.get(pitches.len() - 1 - pitches.len() / 40))
    {
        let middle = (low + high) / 2.0;
        (stage.low, stage.high) = ((low - 2.0).min(middle - 7.0), (high + 2.0).max(middle + 7.0));
    }
    (stage.notes, stage.heard, stage.listening) = (notes, heard, None);
    // Words that came before what the singer sings was known.
    if words(&app.state).iter().any(|line| line.start.is_none()) { place(app); }
    // None came: they are written by ear, unless that needs a download or the user brought their own files.
    let (wanted, own) = app.state.stage.as_ref().map_or((None, false), |stage| (stage.wanted, stage.own));
    if !own && (wanted.is_some() || words(&app.state).is_empty() && heard_words::installed()) { write(app, wanted.unwrap_or(0)); }
    app.invalidate();
}

impl Stage {
    /// The pitch in the octave of `near`.
    fn folded(pitch: f32, near: f32) -> f32 { pitch - 12.0 * ((pitch - near) / 12.0).round() }

    /// What is sung now against what is to be sung.
    fn follow(&mut self, at: f64, told: Told, now: Instant) {
        self.follow_pair(at, told, None, now);
    }

    fn follow_pair(&mut self, at: f64, told: Told, told2: Option<Told>, now: Instant) {
        let passed = self.at.replace(now).map_or(0.0, |before| now.saturating_duration_since(before).as_secs_f64()).min(0.1);
        let wide = (at - std::mem::replace(&mut self.before, at)).clamp(0.0, passed * 2000.0);
        let k = self.notes.partition_point(|note| note.end < at);
        let note = self.notes.get(k).filter(|note| note.start <= at + wide).map(|note| note.pitch);
        let aim = note.unwrap_or(self.trail.back().map_or((self.low + self.high) / 2.0, |last| last.1));
        let sung = (told.sung > 0.0).then(|| Stage::folded(told.sung, aim));
        let right = note.zip(sung).is_some_and(|(note, sung)| (note - sung).abs() < 0.75);
        if note.is_some() {
            self.asked += passed;
            if right { self.met += passed; self.notes[k].met = (self.notes[k].met + wide).min(self.notes[k].end - self.notes[k].start); }
        }
        if let Some(sung) = sung {
            if self.trail.len() == 1024 { self.trail.pop_front(); }
            self.trail.push_back((at, sung, right));
        }
        if let Some(told2) = told2 {
            let aim2 = note.unwrap_or(self.trail2.back().map_or((self.low + self.high) / 2.0, |last| last.1));
            let sung2 = (told2.sung > 0.0).then(|| Stage::folded(told2.sung, aim2));
            let right2 = note.zip(sung2).is_some_and(|(note, sung)| (note - sung).abs() < 0.75);
            if note.is_some() && right2 { self.met2 += passed; }
            if let Some(sung2) = sung2 {
                if self.trail2.len() == 1024 { self.trail2.pop_front(); }
                self.trail2.push_back((at, sung2, right2));
            }
        }
    }

    /// Out of a hundred. Nobody meets every start of every note: nine tenths are all of it.
    fn points(&self) -> Option<u32> { (self.asked > 2.0).then(|| (self.met / self.asked / 0.9 * 100.0).round().clamp(0.0, 100.0) as u32) }
    fn points2(&self) -> Option<u32> { (self.asked > 2.0).then(|| (self.met2 / self.asked / 0.9 * 100.0).round().clamp(0.0, 100.0) as u32) }

    /// Counts holes (and any silent growth of `Reader::margin`). Three within 10 seconds raise the karaoke buffer
    /// from 32 to 64, then to 128, and never back down during the evening.
    fn watch_holes(&mut self, holes: u64, margin: u32, now: Instant) -> Option<u32> {
        if holes < self.last_holes { self.last_holes = holes; }
        let mut added = holes.saturating_sub(self.last_holes);
        if added == 0 && margin > self.last_margin { added = 1; }
        self.last_holes = holes;
        self.last_margin = margin;
        if !low_latency_pref() {
            self.hole_times.clear();
            return None;
        }
        while self.hole_times.front().is_some_and(|&t| now.saturating_duration_since(t) > HOLE_WINDOW) {
            self.hole_times.pop_front();
        }
        for _ in 0..added.min(HOLE_LIMIT as u64) { self.hole_times.push_back(now); }
        if self.hole_times.len() < HOLE_LIMIT { return None; }
        let next = next_block(effective_block(Some(self)))?;
        self.floor_block = next;
        self.hole_times.clear();
        Some(next)
    }
}

// What it looks like.

const DEEP: [Color; 2] = [Color::rgb(0x35265f), Color::rgb(0x0b0b14)];
const LIGHT: Color = Color::rgb(0xffffff);
/// What a control stands on, so that it can be read before the brightest lamp of a place.
const UNDER: Color = Color::rgb(0x0a0a0f).with_alpha(184);
const WARM: Color = Color::rgb(0xffc15e);
const MINT: Color = Color::rgb(0x6fe3b4);
const SKY: Color = Color::rgb(0x63c5ff);
const PINK: Color = Color::rgb(0xff6fae);
const RED: Color = Color::rgb(0xff5a50);

pub(crate) fn shown(s: &State) -> bool { s.stage.is_some() && s.native_view.is_none() }

/// Paints the stage over the whole window.
/// How much of the bottom the controls take; the program's notes stand above it.
pub(crate) const FOOT: f32 = 148.0;

pub(crate) fn paint(ui: &mut Ui, s: &State, f: &FrameInfo) {
    let Some(stage) = s.stage.as_deref() else { return };
    let language = Language::current();
    let (w, h) = ui.c.size();
    let all = Rect::new(0.0, 0.0, w, h);
    ui.hit(all, Action::Swallow, "");
    let empty = crate::new_tracks::empty(s) && !stage.alone;
    let song = if empty || stage.alone { String::new() } else { title(s) };
    if !crate::stage_places::paint(ui.c, &song) { ui.c.fill_rect_gradient(all, DEEP[0], DEEP[1], 0.0); }
    head(ui, s, stage, w);
    let at = f.visual_tick;
    let feet = h - FOOT;
    if stage.alone && !stage.splitting && (f.playing || !stage.over) {
        voice(ui, stage, Rect::new(w * 0.06, 96.0, w * 0.88, feet - 104.0));
        return foot(ui, s, stage, f, w, h);
    }
    if empty || stage.splitting {
        let middle = Rect::new(0.0, 96.0, w, feet - 96.0);
        if empty {
            ui.c.text_center(Font::new(34).bold(), Rect::new(0.0, middle.cy() - 84.0, w, 44.0), LIGHT, language.text("Which song do you want to sing?"));
            button(ui, Rect::new(w / 2.0 - 110.0, middle.cy() - 8.0, 220.0, 48.0), Act::Song, language.text("Choose a song"), true);
            button(ui, Rect::new(w / 2.0 - 110.0, middle.cy() + 52.0, 220.0, 48.0), Act::Alone, language.text("Just sing"), false);
            button(ui, Rect::new(w / 2.0 - 110.0, middle.cy() + 112.0, 220.0, 48.0), Act::OwnFiles, language.text("My own files"), false);
        } else {
            button(ui, Rect::new(w / 2.0 - 110.0, middle.cy() + 52.0, 220.0, 48.0), Act::UseAsIs, language.text("Use it as it is"), false);
        }
        foot(ui, s, stage, f, w, h);
        if stage.setlist.open {
            let y = if cfg!(target_os = "macos") && s.studio { 30.0 } else { 18.0 };
            crate::stage_setlist::paint(ui, s, &stage.setlist, y, w, h);
        }
        return;
    }
    let lane = Rect::new(w * 0.05, 84.0, w * 0.9, ((feet - 84.0) * 0.36).max(96.0));
    if !stage.notes.is_empty() { notes(ui, s, stage, lane, at); }
    let top = if stage.notes.is_empty() { 96.0 } else { lane.bottom() + 8.0 };
    let place = Rect::new(w * 0.06, top, w * 0.88, feet - top - 8.0);
    if stage.over && !f.playing { ended(ui, stage, place); } else { lines(ui, s, stage, place, at, f.playing); }
    foot(ui, s, stage, f, w, h);
    if stage.setlist.open {
        let y = if cfg!(target_os = "macos") && s.studio { 30.0 } else { 18.0 };
        crate::stage_setlist::paint(ui, s, &stage.setlist, y, w, h);
    }
}

/// What was known of the song on the stage goes; the microphone, the voice and its outputs stay as they are.
fn clear(stage: &mut Stage) {
    (stage.insert, stage.original, stage.listening, stage.writing, stage.wanted) = (None, None, None, None, None);
    stage.was.clear();
    (stage.pending_lyrics, stage.taps, stage.dressed, stage.at) = (None, None, None, None);
    (stage.insert2, stage.dressed2, stage.met2) = (None, None, 0.0);
    (stage.splitting, stage.alone, stage.own, stage.sings, stage.over, stage.kept) = (false, false, true, false, false, false);
    (stage.asked, stage.met, stage.before) = (0.0, 0.0, 0.0);
    stage.heard = Heard::default();
    stage.notes.clear();
    stage.trail.clear();
    stage.trail2.clear();
    stage.setlist.samples.clear();
}

/// A song of the setlist. The first one takes the place of whatever was open, which is asked about if nobody saved it;
/// from song to song nothing is asked: they are the setlist's, and a take stays a file.
pub(crate) fn select_setlist_song(app: &mut App, index: usize) {
    if app.state.stage.as_ref().is_none_or(|stage| index >= stage.setlist.list.songs.len()) { return; }
    if app.state.stage.as_ref().is_some_and(|stage| stage.setlist.holds) { return setlist_song(app, index); }
    app.ask_discard("opening another project", crate::dialog::Next::SetlistSong(index));
}

/// The same without asking: the microphone, the autotune and the outputs never close.
pub(crate) fn setlist_song(app: &mut App, index: usize) {
    let Some(stage) = app.state.stage.as_ref() else { return };
    let Some(song) = stage.setlist.list.songs.get(index).cloned() else { return };
    let status = stage.setlist.status(index);
    let previous = stage.setlist.current.filter(|&at| at != index);
    if status == os_live::karaoke::SongStatus::Missing { return say(app, "A file for this song is missing"); }
    if let Some(path) = &song.project && let Err((reason, _)) = os_session::project_io::read(std::path::Path::new(path)) {
        return say(app, format!("Could not open {}: {reason}", song.title));
    }
    stop_preparing(app);
    // Its last word comes in a moment; until then it needs the project it works in.
    if app.stem_job.is_some() { return; }
    // The outgoing song remembers how it was transposed, and the next one is not.
    if let Some(at) = previous {
        let semitones = i32::from(crate::practice::semitones());
        if let Some(song) = stage_song(app, at) { song.transpose = semitones; }
    }
    if app.transport.state() != Moves::Stopped { app.act(Action::Stop); }
    // The track that brought the microphone goes with its project: from here on it comes by itself.
    if app.state.stage.as_ref().is_some_and(|stage| stage.stream.is_none())
        && let Some(input) = app.state.stage.as_ref().and_then(|stage| stage.microphone.clone())
        && !input.asio && !crate::transport::is_headless()
        && let Ok(stream) = crate::capture::open_input(&input.device)
        && let Some(stage) = self::stage(app) { stage.stream = Some(stream); }
    let mut prepared = self::stage(app).and_then(|stage| stage.setlist.take_prepared(index));
    if let Some(stage) = self::stage(app) {
        clear(stage);
        (stage.setlist.current, stage.setlist.holds, stage.setlist.open) = (Some(index), true, false);
        stage.setlist.reveal(index);
        stage.setlist.samples = prepared.as_mut().map(|song| std::mem::take(&mut song.samples)).unwrap_or_default();
    }
    if let Some(path) = &song.project {
        app.open(PathBuf::from(path));
        app.state.message = None;
    } else {
        // A project of its own: saved, it is never written over the song before.
        app.start_no_tracks();
        app.state.message = None;
        let paths: Vec<PathBuf> = song.backing_track.iter().chain(&song.stems).map(PathBuf::from).collect();
        let imported = crate::new_tracks::import_own_stems(app, &paths, prepared.as_ref().map(|song| (song.bpm, song.key)));
        let singers = os_live::karaoke::vocal_stem_indices(&paths);
        let channel = (paths.len() > 1 && singers.len() == 1).then(|| imported.iter().find(|(_, path)| *path == paths[singers[0]]).map(|(channel, _)| *channel)).flatten();
        let heard = prepared.as_mut().and_then(|song| song.heard.take());
        app.state.project.karaoke_vocal = Some(os_model::KaraokeVocal {
            channel,
            file_sig: prepared.as_ref().and_then(|song| song.vocal_sig),
            phrases: heard.as_ref().map(|heard| heard.phrases.iter().map(|phrase| (phrase.start, phrase.end)).collect()).unwrap_or_default(),
            notes: heard.map(|heard| heard.notes).unwrap_or_default(),
        });
        // After the tempo: their times are ticks of the song.
        match prepared.and_then(|song| song.lyrics) {
            Some(read) => { let lines = in_ticks(&app.state, &read); pl::arr_mut(&mut app.state).timeline.lyrics = lines; }
            None => if let Some(path) = &song.lyrics_file { words_file(app, std::path::Path::new(path)); }
        }
        if status == os_live::karaoke::SongStatus::NeedsPrepare { say(app, "Song not prepared yet — open Setlist and click Prepare"); }
    }
    app.state.song_mode = true;
    app.state.playlist.pos = 0;
    app.state.piano.dirty = true;
    hear_singer(app);
    singer(app);
    let steps = song.transpose.clamp(-12, 12) as i8 - crate::practice::semitones();
    if steps != 0 { crate::practice::step_key(steps); }
    sound(app);
    if let Some(stage) = self::stage(app) { stage.setlist.tick_preload(); }
    app.invalidate();
}

fn stage_song(app: &mut App, index: usize) -> Option<&mut os_live::Song> { stage(app)?.setlist.list.songs.get_mut(index) }

pub(crate) fn next_setlist_song(app: &mut App) {
    let next = app.state.stage.as_ref().and_then(|s| s.setlist.next_playable());
    if let Some(index) = next {
        select_setlist_song(app, index);
    } else {
        say(app, "No next playable song in the setlist");
    }
}

pub(crate) fn prepare_setlist(app: &mut App) {
    let dir = app.state.stage.as_ref().and_then(|s| s.setlist.prepare_dir.clone());
    if let Some(dir) = dir {
        prepare_setlist_in(app, dir);
    } else {
        use crate::filedlg::{FileDlg, Mode};
        app.file_dialog(
            FileDlg::new(Mode::Folder, "Choose folder for prepared songs", "karaoke-prepare", crate::dialog::Then::StageSetlistPrepareDir),
        );
    }
}

/// Each song that is prepared needs the project for itself: what is open and not saved is asked about first.
pub(crate) fn prepare_setlist_in(app: &mut App, dir: PathBuf) {
    if app.state.stage.as_ref().is_some_and(|stage| stage.setlist.holds) { return start_preparing(app, dir); }
    app.ask_discard("opening another project", crate::dialog::Next::SetlistPrepare(dir));
}

pub(crate) fn start_preparing(app: &mut App, dir: PathBuf) {
    stop_preparing(app);
    let Some(stage) = stage(app) else { return };
    let count = stage.setlist.start_prepare(dir);
    if count == 0 { return say(app, "All songs are already ready"); }
    stage.setlist.current = None;
    say(app, format!("Preparing {count} song(s)..."));
    tick_prepare(app);
}

/// The song that was being prepared waits for its turn again.
fn stop_preparing(app: &mut App) {
    if app.state.stage.as_ref().is_none_or(|stage| stage.prepare_step == PrepareStep::Idle) { return; }
    if app.stem_job.is_some() { crate::stem_separation::cancel(app); }
    let Some(stage) = stage(app) else { return };
    (stage.writing, stage.wanted, stage.listening, stage.splitting, stage.prepare_step) = (None, None, None, false, PrepareStep::Idle);
    if let Some(at) = stage.setlist.preparing { stage.setlist.requeue_prepare(at); }
}

/// One song after the other, each in a project of its own: separated, its singer listened to, its words written, saved.
/// Not while somebody sings, nor while a song of the setlist waits on the stage for its singer.
fn tick_prepare(app: &mut App) {
    let Some(on) = app.state.stage.as_deref() else { return };
    let (step, at) = (on.prepare_step, on.setlist.preparing);
    let singing = app.transport.playing() || app.audio_rec.is_some() || on.sings;
    if step != PrepareStep::Idle && (singing || at.is_none()) { return stop_preparing(app); }
    if singing || on.setlist.current.is_some() {
        if let Some(stage) = stage(app) { let _ = stage.setlist.next_to_prepare(true); }
        return;
    }
    if app.stem_job.is_some() || app.modal_open() { return; }
    let busy = on.splitting || on.listening.is_some() || on.wanted.is_some() || on.writing.is_some();
    let next = match step {
        PrepareStep::Idle => {
            let Some(at) = stage(app).and_then(|stage| stage.setlist.next_to_prepare(false)) else { return };
            let audio = app.state.stage.as_ref().and_then(|stage| stage.setlist.list.songs.get(at)).and_then(|song| song.backing_track.clone());
            if let Some(stage) = stage(app) { clear(stage); stage.setlist.holds = true; }
            app.start_no_tracks();
            app.state.message = None;
            let Some(clip) = audio.and_then(|audio| crate::new_tracks::import_song(app, std::path::Path::new(&audio))) else { return not_prepared(app, at) };
            if let Some(stage) = stage(app) { (stage.splitting, stage.own, stage.prepare_step) = (true, false, PrepareStep::Splitting); }
            return crate::stem_separation::selected(app, clip, parts());
        }
        _ if busy => return,
        // Without its singer apart it is no karaoke, unless somebody said to use it as it is.
        PrepareStep::Splitting => match (on.original.is_some() || on.own, at) {
            (false, Some(at)) => return not_prepared(app, at),
            _ => PrepareStep::Listening,
        },
        // `listened` writes the words by itself, when there is something to write them with.
        PrepareStep::Listening => PrepareStep::Transcribing,
        PrepareStep::Transcribing => PrepareStep::Saving,
        PrepareStep::Saving => {
            let (Some(at), Some(dir)) = (at, on.setlist.prepare_dir.clone()) else { return };
            let title = on.setlist.list.songs.get(at).map(|song| song.title.clone()).unwrap_or_default();
            let _ = std::fs::create_dir_all(&dir);
            let target = crate::stage_setlist::safe_project_path(&dir, &title);
            app.save_to(target.clone());
            if !target.is_file() { return not_prepared(app, at); }
            if let Some(stage) = stage(app) { stage.setlist.finish_prepared(at, target); }
            app.invalidate();
            PrepareStep::Idle
        }
    };
    if let Some(stage) = stage(app) { stage.prepare_step = next; }
}

/// Song `index` could not be prepared: the others are, unless they need what is not on this computer.
fn not_prepared(app: &mut App, index: usize) {
    let title = stage_song(app, index).map(|song| song.title.clone()).unwrap_or_default();
    if let Some(stage) = stage(app) {
        (stage.prepare_step, stage.setlist.preparing) = (PrepareStep::Idle, None);
        if !crate::stem_separation::at_hand(parts()) { stage.setlist.prepare_queue.clear(); }
    }
    say(app, format!("Could not prepare {title}"));
}

fn head(ui: &mut Ui, s: &State, stage: &Stage, w: f32) {
    let language = Language::current();
    // Under the system's own window buttons, where the window has them.
    let y = if cfg!(target_os = "macos") && s.studio { 30.0 } else { 18.0 };
    let close = Rect::new(20.0, y, 34.0, 34.0);
    let hot = ui.hit(close, Action::Stage(Act::Open), language.text("Close"));
    ui.c.fill_circle(close.cx(), close.cy(), 17.0, UNDER);
    ui.c.fill_circle(close.cx(), close.cy(), 17.0, LIGHT.with_alpha(if hot { 46 } else { 22 }));
    glyphs::draw(ui, &glyphs::CLOSE, close, 14.0, LIGHT);
    let empty_song = crate::new_tracks::empty(s) && !stage.alone;
    let setlist_x = if empty_song || stage.alone {
        66.0
    } else {
        let words = Rect::new(66.0, y, 96.0, 34.0);
        button(ui, words, Act::Words, language.text("Words"), false);
        if let Some(job) = stage.writing.as_ref().filter(|job| !job.lines.is_empty()) { bar(ui, Rect::new(words.x + 12.0, words.bottom() - 5.0, words.w - 24.0, 3.0), job.done); }
        172.0
    };
    button(ui, Rect::new(setlist_x, y, 96.0, 34.0), Act::Setlist(crate::stage_setlist::SAct::Toggle), language.text("Setlist"), stage.setlist.open);
    let mut picture = Rect::new(setlist_x + 106.0, y, 34.0, 34.0);
    if stage.setlist.next_playable().is_some() {
        button(ui, Rect::new(picture.x, y, 80.0, 34.0), Act::Setlist(crate::stage_setlist::SAct::Next), language.text("Next"), false);
        picture.x += 90.0;
    }
    let hot = ui.hit(picture, Action::Stage(Act::Places), language.text("The picture behind the words"));
    ui.c.fill_circle(picture.cx(), picture.cy(), 17.0, UNDER);
    ui.c.fill_circle(picture.cx(), picture.cy(), 17.0, LIGHT.with_alpha(if hot { 46 } else { 22 }));
    glyphs::draw(ui, &glyphs::PICTURE, picture, 17.0, LIGHT);
    if empty_song { return; }
    if !stage.alone {
        let name = title(s);
        ui.c.push_clip(Rect::new(w * 0.25, 0.0, w * 0.5, 70.0));
        ui.c.text_center(Font::new(18).bold(), Rect::new(w * 0.25, y, w * 0.5, 34.0), LIGHT.with_alpha(210), &name);
        ui.c.pop_clip();
    }
    let Some(input) = &stage.microphone else { return };
    // How late it comes back, measured. What the air adds is not in it unless measured with the sweep.
    let measured = stage.measured.as_ref().map(|(_, secs)| *secs);
    let late = measured.unwrap_or(stage.now.delay) * 1000.0;
    let slow = stage.air || late > 35.0 && stage.ears != 2;
    let mut text = input.device.clone();
    if let Some(sec) = &stage.second_microphone { text = format!("{text}  ·  {} + {}", input.label(), sec.label()); }
    if let Some(out) = &stage.out { text = format!("{text}  →  {}", out.name); }
    if late > 0.0 && (stage.ears != 2 && !stage.air || measured.is_some()) { text = format!("{text}  ·  {late:.0} ms"); }
    let font = Font::new(14);
    let text = ui.c.shorten(font, &text, 300.0).into_owned();
    let loud = if stage.ears == 2 { 0.0 } else { 116.0 };
    let wide = ui.c.text_width(font, &text) + 58.0 + loud;
    let r = Rect::new(w - 20.0 - wide, y, wide, 34.0);
    let menu = Rect::new(r.x, r.y, r.w - if loud > 0.0 { loud + 4.0 } else { 0.0 }, r.h);
    let hot = ui.hit(menu, Action::Stage(Act::Microphone), language.text("Microphone"));
    ui.c.fill_rrect(r, 17.0, UNDER);
    ui.c.fill_rrect(r, 17.0, LIGHT.with_alpha(if hot { 46 } else { 22 }));
    let level = (stage.now.level.max(1e-4).log10() * 20.0 + 50.0) / 50.0;
    ui.c.fill_circle(r.x + 20.0, r.cy(), 5.0 + 6.0 * level.clamp(0.0, 1.0), if stage.now.level > 0.98 { PINK } else { MINT }.with_alpha(220));
    ui.c.text_mid(font, r.x + 38.0, r.cy(), if slow { WARM } else { LIGHT }, &text);
    if loud > 0.0 {
        // Its own level, in the microphone's own place.
        let bar = Rect::new(r.right() - loud - 4.0, r.y, loud, r.h);
        let hot = ui.hit(bar, Action::Stage(Act::Voice), language.text("Voice"));
        let (from, to) = (bar.x + 8.0, bar.right() - 8.0);
        let at = from + (to - from) * stage.voice;
        ui.c.fill_rrect(Rect::new(from, bar.cy() - 2.0, to - from, 4.0), 2.0, LIGHT.with_alpha(50));
        ui.c.fill_rrect(Rect::new(from, bar.cy() - 2.0, at - from, 4.0), 2.0, MINT);
        ui.c.fill_circle(at, bar.cy(), if hot || stage.dragging { 8.0 } else { 7.0 }, LIGHT);
    }
    if slow {
        let font = Font::new(13);
        let text = language.text("Wireless headphones are late: use a cable");
        let wide = ui.c.text_width(font, text);
        ui.c.text_mid(font, w - 24.0 - wide, y + 46.0, WARM, text);
    }
}

fn button(ui: &mut Ui, r: Rect, act: Act, label: &str, main: bool) {
    let hot = ui.hit(r, Action::Stage(act), label.to_owned());
    let radius = r.h / 2.0;
    if main { ui.c.fill_rect_gradient(r, WARM.shade(if hot { 0.12 } else { 0.04 }), WARM.shade(-0.1), radius); } else {
        ui.c.fill_rrect(r, radius, UNDER);
        ui.c.fill_rrect(r, radius, LIGHT.with_alpha(if hot { 46 } else { 22 }));
    }
    ui.c.text_center(Font::new(if r.h > 40.0 { 17 } else { 14 }).bold(), r, if main { Color::rgb(0x241a08) } else { LIGHT }, label);
}

/// The song's notes run to the line at which they are sung; what is sung draws its own beside them.
fn notes(ui: &mut Ui, s: &State, stage: &Stage, lane: Rect, at: f64) {
    let wide = 6.5 * s.tempo.max(20.0) / 60.0 * f64::from(s.project.ppq.max(1));
    let x = |tick: f64| lane.x + lane.w * (0.28 + ((tick - at) / wide) as f32);
    let each = lane.h / (stage.high - stage.low).max(1.0);
    let y = |pitch: f32| lane.bottom() - (pitch - stage.low) * each;
    let thick = (each * 1.1).clamp(7.0, 18.0);
    ui.c.push_clip(lane);
    let from = stage.notes.partition_point(|note| x(note.end) < lane.x);
    for note in stage.notes[from..].iter().take_while(|note| x(note.start) < lane.right()) {
        let r = Rect::new(x(note.start), y(note.pitch) - thick / 2.0, (x(note.end) - x(note.start)).max(thick * 0.8), thick);
        let edge = ((r.x - lane.x) / 60.0).min((lane.right() - r.x) / 90.0).clamp(0.15, 1.0);
        ui.c.fill_rrect(r, thick / 2.0, LIGHT.with_alpha((if note.end < at { 40.0 } else { 74.0 } * edge) as u8));
        let part = (note.met / (note.end - note.start).max(1.0)).clamp(0.0, 1.0) as f32;
        if part > 0.05 {
            ui.c.push_clip(Rect::new(r.x, r.y, r.w * if part > 0.8 { 1.0 } else { part }, r.h));
            ui.c.fill_rrect(r, thick / 2.0, MINT.with_alpha((220.0 * edge) as u8));
            ui.c.pop_clip();
        }
    }
    let now = x(at);
    ui.c.fill_rect(Rect::new(now - 1.0, lane.y, 2.0, lane.h), LIGHT.with_alpha(46));
    // Pieces without a jump: over a breath nothing is drawn.
    let gap = wide * 0.03;
    let draw_trail = |ui: &mut Ui, trail: &VecDeque<(f64, f32, bool)>, sung_pitch: f32, color: Color| {
        let mut piece: Vec<(f32, f32)> = Vec::new();
        let mut last: Option<(f64, f32)> = None;
        for &(tick, pitch, _) in trail.iter().filter(|(tick, ..)| x(*tick) > lane.x - 20.0) {
            if last.is_some_and(|last| tick - last.0 > gap || (pitch - last.1).abs() > 3.0) {
                if piece.len() > 1 { ui.c.rounded_polyline(&piece, 3.0, color); }
                piece.clear();
            }
            piece.push((x(tick), y(pitch.clamp(stage.low, stage.high))));
            last = Some((tick, pitch));
        }
        if piece.len() > 1 { ui.c.rounded_polyline(&piece, 3.0, color); }
        if sung_pitch > 0.0 {
            let near = trail.back().map_or((stage.low + stage.high) / 2.0, |last| last.1);
            let place = y(Stage::folded(sung_pitch, near).clamp(stage.low, stage.high));
            ui.c.fill_circle(now, place, 11.0, color.with_alpha(60));
            ui.c.fill_circle(now, place, 6.0, color);
        }
    };
    draw_trail(ui, &stage.trail, stage.now.sung, WARM);
    if stage.second_microphone.is_some() { draw_trail(ui, &stage.trail2, stage.now2.sung, SKY); }
    ui.c.pop_clip();
}

/// A line in one row or two, as large as it goes.
fn rows(ui: &mut Ui, text: &str, largest: u16, w: f32, h: f32) -> (Font, Vec<String>) {
    let half = {
        let words: Vec<&str> = text.split_whitespace().collect();
        let cut = (1..words.len()).min_by_key(|k| (words[..*k].join(" ").chars().count() as i64 * 2 - text.chars().count() as i64).abs());
        cut.map(|k| vec![words[..k].join(" "), words[k..].join(" ")])
    };
    let mut size = largest;
    loop {
        let font = Font::new(size).bold();
        if ui.c.text_width(font, text) <= w || size <= 16 && half.is_none() { return (font, vec![text.to_owned()]); }
        if let Some(half) = &half && (size < largest * 3 / 4 || size <= 16) && f32::from(size) * 2.5 < h && half.iter().all(|row| ui.c.text_width(font, row) <= w || size <= 16) { return (font, half.clone()); }
        size -= if size > 40 { 4 } else { 2 };
        if size < 14 { return (Font::new(14).bold(), vec![text.to_owned()]); }
    }
}

/// How much of a line has been sung at `at`.
fn sung(line: &lyrics::Line, until: f64, stage: &Stage, at: f64) -> f32 {
    let Some(start) = line.start.map(f64::from) else { return 0.0 };
    let end = line.end.map_or(until, f64::from).max(start + 1.0);
    if at <= start { return 0.0; }
    if at >= end { return 1.0; }
    if line.words.len() > 1 {
        // By the letters before each word.
        let lengths: Vec<usize> = line.text.split_whitespace().map(|word| word.chars().count() + 1).collect();
        let all = lengths.iter().sum::<usize>().max(1) as f64;
        let k = line.words.partition_point(|word| f64::from(*word) <= at).clamp(1, lengths.len());
        let (from, to) = (f64::from(line.words[k - 1]), line.words.get(k).map_or(end, |word| f64::from(*word)));
        let before = lengths[..k - 1].iter().sum::<usize>() as f64;
        return ((before + lengths[k - 1] as f64 * ((at - from) / (to - from).max(1.0)).clamp(0.0, 1.0)) / all) as f32;
    }
    // It waits where the singer takes a breath.
    let (mut before, mut all) = (0.0, 0.0);
    for note in stage.notes.iter().filter(|note| note.end > start && note.start < end) {
        let long = note.end.min(end) - note.start.max(start);
        all += long;
        before += long.min((at - note.start.max(start)).max(0.0));
    }
    if all > (end - start) * 0.3 { (before / all) as f32 } else { ((at - start) / (end - start)) as f32 }
}

/// The box in which a line is put right, in the line's place.
pub(crate) fn edit_box(ui: &mut Ui, edit: &pl::TextEdit) {
    let font = Font::new(30).bold();
    let (w, h) = ((ui.c.size().0 * 0.8).min(1000.0), ui.c.line_height(font) + 20.0);
    let r = Rect::new((edit.at.0 - w / 2.0).round(), (edit.at.1 - h / 2.0).round(), w, h);
    ui.hit(r, Action::Swallow, "");
    ui.c.fill_rrect(r, 12.0, DEEP[1]);
    ui.c.stroke_rrect(r, 12.0, 1.5, WARM);
    crate::views::playlist::inline_text(ui, edit, r.inset(8.0), font, LIGHT);
}

/// How much is done, from 0 to 1.
fn bar(ui: &mut Ui, r: Rect, done: f32) {
    ui.c.fill_rrect(r, r.h / 2.0, LIGHT.with_alpha(40));
    let long = r.w * done.clamp(0.0, 1.0);
    if long > 0.0 { ui.c.fill_rrect(Rect::new(r.x, r.y, long.max(r.h), r.h), r.h / 2.0, WARM); }
}

/// The words are on their way.
fn writing(ui: &mut Ui, stage: &Stage, place: Rect) {
    let language = Language::current();
    let job = stage.writing.as_ref();
    let mega = |bytes: u64| (bytes + 500_000) / 1_000_000;
    let (text, done) = match job.and_then(|job| job.download) {
        Some((count, of)) => (format!("{}  {} / {} MB", language.text("Downloading..."), mega(count), mega(of)), count as f32 / of.max(1) as f32),
        None => (language.text("Writing the words...").to_owned(), job.map_or(0.0, |job| job.done)),
    };
    let y = place.cy() - 56.0;
    ui.c.text_center(Font::new(22).bold(), Rect::new(place.x, y, place.w, 32.0), LIGHT, &text);
    bar(ui, Rect::new(place.cx() - 160.0, y + 46.0, 320.0, 6.0), done);
    button(ui, Rect::new(place.cx() - 60.0, y + 72.0, 120.0, 38.0), Act::Unwrite, language.text("Stop"), false);
}

fn lines(ui: &mut Ui, s: &State, stage: &Stage, place: Rect, at: f64, playing: bool) {
    let language = Language::current();
    let words = words(s);
    if words.is_empty() {
        if stage.writing.is_some() || stage.wanted.is_some() { return writing(ui, stage, place); }
        if stage.sings { return; }
        let y = place.cy() - 56.0;
        button(ui, Rect::new(place.cx() - 230.0, y, 460.0, 48.0), Act::Write(0), &by_ear(language), true);
        button(ui, Rect::new(place.cx() - 230.0, y + 60.0, 222.0, 48.0), Act::Paste, language.text("Paste the words"), false);
        button(ui, Rect::new(place.cx() + 8.0, y + 60.0, 222.0, 48.0), Act::WordsFile, language.text("Open .lrc or .txt..."), false);
        return;
    }
    if let Some(line) = stage.taps {
        let (font, rows) = rows(ui, &words[line].text, 52, place.w, place.h * 0.5);
        let tall = ui.c.line_height(font);
        let mut y = place.cy() - tall * rows.len() as f32 / 2.0;
        for row in &rows { ui.c.text_center(font, Rect::new(place.x, y, place.w, tall), LIGHT, row); y += tall; }
        return ui.c.text_center(Font::new(17), Rect::new(place.x, y + 18.0, place.w, 26.0), WARM, language.text("Press Enter as this line begins"));
    }
    if words.iter().all(|line| line.start.is_none()) {
        // No singer told where they belong.
        let tall = 34.0;
        let count = ((place.h - 70.0) / tall).max(1.0) as usize;
        for (k, line) in words.iter().take(count).enumerate() {
            ui.c.text_center(Font::new(22).bold(), Rect::new(place.x, place.y + k as f32 * tall, place.w, tall), LIGHT.with_alpha(200), &line.text);
        }
        if !stage.sings { button(ui, Rect::new(place.cx() - 110.0, place.bottom() - 52.0, 220.0, 44.0), Act::Tap, language.text("Time them by hand"), true); }
        return;
    }
    let beat = f64::from(s.project.beat_ticks().max(1));
    let begins = |k: usize| words.get(k).and_then(|line| line.start).map_or(f64::INFINITY, f64::from);
    // The line that is sung, or the next one once the last has been over for a beat.
    let mut k = words.iter().rposition(|line| line.start.is_some_and(|start| f64::from(start) <= at)).unwrap_or(0);
    if words[k].end.is_some_and(|end| f64::from(end) + beat < at) && k + 1 < words.len() { k += 1; }
    let line = &words[k];
    let (font, texts) = rows(ui, &line.text, 58, place.w, place.h * 0.62);
    let tall = ui.c.line_height(font) * 1.04;
    let next = words.get(k + 1).map(|line| line.text.as_str()).unwrap_or("");
    let mut y = (place.y + place.h * 0.42 - tall * texts.len() as f32 / 2.0).round();
    let until = begins(k + 1).min(begins(k) + 16.0 * beat);
    let widths: Vec<f32> = texts.iter().map(|row| ui.c.text_width(font, row)).collect();
    let mut left = sung(line, until, stage, at) * widths.iter().sum::<f32>();
    // A line is put right by a click, while nothing plays.
    if !playing && !stage.sings {
        ui.hit(Rect::new(place.x, y, place.w, tall * widths.len() as f32), Action::Stage(Act::Line(k as u16)), language.text("Correct this line").to_owned());
    }
    // The box stands in its place while it is put right.
    let corrected = s.playlist.edit.as_ref().is_some_and(|edit| edit.target == pl::EditTarget::StageWords(k as u16));
    let texts = if corrected { Vec::new() } else { texts };
    for (row, wide) in texts.iter().zip(&widths) {
        let x = (place.cx() - wide / 2.0).round();
        // Whatever is behind it, a lamp or the moon on the sea, the line can be read.
        for (dx, dy) in [(0.0, 2.0), (-2.0, 0.0), (2.0, 0.0), (0.0, -1.5)] { ui.c.text(font, x + dx, y + dy, Color::rgb(0).with_alpha(110), row); }
        ui.c.text(font, x, y, LIGHT.with_alpha(if playing { 150 } else { 230 }), row);
        if left > 0.0 {
            ui.c.push_clip(Rect::new(x - 4.0, y - 4.0, 4.0 + left.min(*wide) + if left >= *wide { 4.0 } else { 0.0 }, tall + 8.0));
            ui.c.text(font, x, y, WARM, row);
            ui.c.pop_clip();
        }
        left -= wide;
        y += tall;
    }
    // Four beats of dots before a line that comes after a pause.
    let waits = (begins(k) - at) / beat;
    if playing && waits > 0.0 && waits < 4.0 {
        for dot in 0..waits.ceil() as usize {
            let part = if dot + 1 == waits.ceil() as usize { waits.fract().max(0.15) as f32 } else { 1.0 };
            ui.c.fill_circle(place.cx() + (dot as f32 - 1.5) * 26.0, y - tall * texts.len() as f32 - 26.0, 7.0 * part, WARM.with_alpha(230));
        }
    }
    if !next.is_empty() {
        let (font, texts) = rows(ui, next, 30, place.w, place.h * 0.3);
        let tall = ui.c.line_height(font);
        let mut y = y + 18.0;
        for row in &texts { if y + tall < place.bottom() { ui.c.text_center(font, Rect::new(place.x, y, place.w, tall), LIGHT.with_alpha(96), row); } y += tall; }
    }
}

/// How it went.
fn ended(ui: &mut Ui, stage: &Stage, place: Rect) {
    let language = Language::current();
    let mut y = place.y + place.h * 0.5 - 26.0;
    if stage.second_microphone.is_some() {
        if let (Some(p1), Some(p2)) = (stage.points(), stage.points2()) {
            y = place.y + place.h * 0.5 + 40.0;
            for (dx, pts, color) in [(-150.0, p1, WARM), (150.0, p2, SKY)] {
                let cx = place.cx() + dx;
                ui.c.text_center(Font::new(96).bold(), Rect::new(cx - 120.0, y - 168.0, 240.0, 108.0), color, &pts.to_string());
                for k in 0..5 {
                    let (sx, on) = (cx + (k as f32 - 2.0) * 32.0, pts as usize >= 18 + 17 * k);
                    star(ui, sx, y - 38.0, 12.0, if on { color } else { LIGHT.with_alpha(40) });
                }
            }
        }
    } else if let Some(points) = stage.points() {
        y = place.y + place.h * 0.5 + 40.0;
        ui.c.text_center(Font::new(112).bold(), Rect::new(place.x, y - 178.0, place.w, 116.0), WARM, &points.to_string());
        for k in 0..5 {
            let (x, on) = (place.cx() + (k as f32 - 2.0) * 34.0, points as usize >= 18 + 17 * k);
            star(ui, x, y - 38.0, 13.0, if on { WARM } else { LIGHT.with_alpha(40) });
        }
    }
    for (k, (act, label)) in [(Act::Listen, "Listen"), (Act::Again, "Again"), (Act::Save, "Save...")].into_iter().enumerate() {
        button(ui, Rect::new(place.cx() + (k as f32 - 1.5) * 172.0 + 6.0, y, 160.0, 48.0), act, language.text(label), k == 0);
    }
}

fn star(ui: &mut Ui, x: f32, y: f32, r: f32, color: Color) {
    let points: Vec<(f32, f32)> = (0..10).map(|k| {
        let (turn, r) = (std::f32::consts::PI * (k as f32 / 5.0 - 0.5), if k % 2 == 0 { r } else { r * 0.45 });
        (x + r * turn.cos(), y + r * turn.sin())
    }).collect();
    ui.c.fill_polygon(&points, color);
}

/// The dark ground of a control and of its name above it.
fn under(ui: &mut Ui, r: Rect) { ui.c.fill_rrect(Rect::new(r.x - 8.0, r.y - 30.0, r.w + 16.0, r.h + 38.0), 20.0, UNDER); }

/// Choices side by side, under their name.
fn choices(ui: &mut Ui, x: f32, y: f32, each: f32, name: &str, labels: &[&str], now: usize, act: impl Fn(usize) -> Act) {
    let language = Language::current();
    let r = Rect::new(x, y, each * labels.len() as f32, 38.0);
    under(ui, r);
    ui.c.text_center(Font::new(13), Rect::new(r.x, r.y - 24.0, r.w, 18.0), LIGHT.with_alpha(170), language.text(name));
    ui.c.fill_rrect(r, 19.0, LIGHT.with_alpha(20));
    // As wide as each other, unless a word needs more than its share.
    let needs: Vec<f32> = labels.iter().map(|label| ui.c.text_width(Font::new(14).bold(), language.text(label)) + 28.0).collect();
    let share = if needs.iter().any(|need| *need > each) { r.w / needs.iter().sum::<f32>() } else { 0.0 };
    let mut left = r.x;
    for (k, label) in labels.iter().enumerate() {
        let cell = Rect::new(left, r.y, if share > 0.0 { needs[k] * share } else { each }, r.h);
        left = cell.right();
        let hot = ui.hit(cell, Action::Stage(act(k)), language.text(label).to_owned());
        let on = k == now;
        if on || hot { ui.c.fill_rrect(cell.inset(3.0), 16.0, LIGHT.with_alpha(if on { 235 } else { 34 })); }
        // Some languages need more letters for it.
        let text = language.text(label);
        let size = (10..=14).rev().find(|size| ui.c.text_width(Font::new(*size).bold(), text) <= cell.w - 14.0).unwrap_or(10);
        ui.c.text_center(Font::new(size).bold(), cell, if on { DEEP[1] } else { LIGHT }, text);
    }
}

/// Without a song: the note that is sung.
fn voice(ui: &mut Ui, stage: &Stage, place: Rect) {
    let language = Language::current();
    let Some(note) = stage.note else {
        let (font, texts) = rows(ui, language.text("Play the music on another device and sing"), 34, place.w, place.h * 0.5);
        let tall = ui.c.line_height(font);
        for (k, text) in texts.iter().enumerate() {
            ui.c.text_center(font, Rect::new(place.x, place.cy() + (k as f32 - texts.len() as f32 / 2.0) * tall, place.w, tall), LIGHT, text);
        }
        return;
    };
    let name = crate::misc_page::note_name(note);
    let sung = stage.now.sung > 0.0;
    ui.c.text_center(Font::new(148).bold(), Rect::new(place.x, place.cy() - 84.0, place.w, 168.0), if sung { WARM } else { LIGHT.with_alpha(70) }, &name);
}

fn foot(ui: &mut Ui, s: &State, stage: &Stage, f: &FrameInfo, w: f32, h: f32) {
    if crate::new_tracks::empty(s) && !stage.alone || stage.splitting { return; }
    let language = Language::current();
    let k = (w / 1180.0).clamp(0.72, 1.0);
    let (y, each) = (h - 92.0, 72.0 * k);
    let middle = w / 2.0;
    // The one large key.
    let round = Rect::new(middle - 38.0, h - 112.0, 76.0, 76.0);
    let hot = ui.hit(round, Action::Stage(Act::Sing), language.text(if f.playing { "Stop" } else if stage.alone { "Record" } else { "Sing" }));
    let face = if f.playing { PINK } else if stage.alone { RED } else { WARM };
    ui.c.fill_circle(round.cx(), round.cy() + 3.0, 39.0, Color::rgb(0).with_alpha(90));
    ui.c.fill_circle(round.cx(), round.cy(), 38.0, face.shade(if hot { 0.12 } else { 0.0 }));
    let glyph = if f.playing { &glyphs::STOP } else if stage.alone { &glyphs::RECORD } else { &glyphs::PLAY };
    glyphs::draw(ui, glyph, round, 30.0, Color::rgb(0x241a08));
    let gap = 24.0 * k;
    // The key goes in steps.
    let semitones = crate::practice::semitones();
    let r = Rect::new(middle - 38.0 - gap - 108.0 * k, y, 108.0 * k, 38.0);
    under(ui, r);
    ui.c.text_center(Font::new(13), Rect::new(r.x, r.y - 24.0, r.w, 18.0), LIGHT.with_alpha(170), language.text("Key"));
    ui.c.fill_rrect(r, 19.0, LIGHT.with_alpha(20));
    if stage.alone {
        // The key of music that comes from elsewhere is the singer's to tell.
        let hot = ui.hit(r, Action::Stage(Act::Keys), language.text("Key"));
        if hot { ui.c.fill_rrect(r, 19.0, LIGHT.with_alpha(26)); }
        let key = crate::harmony::song_key_text(s);
        let text = key.as_deref().unwrap_or(language.text("All notes"));
        let size = (10..=14).rev().find(|size| ui.c.text_width(Font::new(*size).bold(), text) <= r.w - 16.0).unwrap_or(10);
        ui.c.text_center(Font::new(size).bold(), r, if key.is_some() { WARM } else { LIGHT }, text);
    } else {
        for (cell, delta, sign, hint) in [(Rect::new(r.x, r.y, r.w / 3.0, r.h), -1, "–", "Transpose down 1 semitone"), (Rect::new(r.right() - r.w / 3.0, r.y, r.w / 3.0, r.h), 1, "+", "Transpose up 1 semitone")] {
            let hot = ui.hit(cell, Action::Stage(Act::Key(delta)), language.text(hint));
            if hot { ui.c.fill_rrect(cell.inset(3.0), 16.0, LIGHT.with_alpha(34)); }
            ui.c.text_center(Font::new(18).bold(), cell, LIGHT, sign);
        }
        let number = if semitones > 0 { format!("+{semitones}") } else { semitones.to_string() };
        ui.c.text_center(Font::new(14).bold(), r, if semitones == 0 { LIGHT } else { WARM }, &number);
    }
    let mut x = r.x - gap - 3.0 * each;
    choices(ui, x, y, each, "Echo", &["Dry", "Room", "Hall"], stage.echo.into(), |k| Act::Echo(k as u8));
    x -= gap + 3.0 * each;
    choices(ui, x, y, each, "Autotune", &["Off", "Natural", "Hard"], stage.tune.into(), |k| Act::Tune(k as u8));
    let mut x = middle + 38.0 + gap;
    if stage.original.is_some() {
        choices(ui, x, y, each * 0.75, "Original singer", &["Off", "Backing", "Soft", "On"], stage.singer.into(), |k| Act::Singer(k as u8));
        x += 3.0 * each + gap;
    }
    let wide = 92.0 * k;
    if x + 3.0 * wide < w - 8.0 {
        choices(ui, x, y, wide, "Hear yourself", &["Headphones", "Speakers", "Off"], stage.ears.into(), |k| Act::Ears(k as u8));
    } else {
        // No room beside the others: under the microphone.
        choices(ui, w - 20.0 - 3.0 * 92.0, 92.0, 92.0, "Hear yourself", &["Headphones", "Speakers", "Off"], stage.ears.into(), |k| Act::Ears(k as u8));
    }
}

#[cfg(test)]
#[path = "stage_tests.rs"]
mod tests;
