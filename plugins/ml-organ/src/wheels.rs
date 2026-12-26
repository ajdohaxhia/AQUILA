// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The generator: 91 steel wheels, geared to one motor, turn in front of coils, each with as many high points on its
//! rim as its tone needs. They never stop, all keys share them, and as gears set their speeds the scale is up to two
//! cents off the even one (after J. Pekonen, T. Pihlajamäki and V. Välimäki, DAFx-11).

use aquila_synths::STRETCH;
use aquila_synths::osc::{Noise, sine as turn};

pub const WHEELS: usize = 91;
pub const BARS: usize = 9;
/// The next frames of every wheel, as the contacts find them.
pub type Tones = [[f32; STRETCH]; WHEELS];

/// The gears from C to B, on a shaft that turns 20 times a second.
const GEARS: [(f64, f64); 12] = [
    (85.0, 104.0), (71.0, 82.0), (67.0, 73.0), (105.0, 108.0), (103.0, 100.0), (84.0, 77.0),
    (74.0, 64.0), (98.0, 80.0), (96.0, 74.0), (88.0, 64.0), (67.0, 46.0), (108.0, 70.0),
];
/// How far from the key's own tone each drawbar's lies, in semitones.
const STEPS: [i32; BARS] = [-12, 7, 0, 12, 19, 24, 28, 31, 36];
/// The key whose own tone is the first wheel's.
const FIRST: i32 = 24;
/// Two wheels that share a box lie so far apart.
const BOX: usize = 48;
/// From one high point of a wheel to the next.
const WHOLE: f64 = 4_294_967_296.0;

/// The gears of wheel `k`. The last seven have 192 points, one and a half times as many as the octave below, and so
/// the gears of the fifth below.
fn gear(k: usize) -> usize { if k < 84 { k % 12 } else { (k - 79) % 12 } }

/// How many high points of wheel `k` pass its coil in a second.
pub fn hertz(k: usize) -> f64 {
    let ((a, b), points) = (GEARS[gear(k)], if k < 84 { 2 << (k / 12) } else { 192 });
    20.0 * a / b * f64::from(points)
}

/// The wheel that `bar` takes under `key`: what would lie beyond the first or the last comes from the octave inside.
pub fn wheel(key: u8, bar: usize) -> usize {
    let mut at = i32::from(key) - FIRST + STEPS[bar.min(BARS - 1)];
    while at < 0 { at += 12; }
    while at >= WHEELS as i32 { at -= 12; }
    at as usize
}

/// The wheels, a bit each, that `keys` take from the bars that are out.
pub fn needed(mut keys: u128, out: &[bool; BARS]) -> u128 {
    let mut wheels = 0;
    while keys != 0 {
        let key = keys.trailing_zeros() as u8;
        keys &= keys - 1;
        for bar in (0..BARS).filter(|bar| out[*bar]) { wheels |= 1 << wheel(key, bar); }
    }
    wheels
}

/// The sine of a place between two high points: a polynomial, in steps a processor takes several of at once.
fn sine(at: u32) -> f32 {
    let x = at as i32 as f32 * (1.0 / WHOLE as f32);
    let near = x.abs().min(0.5 - x.abs());
    let y = near * near;
    (near * (6.283_185_3 + y * (-41.341_702 + y * (81.605_25 + y * (-76.705_86 + y * (42.058_69 - y * 15.094_64)))))).copysign(x)
}

pub struct Wheels {
    at: [u32; WHEELS],
    /// Turns from point to point in a frame, at the motor's own speed.
    step: [f64; WHEELS],
    loud: [f32; WHEELS],
    /// What the years do: how far off its loudness each wheel is, and how much it wobbles on its shaft.
    off: [f32; WHEELS],
    wobble: [f32; WHEELS],
    /// Where the twelve shafts are, in turns, and how far they go in a frame.
    shafts: [f64; 12],
    pace: [f64; 12],
    /// Each wheel alone, before its neighbours leak in.
    bare: Box<Tones>,
}

