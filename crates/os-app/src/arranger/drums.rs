// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Drum direction is stored with the part. Resolve transitions against the current
//! neighbours each time so that a copied verse never carries a baked-in ending.
use super::{Section, Settings, midi, performance};
use os_model::{Note, Pattern};
use serde::{Deserialize, Serialize};

macro_rules! choices {
    ($name:ident, $first:ident => $label:literal, $($id:ident => $text:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
        pub(super) enum $name { #[default] $first, $($id),+ }
        impl $name {
            const LABELS: &'static [&'static str] = &[$label, $($text),+];
            fn from_index(index: usize) -> Self {
                [Self::$first, $(Self::$id),+].get(index).copied().unwrap_or_default()
            }
        }
    };
}

choices!(Transition, Auto => "Auto", Straight => "Straight", Fill => "MIDI fill",
    Pickup => "Lead-in", Count => "Count-in", Build => "Build", Stop => "Break");
choices!(Opening, Auto => "Auto", None => "None", Kick => "Kick", Crash => "Crash",
    Both => "Kick + crash", Hat => "Open hat", Ride => "Ride");
choices!(Crashes, Auto => "Auto", Off => "Off", Start => "Start only", Eight => "Every 8 bars",
    Four => "Every 4 bars", Two => "Every 2 bars", Source => "As played");
choices!(Span, Auto => "Auto", Beat => "1 beat", Two => "2 beats", Bar => "1 bar", Pair => "2 bars");
choices!(Power, Normal => "Natural", Soft => "Soft", Strong => "Strong", Lift => "Crescendo", Fade => "Decrescendo");
choices!(Hand, Natural => "As played", Closed => "Closed hat", Open => "Open hat", Ride => "Ride", Off => "Off");
choices!(Feel, Natural => "As played", Tight => "Tight", Push => "Push", Back => "Laid-back", Swing => "Swing", Shuffle => "Shuffle");
choices!(Toms, Natural => "As played", Off => "Off", Snare => "Use snare", More => "More");

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(super) struct Style {
    pub lead: Transition,
    pub end: Transition,
    pub opening: Opening,
    pub crashes: Crashes,
    pub span: Span,
    pub power: Power,
    pub hand: Hand,
    pub feel: Feel,
    pub toms: Toms,
    // Source measure chosen for a whole guide take. Other styles cycle their full phrase.
    pub steady_bar: Option<u8>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    Lead,
    End,
    Opening,
    Crashes,
    Span,
    Power,
    Hand,
    Feel,
    Toms,
}
impl Control {
    pub(super) fn choices(self, style: Style) -> (&'static [&'static str], usize) {
        match self {
            Self::Lead => (Transition::LABELS, style.lead as usize),
            Self::End => (Transition::LABELS, style.end as usize),
            Self::Opening => (Opening::LABELS, style.opening as usize),
            Self::Crashes => (Crashes::LABELS, style.crashes as usize),
            Self::Span => (Span::LABELS, style.span as usize),
            Self::Power => (Power::LABELS, style.power as usize),
            Self::Hand => (Hand::LABELS, style.hand as usize),
            Self::Feel => (Feel::LABELS, style.feel as usize),
            Self::Toms => (Toms::LABELS, style.toms as usize),
        }
    }
    pub(super) fn set(self, style: &mut Style, i: usize) {
        match self {
            Self::Lead => style.lead = Transition::from_index(i),
            Self::End => style.end = Transition::from_index(i),
            Self::Opening => {
                style.opening = Opening::from_index(i);
                if matches!(style.opening, Opening::Crash | Opening::Both)
                    && style.crashes == Crashes::Off
                {
                    style.crashes = Crashes::Auto;
                }
            }
            Self::Crashes => {
                style.crashes = Crashes::from_index(i);
                if style.crashes == Crashes::Start {
                    style.opening = Opening::Crash;
                }
                if style.crashes == Crashes::Off {
                    style.opening = match style.opening {
                        Opening::Crash => Opening::None,
                        Opening::Both => Opening::Kick,
                        other => other,
                    };
                }
            }
            Self::Span => style.span = Span::from_index(i),
            Self::Power => style.power = Power::from_index(i),
            Self::Hand => style.hand = Hand::from_index(i),
            Self::Feel => style.feel = Feel::from_index(i),
            Self::Toms => style.toms = Toms::from_index(i),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Unknown,
    Intro,
    Verse,
    Pre,
    Chorus,
    Bridge,
    Build,
    Break,
    Outro,
    Fill,
}
fn part(name: &str) -> Part {
    // Match whole words, including numbered takes and names like "A - Chorus 2".
    let lower = name.to_ascii_lowercase();
    let mut words = lower
        .split(|c: char| !c.is_ascii_alphabetic())
        .filter(|s| !s.is_empty());
    let first = words.next().unwrap_or("");
    match if first.len() == 1 {
        words.next().unwrap_or("")
    } else {
        first
    } {
        "intro" => Part::Intro,
        "verse" => Part::Verse,
        "prechorus" | "pre" => Part::Pre,
        "chorus" | "hook" | "drop" | "refrain" => Part::Chorus,
        "bridge" => Part::Bridge,
        "build" | "buildup" => Part::Build,
        "breakdown" | "break" => Part::Break,
        "outro" | "ending" => Part::Outro,
        "fill" => Part::Fill,
        _ => Part::Unknown,
    }
}
fn automatic(from: Part, to: Part) -> Transition {
    use Part::*;
    if from == Part::Fill {
        return Transition::Fill;
    }
    if from == Part::Build && to == Unknown {
        return Transition::Build;
    }
    if from == to || to == Unknown {
        return Transition::Straight;
    }
    match (from, to) {
        (_, Break) => Transition::Stop,
        (Pre | Build, Chorus) => Transition::Build,
        (_, Chorus) => Transition::Fill,
        (Unknown, _) => Transition::Straight,
        (Chorus, _) | (_, Bridge | Pre | Build | Outro) | (Break, Verse) => Transition::Pickup,
        _ => Transition::Straight,
    }
}

fn live(cfg: &Settings, i: usize) -> bool {
    let s = &cfg.sections[i];
    !s.clip_muted && s.mask & cfg.mask & 1 != 0 && !cfg.detached.contains(&(i, 0))
}
pub(super) fn active(s: &Section) -> bool {
    s.direction.drums.is_some() && (!s.direction.keep[0] || s.drum_source.is_some())
}
pub(super) fn adjacent(cfg: &Settings, ranges: &[(u32, u32)], i: usize) -> bool {
    i + 1 < ranges.len() && ranges[i].1 == ranges[i + 1].0 && live(cfg, i) && live(cfg, i + 1)
}

// The receiving part can direct the preceding drummer. An explicit choice wins
// over automatic phrasing. Never reach across a rest, muted or detached clip.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Plan {
    pub end: Transition,
    pub opening: Opening,
    pub span: Span,
    pub lift: bool,
    pub first: Transition,
}
impl Plan {
    pub fn for_part(cfg: &Settings, ranges: &[(u32, u32)], i: usize) -> Self {
        let s = &cfg.sections[i];
        let style = s.direction.drums.unwrap_or_default();
        let kind = part(&s.name);
        let prev = i.checked_sub(1).filter(|&j| adjacent(cfg, ranges, j));
        let next = adjacent(cfg, ranges, i).then(|| &cfg.sections[i + 1]);
        let into = next.map_or(Part::Unknown, |s| part(&s.name));
        let target = next
            .filter(|s| active(s))
            .and_then(|s| s.direction.drums)
            .unwrap_or_default();
        let lift = into == Part::Chorus && kind != Part::Chorus;
        let (end, span) = if target.lead != Transition::Auto {
            (target.lead, target.span)
        } else if style.end != Transition::Auto {
            (style.end, style.span)
        } else if s.direction.fills == 1 {
            (Transition::Straight, style.span)
        } else if s.direction.fills == 4
            || s.direction.fill_id.is_some()
            || s.direction.fill_groove.is_some()
        {
            (Transition::Fill, style.span)
        } else {
            (automatic(kind, into), style.span)
        };
        let open = match style.opening {
            Opening::Auto if style.crashes == Crashes::Start => Opening::Crash,
            Opening::Auto
                if kind == Part::Chorus
                    && prev.is_some_and(|j| part(&cfg.sections[j].name) != Part::Chorus) =>
            {
                Opening::Both
            }
            Opening::Auto => Opening::None,
            custom => custom,
        };
        let opening = match (style.crashes, open) {
            (Crashes::Off, Opening::Both) => Opening::Kick,
            (Crashes::Off, Opening::Crash) => Opening::None,
            _ => open,
        };
        Self {
            end,
            span,
            lift,
            opening,
            first: if prev.is_none() {
                style.lead
            } else {
                Transition::Straight
            },
        }
    }
    pub fn ending_label(self) -> &'static str {
        Transition::LABELS[self.end as usize]
    }
    pub fn description(self) -> String {
        format!(
            "Opening  {}     ·     Ending  {}",
            Opening::LABELS[self.opening as usize],
            Transition::LABELS[self.end as usize]
        )
    }
}

