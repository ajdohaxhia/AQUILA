// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Plan the entire routing graph before touching mixer tracks or channel assignments.
use super::*;
use crate::mix_assistant::{edges, reach_master};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Keep,
    New,
    Template,
}

#[derive(Default)]
pub(super) struct Plan {
    pub selectable: BTreeSet<u16>,
    pub tracks: BTreeMap<u16, u16>,
    pub names: BTreeMap<u16, String>,
    pub outputs: BTreeMap<u16, u16>,
    pub error: Option<String>,
}

impl Plan {
    pub fn path(&self, s: &State, input: u16) -> String {
        let mut path = vec![];
        let mut seen = BTreeSet::new();
        let mut n = input;
        while seen.insert(n) {
            if n == 0 {
                path.push("Master".to_string());
                break;
            }
            if self.names.contains_key(&n) {
                path.push(format!("+{n} {}", self.names[&n]));
            } else {
                path.push(format!("{n} {}", mixer::name(s, n)));
            }
            if let Some(&next) = self.outputs.get(&n) {
                n = next;
            } else if self.names.contains_key(&n) {
                n = 0;
            } else if let Some(track) = mixer::track(s, n) {
                let mut outs = track
                    .routes
                    .iter()
                    .filter(|&&id| mixer::send(s, n, id).is_some_and(|v| v > 0.));
                let Some(&next) = outs.next() else { break };
                if outs.next().is_some() {
                    let extra = track
                        .routes
                        .iter()
                        .filter(|&&id| id != next && mixer::send(s, n, id).is_some_and(|v| v > 0.))
                        .map(|&id| mixer::name(s, id))
                        .collect::<Vec<_>>()
                        .join(", ");
                    path.last_mut().unwrap().push_str(&format!(" (+{extra})"));
                }
                n = next;
            } else {
                break;
            }
        }
        path.join(" → ")
    }
}

// One Channel Rack source can feed several clips. Never split the routing
// of a shared channel when only part of its use is in the review.
fn eligible<'a>(s: &State, f: &'a Form) -> BTreeMap<u16, &'a Row> {
    let mut sources = BTreeMap::new();
    for row in &f.rows {
        let ch = &row.source.channel;
        let old = ch.mixer_track;
        if row.include
            && ready(row).is_some()
            && !s.project.clip_fx_channels.contains(&ch.index)
            && (old == 0
                || old <= mixer::inserts(s)
                    && !mixer::locked(s, old)
                    && !s.mixer.recording.armed.contains(&old)
                    && !s.mixer.recording.inputs.contains_key(&old)
                    && mixer::track(s, old).is_some_and(|m| !m.clip_fx))
        {
            sources.entry(ch.index).or_insert(row);
        }
    }
    for a in &s.project.arrangements {
        for (i, c) in a.clips.iter().enumerate() {
            let ClipSource::Channel(id) = c.source else {
                continue;
            };
            if sources.contains_key(&id)
                && (a.number != f.arrangement
                    || !f
                        .rows
                        .binary_search_by_key(&i, |r| r.source.index)
                        .ok()
                        .is_some_and(|k| f.rows[k].include && ready(&f.rows[k]).is_some())
                    || crate::playlist_links::linked_output(s, c.track).is_some()
                    || crate::playlist_links::sample_output(s, c.track).is_some())
            {
                sources.remove(&id);
            }
        }
    }
    sources
}

fn group(role: Role) -> Option<usize> {
    use Role::*;
    match role {
        Drums | DrumBus | Kick | Snare | SnareTop | SnareBottom | Overheads => Some(0),
        LeadVocal | BackingVocal | VocalBus => Some(1),
        Bass | BassBus | Lead | Pad | Music | AcousticGuitar | ElectricGuitar | DistortedGuitar
        | InstrumentBus => Some(2),
        _ => None,
    }
}

pub(super) const BUSES: [&str; 4] = ["Drum Bus", "Vocal Bus", "Instrument Bus", "Mix Bus"];

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .filter_map(|word| {
            Some(
                match word {
                    "vox" | "voice" | "vocals" => "vocal",
                    "gtr" | "git" | "guitars" => "guitar",
                    "piano" | "keyboard" => "keys",
                    "dbl" | "doubles" => "double",
                    "left" => "l",
                    "right" => "r",
                    "acu" | "ac" => "acoustic",
                    "snares" | "snr" => "snare",
                    "drum" | "drm" => "drums",
                    "track" | "stem" | "audio" | "wav" => return None,
                    _ => word,
                }
                .to_owned(),
            )
        })
        .collect()
}

fn label(row: &Row) -> &str {
    if row.name.trim().is_empty() {
        &row.original_name
    } else {
        row.name.trim()
    }
}

fn role(row: &Row) -> Role {
    Role::guess(
        if row.role.trim().is_empty() {
            label(row)
        } else {
            &row.role
        },
        false,
    )
}

struct Strip {
    id: u16,
    name: String,
    words: Vec<String>,
    role: Role,
}

