// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The best division into voices, drums, bass and the rest: Stem Fission (Dunn, Polisi, Qian, Cheng and Yang, 2026) by Meta in its small form,
//! MIT; its first half derives from PupuM2D, MIT. Written after the code that Meta published with it.
//!
//! It is two networks. The first one knows music: it listens to eight seconds in patches of forty milliseconds and writes down what it
//! hears in each of its layers. The second divides: it gathers the spectrum into 128 bands, goes over them along the time and across the
//! bands, now finely and now in longer steps, with the notes of the first beside it, and then says how much of every bin is whose.
//!
//! AQUILA brings no weights: the maps in `assets` say where they stand in the two files that Meta publishes.

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use realfft::num_complex::Complex32;
use realfft::{RealFftPlanner, RealToComplex};

use crate::gemm::{Table, times, times_turned};
use crate::moments::{BINS, Moments};
use crate::nn::{HEAD, Linear, Norm, Numbers, Room, Turns, Weights, add, attend, gelu, look, shares, sigmoid, silu, sum, threads, together};
use crate::{Error, Network, Stem};

/// It hears eight seconds at a time.
const WINDOW: usize = 8 * 44_100;
const HOP: usize = 441;
const MOMENTS: usize = WINDOW / HOP + 1;
const STEMS: [Stem; 4] = [Stem::Drums, Stem::Bass, Stem::Other, Stem::Vocals];

/// Opens the network with the weights in Meta's two files, as they are.
pub fn open(ear: &Path, divider: &Path, many: usize) -> Result<Box<dyn Network>, Error> {
    Ok(Box::new(Fission {
        ear: Ear::new(&Weights::open(ear, include_str!("../assets/fission-ear.map"))?)?,
        divider: Divider::new(&Weights::open(divider, include_str!("../assets/fission.map"))?)?,
        moments: Moments::new(WINDOW, HOP),
        rooms: (0..threads(many)).map(|_| Rooms::default()).collect(),
    }))
}

struct Fission { ear: Ear, divider: Divider, moments: Moments, rooms: Vec<Rooms> }

/// One thread's: for what it does, and for what its places see in each other.
type Rooms = [Room; 2];

impl Network for Fission {
    fn stems(&self) -> &[Stem] { &STEMS }

    fn window(&self) -> usize { WINDOW }

    /// Its ear goes by how loud the music really is.
    fn levels(&self) -> bool { false }

    fn run(&mut self, mix: &[f32], answer: &mut [f32], stop: &AtomicBool) -> Result<(), Error> {
        let Fission { ear, divider, moments, rooms } = self;
        let notes = ear.listen(mix, rooms, stop)?;
        let mut sides = [(); 2].map(|()| vec![Complex32::ZERO; BINS * MOMENTS]);
        for (sound, bins) in mix.chunks_exact(WINDOW).zip(&mut sides) { moments.spectrum(sound, bins); }
        let mut parts = divider.divide(&sides, &notes, rooms, stop)?;
        for (bins, out) in parts.chunks_exact_mut(BINS * MOMENTS).zip(answer.chunks_exact_mut(WINDOW)) { moments.sound(bins, out); }
        Ok(())
    }
}

/// Stops in the middle of the work if it has to.
fn on(stop: &AtomicBool) -> Result<(), Error> { if stop.load(Ordering::Relaxed) { Err(Error::Cancelled) } else { Ok(()) } }

// ---- The one that knows music.

/// It hears 24,000 samples a second; 960 of them make a step, and each step has eight patches, one above the other.
const EAR_RATE: usize = 24_000;
const STEP: usize = 960;
const STEPS: usize = WINDOW / 44_100 * EAR_RATE / STEP;
const PATCHES: usize = 8;
const PLACES: usize = STEPS * PATCHES;
const MELS: usize = 128;
/// What a place is: so many numbers. The notes for a step have as many.
const WIDE: usize = 1024;
const EAR_HEADS: usize = 16;
const EAR_DEPTH: usize = 24;
const LAYERS: usize = EAR_DEPTH + 1;

/// Each row without its mean and as loud as the next, then weighed.
struct Even { weight: Numbers, bias: Numbers }

/// A row without its mean, and as loud as any other.
fn even(x: &[f32], out: &mut [f32]) {
    let mean = sum(x, |v| v) / x.len() as f32;
    let by = 1.0 / (sum(x, |v| (v - mean) * (v - mean)) / x.len() as f32 + 1e-5).sqrt();
    for (o, v) in out.iter_mut().zip(x) { *o = (v - mean) * by; }
}

impl Even {
    fn new(w: &Weights, name: &str) -> Result<Self, Error> { Ok(Even { weight: w.take(&format!("{name}.weight"), WIDE)?, bias: w.take(&format!("{name}.bias"), WIDE)? }) }

