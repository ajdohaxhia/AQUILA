// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA
//
// One DJ deck: transport, cue points, loops, beat jump, slip, reverse, pitch with key lock, nudge,
// per-part gains, the three-band equaliser with kill and the filter, and the declick crossfades
// that make every jump click-free.
//
// Sources: M. Müller, "Fundamentals of Music Processing" (Springer 2015) for beat grids; R.
// Bristow-Johnson, "Cookbook formulae for audio EQ biquad filter coefficients" for the filters;
// os-dsp's `stretch::Stream` (Signalsmith Stretch, MIT) for real-time pitch-preserving time
// stretching; P. Dutilleux, "The 5 ms fader ramp" style of declicking is standard DJ practice: the
// output fades to zero before a jump and fades back in after, and a loop crossfade is a short
// raised-cosine fade that ends exactly on the loop point.

use std::sync::Arc;

use os_dsp::stretch::Stream;

use crate::control::{Command, CommandQueue, DeckCommand, FilterKind, PitchRange};
use crate::effects::Effects;
use crate::filter::{EqBand, EqSection};
use crate::math::{
    DECLICK_MS, GAIN_RAMP_MS, GainRamp, LOOP_FADE_MS, NUDGE_SPAN, clamp_finite, fade_in_gain, fade_out_gain, finite_or,
    finite_or64, sample_or_zero,
};
use crate::track::Track;
use crate::MEMORY_CUES;

/// The loop lengths a DJ loop button can step through, in beats: 1/8 to 32.
pub const LOOP_LENGTHS: [f64; 9] = [0.125, 0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0];

/// Shortest loop length in beats.
pub const MIN_LOOP_BEATS: f64 = 0.125;
/// Longest loop length in beats.
pub const MAX_LOOP_BEATS: f64 = 32.0;

/// Input frames buffered for one fixed stretcher block (must exceed the largest block times speed).
const STREAM_IN_FRAMES: usize = 2048;
/// Largest stretcher output block; the same fixed blocks are used for every caller block size, so
/// key-locked playback is bit-identical whatever the host's block size is.
const STREAM_BLOCK_MAX: usize = 256;

/// What the next jump will do when the fade-out reaches zero.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Jump {
    /// Move the playhead to a frame.
    Pos(f64),
    /// Keep the (advanced) playhead and re-synchronise the run state with the controls.
    Here,
    /// Wrap to the loop start when the playhead crosses the loop edge.
    Loop,
    /// Move the playhead to the slip ghost.
    Ghost,
    /// Move the playhead to the slip ghost and leave slip mode.
    GhostOff,
    /// Move the playhead to a frame and stop.
    PauseAt(f64),
}

/// Which fade segment a span of samples belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Normal,
    Out,
    In,
}

/// The declick envelope. A fade-out runs raised-cosine from the current gain to exactly zero; the
/// jump happens at zero; a fade-in runs raised-cosine from exactly zero to one.
#[derive(Clone, Copy, Debug, Default)]
struct FadeState {
    out_left: u32,
    out_total: u32,
    out_idx: u32,
    out_g0: f32,
    in_left: u32,
    in_total: u32,
    in_idx: u32,
}

impl FadeState {
    fn reset(&mut self) {
        *self = Self::default();
    }

    fn idle(&self) -> bool {
        self.out_left == 0 && self.in_left == 0
    }

    /// Gain of the current sample.
    fn gain(&self) -> f32 {
        if self.out_left > 0 {
            self.out_g0 * fade_out_gain(self.out_idx, self.out_total)
        } else if self.in_left > 0 {
            fade_in_gain(self.in_idx, self.in_total)
        } else {
            1.0
        }
    }
}

/// How firmly a hand holds the record: it is where the hand is a hundredth of a second later.
const GRIP: f64 = 110.0;

/// A hand on the record: where it has taken it (in frames), and how fast the record turns under it (in frames a second).
#[derive(Clone, Copy, Debug)]
struct Hand {
    to: f64,
    spin: f64,
    /// Nobody holds it: it loses so much of its speed in a second, and stops there.
    slow: Option<f64>,
}

/// A DJ deck playing one [`Track`].
///
/// Create it with [`Deck::new`] (or [`Deck::empty`] and [`Deck::load`]), call [`Deck::play`], and
/// pull stereo audio with [`Deck::process`] (planar) or [`Deck::process_interleaved`]. A deck used
/// inside a [`crate::Mixer`] is driven by the mixer; every control method here is also available as
/// a [`DeckCommand`] through the mixer's lock-free queue.
pub struct Deck {
    rate: u32,
    journal: Option<Arc<CommandQueue>>,
    journal_deck: u8,
    track: Option<Track>,

    // Transport.
    playing: bool,
    pos: f64,
    reverse: bool,
    slip: bool,
    ghost: f64,

    // Pitch and key lock.
    pitch_range: PitchRange,
    pitch_percent: f64,
    nudge: f64,
    key_lock: bool,

    // What the playhead is doing right now (follows the controls at the next jump).
    run_ratio: f64,
    run_speed: f64,
    run_reverse: bool,
    run_stream: bool,

    // Cue points and loops.
    cue_point: f64,
    memory: [Option<f64>; MEMORY_CUES],
    loop_start: f64,
    loop_end: f64,
    loop_beats: f64,
    loop_enabled: bool,

    // Separated parts.
    part_gains: Vec<GainRamp>,

    // Equaliser and filter.
    eq: EqSection,

    // A hand on the record.
    hand: Option<Hand>,

    // What is thrown on it.
    effects: Effects,

    // Declick envelope and pending jump.
    fade: FadeState,
    pending: Option<Jump>,

    // Real-time stretcher for key lock.
    stream: Stream,
    stream_at: usize,
    stream_owed: f64,
    stream_need: usize,
    stream_active: bool,
    stream_block: usize,
    in_scratch: Vec<f32>,
    lead_buf: Vec<f32>,
    st_l: Vec<f32>,
    st_r: Vec<f32>,
    stream_out_l: Vec<f32>,
    stream_out_r: Vec<f32>,
    stream_buf_pos: usize,
    stream_buf_len: usize,
}

impl Deck {
    /// A deck for `track`, running at `out_rate` Hz. The output rate may differ from the track's
    /// own rate; playback is resampled to the output rate.
    pub fn new(track: Track, out_rate: u32) -> Self {
        let mut deck = Self::empty(out_rate);
        deck.load(track);
        deck
    }

    /// An empty deck (silent until a track is loaded) at `out_rate` Hz.
    pub fn empty(out_rate: u32) -> Self {
        let rate = out_rate.clamp(1000, 768_000);
        let mut stream = Stream::new(rate);
        let lead = stream.lead();
        stream.reserve(STREAM_BLOCK_MAX);
        let deck = Self {
            rate,
            journal: None,
            journal_deck: 0,
            track: None,
            playing: false,
            pos: 0.0,
            reverse: false,
            slip: false,
            ghost: 0.0,
            pitch_range: PitchRange::Eight,
            pitch_percent: 0.0,
            nudge: 0.0,
            key_lock: false,
            run_ratio: 1.0,
            run_speed: 1.0,
            run_reverse: false,
            run_stream: false,
            cue_point: 0.0,
            memory: [None; MEMORY_CUES],
            loop_start: 0.0,
            loop_end: 0.0,
            loop_beats: 0.0,
            loop_enabled: false,
            part_gains: Vec::new(),
            eq: EqSection::new(rate),
            hand: None,
            effects: Effects::new(rate),
            fade: FadeState::default(),
            pending: None,
            stream,
            stream_at: 0,
            stream_owed: 0.0,
            stream_need: 0,
            stream_active: false,
            stream_block: STREAM_BLOCK_MAX,
            in_scratch: vec![0.0; STREAM_IN_FRAMES * 2],
            lead_buf: vec![0.0; lead * 2],
            st_l: vec![0.0; STREAM_BLOCK_MAX],
            st_r: vec![0.0; STREAM_BLOCK_MAX],
            stream_out_l: vec![0.0; STREAM_BLOCK_MAX],
            stream_out_r: vec![0.0; STREAM_BLOCK_MAX],
            stream_buf_pos: 0,
            stream_buf_len: 0,
        };
        deck
    }

    /// Loads a track and returns the deck to its starting state (paused at frame 0, controls
    /// neutral). Loading is setup, not an action: it is never recorded in a [`crate::Take`].
    pub fn load(&mut self, track: Track) {
        let count = track.parts.len().min(crate::MAX_PARTS);
        self.part_gains = vec![GainRamp::new(1.0); count];
        self.track = Some(track);
        self.playing = false;
        self.pos = 0.0;
        self.reverse = false;
        self.slip = false;
        self.ghost = 0.0;
        self.pitch_range = PitchRange::Eight;
        self.pitch_percent = 0.0;
        self.nudge = 0.0;
        self.key_lock = false;
        self.run_ratio = 1.0;
        self.run_speed = 1.0;
        self.run_reverse = false;
        self.run_stream = false;
        self.cue_point = 0.0;
        self.memory = [None; MEMORY_CUES];
        self.loop_start = 0.0;
        self.loop_end = 0.0;
        self.loop_beats = 0.0;
        self.loop_enabled = false;
        self.eq = EqSection::new(self.rate);
        self.fade.reset();
        self.pending = None;
        self.stream_active = false;
        self.stream_buf_pos = 0;
        self.stream_buf_len = 0;
        self.stream.reset();
    }

    /// Takes the record of `with`, with its parts, and gives its own for it. Nothing else changes, so a record that plays
    /// goes on without a seam if both sound the same.
    pub(crate) fn swap_record(&mut self, with: &mut Deck) -> bool {
        if self.frames() == 0 || self.frames() != with.frames() || self.track.as_ref().map(|t| t.rate) != with.track.as_ref().map(|t| t.rate) {
            return false;
        }
        std::mem::swap(&mut self.track, &mut with.track);
        std::mem::swap(&mut self.part_gains, &mut with.part_gains);
        true
    }

    /// The loaded track, if any.
    pub fn track(&self) -> Option<&Track> {
        self.track.as_ref()
    }

