// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Offline, editable balance and stock processing of the live Mixer graph.
mod context;
mod genre;
mod processing;
mod quality;
mod reference;
mod setup;
mod staging;
mod view;
mod localization;
use crate::{
    app::App,
    dialog::{Answer, Body, Modal, Reply},
    history::{self, Snap},
    mixer,
};
use ebur128::{EbuR128, Mode};
use genre::Genre;
use os_engine::{Engine, Sample, laws::fader_gain};
use os_model::{
    MixerTrack, Project,
    target::{Target, decode},
};
use processing::{Addition, Fx};
pub(crate) use reference::startup_profile_count;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};
use view::button;
use localization::text as tr;

pub(crate) const VISIBILITY: &str = "visible_mixer-mix-assistant";
pub(crate) const AUTO_VOCAL_VISIBILITY: &str = "visible_playlist-auto-vocal";
pub(crate) const SCAN_VISIBILITY: &str = "visible_mixer-mix-assistant-waveform";
pub(crate) const OPTIONS_VISIBILITY: &str = "visible_mixer-mix-assistant-pass-options";
const HEADROOM: f64 = -6.0;
const BALANCE_HEADROOM: f64 = -3.0;
const MAX_MOVE: f64 = 14.0;
const EXCERPT_SECONDS: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    Unknown,
    General,
    LeadVocal,
    BackingVocal,
    Kick,
    Drums,
    Snare,
    SnareTop,
    SnareBottom,
    Overheads,
    AcousticGuitar,
    ElectricGuitar,
    DistortedGuitar,
    Bass,
    Lead,
    Music,
    Pad,
    Bus,
    DrumBus,
    VocalBus,
    InstrumentBus,
    BassBus,
    MixBus,
    Return,
}

impl Role {
    const ALL: [Self; 23] = [
        Self::General,
        Self::LeadVocal,
        Self::BackingVocal,
        Self::Kick,
        Self::Drums,
        Self::Snare,
        Self::SnareTop,
        Self::SnareBottom,
        Self::Overheads,
        Self::AcousticGuitar,
        Self::ElectricGuitar,
        Self::DistortedGuitar,
        Self::Bass,
        Self::Lead,
        Self::Music,
        Self::Pad,
        Self::Return,
        Self::Bus,
        Self::DrumBus,
        Self::VocalBus,
        Self::InstrumentBus,
        Self::BassBus,
        Self::MixBus,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Unknown => "Choose role",
            Self::General => "General track",
            Self::LeadVocal => "Lead vocal",
            Self::BackingVocal => "Backing vocals",
            Self::Kick => "Kick",
            Self::Drums => "Drums",
            Self::Snare => "Snare",
            Self::SnareTop => "Snare top",
            Self::SnareBottom => "Snare bottom",
            Self::Overheads => "Overheads",
            Self::AcousticGuitar => "Acoustic guitar",
            Self::ElectricGuitar => "Electric guitar",
            Self::DistortedGuitar => "Distorted guitar",
            Self::Bass => "Bass",
            Self::Lead => "Lead",
            Self::Music => "Instrument",
            Self::Pad => "Pad",
            Self::Bus => "General bus",
            Self::DrumBus => "Drum bus",
            Self::VocalBus => "Vocal bus",
            Self::InstrumentBus => "Instrument bus",
            Self::BassBus => "Bass bus",
            Self::MixBus => "Main mix bus",
            Self::Return => "FX return",
        }
    }

    fn family(self) -> Self {
        match self {
            Self::AcousticGuitar | Self::ElectricGuitar | Self::DistortedGuitar => Self::Music,
            Self::Snare | Self::SnareTop | Self::SnareBottom | Self::Overheads => Self::Drums,
            other => other,
        }
    }

    pub(crate) fn is_bus(self) -> bool {
        matches!(
            self,
            Self::Bus
                | Self::DrumBus
                | Self::VocalBus
                | Self::InstrumentBus
                | Self::BassBus
                | Self::MixBus
        )
    }

    /// Starting differences in active loudness, relative to a lead.
    fn target(self) -> f64 {
        match self {
            Self::LeadVocal | Self::Lead | Self::VocalBus => 0.0,
            Self::Snare | Self::SnareTop | Self::Overheads | Self::Drums | Self::DrumBus => -2.0,
            Self::SnareBottom => -6.0,
            Self::Bass
            | Self::Kick
            | Self::AcousticGuitar
            | Self::ElectricGuitar
            | Self::DistortedGuitar
            | Self::Music
            | Self::Bus
            | Self::BassBus
            | Self::InstrumentBus
            | Self::MixBus => -4.0,
            Self::Unknown | Self::General => -5.0,
            Self::BackingVocal => -6.0,
            Self::Pad => -8.0,
            Self::Return => -12.0,
        }
    }

    pub(crate) fn guess(name: &str, receives_audio: bool) -> Self {
        // Split camel case as well as separators, e.g. VocalMix, VOX_BUS and BackMid.
        let mut separated = String::with_capacity(name.len());
        let mut chars = name.chars().peekable();
        let mut previous: Option<char> = None;
        while let Some(ch) = chars.next() {
            if ch.is_uppercase()
                && (previous.is_some_and(char::is_lowercase)
                    || previous.is_some_and(char::is_uppercase)
                        && chars.peek().is_some_and(|ch| ch.is_lowercase()))
            {
                separated.push(' ');
            }
            separated.extend(ch.to_lowercase());
            previous = Some(ch);
        }
        let words: Vec<_> = separated.split(|c: char| !c.is_alphabetic()).collect();
        let has = |tokens: &[&str]| words.iter().any(|word| tokens.contains(word));
        let vocal = has(&[
            "vocal", "vocals", "vox", "voice", "acapella", "gesang", "stimme",
        ]);
        let drums = has(&[
            "drum",
            "drums",
            "drm",
            "snare",
            "clap",
            "hihat",
            "hh",
            "hihats",
            "hat",
            "hats",
            "oh",
            "overheads",
            "overhead",
            "ohl",
            "ohr",
            "tom",
            "toms",
            "percussion",
            "perc",
            "cymbals",
            "crash",
            "cymbal",
            "ride",
            "shaker",
        ]);
        let bass = has(&["bass", "sub", "subbass"]) || separated.trim().starts_with("808");
        let backing = has(&["bgv", "bvox", "adlib", "adlibs", "choir", "backmid", "backing"])
            || (vocal
                && has(&[
                    "back",
                    "backing",
                    "harmony",
                    "harmonies",
                    "harm",
                    "double",
                    "doubles",
                    "dbl",
                ]))
            || (has(&["back", "backing"]) && has(&["mid", "left", "right", "l", "r"]));
        let instrument = has(&[
            "instrument",
            "instruments",
            "inst",
            "guitar",
            "guitars",
            "gtr",
            "git",
            "piano",
            "keys",
            "organ",
            "strings",
            "brass",
            "violins",
            "violin",
            "rhodes",
            "keyboard",
            "keyboards",
            "arp",
            "synth",
            "flute",
            "chords",
            "sax",
        ]);
        if has(&["return", "parallel"])
            || (has(&["fx", "effects", "aux", "reverb", "verb", "delay"]) && receives_audio)
        {
            return Self::Return;
        }
        if receives_audio
            || has(&["bus", "buss", "group", "submix", "premaster"])
            || has(&["mix"]) && (vocal || drums || bass || instrument)
        {
            return if vocal || backing {
                Self::VocalBus
            } else if drums {
                Self::DrumBus
            } else if bass {
                Self::BassBus
            } else if instrument {
                Self::InstrumentBus
            } else if has(&["mix", "mixbus", "premaster", "master", "stereo", "sum"]) {
                Self::MixBus
            } else {
                Self::Bus
            };
        }
        if backing {
            Self::BackingVocal
        } else if vocal {
            Self::LeadVocal
        } else if has(&["kick", "kicks", "bd"]) {
            Self::Kick
        } else if has(&["snare", "snares", "snr", "sd"]) {
            if has(&["bottom", "bot", "under", "btm"]) {
                Self::SnareBottom
            } else if has(&["top", "upper", "over"]) {
                Self::SnareTop
            } else {
                Self::Snare
            }
        } else if has(&["oh", "ohl", "ohr", "overhead", "overheads"]) {
            Self::Overheads
        } else if drums {
            Self::Drums
        } else if bass {
            Self::Bass
        } else if has(&["pad", "pads", "texture", "atmosphere"]) {
            Self::Pad
        } else if has(&["guitar", "guitars", "git", "gtr"]) {
            if has(&["distorted", "distortion", "dist", "crunch", "highgain"]) {
                Self::DistortedGuitar
            } else if has(&["acoustic", "acu", "ac", "nylon", "steel"]) {
                Self::AcousticGuitar
            } else if has(&["electric", "elec", "clean"]) || has(&["e"]) && has(&["git", "gtr"]) {
                Self::ElectricGuitar
            } else {
                Self::Music
            }
        } else if has(&["lead", "solo", "melody"]) {
            Self::Lead
        } else if instrument {
            Self::Music
        } else if has(&["reverb", "verb", "delay"]) {
            Self::Return
        } else {
            Self::Unknown
        }
    }
}

struct Meter {
    observer: quality::Observer,
    meter: EbuR128,
    window: usize,
    count: usize,
    values: Vec<f32>,
    peak: f32,
    clip_count: Option<u64>,
    low: [f64; 2],
    low_alpha: f64,
    low_energy: f64,
    sub: [f64; 2],
    treble: [f64; 2],
    sub_alpha: f64,
    treble_alpha: f64,
    sub_energy: f64,
    high_energy: f64,
    side_energy: f64,
    energy: f64,
}

impl Meter {
    fn new(rate: u32, mode: Mode) -> Result<Self, String> {
        Ok(Self {
            observer: quality::Observer::new(rate),
            meter: EbuR128::new(2, rate, mode | Mode::TRUE_PEAK).map_err(|e| e.to_string())?,
            window: ((rate as usize + 5) / 10) * 8,
            count: 0,
            values: Vec::new(),
            peak: 0.0,
            clip_count: mode.contains(Mode::I).then_some(0),
            low: [0.0; 2],
            low_alpha: 1.0 - (-std::f64::consts::TAU * 150.0 / f64::from(rate)).exp(),
            low_energy: 0.0,
            sub: [0.; 2],
            treble: [0.; 2],
            sub_alpha: 1.0 - (-std::f64::consts::TAU * 30.0 / f64::from(rate)).exp(),
            treble_alpha: 1.0 - (-std::f64::consts::TAU * 5000.0 / f64::from(rate)).exp(),
            sub_energy: 0.,
            high_energy: 0.,
            side_energy: 0.,
            energy: 0.0,
        })
    }

    fn feed(&mut self, mut audio: &[f32]) -> Result<(), String> {
        if audio.iter().any(|sample| !sample.is_finite()) {
            return Err(
                "A Mixer track returned invalid audio. Check its effects and try again.".into(),
            );
        }
        if let Some(count) = &mut self.clip_count {
            *count += audio.iter().filter(|v| v.abs() >= 1.).count() as u64;
        }
        self.observer.feed(audio);
        while !audio.is_empty() {
            let used = (self.window - self.count).min(audio.len());
            let (head, tail) = audio.split_at(used);
            for frame in head.chunks_exact(2) {
                self.side_energy += 0.5 * f64::from(frame[0] - frame[1]).powi(2);
                for (ch, (low, &sample)) in self.low.iter_mut().zip(frame).enumerate() {
                    self.peak = self.peak.max(sample.abs());
                    let sample = f64::from(sample);
                    *low += self.low_alpha * (sample - *low);
                    self.low_energy += *low * *low;
                    self.sub[ch] += self.sub_alpha * (sample - self.sub[ch]);
                    self.treble[ch] += self.treble_alpha * (sample - self.treble[ch]);
                    self.sub_energy += self.sub[ch].powi(2);
                    self.high_energy += (sample - self.treble[ch]).powi(2);
                    self.energy += sample * sample;
                }
            }
            self.meter.add_frames_f32(head).map_err(|e| e.to_string())?;
            self.count += used;
            if self.count == self.window {
                self.finish_window();
            }
            audio = tail;
        }
        Ok(())
    }

    fn finish_window(&mut self) {
        self.values
            .push(self.meter.loudness_momentary().unwrap_or(f64::NEG_INFINITY) as f32);
        self.count = 0;
    }

    fn report(&mut self, track: usize) -> serde_json::Value {
        let integrated = self.meter.loudness_global().ok().filter(|v| v.is_finite());
        let _ = self.meter.add_frames_f32(&[0.; 128]);
        let peak = self
            .meter
            .true_peak(0)
            .unwrap_or_default()
            .max(self.meter.true_peak(1).unwrap_or_default());
        serde_json::json!({"track":track,"silent":self.peak == 0.0,"sample_peak":self.peak,
            "true_peak_dbtp":(peak > 0.).then(||20.*peak.log10()), "full_scale_samples":self.clip_count,
            "integrated_lufs":integrated})
    }

    fn finish(mut self) -> Option<Level> {
        self.observer.flush();
        let _ = self.meter.add_frames_f32(&[0.; 128]);
        let true_peak = db(self
            .meter
            .true_peak(0)
            .unwrap_or(0.)
            .max(self.meter.true_peak(1).unwrap_or(0.)));
        if self.count > 0 {
            self.finish_window();
        }
        let strongest = self
            .values
            .iter()
            .copied()
            .fold(f32::NEG_INFINITY, f32::max);
        if strongest < -64.0 || self.peak < 0.0006 {
            return None;
        }
        let gate = (strongest - 20.0).max(-66.0);
        let mut active: Vec<_> = self
            .values
            .iter()
            .copied()
            .filter(|value| *value >= gate)
            .collect();
        active.sort_by(f32::total_cmp);
        let typical = f64::from(active[(active.len() - 1) * 2 / 3]);
        Some(Level {
            frames: self.observer.frames,
            true_peak,
            typical,
            windows: self.values,
            gate,
            crest: db(f64::from(self.peak)) - typical,
            low_fraction: self.low_energy / self.energy.max(f64::MIN_POSITIVE),
            sub_fraction: self.sub_energy / self.energy.max(f64::MIN_POSITIVE),
            high_fraction: self.high_energy / self.energy.max(f64::MIN_POSITIVE),
            side_fraction: self.side_energy / self.energy.max(f64::MIN_POSITIVE),
        })
    }
}

#[derive(Clone, Default)]
struct Level {
    frames: Vec<quality::Frame>,
    true_peak: f64,
    typical: f64,
    windows: Vec<f32>,
    gate: f32,
    crest: f64,
    low_fraction: f64,
    sub_fraction: f64,
    high_fraction: f64,
    side_fraction: f64,
}

impl Level {
    fn difference(&self, other: &Self) -> f64 {
        self.shared_difference(other)
            .unwrap_or(self.typical - other.typical)
    }

    fn shared_difference(&self, other: &Self) -> Option<f64> {
        // Give active four-second phrases equal weight so a long chorus cannot
        // dominate a short verse solely because it contains more samples.
        let sections: Vec<_> = self
            .windows
            .chunks(10)
            .zip(other.windows.chunks(10))
            .filter_map(|(a, b)| {
                let values: Vec<_> = a
                    .iter()
                    .zip(b)
                    .filter(|(a, b)| **a >= self.gate && **b >= other.gate)
                    .map(|(a, b)| f64::from(a - b))
                    .collect();
                (values.len() >= 3).then(|| quality::quantile(values.into_iter(), 0.5))
            })
            .collect();
        if sections.len() >= 2 {
            return Some(
                0.8 * quality::quantile(sections.into_iter(), 0.5)
                    + 0.2 * (self.typical - other.typical),
            );
        }
        let mut overlap: Vec<_> = self
            .windows
            .iter()
            .zip(&other.windows)
            .filter(|(a, b)| **a >= self.gate && **b >= other.gate)
            .map(|(a, b)| f64::from(a - b))
            .collect();
        if overlap.len() < 2 {
            return None;
        }
        overlap.sort_by(f64::total_cmp);
        Some(0.7 * overlap[overlap.len() / 2] + 0.3 * (self.typical - other.typical))
    }
}

pub(crate) struct RenderRequest {
    pub report_levels: bool,
    pub span: Option<(u64, u64)>,
    pub tracks: Vec<usize>,
    pub excerpt_at: Option<usize>,
    pub effects: Vec<(usize, usize, os_engine::SharedEffect)>,
    pub wave: Option<view::LiveWave>,
}

pub(crate) struct Render {
    meter_report: serde_json::Value,
    ticks: Vec<(usize, f64)>,
    output: Option<Level>,
    levels: BTreeMap<u16, Level>,
    peak: f64,
    excerpt_at: usize,
    excerpt: Vec<f32>,
    rate: u32,
}

struct Excerpt {
    wanted: Option<usize>,
    length: usize,
    start: usize,
    current: Vec<f32>,
    score: f64,
    best: Vec<f32>,
    best_at: usize,
}

impl Excerpt {
    fn new(rate: u32, wanted: Option<usize>, seconds: usize) -> Self {
        Self {
            wanted,
            length: rate as usize * 2 * seconds,
            start: 0,
            current: Vec::new(),
            score: -1.0,
            best: Vec::new(),
            best_at: 0,
        }
    }

    fn feed(&mut self, mut offset: usize, mut samples: &[f32]) {
        if let Some(wanted) = self.wanted {
            let start = wanted.saturating_sub(offset).min(samples.len());
            let end = wanted
                .saturating_add(self.length)
                .saturating_sub(offset)
                .min(samples.len());
            if start < end {
                self.best.extend_from_slice(&samples[start..end]);
                self.best_at = wanted;
            }
            return;
        }
        while !samples.is_empty() {
            if self.current.is_empty() {
                self.start = offset;
            }
            let count = (self.length - self.current.len()).min(samples.len());
            self.current.extend_from_slice(&samples[..count]);
            samples = &samples[count..];
            offset += count;
            if self.current.len() == self.length {
                self.complete();
            }
        }
    }

    fn complete(&mut self) {
        if self.current.is_empty() {
            return;
        }
        let energy = self
            .current
            .iter()
            .map(|value| f64::from(*value).powi(2))
            .sum::<f64>();
        let score = energy / self.current.len().max(self.length / 2) as f64;
        if score > self.score {
            self.score = score;
            self.best_at = self.start;
            std::mem::swap(&mut self.best, &mut self.current);
        }
        self.current.clear();
    }
}

fn db(amplitude: f64) -> f64 {
    20.0 * amplitude.log10()
}
fn gain(db: f64) -> f64 {
    10_f64.powf(db / 20.0)
}
pub(crate) fn window(audio: &[f32], first: usize, last: usize) -> &[f32] {
    &audio[first.min(audio.len())..last.min(audio.len())]
}

pub(crate) fn render(
    engine: Engine,
    rate: u32,
    request: RenderRequest,
    cancelled: impl Fn() -> bool,
    progress: impl Fn(u32),
) -> Result<Render, String> {
    render_observed(engine, rate, request, EXCERPT_SECONDS, cancelled, progress, |_, _, _| Ok(()))
}

