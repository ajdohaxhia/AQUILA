// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The arithmetic that [`voices`](crate::voices) and [`fission`](crate::fission) share, and the weights that they find in their authors'
//! own files. Those are PyTorch checkpoints, which hold the numbers as they are, 32 bits each: `packaging/voices/map.py` tells where.

use std::collections::HashMap;
use std::ops::Deref;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use memmap2::Mmap;

use crate::Error;
use crate::gemm::{Table, times, times_turned};

/// What one head looks at: so many numbers for every place.
pub(crate) const HEAD: usize = 64;

/// A file of weights, and where each of them is in it. It stays on the disk: the system brings what is needed.
pub(crate) struct Weights { map: HashMap<&'static str, (usize, usize)>, file: Arc<Mmap> }

impl Weights {
    /// `map` has a line for each of the weights: its name, its first byte, and how many numbers it has.
    pub fn open(path: &Path, map: &'static str) -> Result<Self, Error> {
        let file = std::fs::File::open(path).map_err(|e| Error::Model(e.to_string()))?;
        // SAFETY: the file is AQUILA's own, written once and then only read.
        let file = Arc::new(unsafe { Mmap::map(&file) }.map_err(|e| Error::Model(e.to_string()))?);
        let map = map.lines().filter_map(|l| {
            let mut p = l.split(' ');
            Some((p.next()?, (p.next()?.parse().ok()?, p.next()?.parse().ok()?)))
        }).collect();
        Ok(Weights { map, file })
    }

    pub fn take(&self, name: &str, count: usize) -> Result<Numbers, Error> {
        let there = self.map.get(name).filter(|at| at.1 == count && at.0 % 4 == 0 && at.0 + 4 * at.1 <= self.file.len());
        let (at, _) = there.ok_or_else(|| Error::Model(format!("it has no \"{name}\" of {count} numbers")))?;
        Ok(Numbers { file: self.file.clone(), at: *at, count })
    }
}

/// Some of the numbers of a file, where they stand.
pub(crate) struct Numbers { file: Arc<Mmap>, at: usize, count: usize }

impl Deref for Numbers {
    type Target = [f32];
    fn deref(&self) -> &[f32] {
        // SAFETY: `take` has seen that they are all there and that they stand where a number of 32 bits may; any bits are a number. The file
        // has them as this computer does: AQUILA runs on no other kind.
        unsafe { std::slice::from_raw_parts(self.file.as_ptr().add(self.at).cast(), self.count) }
    }
}

/// Every number times others, added up, for each of its outputs.
pub(crate) struct Linear { weight: Numbers, bias: Option<Numbers>, pub from: usize, pub to: usize }

impl Linear {
    pub fn new(w: &Weights, name: &str, from: usize, to: usize, bias: bool) -> Result<Self, Error> {
        let b = bias.then(|| w.take(&format!("{name}.bias"), to)).transpose()?;
        Ok(Linear { weight: w.take(&format!("{name}.weight"), from * to)?, bias: b, from, to })
    }

    pub fn run(&self, x: &[f32], out: &mut [f32]) {
        times_turned(out, Table::new(x, x.len() / self.from, self.from), Table::new(&self.weight, self.to, self.from), 1.0);
        if let Some(bias) = &self.bias { for row in out.chunks_exact_mut(self.to) { add(row, bias); } }
    }
}

pub(crate) fn add(x: &mut [f32], y: &[f32]) { for (x, y) in x.iter_mut().zip(y) { *x += y; } }

/// Every row as loud as the next, then weighed.
pub(crate) struct Norm { weight: Numbers, least: f32 }

impl Norm {
    /// `name` in full; `least` keeps silence from being divided by nothing.
    pub fn new(w: &Weights, name: &str, size: usize, least: f32) -> Result<Self, Error> { Ok(Norm { weight: w.take(name, size)?, least }) }

