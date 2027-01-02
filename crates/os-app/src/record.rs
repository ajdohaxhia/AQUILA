// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Recording (the toolbar's Record button): while it is armed and the transport plays, the notes played on the typing
//! keyboard, a MIDI keyboard or the Touch controller are written into the current pattern for the selected channel,
//! each as long as it was held, and channel volume / pan knob moves become the pattern's control points. A take (from its first note to the stop, a pause, disarming or a pattern change) is one
//! undo step and replaces the pattern's earlier notes that start inside it. The right-click menu's checks are program
//! settings in `settings.txt`, also shown on Settings ▸ Recording (`crate::prefs`); the arm itself is not saved.
// spec: ui/recording.md

use crate::app::{App, State};
use crate::knobs::KnobId;
use crate::playlist::Snap;
use crate::step_edit::{MidiLane, Src};
use os_model::{ClipSource, Note, TimeMarker};

/// The undo step of a take (FL's name for it).
pub const RECORDED: &str = "Recorded items";
pub(crate) const AUTO_ARM_VISIBILITY: &str = "visible_record-instrument-auto-arm";
const AUTO_ARM_LABEL: &str = crate::prefs::REC_AUTO_ARM.label;
pub(crate) const CAPTURE_HELD_VISIBILITY: &str = "visible_record-capture-held-notes";
pub(crate) const CAPTURE_HELD_LABEL: &str = crate::prefs::REC_CAPTURE_HELD.label;
pub(crate) const LIVE_NOTES: &str = "visible_record-live-notes";
pub(crate) const LIVE_NOTES_LABEL: &str = "Live recording notes in Piano Roll";

fn record_item(label: &'static str, option: Opt) -> crate::playlist::PItem {
    use crate::playlist::{Cmd, Mark, PItem};
    PItem::new(label, Cmd::Record(option)).mark(Mark::Check(option.on()))
}

fn wait_items() -> Vec<crate::playlist::PItem> {
    vec![
        record_item("Respect recording filter", Opt::WaitFilter),
        record_item("Only when recording", Opt::WaitArmed),
    ]
}

/// The right-click menu's checks: key in `settings.txt` and default (spec §2 Right-click menu).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opt {
    Audio,
    Smart,
    Notes,
    Automation,
    AutoArmInstrument,
    StartsPlayback,
    DisarmOnStop,
    QuantizeStart,
    QuantizeEnd,
    CaptureHeld,
    /// The record options (spec §3): Start on input and its right-click checks, Recording precount, Blend.
    Wait,
    WaitFilter,
    WaitArmed,
    Precount,
    Blend,
    /// Loop record (spec §4).
    Loop,
    /// Ask what to record when arming (spec §2 What to record).
    Ask,
}

/// The record popups' commands (`Cmd::Rec`): the question's picks (spec §2 What to record), the metronome menu's
/// precount (§3), the score logger's dump and clear (§6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecCmd {
    LiveNotes(bool),
    Arm { notes: bool, automation: bool },
    /// Arm or disarm Record without starting or stopping the transport.
    ArmToggle,
    AskOff,
    AutomationMode(bool),
    AutomationTrim,
    SeparateAutomationClips(bool),
    AudioInput(u16),
    AudioFormat(usize),
    AudioMode(AudioMode),
    HearPrevious(bool),
    LowLatencyMonitoring(bool),
    /// 0: Recording precount off; 1 or 2: on, that many bars.
    Precount(u32),
    LeadMode(bool),
    LeadOff,
    PrerollBars(u32),
    /// Dump the last n minutes; asks first when the pattern has notes.
    Dump(u32),
    /// Dump the last n minutes, replacing the pattern's notes (true) or merging with them.
    DumpAs(u32, bool),
    ClearLog,
    /// The audio logger keeps the last n minutes.
    AudioLog(u32),
}

pub const AUDIO_MODE_VISIBILITY: &str = "visible_audio-recording-mode";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioMode {
    CompTakes,
    StackRecordings,
    ReplaceRecording,
}

impl AudioMode {
    const KEY: &str = "record_stack_audio";
    pub const COMP_LABEL: &str = "Comp takes";
    pub const STACK_LABEL: &str = "Stack recordings";
    pub const REPLACE_LABEL: &str = "Replace recording";

    pub fn current() -> Self {
        // Preserve the original 0/1 profile values. Older builds fall back to Comp for replace.
        match crate::settings_file::get(Self::KEY).as_deref() {
            Some("1") => Self::StackRecordings,
            Some("replace") => Self::ReplaceRecording,
            _ => Self::CompTakes,
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        match label {
            Self::COMP_LABEL => Some(Self::CompTakes),
            Self::STACK_LABEL => Some(Self::StackRecordings),
            Self::REPLACE_LABEL => Some(Self::ReplaceRecording),
            _ => None,
        }
    }
}

impl Opt {
    /// Its program setting, also on Settings ▸ Recording (`crate::prefs`, spec: ui/settings.md "Recording").
    pub fn check(self) -> &'static crate::prefs::Check {
        use crate::prefs as p;
        match self {
            Opt::Smart => &p::REC_SMART,
            Opt::Notes => &p::REC_NOTES,
            Opt::Automation => &p::REC_AUTOMATION,
            Opt::Audio => &p::REC_AUDIO,
            Opt::AutoArmInstrument => &p::REC_AUTO_ARM,
            Opt::StartsPlayback => &p::REC_STARTS_PLAYBACK,
            Opt::DisarmOnStop => &p::REC_DISARM_ON_STOP,
            Opt::QuantizeStart => &p::REC_QUANTIZE_START,
            Opt::QuantizeEnd => &p::REC_QUANTIZE_END,
            Opt::CaptureHeld => &p::REC_CAPTURE_HELD,
            Opt::Wait => &p::REC_WAIT,
            Opt::WaitFilter => &p::REC_WAIT_FILTER,
            Opt::WaitArmed => &p::REC_WAIT_ARMED,
            Opt::Precount => &p::REC_COUNT_IN,
            Opt::Blend => &p::REC_BLEND,
            Opt::Loop => &p::REC_LOOP,
            Opt::Ask => &p::REC_ASK,
        }
    }

    pub fn on(self) -> bool {
        crate::prefs::check(self.check())
    }

    pub fn toggle(self) -> bool {
        crate::prefs::toggle(self.check())
    }
}

/// The button's hint: what the filter records (spec §2 The button).
pub fn hint() -> String {
    let what: Vec<&str> = [(Opt::Notes, "notes"), (Opt::Automation, "automation"), (Opt::Audio, "audio")].into_iter().filter(|(o, _)| o.on()).map(|(_, w)| w).collect();
    let what = if what.is_empty() { "nothing".to_string() } else { what.join(", ") };
    format!("Record ({what}) (R) - right-click for options")
}

/// Recording precount's length in bars: 1 or 2 (spec §3), Settings ▸ Recording's Count-in length.
pub fn precount_bars() -> u32 {
    crate::prefs::index(&crate::prefs::COUNT_IN_LENGTH) as u32 + 1
}

pub fn set_precount_bars(bars: u32) {
    crate::prefs::set_choice(&crate::prefs::COUNT_IN_LENGTH, if bars == 2 { 1 } else { 0 });
}

/// The three option buttons' hints (spec §3).
pub fn option_hint(o: Opt) -> &'static str {
    match o {
        Opt::Wait => "Start on input (Ctrl+I) - right-click for options",
        Opt::Precount => "Recording lead-in (Ctrl+P) - right-click for count-in or pre-roll",
        Opt::Loop => "Loop record (off: playback runs on past the end while recording)",
        _ => "Blend recorded notes (Ctrl+B)",
    }
}

/// Set while Record is armed and Loop record is off: playback runs on past its end (spec §4). Every playback engine
/// reads it (`Engine::set_run_on`); `App::record_tick` keeps it up to date. One per test thread under tests.
pub fn run_on_flag() -> std::sync::Arc<std::sync::atomic::AtomicBool> {
    use std::sync::{atomic::AtomicBool, Arc};
    #[cfg(test)]
    {
        thread_local!(static TEST: Arc<AtomicBool> = Arc::new(AtomicBool::new(false)));
        TEST.with(Arc::clone)
    }
    #[cfg(not(test))]
    {
        static FLAG: std::sync::OnceLock<Arc<AtomicBool>> = std::sync::OnceLock::new();
        FLAG.get_or_init(|| Arc::new(AtomicBool::new(false))).clone()
    }
}

/// The device plays click-only beats while the recording position stays at start.
#[derive(Debug)]
pub struct CountIn {
    left: u32,
    beat: f64,
    beats: u32,
    start: f64,
    pattern: u16,
    song: bool,
    held: Vec<NoteInput>,
}

impl CountIn {
    /// Beats left (the clock's "REC IN n"); 0 once over.
    pub fn left(&self) -> u32 {
        self.left
    }
}

#[derive(Debug)]
struct NoteInput {
    src: Src,
    key: u16,
    velocity: u8,
    channel: u16,
    extra: Extra,
}

/// A note held while recording: where it started, in the pattern and in the running playback's ticks.
#[derive(Debug, Clone, Copy)]
struct Held {
    src: Src,
    key: u16,
    velocity: u8,
    channel: u16,
    start: f64,
    at: f64,
    extra: Extra,
    release: Option<u8>,
    from_count_in: bool,
}

/// What a MIDI note brings besides its key and velocity (spec: ui/midi-settings.md §3): the channel it plays when not
/// the selected one (omni preview), its Mod X / Mod Y (velocity linked to them).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Extra {
    pub expression:Option<u32>,
    /// Channel index (`os_model::Channel::index`).
    pub channel: Option<u16>,
    pub mod_x: Option<u8>,
    pub mod_y: Option<u8>,
    /// The colour group a recorded note takes: the MIDI channel it came on, on a channel with MIDI channel through
    /// ticked (spec: ui/channel-rack.md §18).
    pub group: Option<u8>,
}

/// The take being recorded: the channels it recorded, the span from its first start to its last end, and its notes.
#[derive(Debug, Clone)]
struct Take {
    pattern: u16,
    has_performance: bool,
    channels: Vec<u16>,
    span: Option<(u32, u32)>,
    new: Vec<Note>,
    /// Per control word (target), the last tick this take wrote: moving the control again clears the points it laid
    /// between that tick and the new one (unless Blend is on).
    controls: Vec<(u32, u32)>,
    /// The Song-mode clip or, when there is no room in the Playlist, the start of the unplaced take.
    clip: Option<TakePlacement>,
}

#[derive(Debug, Clone, Copy)]
struct TakePlacement {
    row: Option<u16>,
    start: u32,
    /// Only fresh clips can move down when the take grows into another clip.
    separate: bool,
}

/// Find an editable lane at or below the starting row with room for the entire take.
fn take_lane(s: &State, from: u16, start: u32, end: u32, own: Option<usize>, channel: Option<u16>) -> Option<u16> {
    use crate::{playlist as pl, playlist_links};
    let rows = pl::Rows::new(s);
    let mut occupied = [false; pl::TRACKS as usize];
    for (index, clip) in pl::clips(s).iter().enumerate() {
        // The starting lane's own instrument clips (an attached instrument's projection) do not occupy it.
        let projected = clip.track == from && matches!(clip.source, ClipSource::Channel(id) if Some(id) == channel);
        if Some(index) != own && !projected && clip.position < end && clip.position.saturating_add(clip.length) > start {
            if let Some(row) = occupied.get_mut(usize::from(clip.track)) { *row = true; }
        }
    }
    let arrangement = s.project.arrangement().map(|a| a.number);
    rows.order.iter().copied().skip(usize::from(rows.rank(from))).find(|&row| {
        !occupied[usize::from(row)]
            && (row >= rows.count || !rows.strip(row))
            && !s.mixer.recording.live.iter().any(|take| take.row == row)
            && !pl::track_info(s, row).is_some_and(|t| t.locked || t.frozen.is_some() || t.folder || t.comp.is_some())
            && !pl::group_track(s, row).and_then(|parent| pl::track_info(s, parent))
                .is_some_and(|t| t.locked || t.frozen.is_some() || t.comp.is_some())
            && playlist_links::mode(s, row) != os_model::PlaylistTrackMode::Audio
            && ((row == from && s.project.instrument_lanes.iter().any(|&(id, owner, lane, _)| {
                lane == row && Some(owner) == arrangement && Some(id) == channel
            })) || !s.project.instrument_lanes.iter().any(|&(id, owner, lane, _)| {
                lane == row && Some(owner) == arrangement && Some(id) != channel
            }))
    })
}

/// Keep a spill take on the displayed lane when its first notes give the pattern an output.
fn pin_take_destination(s: &mut State, row: u16) {
    use crate::{attached_mixer, playlist as pl};
    if !attached_mixer::active(s) || pl::group_track(s, row).is_some() {
        return;
    }
    if attached_mixer::owner(s, row).is_some() {
        attached_mixer::pin_lane(s, row);
    } else if pl::track_info(s, row).is_none_or(|t| t.mode == os_model::PlaylistTrackMode::Legacy)
        && !pl::is_group_track(s, row) && !pl::clips(s).iter().any(|clip| clip.track == row)
    {
        // An empty, unassigned lane stays in the ordinary Playlist section.
        pl::arr_mut(s).tracks[usize::from(row)].mode = os_model::PlaylistTrackMode::Free;
    }
}

/// SONG mode: the take's clip is made longer to the end of the bar that holds tick `end` - 1, and moves down when it
/// grows into another clip (spec §2 "one clip per performance"). Says whether it grew.
fn extend_take_clip(s: &mut State, pattern: u16, end: u32) -> bool {
    use crate::playlist as pl;
    let Some(placement) = s.rec.take.as_ref().and_then(|take| take.clip) else { return false };
    let Some(row) = placement.row else { return false };
    let Some((index, clip)) = pl::clips(s).iter().enumerate().find(|(_, c)| {
        c.source == ClipSource::Pattern(pattern) && c.track == row && c.position == placement.start && c.window.is_none()
    }) else { return false };
    let (start, was) = (clip.position, clip.position.saturating_add(clip.length));
    if end <= was { return false; }
    let bar = s.project.bar_ticks().max(1);
    let end = end.div_ceil(bar).saturating_mul(bar);
    let channel = s.rec.take.as_ref().and_then(|take| take.channels.first()).copied()
        .or_else(|| crate::piano::channel(s));
    // A clip continued from an earlier take keeps its lane, unless the new part meets another clip there.
    let moves = placement.separate || pl::clips(s).iter().enumerate()
        .any(|(i, c)| i != index && c.track == row && c.position < end && c.end() > was);
    let destination = if moves { take_lane(s, row, start, end, Some(index), channel) } else { Some(row) };
    let Some(destination) = destination else {
        s.message = Some("Notes are recorded in the pattern. No free Playlist lane below has room for the full take.".into());
        return false;
    };
    if destination != row {
        pin_take_destination(s, destination);
    }
    let clip = &mut pl::arr_mut(s).clips[index];
    clip.track = destination;
    clip.length = end.saturating_sub(start);
    if destination != row {
        crate::attached_mixer::clear(s);
    }
    if let Some(clip) = s.rec.take.as_mut().and_then(|take| take.clip.as_mut()) {
        clip.row = Some(destination);
    }
    s.piano.dirty = true;
    true
}

/// Record's state (spec §2).
#[derive(Debug, Default)]
pub struct Rec {
    pub close_after_audio: bool,
    pub smart: crate::smart_recording::Smart,
    pub armed: bool,
    pub(crate) note_record_row: Option<u16>,
    /// One-click audio recording is taking in (its button is lit; `crate::one_click`).
    pub audio: bool,
    held: Vec<Held>,
    take: Option<Take>,
    /// The playback position at the last poll while playing: where held notes end when playback stops.
    last: Option<f64>,
    was_live: bool,
    /// Start on input: Play was pressed and playback waits for the first note (spec §3).
    pub waiting: bool,
    /// The count-in of Recording precount, while it lasts (spec §3).
    pub count: Option<CountIn>,
    /// Record punch-in position; playback before it is a one-shot pre-roll.
    pub preroll: Option<u32>,
    /// The score logger (spec §6).
    pub log: crate::score_log::Log,
    /// The history's done steps when the playback that is recording started: TOOLS ▸ Cancel recording goes back to it.
    since: Option<usize>,
    /// Takes opened since that playback started: cancels them even when the history is full and done() stopped growing.
    takes: usize,
    /// SONG mode: playback has passed a Stop recording marker (and no Start recording marker since), so notes are not
    /// recorded until playback stops or goes back (spec: audio/transport.md "Time markers in SONG mode").
    punched_out: bool,
}

impl Rec {
    /// A take is open (for tests and the hint).
    pub fn recording(&self) -> bool {
        self.take.is_some()
    }

    /// Notes are held for the take (the piano roll draws them growing).
    pub fn holding(&self) -> bool {
        self.take.is_some() && !self.held.is_empty()
    }

    /// Another project opens: its take, held notes, count-in and Cancel recording's step go without being written.
    /// Record stays armed.
    pub fn forget(&mut self) {
        *self = Rec { armed: self.armed, audio: self.audio, log: std::mem::take(&mut self.log), ..Rec::default() };
    }
}

