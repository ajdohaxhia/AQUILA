// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA
//
// The DJ mixer: up to four decks, a crossfader with three curves, channel and master volumes, a
// master output and a headphone output with a cue blend, tempo and phase sync between decks, and
// the lock-free command path plus Take recording and replay.
//
// Sources: standard DJ mixer architecture (crossfader curves as in [crate::math]); the sync design
// follows beat-grid phase locking (M. Müller, "Fundamentals of Music Processing", Springer 2015,
// chapter 3); the command ring is a Vyukov bounded queue built from atomics (D. Vyukov, "Bounded
// MPMC queue", 1024cores.net, 2010).

use std::sync::Arc;

use crate::control::{Command, CommandQueue, CommandSender, DeckCommand, MixerCommand, PitchRange};
use crate::deck::Deck;
use crate::math::{CrossfaderCurve, GAIN_RAMP_MS, GainRamp, SYNC_PHASE_TOLERANCE_SECONDS, clamp_finite, sample_or_zero};
use crate::take::{Take, TakeEvent};
use crate::track::Track;
use crate::MAX_DECKS;

/// Internal render chunk, in frames. Controls and sync links are updated at most this often; the
/// audio path splits Take replay events exactly between chunks.
pub const MIXER_CHUNK: usize = 256;
/// Capacity of the command queue that controllers send to.
pub const COMMAND_CAPACITY: usize = 1024;
/// Capacity of the journal that records direct control calls between process calls.
pub const JOURNAL_CAPACITY: usize = 4096;

/// A continuous tempo and phase link from one deck (the slave) to another (the master).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SyncLink {
    /// Deck index that sets the tempo and the beat phase.
    pub master: u8,
    /// Follow the master's tempo (pitch fader).
    pub tempo: bool,
    /// Also keep the beat phase aligned while both decks play.
    pub phase: bool,
}

/// One step of the replay timeline.
#[derive(Clone, Debug)]
struct ReplayState {
    events: Vec<TakeEvent>,
    next: usize,
    start_frame: u64,
}

/// What a take recorder keeps between blocks.
#[derive(Debug)]
struct Recorder {
    take: Take,
    start: u64,
}

/// The DJ mixer. Create it with [`Mixer::new`] or [`Mixer::with_tracks`], load tracks on its four
/// decks (or use two of them), send controls either directly to the decks ([`Mixer::deck_mut`]) or
/// through the lock-free queue ([`Mixer::send`], [`Mixer::sender`]), and call
/// [`Mixer::process`] to render stereo master and headphone outputs.
pub struct Mixer {
    rate: u32,
    decks: [Deck; MAX_DECKS],
    crossfader: f32,
    curve: CrossfaderCurve,
    deck_volume: [f32; MAX_DECKS],
    master_volume: f32,
    cue_mix: f32,
    cue_monitor: [bool; MAX_DECKS],
    links: [Option<SyncLink>; MAX_DECKS],
    frame: u64,
    commands: Arc<CommandQueue>,
    journal: Arc<CommandQueue>,
    recording: Option<Recorder>,
    replay: Option<ReplayState>,
    deck_l: [Vec<f32>; MAX_DECKS],
    deck_r: [Vec<f32>; MAX_DECKS],
    /// How much of each deck goes to the master and to the headphones. A fader is heard moving, not in steps.
    to_master: [GainRamp; MAX_DECKS],
    to_cue: [GainRamp; MAX_DECKS],
    /// Nothing was rendered yet: the gains are where the controls are.
    fresh: bool,
    /// The loudest of the last block: each deck behind its volume, and the master.
    deck_peak: [f32; MAX_DECKS],
    master_peak: f32,
    /// Each deck's share of the master, when somebody wants it ([`Mixer::keep_apart`]).
    apart: Option<[Vec<f32>; MAX_DECKS]>,
}

impl std::fmt::Debug for Mixer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Mixer")
            .field("rate", &self.rate)
            .field("crossfader", &self.crossfader)
            .field("curve", &self.curve)
            .field("deck_volume", &self.deck_volume)
            .field("master_volume", &self.master_volume)
            .field("cue_mix", &self.cue_mix)
            .field("frame", &self.frame)
            .field("recording", &self.recording.is_some())
            .field("replaying", &self.replay.is_some())
            .finish()
    }
}

impl Mixer {
    /// A mixer at `rate` Hz with four empty decks (silent until tracks are loaded) and neutral
    /// controls: crossfader at deck A, all volumes at 1, headphone blend 0, no cue monitors, no
    /// sync links, crossfader curve [`CrossfaderCurve::Smooth`].
    pub fn new(rate: u32) -> Self {
        let rate = rate.clamp(1000, 768_000);
        let commands = Arc::new(CommandQueue::new(COMMAND_CAPACITY));
        let journal = Arc::new(CommandQueue::new(JOURNAL_CAPACITY));
        let decks: [Deck; MAX_DECKS] = std::array::from_fn(|_| Deck::empty(rate));
        let mut mixer = Self {
            rate,
            decks,
            crossfader: 0.0,
            curve: CrossfaderCurve::Smooth,
            deck_volume: [1.0; MAX_DECKS],
            master_volume: 1.0,
            cue_mix: 0.0,
            cue_monitor: [false; MAX_DECKS],
            links: [None; MAX_DECKS],
            frame: 0,
            commands,
            journal,
            recording: None,
            replay: None,
            deck_l: std::array::from_fn(|_| vec![0.0; MIXER_CHUNK]),
            deck_r: std::array::from_fn(|_| vec![0.0; MIXER_CHUNK]),
            to_master: [GainRamp::new(0.0); MAX_DECKS],
            to_cue: [GainRamp::new(0.0); MAX_DECKS],
            fresh: true,
            deck_peak: [0.0; MAX_DECKS],
            master_peak: 0.0,
            apart: None,
        };
        for (i, deck) in mixer.decks.iter_mut().enumerate() {
            deck.attach_journal(i as u8, Arc::clone(&mixer.journal));
        }
        mixer
    }

    /// Puts `with` in the place of a deck and gives that one back through `with`: how the audio thread, which must not
    /// make or throw away anything, puts on a record that was made ready elsewhere. The controls set on `with` stay.
    pub fn swap_deck(&mut self, deck: usize, with: &mut Deck) -> bool {
        let Some(place) = self.decks.get_mut(deck) else { return false };
        with.attach_journal(deck as u8, Arc::clone(&self.journal));
        std::mem::swap(place, with);
        true
    }

