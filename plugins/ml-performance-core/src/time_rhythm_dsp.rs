// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::time_rhythm::*;
use lemon_small_fx::Sound;
use os_dsp::{frequency_shift::Hilbert, vocal_compressor::VocalCompressor};
use std::{f32::consts::TAU, sync::atomic::Ordering};

fn percent(value: u8) -> f32 {
    f32::from(value) * 0.01
}
fn db(value: f32) -> f32 {
    10f32.powf(value * 0.05)
}
fn peak(pair: [f32; 2]) -> f32 {
    pair[0].abs().max(pair[1].abs())
}

#[derive(Default)]
struct Line {
    buffer: Vec<[f32; 2]>,
    cursor: usize,
    valid: usize,
}
impl Line {
    fn prepare(&mut self, frames: usize) {
        self.buffer.resize(frames + 4, [0.; 2]);
        self.clear();
    }
    fn clear(&mut self) {
        self.cursor = 0;
        self.valid = 0;
    }
    fn push(&mut self, value: [f32; 2]) {
        self.buffer[self.cursor] = value;
        self.cursor += 1;
        if self.cursor == self.buffer.len() {
            self.cursor = 0;
        }
        self.valid = (self.valid + 1).min(self.buffer.len());
    }
    fn read(&self, back: f64, fallback: [f32; 2]) -> [f32; 2] {
        if back < 1. || back >= self.valid.saturating_sub(1) as f64 {
            return fallback;
        }
        let n = back as usize;
        let len = self.buffer.len();
        let newer = self.buffer[(self.cursor + len - n) % len];
        let older = self.buffer[(self.cursor + len - n - 1) % len];
        let fraction = (back - n as f64) as f32;
        [
            newer[0] + (older[0] - newer[0]) * fraction,
            newer[1] + (older[1] - newer[1]) * fraction,
        ]
    }
}

// Complementary split. Adding the three bands at unity reconstructs the input.
#[derive(Default)]
struct Split {
    low: [f32; 2],
    upper: [f32; 2],
}
impl Split {
    fn run(&mut self, input: [f32; 2], coeff: [f32; 2], count: usize) -> [[f32; 2]; BANDS] {
        for (channel, value) in input.into_iter().enumerate() {
            self.low[channel] += coeff[0] * (value - self.low[channel]);
            self.upper[channel] += coeff[1] * (value - self.upper[channel]);
        }
        if count == 2 {
            return [
                self.low,
                [input[0] - self.low[0], input[1] - self.low[1]],
                [0.; 2],
            ];
        }
        [
            self.low,
            [self.upper[0] - self.low[0], self.upper[1] - self.low[1]],
            [input[0] - self.upper[0], input[1] - self.upper[1]],
        ]
    }
}
fn coefficient(hz: f32, rate: f32) -> f32 {
    1. - (-TAU * hz.min(rate * 0.45) / rate).exp()
}

