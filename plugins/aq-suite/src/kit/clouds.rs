// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sounds of many players at once. Nobody is ever quite where the others are, so a partial of theirs is not a line but a
//! hill, and no two samples of it repeat. Here the hills are drawn first, with chance for their phases, and made into one
//! long table that turns round without a seam (the idea is Paul Nasca's, "PADsynth algorithm"; this is written anew).
//! Two places of one table have nothing to do with each other: they are the two sides.

use std::f32::consts::TAU;
use std::sync::{Arc, Mutex, Weak};

use aq_dsp::math::Rng;
use realfft::{num_complex::Complex, RealFftPlanner};

/// The rate the tables are made for.
pub const HELD: f32 = 48_000.0;
/// Nothing lies higher, so that a table may be read a few keys up.
const TOP: f32 = 16_500.0;
/// How loud every table is to the ear. The peaks of so many players reach four to five times as high.
const LOUD: f32 = 0.11;

/// How a cloud is made.
#[derive(Clone, Copy)]
pub struct Recipe {
    pub name: &'static str,
    /// Partial `n`, from 1 on, of a note at `f0` hertz: where it lies, in times of the note, and how strong it is.
    pub partial: fn(n: usize, f0: f32) -> (f32, f32),
    /// How far apart the players are, cents.
    pub apart: f32,
    /// Breath or bow: how strong the noise is at `hz`, beside a partial of 1.
    pub air: fn(hz: f32, f0: f32) -> f32,
}

pub fn no_air(_: f32, _: f32) -> f32 { 0.0 }

/// A resonance at `at` hertz, 1 at its top.
pub fn hump(hz: f32, at: f32, wide: f32) -> f32 { 1.0 / (1.0 + ((hz - at) / wide).powi(2)) }

/// What is left above `corner`: 6 dB an octave for each of `poles`.
pub fn below(hz: f32, corner: f32, poles: f32) -> f32 { (1.0 + (hz / corner).powi(2)).powf(-0.5 * poles) }

/// A line through points of hertz and decibels, straight between two octaves, as a level.
fn through(hz: f32, points: &[(f32, f32)]) -> f32 {
    let k = points.partition_point(|p| p.0 < hz).clamp(1, points.len() - 1);
    let ((a, low), (b, high)) = (points[k - 1], points[k]);
    let at = ((hz / a).ln() / (b / a).ln()).clamp(0.0, 1.0);
    10f32.powf((low + (high - low) * at) / 20.0)
}

/// What a choir sings.
pub const VOWELS: [&str; 6] = ["Mm", "Oo", "Oh", "Ah", "Eh", "Ee"];

