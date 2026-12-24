// Copyright (C) 2020 Morgan Mitchell
// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Real-time adaptation of Pitcher (MIT), Morgan Mitchell, copyright 2020.
//! The tuning table, nearest-address replay, midtread quantizer and DAC hold
//! are derived from pitcher/core.py. See the bundled third-party notices.
use super::{Engine, PAD_COUNT, Pad, rj950};
use std::sync::Arc;

pub const HARDWARE_RATE: f32 = 26_040.0;
pub const ROOT_KEY: u8 = 36;
const DOWN: [f32; 9] = [
    1.0, 1.0565268, 1.1215357, 1.1834836, 1.2532284, 1.331044, 1.4039714, 1.502802, 1.5766736,
];

pub fn playback_rate(tune: f32, vintage: bool) -> f32 {
    if !vintage {
        return 2.0_f32.powf(tune / 12.0);
    }
    // Pitcher's positive steps and measured negative steps, interpolated for the fader.
    if tune >= 0.0 {
        return 1.029_302_2_f32.powf(tune);
    }
    let span = -tune;
    let i = (span.floor() as usize).min(DOWN.len() - 2);
    (DOWN[i] + (DOWN[i + 1] - DOWN[i]) * (span - i as f32)).recip()
}

pub fn quantize(value: f32, bits: f32) -> f32 {
    let levels = 2.0_f32.powf(bits - 1.0);
    (value * levels).round().clamp(-levels, levels - 1.0) / levels
}

pub(super) fn saturate(input: f32, drive: f32) -> f32 {
    (drive * input).clamp(-5.0, 5.0).tanh()
}

pub(super) fn resonant_lowpass(
    poles: &mut [f32; 4], input: f32, cutoff: f32, resonance: f32, rate: f32,
) -> f32 {
    let hz = cutoff.clamp(30.0, 0.44 * rate);
    let g = 1.0 - (-std::f32::consts::TAU * hz / rate).exp();
    let mut x = (input - resonance * 3.55 * poles[3]).tanh();
    for stage in poles {
        *stage += g * (x - *stage);
        x = *stage;
    }
    x
}

#[derive(Clone)]
pub(super) struct Audio {
    pub sample: Arc<os_engine::Sample>,
    pub name: String,
    peaks: Vec<Vec<(f32, f32)>>,
}

impl Audio {
    const PEAK_BLOCK: usize = 32;

    pub fn new(sample: Arc<os_engine::Sample>, name: String) -> Self {
        let mut peaks = vec![
            (0..sample.frames())
                .step_by(Self::PEAK_BLOCK)
                .map(|start| {
                    Self::raw_peaks(
                        &sample,
                        start,
                        (start + Self::PEAK_BLOCK).min(sample.frames()),
                    )
                })
                .collect::<Vec<_>>(),
        ];
        while peaks.last().is_some_and(|level| level.len() > 1) {
            let combined = peaks
                .last()
                .unwrap()
                .chunks(2)
                .map(|pair| Self::join(pair[0], *pair.last().unwrap()))
                .collect();
            peaks.push(combined);
        }
        Self {
            sample,
            name,
            peaks,
        }
    }

    fn join((lo, hi): (f32, f32), (a, b): (f32, f32)) -> (f32, f32) {
        (lo.min(a), hi.max(b))
    }

    pub fn mono(&self, frame: usize) -> f32 {
        (self.sample.left[frame] + self.sample.right[frame]) * 0.5
    }

    fn raw_peaks(sample: &os_engine::Sample, start: usize, end: usize) -> (f32, f32) {
        sample.left[start..end]
            .iter()
            .zip(&sample.right[start..end])
            .map(|(l, r)| (l + r) * 0.5)
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), v| {
                (lo.min(v), hi.max(v))
            })
    }

    pub fn peaks(&self, start: usize, end: usize) -> (f32, f32) {
        let mut cursor = start;
        let mut result = (f32::INFINITY, f32::NEG_INFINITY);
        let edge = (cursor.div_ceil(Self::PEAK_BLOCK) * Self::PEAK_BLOCK).min(end);
        if cursor < edge {
            result = Self::raw_peaks(&self.sample, cursor, edge);
            cursor = edge;
        }
        while cursor + Self::PEAK_BLOCK <= end {
            let index = cursor / Self::PEAK_BLOCK;
            let blocks = (end - cursor) / Self::PEAK_BLOCK;
            let level = index.trailing_zeros().min(blocks.ilog2()) as usize;
            result = Self::join(result, self.peaks[level][index >> level]);
            cursor += Self::PEAK_BLOCK << level;
        }
        if cursor < end {
            result = Self::join(result, Self::raw_peaks(&self.sample, cursor, end));
        }
        result
    }
}

