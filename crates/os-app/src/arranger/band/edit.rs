// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;

fn protected(s: &Section, t: u32) -> bool {
    s.direction
        .protected
        .iter()
        .any(|&(a, b)| (a..b).contains(&t))
}
fn lock(s: &mut Section, a: u32, b: u32, on: bool) {
    let locks = &mut s.direction.protected;
    let mut next = Vec::new();
    for &(x, y) in locks.iter() {
        if x < a {
            next.push((x, y.min(a)));
        }
        if y > b {
            next.push((x.max(b), y));
        }
    }
    if on {
        next.push((a, b));
    }
    next.sort_unstable();
    locks.clear();
    for (a, b) in next {
        if let Some(last) = locks.last_mut().filter(|l| l.1 == a) {
            last.1 = b;
        } else {
            locks.push((a, b));
        }
    }
}
fn energy(v: &View, t: u32) -> i32 {
    let i = v.energy.partition_point(|&(x, _)| x <= t);
    match (v.energy.get(i.wrapping_sub(1)), v.energy.get(i)) {
        (Some(&(a, x)), Some(&(b, y))) => {
            i32::from(x) + (i64::from(y - x) * i64::from(t - a) / i64::from(b - a)) as i32
        }
        (Some(&(_, x)), _) | (_, Some(&(_, x))) => i32::from(x),
        _ => 0,
    }
}
// Regenerate against the current band on a copy. Merge only note attacks
// in the requested interval, retaining manually edited cells and locked notes.
fn regenerate(
    app: &App,
    f: &Form,
    v: &View,
    project: &Project,
    cfg: &Settings,
    r: usize,
) -> Result<Vec<Option<Pattern>>, String> {
    let mut takes = vec![None; cfg.sections.len()];
    // A structural drum edit needs the underlying beat, without its former
    // neighbours' pickups and downbeats. Frozen and hand-edited takes stay intact.
    let rephrase = r == 0 && v.op.structure() && cfg.sections.iter().any(drums::active);
    if !rephrase && v.op != Op::Regenerate {
        return Ok(takes);
    }
    if f.worker.is_some() {
        return Err("Wait for guide analysis to finish.".into());
    }
    if cfg.source != f.cfg.source || cfg.guide_arr != f.cfg.guide_arr {
        if rephrase {
            return Ok(takes);
        }
        return Err(format!("Open {} to regenerate against its own guide.", ROLES[r]));
    }
    let ranges = cfg.ranges(f.bar);
    let Some(lo) = ranges.iter().position(|&(a, b)| a < v.to && b > v.from) else {
        return Ok(takes);
    };
    let hi = ranges.iter().rposition(|&(a, b)| a < v.to && b > v.from).unwrap() + 1;
    let (lo, hi) = if rephrase {
        (0, cfg.sections.len())
    } else {
        (lo, hi)
    };
    let mut next = cfg.clone();
    for part in next.sections[lo..hi].iter_mut().filter(|_| !rephrase) {
        part.direction.keep[r] = false;
        part.held[r] = None;
        part.drum_source = None;
        part.seeds[r] = part.seeds[r].wrapping_add(1 + u32::from(v.variant));
        let groove = part.direction.groove(r);
        part.direction.player_grooves[r] = Some((groove + 1 + v.variant) % if r == 0 { 14 } else { 6 });
        if r == 0 {
            part.direction.rhythm_id = None;
        }
    }
    let candidate = generate(
        app,
        project.clone(),
        &Generation {
            capture_drums: rephrase,
            scope: Scope::Insert(lo..hi),
            cfg: &next,
            edit_role: r,
            section: lo,
            independent: true,
            updating: true,
            guide: &f.guide,
            deleted: &[],
            touched: &[],
            bar: f.bar,
            style_genre: f.style_genre,
            sequences: &f.sequences,
        },
    )?;
    let result = read_settings(session_data(&candidate), Some(r)).ok_or("Missing replacement take")?;
    for l in result.links.iter().filter(|l| (lo..hi).contains(&l.section)) {
        takes[l.section] = candidate.pattern(l.number).cloned();
    }
    Ok(takes)
}

