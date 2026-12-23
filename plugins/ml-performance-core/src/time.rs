// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

// Adapted from B.Oops FxChopper.hpp and FxStutter.hpp, Sven Jaehnichen,
// GPL-3.0-or-later. Native transport, 16-step editor and safety bounds are ML additions.
use crate::time_performance::{AudioBank, PAD_COUNT, PerformanceParams, PlayMode, SharedBank};
use crate::time_performance_ui::{self as ui, PerformancePanel, StepPreview};
use crate::time_view as view;
use crate::{time_rhythm, time_rhythm_dsp, time_rhythm_ui as rhythm_ui};
use crate::*;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, AtomicU32, Ordering},
};
pub type TimeShaper = Fx<Time>;
const CYCLES: [f64; 5] = [0.25, 0.5, 1., 2., 4.];
pub(super) const VOLUME_SLOT: usize = 22;
pub(super) const TIME_SLOT: usize = 23;
pub(super) const CLOCK: usize = 26 + 16 * 71;
pub(super) const RATE_HZ: usize = CLOCK + 1;
pub(super) const TRIGGER: usize = CLOCK + 2;
pub(super) const ONE_SHOT: usize = CLOCK + 3;
pub(super) const SENSITIVITY: usize = CLOCK + 4;
pub(super) const PHASE_OFFSET: usize = CLOCK + 5;
pub(super) const TIME_DEPTH: usize = CLOCK + 6;
pub(super) const INTERPOLATION: usize = CLOCK + 7;
pub(super) const SEQUENCE: usize = CLOCK + 8;
pub(super) const PERFORMANCE: usize = SEQUENCE + 1;
pub(super) const PERFORMANCE_PAD: usize = PERFORMANCE + 1;
pub(super) const LAUNCH_SYNC: usize = PERFORMANCE_PAD + 1;
pub(super) const RHYTHM_LANE: usize = LAUNCH_SYNC + 1;
pub(super) const WAVE_POINTS: usize = 96;
fn point_start(time: bool, slot: usize) -> usize {
    if time {
        26 + 16 * slot
    } else if slot == 0 {
        6
    } else {
        26 + 16 * 36 + 16 * (slot - 1)
    }
}
pub(super) struct TimeDisplay {
    pub active: AtomicBool,
    phase: AtomicU32,
    pub peaks: [AtomicU32; WAVE_POINTS],
    current: AtomicU32,
    frame: AtomicU32,
    pub pad: AtomicU32,
    pub pad_phase: AtomicU32,
    pub pad_pending: AtomicU32,
}

