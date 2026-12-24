// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! ML Reverb's stereo Concert Hall engine.

use super::reverb::Ducking;

#[derive(Clone, Copy, Default)]
struct OnePole {
    feedback: f32,
    direct: f32,
    delayed: f32,
    state: f32,
}

impl OnePole {
    fn new([feedback, direct, delayed]: [f32; 3]) -> Self {
        Self {
            feedback,
            direct,
            delayed,
            state: 0.0,
        }
    }

    fn process(&mut self, input: f32) -> f32 {
        let output = input * self.direct + self.state;
        self.state = input * self.delayed - self.feedback * output;
        output
    }

    fn retune(&mut self, updated: Self) {
        *self = Self {
            state: self.state,
            ..updated
        };
    }
}

struct CircularDelay {
    values: Vec<f32>,
    head: usize,
}

impl CircularDelay {
    fn new(capacity: usize) -> Self {
        Self {
            values: vec![0.0; capacity.next_power_of_two()],
            head: 0,
        }
    }

    fn index(&self, offset: i32) -> usize {
        self.head.wrapping_add_signed(offset as isize) & (self.values.len() - 1)
    }

    fn read(&self, offset: i32) -> f32 {
        self.values[self.index(offset)]
    }

    fn write(&mut self, offset: i32, sample: f32) {
        let index = self.index(offset);
        self.values[index] = sample;
    }

    fn advance(&mut self) {
        self.head = self.index(-1);
    }

    fn clear(&mut self) {
        self.values.fill(0.0);
        self.head = 0;
    }
}

#[derive(Clone, Copy)]
struct TapPair {
    first: i32,
    second: i32,
    coefficient: f32,
}

impl TapPair {
    fn diffuse(self, delay: &mut CircularDelay, second_first: bool) {
        let mut first = delay.read(self.first);
        let mut second = delay.read(self.second);
        if second_first {
            second += self.coefficient * first;
            first -= self.coefficient * second;
        } else {
            first -= self.coefficient * second;
            second += self.coefficient * first;
        }
        delay.write(self.first, first);
        delay.write(self.second, second);
    }
}

struct FractionalDelay {
    delay: CircularDelay,
    previous: f32,
}

impl FractionalDelay {
    fn new(depth_samples: f32, previous: f32) -> Self {
        Self {
            delay: CircularDelay::new(depth_samples.ceil() as usize + 4),
            previous,
        }
    }

    fn process(&mut self, input: f32, distance: f32, quantized: bool) -> f32 {
        self.delay.write(0, input);
        let integer = distance as i32;
        let fraction = distance - integer as f32;
        let a = self.delay.read(integer);
        let b = self.delay.read(integer + 1);
        let result = if quantized {
            (1.0 - fraction) * a + fraction * b
        } else {
            let x = fraction - 0.5;
            let coefficient =
                (((x * 64.0 / 243.0 - 0.395_061_73) * x + 0.592_592_6) * x - 0.888_888_9) * x
                    + 1.0 / 3.0;
            coefficient * (a - self.previous) + b
        };
        self.previous = result;
        self.delay.advance();
        result
    }
}

struct Oscillator {
    phase: f32,
    slope: f32,
    velocity: f32,
    decision_period: i32,
    until_decision: i32,
}

impl Oscillator {
    fn advance(&mut self, noise_state: &mut u32) -> f32 {
        if self.until_decision < 1 {
            *noise_state = noise_state.wrapping_mul(214_013).wrapping_add(2_531_011);
            if (*noise_state >> 16) & 32_767 > 16_384 {
                self.velocity = -self.velocity;
            }
            self.until_decision = self.decision_period;
        }
        self.phase += self.velocity;
        if self.phase >= 1.0 {
            self.velocity = -self.slope;
        }
        if self.phase <= -1.0 {
            self.velocity = self.slope;
        }
        self.until_decision -= 1;
        self.phase
    }
}

struct Motion {
    depth: f32,
    oscillators: [Oscillator; 2],
    noise_state: u32,
}

