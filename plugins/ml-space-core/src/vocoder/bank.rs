// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Independent, logarithmically spaced analysis and synthesis bands.
//! The envelope stays with its analysis band when the synthesis frequencies move.
use super::{Readings, Settings};
use std::sync::atomic::Ordering::Relaxed;
#[derive(Clone, Copy, Default)]
struct Filter {
    a: f32,
    b: f32,
    c: f32,
    k: f32,
}
impl Filter {
    fn new(hz: f32, rate: f32, q: f32) -> Self {
        let g = (std::f32::consts::PI * (hz / rate).min(0.45)).tan();
        let k = 1. / q;
        let a = 1. / (1. + g * (g + k));
        Self {
            a,
            b: g * a,
            c: g * g * a,
            k,
        }
    }
    #[inline]
    fn run(self, x: f32, state: &mut [f32; 2]) -> f32 {
        let d = x - state[1];
        let bp = self.a * state[0] + self.b * d;
        let lp = state[1] + self.b * state[0] + self.c * d;
        state[0] = 2. * bp - state[0];
        state[1] = 2. * lp - state[1];
        bp * self.k
    }
}
#[derive(Clone, Copy, Default)]
struct Band {
    analysis: Filter,
    synthesis: Filter,
    state: [[f32; 2]; 3],
    env: f32,
    level: f32,
    goal: f32,
}
pub(super) struct Studio {
    bands: [Band; 64],
    count: usize,
    rate: f32,
    last: [i32; 5],
    attack: f32,
    release: f32,
    shift: i32,
    solo: i32,
    freeze: bool,
}
impl Default for Studio {
    fn default() -> Self {
        Self {
            bands: [Band::default(); 64],
            count: 32,
            rate: 0.,
            last: [-1; 5],
            attack: 0.,
            release: 0.,
            shift: 0,
            solo: -1,
            freeze: false,
        }
    }
}
impl Studio {
    pub fn configure(&mut self, p: &Settings, rate: f32, solo: i32) {
        self.count = if p[11] == 0 { 32 } else { 64 };
        self.solo = solo;
        self.shift = p[33] * (self.count as i32 / 32);
        self.freeze = p[17] != 0;
        let next = [p[11], p[12], p[13], p[14], p[4]];
        let changed = self.last != next || self.rate != rate;
        self.last = next;
        self.rate = rate;
        if changed {
            self.attack = 1. - (-1000. / (rate * p[12] as f32)).exp();
            self.release = 1. - (-1000. / (rate * p[13] as f32)).exp();
        }
        let top = (rate * 0.42).min(16000.);
        for (i, b) in self.bands[..self.count].iter_mut().enumerate() {
            let index = i * 32 / self.count;
            if changed {
                let hz = 80. * (top / 80.).powf((i as f32 + 0.5) / self.count as f32);
                let q = self.count as f32 * (0.105 + p[4] as f32 * 0.00015);
                b.analysis = Filter::new(hz, rate, q);
                b.synthesis = Filter::new(hz * 2f32.powf(p[14] as f32 / 120.), rate, q);
            }
            b.goal = if solo < 0 || index == solo as usize {
                10f32.powf(p[35 + index] as f32 / 200.)
            } else {
                0.
            };
        }
    }
    pub fn process(&mut self, m: f32, c: [f32; 2]) -> [f32; 2] {
        let mut env = [0.; 64];
        for (i, b) in self.bands[..self.count].iter_mut().enumerate() {
            let x = b.analysis.run(m, &mut b.state[0]).abs();
            if !self.freeze {
                b.env += (x - b.env) * if x > b.env { self.attack } else { self.release };
            }
            env[i] = b.env;
        }
        let mut out = [0.; 2];
        for (i, b) in self.bands[..self.count].iter_mut().enumerate() {
            let pos = (i as i32 - self.shift).clamp(0, self.count as i32 - 1) as usize;
            b.level += (b.goal - b.level) * 0.007;
            let gain = env[pos] * b.level * 14.;
            for ch in 0..2 {
                out[ch] += gain * b.synthesis.run(c[ch], &mut b.state[ch + 1]);
            }
        }
        out
    }
    pub fn publish(&self, ui: &Readings) {
        for (dest, b) in ui
            .spectrum
            .iter()
            .zip(self.bands[..self.count].chunks_exact(self.count / 32))
        {
            dest.store(
                b.iter().map(|x| x.env).fold(0., f32::max).to_bits(),
                Relaxed,
            );
        }
    }
}