    fn run(&self, x: &[f32], out: &mut [f32]) {
        for (x, out) in x.chunks_exact(WIDE).zip(out.chunks_exact_mut(WIDE)) {
            even(x, out);
            for ((o, w), b) in out.iter_mut().zip(&*self.weight).zip(&*self.bias) { *o = *o * w + b; }
        }
    }
}

struct EarBlock { before: Even, qkv: Linear, gather: Linear, then: Even, up: Linear, down: Linear }

struct Ear { enter: Linear, first: Even, blocks: Vec<EarBlock>, last: Even, turns: Turns, lower: Vec<f32>, mels: Vec<f32>, window: Vec<f32>, fourier: std::sync::Arc<dyn RealToComplex<f32>> }

const FFT: usize = 1024;
const EAR_HOP: usize = 240;
/// From 44,100 samples to 24,000: 80 for every 147, each from as many around it.
const FROM: usize = 147;
const TO: usize = 80;
const AROUND: usize = 12;

/// The weights with which 80 samples come out of 147 and those around them, as torchaudio's `resample` has them: a sinc under a Hann window.
fn lower() -> Vec<f32> {
    let base = 0.99 * TO as f64;
    (0..TO).flat_map(|i| (0..2 * AROUND + FROM).map(move |j| {
        let t = ((j as f64 - AROUND as f64) / FROM as f64 - i as f64 / TO as f64) * base;
        let t = t.clamp(-6.0, 6.0);
        let window = (t * std::f64::consts::PI / 12.0).cos().powi(2);
        let x = t * std::f64::consts::PI;
        ((if x == 0.0 { 1.0 } else { x.sin() / x }) * window * base / FROM as f64) as f32
    })).collect()
}

/// How much of every bin goes into every mel band, after Slaney: [bins, bands].
fn mel_filters() -> Vec<f32> {
    let step = 6.4f64.ln() / 27.0;
    let most = 15.0 + (12.0f64).ln() / step;
    let hertz = |k: usize| { let m = most * k as f64 / (MELS + 1) as f64; if m < 15.0 { m * 200.0 / 3.0 } else { 1000.0 * ((m - 15.0) * step).exp() } };
    (0..=FFT / 2).flat_map(|bin| (0..MELS).map(move |k| {
        let f = bin as f64 * EAR_RATE as f64 / FFT as f64;
        let (a, b, c) = (hertz(k), hertz(k + 1), hertz(k + 2));
        (((f - a) / (b - a)).min((c - f) / (c - b)).max(0.0) * 2.0 / (c - a)) as f32
    })).collect()
}

impl Ear {
    fn new(w: &Weights) -> Result<Self, Error> {
        let pitch = |pair: usize| std::f64::consts::PI * 112f64.powf(pair as f64 / 15.0);
        // Half of every head goes by the time, and half by the height.
        let turns = Turns::by(PLACES, |place, pair| {
            let along = |at: usize, all: usize| 2.0 * at as f64 / (all - 1) as f64 - 1.0;
            if pair < 16 { along(place / PATCHES, STEPS) * pitch(pair) } else { along(place % PATCHES, PATCHES) * pitch(pair - 16) }
        });
        Ok(Ear {
            enter: Linear::new(w, "patch_embedding", 64, WIDE, true)?, first: Even::new(w, "patch_norm")?,
            blocks: (0..EAR_DEPTH).map(|k| Ok(EarBlock {
                before: Even::new(w, &format!("blocks.{k}.attention_norm"))?, qkv: Linear::new(w, &format!("blocks.{k}.qkv"), WIDE, 3 * WIDE, true)?,
                gather: Linear::new(w, &format!("blocks.{k}.attention_out"), WIDE, WIDE, true)?, then: Even::new(w, &format!("blocks.{k}.feed_forward_norm"))?,
                up: Linear::new(w, &format!("blocks.{k}.feed_forward_in"), WIDE, 8 * WIDE, true)?, down: Linear::new(w, &format!("blocks.{k}.feed_forward_out"), 4 * WIDE, WIDE, true)?,
            })).collect::<Result<_, Error>>()?,
            last: Even::new(w, "norm")?, turns, lower: lower(), mels: mel_filters(),
            window: (0..FFT).map(|n| (0.5 - 0.5 * (std::f64::consts::TAU * n as f64 / FFT as f64).cos()) as f32).collect(),
            fourier: RealFftPlanner::new().plan_fft_forward(FFT),
        })
    }