fn add(notes: &mut Vec<Note>, channel: u16, at: u32, end: u32, key: u16, velocity: u8, gate: u32) {
    if at < end {
        notes.push(Note {
            key,
            velocity: velocity.clamp(1, 127),
            length: gate.max(1).min(end - at),
            ..Note::step(channel, at)
        });
    }
}
fn opening(notes: &mut Vec<Note>, channel: u16, at: u32, end: u32, beat: u32, hit: Opening) {
    if matches!(hit, Opening::None | Opening::Auto) {
        return;
    }
    let kick = matches!(hit, Opening::Both | Opening::Kick);
    let cymbal = match hit {
        Opening::Both | Opening::Crash => Some(49),
        Opening::Ride => Some(51),
        Opening::Hat => Some(46),
        _ => None,
    };
    // Replace a nearby hand stroke instead of stacking a crash, ride and hat.
    notes.retain(|n| {
        n.muted()
            || n.position.abs_diff(at) > beat / 8
            || match midi::drum_piece(n.key) {
                36 => !kick,
                42 | 46 | 49 | 51 => cymbal.is_none(),
                _ => true,
            }
    });
    if kick {
        add(notes, channel, at, end, 36, 108, beat / 5);
    }
    if let Some(key) = cymbal {
        add(notes, channel, at, end, key, 103, beat);
    }
}

