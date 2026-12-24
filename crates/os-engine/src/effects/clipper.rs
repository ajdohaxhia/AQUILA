// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Stereo waveshaping and post-resampling sample ceiling for ML Limiter.
use super::dynamics::{Column, PEAK_GUARD_TAG};
use os_dsp::halfband::{Downsampler, LATENCY, Upsampler};

pub const DEFAULT: [i32; 6] = [0, 0, 0, 0, -1, 1];
pub const RANGES: [(i32, i32); 6] = [
    (-240, 240),
    (-480, 0),
    (0, 100),
    (-240, 240),
    (-480, 0),
    (0, 2),
];
const TAG: &[u8; 8] = b"MLCLIP01";
const SIZE: usize = 8 + 1 + 6 * 4;

fn body(raw: &[u8]) -> &[u8] {
    raw.strip_suffix(PEAK_GUARD_TAG).unwrap_or(raw)
}

pub fn settings(raw: &[u8]) -> Option<(bool, [i32; 6])> {
    let raw = body(raw);
    let chunk = raw.get(raw.len().checked_sub(SIZE)?..)?;
    let data = chunk.strip_prefix(TAG)?;
    let values = std::array::from_fn(|i| {
        let at = 1 + 4 * i;
        i32::from_le_bytes(data[at..at + 4].try_into().unwrap()).clamp(RANGES[i].0, RANGES[i].1)
    });
    Some((data[0] == 1, values))
}

/// Byte length without the CLIP extension or the optional peak guard.
pub fn base_len(raw: &[u8]) -> usize {
    body(raw).len() - if settings(raw).is_some() { SIZE } else { 0 }
}

pub fn store(raw: &mut Vec<u8>, active: bool, values: [i32; 6]) {
    if settings(raw).is_none() && !active && values == DEFAULT {
        return;
    }
    let guard = raw.ends_with(PEAK_GUARD_TAG);
    raw.truncate(base_len(raw));
    raw.extend_from_slice(TAG);
    raw.push(active as u8);
    for v in values {
        raw.extend_from_slice(&v.to_le_bytes());
    }
    if guard {
        raw.extend_from_slice(PEAK_GUARD_TAG);
    }
}

pub fn amplitude(tenths: i32) -> f32 {
    10f32.powf(tenths as f32 / 200.)
}

/// Quadratic knee tangent to unity at the lower edge and to the flat top at the upper edge.
pub fn shape(x: f32, threshold: f32, soft: f32) -> f32 {
    let width = threshold * soft;
    let edge = threshold - width;
    let a = x.abs();
    if a <= edge {
        x
    } else if a >= threshold + width {
        threshold.copysign(x)
    } else {
        (a - (a - edge) * (a - edge) / (4. * width)).copysign(x)
    }
}

/// The endpoints of one actual peak, measured on the two sides of the waveshaper.
/// Keep them paired even if a different sample or channel had the loudest output.
#[derive(Clone, Copy, Default)]
struct Cut {
    before: f32,
    after: f32,
}
impl Cut {
    fn observe(&mut self, before: f32, after: f32) {
        if before - after > self.before - self.after {
            *self = Self { before, after };
        }
    }
}

pub fn merge_history(dst: &mut Column, src: Column) {
    if src.input - src.level > dst.input - dst.level {
        dst.input = src.input;
        dst.level = src.level;
    }
    dst.output = dst.output.max(src.output);
    dst.gain = dst.gain.min(src.gain);
}

#[derive(Default)]
struct Channel {
    up: [Upsampler; 2],
    down: [Downsampler; 2],
    align: f32,
    cuts: [Cut; 32],
    cursor: usize,
}
impl Channel {
    fn sample(&mut self, x: f32, mode: i32, mut clip: impl FnMut(f32) -> f32) -> f32 {
        if mode == 0 {
            return clip(x);
        }
        let mut pair = self.up[0].process(x);
        for s in &mut pair {
            *s = if mode == 1 {
                clip(*s)
            } else {
                let four = self.up[1].process(*s).map(&mut clip);
                std::mem::replace(&mut self.align, self.down[1].process(four))
            };
        }
        self.down[0].process(pair)
    }
    fn output_cut(&mut self, cut: Cut, mode: i32) -> Cut {
        // The clip observation is taken between interpolation and decimation.
        // Align it to the output timeline to the nearest base-rate sample.
        let delay = latency(mode).div_ceil(2);
        self.cuts[self.cursor] = cut;
        let out = self.cuts[(self.cursor + 32 - delay) % 32];
        self.cursor = (self.cursor + 1) % 32;
        out
    }
    fn reset(&mut self) {
        self.cuts.fill(Cut::default());
        self.cursor = 0;
        for filter in &mut self.up {
            filter.reset();
        }
        for filter in &mut self.down {
            filter.reset();
        }
        self.align = 0.;
    }
}

pub fn latency(mode: i32) -> usize {
    match mode {
        0 => 0,
        1 => LATENCY,
        _ => LATENCY + (LATENCY + 1) / 2,
    }
}

