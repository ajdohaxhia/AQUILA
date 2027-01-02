// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Moves the pitch of a voice and the size of who sings it, each on its own, for one voice or for several at once.
//!
//! The sound is looked at 43 ms at a time, four times in every 43 ms. Its partials are the peaks of the spectrum: each,
//! with all that stands around it, is moved as one piece and turned by as much as its new frequency has gone on since the
//! last look, so that a partial stays one partial and a voice stays a voice. The vowel is the line from peak to peak; it
//! stays where it is, or moves by a ratio of its own, and what has been moved is weighed until it fits under it. An attack
//! begins all turns anew, which keeps it short.
//!
//! Sources: J. Laroche and M. Dolson, "New phase-vocoder techniques for pitch-shifting, harmonizing and other exotic
//! effects", IEEE WASPAA 1999 (the region of a peak moved and turned as one); J. O. Smith, "Spectral Audio Signal
//! Processing", W3K, 2011 (the peak between three bins, overlap-add).

use aq_dsp::fft::{Complex32, RealFft};
use aq_dsp::math::{flush, sanitize};
use std::f32::consts::{PI, TAU};

/// What becomes of one voice: whether it is heard, how many times as high it sings, and how many times as high its vowels stand.
#[derive(Clone, Copy, Debug)]
pub struct Shift { pub on: bool, pub pitch: f32, pub vowel: f32,
    /// On this note, in Hz, whatever is sung: the vowels and the breath of a voice on the throat of a machine. 0 is off.
    pub robot: f32 }

/// A partial: where it is, in bins, and from where to where its surroundings reach.
#[derive(Clone, Copy, Default)]
struct Peak { bin: usize, at: f32, from: usize, to: usize }

struct Voice {
    turn: Vec<f32>,
    next: Vec<f32>,
    spec: Vec<Complex32>,
    sum: Vec<f32>,
    level: f32,
}

pub struct Voices<const N: usize> {
    rate: f32,
    size: usize,
    hop: usize,
    fft: RealFft,
    window: Vec<f32>,
    heard: Vec<f32>,
    write: usize,
    since: usize,
    at: usize,
    frame: Vec<f32>,
    now: Vec<Complex32>,
    was: Vec<Complex32>,
    mag: Vec<f32>,
    before: f32,
    line: Vec<f32>,
    prefix: Vec<f32>,
    peaks: Vec<Peak>,
    /// What reading between two bins takes from a partial, for every 64th of the way: its loudness and its energy.
    between: Vec<(f32, f32)>,
    voices: [Voice; N],
}

fn size_at(rate: f32) -> usize { 2_048 << (rate / 48_000.0).log2().round().clamp(0.0, 3.0) as u32 }
const NOTHING: Complex32 = Complex32 { re: 0.0, im: 0.0 };
fn wrapped(a: f32) -> f32 { a - TAU * (a / TAU).round() }

/// A curve through four bins is a second window over the sound, narrower the further it reads from a bin: what makes up for it.
fn between() -> Vec<(f32, f32)> {
    (0..=64).map(|n| {
        let f = n as f32 / 64.0;
        let way = [0.5 * (-f + 2.0 * f * f - f * f * f), 0.5 * (2.0 - 5.0 * f * f + 3.0 * f * f * f), 0.5 * (f + 4.0 * f * f - 3.0 * f * f * f), 0.5 * (f * f * f - f * f)];
        let (mut all, mut loud, mut energy) = (0.0f32, 0.0f32, 0.0f32);
        for i in 0..512 {
            let t = (i as f32 + 0.5) / 512.0 - 0.5;
            let w = (0.5 + 0.5 * (TAU * t).cos()).powi(2);
            let k: f32 = way.iter().enumerate().map(|(j, h)| h * (TAU * (j as f32 - 1.0 - f) * t).cos()).sum();
            (all, loud, energy) = (all + w, loud + w * k, energy + w * k * k);
        }
        (all / loud, (all / energy).sqrt())
    }).collect()
}

