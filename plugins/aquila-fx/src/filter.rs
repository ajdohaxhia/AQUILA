// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Filters, crossovers, delays and oversampling for the effects.

use std::f64::consts::{FRAC_1_SQRT_2, PI};

/// Below this a filter's memory is nothing: numbers that small make processors slow.
const NOTHING: f64 = 1e-20;

fn settled(v: f64) -> f64 { if v.abs() < NOTHING { 0.0 } else { v } }

/// How a state variable filter is tuned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tuning { g: f64, k: f64, a: f64 }

impl Tuning {
    pub fn new(hz: f64, q: f64, rate: f64) -> Tuning {
        let g = (PI * (hz / rate).clamp(1e-6, 0.49)).tan();
        let k = 1.0 / q;
        Tuning { g, k, a: 1.0 / (1.0 + g * (g + k)) }
    }

    /// 12 dB per octave without a bump at the corner.
    pub fn flat(hz: f64, rate: f64) -> Tuning { Tuning::new(hz, FRAC_1_SQRT_2, rate) }
}

/// A state variable filter (trapezoidal integrators), steady while its frequency moves.
#[derive(Clone, Copy, Debug, Default)]
pub struct Svf { low: f64, band: f64 }

impl Svf {
    /// The low, band and high parts of `x`.
    pub fn run(&mut self, t: &Tuning, x: f64) -> [f64; 3] {
        let high = (x - (t.k + t.g) * self.band - self.low) * t.a;
        let band = t.g * high + self.band;
        self.band = settled(t.g * high + band);
        let low = t.g * band + self.low;
        self.low = settled(t.g * band + low);
        [low, band, high]
    }

    pub fn low(&mut self, t: &Tuning, x: f64) -> f64 { self.run(t, x)[0] }
    pub fn high(&mut self, t: &Tuning, x: f64) -> f64 { self.run(t, x)[2] }
}

/// Two of the same filter one after the other: 24 dB per octave.
#[derive(Clone, Copy, Debug, Default)]
pub struct Steep(Svf, Svf);

impl Steep {
    pub fn low(&mut self, t: &Tuning, x: f64) -> f64 { let x = self.0.low(t, x); self.1.low(t, x) }
    pub fn high(&mut self, t: &Tuning, x: f64) -> f64 { let x = self.0.high(t, x); self.1.high(t, x) }
}

/// Splits a sound at 24 dB per octave in two bands that add up flat (Linkwitz-Riley).
#[derive(Clone, Copy, Debug, Default)]
pub struct Crossover { first: Svf, low: Svf, high: Svf }

impl Crossover {
    /// The low and high band; `t` is [`Tuning::flat`].
    pub fn split(&mut self, t: &Tuning, x: f64) -> [f64; 2] {
        let [low, _, high] = self.first.run(t, x);
        [self.low.low(t, low), self.high.high(t, high)]
    }

    /// What `split` does to the whole sound, for a band beside it: the two bands' sum.
    pub fn whole(&mut self, t: &Tuning, x: f64) -> f64 { let [low, high] = self.split(t, x); low + high }
}

/// A one-pole filter: a smooth way from one value to the next, in `ms` (63 %).
#[derive(Clone, Copy, Debug)]
pub struct Smooth { value: f64, step: f64 }

impl Smooth {
    pub fn new(value: f64, ms: f64, rate: f64) -> Smooth { Smooth { value, step: 1.0 - (-1000.0 / (ms * rate)).exp() } }
    pub fn jump(&mut self, value: f64) { self.value = value; }
    pub fn to(&mut self, target: f64) -> f64 {
        self.value += (target - self.value) * self.step;
        if (target - self.value).abs() < 1e-7 { self.value = target; }
        self.value
    }
    pub fn now(&self) -> f64 { self.value }
}

/// Takes the standing part out of a sound.
#[derive(Clone, Copy, Debug, Default)]
pub struct Centre { x: f64, y: f64 }

impl Centre {
    pub fn run(&mut self, x: f64, rate: f64) -> f64 {
        let y = x - self.x + (1.0 - 2.0 * PI * 5.0 / rate) * self.y;
        self.x = x;
        self.y = settled(y);
        self.y
    }
}

/// A delay line of whole samples or anything between.
#[derive(Clone, Debug)]
pub struct Delay { line: Vec<f32>, at: usize }