    /// The sound in 128 bands, a hundred times a second.
    fn bands(&self, mix: &[f32]) -> Vec<f32> {
        let (left, right) = mix.split_at(WINDOW);
        let at = |k: usize| k.checked_sub(AROUND).filter(|k| *k < WINDOW).map_or(0.0, |k| 0.5 * (left[k] + right[k]));
        let middle: Vec<f32> = (0..WINDOW + 2 * AROUND + FROM).map(at).collect();
        let many = WINDOW / FROM * TO;
        let low: Vec<f32> = (0..many).map(|n| {
            let (turn, k) = (n / TO, n % TO);
            let weights = &self.lower[k * (2 * AROUND + FROM)..][..2 * AROUND + FROM];
            middle[turn * FROM..].iter().zip(weights).map(|(v, w)| v * w).sum()
        }).collect();
        // Beyond its ends the sound goes on as its mirror image.
        let (mut frame, mut bins, edge) = (vec![0.0; FFT], vec![Complex32::ZERO; FFT / 2 + 1], (FFT - EAR_HOP) / 2);
        let mut out = vec![0.0; many / EAR_HOP * MELS];
        for (t, out) in out.chunks_exact_mut(MELS).enumerate() {
            for (n, v) in frame.iter_mut().enumerate() {
                let at = (t * EAR_HOP + n).abs_diff(edge);
                *v = low[if at < many { at } else { 2 * (many - 1) - at }] * self.window[n];
            }
            self.fourier.process(&mut frame, &mut bins).expect("the buffers have the transform's size");
            for (bin, weights) in bins.iter().zip(self.mels.chunks_exact(MELS)) {
                let loud = (bin.norm_sqr() + 1e-9).sqrt();
                for (o, w) in out.iter_mut().zip(weights) { *o += loud * w; }
            }
            for v in out { *v = (v.max(1e-5).ln() + 4.089_994_8) / 2.024_227_8; }
        }
        out
    }

    /// What it notes in each of its layers: [layers, steps, numbers].
    fn listen(&self, mix: &[f32], rooms: &mut [Rooms], stop: &AtomicBool) -> Result<Vec<f32>, Error> {
        /// So many places are thought over at a time.
        const PIECE: usize = 100;
        let bands = self.bands(mix);
        let mut notes = Vec::with_capacity(LAYERS * STEPS * WIDE);
        // The eight patches of a step side by side, each in an eighth of its numbers.
        let mut note = |x: &[f32]| for step in x.chunks_exact(PATCHES * WIDE) { notes.extend(step.chunks_exact(8).map(|v| v.iter().sum::<f32>() / 8.0)); };
        let mut x = vec![0.0; PLACES * WIDE];
        together(rooms, x.chunks_exact_mut(WIDE).enumerate(), |(place, out), [room, _]| {
            let [patch, wide] = room.take([64, WIDE]);
            for (row, v) in patch.chunks_exact_mut(16).enumerate() { v.copy_from_slice(&bands[(4 * (place / PATCHES) + row) * MELS + 16 * (place % PATCHES)..][..16]); }
            self.enter.run(patch, wide);
            self.first.run(wide, out);
        });
        note(&x);
        let (mut qkv, mut heads) = (vec![0.0; PLACES * 3 * WIDE], vec![0.0; PLACES * WIDE]);
        for (k, block) in self.blocks.iter().enumerate() {
            on(stop)?;
            together(rooms, qkv.chunks_mut(PIECE * 3 * WIDE).zip(x.chunks(PIECE * WIDE)), |(qkv, x), [room, _]| {
                let [a] = room.take([x.len()]);
                block.before.run(x, a);
                block.qkv.run(a, qkv);
            });
            together(rooms, heads.chunks_exact_mut(PLACES * HEAD).enumerate(), |(h, out), [room, _]| look(&qkv, EAR_HEADS, h, PLACES, &self.turns, room, out));
            together(rooms, x.chunks_mut(PIECE * WIDE).enumerate(), |(n, x), [room, _]| {
                let many = x.len() / WIDE;
                let [a, out, wide] = room.take([x.len(), x.len(), 8 * x.len()]);
                for (t, a) in a.chunks_exact_mut(WIDE).enumerate() {
                    for (h, a) in a.chunks_exact_mut(HEAD).enumerate() { a.copy_from_slice(&heads[(h * PLACES + n * PIECE + t) * HEAD..][..HEAD]); }
                }
                block.gather.run(a, out);
                add(x, out);
                block.then.run(x, a);
                block.up.run(a, wide);
                // The first half says how much of the second goes on.
                for t in 0..many {
                    let (gate, value) = wide[t * 8 * WIDE..][..8 * WIDE].split_at_mut(4 * WIDE);
                    silu(gate);
                    for (g, v) in gate.iter_mut().zip(value.iter()) { *g *= v; }
                    wide.copy_within(t * 8 * WIDE..t * 8 * WIDE + 4 * WIDE, t * 4 * WIDE);
                }
                block.down.run(&wide[..many * 4 * WIDE], out);
                add(x, out);
            });
            if k + 1 == EAR_DEPTH { let was = x.clone(); self.last.run(&was, &mut x); }
            note(&x);
        }
        Ok(notes)
    }
}

// ---- The one that divides.

