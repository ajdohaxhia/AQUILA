// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Analytic headphone monitor. One instance per mono source, retained across blocks.
//! C. P. Brown & R. O. Duda, A Structural Model for Binaural Sound Synthesis,
//! IEEE Trans. Speech Audio Process. 6 (1998), pp. 476–488, doi:10.1109/89.709673.

use crate::place::{BinauralMode, Position};
use std::f32::consts::FRAC_PI_2;

// Brown & Duda §II: head radius / speed of sound, seconds.
const TIME: f32 = 0.0875 / 343.0;
// §IV.B, Table I (PB/NH), reflection gain and delay parameters at 44.1 kHz.
const PINNA: [(f32, f32, f32, f32); 5] =
    [(0.5, 1., 2., 1.), (-1., 5., 4., 0.5), (0.5, 5., 7., 0.5), (-0.25, 5., 11., 0.5), (0.25, 5., 13., 0.5)];

#[derive(Debug, PartialEq, Eq)]
pub struct LengthMismatch;

#[derive(Clone, Copy, Default)]
struct Cues {
    delay: [f32; 2],
    shadow: [f32; 2],
    reflection: [f32; 5],
    gain: f32,
    wet: f32,
}

impl Cues {
    fn target(pos: Position, mode: BinauralMode, rate: f32) -> Self {
        // Relative distance ranks only. Free-field pressure falls as 1/r
        // (ISO 9613-2 §7.1, geometric divergence). No metric metadata implied.
        let distance = match mode {
            BinauralMode::Off => return Self { gain: 1., ..Self::default() },
            BinauralMode::Near => 1.,
            BinauralMode::Mid => 2.,
            BinauralMode::Far => 3.,
        };
        let norm = pos.x.hypot(pos.y).hypot(pos.z);
        let lateral = if norm.is_finite() && norm > 0. { (pos.x / norm).clamp(-1., 1.) } else { 0. };
        let angle = lateral.asin();
        let elevation = if pos.y.is_finite() && pos.z.is_finite() { pos.z.max(0.).atan2(pos.y) } else { 0. };
        // Woodworth, eq. (2), shifted by one head radius to keep both reads causal.
        let delay = [-lateral, lateral].map(|side| TIME * rate * (1. - side.min(0.).asin() - side.max(0.)));
        // Eq. (3), alpha = 1 + cos(incidence), the symmetric zero-minimum case.
        // Eq. (8), interaural polar elevation, scale sample delays to host rate.
        let reflection = PINNA
            .map(|(_, a, b, d)| (a * (angle / 2.).cos() * (d * (FRAC_PI_2 - elevation)).sin() + b) * rate / 44100.);
        Self { delay, shadow: [-lateral, lateral], reflection, gain: 1. / distance, wet: 1. }
    }

    fn approach(&mut self, target: Self, step: f32) {
        let move_to = |now: &mut f32, goal: f32| *now += step * (goal - *now);
        for ear in 0..2 {
            move_to(&mut self.delay[ear], target.delay[ear]);
            move_to(&mut self.shadow[ear], target.shadow[ear]);
        }
        for (now, goal) in self.reflection.iter_mut().zip(target.reflection) {
            move_to(now, goal);
        }
        move_to(&mut self.gain, target.gain);
        move_to(&mut self.wet, target.wet);
    }
}

/// Mono history holds the signal and its low-pass component, shared by both ears.
pub struct Binaural {
    history: Box<[[f32; 2]]>,
    cursor: usize,
    rate: f32,
    pole: f32,
    cues: Option<Cues>,
    slew: f32,
}

impl Binaural {
    /// Allocate once before playback. Maximum delay combines the shadowed ear
    /// (eq. 2) and the longest pinna reflection (Table I), plus interpolation.
    pub fn new(sample_rate: u32) -> Option<Self> {
        if sample_rate == 0 {
            return None;
        }
        let rate = sample_rate as f32;
        let span = (TIME * (1. + FRAC_PI_2) + 18. / 44100.) * rate;
        Some(Self {
            history: vec![[0.; 2]; span.ceil() as usize + 2].into_boxed_slice(),
            cursor: 0,
            rate,
            pole: (-2. / (TIME * rate)).exp(),
            cues: None,
            // Engineering bound: each delay moves at most 1/32 sample per frame.
            slew: 1. / (32. * span.max(1.)),
        })
    }