impl Strip {
    fn score(&self, name: &str, tokens: &[String], role: Role) -> usize {
        if self.name.eq_ignore_ascii_case(name) {
            return 1000;
        }
        if tokens.is_empty() {
            return 0;
        }
        if self.words == tokens {
            return 900;
        }
        let shared = tokens
            .iter()
            .filter(|word| word.len() > 1 && self.words.contains(word))
            .count();
        let same = role != Role::Unknown && self.role == role;
        let specific = !matches!(role, Role::Music | Role::Drums | Role::General);
        if shared == 0 && !(same && specific) {
            return 0;
        }
        if group(role).is_some() && group(self.role).is_some() && group(role) != group(self.role) {
            return 0;
        }
        if !same
            && matches!(role, Role::LeadVocal | Role::BackingVocal)
            && matches!(self.role, Role::LeadVocal | Role::BackingVocal)
        {
            return 0;
        }
        let side = tokens
            .iter()
            .any(|w| matches!(w.as_str(), "l" | "r") && self.words.contains(w));
        50 * shared + 35 * usize::from(same) + 10 * usize::from(side)
    }
}

impl Plan {
    /// Select input strips, leaving all downstream routing, sends and processors intact.
    fn template(&mut self, s: &State, f: &Form, rows: &BTreeMap<u16, &Row>) -> BTreeMap<u16, u16> {
        let reachable = reach_master(&edges(&s.project));
        let occupied: BTreeSet<_> = s
            .project
            .channels
            .iter()
            .map(|ch| ch.mixer_track)
            .chain(
                s.project
                    .arrangements
                    .iter()
                    .flat_map(|a| a.tracks.iter())
                    .flat_map(|t| [t.attached_mixer, t.comp])
                    .flatten(),
            )
            .collect();
        // The factory template feeds Main Vox and E-Git from separate REC
        // strips. An unused recording input does not make the destination a bus.
        let receivers: BTreeSet<_> = s
            .project
            .mixer
            .iter()
            .filter(|m| {
                let input = m.index;
                occupied.contains(&input)
                    || mixer::locked(s, input)
                    || s.mixer.recording.armed.contains(&input)
                    || s.mixer.recording.inputs.contains_key(&input)
                    || !m.name.as_deref().is_some_and(|label| {
                        words(label)
                            .iter()
                            .any(|w| matches!(w.as_str(), "rec" | "record" | "recording"))
                    })
                    || mixer::receives(s, input)
            })
            .flat_map(|m| m.routes.iter().copied())
            .collect();
        let mut strips = Vec::new();
        let mut buses = BTreeMap::new();
        for m in &s.project.mixer {
            let id = m.index;
            let name = m.name.as_deref().unwrap_or("").trim();
            if id == 0
                || id > mixer::inserts(s)
                || m.clip_fx
                || !reachable.contains(&id)
                || mixer::locked(s, id)
                || s.mixer.recording.armed.contains(&id)
                || s.mixer.recording.inputs.contains_key(&id)
                || (name.is_empty() && m.routes == [0] && m.slots.iter().all(Option::is_none))
            {
                continue;
            }
            let tokens = words(name);
            if tokens.iter().any(|w| {
                matches!(
                    w.as_str(),
                    "rec"
                        | "record"
                        | "recording"
                        | "metronome"
                        | "click"
                        | "cue"
                        | "monitor"
                        | "fx"
                        | "send"
                        | "aux"
                )
            }) {
                continue;
            }
            let role = Role::guess(name, false);
            if role.is_bus() || receivers.contains(&id) || tokens.iter().any(|w| w == "mix") {
                // A new fallback strip may feed a clearly named main group,
                // never a nested submix or an effects return.
                let key = match tokens.join(" ").as_str() {
                    "drums mix" | "drums bus" => 0,
                    "vocal mix" | "vocal bus" => 1,
                    "instrument mix" | "instruments mix" | "instrument bus" | "instruments bus"
                    | "music bus" => 2,
                    "mix bus" | "main mix bus" | "premaster" => 3,
                    "bass mix" | "bass bus" => 4,
                    _ => continue,
                };
                buses.entry(key).or_insert(id);
                continue;
            }
            // Never share a source input. Existing buses, including the
            // factory Mix Bus with its default sampler, accept downstream sends.
            if role != Role::Return && !occupied.contains(&id) {
                strips.push(Strip {
                    id,
                    role,
                    name: name.into(),
                    words: tokens,
                });
            }
        }
        let mut used: BTreeSet<_> = self.tracks.values().copied().collect();
        let mut scores = Vec::new();
        for (&ch, &row) in rows {
            if f.overrides.contains_key(&ch) {
                continue;
            }
            let name = if row.manual_role && !row.role.is_empty() {
                &row.role
            } else {
                label(row)
            };
            let tokens = words(name);
            let role = role(row);
            for t in &strips {
                if t.name.is_empty() {
                    continue;
                }
                let score = t.score(name, &tokens, role);
                if score > 0 {
                    scores.push((std::cmp::Reverse(score), ch, t.id));
                }
            }
        }
        // Reserve exact names before broader role matches, regardless of Playlist order.
        scores.sort_unstable();
        for (_, ch, id) in scores {
            if !self.tracks.contains_key(&ch) && used.insert(id) {
                self.tracks.insert(ch, id);
            }
        }
        rows.iter()
            .filter_map(|(&ch, &row)| {
                let role = role(row);
                let bus = (role == Role::Bass)
                    .then(|| buses.get(&4))
                    .flatten()
                    .or_else(|| group(role).and_then(|i| buses.get(&i)))
                    .or_else(|| buses.get(&3))?;
                Some((ch, *bus))
            })
            .collect()
    }
}

