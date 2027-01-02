// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An amplifier and its speaker: two stages that bend, a tone stack between them, and a cabinet. The bending runs at four
//! times the rate, through all-pass half-band filters that are hardly late, so what would fold back is gone.

use aq_dsp::filter::{BiquadKind, TptBiquad};
use aq_dsp::math::flush;
use aquila_synths::half::Half;

/// The way up that belongs to [`Half`], the way down: one sample becomes two.
#[derive(Clone, Copy, Default)]
struct Double { x: [[f64; 4]; 2], y: [[f64; 4]; 2] }

const PATHS: [[f64; 4]; 2] = [
    [0.055_027_269_479, 0.379_594_733_157, 0.700_784_689_013, 0.897_865_937_636],
    [0.197_979_778_107, 0.555_040_199_257, 0.812_778_200_135, 0.967_225_494_182],
];

impl Double {
    fn up(&mut self, x: f32) -> [f32; 2] {
        let mut out = [f64::from(x); 2];
        for (path, v) in out.iter_mut().enumerate() {
            for k in 0..4 {
                let y = (*v - self.y[path][k]) * PATHS[path][k] + self.x[path][k];
                (self.x[path][k], self.y[path][k]) = (*v, if y.abs() < 1e-20 { 0.0 } else { y });
                *v = y;
            }
        }
        out.map(|v| v as f32)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AmpSet {
    /// 0 stays clean, 1 sings.
    pub gain: f32,
    /// Each in dB.
    pub bass: f32,
    pub middle: f32,
    pub treble: f32,
    /// 0 straight into the desk, 1 through the speaker.
    pub speaker: f32,
}

pub struct Amp {
    rate: f32,
    set: AmpSet,
    up: [Double; 2],
    down: [Half; 2],
    tight: TptBiquad,
    stack: [TptBiquad; 3],
    cabinet: [TptBiquad; 6],
    /// What the first stage passes on without its offset, at four times the rate.
    block: (f32, f32),
    dark: f32,
    drive: f32,
    speaker: f32,
}

impl Amp {
    pub fn new(rate: f32) -> Amp {
        let set = AmpSet { gain: 0.0, bass: 0.0, middle: 0.0, treble: 0.0, speaker: 0.0 };
        let b = |kind, hz, q, db| TptBiquad::new(kind, rate, hz, q, db);
        Amp {
            rate, set, up: Default::default(), down: Default::default(),
            tight: b(BiquadKind::HighPass, 60.0, 0.707, 0.0),
            stack: [b(BiquadKind::LowShelf, 140.0, 0.707, 0.0), b(BiquadKind::Peak, 650.0, 0.7, 0.0), b(BiquadKind::HighShelf, 2_600.0, 0.707, 0.0)],
            cabinet: [
                b(BiquadKind::HighPass, 75.0, 0.9, 0.0), b(BiquadKind::Peak, 125.0, 1.3, 3.0), b(BiquadKind::Peak, 430.0, 0.8, -3.0),
                b(BiquadKind::Peak, 2_500.0, 1.1, 4.5), b(BiquadKind::LowPass, 5_000.0, 0.541, 0.0), b(BiquadKind::LowPass, 5_000.0, 1.307, 0.0),
            ],
            block: (0.0, 0.0), dark: 0.0, drive: -1.0, speaker: -1.0,
        }
    }

    pub fn reset(&mut self) {
        (self.up, self.down, self.block, self.dark) = (Default::default(), Default::default(), (0.0, 0.0), 0.0);
        self.tight.reset();
        self.stack.iter_mut().chain(&mut self.cabinet).for_each(TptBiquad::reset);
        (self.drive, self.speaker) = (-1.0, -1.0);
    }

    pub fn set(&mut self, set: AmpSet) {
        if set == self.set { return; }
        self.set = set;
        for (b, (hz, q, db)) in self.stack.iter_mut().zip([(140.0, 0.707, set.bass), (650.0, 0.7, set.middle), (2_600.0, 0.707, set.treble)]) { b.set_freq_gain(hz, q, db); }
        // The more it bends, the less of the lowest notes may go into it.
        self.tight.set_freq_gain(60.0 + 110.0 * set.gain, 0.707, 0.0);
    }

    pub fn run(&mut self, x: &mut [f32]) {
        let fast = 4.0 * self.rate;
        let (hold, cut) = (1.0 - (-std::f32::consts::TAU * 18.0 / fast).exp(), 1.0 - (-std::f32::consts::TAU * 9_000.0 / fast).exp());
        let near = 1.0 - (-1.0 / (0.015 * self.rate)).exp();
        if self.drive < 0.0 { (self.drive, self.speaker) = (self.set.gain, self.set.speaker); }
        for x in x {
            self.drive += near * (self.set.gain - self.drive);
            self.speaker += near * (self.set.speaker - self.speaker);
            // 0 to 44 dB, and back by what a note of ordinary strength has gained.
            let gain = 10f32.powf(2.2 * self.drive);
            let second = 1.0 + 3.0 * self.drive;
            let first = |v: f32| (v + 0.18).tanh() - 0.178_080_87;
            let back = 0.25 / (second * 0.9 * (0.25 * gain).tanh()).tanh();
            let input = self.tight.process(*x) * gain;
            let mut out = [0.0f32; 2];
            let halves = self.up[0].up(input);
            for (k, h) in halves.into_iter().enumerate() {
                let mut pair = self.up[1].up(h);
                for v in &mut pair {
                    let a = first(*v);
                    self.block.0 += hold * (a - self.block.0);
                    self.dark += cut * (a - self.block.0 - self.dark);
                    *v = (self.dark * second).tanh();
                }
                out[k] = self.down[1].down(pair[0], pair[1]);
            }
            let bent = self.down[0].down(out[0], out[1]) * back;
            let toned = self.stack.iter_mut().fold(bent, |v, b| b.process(v));
            let heard = self.cabinet.iter_mut().fold(toned, |v, b| b.process(v));
            *x = flush(toned + (heard - toned) * self.speaker);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::{level_at, rms, sine, spectrum};

    fn through(rate: f32, set: AmpSet, x: &[f32]) -> Vec<f32> {
        let mut a = Amp::new(rate);
        a.set(set);
        let mut y = x.to_vec();
        y.chunks_mut(64).for_each(|c| a.run(c));
        y
    }

    const CLEAN: AmpSet = AmpSet { gain: 0.0, bass: 0.0, middle: 0.0, treble: 0.0, speaker: 0.0 };

    #[test]
    fn more_gain_bends_more_and_is_no_louder() {
        let x = sine(220.0, 0.25, 48_000, 48_000.0);
        let part = |gain: f32| {
            let y = through(48_000.0, AmpSet { gain, ..CLEAN }, &x);
            let y = &y[24_000..];
            (level_at(y, 660.0, 48_000.0) / level_at(y, 220.0, 48_000.0), 20.0 * (rms(y) / rms(&x[24_000..])).log10())
        };
        let (clean, a) = part(0.0);
        let (crunch, b) = part(0.5);
        let (lead, c) = part(1.0);
        assert!(clean < 0.02 && crunch > 0.08 && lead > 0.25, "{clean} {crunch} {lead}");
        assert!([a, b, c].iter().all(|v| v.abs() < 3.5), "{a} {b} {c} dB");
    }

    #[test]
    fn what_it_bends_does_not_fold_back() {
        let x = sine(5_000.0, 0.3, 65_536, 48_000.0);
        let y = through(48_000.0, AmpSet { gain: 0.7, ..CLEAN }, &x);
        let s = spectrum(&y[16_384..]);
        let each = 48_000.0 / (2.0 * s.len() as f64);
        let top = s.iter().cloned().fold(0.0, f64::max);
        // Its own overtones are at 10, 15 and 20 kHz; anything between was folded.
        let folded = s.iter().enumerate().filter(|(k, _)| { let f = *k as f64 * each; f > 200.0 && (f % 5_000.0 - 2_500.0).abs() < 2_000.0 }).map(|(_, a)| *a).fold(0.0, f64::max);
        assert!(20.0 * (folded / top).log10() < -60.0, "{:.1} dB", 20.0 * (folded / top).log10());
    }

    #[test]
    fn the_speaker_takes_the_fizz_away_and_silence_stays_silent() {
        let x = sine(9_000.0, 0.2, 24_000, 48_000.0);
        let (direct, heard) = (through(48_000.0, CLEAN, &x), through(48_000.0, AmpSet { speaker: 1.0, ..CLEAN }, &x));
        assert!(rms(&heard[12_000..]) < 0.15 * rms(&direct[12_000..]));
        assert!(through(48_000.0, AmpSet { gain: 1.0, speaker: 1.0, ..CLEAN }, &vec![0.0; 48_000]).iter().all(|v| v.abs() < 1e-4));
    }
}