/// A machine that hums on one note, `hum` bins high, and says what the line of the vowel says; above `breath` it is the sound
/// itself, for the consonants. Returns its energy.
fn machine(now: &[Complex32], line: &[f32], hum: f32, vowel: f32, step: f32, breath: f32, v: &mut Voice) -> f32 {
    let bins = now.len();
    v.spec.fill(NOTHING);
    // All of its partials begin together and stay together.
    v.turn[0] = (v.turn[0] + hum * step).fract();
    let mut k = 1;
    while (k as f32 * hum) < breath.min(bins as f32 - 4.0) {
        let (at, turn) = (k as f32 * hum, TAU * (k as f32 * v.turn[0]).fract());
        let j = (at / vowel).min(bins as f32 - 2.0);
        let loud = (line[j as usize] + (line[j as usize + 1] - line[j as usize]) * j.fract()).exp();
        // As sines, which are less of a blow than cosines.
        let (sin, cos) = (turn - 0.5 * PI).sin_cos();
        for t in (at - 2.0).ceil().max(1.0) as usize..=(at + 2.0) as usize {
            // What a Hann window makes of a partial.
            let x = t as f32 - at;
            let lobe = if x.abs() < 1e-3 { 1.0 } else if (x.abs() - 1.0).abs() < 1e-3 { 0.5 } else { (PI * x).sin() / (PI * x * (1.0 - x * x)) };
            v.spec[t].re += loud * lobe * cos;
            v.spec[t].im += loud * lobe * sin;
        }
        k += 1;
    }
    for t in (breath as usize).min(bins)..bins { v.spec[t] = now[t]; }
    v.spec.iter().map(|x| x.norm_sqr()).sum()
}

impl<const N: usize> Voices<N> {
    /// How much later everything comes out, in samples.
    pub fn latency(rate: f32) -> usize { size_at(rate) - 1 }

    pub fn new(rate: f32) -> Self {
        let size = size_at(rate);
        let bins = size / 2 + 1;
        Voices {
            rate,
            size,
            hop: size / 4,
            fft: RealFft::new(size),
            window: (0..size).map(|k| 0.5 - 0.5 * (TAU * k as f32 / size as f32).cos()).collect(),
            heard: vec![0.0; size],
            write: 0,
            since: 0,
            at: 0,
            frame: vec![0.0; size],
            now: vec![NOTHING; bins],
            was: vec![NOTHING; bins],
            mag: vec![0.0; bins],
            before: 0.0,
            line: vec![0.0; bins],
            prefix: vec![0.0; bins + 1],
            peaks: Vec::with_capacity(bins),
            between: between(),
            voices: std::array::from_fn(|_| Voice { turn: vec![0.0; bins], next: vec![0.0; bins], spec: vec![NOTHING; bins], sum: vec![0.0; size], level: 1.0 }),
        }
    }

    pub fn reset(&mut self) {
        self.heard.fill(0.0);
        (self.write, self.since, self.at, self.before) = (0, 0, 0, 0.0);
        self.was.fill(NOTHING);
        for v in &mut self.voices {
            v.turn.fill(0.0);
            v.sum.fill(0.0);
            v.level = 1.0;
        }
    }

    #[inline]
    pub fn tick(&mut self, x: f32, to: &[Shift; N]) -> [f32; N] {
        self.heard[self.write] = sanitize(x);
        self.write = (self.write + 1) % self.size;
        self.since += 1;
        if self.since == self.hop {
            self.since = 0;
            self.look(to);
        }
        let out = std::array::from_fn(|v| flush(self.voices[v].sum[self.at]));
        self.at = (self.at + 1).min(self.size - 1);
        out
    }

