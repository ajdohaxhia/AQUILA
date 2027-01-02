// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA
//
// Control values, the commands that travel from a controller or a window to the audio thread, and a
// bounded lock-free command queue. The queue is a Vyukov-style bounded multi-producer / single-
// consumer ring built only from atomics (D. Vyukov, "Bounded MPMC queue", 1024cores.net, 2010); it
// never locks and never allocates after construction. Every command is packed into one `u64`, so
// the ring needs no interior mutability and no `unsafe` code.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;

use crate::filter::EqBand;
use crate::math::CrossfaderCurve;
use crate::MAX_DECKS;

/// Target tag of a mixer command in the packed representation.
const MIXER_TARGET: u8 = 4;

/// Pitch-fader range of a deck: ±8 %, ±16 % or ±50 %.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PitchRange {
    /// ±8 % (the default).
    Eight,
    /// ±16 %.
    Sixteen,
    /// ±50 %.
    Fifty,
}

impl PitchRange {
    /// The range in percent (8.0, 16.0 or 50.0).
    pub const fn percent(self) -> f64 {
        match self {
            PitchRange::Eight => 8.0,
            PitchRange::Sixteen => 16.0,
            PitchRange::Fifty => 50.0,
        }
    }

    fn index(self) -> u32 {
        match self {
            PitchRange::Eight => 0,
            PitchRange::Sixteen => 1,
            PitchRange::Fifty => 2,
        }
    }

    fn from_index(index: u32) -> Option<Self> {
        match index {
            0 => Some(PitchRange::Eight),
            1 => Some(PitchRange::Sixteen),
            2 => Some(PitchRange::Fifty),
            _ => None,
        }
    }
}

/// The single filter of a deck: off, a low-pass or a high-pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterKind {
    /// No filter.
    Off,
    /// Low-pass at the cutoff.
    LowPass,
    /// High-pass at the cutoff.
    HighPass,
}

impl FilterKind {
    fn index(self) -> u32 {
        match self {
            FilterKind::Off => 0,
            FilterKind::LowPass => 1,
            FilterKind::HighPass => 2,
        }
    }

    fn from_index(index: u32) -> Option<Self> {
        match index {
            0 => Some(FilterKind::Off),
            1 => Some(FilterKind::LowPass),
            2 => Some(FilterKind::HighPass),
            _ => None,
        }
    }
}

