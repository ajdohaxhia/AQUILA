// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The declipper: rebuilds the tops a signal lost where it went past the limit of a converter or a file.
//!
//! Few frequencies hold most of a sound, and they last from one moment to the next; clipping spreads it over all of
//! them. So the lost tops are the ones that make the short-time spectrum sparse and lasting again while every sample
//! that was not clipped stays as it is and every clipped one ends up at least as far out as it was cut. The method is
//! K. Siedenburg, M. Kowalski and M. Dörfler, "Audio declipping with social sparsity" (ICASSP 2014): iterative
//! shrinkage of a Hann short-time transform with a threshold that goes down from 0.1 of its largest value, each
//! coefficient judged by the energy of its bin over five frames (their "persistent empirical Wiener" rule).
//!
//! Around it, AQUILA's design:
//!
//! - **Two estimates**, with frames half and twice [`frame_size`]: short ones suit attacks, long ones held notes. A
//!   run gets their mean, moved towards a plain cubic by as much as the two disagree on it ([`join`]).
//! - **Only where it is needed**: the runs of clipped samples are grouped in stretches, solved on several threads with
//!   some sound on both sides ([`stretches`]). Nothing but clipped samples is ever written.
//! - **The level is found** from the runs that stop flat where their sides say they were still going up ([`find`]).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use realfft::num_complex::Complex;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

use crate::repair::{threads, Progress, CANCELLED};
use crate::spectral::{frame_size, redraw};

/// Where one channel was cut: its tops at `top` and its bottoms at −`bottom`, infinite where they were not.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ceiling {
    pub top: f32,
    pub bottom: f32,
}

impl Ceiling {
    pub const NONE: Ceiling = Ceiling { top: f32::INFINITY, bottom: f32::INFINITY };

    /// The same level on both sides.
    pub fn both(level: f32) -> Ceiling {
        Ceiling { top: level, bottom: level }
    }

    /// Whether sample `v` was clipped.
    fn hit(self, v: f32) -> bool {
        v >= self.top || v <= -self.bottom
    }

    /// The louder of its levels, if there is one.
    pub fn level(self) -> Option<f32> {
        [self.top, self.bottom].into_iter().filter(|v| v.is_finite()).reduce(f32::max)
    }
}

/// How far a flat run may waver, as a share of the peak: from a file cut and left alone to one that went through a
/// converter, a resampler or a lossy codec afterwards.
const WAVER: [f32; 5] = [2e-5, 2e-4, 2e-3, 1e-2, 3e-2];

/// The level each of the channels `ch` was clipped at, if it was.
pub fn find(ch: &[&[f32]]) -> Vec<Ceiling> {
    let sides: Vec<(f32, Option<f32>)> = std::thread::scope(|scope| {
        let jobs: Vec<_> = ch
            .iter()
            .flat_map(|x| [1.0, -1.0].map(|sign| (*x, sign)))
            .map(|(x, sign)| {
                scope.spawn(move || {
                    let peak = x.iter().fold(0f32, |m, v| m.max(v * sign));
                    (peak, side(x, sign, peak))
                })
            })
            .collect();
        jobs.into_iter().map(|j| j.join().unwrap_or((0.0, None))).collect()
    });
    // A side that ends where another one was cut was cut there too, however few its samples are.
    let level = |(peak, own): (f32, Option<f32>)| {
        let shared = sides.iter().any(|(_, v)| v.is_some_and(|v| (v - peak).abs() < 1.5 / 32768.0));
        own.or(shared.then_some(peak)).unwrap_or(f32::INFINITY)
    };
    ch.iter()
        .zip(sides.chunks_exact(2))
        .map(|(x, s)| {
            let cut = Ceiling { top: level(s[0]), bottom: level(s[1]) };
            // A signal that spends most of its time at its limits is a square wave.
            if x.iter().filter(|v| cut.hit(**v)).count() * 2 > x.len() { Ceiling::NONE } else { cut }
        })
        .collect()
}