struct Player<'a> {
    channel: u16,
    beat: u32,
    style: Style,
    fill: &'a [[u32; 4]],
    toms: bool,
    full: bool,
}
impl Player<'_> {
    fn transition(&self, notes: &mut Vec<Note>, a: u32, b: u32, kind: Transition) {
        if a >= b || matches!(kind, Transition::Auto | Transition::Straight) {
            return;
        }
        let length = b - a;
        let beat = self.beat;
        let mut strokes = Vec::new();
        // Preserve the recorded subdivisions, velocity and relative timing. Trim
        // short pickups from the right of a phrase and fit them to the window.
        if kind == Transition::Fill {
            let beats = length.div_ceil(beat).clamp(1, 4);
            let start = 384 - beats * 96;
            for &[pos, key, v, gate] in self.fill {
                if !(start..384).contains(&pos) {
                    continue;
                }
                let piece = midi::drum_piece(key as u16);
                if !matches!(piece, 36 | 38 | 41 | 42 | 45 | 46 | 48 | 51) {
                    continue;
                }
                let key = if self.full { key as u16 } else { piece };
                let scale =
                    |ticks| (u64::from(ticks) * u64::from(length) / u64::from(384 - start)) as u32;
                add(
                    &mut strokes,
                    self.channel,
                    a + scale(pos - start),
                    b,
                    key,
                    v.min(127) as u8,
                    scale(gate),
                );
            }
            if !strokes
                .iter()
                .any(|n| matches!(midi::drum_piece(n.key), 38 | 41 | 45 | 48))
            {
                strokes.clear();
            }
        }
        let count = kind == Transition::Count;
        if strokes.is_empty() && kind != Transition::Stop {
            let step = match kind {
                Transition::Count => beat,
                Transition::Build => beat / 2,
                _ => beat / 4,
            }
            .max(1);
            let mut t = a;
            let mut i = 0;
            while t < b {
                let progress = (u64::from(t - a) * 100 / u64::from(length)) as u8;
                let (key, v) = match kind {
                    Transition::Count => (42, if i == 0 { 94 } else { 76 }),
                    Transition::Build => (38, 48 + (u16::from(progress) * 6 / 10) as u8),
                    Transition::Pickup => {
                        (if i % 4 == 3 { 45 } else { 38 }, [85, 56, 92, 98][i % 4])
                    }
                    _ => ([38, 38, 48, 45, 38, 45, 41, 41][i % 8], 74 + progress / 4),
                };
                if kind != Transition::Pickup || i % 4 != 1 {
                    add(&mut strokes, self.channel, t, b, key, v, beat / 8);
                }
                let roll = kind == Transition::Build && b - t <= beat;
                t = t.saturating_add(if roll { (step / 2).max(1) } else { step });
                i += 1;
            }
        }
        let has_kick = strokes.iter().any(|n| midi::drum_piece(n.key) == 36);
        notes.retain_mut(|n| {
            if n.muted() || n.position >= b {
                return true;
            }
            if n.position < a {
                n.length = n.length.min(a - n.position);
                return true;
            }
            !count && kind != Transition::Stop && !has_kick && midi::drum_piece(n.key) == 36
        });
        notes.extend(strokes);
    }
    fn shape(&self, notes: &mut Vec<Note>, length: u32) {
        let beat = self.beat;
        let mut last_key = None;
        notes.retain_mut(|n| {
            if n.position >= length {
                return false;
            }
            if n.muted() {
                return true;
            }
            let key = midi::drum_piece(n.key);
            if matches!(key, 41 | 45 | 48) {
                match self.style.toms {
                    Toms::Off => return false,
                    Toms::Snare => n.key = 38,
                    _ if !self.toms => n.key = 38,
                    _ => {}
                }
            }
            if matches!(key, 42 | 46 | 51) {
                n.key = match self.style.hand {
                    Hand::Natural => n.key,
                    Hand::Closed => 42,
                    Hand::Open => 46,
                    Hand::Ride => 51,
                    Hand::Off => return false,
                };
            }
            let progress = (u64::from(n.position) * 36 / u64::from(length.max(1))) as i32;
            let gain = match self.style.power {
                Power::Normal => 0,
                Power::Soft => -18,
                Power::Strong => 14,
                Power::Lift => progress - 22,
                Power::Fade => 12 - progress,
            };
            n.velocity = (i32::from(n.velocity) + gain).clamp(1, 127) as u8;
            let phase = n.position % beat;
            let delta = match self.style.feel {
                Feel::Tight => {
                    let grid = (beat / 4).max(1);
                    (i64::from(n.position).div_euclid(i64::from(grid)) * i64::from(grid)
                        + if n.position % grid > grid / 2 {
                            i64::from(grid)
                        } else {
                            0
                        }
                        - i64::from(n.position))
                        / 2
                }
                Feel::Push => -i64::from(beat / 40),
                Feel::Back => i64::from(beat / 32),
                Feel::Swing | Feel::Shuffle if phase.abs_diff(beat / 2) <= beat / 10 => {
                    i64::from(if self.style.feel == Feel::Swing {
                        beat / 10
                    } else {
                        beat / 6
                    })
                }
                _ => 0,
            };
            if n.position > 0 && key != 49 {
                n.position = (i64::from(n.position) + delta).clamp(0, i64::from(length - 1)) as u32;
            }
            n.length = n.length.min(length - n.position);
            true
        });
        notes.sort_by_key(|n| (n.position, n.key, std::cmp::Reverse(n.velocity)));
        notes.retain(|n| {
            if n.muted() {
                return true;
            }
            last_key.replace((n.position, n.key)) != Some((n.position, n.key))
        });
        let mut next = [length; 128];
        for note in notes.iter_mut().rev().filter(|n| !n.muted()) {
            if let Some(tick) = next.get_mut(note.key as usize) {
                note.length = note.length.min(*tick - note.position);
                *tick = note.position;
            }
        }
    }
}