pub(crate) fn render_observed(
    mut engine: Engine,
    rate: u32,
    request: RenderRequest,
    excerpt_seconds: usize,
    cancelled: impl Fn() -> bool,
    progress: impl Fn(u32),
    mut observe: impl FnMut(&[Vec<f32>], usize, usize) -> Result<(), String>,
) -> Result<Render, String> {
    for (track, slot, effect) in &request.effects {
        if let Ok(mut fx) = effect.lock() {
            fx.reset_fx();
        }
        engine.set_effect(*track, *slot, effect.clone());
    }
    let (before, end) = match request.span {
        Some((start, end)) => {
            // Warm instruments and effects from the start, then measure the selected range.
            let duration = engine.length();
            engine.set_span(0, start.max(1));
            let before = if start == 0 { 0 } else { engine.frames_left() };
            engine.set_span(0, end);
            (before, engine.frames_left().min(duration))
        }
        None => {
            engine.follow_markers();
            (0, engine.frames_left())
        }
    };
    let speed = engine.speed_ratio();
    let end = (end as f64 / speed).round() as usize;
    let before = (before as f64 / speed).round() as usize;
    if end <= before {
        return Err("There is no audio in this range.".into());
    }
    let mut tracks = Vec::with_capacity(request.tracks.len() + 1);
    tracks.push(0);
    tracks.extend(request.tracks.iter().copied());
    engine.set_capture_tracks(Some(tracks));
    engine.set_track_capture(true);
    engine.capture_master_input();
    let mode = if request.report_levels {
        Mode::I | Mode::M
    } else {
        Mode::M
    };
    let mut meters: Vec<_> = request
        .tracks
        .into_iter()
        .map(|track| Ok((track, Meter::new(rate, mode)?)))
        .collect::<Result<_, String>>()?;
    let mut master = EbuR128::new(2, rate, Mode::TRUE_PEAK).map_err(|e| e.to_string())?;
    let mut output = Meter::new(rate, mode)?;
    let mut excerpt = Excerpt::new(rate, request.excerpt_at, excerpt_seconds);
    let mut block = Vec::new();
    let mut cursor = 0usize;
    let mut ticks = Vec::new();
    let mut continuous = true;
    loop {
        if cancelled() {
            return Err("Mix analysis cancelled.".into());
        }
        block.clear();
        let from_tick = engine.tick_position();
        let done = engine.render_ticks(12, &mut block);
        let to_tick = engine.tick_position();
        let stems = engine.take_track_audio();
        let frames = block.len() / 2;
        let first = before.saturating_sub(cursor).min(frames) * 2;
        let last = end.saturating_sub(cursor).min(frames) * 2;
        if first < last {
            if continuous {
                // Map the rendered frames back to song time, including tempo and
                // varispeed. A jump or a held marker has no unique forward curve.
                let span = to_tick - from_tick;
                if span <= 0. || span > 12.01 {
                    continuous = false;
                    ticks.clear();
                } else {
                    if ticks.is_empty() {
                        ticks.push((0, from_tick + span * first as f64 / block.len() as f64));
                    }
                    ticks.push((
                        cursor + last / 2 - before,
                        from_tick + span * last as f64 / block.len() as f64,
                    ));
                }
            }
            if let Some(mut wave) = request.wave.as_ref().and_then(|w| w.try_lock().ok()) {
                wave.capture(
                    &stems,
                    first,
                    last,
                    cursor + first / 2 - before,
                    end - before,
                );
            }
            let audio = &block[first..last];
            observe(&stems, first, last)?;
            if audio.iter().any(|sample| !sample.is_finite()) {
                return Err(
                    "The Master returned invalid audio. Check its effects and try again.".into(),
                );
            }
            excerpt.feed((cursor + first / 2 - before) * 2, audio);
            output.feed(audio)?;
            if let Some(audio) = stems.first() {
                let audio = window(audio, first, last);
                if audio.iter().any(|sample| !sample.is_finite()) {
                    return Err("An insert is sending invalid audio to the Master.".into());
                }
                master.add_frames_f32(audio).map_err(|e| e.to_string())?;
            }
            for (track, meter) in &mut meters {
                if let Some(audio) = stems.get(*track) {
                    meter.feed(window(audio, first, last))?;
                }
            }
        }
        cursor = cursor.saturating_add(frames);
        progress((cursor as u64 * 1000 / end as u64).min(999) as u32);
        if done || cursor >= end {
            break;
        }
    }
    // Flush the true-peak interpolator so a transient at the cut is included.
    master
        .add_frames_f32(&[0.0; 128])
        .map_err(|e| e.to_string())?;
    excerpt.complete();
    let peak = master
        .true_peak(0)
        .unwrap_or(0.0)
        .max(master.true_peak(1).unwrap_or(0.0));
    let mut reports = Vec::new();
    if request.report_levels {
        reports.push(output.report(0));
        reports.extend(meters.iter_mut().map(|(id, m)| m.report(*id)));
    }
    Ok(Render {
        meter_report: reports.into(),
        ticks,
        output: output.finish(),
        levels: meters
            .into_iter()
            .filter_map(|(track, m)| Some((track as u16, m.finish()?)))
            .collect(),
        peak: db(peak),
        excerpt_at: excerpt.best_at,
        excerpt: excerpt.best,
        rate,
    })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Hit {
    GenreMenu,
    SetGenre(Genre),
    Character,
    Rides,
    Space,
    Processing,
    LevelPass(LevelPass),
    Strength(u8),
    Details(u16),
    ToggleFx(u16, Fx),
    Scope(bool),
    ConfirmRoles,
    Rescan,
    Range(bool),
    Analyze,
    Preview,
    Listen(bool),
    ReviewMoment,
    Stop,
    Include(u16),
    Focus(u16),
    RoleMenu(u16),
    SetRole(u16, Role),
    Page(bool),
    MixPrep,
    Apply,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LevelPass {
    Keep,
    Stage,
    Balance,
}

pub(crate) fn clipper_sources(s:&crate::app::State, p:&os_model::Project, buses:bool, returns:bool) -> Vec<u16> {
    setup::inventory(s,p).into_iter().filter(|t| t.protected.is_none() &&
        (t.include || if t.role==Role::Return { returns } else { t.role.is_bus() && buses })).map(|t|t.id).collect()
}

#[derive(Clone)]
struct Track {
    id: u16,
    name: String,
    role: Role,
    level: Level,
    protected: Option<&'static str>,
    include: bool,
    downstream: Vec<u16>,
    route: String,
    confirmed: bool,
    fx_choices: BTreeMap<Fx, bool>,
}

#[derive(Clone, Copy)]
struct Move {
    track: u16,
    value: f64,
    delta: f64,
}

struct Analysis {
    tracks: Vec<Track>,
    baseline: Render,
    proposed: Vec<Move>,
    additions: Vec<Addition>,
    plans: Vec<(u16, Vec<processing::Recipe>)>,
    preview: Option<Compare>,
    notes: Vec<String>,
    rejected: BTreeMap<(u16, Fx), String>,
    review_at: usize,
    fader_clear: BTreeSet<u16>,
    rides: Vec<context::Ride>,
}

struct TrackComparison {
    before_peak: f64,
    after_peak: f64,
    active_change: f64,
}

pub(crate) struct Compare {
    tracks: BTreeMap<u16, TrackComparison>,
    pub(crate) samples: [Arc<Sample>; 2],
    peak: f64,
}

pub(crate) struct Form {
    vocal_insert: Option<u16>,
    genre: Genre,
    genre_menu: bool,
    references: reference::Library,
    level_pass: LevelPass,
    staging_levels: Option<BTreeMap<u16, Level>>,
    processing: bool,
    character: bool,
    rides_enabled: bool,
    space: bool,
    details: Option<u16>,
    selected: Vec<u16>,
    selection: Option<(u64, u64)>,
    selection_only: bool,
    use_range: bool,
    strength: u8,
    focus: Option<u16>,
    rows: Vec<Track>,
    role_menu: Option<u16>,
    first: usize,
    visible: std::cell::Cell<usize>,
    working: Option<(&'static str, f32)>,
    wave: Option<view::LiveWave>,
    wave_progress: f32,
    sweep: f32,
    activity: BTreeMap<u16, [f32; view::COLUMNS]>,
    message: Option<String>,
    audition: Option<bool>,
    analysis: Option<Analysis>,
}

impl Form {
    fn has_effects(&self) -> bool {
        self.processing || self.character || self.space
    }

    fn needs_roles(&self) -> bool {
        self.level_pass == LevelPass::Balance || self.has_effects()
    }

    fn span(&self) -> Option<(u64, u64)> {
        self.selection.filter(|_| self.use_range)
    }

    pub(crate) fn scroll(&mut self, amount: isize) {
        let count = self.rows.len();
        self.first = self
            .first
            .saturating_add_signed(amount)
            .min(count.saturating_sub(self.visible.get().max(1)));
        self.role_menu = None;
        self.genre_menu = false;
    }
}

enum Stage {
    Mcp(String),
    Analyze,
    MeasureStaging,
    FaderReference(Vec<Addition>),
    VocalDetector(Vec<Addition>, u8),
    CheckRides(Vec<Move>, Vec<Addition>, Render, Vec<context::Ride>),
    Staged(Vec<Addition>),
    ProcessSources(Vec<Addition>, bool),
    MeasureBuses(BusPass, Vec<u16>),
    ProcessBuses(BusPass, BTreeMap<u16, Level>, bool),
    Preview(Vec<Move>, Vec<Addition>, u8, bool),
    BalanceControl(Vec<Move>, Vec<Addition>, u8, Render),
    ReviewBefore(Vec<Move>, Vec<Addition>, usize),
    ReviewAfter(Render),
    GainCheck(Vec<Move>, Vec<Addition>, Render),
    StaticBalance(Vec<Move>, u8),
}

struct BusPass {
    moves: Vec<Move>,
    additions: Vec<Addition>,
    remaining: VecDeque<Vec<u16>>,
}

struct Pending {
    cancel: Arc<AtomicBool>,
    receive: mpsc::Receiver<Result<Render, String>>,
    stage: Stage,
    captures_wave: bool,
}

struct Source {
    project: Project,
    render: Project,
    plugin_revision: u64,
    fx_bypassed: bool,
    tempo: f64,
    rate: u32,
}

#[derive(Default)]
pub(crate) struct Session {
    pending: Option<Pending>,
    scanning: Option<std::time::Instant>,
    setup_project: Option<Project>,
    source: Option<Source>,
    audition_started: Option<std::time::Instant>,
}

impl Session {
    pub(crate) fn busy(&self) -> bool {
        self.pending.is_some() || self.scanning.is_some()
    }
    pub(crate) fn auditioning(&self) -> bool {
        self.audition_started.is_some()
    }
}

fn form(app: &mut App) -> Option<&mut Form> {
    match &mut app.state.dialogs.last_mut()?.body {
        Body::MixAssistant(form) => Some(form),
        _ => None,
    }
}

pub(crate) fn open(app: &mut App) {
    open_with_scope(app, None);
}

fn vocal_scope(s: &crate::app::State, index: usize) -> Option<(u16, (u64, u64))> {
    let clip = crate::playlist::clips(s).get(index)?;
    let os_model::ClipSource::Channel(channel) = clip.source else { return None };
    let source = s.project.channel(channel)?;
    let id = source.mixer_track;
    if clip.muted || !source.enabled || clip.length == 0 || id == 0
        || source.kind != os_model::ChannelKind::AudioClip
        || mixer::track(s, id).is_none_or(|track| track.clip_fx)
    {
        return None;
    }
    // A chain on the insert must not alter unrelated sources passing through it.
    let graph = edges(&s.project);
    if s.project.channels.iter().any(|ch| ch.index != channel && ch.mixer_track == id && ch.enabled
        && !matches!(ch.kind, os_model::ChannelKind::Automation | os_model::ChannelKind::Layer))
        || s.project.mixer.iter().any(|track| track.index != id && track.enabled
            && graph.get(&track.index).is_some_and(|routes| routes.contains(&id)))
    {
        return None;
    }
    Some((id, (u64::from(clip.position), u64::from(clip.end()))))
}

pub(crate) fn auto_vocal_available(s: &crate::app::State, index: usize) -> bool {
    crate::workspace_visibility::shown(VISIBILITY)
        && crate::workspace_visibility::shown(AUTO_VOCAL_VISIBILITY)
        && vocal_scope(s, index).is_some()
}

pub(crate) fn open_auto_vocal(app: &mut App, index: usize) -> Result<(), String> {
    if !auto_vocal_available(&app.state, index) {
        return Err("Auto Vocal needs an audible clip routed to its own Mixer insert.".into());
    }
    let scope = vocal_scope(&app.state, index).unwrap();
    open_with_scope(app, Some(scope));
    Ok(())
}

fn open_with_scope(app: &mut App, vocal: Option<(u16, (u64, u64))>) {
    if !crate::workspace_visibility::shown(VISIBILITY) {
        return;
    }
    if app.loading()
        || app.audio_rec.is_some()
        || app.state.rec.recording()
        || app.state.rec.count.is_some()
        || app.state.rec.waiting
    {
        app.state.message =
            Some(tr("Finish the current take or render before opening Mix Assistant.").into());
        return;
    }
    let mut selected = mixer::selected(&app.state);
    selected.retain(|&track| {
        track != 0 && mixer::track(&app.state, track).is_some_and(|track| !track.clip_fx)
    });
    let mut selection = app
        .state
        .project
        .playlist_loop
        .filter(|(a, b)| a != b)
        .map(|(a, b)| (u64::from(a.min(b)), u64::from(a.max(b))));
    if let Some((id, span)) = vocal {
        selected = vec![id];
        selection = Some(span);
    }
    app.state.playlist.popup = None;
    app.show_form(Body::MixAssistant(Box::new(Form {
        vocal_insert: vocal.map(|(id, _)| id),
        genre: Genre::load(),
        genre_menu: false,
        references: reference::Library::default(),
        level_pass: LevelPass::Balance,
        staging_levels: None,
        processing: true,
        character: false,
        rides_enabled: vocal.is_some() || crate::settings_file::flag("mix_assistant_automation_rides", true),
        space: false,
        details: None,
        selected,
        selection,
        selection_only: vocal.is_some(),
        use_range: selection.is_some(),
        strength: 70,
        focus: None,
        rows: Vec::new(),
        role_menu: None,
        first: 0,
        visible: 8.into(),
        working: None,
        wave: None,
        wave_progress: 0.,
        sweep: 0.,
        activity: BTreeMap::new(),
        message: None,
        audition: None,
        analysis: None,
    })));
    start_scan(app);
}

pub(crate) fn is_open(app: &App) -> bool {
    matches!(
        app.state.dialogs.last().map(|modal| &modal.body),
        Some(Body::MixAssistant(_))
    )
}

pub(crate) fn closed(app: &mut App) {
    if let Some(job) = &app.mix_assistant.pending {
        job.cancel.store(true, Ordering::Release);
    }
    stop_audition(app);
    app.mix_assistant.source = None;
    app.mix_assistant.setup_project = None;
    app.mix_assistant.scanning = None;
}

fn fader_controlled(project: &Project, id: u16) -> bool {
    let target = Target::MixerVolume(id);
    project
        .automations
        .iter()
        .flat_map(|automation| &automation.targets)
        .chain(project.init_controls.iter().map(|control| &control.target))
        .chain(project.peak_links.iter().map(|link| &link.target))
        .any(|value| decode(*value) == target)
}

pub(crate) fn edges(project: &Project) -> BTreeMap<u16, Vec<u16>> {
    let enabled: BTreeSet<_> = project
        .mixer
        .iter()
        .filter(|m| m.enabled)
        .map(|m| m.index)
        .collect();
    let animated: BTreeSet<_> = project
        .automations
        .iter()
        .flat_map(|a| &a.targets)
        .chain(project.init_controls.iter().map(|control| &control.target))
        .chain(project.peak_links.iter().map(|link| &link.target))
        .filter_map(|&value| match decode(value) {
            Target::MixerSend(from, to) => Some((from, to)),
            _ => None,
        })
        .collect();
    project
        .mixer
        .iter()
        .filter(|m| m.enabled)
        .map(|m| {
            let routes = m
                .routes
                .iter()
                .copied()
                .filter(|to| {
                    enabled.contains(to)
                        && (animated.contains(&(m.index, *to))
                            || m.send_levels
                                .iter()
                                .find(|(dest, _)| dest == to)
                                .is_none_or(|&(_, gain)| gain > 0.0))
                })
                .collect();
            (m.index, routes)
        })
        .collect()
}

pub(crate) fn reach_master(edges: &BTreeMap<u16, Vec<u16>>) -> BTreeSet<u16> {
    let mut reached = BTreeSet::from([0]);
    loop {
        let next: Vec<_> = edges
            .iter()
            .filter(|(id, routes)| {
                !reached.contains(id) && routes.iter().any(|to| reached.contains(to))
            })
            .map(|(&id, _)| id)
            .collect();
        if next.is_empty() {
            return reached;
        }
        reached.extend(next);
    }
}

fn start_scan(app: &mut App) {
    stop_audition(app);
    app.mix_assistant.source = None;
    app.mix_assistant.setup_project = None;
    app.mix_assistant.scanning = Some(std::time::Instant::now());
    if let Some(form) = form(app) {
        form.working = Some(("Checking tracks and routing…", -1.0));
        form.analysis = None;
        form.details = None;
        form.role_menu = None;
        form.message = None;
    }
    app.invalidate();
}

fn finish_scan(app: &mut App) {
    let mut rows = setup::inventory(&app.state, &app.state.project);
    let span = form(app).and_then(|f| f.span());
    let vocal_insert = form(app).and_then(|f| f.vocal_insert);
    if let Some(row) = rows.iter_mut().find(|row| Some(row.id) == vocal_insert) {
        row.role = Role::LeadVocal;
    }
    let activity = view::activity(&app.state.project, &app.state.playlist, &rows, span);
    app.mix_assistant.setup_project = Some(app.state.project.clone());
    if let Some(form) = form(app) {
        form.activity = activity;
        form.wave = None;
        form.rows = rows;
        form.focus = vocal_insert;
        form.first = 0;
        form.working = None;
    }
    app.invalidate();
}

fn in_scope(track: &Track, selected: &[u16], selection: bool) -> bool {
    !selection || selected.contains(&track.id)
}

fn included(track: &Track, selected: &[u16], selection: bool) -> bool {
    track.include && track.protected.is_none() && in_scope(track, selected, selection)
}

fn processing_eligible(track: &Track, selected: &[u16], selection: bool) -> bool {
    included(track, selected, selection) && track.confirmed && track.role != Role::Unknown
}

fn ready(form: &Form) -> bool {
    (form.level_pass != LevelPass::Keep || form.has_effects())
        && form.rows.iter().any(|t| included(t, &form.selected, form.selection_only))
}

fn confirm_included(form: &mut Form) {
    for track in &mut form.rows {
        if included(track, &form.selected, form.selection_only) {
            if track.role == Role::Unknown {
                track.role = Role::General;
            }
            track.confirmed = true;
        }
    }
}

fn mix_inputs(form: &mut Form) -> Result<(), &'static str> {
    if !ready(form) {
        return Err(if form.level_pass == LevelPass::Keep && !form.has_effects() {
            "Choose a level pass or turn on an effect category."
        } else if form.selection_only {
            "Include a selected insert or switch to All inserts."
        } else {
            "Include an unlocked source that reaches Master. Buses are optional."
        });
    }
    if form.needs_roles() { confirm_included(form); }
    Ok(())
}

fn fader_change(project: &Project, id: u16, desired: f64) -> Option<Move> {
    let track = project.mixer.iter().find(|track| track.index == id)?;
    let old = fader_gain(track.volume.unwrap_or(0.8));
    if old <= 0.0 {
        return None;
    }
    let amount = old * gain(desired.clamp(-MAX_MOVE, MAX_MOVE));
    let value = (0.8 * (10.0 * amount).ln_1p() / 11_f64.ln()).clamp(0.0, 1.0);
    let delta = db(fader_gain(value) / old);
    (delta.abs() >= 0.09).then_some(Move {
        track: id,
        value,
        delta,
    })
}

// Bus meters are post-fader. Reserve mastering headroom after calibrating
// the bus effects so fader attenuation is never counted as compression.
fn reserve_main_bus_headroom(
    pass: &mut BusPass,
    layer: impl IntoIterator<Item = u16>,
    tracks: &[Track],
    levels: &BTreeMap<u16, Level>,
    original: &Project,
) {
    for id in layer {
        if !tracks
            .iter()
            .any(|track| track.id == id && track.role == Role::MixBus)
        {
            continue;
        }
        let Some(level) = levels.get(&id) else {
            continue;
        };
        if level.true_peak > HEADROOM + 0.1 {
            let previous = pass
                .moves
                .iter()
                .find(|m| m.track == id)
                .map_or(0., |m| m.delta);
            if let Some(change) = fader_change(original, id, previous + HEADROOM - level.true_peak)
            {
                pass.moves.retain(|m| m.track != id);
                pass.moves.push(change);
            }
        }
    }
}

fn effective_target(track: &Track, form: &Form) -> f64 {
    // Peak-heavy material receives a small headroom allowance.
    let kick_weight = if form.processing
        && form.strength == 100
        && form.genre.balance_scale() >= 1.
        && track.role == Role::Kick
        && !track.level.frames.is_empty()
    {
        3.5
    } else {
        0.
    };
    track.role.target() + form.genre.balance_offset(track.role) + kick_weight
        - (track.level.crest - 13.0).clamp(0.0, 12.0) * 0.12
}

fn balance_overlap(track: &Track, tracks: &[Track]) -> f64 {
    let companion = match track.role {
        Role::Bass => Role::Kick,
        Role::SnareBottom => Role::SnareTop,
        Role::Music | Role::Pad | Role::BackingVocal => Role::LeadVocal,
        _ => return 0.,
    };
    let mut peers = tracks.iter().filter(|peer| {
        peer.role == companion
            && peer.protected != Some("Outside Master mix")
            && (companion != Role::SnareTop || peer.downstream == track.downstream)
    });
    let Some(peer) = peers.next() else { return 0. };
    if peers.next().is_some() {
        return 0.;
    }
    track
        .level
        .shared_difference(&peer.level)
        .map_or(0., |shared| {
            (track.level.typical - peer.level.typical - shared).clamp(-2.5, 2.5)
        })
}

fn proposals(form: &Form, project: &Project) -> Vec<Move> {
    if form.level_pass != LevelPass::Balance {
        return Vec::new();
    }
    let Some(analysis) = &form.analysis else {
        return Vec::new();
    };
    let tracks = &analysis.tracks;
    let candidates = tracks.iter().filter(|track| {
        processing_eligible(track, &form.selected, form.selection_only)
            && !track.role.is_bus()
            && track.role != Role::Return
    });
    let anchor = form
        .focus
        .and_then(|id| tracks.iter().find(|track| track.id == id));
    let mut centres: Vec<_> = tracks
        .iter()
        .filter(|track| {
            track.protected != Some("Outside Master mix")
                && !track.role.is_bus()
                && track.role != Role::Return
        })
        .map(|track| track.level.typical - effective_target(track, form))
        .collect();
    centres.sort_by(f64::total_cmp);
    let mut middle = centres.get(centres.len() / 2).copied();
    if form.strength == 100 && anchor.is_none() && !centres.is_empty() {
        // Meet an underpowered lead halfway by lowering its accompaniment when
        // the physical fader or a loud syllable leaves little usable boost.
        let lower = centres[(centres.len() - 1) / 2];
        let centre = (lower + middle.unwrap()) * 0.5;
        let feasible = candidates
            .clone()
            .filter(|t| matches!(t.role, Role::LeadVocal | Role::Lead))
            .filter_map(|t| {
                let gain_now = fader_gain(
                    project
                        .mixer
                        .iter()
                        .find(|m| m.index == t.id)?
                        .volume
                        .unwrap_or(0.8),
                );
                if gain_now <= 0. {
                    return None;
                }
                let available =
                    db(fader_gain(1.) / gain_now).min((-1. - t.level.true_peak).max(0.));
                Some(t.level.typical - effective_target(t, form) + available)
            })
            .fold(centre, f64::min);
        let cut_floor = candidates
            .clone()
            .map(|t| t.level.typical - effective_target(t, form) - MAX_MOVE)
            .fold(f64::NEG_INFINITY, f64::max);
        middle = Some(feasible.max(cut_floor.min(centre)));
    }

    candidates
        .filter_map(|track| {
            let target = effective_target(track, form);
            let mut correction = match (anchor, middle) {
                (Some(focus), _) if focus.id != track.id => {
                    target - effective_target(focus, form) - track.level.difference(&focus.level)
                }
                (Some(_), _) => 0.0,
                (_, Some(middle)) => middle + target - track.level.typical,
                _ => 0.0,
            };
            if anchor.is_none() {
                correction += balance_overlap(track, tracks);
            }
            if form.processing
                && form.strength == 100
                && anchor.is_none()
                && track.role == Role::LeadVocal
                && !track.level.frames.is_empty()
                && tracks.iter().any(|other| {
                    other.id != track.id
                        && !other.role.is_bus()
                        && other.protected != Some("Outside Master mix")
                })
            {
                correction += form.genre.lead_levels().0.min(correction.max(0.) * 0.25);
            }
            let max_balance = if matches!(track.role, Role::Unknown | Role::General) {
                3.0
            } else if form.strength < 100 {
                6.0
            } else {
                if track.level.frames.is_empty() {
                    MAX_MOVE
                } else {
                    7.0
                }
            };
            let mut wanted = correction.clamp(-max_balance, max_balance) * f64::from(form.strength)
                / 100.0
                * form.genre.balance_scale();
            // A mostly quiet track can already have loud syllables. Never infer
            // peak headroom from its typical loudness or compensate compression blindly.
            if wanted > 0. && !track.level.frames.is_empty() {
                wanted = wanted.min((-1. - track.level.true_peak).max(0.));
                if track.level.dynamics() > 8.
                    && (form.strength < 100 || track.level.true_peak > -7.)
                {
                    wanted = wanted.min(1.5);
                }
            }
            if correction.abs() < 1. {
                return None;
            }
            fader_change(project, track.id, wanted)
        })
        .collect()
}

fn with_moves(project: &Project, moves: &[Move]) -> Project {
    let mut result = project.clone();
    for change in moves {
        if let Some(track) = result
            .mixer
            .iter_mut()
            .find(|track| track.index == change.track)
        {
            track.volume = Some(change.value);
        }
    }
    result
}

fn stale(app: &App) -> bool {
    app.mix_assistant.source.as_ref().is_none_or(|source| {
        source.tempo != app.state.tempo
            || source.fx_bypassed != app.state.mixer.all_fx_bypassed
            || source.plugin_revision != app.plugins.edit_revision
            || source.project != app.state.project
    })
}

fn report(app: &mut App, message: &str) {
    if let Some(form) = form(app) {
        form.message = Some(message.into());
    }
    app.invalidate();
}

fn start_analysis(app: &mut App) {
    if app.mix_assistant.busy() { return; }
    if app.audio_rec.is_some() || app.state.rec.recording() {
        return report(app, "Stop recording before starting Mix It.");
    }
    if app.mix_assistant.setup_project.as_ref() != Some(&app.state.project) {
        return report(app, "The Mixer changed. Rescan tracks before mixing.");
    }
    let Some(setup) = form(app) else { return };
    if let Err(message) = mix_inputs(setup) { return report(app, message); }
    if let Err(message) = crate::clip_effects::normalize(app) {
        return report(app, &message);
    }
    let project = crate::rack::play_project(&app.state);
    if crate::audio_edits::pending(&project) {
        return report(
            app,
            "Wait for the current audio edits to finish, then analyze again.",
        );
    }
    if let Err(message) = crate::clip_effects::validate(&project) {
        return report(app, &message);
    }
    let Some(form) = form(app) else {
        return;
    };
    let request = RenderRequest {
        report_levels: false,
        span: form.span(),
        tracks: form
            .rows
            .iter()
            .map(|track| usize::from(track.id))
            .collect(),
        excerpt_at: None,
        effects: Vec::new(),
        wave: None,
    };
    form.analysis = None;
    form.staging_levels = None;
    form.first = 0;
    form.role_menu = None;
    let rate = crate::transport::Transport::device_rate().unwrap_or(44_100);
    app.mix_assistant.source = Some(Source {
        project: app.state.project.clone(),
        render: project.clone(),
        plugin_revision: app.plugins.edit_revision,
        fx_bypassed: app.state.mixer.all_fx_bypassed,
        tempo: app.state.tempo,
        rate,
    });
    queue(app, &project, rate, request, Stage::Analyze);
}

pub(crate) fn mcp_measure(
    app: &mut App,
    span: (u64, u64),
    tracks: Vec<usize>,
) -> Result<serde_json::Value, String> {
    if app.mix_assistant.busy()
        || app.loading()
        || app.modal_open()
        || app.transport.playing()
        || app.audio_rec.is_some()
        || app.state.rec.recording()
        || app.state.rec.waiting
        || app.state.rec.count.is_some()
    {
        return Err(
            "Stop playback or recording and finish the current operation before measuring.".into(),
        );
    }
    let project = crate::rack::play_project(&app.state);
    if crate::audio_edits::pending(&project) {
        return Err("Audio edits are still processing".into());
    }
    crate::clip_effects::validate(&project)?;
    let id = crate::ai_control::random()?;
    let value =
        serde_json::json!({"job":id,"status":"running","start_tick":span.0,"end_tick":span.1});
    app.ai_runtime
        .as_mut()
        .ok_or("Enable AI control")?
        .measurement = Some((id.clone(), value.clone()));
    let rate = crate::transport::Transport::device_rate().unwrap_or(44_100);
    queue(
        app,
        &project,
        rate,
        RenderRequest {
            report_levels: true,
            span: Some(span),
            tracks,
            excerpt_at: None,
            effects: Vec::new(),
            wave: None,
        },
        Stage::Mcp(id),
    );
    Ok(value)
}

fn queue(app: &mut App, project: &Project, rate: u32, mut request: RenderRequest, stage: Stage) {
    stop_audition(app);
    crate::browser_preview::dismiss(app);
    app.state.playlist.picker_ui.stop_previews();
    app.plugins.set_offline(true);
    lemon_sampler::stream::export_started();
    lemon_parametric_eq_2::set_exporting(true);
    let status = match stage {
        Stage::Mcp(_) => "Measuring selected Mixer range",
        Stage::Analyze => "Analyzing Mixer audio",
        Stage::FaderReference(..) => "Listening to the fader balance before adding EQ",
        Stage::VocalDetector(..) => "Measuring compression on louder vocal phrases",
        Stage::CheckRides(..) => "Checking section level rides and kick/bass separation",
        Stage::MeasureStaging => "Measuring insert levels before the faders",
        Stage::Staged(_) => "Checking the gain-staged tracks",
        Stage::ProcessSources(..) => "Measuring source track processing",
        Stage::MeasureBuses(..) => "Measuring included buses after source changes",
        Stage::ProcessBuses(..) => "Checking bus compression and recovery",
        Stage::Preview(..) => "Checking peaks across the full analysis range",
        Stage::GainCheck(..) => "Checking ML Gain against the proposed balance",
        Stage::StaticBalance(..) => "Checking a fader balance with the original effects",
        Stage::BalanceControl(..) => "Checking processing against the new fader balance",
        Stage::ReviewBefore(..) | Stage::ReviewAfter(..) => "Preparing the review moment",
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let captures_wave =
        matches!(stage, Stage::Analyze) && crate::workspace_visibility::shown(SCAN_VISIBILITY);
    if captures_wave {
        if let Some(f) = form(app) {
            let wave = view::Wave::new(
                f.rows
                    .iter()
                    .filter(|t| included(t, &f.selected, f.selection_only))
                    .map(|t| t.id),
            );
            f.wave = Some(wave.clone());
            f.wave_progress = 0.;
            request.wave = Some(wave);
        }
    }
    let receive = app.transport.render_mix(
        project,
        rate,
        request,
        matches!(stage, Stage::MeasureStaging),
        cancel.clone(),
    );
    app.mix_assistant.pending = Some(Pending {
        cancel,
        receive,
        stage,
        captures_wave,
    });
    if let Some(form) = form(app) {
        form.working = Some((status, 0.0));
        form.sweep = 0.;
        form.message = None;
    }
    app.invalidate();
}

fn preview(app: &mut App) {
    let bypassed = app.state.mixer.all_fx_bypassed;
    if stale(app) {
        return report(app, "The project changed. Rescan tracks before mixing.");
    }
    let source = app.mix_assistant.source.as_ref().unwrap();
    let project = source.render.clone();
    let rate = source.rate;
    let Some(form) = form(app) else { return };
    if let Err(message) = mix_inputs(form) { return report(app, message); }
    let Some(analysis) = &mut form.analysis else {
        return;
    };
    for track in &mut analysis.tracks {
        if let Some(row) = form.rows.iter().find(|row| row.id == track.id) {
            let level = analysis.baseline.levels[&track.id].clone();
            *track = row.clone();
            track.level = level;
        }
    }
    analysis.preview = None;
    analysis.fader_clear.clear();
    analysis.rides.clear();
    analysis.proposed.clear();
    analysis.additions.clear();
    analysis.plans.clear();
    analysis.notes.clear();
    analysis.rejected.clear();
    if bypassed {
        return static_balance(app, "Mixer effects are globally bypassed.");
    }
    if form.level_pass == LevelPass::Keep {
        return process_choices(app, Vec::new());
    }
    if form.staging_levels.is_some() {
        return staging::prepare(app);
    }
    let request = RenderRequest {
        report_levels: false,
        span: form.span(),
        tracks: form.rows.iter().map(|t| usize::from(t.id)).collect(),
        excerpt_at: Some(form.analysis.as_ref().unwrap().baseline.excerpt_at),
        effects: Vec::new(),
        wave: None,
    };
    queue(app, &project, rate, request, Stage::MeasureStaging);
}

fn process_choices(app: &mut App, additions: Vec<Addition>) {
    let source = app.mix_assistant.source.as_ref().unwrap();
    let project = source.render.clone();
    let rate = source.rate;
    let f = form(app).unwrap();
    if f.processing && f.level_pass == LevelPass::Balance && processing::focus_for(f).is_some() {
        let moves = proposals(f, &project);
        if !moves.is_empty() {
            let stage = Stage::FaderReference(additions.clone());
            queue_check(app, &project, rate, &moves, &additions, stage, None);
            return;
        }
    }
    plan_processing(app, additions);
}

fn plan_processing(app: &mut App, mut additions: Vec<Addition>) {
    let source = app.mix_assistant.source.as_ref().unwrap();
    let project = processing::with_processing(&source.render, &additions);
    let rate = source.rate;
    let form = form(app).unwrap();
    let analysis = form.analysis.as_ref().unwrap();
    let plans: Vec<_> = analysis
        .tracks
        .iter()
        .filter(|t| !t.role.is_bus())
        .map(|t| (t.id, processing::choices(form, &project, t)))
        .collect();
    let request = RenderRequest {
        report_levels: false,
        span: form.span(),
        tracks: analysis
            .tracks
            .iter()
            .filter(|t| !t.role.is_bus())
            .map(|t| usize::from(t.id))
            .collect(),
        excerpt_at: Some(analysis.baseline.excerpt_at),
        effects: Vec::new(),
        wave: None,
    };
    form.analysis.as_mut().unwrap().plans = plans.clone();
    let moves = proposals(form, &project);
    let processed = match processing::prepare(app, plans, &project, rate) {
        Ok(a) => a,
        Err(e) => return static_balance(app, &e),
    };
    if processed.is_empty() {
        start_buses(app, moves, additions);
    } else {
        let f = self::form(app).unwrap();
        let detector = f.strength == 100
            && processed
                .iter()
                .any(|a| context::vocal_compressor(a, &f.analysis.as_ref().unwrap().tracks));
        let project = processing::with_processing(&project, &processed);
        additions.extend(processed);
        if detector {
            return context::check_vocal(app, additions, 0);
        }
        let mut request = request;
        request.effects = preview_effects(&additions);
        queue(
            app,
            &project,
            rate,
            request,
            Stage::ProcessSources(additions, false),
        );
    }
}

fn preview_effects(additions: &[Addition]) -> Vec<(usize, usize, os_engine::SharedEffect)> {
    additions
        .iter()
        .map(|a| {
            (
                usize::from(a.track),
                usize::from(a.slot),
                a.plugin.clone() as os_engine::SharedEffect,
            )
        })
        .collect()
}

fn start_buses(app: &mut App, moves: Vec<Move>, additions: Vec<Addition>) {
    let Some(form) = form(app) else { return };
    let Some(analysis) = form.analysis.as_ref() else {
        return;
    };
    let remaining = if form.has_effects() {
        match setup::bus_layers(&analysis.tracks, form) {
            Ok(layers) => layers,
            Err(error) => return report(app, error),
        }
    } else {
        VecDeque::new()
    };
    queue_bus_or_final(
        app,
        BusPass {
            moves,
            additions,
            remaining,
        },
    );
}

fn queue_bus_or_final(app: &mut App, mut pass: BusPass) {
    let source = app.mix_assistant.source.as_ref().unwrap();
    let project =
        processing::with_processing(&with_moves(&source.render, &pass.moves), &pass.additions);
    let rate = source.rate;
    let form = form(app).unwrap();
    let excerpt_at = form.analysis.as_ref().unwrap().baseline.excerpt_at;
    let span = form.span();
    let effects = preview_effects(&pass.additions);
    if let Some(layer) = pass.remaining.pop_front() {
        let tracks = layer.iter().copied().map(usize::from).collect();
        queue(
            app,
            &project,
            rate,
            RenderRequest {
                report_levels: false,
                span,
                tracks,
                excerpt_at: Some(excerpt_at),
                effects,
                wave: None,
            },
            Stage::MeasureBuses(pass, layer),
        );
    } else if pass.moves.is_empty()
        && pass.additions.is_empty()
        && !(form.rides_enabled
            && form.level_pass == LevelPass::Balance
            && form.strength >= 70
            && processing::focus_for(form).is_some_and(|t| t.role == Role::LeadVocal))
        && !(form.level_pass == LevelPass::Balance
            && form.focus.is_none()
            && !form.selection_only
            && form.analysis.as_ref().unwrap().baseline.peak > BALANCE_HEADROOM + 0.15)
    {
        let a = form.analysis.as_mut().unwrap();
        a.preview = compare(&a.baseline, &a.baseline);
        let notes = a.notes.first().cloned().unwrap_or_else(|| {
            "No changes needed with these choices. Before and After match.".into()
        });
        report(app, &notes);
    } else {
        let tracks = form
            .analysis
            .as_ref()
            .unwrap()
            .tracks
            .iter()
            .map(|t| usize::from(t.id))
            .collect();
        queue(
            app,
            &project,
            rate,
            RenderRequest {
                report_levels: false,
                span,
                tracks,
                excerpt_at: Some(excerpt_at),
                effects,
                wave: None,
            },
            Stage::Preview(pass.moves, pass.additions, 0, false),
        );
    }
}

pub(crate) fn compare(before: &Render, after: &Render) -> Option<Compare> {
    let len = before.excerpt.len().min(after.excerpt.len());
    if len == 0 {
        return None;
    }
    let measures = |samples: &[f32]| -> Option<(f64, f64)> {
        let mut meter = EbuR128::new(2, before.rate, Mode::I | Mode::TRUE_PEAK).ok()?;
        meter.add_frames_f32(samples).ok()?;
        let lufs = meter
            .loudness_global()
            .ok()
            .filter(|value| value.is_finite())
            .unwrap_or_else(|| {
                10.0 * (samples
                    .iter()
                    .map(|value| f64::from(*value).powi(2))
                    .sum::<f64>()
                    / samples.len() as f64)
                    .log10()
            });
        meter.add_frames_f32(&[0.0; 128]).ok()?;
        let peak = meter.true_peak(0).ok()?.max(meter.true_peak(1).ok()?);
        Some((lufs, db(peak)))
    };
    let (a, b) = (&before.excerpt[..len], &after.excerpt[..len]);
    let (al, ap) = measures(a)?;
    let (bl, bp) = measures(b)?;
    if !al.is_finite() || !bl.is_finite() {
        return None;
    }
    // Match down to the quieter version with enough headroom for the playback resampler.
    let target = al.min(bl).min(al - ap - 1.0).min(bl - bp - 1.0);
    let sample = |data: &[f32], loudness: f64| {
        let gain = gain(target - loudness) as f32;
        let frames = data.len() / 2;
        let (left, right) = data
            .chunks_exact(2)
            .enumerate()
            .map(|(i, frame)| {
                let fade = i.min(frames - 1 - i).min(128) as f32 / 128.0;
                (frame[0] * gain * fade, frame[1] * gain * fade)
            })
            .unzip();
        Arc::new(Sample {
            rate: before.rate,
            left,
            right,
        })
    };
    Some(Compare {
        tracks: before
            .levels
            .iter()
            .filter_map(|(id, a)| {
                after.levels.get(id).map(|b| {
                    (
                        *id,
                        TrackComparison {
                            before_peak: a.true_peak,
                            after_peak: b.true_peak,
                            active_change: b.typical - a.typical,
                        },
                    )
                })
            })
            .collect(),
        samples: [sample(a, al), sample(b, bl)],
        peak: after.peak,
    })
}

pub(crate) fn tick(app: &mut App) {
    if let Some(started) = app.mix_assistant.scanning {
        if started.elapsed() >= std::time::Duration::from_millis(40) {
            app.mix_assistant.scanning = None;
            if is_open(app) {
                finish_scan(app);
            }
        }
        return;
    }
    let Some(job) = app.mix_assistant.pending.as_ref() else {
        if let Some(started) = app.mix_assistant.audition_started {
            if !is_open(app)
                || started.elapsed().as_millis() > 400 && !app.transport.preview_status().0
            {
                stop_audition(app);
            }
        }
        return;
    };
    let result = match job.receive.try_recv() {
        Ok(result) => result,
        Err(mpsc::TryRecvError::Disconnected) => Err("The audio renderer stopped.".into()),
        Err(mpsc::TryRecvError::Empty) => {
            let progress = app.transport.offline_progress();
            let captures_wave = job.captures_wave;
            let animate = app.state.cables.borrow().animations();
            if let Some(form) = form(app) {
                if let Some((_, shown)) = &mut form.working {
                    let before = form.sweep;
                    let remaining = progress - before;
                    form.sweep = if animate && remaining > 0.002 {
                        before + remaining * 0.28
                    } else {
                        progress
                    };
                    if captures_wave {
                        form.wave_progress = progress;
                    }
                    if (progress - *shown).abs() >= 0.005 || (before - form.sweep).abs() > 0.001 {
                        *shown = progress;
                        app.invalidate();
                    }
                }
            }
            return;
        }
    };
    let job = app.mix_assistant.pending.take().unwrap();
    app.plugins.set_offline(false);
    lemon_sampler::stream::export_finished();
    lemon_parametric_eq_2::set_exporting(false);
    if let Stage::Mcp(id) = &job.stage {
        if let Some((active, value)) = app.ai_runtime.as_mut().and_then(|r| r.measurement.as_mut())
        {
            if active == id {
                match result {
                    Ok(render) => {
                        value["status"] = "done".into();
                        value["tracks"] = render.meter_report;
                    }
                    Err(error) => {
                        value["status"] = "failed".into();
                        value["error"] = error.into();
                    }
                }
            }
        }
        return;
    }
    if let Some(form) = form(app) {
        form.working = None;
        if job.captures_wave && result.is_ok() {
            form.wave_progress = 1.;
        }
    } else {
        return;
    }
    app.invalidate();
    if job.cancel.load(Ordering::Acquire) {
        return report(app, "Analysis or preview cancelled.");
    }
    if stale(app) {
        return report(app, "The project changed. Analyze again.");
    }
    let mut rendered = match result {
        Ok(rendered) => rendered,
        Err(message) => {
            // Analysis established a valid original render. A failed candidate
            // must not strand that mix or get committed without verification.
            match job.stage {
                Stage::CheckRides(moves, additions, plain, _) => {
                    return commit_preview(app, moves, additions, plain);
                }
                Stage::FaderReference(additions) => return plan_processing(app, additions),
                Stage::VocalDetector(..) => return static_balance(app, &message),
                Stage::Staged(_)
                | Stage::MeasureStaging
                | Stage::ProcessSources(..)
                | Stage::MeasureBuses(..)
                | Stage::ProcessBuses(..)
                | Stage::Preview(..)
                | Stage::BalanceControl(..)
                | Stage::GainCheck(..) => {
                    return static_balance(app, &message);
                }
                Stage::StaticBalance(..) => {
                    keep_original(app);
                    return report(
                        app,
                        &format!("Original mix retained. Fader preview: {message}"),
                    );
                }
                _ => return report(app, &message),
            }
        }
    };
    match job.stage {
        Stage::Mcp(_) => unreachable!(),
        Stage::Analyze => {
            let form = form(app).unwrap();
            let tracks: Vec<_> = form
                .rows
                .iter()
                .filter_map(|track| {
                    let mut track = track.clone();
                    track.level = rendered.levels.get(&track.id)?.clone();
                    Some(track)
                })
                .collect();
            if !tracks.iter().any(|track| {
                if form.needs_roles() {
                    processing_eligible(track, &form.selected, form.selection_only)
                } else {
                    included(track, &form.selected, form.selection_only)
                        && !track.role.is_bus()
                        && track.role != Role::Return
                }
            }) {
                return report(
                    app,
                    "No included tracks produced audio in this range. Try another range or change the selection.",
                );
            }
            form.analysis = Some(Analysis {
                tracks,
                baseline: rendered,
                proposed: Vec::new(),
                additions: Vec::new(),
                plans: Vec::new(),
                preview: None,
                notes: Vec::new(),
                rejected: BTreeMap::new(),
                review_at: 0,
                fader_clear: Default::default(),
                rides: Vec::new(),
            });
            preview(app);
        }
        Stage::FaderReference(additions) => {
            let f = form(app).unwrap();
            if let Some(focus) = processing::focus_for(f) {
                let mut focus = focus.clone();
                if let Some(level) = rendered.levels.remove(&focus.id) {
                    focus.level = level;
                    let a = f.analysis.as_mut().unwrap();
                    for t in &a.tracks {
                        if let Some(level) = rendered.levels.remove(&t.id) {
                            let mut candidate = t.clone();
                            candidate.level = level;
                            if quality::masking(&candidate, &focus).is_none() {
                                a.fader_clear.insert(t.id);
                            }
                        }
                    }
                }
            }
            plan_processing(app, additions);
        }
        Stage::VocalDetector(additions, attempt) => {
            context::finish_vocal(app, additions, attempt, rendered);
        }
        Stage::CheckRides(moves, additions, plain, rides) => {
            let a = form(app).unwrap().analysis.as_mut().unwrap();
            if context::verified(
                &a.tracks,
                &a.baseline,
                &plain,
                &rendered,
                &moves,
                &additions,
                &rides,
            ) {
                a.notes.push(format!(
                    "Verified {} editable automation {} in the selected range.",
                    rides.len(),
                    if rides.len() == 1 { "clip" } else { "clips" }
                ));
                a.rides = rides;
                commit_preview(app, moves, additions, rendered);
            } else {
                commit_preview(app, moves, additions, plain);
            }
        }
        Stage::MeasureStaging => {
            form(app).unwrap().staging_levels = Some(rendered.levels);
            staging::prepare(app);
        }
        Stage::Staged(additions) => {
            for track in &mut form(app).unwrap().analysis.as_mut().unwrap().tracks {
                if let Some(level) = rendered.levels.remove(&track.id) {
                    track.level = level;
                }
            }
            process_choices(app, additions);
        }
        Stage::ProcessSources(mut additions, tuned) => {
            if additions
                .iter()
                .any(|a| !rendered.levels.contains_key(&a.track))
            {
                return static_balance(app, "A proposed processor silenced a track.");
            }
            let project = app.mix_assistant.source.as_ref().unwrap().render.clone();
            let rate = app.mix_assistant.source.as_ref().unwrap().rate;
            if !tuned {
                let before = form(app)
                    .unwrap()
                    .analysis
                    .as_ref()
                    .unwrap()
                    .tracks
                    .iter()
                    .map(|t| (t.id, t.level.clone()))
                    .collect();
                match processing::calibrate(
                    app,
                    &mut additions,
                    &before,
                    &rendered.levels,
                    &project,
                    rate,
                ) {
                    Ok(true) => {
                        queue_check(
                            app,
                            &project,
                            rate,
                            &[],
                            &additions,
                            Stage::ProcessSources(additions.clone(), true),
                            None,
                        );
                        return;
                    }
                    Err(e) => return static_balance(app, &e),
                    _ => {}
                }
            }
            let form = form(app).unwrap();
            let analysis = form.analysis.as_mut().unwrap();
            let originals: Vec<_> = analysis.tracks.iter().map(|t| t.level.clone()).collect();
            for track in &mut analysis.tracks {
                if let Some(level) = rendered.levels.remove(&track.id) {
                    track.level = level;
                }
            }
            let moves = proposals(form, &project);
            for (track, level) in form
                .analysis
                .as_mut()
                .unwrap()
                .tracks
                .iter_mut()
                .zip(originals)
            {
                track.level = level;
            }
            start_buses(app, moves, additions);
        }
        Stage::MeasureBuses(mut pass, layer) => {
            let source = app.mix_assistant.source.as_ref().unwrap();
            let project = processing::with_processing(
                &with_moves(&source.render, &pass.moves),
                &pass.additions,
            );
            let rate = source.rate;
            let form = form(app).unwrap();
            let analysis = form.analysis.as_ref().unwrap();
            let plans: Vec<_> = layer
                .iter()
                .copied()
                .filter_map(|id| {
                    let mut track = analysis.tracks.iter().find(|track| track.id == id)?.clone();
                    track.level = rendered.levels.get(&id)?.clone();
                    Some((id, processing::choices(form, &project, &track)))
                })
                .collect();
            form.analysis.as_mut().unwrap().plans.extend(plans.clone());
            let count = pass.additions.len();
            match processing::prepare(app, plans, &project, rate) {
                Ok(additions) => pass.additions.extend(additions),
                Err(error) => return static_balance(app, &error),
            }
            if pass.additions.len() == count {
                let original = app.mix_assistant.source.as_ref().unwrap().render.clone();
                let form = self::form(app).unwrap();
                if form.level_pass == LevelPass::Balance {
                    reserve_main_bus_headroom(
                        &mut pass,
                        layer,
                        &form.analysis.as_ref().unwrap().tracks,
                        &rendered.levels,
                        &original,
                    );
                }
                queue_bus_or_final(app, pass);
            } else {
                let source = app.mix_assistant.source.as_ref().unwrap().render.clone();
                queue_check(
                    app,
                    &source,
                    rate,
                    &pass.moves.clone(),
                    &pass.additions.clone(),
                    Stage::ProcessBuses(pass, rendered.levels, false),
                    None,
                );
            }
        }
        Stage::ProcessBuses(mut pass, before, tuned) => {
            let source = app.mix_assistant.source.as_ref().unwrap();
            let project = source.render.clone();
            let rate = source.rate;
            if !tuned {
                match processing::calibrate(
                    app,
                    &mut pass.additions,
                    &before,
                    &rendered.levels,
                    &project,
                    rate,
                ) {
                    Ok(true) => {
                        queue_check(
                            app,
                            &project,
                            rate,
                            &pass.moves.clone(),
                            &pass.additions.clone(),
                            Stage::ProcessBuses(pass, before, true),
                            None,
                        );
                        return;
                    }
                    Err(e) => return static_balance(app, &e),
                    _ => {}
                }
            }
            let form = form(app).unwrap();
            if form.level_pass == LevelPass::Balance {
                reserve_main_bus_headroom(
                    &mut pass,
                    before.keys().copied(),
                    &form.analysis.as_ref().unwrap().tracks,
                    &rendered.levels,
                    &project,
                );
            }
            queue_bus_or_final(app, pass);
        }
        Stage::Preview(moves, additions, attempt, checked_headroom) => {
            let source = app.mix_assistant.source.as_ref().unwrap();
            let project = source.render.clone();
            let rate = source.rate;
            let f = form(app).unwrap();
            let a = f.analysis.as_mut().unwrap();
            // Budget for the hottest newly overloaded insert or bus as well as
            // the sum. A compressor wet-mix retry can change this budget again.
            let peak = rendered
                .levels
                .iter()
                .filter_map(|(id, level)| {
                    let old = a.baseline.levels.get(id)?;
                    (level.true_peak > -0.1 && level.true_peak > old.true_peak + 0.6)
                        .then_some(level.true_peak)
                })
                .fold(rendered.peak, f64::max);
            let peak = rendered
                .output
                .as_ref()
                .map_or(peak, |output| peak.max(output.true_peak));
            // When every audible route reaches Master through an included main
            // bus, its fader can reserve headroom without changing source balance.
            if !checked_headroom
                && f.level_pass == LevelPass::Balance
                && rendered.peak > HEADROOM + 0.15
            {
                if let Some(bus) = a.tracks.iter().find(|t| {
                    t.role == Role::MixBus
                        && processing_eligible(t, &f.selected, f.selection_only)
                        && t.downstream.as_slice() == [0]
                        && a.tracks
                            .iter()
                            .all(|other| other.id == t.id || !other.downstream.contains(&0))
                }) {
                    let previous = moves
                        .iter()
                        .find(|m| m.track == bus.id)
                        .map_or(0., |m| m.delta);
                    if let Some(change) =
                        fader_change(&project, bus.id, previous + HEADROOM - rendered.peak)
                    {
                        if change.delta < previous - 0.09 {
                            let mut trimmed = moves;
                            trimmed.retain(|m| m.track != bus.id);
                            trimmed.push(change);
                            queue_check(
                                app,
                                &project,
                                rate,
                                &trimmed.clone(),
                                &additions.clone(),
                                Stage::Preview(trimmed, additions, attempt, true),
                                None,
                            );
                            return;
                        }
                    }
                }
            }
            if !checked_headroom
                && f.level_pass == LevelPass::Balance
                && f.focus.is_none()
                && !f.selection_only
                && peak > BALANCE_HEADROOM + 0.15
                && a.tracks
                    .iter()
                    .filter(|t| {
                        !t.role.is_bus()
                            && t.role != Role::Return
                            && t.protected != Some("Outside Master mix")
                    })
                    .all(|t| processing_eligible(t, &f.selected, false))
            {
                let trim = (peak - BALANCE_HEADROOM).min(MAX_MOVE);
                let trimmed: Vec<_> = a
                    .tracks
                    .iter()
                    .filter(|t| {
                        !t.role.is_bus()
                            && t.role != Role::Return
                            && processing_eligible(t, &f.selected, false)
                    })
                    .filter_map(|t| {
                        let delta = moves
                            .iter()
                            .find(|m| m.track == t.id)
                            .map_or(0., |m| m.delta);
                        fader_change(&project, t.id, delta - trim)
                    })
                    .chain(
                        moves
                            .iter()
                            .filter(|m| a.tracks.iter().any(|t| t.id == m.track && t.role.is_bus()))
                            .cloned(),
                    )
                    .collect();
                queue_check(
                    app,
                    &project,
                    rate,
                    &trimmed.clone(),
                    &additions.clone(),
                    Stage::Preview(trimmed, additions, attempt, true),
                    None,
                );
                return;
            }
            let issues = quality::validate_proposal(
                &a.baseline,
                &rendered,
                &a.tracks,
                &moves,
                &additions,
                None,
            );
            let has_level_change =
                !moves.is_empty() || additions.iter().any(|a| a.recipe.fx == Fx::Gain);
            if has_level_change
                && issues.iter().any(|i| {
                    i.track == 0 || a.tracks.iter().any(|t| t.id == i.track && t.role.is_bus())
                })
            {
                // Linear trim and fader changes can change the envelope of a sum.
                let trims: Vec<_> = additions
                    .iter()
                    .filter(|a| a.recipe.fx == Fx::Gain)
                    .cloned()
                    .collect();
                let request = RenderRequest {
                    report_levels: false,
                    span: f.span(),
                    tracks: issues
                        .iter()
                        .filter(|i| i.track != 0)
                        .map(|i| usize::from(i.track))
                        .collect(),
                    excerpt_at: Some(rendered.excerpt_at),
                    effects: preview_effects(&trims),
                    wave: None,
                };
                let control_project =
                    processing::with_processing(&with_moves(&project, &moves), &trims);
                queue(
                    app,
                    &control_project,
                    rate,
                    request,
                    Stage::BalanceControl(moves, additions, attempt, rendered),
                );
            } else {
                finish_preview(app, moves, additions, attempt, rendered, issues);
            }
        }
        Stage::BalanceControl(moves, additions, attempt, candidate) => {
            let a = form(app).unwrap().analysis.as_ref().unwrap();
            let issues = quality::validate_proposal(
                &a.baseline,
                &candidate,
                &a.tracks,
                &moves,
                &additions,
                Some(&rendered),
            );
            finish_preview(app, moves, additions, attempt, candidate, issues);
        }
        Stage::StaticBalance(moves, attempt) => {
            let source = app.mix_assistant.source.as_ref().unwrap();
            let project = source.render.clone();
            let rate = source.rate;
            let a = form(app).unwrap().analysis.as_ref().unwrap();
            let issues =
                quality::validate_proposal(&a.baseline, &rendered, &a.tracks, &moves, &[], None);
            if issues.is_empty() {
                form(app)
                    .unwrap()
                    .analysis
                    .as_mut()
                    .unwrap()
                    .notes
                    .push("Fader balance ready. Existing effects are preserved.".into());
                commit_preview(app, moves, Vec::new(), rendered);
                return;
            }
            // Keep independent moves. Back off contributors to the flagged bus
            // or output, including attenuation that can undo phase cancellation.
            let mut smaller = Vec::new();
            for m in moves {
                if issues.iter().any(|i| {
                    i.track == 0
                        || i.track == m.track
                        || processing::routed_to(&a.tracks, m.track, i.track)
                }) {
                    if attempt < 2 {
                        smaller.extend(fader_change(&project, m.track, m.delta * 0.5));
                    }
                } else {
                    smaller.push(m);
                }
            }
            if smaller.is_empty() || attempt >= 3 {
                return keep_original(app);
            }
            let stage = Stage::StaticBalance(smaller.clone(), attempt + 1);
            queue_check(app, &project, rate, &smaller, &[], stage, None);
        }
        Stage::ReviewBefore(moves, additions, at) => {
            let rides = form(app).unwrap().analysis.as_ref().unwrap().rides.clone();
            let source = app.mix_assistant.source.as_ref().unwrap();
            let project = source.render.clone();
            let rate = source.rate;
            let mut project = project;
            context::insert(&mut project, &rides);
            queue_check(
                app,
                &project,
                rate,
                &moves,
                &additions,
                Stage::ReviewAfter(rendered),
                Some(at),
            );
        }
        Stage::GainCheck(moves, additions, predicted) => {
            // Some routes tap a channel before its fader. Audition the actual insert
            // and reject a materially hotter signal than the one already checked.
            if rendered.peak > predicted.peak + 0.25
                || rendered.levels.iter().any(|(id, level)| {
                    predicted
                        .levels
                        .get(id)
                        .is_some_and(|old| level.true_peak > old.true_peak + 0.25)
                })
            {
                return static_balance(app, "ML Gain changed the level feeding a send.");
            }
            store_preview(app, moves, additions, rendered);
        }
        Stage::ReviewAfter(before) => {
            let a = form(app).unwrap().analysis.as_mut().unwrap();
            if let Some(pair) = compare(&before, &rendered) {
                a.preview = Some(pair);
            }
        }
    }
}

// Retry from the original measured mix. Staging or compressor makeup from an
// abandoned proposal must never be counted as part of the source level.
fn static_balance(app: &mut App, reason: &str) {
    let source = app.mix_assistant.source.as_ref().unwrap();
    let project = source.render.clone();
    let rate = source.rate;
    let f = form(app).unwrap();
    let a = f.analysis.as_mut().unwrap();
    for t in &mut a.tracks {
        t.level = a.baseline.levels[&t.id].clone();
    }
    for (id, recipes) in &a.plans {
        for recipe in recipes {
            a.rejected.insert((*id, recipe.fx), reason.into());
        }
    }
    a.notes.push(format!(
        "{reason} Checking levels with the existing effects."
    ));
    if f.level_pass != LevelPass::Balance {
        return keep_original(app);
    }
    let suggested = proposals(f, &project);
    let a = f.analysis.as_ref().unwrap();
    let sources = a.tracks.iter().filter(|t| {
        !t.role.is_bus() && t.role != Role::Return && t.protected != Some("Outside Master mix")
    });
    // With all sources available, translate relative boosts into cuts and
    // reserve headroom. With a focus or partial selection, keep its anchor.
    let offset = if f.focus.is_none()
        && !f.selection_only
        && sources
            .clone()
            .all(|t| processing_eligible(t, &f.selected, false))
    {
        let boost = suggested.iter().map(|m| m.delta).fold(0., f64::max);
        boost + (a.baseline.peak - BALANCE_HEADROOM).max(0.)
    } else {
        0.
    };
    let mut moves: Vec<_> = sources
        .filter(|t| processing_eligible(t, &f.selected, f.selection_only) && Some(t.id) != f.focus)
        .filter_map(|t| {
            let wanted = suggested
                .iter()
                .find(|m| m.track == t.id)
                .map_or(0., |m| m.delta)
                - offset;
            let change = fader_change(&project, t.id, wanted)?;
            if wanted > 0. && change.value > 0.8 {
                let old = project
                    .mixer
                    .iter()
                    .find(|m| m.index == t.id)?
                    .volume
                    .unwrap_or(0.8);
                fader_change(&project, t.id, (-db(fader_gain(old))).max(0.))
            } else {
                Some(change)
            }
        })
        .collect();
    if moves.is_empty() {
        // A bus-only selection can still make room at its own output.
        moves.extend(
            a.tracks
                .iter()
                .filter(|t| {
                    t.role == Role::MixBus
                        && processing_eligible(t, &f.selected, f.selection_only)
                        && Some(t.id) != f.focus
                        && t.level.true_peak > HEADROOM + 0.1
                })
                .filter_map(|t| fader_change(&project, t.id, HEADROOM - t.level.true_peak)),
        );
        if moves.is_empty() {
            return keep_original(app);
        }
    }
    let stage = Stage::StaticBalance(moves.clone(), 0);
    queue_check(app, &project, rate, &moves, &[], stage, None);
}

fn keep_original(app: &mut App) {
    let a = form(app).unwrap().analysis.as_mut().unwrap();
    a.preview = compare(&a.baseline, &a.baseline);
    a.proposed.clear();
    a.additions.clear();
    a.rides.clear();
    a.plans.clear();
    report(
        app,
        "Kept the original mix. The checked changes offered no safe improvement with these choices.",
    );
}

fn finish_preview(
    app: &mut App,
    mut moves: Vec<Move>,
    mut additions: Vec<Addition>,
    attempt: u8,
    rendered: Render,
    issues: Vec<quality::Issue>,
) {
    if !issues.is_empty() {
        let source = app.mix_assistant.source.as_ref().unwrap();
        let project = source.render.clone();
        let rate = source.rate;
        let f = form(app).unwrap();
        let a = f.analysis.as_mut().unwrap();
        #[cfg(test)]
        for i in &issues {
            eprintln!(
                "Review attempt {attempt}, insert {} at {}: {}",
                i.track, i.at, i.reason
            );
        }
        let first = &issues[0];
        let label = a
            .tracks
            .iter()
            .find(|t| t.id == first.track)
            .map(|t| t.name.as_str())
            .unwrap_or("Master");
        a.notes.push(format!(
            "{label} at {} in range: {}. Backed off proposed changes.",
            quality::timestamp(first.at),
            first.reason
        ));
        a.review_at = first.at;
        // With one editable source, try a lower output level before stripping
        // its processing to solve an overload in the sum with protected audio.
        if attempt < 2
            && f.level_pass == LevelPass::Balance
            && issues
                .iter()
                .all(|i| i.track == 0 && i.correction == quality::Correction::LowerGain)
        {
            let mut sources = a.tracks.iter().filter(|t| {
                processing_eligible(t, &f.selected, f.selection_only)
                    && !t.role.is_bus()
                    && Some(t.id) != f.focus
            });
            if let (Some(track), None) = (sources.next(), sources.next()) {
                let prior = moves
                    .iter()
                    .find(|m| m.track == track.id)
                    .map_or(0., |m| m.delta);
                let trim = (1. + rendered.peak.max(0.)).clamp(1., 3.);
                if let Some(change) = fader_change(&project, track.id, prior - trim) {
                    if change.delta < prior - 0.09 {
                        moves.retain(|m| m.track != track.id);
                        moves.push(change);
                        queue_check(
                            app,
                            &project,
                            rate,
                            &moves.clone(),
                            &additions.clone(),
                            Stage::Preview(moves, additions, attempt + 1, true),
                            None,
                        );
                        return;
                    }
                }
            }
        }
        // Reducing one side of a phase-cancelling sum can raise the output.
        // If the effects have already been backed off, approach the original
        // balance in smaller steps and measure the actual summed output again.
        let master_balance =
            attempt >= 2 && issues.iter().all(|issue| issue.track == 0) && !moves.is_empty();
        let max_attempts = if master_balance { 7 } else { 4 };
        if attempt >= max_attempts || (moves.is_empty() && additions.is_empty()) {
            return static_balance(
                app,
                "The processed mix exceeded the peak or dynamics limits.",
            );
        }
        // The moves already include any headroom trim. Reapplying an automatic
        // trim on retries could undo the backoff and repeat the same failure.
        // Correct the most local fault first. A bad insert often raises a
        // second warning on its bus and Master in the same render.
        let changed: BTreeSet<_> = moves
            .iter()
            .map(|m| m.track)
            .chain(additions.iter().map(|p| p.track))
            .collect();
        let mut affected: BTreeSet<_> = issues
            .iter()
            .filter(|i| changed.contains(&i.track))
            .map(|i| i.track)
            .collect();
        if affected.is_empty() {
            for issue in &issues {
                let routes: Vec<_> = changed
                    .iter()
                    .copied()
                    .filter(|&id| {
                        issue.track == 0 || processing::routed_to(&f.rows, id, issue.track)
                    })
                    .collect();
                // Rank upstream contributors by the increase in their peak
                // amplitude at the offending moment, in linear units.
                let candidate = routes
                    .iter()
                    .filter_map(|id| {
                        let b = a.baseline.levels.get(id)?.frames.get(issue.at)?;
                        let p = rendered.levels.get(id)?.frames.get(issue.at)?;
                        let delta = if issue.correction != quality::Correction::Processing {
                            0.
                        } else {
                            quality::planned_delta(*id, &moves, &additions)
                        };
                        let residual = gain(p.peak.into()) - gain(f64::from(b.peak) + delta);
                        let contribution = match issue.correction {
                            quality::Correction::LowerGain => residual,
                            quality::Correction::RestoreLevel => -residual,
                            quality::Correction::Processing => residual.abs(),
                        };
                        (contribution > 0.0001).then_some((*id, contribution))
                    })
                    .max_by(|x, y| x.1.total_cmp(&y.1));
                if let Some((id, _)) = candidate {
                    affected.insert(id);
                } else {
                    affected.extend(routes);
                }
            }
        }
        let keep = if attempt == 0 { 0.5 } else { 0. };
        moves = moves
            .into_iter()
            .filter_map(|m| {
                // A linear fader cannot fix a processor that changed the
                // shape of a syllable. Retain its balance move during FX review.
                let undo_move = issues.iter().any(|i| {
                    (i.track == 0 || processing::routed_to(&f.rows, m.track, i.track))
                        && match i.correction {
                            quality::Correction::LowerGain => m.delta > 0.,
                            quality::Correction::RestoreLevel => m.delta < 0.,
                            quality::Correction::Processing => false,
                        }
                });
                if master_balance {
                    fader_change(&project, m.track, m.delta * 0.5)
                } else if affected.contains(&m.track) && (undo_move || attempt >= 3 && m.delta > 0.)
                {
                    fader_change(&project, m.track, m.delta * keep)
                } else {
                    Some(m)
                }
            })
            .collect();
        // When both EQ and dynamics changed, isolate tone first. Removing
        // every processor on a channel at once made a single consonant undo
        // the vocal leveling and could also discard requested ambience.
        let eq_tracks: BTreeSet<_> = additions
            .iter()
            .filter(|p| p.recipe.fx == Fx::Eq)
            .map(|p| p.track)
            .collect();
        additions.retain_mut(|p| {
            if !affected.contains(&p.track) {
                return true;
            }
            if attempt == 1 && eq_tracks.contains(&p.track) {
                if p.recipe.fx == Fx::Eq {
                    p.recipe.mix *= 0.5;
                    p.recipe
                        .reason
                        .push_str(" · tone reduced after peak review");
                }
                return true;
            }
            if attempt == 2 && eq_tracks.contains(&p.track) && p.recipe.fx != Fx::Eq {
                return true;
            }
            if keep > 0. {
                p.recipe.mix *= keep;
                p.recipe
                    .reason
                    .push_str(" · wet mix halved after peak review");
                true
            } else {
                a.rejected.insert(
                    (p.track, p.recipe.fx),
                    "Removed after peak/dynamics review".into(),
                );
                false
            }
        });
        queue_check(
            app,
            &project,
            rate,
            &moves.clone(),
            &additions.clone(),
            Stage::Preview(moves, additions, attempt + 1, true),
            None,
        );
        return;
    }
    if attempt > 0 && moves.is_empty() && additions.is_empty() {
        return static_balance(app, "Peak review removed the proposed processing.");
    }
    if moves.iter().any(|m| m.value > 0.8) {
        let source = app.mix_assistant.source.as_ref().unwrap();
        let project = source.render.clone();
        let rate = source.rate;
        if let Err(message) = split_gain_boosts(app, &project, rate, &mut moves, &mut additions) {
            return static_balance(app, &message);
        }
        let stage = Stage::GainCheck(moves.clone(), additions.clone(), rendered);
        queue_check(app, &project, rate, &moves, &additions, stage, None);
        return;
    }
    store_preview(app, moves, additions, rendered);
}

fn split_gain_boosts(
    app: &mut App,
    project: &Project,
    rate: u32,
    moves: &mut [Move],
    additions: &mut Vec<Addition>,
) -> Result<(), String> {
    let chain = processing::with_processing(project, additions);
    let mut plans = Vec::new();
    for change in moves.iter_mut().filter(|m| m.value > 0.8) {
        let track = chain
            .mixer
            .iter()
            .find(|t| t.index == change.track)
            .ok_or("Track disappeared")?;
        if app.state.mixer.all_fx_bypassed
            || (!track.slots_enabled && track.slots.iter().any(Option::is_some))
        {
            return Err(format!(
                "Enable Mixer effects on track {} to audition the ML Gain boost.",
                change.track
            ));
        }
        let boost = db(fader_gain(change.value));
        change.value = 0.8;
        if (boost * 100.).round() > 0. {
            plans.push((
                change.track,
                vec![processing::gain_recipe(
                    boost,
                    format!("Add {boost:.2} dB above unity"),
                )],
            ));
        }
    }
    additions.extend(processing::prepare(app, plans, &chain, rate)?);
    Ok(())
}

fn store_preview(app: &mut App, moves: Vec<Move>, additions: Vec<Addition>, rendered: Render) {
    let source = app.mix_assistant.source.as_ref().unwrap();
    let mut project = source.render.clone();
    let rate = source.rate;
    let rides = context::rides(form(app).unwrap(), &project, &rendered, &moves, &additions);
    if !rides.is_empty() {
        context::insert(&mut project, &rides);
        let stage = Stage::CheckRides(moves.clone(), additions.clone(), rendered, rides);
        queue_check(app, &project, rate, &moves, &additions, stage, None);
    } else {
        commit_preview(app, moves, additions, rendered);
    }
}

fn commit_preview(app: &mut App, moves: Vec<Move>, additions: Vec<Addition>, rendered: Render) {
    let Some(analysis) = form(app).and_then(|form| form.analysis.as_mut()) else {
        return;
    };
    if analysis.notes.is_empty() {
        // Offer the largest local change as an audition point, even when
        // it passes the guard. Coordinates are relative to the chosen range.
        analysis.review_at = analysis
            .baseline
            .levels
            .iter()
            .filter_map(|(id, b)| {
                let p = rendered.levels.get(id)?;
                let c = quality::change(b, p);
                Some((c.at, c.surge))
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(0, |x| x.0);
    }
    analysis.plans = additions.iter().fold(
        Vec::new(),
        |mut plans: Vec<(u16, Vec<processing::Recipe>)>, a| {
            if let Some((_, rs)) = plans.iter_mut().find(|(id, _)| *id == a.track) {
                rs.push(a.recipe.clone());
            } else {
                plans.push((a.track, vec![a.recipe.clone()]));
            }
            plans
        },
    );
    analysis.preview = compare(&analysis.baseline, &rendered);
    analysis.proposed = moves;
    analysis.additions = additions;
    if analysis.preview.is_none() {
        report(
            app,
            "An audible A/B preview could not be made for this range. Try a different section.",
        );
    }
}

fn queue_check(
    app: &mut App,
    project: &Project,
    rate: u32,
    moves: &[Move],
    additions: &[Addition],
    stage: Stage,
    at: Option<usize>,
) {
    let f = form(app).unwrap();
    let a = f.analysis.as_ref().unwrap();
    let request = RenderRequest {
        report_levels: false,
        span: f.span(),
        tracks: a.tracks.iter().map(|t| usize::from(t.id)).collect(),
        excerpt_at: Some(at.unwrap_or(a.baseline.excerpt_at)),
        effects: preview_effects(additions),
        wave: None,
    };
    let project = processing::with_processing(&with_moves(project, moves), additions);
    queue(app, &project, rate, request, stage);
}

fn review_moment(app: &mut App) {
    if stale(app) {
        return report(app, "The project changed. Mix again before reviewing.");
    }
    let source = app.mix_assistant.source.as_ref().unwrap();
    let project = source.render.clone();
    let rate = source.rate;
    let Some(a) = form(app).and_then(|f| f.analysis.as_ref()) else {
        return;
    };
    if a.preview.is_none() {
        return;
    }
    let at =
        ((a.review_at as f64 * quality::STEP - 2.).max(0.) * f64::from(rate)).round() as usize * 2;
    let stage = Stage::ReviewBefore(a.proposed.clone(), a.additions.clone(), at);
    queue_check(app, &project, rate, &[], &[], stage, Some(at));
}

fn stop_audition(app: &mut App) {
    if app.mix_assistant.audition_started.take().is_some() {
        app.transport.stop_preview();
        if let Some(form) = form(app) {
            form.audition = None;
        }
        app.invalidate();
    }
}

fn listen(app: &mut App, after: bool) {
    if stale(app) {
        return report(app, "The project changed. Analyze again before listening.");
    }
    let Some(sample) = form(app).and_then(|form| {
        form.analysis
            .as_ref()?
            .preview
            .as_ref()
            .map(|audio| audio.samples[usize::from(after)].clone())
    }) else {
        return;
    };
    let duration = sample.frames() as f64 / f64::from(sample.rate);
    let project =
        crate::browser_preview::project("Mix Assistant preview.wav", duration, 0.0, 120.0);
    app.transport.preview_for(project, None, sample);
    app.mix_assistant.audition_started = Some(std::time::Instant::now());
    if let Some(form) = form(app) {
        form.audition = Some(after);
    }
    app.invalidate();
}

fn apply(app: &mut App) {
    if stale(app) {
        return report(app, "The project changed. Analyze again before applying.");
    }
    let Some((moves, additions, rides)) = form(app).and_then(|f| {
        let a = f.analysis.as_ref()?;
        a.preview.as_ref()?;
        Some((a.proposed.clone(), a.additions.clone(), a.rides.clone()))
    }) else {
        return;
    };
    let ids: BTreeSet<_> = moves
        .iter()
        .map(|m| m.track)
        .chain(additions.iter().map(|a| a.track))
        .chain(rides.iter().map(|r| r.track))
        .collect();
    if ids.is_empty() {
        app.answer(Reply::Button(Answer::Ok));
        return;
    }
    if ids.iter().any(|&id| mixer::locked(&app.state, id)) {
        return report(app, "A track is locked. Analyze again.");
    }
    let mut saved = app.state.project.clone();
    if let Err(e) = crate::project_plugins::store_mixer_slots(
        &mut saved,
        &app.plugins,
        &ids.iter().copied().collect::<Vec<_>>(),
    ) {
        return report(app, &e);
    }
    let snapshots = ids
        .iter()
        .filter_map(|&id| {
            let mut c = mixer::channel_copy(&app.state, id)?;
            c.track = saved.mixer.iter().find(|m| m.index == id)?.clone();
            Some(c)
        })
        .collect();
    let mut undo = Snap::RackStrips(snapshots);
    if !rides.is_empty() {
        undo = Snap::Several(vec![
            undo,
            Snap::Playlist(Box::new(crate::playlist::capture(&app.state))),
            Snap::Tail(Box::new(history::Tail::now(
                &app.state,
                app.state.project.channels.len(),
            ))),
        ]);
    }
    history::record(&mut app.state, "Mix Assistant balance and processing", undo);
    context::insert(&mut app.state.project, &rides);
    if !rides.is_empty() {
        crate::rack::organize_channels(&mut app.state);
    }
    for change in &moves {
        mixer::track_mut(&mut app.state, change.track)
            .unwrap()
            .volume = Some(change.value);
    }
    for a in &additions {
        let m = mixer::track_mut(&mut app.state, a.track).unwrap();
        if m.slots.iter().all(Option::is_none) {
            m.slots_enabled = true;
        }
        m.slots[a.slot as usize] = Some(a.saved.clone());
        m.slot_on[a.slot as usize] = true;
        m.slot_mix[a.slot as usize] = a.recipe.mix;
        if let Ok(mut p) = a.plugin.lock() {
            p.reset_fx();
            p.set_offline(false);
        }
        app.plugins.hosted.insert(
            crate::plugins::fx_key(a.track, a.slot),
            crate::plugins::Hosted::new(a.plugin.clone()),
        );
        crate::edit::mixer::forget_slot_ui(&mut app.state.session, a.track, a.slot);
        crate::edit::mixer::set_slot_label(&mut app.state.session, a.track, a.slot, Some(format!("Mix · {}", a.recipe.fx.name())));
    }
    app.transport.set_effects(app.plugins.effects());
    app.state.piano.dirty = true;
    app.sync_live();
    let (levels, effects, rides) = (moves.len(), additions.len(), rides.len());
    app.state.message = Some(if localization::french() {
        let automation = if rides == 0 { String::new() } else { format!(", {rides} clips d’automation") };
        format!("Assistant de mixage : {levels} niveaux modifiés, {effects} effets intégrés{automation}. Annuler rétablit le mix précédent.")
    } else {
        let automation = if rides == 0 { String::new() } else { format!(", {rides} automation clips") };
        format!("Mix Assistant: {levels} level changes, {effects} stock effects{automation}. Undo restores the previous mix.")
    });
    app.answer(Reply::Button(Answer::Ok));
}

fn next_step(form: &Form) -> (&'static str, Hit) {
    match &form.analysis {
        Some(a) if a.preview.is_some() => ("Mix Again", Hit::Analyze),
        Some(_) => ("Update Preview", Hit::Preview),
        None => ("Mix It", Hit::Analyze),
    }
}

pub(crate) fn primary(app: &mut App) {
    if let Some(form) = form(app) {
        if form.working.is_none() {
            let (_, hit) = next_step(form);
            command(app, hit);
        }
    }
}

pub(crate) fn command(app: &mut App, hit: Hit) {
    if app.mix_assistant.scanning.is_some() {
        if hit == Hit::Close {
            app.answer(Reply::Button(Answer::Cancel));
        }
        return;
    }
    if let Some(job) = &app.mix_assistant.pending {
        if hit == Hit::Close {
            job.cancel.store(true, Ordering::Release);
            report(app, "Cancelling…");
        }
        return;
    }
    match hit {
        Hit::MixPrep => {
            let inserts = form(app).and_then(|f| f.selection_only.then(|| f.selected.clone()));
            if !crate::mix_prep::from_assistant(app, inserts.as_deref()) {
                report(app, "Mix Prep needs editable audio clips routed to the inserts in scope.");
            }
            return;
        }
        Hit::Analyze => return start_analysis(app),
        Hit::Rescan => return start_scan(app),
        Hit::Preview => return preview(app),
        Hit::Listen(after) => return listen(app, after),
        Hit::ReviewMoment => return review_moment(app),
        Hit::Stop => return stop_audition(app),
        Hit::Apply => return apply(app),
        Hit::Close => return app.answer(Reply::Button(Answer::Cancel)),
        _ => {}
    }
    let visible = form(app).map_or(1, |form| form.visible.get());
    if let Hit::Page(next) = hit {
        if let Some(form) = form(app) {
            form.scroll(if next {
                visible as isize
            } else {
                -(visible as isize)
            });
        }
        return;
    }
    if let Hit::RoleMenu(id) = hit {
        if let Some(form) = form(app) {
            form.genre_menu = false;
            form.role_menu = (form.role_menu != Some(id)).then_some(id);
        }
        return;
    }
    if let Hit::Details(id) = hit {
        if let Some(f) = form(app) {
            f.genre_menu = false;
            f.details = (f.details != Some(id)).then_some(id);
        }
        return;
    }
    if hit == Hit::GenreMenu {
        if let Some(f) = form(app) {
            f.genre_menu = !f.genre_menu;
            f.role_menu = None;
            f.details = None;
        }
        return;
    }
    let automatic = if let Hit::ToggleFx(id, fx) = hit {
        form(app)
            .and_then(|f| f.analysis.as_ref())
            .is_some_and(|a| {
                a.plans
                    .iter()
                    .any(|(t, rs)| *t == id && rs.iter().any(|r| r.fx == fx))
            })
    } else {
        false
    };
    stop_audition(app);
    if matches!(hit, Hit::Range(_) | Hit::Scope(_)) && form(app).is_some_and(|f| f.vocal_insert.is_some()) {
        return;
    }
    if let Hit::Range(value) = hit {
        if value && form(app).is_some_and(|f| f.selection.is_none()) {
            return report(app, "Whole song is active. Select a time range on the Playlist ruler before opening Mix Assistant.");
        }
        if form(app).is_some_and(|f| f.use_range == value) { return; }
        let range = form(app).and_then(|f| f.selection.filter(|_| value));
        let activity = app
            .mix_assistant
            .setup_project
            .as_ref()
            .zip(app.state.dialogs.last())
            .and_then(|(project, modal)| match &modal.body {
                Body::MixAssistant(f) => {
                    Some(view::activity(project, &app.state.playlist, &f.rows, range))
                }
                _ => None,
            });
        if let (Some(f), Some(activity)) = (form(app), activity) {
            f.activity = activity;
            f.wave = None;
        }
    }
    let clicked_fader = if let Hit::ToggleFx(id, _) = hit {
        app.state
            .project
            .mixer
            .iter()
            .find(|m| m.index == id)
            .map(|m| db(fader_gain(m.volume.unwrap_or(0.8))))
    } else {
        None
    };
    let Some(form) = form(app) else {
        return;
    };
    form.role_menu = None;
    match hit {
        Hit::Character => form.character = !form.character,
        Hit::Space => form.space = !form.space,
        Hit::Processing => form.processing = !form.processing,
        Hit::Rides => {
            form.rides_enabled = !form.rides_enabled;
            crate::settings_file::set_flag("mix_assistant_automation_rides", form.rides_enabled);
        }
        Hit::LevelPass(pass) => form.level_pass = pass,
        Hit::Strength(strength) => form.strength = strength,
        Hit::SetGenre(genre) => {
            form.genre = genre;
            form.genre_menu = false;
            genre.save();
        }
        Hit::ToggleFx(id, fx) => {
            let independent_leveler = form.strength == 100
                && clicked_fader.is_some_and(|gain| {
                    form.analysis
                        .as_ref()
                        .and_then(|a| a.tracks.iter().find(|t| t.id == id))
                        .and_then(|track| processing::quiet_vocal_curve(track, gain, form.genre))
                        .is_some()
                });

            if let Some(t) = form.rows.iter_mut().find(|t| t.id == id) {
                t.fx_choices.insert(fx, !automatic);
                if !automatic {
                    let alternatives: &[Fx] = match fx {
                        Fx::Compressor | Fx::Fet | Fx::Opto | Fx::Press | Fx::Transient => {
                            &[Fx::Compressor, Fx::Fet, Fx::Opto, Fx::Press, Fx::Transient]
                        }
                        Fx::Hall | Fx::Reverb => &[Fx::Hall, Fx::Reverb],
                        Fx::Stereo | Fx::Matrix => &[Fx::Stereo, Fx::Matrix],
                        _ => &[],
                    };
                    for &other in alternatives {
                        if other != fx
                            && !(independent_leveler && (fx == Fx::Press || other == Fx::Press))
                        {
                            t.fx_choices.insert(other, false);
                        }
                    }
                }
            }
        }
        Hit::Scope(value) => {
            form.selection_only = value && !form.selected.is_empty();
            if form.selection_only {
                for track in &mut form.rows {
                    if form.selected.contains(&track.id) && track.protected.is_none() {
                        track.include = true;
                    }
                }
            }
        }
        Hit::ConfirmRoles => confirm_included(form),
        Hit::Range(value) => {
            form.use_range = value && form.selection.is_some();
            form.analysis = None;
            form.staging_levels = None;
            form.first = 0;
        }
        Hit::Focus(track) => {
            if form.rows.iter().any(|row| {
                row.id == track
                    && row.protected.is_none()
                    && !row.role.is_bus()
                    && row.role != Role::Return
            }) {
                form.focus = (form.focus != Some(track)).then_some(track);
            }
        }
        Hit::Include(id) | Hit::SetRole(id, _) => {
            if let Some(track) = form.rows.iter_mut().find(|track| track.id == id) {
                match hit {
                    Hit::Include(_)
                        if track.protected.is_none()
                            && in_scope(track, &form.selected, form.selection_only) =>
                    {
                        track.include = !track.include
                    }
                    Hit::Include(_) => {}
                    Hit::SetRole(_, role) => {
                        track.role = role;
                        track.confirmed = true;
                        if (role.is_bus() || role == Role::Return) && form.focus == Some(id) {
                            form.focus = None;
                        }
                        track.fx_choices.clear();
                    }
                    _ => unreachable!(),
                }
            }
        }
        _ => {}
    }
    form.message = None;
    if let Some(analysis) = &mut form.analysis {
        analysis.preview = None;
        analysis.proposed.clear();
    }
    app.invalidate();
}

pub(crate) fn paint(
    ui: &mut crate::app::Ui,
    state: &crate::app::State,
    modal: &Modal,
    form: &Form,
) {
    use os_ui::Rect;
    use view::font;
    let r = crate::views::dialog::place(
        state,
        modal,
        (state.screen.0 - 18.).clamp(376., 920.),
        (state.screen.1 - 18.).clamp(475., 690.),
    );
    view::frame(ui, r);
    let pad = 18.;
    let left = r.x + pad;
    let width = r.w - 2. * pad;
    let ink = view::TEXT;
    let dim = view::MUTED;
    let info = font(12);
    let title = info.bold();
    let footer = r.bottom() - 51.;
    let whole = Rect::new(left, r.y + 85., width, r.h - 187.);
    if form.working.is_some() {
        view::analyzing(
            ui,
            form,
            r,
            whole,
            state.cables.borrow().animations(),
            crate::workspace_visibility::shown(SCAN_VISIBILITY),
        );
        return;
    }
    if crate::workspace_visibility::shown(crate::mix_prep::VISIBILITY) {
        view::button(ui, Rect::new(r.right() - 150., r.y + 43., 102., 27.),
            "Mix Prep…", Hit::MixPrep, false, true);
    }
    let show_options = crate::workspace_visibility::shown(OPTIONS_VISIBILITY);
    let compact = width < 655.;
    let body = if compact {
        let options_height = if show_options { 158. } else { 78. };
        view::options(
            ui,
            form,
            Rect::new(left, whole.y, width, options_height),
            true,
            show_options,
        );
        let top = whole.y + options_height + 9.;
        Rect::new(left, top, width, whole.bottom() - top)
    } else {
        let options_width = 270.;
        let tracks_width = width - options_width - 11.;
        view::options(
            ui,
            form,
            Rect::new(left + tracks_width + 11., whole.y, options_width, whole.h),
            false,
            show_options,
        );
        Rect::new(left, whole.y, tracks_width, whole.h)
    };
    view::panel(ui, body);
    let analysis = form.analysis.as_ref();
    let needs_confirmation = form.needs_roles()
        && form.rows.iter().any(|t| {
            included(t, &form.selected, form.selection_only)
                && !t.confirmed
        });
    let scope_y = body.y + 9.;
    let narrow = body.w < 420.;
    let vocal = form.vocal_insert.is_some();
    let controls = [
        ("All inserts", Hit::Scope(false), !form.selection_only, !vocal),
        (if vocal { "Vocal insert" } else if narrow { "Selected" } else { "Selected only" },
            Hit::Scope(true), form.selection_only, !vocal && !form.selected.is_empty()),
        (if vocal { "Clip range" } else { "Whole song" }, Hit::Range(false), !form.use_range || vocal, !vocal),
        (if narrow { "Loop" } else { "Loop range" }, Hit::Range(true), form.use_range && !vocal, !vocal),
        (if narrow { "Rescan" } else { "Rescan tracks" }, Hit::Rescan, false, true),
    ];
    let gap = if narrow { 3. } else { 5. };
    let control_w = (body.w - 16. - 6. * gap) / 5.;
    let mut x = body.x + 8.;
    for (i, (label, hit, active, enabled)) in controls.into_iter().enumerate() {
        if vocal && i == 3 { continue; }
        let w = if vocal && i == 2 { control_w * 2. + gap } else { control_w };
        button(ui, Rect::new(x, scope_y, w, 25.), label, hit, active, enabled);
        x += w + if i == 1 || i == 3 || (vocal && i == 2) { 2. * gap } else { gap };
    }
    view::divider(ui, body.x + 8., body.right() - 8., body.y + 43.);
    if !form.rows.is_empty() {
        let row_height = if compact || analysis.is_some() {
            47.
        } else {
            60.
        };
        let visible = ((body.h - 79.) / row_height).floor().max(1.) as usize;
        form.visible.set(visible);
        let start = form.first.min(form.rows.len().saturating_sub(visible));
        let name_x = 47.;
        let role_w = if narrow { 81. } else { 104. };
        let role_x = body.w * (if narrow { 0.45 } else { 0.46 });
        let focus_x = role_x + role_w + 5.;
        let delta_x = focus_x + 53.;
        for (row, track) in form.rows.iter().skip(start).take(visible).enumerate() {
            let line = Rect::new(
                body.x + 8.,
                body.y + 48. + row as f32 * row_height,
                body.w - 16.,
                row_height - 1.0,
            );
            view::divider(ui, line.x, line.right(), line.bottom());
            let in_scope = in_scope(track, &form.selected, form.selection_only);
            let can_include = track.protected.is_none() && in_scope;
            let included = included(track, &form.selected, form.selection_only);
            let y = line.y + if row_height > 48. { 10. } else { 2. };
            view::checkbox(
                ui,
                Rect::new(line.x + 5., y + 5., 17., 17.),
                track.id,
                included,
                can_include,
            );
            let marker = Rect::new(line.x + 29., y + 1., 4., 26.);
            let stripe = view::track_color(start + row);
            ui.c.fill_rrect(
                marker,
                2.,
                if included {
                    stripe
                } else {
                    stripe.with_alpha(85)
                },
            );
            let label = &track.name;
            ui.c.text_clip(
                info,
                body.x + name_x,
                y + 7.,
                (role_x - name_x - 6.0).max(0.0),
                if in_scope { ink } else { dim },
                label,
            );
            button(
                ui,
                Rect::new(body.x + role_x, y + 1., role_w, 25.),
                if track.role == Role::Unknown { Role::General.label() } else { track.role.label() },
                Hit::RoleMenu(track.id),
                form.role_menu == Some(track.id),
                true,
            );
            let focused = form.focus == Some(track.id);
            button(
                ui,
                Rect::new(body.x + focus_x, y + 1., 46., 25.),
                "Focus",
                Hit::Focus(track.id),
                focused,
                track.protected.is_none() && !track.role.is_bus() && track.role != Role::Return,
            );
            let status =
                if let Some(reason) = track.protected {
                    reason.into()
                } else if !in_scope {
                    "Outside selection".into()
                } else if !included {
                    "Excluded".into()
                } else if form.needs_roles() && track.role == Role::Unknown {
                    "Automatic".into()
                } else if form.needs_roles() && !track.confirmed {
                    "Suggested".into()
                } else if let Some(analysis) = analysis {
                    if !analysis.tracks.iter().any(|t| t.id == track.id) {
                        "No audio".into()
                    } else if analysis.preview.is_none() {
                        "Ready to preview".into()
                    } else if let Some(change) = analysis
                        .proposed
                        .iter()
                        .find(|change| change.track == track.id)
                    {
                        format!("{:+.1} dB", change.delta)
                    } else if let Some(trim) = analysis.additions.iter().find(|addition| {
                        addition.track == track.id && addition.recipe.fx == Fx::Gain
                    }) {
                        let delta = trim.level_delta().unwrap_or(0.);
                        format!("ML Gain {delta:+.1} dB")
                    } else if track.role.is_bus() || track.role == Role::Return {
                        "FX only".into()
                    } else {
                        "0.0 dB".into()
                    }
                } else if track.role.is_bus() || track.role == Role::Return {
                    "FX only".into()
                } else if !form.needs_roles() {
                    "Ready".into()
                } else {
                    "Confirmed".into()
                };
            let thumb_w = body.w - delta_x - 12.;
            if analysis.is_none() && !narrow && thumb_w > 60. && included && track.confirmed {
                let shape = Rect::new(body.x + delta_x, y - 1., thumb_w, 30.);
                view::thumbnail(ui, form, shape, track.id, start + row);
                ui.hit(
                    shape,
                    crate::app::Action::Dlg(crate::dialog::DHit::Body),
                    tr("Track activity in the analysis range"),
                );
            } else if thumb_w > 76. {
                ui.c.text_clip(
                    info,
                    body.x + delta_x,
                    y + 7.,
                    thumb_w,
                    if included { ink } else { dim },
                    tr(&status),
                );
            }
            let route = if track.route.is_empty() {
                tr("No audible output").into()
            } else {
                format!("{} {}", if localization::french() { "Vers" } else { "To" }, track.route)
            };
            let detail = Rect::new(body.x + name_x, y + 27., body.w - name_x - 10., 17.);
            if let Some(analysis) = analysis.filter(|a| {
                included && form.has_effects() && a.tracks.iter().any(|t| t.id == track.id)
            }) {
                let recipes = analysis
                    .plans
                    .iter()
                    .find(|(id, _)| *id == track.id)
                    .map(|(_, recipes)| {
                        recipes
                            .iter()
                            .map(|r| r.fx.name())
                            .collect::<Vec<_>>()
                            .join(" > ")
                    })
                    .filter(|names| !names.is_empty())
                    .unwrap_or_else(|| tr("No stock effects").into());
                let fx_width = (detail.w * 0.5).min(310.);
                let fx_rect = Rect::new(detail.right() - fx_width, detail.y, fx_width, detail.h);
                button(
                    ui,
                    fx_rect,
                    &format!("{recipes} - {}", if localization::french() { "vérifier" } else { "review" }),
                    Hit::Details(track.id),
                    false,
                    true,
                );
                ui.c.text_clip(
                    font(11),
                    detail.x,
                    detail.y + 2.,
                    detail.w - fx_width - 7.,
                    dim,
                    &route,
                );
            } else {
                ui.c.text_clip(
                    font(11),
                    detail.x,
                    detail.y + 2.,
                    detail.w,
                    dim,
                    &if thumb_w <= 76. {
                        format!("{} · {route}", tr(&status))
                    } else {
                        route
                    },
                );
            }
        }
        let navigation = body.bottom() - 25.;
        button(
            ui,
            Rect::new(body.x + 9., navigation, 142., 21.),
            if narrow {
                "Confirm roles"
            } else {
                "Confirm suggested roles"
            },
            Hit::ConfirmRoles,
            false,
            needs_confirmation,
        );
        if form.rows.len() > visible {
            ui.c.text(
                info,
                body.x + 158.0,
                navigation + 4.0,
                dim,
                &format!(
                    "{}–{} {} {}",
                    start + 1,
                    (start + visible).min(form.rows.len()),
                    if localization::french() { "sur" } else { "of" },
                    form.rows.len()
                ),
            );
            button(
                ui,
                Rect::new(body.right() - 114.0, navigation, 50.0, 21.0),
                "Prev",
                Hit::Page(false),
                false,
                start > 0,
            );
            button(
                ui,
                Rect::new(body.right() - 58.0, navigation, 50.0, 21.0),
                "Next",
                Hit::Page(true),
                false,
                start + visible < form.rows.len(),
            );
        }
    } else {
        ui.c.text_center(
            title,
            Rect::new(body.x + 6.0, body.cy() - 24.0, body.w - 12.0, 22.0),
            ink,
            tr("No assigned or configured Mixer tracks found."),
        );
        ui.c.text_center(
            info,
            Rect::new(body.x + 6.0, body.cy() + 2.0, body.w - 12.0, 22.0),
            dim,
            tr("Route song sources to Mixer inserts, then rescan tracks."),
        );
    }

    let preview = form
        .analysis
        .as_ref()
        .and_then(|analysis| analysis.preview.as_ref());
    let audition_active = form.audition.is_some();
    let message = form
        .message
        .clone()
        .or_else(|| analysis.and_then(|a| a.notes.last().cloned()))
        .or_else(|| processing::existing_expansion(&state.project))
        .or_else(|| {
            preview.map(|preview| {
                let target = if preview.peak > 0.0 {
                    " · OVER 0: reduce gain before Master"
                } else if preview.peak > HEADROOM + 0.5 {
                    " · Headroom reported separately"
                } else {
                    ""
                };
                if localization::french() {
                    let target = match target {
                        "" => "",
                        " · Headroom reported separately" => " · Marge indiquée séparément",
                        _ => " · Au-dessus de 0 : réduisez le gain avant le Master",
                    };
                    format!("Plage vérifiée · Avant Master {:.1} dBTP{target} · A/B à niveau égal ≤12 s", preview.peak)
                } else {
                    format!("Range checked · Pre-Master {:.1} dBTP{target} · Matched A/B ≤12 s", preview.peak)
                }
            })
        })
        .or_else(|| {
            analysis
                .filter(|a| a.preview.is_none())
                .map(|_| tr("Choices changed - update the preview before applying.").into())
        });
    let instruction = if preview.is_some() {
        let a = analysis.unwrap();
        let gains = a
            .additions
            .iter()
            .filter(|a| a.recipe.fx == Fx::Gain)
            .count();
        let moves = a.proposed.len();
        let effects = a.additions.len() - gains;
        let rides = a.rides.len();
        if localization::french() {
            let automation = if rides == 0 { String::new() } else { format!(" · {rides} clips d’automation") };
            format!("{moves} faders ajustés · {gains} inserts ML Gain · {effects} effets{automation}")
        } else {
            let automation = if rides == 0 { String::new() } else { format!(" · {rides} automation clips") };
            format!("{moves} fader moves · {gains} ML Gain inserts · {effects} effects{automation}")
        }
    } else if ready(form) {
        let count = form
            .rows
            .iter()
            .filter(|t| included(t, &form.selected, form.selection_only))
            .count();
        let range = if vocal { tr("Clip range") } else if form.use_range { tr("Loop range") } else { tr("Whole song") };
        let summary = if localization::french() {
            if count == 1 { "1 piste incluse".into() } else { format!("{count} pistes incluses") }
        } else {
            format!("{count} {} included", if count == 1 { "track" } else { "tracks" })
        };
        let help = if needs_confirmation { tr("Mix It accepts suggestions. Unknowns use General.") }
            else { tr("Focus and buses are optional.") };
        format!("{summary} · {range} · {help}")
    } else if form.level_pass == LevelPass::Keep && !form.has_effects() {
        tr("Choose a level pass or turn on an effect category.").into()
    } else if !form.needs_roles() {
        tr("Include the stems you want to gain-stage.").into()
    } else {
        tr("Include an unlocked source that reaches Master. Buses are optional.").into()
    };
    view::divider(ui, left, left + width, footer - 8.);
    let review_width = if preview.is_some() { 164. } else { 0. };
    ui.c.text_clip(
        info,
        left,
        if analysis.is_none() && message.is_none() {
            footer + 10.
        } else {
            footer - 43.
        },
        width - review_width - if analysis.is_none() && message.is_none() { 133. } else { 0. },
        dim,
        &instruction,
    );
    if let Some(a) = analysis.filter(|_| preview.is_some()) {
        button(
            ui,
            Rect::new(r.right() - pad - 158., footer - 47., 158., 22.),
            &if localization::french() {
                format!("Vérifier à {}", quality::timestamp(a.review_at))
            } else {
                format!("Review {} in range", quality::timestamp(a.review_at))
            },
            Hit::ReviewMoment,
            false,
            true,
        );
    }
    if let Some(message) = message {
        let message = localization::diagnostic(&message);
        ui.c.text_clip(info, left, footer - 23., width, dim, &message);
        ui.hit(
            Rect::new(left, footer - 24., width, 20.),
            crate::app::Action::Dlg(crate::dialog::DHit::Body),
            message.into_owned(),
        );
    }
    if analysis.is_none() {
        let (label, hit) = next_step(form);
        button(
            ui,
            Rect::new(r.right() - pad - 125., footer, 125., 34.),
            label,
            hit,
            true,
            true,
        );
    } else {
        let has_moves = form.analysis.as_ref().is_some_and(|analysis| {
            !analysis.proposed.is_empty()
                || !analysis.additions.is_empty()
                || !analysis.rides.is_empty()
        });
        let (first, target) = next_step(form);
        let small = ((width - 215.0) / 3.0).clamp(48.0, 69.0);
        button(
            ui,
            Rect::new(left, footer, 116.0, 29.0),
            first,
            target,
            preview.is_none(),
            true,
        );
        button(
            ui,
            Rect::new(left + 122.0, footer, small, 29.0),
            "Before",
            Hit::Listen(false),
            form.audition == Some(false),
            preview.is_some(),
        );
        button(
            ui,
            Rect::new(left + 126.0 + small, footer, small, 29.0),
            "After",
            Hit::Listen(true),
            form.audition == Some(true),
            preview.is_some(),
        );
        button(
            ui,
            Rect::new(left + 130.0 + 2.0 * small, footer, small - 10.0, 29.0),
            "Stop",
            Hit::Stop,
            false,
            audition_active,
        );
        button(
            ui,
            Rect::new(r.right() - 92.0, footer, 76.0, 29.0),
            if preview.is_some() && !has_moves {
                "Done"
            } else if analysis.is_some_and(|a| a.additions.is_empty() && !a.proposed.is_empty()) {
                "Apply levels"
            } else {
                "Apply"
            },
            Hit::Apply,
            true,
            preview.is_some(),
        );
    }

    if let Some(id) = form.details {
        if let Some(analysis) = &form.analysis {
            if let Some(track) = form.rows.iter().find(|t| t.id == id) {
                let panel = whole;
                ui.hit(
                    panel,
                    crate::app::Action::Dlg(crate::dialog::DHit::Body),
                    "",
                );
                view::panel(ui, panel);
                ui.c.text_clip(
                    title,
                    panel.x + 10.,
                    panel.y + 8.,
                    panel.w - 105.,
                    ink,
                    &match analysis
                        .preview
                        .as_ref()
                        .and_then(|preview| preview.tracks.get(&id))
                    {
                        Some(change) => format!(
                            "{} · {} {:+.1} LU · {} {:.1} → {:.1} dBTP",
                            track.name, tr("Active"), change.active_change, tr("Peak"), change.before_peak, change.after_peak
                        ),
                        None => format!(
                            "{}   ·   {}   ·   {}",
                            track.name,
                            tr(track.role.label()),
                            tr("Stock effects")
                        ),
                    },
                );
                button(
                    ui,
                    Rect::new(panel.right() - 85., panel.y + 4., 77., 23.),
                    "Back",
                    Hit::Details(id),
                    false,
                    true,
                );
                let rows = Fx::ALL.len().div_ceil(2);
                let row_h = (panel.h - 55.) / rows as f32;
                let col_w = (panel.w - 18.) / 2.;
                let proposed = analysis
                    .plans
                    .iter()
                    .find(|(t, _)| *t == id)
                    .map(|(_, r)| r.as_slice())
                    .unwrap_or(&[]);
                let existing = state.project.mixer.iter().find(|t| t.index == id);
                for (i, fx) in Fx::ALL.into_iter().enumerate() {
                    let x = panel.x + 7. + (i / rows) as f32 * (col_w + 4.);
                    let y = panel.y + 33. + (i % rows) as f32 * row_h;
                    let chosen = proposed.iter().find(|r| r.fx == fx);
                    let reason = chosen.map(|r| r.reason.clone()).unwrap_or_else(|| {
                        analysis
                            .rejected
                            .get(&(id, fx))
                            .cloned()
                            .unwrap_or_else(|| {
                                processing::skipped_reason(form, &state.project, track, fx)
                            })
                    });
                    let already = existing.is_some_and(|m| {
                        m.slots
                            .iter()
                            .flatten()
                            .any(|s| crate::project_plugins::slot_title(s) == fx.name())
                    });
                    let label = format!(
                        "{} {}",
                        if already {
                            tr("Kept")
                        } else if chosen.is_some() {
                            tr("On")
                        } else {
                            "+"
                        },
                        fx.name()
                    );
                    let enabled = fx != Fx::Tesla
                        && !already
                        && fx.enabled(form)
                        && processing_eligible(track, &form.selected, form.selection_only)
                        && existing.is_some_and(|m| {
                            m.slots_enabled || m.slots.iter().all(Option::is_none)
                        });
                    button(
                        ui,
                        Rect::new(x, y, col_w, row_h.min(22.)),
                        &label,
                        Hit::ToggleFx(id, fx),
                        chosen.is_some(),
                        enabled,
                    );
                    if enabled {
                        ui.hit(
                            Rect::new(x, y, col_w, row_h.min(22.)),
                            crate::app::Action::Dlg(crate::dialog::DHit::MixAssistant(
                                Hit::ToggleFx(id, fx),
                            )),
                            tr(&reason).to_owned(),
                        );
                    }
                    if row_h >= 36. {
                        ui.c.text_clip(
                            font(10),
                            x + 3.,
                            y + 24.,
                            col_w - 6.,
                            dim,
                            if already {
                                tr("Existing settings preserved")
                            } else {
                                tr(&reason)
                            },
                        );
                    }
                }
                ui.c.text_clip(font(11),panel.x+9.,panel.bottom()-17.,panel.w-18.,dim,tr("Click to include/exclude. Role changes restore suggestions. Tesla is a manual editor."));
            }
        }
    }

    if let Some(id) = form.role_menu {
        let height = Role::ALL.len().div_ceil(3) as f32 * 25. + 13.;
        let menu = Rect::new(r.cx() - 181.0, r.cy() - height / 2., 362.0, height);
        ui.hit(menu, crate::app::Action::Dlg(crate::dialog::DHit::Body), "");
        ui.c.fill_rrect(menu.outset(2.0), 6.0, ui.t.s(0x141617));
        view::panel(ui, menu);
        let current = form.rows.iter().find(|track| track.id == id);
        for (i, role) in Role::ALL.into_iter().enumerate() {
            let x = menu.x + 7.0 + (i % 3) as f32 * 116.0;
            let y = menu.y + 7.0 + (i / 3) as f32 * 25.0;
            button(
                ui,
                Rect::new(x, y, 112.0, 22.0),
                role.label(),
                Hit::SetRole(id, role),
                current.is_some_and(|track| track.role == role),
                true,
            );
        }
    }
    if form.genre_menu {
        let menu = Rect::new(left + 4., r.cy() - 120., width - 8., 240.);
        ui.hit(
            menu,
            crate::app::Action::Dlg(crate::dialog::DHit::Body),
            tr("Choose a mix starting point"),
        );
        ui.c.fill_rrect(menu.outset(2.), 6., ui.t.s(0x141617));
        view::panel(ui, menu);
        ui.c.text(
            title,
            menu.x + 10.,
            menu.y + 9.,
            ink,
            tr("Genre - choose a starting point"),
        );
        let cell = (menu.w - 24.) / 2.;
        for (i, genre) in Genre::ALL.into_iter().enumerate() {
            let b = Rect::new(
                menu.x + 8. + (i % 2) as f32 * (cell + 8.),
                menu.y + 33. + (i / 2) as f32 * 29.,
                cell,
                25.,
            );
            button(
                ui,
                b,
                genre.label(),
                Hit::SetGenre(genre),
                form.genre == genre,
                true,
            );
            ui.hit(
                b,
                crate::app::Action::Dlg(crate::dialog::DHit::MixAssistant(Hit::SetGenre(genre))),
                tr(genre.description()),
            );
        }
        button(
            ui,
            Rect::new(menu.right() - 82., menu.bottom() - 29., 74., 23.),
            "Cancel",
            Hit::GenreMenu,
            false,
            true,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use os_model::{Arrangement, Clip, ClipSource, InitControl, target};
    use std::{
        path::PathBuf,
        time::{Duration, Instant},
    };

    fn song() -> (Project, Vec<(String, Arc<Sample>)>) {
        let mut project = crate::app::test_project();
        project.tempo = Some(120.0);
        let mut samples = Vec::new();
        let mut clips = Vec::new();
        for (i, (name, frequency, amplitude)) in [
            ("Kick 909", 65.0, 0.46),
            ("Snare", 200.0, 0.21),
            ("Bass", 85.0, 0.76),
            ("Lead Vocal", 397.0, 0.13),
            ("Keys", 650.0, 0.31),
        ]
        .into_iter()
        .enumerate()
        {
            let n = i as u16;
            let path = format!("mix-assistant-{i}.wav");
            let sound: Vec<f32> = (0..96_000)
                .map(|frame| {
                    (frame as f32 * std::f32::consts::TAU * frequency / 48_000.0).sin() * amplitude
                })
                .collect();
            samples.push((
                path.clone(),
                Arc::new(Sample {
                    rate: 48_000,
                    right: sound.clone(),
                    left: sound,
                }),
            ));
            let channel = &mut project.channels[i];
            channel.kind = os_model::ChannelKind::AudioClip;
            channel.sound.sampler_flags = Some(os_model::ChannelSound::AUDIO_CLIP_FLAGS);
            channel.sample_path = Some(path);
            channel.volume = 1.0;
            project.mixer[i + 1].name = Some(name.into());
            // Bass enters half a second later, so the short initial selection must exclude it.
            let position = if n == 2 { 96 } else { 0 };
            clips.push(Clip::new(
                position,
                384 - position,
                n,
                ClipSource::Channel(n),
            ));
        }
        project.mixer[1].routes = vec![6];
        project.mixer[2].routes = vec![6];
        project.mixer[6].name = Some("Drum Bus".into());
        project.mixer[5].edit_locked = true;
        project.mixer[7].name = Some("Empty insert".into());
        project.arrangements = vec![Arrangement {
            clips,
            ..Default::default()
        }];
        (project, samples)
    }

    fn engine(project: &Project, samples: &[(String, Arc<Sample>)]) -> Engine {
        engine_at(project, samples, 48_000)
    }

    fn engine_at(project: &Project, samples: &[(String, Arc<Sample>)], rate: u32) -> Engine {
        let mut library = os_engine::SampleLibrary::new(None);
        for (path, sample) in samples {
            library.insert_buffer(path.clone(), sample.clone());
        }
        Engine::new(project, &mut library, rate, os_engine::PlayMode::Song)
    }

    fn capture_project(
        project: &Project,
        samples: &[(String, Arc<Sample>)],
        span: Option<(u64, u64)>,
        tracks: Vec<usize>,
    ) -> Render {
        render(
            engine(project, samples),
            48_000,
            RenderRequest {
                report_levels: false,
                span,
                tracks,
                excerpt_at: None,
                effects: Vec::new(),
                wave: None,
            },
            || false,
            |_| {},
        )
        .unwrap()
    }

    #[test]
    fn auto_vocal_opens_mix_assistant_for_the_dedicated_insert_and_clip_span() {
        let (project, _) = song();
        let mut app = App::new(None);
        *app.state.project = project;
        let index = 3;
        let clip = crate::playlist::clips(&app.state)[index].clone();
        let channel = app.state.project.channels[index].index;
        let insert = app.state.project.channels[index].mixer_track;
        assert_ne!(insert, 0);
        assert!(auto_vocal_available(&app.state, index));
        open_auto_vocal(&mut app, index).unwrap();
        finish_scan(&mut app);
        let scope = form(&mut app).unwrap();
        assert_eq!(scope.selected, [insert]);
        assert_eq!(scope.focus, Some(insert));
        assert_eq!(scope.span(), Some((u64::from(clip.position), u64::from(clip.end()))));
        assert!(scope.rides_enabled && scope.selection_only);
        assert_eq!(scope.rows.iter().find(|row| row.id == insert).unwrap().role, Role::LeadVocal);
        assert!(scope.rows.iter().filter(|row| included(row, &scope.selected, scope.selection_only)).all(|row| row.id == insert));
        app.state.project.channels.iter_mut().find(|ch| ch.index != channel).unwrap().mixer_track = insert;
        assert!(!auto_vocal_available(&app.state, index));
    }

    #[test]
    fn mix_assistant_french_uses_profile_language_in_setup_and_analysis() {
        use crate::{app::Action, dialog::DHit, prefs};
        let (project, _) = song();
        let mut app = App::new(None);
        *app.state.project = project;
        let original = app.state.project.clone();
        let mut canvas = os_ui::Canvas::new(920, 690, 1.0).unwrap();
        prefs::set_choice(&prefs::INTERFACE_LANGUAGE, 1);
        open(&mut app);
        process(&mut app);
        app.act(Action::Dlg(DHit::MixAssistant(Hit::ConfirmRoles)));
        let expect_hint = |app: &App, hit, expected| {
            assert!(app.hits.iter().any(|h| h.action == Action::Dlg(DHit::MixAssistant(hit)) && h.hint == expected),
                "{hit:?}: {expected}");
        };
        app.paint(&mut canvas, None);
        expect_hint(&app, Hit::Analyze, "Mixer");
        expect_hint(&app, Hit::Scope(false), "Tous les inserts");
        app.act(Action::Dlg(DHit::MixAssistant(Hit::GenreMenu)));
        app.paint(&mut canvas, None);
        expect_hint(&app, Hit::SetGenre(Genre::Classical), "Correction minimale pour préserver les contrastes de l’orchestre");
        let body = &mut app.state.dialogs.last_mut().unwrap().body;
        if let Body::MixAssistant(form) = body {
            form.working = Some(("Analyzing Mixer audio", 0.4));
        }
        app.paint(&mut canvas, None);
        expect_hint(&app, Hit::Close, "Annuler");
        assert_eq!(tr("Analyzing Mixer audio"), "Analyse du signal du mixeur");
        assert_eq!(
            localization::diagnostic("Verified 2 editable automation clips in the selected range."),
            "2 clips d’automation modifiables ont été vérifiés sur la plage sélectionnée."
        );
        assert!(localization::diagnostic("ML Gain changed the level feeding a send. Checking levels with the existing effects.")
            .contains("Vérification des niveaux avec les effets existants."));
        prefs::set_choice(&prefs::INTERFACE_LANGUAGE, 0);
        app.paint(&mut canvas, None);
        expect_hint(&app, Hit::Close, "Cancel");
        assert_eq!(tr("Analyzing Mixer audio"), "Analyzing Mixer audio");
        assert_eq!(app.state.project, original);
    }

    #[test]
    fn mix_assistant_visual_layout_keeps_setup_actions_and_live_waveforms() {
        use crate::{app::Action, dialog::DHit};
        let (mut project, mut samples) = song();
        project.arrangements[0].clips.truncate(4);
        for (index, name) in ["Kick", "Bass", "Lead Vocal", "Guitars"]
            .into_iter()
            .enumerate()
        {
            project.mixer[index + 1].name = Some(name.into());
            project.mixer[index + 1].routes = vec![0];
        }

        let mut app = App::new(None);
        *app.state.project = project.clone();
        app.state.selected_mixer = 3;
        app.state.mixer.sel = vec![1, 3];
        for (i, (path, sample)) in samples.iter_mut().take(4).enumerate() {
            let sample = Arc::make_mut(sample);
            for (n, (l, r)) in sample.left.iter_mut().zip(&mut sample.right).enumerate() {
                let t = n as f32 / 48_000.;
                let beat = (t * (4.0 + i as f32 * 1.3)).fract();
                let modulator = match i {
                    0 => (-8. * beat).exp(),
                    1 => (0.70 + 0.28 * (t * 18.).sin()) * (0.9 - 0.24 * beat),
                    2 => 0.1 + 0.89 * (t * 5.3).sin().abs().powi(3) * (1. - 0.6 * beat),
                    _ => 0.23 + 0.6 * (1. - beat) * (0.9 + 0.1 * (t * 35.).sin()),
                };
                *l *= modulator;
                *r *= modulator;
            }
            let peaks = sample
                .left
                .chunks(128)
                .map(|chunk| {
                    chunk
                        .iter()
                        .fold((0_f32, 0_f32), |(lo, hi), &v| (lo.min(v), hi.max(v)))
                })
                .collect();
            app.state.playlist.waves.borrow_mut().insert(
                path.clone(),
                Some(std::rc::Rc::new(crate::playlist::Wave::with_peaks(sample.rate, sample.left.len(), 128, 1.0, peaks))),
            );
        }
        open(&mut app);
        process(&mut app);
        let action = |hit| Action::Dlg(DHit::MixAssistant(hit));
        app.act(action(Hit::ConfirmRoles));
        for (id, role) in [
            (1, Role::Kick),
            (2, Role::Bass),
            (3, Role::LeadVocal),
            (4, Role::ElectricGuitar),
        ] {
            app.act(action(Hit::SetRole(id, role)));
        }
        app.act(action(Hit::Focus(3)));
        let screenshots = std::env::var_os("MIX_ASSISTANT_SCREENSHOTS");
        let output = screenshots.as_ref().map(PathBuf::from);
        for (width, height, scale) in [
            (1280, 900, 1.),
            (960, 740, 1.25),
            (590, 530, 1.5),
            (405, 500, 1.),
        ] {
            let mut canvas = os_ui::Canvas::new(
                (width as f32 * scale) as u32,
                (height as f32 * scale) as u32,
                scale,
            )
            .unwrap();
            app.paint(&mut canvas, None);
            let bounds = |hit| {
                app.hits
                    .iter()
                    .find(|h| h.action == action(hit))
                    .expect("available control")
                    .rect
            };
            let genre = bounds(Hit::GenreMenu);
            let focus = bounds(Hit::Focus(1));
            let mix = bounds(Hit::Analyze);
            assert!(genre.right() <= width as f32 && mix.bottom() <= height as f32);
            assert!(bounds(Hit::Rides).right() <= width as f32);
            assert!(focus.bottom() < mix.y && !genre.contains(focus.cx(), focus.cy()));
            if let Some(out) = output.as_ref() {
                canvas
                    .pixmap
                    .save_png(out.join(format!("setup-{width}.png")))
                    .unwrap();
            }
        }

        // Verify the displayed waves are captured from the selected Mixer tracks,
        // and that adding a visual observer leaves the actual render unchanged.
        let wave = view::Wave::new([1, 2, 3, 4].into_iter());
        let request = |wave| RenderRequest {
            report_levels: false,
            span: None,
            tracks: vec![1, 2, 3, 4],
            excerpt_at: None,
            effects: vec![],
            wave,
        };
        let baseline = render(
            engine(&project, &samples),
            48_000,
            request(None),
            || false,
            |_| {},
        )
        .unwrap();
        let observed = render(
            engine(&project, &samples),
            48_000,
            request(Some(wave.clone())),
            || false,
            |_| {},
        )
        .unwrap();
        assert_eq!(baseline.excerpt, observed.excerpt);
        assert_eq!(baseline.peak, observed.peak);
        assert_eq!(wave.lock().unwrap().populated_lanes(), 4);
        let assistant = form(&mut app).unwrap();
        assistant.wave = Some(wave);
        assistant.wave_progress = 1.;
        assistant.sweep = 0.64;
        assistant.working = Some(("Checking peaks across the full analysis range", 0.64));
        let mut canvas = os_ui::Canvas::new(1280, 900, 1.).unwrap();
        app.paint(&mut canvas, None);
        assert!(app.hits.iter().any(|h| h.action == action(Hit::Close)));
        assert!(!app.hits.iter().any(|h| h.action == action(Hit::Analyze)));
        if let Some(out) = output.as_ref() {
            canvas
                .pixmap
                .save_png(out.join("analyzing-64.png"))
                .unwrap();
        }
        app.state.cables.borrow_mut().animate(false);
        app.paint(&mut canvas, None);
        if let Some(out) = output.as_ref() {
            canvas
                .pixmap
                .save_png(out.join("analyzing-animations-off.png"))
                .unwrap();
        }
        app.act(action(Hit::Close));
        assert!(!is_open(&app));
        assert_eq!(app.state.project, project);
    }

    #[test]
    fn mcp_measures_selected_track_and_silent_insert() {
        let (project, samples) = song();
        let measured = render(
            engine(&project, &samples),
            48000,
            RenderRequest {
                report_levels: true,
                span: Some((0, 384)),
                tracks: vec![1, 7],
                excerpt_at: None,
                effects: vec![],
                wave: None,
            },
            || false,
            |_| {},
        )
        .unwrap();
        let tracks = measured.meter_report.as_array().unwrap();
        assert_eq!(tracks[0]["track"], 0);
        assert!(tracks[0]["integrated_lufs"].is_number());
        assert!(tracks[1]["true_peak_dbtp"].is_number());
        assert_eq!(tracks[2]["silent"], true);
        assert!(tracks[2]["integrated_lufs"].is_null());
    }

    #[test]
    fn mix_assistant_reference_pack_renders_bounded_corrections_on_sources_and_bus() {
        use reference::{Kind, Library, Pack};
        let (mut project, mut samples) = song();
        project.mixer[5].edit_locked = false;
        project.mixer[5].name = Some("Acoustic Guitar".into());
        project.channels[3].name = Some("Lead vocal".into());
        for (i, (_, sample)) in samples.iter_mut().enumerate() {
            project.channels[i].volume = 0.78125;
            let frequencies: [f32; 3] = match i {
                0 => [90., 650., 1600.],
                1 => [250., 650., 1600.],
                2 => [100., 250., 1600.],
                _ => [250., 650., 1600.],
            };
            let wave: Vec<_> = (0..96_000)
                .map(|frame| {
                    let t = frame as f32 / 48_000.;
                    let phase = i as f32 * 0.23;
                    let envelope = if i == 3 && frame % 48_000 >= 32_000 {
                        1.7
                    } else {
                        1.
                    };
                    frequencies
                        .into_iter()
                        .zip([0.025, 0.034, 0.083])
                        .map(|(hz, gain)| gain * (t * hz * std::f32::consts::TAU + phase).sin())
                        .sum::<f32>()
                        * envelope
                })
                .collect();
            *sample = Arc::new(Sample {
                rate: 48_000,
                left: wave.clone(),
                right: wave,
            });
        }
        let baseline = capture_project(&project, &samples, None, vec![1, 2, 3, 4, 5, 6]);
        let mut app = App::new(None);
        app.plugins.effects = crate::plugins::builtin_effects();
        app.state.session.project = crate::locked::Locked::new(project.clone());
        open(&mut app);
        process(&mut app);
        let f = form(&mut app).unwrap();
        f.genre = Genre::Balanced;
        f.strength = 70;
        let fixture = serde_json::json!({
            "tonal": {"centre": [-10., -10., -10., -13., -16., -22.], "upper": [-9., -9., -9., -12., -15., -21.]},
            "dynamics": {"ratio": 2.8, "attack_ms": 12., "release_ms": 140.}
        });
        let data = serde_json::json!({"profiles": {
            "kick": fixture, "snare": fixture, "bass": fixture, "vocals": fixture,
            "acoustic_guitar": fixture, "drum_bus": fixture
        }});
        let file = serde_json::to_vec(&data).unwrap();
        let invalid = String::from_utf8(file.clone())
            .unwrap()
            .replace("2.8", "0.8");
        assert!(Pack::parse(invalid.as_bytes()).is_err());
        let mut tracks = f.rows.clone();
        tracks.retain(|t| t.id <= 6);
        for track in &mut tracks {
            track.confirmed = true;
            track.include = true;
            track.level = baseline.levels[&track.id].clone();
        }
        assert_eq!(f.references.count(), 27);
        let kinds = [
            Kind::Kick,
            Kind::Snare,
            Kind::Bass,
            Kind::Vocals,
            Kind::AcousticGuitar,
            Kind::DrumBus,
        ];
        for (track, kind) in tracks.iter().zip(kinds) {
            let (selected, profile) = f.references.get(track, &project).unwrap();
            assert_eq!(kind, selected);
            assert!(profile.dynamics.is_some());
        }
        let default_choices: Vec<_> = tracks
            .iter()
            .flat_map(|track| processing::choices(f, &project, track))
            .collect();
        assert!(
            default_choices
                .iter()
                .any(|recipe| recipe.fx == Fx::Eq && recipe.reason.contains("reference:"))
        );
        assert!(
            default_choices
                .iter()
                .any(|recipe| recipe.fx == Fx::Compressor
                    && recipe.reason.contains("Vocals timing reference"))
        );
        f.references = Library::Absent;
        let bypass = tracks
            .iter()
            .map(|t| (t.id, processing::choices(f, &project, t)))
            .collect::<Vec<_>>();
        assert!(
            bypass
                .iter()
                .flat_map(|(_, effects)| effects)
                .all(|r| !r.reason.contains("reference"))
        );
        f.references = Library::Loaded(Pack::parse(&file).unwrap());
        let plans: Vec<_> = tracks
            .iter()
            .zip(kinds)
            .map(|(t, kind)| {
                assert_eq!(f.references.get(t, &project).unwrap().0, kind);
                let recipes = processing::choices(f, &project, t);
                assert!(
                    recipes
                        .iter()
                        .any(|r| r.fx == Fx::Eq && r.reason.contains("reference:")),
                    "{}",
                    t.name
                );
                assert!(
                    recipes
                        .iter()
                        .flat_map(|r| &r.values)
                        .filter(|(name, _)| *name == "Band 3 level")
                        .all(|(_, gain)| (-1.12..0.0).contains(gain))
                );
                (t.id, recipes)
            })
            .collect();
        let vocal = plans[3].1.iter().find(|r| r.fx == Fx::Compressor).unwrap();
        assert!(vocal.reason.contains("Vocals timing reference"));
        assert!(
            vocal
                .values
                .iter()
                .any(|(name, value)| *name == "Comp ratio" && *value > 0.)
        );
        // Keep the bus test to EQ here so parallel source and bus processing are
        // verified independently of the existing dynamics stacking guard.
        let additions = processing::prepare(&mut app, plans, &project, 48000).unwrap();
        let processed = processing::with_processing(&project, &additions);
        let after = render(
            engine(&processed, &samples),
            48000,
            RenderRequest {
                report_levels: false,
                span: None,
                tracks: vec![1, 2, 3, 4, 5, 6],
                excerpt_at: None,
                effects: preview_effects(&additions),
                wave: None,
            },
            || false,
            |_| {},
        )
        .unwrap();
        assert!(quality::validate(&baseline, &after, &tracks).is_empty());
        for id in [1, 2, 3, 4, 5, 6] {
            assert!(
                after.levels[&id].rms(0.5) < baseline.levels[&id].rms(0.5) - 0.1,
                "Expected measured attenuation on track {id}"
            );
        }
    }

    #[test]
    fn mix_assistant_audio_roles_range_and_headroom() {
        let (mut project, samples) = song();
        let run = capture_project(&project, &samples, None, vec![1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(
            run.levels.keys().copied().collect::<Vec<_>>(),
            [1, 2, 3, 4, 5, 6]
        );
        assert!(run.levels[&3].low_fraction > 0.65);
        assert!(run.levels[&4].typical < run.levels[&3].typical);
        let selected = capture_project(&project, &samples, Some((0, 72)), vec![1, 3]);
        assert!(selected.levels.contains_key(&1));
        assert!(!selected.levels.contains_key(&3));
        let late = capture_project(&project, &samples, Some((120, 168)), vec![1, 3]);
        assert!(late.levels.contains_key(&1) && late.levels.contains_key(&3));
        let references = capture_project(&project, &samples, None, vec![1, 3, 6]);
        assert!(references.peak.is_finite() && references.excerpt.len() == run.excerpt.len());
        project.mixer[0].volume = Some(0.4);
        let quieter = capture_project(&project, &samples, None, Vec::new());
        assert!(
            (run.peak - quieter.peak).abs() < 0.01,
            "headroom measures the pre-Master signal"
        );
        assert_ne!(
            run.excerpt, quieter.excerpt,
            "preview includes the Master controls"
        );
        let pair = compare(&run, &quieter).unwrap();
        let peak = |i: usize| {
            pair.samples[i]
                .left
                .iter()
                .fold(0.0_f32, |peak, sample| peak.max(sample.abs()))
        };
        assert!(
            (peak(0) - peak(1)).abs() < 0.01,
            "loudness matched audition"
        );
        assert!(
            render(
                engine(&project, &samples),
                48_000,
                RenderRequest {
                    report_levels: false,
                    span: None,
                    tracks: Vec::new(),
                    excerpt_at: None,
                    effects: Vec::new(),
                    wave: None,
                },
                || true,
                |_| {}
            )
            .is_err()
        );
    }

    /// A save puts an instrument in the wrapper, and its channel takes the wrapper's name. The role that the
    /// instrument's own name gives the track stays.
    #[test]
    fn mix_assistant_keeps_an_instruments_role_once_the_song_is_saved() {
        let (mut project, _) = song();
        let app = App::new(None);
        let role = |project: &Project| {
            let tracks = setup::inventory(&app.state, project);
            tracks.into_iter().find(|t| t.id == 1).unwrap().role
        };
        project.mixer[1].name = None;
        let channel = &mut project.channels[0];
        channel.kind = os_model::ChannelKind::Plugin;
        channel.name = Some("Beat".into());
        channel.sample_path = None;
        channel.plugin = Some(ml_drums::NAME.into());
        assert_eq!(role(&project), Role::Drums);
        let drums = crate::plugins::builtin().into_iter().find(|p| p.desc.id == ml_drums::ID).unwrap();
        let saved = crate::project_plugins::plugin_ref(&drums.desc, Vec::new());
        let channel = &mut project.channels[0];
        channel.plugin = Some(os_flp::wrapper::WRAPPER.into());
        channel.plugin_state = Some(os_flp::wrapper::encode(None, &saved));
        assert_eq!(role(&project), Role::Drums);
    }

    fn process(app: &mut App) {
        let start = Instant::now();
        while app.mix_assistant.busy() && start.elapsed() < Duration::from_secs(180) {
            super::tick(app);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!app.mix_assistant.busy());
    }

    #[test]
    fn assistant_scope_range_and_optional_confirmation_preserve_protections() {
        let (mut project, _) = song();
        project.playlist_loop = Some((96, 288));
        let mut app = App::new(None);
        *app.state.project = project;
        app.state.selected_mixer = 1;
        app.state.mixer.sel = vec![1];
        open(&mut app);
        process(&mut app);
        assert!(ready(form(&mut app).unwrap()));
        assert_eq!(form(&mut app).unwrap().span(), Some((96, 288)));
        command(&mut app, Hit::Range(false));
        assert!(form(&mut app).unwrap().span().is_none());
        command(&mut app, Hit::Range(true));
        assert_eq!(form(&mut app).unwrap().span(), Some((96, 288)));
        command(&mut app, Hit::Scope(true));
        command(&mut app, Hit::SetRole(1, Role::Lead));
        let f = form(&mut app).unwrap();
        mix_inputs(f).unwrap();
        assert_eq!(f.rows.iter().filter(|t| t.confirmed).count(), 1);
        assert_eq!(f.rows.iter().find(|t| t.id == 1).unwrap().role, Role::Lead);
        command(&mut app, Hit::Scope(false));
        command(&mut app, Hit::Include(2));
        let f = form(&mut app).unwrap();
        mix_inputs(f).unwrap();
        for row in &f.rows {
            assert_eq!(row.confirmed, row.include && row.protected.is_none());
        }
        assert!(!f.rows.iter().find(|t| t.id == 6).unwrap().confirmed);
    }

    #[test]
    fn mix_it_after_stem_prep_accepts_unidentified_audio_without_buses() {
        use crate::{app::Action, dialog::DHit, mix_prep, playlist as pl};
        let dir = tempfile::tempdir().unwrap();
        let mut app = App::new(None);
        *app.state.project = crate::app::default_project();
        app.state.tempo = 120.;
        app.plugins.effects = crate::plugins::builtin_effects();
        let (_, samples) = song();
        for (i, label) in ["Kick", "Track 026"].iter().enumerate() {
            let path = dir.path().join(format!("{label}.wav"));
            std::fs::write(&path, crate::export::pcm16_stereo(&samples[i].1).unwrap()).unwrap();
            pl::add_audio_clip(&mut app.state, path.to_str().unwrap(), i as u16, 0).unwrap();
        }
        let count = pl::clips(&app.state).len();
        app.state.playlist.sel = vec![count - 2, count - 1];
        pl::run(&mut app, pl::Cmd::MixPrep(count - 1));
        let until = Instant::now() + Duration::from_secs(30);
        while matches!(app.state.dialogs.last().map(|d| &d.body), Some(Body::MixPrep(_))) {
            mix_prep::poll(&mut app);
            mix_prep::command(&mut app, mix_prep::Hit::Apply);
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(5));
        }
        app.act(Action::Mix(crate::mixer::MHit::MixAssistant));
        process(&mut app);
        let f = form(&mut app).unwrap();
        assert!(!f.selection_only && f.span().is_none());
        let target = f.rows.iter().find(|row| row.include && row.role == Role::Unknown).unwrap().id;
        assert!(f.rows.iter().filter(|row| row.include).all(|row| row.downstream == [0]));
        let mut canvas = os_ui::Canvas::new(1000, 750, 1.).unwrap();
        app.paint(&mut canvas, None);
        for button in [Hit::Analyze, Hit::Range(false), Hit::Range(true)] {
            assert!(app.hits.iter().any(|e| e.action == Action::Dlg(DHit::MixAssistant(button))));
        }
        command(&mut app, Hit::Range(true));
        assert!(form(&mut app).unwrap().message.as_deref().unwrap().contains("Playlist"));
        assert!(form(&mut app).unwrap().span().is_none());
        command(&mut app, Hit::ConfirmRoles);
        app.paint(&mut canvas, None);
        let has = |h| app.hits.iter().any(|e| e.action == Action::Dlg(DHit::MixAssistant(h)));
        assert!(has(Hit::Analyze), "Mix It must be clickable with an unidentified stem");
        let row = form(&mut app).unwrap().rows.iter().find(|row| row.id == target).unwrap();
        assert!(row.confirmed && row.role == Role::General);
        command(&mut app, Hit::Analyze);
        process(&mut app);
        let f = form(&mut app).unwrap();
        let analysis = f.analysis.as_ref().unwrap_or_else(|| panic!("{:?}", f.message));
        assert!(analysis.preview.is_some(), "{:?}", f.message);
        assert!(analysis.tracks.iter().any(|row| row.id == target));
        command(&mut app, Hit::Rescan);
        process(&mut app);
        command(&mut app, Hit::Analyze);
        process(&mut app);
        let f = form(&mut app).unwrap();
        assert!(f.analysis.as_ref().is_some_and(|a| a.preview.is_some()), "{:?}", f.message);
        assert!(f.rows.iter().any(|row| row.id == target && row.confirmed && row.role == Role::General));
    }

    #[test]
    fn mix_assistant_recovers_rejected_mix_and_applies_measured_faders() {
        let (mut project, mut samples) = song();
        project.arrangements[0].clips.truncate(2);
        project.mixer[1].name = Some("Kick".into());
        project.mixer[2].name = Some("Lead Vocal".into());
        project.mixer[1].routes = vec![0];
        project.mixer[2].routes = vec![0];
        project.mixer[2].volume = Some(0.34);
        let dir = std::env::temp_dir().join(format!("mix-fallback-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (i, (name, sample)) in samples.iter_mut().enumerate() {
            let path = dir.join(format!("{i}.wav"));
            std::fs::write(&path, crate::export::pcm16_stereo(sample).unwrap()).unwrap();
            *name = path.to_string_lossy().into_owned();
            project.channels[i].sample_path = Some(name.clone());
        }
        let mut app = App::new(None);
        app.plugins.effects = crate::plugins::builtin_effects();
        *app.state.project = project.clone();
        open(&mut app);
        process(&mut app);
        command(&mut app, Hit::ConfirmRoles);
        command(&mut app, Hit::Analyze);
        process(&mut app);
        // Feed the old terminal branch a measured render with an oversized
        // Master peak. Subsequent recovery renders go through the real worker.
        let mut failed = capture_project(&project, &samples, None, vec![1, 2]);
        failed.peak = 12.;
        let f = form(&mut app).unwrap();
        let a = f.analysis.as_mut().unwrap();
        a.preview = None;
        let issues = quality::validate_proposal(&a.baseline, &failed, &a.tracks, &[], &[], None);
        assert!(issues.iter().any(|i| i.track == 0));
        finish_preview(&mut app, vec![], vec![], 7, failed, issues);
        process(&mut app);
        let a = form(&mut app).unwrap().analysis.as_ref().unwrap();
        let result = a.preview.as_ref().expect("usable A/B after peak review");
        eprintln!(
            "Recovered fader mix: {:.2} to {:.2} dBTP before Master, {} verified moves",
            a.baseline.peak,
            result.peak,
            a.proposed.len()
        );
        assert!(result.peak < a.baseline.peak);
        assert!(a.additions.is_empty());
        assert!(a.proposed.iter().any(|m| m.track == 1 && m.delta < -1.));
        let expected = with_moves(&project, &a.proposed);
        assert_eq!(app.state.project, project);
        command(&mut app, Hit::Apply);
        assert_eq!(app.state.project, expected);
        app.undo_key(false);
        assert_eq!(app.state.project, project);
        app.undo_key(true);
        assert_eq!(app.state.project, expected);
        // With effects bypassed and level edits disabled, keep the mix. Drive
        // this case entirely from the same commands as the visible dialog.
        app.state.mixer.all_fx_bypassed = true;
        open(&mut app);
        process(&mut app);
        command(&mut app, Hit::ConfirmRoles);
        command(&mut app, Hit::LevelPass(LevelPass::Keep));
        command(&mut app, Hit::Analyze);
        process(&mut app);
        let a = form(&mut app).unwrap().analysis.as_ref().unwrap();
        assert!(a.preview.is_some() && a.proposed.is_empty() && a.additions.is_empty());
        command(&mut app, Hit::Apply);
        assert!(!is_open(&app));
        assert_eq!(app.state.project, expected);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn mix_assistant_dense_passage_writes_a_verified_editable_vocal_ride() {
        let (mut project, _) = song();
        let dir = std::env::temp_dir().join(format!("context-ride-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        project.arrangements[0].clips.truncate(2);
        for (i, label) in ["Lead Vocal", "Electric Guitar"].iter().enumerate() {
            project.mixer[i + 1].routes = vec![0];
            project.mixer[i + 1].name = Some((*label).into());
            project.channels[i].volume = 0.78125;
            let clip = &mut project.arrangements[0].clips[i];
            clip.position = 0;
            clip.length = 1536;
            let samples: Vec<_> = (0..384000)
                .map(|n| {
                    let t = n as f32 / 48000.;
                    let tone =
                        (std::f32::consts::TAU * (if i == 0 { 1560. } else { 1680. }) * t).sin();
                    tone * if i == 0 {
                        0.04
                    } else if t < 4. {
                        0.018
                    } else {
                        0.21
                    }
                })
                .collect();
            let path = dir.join(format!("{i}.wav"));
            std::fs::write(
                &path,
                crate::export::pcm16_stereo(&Sample {
                    left: samples.clone(),
                    right: samples,
                    rate: 48000,
                })
                .unwrap(),
            )
            .unwrap();
            project.channels[i].sample_path = Some(path.to_string_lossy().into_owned());
        }
        let mut app = App::new(None);
        app.state.tempo = 120.;
        *app.state.project = project.clone();
        app.plugins.effects = crate::plugins::builtin_effects();
        open(&mut app);
        process(&mut app);
        command(&mut app, Hit::ConfirmRoles);
        command(&mut app, Hit::Processing);
        command(&mut app, Hit::Analyze);
        process(&mut app);
        let a = form(&mut app).unwrap().analysis.as_ref().unwrap();
        assert!(a.preview.is_some());
        assert!(
            a.rides.iter().any(|r| r.track == 1),
            "dense chorus needs a vocal ride; notes {:?}",
            a.notes
        );
        assert_eq!(app.state.project, project);
        command(&mut app, Hit::Apply);
        let applied = app.state.project.clone();
        let ride = applied.automations.last().unwrap();
        let amp = |v: f64| db(fader_gain(v));
        let start = amp(ride.points[0].value);
        assert!((amp(ride.value_at(2.).unwrap()) - start).abs() < 0.2);
        let lift = amp(ride.value_at(12.).unwrap()) - start;
        assert!(lift > 0.6 && lift <= 3.01, "dense phrase {lift:.2} dB");
        assert!((amp(ride.points.last().unwrap().value) - start).abs() < 0.02);
        let bytes = os_flp::project::create(&applied)
            .unwrap()
            .to_bytes()
            .unwrap();
        let reopened = os_flp::project::load(&os_flp::FlpFile::parse(&bytes).unwrap()).unwrap();
        let again = reopened.automation(ride.channel).unwrap();
        assert!(
            (amp(again.value_at(12.).unwrap()) - amp(ride.value_at(12.).unwrap())).abs() < 0.01
        );
        println!(
            "Vocal ride: sparse change <0.2 dB, dense change {lift:.2} dB; automation reopened."
        );
        app.undo_key(false);
        assert_eq!(app.state.project, project);
        app.undo_key(true);
        assert_eq!(app.state.project, applied);
    }

    #[test]
    fn mix_assistant_preserves_bass_between_verified_kick_cuts() {
        let (mut project, _) = song();
        let dir = std::env::temp_dir().join("mix-verified-low-end");
        std::fs::create_dir_all(&dir).unwrap();
        project.arrangements[0].clips.truncate(2);
        for (i, role) in ["Kick", "Bass"].iter().enumerate() {
            project.mixer[i + 1].routes = vec![0];
            project.mixer[i + 1].name = Some((*role).into());
            let clip = &mut project.arrangements[0].clips[i];
            clip.position = 0;
            clip.length = 1536;
            let wave: Vec<_> = (0..384000)
                .map(|n| {
                    let t = n as f32 / 48000.;
                    let v = (std::f32::consts::TAU * (if i == 0 { 80. } else { 89. }) * t).sin();
                    v * if i == 1 {
                        0.23
                    } else if t % 0.5 < 0.12 {
                        0.21
                    } else {
                        0.
                    }
                })
                .collect();
            let path = dir.join(format!("{i}.wav"));
            std::fs::write(
                &path,
                crate::export::pcm16_stereo(&Sample {
                    left: wave.clone(),
                    right: wave,
                    rate: 48000,
                })
                .unwrap(),
            )
            .unwrap();
            project.channels[i].sample_path = Some(path.to_string_lossy().into_owned());
        }
        let mut app = App::new(None);
        *app.state.project = project.clone();
        app.state.tempo = 120.;
        app.plugins.effects = crate::plugins::builtin_effects();
        open(&mut app);
        process(&mut app);
        command(&mut app, Hit::ConfirmRoles);
        command(&mut app, Hit::Strength(100));
        command(&mut app, Hit::LevelPass(LevelPass::Keep));
        command(&mut app, Hit::Analyze);
        process(&mut app);
        let a = form(&mut app).unwrap().analysis.as_ref().unwrap();
        assert!(
            a.rides.iter().any(|r| r.track == 2),
            "kick should release the bass band between hits; {:?}",
            a.notes
        );
        command(&mut app, Hit::Apply);
        let ride = app.state.project.automations.last().unwrap();
        let during = processing::EQ_SPAN * (ride.value_at(4.10).unwrap() - 0.5);
        let between = processing::EQ_SPAN * (ride.value_at(4.7).unwrap() - 0.5);
        assert!(
            during < -1. && between.abs() < 0.15,
            "{during:.2} / {between:.2}"
        );
        println!("Saved bass EQ during kick {during:.2} dB, between hits {between:.2} dB.");
        app.undo_key(false);
        assert_eq!(app.state.project, project);
    }

    // Render identical real-stem projects on two revisions for a level-matched listening test.
    #[test]
    fn mix_assistant_recorded_listening_set() {
        let Some(input) = std::env::var_os("ML_MIX_LISTEN_INPUT") else {
            return;
        };
        let folder = PathBuf::from(std::env::var_os("ML_MIX_LISTEN_OUTPUT").unwrap());
        for scene in ["buried-vocal", "level-balanced", "bass-instrumental"] {
            let (mut project, _) = song();
            project.arrangements[0]
                .clips
                .truncate(if scene == "bass-instrumental" { 3 } else { 4 });
            project.mixer[1].routes = vec![0];
            project.mixer[2].routes = vec![0];
            project.mixer[2].name = Some("Electric Guitar".into());
            for (i, name) in ["kick", "guitar", "bass", "vocal"].iter().enumerate() {
                if let Some(clip) = project.arrangements[0].clips.get_mut(i) {
                    clip.position = 0;
                    clip.length = 1536;
                }
                project.channels[i].volume = 0.78125;
                project.channels[i].sample_path = Some(
                    PathBuf::from(&input)
                        .join(scene)
                        .join(format!("{name}.wav"))
                        .to_string_lossy()
                        .into_owned(),
                );
            }
            let mut app = App::new(None);
            *app.state.project = project.clone();
            app.state.tempo = 120.;
            app.plugins.effects = crate::plugins::builtin_effects();
            open(&mut app);
            process(&mut app);
            command(&mut app, Hit::ConfirmRoles);
            command(&mut app, Hit::Strength(100));
            command(&mut app, Hit::Analyze);
            process(&mut app);
            let f = form(&mut app).unwrap();
            let analysis = f.analysis.as_ref().unwrap();
            let pair = analysis.preview.as_ref().expect("audible preview");
            std::fs::create_dir_all(&folder).unwrap();
            for (label, sample) in ["original", "assistant"].iter().zip(&pair.samples) {
                std::fs::write(
                    folder.join(format!("{scene}-{label}.wav")),
                    crate::export::pcm16_stereo(sample).unwrap(),
                )
                .unwrap();
            }
            println!(
                "{scene} pre-Master {:.2} -> {:.2} dBTP",
                analysis.baseline.peak, pair.peak
            );
            for m in &analysis.proposed {
                println!("    insert {} fader {:+.2} dB", m.track, m.delta);
            }
            for a in &analysis.additions {
                println!("    insert {} {}", a.track, a.recipe.reason);
            }
            command(&mut app, Hit::Apply);
            let applied = app.state.project.clone();
            let bytes = os_flp::project::create(&applied)
                .unwrap()
                .to_bytes()
                .unwrap();
            let reopened = os_flp::project::load(&os_flp::FlpFile::parse(&bytes).unwrap()).unwrap();
            for automation in &applied.automations {
                let saved = reopened.automation(automation.channel).unwrap();
                assert_eq!(saved.targets, automation.targets);
                assert_eq!(saved.points.len(), automation.points.len());
            }
            std::fs::write(folder.join(format!("{scene}.lmn")), bytes).unwrap();
            if applied != project {
                app.undo_key(false);
                assert_eq!(app.state.project, project);
                app.undo_key(true);
                assert_eq!(app.state.project, applied);
            }
        }
    }

    #[test]
    fn mix_assistant_gain_staging_and_space_work_as_separate_passes() {
        let (mut project, mut samples) = song();
        project.arrangements[0].clips.truncate(1);
        project.mixer[1].name = Some("Lead Vocal".into());
        project.mixer[1].routes = vec![0];
        project.mixer[1].volume = Some(0.35);
        project.channels[0].volume = 0.78125;
        let sample = Arc::make_mut(&mut samples[0].1);
        for value in sample.left.iter_mut().chain(&mut sample.right) {
            *value *= 2.;
        }
        let path = std::env::temp_dir().join("mix-assistant-pre-fader-vocal.wav");
        std::fs::write(&path, crate::export::pcm16_stereo(sample).unwrap()).unwrap();
        project.channels[0].sample_path = Some(path.to_string_lossy().into_owned());
        let mut app = App::new(None);
        app.plugins.effects = crate::plugins::builtin_effects();
        *app.state.project = project.clone();
        open(&mut app);
        process(&mut app);
        let mut canvas = os_ui::Canvas::new(900, 640, 1.).unwrap();
        app.paint(&mut canvas, None);
        canvas
            .pixmap
            .save_png(std::env::temp_dir().join("mix-assistant-pass-options.png"))
            .unwrap();
        let staging = app
            .hits
            .iter()
            .find(|h| {
                h.action
                    == crate::app::Action::Dlg(crate::dialog::DHit::MixAssistant(Hit::LevelPass(
                        LevelPass::Stage,
                    )))
            })
            .expect("gain staging button")
            .rect;
        app.mouse_move(staging.cx(), staging.cy());
        app.mouse_down();
        app.mouse_up();
        assert_eq!(form(&mut app).unwrap().level_pass, LevelPass::Stage);
        command(&mut app, Hit::Processing);
        assert!(
            ready(form(&mut app).unwrap()),
            "gain staging requires no role confirmation"
        );
        command(&mut app, Hit::Analyze);
        process(&mut app);
        {
            let f = form(&mut app).unwrap();
            let a = f.analysis.as_ref().unwrap();
            assert!(a.preview.is_some(), "{:?}", f.message);
            assert!(a.proposed.is_empty());
            assert_eq!(a.additions.len(), 1);
            assert_eq!(a.additions[0].recipe.fx, Fx::Gain);
            assert!(f.staging_levels.as_ref().unwrap()[&1].true_peak > -4.);
            assert!(a.baseline.levels[&1].true_peak < -9.);
        }
        command(&mut app, Hit::Apply);
        assert_eq!(app.state.project.mixer[1].volume, project.mixer[1].volume);
        assert!(app.state.project.mixer[1].slots[0].is_some());
        history::undo(&mut app.state).unwrap();
        assert_eq!(app.state.project.mixer[1], project.mixer[1]);
        history::redo(&mut app.state).unwrap();
        assert!(app.state.project.mixer[1].slots[0].is_some());

        let mut space = App::new(None);
        space.plugins.effects = crate::plugins::builtin_effects();
        *space.state.project = project;
        open(&mut space);
        process(&mut space);
        command(&mut space, Hit::LevelPass(LevelPass::Keep));
        command(&mut space, Hit::Processing);
        command(&mut space, Hit::Space);
        command(&mut space, Hit::ConfirmRoles);
        command(&mut space, Hit::Analyze);
        process(&mut space);
        let f = form(&mut space).unwrap();
        let a = f.analysis.as_ref().unwrap();
        assert!(a.preview.is_some(), "{:?} {:?}", f.message, a.notes);
        assert!(a.proposed.is_empty());
        assert_eq!(a.additions.len(), 1);
        let reverb = &a.additions[0];
        assert_eq!(reverb.recipe.fx, Fx::Reverb);
        let p = reverb.plugin.lock().unwrap();
        for (name, value) in [("Ducking", 1.), ("Duck amount", 32.)] {
            let info = (0..p.param_count())
                .filter_map(|i| p.param_info(i))
                .find(|param| param.name == name)
                .unwrap();
            let measured = p.param_value(info.id).unwrap() * (info.max - info.min) + info.min;
            assert!((measured - value).abs() < 0.1, "{name} = {measured}");
        }
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn mix_assistant_strength_is_available_for_every_genre() {
        let (project, samples) = song();
        let levels = capture_project(&project, &samples, None, vec![1, 2, 3, 4]);
        let mut app = App::new(None);
        *app.state.project = project.clone();
        open(&mut app);
        process(&mut app);
        command(&mut app, Hit::ConfirmRoles);
        let f = form(&mut app).unwrap();
        let mut vocal = f.rows.iter().find(|t| t.id == 4).unwrap().clone();
        vocal.level = levels.levels[&4].clone();
        assert_eq!(Role::guess("SnareTop", false), Role::SnareTop);
        assert_eq!(Role::guess("SD_BOT", false), Role::SnareBottom);
        for genre in Genre::ALL {
            f.genre = genre;
            f.space = true;
            let mut wet = Vec::new();
            for strength in [40, 70, 100] {
                f.strength = strength;
                let choices = processing::choices(f, &project, &vocal);
                let reverb = choices.iter().find(|r| r.fx == Fx::Reverb).unwrap();
                wet.push(
                    reverb
                        .values
                        .iter()
                        .find(|(name, _)| *name == "Wet level")
                        .unwrap()
                        .1,
                );
            }
            assert!(
                wet.windows(2).all(|pair| pair[0] < pair[1]),
                "{genre:?}: {wet:?}"
            );
        }
    }

    #[test]
    fn mix_assistant_builds_a_four_source_mix_at_matched_loudness() {
        let (mut project, _) = song();
        project.mixer[1].routes = vec![0];
        project.mixer[2].routes = vec![0];
        project.mixer[2].name = Some("Electric guitar".into());
        project.arrangements[0].clips.truncate(4);
        let folder = std::env::var_os("MIX_ASSISTANT_TEST_OUTPUT")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("four-source");
        std::fs::create_dir_all(&folder).unwrap();
        for i in 0..4 {
            project.arrangements[0].clips[i].position = 0;
            project.arrangements[0].clips[i].length = 1536;
            project.channels[i].volume = 0.78125;
            if let Some(directory) = std::env::var_os("MIX_ASSISTANT_FOUR_STEMS") {
                let name = ["kick.wav", "guitar.wav", "bass.wav", "vocal.wav"][i];
                project.channels[i].sample_path = Some(
                    PathBuf::from(directory)
                        .join(name)
                        .canonicalize()
                        .unwrap()
                        .to_string_lossy()
                        .into_owned(),
                );
                continue;
            }
            let wave = (0..384_000)
                .map(|n| {
                    let t = n as f64 / 48000.;
                    let beat = t % 0.5;
                    let note = [1., 1., 0.841, 0.749][n / 96_000];
                    let tone = |hz: f64| (std::f64::consts::TAU * hz * t).sin();
                    (match i {
                        0 => 0.37 * (-beat * 14.).exp() * tone(76.),
                        1 => {
                            (0.19 * tone(330. * note)
                                + 0.17 * tone(1320. * note)
                                + 0.11 * tone(1980. * note))
                                * (-beat * 2.).exp()
                        }
                        2 => 0.49 * tone(82.4 * note) + 0.10 * tone(164.8 * note),
                        _ => {
                            (0.044 * tone(220. * note) + 0.027 * tone(1320. * note))
                                * (0.25 + 0.75 * tone(2.4).powi(2))
                        }
                    }) as f32
                })
                .collect::<Vec<_>>();
            let sound = Sample {
                rate: 48000,
                left: wave.clone(),
                right: wave,
            };
            let path = folder.join(format!("source-{i}.wav"));
            std::fs::write(&path, crate::export::pcm16_stereo(&sound).unwrap()).unwrap();
            project.channels[i].sample_path = Some(path.to_string_lossy().into_owned());
        }
        let mut app = App::new(None);
        *app.state.project = project.clone();
        app.state.tempo = 120.;
        app.plugins.effects = crate::plugins::builtin_effects();
        open(&mut app);
        process(&mut app);
        command(&mut app, Hit::ConfirmRoles);
        command(&mut app, Hit::Strength(100));
        command(&mut app, Hit::Analyze);
        process(&mut app);
        let f = form(&mut app).unwrap();
        let a = f.analysis.as_ref().unwrap();
        let pair = a
            .preview
            .as_ref()
            .unwrap_or_else(|| panic!("four-source mix preview: {:?}, {:?}", f.message, a.notes));
        let [before, after] = &pair.samples;
        let energy = |x: f32| f64::from(x).powi(2);
        let difference = before
            .left
            .iter()
            .zip(&after.left)
            .map(|(x, y)| energy(x - y))
            .sum::<f64>()
            / before.left.iter().map(|x| energy(*x)).sum::<f64>();
        assert!(
            a.additions
                .iter()
                .any(|p| p.track == 4 && p.measured_vocal.is_some_and(|db| db >= 6.)),
            "Aggressive must actually control the louder vocal phrases on this fixture"
        );
        let vocal_gain = pair.tracks[&4].active_change - pair.tracks[&2].active_change;
        let bass_gap = pair.tracks[&4].active_change - pair.tracks[&3].active_change;
        println!(
            "Active vocal vs guitar {vocal_gain:+.2} LU, vs bass {bass_gap:+.2} LU, matched residual {:.2} dB, pre-Master {:.2} -> {:.2}, notes {:?}",
            10. * difference.log10(),
            a.baseline.peak,
            pair.peak,
            a.notes
        );
        for m in &a.proposed {
            println!("track {} fader {:+.2} dB", m.track, m.delta);
        }
        for fx in &a.additions {
            println!(
                "track {} {} {}",
                fx.track,
                fx.recipe.fx.name(),
                fx.recipe.reason
            );
        }
        for (name, sample) in [("Before", before), ("After", after)] {
            std::fs::write(
                folder.join(format!("{name}.wav")),
                crate::export::pcm16_stereo(sample).unwrap(),
            )
            .unwrap();
        }
        if std::env::var_os("MIX_ASSISTANT_FOUR_STEMS").is_none() {
            assert!(a.additions.iter().any(|p| p.recipe.fx == Fx::Fet));
            let vocal = a.tracks.iter().find(|t| t.id == 4).unwrap();
            let opto = a
                .additions
                .iter()
                .find(|p| p.track == 4 && p.recipe.fx == Fx::Opto)
                .unwrap();
            let mut bypassed = processing::with_processing(&project, std::slice::from_ref(opto));
            bypassed.mixer[4].slot_on[opto.slot as usize] = false;
            let mut guitar = vocal.clone();
            guitar.role = Role::Music;
            assert!(
                processing::choices(f, &bypassed, &guitar)
                    .iter()
                    .all(|r| r.target_reduction.is_none()),
                "respect a bypassed compressor when changing roles"
            );
        }
        let kick = a.tracks.iter().find(|t| t.id == 1).unwrap();
        let vocal = a.tracks.iter().find(|t| t.id == 4).unwrap();
        for (track, band) in [(kick, "Band 5 level"), (vocal, "Band 7 level")] {
            let eq = a
                .additions
                .iter()
                .find(|p| p.track == track.id && p.recipe.fx == Fx::Eq)
                .unwrap();
            assert!(
                eq.recipe
                    .values
                    .iter()
                    .any(|&(param, value)| param == band && value >= 1.)
            );
        }
        let mut bright = vocal.clone();
        bright.level.high_fraction = 0.5;
        let eq = processing::choices(f, &project, &bright)
            .into_iter()
            .find(|r| r.fx == Fx::Eq)
            .unwrap();
        assert!(
            !eq.values
                .iter()
                .any(|&(name, value)| name.ends_with(" level") && value > 0.)
        );
        let mut sub_heavy = kick.clone();
        sub_heavy.level.sub_fraction = 0.6;
        assert!(
            processing::choices(f, &project, &sub_heavy)
                .iter()
                .all(|r| r.fx != Fx::Eq
                    || !r
                        .values
                        .iter()
                        .any(|&(name, value)| name == "Band 5 level" && value > 0.))
        );
        // The synthetic guitar masks the vocal. In the optional recorded
        // fixture a sparse rhythm guitar accompanies a much louder bass.
        assert!(
            bass_gap > 8.,
            "buried vocal should recover against the bass"
        );
        if std::env::var_os("MIX_ASSISTANT_FOUR_STEMS").is_none() {
            assert!(
                vocal_gain > 8.,
                "buried vocal should recover against the guitar"
            );
        }
        assert!(
            difference > 0.03,
            "matched preview should differ materially"
        );
        assert!(pair.peak < 0.);
        assert_eq!(app.state.project, project);
        command(&mut app, Hit::Apply);
        let applied = app.state.project.clone();
        for (name, song) in [("Original", &project), ("Mixed", &applied)] {
            let bytes = os_flp::project::create(song).unwrap().to_bytes().unwrap();
            let reopened = os_flp::project::load(&os_flp::FlpFile::parse(&bytes).unwrap()).unwrap();
            for id in 1..=4 {
                assert_eq!(reopened.mixer[id].slots, song.mixer[id].slots);
            }
            std::fs::write(folder.join(format!("{name}.lmn")), bytes).unwrap();
        }
        history::undo(&mut app.state).unwrap();
        assert_eq!(app.state.project, project);
        history::redo(&mut app.state).unwrap();
        assert_eq!(app.state.project, applied);
    }

    #[test]
    fn mix_assistant_genre_processes_bare_vocal_and_respects_preview_choices() {
        let saved_genre = Genre::load();
        Genre::Balanced.save();
        let (mut project, samples) = song();
        project.arrangements[0]
            .clips
            .retain(|c| c.source == ClipSource::Channel(3));
        let mut sample = (*samples[3].1).clone();
        for (i, (l, r)) in sample.left.iter_mut().zip(&mut sample.right).enumerate() {
            let envelope = if i % 48_000 >= 32_000 { 1.38 } else { 1.0 };
            *l *= envelope;
            *r *= envelope;
        }
        let folder = PathBuf::from(
            std::env::var_os("MIX_ASSISTANT_TEST_OUTPUT")
                .unwrap_or_else(|| std::env::temp_dir().into()),
        );
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join(format!("genre-vocal-{}.wav", std::process::id()));
        std::fs::write(&path, crate::export::pcm16_stereo(&sample).unwrap()).unwrap();
        project.channels[3].sample_path = Some(path.to_string_lossy().into_owned());
        project.channels[3].volume = 0.78125;
        let mut app = App::new(None);
        app.plugins.effects = crate::plugins::builtin_effects();
        app.state.session.project = crate::locked::Locked::new(project.clone());
        app.state.tempo = 120.;
        open(&mut app);
        process(&mut app);
        command(&mut app, Hit::ConfirmRoles);
        form(&mut app).unwrap().strength = 70;
        command(&mut app, Hit::SetGenre(Genre::Jazz));
        command(&mut app, Hit::Analyze);
        process(&mut app);
        {
            let f = form(&mut app).unwrap();
            let a = f.analysis.as_ref().unwrap();
            assert!(a.preview.is_some(), "{:?}", f.message);
            assert!(a.additions.iter().any(|a| a.recipe.fx == Fx::Eq));
            assert!(a.additions.iter().all(|a| a.recipe.fx == Fx::Eq));
            let vocal = a.tracks.iter().find(|t| t.id == 4).unwrap();
            let reason = processing::skipped_reason(f, &project, vocal, Fx::Compressor);
            assert!(reason.contains("RMS variation"), "{reason}");
        }
        command(&mut app, Hit::SetGenre(Genre::Pop));
        assert!(
            form(&mut app)
                .unwrap()
                .analysis
                .as_ref()
                .unwrap()
                .preview
                .is_none()
        );
        assert_eq!(
            app.state.project, project,
            "Choosing a genre never edits the song"
        );
        command(&mut app, Hit::Preview);
        process(&mut app);
        let rate = app.mix_assistant.source.as_ref().unwrap().rate;
        {
            let f = form(&mut app).unwrap();
            let a = f.analysis.as_ref().unwrap();
            assert!(a.preview.is_some(), "{:?}", f.message);
            assert!(a.notes.is_empty(), "{:?}", a.notes);
            let comp = a
                .additions
                .iter()
                .find(|p| p.track == 4 && p.recipe.fx == Fx::Compressor)
                .expect("Pop must keep measured compression on a bare, moderately varying vocal");
            assert!((comp.recipe.target_reduction.unwrap() - 2.45).abs() < 0.01);
            // This independent reference render uses 48 kHz regardless of the system output device.
            for addition in &a.additions {
                assert!(addition.plugin.lock().unwrap().activate(48_000));
            }
            // Measure the actual stock DSP, before loudness matching or fader moves. At the rate the assistant
            // started the effects at (the output device's, 44.1 kHz without one, as on a CI runner): an effect asked
            // for another rate passes the audio through until it is started again on the main thread.
            let before = render(
                engine_at(&project, &[], rate),
                rate,
                RenderRequest {
                    report_levels: false,
                    span: None,
                    tracks: vec![4],
                    excerpt_at: None,
                    effects: Vec::new(),
                    wave: None,
                },
                || false,
                |_| {},
            )
            .unwrap();
            let processed = processing::with_processing(&project, &a.additions);
            let after = render(
                engine_at(&processed, &[], rate),
                rate,
                RenderRequest {
                    report_levels: false,
                    span: None,
                    tracks: vec![4],
                    excerpt_at: None,
                    effects: preview_effects(&a.additions),
                    wave: None,
                },
                || false,
                |_| {},
            )
            .unwrap();
            let response = quality::change(&before.levels[&4], &after.levels[&4]);
            let (b, p) = (&before.levels[&4], &after.levels[&4]);
            assert!(
                response.reduction > 0.5 && response.reduction < 5.,
                "{response:?}; plugin crash contained in this process: {}; recipe {:?} ({}) mix {} slot {}; peak {} -> {}, typical {} -> {}, crest {} -> {}, windows {} / {}",
                os_host::guard::tripped(),
                comp.recipe.values,
                comp.recipe.reason,
                comp.recipe.mix,
                comp.slot,
                b.true_peak,
                p.true_peak,
                b.typical,
                p.typical,
                b.crest,
                p.crest,
                b.windows.len(),
                p.windows.len()
            );
            assert!(after.levels[&4].true_peak <= before.levels[&4].true_peak + 0.1);
        }
        form(&mut app).unwrap().strength = 40;
        command(&mut app, Hit::Preview);
        process(&mut app);
        let comp = form(&mut app)
            .unwrap()
            .analysis
            .as_ref()
            .unwrap()
            .additions
            .iter()
            .find(|a| a.recipe.fx == Fx::Compressor)
            .unwrap();
        assert!(
            (comp.recipe.target_reduction.unwrap() - 1.4).abs() < 0.01,
            "Render calibration must retain the user's strength"
        );
        form(&mut app).unwrap().processing = false;
        command(&mut app, Hit::Preview);
        process(&mut app);
        assert!(
            form(&mut app)
                .unwrap()
                .analysis
                .as_ref()
                .unwrap()
                .additions
                .is_empty()
        );
        form(&mut app).unwrap().processing = true;
        command(&mut app, Hit::Preview);
        process(&mut app);
        command(&mut app, Hit::Apply);
        assert!(!is_open(&app));
        assert!(
            app.state.project.mixer[4]
                .slots
                .iter()
                .flatten()
                .any(|s| crate::project_plugins::slot_title(s) == "ML Limiter")
        );
        history::undo(&mut app.state).unwrap();
        assert_eq!(app.state.project, project);
        open(&mut app);
        process(&mut app);
        assert_eq!(form(&mut app).unwrap().genre, Genre::Pop);
        command(&mut app, Hit::GenreMenu);
        command(&mut app, Hit::GenreMenu);
        assert_eq!(
            form(&mut app).unwrap().genre,
            Genre::Pop,
            "Cancel leaves the choice alone"
        );
        command(&mut app, Hit::Close);
        saved_genre.save();
    }

    #[test]
    fn mix_assistant_render_review_apply_history_and_protections() {
        use crate::{app::Action, dialog::DHit, mixer::MHit};
        let (mut project, samples) = song();
        let home = std::env::var_os("MIX_ASSISTANT_TEST_OUTPUT")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let folder = home.join(format!("mix-assistant-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for (i, (_, sample)) in samples.iter().enumerate() {
            let path = folder.join(format!("{i}.wav"));
            std::fs::write(&path, crate::export::pcm16_stereo(sample).unwrap()).unwrap();
            project.channels[i].sample_path = Some(path.to_string_lossy().into_owned());
        }
        project.init_controls.push(InitControl {
            head: 0,
            target: target::mixer(3, target::MIXER_VOLUME),
            value: 12_800,
        });
        let mut app = App::new(None);
        app.plugins.effects = crate::plugins::builtin_effects();
        app.state.tempo = 120.0;
        app.state.session.project = crate::locked::Locked::new(project.clone());
        app.state.selected_mixer = 2;
        app.state.mixer.sel = vec![1, 2];
        app.state.raise(crate::app::Win::Mixer);
        let mut canvas = os_ui::Canvas::new(1280, 900, 1.0).unwrap();
        app.paint(&mut canvas, None);
        let bounds = |app: &App, hit| {
            app.hits
                .iter()
                .find(|h| h.action == Action::Mix(hit))
                .map(|h| h.rect)
        };
        let attach = bounds(&app, MHit::AttachPlaylist).unwrap();
        let assistant = bounds(&app, MHit::MixAssistant).unwrap();
        assert!(assistant.x >= attach.right() && assistant.y == attach.y);
        app.act(Action::Mix(MHit::MixAssistant));
        assert!(is_open(&app));
        assert!(app.mix_assistant.busy());
        process(&mut app);
        {
            let f = form(&mut app).unwrap();
            assert!(f.analysis.is_none());
            assert!(ready(f));
            let bus = f.rows.iter().find(|track| track.id == 6).unwrap();
            assert_eq!(bus.role, Role::DrumBus);
            assert!(!bus.include);
            let kick = f.rows.iter().find(|track| track.id == 1).unwrap();
            assert!(kick.include && kick.route.contains("Drum Bus"));
        }
        assert!(form(&mut app).unwrap().rows.iter().any(|row| row.include && !row.confirmed));
        command(&mut app, Hit::ConfirmRoles);
        command(&mut app, Hit::Focus(4));
        command(&mut app, Hit::Analyze);
        process(&mut app);
        {
            let form = form(&mut app).unwrap();
            let analysis = form.analysis.as_ref().unwrap();
            assert!(analysis.preview.is_some(), "{:?}", form.message);
            let changed: Vec<_> = analysis
                .proposed
                .iter()
                .map(|change| change.track)
                .collect();
            assert!(changed.contains(&1) || changed.contains(&2), "{changed:?}");
            assert!(
                !changed.iter().any(|id| [3, 4, 5, 6, 7].contains(id)),
                "{changed:?}"
            );
            assert!(analysis.additions.iter().all(|a| a.track != 6));
        }
        assert_eq!(
            app.state.project, project,
            "analysis and preview never mutate the project"
        );
        // Exercise the original 70% manual bus recipe after checking the Full
        // pass above. This deliberately hot fixture has a locked bass and focus.
        form(&mut app).unwrap().strength = 70;
        command(&mut app, Hit::SetRole(6, Role::DrumBus));
        command(&mut app, Hit::Include(6));
        command(&mut app, Hit::ToggleFx(6, Fx::Compressor));
        command(&mut app, Hit::Preview);
        process(&mut app);
        {
            let f = form(&mut app).unwrap();
            let result = f.analysis.as_ref().unwrap();
            assert!(result.preview.is_some(), "{:?}", f.message);
            assert!(
                result
                    .additions
                    .iter()
                    .any(|a| a.track == 6 && a.recipe.fx == Fx::Compressor)
            );
            assert!(result.proposed.iter().any(|m| [1, 2].contains(&m.track)));
            assert!(
                result.proposed.iter().all(|m| m.track != 6),
                "bus faders stay fixed"
            );
        }
        app.state.project.mixer[6].edit_locked = true;
        command(&mut app, Hit::Apply);
        assert!(
            is_open(&app),
            "stale or newly locked proposals cannot be applied"
        );
        app.state.project.mixer[6].edit_locked = false;
        command(&mut app, Hit::Include(6));
        command(&mut app, Hit::Scope(true));
        command(&mut app, Hit::SetRole(2, Role::Music));
        command(&mut app, Hit::Include(1));
        command(&mut app, Hit::Character);
        command(&mut app, Hit::Preview);
        process(&mut app);
        {
            let form = form(&mut app).unwrap();
            let analysis = form.analysis.as_ref().unwrap();
            assert!(analysis.preview.is_some(), "{:?}", form.message);
            assert_eq!(
                analysis
                    .proposed
                    .iter()
                    .map(|change| change.track)
                    .collect::<Vec<_>>(),
                [2]
            );
        }
        app.paint(&mut canvas, None);
        assert!(
            app.hits
                .iter()
                .any(|hit| hit.action == Action::Dlg(DHit::MixAssistant(Hit::Apply)))
        );
        if let Ok(out) = std::env::var("MIX_ASSISTANT_SCREENSHOTS") {
            canvas.pixmap.save_png(format!("{out}/review.png")).unwrap();
            command(&mut app, Hit::Details(2));
            app.paint(&mut canvas, None);
            canvas
                .pixmap
                .save_png(format!("{out}/effects.png"))
                .unwrap();
            command(&mut app, Hit::Details(2));
            command(&mut app, Hit::GenreMenu);
            app.paint(&mut canvas, None);
            canvas.pixmap.save_png(format!("{out}/genres.png")).unwrap();
            command(&mut app, Hit::GenreMenu);
            for scale in [1.25, 1.5, 2.] {
                let mut scaled =
                    os_ui::Canvas::new((1280. * scale) as u32, (900. * scale) as u32, scale)
                        .unwrap();
                app.paint(&mut scaled, None);
                scaled
                    .pixmap
                    .save_png(format!("{out}/review-{scale}.png"))
                    .unwrap();
            }
            let design = app.design();
            app.set_design(os_theme::design::Design::Lemon, false);
            app.paint(&mut canvas, None);
            canvas
                .pixmap
                .save_png(format!("{out}/review-studio.png"))
                .unwrap();
            app.set_design(design, false);
        }
        let before = app.state.history.len();
        command(&mut app, Hit::Apply);
        assert!(!app.modal_open());
        assert_eq!(app.state.history.len(), before + 1);
        assert_ne!(app.state.project.mixer[2].volume, project.mixer[2].volume);
        assert!(
            app.state.project.mixer[2]
                .slots
                .iter()
                .flatten()
                .any(|s| crate::project_plugins::slot_title(s) == "ML Tape")
        );
        assert!(app.state.project.mixer[2].slots_enabled);
        let applied = app.state.project.clone();
        let stored = os_flp::project::create(&applied)
            .unwrap()
            .to_bytes()
            .unwrap();
        let reopened = os_flp::project::load(&os_flp::FlpFile::parse(&stored).unwrap()).unwrap();
        assert_eq!(
            reopened.mixer[2].slots, applied.mixer[2].slots,
            "Applied processors survive project save/reopen"
        );
        assert_eq!(reopened.mixer[2].slot_on, applied.mixer[2].slot_on);
        history::undo(&mut app.state).unwrap();
        assert_eq!(app.state.project, project);
        history::redo(&mut app.state).unwrap();
        assert_eq!(app.state.project, applied);
        open(&mut app);
        process(&mut app);
        command(&mut app, Hit::ConfirmRoles);
        command(&mut app, Hit::Analyze);
        command(&mut app, Hit::Close);
        process(&mut app);
        assert!(form(&mut app).unwrap().analysis.is_none());
        command(&mut app, Hit::Close);
        assert_eq!(app.state.project, applied);
        assert!(!app.modal_open());
        crate::attached_mixer::toggle(&mut app);
        app.paint(&mut canvas, None);
        let attach = bounds(&app, MHit::AttachPlaylist).unwrap();
        let assistant = bounds(&app, MHit::MixAssistant).unwrap();
        assert!(assistant.x >= attach.right() && assistant.y == attach.y);
        crate::workspace_visibility::toggle(VISIBILITY);
        app.paint(&mut canvas, None);
        assert!(bounds(&app, MHit::MixAssistant).is_none());
        assert!(
            !mixer::options_menu(&app.state, 0.0, 0.0)
                .items
                .iter()
                .any(|item| item.label == "Mix Assistant…")
        );
        assert_eq!(app.state.project, applied);
        crate::workspace_visibility::toggle(VISIBILITY);
        drop(app);
        for i in 0..samples.len() {
            std::fs::remove_file(folder.join(format!("{i}.wav"))).unwrap();
        }
        std::fs::remove_dir(folder).unwrap();
    }
    #[test]
    fn mix_assistant_labels_and_nested_bus_order() {
        let (mut project, _) = song();
        project.mixer[1].name = Some("Main Vox".into());
        project.mixer[2].name = Some("BackMid".into());
        project.mixer[6].name = Some("VocalMix".into());
        project.mixer[6].routes = vec![8];
        project.mixer[8].name = Some("Sum".into());
        project.mixer[8].routes = vec![9];
        project.mixer[9].name = Some("MIX BUS".into());
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(project);
        open(&mut app);
        process(&mut app);
        let f = form(&mut app).unwrap();
        let row = |id| f.rows.iter().find(|r| r.id == id).unwrap();
        assert_eq!(row(1).role, Role::LeadVocal);
        assert_eq!(row(2).role, Role::BackingVocal);
        for name in ["Backing L", "Backing R", "VoxHarm2L_1"] {
            assert_eq!(Role::guess(name, false), Role::BackingVocal);
        }
        assert_eq!(Role::guess("KickBack_1", false), Role::Kick);
        assert_eq!(row(6).role, Role::VocalBus);
        assert_eq!(row(9).role, Role::MixBus);
        assert_eq!(row(1).route, "VocalMix > Sum > MIX BUS > Master");
        assert!(!row(9).include);
        assert_eq!(Role::guess("Drums Mix", true), Role::DrumBus);
        assert_eq!(Role::guess("Instrument Mix", true), Role::InstrumentBus);
        assert_eq!(Role::guess("Bass Mix", true), Role::BassBus);
        for t in &mut f.rows {
            if [6, 9].contains(&t.id) {
                t.include = true;
                t.confirmed = true;
            }
        }
        assert_eq!(
            setup::bus_layers(&f.rows, f).unwrap(),
            VecDeque::from([vec![6], vec![9]])
        );
    }

    fn measured_level(loudness: f64) -> Level {
        Level {
            frames: Vec::new(),
            true_peak: loudness + 3.,
            typical: loudness,
            windows: vec![loudness as f32; 10],
            gate: -60.,
            crest: 8.,
            low_fraction: 0.1,
            sub_fraction: 0.001,
            high_fraction: 0.1,
            side_fraction: 0.,
        }
    }

    #[test]
    fn mix_assistant_source_filters_and_included_main_bus_headroom() {
        for (label, expected) in [
            ("Lead Electric Guitar", Role::ElectricGuitar),
            ("Distorted Gtr", Role::DistortedGuitar),
            ("Acoustic Git", Role::AcousticGuitar),
            ("OH L", Role::Overheads),
            ("Snare Top", Role::SnareTop),
            ("Instruments Bus", Role::InstrumentBus),
            ("Main Mix Bus", Role::MixBus),
        ] {
            assert_eq!(Role::guess(label, false), expected);
        }
        let (project, _) = song();
        let mut app = App::new(None);
        app.plugins.effects = crate::plugins::builtin_effects();
        *app.state.project = project.clone();
        open(&mut app);
        let mut track = Track {
            id: 1,
            name: "Lead electric guitar".into(),
            role: Role::ElectricGuitar,
            level: measured_level(-18.),
            protected: None,
            include: true,
            downstream: vec![0],
            route: "Master".into(),
            confirmed: true,
            fx_choices: BTreeMap::new(),
        };
        let eq_for = |app: &mut App, project: &Project, track: &Track| {
            processing::choices(form(app).unwrap(), project, track)
                .into_iter()
                .find(|r| r.fx == Fx::Eq)
        };
        let eq = eq_for(&mut app, &project, &track).unwrap();
        assert!(eq.values.contains(&("Band 1 order", 0.)));
        assert!(eq.values.contains(&("Band 1 width", 0.606)));
        assert!(
            eq.values
                .contains(&("Band 1 freq", os_engine::effects::eq::freq_pos(80.)))
        );
        let mut flat = eq.clone();
        flat.values.clear();
        let saved = processing::prepare(&mut app, vec![(1, vec![flat])], &project, 48_000).unwrap();
        let existing = processing::with_processing(&project, &saved);
        let filter = eq_for(&mut app, &existing, &track).unwrap();
        assert_eq!(filter.values.len(), 4);
        let extra =
            processing::prepare(&mut app, vec![(1, vec![filter])], &existing, 48_000).unwrap();
        let filtered = processing::with_processing(&existing, &extra);
        assert!(
            eq_for(&mut app, &filtered, &track).is_none(),
            "never stack a second low cut"
        );
        track.role = Role::Bass;
        assert!(
            eq_for(&mut app, &project, &track)
                .is_none_or(|r| !r.values.contains(&("Band 1 type", 3.)))
        );
        track.role = Role::MixBus;
        track.level.true_peak = -1.;
        let levels = BTreeMap::from([(track.id, track.level.clone())]);
        let mut pass = BusPass {
            moves: vec![],
            additions: vec![],
            remaining: VecDeque::new(),
        };
        reserve_main_bus_headroom(
            &mut pass,
            [],
            std::slice::from_ref(&track),
            &levels,
            &project,
        );
        assert!(pass.moves.is_empty());
        reserve_main_bus_headroom(&mut pass, [track.id], &[track], &levels, &project);
        assert_eq!(pass.moves.len(), 1);
        assert!((pass.moves[0].delta + 5.).abs() < 0.01);
    }

    #[test]
    fn mix_assistant_loud_mix_keeps_individual_moves() {
        let mut app = App::new(None);
        app.plugins.effects = crate::plugins::builtin_effects();
        app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        open(&mut app);
        let project = app.state.project.clone();
        let f = form(&mut app).unwrap();
        f.processing = false;
        f.focus = Some(1);
        let tracks = [
            (Role::LeadVocal, 0.5),
            (Role::Music, 0.85),
            (Role::Pad, 0.17),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (role, amplitude))| Track {
            id: i as u16 + 1,
            name: role.label().into(),
            role,
            level: measured_level(db(amplitude) - 3.),
            protected: None,
            include: true,
            downstream: vec![0],
            route: "Master".into(),
            confirmed: true,
            fx_choices: BTreeMap::new(),
        })
        .collect();
        f.analysis = Some(Analysis {
            tracks,
            baseline: Render {
                meter_report: Default::default(),
                ticks: Vec::new(),
                output: None,
                levels: BTreeMap::new(),
                peak: db(1.52),
                excerpt_at: 0,
                excerpt: Vec::new(),
                rate: 48000,
            },
            proposed: Vec::new(),
            additions: Vec::new(),
            plans: Vec::new(),
            preview: None,
            notes: Vec::new(),
            rejected: BTreeMap::new(),
            review_at: 0,
            fader_clear: Default::default(),
            rides: Vec::new(),
        });
        let moves = proposals(f, &project);
        assert!(
            !moves.iter().any(|m| m.track == 1),
            "The focus stays at its original level"
        );
        assert!(moves.iter().find(|m| m.track == 2).unwrap().delta < -4.);
        assert!(moves.iter().find(|m| m.track == 3).unwrap().delta > 0.8);
        f.analysis.as_mut().unwrap().baseline.peak = -25.;
        let quiet = proposals(f, &project);
        assert!(
            moves
                .iter()
                .zip(quiet)
                .all(|(a, b)| (a.delta - b.delta).abs() < 1e-10),
            "Headroom never overwrites relative balance"
        );
        f.focus = Some(2);
        assert!(
            !proposals(f, &project).iter().any(|m| m.track == 2),
            "Non-lead focus is also anchored correctly"
        );
    }

    #[test]
    fn mix_assistant_full_respects_balanced_levels_and_alternating_kick_bass() {
        let mut app = App::new(None);
        let (project, samples) = song();
        *app.state.project = project.clone();
        open(&mut app);
        process(&mut app);
        let f = form(&mut app).unwrap();
        let mut tracks = f.rows.clone();
        tracks.retain(|t| [1, 3, 4].contains(&t.id));
        for t in &mut tracks {
            t.confirmed = true;
            t.level = measured_level(-18. + t.role.target());
            t.level.crest = 10.;
        }
        let baseline = capture_project(&project, &samples, None, vec![1, 3, 4]);
        f.genre = Genre::Balanced;
        f.analysis = Some(Analysis {
            tracks,
            baseline,
            proposed: vec![],
            additions: vec![],
            plans: vec![],
            preview: None,
            notes: vec![],
            rejected: BTreeMap::new(),
            review_at: 0,
            fader_clear: Default::default(),
            rides: Vec::new(),
        });
        assert!(proposals(f, &project).is_empty());
        let tracks = &mut f.analysis.as_mut().unwrap().tracks;
        let (kick, other) = tracks.split_at_mut(1);
        let kick = &mut kick[0];
        let bass = &mut other[0];
        for n in 0..100 {
            let active = quality::Frame {
                rms: -18.,
                peak: -12.,
                bands: [-20., -37., -48., -56., -65., -72.],
            };
            let silence = quality::Frame {
                rms: -100.,
                peak: -100.,
                bands: [-100.; 6],
            };
            kick.level.frames.push(if n < 50 {
                active.clone()
            } else {
                silence.clone()
            });
            bass.level
                .frames
                .push(if n >= 50 { active } else { silence });
        }
        assert!(quality::masking(bass, kick).is_none());
        bass.level.frames.reverse();
        assert_eq!(quality::masking(bass, kick).map(|(band, _)| band), Some(0));
    }

    #[test]
    fn ml_gain_stock_and_assistant_preserve_stereo_balance() {
        let (mut project, _) = song();
        project.mixer[1].volume = Some(0.8);
        project.mixer[2].volume = Some(0.4);
        let mut app = App::new(None);
        app.plugins.effects = crate::plugins::builtin_effects();
        let mut moves = vec![
            fader_change(&project, 1, 3.).unwrap(),
            fader_change(&project, 2, 1.).unwrap(),
        ];
        let lower = moves[1].value;
        let mut additions = Vec::new();
        split_gain_boosts(&mut app, &project, 48000, &mut moves, &mut additions).unwrap();
        assert_eq!(moves[0].value, 0.8);
        assert_eq!(moves[1].value, lower);
        assert_eq!(additions.len(), 1);
        let addition = &additions[0];
        assert_eq!(addition.track, 1);
        assert_eq!(addition.recipe.fx, Fx::Gain);
        let mixed = processing::with_processing(&with_moves(&project, &moves), &additions);
        let bytes = os_flp::project::create(&mixed).unwrap().to_bytes().unwrap();
        let loaded = os_flp::project::load(&os_flp::FlpFile::parse(&bytes).unwrap()).unwrap();
        let slot = loaded.mixer[1].slots[addition.slot as usize]
            .as_ref()
            .unwrap();
        let state = crate::project_plugins::wrapped_slot(slot).unwrap();
        app.plugins.set_rate(48_000);
        let index = app.plugins.effect_index("ML Gain").unwrap();
        for (saved, db) in [(None, 0.), (Some(state.state.as_slice()), 3.)] {
            app.plugins.create_effect(1, 0, index, saved).unwrap();
            let key = crate::plugins::fx_key(1, 0);
            let mut left = [0.125; 512];
            let mut right = [-0.25; 512];
            app.plugins.hosted[&key]
                .plugin
                .lock()
                .unwrap()
                .process_fx(48000, &mut left, &mut right);
            for (l, r) in left.into_iter().zip(right) {
                assert!((l - 0.125 * gain(db) as f32).abs() < 0.0001);
                assert!((r + 0.25 * gain(db) as f32).abs() < 0.0001);
            }
        }
    }

    #[test]
    fn mix_assistant_stock_catalog_renders_and_reopens_exact_settings() {
        let (project, samples) = song();
        let mut app = App::new(None);
        app.plugins.effects = crate::plugins::builtin_effects();
        app.state.session.project = crate::locked::Locked::new(project.clone());
        let mut measured = capture_project(&project, &samples, None, vec![1, 2, 3, 4, 5, 6]);
        let mut tracks = setup::inventory(&app.state, &project);
        for track in &mut tracks {
            if let Some(level) = measured.levels.remove(&track.id) {
                track.level = level;
            }
        }
        let t = tracks.iter_mut().find(|t| t.id == 3).unwrap();
        // A dynamic, wide, bass-heavy source exercises conditional recipes and measured thresholds.
        t.level.crest = 19.;
        t.level.side_fraction = 0.3;
        let linked: BTreeSet<_> = crate::plugins::builtin_effects()
            .iter()
            .map(|a| a.desc.name.clone())
            .collect();
        let required: BTreeSet<_> = Fx::ALL
                .into_iter()
                .map(|f| f.name())
                .chain([
                    // These stock tools require a musical choice, an external source or a routing decision.
                    // Users can load them directly in the mixer; the assistant preserves existing instances.
                    "ML Amp",
                    ml_channel_mix::DRUM_MIX,
                    ml_channel_mix::GUITARS,
                    ml_channel_mix::VOCALS,
                    Fx::Gain.name(),
                    "ML Frequency Shift",
                    "ML Meter",
                    "ML Multiband Delay",
                    "ML Patch",
                    "ML Phase",
                    "ML Pitch Shift",
                    "ML Reference",
                    "ML Riser",
                    "ML Space",
                    ml_spacer::NAME,
                    "ML Split",
                    "ML Time Shaper",
                    "ML Tuner",
                    "ML Video Player",
                    "ML Vocal Tune",
                    "ML Vocoder",
                    "ML Waveshaper",
                    "TIME-12",
                ])
                .map(str::to_owned)
                .collect();
        assert!(required.is_subset(&linked), "Missing mix assistant effects: {:?}", required.difference(&linked).collect::<Vec<_>>());
        for role in [Role::Bass, Role::DrumBus, Role::LeadVocal] {
            t.role = role;
            for fx in Fx::ALL.into_iter().filter(|f| *f != Fx::Tesla) {
                let recipe = processing::recipe(fx, t, &project, 70);
                let additions =
                    processing::prepare(&mut app, vec![(3, vec![recipe.clone()])], &project, 48000)
                        .unwrap_or_else(|e| panic!("{role:?} {fx:?}: {e}"));
                let a = &additions[0];
                let wrapped = crate::project_plugins::wrapped_slot(&a.saved).unwrap();
                let available = app
                    .plugins
                    .effects
                    .iter()
                    .find(|p| p.desc.name == fx.name())
                    .unwrap();
                let reopened = available.lib.clone().create(&available.desc.id).unwrap();
                {
                    let mut p = reopened.lock().unwrap();
                    assert!(p.load_state(&wrapped.state));
                    assert!(p.activate(48000));
                    for &(name, value) in &recipe.values {
                        let value = processing::clap_value(fx, name, value);
                        let info = (0..p.param_count())
                            .filter_map(|i| p.param_info(i))
                            .find(|p| p.name == name)
                            .unwrap();
                        let actual =
                            p.param_value(info.id).unwrap() * (info.max - info.min) + info.min;
                        let tolerance = if info.steps > 0 { 1.01 } else { 0.001 };
                        assert!(
                            (actual - value).abs() < tolerance,
                            "{fx:?} {name}: expected {value}, saved {actual}"
                        );
                    }
                }
                if role == Role::Bass {
                    let processed = processing::with_processing(&project, &additions);
                    let run = |plugin: os_host::SharedPlugin| {
                        render(
                            engine(&processed, &samples),
                            48000,
                            RenderRequest {
                                report_levels: false,
                                span: None,
                                tracks: vec![3],
                                excerpt_at: None,
                                effects: vec![(
                                    3,
                                    a.slot as usize,
                                    plugin as os_engine::SharedEffect,
                                )],
                                wave: None,
                            },
                            || false,
                            |_| {},
                        )
                        .unwrap()
                    };
                    let first = run(a.plugin.clone());
                    let second = run(reopened);
                    assert!(first.excerpt.iter().all(|x| x.is_finite()), "{fx:?}");
                    let error = first
                        .excerpt
                        .iter()
                        .zip(&second.excerpt)
                        .map(|(a, b)| (a - b).abs())
                        .fold(0., f32::max);
                    assert!(error < 0.005, "{fx:?} reopen audio error {error}");
                    assert!(first.levels.contains_key(&3), "{fx:?} silenced source");
                    assert!(
                        fx == Fx::DeEsser
                            || first
                                .excerpt
                                .iter()
                                .zip(&measured.excerpt)
                                .any(|(a, b)| (a - b).abs() > 1e-5),
                        "{fx:?} didn't process audio"
                    );
                }
            }
        }
    }

    #[test]
    fn mix_assistant_late_vocal_burst_is_not_boosted_into_overload() {
        let (mut project, _) = song();
        project.arrangements[0].clips.truncate(2);
        for (i, clip) in project.arrangements[0].clips.iter_mut().enumerate() {
            clip.position = 0;
            clip.length = 1536;
            project.mixer[i + 1].routes = vec![6];
            project.channels[i].volume = 0.78125;
        }
        project.mixer[1].name = Some("Main Vox".into());
        project.mixer[2].name = Some("Keys".into());
        project.mixer[6].name = Some("Vocal Bus".into());
        let samples: Vec<_> = (0..2)
            .map(|i| {
                let path = format!("vocal-quality-{i}.wav");
                project.channels[i].sample_path = Some(path.clone());
                let data: Vec<_> = (0..48000 * 8)
                    .map(|n| {
                        let t = n as f64 / 48000.;
                        let amplitude = if i == 1 {
                            0.07
                        } else if (6.0..6.04).contains(&t) {
                            0.80
                        } else if (2.0..2.7).contains(&t) || (4.0..4.7).contains(&t) {
                            0.
                        } else {
                            0.045 * (0.65 + 0.35 * (t * 13.).sin())
                        };
                        (amplitude
                            * (t * std::f64::consts::TAU * if i == 0 { 440. } else { 1600. }).sin())
                            as f32
                    })
                    .collect();
                (
                    path,
                    Arc::new(Sample {
                        rate: 48000,
                        left: data.clone(),
                        right: data,
                    }),
                )
            })
            .collect();
        let original = capture_project(&project, &samples, None, vec![1, 2, 6]);
        let legacy = with_moves(&project, &[fader_change(&project, 1, 4.2).unwrap()]);
        let bad = capture_project(&legacy, &samples, None, vec![1, 2, 6]);
        assert!(
            bad.levels[&1].true_peak > 1.,
            "fixture must reproduce the former up-gain hazard"
        );
        assert!(!quality::validate(&original, &bad, &[]).is_empty());

        let folder = PathBuf::from(
            std::env::var_os("MIX_ASSISTANT_TEST_OUTPUT")
                .unwrap_or_else(|| std::env::temp_dir().into_os_string()),
        )
        .join("vocal-burst");
        std::fs::create_dir_all(&folder).unwrap();
        for (i, (_, s)) in samples.iter().enumerate() {
            let path = folder.join(format!("{i}.wav"));
            std::fs::write(&path, crate::export::pcm16_stereo(s).unwrap()).unwrap();
            project.channels[i].sample_path = Some(path.to_string_lossy().into_owned());
        }
        let mut app = App::new(None);
        app.plugins.effects = crate::plugins::builtin_effects();
        app.state.session.project = crate::locked::Locked::new(project.clone());
        open(&mut app);
        process(&mut app);
        command(&mut app, Hit::ConfirmRoles);
        command(&mut app, Hit::Focus(2));
        command(&mut app, Hit::Include(6));
        command(&mut app, Hit::SetRole(6, Role::VocalBus));
        command(&mut app, Hit::Analyze);
        process(&mut app);
        let f = form(&mut app).unwrap();
        let a = f.analysis.as_ref().unwrap();
        assert!(a.preview.is_some(), "{:?} {:?}", f.message, a.notes);
        let applied = processing::with_processing(&with_moves(&project, &a.proposed), &a.additions);
        let effects = preview_effects(&a.additions);
        let paths: Vec<_> = samples
            .iter()
            .enumerate()
            .map(|(i, (_, s))| (project.channels[i].sample_path.clone().unwrap(), s.clone()))
            .collect();
        let after = render(
            engine(&applied, &paths),
            48000,
            RenderRequest {
                report_levels: false,
                span: None,
                tracks: vec![1, 2, 6],
                excerpt_at: None,
                effects,
                wave: None,
            },
            || false,
            |_| {},
        )
        .unwrap();
        let issues = quality::validate(&original, &after, &a.tracks);
        assert!(
            issues.is_empty(),
            "{:?}",
            issues.iter().map(|i| &i.reason).collect::<Vec<_>>()
        );
        assert!(
            after.levels[&1].true_peak < 0.,
            "vocal burst must retain headroom"
        );
        assert!(
            a.additions
                .iter()
                .filter(|a| a.recipe.fx == Fx::Compressor)
                .count()
                <= 1,
            "avoid automatic source/bus compressor stacking"
        );
        std::fs::write(folder.join("measurements.txt"),format!("original vocal {:.2} dBTP\nformer 4.2 dB boost {:.2} dBTP\nverified proposal {:.2} dBTP\nnotes {:?}\n",original.levels[&1].true_peak,bad.levels[&1].true_peak,after.levels[&1].true_peak,a.notes)).unwrap();
        assert!(
            a.baseline.levels.len() >= 3,
            "retain baseline stems for final verification"
        );
        let vocal = a.tracks.iter().find(|t| t.id == 1).unwrap().clone();
        let rate = a.baseline.rate;
        let mut unsafe_recipe = processing::recipe(Fx::Compressor, &vocal, &project, 70);
        for (name, value) in &mut unsafe_recipe.values {
            match *name {
                "Comp ratio" => *value = -700.,
                "Comp knee" => *value = -450.,
                "Comp threshold" => {
                    *value = f64::from(
                        lemon_limiter::params::parse_text(
                            lemon_limiter::params::DEFS[8].text,
                            "-35",
                            0,
                            1000,
                        )
                        .unwrap(),
                    )
                }
                _ => {}
            }
        }
        let unsafe_fx =
            processing::prepare(&mut app, vec![(1, vec![unsafe_recipe])], &project, rate).unwrap();
        assert!(
            processing::existing_expansion(&processing::with_processing(&project, &unsafe_fx))
                .is_some()
        );
        queue_check(
            &mut app,
            &project,
            rate,
            &[],
            &unsafe_fx,
            Stage::Preview(vec![], unsafe_fx.clone(), 0, false),
            None,
        );
        process(&mut app);
        let f = form(&mut app).unwrap();
        let a = f.analysis.as_ref().unwrap();
        assert!(a.preview.is_some(), "{:?}", f.message);
        assert!(
            !a.notes.is_empty(),
            "the real render pipeline must notice expansion"
        );
        assert!(
            a.additions.is_empty(),
            "unsafe processing must be removed before Apply"
        );
        command(&mut app, Hit::Preview);
        process(&mut app);
        assert_eq!(app.state.project, project);
        command(&mut app, Hit::ReviewMoment);
        process(&mut app);
        assert!(
            form(&mut app)
                .unwrap()
                .analysis
                .as_ref()
                .unwrap()
                .preview
                .is_some()
        );
        command(&mut app, Hit::Apply);
        assert!(!is_open(&app));
        history::undo(&mut app.state).unwrap();
        assert_eq!(app.state.project, project);
    }

    #[test]
    fn mix_assistant_eq_uses_overlap_and_dynamic_controls_roundtrip() {
        let (project, samples) = song();
        let mut app = App::new(None);
        app.plugins.effects = crate::plugins::builtin_effects();
        app.state.session.project = crate::locked::Locked::new(project.clone());
        let mut tracks = setup::inventory(&app.state, &project);
        let audio = |hz: f64, bright: bool| {
            (0..48000 * 3)
                .flat_map(|n| {
                    let t = n as f64 / 48000.;
                    let x = if bright && n % 48000 > 40000 {
                        0.2 * (t * std::f64::consts::TAU * 4000.).sin()
                    } else {
                        0.1 * (t * std::f64::consts::TAU * hz).sin()
                    };
                    [x as f32, x as f32]
                })
                .collect::<Vec<_>>()
        };
        let level = |audio: &[f32]| {
            let mut m = Meter::new(48000, Mode::M).unwrap();
            m.feed(audio).unwrap();
            m.finish().unwrap()
        };
        let mut focus = tracks.remove(0);
        focus.role = Role::LeadVocal;
        focus.level = level(&audio(1600., false));
        let mut music = tracks.remove(0);
        music.role = Role::Music;
        music.level = level(&audio(1600., false));
        assert!(quality::masking(&music, &focus).is_some());
        music.level.frames.rotate_left(40);
        music.level = level(&audio(85., false));
        assert!(
            quality::masking(&music, &focus).is_none(),
            "separate bands must not trigger masking EQ"
        );
        music.level = level(&audio(440., true));
        music.confirmed = true;
        music.include = true;
        open(&mut app);
        process(&mut app);
        let f = form(&mut app).unwrap();
        f.focus = Some(focus.id);
        f.analysis = Some(Analysis {
            tracks: vec![focus, music.clone()],
            baseline: capture_project(&project, &samples, None, vec![1, 2]),
            proposed: vec![],
            additions: vec![],
            plans: vec![],
            preview: None,
            notes: vec![],
            rejected: BTreeMap::new(),
            review_at: 0,
            fader_clear: Default::default(),
            rides: Vec::new(),
        });
        let recipes = processing::choices(f, &project, &music);
        let eq = recipes.iter().find(|r| r.fx == Fx::Eq).unwrap();
        assert!(eq.values.iter().any(|(name, _)| *name == "Band 6 Range"));
        let added = processing::prepare(
            &mut app,
            vec![(music.id, vec![eq.clone()])],
            &project,
            48000,
        )
        .unwrap();
        let wrapped = crate::project_plugins::wrapped_slot(&added[0].saved).unwrap();
        let available = app
            .plugins
            .effects
            .iter()
            .find(|a| a.desc.name == "ML EQ")
            .unwrap();
        let reopened = available.lib.clone().create(&available.desc.id).unwrap();
        let mut p = reopened.lock().unwrap();
        assert!(p.load_state(&wrapped.state));
        for &(name, value) in &eq.values {
            let info = (0..p.param_count())
                .filter_map(|i| p.param_info(i))
                .find(|p| p.name == name)
                .unwrap();
            let actual = p.param_value(info.id).unwrap() * (info.max - info.min) + info.min;
            assert!(
                (actual - processing::clap_value(Fx::Eq, name, value)).abs() < 0.002,
                "{name}: {actual}"
            );
        }
    }

    #[test]
    fn mix_assistant_signed_ratio_regression_compresses_instead_of_expanding() {
        let (mut project, samples) = song();
        project.channels[2].volume = 0.78125;
        let mut app = App::new(None);
        app.plugins.effects = crate::plugins::builtin_effects();
        let mut t = setup::inventory(&app.state, &project)
            .into_iter()
            .find(|t| t.id == 3)
            .unwrap();
        let before = capture_project(&project, &samples, None, vec![3]);
        t.level = before.levels[&3].clone();
        let mut r = processing::recipe(Fx::Compressor, &t, &project, 70);
        let raw = |i: usize, value: f64| {
            f64::from(
                lemon_limiter::params::parse_text(
                    lemon_limiter::params::DEFS[i].text,
                    &value.to_string(),
                    os_engine::effects::dynamics::RANGES[i].0,
                    os_engine::effects::dynamics::RANGES[i].1,
                )
                .unwrap(),
            )
        };
        for (name, value) in &mut r.values {
            match *name {
                "Comp threshold" => *value = raw(8, -24.),
                "Comp ratio" => *value = raw(9, 2.05),
                "Comp knee" => *value = 550.,
                _ => {}
            }
        }
        let fresh =
            processing::prepare(&mut app, vec![(3, vec![r.clone()])], &project, 48000).unwrap();
        let available = app
            .plugins
            .effects
            .iter()
            .find(|a| a.desc.name == "ML Limiter")
            .unwrap();
        let old = available.lib.clone().create(&available.desc.id).unwrap();
        {
            let mut p = old.lock().unwrap();
            // Reproduce the previous assistant's direct use of stored values in
            // the CLAP wire domain. Do NOT use the corrected converter here.
            for &(name, value) in &r.values {
                let info = (0..p.param_count())
                    .filter_map(|i| p.param_info(i))
                    .find(|i| i.name == name)
                    .unwrap();
                assert!(p.set_param(info.id, (value - info.min) / (info.max - info.min)));
            }
            p.idle();
            let bytes = p.save_state().unwrap();
            let state = lemon_limiter::params::fl_from_plugin_state(&bytes).unwrap();
            assert!(
                lemon_limiter::params::field(&state, 10) < 0,
                "old recipe really selects expansion"
            );
            assert!(p.load_state(&bytes) && p.activate(48000));
        }
        let saved = crate::project_plugins::wrapped_slot(&fresh[0].saved).unwrap();
        let state = lemon_limiter::params::fl_from_plugin_state(&saved.state).unwrap();
        assert!(
            lemon_limiter::params::field(&state, 10) > 0,
            "new recipe really selects compression"
        );
        assert_eq!(lemon_limiter::params::field(&state, 11), 550);
        let processed = processing::with_processing(&project, &fresh);
        let run = |p: os_host::SharedPlugin| {
            render(
                engine(&processed, &samples),
                48000,
                RenderRequest {
                    report_levels: false,
                    span: None,
                    tracks: vec![3],
                    excerpt_at: None,
                    effects: vec![(3, fresh[0].slot as usize, p as os_engine::SharedEffect)],
                    wave: None,
                },
                || false,
                |_| {},
            )
            .unwrap()
        };
        let legacy = run(old);
        let corrected = run(fresh[0].plugin.clone());
        assert!(
            legacy.levels[&3].typical > before.levels[&3].typical + 3.,
            "expansion must reproduce a large level rise"
        );
        assert!(
            corrected.levels[&3].typical < before.levels[&3].typical - 2.,
            "compression must lower loud material"
        );
        assert!(corrected.levels[&3].true_peak <= before.levels[&3].true_peak + 0.1);
        if let Ok(path) = std::env::var("MIX_ASSISTANT_TEST_OUTPUT") {
            std::fs::write(PathBuf::from(path).join("signed-ratio-regression.txt"),format!("before {:.2} LUFS / {:.2} dBTP\nold mapping {:.2} LUFS / {:.2} dBTP\ncorrect mapping {:.2} LUFS / {:.2} dBTP\n",before.levels[&3].typical,before.levels[&3].true_peak,legacy.levels[&3].typical,legacy.levels[&3].true_peak,corrected.levels[&3].typical,corrected.levels[&3].true_peak)).unwrap();
        }
    }
}
