// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use os_dsp::vocal_compressor::VocalCompressor;

use crate::Channel;
use os_engine::effects::{delay::Ring, eq, reverb};
use std::f32::consts::TAU;

pub(super) fn gain(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}

fn smoothing(rate: f32, seconds: f32) -> f32 {
    1.0 - (-1.0 / (rate * seconds)).exp()
}

fn step(state: &mut f32, input: f32, coefficient: f32) -> f32 {
    *state += coefficient * (input - *state);
    // Keep silent tails out of the denormal range.
    if state.abs() < 1e-20 {
        *state = 0.0;
    }
    *state
}

fn pole(rate: f32, hz: f32) -> f32 {
    1.0 - (-TAU * hz.min(rate * 0.43) / rate).exp()
}

#[derive(Clone, Copy)]
struct ToneBand {
    kind: i32,
    hz: f64,
    db: f64,
    width: f64,
}

impl ToneBand {
    fn coefficients(self, rate: f32) -> eq::Coefs {
        if self.db == 0.0 {
            return eq::Coefs::UNITY;
        }
        let band = eq::Band {
            kind: self.kind,
            freq: eq::freq_pos(self.hz.min(rate as f64 * 0.43)),
            db: self.db,
            width: self.width,
            order: 0,
        };
        band.coefs(eq::Design::Ordinary(rate as f64))
            .as_slice()
            .first()
            .copied()
            .unwrap_or(eq::Coefs::UNITY)
    }
}

const fn peak(hz: f64, db: f64, width: f64) -> ToneBand {
    ToneBand {
        kind: eq::PEAKING,
        hz,
        db,
        width,
    }
}
const fn shelf(kind: i32, hz: f64, db: f64) -> ToneBand {
    ToneBand {
        kind,
        hz,
        db,
        width: 0.61,
    }
}
const FLAT: ToneBand = peak(1000.0, 0.0, 0.39);
const LO: i32 = eq::LOW_SHELF;
const HI: i32 = eq::HIGH_SHELF;

#[derive(Clone, Copy)]
struct Profile {
    tone: [ToneBand; 3],
    makeup: f32,
    room: f32,
}

const fn profile(tone: [ToneBand; 3], makeup: f32, room: f32) -> Profile {
    Profile { tone, makeup, room }
}

// Broad, independent curves tuned from controlled tone measurements.
const VOCAL: Profile = profile(
    [peak(74.0, 0.42, 0.62), peak(1090.0, 0.28, 0.53), FLAT],
    0.03,
    0.9,
);
const GUITAR: [Profile; 4] = [
    profile(
        [shelf(LO, 1460.0, -6.9), peak(360.0, 1.4, 0.58), FLAT],
        0.4,
        1.0,
    ),
    profile(
        [
            shelf(LO, 1050.0, -2.6),
            peak(136.0, 1.9, 0.3),
            peak(390.0, -0.8, 0.48),
        ],
        -1.35,
        0.8,
    ),
    profile(
        [
            shelf(LO, 1250.0, -1.8),
            peak(370.0, -2.4, 0.36),
            peak(140.0, 0.5, 0.42),
        ],
        0.94,
        0.65,
    ),
    profile([FLAT; 3], 1.5, 1.0),
];
const DRUM: [Profile; 6] = [
    profile(
        [
            peak(345.0, -17.5, 0.7),
            peak(52.0, 5.3, 0.37),
            shelf(HI, 2770.0, 3.65),
        ],
        -2.0,
        0.42,
    ),
    profile(
        [
            shelf(LO, 1940.0, -7.8),
            peak(146.0, 5.2, 0.52),
            peak(58.0, -2.5, 0.45),
        ],
        2.8,
        1.15,
    ),
    profile(
        [peak(368.0, -9.1, 0.52), peak(950.0, -3.1, 0.63), FLAT],
        0.25,
        0.88,
    ),
    profile(
        [peak(127.0, 4.7, 0.32), shelf(HI, 1320.0, 3.4), FLAT],
        -0.65,
        0.75,
    ),
    profile(
        [shelf(LO, 112.0, 2.9), peak(449.0, -1.2, 0.53), FLAT],
        0.18,
        0.8,
    ),
    profile([FLAT; 3], -3.0, 0.95),
];