/// [`find`] for the tops (`sign` 1) or the bottoms (−1), which go as far as `peak`.
fn side(x: &[f32], sign: f32, peak: f32) -> Option<f32> {
    // Under −80 dB there is nothing to restore.
    if peak < 1e-4 {
        return None;
    }
    let mut best: Option<(usize, f32)> = None;
    for w in WAVER {
        let Some(mut flat) = plateau(x, sign, peak, peak * w) else { continue };
        flat.sort_by(f32::total_cmp);
        let usual = flat[flat.len() / 2];
        // Cut and left alone, they are all the same value, and hardly any other sample comes near it (dither spreads
        // them over a few steps of a 16-bit file).
        let (same, near) = x
            .iter()
            .map(|v| v * sign)
            .filter(|v| *v > usual - 4.0 / 32768.0)
            .fold((0, 0), |(s, n), v| if v == usual { (s + 1, n) } else { (s, n + 1) });
        if near * 4 <= same {
            return Some(usual);
        }
        // A wider waver that finds many more of them is nearer to the truth.
        if best.is_none_or(|b| flat.len() * 4 > b.0 * 5) {
            best = Some((flat.len(), flat[0] - 2.0 * peak * w));
        }
    }
    best.map(|b| b.1)
}

/// The samples of the runs that stop flat, within `waver`, at the highest level that enough of them share and that
/// next to nothing goes past.
fn plateau(x: &[f32], sign: f32, peak: f32, waver: f32) -> Option<Vec<f32>> {
    // A 16-bit file's steps make any slow crest flat.
    let still = 3.0 * (waver + 1.0 / 32768.0);
    // (level, start, end) of each flat run.
    let mut runs: Vec<(f32, usize, usize)> = Vec::new();
    let at = |i: usize| x[i] * sign;
    let n = x.len();
    let mut i = 2;
    while i + 2 < n {
        if at(i) < peak * 0.05 || at(i) <= at(i - 1) {
            i += 1;
            continue;
        }
        // The run around a crest: `start..end`, all within `waver` of its highest sample.
        let (mut start, mut end, mut high) = (i, i + 1, at(i));
        while end < n && at(end) >= high - waver {
            high = high.max(at(end));
            end += 1;
            while at(start) < high - waver {
                start += 1;
            }
        }
        while start > 0 && at(start - 1) >= high - waver {
            start -= 1;
        }
        i = end;
        if end - start < 3 || start < 2 || end + 1 >= n {
            continue;
        }
        // How far a parabola as steep as the gentler side would drop inside the run: a natural crest drops as far, a
        // clipped one hardly. Past four times the level it is no crest but the top of a square wave.
        let steep = (at(start - 1) - at(start - 2)).min(at(end) - at(end + 1));
        let m = (end - start) as f32;
        let drop = steep * (m - 1.0).powi(2) / (4.0 * (m + 2.0));
        if drop > still && drop < 4.0 * high {
            runs.push((high, start, end));
        }
    }
    runs.sort_by(|a, b| b.0.total_cmp(&a.0));
    // The wider the runs may waver, the more of them it takes.
    let enough = if waver < peak * 1e-3 { 3 } else { 40 };
    let (mut last, mut held) = (0, 0);
    for first in 0..runs.len() {
        while last < runs.len() && runs[last].0 >= runs[first].0 - 2.0 * waver {
            held += runs[last].2 - runs[last].1;
            last += 1;
        }
        if held >= enough {
            let past = x.iter().filter(|v| **v * sign > runs[first].0 + waver).count();
            return (past * 4 <= held).then(|| runs[first..last].iter().flat_map(|r| (r.1..r.2).map(at)).collect());
        }
        held -= runs[first].2 - runs[first].1;
    }
    None
}

/// The iterations: the threshold goes down in `STEPS` from `FROM` to `TO` times the largest coefficient, `ROUNDS`
/// rounds each, carried on by `MOMENTUM`.
const STEPS: usize = 12;
const ROUNDS: usize = 8;
const FROM: f32 = 0.1;
const TO: f32 = 2e-5;
const MOMENTUM: f32 = 0.9;
/// The frames whose energy decides on one coefficient.
const NEAR: usize = 5;

/// The transform for one frame size: Hann windows, a hop of a quarter frame.
struct Frames {
    n: usize,
    window: Vec<f32>,
    /// The window for the way back: Hann² overlapped at a quarter frame sums to 1.5, the inverse transform to n.
    back: Vec<f32>,
    forward: Arc<dyn RealToComplex<f32>>,
    inverse: Arc<dyn ComplexToReal<f32>>,
}

