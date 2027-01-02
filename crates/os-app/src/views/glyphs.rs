// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The Studio skin's own signs: one line weight, round ends, on a 24-unit grid.

use os_ui::tabler::TablerIcon;
use os_ui::{Color, Rect};

use crate::app::Ui;

const fn line(d: &'static str) -> TablerIcon {
    TablerIcon { filled: false, d }
}
const fn solid(d: &'static str) -> TablerIcon {
    TablerIcon { filled: true, d }
}

// Views.
/// Books on a shelf, the last one leaning.
pub(crate) const LIBRARY: TablerIcon = line("M 4 4.5 L 7.8 4.5 L 7.8 19.5 L 4 19.5 Z M 7.8 7.5 L 11.8 7.5 L 11.8 19.5 L 7.8 19.5 M 14 7.2 L 17.4 6.3 L 20.6 18.4 L 17.2 19.3 Z");
pub(crate) const INSPECTOR: TablerIcon = line("M 12 3.5 C 16.7 3.5 20.5 7.3 20.5 12 C 20.5 16.7 16.7 20.5 12 20.5 C 7.3 20.5 3.5 16.7 3.5 12 C 3.5 7.3 7.3 3.5 12 3.5 Z M 10.6 11 L 12.2 11 L 12.2 16.4 M 12 7.6 L 12 7.9");
pub(crate) const HELP: TablerIcon = line("M 12 3.5 C 16.7 3.5 20.5 7.3 20.5 12 C 20.5 16.7 16.7 20.5 12 20.5 C 7.3 20.5 3.5 16.7 3.5 12 C 3.5 7.3 7.3 3.5 12 3.5 Z M 9.4 9.6 C 9.4 8.1 10.5 7.2 12 7.2 C 13.5 7.2 14.6 8.2 14.6 9.5 C 14.6 11.6 12 11.6 12 13.7 M 12 16.6 L 12 16.9");
pub(crate) const MIXER: TablerIcon = line("M 6 4 L 6 11.6 M 6 16.4 L 6 20 M 12 4 L 12 6.6 M 12 11.4 L 12 20 M 18 4 L 18 10.1 M 18 14.9 L 18 20 M 4 11.6 L 8 11.6 L 8 16.4 L 4 16.4 Z M 10 6.6 L 14 6.6 L 14 11.4 L 10 11.4 Z M 16 10.1 L 20 10.1 L 20 14.9 L 16 14.9 Z");
/// Notes on a roll.
pub(crate) const ROLL: TablerIcon = solid("M 3 5.4 C 3 4.6 3.6 4 4.4 4 L 9.6 4 C 10.4 4 11 4.6 11 5.4 C 11 6.2 10.4 6.8 9.6 6.8 L 4.4 6.8 C 3.6 6.8 3 6.2 3 5.4 Z M 9 10 C 9 9.2 9.6 8.6 10.4 8.6 L 19.6 8.6 C 20.4 8.6 21 9.2 21 10 C 21 10.8 20.4 11.4 19.6 11.4 L 10.4 11.4 C 9.6 11.4 9 10.8 9 10 Z M 5 14.6 C 5 13.8 5.6 13.2 6.4 13.2 L 12.6 13.2 C 13.4 13.2 14 13.8 14 14.6 C 14 15.4 13.4 16 12.6 16 L 6.4 16 C 5.6 16 5 15.4 5 14.6 Z M 13 19.2 C 13 18.4 13.6 17.8 14.4 17.8 L 18.6 17.8 C 19.4 17.8 20 18.4 20 19.2 C 20 20 19.4 20.6 18.6 20.6 L 14.4 20.6 C 13.6 20.6 13 20 13 19.2 Z");
/// Steps on a grid, some of them set.
pub(crate) const STEPS: TablerIcon = solid("M 3.6 5 L 7.2 5 L 7.2 8.6 L 3.6 8.6 Z M 16.8 5 L 20.4 5 L 20.4 8.6 L 16.8 8.6 Z M 8 10.2 L 11.6 10.2 L 11.6 13.8 L 8 13.8 Z M 12.4 10.2 L 16 10.2 L 16 13.8 L 12.4 13.8 Z M 3.6 15.4 L 7.2 15.4 L 7.2 19 L 3.6 19 Z M 12.4 15.4 L 16 15.4 L 16 19 L 12.4 19 Z");
pub(crate) const TRACKS: TablerIcon = line("M 3.5 6 L 11 6 M 14 6 L 20.5 6 M 3.5 12 L 7 12 M 10 12 L 20.5 12 M 3.5 18 L 14 18 M 17 18 L 20.5 18");

