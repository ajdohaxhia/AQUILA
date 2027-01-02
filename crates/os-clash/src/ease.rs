// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! Easing a collision: how much to lower, where, and how to listen to one piece.
//!
//! The audio filters use the second-order forms from R. Bristow-Johnson, "Cookbook formulae for audio EQ
//! biquad filter coefficients" (2005). A collision is symmetric: it is the shared band of two tracks, and
//! [`ease`] only sees the [`Clash`], not the audio, so it cannot know which part is the one to keep. It
//! therefore takes the same amount out of the shared band in **both** tracks (the balance between them
//! stays as it was, and the covered band stops being covered). Every move names its `track` (0 = `a`,
//! 1 = `b`), so a caller that knows which part should stay ahead can keep only the moves of the other
//! track.

use std::f64::consts::PI;

use crate::filter::{peaking, BandPass};
use crate::find::Clash;

/// The most level `ease` takes out of a track in one move: 6 dB.
pub const MAX_CUT_DB: f32 = 6.0;

/// Half the time a single move fades over, in seconds: a move is fully on at its `at` and fades out
/// raised-cosine style to nothing at `at` +/- 0.06 s.
pub const SPAN_SECONDS: f64 = 0.06;

/// Half of the second-order band-pass Q used to hear one third-octave band: with four sections the -3 dB
/// points fall on `low_hz` and `high_hz`.
const ONLY_SECTIONS: usize = 4;

/// The Q of the bell `ease` uses: about an octave wide, so it takes the collision down at its centre
/// (6 dB) and still takes a few dB off the neighbouring band when the collision spills there.
pub const EASE_Q: f32 = 1.5;

/// One thing to do to the audio so a clash stops fighting: lower the band around `hz` in one track by `db`
/// decibels, centred on time `at`.
///
/// A move is a dynamic bell: it is fully on at `at`, fades in raised-cosine style over the
/// [`SPAN_SECONDS`] before `at`, and fades out over the [`SPAN_SECONDS`] after it. Moves that [`ease`]
/// returns for a clash are spaced at most [`SPAN_SECONDS`] apart from `from` to `to`, so their envelopes
/// add up to one across the whole clash and the cut is steady there, fading only outside it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Move {
    /// Centre time of the move in seconds from the beginning of the audio.
    pub at: f64,
    /// Centre frequency of the bell in Hz.
    pub hz: f32,
    /// Quality factor of the bell: `hz` divided by the band width. [`ease`] uses [`EASE_Q`] = 1.5: the
    /// bell is 6 dB down at its centre and about 3 dB down half an octave away, wide enough to take down
    /// a collision that spills into the next ERB band as well.
    pub q: f32,
    /// How much to lower this track in dB, from 0 to [`MAX_CUT_DB`] (positive means a cut).
    pub db: f32,
    /// Which track is lowered: 0 for the first track (`a`), 1 for the second (`b`).
    pub track: u8,
}

