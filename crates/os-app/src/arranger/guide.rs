// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use std::{collections::BTreeMap, path::Path};

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Guide {
    pub by_track: BTreeMap<u16, Vec<u32>>,
    #[serde(skip)]
    pub envelope: BTreeMap<u16, Vec<(u32, u32, f32)>>,
    pub chords: Vec<Chord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spans: Vec<(u32, u32, u16)>,
    pub accents: Vec<u32>,
    pub melody: Vec<(u32, u16)>,
    pub uncertain: bool,
    pub uncertain_ticks: Vec<u32>,
    pub rests: Vec<(u32, u32)>,
}
impl Guide {
    pub fn accents_for(&self, track: Option<u16>) -> &[u32] {
        match track {
            Some(t) => self.by_track.get(&t).map(Vec::as_slice).unwrap_or(&[]),
            None => &self.accents,
        }
    }
}
enum Input {
    Audio(String, f64, f64),
    Notes(Vec<(f64, f64, u16, bool)>),
}
pub(super) fn analyze(
    s: &State,
    cfg: &Settings,
    sequences: &[sequence::Source],
    only: Option<&Clip>,
) -> Option<mpsc::Receiver<Result<Guide, String>>> {
    analyze_tracks(s,cfg,sequences,only,&[])
}
pub(super) fn analyze_tracks(s:&State,cfg:&Settings,sequences:&[sequence::Source],only:Option<&Clip>,extra:&[u16])->Option<mpsc::Receiver<Result<Guide,String>>> {
    collect(s,cfg,sequences,only,extra,false)
}

pub(super) fn playlist(s: &State, cfg: &Settings) -> Option<mpsc::Receiver<Result<Guide, String>>> {
    collect(s,cfg,&[],None,&[],true)
}

