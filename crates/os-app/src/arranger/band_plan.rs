// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! One shared plan per request. Boundaries are absolute ticks, including pickups.
use super::*;

pub(super) struct Part {
    pub lines: Vec<u32>,
    pub name: String,
    pub energy: i8,
    pub groove: Option<String>,
    pub steady_bar: Option<u8>,
}

fn choose(
    lines: &[u32],
    accents: &[u32],
    energy: i8,
    genre: usize,
    bpm: u16,
    meter: &str,
    single: bool,
) -> Option<(String, u8)> {
    let mut pulse = [0u32; 16];
    for pair in lines.windows(2) {
        let start = accents.partition_point(|&t| t < pair[0]);
        for &t in accents[start..].iter().take_while(|&&t| t < pair[1]) {
            pulse[rhythm_match::step(t - pair[0], pair[1] - pair[0], 16)] += 1;
        }
    }
    let peak = *pulse.iter().max()?;
    if peak == 0 {
        return None;
    }
    let families: &[&str] = match genre {
        0 => &["folk", "country", "pop", "rock", "soul"],
        1 => &["pop", "dance", "disco", "soul"],
        2 => &["rock", "punk"],
        3 => &["funk", "soul", "disco"],
        4 => &["hiphop", "hip-hop", "soul"],
        5 => &["house", "dance", "disco"],
        6 => &["techno", "dance"],
        _ => &["drum-and-bass", "drumandbass"],
    };
    let mut best = None;
    for g in performance::rhythm_library()
        .iter()
        .filter(|g| !g.is_fill && g.meter.replace('/', "-") == meter && !g.drums.is_empty())
    {
        if single {
            // Score actual, complete measures. A union of the hits in a fast fill
            // and three different bars can match a rhythm the drummer never played.
            let bars = g.drums.last()?[0] / 384 + 1;
            for index in 0..bars {
                let mut hits = 0u16;
                let mut kick = false;
                let mut snare = false;
                let mut hands = 0;
                let mut late = false;
                let mut count = 0i32;
                let mut busy = 0;
                let measure = performance::steady_measure(&g.drums, index, false);
                for [tick, key, velocity, _] in measure {
                    let step = rhythm_match::step(tick % 384, 384, 16);
                    match key {
                        35 | 36 => kick = true,
                        37..=40 if velocity > 42 => snare = true,
                        22 | 26 | 42 | 44 | 46 | 51 | 53 | 59 => hands += 1,
                        49 | 52 | 55 | 57 => continue,
                        41 | 43 | 45 | 47 | 48 | 50 => busy += 1,
                        _ => {}
                    }
                    if matches!(key, 35..=40) && velocity > 42 {
                        hits |= 1 << step;
                    }
                    count += 1;
                    late |= tick % 384 >= 260;
                }
                if !kick || !snare || hands < 3 || !late || hits == 0 || busy > 2 {
                    continue;
                }
                let matched: u32 = pulse
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| hits & (1 << i) != 0)
                    .map(|(_, n)| *n)
                    .sum();
                let similarity = 200 * matched / (pulse.iter().sum::<u32>() + hits.count_ones() * peak);
                let family = families.iter().any(|name| name.eq_ignore_ascii_case(&g.family));
                let score = similarity as i32 * 4 + if family { 38 } else { 0 }
                    - i32::from(g.bpm.abs_diff(bpm).min(90)) / 3
                    - (count - 15).abs() * 2
                    - busy * 8;
                if best.is_none_or(|(s, _, _)| score > s) {
                    best = Some((score, &g.id, index as u8));
                }
            }
            continue;
        }
        // The performance player cycles normalized 384-tick measures.
        let mut hits = 0u16;
        let mut density = 0;
        let mut kick = false;
        for &[t, k, ..] in g.drums.iter().take_while(|e| e[0] < 1536) {
            density += 1;
            if matches!(k, 35 | 36) {
                kick = true;
            }
            if matches!(k, 35..=38 | 40) {
                hits |= 1 << rhythm_match::step(t % 384, 384, 16);
            }
        }
        if !kick || hits == 0 {
            continue;
        }
        let bars = (1 + g.drums.last()?.first()? / 384).min(4);
        let matched: u32 = pulse
            .iter()
            .enumerate()
            .filter(|(i, _)| hits & (1 << i) != 0)
            .map(|(_, n)| *n)
            .sum();
        let similarity = 200 * matched / (pulse.iter().sum::<u32>() + hits.count_ones() * peak);
        let target = 15 + 5 * i32::from(energy);
        let score = similarity as i32
            + if families.iter().any(|name| name.eq_ignore_ascii_case(&g.family)) {
                38
            } else {
                0
            }
            - i32::from(g.bpm.abs_diff(bpm).min(90)) / 3
            - ((density / bars) as i32 - target).abs().min(20) * 2;
        if best.is_none_or(|(s, _, _)| score > s) {
            best = Some((score, &g.id, 0));
        }
    }
    best.map(|(_, id, index)| (id.clone(), index))
}