fn shape(
    p: &mut Pattern,
    s: &mut Section,
    r: usize,
    start: u32,
    end: u32,
    ppq: u16,
    v: &View,
    take: Option<&Pattern>,
    grid: &meter::Grid,
    bar: u32,
) -> bool {
    let a = v.from.saturating_sub(start);
    let b = v.to.min(end) - start;
    if matches!(v.op, Op::Lock | Op::Unlock) {
        let old = s.direction.protected.clone();
        lock(s, a, b, v.op == Op::Lock);
        return old != s.direction.protected;
    }
    if v.op == Op::Label {
        s.name = SECTION_TYPES[v.label].to_owned();
        return true;
    }
    let beat = u32::from(ppq).max(1);
    let variant = u32::from(v.variant);
    let free = |t: u32| (a..b).contains(&t) && !protected(s, t);
    let lines = grid.lines(start, end, bar);
    let edit = |n: &Note| {
        free(n.position)
            && !n.muted()
            && !s.direction.edits.iter().any(|e| {
                let Some(&at) = lines.get(e.bar as usize) else {
                    return false;
                };
                let size = grid.advance(at, 1, bar).saturating_sub(at).max(1);
                let t = start.saturating_add(n.position);
                e.role == r
                    && e.key == n.key
                    && t >= at
                    && u64::from(t - at) * 16 / u64::from(size) == u64::from(e.step)
            })
    };
    let old = p.notes.clone();
    if v.op == Op::Regenerate {
        let Some(take) = take else {
            return false;
        };
        let Some(channel) = p.notes.first().or(take.notes.first()).map(|n| n.channel) else {
            return false;
        };
        let new: Vec<_> = take
            .notes
            .iter()
            .filter(|n| edit(n))
            .map(|n| Note {
                channel,
                length: n.length.min(b - n.position),
                ..*n
            })
            .collect();
        if new.is_empty() {
            return false;
        }
        p.notes.retain(|n| !edit(n));
        p.notes.extend(new);
    } else if v.op == Op::Chord {
        let chord = v.chord();
        voicing::transpose_with(p, false, true, |t| free(t).then_some(chord.as_str()));
    } else if v.op == Op::Fill {
        let Some(channel) = p.notes.first().map(|n| n.channel) else {
            return false;
        };
        let n = if variant == 2 {
            6
        } else if variant == 1 {
            4
        } else {
            3
        };
        let step = (beat / n).max(1);
        let mut t = a;
        p.notes
            .retain(|note| !edit(note) || matches!(note.key, 35 | 36));
        let voices = [[38u16, 38, 42, 38], [38, 42, 38, 46], [38, 38, 46, 38]][variant as usize];
        let mut i = 0;
        while t < b {
            if free(t) && (variant != 0 || i % 3 != 1) {
                p.notes.push(Note {
                    key: voices[i % 4],
                    velocity: (72 + ((u64::from(t - a) * 32) / u64::from(b - a)) as u8)
                        + (if i % 2 == 0 { 10 } else { 0 }),
                    length: (step / 2).max(1).min(b - t),
                    ..Note::step(channel, t)
                });
            }
            i += 1;
            t = t.saturating_add(step);
        }
    } else {
        let mut extra = Vec::new();
        let mut last = None;
        p.notes.retain_mut(|n| {
            if !edit(n) {
                return true;
            }
            let t = n.position;
            let tick = start + t;
            let cell = t.saturating_sub(a);
            let hash = (tick ^ ((variant + 1) * 177))
                .wrapping_mul(2654435761)
                .rotate_left(11);
            let mut delta = 0;
            let mut gain = 0;
            match v.op {
                Op::Stop => return false,
                Op::Accent => {
                    gain = if tick - v.from < beat / 3 {
                        18 + variant as i32 * 5
                    } else {
                        0
                    }
                }
                Op::Lift => gain = 10 + variant as i32 * 6,
                Op::Energy => gain = energy(v, tick),
                Op::Human => {
                    gain = (hash % 15) as i32 - 7;
                    delta =
                        ((hash / 15 % 21) as i32 - 10) * beat as i32 * (variant + 1) as i32 / 800;
                }
                Op::Simplify => {
                    let grid = if variant == 0 {
                        (beat / 2).max(1)
                    } else if variant == 1 {
                        beat
                    } else {
                        beat * 2
                    };
                    if cell % grid > beat / 12
                        && grid - cell % grid > beat / 12
                        && !(r == 0 && n.key == 36)
                    {
                        return false;
                    }
                }
                Op::Movement => {
                    let offset = beat / (variant + 2);
                    if offset > 0
                        && t.saturating_add(offset) < b
                        && free(t + offset)
                        && last != Some(t)
                    {
                        let mut echo = *n;
                        echo.position += offset;
                        echo.velocity = echo.velocity.saturating_sub(21).max(1);
                        echo.length = offset.min(b - echo.position);
                        if r == 0 {
                            echo.key = if variant == 1 { 38 } else { 42 };
                        } else if variant == 2 && echo.key < 109 {
                            echo.key += 12;
                        }
                        n.length = n.length.min(offset);
                        extra.push(echo);
                        last = Some(t);
                    }
                }
                Op::Rhythm => {
                    if cell > beat / 8 && !(r == 0 && n.key == 36) {
                        delta = match variant {
                            0 => beat as i32 / 4,
                            1 => -(beat as i32) / 8,
                            _ => {
                                if hash % 2 == 1 {
                                    beat as i32 / 3
                                } else {
                                    -(beat as i32) / 4
                                }
                            }
                        };
                    }
                }
                Op::Transpose => {
                    n.key = (i32::from(n.key) + i32::from(v.shift)).clamp(0, 127) as u16
                }
                Op::Invert => {
                    if last != Some(t) {
                        n.key = if n.key <= 115 { n.key + 12 } else { n.key - 12 };
                        last = Some(t);
                    }
                }
                _ => {}
            }
            if delta != 0 {
                let target = t.saturating_add_signed(delta);
                if free(target) {
                    n.position = target;
                    n.length = n.length.min(b - target);
                }
            }
            n.velocity = (i32::from(n.velocity) + gain).clamp(1, 127) as u8;
            true
        });
        p.notes.extend(extra);
    }
    p.notes.sort_by_key(|n| n.position);
    if p.notes == old {
        return false;
    }
    if v.op == Op::Energy {
        s.direction.dynamics[r] = energy(v, start.max(v.from)).signum() as i8;
    }
    // Freeze the new performance. Ordinary player tools may explicitly release it again.
    s.direction.keep[r] = true;
    s.drum_source = None;
    true
}