#[derive(Default)]
struct Voice {
    line: Line,
    shape_gain: f32,
    before: [f32; 2],
    last: [f32; 2],
    cross: f32,
    slice: (i64, usize, u8, Action),
    grain_phase: f64,
    filter: [[f32; 2]; 2],
}
impl Voice {
    fn clear(&mut self) {
        self.line.clear();
        self.shape_gain = 0.;
        self.last = [0.; 2];
        self.before = [0.; 2];
        self.cross = 0.;
        self.slice = (i64::MIN, 0, 0, Action::Gate);
        self.filter = [[0.; 2]; 2];
        self.grain_phase = 0.;
    }
    fn play(
        &mut self,
        input: [f32; 2],
        lane: &Lane,
        lane_index: usize,
        mut band: Band,
        chaos: (u8, u8, u32),
        beat: f64,
        duration: f64,
        samples_per_beat: f64,
    ) -> [f32; 2] {
        let (absolute, index, phase, _, width) = lane.position(beat, duration);
        let mut step = lane.steps[index];
        let (amount, scope, seed) = chaos;
        if amount > 0 {
            let random = step_noise(absolute, lane_index, seed);
            if random % 100 < u32::from(amount) {
                if scope & 1 != 0 {
                    step.on = random & 0x100 != 0 || step.on && random & 0x1000 != 0;
                    step.morph = (random >> 17) as u8 % 101;
                }
                if scope & 2 != 0 {
                    step.ratchets = 1 + (random >> 16) as u8 % 5;
                }
                if scope & 4 != 0 {
                    step.action = Action::ALL[((random >> 12) & 3) as usize];
                }
                if scope & 8 != 0 {
                    band.grain_pitch =
                        (band.grain_pitch + ((random >> 24) % 25) as i8 - 12).clamp(-24, 24);
                }
            }
        }
        let divisions = phase * f32::from(step.ratchets);
        let repeat = divisions.floor() as u8;
        let envelope = divisions.fract();
        let key = (absolute, lane_index, repeat, step.action);
        let step_frames = (width * samples_per_beat).max(1.);
        let edge_frames =
            (samples_per_beat * duration * (0.005 + 0.145 * f64::from(percent(band.edge))))
                .clamp(8., 2048.) as f32;
        if key != self.slice {
            self.slice = key;
            self.before = self.last;
            self.cross = 1.;
        }
        let pos = f64::from(phase) * step_frames;
        let local = f64::from(envelope) * step_frames / f64::from(step.ratchets);
        let sample = match step.action {
            Action::Gate => input,
            Action::Repeat => self.line.read(step_frames + pos - local, input),
            Action::Reverse => self.line.read(2. + pos + local, input),
            Action::Grain => self.grain(input, band, samples_per_beat * duration, lane_index),
        };
        self.line.push(input);
        let depth = percent(band.depth);
        let target = 1. - depth + depth * step.envelope(envelope);
        self.shape_gain += (target - self.shape_gain) / edge_frames;
        if (target - self.shape_gain).abs() < 1e-6 {
            self.shape_gain = target;
        }
        self.last = sample.map(|value| value * self.shape_gain);
        if self.cross > 0. && step.action != Action::Gate {
            for (channel, value) in self.last.iter_mut().enumerate() {
                *value += (self.before[channel] - *value) * self.cross;
            }
        }
        self.cross = (self.cross - edge_frames.recip()).max(0.);
        self.last
    }

    fn grain(&mut self, input: [f32; 2], band: Band, frames: f64, lane: usize) -> [f32; 2] {
        let size =
            (frames * (0.04 + 0.54 * f64::from(percent(band.grain_size)))).clamp(24., 12000.);
        let speed = 2f64.powf(f64::from(band.grain_pitch) / 12.);
        let position = self.grain_phase;
        self.grain_phase = (position + size.recip()).rem_euclid(65536.);
        let mut output = [0.; 2];
        for head in [position, position + 0.5] {
            let grain = head.floor() as u32;
            let phase = head.fract();
            let hash = grain
                .wrapping_add(1 + lane as u32 * 373)
                .wrapping_mul(2654435761);
            let jitter = f64::from(hash >> 16) / 65535.;
            let back = size
                * (1.
                    + speed
                    + (1. - speed) * phase
                    + jitter * f64::from(percent(band.scatter)) * 3.);
            let weight = (1. - (2. * phase - 1.).abs()) as f32;
            let pair = self.line.read(back, input);
            output[0] += pair[0] * weight;
            output[1] += pair[1] * weight;
        }
        output
    }
}

