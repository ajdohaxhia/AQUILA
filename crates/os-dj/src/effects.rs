// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA
//
// What a DJ throws on a record: an echo and a hall that ring on after they are let go and after the record has stopped, a
// flanger and a gate that go with its beats. Nothing here is heard, or costs anything, before one of them is used.
//
// Sources: J. O. Smith, "Physical Audio Signal Processing" (CCRMA, online), for delay lines and the flanger; J.-M. Jot and
// A. Chaigne, "Digital delay networks for designing artificial reverberators" (AES 90, 1991), for the hall.

use crate::math::{GainRamp, sample_or_zero};

/// The effects of a deck, by their number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Half a beat later, again and again.
    Echo,
    /// A large room.
    Hall,
    /// The sound beside itself, nearer and further over eight beats.
    Flanger,
    /// Cut into eighths.
    Gate,
}

/// How many effects there are.
pub const EFFECTS: usize = 4;

/// A delay line for both sides, read between its samples.
#[derive(Clone, Debug)]
struct Line { held: Vec<[f32; 2]>, at: usize }

impl Line {
    fn new(frames: usize) -> Line { Line { held: vec![[0.0; 2]; frames.max(8)], at: 0 } }

    fn read(&self, back: f64) -> [f32; 2] {
        let long = self.held.len();
        let back = back.clamp(1.0, (long - 2) as f64);
        let (whole, part) = (back.floor() as usize, back.fract() as f32);
        let (a, b) = (self.held[(self.at + long - whole) % long], self.held[(self.at + long - whole - 1) % long]);
        [a[0] + (b[0] - a[0]) * part, a[1] + (b[1] - a[1]) * part]
    }

    fn write(&mut self, v: [f32; 2]) {
        self.held[self.at] = [sample_or_zero(v[0]), sample_or_zero(v[1])];
        self.at = (self.at + 1) % self.held.len();
    }
}

/// Four delay lines that feed each other.
#[derive(Clone, Debug)]
struct Hall { lines: [Vec<f32>; 4], at: [usize; 4], soft: [f32; 4] }

impl Hall {
    fn new(rate: f64) -> Hall {
        let long = |ms: f64| vec![0.0f32; ((ms / 1000.0 * rate) as usize).max(16)];
        Hall { lines: [long(31.3), long(41.9), long(53.7), long(67.1)], at: [0; 4], soft: [0.0; 4] }
    }

    fn run(&mut self, l: f32, r: f32, damp: f32) -> [f32; 2] {
        let mut out = [0.0f32; 4];
        for k in 0..4 {
            let v = self.lines[k][self.at[k]];
            self.soft[k] += damp * (v - self.soft[k]);
            out[k] = self.soft[k];
        }
        let sum = 0.5 * (out[0] + out[1] + out[2] + out[3]);
        let into = [l, r, 0.6 * (l - r) + 0.4 * l, 0.6 * (r - l) + 0.4 * r];
        for k in 0..4 {
            self.lines[k][self.at[k]] = sample_or_zero(into[k] + 0.84 * (out[k] - sum));
            self.at[k] = (self.at[k] + 1) % self.lines[k].len();
        }
        [out[0] + 0.7 * out[2], out[1] + 0.7 * out[3]]
    }
}

/// The effects of one deck.
#[derive(Clone, Debug)]
pub struct Effects {
    rate: f64,
    on: [bool; EFFECTS],
    amount: [GainRamp; EFFECTS],
    echo: Line,
    /// How far back the echo is now: it glides to where the tempo wants it.
    back: f64,
    warm: [f32; 2],
    hall: Hall,
    near: Line,
    /// Frames since anything was last heard of them.
    still: u32,
}