const BANDS: usize = 128;
/// What a band is at a moment: so many numbers.
const DIM: usize = 384;
const HEADS: usize = 6;
/// And what a bin is.
const THIN: usize = 128;
const THIN_HEADS: usize = 4;
const THIN_HEAD: usize = THIN / THIN_HEADS;
/// So many moments make a step of each layer.
const STRIDES: [usize; 8] = [1, 2, 4, 8, 8, 4, 2, 1];
/// What keeps silence from being divided by nothing.
const LEAST: f32 = 1e-24;

/// Every place with its eight neighbours, before and after, below and above.
struct Conv { weight: Vec<f32>, bias: Numbers, from: usize, to: usize }

impl Conv {
    fn new(w: &Weights, name: &str, from: usize, to: usize) -> Result<Self, Error> {
        let own = w.take(&format!("{name}.weight"), to * from * 9)?;
        // The neighbours one after the other, each with all its numbers.
        let weight = (0..to * from * 9).map(|k| own[(k / (9 * from) * from + k % from) * 9 + k / from % 9]).collect();
        Ok(Conv { weight, bias: w.take(&format!("{name}.bias"), to)?, from, to })
    }

    /// One moment of what comes out. `rows` are the one before, this one and the one after, as far as there are any.
    fn run(&self, rows: [Option<&[f32]>; 3], room: &mut Room, out: &mut [f32]) {
        let (wide, from) = (out.len() / self.to, self.from);
        let [near] = room.take([wide * 9 * from]);
        near.fill(0.0);
        for (k, row) in rows.iter().enumerate() {
            let Some(row) = row else { continue };
            for (place, near) in near.chunks_exact_mut(9 * from).enumerate() {
                let near = &mut near[3 * k * from..3 * (k + 1) * from];
                let (first, last) = (usize::from(place == 0), if place + 1 == wide { 2 } else { 3 });
                near[first * from..last * from].copy_from_slice(&row[(place + first - 1) * from..(place + last - 1) * from]);
            }
        }
        times_turned(out, Table::new(near, wide, 9 * from), Table::new(&self.weight, self.to, 9 * from), 1.0);
        for out in out.chunks_exact_mut(self.to) { add(out, &self.bias); }
    }
}

/// The rows of `x` before, at and after `t`.
fn around(x: &[f32], t: usize, size: usize) -> [Option<&[f32]>; 3] { [t.checked_sub(1), Some(t), Some(t + 1)].map(|t| t.and_then(|t| x.get(t * size..(t + 1) * size))) }

/// Each number of a place with its own in the moments around it.
struct Along { weight: Vec<f32>, bias: Numbers, around: usize, dim: usize }

impl Along {
    fn new(w: &Weights, name: &str, dim: usize, around: usize) -> Result<Self, Error> {
        let own = w.take(&format!("{name}.weight"), dim * around)?;
        Ok(Along { weight: (0..dim * around).map(|k| own[k % dim * around + k / dim]).collect(), bias: w.take(&format!("{name}.bias"), dim)?, around, dim })
    }

    /// What comes out at the moment `t` of `x`, where each moment is `step` numbers after the one before.
    fn at(&self, x: &[f32], t: usize, step: usize, out: &mut [f32]) {
        out.copy_from_slice(&self.bias);
        for (k, weight) in self.weight.chunks_exact(self.dim).enumerate() {
            let Some(row) = (t + k).checked_sub(self.around / 2).and_then(|t| x.get(t * step..t * step + self.dim)) else { continue };
            for ((o, v), w) in out.iter_mut().zip(row).zip(weight) { *o += v * w; }
        }
    }
}

/// The bins of a moment seen by the bands, or the bands by the bins: questions that are always the same.
struct Gaze { queries: Numbers, bias: Numbers, before: Norm, key_value: Linear, gather: Linear, then: Norm, up: Linear, down: Linear, asks: usize, keys: usize }

impl Gaze {
    fn new(w: &Weights, name: &str, asks: usize, keys: usize) -> Result<Self, Error> {
        Ok(Gaze {
            queries: w.take(&format!("{name}.queries"), asks * THIN)?, bias: w.take(&format!("{name}.bias"), THIN_HEADS * asks * keys)?,
            before: Norm::new(w, &format!("{name}.norm.weight"), THIN, 1e-6)?, key_value: Linear::new(w, &format!("{name}.key_value"), THIN, 2 * THIN, false)?,
            gather: Linear::new(w, &format!("{name}.out"), THIN, THIN, false)?, then: Norm::new(w, &format!("{name}.feed_forward_norm.weight"), THIN, 1e-6)?,
            up: Linear::new(w, &format!("{name}.feed_forward_in"), THIN, 4 * THIN, true)?, down: Linear::new(w, &format!("{name}.feed_forward_out"), 2 * THIN, THIN, true)?, asks, keys,
        })
    }