/// Direct picks may share a destination or use a bus. Never change that
/// destination's name, processors or sends as part of automatic grouping.
pub(crate) fn unavailable(s: &State, id: u16, reachable: &BTreeSet<u16>) -> Option<&'static str> {
    let Some(t) = mixer::track(s, id).filter(|m| !m.clip_fx && id <= mixer::inserts(s)) else {
        return Some("Unavailable mixer track");
    };
    if mixer::locked(s, id) {
        Some("Locked mixer track")
    } else if s.mixer.recording.armed.contains(&id) || s.mixer.recording.inputs.contains_key(&id) {
        Some("Recording input")
    } else if !t.enabled {
        Some("Muted mixer track")
    } else if !reachable.contains(&id) {
        Some("Outside the Master mix")
    } else {
        None
    }
}

pub(super) fn plan(s: &State, f: &Form) -> Plan {
    let mut plan = Plan::default();
    if s.project.mixer.len() < 2 {
        return plan;
    }
    let mut rows = eligible(s, f);
    plan.selectable.extend(rows.keys().copied());
    // Reassign controls bulk routing only. An explicit choice moves one source.
    rows.retain(|ch, row| {
        f.overrides.contains_key(ch)
            || (f.mode != Mode::Keep && (row.source.channel.mixer_track == 0 || f.reassign))
    });
    if rows.is_empty() {
        return plan;
    }
    if !f.overrides.is_empty() {
        let reachable = reach_master(&edges(&s.project));
        for (&ch, choice) in &f.overrides {
            if !rows.contains_key(&ch) {
                continue;
            }
            if let Destination::Track(id) = *choice {
                if let Some(reason) = unavailable(s, id, &reachable) {
                    plan.error = Some(format!(
                        "Track {id} · {reason}. Choose another destination."
                    ));
                    return plan;
                }
                plan.tracks.insert(ch, id);
            }
        }
    }
    let existing = if f.mode == Mode::Template {
        plan.template(s, f, &rows)
    } else {
        BTreeMap::new()
    };
    if plan.tracks.len() == rows.len() {
        return plan;
    }
    let reserved: BTreeSet<_> = plan.tracks.values().copied().collect();
    let last = mixer::inserts(s);
    let mut free = (1..=last)
        .filter(|&n| !reserved.contains(&n) && crate::sample_route::unused(s, n))
        .chain(last.saturating_add(1)..=os_model::target::MAX_MIXER_INSERT);
    let mut groups = [None; 4];
    for (&ch, &row) in &rows {
        if plan.tracks.contains_key(&ch) {
            continue;
        }
        let Some(n) = free.next() else {
            return capacity(plan.selectable);
        };
        plan.tracks.insert(ch, n);
        let name = if f.names {
            label(row)
        } else {
            &row.original_name
        };
        plan.names.insert(n, name.to_owned());
        if let Some(&output) = existing.get(&ch) {
            plan.outputs.insert(n, output);
        }
        if f.mode == Mode::New
            && let Some(i) = group(role(row))
            && f.buses[i]
        {
            groups[i] = Some(0);
        }
    }
    if f.mode == Mode::New {
        if f.buses[3] {
            groups[3] = Some(0);
        }
        for (i, bus) in groups.iter_mut().enumerate() {
            if bus.is_some() {
                let Some(n) = free.next() else {
                    return capacity(plan.selectable);
                };
                *bus = Some(n);
                plan.names.insert(n, BUSES[i].into());
            }
        }
        for (&ch, &row) in &rows {
            if f.overrides
                .get(&ch)
                .is_some_and(|v| matches!(v, Destination::Track(_)))
            {
                continue;
            }
            let dest = group(role(row)).and_then(|i| groups[i]).or(groups[3]);
            if let Some(n) = dest {
                plan.outputs.insert(plan.tracks[&ch], n);
            }
        }
        if let Some(mix) = groups[3] {
            for &n in groups[..3].iter().flatten() {
                plan.outputs.insert(n, mix);
            }
        }
    }
    plan
}

fn capacity(selectable: BTreeSet<u16>) -> Plan {
    Plan {
        selectable,
        error: Some("Not enough available mixer inserts. Exclude stems or turn off a bus.".into()),
        ..Plan::default()
    }
}