pub(super) fn attack_seconds(pad: Pad, engine: Engine, resonance: f32) -> f32 {
    pad.attack.unwrap_or_else(|| match engine {
        Engine::Sp1200 => 0.0,
        Engine::S950 => rj950::attack(resonance),
    })
}

fn attack_gain(elapsed: f32, pad: Pad, engine: Engine, resonance: f32) -> f32 {
    let seconds = attack_seconds(pad, engine, resonance);
    if seconds == 0.0 {
        return 1.0;
    }
    (elapsed / seconds).min(1.0)
}

pub(super) fn decay_gain(elapsed: f32, decay: f32) -> f32 {
    let decay = decay.max(f32::EPSILON);
    (-2.0 * elapsed / decay).exp() * ((decay + 0.006 - elapsed) / 0.006).clamp(0.0, 1.0)
}

fn decay_time(pad: Pad, duration: f32, trimmed: bool) -> f32 {
    if trimmed { pad.decay.min(duration) } else { pad.decay }
}

pub(super) fn preview_gain(
    pad: Pad,
    engine: Engine,
    resonance: f32,
    vintage: bool,
    position: f32,
    length: f32,
    sample_rate: f32,
    trimmed: bool,
) -> f32 {
    let speed = match engine {
        Engine::Sp1200 => playback_rate(pad.tune, vintage),
        Engine::S950 => rj950::speed(pad.tune),
    };
    let duration = length / (speed * sample_rate);
    let elapsed = if pad.reverse {
        1.0 - position
    } else {
        position
    } * duration;
    let tail = match engine {
        Engine::Sp1200 => 0.008,
        Engine::S950 => 0.004,
    };
    attack_gain(elapsed, pad, engine, resonance)
        * decay_gain(elapsed, decay_time(pad, duration, trimmed))
        * ((duration - elapsed) / tail).clamp(0.0, 1.0)
}

#[derive(Clone)]
pub(super) struct Region {
    pub audio: Arc<Audio>,
    pub capture: Option<Arc<rj950::Capture>>,
    pub start: f32,
    pub end: f32,
    pub trimmed: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Clock {
    pub rate: f32,
    pub drive: f32,
    pub bits: f32,
    pub vintage: bool,
}

#[derive(Default)]
pub(super) struct Voice {
    region: Option<Region>,
    elapsed: f32,
    last_address: u32,
    held: f32,
    poles: [f32; 4],
    s950: super::s950::Filter,
    rj_output: rj950::Output,
    release_at: Option<f32>,
    pad: usize,
    note: Option<(u8, f32)>,
    gain: f32,
    age: u64,
}

impl Voice {
    pub fn start(&mut self, region: Region, pad: usize, velocity: f32, age: u64) {
        *self = Self {
            region: Some(region),
            pad,
            gain: velocity.clamp(0.0, 1.0).sqrt(),
            age,
            last_address: u32::MAX,
            ..Self::default()
        };
    }

    pub fn play_note(&mut self, note: u8, tune: f32) {
        self.note = Some((note, tune));
    }

    pub fn active_note(&self) -> Option<u8> {
        self.region.as_ref()?;
        self.note.map(|(note, _)| note)
    }

    pub fn priority(&self) -> (bool, u64) {
        (self.region.is_some() && self.release_at.is_none(), self.age)
    }

    pub fn chokes(&self, pad: usize, sliced: bool) -> bool {
        self.region.is_some() && (self.pad == pad || sliced)
    }

    pub fn release(&mut self) {
        self.release_at.get_or_insert(self.elapsed);
    }

    fn capture(sample: &os_engine::Sample, position: f32, clock: &Clock) -> f32 {
        let n = sample.frames();
        let scale = (clock.rate / sample.rate as f32).min(1.0);
        let base = position.floor() as isize;
        let frac = position - base as f32;
        // Eight-tap windowed-sinc acquisition. Pitch stepping uses the quantized samples
        // after this stage, so the input filter does not clean up the playback aliases.
        let cutoff = scale * 0.89;
        let mut sum = 0.0;
        let mut norm = 0.0;
        for i in -3..=4 {
            let d = i as f32 - frac;
            let phase = std::f32::consts::PI * cutoff * d;
            let sinc = if phase.abs() < 1.0e-5 {
                1.0
            } else {
                phase.sin() / phase
            };
            let window = (1.0 - (d * 0.25).powi(2)).max(0.0);
            let weight = sinc * window * window;
            let k = (base + i).clamp(0, n as isize - 1) as usize;
            sum += weight * (sample.left[k] + sample.right[k]) * 0.5;
            norm += weight;
        }
        let v = sum / norm.max(0.001);
        // The level enters the modeled A/D stage and clips before quantization.
        saturate(v, clock.drive)
    }