    pub fn row(&self, x: &[f32], out: &mut [f32]) {
        let by = 1.0 / (sum(x, |v| v * v) / x.len() as f32 + self.least).sqrt();
        for ((o, v), g) in out.iter_mut().zip(x).zip(&*self.weight) { *o = v * by * g; }
    }

    pub fn run(&self, x: &[f32], out: &mut [f32]) {
        let size = self.weight.len();
        for (x, out) in x.chunks_exact(size).zip(out.chunks_exact_mut(size)) { self.row(x, out); }
    }
}

/// The sum of what `f` makes of every number, sixteen at a time: one after the other would take most of the networks' time.
#[inline(always)]
pub(crate) fn sum(x: &[f32], f: impl Fn(f32) -> f32) -> f32 {
    let mut lanes = [0.0f32; 16];
    let (pieces, rest) = x.split_at(x.len() / 16 * 16);
    for piece in pieces.chunks_exact(16) { for (l, v) in lanes.iter_mut().zip(piece) { *l += f(*v); } }
    lanes.iter().sum::<f32>() + rest.iter().map(|v| f(*v)).sum::<f32>()
}

/// e to the power of `x`, in a form that the compiler does four or eight of at a time.
#[inline(always)]
pub(crate) fn exp(x: f32) -> f32 {
    const ROUND: f32 = 12_582_912.0;
    let x = x.clamp(-87.0, 88.0);
    let n = (x * std::f32::consts::LOG2_E + ROUND) - ROUND;
    let r = (x - n * 0.693_359_4) + n * 2.121_944_4e-4;
    let p = 1.0 + r * (1.0 + r * (0.5 + r * (0.166_666_67 + r * (0.041_666_67 + r * (0.008_333_334 + r * 0.001_388_889)))));
    // The power of two, put together from its bits. Whether the sum is too large is not asked: that question alone would undo the speed.
    // SAFETY: `n` is a whole number between -126 and 127.
    p * f32::from_bits((unsafe { n.to_int_unchecked::<i32>() }.wrapping_add(127) as u32) << 23)
}

pub(crate) fn sigmoid(x: &mut [f32]) { for v in x { *v = 1.0 / (1.0 + exp(-*v)); } }
pub(crate) fn tanh(x: &mut [f32]) { for v in x { *v = 1.0 - 2.0 / (1.0 + exp(2.0 * *v)); } }
pub(crate) fn silu(x: &mut [f32]) { for v in x { *v /= 1.0 + exp(-*v); } }

/// x times the chance that a number from a bell curve is less than x (Abramowitz and Stegun 7.1.26).
pub(crate) fn gelu(x: &mut [f32]) {
    for v in x {
        let z = v.abs() * std::f32::consts::FRAC_1_SQRT_2;
        let t = 1.0 / (1.0 + 0.327_591_1 * z);
        let tail = 0.5 * t * (0.254_829_6 + t * (-0.284_496_74 + t * (1.421_413_7 + t * (-1.453_152 + t * 1.061_405_4)))) * exp(-z * z);
        *v *= if *v < 0.0 { tail } else { 1.0 - tail };
    }
}

/// Shares that make one, the larger the number the larger its share.
pub(crate) fn shares(row: &mut [f32]) {
    let mut lanes = [f32::MIN; 16];
    for piece in row.chunks_exact(16) { for (l, v) in lanes.iter_mut().zip(piece) { *l = if *v > *l { *v } else { *l }; } }
    let most = row.chunks_exact(16).remainder().iter().chain(&lanes).fold(f32::MIN, |m, v| m.max(*v));
    for v in row.iter_mut() { *v = exp(*v - most); }
    let by = 1.0 / sum(row, |v| v);
    for v in row { *v *= by; }
}

/// Where a place in the row stands, as the turning of pairs of numbers.
pub(crate) struct Turns { cos: Vec<f32>, sin: Vec<f32> }

impl Turns {
    /// Places in a line, each pair of numbers turning slower than the one before.
    pub fn new(places: usize) -> Self { Self::by(places, |place, pair| place as f64 / 10_000f64.powf(2.0 * pair as f64 / HEAD as f64)) }