    /// Number of frames of the loaded track (0 when empty).
    pub fn frames(&self) -> usize {
        self.track.as_ref().map_or(0, |t| t.frames())
    }

    /// The output rate of the deck, in Hz.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Attaches the mixer's journal so direct calls are recorded in a Take in call order.
    pub(crate) fn attach_journal(&mut self, deck: u8, journal: Arc<CommandQueue>) {
        self.journal = Some(journal);
        self.journal_deck = deck;
    }

    #[inline]
    fn note(&self, command: DeckCommand) {
        if let Some(journal) = &self.journal {
            let _ = journal.push(Command::Deck { deck: self.journal_deck, command });
        }
    }

    // ---------------------------------------------------------------------------------------
    // Transport
    // ---------------------------------------------------------------------------------------

    /// Starts playing from the current playhead. Playing from pause is sample-exact: no fade-in,
    /// so a deck with pitch 0 and a centred EQ is bit-transparent from the first sample.
    pub fn play(&mut self) {
        self.play_internal();
        self.note(DeckCommand::Play);
    }

    fn play_internal(&mut self) {
        if self.playing || self.track.is_none() {
            return;
        }
        let frames = self.frames() as f64;
        if self.reverse {
            if self.pos < 0.0 {
                self.pos = (frames - 1.0).max(0.0);
            }
            if self.pos >= frames && frames > 0.0 {
                self.pos = frames - 1.0;
            }
        } else if self.pos >= frames {
            self.pos = 0.0;
        }
        self.playing = true;
        self.fade.reset();
        self.pending = None;
        self.sync_run_from_target();
    }

    /// Stops at once, keeping the playhead where it is.
    pub fn pause(&mut self) {
        self.pause_internal();
        self.note(DeckCommand::Pause);
    }

    fn pause_internal(&mut self) {
        self.playing = false;
        self.fade.reset();
        self.pending = None;
        self.stream_active = false;
        self.stream_buf_pos = 0;
        self.stream_buf_len = 0;
    }

    /// Plays when paused, pauses when playing.
    pub fn toggle_play(&mut self) {
        if self.playing {
            self.pause_internal();
        } else {
            self.play_internal();
        }
        self.note(DeckCommand::TogglePlay);
    }

    /// True while the deck is playing.
    pub fn is_playing(&self) -> bool {
        self.playing
    }

    /// The classic cue button: while playing, fade out, go back to the main cue point and pause;
    /// while paused, start playing at the main cue point.
    pub fn cue(&mut self) {
        self.cue_internal();
        self.note(DeckCommand::Cue);
    }

    fn cue_internal(&mut self) {
        let target = self.clamp_pos(self.cue_point);
        if self.playing {
            if self.fade.out_left == 0 {
                self.start_fade_out(self.jump_fade_frames());
            }
            self.fade.in_left = 0;
            self.fade.in_total = 0;
            self.fade.in_idx = 0;
            self.pending = Some(Jump::PauseAt(target));
        } else {
            self.pos = target;
            self.play_internal();
        }
    }

    /// Sets the main cue point at the current playhead.
    pub fn set_cue_point(&mut self) {
        self.set_cue_point_internal(self.pos);
        self.note(DeckCommand::SetCuePoint);
    }

    /// Sets the main cue point at `frame` (at the track's sample rate).
    pub fn set_cue_point_at(&mut self, frame: f64) {
        let frame = finite_or64(frame, 0.0) as f32 as f64;
        self.set_cue_point_internal(frame);
        self.note(DeckCommand::SetCuePointAt(frame as f32));
    }

    fn set_cue_point_internal(&mut self, frame: f64) {
        self.cue_point = self.clamp_pos(frame);
    }

    /// The main cue point in frames.
    pub fn cue_point(&self) -> f64 {
        self.cue_point
    }

    /// Goes to the main cue point and keeps the play state (declicked while playing).
    pub fn jump_to_cue(&mut self) {
        self.seek_frame_internal(self.clamp_pos(self.cue_point));
        self.note(DeckCommand::JumpToCue);
    }

    /// Stores the current playhead in memory cue `slot` (0..8). Returns `false` for a bad slot.
    pub fn set_memory_cue(&mut self, slot: usize) -> bool {
        let ok = self.set_memory_cue_internal(slot);
        if ok {
            self.note(DeckCommand::SetMemoryCue(slot as u8));
        }
        ok
    }

    fn set_memory_cue_internal(&mut self, slot: usize) -> bool {
        if slot >= MEMORY_CUES {
            return false;
        }
        self.memory[slot] = Some(self.clamp_pos(self.pos));
        true
    }

    /// Forgets memory cue `slot`.
    pub fn clear_memory_cue(&mut self, slot: usize) -> bool {
        let ok = slot < MEMORY_CUES;
        if ok {
            self.memory[slot] = None;
            self.note(DeckCommand::ClearMemoryCue(slot as u8));
        }
        ok
    }

    /// The frame stored in memory cue `slot`, if any.
    pub fn memory_cue(&self, slot: usize) -> Option<f64> {
        self.memory.get(slot).copied().flatten()
    }

    /// Goes to memory cue `slot` and keeps the play state. Returns `false` for an empty slot.
    pub fn jump_to_memory_cue(&mut self, slot: usize) -> bool {
        match self.memory_cue(slot) {
            Some(frame) => {
                self.seek_frame_internal(frame);
                self.note(DeckCommand::JumpToMemoryCue(slot as u8));
                true
            }
            None => false,
        }
    }

    /// Goes to memory cue `slot` and plays. Returns `false` for an empty slot.
    pub fn hot_cue(&mut self, slot: usize) -> bool {
        match self.memory_cue(slot) {
            Some(_) => {
                self.hot_cue_internal(slot);
                self.note(DeckCommand::HotCue(slot as u8));
                true
            }
            None => false,
        }
    }

    fn hot_cue_internal(&mut self, slot: usize) {
        let Some(frame) = self.memory_cue(slot) else { return };
        if self.playing {
            self.seek_frame_internal(frame);
        } else {
            self.pos = self.clamp_pos(frame);
            self.play_internal();
        }
    }

    /// Moves the playhead to `frame` (at the track's sample rate). While playing the move is
    /// declicked; while paused it is immediate.
    pub fn seek_frame(&mut self, frame: f64) {
        let frame = finite_or64(frame, 0.0) as f32 as f64;
        self.seek_frame_internal(frame);
        self.note(DeckCommand::SeekFrame(frame as f32));
    }

    /// Moves the playhead to `beat` (beat 0 is the grid's first beat).
    pub fn seek_beat(&mut self, beat: f64) {
        let beat = finite_or64(beat, 0.0) as f32 as f64;
        self.seek_beat_internal(beat);
        self.note(DeckCommand::SeekBeat(beat as f32));
    }

    /// Moves the playhead to `seconds` of the track.
    pub fn seek_seconds(&mut self, seconds: f64) {
        let seconds = finite_or64(seconds, 0.0) as f32 as f64;
        self.seek_seconds_internal(seconds);
        self.note(DeckCommand::SeekSeconds(seconds as f32));
    }

    fn seek_beat_internal(&mut self, beat: f64) {
        let frame = self.beat_to_frame(beat);
        self.seek_frame_internal(frame);
    }

    fn seek_seconds_internal(&mut self, seconds: f64) {
        let frame = seconds * self.track_rate() as f64;
        self.seek_frame_internal(frame);
    }

    fn seek_frame_internal(&mut self, frame: f64) {
        let target = self.clamp_pos(frame);
        if self.playing {
            if self.fade.out_left == 0 {
                self.start_fade_out(self.jump_fade_frames());
            }
            self.pending = Some(Jump::Pos(target));
        } else {
            self.pos = target;
            self.stream_active = false;
            self.stream_buf_pos = 0;
            self.stream_buf_len = 0;
        }
    }

    /// Jumps forward (positive) or backward (negative) by `beats` beats. While a loop is on the
    /// target stays inside the loop.
    pub fn beat_jump(&mut self, beats: f64) {
        let beats = finite_or64(beats, 0.0) as f32 as f64;
        self.beat_jump_internal(beats);
        self.note(DeckCommand::BeatJump(beats as f32));
    }

    fn beat_jump_internal(&mut self, beats: f64) {
        if self.track.is_none() {
            return;
        }
        let beats = finite_or64(beats, 0.0);
        let mut target = self.pos + beats * self.beat_frames();
        let frames = self.frames() as f64;
        if self.loop_enabled && self.loop_end > self.loop_start {
            let len = self.loop_end - self.loop_start;
            let rel = (target - self.loop_start).rem_euclid(len);
            target = self.loop_start + rel;
        }
        let target = target.clamp(0.0, frames.max(0.0));
        self.seek_frame_internal(target);
    }

    // ---------------------------------------------------------------------------------------
    // Loops
    // ---------------------------------------------------------------------------------------

    /// Marks the loop start at the current playhead (and leaves the loop off until `loop_out`).
    pub fn loop_in(&mut self) {
        self.loop_in_internal();
        self.note(DeckCommand::LoopIn);
    }

    fn loop_in_internal(&mut self) {
        let p = self.clamp_pos(self.pos);
        self.loop_start = p;
        self.loop_end = p;
        self.loop_beats = 0.0;
        self.loop_enabled = false;
        if self.pending == Some(Jump::Loop) {
            self.pending = None;
        }
    }

    /// Marks the loop end at the current playhead and turns the loop on. The loop must be between
    /// 1/8 and 32 beats long; a shorter or longer span is refused and returns `false`.
    pub fn loop_out(&mut self) -> bool {
        let ok = self.loop_out_internal();
        if ok {
            self.note(DeckCommand::LoopOut);
        }
        ok
    }

    fn loop_out_internal(&mut self) -> bool {
        if self.track.is_none() {
            return false;
        }
        let end = self.clamp_pos(self.pos);
        let beat_frames = self.beat_frames();
        if end <= self.loop_start || beat_frames <= 0.0 {
            return false;
        }
        let mut beats = (end - self.loop_start) / beat_frames;
        if beats > MAX_LOOP_BEATS {
            beats = MAX_LOOP_BEATS;
            self.loop_end = (self.loop_start + beats * beat_frames).min(self.frames() as f64);
        } else {
            self.loop_end = end;
        }
        if beats < MIN_LOOP_BEATS || self.loop_end <= self.loop_start {
            return false;
        }
        self.loop_beats = beats;
        self.loop_enabled = true;
        self.after_loop_change();
        true
    }