    fn tap(&self, delay: f32, shadow: f32) -> f32 {
        let n = self.history.len();
        let at = (self.cursor + n - delay.floor() as usize) % n;
        let [a, low] = self.history[at];
        let [b, next_low] = self.history[(at + n - 1) % n];
        let mix = delay.fract();
        let direct = a + mix * (b - a);
        let filtered = low + mix * (next_low - low);
        direct + shadow * (direct - filtered)
    }

    /// Overwrite interleaved stereo frames. Off passes mono to both ears.
    /// The initial pose is immediate. Later targets are smoothed across calls.
    pub fn process(
        &mut self,
        mono: &[f32],
        stereo: &mut [[f32; 2]],
        position: Position,
        mode: BinauralMode,
    ) -> Result<(), LengthMismatch> {
        if mono.len() != stereo.len() {
            return Err(LengthMismatch);
        }
        if mono.is_empty() {
            return Ok(());
        }
        let target = Cues::target(position, mode, self.rate);
        let mut current = self.cues.unwrap_or(target);
        for (&sample, frame) in mono.iter().zip(stereo) {
            current.approach(target, self.slew);
            let previous = self.history[self.cursor][1];
            self.cursor = (self.cursor + 1) % self.history.len();
            self.history[self.cursor] = [sample, sample + self.pole * (previous - sample)];
            for (ear, out) in frame.iter_mut().enumerate() {
                let delay = current.delay[ear];
                let shadow = current.shadow[ear];
                let mut wet = self.tap(delay, shadow);
                for ((gain, ..), offset) in PINNA.into_iter().zip(current.reflection) {
                    wet += gain * self.tap(delay + offset, shadow);
                }
                *out = current.gain * (sample + current.wet * (wet - sample));
            }
        }
        self.cues = Some(current);
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use BinauralMode::*;

    const RIGHT: Position = Position { x: 1., y: 0., z: 0. };
    const FRONT: Position = Position { x: 0., y: 1., z: 0. };

    fn impulse(position: Position, mode: BinauralMode) -> [[f32; 2]; 128] {
        let mut renderer = Binaural::new(48000).unwrap();
        let mut input = [0.; 128];
        input[0] = 1.;
        let mut output = [[0.; 2]; 128];
        renderer.process(&input, &mut output, position, mode).unwrap();
        output
    }

    #[test]
    fn right_ear_leads_and_receives_more_energy() {
        let response = impulse(RIGHT, Near);
        let arrival = |ear: usize| response.iter().position(|v| v[ear].abs() > 0.0001).unwrap();
        assert!(arrival(1) < arrival(0));
        let energy = |ear: usize| response.iter().map(|v| v[ear].powi(2)).sum::<f32>();
        assert!(energy(1) > energy(0));
        let left = impulse(Position { x: -1., ..RIGHT }, Near);
        for ([l, r], mirrored) in response.into_iter().zip(left) {
            assert_eq!([r, l], mirrored);
        }
    }

    #[test]
    fn centre_is_symmetric_and_height_changes_reflections() {
        let level = impulse(FRONT, Near);
        assert!(level.iter().all(|v| v[0] == v[1]));
        let raised = impulse(Position { z: 1., ..FRONT }, Near);
        assert_ne!(level, raised);
        assert!(raised.iter().all(|v| v[0] == v[1]));
        assert!(impulse(RIGHT, Mid)[0][1] > impulse(RIGHT, Far)[0][1]);
        assert_eq!(impulse(RIGHT, Off)[0], [1., 1.]);
    }

    #[test]
    fn movement_keeps_history_and_slews_without_a_step() {
        let mut renderer = Binaural::new(48000).unwrap();
        let input = [1.; 16384];
        let mut output = [[0.; 2]; 16384];
        renderer.process(&input, &mut output, RIGHT, Near).unwrap();
        let before = output[16383];
        renderer.process(&input, &mut output, Position { x: -1., ..RIGHT }, Far).unwrap();
        for (a, b) in std::iter::once(&before).chain(&output).zip(&output) {
            for ear in 0..2 {
                assert!((a[ear] - b[ear]).abs() < 0.01);
            }
        }
        assert!((output[16383][0] - 1. / 3.).abs() < 0.001);
    }

    #[test]
    fn invalid_rate_and_mismatched_buffers() {
        assert!(Binaural::new(0).is_none());
        let mut renderer = Binaural::new(48000).unwrap();
        assert_eq!(renderer.process(&[], &mut [[0.; 2]], FRONT, Near), Err(LengthMismatch));
    }
}