    /// Puts only the record of `with` in the place of a deck's, which goes on exactly where it is and as it is set: for the
    /// same song with its parts apart, while it plays. The record before is given back through `with`.
    pub fn swap_record(&mut self, deck: usize, with: &mut Deck) -> bool {
        self.decks.get_mut(deck).is_some_and(|d| d.swap_record(with))
    }

    /// The loudest a deck was in the last block, behind its volume and before the crossfader.
    pub fn deck_peak(&self, deck: usize) -> f32 {
        self.deck_peak.get(deck).copied().unwrap_or(0.0)
    }

    /// The loudest the master was in the last block.
    pub fn master_peak(&self) -> f32 {
        self.master_peak
    }

    /// Whether each deck's share of the master is kept as well, to render a set again with every record on its own.
    /// It allocates: not for the audio thread.
    pub fn keep_apart(&mut self, on: bool) {
        self.apart = on.then(Default::default);
    }

    /// What each deck gave to the master since this was last asked, interleaved. All of them together are the master.
    pub fn take_apart(&mut self) -> [Vec<f32>; MAX_DECKS] {
        self.apart.as_mut().map(std::mem::take).unwrap_or_default()
    }

    /// A mixer at `rate` Hz with the first `tracks.len()` decks loaded (at most four).
    pub fn with_tracks(rate: u32, tracks: &[Track]) -> Self {
        let mut mixer = Self::new(rate);
        for (i, track) in tracks.iter().take(MAX_DECKS).enumerate() {
            mixer.load_track(i, track.clone());
        }
        mixer
    }

    /// Loads `track` on `deck` (0..4). Loading is setup, not a recorded action. Returns `false`
    /// for a deck index out of range.
    pub fn load_track(&mut self, deck: usize, track: Track) -> bool {
        match self.decks.get_mut(deck) {
            Some(d) => {
                d.load(track);
                true
            }
            None => false,
        }
    }

    /// The same as [`Mixer::load_track`].
    pub fn set_track(&mut self, deck: usize, track: Track) -> bool {
        self.load_track(deck, track)
    }

    /// The deck with index `deck`, if it exists.
    pub fn deck(&self, deck: usize) -> Option<&Deck> {
        self.decks.get(deck)
    }

    /// The deck with index `deck`, if it exists, for direct control.
    pub fn deck_mut(&mut self, deck: usize) -> Option<&mut Deck> {
        self.decks.get_mut(deck)
    }

    /// The four decks.
    pub fn decks(&self) -> &[Deck; MAX_DECKS] {
        &self.decks
    }

    /// The output rate in Hz.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Number of output frames rendered so far (since construction or the last [`Mixer::reset`]).
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// The same in seconds.
    pub fn elapsed_seconds(&self) -> f64 {
        self.frame as f64 / self.rate as f64
    }

    // ---------------------------------------------------------------------------------------
    // Commands
    // ---------------------------------------------------------------------------------------

    /// Sends a command through the lock-free queue; the mixer applies it at the start of the next
    /// [`Mixer::process`] block. Returns `false` when the queue is full.
    pub fn send(&self, command: Command) -> bool {
        self.commands.push(command)
    }

    /// Sends a deck command through the queue.
    pub fn send_deck(&self, deck: u8, command: DeckCommand) -> bool {
        self.commands.push(Command::Deck { deck, command })
    }

    /// Sends a mixer command through the queue.
    pub fn send_mixer(&self, command: MixerCommand) -> bool {
        self.commands.push(Command::Mixer(command))
    }

    /// A cloneable handle that can send commands from another thread.
    pub fn sender(&self) -> CommandSender {
        CommandSender::new(Arc::clone(&self.commands))
    }

    /// Room in the command queue.
    pub fn command_capacity(&self) -> usize {
        self.commands.capacity()
    }

    /// Number of commands waiting in the queue.
    pub fn command_len(&self) -> usize {
        self.commands.len()
    }

    fn journal_mixer(&self, command: MixerCommand) {
        let _ = self.journal.push(Command::Mixer(command));
    }

    // ---------------------------------------------------------------------------------------
    // Mixer controls (direct calls; each is journaled so a Take records it)
    // ---------------------------------------------------------------------------------------

    /// Crossfader position: 0 = deck A (deck 0) alone, 1 = deck B (deck 1) alone. Decks 2 and 3
    /// are not affected by the crossfader (they play through their own channel volume).
    pub fn set_crossfader(&mut self, position: f32) {
        self.set_crossfader_internal(position);
        self.journal_mixer(MixerCommand::Crossfade(position));
    }

    fn set_crossfader_internal(&mut self, position: f32) {
        self.crossfader = clamp_finite(position, 0.0, 1.0, 0.0);
    }

    /// The crossfader position, 0..1.
    pub fn crossfader(&self) -> f32 {
        self.crossfader
    }

    /// Selects the crossfader curve.
    pub fn set_crossfader_curve(&mut self, curve: CrossfaderCurve) {
        self.curve = curve;
        self.journal_mixer(MixerCommand::CrossfaderCurve(curve));
    }

    /// The crossfader curve.
    pub fn crossfader_curve(&self) -> CrossfaderCurve {
        self.curve
    }

    /// Sets a deck's channel volume (linear, clamped to 0..2). Returns `false` for a bad index.
    pub fn set_deck_volume(&mut self, deck: usize, gain: f32) -> bool {
        if deck >= MAX_DECKS {
            return false;
        }
        self.deck_volume[deck] = clamp_finite(gain, 0.0, 2.0, 1.0);
        self.journal_mixer(MixerCommand::DeckVolume { deck: deck as u8, gain });
        true
    }

    /// A deck's channel volume (1.0 for a bad index).
    pub fn deck_volume(&self, deck: usize) -> f32 {
        self.deck_volume.get(deck).copied().unwrap_or(1.0)
    }

    /// Sets the master volume (linear, clamped to 0..2).
    pub fn set_master_volume(&mut self, gain: f32) {
        self.master_volume = clamp_finite(gain, 0.0, 2.0, 1.0);
        self.journal_mixer(MixerCommand::MasterVolume(gain));
    }

    /// The master volume.
    pub fn master_volume(&self) -> f32 {
        self.master_volume
    }

    /// Headphone blend: 0 = cued decks only, 1 = master only (clamped to 0..1).
    pub fn set_cue_mix(&mut self, mix: f32) {
        self.cue_mix = clamp_finite(mix, 0.0, 1.0, 0.0);
        self.journal_mixer(MixerCommand::CueMix(mix));
    }

    /// The headphone blend.
    pub fn cue_mix(&self) -> f32 {
        self.cue_mix
    }

