// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Recordings that are read in grains: short pieces that come and go over each other, from wherever one is in the
//! recording and at whatever pitch. So it can be held still, or last for ever, and stays in tune.
//!
//! Eight of them are here for whoever wants them: a real choir in large rooms, by Signature Sounds (CC0), cut by
//! `strumenti/paesaggi-voci.py`.

use std::sync::{Arc, Mutex, Weak};

/// What they are called, for a setting.
pub const VOICES: &[&str] = &["Nave", "Drift", "Undertow", "Halo", "Glimmer", "Hearth", "Ember", "Tide"];
/// The key at which each of them sounds as it was sung: what it holds is at rest there, neither major nor minor.
pub const HOME: [f32; 8] = [63.0, 62.0, 60.0, 59.0, 63.0, 62.0, 62.0, 65.0];

const FILES: [&[u8]; 8] = [
    include_bytes!("../../assets/voices/nave.ogg"), include_bytes!("../../assets/voices/drift.ogg"), include_bytes!("../../assets/voices/undertow.ogg"), include_bytes!("../../assets/voices/halo.ogg"),
    include_bytes!("../../assets/voices/glimmer.ogg"), include_bytes!("../../assets/voices/hearth.ogg"), include_bytes!("../../assets/voices/ember.ogg"), include_bytes!("../../assets/voices/tide.ogg"),
];

/// A recording, both sides of every sample together.
#[derive(Debug, Default)]
pub struct Take {
    pub frames: Vec<[i16; 2]>,
    pub rate: f32,
    /// The key at which it sounds as it was recorded.
    pub home: f32,
    /// Its end meets its beginning.
    pub round: bool,
    /// What brings each twentieth of a second of it to the same loudness.
    even: Vec<f32>,
}

impl Take {
    pub fn new(frames: Vec<[i16; 2]>, rate: f32, home: f32, round: bool) -> Take {
        let each = (rate / 20.0).max(1.0) as usize;
        let loud: Vec<f32> = frames.chunks(each).map(|c| (c.iter().map(|x| f32::from(x[0]).powi(2) + f32::from(x[1]).powi(2)).sum::<f32>() / (2 * c.len()) as f32).sqrt() / 32_768.0).collect();
        let even = (0..loud.len()).map(|k| { let near = &loud[k.saturating_sub(2)..(k + 3).min(loud.len())]; 0.10 / (near.iter().sum::<f32>() / near.len() as f32).max(0.006) }).collect();
        Take { frames, rate, home, round, even }
    }

    /// The same once more, for somebody who keeps it alone.
    pub fn copy(&self) -> Take { Take { frames: self.frames.clone(), even: self.even.clone(), ..*self } }

    /// How much louder a place has to be read to be as loud as the others.
    pub fn even(&self, place: f32) -> f32 { self.even.get((place.clamp(0.0, 1.0) * self.even.len() as f32) as usize).or(self.even.last()).copied().unwrap_or(1.0) }

    pub fn seconds(&self) -> f32 { self.frames.len() as f32 / self.rate.max(1.0) }

    /// What lies at a place between two samples, round and round.
    #[inline]
    fn at(&self, at: f64) -> [f32; 2] {
        let n = self.frames.len();
        let k = at as usize;
        let f = (at - k as f64) as f32;
        let get = |j: usize| { let j = k + j; self.frames[if j >= n { (j - n) % n } else { j }] };
        let (a, b, c, d) = (get(0), get(1), get(2), get(3));
        std::array::from_fn(|s| {
            let (a, b, c, d) = (f32::from(a[s]), f32::from(b[s]), f32::from(c[s]), f32::from(d[s]));
            let (p, q) = (0.5 * (c - a), a - 2.5 * b + 2.0 * c - 0.5 * d);
            ((((0.5 * (d - a) + 1.5 * (b - c)) * f + q) * f + p) * f + b) * (1.0 / 32_768.0)
        })
    }
}