impl Frames {
    fn new(n: usize) -> Frames {
        let mut plan = RealFftPlanner::new();
        let window: Vec<f32> =
            (0..n).map(|i| (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos()) as f32).collect();
        let back = window.iter().map(|w| w / (1.5 * n as f32)).collect();
        Frames { n, window, back, forward: plan.plan_fft_forward(n), inverse: plan.plan_fft_inverse(n) }
    }

    /// One estimate of the signal behind `y`, whose samples can each be anything from `low` to `high`. `round` is told
    /// of every round and stops the work by answering false.
    fn solve(&self, y: &[f32], low: &[f32], high: &[f32], round: &dyn Fn() -> bool) -> Option<Vec<f32>> {
        let (n, hop, bins) = (self.n, self.n / 4, self.n / 2 + 1);
        let pad = n - hop;
        let count = (y.len() + pad).div_ceil(hop);
        let zero = Complex::new(0f32, 0f32);
        let (mut buf, mut spec) = (vec![0f32; n], vec![zero; bins]);
        let (mut there, mut home) = (self.forward.make_scratch_vec(), self.inverse.make_scratch_vec());
        // The signal with silence on both sides, so that every sample is in four frames.
        let mut line = vec![0f32; count * hop + pad];
        let mut now = vec![zero; count * bins];
        line[pad..pad + y.len()].copy_from_slice(y);
        let mut largest = 0f32;
        for (t, z) in now.chunks_exact_mut(bins).enumerate() {
            for ((b, v), w) in buf.iter_mut().zip(&line[t * hop..]).zip(&self.window) {
                *b = v * w;
            }
            self.forward.process_with_scratch(&mut buf, z, &mut there).ok()?;
            largest = z.iter().fold(largest, |m, c| m.max(c.norm_sqr()));
        }
        let largest = largest.sqrt();
        let mut before = now.clone();
        let mut energy = vec![vec![0f32; bins]; NEAR];
        let mut gain = vec![0f32; bins];
        let synthesize = |spectra: &[Complex<f32>],
                          line: &mut [f32],
                          spec: &mut [Complex<f32>],
                          buf: &mut [f32],
                          home: &mut [Complex<f32>]| {
            line.fill(0.0);
            for (t, z) in spectra.chunks_exact(bins).enumerate() {
                spec.copy_from_slice(z);
                (spec[0].im, spec[bins - 1].im) = (0.0, 0.0);
                self.inverse.process_with_scratch(spec, buf, home).ok()?;
                for ((o, v), w) in line[t * hop..].iter_mut().zip(buf.iter()).zip(&self.back) {
                    *o += v * w;
                }
            }
            Some(())
        };
        for step in 0..STEPS {
            let threshold = largest * FROM * (TO / FROM).powf(step as f32 / (STEPS - 1) as f32);
            let limit = threshold * threshold * NEAR as f32;
            for _ in 0..ROUNDS {
                if !round() {
                    return None;
                }
                synthesize(&now, &mut line, &mut spec, &mut buf, &mut home)?;
                // What is left is how far each sample is from what it can be.
                line[..pad].fill(0.0);
                line[pad + y.len()..].fill(0.0);
                for ((v, a), b) in line[pad..].iter_mut().zip(low).zip(high) {
                    *v -= v.max(*a).min(*b);
                }
                // Each frame is corrected, then shrunk once the energy of the two after it is known.
                for t in 0..count + NEAR / 2 {
                    if t < count {
                        for ((b, v), w) in buf.iter_mut().zip(&line[t * hop..]).zip(&self.window) {
                            *b = v * w;
                        }
                        self.forward.process_with_scratch(&mut buf, &mut spec, &mut there).ok()?;
                        for ((z, r), e) in now[t * bins..].iter_mut().zip(&spec).zip(&mut energy[t % NEAR]) {
                            *z -= r;
                            *e = z.norm_sqr();
                        }
                    }
                    let Some(u) = t.checked_sub(NEAR / 2) else { continue };
                    // Past either end, the end's own frame counts again.
                    let [a, b, c, d, e] =
                        [0, 1, 2, 3, 4].map(|k| &energy[(u + k).saturating_sub(NEAR / 2).min(count - 1) % NEAR]);
                    for (k, g) in gain.iter_mut().enumerate() {
                        *g = (1.0 - limit / (a[k] + b[k] + c[k] + d[k] + e[k] + 1e-20)).max(0.0);
                    }
                    for ((z, old), g) in now[u * bins..].iter_mut().zip(&mut before[u * bins..]).zip(&gain) {
                        let new = *z * *g;
                        *z = new + (new - *old) * MOMENTUM;
                        *old = new;
                    }
                }
            }
        }
        synthesize(&before, &mut line, &mut spec, &mut buf, &mut home)?;
        Some(line[pad..pad + y.len()].to_vec())
    }
}