    fn run(&self, x: &[f32], room: &mut Room, out: &mut [f32]) {
        let (asks, keys) = (self.asks, self.keys);
        let [a, kv, scores, head, seen, wide] = room.take([(keys.max(asks)) * THIN, keys * 2 * THIN, asks * keys, asks * THIN_HEAD, asks * THIN, asks * 4 * THIN]);
        self.before.run(x, &mut a[..keys * THIN]);
        self.key_value.run(&a[..keys * THIN], kv);
        for h in 0..THIN_HEADS {
            let of = |at: usize| Table::spread(&kv[h * 2 * THIN_HEAD + at..], keys, THIN_HEAD, 2 * THIN);
            times_turned(scores, Table::new(&self.queries[h * asks * THIN_HEAD..][..asks * THIN_HEAD], asks, THIN_HEAD), of(0), 1.0 / (THIN_HEAD as f32).sqrt());
            for (row, bias) in scores.chunks_exact_mut(keys).zip(self.bias[h * asks * keys..].chunks_exact(keys)) {
                add(row, bias);
                shares(row);
            }
            times(head, Table::new(scores, asks, keys), of(THIN_HEAD));
            for (row, from) in seen.chunks_exact_mut(THIN).zip(head.chunks_exact(THIN_HEAD)) { row[h * THIN_HEAD..][..THIN_HEAD].copy_from_slice(from); }
        }
        self.gather.run(seen, out);
        let a = &mut a[..asks * THIN];
        self.then.run(out, a);
        self.up.run(a, wide);
        for row in 0..asks {
            let (value, gate) = wide[row * 4 * THIN..][..4 * THIN].split_at_mut(2 * THIN);
            silu(gate);
            for (v, g) in value.iter_mut().zip(gate.iter()) { *v *= g; }
            wide.copy_within(row * 4 * THIN..row * 4 * THIN + 2 * THIN, row * 2 * THIN);
        }
        self.down.run(&wide[..asks * 2 * THIN], a);
        add(out, a);
    }
}

/// What goes on around a place, through a gate.
struct Gated { before: Norm, enter: Linear, along: Along, then: Norm, leave: Linear }

struct Block { before: Norm, qkv: Linear, gates: Linear, gather: Linear, gain: Numbers, near: Option<Gated>, then: Norm, up: Linear, down: Linear, last: Norm }

impl Block {
    fn new(w: &Weights, name: &str, near: bool) -> Result<Self, Error> {
        let norm = |n: &str| Norm::new(w, &format!("{name}.{n}.weight"), DIM, LEAST);
        let linear = |n: &str, from, to, bias| Linear::new(w, &format!("{name}.{n}"), from, to, bias);
        let near = near.then(|| Ok::<_, Error>(Gated {
            before: norm("conv.norm_in")?, enter: linear("conv.proj_in", DIM, 2 * DIM, true)?, along: Along::new(w, &format!("{name}.conv.conv"), DIM, 9)?,
            then: norm("conv.norm_out")?, leave: linear("conv.proj_out", DIM, DIM, true)?,
        })).transpose()?;
        Ok(Block {
            before: norm("attention.norm")?, qkv: linear("attention.qkv", DIM, 3 * HEADS * HEAD, false)?, gates: linear("attention.gate", DIM, HEADS, true)?,
            gather: linear("attention.out", HEADS * HEAD, DIM, false)?, gain: w.take(&format!("{name}.attention.value_gain"), HEADS)?, near,
            then: norm("feed_forward.0")?, up: linear("feed_forward.1", DIM, 4 * DIM, true)?, down: linear("feed_forward.3", 4 * DIM, DIM, true)?, last: norm("norm")?,
        })
    }

    /// `x` holds rows of `long` places, one row after the other.
    fn run(&self, x: &mut [f32], long: usize, turns: &Turns, [room, looks]: &mut Rooms) {
        let places = x.len() / DIM;
        let [a, qkv, gates, heads, out, wide] = room.take([places * DIM, places * 3 * HEADS * HEAD, places * HEADS, places * HEADS * HEAD, places * DIM, places * 4 * DIM]);
        self.before.run(x, a);
        self.qkv.run(a, qkv);
        self.gates.run(a, gates);
        sigmoid(gates);
        attend(qkv, HEADS, long, turns, looks, heads);
        for (k, head) in heads.chunks_exact_mut(HEAD).enumerate() {
            let (place, h) = (k / HEADS, k % HEADS);
            let own = &qkv[place * 3 * HEADS * HEAD + (2 * HEADS + h) * HEAD..][..HEAD];
            for (v, own) in head.iter_mut().zip(own) { *v = (*v + self.gain[h] * own) * gates[k]; }
        }
        self.gather.run(heads, out);
        add(x, out);
        if let Some(near) = &self.near {
            near.before.run(x, a);
            let wide = &mut wide[..places * 2 * DIM];
            near.enter.run(a, wide);
            for (a, wide) in a.chunks_exact_mut(DIM).zip(wide.chunks_exact_mut(2 * DIM)) {
                let (value, gate) = wide.split_at_mut(DIM);
                sigmoid(gate);
                for ((a, v), g) in a.iter_mut().zip(value.iter()).zip(gate.iter()) { *a = v * g; }
            }
            for (row, out) in a.chunks_exact(long * DIM).zip(out.chunks_exact_mut(long * DIM)) {
                for (t, out) in out.chunks_exact_mut(DIM).enumerate() { near.along.at(row, t, DIM, out); }
            }
            near.then.run(out, a);
            silu(a);
            near.leave.run(a, out);
            add(x, out);
        }
        self.then.run(x, a);
        self.up.run(a, wide);
        gelu(wide);
        self.down.run(wide, out);
        add(x, out);
        for (x, out) in x.chunks_exact_mut(DIM).zip(out.chunks_exact_mut(DIM)) {
            self.last.row(x, out);
            x.copy_from_slice(out);
        }
    }
}

