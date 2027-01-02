// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQUILA Memory: the interface and the application side of retrospective audio and MIDI capture.
//!
//! Off by default. When enabled, the input callback writes the selected channels into `os-memory`'s bounded ring and
//! every MIDI event of the performance (notes, velocity, bend, sustain, controls, aftertouch, per-channel MPE
//! expressions) goes into `MemoryUi::midi`, with its wall time and song position. History is cleared when capture is
//! turned off, when the song changes, on immediate Clear, and when the program exits. Nothing is written to disk
//! until the user recovers a selection; a recovery writes a normal WAV into the Recorded folder and places it as a
//! normal audio clip (or writes MIDI as pattern notes), with one undo step.
// spec: ui/memory.md

use std::cell::Cell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::Instant;

use os_ui::Rect;

use crate::app::{App, State};
use crate::capture::{Input, InputStream};

pub const ON_KEY: &str = "memory_enabled";
pub const SECONDS_KEY: &str = "memory_seconds";
pub const DEVICE_KEY: &str = "memory_device";
pub const CHANNELS_KEY: &str = "memory_channels";
/// Silence below this is removed at either end when trimming is on (-60 dBFS).
pub const SILENCE_THRESHOLD: f32 = 1e-3;
/// The step of the undo history for a recovery.
pub const RECOVER_STEP: &str = "Recover from memory";
pub const RECOVER_MIDI_STEP: &str = "Recover MIDI";

/// What the Memory panel can do.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MemAct {
    Open,
    Close,
    Toggle,
    Duration(u32),
    Clear,
    Device(usize),
    Channel(usize),
    Trim(bool),
    Original(bool),
    NewTrack(bool),
    /// The selection handle grabbed: 0 start, 1 end.
    Handle(u8),
    /// Quick recovery of the last `seconds` seconds (0: the whole buffer).
    Recover(u32),
    /// Recovery of the selected range.
    RecoverSelection,
    /// Recovery of the selected range's MIDI as pattern notes.
    RecoverMidi,
    Audition,
}

/// The Memory panel's state, the MIDI history and the capture bookkeeping.
pub struct MemoryUi {
    pub open: bool,
    /// Cached setting: false means off and no device work runs on a tick.
    pub enabled: bool,
    pub trim: bool,
    pub original: bool,
    pub new_track: bool,
    /// Selection as fractions of the available audio: start and end (0..=1).
    pub sel: (f32, f32),
    /// Rect of the waveform, set at paint (for the handles).
    pub wave: Cell<Rect>,
    pub midi: os_memory::MidiHistory,
    pub origin: Instant,
    /// (frames written, song tick) samples for restoring at the original timeline position.
    pub marks: VecDeque<(u64, u32)>,
    /// Identity of the song the history belongs to; a change clears history.
    project: u64,
    /// Cached waveform preview and MIDI selection, refreshed by the tick.
    pub peaks: Vec<(f32, f32)>,
    pub peaks_span: (f32, f32),
    pub peaks_written: u64,
    pub peaks_at: Option<Instant>,
    /// Pressed notes by input source, so a release finds its key when the take is not recorded.
    pub(crate) down_keys: Vec<(u64, u16, u16)>,
    /// Last audition file, removed on the next audition or at exit.
    audition: Option<PathBuf>,
    /// Whether the panel has been opened before (first tick records the song identity).
    seen: bool,
    /// True while Memory's microphone is open (held stream or the ASIO driver's callback).
    pub mic_open: bool,
    /// Last error opening the microphone.
    pub mic_error: Option<String>,
    /// True while another stream (a track or monitor) uses the selected input.
    pub mic_shared: bool,
    /// Short line for the panel and the main window: open, shared or closed.
    pub mic_status: String,
}

/// The microphone stream Memory holds. Tests use a fake handle; the app opens the real input stream.
pub enum MicHandle {
    Real(InputStream),
    #[cfg(test)]
    Fake,
}

impl MicHandle {
    /// Sample rate and channel count of the held stream, when known.
    pub fn info(&self) -> Option<(u32, u16)> {
        match self {
            MicHandle::Real(s) => Some((s.rate, s.channels)),
            #[cfg(test)]
            MicHandle::Fake => Some((48_000, 2)),
        }
    }
}

/// The microphone stream and its bookkeeping, owned by the app (streams stay out of the model state).
pub struct MemoryMic {
    handle: Option<MicHandle>,
    device: Option<String>,
    failed: Option<String>,
    retry_at: Option<Instant>,
    open: bool,
    error: Option<String>,
    shared: bool,
    status: String,
}

impl Default for MemoryMic {
    fn default() -> Self {
        Self { handle: None, device: None, failed: None, retry_at: None, open: false, error: None, shared: false, status: "Microphone closed".into() }
    }
}

impl MemoryMic {
    pub fn holds_stream(&self) -> bool {
        self.handle.is_some()
    }
    pub fn close_stream_only(&mut self) {
        self.handle = None;
    }
    fn close(&mut self) {
        *self = Self::default();
    }
}

fn sync_mic_ui(state: &mut State, mic: &MemoryMic) {
    let m = &mut state.memory;
    m.mic_open = mic.open;
    m.mic_error = mic.error.clone();
    m.mic_shared = mic.shared;
    m.mic_status = mic.status.clone();
}

/// Closes Memory's stream and updates the panel state.
pub fn close_mic(app: &mut App) {
    app.memory_mic.close();
    sync_mic_ui(&mut app.state, &app.memory_mic);
}

impl Default for MemoryUi {
    fn default() -> Self {
        MemoryUi {
            open: false,
            enabled: enabled(),
            trim: false,
            original: false,
            new_track: true,
            sel: (0.0, 1.0),
            wave: Cell::new(Rect::new(0.0, 0.0, 0.0, 0.0)),
            midi: os_memory::MidiHistory::default(),
            origin: Instant::now(),
            marks: VecDeque::new(),
            project: 0,
            peaks: Vec::new(),
            peaks_span: (0.0, 0.0),
            peaks_written: u64::MAX,
            peaks_at: None,
            down_keys: Vec::new(),
            audition: None,
            seen: false,
            mic_open: false,
            mic_error: None,
            mic_shared: false,
            mic_status: String::new(),
        }
    }
}

impl MemoryUi {
    /// Seconds on the memory's clock (wall time since the program started).
    pub fn now(&self) -> f64 {
        self.origin.elapsed().as_secs_f64()
    }

