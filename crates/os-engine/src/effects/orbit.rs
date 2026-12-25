// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! ML Orbit's sound: a song that circles the listener's head ("8D audio").
//!
//! What sits in the middle above the bass travels around the head: each ear hears it sooner or later, the far ear
//! softer and darker, and both ears lose some treble while it is behind. The bass stays in the centre and the stereo
//! sides stay where they are, so a finished song keeps its weight and its width. The near ear hears it at full level
//! and everything else is lower, so the turn adds no peaks.
//!
//! The head is the rigid sphere of C. P. Brown and R. O. Duda, "A Structural Model for Binaural Sound Synthesis",
//! IEEE Trans. Speech Audio Process. 6 (1998).

use std::f64::consts::TAU;

/// The head's radius over the speed of sound, in seconds.
const HEAD: f64 = 0.0875 / 343.;
/// How long everything waits, in seconds, so that the near ear can hear sooner than the middle of the head.
const WAIT: f64 = 0.0004;
/// What lies under this frequency does not travel.
const BASS: f64 = 120.;
/// How far the level leans to the near ear.
const LEAN: f64 = 0.9;
/// The share of the treble the far ear loses, and the share both lose behind the head, over 3 kHz.
const SHADE: f64 = 0.85;
const BEHIND: f64 = 0.6;
/// Seconds over which the place follows a jump of the song or a turned knob.
const GLIDE: f64 = 0.02;

/// Two Butterworth filters in a row. The low and the high one add up to the whole again (Linkwitz-Riley).
#[derive(Clone, Copy)]
struct Pass {
    b: [f64; 3],
    a: [f64; 2],
    z: [[f64; 2]; 2],
}

impl Pass {
    fn new(rate: f64, high: bool) -> Self {
        let (sin, cos) = (TAU * BASS / rate).sin_cos();
        let q = sin / 2f64.sqrt();
        let edge = if high { 1. + cos } else { 1. - cos } / 2. / (1. + q);
        let middle = if high { -2. * edge } else { 2. * edge };
        Self { b: [edge, middle, edge], a: [-2. * cos / (1. + q), (1. - q) / (1. + q)], z: [[0.; 2]; 2] }
    }

    fn next(&mut self, mut x: f64) -> f64 {
        for z in &mut self.z {
            let y = self.b[0] * x + z[0];
            z[0] = self.b[1] * x - self.a[0] * y + z[1];
            z[1] = self.b[2] * x - self.a[1] * y;
            x = y;
        }
        x
    }
}

pub struct Orbit {
    rate: f64,
    /// Low and high part of the middle, then of the sides.
    split: [Pass; 4],
    /// The last frames: what travels, the bass, the sides.
    line: Box<[[f64; 3]]>,
    cursor: usize,
    wait: usize,
    /// Left to right (-1..=1), behind to front (-1..=1) and the width, as they sound now.
    place: Option<[f64; 3]>,
    /// The two treble filters of each ear.
    dull: [[f64; 2]; 2],
}

impl Orbit {
    pub fn new(rate: u32) -> Self {
        let rate = f64::from(rate.clamp(8000, 384_000));
        let wait = (WAIT * rate).round() as usize;
        let split = [false, true, false, true].map(|high| Pass::new(rate, high));
        Self { rate, split, line: vec![[0.; 3]; 2 * wait + 4].into(), cursor: 0, wait, place: None, dull: [[0.; 2]; 2] }
    }

    /// Forgets the sound it holds.
    pub fn reset(&mut self) {
        *self = Self::new(self.rate as u32);
    }

    /// What travelled `delay` frames ago, between the stored frames on a cubic.
    fn tap(&self, delay: f64) -> f64 {
        let whole = delay as usize;
        let n = self.line.len();
        let [a, b, c, d] = [whole - 1, whole, whole + 1, whole + 2].map(|back| self.line[(self.cursor + n - back) % n][0]);
        let t = delay - whole as f64;
        b + 0.5 * t * (c - a + t * (2. * a - 5. * b + 4. * c - d + t * (3. * (b - c) + d - a)))
    }