/// A standalone drummer follows one guide for the entire take. Section labels
/// and changes in intensity are for the multi-player arrangement planner.
pub(super) fn drummer(
    s: &State,
    clip: &Clip,
    guide: &guide::Guide,
    genre: usize,
    capacity: usize,
) -> Result<Vec<Part>, String> {
    let project = &s.project;
    let grid = meter::Grid::of(project);
    let mut lines = grid.lines(clip.position, clip.end(), project.bar_ticks().max(1));
    if lines.is_empty() || lines.len() > 512 || capacity == 0 {
        return Err("Use up to 512 bars and 64 parts per player.".into());
    }
    let arr = project.arrangement().ok_or("Missing arrangement")?;
    let signatures = project.marker_bars(&arr.markers);
    // Match the prevailing meter. Generation still follows every signature
    // change and keeps both ends of a trimmed guide at their exact ticks.
    let mut meters = std::collections::BTreeMap::new();
    for &at in &lines {
        let i = signatures.partition_point(|m| m.0 <= at);
        *meters.entry(signatures[i - 1].2).or_insert(0usize) += 1;
    }
    let ((num, den), _) = meters.into_iter().max_by_key(|&(_, count)| count).unwrap();
    lines.push(clip.end());
    let groove = choose(
        &lines,
        guide.accents_for(Some(clip.track)),
        0,
        genre,
        s.tempo as u16,
        &format!("{num}-{den}"),
        true,
    );
    let (groove, index) = groove.unwrap_or_else(|| (performance::starter(genre, "Verse"), 0));
    Ok(vec![Part {
        lines,
        name: "Drums".into(),
        energy: 0,
        groove: Some(groove),
        steady_bar: Some(index),
    }])
}

