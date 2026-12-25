// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Host parameters for plugins whose original patch format also stores their controls.

use std::collections::BTreeSet;
use std::sync::{Arc, atomic::{AtomicU64, Ordering}};

use nih_plug::prelude::*;
use nih_plug::wrapper::state::ParamValue;

use crate::live::LiveEdits;

pub struct Bank {
    controls: Vec<IntParam>,
    live: LiveEdits,
    revision: Arc<AtomicU64>,
}

fn id(index: usize) -> String {
    format!("control-{index}")
}

impl Bank {
    pub fn new(controls: impl IntoIterator<Item = IntParam>) -> Self {
        let revision = Arc::new(AtomicU64::new(1));
        let controls = controls.into_iter().map(|p| {
            let revision = revision.clone();
            p.with_callback(Arc::new(move |_| { revision.fetch_add(1, Ordering::Release); }))
        }).collect();
        Self { controls, live: LiveEdits::default(), revision }
    }

    pub fn map(&self) -> Vec<(String, ParamPtr, String)> {
        self.controls.iter().enumerate().map(|(i, p)| (id(i), p.as_ptr(), String::new())).collect()
    }

    pub fn len(&self) -> usize { self.controls.len() }

    pub fn revision(&self) -> u64 { self.revision.load(Ordering::Acquire) }

    pub fn clear_edits(&self) {
        self.live.clear();
        self.revision.fetch_add(1, Ordering::Release);
    }

    fn preview(&self, index: usize, value: i32) -> i32 {
        let p = &self.controls[index];
        let value = p.preview_plain(p.preview_normalized(value));
        self.live.set(p.as_ptr(), p.preview_normalized(value));
        self.revision.fetch_add(1, Ordering::Release);
        value
    }

    pub fn preview_state(&self, value: impl Fn(usize) -> i32) {
        self.clear_edits();
        for index in 0..self.controls.len() {
            self.preview(index, value(index));
        }
    }

    pub fn override_of(&self, index: usize, stored: i32) -> Option<i32> {
        let p = &self.controls[index];
        let value = self.live.value(p);
        // An imported patch can store an out-of-range value. Preserve it until a host edit actually differs.
        (value != p.preview_plain(p.preview_normalized(stored))).then_some(value)
    }
}

/// Give any missing control its legacy patch value, including when loading a preset over another one.
pub fn migrate(state: &mut PluginState, count: usize, value: impl Fn(usize) -> i32) {
    for index in 0..count {
        state.params.entry(id(index)).or_insert_with(|| ParamValue::I32(value(index)));
    }
}

/// Recover edits made by the host when exporting the original plugin state.
pub fn exported(state: &PluginState, index: usize, stored: i32) -> Option<i32> {
    match state.params.get(&id(index)) {
        Some(ParamValue::I32(value)) if *value != stored => Some(*value),
        _ => None,
    }
}

#[derive(Default)]
pub struct Editor {
    ctx: Option<Arc<dyn GuiContext>>,
    previous: Vec<i32>,
    active: BTreeSet<usize>,
}

impl Editor {
    pub fn connect(&mut self, ctx: Arc<dyn GuiContext>) { self.ctx = Some(ctx); }

    pub fn sync(&mut self, count: usize, value: impl FnMut(usize) -> i32) {
        self.previous.clear();
        self.previous.extend((0..count).map(value));
    }

    pub fn edited(&mut self, bank: &Bank, dragging: bool, value: impl Fn(usize) -> i32) {
        for (i, previous) in self.previous.iter_mut().enumerate() {
            let updated = value(i);
            if *previous == updated { continue; }
            *previous = updated;
            let p = &bank.controls[i];
            let value = bank.preview(i, updated);
            if let Some(ctx) = &self.ctx {
                let setter = ParamSetter::new(ctx.as_ref());
                if !dragging || self.active.insert(i) {
                    setter.begin_set_parameter(p);
                }
                setter.set_parameter(p, value);
                if !dragging {
                    setter.end_set_parameter(p);
                }
            }
        }
    }

    pub fn end(&mut self, bank: &Bank) {
        if let Some(ctx) = &self.ctx {
            let setter = ParamSetter::new(ctx.as_ref());
            for index in std::mem::take(&mut self.active) {
                setter.end_set_parameter(&bank.controls[index]);
            }
        }
    }
}