impl Motion {
    fn distances(&mut self, quantized: bool) -> [f32; 2] {
        std::array::from_fn(|channel| {
            let phase = (self.oscillators[channel].advance(&mut self.noise_state) + 1.0) * 0.5;
            let phase = if quantized {
                (phase * 256.0).floor() / 256.0
            } else {
                phase
            };
            phase * self.depth + 1.0
        })
    }
}

struct AllPass {
    coefficient: f32,
    state: f32,
}

fn pass_chain(chain: &mut [AllPass], input: f32) -> f32 {
    chain.iter_mut().fold(input, |input, stage| {
        let next = input - stage.coefficient * stage.state;
        let output = next * stage.coefficient + stage.state;
        stage.state = next;
        output
    })
}

struct HalfBand {
    branches: [Vec<AllPass>; 2],
    previous: f32,
}

impl HalfBand {
    fn new(coefficients: [Vec<f32>; 2]) -> Self {
        Self {
            branches: coefficients.map(|coefficients| {
                coefficients
                    .into_iter()
                    .map(|coefficient| AllPass {
                        coefficient,
                        state: 0.0,
                    })
                    .collect()
            }),
            previous: 0.0,
        }
    }

    fn down(&mut self, even: f32, odd: f32) -> f32 {
        let a = pass_chain(&mut self.branches[0], even);
        let b = pass_chain(&mut self.branches[1], self.previous);
        self.previous = odd;
        (a + b) * 0.5
    }

    fn up(&mut self, input: f32) -> [f32; 2] {
        let a = pass_chain(&mut self.branches[0], input);
        let b = pass_chain(&mut self.branches[1], input);
        [a, b]
    }
}

struct RateStage {
    decimate: [HalfBand; 2],
    interpolate: [HalfBand; 2],
}

impl RateStage {
    fn down(&mut self, even: [f32; 2], odd: [f32; 2]) -> [f32; 2] {
        std::array::from_fn(|i| self.decimate[i].down(even[i], odd[i]))
    }

    fn up(&mut self, input: [f32; 2]) -> [[f32; 2]; 2] {
        let [left, right] = std::array::from_fn(|i| self.interpolate[i].up(input[i]));
        [[left[0], right[0]], [left[1], right[1]]]
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Color {
    #[default]
    Seventies,
    Eighties,
    Now,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub color: Color,
    pub mix: f32,
    pub predelay: f32,
    pub decay: f32,
    pub size: f32,
    pub attack: f32,
    pub bass_mult: f32,
    pub bass_freq: f32,
    pub high_shelf: f32,
    pub high_freq: f32,
    pub early: f32,
    pub late: f32,
    pub rate: f32,
    pub depth: f32,
    pub high_cut: f32,
    pub low_cut: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            color: Color::Seventies,
            mix: 100.0,
            predelay: 20.0,
            decay: 4.0,
            size: 100.0,
            attack: 50.0,
            bass_mult: 1.5,
            bass_freq: 300.0,
            high_shelf: -24.0,
            high_freq: 6000.0,
            early: 100.0,
            late: 100.0,
            rate: 2.53,
            depth: 38.0,
            high_cut: 8000.0,
            low_cut: 10.0,
        }
    }
}

pub const CONTROL_COUNT: usize = 15;
pub const CONTROL_RANGES: [(f32, f32); CONTROL_COUNT] = [
    (0.0, 100.0),
    (0.0, 500.0),
    (0.2, 70.0),
    (0.0, 100.0),
    (0.0, 100.0),
    (0.25, 4.0),
    (100.0, 10_000.0),
    (-24.0, 0.0),
    (100.0, 20_000.0),
    (0.0, 100.0),
    (0.0, 100.0),
    (0.1, 10.0),
    (0.0, 100.0),
    (100.0, 20_000.0),
    (10.0, 1500.0),
];

