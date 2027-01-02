// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What stands behind an instrument: tone, phaser, chorus, tremolo, echo, room and width. At rest each of them lets the
//! sound through as it is and costs nothing.

use std::f32::consts::{PI, TAU};

use aq_dsp::delay::{Chorus, DelayLine, Room};
use aq_dsp::filter::TiltEq;
use aq_dsp::math::{flush, Smoother};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Behind {
    /// -1 dark, 1 bright.
    pub tone: f32,
    pub phaser: f32,
    pub phaser_hz: f32,
    pub chorus: f32,
    pub tremolo: f32,
    pub tremolo_hz: f32,
    /// 0: both sides together; 1: from one to the other.
    pub sway: f32,
    pub echo: f32,
    pub echo_seconds: f32,
    pub space: f32,
    /// Seconds until the room is silent (60 dB).
    pub room: f32,
    /// 0 one place, 1 as it was played, 2 wider.
    pub width: f32,
    pub level_db: f32,
}

impl Default for Behind {
    fn default() -> Behind {
        Behind {
            tone: 0.0, phaser: 0.0, phaser_hz: 0.4, chorus: 0.0, tremolo: 0.0, tremolo_hz: 5.0, sway: 1.0, echo: 0.0, echo_seconds: 0.375,
            space: 0.0, room: 0.8, width: 1.0, level_db: 0.0,
        }
    }
}

/// Six all-pass filters that follow a slow wave: three notches that wander, the right ones a quarter turn behind.
#[derive(Default)]
struct Phaser { z: [[f32; 6]; 2], last: [f32; 2], phase: f32, g: [f32; 2], wait: u32 }

impl Phaser {
    fn run(&mut self, x: [f32; 2], mix: f32, hz: f32, rate: f32) -> [f32; 2] {
        if self.wait == 0 {
            self.wait = 16;
            self.phase = (self.phase + TAU * hz * 16.0 / rate) % TAU;
            for (side, g) in self.g.iter_mut().enumerate() {
                let sweep = 0.5 + 0.5 * (self.phase - side as f32 * 0.5 * PI).sin();
                let t = (PI * (260.0 * 9f32.powf(sweep) / rate).min(0.45)).tan();
                *g = (1.0 - t) / (1.0 + t);
            }
        }
        self.wait -= 1;
        std::array::from_fn(|side| {
            let g = self.g[side];
            let mut v = x[side] + 0.35 * mix * self.last[side];
            for z in &mut self.z[side] {
                let y = *z - g * v;
                *z = flush(v + g * y);
                v = y;
            }
            self.last[side] = v;
            x[side] * (1.0 - 0.5 * mix) + v * 0.5 * mix
        })
    }
}

pub struct Effects {
    rate: f32,
    tilt: [TiltEq; 2],
    tone: f32,
    phaser: Phaser,
    chorus: Chorus,
    turn: f32,
    echo: [DelayLine; 2],
    echo_at: f32,
    echo_dark: [f32; 2],
    room: Room,
    room_is: f32,
    /// Phaser, chorus, tremolo, echo, space, width.
    amount: [Smoother; 6],
    fresh: bool,
    on: [bool; 6],
}

impl Effects {
    pub fn new(rate: f32) -> Effects {
        Effects {
            rate, tilt: [TiltEq::new(rate, 900.0, 0.0), TiltEq::new(rate, 900.0, 0.0)], tone: 0.0, phaser: Phaser::default(), chorus: Chorus::new(rate), turn: 0.0,
            echo: std::array::from_fn(|_| DelayLine::from_ms(rate, 2_100.0)), echo_at: 0.0, echo_dark: [0.0; 2], room: Room::new(rate), room_is: 0.0,
            amount: std::array::from_fn(|_| Smoother::one_pole(rate, 20.0, 0.0)), fresh: true, on: [false; 6],
        }
    }

    pub fn reset(&mut self) {
        self.tilt.iter_mut().for_each(TiltEq::reset);
        (self.phaser, self.turn, self.echo_dark, self.echo_at, self.fresh, self.on) = (Phaser::default(), 0.0, [0.0; 2], 0.0, true, [false; 6]);
        self.chorus.reset();
        self.echo.iter_mut().for_each(DelayLine::reset);
        self.room.reset();
    }