    /// The partials of this moment, the line of the vowel over them, and whether something has just begun.
    fn listen(&mut self) -> bool {
        let (size, bins) = (self.size, self.mag.len());
        // Its middle stands at the beginning, so that the bins of one partial all point the same way.
        for i in 0..size { self.frame[(i + size / 2) % size] = self.heard[(self.write + i) % size] * self.window[i]; }
        self.was.copy_from_slice(&self.now);
        self.fft.forward(&self.frame, &mut self.now);
        let (mut all, mut more) = (0.0f32, 0.0f32);
        for k in 0..bins {
            let m = self.now[k].norm();
            (all, more) = (all + m, more + (m - self.mag[k]).max(0.0));
            self.mag[k] = m;
        }
        let begins = more > 1.3 * self.before + 1e-3 * size as f32 * 1e-3;
        self.before = all;
        self.peaks.clear();
        let m = &self.mag;
        let least = 1e-4 * m.iter().fold(0.0f32, |a, b| a.max(*b)) + 1e-9;
        for k in 2..bins - 2 {
            if m[k] < least || m[k] <= m[k - 1] || m[k] < m[k + 1] || m[k] <= m[k - 2] || m[k] < m[k + 2] { continue; }
            let (a, b, c) = (m[k - 1].max(1e-12).ln(), m[k].ln(), m[k + 1].max(1e-12).ln());
            let between = (0.5 * (a - c) / (a - 2.0 * b + c)).clamp(-0.5, 0.5);
            // How far it has turned since the last look says it better, where it was there already.
            let (x, y) = (self.now[k], self.was[k]);
            let gone = (x.im * y.re - x.re * y.im).atan2(x.re * y.re + x.im * y.im);
            let by_turn = wrapped(gone - wrapped(0.5 * PI * k as f32)) * 2.0 / PI;
            let at = k as f32 + if y.norm() > 0.1 * m[k] && (by_turn - between).abs() < 0.35 { by_turn } else { between };
            self.line[k] = b - 0.25 * (a - c) * between;
            self.peaks.push(Peak { bin: k, at, from: 0, to: bins - 1 });
        }
        for n in 1..self.peaks.len() {
            let (a, b) = (self.peaks[n - 1].bin, self.peaks[n].bin);
            let low = (a + 1..b).min_by(|i, j| self.mag[*i].total_cmp(&self.mag[*j])).unwrap_or(a + 1);
            (self.peaks[n - 1].to, self.peaks[n].from) = (low - 1, low);
        }
        // The line from peak to peak, a little smoothed.
        if let (Some(first), Some(last)) = (self.peaks.first().copied(), self.peaks.last().copied()) {
            for n in 1..self.peaks.len() {
                let (a, b) = (self.peaks[n - 1].bin, self.peaks[n].bin);
                let (la, lb) = (self.line[a], self.line[b]);
                for k in a + 1..b { self.line[k] = la + (lb - la) * (k - a) as f32 / (b - a) as f32; }
            }
            let (a, b) = (self.line[first.bin], self.line[last.bin]);
            self.line[..first.bin].fill(a);
            self.line[last.bin + 1..].fill(b);
            self.prefix[0] = 0.0;
            for k in 0..bins { self.prefix[k + 1] = self.prefix[k] + self.line[k]; }
            let h = 4;
            for k in 0..bins {
                let (lo, hi) = (k.saturating_sub(h), (k + h).min(bins - 1));
                self.line[k] = (self.prefix[hi + 1] - self.prefix[lo]) / (hi + 1 - lo) as f32;
            }
        }
        begins
    }