/// What the notes of the other network mean to one layer.
struct Reader { layers: Numbers, bias: Numbers, enter: Linear, leave: Linear, along: Along }

/// Two moments in one, and back.
struct Down { along: Along, leave: Linear, last: Norm }

struct Divider {
    enter: Conv, first: Norm, gaze: Gaze, widen: Conv, second: Norm,
    readers: Vec<Reader>, layers: Vec<[Block; 2]>, down: Vec<Down>, up: Vec<Linear>,
    narrow: Conv, back: Gaze, leave: Conv, turns: Turns,
}

impl Divider {
    fn new(w: &Weights) -> Result<Self, Error> {
        Ok(Divider {
            enter: Conv::new(w, "encoder.conv_in", 4, THIN)?, first: Norm::new(w, "encoder.norm_in.weight", THIN, 1e-6)?, gaze: Gaze::new(w, "encoder.attention", BANDS, BINS)?,
            widen: Conv::new(w, "encoder.conv_out", THIN, DIM)?, second: Norm::new(w, "encoder.norm_out.weight", DIM, 1e-6)?,
            readers: (0..=STRIDES.len()).map(|k| Ok(Reader {
                layers: w.take(&format!("adapters.{k}.layer_weight"), LAYERS * WIDE)?, bias: w.take(&format!("adapters.{k}.layer_bias"), WIDE)?,
                enter: Linear::new(w, &format!("adapters.{k}.proj_in"), WIDE, DIM, true)?, leave: Linear::new(w, &format!("adapters.{k}.proj_out"), DIM, DIM, true)?,
                along: Along::new(w, &format!("adapters.{k}.conv"), DIM, 3)?,
            })).collect::<Result<_, Error>>()?,
            layers: (0..STRIDES.len()).map(|k| Ok([Block::new(w, &format!("layers.{k}.time"), true)?, Block::new(w, &format!("layers.{k}.band"), false)?])).collect::<Result<_, Error>>()?,
            down: (0..3).map(|k| Ok(Down {
                along: Along::new(w, &format!("downsample.{k}.conv"), DIM, 5)?, leave: Linear::new(w, &format!("downsample.{k}.proj"), DIM, DIM, true)?,
                last: Norm::new(w, &format!("downsample.{k}.norm.weight"), DIM, LEAST)?,
            })).collect::<Result<_, Error>>()?,
            up: (0..3).map(|k| Linear::new(w, &format!("upsample.{k}.proj"), DIM, DIM, true)).collect::<Result<_, Error>>()?,
            narrow: Conv::new(w, "decoder.conv_in", DIM, THIN)?, back: Gaze::new(w, "decoder.attention", BINS, BANDS)?, leave: Conv::new(w, "decoder.conv_out", THIN, 4 * STEMS.len())?,
            turns: Turns::new(MOMENTS),
        })
    }