/// Part of a channel to restore in one go: the runs of clipped samples in `from..to` of channel `ch`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stretch {
    ch: usize,
    from: usize,
    to: usize,
}

/// The stretches of `x` that hold clipped samples, at most about `longest` samples each. A gap over `apart` starts a
/// new one; they never split a run.
fn stretches(ch: usize, x: &[f32], cut: Ceiling, apart: usize, longest: usize) -> Vec<Stretch> {
    let mut out: Vec<Stretch> = Vec::new();
    let mut i = 0;
    while i < x.len() {
        if !cut.hit(x[i]) {
            i += 1;
            continue;
        }
        let from = i;
        while i < x.len() && cut.hit(x[i]) {
            i += 1;
        }
        match out.last_mut() {
            Some(s) if from - s.to <= apart && i - s.from <= longest => s.to = i,
            _ => out.push(Stretch { ch, from, to: i }),
        }
    }
    out
}

/// The run of clipped samples `i..j` of `x` out of its two estimates, into `out`.
///
/// Where the estimates agree their mean is right; where they do not, a cubic through the samples on both sides is as
/// good a guess: its share is how far they are from each other over how far it is from them, a half at most.
fn join(x: &[f32], i: usize, j: usize, two: [&[f32]; 2], out: &mut Vec<(usize, f32)>) {
    let mean = |k: usize| (f64::from(two[0][k - i]) + f64::from(two[1][k - i])) / 2.0;
    let mut share = 0.0;
    let mut cubic = Vec::new();
    if i >= 2 && j + 1 < x.len() {
        cubic = redraw(x, i, j);
        let apart: f64 = (0..j - i).map(|k| f64::from(two[0][k] - two[1][k]).powi(2)).sum::<f64>() / 2.0;
        let away: f64 = cubic.iter().map(|&(k, v)| (f64::from(v) - mean(k)).powi(2)).sum();
        share = (apart / away.max(1e-20)).min(0.5);
    }
    for k in i..j {
        let m = mean(k);
        let v = m + cubic.get(k - i).map_or(0.0, |c| share * (f64::from(c.1) - m));
        // Clipping never made a sample louder.
        let v = if x[k] > 0.0 { (v as f32).max(x[k]) } else { (v as f32).min(x[k]) };
        out.push((k, if v.is_finite() { v } else { x[k] }));
    }
}