    /// `turn` is the place at the first frame in turns, 0 in front and a quarter at the right ear, and `step` what each
    /// frame adds to it. `width` 0..=1 is how far the sound leaves the middle.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32], width: f64, mut turn: f64, step: f64) {
        let glide = 1. - (-1. / (GLIDE * self.rate)).exp();
        let dull = [1. / (std::f64::consts::PI * HEAD), 3000.].map(|hz: f64| 1. - (-TAU * hz / self.rate).exp());
        let still = self.wait;
        for (l, r) in left.iter_mut().zip(right) {
            let (sin, cos) = (TAU * turn).sin_cos();
            turn += step;
            let goal = [sin, cos, width.clamp(0., 1.)];
            let place = self.place.get_or_insert(goal);
            for (now, goal) in place.iter_mut().zip(goal) {
                *now += glide * (goal - *now);
            }
            let [across, ahead, width] = *place;

            let input = |v: f32| if v.is_finite() { f64::from(v) } else { 0. };
            let (a, b) = (input(*l), input(*r));
            let (middle, sides) = ((a + b) / 2., (a - b) / 2.);
            let bass = self.split[0].next(middle);
            let travels = self.split[1].next(middle);
            let sides = self.split[2].next(sides) + self.split[3].next(sides);
            self.cursor = (self.cursor + 1) % self.line.len();
            self.line[self.cursor] = [travels, bass, sides];

            let lean = LEAN * width;
            let trim = 1. / (1. + lean).sqrt();
            let behind = 1. - BEHIND * width * ((1. - ahead) / 2.).powi(2);
            // Woodworth's path around the sphere, shared between the two ears.
            let sooner = width * HEAD * self.rate * (across.clamp(-1., 1.).asin() + across) / 2.;
            let n = self.line.len();
            let [_, bass, sides] = self.line[(self.cursor + n - still) % n];
            let sides = sides * (1. - 0.4 * width);
            for (ear, out) in [l, r].into_iter().enumerate() {
                let near = if ear == 0 { -across } else { across };
                let delay = still as f64 - if ear == 0 { -sooner } else { sooner };
                let mut x = self.tap(delay.max(1.));
                let shade = 1. - SHADE * width * ((1. - near) / 2.).powi(2);
                for ((state, pole), keep) in self.dull[ear].iter_mut().zip(dull).zip([shade, behind]) {
                    *state += pole * (x - *state);
                    x = *state + keep * (x - *state);
                }
                let sides = if ear == 0 { sides } else { -sides };
                *out = (trim * (bass + sides + (1. + lean * near).max(0.).sqrt() * x)) as f32;
            }
        }
        // Silence must not leave numbers too small for the processor to handle quickly.
        for state in self.split.iter_mut().flat_map(|pass| pass.z.iter_mut().flatten()).chain(self.dull.iter_mut().flatten()) {
            if state.abs() < 1e-24 {
                *state = 0.;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48000;

    /// The level of a tone at `hz` in each ear, in dB, with the sound held at `turn`.
    fn ears(hz: f64, turn: f64, width: f64) -> [f64; 2] {
        let mut orbit = Orbit::new(RATE);
        let tone: Vec<f32> = (0..RATE as usize).map(|i| (0.5 * (TAU * hz * i as f64 / f64::from(RATE)).sin()) as f32).collect();
        let mut out = [tone.clone(), tone];
        let [l, r] = &mut out;
        orbit.process(l, r, width, turn, 0.);
        out.map(|ear| 20. * (ear[RATE as usize / 2..].iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / f64::from(RATE / 2) / 0.125).sqrt().log10())
    }

    #[test]
    fn the_sound_turns_clockwise_from_the_front() {
        for hz in [300., 1000., 6000.] {
            let [front, right, back, left] = [0., 0.25, 0.5, 0.75].map(|turn| ears(hz, turn, 0.8));
            assert!((front[0] - front[1]).abs() < 0.01 && (back[0] - back[1]).abs() < 0.01, "{hz}: {front:?} {back:?}");
            assert!(right[1] - right[0] > 6. && (right[0] - left[1]).abs() < 0.05 && (right[1] - left[0]).abs() < 0.05, "{hz}: {right:?} {left:?}");
        }
        // The treble gives the back away, and the far ear.
        assert!(ears(8000., 0., 0.8)[0] - ears(8000., 0.5, 0.8)[0] > 3.);
        let [low, high] = [300., 8000.].map(|hz| { let [far, near] = ears(hz, 0.25, 0.8); near - far });
        assert!(high > low + 5., "{low} {high}");
    }

    #[test]
    fn the_bass_stays_in_the_middle_and_nothing_gets_louder() {
        for turn in [0., 0.1, 0.25, 0.5, 0.75] {
            let [l, r] = ears(40., turn, 1.);
            assert!((l - r).abs() < 0.3, "{turn}: {l} {r}");
            for hz in [40., 100., 150., 400., 1000., 3000., 12000.] {
                for width in [0., 0.5, 1.] {
                    let [l, r] = ears(hz, turn, width);
                    assert!(l < 0.1 && r < 0.1, "{hz} Hz at {turn}, width {width}: {l} {r}");
                }
            }
        }
        // Without width the sound only waits.
        for hz in [40., 120., 1000., 12000.] {
            assert!(ears(hz, 0.25, 0.).iter().all(|db| db.abs() < 0.02), "{hz}");
        }
    }

    #[test]
    fn a_hard_panned_sound_stays_on_its_side() {
        for hz in [80., 120., 1000.] {
            let mut orbit = Orbit::new(RATE);
            let mut l: Vec<f32> = (0..RATE as usize).map(|i| (0.5 * (TAU * hz * i as f64 / f64::from(RATE)).sin()) as f32).collect();
            let mut r = vec![0.; l.len()];
            orbit.process(&mut l, &mut r, 0.8, 0., 0.);
            let energy = |v: &[f32]| v[24000..].iter().map(|v| f64::from(*v).powi(2)).sum::<f64>();
            assert!(energy(&l) > 20. * energy(&r), "{hz}: {} {}", energy(&l), energy(&r));
        }
    }

    #[test]
    fn a_turn_has_no_clicks_and_does_not_depend_on_the_blocks() {
        let noise = |i: usize| ((i.wrapping_mul(2654435761) >> 7) % 2000) as f32 / 2000. - 0.5;
        let input: Vec<f32> = (0..96000).map(|i| (0.5 * (TAU * 500. * i as f64 / 48000.).sin()) as f32 + 0.1 * noise(i)).collect();
        let run = |size: usize| {
            let mut orbit = Orbit::new(RATE);
            let (mut l, mut r) = (input.clone(), input.clone());
            for (at, (l, r)) in l.chunks_mut(size).zip(r.chunks_mut(size)).enumerate() {
                orbit.process(l, r, 1., (at * size) as f64 / 96000., 1. / 96000.);
            }
            (l, r)
        };
        let whole = run(96000);
        for size in [1, 64, 333] {
            let parts = run(size);
            assert!(whole.0.iter().zip(&parts.0).chain(whole.1.iter().zip(&parts.1)).all(|(a, b)| (a - b).abs() < 1e-5), "{size}");
        }
        // A 500 Hz tone at 0.5 moves at most 0.033 between two frames; the noise adds at most 0.1.
        assert!(whole.0.windows(2).chain(whole.1.windows(2)).all(|w| (w[1] - w[0]).abs() < 0.15));
    }

    #[test]
    fn a_broken_input_does_not_stay_in_the_sound() {
        let mut orbit = Orbit::new(RATE);
        let (mut l, mut r) = (vec![f32::NAN; 64], vec![f32::INFINITY; 64]);
        orbit.process(&mut l, &mut r, 1., 0., 0.001);
        assert!(l.iter().chain(&r).all(|v| v.is_finite()));
        for rate in [8000, 44100, 96000, 192_000] {
            let mut orbit = Orbit::new(rate);
            let (mut l, mut r) = (vec![0.5; 4096], vec![-0.5; 4096]);
            orbit.process(&mut l, &mut r, 1., 0., 1. / 4096.);
            assert!(l.iter().chain(&r).all(|v| v.is_finite() && v.abs() < 1.5), "{rate}");
        }
    }
}