    pub fn run(
        &mut self,
        controls: &[Pad; PAD_COUNT],
        clock: &Clock,
        host_rate: f32,
        cutoff: f32,
        resonance: f32,
        filter: bool,
    ) -> (f32, u32) {
        let Some(r) = &self.region else {
            return (0.0, 0);
        };
        let mut p = controls[self.pad];
        if let Some((_, tune)) = self.note {
            p.tune = tune;
        }
        if r.capture.is_some() {
            return self.run_rj950(p, clock, host_rate, cutoff, resonance, filter);
        }
        let sample = &r.audio.sample;
        // The keyboard uses musical semitones. Its samples still pass through
        // the SP-1200 address, capture, quantization and filter path below.
        let speed = playback_rate(p.tune, clock.vintage && self.note.is_none());
        let span = r.end - r.start;
        let played_frames = self.elapsed * speed * sample.rate as f32;
        let released = if self.note.is_some() {
            self.release_at
                .map_or(1.0, |at| (1.0 - (self.elapsed - at) / 0.004).max(0.0))
        } else {
            1.0
        };
        if released <= 0.0 || played_frames >= span || self.elapsed >= p.decay + 0.006 {
            self.region = None;
            return (0.0, 0);
        }
        let digitized = (self.elapsed * clock.rate).floor() * speed;
        let address = if clock.vintage {
            digitized.round()
        } else {
            digitized.floor()
        } as u32;
        let frame = sample.rate as f32 / clock.rate;
        let position = |address: u32| {
            let offset = (address as f32 * frame).clamp(0.0, (span - 1.0).max(0.0));
            if p.reverse {
                r.end - 1.0 - offset
            } else {
                r.start + offset
            }
        };
        if self.last_address != address {
            self.held = Self::capture(sample, position(address), clock);
            self.last_address = address;
        }
        let mut x = quantize(self.held, clock.bits);
        if !clock.vintage {
            let next = quantize(
                Self::capture(sample, position(address + 1), clock),
                clock.bits,
            );
            x += digitized.fract() * (next - x);
        }
        if filter && p.use_s950 {
            self.poles.fill(0.0);
            x = self.s950.run(x, p.s950, host_rate);
        } else if filter {
            self.s950.reset();
            // Bounded four-pole resonant low-pass, with independent state for each voice.
            x = resonant_lowpass(&mut self.poles, x, cutoff * p.filter, resonance, host_rate);
        }
        if !filter {
            self.poles.fill(0.0);
            self.s950.reset();
        }
        let last = ((span - played_frames) / (sample.rate as f32 * speed * 0.008)).clamp(0.0, 1.0);
        let attack = attack_gain(self.elapsed, p, Engine::Sp1200, resonance);
        let envelope = decay_gain(self.elapsed, decay_time(p, span / (sample.rate as f32 * speed), r.trimmed));
        self.elapsed += host_rate.recip();
        (
            x * p.level * self.gain * last * attack * envelope * released,
            1 << self.pad,
        )
    }
    fn run_rj950(
        &mut self,
        pad: Pad,
        clock: &Clock,
        host_rate: f32,
        cutoff: f32,
        attack: f32,
        filter: bool,
    ) -> (f32, u32) {
        let Some(region) = &self.region else {
            return (0.0, 0);
        };
        let Some(capture) = &region.capture else {
            return (0.0, 0);
        };
        let rate = capture.rate as f32;
        let scale = rate / region.audio.sample.rate as f32;
        let start = region.start * scale;
        let end = (region.end * scale).min(capture.pcm.len() as f32);
        let speed = rj950::speed(pad.tune);
        let offset = self.elapsed * rate * speed;
        let tail = ((end - start - offset) / (rate * speed * 0.004)).clamp(0.0, 1.0);
        let released = self
            .release_at
            .map_or(1.0, |at| (1.0 - (self.elapsed - at) / 0.004).max(0.0));
        if tail <= 0.0 || released <= 0.0 || self.elapsed >= pad.decay + 0.006 {
            self.region = None;
            return (0.0, 0);
        }
        let cursor = if pad.reverse {
            end - 1.0 - offset
        } else {
            start + offset
        }
        .max(0.0);
        let i = cursor.floor() as usize;
        let mut pcm = capture.at(i, clock.drive, clock.bits);
        if clock.vintage {
            let next = capture.at(i + 1, clock.drive, clock.bits);
            pcm += (next - pcm) * cursor.fract();
        }
        pcm = self.rj_output.run(
            pcm,
            rate * speed,
            host_rate,
            (filter && pad.use_s950).then_some(pad.s950),
            filter.then_some(cutoff * pad.filter),
        );
        let envelope = attack_gain(self.elapsed, pad, Engine::S950, attack)
            * decay_gain(self.elapsed, decay_time(pad, (end - start) / (rate * speed), region.trimmed));
        self.elapsed += host_rate.recip();
        (
            pcm * pad.level.powf(1.6) * self.gain.powi(2) * tail * released * envelope,
            1 << self.pad,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pad_s950_cutoff_is_independent() {
        let sample: Vec<_> = (0..26_040)
            .map(|n| (std::f32::consts::TAU * 4_000.0 * n as f32 / HARDWARE_RATE).sin() * 0.4)
            .collect();
        let audio = Arc::new(Audio::new(
            Arc::new(os_engine::Sample {
                rate: HARDWARE_RATE as u32,
                right: sample.clone(),
                left: sample,
            }),
            "filter fixture".into(),
        ));
        let region = Region {
            audio,
            capture: None,
            start: 0.0,
            end: HARDWARE_RATE,
            trimmed: false,
        };
        let mut controls = [Pad::default(); PAD_COUNT];
        controls[0].use_s950 = true;
        controls[0].s950 = 42;
        controls[1].use_s950 = true;
        controls[1].s950 = 99;
        let mut pair = [Voice::default(), Voice::default()];
        pair[0].start(region.clone(), 0, 1.0, 1);
        pair[1].start(region, 1, 1.0, 2);
        let clock = Clock {
            rate: HARDWARE_RATE,
            drive: 1.0,
            bits: 12.0,
            vintage: true,
        };
        let mut energy = [0.0; 2];
        for _ in 0..16_000 {
            for (i, voice) in pair.iter_mut().enumerate() {
                let (out, _) = voice.run(&controls, &clock, 48_000.0, 9_200.0, 0.1, true);
                energy[i] += out * out;
            }
        }
        assert!(energy[1] > 10.0);
        // This measures the complete voice, including DAC images and the finite attack.
        assert!(energy[0] < energy[1] * 0.01, "{energy:?}");
    }

    #[test]
    fn trimmed_decay_uses_the_retained_duration_in_both_engines() {
        let pad = Pad::default();
        for engine in [Engine::Sp1200, Engine::S950] {
            assert_eq!(attack_seconds(pad, engine, 0.10), 0.0);
            let preview = |position, trimmed|
                preview_gain(pad, engine, 0.10, true, position, 4_800.0, 48_000.0, trimmed);
            assert_eq!(preview(0.0, true), 1.0);
            assert!((preview(0.5, true) - (-1.0_f32).exp()).abs() < 0.001);
            assert!(preview(0.5, false) > preview(0.5, true));
            assert_eq!(preview(1.0, true), 0.0);
        }
    }

    #[test]
    fn waveform_peaks_include_single_frame_transients_and_preview_follows_envelope() {
        let mut left = vec![0.1; 327];
        left[67] = 0.99;
        left[87] = -0.75;
        let audio = Audio::new(
            Arc::new(os_engine::Sample {
                rate: 48000,
                right: left.clone(),
                left,
            }),
            "test".into(),
        );
        assert_eq!(audio.peaks(33, 99), (-0.75, 0.99));
        assert_eq!(audio.peaks(66, 68), (0.1, 0.99));
        assert_eq!(audio.peaks(326, 327), (0.1, 0.1));
        let short = Pad {
            attack: Some(0.5),
            decay: 0.7,
            ..Pad::default()
        };
        for engine in [Engine::Sp1200, Engine::S950] {
            let at =
                |pad, fraction| preview_gain(pad, engine, 0.10, true, fraction, 48_000., 48_000., false);
            assert_eq!(at(short, 0.0), 0.0);
            assert!(
                at(short, 0.25)
                    < at(
                        Pad {
                            attack: Some(0.005),
                            ..short
                        },
                        0.25
                    )
            );
            assert_eq!(at(short, 0.8), 0.0);
            assert!(
                at(
                    Pad {
                        decay: 3.0,
                        ..short
                    },
                    0.8
                ) > 0.4
            );
            assert_eq!(
                at(
                    Pad {
                        reverse: true,
                        ..short
                    },
                    0.75
                ),
                at(short, 0.25)
            );
        }
    }

    #[test]
    fn pitcher_clock_quantization_and_measured_pitch() {
        assert_eq!(HARDWARE_RATE, 26_040.0);
        let pcm = quantize(0.10437, 12.0);
        assert_eq!((pcm * 2048.0).fract(), 0.0);
        assert_eq!(quantize(2.0, 12.0), 2047.0 / 2048.0);
        assert!((playback_rate(-8.0, true) - 1.0 / 1.5766736).abs() < 0.000_001);
        assert_eq!(playback_rate(-12.0, false), 0.5);
        assert_eq!(playback_rate(0.0, true), 1.0);
    }
}