    /// What each layer reads in the notes: for every moment of its own that begins within the sound, something to add to all bands.
    fn read(&self, notes: &[f32], rooms: &mut [Rooms]) -> Vec<Vec<f32>> {
        const PIECE: usize = 40;
        let strides: Vec<usize> = std::iter::once(1).chain(STRIDES).collect();
        let heard = MOMENTS - 1;
        let mut meant: Vec<Vec<f32>> = strides.iter().map(|stride| vec![0.0; heard.div_ceil(*stride) * WIDE]).collect();
        let pieces: Mutex<Vec<(usize, Vec<Vec<f32>>)>> = Mutex::new(Vec::new());
        together(rooms, 0..heard / PIECE, |n, [room, _]| {
            let mut own: Vec<Vec<f32>> = strides.iter().map(|stride| vec![0.0; PIECE / stride * WIDE]).collect();
            let [v, flat] = room.take([WIDE, WIDE]);
            for t in 0..PIECE {
                // The steps of the ear lie elsewhere than the moments here: between two of them it is a little of both.
                let at = (((n * PIECE + t) * HOP) as f64 / 44_100.0 * EAR_RATE as f64 - (STEP - 1) as f64 / 2.0) / STEP as f64;
                let at = at.clamp(0.0, (STEPS - 1) as f64);
                let (before, part) = (at as usize, at.fract() as f32);
                let after = (before + 1).min(STEPS - 1);
                for layer in 0..LAYERS {
                    let of = |step: usize| &notes[(layer * STEPS + step) * WIDE..][..WIDE];
                    for ((v, a), b) in v.iter_mut().zip(of(before)).zip(of(after)) { *v = a + (b - a) * part; }
                    even(v, flat);
                    for ((own, stride), reader) in own.iter_mut().zip(&strides).zip(&self.readers) {
                        if t % stride > 0 { continue; }
                        let own = &mut own[t / stride * WIDE..][..WIDE];
                        for ((o, v), w) in own.iter_mut().zip(flat.iter()).zip(&reader.layers[layer * WIDE..]) { *o += v * w; }
                    }
                }
            }
            pieces.lock().expect("no thread has failed").push((n, own));
        });
        for (n, own) in pieces.into_inner().expect("no thread has failed") {
            for (meant, own) in meant.iter_mut().zip(own) { let long = own.len(); meant[n * long..][..long].copy_from_slice(&own); }
        }
        let mut read: Vec<Vec<f32>> = meant.iter().map(|m| vec![0.0; m.len() / WIDE * DIM]).collect();
        together(rooms, read.iter_mut().zip(&mut meant).zip(&self.readers), |((out, meant), reader), [room, _]| {
            for row in meant.chunks_exact_mut(WIDE) { add(row, &reader.bias); }
            let [a] = room.take([out.len()]);
            reader.enter.run(meant, a);
            gelu(a);
            let between = a.to_vec();
            reader.leave.run(&between, a);
            for (t, out) in out.chunks_exact_mut(DIM).enumerate() { reader.along.at(a, t, DIM, out); }
        });
        read
    }