struct Part {
    sec: Section,
    link: Option<Link>,
    pattern: Pattern,
    a: u32,
    b: u32,
    track: u16,
    dirty: bool,
    prior_plan: Option<drums::Plan>,
}
impl Part {
    fn split(&mut self, at: u32) -> Self {
        let split = at - self.a;
        let mut other = Self {
            sec: self.sec.clone(),
            link: None,
            pattern: self.pattern.clone(),
            a: at,
            b: self.b,
            track: self.track,
            dirty: true,
            prior_plan: self.prior_plan,
        };
        player_edit::slice(&mut other.pattern, split, self.b - self.a);
        player_edit::slice(&mut self.pattern, 0, split);
        other.sec.direction.protected = other
            .sec
            .direction
            .protected
            .iter()
            .filter(|(_, y)| *y > split)
            .map(|&(x, y)| (x.saturating_sub(split), y - split))
            .collect();
        self.sec.direction.protected.retain_mut(|(x, y)| {
            *y = (*y).min(split);
            *x < split
        });
        self.b = at;
        self.dirty = true;
        other
    }
    fn shift(&mut self, delta: i64) -> Result<(), String> {
        self.a = (i64::from(self.a) + delta)
            .try_into()
            .map_err(|_| "Outside Playlist")?;
        self.b = (i64::from(self.b) + delta)
            .try_into()
            .map_err(|_| "Outside Playlist")?;
        self.dirty = true;
        Ok(())
    }
}
fn arrange(parts: &mut Vec<Part>, v: &View) -> Result<bool, String> {
    let mut created = Vec::new();
    let mut changed = false;
    for part in parts.iter_mut() {
        if v.op == Op::Split {
            if part.a < v.from && part.b > v.from {
                created.push(part.split(v.from));
                changed = true;
            }
            continue;
        }
        if part.b <= v.from || part.a >= v.to {
            if v.op == Op::Duplicate && v.target == v.to && part.a >= v.to {
                part.shift(i64::from(v.to - v.from))?;
            }
            continue;
        }
        if part.a < v.from || part.b > v.to {
            return Err("Select whole sections or split at the selection edge first.".into());
        }
        match v.op {
            Op::Move => part.shift(i64::from(v.target) - i64::from(v.from))?,
            Op::Duplicate => {
                let mut copy = Part {
                    sec: part.sec.clone(),
                    link: None,
                    pattern: part.pattern.clone(),
                    a: part.a,
                    b: part.b,
                    track: part.track,
                    dirty: true,
                    prior_plan: part.prior_plan,
                };
                copy.sec.clip_group = None;
                copy.shift(i64::from(v.target) - i64::from(v.from))?;
                created.push(copy);
            }
            Op::Resize if part.b == v.to => {
                if v.target <= part.a || v.target == part.b {
                    return Err("Drag to the new end of the section.".into());
                }
                if v.target < part.b {
                    if part
                        .sec
                        .direction
                        .protected
                        .iter()
                        .any(|&(_, y)| y > v.target - part.a)
                    {
                        return Err("Unlock the end before trimming.".into());
                    }
                    player_edit::slice(&mut part.pattern, 0, v.target - part.a);
                } else {
                    player_edit::repeat_to(&mut part.pattern, part.b - part.a, v.target - part.a);
                }
                part.b = v.target;
                part.dirty = true;
            }
            _ => continue,
        }
        changed = true;
    }
    parts.extend(created);
    parts.sort_by_key(|p| p.a);
    if parts.len() > 64 || parts.windows(2).any(|p| p[0].b > p[1].a) {
        return Err("Choose a free destination with space for all selected sections.".into());
    }
    Ok(changed)
}