#[derive(Clone, Copy)]
struct Tone {
    g: f32,
    damping: f32,
    normal: f32,
    enabled: bool,
    mode: u8,
    grit: f32,
    gain: [f32; 2],
}
impl Tone {
    fn new(band: Band, rate: f32) -> Self {
        let hz = 55. * 365f32.powf(percent(band.cutoff));
        let g = (std::f32::consts::PI * hz.min(rate * 0.42) / rate).tan();
        let k = 2. - 1.75 * percent(band.resonance);
        let pan = f32::from(band.pan) * 0.01;
        let gain = db(f32::from(band.gain) * 0.25);
        Self {
            g,
            damping: k,
            normal: (1. + g * (g + k)).recip(),
            enabled: band.cutoff < 100 || band.resonance > 0 || band.filter != 0,
            mode: band.filter,
            grit: percent(band.grit),
            gain: [
                (1. - pan.max(0.)).sqrt() * gain,
                (1. + pan.min(0.)).sqrt() * gain,
            ],
        }
    }

    fn run(self, input: [f32; 2], state: &mut [[f32; 2]; 2]) -> [f32; 2] {
        let input = if self.grit > 0. {
            input.map(|v| v + ((v * (1. + 8. * self.grit)).tanh() - v) * self.grit)
        } else {
            input
        };
        let mut output = input;
        if self.enabled {
            for ((v, memory), value) in output.iter_mut().zip(state).zip(input) {
                let a = (memory[0] + self.g * (value - memory[1])) * self.normal;
                let b = memory[1] + self.g * a;
                *memory = [2. * a - memory[0], 2. * b - memory[1]];
                for value in memory {
                    if value.abs() < 1e-20 {
                        *value = 0.;
                    }
                }
                *v = match self.mode {
                    1 => a,
                    2 => value - a * self.damping - b,
                    _ => b,
                };
            }
        }
        [output[0] * self.gain[0], output[1] * self.gain[1]]
    }
}

#[derive(Default)]
struct Post {
    delay: Line,
    analytic: Hilbert,
    reject: Hilbert,
    phase: f64,
    delay_frames: f64,
    compressor: Option<VocalCompressor>,
    envelope: f32,
    dynamics_split: Split,
    band_level: [f32; 3],
    delay_tone: [f32; 2],
    hall: Option<Box<dyn Sound>>,
    shimmer: Voice,
    room_return: Line,
    wet_level: f32,
    reverb_level: f32,
}
impl Post {
    fn prepare(&mut self, rate: f32) {
        self.delay.prepare((rate * 6.) as usize);
        self.shimmer.line.prepare((rate * 0.3) as usize);
        self.room_return.prepare((rate * 0.11) as usize);
        self.compressor = Some(VocalCompressor::new(rate as u32));
        self.hall = Some((lemon_small_fx::hall::SPEC.sound)(
            rate as u32,
            &[240, 60, 250, 850, 120, 9600, 450, 300, 1000, 1000],
        ));
        self.analytic.prepare(f64::from(rate), 2.);
        self.reject.prepare(f64::from(rate), 2.);
        self.clear();
    }
    fn clear(&mut self) {
        self.delay.clear();
        self.shimmer.clear();
        self.room_return.clear();
        self.phase = 0.;
        self.delay_frames = 0.;
        self.wet_level = 0.;
        self.reverb_level = 0.;
        self.envelope = 0.;
        self.dynamics_split = Split::default();
        self.band_level = [0.; 3];
        self.delay_tone = [0.; 2];
        self.analytic.reset();
        self.reject.reset();
        if let Some(compressor) = &mut self.compressor {
            compressor.reset();
        }
        if let Some(hall) = &mut self.hall {
            hall.reset();
        }
    }