/// The main snap step that quantizing rounds to; None for Line, Cell and (none), which leave times as played.
fn unit(s: &State) -> Option<u32> {
    match s.global_snap.now {
        Snap::Line | Snap::Cell | Snap::None => None,
        sn => Some(sn.ticks(u32::from(s.project.ppq.max(4)), 0.0).max(1)),
    }
}

fn round(t: u32, u: u32) -> u32 {
    (t + u / 2) / u * u
}

/// A note from `start` to `end` (pattern ticks) quantized as the menu says; never ending at or before its start.
pub fn quantized(s: &State, start: u32, end: u32) -> (u32, u32) {
    let u = unit(s);
    let q = |t: u32, on: bool| match u {
        Some(u) if on => crate::detailed_grid::Grid::new(s.global_snap.now,s.global_snap.swing,0,s.project.ppq.into(),u)
            .map_or_else(||round(t,u),|grid|grid.snap(t.into(),false)),
        _ => t,
    };
    let a = q(start, Opt::QuantizeStart.on());
    let b = q(end, Opt::QuantizeEnd.on());
    let b = if b > a { b } else { a + u.unwrap_or(1) };
    (a, b)
}

/// One timing calculation for both the read-only preview and the eventual note commit.
fn held_note(s: &State, pattern: u16, h: Held, now: Option<f64>) -> (Note, u32, u32) {
    let start = h.at.max(0.0).round() as u32;
    let end = match now {
        Some(n) if n >= h.start => (h.at + (n - h.start)).round() as u32,
        Some(_) => s.project.pattern_length(pattern).max(start),
        None => start,
    };
    let (a, b) = quantized(s, start, end);
    let (a, b) = if h.from_count_in { (start, b.max(start.saturating_add(1))) } else { (a, b) };
    let mut note = Note { length: b - a, key: h.key, velocity: h.velocity, ..Note::step(h.channel, a) };
    note.mod_x = h.extra.mod_x.unwrap_or(note.mod_x);
    note.mod_y = h.extra.mod_y.unwrap_or(note.mod_y);
    if let Some(g) = h.extra.group {
        note.group = note.group & !0x0F | g & 0x0F;
    }
    note.release = h.release.unwrap_or(note.release);
    (note, start, end)
}

/// The notes held for the current pattern's take, from their start (quantized as they will be written) to playback
/// tick `now` (spec §2 "Shown while held"); none with "Live recording notes in Piano Roll" off.
pub fn held_notes(s: &State, now: f64) -> Vec<Note> {
    if !crate::workspace_visibility::shown(LIVE_NOTES) { return Vec::new(); }
    let Some(take) = s.rec.take.as_ref().filter(|t| t.pattern == s.pattern) else { return Vec::new() };
    s.rec.held.iter().filter(|h| now >= h.start).map(|&h| {
        let (note, _, end) = held_note(s, take.pattern, h, Some(now));
        // The end follows the playback, not the grid, so the note grows evenly.
        Note { length: end.saturating_sub(note.position).max(1), ..note }
    }).collect()
}

impl App {
    /// Instrument insertion prepares a future MIDI take using the current transport settings.
    pub(crate) fn auto_arm_instrument(&mut self, lane: Option<u16>) {
        // In the Studio skin Play only plays until Record is pressed, unless the user chose otherwise.
        let unasked = self.studio_skin() && crate::prefs::text(crate::prefs::REC_AUTO_ARM.key).is_none();
        if !Opt::AutoArmInstrument.on()
            || unasked
            || self.transport.playing()
            || self.state.rec.recording()
            || self.audio_rec.is_some()
            || self.state.rec.audio
            || self.state.rec.waiting
            || self.state.rec.count.is_some()
            || self.smart_pending()
        {
            return;
        }
        crate::mixer_recording::flag(Opt::Notes, true);
        crate::mixer_recording::flag(Opt::Audio, false);
        crate::mixer_recording::flag(Opt::Automation, false);
        crate::mixer_recording::flag(Opt::Smart, true);
        // The next input selection can replace this automatic filter with Audio.
        crate::settings_file::set_flag("rec_filter_explicit", false);
        if let Some(lane) = lane {
            self.state.playlist.track = lane;
            self.state.song_mode = true;
        }
        self.state.rec.armed = true;
        self.invalidate();
    }

    /// The Record button and R: disarms, or asks what to record (spec §2 What to record), or arms when asking is off.
    pub(crate) fn toggle_record(&mut self) {
        // With Recording starts playback on, Record from stopped starts capture even when choosing an input already
        // prepared (armed) the track; the separate Arm command (Transport menu) disarms without playing.
        let start_prepared = self.state.rec.armed
            && Opt::StartsPlayback.on()
            && !self.transport.playing()
            && !self.state.rec.recording()
            && self.audio_rec.is_none()
            && self.track_rec.is_none()
            && !self.state.rec.audio;
        if self.state.rec.armed && !start_prepared {
            self.smart_record_tick();self.smart_finish();
            self.end_take();
            if let Some(count) = &mut self.state.rec.count {
                count.held.clear();
            }
            self.state.rec.armed = false;
        } else if start_prepared {
            self.arm();
        } else if !self.state.mixer.recording.armed.is_empty() {
            crate::mixer_recording::audio_filter();self.arm();
        } else {
            if !crate::settings_file::flag("rec_filter_explicit",false) {
                crate::mixer_recording::flag(Opt::Notes,true);
                crate::mixer_recording::flag(Opt::Automation,false);
                crate::mixer_recording::flag(Opt::Audio,false);
            }
            crate::mixer_recording::flag(Opt::Smart,true);
            if let Some((lane,pattern))=crate::smart_recording::instrument_lane(&self.state) {
                if crate::playlist::track_info(&self.state,lane).is_some_and(|t|t.frozen.is_some()) {
                    self.state.message=Some("Unfreeze this track before recording into it".into());self.invalidate();return;
                }
                self.state.pattern=pattern;self.state.project.current_pattern=Some(pattern);
                self.state.playlist.track=lane;self.state.song_mode=true;
            }
            self.arm();
        }
        self.invalidate();
    }

    /// Arms; with Recording starts playback on and the transport stopped, starts capture through the normal
    /// wait/count-in/pre-roll path. Selecting an input never calls this.
    fn arm(&mut self) {
        self.state.rec.armed = true;
        if !self.transport.playing() && !self.state.rec.waiting && Opt::StartsPlayback.on() {
            self.play_from_stop();
        }
        self.invalidate();
    }

    /// Arm/disarm without starting or stopping playback.
    fn arm_only(&mut self) {
        self.state.rec.armed = !self.state.rec.armed;
        self.invalidate();
    }

