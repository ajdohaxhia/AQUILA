// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The lead voice and the voices behind it: BS-RoFormer (Lu, Wang, Kong and Hung, 2023, after Phil Wang's implementation, MIT) with
//! anvuew's `karaoke_bs_roformer` weights (GPL-3.0, learned on becruily's data).
//!
//! AQUILA brings no weights. `assets/voices.map` says where each of them stands in the checkpoint that its author publishes, so what is
//! downloaded is the author's own file; `packaging/voices/map.py` makes the map.
//!
//! The network cuts the spectrum into 62 bands. Twelve times over, every band looks along the whole phrase, and every moment along all
//! the bands; then each band says how much of it is the lead.

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use realfft::num_complex::Complex32;

use crate::moments::{BINS, Moments, moments};
use crate::nn::{HEAD, Linear, Norm, Room, Turns, Weights, add, attend, gelu, sigmoid, tanh, threads, together};
use crate::{Error, Network, Stem};

/// It hears fourteen and a half seconds at a time: who sings in front only shows in a whole phrase. With five it leaves half of the lead
/// behind.
const WINDOW: usize = 640_000;
const HOP: usize = 512;
const MOMENTS: usize = moments(WINDOW, HOP);
const BANDS: usize = 62;
/// How many bins the bands have, from the lowest up.
const WIDTHS: [(usize, usize); 7] = [(24, 2), (12, 4), (8, 12), (8, 24), (8, 48), (1, 128), (1, 129)];
const DEPTH: usize = 12;
/// What a band is at a moment: so many numbers.
const DIM: usize = 256;
const HEADS: usize = 8;
/// So many moments look along the bands together.
const TOGETHER: usize = 24;

/// What keeps silence from being divided by nothing.
const LEAST: f32 = 1e-24;

/// Every place of a row looks at all the others, and thinks it over.
struct Transformer { before: Norm, qkv: Linear, gates: Linear, gather: Linear, then: Norm, up: Linear, down: Linear }

impl Transformer {
    fn new(w: &Weights, name: &str) -> Result<Self, Error> {
        let (a, f) = (format!("{name}.layers.0.0"), format!("{name}.layers.0.1.net"));
        Ok(Transformer {
            before: Norm::new(w, &format!("{a}.norm.gamma"), DIM, LEAST)?, qkv: Linear::new(w, &format!("{a}.to_qkv"), DIM, 3 * HEADS * HEAD, false)?,
            gates: Linear::new(w, &format!("{a}.to_gates"), DIM, HEADS, true)?, gather: Linear::new(w, &format!("{a}.to_out.0"), HEADS * HEAD, DIM, false)?,
            then: Norm::new(w, &format!("{f}.0.gamma"), DIM, LEAST)?, up: Linear::new(w, &format!("{f}.1"), DIM, 4 * DIM, true)?, down: Linear::new(w, &format!("{f}.4"), 4 * DIM, DIM, true)?,
        })
    }

    /// `x` holds rows of `long` places, one row after the other.
    fn run(&self, x: &mut [f32], long: usize, turns: &Turns, [room, looks]: &mut Rooms) {
        let places = x.len() / DIM;
        let [a, wide, gates, heads, out] = room.take([places * DIM, places * 3 * HEADS * HEAD, places * HEADS, places * HEADS * HEAD, places * DIM]);
        self.before.run(x, a);
        self.qkv.run(a, wide);
        self.gates.run(a, gates);
        sigmoid(gates);
        attend(wide, HEADS, long, turns, looks, heads);
        for (head, gate) in heads.chunks_exact_mut(HEAD).zip(gates.iter()) { for v in head { *v *= gate; } }
        self.gather.run(heads, out);
        add(x, out);
        self.then.run(x, a);
        let wide = &mut wide[..places * 4 * DIM];
        self.up.run(a, wide);
        gelu(wide);
        self.down.run(wide, out);
        add(x, out);
    }
}

/// One thread's: for what it does, and for what its places see in each other.
type Rooms = [Room; 2];

