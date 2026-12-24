// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use os_model::Note;
use std::sync::OnceLock;

const PIECES: usize = 6;
pub(super) fn family(key: u16) -> usize {
    match midi::drum_piece(key) {
        36 => 0,
        38 => 1,
        42 | 46 => 2,
        41 | 45 | 48 => 3,
        49 => 4,
        51 => 5,
        _ => PIECES,
    }
}

struct Phrase {
    index: usize,
    name: &'static str,
    meter: (u8, u8),
    bars: Vec<Vec<(u32, u16)>>,
    ticks: u32,
    ppq: u16,
    fill: bool,
}
type Library = Vec<Phrase>;
static LIBRARY: OnceLock<Result<Library, String>> = OnceLock::new();

fn library() -> Result<&'static Library, String> {
    LIBRARY
        .get_or_init(|| {
            let mut phrases = Vec::new();
            midi::for_each_drum(|index, name, smf| {
                let events = || smf.tracks.iter().flat_map(|t| t.events.iter());
                let named_meter = name.split(' ').find_map(|word| {
                    let (n, d) = word
                        .trim_matches(|c: char| !c.is_ascii_digit() && c != '-')
                        .split_once('-')?;
                    let (n, d) = (n.parse::<u8>().ok()?, d.parse::<u8>().ok()?);
                    (n > 0 && n <= 16 && [2, 4, 8, 16].contains(&d)).then_some((n, d))
                });
                let meter = named_meter
                    .or_else(|| {
                        events().find_map(|e| match e.kind {
                            os_smf::Kind::TimeSignature {
                                numerator,
                                denominator,
                            } if numerator > 0 && denominator > 0 => Some((numerator, denominator)),
                            _ => None,
                        })
                    })
                    .unwrap_or((4, 4));
                let ticks =
                    (u32::from(smf.ppq) * 4 * u32::from(meter.0) / u32::from(meter.1)).max(1);
                let mut bars = Vec::<Vec<(u32, u16)>>::new();
                for e in events() {
                    if let os_smf::Kind::NoteOn { key, velocity, .. } = e.kind
                        && velocity > 0
                    {
                        let i = (e.tick / ticks) as usize;
                        if i >= 128 {
                            continue;
                        }
                        if bars.len() <= i {
                            bars.resize_with(i + 1, Vec::new);
                        }
                        bars[i].push((e.tick % ticks, u16::from(key)));
                    }
                }
                if !bars.is_empty() {
                    let fill = name
                        .split(|c: char| !c.is_ascii_alphabetic())
                        .any(|p| p.eq_ignore_ascii_case("fill") || p.eq_ignore_ascii_case("fills"));
                    phrases.push(Phrase {
                        index,
                        name,
                        meter,
                        bars,
                        ticks,
                        ppq: smf.ppq,
                        fill,
                    });
                }
            })?;
            Ok(phrases)
        })
        .as_ref()
        .map_err(Clone::clone)
}

#[derive(Clone, Copy)]
pub(super) struct Match {
    pub index: usize,
    pub name: &'static str,
    pub ticks: u32,
    pub ppq: u16,
    pub bar: usize,
    pub score: i32,
}
pub(super) fn step(tick: u32, length: u32, steps: usize) -> usize {
    ((u64::from(tick) * steps as u64 + u64::from(length / 2)) / u64::from(length.max(1))) as usize
        % steps
}

pub(super) fn find(
    query: [u32; 4],
    meter: (u8, u8),
    steps: usize,
    fill: bool,
    genre: usize,
) -> Result<Vec<Match>, String> {
    let score = |needle: u32, actual: u32| {
        if needle == 0 {
            return 0;
        }
        let adjacent = (actual << 1) | (actual >> 1);
        12 * (needle & actual).count_ones() as i32
            + 4 * (needle & !actual & adjacent).count_ones() as i32
            - 7 * (needle & !(actual | adjacent)).count_ones() as i32
            - (actual & !needle).count_ones() as i32
    };
    let mut ranked = Vec::new();
    for phrase in library()? {
        if phrase.fill != fill
            || phrase.meter != meter
            || !styles::rhythm_genre_matches(phrase.name, genre)
        {
            continue;
        }
        let best = phrase
            .bars
            .iter()
            .enumerate()
            .filter(|(_, hits)| !hits.is_empty())
            .map(|(bar, hits)| {
                let mut masks = [0; 4];
                for &(tick, key) in hits {
                    let flag = 1 << step(tick, phrase.ticks, steps);
                    let lane = family(key);
                    if lane < 3 {
                        masks[lane] |= flag;
                    }
                    masks[3] |= flag;
                }
                let score = query
                    .iter()
                    .zip(masks)
                    .map(|(&needle, actual)| score(needle, actual))
                    .sum();
                Match {
                    index: phrase.index,
                    name: phrase.name,
                    ticks: phrase.ticks,
                    ppq: phrase.ppq,
                    bar,
                    score,
                }
            })
            .max_by_key(|m| m.score);
        ranked.extend(best);
    }
    ranked.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.name.cmp(b.name)));
    ranked.truncate(20);
    Ok(ranked)
}

pub(super) fn arrange(
    f: &Form,
    base: Pattern,
    clip: Pattern,
    choice: Match,
    ppq: u16,
    piece: usize,
    fill: bool,
) -> Result<Pattern, String> {
    let ticks = os_model::rescale_tick(choice.ticks, choice.ppq, ppq).max(1);
    let source = ticks * choice.bar as u32;
    if !clip.notes.iter().any(|n| {
        (source..source + ticks).contains(&n.position)
            && (piece == PIECES || family(n.key) == piece)
    }) {
        return Err(
            "This match has no hits for the selected kit piece. Choose another match.".into(),
        );
    }
    let (a, b) = f.cfg.ranges(f.bar)[f.section];
    let last = f.cfg.grid.lines(a, b, f.bar).last().copied().unwrap_or(a);
    let start = if fill { last } else { a };
    let mut result = base;
    result
        .notes
        .retain(|n| n.position < start - a || (piece < PIECES && family(n.key) != piece));
    if piece == PIECES {
        result.controls.retain(|n| n.position < start - a);
    }
    for bar in f.cfg.grid.lines(start, b, f.bar) {
        let end = f.cfg.grid.advance(bar, 1, f.bar).min(b);
        let size = end - bar;
        for n in clip.notes.iter().filter(|n| {
            (source..source + ticks).contains(&n.position)
                && (piece == PIECES || family(n.key) == piece)
        }) {
            let mapped = u64::from(n.position - source) * u64::from(size) / u64::from(ticks);
            let position = bar - a + mapped as u32;
            result.notes.push(Note {
                position,
                length: n.length.min(b - a - position),
                ..*n
            });
        }
    }
    result.notes.sort_by_key(|n| n.position);
    result.length = Some(b - a);
    Ok(result)
}