fn collect(s:&State,cfg:&Settings,sequences:&[sequence::Source],only:Option<&Clip>,extra:&[u16],auto:bool)->Option<mpsc::Receiver<Result<Guide,String>>> {
    let owned = auto.then(|| timeline::generated(&s.project));
    let mut jobs = Vec::new();
    let map = s.project.tempo_map(s.tempo);
    let beat = f64::from(s.project.beat_ticks().max(1));
    let arrangement = cfg
        .guide_arr.filter(|_| !auto)
        .and_then(|n| s.project.arrangements.iter().find(|a| a.number == n))
        .or_else(|| s.project.arrangement());
    let additional=|track|extra.contains(&track) || cfg.sections.iter().any(|part|part.direction.band.is_some_and(|p|p.listen==Some(track)));
    let clips = only.filter(|_|extra.is_empty()).map(std::slice::from_ref)
        .unwrap_or_else(|| arrangement.map_or(&[][..], |a| a.clips.as_slice()));
    // A clip action can select one of several overlapping recordings on a row.
    // Reopen the same guides until the player is assigned to another source.
    let picked = cfg.clip_guides.last().is_some_and(|&(row, ..)| {
        only.is_none() && cfg.mode == 0 && cfg.source == Some(row) && cfg.rhythm == Some(row)
            && cfg.player_guides.iter().flatten().all(|&track| track == row)
    });
    let selected = |c: &Clip| {
        if let Some(owned) = &owned {
            return timeline::eligible(s,c,owned) && timeline::pinned(cfg).is_none_or(|t| c.track == t);
        }
        if let Some(chosen)=only {return chosen==c || extra.contains(&c.track);}
        if additional(c.track) && cfg.source!=Some(c.track) {return true;}
        if picked {
            cfg.clip_guides.contains(&(c.track, c.source, c.position, c.length))
        } else {
            cfg.source == Some(c.track) || cfg.rhythm == Some(c.track)
                || cfg.player_guides.contains(&Some(c.track))
        }
    };
    for c in clips.iter().filter(|c| !c.muted && selected(c)) {
        let clip_start = c.position;
        let clip_end = c.end();
        if !auto && cfg.mode == 0
            && (clip_end <= cfg.start || clip_start >= cfg.start.saturating_add(cfg.length))
        {
            continue;
        }
        let (a, b) = pl::window(s, c);
        if b <= a {
            continue;
        }
        let input = match c.source {
            ClipSource::Channel(id) => {
                let Some(ch) = s.project.channel(id) else {
                    continue;
                };
                let Some(path) = ch.sample_path.as_deref().filter(|_| ch.kind.is_sampler()) else {
                    continue;
                };
                if auto && timeline::pinned(cfg).is_none() {
                    let name = pl::clip_name(s,c).to_lowercase();
                    if name.split(|c: char| !c.is_alphanumeric()).any(|w|
                        matches!(w,"kick"|"snare"|"hihat"|"hat"|"drums"|"percussion"|"clap"|"cymbal"))
                    { continue; }
                }
                Input::Audio(crate::plugins::resolve_sample(path), a * 0.001, b * 0.001)
            }
            ClipSource::Pattern(id) => {
                let Some(pat) = s.project.pattern(id) else {
                    continue;
                };
                let notes = pat
                    .notes
                    .iter()
                    .filter(|n| !n.muted())
                    .filter_map(|n| {
                        if s.project.channel(n.channel).is_some_and(|ch| !ch.enabled) { return None; }
                        let lo = f64::from(n.position).max(a);
                        let hi = f64::from(n.position.saturating_add(if n.length == 0 {
                            (u32::from(s.project.ppq) / 4).max(1)
                        } else {
                            n.length
                        }))
                        .min(b);
                        if hi <= lo {
                            return None;
                        }
                        let time = |v: f64| {
                            map.seconds(f64::from(clip_start) + (v - a) / c.pattern_rate())
                                - map.seconds(f64::from(clip_start))
                        };
                        let rhythm = n.length == 0
                            || s.project
                                .channel(n.channel)
                                .and_then(|c| c.name.as_ref())
                                .is_some_and(|s| {
                                    s.to_lowercase().split(|c: char| !c.is_alphanumeric())
                                        .any(|v| matches!(v,"kick"|"snare"|"hat"|"hats"|"hihat"|"drum"|"drums"|"perc"|"percussion"|"clap"|"cymbal"))
                                });
                        Some((time(lo), time(hi), n.key, rhythm))
                    })
                    .collect();
                Input::Notes(notes)
            }
        };
        jobs.push((
            clip_start,
            clip_end,
            input,
            auto || cfg.source == Some(c.track) || picked && !additional(c.track),
            cfg.rhythm == Some(c.track) || picked && !additional(c.track),
            if !auto && picked && !additional(c.track) { cfg.rhythm } else { Some(c.track) },
            cfg.clip_guides.contains(&(c.track, c.source, c.position, c.length)),
        ));
    }
    if cfg.mode == 1
        && let Some(p) = cfg.pattern.and_then(|n| s.project.pattern(n))
    {
        let cycle = s.project.pattern_length(p.number).max(1);
        let duration = cfg.duration(s.project.bar_ticks().max(1));
        let mut tick = cfg.start;
        let end = tick.saturating_add(duration);
        let ppq = u32::from(s.project.ppq).max(1);
        while tick < end {
            let stop = tick.saturating_add(cycle).min(end);
            let time = |v: u32| {
                map.seconds(f64::from(tick.saturating_add(v))) - map.seconds(f64::from(tick))
            };
            let events = p
                .notes
                .iter()
                .filter(|n| !n.muted() && n.position < stop - tick)
                .map(|n| {
                    (
                        time(n.position),
                        time(n.position.saturating_add(n.length.max(ppq / 4))),
                        n.key,
                        true,
                    )
                })
                .collect();
            jobs.push((tick, stop, Input::Notes(events), false, true, None, false));
            tick = stop;
        }
    }
    if cfg.mode == 1
        && let Some(src) = sequences.iter().find(|v| Some(v.id) == cfg.sequence)
    {
        let cycle = u32::from(s.project.ppq.max(1)) * 4;
        let end = cfg
            .start
            .saturating_add(cfg.duration(s.project.bar_ticks().max(1)));
        let mut tick = cfg.start;
        while tick < end {
            let events = src
                .accents
                .iter()
                .map(|&(i, offset)| {
                    let beat = (i as f64 + offset) * f64::from(cycle) / 16.;
                    let sec = map.seconds(f64::from(tick) + beat) - map.seconds(f64::from(tick));
                    (sec, sec + 0.03, 36, true)
                })
                .collect();
            let stop = tick.saturating_add(cycle).min(end);
            jobs.push((tick, stop, Input::Notes(events), false, true, None, false));
            tick = stop;
        }
    }
    if jobs.is_empty() {
        return None;
    }
    let single_clip = only.is_some();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let work = || -> Result<Guide, String> {
            let mut result = Guide::default();
            let mut chart = timeline::Map::default();
            let mut mono = Vec::new();
            let mut sounding = Vec::new();
            let mut coverage = Vec::new();
            for (lo, hi, input, harmony, rhythm, track, explicit) in jobs {
                let start = map.seconds(f64::from(lo));
                let duration = map.seconds(f64::from(hi)) - start;
                if duration <= 0. {
                    continue;
                }
                let tick = |t: f64| {
                    map.tick(start + t)
                        .round()
                        .clamp(f64::from(lo), f64::from(hi)) as u32
                };
                let grid = |local: f64| {
                    let t = start + local;
                    (map.seconds((map.tick(t) / beat).round() * beat) - t).abs()
                };
                let row = track.unwrap_or(0);
                let priority = if explicit {
                    3
                } else if matches!(input,Input::Notes(_)) { 2 } else { 1 };
                let notes = match input {
                    Input::Audio(path, a, b) => {
                        let path = Path::new(&path);
                        if auto && (std::fs::metadata(path).ok().is_none_or(|m| m.len()>384*1024*1024) || b-a>1800.) {
                            result.uncertain = true;
                            result.uncertain_ticks.push(lo);
                            continue;
                        }
                        if std::fs::metadata(path)
                            .map_err(|_| "Guide audio is missing")?
                            .len()
                            > 384 * 1024 * 1024
                        {
                            return Err("Select a shorter guide recording".into());
                        }
                        let smp = match os_engine::sample::load_shared(path) {
                            Ok(smp) => smp,
                            Err(_) if auto => {
                                result.uncertain = true;
                                result.uncertain_ticks.push(lo);
                                continue;
                            }
                            Err(e) => return Err(e.to_string()),
                        };
                        let length = smp.frames();
                        let rate = f64::from(smp.rate);
                        let begin = ((a * rate) as usize).min(length);
                        let end = ((b * rate) as usize).min(length);
                        if begin >= end {
                            continue;
                        }
                        if rhythm || !auto && track.is_some() {
                            let window = (smp.rate as usize / 50).max(1);
                            if rhythm {
                                coverage.push((lo, hi));
                                let peak = smp.left[begin..end]
                                    .iter()
                                    .chain(&smp.right[begin..end])
                                    .fold(0f32, |v, n| v.max(n.abs()));
                                let cutoff = (peak * 0.012).max(0.00005);
                                for pos in (begin..end).step_by(window) {
                                    let next = (pos + window).min(end);
                                    if smp.left[pos..next]
                                        .iter()
                                        .chain(&smp.right[pos..next])
                                        .any(|s| s.abs() >= cutoff)
                                    {
                                        let time = |p: usize| {
                                            tick((p - begin) as f64 / rate * duration / (b - a))
                                        };
                                        sounding.push((time(pos), time(next)));
                                    }
                                }
                            }
                            if let Some(t) = track {
                                let bins = result.envelope.entry(t).or_default();
                                for pos in (begin..end).step_by(((end - begin) / 512).max(window)) {
                                    let endwin = (pos + ((end - begin) / 512).max(window)).min(end);
                                    let level = smp.left[pos..endwin]
                                        .iter()
                                        .chain(&smp.right[pos..endwin])
                                        .fold(0.0_f32, |m, v| m.max(v.abs()));
                                    bins.push((
                                        tick((pos - begin) as f64 / rate * duration / (b - a)),
                                        tick((endwin - begin) as f64 / rate * duration / (b - a)),
                                        level,
                                    ));
                                }
                            }
                            let accents: Vec<_> =
                                crate::vocal_align::transient_times(smp.clone(), begin, end)
                                    .into_iter()
                                    .map(|t| tick(t * duration / (b - a)))
                                    .collect();
                            if rhythm {
                                result.accents.extend_from_slice(&accents);
                            }
                            if let Some(t) = track {
                                result.by_track.entry(t).or_default().extend(accents);
                            }
                        }
                        if harmony {
                            crate::scoring::chords::audio(
                                &smp,
                                a,
                                b.min(length as f64 / rate),
                                duration / (b - a),
                                &grid,
                            )?
                        } else {
                            vec![]
                        }
                    }
                    Input::Notes(notes) => {
                        if let Some(t) = track {
                            result
                                .by_track
                                .entry(t)
                                .or_default()
                                .extend(notes.iter().map(|n| tick(n.0)));
                        }
                        if rhythm {
                            result.accents.extend(notes.iter().map(|n| tick(n.0)))
                        }
                        let mut pitched: Vec<_> = notes
                            .iter()
                            .filter(|n| !n.3)
                            .map(|n| (n.0, n.1, n.2))
                            .collect();
                        if harmony {
                            pitched.sort_by(|x,y| x.0.total_cmp(&y.0));
                            result
                                .melody
                                .extend(pitched.iter().map(|n| (tick(n.0), n.2)));
                            if pitched.windows(2).any(|n| n[1].0 < n[0].1 - 0.01) {
                                match crate::scoring::chords::midi(&pitched, duration, &grid) {
                                    Ok(chords) => chords,
                                    Err(_) if auto => {
                                        result.uncertain = true;
                                        result.uncertain_ticks.push(lo);
                                        continue;
                                    }
                                    Err(e) => return Err(e),
                                }
                            } else {
                                if auto {
                                    mono.extend(pitched.iter().map(|&(a,b,k)| (start+a,start+b,k,row)));
                                }
                                vec![]
                            }
                        } else {
                            vec![]
                        }
                    }
                };
                if auto {
                    let mut first = true;
                    for (i,(time,symbol)) in notes.iter().enumerate() {
                        if music::harmony(symbol).is_none() {
                            result.uncertain = true;
                            result.uncertain_ticks.push(tick(*time));
                            continue;
                        }
                        let begin = if first && (*time <= 0.5 || explicit) { lo } else { tick(*time) };
                        first = false;
                        let end = notes.get(i+1).map_or(hi,|n| tick(n.0));
                        chart.add(begin,end,row,priority,symbol.clone());
                    }
                    continue;
                }
                // A short pickup before the first recognized chord belongs to
                // that chord. Keep it identical on initial generation and edits.
                if (picked || single_clip) && let Some((time, symbol)) = notes.iter()
                    .find(|(_, symbol)| music::harmony(symbol).is_some())
                    && tick(*time) > lo
                {
                    result.chords.push(Chord { tick: lo, symbol: symbol.clone() });
                }
                for (time, symbol) in notes {
                    if symbol == "N.C." {
                        result.uncertain_ticks.push(tick(time));
                        result.uncertain = true
                    }
                    result.chords.push(Chord {
                        tick: tick(time),
                        symbol,
                    });
                }
            }
            if auto {
                // Three separately recorded MIDI lines can together spell a chord.
                if mono.len() <= 40000 && let Some(&(_,_,_,row)) = mono.first() {
                    let end = mono.iter().map(|v| v.1).fold(0., f64::max);
                    let notes: Vec<_> = mono.iter().map(|&(a,b,k,_)| (a,b,k)).collect();
                    let merged = crate::scoring::chords::midi(&notes,end,&|_| 0.)?;
                    for (i,(t,symbol)) in merged.iter().enumerate() {
                        let to = merged.get(i+1).map_or(end,|v| v.0);
                        chart.add(map.tick(*t).round() as u32,map.tick(to).round() as u32,row,0,symbol.clone());
                    }
                }
                chart.finish(&mut result);
            }
            sounding.sort_unstable();
            for (lo, hi) in coverage {
                let mut cursor = lo;
                for &(a, b) in sounding.iter().filter(|(a, b)| *b > lo && *a < hi) {
                    let minimum = if cursor == lo { beat / 4. } else { beat };
                    if f64::from(a.saturating_sub(cursor)) >= minimum {
                        result.rests.push((cursor, a));
                    }
                    cursor = cursor.max(b);
                }
                if f64::from(hi.saturating_sub(cursor)) >= beat {
                    result.rests.push((cursor, hi));
                }
            }
            result.chords.sort_by_key(|c| c.tick);
            result.melody.sort_by_key(|m| m.0);
            for a in result.by_track.values_mut() {
                a.sort_unstable();
                a.dedup();
            }
            result.accents.sort_unstable();
            result.accents.dedup();
            Ok(result)
        };
        let _ = tx.send(work());
    });
    Some(rx)
}
pub(super) fn harmony(
    cfg: &Settings,
    guide: &Guide,
    original: &[Chord],
    bar: u32,
    end: u32,
) -> Vec<Chord> {
    harmony_with_locks(cfg, guide, original, bar, end, false)
}

