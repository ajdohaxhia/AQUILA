// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use std::collections::HashMap;
type Signature = Vec<(Owner, os_model::PluginMidiPorts, Option<u16>)>;
fn configuration(
    p: &Project,
) -> impl Iterator<Item = (Owner, os_model::PluginMidiPorts, Option<u16>)> + '_ {
    p.channels
        .iter()
        .map(|c| {
            (
                Owner::Channel(c.index),
                c.misc.midi,
                c.misc.note_destination,
            )
        })
        .chain(p.mixer.iter().flat_map(|t| {
            t.slots.iter().enumerate().filter_map(move |(k, f)| {
                Some((Owner::Effect(t.index, k as u8), f.as_ref()?.midi, None))
            })
        }))
}
struct Pulse {
    row: usize,
    slot: Option<usize>,
    port: Option<u8>,
    raw: u64,
    time: Option<Instant>,
}
impl Pulse {
    fn read(&self) -> u64 {
        os_engine::engine::port_trace(self.row, self.slot, self.port.is_none())
    }
}
pub(super) struct Legacy {
    config: Signature,
    paths: HashMap<(Owner, Owner), Pulse>,
}
impl Legacy {
    pub(super) fn new(p: &Project) -> Self {
        let config: Signature = configuration(p).collect();
        let mut paths = HashMap::new();
        let mut accepted = vec![];
        // The engine installs notes first. Numbered ports supersede a notes-only
        // path to the same target and suppress feedback in project order.
        for (src, dst) in patch::manual(p) {
            let (r, slot) = match src {
                Owner::Channel(id) => (row(p, id).unwrap(), None),
                Owner::Effect(t, k) => (
                    p.mixer.iter().position(|v| v.index == t).unwrap(),
                    Some(k as usize),
                ),
            };
            let ports = |o| config.iter().find(|c| c.0 == o).map(|c| c.1);
            let port = ports(src)
                .and_then(|v| v.output)
                .filter(|v| ports(dst).and_then(|m| m.input) == Some(*v));
            if port.is_none()
                && !matches!((src,dst),(Owner::Channel(a),Owner::Channel(b)) if p.can_send_plugin_notes(a,b))
            {
                continue;
            }
            if patch::cycle(&accepted, src, dst) {
                continue;
            }
            accepted.push((src, dst));
            let mut pulse = Pulse {
                row: r,
                slot,
                port,
                raw: 0,
                time: None,
            };
            pulse.raw = pulse.read();
            paths.insert((src, dst), pulse);
        }
        Self { config, paths }
    }
    pub(super) fn sample(&mut self, p: &Project) {
        if !configuration(p).eq(self.config.iter().copied()) {
            *self = Self::new(p);
        }
        for t in self.paths.values_mut() {
            let v = t.read();
            if t.raw != v {
                t.raw = v;
                if t.port.is_none_or(|port| port == v.to_le_bytes()[3]) {
                    t.time = Some(Instant::now());
                }
            }
        }
    }
    pub(super) fn changed(&self, last: Instant) -> bool {
        self.paths.values().any(|t| {
            t.raw != t.read()
                || t.time.is_some_and(|at| {
                    last.saturating_duration_since(at).as_millis() < 320
                        && at.elapsed().as_millis() >= 320
                })
        })
    }
    pub(super) fn live(&self, src: &Source, dst: Owner) -> bool {
        let Source::Plugin(src) = src else {
            return false;
        };
        self.paths
            .get(&(*src, dst))
            .and_then(|t| t.time)
            .is_some_and(|v| v.elapsed().as_millis() < 320)
    }
}
fn describe([s, a, b]: [u8; 3]) -> String {
    let kind = match s & 0xf0 {
        0x80 => format!("Off {a}"),
        0x90 if b == 0 => format!("Off {a}"),
        0x90 => format!("Note {a} vel {b}"),
        0xb0 => format!("CC {a} = {b}"),
        0xc0 => format!("Program {a}"),
        0xd0 => format!("Pressure {a}"),
        0xa0 => format!("Key {a} pressure {b}"),
        0xe0 => format!("Bend {}", (b as i32 * 128 + a as i32) - 8192),
        _ => "MIDI".to_owned(),
    };
    format!("Ch {} {kind}", (s & 15) + 1)
}
fn repair(mut f: Filter, [s, a, b]: [u8; 3]) -> Option<(&'static str, Filter)> {
    let msg = if f.bypass {
        f.bypass = false;
        "Bypassed · Enable route"
    } else if f.channel != 0 && f.channel != (s & 15) + 1 {
        f.channel = 0;
        "Channel blocked · Accept all channels"
    } else {
        let bit = match s & 0xf0 {
            0x80 | 0x90 => 1,
            0xb0 if a == 64 => 2,
            0xe0 => 4,
            0xa0 | 0xd0 => 8,
            0xb0 if a == 1 => 16,
            0xb0 => 32,
            0xc0 => 64,
            _ => return None,
        };
        if f.enabled & bit == 0 {
            f.enabled |= bit;
            "Message type blocked · Allow this type"
        } else if matches!(s & 0xf0, 0x80 | 0x90 | 0xa0) && (a < f.low || a > f.high) {
            f.low = f.low.min(a);
            f.high = f.high.max(a);
            "Outside key range · Include this key"
        } else if matches!(s & 0xf0, 0x80 | 0x90 | 0xa0)
            && !(0..=127).contains(&(a as i16 + f.transpose as i16))
        {
            f.transpose = 0;
            "Transposed key outside MIDI range · Reset transpose"
        } else if s & 0xf0 == 0x90 && b != 0 && (b < f.min || b > f.max) {
            f.min = f.min.min(b);
            f.max = f.max.max(b);
            "Outside velocity range · Include this velocity"
        } else {
            return None;
        }
    };
    Some((msg, f))
}
impl Panel {
    pub(super) fn signal_rows(
        &self,
        p: &Project,
        m: &crate::midi_play::Play,
        rows: &mut Vec<(String, Hit, bool)>,
    ) {
        for (i, l) in p.midi_links.iter().enumerate() {
            let sample = match &l.from {
                Source::Device(_) => m.trace.get(&i).map(|&(_, v, tag)| (v, tag)),
                _ => self.traces.get(i).filter(|t| t.1).map(|t| {
                    let v = t.0.to_le_bytes();
                    ([v[0], v[1], v[2]], v[3])
                }),
            };
            let mut fix = None;
            let info = if !l.to.exists(p) {
                "Missing destination".into()
            } else if l.filter.bypass {
                fix = repair(l.filter, [0; 3]);
                "Bypassed".into()
            } else if let Some((raw, tag)) = sample {
                let input = describe(raw);
                match (tag, l.filter.apply(raw)) {
                    (2, _) => format!("{input} · Duplicate suppressed"),
                    (1, Some(v)) => format!("{input} → {}", describe(v)),
                    _ => {
                        fix = repair(l.filter, raw);
                        format!("{input} · Filtered")
                    }
                }
            } else {
                "Waiting for a note or controller".into()
            };
            rows.push((
                format!("{} → {}    ·    {info}", source(p, &l.from), label(p, l.to)),
                Hit::Edit(i),
                self.live(m, i),
            ));
            if let Some((msg, f)) = fix {
                rows.push((format!("    {msg}"), Hit::Fix(i, f), false));
            }
        }
        for (a, d) in patch::manual(p) {
            let Some(t) = self.legacy.paths.get(&(a, d)) else {
                continue;
            };
            let kind = t
                .port
                .map_or_else(|| "Notes only".into(), |v| format!("Port {v}"));
            let v = t.raw.to_le_bytes();
            let event = if t.time.is_some() {
                describe([v[0], v[1], v[2]])
            } else {
                "Waiting for MIDI".into()
            };
            let key = match a {
                Owner::Channel(_) => t.row,
                Owner::Effect(track, k) => crate::plugins::fx_key(track, k),
            };
            rows.push((
                format!(
                    "{kind}   ·   {} → {}   ·   {event}",
                    label(p, a),
                    label(p, d)
                ),
                if t.port.is_some() {
                    Hit::Port(key, true)
                } else {
                    Hit::Notes(key)
                },
                self.legacy.live(&Source::Plugin(a), d),
            ));
        }
    }
}