    /// Includes or excludes a deck in the headphone bus , before its volume and the crossfader.
    pub fn set_cue_monitor(&mut self, deck: usize, on: bool) -> bool {
        if deck >= MAX_DECKS {
            return false;
        }
        self.cue_monitor[deck] = on;
        self.journal_mixer(MixerCommand::CueMonitor { deck: deck as u8, on });
        true
    }

    /// True when `deck` is in the headphone bus.
    pub fn cue_monitor(&self, deck: usize) -> bool {
        self.cue_monitor.get(deck).copied().unwrap_or(false)
    }

    // ---------------------------------------------------------------------------------------
    // Tempo and phase sync
    // ---------------------------------------------------------------------------------------

    fn valid_pair(&self, master: usize, slave: usize) -> bool {
        master < MAX_DECKS
            && slave < MAX_DECKS
            && master != slave
            && self.decks[master].track().is_some()
            && self.decks[slave].track().is_some()
    }

    /// Links `slave` to `master`: the slave follows the master's tempo and, while both play, its
    /// beat phase. The link stays until [`Mixer::unsync`]. Returns `false` for a bad pair.
    pub fn sync(&mut self, master: usize, slave: usize) -> bool {
        if !self.valid_pair(master, slave) {
            return false;
        }
        self.links[slave] = Some(SyncLink { master: master as u8, tempo: true, phase: true });
        self.apply_sync_now(master, slave, true, true);
        self.journal_mixer(MixerCommand::Sync { master: master as u8, slave: slave as u8, tempo: true, phase: true });
        true
    }

    /// Links `slave` to `master` for tempo only (no phase lock).
    pub fn sync_tempo(&mut self, master: usize, slave: usize) -> bool {
        if !self.valid_pair(master, slave) {
            return false;
        }
        self.links[slave] = Some(SyncLink { master: master as u8, tempo: true, phase: false });
        self.apply_sync_now(master, slave, true, false);
        self.journal_mixer(MixerCommand::Sync { master: master as u8, slave: slave as u8, tempo: true, phase: false });
        true
    }

    /// Aligns `slave`'s beat phase to `master` once, without changing the tempo link.
    pub fn sync_phase(&mut self, master: usize, slave: usize) -> bool {
        if !self.valid_pair(master, slave) {
            return false;
        }
        self.apply_phase(master, slave);
        self.journal_mixer(MixerCommand::AlignPhase { master: master as u8, slave: slave as u8 });
        true
    }

    /// Removes `slave`'s link to its master. Returns `false` for a bad index.
    pub fn unsync(&mut self, slave: usize) -> bool {
        if slave >= MAX_DECKS {
            return false;
        }
        self.links[slave] = None;
        self.journal_mixer(MixerCommand::Unsync { slave: slave as u8 });
        true
    }

    /// The link of `slave`, if any.
    pub fn sync_link(&self, slave: usize) -> Option<SyncLink> {
        self.links.get(slave).copied().flatten()
    }

    fn apply_tempo(&mut self, master: usize, slave: usize) {
        let master_bpm = self.decks[master].effective_bpm();
        let slave_bpm = self.decks[slave].base_bpm();
        if master_bpm > 0.0 && slave_bpm > 0.0 {
            // A record of 85 beats a minute goes with one of 170 as it is: the nearest way, by halves and doubles.
            let ratio = master_bpm / slave_bpm;
            let ratio = ratio / (ratio.log2().round()).exp2();
            let _ = self.decks[slave].set_tempo_ratio(ratio);
        }
    }

    fn apply_phase(&mut self, master: usize, slave: usize) {
        if self.decks[master].track().is_none() || self.decks[slave].track().is_none() {
            return;
        }
        let share = self.decks[slave].beats_to_one_of(&self.decks[master]);
        let phase = (self.decks[master].beat_position() * share).rem_euclid(1.0);
        self.decks[slave].align_phase_to(phase);
    }

    fn apply_sync_now(&mut self, master: usize, slave: usize, tempo: bool, phase: bool) {
        if tempo {
            self.apply_tempo(master, slave);
        }
        if phase {
            self.apply_phase(master, slave);
        }
    }

    /// Continuous tempo and phase lock, called at the start of every render chunk. It runs the
    /// same way during live playback and during a Take replay, so replay is deterministic.
    fn update_links(&mut self) {
        for slave in 0..MAX_DECKS {
            let Some(link) = self.links[slave] else { continue };
            let master = link.master as usize;
            if master >= MAX_DECKS || master == slave {
                continue;
            }
            if link.tempo {
                self.apply_tempo(master, slave);
            }
            if link.tempo && link.phase {
                let master_playing = self.decks[master].is_playing();
                let slave_playing = self.decks[slave].is_playing();
                let free = !self.decks[master].held() && !self.decks[slave].held();
                if master_playing && slave_playing && free {
                    let error = self.decks[slave].phase_error_seconds(&self.decks[master]).abs();
                    if error > SYNC_PHASE_TOLERANCE_SECONDS {
                        self.apply_phase(master, slave);
                    }
                }
            }
        }
    }

    /// The beat-phase error of `slave` against `master` in seconds (positive = slave ahead).
    pub fn phase_error_seconds(&self, master: usize, slave: usize) -> Option<f64> {
        if !self.valid_pair(master, slave) {
            return None;
        }
        Some(self.decks[slave].phase_error_seconds(&self.decks[master]))
    }

    // ---------------------------------------------------------------------------------------
    // Takes
    // ---------------------------------------------------------------------------------------

    /// Starts recording a [`Take`] with room for `capacity` actions (reserved now, so recording
    /// never allocates in the audio path). Actions applied at the current frame or later are
    /// recorded with their exact output frame. Returns `false` when already recording.
    pub fn start_recording(&mut self, capacity: usize) -> bool {
        if self.recording.is_some() {
            return false;
        }
        // Direct actions from before the recording started are already applied; drop them.
        while self.journal.pop().is_some() {}
        let capacity = if capacity == 0 { 4096 } else { capacity };
        let mut take = Take::new(self.rate, capacity);
        // Remember the controls as they are now: a replay on a reset mixer starts from the same
        // state even if the caller set faders, pitch, EQ or cue points before pressing record.
        take.set_setup(self.capture_setup());
        self.recording = Some(Recorder { take, start: self.frame });
        true
    }

