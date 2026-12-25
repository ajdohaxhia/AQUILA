// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Gesture sensitivity shared by ML Studio and its in-process stock editors.

use std::sync::atomic::{AtomicU16, Ordering};

pub const MIN: u16 = 10;
pub const DEFAULT: u16 = 100;
pub const MAX: u16 = 300;

static DRAG: AtomicU16 = AtomicU16::new(DEFAULT);
static WHEEL: AtomicU16 = AtomicU16::new(DEFAULT);

pub fn factor(percent: u16) -> f32 {
    f32::from(percent.clamp(MIN, MAX)) / f32::from(DEFAULT)
}

pub fn configure(drag_percent: u16, wheel_percent: u16) {
    DRAG.store(drag_percent, Ordering::Relaxed);
    WHEEL.store(wheel_percent, Ordering::Relaxed);
}

pub fn drag(delta: f32) -> f32 {
    delta * factor(DRAG.load(Ordering::Relaxed))
}

pub fn wheel(delta: f32) -> f32 {
    delta * factor(WHEEL.load(Ordering::Relaxed))
}

/// Carries fractional wheel movement for parameters constrained to whole steps.
pub struct WheelSteps<K>(Option<(K, f32)>);

impl<K> Default for WheelSteps<K> {
    fn default() -> Self { Self(None) }
}

impl<K: PartialEq> WheelSteps<K> {
    pub fn take(&mut self, key: K, delta: f32) -> f32 {
        let scale = factor(WHEEL.load(Ordering::Relaxed));
        if scale == 1.0 {
            self.0 = None;
            return delta;
        }
        let rest = self.0.as_ref().filter(|(last, _)| last == &key).map_or(0.0, |(_, rest)| *rest);
        let total = rest + delta * scale;
        let whole = total.trunc();
        self.0 = Some((key, total - whole));
        whole
    }
}