fn harmony_with_locks(
    cfg: &Settings,
    guide: &Guide,
    original: &[Chord],
    bar: u32,
    end: u32,
    independent: bool,
) -> Vec<Chord> {
    let chart = original;
    let user_chord_at = |tick| {
        chart
            .iter()
            .rev()
            .find(|ch| ch.tick <= tick)
            .is_some_and(|ch| !cfg.written.contains(ch))
    };
    let original: Vec<_> = original
        .iter()
        .filter(|ch| !cfg.written.contains(ch))
        .collect();
    let mut result: BTreeMap<u32, String> = original
        .iter()
        .map(|c| (c.tick, c.symbol.clone()))
        .collect();
    let suggested = music::progression_in(cfg.key, cfg.progression, cfg.scale);
    let gapped = independent && cfg.sections.iter().any(|s| s.playlist_timing.is_some_and(|(gap, _)| gap > 0));
    let lines = if gapped {
        cfg.ranges(bar).into_iter().flat_map(|(a, b)| cfg.grid.lines(a, b.min(end), bar)).collect()
    } else {
        cfg.grid.lines(cfg.start, end, bar)
    };
    let start_bar = cfg.grid.number(cfg.start, bar);
    for (i, tick) in lines.into_iter().enumerate() {
        let i = if independent && cfg.scale.is_some() {
            cfg.grid.number(tick, bar).saturating_sub(1) as usize
        } else if gapped { cfg.grid.number(tick, bar).saturating_sub(start_bar) as usize } else { i };
        if user_chord_at(tick) {
            continue;
        }
        let mut name = suggested[i % 4].clone();
        if let Some(chord) = timeline::at(guide, tick) {
            // A drop can start well after the attack of a sustained chord.
            if tick == cfg.start {
                result.insert(tick, chord.symbol.clone());
            }
            continue;
        }
        let melody: Vec<_> = guide
            .melody
            .iter()
            .filter(|(t, _)| *t >= tick && *t < cfg.grid.advance(tick, 1, bar))
            .collect();
        if !melody.is_empty() {
            let base = name.clone();
            name = (0..7)
                .map(|d| {
                    let degree = [0, 2, 4, 5, 7, 9, 11][d];
                    let minor = matches!(d, 1 | 2 | 5 | 6);
                    let pc = (cfg.key + degree) % 12;
                    let tones = [
                        pc,
                        (pc + if minor { 3 } else { 4 }) % 12,
                        (pc + if d == 6 { 6 } else { 7 }) % 12,
                    ];
                    let label = format!(
                        "{}{}",
                        music::NAMES[pc],
                        if d == 6 {
                            "dim"
                        } else if minor {
                            "m"
                        } else {
                            ""
                        }
                    );
                    let weight: usize = melody
                        .iter()
                        .filter(|(_, k)| tones.contains(&(usize::from(*k) % 12)))
                        .count()
                        * 4
                        + usize::from(label == base) * 2
                        + usize::from(d == (i + cfg.progression) % 7);
                    (weight, label)
                })
                .max_by_key(|v| v.0)
                .unwrap()
                .1;
        }
        result.entry(tick).or_insert(name);
    }
    for c in &guide.chords {
        if c.tick >= cfg.start && c.tick < end && !user_chord_at(c.tick) && c.symbol != "N.C." {
            result.insert(c.tick, c.symbol.clone());
        }
    }
    for (t, c) in cfg.locked.iter().filter(|_| !independent) {
        if *t >= cfg.start && *t < end && !user_chord_at(*t) {
            let next = cfg.grid.advance(*t, 1, bar);
            result.retain(|tick, _| *tick <= *t || *tick >= next || user_chord_at(*tick));
            result.insert(*t, c.clone());
        }
    }
    result
        .into_iter()
        .map(|(tick, symbol)| Chord { tick, symbol })
        .collect()
}

/// A locked chord in an independent player overrides the guide for that bar.
pub(super) fn player_harmony(
    cfg: &Settings,
    guide: &Guide,
    original: &[Chord],
    bar: u32,
    end: u32,
    independent: bool,
) -> Vec<Chord> {
    let baseline = harmony_with_locks(cfg, guide, original, bar, end, independent);
    if !independent || cfg.locked.is_empty() {
        return baseline;
    }
    let mut result: BTreeMap<_, _> = baseline.iter().map(|c| (c.tick, c.symbol.clone())).collect();
    for (tick, symbol) in &cfg.locked {
        if !(cfg.start..end).contains(tick) {
            continue;
        }
        let next = cfg.grid.advance(*tick, 1, bar).min(end);
        let resume = baseline.iter().rev().find(|c| c.tick <= next).map(|c| c.symbol.clone());
        result.retain(|at, _| *at <= *tick || *at >= next);
        result.insert(*tick, symbol.clone());
        if next < end && let Some(resume) = resume {
            result.entry(next).or_insert(resume);
        }
    }
    result.into_iter().map(|(tick, symbol)| Chord { tick, symbol }).collect()
}
