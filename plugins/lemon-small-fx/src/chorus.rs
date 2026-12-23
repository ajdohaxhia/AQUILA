// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Lemon Chorus: Lemon Studio's chorus (a recreation of FL's Fruity Chorus) as a plugin. The sound is
//! `os_engine::effects::chorus`, started as a loaded project's slot (lines empty, LFO phases from the fixed seed); the
//! editor has two rows: the chorus and the crossover, then the three LFOs.
//!
// spec: plugins/lemon-chorus.md, plugins/fruity-chorus.md

use nih_plug::prelude::*;

use os_engine::effects::chorus::{self as dsp, Chorus, Settings};
use os_ui::Rect;

use crate::params::{leading_number, nearest_rising};
use crate::{Card, Control, Kind, Mark, Setting, SmallFx, Sound, Spec};

const fn setting(id: &'static str, name: &'static str, k: usize) -> Setting {
    Setting { id, name, range: dsp::RANGES[k], start: dsp::DEFAULTS[k], magnet: None }
}

/// The settings in the original's order (spec §5).
const QUALITY: usize = dsp::PARAMS;
const DRY_LEVEL: usize = dsp::PARAMS + 1;
const MODE: usize = dsp::PARAMS + 2;
pub const SETTINGS: [Setting; dsp::PARAMS + 3] = [
    setting("delay", "Delay", dsp::DELAY),
    setting("depth", "Depth", dsp::DEPTH),
    setting("stereo", "Stereo", dsp::STEREO),
    setting("speed1", "LFO 1 speed", dsp::SPEED[0]),
    setting("speed2", "LFO 2 speed", dsp::SPEED[1]),
    setting("speed3", "LFO 3 speed", dsp::SPEED[2]),
    setting("wave1", "LFO 1 wave", dsp::WAVE[0]),
    setting("wave2", "LFO 2 wave", dsp::WAVE[1]),
    setting("wave3", "LFO 3 wave", dsp::WAVE[2]),
    setting("cross", "Cross type", dsp::CROSS_TYPE),
    setting("cutoff", "Cross cutoff", dsp::CROSS_CUTOFF),
    setting("wet", "Wet only", dsp::WET_ONLY),
    Setting { id: "quality", name: "Delay interpolation", range: (0, 1), start: 0, magnet: None },
    Setting { id: "dry_level", name: "Dry level", range: (0, 1), start: 0, magnet: None },
    Setting { id: "mode", name: "Chorus mode", range: (0, 1), start: 0, magnet: None },
];

/// Editor layout (spec §2), as the original's: a grid of tiles, three across and four down. The page's spans end before
/// their last number (158 x 46, 6 px apart); `Control::Tile` takes end-inclusive edges, so the last pixel is one less.
const fn tile(id: &'static str, col: usize, row: usize, caption: &'static str) -> Control {
    let (x0, y0) = (8.0 + 164.0 * col as f32, 8.0 + 52.0 * row as f32);
    Control::Tile { id, x0, y0, x1: x0 + 158.0 - 1.0, y1: y0 + 46.0 - 1.0, caption }
}

/// The stored value of each wave's lowest setting, and the top for the last (the typed-in names).
pub const WAVES: &[(&str, i32)] = &[("ARC", 0), ("SHARP ARC", 342), ("SINES", 683), ("SHARP SINES", 1024)];

pub(crate) const MODES: &[&str] = &["Classic Chorus", "Vintage Chorus"];

const CONTROLS: [Control; 15] = [
    tile("delay", 0, 0, "DELAY"),
    tile("depth", 1, 0, "DEPTH"),
    tile("stereo", 2, 0, "STEREO"),
    tile("speed1", 0, 1, "LFO 1 FREQ"),
    tile("speed2", 1, 1, "LFO 2 FREQ"),
    tile("speed3", 2, 1, "LFO 3 FREQ"),
    tile("wave1", 0, 2, "LFO 1 WAVE"),
    tile("wave2", 1, 2, "LFO 2 WAVE"),
    tile("wave3", 2, 2, "LFO 3 WAVE"),
    tile("cross", 0, 3, "CROSS TYPE"),
    tile("cutoff", 1, 3, "CROSS CUTOFF"),
    tile("wet", 2, 3, "WET ONLY"),
    Control::Choice { id: "quality", x: 16.0, top: 250.0, names: &["Linear", "Cubic HQ"] },
    Control::Choice { id: "dry_level", x: 121.0, top: 250.0, names: &["Classic dry", "Unity dry"] },
    Control::Choice { id: "mode", x: 220.0, top: 250.0, names: MODES },
];

