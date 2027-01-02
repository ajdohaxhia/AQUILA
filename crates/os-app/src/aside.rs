// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! The same bars of a song as they were at different times, one of them heard at a time, round and round. Going from one to
//! another keeps the place, so that there is only the music to compare.
//!
//! The device's callback plays them (`crate::device`): it waits for nobody, and never makes or throws away anything.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::{Acquire, Relaxed, Release}};
use std::sync::{Arc, Mutex, MutexGuard};

use os_engine::Sample;

/// So many of them at most.
pub(crate) const PLACES: usize = 16;
const NONE: usize = usize::MAX;
/// -1.0, in bits.
const NOWHERE: u64 = 0xbff0_0000_0000_0000;
/// One goes over into another in so many seconds, and the end into the beginning.
const OVER: f64 = 0.012;

/// What the callback remembers: which one is heard, which one goes, how far that is, and where both are, in their frames.
struct Hand { now: usize, was: usize, fade: f32, at: f64, left: f64 }

pub(crate) struct Aside {
    takes: [Mutex<Option<Arc<Sample>>>; PLACES],
    wanted: AtomicUsize,
    /// Where the next one that is heard begins, in parts of the whole; below nothing: where the other one is.
    jump: AtomicU64,
    /// Frames of a take for each of the device's.
    step: AtomicU32,
    /// How far through the bars it is, 0 to 1, for the screen; and whether nothing is heard any more.
    place: AtomicU64,
    quiet: AtomicBool,
    hand: Mutex<Hand>,
}

/// The one there is.
pub(crate) fn aside() -> &'static Aside {
    static ASIDE: Aside = Aside::new();
    &ASIDE
}

/// Tests run side by side, and there is one of it: one at a time listens.
#[cfg(test)]
pub(crate) fn alone() -> MutexGuard<'static, ()> {
    static ALONE: Mutex<()> = Mutex::new(());
    held(&ALONE)
}

fn held<T>(of: &Mutex<T>) -> MutexGuard<'_, T> { of.lock().unwrap_or_else(|e| e.into_inner()) }

impl Aside {
    const fn new() -> Aside {
        Aside {
            takes: [const { Mutex::new(None) }; PLACES], wanted: AtomicUsize::new(NONE), step: AtomicU32::new(0x3f80_0000), jump: AtomicU64::new(NOWHERE), place: AtomicU64::new(0), quiet: AtomicBool::new(true),
            hand: Mutex::new(Hand { now: NONE, was: NONE, fade: 1.0, at: 0.0, left: 0.0 }),
        }
    }

    /// Puts a take in its place. One that is heard at this moment is not changed for another.
    pub(crate) fn put(&self, place: usize, take: Arc<Sample>) {
        let Some(to) = self.takes.get(place) else { return };
        let was = held(to).replace(take);
        drop(was);
    }

    /// Lets the one in `place` be heard from where the other one is, or nothing. `rate` is the device's.
    pub(crate) fn hear(&self, place: Option<usize>, rate: u32) {
        let place = place.filter(|k| self.takes.get(*k).is_some_and(|t| held(t).is_some()));
        if let Some(of) = place.and_then(|k| held(&self.takes[k]).as_ref().map(|t| t.rate)) { self.step.store((of as f32 / rate.max(1) as f32).to_bits(), Relaxed); }
        if place.is_some() { self.quiet.store(false, Relaxed); }
        self.wanted.store(place.unwrap_or(NONE), Release);
    }

    /// Lets the one in `place` be heard from `at` on, from 0 to 1. To go to another moment of the same one it stands in two places.
    pub(crate) fn hear_from(&self, place: usize, rate: u32, at: f64) {
        self.jump.store(at.clamp(0.0, 1.0).to_bits(), Release);
        self.hear(Some(place), rate);
    }

    pub(crate) fn heard(&self) -> Option<usize> { Some(self.wanted.load(Acquire)).filter(|k| *k != NONE) }
    pub(crate) fn place(&self) -> f32 { self.place_fine() as f32 }
    pub(crate) fn place_fine(&self) -> f64 { f64::from_bits(self.place.load(Relaxed)) }

    /// Throws the takes away once nothing of them is heard; whether they are gone.
    pub(crate) fn sweep(&self) -> bool {
        if self.wanted.load(Acquire) != NONE || !self.quiet.load(Acquire) { return false; }
        for t in &self.takes { let was = held(t).take(); drop(was); }
        true
    }

    /// Nobody plays any more, as with a device that was closed.
    pub(crate) fn forget(&self) {
        self.wanted.store(NONE, Release);
        let mut h = held(&self.hand);
        (h.now, h.was, h.fade, h.at) = (NONE, NONE, 1.0, 0.0);
        self.quiet.store(true, Release);
    }