/// How strong a choir is at `hz` when it sings that vowel. "Oh" was measured on a real one (the Celestial Choirs of
/// Signature Sounds, CC0), and with it where all of them shine again, near 3 and near 5.6 kHz; the others follow the
/// resonances of the vowels (G. Peterson and H. Barney, JASA 24, 1952), between those of women and of men.
pub fn sung(vowel: usize, hz: f32) -> f32 {
    through(hz, match vowel {
        0 => &[(90.0, 0.0), (240.0, -1.0), (400.0, -11.0), (800.0, -24.0), (1_250.0, -31.0), (2_400.0, -41.0), (2_950.0, -38.0), (4_000.0, -56.0), (5_700.0, -50.0), (9_000.0, -62.0), (16_000.0, -78.0)],
        1 => &[(90.0, 0.0), (250.0, 0.0), (340.0, -3.0), (480.0, -10.0), (680.0, -15.0), (850.0, -18.0), (1_020.0, -29.0), (1_250.0, -40.0), (2_000.0, -50.0), (2_600.0, -42.0), (2_950.0, -35.0), (3_400.0, -41.0), (4_060.0, -60.0), (4_900.0, -50.0), (5_600.0, -38.0), (6_400.0, -44.0), (9_000.0, -50.0), (16_000.0, -66.0)],
        2 => &[(90.0, 0.0), (250.0, 0.0), (340.0, -5.0), (500.0, -5.0), (700.0, -7.0), (850.0, -12.0), (1_020.0, -22.0), (1_230.0, -33.0), (1_480.0, -39.0), (1_950.0, -45.0), (2_340.0, -48.0), (2_560.0, -37.0), (2_950.0, -30.0), (3_380.0, -35.0), (3_700.0, -48.0), (4_060.0, -57.0), (4_870.0, -47.0), (5_340.0, -35.0), (5_860.0, -33.0), (6_420.0, -39.0), (7_700.0, -47.0), (9_260.0, -47.0), (11_130.0, -54.0), (16_000.0, -66.0)],
        3 => &[(90.0, -4.0), (250.0, -3.0), (450.0, -2.0), (700.0, 0.0), (860.0, -2.0), (1_000.0, -5.0), (1_160.0, -4.0), (1_380.0, -11.0), (1_750.0, -24.0), (2_200.0, -29.0), (2_600.0, -22.0), (2_900.0, -19.0), (3_250.0, -22.0), (3_700.0, -33.0), (4_200.0, -42.0), (5_000.0, -41.0), (5_600.0, -33.0), (6_400.0, -38.0), (8_000.0, -46.0), (11_000.0, -54.0), (16_000.0, -66.0)],
        4 => &[(90.0, -1.0), (300.0, -1.0), (520.0, 0.0), (680.0, -5.0), (900.0, -15.0), (1_300.0, -19.0), (1_620.0, -12.0), (1_820.0, -11.0), (2_100.0, -15.0), (2_500.0, -15.0), (2_900.0, -16.0), (3_300.0, -23.0), (4_000.0, -36.0), (5_100.0, -37.0), (5_800.0, -33.0), (7_000.0, -41.0), (9_000.0, -47.0), (16_000.0, -66.0)],
        _ => &[(90.0, 0.0), (270.0, 0.0), (360.0, -4.0), (520.0, -14.0), (800.0, -26.0), (1_300.0, -31.0), (1_900.0, -22.0), (2_260.0, -14.0), (2_600.0, -16.0), (3_000.0, -13.0), (3_450.0, -19.0), (4_000.0, -32.0), (5_100.0, -36.0), (5_800.0, -31.0), (7_000.0, -39.0), (9_000.0, -45.0), (16_000.0, -64.0)],
    })
}

/// How much the ear makes of a tone at `hz`, as power: less far below, more from 2 kHz on (ITU-R BS.1770).
pub fn ear(hz: f32) -> f32 {
    let (low, high) = (hz * hz / (hz * hz + 1_500.0), hz * hz / (hz * hz + 2.25e6));
    low * low * (1.0 + 1.5 * high)
}

/// A table, three samples longer than it is so that it can be read across its end.
pub struct Table { data: Box<[i16]>, mask: usize, hertz: f32 }