impl Settings {
    pub fn values(self) -> [f32; CONTROL_COUNT] {
        [
            self.mix,
            self.predelay,
            self.decay,
            self.size,
            self.attack,
            self.bass_mult,
            self.bass_freq,
            self.high_shelf,
            self.high_freq,
            self.early,
            self.late,
            self.rate,
            self.depth,
            self.high_cut,
            self.low_cut,
        ]
    }

    pub fn from_values(color: Color, mut values: [f32; CONTROL_COUNT]) -> Self {
        for ((value, (min, max)), fallback) in values
            .iter_mut()
            .zip(CONTROL_RANGES)
            .zip(Self::default().values())
        {
            *value = if value.is_finite() {
                value.clamp(min, max)
            } else {
                fallback
            };
        }
        let [
            mix,
            predelay,
            decay,
            size,
            attack,
            bass_mult,
            bass_freq,
            high_shelf,
            high_freq,
            early,
            late,
            rate,
            depth,
            high_cut,
            low_cut,
        ] = values;
        Self {
            color,
            mix,
            predelay,
            decay,
            size,
            attack,
            bass_mult,
            bass_freq,
            high_shelf,
            high_freq,
            early,
            late,
            rate,
            depth,
            high_cut,
            low_cut,
        }
    }
}

impl Color {
    pub fn from_index(index: u8) -> Self {
        match index {
            1 => Self::Eighties,
            2 => Self::Now,
            _ => Self::Seventies,
        }
    }
}

// The native project stores both engines in the reverb slot. This trailer sits
// after the compatible Plate bytes and any older ML extensions.
const HALL_TAG: &[u8; 4] = b"MLH\x01";
const HALL_STATE_LEN: usize = HALL_TAG.len() + 2 + CONTROL_COUNT * 4;

pub fn state_base_len(bytes: &[u8]) -> usize {
    if let Some(offset) = bytes
        .len()
        .checked_sub(HALL_STATE_LEN)
        .filter(|&n| n >= super::reverb::STATE_LEN)
    {
        if bytes[offset..].starts_with(HALL_TAG) && bytes[offset + 4] <= 1 && bytes[offset + 5] <= 2
        {
            return offset;
        }
    }
    bytes.len()
}

pub fn read_state(bytes: &[u8]) -> Option<(bool, Settings)> {
    let tail = bytes.get(state_base_len(bytes)..)?.strip_prefix(HALL_TAG)?;
    let values =
        std::array::from_fn(|i| f32::from_le_bytes(tail[2 + 4 * i..6 + 4 * i].try_into().unwrap()));
    Some((
        tail[0] != 0,
        Settings::from_values(Color::from_index(tail[1]), values),
    ))
}