    fn look(&mut self, to: &[Shift; N]) {
        let begins = self.listen();
        let (size, hop, bins) = (self.size, self.hop, self.mag.len());
        let came: f32 = self.mag[1..].iter().map(|m| m * m).sum();
        let scale = 1.0 / 1.5;
        for (v, to) in self.voices.iter_mut().zip(to) {
            v.sum.copy_within(hop.., 0);
            v.sum[size - hop..].fill(0.0);
            if !to.on || self.peaks.is_empty() { v.turn.fill(0.0); v.level = 1.0; continue; }
            if begins { v.turn.fill(0.0); }
            let (pitch, vowel) = (to.pitch.clamp(0.125, 8.0), to.vowel.clamp(0.25, 4.0));
            let mut gain = 1.0;
            if to.robot > 20.0 {
                let goes = machine(&self.now, &self.line, to.robot * size as f32 / self.rate, vowel, hop as f32 / size as f32, 5_000.0 * size as f32 / self.rate, v);
                gain = (came / goes.max(1e-20)).sqrt().clamp(0.2, 3.0);
            } else if (pitch - 1.0).abs() < 1e-5 && (vowel - 1.0).abs() < 1e-5 {
                v.spec.copy_from_slice(&self.now);
                v.turn.fill(0.0);
            } else {
                v.spec.fill(NOTHING);
                let mut goes = 0.0f32;
                let keeps = (pitch - vowel).abs() < 1e-5;
                for p in &self.peaks {
                    let by = p.at * (pitch - 1.0);
                    let turn = wrapped(v.turn[p.bin] + TAU * by * hop as f32 / size as f32);
                    v.next[p.from..=p.to].fill(turn);
                    let (sin, cos) = turn.sin_cos();
                    let first = (p.from as f32 + by).ceil().max(1.0) as usize;
                    let last = (p.to as f32 + by).floor().min((bins - 2) as f32);
                    if last < first as f32 { continue; }
                    let (loud, energy) = self.between[(64.0 * (first as f32 - by).rem_euclid(1.0)).round() as usize];
                    for t in first..=last as usize {
                        let s = (t as f32 - by).clamp(0.0, (bins - 1) as f32);
                        let (i, f) = (s as usize, s.fract());
                        let x = |d: isize| self.now[(i as isize + d).clamp(0, bins as isize - 1) as usize];
                        let (a, b, c, d) = (x(-1), x(0), x(1), x(2));
                        let mix = |a: f32, b: f32, c: f32, d: f32| b + 0.5 * f * (c - a + f * (2.0 * a - 5.0 * b + 4.0 * c - d + f * (3.0 * (b - c) + d - a)));
                        let (re, im) = (mix(a.re, b.re, c.re, d.re), mix(a.im, b.im, c.im, d.im));
                        let much = if keeps { 1.0 } else {
                            let at = t as f32 / vowel;
                            let wants = if at >= (bins - 1) as f32 { self.line[bins - 1] - 3.0 } else { let j = at as usize; self.line[j] + (self.line[j + 1] - self.line[j]) * at.fract() };
                            (wants - self.line[i]).clamp(-6.9, 2.3).exp()
                        };
                        goes += (much * energy).powi(2) * (re * re + im * im);
                        v.spec[t].re += loud * much * (re * cos - im * sin);
                        v.spec[t].im += loud * much * (re * sin + im * cos);
                    }
                }
                v.turn.copy_from_slice(&v.next);
                // As loud as it came.
                gain = (came / goes.max(1e-20)).sqrt().clamp(0.4, 3.0);
            }
            v.level += (gain - v.level) * if begins { 1.0 } else { 0.2 };
            self.fft.inverse(&v.spec, &mut self.frame);
            for i in 0..size { v.sum[i] += self.frame[(i + size / 2) % size] * self.window[i] * scale * v.level; }
        }
        self.at = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audit::{exact_pitch, level_at, rms, sine, song};

    const RATE: f32 = 48_000.0;
    fn sung(x: &[f32], semis: f32, vowel: f32, rate: f32) -> Vec<f32> {
        let mut v = Voices::<1>::new(rate);
        let to = [Shift { on: true, pitch: 2f32.powf(semis / 12.0), vowel: 2f32.powf(vowel / 12.0), robot: 0.0 }];
        x.iter().map(|x| v.tick(*x, &to)[0]).collect()
    }
    /// A throat that says "a" on a note.
    fn voice(hz: f32, frames: usize, rate: f32) -> Vec<f32> {
        let strong = |f: f32| [(730.0f32, 90.0f32, 1.0f32), (1_090.0, 110.0, 0.5), (2_440.0, 160.0, 0.22), (3_400.0, 250.0, 0.1)].iter().map(|(at, wide, g)| g / (1.0 + (2.0 * (f - at) / wide).powi(2)).sqrt()).sum::<f32>();
        (0..frames).map(|n| { let t = n as f32 / rate; (1..(9_000.0 / hz) as usize).map(|k| strong(hz * k as f32) * (TAU * (hz * k as f32 * t).fract() + k as f32).sin()).sum::<f32>() * 0.16 }).collect()
    }

    #[test]
    fn a_note_goes_exactly_where_it_should_and_is_one_note() {
        for (hz, semis) in [(220.0, 7.0), (220.0, -5.0), (440.0, 12.0), (110.0, 3.0), (1_000.0, -12.0), (330.0, 0.5)] {
            let out = sung(&sine(hz, 0.4, 96_000, RATE), semis, 0.0, RATE);
            let (want, v) = (hz * 2f64.powf(f64::from(semis) / 12.0), &out[30_000..90_000]);
            let cents = 1_200.0 * (exact_pitch(v, RATE, want) / want).log2();
            assert!(cents.abs() < 1.0, "{hz} Hz by {semis}: {cents:.2} cents off");
            let level = 20.0 * (level_at(v, want, RATE) / 0.4).log10();
            assert!(level.abs() < 1.0, "{hz} Hz by {semis}: {level:+.2} dB");
            let rest = (rms(v).powi(2) - 0.5 * level_at(v, want, RATE).powi(2)).max(0.0).sqrt();
            let db = 20.0 * (rest / rms(v)).max(1e-9).log10();
            assert!(db < -38.0, "{hz} Hz by {semis}: what isn't the note is at {db:.1} dB");
        }
    }

    #[test]
    fn nothing_moved_is_the_sound_itself_later() {
        let x = song(RATE, 48_000).l;
        let (out, late) = (sung(&x, 0.0, 0.0, RATE), Voices::<1>::latency(RATE));
        assert!((0..40_000).all(|k| (out[k + late] - x[k]).abs() < 2e-5));
    }

    #[test]
    fn a_voice_keeps_its_vowel_and_its_loudness() {
        for rate in [44_100.0f32, 48_000.0, 96_000.0] {
            let x = voice(140.0, 2 * rate as usize, rate);
            let near = |v: &[f32], f0: f32, at: f32| (1..40).map(|k| k as f32 * f0).filter(|f| (f - at).abs() < 0.75 * f0).map(|f| level_at(v, f64::from(f), rate)).fold(0.0, f64::max);
            for semis in [-7.0f32, -3.0, 4.0, 7.0, 12.0] {
                let out = sung(&x, semis, 0.0, rate);
                let v = &out[rate as usize / 2..rate as usize * 3 / 2];
                let loud = 20.0 * (rms(v) / rms(&x[rate as usize / 2..rate as usize * 3 / 2])).log10();
                assert!(loud.abs() < 2.5, "{rate} by {semis}: {loud:+.1} dB");
                let f0 = 140.0 * 2f32.powf(semis / 12.0);
                // The first vowel peak still stands over what is an octave above it.
                let hill = 20.0 * (near(v, f0, 730.0) / near(v, f0, 1_800.0)).log10();
                assert!(hill > 9.0, "{rate} by {semis}: the vowel has gone, {hill:.1} dB");
            }
            // And moves when it is told to.
            let high = sung(&x, 0.0, 7.0, rate);
            let v = &high[rate as usize / 2..rate as usize * 3 / 2];
            assert!(near(v, 140.0, 1_093.0) > 1.3 * near(v, 140.0, 730.0), "{rate}: the vowel stays where it was");
        }
    }

    #[test]
    fn a_robot_stays_on_its_note_and_says_the_same_vowel() {
        // Who sings slides from 110 to 190 Hz; the machine doesn't.
        let mut turn = 0.0f32;
        let x: Vec<f32> = (0..96_000).map(|n| { turn = (turn + (110.0 + 80.0 * n as f32 / 96_000.0) / RATE).fract(); (1..40).map(|k| (TAU * (k as f32 * turn).fract()).sin() * if (600.0..900.0).contains(&(k as f32 * 150.0)) { 0.12 } else { 0.02 }).sum() }).collect();
        let (mut v, to) = (Voices::<1>::new(RATE), [Shift { on: true, pitch: 1.0, vowel: 1.0, robot: 130.0 }]);
        let out: Vec<f32> = x.iter().map(|x| v.tick(*x, &to)[0]).collect();
        let v = &out[20_000..90_000];
        for k in [1.0, 3.0, 5.0] { let want = 130.0 * k; assert!((1_200.0 * (exact_pitch(v, RATE, want) / want).log2()).abs() < 3.0, "its {k}. partial is off"); }
        assert!(level_at(v, 650.0, RATE) > 2.5 * level_at(v, 1_690.0, RATE), "the vowel has gone");
        let db = 20.0 * (rms(v) / rms(&x[20_000..90_000])).log10();
        assert!(db.abs() < 2.0, "{db:+.1} dB");
    }

    #[test]
    fn a_whole_song_stays_as_loud_and_an_attack_stays_short() {
        let x = song(RATE, 144_000).l;
        for semis in [-12.0, -5.0, 5.0, 12.0] {
            let out = sung(&x, semis, 0.0, RATE);
            let db = 20.0 * (rms(&out[10_000..]) / rms(&x[..134_000])).log10();
            assert!(db.abs() < 4.0, "by {semis}: {db:+.1} dB");
        }
        let hit: Vec<f32> = (0..48_000).map(|n| if n < 20_000 { 0.0 } else { let t = (n - 20_000) as f32 / RATE; 0.5 * (-t / 0.05).exp() * (TAU * 300.0 * t).sin() }).collect();
        let out = sung(&hit, 5.0, 0.0, RATE);
        let begins = 20_000 + Voices::<1>::latency(RATE);
        let (early, body) = (rms(&out[begins - 1_500..begins - 300]), rms(&out[begins..begins + 1_500]));
        assert!(early < 0.10 * body, "{:.1} dB before it begins", 20.0 * (early / body).log10());
    }
}