impl Table {
    /// A note at `f0` hertz, `1 << bits` samples long.
    pub fn new(recipe: &Recipe, f0: f32, bits: u32, seed: u64, planner: &mut RealFftPlanner<f32>) -> Table {
        let long = 1usize << bits;
        let bin = HELD / long as f32;
        let top = (TOP / bin) as usize;
        // The hills, as power: what overlaps belongs to different players.
        let mut power = vec![0.0f32; long / 2 + 1];
        let spread = (recipe.apart / 1_200.0).exp2() - 1.0;
        for n in 1..=(3.0 * TOP / f0) as usize {
            let (times, level) = (recipe.partial)(n, f0);
            let hz = times * f0;
            if level <= 1e-5 || !(16.0..TOP).contains(&hz) { continue; }
            // At least as wide as a slow beat between two players.
            let (at, wide) = (hz / bin, (hz * spread).max(0.45) / bin);
            let (from, to) = (((at - 4.0 * wide) as usize).max(1), ((at + 4.0 * wide) as usize + 1).min(top));
            let hill = |k: usize| { let x = (k as f32 - at) / wide; (-0.5 * x * x).exp() };
            let whole: f32 = (from..=to).map(hill).sum();
            if whole > 0.0 { for (k, p) in power.iter_mut().enumerate().take(to + 1).skip(from) { *p += level * level * hill(k) / whole; } }
        }
        // A band a third of an octave wide of the noise is as strong as it says.
        for (k, p) in power.iter_mut().enumerate().take(top).skip(1) {
            let hz = k as f32 * bin;
            let air = (recipe.air)(hz, f0);
            if air > 0.0 { *p += air * air / (0.23 * hz / bin).max(1.0); }
        }
        let (loud, all) = power.iter().enumerate().fold((0.0f32, 0.0f32), |(a, b), (k, p)| (a + p * ear(k as f32 * bin), b + p));
        // As loud as the others, but never so deep that the peaks have no room.
        let scale = (LOUD / (2.0 * loud).sqrt().max(1e-9)).min(0.19 / (2.0 * all).sqrt().max(1e-9));
        let mut rng = Rng::new(seed | 1);
        let mut lines: Vec<Complex<f32>> = power.iter().map(|p| {
            let (s, c) = (0.5 * TAU * (1.0 + rng.next_bipolar())).sin_cos();
            let a = p.sqrt() * scale;
            Complex::new(a * c, a * s)
        }).collect();
        lines[0] = Complex::new(0.0, 0.0);
        lines[long / 2] = Complex::new(0.0, 0.0);
        let back = planner.plan_fft_inverse(long);
        let mut wave = back.make_output_vec();
        // It only fails for lengths that do not fit, and these do.
        let _ = back.process(&mut lines, &mut wave);
        let data = (0..long + 3).map(|k| (wave[(k + long - 1) % long] * 32_767.0).round().clamp(-32_767.0, 32_767.0) as i16).collect();
        Table { data, mask: long - 1, hertz: f0 }
    }

    /// How far a note at `hz` goes in this table with each sample of a host at `rate`.
    pub fn step(&self, hz: f32, rate: f32) -> u64 { (f64::from(hz / self.hertz) * f64::from(HELD / rate) * 4_294_967_296.0) as u64 }
}

/// Where somebody reads a table: samples, and how far to the next in the lower half.
#[derive(Clone, Copy, Debug, Default)]
pub struct Head(u64);

impl Head {
    /// Begins somewhere: `chance` from -1 to 1.
    pub fn start(&mut self, chance: f32) { self.0 = ((0.5 + 0.5 * chance).clamp(0.0, 1.0) * 131_071.0) as u64 * 0x1_0000_0000 + 0x8000_0000; }

    /// The next sample: a curve through the four around it.
    #[inline(always)]
    pub fn next(&mut self, table: &Table, step: u64) -> f32 {
        self.0 = self.0.wrapping_add(step);
        let (at, f) = ((self.0 >> 32) as usize & table.mask, self.0 as u32 as f32 * (1.0 / 4_294_967_296.0));
        let Some(&[a, b, c, d]) = table.data.get(at..at + 4).and_then(|v| v.first_chunk::<4>()) else { return 0.0 };
        let (a, b, c, d) = (f32::from(a), f32::from(b), f32::from(c), f32::from(d));
        let (p, q) = (0.5 * (c - a), a - 2.5 * b + 2.0 * c - 0.5 * d);
        (((0.5 * (d - a) + 1.5 * (b - c)) * f + q) * f + p).mul_add(f, b) * (1.0 / 32_768.0)
    }
}

/// How much of the one and of the other place goes to the left (and the other way round to the right), for a width from 0,
/// one place, to 1, everywhere. As loud at each.
pub fn sides(width: f32) -> (f32, f32) {
    let (s, c) = (0.125 * TAU * (1.0 - width.clamp(0.0, 1.0))).sin_cos();
    (c, s)
}

/// All clouds of an instrument, from key `first` on every `every` keys.
pub struct Bank { tables: Vec<Table>, first: u8, every: u8, zones: usize }

