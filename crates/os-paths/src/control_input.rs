// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Gesture sensitivity, and the language, shared by the program and its in-process stock editors.

use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU8, Ordering};

pub const MIN: u16 = 10;
pub const DEFAULT: u16 = 100;
pub const MAX: u16 = 300;

static DRAG: AtomicU16 = AtomicU16::new(DEFAULT);
static WHEEL: AtomicU16 = AtomicU16::new(DEFAULT);
/// Whether the wheel turns a knob by itself, and whether the key that lets it was down at the last notch.
static TURNS: AtomicBool = AtomicBool::new(true);
static HELD: AtomicBool = AtomicBool::new(false);

pub fn factor(percent: u16) -> f32 {
    f32::from(percent.clamp(MIN, MAX)) / f32::from(DEFAULT)
}

pub fn configure(drag_percent: u16, wheel_percent: u16) {
    DRAG.store(drag_percent, Ordering::Relaxed);
    WHEEL.store(wheel_percent, Ordering::Relaxed);
}

/// In AQUILA scrolling turns no knob unless its owner wants it so; another program has its own ways, and there it does.
pub fn set_wheel_turns(on: bool) { TURNS.store(on, Ordering::Relaxed); }

static LANGUAGE: AtomicU8 = AtomicU8::new(0);

/// What the windows of the plug-ins speak where they know more than one language: 0 English, 1 Italian, 2 French, 3 Spanish,
/// 4 German, 5 Brazilian Portuguese. The program says it; elsewhere they speak English.
pub fn speak(language: u8) { LANGUAGE.store(language.min(5), Ordering::Relaxed); }

pub fn language() -> u8 { LANGUAGE.load(Ordering::Relaxed) }

/// Whether this notch may turn what is under the pointer: always with Ctrl, or Command on a Mac.
pub fn turns(ctrl: bool) -> bool {
    HELD.store(ctrl, Ordering::Relaxed);
    ctrl || TURNS.load(Ordering::Relaxed)
}

/// The same for whoever is asked after the keys were looked at.
pub fn turning() -> bool { HELD.load(Ordering::Relaxed) || TURNS.load(Ordering::Relaxed) }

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notch_turns_with_the_key_or_where_it_is_wanted() {
        set_wheel_turns(false);
        assert!(!turns(false) && !turning());
        assert!(turns(true) && turning());
        set_wheel_turns(true);
        assert!(turns(false) && turning());
    }
}
