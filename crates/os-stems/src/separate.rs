// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::sync::atomic::{AtomicBool, Ordering};

use crate::join::{Join, SEGMENT, Segment, segments};
use crate::resample::{Resampler, Stream};
use crate::{Error, RATE, Stem};

/// A stereo clip.
#[derive(Clone, Copy)]
pub struct Audio<'a> {
    pub rate: u32,
    pub left: &'a [f32],
    pub right: &'a [f32],
}

/// The network: it hears [`window`](Network::window) stereo frames and answers with as many for each stem.
pub trait Network {
    /// The stems, in the order of the answer.
    fn stems(&self) -> &[Stem];

    /// How many frames it hears at a time.
    fn window(&self) -> usize { SEGMENT }

    /// The stem that is what the others leave of the clip, whatever the network says of it.
    fn rest(&self) -> Stem { Stem::Other }

    /// Whether it wants every clip at the same level, or as loud as it is.
    fn levels(&self) -> bool { true }

    /// `mix` is the left channel, then the right one; `answer` is the same for one stem after the other. Answers
    /// [`Error::Cancelled`] if `stop` was set meanwhile.
    fn run(&mut self, mix: &[f32], answer: &mut [f32], stop: &AtomicBool) -> Result<(), Error>;
}

/// Below this level a clip counts as silent.
const SILENCE: f64 = 1e-8;
/// And below this one, next to the clip's own level, a stretch of it does: fifty decibels down.
const QUIET: f32 = 0.003;

/// Separates `clip`. `write` gets every stem of a finished stretch in turn, interleaved, at the clip's own rate and with
/// as many frames; `progress` hears how much is done, from 0 to 1.
///
/// The network's [`rest`](Network::rest) is the clip less the other stems, not its own answer for it, so the stems add up to the
/// clip to within the rounding of 32-bit samples.
pub fn separate(
    clip: Audio,
    network: &mut dyn Network,
    stop: &AtomicBool,
    mut progress: impl FnMut(f32),
    mut write: impl FnMut(Stem, &[f32]) -> std::io::Result<()>,
) -> Result<(), Error> {
    let frames = clip.left.len().min(clip.right.len());
    let clip = Audio { rate: clip.rate, left: &clip.left[..frames], right: &clip.right[..frames] };
    if frames == 0 || clip.rate == 0 {
        return Err(Error::Audio("The clip is empty"));
    }
    if clip.left.iter().chain(clip.right).any(|v| !v.is_finite()) {
        return Err(Error::Audio("The clip contains invalid audio values"));
    }
    let level = if network.levels() { Level::of(clip) } else { Level { mean: 0.0, spread: 1.0 } };
    let resampler = Resampler::new(clip.rate, RATE);
    let heard = resampler.frames(frames);

    let (stems, left) = (network.stems().to_vec(), network.rest());
    let whole = network.window();
    let mut mix = vec![0.0; 2 * whole];
    let mut answer = vec![0.0; stems.len() * 2 * whole];
    let mut join = Join::default();
    let mut joined = Vec::new();
    let mut back = Stream::new(RATE, clip.rate, stems.len() * 2);
    let mut finished = vec![Vec::new(); stems.len()];

    let count = segments(heard, whole).len();
    for (n, segment) in segments(heard, whole).enumerate() {
        if stop.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        if level.spread > SILENCE {
            hear(clip, &resampler, heard, level, segment, &mut mix);
            // Where nothing sounds there is nothing to divide.
            if mix.iter().any(|v| v.abs() > QUIET) { network.run(&mix, &mut answer, stop)?; } else { answer.fill(0.0); }
        }
        join.add(segment, &answer, &mut joined);
        back.push(&joined, n + 1 == count, frames, |at, answers| {
            for side in 0..2 {
                let whole = if side == 0 { clip.left[at] } else { clip.right[at] };
                let mut rest = f64::from(whole);
                for (k, stem) in stems.iter().enumerate() {
                    let v = answers[2 * k + side] * level.spread as f32;
                    if *stem != left {
                        rest -= f64::from(v);
                    }
                    finished[k].push(v);
                }
                for (k, _) in stems.iter().enumerate().filter(|(_, s)| **s == left) {
                    *finished[k].last_mut().expect("just pushed") = rest as f32;
                }
            }
        });
        for (stem, audio) in stems.iter().zip(&mut finished) {
            if audio.iter().any(|v| !v.is_finite()) {
                return Err(Error::Model("it answered with invalid audio".into()));
            }
            write(*stem, audio).map_err(|e| Error::Write(e.to_string()))?;
            audio.clear();
        }
        progress((n + 1) as f32 / count as f32);
    }
    Ok(())
}