/// The eight, decoded once for all who read them and for as long as somebody does.
pub fn voices() -> Arc<Vec<Take>> {
    static SLOT: Mutex<Weak<Vec<Take>>> = Mutex::new(Weak::new());
    let mut slot = SLOT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(all) = slot.upgrade() { return all; }
    let mut all: Vec<Take> = FILES.iter().map(|_| Take::default()).collect();
    std::thread::scope(|scope| {
        for (to, bytes) in all.iter_mut().zip(FILES) {
            scope.spawn(move || *to = Take::new(crate::drumset::decode(bytes).unwrap_or_default().chunks_exact(2).map(|x| [x[0], x[1]]).collect(), 44_100.0, 60.0, true));
        }
    });
    for (take, home) in all.iter_mut().zip(HOME) { take.home = home; }
    let all = Arc::new(all);
    *slot = Arc::downgrade(&all);
    all
}

/// One short piece of a recording on its way.
#[derive(Clone, Copy, Debug, Default)]
pub struct Grain {
    pub take: usize,
    at: f64,
    step: f64,
    /// How far it is through its life, 0 to 1, and how fast that goes.
    pub age: f32,
    pace: f32,
    level: f32,
    sides: (f32, f32),
    /// Where in its life it is loudest.
    peak: f32,
}

impl Grain {
    pub fn on(&self) -> bool { self.pace > 0.0 }

    /// From `place` (0 to 1) of a take, `times` as high, `seconds` long.
    #[allow(clippy::too_many_arguments)]
    pub fn start(&mut self, take: usize, of: &Take, place: f32, times: f32, seconds: f32, level: f32, sides: (f32, f32), rate: f32) {
        let n = of.frames.len() as f64;
        if n < 8.0 { *self = Grain::default(); return; }
        let step = f64::from(times) * f64::from(of.rate / rate);
        // Its middle is what was asked for.
        let (step, span) = (step.clamp(1e-3, 8.0), step.clamp(1e-3, 8.0) * f64::from((seconds * rate).max(8.0)));
        let at = f64::from(place) * n - 0.5 * span;
        // What does not go round is not read over its end.
        let (at, seconds) = if of.round { (at.rem_euclid(n), seconds) } else if span < n - 8.0 { (at.clamp(0.0, n - span - 6.0), seconds) } else { (0.0, ((n - 8.0) / step) as f32 / rate) };
        *self = Grain { take, at, step, age: 0.0, pace: 1.0 / (seconds * rate).max(8.0), level, sides, peak: 0.5 };
    }

    /// Loudest at another moment of its life (0 to 1), or from its end to its beginning.
    pub fn shape(&mut self, peak: f32, back: bool) {
        self.peak = peak.clamp(0.02, 0.98);
        if back && self.on() { self.at += self.step / f64::from(self.pace); self.step = -self.step; }
    }

    /// Lets it end within so many samples, from as loud as it is.
    pub fn hurry(&mut self, samples: f32) {
        if !self.on() { return; }
        let u = if self.age < self.peak { self.age / self.peak } else { (1.0 - self.age) / (1.0 - self.peak) };
        self.age = 1.0 - u * (1.0 - self.peak);
        self.pace = self.pace.max((1.0 - self.age) / samples.max(1.0)).max(1e-6);
    }

    /// Where it reads, 0 to 1, and how loud it is now.
    pub fn seen(&self, of: &Take) -> (f32, f32) { ((self.at / of.frames.len().max(1) as f64) as f32, self.level * self.window()) }

    #[inline]
    fn window(&self) -> f32 {
        let u = if self.age < self.peak { self.age / self.peak } else { (1.0 - self.age) / (1.0 - self.peak) };
        let w = 2.0 * u - u * u;
        w * w
    }

