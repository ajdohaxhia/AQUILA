// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Stem separation with HTDemucs (Demucs 4, MIT), without Python.
//!
//! The network hears 7.8 seconds at a time. [`separate`] cuts a clip of any length into overlapping segments, as
//! Demucs does, joins the results and hands the finished audio on as it goes, so the stems are never in memory whole.
//! What the other stems leave of the clip is the "other" stem: the stems add up to the clip.

mod fourier;
mod htdemucs;
mod join;
mod resample;
mod separate;

pub use htdemucs::open;
pub use join::{SEGMENT, STRIDE};
pub use separate::{Audio, Network, separate};

/// The sample rate the network works at.
pub const RATE: u32 = 44_100;

/// What a clip is separated into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stem {
    Vocals,
    Drums,
    Bass,
    /// Everything the other stems leave.
    Other,
    Guitar,
    Piano,
}

impl Stem {
    /// The name Demucs gives it.
    pub fn name(self) -> &'static str {
        match self {
            Stem::Vocals => "vocals",
            Stem::Drums => "drums",
            Stem::Bass => "bass",
            Stem::Other => "other",
            Stem::Guitar => "guitar",
            Stem::Piano => "piano",
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Error {
    Cancelled,
    /// The clip has no audio, or samples that are not numbers.
    Audio(&'static str),
    /// The model could not be read or run.
    Model(String),
    /// The finished audio could not be written.
    Write(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Cancelled => f.write_str("Cancelled"),
            Error::Audio(e) => f.write_str(e),
            Error::Model(e) => write!(f, "The separation model could not run: {e}"),
            Error::Write(e) => write!(f, "Could not write the stems: {e}"),
        }
    }
}

impl std::error::Error for Error {}