impl Default for TimeDisplay {
    fn default() -> Self {
        Self {
            active: AtomicBool::new(false),
            phase: AtomicU32::new(0),
            peaks: std::array::from_fn(|_| AtomicU32::new(0)),
            current: AtomicU32::new(0),
            frame: AtomicU32::new(0),
            pad: AtomicU32::new(0),
            pad_phase: AtomicU32::new(0),
            pad_pending: AtomicU32::new(u32::MAX),
        }
    }
}
impl TimeDisplay {
    pub fn has_frames(&self) -> bool {
        self.frame.load(Ordering::Relaxed) != 0
    }
}
pub struct Time {
    rate: f64,
    bpm: f64,
    phase: f64,
    host_phase: Option<f64>,
    host_sample: Option<i64>,
    expected: Option<i64>,
    line: Vec<[f32; 2]>,
    at: usize,
    valid: usize,
    smooth: [f64; 2],
    mode: f64,
    smoothing: f64,
    levels: [f64; 16],
    midi_slots: [Option<(i32, usize)>; 2],
    previous_delay: f64,
    fade_from: f64,
    fade_remaining: usize,
    trigger_mode: i32,
    triggered: bool,
    pending_midi: bool,
    trigger_mix: f64,
    follower: f64,
    above_threshold: bool,
    sequence_pos: usize,
    display: Arc<TimeDisplay>,
    bank: Arc<SharedBank>,
    audio_bank: AudioBank,
    player: PerformancePlayer,
    bar_beats: f64,
    pub(crate) rhythm: Arc<time_rhythm::Shared>,
    rhythm_audio: time_rhythm_dsp::Engine,
}
impl Default for Time {
    fn default() -> Self {
        Self {
            rate: 48000.,
            bpm: 120.,
            phase: 0.,
            host_phase: None,
            host_sample: None,
            expected: None,
            line: Vec::new(),
            at: 0,
            valid: 0,
            smooth: [1., 1.],
            mode: 0.,
            smoothing: 0.,
            levels: [1.; 16],
            midi_slots: [None; 2],
            previous_delay: 0.,
            fade_from: 0.,
            fade_remaining: 0,
            trigger_mode: 0,
            triggered: true,
            pending_midi: false,
            trigger_mix: 1.,
            follower: 0.,
            above_threshold: false,
            sequence_pos: 0,
            display: Arc::new(TimeDisplay::default()),
            bank: Arc::new(SharedBank::default()),
            audio_bank: AudioBank::default(),
            player: PerformancePlayer::default(),
            bar_beats: 4.,
            rhythm: Arc::new(time_rhythm::Shared::default()),
            rhythm_audio: time_rhythm_dsp::Engine::default(),
        }
    }
}
/// B.Oops' centered, piecewise-linear transition between adjacent chop gains.
pub(crate) fn envelope(levels: &[f64; 16], phase: f64, smoothing: f64) -> f64 {
    let t = (phase + 1e-10).rem_euclid(1.) * 16.;
    let step = t.floor() as usize;
    let frac = t - step as f64;
    let v = levels[step];
    if smoothing > 0. && frac < 0.5 * smoothing {
        v + (levels[(step + 15) % 16] - v) * (0.5 - frac / smoothing)
    } else if smoothing > 0. && frac > 1. - 0.5 * smoothing {
        v + (levels[(step + 1) % 16] - v) * (0.5 - (1. - frac) / smoothing)
    } else {
        v
    }
}
impl Time {
    fn audio_performance(&mut self, left: &mut [f32], right: &mut [f32], p: &FxParams) {
        self.bank.refresh(&mut self.audio_bank);
        let cycle = if p.v(25) == 1 {
            8.
        } else {
            CYCLES[p.v(0) as usize]
        };
        let beats_per_sample = self.bpm / 60. / self.rate;
        let step = if p.v(CLOCK) == 1 {
            f64::from(p.v(RATE_HZ)) * 0.01 / self.rate
        } else {
            beats_per_sample / cycle
        };
        let quantize = p.v(LAUNCH_SYNC) != 0;
        let pad = p.v(PERFORMANCE_PAD) as usize;
        let bar = self.host_phase.map(|beat| beat / self.bar_beats);
        if self.player.knob != Some(pad) {
            self.player.knob = Some(pad);
            self.player
                .press(pad, if quantize { bar } else { None }, &self.audio_bank);
        }
        let command = self.bank.command();
        if self.player.command != command {
            self.player.command = command;
            let slot = (command as usize >> 1) & (PAD_COUNT - 1);
            if command & 1 == 1 {
                self.player
                    .press(slot, if quantize { bar } else { None }, &self.audio_bank);
            } else {
                self.player.release(slot);
            }
        }
        if let (Some(pos), Some(expected)) = (self.host_sample, self.expected) {
            if pos != expected {
                self.valid = 0;
                if let Some((_, due)) = self.player.pending.as_mut() {
                    if let Some(now) = bar {
                        *due = now.floor() + 1.;
                    }
                }
            }
        }
        self.expected = self.host_sample.map(|n| n + left.len() as i64);
        let phase_offset = f64::from(p.v(PHASE_OFFSET)) * 0.001;
        let depth = f64::from(p.v(TIME_DEPTH)) * 0.002;
        let quality = p.v(INTERPOLATION) == 1;
        let targets = [
            f64::from(p.v(4)) * 0.001,
            10f64.powf(f64::from(p.v(5)) / 200.),
        ];
        let smooth = f64::from(p.v(3)) * 0.001;
        let mix_coeff = 1. - (-1. / (0.005 * self.rate)).exp();
        let level_coeff = if smooth == 0. {
            1.
        } else {
            1. - (-1. / (0.005 * smooth * self.rate)).exp()
        };
        let fade_frames = (self.rate * 0.005 * smooth).round() as usize;
        let sampled = self.display.active.load(Ordering::Relaxed);
        let mut peak = 0f32;
        for (i, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
            let position = bar.map(|b| b + i as f64 * beats_per_sample / self.bar_beats);
            self.player.launch_due(position);
            let phase = (self.player.phase + phase_offset).rem_euclid(1.);
            let current = &self.audio_bank.slots[self.player.active];
            let slot = if self.audio_bank.preview_active {
                &self.audio_bank.preview
            } else {
                current
            };
            let input = [*l, *r].map(|v| if v.is_finite() { v } else { 0. });
            self.line[self.at] = input;
            self.valid = (self.valid + 1).min(self.line.len() - 1);
            let delay = depth * slot.time.value(phase, 0.) / step;
            let mut wet = self.read(delay, quality);
            if (self.previous_delay - delay).abs() > 64. {
                self.fade_from = self.previous_delay;
                self.fade_remaining = fade_frames;
            }
            self.previous_delay = delay;
            if self.fade_remaining != 0 && fade_frames != 0 {
                let old = self.read(self.fade_from, quality);
                let blend = (self.fade_remaining as f64 / fade_frames as f64).min(1.);
                for ch in 0..2 {
                    wet[ch] += (old[ch] - wet[ch]) * blend;
                }
                self.fade_remaining -= 1;
            }
            let level = slot.volume.value(phase, 1.);
            self.levels[0] += (level - self.levels[0]) * level_coeff;
            for (value, target) in self.smooth.iter_mut().zip(targets) {
                *value += (target - *value) * mix_coeff;
            }
            let out = std::array::from_fn::<_, 2, _>(|ch| {
                let dry = f64::from(input[ch]);
                ((dry + (wet[ch] * self.levels[0] - dry) * self.smooth[0]) * self.smooth[1]) as f32
            });
            *l = out[0];
            *r = out[1];
            if sampled {
                peak = peak.max(input[0].abs()).max(input[1].abs());
            }
            self.at = (self.at + 1) % self.line.len();
            self.player.advance(step, current.mode);
        }
        self.host_sample = self.expected;
        if let Some(beat) = self.host_phase.as_mut() {
            *beat += left.len() as f64 * beats_per_sample;
        }
        if sampled {
            let phase = self.player.phase as f32;
            let bin = ((phase * WAVE_POINTS as f32) as usize).min(WAVE_POINTS - 1);
            self.display.peaks[bin].store(peak.min(1.).to_bits(), Ordering::Relaxed);
            self.display
                .pad
                .store(self.player.active as u32, Ordering::Relaxed);
            self.display
                .pad_phase
                .store(phase.to_bits(), Ordering::Relaxed);
            self.display.pad_pending.store(
                self.player.pending.map_or(u32::MAX, |p| p.0 as u32),
                Ordering::Relaxed,
            );
            self.display.frame.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn slot(&mut self, bank: usize, knob: i32) -> usize {
        if let Some((at_trigger, slot)) = self.midi_slots[bank] {
            if at_trigger == knob {
                return slot;
            }
            self.midi_slots[bank] = None;
        }
        knob as usize
    }
    fn read(&self, back: f64, cubic: bool) -> [f64; 2] {
        let d = back.max(0.);
        let a = d.floor() as usize;
        let frac = d - a as f64;
        let get = |n: usize| {
            if n < self.valid {
                self.line[(self.at + self.line.len() - n) % self.line.len()]
            } else {
                [0.; 2]
            }
        };
        let x = get(a);
        let y = get(a + 1);
        if cubic && frac > 0. && a > 0 && a + 2 < self.valid {
            // Four-point Lagrange delay read adapted from Tilr's TIME-12 Delay::read3 (GPL-3.0).
            let before = get(a - 1);
            let after = get(a + 2);
            let f = frac;
            let last = (f * f - 1.) / 6.;
            let next = (f + 1.) * 0.5 - last * 3.;
            let first = (f - 1.) * 0.5 - last;
            let current = last * 3. - f;
            return std::array::from_fn(|ch| {
                f * (first * before[ch] as f64
                    + current * x[ch] as f64
                    + next * y[ch] as f64
                    + last * after[ch] as f64)
                    + x[ch] as f64
            });
        }
        std::array::from_fn(|i| x[i] as f64 + (y[i] - x[i]) as f64 * frac)
    }
}

pub(super) fn curve_value(points: &[f64; 16], phase: f64, shape: i32) -> f64 {
    let position = (phase * 15.).clamp(0., 15.);
    if position == 15. {
        return points[15];
    }
    let at = (position as usize).min(14);
    let f = position - at as f64;
    let blend = match shape {
        1 => 0.,
        2 => f * f * (3. - 2. * f),
        _ => f,
    };
    points[at] + (points[at + 1] - points[at]) * blend
}
impl Unit for Time {
    const CLAP_CATEGORY: nih_plug::prelude::ClapFeature = nih_plug::prelude::ClapFeature::Utility;
    const SPEC: &'static Spec = &specs::TIME;
    const ID: &'static str = "com.mlstudio.timeshaper";
    const CLASS: [u8; 16] = *b"MLTimeShaper0001";
    const MIDI: MidiConfig = MidiConfig::Basic;
    fn plugin_params(&self, p: Arc<FxParams>) -> Arc<dyn Params> {
        Arc::new(PerformanceParams {
            base: p,
            bank: self.bank.clone(),
            rhythm: self.rhythm.clone(),
        })
    }
    fn receives_note_off(&self, p: &FxParams) -> bool {
        self.rhythm.enabled() || p.v(PERFORMANCE) != 0
    }
    fn trigger(&mut self, note: u8, p: &FxParams) {
        if self.rhythm.enabled() {
            if let 24..=31 = note { self.rhythm_audio.launch(usize::from(note - 24)); }
            return;
        }
        if p.v(PERFORMANCE) != 0 {
            if let 24..=39 = note {
                self.bank.refresh(&mut self.audio_bank);
                let bar = if p.v(LAUNCH_SYNC) == 1 {
                    self.host_phase.map(|beat| beat / self.bar_beats)
                } else {
                    None
                };
                self.player.knob = Some(p.v(PERFORMANCE_PAD) as usize);
                self.player
                    .press(usize::from(note - 24), bar, &self.audio_bank);
            }
            return;
        }
        if p.v(TRIGGER) == 1 {
            self.pending_midi = true;
        }
        match note {
            24..=59 => self.midi_slots[0] = Some((p.v(VOLUME_SLOT), (note - 24) as usize)),
            60..=95 => self.midi_slots[1] = Some((p.v(TIME_SLOT), (note - 60) as usize)),
            _ => {}
        }
    }
    fn release_note(&mut self, note: u8, _: &FxParams) {
        if self.rhythm.enabled() {
            if let 24..=31 = note { self.rhythm_audio.release(usize::from(note - 24)); }
            return;
        }
        if let 24..=39 = note {
            self.player.release(usize::from(note - 24));
        }
    }
    fn prepare(&mut self, rate: f32, p: &FxParams) {
        self.rate = rate as f64;
        self.line = vec![[0.; 2]; rate as usize * 24 + 8];
        self.rhythm_audio.prepare(rate);
        self.reset(p);
    }
    fn reset(&mut self, p: &FxParams) {
        self.rhythm_audio.reset();
        self.midi_slots = [None; 2];
        self.previous_delay = 0.;
        self.fade_remaining = 0;
        self.valid = 0;
        self.at = 0;
        self.phase = 0.;
        self.expected = None;
        self.host_phase = None;
        self.host_sample = None;
        self.mode = p.v(1) as f64;
        self.smoothing = p.v(3) as f64 / 1000.;
        self.smooth = [p.v(4) as f64 / 1000., 10f64.powf(p.v(5) as f64 / 200.)];
        self.levels = std::array::from_fn(|i| p.v(6 + i) as f64 / 1000.);
        self.trigger_mode = p.v(TRIGGER);
        self.triggered = self.trigger_mode == 0;
        self.pending_midi = false;
        self.trigger_mix = f64::from(u8::from(self.triggered));
        self.follower = 0.;
        self.above_threshold = false;
        self.sequence_pos = 0;
        self.player = PerformancePlayer::default();
        self.player.command = self.bank.command();
        self.display.phase.store(0, Ordering::Relaxed);
        self.display.current.store(0, Ordering::Relaxed);
        for peak in &self.display.peaks {
            peak.store(0, Ordering::Relaxed);
        }
        self.display.frame.fetch_add(1, Ordering::Relaxed);
    }
    fn transport(&mut self, t: &Transport) {
        self.bpm = t
            .tempo
            .filter(|v| v.is_finite())
            .unwrap_or(120.)
            .clamp(40., 300.);
        self.bar_beats = f64::from(t.time_sig_numerator.unwrap_or(4).max(1)) * 4.
            / f64::from(t.time_sig_denominator.unwrap_or(4).max(1));
        self.host_phase = if t.playing {
            t.pos_beats().filter(|v| v.is_finite())
        } else {
            None
        };
        self.host_sample = if t.playing { t.pos_samples() } else { None };
        if self.rhythm_audio.refresh(&self.rhythm) {
            let samples_per_beat = self.rate * 60. / self.bpm;
            let beat = self.host_phase.or_else(|| self.host_sample.map(|s| s as f64 / samples_per_beat));
            self.rhythm_audio.synchronize(beat, samples_per_beat);
            self.rhythm.bpm.store((self.bpm as f32).to_bits(), Ordering::Relaxed);
            self.rhythm.bar.store((self.bar_beats as f32).to_bits(), Ordering::Relaxed);
        }
    }
    fn audio(&mut self, l: &mut [f32], r: &mut [f32], p: &FxParams) {
        if self.rhythm_audio.refresh(&self.rhythm) {
            self.rhythm_audio.process(l, r, self.bpm, self.bar_beats, [p.v(4), p.v(5)],
                p.v(RHYTHM_LANE).clamp(0, 7) as usize, Some(&self.rhythm));
            return;
        }
        if p.v(PERFORMANCE) != 0 {
            self.audio_performance(l, r, p);
            return;
        }
        self.player.knob = None;
        let cycle = if p.v(25) != 0 {
            8.
        } else {
            CYCLES[p.v(0).clamp(0, 4) as usize]
        };
        let time_slot = self.slot(1, p.v(TIME_SLOT));
        let volume_slot = self.slot(0, p.v(VOLUME_SLOT));
        let sequence = p.v(SEQUENCE) as usize;
        let read_points = |is_time, slot, position| {
            let start = point_start(is_time, (slot + position) % 36);
            std::array::from_fn(|i| p.v(start + i) as f64 / 1000.)
        };
        let shape = p.v(24);
        let mode = p.v(1) as f64;
        let free = p.v(CLOCK) == 1;
        let step = if free {
            p.v(RATE_HZ) as f64 / 100. / self.rate
        } else {
            self.bpm / 60. / self.rate / cycle
        };
        let trigger = p.v(TRIGGER);
        if self.trigger_mode != trigger {
            self.trigger_mode = trigger;
            self.triggered = trigger == 0;
            self.above_threshold = false;
            self.follower = 0.;
            self.sequence_pos = 0;
        }
        let one_shot = trigger != 0 && p.v(ONE_SHOT) != 0;
        let threshold = 10f64.powf((-12. - 48. * p.v(SENSITIVITY) as f64 / 1000.) / 20.);
        let release = (-1. / (0.008 * self.rate)).exp();
        let phase_offset = p.v(PHASE_OFFSET) as f64 / 1000.;
        let depth = 2. * p.v(TIME_DEPTH) as f64 / 1000.;
        let cubic = p.v(INTERPOLATION) == 1;
        let draw = self.display.active.load(Ordering::Relaxed);
        let mut wave_peak = 0.0f32;
        if let (Some(pos), Some(expected)) = (self.host_sample, self.expected) {
            if pos != expected {
                self.valid = 0;
            }
        }
        self.expected = self.host_sample.map(|n| n + l.len() as i64);
        if !free && trigger == 0 {
            if let Some(beats) = self.host_phase {
                let cycles = beats / cycle;
                self.phase = cycles.rem_euclid(1.);
                self.sequence_pos = cycles.floor().rem_euclid(sequence as f64) as usize;
            }
        } else if trigger == 1 && self.pending_midi {
            self.phase = 0.;
            self.sequence_pos = 0;
            self.triggered = true;
        }
        self.pending_midi = false;
        self.sequence_pos %= sequence;
        let mut current = self.sequence_pos;
        let mut time = read_points(true, time_slot, current);
        let mut volume = read_points(false, volume_slot, current);
        let mut mapping = depth > 0. && time.iter().any(|v| *v > 0.);
        let length = 1. / step;
        let repeats = p.v(2) as f64;
        let slice = length / repeats;
        let smooth_target = p.v(3) as f64 / 1000.;
        let fade_frames = (self.rate * 0.005 * smooth_target).round() as usize;
        let coeff = 1. - (-1. / (0.005 * self.rate)).exp();
        let targets = [p.v(4) as f64 / 1000., 10f64.powf(p.v(5) as f64 / 200.)];
        for i in 0..l.len() {
            let x = [l[i], r[i]].map(|v| if v.is_finite() { v } else { 0. });
            let peak = x[0].abs().max(x[1].abs());
            if trigger == 2 {
                self.follower = (peak as f64).max(self.follower * release);
                if self.above_threshold {
                    self.above_threshold = self.follower > threshold * 0.5;
                } else if self.follower >= threshold {
                    self.above_threshold = true;
                    self.phase = 0.;
                    self.sequence_pos = 0;
                    self.triggered = true;
                }
            }
            if self.sequence_pos != current {
                current = self.sequence_pos;
                time = read_points(true, time_slot, current);
                volume = read_points(false, volume_slot, current);
                mapping = depth > 0. && time.iter().any(|v| *v > 0.);
            }
            if draw {
                wave_peak = wave_peak.max(peak);
            }
            let phase = if phase_offset == 0. {
                self.phase
            } else {
                (self.phase + phase_offset).rem_euclid(1.)
            };
            self.line[self.at] = x;
            self.valid = (self.valid + 1).min(self.line.len() - 1);
            for k in 0..2 {
                self.smooth[k] += coeff * (targets[k] - self.smooth[k]);
            }
            for (level, target) in self.levels.iter_mut().zip(volume) {
                *level += coeff * (target - *level);
            }
            let mut wet = x.map(|v| v as f64);
            self.mode += coeff * (mode - self.mode);
            self.smoothing += coeff * (smooth_target - self.smoothing);
            let smoothing = self.smoothing;
            if !mapping && self.mode > 1e-9 {
                let slice_phase = (phase + 1e-10).rem_euclid(1.) * repeats;
                let nr = slice_phase.floor();
                let frac = slice_phase.fract();
                wet = self.read(nr * slice, cubic);
                // Same adjacent-tap interpolation as B.Oops; bounds suppress unavailable startup history.
                if smoothing > 0. && frac < 0.5 * smoothing {
                    let old = self.read((nr - 1.).max(0.) * slice, cubic);
                    let f = 0.5 - frac / smoothing;
                    for ch in 0..2 {
                        wet[ch] += (old[ch] - wet[ch]) * f;
                    }
                } else if smoothing > 0. && frac > 1. - 0.5 * smoothing {
                    let next = self.read((nr + 1.) * slice, cubic);
                    let f = 0.5 - (1. - frac) / smoothing;
                    for ch in 0..2 {
                        wet[ch] += (next[ch] - wet[ch]) * f;
                    }
                }
            }
            let mut delay = 0.;
            if mapping {
                delay = curve_value(&time, phase, shape) * length * depth;
                wet = self.read(delay, cubic);
            } else {
                for ch in 0..2 {
                    wet[ch] = x[ch] as f64 + (wet[ch] - x[ch] as f64) * self.mode;
                }
            }
            if (delay - self.previous_delay).abs() > 64. {
                self.fade_from = self.previous_delay;
                self.fade_remaining = fade_frames;
            }
            self.previous_delay = delay;
            if self.fade_remaining > 0 && fade_frames > 0 {
                let old = self.read(self.fade_from, cubic);
                let blend = (self.fade_remaining as f64 / fade_frames as f64).min(1.);
                for ch in 0..2 {
                    wet[ch] += (old[ch] - wet[ch]) * blend;
                }
                self.fade_remaining -= 1;
            } else {
                self.fade_remaining = 0;
            }
            let level = envelope(&self.levels, phase, smoothing);
            self.trigger_mix += coeff * (f64::from(u8::from(self.triggered)) - self.trigger_mix);
            let mix = self.smooth[0] * self.trigger_mix;
            l[i] = ((x[0] as f64 + (wet[0] * level - x[0] as f64) * mix) * self.smooth[1]) as f32;
            r[i] = ((x[1] as f64 + (wet[1] * level - x[1] as f64) * mix) * self.smooth[1]) as f32;
            self.at = (self.at + 1) % self.line.len();
            if self.triggered {
                let next = self.phase + step;
                let crossed = next + 1e-10 >= 1.;
                if one_shot && crossed && self.sequence_pos + 1 == sequence {
                    self.triggered = false;
                } else {
                    if sequence != 1 && crossed {
                        self.sequence_pos = (self.sequence_pos + 1) % sequence;
                        self.phase = (next - 1.).max(0.);
                    } else {
                        self.phase = next.rem_euclid(1.);
                    }
                }
            }
        }
        self.host_sample = self.expected;
        if let Some(beat) = self.host_phase.as_mut() {
            *beat += l.len() as f64 * self.bpm / 60. / self.rate;
        }
        if draw {
            let position = (self.phase + phase_offset).rem_euclid(1.) as f32;
            let bin = ((position * WAVE_POINTS as f32) as usize).min(WAVE_POINTS - 1);
            self.display.peaks[bin].store(wave_peak.min(1.).to_bits(), Ordering::Relaxed);
            self.display
                .phase
                .store(position.to_bits(), Ordering::Relaxed);
            let slots = ((time_slot + self.sequence_pos) % 36)
                | (((volume_slot + self.sequence_pos) % 36) << 6);
            self.display.current.store(slots as u32, Ordering::Relaxed);
            self.display.frame.fetch_add(1, Ordering::Relaxed);
        }
    }
    fn panel(&self, p: Arc<FxParams>) -> Arc<dyn Extension> {
        Arc::new(Panel {
            p: p.clone(),
            simple: AtomicBool::new(true),
            time_page: AtomicBool::new(true),
            display: self.display.clone(),
            drag: Mutex::new(None),
            paint: AtomicBool::new(true),
            clipboard: Mutex::new(None),
            drawn_frame: AtomicU32::new(0),
            performance: PerformancePanel::new(p, self.bank.clone()),
            rhythm: self.rhythm.clone(),
            rhythm_editor: rhythm_ui::RhythmEditor::new(self.rhythm.clone()),
        })
    }
}
struct Panel {
    simple: AtomicBool,
    time_page: AtomicBool,
    p: Arc<FxParams>,
    display: Arc<TimeDisplay>,
    drag: Mutex<Option<Drag>>,
    paint: AtomicBool,
    clipboard: Mutex<Option<(bool, [i32; 16])>>,
    drawn_frame: AtomicU32,
    performance: PerformancePanel,
    rhythm: Arc<time_rhythm::Shared>,
    rhythm_editor: rhythm_ui::RhythmEditor,
}

#[derive(Default)]
struct PerformancePlayer {
    active: usize,
    phase: f64,
    pending: Option<(usize, f64)>,
    held: Option<(usize, usize)>,
    knob: Option<usize>,
    command: u64,
}

impl PerformancePlayer {
    fn launch(&mut self, slot: usize) {
        self.active = slot;
        self.phase = 0.;
        self.pending = None;
    }

    fn press(&mut self, slot: usize, position: Option<f64>, bank: &AudioBank) {
        let mode = bank.slots[slot].mode;
        if self.held.is_some_and(|(held, _)| held == slot) {
            return;
        }
        self.held = if mode == PlayMode::Hold {
            Some((slot, self.active))
        } else {
            None
        };
        if let Some(bar) = position.filter(|_| mode != PlayMode::Hold) {
            if (bar - bar.round()).abs() > 1e-9 {
                self.pending = Some((slot, bar.floor() + 1.));
                return;
            }
        }
        self.launch(slot);
    }

    fn release(&mut self, slot: usize) {
        if let Some((held, previous)) = self.held
            && held == slot
        {
            self.held = None;
            self.launch(previous);
        }
    }

    fn launch_due(&mut self, bar: Option<f64>) {
        if let Some((slot, due)) = self.pending
            && bar.is_none_or(|now| now + 1e-9 >= due)
        {
            self.launch(slot);
        }
    }

    fn advance(&mut self, step: f64, mode: PlayMode) {
        self.phase += step;
        if self.phase + 1e-10 >= 1. {
            if mode == PlayMode::Once && self.active != 0 {
                self.active = 0;
            }
            self.phase = (self.phase - 1.).max(0.);
        }
    }
}

struct Drag {
    start: usize,
    before: [i32; 16],
    values: [i32; 16],
    last: Option<(usize, i32)>,
    point: Option<usize>,
    context: Option<Arc<dyn GuiContext>>,
}

impl Panel {
    fn is_time(&self) -> bool {
        self.time_page.load(Ordering::Relaxed)
    }

    fn bank(&self) -> (usize, usize) {
        let param = if self.is_time() {
            TIME_SLOT
        } else {
            VOLUME_SLOT
        };
        (param, self.p.v(param) as usize)
    }

    fn values(&self, start: usize) -> [i32; 16] {
        std::array::from_fn(|i| self.p.v(start + i))
    }

    fn preview(&self, i: usize, value: i32) {
        let param = &self.p.p[i];
        self.p
            .live
            .set(param.as_ptr(), param.preview_normalized(value));
    }

    fn choose(&self, i: usize, value: i32, context: Option<&Arc<dyn GuiContext>>) {
        self.preview(i, value);
        if let Some(context) = context {
            let setter = ParamSetter::new(context.as_ref());
            let param = &self.p.p[i];
            setter.begin_set_parameter(param);
            setter.set_parameter(param, value);
            setter.end_set_parameter(param);
        }
    }

    fn apply(
        &self,
        start: usize,
        values: [i32; 16],
        before: [i32; 16],
        shape: Option<i32>,
        context: Option<&Arc<dyn GuiContext>>,
    ) {
        let points = values
            .into_iter()
            .zip(before)
            .enumerate()
            .filter_map(|(i, (v, old))| (v != old).then_some((start + i, v)));
        let changed_shape = shape.filter(|v| *v != self.p.v(24)).map(|v| (24, v));
        let mut edits = points.chain(changed_shape).peekable();
        if edits.peek().is_none() {
            return;
        }
        if let Some(context) = context {
            let mut state = context.get_state();
            for (i, v) in edits {
                state.params.insert(
                    self.p.spec.settings[i].id.into(),
                    nih_plug::wrapper::state::ParamValue::I32(v),
                );
            }
            context.set_state(state);
        } else {
            for (i, v) in edits {
                self.preview(i, v);
            }
        }
    }

    fn preset(&self, start: usize, kind: usize, context: Option<&Arc<dyn GuiContext>>) {
        let time = self.is_time();
        let values = std::array::from_fn(|i| {
            if time {
                let t = i as f64 / 15.;
                (1000.
                    * match kind {
                        0 => 0.,
                        1 => t,
                        2 => 0.25 * t * t,
                        _ => (i / 4) as f64 / 8.,
                    }) as i32
            } else {
                match kind {
                    0 => 1000,
                    1 => {
                        if i % 2 == 0 {
                            1000
                        } else {
                            0
                        }
                    }
                    2 => (i % 4) as i32 * 1000 / 3,
                    _ => 0,
                }
            }
        });
        self.apply(
            start,
            values,
            self.values(start),
            time.then_some(i32::from(kind == 3)),
            context,
        );
    }

    fn point(&self, x: f32) -> usize {
        let phase = ((x - view::GRAPH.x) / view::GRAPH.w).clamp(0., 1.);
        if self.is_time() {
            (phase * 15.).round() as usize
        } else {
            ((phase * 16.) as usize).min(15)
        }
    }

    fn finish(&self, cancel: bool) -> bool {
        let Some(drag) = self.drag.lock().unwrap().take() else {
            return false;
        };
        if cancel {
            for (i, (value, old)) in drag.values.into_iter().zip(drag.before).enumerate() {
                if value != old {
                    self.preview(drag.start + i, old);
                }
            }
        } else if let Some(i) = drag.point {
            if drag.values[i] != drag.before[i] {
                self.choose(drag.start + i, drag.values[i], drag.context.as_ref());
            }
        } else {
            self.apply(
                drag.start,
                drag.values,
                drag.before,
                None,
                drag.context.as_ref(),
            );
        }
        true
    }
}

impl Extension for Panel {
    fn animation_pending(&self) -> bool {
        if self.rhythm.enabled() {
            return self.rhythm_editor.pending();
        }
        self.display.active.load(Ordering::Relaxed)
            && self.display.frame.load(Ordering::Relaxed)
                != self.drawn_frame.load(Ordering::Relaxed)
    }

    fn render(
        &self,
        canvas: &mut Canvas,
        model: &dyn lemon_small_fx::view::Model,
        state: &lemon_small_fx::view::ViewState,
        hint: &str,
    ) -> Option<Vec<lemon_small_fx::view::Hit>> {
        let rhythm_visible = os_plugkit::visibility::time_shaper_rhythm();
        if self.rhythm.enabled() {
            self.display.active.store(false, Ordering::Relaxed);
            if rhythm_visible {
                return Some(self.rhythm_editor.render(canvas, model, state));
            }
            self.rhythm.display.store(false, Ordering::Relaxed);
            rhythm_ui::background(canvas);
            text(canvas, 18., 20., "ML Time Shaper");
            text(canvas, 18., 51., "Show the Rhythm editor in Settings > Visibility > Stock plugins.");
            return Some(Vec::new());
        }
        let visible = os_plugkit::visibility::time_shaper_visuals();
        let performance = self.p.v(PERFORMANCE) != 0;
        self.display
            .active
            .store(visible || performance, Ordering::Relaxed);
        let frame = self.display.frame.load(Ordering::Relaxed);
        self.drawn_frame.store(frame, Ordering::Relaxed);
        if self.simple.load(Ordering::Relaxed) {
            let steps = (!performance).then(|| {
                let active = self.display.current.load(Ordering::Relaxed);
                let (time, volume) = if frame == 0 {
                    (self.p.v(TIME_SLOT) as usize, self.p.v(VOLUME_SLOT) as usize)
                } else {
                    ((active & 63) as usize, ((active >> 6) & 63) as usize)
                };
                StepPreview {
                    time: self.values(point_start(true, time)),
                    volume: self.values(point_start(false, volume)),
                    interpolation: self.p.v(24),
                    phase: f32::from_bits(self.display.phase.load(Ordering::Relaxed)),
                }
            });
            let hits = self.performance.render_simple(
                canvas,
                model,
                state,
                &self.display,
                steps.as_ref(),
            );
            if rhythm_visible { rhythm_ui::open(canvas, state); }
            return Some(hits);
        }
        if performance {
            let hits = self
                .performance
                .render(canvas, model, state, hint, &self.display);
            ui::tabs(canvas, state, false);
            if rhythm_visible { rhythm_ui::open(canvas, state); }
            return Some(hits);
        }
        let time = self.is_time();
        let (_, slot) = self.bank();
        let playing = (visible && frame != 0).then(|| {
            let slots = self.display.current.load(Ordering::Relaxed);
            ((if time { slots } else { slots >> 6 }) & 63) as usize
        });
        let data = view::GraphData {
            time,
            values: self.values(point_start(time, slot)),
            slot,
            playing,
            paint: self.paint.load(Ordering::Relaxed),
            can_paste: self
                .clipboard
                .lock()
                .unwrap()
                .is_some_and(|(source, _)| source == time),
            waveform: visible.then(|| {
                std::array::from_fn(|i| {
                    f32::from_bits(self.display.peaks[i].load(Ordering::Relaxed))
                })
            }),
            phase: f32::from_bits(self.display.phase.load(Ordering::Relaxed)),
            advanced: os_plugkit::visibility::stock_dsp_controls(),
        };
        let hits = view::render(canvas, model, state, hint, &data);
        ui::switch(canvas, state, false);
        ui::tabs(canvas, state, false);
        if rhythm_visible { rhythm_ui::open(canvas, state); }
        Some(hits)
    }

    fn paint(&self, _: &mut Canvas, _: &dyn lemon_small_fx::view::Model) {}

    fn pointer_down(&self, x: f32, y: f32, button: lemon_small_fx::editor::Btn, mods: lemon_small_fx::editor::Mods, double: bool, context: Option<&Arc<dyn GuiContext>>) -> bool {
        if self.rhythm.enabled() && os_plugkit::visibility::time_shaper_rhythm() {
            if button == lemon_small_fx::editor::Btn::Left && double && !mods.alt
                && let Some(lane) = self.rhythm_editor.lane_launch(x, y) {
                self.choose(RHYTHM_LANE, lane as i32, context);
                return true;
            }
            if self.rhythm_editor.gesture(x, y, button, mods, double) { return true; }
        }
        button == lemon_small_fx::editor::Btn::Left && self.click(x, y, context)
    }

    fn click(&self, x: f32, y: f32, context: Option<&Arc<dyn GuiContext>>) -> bool {
        let rhythm = self.rhythm.enabled();
        let visible = os_plugkit::visibility::time_shaper_rhythm();
        if visible && if rhythm { rhythm_ui::CLASSIC.contains(x, y) } else { rhythm_ui::OPEN.contains(x, y) } {
            self.finish(false);
            self.performance.close();
            self.rhythm_editor.close();
            let before = self.rhythm.read();
            self.rhythm.replace(time_rhythm::Patch { enabled: !rhythm, ..before });
            self.rhythm.mark_edit(&before);
            return true;
        }
        if rhythm {
            return visible && self.rhythm_editor.click(x, y);
        }
        if ui::SIMPLE_TAB.contains(x, y) || ui::ADVANCED_TAB.contains(x, y) {
            let simple = ui::SIMPLE_TAB.contains(x, y);
            if self.simple.swap(simple, Ordering::Relaxed) != simple {
                if simple {
                    self.finish(false);
                    self.performance.close();
                } else {
                    self.performance.leave_simple(false);
                }
            }
            return true;
        }
        if self.simple.load(Ordering::Relaxed) {
            return self.performance.click_simple(x, y, context);
        }
        if ui::SWITCH.contains(x, y) {
            let enabled = self.p.v(PERFORMANCE) != 0;
            if enabled {
                self.performance.close();
            }
            self.choose(PERFORMANCE, i32::from(!enabled), context);
            return true;
        }
        if self.p.v(PERFORMANCE) != 0 {
            return self.performance.click(x, y, context);
        }
        let time = self.is_time();
        let (param, slot) = self.bank();
        let start = point_start(time, slot);
        if view::TIME.contains(x, y) || view::VOLUME.contains(x, y) {
            self.time_page
                .store(view::TIME.contains(x, y), Ordering::Relaxed);
        } else if view::PREV.contains(x, y) {
            self.choose(param, ((slot + 24) % 36) as i32, context);
        } else if view::NEXT.contains(x, y) {
            self.choose(param, ((slot + 12) % 36) as i32, context);
        } else if view::PAINT.contains(x, y) {
            self.paint.fetch_xor(true, Ordering::Relaxed);
        } else if view::COPY.contains(x, y) {
            *self.clipboard.lock().unwrap() = Some((time, self.values(start)));
        } else if view::PASTE.contains(x, y) {
            let clip = *self.clipboard.lock().unwrap();
            if let Some((_, values)) = clip.filter(|(source, _)| *source == time) {
                self.apply(start, values, self.values(start), None, context);
            }
        } else if view::ROTATE.contains(x, y) {
            let before = self.values(start);
            let mut values = before;
            values.rotate_right(1);
            self.apply(start, values, before, None, context);
        } else if let Some(kind) = (0..4).find(|&i| view::preset_rect(i).contains(x, y)) {
            self.preset(start, kind, context);
        } else if view::GRAPH.inset(-5.).contains(x, y) {
            let values = self.values(start);
            *self.drag.lock().unwrap() = Some(Drag {
                start,
                before: values,
                values,
                last: None,
                point: (!self.paint.load(Ordering::Relaxed)).then(|| self.point(x)),
                context: context.cloned(),
            });
            return self.moved(x, y);
        } else {
            return false;
        }
        true
    }

    fn moved(&self, x: f32, y: f32) -> bool {
        if self.rhythm.enabled() { return self.rhythm_editor.moved(x, y); }
        if self.simple.load(Ordering::Relaxed) {
            return false;
        }
        if self.p.v(PERFORMANCE) != 0 {
            return self.performance.moved(x, y);
        }
        let mut gesture = self.drag.lock().unwrap();
        let Some(drag) = gesture.as_mut() else {
            return false;
        };
        let i = drag.point.unwrap_or_else(|| self.point(x));
        let value = ((view::GRAPH.bottom() - y) / view::GRAPH.h * 1000.)
            .round()
            .clamp(0., 1000.) as i32;
        let (previous, old) = drag.last.unwrap_or((i, value));
        for point in previous.min(i)..=previous.max(i) {
            let v = if i == previous {
                value
            } else {
                old + (value - old) * (point as i32 - previous as i32)
                    / (i as i32 - previous as i32)
            };
            drag.values[point] = v;
            self.preview(drag.start + point, v);
        }
        drag.last = Some((i, value));
        true
    }

    fn dragging(&self) -> bool {
        if self.rhythm.enabled() { return self.rhythm_editor.dragging(); }
        self.drag.lock().unwrap().is_some() || self.performance.dragging()
    }

    fn release(&self, _: Option<&Arc<dyn GuiContext>>) -> bool {
        if self.rhythm.enabled() { return self.rhythm_editor.release(false); }
        self.finish(false) || self.performance.release()
    }

    fn character(&self, c: char) -> bool {
        if self.rhythm.enabled() { return c == '\u{1b}' && self.rhythm_editor.release(true); }
        if self.simple.load(Ordering::Relaxed) {
            return self.performance.simple_character(c);
        }
        (c == '\u{1b}' && self.finish(true)) || self.performance.character(c)
    }

    fn wheel(&self, x: f32, y: f32, notches: f32) -> bool {
        if self.rhythm.enabled() { return self.rhythm_editor.wheel(x, y, notches); }
        self.simple.load(Ordering::Relaxed) && self.performance.simple_wheel(x, y, notches)
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn text_input(&self, x: f32, y: f32) -> Option<(String, f32, f32)> {
        (!self.rhythm.enabled() && self.simple.load(Ordering::Relaxed))
            .then(|| self.performance.search_input(x, y))
            .flatten()
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn text_entered(&self, text: &str) {
        self.performance.search_entered(text);
    }

    fn take_state_edits(&self) -> Vec<String> {
        self.rhythm.edits()
    }

    #[cfg(windows)]
    fn take_file_drag(&self) -> Option<std::path::PathBuf> { self.rhythm_editor.take_file_drag() }

    fn accepts_files(&self) -> bool { true }
    fn file_dropped(&self, path: &std::path::Path) {
        if self.rhythm.enabled() && os_plugkit::visibility::time_shaper_rhythm() {
            self.rhythm_editor.import(path);
        }
    }

    fn editor_closed(&self) {
        self.rhythm_editor.close();
        self.display.active.store(false, Ordering::Relaxed);
        self.finish(false);
        self.performance.close();
        self.performance.leave_simple(true);
        self.simple.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod slot_tests {
    use super::*;

    fn set(p: &FxParams, i: usize, value: i32) {
        let param = &p.p[i];
        p.live.set(param.as_ptr(), param.preview_normalized(value));
    }

    #[test]
    fn midi_banks_are_independent_and_knob_changes_take_over() {
        let params = FxParams::new(&specs::TIME);
        let mut time = Time::default();
        time.rhythm.load(None);
        time.trigger(95, &params);
        time.trigger(25, &params);
        assert_eq!(time.slot(0, 0), 1);
        assert_eq!(time.slot(1, 0), 35);
        assert_eq!(time.slot(1, 3), 3);
        assert_eq!(time.slot(0, 0), 1);
        time.reset(&params);
        assert_eq!(time.slot(0, 0), 0);
    }

    #[test]
    fn free_rate_sequence_and_one_shot_restart_on_midi_or_audio() {
        let p = FxParams::new(&specs::TIME);
        set(&p, CLOCK, 1);
        set(&p, RATE_HZ, 200);
        set(&p, SEQUENCE, 2);
        set(&p, TRIGGER, 1);
        set(&p, ONE_SHOT, 1);
        set(&p, 3, 0);
        for i in 0..16 {
            set(&p, point_start(false, 0) + i, 0);
        }
        let mut time = Time::default();
        time.rhythm.load(None);
        time.prepare(8000., &p);
        time.bpm = 83.;
        let input = |time: &mut Time, n: usize, amplitude: f32| {
            let mut l = vec![amplitude; n];
            let mut r = l.clone();
            time.audio(&mut l, &mut r, &p);
            assert_eq!(l, r);
            l
        };
        assert_eq!(input(&mut time, 512, 0.25), vec![0.25; 512]);
        time.trigger(12, &p);
        let l = input(&mut time, 8000, 0.25);
        assert!(l[300..4000].iter().all(|v| v.abs() < 0.001));
        assert!(l[4300..8000].iter().all(|v| (v - 0.25).abs() < 0.001));
        assert!(!time.triggered);
        assert_eq!(input(&mut time, 512, 0.25), vec![0.25; 512]);
        time.trigger(12, &p);
        assert!(input(&mut time, 512, 0.25)[511].abs() < 0.001);
        assert_eq!(time.sequence_pos, 0);

        set(&p, TRIGGER, 2);
        set(&p, SEQUENCE, 1);
        time.reset(&p);
        assert_eq!(input(&mut time, 512, 0.005), vec![0.005; 512]);
        let l = input(&mut time, 4512, 0.25);
        assert!(l[300..4000].iter().all(|v| v.abs() < 0.001));
        assert!(l[4300..].iter().all(|v| (v - 0.25).abs() < 0.001));
        assert!(!time.triggered);
        input(&mut time, 1024, 0.);
        assert!(input(&mut time, 512, 0.25)[511].abs() < 0.001);
    }

    #[test]
    fn fractional_delay_interpolates_history_without_reading_future_samples() {
        let mut time = Time::default();
        time.rhythm.load(None);
        time.line = vec![[0.; 2]; 8];
        time.at = 7;
        time.valid = 8;
        for (i, sample) in time.line.iter_mut().enumerate() {
            let value = ((7 - i) * (7 - i)) as f32;
            *sample = [value, -value];
        }
        let at = 2.25;
        assert_eq!(time.read(at, false), [5.25, -5.25]);
        assert_eq!(time.read(at, true), [at * at, -at * at]);
        assert_eq!(time.read(0.5, true), time.read(0.5, false));
        time.valid = 3;
        assert_eq!(time.read(at, true), time.read(at, false));
    }

    #[test]
    fn performance_pads_quantize_hold_and_one_shot() {
        use crate::time_performance::{Curve, PerformanceParams};
        let p = Arc::new(FxParams::new(&specs::TIME));
        set(&p, PERFORMANCE, 1);
        set(&p, LAUNCH_SYNC, 1);
        set(&p, 3, 0);
        let mut time = Time::default();
        time.rhythm.load(None);
        time.prepare(8000., &p);
        let mut bank = time.bank.bank();
        bank.0[1].volume = Curve::flat(0.);
        bank.0[1].mode = PlayMode::Once;
        bank.0[2].volume = Curve::flat(0.5);
        bank.0[2].mode = PlayMode::Hold;
        assert!(bank.valid());
        time.bank.replace(bank.clone());
        let state = time.plugin_params(p.clone()).serialize_fields();
        let restored = PerformanceParams {
            base: p.clone(),
            bank: Arc::new(SharedBank::default()),
            rhythm: Arc::new(time_rhythm::Shared::default()),
        };
        restored.deserialize_fields(&state);
        assert_eq!(restored.bank.bank(), bank);
        time.host_phase = Some(3.75);
        set(&p, PERFORMANCE_PAD, 1);
        let mut left = vec![0.4; 1200];
        let mut right = vec![0.2; 1200];
        time.audio(&mut left, &mut right, &p);
        assert_eq!(left[998], 0.4);
        assert_eq!(left[1001], 0.);
        assert_eq!(right[1001], 0.);
        assert_eq!(time.player.active, 1);
        time.audio(&mut [0.4; 16000], &mut [0.2; 16000], &p);
        assert_eq!(time.player.active, 0);
        time.trigger(26, &p);
        let mut left = [0.4; 64];
        let mut right = [0.2; 64];
        time.audio(&mut left, &mut right, &p);
        assert_eq!(left, [0.2; 64]);
        assert_eq!(right, [0.1; 64]);
        time.release_note(26, &p);
        let mut left = [0.4; 64];
        time.audio(&mut left, &mut [0.2; 64], &p);
        assert_eq!(left, [0.4; 64]);
        assert_eq!(time.player.active, 0);
    }
}