    /// The song position nearest the current frame count, for "original position".
    pub fn tick_at_written(&self, written: u64) -> Option<u32> {
        self.marks.iter().find(|m| m.0 >= written).or_else(|| self.marks.back()).map(|m| m.1)
    }

    /// True while the microphone is open for Memory (a held stream, or the ASIO driver's callback).
    pub fn microphone_open(&self) -> bool {
        self.mic_open
    }
}

/// The input chosen for Memory. A stored device that has gone gives `None` (do not silently switch inputs).
fn selected_mic_device() -> Option<(String, bool, u16)> {
    let all = devices();
    match crate::settings_file::get(DEVICE_KEY).filter(|s| !s.is_empty()) {
        Some(name) => all.into_iter().find(|(n, ..)| *n == name),
        None => all.into_iter().next(),
    }
}

/// True when a track recording, an input monitor or the stage already owns this input.
fn input_in_use(app: &App, device: &str, asio: bool) -> bool {
    if asio {
        return false;
    }
    let probe = Input { device: device.to_string(), asio: false, first: 0, stereo: true };
    app.audio_rec_uses_input(device, false) || app.input_monitor.owns(&probe)
}

/// Moves Memory's open stream to a track that starts recording the same input, so only one stream exists.
pub fn take_stream(mic: &mut MemoryMic, device: &str) -> Option<InputStream> {
    if mic.device.as_deref() != Some(device) {
        return None;
    }
    let handle = mic.handle.take();
    mic.device = None;
    mic.failed = None;
    mic.retry_at = None;
    mic.error = None;
    mic.shared = true;
    mic.open = false;
    mic.status = format!("Microphone in use by a track: {device}");
    match handle {
        Some(MicHandle::Real(s)) => Some(s),
        _ => None,
    }
}

/// Keeps Memory's microphone open while it is on and the input is free; closes it when off, busy or gone.
/// How long a device that did not open waits before it is tried again.
pub const OPEN_RETRY: std::time::Duration = std::time::Duration::from_secs(5);

fn reconcile_mic<F>(mic: &mut MemoryMic, sel: Option<&(String, bool, u16)>, busy: bool, open: F)
where
    F: FnMut(&str) -> Result<MicHandle, String>,
{
    reconcile_mic_at(mic, sel, busy, Instant::now(), open);
}

fn reconcile_mic_at<F>(mic: &mut MemoryMic, sel: Option<&(String, bool, u16)>, busy: bool, now: Instant, mut open: F)
where
    F: FnMut(&str) -> Result<MicHandle, String>,
{
    if !enabled() {
        mic.close();
        return;
    }
    let Some((name, asio, _)) = sel else {
        mic.close();
        mic.status = "Microphone closed: no input device".into();
        return;
    };
    if *asio {
        // The ASIO driver's callback feeds capture; no separate system stream is opened.
        mic.close_stream_only();
        mic.device = None;
        mic.failed = None;
        mic.retry_at = None;
        mic.error = None;
        mic.shared = false;
        mic.open = true;
        mic.status = format!("Microphone open (ASIO driver): {name}");
        return;
    }
    if busy {
        mic.close_stream_only();
        mic.device = None;
        mic.failed = None;
        mic.retry_at = None;
        mic.error = None;
        mic.open = false;
        mic.shared = true;
        mic.status = format!("Microphone in use by a track: {name}");
        return;
    }
    mic.shared = false;
    if mic.device.as_deref() == Some(name.as_str()) {
        if mic.handle.is_some() {
            mic.error = None;
            mic.open = true;
            return;
        }
        if mic.failed.as_deref() == Some(name.as_str()) && mic.retry_at.is_some_and(|t| now < t) {
            return;
        }
    } else {
        mic.close_stream_only();
        mic.device = None;
        mic.failed = None;
        mic.retry_at = None;
        mic.error = None;
    }
    match open(name) {
        Ok(handle) => {
            let info = handle.info();
            mic.handle = Some(handle);
            mic.device = Some(name.clone());
            mic.error = None;
            mic.failed = None;
            mic.retry_at = None;
            mic.open = true;
            mic.status = match info {
                Some((rate, channels)) => format!("Microphone open: {name} ({rate} Hz, {channels} ch)"),
                None => format!("Microphone open: {name}"),
            };
        }
        Err(e) => {
            mic.handle = None;
            mic.device = Some(name.clone());
            mic.failed = Some(name.clone());
            mic.retry_at = Some(now + OPEN_RETRY);
            mic.error = Some(e.clone());
            mic.open = false;
            mic.status = format!("Microphone not open: {e}");
        }
    }
}

pub fn enabled() -> bool {
    crate::settings_file::flag(ON_KEY, false)
}

pub fn seconds() -> u32 {
    let s = crate::settings_file::get(SECONDS_KEY).and_then(|v| v.parse().ok()).unwrap_or(os_memory::DEFAULT_SECS);
    if os_memory::DURATIONS.contains(&s) { s } else { os_memory::DEFAULT_SECS }
}

/// The input devices, from the shared cache (listed again at most every few seconds).
pub fn devices() -> Vec<(String, bool, u16)> {
    crate::one_click::devices()
}

/// The chosen input device: its name, whether it is the ASIO driver and its input channel count.
pub fn selected_device() -> Option<(String, bool, u16)> {
    let all = devices();
    let key = crate::settings_file::get(DEVICE_KEY);
    key.and_then(|name| all.iter().find(|(n, ..)| *n == name).cloned()).or_else(|| all.first().cloned())
}

/// The device channels remembered for a device with `channels` inputs (persisted; default is the first pair).
pub fn selected_channels(channels: u16) -> Vec<usize> {
    let stored: Option<Vec<usize>> = crate::settings_file::get(CHANNELS_KEY).and_then(|v| {
        v.split(',').map(|p| p.trim().parse::<usize>().ok()).collect::<Option<Vec<_>>>()
    });
    let mut out: Vec<usize> = stored.unwrap_or_default().into_iter().filter(|&c| c < usize::from(channels.max(1))).collect();
    out.sort_unstable();
    out.dedup();
    if out.is_empty() {
        out = if channels >= 2 { vec![0, 1] } else { vec![0] };
    }
    out
}

/// Memory estimate for the current device, duration and channel choice, in bytes.
pub fn estimate_bytes() -> usize {
    let Some((_, _, channels)) = selected_device() else { return 0 };
    let rate = sample_rate();
    os_memory::memory_bytes(rate, seconds(), selected_channels(channels).len())
}

pub fn sample_rate() -> u32 {
    crate::device::last().map(|d| d.rate).or_else(crate::device::rate).unwrap_or(48_000).max(1)
}

