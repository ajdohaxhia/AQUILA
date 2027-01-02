// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA
//
// Helpers shared by the integration tests: synthetic tracks and measured quantities.

#![allow(dead_code)]

use os_dj::{Grid, Track};

/// A stereo sine track (left = amp, right = amp) with the given grid.
pub fn sine_track(hz: f64, seconds: f64, rate: u32, bpm: f64, amp: f32) -> Track {
    let n = (seconds * rate as f64).round() as usize;
    let mut l = Vec::with_capacity(n);
    let mut r = Vec::with_capacity(n);
    for i in 0..n {
        let v = (amp as f64 * (std::f64::consts::TAU * hz * i as f64 / rate as f64).sin()) as f32;
        l.push(v);
        r.push(v * 0.8);
    }
    Track::new([l, r], rate, Grid::new(0.0, bpm))
}

/// A stereo track with a click (a short damped 1 kHz burst) on every beat.
pub fn click_track(bpm: f64, first_seconds: f64, seconds: f64, rate: u32) -> Track {
    let n = (seconds * rate as f64) as usize;
    let mut l = vec![0.0f32; n];
    let mut r = vec![0.0f32; n];
    let beat = 60.0 / bpm * rate as f64;
    let mut at = first_seconds * rate as f64;
    while at < n as f64 - 400.0 {
        let start = at.round() as usize;
        for k in 0..300 {
            let env = (-(k as f64) / 60.0).exp();
            let v = (0.8 * env * (std::f64::consts::TAU * 1000.0 * k as f64 / rate as f64).sin()) as f32;
            if start + k < n {
                l[start + k] += v;
                r[start + k] += v;
            }
        }
        at += beat;
    }
    Track::new([l, r], rate, Grid::new(0.0, bpm))
}

/// RMS of a slice.
pub fn rms(x: &[f32]) -> f64 {
    if x.is_empty() {
        return 0.0;
    }
    (x.iter().map(|&v| v as f64 * v as f64).sum::<f64>() / x.len() as f64).sqrt()
}

/// Amplitude dB of `value` against `reference`.
pub fn db_ratio(value: f64, reference: f64) -> f64 {
    20.0 * (value.max(1e-12) / reference.max(1e-12)).log10()
}

/// Largest absolute sample-to-sample step in `x`.
pub fn max_step(x: &[f32]) -> f64 {
    x.windows(2).map(|w| (w[1] - w[0]).abs() as f64).fold(0.0, f64::max)
}

/// Largest absolute difference between two equal-length slices.
pub fn max_diff(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max)
}

/// Frequency from interpolated rising zero crossings, skipping `skip_seconds` at the start.
pub fn estimate_hz(x: &[f32], rate: u32, skip_seconds: f64) -> f64 {
    let start = (skip_seconds * rate as f64) as usize;
    let mut times = Vec::new();
    for i in start..x.len().saturating_sub(1) {
        if x[i] < 0.0 && x[i + 1] >= 0.0 {
            let frac = (-x[i] as f64) / ((x[i + 1] - x[i]) as f64).max(1e-30);
            times.push(i as f64 + frac);
        }
    }
    assert!(times.len() > 4, "too few zero crossings: {}", times.len());
    (times.len() - 1) as f64 * rate as f64 / (times[times.len() - 1] - times[0])
}

/// Cents between two frequencies.
pub fn cents(hz: f64, reference: f64) -> f64 {
    1200.0 * (hz / reference).log2()
}

/// A DC stereo track.
pub fn dc_track(value: f32, seconds: f64, rate: u32, bpm: f64) -> Track {
    let n = (seconds * rate as f64).round() as usize;
    Track::new([vec![value; n], vec![value; n]], rate, Grid::new(0.0, bpm))
}

/// Processes a deck into planars for `frames` in blocks of `block`.
pub fn render_deck(deck: &mut os_dj::Deck, frames: usize, block: usize) -> (Vec<f32>, Vec<f32>) {
    let mut out_l = Vec::with_capacity(frames);
    let mut out_r = Vec::with_capacity(frames);
    let mut l = vec![0.0f32; block];
    let mut r = vec![0.0f32; block];
    while out_l.len() < frames {
        let n = block.min(frames - out_l.len());
        deck.process(&mut l[..n], &mut r[..n]);
        out_l.extend_from_slice(&l[..n]);
        out_r.extend_from_slice(&r[..n]);
    }
    (out_l, out_r)
}

/// Processes a mixer into interleaved master and cue for `frames` in blocks of `block`.
pub fn render_mixer(mixer: &mut os_dj::Mixer, frames: usize, block: usize) -> (Vec<f32>, Vec<f32>) {
    let mut master = Vec::with_capacity(frames * 2);
    let mut cue = Vec::with_capacity(frames * 2);
    let mut m = vec![0.0f32; block * 2];
    let mut c = vec![0.0f32; block * 2];
    while master.len() < frames * 2 {
        let n = block.min(frames - master.len() / 2);
        mixer.process(&mut m[..n * 2], &mut c[..n * 2]);
        master.extend_from_slice(&m[..n * 2]);
        cue.extend_from_slice(&c[..n * 2]);
    }
    (master, cue)
}

/// Left channel of interleaved stereo.
pub fn left_of(interleaved: &[f32]) -> Vec<f32> {
    interleaved.iter().step_by(2).copied().collect()
}

/// Right channel of interleaved stereo.
pub fn right_of(interleaved: &[f32]) -> Vec<f32> {
    interleaved.iter().skip(1).step_by(2).copied().collect()
}