    /// Starts a loop of `beats` beats at the current playhead and turns it on. Values outside
    /// 1/8..32 beats are refused (`false`).
    pub fn loop_set(&mut self, beats: f64) -> bool {
        let beats = finite_or64(beats, 0.0) as f32 as f64;
        let ok = self.loop_set_internal(beats);
        if ok {
            self.note(DeckCommand::LoopSet(beats as f32));
        }
        ok
    }

    fn loop_set_internal(&mut self, beats: f64) -> bool {
        if self.track.is_none() || !(MIN_LOOP_BEATS..=MAX_LOOP_BEATS).contains(&beats) {
            return false;
        }
        let beat_frames = self.beat_frames();
        let start = self.clamp_pos(self.pos);
        let end = (start + beats * beat_frames).min(self.frames() as f64);
        if end <= start {
            return false;
        }
        self.loop_start = start;
        self.loop_end = end;
        self.loop_beats = beats;
        self.loop_enabled = true;
        self.after_loop_change();
        true
    }

    /// Changes the current loop's length to `beats` beats, keeping its start. The loop must already
    /// exist; values outside 1/8..32 beats are refused.
    pub fn set_loop_length(&mut self, beats: f64) -> bool {
        let beats = finite_or64(beats, 0.0) as f32 as f64;
        let ok = self.loop_length_internal(beats);
        if ok {
            self.note(DeckCommand::LoopLength(beats as f32));
        }
        ok
    }

    fn loop_length_internal(&mut self, beats: f64) -> bool {
        if self.track.is_none() || !(MIN_LOOP_BEATS..=MAX_LOOP_BEATS).contains(&beats) {
            return false;
        }
        if self.loop_beats <= 0.0 && self.loop_end <= self.loop_start {
            return false;
        }
        let beat_frames = self.beat_frames();
        let end = (self.loop_start + beats * beat_frames).min(self.frames() as f64);
        if end <= self.loop_start {
            return false;
        }
        self.loop_end = end;
        self.loop_beats = beats;
        self.after_loop_change();
        true
    }

    /// Doubles the current loop length (up to 32 beats). Returns `false` when there is no loop or
    /// it is already 32 beats.
    pub fn loop_double(&mut self) -> bool {
        let ok = self.loop_double_internal();
        if ok {
            self.note(DeckCommand::LoopDouble);
        }
        ok
    }

    fn loop_double_internal(&mut self) -> bool {
        if self.loop_beats <= 0.0 || self.loop_beats >= MAX_LOOP_BEATS {
            return false;
        }
        let next = (self.loop_beats * 2.0).min(MAX_LOOP_BEATS);
        self.loop_length_internal(next)
    }

    /// Halves the current loop length (down to 1/8 beat). Returns `false` when there is no loop or
    /// it is already 1/8 beat.
    pub fn loop_halve(&mut self) -> bool {
        let ok = self.loop_halve_internal();
        if ok {
            self.note(DeckCommand::LoopHalve);
        }
        ok
    }

    fn loop_halve_internal(&mut self) -> bool {
        if self.loop_beats <= MIN_LOOP_BEATS {
            return false;
        }
        let next = (self.loop_beats / 2.0).max(MIN_LOOP_BEATS);
        self.loop_length_internal(next)
    }

    /// Turns the loop off. With slip on, the playhead returns to the slip ghost (and slip stays on).
    pub fn loop_off(&mut self) {
        self.loop_off_internal();
        self.note(DeckCommand::LoopOff);
    }

    fn loop_off_internal(&mut self) {
        let was_enabled = self.loop_enabled;
        self.loop_enabled = false;
        if self.pending == Some(Jump::Loop) {
            self.pending = None;
        }
        if was_enabled && self.slip {
            if self.playing {
                self.pending = Some(Jump::Ghost);
                if self.fade.out_left == 0 {
                    self.start_fade_out(self.jump_fade_frames());
                }
            } else {
                self.pos = self.clamp_pos(self.ghost);
            }
        }
    }

    /// Turns the loop on or off. Turning it on with a valid loop at or past its end wraps into the
    /// loop right away.
    pub fn set_loop_enabled(&mut self, enabled: bool) {
        self.set_loop_enabled_internal(enabled);
        self.note(DeckCommand::LoopOn(enabled));
    }

    fn set_loop_enabled_internal(&mut self, enabled: bool) {
        if !enabled {
            self.loop_off_internal();
            return;
        }
        if self.loop_end > self.loop_start && self.loop_beats > 0.0 {
            self.loop_enabled = true;
            self.after_loop_change();
        }
    }

    /// Called after loop bounds changed: if the playhead is at or past the loop edge, wrap now.
    fn after_loop_change(&mut self) {
        if !self.loop_enabled || self.loop_end <= self.loop_start {
            return;
        }
        let speed = self.run_speed;
        if speed > 0.0 {
            if self.pos >= self.loop_end {
                self.pending = Some(Jump::Loop);
                if self.playing && self.fade.out_left == 0 {
                    self.start_fade_out(self.jump_fade_frames());
                }
            }
        } else if speed < 0.0 && self.pos <= self.loop_start {
            self.pending = Some(Jump::Loop);
            if self.playing && self.fade.out_left == 0 {
                self.start_fade_out(self.jump_fade_frames());
            }
        }
    }

    /// True while the loop is on.
    pub fn loop_enabled(&self) -> bool {
        self.loop_enabled
    }

    /// The current loop length in beats (0 when no loop exists).
    pub fn loop_beats(&self) -> f64 {
        self.loop_beats
    }

    /// The loop start and end frames, when a loop exists.
    pub fn loop_range(&self) -> Option<(f64, f64)> {
        if self.loop_end > self.loop_start { Some((self.loop_start, self.loop_end)) } else { None }
    }

    // ---------------------------------------------------------------------------------------
    // Slip, reverse, pitch, nudge
    // ---------------------------------------------------------------------------------------

    /// Turns slip mode on or off. Turning it off jumps back to the ghost playhead (declicked).
    pub fn set_slip(&mut self, on: bool) {
        self.set_slip_internal(on);
        self.note(DeckCommand::Slip(on));
    }

    fn set_slip_internal(&mut self, on: bool) {
        if on == self.slip {
            return;
        }
        if on {
            self.slip = true;
            self.ghost = self.clamp_pos(self.pos);
        } else if self.playing {
            self.pending = Some(Jump::GhostOff);
            if self.fade.out_left == 0 {
                self.start_fade_out(self.jump_fade_frames());
            }
        } else {
            self.slip = false;
            self.pos = self.clamp_pos(self.ghost);
        }
    }

    /// True while slip mode is on.
    pub fn slip(&self) -> bool {
        self.slip
    }

    /// Releases slip: the playhead returns to where the unmodified timeline would be.
    pub fn release_slip(&mut self) {
        self.release_slip_internal();
        self.note(DeckCommand::ReleaseSlip);
    }

    fn release_slip_internal(&mut self) {
        if !self.slip {
            return;
        }
        if self.playing {
            self.pending = Some(Jump::GhostOff);
            if self.fade.out_left == 0 {
                self.start_fade_out(self.jump_fade_frames());
            }
        } else {
            self.slip = false;
            self.pos = self.clamp_pos(self.ghost);
        }
    }

    /// Turns reverse playback on or off. Changing direction while playing is declicked. Key lock
    /// preserves the pitch on forward playback only; reverse plays at the pitch-fader speed like a
    /// record turned backwards.
    pub fn set_reverse(&mut self, on: bool) {
        self.set_reverse_internal(on);
        self.note(DeckCommand::Reverse(on));
    }

    fn set_reverse_internal(&mut self, on: bool) {
        if on == self.reverse {
            return;
        }
        if !self.playing {
            self.reverse = on;
            if on {
                let frames = self.frames() as f64;
                if frames > 0.0 && self.pos >= frames {
                    self.pos = frames - 1.0;
                }
                if self.pos < 0.0 {
                    self.pos = 0.0;
                }
            }
            self.run_reverse = on;
            return;
        }
        self.reverse = on;
        self.ensure_run_change();
    }

    /// True while playing backwards.
    pub fn reverse(&self) -> bool {
        self.reverse
    }

    /// Sets the pitch fader in percent, clamped to the current range (`±8`, `±16` or `±50`).
    pub fn set_pitch_percent(&mut self, percent: f32) {
        self.set_pitch_percent_internal(percent);
        self.note(DeckCommand::PitchPercent(percent));
    }

    fn set_pitch_percent_internal(&mut self, percent: f32) {
        let range = self.pitch_range.percent();
        let p = finite_or(percent, 0.0) as f64;
        self.pitch_percent = p.clamp(-range, range);
        self.after_pitch_change();
    }

    /// The pitch fader in percent.
    pub fn pitch_percent(&self) -> f32 {
        self.pitch_percent as f32
    }

    /// Selects the pitch-fader range (`±8`, `±16` or `±50` %), clamping the current value.
    pub fn set_pitch_range(&mut self, range: PitchRange) {
        self.set_pitch_range_internal(range);
        self.note(DeckCommand::PitchRange(range));
    }

    fn set_pitch_range_internal(&mut self, range: PitchRange) {
        self.pitch_range = range;
        let allowed = range.percent();
        if self.pitch_percent.abs() > allowed {
            self.pitch_percent = self.pitch_percent.clamp(-allowed, allowed);
        }
        self.after_pitch_change();
    }

    /// The pitch-fader range.
    pub fn pitch_range(&self) -> PitchRange {
        self.pitch_range
    }

    /// Turns key lock on or off. With key lock on and a tempo away from 1.0 the deck plays through
    /// a real-time stretcher, so the pitch stays where it is while the tempo follows the fader.
    pub fn set_key_lock(&mut self, on: bool) {
        self.set_key_lock_internal(on);
        self.note(DeckCommand::KeyLock(on));
    }