impl Effects {
    /// All of them off, at `rate` Hz.
    pub fn new(rate: u32) -> Effects {
        let hz = rate.max(1000) as f64;
        Effects {
            rate: hz, on: [false; EFFECTS], amount: [GainRamp::new(0.0); EFFECTS], echo: Line::new((1.1 * hz) as usize), back: 0.0, warm: [0.0; 2], hall: Hall::new(hz),
            near: Line::new((0.012 * hz) as usize), still: u32::MAX,
        }
    }

    /// Whether one is on.
    pub fn is_on(&self, which: usize) -> bool { self.on.get(which).copied().unwrap_or(false) }

    /// Turns one on or off. What rings on rings out.
    pub fn set(&mut self, which: usize, on: bool) {
        let Some(is) = self.on.get_mut(which) else { return };
        *is = on;
        self.amount[which].set_target(if on { 1.0 } else { 0.0 }, (0.008 * self.rate) as u32);
        if on { self.still = 0; }
    }

    /// Whether there is anything to do: one is on, or still rings.
    pub fn alive(&self) -> bool { self.on.iter().any(|on| *on) || self.still < (0.6 * self.rate) as u32 || self.amount.iter().any(|a| !a.is_settled()) }

    /// Runs them over `left` and `right`. `beat`: how long a beat is, in seconds. `at`: where in the song the first frame is,
    /// in beats, and `step` how many beats a frame is.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32], beat: f64, at: f64, step: f64) {
        let beat = if beat.is_finite() && beat > 0.0 { beat.clamp(0.15, 2.0) } else { 0.5 };
        let want = (0.5 * beat * self.rate).min(self.echo.held.len() as f64 - 4.0);
        if self.back <= 0.0 { self.back = want; }
        let glide = 1.0 - (-1.0 / (0.04 * self.rate)).exp();
        let (tone, damp) = (1.0 - (-std::f64::consts::TAU * 4_200.0 / self.rate).exp(), (1.0 - (-std::f64::consts::TAU * 5_000.0 / self.rate).exp()) as f32);
        for (k, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
            let now = at + step * k as f64;
            let many = [self.amount[0].next(), self.amount[1].next(), self.amount[2].next(), self.amount[3].next()];
            let (mut a, mut b) = (*l, *r);
            if many[3] > 0.0 {
                // Open for the first five eighths of every half beat, with soft edges.
                let p = (now * 2.0).rem_euclid(1.0) as f32;
                let edge = 0.06f32;
                let open = ((p / edge).min(1.0)).min(((0.62 - p) / edge).clamp(0.0, 1.0));
                let g = 1.0 - many[3] * (1.0 - open);
                (a, b) = (a * g, b * g);
            }
            if many[2] > 0.0 {
                let sweep = 0.5 - 0.5 * (std::f64::consts::TAU * now / 8.0).cos();
                let v = self.near.read((0.0005 + 0.0042 * sweep) * self.rate);
                self.near.write([a + 0.58 * v[0], b + 0.58 * v[1]]);
                let wet = 0.72 * many[2];
                (a, b) = ((a + wet * v[0]) * (1.0 - 0.22 * many[2]), (b + wet * v[1]) * (1.0 - 0.22 * many[2]));
            }
            self.back += glide * (want - self.back);
            let v = self.echo.read(self.back);
            for side in 0..2 { self.warm[side] += tone as f32 * (v[side] - self.warm[side]); }
            // Each time round it changes sides.
            self.echo.write([a * many[0] + 0.62 * self.warm[1], b * many[0] + 0.62 * self.warm[0]]);
            let h = self.hall.run(0.5 * a * many[1], 0.5 * b * many[1], damp);
            let (wl, wr) = (0.6 * self.warm[0] + 0.42 * h[0], 0.6 * self.warm[1] + 0.42 * h[1]);
            self.still = if wl.abs().max(wr.abs()) > 2.0e-4 || self.on.iter().any(|on| *on) { 0 } else { self.still.saturating_add(1) };
            (*l, *r) = (sample_or_zero(a + wl), sample_or_zero(b + wr));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    fn run(e: &mut Effects, sound: &[f32], beat: f64) -> Vec<f32> {
        let (mut l, mut r) = (sound.to_vec(), sound.to_vec());
        let step = 1.0 / (beat * f64::from(RATE));
        for (k, (l, r)) in l.chunks_mut(256).zip(r.chunks_mut(256)).enumerate() { e.process(l, r, beat, (k * 256) as f64 * step, step); }
        l
    }

    #[test]
    fn nothing_is_heard_of_them_before_they_are_used() {
        let mut e = Effects::new(RATE);
        assert!(!e.alive());
        let sound: Vec<f32> = (0..4_800).map(|n| (n as f32 * 0.05).sin() * 0.4).collect();
        assert_eq!(run(&mut e, &sound, 0.5), sound);
    }

    #[test]
    fn an_echo_comes_half_a_beat_later_and_rings_out() {
        let mut e = Effects::new(RATE);
        e.set(Effect::Echo as usize, true);
        run(&mut e, &[0.0; 4_800], 0.5);
        let mut click = vec![0.0f32; 48_000];
        click[1_000..1_020].fill(0.8);
        let out = run(&mut e, &click, 0.5);
        let loudest = |from: usize| (from..from + 4_000).max_by(|a, b| out[*a].abs().total_cmp(&out[*b].abs())).unwrap();
        let (first, second) = (loudest(11_000), loudest(23_000));
        assert!((first as i32 - 13_015).abs() < 40 && (second as i32 - 25_030).abs() < 70, "{first} {second}");
        assert!(out[second].abs() < 0.9 * out[first].abs(), "each is softer: {} {}", out[first], out[second]);
        // Turned off it says what it still has to say, and then it is over.
        e.set(Effect::Echo as usize, false);
        let after = run(&mut e, &[0.0; 24_000], 0.5);
        assert!(after.iter().any(|v| v.abs() > 0.01) && e.alive());
        for _ in 0..20 { run(&mut e, &[0.0; 24_000], 0.5); }
        assert!(!e.alive());
    }

    #[test]
    fn a_hall_fades_and_a_gate_goes_with_the_beat() {
        let mut e = Effects::new(RATE);
        e.set(Effect::Hall as usize, true);
        let mut sound: Vec<f32> = (0..96_000).map(|n| (n as f32 * 0.07).sin() * 0.5).collect();
        sound[24_000..].fill(0.0);
        let out = run(&mut e, &sound, 0.5);
        let level = |from: usize| (out[from..from + 4_800].iter().map(|v| v * v).sum::<f32>() / 4_800.0).sqrt();
        assert!(level(26_000) > 0.01 && level(70_000) < 0.25 * level(26_000), "{} {}", level(26_000), level(70_000));
        assert!(out.iter().all(|v| v.abs() < 1.5));
        let mut e = Effects::new(RATE);
        e.set(Effect::Gate as usize, true);
        let out = run(&mut e, &[0.5; 48_000], 0.5);
        // At 120 beats a minute an eighth is 12,000 frames: open at first, shut at its end.
        for k in 1..3 { assert!((out[12_000 * k + 3_000] - 0.5).abs() < 1e-3 && out[12_000 * k + 10_000].abs() < 1e-3, "{k}"); }
    }

    #[test]
    fn whatever_goes_in_what_comes_out_can_be_heard() {
        let mut e = Effects::new(RATE);
        for k in 0..EFFECTS { e.set(k, true); }
        e.set(99, true);
        let mut wild: Vec<f32> = (0..48_000).map(|n| if n % 977 == 0 { f32::NAN } else { ((n * 7_919) % 200) as f32 / 100.0 - 1.0 }).collect();
        wild[500] = f32::INFINITY;
        let out = run(&mut e, &wild, f64::NAN);
        assert!(out.iter().all(|v| v.is_finite() && v.abs() < 12.0), "{:?}", out.iter().copied().fold(0.0f32, |m, v| m.max(v.abs())));
    }
}
