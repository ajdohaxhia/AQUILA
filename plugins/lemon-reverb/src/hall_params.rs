// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::sync::Arc;

use nih_plug::prelude::*;
use os_engine::effects::concert_hall::{CONTROL_COUNT, CONTROL_RANGES, Color, Settings};

pub const MODE: &str = "reverb_mode";
pub const COLOR: &str = "hall_color";
pub const MODE_NAMES: [&str; 2] = ["Plate (Legacy)", "Concert Hall"];
pub const COLOR_NAMES: [&str; 3] = ["1970s", "1980s", "Now"];

pub struct Control {
    pub id: &'static str,
    pub name: &'static str,
    unit: &'static str,
    precision: usize,
    skew: f32,
}

impl Control {
    const fn new(
        id: &'static str,
        name: &'static str,
        unit: &'static str,
        precision: usize,
        skew: f32,
    ) -> Self {
        Self {
            id,
            name,
            unit,
            precision,
            skew,
        }
    }

    /// The name as a hint or caption shows it: "BassMult" reads "Bass mult".
    pub fn label(&self) -> String {
        let mut label = String::with_capacity(self.name.len() + 1);
        for (i, ch) in self.name.chars().enumerate() {
            if i > 0 && ch.is_ascii_uppercase() {
                label.push(' ');
                label.push(ch.to_ascii_lowercase());
            } else {
                label.push(ch);
            }
        }
        label
    }

    fn parameter(&self, value: f32, (min, max): (f32, f32)) -> FloatParam {
        let unit = self.unit;
        let precision = self.precision;
        let range = if self.skew == 1.0 {
            FloatRange::Linear { min, max }
        } else {
            FloatRange::Skewed {
                min,
                max,
                factor: self.skew,
            }
        };
        // The text preset format addresses parameters by name. Keep the two
        // separately stored predelays unambiguous in the host.
        let host_name = if self.id == "hall_predelay" {
            "Hall Predelay"
        } else {
            self.name
        };
        FloatParam::new(host_name, value, range)
            .with_unit(unit)
            .with_value_to_string(Arc::new(move |value| format!("{value:.precision$}")))
            .with_string_to_value(Arc::new(move |text| {
                let text = text.trim();
                let number = text.strip_suffix(unit.trim()).unwrap_or(text);
                let value: f32 = number.trim().parse().ok()?;
                value.is_finite().then(|| value.clamp(min, max))
            }))
    }
}

pub const CONTROLS: [Control; CONTROL_COUNT] = [
    Control::new("hall_mix", "Mix", "%", 1, 1.0),
    Control::new("hall_predelay", "Predelay", " ms", 1, 0.50),
    Control::new("hall_decay", "Decay", " s", 2, 0.32),
    Control::new("hall_size", "Size", "%", 1, 1.0),
    Control::new("hall_attack", "Attack", "%", 1, 1.0),
    Control::new("hall_bass_mult", "BassMult", "x", 2, 0.60),
    Control::new("hall_bass_freq", "BassFreq", " Hz", 0, 0.36),
    Control::new("hall_high_shelf", "HighShelf", " dB", 1, 1.0),
    Control::new("hall_high_freq", "HighFreq", " Hz", 0, 0.50),
    Control::new("hall_early", "Early", "%", 1, 1.0),
    Control::new("hall_late", "Late", "%", 1, 1.0),
    Control::new("hall_rate", "Rate", " Hz", 2, 0.60),
    Control::new("hall_depth", "Depth", "%", 1, 1.0),
    Control::new("hall_high_cut", "HighCut", " Hz", 0, 0.50),
    Control::new("hall_low_cut", "LowCut", " Hz", 0, 0.42),
];

pub fn choices(id: &str) -> Option<&'static [&'static str]> {
    match id {
        MODE => Some(&MODE_NAMES),
        COLOR => Some(&COLOR_NAMES),
        _ => None,
    }
}

fn selector(name: &str, value: i32, choices: &'static [&'static str]) -> IntParam {
    let max = choices.len() as i32 - 1;
    IntParam::new(name, value, IntRange::Linear { min: 0, max })
        .with_value_to_string(Arc::new(move |i| choices[i.clamp(0, max) as usize].into()))
        .with_string_to_value(Arc::new(move |text| {
            choices
                .iter()
                .position(|&s| s.eq_ignore_ascii_case(text.trim()))
                .map(|i| i as i32)
        }))
}

pub struct HallParams {
    pub mode: IntParam,
    pub color: IntParam,
    pub controls: [FloatParam; CONTROL_COUNT],
}

impl Default for HallParams {
    fn default() -> Self {
        let defaults = Settings::default().values();
        Self {
            mode: selector("Mode", 1, &MODE_NAMES),
            color: selector("Color", 0, &COLOR_NAMES),
            controls: std::array::from_fn(|i| {
                CONTROLS[i].parameter(defaults[i], CONTROL_RANGES[i])
            }),
        }
    }
}

impl HallParams {
    pub fn concert_hall(&self, live: &os_plugkit::live::LiveEdits) -> bool {
        live.value(&self.mode) != 0
    }

    pub fn settings(&self, live: &os_plugkit::live::LiveEdits) -> Settings {
        Settings::from_values(
            Color::from_index(live.value(&self.color) as u8),
            self.controls.each_ref().map(|control| live.value(control)),
        )
    }

    pub fn append_param_map(&self, map: &mut Vec<(String, ParamPtr, String)>) {
        map.push((MODE.into(), self.mode.as_ptr(), String::new()));
        map.push((COLOR.into(), self.color.as_ptr(), "Concert Hall".into()));
        map.extend(
            self.controls
                .iter()
                .zip(CONTROLS.iter())
                .map(|(param, control)| (control.id.into(), param.as_ptr(), "Concert Hall".into())),
        );
    }
}

/// Older serialized plug-ins omit the Mode, so the first load uses Plate.
pub fn migrate(state: &mut PluginState) {
    use nih_plug::wrapper::state::ParamValue;
    state
        .params
        .entry(MODE.into())
        .or_insert(ParamValue::I32(0));
    state
        .params
        .entry(COLOR.into())
        .or_insert(ParamValue::I32(0));
    state
        .params
        .entry("duck".into())
        .or_insert(ParamValue::I32(0));
    state
        .params
        .entry("duck_amount".into())
        .or_insert(ParamValue::I32(100));
    for (control, value) in CONTROLS.iter().zip(Settings::default().values()) {
        state
            .params
            .entry(control.id.into())
            .or_insert(ParamValue::F32(value));
    }
}