    /// The question popup, under the Record button.
    fn record_question(&mut self) {
        use crate::playlist::{Cmd, PItem, Popup};
        let arm = |label: &'static str, notes: bool, automation: bool| PItem::new(label, Cmd::Rec(RecCmd::Arm { notes, automation }));
        let audio = crate::one_click::inputs(false);
        let items = vec![
            PItem::head("What would you like to record?"),
            arm("Notes and automation", true, true),
            arm("Notes only", true, false),
            arm("Automation only", false, true),
            PItem::sub("Audio, into the arranger as an audio clip", audio),
            // Asks for the input, then records into Tesla on the master track (spec: ui/one-click-recording.md §2).
            PItem::new("Audio, into the audio editor", Cmd::OneClickEditor),
            PItem::sep(),
            PItem::new("Don't ask again", Cmd::Rec(RecCmd::AskOff)),
        ];
        let (x, y) = self.hits.iter().find(|h| h.action == crate::app::Action::Record).map_or((486.0, 35.0), |h| (h.rect.x, h.rect.bottom() + 2.0));
        self.state.playlist.popup = Some(Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() });
    }

    /// A record popup's command (`Cmd::Rec`); returns the message to show.
    pub(crate) fn rec_cmd(&mut self, c: RecCmd) -> Option<String> {
        let set = |o: Opt, on: bool| {
            if o.on() != on {
                o.toggle();
            }
        };
        let msg = match c {
            RecCmd::LiveNotes(on) => {
                crate::settings_file::set_flag(LIVE_NOTES, on);
                self.damage_piano();
                None
            }
            RecCmd::Arm { notes, automation } => {
                set(Opt::Notes, notes);
                set(Opt::Automation, automation);
                self.arm();
                None
            }
            RecCmd::ArmToggle => {
                if self.audio_rec.is_some() || self.state.rec.audio || self.state.rec.recording() {
                    return Some("Stop recording before changing the record arm".into());
                }
                self.arm_only();
                None
            }
            RecCmd::AutomationMode(latch)=>{
                self.smart_record_tick();self.smart_finish();
                crate::smart_recording::set_mode(if latch { crate::smart_recording::Mode::Latch } else { crate::smart_recording::Mode::Touch });
                None
            }
            RecCmd::AutomationTrim=>{
                self.smart_record_tick();self.smart_finish();
                crate::smart_recording::set_mode(crate::smart_recording::Mode::Trim);
                None
            }
            RecCmd::SeparateAutomationClips(separate)=>{
                self.smart_record_tick();self.smart_finish();
                if self.smart_pending(){return Some("Place the buffered automation take on an unlocked Playlist row before changing this option.".into());}
                crate::settings_file::set_flag("automation_record_separate_clips",separate);
                None
            }
            RecCmd::AudioInput(track) => {
                if crate::mixer::track(&self.state, track).is_some() && self.audio_rec.is_none() {
                    self.state.playlist.popup = Some(crate::mixer_recording::input_menu(
                        &self.state, track, self.mouse.0, self.mouse.1,
                    ));
                }
                None
            }
            RecCmd::AudioFormat(i) => {
                if self.audio_rec.is_none() && !self.state.rec.audio {
                    crate::prefs::set_choice(&crate::prefs::RECORD_FORMAT, i);
                }
                None
            }
            RecCmd::LowLatencyMonitoring(on) => {
                crate::prefs::set_check(&crate::prefs::LOW_LATENCY_MONITORING, on);
                Some(format!("{}: {}", crate::prefs::LOW_LATENCY_MONITORING.label, if on { "on" } else { "off" }))
            }
            RecCmd::AudioMode(mode) => {
                if self.audio_rec.is_some() || self.state.rec.audio {
                    return Some("Stop recording before changing the audio recording mode".into());
                }
                crate::settings_file::write(AudioMode::KEY, match mode {
                    AudioMode::CompTakes => "0",
                    AudioMode::StackRecordings => "1",
                    AudioMode::ReplaceRecording => "replace",
                });
                None
            }
            RecCmd::HearPrevious(on) => {
                crate::prefs::set_check(&crate::prefs::REC_HEAR_PREVIOUS, on);
                Some(format!("{}: {}", crate::prefs::REC_HEAR_PREVIOUS.label, if on { "on" } else { "off" }))
            }
            RecCmd::AskOff => {
                set(Opt::Ask, false);
                Some("Record arms at once now (right-click Record > Ask what to record to ask again)".into())
            }
            RecCmd::LeadMode(mode)=>{crate::record_lead::set_mode(mode,true);Some(if mode{"Recording pre-roll enabled"}else{"Recording count-in enabled"}.into())},
            RecCmd::LeadOff=>{crate::record_lead::set_mode(crate::record_lead::mode(),false);Some("Recording lead-in off".into())},
            RecCmd::PrerollBars(bars)=>{crate::record_lead::set_bars(bars);crate::record_lead::set_mode(true,true);Some(format!("Recording pre-roll: {} bars",crate::record_lead::bars()))},
            RecCmd::Precount(bars) => {
                crate::record_lead::set_mode(false,bars>0);
                set(Opt::Precount, bars > 0);
                if bars > 0 {
                    set_precount_bars(bars);
                }
                Some(if bars > 0 { format!("Count-in: {bars} bar{}", if bars == 1 { "" } else { "s" }) } else { "Count-in off".into() })
            }
            RecCmd::Dump(minutes) => self.dump_score_log(minutes, None),
            RecCmd::DumpAs(minutes, replace) => self.dump_score_log(minutes, Some(replace)),
            RecCmd::ClearLog => {
                self.state.rec.log.clear();
                Some("Score log cleared".into())
            }
            RecCmd::AudioLog(m) => Some(self.set_audio_log_minutes(m)),
        };
        self.invalidate();
        msg
    }

    /// Dumps the last `minutes` of the score log into the current pattern (spec §6). `replace` None: a pattern with
    /// notes asks first (Merge / Replace / Cancel).
    fn dump_score_log(&mut self, minutes: u32, replace: Option<bool>) -> Option<String> {
        use crate::playlist::{Cmd, PItem, Popup};
        let s = &mut self.state;
        let tps = crate::score_log_ui::ticks_per_second(s);
        let channels: Vec<u16> = s.project.channels.iter().map(|c| c.index).collect();
        let mut new = s.rec.log.notes(minutes, std::time::Instant::now(), tps);
        new.retain(|n| channels.contains(&n.channel));
        if new.is_empty() {
            return Some(format!("The score log has no notes from the last {minutes} minutes"));
        }
        let pattern = s.pattern;
        let full = s.project.pattern(pattern).is_some_and(|p| !p.notes.is_empty());
        let replace = match replace {
            Some(r) => r,
            None if full => {
                let (x, y) = self.mouse;
                let items = vec![
                    PItem::head("The pattern isn't empty:"),
                    PItem::new("Merge", Cmd::Rec(RecCmd::DumpAs(minutes, false))),
                    PItem::new("Replace", Cmd::Rec(RecCmd::DumpAs(minutes, true))),
                    PItem::new("Cancel", Cmd::Nothing),
                ];
                self.state.playlist.popup = Some(Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() });
                return None;
            }
            None => false,
        };
        let snap = crate::history::Snap::pattern(s, pattern);
        crate::history::record(s, crate::score_log::DUMPED, snap);
        let n = new.len();
        if let Some(p) = s.project.patterns.iter_mut().find(|p| p.number == pattern) {
            if replace {
                p.notes.clear();
            }
            p.notes.extend(new);
        } else {
            s.project.patterns.push(os_model::Pattern { number: pattern, notes: new, ..os_model::Pattern::default() });
        }
        s.piano.dirty = true;
        Some(format!("Captured {n} note{} into the pattern", if n == 1 { "" } else { "s" }))
    }

    /// Hands the looping time selection to the playback (`Transport::set_loop`); returns it.
    pub(crate) fn sync_loop_range(&self) -> Option<(u32, u32)> {
        let sel = self.selection_loop();
        self.transport.set_loop(sel);
        sel
    }

    /// The time selection that loops playback (spec §5): the piano roll's in PAT mode while it is shown, the
    /// playlist's in SONG mode; one with no length does not count.
    pub(crate) fn selection_loop(&self) -> Option<(u32, u32)> {
        let s = &self.state;
        let r = if s.song_mode { s.project.playlist_loop } else if s.shown(crate::app::Win::PianoRoll) { s.piano.range } else { None };
        r.filter(|r| r.1 > r.0)
    }

    /// Play from stopped (the Play button, Space, Recording starts playback), with the record options (spec §3):
    /// Start on input waits for the first note instead (Play again cancels the wait); Recording precount, armed,
    /// counts in first.
    pub(crate) fn play_from_stop(&mut self) {
        let r = &mut self.state.rec;
        if r.waiting {
            r.waiting = false;
        } else if Opt::Wait.on() && (r.armed || !Opt::WaitArmed.on()) {
            r.waiting = true;
        } else {
            self.play_counted_if_armed();
        }
        self.invalidate();
    }

    /// Play, with count-in when armed or, in the Studio Song workflow, when "Count in on plain Play" is chosen
    /// (clicks even if metronome is off afterwards). Like Logic Pro, plain Play starts at once by default.
    pub(crate) fn play_counted_if_armed(&mut self) {
        let plain_play_count_in = (self.state.studio || self.studio_skin())
            && self.state.song_mode
            && crate::prefs::check(&crate::prefs::REC_PLAIN_PLAY_COUNT_IN);
        let wants = self.state.rec.armed || plain_play_count_in;
        let bars = if wants && Opt::Precount.on() && !crate::record_lead::mode() { precount_bars() } else { 0 };
        self.start_playback_counted(bars);
    }

    pub(crate) fn begin_count_in(&mut self, bars: u32, start: f64) {
        self.state.rec.count = None;
        if bars > 0 && self.transport.playing() {
            let p = &self.state.project;
            let tempo = p.tick_tempo(self.state.tempo.max(1.0));
            let beat = f64::from(p.beat_ticks()) / f64::from(p.ppq.max(1)) * 60.0 / tempo;
            let beats = bars * u32::from(p.bar().0.max(1));
            self.state.rec.count = Some(CountIn {
                left: beats,
                beat,
                beats,
                start,
                pattern: self.state.pattern,
                song: self.transport.song(),
                held: Vec::new(),
            });
        }
    }

    /// Stop ends a wait or a count-in.
    pub(crate) fn record_stopped(&mut self) {
        self.smart_finish();
        self.state.rec.waiting = false;
        self.state.rec.count = None;
        self.state.rec.preroll = None;
    }

    /// Start on input: the first input that counts starts playback from the start (spec §3). `what` is what the input
    /// is (notes, automation); with Respect recording filter, the filter must record it.
    pub(crate) fn start_on_input(&mut self, what: Opt) {
        if self.state.rec.waiting && (!Opt::WaitFilter.on() || what.on()) {
            self.state.rec.waiting = false;
            self.start_playback();
            self.invalidate();
        }
    }

    /// The option buttons' right-click menus (spec §3): Start on input's checks, Recording precount's length.
    pub(crate) fn record_option_menu(&mut self, o: Opt, x: f32, y: f32) {
        use crate::playlist::Popup;
        let items = match o {
            Opt::Wait => wait_items(),
            Opt::Precount => crate::record_lead::menu(),
            _ => return,
        };
        self.state.playlist.popup = Some(Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() });
    }

    /// An option switch (the buttons, OPTIONS menu, Ctrl+I / Ctrl+P / Ctrl+B); turning Start on input off ends a wait.
    pub(crate) fn toggle_record_option(&mut self, o: Opt) {
        let on = o.toggle();
        if o == Opt::Wait && !on {
            self.state.rec.waiting = false;
        }
        if !on && matches!(o, Opt::CaptureHeld | Opt::Notes)
            && let Some(count) = &mut self.state.rec.count
        {
            count.held.clear();
        }
        let name = match o {
            Opt::Wait => "Start on input",
            Opt::WaitFilter => "Respect recording filter",
            Opt::WaitArmed => "Only when recording",
            Opt::AutoArmInstrument => AUTO_ARM_LABEL,
            Opt::DisarmOnStop => "Disarm on stop",
            Opt::QuantizeStart => "Quantize note starts",
            Opt::QuantizeEnd => "Quantize note ends",
            Opt::CaptureHeld => CAPTURE_HELD_LABEL,
            Opt::Precount if crate::record_lead::mode()=>"Recording pre-roll",
            Opt::Precount => "Count-in",
            Opt::Loop => "Loop record",
            _ => "Blend recorded notes",
        };
        self.state.message = Some(format!("{name} {}", if on { "on" } else { "off" }));
        self.invalidate();
    }

    /// The right-click menu (spec §2 Right-click menu).
    pub(crate) fn record_menu(&mut self, x: f32, y: f32) {
        if !crate::settings_file::flag("rec_filter_explicit",false) && self.state.mixer.recording.armed.is_empty() {crate::mixer_recording::auto_filter();}
        use crate::playlist::{Cmd, Mark, PItem, Popup};
        let mut items = vec![
            PItem::head("Recording filter"),
            record_item("Notes", Opt::Notes),
            record_item("Automation", Opt::Automation),
            // Audio: the armed mixer tracks record, into the playlist (spec: audio/track-io.md §2.5).
            record_item("Audio", Opt::Audio),
            PItem::sep(),
        ];
        if crate::workspace_visibility::shown(AUTO_ARM_VISIBILITY) {
            items.push(record_item(AUTO_ARM_LABEL, Opt::AutoArmInstrument));
        }
        let transport = vec![
            PItem::new(if self.state.rec.armed { "Disarm record" } else { "Arm record" }, Cmd::Rec(RecCmd::ArmToggle))
                .mark(Mark::Check(self.state.rec.armed)),
            record_item("Recording starts playback", Opt::StartsPlayback),
            record_item("Start on input", Opt::Wait),
            PItem::sub("Start on input options", wait_items()),
            PItem::sub("Count-in and pre-roll", crate::record_lead::menu()),
            record_item("Loop record", Opt::Loop),
            record_item("Disarm on stop", Opt::DisarmOnStop),
        ];
        items.push(PItem::sub("Transport", transport));
        let mut note_items = vec![
            PItem::new(LIVE_NOTES_LABEL, Cmd::Rec(RecCmd::LiveNotes(!crate::workspace_visibility::shown(LIVE_NOTES))))
                .mark(Mark::Check(crate::workspace_visibility::shown(LIVE_NOTES))),
            record_item("Blend recorded notes", Opt::Blend),
            PItem::sub("Quantize", vec![
                record_item("Note start time", Opt::QuantizeStart),
                record_item("Note end time", Opt::QuantizeEnd),
            ]),
        ];
        if crate::workspace_visibility::shown(CAPTURE_HELD_VISIBILITY) {
            note_items.insert(0, record_item(CAPTURE_HELD_LABEL, Opt::CaptureHeld));
        }
        items.push(PItem::sub("Note recording", note_items));
        let mut automation = Vec::new();
        if crate::settings_file::flag(crate::smart_recording::MODE_VISIBILITY,true) {
            let mode = crate::smart_recording::mode();
            automation.push(PItem::sub("Automation mode",vec![
                PItem::new("Touch (release returns to automation)",Cmd::Rec(RecCmd::AutomationMode(false))).mark(Mark::Check(mode == crate::smart_recording::Mode::Touch)),
                PItem::new("Latch (keep writing until Stop)",Cmd::Rec(RecCmd::AutomationMode(true))).mark(Mark::Check(mode == crate::smart_recording::Mode::Latch)),
                PItem::new("Trim",Cmd::Rec(RecCmd::AutomationTrim)).mark(Mark::Check(mode == crate::smart_recording::Mode::Trim)),
            ]));
        }
        if crate::settings_file::flag(crate::smart_recording::CLIPS_VISIBILITY,true) {
            automation.push(PItem::new("Record as separate clips",Cmd::Rec(RecCmd::SeparateAutomationClips(!crate::smart_recording::separate_clips())))
                .mark(Mark::Check(crate::smart_recording::separate_clips())));
        }
        if !automation.is_empty() {
            items.push(PItem::sub("Automation recording", automation));
        }
        items.push(PItem::sub("Audio recording", self.record_audio_items()));
        self.state.playlist.popup = Some(Popup { x, y, items, sub: None, scroll: [0; 2], cascade: Vec::new() });
    }

    fn record_audio_items(&self) -> Vec<crate::playlist::PItem> {
        use crate::mixer::{self, MCmd};
        use crate::playlist::{Cmd, Mark, PItem};
        let s = &self.state;
        let t = s.selected_mixer;
        let recording = self.audio_rec.is_some() || s.rec.audio;
        let mut items = Vec::new();
        if crate::workspace_visibility::shown(AUDIO_MODE_VISIBILITY) {
            let current = AudioMode::current();
            let modes = [
                (AudioMode::COMP_LABEL, AudioMode::CompTakes),
                (AudioMode::STACK_LABEL, AudioMode::StackRecordings),
                (AudioMode::REPLACE_LABEL, AudioMode::ReplaceRecording),
            ];
            items.push(PItem::sub("Recording mode", modes.into_iter().map(|(label, mode)| {
                let item = PItem::new(label, Cmd::Rec(RecCmd::AudioMode(mode)))
                    .mark(Mark::Radio(mode == current));
                if recording { item.off() } else { item }
            }).collect()));
        }
        items.push(PItem::new(crate::prefs::REC_HEAR_PREVIOUS.label, Cmd::Rec(RecCmd::HearPrevious(!crate::prefs::check(&crate::prefs::REC_HEAR_PREVIOUS))))
            .mark(Mark::Check(crate::prefs::check(&crate::prefs::REC_HEAR_PREVIOUS))));
        if mixer::track(s, t).is_some() {
            let input = PItem::new(format!("Choose input for {}…", mixer::name(s, t)),
                Cmd::Rec(RecCmd::AudioInput(t)));
            items.push(if recording || mixer::locked(s, t) { input.off() } else { input });
            items.push(PItem::sub("Recording and monitoring", crate::recording_pickup::items(s, t)));
            if s.mixer.recording.inputs.contains_key(&t)
                && crate::workspace_visibility::shown(crate::mixer_recording::INPUT_DELAY_VISIBILITY)
            {
                let delay = PItem::new("Input delay compensation…", Cmd::Mixer(MCmd::EditInputDelay(t)));
                items.push(if recording || mixer::locked(s, t) { delay.off() } else { delay });
            }
        }
        let format = &crate::prefs::RECORD_FORMAT;
        let formats = format.choices.iter().enumerate().map(|(i, label)| {
            let item = PItem::new(*label, Cmd::Rec(RecCmd::AudioFormat(i)))
                .mark(Mark::Radio(i == crate::prefs::index(format)));
            if recording { item.off() } else { item }
        }).collect();
        items.push(PItem::sub("Recording format", formats));
        let low_latency = crate::prefs::check(&crate::prefs::LOW_LATENCY_MONITORING);
        items.push(PItem::new(crate::prefs::LOW_LATENCY_MONITORING.label, Cmd::Rec(RecCmd::LowLatencyMonitoring(!low_latency)))
            .mark(Mark::Check(low_latency)));
        items.push(PItem::new("Audio device and recording offset…", Cmd::Cpu(crate::cpu::CpuCmd::AudioSettings)));
        items
    }

    /// Whether something played now is recorded: armed, `what` on in the filter, playing and not paused.
    /// Nothing is recorded during a count-in (spec §3).
    fn rec_live(&self, what: Opt) -> bool {
        let r = &self.state.rec;
        r.armed && r.count.is_none() && !self.pre_roll_active() && what.on() && self.transport.playing() && !self.transport.paused()
    }

    // A window redraw can defer a whole batch of MIDI input. Project the
    // arrival time back within this pass, never across a loop or punch.
    fn event_tick(&self) -> f64 {
        let now = self.transport.tick();
        let Some(at) = self.midi_play.arrival else { return now };
        let age = at.elapsed().as_secs_f64().min(2.);
        let p = &self.state.project;
        // The driver timestamp is in seconds. A batch can cross a tempo point,
        // so projecting with either the base BPM or the current BPM is insufficient.
        let at_tick = if self.transport.song() && !crate::scoring::data(&self.state).tempo.is_empty() {
            let map = p.tempo_map(self.state.tempo);
            map.tick((map.seconds(now) - age).max(0.)).min(now)
        } else {
            now - age * f64::from(p.ppq.max(1)) * p.tick_tempo(self.state.tempo) / 60.
        };
        let floor = self.selection_loop().map(|(a, _)| a)
            .or(self.state.rec.smart.origin).map_or(0., f64::from);
        at_tick.max(floor.min(now))
    }

    /// Capture the exact bytes sent to this instrument on the note take's timeline.
    /// Commit the playback refresh at the take boundary, even for a controller-only pass.
    pub(crate) fn record_performance(&mut self, row: usize, bytes: [u8; 3]) {
        self.start_on_input(Opt::Automation);
        if !self.rec_live(Opt::Automation) { return; }
        let Some(channel) = self.state.project.channels.get(row).map(|ch| ch.index) else { return };
        let song = self.transport.song();
        let now = self.event_tick();
        self.open_take(song);
        let Some(at) = self.rec_pattern_tick(now, song, channel) else { return };
        let tick = at.max(0.).floor() as u32;
        let controls = &mut crate::piano::pattern_mut(&mut self.state).controls;
        let i = controls.partition_point(|c| c.position <= tick);
        controls.insert(i, os_model::ControlPoint::performance(tick, channel, bytes));
        self.state.rec.take.as_mut().expect("take is open").has_performance = true;
    }

    fn finish_take_data(&mut self) {
        if self.state.rec.take.take().is_some_and(|take| take.has_performance) {
            self.state.piano.dirty = true;
            self.invalidate();
        }
    }

    /// A knob moved (`record_control`); smart recording buffers it as Playlist automation.
    pub(crate) fn record_knob(&mut self, id: KnobId) {
        if Opt::Smart.on(){self.smart_record_host(&crate::app::Action::Knob(id));return;}
        // A container member's level is recorded on its target, as its controller link records it.
        if let KnobId::Member(t, k, m, wet) = id {
            if let Some(target) = crate::container::level_target(&self.state, t, k, m, wet) {
                self.record_param(target, (0.0, 1.0), f64::from(self.state.knob(id)));
            }
            return;
        }
        use os_model::ControlPoint;
        if matches!(id, KnobId::ChanVol(_) | KnobId::ChanPan(_)) {
            self.start_on_input(Opt::Automation);
        }
        if !self.rec_live(Opt::Automation) {
            return;
        }
        self.record_control(&crate::app::Action::Knob(id));
    }

    /// A control moved (a channel's volume or pan knob, a mixer track's fader, pan, separation, equaliser or slot mix
    /// knob, the tempo): while recording automation its value goes into the current pattern as a control point at the
    /// playback position, in the setting's own unit (spec §2 Taking automation).
    pub(crate) fn record_control(&mut self, a: &crate::app::Action) {
        if Opt::Smart.on() { self.smart_record_host(a); return; }
        let Some((kind, value)) = point_of(&self.state, a) else { return };
        self.start_on_input(Opt::Automation);
        if self.rec_live(Opt::Automation) {
            self.record_point(kind, value);
        }
    }

    /// A plugin's parameter `target` moved in its own window to normalized `level`; `range` is its plain range as the
    /// plugin states it (spec §2 Taking automation; the value: `os_model::target::plugin_point_value`).
    pub(crate) fn record_param(&mut self, target: u32, range: (f64, f64), level: f64) {
        self.start_on_input(Opt::Automation);
        if self.rec_live(Opt::Automation) {
            self.record_point(target, os_model::target::plugin_point_value(range.0, range.1, level));
        }
    }

    /// Writes a control point on target word `kind` at the playback position, replacing the move's earlier points.
    fn record_point(&mut self, kind: u32, value: i32) {
        // Smart recording owns automation clips; the legacy writer must not also
        // write the same edit into a pattern and create a second undo step.
        if Opt::Smart.on() { return; }
        let song = self.transport.song();
        let t = self.transport.tick();
        self.open_take(song);
        let channel = crate::piano::channel(&self.state).unwrap_or(u16::MAX);
        let Some(at) = self.rec_pattern_tick(t, song, channel) else { return };
        let tick = at.max(0.0).round() as u32;
        let s = &mut self.state;
        let Some(take) = s.rec.take.as_mut() else { return };
        let last = take.controls.iter().find(|c| c.0 == kind).map(|c| c.1);
        take.controls.retain(|c| c.0 != kind);
        take.controls.push((kind, tick));
        if let Some(last) = last.filter(|&l| l < tick && !Opt::Blend.on()) {
            let p = crate::piano::pattern_mut(s);
            p.controls.retain(|c| !(c.kind == kind && c.position > last && c.position < tick));
        }
        crate::piano::set_control(s, (kind >> 16) as u16, kind as u16, tick, value);
        s.piano.dirty = true;
    }

    /// The score log's own source for `src` (the session keeps the log; AQUILA's `Src` also names MPE notes).
    fn log_src(src: Src) -> os_session::step_edit::Src {
        use os_session::step_edit::Src as L;
        match src {
            Src::Mpe(id) => L::Mpe(id),
            Src::Typing(k) => L::Typing(k as u64),
            #[cfg(test)]
            Src::Midi(k) => L::Midi(k),
            Src::Touch(k) => L::Touch(k),
            // A key of a keyboard or of a MIDI route: any number no MPE note has.
            Src::Input(MidiLane::Device(device, channel), key) => L::Mpe(1 << 62 | (device as u64) << 16 | u64::from(channel) << 8 | u64::from(key)),
            Src::Input(MidiLane::Route(route, channel), key) => L::Mpe(1 << 63 | (route as u64) << 16 | u64::from(channel) << 8 | u64::from(key)),
        }
    }

    /// A note went down (typing keyboard, MIDI, Touch controller): recorded from the playback position while
    /// recording (spec §2 Taking notes).
    pub(crate) fn record_down_with(&mut self, src: Src, key: u16, velocity: u8, extra: Extra) {
        let target = extra.channel.or_else(|| crate::piano::channel(&self.state));
        if let Some(channel) = target {
            self.memory_midi_down(src, key, velocity, channel);
            self.state.rec.log.down(Self::log_src(src), key, velocity, channel, self.midi_play.arrival.unwrap_or_else(std::time::Instant::now));
        }
        self.start_on_input(Opt::Notes);
        self.update_count_in();
        let Some(channel) = target else { return };
        let input = NoteInput { src, key, velocity, channel, extra };
        if self.rec_live(Opt::Notes) {
            self.begin_recorded_note(input, self.event_tick(), false);
        } else if self.state.rec.armed && Opt::Notes.on() && Opt::CaptureHeld.on() {
            if let Some(count) = &mut self.state.rec.count {
                count.held.retain(|note| note.src != src);
                count.held.push(input);
            }
        }
    }

    fn begin_recorded_note(&mut self, input: NoteInput, start: f64, from_count_in: bool) {
        let NoteInput { src, key, velocity, channel, extra } = input;
        if let Some(row) = self.state.project.channels.iter().position(|c| c.index == channel) {
            if !matches!(src, Src::Input(MidiLane::Route(..), _)) {
                crate::rack::focus_channel(&mut self.state, row);
            }
        } else {
            return;
        }
        let song = self.transport.song();
        if song && self.state.rec.punched_out {
            return;
        }
        self.open_take(song);
        let Some(at) = self.rec_pattern_tick(start, song, channel) else { return };
        if song {
            self.damage_win(crate::app::Win::Playlist);
        }
        let r = &mut self.state.rec;
        r.held.retain(|h| h.src != src);
        r.held.push(Held { src, key, velocity, channel, start, at, extra, release: None, from_count_in });
        if let Some(t) = r.take.as_mut().filter(|t| !t.channels.contains(&channel)) {
            t.channels.push(channel);
        }
        self.damage_piano();
    }

    /// A note went up: written when it was being recorded.
    pub(crate) fn record_up_with(&mut self, src: Src, release: Option<u8>) {
        self.memory_midi_up(src, release);
        self.state.rec.log.up(Self::log_src(src), self.midi_play.arrival.unwrap_or_else(std::time::Instant::now));
        self.update_count_in();
        let r = &mut self.state.rec;
        if let Some(count) = &mut r.count {
            count.held.retain(|note| note.src != src);
        }
        let Some(i) = r.held.iter().position(|h| h.src == src) else { return };
        let mut h = r.held.remove(i);
        h.release = release;
        let now = if self.transport.playing() && !self.transport.paused() { Some(self.event_tick()) } else { r.last };
        self.write_held(h, now);
    }

    /// The take starts: one undo step for it, with the playlist too in SONG mode (a clip may be placed).
    fn open_take(&mut self, song: bool) {
        let s = &mut self.state;
        if s.rec.take.as_ref().is_some_and(|t| t.pattern == s.pattern) {
            return;
        }
        let pattern = s.pattern;
        let snap = crate::history::Snap::pattern(s, pattern);
        let snap = if song {
            crate::playlist::arr_mut(s);
            crate::history::Snap::Several(vec![crate::history::Snap::Playlist(Box::new(crate::playlist::capture(s))), snap])
        } else {
            snap
        };
        crate::history::record(s, RECORDED, snap);
        s.rec.takes += 1;
        s.rec.take = Some(Take { pattern, has_performance: false, channels: Vec::new(), span: None, new: Vec::new(), controls: Vec::new(), clip: None });
    }

    /// The current pattern's tick at playback tick `t`: the tick itself in PAT mode; in SONG mode where a clip of the
    /// pattern plays there. Past the end of the take's clip that clip is made longer (to the end of `t`'s bar); with
    /// no clip, a whole-pattern clip just before `t` becomes the take's and grows, else one is placed from the start
    /// of that bar on the first lane with room, from `channel`'s own one down (spec §2).
    fn rec_pattern_tick(&mut self, t: f64, song: bool, channel: u16) -> Option<f64> {
        if !song {
            return Some(t);
        }
        let s = &mut self.state;
        let bar = s.project.bar_ticks().max(1);
        let pattern = s.pattern;
        let whole = |c: &os_model::Clip| c.source == ClipSource::Pattern(pattern) && c.window.is_none();
        let ti = t.max(0.0) as u32;
        if let Some(placement) = s.rec.take.as_ref().and_then(|take| take.clip).filter(|take| ti >= take.start) {
            let exists = placement.row.is_none_or(|row| crate::playlist::clips(s).iter()
                .any(|c| whole(c) && c.track == row && c.position == placement.start));
            if exists {
                extend_take_clip(s, pattern, ti.saturating_add(1));
                return Some(t - f64::from(placement.start));
            }
        }
        if let Some(p) = crate::piano::pattern_tick_in_song(s, t) {
            // The whole-pattern clip playing there becomes the take's.
            let under = crate::playlist::clips(s)
                .iter()
                .filter(|c| whole(c) && c.position <= ti && (f64::from(c.position) + p - t).abs() < 1e-6)
                .max_by_key(|c| c.position);
            let placement = under.map(|c| TakePlacement { row: Some(c.track), start: c.position, separate: false });
            if let Some(k) = s.rec.take.as_mut().filter(|k| k.clip.is_none()) {
                k.clip = placement;
            }
            return Some(p);
        }
        // A later take for the same pattern continues its timeline, including a clip that was previously recorded onto
        // a lane below the instrument. It is never extended over another clip: an occupied lane needs a new clip on a
        // free row.
        let instrument = crate::smart_recording::instrument_lane_for(s, channel);
        let lane = instrument.unwrap_or(s.playlist.track);
        let end = (ti / bar + 1) * bar;
        let clips = crate::playlist::clips(s);
        let earlier = clips.iter()
            .filter(|c| whole(c) && !c.muted && c.position <= ti && (c.track == lane || instrument.is_some()))
            .filter(|c| !clips.iter().any(|other| other.track == c.track && other.position < end && other.end() > c.end()))
            .max_by_key(|c| (c.track == lane, c.position))
            .map(|c| TakePlacement { row: Some(c.track), start: c.position, separate: false });
        if let Some(placement) = earlier {
            if let Some(k) = s.rec.take.as_mut() { k.clip = Some(placement); }
            extend_take_clip(s, pattern, ti.saturating_add(1));
            return Some(t - f64::from(placement.start));
        }

        let at = ti / bar * bar;
        let len = crate::piano::pattern_length(s, pattern).max(bar);
        let row = take_lane(s, lane, at, at.saturating_add(len), None, Some(channel));
        if let Some(track) = row {
            if track != lane {
                pin_take_destination(s, track);
            } else if instrument == Some(track) && crate::playlist::group_track(s, track).is_none() {
                // A new pattern has no committed notes yet, so it cannot identify
                // its Mixer output to the attached view until the first release.
                crate::attached_mixer::pin_lane(s, track);
            }
            crate::playlist::arr_mut(s).clips.push(os_model::Clip::new(at, len, track, ClipSource::Pattern(pattern)));
            crate::attached_mixer::clear(s);
            s.piano.dirty = true;
        } else {
            s.message = Some("Recording into the pattern. No free Playlist lane below has room for the take.".into());
            self.invalidate();
        }
        if let Some(k) = self.state.rec.take.as_mut() {
            k.clip = Some(TakePlacement { row, start: at, separate: true });
        }
        Some(t - f64::from(at))
    }

    /// Writes held note `h`, ending at playback tick `now` (None: where it started). A note held over the pattern's
    /// loop ends at the pattern's end.
    fn write_held(&mut self, h: Held, now: Option<f64>) {
        let s = &mut self.state;
        let Some(pattern) = s.rec.take.as_ref().map(|take| take.pattern) else { return };
        let (mut note, start, end) = held_note(s, pattern, h, now);
        let (a, b) = (note.position, note.position + note.length);
        if let Some(id)=h.extra.expression{if let Some(mut e)=s.project.mpe.get(id).cloned(){let duration=(end-start).max(1)as f32;for lane in &mut e.lanes{for point in lane.iter_mut(){point.at=(point.at/duration).clamp(0.,1.);}lane.sort_by(|a,b|a.at.total_cmp(&b.at));}note.expression=s.project.mpe.add(e);}}
        let take = s.rec.take.as_mut().expect("checked");
        let (lo, hi) = take.span.map_or((a, b), |(lo, hi)| (lo.min(a), hi.max(b)));
        take.span = Some((lo, hi));
        // Blend recorded notes: the earlier notes stay (spec §3).
        let (lo, hi) = if Opt::Blend.on() { (0, 0) } else { (lo, hi) };
        // The pattern as it is now, so edits made during the take stay: the take's span replaces the other notes on
        // its channels, and the new note joins.
        let i = match s.session.project.patterns.iter().position(|p| p.number == pattern) {
            Some(i) => i,
            None => {
                s.session.project.patterns.push(os_model::Pattern { number: pattern, ..os_model::Pattern::default() });
                s.session.project.patterns.len() - 1
            }
        };
        let p = &mut s.session.project.patterns[i];
        p.notes.retain(|n| take.new.contains(n) || !(take.channels.contains(&n.channel) && n.position >= lo && n.position < hi));
        p.notes.push(note);
        take.new.push(note);
        // A held note may end beyond the last note-on's bar. Keep its tail inside
        // the same playlist clip, including across a later recording take.
        if let Some(placement) = s.rec.take.as_ref().and_then(|take| take.clip) {
            extend_take_clip(s, pattern, placement.start.saturating_add(b));
        }
        // The time selection stays (it may be looping, spec §5).
        s.piano.select_notes(pattern, h.channel, Vec::new());
        s.piano.dirty = true;
        self.invalidate();
    }

    /// The take ends: the notes still held end where playback last was.
    pub(crate) fn end_take(&mut self) {
        let held = std::mem::take(&mut self.state.rec.held);
        let last = self.state.rec.last;
        for h in held {
            self.write_held(h, last);
        }
        self.finish_take_data();
    }

    fn update_count_in(&mut self) {
        let Some(count) = &mut self.state.rec.count else { return };
        let live = self.transport.playing() && !self.transport.paused();
        // Device startup and buffered rendering can be far apart. Count heard
        // frames for the display, and open the take only when the transport moves.
        if live && self.transport.tick() == count.start {
            let done = (self.transport.played_seconds() / count.beat.max(1e-6)) as u32;
            let left = count.beats.saturating_sub(done).max(1);
            if left != count.left {
                count.left = left;
                self.invalidate();
            }
            return;
        }
        let count = self.state.rec.count.take().unwrap();
        if live && !count.held.is_empty() && self.rec_live(Opt::Notes) && Opt::CaptureHeld.on()
            && count.pattern == self.state.pattern && count.song == self.transport.song()
        {
            if !self.state.rec.was_live {
                self.state.rec.since = Some(self.state.history.done());
                self.state.rec.takes = 0;
                self.state.rec.was_live = true;
            }
            for note in count.held {
                self.begin_recorded_note(note, count.start, true);
            }
        }
        self.invalidate();
    }

    /// Each tick: notes the playback position; when playback stops or pauses, or the pattern changes, the take ends;
    /// a stop disarms when "Disarm on stop" is on.
    pub(crate) fn record_tick(&mut self) {
        if let Err(e) = self.sync_input_monitor() { if self.state.message.as_ref() != Some(&e) { self.state.message = Some(e); self.invalidate(); } }
        if self.state.rec.preroll.is_some() && (!self.state.rec.armed || !self.transport.playing() || !self.pre_roll_active()) {
            self.state.rec.preroll=None;self.invalidate();
        }
        self.one_click_tick();
        if self.audio_rec.is_none()&&std::mem::take(&mut self.state.rec.close_after_audio){self.close_requested();}
        if self.audio_rec.is_none() && let Some((doing, next)) = self.after_take.take() { self.ask_discard(&doing, next); }
        self.smart_record_tick();
        self.update_count_in();
        if self.state.rec.waiting && self.transport.playing() {
            self.state.rec.waiting = false;
            self.invalidate();
        }
        let run_on = self.state.rec.armed && !Opt::Loop.on();
        run_on_flag().store(run_on, std::sync::atomic::Ordering::Relaxed);
        let sel = self.sync_loop_range();
        let live = self.transport.playing() && !self.transport.paused();
        // Punch (spec §5): armed with Loop record off, playback stops at the selection's end; held notes end there.
        if let Some((_, end)) = sel.filter(|_| live && run_on && self.state.rec.count.is_none()) {
            let end = f64::from(end);
            if self.transport.tick() >= end && self.state.rec.last.is_some_and(|l| l < end) {
                self.state.rec.last = Some(end);
                self.end_take();
                self.act(crate::app::Action::Stop);
                return;
            }
        }
        // Playback went back to the start (a loop, or a jump back): the pass's take ends there, its held notes at the
        // pattern's end; the next note starts a new take (spec §4).
        let now = self.transport.tick();
        if live && self.state.rec.last.is_some_and(|l| now < l) && self.state.rec.take.is_some() {
            let held = std::mem::take(&mut self.state.rec.held);
            for h in held {
                self.write_held(h, Some(f64::MIN));
            }
            self.finish_take_data();
        }
        // SONG mode, Start / Stop recording markers (audio/transport.md): passing a Stop recording marker ends the take
        // there (held notes end on it) and later notes are not recorded (measured in FL: notes after the marker were
        // not); passing a Start recording marker records again (Lemon Studio's choice). Recording before any of them
        // goes on as usual: FL recorded from the song's start with a Start recording marker later on.
        if live && self.transport.song() {
            let from = self.state.rec.last.filter(|&l| l <= now);
            let mut passed: Vec<(u32, u8)> = crate::playlist::markers(&self.state)
                .iter()
                .filter(|m| matches!(m.kind, TimeMarker::PUNCH_IN | TimeMarker::PUNCH_OUT))
                .filter(|m| from.is_some_and(|l| f64::from(m.position) > l && f64::from(m.position) <= now))
                .map(|m| (m.position, m.kind))
                .collect();
            passed.sort_unstable();
            for (at, kind) in passed {
                let out = kind == TimeMarker::PUNCH_OUT;
                if out && !self.state.rec.punched_out && self.state.rec.take.is_some() {
                    self.state.rec.last = Some(f64::from(at));
                    self.end_take();
                    self.invalidate();
                }
                self.state.rec.punched_out = out;
            }
        }
        if !live || self.state.rec.last.is_some_and(|l| now < l) {
            self.state.rec.punched_out = false;
        }
        // SONG mode: a note held past the take's clip makes it longer as playback runs (spec §2).
        if live && self.transport.song() && !self.state.rec.held.is_empty()
            && let Some(pattern) = self.state.rec.take.as_ref().map(|take| take.pattern)
            && extend_take_clip(&mut self.state, pattern, (now.max(0.0) as u32).saturating_add(1))
        {
            self.invalidate();
        }
        if live {
            self.state.rec.last = Some(now);
        }
        // Performance mode (spec: ui/performance-mode.md §3b): a stop with Record armed (since playback started) writes
        // what the launched tracks played.
        let r = &self.state.rec;
        if r.was_live && !live && r.armed && r.since.is_some() && self.transport.song()
            && let Some(stop) = r.last
        {
            let n = crate::perform::record(&mut self.state, stop.max(0.0) as u32);
            if n > 0 {
                self.state.message = Some(format!("Performance recorded: {n} clip{}", if n == 1 { "" } else { "s" }));
                self.invalidate();
            }
        }
        let r = &self.state.rec;
        let changed = r.take.as_ref().is_some_and(|t| t.pattern != self.state.pattern);
        if (r.was_live && !live) || changed {
            self.end_take();
            if !self.transport.playing() && self.state.rec.armed && Opt::DisarmOnStop.on() {
                self.state.rec.armed = false;
                self.invalidate();
            }
        }
        if !live {
            self.state.rec.last = None;
        }
        if live && !self.state.rec.was_live {
            self.state.rec.since = self.state.rec.armed.then(|| self.state.history.done());
            self.state.rec.takes = 0;
        }
        self.state.rec.was_live = live;
        let note_row = if self.state.song_mode && self.rec_live(Opt::Notes) {
            self.state.rec.take.as_ref().and_then(|take| take.clip)
                .map_or_else(|| crate::smart_recording::instrument_lane(&self.state).map(|(row, _)| row), |clip| clip.row)
        } else {
            None
        };
        if note_row != self.state.rec.note_record_row {
            self.state.rec.note_record_row = note_row;
            self.damage_win(crate::app::Win::Playlist);
        }
        if live && !self.state.rec.held.is_empty()
            && self.state.rec.take.as_ref().is_some_and(|take| take.pattern == self.state.pattern)
            && crate::workspace_visibility::shown(LIVE_NOTES)
        {
            self.damage_piano();
        }
    }

    /// TOOLS ▸ Cancel recording (spec: ui/cancel-recording.md §2): while Record is armed
    /// and playing (or counting in, or waiting for input), playback stops and every take recorded since it started is
    /// undone; notes still held are dropped. The undone takes can be redone.
    pub(crate) fn cancel_recording(&mut self) -> String {
        let r = &self.state.rec;
        if !r.armed || !(self.transport.playing() || r.count.is_some() || r.waiting) {
            return "Nothing is being recorded".into();
        }
        let takes = r.takes;
        self.cancel_audio_replacement();
        self.smart_cancel();
        self.state.rec.held.clear();
        self.state.rec.take = None;
        self.state.rec.waiting = false;
        self.state.rec.count = None;
        self.act(crate::app::Action::Stop);
        let mut undone = 0;
        while undone < takes && self.state.history.newest_done() == Some(RECORDED) {
            crate::history::undo(&mut self.state);
            undone += 1;
        }
        self.state.rec.since = None;
        self.state.rec.takes = 0;
        self.state.piano.dirty = true;
        self.invalidate();
        match undone {
            0 => "Recording canceled".into(),
            1 => "Recording canceled: 1 take undone".into(),
            n => format!("Recording canceled: {n} takes undone"),
        }
    }
}