/// The moves that ease `clash` by `amount`.
///
/// - `amount` is clamped to 0..=1: 0 gives no moves, 1 gives the full 6 dB cut, and in between the cut
///   scales linearly (`db = 6 * amount`).
/// - The bell is centred on `clash.center_hz()` with [`EASE_Q`] = 1.5 (about an octave wide); `at` runs
///   over the clash from `from` to `to` in as many steps as needed so the cut covers the whole clash.
/// - Both tracks are lowered: one move set for track 0 and one for track 1. Lowering both by the same
///   number of decibels keeps their balance and puts the collision energy down by about the square of
///   the gain (about 4 times at `amount = 1`).
/// - An invalid clash (non-finite or empty time range, or a band with no width) gives no moves.
pub fn ease(clash: &Clash, amount: f32) -> Vec<Move> {
    if !amount.is_finite() {
        return Vec::new();
    }
    let amount = amount.clamp(0.0, 1.0);
    if amount <= 0.0 {
        return Vec::new();
    }
    let (from, to) = (clash.from, clash.to);
    if !(from.is_finite() && to.is_finite()) || to <= from {
        return Vec::new();
    }
    let low = clash.low_hz as f64;
    let high = clash.high_hz as f64;
    if !(low.is_finite() && high.is_finite() && low > 0.0 && high > low) {
        return Vec::new();
    }
    let f0 = (low * high).sqrt();
    let q = EASE_Q;
    let db = MAX_CUT_DB * amount;
    let duration = to - from;
    // Spacing at most SPAN_SECONDS between centres, including both ends, so the raised-cosine envelopes
    // sum to at least one over the whole clash and `apply` keeps the cut flat there.
    let steps = ((duration / SPAN_SECONDS).ceil().max(1.0) as usize).min(1_000_000);
    let mut moves = Vec::with_capacity(2 * (steps + 1));
    for step in 0..=steps {
        let at = from + duration * (step as f64) / (steps as f64);
        for track in 0..=1u8 {
            moves.push(Move { at, hz: f0 as f32, q, db, track });
        }
    }
    moves
}

/// Apply `moves` to `a` and `b`, returning the two eased tracks.
///
/// - The input lengths are kept: `a`'s result has `a.len()` samples and `b`'s has `b.len()`.
/// - Each move cuts its `track` in a bell around `hz` by up to [`MAX_CUT_DB`] dB while its envelope is
///   open (see [`Move`]); outside every move's window the samples are returned bit for bit as they were.
/// - Moves are applied in time order, whatever order they are given in, so the result does not depend on
///   the order of the list. A non-finite sample inside an open window counts as silence; elsewhere it is
///   left alone. Invalid moves (non-finite fields, unknown track, a frequency above Nyquist) are skipped.
/// - A rate below 2 kHz or an empty move list returns plain copies.
pub fn apply(a: &[f32], b: &[f32], moves: &[Move], rate: u32) -> (Vec<f32>, Vec<f32>) {
    let mut out_a = a.to_vec();
    let mut out_b = b.to_vec();
    if rate < 2_000 || moves.is_empty() {
        return (out_a, out_b);
    }
    let rate_f = rate as f64;
    let mut order: Vec<usize> = (0..moves.len()).collect();
    order.sort_by(|&i, &j| {
        let x = &moves[i];
        let y = &moves[j];
        x.at.total_cmp(&y.at)
            .then(x.track.cmp(&y.track))
            .then(x.hz.total_cmp(&y.hz))
            .then(x.q.total_cmp(&y.q))
            .then(x.db.total_cmp(&y.db))
    });
    for index in order {
        let mv = &moves[index];
        let track = match mv.track {
            0 => &mut out_a,
            1 => &mut out_b,
            _ => continue,
        };
        apply_move(track, mv, rate_f);
    }
    (out_a, out_b)
}

/// [`ease`] followed by [`apply`]: the two tracks with the clash eased by `amount` (0..=1).
pub fn eased(a: &[f32], b: &[f32], clash: &Clash, amount: f32, rate: u32) -> (Vec<f32>, Vec<f32>) {
    let moves = ease(clash, amount);
    apply(a, b, &moves, rate)
}