    /// The commands that bring a reset mixer back to the current control state. Used as the
    /// starting state of a Take. Loops and an in-progress fade are not part of it: start a loop
    /// inside the take, not before it.
    fn capture_setup(&self) -> Vec<Command> {
        let mut commands = Vec::new();
        let mut mixer = |command: MixerCommand| commands.push(Command::Mixer(command));
        mixer(MixerCommand::Crossfade(self.crossfader));
        mixer(MixerCommand::CrossfaderCurve(self.curve));
        for deck in 0..MAX_DECKS {
            if self.deck_volume[deck] != 1.0 {
                mixer(MixerCommand::DeckVolume { deck: deck as u8, gain: self.deck_volume[deck] });
            }
            if self.cue_monitor[deck] {
                mixer(MixerCommand::CueMonitor { deck: deck as u8, on: true });
            }
            if let Some(link) = self.links[deck] {
                mixer(MixerCommand::Sync {
                    master: link.master,
                    slave: deck as u8,
                    tempo: link.tempo,
                    phase: link.phase,
                });
            }
        }
        if self.master_volume != 1.0 {
            mixer(MixerCommand::MasterVolume(self.master_volume));
        }
        if self.cue_mix != 0.0 {
            mixer(MixerCommand::CueMix(self.cue_mix));
        }
        for (index, deck) in self.decks.iter().enumerate() {
            let d = index as u8;
            let mut deck_command = |command: DeckCommand| commands.push(Command::Deck { deck: d, command });
            // Start from a known stopped state, then set the controls and the playhead.
            deck_command(DeckCommand::Pause);
            if deck.pitch_range() != PitchRange::Eight {
                deck_command(DeckCommand::PitchRange(deck.pitch_range()));
            }
            if deck.pitch_percent() != 0.0 {
                deck_command(DeckCommand::PitchPercent(deck.pitch_percent()));
            }
            if deck.nudge_amount() != 0.0 {
                deck_command(DeckCommand::Nudge(deck.nudge_amount()));
            }
            if deck.key_lock() {
                deck_command(DeckCommand::KeyLock(true));
            }
            if deck.reverse() {
                deck_command(DeckCommand::Reverse(true));
            }
            if deck.slip() {
                deck_command(DeckCommand::Slip(true));
            }
            for band in [crate::filter::EqBand::Low, crate::filter::EqBand::Mid, crate::filter::EqBand::High] {
                if deck.eq_gain(band) != 0.0 {
                    deck_command(DeckCommand::EqGain { band, db: deck.eq_gain(band) });
                }
                if deck.eq_killed(band) {
                    deck_command(DeckCommand::EqKill { band, on: true });
                }
            }
            let filter_kind = deck.filter_kind();
            if filter_kind != crate::control::FilterKind::Off {
                deck_command(DeckCommand::FilterKind(filter_kind));
            }
            if deck.filter_cutoff() != 1000.0 {
                deck_command(DeckCommand::FilterCutoff(deck.filter_cutoff()));
            }
            if deck.filter_q() != crate::filter::FILTER_Q {
                deck_command(DeckCommand::FilterQ(deck.filter_q()));
            }
            for part in 0..deck.part_count() {
                if deck.part_gain(part) != 1.0 {
                    deck_command(DeckCommand::PartGain { part: part as u8, gain: deck.part_gain(part) });
                }
            }
            for slot in 0..crate::MEMORY_CUES {
                if let Some(frame) = deck.memory_cue(slot) {
                    deck_command(DeckCommand::SeekFrame(frame as f32));
                    deck_command(DeckCommand::SetMemoryCue(slot as u8));
                }
            }
            if deck.cue_point() != 0.0 {
                deck_command(DeckCommand::SetCuePointAt(deck.cue_point() as f32));
            }
            deck_command(DeckCommand::SeekFrame(deck.position() as f32));
            if deck.is_playing() {
                deck_command(DeckCommand::Play);
            }
        }
        commands
    }

    /// Stops recording and returns the take (or `None` when not recording).
    pub fn stop_recording(&mut self) -> Option<Take> {
        self.recording.take().map(|r| r.take)
    }

    /// True while recording a take.
    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    /// The take being recorded, for inspection (for example the number of events so far).
    pub fn take_in_progress(&self) -> Option<&Take> {
        self.recording.as_ref().map(|r| &r.take)
    }

    fn record(&mut self, command: Command) {
        if let Some(recorder) = &mut self.recording {
            let at = self.frame.saturating_sub(recorder.start);
            recorder.take.push(at, command);
        }
    }

    /// Starts replaying `take` at the current frame (usually after [`Mixer::reset`]). While a
    /// take is replaying, its events are applied at their exact frames, live queued commands and
    /// the journal are ignored, and the outputs are the same as the recorded run (within float
    /// rounding; the engine is deterministic, so normally bit for bit). Returns `true`.
    pub fn start_replay(&mut self, take: &Take) -> bool {
        while self.journal.pop().is_some() {}
        while self.commands.pop().is_some() {}
        // Put the mixer and its decks back into the state they had when the recording started.
        for command in take.setup() {
            self.apply_command(*command);
        }
        let events = take.events().to_vec();
        self.replay = Some(ReplayState { events, next: 0, start_frame: self.frame });
        true
    }

    /// Plays a [`Take`] again from the top: resets the mixer to its starting state (keeping the
    /// loaded tracks) and then replays every recorded action at its exact frame.
    pub fn play_take(&mut self, take: &Take) -> bool {
        self.reset();
        self.start_replay(take)
    }

    /// Stops replaying a take.
    pub fn stop_replay(&mut self) {
        self.replay = None;
    }

    /// True while a take is replaying.
    pub fn is_replaying(&self) -> bool {
        self.replay.is_some()
    }

    /// Returns the mixer and its decks to their starting state (keeping the loaded tracks),
    /// clears the queues and stops any recording or replay, and resets the frame counter to 0.
    pub fn reset(&mut self) {
        for deck in &mut self.decks {
            deck.reset();
        }
        self.crossfader = 0.0;
        self.curve = CrossfaderCurve::Smooth;
        self.deck_volume = [1.0; MAX_DECKS];
        self.master_volume = 1.0;
        self.cue_mix = 0.0;
        self.cue_monitor = [false; MAX_DECKS];
        self.links = [None; MAX_DECKS];
        self.fresh = true;
        self.frame = 0;
        self.recording = None;
        self.replay = None;
        while self.commands.pop().is_some() {}
        while self.journal.pop().is_some() {}
    }

    // ---------------------------------------------------------------------------------------
    // Audio
    // ---------------------------------------------------------------------------------------