pub const SPEC: &Spec = &Spec {
    name: "ML Chorus",
    word: "CHORUS",
    about: "AQUILA's chorus",
    settings: &SETTINGS,
    studio_settings: 3,
    version: Some(dsp::VERSION),
    any_version: false,
    fields: &[],
    tail: &[],
    blank: None,
    locate: None,
    size: (502, 292),
    cards: &[Card { x0: 8.0, x1: 494.0, y0: 245.0, y1: 287.0, heading: "" }],
    controls: &CONTROLS,
    display: None,
    mark: Mark { x: 494.0, y: 229.0, anchor: 1.0, stacked: false },
    hint: Some(Rect::new(8.0, 218.0, 486.0, 22.0)),
    labels: &[],
    text,
    parse,
    sound,
    rings: true,
};

/// The delay in ms: `x * 29.95 + 0.05`.
fn delay_ms(v: i32) -> f64 {
    f64::from(dsp::position(dsp::DELAY, v)) * 29.95 + 0.05
}

/// The depth in ms: `5 x`.
fn depth_ms(v: i32) -> f64 {
    f64::from(dsp::position(dsp::DEPTH, v)) * 5.0
}

/// How far the right side's LFOs run ahead, in degrees (one table entry is 360 / 4096; 0 is one entry behind).
fn stereo_deg(v: i32) -> f64 {
    f64::from(dsp::stereo(dsp::position(dsp::STEREO, v)) as i32) * 360.0 / 4096.0
}

/// An LFO's speed in Hz: `5 x^2` (the sound's step per sample gives it at every rate, to its rounding).
fn speed_hz(k: usize, v: i32) -> f64 {
    let x = f64::from(dsp::position(k, v));
    5.0 * x * x
}

fn cutoff_hz(v: i32) -> f64 {
    f64::from(dsp::cutoff_hz(dsp::position(dsp::CROSS_CUTOFF, v)))
}

/// A frequency to a little better than the knob's step: 0.1 Hz below 1 kHz, 1 Hz below 10 kHz, 10 Hz above.
pub fn hz_text(hz: f64) -> String {
    match hz {
        hz if hz < 1000.0 => format!("{hz:.1}Hz"),
        hz if hz < 10000.0 => format!("{:.3}kHz", hz / 1000.0),
        hz => format!("{:.2}kHz", hz / 1000.0),
    }
}

const WAVE_NAMES: [&str; 4] = ["Arc", "Sharp arc", "Sines", "Sharp sines"];

/// Value texts (spec §3, Lemon Studio's choice).
fn text(k: usize, v: i32) -> String {
    let on = || dsp::switch(dsp::position(k, v));
    match k {
        MODE => if v == 0 { "Classic Chorus" } else { "Vintage Chorus" }.into(),
        QUALITY => if v == 0 { "Linear" } else { "Cubic HQ" }.into(),
        DRY_LEVEL => if v == 0 { "Classic dry" } else { "Unity dry" }.into(),
        dsp::DELAY => format!("{:.2}ms", delay_ms(v)),
        dsp::DEPTH => format!("{:.2}ms", depth_ms(v)),
        dsp::STEREO => format!("{:.1} deg", stereo_deg(v)),
        dsp::CROSS_TYPE => if on() { "Lows" } else { "Highs" }.into(),
        dsp::CROSS_CUTOFF => hz_text(cutoff_hz(v)),
        dsp::WET_ONLY => if on() { "On" } else { "Off" }.into(),
        k if dsp::WAVE.contains(&k) => WAVE_NAMES[dsp::shape(dsp::position(k, v))].into(),
        k => format!("{:.2}Hz", speed_hz(k, v)),
    }
}