#[derive(Default, Clone, Copy)]
struct Filter {
    z: [f64; 2],
}

impl Filter {
    fn frame(&mut self, input: f32, c: eq::Coefs) -> f32 {
        let input = f64::from(input);
        let y = input * c.b0 + self.z[0];
        let first = input * c.b1 + self.z[1] - c.a1 * y;
        let second = input * c.b2 - c.a2 * y;
        self.z = [first, second].map(|v| if v.abs() < 1e-22 { 0.0 } else { v });
        y as f32
    }
}

struct VocalReduction {
    filters: [Filter; 2],
    coefficients: eq::Coefs,
    envelope: f32,
    reference: f32,
    gain: f32,
    attack: f32,
    release: f32,
    threshold: f32,
}

impl VocalReduction {
    fn new(rate: f32, hz: f64, width: f64, threshold: f32) -> Self {
        let band = eq::Band {
            kind: eq::BAND_PASS, freq: eq::freq_pos(hz.min(f64::from(rate) * 0.42)),
            db: 0.0, width, order: 0,
        };
        Self {
            filters: [Filter::default(); 2],
            coefficients: band.coefs(eq::Design::Ordinary(rate.into())).as_slice()
                .first().copied().unwrap_or(eq::Coefs::UNITY),
            envelope: 0.0, reference: 0.0, gain: 0.0, attack: smoothing(rate, 0.0015),
            release: smoothing(rate, 0.060), threshold,
        }
    }

    fn apply(&mut self, frame: &mut [f32; 2], amount: i32) {
        if amount == 0 && self.gain < 1e-5 {
            if self.gain > 0.0 { self.reset(); }
            return;
        }
        let band: [f32; 2] = std::array::from_fn(|i|
            self.filters[i].frame(frame[i], self.coefficients));
        let peak = band[0].abs().max(band[1].abs());
        let speed = if peak > self.envelope { self.attack } else { self.release };
        let envelope = step(&mut self.envelope, peak, speed);
        let full_peak = frame[0].abs().max(frame[1].abs());
        let speed = if full_peak > self.reference { self.attack } else { self.release };
        let reference = step(&mut self.reference, full_peak, speed);
        let threshold = self.threshold.max(0.18 * reference);
        let excess = (1.0 - threshold / envelope.max(threshold)).clamp(0.0, 0.9);
        let target = excess * amount as f32 * 0.01;
        let speed = if target > self.gain { self.attack } else { self.release };
        let gain = step(&mut self.gain, target, speed);
        for i in 0..2 { frame[i] -= band[i] * gain; }
    }

    fn reset(&mut self) {
        self.filters.fill(Filter::default());
        self.envelope = 0.0;
        self.reference = 0.0;
        self.gain = 0.0;
    }
}

pub(super) fn reverb_settings(channel: Channel, index: usize) -> reverb::Settings {
    // Independent room, predelay and damping choices for each source family.
    let [room, decay, predelay, damping, high_cut] = match channel {
        Channel::Vocal => [
            [32, 9, 8, 24, 53],
            [72, 22, 16, 36, 68],
            [54, 15, 11, 48, 75],
        ],
        Channel::Guitar => [
            [42, 10, 4, 33, 54],
            [72, 21, 10, 54, 66],
            [91, 33, 20, 49, 62],
        ],
        Channel::Drum => [[27, 6, 2, 46, 62], [49, 12, 4, 40, 74], [78, 20, 9, 52, 77]],
    }[index];
    let mut s = reverb::Settings::default();
    s.knobs[reverb::ROOM] = room;
    s.knobs[reverb::DECAY] = decay;
    s.knobs[reverb::PREDELAY] = predelay;
    s.knobs[reverb::DAMPING] = damping;
    s.knobs[reverb::HIGH_CUT] = high_cut;
    s.knobs[reverb::LOW_CUT] = if channel == Channel::Drum { 140 } else { 185 };
    s.knobs[reverb::DRY] = 0;
    s.knobs[reverb::EARLY] = 36;
    s.knobs[reverb::WET] = 105;
    s.knobs[reverb::MOD_DEPTH] = if channel == Channel::Drum { 0 } else { 50 };
    s
}

