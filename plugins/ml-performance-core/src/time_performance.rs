// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use lemon_small_fx::params::FxParams;
use nih_plug::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

pub const PAD_COUNT: usize = 16;
pub const MAX_POINTS: usize = 512;
pub const MAX_BANK_BYTES: usize = 3 * 1024 * 1024;
pub const STATE_KEY: &str = "ml_time_performance_v1";

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
    pub tension: f32,
    /// Segment entering this point, using the envelope file's curve numbering.
    pub shape: u8,
}

impl Point {
    pub const fn new(x: f64, y: f64, shape: u8) -> Self {
        Self {
            x,
            y,
            shape,
            tension: 0.,
        }
    }
}

pub const SHAPES: [&str; 11] = [
    "Single Curve",
    "Double Curve",
    "Hold",
    "Stairs",
    "Smooth Stairs",
    "Pulse",
    "Wave",
    "Alt Single Curve",
    "Alt Double Curve",
    "Half Sine",
    "Smooth",
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Curve(pub Vec<Point>);

impl Curve {
    pub fn flat(value: f64) -> Self {
        Self(vec![Point::new(0., value, 0), Point::new(1., value, 0)])
    }

    pub fn valid(&self) -> bool {
        (2..=MAX_POINTS).contains(&self.0.len())
            && self.0[0].x == 0.
            && self.0.last().is_some_and(|p| p.x == 1.)
            && self.0.windows(2).all(|p| p[0].x <= p[1].x)
            && self.0.iter().all(|p| {
                (0. ..=1.).contains(&p.x)
                    && (0. ..=1.).contains(&p.y)
                    && (-1. ..=1.).contains(&p.tension)
                    && usize::from(p.shape) < SHAPES.len()
            })
    }

    pub fn value(&self, x: f64) -> f64 {
        value(&self.0, x)
    }
}

fn bend(t: f64, tension: f64) -> f64 {
    if tension.abs() < 1e-6 {
        return t;
    }
    let power = 2f64.powf(4. * tension.abs());
    if tension < 0. {
        t.powf(power)
    } else {
        1. - (1. - t).powf(power)
    }
}

fn smooth(t: f64) -> f64 {
    t * t * (3. - 2. * t)
}

fn value(points: &[Point], x: f64) -> f64 {
    let upper = points.partition_point(|p| p.x <= x);
    if upper == 0 {
        return points[0].y;
    }
    if upper == points.len() {
        return points[upper - 1].y;
    }
    let (a, b) = (points[upper - 1], points[upper]);
    let t = (x - a.x) / (b.x - a.x);
    let k = f64::from(b.tension);
    let steps = 2. + (k.abs() * 14.).round();
    let s = match b.shape {
        1 | 8 => {
            let tension = if b.shape == 8 { -k } else { k };
            if t < 0.5 {
                0.5 * bend(t * 2., tension)
            } else {
                0.5 + 0.5 * bend(t * 2. - 1., -tension)
            }
        }
        2 => 0.,
        3 => (t * steps).floor() / steps,
        4 => ((t * steps).floor() + smooth((t * steps).fract())) / steps,
        5 => f64::from(u8::from(t >= 0.5 + k * 0.45)),
        6 => (t + (t * std::f64::consts::TAU).sin() * (0.12 + k.abs() * 0.22)).clamp(0., 1.),
        7 => bend(t, -k),
        9 => (t * std::f64::consts::FRAC_PI_2).sin(),
        10 => smooth(bend(t, k)),
        _ => bend(t, k),
    };
    a.y + (b.y - a.y) * s
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlayMode {
    #[default]
    Loop,
    Once,
    Hold,
}

impl PlayMode {
    pub fn caption(self) -> &'static str {
        match self {
            Self::Loop => "Loop",
            Self::Once => "One shot",
            Self::Hold => "Hold",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Loop => Self::Once,
            Self::Once => Self::Hold,
            Self::Hold => Self::Loop,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pattern {
    pub name: String,
    pub time: Curve,
    pub volume: Curve,
    pub mode: PlayMode,
}

impl Pattern {
    pub fn empty() -> Self {
        Self {
            name: "Straight".into(),
            time: Curve::flat(0.),
            volume: Curve::flat(1.),
            mode: PlayMode::Loop,
        }
    }

    pub fn valid(&self) -> bool {
        !self.name.is_empty()
            && self.name.chars().count() <= 96
            && !self.name.chars().any(char::is_control)
            && self.time.valid()
            && self.volume.valid()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bank(pub [Pattern; PAD_COUNT]);

impl Bank {
    pub fn valid(&self) -> bool {
        self.0.iter().all(Pattern::valid)
    }
}

impl Default for Bank {
    fn default() -> Self {
        Self(std::array::from_fn(|i| {
            let mut p = Pattern::empty();
            let line = |values: &[(f64, f64)], shape| {
                Curve(
                    values
                        .iter()
                        .map(|&(x, y)| Point::new(x, y, shape))
                        .collect(),
                )
            };
            match i {
                0 => {}
                1 => {
                    p.name = "Half Speed".into();
                    p.time = line(&[(0., 0.), (1., 0.25)], 0);
                }
                2 => {
                    p.name = "Reverse Bar".into();
                    p.time = line(&[(0., 0.), (1., 1.)], 0);
                }
                3 => {
                    p.name = "Slow to Stop".into();
                    p.time = line(&[(0., 0.), (0.5, 0.06), (1., 0.26)], 10);
                }
                4..=7 => {
                    let count = [4, 8, 12, 16][i - 4];
                    p.name = format!("{} Chops", count);
                    let mut nodes = Vec::with_capacity(count * 2 + 1);
                    for j in 0..count {
                        nodes.push(Point::new(j as f64 / count as f64, 1., 2));
                        nodes.push(Point::new((j as f64 + 0.58) / count as f64, 0., 2));
                    }
                    nodes.push(Point::new(1., 1., 2));
                    p.volume = Curve(nodes);
                }
                8..=11 => {
                    let count = [2, 3, 4, 8][i - 8];
                    p.name = format!("{} Repeats", count);
                    let mut nodes = vec![Point::new(0., 0., 0)];
                    for j in 1..=count {
                        let x = j as f64 / count as f64;
                        nodes.push(Point::new(x, 0.5 * x, 0));
                        if j < count {
                            nodes.push(Point::new(x, 0.5 * x, 0));
                        }
                    }
                    // Snap the read head back to the start of the first slice on each subdivision.
                    for j in (1..nodes.len() - 1).step_by(2) {
                        nodes[j].y = (nodes[j].x - 1. / count as f64) * 0.5;
                    }
                    p.time = Curve(nodes);
                }
                12 => {
                    p.name = "Backspin".into();
                    p.time = line(&[(0., 0.), (0.18, 0.21), (0.52, 0.30), (1., 0.)], 10);
                    p.mode = PlayMode::Once;
                }
                13 => {
                    p.name = "Push Pull".into();
                    p.time = line(
                        &[
                            (0., 0.08),
                            (0.25, 0.16),
                            (0.5, 0.03),
                            (0.75, 0.15),
                            (1., 0.08),
                        ],
                        6,
                    );
                }
                14 => {
                    p.name = "Tape Flutter".into();
                    p.time = line(
                        &[
                            (0., 0.015),
                            (0.25, 0.009),
                            (0.5, 0.02),
                            (0.75, 0.011),
                            (1., 0.015),
                        ],
                        10,
                    );
                }
                _ => {
                    p.name = "Swing Pump".into();
                    p.volume = line(
                        &[
                            (0., 1.),
                            (0.17, 0.18),
                            (0.37, 0.95),
                            (0.51, 0.38),
                            (0.73, 1.),
                            (0.87, 0.25),
                            (1., 1.),
                        ],
                        10,
                    );
                }
            }
            p
        }))
    }
}

pub struct SharedBank {
    bank: RwLock<Bank>,
    preview: RwLock<Option<Pattern>>,
    revision: AtomicU64,
    command: AtomicU64,
}

impl Default for SharedBank {
    fn default() -> Self {
        Self {
            bank: RwLock::new(Bank::default()),
            preview: RwLock::new(None),
            revision: AtomicU64::new(1),
            command: AtomicU64::new(0),
        }
    }
}

impl SharedBank {
    pub fn bank(&self) -> Bank {
        self.bank.read().unwrap().clone()
    }

    pub fn replace(&self, bank: Bank) {
        *self.bank.write().unwrap() = bank;
        self.revision.fetch_add(1, Ordering::Release);
    }

    pub fn preview(&self, pattern: Option<Pattern>) {
        *self.preview.write().unwrap() = pattern;
        self.revision.fetch_add(1, Ordering::Release);
    }

    pub fn signal(&self, slot: usize, down: bool) {
        let value = (slot as u64) << 1 | u64::from(down);
        let _ = self
            .command
            .try_update(Ordering::Release, Ordering::Relaxed, |old| {
                Some((old & !31).wrapping_add(32) | value)
            });
    }

    pub fn command(&self) -> u64 {
        self.command.load(Ordering::Acquire)
    }

    pub fn refresh(&self, audio: &mut AudioBank) {
        let revision = self.revision.load(Ordering::Acquire);
        if revision != audio.revision
            && let Ok(bank) = self.bank.try_read()
            && let Ok(preview) = self.preview.try_read()
        {
            for (dst, src) in audio.slots.iter_mut().zip(&bank.0) {
                dst.time.read_from(&src.time);
                dst.volume.read_from(&src.volume);
                dst.mode = src.mode;
            }
            audio.preview_active = preview.is_some();
            if let Some(p) = preview.as_ref() {
                audio.preview.time.read_from(&p.time);
                audio.preview.volume.read_from(&p.volume);
            }
            audio.revision = revision;
        }
    }
}

pub struct PerformanceParams {
    pub base: Arc<FxParams>,
    pub bank: Arc<SharedBank>,
    pub(crate) rhythm: Arc<crate::time_rhythm::Shared>,
}

// The wrapper holds the base plugin's stable parameter pointers for its whole lifetime.
unsafe impl Params for PerformanceParams {
    fn param_map(&self) -> Vec<(String, ParamPtr, String)> {
        self.base.param_map()
    }

    fn serialize_fields(&self) -> BTreeMap<String, String> {
        let mut fields = self.base.serialize_fields();
        if let Ok(value) = serde_json::to_string(&*self.bank.bank.read().unwrap()) {
            fields.insert(STATE_KEY.into(), value);
        }
        if let Ok(value) = serde_json::to_string(&self.rhythm.read()) {
            fields.insert(crate::time_rhythm::FIELD.into(), value);
        }
        fields
    }

    fn deserialize_fields(&self, serialized: &BTreeMap<String, String>) {
        self.base.deserialize_fields(serialized);
        self.rhythm.load(serialized.get(crate::time_rhythm::FIELD));
        match serialized.get(STATE_KEY) {
            None => self.bank.replace(Bank::default()),
            Some(value) => {
                if value.len() <= MAX_BANK_BYTES
                    && let Ok(bank) = serde_json::from_str::<Bank>(value)
                    && bank.valid()
                {
                    self.bank.replace(bank);
                }
            }
        }
    }
}

pub struct AudioCurve {
    points: Box<[Point]>,
    len: usize,
}

impl AudioCurve {
    fn new() -> Self {
        Self {
            points: vec![Point::default(); MAX_POINTS].into_boxed_slice(),
            len: 0,
        }
    }
    fn read_from(&mut self, curve: &Curve) {
        self.len = curve.0.len();
        self.points[..self.len].copy_from_slice(&curve.0);
    }
    pub fn value(&self, phase: f64, fallback: f64) -> f64 {
        if self.len == 0 {
            fallback
        } else {
            value(&self.points[..self.len], phase)
        }
    }
}

pub struct AudioSlot {
    pub time: AudioCurve,
    pub volume: AudioCurve,
    pub mode: PlayMode,
}

pub struct AudioBank {
    pub slots: [AudioSlot; PAD_COUNT],
    pub preview: AudioSlot,
    pub preview_active: bool,
    revision: u64,
}

impl Default for AudioBank {
    fn default() -> Self {
        let empty = || AudioSlot {
            time: AudioCurve::new(),
            volume: AudioCurve::new(),
            mode: PlayMode::Loop,
        };
        Self {
            revision: 0,
            slots: std::array::from_fn(|_| empty()),
            preview: empty(),
            preview_active: false,
        }
    }
}
