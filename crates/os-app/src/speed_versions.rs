// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! The other two versions of a song that people share: slowed with reverb, and sped up. Speed and pitch go together, as
//! on a tape, so nothing is stretched and nothing is lost; an export makes them from the finished mix.

use aq_dsp::delay::Plate;

use crate::export::{checkpoint, Cancel, Options};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Version {
    /// What it adds to the file's name.
    pub name: &'static str,
    pub speed: f64,
    /// How much of a plate lies under it.
    pub room: f32,
}

pub(crate) const SLOWED: Version = Version { name: "slowed + reverb", speed: 0.85, room: 0.30 };
pub(crate) const SPED: Version = Version { name: "sped up", speed: 1.25, room: 0.0 };
/// How long the room rings on after the song (seconds).
const RING: f32 = 4.0;

/// The versions that `o` asks for.
pub(crate) fn wanted(o: &Options) -> impl Iterator<Item = Version> {
    [(o.slowed, SLOWED), (o.sped, SPED)].into_iter().filter_map(|(on, v)| on.then_some(v))
}

/// `audio` (interleaved, `ch` channels at `rate`) in version `v`, no louder than it was.
pub(crate) fn make(audio: &[f32], ch: usize, rate: u32, v: Version, points: u32, cancel: Cancel<'_>) -> Result<Vec<f32>, String> {
    let ch = ch.max(1);
    // Read as if it had been recorded at another rate: slower is a lower one.
    let mut out = crate::export::resample_cancellable(audio, ch, (f64::from(rate) * v.speed).round() as u32, rate, points, cancel)?;
    if v.room > 0.0 {
        let mut plate = Plate::new(rate as f32);
        plate.set(3.4, 5_200.0, 24.0, 62.0);
        out.resize(out.len() + (RING * rate as f32) as usize * ch, 0.0);
        let ring = (RING * rate as f32) as usize;
        let frames = out.len() / ch;
        for (i, frame) in out.chunks_exact_mut(ch).enumerate() {
            if i & 0xffff == 0 { checkpoint(cancel)?; }
            let (l, r) = (frame[0], frame[ch.min(2) - 1]);
            let (wl, wr) = plate.process_stereo(l, r);
            // The dry song a little lower, so that the room has its place; the last second of the room goes to nothing.
            let end = ((frames - i) as f32 / (ring as f32 * 0.3)).min(1.0);
            if ch == 1 { frame[0] = (0.86 * l + v.room * 0.5 * (wl + wr)) * end; } else { frame[0] = (0.86 * l + v.room * wl) * end; frame[1] = (0.86 * r + v.room * wr) * end; }
        }
    }
    let peak = |a: &[f32]| a.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    let (was, now) = (peak(audio), peak(&out));
    if now > was && was > 0.0 { let k = was / now; for s in &mut out { *s *= k; } }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f64, seconds: f64) -> Vec<f32> {
        (0..(48_000.0 * seconds) as usize).flat_map(|i| { let s = (0.6 * (i as f64 * hz * std::f64::consts::TAU / 48_000.0).sin()) as f32; [s, s] }).collect()
    }

    /// How strong `hz` is in the left channel, 1 for a full sine.
    fn level(a: &[f32], hz: f64) -> f64 {
        let n = (a.len() / 2) as f64;
        let (mut s, mut c) = (0.0, 0.0);
        for (i, f) in a.chunks_exact(2).enumerate() { let p = i as f64 * hz * std::f64::consts::TAU / 48_000.0; s += f64::from(f[0]) * p.sin(); c += f64::from(f[0]) * p.cos(); }
        2.0 * s.hypot(c) / n
    }

    #[test]
    fn speed_and_pitch_go_together_and_nothing_gets_louder() {
        let song = tone(1_000.0, 4.0);
        for (v, seconds) in [(SLOWED, 4.0 / 0.85 + f64::from(RING)), (SPED, 4.0 / 1.25)] {
            let out = make(&song, 2, 48_000, v, 64, None).unwrap();
            assert!((out.len() as f64 / 96_000.0 - seconds).abs() < 0.01, "{}: {} s", v.name, out.len() as f64 / 96_000.0);
            let body = &out[48_000..(out.len() as f64 * if v.room > 0.0 { 0.5 } else { 0.9 }) as usize / 2 * 2];
            assert!(level(body, 1_000.0 * v.speed) > 0.35, "{}: {}", v.name, level(body, 1_000.0 * v.speed));
            assert!(level(body, 1_000.0) < 0.02, "{}: the old pitch is gone", v.name);
            assert!(out.iter().all(|s| s.is_finite() && s.abs() <= 0.6001));
        }
    }

    #[test]
    fn the_room_rings_on_and_ends() {
        let out = make(&tone(300.0, 1.0), 2, 48_000, SLOWED, 64, None).unwrap();
        let second = |from: f64| out[(from * 96_000.0) as usize / 2 * 2..].iter().take(9_600).fold(0.0f32, |m, s| m.max(s.abs()));
        let song = 1.0 / 0.85;
        assert!(second(song + 0.3) > 0.004, "silent at once: {}", second(song + 0.3));
        assert!(out[out.len() - 20..].iter().all(|s| s.abs() < 1e-3));
        let mono = make(&[0.5; 4_800], 1, 48_000, SPED, 16, None).unwrap();
        assert_eq!(mono.len(), 3_840);
    }
}