struct Echo {
    lines: [Ring; 2],
    current: f32,
    previous: f32,
    remaining: u32,
    length: u32,
    tone: [f32; 2],
    cross: f32,
    seed: f32,
    routing_ready: bool,
}

impl Echo {
    fn new(rate: f32) -> Self {
        Self {
            lines: std::array::from_fn(|_| Ring::new((rate as usize * 2 + 8).next_power_of_two())),
            current: 0.0,
            previous: 0.0,
            remaining: 0,
            length: (rate * 0.020).round() as u32,
            tone: [0.0; 2],
            cross: 0.0,
            seed: 0.0,
            routing_ready: false,
        }
    }

    fn set_time(&mut self, time: f32) {
        if self.current == 0.0 {
            self.current = time;
        } else if (time - self.current).abs() > 0.1 {
            self.previous = self.current;
            self.current = time;
            self.remaining = self.length;
        }
    }

    fn frame(&mut self, x: [f32; 2], feedback: f32, tone: f32, routing: [f32; 2]) -> [f32; 2] {
        let [cross, seed] = routing;
        let mut wet = self
            .lines
            .each_ref()
            .map(|line| line.read_clean(self.current));
        if self.remaining > 0 {
            let from = self.remaining as f32 / self.length as f32;
            for (i, sample) in wet.iter_mut().enumerate() {
                *sample = *sample * (1.0 - from) + self.lines[i].read_clean(self.previous) * from;
            }
            self.remaining -= 1;
        }
        let lows: [f32; 2] = std::array::from_fn(|i| step(&mut self.tone[i], wet[i], tone));
        for (i, line) in self.lines.iter_mut().enumerate() {
            let sent = x[i] + seed * (if i == 0 { (x[0]+x[1])*0.5 } else { 0.0 } - x[i]);
            line.write(sent + feedback * (lows[i] + cross * (lows[1 - i] - lows[i])));
        }
        lows
    }

    fn reset(&mut self) {
        self.lines.iter_mut().for_each(Ring::clear);
        self.tone = [0.0; 2];
        self.current = 0.0;
        self.remaining = 0;
        self.cross = 0.0;
        self.seed = 0.0;
        self.routing_ready = false;
    }
}

fn source_profile(channel: Channel, mode: usize) -> Profile {
    match channel {
        Channel::Vocal => VOCAL,
        Channel::Guitar => GUITAR[mode.min(3)],
        Channel::Drum => DRUM[mode.min(5)],
    }
}

pub(super) fn tone_coefficients(channel: Channel, rate: f32, key: [i32; 5]) -> [eq::Coefs; 5] {
    let [mode, low, bass, high, treble] = key;
    let [bass, treble] = [bass, treble].map(|n| n.clamp(0, 3) as usize);
    let [a, b, c] = source_profile(channel, mode as usize).tone;
    let low_hz = [140.0, 82.0, 172.0, 360.0][bass];
    let high_hz = [5500.0, 2550.0, 5200.0, 10300.0][treble];
    [a, b, c,
        shelf(LO, low_hz, if bass == 0 { 0.0 } else { f64::from(low) / 10.0 }),
        shelf(HI, high_hz, if treble == 0 { 0.0 } else { f64::from(high) / 10.0 }),
    ].map(|band| band.coefficients(rate))
}

pub(super) struct MeterFrame {
    pub input: [f32; 2],
    pub output: [f32; 2],
    pub compression: f32,
    pub deharsh: f32,
}

impl Default for MeterFrame {
    fn default() -> Self {
        Self { input: [0.0; 2], output: [0.0; 2], compression: 1.0, deharsh: 0.0 }
    }
}

pub(super) struct Engine {
    channel: Channel,
    rate: f32,
    reverb: reverb::Reverb,
    room: usize,
    echo: Echo,
    spread: [Ring; 2],
    phase: f32,
    amp_filters: [[f32; 3]; 2],
    tone_filters: [[Filter; 5]; 2],
    tone_coefs: [eq::Coefs; 5],
    tone_key: Option<[i32; 5]>,
    gate_peak: f32,
    detector: f32,
    gate: f32,
    compressor: f32,
    vocal_compressor: VocalCompressor,
    vocal_deess: VocalReduction,
    deharsh: Option<os_dsp::StripDeharsh>,
    trims: [f32; 3],
    sends: [f32; 3],
    tempo: f32,
}