fn parse(k: usize, s: &str) -> Option<i32> {
    let range = SETTINGS[k].range;
    let low = s.trim().to_ascii_lowercase();
    match k {
        MODE => match low.as_str() {
            "classic" | "classic chorus" | "0" => Some(0),
            "vintage" | "vintage chorus" | "1" => Some(1),
            _ => None,
        },
        QUALITY => match s.trim().to_ascii_lowercase().as_str() {
            "linear" | "0" => Some(0),
            "cubic hq" | "1" => Some(1),
            _ => None,
        },
        DRY_LEVEL => match s.trim().to_ascii_lowercase().as_str() {
            "classic dry" | "0" => Some(0),
            "unity dry" | "1" => Some(1),
            _ => None,
        },
        dsp::DELAY => Some(nearest_rising(range, leading_number(&low)?, delay_ms)),
        dsp::DEPTH => Some(nearest_rising(range, leading_number(&low)?, depth_ms)),
        dsp::STEREO => Some(nearest_rising(range, leading_number(&low)?, stereo_deg)),
        dsp::CROSS_TYPE => {
            if low.starts_with("low") {
                Some(range.1)
            } else {
                low.starts_with("high").then_some(range.0)
            }
        }
        dsp::CROSS_CUTOFF => {
            let x = leading_number(&low)?;
            Some(nearest_rising(range, if low.contains('k') { x * 1000.0 } else { x }, cutoff_hz))
        }
        dsp::WET_ONLY => match low.as_str() {
            "on" | "yes" => Some(range.1),
            "off" | "no" => Some(range.0),
            _ => None,
        },
        k if dsp::WAVE.contains(&k) => {
            let at = if low.starts_with("sharp s") {
                3
            } else if low.starts_with("sharp") {
                1
            } else if low.starts_with("sin") {
                2
            } else if low.starts_with("arc") {
                0
            } else {
                return None;
            };
            Some(WAVES[at].1)
        }
        k => Some(nearest_rising(range, leading_number(&low)?, |v| speed_hz(k, v))),
    }
}

fn settings(v: &[i32]) -> Settings {
    Settings { v: std::array::from_fn(|k| v[k]) }
}

// A stereo modulated delay with bandwidth limiting and soft drive, inspired by
// analog bucket-brigade choruses. The classic renderer owns its original state.
const VINTAGE_LINE: usize = 4096;

#[derive(Clone)]
struct Vintage {
    lines: [[f32; VINTAGE_LINE]; 2],
    write: usize,
    phase: f32,
    color: [f32; 2],
}

impl Default for Vintage {
    fn default() -> Self {
        Self { lines: [[0.0; VINTAGE_LINE]; 2], write: 0, phase: 0.0, color: [0.0; 2] }
    }
}

impl Vintage {
    fn process(&mut self, rate: u32, v: &[i32; SETTINGS.len()], left: &mut [f32], right: &mut [f32]) {
        let rate = rate.max(1) as f32;
        let base = (delay_ms(v[dsp::DELAY]) as f32 * 0.32 + 2.0) * rate * 0.001;
        let depth = (depth_ms(v[dsp::DEPTH]) as f32 * rate * 0.001 * 0.52).min(base * 0.8);
        let offset = dsp::position(dsp::STEREO, v[dsp::STEREO]) * 0.5;
        let step = speed_hz(dsp::SPEED[0], v[dsp::SPEED[0]]) as f32 / rate;
        let tone = 1.0 - (-std::f32::consts::TAU * 5400.0 / rate).exp();
        let dry = if dsp::switch(dsp::position(dsp::WET_ONLY, v[dsp::WET_ONLY])) {
            0.0
        } else if v[DRY_LEVEL] == 1 { 1.0 } else { 0.7 };
        let mask = VINTAGE_LINE - 1;
        for (l, r) in left.iter_mut().zip(right) {
            for (ch, sample) in [l, r].into_iter().enumerate() {
                let cycle = (self.phase + offset * ch as f32).fract();
                let triangle = 1.0 - (cycle * 4.0 - 2.0).abs();
                let delay = (base + depth * triangle).clamp(1.0, (VINTAGE_LINE - 2) as f32);
                let whole = delay as usize;
                let frac = delay - whole as f32;
                let line = &mut self.lines[ch];
                let a = line[self.write.wrapping_sub(whole) & mask];
                let b = line[self.write.wrapping_sub(whole + 1) & mask];
                self.color[ch] += tone * (a + (b - a) * frac - self.color[ch]);
                let input = *sample;
                line[self.write] = input / (1.0 + 0.18 * input.abs());
                *sample = input * dry + self.color[ch] * 0.55;
            }
            self.write = (self.write + 1) & mask;
            self.phase = (self.phase + step).fract();
        }
    }
}