    /// The device's callback: adds what is heard to `out`, two sides to a frame.
    pub(crate) fn add(&self, out: &mut [f32]) {
        let wanted = self.wanted.load(Acquire);
        let Ok(mut h) = self.hand.try_lock() else { return };
        let h = &mut *h;
        if wanted == NONE && h.now == NONE && h.was == NONE {
            self.quiet.store(true, Release);
            return;
        }
        let get = |k: usize| self.takes.get(k).and_then(|t| t.try_lock().ok());
        if wanted != h.now && h.was == NONE {
            // The other one goes on from the same place in its bars, also if they are longer or shorter.
            let long = |k: usize| get(k).and_then(|t| t.as_ref().map(|t| t.frames())).unwrap_or(0) as f64;
            let (from, to) = (long(h.now), long(wanted));
            (h.was, h.left) = (h.now, h.at);
            h.at = if from > 0.0 && to > 0.0 && from != to { (h.at / from * to).floor() } else if h.now == NONE { 0.0 } else { h.at };
            let jump = f64::from_bits(self.jump.swap(NOWHERE, Relaxed));
            if jump >= 0.0 && to > 0.0 { h.at = (jump * to).floor().min(to - 1.0); }
            (h.now, h.fade) = (wanted, 0.0);
        }
        let (now, was) = (get(h.now), get(h.was));
        let (now, was) = (now.as_ref().and_then(|t| t.as_deref()), was.as_ref().and_then(|t| t.as_deref()));
        let step = f64::from(f32::from_bits(self.step.load(Relaxed)));
        let rate = f64::from(now.or(was).map_or(48_000, |t| t.rate));
        let edge = OVER / 3.0 * rate;
        let read = |t: Option<&Sample>, at: &mut f64| -> [f32; 2] {
            let Some(t) = t.filter(|t| t.frames() > 1) else { return [0.0; 2] };
            let long = t.frames() as f64;
            if *at >= long { *at %= long; }
            let (k, part) = (at.floor() as usize, at.fract() as f32);
            let next = (k + 1) % t.frames();
            // Its end and its beginning were never played one after the other.
            let soft = ((at.min(long - *at)) / edge).min(1.0) as f32;
            *at += step;
            [&t.left, &t.right].map(|s| (s[k] + (s[next] - s[k]) * part) * soft)
        };
        let over = (step / (OVER * rate)) as f32;
        for frame in out.chunks_exact_mut(2) {
            let a = read(now, &mut h.at);
            if h.fade < 1.0 {
                h.fade = (h.fade + over).min(1.0);
                let b = read(was, &mut h.left);
                for side in 0..2 { frame[side] += a[side] * h.fade + b[side] * (1.0 - h.fade); }
            } else {
                for side in 0..2 { frame[side] += a[side]; }
            }
        }
        if h.fade >= 1.0 { h.was = NONE; }
        if let Some(t) = now { self.place.store((h.at / t.frames().max(1) as f64).to_bits(), Relaxed); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(v: f32, frames: usize) -> Arc<Sample> { Arc::new(Sample { rate: 48_000, left: vec![v; frames], right: vec![-v; frames] }) }

    #[test]
    fn going_from_one_to_another_keeps_the_place_and_makes_no_step() {
        let a = Aside::new();
        let ramp: Vec<f32> = (0..48_000).map(|k| k as f32 / 48_000.0).collect();
        let song = |up: f32| Arc::new(Sample { rate: 48_000, left: ramp.iter().map(|x| x * up).collect(), right: ramp.clone() });
        a.put(0, song(0.5));
        a.put(1, song(0.25));
        let mut out = vec![0.0f32; 512];
        a.add(&mut out);
        assert!(out.iter().all(|x| *x == 0.0) && a.heard().is_none(), "nobody asked yet");
        a.hear(Some(3), 48_000);
        assert!(a.heard().is_none(), "there is nothing in that place");
        a.hear(Some(0), 48_000);
        let mut all = Vec::new();
        for n in 0..94 {
            if n == 40 { a.hear(Some(1), 48_000); }
            out.fill(0.0);
            a.add(&mut out);
            all.extend_from_slice(&out);
        }
        let n = 30 * 256;
        assert!((all[2 * n] - 0.5 * ramp[n]).abs() < 1e-6, "{} {}", all[2 * n], ramp[n]);
        let n = 60 * 256;
        assert!((all[2 * n] - 0.25 * ramp[n]).abs() < 1e-6 && (all[2 * n + 1] - ramp[n]).abs() < 1e-6, "the other one, at the same place");
        let worst = all.chunks_exact(2).collect::<Vec<_>>().windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0f32, f32::max);
        assert!(worst < 0.001, "{worst}");
        assert!((a.place() - 94.0 * 256.0 / 48_000.0).abs() < 1e-3, "{}", a.place());
    }

    #[test]
    fn it_goes_round_stops_softly_and_leaves_nothing_behind() {
        let a = Aside::new();
        a.put(2, flat(0.5, 4_800));
        a.hear(Some(2), 48_000);
        let (mut all, mut out) = (Vec::new(), vec![0.0f32; 256]);
        for _ in 0..120 { out.fill(0.0); a.add(&mut out); all.extend_from_slice(&out); }
        assert!(all[2 * 2_400] == 0.5 && all[2 * 7_200] == 0.5 && all[2 * 2_400 + 1] == -0.5, "a second time round");
        assert!(!a.sweep(), "not while it is heard");
        a.hear(None, 48_000);
        for _ in 0..8 { out.fill(0.0); a.add(&mut out); all.extend_from_slice(&out); }
        assert!(out.iter().all(|x| *x == 0.0));
        let worst = all.chunks_exact(2).collect::<Vec<_>>().windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0f32, f32::max);
        assert!(worst < 0.5 / 180.0, "{worst}");
        assert!(a.sweep() && held(&a.takes[2]).is_none());
        // It begins where one wants it to.
        a.put(1, flat(0.1, 48_000));
        a.hear_from(1, 48_000, 0.5);
        out.fill(0.0);
        a.add(&mut out);
        assert!((a.place() - 0.5 - 128.0 / 48_000.0).abs() < 1e-4, "{}", a.place());
        a.forget();
        // A device with another clock plays it at the same pitch.
        a.put(0, flat(0.1, 44_100));
        a.hear(Some(0), 96_000);
        for _ in 0..100 { out.fill(0.0); a.add(&mut out); }
        assert!((a.place() - 12_800.0 / 96_000.0 * 48_000.0 / 44_100.0).abs() < 1e-3, "{}", a.place());
    }
}