/// Everything one deck can be told to do. All values are copied by value; the deck sanitises and
/// clamps them when they arrive, so an out-of-range command never panics and never produces a
/// non-finite sample.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DeckCommand {
    /// Start playing (if paused). Playing from pause is sample-exact, with no fade-in.
    Play,
    /// Stop at once.
    Pause,
    /// Play when paused, pause when playing.
    TogglePlay,
    /// The classic cue button: while playing, fade to the main cue point and pause; while paused,
    /// start playing at the main cue point.
    Cue,
    /// Set the main cue point at the current playhead.
    SetCuePoint,
    /// Set the main cue point at a frame (at the track's sample rate).
    SetCuePointAt(f32),
    /// Go to the main cue point and keep the play state.
    JumpToCue,
    /// Store the current playhead in memory cue `slot` (0..8).
    SetMemoryCue(u8),
    /// Forget memory cue `slot`.
    ClearMemoryCue(u8),
    /// Go to memory cue `slot` and keep the play state.
    JumpToMemoryCue(u8),
    /// Go to memory cue `slot` and play.
    HotCue(u8),
    /// Mark the loop start at the current playhead.
    LoopIn,
    /// Mark the loop end at the current playhead and turn the loop on.
    LoopOut,
    /// Start a loop of `beats` beats at the current playhead and turn it on.
    LoopSet(f32),
    /// Change the length of the current loop (keeping its start) to `beats` beats.
    LoopLength(f32),
    /// Turn the loop on or off; turning it off while slip is on releases slip.
    LoopOn(bool),
    /// Double the loop length (up to 32 beats).
    LoopDouble,
    /// Halve the loop length (down to 1/8 beat).
    LoopHalve,
    /// Turn the loop off.
    LoopOff,
    /// Jump forward (positive) or backward (negative) by `beats` beats.
    BeatJump(f32),
    /// Turn slip mode on or off; turning it off jumps back to the ghost playhead.
    Slip(bool),
    /// Release slip, jumping to the ghost playhead.
    ReleaseSlip,
    /// Temporary tempo offset in -1..1, where ±1 is ±2 %.
    Nudge(f32),
    /// A hand lies on the record, or lets go of it. Under the hand it goes only where the hand goes.
    Hold(bool),
    /// The hand turns the record by so many seconds of it, backwards if they are negative.
    Turn(f32),
    /// Turns an effect ([`crate::Effect`]) on or off.
    Effect { which: u8, on: bool },
    /// The motor is switched off: the record runs slower and slower until it stands.
    Brake,
    /// The record is thrown back, and stands when it has run out.
    SpinBack,
    /// Play backwards when on, forwards when off.
    Reverse(bool),
    /// Pitch fader in percent, clamped to the current range.
    PitchPercent(f32),
    /// Pitch-fader range: ±8, ±16 or ±50 %.
    PitchRange(PitchRange),
    /// Keep the pitch while the tempo follows the pitch fader.
    KeyLock(bool),
    /// Set a separated part's gain (linear, 0..2) with a 5 ms ramp.
    PartGain { part: u8, gain: f32 },
    /// Set an equaliser band's gain in dB.
    EqGain { band: EqBand, db: f32 },
    /// Turn an equaliser band's kill switch on or off.
    EqKill { band: EqBand, on: bool },
    /// Return every equaliser band to 0 dB and kill off.
    ResetEq,
    /// Select the filter kind.
    FilterKind(FilterKind),
    /// Set the filter cutoff in Hz.
    FilterCutoff(f32),
    /// Set the filter quality.
    FilterQ(f32),
    /// Move the playhead to a frame (at the track's sample rate).
    SeekFrame(f32),
    /// Move the playhead to a beat (beat 0 is the grid's first beat).
    SeekBeat(f32),
    /// Move the playhead to a time in seconds of the track.
    SeekSeconds(f32),
    /// Return the deck to its loading state (paused at frame 0, controls neutral).
    Reset,
}

/// Everything the mixer itself can be told to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MixerCommand {
    /// Crossfader position: 0 is deck A (deck 0) alone, 1 is deck B (deck 1) alone.
    Crossfade(f32),
    /// Select the crossfader curve.
    CrossfaderCurve(CrossfaderCurve),
    /// Set a deck's channel volume (linear).
    DeckVolume { deck: u8, gain: f32 },
    /// Set the master volume (linear).
    MasterVolume(f32),
    /// Headphone blend: 0 = cued decks only, 1 = master only.
    CueMix(f32),
    /// Include a deck in the headphone bus, before its volume and the crossfader.
    CueMonitor { deck: u8, on: bool },
    /// Link `slave` to `master`: tempo always when `tempo`, continuous phase lock when both
    /// `tempo` and `phase` are on. Both false is the same as `Unsync`.
    Sync { master: u8, slave: u8, tempo: bool, phase: bool },
    /// Align `slave`'s beat phase to `master` once, without changing the tempo link.
    AlignPhase { master: u8, slave: u8 },
    /// Remove `slave`'s tempo/phase link.
    Unsync { slave: u8 },
}

/// A control command addressed either to one deck or to the mixer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    /// A command for the deck with index `deck` (0..4).
    Deck { deck: u8, command: DeckCommand },
    /// A command for the mixer.
    Mixer(MixerCommand),
}

impl Command {
    /// A deck command.
    pub const fn deck(deck: u8, command: DeckCommand) -> Self {
        Command::Deck { deck, command }
    }