    fn run(
        &mut self,
        mut audio: [f32; 2],
        fx: Effects,
        room: [f32; 2],
        rate: f32,
        delay_frames: f64,
        fade: f32,
        comp_split: [f32; 2],
        delay_tone: f32,
        chunk_offset: usize,
    ) -> ([f32; 2], [f32; 2], f32) {
        if fx.compressor > 0 && fx.ott {
            let bands = self.dynamics_split.run(audio, comp_split, 3);
            audio = [0.; 2];
            let time = 0.75 + f32::from(fx.comp_time) * 0.04;
            for (i, band) in bands.into_iter().enumerate() {
                let magnitude = peak(band);
                let envelope = &mut self.band_level[i];
                let speed = if magnitude > *envelope { 1150. } else { 38. };
                *envelope += (magnitude - *envelope) * (speed / (rate * time)).min(1.);
                let inverse = 0.12 / (*envelope + 0.006);
                let gain = inverse.sqrt().clamp(0.18, 4.);
                let depth = percent(fx.compressor) * percent(fx.comp_bands[i]);
                let gain = 1. + (gain - 1.) * depth;
                audio[0] += band[0] * gain;
                audio[1] += band[1] * gain;
            }
        } else if fx.compressor > 0 {
            let strength = percent(fx.compressor);
            let input_peak = peak(audio);
            let time = 0.5 + f32::from(fx.comp_time) * 0.05;
            let speed = if input_peak > self.envelope {
                560.
            } else {
                33.
            };
            self.envelope += (input_peak - self.envelope) * (speed / (rate * time)).min(1.);
            let down = self.compressor.as_mut().map_or(1., |compressor| {
                if fx.auto_time {
                    compressor.gain(input_peak)
                } else {
                    compressor.gain_keyed(input_peak, self.envelope)
                }
            });
            let mut gain = 1. + (down - 1.) * strength;
            if fx.upward {
                let up = 0.12 / (self.envelope + 0.025);
                gain *= 1. + (up.clamp(1., 2.6) - 1.) * strength;
            }
            audio = audio.map(|value| value * gain);
        }
        if fx.compressor > 0 && fx.comp_out != 0 {
            audio = audio.map(|value| value * db(f32::from(fx.comp_out) * 0.25));
        }
        if fx.drive > 0 && fx.heat {
            let amount = percent(fx.drive);
            let drive = 1. + 8. * amount;
            let bias = f32::from(fx.bias) * 0.012;
            let blend = percent(fx.heat_mix) * amount;
            let neutral = heat(fx.heat_mode, bias);
            audio = audio.map(|value| {
                let driven = heat(fx.heat_mode, value.mul_add(drive, bias)) - neutral;
                value + (driven - value) * blend
            });
        }

        self.wet_level += (room[0] - self.wet_level) * fade;
        self.reverb_level += (room[1] - self.reverb_level) * fade;
        if self.delay_frames == 0. {
            self.delay_frames = delay_frames;
        }
        self.delay_frames += (delay_frames - self.delay_frames) * f64::from(fade);
        if self.wet_level > 1e-5 {
            let mut echo = self.delay.read(self.delay_frames, [0.; 2]);
            if fx.freq && fx.shift != 0 {
                let radians = self.phase * std::f64::consts::TAU;
                let (sin, cos) = radians.sin_cos();
                for (ch, value) in echo.iter_mut().enumerate() {
                    let [real, imag] = self.analytic.run(ch, [f64::from(*value), 0.]);
                    *value = self
                        .reject
                        .run(ch, [real * cos - imag * sin, real * sin + imag * cos])[0]
                        as f32;
                }
                self.phase =
                    (self.phase + f64::from(fx.shift) * 5. / f64::from(rate)).rem_euclid(1.);
            }
            let feed = percent(fx.feedback) * 0.91;
            if fx.delay_tone < 100 {
                for (tone, echo) in self.delay_tone.iter_mut().zip(echo) {
                    *tone += (echo - *tone) * delay_tone;
                }
            } else {
                self.delay_tone = echo;
            }
            let [l, r] = self.delay_tone;
            let feedback = if fx.ping {
                [(audio[0] + audio[1]) * 0.5 + r * feed, l * feed]
            } else {
                [audio[0] + l * feed, audio[1] + r * feed]
            };
            self.delay.push(feedback.map(|x| x.clamp(-8., 8.)));
            audio[0] += echo[0] * self.wet_level;
            audio[1] += echo[1] * self.wet_level;
        } else {
            self.delay.clear();
        }
        let send = if self.reverb_level > 1e-5 {
            let shimmer = percent(fx.shimmer);
            if shimmer > 0. {
                let history = self
                    .room_return
                    .read(f64::from(rate) * 0.07 - chunk_offset as f64, [0.; 2]);
                let octave = self.shimmer.grain(
                    history,
                    Band {
                        grain_pitch: fx.shimmer_pitch,
                        grain_size: 70,
                        ..Band::default()
                    },
                    f64::from(rate) * 0.07,
                    0,
                );
                self.shimmer.line.push(history);
                [
                    audio[0] + octave[0].tanh() * shimmer * 0.52,
                    audio[1] + octave[1].tanh() * shimmer * 0.52,
                ]
            } else {
                audio
            }
        } else {
            [0.; 2]
        };
        (audio, send, self.reverb_level)
    }
}

