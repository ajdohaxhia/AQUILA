// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::Settings;

#[derive(Default)]
struct Line {
    samples: Vec<f32>,
    write: usize,
}
impl Line {
    fn resize(&mut self, n: usize) {
        self.samples.resize(n, 0.);
        self.clear();
    }
    fn clear(&mut self) {
        self.write = 0;
        self.samples.fill(0.);
    }
    fn read(&self, delay: f32) -> f32 {
        let n = self.samples.len();
        let at = (self.write + n - delay as usize) % n;
        self.samples[at] + delay.fract() * (self.samples[(at + n - 1) % n] - self.samples[at])
    }
    fn push(&mut self, x: f32) {
        self.samples[self.write] = x;
        self.write = (self.write + 1) % self.samples.len();
    }
}
#[derive(Default)]
pub(super) struct Rack {
    delay: [Line; 2],
    chorus: [Line; 2],
    room: [Line; 4],
    damping: [f32; 4],
    phase: f32,
    rate: f32,
    amount: [f32; 4],
    smooth: f32,
}
impl Rack {
    pub fn prepare(&mut self, rate: f32) {
        self.rate = rate;
        self.smooth = 1. - (-200. / rate).exp();
        for line in &mut self.delay {
            line.resize((rate * 0.4) as usize);
        }
        for line in &mut self.chorus {
            line.resize((rate * 0.03) as usize);
        }
        for (line, sec) in self.room.iter_mut().zip([0.0297, 0.0371, 0.0411, 0.0437]) {
            line.resize((rate * sec) as usize);
        }
    }
    pub fn reset(&mut self) {
        for line in self
            .delay
            .iter_mut()
            .chain(&mut self.chorus)
            .chain(&mut self.room)
        {
            line.clear();
        }
        self.phase = 0.;
        self.amount.fill(0.);
        self.damping.fill(0.);
    }
    pub fn process(&mut self, mut x: [f32; 2], p: &Settings, wheel: f32) -> [f32; 2] {
        let morph = wheel.max(p[34] as f32 * 0.01);
        for i in 0..4 {
            let goal = (p[28 + i] as f32 * 0.01 + morph * [0.2, 0.6, 0.25, 0.45][i]).min(1.);
            self.amount[i] += (goal - self.amount[i]) * self.smooth;
        }
        let [drive, chorus, delay, reverb] = self.amount;
        if [drive, chorus, delay, reverb] == [0.; 4] {
            return x;
        }
        if drive > 0.0001 {
            for y in &mut x {
                *y += drive * (((*y) * (1. + drive * 6.)).tanh() * 0.72 - *y);
            }
        }
        self.phase = (self.phase + 0.36 / self.rate).fract();
        for (ch, line) in self.chorus.iter_mut().enumerate() {
            let time = 0.014 + 0.003 * (self.phase * std::f32::consts::TAU + ch as f32 * 2.1).sin();
            let tap = line.read(self.rate * time);
            line.push(x[ch]);
            x[ch] += (tap - x[ch]) * 0.47 * chorus;
        }
        let echo = [
            self.delay[0].read(self.rate * 0.31),
            self.delay[1].read(self.rate * 0.375),
        ];
        for ch in 0..2 {
            self.delay[ch].push(x[ch] * delay + echo[1 - ch] * 0.43);
            x[ch] += echo[ch] * 0.62 * delay.sqrt();
        }
        // Orthogonal feedback matrix with damped high frequencies.
        for (d, line) in self.damping.iter_mut().zip(&self.room) {
            *d += 0.48 * (line.samples[line.write] - *d);
        }
        let sum = self.damping.iter().sum::<f32>() * 0.5;
        for i in 0..4 {
            self.room[i].push(x[i % 2] * reverb + (sum - self.damping[i]) * 0.82);
        }
        for ch in 0..2 {
            x[ch] += (self.damping[ch] + self.damping[ch + 2]) * 0.31 * reverb.sqrt();
        }
        x
    }
}
