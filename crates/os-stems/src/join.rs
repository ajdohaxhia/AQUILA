// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Cutting a clip into the segments the network hears and joining its answers, as Demucs' `apply_model` does.

/// The frames HTDemucs hears at a time: 7.8 seconds.
pub const SEGMENT: usize = 343_980;
/// From the start of one segment to the next. The rest of a segment, a quarter, overlaps the next one.
pub const STRIDE: usize = SEGMENT / 4 * 3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Segment {
    /// The first of the clip's frames this segment answers for, and how many there are.
    pub first: usize,
    pub len: usize,
    /// The frames the network hears before `first`. The last segment is shorter than the others: it sits in the middle
    /// of what the network hears, so that the network also hears the audio that leads up to it.
    pub lead: usize,
    /// How many of its frames no later segment changes.
    pub done: usize,
    /// The frames that the network hears in all.
    pub whole: usize,
}

/// From the start of one segment to the next, for a network that hears `whole` frames.
fn stride(whole: usize) -> usize { whole / 4 * 3 }

pub(crate) fn segments(frames: usize, whole: usize) -> impl ExactSizeIterator<Item = Segment> {
    (0..frames).step_by(stride(whole)).map(move |first| {
        let len = whole.min(frames - first);
        Segment { first, len, lead: (whole - len) / 2, done: stride(whole).min(len), whole }
    })
}

/// Joins the answers for consecutive segments. Demucs weighs each segment with a triangle, which over a quarter of
/// overlap comes to a straight fade from one segment into the next.
#[derive(Default)]
pub(crate) struct Join {
    /// What the last segment answered for the frames the next one also covers, channel after channel.
    tail: Vec<f32>,
}

impl Join {
    /// Joins `answer` (`segment.whole` frames for each channel, channel after channel) to what came before, and puts the
    /// frames that are now final in `done`, channel after channel.
    pub fn add(&mut self, segment: Segment, answer: &[f32], done: &mut Vec<f32>) {
        let channels = answer.len() / segment.whole;
        let overlap = self.tail.len() / channels;
        let mut tail = Vec::with_capacity(channels * (segment.len - segment.done));
        done.clear();
        for (channel, heard) in answer.chunks_exact(segment.whole).enumerate() {
            let heard = &heard[segment.lead..][..segment.len];
            let before = &self.tail[channel * overlap..][..overlap];
            done.extend(before.iter().zip(heard).enumerate().map(|(n, (&old, &new))| {
                let fade = (n + 1) as f32 / (segment.whole - stride(segment.whole) + 1) as f32;
                old + (new - old) * fade
            }));
            done.extend_from_slice(&heard[overlap..segment.done]);
            tail.extend_from_slice(&heard[segment.done..]);
        }
        self.tail = tail;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `apply_model` written out: every segment weighed with the triangle, added up and divided by the weights.
    fn demucs(frames: usize, answer: impl Fn(usize, usize) -> f32) -> Vec<f32> {
        let mut sum = vec![0f64; frames];
        let mut weights = vec![0f64; frames];
        for (n, offset) in (0..frames).step_by(STRIDE).enumerate() {
            let len = SEGMENT.min(frames - offset);
            for i in 0..len {
                let weight = (i + 1).min(SEGMENT - i) as f64;
                sum[offset + i] += weight * f64::from(answer(n, (SEGMENT - len) / 2 + i));
                weights[offset + i] += weight;
            }
        }
        sum.iter().zip(weights).map(|(s, w)| (s / w) as f32).collect()
    }

    #[test]
    fn segments_join_as_in_demucs() {
        const OVERLAP: usize = SEGMENT - STRIDE;
        for frames in [
            1, 2, 1001, OVERLAP, STRIDE - 1, STRIDE, STRIDE + 1, SEGMENT - 1, SEGMENT, SEGMENT + 1, 2 * STRIDE,
            2 * STRIDE + OVERLAP - 1, 3 * STRIDE + 7,
        ] {
            // Every segment and every place in it answers differently, so a wrong offset, trim or weight shows.
            let answer = |channel: usize, n: usize, i: usize| {
                ((i as f32) * 0.001 + n as f32 * 1.7 + channel as f32).sin()
            };
            let mut join = Join::default();
            let mut done = Vec::new();
            let mut joined = vec![Vec::new(); 2];
            for (n, segment) in segments(frames, SEGMENT).enumerate() {
                let heard: Vec<f32> = (0..2).flat_map(|c| (0..SEGMENT).map(move |i| answer(c, n, i))).collect();
                join.add(segment, &heard, &mut done);
                for (all, part) in joined.iter_mut().zip(done.chunks_exact(segment.done)) {
                    all.extend_from_slice(part);
                }
            }
            for (channel, got) in joined.iter().enumerate() {
                let expected = demucs(frames, |n, i| answer(channel, n, i));
                assert_eq!(got.len(), frames);
                let worst = got.iter().zip(&expected).map(|(a, b)| (a - b).abs()).fold(0., f32::max);
                assert!(worst < 1e-6, "{frames} frames: off by {worst}");
            }
        }
    }
}