pub fn write_state(bytes: &mut Vec<u8>, active: bool, settings: Settings) {
    bytes.truncate(state_base_len(bytes));
    if active || settings != Settings::default() {
        bytes.extend_from_slice(HALL_TAG);
        bytes.extend([u8::from(active), settings.color as u8]);
        for value in settings.values() {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
}

const HALF_BAND: [[f32; 4]; 2] = [
    [0.035_832_79, 0.272_040_13, 0.572_057_2, 0.827_124_8],
    [0.134_090_14, 0.424_324_87, 0.706_292_15, 0.941_503_1],
];

const ATTACK_TAPS: [[f32; 4]; 4] = [
    [0.96875, 0.90625, 0.5625, 0.0],
    [0.3125, 0.46875, 0.625, 0.0],
    [-0.0625, -0.3125, -0.375, 0.0],
    [0.3125, 0.15625, 0.46875, 0.96875],
];

// The measured networks use a rounded 2π in their bilinear controls.
#[allow(clippy::approx_constant)]
const WARP: f32 = 6.28318;

fn pole(term: f32) -> f32 {
    (1.0 - term) / (term + 1.0)
}

fn filter_term(freq: f32, rate: f32) -> f32 {
    (1.0 / (freq * WARP)) * (rate + rate)
}

fn shelf(freq: f32, high_gain: f32, rate: f32) -> OnePole {
    let reciprocal = 1.0 / (freq * WARP);
    let term = (rate + rate) * reciprocal;
    let weighted = reciprocal * high_gain * (rate + rate);
    OnePole::new([
        pole(term),
        (weighted + 1.0) / (term + 1.0),
        (1.0 - weighted) / (term + 1.0),
    ])
}

fn mix_gains(percent: f32) -> [f32; 2] {
    if percent <= 0.0 {
        return [0.0, 1.0];
    }
    if percent >= 100.0 {
        return [1.0, 0.0];
    }
    #[allow(clippy::approx_constant)]
    let angle = f64::from(percent * 0.01) * 3.1415926 * 0.5;
    [angle.sin() as f32, angle.cos() as f32]
}

struct Coefficients {
    input: OnePole,
    feedback: OnePole,
    damping: OnePole,
    output: [OnePole; 3],
    feedback_gain: [f32; 2],
    early: [TapPair; 4],
    late: [TapPair; 10],
    input_taps: [i32; 2],
    feedback_taps: [i32; 2],
    output_taps: [[i32; 4]; 2],
    output_weights: [f32; 4],
    modulated_taps: [i32; 2],
    predelay: i32,
    stages: usize,
    quantized: bool,
    depth: f32,
    oscillator_slope: [f32; 2],
    oscillator_period: [i32; 2],
}

impl Coefficients {
    fn new(rate: u32, settings: Settings) -> Self {
        let stages = if settings.color == Color::Seventies {
            1 + usize::from(rate >= 60_000)
        } else {
            0
        };
        let internal_rate = (rate >> stages) as f32;
        let rate = rate as f32;
        let size = settings.size * 0.01;
        let tank_scale = ((size * 0.8 + 0.2) * internal_rate) / 20_000.0;
        let room_scale = if size < 0.5 {
            (size * 1.6 + 0.4) * internal_rate
        } else {
            internal_rate
        } / 20_000.0;
        let tank = |samples: f32| (tank_scale * samples).floor() as i32;
        let short = |samples: f32| (room_scale * samples).floor() as i32;
        let feedback = |decay: f32| {
            let exponent = (tank_scale * 11_210.0 * -6.907_755_4) / (internal_rate * decay);
            (f64::from(exponent).exp() as f32).sqrt()
        };
        let (head_a, head_b) = (tank(3.0), tank(6023.0));
        let (pair_a, pair_b) = (head_a + short(140.0), head_b + short(120.0));
        let early_a = [head_a, pair_a + 1, head_b, pair_b + 1];
        let early_b = [
            pair_a,
            pair_a + 1 + short(240.0),
            pair_b,
            pair_b + 1 + short(200.0),
        ];
        let early = std::array::from_fn(|i| TapPair {
            first: early_a[i],
            second: early_b[i],
            coefficient: settings.early * 0.01 * [-0.75, -0.656, -0.75, -0.656][i],
        });
        let late_a = [
            1000., 1110., 2800., 2900., 3000., 7020., 7120., 8820., 8920., 9020.,
        ]
        .map(tank);
        let late_b = [
            2598., 2240., 5080., 4304., 3860., 8526., 8312., 11210., 10426., 10022.,
        ]
        .map(tank);
        let late = std::array::from_fn(|i| TapPair {
            first: late_a[i],
            second: late_b[i],
            coefficient: settings.late
                * 0.01
                * [
                    -0.5, -0.25, -0.5, -0.25, -0.25, -0.5, -0.25, -0.5, -0.25, -0.25,
                ][i],
        });
        let attack = settings.attack * 0.01 * 3.0;
        let index = (attack as usize).min(2);
        let blend = attack - index as f32;
        let bass = pole(filter_term(settings.bass_freq, internal_rate));
        let tilt = pole((rate + rate) * 7.479_092e-5);
        let frequencies = [settings.rate, settings.rate * 1.14];
        Self {
            input: OnePole::new([0.0, tilt, 1.0]),
            feedback: OnePole::new([bass, 1.0 - bass.abs(), 0.0]),
            damping: shelf(
                settings.high_freq,
                10.0_f32.powf(settings.high_shelf / 20.0),
                internal_rate,
            ),
            output: [
                shelf(settings.high_cut, 0.01, rate),
                OnePole::new([pole(filter_term(settings.low_cut, rate)), 1.0, -1.0]),
                OnePole::new([tilt, 1.0, 0.0]),
            ],
            feedback_gain: [
                feedback(settings.decay),
                feedback(settings.decay * settings.bass_mult),
            ],
            early,
            late,
            input_taps: [0, tank(6020.0)],
            feedback_taps: [tank(11220.0), tank(6000.0)],
            output_taps: [
                [
                    head_a + short(533.0),
                    tank(2620.0),
                    tank(8640.0),
                    tank(5400.0),
                ],
                [
                    head_b + short(401.0),
                    tank(8800.0),
                    tank(2780.0),
                    tank(11215.0),
                ],
            ],
            output_weights: ATTACK_TAPS
                .map(|taps| (1.0 - blend) * taps[index] + blend * taps[index + 1]),
            modulated_taps: [late_b[4] - 1, late_b[9] - 1],
            predelay: ((internal_rate * settings.predelay) / 1000.0).ceil() as i32,
            stages,
            quantized: settings.color != Color::Now,
            depth: settings.depth * if stages == 0 { 1.28 } else { 0.64 },
            oscillator_slope: frequencies.map(|frequency| (frequency + frequency) / internal_rate),
            oscillator_period: [2.3, 2.37]
                .map(|divisor| (internal_rate / divisor).floor().max(1.0) as i32),
        }
    }
}

pub struct ConcertHall {
    rate: u32,
    settings: Settings,
    pending: Option<Settings>,
    coefficients: Coefficients,
    tank: CircularDelay,
    input_delays: [CircularDelay; 2],
    fractional_delays: [FractionalDelay; 2],
    input_filters: [OnePole; 2],
    feedback_filters: [OnePole; 2],
    damping_filters: [OnePole; 2],
    output_filters: [[OnePole; 3]; 2],
    motion: Motion,
    rate_stages: [RateStage; 2],
    block_delay: [[f32; 2]; 128],
    input_group: [[f32; 2]; 4],
    cursor: usize,
    gains: [f32; 2],
    target: [f32; 2],
    gain_slew: f32,
    transition: f32,
    transition_step: f32,
    old_predelay: i32,
    predelay_blend: f32,
    ducking: Ducking,
}

impl ConcertHall {
    pub fn new(rate: u32, settings: Settings) -> Self {
        let rate = rate.max(4);
        let coefficients = Coefficients::new(rate, settings);
        let gains = mix_gains(settings.mix);
        Self {
            rate,
            settings,
            pending: None,
            tank: CircularDelay::new((rate as usize * 11220).div_ceil(20_000) + 128),
            input_delays: std::array::from_fn(|_| CircularDelay::new(rate as usize / 2 + 2)),
            fractional_delays: std::array::from_fn(|_| FractionalDelay::new(128.0, 0.0)),
            input_filters: [coefficients.input; 2],
            feedback_filters: [coefficients.feedback; 2],
            damping_filters: [coefficients.damping; 2],
            output_filters: [coefficients.output; 2],
            motion: Motion {
                depth: coefficients.depth,
                oscillators: std::array::from_fn(|i| {
                    let period = coefficients.oscillator_period[i];
                    let slope = coefficients.oscillator_slope[i];
                    Oscillator {
                        phase: [-0.35, 0.7][i],
                        slope,
                        velocity: slope,
                        decision_period: period,
                        until_decision: period - 1,
                    }
                }),
                noise_state: 42,
            },
            rate_stages: std::array::from_fn(|_| RateStage {
                decimate: std::array::from_fn(|_| HalfBand::new(HALF_BAND.map(Vec::from))),
                interpolate: std::array::from_fn(|_| HalfBand::new(HALF_BAND.map(Vec::from))),
            }),
            block_delay: [[0.0; 2]; 128],
            input_group: [[0.0; 2]; 4],
            cursor: 0,
            gains,
            target: gains,
            gain_slew: (1.0 - f64::from(-1000.0 / (rate as f32 * 50.0)).exp()) as f32,
            transition: 1.0,
            transition_step: 1.0 / (rate as f32 * 0.008).max(1.0),
            old_predelay: coefficients.predelay,
            predelay_blend: 1.0,
            coefficients,
            ducking: Ducking::new(rate),
        }
    }

    pub fn clear(&mut self) {
        if let Some(settings) = self.pending.take() {
            self.apply(settings);
        }
        self.clear_signal();
        self.gains = self.target;
        self.transition = 1.0;
        self.old_predelay = self.coefficients.predelay;
        self.predelay_blend = 1.0;
        self.ducking.clear();
        self.motion.noise_state = 42;
        for (i, oscillator) in self.motion.oscillators.iter_mut().enumerate() {
            oscillator.phase = [-0.35, 0.7][i];
            oscillator.velocity = oscillator.slope;
            oscillator.until_decision = oscillator.decision_period - 1;
        }
    }

    fn clear_signal(&mut self) {
        self.tank.clear();
        for delay in &mut self.input_delays {
            delay.clear();
        }
        for delay in &mut self.fractional_delays {
            delay.delay.clear();
            delay.previous = 0.0;
        }
        for stage in &mut self.rate_stages {
            for half in stage.decimate.iter_mut().chain(&mut stage.interpolate) {
                half.previous = 0.0;
                for pass in half.branches.iter_mut().flatten() {
                    pass.state = 0.0;
                }
            }
        }
        self.input_filters = [self.coefficients.input; 2];
        self.feedback_filters = [self.coefficients.feedback; 2];
        self.damping_filters = [self.coefficients.damping; 2];
        self.output_filters = [self.coefficients.output; 2];
        self.block_delay.fill([0.0; 2]);
        self.input_group.fill([0.0; 2]);
        self.cursor = 0;
    }

    pub fn set(&mut self, settings: Settings) {
        if self.pending == Some(settings) || (self.pending.is_none() && self.settings == settings) {
            return;
        }
        if settings.color != self.settings.color || settings.size != self.settings.size {
            self.pending = Some(settings);
            self.target = mix_gains(settings.mix);
        } else {
            self.pending = None;
            self.apply(settings);
        }
    }

    fn apply(&mut self, settings: Settings) {
        let coefficients = Coefficients::new(self.rate, settings);
        let color_changed = settings.color != self.settings.color;
        if coefficients.predelay != self.coefficients.predelay {
            self.old_predelay = self.coefficients.predelay;
            self.predelay_blend = 0.0;
        }
        for channel in 0..2 {
            self.input_filters[channel].retune(coefficients.input);
            self.feedback_filters[channel].retune(coefficients.feedback);
            self.damping_filters[channel].retune(coefficients.damping);
            for (filter, new) in self.output_filters[channel]
                .iter_mut()
                .zip(coefficients.output)
            {
                filter.retune(new);
            }
            let oscillator = &mut self.motion.oscillators[channel];
            oscillator.slope = coefficients.oscillator_slope[channel];
            oscillator.velocity = oscillator.slope.copysign(oscillator.velocity);
            oscillator.decision_period = coefficients.oscillator_period[channel];
            oscillator.until_decision = oscillator.until_decision.min(oscillator.decision_period);
        }
        self.motion.depth = coefficients.depth;
        self.coefficients = coefficients;
        self.settings = settings;
        self.target = mix_gains(settings.mix);
        if color_changed {
            self.clear_signal();
            self.old_predelay = self.coefficients.predelay;
            self.predelay_blend = 1.0;
        }
    }

    /// Ducking attenuates only the wet return. Meters follow the wet signal and gain reduction.
    fn frame(&mut self, input: [f32; 2], mode: u8, amount: f32) -> ([f32; 2], [f32; 3]) {
        if self.pending.is_some() {
            self.transition = (self.transition - self.transition_step).max(0.0);
            if self.transition == 0.0 && self.cursor == 0 {
                let settings = self.pending.take().expect("pending transition");
                self.apply(settings);
            }
        } else if self.transition < 1.0 {
            self.transition = (self.transition + self.transition_step).min(1.0);
        }
        let stages = self.coefficients.stages;
        let ratio = 1 << stages;
        let delayed = self.block_delay[self.cursor];
        let group_pos = self.cursor % ratio;
        self.input_group[group_pos] =
            std::array::from_fn(|i| self.input_filters[i].process(input[i]));
        if group_pos + 1 == ratio {
            let mut work = self.input_group;
            let mut size = ratio;
            for stage in self.rate_stages[..stages].iter_mut().rev() {
                for i in 0..size / 2 {
                    work[i] = stage.down(work[2 * i], work[2 * i + 1]);
                }
                size /= 2;
            }
            work[0] = self.tank_frame(work[0]);
            for stage in &mut self.rate_stages[..stages] {
                let mut expanded = [[0.0; 2]; 4];
                for i in 0..size {
                    [expanded[2 * i], expanded[2 * i + 1]] = stage.up(work[i]);
                }
                work = expanded;
                size *= 2;
            }
            let write_start = self.cursor - group_pos;
            for (i, wet) in work[..size].iter_mut().enumerate() {
                for (channel, sample) in wet.iter_mut().enumerate() {
                    for filter in &mut self.output_filters[channel] {
                        *sample = filter.process(*sample);
                    }
                }
                self.block_delay[write_start + i] = *wet;
            }
        }
        self.cursor = (self.cursor + 1) & if stages == 2 { 127 } else { 63 };
        self.predelay_blend = (self.predelay_blend + self.transition_step).min(1.0);
        for (gain, target) in self.gains.iter_mut().zip(self.target) {
            *gain = (target - *gain) * self.gain_slew + *gain;
        }
        let reduction = self
            .ducking
            .process(input[0].abs().max(input[1].abs()), mode, amount);
        let wet =
            delayed.map(|sample| sample * self.gains[0] * self.transition * (1.0 - reduction));
        (
            std::array::from_fn(|i| wet[i] + self.gains[1] * input[i]),
            [wet[0].abs(), wet[1].abs(), reduction],
        )
    }

    fn tank_frame(&mut self, input: [f32; 2]) -> [f32; 2] {
        let c = &self.coefficients;
        for (channel, sample) in input.into_iter().enumerate() {
            let delay = &mut self.input_delays[channel];
            delay.write(0, sample);
            let previous = self.tank.read(c.feedback_taps[channel]);
            let low = self.feedback_filters[channel].process(previous);
            let [high_gain, low_gain] = c.feedback_gain;
            let mut source = delay.read(c.predelay);
            if self.predelay_blend < 1.0 {
                source = delay.read(self.old_predelay) * (1.0 - self.predelay_blend)
                    + source * self.predelay_blend;
            }
            let mixed = (previous - low) * high_gain + low * low_gain + source;
            self.tank.write(
                c.input_taps[channel],
                self.damping_filters[channel].process(mixed),
            );
            delay.advance();
        }
        for pair in c.early {
            pair.diffuse(&mut self.tank, true);
        }
        for pair in c.late {
            pair.diffuse(&mut self.tank, false);
        }
        let wet = c.output_taps.map(|taps| {
            taps.into_iter()
                .zip(c.output_weights)
                .fold(0.0, |sum, (tap, weight)| sum + self.tank.read(tap) * weight)
        });
        let distances = if self.motion.depth == 0.0 {
            [1.0; 2]
        } else {
            self.motion.distances(c.quantized)
        };
        for (channel, tap) in c.modulated_taps.into_iter().enumerate() {
            let sample = self.tank.read(tap);
            self.tank.write(
                tap,
                self.fractional_delays[channel].process(sample, distances[channel], c.quantized),
            );
        }
        self.tank.advance();
        wet
    }

    pub fn process(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        mode: u8,
        amount: f32,
    ) -> [f32; 3] {
        let mut peaks = [0.0_f32; 3];
        for (left, right) in left.iter_mut().zip(right.iter_mut()) {
            let (output, levels) = self.frame([*left, *right], mode, amount);
            [*left, *right] = output;
            for (peak, level) in peaks.iter_mut().zip(levels) {
                *peak = peak.max(level);
            }
        }
        peaks
    }
}

/// Used by an engine-only render of a native saved mixer slot.
pub(crate) struct SavedHall(ConcertHall, u8, f32);

impl SavedHall {
    pub(crate) fn from_state(bytes: &[u8], rate: u32) -> Option<Self> {
        let (active, settings) = read_state(bytes)?;
        let (mode, amount) = super::reverb::Reverb::duck_settings(bytes);
        active.then(|| {
            Self(
                ConcertHall::new(rate, settings),
                mode,
                f32::from(amount) / 100.0,
            )
        })
    }
}

impl super::Effect for SavedHall {
    fn process(&mut self, buf: &mut [f32]) {
        for frame in buf.chunks_exact_mut(2) {
            let (output, _) = self.0.frame([frame[0], frame[1]], self.1, self.2);
            frame.copy_from_slice(&output);
        }
    }

    fn reset(&mut self) {
        self.0.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concert_hall_preserves_ducking_and_the_dry_path() {
        let render = |mode, amount, mix| {
            let rate = 48000;
            let mut hall = ConcertHall::new(
                rate,
                Settings {
                    mix,
                    ..Settings::default()
                },
            );
            let source: Vec<f32> = (0..rate).map(|i| (i as f32 * 0.16).sin() * 0.45).collect();
            let mut left = source.clone();
            let mut right = vec![0.0; source.len()];
            let peaks = hall.process(&mut left, &mut right, mode, amount);
            (left, right, peaks, source)
        };
        let bypass = render(0, 1.0, 100.0);
        let hard = render(2, 1.0, 100.0);
        assert!(hard.2[2] > 0.7 && hard.2[2] < 0.92);
        assert!(hard.2[0] < bypass.2[0] && hard.2[1] < bypass.2[1]);
        assert_eq!(render(2, 0.0, 100.0).0, bypass.0);
        let dry = render(2, 1.0, 0.0);
        assert_eq!((dry.0, dry.2[0], dry.2[1]), (dry.3, 0.0, 0.0));
    }

    #[test]
    fn concert_hall_automation_is_independent_of_host_block_size() {
        let render = |block| {
            let mut hall = ConcertHall::new(96000, Settings::default());
            let mut left = vec![0.0; 32000];
            let mut right = left.clone();
            for i in [3, 1600, 7000, 16000] {
                left[i] = 0.5;
                right[i + 79] = -0.3;
            }
            for (start, end, size, color, predelay) in [
                (0, 5000, 100.0, Color::Seventies, 20.0),
                (5000, 9000, 42.0, Color::Seventies, 300.0),
                (9000, 32000, 25.0, Color::Now, 4.0),
            ] {
                for (l, r) in left[start..end]
                    .chunks_mut(block)
                    .zip(right[start..end].chunks_mut(block))
                {
                    hall.set(Settings {
                        size,
                        color,
                        predelay,
                        ..Settings::default()
                    });
                    hall.process(l, r, 1, 0.6);
                }
            }
            assert_eq!(hall.settings.color, Color::Now);
            assert!(
                left.iter()
                    .chain(&right)
                    .all(|sample| sample.is_finite() && sample.abs() < 1.0)
            );
            assert!(left[18000..].iter().any(|sample| sample.abs() > 0.0001));
            (left, right)
        };
        assert_eq!(render(512), render(37));
    }
}
