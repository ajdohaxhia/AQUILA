// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! What the steps of a setting mean: the value the sound plays, the text the window shows, and a typed text back.

use lemon_small_fx::{Mark, Setting, Spec};

#[derive(Clone, Copy)]
pub struct Param {
    pub id: &'static str,
    pub name: &'static str,
    pub scale: Scale,
    /// The step a new instance starts on.
    pub start: i32,
}

#[derive(Clone, Copy)]
pub enum Scale {
    /// Steps of one size from `min` to `max`. `low`: what the lowest is called, when it is no number.
    Even { min: f32, max: f32, steps: i32, digits: usize, unit: &'static str, low: &'static str },
    /// Steps of one ratio: frequencies, and times in milliseconds. `low` and `high`: what the ends are called.
    Ratio { min: f32, max: f32, time: bool, low: &'static str, high: &'static str },
    Names(&'static [&'static str]),
}

/// The steps of a [`Scale::Ratio`].
const RATIO: i32 = 600;

pub const fn decibels(id: &'static str, name: &'static str, min: i32, max: i32, start: i32) -> Param {
    Param { id, name, scale: Scale::Even { min: min as f32, max: max as f32, steps: (max - min) * 10, digits: 1, unit: " dB", low: "" }, start: (start - min) * 10 }
}

pub const fn percent(id: &'static str, name: &'static str, min: i32, max: i32, start: i32) -> Param {
    Param { id, name, scale: Scale::Even { min: min as f32, max: max as f32, steps: max - min, digits: 0, unit: "%", low: "" }, start: start - min }
}

pub const fn cents(id: &'static str, name: &'static str, min: i32, max: i32, start: i32) -> Param {
    Param { id, name, scale: Scale::Even { min: min as f32, max: max as f32, steps: (max - min) * 10, digits: 1, unit: " ct", low: "" }, start: (start - min) * 10 }
}

/// `start`: the step, as the ratio's steps are no round values.
pub const fn time(id: &'static str, name: &'static str, min: f32, max: f32, start: i32) -> Param {
    Param { id, name, scale: Scale::Ratio { min, max, time: true, low: "", high: "" }, start }
}

pub const fn hertz(id: &'static str, name: &'static str, min: f32, max: f32, start: i32) -> Param {
    Param { id, name, scale: Scale::Ratio { min, max, time: false, low: "", high: "" }, start }
}

pub const fn names(id: &'static str, name: &'static str, names: &'static [&'static str], start: i32) -> Param {
    Param { id, name, scale: Scale::Names(names), start }
}

pub const fn switch(id: &'static str, name: &'static str, on: bool) -> Param { names(id, name, &["Off", "On"], on as i32) }

impl Param {
    /// The lowest step has a name instead of a number ("Off").
    pub const fn low(mut self, called: &'static str) -> Param {
        match &mut self.scale {
            Scale::Even { low, .. } | Scale::Ratio { low, .. } => *low = called,
            Scale::Names(_) => {}
        }
        self
    }

    pub const fn high(mut self, called: &'static str) -> Param {
        if let Scale::Ratio { high, .. } = &mut self.scale { *high = called; }
        self
    }

    const fn steps(&self) -> i32 {
        match self.scale {
            Scale::Even { steps, .. } => steps,
            Scale::Ratio { .. } => RATIO,
            Scale::Names(names) => names.len() as i32 - 1,
        }
    }

    /// The step of nothing, for a setting that goes both ways.
    pub const fn middle(&self) -> Option<i32> {
        match self.scale {
            Scale::Even { min, max, steps, .. } if min < 0.0 && max > 0.0 => Some((-min / (max - min) * steps as f32 + 0.5) as i32),
            _ => None,
        }
    }

    /// Whether nothing is in the middle of the way: such a knob shows how far it is from there.
    pub fn halfway(&self) -> bool { self.middle().is_some_and(|k| 2 * k == self.steps()) }

    /// Where on its way, from 0 to 1, a setting does nothing: its zero, or the end at which it is off. A knob shows how far
    /// it is from there, so one that is off shows nothing.
    pub fn rest(&self) -> f32 {
        match self.scale {
            Scale::Ratio { high: "Off", .. } => 1.0,
            _ => self.middle().map_or(0.0, |k| k as f32 / self.steps().max(1) as f32),
        }
    }

    const fn setting(&self) -> Setting {
        Setting { id: self.id, name: self.name, range: (0, self.steps()), start: self.start, magnet: self.middle() }
    }

    pub fn value(&self, step: i32) -> f32 {
        let at = step.clamp(0, self.steps());
        match self.scale {
            Scale::Even { min, max, steps, .. } => min + (max - min) * at as f32 / steps as f32,
            Scale::Ratio { min, max, .. } => min * (max / min).powf(at as f32 / RATIO as f32),
            Scale::Names(_) => at as f32,
        }
    }