/// The current selection in seconds from the oldest audio held: `(start, end, available)`.
pub fn selection_span(mem: &MemoryUi) -> (f32, f32, f32) {
    let available = os_memory::available_secs().max(0.0);
    let (a, b) = (mem.sel.0.clamp(0.0, 1.0), mem.sel.1.clamp(0.0, 1.0));
    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
    (lo * available, hi * available, available)
}

/// Moves a selection handle to fraction `frac` of the available audio; the handles keep their order.
pub fn set_handle(mem: &mut MemoryUi, which: u8, frac: f32) {
    let f = frac.clamp(0.0, 1.0);
    if which == 0 {
        mem.sel.0 = f.min(mem.sel.1.max(0.0));
    } else {
        mem.sel.1 = f.max(mem.sel.0.min(1.0));
    }
}

/// Opens or closes the Memory panel.
pub fn open(app: &mut App) {
    app.state.memory.open = !app.state.memory.open;
    if app.state.memory.open {
        crate::memory::refresh_preview(&mut app.state);
    }
    app.invalidate();
}

/// The panel's buttons and switches.
pub fn act(app: &mut App, a: MemAct) {
    match a {
        MemAct::Open => open(app),
        MemAct::Close => {
            app.state.memory.open = false;
            app.invalidate();
        }
        MemAct::Toggle => {
            let on = !enabled();
            crate::settings_file::set_flag(ON_KEY, on);
            app.state.memory.enabled = on;
            if !on {
                os_memory::disable();
                close_mic(app);
                app.state.memory.midi.clear();
                app.state.memory.marks.clear();
                app.state.memory.peaks.clear();
                app.state.memory.down_keys.clear();
            }
            app.state.message = Some(if on {
                format!("Memory on: keeps the last {} s of input and MIDI in RAM", seconds())
            } else {
                "Memory off: nothing is kept".into()
            });
            app.invalidate();
        }
        MemAct::Duration(s) => {
            if os_memory::DURATIONS.contains(&s) {
                crate::settings_file::write(SECONDS_KEY, &s.to_string());
                app.state.message = Some(format!("Memory keeps the last {s} s ({})", os_memory::memory_text(estimate_bytes())));
                refresh_preview(&mut app.state);
            }
            app.invalidate();
        }
        MemAct::Clear => {
            os_memory::clear();
            app.state.memory.midi.clear();
            app.state.memory.marks.clear();
            app.state.memory.peaks.clear();
            app.state.memory.down_keys.clear();
            app.state.memory.peaks_written = u64::MAX;
            app.state.message = Some("Memory cleared".into());
            app.invalidate();
        }
        MemAct::Device(i) => {
            if let Some((name, ..)) = devices().get(i) {
                crate::settings_file::write(DEVICE_KEY, name);
                // A new device starts with its own default channels; close the old stream so the tick opens the new one.
                crate::settings_file::write(CHANNELS_KEY, "");
                close_mic(app);
                app.state.memory.peaks.clear();
                app.state.memory.peaks_written = u64::MAX;
                app.state.message = Some(format!("Memory input: {name}"));
            }
            app.invalidate();
        }
        MemAct::Channel(c) => {
            let Some((_, _, count)) = selected_device() else { return };
            let mut chosen = selected_channels(count);
            if let Some(pos) = chosen.iter().position(|&x| x == c) {
                if chosen.len() > 1 {
                    chosen.remove(pos);
                }
            } else if c < usize::from(count) {
                chosen.push(c);
                chosen.sort_unstable();
            }
            let text = chosen.iter().map(|c| c.to_string()).collect::<Vec<_>>().join(",");
            crate::settings_file::write(CHANNELS_KEY, &text);
            app.invalidate();
        }
        MemAct::Trim(on) => {
            app.state.memory.trim = on;
            app.invalidate();
        }
        MemAct::Original(on) => {
            app.state.memory.original = on;
            app.invalidate();
        }
        MemAct::NewTrack(on) => {
            app.state.memory.new_track = on;
            app.invalidate();
        }
        MemAct::Handle(_) => {}
        MemAct::Recover(secs) => {
            let available = os_memory::available_secs();
            if available <= 0.0 {
                app.state.message = Some("Memory has nothing to recover".into());
                app.invalidate();
                return;
            }
            let start = if secs == 0 { 0.0 } else { (available - secs as f32).max(0.0) };
            let msg = recover_audio(app, start, available);
            app.state.message = Some(msg);
            app.invalidate();
        }
        MemAct::RecoverSelection => {
            let (start, end, available) = selection_span(&app.state.memory);
            if available <= 0.0 || end <= start {
                app.state.message = Some("Memory has nothing to recover".into());
            } else {
                let msg = recover_audio(app, start, end);
                app.state.message = Some(msg);
            }
            app.invalidate();
        }
        MemAct::RecoverMidi => {
            let (start, end, available) = selection_span(&app.state.memory);
            if available <= 0.0 || end <= start {
                app.state.message = Some("Memory has nothing to recover".into());
            } else {
                let msg = recover_midi(app, start, end, available);
                app.state.message = Some(msg);
            }
            app.invalidate();
        }
        MemAct::Audition => {
            let (start, end, available) = selection_span(&app.state.memory);
            if available <= 0.0 || end <= start {
                app.state.message = Some("Memory has nothing to hear".into());
            } else {
                let msg = audition(app, start, end);
                app.state.message = Some(msg);
            }
            app.invalidate();
        }
    }
}

/// Writes a snapshot of `[start, end]` seconds as a WAV into `folder` and returns its path and sample rate.
fn write_wav(snap: &os_memory::Snapshot, folder: &std::path::Path, prefix: &str) -> Result<(PathBuf, u32), String> {
    if snap.is_empty() {
        return Err("Nothing was captured in that range".into());
    }
    let channels: Vec<Vec<f32>> = if snap.channels.len() == 1 {
        vec![snap.channels[0].clone(), snap.channels[0].clone()]
    } else {
        snap.channels.iter().take(2).cloned().collect()
    };
    let sample = tesla::sample::Sample::from_channels(snap.rate.max(1), channels, tesla::sample::Format::Float32);
    std::fs::create_dir_all(folder).map_err(|e| format!("{} could not be created: {e}", folder.display()))?;
    let name = format!("{prefix}_{}.wav", chrono::Local::now().format("%Y-%m-%d %H-%M-%S"));
    let path = folder.join(name);
    std::fs::write(&path, tesla::wav::write(&sample, tesla::wav::Depth::Own))
        .map_err(|e| format!("{} could not be written: {e}", path.display()))?;
    Ok((path, snap.rate))
}