impl Engine {
    pub fn new(channel: Channel, rate: f32) -> Self {
        Self {
            channel,
            rate,
            reverb: reverb::Reverb::new(rate.round() as u32, reverb_settings(channel, 0), 120.0),
            room: 1,
            echo: Echo::new(rate),
            spread: std::array::from_fn(|_| {
                Ring::new((rate as usize / 16 + 8).next_power_of_two())
            }),
            phase: 0.0,
            amp_filters: [[0.0; 3]; 2],
            tone_filters: [[Filter::default(); 5]; 2],
            tone_coefs: [eq::Coefs::UNITY; 5],
            tone_key: None,
            gate_peak: 0.0,
            detector: 0.0,
            gate: 1.0,
            compressor: 1.0,
            vocal_compressor: VocalCompressor::new(rate.round() as u32),
            vocal_deess: VocalReduction::new(rate, 7200.0, 0.21, 0.0018),
            deharsh: match channel {
                Channel::Vocal => Some(os_dsp::StripDeharsh::vocal(rate.round() as u32)),
                Channel::Guitar => Some(os_dsp::StripDeharsh::guitar(rate.round() as u32)),
                Channel::Drum => None,
            },
            trims: [1.0; 3],
            sends: [0.0; 3],
            tempo: 120.0,
        }
    }

    pub fn rate(&self) -> f32 {
        self.rate
    }

    pub fn reset(&mut self) {
        self.reverb.clear();
        self.echo.reset();
        self.spread.iter_mut().for_each(Ring::clear);
        self.phase = 0.0;
        self.amp_filters = [[0.0; 3]; 2];
        self.tone_filters = [[Filter::default(); 5]; 2];
        self.gate_peak = 0.0;
        self.detector = 0.0;
        self.gate = 1.0;
        self.compressor = 1.0;
        self.vocal_compressor.reset();
        self.vocal_deess.reset();
        if let Some(deharsh) = &mut self.deharsh { deharsh.reset(); }
        self.trims = [1.0; 3];
        self.sends = [0.0; 3];
    }