    fn set_key_lock_internal(&mut self, on: bool) {
        if on == self.key_lock {
            return;
        }
        self.key_lock = on;
        self.after_pitch_change();
    }

    /// True while key lock is on.
    pub fn key_lock(&self) -> bool {
        self.key_lock
    }

    /// Temporary tempo offset while held: `-1..1`, where ±1 is ±2 % faster or slower.
    pub fn nudge(&mut self, amount: f32) {
        self.nudge_internal(amount);
        self.note(DeckCommand::Nudge(amount));
    }

    /// Stops nudging (the same as `nudge(0.0)`).
    pub fn nudge_stop(&mut self) {
        self.nudge(0.0);
    }

    fn nudge_internal(&mut self, amount: f32) {
        self.nudge = clamp_finite(amount, -1.0, 1.0, 0.0) as f64;
        self.after_pitch_change();
    }

    /// The current nudge amount, -1..1.
    pub fn nudge_amount(&self) -> f32 {
        self.nudge as f32
    }

    /// The tempo multiplier set by the pitch fader and the nudge (1.0 = no change).
    pub fn tempo_ratio(&self) -> f64 {
        self.target_ratio()
    }

    fn target_ratio(&self) -> f64 {
        (1.0 + self.pitch_percent / 100.0) * (1.0 + self.nudge * NUDGE_SPAN)
    }

    fn track_rate(&self) -> u32 {
        self.track.as_ref().map_or(self.rate, |t| t.rate.max(1))
    }

    fn base_rate_ratio(&self) -> f64 {
        self.track_rate() as f64 / self.rate.max(1) as f64
    }

    /// Source frames per output frame (positive; direction is `reverse`).
    fn target_speed(&self) -> f64 {
        self.target_ratio() * self.base_rate_ratio()
    }

    fn target_stream(&self) -> bool {
        self.track.is_some() && self.key_lock && !self.reverse && self.target_speed() != 1.0
    }

    fn after_pitch_change(&mut self) {
        if !self.playing {
            return;
        }
        let target_stream = self.target_stream();
        let need_restart = self.reverse != self.run_reverse
            || target_stream != self.run_stream
            || (target_stream
                && ((self.target_speed() - self.run_speed.abs()).abs() > 1.0e-15 || self.run_speed < 0.0));
        if need_restart {
            self.ensure_run_change();
        } else if !target_stream {
            // Direct playback: a speed change is just a new step, the position stays continuous.
            let ratio = self.target_ratio();
            let speed = self.target_speed();
            self.run_ratio = ratio;
            self.run_speed = if self.reverse { -speed } else { speed };
            self.run_reverse = self.reverse;
            self.run_stream = false;
        }
    }

    fn ensure_run_change(&mut self) {
        if self.pending.is_none() {
            self.pending = Some(Jump::Here);
        }
        if self.fade.out_left == 0 {
            self.start_fade_out(self.jump_fade_frames());
        }
    }

    /// Recomputes the running state from the controls and starts the stretcher when needed.
    fn sync_run_from_target(&mut self) {
        let ratio = self.target_ratio();
        let speed = self.target_speed();
        self.run_ratio = ratio;
        self.run_reverse = self.reverse;
        self.run_speed = if self.reverse { -speed } else { speed };
        self.run_stream = self.target_stream();
        self.stream_active = false;
        self.stream_buf_pos = 0;
        self.stream_buf_len = 0;
        if self.run_stream && self.playing {
            self.start_stream_warm();
        }
    }

    // ---------------------------------------------------------------------------------------
    // Parts, equaliser, filter
    // ---------------------------------------------------------------------------------------

    /// Number of separated parts the loaded track has (at most [`crate::MAX_PARTS`]).
    pub fn part_count(&self) -> usize {
        self.part_gains.len()
    }

    /// Sets a separated part's gain (linear, 0..2) with a 5 ms linear ramp. Returns `false` when
    /// the track has no such part.
    pub fn set_part_gain(&mut self, part: usize, gain: f32) -> bool {
        if part >= self.part_gains.len() || part >= crate::MAX_PARTS {
            return false;
        }
        let ok = self.set_part_gain_internal(part as u8, gain);
        if ok {
            self.note(DeckCommand::PartGain { part: part as u8, gain });
        }
        ok
    }

    fn set_part_gain_internal(&mut self, part: u8, gain: f32) -> bool {
        let index = part as usize;
        if index >= self.part_gains.len() {
            return false;
        }
        let frames = (GAIN_RAMP_MS / 1000.0 * self.rate.max(1) as f64).round().max(1.0) as u32;
        let value = clamp_finite(gain, 0.0, 2.0, 1.0);
        self.part_gains[index].set_target(value, frames);
        true
    }

    /// The target gain of a separated part (1.0 when there is no such part).
    pub fn part_gain(&self, part: usize) -> f32 {
        self.part_gains.get(part).map_or(1.0, |r| r.target())
    }

    /// Mutes or unmutes a separated part (gain 0 with a 5 ms ramp, then back to 1).
    pub fn set_part_muted(&mut self, part: usize, muted: bool) -> bool {
        self.set_part_gain(part, if muted { 0.0 } else { 1.0 })
    }

    fn parts_active(&self) -> bool {
        !self.part_gains.is_empty()
            && self.part_gains.iter().any(|r| r.current() != 1.0 || r.target() != 1.0 || !r.is_settled())
    }

    /// Sets an equaliser band's gain in dB, clamped to -26..+12 dB.
    pub fn set_eq_gain(&mut self, band: EqBand, db: f32) {
        self.eq.set_gain_db(band, db);
        self.note(DeckCommand::EqGain { band, db });
    }

    /// A band's gain setting in dB (before any kill override).
    pub fn eq_gain(&self, band: EqBand) -> f32 {
        self.eq.gain_db(band)
    }

    /// Turns a band's kill switch on (effective gain -80 dB) or off.
    pub fn set_eq_kill(&mut self, band: EqBand, kill: bool) {
        self.eq.set_kill(band, kill);
        self.note(DeckCommand::EqKill { band, on: kill });
    }

    /// True while a band is killed.
    pub fn eq_killed(&self, band: EqBand) -> bool {
        self.eq.killed(band)
    }

    /// Returns every equaliser band to 0 dB and kill off.
    pub fn reset_eq(&mut self) {
        self.eq.neutral();
        self.note(DeckCommand::ResetEq);
    }

    /// Selects the filter kind (`Off`, `LowPass` or `HighPass`) and its cutoff in Hz.
    pub fn set_filter(&mut self, kind: FilterKind, cutoff_hz: f32) {
        self.eq.set_filter_kind(kind);
        self.eq.set_filter_cutoff(cutoff_hz);
        self.note(DeckCommand::FilterKind(kind));
        self.note(DeckCommand::FilterCutoff(cutoff_hz));
    }

    /// Selects the filter kind, keeping the cutoff.
    pub fn set_filter_kind(&mut self, kind: FilterKind) {
        self.eq.set_filter_kind(kind);
        self.note(DeckCommand::FilterKind(kind));
    }

    /// The filter kind.
    pub fn filter_kind(&self) -> FilterKind {
        self.eq.filter_kind()
    }

    /// Sets the filter cutoff in Hz (clamped to 20..20000).
    pub fn set_filter_cutoff(&mut self, cutoff_hz: f32) {
        self.eq.set_filter_cutoff(cutoff_hz);
        self.note(DeckCommand::FilterCutoff(cutoff_hz));
    }

    /// The filter cutoff in Hz.
    pub fn filter_cutoff(&self) -> f32 {
        self.eq.filter_cutoff()
    }

    /// Sets the filter resonance (0.3..12).
    pub fn set_filter_q(&mut self, q: f32) {
        self.eq.set_filter_q(q);
        self.note(DeckCommand::FilterQ(q));
    }

    /// The filter resonance.
    pub fn filter_q(&self) -> f32 {
        self.eq.filter_q()
    }

    // ---------------------------------------------------------------------------------------
    // Position and derived musical values
    // ---------------------------------------------------------------------------------------

    /// The playhead in frames at the track's sample rate.
    pub fn position(&self) -> f64 {
        self.pos
    }

    /// The playhead in seconds of the track.
    pub fn position_seconds(&self) -> f64 {
        self.pos / self.track_rate() as f64
    }

    /// The playhead in beats (fractional; beat 0 is the grid's first beat).
    pub fn beat_position(&self) -> f64 {
        match &self.track {
            Some(track) => track.grid.frame_to_beat(self.pos, track.rate),
            None => 0.0,
        }
    }

    /// The beat phase in `[0, 1)` (0 exactly on a beat).
    pub fn beat_phase(&self) -> f64 {
        self.beat_position().rem_euclid(1.0)
    }

    /// The beat grid's tempo, before the pitch fader, in BPM (0 when empty).
    pub fn base_bpm(&self) -> f64 {
        match &self.track {
            Some(track) => track.grid.sanitized().bpm,
            None => 0.0,
        }
    }

    /// The tempo actually playing, in BPM (grid tempo times the pitch ratio and nudge).
    pub fn effective_bpm(&self) -> f64 {
        self.base_bpm() * self.target_ratio()
    }

    /// Frames per beat at the track's rate (using the sanitised grid).
    pub fn beat_frames(&self) -> f64 {
        match &self.track {
            Some(track) => track.grid.beat_frames(track.rate),
            None => 0.0,
        }
    }

    fn beat_to_frame(&self, beat: f64) -> f64 {
        match &self.track {
            Some(track) => track.grid.beat_to_frame(beat, track.rate),
            None => 0.0,
        }
    }

    fn clamp_pos(&self, frame: f64) -> f64 {
        let frames = self.frames() as f64;
        if frames <= 0.0 { 0.0 } else { finite_or64(frame, 0.0).clamp(0.0, frames) }
    }

    /// Phase error of this deck against `master`, in seconds (positive = this deck is ahead).
    pub fn phase_error_seconds(&self, master: &Deck) -> f64 {
        if self.track.is_none() || master.track.is_none() {
            return 0.0;
        }
        let mut delta = self.beat_position() - master.beat_position() * self.beats_to_one_of(master);
        delta -= delta.round();
        let bpm = self.effective_bpm();
        if bpm <= 0.0 { 0.0 } else { delta * 60.0 / bpm }
    }