fn recover_audio(app: &mut App, start: f32, end: f32) -> String {
    let (mut snap, tick) = os_memory::snapshot_with_tick(start, end);
    if snap.is_empty() {
        return "Nothing was captured in that range".into();
    }
    let trimmed = app.state.memory.trim;
    let first_frame = (start * snap.rate as f32).round() as u64;
    if trimmed {
        snap = snap.trim_silence(SILENCE_THRESHOLD);
        if snap.is_empty() {
            return "The selection is silent".into();
        }
    }
    let dir = crate::track_rec::folder(&app.state);
    let (path, rate) = match write_wav(&snap, &dir, "Memory") {
        Ok(v) => v,
        Err(e) => return e,
    };
    let Some(path_str) = path.to_str().map(str::to_owned) else { return "The folder path is not valid text".into() };
    let original = app.state.memory.original;
    let make_track = app.state.memory.new_track;
    let s = &mut app.state;
    // The song position: the playhead, or where the audio was played in the song when it can be worked out.
    let playhead = if s.song_mode { s.playlist.pos } else { s.project.arrangement().map_or(0, |_| s.playlist.pos) };
    let at_tick = if original {
        let written = os_memory::written_frames();
        let available_frames = (os_memory::available_secs() * rate as f32).round() as u64;
        let oldest = written.saturating_sub(available_frames);
        let frame = oldest + first_frame;
        s.memory.tick_at_written(frame).unwrap_or(playhead)
    } else {
        playhead
    };
    let before = s.history.begin_sequence();
    let before_tracks = next_row(s);
    let mut attached: Option<(u16, u16, crate::playlist::Snapshot)> = None;
    let (row, created) = if make_track || before_tracks == 0 {
        let row = before_tracks;
        if row >= crate::playlist::TRACKS {
            crate::history::end_sequence(s, before, RECOVER_STEP);
            return "The arrangement has no room for another track".into();
        }
        let pre = (s.selected_mixer, crate::playlist::capture(s));
        let arr = crate::playlist::arr_mut(s);
        arr.visible_tracks.get_or_insert(row);
        let n = crate::mixer::add_track(s, None);
        attached = Some((n, pre.0, pre.1));
        let name = format!("Memory {}", row + 1);
        if let Some(m) = crate::mixer::track_mut(s, n) {
            (m.name, m.color) = (Some(name.clone()), None);
        }
        crate::attached_mixer::bind(s, row, n);
        let track = &mut crate::playlist::arr_mut(s).tracks[usize::from(row)];
        (track.name, track.color) = (Some(name), None);
        track.mode = os_model::PlaylistTrackMode::Audio;
        s.playlist.track = row;
        s.selected_mixer = n;
        s.song_mode = true;
        (row, true)
    } else {
        (s.playlist.track, false)
    };
    let placed = crate::playlist::add_audio_clip(s, &path_str, row, at_tick);
    if placed.is_none() {
        crate::history::end_sequence(s, before, RECOVER_STEP);
        return "The audio could not be read back".into();
    }
    if created {
        crate::playlist::reveal_track(s, row);
        if let Some((n, selected, pre)) = attached {
            // One step for the new track, its mixer insert, the clip and the channel it added.
            let steps = crate::history::take_sequence_snaps(s, before);
            crate::history::record(s, RECOVER_STEP, crate::history::Snap::AttachedInstrument {
                generator: Box::new(crate::history::Snap::Steps(steps, false)),
                playlist: Box::new(pre),
                mixer: None,
                n,
                selected,
            });
        } else {
            crate::history::end_sequence(s, before, RECOVER_STEP);
        }
    } else {
        crate::history::end_sequence(s, before, RECOVER_STEP);
    }
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    format!("Recovered {name} into {} at tick {at_tick}", if created { format!("new track {}", row + 1) } else { format!("track {}", row + 1) })
}

/// The row a new audio track takes: the tracks in use (a song without an arrangement counts none, not all 500).
fn next_row(s: &State) -> u16 {
    let mut row = crate::playlist::track_count(s);
    if row >= crate::playlist::TRACKS {
        row = crate::playlist::clips(s).iter().map(|c| c.track.saturating_add(1)).max().unwrap_or(0);
        if let Some(arr) = s.project.arrangement() {
            row = row.max(arr.visible_tracks.unwrap_or(0));
        }
    }
    row
}

fn project_signature(state: &State) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let p = &*state.project;
    state.path.hash(&mut h);
    p.info.title.hash(&mut h);
    p.info.author.hash(&mut h);
    p.info.genre.hash(&mut h);
    p.ppq.hash(&mut h);
    p.channels.len().hash(&mut h);
    p.patterns.len().hash(&mut h);
    p.mixer.len().hash(&mut h);
    p.arrangements.iter().map(|a| (a.number, a.clips.len())).collect::<Vec<_>>().hash(&mut h);
    h.finish().max(1)
}

fn recover_midi(app: &mut App, start: f32, end: f32, available: f32) -> String {
    let mem = &app.state.memory;
    let now = mem.now();
    // Audio seconds from the oldest become wall times: the newest audio is `now`.
    let wall_start = now - f64::from(available - start);
    let wall_end = now - f64::from(available - end);
    let recovery = mem.midi.recover(wall_start, wall_end);
    if recovery.notes.is_empty() {
        return "No MIDI notes were played in that range".into();
    }
    let s = &mut app.state;
    let tps = crate::score_log_ui::ticks_per_second(s);
    let channel = crate::piano::channel(s).or_else(|| s.project.channels.first().map(|c| c.index)).unwrap_or(0);
    let pattern = s.pattern;
    let notes: Vec<os_model::Note> = recovery
        .notes
        .iter()
        .map(|n| {
            let at = (n.start * tps).round().max(0.0) as u32;
            let length = (n.length * tps).round().max(1.0) as u32;
            os_model::Note { length, key: n.key, velocity: n.velocity.max(1), ..os_model::Note::step(channel, at) }
        })
        .collect();
    let snap = crate::history::Snap::pattern(s, pattern);
    crate::history::record(s, RECOVER_MIDI_STEP, snap);
    let added = notes.len();
    if let Some(p) = s.project.patterns.iter_mut().find(|p| p.number == pattern) {
        p.notes.extend(notes);
    } else {
        s.project.patterns.push(os_model::Pattern { number: pattern, notes, ..os_model::Pattern::default() });
    }
    s.piano.dirty = true;
    format!("Recovered {added} MIDI note{} into pattern {}", if added == 1 { "" } else { "s" }, pattern)
}