    pub fn text(&self, step: i32) -> String {
        let v = self.value(step);
        match self.scale {
            Scale::Even { low, .. } | Scale::Ratio { low, .. } if step <= 0 && !low.is_empty() => low.into(),
            Scale::Ratio { high, .. } if step >= RATIO && !high.is_empty() => high.into(),
            Scale::Even { digits, unit, .. } => {
                let number = format!("{v:.digits$}");
                let sign = if self.middle().is_some() && number.trim_start_matches(['0', '.']) != "" && v > 0.0 { "+" } else { "" };
                format!("{sign}{}{unit}", if number.trim_start_matches(['-', '0', '.']).is_empty() { number.trim_start_matches('-') } else { &number })
            }
            Scale::Ratio { time: true, .. } => match v {
                ..0.995 => format!("{v:.2} ms"),
                ..9.95 => format!("{v:.1} ms"),
                ..999.5 => format!("{v:.0} ms"),
                _ => format!("{:.2} s", v / 1000.0),
            },
            Scale::Ratio { .. } => if v < 999.5 { format!("{v:.0} Hz") } else { format!("{:.2} kHz", v / 1000.0) },
            Scale::Names(names) => names[v as usize].into(),
        }
    }

    pub fn parse(&self, text: &str) -> Option<i32> {
        let text = text.trim().to_lowercase();
        if let Scale::Names(names) = self.scale {
            if let Some(k) = names.iter().position(|name| name.to_lowercase() == text) { return Some(k as i32); }
            // A number means the choice nearest to it; only among choices that are no numbers, its place.
            let number = |text: &str| -> Option<f32> { text[..text.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(text.len())].parse().ok().filter(|v| *v > 0.0) };
            let typed = number(&text.replace(',', "."));
            if text.trim_start_matches('0').is_empty() && !text.is_empty() { return names.iter().position(|name| *name == "Off").map(|k| k as i32); }
            let near = |k: &(usize, f32)| typed.map_or(f32::MAX, |v| (k.1 / v).ln().abs());
            return match names.iter().enumerate().filter_map(|(k, name)| Some((k, number(name)?))).min_by(|a, b| near(a).total_cmp(&near(b))) {
                Some((k, _)) => typed.map(|_| k as i32),
                None => text.parse().ok().filter(|k| (0..names.len() as i32).contains(k)),
            };
        }
        if let Scale::Even { low, .. } | Scale::Ratio { low, .. } = self.scale && !low.is_empty() && text == low.to_lowercase() { return Some(0); }
        if let Scale::Ratio { high, .. } = self.scale && !high.is_empty() && text == high.to_lowercase() { return Some(RATIO); }
        let end = text.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | '+'))).unwrap_or(text.len());
        let number: f32 = text[..end].replace(',', ".").parse().ok().filter(|v: &f32| v.is_finite())?;
        let factor = match text[end..].trim() { "khz" | "k" | "s" => 1000.0, _ => 1.0 };
        Some(match self.scale {
            Scale::Even { min, max, steps, .. } => ((number.clamp(min, max) - min) / (max - min) * steps as f32).round() as i32,
            // A number is never the end that has a name.
            Scale::Ratio { min, max, low, high, .. } => {
                let step = ((number * factor).clamp(min, max) / min).log(max / min).mul_add(RATIO as f32, 0.5).floor() as i32;
                step.clamp(i32::from(!low.is_empty()), RATIO - i32::from(!high.is_empty()))
            }
            Scale::Names(_) => unreachable!(),
        })
    }
}

/// The settings of `params`, for a [`Spec`].
pub const fn settings<const N: usize>(params: &[Param; N]) -> [Setting; N] {
    let mut all = [params[0].setting(); N];
    let mut k = 1;
    while k < N {
        all[k] = params[k].setting();
        k += 1;
    }
    all
}

/// The description of an effect with a window of its own.
pub const fn spec(name: &'static str, about: &'static str, settings: &'static [Setting], size: (u32, u32), text: fn(usize, i32) -> String, parse: fn(usize, &str) -> Option<i32>) -> Spec {
    Spec {
        name, word: name, about, settings, studio_settings: 0, version: Some(1), any_version: false, fields: &[], tail: &[],
        blank: None, locate: None, size, cards: &[], controls: &[], display: None,
        mark: Mark { x: 0.0, y: 0.0, anchor: 0.0, stacked: false }, hint: None, labels: &[], text, parse,
        sound: |_, _| unreachable!("the effect has a plug-in of its own"), rings: false,
    }
}

/// Everything a window and a host need of `$params`: `SPEC`, with the texts of its steps.
#[macro_export]
macro_rules! describe {
    ($name:literal, $about:literal, $size:expr, $params:ident) => {
        const SETTINGS: [lemon_small_fx::Setting; $params.len()] = $crate::control::settings(&$params);
        pub const SPEC: lemon_small_fx::Spec =
            $crate::control::spec($name, $about, &SETTINGS, $size, |k, step| $params[k].text(step), |k, text| $params[k].parse(text));
    };
}