/// The clip's mean and how far its samples spread around it: the network hears every clip at the same level.
#[derive(Clone, Copy)]
struct Level {
    mean: f64,
    spread: f64,
}

impl Level {
    fn of(clip: Audio) -> Self {
        let samples = || clip.left.iter().chain(clip.right).map(|&v| f64::from(v));
        let count = (clip.left.len() * 2) as f64;
        let mean = samples().sum::<f64>() / count;
        let spread = (samples().map(|v| (v - mean).powi(2)).sum::<f64>() / count).sqrt();
        Level { mean, spread }
    }
}

/// Puts what the network hears for `segment` in `mix`: `heard` is the clip's length at the network's rate, beyond which
/// there is silence.
fn hear(clip: Audio, resampler: &Resampler, heard: usize, level: Level, segment: Segment, mix: &mut [f32]) {
    let (mean, gain) = (level.mean as f32, (1.0 / level.spread) as f32);
    for (input, out) in [clip.left, clip.right].into_iter().zip(mix.chunks_exact_mut(segment.whole)) {
        for (n, v) in out.iter_mut().enumerate() {
            *v = match (segment.first + n).checked_sub(segment.lead) {
                Some(at) if at < heard => (resampler.sample(input, at) - mean) * gain,
                _ => 0.0,
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::STRIDE;

    const FOUR: [Stem; 4] = [Stem::Drums, Stem::Bass, Stem::Other, Stem::Vocals];
    const SIX: [Stem; 6] = [Stem::Drums, Stem::Bass, Stem::Other, Stem::Vocals, Stem::Guitar, Stem::Piano];

    /// Answers with a share of what it hears for each stem, and claims nothing sensible for "other".
    struct Shares<'a> {
        stems: &'a [Stem],
        runs: usize,
        stop_in: Option<usize>,
    }

    impl<'a> Shares<'a> {
        fn new(stems: &'a [Stem]) -> Self {
            Shares { stems, runs: 0, stop_in: None }
        }
    }

    fn share(stem: Stem) -> f32 {
        match stem {
            Stem::Vocals => 0.4,
            Stem::Drums => 0.25,
            Stem::Bass => -0.1,
            Stem::Other => 9.0,
            Stem::Guitar => 0.05,
            Stem::Piano => 0.3,
            Stem::Lead | Stem::Backing => 0.0,
        }
    }

    impl Network for Shares<'_> {
        fn stems(&self) -> &[Stem] {
            self.stems
        }

        fn run(&mut self, mix: &[f32], answer: &mut [f32], stop: &AtomicBool) -> Result<(), Error> {
            self.runs += 1;
            if self.stop_in == Some(self.runs) {
                stop.store(true, Ordering::Relaxed);
                return Err(Error::Cancelled);
            }
            for (stem, out) in self.stems.iter().zip(answer.chunks_exact_mut(mix.len())) {
                out.iter_mut().zip(mix).for_each(|(o, m)| *o = m * share(*stem));
            }
            Ok(())
        }
    }

    /// Noise under a slow swell, different on the two sides, with a DC offset.
    fn noise(frames: usize) -> (Vec<f32>, Vec<f32>) {
        let mut seed = 1u32;
        let mut next = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1 << 23) as f32 - 1.0
        };
        (0..frames).map(|n| {
            let swell = 0.3 + 0.25 * (n as f32 / 9_000.0).sin();
            (next() * swell + 0.01, next() * swell + 0.01)
        }).unzip()
    }

    fn run(clip: Audio, network: &mut Shares) -> Result<Vec<(Stem, Vec<f32>)>, Error> {
        let mut out: Vec<(Stem, Vec<f32>)> = network.stems.iter().map(|s| (*s, Vec::new())).collect();
        separate(clip, network, &AtomicBool::new(false), |_| {}, |stem, audio| {
            out.iter_mut().find(|(s, _)| *s == stem).unwrap().1.extend_from_slice(audio);
            Ok(())
        })?;
        Ok(out)
    }

    #[test]
    fn stems_line_up_with_the_clip_and_add_up_to_it() {
        for (stems, rate, frames) in [
            (&FOUR[..], 44_100, 1), (&FOUR, 44_100, 1_000), (&FOUR, 44_100, SEGMENT), (&SIX, 44_100, 2 * STRIDE + 5_000),
            (&SIX, 48_000, STRIDE + 50_000), (&FOUR, 96_000, 700_000), (&FOUR, 22_050, 200_000), (&SIX, 8_000, 30_000),
        ] {
            let (left, right) = noise(frames);
            let clip = Audio { rate, left: &left, right: &right };
            let out = run(clip, &mut Shares::new(stems)).unwrap();
            let mean = Level::of(clip).mean as f32;
            let mut worst = 0f32;
            for n in 0..frames {
                for (side, input) in [&left, &right].into_iter().enumerate() {
                    let sum: f64 = out.iter().map(|(_, audio)| f64::from(audio[2 * n + side])).sum();
                    worst = worst.max((sum - f64::from(input[n])).abs() as f32);
                }
            }
            assert!(worst < 1e-6, "{rate} Hz, {frames} frames: off by {worst}");
            for (stem, audio) in &out {
                assert_eq!(audio.len(), 2 * frames, "{stem:?} at {rate} Hz");
                if rate == RATE && *stem != Stem::Other {
                    // The network's share of the clip, frame for frame: nothing slipped in cutting and joining.
                    let slip = audio.iter().enumerate()
                        .map(|(i, v)| {
                            let input = if i % 2 == 0 { left[i / 2] } else { right[i / 2] };
                            (v - (input - mean) * share(*stem)).abs()
                        })
                        .fold(0., f32::max);
                    assert!(slip < 1e-6, "{stem:?}, {frames} frames: off by {slip}");
                }
            }
        }
    }

    #[test]
    fn cancelling_stops_at_once_and_reports_it() {
        let (left, right) = noise(4 * STRIDE);
        let clip = Audio { rate: RATE, left: &left, right: &right };
        let mut network = Shares { stop_in: Some(2), ..Shares::new(&FOUR) };
        assert_eq!(run(clip, &mut network).unwrap_err(), Error::Cancelled);
        assert_eq!(network.runs, 2);

        let mut network = Shares::new(&FOUR);
        let stopped = AtomicBool::new(true);
        let result = separate(clip, &mut network, &stopped, |_| {}, |_, _| panic!("nothing is written"));
        assert_eq!(result, Err(Error::Cancelled));
        assert_eq!(network.runs, 0);
    }

    #[test]
    fn silent_one_sided_and_broken_clips() {
        let silent = vec![0.0; 10_000];
        let mut network = Shares::new(&FOUR);
        let out = run(Audio { rate: 48_000, left: &silent, right: &silent }, &mut network).unwrap();
        assert!(out.iter().all(|(_, audio)| audio.len() == 20_000 && audio.iter().all(|v| *v == 0.0)));
        assert_eq!(network.runs, 0, "silence needs no network");

        // Left and right cancel out in mono: still a clip to separate.
        let (left, _) = noise(10_000);
        let right: Vec<f32> = left.iter().map(|v| -v).collect();
        run(Audio { rate: RATE, left: &left, right: &right }, &mut network).unwrap();
        assert_eq!(network.runs, 1);

        assert!(matches!(run(Audio { rate: RATE, left: &[], right: &[] }, &mut network), Err(Error::Audio(_))));
        let broken = [0.0, f32::NAN];
        assert!(matches!(run(Audio { rate: RATE, left: &broken, right: &broken }, &mut network), Err(Error::Audio(_))));
    }

    #[test]
    fn a_full_disk_ends_the_job() {
        let (left, right) = noise(1_000);
        let clip = Audio { rate: RATE, left: &left, right: &right };
        let result = separate(clip, &mut Shares::new(&FOUR), &AtomicBool::new(false), |_| {}, |_, _| {
            Err(std::io::Error::other("disk full"))
        });
        assert_eq!(result, Err(Error::Write("disk full".into())));
    }
}
