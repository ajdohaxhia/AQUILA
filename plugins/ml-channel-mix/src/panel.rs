// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

mod face;

use crate::{Channel, DRUM_MIX, GUITARS, VOCALS, dsp::MeterFrame};
use lemon_small_fx::{
    Mark, Setting, Sound, Spec,
    params::FxParams,
};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU32, Ordering::Relaxed},
};

const SIZE: (u32, u32) = (1080, 502);

const GUITAR_MODES: &[&str] = &["Clean", "Crunch", "Heavy", "Bypass"];
const DRUM_MODES: &[&str] = &["Kick", "Snare", "Toms", "Overheads", "Room", "Cowbell"];
const TOGGLE: &[&str] = &["Off", "On"];
const ECHO_MODE: &[&str] = &["Auto", "Stereo", "Ping Pong"];
const INPUT_MODES: &[&str] = &["Stereo", "Mono"];
const BASS: &[&str] = &["Off", "Sub", "Low", "Body"];
const TREBLE: &[&str] = &["Off", "Bite", "Air", "Shine"];
const COMP: &[&str] = &["Off", "Smooth", "Punch", "Hard"];
const WIDTH: &[&str] = &["Off", "Double", "Wide", "Spread"];
const GATE: &[&str] = &["Off", "Soft", "Hard"];
const VERBS: [&[&str]; 3] = [
    &["Off", "Tight", "Large", "Chamber"],
    &["Off", "Club", "Hall", "Arena"],
    &["Off", "Studio", "Club", "Hall"],
];
const ECHOES: [&[&str]; 3] = [
    &["Off", "1/16", "1/8", "1/4"],
    &["Off", "1/8", "1/8 D", "1/4"],
    &["Off", "1/16", "1/8 D", "1/4"],
];

const fn amount(id: &'static str, name: &'static str, limit: i32) -> Setting {
    Setting {
        id,
        name,
        range: (-limit, limit),
        start: 0,
        magnet: Some(0),
    }
}

const fn selector(id: &'static str, name: &'static str, last: i32, start: i32) -> Setting {
    Setting {
        id,
        name,
        range: (0, last),
        start,
        magnet: None,
    }
}

const COMMON: [Setting; 16] = [
    amount("input", "Input sensitivity", 100),
    amount("balance", "Balance", 60),
    amount("output", "Output", 100),
    selector("input_mode", "Input mode", 1, 0),
    amount("bass", "Bass", 100),
    selector("bass_character", "Bass character", 3, 1),
    amount("treble", "Treble", 100),
    selector("treble_character", "Treble character", 3, 1),
    amount("compress", "Compression", 100),
    selector("compress_character", "Compression character", 3, 1),
    amount("reverb", "Reverb", 100),
    selector("reverb_character", "Reverb character", 3, 1),
    amount("delay", "Delay", 100),
    selector("delay_character", "Delay division", 3, 1),
    amount("pitch", "Pitch modulation", 100),
    selector("pitch_character", "Pitch character", 3, 1),
];

const fn extended(channel: Channel) -> [Setting; 18] {
    let mut result = [COMMON[0]; 18];
    let mut i = 0;
    while i < COMMON.len() {
        result[i] = COMMON[i];
        i += 1;
    }
    match channel {
        Channel::Guitar => {
            result[16] = selector("guitar_mode", "Guitar mode", 3, 0);
            result[17] = selector("reamp", "Re-amplify", 1, 0);
        }
        Channel::Drum => {
            result[14] = amount("gate", "Gate threshold", 100);
            result[15] = selector("gate_character", "Gate character", 2, 1);
            result[16] = selector("drum_mode", "Drum mode", 5, 0);
            result[17] = selector("polarity", "Invert polarity", 1, 0);
        }
        Channel::Vocal => {}
    }
    result
}

const fn vocals_settings() -> [Setting; crate::PARAM_COUNT] {
    let mut result = [COMMON[0]; crate::PARAM_COUNT];
    let mut i = 0;
    while i < COMMON.len() {
        result[i] = COMMON[i];
        i += 1;
    }
    result[16] = selector("echo_mode", "Delay stereo mode", 2, 0);
    result[17] = selector("auto_gain", "Compressor auto gain", 1, 0);
    result[18] = selector("de_ess", "De-ess", 100, 0);
    result[19] = selector("de_harsh", "De-harsh", 100, 0);
    result
}

const fn guitar_settings() -> [Setting; 19] {
    let base = extended(Channel::Guitar);
    let mut result = [selector("de_harsh", "De-harsh", 100, 0); 19];
    let mut i = 0;
    while i < base.len() {
        result[i] = base[i];
        i += 1;
    }
    result
}

fn choices(channel: Channel, index: usize) -> Option<&'static [&'static str]> {
    let group = channel as usize;
    Some(match index {
        3 => INPUT_MODES,
        5 => BASS,
        7 => TREBLE,
        9 => COMP,
        11 => VERBS[group],
        13 => ECHOES[group],
        15 if channel == Channel::Drum => GATE,
        15 => WIDTH,
        16 if channel == Channel::Vocal => ECHO_MODE,
        16 if channel == Channel::Guitar => GUITAR_MODES,
        16 => DRUM_MODES,
        17 => TOGGLE,
        _ => return None,
    })
}