    /// How many beats of this deck go by with one of `master`: 1, or a half, 2 and so on between a slow record and one
    /// twice as fast.
    pub fn beats_to_one_of(&self, master: &Deck) -> f64 {
        let share = self.effective_bpm() / master.effective_bpm();
        if share.is_finite() && share > 0.0 { share.log2().round().exp2() } else { 1.0 }
    }

    /// Aligns this deck's beat phase to `phase` (in `[0, 1)`) with one jump. Used by the mixer's
    /// sync; the jump is compensated for the declick fade so the phase lands exact at the jump.
    pub(crate) fn align_phase_to(&mut self, phase: f64) -> bool {
        if self.track.is_none() {
            return false;
        }
        let my_phase = self.beat_phase();
        let mut delta = finite_or64(phase, 0.0) - my_phase;
        delta -= delta.round();
        let beat = self.beat_frames();
        let frames = self.frames() as f64;
        let mut target = self.pos + delta * beat;
        // A whole beat is the same phase: if the nearest phase match lies before the start (or
        // after the end), take the next one inside the track.
        if beat > 0.0 {
            if target < 0.0 {
                target += beat * (-target / beat).ceil();
            }
            if target > frames {
                target -= beat * ((target - frames) / beat).ceil();
            }
        }
        let target = self.clamp_pos(target);
        if self.playing {
            let w = if self.fade.out_left > 0 { self.fade.out_left } else { self.jump_fade_frames() } as f64;
            let signed_speed = if self.reverse { -self.target_speed() } else { self.target_speed() };
            self.pending = Some(Jump::Pos(target + w * signed_speed));
            if self.fade.out_left == 0 {
                self.start_fade_out(self.jump_fade_frames());
            }
        } else {
            self.pos = target;
            self.stream_active = false;
            self.stream_buf_pos = 0;
            self.stream_buf_len = 0;
        }
        true
    }

    /// Sets the pitch fader so the deck's tempo matches `ratio` (used by the mixer's sync).
    /// Returns `true` when the deck can reach it inside its pitch range.
    pub(crate) fn set_tempo_ratio(&mut self, ratio: f64) -> bool {
        if !ratio.is_finite() || ratio <= 0.0 {
            return false;
        }
        let percent = (ratio - 1.0) * 100.0;
        let allowed = self.pitch_range.percent();
        let reached = percent.abs() <= allowed + 1.0e-9;
        self.pitch_percent = percent.clamp(-allowed, allowed);
        self.after_pitch_change();
        reached
    }

    /// Applies a command from the queue or from a Take replay. Never logs and never allocates.
    pub(crate) fn apply_command(&mut self, command: DeckCommand) {
        use DeckCommand::*;
        match command {
            Play => self.play_internal(),
            Pause => self.pause_internal(),
            TogglePlay => {
                if self.playing {
                    self.pause_internal();
                } else {
                    self.play_internal();
                }
            }
            Cue => self.cue_internal(),
            SetCuePoint => self.set_cue_point_internal(self.pos),
            SetCuePointAt(frame) => self.set_cue_point_internal(frame as f64),
            JumpToCue => {
                let target = self.clamp_pos(self.cue_point);
                self.seek_frame_internal(target);
            }
            SetMemoryCue(slot) => {
                self.set_memory_cue_internal(slot as usize);
            }
            ClearMemoryCue(slot) => {
                let slot = slot as usize;
                if slot < MEMORY_CUES {
                    self.memory[slot] = None;
                }
            }
            JumpToMemoryCue(slot) => {
                if let Some(frame) = self.memory_cue(slot as usize) {
                    self.seek_frame_internal(frame);
                }
            }
            HotCue(slot) => self.hot_cue_internal(slot as usize),
            LoopIn => self.loop_in_internal(),
            LoopOut => {
                self.loop_out_internal();
            }
            LoopSet(beats) => {
                self.loop_set_internal(beats as f64);
            }
            LoopLength(beats) => {
                self.loop_length_internal(beats as f64);
            }
            LoopOn(on) => self.set_loop_enabled_internal(on),
            LoopDouble => {
                self.loop_double_internal();
            }
            LoopHalve => {
                self.loop_halve_internal();
            }
            LoopOff => self.loop_off_internal(),
            BeatJump(beats) => self.beat_jump_internal(beats as f64),
            Slip(on) => self.set_slip_internal(on),
            ReleaseSlip => self.release_slip_internal(),
            Hold(on) => self.hold_internal(on),
            Effect { which, on } => self.effects.set(which as usize, on),
            Brake => self.run_out(1.0, 0.9),
            SpinBack => self.run_out(-5.5, 0.85),
            Turn(seconds) => self.turn_internal(seconds),
            Nudge(amount) => self.nudge_internal(amount),
            Reverse(on) => self.set_reverse_internal(on),
            PitchPercent(percent) => self.set_pitch_percent_internal(percent),
            PitchRange(range) => self.set_pitch_range_internal(range),
            KeyLock(on) => self.set_key_lock_internal(on),
            PartGain { part, gain } => {
                self.set_part_gain_internal(part, gain);
            }
            EqGain { band, db } => self.eq.set_gain_db(band, db),
            EqKill { band, on } => self.eq.set_kill(band, on),
            ResetEq => self.eq.neutral(),
            FilterKind(kind) => self.eq.set_filter_kind(kind),
            FilterCutoff(hz) => self.eq.set_filter_cutoff(hz),
            FilterQ(q) => self.eq.set_filter_q(q),
            SeekFrame(frame) => self.seek_frame_internal(frame as f64),
            SeekBeat(beat) => self.seek_beat_internal(beat as f64),
            SeekSeconds(seconds) => self.seek_seconds_internal(seconds as f64),
            Reset => self.reset(),
        }
    }

    /// Returns the deck to its starting state, keeping the loaded track and its buffers.
    pub fn reset(&mut self) {
        self.playing = false;
        self.pos = 0.0;
        self.reverse = false;
        self.slip = false;
        self.ghost = 0.0;
        self.pitch_range = PitchRange::Eight;
        self.pitch_percent = 0.0;
        self.nudge = 0.0;
        self.key_lock = false;
        self.run_ratio = 1.0;
        self.run_speed = 1.0;
        self.run_reverse = false;
        self.run_stream = false;
        self.cue_point = 0.0;
        self.memory = [None; MEMORY_CUES];
        self.loop_start = 0.0;
        self.loop_end = 0.0;
        self.loop_beats = 0.0;
        self.loop_enabled = false;
        for ramp in &mut self.part_gains {
            ramp.set_now(1.0);
        }
        self.eq = EqSection::new(self.rate);
        self.fade.reset();
        self.pending = None;
        self.stream_active = false;
        self.stream_buf_pos = 0;
        self.stream_buf_len = 0;
        self.stream.reset();
    }

    // ---------------------------------------------------------------------------------------
    // Audio
    // ---------------------------------------------------------------------------------------