/// One move on one track: a peaking bell fading in and out with a raised-cosine envelope around `at`.
fn apply_move(track: &mut [f32], mv: &Move, rate: f64) {
    if !(mv.at.is_finite() && mv.hz.is_finite() && mv.q.is_finite() && mv.db.is_finite()) {
        return;
    }
    let db = mv.db.clamp(0.0, MAX_CUT_DB) as f64;
    if db <= 0.0 {
        return;
    }
    let f0 = mv.hz as f64;
    let nyquist = 0.5 * rate;
    if !(f0 > 10.0 && f0 < nyquist * 0.98) {
        return;
    }
    let q = (mv.q as f64).clamp(0.1, 40.0);
    let span = SPAN_SECONDS;
    let len = track.len();
    let dur = len as f64 / rate;
    let start = (((mv.at - span).max(0.0)).min(dur) * rate).floor() as usize;
    let end = (((mv.at + span).max(0.0)).min(dur) * rate).ceil() as usize;
    let start = start.min(len);
    let end = end.min(len);
    if start >= end {
        return;
    }
    // Let the bell settle on the sound before its envelope opens: the window opens at `at - span`, so
    // fifty milliseconds of dry warm-up leave only the steady response where the cut is heard.
    let pre = (0.05 * rate).round() as usize;
    let p0 = start.saturating_sub(pre);
    let mut bell = peaking(rate, f0, q, -db);
    for i in p0..end {
        let x = if track[i].is_finite() { track[i] as f64 } else { 0.0 };
        let y = bell.process(x);
        let d = (i as f64 / rate - mv.at).abs();
        if d < span {
            let env = 0.5 * (1.0 + (PI * d / span).cos());
            track[i] = (x + env * (y - x)) as f32;
        }
    }
}

/// Hear only one piece: the band and the time of `clash`, taken from the sum of both tracks.
///
/// - The result is mono and as long as the shorter of `a` and `b`; it is zero outside `clash.from ..
///   clash.to`, with ten-millisecond raised-cosine fades inside the edges.
/// - Inside the time window the sum `a + b` runs through four band-pass sections whose -3 dB points fall
///   on `clash.low_hz` and `clash.high_hz`; each section falls by 6 dB per octave away from the centre, so
///   four sections put a tone one octave above the centre about 35 dB down and what is left is the piece
///   where the two tracks cover each other.
/// - An invalid clash (empty time range or bad band) or a rate below 2 kHz gives silence of the right
///   length, never a panic.
pub fn only(a: &[f32], b: &[f32], clash: &Clash, rate: u32) -> Vec<f32> {
    let len = a.len().min(b.len());
    let mut out = vec![0.0f32; len];
    if len == 0 || rate < 2_000 {
        return out;
    }
    let rate_f = rate as f64;
    let dur = len as f64 / rate_f;
    let low = clash.low_hz as f64;
    let high = clash.high_hz as f64;
    if !(clash.from.is_finite() && clash.to.is_finite()) {
        return out;
    }
    if !(low.is_finite() && high.is_finite() && low > 0.0 && high > low && high < 0.49 * rate_f) {
        return out;
    }
    let from = clash.from.clamp(0.0, dur);
    let to = clash.to.clamp(0.0, dur);
    if to <= from {
        return out;
    }
    let i0 = ((from * rate_f).round() as usize).min(len);
    let i1 = ((to * rate_f).round() as usize).min(len);
    if i1 <= i0 {
        return out;
    }
    let count = i1 - i0;
    let fade_s = ((to - from) * 0.25).min(0.010);
    let fade_n = ((fade_s * rate_f).round() as usize).max(1).min((count / 2).max(1));
    let mut bp = BandPass::new(rate_f, low, high, ONLY_SECTIONS);
    // Warm the filter up on the sound just before the piece, then write only the piece itself.
    let pre = (0.10 * rate_f).round() as usize;
    let p0 = i0.saturating_sub(pre);
    for i in p0..i1 {
        let xa = if a[i].is_finite() { a[i] } else { 0.0 };
        let xb = if b[i].is_finite() { b[i] } else { 0.0 };
        let y = bp.process(xa + xb);
        if i >= i0 {
            let left = i - i0;
            let right = i1 - 1 - i;
            let env = if left < fade_n {
                0.5 - 0.5 * (PI * (left as f64 / fade_n as f64)).cos()
            } else if right < fade_n {
                0.5 - 0.5 * (PI * (right as f64 / fade_n as f64)).cos()
            } else {
                1.0
            };
            out[i] = (y as f64 * env) as f32;
        }
    }
    out
}