impl Bank {
    pub fn new(recipes: &[Recipe], first: u8, last: u8, every: u8) -> Bank {
        let zones = usize::from((last - first).div_ceil(every)) + 1;
        let all = recipes.len() * zones;
        let helpers = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 6);
        let mut tables: Vec<Option<Table>> = (0..all).map(|_| None).collect();
        std::thread::scope(|scope| {
            for (helper, part) in tables.chunks_mut(all.div_ceil(helpers)).enumerate() {
                let from = helper * all.div_ceil(helpers);
                scope.spawn(move || {
                    let mut planner = RealFftPlanner::new();
                    for (k, to) in part.iter_mut().enumerate() {
                        let (cloud, zone) = ((from + k) / zones, (from + k) % zones);
                        let key = f32::from(first) + f32::from(every) * zone as f32;
                        let f0 = 440.0 * ((key - 69.0) / 12.0).exp2();
                        // The deeper, the slower everything in it moves, and the longer before it comes again.
                        *to = Some(Table::new(&recipes[cloud], f0, if key < 58.0 { 17 } else { 16 }, (cloud as u64) << 32 | (zone as u64) << 8 | 0x5a, &mut planner));
                    }
                });
            }
        });
        Bank { tables: tables.into_iter().flatten().collect(), first, every, zones }
    }

    /// The table of a cloud that lies nearest to a key.
    #[inline]
    pub fn table(&self, cloud: usize, key: f32) -> &Table {
        let zone = (((key - f32::from(self.first)) / f32::from(self.every)).round().max(0.0) as usize).min(self.zones - 1);
        &self.tables[(cloud * self.zones + zone).min(self.tables.len() - 1)]
    }

    /// The bank that all instances of an instrument read together, for as long as there is one.
    pub fn shared(slot: &'static Mutex<Weak<Bank>>, make: impl FnOnce() -> Bank) -> Arc<Bank> {
        let mut slot = slot.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(bank) = slot.upgrade() { return bank; }
        let bank = Arc::new(make());
        *slot = Arc::downgrade(&bank);
        bank
    }
}

/// Their names, for a setting.
pub const CLOUDS: &[&str] = &["Strings", "Warm", "Hollow", "Ah", "Oo", "Glass", "Bells", "Organ", "Brass", "Flutes", "Fifths", "Metal", "Air", "Ice", "Deep", "Orchestra"];

fn listed(n: usize, all: &[(f32, f32)]) -> (f32, f32) { all.get(n - 1).copied().unwrap_or((1.0, 0.0)) }