// Transport.
pub(crate) const TO_START: TablerIcon = solid("M 5 5.2 C 5 4.8 5.3 4.5 5.7 4.5 L 6.9 4.5 C 7.3 4.5 7.6 4.8 7.6 5.2 L 7.6 18.8 C 7.6 19.2 7.3 19.5 6.9 19.5 L 5.7 19.5 C 5.3 19.5 5 19.2 5 18.8 Z M 18.9 5 C 19.5 4.6 20.2 5 20.2 5.7 L 20.2 18.3 C 20.2 19 19.5 19.4 18.9 19 L 9.6 12.7 C 9.1 12.4 9.1 11.6 9.6 11.3 Z");
pub(crate) const PLAY: TablerIcon = solid("M 6 4.9 C 6 3.8 7.2 3.1 8.1 3.7 L 19.6 10.8 C 20.5 11.4 20.5 12.6 19.6 13.2 L 8.1 20.3 C 7.2 20.9 6 20.2 6 19.1 Z");
pub(crate) const PAUSE: TablerIcon = solid("M 6.2 5 C 6.2 4.4 6.6 4 7.2 4 L 9.4 4 C 10 4 10.4 4.4 10.4 5 L 10.4 19 C 10.4 19.6 10 20 9.4 20 L 7.2 20 C 6.6 20 6.2 19.6 6.2 19 Z M 13.6 5 C 13.6 4.4 14 4 14.6 4 L 16.8 4 C 17.4 4 17.8 4.4 17.8 5 L 17.8 19 C 17.8 19.6 17.4 20 16.8 20 L 14.6 20 C 14 20 13.6 19.6 13.6 19 Z");
pub(crate) const STOP: TablerIcon = solid("M 5 6.4 C 5 5.6 5.6 5 6.4 5 L 17.6 5 C 18.4 5 19 5.6 19 6.4 L 19 17.6 C 19 18.4 18.4 19 17.6 19 L 6.4 19 C 5.6 19 5 18.4 5 17.6 Z");
pub(crate) const RECORD: TablerIcon = solid("M 12 4.5 C 16.1 4.5 19.5 7.9 19.5 12 C 19.5 16.1 16.1 19.5 12 19.5 C 7.9 19.5 4.5 16.1 4.5 12 C 4.5 7.9 7.9 4.5 12 4.5 Z");
pub(crate) const CYCLE: TablerIcon = line("M 4 12.6 C 4 9.4 6.4 7.2 9.4 7.2 L 18.4 7.2 M 15.4 4 L 18.7 7.2 L 15.4 10.4 M 20 11.4 C 20 14.6 17.6 16.8 14.6 16.8 L 5.6 16.8 M 8.6 13.6 L 5.3 16.8 L 8.6 20");
pub(crate) const METRONOME: TablerIcon = line("M 9.4 4 L 14.6 4 L 18.6 20 L 5.4 20 Z M 6.6 15.4 L 17.4 15.4 M 12 15.4 L 18.9 6.4");

