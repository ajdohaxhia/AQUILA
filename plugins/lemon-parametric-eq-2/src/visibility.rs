// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Profile visibility for ML EQ editor controls.
pub const BAND_CARD: &str = "visible_eq-band-card";

pub const BAND_OVERVIEW: &str = "visible_eq-band-overview";
pub const SAVE_EDITOR_SIZE: &str = "visible_eq-save-editor-size";
pub const CUT_HINTS: &str = "visible_eq-cut-hints";
pub const DEHARSH: &str = "visible_eq-deharsh";
pub fn save_editor_size() -> bool {
    !os_paths::user_file("settings.txt").and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| text.lines().rev().filter_map(|line| line.split_once('='))
            .find(|(key, _)| key.trim() == SAVE_EDITOR_SIZE).map(|(_, value)| value.trim() == "0"))
        .unwrap_or(false)
}
pub(crate) fn editor() -> [bool; 4] {
    use std::{cell::Cell, time::{Duration, Instant}};
    thread_local! {
        static CACHED: Cell<Option<(Instant, [bool; 4])>> = const { Cell::new(None) };
    }
    CACHED.with(|cache| {
        if let Some((at, visible)) = cache.get() {
            if at.elapsed() < Duration::from_millis(300) {
                return visible;
            }
        }
        let text = os_paths::user_file("settings.txt")
            .and_then(|path| std::fs::read_to_string(path).ok())
            .unwrap_or_default();
        let visible = [BAND_CARD, BAND_OVERVIEW, CUT_HINTS, DEHARSH].map(|name| {
            !text.lines().rev().filter_map(|line| line.split_once('='))
                .find(|(k, _)| k.trim() == name).is_some_and(|(_, v)| v.trim() == "0")
        });
        cache.set(Some((Instant::now(), visible)));
        visible
    })
}