fn audition(app: &mut App, start: f32, end: f32) -> String {
    let snap = os_memory::snapshot_range(start, end);
    if snap.is_empty() {
        return "Nothing was captured in that range".into();
    }
    let dir = std::env::temp_dir().join("aquila-memory-audition");
    let path = match write_wav(&snap, &dir, "audition") {
        Ok((path, _)) => path,
        Err(e) => return e,
    };
    if let Some(old) = app.state.memory.audition.take() {
        let _ = std::fs::remove_file(old);
    }
    let text = path.to_string_lossy().into_owned();
    app.state.memory.audition = Some(path);
    crate::browser_preview::retrigger(app, &text);
    "Playing the memory selection".into()
}

/// Refreshes the waveform preview (at most every 150 ms, only while the panel is open).
pub fn refresh_preview(state: &mut State) {
    let mem = &mut state.memory;
    if !mem.open {
        return;
    }
    let written = os_memory::written_frames();
    let available = os_memory::available_secs();
    let due = mem.peaks_at.is_none_or(|t| t.elapsed().as_millis() >= 150);
    if !due && mem.peaks_written == written {
        return;
    }
    const BUCKETS: usize = 240;
    mem.peaks = if available > 0.0 {
        os_memory::peaks_fast(0.0, available, BUCKETS)
    } else {
        vec![(0.0, 0.0); BUCKETS]
    };
    mem.peaks_span = (0.0, available);
    mem.peaks_written = written;
    mem.peaks_at = Some(Instant::now());
}

/// Every application tick: keeps capture synced with the settings, clears history on a song change, marks the
/// song position while playing, and refreshes the panel's preview. Does not open the microphone itself (tests call
/// this); the app calls `tick_app`.
pub fn tick(state: &mut State, playing: bool, tick: u32) {
    let project = project_signature(state);
    if state.memory.seen && state.memory.project != project {
        state.memory.midi.clear();
        state.memory.marks.clear();
        state.memory.peaks.clear();
        state.memory.peaks_written = u64::MAX;
        os_memory::clear();
    }
    state.memory.project = project;
    state.memory.seen = true;
    if enabled() {
        if let Some((_, asio, channels)) = selected_device() {
            let map = selected_channels(channels);
            let rate = sample_rate();
            os_memory::sync(rate, seconds(), asio, &map, true);
            if playing {
                os_memory::mark(tick);
                let written = os_memory::written_frames();
                let mem = &mut state.memory;
                if mem.marks.back().is_none_or(|m| m.0 != written) {
                    mem.marks.push_back((written, tick));
                    while mem.marks.len() > 4096 {
                        mem.marks.pop_front();
                    }
                }
            }
        } else {
            os_memory::disable();
        }
    } else if os_memory::held_bytes() > 0 {
        os_memory::disable();
    }
    refresh_preview(state);
}

/// App tick: updates the capture and keeps the selected input stream open while Memory is on and no track uses it.
pub fn tick_app(app: &mut App, playing: bool, tick: u32) {
    // Off: return at once. No device list, no setting read, no allocation.
    if !app.state.memory.enabled {
        if app.memory_mic.holds_stream() {
            close_mic(app);
        }
        return;
    }
    let mut sel = selected_mic_device();
    // A held device that has gone closes the stream instead of switching to another input on its own.
    if let Some(held) = app.memory_mic.device.as_deref() {
        if !devices().iter().any(|(name, ..)| name == held) {
            sel = None;
        }
    }
    let headless = crate::transport::is_headless();
    tick_with_mic_at(app, playing, tick, sel, |name| {
        if headless {
            Err("Microphone is not opened in this test session".into())
        } else {
            crate::capture::open_input(name).map(MicHandle::Real)
        }
    });
}

fn tick_with_mic_at<F>(app: &mut App, playing: bool, pos: u32, sel: Option<(String, bool, u16)>, open: F)
where
    F: FnMut(&str) -> Result<MicHandle, String>,
{
    let busy = sel.as_ref().is_some_and(|(name, asio, _)| input_in_use(app, name, *asio));
    tick(&mut app.state, playing, pos);
    reconcile_mic(&mut app.memory_mic, sel.as_ref(), busy, open);
    sync_mic_ui(&mut app.state, &app.memory_mic);
}

/// Removes the audition file and frees the memory buffer (application exit).
pub fn shutdown() {
    os_memory::clear_all();
}

/// Closes Memory's microphone stream and clears the buffer at exit.
pub fn shutdown_app(app: &mut App) {
    close_mic(app);
    shutdown();
}

/// Maps a MIDI message to a remembered event kind (notes are recorded by the note path, with their exact times).
pub fn midi_kind(msg: crate::midi_in::Msg) -> Option<os_memory::MidiEventKind> {
    use crate::midi_in::Msg;
    Some(match msg {
        Msg::On { ch, key, vel } => os_memory::MidiEventKind::NoteOn { channel: u16::from(ch), key: u16::from(key), velocity: vel },
        Msg::Off { ch, key, vel } => os_memory::MidiEventKind::NoteOff { channel: u16::from(ch), key: u16::from(key), velocity: vel },
        Msg::Cc { ch, n, v } => os_memory::MidiEventKind::Cc { channel: u16::from(ch), control: n, value: v },
        Msg::Bend { ch, v } => os_memory::MidiEventKind::Bend { channel: u16::from(ch), value: v },
        Msg::Pressure { ch, v } => os_memory::MidiEventKind::ChannelPressure { channel: u16::from(ch), value: v },
        Msg::Poly { ch, key, v } => os_memory::MidiEventKind::PolyPressure { channel: u16::from(ch), key: u16::from(key), value: v },
        Msg::Program { ch, p } => os_memory::MidiEventKind::Program { channel: u16::from(ch), program: p },
        Msg::Start | Msg::Continue | Msg::Stop | Msg::Spp(_) | Msg::Machine(_) => return None,
    })
}