    /// A mixer command.
    pub const fn mixer(command: MixerCommand) -> Self {
        Command::Mixer(command)
    }

    /// Packs the command into one `u64` (see [`CommandQueue`]).
    pub fn to_bits(&self) -> u64 {
        match *self {
            Command::Deck { deck, command } => {
                let (op, a, b, c) = encode_deck(command);
                pack(deck, op, a, b, c)
            }
            Command::Mixer(command) => {
                let (op, a, b, c) = encode_mixer(command);
                pack(MIXER_TARGET, op, a, b, c)
            }
        }
    }

    /// Reads a command packed by [`Command::to_bits`]; `None` for unknown bits.
    pub fn from_bits(bits: u64) -> Option<Self> {
        let target = (bits & 0xff) as u8;
        let op = ((bits >> 8) & 0xff) as u8;
        let a = ((bits >> 16) & 0xff) as u8;
        let b = ((bits >> 24) & 0xffff_ffff) as u32;
        let c = ((bits >> 56) & 0xff) as u8;
        if target == MIXER_TARGET {
            decode_mixer(op, a, b, c).map(Command::Mixer)
        } else if (target as usize) < MAX_DECKS {
            decode_deck(op, a, b, c).map(|command| Command::Deck { deck: target, command })
        } else {
            None
        }
    }
}

fn pack(target: u8, op: u8, a: u8, b: u32, c: u8) -> u64 {
    target as u64 | ((op as u64) << 8) | ((a as u64) << 16) | ((b as u64) << 24) | ((c as u64) << 56)
}

fn fbits(payload: f32) -> u32 {
    payload.to_bits()
}

fn to_f32(bits: u32) -> f32 {
    f32::from_bits(bits)
}

fn encode_deck(command: DeckCommand) -> (u8, u8, u32, u8) {
    use DeckCommand::*;
    match command {
        Play => (1, 0, 0, 0),
        Pause => (2, 0, 0, 0),
        TogglePlay => (3, 0, 0, 0),
        Cue => (4, 0, 0, 0),
        SetCuePoint => (5, 0, 0, 0),
        SetCuePointAt(frame) => (6, 0, fbits(frame), 0),
        JumpToCue => (7, 0, 0, 0),
        SetMemoryCue(slot) => (8, slot, 0, 0),
        ClearMemoryCue(slot) => (9, slot, 0, 0),
        JumpToMemoryCue(slot) => (10, slot, 0, 0),
        HotCue(slot) => (11, slot, 0, 0),
        LoopIn => (12, 0, 0, 0),
        LoopOut => (13, 0, 0, 0),
        LoopSet(beats) => (14, 0, fbits(beats), 0),
        LoopLength(beats) => (15, 0, fbits(beats), 0),
        LoopOn(on) => (16, 0, on as u32, 0),
        LoopDouble => (17, 0, 0, 0),
        LoopHalve => (18, 0, 0, 0),
        LoopOff => (19, 0, 0, 0),
        BeatJump(beats) => (20, 0, fbits(beats), 0),
        Slip(on) => (21, 0, on as u32, 0),
        ReleaseSlip => (22, 0, 0, 0),
        Nudge(amount) => (23, 0, fbits(amount), 0),
        Reverse(on) => (24, 0, on as u32, 0),
        PitchPercent(percent) => (25, 0, fbits(percent), 0),
        PitchRange(range) => (26, 0, range.index(), 0),
        KeyLock(on) => (27, 0, on as u32, 0),
        PartGain { part, gain } => (28, part, fbits(gain), 0),
        EqGain { band, db } => (29, band.index() as u8, fbits(db), 0),
        EqKill { band, on } => (30, band.index() as u8, on as u32, 0),
        ResetEq => (31, 0, 0, 0),
        FilterKind(kind) => (32, 0, kind.index(), 0),
        FilterCutoff(hz) => (33, 0, fbits(hz), 0),
        FilterQ(q) => (34, 0, fbits(q), 0),
        SeekFrame(frame) => (35, 0, fbits(frame), 0),
        SeekBeat(beat) => (36, 0, fbits(beat), 0),
        SeekSeconds(seconds) => (37, 0, fbits(seconds), 0),
        Reset => (38, 0, 0, 0),
        Hold(on) => (39, 0, on as u32, 0),
        Turn(seconds) => (40, 0, fbits(seconds), 0),
        Effect { which, on } => (41, which, on as u32, 0),
        Brake => (42, 0, 0, 0),
        SpinBack => (43, 0, 0, 0),
    }
}

