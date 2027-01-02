// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA
//
// A Take is the list of everything that was done to the decks and the mixer, with the exact output
// frame and time of every action. It is what lets the same set be played again (in the engine, or
// later in the Playlist as clips, faders and equaliser movements). Recording is allocation-free in
// the audio path: the event list is reserved once, before recording starts, and an event that does
// not fit is counted as an overflow instead of growing the list.

use crate::control::Command;
use crate::math::finite_or64;

/// One recorded action.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TakeEvent {
    /// Output frame index, counted from the start of the recording (exact, integer).
    pub at: u64,
    /// The same instant in seconds (`at / rate`), for a timeline or a Playlist.
    pub seconds: f64,
    /// The command that was applied at that frame.
    pub command: Command,
}

/// The recorded list of actions, with the rate at which their times are measured.
#[derive(Clone, Debug)]
pub struct Take {
    rate: u32,
    events: Vec<TakeEvent>,
    capacity: usize,
    overflow: bool,
    /// Controls as they were when the recording started, so that a replay on a reset mixer
    /// reproduces the same starting state without the caller having to set them again.
    setup: Vec<Command>,
}

impl Default for Take {
    fn default() -> Self {
        Self::new(48_000, 0)
    }
}

impl Take {
    /// An empty take at `rate` Hz with room for `capacity` events, allocated once.
    pub fn new(rate: u32, capacity: usize) -> Self {
        Self { rate: rate.max(1), events: Vec::with_capacity(capacity), capacity, overflow: false, setup: Vec::new() }
    }

    /// The output rate of the recording, in Hz.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// The events in the order they were applied. Times never go backwards.
    pub fn events(&self) -> &[TakeEvent] {
        &self.events
    }

    /// Number of recorded events.
    pub fn len(&self) -> usize {
        self.events.len()
    }

    /// True when no event was recorded.
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// Room reserved for events.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// True when an action could not be recorded because the reserved room was full.
    pub fn overflow(&self) -> bool {
        self.overflow
    }

    /// The exact frame of the last recorded event (0 for an empty take).
    pub fn duration_frames(&self) -> u64 {
        self.events.last().map_or(0, |e| e.at)
    }

    /// The time in seconds of the last recorded event.
    pub fn duration_seconds(&self) -> f64 {
        self.duration_frames() as f64 / self.rate as f64
    }

    /// Appends one action at `at` frames from the start of the recording. Returns `false` (and
    /// marks the take as overflowed) when the reserved room is full; never allocates.
    pub fn push(&mut self, at: u64, command: Command) -> bool {
        if self.events.len() >= self.capacity {
            self.overflow = true;
            return false;
        }
        let seconds = finite_or64(at as f64 / self.rate as f64, 0.0);
        self.events.push(TakeEvent { at, seconds, command });
        true
    }

    /// Removes every event without freeing the reserved room.
    pub fn clear(&mut self) {
        self.events.clear();
        self.overflow = false;
    }

    /// The controls as they were when the recording started (applied before the first event on
    /// replay). This is not part of the visible event list; it is the starting state of the set.
    pub(crate) fn setup(&self) -> &[Command] {
        &self.setup
    }

    pub(crate) fn set_setup(&mut self, setup: Vec<Command>) {
        self.setup = setup;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::DeckCommand;

    #[test]
    fn a_take_keeps_exact_frames_and_overflows_without_allocating() {
        let mut take = Take::new(48_000, 2);
        assert!(take.is_empty());
        assert_eq!(take.capacity(), 2);
        assert!(take.push(0, Command::deck(0, DeckCommand::Play)));
        assert!(take.push(24_000, Command::deck(0, DeckCommand::Pause)));
        assert!(!take.push(48_000, Command::deck(1, DeckCommand::Play)));
        assert!(take.overflow());
        assert_eq!(take.len(), 2);
        assert_eq!(take.events()[1].at, 24_000);
        assert_eq!(take.events()[1].seconds, 0.5);
        assert_eq!(take.duration_frames(), 24_000);
        assert_eq!(take.duration_seconds(), 0.5);
        assert_eq!(take.rate(), 48_000);
        take.clear();
        assert!(take.is_empty());
        assert!(!take.overflow());
        assert_eq!(take.capacity(), 2);
    }
}