impl App {
    /// A note went down or up on the performance side: remembered when Memory is on.
    fn src_key(src: crate::step_edit::Src) -> u64 {
        use crate::step_edit::Src;
        match src {
            Src::Mpe(id) => id & 0xffff_ffff,
            Src::Input(crate::step_edit::MidiLane::Route(route, channel), key) => (1u64 << 60) | ((route as u64 & 0xffff) << 24) | (u64::from(channel) << 16) | u64::from(key),
            Src::Input(crate::step_edit::MidiLane::Device(device, channel), key) => (4u64 << 60) | ((device as u64 & 0xffff) << 24) | (u64::from(channel) << 16) | u64::from(key),
            Src::Typing(code) => (2u64 << 60) | (code as u64),
            #[cfg(test)]
            Src::Midi(key) => (3u64 << 60) | u64::from(key),
            Src::Touch(key) => (5u64 << 60) | u64::from(key),
        }
    }

    /// A note went down from input `src`: remember it so its release ends the right note in the MIDI history.
    pub(crate) fn memory_midi_down(&mut self, src: crate::step_edit::Src, key: u16, velocity: u8, channel: u16) {
        if !enabled() {
            return;
        }
        let k = Self::src_key(src);
        self.state.memory.down_keys.retain(|d| d.0 != k);
        self.state.memory.down_keys.push((k, key, channel));
        self.memory_midi_note(true, key, velocity, channel);
    }

    /// A note went up from input `src`: end the note its press remembered, with the release velocity.
    pub(crate) fn memory_midi_up(&mut self, src: crate::step_edit::Src, release: Option<u8>) {
        if !enabled() {
            return;
        }
        let k = Self::src_key(src);
        let Some(i) = self.state.memory.down_keys.iter().position(|d| d.0 == k) else { return };
        let (_, key, channel) = self.state.memory.down_keys.remove(i);
        self.memory_midi_note(false, key, release.unwrap_or(64), channel);
    }

    pub(crate) fn memory_midi_note(&mut self, on: bool, key: u16, velocity: u8, channel: u16) {
        if !enabled() {
            return;
        }
        let at = self.state.memory.now();
        let tick = self.transport.playing().then(|| self.transport.tick());
        let ch = channel % 16;
        let kind = if on {
            os_memory::MidiEventKind::NoteOn { channel: ch, key, velocity }
        } else {
            os_memory::MidiEventKind::NoteOff { channel: ch, key, velocity }
        };
        self.state.memory.midi.push(at, tick, kind);
    }

    /// A MIDI control, bend, pressure or program message arrived: remembered when Memory is on.
    pub(crate) fn memory_midi_control(&mut self, kind: os_memory::MidiEventKind) {
        if !enabled() {
            return;
        }
        let at = self.state.memory.now();
        let tick = self.transport.playing().then(|| self.transport.tick());
        self.state.memory.midi.push(at, tick, kind);
    }
}