fn decode_deck(op: u8, a: u8, b: u32, _c: u8) -> Option<DeckCommand> {
    use DeckCommand::*;
    let flag = b != 0;
    Some(match op {
        1 => Play,
        2 => Pause,
        3 => TogglePlay,
        4 => Cue,
        5 => SetCuePoint,
        6 => SetCuePointAt(to_f32(b)),
        7 => JumpToCue,
        8 => SetMemoryCue(a),
        9 => ClearMemoryCue(a),
        10 => JumpToMemoryCue(a),
        11 => HotCue(a),
        12 => LoopIn,
        13 => LoopOut,
        14 => LoopSet(to_f32(b)),
        15 => LoopLength(to_f32(b)),
        16 => LoopOn(flag),
        17 => LoopDouble,
        18 => LoopHalve,
        19 => LoopOff,
        20 => BeatJump(to_f32(b)),
        21 => Slip(flag),
        22 => ReleaseSlip,
        23 => Nudge(to_f32(b)),
        24 => Reverse(flag),
        25 => PitchPercent(to_f32(b)),
        26 => PitchRange(crate::control::PitchRange::from_index(b)?),
        27 => KeyLock(flag),
        28 => PartGain { part: a, gain: to_f32(b) },
        29 => EqGain { band: EqBand::from_index(a)?, db: to_f32(b) },
        30 => EqKill { band: EqBand::from_index(a)?, on: flag },
        31 => ResetEq,
        32 => FilterKind(crate::control::FilterKind::from_index(b)?),
        33 => FilterCutoff(to_f32(b)),
        34 => FilterQ(to_f32(b)),
        35 => SeekFrame(to_f32(b)),
        36 => SeekBeat(to_f32(b)),
        37 => SeekSeconds(to_f32(b)),
        38 => Reset,
        39 => Hold(flag),
        40 => Turn(to_f32(b)),
        41 => Effect { which: a, on: flag },
        42 => Brake,
        43 => SpinBack,
        _ => return None,
    })
}

fn encode_mixer(command: MixerCommand) -> (u8, u8, u32, u8) {
    use MixerCommand::*;
    match command {
        Crossfade(position) => (1, 0, fbits(position), 0),
        CrossfaderCurve(curve) => {
            let index = match curve {
                crate::math::CrossfaderCurve::Smooth => 0,
                crate::math::CrossfaderCurve::Constant => 1,
                crate::math::CrossfaderCurve::Cut => 2,
            };
            (2, 0, index, 0)
        }
        DeckVolume { deck, gain } => (3, deck, fbits(gain), 0),
        MasterVolume(gain) => (4, 0, fbits(gain), 0),
        CueMix(mix) => (5, 0, fbits(mix), 0),
        CueMonitor { deck, on } => (6, deck, on as u32, 0),
        Sync { master, slave, tempo, phase } => {
            let flags = (tempo as u32) | ((phase as u32) << 1);
            (7, master, flags, slave)
        }
        AlignPhase { master, slave } => (8, master, 0, slave),
        Unsync { slave } => (9, 0, 0, slave),
    }
}