#[derive(Default)]
pub(crate) struct Engine {
    rate: f32,
    voices: [Voice; BANDS],
    split: Split,
    post: Post,
    global: [[f32; 2]; 2],
    revision: u64,
    patch: Patch,
    beat: f64,
    midi_lane: Option<usize>,
    seeked: bool,
    scope: (usize, usize, f32),
    control_tick: u8,
    modulation: [f32; Target::ALL.len()],
    lfo_offset: [f64; LFO_COUNT],
}
impl Engine {
    pub fn prepare(&mut self, rate: f32) {
        self.rate = rate;
        for voice in &mut self.voices {
            voice.line.prepare((rate * 10.) as usize);
        }
        self.post.prepare(rate);
        self.reset();
    }

    pub fn reset(&mut self) {
        self.beat = 0.;
        self.midi_lane = None;
        self.seeked = true;
        self.scope = (0, 0, 0.);
        self.control_tick = 0;
        self.modulation.fill(0.);
        self.lfo_offset = [0.; LFO_COUNT];
        for voice in &mut self.voices {
            voice.clear();
        }
        self.post.clear();
        self.split = Split::default();
        self.global = [[0.; 2]; 2];
    }

    pub fn synchronize(&mut self, beat: Option<f64>, samples_per_beat: f64) {
        if let Some(beat) = beat {
            let distance = (beat - self.beat).abs();
            if distance > 12. / samples_per_beat {
                self.reset();
            }
            if distance > 1e-8 {
                self.beat = beat;
            }
        }
    }

    pub fn launch(&mut self, lane: usize) {
        self.midi_lane = Some(lane);
    }
    pub fn release(&mut self, lane: usize) {
        if self.midi_lane == Some(lane) {
            self.midi_lane = None;
        }
    }
    pub fn refresh(&mut self, shared: &Shared) -> bool {
        let before = self.revision;
        let (enabled, split) = (self.patch.enabled, self.patch.band_count());
        shared.refresh(&mut self.revision, &mut self.patch);
        if enabled != self.patch.enabled || split != self.patch.band_count() {
            self.reset();
        } else if before != self.revision {
            self.control_tick = 0;
            self.modulation.fill(0.);
        }
        self.patch.enabled
    }
    pub fn use_patch(&mut self, patch: Patch) {
        self.patch = patch;
    }

