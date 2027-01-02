// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA
//
// os-dj: AQUILA's two-to-four-deck DJ engine. Pure Rust, engine only: no windows, no network, no
// user files, no `unsafe`, no lock and no allocation in the audio path.
//
// Sources: M. Müller, "Fundamentals of Music Processing" (Springer 2015), chapter 3, for beat grids,
// onset detection, tempo and phase; R. Bristow-Johnson, "Cookbook formulae for audio EQ biquad
// filter coefficients" (the Audio EQ Cookbook) for the equaliser and the filter; U. Zölzer, "DAFX:
// Digital Audio Effects" (Wiley, 2nd ed.) for the three-band layout; D. Vyukov, "Bounded MPMC
// queue" (1024cores.net, 2010) for the lock-free command ring; Signalsmith Stretch (MIT licence,
// Signalsmith Audio) through os-dsp's `stretch::Stream` for real-time pitch-preserving time
// stretching. The crossfader curves, the declick fades and the sync policy are described on the
// types that implement them.
//
// # Layout
//
// - [`Track`] holds the stereo audio, its sample rate, its [`Grid`] and optional separated parts.
// - [`Deck`] plays one track: play/pause/cue, eight memory cues, loops from 1/8 to 32 beats with
//   double and halve, beat jump, slip, reverse, pitch ±8/16/50 % with key lock, nudge, per-part
//   gains with a 5 ms ramp, a three-band EQ with real kills and one low-pass/high-pass filter.
// - [`Effects`] are an echo, a hall, a flanger and a gate that go with the beats of a deck's track.
// - [`Mixer`] holds up to four decks, the crossfader (three curves), channel and master volumes,
//   the headphone output with cue blend, tempo and phase sync between decks, a lock-free command
//   queue and the [`Take`] recorder/replayer. Its audio entry point is
//   [`Mixer::process`]`(&mut master, &mut cue)`.
// - [`analyze`] finds the beat grid and a three-band waveform for drawing.
// - [`made::listen`] finds the parts of a song, how full its bars are and what sounds in them.
// - [`Take`] is the list of every action with its exact frame and time, to replay the set in the
//   engine or later in the Playlist.
//
// # Example
//
// ```
// use os_dj::{analyze, Deck, Grid, Mixer, Track};
//
// let rate = 48_000;
// let left: Vec<f32> = (0..rate).map(|i| (i as f32 / rate as f32 * 440.0 * std::f32::consts::TAU).sin() * 0.2).collect();
// let right = left.clone();
// let track = Track::new([left, right], rate, Grid::new(0.0, 120.0));
// let analysis = analyze(&track);
// let mut mixer = Mixer::with_tracks(rate, &[track.clone(), track]);
// let mut master = vec![0.0f32; 256 * 2];
// let mut cue = vec![0.0f32; 256 * 2];
// mixer.deck_mut(0).unwrap().play();
// mixer.process(&mut master, &mut cue);
// assert!(master.iter().any(|&v| v != 0.0));
// let _ = analysis;
// let _ = Deck::empty(rate);
// ```
//
// The `misure` example prints the measured numbers behind the task's criteria:
// `cargo run -p os-dj --example misure --offline -j 3`.

#![forbid(unsafe_code)]
#![warn(missing_debug_implementations)]

pub mod analyze;
pub mod control;
pub mod deck;
pub mod effects;
pub mod filter;
pub mod made;
pub mod math;
pub mod mixer;
pub mod take;
pub mod track;

pub use analyze::{Analysis, analyze, analyze_audio, analyze_mono};
pub use control::{Command, CommandQueue, CommandSender, DeckCommand, FilterKind, MixerCommand, PitchRange};
pub use deck::{Deck, LOOP_LENGTHS, MAX_LOOP_BEATS, MIN_LOOP_BEATS};
pub use effects::{EFFECTS, Effect, Effects};
pub use filter::{BiquadCoeffs, BiquadStereo, EqBand, EqSection};
pub use math::{CrossfaderCurve, GAIN_RAMP_MS, KILL_DB};
pub use mixer::{COMMAND_CAPACITY, JOURNAL_CAPACITY, MIXER_CHUNK, Mixer, SyncLink};
pub use take::{Take, TakeEvent};
pub use track::{Grid, Stereo, Track};

/// Most decks a mixer can hold.
pub const MAX_DECKS: usize = 4;
/// Number of memory cue points on a deck (slots 0..8).
pub const MEMORY_CUES: usize = 8;
/// Most separated parts a deck can address with its per-part gains.
pub const MAX_PARTS: usize = 256;