    /// Renders `left.len().min(right.len())` stereo frames into two planar buffers. Never
    /// allocates, never locks, never panics; when paused or empty it writes silence.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let (n, from) = (left.len().min(right.len()), self.beat_position());
        self.process_dry(left, right);
        // They hear a record that stands as silence, and ring on.
        if n > 0 && self.effects.alive() {
            let bpm = self.effective_bpm();
            let (beat, step) = if bpm > 0.0 { (60.0 / bpm, bpm / 60.0 / self.rate.max(1) as f64) } else { (0.5, 0.0) };
            self.effects.process(&mut left[..n], &mut right[..n], beat, from, if self.playing { step } else { 0.0 });
        }
    }

    /// The record without what is thrown on it.
    fn process_dry(&mut self, left: &mut [f32], right: &mut [f32]) {
        let n = left.len().min(right.len());
        if n == 0 {
            return;
        }
        if self.hand.is_some() && self.track.is_some() {
            self.process_held(&mut left[..n], &mut right[..n]);
            return;
        }
        if self.track.is_none() || !self.playing {
            left[..n].fill(0.0);
            right[..n].fill(0.0);
            return;
        }
        let mut done = 0usize;
        while done < n {
            let rem = n - done;
            if self.run_stream && !self.stream_active {
                self.start_stream_warm();
            }
            if self.fade.out_left > 0 {
                let k = rem.min(self.fade.out_left as usize);
                self.process_span(&mut left[done..done + k], &mut right[done..done + k], Phase::Out);
                done += k;
                if self.fade.out_left == 0 {
                    self.apply_pending();
                    if !self.playing {
                        left[done..n].fill(0.0);
                        right[done..n].fill(0.0);
                        break;
                    }
                    let total = self.jump_fade_frames();
                    self.start_fade_in(total);
                }
                continue;
            }
            if self.fade.in_left > 0 {
                let k = rem.min(self.fade.in_left as usize);
                self.process_span(&mut left[done..done + k], &mut right[done..done + k], Phase::In);
                done += k;
                continue;
            }
            if self.pending.is_some() {
                self.start_fade_out(self.jump_fade_frames());
                continue;
            }
            if self.loop_enabled && self.loop_end > self.loop_start {
                let (frames_to, len_out) = self.loop_boundary();
                let fade = self.loop_fade_frames(len_out);
                if frames_to == 0 {
                    self.pending = Some(Jump::Loop);
                    self.start_fade_out(fade);
                    continue;
                }
                if frames_to > fade as usize {
                    let end_frames = self.frames_until_end();
                    if end_frames == 0 {
                        self.stop_at_end();
                        left[done..n].fill(0.0);
                        right[done..n].fill(0.0);
                        break;
                    }
                    let k = rem.min(frames_to - fade as usize).min(end_frames);
                    self.process_span(&mut left[done..done + k], &mut right[done..done + k], Phase::Normal);
                    done += k;
                    continue;
                } else {
                    let total = (frames_to.min(fade as usize)).max(1) as u32;
                    self.pending = Some(Jump::Loop);
                    self.start_fade_out(total);
                    continue;
                }
            }
            let end_frames = self.frames_until_end();
            if end_frames == 0 {
                self.stop_at_end();
                left[done..n].fill(0.0);
                right[done..n].fill(0.0);
                break;
            }
            let k = rem.min(end_frames);
            self.process_span(&mut left[done..done + k], &mut right[done..done + k], Phase::Normal);
            done += k;
        }
        if self.playing && self.fade.idle() && self.pending.is_none() && self.frames_until_end() == 0 {
            self.stop_at_end();
        }
    }

    /// Whether an effect is on.
    pub fn effect(&self, which: usize) -> bool {
        self.effects.is_on(which)
    }

    /// Turns an effect on or off. What rings on rings out, even when the record stands.
    pub fn set_effect(&mut self, which: usize, on: bool) {
        self.note(DeckCommand::Effect { which: which as u8, on });
        self.effects.set(which, on);
    }

    /// The motor is switched off: the record runs slower and slower, and stands within a second.
    pub fn brake(&mut self) {
        self.note(DeckCommand::Brake);
        self.run_out(1.0, 0.9);
    }

    /// The record is thrown back, and stands when it has run out.
    pub fn spin_back(&mut self) {
        self.note(DeckCommand::SpinBack);
        self.run_out(-5.5, 0.85);
    }

    /// Lets go of a record that plays at `times` its speed, to stand after `seconds`.
    fn run_out(&mut self, times: f64, seconds: f64) {
        if self.track.is_none() || !self.playing { return; }
        let spin = times * self.tempo_ratio() * self.track_rate() as f64 * if self.reverse { -1.0 } else { 1.0 };
        self.pending = None;
        self.fade.reset();
        self.hand = Some(Hand { to: self.pos, spin, slow: Some(spin.abs() / seconds) });
    }

    /// Whether a hand lies on the record.
    pub fn held(&self) -> bool {
        self.hand.is_some()
    }

    /// A hand lies on the record, or lets go of it: then it plays on from there, if it played.
    pub fn hold(&mut self, on: bool) {
        self.note(DeckCommand::Hold(on));
        self.hold_internal(on);
    }

    /// The hand turns the record by so many seconds of it.
    pub fn turn(&mut self, seconds: f32) {
        self.note(DeckCommand::Turn(seconds));
        self.turn_internal(seconds);
    }

    fn hold_internal(&mut self, on: bool) {
        // A hand stops a record that runs out as well.
        if on && self.hand.is_some_and(|h| h.slow.is_some()) {
            self.hand = None;
        }
        if self.track.is_none() || on == self.hand.is_some() {
            return;
        }
        if on {
            let way = if self.reverse { -1.0 } else { 1.0 };
            let spin = if self.playing { way * self.tempo_ratio() * self.track_rate() as f64 } else { 0.0 };
            self.hand = Some(Hand { to: self.pos, spin, slow: None });
            self.pending = None;
            self.fade.reset();
        } else {
            self.hand = None;
            // What the stretcher still holds is from before the hand.
            self.stream_active = false;
            if self.playing {
                self.after_pitch_change();
                self.start_fade_in(self.jump_fade_frames());
            }
        }
    }

    fn turn_internal(&mut self, seconds: f32) {
        let (rate, frames) = (self.track_rate() as f64, self.frames() as f64);
        if let Some(hand) = self.hand.as_mut().filter(|h| h.slow.is_none()) {
            hand.to = finite_or64(hand.to + finite_or(seconds, 0.0) as f64 * rate, hand.to).clamp(0.0, frames);
        }
    }

    /// The record under a hand: it follows it like something heavy that is held firmly, forwards and back, and what stands
    /// still is not heard.
    fn process_held(&mut self, left: &mut [f32], right: &mut [f32]) {
        let Some(mut hand) = self.hand else { return };
        let (dt, frames, own) = (1.0 / self.rate.max(1) as f64, self.frames(), self.track_rate() as f64);
        let use_parts = self.parts_active();
        let (mut pos, mut over) = (self.pos, false);
        if let Some(track) = &self.track {
            let count = if use_parts { self.part_gains.len().min(track.parts.len()) } else { 0 };
            for (l, r) in left.iter_mut().zip(right.iter_mut()) {
                match hand.slow {
                    Some(slow) => {
                        let left = hand.spin.abs() - slow * dt;
                        if left <= 0.0 || pos <= 0.0 && hand.spin < 0.0 { over = true; hand.spin = 0.0; }
                        else { hand.spin = left.copysign(hand.spin); }
                    }
                    None => hand.spin += (GRIP * GRIP * (hand.to - pos) - 2.0 * GRIP * hand.spin) * dt,
                }
                pos = (pos + hand.spin * dt).clamp(0.0, frames as f64);
                let (mut a, mut b) = (0.0f32, 0.0f32);
                if use_parts {
                    for p in 0..count {
                        let g = self.part_gains[p].next();
                        let part = &track.parts[p];
                        let long = part[0].len().min(part[1].len());
                        a += read_channel(part, 0, pos, long) * g;
                        b += read_channel(part, 1, pos, long) * g;
                    }
                } else {
                    a = read_channel(&track.audio, 0, pos, frames);
                    b = read_channel(&track.audio, 1, pos, frames);
                }
                let loud = (hand.spin.abs() / (0.06 * own)).min(1.0) as f32;
                (*l, *r) = (sample_or_zero(a * loud), sample_or_zero(b * loud));
            }
        }
        self.pos = pos;
        self.hand = Some(hand);
        if over {
            // It stands, like one that was paused.
            self.hand = None;
            self.pause_internal();
        }
        if self.eq.is_active() {
            for (l, r) in left.iter_mut().zip(right.iter_mut()) { (*l, *r) = self.eq.process(*l, *r); }
        }
    }

    /// Renders interleaved stereo frames (`L, R, L, R, ...`). A trailing odd sample is set to zero.
    pub fn process_interleaved(&mut self, out: &mut [f32]) {
        let frames = out.len() / 2;
        if frames == 0 {
            if let Some(last) = out.last_mut() {
                *last = 0.0;
            }
            return;
        }
        // Split into two planar scratch halves without allocating by processing in place in small
        // pieces: read the input buffer through a temporary local array of fixed size.
        const PIECE: usize = 512;
        let mut l = [0.0f32; PIECE];
        let mut r = [0.0f32; PIECE];
        let mut done = 0usize;
        while done < frames {
            let n = (frames - done).min(PIECE);
            // Use the output's own storage as the planar source? Simpler: process then interleave
            // into a local copy. The local arrays hold the mono sides.
            self.process(&mut l[..n], &mut r[..n]);
            for i in 0..n {
                out[(done + i) * 2] = l[i];
                out[(done + i) * 2 + 1] = r[i];
            }
            done += n;
        }
        if out.len() % 2 == 1 {
            if let Some(last) = out.last_mut() {
                *last = 0.0;
            }
        }
    }

    fn jump_fade_frames(&self) -> u32 {
        (DECLICK_MS / 1000.0 * self.rate.max(1) as f64).round().max(2.0) as u32
    }

    fn loop_fade_frames(&self, loop_len_out: f64) -> u32 {
        let base = (LOOP_FADE_MS / 1000.0 * self.rate.max(1) as f64).round().max(2.0) as u32;
        let cap = (loop_len_out / 8.0).floor().max(1.0) as u32;
        base.min(cap).max(1)
    }

    fn start_fade_out(&mut self, total: u32) {
        if self.fade.out_left > 0 {
            return;
        }
        let g0 = self.fade.gain();
        self.fade.in_left = 0;
        self.fade.in_total = 0;
        self.fade.in_idx = 0;
        self.fade.out_total = total.max(1);
        self.fade.out_left = self.fade.out_total;
        self.fade.out_idx = 0;
        self.fade.out_g0 = g0;
    }

    fn start_fade_in(&mut self, total: u32) {
        self.fade.out_left = 0;
        self.fade.out_total = 0;
        self.fade.out_idx = 0;
        self.fade.out_g0 = 0.0;
        self.fade.in_total = total.max(1);
        self.fade.in_left = self.fade.in_total;
        self.fade.in_idx = 0;
    }

    /// Applies the pending jump when the fade-out reaches zero, and re-synchronises the run state.
    fn apply_pending(&mut self) {
        let jump = self.pending.take();
        match jump {
            None => {
                self.sync_run_from_target();
            }
            Some(Jump::Pos(target)) => {
                self.pos = self.clamp_pos(target);
                self.sync_run_from_target();
                self.eq.reset();
            }
            Some(Jump::Here) => {
                self.sync_run_from_target();
            }
            Some(Jump::Loop) => {
                if self.loop_enabled && self.loop_end > self.loop_start {
                    let len = self.loop_end - self.loop_start;
                    if self.run_speed >= 0.0 {
                        let over = (self.pos - self.loop_end).max(0.0);
                        self.pos = self.loop_start + over.rem_euclid(len);
                    } else {
                        let over = (self.loop_start - self.pos).max(0.0);
                        self.pos = self.loop_end - over.rem_euclid(len);
                    }
                    self.pos = self.clamp_pos(self.pos);
                }
                self.sync_run_from_target();
                self.eq.reset();
            }
            Some(Jump::Ghost) => {
                self.pos = self.clamp_pos(self.ghost);
                self.sync_run_from_target();
                self.eq.reset();
            }
            Some(Jump::GhostOff) => {
                self.pos = self.clamp_pos(self.ghost);
                self.slip = false;
                self.sync_run_from_target();
                self.eq.reset();
            }
            Some(Jump::PauseAt(target)) => {
                self.pos = self.clamp_pos(target);
                self.playing = false;
                self.fade.reset();
                self.pending = None;
                self.stream_active = false;
                self.stream_buf_pos = 0;
                self.stream_buf_len = 0;
            }
        }
    }

    fn stop_at_end(&mut self) {
        self.playing = false;
        self.fade.reset();
        self.pending = None;
        self.stream_active = false;
        self.stream_buf_pos = 0;
        self.stream_buf_len = 0;
    }

    fn loop_boundary(&self) -> (usize, f64) {
        let len = self.loop_end - self.loop_start;
        let speed = self.run_speed;
        let len_out = if speed != 0.0 { len / speed.abs() } else { 0.0 };
        if speed > 0.0 {
            let d = (self.loop_end - self.pos) / speed;
            let frames = if d <= 0.0 { 0 } else { d.ceil() as usize };
            (frames, len_out)
        } else if speed < 0.0 {
            let d = (self.pos - self.loop_start) / (-speed);
            let frames = if d < 0.0 { 0 } else { d.floor() as usize + 1 };
            (frames, len_out)
        } else {
            (0, len_out)
        }
    }

    fn frames_until_end(&self) -> usize {
        let frames = self.frames() as f64;
        let speed = self.run_speed;
        if speed > 0.0 {
            if self.pos >= frames {
                0
            } else {
                let d = (frames - self.pos) / speed;
                if d <= 0.0 { 0 } else { d.ceil() as usize }
            }
        } else if speed < 0.0 {
            if self.pos < 0.0 { 0 } else { (self.pos / (-speed)).floor().max(0.0) as usize + 1 }
        } else {
            usize::MAX / 2
        }
    }

    /// Renders one span of `out_l.len()` samples belonging to a single fade phase.
    fn process_span(&mut self, out_l: &mut [f32], out_r: &mut [f32], phase: Phase) {
        let k = out_l.len().min(out_r.len());
        if k == 0 {
            return;
        }
        if self.run_stream && self.stream_active {
            let mut i = 0usize;
            while i < k {
                if self.stream_buf_pos >= self.stream_buf_len {
                    self.fill_stream_block();
                }
                let avail = self.stream_buf_len - self.stream_buf_pos;
                let take = (k - i).min(avail);
                out_l[i..i + take].copy_from_slice(&self.stream_out_l[self.stream_buf_pos..self.stream_buf_pos + take]);
                out_r[i..i + take].copy_from_slice(&self.stream_out_r[self.stream_buf_pos..self.stream_buf_pos + take]);
                self.stream_buf_pos += take;
                i += take;
            }
            self.pos += k as f64 * self.run_speed;
        } else {
            let speed = self.run_speed;
            let frames = self.frames();
            let use_parts = self.parts_active();
            let Some(track) = &self.track else {
                out_l[..k].fill(0.0);
                out_r[..k].fill(0.0);
                return;
            };
            let mut pos = self.pos;
            if use_parts {
                let gains = &mut self.part_gains;
                let parts = &track.parts;
                let count = gains.len().min(parts.len());
                for i in 0..k {
                    let mut l = 0.0f32;
                    let mut r = 0.0f32;
                    for p in 0..count {
                        let g = gains[p].next();
                        let part = &parts[p];
                        let pf = part[0].len().min(part[1].len());
                        if pf > 0 {
                            l += read_channel(part, 0, pos, pf) * g;
                            r += read_channel(part, 1, pos, pf) * g;
                        }
                    }
                    out_l[i] = sample_or_zero(l);
                    out_r[i] = sample_or_zero(r);
                    pos += speed;
                }
            } else {
                let audio = &track.audio;
                for i in 0..k {
                    out_l[i] = read_channel(audio, 0, pos, frames);
                    out_r[i] = read_channel(audio, 1, pos, frames);
                    pos += speed;
                }
            }
            self.pos = pos;
        }
        // Slip ghost: the unmodified timeline keeps moving forward at the tempo in force.
        if self.slip && self.playing {
            let normal = self.target_speed();
            if normal > 0.0 {
                let frames = self.frames() as f64;
                self.ghost = (self.ghost + k as f64 * normal).min(frames);
            }
        }
        // Equaliser and filter.
        if self.eq.is_active() {
            for i in 0..k {
                let (l, r) = self.eq.process(out_l[i], out_r[i]);
                out_l[i] = l;
                out_r[i] = r;
            }
        }
        // Declick envelope.
        match phase {
            Phase::Normal => {}
            Phase::Out => {
                for i in 0..k {
                    let g = self.fade.out_g0 * fade_out_gain(self.fade.out_idx, self.fade.out_total);
                    out_l[i] = sample_or_zero(out_l[i] * g);
                    out_r[i] = sample_or_zero(out_r[i] * g);
                    self.fade.out_idx = self.fade.out_idx.saturating_add(1);
                    self.fade.out_left = self.fade.out_left.saturating_sub(1);
                }
            }
            Phase::In => {
                for i in 0..k {
                    let g = fade_in_gain(self.fade.in_idx, self.fade.in_total);
                    out_l[i] = sample_or_zero(out_l[i] * g);
                    out_r[i] = sample_or_zero(out_r[i] * g);
                    self.fade.in_idx = self.fade.in_idx.saturating_add(1);
                    self.fade.in_left = self.fade.in_left.saturating_sub(1);
                }
            }
        }
    }

    /// Reads one integer source frame, with separated parts if they are active and the caller asks
    /// for it. Used to feed the stretcher.
    fn read_input_frame(&mut self, frame: usize, use_parts: bool, advance: bool) -> (f32, f32) {
        let frames = self.frames();
        if frame >= frames {
            return (0.0, 0.0);
        }
        let Some(track) = &self.track else { return (0.0, 0.0) };
        if use_parts {
            let mut l = 0.0f32;
            let mut r = 0.0f32;
            let gains = &mut self.part_gains;
            let count = gains.len().min(track.parts.len());
            for p in 0..count {
                let g = if advance { gains[p].next() } else { gains[p].current() };
                let part = &track.parts[p];
                if frame < part[0].len() && frame < part[1].len() {
                    l += sample_or_zero(part[0][frame]) * g;
                    r += sample_or_zero(part[1][frame]) * g;
                }
            }
            (sample_or_zero(l), sample_or_zero(r))
        } else {
            let l = track.audio[0].get(frame).copied().unwrap_or(0.0);
            let r = track.audio[1].get(frame).copied().unwrap_or(0.0);
            (sample_or_zero(l), sample_or_zero(r))
        }
    }

    /// Feeds the stretcher enough input for `block` output frames, following the frame mapping
    /// `input = start + output * speed`. Returns the number of input frames fed.
    fn feed_stream_frames(&mut self, block: usize, speed: f64, use_parts: bool, advance: bool) -> usize {
        self.stream_owed += block as f64 * speed;
        let mut need = self.stream_owed.floor() as usize;
        self.stream_owed -= need as f64;
        if need > STREAM_IN_FRAMES {
            need = STREAM_IN_FRAMES;
        }
        for i in 0..need {
            let frame = self.stream_at + i;
            let (l, r) = self.read_input_frame(frame, use_parts, advance);
            self.in_scratch[2 * i] = l;
            self.in_scratch[2 * i + 1] = r;
        }
        self.stream_at += need;
        self.stream_need = need;
        need
    }

    fn fill_stream_block(&mut self) {
        let block = self.stream_block.clamp(1, STREAM_BLOCK_MAX);
        let speed = self.run_speed.abs().max(1.0e-9);
        let use_parts = self.parts_active();
        let need = self.feed_stream_frames(block, speed, use_parts, true);
        let (stream, in_scratch, st_l, st_r) = (&mut self.stream, &self.in_scratch, &mut self.st_l, &mut self.st_r);
        stream.process(&in_scratch[..need * 2], &mut st_l[..block], &mut st_r[..block]);
        self.stream_out_l[..block].copy_from_slice(&self.st_l[..block]);
        self.stream_out_r[..block].copy_from_slice(&self.st_r[..block]);
        self.stream_buf_pos = 0;
        self.stream_buf_len = block;
    }

    /// Starts the stretcher at the playhead and primes it for `delay` output frames (discarded),
    /// so the first output frame the deck emits belongs to the playhead and no latency is heard.
    fn start_stream_warm(&mut self) {
        if self.track.is_none() {
            self.stream_active = false;
            return;
        }
        let speed = self.run_speed;
        if speed <= 0.0 {
            self.run_stream = false;
            self.stream_active = false;
            return;
        }
        let block_target =
            (((STREAM_IN_FRAMES - 1) as f64) / speed).floor().clamp(1.0, STREAM_BLOCK_MAX as f64) as usize;
        self.stream_block = block_target.max(1);
        let lead = self.stream.lead();
        let delay = self.stream.delay();
        let frames = self.frames();
        let s = self.pos.round();
        let s = if s <= 0.0 {
            0usize
        } else if s >= frames as f64 {
            frames
        } else {
            s as usize
        };
        self.stream.reset();
        // The stretcher works in normalised frequency: when the track's rate differs from the
        // output rate, the transpose factor keeps the pitch at its physical value (in rate /
        // out rate) while the speed follows the tempo and the rate conversion.
        self.stream.set_transpose(self.base_rate_ratio());
        let use_parts = self.parts_active();
        for i in 0..lead {
            let (l, r) = self.read_input_frame(s + i, use_parts, false);
            self.lead_buf[2 * i] = l;
            self.lead_buf[2 * i + 1] = r;
        }
        {
            let (stream, lead_buf) = (&mut self.stream, &self.lead_buf);
            stream.start(&lead_buf[..lead * 2], speed);
        }
        self.stream_at = s + lead;
        self.stream_owed = 0.0;
        self.stream_active = true;
        self.stream_buf_pos = 0;
        self.stream_buf_len = 0;
        // Prime: process the stretcher's output latency in fixed blocks and drop the output.
        let mut remaining = delay;
        let block_target = self.stream_block.max(1);
        while remaining > 0 {
            let block = block_target.min(remaining);
            let need = self.feed_stream_frames(block, speed, use_parts, false);
            {
                let (stream, in_scratch, st_l, st_r) =
                    (&mut self.stream, &self.in_scratch, &mut self.st_l, &mut self.st_r);
                stream.process(&in_scratch[..need * 2], &mut st_l[..block], &mut st_r[..block]);
            }
            remaining -= block;
        }
        self.pos = s as f64;
    }
}