fn decode_mixer(op: u8, a: u8, b: u32, c: u8) -> Option<MixerCommand> {
    use MixerCommand::*;
    Some(match op {
        1 => Crossfade(to_f32(b)),
        2 => CrossfaderCurve(match b {
            0 => crate::math::CrossfaderCurve::Smooth,
            1 => crate::math::CrossfaderCurve::Constant,
            2 => crate::math::CrossfaderCurve::Cut,
            _ => return None,
        }),
        3 => DeckVolume { deck: a, gain: to_f32(b) },
        4 => MasterVolume(to_f32(b)),
        5 => CueMix(to_f32(b)),
        6 => CueMonitor { deck: a, on: b != 0 },
        7 => Sync { master: a, slave: c, tempo: b & 1 != 0, phase: b & 2 != 0 },
        8 => AlignPhase { master: a, slave: c },
        9 => Unsync { slave: c },
        _ => return None,
    })
}

/// One slot of the bounded lock-free queue.
#[derive(Debug)]
struct Slot {
    seq: AtomicU32,
    value: AtomicU64,
}

/// A bounded, lock-free, multi-producer / single-consumer command queue.
///
/// Production is wait-free in the common case (one compare-and-swap to claim a slot); consumption
/// is wait-free. The queue never blocks, never locks and never allocates after [`CommandQueue::new`].
/// When it is full, [`CommandQueue::push`] returns `false` and the caller decides what to do
/// (normally: try again next control tick, or read [`CommandSender::send`]'s result).
#[derive(Debug)]
pub struct CommandQueue {
    slots: Box<[Slot]>,
    mask: usize,
    capacity: usize,
    head: AtomicU32,
    tail: AtomicU32,
}

impl CommandQueue {
    /// A queue holding up to `capacity` commands (rounded up to a power of two, at least 2).
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(2).next_power_of_two();
        let slots: Vec<Slot> =
            (0..capacity).map(|i| Slot { seq: AtomicU32::new(i as u32), value: AtomicU64::new(0) }).collect();
        Self {
            slots: slots.into_boxed_slice(),
            mask: capacity - 1,
            capacity,
            head: AtomicU32::new(0),
            tail: AtomicU32::new(0),
        }
    }

    /// Number of slots (a power of two, at least 2).
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// An approximate number of queued commands (exact while only the consumer is running).
    pub fn len(&self) -> usize {
        let head = self.head.load(Ordering::Acquire);
        let tail = self.tail.load(Ordering::Acquire);
        tail.wrapping_sub(head) as usize
    }

    /// True when nothing is queued.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Adds one command. Returns `false` when the queue is full; never blocks and never allocates.
    pub fn push(&self, command: Command) -> bool {
        let value = command.to_bits();
        let mut pos = self.tail.load(Ordering::Relaxed);
        loop {
            let slot = &self.slots[pos as usize & self.mask];
            let seq = slot.seq.load(Ordering::Acquire);
            let dif = seq.wrapping_sub(pos) as i32;
            if dif == 0 {
                match self.tail.compare_exchange_weak(pos, pos.wrapping_add(1), Ordering::Relaxed, Ordering::Relaxed) {
                    Ok(_) => {
                        slot.value.store(value, Ordering::Relaxed);
                        slot.seq.store(pos.wrapping_add(1), Ordering::Release);
                        return true;
                    }
                    Err(next) => pos = next,
                }
            } else if dif < 0 {
                return false;
            } else {
                pos = self.tail.load(Ordering::Relaxed);
            }
        }
    }

    /// Removes the oldest command, or `None` when the queue is empty. Only one consumer may call it.
    pub fn pop(&self) -> Option<Command> {
        let pos = self.head.load(Ordering::Relaxed);
        let slot = &self.slots[pos as usize & self.mask];
        let seq = slot.seq.load(Ordering::Acquire);
        if seq != pos.wrapping_add(1) {
            return None;
        }
        let value = slot.value.load(Ordering::Relaxed);
        slot.seq.store(pos.wrapping_add(self.capacity as u32), Ordering::Release);
        self.head.store(pos.wrapping_add(1), Ordering::Relaxed);
        Command::from_bits(value)
    }

    /// Removes every queued command (consumer side).
    pub fn drain(&self) {
        while self.pop().is_some() {}
    }
}

