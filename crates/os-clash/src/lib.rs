// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

#![forbid(unsafe_code)]

//! Senti lo scontro: where two tracks cover each other, and how to ease them apart.
//!
//! This crate is only the engine: pure Rust, `std` only, deterministic, no windows, no network and no files.
//! The caller hands in two mono tracks at a sample rate and gets back numbers and audio to play.
//!
//! # What "covering each other" means here
//!
//! The two tracks are analysed in short frames ([`find`]) and in ERB bands: the ear's critical bands,
//! one ERB wide (Glasberg and Moore, 1990; ERB(f) = 24.7 (4.37 f / 1000 + 1) Hz, ERB-number scale
//! E(f) = 21.4 log10(1 + 0.00437 f)). The bands are centred on ERB numbers 1, 2, 3, ... so band 2 is
//! 40-71 Hz, band 3 is 71-105 Hz and band 16 is about 1 kHz; [`bands`] lists them for a sample rate.
//!
//! In one band and one frame the two parts **clash** when both are above -60 dBFS
//! ([`FLOOR_DB`]) and the quieter one is within [`MASK_DB`] = 15 dB of the louder one. Inside one
//! critical band a tonal masker hides a weaker part roughly 10-15 dB below it (Moore, 2012; Zwicker and
//! Fastl, 1990): more than 15 dB down and the part is simply covered; within 15 dB both compete for the
//! same band. The closer their levels, the stronger the clash:
//!
//! ```text
//! clash strength = quieter band power * (1 - level gap in dB / 15)
//! ```
//!
//! Adjacent time-band cells where this is non-zero are joined into one region; each region becomes one
//! [`Clash`] with:
//!
//! - `from`, `to`: the time the two tracks are both loud in that band (refined with the band-passed
//!   envelope of both tracks, so onsets are good to a few milliseconds);
//! - `low_hz`, `high_hz`: a **third-octave band** around the measured centre frequency, the
//!   energy-weighted frequency of the colliding bins in the strongest ERB band of the region;
//!   `center_hz()` is its geometric centre, so `low_hz * high_hz` is the measured centre squared;
//! - `much`: the clash strength summed over all colliding cells of the region and over time (full-scale
//!   power times seconds).
//!
//! [`find`] returns the worst first. Regions shorter than [`MIN_SECONDS`] = 50 ms or weaker than
//! [`MIN_MUCH`] = 1e-5 are not reported: a broadband attack smear (two notes starting together, heard by the
//! 85 ms window in an intermediate band) or a faint low-band ring left by two attacks lasts a few tens
//! of milliseconds at a tiny level, and neither is two parts covering each other. The time edges are
//! refined with the band-passed envelopes of both tracks and their level gap, so an onset is good to a
//! few milliseconds.
//!
//! # What you can do with it
//!
//! - [`find`]: `find(a, b, rate) -> Vec<Clash>`. Only the common length of the two slices is analysed.
//! - [`only`]: `only(a, b, clash, rate) -> Vec<f32>`: mono audio of the clash band and time only, so one
//!   can hear just that piece (four cascaded band-pass sections on `a + b`, then a window on the time).
//! - [`ease`]: `ease(clash, amount) -> Vec<Move>`: how to lower the shared band, at most 6 dB. `amount`
//!   runs 0..=1 (0 gives no moves, 1 gives the full 6 dB). A [`Move`] is `{ at, hz, q, db, track }`: a
//!   peaking bell at `hz` with quality `q` ([`EASE_Q`] = 1.5, about an octave wide), cutting `db` dB
//!   (positive = cut, 0..=6) on `track` (0 = `a`, 1 = `b`) around time `at` seconds. A clash is
//!   symmetric and `ease` does not see the audio, so it takes the same cut out of the shared band in
//!   both tracks; the moves name their track, so a caller that knows which part should stay ahead can
//!   keep only the other track's moves.
//! - [`spots`]: the clashes of the same pitch together, the worst to the ear first; [`listen`] plays one of them.
//! - [`Spectra`] and [`weigh`]: many tracks measured once each, to find the pair worth a closer look ([`between`]).
//! - [`apply`]: `apply(a, b, &moves, rate) -> (Vec<f32>, Vec<f32>)`: puts the moves on the audio (dynamic
//!   peaking bells with raised-cosine envelopes). [`eased`] does `ease` then `apply` in one call.
//!
//! The analysis is written from scratch with no dependencies: a radix-2 real FFT is in `fft.rs`, ERB
//! bands in `erb.rs`, masks and grouping in `find.rs`, bells and band-passes in `filter.rs` and
//! `ease.rs`. Nothing allocates per sample in the analysis path; the FFT plan and buffers are built once
//! per [`find`] call. At 48 kHz a 3-minute pair is analysed in under a second here in the workspace's
//! `dev` profile (`opt-level = 3`).
//!
//! # What it does not do (honest limits)
//!
//! - It is a masking *model for finding collisions*, not a hearing model: no binaural effects, no temporal
//!   masking before/after a sound, no upward spread of masking beyond the ERB bands and no room acoustics.
//! - Only the common length of the two slices is analysed; the longer tail of the longer track is ignored.
//! - `low_hz`/`high_hz` describe the strongest third-octave region of a region; when a collision is
//!   broadband (for example two noise tracks) the region is summarised by the strongest ERB band's
//!   centre rather than by its full width.
//! - Collisions shorter than [`MIN_SECONDS`] = 50 ms or weaker than [`MIN_MUCH`] = 1e-5 are not reported, so
//!   two notes that only brush past each other briefly, or two very quiet parts (around -40 dBFS), are
//!   missed; this is what keeps a shared attack smear or a faint low-band ring from becoming a clash.
//! - `only` is a mono sum of both tracks; it does not separate the two parts, it plays the shared band.
//! - `ease` lowers both tracks in the band: it resolves the collision in level, not by choosing which part
//!   should stay in front. It does not change the balance of the two tracks. Its bell is broad (Q 1.5),
//!   so a collision that spills more than about two thirds of an octave from the centre is only partly
//!   eased; and because `ease` sees only the clash, the strongest colliding band decides where the cut
//!   goes, even when a second, weaker collision sits next to it.
//! - Rates from about 8 kHz to 192 kHz are intended and 44.1/48/96/192 kHz are tested; rates below
//!   2 kHz return nothing, and very short or non-finite input is handled without panics (non-finite
//!   samples count as silence).
//!
//! # Sources
//!
//! - B. R. Glasberg and B. C. J. Moore (1990), "Derivation of auditory filter shapes from notched-noise
//!   data", *Hearing Research* 47(1-2), 103-138 (ERB formula and ERB-number scale).
//! - B. C. J. Moore (2012), *An Introduction to the Psychology of Hearing*, 6th ed., Brill (critical bands,
//!   simultaneous masking).
//! - E. Zwicker and H. Fastl (1990), *Psychoacoustics: Facts and Models*, Springer.
//! - J. B. Allen and L. R. Rabiner (1977), "A unified approach to short-time Fourier analysis and
//!   synthesis", *Proceedings of the IEEE* 65(11), 1558-1564 (short-time Fourier analysis).
//! - J. W. Cooley and J. W. Tukey (1965), "An algorithm for the machine calculation of complex Fourier
//!   series", *Mathematics of Computation* 19, 297-301 (radix-2 FFT).
//! - R. Bristow-Johnson (2005), "Cookbook formulae for audio EQ biquad filter coefficients" (bell and
//!   band-pass sections).

mod ease;
mod erb;
mod fft;
mod filter;
mod find;
mod spots;
#[cfg(test)]
mod tests;

pub use ease::{apply, ease, eased, only, Move, EASE_Q, MAX_CUT_DB, SPAN_SECONDS};
pub use erb::{bands, erb_bandwidth, erb_number, Band};
pub use find::{between, find, weigh, Clash, Spectra, FLOOR_DB, MASK_DB, MIN_MUCH, MIN_SECONDS};
pub use spots::{level, listen, spots, Spot};