    /// By these angles.
    pub fn by(places: usize, angle: impl Fn(usize, usize) -> f64) -> Self {
        let all = || (0..places * HEAD / 2).map(|k| angle(k / (HEAD / 2), k % (HEAD / 2)));
        Turns { cos: all().map(|a| a.cos() as f32).collect(), sin: all().map(|a| a.sin() as f32).collect() }
    }

    fn turn(&self, place: usize, x: &[f32], out: &mut [f32]) {
        // Of a size that is known beforehand, so that all pairs are turned together.
        const HALF: usize = HEAD / 2;
        let (x, out): (&[f32; HEAD], &mut [f32; HEAD]) = (x.try_into().expect("a head's numbers"), out.try_into().expect("a head's numbers"));
        let of = |t: &[f32]| -> [f32; HALF] { t[place * HALF..(place + 1) * HALF].try_into().expect("half as many") };
        let (c, s) = (of(&self.cos), of(&self.sin));
        for i in 0..HALF {
            (out[2 * i], out[2 * i + 1]) = (x[2 * i] * c[i] - x[2 * i + 1] * s[i], x[2 * i + 1] * c[i] + x[2 * i] * s[i]);
        }
    }
}

/// Room for one thread's sums, which grows to what is needed.
#[derive(Default)]
pub(crate) struct Room { rows: Vec<Vec<f32>> }

impl Room {
    /// So many rows of these sizes, with whatever was in them.
    pub fn take<const N: usize>(&mut self, sizes: [usize; N]) -> [&mut [f32]; N] {
        if self.rows.len() < N { self.rows.resize(N, Vec::new()); }
        let mut rows = self.rows.iter_mut();
        sizes.map(|size| {
            let row = rows.next().expect("there are as many rows");
            if row.len() < size { row.resize(size, 0.0); }
            &mut row[..size]
        })
    }
}

/// Every place looks at the others of its row, `long` places each: what it makes of them goes to `out`, head after head. In `qkv` each place has the
/// questions of all heads, then their keys, then their values.
pub(crate) fn attend(qkv: &[f32], heads: usize, long: usize, turns: &Turns, room: &mut Room, out: &mut [f32]) {
    let mut one = vec![0.0; long * HEAD];
    for (of, out) in qkv.chunks_exact(long * 3 * heads * HEAD).zip(out.chunks_exact_mut(long * heads * HEAD)) {
        for h in 0..heads {
            look(of, heads, h, long, turns, room, &mut one);
            for (t, from) in one.chunks_exact(HEAD).enumerate() { out[(t * heads + h) * HEAD..][..HEAD].copy_from_slice(from); }
        }
    }
}

/// What one head of a row sees, place after place.
pub(crate) fn look(qkv: &[f32], heads: usize, h: usize, long: usize, turns: &Turns, room: &mut Room, out: &mut [f32]) {
    let wide = 3 * heads * HEAD;
    let [q, k, scores] = room.take([long * HEAD, long * HEAD, long * long]);
    for t in 0..long {
        let at = t * wide + h * HEAD;
        turns.turn(t, &qkv[at..at + HEAD], &mut q[t * HEAD..(t + 1) * HEAD]);
        turns.turn(t, &qkv[at + heads * HEAD..at + heads * HEAD + HEAD], &mut k[t * HEAD..(t + 1) * HEAD]);
    }
    times_turned(scores, Table::new(q, long, HEAD), Table::new(k, long, HEAD), 1.0 / (HEAD as f32).sqrt());
    for s in scores.chunks_exact_mut(long) { shares(s); }
    times(out, Table::new(scores, long, long), Table::spread(&qkv[2 * heads * HEAD + h * HEAD..], long, HEAD, wide));
}

/// Whether somebody is working while the networks run.
static ASIDE: AtomicBool = AtomicBool::new(false);

/// From the next piece of work on, the networks take half of their threads, and leave the others to whoever works with the program; or all of them again.
pub fn step_aside(on: bool) { ASIDE.store(on, Ordering::Relaxed); }

pub(crate) fn aside() -> bool { ASIDE.load(Ordering::Relaxed) }

/// Hands the pieces of a work out to as many threads as there are rooms, or to half as many.
pub(crate) fn together<T: Send, R: Send>(rooms: &mut [R], pieces: impl Iterator<Item = T> + Send, work: impl Fn(T, &mut R) + Sync) {
    let many = if aside() { rooms.len().div_ceil(2) } else { rooms.len() };
    let rooms = &mut rooms[..many];
    let pieces = Mutex::new(pieces);
    let (pieces, work) = (&pieces, &work);
    std::thread::scope(|s| for r in rooms {
        s.spawn(move || loop {
            let Some(piece) = pieces.lock().expect("no thread has failed").next() else { break };
            work(piece, r);
        });
    });
}

/// No more threads than the computer has.
pub(crate) fn threads(wanted: usize) -> usize { std::thread::available_parallelism().map_or(1, |n| n.get()).min(wanted).max(1) }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_curves_are_what_they_are_called() {
        for k in -800..=800 {
            let x = k as f32 * 0.05;
            assert!((exp(x) / x.exp() - 1.0).abs() < 3e-6 || x < -86.0 || x > 87.9, "{x}");
            let (mut g, mut t, mut s, mut l) = ([x], [x], [x], [x]);
            (gelu(&mut g), tanh(&mut t), sigmoid(&mut s), silu(&mut l));
            // The bell curve added up, step by step.
            let chance = 0.5 + (0..2000).map(|n| { let z = x as f64 * (n as f64 + 0.5) / 2000.0; (-0.5 * z * z).exp() }).sum::<f64>() * x as f64 / 2000.0 / std::f64::consts::TAU.sqrt();
            assert!((g[0] as f64 - x as f64 * chance).abs() < 4e-5 * (1.0 + x.abs() as f64), "{x}: {} {}", g[0], x as f64 * chance);
            let chance = 1.0 / (1.0 + (-x).exp());
            assert!((t[0] - x.tanh()).abs() < 1e-6 && (s[0] - chance).abs() < 1e-6 && (l[0] - x * chance).abs() < 1e-5 * (1.0 + x.abs()), "{x}");
        }
        let mut row = [1.0, 2.0, 3.0, -900.0];
        shares(&mut row);
        assert!((row.iter().sum::<f32>() - 1.0).abs() < 1e-6 && (row[2] / row[1] - std::f32::consts::E).abs() < 1e-4);
    }

    #[test]
    fn a_place_makes_the_mean_of_what_it_asks_for() {
        // One head, three places. The first asks for what the third says it is, the others for nothing in particular.
        let mut qkv = vec![0.0f32; 3 * 3 * HEAD];
        for (place, value) in [(0, 1.0), (1, 2.0), (2, 4.0)] { qkv[place * 3 * HEAD + 2 * HEAD..][..HEAD].fill(value); }
        qkv[0] = 90.0;
        qkv[2 * 3 * HEAD + HEAD] = 90.0;
        let (still, mut out) = (Turns::by(3, |_, _| 0.0), vec![0.0; 3 * HEAD]);
        attend(&qkv, 1, 3, &still, &mut Room::default(), &mut out);
        assert!((out[0] - 4.0).abs() < 1e-5 && (out[HEAD] - 7.0 / 3.0).abs() < 1e-5 && (out[2 * HEAD] - 7.0 / 3.0).abs() < 1e-5, "{} {} {}", out[0], out[HEAD], out[2 * HEAD]);
    }
}