/// A cloneable handle that can send commands to a [`crate::Mixer`] from any thread.
#[derive(Clone, Debug)]
pub struct CommandSender {
    queue: Arc<CommandQueue>,
}

impl CommandSender {
    pub(crate) fn new(queue: Arc<CommandQueue>) -> Self {
        Self { queue }
    }

    /// Sends one command; `false` when the queue is full.
    pub fn send(&self, command: Command) -> bool {
        self.queue.push(command)
    }

    /// Sends a deck command; `false` when the queue is full.
    pub fn deck(&self, deck: u8, command: DeckCommand) -> bool {
        self.queue.push(Command::Deck { deck, command })
    }

    /// Sends a mixer command; `false` when the queue is full.
    pub fn mixer(&self, command: MixerCommand) -> bool {
        self.queue.push(Command::Mixer(command))
    }

    /// Room left in the queue.
    pub fn capacity(&self) -> usize {
        self.queue.capacity()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn every_command() -> Vec<Command> {
        let mut c = vec![
            Command::deck(0, DeckCommand::Play),
            Command::deck(1, DeckCommand::Pause),
            Command::deck(2, DeckCommand::TogglePlay),
            Command::deck(3, DeckCommand::Cue),
            Command::deck(0, DeckCommand::SetCuePoint),
            Command::deck(1, DeckCommand::SetCuePointAt(1234.5)),
            Command::deck(2, DeckCommand::JumpToCue),
            Command::deck(0, DeckCommand::SetMemoryCue(7)),
            Command::deck(1, DeckCommand::ClearMemoryCue(3)),
            Command::deck(2, DeckCommand::JumpToMemoryCue(5)),
            Command::deck(3, DeckCommand::HotCue(0)),
            Command::deck(0, DeckCommand::LoopIn),
            Command::deck(1, DeckCommand::LoopOut),
            Command::deck(2, DeckCommand::LoopSet(2.0)),
            Command::deck(3, DeckCommand::LoopLength(0.125)),
            Command::deck(0, DeckCommand::LoopOn(true)),
            Command::deck(1, DeckCommand::LoopDouble),
            Command::deck(2, DeckCommand::LoopHalve),
            Command::deck(3, DeckCommand::LoopOff),
            Command::deck(0, DeckCommand::BeatJump(-4.0)),
            Command::deck(1, DeckCommand::Slip(true)),
            Command::deck(2, DeckCommand::ReleaseSlip),
            Command::deck(3, DeckCommand::Nudge(-0.5)),
            Command::deck(0, DeckCommand::Reverse(true)),
            Command::deck(1, DeckCommand::PitchPercent(8.0)),
            Command::deck(2, DeckCommand::PitchRange(PitchRange::Fifty)),
            Command::deck(3, DeckCommand::KeyLock(true)),
            Command::deck(0, DeckCommand::PartGain { part: 5, gain: 0.25 }),
            Command::deck(1, DeckCommand::EqGain { band: EqBand::Mid, db: -3.5 }),
            Command::deck(2, DeckCommand::EqKill { band: EqBand::High, on: true }),
            Command::deck(3, DeckCommand::ResetEq),
            Command::deck(0, DeckCommand::FilterKind(FilterKind::LowPass)),
            Command::deck(1, DeckCommand::FilterCutoff(800.0)),
            Command::deck(2, DeckCommand::FilterQ(1.5)),
            Command::deck(3, DeckCommand::SeekFrame(48000.0)),
            Command::deck(0, DeckCommand::SeekBeat(16.0)),
            Command::deck(1, DeckCommand::SeekSeconds(12.5)),
            Command::deck(2, DeckCommand::Reset),
        ];
        c.extend([
            Command::mixer(MixerCommand::Crossfade(0.25)),
            Command::mixer(MixerCommand::CrossfaderCurve(CrossfaderCurve::Cut)),
            Command::mixer(MixerCommand::DeckVolume { deck: 2, gain: 0.5 }),
            Command::mixer(MixerCommand::MasterVolume(0.8)),
            Command::mixer(MixerCommand::CueMix(0.3)),
            Command::mixer(MixerCommand::CueMonitor { deck: 3, on: true }),
            Command::mixer(MixerCommand::Sync { master: 0, slave: 1, tempo: true, phase: true }),
            Command::mixer(MixerCommand::AlignPhase { master: 2, slave: 3 }),
            Command::mixer(MixerCommand::Unsync { slave: 1 }),
        ]);
        c
    }

    #[test]
    fn every_command_survives_the_packing() {
        for command in every_command() {
            let bits = command.to_bits();
            let back = Command::from_bits(bits).unwrap_or_else(|| panic!("{command:?} did not decode"));
            assert_eq!(back, command);
        }
        assert_eq!(Command::from_bits(0), None);
        assert_eq!(Command::from_bits(pack(9, 1, 0, 0, 0)), None);
        assert_eq!(Command::from_bits(pack(4, 99, 0, 0, 0)), None);
    }

    #[test]
    fn queue_is_fifo_and_reports_full() {
        let q = CommandQueue::new(4);
        assert_eq!(q.capacity(), 4);
        assert!(q.is_empty());
        let first = Command::deck(0, DeckCommand::Play);
        let second = Command::deck(1, DeckCommand::Pause);
        let third = Command::mixer(MixerCommand::Crossfade(0.5));
        assert!(q.push(first));
        assert!(q.push(second));
        assert!(q.push(third));
        assert_eq!(q.pop(), Some(first));
        assert!(q.push(Command::deck(2, DeckCommand::Cue)));
        assert!(q.push(Command::deck(3, DeckCommand::LoopIn)));
        // Five pushes, one pop: the ring is full at four.
        assert!(!q.push(Command::deck(0, DeckCommand::LoopOff)));
        assert_eq!(q.len(), 4);
        assert_eq!(q.pop(), Some(second));
        assert_eq!(q.pop(), Some(third));
        assert_eq!(q.pop(), Some(Command::deck(2, DeckCommand::Cue)));
        assert_eq!(q.pop(), Some(Command::deck(3, DeckCommand::LoopIn)));
        assert_eq!(q.pop(), None);
        assert!(q.is_empty());
        // Still usable after wrapping.
        for i in 0..100 {
            assert!(q.push(Command::deck(0, DeckCommand::PitchPercent(i as f32))));
            assert_eq!(q.pop(), Some(Command::deck(0, DeckCommand::PitchPercent(i as f32))));
        }
    }

    #[test]
    fn many_senders_never_lose_or_duplicate_a_command() {
        let queue = Arc::new(CommandQueue::new(256));
        let threads = 4;
        let each = 2000;
        let mut handles = Vec::new();
        for t in 0..threads {
            let q = Arc::clone(&queue);
            handles.push(std::thread::spawn(move || {
                for i in 0..each {
                    let command =
                        Command::deck((t % MAX_DECKS) as u8, DeckCommand::PitchPercent((t * each + i) as f32));
                    loop {
                        if q.push(command) {
                            break;
                        }
                        std::thread::yield_now();
                    }
                }
            }));
        }
        let mut seen = Vec::new();
        while seen.len() < threads * each {
            while let Some(c) = queue.pop() {
                seen.push(c);
            }
            std::thread::yield_now();
        }
        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(seen.len(), threads * each);
        let mut values: Vec<u64> = seen
            .iter()
            .map(|c| match c {
                Command::Deck { command: DeckCommand::PitchPercent(v), .. } => *v as u64,
                other => panic!("unexpected {other:?}"),
            })
            .collect();
        values.sort_unstable();
        values.dedup();
        assert_eq!(values.len(), threads * each);
    }
}