#[derive(Default)]
pub struct Clipper {
    channels: [Channel; 2],
    mode: i32,
    smooth: Option<[f32; 5]>,
}
impl Clipper {
    pub fn reset(&mut self) {
        for chan in &mut self.channels {
            chan.reset();
        }
        self.smooth = None;
    }
    pub fn process(&mut self, l: &mut [f32], r: &mut [f32], v: [i32; 6], rate: f32) -> Column {
        if self.mode != v[5] {
            self.reset();
            self.mode = v[5];
        }
        let target = [
            amplitude(v[0]),
            amplitude(v[1]),
            v[2] as f32 / 100.,
            amplitude(v[3]),
            amplitude(v[4]),
        ];
        let current = self.smooth.get_or_insert(target);
        let coeff = 1. - (-1. / (rate * 0.003)).exp();
        let mut meter = Column {
            gain: 1.,
            ..Default::default()
        };
        for (left, right) in l.iter_mut().zip(r) {
            for (x, t) in current.iter_mut().zip(target) {
                *x += coeff * (t - *x);
            }
            let [drive, threshold, soft, output, ceiling] = *current;
            for (ch, s) in self.channels.iter_mut().zip([left, right]) {
                let input = *s * drive;
                let mut cut = Cut::default();
                let shaped = ch.sample(input, self.mode, |x| {
                    let y = shape(x, threshold, soft);
                    cut.observe(x.abs(), y.abs());
                    y
                }) * output;
                let limit = ceiling.min(target[4]);
                *s = shaped.clamp(-limit, limit);
                let mut event = ch.output_cut(cut, self.mode);
                event.before *= output;
                event.after *= output;
                // The ceiling is downstream of output trim and the decimator.
                if shaped.abs() > limit {
                    event.observe(shaped.abs(), limit);
                }
                let ratio = if event.before > 0. {
                    event.after / event.before
                } else {
                    1.
                };
                merge_history(
                    &mut meter,
                    Column {
                        input: event.before,
                        level: event.after,
                        output: s.abs(),
                        gain: ratio,
                        ..Default::default()
                    },
                );
            }
        }
        meter
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    #[test]
    fn history_marks_real_cuts_at_the_output_peak_in_each_mode() {
        for mode in 0..3 {
            let mut c = Clipper::default();
            let mut marks = Vec::new();
            for i in 0usize..200 {
                let amp = if i == 70 { 1.0 } else { 0.02 };
                let mut l = [amp];
                let mut r = [-amp * 0.7];
                let v = [0, -120, 0, -60, 0, mode];
                let col = c.process(&mut l, &mut r, v, 48000.);
                if col.input - col.level > 0.05 {
                    marks.push((i, col.input - col.level));
                }
                if i < 65 {
                    assert_eq!(col.input, 0., "Output trim must not look like clipping");
                }
            }
            let strongest = marks.iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap().0;
            assert!(strongest.abs_diff(70usize + latency(mode)) <= 1);
        }
        let mut c = Clipper::default();
        let mut l = [0.6];
        let mut r = [0.1];
        let col = c.process(&mut l, &mut r, [0, 0, 0, 0, -120, 0], 48000.);
        assert_eq!(col.input, 0.6);
        assert_eq!(col.level, amplitude(-120));
    }
    #[test]
    fn oversampling_reduces_folded_harmonics_and_reports_delay() {
        let mut folded = [0.; 3];
        for mode in 0..3 {
            let mut c = Clipper::default();
            let mut impulse = [0.; 160];
            impulse[0] = 0.1;
            let mut right = impulse;
            let v = [0, -120, 0, 0, 0, mode];
            c.process(&mut impulse, &mut right, v, 48000.);
            let peak = (0..impulse.len())
                .max_by(|&a, &b| impulse[a].abs().total_cmp(&impulse[b].abs()))
                .unwrap();
            assert_eq!(peak, latency(mode));
            let mut l = (0..6000)
                .map(|i| (TAU * 11000. * i as f32 / 48000.).sin())
                .collect::<Vec<_>>();
            let mut r = l.clone();
            let m = c.process(&mut l, &mut r, v, 48000.);
            assert!(m.gain < 0.3);
            assert_eq!(l, r);
            let (mut re, mut im) = (0f64, 0f64);
            for (i, x) in l[1200..].iter().enumerate() {
                let phase = std::f64::consts::TAU * 15000. * i as f64 / 48000.;
                re += *x as f64 * phase.cos();
                im += *x as f64 * phase.sin();
            }
            folded[mode as usize] = re.hypot(im);
        }
        assert!(
            folded[1] < folded[0] * 0.1 && folded[2] < folded[0] * 0.1,
            "{folded:?}"
        );
    }
    #[test]
    fn ceiling_follows_output_and_knee_meets_unity_smoothly() {
        assert_eq!(shape(0.29, 0.6, 0.5), 0.29);
        assert!(shape(0.6, 0.6, 0.5) < 0.6);
        for mode in 0..3 {
            let mut c = Clipper::default();
            let mut l = [1.; 1024];
            let mut r = [-1.; 1024];
            c.process(&mut l, &mut r, [120, -60, 64, 120, -90, mode], 48000.);
            assert!(
                l.iter()
                    .zip(r)
                    .all(|(&v, r)| v.abs() <= amplitude(-90) && v == -r)
            );
            assert!((l[1023] - amplitude(-90)).abs() < 1e-6);
        }
    }
}