    pub fn process(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        p: &[i32; crate::PARAM_COUNT],
        mono_port: bool,
        tempo: Option<f64>,
    ) -> MeterFrame {
        if let Some(bpm) = tempo.filter(|bpm| bpm.is_finite() && *bpm > 0.0) {
            self.tempo = (bpm as f32).clamp(30.0, 400.0);
        }
        let mode = p[16] as usize;
        let mono = mono_port || p[3] != 0;
        let polarity = if self.channel == Channel::Drum && p[17] != 0 {
            -1.0
        } else {
            1.0
        };
        let reamp = self.channel == Channel::Guitar && p[17] != 0 && mode < 3;
        let percussion = self.channel == Channel::Drum && mode == 5;
        let profile = source_profile(self.channel, mode);
        let compressor = (p[9] as usize).min(3);
        let room = (p[11] as usize).min(3);
        let delay = if self.channel != Channel::Drum || percussion {
            (p[13] as usize).min(3)
        } else {
            0
        };
        let pitch = if self.channel == Channel::Drum {
            0
        } else {
            (p[15] as usize).min(3)
        };
        let gate = if self.channel == Channel::Drum && !percussion {
            p[15]
        } else {
            0
        };
        let trim = [
            gain(
                p[0] as f32 * 0.1
                    - if mono {
                        0.0
                    } else {
                        (p[1] as f32 * 0.1).max(0.0)
                    },
            ),
            gain(
                p[0] as f32 * 0.1
                    + if mono {
                        0.0
                    } else {
                        (p[1] as f32 * 0.1).min(0.0)
                    },
            ),
            gain(p[2] as f32 * 0.1 + profile.makeup),
        ];
        let tone_key = [mode as i32, p[4], p[5], p[6], p[7]];
        if self.tone_key != Some(tone_key) {
            self.tone_key = Some(tone_key);
            self.tone_coefs = tone_coefficients(self.channel, self.rate, tone_key);
        }
        if room > 0 && room != self.room {
            self.room = room;
            self.reverb.set(reverb_settings(self.channel, room - 1));
        }
        let cab = pole(self.rate, [4600.0, 3800.0, 3350.0][mode.min(2)]);
        let coupling = pole(self.rate, 120.0);
        let amp_drive = [1.45, 4.0, 9.0][mode.min(2)];
        let amp_level = [0.86, 0.53, 0.35][mode.min(2)];
        let vocal = self.channel == Channel::Vocal;
        let fixed_makeup = [0.0_f32, 4.1, 5.2, 5.8][compressor];
        if vocal {
            let intensity = ((p[8] as f32 + 100.) / 200.).clamp(0., 1.);
            let drive = [0., 18., 28., 36.][compressor] * intensity;
            let makeup = if p[17] != 0 { drive } else { drive.min(fixed_makeup) };
            self.vocal_compressor.configure(drive, makeup);
        }
        let [attack, release, ratio, threshold] = [
            [0.01, 0.10, 1.0, 0.0],
            [0.019, 0.12, 2.2, -15.0],
            [0.004, 0.067, 4.4, -19.0],
            [0.001, 0.096, 8.0, -23.0],
        ][compressor];
        let attack = smoothing(self.rate, attack);
        let release = smoothing(self.rate, release);
        let threshold = gain(threshold - p[8] as f32 * 0.14);
        let exponent = 1.0 / ratio - 1.0;
        let compression_mix = if compressor == 0 {
            0.0
        } else {
            (100.0 + p[8] as f32).clamp(0.0, 140.0) / 140.0
        };
        let compression_makeup = gain(fixed_makeup);
        let explicit_ping = vocal && p[16] == 2;
        let cross = explicit_ping || ((!vocal || p[16] == 0) && delay > 1);
        let routing_target = [cross, explicit_ping].map(|enabled| u8::from(enabled) as f32);
        if !self.echo.routing_ready {
            [self.echo.cross, self.echo.seed] = routing_target;
            self.echo.routing_ready = true;
        }
        let gate_threshold =
            gain([0.0, -40.0, -32.0][gate.clamp(0, 2) as usize] + p[14] as f32 * 0.24);
        let gate_open = smoothing(self.rate, 0.0004);
        let gate_detector_decay = 1.0 - smoothing(self.rate, 0.02);
        let gate_close = smoothing(self.rate, if gate == 2 { 0.078 } else { 0.18 });
        let beat = 60.0 / self.tempo;
        let note = if self.channel == Channel::Guitar {
            [0.5, 0.5, 0.75, 1.0]
        } else if percussion {
            [0.25, 0.25, 0.75, 1.0]
        } else {
            [0.25, 0.25, 0.5, 1.0]
        };
        self.echo.set_time(self.rate * beat * note[delay]);
        let echo_tone = pole(self.rate, [4900.0, 4400.0, 5100.0, 6500.0][delay]);
        let feedback = [0.0, 0.13, 0.27, 0.37][delay];
        let pitch_offset = [0.018, 0.015, 0.022, 0.027][pitch] * self.rate;
        let pitch_depth = [0.0, 0.0009, 0.0021, 0.0041][pitch] * self.rate;
        let pitch_speed = [0.0, 0.29, 0.53, 0.71][pitch] * TAU / self.rate;
        let sends = [
            if room > 0 {
                wet(p[10], 0.10 * profile.room)
            } else {
                0.0
            },
            if delay > 0 { wet(p[12], 0.075) } else { 0.0 },
            if pitch > 0 { wet(p[14], 0.13) } else { 0.0 },
        ];
        let smooth = smoothing(self.rate, 0.008);
        let deharsh_amount = p[if vocal { 19 } else { 18 }] as f32 * 0.01;
        let mut meters = MeterFrame::default();

        for (l, r) in left.iter_mut().zip(right) {
            let left = clean(*l);
            let right = if mono_port { left } else { clean(*r) };
            let mut x = if mono {
                [(left + right) * 0.5; 2]
            } else {
                [left, right]
            };
            for i in 0..2 {
                x[i] *= polarity * step(&mut self.trims[i], trim[i], smooth);
                meters.input[i] = meters.input[i].max(x[i].abs());
            }
            let input_peak = x[0].abs().max(x[1].abs());
            if vocal {
                self.vocal_deess.apply(&mut x, p[18]);
                if let Some(deharsh) = &mut self.deharsh { deharsh.process_frame(&mut x, deharsh_amount); }
            }
            let detector_peak = x[0].abs().max(x[1].abs());
            let compression = if vocal {
                1.0
            } else {
                let detector_coefficient = if detector_peak > self.detector { attack } else { release };
                let envelope = step(&mut self.detector, detector_peak, detector_coefficient);
                let reduction = if envelope > threshold && compressor > 0 {
                    (envelope / threshold).powf(exponent)
                } else {
                    1.0
                };
                let remaining = 1.0 + compression_mix * (reduction - 1.0);
                meters.compression = meters.compression.min(remaining);
                let target = 1.0 + compression_mix * (reduction * compression_makeup - 1.0);
                step(&mut self.compressor, target, smooth)
            };
            self.gate_peak = input_peak.max(self.gate_peak * gate_detector_decay);
            let gate_target = if gate == 0 || self.gate_peak > gate_threshold {
                1.0
            } else if gate == 1 {
                0.18
            } else {
                0.008
            };
            let gate_coefficient = if gate_target > self.gate {
                gate_open
            } else {
                gate_close
            };
            let gating = step(&mut self.gate, gate_target, gate_coefficient);

            for (i, sample) in x.iter_mut().enumerate() {
                let f = &mut self.amp_filters[i];
                let mut signal = if reamp {
                    let before = *sample - 0.4 * step(&mut f[0], *sample, coupling);
                    let driven = (before * amp_drive).tanh() * amp_level;
                    let speaker = step(&mut f[1], driven, cab);
                    step(&mut f[2], speaker, cab)
                } else {
                    *sample
                };
                for (filter, coef) in self.tone_filters[i].iter_mut().zip(self.tone_coefs) {
                    signal = filter.frame(signal, coef);
                }
                *sample = signal * gating * compression;
            }
            if !vocal {
                if let Some(deharsh) = &mut self.deharsh { deharsh.process_frame(&mut x, deharsh_amount); }
            }
            if vocal {
                let peak = x[0].abs().max(x[1].abs());
                let (vocal_gain, remaining) = self.vocal_compressor.gain_keyed_with_reduction(peak, detector_peak);
                meters.compression = meters.compression.min(remaining);
                x[0] *= vocal_gain;
                x[1] *= vocal_gain;
            }

            let room_gain = step(&mut self.sends[0], sends[0], smooth);
            let echo_gain = step(&mut self.sends[1], sends[1], smooth);
            let spread_gain = step(&mut self.sends[2], sends[2], smooth);
            // Keep delay histories fed so a control change still plays the material in flight.
            let routing = [
                step(&mut self.echo.cross, routing_target[0], smooth),
                step(&mut self.echo.seed, routing_target[1], smooth),
            ];
            let echo = self.echo.frame(x, feedback, echo_tone, routing);
            let spread = [
                self.spread[0].read_clean(pitch_offset + pitch_depth * self.phase.sin()),
                self.spread[1].read_clean(pitch_offset * 1.41 + pitch_depth * self.phase.cos()),
            ];
            self.phase += pitch_speed;
            if self.phase >= TAU {
                self.phase -= TAU;
            }
            self.spread[0].write(x[0]);
            self.spread[1].write(x[1]);
            let (room_l, room_r) = if room > 0 || room_gain > 1e-5 {
                self.reverb.frame(x[0], x[1])
            } else {
                (0.0, 0.0)
            };
            let output = step(&mut self.trims[2], trim[2], smooth);
            *l = (x[0] + room_l * room_gain + echo[0] * echo_gain + spread[0] * spread_gain)
                * output;
            *r = (x[1] + room_r * room_gain + echo[1] * echo_gain + spread[1] * spread_gain)
                * output;
            meters.output[0] = meters.output[0].max(l.abs());
            meters.output[1] = meters.output[1].max(r.abs());
        }
        meters.deharsh = self.deharsh.as_ref().map_or(0.0, os_dsp::StripDeharsh::reduction);
        meters
    }
}

fn wet(amount: i32, center: f32) -> f32 {
    center * (1.0 + amount as f32 / 100.0).powi(2)
}

fn clean(sample: f32) -> f32 {
    if sample.is_finite() {
        sample.clamp(-32.0, 32.0)
    } else {
        0.0
    }
}