/// The control point a control's present value makes: its target word and the value in the setting's own unit (spec:
/// audio/automation.md "Pattern control points"). The main volume and pitch are not recorded (FL recorded nothing for
/// the main volume).
fn point_of(s: &State, a: &crate::app::Action) -> Option<(u32, i32)> {
    use crate::app::Action;
    use os_model::target;
    let track = |t: u16| s.project.mixer.iter().find(|m| m.index == t);
    let r = |v: f64| v.round() as i32;
    Some(match *a {
        Action::Knob(id @ (KnobId::ChanVol(row) | KnobId::ChanPan(row))) => {
            let param = if matches!(id, KnobId::ChanVol(_)) { target::CHANNEL_VOLUME } else { target::CHANNEL_PAN };
            (target::channel(s.project.channels.get(row)?.index, param), r(f64::from(s.knob(id)) * 12800.0))
        }
        Action::Fader(t) => (target::mixer(t, target::MIXER_VOLUME), r(track(t)?.volume.unwrap_or(0.8) * 16000.0)),
        Action::Knob(KnobId::MixPan(t)) => (target::mixer(t, target::MIXER_PAN), r(track(t)?.pan.unwrap_or(0.0) * 6400.0)),
        Action::Knob(KnobId::MixSep(t)) => (target::mixer(t, target::MIXER_SEPARATION), r(track(t)?.stereo_separation.unwrap_or(0.0) * 64.0)),
        Action::Knob(KnobId::SlotMix(t, k)) => (target::slot(t, k.min(9), target::SLOT_MIX), r(track(t)?.slot_mix[usize::from(k.min(9))] * 12800.0)),
        Action::Knob(KnobId::Eq(t, b, f)) => {
            let (b, f) = (b.min(2), f.min(2));
            let id = [target::EQ_GAIN, target::EQ_FREQ, target::EQ_WIDTH][usize::from(f)] + b;
            (target::mixer(t, id), track(t)?.eq[usize::from(b)][usize::from(f)])
        }
        Action::Tempo => (target::TEMPO, r(s.tempo * 1000.0)),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Action;
    use crate::playlist::{Cmd, Popup};
    use os_ui::{Canvas, Rect};
    use winit::keyboard::KeyCode;

    /// A new project's pattern 1 emptied, the first channel selected, the main snap at Step (24 ticks at 96 PPQ);
    /// Record arms without asking.
    fn app() -> App {
        crate::settings_file::set_flag("rec_ask", false);
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        app.state.selected_channel = 0;
        app.state.pattern = 1;
        app.state.project.patterns.iter_mut().for_each(|p| p.notes.clear());
        app.state.global_snap.now = Snap::Step;
        // These legacy tests exercise the explicit notes+automation workflow, not the newer startup defaults.
        app.state.toggles.push("typing");
        crate::settings_file::set_flag("rec_automation",true);
        crate::settings_file::set_flag("rec_filter_explicit",true);
        app
    }

    /// Typing key `code` going down or up at playback tick `t`.
    fn key(app: &mut App, code: KeyCode, down: bool, t: f64, song: bool) {
        app.transport.pretend_at(t, song);
        app.record_tick();
        assert!(app.typing_key(code, down, false, false));
    }

    fn stop(app: &mut App) {
        app.transport.stop();
        app.record_tick();
    }

    /// Pattern 1's notes as (position, length, channel).
    fn notes(app: &App) -> Vec<(u32, u32, u16)> {
        let mut v: Vec<_> =
            app.state.project.pattern(1).map_or(vec![], |p| p.notes.iter().map(|n| (n.position, n.length, n.channel)).collect());
        v.sort_unstable();
        v
    }

    fn hit_rect(app: &App, a: &Action) -> Rect {
        app.hits.iter().rev().find(|h| &h.action == a).map(|h| h.rect).unwrap_or_else(|| panic!("no hit for {a:?}"))
    }

    #[test]
    fn held_midi_notes_paint_and_grow_before_release_without_committing_the_preview() {
        use crate::{app::Win, midi_in::Msg, piano::Geom};
        let mut app = app();
        app.transport.shutdown();
        app.state.z = vec![Win::PianoRoll];
        app.state.show_browser = false;
        app.state.startup_layout_pending = false;
        crate::settings_file::set_flag(Opt::QuantizeStart.check().key, false);
        crate::settings_file::set_flag(Opt::QuantizeEnd.check().key, false);
        app.toggle_record();
        app.transport.pretend_at(0., false); app.tick();
        let mut canvas = Canvas::new(1500, 900, 1.).unwrap();
        app.paint(&mut canvas, None);
        let grid = hit_rect(&app, &Action::PianoGrid);
        let g = Geom::new(&app.state, grid);
        let y = g.note_rect(&Note { key: 60, length: 1, ..Note::step(0, 0) }).unwrap().cy() as u32;
        let x1 = g.x_of(20.) as u32;
        let x2 = g.x_of(60.) as u32;
        assert!(grid.contains(x1 as f32, y as f32));
        let empty1 = canvas.pixmap.pixel(x1, y).unwrap();
        let empty2 = canvas.pixmap.pixel(x2, y).unwrap();
        app.transport.pretend_at(13., false); app.record_tick();
        app.midi_notes(vec![Msg::On { ch: 0, key: 60, vel: 100 }]);
        app.transport.pretend_at(37., false); app.tick();
        app.paint(&mut canvas, None);
        assert!(crate::piano::notes(&app.state).is_empty(), "the held preview is not project data");
        assert_ne!(canvas.pixmap.pixel(x1, y).unwrap(), empty1, "held note must be visible before release");
        assert_eq!(canvas.pixmap.pixel(x2, y).unwrap(), empty2, "the note has not grown this far yet");
        assert!(!app.hits.iter().any(|h| matches!(h.action, Action::PianoNote(_))), "preview is read-only");
        app.transport.pretend_at(85., false); app.tick();
        app.paint(&mut canvas, None);
        assert_ne!(canvas.pixmap.pixel(x2, y).unwrap(), empty2, "held note grows with recording time");
        app.midi_notes(vec![Msg::Off { ch: 0, key: 60, vel: 45 }]);
        let saved = crate::piano::notes(&app.state).to_vec();
        assert_eq!(saved.len(), 1);
        assert_eq!((saved[0].position, saved[0].length, saved[0].key), (13, 72, 60));
        stop(&mut app);
        crate::history::undo(&mut app.state);
        assert!(crate::piano::notes(&app.state).is_empty());
        crate::history::redo(&mut app.state);
        let reopened = os_flp::project::load(&os_flp::project::create(&app.state.project).unwrap()).unwrap();
        assert_eq!(reopened.pattern(1).unwrap().notes, saved);
    }

    #[test]
    fn live_note_preview_visibility_and_quantization_keep_the_recorded_midi_unchanged() {
        use crate::midi_in::Msg;
        let mut app = app(); app.transport.shutdown();
        app.toggle_record();
        app.transport.pretend_at(13., false); app.record_tick();
        app.midi_notes(vec![Msg::On { ch: 0, key: 64, vel: 100 }]);
        let preview = held_notes(&app.state, 70.);
        assert_eq!(preview.len(), 1);
        // It grows with the playback from its quantized start; the end is quantized once written.
        let (a, b) = quantized(&app.state, 13, 70);
        assert_eq!((preview[0].position, preview[0].length), (a, 70 - a));
        assert!(crate::piano::notes(&app.state).is_empty());
        app.record_menu(10., 50.);
        let notes = &app.state.playlist.popup.as_ref().unwrap().items.iter().find(|i| i.label == "Note recording").unwrap().children;
        let command = notes.iter().find(|i| i.cmd == Cmd::Rec(RecCmd::LiveNotes(false))).unwrap().cmd.clone();
        crate::playlist::run(&mut app, command);
        assert!(!crate::workspace_visibility::shown(LIVE_NOTES));
        assert!(held_notes(&app.state, 70.).is_empty());
        assert_eq!(app.state.rec.held.len(), 1);
        crate::workspace_visibility::toggle(LIVE_NOTES);
        assert_eq!(held_notes(&app.state, 70.), preview);
        let selected = app.state.pattern;
        app.state.pattern = 2;
        assert!(held_notes(&app.state, 70.).is_empty(), "a different pattern never shows this take");
        app.state.pattern = selected;
        app.transport.pretend_at(70., false);
        app.midi_notes(vec![Msg::Off { ch: 0, key: 64, vel: 64 }]);
        assert!(held_notes(&app.state, 70.).is_empty());
        let committed = crate::piano::notes(&app.state);
        assert_eq!((committed[0].position, committed[0].length, committed[0].key, committed[0].velocity),
            (preview[0].position, b - a, preview[0].key, preview[0].velocity));
        stop(&mut app);
    }

    #[test]
    fn live_preview_respects_count_in_loop_boundaries_stop_and_cancel() {
        use crate::midi_in::Msg;
        let mut app = app(); app.transport.shutdown();
        crate::settings_file::set_flag(Opt::Precount.check().key, true);
        crate::settings_file::set_flag(Opt::QuantizeEnd.check().key, false);
        app.state.piano.marker = 5;
        app.toggle_record(); app.act(Action::Play); app.transport.pretend_at(5., false);
        app.midi_notes(vec![Msg::On { ch: 0, key: 64, vel: 100 }]);
        assert!(held_notes(&app.state, 5.).is_empty(), "count-in is not a recorded take");
        app.transport.pretend_at(36., false); app.record_tick();
        let preview = held_notes(&app.state, 36.);
        assert_eq!((preview[0].position, preview[0].length), (5, 31));
        app.midi_notes(vec![Msg::Off { ch: 0, key: 64, vel: 64 }]); stop(&mut app);
        assert!(held_notes(&app.state, 36.).is_empty());
        assert_eq!((crate::piano::notes(&app.state)[0].position, crate::piano::notes(&app.state)[0].length), (5, 31));

        crate::settings_file::set_flag(Opt::Precount.check().key, false);
        crate::settings_file::set_flag(Opt::QuantizeStart.check().key, false);
        crate::settings_file::set_flag(Opt::Loop.check().key, true);
        app.state.project.patterns.iter_mut().for_each(|p| { p.notes.clear(); p.length = Some(384); });
        if !app.state.rec.armed { app.toggle_record(); }
        app.transport.pretend_at(350., false); app.record_tick();
        app.midi_notes(vec![Msg::On { ch: 0, key: 60, vel: 100 }]);
        assert_eq!(held_notes(&app.state, 383.)[0].length, 33);
        app.transport.pretend_at(5., false); app.record_tick();
        assert!(held_notes(&app.state, 5.).is_empty());
        assert_eq!((crate::piano::notes(&app.state)[0].position, crate::piano::notes(&app.state)[0].length), (350, 34));
        app.midi_notes(vec![Msg::Off { ch: 0, key: 60, vel: 64 }]); stop(&mut app);
        crate::settings_file::set_flag(Opt::Loop.check().key, false);
        app.transport.pretend_at(10., false); app.record_tick();
        app.midi_notes(vec![Msg::On { ch: 0, key: 67, vel: 100 }]);
        assert!(!held_notes(&app.state, 30.).is_empty());
        app.cancel_recording();
        assert!(held_notes(&app.state, 30.).is_empty(), "cancel removes uncommitted previews");
        assert!(!crate::piano::notes(&app.state).iter().any(|n| n.key == 67));
    }

    /// The button arms/disarms; the legacy question keeps its filter choices. The right-click menu
    /// holds the recording filters, options and quantization settings.
    #[test]
    fn button_and_menu() {
        let Ok(mut c) = Canvas::new(1920, 1080, 1.0) else { return };
        let mut app = app();
        crate::settings_file::set_flag("rec_ask", true);
        app.paint(&mut c, None);
        let b = hit_rect(&app, &Action::Record);
        let hint = app.hits.iter().rev().find(|h| h.action == Action::Record).map(|h| h.hint.to_string());
        assert_eq!(hint.as_deref(), Some("Record (notes, automation) (R) - right-click for options"));
        app.mouse_move(b.cx(), b.cy());
        app.mouse_down();
        app.mouse_up();
        assert!(app.state.rec.armed,"the current Record button arms directly");
        app.toggle_record();
        app.record_question(); // Legacy explicit choices still keep their behavior.
        let Some(Popup { items, x, .. }) = app.state.playlist.popup.clone() else { panic!("no question") };
        let labels: Vec<&str> = items.iter().map(|i| i.label.as_ref()).collect();
        assert_eq!(
            labels,
            [
                "What would you like to record?",
                "Notes and automation",
                "Notes only",
                "Automation only",
                "Audio, into the arranger as an audio clip",
                "Audio, into the audio editor",
                "",
                "Don't ask again"
            ]
        );
        assert_eq!(x, b.x, "under the button");
        assert!(items[5].enabled && items[5].cmd == Cmd::OneClickEditor);
        app.state.playlist.popup = None;
        crate::playlist::run(&mut app, Cmd::Rec(RecCmd::Arm { notes: true, automation: false }));
        assert!(app.state.rec.armed && Opt::Notes.on() && !Opt::Automation.on());
        app.toggle_record();
        assert!(!app.state.rec.armed && app.state.playlist.popup.is_none(), "disarming never asks");
        crate::playlist::run(&mut app, Cmd::Rec(RecCmd::AskOff));
        assert!(!Opt::Ask.on());
        crate::playlist::run(&mut app, Cmd::Record(Opt::Automation));
        app.mouse_down();
        app.mouse_up();
        assert!(app.state.rec.armed);
        app.mouse_down_right();
        app.mouse_up();
        let Some(Popup { items, .. }) = app.state.playlist.popup.clone() else { panic!("no menu") };
        let labels: Vec<&str> = items.iter().map(|i| i.label.as_ref()).collect();
        assert_eq!(
            labels,
            [
                "Recording filter",
                "Notes",
                "Automation",
                "Audio",
                "",
                AUTO_ARM_LABEL,
                "Transport",
                "Note recording",
                "Automation recording",
                "Audio recording",
            ]
        );
        assert!(items[6].children.iter().any(|i| i.cmd == Cmd::Record(Opt::Wait)));
        assert!(items[7].children.iter().any(|i| i.cmd == Cmd::Record(Opt::Blend)));
        assert!(items[9].children.iter().any(|i| i.label == "Recording format"));
        let ll = items[9].children.iter().find(|i| i.label == crate::prefs::LOW_LATENCY_MONITORING.label).unwrap();
        let _ll_lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(ll.cmd, Cmd::Rec(RecCmd::LowLatencyMonitoring(!crate::prefs::check(&crate::prefs::LOW_LATENCY_MONITORING))));
        assert_eq!(ll.mark, crate::playlist::Mark::Check(crate::prefs::check(&crate::prefs::LOW_LATENCY_MONITORING)));
        let was_ll = crate::prefs::check(&crate::prefs::LOW_LATENCY_MONITORING);
        crate::playlist::run(&mut app, ll.cmd.clone());
        assert_eq!(crate::prefs::check(&crate::prefs::LOW_LATENCY_MONITORING), !was_ll);
        assert_eq!(crate::transport::low_latency_monitoring(), !was_ll);
        crate::prefs::set_check(&crate::prefs::LOW_LATENCY_MONITORING, was_ll);
        assert_eq!(crate::transport::low_latency_monitoring(), was_ll);
        drop(_ll_lock);
        let modes = &items[9].children.iter().find(|i| i.label == "Recording mode").unwrap().children;
        let current = AudioMode::current();
        assert_eq!(modes[0].cmd, Cmd::Rec(RecCmd::AudioMode(AudioMode::CompTakes)));
        assert_eq!(modes[1].cmd, Cmd::Rec(RecCmd::AudioMode(AudioMode::StackRecordings)));
        assert_eq!(modes[2].cmd, Cmd::Rec(RecCmd::AudioMode(AudioMode::ReplaceRecording)));
        assert_eq!(modes[1].mark, crate::playlist::Mark::Radio(current == AudioMode::StackRecordings));
        crate::settings_file::set_flag(Opt::Wait.check().key, true);
        app.state.rec.waiting = true;
        crate::playlist::run(&mut app, Cmd::Record(Opt::Wait));
        assert!(!Opt::Wait.on() && !app.state.rec.waiting);
        assert!(Opt::Notes.on() && Opt::Automation.on() && Opt::QuantizeStart.on() && Opt::QuantizeEnd.on() && !Opt::DisarmOnStop.on());
        crate::playlist::run(&mut app, Cmd::Record(Opt::DisarmOnStop));
        assert!(Opt::DisarmOnStop.on());
        app.state.playlist.popup = None;
        app.mouse_down();
        app.mouse_up();
        assert!(!app.state.rec.armed, "a click disarms");
    }

    #[test]
    fn new_instruments_prepare_notes_only_and_record_to_the_created_destination() {
        use crate::plugin_menu::PlugCmd;
        let previous_filter = || {
            crate::mixer_recording::flag(Opt::Notes, false);
            crate::mixer_recording::flag(Opt::Automation, true);
            crate::mixer_recording::flag(Opt::Audio, true);
            crate::settings_file::set_flag("rec_filter_explicit", true);
        };
        for lane in [None, Some(3)] {
            previous_filter();
            let mut app = app();
            previous_filter();
            app.empty_project();
            app.plugins = crate::plugins::Plugins::builtins();
            assert!(!app.state.rec.armed && !Opt::Notes.on() && Opt::Audio.on() && Opt::Automation.on());
            let sampler = app.plugins.index_of(crate::osc3::LEMON_TRIO).unwrap();
            let old_count = app.state.project.channels.len();
            let command = lane.map_or(PlugCmd::Generator { index: sampler, after: None }, |row| {
                PlugCmd::PlaylistInstrument { index: sampler, row }
            });
            crate::playlist::run(&mut app, Cmd::Plugin(command));
            assert_eq!(app.state.project.channels.len(), old_count + 1);
            assert!(app.state.rec.armed && !app.transport.playing());
            assert!(Opt::Notes.on() && !Opt::Audio.on() && !Opt::Automation.on());
            assert!(!crate::settings_file::flag("rec_filter_explicit", true));
            let channel = app.state.project.channels[app.state.selected_channel].index;
            let pattern = app.state.pattern;
            if let Some(row) = lane {
                assert!(app.state.song_mode);
                assert_eq!(app.state.playlist.track, row);
                assert!(app.state.project.instrument_lanes.iter().any(|entry| {
                    entry.0 == channel && entry.2 == row && entry.3 == pattern
                }));
            }
            app.play_from_stop();
            let src = Src::Midi(60);
            app.transport.pretend_at(10., lane.is_some());
            app.record_down_with(src, 60, 100, Extra::default());
            app.transport.pretend_at(60., lane.is_some());
            app.record_up_with(src, None);
            stop(&mut app);
            assert!(app.state.project.pattern(pattern).unwrap().notes.iter().any(|n| n.channel == channel));
            crate::mixer_recording::audio_filter();
            assert!(Opt::Audio.on() && !Opt::Notes.on() && !Opt::Automation.on());
        }

        let mut app = app();
        app.plugins = crate::plugins::Plugins::builtins();
        previous_filter();
        crate::playlist::run(&mut app, Cmd::Record(Opt::AutoArmInstrument));
        let sampler = app.plugins.index_of(crate::osc3::LEMON_TRIO).unwrap();
        crate::plugin_menu::add_generator(&mut app, sampler, None);
        assert!(!app.state.rec.armed);
        assert!(!Opt::Notes.on() && Opt::Audio.on() && Opt::Automation.on());
    }

    /// PAT mode: notes go in the current pattern for the selected channel, quantized to the main snap, as long as they
    /// were held; a second take replaces the earlier notes starting inside it; each take is one undo step.
    #[test]
    fn records_and_replaces_in_pat_mode() {
        let mut app = app();
        // Not armed: nothing is written while playing.
        key(&mut app, KeyCode::KeyZ, true, 10.0, false);
        key(&mut app, KeyCode::KeyZ, false, 50.0, false);
        assert!(notes(&app).is_empty());
        app.toggle_record();
        // 30..100 rounds to 24..96; 190..205 to 192..216 (the end rounds onto the start: one step long).
        key(&mut app, KeyCode::KeyZ, true, 30.0, false);
        assert!(app.state.rec.recording());
        key(&mut app, KeyCode::KeyZ, false, 100.0, false);
        key(&mut app, KeyCode::KeyX, true, 190.0, false);
        key(&mut app, KeyCode::KeyX, false, 205.0, false);
        stop(&mut app);
        assert_eq!(notes(&app), [(24, 72, 0), (192, 24, 0)]);
        assert!(!app.state.rec.recording() && app.state.rec.armed, "a stop ends the take and keeps Record armed");
        assert_eq!(app.state.history.entries(&app.state.session.settings).last().map(|e| e.1), Some(RECORDED));

        // Another take from 170 to 260: the note starting at 192 goes, the one at 24 (before the take) stays.
        let steps = app.state.history.len();
        key(&mut app, KeyCode::KeyC, true, 170.0, false);
        key(&mut app, KeyCode::KeyC, false, 260.0, false);
        stop(&mut app);
        assert_eq!(notes(&app), [(24, 72, 0), (168, 96, 0)]);
        assert_eq!(app.state.history.len(), steps + 1);
        crate::history::undo(&mut app.state);
        assert_eq!(notes(&app), [(24, 72, 0), (192, 24, 0)]);

        // A note held when playback stops ends where playback last was; Line leaves times as played.
        app.state.global_snap.now = Snap::Line;
        key(&mut app, KeyCode::KeyV, true, 301.0, false);
        app.transport.pretend_at(333.0, false);
        app.record_tick();
        stop(&mut app);
        assert!(notes(&app).contains(&(301, 32, 0)), "{:?}", notes(&app));
    }

    /// New forgets what the interface remembered of the old project: a take and its held note go unwritten, the
    /// selected channel and track, the mixer's solo memory and the windows showing the old project's things.
    #[test]
    fn new_forgets_the_old_project() {
        let mut app = app();
        app.toggle_record();
        key(&mut app, KeyCode::KeyZ, true, 30.0, false);
        assert!(app.state.rec.holding());
        app.state.selected_channel = 3;
        app.state.selected_mixer = 7;
        app.state.mixer.solo = Some((vec![7], vec![(1, true)]));
        app.state.raise(crate::app::Win::Events);
        assert!(app.state.z.contains(&crate::app::Win::Events));
        app.empty_project();
        app.record_tick();
        assert!(!app.state.rec.recording() && app.state.rec.armed);
        assert!(app.state.project.patterns.iter().all(|p| p.notes.is_empty()), "the held note was not written into the new project");
        assert_eq!((app.state.selected_channel, app.state.selected_mixer), (0, 1));
        assert!(app.state.mixer.solo.is_none());
        assert!(!app.state.z.contains(&crate::app::Win::Events));
    }

    /// An edit made to the pattern during a take stays when the take writes its next note.
    #[test]
    fn an_edit_during_a_take_stays() {
        let mut app = app();
        app.toggle_record();
        key(&mut app, KeyCode::KeyZ, true, 30.0, false);
        key(&mut app, KeyCode::KeyZ, false, 100.0, false);
        // Drawn while recording, outside the take's span and on another channel.
        if let Some(p) = app.state.project.patterns.iter_mut().find(|p| p.number == 1) {
            p.notes.push(Note { length: 24, ..Note::step(0, 600) });
            p.notes.push(Note { length: 24, ..Note::step(1, 48) });
        }
        key(&mut app, KeyCode::KeyX, true, 190.0, false);
        key(&mut app, KeyCode::KeyX, false, 205.0, false);
        stop(&mut app);
        assert_eq!(notes(&app), [(24, 72, 0), (48, 24, 1), (192, 24, 0), (600, 24, 0)]);
    }

    /// MIDI channel through (spec: ui/channel-rack.md §18): a note recorded from a MIDI device takes the MIDI channel it
    /// came on as its colour group; with the entry unticked it keeps the first.
    #[test]
    fn midi_notes_record_their_channel_as_colour() {
        use crate::midi_in::Msg;
        let mut app = app();
        app.toggle_record();
        let groups = |app: &App| -> Vec<u8> { app.state.project.pattern(1).map_or(vec![], |p| p.notes.iter().map(|n| n.group & 0x0F).collect()) };
        app.transport.pretend_at(0.0, false);
        app.record_tick();
        app.midi_notes(vec![Msg::On { ch: 4, key: 60, vel: 100 }]);
        app.transport.pretend_at(24.0, false);
        app.record_tick();
        app.midi_notes(vec![Msg::Off { ch: 4, key: 60, vel: 64 }]);
        stop(&mut app);
        assert_eq!(groups(&app), [4]);
        crate::rack::run(&mut app, crate::rack::RCmd::Through(0));
        assert!(!crate::rack::through(&app.state, 0));
        app.transport.pretend_at(48.0, false);
        app.record_tick();
        app.midi_notes(vec![Msg::On { ch: 4, key: 62, vel: 100 }]);
        app.transport.pretend_at(72.0, false);
        app.record_tick();
        app.midi_notes(vec![Msg::Off { ch: 4, key: 62, vel: 64 }]);
        stop(&mut app);
        assert_eq!(groups(&app), [4, 0], "unticked: the first colour");
    }

    /// SONG mode: with no clip of the pattern at the song position, one is placed from the start of that bar on the
    /// first free track, and the note lands in it (spec §2 Taking notes).
    #[test]
    fn places_a_clip_in_song_mode() {
        let mut app = app();
        crate::playlist::arr_mut(&mut app.state).clips.clear();
        app.toggle_record();
        let bar = f64::from(app.state.project.bar_ticks());
        key(&mut app, KeyCode::KeyZ, true, bar + 48.0, true);
        key(&mut app, KeyCode::KeyZ, false, bar + 96.0, true);
        stop(&mut app);
        let clips = crate::playlist::clips(&app.state);
        assert_eq!(clips.len(), 1);
        assert_eq!((clips[0].position, clips[0].track, clips[0].source), (bar as u32, 0, ClipSource::Pattern(1)));
        assert_eq!(notes(&app), [(48, 48, 0)]);
        // Undo takes the clip away with the notes.
        crate::history::undo(&mut app.state);
        assert!(crate::playlist::clips(&app.state).is_empty() && notes(&app).is_empty());
    }

    #[test]
    fn recording_new_instrument_patterns_uses_free_lanes_below() {
        use crate::playlist as pl;
        for attached in [false, true] {
            let mut app = app();
            app.state.project.channels[0].kind = os_model::ChannelKind::Plugin;
            pl::arr_mut(&mut app.state).clips.clear();
            assert!(app.route_instrument_lane(0, 10));
            if attached {
                crate::attached_mixer::toggle(&mut app);
            }
            let base = crate::smart_recording::instrument_lane(&app.state).unwrap().0;
            let bar = app.state.project.bar_ticks();
            app.toggle_record();

            let record_note = |app: &mut App, start: u32, end: u32, note: u8| {
                app.transport.pretend_at(f64::from(start), true);
                app.record_tick();
                app.record_down_with(Src::Midi(note), u16::from(note), 100, Extra::default());
                app.transport.pretend_at(f64::from(end), true);
                app.record_up_with(Src::Midi(note), None);
                stop(app);
            };
            record_note(&mut app, 24, 72, 60);
            let first = pl::clips(&app.state)[0].clone();
            assert_eq!((first.source, first.track), (ClipSource::Pattern(1), base));

            // Fresh pattern takes use the next lane with room, including with the Mixer attached.
            crate::patterns::select(&mut app.state, 2);
            record_note(&mut app, 24, 72, 64);
            let second = pl::clips(&app.state)[1].clone();
            assert_eq!(second.source, ClipSource::Pattern(2));
            assert_eq!(second.position, first.position);
            let rows = pl::Rows::new(&app.state);
            assert!(rows.rank(second.track) > rows.rank(first.track), "the second take appears below the first");
            if !attached { assert_eq!(second.track, first.track + 1); }
            assert!(app.state.project.pattern(1).unwrap().notes.iter().any(|n| n.key == 60 && n.channel == 0));
            assert!(app.state.project.pattern(2).unwrap().notes.iter().any(|n| n.key == 64 && n.channel == 0));
            assert_eq!(app.state.project.channels[0].mixer_track, 10);

            // Adding notes to that pattern again continues its existing clip.
            record_note(&mut app, bar + 24, bar + 72, 67);
            assert_eq!(pl::clips(&app.state).len(), 2);
            assert_eq!(pl::clips(&app.state)[1].track, second.track);
            assert_eq!(pl::clips(&app.state)[1].length, 2 * bar);
            crate::history::undo(&mut app.state);
            assert_eq!(pl::clips(&app.state)[1], second);
            crate::history::undo(&mut app.state);
            assert_eq!(pl::clips(&app.state), [first.clone()]);
            crate::history::redo(&mut app.state);
            assert_eq!(pl::clips(&app.state), [first, second]);
        }
    }

    #[test]
    fn growing_takes_skip_blocked_lanes_and_preserve_notes_at_capacity() {
        use crate::playlist as pl;
        let mut app = app();
        app.state.project.channels[0].kind = os_model::ChannelKind::Plugin;
        pl::arr_mut(&mut app.state).clips.clear();
        assert!(app.route_instrument_lane(0, 10));
        let bar = app.state.project.bar_ticks();
        let old_pattern = ClipSource::Pattern(99);
        pl::arr_mut(&mut app.state).clips = vec![
            os_model::Clip::new(0, bar, 0, old_pattern),
            os_model::Clip::new(bar, bar, 3, old_pattern),
        ];
        pl::arr_mut(&mut app.state).tracks[1].locked = true;
        pl::arr_mut(&mut app.state).tracks[2].mode = os_model::PlaylistTrackMode::Audio;
        pl::arr_mut(&mut app.state).visible_tracks = Some(4);
        app.toggle_record();
        key(&mut app, KeyCode::KeyZ, true, 24.0, true);
        assert_eq!(pl::clips(&app.state)[2].track, 3, "the other clip starts at the end of the first bar");
        key(&mut app, KeyCode::KeyZ, false, f64::from(bar + 96), true);
        assert_eq!(pl::clips(&app.state)[2].track, 4, "growing into an occupied bar moves the entire take");
        assert_eq!(pl::clips(&app.state)[2].length, 2 * bar);
        assert_eq!(pl::track_count(&app.state), 5, "recording reveals a new lane when needed");
        stop(&mut app);

        for row in 1..pl::TRACKS as usize {
            pl::arr_mut(&mut app.state).tracks[row].locked = true;
        }
        crate::patterns::select(&mut app.state, 2);
        key(&mut app, KeyCode::KeyX, true, 24.0, true);
        key(&mut app, KeyCode::KeyX, false, 96.0, true);
        assert!(app.state.message.as_deref().unwrap().contains("No free Playlist lane below"));
        assert_eq!(pl::clips(&app.state).len(), 3, "at capacity, the app never stacks a clip");
        assert_eq!(app.state.project.pattern(2).unwrap().notes.len(), 1, "MIDI notes are still recorded");
        stop(&mut app);
    }

    /// SONG mode: one clip per take; when playback runs past its end the clip is made longer to the bar's end instead
    /// of a second clip being placed (spec §2 Taking notes).
    #[test]
    fn extends_the_take_clip_in_song_mode() {
        let mut app = app();
        crate::playlist::arr_mut(&mut app.state).clips.clear();
        app.toggle_record();
        let bar = app.state.project.bar_ticks();
        let b = f64::from(bar);
        key(&mut app, KeyCode::KeyZ, true, 48.0, true);
        key(&mut app, KeyCode::KeyZ, false, 96.0, true);
        key(&mut app, KeyCode::KeyX, true, b + 48.0, true);
        key(&mut app, KeyCode::KeyX, false, b + 72.0, true);
        stop(&mut app);
        let clips = crate::playlist::clips(&app.state);
        assert_eq!(clips.len(), 1, "{clips:?}");
        assert_eq!((clips[0].position, clips[0].length), (0, 2 * bar));
        assert_eq!(notes(&app), [(48, 48, 0), (bar + 48, 24, 0)]);
    }

    /// SONG mode: the take's clip, placed on the first track free for the pattern's length, grew over a clip further
    /// along that track. It moves to the first track free over its whole length.
    #[test]
    fn a_growing_take_clip_leaves_a_taken_track() {
        let mut app = app();
        crate::playlist::arr_mut(&mut app.state).clips.clear();
        let bar = app.state.project.bar_ticks();
        let b = f64::from(bar);
        // Another pattern's clip on track 1 from bar 2.
        let other = app.state.pattern + 1;
        crate::playlist::arr_mut(&mut app.state).clips.push(os_model::Clip::new(bar, bar, 0, ClipSource::Pattern(other)));
        app.toggle_record();
        key(&mut app, KeyCode::KeyZ, true, 48.0, true);
        key(&mut app, KeyCode::KeyZ, false, 96.0, true);
        key(&mut app, KeyCode::KeyX, true, b + 48.0, true);
        key(&mut app, KeyCode::KeyX, false, b + 72.0, true);
        stop(&mut app);
        let clips = crate::playlist::clips(&app.state);
        let take = clips.iter().find(|c| c.source == ClipSource::Pattern(app.state.pattern)).expect("the take's clip");
        assert_eq!((take.position, take.length), (0, 2 * bar));
        assert!(!clips.iter().any(|o| o.track == take.track && o.position < take.end() && o.end() > take.position && o.source != take.source), "{clips:?}");
        assert_eq!(notes(&app), [(48, 48, 0), (bar + 48, 24, 0)]);
    }

    /// ML Studio keeps a later take on the current playlist lane in the same pattern,
    /// extending its clip across a gap instead of making another pattern instance.
    #[test]
    fn takes_the_clip_just_before_in_song_mode() {
        let clips =
            |app: &App| -> Vec<(u16, u32, u32)> { crate::playlist::clips(&app.state).iter().map(|c| (c.track, c.position, c.length)).collect() };
        let take = |other: bool, at: f64, assigned: bool| {
            let mut app = app();
            if assigned {
                let arr = crate::playlist::arr_mut(&mut app.state).number;
                app.state.project.instrument_lanes = vec![(app.state.project.channels[0].index, arr, 0, 1)];
            }
            crate::playlist::arr_mut(&mut app.state).clips.clear();
            crate::playlist::place(&mut app.state, 0, 0);
            let bar = app.state.project.bar_ticks();
            if other {
                let c = os_model::Clip::new(bar + bar / 2, bar, 0, ClipSource::Pattern(2));
                crate::playlist::arr_mut(&mut app.state).clips.push(c);
            }
            app.toggle_record();
            key(&mut app, KeyCode::KeyW, true, at, true);
            key(&mut app, KeyCode::KeyW, false, at + 24.0, true);
            stop(&mut app);
            (app, bar)
        };
        let (app, bar) = take(false, 400.0, false);
        assert_eq!(clips(&app), [(0, 0, 2 * bar)]);
        assert_eq!(notes(&app), [(408, 24, 0)]);
        let (app, bar) = take(false, f64::from(2 * bar + 16), false);
        assert_eq!(clips(&app), [(0, 0, 3 * bar)]);
        let (app, bar) = take(true, 400.0, false);
        assert_eq!(clips(&app), [(0, 0, bar), (0, bar + bar / 2, bar), (1, bar, bar)]);
        let (app, bar) = take(true, 400.0, true);
        assert_eq!(clips(&app), [(0, 0, bar), (0, bar + bar / 2, bar), (1, bar, bar)],
            "an assigned instrument lane must also avoid an occupied row");
    }

    /// SONG mode: a note held past the take's clip makes it longer while playback runs, so the written note ends inside
    /// it; the piano roll's held note grows to the playhead (spec §2, issue 192).
    #[test]
    fn a_held_note_grows_the_clip_and_shows() {
        let mut app = app();
        crate::playlist::arr_mut(&mut app.state).clips.clear();
        crate::playlist::place(&mut app.state, 0, 0);
        let bar = app.state.project.bar_ticks();
        app.toggle_record();
        key(&mut app, KeyCode::KeyW, true, 50.0, true);
        assert!(app.state.rec.holding());
        assert_eq!(held_notes(&app.state, 50.0).iter().map(|n| (n.position, n.length)).collect::<Vec<_>>(), [(48, 2)]);
        let held = |at: f64| held_notes(&app.state, at).iter().map(|n| (n.position, n.length)).collect::<Vec<_>>();
        assert_eq!(held(500.0), [(48, 452)]);
        app.transport.pretend_at(f64::from(2 * bar + 100), true);
        app.record_tick();
        assert_eq!(crate::playlist::clips(&app.state)[0].length, 3 * bar);
        key(&mut app, KeyCode::KeyW, false, f64::from(2 * bar + 200), true);
        assert!(!app.state.rec.holding() && held_notes(&app.state, 1000.0).is_empty());
        stop(&mut app);
        let n = notes(&app);
        assert_eq!(n.len(), 1);
        assert!(n[0].0 + n[0].1 <= 3 * bar, "{n:?}");
        assert_eq!(crate::playlist::clips(&app.state).len(), 1);
    }

    /// R arms like a click when the typing keyboard is off; with it on, R is a note.
    #[test]
    fn r_arms_when_the_typing_keyboard_is_off() {
        use winit::keyboard::Key;
        let mut app = app();
        app.state.toggles.retain(|t| *t != "typing");
        app.key(&Key::Character("r".into()), false, false);
        assert!(app.state.rec.armed);
        app.key(&Key::Character("r".into()), false, false);
        assert!(!app.state.rec.armed);
    }

    /// The metronome menu's Recording precount: Off, 1 bar, 2 bars set the precount switch and length (spec §3).
    #[test]
    fn metronome_menu_sets_the_precount() {
        let mut app = app();
        app.metronome_menu(10.0, 10.0);
        let Some(Popup { items, .. }) = app.state.playlist.popup.clone() else { panic!("no menu") };
        let labels: Vec<&str> = items.iter().map(|i| i.label.as_ref()).collect();
        assert_eq!(labels[labels.len() - 4..], ["Count-in", "Off", "1 bar", "2 bars"]);
        crate::playlist::run(&mut app, Cmd::Rec(RecCmd::Precount(2)));
        assert!(Opt::Precount.on() && precount_bars() == 2);
        crate::playlist::run(&mut app, Cmd::Rec(RecCmd::Precount(0)));
        assert!(!Opt::Precount.on());
    }

    /// A piano roll time selection in PAT mode loops playback (the engines' loop range); armed with Loop record off,
    /// playback stops at its end, held notes end there, and Stop goes back to its start (spec §5).
    #[test]
    fn time_selection_loops_and_punches() {
        let mut app = app();
        if !app.state.shown(crate::app::Win::PianoRoll) {
            app.state.z.push(crate::app::Win::PianoRoll);
        }
        app.state.piano.range = Some((96, 192));
        assert_eq!(app.selection_loop(), Some((96, 192)));
        app.toggle_record();
        key(&mut app, KeyCode::KeyZ, true, 120.0, false);
        app.transport.pretend_at(170.0, false);
        app.record_tick();
        assert_eq!(app.state.piano.range, Some((96, 192)), "recording keeps the selection");
        app.transport.pretend_at(200.0, false);
        app.record_tick();
        assert!(!app.transport.playing(), "punched out");
        assert_eq!(notes(&app), [(120, 72, 0)], "the held note ends at the selection's end");
        assert_eq!(app.state.piano.marker, 96);
        app.state.piano.range = None;
        assert_eq!(app.selection_loop(), None);
    }

    /// SONG mode, a Stop recording marker (audio/transport.md "Time markers in SONG mode"): the take ends on it, a note
    /// held over it ends there, later notes are not recorded; a Start recording marker before playback reaches it
    /// changes nothing, and one passed after the Stop records again. Stopping clears it.
    #[test]
    fn stop_recording_marker_punches_out() {
        let mut app = app();
        crate::playlist::arr_mut(&mut app.state).clips.clear();
        crate::playlist::arr_mut(&mut app.state).markers = vec![
            TimeMarker { kind: TimeMarker::PUNCH_IN, ..TimeMarker::new(768, "In") },
            TimeMarker { kind: TimeMarker::PUNCH_OUT, ..TimeMarker::new(1536, "Out") },
            TimeMarker { kind: TimeMarker::PUNCH_IN, ..TimeMarker::new(2304, "In") },
        ];
        app.toggle_record();
        // From the song's start: recorded before the Start recording marker too, as FL did.
        key(&mut app, KeyCode::KeyZ, true, 24.0, true);
        key(&mut app, KeyCode::KeyZ, false, 72.0, true);
        // Held over the Stop recording marker: it ends there.
        key(&mut app, KeyCode::KeyX, true, 1488.0, true);
        app.transport.pretend_at(1560.0, true);
        app.record_tick();
        assert!(!app.state.rec.recording(), "the take ended on the marker");
        key(&mut app, KeyCode::KeyX, false, 1600.0, true);
        // Past it: not recorded.
        key(&mut app, KeyCode::KeyC, true, 1700.0, true);
        key(&mut app, KeyCode::KeyC, false, 1750.0, true);
        assert_eq!(notes(&app).iter().map(|n| (n.0, n.1)).collect::<Vec<_>>(), [(24, 48), (1488, 48)]);
        // Past the next Start recording marker: recorded again.
        key(&mut app, KeyCode::KeyV, true, 2400.0, true);
        key(&mut app, KeyCode::KeyV, false, 2448.0, true);
        assert_eq!(notes(&app).len(), 3);
        stop(&mut app);
        assert!(!app.state.rec.punched_out);
    }

    /// Dump score log: notes played (playing or not) go into the pattern at their real time offsets from the first,
    /// unquantized; a full pattern asks Merge / Replace; one undo step (spec §6).
    #[test]
    fn dumps_the_score_log() {
        use std::time::{Duration, Instant};
        let mut app = app();
        let now = Instant::now();
        let t0 = now.checked_sub(Duration::from_secs(10)).expect("a clock");
        let src = |c| os_session::step_edit::Src::Typing(c as u64);
        let log = &mut app.state.rec.log;
        log.down(src(KeyCode::KeyZ), 60, 100, 0, t0);
        log.up(src(KeyCode::KeyZ), t0 + Duration::from_millis(300));
        log.down(src(KeyCode::KeyX), 62, 90, 0, t0 + Duration::from_millis(700));
        log.up(src(KeyCode::KeyX), t0 + Duration::from_millis(1000));
        let tps = crate::score_log_ui::ticks_per_second(&app.state);
        let msg = crate::playlist::run(&mut app, Cmd::Rec(RecCmd::Dump(2)));
        assert_eq!(msg.as_deref(), Some("Captured 2 notes into the pattern"));
        let t = |s: f64| (s * tps).round() as u32;
        assert_eq!(notes(&app), [(0, t(0.3), 0), (t(0.7), t(0.3), 0)]);
        assert_eq!(app.state.history.entries(&app.state.session.settings).last().map(|e| e.1), Some(crate::score_log::DUMPED));
        // A full pattern: asks first.
        crate::playlist::run(&mut app, Cmd::Rec(RecCmd::Dump(2)));
        let Some(Popup { items, .. }) = app.state.playlist.popup.clone() else { panic!("no question") };
        let labels: Vec<&str> = items.iter().map(|i| i.label.as_ref()).collect();
        assert_eq!(labels, ["The pattern isn't empty:", "Merge", "Replace", "Cancel"]);
        crate::playlist::run(&mut app, Cmd::Rec(RecCmd::DumpAs(2, false)));
        assert_eq!(notes(&app).len(), 4);
        crate::playlist::run(&mut app, Cmd::Rec(RecCmd::DumpAs(2, true)));
        assert_eq!(notes(&app).len(), 2);
        crate::playlist::run(&mut app, Cmd::Rec(RecCmd::ClearLog));
        let msg = crate::playlist::run(&mut app, Cmd::Rec(RecCmd::Dump(2)));
        assert_eq!(msg.as_deref(), Some("The score log has no notes from the last 2 minutes"));
    }

    /// Pattern 1's control points as (position, channel, param, value).
    fn controls(app: &App) -> Vec<(u32, u16, u16, i32)> {
        app.state.project.pattern(1).map_or(vec![], |p| p.controls.iter().map(|c| (c.position, c.channel(), c.param(), c.value)).collect())
    }

    /// Host drag and wheel paths record clips without erasing legacy pattern events.
    #[test]
    fn records_channel_knobs() {
        use os_model::ControlPoint;
        let mut c=Canvas::new(1920,1080,1.).unwrap();let mut app=app();
        let ch=app.state.project.channels[1].index;
        crate::piano::set_control(&mut app.state,ch,ControlPoint::VOLUME,70,1000);
        let original=controls(&app);
        app.paint(&mut c,None);let k=hit_rect(&app,&Action::Knob(KnobId::ChanVol(1)));
        app.toggle_record();app.transport.pretend_at(48.,true);app.record_tick();
        app.mouse_move(k.cx(),k.cy());app.mouse_down();app.mouse_move(k.cx(),k.cy()+10.);
        app.transport.pretend_at(96.,true);app.mouse_move(k.cx(),k.cy()+20.);app.mouse_up();
        assert!(app.state.rec.smart.active.is_empty(),"mouse release ends Touch");
        app.state.set_knob(KnobId::ChanPan(1),0.25);app.record_knob(KnobId::ChanPan(1));
        app.transport.pretend_at(144.,true);app.record_tick();stop(&mut app);
        assert_eq!(app.state.project.automations.len(),2);
        assert_eq!(controls(&app),original);
        assert_eq!(crate::history::undo(&mut app.state).as_deref(),Some("Record automation"));
        assert!(app.state.project.automations.is_empty());assert_eq!(controls(&app),original);
        Opt::Automation.toggle();app.transport.pretend_at(10.,true);app.record_tick();
        app.state.set_knob(KnobId::ChanVol(1),0.1);app.record_knob(KnobId::ChanVol(1));
        assert!(!app.smart_pending());
    }

    /// A mixer track's fader and pan, the tempo and a plugin's parameter record into the current pattern as control
    /// points on their targets, each in its setting's own unit (the plugin's parameter: its plain value in a whole
    /// range), in the take's one undo step; a dialog's knob records nothing (spec §2 Taking automation).
    /// What is timed in beats follows the tempo playing, not the tempo the project was last opened or saved with.
    #[test]
    fn timing_follows_the_tempo_playing() {
        let mut app = app();
        app.state.project.tempo = Some(140.0);
        app.state.tempo = 70.0;
        let p = &app.state.project;
        let at_70 = f64::from(p.ppq) * p.tick_tempo(70.0) / 60.0;
        assert!((crate::score_log_ui::ticks_per_second(&app.state) - at_70).abs() < 1e-9);
    }

    #[test]
    fn records_mixer_controls_the_tempo_and_plugin_parameters() {
        use os_model::target;
        let mut app = app();
        if crate::mixer::track(&app.state, 1).is_none() {
            app.state.project.mixer = (0..3).map(os_model::MixerTrack::new).collect();
        }
        app.toggle_record();
        // Exercise the legacy pattern-control writer explicitly. The ML Studio toolbar
        // normally selects smart recording, whose automation-clip undo is covered separately.
        // rec_smart is a global flag (default true in AQUILA); save it and restore it at the
        // end so forcing the legacy path here does not leak into other tests.
        struct SmartGuard(bool);
        impl Drop for SmartGuard { fn drop(&mut self) { crate::mixer_recording::flag(Opt::Smart, self.0); } }
        let _smart = SmartGuard(Opt::Smart.on());
        crate::mixer_recording::flag(Opt::Smart, false);
        app.transport.pretend_at(24.0, false);
        app.record_tick();
        let m = crate::mixer::track_mut(&mut app.state, 1).unwrap();
        (m.volume, m.pan) = (Some(0.5), Some(-0.25));
        app.record_control(&Action::Fader(1));
        app.record_control(&Action::Knob(KnobId::MixPan(1)));
        app.transport.pretend_at(48.0, false);
        app.state.tempo = 150.0;
        app.record_control(&Action::Tempo);
        app.record_param(target::slot_param(1, 2, 0), (-64.0, 64.0), 0.75);
        app.record_param(target::slot_param(1, 2, 1), (0.0, 1.0), 0.25);
        app.record_knob(KnobId::Swing);
        let points = |app: &App| {
            let p = app.state.project.pattern(app.state.pattern).map(|p| p.controls.clone()).unwrap_or_default();
            p.into_iter().map(|c| (c.position, c.kind, c.value)).collect::<Vec<_>>()
        };
        assert_eq!(
            points(&app),
            [
                (24, target::mixer(1, target::MIXER_VOLUME), 8000),
                (24, target::mixer(1, target::MIXER_PAN), -1600),
                (48, target::TEMPO, 150_000),
                (48, target::slot_param(1, 2, 0), 32),
                (48, target::slot_param(1, 2, 1), 16384),
            ]
        );
        stop(&mut app);
        crate::history::undo(&mut app.state);
        assert_eq!(points(&app), []);
    }

    /// "Disarm on stop" disarms at the stop; step edit never takes a recorded note.
    #[test]
    fn disarm_on_stop_and_step_edit() {
        let mut app = app();
        Opt::DisarmOnStop.toggle();
        crate::step_edit::toggle();
        app.toggle_record();
        key(&mut app, KeyCode::KeyZ, true, 0.0, false);
        key(&mut app, KeyCode::KeyZ, false, 24.0, false);
        stop(&mut app);
        assert!(!app.state.rec.armed);
        assert_eq!(notes(&app), [(0, 24, 0)], "only the recorded note: step edit wrote nothing while playing");
    }

    /// The option buttons switch their settings and say so in their hints; Start on input and Recording precount have
    /// right-click menus; Ctrl+I / Ctrl+P / Ctrl+B and the OPTIONS entries switch the same settings (spec §3).
    #[test]
    fn option_buttons_menus_and_keys() {
        use winit::keyboard::{Key, SmolStr};
        let Ok(mut c) = Canvas::new(1920, 1080, 1.0) else { return };
        let mut app = app();
        app.state.z=vec![crate::app::Win::Playlist];
        app.paint(&mut c, None);
        for o in [Opt::Wait, Opt::Precount] {
            let hint = app.hits.iter().rev().find(|h| h.action == Action::RecOpt(o)).map(|h| h.hint.to_string());
            assert_eq!(hint.as_deref(), Some(option_hint(o)));
        }
        // Blend is now in Options rather than a dedicated toolbar button.
        app.act(Action::RecOpt(Opt::Blend));
        assert!(Opt::Blend.on());
        let p = hit_rect(&app, &Action::RecOpt(Opt::Precount));
        app.mouse_move(p.cx(), p.cy());
        app.mouse_down_right();
        app.mouse_up();
        let Some(Popup { items, .. }) = app.state.playlist.popup.take() else { panic!("no menu") };
        let labels: Vec<&str> = items.iter().map(|i| i.label.as_ref()).collect();
        assert!(labels.contains(&"Precount duration")&&labels.contains(&"1 bar")&&labels.contains(&"2 bars")&&labels.contains(&"Pre-roll (play before recording)"));
        crate::playlist::run(&mut app, Cmd::RecPrecountBars(2));
        assert_eq!(precount_bars(), 2);
        let w = hit_rect(&app, &Action::RecOpt(Opt::Wait));
        app.mouse_move(w.cx(), w.cy());
        app.mouse_down_right();
        app.mouse_up();
        let Some(Popup { items, .. }) = app.state.playlist.popup.take() else { panic!("no menu") };
        let labels: Vec<&str> = items.iter().map(|i| i.label.as_ref()).collect();
        assert_eq!(labels, ["Respect recording filter", "Only when recording"]);
        let ctrl = |app: &mut App, ch: &str| app.key(&Key::Character(SmolStr::new(ch)), true, false);
        // A focused playlist keeps Ctrl+P (Performance mode) and Ctrl+B (duplicate); elsewhere they switch the options.
        assert!(app.pl_focus());
        ctrl(&mut app, "i");
        ctrl(&mut app, "p");
        ctrl(&mut app, "b");
        assert_eq!((Opt::Wait.on(), Opt::Precount.on(), Opt::Blend.on()), (true, false, true));
        app.state.z.retain(|&w| w != crate::app::Win::Playlist && w != crate::app::Win::PianoRoll);
        ctrl(&mut app, "p");
        ctrl(&mut app, "b");
        assert_eq!((Opt::Wait.on(), Opt::Precount.on(), Opt::Blend.on()), (true, true, false));
    }

    /// Start on input: Play waits; the first note starts playback from the start and is recorded there; Play again
    /// cancels a wait; with Respect recording filter and Notes off, a note does not start it (spec §3).
    #[test]
    fn start_on_input() {
        let mut app = app();
        Opt::Wait.toggle();
        app.toggle_record();
        app.act(Action::Play);
        assert!(app.state.rec.waiting && !app.transport.playing());
        app.act(Action::Play);
        assert!(!app.state.rec.waiting, "Play again cancels");
        app.act(Action::Play);
        Opt::Notes.toggle();
        assert!(app.typing_key(KeyCode::KeyZ, true, false, false));
        assert!(app.typing_key(KeyCode::KeyZ, false, false, false));
        assert!(app.state.rec.waiting, "Notes are off in the filter");
        Opt::Notes.toggle();
        assert!(app.typing_key(KeyCode::KeyZ, true, false, false));
        assert!(!app.state.rec.waiting && app.transport.playing() && app.transport.tick() == 0.0);
        assert!(app.state.rec.recording(), "the note that started playback is recorded");
        key(&mut app, KeyCode::KeyZ, false, 48.0, false);
        stop(&mut app);
        assert_eq!(notes(&app), [(0, 48, 0)]);
        // Only when recording: disarmed, Play plays at once.
        Opt::WaitArmed.toggle();
        app.toggle_record();
        app.act(Action::Play);
        assert!(!app.state.rec.waiting && app.transport.playing());
        app.act(Action::Stop);
    }

    /// Recording precount, armed: Play counts in (the clock's beats left) and nothing is recorded until it is over;
    /// disarmed, Play plays at once (spec §3).
    #[test]
    fn precount_counts_in_when_armed() {
        let mut app = app();
        Opt::Precount.toggle();
        app.act(Action::Play);
        assert!(app.state.rec.count.is_none(), "disarmed: no count-in");
        app.act(Action::Stop);
        app.toggle_record();
        app.act(Action::Play);
        let beats = u32::from(app.state.project.bar().0);
        assert_eq!(app.state.rec.count.as_ref().map(CountIn::left), Some(beats));
        assert!(app.typing_key(KeyCode::KeyZ, true, false, false));
        assert!(app.typing_key(KeyCode::KeyZ, false, false, false));
        assert!(!app.state.rec.recording(), "not during the count-in");
        app.act(Action::Stop);
        assert!(app.state.rec.count.is_none(), "Stop ends it");
    }

    static STUDIO_PLAY_COUNT_IN_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// Runs a Studio plain-Play test with the preference explicitly chosen; settings are shared by the test
    /// process, so the tests of this preference take turns and put the previous value back.
    fn with_plain_play_count_in<T>(chosen: bool, f: impl FnOnce() -> T) -> T {
        let _lock = STUDIO_PLAY_COUNT_IN_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let key = crate::prefs::REC_PLAIN_PLAY_COUNT_IN.key;
        let saved = crate::settings_file::get(key);
        crate::prefs::set_check(&crate::prefs::REC_PLAIN_PLAY_COUNT_IN, chosen);
        let out = f();
        match saved {
            Some(value) => crate::settings_file::write(key, &value),
            None => crate::settings_file::write(key, ""),
        }
        out
    }

    /// Studio Song mode counts in on plain Play when "Count in on plain Play" is chosen (even disarmed and with
    /// metronome off), showing the beats left in the LCD.
    #[test]
    fn studio_song_mode_counts_in_on_plain_play_without_arming_or_metronome() {
        with_plain_play_count_in(true, || {
            let mut app = app();
            app.set_design(os_theme::design::Design::Lemon, false);
            let mut c = Canvas::new(1710, 1011, 1.0).unwrap();
            app.paint(&mut c, None);
            assert!(app.state.studio);
            app.state.song_mode = true;
            crate::playlist::arr_mut(&mut app.state).clips.push(os_model::Clip::new(0, 384, 0, os_model::ClipSource::Pattern(1)));
            if crate::metronome::on() { crate::metronome::toggle(); }
            if !Opt::Precount.on() { Opt::Precount.toggle(); }
            crate::record_lead::set_mode(false, true);
            app.act(Action::Play);
            let beats = precount_bars() * u32::from(app.state.project.bar().0);
            assert_eq!(app.state.rec.count.as_ref().map(CountIn::left), Some(beats));
            assert!(!app.state.rec.armed && !crate::metronome::on());
            app.paint(&mut c, None);
            app.act(Action::Stop);
            assert!(app.state.rec.count.is_none());
        });
    }

    /// Logic Pro starts plain Play immediately; a count-in belongs to recording unless the user asks for it on plain
    /// Play too (Studio Song workflow). Armed Record still counts in as before.
    #[test]
    fn studio_plain_play_starts_at_once_unless_count_in_on_plain_play_is_chosen() {
        with_plain_play_count_in(false, || {
            let mut app = app();
            app.set_design(os_theme::design::Design::Lemon, false);
            let mut c = Canvas::new(1710, 1011, 1.0).unwrap();
            app.paint(&mut c, None);
            assert!(app.state.studio);
            app.state.song_mode = true;
            crate::playlist::arr_mut(&mut app.state).clips.push(os_model::Clip::new(0, 384, 0, os_model::ClipSource::Pattern(1)));
            let metronome_was = crate::metronome::on();
            if metronome_was { crate::metronome::toggle(); }
            let precount_was = Opt::Precount.on();
            let roll_was = crate::record_lead::mode();
            crate::record_lead::set_mode(false, true);
            assert!(Opt::Precount.on());
            assert!(!app.state.rec.armed);
            app.act(Action::Play);
            assert!(app.transport.playing(), "plain Play starts: {:?}", app.state.message);
            assert!(app.state.rec.count.is_none(), "no count-in on plain Play when the preference is off");
            app.act(Action::Stop);
            assert!(app.state.rec.count.is_none());
            // Recording keeps its count-in while Count-in is on.
            app.state.rec.armed = true;
            app.act(Action::Play);
            let beats = precount_bars() * u32::from(app.state.project.bar().0);
            assert_eq!(app.state.rec.count.as_ref().map(CountIn::left), Some(beats), "Record armed still counts in");
            app.act(Action::Stop);
            app.state.rec.armed = false;
            crate::record_lead::set_mode(roll_was, precount_was);
            if crate::metronome::on() != metronome_was { crate::metronome::toggle(); }
            app.set_design(os_theme::design::Design::Citrus, false);
        });
    }

    #[test]
    fn a_delayed_audio_start_cannot_open_a_take_during_the_clicks() {
        let mut app = app();
        app.transport.shutdown();
        app.state.song_mode = false;
        app.state.piano.marker = 48;
        crate::record_lead::set_mode(false, true);
        app.toggle_record();
        app.act(Action::Play);
        let count = app.state.rec.count.as_ref().unwrap();
        let beats = count.beats;
        app.transport.pretend_count_in_frames(48., (count.beat * 48_000.).ceil() as u64);
        app.record_tick();
        assert_eq!(app.state.rec.count.as_ref().unwrap().left(), beats - 1);
        app.transport.pretend_count_in_frames(48., 48_000 * 60);
        app.record_down_with(Src::Midi(60), 60, 90, Extra::default());
        app.record_up_with(Src::Midi(60), None);
        assert!(app.state.rec.count.is_some());
        assert!(crate::piano::notes(&app.state).is_empty());
        app.record_down_with(Src::Midi(64), 64, 90, Extra::default());
        app.transport.pretend_at(72., false);
        app.record_up_with(Src::Midi(64), None);
        app.act(Action::Stop);
        let notes = crate::piano::notes(&app.state);
        assert_eq!(notes.len(), 1);
        assert_eq!((notes[0].key, notes[0].position), (64, 48));
    }

    #[test]
    fn held_midi_note_crosses_the_count_in_and_joins_the_normal_take() {
        let mut app = app();
        app.state.song_mode = false;
        crate::settings_file::set_flag(Opt::Precount.check().key, true);
        crate::settings_file::set_flag(Opt::QuantizeStart.check().key, true);
        crate::settings_file::set_flag(Opt::QuantizeEnd.check().key, false);
        app.state.piano.marker = 5;
        app.toggle_record();

        for capture in [true, false] {
            // Stop can leave the marker at the previous take's end. Model a
            // fresh take from that actual marker instead of seeking mid-count.
            let origin = f64::from(app.state.piano.marker);
            app.act(Action::Play);
            assert_eq!(app.state.rec.count.as_ref().unwrap().start, origin);
            app.transport.pretend_at(origin, false);
            let down = |a: &mut App, key| a.record_down_with(Src::Midi(key), u16::from(key), 90, Extra::default());
            down(&mut app, 60);
            app.record_up_with(Src::Midi(60), None);
            down(&mut app, 64);
            assert!(!app.state.rec.recording(), "no take opens during the count-in");
            assert_eq!(app.state.rec.count.as_ref().unwrap().held.len(), 1);
            // Exercise both the default and turning the profile option off during the lead-in.
            if !capture {
                app.toggle_record_option(Opt::CaptureHeld);
            }
            app.transport.pretend_at(origin + 31., false);
            // The release can arrive before the next UI poll.
            app.record_up_with(Src::Midi(64), Some(45));
            app.act(Action::Stop);
            app.record_tick();
            let notes = crate::piano::notes(&app.state);
            if capture {
                assert_eq!(notes.len(), 1);
                let note = notes[0];
                assert_eq!((note.key, note.position, note.length, note.velocity, note.release), (64, 5, 31, 90, 45));
                crate::history::undo(&mut app.state).unwrap();
                assert!(crate::piano::notes(&app.state).is_empty());
                crate::history::redo(&mut app.state).unwrap();
                let reopened = os_flp::project::load(&os_flp::project::create(&app.state.project).unwrap()).unwrap();
                assert_eq!(reopened.pattern(1).unwrap().notes, [note]);
                crate::history::undo(&mut app.state).unwrap();
            } else {
                assert!(notes.is_empty());
            }
        }
        app.toggle_record_option(Opt::CaptureHeld);
        app.state.piano.marker = 0;
        app.act(Action::Play);
        app.transport.pretend_at(0.0, false);
        app.record_down_with(Src::Midi(67), 67, 90, Extra::default());
        app.act(Action::Stop);
        app.record_up_with(Src::Midi(67), None);
        assert!(crate::piano::notes(&app.state).is_empty());
    }

    /// Loop record: the flag the engines read is set while armed with Loop record off; each pass of a loop is a take
    /// of its own, which replaces what the pass before recorded there, and a note held over the loop ends at the
    /// pattern's end (spec §4).
    #[test]
    fn loop_record_passes() {
        use std::sync::atomic::Ordering;
        let mut app = app();
        app.record_tick();
        assert!(!run_on_flag().load(Ordering::Relaxed), "disarmed");
        app.toggle_record();
        app.record_tick();
        assert!(run_on_flag().load(Ordering::Relaxed), "armed, Loop record off: runs on");
        app.toggle_record_option(Opt::Loop);
        app.record_tick();
        assert!(!run_on_flag().load(Ordering::Relaxed), "Loop record on: loops");
        let len = f64::from(app.state.project.pattern_length(1).max(1));
        let steps = app.state.history.len();
        key(&mut app, KeyCode::KeyZ, true, 48.0, false);
        key(&mut app, KeyCode::KeyZ, false, 96.0, false);
        key(&mut app, KeyCode::KeyX, true, len - 24.0, false);
        // The loop: a new pass, a new take.
        key(&mut app, KeyCode::KeyC, true, 48.0, false);
        key(&mut app, KeyCode::KeyC, false, 72.0, false);
        stop(&mut app);
        let l = len as u32;
        assert_eq!(notes(&app), [(48, 24, 0), (l - 24, 24, 0)], "the second pass replaced the first's note at 48");
        assert_eq!(app.state.history.len(), steps + 2, "one undo step per pass");
        crate::history::undo(&mut app.state);
        assert_eq!(notes(&app), [(48, 48, 0), (l - 24, 24, 0)]);
    }

    /// TOOLS ▸ Cancel recording: the takes of the playback that is recording are undone and playback stops; a take
    /// of an earlier playback stays; not recording, nothing happens.
    #[test]
    fn cancel_recording_undoes_this_playbacks_takes() {
        let mut app = app();
        app.toggle_record();
        // An earlier playback's take stays.
        key(&mut app, KeyCode::KeyZ, true, 30.0, false);
        key(&mut app, KeyCode::KeyZ, false, 100.0, false);
        stop(&mut app);
        assert_eq!(notes(&app), [(24, 72, 0)]);
        assert_eq!(app.cancel_recording(), "Nothing is being recorded");
        assert_eq!(notes(&app), [(24, 72, 0)]);
        // This playback: two takes (the pattern loops back between them), and a note still held.
        app.state.global_snap.now = Snap::Line;
        key(&mut app, KeyCode::KeyX, true, 190.0, false);
        key(&mut app, KeyCode::KeyX, false, 210.0, false);
        key(&mut app, KeyCode::KeyC, true, 20.0, false);
        key(&mut app, KeyCode::KeyC, false, 40.0, false);
        key(&mut app, KeyCode::KeyV, true, 300.0, false);
        assert!(notes(&app).len() > 1, "{:?}", notes(&app));
        assert_eq!(app.cancel_recording(), "Recording canceled: 2 takes undone");
        app.record_tick();
        assert_eq!(notes(&app), [(24, 72, 0)]);
        assert!(!app.transport.playing() && !app.state.rec.recording() && app.state.rec.armed);
        assert_eq!(app.state.history.newest_done(), Some(RECORDED), "the earlier take is still in the history");
    }

    #[test]
    fn cancel_recording_undoes_the_take_when_history_is_full() {
        let mut app = app();
        let limit = usize::from(crate::prefs::number(&crate::prefs::MAX_UNDO_LEVELS));
        let tempo = app.state.tempo;
        for _ in 0..limit {
            crate::history::record(&mut app.state, "Dummy", crate::history::Snap::Tempo(tempo));
        }
        assert_eq!(app.state.history.done(), limit);
        app.toggle_record();
        key(&mut app, KeyCode::KeyZ, true, 30.0, false);
        key(&mut app, KeyCode::KeyZ, false, 100.0, false);
        assert_eq!(notes(&app), [(24, 72, 0)]);
        assert_eq!(app.cancel_recording(), "Recording canceled: 1 take undone");
        assert!(notes(&app).is_empty());
    }

    /// Blend recorded notes: a second take keeps the notes it overlaps (spec §3).
    #[test]
    fn blend_keeps_earlier_notes() {
        let mut app = app();
        app.toggle_record();
        key(&mut app, KeyCode::KeyZ, true, 0.0, false);
        key(&mut app, KeyCode::KeyZ, false, 96.0, false);
        stop(&mut app);
        Opt::Blend.toggle();
        key(&mut app, KeyCode::KeyX, true, 0.0, false);
        key(&mut app, KeyCode::KeyX, false, 48.0, false);
        stop(&mut app);
        assert_eq!(notes(&app), [(0, 48, 0), (0, 96, 0)]);
    }

    #[test]
    fn recording_starts_playback_preference_starts_one_pass_from_stopped() {
        let mut app = app();
        crate::prefs::set_check(&crate::prefs::REC_STARTS_PLAYBACK, true);
        assert!(!app.transport.playing());
        app.toggle_record();
        assert!(app.state.rec.armed);
        assert!(app.transport.playing(), "Recording starts playback must start the take from stopped after arming");
        app.transport.stop();
        app.state.rec.armed = false;
        crate::prefs::set_check(&crate::prefs::REC_STARTS_PLAYBACK, false);
        app.toggle_record();
        assert!(app.state.rec.armed && !app.transport.playing(), "off keeps arm-then-Play");
        app.state.rec.armed = false;
    }
}

impl App{pub(crate) fn record_mpe_point(&mut self,src:Src,lane:u8,value:f32){let now=self.event_tick();let Some(h)=self.state.rec.held.iter().find(|h|h.src==src)else{return;};let Some(id)=h.extra.expression else{return;};let at=(now-h.start).max(0.)as f32;if let Some(e)=id.checked_sub(1).and_then(|i|self.state.project.mpe.expressions.get_mut(i as usize)){let points=&mut e.lanes[usize::from(lane.min(2))];if points.len()<100_000&&points.last().is_none_or(|p|p.value!=value){points.push(os_model::mpe::Point{at,value,smooth:false});}}}}