    /// Renders stereo output into two interleaved buffers (`L, R, L, R, ...`): `master` is the
    /// main output, `cue` is the headphones. The number of frames is the longer buffer's frames;
    /// a buffer that is too short is simply not written past its end. Never allocates, never
    /// locks, never panics.
    pub fn process(&mut self, master: &mut [f32], cue: &mut [f32]) {
        let master_frames = master.len() / 2;
        let cue_frames = cue.len() / 2;
        let frames = master_frames.max(cue_frames);
        let mut done = 0usize;
        (self.deck_peak, self.master_peak) = ([0.0; MAX_DECKS], 0.0);
        while done < frames {
            let remaining = frames - done;
            if self.replay.is_some() {
                self.discard_live();
                self.apply_due_replay_events();
            } else {
                self.flush_live();
                self.update_links();
            }
            let mut n = remaining.min(MIXER_CHUNK);
            if let Some(replay) = &self.replay {
                let elapsed = self.frame.saturating_sub(replay.start_frame);
                if let Some(event) = replay.events.get(replay.next) {
                    let due = event.at.saturating_sub(elapsed);
                    if due == 0 {
                        // Events at this frame were just applied; re-check before rendering.
                        continue;
                    }
                    n = n.min(due as usize);
                }
            }
            self.render(master, cue, done, n);
            self.frame += n as u64;
            done += n;
        }
        if master.len() % 2 == 1 {
            if let Some(last) = master.last_mut() {
                *last = 0.0;
            }
        }
        if cue.len() % 2 == 1 {
            if let Some(last) = cue.last_mut() {
                *last = 0.0;
            }
        }
    }

    fn discard_live(&mut self) {
        while self.journal.pop().is_some() {}
        while self.commands.pop().is_some() {}
    }

    fn flush_live(&mut self) {
        while let Some(command) = self.journal.pop() {
            self.record(command);
        }
        while let Some(command) = self.commands.pop() {
            self.apply_command(command);
            self.record(command);
        }
    }

    fn apply_due_replay_events(&mut self) {
        loop {
            let next = match &self.replay {
                Some(replay) => {
                    let elapsed = self.frame.saturating_sub(replay.start_frame);
                    match replay.events.get(replay.next) {
                        Some(event) if event.at <= elapsed => Some((replay.next, event.command)),
                        _ => None,
                    }
                }
                None => None,
            };
            let Some((index, command)) = next else { return };
            self.apply_command(command);
            if let Some(replay) = &mut self.replay {
                replay.next = index + 1;
            }
        }
    }

    fn apply_command(&mut self, command: Command) {
        match command {
            Command::Deck { deck, command } => {
                if let Some(d) = self.decks.get_mut(deck as usize) {
                    d.apply_command(command);
                }
            }
            Command::Mixer(command) => self.apply_mixer_command(command),
        }
    }

    fn apply_mixer_command(&mut self, command: MixerCommand) {
        match command {
            MixerCommand::Crossfade(position) => self.set_crossfader_internal(position),
            MixerCommand::CrossfaderCurve(curve) => self.curve = curve,
            MixerCommand::DeckVolume { deck, gain } => {
                if let Some(v) = self.deck_volume.get_mut(deck as usize) {
                    *v = clamp_finite(gain, 0.0, 2.0, 1.0);
                }
            }
            MixerCommand::MasterVolume(gain) => self.master_volume = clamp_finite(gain, 0.0, 2.0, 1.0),
            MixerCommand::CueMix(mix) => self.cue_mix = clamp_finite(mix, 0.0, 1.0, 0.0),
            MixerCommand::CueMonitor { deck, on } => {
                if let Some(v) = self.cue_monitor.get_mut(deck as usize) {
                    *v = on;
                }
            }
            MixerCommand::Sync { master, slave, tempo, phase } => {
                let (m, s) = (master as usize, slave as usize);
                if m < MAX_DECKS && s < MAX_DECKS && m != s {
                    if tempo || phase {
                        self.links[s] = Some(SyncLink { master, tempo, phase });
                        self.apply_sync_now(m, s, tempo, phase);
                    } else {
                        self.links[s] = None;
                    }
                }
            }
            MixerCommand::AlignPhase { master, slave } => {
                let (m, s) = (master as usize, slave as usize);
                if m < MAX_DECKS && s < MAX_DECKS && m != s {
                    self.apply_phase(m, s);
                }
            }
            MixerCommand::Unsync { slave } => {
                if let Some(link) = self.links.get_mut(slave as usize) {
                    *link = None;
                }
            }
        }
    }

