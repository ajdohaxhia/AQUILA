// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! What is in a recording that nobody has named: a voice, drums, a bass, a guitar or a piano. The network that takes songs apart listens to
//! its two loudest stretches. They have to agree, and one thing has to be nearly all that sounds: what is mixed stays without a name.

use std::{path::Path, sync::atomic::AtomicBool};

use os_engine::Sample;

use crate::{model_file::check, stem_engine};

/// A stretch of an audio file, in milliseconds.
#[derive(Clone, Debug)]
pub(crate) struct Stretch {
    pub path: String,
    pub start_ms: f64,
    pub end_ms: f64,
}

/// The role of each, or nothing; `said` hears what is going on.
pub(crate) fn detect(inputs: &[Stretch], download: bool, stop: &AtomicBool, mut said: impl FnMut(String)) -> Result<Vec<String>, String> {
    let sounds = inputs.iter().map(|input| {
        check(stop)?;
        Ok(os_engine::sample::load_shared(Path::new(&input.path)).map_or_else(|_| Vec::new(), |s| loudest(&s, input.start_ms, input.end_ms)))
    }).collect::<Result<Vec<_>, String>>()?;
    let roles = stem_engine::recognize(&sounds, download, stop, |progress| {
        if let Some((words, (done, all))) = progress.told() { said(format!("{words} {} / {} MB", done / 1_000_000, all.div_ceil(1_000_000))); }
    })?;
    Ok(roles.into_iter().map(String::from).collect())
}

/// The strongest four seconds in each half of a long stretch: quiet first bars must not hide what comes later.
fn loudest(sample: &Sample, start_ms: f64, end_ms: f64) -> Vec<Sample> {
    let frame = |ms: f64| (((ms / 1000.0) * f64::from(sample.rate)) as usize).min(sample.frames());
    let (start, end, long) = (frame(start_ms), frame(end_ms), sample.rate as usize * 4);
    if end <= start || long == 0 { return Vec::new(); }
    let middle = if end - start >= 2 * long { start + (end - start) / 2 } else { end };
    let energy = |from: usize, to: usize| (from..to).step_by(16).map(|k| sample.left[k].powi(2) + sample.right[k].powi(2)).sum::<f32>() * 16.0 / (to - from) as f32;
    [(start, middle), (middle, end)].into_iter().filter(|(a, b)| b > a).filter_map(|(a, b)| {
        let (loud, from, to) = (a..b).step_by(long / 2).map(|from| (from, (from + long).min(b)))
            .filter(|(from, to)| to - from >= (long / 4).min(b - a))
            .map(|(from, to)| (energy(from, to), from, to))
            .max_by(|a, b| a.0.total_cmp(&b.0))?;
        (loud > 1e-8).then(|| Sample { rate: sample.rate, left: sample.left[from..to].to_vec(), right: sample.right[from..to].to_vec() })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_loudest_of_each_half_is_listened_to() {
        let rate = 1000;
        let level = |second: usize| match second { 9..=12 => 0.5, 22..=25 => 0.8, _ => 0.01 };
        let side: Vec<f32> = (0..30 * rate).map(|k| if k % 2 == 0 { level(k / rate) } else { -level(k / rate) }).collect();
        let sample = Sample { rate: rate as u32, left: side.clone(), right: side };
        let found = loudest(&sample, 0.0, 30_000.0);
        assert_eq!(found.iter().map(Sample::frames).collect::<Vec<_>>(), [4 * rate, 4 * rate]);
        let loud = |s: &Sample| s.left.iter().map(|v| v.abs()).sum::<f32>() / s.frames() as f32;
        assert!(loud(&found[0]) > 0.3 && loud(&found[1]) > 0.5, "{} {}", loud(&found[0]), loud(&found[1]));
        assert_eq!(loudest(&sample, 0.0, 3_000.0).len(), 1, "a short one is one stretch");
        assert!(loudest(&sample, 5_000.0, 5_000.0).is_empty());
        let silent = Sample { rate: 1000, left: vec![0.0; 9000], right: vec![0.0; 9000] };
        assert!(loudest(&silent, 0.0, 9_000.0).is_empty());
    }
}