struct ChorusSound {
    classic: Chorus,
    vintage: Vintage,
    rate: u32,
    values: [i32; SETTINGS.len()],
}

impl Clone for ChorusSound {
    fn clone(&self) -> Self {
        Self { classic: self.classic.clone(), vintage: self.vintage.clone(), rate: self.rate, values: self.values }
    }

    fn clone_from(&mut self, source: &Self) {
        self.classic.copy_state_from(&source.classic);
        self.vintage.clone_from(&source.vintage);
        self.rate = source.rate;
        self.values = source.values;
    }
}

impl Sound for ChorusSound {
    fn set(&mut self, v: &[i32]) {
        let previous = self.values[MODE];
        self.values = std::array::from_fn(|k| v.get(k).copied().unwrap_or(SETTINGS[k].start));
        self.classic.set(&settings(&self.values));
        self.classic.set_quality(self.values[QUALITY] == 1, self.values[DRY_LEVEL] == 1);
        if self.values[MODE] != previous {
            if self.values[MODE] == 1 {
                self.vintage = Vintage::default();
            } else {
                self.classic.start();
            }
        }
    }

    fn set_sample_rate(&mut self, rate: u32) {
        self.rate = rate;
        self.classic.set_sample_rate(rate);
    }

    fn reset(&mut self) {
        self.classic.start();
        self.vintage = Vintage::default();
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        if self.values[MODE] == 1 {
            self.vintage.process(self.rate, &self.values, left, right);
        } else {
            self.classic.process(left, right);
        }
    }
}

fn sound(rate: u32, v: &[i32]) -> Box<dyn Sound> {
    let mut effect = ChorusSound {
        classic: Chorus::with_settings(rate, &settings(v)),
        vintage: Vintage::default(),
        rate,
        values: std::array::from_fn(|k| SETTINGS[k].start),
    };
    effect.set(v);
    super::quality::ControlTransition::<_, { SETTINGS.len() }>::boxed(effect, v, rate)
}

pub struct ChorusKind;

impl Kind for ChorusKind {
    const SPEC: &'static Spec = SPEC;
    const CLAP_ID: &'static str = "org.lemonstudio.lemon-chorus";
    const CLAP_DESCRIPTION: &'static str = "AQUILA's chorus";
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Chorus, ClapFeature::Stereo];
    const VST3_CLASS_ID: [u8; 16] = *b"LemonStudioChrus";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Modulation];
}