fn value_text(channel: Channel, index: usize, value: i32) -> String {
    if let Some(labels) = choices(channel, index) {
        return labels.get(value as usize).unwrap_or(&labels[0]).to_string();
    }
    let value = value as f32 * 0.1;
    if index >= 18 {
        format!("{:.0}%", value * 10.0)
    } else if index < 3 || index == 4 || index == 6 {
        format!("{value:+.1} dB")
    } else {
        format!("{value:+.1}")
    }
}

fn parse(channel: Channel, index: usize, text: &str) -> Option<i32> {
    let text = text.trim();
    if let Some(labels) = choices(channel, index) {
        return labels
            .iter()
            .position(|label| label.eq_ignore_ascii_case(text))
            .map(|i| i as i32)
            .or_else(|| text.parse().ok());
    }
    let value = text.trim_end_matches("dB").trim_end_matches('%').trim().parse::<f32>().ok()?;
    if index >= 18 { return value.is_finite().then_some(value.round() as i32); }
    value.is_finite().then_some((value * 10.0).round() as i32)
}

struct StandaloneSound {
    channel: Channel,
    engine: crate::dsp::Engine,
    params: [i32; crate::PARAM_COUNT],
}

impl Sound for StandaloneSound {
    fn set(&mut self, values: &[i32]) {
        self.params[..values.len()].copy_from_slice(values);
    }
    fn set_sample_rate(&mut self, rate: u32) {
        self.engine = crate::dsp::Engine::new(self.channel, rate as f32);
    }
    fn reset(&mut self) {
        self.engine.reset();
    }
    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.engine.process(left, right, &self.params, false, None);
    }
}

fn sound(channel: Channel, rate: u32, values: &[i32]) -> Box<dyn Sound> {
    let mut sound = StandaloneSound {
        channel,
        engine: crate::dsp::Engine::new(channel, rate as f32),
        params: [0; crate::PARAM_COUNT],
    };
    sound.set(values);
    Box::new(sound)
}

const fn spec(
    name: &'static str,
    settings: &'static [Setting],
    text: fn(usize, i32) -> String,
    parse: fn(usize, &str) -> Option<i32>,
    sound: fn(u32, &[i32]) -> Box<dyn Sound>,
) -> Spec {
    Spec {
        name,
        word: name,
        about: name,
        settings,
        studio_settings: 0,
        version: Some(1),
        any_version: false,
        fields: &[],
        tail: &[],
        size: SIZE,
        cards: &[],
        controls: &[],
        display: None,
        mark: Mark {
            x: 10.0,
            y: 10.0,
            anchor: 0.0,
            stacked: false,
        },
        hint: None,
        labels: &[],
        text,
        parse,
        sound,
        rings: true,
        blank: None,
        locate: None,
    }
}

pub(super) static VOCALS_SPEC: Spec = spec(
    VOCALS,
    &vocals_settings(),
    |i, v| value_text(Channel::Vocal, i, v),
    |i, s| parse(Channel::Vocal, i, s),
    |r, v| sound(Channel::Vocal, r, v),
);
pub(super) static GUITARS_SPEC: Spec = spec(
    GUITARS,
    &guitar_settings(),
    |i, v| value_text(Channel::Guitar, i, v),
    |i, s| parse(Channel::Guitar, i, s),
    |r, v| sound(Channel::Guitar, r, v),
);
pub(super) static DRUMS_SPEC: Spec = spec(
    DRUM_MIX,
    &extended(Channel::Drum),
    |i, v| value_text(Channel::Drum, i, v),
    |i, s| parse(Channel::Drum, i, s),
    |r, v| sound(Channel::Drum, r, v),
);

#[derive(Default)]
pub(super) struct Meters {
    peak: [AtomicU32; 4],
    clipped: AtomicU32,
    reduction: AtomicU32,
    deharsh: AtomicU32,
    rate: AtomicU32,
}

impl Meters {
    pub fn update(&self, frame: MeterFrame, frames: usize, rate: f32) {
        let decay = (-(frames as f32) / (rate * 0.24)).exp();
        let mut clipped = 0;
        for (i, peak) in frame.input.into_iter().chain(frame.output).enumerate() {
            Self::hold(&self.peak[i], peak, decay);
            if peak >= 1.0 {
                clipped |= 1 << i;
            }
        }
        if clipped != 0 {
            self.clipped.fetch_or(clipped, Relaxed);
        }
        Self::hold(&self.reduction, 1.0 - frame.compression, decay);
        Self::hold(&self.deharsh, frame.deharsh, decay);
        self.rate.store(rate.to_bits(), Relaxed);
    }

    fn hold(value: &AtomicU32, next: f32, decay: f32) {
        let previous = f32::from_bits(value.load(Relaxed));
        value.store(next.max(previous * decay).to_bits(), Relaxed);
    }

    pub fn clear(&self) {
        self.clipped.store(0, Relaxed);
        for peak in &self.peak {
            peak.store(0, Relaxed);
        }
        self.reduction.store(0, Relaxed);
        self.deharsh.store(0, Relaxed);
    }
}

#[derive(Default)]
struct Comparison {
    second: bool,
    other: Option<[i32; crate::PARAM_COUNT]>,
}

pub(super) struct Panel {
    channel: Channel,
    pub params: Arc<FxParams>,
    pub meters: Meters,
    comparison: Mutex<Comparison>,
}

impl Panel {
    pub fn new(channel: Channel, spec: &'static Spec) -> Self {
        Self {
            channel,
            params: Arc::new(FxParams::new(spec)),
            meters: Meters::default(),
            comparison: Mutex::default(),
        }
    }
}
