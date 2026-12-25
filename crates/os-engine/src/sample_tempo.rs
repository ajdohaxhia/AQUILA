// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

/// Finds a tempo beside an explicit BPM label in a sample filename.
pub fn tagged_tempo(path: &str) -> Option<f64> {
    let name = std::path::Path::new(path)
        .file_stem()?
        .to_str()?
        .to_lowercase();
    let separator = |c: char| c.is_whitespace() || c == '_' || c == '-';
    let digit = |c: &char| c.is_ascii_digit() || *c == '.';
    let parse = |text: &str| {
        text.parse::<f64>()
            .ok()
            .filter(|bpm| (40.0..=300.0).contains(bpm))
    };
    name.match_indices("bpm").find_map(|(at, _)| {
        let before = name[..at].trim_end_matches(separator);
        let first = before
            .char_indices()
            .rev()
            .take_while(|(_, c)| digit(c))
            .last()
            .map_or(before.len(), |(i, _)| i);
        let after: String = name[at + 3..]
            .trim_start_matches(separator)
            .chars()
            .take_while(digit)
            .collect();
        parse(&before[first..]).or_else(|| parse(&after))
    })
}

/// Positive energy changes at 200 Hz, normalized periodicity over whole-loop beat-count
/// candidates. Audio is read independently of the clip's current stretched screen length.
pub fn detected_beats(sample: &crate::Sample, near: f64) -> Option<(f64, f64)> {
    let rate = sample.rate.max(1) as usize;
    let hop = (rate / 200).max(1);
    let n = sample.frames();
    let secs = n as f64 / rate as f64;
    if secs < 0.4 {
        return None;
    }
    if secs > 16. {
        // Measure local pulse rather than assuming a whole song contains an exact number of bars.
        let mut votes = Vec::new();
        for fraction in [0.15, 0.45, 0.75] {
            let start = ((n - rate * 12) as f64 * fraction) as usize;
            let mut env = Vec::new();
            let mut prev = 0.0f64;
            for i in (start..start + rate * 12 - hop).step_by(hop) {
                let energy = (i..i + hop)
                    .step_by(4)
                    .map(|j| f64::from(sample.left[j]).powi(2) + f64::from(sample.right[j]).powi(2))
                    .sum::<f64>()
                    .sqrt();
                env.push((energy - prev).max(0.));
                prev = energy;
            }
            // Spread one transient over nearby bins so fractional lags do not artificially favor half-time.
            let env: Vec<f64> = env
                .windows(5)
                .map(|w| w[0] + 2. * w[1] + 3. * w[2] + 2. * w[3] + w[4])
                .collect();
            let hz = rate as f64 / hop as f64;
            let corr = |lag: usize| {
                let (mut ab, mut aa, mut bb) = (0., 0., 0.);
                for (&a, &b) in env.iter().zip(env.iter().skip(lag)) {
                    ab += a * b;
                    aa += a * a;
                    bb += b * b;
                }
                ab / (aa * bb).sqrt().max(1e-12)
            };
            let mut best = (0., 0.);
            for lag in (hz * 60. / 210.) as usize..=(hz * 60. / 55.) as usize {
                if lag < 2 {
                    continue;
                }
                let (left, mid, right) = (corr(lag - 1), corr(lag), corr(lag + 1));
                if mid < 0.26 || mid < left || mid < right {
                    continue;
                }
                let adjustment =
                    (0.5 * (right - left) / (2. * mid - left - right).max(1e-9)).clamp(-0.5, 0.5);
                let bpm = 60. * hz / (lag as f64 + adjustment);
                let score = mid - 0.08 * (bpm / near.clamp(55., 210.)).log2().abs();
                if score > best.1 {
                    best = (bpm, score);
                }
            }
            if best.1 > 0.2 {
                votes.push(best);
            }
        }
        let best = votes
            .iter()
            .map(|&(b, _)| {
                let matching: Vec<_> = votes.iter().filter(|(v, _)| (v - b).abs() < 1.8).collect();
                let weight = matching.iter().map(|v| v.1).sum::<f64>();
                (
                    matching.iter().map(|v| v.0 * v.1).sum::<f64>() / weight,
                    weight,
                    matching.len(),
                )
            })
            .filter(|v| v.2 >= 2)
            .max_by(|a, b| a.1.total_cmp(&b.1))?;
        return Some((secs * best.0 / 60., best.0));
    }
    let mut env = Vec::new();
    let mut prev = 0.0f64;
    for start in (0..n).step_by(hop) {
        let end = (start + hop).min(n);
        let e = (start..end)
            .map(|i| {
                let l = sample.left[i] as f64;
                let r = sample.right[i] as f64;
                l * l + r * r
            })
            .sum::<f64>()
            / (end - start) as f64;
        let e = e.sqrt();
        env.push((e - prev).max(0.0));
        prev = e;
    }
    let energy = env.iter().map(|v| v * v).sum::<f64>();
    if energy < 1e-8 {
        return None;
    }
    let mut best = None;
    for beats in 1..=256 {
        let beats = beats as f64;
        let bpm = 60.0 * beats / secs;
        if !(70.0..=180.0).contains(&bpm) {
            continue;
        }
        let lag = env.len() as f64 / beats;
        let corr = |lag: f64| {
            let mut sum = 0.0;
            for (i, a) in env.iter().enumerate() {
                let j = (i as f64 + lag) % env.len() as f64;
                let lo = j.floor() as usize;
                let f = j - lo as f64;
                sum += a * (env[lo] * (1.0 - f) + env[(lo + 1) % env.len()] * f);
            }
            sum / energy
        };
        let c = (-2..=2)
            .map(|d| corr(lag + d as f64 * 0.5))
            .fold(0.0f64, f64::max);
        let score = c
            - 0.08 * (bpm / near.clamp(70.0, 180.0)).log2().abs()
            - if (beats as u32) % 4 != 0 { 0.04 } else { 0.0 };
        if c > 0.25 && best.is_none_or(|(_, _, s)| score > s) {
            best = Some((beats, bpm, score));
        }
    }
    best.map(|(beats, bpm, _)| (beats, bpm))
}