    fn render(&mut self, master: &mut [f32], cue: &mut [f32], offset: usize, n: usize) {
        {
            let Self { decks, deck_l, deck_r, .. } = self;
            for d in 0..MAX_DECKS {
                decks[d].process(&mut deck_l[d][..n], &mut deck_r[d][..n]);
            }
        }
        let (gain_a, gain_b) = self.curve.gains(self.crossfader);
        let cross = [gain_a, gain_b, 1.0, 1.0];
        let ramp = (GAIN_RAMP_MS / 1000.0 * f64::from(self.rate)).round().max(1.0) as u32;
        for d in 0..MAX_DECKS {
            let master = self.deck_volume[d] * cross[d] * self.master_volume;
            let cue = if self.cue_monitor[d] { 1.0 } else { 0.0 };
            for (gain, to) in [(&mut self.to_master[d], master), (&mut self.to_cue[d], cue)] {
                if self.fresh {
                    gain.set_now(to);
                } else if gain.target() != to {
                    gain.set_target(to, ramp);
                }
            }
        }
        self.fresh = false;
        let cue_bus_gain = 1.0 - self.cue_mix;
        let cue_master_gain = self.cue_mix;
        let master_frames = master.len() / 2;
        let cue_frames = cue.len() / 2;
        for i in 0..n {
            let mut ml = 0.0f32;
            let mut mr = 0.0f32;
            let mut cl = 0.0f32;
            let mut cr = 0.0f32;
            for d in 0..MAX_DECKS {
                let l = self.deck_l[d][i];
                let r = self.deck_r[d][i];
                let mg = self.to_master[d].next();
                let cg = self.to_cue[d].next();
                ml += l * mg;
                mr += r * mg;
                // The headphones hear a record before its fader is up.
                cl += l * cg;
                cr += r * cg;
                let peak = l.abs().max(r.abs()) * self.deck_volume[d];
                if peak > self.deck_peak[d] {
                    self.deck_peak[d] = peak;
                }
                if let Some(apart) = &mut self.apart {
                    apart[d].extend([sample_or_zero(l * mg), sample_or_zero(r * mg)]);
                }
            }
            let out_m_l = sample_or_zero(ml);
            let out_m_r = sample_or_zero(mr);
            self.master_peak = self.master_peak.max(out_m_l.abs()).max(out_m_r.abs());
            let out_c_l = sample_or_zero(cue_bus_gain * cl + cue_master_gain * out_m_l);
            let out_c_r = sample_or_zero(cue_bus_gain * cr + cue_master_gain * out_m_r);
            let frame = offset + i;
            if frame < master_frames {
                master[frame * 2] = out_m_l;
                master[frame * 2 + 1] = out_m_r;
            }
            if frame < cue_frames {
                cue[frame * 2] = out_c_l;
                cue[frame * 2 + 1] = out_c_r;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::track::Grid;

    fn dc_track(value: f32, seconds: f64, rate: u32, bpm: f64) -> Track {
        let n = (seconds * rate as f64) as usize;
        Track::new([vec![value; n], vec![value; n]], rate, Grid::new(0.0, bpm))
    }

    fn render(mixer: &mut Mixer, frames: usize) -> (Vec<f32>, Vec<f32>) {
        let mut master = vec![0.0f32; frames * 2];
        let mut cue = vec![0.0f32; frames * 2];
        mixer.process(&mut master, &mut cue);
        (master, cue)
    }

    #[test]
    fn routing_crossfader_volumes_cue_and_headphone_blend() {
        let rate = 48000;
        let tracks = [
            dc_track(0.1, 0.2, rate, 120.0),
            dc_track(0.2, 0.2, rate, 120.0),
            dc_track(0.4, 0.2, rate, 120.0),
            dc_track(0.0, 0.2, rate, 120.0),
        ];
        let mut mixer = Mixer::with_tracks(rate, &tracks);
        for d in 0..4 {
            mixer.deck_mut(d).unwrap().play();
        }
        // Crossfader at A: decks A and C sound; B is silent.
        let (master, cue) = render(&mut mixer, 256);
        assert!((master[500] - 0.5).abs() < 1e-6, "{}", master[500]);
        assert!((cue[500] - 0.0).abs() < 1e-6);
        // Cue B in the headphones, not in the master.
        mixer.set_cue_monitor(1, true);
        let (master, cue) = render(&mut mixer, 256);
        assert!((master[500] - 0.5).abs() < 1e-6);
        assert!((cue[500] - 0.2).abs() < 1e-6);
        // Crossfader at B with constant-power curve: A silent, B at 0.2, C at 0.4.
        mixer.set_crossfader(1.0);
        mixer.set_crossfader_curve(CrossfaderCurve::Constant);
        let (master, cue) = render(&mut mixer, 256);
        assert!((master[500] - 0.6).abs() < 1e-6, "{}", master[500]);
        assert!((cue[500] - 0.2).abs() < 1e-6);
        // Headphone blend to master only.
        mixer.set_cue_mix(1.0);
        let (master, cue) = render(&mut mixer, 256);
        assert!((master[500] - 0.6).abs() < 1e-6);
        assert!((cue[500] - 0.6).abs() < 1e-6);
        // Channel and master volumes.
        mixer.set_deck_volume(1, 0.5);
        mixer.set_master_volume(0.5);
        let (master, _) = render(&mut mixer, 256);
        // Crossfader at B: deck 1 at 0.2 * 0.5 plus deck 2 at 0.4, all times master 0.5.
        assert!((master[500] - 0.25).abs() < 1e-6, "{}", master[500]);
        assert!(mixer.set_deck_volume(9, 1.0) == false);
        assert!(mixer.set_cue_monitor(9, true) == false);
    }

    #[test]
    fn commands_from_the_queue_drive_the_mixer_and_decks() {
        let rate = 48000;
        let mut mixer = Mixer::with_tracks(rate, &[dc_track(0.25, 0.5, rate, 120.0), dc_track(0.5, 0.5, rate, 120.0)]);
        assert!(mixer.send_deck(0, DeckCommand::Play));
        assert!(mixer.send_deck(1, DeckCommand::Play));
        assert!(mixer.send_mixer(MixerCommand::Crossfade(1.0)));
        let (master, _) = render(&mut mixer, 512);
        assert!((master[100] - 0.5).abs() < 1e-6, "{}", master[100]);
        assert!(mixer.deck(0).unwrap().is_playing());
        assert!(mixer.deck(1).unwrap().is_playing());
        // Commands for bad decks are ignored.
        assert!(mixer.send(Command::Deck { deck: 9, command: DeckCommand::Play }));
        assert!(mixer.send_mixer(MixerCommand::DeckVolume { deck: 9, gain: 0.5 }));
        let _ = render(&mut mixer, 64);
        assert!(mixer.deck(0).unwrap().is_playing());
    }

    #[test]
    fn take_records_direct_and_queued_actions_and_replays_bit_for_bit() {
        let rate = 48000;
        let mut left = Vec::new();
        let mut right = Vec::new();
        let n = rate as usize;
        for i in 0..n {
            let v = (0.4 * (std::f64::consts::TAU * 220.0 * i as f64 / rate as f64).sin()) as f32;
            left.push(v);
            right.push(-v);
        }
        let track = Track::new([left, right], rate, Grid::new(0.0, 120.0));
        let mut mixer = Mixer::with_tracks(rate, &[track.clone(), track.clone()]);
        mixer.start_recording(256);
        mixer.set_crossfader(0.5);
        mixer.set_crossfader_curve(CrossfaderCurve::Constant);
        mixer.deck_mut(0).unwrap().play();
        assert!(mixer.send_deck(1, DeckCommand::Play));
        assert!(mixer.send_mixer(MixerCommand::Crossfade(0.2)));
        let mut recorded_master = Vec::new();
        let mut recorded_cue = Vec::new();
        for block in 0..20 {
            if block == 5 {
                assert!(mixer.send_deck(0, DeckCommand::SetMemoryCue(0)));
            }
            if block == 8 {
                assert!(mixer.send_deck(0, DeckCommand::LoopSet(1.0)));
            }
            if block == 12 {
                assert!(mixer.send_deck(0, DeckCommand::LoopOff));
                assert!(mixer.send_deck(0, DeckCommand::JumpToMemoryCue(0)));
            }
            let mut m = vec![0.0f32; 1024];
            let mut c = vec![0.0f32; 1024];
            mixer.process(&mut m, &mut c);
            recorded_master.extend_from_slice(&m);
            recorded_cue.extend_from_slice(&c);
        }
        let take = mixer.stop_recording().unwrap();
        assert!(take.len() >= 8, "events {}", take.len());
        assert!(!take.overflow(), "take overflowed");
        assert!(take.events().windows(2).all(|w| w[0].at <= w[1].at));
        assert_eq!(take.events()[0].at, 0);
        assert!(
            take.events().iter().any(|e| e.command == Command::Deck { deck: 0, command: DeckCommand::LoopSet(1.0) })
        );
        // Replay on a freshly reset mixer.
        mixer.reset();
        assert!(mixer.start_replay(&take));
        let mut played_master = Vec::new();
        let mut played_cue = Vec::new();
        for _ in 0..20 {
            let mut m = vec![0.0f32; 1024];
            let mut c = vec![0.0f32; 1024];
            mixer.process(&mut m, &mut c);
            played_master.extend_from_slice(&m);
            played_cue.extend_from_slice(&c);
        }
        assert_eq!(recorded_master.len(), played_master.len());
        let max_diff = recorded_master.iter().zip(&played_master).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert_eq!(max_diff, 0.0, "master replay differs by {max_diff}");
        let max_cue = recorded_cue.iter().zip(&played_cue).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert_eq!(max_cue, 0.0, "cue replay differs by {max_cue}");
    }

    #[test]
    fn sync_aligns_tempo_and_phase_between_two_decks_and_refuses_bad_pairs() {
        let rate = 48000;
        let mut mixer = Mixer::with_tracks(rate, &[dc_track(0.1, 2.0, rate, 120.0), dc_track(0.1, 2.0, rate, 128.0)]);
        assert!(mixer.sync(0, 1));
        assert_eq!(mixer.deck(1).unwrap().pitch_percent(), -6.25);
        assert!((mixer.deck(1).unwrap().effective_bpm() - 120.0).abs() < 1e-9);
        assert_eq!(mixer.sync_link(1), Some(SyncLink { master: 0, tempo: true, phase: true }));
        assert!(!mixer.sync(1, 1));
        assert!(!mixer.sync(0, 7));
        assert!(!mixer.sync(2, 1));
        assert!(mixer.unsync(1));
        assert_eq!(mixer.sync_link(1), None);
        assert!(!mixer.unsync(9));
    }

    #[test]
    fn a_fader_moves_without_steps_and_each_deck_can_be_had_apart() {
        let rate = 48000;
        let mut mixer = Mixer::with_tracks(rate, &[dc_track(0.4, 1.0, rate, 120.0), dc_track(-0.3, 1.0, rate, 120.0)]);
        mixer.deck_mut(0).unwrap().play();
        mixer.deck_mut(1).unwrap().play();
        mixer.keep_apart(true);
        let (master, _) = render(&mut mixer, 512);
        assert!(master.iter().skip(200).all(|v| (v - 0.4).abs() < 1e-6), "the gains begin where the controls are");
        mixer.set_crossfader(1.0);
        let (moved, _) = render(&mut mixer, 1024);
        let most = moved.chunks(2).map(|f| f[0]).collect::<Vec<_>>().windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
        assert!(most < 0.01, "a step of {most}");
        assert!((moved[2046] + 0.3).abs() < 1e-5, "{}", moved[2046]);
        assert!((mixer.deck_peak(0) - 0.4).abs() < 1e-6 && (mixer.master_peak() - 0.4).abs() < 0.02, "{} {}", mixer.deck_peak(0), mixer.master_peak());
        let apart = mixer.take_apart();
        assert_eq!([apart[0].len(), apart[1].len()], [3072; 2]);
        let all: Vec<f32> = master.iter().chain(&moved).copied().collect();
        for (i, v) in all.iter().enumerate() {
            assert!((apart[0][i] + apart[1][i] - v).abs() < 1e-6, "{i}");
        }
        assert!(mixer.take_apart()[0].is_empty());
    }

    #[test]
    fn a_record_is_heard_in_the_headphones_before_its_fader_is_up() {
        let rate = 48000;
        let mut mixer = Mixer::with_tracks(rate, &[dc_track(0.1, 1.0, rate, 120.0), dc_track(0.2, 1.0, rate, 120.0)]);
        mixer.deck_mut(1).unwrap().play();
        mixer.set_deck_volume(1, 0.0);
        mixer.set_cue_monitor(1, true);
        let (master, cue) = render(&mut mixer, 512);
        assert!(master[1000].abs() < 1e-6 && (cue[1000] - 0.2).abs() < 1e-6, "{} {}", master[1000], cue[1000]);
    }

    #[test]
    fn a_deck_made_elsewhere_takes_the_place_of_another() {
        let rate = 48000;
        let mut mixer = Mixer::with_tracks(rate, &[dc_track(0.1, 1.0, rate, 120.0)]);
        mixer.deck_mut(0).unwrap().play();
        render(&mut mixer, 256);
        let mut other = Deck::new(dc_track(0.3, 1.0, rate, 90.0), rate);
        other.set_key_lock(true);
        assert!(mixer.swap_deck(0, &mut other) && !mixer.swap_deck(9, &mut other));
        assert!((other.base_bpm() - 120.0).abs() < 1e-9 && other.is_playing(), "the record before is given back");
        let deck = mixer.deck(0).unwrap();
        assert!((deck.base_bpm() - 90.0).abs() < 1e-9 && deck.key_lock() && !deck.is_playing());
        assert!(mixer.start_recording(64));
        mixer.deck_mut(0).unwrap().play();
        let (master, _) = render(&mut mixer, 512);
        assert!((master[1000] - 0.3).abs() < 1e-6);
        let take = mixer.stop_recording().unwrap();
        assert_eq!(take.len(), 1, "what is done to it is written down: {:?}", take.events());
    }

    /// A record that sounds like a clock: a tick on each of its beats.
    fn ticks(rate: u32, bpm: f64, seconds: f64) -> Track {
        let n = (seconds * f64::from(rate)) as usize;
        let mut audio = vec![0.0f32; n];
        let beat = 60.0 / bpm * f64::from(rate);
        for b in 0.. {
            let at = (f64::from(b) * beat) as usize;
            if at + 64 > n { break }
            for (k, v) in audio[at..at + 64].iter_mut().enumerate() { *v = 0.8 * (1.0 - k as f32 / 64.0); }
        }
        Track::new([audio.clone(), audio], rate, Grid::new(0.0, bpm))
    }

    #[test]
    fn a_slow_record_goes_with_one_twice_as_fast() {
        let rate = 48000;
        let mut mixer = Mixer::with_tracks(rate, &[ticks(rate, 172.0, 20.0), ticks(rate, 84.0, 20.0)]);
        mixer.deck_mut(1).unwrap().set_pitch_range(PitchRange::Fifty);
        mixer.deck_mut(0).unwrap().play();
        render(&mut mixer, 30_000);
        mixer.sync(0, 1);
        mixer.deck_mut(1).unwrap().play();
        for _ in 0..200 { render(&mut mixer, 512); }
        let (fast, slow) = (mixer.deck(0).unwrap(), mixer.deck(1).unwrap());
        assert!((slow.effective_bpm() - 86.0).abs() < 1e-6, "{}", slow.effective_bpm());
        assert_eq!(slow.beats_to_one_of(fast), 0.5);
        let apart = (slow.beat_position() * 2.0 - fast.beat_position()).rem_euclid(2.0);
        assert!(apart.min(2.0 - apart) < 0.01, "{apart}");
    }

    #[test]
    fn the_parts_come_to_a_record_that_plays() {
        let rate = 48000;
        let n = rate as usize;
        let wave = |k: f32| (0..n).map(|i| 0.2 * (i as f32 * k).sin()).collect::<Vec<f32>>();
        let (one, two) = (wave(0.021), wave(0.13));
        let both: Vec<f32> = one.iter().zip(&two).map(|(a, b)| a + b).collect();
        let track = Track::new([both.clone(), both.clone()], rate, Grid::new(0.0, 120.0));
        let parts = Track::with_parts([both.clone(), both], rate, Grid::new(0.0, 120.0), vec![[one.clone(), one.clone()], [two.clone(), two]]);
        let (mut plain, mut mixer) = (Mixer::with_tracks(rate, std::slice::from_ref(&track)), Mixer::with_tracks(rate, &[track]));
        for m in [&mut plain, &mut mixer] { m.deck_mut(0).unwrap().play(); render(m, 4096); }
        let mut with = Deck::new(parts, rate);
        assert!(mixer.swap_record(0, &mut with) && mixer.deck(0).unwrap().part_count() == 2);
        let (a, b) = (render(&mut plain, 4096).0, render(&mut mixer, 4096).0);
        assert!(a.iter().zip(&b).all(|(a, b)| (a - b).abs() < 1e-5), "nobody hears it");
        mixer.deck_mut(0).unwrap().set_part_gain(1, 0.0);
        render(&mut mixer, 1024);
        let at = mixer.deck(0).unwrap().position() as usize;
        let only = render(&mut mixer, 256).0;
        assert!((0..256).all(|i| (only[2 * i] - one[at + i]).abs() < 1e-5), "one part alone");
        // Another song is not taken for it.
        assert!(!mixer.swap_record(0, &mut Deck::new(dc_track(0.1, 0.5, rate, 120.0), rate)));
    }

    #[test]
    fn a_record_goes_where_the_hand_goes_and_comes_back_in_time() {
        let rate = 48000;
        let mut mixer = Mixer::with_tracks(rate, &[ticks(rate, 120.0, 30.0), ticks(rate, 120.0, 30.0)]);
        mixer.sync(0, 1);
        for d in 0..2 { mixer.deck_mut(d).unwrap().play(); }
        for _ in 0..200 { render(&mut mixer, 256); }
        let from = mixer.deck(1).unwrap().position();
        mixer.deck_mut(1).unwrap().hold(true);
        // Half a second back in a fifth of a second, and there it stays.
        for _ in 0..40 { mixer.deck_mut(1).unwrap().turn(-0.0125); render(&mut mixer, 240); }
        for _ in 0..40 { render(&mut mixer, 240); }
        let now = mixer.deck(1).unwrap().position();
        assert!((now - (from - 0.5 * 48_000.0)).abs() < 60.0, "{now} from {from}");
        // What stands still is silent: only the other record is heard.
        mixer.set_crossfader(1.0);
        render(&mut mixer, 512);
        assert!(render(&mut mixer, 4800).0.iter().all(|v| v.abs() < 1e-3), "a record that stands still");
        mixer.deck_mut(1).unwrap().hold(false);
        for _ in 0..40 { render(&mut mixer, 256); }
        let apart = (mixer.deck(1).unwrap().beat_position() - mixer.deck(0).unwrap().beat_position()).rem_euclid(1.0);
        assert!(apart.min(1.0 - apart) < 0.005 && mixer.deck(1).unwrap().is_playing(), "{apart}");
        // The set knows of it.
        let of = Command::Deck { deck: 1, command: DeckCommand::Turn(-0.25) };
        assert_eq!(Command::from_bits(of.to_bits()), Some(of));
    }

    #[test]
    fn a_record_runs_out_and_its_echo_rings_on() {
        let rate = 48000;
        for (back, most) in [(false, 0.6), (true, 0.2)] {
            let mut mixer = Mixer::with_tracks(rate, &[ticks(rate, 120.0, 30.0)]);
            mixer.deck_mut(0).unwrap().play();
            for _ in 0..40 { render(&mut mixer, 4_800); }
            let from = mixer.deck(0).unwrap().position_seconds();
            if back { mixer.deck_mut(0).unwrap().spin_back(); } else { mixer.deck_mut(0).unwrap().brake(); }
            for _ in 0..12 { render(&mut mixer, 4_800); }
            let d = mixer.deck(0).unwrap();
            let went = d.position_seconds() - from;
            assert!(!d.is_playing() && !d.held() && went < most && if back { went < -1.5 } else { went > 0.3 }, "{went}");
        }
        let mut mixer = Mixer::with_tracks(rate, &[ticks(rate, 120.0, 30.0)]);
        mixer.deck_mut(0).unwrap().set_effect(0, true);
        mixer.deck_mut(0).unwrap().play();
        for _ in 0..40 { render(&mut mixer, 4_800); }
        mixer.deck_mut(0).unwrap().pause();
        mixer.deck_mut(0).unwrap().set_effect(0, false);
        let loud = |m: &mut Mixer| render(m, 24_000).0.iter().fold(0.0f32, |a, v| a.max(v.abs()));
        let (first, second) = (loud(&mut mixer), loud(&mut mixer));
        assert!(first > 0.05 && second < first, "{first} {second}");
        for _ in 0..12 { loud(&mut mixer); }
        assert!(loud(&mut mixer) < 1e-4);
        for c in [DeckCommand::Effect { which: 2, on: true }, DeckCommand::Brake, DeckCommand::SpinBack, DeckCommand::Hold(true)] {
            let c = Command::Deck { deck: 1, command: c };
            assert_eq!(Command::from_bits(c.to_bits()), Some(c));
        }
    }
}