struct Voices {
    enter: Vec<(Norm, Linear)>,
    layers: Vec<[Transformer; 2]>,
    last: Norm,
    leave: Vec<(Linear, Linear)>,
    turns: [Turns; 2],
    moments: Moments,
    sides: [Vec<Complex32>; 2],
    /// What the network thinks, band after band, and moment after moment.
    bands: Vec<f32>,
    times: Vec<f32>,
    rooms: Vec<Rooms>,
}

/// Opens the network with the weights in the file at `checkpoint`, the author's as it is. It runs on `threads` threads, or on as many as
/// the computer has if those are fewer.
pub fn open(checkpoint: &Path, threads: usize) -> Result<Box<dyn Network>, Error> {
    Ok(Box::new(Voices::new(&Weights::open(checkpoint, include_str!("../assets/voices.map"))?, threads)?))
}

fn widths() -> impl Iterator<Item = usize> { WIDTHS.iter().flat_map(|&(many, bins)| std::iter::repeat_n(4 * bins, many)) }

impl Voices {
    fn new(w: &Weights, many: usize) -> Result<Self, Error> {
        let side = || vec![Complex32::ZERO; BINS * MOMENTS];
        Ok(Voices {
            enter: widths().enumerate().map(|(k, wide)| Ok((Norm::new(w, &format!("band_split.to_features.{k}.0.gamma"), wide, LEAST)?, Linear::new(w, &format!("band_split.to_features.{k}.1"), wide, DIM, true)?))).collect::<Result<_, Error>>()?,
            layers: (0..DEPTH).map(|d| Ok([Transformer::new(w, &format!("layers.{d}.0"))?, Transformer::new(w, &format!("layers.{d}.1"))?])).collect::<Result<_, Error>>()?,
            last: Norm::new(w, "final_norm.gamma", DIM, LEAST)?,
            leave: widths().enumerate().map(|(k, wide)| {
                let name = format!("mask_estimators.0.to_freqs.{k}.0");
                Ok((Linear::new(w, &format!("{name}.0"), DIM, 4 * DIM, true)?, Linear::new(w, &format!("{name}.2"), 4 * DIM, 2 * wide, true)?))
            }).collect::<Result<_, Error>>()?,
            turns: [Turns::new(MOMENTS), Turns::new(BANDS)], moments: Moments::new(WINDOW, HOP), sides: [side(), side()],
            bands: vec![0.0; BANDS * MOMENTS * DIM], times: vec![0.0; BANDS * MOMENTS * DIM], rooms: (0..threads(many)).map(|_| Rooms::default()).collect(),
        })
    }