/// Reads one channel at a fractional position with a four-point Catmull-Rom cubic; integer
/// positions return the sample bit-for-bit (so unity playback is transparent).
#[inline]
fn read_channel(audio: &[Vec<f32>; 2], channel: usize, pos: f64, frames: usize) -> f32 {
    if frames == 0 || pos < 0.0 || pos >= frames as f64 {
        return 0.0;
    }
    let buf = &audio[channel];
    let index = pos.floor() as usize;
    let t = (pos - index as f64) as f32;
    let at = |i: isize| -> f32 { if i >= 0 && (i as usize) < frames { sample_or_zero(buf[i as usize]) } else { 0.0 } };
    if t == 0.0 {
        return sample_or_zero(buf[index]);
    }
    let y0 = at(index as isize - 1);
    let y1 = sample_or_zero(buf[index]);
    let y2 = at(index as isize + 1);
    let y3 = at(index as isize + 2);
    let a0 = y1;
    let a1 = 0.5 * (y2 - y0);
    let a2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
    let a3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
    sample_or_zero(((a3 * t + a2) * t + a1) * t + a0)
}

impl std::fmt::Debug for Deck {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Deck")
            .field("rate", &self.rate)
            .field("playing", &self.playing)
            .field("position", &self.pos)
            .field("pitch_percent", &self.pitch_percent)
            .field("key_lock", &self.key_lock)
            .field("reverse", &self.reverse)
            .field("loop_enabled", &self.loop_enabled)
            .field("parts", &self.part_gains.len())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::track::{Grid, Track};