pub type LemonChorus = SmallFx<ChorusKind>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_texts_and_typed_values() {
        // The defaults.
        assert_eq!(text(dsp::DELAY, 512), "15.03ms");
        assert_eq!(text(dsp::DEPTH, 2250), "2.25ms");
        assert_eq!(text(dsp::STEREO, 341), "59.9 deg");
        assert_eq!(text(dsp::STEREO, 0), "-0.1 deg");
        assert_eq!(text(dsp::STEREO, 1024), "179.9 deg");
        assert_eq!(text(dsp::SPEED[0], 1500), "0.45Hz");
        assert_eq!(text(dsp::SPEED[2], 5000), "5.00Hz");
        assert_eq!(text(dsp::WAVE[0], 23), "Arc");
        assert_eq!(text(dsp::WAVE[1], 341), "Arc");
        assert_eq!(text(dsp::WAVE[1], 342), "Sharp arc");
        assert_eq!(text(dsp::WAVE[2], 1023), "Sines");
        assert_eq!(text(dsp::WAVE[2], 1024), "Sharp sines");
        assert_eq!(text(dsp::CROSS_TYPE, 25), "Highs");
        assert_eq!(text(dsp::CROSS_TYPE, 26), "Lows");
        assert_eq!(text(dsp::CROSS_CUTOFF, 2500), "320.2Hz");
        assert_eq!(text(dsp::CROSS_CUTOFF, 5000), "12.54kHz");
        assert_eq!(text(dsp::CROSS_CUTOFF, 0), "8.2Hz");
        assert_eq!(text(dsp::CROSS_CUTOFF, 3277), "1.001kHz");
        assert_eq!(text(dsp::WET_ONLY, 256), "Off");
        assert_eq!(text(dsp::WET_ONLY, 257), "On");
        assert_eq!(parse(dsp::DELAY, "30"), Some(1024));
        assert_eq!(parse(dsp::DEPTH, "2.25 ms"), Some(2250));
        assert_eq!(parse(dsp::SPEED[1], "5"), Some(5000));
        assert_eq!(parse(dsp::WAVE[0], "Sharp sines"), Some(1024));
        assert_eq!(parse(dsp::WAVE[0], "sines"), Some(683));
        assert_eq!(parse(dsp::WAVE[0], "square"), None);
        assert_eq!(parse(dsp::CROSS_TYPE, "lows"), Some(100));
        assert_eq!(parse(dsp::CROSS_CUTOFF, "12.54kHz"), Some(5000));
        assert_eq!(parse(dsp::CROSS_CUTOFF, "320.2"), Some(2500));
        assert_eq!(parse(dsp::WET_ONLY, "on"), Some(1024));
    }

    #[test]
    fn vintage_round_trips_and_produces_a_distinct_silent_safe_stereo_effect() {
        let mut old = Settings::default().to_state();
        old.extend(1_i32.to_le_bytes());
        old.extend(1_i32.to_le_bytes());
        old.extend(b"MLDSP1\0\0");
        let mut v = crate::params::values_of(SPEC, &old);
        assert_eq!(&v[QUALITY..], &[1, 1, 0]);
        v[MODE] = 1;
        let saved = crate::params::to_fl(SPEC, &v, &old);
        assert_eq!(crate::params::values_of(SPEC, &saved), v);
        assert_eq!(crate::params::studio_base_len(SPEC, &saved), dsp::STATE_LEN);
        for rate in [44_100, 48_000, 96_000, 192_000] {
            let input: Vec<f32> = (0..4096).map(|i| (i as f32 * 0.073).sin() * 0.6).collect();
            let (mut l, mut r) = (input.clone(), input.clone());
            let mut effect = sound(rate, &v);
            effect.process(&mut l, &mut r);
            assert!(l.iter().chain(&r).all(|x| x.is_finite()));
            assert!(l.iter().zip(&r).any(|(l, r)| (l-r).abs() > 0.01));
            let (mut classic_l, mut classic_r) = (input.clone(), input);
            sound(rate, &crate::params::values_of(SPEC, &old)).process(&mut classic_l, &mut classic_r);
            assert!(l.iter().zip(&classic_l).any(|(a, b)| (a-b).abs() > 0.01));
            effect.reset();
            l.fill(0.0);
            r.fill(0.0);
            effect.process(&mut l, &mut r);
            assert!(l.iter().chain(&r).all(|&x| x == 0.0));
        }
    }

    /// The plugin plays the engine's sound: the same samples as a slot started on the same phases.
    #[test]
    fn the_plugin_plays_the_slots_sound() {
        // FL's "Light HF" preset.
        let v = [128, 1534, 480, 2695, 0, 1914, 0, 0, 949, 0, 4479, 0];
        let mut s = sound(48000, &v);
        let mut c = Chorus::with_settings(48000, &settings(&v));
        let input = |i: usize| ((i as f32) * 0.031).sin() * 0.5;
        let (mut l, mut r): (Vec<f32>, Vec<f32>) = (0..1500).map(|i| (input(i), -input(i + 7))).unzip();
        let (mut l2, mut r2) = (l.clone(), r.clone());
        s.process(&mut l, &mut r);
        c.process(&mut l2, &mut r2);
        assert_eq!((l, r), (l2, r2));
        // A reset empties the lines: silence in, silence out.
        s.reset();
        let (mut l, mut r) = (vec![0.0f32; 512], vec![0.0f32; 512]);
        s.process(&mut l, &mut r);
        assert!(l.iter().chain(&r).all(|&x| x == 0.0));
    }
}