    /// The spectrum of both sides becomes that of the lead.
    fn think(&mut self, stop: &AtomicBool) -> Result<(), Error> {
        const BAND: usize = MOMENTS * DIM;
        const MOMENT: usize = BANDS * DIM;
        let Voices { enter, layers, last, leave, turns, sides, bands, times, rooms, .. } = self;
        let starts: Vec<usize> = widths().scan(0, |at, w| { let was = *at; *at += w / 4; Some(was) }).collect();
        {
            let (sides, starts) = (&*sides, &starts);
            together(rooms, bands.chunks_exact_mut(BAND).enumerate(), |(k, out), [room, _]| {
                let (norm, linear) = &enter[k];
                let wide = linear.from;
                let [row, a] = room.take([wide, MOMENTS * wide]);
                for (t, a) in a.chunks_exact_mut(wide).enumerate() {
                    for (b, v) in row.chunks_exact_mut(4).enumerate() {
                        let at = t * BINS + starts[k] + b;
                        (v[0], v[1], v[2], v[3]) = (sides[0][at].re, sides[0][at].im, sides[1][at].re, sides[1][at].im);
                    }
                    norm.row(row, a);
                }
                linear.run(a, out);
            });
        }
        for [along, across] in layers {
            if stop.load(Ordering::Relaxed) { return Err(Error::Cancelled); }
            together(rooms, bands.chunks_exact_mut(BAND), |x, r| along.run(x, MOMENTS, &turns[0], r));
            let from = &*bands;
            together(rooms, times.chunks_mut(TOGETHER * MOMENT).enumerate(), |(n, x), r| {
                for (t, x) in x.chunks_exact_mut(MOMENT).enumerate() {
                    for (k, x) in x.chunks_exact_mut(DIM).enumerate() { x.copy_from_slice(&from[k * BAND + (n * TOGETHER + t) * DIM..][..DIM]); }
                }
                across.run(x, BANDS, &turns[1], r);
            });
            let from = &*times;
            together(rooms, bands.chunks_exact_mut(BAND).enumerate(), |(k, x), _| {
                for (t, x) in x.chunks_exact_mut(DIM).enumerate() { x.copy_from_slice(&from[t * MOMENT + k * DIM..][..DIM]); }
            });
        }
        let masks: Mutex<Vec<(usize, Vec<f32>)>> = Mutex::new(Vec::new());
        together(rooms, bands.chunks_exact(BAND).enumerate(), |(k, x), [room, _]| {
            let (first, second) = &leave[k];
            let [a, wide, out] = room.take([BAND, MOMENTS * 4 * DIM, MOMENTS * second.to]);
            last.run(x, a);
            first.run(a, wide);
            tanh(wide);
            second.run(wide, out);
            let half = second.to / 2;
            let mut mask = Vec::with_capacity(MOMENTS * half);
            for row in out.chunks_exact_mut(second.to) {
                let (say, gate) = row.split_at_mut(half);
                sigmoid(gate);
                mask.extend(say.iter().zip(gate.iter()).map(|(a, b)| a * b));
            }
            masks.lock().expect("no thread has failed").push((k, mask));
        });
        for (k, mask) in masks.into_inner().expect("no thread has failed") {
            let bins = leave[k].1.to / 8;
            for (t, row) in mask.chunks_exact(4 * bins).enumerate() {
                for (b, m) in row.chunks_exact(4).enumerate() {
                    let at = t * BINS + starts[k] + b;
                    sides[0][at] *= Complex32::new(m[0], m[1]);
                    sides[1][at] *= Complex32::new(m[2], m[3]);
                }
            }
        }
        Ok(())
    }
}

impl Network for Voices {
    fn stems(&self) -> &[Stem] { &[Stem::Lead, Stem::Backing] }

    fn window(&self) -> usize { WINDOW }

    /// The voices behind are what the lead leaves.
    fn rest(&self) -> Stem { Stem::Backing }

    fn run(&mut self, mix: &[f32], answer: &mut [f32], stop: &AtomicBool) -> Result<(), Error> {
        for (sound, bins) in mix.chunks_exact(WINDOW).zip(&mut self.sides) { self.moments.spectrum(sound, bins); }
        self.think(stop)?;
        let (lead, behind) = answer.split_at_mut(2 * WINDOW);
        for (bins, out) in self.sides.iter_mut().zip(lead.chunks_exact_mut(WINDOW)) { self.moments.sound(bins, out); }
        for ((b, l), m) in behind.iter_mut().zip(lead.iter()).zip(mix) { *b = m - l; }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_map_names_every_weight_and_a_file_that_is_too_short_is_refused() {
        assert_eq!((widths().count(), widths().sum::<usize>()), (BANDS, 4 * BINS));
        let end = include_str!("../assets/voices.map").lines().map(|l| { let p: Vec<usize> = l.split(' ').skip(1).map(|v| v.parse().unwrap()).collect(); p[0] + 4 * p[1] }).max().unwrap();
        // All zeros is a network that thinks nothing; one byte less is none.
        let path = std::env::temp_dir().join(format!("aquila-voices-{}", std::process::id()));
        let long = |bytes: usize| std::fs::File::create(&path).unwrap().set_len(bytes as u64).unwrap();
        long(end);
        assert!(open(&path, 1).is_ok());
        long(end - 1);
        assert!(matches!(open(&path, 1), Err(Error::Model(_))));
        std::fs::remove_file(path).unwrap();
    }
}