pub(super) fn plan(
    s: &State,
    clip: &Clip,
    guide: &guide::Guide,
    genre: usize,
    capacity: usize,
    drums: bool,
) -> Result<Vec<Part>, String> {
    let project = &s.project;
    let grid = meter::Grid::of(project);
    let bar = project.bar_ticks().max(1);
    let mut lines = grid.lines(clip.position, clip.end(), bar);
    if lines.is_empty() || lines.len() > 512 || capacity == 0 {
        return Err("Use up to 512 bars and 64 parts per player.".into());
    }
    let arr = project.arrangement().ok_or("Missing arrangement")?;
    let markers: std::collections::BTreeMap<_, _> = arr
        .markers
        .iter()
        .filter(|m| {
            m.kind == TimeMarker::PLAIN
                && !m.name.trim().is_empty()
                && (clip.position..clip.end()).contains(&m.position)
        })
        .map(|m| (m.position, m.name.trim().to_owned()))
        .collect();
    lines.extend(markers.keys().copied());
    lines.push(clip.end());
    lines.sort_unstable();
    lines.dedup();
    let n = lines.len() - 1;
    let mut cuts = vec![0, n];
    for (i, t) in lines.iter().enumerate().skip(1).take(n - 1) {
        if markers.contains_key(t) || grid.0.iter().any(|(a, _)| a == t) {
            cuts.push(i);
        }
    }
    if cuts.len() > capacity + 1 {
        return Err("Too many markers for the available Arranger sections.".into());
    }
    let envelope = guide
        .envelope
        .get(&clip.track)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut levels = Vec::new();
    let mut roots = Vec::new();
    for pair in lines.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let hits =
            guide.accents.partition_point(|&t| t < b) - guide.accents.partition_point(|&t| t < a);
        let mut sum = 0.;
        let mut count = 0;
        for &(_, _, v) in envelope.iter().filter(|&&(x, y, _)| x < b && y > a) {
            sum += v;
            count += 1;
        }
        // Pickups and truncated closing bars have fewer attacks even at constant intensity.
        let size = grid
            .advance(grid.floor(a, bar), 1, bar)
            .saturating_sub(grid.floor(a, bar));
        let density = (hits as f32 * size.max(1) as f32 / (b - a).max(1) as f32).min(16.);
        levels.push((density, sum / count.max(1) as f32));
        roots.push(
            guide
                .chords
                .iter()
                .rev()
                .find(|c| c.tick <= a)
                .map(|c| c.symbol.as_str()),
        );
    }
    let peak = levels
        .iter()
        .fold((1f32, 0.001f32), |(x, y), &(h, v)| (x.max(h), y.max(v)));
    let level: Vec<_> = levels
        .iter()
        .map(|&(h, v)| {
            if envelope.is_empty() {
                h / peak.0
            } else {
                0.4 * h / peak.0 + 0.6 * v / peak.1
            }
        })
        .collect();
    let avg = |a: usize, b: usize| level[a..b].iter().sum::<f32>() / (b - a).max(1) as f32;
    let mean = avg(0, n);
    // Prefer sustained contrasts and returning chord cycles over arbitrary bar counts.
    let mut suggestions = Vec::new();
    if n >= 6 && markers.is_empty() {
        for i in 2..=n - 2 {
            let contrast = (avg(i - 2, i) - avg(i, i + 2)).abs();
            let repeat = i >= 4
                && roots[i].is_some()
                && (0..=i - 4)
                    .any(|j| roots[j..j + 2] == roots[i..i + 2] && roots[j] != roots[j + 1]);
            if contrast >= 0.21 || repeat && i % 4 == 0 && (i % 8 == 0 || contrast > 0.1) {
                suggestions.push(((contrast * 100.) as u32 + if repeat { 9 } else { 0 }, i));
            }
        }
    }
    suggestions.sort_by_key(|&(score, i)| (std::cmp::Reverse(score), i));
    for (_, i) in suggestions {
        if cuts.len() > capacity {
            break;
        }
        if cuts
            .iter()
            .all(|&j| j.abs_diff(i) >= if i == 2 || n - i == 2 { 2 } else { 4 })
        {
            cuts.push(i);
        }
    }
    cuts.sort_unstable();
    while markers.is_empty() && cuts.len() <= capacity {
        let Some((i, pair)) = cuts
            .windows(2)
            .enumerate()
            .filter(|(_, p)| p[1] - p[0] > 8)
            .max_by_key(|(_, p)| p[1] - p[0])
        else {
            break;
        };
        let at = pair[0] + 8;
        cuts.insert(i + 1, at);
    }
    let signatures = project.marker_bars(&arr.markers);
    let mut parts = Vec::new();
    for cut in cuts.windows(2) {
        let (a, b) = (cut[0], cut[1]);
        let lift = avg(a, b) - mean;
        let name = markers.get(&lines[a]).cloned().unwrap_or_else(|| {
            let label = if a == 0 && b < n && b <= 4 {
                "Intro"
            } else if b == n && a > 0 && lift < -0.07 {
                "Outro"
            } else if lift > 0.09 {
                "Chorus"
            } else if lift < -0.14 {
                "Breakdown"
            } else if b < n && b - a <= 4 && avg(b, (b + 2).min(n)) > mean + 0.10 {
                "Pre-chorus"
            } else if a > n / 2 && b < n && !roots[..a].contains(&roots[a]) {
                "Bridge"
            } else {
                "Verse"
            };
            label.to_owned()
        });
        let lower = name.to_lowercase();
        let energy = if lower.contains("pre") && lower.contains("chorus") {
            0
        } else if ["chorus", "drop", "build"]
            .iter()
            .any(|k| lower.contains(k))
        {
            1
        } else if ["intro", "outro", "break"]
            .iter()
            .any(|k| lower.contains(k))
        {
            -1
        } else if lift > 0.12 {
            1
        } else if lift < -0.12 {
            -1
        } else {
            0
        };
        let (num, den) = signatures
            .iter()
            .rev()
            .find(|m| m.0 <= lines[a])
            .map_or((4, 4), |m| m.2);
        let groove = if drums {
            choose(
                &lines[a..=b],
                &guide.accents,
                energy,
                genre,
                s.tempo as u16,
                &format!("{num}-{den}"),
                false,
            )
        } else {
            None
        };
        parts.push(Part {
            lines: lines[a..=b].to_vec(),
            name,
            energy,
            groove: groove.map(|g| g.0),
            steady_bar: None,
        });
    }
    Ok(parts)
}