pub(super) fn candidate(app: &App, f: &Form, v: &View) -> Result<Project, String> {
    let original = &app.state.project;
    if original.arrangement().map(|a| a.number) != Some(f.origin)
        || session_data(original) != f.origin_session.as_deref()
        || original.ppq != f.cfg.ppq
    {
        return Err("The project changed. Reopen ML Arranger.".into());
    }
    if v.from >= v.to || v.mask == 0 {
        return Err("Select a range and one or more players.".into());
    }
    if v.op == Op::Resize
        && (v.target.saturating_sub(v.from) > f.bar.saturating_mul(512) || v.target <= v.from)
    {
        return Err("Choose a positive length up to 512 bars.".into());
    }
    if v.op == Op::Move && v.target == v.from {
        return Err("Drag a section to its new start.".into());
    }
    if v.op == Op::Energy && v.energy.is_empty() {
        return Err("Draw energy in the strip above the players.".into());
    }
    let mut project: Project = Project::clone(original);
    let mut arr = project.arrangement().ok_or("Missing arrangement")?.clone();
    let drafts = drafts::read(original);
    let mut next = project.patterns.iter().map(|p| p.number).max().unwrap_or(0);
    let mut any = false;
    let mut all_pitched = true;
    for r in 1..PLAYERS {
        if v.mask & (1 << r) == 0
            && playlist_player(original, r)
                .is_some_and(|c| !c.no_parts && !c.ignore_arranger_chords)
        {
            all_pitched = false;
        }
    }
    for r in 0..PLAYERS {
        if v.mask & (1 << r) == 0
            || v.op == Op::Fill && r != 0
            || matches!(v.op, Op::Chord | Op::Transpose | Op::Invert) && r == 0
        {
            continue;
        }
        if drafts.players[r].is_some() {
            return Err(format!(
                "Apply your {} draft before editing the band.",
                ROLES[r]
            ));
        }
        let Some(mut cfg) = playlist_player(original, r).filter(|c| !c.no_parts) else {
            continue;
        };
        if !cfg.detached.is_empty() || cfg.output[r] != Destination::Both {
            return Err(format!("Use linked Playlist parts for {}.", ROLES[r]));
        }
        // playlist_player adopts edited placements for display. Compare against
        // the saved receipt as well, before that reconciliation replaces its digest.
        let mut saved =
            read_settings(session_data(original), Some(r)).ok_or("Missing player data")?;
        saved.refresh_timebase(original);
        let replacements = regenerate(app, f, v, &project, &cfg, r)?;
        let mut parts = Vec::new();
        let mut changed = false;
        let ranges=cfg.ranges(f.bar);
        for (i, &(a, b)) in ranges.iter().enumerate() {
            let l = cfg
                .links
                .iter()
                .find(|l| l.section == i && l.role == r)
                .ok_or("Missing linked part. Apply this player first.")?;
            let mut sec = cfg.sections[i].clone();
            let mut pattern = original
                .pattern(l.number)
                .ok_or("Missing player pattern")?
                .clone();
            let touch =
                a < v.to && b > v.from || v.op == Op::Duplicate && v.target == v.to && a >= v.to;
            let receipt = saved.links.iter().find(|old| old.number == l.number);
            if touch
                && (receipt.is_none_or(|old| old.digest != l.digest)
                    || fingerprint(&pattern) != l.digest
                    || !l.placements_intact(&arr.clips)
                    || l.placements != [(a, b - a)]
                    || l.clip
                        .as_ref()
                        .is_some_and(|c| c.window.is_some() || c.pattern_rate() != 1.))
            {
                return Err(format!(
                    "{} has manual Piano Roll or Playlist changes. Deselect it to preserve those edits.",
                    ROLES[r]
                ));
            }
            let prior_plan = if r==0 && v.op.structure() && drums::active(&sec)
                && sec.direction.protected.is_empty() && sec.direction.edits.is_empty()
                && receipt.is_some_and(|old|old.digest==l.digest && old.placements==l.placements)
                && l.clip.as_ref().is_none_or(|c|c.window.is_none() && c.pattern_rate()==1.)
                && let Some(base)=&replacements[i] {
                pattern.notes=base.notes.clone();
                Some(drums::Plan::for_part(&cfg,&ranges,i))
            } else {None};
            let dirty = a < v.to
                && b > v.from
                && (!v.op.structure() || v.op == Op::Label)
                && shape(
                    &mut pattern,
                    &mut sec,
                    r,
                    a,
                    b,
                    project.ppq,
                    v,
                    replacements[i].as_ref(),
                    &cfg.grid,
                    f.bar,
                );
            changed |= dirty;
            let mut retained = l.clone();
            if !dirty && let Some(old) = receipt {
                retained.digest = old.digest.clone();
            }
            parts.push(Part {
                sec,
                link: Some(retained),
                pattern,
                a,
                b,
                track: l.track,
                dirty,
                prior_plan,
            });
        }
        let structure = v.op.structure() && v.op != Op::Label;
        if structure {
            changed = arrange(&mut parts, v)?;
        }
        if !changed {
            continue;
        }
        cfg.start = parts[0].a;
        cfg.length = parts.last().unwrap().b - cfg.start;
        cfg.manual_bars = true;
        cfg.custom_form = true;
        if r==0 && parts.iter().any(|p|p.prior_plan.is_some()) {
            let places: Vec<_>=parts.iter().map(|p|(p.a,p.b)).collect();
            cfg.sections=parts.iter().map(|p|p.sec.clone()).collect();
            for (i,p) in parts.iter_mut().enumerate() {
                let Some(old)=p.prior_plan else {continue};
                p.dirty |= old!=drums::Plan::for_part(&cfg,&places,i);
                if !p.dirty {continue;}
                let Some(channel)=p.pattern.notes.first().map(|n|n.channel) else {continue};
                if structure {
                    p.sec.drum_source=Some((p.pattern.clone(),false));
                }
                if p.sec.direction.keep[0] {
                    player_edit::shape_drums(&mut p.pattern.notes,&[],&p.sec,&cfg.grid,p.a,p.b,f.bar,false,channel);
                }
                drums::render(&mut p.pattern,&cfg,&places,i,f.bar,channel,&project);
            }
        }
        cfg.sections.clear();
        cfg.links.clear();
        let mut previous = cfg.start;
        for (i, mut p) in parts.into_iter().enumerate() {
            if p.b <= p.a {
                return Err("The section is empty.".into());
            }
            p.sec.playlist_timing = Some((i64::from(p.a) - i64::from(previous), p.b - p.a));
            previous = p.b;
            if p.dirty {
                if structure {
                    p.sec.bars = cfg.grid.lines(p.a, p.b, f.bar).len() as u32;
                    p.sec.direction.edits.clear();
                    p.sec.direction.cues.clear();
                    p.sec.direction.keep[r] = true;
                    if p.prior_plan.is_none() {p.sec.drum_source = None;}
                    p.sec.repeat_cycle = None;
                }
                if v.op == Op::Label {
                    p.pattern.name = Some(format!("{} · {}", p.sec.name, ROLES[r]));
                }
                p.link = place_part(
                    &mut project,
                    &mut arr,
                    p.link.as_ref(),
                    &mut next,
                    p.pattern,
                    i,
                    r,
                    cfg.sound[r],
                    p.track,
                    vec![(p.a, p.b - p.a)],
                    Some((p.sec.clip_group, p.sec.clip_muted)),
                )?;
            }
            let mut l = p.link.ok_or("Unable to place band edit")?;
            l.section = i;
            cfg.links.push(l);
            cfg.sections.push(p.sec);
        }
        if cfg.sections.iter().map(|s| s.bars).sum::<u32>() > 512 || !cfg.valid() {
            return Err("Use up to 512 bars per player.".into());
        }
        cfg.inputs.clear();
        cfg.focus = (
            r,
            cfg.ranges(f.bar)
                .iter()
                .position(|&(a, b)| (a..b).contains(&v.from))
                .unwrap_or(0),
        );
        write_settings(&mut arr, cfg, Some(r), None)?;
        any = true;
    }
    if !any {
        return Err("No change. Check the selection, player locks and chosen edit.".into());
    }
    if all_pitched && v.op == Op::Chord {
        chord_chart::insert(
            &mut arr.timeline.arranger_chords,
            os_model::timeline::ArrangerChord {
                tick: v.from,
                length: v.to - v.from,
                symbol: v.chord(),
            },
        );
    } else if all_pitched && v.op == Op::Transpose {
        let chart = arr.timeline.arranger_chords.clone();
        for mut c in chart
            .into_iter()
            .filter(|c| c.tick < v.to && c.end() > v.from)
        {
            if let Some((root, quality)) = music::pitch(&c.symbol) {
                c.symbol = format!(
                    "{}{}",
                    music::NAMES[(root + i32::from(v.shift)).rem_euclid(12) as usize],
                    quality
                );
                let from = c.tick.max(v.from);
                c.length = c.end().min(v.to) - from;
                c.tick = from;
                chord_chart::insert(&mut arr.timeline.arranger_chords, c);
            }
        }
    }
    arr.clips.sort_by_key(|c| c.position);
    *project.arrangement_mut().unwrap() = arr;
    Ok(project)
}