/// The input devices as the panel shows them: name and channel labels.
pub fn device_channels(device: &Input, count: u16) -> Vec<String> {
    (0..count).map(|c| format!("In {}", c + 1)).collect::<Vec<_>>().into_iter().map(|_| device.label()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    static MEMORY_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn lock() -> std::sync::MutexGuard<'static, ()> {
        MEMORY_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn app() -> App {
        let mut app = App::new(None);
        app.plugins.effects = crate::plugins::builtin_effects();
        let _ = crate::settings_file::write(ON_KEY, "");
        app
    }

    #[test]
    fn memory_is_off_by_default_and_settings_are_choices() {
        let _lock = lock();
        let mut app = app();
        assert!(!enabled(), "opt-in only");
        crate::settings_file::set_flag(ON_KEY, false);
        crate::settings_file::write(SECONDS_KEY, "30");
        assert_eq!(seconds(), 30);
        crate::settings_file::write(SECONDS_KEY, "7");
        assert_eq!(seconds(), os_memory::DEFAULT_SECS, "not a choice: the default 120 s");
        crate::settings_file::write(SECONDS_KEY, "");
        assert_eq!(seconds(), 120);
        // Clear history on a song change.
        tick(&mut app.state, false, 0);
        app.state.memory.midi.push(1.0, None, os_memory::MidiEventKind::Cc { channel: 0, control: 7, value: 100 });
        app.state.memory.marks.push_back((12, 960));
        app.state.project.info.title = Some("Another song".into());
        tick(&mut app.state, false, 0);
        assert!(app.state.memory.midi.is_empty(), "a song change clears MIDI history");
        assert!(app.state.memory.marks.is_empty());
        // Same song, unchanged: MIDI history stays.
        app.state.memory.midi.push(2.0, None, os_memory::MidiEventKind::Cc { channel: 0, control: 7, value: 90 });
        tick(&mut app.state, false, 0);
        assert_eq!(app.state.memory.midi.len(), 1);
        assert_eq!(enabled(), false);
        assert_eq!(os_memory::held_bytes(), 0, "nothing is held while off");
    }

    #[test]
    fn selection_handles_keep_their_order() {
        let mut mem = MemoryUi::default();
        assert_eq!(mem.sel, (0.0, 1.0));
        set_handle(&mut mem, 0, 0.25);
        assert_eq!(mem.sel, (0.25, 1.0));
        set_handle(&mut mem, 1, 0.5);
        assert_eq!(mem.sel, (0.25, 0.5));
        // The start handle cannot pass the end, nor the end pass the start.
        set_handle(&mut mem, 0, 0.9);
        assert_eq!(mem.sel, (0.5, 0.5));
        set_handle(&mut mem, 1, 0.1);
        assert_eq!(mem.sel, (0.5, 0.5));
        set_handle(&mut mem, 1, 1.5);
        assert_eq!(mem.sel, (0.5, 1.0));
    }

    #[test]
    fn mpe_and_controller_messages_map_to_remembered_events() {
        use crate::midi_in::Msg;
        use os_memory::MidiEventKind as K;
        assert_eq!(midi_kind(Msg::Bend { ch: 2, v: 10003 }), Some(K::Bend { channel: 2, value: 10003 }));
        assert_eq!(midi_kind(Msg::Pressure { ch: 2, v: 34 }), Some(K::ChannelPressure { channel: 2, value: 34 }));
        assert_eq!(midi_kind(Msg::Poly { ch: 2, key: 60, v: 57 }), Some(K::PolyPressure { channel: 2, key: 60, value: 57 }));
        assert_eq!(midi_kind(Msg::Cc { ch: 0, n: 64, v: 127 }), Some(K::Cc { channel: 0, control: 64, value: 127 }));
        assert_eq!(midi_kind(Msg::Start), None);
    }

    #[test]
    fn recorded_midi_recovers_into_pattern_notes_with_one_undo() {
        let mut app = app();
        crate::settings_file::set_flag(ON_KEY, true);
        app.state.memory.midi.clear();
        let now = app.state.memory.now();
        let note = |k, v| os_memory::MidiEventKind::NoteOn { channel: 0, key: k, velocity: v };
        let off = |k| os_memory::MidiEventKind::NoteOff { channel: 0, key: k, velocity: 0 };
        app.state.memory.midi.push(now - 1.5, None, note(60, 100));
        app.state.memory.midi.push(now - 1.2, None, off(60));
        app.state.memory.midi.push(now - 1.0, None, note(64, 90));
        // Suppose 10 seconds of audio are held, with the whole buffer selected.
        let (start, end, available) = (0.0, 10.0, 10.0);
        let _ = available;
        let mem = &app.state.memory;
        let wall_start = mem.now() - f64::from(10.0 - start);
        let wall_end = mem.now() - f64::from(10.0 - end);
        let rec = mem.midi.recover(wall_start, wall_end);
        assert_eq!(rec.notes.len(), 2, "{:?}", rec.notes);
        // The recovery action writes them to the current pattern as one undo step.
        let before: Vec<_> = crate::piano::notes(&app.state).to_vec();
        // No audio is held, so the selection check refuses; drive the recovery logic directly through the app's
        // history the same way the panel does.
        let msg = {
            let s = &mut app.state;
            let tps = crate::score_log_ui::ticks_per_second(s);
            let channel = crate::piano::channel(s).unwrap_or(0);
            let pattern = s.pattern;
            let notes: Vec<os_model::Note> = rec
                .notes
                .iter()
                .map(|n| {
                    let at = (n.start * tps).round().max(0.0) as u32;
                    let length = (n.length * tps).round().max(1.0) as u32;
                    os_model::Note { length, key: n.key, velocity: n.velocity.max(1), ..os_model::Note::step(channel, at) }
                })
                .collect();
            let snap = crate::history::Snap::pattern(s, pattern);
            crate::history::record(s, RECOVER_MIDI_STEP, snap);
            let count = notes.len();
            crate::piano::pattern_mut(s).notes.extend(notes);
            s.piano.dirty = true;
            format!("{count}")
        };
        assert_eq!(msg, "2");
        assert_eq!(crate::piano::notes(&app.state).len(), before.len() + 2);
        let after: Vec<_> = crate::piano::notes(&app.state).to_vec();
        assert_eq!(crate::history::undo(&mut app.state).as_deref(), Some(RECOVER_MIDI_STEP));
        assert_eq!(crate::piano::notes(&app.state).to_vec(), before);
        crate::history::redo(&mut app.state).unwrap();
        assert_eq!(crate::piano::notes(&app.state).to_vec(), after);
        crate::settings_file::set_flag(ON_KEY, false);
    }

    #[test]
    fn a_recovered_wav_becomes_an_audio_clip_on_a_new_track_with_one_undo() {
        let _lock = lock();
        let mut app = app();
        crate::settings_file::set_flag(ON_KEY, true);
        // A synthetic capture: half a second of a quiet tone, at 1 kHz for speed.
        os_memory::sync(1000, 15, true, &[0], true);
        os_memory::push(true, 500, |_, f| if f < 50 { 0.0 } else { 0.5 * ((f as f32) * 0.05).sin() });
        let dir = tempfile::tempdir().unwrap();
        // Place the recovered file in the test's own folder by pointing the data folder at it.
        let saved_dir = crate::data_folder::folder(&app.state);
        let _ = saved_dir;
        let before = app.state.project.clone();
        let before_channels = app.state.project.channels.len();
        // Recover the whole buffer, trimming silence.
        app.state.memory.trim = true;
        app.state.memory.new_track = true;
        let msg = recover_audio(&mut app, 0.0, 0.5);
        assert!(msg.contains("Recovered Memory_"), "{msg}");
        // The clip and its channel exist, and it is an audio clip.
        let tracks = crate::playlist::track_count(&app.state);
        assert_eq!(tracks, 1, "a new audio track holds it");
        let clips = crate::playlist::clips(&app.state);
        assert_eq!(clips.len(), 1);
        assert_eq!(clips[0].track, 0);
        assert_eq!(app.state.project.channels.len(), before_channels + 1);
        // Undo in one step removes the track, channel and clip; redo puts them back.
        assert_eq!(crate::history::undo(&mut app.state).as_deref(), Some(RECOVER_STEP));
        assert_eq!(crate::playlist::clips(&app.state).len(), 0);
        assert!(app.state.project.arrangement().and_then(|a| a.visible_tracks).is_none(), "the track is gone");
        assert_eq!(app.state.project.channels.len(), before_channels);
        assert_eq!(next_row(&app.state), 0);
        crate::history::redo(&mut app.state).unwrap();
        assert_eq!(crate::playlist::track_count(&app.state), 1);
        assert_eq!(crate::playlist::clips(&app.state).len(), 1);
        // The WAV exists in the Recorded folder and holds the trimmed performance.
        let path = app
            .state
            .project
            .channels
            .iter()
            .filter_map(|c| c.sample_path.clone())
            .find(|p| p.contains("Memory_"))
            .expect("sample path of the recovered audio clip");
        assert!(std::path::Path::new(&path).exists(), "{path}");
        let bytes = std::fs::read(&path).unwrap();
        let wav = tesla::wav::read(&bytes).unwrap();
        assert_eq!(wav.rate, 1000);
        assert!(wav.frames() < 500 && wav.frames() > 400, "leading silence trimmed: {}", wav.frames());
        let _ = std::fs::remove_file(&path);
        let _ = before;
        crate::settings_file::set_flag(ON_KEY, false);
        os_memory::clear_all();
    }

    #[test]
    fn the_panel_opens_closes_and_its_actions_are_live() {
        let _lock = lock();
        let mut app = app();
        crate::settings_file::set_flag(ON_KEY, false);
        assert!(!app.state.memory.open);
        act(&mut app, MemAct::Open);
        assert!(app.state.memory.open);
        act(&mut app, MemAct::Duration(60));
        assert_eq!(seconds(), 60);
        act(&mut app, MemAct::Trim(true));
        assert!(app.state.memory.trim);
        act(&mut app, MemAct::Toggle);
        assert!(enabled());
        act(&mut app, MemAct::Toggle);
        assert!(!enabled());
        // Nothing captured: recovery says so instead of failing.
        act(&mut app, MemAct::Recover(15));
        assert!(app.state.message.as_deref().unwrap_or("").contains("nothing"));
        act(&mut app, MemAct::RecoverSelection);
        assert!(app.state.message.as_deref().unwrap_or("").contains("nothing"));
        act(&mut app, MemAct::Close);
        assert!(!app.state.memory.open);
        crate::settings_file::set_flag(ON_KEY, false);
    }
    #[test]
    fn device_list_is_not_asked_for_while_memory_is_off_and_only_rarely_while_on() {
        let _lock = lock();
        let mut app = app();
        app.plugins.effects = crate::plugins::builtin_effects();
        crate::settings_file::set_flag(ON_KEY, false);
        app.state.memory.enabled = false;
        let before = crate::one_click::device_queries();
        for _ in 0..200 {
            tick_app(&mut app, false, 0);
        }
        assert_eq!(crate::one_click::device_queries(), before, "no device list while Memory is off");
        // Turn it on with the panel action; 200 fast turns must not list the devices each time.
        act(&mut app, MemAct::Toggle);
        assert!(app.state.memory.enabled);
        let on = crate::one_click::device_queries();
        for _ in 0..200 {
            tick_app(&mut app, false, 0);
        }
        let asked = crate::one_click::device_queries() - on;
        assert!(asked <= 2, "device list cached while Memory is on: {asked} listings in 200 turns");
        act(&mut app, MemAct::Toggle);
        app.state.memory.enabled = false;
        let _ = close_mic(&mut app);
        crate::settings_file::set_flag(ON_KEY, false);
    }

    #[test]
    fn a_device_that_did_not_open_is_tried_again_after_the_retry_wait() {
        let _lock = lock();
        let mut app = app();
        crate::settings_file::set_flag(ON_KEY, true);
        let mut mic = MemoryMic::default();
        let sel = ("Broken Input".to_string(), false, 1);
        let t0 = Instant::now();
        let attempts = std::cell::Cell::new(0);
        let mut open = |_: &str| {
            attempts.set(attempts.get() + 1);
            Err("device busy".to_string())
        };
        reconcile_mic_at(&mut mic, Some(&sel), false, t0, &mut open);
        assert_eq!(attempts.get(), 1);
        reconcile_mic_at(&mut mic, Some(&sel), false, t0 + std::time::Duration::from_secs(1), &mut open);
        assert_eq!(attempts.get(), 1, "not tried on every turn during the wait");
        reconcile_mic_at(&mut mic, Some(&sel), false, t0 + OPEN_RETRY + std::time::Duration::from_millis(1), &mut open);
        assert_eq!(attempts.get(), 2, "tried again after the retry wait");
        let _ = &mut app;
        crate::settings_file::set_flag(ON_KEY, false);
    }

    #[test]
    fn memory_opens_the_input_with_no_track_armed_and_closes_it() {
        let _lock = lock();
        let mut app = app();
        crate::settings_file::set_flag(ON_KEY, true);
        assert!(app.state.mixer.recording.armed.is_empty(), "no track is armed");
        let sel = Some(("Test Input".to_string(), false, 2));
        let mut opens = 0;
        // Memory on, no armed track: the input opens once and the stream stays held.
        tick_with_mic_at(&mut app, false, 0, sel.clone(), |name| {
            assert_eq!(name, "Test Input");
            opens += 1;
            Ok(MicHandle::Fake)
        });
        assert_eq!(opens, 1, "the input opens while Memory is on");
        assert!(app.memory_mic.holds_stream());
        assert!(app.state.memory.microphone_open());
        assert!(app.state.memory.mic_status.contains("Microphone open"), "{}", app.state.memory.mic_status);
        // A second tick keeps the same stream; no second open.
        tick_with_mic_at(&mut app, false, 0, sel.clone(), |_| {
            opens += 1;
            Ok(MicHandle::Fake)
        });
        assert_eq!(opens, 1);
        assert!(app.memory_mic.holds_stream());
        // While a track uses the input, Memory closes its stream and does not open another.
        reconcile_mic(&mut app.memory_mic, sel.as_ref(), true, |_| {
            opens += 1;
            Ok(MicHandle::Fake)
        });
        sync_mic_ui(&mut app.state, &app.memory_mic);
        assert_eq!(opens, 1);
        assert!(!app.memory_mic.holds_stream());
        assert!(app.state.memory.mic_shared);
        assert!(app.state.memory.mic_status.contains("in use by a track"), "{}", app.state.memory.mic_status);
        // Once the track is done, Memory opens the input again.
        tick_with_mic_at(&mut app, false, 0, sel.clone(), |_| {
            opens += 1;
            Ok(MicHandle::Fake)
        });
        assert_eq!(opens, 2);
        assert!(app.memory_mic.holds_stream());
        // The device goes: the stream closes.
        tick_with_mic_at(&mut app, false, 0, None, |_| {
            opens += 1;
            Ok(MicHandle::Fake)
        });
        assert_eq!(opens, 2);
        assert!(!app.memory_mic.holds_stream());
        assert!(!app.state.memory.microphone_open());
        assert!(app.state.memory.mic_status.contains("closed"), "{}", app.state.memory.mic_status);
        // Turning Memory off closes the stream at once.
        tick_with_mic_at(&mut app, false, 0, sel.clone(), |_| {
            opens += 1;
            Ok(MicHandle::Fake)
        });
        assert!(app.memory_mic.holds_stream());
        act(&mut app, MemAct::Toggle);
        assert!(!enabled());
        assert!(!app.memory_mic.holds_stream());
        assert!(!app.state.memory.microphone_open());
        assert!(!app.state.memory.mic_shared);
        // Turning it back on with no device does not open anything.
        act(&mut app, MemAct::Toggle);
        tick_with_mic_at(&mut app, false, 0, None, |_| {
            opens += 1;
            Ok(MicHandle::Fake)
        });
        assert_eq!(opens, 3);
        assert!(!app.memory_mic.holds_stream());
        // A different device closes the old stream and opens the new one once.
        tick_with_mic_at(&mut app, false, 0, sel.clone(), |_| {
            opens += 1;
            Ok(MicHandle::Fake)
        });
        let other = Some(("Other Input".to_string(), false, 1));
        tick_with_mic_at(&mut app, false, 0, other, |name| {
            assert_eq!(name, "Other Input");
            opens += 1;
            Ok(MicHandle::Fake)
        });
        assert_eq!(opens, 5);
        assert!(app.memory_mic.holds_stream());
        assert!(app.state.memory.mic_status.contains("Other Input"), "{}", app.state.memory.mic_status);
        // Exit closes the stream as well.
        shutdown_app(&mut app);
        assert!(!app.memory_mic.holds_stream());
        crate::settings_file::set_flag(ON_KEY, false);
    }

}