const fn cloud(name: &'static str, apart: f32, partial: fn(usize, f32) -> (f32, f32), air: fn(f32, f32) -> f32) -> Recipe { Recipe { name, partial, apart, air } }

/// The body of a violin, a viola and a cello together.
fn body(hz: f32) -> f32 { 0.42 + 0.9 * hump(hz, 285.0, 110.0) + 0.7 * hump(hz, 530.0, 150.0) + 0.6 * hump(hz, 1_050.0, 320.0) + 0.9 * hump(hz, 2_700.0, 900.0) }

/// The sixteen that the suite's pads are made of.
const SKY: [Recipe; 16] = [
    cloud("Strings", 13.0, |n, f| { let (k, hz) = (n as f32, n as f32 * f); (k, body(hz) * below(hz, 4_800.0, 2.0) / k) }, |hz, _| 0.010 * hump(hz, 3_800.0, 2_600.0)),
    cloud("Warm", 16.0, |n, f| { let k = n as f32; (k, below(k * f, 950.0, 2.0) / k) }, no_air),
    cloud("Hollow", 8.0, |n, f| { let k = n as f32; (k, if n % 2 == 1 { 1.0 } else { 0.035 } * below(k * f, 2_600.0, 2.0) / k.powf(1.1)) }, no_air),
    cloud("Ah", 22.0, |n, f| (n as f32, sung(3, n as f32 * f)), |hz, _| 0.006 * below(hz, 5_000.0, 1.0)),
    cloud("Oo", 22.0, |n, f| (n as f32, sung(1, n as f32 * f)), |hz, _| 0.003 * below(hz, 4_000.0, 1.0)),
    cloud("Glass", 3.0, |n, _| listed(n, &[(1.0, 1.0), (2.32, 0.34), (4.25, 0.16), (6.63, 0.08), (9.38, 0.035)]), |hz, f| 0.010 * hump(hz, 3.0 * f, 2.0 * f)),
    cloud("Bells", 4.0, |n, _| listed(n, &[(0.5, 0.5), (1.0, 0.7), (1.183, 0.5), (1.506, 0.32), (2.0, 1.0), (2.514, 0.26), (2.662, 0.26), (3.011, 0.34), (4.166, 0.30), (5.433, 0.20), (6.796, 0.13), (8.215, 0.08)]), no_air),
    cloud("Organ", 5.0, |n, _| listed(n, &[(0.5, 0.55), (1.0, 1.0), (1.5, 0.22), (2.0, 0.8), (3.0, 0.36), (4.0, 0.55), (5.0, 0.12), (6.0, 0.24), (8.0, 0.34), (10.0, 0.08), (12.0, 0.11), (16.0, 0.15)]), |hz, _| 0.006 * hump(hz, 2_400.0, 1_800.0)),
    cloud("Brass", 9.0, |n, f| { let (k, hz) = (n as f32, n as f32 * f); (k, (1.0 + 0.8 * hump(hz, 1_150.0, 500.0)) * below(hz, 1_500.0, 3.0) / k.powf(0.45)) }, no_air),
    cloud("Flutes", 9.0, |n, _| listed(n, &[(1.0, 1.0), (2.0, 0.30), (3.0, 0.11), (4.0, 0.045), (5.0, 0.02)]), |hz, f| 0.050 * hump(hz, 2.2 * f + 900.0, 1_500.0)),
    cloud("Fifths", 11.0, |n, f| { let (k, times) = (n.div_ceil(2) as f32, if n % 2 == 1 { 1.0 } else { 1.498_3 }); (times * k, times.recip() * below(times * k * f, 2_400.0, 2.0) / k) }, no_air),
    cloud("Metal", 6.0, |n, f| { let k = n as f32; let at = k.powf(1.13); (at, (0.22 + 0.78 * (2.4 * k).sin().abs()) * below(at * f, 4_600.0, 1.0) / k.powf(0.7)) }, no_air),
    cloud("Air", 62.0, |n, f| { let k = n as f32; (k, below(k * f, 3_600.0, 1.0) / k.powf(0.9)) }, |hz, f| 0.13 * hump(hz, 2.0 * f + 1_400.0, 2_400.0)),
    cloud("Ice", 10.0, |n, f| { let k = n as f32; (k, ((k - 4.0) / 5.0).clamp(0.015, 1.0) * below(k * f, 8_500.0, 2.0) / k.powf(0.5)) }, |hz, _| 0.02 * hump(hz, 8_000.0, 3_000.0)),
    cloud("Deep", 6.0, |n, _| listed(n, &[(1.0, 1.0), (2.0, 0.42), (3.0, 0.10), (4.0, 0.04)]), no_air),
    cloud("Orchestra", 26.0, |n, f| { let (k, hz) = (n as f32, n as f32 * f); (k, (0.5 * body(hz) + 0.8 * below(hz, 1_500.0, 3.0)) * below(hz, 5_200.0, 2.0) / k.powf(0.85)) }, |hz, _| 0.008 * hump(hz, 3_200.0, 2_400.0)),
];

/// One of them, for what is to sparkle.
pub const GLASS: usize = 5;

/// What each of them looks like.
pub const HUES: [u32; 16] = [0xe0a262, 0xe07a52, 0x5fbfa6, 0xe58ab6, 0xa98be8, 0x7fd6ee, 0xeed88a, 0xd4666a, 0xf09a3e, 0x9ad884, 0x6c90f6, 0xaebccf, 0xc4dcec, 0x74c2ff, 0x4668dc, 0xcfa2ff];

/// They are made once for all instruments that are open.
pub fn sky() -> Arc<Bank> {
    static SLOT: Mutex<Weak<Bank>> = Mutex::new(Weak::new());
    Bank::shared(&SLOT, || Bank::new(&SKY, 24, 108, 6))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAW: Recipe = Recipe { name: "Saw", partial: |n, _| (n as f32, 1.0 / n as f32), apart: 14.0, air: no_air };
    const DARK: Recipe = Recipe { name: "Dark", partial: |n, _| (n as f32, 1.0 / (n * n * n) as f32), apart: 9.0, air: no_air };

    fn read(t: &Table, hz: f32, many: usize, from: f32) -> Vec<f32> {
        let (mut head, step) = (Head::default(), t.step(hz, 48_000.0));
        head.start(from);
        (0..many).map(|_| head.next(t, step)).collect()
    }

    #[test]
    fn it_has_its_pitch_goes_round_without_a_seam_and_is_as_loud_as_any_other() {
        let mut planner = RealFftPlanner::new();
        for (recipe, f0) in [(SAW, 220.0), (DARK, 220.0), (SAW, 55.0), (SAW, 1_046.5)] {
            let t = Table::new(&recipe, f0, 16, 7, &mut planner);
            let v = read(&t, f0, 3 << 16, 0.99);
            let step = v.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
            let usual = (v.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum::<f32>() / v.len() as f32).sqrt();
            assert!(step < 7.0 * usual, "{} at {f0}: a seam, {step} beside {usual}", recipe.name);
            assert!(v.iter().all(|x| x.abs() < 0.99));
            let near = |hz: f32| crate::audit::db((-6..=6).map(|k| crate::audit::level_at(&v[..1 << 16], f64::from(hz + k as f32 * 0.4), 48_000.0)).fold(0.0, f64::max));
            assert!(near(f0) > near(1.5 * f0) + 25.0, "{} at {f0}", recipe.name);
        }
        let loud = |r: &Recipe| { let t = Table::new(r, 440.0, 16, 7, &mut RealFftPlanner::new()); crate::kit::proof::heard(&read(&t, 440.0, 1 << 17, 0.0)) };
        assert!((loud(&SAW) - loud(&DARK)).abs() < 1.2, "{} {}", loud(&SAW), loud(&DARK));
    }

    #[test]
    fn the_sides_are_as_far_apart_as_asked_and_as_loud() {
        let t = Table::new(&SAW, 220.0, 17, 3, &mut RealFftPlanner::new());
        let (a, b) = (read(&t, 220.0, 1 << 17, -0.9), read(&t, 220.0, 1 << 17, 0.2));
        let likeness = |width: f32| {
            let (c, s) = sides(width);
            let (l, r): (Vec<f32>, Vec<f32>) = a.iter().zip(&b).map(|(a, b)| (c * a + s * b, s * a + c * b)).unzip();
            let dot = |x: &[f32], y: &[f32]| x.iter().zip(y).map(|(x, y)| x * y).sum::<f32>();
            (dot(&l, &r) / (dot(&l, &l) * dot(&r, &r)).sqrt(), dot(&l, &l))
        };
        assert!(likeness(0.0).0 > 0.99 && likeness(1.0).0.abs() < 0.12 && (0.4..0.9).contains(&likeness(0.5).0), "{:?} {:?} {:?}", likeness(0.0), likeness(0.5), likeness(1.0));
        assert!((likeness(0.0).1 / likeness(1.0).1 - 1.0).abs() < 0.25);
    }

    #[test]
    fn a_bank_is_made_once_and_goes_with_the_last_who_reads_it() {
        static SLOT: Mutex<Weak<Bank>> = Mutex::new(Weak::new());
        let begun = std::time::Instant::now();
        let one = Bank::shared(&SLOT, || Bank::new(&[SAW, DARK], 24, 104, 6));
        println!("30 tables in {:.0} ms", begun.elapsed().as_secs_f32() * 1_000.0);
        let two = Bank::shared(&SLOT, || panic!("it is there"));
        assert!(Arc::ptr_eq(&one, &two));
        assert!((one.table(1, 61.0).hertz - 261.63).abs() < 0.1 && (one.table(0, 127.0).hertz - 4_186.0).abs() < 1.0);
        drop((one, two));
        assert!(SLOT.lock().unwrap().upgrade().is_none());
    }
}