    pub fn process(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        bpm: f64,
        bar: f64,
        output: [i32; 2],
        active: usize,
        shared: Option<&Shared>,
    ) {
        if self.rate == 0. {
            return;
        }
        let patch = &self.patch;
        let spb = f64::from(self.rate) * 60. / bpm;
        let durations: [f64; LANES] = std::array::from_fn(|i| patch.lanes[i].duration(bar));
        let lanes = if patch.multiband {
            patch.bands.map(|band| usize::from(band.lane))
        } else {
            [self.midi_lane.unwrap_or(active), 0, 0]
        };
        let count = patch.band_count();
        let solo = patch.bands[..count].iter().any(|band| band.solo);
        let split = patch
            .crossover
            .map(|hz| coefficient(f32::from(hz), self.rate));
        let master = db(output[1] as f32 * 0.1);
        let base_mix = output[0] as f32 * 0.001;
        let fade = 1. - (-160. / self.rate).exp();
        let delay_frames = (DIVISIONS[patch.fx.delay_rate as usize].1
            * spb
            * CLOCKS[patch.fx.delay_feel as usize].1)
            .min(f64::from(self.rate) * 5.9);
        let comp_split = [coefficient(190., self.rate), coefficient(2800., self.rate)];
        let delay_tone = coefficient(260. * 60f32.powf(percent(patch.fx.delay_tone)), self.rate);
        let mut meters = [0f32; BANDS];
        let mut route = self.modulation;
        let has_routes = patch
            .lanes
            .iter()
            .any(|lane| lane.route.target != Target::None)
            || patch
                .lfos
                .iter()
                .any(|lfo| lfo.route.target != Target::None)
            || patch
                .extra_routes
                .iter()
                .flatten()
                .any(|route| route.target != Target::None);
        if let Some(hall) = &mut self.post.hall {
            let fx = patch.fx;
            hall.set(&[
                i32::from(fx.decay),
                i32::from(fx.pre) * 10,
                450 - i32::from(fx.room_size) * 4,
                550 + i32::from(fx.room_size) * 6,
                120,
                9600,
                900 - i32::from(fx.damp) * 9,
                300,
                1000,
                1000,
            ]);
        }
        if let Some(compressor) = self.post.compressor.as_mut() {
            compressor.configure(20., 0.);
        }
        // Recalculate continuous filter and modulation coefficients at a sub-audio control rate.
        let mut band_parameters = patch.bands.map(|band| modulate_band(band, &route));
        let mut tones = band_parameters.map(|band| Tone::new(band, self.rate));
        let display = shared.filter(|shared| shared.display.load(Ordering::Relaxed));
        for (left, right) in left.chunks_mut(64).zip(right.chunks_mut(64)) {
            let count_frames = left.len().min(right.len());
            let mut sends = [[0.; 64]; 2];
            let mut balances = [0.; 64];
            for (index, (left, right)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
                if has_routes && self.control_tick == 0 {
                    let previous = route;
                    route.fill(0.);
                    for (i, lane) in patch.lanes.iter().enumerate() {
                        let more = patch.extra_routes[i];
                        if lane.route.target != Target::None
                            || more.iter().any(|r| r.target != Target::None)
                        {
                            let value = lane.voice(self.beat, durations[i]);
                            add_route(&mut route, lane.route, value);
                            for entry in more {
                                add_route(&mut route, entry, value);
                            }
                        }
                    }
                    for (i, lfo) in patch.lfos.into_iter().enumerate() {
                        let more = patch.extra_routes[LANES + i];
                        if lfo.route.target != Target::None
                            || more.iter().any(|r| r.target != Target::None)
                        {
                            let period = match lfo.rate {
                                6..=8 => bar * f64::from(1 << (lfo.rate - 6)),
                                _ => DIVISIONS[lfo.rate as usize].1,
                            };
                            let rate = previous[Target::Lfo1Rate as usize + i].clamp(-0.8, 2.);
                            self.lfo_offset[i] = (self.lfo_offset[i]
                                + f64::from(rate) * 16. / (spb * period))
                                .rem_euclid(1.);
                            let phase = (self.beat / period
                                + self.lfo_offset[i]
                                + f64::from(percent(lfo.phase)))
                            .rem_euclid(1.) as f32;
                            let value = lfo.shape.at(phase);
                            add_route(&mut route, lfo.route, value);
                            for entry in more {
                                add_route(&mut route, entry, value);
                            }
                        }
                    }
                    for i in 0..count {
                        let band = modulate_band(patch.bands[i], &route);
                        band_parameters[i] = band;
                        tones[i] = Tone::new(band, self.rate);
                    }
                }
                let input = [*left, *right].map(|value| if value.is_finite() { value } else { 0. });
                if let Some(shared) = display {
                    let (cursor, count, maximum) = &mut self.scope;
                    *maximum = maximum.max(peak(input));
                    *count += 1;
                    if *count >= (self.rate / 120.) as usize {
                        shared.wave[*cursor].store(maximum.min(1.).to_bits(), Ordering::Relaxed);
                        *cursor = (*cursor + 1) % SCOPE_POINTS;
                        *count = 0;
                        *maximum = 0.;
                        shared.wave_cursor.store(*cursor as u32, Ordering::Relaxed);
                    }
                }
                let source = if patch.multiband {
                    self.split.run(input, split, count)
                } else {
                    [input, [0.; 2], [0.; 2]]
                };
                let chaos = nudge(patch.chaos_amount, route[Target::Chaos as usize]);
                let mut wet = [0.; 2];
                let mut gate = 0f32;
                for i in 0..count {
                    let band = band_parameters[i];
                    let index = lanes[i];
                    let voice = &mut self.voices[i];
                    if self.seeked {
                        voice.shape_gain = patch.lanes[index].voice(self.beat, durations[index]);
                    }
                    let mut sample = voice.play(
                        source[i],
                        &patch.lanes[index],
                        index,
                        band,
                        (chaos, patch.chaos_scope, patch.seed),
                        self.beat,
                        durations[index],
                        spb,
                    );
                    if band.bypass {
                        sample = source[i];
                    } else {
                        let tone = if patch.global_filter {
                            Tone {
                                enabled: false,
                                grit: 0.,
                                ..tones[i]
                            }
                        } else {
                            tones[i]
                        };
                        sample = tone.run(sample, &mut voice.filter);
                        let balance = percent(band.mix);
                        for (x, dry) in sample.iter_mut().zip(source[i]) {
                            *x = dry + (*x - dry) * balance;
                        }
                    }
                    if !solo || band.solo {
                        gate = gate.max(voice.shape_gain);
                        wet[0] += sample[0];
                        wet[1] += sample[1];
                        meters[i] = meters[i].max(peak(sample));
                    }
                }
                if patch.global_filter {
                    wet = Tone {
                        gain: [1.; 2],
                        ..tones[0]
                    }
                    .run(wet, &mut self.global);
                }
                let mut fx = patch.fx;
                fx.drive = nudge(fx.drive, route[Target::Drive as usize]);
                fx.feedback = nudge(fx.feedback, route[Target::Feedback as usize]).min(90);
                fx.compressor = nudge(fx.compressor, route[Target::Compressor as usize]);
                fx.shimmer = nudge(fx.shimmer, route[Target::Shimmer as usize]);
                let active_step = (self.beat / durations[lanes[0]]).floor() as i64;
                let throw = if patch.chaos_scope & 16 != 0
                    && chaos > 0
                    && step_noise(active_step, lanes[0], patch.seed ^ 0xef56) % 100
                        < u32::from(chaos)
                {
                    f32::from(chaos) * 0.002
                } else {
                    0.
                };
                let (wet, send, reverb) = self.post.run(
                    wet,
                    fx,
                    [
                        (percent(fx.delay) + route[Target::Delay as usize] + throw).clamp(0., 1.),
                        (percent(fx.reverb) + route[Target::Reverb as usize] + throw * 0.6)
                            .clamp(0., 1.),
                    ],
                    self.rate,
                    delay_frames,
                    fade,
                    comp_split,
                    delay_tone,
                    index,
                );
                sends[0][index] = send[0];
                sends[1][index] = send[1];
                let mix = if base_mix == 0. {
                    0.
                } else {
                    (base_mix + route[Target::Mix as usize]).clamp(0., 1.)
                };
                *left = input[0] + (wet[0] * master - input[0]) * mix;
                *right = input[1] + (wet[1] * master - input[1]) * mix;
                balances[index] = mix * master * reverb * if fx.gated_room { gate } else { 1. };
                self.seeked = false;
                self.beat += spb.recip();
                self.control_tick = (self.control_tick + 1) & 15;
            }
            if self.post.reverb_level > 1e-5
                && let Some(hall) = &mut self.post.hall
            {
                let [l, r] = &mut sends;
                hall.process(&mut l[..count_frames], &mut r[..count_frames]);
                for (index, (left, right)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
                    self.post.room_return.push([l[index], r[index]]);
                    *left += l[index] * balances[index];
                    *right += r[index] * balances[index];
                }
            }
        }
        self.modulation = route;
        if let Some(shared) = shared {
            shared.capture.push(self.rate as u32, left, right);
        }
        if let Some(shared) = display {
            for i in 0..LANES {
                let (_, index, _, _, _) = patch.lanes[i].position(self.beat, durations[i]);
                shared.phase[i].store(index as u32, Ordering::Relaxed);
            }
            for (index, value) in meters.into_iter().enumerate() {
                shared.peak[index].store(value.to_bits(), Ordering::Relaxed);
            }
            for (slot, value) in shared.modulation.iter().zip(route) {
                slot.store(value.to_bits(), Ordering::Relaxed);
            }
            shared.frame.fetch_add(1, Ordering::Relaxed);
        }
    }
}

