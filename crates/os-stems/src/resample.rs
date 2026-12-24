// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Band-limited resampling to the network's rate and back, a stretch at a time.

use os_dsp::sinc_kernel::BlackmanSinc;

/// The sinc's zero crossings on either side of a frame.
const HALF: f64 = 32.0;

/// Resamples by the ratio of two rates. Between equal rates every frame is passed on as it is.
pub(crate) struct Resampler {
    /// Input frames per output frame: `step / per`, in lowest terms.
    step: u64,
    per: u64,
    /// The input frames an output frame is made from, and how many of them come before its own place.
    taps: usize,
    before: i64,
    /// The taps for each place an output frame can have between two input frames.
    kernel: Vec<f32>,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Self {
        let common = gcd(from, to);
        let (step, per) = (from / common, to / common);
        if step == per {
            return Resampler { step: 1, per: 1, taps: 1, before: 0, kernel: vec![1.0] };
        }
        let cut = (f64::from(to) / f64::from(from)).min(1.0);
        let half = HALF / cut;
        let reach = half.ceil();
        let taps = 2 * reach as usize;
        let kernel = (0..per)
            .flat_map(|place| {
                let first = 1.0 - reach - f64::from(place) / f64::from(per);
                BlackmanSinc::new(first, cut, half).take(taps).map(|w| w as f32)
            })
            .collect();
        Resampler { step: step.into(), per: per.into(), taps, before: reach as i64 - 1, kernel }
    }

    /// How many frames `input` frames become.
    pub fn frames(&self, input: usize) -> usize {
        (input as u64 * self.per).div_ceil(self.step) as usize
    }

    /// The first input frame output frame `n` is made from, and the taps from there on.
    fn taps(&self, n: usize) -> (i64, &[f32]) {
        let at = n as u64 * self.step;
        let place = (at % self.per) as usize;
        ((at / self.per) as i64 - self.before, &self.kernel[place * self.taps..][..self.taps])
    }

    /// Output frame `n` of `input`, which is silent beyond its ends.
    pub fn sample(&self, input: &[f32], n: usize) -> f32 {
        let (first, taps) = self.taps(n);
        let skip = (-first).max(0) as usize;
        let start = first.max(0) as usize;
        let end = ((first + taps.len() as i64).max(0) as usize).min(input.len());
        if skip >= taps.len() || start >= end {
            return 0.0;
        }
        dot(&input[start..end], &taps[skip..])
    }
}

/// Resamples audio that arrives in blocks, all its channels at once.
pub(crate) struct Stream {
    resampler: Resampler,
    /// The input still needed, for each channel, and the frame it starts at.
    held: Vec<Vec<f32>>,
    from: i64,
    /// The next output frame.
    next: usize,
}

impl Stream {
    pub fn new(from: u32, to: u32, channels: usize) -> Self {
        let resampler = Resampler::new(from, to);
        // Silence before the first frame.
        let held = vec![vec![0.0; resampler.before as usize]; channels];
        Stream { from: -resampler.before, resampler, held, next: 0 }
    }

    /// Takes the next block, channel after channel, and gives `out` each output frame that is ready before output frame
    /// `end`: its number and one sample for each channel. The last block is followed by silence.
    pub fn push(&mut self, block: &[f32], last: bool, end: usize, mut out: impl FnMut(usize, &[f32])) {
        let frames = block.len() / self.held.len();
        for (held, block) in self.held.iter_mut().zip(block.chunks_exact(frames.max(1))) {
            held.extend_from_slice(block);
            if last {
                held.resize(held.len() + self.resampler.taps, 0.0);
            }
        }
        let ready = self.from + self.held[0].len() as i64;
        let mut frame = vec![0.0; self.held.len()];
        while self.next < end {
            let (first, taps) = self.resampler.taps(self.next);
            if first + taps.len() as i64 > ready {
                break;
            }
            let start = (first - self.from) as usize;
            for (sample, held) in frame.iter_mut().zip(&self.held) {
                *sample = dot(&held[start..][..taps.len()], taps);
            }
            out(self.next, &frame);
            self.next += 1;
        }
        let used = (self.resampler.taps(self.next).0 - self.from).clamp(0, self.held[0].len() as i64) as usize;
        for held in &mut self.held {
            held.drain(..used);
        }
        self.from += used as i64;
    }
}

/// The sum of the products of `a` and `b`, over the shorter of the two, eight at a time.
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut lanes = [0f32; 8];
    let (mut x, mut y) = (a.chunks_exact(8), b.chunks_exact(8));
    for (x, y) in x.by_ref().zip(y.by_ref()) {
        for (lane, (x, y)) in lanes.iter_mut().zip(x.iter().zip(y)) {
            *lane += x * y;
        }
    }
    let whole = a.len().min(b.len()) / 8 * 8;
    lanes.iter().sum::<f32>() + a[whole..].iter().zip(&b[whole..]).map(|(x, y)| x * y).sum::<f32>()
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, frames: usize, hz: f64) -> Vec<f32> {
        (0..frames).map(|n| (std::f64::consts::TAU * hz * n as f64 / f64::from(rate)).sin() as f32 * 0.5).collect()
    }

    #[test]
    fn tones_keep_their_pitch_and_level() {
        for (from, to) in [(48_000, 44_100), (44_100, 48_000), (96_000, 44_100), (22_050, 44_100), (44_100, 22_050), (44_100, 44_100)] {
            let resampler = Resampler::new(from, to);
            for hz in [50.0, 1_000.0, 8_000.0] {
                let input = tone(from, from as usize / 2, hz);
                let expected = tone(to, resampler.frames(input.len()), hz);
                // Away from the ends, where the tone starts and stops.
                let worst = (2_000..expected.len() - 2_000)
                    .map(|n| (resampler.sample(&input, n) - expected[n]).abs())
                    .fold(0., f32::max);
                assert!(worst < 1e-4, "{hz} Hz from {from} to {to}: off by {worst}");
            }
        }
    }

    #[test]
    fn blocks_give_the_same_frames_as_the_whole() {
        for (from, to) in [(44_100, 48_000), (44_100, 96_000), (44_100, 22_050), (44_100, 44_100), (44_100, 11_025)] {
            let whole = Resampler::new(from, to);
            let input: Vec<f32> = (0..30_000).map(|n| ((n * n) as f32 * 0.37).sin()).collect();
            let end = whole.frames(input.len());
            for size in [1, 63, 4_096, 30_000] {
                let mut stream = Stream::new(from, to, 2);
                let mut got = Vec::new();
                let blocks = input.chunks(size).len();
                for (n, block) in input.chunks(size).enumerate() {
                    let both: Vec<f32> = block.iter().copied().chain(block.iter().map(|v| -v)).collect();
                    stream.push(&both, n + 1 == blocks, end, |n, frame| {
                        assert_eq!(n, got.len());
                        assert_eq!(frame[0], -frame[1]);
                        got.push(frame[0]);
                    });
                }
                assert_eq!(got.len(), end, "from {from} to {to} in blocks of {size}");
                for (n, v) in got.iter().enumerate() {
                    assert!((v - whole.sample(&input, n)).abs() < 1e-6, "frame {n} from {from} to {to}");
                }
            }
        }
    }
}