/// Restores the clipped samples of frames `a..=b` of the channels `ch` at `rate`, channel `c` cut at `cuts[c]`.
/// Returns how many there were; the others are not touched.
pub fn restore(
    ch: &mut [Vec<f32>],
    a: usize,
    b: usize,
    rate: u32,
    cuts: &[Ceiling],
    p: &Progress,
) -> Result<usize, String> {
    let n = frame_size(rate);
    // As much sound on both sides as the longer frame.
    let around = 2 * n;
    let mut work: Vec<Stretch> = Vec::new();
    for (c, (x, cut)) in ch.iter().zip(cuts).enumerate() {
        work.extend(stretches(c, &x[a..=b], *cut, around, 32 * n).into_iter().map(|s| Stretch {
            ch: c,
            from: s.from + a,
            to: s.to + a,
        }));
    }
    // The longest first, so that no thread is left alone with one at the end.
    work.sort_by_key(|s| std::cmp::Reverse(s.to - s.from));
    let sizes = [Frames::new(n / 2), Frames::new(n * 2)];
    let size = |s: &Stretch| s.to - s.from + 2 * around;
    let total = (work.iter().map(size).sum::<usize>() * sizes.len() * STEPS * ROUNDS).max(1);
    let (next, done) = (AtomicUsize::new(0), AtomicUsize::new(0));
    // Each stretch's estimates, by frame size, of its clipped samples only.
    let made: Vec<[Mutex<Vec<f32>>; 2]> = work.iter().map(|_| Default::default()).collect();
    let source = &*ch;
    std::thread::scope(|scope| {
        for _ in 0..threads(work.len() * sizes.len()) {
            scope.spawn(|| {
                loop {
                    let job = next.fetch_add(1, Ordering::Relaxed);
                    let Some(s) = work.get(job / sizes.len()) else { return };
                    let (x, cut) = (&source[s.ch], cuts[s.ch]);
                    let (lo, hi) = (s.from.saturating_sub(around), (s.to + around).min(x.len()));
                    let y = &x[lo..hi];
                    let low: Vec<f32> =
                        y.iter().map(|v| if *v <= -cut.bottom { f32::NEG_INFINITY } else { *v }).collect();
                    let high: Vec<f32> = y.iter().map(|v| if *v >= cut.top { f32::INFINITY } else { *v }).collect();
                    let round = || {
                        p.at(done.fetch_add(size(s), Ordering::Relaxed) as f64 / total as f64);
                        !p.stopped()
                    };
                    let Some(z) = sizes[job % sizes.len()].solve(y, &low, &high, &round) else { return };
                    let z = (s.from..s.to).filter(|k| cut.hit(x[*k])).map(|k| z[k - lo]).collect();
                    *made[job / sizes.len()][job % sizes.len()].lock().unwrap() = z;
                }
            });
        }
    });
    if p.stopped() {
        return Err(CANCELLED.into());
    }
    let mut new = Vec::new();
    let mut restored = 0;
    for (s, [short, long]) in work.iter().zip(&made) {
        let (short, long) = (short.lock().unwrap(), long.lock().unwrap());
        let (x, cut) = (&mut ch[s.ch], cuts[s.ch]);
        new.clear();
        let mut i = s.from;
        while i < s.to {
            if !cut.hit(x[i]) {
                i += 1;
                continue;
            }
            // One run is one side's: a bottom may follow a top at once.
            let mut j = i + 1;
            while j < s.to && cut.hit(x[j]) && (x[j] > 0.0) == (x[i] > 0.0) {
                j += 1;
            }
            let k = new.len();
            let two = [&short[k..k + j - i], &long[k..k + j - i]];
            join(x, i, j, two, &mut new);
            i = j;
        }
        restored += new.len();
        for &(k, v) in &new {
            x[k] = v;
        }
    }
    Ok(restored)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signals::{cut, music, ser, voice};
    use crate::tools::Rng;

    const RATE: u32 = 44100;

    /// What Tesla's declipper did before this one: every run of two or more samples past `limit` redrawn as a cubic.
    fn cubics(x: &[f32], limit: f32) -> Vec<f32> {
        let mut y = x.to_vec();
        let mut i = 0;
        while i < y.len() {
            let mut j = i;
            while j < y.len() && y[j].abs() >= limit && y[j].signum() == y[i].signum() {
                j += 1;
            }
            if j - i >= 2 && i >= 2 && j + 1 < y.len() {
                let sign = y[i].signum();
                for (k, v) in redraw(&y, i, j) {
                    y[k] = if v.abs() < limit { limit * sign } else { v };
                }
            }
            i = j.max(i + 1);
        }
        y
    }

    /// `x` declipped at the level found in it.
    fn declipped(x: &[f32]) -> Vec<f32> {
        let mut ch = vec![x.to_vec()];
        restore(&mut ch, 0, x.len() - 1, RATE, &find(&[x]), &Progress::default()).unwrap();
        ch.remove(0)
    }

    /// Clean signals and their names.
    fn clean() -> [(&'static str, Vec<f32>); 2] {
        [("voice", voice(4.0, RATE)), ("music", music(4.0, RATE))]
    }

    #[test]
    fn restores_more_than_the_cubics_did() {
        for (name, clean) in clean() {
            for (db, gain) in [(-3.0, 5.0), (-6.0, 5.0), (-10.0, 5.0)] {
                let (x, level) = cut(&clean, db);
                let new = declipped(&x);
                // Before, one had to set the level by hand; it came at 95% of the peak.
                let old = ser(&clean, &cubics(&x, level * 0.95)).max(ser(&clean, &cubics(&x, level * 0.9999)));
                let (was, is) = (ser(&clean, &x), ser(&clean, &new));
                println!("{name} {db} dB: clipped {was:.1}, cubics {old:.1}, now {is:.1} dB");
                assert!(is > old + gain, "{name} at {db} dB: {is:.1} after {old:.1} dB");
                // Nothing but clipped samples changes, and no clipped one ends up under the level.
                for (a, b) in x.iter().zip(&new) {
                    assert!(if a.abs() < level { a.to_bits() == b.to_bits() } else { b.abs() >= level && a * b > 0.0 });
                }
            }
        }
    }

    #[test]
    fn finds_the_level_by_itself() {
        let near = |a: f32, b: f32, off: f32| a == b || (a - b).abs() <= off;
        let same = |a: Ceiling, b: Ceiling, off: f32| near(a.top, b.top, off) && near(a.bottom, b.bottom, off);
        for (name, clean) in clean() {
            for db in [-3.0, -6.0, -10.0] {
                let (x, level) = cut(&clean, db);
                // A side that never got that far was not cut.
                let side = |sign: f32, v: f32| if clean.iter().any(|x| x * sign > level) { v } else { f32::INFINITY };
                let at = |v: f32| Ceiling { top: side(1.0, v), bottom: side(-1.0, v) };
                assert_eq!(find(&[&x]), [at(level)], "{name} at {db} dB");
                // Turned down after it was clipped, as a 16-bit file, and one with dither.
                let quiet: Vec<f32> = x.iter().map(|v| v * 0.3).collect();
                assert_eq!(find(&[&quiet]), [at(level * 0.3)], "{name} at {db} dB, quiet");
                let step = |v: f32| (v * 32767.0).round() / 32768.0;
                let coarse: Vec<f32> = x.iter().map(|v| step(*v)).collect();
                assert_eq!(find(&[&coarse]), [at(step(level))], "{name} at {db} dB, 16 bits");
                let mut rng = Rng::new(3);
                let mut even = || (rng.next_u64() >> 40) as f32 / (1u32 << 24) as f32 - 0.5;
                let dithered: Vec<f32> = x.iter().map(|v| (v * 32767.0 + even() + even()).round() / 32768.0).collect();
                assert!(same(find(&[&dithered])[0], at(level), 0.01), "{name} at {db} dB, dithered");
            }
        }
        // One side cut alone, and a channel whose few clipped samples the other one tells about.
        let (_, clean) = &clean()[0];
        let one: Vec<f32> = clean.iter().map(|v| v.min(0.5)).collect();
        assert_eq!(find(&[&one]), [Ceiling { top: 0.5, bottom: f32::INFINITY }]);
        let (left, level) = cut(clean, -6.0);
        let mut right: Vec<f32> = clean.iter().map(|v| v * 0.4).collect();
        right[1000] = level;
        assert_eq!(find(&[&right])[0], Ceiling::NONE);
        assert_eq!(find(&[&left, &right]), [Ceiling::both(level), Ceiling { top: level, bottom: f32::INFINITY }]);
    }

    #[test]
    fn leaves_what_was_not_clipped_alone() {
        let n = RATE as usize;
        let wave = |f: &dyn Fn(f64) -> f64| (0..n).map(|i| f(i as f64 / f64::from(RATE)) as f32).collect::<Vec<f32>>();
        let sine = |hz: f64, a: f64| wave(&|t| (std::f64::consts::TAU * hz * t).sin() * a);
        let mut rng = Rng::new(11);
        let [(_, voice), (_, music)] = clean();
        let mut all = vec![
            ("sine", sine(997.0, 0.9)),
            ("low sine", sine(20.0, 0.9)),
            ("square", wave(&|t| if (220.0 * t).fract() < 0.5 { 0.7 } else { -0.7 })),
            ("saw", wave(&|t| (220.0 * t).fract() * 1.6 - 0.8)),
            ("noise", (0..n).map(|_| rng.gauss() as f32 * 0.2).collect()),
            ("constant", vec![0.5; n]),
            ("silence", vec![0.0; n]),
            ("driven", music.iter().map(|v| (v * 2.0).tanh() * 0.8).collect()),
            ("voice", voice),
            ("music", music),
        ];
        // The same as 16-bit files, where slow crests are flat.
        let coarse: Vec<_> =
            all.iter().map(|(k, x)| (*k, x.iter().map(|v| (v * 32767.0).round() / 32768.0).collect())).collect();
        all.extend(coarse);
        for (name, x) in &all {
            assert_eq!(find(&[x]), [Ceiling::NONE], "{name}");
            assert_eq!(&declipped(x), x, "{name}");
        }
        for short in [&[][..], &[0.5], &[0.1, 0.5, 0.5, 0.5, 0.1]] {
            assert_eq!(find(&[short]), [Ceiling::NONE]);
        }
    }

    #[test]
    fn changes_only_the_range_and_the_channels_that_were_clipped() {
        let clean = voice(3.0, RATE);
        let (x, level) = cut(&clean, -6.0);
        let mut ch = vec![x.clone(), clean.clone()];
        let cuts = find(&[&x, &clean]);
        assert_eq!(cuts, [Ceiling::both(level), Ceiling::NONE]);
        let (a, b) = (RATE as usize, 2 * RATE as usize);
        let hits = x[a..=b].iter().filter(|v| v.abs() >= level).count();
        assert_eq!(restore(&mut ch, a, b, RATE, &cuts, &Progress::default()), Ok(hits));
        assert_eq!((&ch[0][..a], &ch[0][b + 1..]), (&x[..a], &x[b + 1..]));
        assert_eq!(ch[1], clean);
        assert!(ser(&clean[a..=b], &ch[0][a..=b]) > ser(&clean[a..=b], &x[a..=b]) + 10.0);
        // The sound around the range helps with its edges: they come out as if all had been done.
        let mut whole = vec![x.clone()];
        restore(&mut whole, 0, x.len() - 1, RATE, &cuts[..1], &Progress::default()).unwrap();
        assert!(ser(&whole[0][a..=b], &ch[0][a..=b]) > 25.0);
    }

    #[test]
    fn stops_when_told_to() {
        let (x, _) = cut(&music(4.0, RATE), -6.0);
        let cuts = find(&[&x]);
        let before = Progress::default();
        before.cancel.store(true, Ordering::Relaxed);
        let mut ch = vec![x.clone()];
        assert_eq!(restore(&mut ch, 0, x.len() - 1, RATE, &cuts, &before), Err(CANCELLED.into()));
        assert_eq!(ch[0], x);
        // On the way, once some of it is done.
        let p = Progress::default();
        let stopped = std::thread::scope(|scope| {
            let job = scope.spawn(|| restore(&mut ch, 0, x.len() - 1, RATE, &cuts, &p));
            while p.percent.load(Ordering::Relaxed) == 0 && !job.is_finished() {
                std::thread::yield_now();
            }
            p.cancel.store(true, Ordering::Relaxed);
            job.join().unwrap()
        });
        assert_eq!(stopped, Err(CANCELLED.into()));
        assert_eq!(ch[0], x);
    }

    #[test]
    fn stays_within_reason_where_nearly_everything_is_lost() {
        // Cut at −30 dB, a whole second held at the limit, clipped samples at both ends, one alone.
        let (mut x, level) = cut(&voice(3.0, RATE), -30.0);
        x[..RATE as usize].fill(level);
        *x.last_mut().unwrap() = level;
        let mut ch = vec![x.clone()];
        restore(&mut ch, 0, x.len() - 1, RATE, &[Ceiling::both(level)], &Progress::default()).unwrap();
        assert!(ch[0].iter().all(|v| v.is_finite() && v.abs() < 4.0));
        for rate in [8000, 96000] {
            let mut ch = vec![vec![0.0, 0.2, 0.5, 0.5, 0.5, 0.2, 0.0]];
            assert_eq!(restore(&mut ch, 0, 6, rate, &[Ceiling::both(0.5)], &Progress::default()), Ok(3));
            assert!(ch[0].iter().all(|v| v.is_finite() && v.abs() < 1.0));
        }
    }
}
