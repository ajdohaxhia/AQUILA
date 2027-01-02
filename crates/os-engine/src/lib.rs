// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Lemon Studio audio engine.
//!
//! - [`sample`]: decoding and resolving sample files.
//! - [`laws`]: gain, pan and pitch laws measured from FL Studio.
//! - [`effects`]: Lemon Studio's mixer-slot effects (EQ, limiter, reverb, delay, soft clipper, fast distortion,
//!   balance, stereo enhancer, transient processor, chorus, stereo shaper, flanger, phaser, peak controller).
//! - [`formula`]: links' mapping formulas.
//! - [`clock`]: the sequencer's tick clock (ticks to samples).
//! - [`engine`]: tick-based playback of patterns and the playlist through the mixer.
//! - [`metronome`]: the click on every beat while playing live.
//! - [`parallel`]: rendering on several cores (a pool of worker threads and the jobs' graph).
//! - [`voices`]: a hosted instrument's voices as the host counts them.
//! - [`wav`]: writing renders to disk.

pub mod mpe;
pub mod chain;
pub mod clock;
pub mod effects;
pub mod engine;
pub mod envelope;
pub mod formula;
pub mod instrument;
pub mod laws;
pub mod metronome;
pub mod parallel;
pub mod practice;
pub mod release_preview;
pub mod live_safety;
pub mod sample;
pub mod sample_tempo;
pub mod rex;
pub mod voices;
pub mod vocal_audition;
pub mod vu;
pub mod wav;

/// Test digital silence without a branch on every sample. Accept either sign
/// of zero. Even with denormals flushed by the CPU, a nonzero bit pattern
/// (including a subnormal, infinity or NaN) must keep the audio path awake.
#[inline]
pub fn exact_silence(samples: &[f32]) -> bool {
    if samples.first().is_some_and(|s| s.to_bits() << 1 != 0) { return false; }
    samples.chunks(128).all(|part| {
        part.iter().fold(0u32, |bits, s| bits | s.to_bits()) << 1 == 0
    })
}

pub use clock::Clock;
pub mod live_pads;
pub use engine::{input_channels, live_edits, scheduled_notes, DeviceInput, Engine, EngineReport, LiveEdit, PlayMode, RecordPoint, RecordTap};
pub use instrument::{ChannelLevels, ChannelVoicing, HostedEffect, Instrument, NoteLevels, SharedEffect, SharedInstrument, TransportInfo, TuningBend};
pub use sample::{Sample, SampleLibrary};

mod varispeed;