fn modulate_band(mut band: Band, route: &[f32; Target::ALL.len()]) -> Band {
    band.cutoff = nudge(band.cutoff, route[Target::Cutoff as usize]);
    band.resonance = nudge(band.resonance, route[Target::Resonance as usize]);
    band.pan = (f32::from(band.pan) + route[Target::Pan as usize] * 100.).clamp(-100., 100.) as i8;
    band.gain = (f32::from(band.gain) + route[Target::Gain as usize] * 48.).clamp(-100., 48.) as i8;
    band.grain_size = nudge(band.grain_size, route[Target::GrainSize as usize]);
    band.grain_pitch = (f32::from(band.grain_pitch) + route[Target::GrainPitch as usize] * 24.)
        .clamp(-24., 24.) as i8;
    band.scatter = nudge(band.scatter, route[Target::Scatter as usize]);
    band.grit = nudge(band.grit, route[Target::Grit as usize]);
    band.depth = nudge(band.depth, route[Target::Depth as usize]);
    band.mix = nudge(band.mix, route[Target::BandMix as usize]);
    band
}

fn nudge(base: u8, amount: f32) -> u8 {
    (f32::from(base) + 100. * amount).clamp(0., 100.) as u8
}
fn step_noise(step: i64, lane: usize, seed: u32) -> u32 {
    let key =
        (step as u32).wrapping_mul(0x9e3779b9) ^ (lane as u32).wrapping_mul(0x85ebca6b) ^ seed;
    let product = (key ^ (key >> 16)).wrapping_mul(0x7feb352d);
    let product = (product ^ (product >> 15)).wrapping_mul(0x846ca68b);
    product ^ (product >> 16)
}

fn heat(mode: u8, x: f32) -> f32 {
    match mode {
        1 => x / (1. + 0.7 * x.abs()),
        2 => (x / 1.4).clamp(-1., 1.) * (1.5 - 0.5 * (x / 1.4).clamp(-1., 1.).powi(2)),
        3 => x.clamp(-1., 1.),
        4 => {
            if x >= 0. {
                (x * 1.3).tanh()
            } else {
                (x * 0.65).tanh() * 0.72
            }
        }
        5 => (x * 3.).tanh() * (1. - 0.1 / (x.abs() + 0.12)),
        6 => 1. - ((x + 1.).rem_euclid(4.) - 2.).abs(),
        7 => x.tanh() * 0.8 + (x * 0.32).tanh() * 0.2,
        8 => x.clamp(-1.57, 1.57).sin(),
        9 => x.tanh() * 0.7 + x.abs().tanh() * 0.3,
        _ => x.tanh(),
    }
}

fn add_route(values: &mut [f32], route: Route, value: f32) {
    if route.target == Target::None {
        return;
    }
    let value = if route.bipolar {
        2. * value - 1.
    } else {
        value
    };
    values[route.target as usize] += value * f32::from(route.depth) * 0.01;
}