// Tools.
pub(crate) const POINTER: TablerIcon = solid("M 6 3.6 C 6 3 6.7 2.7 7.1 3.1 L 18.6 14.4 C 19 14.8 18.7 15.5 18.1 15.5 L 13.4 15.5 L 16 20.6 C 16.2 21 16 21.4 15.7 21.6 L 14 22.4 C 13.6 22.6 13.2 22.4 13 22 L 10.4 16.9 L 7.1 20 C 6.7 20.4 6 20.1 6 19.5 Z");
pub(crate) const PENCIL: TablerIcon = line("M 4.5 19.5 L 5.6 15.2 L 16.2 4.6 C 16.9 3.9 18 3.9 18.7 4.6 L 19.4 5.3 C 20.1 6 20.1 7.1 19.4 7.8 L 8.8 18.4 Z M 14.2 6.6 L 17.4 9.8");
pub(crate) const BRUSH: TablerIcon = line("M 20 4 C 15.5 5.2 12 8.4 9.8 12.4 L 11.6 14.2 C 15.6 12 18.8 8.5 20 4 Z M 9 13.6 C 6.6 13.6 5.4 15.2 5.4 17.2 C 5.4 18.4 4.8 19.4 3.8 20 C 7.6 20.8 10.8 19 10.8 15.4");
pub(crate) const SCISSORS: TablerIcon = line("M 6.5 3.8 C 8 3.8 9.2 5 9.2 6.5 C 9.2 8 8 9.2 6.5 9.2 C 5 9.2 3.8 8 3.8 6.5 C 3.8 5 5 3.8 6.5 3.8 Z M 6.5 14.8 C 8 14.8 9.2 16 9.2 17.5 C 9.2 19 8 20.2 6.5 20.2 C 5 20.2 3.8 19 3.8 17.5 C 3.8 16 5 14.8 6.5 14.8 Z M 8.7 8.2 L 20 17.6 M 8.7 15.8 L 20 6.4");
pub(crate) const MARQUEE: TablerIcon = line("M 4 7 L 4 5.5 C 4 4.7 4.7 4 5.5 4 L 7 4 M 10.5 4 L 13.5 4 M 17 4 L 18.5 4 C 19.3 4 20 4.7 20 5.5 L 20 7 M 20 10.5 L 20 13.5 M 20 17 L 20 18.5 C 20 19.3 19.3 20 18.5 20 L 17 20 M 13.5 20 L 10.5 20 M 7 20 L 5.5 20 C 4.7 20 4 19.3 4 18.5 L 4 17 M 4 13.5 L 4 10.5");
pub(crate) const STRETCH: TablerIcon = line("M 3.5 5 L 3.5 19 M 20.5 5 L 20.5 19 M 7 12 L 17 12 M 9.6 9 L 6.6 12 L 9.6 15 M 14.4 9 L 17.4 12 L 14.4 15");
pub(crate) const ERASER: TablerIcon = line("M 8.4 19.5 L 4.4 15.5 C 3.7 14.8 3.7 13.7 4.4 13 L 13 4.4 C 13.7 3.7 14.8 3.7 15.5 4.4 L 19.6 8.5 C 20.3 9.2 20.3 10.3 19.6 11 L 11.1 19.5 Z M 8.6 8.8 L 15.2 15.4 M 11 19.5 L 19.5 19.5");
pub(crate) const MUTE: TablerIcon = line("M 4 9.5 L 7 9.5 L 11.5 5.5 L 11.5 18.5 L 7 14.5 L 4 14.5 Z M 15.5 9.5 L 20.5 14.5 M 20.5 9.5 L 15.5 14.5");
pub(crate) const SPEAKER: TablerIcon = line("M 4 9.5 L 7 9.5 L 11.5 5.5 L 11.5 18.5 L 7 14.5 L 4 14.5 Z M 15 9.2 C 16.6 10.8 16.6 13.2 15 14.8 M 17.6 6.6 C 20.6 9.6 20.6 14.4 17.6 17.4");
pub(crate) const MAGNET: TablerIcon = line("M 5 4 L 9 4 L 9 12.5 C 9 14.2 10.3 15.5 12 15.5 C 13.7 15.5 15 14.2 15 12.5 L 15 4 L 19 4 L 19 12.5 C 19 16.4 15.9 19.5 12 19.5 C 8.1 19.5 5 16.4 5 12.5 Z M 5 8 L 9 8 M 15 8 L 19 8");
pub(crate) const ZOOM: TablerIcon = line("M 10.5 4 C 14.1 4 17 6.9 17 10.5 C 17 14.1 14.1 17 10.5 17 C 6.9 17 4 14.1 4 10.5 C 4 6.9 6.9 4 10.5 4 Z M 15.3 15.3 L 20.3 20.3 M 7.8 10.5 L 13.2 10.5 M 10.5 7.8 L 10.5 13.2");