    /// The spectrum of every part, side after side.
    fn divide(&self, sides: &[Vec<Complex32>; 2], notes: &[f32], rooms: &mut [Rooms], stop: &AtomicBool) -> Result<Vec<Complex32>, Error> {
        const ROW: usize = BANDS * DIM;
        const SMALL: usize = BANDS * THIN;
        let read = self.read(notes, rooms);
        let plain: Vec<f32> = (0..MOMENTS * BINS).flat_map(|k| [sides[0][k].re, sides[0][k].im, sides[1][k].re, sides[1][k].im]).collect();
        let mut small = vec![0.0; MOMENTS * SMALL];
        together(rooms, small.chunks_exact_mut(SMALL).enumerate(), |(t, out), [room, looks]| {
            let [a, b] = room.take([BINS * THIN, BINS * THIN]);
            self.enter.run(around(&plain, t, 4 * BINS), looks, a);
            self.first.run(a, b);
            self.gaze.run(b, looks, out);
        });
        on(stop)?;
        let mut x = vec![0.0; MOMENTS * ROW];
        together(rooms, x.chunks_exact_mut(ROW).enumerate(), |(t, out), [room, looks]| {
            let [a] = room.take([ROW]);
            self.widen.run(around(&small, t, SMALL), looks, a);
            self.second.run(a, out);
            if let Some(read) = read[0].get(t * DIM..(t + 1) * DIM) { for band in out.chunks_exact_mut(DIM) { add(band, read); } }
        });
        let (mut kept, mut stride, mut bands) = (Vec::new(), 1, vec![0.0; MOMENTS * ROW]);
        for ((layer, next), read) in self.layers.iter().zip(STRIDES).zip(&read[1..]) {
            on(stop)?;
            if next > stride {
                let down = &self.down[kept.len()];
                let mut half = vec![0.0; (x.len() / ROW).div_ceil(2) * ROW];
                together(rooms, half.chunks_exact_mut(ROW).enumerate(), |(t, out), [room, _]| {
                    let [a, b] = room.take([ROW, ROW]);
                    for (band, a) in a.chunks_exact_mut(DIM).enumerate() { down.along.at(&x[band * DIM..], 2 * t, ROW, a); }
                    down.leave.run(a, b);
                    down.last.run(b, out);
                    silu(out);
                });
                kept.push(std::mem::replace(&mut x, half));
            } else if next < stride {
                let mut whole = kept.pop().expect("what went down comes up");
                let up = &self.up[kept.len()];
                together(rooms, whole.chunks_exact_mut(ROW).enumerate(), |(t, out), [room, _]| {
                    let [a] = room.take([ROW]);
                    up.run(out, a);
                    let (now, after) = (t / 2, (t / 2 + 1).min(x.len() / ROW - 1));
                    let (now, after) = (&x[now * ROW..][..ROW], &x[after * ROW..][..ROW]);
                    if t % 2 == 0 { for ((o, a), v) in out.iter_mut().zip(a.iter()).zip(now) { *o = a + v; } }
                    else { for (((o, a), v), w) in out.iter_mut().zip(a.iter()).zip(now).zip(after) { *o = a + 0.5 * (v + w); } }
                });
                x = whole;
            }
            stride = next;
            let long = x.len() / ROW;
            let bands = &mut bands[..x.len()];
            together(rooms, bands.chunks_exact_mut(long * DIM).enumerate(), |(k, row), rooms| {
                for (t, v) in row.chunks_exact_mut(DIM).enumerate() { v.copy_from_slice(&x[t * ROW + k * DIM..][..DIM]); }
                layer[0].run(row, long, &self.turns, rooms);
            });
            together(rooms, x.chunks_exact_mut(ROW).enumerate(), |(t, row), rooms| {
                for (k, v) in row.chunks_exact_mut(DIM).enumerate() { v.copy_from_slice(&bands[(k * long + t) * DIM..][..DIM]); }
                layer[1].run(row, BANDS, &self.turns, rooms);
                if let Some(read) = read.get(t * DIM..(t + 1) * DIM) { for band in row.chunks_exact_mut(DIM) { add(band, read); } }
            });
        }
        on(stop)?;
        together(rooms, small.chunks_exact_mut(SMALL).enumerate(), |(t, out), [room, _]| self.narrow.run(around(&x, t, ROW), room, out));
        // The bins of a moment need those of its neighbours: a few moments at a time, with one more at each end.
        const PIECE: usize = 20;
        let parts = Mutex::new(vec![Complex32::ZERO; 2 * STEMS.len() * MOMENTS * BINS]);
        together(rooms, (0..MOMENTS).step_by(PIECE), |from, [room, looks]| {
            const FULL: usize = BINS * THIN;
            let to = (from + PIECE).min(MOMENTS);
            let (first, last) = (from.saturating_sub(1), (to + 1).min(MOMENTS));
            let many = 4 * STEMS.len();
            let [wide, out] = room.take([(last - first) * FULL, BINS * many]);
            for (t, wide) in (first..last).zip(wide.chunks_exact_mut(FULL)) { self.back.run(&small[t * SMALL..][..SMALL], looks, wide); }
            for t in from..to {
                self.leave.run(around(wide, t - first, FULL), looks, out);
                let mut parts = parts.lock().expect("no thread has failed");
                for (bin, mask) in out.chunks_exact(many).enumerate() {
                    for part in 0..2 * STEMS.len() { parts[(part * MOMENTS + t) * BINS + bin] = sides[part % 2][t * BINS + bin] * Complex32::new(mask[part], mask[2 * STEMS.len() + part]); }
                }
            }
        });
        Ok(parts.into_inner().expect("no thread has failed"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ear_hears_a_tone_where_it_is() {
        // 1,000 Hz is the 15th of Slaney's mels; the bands begin and end as the filters say.
        let filters = mel_filters();
        let bin = (1000.0 / (EAR_RATE as f32 / FFT as f32)).round() as usize;
        let loudest = (0..MELS).max_by(|a, b| filters[bin * MELS + a].total_cmp(&filters[bin * MELS + b])).unwrap();
        let most = 15.0 + 12f32.ln() / (6.4f32.ln() / 27.0);
        assert!((loudest as f32 + 1.0 - 15.0 / most * (MELS + 1) as f32).abs() < 1.0, "{loudest}");
        // Every 80 samples that come out of 147 are as loud as those: each row of weights makes one.
        for row in lower().chunks_exact(2 * AROUND + FROM) { assert!((row.iter().sum::<f32>() - 1.0).abs() < 2e-3, "{}", row.iter().sum::<f32>()); }
    }

    #[test]
    fn neighbours_end_where_the_picture_ends() {
        // Nine ones add up a place and those around it.
        let path = std::env::temp_dir().join(format!("aquila-conv-{}", std::process::id()));
        std::fs::write(&path, [vec![1.0f32; 9], vec![0.5]].concat().iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
        let conv = Conv::new(&Weights::open(&path, "c.weight 0 9\nc.bias 36 1").unwrap(), "c", 1, 1).unwrap();
        let x: Vec<f32> = (1..=12).map(|v| v as f32).collect();
        let mut out = vec![0.0; 4];
        for (t, truth) in [(0, [14.5, 24.5, 30.5, 22.5]), (1, [33.5, 54.5, 63.5, 45.5])] {
            conv.run(around(&x, t, 4), &mut Room::default(), &mut out);
            assert_eq!(out, truth);
        }
        std::fs::remove_file(path).unwrap();
    }
}
