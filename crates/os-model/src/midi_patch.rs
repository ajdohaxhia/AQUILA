// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Independent, project-local MIDI connections. Device names are the same keys used by MIDI settings.
use crate::{Project, modulation::Owner};
use serde::{Deserialize, Serialize};
pub const LIMIT: usize = 512;
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Source {
    Device(String),
    Plugin(Owner),
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub from: Source,
    pub to: Owner,
    #[serde(default)]
    pub filter: Filter,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Filter {
    pub bypass: bool,
    pub channel: u8,
    pub output: u8,
    pub low: u8,
    pub high: u8,
    pub min: u8,
    pub max: u8,
    pub transpose: i8,
    pub gain: u16,
    pub enabled: u8,
}
impl Default for Filter {
    fn default() -> Self {
        Self {
            bypass: false,
            channel: 0,
            output: 0,
            low: 0,
            high: 127,
            min: 1,
            max: 127,
            transpose: 0,
            gain: 100,
            enabled: 127,
        }
    }
}
impl Filter {
    pub fn valid(self) -> bool {
        self.channel <= 16
            && self.output <= 16
            && self.low <= self.high
            && self.high <= 127
            && self.min > 0
            && self.min <= self.max
            && self.max <= 127
            && self.gain <= 200
            && self.gain > 0
            && (-48..=48).contains(&self.transpose)
    }
    // An off has no attack velocity. Keep key/channel filters identical in both directions.
    pub fn apply(self, [mut status, mut a, mut b]: [u8; 3]) -> Option<[u8; 3]> {
        if self.bypass || self.channel != 0 && self.channel != (status & 15) + 1 {
            return None;
        }
        let bit = match status & 0xf0 {
            0x80 | 0x90 => 1,
            0xb0 if a == 64 => 2,
            0xe0 => 4,
            0xa0 | 0xd0 => 8,
            0xb0 if a == 1 => 16,
            0xb0 => 32,
            0xc0 => 64,
            _ => return None,
        };
        if self.enabled & bit == 0 {
            return None;
        }
        if matches!(status & 0xf0, 0x80 | 0x90 | 0xa0) {
            if a < self.low || a > self.high {
                return None;
            }
            a = a.checked_add_signed(self.transpose).filter(|v| *v <= 127)?;
            if status & 0xf0 == 0x90 && b > 0 {
                if b < self.min || b > self.max {
                    return None;
                }
                b = ((u32::from(b) * u32::from(self.gain) + 50) / 100).clamp(1, 127) as u8;
            }
        }
        if (1..=16).contains(&self.output) {
            status = (status & 0xf0) | (self.output - 1);
        }
        Some([status, a, b])
    }
}
pub fn remap(links: &mut Vec<Link>, f: impl Fn(Owner) -> Option<Owner>) {
    links.retain_mut(|link| {
        let Some(to) = f(link.to) else { return false };
        link.to = to;
        if let Source::Plugin(src) = &mut link.from {
            let Some(next) = f(*src) else { return false };
            *src = next;
        }
        true
    })
}
pub fn valid(p: &Project, l: &Link) -> bool {
    l.to.exists(p)
        && l.filter.valid()
        && match &l.from {
            Source::Device(d) => {
                !d.is_empty() && d.len() <= 512 && matches!(l.to, Owner::Channel(_))
            }
            Source::Plugin(s) => s.exists(p) && *s != l.to,
        }
}
/// Include manual ports and note-only paths in the same graph as direct sends.
pub fn manual(p: &Project) -> Vec<(Owner, Owner)> {
    let mut listeners = std::collections::BTreeMap::<u8, Vec<Owner>>::new();
    let mut outputs = Vec::new();
    let mut edges = Vec::new();
    let mut add = |o, m: crate::PluginMidiPorts| {
        if let Some(i) = m.input {
            listeners.entry(i).or_default().push(o);
        }
        if let Some(i) = m.output {
            outputs.push((o, i));
        }
    };
    for c in &p.channels {
        let o = Owner::Channel(c.index);
        add(o, c.misc.midi);
        if let Some(d) = c.misc.note_destination {
            edges.push((o, Owner::Channel(d)));
        }
    }
    for t in &p.mixer {
        for (k, s) in t.slots.iter().enumerate() {
            if let Some(s) = s {
                add(Owner::Effect(t.index, k as u8), s.midi);
            }
        }
    }
    for (o, i) in outputs {
        if let Some(v) = listeners.get(&i) {
            edges.extend(v.iter().map(|d| (o, *d)));
        }
    }
    edges
}
pub fn cycle(edges: &[(Owner, Owner)], src: Owner, dest: Owner) -> bool {
    let mut seen = std::collections::HashSet::new();
    let mut pending = vec![dest];
    while let Some(n) = pending.pop() {
        if n == src {
            return true;
        }
        if seen.insert(n) {
            pending.extend(edges.iter().filter(|e| e.0 == n).map(|e| e.1));
        }
    }
    false
}