/// After kit mapping and guide timing, two different source events can hit
/// the same sample a few milliseconds apart, especially across a repeat.
/// Keep the stronger strike. Never merge different pieces or a written roll.
pub(super) fn merge_close_hits(notes: &mut Vec<Note>, ppq: u16) {
    let separation = (u32::from(ppq) / 8).max(1);
    let mut last = [None::<usize>; 128];
    let mut kept = 0;
    for i in 0..notes.len() {
        let n = notes[i];
        if !n.muted() && let Some(slot) = last.get_mut(usize::from(n.key)) {
            if let Some(j) = *slot && n.position.abs_diff(notes[j].position) < separation {
                if n.velocity > notes[j].velocity { notes[j] = n; }
                continue;
            }
            *slot = Some(kept);
        }
        notes[kept] = n;
        kept += 1;
    }
    if kept < notes.len() {
        notes.truncate(kept);
        notes.sort_by_key(|n| (n.position, n.key));
    }
}

pub(super) fn render(
    pattern: &mut Pattern,
    cfg: &Settings,
    ranges: &[(u32, u32)],
    i: usize,
    bar: u32,
    channel: u16,
    project: &os_model::Project,
) {
    let section = &cfg.sections[i];
    let d = &section.direction;
    let style = d.drums.unwrap_or_default();
    let plan = Plan::for_part(cfg, ranges, i);
    let (start, end) = ranges[i];
    let length = end - start;
    let signatures = project.marker_bars(project.arrangement().map_or(&[], |a| &a.markers));
    let beat_at = |tick| {
        let (_, size, (num, _)) = signatures[signatures.partition_point(|m| m.0 <= tick) - 1];
        (size / u32::from(num.max(1))).max(1)
    };
    let beat = beat_at(start);
    let bars = cfg.grid.lines(start, end, bar);
    let full = cfg.external[0].is_some()
        || cfg.bank_patch[0].is_some()
        || super::studio_selected(0, cfg.sound[0]);
    let mut player = Player {
        channel,
        style,
        beat,
        full,
        toms: full || (5..9).contains(&cfg.sound[0]),
        fill: performance::drum_fill(d, cfg.genre, plan.lift),
    };
    let notes = &mut pattern.notes;
    if !d.keep[0] && (style.steady_bar.is_some() || section.midi_phrase.is_some()) {
        merge_close_hits(notes, project.ppq);
    }
    if style.crashes != Crashes::Source {
        notes.retain(|n| n.muted() || midi::drum_piece(n.key) != 49);
    }
    let period = match style.crashes {
        Crashes::Two => 2,
        Crashes::Four => 4,
        Crashes::Eight => 8,
        _ => 0,
    };
    let interval = match d.fills {
        2 => 8,
        3 => 4,
        _ => 0,
    };
    let mut first_end = 0;
    for (j, &abs) in bars.iter().enumerate() {
        let a = abs - start;
        let beat = beat_at(abs);
        player.beat = beat;
        let b = bars.get(j + 1).copied().unwrap_or(end) - start;
        if j == 0 {
            first_end = b;
        }
        if j > 0 && period > 0 && j % period == 0 {
            opening(notes, channel, a, b, beat, Opening::Crash);
        }
        if style.toms == Toms::More && player.toms && (j + 1) % 2 == 0 {
            for (step, key) in [(2, 45), (1, 41)] {
                let t = b.saturating_sub((beat / 4).max(1) * step);
                if t >= a {
                    add(notes, channel, t, b, key, 86, beat / 8);
                }
            }
        }
        let last = j + 1 == bars.len();
        let kind = if last && plan.end != Transition::Straight {
            plan.end
        } else if interval > 0
            && (j + 1) % interval == 0
            && (!last || style.end == Transition::Auto)
        {
            Transition::Fill
        } else {
            Transition::Straight
        };
        let span = if last { plan.span } else { style.span };
        let from = match span {
            Span::Beat => b.saturating_sub(beat).max(a),
            Span::Two => b.saturating_sub(beat.saturating_mul(2)).max(a),
            Span::Bar => a,
            Span::Pair => bars[j.saturating_sub(1)] - start,
            Span::Auto => match kind {
                Transition::Count | Transition::Build => a,
                Transition::Fill => b.saturating_sub(beat.saturating_mul(2)).max(a),
                _ => b.saturating_sub(beat).max(a),
            },
        };
        player.transition(notes, from, b, kind);
    }
    player.beat = beat;
    // With no preceding part an explicit lead-in lives inside the first bar.
    // The section start, all other instruments and the guide stay in place.
    let mut downbeat = 0;
    if !matches!(plan.first, Transition::Auto | Transition::Straight) {
        let to = match style.span {
            Span::Beat => beat.min(first_end),
            Span::Two => beat.saturating_mul(2).min(first_end),
            Span::Pair => bars.get(2).copied().unwrap_or(end) - start,
            _ => first_end,
        };
        player.transition(notes, 0, to, plan.first);
        downbeat = to;
    }
    player.shape(notes, length);
    if downbeat < length {
        opening(notes, channel, downbeat, length, beat, plan.opening);
    }
    // Stops and hand-edited grid cells have the final word.
    for (j, &abs) in bars.iter().enumerate() {
        let a = abs - start;
        let size = cfg.grid.advance(abs, 1, bar) - abs;
        let b = bars.get(j + 1).copied().unwrap_or(end) - start;
        let stop = d
            .cues
            .iter()
            .filter(|&&(idx, _, kind)| idx == j as u32 && kind == 2)
            .map(|&(_, step, _)| a + size * u32::from(step.min(15)) / 16)
            .min()
            .unwrap_or(b)
            .min(b);
        if stop < b {
            notes.retain_mut(|n| {
                if (a..stop).contains(&n.position) {
                    n.length = n.length.min(stop - n.position);
                }
                !(stop..b).contains(&n.position)
            });
        }
        for edit in d
            .edits
            .iter()
            .filter(|e| e.role == 0 && e.bar == j as u32 && e.step < 16 && e.key < 128)
        {
            edit.apply(notes, channel, a, size, stop);
        }
    }
    notes.sort_by_key(|n| (n.position, n.key));
}