    fn sine_track(hz: f64, seconds: f64, rate: u32, bpm: f64) -> Track {
        let n = (seconds * rate as f64) as usize;
        let mut l = Vec::with_capacity(n);
        let mut r = Vec::with_capacity(n);
        for i in 0..n {
            let v = (0.5 * (std::f64::consts::TAU * hz * i as f64 / rate as f64).sin()) as f32;
            l.push(v);
            r.push(v * 0.5);
        }
        Track::new([l, r], rate, Grid::new(0.0, bpm))
    }

    #[test]
    fn an_empty_deck_and_a_silent_one_are_silent_and_never_panic() {
        let mut deck = Deck::empty(48000);
        let mut l = vec![1.0f32; 128];
        let mut r = vec![1.0f32; 128];
        deck.process(&mut l, &mut r);
        assert!(l.iter().all(|&v| v == 0.0) && r.iter().all(|&v| v == 0.0));
        deck.play();
        deck.cue();
        deck.loop_set(1.0);
        deck.beat_jump(4.0);
        assert_eq!(deck.frames(), 0);
        assert_eq!(deck.beat_phase(), 0.0);
        assert_eq!(deck.effective_bpm(), 0.0);
        deck.process(&mut l, &mut r);
        assert!(l.iter().all(|&v| v == 0.0));
        let mut z = [0.0f32; 0];
        let mut z2 = [0.0f32; 0];
        deck.process(&mut z, &mut z2);
        deck.process_interleaved(&mut []);
        deck.process_interleaved(&mut [1.0]);
    }

    #[test]
    fn a_paused_deck_is_silent_and_play_from_zero_is_bit_exact() {
        let track = sine_track(440.0, 0.1, 48000, 120.0);
        let expected = track.audio.clone();
        let mut deck = Deck::new(track, 48000);
        let mut l = vec![9.0f32; 64];
        let mut r = vec![9.0f32; 64];
        deck.process(&mut l, &mut r);
        assert!(l.iter().all(|&v| v == 0.0));
        deck.play();
        let mut out_l = Vec::new();
        let mut out_r = Vec::new();
        for _ in 0..(4800 / 64) {
            let mut a = [0.0f32; 64];
            let mut b = [0.0f32; 64];
            deck.process(&mut a, &mut b);
            out_l.extend_from_slice(&a);
            out_r.extend_from_slice(&b);
        }
        assert_eq!(&out_l[..], &expected[0][..4800]);
        assert_eq!(&out_r[..], &expected[1][..4800]);
        assert!(!deck.is_playing());
    }

    #[test]
    fn loops_accept_one_eighth_to_thirty_two_beats_and_double_and_halve() {
        let track = sine_track(220.0, 20.0, 48000, 120.0);
        let mut deck = Deck::new(track, 48000);
        assert!(!deck.loop_set(0.1));
        assert!(!deck.loop_set(33.0));
        assert!(!deck.loop_set(f64::NAN));
        assert!(deck.loop_set(1.0));
        assert!(deck.loop_enabled());
        assert_eq!(deck.loop_beats(), 1.0);
        let (s, e) = deck.loop_range().unwrap();
        assert_eq!(s, 0.0);
        assert!((e - 24000.0).abs() < 1e-9);
        assert!(deck.loop_double());
        assert_eq!(deck.loop_beats(), 2.0);
        assert!(deck.loop_halve());
        assert!(deck.loop_halve());
        assert_eq!(deck.loop_beats(), 0.5);
        assert!(deck.loop_halve());
        assert!(deck.loop_halve());
        assert_eq!(deck.loop_beats(), 0.125);
        assert!(!deck.loop_halve());
        assert_eq!(deck.loop_beats(), 0.125);
        for _ in 0..8 {
            deck.loop_double();
        }
        assert_eq!(deck.loop_beats(), 32.0);
        assert!(!deck.loop_double());
        // loop_in / loop_out
        deck.loop_off();
        deck.seek_frame(4800.0);
        deck.loop_in();
        deck.seek_frame(4800.0 + 12000.0);
        assert!(deck.loop_out());
        assert_eq!(deck.loop_beats(), 0.5);
        assert!(deck.loop_enabled());
        let (s, e) = deck.loop_range().unwrap();
        assert_eq!((s, e), (4800.0, 16800.0));
        deck.loop_off();
        assert!(!deck.loop_enabled());
        // loop_out with no span after loop_in is refused.
        deck.loop_in();
        assert!(!deck.loop_out());
        assert!(!deck.loop_enabled());
    }

    #[test]
    fn memory_cues_store_and_jump_and_bad_slots_are_ignored() {
        let track = sine_track(220.0, 2.0, 48000, 120.0);
        let mut deck = Deck::new(track, 48000);
        for slot in 0..MEMORY_CUES {
            deck.seek_frame((slot as f64 + 1.0) * 1000.0);
            assert!(deck.set_memory_cue(slot));
        }
        assert!(!deck.set_memory_cue(8));
        assert_eq!(deck.memory_cue(0), Some(1000.0));
        assert_eq!(deck.memory_cue(7), Some(8000.0));
        assert_eq!(deck.memory_cue(8), None);
        for slot in 0..MEMORY_CUES {
            assert!(deck.jump_to_memory_cue(slot));
            assert_eq!(deck.position(), (slot as f64 + 1.0) * 1000.0);
        }
        assert!(!deck.jump_to_memory_cue(9));
        assert!(!deck.hot_cue(9));
        deck.clear_memory_cue(3);
        assert!(!deck.jump_to_memory_cue(3));
    }

    #[test]
    fn pitch_ranges_clamp_and_nudge_is_two_percent_at_full() {
        let track = sine_track(220.0, 20.0, 48000, 120.0);
        let mut deck = Deck::new(track, 48000);
        deck.set_pitch_percent(20.0);
        assert_eq!(deck.pitch_percent(), 8.0);
        deck.set_pitch_range(PitchRange::Sixteen);
        assert_eq!(deck.pitch_percent(), 8.0);
        deck.set_pitch_percent(16.0);
        assert_eq!(deck.pitch_percent(), 16.0);
        deck.set_pitch_range(PitchRange::Fifty);
        deck.set_pitch_percent(-50.0);
        assert_eq!(deck.pitch_percent(), -50.0);
        deck.set_pitch_range(PitchRange::Eight);
        assert_eq!(deck.pitch_percent(), -8.0);
        deck.set_pitch_percent(0.0);
        deck.nudge(1.0);
        assert!((deck.tempo_ratio() - 1.02).abs() < 1e-12);
        deck.nudge(-1.0);
        assert!((deck.tempo_ratio() - 0.98).abs() < 1e-12);
        deck.nudge_stop();
        assert_eq!(deck.tempo_ratio(), 1.0);
        assert!((deck.effective_bpm() - 120.0).abs() < 1e-9);
    }

    #[test]
    fn reverse_plays_the_samples_backwards_exactly() {
        let n = 1000usize;
        let left: Vec<f32> = (0..n).map(|i| i as f32 * 0.001).collect();
        let right: Vec<f32> = (0..n).map(|i| -(i as f32) * 0.001).collect();
        let track = Track::new([left.clone(), right.clone()], 48000, Grid::new(0.0, 120.0));
        let mut deck = Deck::new(track, 48000);
        deck.seek_frame(n as f64);
        deck.set_reverse(true);
        deck.play();
        let mut l = vec![0.0f32; n];
        let mut r = vec![0.0f32; n];
        deck.process(&mut l, &mut r);
        for i in 0..n {
            assert_eq!(l[i], left[n - 1 - i], "sample {i}");
            assert_eq!(r[i], right[n - 1 - i], "sample {i}");
        }
        assert!(!deck.is_playing());
    }

    #[test]
    fn beat_jump_moves_by_the_grids_beats() {
        let track = sine_track(220.0, 10.0, 48000, 120.0);
        let mut deck = Deck::new(track, 48000);
        deck.beat_jump(4.0);
        assert_eq!(deck.position(), 4.0 * 24000.0);
        deck.beat_jump(-1.5);
        assert_eq!(deck.position(), 2.5 * 24000.0);
        deck.beat_jump(1000.0);
        assert_eq!(deck.position(), deck.frames() as f64);
    }

    #[test]
    fn a_short_track_ending_stops_and_restarts_from_zero() {
        let track = sine_track(440.0, 0.01, 48000, 120.0);
        let n = track.frames();
        let mut deck = Deck::new(track, 48000);
        deck.play();
        let mut l = vec![0.0f32; n + 100];
        let mut r = vec![0.0f32; n + 100];
        deck.process(&mut l, &mut r);
        assert!(!deck.is_playing());
        assert!(l[n..].iter().all(|&v| v == 0.0));
        assert_eq!(deck.position(), n as f64);
        deck.play();
        assert_eq!(deck.position(), 0.0);
        assert!(deck.is_playing());
    }
}
