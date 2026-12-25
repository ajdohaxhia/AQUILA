// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use os_theme::{Color, Palette};

pub(crate) const VISIBILITY: &str = "visible_rack-enabled-step-colors";
pub(crate) const LABELS: [&str; 2] = ["Even group", "Odd group"];
pub(crate) const KEYS: [&str; 2] = ["appearance_rack_steps_even_enabled", "appearance_rack_steps_odd_enabled"];

pub(crate) fn overrides() -> [Option<Color>; 2] {
    crate::settings_file::read(|settings| KEYS.map(|key| settings.get(key).and_then(Color::parse)))
}

pub(crate) fn enabled(palette: &Palette, colors: [Option<Color>; 2]) -> [Color; 2] {
    std::array::from_fn(|group| colors[group].unwrap_or_else(|| palette.enabled_step(group == 1)))
}

pub(crate) fn set(group: usize, color: Option<Color>) {
    let value = color.map(|color| color.to_string()).unwrap_or_default();
    crate::settings_file::write(KEYS[group], &value);
}

pub(crate) fn reset() {
    crate::settings_file::write_all(&KEYS.map(|key| (key.to_owned(), String::new())));
}