impl Wheels {
    pub fn new(rate: f32) -> Wheels {
        let mut noise = Noise::new(0x6f72_6761);
        let mut wheels = Wheels {
            at: [0; WHEELS], step: std::array::from_fn(|k| hertz(k) / f64::from(rate)),
            // Coils and filters take a little off the highest.
            loud: std::array::from_fn(|k| 1.0 / (1.0 + (hertz(k) as f32 / 4500.0).powi(2)).sqrt()),
            off: std::array::from_fn(|_| 0.28 * noise.next()), wobble: std::array::from_fn(|_| 0.09 * noise.next()),
            shafts: [0.0; 12], pace: GEARS.map(|(a, b)| 20.0 * a / b / f64::from(rate)), bare: Box::new([[0.0; STRETCH]; WHEELS]),
        };
        wheels.reset();
        wheels
    }

    /// To where they are at the start of a song: each somewhere, always in the same places.
    pub fn reset(&mut self) {
        let mut noise = Noise::new(0x7768_6565);
        for at in &mut self.at { *at = ((0.5 + 0.5 * f64::from(noise.next())) * WHOLE) as u32; }
        self.shafts = std::array::from_fn(|_| 0.5 + 0.5 * f64::from(noise.next()));
    }

    /// Turns all by `frames`, with the motor at `speed` times its own; `out` gets the tones of those in `used`. `age`:
    /// how much an old one's neighbours are heard through it, 0 to 1.
    pub fn run(&mut self, used: u128, frames: usize, speed: f64, age: f32, out: &mut Tones) {
        let frames = frames.min(STRETCH);
        let steps = self.step.map(|step| step * speed);
        let heard = if age > 0.0 { used | used << 1 | used >> 1 | used << BOX | used >> BOX } else { used };
        for k in (0..WHEELS).filter(|k| heard >> k & 1 == 1) {
            let (at, step, tone) = (self.at[k], (steps[k] * WHOLE) as u32, &mut self.bare[k][..frames]);
            // Tones too high for the rate are left out.
            let loud = self.loud[k] * ((0.47 - steps[k]) * 25.0).clamp(0.0, 1.0) as f32;
            for (n, v) in tone.iter_mut().enumerate() { *v = loud * sine(at.wrapping_add(step.wrapping_mul(n as u32))); }
            // The lowest are cut too roughly to be pure.
            if k < 12 {
                let (at, step) = (at.wrapping_mul(3), step.wrapping_mul(3));
                for (n, v) in tone.iter_mut().enumerate() { *v += 0.2 * loud * sine(at.wrapping_add(step.wrapping_mul(n as u32))); }
            }
        }
        let turned = std::array::from_fn(|k| (self.shafts[k] + self.pace[k] * speed * frames as f64).fract());
        let shafts = std::mem::replace(&mut self.shafts, turned);
        for k in (0..WHEELS).filter(|k| used >> k & 1 == 1) {
            let (own, to) = (&self.bare[k][..frames], &mut out[k][..frames]);
            if age <= 0.0 { to.copy_from_slice(own); continue; }
            let shares = if k >= BOX { k - BOX } else if k + BOX < WHEELS { k + BOX } else { k };
            let (below, above, shares) = (&self.bare[k.saturating_sub(1)][..frames], &self.bare[(k + 1).min(WHEELS - 1)][..frames], &self.bare[shares][..frames]);
            // Each sits on its shaft in its own way, so that no two wobble together.
            let own_loud = |shafts: &[f64; 12]| 1.0 + age * (self.off[k] + self.wobble[k] * turn(shafts[gear(k)] as f32 + 0.37 * k as f32));
            let (from, leak) = (own_loud(&shafts), 0.05 * age);
            let step = (own_loud(&self.shafts) - from) / frames.max(1) as f32;
            for (n, ((y, x), ((a, b), c))) in to.iter_mut().zip(own).zip(below.iter().zip(above).zip(shares)).enumerate() {
                *y = (from + step * n as f32) * x + leak * (a + b + 0.5 * c);
            }
        }
        for (at, step) in self.at.iter_mut().zip(steps) { *at = at.wrapping_add(((step * WHOLE) as u32).wrapping_mul(frames as u32)); }
    }
}