    pub fn run(&mut self, b: &Behind, left: &mut [f32], right: &mut [f32]) {
        for (a, v) in self.amount.iter_mut().zip([b.phaser, b.chorus, b.tremolo, b.echo, b.space, b.width]) {
            a.set_target(v);
            if self.fresh { a.jump(v); }
        }
        if self.fresh { (self.tone, self.echo_at) = (b.tone, b.echo_seconds); }
        self.fresh = false;
        self.tone += (b.tone - self.tone) * (1.0 - (-(left.len() as f32) / (0.02 * self.rate)).exp());
        self.tilt.iter_mut().for_each(|t| t.set(900.0, self.tone * 9.0));
        if (b.room - self.room_is).abs() > 1e-3 {
            self.room_is = b.room;
            // A small room is a few walls close by; a big one answers late and from everywhere.
            let big = ((b.room / 0.3).ln() / (4.0f32 / 0.3).ln()).clamp(0.0, 1.0);
            self.room.set(b.room, 14.0 + 26.0 * big, 7_000.0 - 2_600.0 * big, 0.9 - 0.6 * big);
            self.room.set_predelay_ms(3.0 + 18.0 * big);
        }
        let on = std::array::from_fn(|k| self.amount[k].value() > 1e-4 || self.amount[k].target() > 1e-4);
        // What was switched off comes back without what it held.
        if on[1] && !self.on[1] { self.chorus.reset(); }
        if on[4] && !self.on[4] { self.room.reset(); }
        if on[3] && !self.on[3] { self.echo.iter_mut().for_each(DelayLine::reset); }
        self.on = on;
        for (l, r) in left.iter_mut().zip(right) {
            let [phaser, chorus, tremolo, echo, space, width] = std::array::from_fn(|k| self.amount[k].next_value());
            let mut x = [self.tilt[0].process(*l), self.tilt[1].process(*r)];
            if on[0] { x = self.phaser.run(x, phaser, b.phaser_hz, self.rate); }
            if on[1] {
                self.chorus.set(0.65, 9.0, 2.6, 0.5 * chorus, 0.0);
                x = self.chorus.process_stereo(x[0], x[1]).into();
            }
            self.turn = (self.turn + TAU * b.tremolo_hz / self.rate) % TAU;
            if on[2] {
                // Rounder than a square, squarer than a sine: as a lamp that lights a cell.
                let wave = |at: f32| 0.5 + 0.5 * (1.4 * at.sin()).tanh() / 0.885_35;
                x[0] *= 1.0 - tremolo * 0.85 * wave(self.turn);
                x[1] *= 1.0 - tremolo * 0.85 * wave(self.turn + PI * b.sway);
            }
            if on[3] {
                self.echo_at += (b.echo_seconds - self.echo_at) / (0.08 * self.rate);
                let at = (self.echo_at * self.rate).clamp(8.0, self.echo[0].max_delay() as f32 - 4.0);
                let (a, c) = (self.echo[0].read_cubic(at), self.echo[1].read_cubic(at));
                let cut = 1.0 - (-TAU * 4_200.0 / self.rate).exp();
                self.echo_dark[0] += cut * (a - self.echo_dark[0]);
                self.echo_dark[1] += cut * (c - self.echo_dark[1]);
                let again = 0.25 + 0.4 * echo;
                // From one side to the other.
                self.echo[0].write(flush(0.5 * (x[0] + x[1]) + again * self.echo_dark[1]));
                self.echo[1].write(flush(again.sqrt() * self.echo_dark[0]));
                x[0] += 0.8 * echo * self.echo_dark[0];
                x[1] += 0.8 * echo * self.echo_dark[1];
            }
            if on[4] {
                let (a, c) = self.room.process_stereo(x[0], x[1]);
                x[0] += 0.7 * space * a;
                x[1] += 0.7 * space * c;
            }
            let (mid, side) = (0.5 * (x[0] + x[1]), 0.5 * (x[0] - x[1]) * width);
            (*l, *r) = (mid + side, mid - side);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::{null_db, rms, sine};

    fn through(b: Behind, x: &[f32]) -> (Vec<f32>, Vec<f32>) {
        let mut e = Effects::new(48_000.0);
        let (mut l, mut r) = (x.to_vec(), x.to_vec());
        for (l, r) in l.chunks_mut(64).zip(r.chunks_mut(64)) { e.run(&b, l, r); }
        (l, r)
    }

    #[test]
    fn at_rest_it_lets_everything_through() {
        let x = sine(330.0, 0.3, 9_600, 48_000.0);
        let (l, r) = through(Behind::default(), &x);
        assert!(null_db(&l, &x) < -100.0 && null_db(&r, &x) < -100.0, "{}", null_db(&l, &x));
    }

    #[test]
    fn each_of_them_does_something_and_stays_in_bounds() {
        let x = sine(330.0, 0.3, 48_000, 48_000.0);
        let all = [
            Behind { tone: 1.0, ..Behind::default() }, Behind { phaser: 1.0, ..Behind::default() }, Behind { chorus: 1.0, ..Behind::default() },
            Behind { tremolo: 1.0, ..Behind::default() }, Behind { echo: 1.0, ..Behind::default() }, Behind { space: 1.0, room: 4.0, ..Behind::default() },
        ];
        for b in all {
            let (l, r) = through(b, &x);
            assert!(null_db(&l, &x).max(null_db(&r, &x)) > -30.0, "{b:?} changed nothing");
            assert!(l.iter().chain(&r).all(|v| v.abs() < 1.2), "{b:?}");
        }
    }

    #[test]
    fn the_tremolo_goes_from_side_to_side_or_moves_both() {
        let x = sine(330.0, 0.3, 48_000, 48_000.0);
        let share = |sway: f32| {
            let (l, r) = through(Behind { tremolo: 1.0, tremolo_hz: 2.0, sway, ..Behind::default() }, &x);
            (0..8).map(|k| (rms(&l[k * 6_000..(k + 1) * 6_000]) - rms(&r[k * 6_000..(k + 1) * 6_000])).abs()).fold(0.0, f64::max)
        };
        assert!(share(0.0) < 1e-6 && share(1.0) > 0.05);
    }

    #[test]
    fn an_echo_comes_when_it_should_and_ends() {
        let mut x = vec![0.0; 480_000];
        x[0] = 1.0;
        let (l, r) = through(Behind { echo: 0.6, echo_seconds: 0.25, ..Behind::default() }, &x);
        let loudest = |v: &[f32], from: usize| v[from..].iter().enumerate().max_by(|a, b| a.1.abs().total_cmp(&b.1.abs())).unwrap().0 + from;
        assert!((loudest(&l, 1_000) as i32 - 12_000).abs() < 12 && (loudest(&r, 1_000) as i32 - 24_000).abs() < 24);
        assert!(l[400_000..].iter().all(|v| v.abs() < 1e-5));
    }
}
