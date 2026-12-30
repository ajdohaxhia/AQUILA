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

/// Finds a tempo in a loop filename: `(bpm, explicit_bpm_label)`.
/// Accepts explicit BPM tags (`86 BPM`, `90bpm`) and standalone tempo numbers (`92 D#m Chick Fila`),
/// while rejecting model/volume/unit numbers (`808`, `Vol 3`, `SP1200`, `SH-101`, `24bit`).
pub fn named_tempo(path: &str) -> Option<(f64, bool)> {
    if let Some(bpm) = tagged_tempo(path) {
        return Some((bpm, true));
    }
    let stem = std::path::Path::new(path).file_stem()?.to_str()?;
    let tokens: Vec<String> = stem
        .split(|c: char| c.is_whitespace() || matches!(c, '_' | '-' | '(' | ')' | '[' | ']' | ',' | ';' | ':'))
        .filter(|t| !t.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    const PREFIXES: &[&str] = &[
        "vol", "volume", "pt", "part", "no", "num", "tk", "take", "track", "trk",
        "kit", "pack", "ch", "sp", "tr", "mpc", "mk", "sh", "jv", "dx", "jx",
        "juno", "tb", "cr", "v", "bar", "bars", "beats", "key", "ep", "op",
    ];
    const SUFFIXES: &[&str] = &[
        "bit", "hz", "khz", "db", "ms", "k", "s", "sec", "secs", "bar", "bars",
    ];
    tokens.iter().enumerate().find_map(|(i, tok)| {
        if !tok.chars().all(|c| c.is_ascii_digit() || c == '.') || tok.chars().all(|c| c == '.') {
            return None;
        }
        if i > 0 && PREFIXES.contains(&tokens[i - 1].as_str()) {
            return None;
        }
        if tokens.get(i + 1).is_some_and(|next| SUFFIXES.contains(&next.as_str())) {
            return None;
        }
        let bpm = tok.parse::<f64>().ok()?;
        (bpm.is_finite() && (50.0..=220.0).contains(&bpm)).then_some((bpm, false))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_tempo_parses_loop_names_and_rejects_non_tempo_numbers() {
        for (name, want) in [
            ("92 D#m Chick Fila.wav", Some((92.0, false))),
            ("86 BPM D# Maj.wav", Some((86.0, true))),
            ("90bpm_Cmin.wav", Some((90.0, true))),
            ("Synth 87 F# minor.wav", Some((87.0, false))),
            ("Beat_140_Gmin.wav", Some((140.0, false))),
            ("Top Loop 2 - 126 BPM.wav", Some((126.0, true))),
            ("808_Kick.wav", None),
            ("Loop Vol 3.wav", None),
            ("SP1200 Beat.wav", None),
            ("SP-1200 Beat.wav", None),
            ("TR-808 Hat.wav", None),
            ("SH-101 Bass.wav", None),
            ("Drum Kit Vol 90.wav", None),
            ("Track 92.wav", None),
            ("Pad 24bit 48kHz.wav", None),
        ] {
            assert_eq!(named_tempo(name), want, "{name}");
        }
        assert_eq!(tagged_tempo("Top Loop 126.wav"), None);
    }
}
