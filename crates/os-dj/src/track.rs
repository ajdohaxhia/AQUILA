// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA
//
// A track on a DJ deck: stereo audio, its sample rate, its beat grid and optional separated parts
// (voice, drums, bass, rest) whose sum is the original. The grid follows the usual beat-tracking
// model: a constant tempo in beats per minute and the frame of the first beat (M. Müller,
// "Fundamentals of Music Processing", Springer 2015, chapter 3).

use std::sync::Arc;

use crate::math::{MAX_BPM, MIN_BPM, finite_or64, sample_or_zero};

/// Beat grid of a track.
///
/// `first` is the frame (at the track's sample rate, fractional allowed) of beat 0 and `bpm` is
/// the tempo in beats per minute. Both are public so a caller (or [`crate::analyze`]) can build a
/// grid directly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    /// Frame of beat 0, at the track's sample rate.
    pub first: f64,
    /// Tempo in beats per minute.
    pub bpm: f64,
}

impl Default for Grid {
    fn default() -> Self {
        Self { first: 0.0, bpm: 120.0 }
    }
}

impl Grid {
    /// A grid with the given first beat frame and tempo.
    pub fn new(first: f64, bpm: f64) -> Self {
        Self { first, bpm }.sanitized()
    }

    /// A copy with a usable tempo (40..300 BPM, default 120) and a finite first beat.
    pub fn sanitized(self) -> Self {
        let bpm = finite_or64(self.bpm, 120.0);
        let bpm = if bpm > 0.0 { bpm.clamp(MIN_BPM, MAX_BPM) } else { 120.0 };
        let first = finite_or64(self.first, 0.0);
        Self { first, bpm }
    }

    /// Seconds per beat.
    pub fn beat_seconds(&self) -> f64 {
        60.0 / self.sanitized().bpm
    }

    /// Frames per beat at `rate` Hz.
    pub fn beat_frames(&self, rate: u32) -> f64 {
        self.beat_seconds() * rate.max(1) as f64
    }

    /// Frame of `beat` (fractional beats allowed, beat 0 is `first`).
    pub fn beat_to_frame(&self, beat: f64, rate: u32) -> f64 {
        let g = self.sanitized();
        g.first + finite_or64(beat, 0.0) * g.beat_frames(rate)
    }

    /// Beat position (fractional; 0 at `first`) of `frame`.
    pub fn frame_to_beat(&self, frame: f64, rate: u32) -> f64 {
        let g = self.sanitized();
        (finite_or64(frame, 0.0) - g.first) / g.beat_frames(rate)
    }
}

/// A stereo buffer, left and right.
pub type Stereo = [Vec<f32>; 2];

/// A track ready to play on a [`crate::Deck`].
///
/// `audio` is the full mix and `parts` are optional separated parts whose sum is the mix. Both are
/// behind `Arc`, so a deck and the analysis can share them without copying.
#[derive(Clone, Debug)]
pub struct Track {
    /// Stereo audio: `audio[0]` is left, `audio[1]` is right, in frames at `rate` Hz.
    pub audio: Arc<Stereo>,
    /// Sample rate in Hz.
    pub rate: u32,
    /// Beat grid (first beat frame and tempo).
    pub grid: Grid,
    /// Optional separated parts, each a stereo buffer whose sum is `audio`.
    pub parts: Vec<Arc<Stereo>>,
}

impl Track {
    /// A track from stereo audio, a sample rate and a beat grid.
    pub fn new(audio: Stereo, rate: u32, grid: Grid) -> Self {
        Self { audio: Arc::new(audio), rate: rate.max(1), grid: grid.sanitized(), parts: Vec::new() }
    }

    /// A track with separated parts. The caller guarantees that the parts sum to `audio`.
    pub fn with_parts(audio: Stereo, rate: u32, grid: Grid, parts: Vec<Stereo>) -> Self {
        let parts = parts.into_iter().map(Arc::new).collect();
        Self { audio: Arc::new(audio), rate: rate.max(1), grid: grid.sanitized(), parts }
    }

    /// Number of frames of the full mix (the shorter channel wins).
    pub fn frames(&self) -> usize {
        self.audio[0].len().min(self.audio[1].len())
    }

    /// Length in seconds.
    pub fn seconds(&self) -> f64 {
        self.frames() as f64 / self.rate.max(1) as f64
    }

    /// Length in beats (using the sanitised grid).
    pub fn beats(&self) -> f64 {
        self.grid.frame_to_beat(self.frames() as f64, self.rate)
    }

    /// Frames of part `part`, or 0 when there is no such part.
    pub fn part_frames(&self, part: usize) -> usize {
        match self.parts.get(part) {
            Some(p) => p[0].len().min(p[1].len()),
            None => 0,
        }
    }

    /// One sample at `frame` of the full mix; silence past the end or when the sample is not finite.
    #[inline]
    pub fn sample(&self, channel: usize, frame: usize) -> f32 {
        match self.audio.get(channel).and_then(|c| c.get(frame)) {
            Some(&v) => sample_or_zero(v),
            None => 0.0,
        }
    }

    /// One sample of a separated part; silence past the end or when the part does not exist.
    #[inline]
    pub fn part_sample(&self, part: usize, channel: usize, frame: usize) -> f32 {
        match self.parts.get(part).and_then(|p| p.get(channel)).and_then(|c| c.get(frame)) {
            Some(&v) => sample_or_zero(v),
            None => 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grid_maps_beats_to_frames_and_back() {
        let g = Grid::new(1200.0, 120.0);
        let rate = 48000;
        assert_eq!(g.beat_frames(rate), 24000.0);
        assert_eq!(g.beat_to_frame(4.0, rate), 1200.0 + 96000.0);
        assert!((g.frame_to_beat(1200.0 + 96000.0, rate) - 4.0).abs() < 1e-9);
        assert_eq!(Grid::new(0.0, 0.0).bpm, 120.0);
        assert_eq!(Grid::new(f64::NAN, f64::INFINITY).bpm, 120.0);
        assert_eq!(Grid::new(0.0, 1.0).bpm, 40.0);
    }

    #[test]
    fn a_track_reports_its_length_and_handles_short_channels() {
        let mut left = vec![0.5f32; 4800];
        let right = vec![-0.5f32; 4790];
        left[10] = f32::NAN;
        let track = Track::new([left, right], 4800, Grid::new(0.0, 120.0));
        assert_eq!(track.frames(), 4790);
        assert!((track.seconds() - 4790.0 / 4800.0).abs() < 1e-12);
        assert_eq!(track.sample(0, 10), 0.0);
        assert_eq!(track.sample(1, 10), -0.5);
        assert_eq!(track.sample(0, 1_000_000), 0.0);
        assert_eq!(track.part_frames(3), 0);
        assert_eq!(track.part_sample(0, 0, 0), 0.0);

        let parts = vec![[vec![0.25f32; 100], vec![0.25f32; 100]], [vec![0.25f32; 100], vec![0.25f32; 100]]];
        let with = Track::with_parts([vec![0.5f32; 100], vec![0.5f32; 100]], 48000, Grid::default(), parts);
        assert_eq!(with.parts.len(), 2);
        assert_eq!(with.part_frames(1), 100);
        assert_eq!(with.part_sample(1, 0, 99), 0.25);
        assert!((with.part_sample(0, 0, 0) + with.part_sample(1, 0, 0) - with.sample(0, 0)).abs() < 1e-7);
    }
}