pub(super) fn captured(p: &os_model::Project, f: &super::Form) -> Option<Pattern> {
    let saved = f.settings_in(p)?;
    let link = saved
        .links
        .iter()
        .find(|l| l.role == 0 && l.section == f.section)?;
    let pattern = p.pattern(link.number)?;
    Some(link.clip.as_ref().map_or_else(
        || pattern.clone(),
        |clip| super::player_edit::placed(pattern, clip),
    ))
}
pub(super) fn retain_source(s: &mut Section) {
    if let Some(base) = s.held[0].clone() {
        s.drum_source = Some((base, false));
    }
}
pub(super) fn midi_source(s: &mut Section) {
    let style = s.direction.drums.get_or_insert_default();
    style.steady_bar = None;
    // Explicit MIDI performances keep their original cymbals until directed.
    if style.crashes == Crashes::Auto {
        style.crashes = Crashes::Source;
    }
    retain_source(s);
}
pub(super) fn preset(s: &mut Section, steady: bool) {
    let d = &mut s.direction;
    let style = d.drums.get_or_insert_default();
    style.lead = if steady {
        Transition::Straight
    } else {
        Transition::Auto
    };
    style.end = style.lead;
    style.opening = if steady { Opening::None } else { Opening::Auto };
    style.crashes = if steady { Crashes::Off } else { Crashes::Auto };
    style.span = Span::Auto;
    d.fills = u8::from(steady);
    d.fill_groove = None;
    d.fill_id = None;
    d.fill_genre = None;
}

pub(super) fn listen_range(cfg: &Settings, i: usize, bar: u32, entry: bool) -> (u32, u32) {
    let ranges = cfg.ranges(bar);
    let joined = if entry {
        i > 0 && adjacent(cfg, &ranges, i - 1)
    } else {
        adjacent(cfg, &ranges, i)
    };
    let left = if entry && joined { i - 1 } else { i };
    let (a, b) = ranges[left];
    let lines = cfg.grid.lines(a, b, bar);
    if entry && !joined {
        return (a, cfg.grid.advance(a, 2, bar).min(b));
    }
    let start = lines
        .get(lines.len().saturating_sub(2))
        .copied()
        .unwrap_or(a);
    let end = if joined {
        cfg.grid.advance(b, 1, bar).min(ranges[left + 1].1)
    } else {
        b
    };
    (start, end)
}
