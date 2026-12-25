// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Saved rhythm patterns. The audio thread copies fixed-size snapshots when edits arrive.
use serde::{Deserialize, Serialize};
use std::sync::{
    Mutex, RwLock,
    atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
};

pub(crate) const FIELD: &str = "ml_time_rhythm_v1";
pub(crate) const LANES: usize = 8;
pub(crate) const STEPS: usize = 16;
pub(crate) const SCOPE_POINTS: usize = 96;
pub(crate) const BANDS: usize = 3;
pub(crate) const LFO_COUNT: usize = 4;
pub(crate) const DIVISIONS: [(&str, f64); 7] = [
    ("1/64", 0.0625),
    ("1/32", 0.125),
    ("1/16", 0.25),
    ("1/8", 0.5),
    ("1/4", 1.),
    ("1/2", 2.),
    ("1 bar", 4.),
];
pub(crate) const CLOCKS: [(&str, f64); 3] =
    [("Straight", 1.), ("Triplet", 2. / 3.), ("Dotted", 1.5)];

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) enum Shape {
    #[default]
    Hold,
    Rise,
    Fall,
    Tent,
    Pulse,
    Sine,
    Dip,
}
impl Shape {
    pub const ALL: [Self; 7] = [
        Self::Hold,
        Self::Rise,
        Self::Fall,
        Self::Tent,
        Self::Pulse,
        Self::Sine,
        Self::Dip,
    ];
    pub fn name(self) -> &'static str {
        ["Hold", "Rise", "Fall", "Tent", "Pulse", "Sine", "Dip"][self as usize]
    }
    pub fn at(self, x: f32) -> f32 {
        match self {
            Self::Hold => 1.,
            Self::Rise => x,
            Self::Fall => 1. - x,
            Self::Tent => 1. - (2. * x - 1.).abs(),
            Self::Pulse => f32::from(u8::from(x < 0.5)),
            Self::Sine => (std::f32::consts::PI * x).sin(),
            Self::Dip => (2. * x - 1.).abs(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) enum Action {
    #[default]
    Gate,
    Repeat,
    Reverse,
    Grain,
}
impl Action {
    pub const ALL: [Self; 4] = [Self::Gate, Self::Repeat, Self::Reverse, Self::Grain];
    pub fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }
    pub fn name(self) -> &'static str {
        ["Gate", "Repeat", "Reverse", "Grain"][self as usize]
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) enum Target {
    #[default]
    None,
    Cutoff,
    Resonance,
    Pan,
    Gain,
    GrainPitch,
    GrainSize,
    Scatter,
    Drive,
    Delay,
    Reverb,
    Mix,
    Depth,
    BandMix,
    Grit,
    Chaos,
    Feedback,
    Compressor,
    Shimmer,
    Lfo1Rate,
    Lfo2Rate,
    Lfo3Rate,
    Lfo4Rate,
}
impl Target {
    pub const ALL: [Self; 23] = [
        Self::None,
        Self::Cutoff,
        Self::Resonance,
        Self::Pan,
        Self::Gain,
        Self::GrainPitch,
        Self::GrainSize,
        Self::Scatter,
        Self::Drive,
        Self::Delay,
        Self::Reverb,
        Self::Mix,
        Self::Depth,
        Self::BandMix,
        Self::Grit,
        Self::Chaos,
        Self::Feedback,
        Self::Compressor,
        Self::Shimmer,
        Self::Lfo1Rate,
        Self::Lfo2Rate,
        Self::Lfo3Rate,
        Self::Lfo4Rate,
    ];
    pub fn name(self) -> &'static str {
        [
            "Off",
            "Cutoff",
            "Resonance",
            "Pan",
            "Gain",
            "Grain pitch",
            "Grain size",
            "Scatter",
            "Drive",
            "Delay",
            "Reverb",
            "Mix",
            "Gate depth",
            "Band mix",
            "Grit",
            "Chaos",
            "Feedback",
            "Dynamics",
            "Shimmer",
            "LFO 1 rate",
            "LFO 2 rate",
            "LFO 3 rate",
            "LFO 4 rate",
        ][self as usize]
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Route {
    pub target: Target,
    pub depth: i8,
    pub bipolar: bool,
}
impl Route {
    fn sanitize(&mut self) {
        self.depth = self.depth.clamp(-100, 100);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Step {
    pub on: bool,
    pub shape: Shape,
    pub action: Action,
    pub morph: u8,
    pub level: u8,
    pub ratchets: u8,
    pub offset: i8,
}
impl Default for Step {
    fn default() -> Self {
        Self {
            on: true,
            shape: Shape::Hold,
            action: Action::Gate,
            morph: 0,
            level: 100,
            ratchets: 1,
            offset: 0,
        }
    }
}
impl Step {
    pub fn envelope(self, phase: f32) -> f32 {
        if !self.on {
            return 0.;
        }
        let shape = self.shape.at(phase);
        let next = Shape::ALL[(self.shape as usize + 1) % Shape::ALL.len()].at(phase);
        (shape + (next - shape) * f32::from(self.morph) * 0.01) * f32::from(self.level) * 0.01
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Lane {
    pub steps: [Step; STEPS],
    pub length: u8,
    pub rate: u8,
    pub clock: u8,
    pub swing: i8,
    pub route: Route,
}
impl Default for Lane {
    fn default() -> Self {
        Self {
            steps: [Step::default(); STEPS],
            length: 16,
            rate: 2,
            clock: 0,
            swing: 0,
            route: Route::default(),
        }
    }
}
impl Lane {
    pub fn duration(self, bar_beats: f64) -> f64 {
        let beat = if usize::from(self.rate) == DIVISIONS.len() - 1 {
            bar_beats
        } else {
            DIVISIONS[self.rate as usize].1
        };
        beat * CLOCKS[self.clock as usize].1
    }
    // Swing shifts every second start. Offset can anticipate a step across the loop seam.
    pub fn offset(&self, index: usize) -> f64 {
        f64::from(self.swing) * f64::from((index & 1) as u8) * 0.004
            + f64::from(self.steps[index].offset) * 0.004
    }
    pub fn position(&self, beat: f64, step_beats: f64) -> (i64, usize, f32, f64, f64) {
        let position = beat / step_beats;
        let grid_step = position.floor() as i64;
        let length = i64::from(self.length);
        let index = |step: i64| step.rem_euclid(length) as usize;
        let start = |step: i64| step as f64 + self.offset(index(step));
        let step = if position >= start(grid_step + 1) {
            grid_step + 1
        } else if position < start(grid_step) {
            grid_step - 1
        } else {
            grid_step
        };
        let from = start(step);
        let width = start(step + 1) - from;
        let phase = ((position - from) / width).clamp(0., 1.) as f32;
        (
            step,
            index(step),
            phase,
            from * step_beats,
            width * step_beats,
        )
    }
    pub fn voice(&self, beat: f64, step_beats: f64) -> f32 {
        let (_, i, phase, _, _) = self.position(beat, step_beats);
        let step = self.steps[i];
        step.envelope((phase * f32::from(step.ratchets)).fract())
    }
}

pub(crate) const FILTERS: &[&str] = &["Low-pass", "Band-pass", "High-pass"];
pub(crate) const HEAT_MODES: &[&str] = &[
    "Tube",
    "Tape",
    "Soft clip",
    "Hard clip",
    "Diode",
    "Fuzz",
    "Fold",
    "Transformer",
    "Sine",
    "Rectify",
];
pub(crate) const CHAOS_SCOPES: &[&str] = &["Steps", "Ratchets", "Repeats", "Pitch", "FX throws"];

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Band {
    pub lane: u8,
    pub bypass: bool,
    pub solo: bool,
    pub cutoff: u8,
    pub resonance: u8,
    pub pan: i8,
    pub gain: i8,
    pub grain_size: u8,
    pub grain_pitch: i8,
    pub scatter: u8,
    pub edge: u8,
    pub filter: u8,
    pub grit: u8,
    pub depth: u8,
    pub mix: u8,
}
impl Default for Band {
    fn default() -> Self {
        Self {
            lane: 0,
            bypass: false,
            solo: false,
            cutoff: 100,
            resonance: 0,
            pan: 0,
            gain: 0,
            grain_size: 38,
            grain_pitch: 0,
            scatter: 0,
            edge: 30,
            filter: 0,
            grit: 0,
            depth: 100,
            mix: 100,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Lfo {
    pub shape: Shape,
    pub rate: u8,
    pub phase: u8,
    pub route: Route,
}
impl Default for Lfo {
    fn default() -> Self {
        Self {
            shape: Shape::Sine,
            rate: 6,
            phase: 0,
            route: Route::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Effects {
    pub compressor: u8,
    pub upward: bool,
    pub drive: u8,
    pub delay: u8,
    pub delay_rate: u8,
    pub feedback: u8,
    pub shift: i8,
    pub reverb: u8,
    pub shimmer: u8,
    pub ott: bool,
    pub auto_time: bool,
    pub comp_time: u8,
    pub comp_out: i8,
    pub comp_bands: [u8; 3],
    pub heat: bool,
    pub heat_mode: u8,
    pub heat_mix: u8,
    pub bias: i8,
    pub ping: bool,
    pub freq: bool,
    pub delay_feel: u8,
    pub delay_tone: u8,
    pub room_size: u8,
    pub decay: u16,
    pub damp: u8,
    pub pre: u8,
    pub shimmer_pitch: i8,
    pub gated_room: bool,
}

impl Default for Effects {
    fn default() -> Self {
        Self {
            compressor: 0,
            upward: false,
            drive: 0,
            delay: 0,
            delay_rate: 3,
            feedback: 32,
            shift: 0,
            reverb: 0,
            shimmer: 0,
            ott: false,
            auto_time: true,
            comp_time: 40,
            comp_out: 0,
            comp_bands: [70; 3],
            heat: true,
            heat_mode: 0,
            heat_mix: 100,
            bias: 0,
            ping: true,
            freq: true,
            delay_feel: 0,
            delay_tone: 100,
            room_size: 50,
            decay: 240,
            damp: 50,
            pre: 6,
            shimmer_pitch: 12,
            gated_room: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Patch {
    pub lanes: [Lane; LANES],
    pub bands: [Band; BANDS],
    pub lfos: [Lfo; LFO_COUNT],
    pub fx: Effects,
    pub enabled: bool,
    pub multiband: bool,
    pub two_band: bool,
    pub chaos_amount: u8,
    pub chaos_scope: u8,
    pub extra_routes: [[Route; 3]; LANES + LFO_COUNT],
    pub crossover: [u16; 2],
    pub global_filter: bool,
    pub seed: u32,
}
impl Default for Patch {
    fn default() -> Self {
        let mut bands = [Band::default(); BANDS];
        for (index, band) in bands.iter_mut().enumerate() {
            band.lane = index as u8;
        }
        Self {
            lanes: std::array::from_fn(preset),
            bands,
            lfos: [Lfo::default(); LFO_COUNT],
            fx: Effects {
                delay_rate: 3,
                feedback: 32,
                ..Effects::default()
            },
            enabled: true,
            multiband: false,
            two_band: false,
            chaos_amount: 0,
            chaos_scope: 31,
            extra_routes: [[Route::default(); 3]; LANES + LFO_COUNT],
            crossover: [220, 2800],
            global_filter: false,
            seed: 21763,
        }
    }
}
impl Patch {
    pub fn band_count(&self) -> usize {
        if !self.multiband {
            1
        } else if self.two_band {
            2
        } else {
            3
        }
    }

    pub fn set_bands(&mut self, count: usize) {
        self.multiband = count > 1;
        self.two_band = count == 2;
    }

    pub fn route(&mut self, source: usize, slot: usize) -> &mut Route {
        if slot > 0 {
            &mut self.extra_routes[source][slot - 1]
        } else if source < LANES {
            &mut self.lanes[source].route
        } else {
            &mut self.lfos[source - LANES].route
        }
    }

    pub fn randomize_lane(&mut self, lane: usize) {
        self.vary(lane, 0, false);
        let length = if self.seed & 3 == 0 {
            8 + (self.seed >> 16) as u8 % 9
        } else {
            16
        };
        self.lanes[lane].length = length;
    }

    pub fn sanitize(&mut self) {
        self.crossover[0] = self.crossover[0].clamp(40, 2000);
        self.crossover[1] = self.crossover[1].clamp(self.crossover[0] + 100, 12000);
        for lane in &mut self.lanes {
            lane.length = lane.length.clamp(1, STEPS as u8);
            lane.rate = lane.rate.min((DIVISIONS.len() - 1) as u8);
            lane.clock = lane.clock.min((CLOCKS.len() - 1) as u8);
            lane.swing = lane.swing.clamp(-45, 45);
            lane.route.sanitize();
            for step in &mut lane.steps {
                step.morph = step.morph.min(100);
                step.level = step.level.min(100);
                step.ratchets = step.ratchets.clamp(1, 8);
                step.offset = step.offset.clamp(-35, 35);
            }
        }
        self.chaos_amount = self.chaos_amount.min(100);
        self.chaos_scope &= 31;
        for route in self.extra_routes.iter_mut().flatten() {
            route.sanitize();
        }
        for band in &mut self.bands {
            band.lane = band.lane.min((LANES - 1) as u8);
            band.cutoff = band.cutoff.min(100);
            band.resonance = band.resonance.min(100);
            band.pan = band.pan.clamp(-100, 100);
            band.gain = band.gain.clamp(-100, 48);
            band.grain_size = band.grain_size.min(100);
            band.grain_pitch = band.grain_pitch.clamp(-24, 24);
            band.scatter = band.scatter.min(100);
            band.edge = band.edge.min(100);
            band.filter = band.filter.min(2);
            band.grit = band.grit.min(100);
            band.depth = band.depth.min(100);
            band.mix = band.mix.min(100);
        }
        for lfo in &mut self.lfos {
            lfo.rate = lfo.rate.min((DIVISIONS.len() - 1) as u8 + 2);
            lfo.phase = lfo.phase.min(100);
            lfo.route.sanitize();
        }
        self.fx.compressor = self.fx.compressor.min(100);
        self.fx.drive = self.fx.drive.min(100);
        self.fx.delay = self.fx.delay.min(100);
        self.fx.delay_rate = self.fx.delay_rate.min((DIVISIONS.len() - 1) as u8);
        self.fx.feedback = self.fx.feedback.min(90);
        self.fx.shift = self.fx.shift.clamp(-24, 24);
        self.fx.reverb = self.fx.reverb.min(100);
        self.fx.shimmer = self.fx.shimmer.min(100);
        self.fx.comp_time = self.fx.comp_time.min(100);
        self.fx.comp_out = self.fx.comp_out.clamp(-60, 24);
        for level in &mut self.fx.comp_bands {
            *level = (*level).min(100);
        }
        self.fx.heat_mode = self.fx.heat_mode.min((HEAT_MODES.len() - 1) as u8);
        self.fx.heat_mix = self.fx.heat_mix.min(100);
        self.fx.bias = self.fx.bias.clamp(-50, 50);
        self.fx.delay_feel = self.fx.delay_feel.min(2);
        self.fx.delay_tone = self.fx.delay_tone.min(100);
        self.fx.room_size = self.fx.room_size.min(100);
        self.fx.decay = self.fx.decay.clamp(20, 1200);
        self.fx.damp = self.fx.damp.min(100);
        self.fx.shimmer_pitch = self.fx.shimmer_pitch.clamp(-24, 24);
    }

    pub fn vary(&mut self, lane: usize, page: usize, chaos: bool) {
        let mut random = self.seed;
        let mut next = |limit| {
            random = random.wrapping_mul(1664525).wrapping_add(1013904223);
            (random >> 16) % limit
        };
        match page {
            1 => {
                let lfo = &mut self.lfos[lane.min(LFO_COUNT - 1)];
                lfo.shape = Shape::ALL[next(7u32) as usize];
                lfo.rate = next(9) as u8;
                lfo.phase = next(100) as u8;
                if chaos || lfo.route.target == Target::None {
                    lfo.route.target = Target::ALL[1 + next(Target::ALL.len() as u32 - 1) as usize];
                }
                lfo.route.depth = 20 + next(55) as i8;
            }
            2 => {
                self.fx.delay = next(49) as u8;
                self.fx.reverb = next(40) as u8;
                self.fx.drive = next(40) as u8;
                if chaos {
                    self.fx.feedback = 20 + next(55) as u8;
                    self.fx.shift = next(25) as i8 - 12;
                    self.fx.shimmer = next(45) as u8;
                    self.fx.compressor = next(55) as u8;
                    self.fx.upward = next(2) == 1;
                }
            }
            _ => {
                let pattern = &mut self.lanes[lane];
                for step in &mut pattern.steps[..usize::from(pattern.length)] {
                    step.on = next(5) > 0;
                    step.shape = Shape::ALL[next(7) as usize];
                    step.ratchets = 1 + next(if chaos { 6 } else { 3 }) as u8;
                    if chaos {
                        step.action = Action::ALL[next(4) as usize];
                        step.offset = next(37) as i8 - 18;
                        step.morph = next(100) as u8;
                    }
                }
                pattern.steps[0].on = true;
            }
        }
        self.seed = random;
    }
}

pub(crate) const PRESET_NAMES: [&str; LANES] = [
    "Pocket Gate",
    "Backspin",
    "Scatter Bloom",
    "Skipping Tape",
    "Side Pulse",
    "Broken Glass",
    "Offbeat Rise",
    "Slow Relay",
];

pub(crate) fn preset(index: usize) -> Lane {
    let mut lane = Lane::default();
    for (i, step) in lane.steps.iter_mut().enumerate() {
        match index % LANES {
            0 => {
                step.on = !matches!(i, 2 | 6 | 9 | 14);
                step.shape = if i % 4 == 3 { Shape::Fall } else { Shape::Hold };
            }
            1 => {
                step.action = if i % 4 == 1 {
                    Action::Reverse
                } else {
                    Action::Gate
                };
                step.shape = Shape::Tent;
            }
            2 => {
                step.action = if i % 3 == 1 {
                    Action::Grain
                } else {
                    Action::Gate
                };
                step.shape = Shape::Sine;
                step.ratchets = 1 + (i % 3) as u8;
            }
            3 => {
                step.action = if i % 4 >= 2 {
                    Action::Repeat
                } else {
                    Action::Gate
                };
                step.ratchets = 1 + (i % 4) as u8;
            }
            4 => {
                step.on = i % 2 == 1;
                step.shape = Shape::Pulse;
            }
            5 => {
                step.action = Action::ALL[i % 4];
                step.ratchets = 1 + (i % 5) as u8;
                step.shape = Shape::Fall;
            }
            6 => {
                step.on = i % 3 != 0;
                step.shape = Shape::Rise;
            }
            _ => {
                step.shape = if i % 2 == 0 { Shape::Dip } else { Shape::Fall };
                step.action = if i % 4 == 3 {
                    Action::Reverse
                } else {
                    Action::Gate
                };
            }
        }
    }
    if index == 6 {
        lane.length = 12;
        lane.clock = 1;
    } else if index == 7 {
        lane.rate = 3;
        lane.clock = 2;
    }
    lane
}

pub(crate) struct Shared {
    patch: RwLock<Patch>,
    revision: AtomicU64,
    enabled: AtomicBool,
    epoch: AtomicU64,
    edits: Mutex<Vec<String>>,
    pub(crate) phase: [AtomicU32; LANES],
    pub(crate) peak: [AtomicU32; BANDS],
    pub(crate) modulation: [AtomicU32; Target::ALL.len()],
    pub(crate) wave: [AtomicU32; SCOPE_POINTS],
    pub(crate) wave_cursor: AtomicU32,
    pub(crate) display: AtomicBool,
    pub(crate) capture: super::time_rhythm_capture::Capture,
    pub(crate) frame: AtomicU32,
    pub(crate) bpm: AtomicU32,
    pub(crate) bar: AtomicU32,
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            patch: RwLock::new(Patch::default()),
            revision: AtomicU64::new(1),
            enabled: AtomicBool::new(true),
            epoch: AtomicU64::new(0),
            edits: Mutex::new(Vec::new()),
            phase: std::array::from_fn(|_| AtomicU32::new(u32::MAX)),
            peak: std::array::from_fn(|_| AtomicU32::new(0)),
            modulation: std::array::from_fn(|_| AtomicU32::new(0)),
            wave: std::array::from_fn(|_| AtomicU32::new(0)),
            wave_cursor: AtomicU32::new(0),
            display: AtomicBool::new(false),
            capture: Default::default(),
            frame: AtomicU32::new(0),
            bpm: AtomicU32::new(120f32.to_bits()),
            bar: AtomicU32::new(4f32.to_bits()),
        }
    }
}
impl Shared {
    pub fn read(&self) -> Patch {
        *self.patch.read().unwrap()
    }
    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }
    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }
    pub fn replace(&self, patch: Patch) {
        *self.patch.write().unwrap() = patch;
        self.enabled.store(patch.enabled, Ordering::Release);
        self.revision.fetch_add(1, Ordering::Release);
    }
    pub fn refresh(&self, previous: &mut u64, cached: &mut Patch) {
        let revision = self.revision.load(Ordering::Acquire);
        if revision != *previous
            && let Ok(patch) = self.patch.try_read()
        {
            *cached = *patch;
            *previous = revision;
        }
    }
    pub fn load(&self, value: Option<&String>) {
        let mut patch = match value {
            Some(value) if value.len() <= 32768 => {
                let Ok(patch) = serde_json::from_str::<Patch>(value) else {
                    return;
                };
                patch
            }
            Some(_) => return,
            None => Patch {
                enabled: false,
                ..Patch::default()
            },
        };
        patch.sanitize();
        if patch != self.read() {
            self.replace(patch);
            self.epoch.fetch_add(1, Ordering::Release);
        }
    }
    pub fn mark_edit(&self, before: &Patch) {
        if self.read() != *before
            && let Ok(value) = serde_json::to_string(before)
        {
            let mut edits = self.edits.lock().unwrap();
            if edits.len() >= 128 {
                edits.remove(0);
            }
            edits.push(serde_json::json!({"fields": { FIELD: value }}).to_string());
        }
    }
    pub fn edits(&self) -> Vec<String> {
        std::mem::take(&mut *self.edits.lock().unwrap())
    }
}
