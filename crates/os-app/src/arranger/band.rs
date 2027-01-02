// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Independent players share a single, reversible band edit.
use super::*;
use crate::app::Ui;
use os_model::Note;
use os_ui::{Color, Rect};
mod edit;
mod panel;

pub(crate) fn visible() -> bool {
    crate::workspace_visibility::shown(BAND_VISIBLE)
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(super) struct Player {
    pub sound: usize,
    pub style: u8,
    pub follow: u8,
    pub kick: u8,
    pub listen: Option<u16>,
    pub space: u8,
    pub route: Option<u16>,
    pub swing: u8,
    pub timing: i8,
    pub variation: u8,
}
impl Player {
    pub fn new(role: usize) -> Self {
        Self {
            sound: if role == 0 { 5 } else { 0 },
            style: 0,
            follow: 70,
            kick: if role == 1 { 80 } else { 0 },
            listen: None,
            space: [10, 15, 50, 45, 35][role],
            route: None,
            swing: 0,
            timing: 0,
            variation: 0,
        }
    }
}
const PERSONALITIES: [&[&str]; PLAYERS] = [
    &[
        "Pocket",
        "Laid-back",
        "Aggressive",
        "Half-time",
        "Technical",
        "Minimal",
    ],
    &[
        "Supportive",
        "Muted",
        "Melodic",
        "Long roots",
        "Funky",
        "Walking",
        "Minimal",
    ],
    &["Piano", "Broken chords", "Rhythmic", "Wide", "Sparse"],
    &["Pad", "Pulse", "Offbeat", "Arpeggio", "Atmospheric"],
    &[
        "Strummer",
        "Palm muted",
        "Fingerstyle",
        "Power chords",
        "Lead",
    ],
];

pub(super) fn personality(
    notes: &mut Vec<Note>,
    r: usize,
    style: u8,
    chords: &[Chord],
    start: u32,
    end: u32,
    ppq: u16,
) {
    let beat = u32::from(ppq).max(1);
    let len = end - start;
    let Some(base) = notes.first().copied() else {
        return;
    };
    match (r, style) {
        (0, 1) => {
            for n in notes.iter_mut().filter(|n| matches!(n.key, 37 | 38 | 40)) {
                n.position = n.position.saturating_add(beat / 24).min(len - 1);
                n.length = n.length.min(len - n.position);
            }
        }
        (0, 2) => {
            for n in notes.iter_mut() {
                n.velocity = n.velocity.saturating_add(9).min(127);
            }
        }
        (0, 4) => {
            let step = (beat / 6).max(1);
            let existing: std::collections::BTreeSet<_> = notes
                .iter()
                .filter(|n| n.key == 38)
                .map(|n| n.position / step)
                .collect();
            for pos in (0..len).step_by(beat as usize) {
                let t = pos.saturating_add(beat * 3 / 4);
                if t < len && !existing.contains(&(t / step)) {
                    notes.push(Note {
                        position: t,
                        key: 38,
                        velocity: 46,
                        length: (beat / 10).max(1).min(len - t),
                        ..base
                    });
                }
            }
        }
        (0, 5) => {
            notes.retain(|n| matches!(n.key, 35..=38 | 40) || n.position % beat < beat / 10);
            if notes.is_empty() {
                notes.push(base);
            }
        }
        (1, 4) => {
            for n in notes.iter_mut() {
                n.length = n.length.min((beat / 3).max(1));
                if n.position % beat > beat / 3 {
                    n.velocity = n.velocity.saturating_add(14).min(127);
                    if n.key <= 48 {
                        n.key += 12;
                    }
                }
            }
        }
        (1, 5 | 6) => {
            let mut line = Vec::new();
            for pos in (0..len).step_by((if style == 6 { beat * 4 } else { beat }) as usize) {
                let Some((root, tones)) = chords
                    .iter()
                    .rev()
                    .find(|c| c.tick <= start + pos)
                    .and_then(|c| music::harmony(&c.symbol))
                else {
                    continue;
                };
                let index = (pos / beat % 4) as usize;
                let pitch = if index == 0 || tones.is_empty() {
                    root
                } else {
                    tones[index % tones.len()]
                };
                let key = 33 + (pitch - 33).rem_euclid(12) as u16;
                line.push(Note {
                    position: pos,
                    key,
                    velocity: if index == 0 { 100 } else { 86 },
                    length: (beat * 9 / 10).max(1).min(len - pos),
                    ..base
                });
            }
            if !line.is_empty() {
                *notes = line;
            }
        }
        (2 | 3, 4) => {
            let mut last = None;
            notes.retain_mut(|n| {
                let slot = n.position / (2 * beat);
                let first = *last.get_or_insert((slot, n.position));
                if slot != first.0 {
                    last = Some((slot, n.position));
                }
                if r == 3 {
                    n.length = (beat * 2).min(len - n.position);
                    n.velocity = n.velocity.saturating_sub(14).max(1);
                }
                n.position.abs_diff(last.unwrap().1) <= (beat / 8).max(1)
            });
        }
        (4, 4) => {
            // Take the upper voice of each strum, keeping the performed phrasing.
            let mut lead: Vec<Note> = Vec::new();
            for n in notes.iter() {
                if let Some(prev) = lead
                    .last_mut()
                    .filter(|prev| prev.position.abs_diff(n.position) < beat / 3)
                {
                    prev.key = prev.key.max(n.key);
                } else {
                    lead.push(*n);
                }
            }
            *notes = lead;
        }
        _ => {}
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Preset {
    name: String,
    mask: u8,
    pub genre: usize,
    pub players: [Player; PLAYERS],
    // Resolve named guides in the destination project, never retain a foreign track ID.
    guides: [Option<String>; PLAYERS],
}
impl Default for Preset {
    fn default() -> Self {
        Self {
            name: "My band".into(),
            mask: 31,
            genre: 0,
            players: std::array::from_fn(Player::new),
            guides: Default::default(),
        }
    }
}
const SLOTS: usize = 16;
fn slot_key(i: usize) -> String {
    format!("arranger-band-preset-{i}")
}
fn read(i: usize) -> Option<Preset> {
    let p: Preset = serde_json::from_str(&crate::settings_file::get(&slot_key(i))?).ok()?;
    (p.genre < GENRES.len()
        && p.mask > 0
        && p.mask <= 31
        && p.players.iter().enumerate().all(|(r, p)| {
            p.sound < SOUNDS[r].len()
                && (p.style as usize) < PERSONALITIES[r].len()
                && p.follow <= 100
                && p.kick <= 100
                && p.space <= 100
                && p.swing <= 100
                && p.variation <= 100
                && (-40..=40).contains(&p.timing)
        }))
    .then_some(p)
}
fn load(s: &State, i: usize) -> Option<Preset> {
    let mut p = read(i)?;
    for (r, player) in p.players.iter_mut().enumerate() {
        player.listen = p.guides[r].as_ref().and_then(|name| {
            pl::clips(s)
                .iter()
                .find(|c| pl::track_name_for_edit(s, c.track) == *name)
                .map(|c| c.track)
        });
    }
    Some(p)
}
pub(crate) fn names() -> Vec<(usize, String)> {
    (0..SLOTS)
        .filter_map(|i| Some((i, read(i)?.name)))
        .collect()
}

pub(super) fn vocal(s: &State, source: u16) -> Option<u16> {
    pl::clips(s)
        .iter()
        .find(|c| {
            c.track != source
                && !c.muted
                && pl::track_name_for_edit(s, c.track)
                    .to_lowercase()
                    .split(|c: char| !c.is_alphanumeric())
                    .any(|w| matches!(w, "vocal" | "vocals" | "vox" | "singing"))
        })
        .map(|c| c.track)
}
pub(super) fn extra_tracks(s: &State, preset: Option<&Preset>, mask: u8, source: u16) -> Vec<u16> {
    if let Some(p) = preset {
        return p
            .players
            .iter()
            .enumerate()
            .filter(|(r, _)| mask & (1 << r) != 0)
            .filter_map(|(_, p)| p.listen)
            .filter(|&t| t != source)
            .collect();
    }
    if mask.count_ones() > 1 {
        vocal(s, source).into_iter().collect()
    } else {
        Vec::new()
    }
}
fn destinations(s: &State) -> Vec<u16> {
    let reachable = crate::mix_assistant::reach_master(&crate::mix_assistant::edges(&s.project));
    s.project
        .mixer
        .iter()
        .map(|m| m.index)
        .filter(|&id| crate::mix_prep::routing::unavailable(s, id, &reachable).is_none())
        .collect()
}
pub(super) fn routes(
    s: &State,
    mask: u8,
    preset: Option<&Preset>,
) -> Result<[Option<u16>; PLAYERS], String> {
    let mut out = [None; PLAYERS];
    if mask.count_ones() == 1 && preset.is_none() {
        return Ok(out);
    }
    let allowed = destinations(s);
    for role in 0..PLAYERS {
        if mask & (1 << role) == 0 || playlist_player(&s.project, role).is_some_and(|c| !c.no_parts)
        {
            continue;
        }
        if let Some(id) = preset.and_then(|p| p.players[role].route) {
            if !allowed.contains(&id) {
                return Err(format!(
                    "{} destination unavailable. Choose a different mixer track in Custom band.",
                    ROLES[role]
                ));
            }
            out[role] = Some(id);
        }
    }
    for role in 0..PLAYERS {
        if mask & (1 << role) == 0 || out[role].is_some() {
            continue;
        }
        let names: &[&str] = match role {
            0 => &["drums", "drumkit", "kit", "drumbus", "drumsbus"],
            1 => &["bass", "bass1", "bassguitar"],
            2 => &["keys", "piano", "keyspiano", "piano1"],
            3 => &["synth", "synth1", "pad", "synthpad"],
            _ => &["guitar", "acousticgit", "acousticguitar", "git", "egit"],
        };
        out[role] = allowed
            .iter()
            .copied()
            .filter(|id| {
                *id != 0
                    && !out.contains(&Some(*id))
                    && !s.project.channels.iter().any(|c| c.mixer_track == *id)
            })
            .filter_map(|id| {
                let name: String = crate::mixer::track(s, id)?
                    .name
                    .as_ref()?
                    .to_lowercase()
                    .chars()
                    .filter(|c| c.is_alphanumeric())
                    .collect();
                Some((names.iter().position(|&n| n == name)?, id))
            })
            .min()
            .map(|(_, id)| id);
    }
    // Reserve all explicit destinations before allocating otherwise empty inserts.
    let reserved = out;
    let inserts = crate::mixer::inserts(s);
    let mut free = crate::bounce_route::free_or_new(s)
        .filter(|id| !reserved.contains(&Some(*id)) && (*id > inserts || allowed.contains(id)));
    for (role, route) in out.iter_mut().enumerate() {
        if mask & (1 << role) != 0
            && route.is_none()
            && !playlist_player(&s.project, role).is_some_and(|c| !c.no_parts)
        {
            *route = Some(free.next().ok_or(
                "The mixer has no room for another player.",
            )?);
        }
    }
    Ok(out)
}

pub(super) fn drum_hits(project: &Project) -> Vec<u32> {
    let mut hits = Vec::new();
    if let Some(cfg) = playlist_player(project, 0) {
        for link in &cfg.links {
            if link.clip.as_ref().is_some_and(|c| c.muted) {
                continue;
            }
            if let Some(pattern) = project.pattern(link.number) {
                for &(a, len) in &link.placements {
                    hits.extend(
                        pattern
                            .notes
                            .iter()
                            .filter(|n| !n.muted() && matches!(n.key, 35 | 36) && n.position < len)
                            .map(|n| a.saturating_add(n.position)),
                    );
                }
            }
        }
    }
    hits.sort_unstable();
    hits.dedup();
    hits
}

pub(super) fn perform(
    notes: &mut Vec<Note>,
    player: Player,
    guide: &guide::Guide,
    kicks: &[u32],
    start: u32,
    end: u32,
    ppq: u16,
    seed: u32,
) {
    let rest_min = u32::from(ppq) * 2;
    for &(a, b) in guide
        .rests
        .iter()
        .filter(|&&(a, b)| b.saturating_sub(a) >= rest_min && a < end && b > start)
    {
        notes.retain_mut(|n| {
            let at = start.saturating_add(n.position);
            if at < a {
                n.length = n.length.min(a - at);
            }
            !(a..b).contains(&at)
        });
    }
    let beat = u32::from(ppq).max(1);
    let voice = player.listen.and_then(|t| guide.by_track.get(&t));
    for note in notes.iter_mut() {
        let t = start.saturating_add(note.position);
        if t >= end {
            continue;
        }
        let pulse = t % beat;
        let mut delta = i64::from(player.timing) * i64::from(beat) / 400;
        if pulse.abs_diff(beat / 2) <= (beat / 10).max(1) {
            delta += i64::from(beat) * i64::from(player.swing) / 600;
        }
        if player.kick > 0 {
            let i = kicks.partition_point(|&k| k < t);
            if let Some(&k) = kicks[i.saturating_sub(1)..kicks.len().min(i + 1)]
                .iter()
                .min_by_key(|&&k| k.abs_diff(t))
                .filter(|&&k| k.abs_diff(t) <= beat / 4)
            {
                delta += (i64::from(k) - i64::from(t)) * i64::from(player.kick) / 100;
            }
        }
        let busy = voice.is_some_and(|v| {
            v.get(v.partition_point(|&pos| pos < t.saturating_sub(beat)))
                .is_some_and(|&pos| pos <= t.saturating_add(beat / 8))
        });
        let rand = t
            .wrapping_mul(2654435761)
            .wrapping_add(seed)
            .rotate_left(13);
        let jitter = (i64::from(rand % 21) - 10) * i64::from(player.variation) / 100;
        let duck = if busy {
            i64::from(player.space) * i64::from(note.velocity) / 180
        } else {
            0
        };
        note.velocity = (i64::from(note.velocity) + jitter - duck).clamp(1, 127) as u8;
        note.position = (i64::from(note.position) + delta + jitter * i64::from(beat) / 500)
            .clamp(0, i64::from(end - start - 1)) as u32;
        note.length = note.length.min(end - start - note.position);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Regenerate,
    Rhythm,
    Fill,
    Simplify,
    Movement,
    Lift,
    Human,
    Lock,
    Unlock,
    Stop,
    Accent,
    Energy,
    Split,
    Move,
    Resize,
    Duplicate,
    Label,
    Chord,
    Transpose,
    Invert,
}
impl Op {
    fn title(self) -> &'static str {
        match self {
            Self::Regenerate => "Regenerate",
            Self::Rhythm => "New rhythm",
            Self::Fill => "Drum fill",
            Self::Simplify => "Simplify",
            Self::Movement => "Movement",
            Self::Lift => "More energy",
            Self::Human => "Humanize",
            Self::Lock => "Lock",
            Self::Unlock => "Unlock",
            Self::Stop => "Stop",
            Self::Accent => "Accent",
            Self::Energy => "Energy",
            Self::Split => "Split",
            Self::Move => "Move",
            Self::Resize => "Resize",
            Self::Duplicate => "Duplicate",
            Self::Label => "Section",
            Self::Chord => "Chord",
            Self::Transpose => "Transpose",
            Self::Invert => "Inversion",
        }
    }
    fn structure(self) -> bool {
        matches!(
            self,
            Self::Split | Self::Move | Self::Resize | Self::Duplicate | Self::Label
        )
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Open,
    Setup,
    Back,
    Slot,
    Save,
    Load,
    Name,
    Toggle(usize),
    Genre,
    Option(usize, u8),
    Add,
    Context(usize, u32, u32),
    ChordAt(u32, u32),
    Point(usize, u32, u32),
    Span(usize, u32, u32, usize, u32, u32, bool, bool),
    SelectAll,
    Page(u8),
    Choose(Op),
    Preview(u8),
    Stop,
    Apply,
    Grid,
    Zoom(bool),
    Pan(bool),
    Suggest(usize),
    Key,
    Quality,
    Shift(i8),
    Label,
    Energy(u32, i8),
    AllTime,
    Undo(bool),
}
pub(super) enum Next {
    Keep,
    Dismiss,
    Dispatch(Hit),
    Route(usize),
}
pub(super) fn pick(app: &mut App, r: usize) {
    let s = &app.state;
    let Some(Body::Arranger(f)) = s.dialogs.last().map(|m| &m.body) else {
        return;
    };
    let Some(v) = &f.band else {
        return;
    };
    let mut picker = crate::route_picker::for_mixer(s);
    picker.band = Some(r);
    picker.current = v.preset.players[r].route.unwrap_or(u16::MAX);
    picker.channel = ROLES[r].into();
    let reachable = crate::mix_assistant::reach_master(&crate::mix_assistant::edges(&s.project));
    for t in &mut picker.tracks {
        t.unavailable = crate::mix_prep::routing::unavailable(s, t.index, &reachable);
    }
    crate::route_picker::show(app, picker);
}
pub(crate) fn picked(app: &mut App, route: Option<u16>) {
    let Some(Body::RoutePicker(picker)) = app.state.dialogs.last().map(|m| &m.body) else {
        return;
    };
    let Some(role) = picker.band else {
        return;
    };
    if route.is_some_and(|id| {
        !picker
            .tracks
            .iter()
            .any(|t| t.index == id && t.unavailable.is_none())
    }) {
        return;
    }
    app.answer(crate::dialog::Reply::Button(crate::dialog::Answer::Ok));
    if let Some(Body::Arranger(f)) = app.state.dialogs.last_mut().map(|m| &mut m.body)
        && let Some(view) = &mut f.band
    {
        view.preset.players[role].route = route;
    }
    app.invalidate();
}

struct Block {
    a: u32,
    b: u32,
    name: String,
    locks: Vec<(u32, u32)>,
    energy: i8,
}
pub(crate) struct View {
    pub(super) setup: bool,
    clip: Option<Clip>,
    preset: Preset,
    slot: usize,
    name: Option<crate::dialog::Field>,
    mask: u8,
    pub(super) from: u32,
    to: u32,
    target: u32,
    op: Op,
    variant: u8,
    page: u8,
    grid: u32,
    offset: u32,
    zoom: u32,
    blocks: [Vec<Block>; PLAYERS],
    energy: Vec<(u32, i8)>,
    key: usize,
    quality: usize,
    shift: i8,
    label: usize,
    history_base: usize,
    history_top: usize,
    last: Option<(usize, u32, std::time::Instant)>,
    pub(super) message: String,
    playing: Option<u8>,
    menu: Option<(f32, f32)>,
}
const QUALITY: [&str; 8] = ["", "m", "7", "maj7", "m7", "dim", "aug", "sus4"];
impl View {
    fn new(s: &State, f: &Form, clip: Option<Clip>) -> Self {
        let mut preset = Preset::default();
        preset.genre = f.cfg.genre;
        let mut blocks: [Vec<Block>; PLAYERS] = Default::default();
        let mut mask = 0;
        for r in 0..PLAYERS {
            if let Some(cfg) = playlist_player(&s.project, r).filter(|c| !c.no_parts) {
                mask |= 1 << r;
                for (sec, (a, b)) in cfg.sections.iter().zip(cfg.ranges(f.bar)) {
                    blocks[r].push(Block {
                        a,
                        b,
                        name: sec.name.clone(),
                        locks: sec.direction.protected.clone(),
                        energy: sec.direction.dynamics[r],
                    });
                }
                let d = &cfg.sections[cfg.focus.1.min(cfg.sections.len() - 1)].direction;
                let mut player = d.band.unwrap_or_else(|| Player::new(r));
                if player.style < 4 || player.style as usize >= PERSONALITIES[r].len() {
                    player.style = d.techniques[r] % 4;
                }
                player.follow = d.strength[r].min(100);
                player.sound = cfg.sound[r];
                player.route = cfg.links.iter().find_map(|l| {
                    Some(
                        s.project
                            .channel(s.project.pattern(l.number)?.notes.first()?.channel)?
                            .mixer_track,
                    )
                });
                preset.players[r] = player;
            } else if let Some(clip) = &clip {
                preset.players[r].listen = vocal(s, clip.track);
            }
        }
        let (from, to) = f.cfg.ranges(f.bar)[f.section];
        if mask != 0 && clip.is_none() {
            preset.mask = mask;
        }
        let offset = f.cfg.grid.floor(from, f.bar);
        let slot = (0..SLOTS).find(|&i| read(i).is_none()).unwrap_or(0);
        let mut view = Self {
            history_base: s.history.done(),
            history_top: s.history.done(),
            setup: clip.is_some(),
            clip,
            preset,
            slot,
            name: None,
            mask: if mask == 0 { 1 << f.edit_role } else { mask },
            from,
            to,
            target: to,
            op: Op::Rhythm,
            variant: 0,
            page: 0,
            grid: 1,
            offset,
            zoom: 16,
            blocks,
            energy: vec![],
            key: f.cfg.key,
            quality: 0,
            shift: 1,
            label: 1,
            last: None,
            message: String::new(),
            playing: None,
            menu: None,
        };
        view.harmony(f);
        view
    }
    fn harmony(&mut self, f: &Form) {
        if let Some(c) = f.chart.iter().rev().find(|c| c.tick <= self.from)
            && let Some((root, quality)) = music::pitch(&c.symbol)
        {
            self.key = root.rem_euclid(12) as usize;
            self.quality = QUALITY.iter().position(|q| *q == quality).unwrap_or(0);
        }
    }
    fn chart(&self, f: &Form, s: &State) -> Vec<Chord> {
        let mut chords = f.chart.clone();
        for c in chord_chart::data(&s.project) {
            let next = chords
                .iter()
                .rev()
                .find(|x| x.tick <= c.end())
                .map(|x| x.symbol.clone());
            chords.retain(|x| x.tick < c.tick || x.tick >= c.end());
            chords.push(Chord {
                tick: c.tick,
                symbol: c.symbol.clone(),
            });
            if let Some(symbol) = next
                && !chords.iter().any(|x| x.tick == c.end())
            {
                chords.push(Chord {
                    tick: c.end(),
                    symbol,
                });
            }
            chords.sort_by_key(|x| x.tick);
        }
        chords
    }
    fn suggestions(&self, f: &Form) -> [(usize, usize); 3] {
        let (root, minor) = f
            .chart
            .iter()
            .rev()
            .find(|c| c.tick <= self.from)
            .and_then(|c| music::pitch(&c.symbol))
            .map_or((f.cfg.key, false), |(r, q)| {
                (
                    r.rem_euclid(12) as usize,
                    q.starts_with('m') && !q.starts_with("maj"),
                )
            });
        if minor {
            [(root, 4), ((root + 3) % 12, 0), (root, 7)]
        } else {
            [(root, 3), ((root + 9) % 12, 1), (root, 7)]
        }
    }
    fn chord(&self) -> String {
        format!("{}{}", music::NAMES[self.key], QUALITY[self.quality])
    }
    pub(crate) fn key(
        &mut self,
        key: &winit::keyboard::Key,
        ctrl: bool,
        alt: bool,
        shift: bool,
    ) -> Option<Action> {
        use winit::keyboard::{Key, NamedKey};
        if let Some(field) = &mut self.name {
            match key {
                Key::Named(NamedKey::Enter) => return Some(Action::Name),
                Key::Named(NamedKey::Escape) => self.name = None,
                _ => {
                    field.key_limited(key, ctrl, alt, shift, 36);
                }
            }
            return None;
        }
        match key {
            Key::Named(NamedKey::Escape) => Some(Action::Back),
            Key::Named(NamedKey::Space) if !self.setup => Some(if self.playing.is_some() {
                Action::Stop
            } else {
                Action::Preview(self.variant)
            }),
            Key::Character(c) if !self.setup && ctrl && c.eq_ignore_ascii_case("z") => {
                Some(Action::Undo(shift))
            }
            _ => None,
        }
    }
    fn change(&mut self, s: &State, r: usize, i: u8) {
        let player = &mut self.preset.players[r];
        match i {
            0 => player.style = (player.style + 1) % PERSONALITIES[r].len() as u8,
            1 => {
                for _ in 0..SOUNDS[r].len() {
                    player.sound = (player.sound + 1) % SOUNDS[r].len();
                    if music::pack_for(r, player.sound).is_none_or(|i| packs::PACKS[i].installed())
                    {
                        break;
                    }
                }
            }
            2 => player.follow = cycle(player.follow),
            3 => player.kick = cycle(player.kick),
            4 => {
                let mut tracks: Vec<_> = pl::clips(s)
                    .iter()
                    .filter(|c| {
                        !c.muted && self.clip.as_ref().is_none_or(|src| src.track != c.track)
                    })
                    .map(|c| c.track)
                    .collect();
                tracks.sort_unstable();
                tracks.dedup();
                player.listen = tracks
                    .into_iter()
                    .find(|&t| player.listen.is_none_or(|a| t > a));
            }
            5 => player.space = cycle(player.space),

            7 => player.swing = cycle(player.swing),
            8 => {
                player.timing = if player.timing >= 40 {
                    -40
                } else {
                    player.timing + 10
                }
            }
            _ => player.variation = cycle(player.variation),
        }
    }
}
fn cycle(v: u8) -> u8 {
    if v >= 100 {
        0
    } else {
        (v / 10 * 10 + 10).min(100)
    }
}

pub(crate) fn from_clip(app: &mut App, index: usize, slot: Option<usize>) -> Option<String> {
    if !visible() || !crate::workspace_visibility::shown(VISIBLE) {
        return None;
    }
    if let Some(i) = slot {
        let preset = load(&app.state, i)?;
        return quick::custom(app, index, preset.mask, Some(preset));
    }
    let c = pl::clips(&app.state).get(index)?.clone();
    if app.state.playlist.arranger_pending.is_some() {
        return Some("Wait for the current player to finish.".into());
    }
    open_workspace(app, Some(c.track), 31, true, Some((c.position, c.end())));
    let mut modal = app.state.dialogs.pop()?;
    if let Body::Arranger(f) = &mut modal.body {
        f.quick_add = false;
        f.band = Some(View::new(&app.state, f, Some(c)));
    }
    app.state.dialogs.push(modal);
    app.invalidate();
    None
}

fn stop(app: &mut App, v: &mut View) {
    if v.playing.take().is_some() {
        app.transport.stop_preview();
    }
}
fn reload(app: &mut App, f: &mut Form, v: &mut View) {
    let s = &app.state;
    f.parked = Default::default();
    f.origin_session = session_data(&s.project).map(str::to_owned);
    f.cfg = playlist_player(&s.project, f.edit_role)
        .unwrap_or_else(|| fresh_player(s, f.cfg.clone(), f.edit_role, None, None));
    f.section = f
        .cfg
        .ranges(f.bar)
        .iter()
        .position(|&(a, b)| (a..b).contains(&v.from))
        .unwrap_or(0);
    f.bar_index = 0;
    f.updating = !f.cfg.no_parts;
    f.previous = None;
    f.draft = None;
    f.draft_links.clear();
    f.notes.clear();
    f.touched.clear();
    f.deleted.clear();
    f.selected = None;
    f.section_undo.clear();
    f.section_redo.clear();
    f.needs_score = false;
    f.chord_editor = Default::default();
    f.player_tab = PlayerTab::Overview;
    v.blocks = View::new(s, f, None).blocks;
    update_chart(f, &s.project);
}
pub(super) fn command(app: &mut App, f: &mut Form, action: Action) -> Next {
    use Action::*;
    if action == Open && visible() && f.independent {
        drafts::save(app, f);
        app.transport.stop_preview();
        f.preview_from = None;
        f.preview_tick = None;
        f.queued_take = None;
        f.band = Some(View::new(&app.state, f, None));
        return Next::Keep;
    }
    let Some(mut v) = f.band.take() else {
        return Next::Keep;
    };
    stop(app, &mut v);
    v.message.clear();
    if v.menu.take().is_some() && action == Back {
        f.band = Some(v);
        return Next::Keep;
    }
    let result = (|| -> Result<Next, String> {
        match action {
            Back if v.setup && v.clip.is_none() => v.setup = false,
            Back if v.clip.is_some() => return Ok(Next::Dismiss),
            Back => return Ok(Next::Dispatch(Hit::PlayerTab(PlayerTab::Overview))),

            Context(r, a, b) => {
                if v.mask & (1 << r) == 0 || a >= v.to || b <= v.from {
                    v.mask = 1 << r;
                    v.from = a;
                    v.to = b;
                }
                v.menu = Some(app.mouse);
                v.page = 0;
            }
            Setup => v.setup = true,
            Slot => v.slot = (v.slot + 1) % SLOTS,
            Save => {
                if let Some(field) = v.name.take() {
                    v.preset.name = field.text.trim().to_owned();
                }
                if v.preset.name.trim().is_empty() || v.preset.mask == 0 {
                    return Err("Name your band and choose at least one player.".into());
                }
                for r in 0..PLAYERS {
                    v.preset.guides[r] = v.preset.players[r]
                        .listen
                        .map(|t| pl::track_name_for_edit(&app.state, t));
                }
                crate::settings_file::write(
                    &slot_key(v.slot),
                    &serde_json::to_string(&v.preset).map_err(|e| e.to_string())?,
                );
                v.message = format!(
                    "Saved {} · Playlist › ML Arranger › My bands",
                    v.preset.name
                );
            }
            Name => {
                if let Some(field) = v.name.take() {
                    v.preset.name = field.text.trim().to_owned();
                } else {
                    v.name = Some(crate::dialog::Field::selected(&v.preset.name))
                }
            }
            Load => {
                v.preset = load(&app.state, v.slot).ok_or("Empty slot")?;
                v.name = None;
            }
            Genre => v.preset.genre = (v.preset.genre + 1) % GENRES.len(),
            Option(r, 6) => return Ok(Next::Route(r)),
            Option(r, i) => v.change(&app.state, r, i),
            Toggle(r) => {
                if v.setup {
                    v.preset.mask ^= 1 << r
                } else {
                    v.mask ^= 1 << r
                }
            }
            Add => {
                let index = pl::clips(&app.state)
                    .iter()
                    .position(|c| Some(c) == v.clip.as_ref())
                    .ok_or("Guide moved. Select it again in the Playlist.")?;
                if v.preset.mask == 0 {
                    return Err("Enable at least one player.".into());
                }
                let msg = quick::custom(app, index, v.preset.mask, Some(v.preset.clone()));
                if app.state.playlist.arranger_pending.is_none() {
                    return Err(msg.unwrap_or_else(|| "Unable to start band.".into()));
                }
                app.state.message = msg;
                return Ok(Next::Dismiss);
            }
            SelectAll => v.mask = if v.mask == 31 { 0 } else { 31 },
            Page(page) => {
                v.page = page;
                v.op = [Op::Rhythm, Op::Split, Op::Chord][page as usize];
            }
            Choose(op) => {
                v.last = None;
                v.op = op;
                v.variant = 0;
                v.target = v.to;
                if op == Op::Energy {
                    v.energy.clear();
                }
            }
            Label => {
                v.op = Op::Label;
                v.label = (v.label + 1) % SECTION_TYPES.len();
            }
            Suggest(i) => {
                (v.key, v.quality) = v.suggestions(f)[i];
                v.op = Op::Chord;
            }
            Key => {
                v.key = (v.key + 1) % 12;
                v.op = Op::Chord;
            }
            Quality => {
                v.quality = (v.quality + 1) % QUALITY.len();
                v.op = Op::Chord;
            }
            Shift(d) => {
                v.shift = (v.shift + d).clamp(-12, 12);
                v.op = Op::Transpose;
            }
            Energy(t, value) => {
                v.op = Op::Energy;
                v.energy.retain(|(a, _)| *a != t);
                v.energy.push((t, value));
                v.energy.sort_unstable();
            }
            Grid => {
                if v.zoom > 64 {
                    v.zoom = 64;
                }
                v.grid = match v.grid {
                    1 => 2,
                    2 => 4,
                    4 => 8,
                    _ => 1,
                };
            }
            Pan(forward) => {
                let span = f.bar.saturating_mul(v.zoom / 2);
                v.offset = if forward {
                    v.offset.saturating_add(span).min(u32::MAX / 2)
                } else {
                    v.offset.saturating_sub(span)
                };
            }
            Zoom(out) => {
                v.zoom = if out {
                    (v.zoom * 2).min(512 / v.grid)
                } else {
                    (v.zoom / 2).max(2)
                };
                v.offset = f.cfg.grid.floor(v.from, f.bar);
            }
            AllTime => {
                let parts = v
                    .blocks
                    .iter()
                    .enumerate()
                    .filter(|(r, _)| v.mask & (1 << r) != 0)
                    .flat_map(|(_, p)| p);
                v.from = parts
                    .clone()
                    .map(|p| p.a)
                    .min()
                    .ok_or("Choose a player with a part.")?;
                v.to = parts.map(|p| p.b).max().unwrap();
                v.target = v.to;
            }
            ChordAt(a, b) => {
                v.from = a;
                v.to = b;
                v.harmony(f);
                v.page = 2;
                v.op = Op::Chord;
                if let Some(c) = v.chart(f, &app.state).iter().find(|c| c.tick == a)
                    && let Some((root, quality)) = music::pitch(&c.symbol)
                {
                    v.key = root.rem_euclid(12) as usize;
                    v.quality = QUALITY.iter().position(|q| *q == quality).unwrap_or(0);
                }
            }
            Span(r, a, b, to, x, y, moved, shift) => {
                let part = v.blocks[r].iter().find(|p| (p.a..p.b).contains(&a));
                if !moved
                    && v.last.is_some_and(|(role, time, at)| {
                        role == r && time == a && at.elapsed().as_millis() < 420
                    })
                    && part.is_some()
                {
                    return Ok(Next::Dispatch(Hit::OverviewPart(r, Some(a))));
                }
                v.last = (!moved).then_some((r, a, std::time::Instant::now()));
                if moved && matches!(v.op, Op::Move | Op::Resize | Op::Duplicate) {
                    let block = part.ok_or("Drag from a section to its new position.")?;
                    v.from = block.a;
                    v.to = block.b;
                    v.target = if v.op == Op::Resize { y } else { x };
                    if shift {
                        v.op = Op::Duplicate;
                    }
                } else if moved {
                    v.from = a.min(x);
                    v.to = b.max(y);
                    if to != r {
                        v.mask = (r.min(to)..=r.max(to)).fold(0, |m, i| m | (1 << i));
                    }
                } else if shift {
                    v.from = v.from.min(a);
                    v.to = v.to.max(b);
                } else if v.op == Op::Split {
                    v.from = a;
                    v.to = b;
                } else if let Some(block) = part {
                    v.from = block.a;
                    v.to = block.b;
                } else {
                    v.from = a;
                    v.to = b;
                }
                if v.mask & (1 << r) == 0 {
                    v.mask = 1 << r;
                }
                if !moved || !matches!(v.op, Op::Move | Op::Resize | Op::Duplicate) {
                    v.target = v.to;
                }
                v.harmony(f);
            }
            Preview(which) => {
                if app.transport.playing() {
                    return Err("Stop song playback before looping a band edit.".into());
                }
                let p = if which == 3 {
                    app.state.project.clone()
                } else {
                    v.variant = which;
                    edit::candidate(app, f, &v)?
                };
                let start = if matches!(v.op, Op::Duplicate | Op::Move) && which != 3 {
                    v.target
                } else {
                    v.from
                };
                let end = if v.op == Op::Resize && which != 3 {
                    v.target
                } else {
                    start.saturating_add(v.to - v.from)
                };
                let length = (p.tempo_map(app.state.tempo).seconds(end as f64)
                    - p.tempo_map(app.state.tempo).seconds(start as f64))
                .max(0.1);
                app.transport.arranger_preview(
                    crate::rack::play_project_with(&app.state, p),
                    start,
                    std::time::Duration::from_secs_f64(length),
                    Default::default(),
                    Some((start, end)),
                );
                v.playing = Some(which);
            }
            Apply => {
                let project = edit::candidate(app, f, &v)?;
                let view = (
                    app.state.playlist.pos,
                    app.state.playlist.row_h,
                    app.state.playlist_bar_w,
                    app.state.playlist_scroll,
                );
                apply(app, project, None);
                v.history_top = app.state.history.done();
                (
                    app.state.playlist.pos,
                    app.state.playlist.row_h,
                    app.state.playlist_bar_w,
                    app.state.playlist_scroll,
                ) = view;
                if matches!(v.op, Op::Move | Op::Duplicate) {
                    v.to = v.target + (v.to - v.from);
                    v.from = v.target;
                    v.target = v.to;
                }
                if v.op == Op::Resize {
                    v.to = v.target;
                }
                reload(app, f, &mut v);
                v.message = format!("{} applied · Undo restores the previous band", v.op.title());
            }
            Undo(redo) => {
                let s = &mut app.state;
                if s.history.done() < v.history_base
                    || s.history.done() > v.history_top
                    || !redo && s.history.done() == v.history_base
                    || redo && s.history.done() == v.history_top
                {
                    return Err("No more band edits in this session.".into());
                }
                if redo {
                    history::redo(s);
                } else {
                    history::undo(s);
                }
                app.sync_wrapped();
                app.sync_live();
                reload(app, f, &mut v);
            }
            _ => {}
        }
        Ok(Next::Keep)
    })();
    let next = result.unwrap_or_else(|e| {
        v.message = e;
        Next::Keep
    });
    if matches!(next, Next::Keep | Next::Route(_)) {
        f.band = Some(v);
    }
    next
}
pub(super) fn paint(ui: &mut Ui, r: Rect, s: &State, f: &Form, v: &View) {
    panel::paint(ui, r, s, f, v);
}
