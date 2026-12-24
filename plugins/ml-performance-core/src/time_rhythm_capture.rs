// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use os_engine::sample::Sample;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
};

const FRAMES: usize = 384_000;

struct History {
    data: Vec<[f32; 2]>,
    rate: u32,
    cursor: usize,
    frames: usize,
}

#[derive(Default)]
pub(crate) struct Capture {
    armed: AtomicBool,
    ready: AtomicBool,
    rate: AtomicU32,
    history: Mutex<Option<History>>,
}
impl Capture {
    pub fn set_armed(&self, armed: bool) {
        if armed && !self.armed.load(Relaxed) {
            let mut guard = self.history.lock().unwrap();
            let history = guard.get_or_insert_with(|| History {
                data: vec![[0.; 2]; FRAMES],
                rate: self.rate.load(Relaxed),
                cursor: 0,
                frames: 0,
            });
            history.frames = 0;
            history.cursor = 0;
            self.ready.store(false, Relaxed);
        }
        self.armed.store(armed, Relaxed);
    }

    pub fn armed(&self) -> bool {
        self.armed.load(Relaxed)
    }
    pub fn ready(&self) -> bool {
        self.ready.load(Relaxed)
    }

    pub fn push(&self, rate: u32, left: &[f32], right: &[f32]) {
        if !self.armed.load(Relaxed) {
            return;
        }
        self.rate.store(rate, Relaxed);
        let Ok(mut guard) = self.history.try_lock() else {
            return;
        };
        let Some(history) = guard.as_mut() else {
            return;
        };
        if history.rate != rate {
            history.rate = rate;
            history.cursor = 0;
            history.frames = 0;
        }
        let capacity = (rate as usize * 8).min(history.data.len());
        if capacity == 0 {
            return;
        }
        for (&left, &right) in left.iter().zip(right) {
            history.data[history.cursor] = [left, right];
            history.cursor += 1;
            if history.cursor == capacity {
                history.cursor = 0;
            }
        }
        history.frames = (history.frames + left.len().min(right.len())).min(capacity);
        self.ready
            .store(history.frames >= (rate / 4) as usize, Relaxed);
    }

    pub fn snapshot(&self) -> Option<Sample> {
        let guard = self.history.lock().ok()?;
        let history = guard.as_ref()?;
        if history.rate == 0 || history.frames < (history.rate / 4) as usize {
            return None;
        }
        let capacity = (history.rate as usize * 8).min(history.data.len());
        let from = (history.cursor + capacity - history.frames) % capacity;
        let mut left = Vec::with_capacity(history.frames);
        let mut right = Vec::with_capacity(history.frames);
        let count = history.frames.min(capacity - from);
        for [l, r] in history.data[from..from + count]
            .iter()
            .chain(&history.data[..history.frames - count])
        {
            left.push(*l);
            right.push(*r);
        }
        Some(Sample {
            rate: history.rate,
            left,
            right,
        })
    }
}
