// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! 75% overlap STFT. Two Hann windows sum to 1.5 after overlap-add.
//! Transfer the smoothed vocal spectrum while retaining carrier phase and stereo balance.
use super::{Readings, Settings};
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex, num_complex::Complex32};
use std::sync::{Arc, atomic::Ordering::Relaxed};
pub const N: usize = 512;
const HOP: usize = N / 4;
const BINS: usize = N / 2 + 1;
pub(super) struct Spectral {
    forward: Arc<dyn RealToComplex<f32>>,
    inverse: Arc<dyn ComplexToReal<f32>>,
    window: [f32; N],
    time: Vec<f32>,
    scratch: Vec<Complex32>,
    bins: [Vec<Complex32>; 3],
    ring: [[f32; N]; 3],
    out: [[f32; N]; 2],
    at: usize,
    env: [f32; BINS],
    display: [f32; 32],
}
impl Default for Spectral {
    fn default() -> Self {
        let mut plan = RealFftPlanner::new();
        let forward = plan.plan_fft_forward(N);
        let inverse = plan.plan_fft_inverse(N);
        let len = forward.get_scratch_len().max(inverse.get_scratch_len());
        Self {
            window: std::array::from_fn(|i| {
                0.5 - 0.5 * (i as f32 * std::f32::consts::TAU / N as f32).cos()
            }),
            time: forward.make_input_vec(),
            scratch: vec![Complex32::default(); len],
            bins: std::array::from_fn(|_| forward.make_output_vec()),
            forward,
            inverse,
            ring: [[0.; N]; 3],
            out: [[0.; N]; 2],
            at: 0,
            env: [0.; BINS],
            display: [0.; 32],
        }
    }
}
impl Spectral {
    pub fn clear(&mut self) {
        self.ring.fill([0.; N]);
        self.out.fill([0.; N]);
        self.env.fill(0.);
        self.display.fill(0.);
        self.at = 0;
    }
    pub fn publish(&self, ui: &Readings) {
        for (dest, &x) in ui.spectrum.iter().zip(&self.display) {
            dest.store(x.to_bits(), Relaxed);
        }
    }
    pub fn tick(
        &mut self,
        m: f32,
        carrier: [f32; 2],
        p: &Settings,
        rate: f32,
        solo: i32,
    ) -> [f32; 2] {
        let at = self.at;
        self.ring[0][at] = m;
        self.ring[1][at] = carrier[0];
        self.ring[2][at] = carrier[1];
        let out = std::array::from_fn(|ch| std::mem::take(&mut self.out[ch][at]));
        self.at = (at + 1) % N;
        if self.at % HOP == 0 {
            self.frame(p, rate, solo);
        }
        out
    }
    fn frame(&mut self, p: &Settings, rate: f32, solo: i32) {
        for ch in 0..3 {
            for i in 0..N {
                self.time[i] = self.ring[ch][(self.at + i) % N] * self.window[i];
            }
            self.forward
                .process_with_scratch(&mut self.time, &mut self.bins[ch], &mut self.scratch)
                .unwrap();
        }
        let coeff = |ms: i32| 1. - (-1000. * HOP as f32 / (rate * ms as f32)).exp();
        let attack = coeff(p[12]);
        let release = coeff(p[13]);
        let mut power = [0.; BINS];
        let mut input = [0.; BINS];
        for i in 0..BINS {
            input[i] = self.bins[0][i].norm_sqr();
            power[i] = (self.bins[1][i].norm_sqr() + self.bins[2][i].norm_sqr()) * 0.5;
        }
        let smooth = |x: &[f32; BINS], i: usize| {
            let radius = if p[11] == 0 { 3 + i / 18 } else { 1 + i / 36 };
            let slice = &x[i.saturating_sub(radius)..(i + radius + 1).min(BINS)];
            (slice.iter().sum::<f32>() / slice.len() as f32).sqrt()
        };
        if p[17] == 0 {
            for i in 0..BINS {
                let target = smooth(&input, i);
                self.env[i] += (target - self.env[i])
                    * if target > self.env[i] {
                        attack
                    } else {
                        release
                    };
            }
        }
        let shift = 2f32.powf(-p[14] as f32 / 120. - p[33] as f32 * 0.24);
        self.display.fill(0.);
        for i in 0..BINS {
            let band = ((i as f32 * rate / N as f32 / 80.).max(1.).log2() * 32. / 200f32.log2())
                .min(31.) as usize;
            self.display[band] = self.display[band].max(self.env[i] / N as f32);
            let pos = (i as f32 * shift).min((BINS - 1) as f32);
            let j = pos as usize;
            let voice = self.env[j] + pos.fract() * (self.env[(j + 1).min(BINS - 1)] - self.env[j]);
            let gain = if i == 0 || (solo >= 0 && band != solo as usize) {
                0.
            } else {
                (voice / (smooth(&power, i) + 0.02)).min(10.)
                    * 10f32.powf(p[35 + band] as f32 / 200.)
            };
            for ch in 1..=2 {
                self.bins[ch][i] *= gain;
            }
        }
        for ch in 0..2 {
            self.inverse
                .process_with_scratch(&mut self.bins[ch + 1], &mut self.time, &mut self.scratch)
                .unwrap();
            for i in 0..N {
                self.out[ch][(self.at + i) % N] += self.time[i] * self.window[i] / (1.5 * N as f32);
            }
        }
    }
}