// Commands.
pub(crate) const SEARCH: TablerIcon = line("M 10.5 4 C 14.1 4 17 6.9 17 10.5 C 17 14.1 14.1 17 10.5 17 C 6.9 17 4 14.1 4 10.5 C 4 6.9 6.9 4 10.5 4 Z M 15.3 15.3 L 20.3 20.3");
/// Bars of different heights: the steps' values.
pub(crate) const LEVELS: TablerIcon = line("M 5 20 L 5 13 M 9.7 20 L 9.7 6 M 14.4 20 L 14.4 10 M 19 20 L 19 15.5");
pub(crate) const FILTER: TablerIcon = line("M 4 7 L 20 7 M 7 12 L 17 12 M 10 17 L 14 17");
pub(crate) const HEART: TablerIcon = line("M 12 20 L 4.5 12.6 C 2.5 10.6 2.5 7.5 4.5 5.6 C 6.5 3.7 9.8 3.9 11.6 6 L 12 6.5 L 12.4 6 C 14.2 3.9 17.5 3.7 19.5 5.6 C 21.5 7.5 21.5 10.6 19.5 12.6 Z");
pub(crate) const STAR: TablerIcon = line("M 12 3.8 L 14.5 9 L 20.2 9.7 L 16 13.7 L 17.1 19.4 L 12 16.6 L 6.9 19.4 L 8 13.7 L 3.8 9.7 L 9.5 9 Z");
pub(crate) const CLOCK: TablerIcon = line("M 12 3.5 C 16.7 3.5 20.5 7.3 20.5 12 C 20.5 16.7 16.7 20.5 12 20.5 C 7.3 20.5 3.5 16.7 3.5 12 C 3.5 7.3 7.3 3.5 12 3.5 Z M 12 7.5 L 12 12.2 L 15.2 14.2");
pub(crate) const WAVE: TablerIcon = line("M 3.5 10.5 L 3.5 13.5 M 7.7 6.5 L 7.7 17.5 M 12 3.5 L 12 20.5 M 16.2 7.5 L 16.2 16.5 M 20.5 10.5 L 20.5 13.5");
pub(crate) const KEYS: TablerIcon = line("M 4.5 5 L 19.5 5 C 20.3 5 21 5.7 21 6.5 L 21 17.5 C 21 18.3 20.3 19 19.5 19 L 4.5 19 C 3.7 19 3 18.3 3 17.5 L 3 6.5 C 3 5.7 3.7 5 4.5 5 Z M 9 13 L 9 19 M 15 13 L 15 19 M 7.6 5 L 7.6 12.8 L 10.4 12.8 L 10.4 5 M 13.6 5 L 13.6 12.8 L 16.4 12.8 L 16.4 5");
/// A dial between two waves.
pub(crate) const EFFECT: TablerIcon = line("M 12 7 C 14.8 7 17 9.2 17 12 C 17 14.8 14.8 17 12 17 C 9.2 17 7 14.8 7 12 C 7 9.2 9.2 7 12 7 Z M 12 12 L 14.8 9.2 M 5.2 5.4 C 1.8 9.2 1.8 14.8 5.2 18.6 M 18.8 5.4 C 22.2 9.2 22.2 14.8 18.8 18.6");
pub(crate) const FOLDER: TablerIcon = solid("M 3 6.8 C 3 5.8 3.8 5 4.8 5 L 9.2 5 C 9.7 5 10.2 5.2 10.5 5.5 L 12 7 L 19.2 7 C 20.2 7 21 7.8 21 8.8 L 21 17.2 C 21 18.2 20.2 19 19.2 19 L 4.8 19 C 3.8 19 3 18.2 3 17.2 Z");
pub(crate) const PLUS: TablerIcon = line("M 12 4.5 L 12 19.5 M 4.5 12 L 19.5 12");
pub(crate) const GROW: TablerIcon = line("M 13.5 5 L 19 5 L 19 10.5 M 19 5 L 13 11 M 10.5 19 L 5 19 L 5 13.5 M 5 19 L 11 13");
pub(crate) const SHRINK: TablerIcon = line("M 19.5 10 L 14 10 L 14 4.5 M 14 10 L 20 4 M 4.5 14 L 10 14 L 10 19.5 M 10 14 L 4 20");
pub(crate) const MINIMIZE: TablerIcon = line("M 5 12 L 19 12");
pub(crate) const MAXIMIZE: TablerIcon = line("M 6.5 5 L 17.5 5 C 18.3 5 19 5.7 19 6.5 L 19 17.5 C 19 18.3 18.3 19 17.5 19 L 6.5 19 C 5.7 19 5 18.3 5 17.5 L 5 6.5 C 5 5.7 5.7 5 6.5 5 Z");
pub(crate) const CLOSE: TablerIcon = line("M 6 6 L 18 18 M 18 6 L 6 18");
pub(crate) const PICTURE: TablerIcon = line("M 5.5 4.5 L 18.5 4.5 C 19.6 4.5 20.5 5.4 20.5 6.5 L 20.5 17.5 C 20.5 18.6 19.6 19.5 18.5 19.5 L 5.5 19.5 C 4.4 19.5 3.5 18.6 3.5 17.5 L 3.5 6.5 C 3.5 5.4 4.4 4.5 5.5 4.5 Z M 3.8 16 L 8.4 11.4 C 9 10.8 9.9 10.8 10.5 11.4 L 17.6 18.6 M 14 14.6 L 15.4 13.2 C 16 12.6 16.9 12.6 17.5 13.2 L 20.2 15.9 M 15 8.4 L 15.1 8.5");
pub(crate) const DUPLICATE: TablerIcon = line("M 8.5 4.5 L 18 4.5 C 18.8 4.5 19.5 5.2 19.5 6 L 19.5 15.5 M 6 8.5 L 14 8.5 C 14.8 8.5 15.5 9.2 15.5 10 L 15.5 18 C 15.5 18.8 14.8 19.5 14 19.5 L 6 19.5 C 5.2 19.5 4.5 18.8 4.5 18 L 4.5 10 C 4.5 9.2 5.2 8.5 6 8.5 Z M 10 11.5 L 10 16.5 M 7.5 14 L 12.5 14");
pub(crate) const MORE: TablerIcon = solid("M 5.5 10.2 C 6.5 10.2 7.3 11 7.3 12 C 7.3 13 6.5 13.8 5.5 13.8 C 4.5 13.8 3.7 13 3.7 12 C 3.7 11 4.5 10.2 5.5 10.2 Z M 12 10.2 C 13 10.2 13.8 11 13.8 12 C 13.8 13 13 13.8 12 13.8 C 11 13.8 10.2 13 10.2 12 C 10.2 11 11 10.2 12 10.2 Z M 18.5 10.2 C 19.5 10.2 20.3 11 20.3 12 C 20.3 13 19.5 13.8 18.5 13.8 C 17.5 13.8 16.7 13 16.7 12 C 16.7 11 17.5 10.2 18.5 10.2 Z");
pub(crate) const UP_DOWN: TablerIcon = line("M 8 9.6 L 12 5.6 L 16 9.6 M 8 14.4 L 12 18.4 L 16 14.4");
pub(crate) const POWER: TablerIcon = line("M 12 3.5 L 12 12 M 7.6 6.4 C 5.7 7.7 4.5 9.9 4.5 12.4 C 4.5 16.5 7.9 19.9 12 19.9 C 16.1 19.9 19.5 16.5 19.5 12.4 C 19.5 9.9 18.3 7.7 16.4 6.4");
pub(crate) const LEFT: TablerIcon = line("M 14.5 6 L 8.5 12 L 14.5 18");
pub(crate) const RIGHT: TablerIcon = line("M 9 6 L 15 12 L 9 18");
pub(crate) const UP: TablerIcon = line("M 6.5 14.5 L 12 9 L 17.5 14.5");
pub(crate) const DOWN: TablerIcon = line("M 6.5 9.5 L 12 15 L 17.5 9.5");
pub(crate) const SPARK: TablerIcon = line("M 10 5 C 10.8 9.6 12.4 11.2 17 12 C 12.4 12.8 10.8 14.4 10 19 C 9.2 14.4 7.6 12.8 3 12 C 7.6 11.2 9.2 9.6 10 5 Z M 18.5 3 L 18.5 7 M 16.5 5 L 20.5 5");
pub(crate) const UPDATE: TablerIcon = line("M 12 4 L 12 15 M 7.5 10.8 L 12 15.2 L 16.5 10.8 M 5 19.5 L 19 19.5");

/// Draws `icon` in the middle of `r`, `size` tall.
pub(crate) fn draw(ui: &mut Ui, icon: &TablerIcon, r: Rect, size: f32, ink: Color) {
    let width = (size * 0.092).clamp(1.15, 2.0);
    // A hair off the lines the samples lie on: there an edge falls to either side, and the symbol would change a
    // little as it scrolls.
    const OFF: f32 = 0.013;
    ui.c.icon_stroke(icon, Rect::new(r.cx() - size / 2.0 + OFF, r.cy() - size / 2.0 + OFF, size, size), ink, width);
}
