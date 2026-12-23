// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::cell::Cell;
use std::time::{Duration, Instant};

pub const AERO_LIMITER: &str = "visible_aero-limiter";
pub const STOCK_DSP_CONTROLS: &str = "visible_stock-dsp-controls";
pub const REVERB_MODE: &str = "visible_reverb-mode";
pub const STOCK_SIGNAL_VISUALS: &str = "visible_stock-plugin-signal";
pub const VOCAL_TUNE_VISUALS: &str = "visible_vocal-tune-visuals";
pub const TIME_SHAPER_VISUALS: &str = "visible_time-shaper-visuals";
pub const TIME_SHAPER_RHYTHM: &str = "visible_time-shaper-rhythm";
pub const TIME_SHAPER_LIBRARY: &str = "visible_time-shaper-library";
pub const SAMPLER_ENV_BEAT_DIVISIONS: &str = "visible_sampler-envelope-beat-divisions";
pub const SAMPLER_LFO_BEAT_DIVISIONS: &str = "visible_sampler-lfo-beat-divisions";
pub const SAMPLER_STRETCH_PITCH_SNAP: &str = "visible_sampler-stretch-pitch-snap";
pub const ML12_INSTRUMENT: &str = "visible_ml12-instrument-mode";
pub const ML12_EDITOR_TOOLS: &str = "visible_ml12-editor-tools";
pub const VERSILIAN_STRINGS: &str = "visible_arranger-versilian-strings";

pub fn ml12_editor_tools() -> bool {
    thread_local! {
        static CACHE: Cell<Option<(Instant, bool)>> = const { Cell::new(None) };
    }
    CACHE.with(|cache| visible(cache, ML12_EDITOR_TOOLS))
}

pub fn ml12_instrument() -> bool {
    thread_local! {
        static CACHE: Cell<Option<(Instant, bool)>> = const { Cell::new(None) };
    }
    CACHE.with(|cache| visible(cache, ML12_INSTRUMENT))
}

pub fn versilian_strings() -> bool {
    thread_local! {
        static CACHE: Cell<Option<(Instant, bool)>> = const { Cell::new(None) };
    }
    CACHE.with(|cache| visible(cache, VERSILIAN_STRINGS))
}

pub fn aero_limiter() -> bool {
    thread_local! {
        static CACHE: Cell<Option<(Instant, bool)>> = const { Cell::new(None) };
    }
    CACHE.with(|cache| visible(cache, AERO_LIMITER))
}

pub fn stock_dsp_controls() -> bool {
    thread_local! {
        static CACHE: Cell<Option<(Instant, bool)>> = const { Cell::new(None) };
    }
    CACHE.with(|cache| visible(cache, STOCK_DSP_CONTROLS))
}

pub fn reverb_mode() -> bool {
    thread_local! {
        static CACHE: Cell<Option<(Instant, bool)>> = const { Cell::new(None) };
    }
    CACHE.with(|cache| visible(cache, REVERB_MODE))
}

pub fn stock_signal_visuals() -> bool {
    thread_local! {
        static CACHE: Cell<Option<(Instant, bool)>> = const { Cell::new(None) };
    }
    CACHE.with(|cache| visible(cache, STOCK_SIGNAL_VISUALS))
}

pub fn vocal_tune_visuals() -> bool {
    thread_local! {
        static CACHE: Cell<Option<(Instant, bool)>> = const { Cell::new(None) };
    }
    CACHE.with(|cache| visible(cache, VOCAL_TUNE_VISUALS))
}

pub fn time_shaper_visuals() -> bool {
    thread_local! {
        static CACHE: Cell<Option<(Instant, bool)>> = const { Cell::new(None) };
    }
    CACHE.with(|cache| visible(cache, TIME_SHAPER_VISUALS))
}
pub fn time_shaper_library() -> bool {
    thread_local! {
        static CACHE: Cell<Option<(Instant, bool)>> = const { Cell::new(None) };
    }
    CACHE.with(|cache| visible(cache, TIME_SHAPER_LIBRARY))
}
pub fn time_shaper_rhythm() -> bool {
    thread_local! {
        static CACHE: Cell<Option<(Instant, bool)>> = const { Cell::new(None) };
    }
    CACHE.with(|cache| visible(cache, TIME_SHAPER_RHYTHM))
}

pub fn sampler_env_beat_divisions() -> bool {
    thread_local! {
        static CACHE: Cell<Option<(Instant, bool)>> = const { Cell::new(None) };
    }
    CACHE.with(|cache| visible(cache, SAMPLER_ENV_BEAT_DIVISIONS))
}

pub fn sampler_lfo_beat_divisions() -> bool {
    thread_local! {
        static CACHE: Cell<Option<(Instant, bool)>> = const { Cell::new(None) };
    }
    CACHE.with(|cache| visible(cache, SAMPLER_LFO_BEAT_DIVISIONS))
}

pub fn sampler_stretch_pitch_snap() -> bool {
    thread_local! {
        static CACHE: Cell<Option<(Instant, bool)>> = const { Cell::new(None) };
    }
    CACHE.with(|cache| visible(cache, SAMPLER_STRETCH_PITCH_SNAP))
}

fn visible(cache: &Cell<Option<(Instant, bool)>>, setting: &str) -> bool {
    if let Some((at, value)) = cache.get() {
        if at.elapsed() < Duration::from_millis(300) {
            return value;
        }
    }
    let hidden = os_paths::user_file("settings.txt")
        .and_then(|path| std::fs::read_to_string(path).ok())
        .is_some_and(|text| {
            text.lines()
                .rev()
                .filter_map(|line| line.split_once('='))
                .find(|(key, _)| key.trim() == setting)
                .is_some_and(|(_, value)| value.trim() == "0")
        });
    cache.set(Some((Instant::now(), !hidden)));
    !hidden
}
