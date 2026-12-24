// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! A small, bounded waveform built by the disk writer from the stereo frames it actually saves.
use std::sync::{Arc, Mutex};

pub const ENLARGE: &str = "visible_playlist-enlarge-recording";

const MAX_BINS: usize = 32768;

pub struct Peaks {
    bins: Vec<(f32, f32)>,
    per: u64,
    frames: u64,
}

impl Default for Peaks {
    fn default() -> Self {
        Self { bins: Vec::new(), per: 128, frames: 0 }
    }
}

impl Peaks {
    pub fn append(&mut self, mut samples: &[f32]) {
        while samples.len() >= 2 {
            if self.frames % self.per == 0 {
                if self.bins.len() == MAX_BINS {
                    for i in 0..MAX_BINS / 2 {
                        let (a, b) = (self.bins[2 * i], self.bins[2 * i + 1]);
                        self.bins[i] = (a.0.min(b.0), a.1.max(b.1));
                    }
                    self.bins.truncate(MAX_BINS / 2);
                    self.per *= 2;
                }
                self.bins.push((0.0, 0.0));
            }
            let frames = (self.per - self.frames % self.per).min((samples.len() / 2) as u64);
            let (block, rest) = samples.split_at(frames as usize * 2);
            let peak = self.bins.last_mut().unwrap();
            for &sample in block {
                peak.0 = peak.0.min(sample);
                peak.1 = peak.1.max(sample);
            }
            self.frames += frames;
            samples = rest;
        }
    }

    fn range(&self, start: f64, end: f64) -> Option<(f32, f32)> {
        let start = start.floor().max(0.0) as u64;
        let end = (end.ceil().max(0.0) as u64).min(self.frames);
        if start >= end { return None; }
        let bins = &self.bins[(start / self.per) as usize..end.div_ceil(self.per) as usize];
        Some(bins.iter().fold((0.0_f32, 0.0_f32), |(lo, hi), &(a, b)| (lo.min(a), hi.max(b))))
    }
}

pub type SharedPeaks = Arc<Mutex<Peaks>>;

#[derive(Default)]
pub struct TakeWave {
    pub peaks: SharedPeaks,
    pub first_frame: f64,
    pub frames_per_tick: f64,
}

impl TakeWave {
    /// Copy only the visible columns. The writer never waits for the canvas to paint them.
    pub fn columns(&self, first_tick: f64, ticks_per_pixel: f64, width: usize) -> Vec<Option<(f32, f32)>> {
        let peaks = self.peaks.lock().unwrap_or_else(|e| e.into_inner());
        let start = self.first_frame + first_tick * self.frames_per_tick;
        let step = ticks_per_pixel * self.frames_per_tick;
        (0..width).map(|i| peaks.range(start + i as f64 * step, start + (i + 1) as f64 * step)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn waveform_preserves_quiet_loud_and_antiphase_frames_across_compaction() {
        let mut peaks = Peaks::default();
        peaks.append(&[0.0; 256]);
        peaks.append(&[-0.8, 0.8, -0.5, 0.5]);
        assert_eq!(peaks.range(0., 128.), Some((0., 0.)));
        assert_eq!(peaks.range(128., 130.), Some((-0.8, 0.8)));
        assert_eq!(peaks.range(130., 131.), None);
        for _ in 0..MAX_BINS { peaks.append(&[0.; 256]); }
        assert_eq!(peaks.per, 256);
        assert!(peaks.bins.len() <= MAX_BINS);
        assert_eq!(peaks.range(0., 256.), Some((-0.8, 0.8)));
    }
}
