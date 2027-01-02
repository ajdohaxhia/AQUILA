// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! Shared deterministic test inputs: SplitMix64 (G. L. Steele Jr., D. Lea and C. H. Flood,
//! "Fast splittable pseudorandom number generators", OOPSLA 2014, public domain algorithm) and
//! generators of parts, busy curves and drawn lines. The engine itself contains no randomness.

#![allow(dead_code)]

use os_energy::{Part, PartKind};

pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn unit(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / 16_777_216.0
    }
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.unit()
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BusyMode {
    /// Musical varying busy: a slow reflected walk with momentum.
    Smooth,
    /// Independent uniform value on every bar (the hard case for the measure).
    Wild,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Block,
    Linear8,
    Cosine8,
    SlowWalk,
    WhiteNoise,
    FlatZero,
    FlatOne,
}

impl Family {
    pub fn name(self) -> &'static str {
        match self {
            Family::Block => "block",
            Family::Linear8 => "linear8",
            Family::Cosine8 => "cosine8",
            Family::SlowWalk => "slowwalk",
            Family::WhiteNoise => "white",
            Family::FlatZero => "flat0",
            Family::FlatOne => "flat1",
        }
    }
}

pub const KINDS: [PartKind; 6] =
    [PartKind::Drums, PartKind::Bass, PartKind::Chords, PartKind::Melody, PartKind::Voice, PartKind::Extra];

pub fn make_parts(rng: &mut Rng, n: usize, bars: usize, mode: BusyMode) -> Vec<Part> {
    let mut parts = Vec::with_capacity(n);
    for i in 0..n {
        let weight = rng.range(0.2, 1.0);
        let busy = match mode {
            BusyMode::Smooth => {
                let mut row = Vec::with_capacity(bars);
                let mut v = rng.range(0.25, 0.85);
                let mut dir = if rng.unit() < 0.5 { -1.0 } else { 1.0 };
                for _ in 0..bars {
                    row.push(v);
                    if rng.unit() < 0.2 {
                        dir = -dir;
                    }
                    v += dir * rng.range(0.04, 0.18);
                    if v > 0.98 {
                        v = 0.98;
                        dir = -1.0;
                    }
                    if v < 0.08 {
                        v = 0.08;
                        dir = 1.0;
                    }
                }
                row
            }
            BusyMode::Wild => (0..bars).map(|_| rng.range(0.05, 1.0)).collect(),
        };
        parts.push(Part::new(KINDS[i % KINDS.len()], weight, busy));
    }
    parts
}

pub fn make_line(rng: &mut Rng, bars: usize, family: Family) -> Vec<f32> {
    match family {
        Family::Block => {
            let mut out = Vec::with_capacity(bars);
            let mut at = 0usize;
            while at < bars {
                let len = if bars <= 8 {
                    4
                } else if rng.unit() < 0.5 {
                    4
                } else {
                    8
                };
                let v = rng.range(0.08, 0.92);
                for _ in 0..len.min(bars - at) {
                    out.push(v);
                }
                at += len;
            }
            out
        }
        Family::Linear8 | Family::Cosine8 => {
            let segments = bars.div_ceil(8);
            let pts: Vec<f32> = (0..=segments).map(|_| rng.range(0.10, 0.90)).collect();
            let mut out = Vec::with_capacity(bars);
            for b in 0..bars {
                let k = b / 8;
                let f = (b % 8) as f32 / 8.0;
                let f = if family == Family::Cosine8 { 0.5 - 0.5 * (std::f32::consts::PI * f).cos() } else { f };
                out.push(pts[k] * (1.0 - f) + pts[k + 1] * f);
            }
            out
        }
        Family::SlowWalk => {
            let mut out = Vec::with_capacity(bars);
            let mut v = rng.range(0.2, 0.8);
            let mut dir = if rng.unit() < 0.5 { -1.0 } else { 1.0 };
            for _ in 0..bars {
                out.push(v);
                if rng.unit() < 0.15 {
                    dir = -dir;
                }
                v += dir * rng.range(0.03, 0.10);
                if v > 0.97 {
                    v = 0.97;
                    dir = -1.0;
                }
                if v < 0.03 {
                    v = 0.03;
                    dir = 1.0;
                }
            }
            out
        }
        Family::WhiteNoise => (0..bars).map(|_| rng.range(0.05, 0.95)).collect(),
        Family::FlatZero => vec![0.0; bars],
        Family::FlatOne => vec![1.0; bars],
    }
}

/// A random line that is not flat (for correlation tests; flat lines are tested separately).
pub fn make_varied_line(rng: &mut Rng, bars: usize, family: Family) -> Vec<f32> {
    if matches!(family, Family::FlatZero | Family::FlatOne) {
        return make_line(rng, bars, family);
    }
    let mut line = make_line(rng, bars, family);
    for _ in 0..50 {
        let min = line.iter().cloned().fold(f32::INFINITY, f32::min);
        let max = line.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
        if max - min >= 0.08 {
            break;
        }
        line = make_line(rng, bars, family);
    }
    line
}

/// Block means over 4-bar blocks, repeated per bar: the best a block-constant energy could do.
pub fn block_means(line: &[f32], bars: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; bars];
    let mut at = 0usize;
    while at < bars {
        let to = (at + 4).min(bars);
        let mean = line[at..to].iter().sum::<f32>() / (to - at) as f32;
        for v in &mut out[at..to] {
            *v = mean;
        }
        at = to;
    }
    out
}