impl Delay {
    /// Room for `longest` samples.
    pub fn new(longest: usize) -> Delay { Delay { line: vec![0.0; (longest + 4).next_power_of_two()], at: 0 } }
    pub fn clear(&mut self) { self.line.fill(0.0); }
    pub fn push(&mut self, x: f32) {
        self.at = (self.at + 1) & (self.line.len() - 1);
        self.line[self.at] = x;
    }
    /// The sample pushed `back` pushes ago (0: the last one).
    pub fn tap(&self, back: usize) -> f32 { self.line[self.at.wrapping_sub(back) & (self.line.len() - 1)] }
    /// Between the samples, by a cubic through the four around: `back` is at least 1.
    pub fn between(&self, back: f32) -> f32 {
        let whole = back.floor();
        let (k, t) = (whole as usize, back - whole);
        let (a, b, c, d) = (self.tap(k - 1), self.tap(k), self.tap(k + 1), self.tap(k + 2));
        let (p, q) = ((c - a) * 0.5, (d - b) * 0.5);
        ((2.0 * (b - c) + p + q) * t + (3.0 * (c - b) - 2.0 * p - q)) * t * t + p * t + b
    }
}

/// The largest value of the last `width` ones.
#[derive(Clone, Debug)]
pub struct Highest { width: usize, count: usize, queue: std::collections::VecDeque<(usize, f32)> }

impl Highest {
    pub fn new(width: usize) -> Highest { Highest { width, count: 0, queue: std::collections::VecDeque::with_capacity(width + 2) } }
    pub fn clear(&mut self) { self.queue.clear(); }
    pub fn push(&mut self, v: f32) -> f32 {
        self.count = self.count.wrapping_add(1);
        while self.queue.back().is_some_and(|b| b.1 <= v) { self.queue.pop_back(); }
        self.queue.push_back((self.count, v));
        while self.queue.front().is_some_and(|f| self.count.wrapping_sub(f.0) >= self.width) { self.queue.pop_front(); }
        self.queue.front().map_or(0.0, |f| f.1)
    }
}

/// Four times the rate and back, for a sound that is bent on the way: a line of 129 taps up and the same one down,
/// 32 samples of delay in all. At 48 kHz it is flat to 20 kHz, and what it leaves folded back lies above that.
pub const LATE: usize = 32;
const TAPS: usize = 129;
const MIDDLE: usize = TAPS / 2;

fn taps() -> &'static [f64; TAPS] {
    static LINE: std::sync::OnceLock<[f64; TAPS]> = std::sync::OnceLock::new();
    LINE.get_or_init(|| {
        // Cut at the original's half rate, under a Kaiser window of 80 dB.
        let bessel = |x: f64| (1..40).fold((1.0, 1.0), |(sum, term), k| { let term = term * (x / f64::from(2 * k)).powi(2); (sum + term, term) }).0;
        let mut line = [0.0; TAPS];
        for (n, tap) in line.iter_mut().enumerate() {
            let x = n as f64 - MIDDLE as f64;
            let sinc = if x == 0.0 { 1.0 } else { (PI * x / 4.0).sin() / (PI * x / 4.0) };
            *tap = sinc * bessel(7.857 * (1.0 - (x / MIDDLE as f64).powi(2)).max(0.0).sqrt());
        }
        let sum: f64 = line.iter().sum();
        line.map(|tap| tap / sum)
    })
}

/// The last `N` values, the newest first.
#[derive(Clone, Debug)]
struct Line<const N: usize> { v: [f64; N], at: usize }

impl<const N: usize> Default for Line<N> {
    fn default() -> Self { Line { v: [0.0; N], at: 0 } }
}

impl<const N: usize> Line<N> {
    fn push(&mut self, x: f64) {
        self.at = if self.at == 0 { N - 1 } else { self.at - 1 };
        self.v[self.at] = x;
    }
    fn weigh<'a>(&self, by: impl Iterator<Item = &'a f64>) -> f64 {
        let (head, tail) = self.v.split_at(self.at);
        tail.iter().chain(head).zip(by).map(|(v, w)| v * w).sum()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Oversampler { up: Line<{ TAPS / 4 + 1 }>, down: Line<TAPS> }

impl Oversampler {
    /// One sample through `bend`, which gets the four in its place one after the other.
    pub fn run(&mut self, x: f64, mut bend: impl FnMut(f64) -> f64) -> f64 {
        let taps = taps();
        self.up.push(x);
        let mut out = 0.0;
        for phase in 0..4 {
            self.down.push(bend(4.0 * self.up.weigh(taps[phase..].iter().step_by(4))));
            // The first of the four is the one in the original's place.
            if phase == 0 { out = self.down.weigh(taps.iter()); }
        }
        out
    }
}
