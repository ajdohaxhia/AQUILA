// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Same-block instrument event routing. An emitter finishes before its receiver can start.
use super::notes::Note;
use os_model::{ChannelKind, Project};

#[derive(Debug)]
pub(super) struct Routes {
    inputs: Vec<(u16, ChannelKind, Option<u16>)>,
    pub order: Vec<usize>,
    pub dest: Vec<Option<usize>>,
    pub held: Vec<u128>,
}

pub(super) fn keys(mut bits: u128) -> impl Iterator<Item = u8> {
    std::iter::from_fn(move || {
        if bits == 0 {
            return None;
        }
        let key = bits.trailing_zeros() as u8;
        bits &= bits - 1;
        Some(key)
    })
}

impl Routes {
    pub fn new(project: &Project) -> Self {
        let inputs: Vec<_> = project
            .channels
            .iter()
            .map(|c| (c.index, c.kind, c.misc.note_destination))
            .collect();
        let dest: Vec<_> = inputs
            .iter()
            .map(|&(src, _, target)| {
                let target = target?;
                if !project.can_send_plugin_notes(src, target) {
                    return None;
                }
                project.channels.iter().position(|c| c.index == target)
            })
            .collect();
        let mut order: Vec<_> = (0..inputs.len()).collect();
        if dest.iter().any(Option::is_some) {
            let mut upstream = vec![0; inputs.len()];
            for &target in dest.iter().flatten() {
                upstream[target] += 1;
            }
            let mut ready: std::collections::BTreeSet<_> = order
                .iter()
                .copied()
                .filter(|&i| upstream[i] == 0)
                .collect();
            order.clear();
            while let Some(src) = ready.pop_first() {
                order.push(src);
                if let Some(target) = dest[src] {
                    upstream[target] -= 1;
                    if upstream[target] == 0 {
                        ready.insert(target);
                    }
                }
            }
        }
        Self {
            held: vec![0; inputs.len()],
            inputs,
            order,
            dest,
        }
    }
    pub fn matches(&self, project: &Project) -> bool {
        self.inputs.iter().copied().eq(project
            .channels
            .iter()
            .map(|c| (c.index, c.kind, c.misc.note_destination)))
    }
    pub fn release(&mut self, pending: &mut Vec<(usize, Note)>) {
        for (src, held) in self.held.iter_mut().enumerate().filter(|(_, h)| **h != 0) {
            if let Some(dest) = self.dest[src] {
                pending.extend(keys(std::mem::take(held)).map(|k| (dest, Note::Off(k))));
            }
        }
    }
}