    /// Adds it; over its life it comes and goes without a corner.
    pub fn add(&mut self, of: &Take, left: &mut [f32], right: &mut [f32]) {
        let n = of.frames.len() as f64;
        if !self.on() || n < 8.0 { return; }
        for (l, r) in left.iter_mut().zip(right) {
            let x = of.at(self.at);
            let g = self.level * self.window();
            *l += g * x[0] * self.sides.0;
            *r += g * x[1] * self.sides.1;
            self.at += self.step;
            if self.at >= n { self.at -= n; } else if self.at < 0.0 { self.at += n; }
            self.age += self.pace;
            if self.age >= 1.0 { self.pace = 0.0; return; }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_eight_are_there_twenty_seconds_each_and_as_loud() {
        let begun = std::time::Instant::now();
        let all = voices();
        println!("eight recordings in {:.0} ms", begun.elapsed().as_secs_f32() * 1_000.0);
        assert!(Arc::ptr_eq(&all, &voices()) && all.len() == VOICES.len());
        for (t, name) in all.iter().zip(VOICES) {
            let rms = (t.frames.iter().map(|x| (f32::from(x[0]) / 32_768.0).powi(2)).sum::<f32>() / t.frames.len() as f32).sqrt();
            assert!((t.seconds() - 20.0).abs() < 0.1 && (0.06..0.16).contains(&rms), "{name}: {:.1} s, {rms}", t.seconds());
        }
    }

    #[test]
    fn grains_keep_the_pitch_and_hold_a_place() {
        // A tone of 441 Hz, read at half the pitch from one place for a second.
        let tone = Take::new((0..44_100).map(|k| { let v = (12_000.0 * (std::f32::consts::TAU * 441.0 * k as f32 / 44_100.0).sin()) as i16; [v, v] }).collect(), 44_100.0, 60.0, true);
        let (mut l, mut r) = (vec![0.0f32; 48_000], vec![0.0f32; 48_000]);
        let mut grain = Grain::default();
        grain.start(0, &tone, 0.5, 0.5, 1.0, 1.0, (1.0, 1.0), 48_000.0);
        for (l, r) in l.chunks_mut(64).zip(r.chunks_mut(64)) { grain.add(&tone, l, r); }
        assert!(!grain.on() && l[0].abs() < 1e-4 && l[47_990].abs() < 1e-3);
        let hz = crate::audit::exact_pitch(&l[8_000..40_000], 48_000.0, 220.0);
        assert!((hz - 220.5).abs() < 0.2, "{hz}");
    }

    #[test]
    fn a_grain_can_go_back_be_loudest_early_and_stays_inside() {
        let ramp = Take::new((0..44_100).map(|k| [(k / 2) as i16, (k / 2) as i16]).collect(), 44_100.0, 60.0, false);
        let mut grain = Grain::default();
        grain.start(0, &ramp, 0.5, 1.0, 0.2, 1.0, (1.0, 1.0), 44_100.0);
        grain.shape(0.1, true);
        let (first, _) = grain.seen(&ramp);
        let (mut l, mut r) = (vec![0.0f32; 4_000], vec![0.0f32; 4_000]);
        grain.add(&ramp, &mut l, &mut r);
        assert!(grain.seen(&ramp).0 < first - 0.05, "it did not go back");
        let top = (0..4_000).max_by(|a, b| l[*a].total_cmp(&l[*b])).unwrap();
        assert!((600..1_200).contains(&top), "loudest after {top} frames");
        // In a hurry it goes on from as loud as it is, and is over soon.
        grain.start(0, &ramp, 0.5, 1.0, 0.2, 1.0, (1.0, 1.0), 44_100.0);
        grain.add(&ramp, &mut l[..1_000], &mut r[..1_000]);
        let before = grain.seen(&ramp).1;
        grain.hurry(400.0);
        assert!((grain.seen(&ramp).1 - before).abs() < 1e-4);
        grain.add(&ramp, &mut l[..420], &mut r[..420]);
        assert!(!grain.on());
        // At the very end of a sound that does not go round.
        grain.start(0, &ramp, 1.0, 1.0, 0.2, 1.0, (1.0, 1.0), 44_100.0);
        let mut all = vec![0.0f32; 9_000];
        grain.add(&ramp, &mut all, &mut vec![0.0; 9_000]);
        assert!(!grain.on() && all.windows(2).all(|w| (w[1] - w[0]).abs() < 0.01));
    }
}
