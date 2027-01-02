// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! Two tracks under the lens: what each of them plays, from low to high, and where they want the same place.

use os_clash::{Spectra, Spot};
use os_dsp::mix_lens::BandOverlap;
use os_ui::{Color, Rect};

use super::audio::Heard;

/// The colours of who stays and of who makes room. Where both are, they add up to white.
pub(super) const INKS: [Color; 2] = [Color::rgb(0x45a8ff), Color::rgb(0xff9838)];
/// So many problems of a pair are named.
pub(super) const SPOTS: usize = 4;
const WIDE: usize = 240;
const HIGH: usize = 108;
/// The picture goes from here to there, every octave as high as the next: what matters most in a mix lies low.
const FROM: f32 = 32.0;
const TO: f32 = 16_000.0;

pub(crate) struct Shown {
    /// Which of the pairs it is.
    pub pair: usize,
    /// Who stays and who makes room: their inserts, and their places among the tracks that were heard.
    pub ids: [u16; 2],
    pub who: [usize; 2],
    pub spots: Vec<Spot>,
    pub spot: usize,
    pub seconds: f64,
    /// The picture: both tracks over each other, [`WIDE`] by [`HIGH`].
    pub rgba: Vec<u8>,
}

impl Shown {
    pub(super) fn of(heard: &Heard, pair: usize, who: [usize; 2]) -> Self {
        let [a, b] = who.map(|k| &heard.tracks[k]);
        let mut spots = os_clash::spots(&os_clash::between((&a.mono, &a.seen), (&b.mono, &b.seen)));
        spots.truncate(SPOTS);
        Self { pair, ids: [a.id, b.id], who, spots, spot: 0, seconds: heard.seconds(), rgba: paint(&a.seen, &b.seen) }
    }

    pub(super) fn size() -> (usize, usize) { (WIDE, HIGH) }

    /// How high a pitch stands in the picture.
    pub(super) fn y(r: Rect, hz: f32) -> f32 {
        r.bottom() - r.h * ((hz / FROM).log2() / (TO / FROM).log2()).clamp(0.0, 1.0)
    }

    fn x(&self, r: Rect, seconds: f64) -> f32 { r.x + r.w * (seconds / self.seconds.max(1e-3)).clamp(0.0, 1.0) as f32 }

    /// Where a problem is in the picture, once for every time it happens.
    pub(super) fn places(&self, r: Rect, spot: usize) -> impl Iterator<Item = Rect> + '_ {
        let s = &self.spots[spot];
        let (top, foot) = (Self::y(r, s.high_hz) - 2.0, (Self::y(r, s.low_hz) + 2.0).min(r.bottom()));
        s.times.iter().map(move |t| { let (a, b) = (self.x(r, t.0), self.x(r, t.1)); Rect::new(a - 1.0, top, (b - a).max(3.0) + 2.0, foot - top) })
    }

    /// The problem that is nearest to a place of the picture.
    pub(super) fn nearest(&self, r: Rect, x: f32, y: f32) -> Option<usize> {
        let far = |q: Rect| (q.x - x).max(x - q.right()).max(0.0).hypot((q.y - y).max(y - q.bottom()).max(0.0));
        let best = |k: usize| self.places(r, k).map(far).fold(f32::MAX, f32::min);
        (0..self.spots.len()).min_by(|a, b| best(*a).total_cmp(&best(*b)))
    }

    /// The band of the problem that is looked at, as the effect wants it: wide enough for what slides out of it.
    pub(super) fn band(&self, heard: &Heard) -> Option<BandOverlap> {
        let s = self.spots.get(self.spot)?;
        let level = |k: usize| os_clash::level(&heard.tracks[self.who[k]].mono, s, heard.rate);
        Some(BandOverlap { frequency_hz: s.center_hz(), width_octaves: (s.octaves() + 0.4).clamp(0.5, 1.5), source_dbfs: level(0), target_dbfs: level(1), overlap: 1.0 })
    }
}

/// Both tracks over each other: brighter where they are louder.
fn paint(a: &Spectra, b: &Spectra) -> Vec<u8> {
    let (frames, bands) = (a.frames().min(b.frames()), a.bands().len());
    // For every column the loudest moment of each band, as light. What is high has less power and is as well heard: it
    // is helped up by half a decibel a band.
    let light = |s: &Spectra| -> Vec<f32> {
        let mut out = vec![0.0f32; WIDE * bands];
        for x in 0..WIDE {
            let (from, to) = (x * frames / WIDE, ((x + 1) * frames / WIDE).max(x * frames / WIDE + 1).min(frames));
            for band in 0..bands {
                let loud = (from..to).map(|f| s.power(f, band)).fold(0.0, f32::max);
                let db = 10.0 * loud.max(1e-9).log10() + 0.5 * band as f32;
                out[x * bands + band] = ((db + 56.0) / 46.0).clamp(0.0, 1.0).powf(1.5);
            }
        }
        out
    };
    let lights = [light(a), light(b)];
    let middles: Vec<f32> = a.bands().iter().map(|(lo, hi)| (lo.max(1.0) * hi).sqrt()).collect();
    let inks = INKS.map(|c| [f32::from(c.r), f32::from(c.g), f32::from(c.b)]);
    let mut out = Vec::with_capacity(WIDE * HIGH * 4);
    for y in 0..HIGH {
        // Between which two bands this height lies.
        let hz = FROM * (TO / FROM).powf((HIGH - 1 - y) as f32 / (HIGH - 1) as f32);
        let k = middles.partition_point(|m| *m < hz).clamp(1, bands - 1) - 1;
        let t = ((hz / middles[k]).log2() / (middles[k + 1] / middles[k]).log2()).clamp(0.0, 1.0);
        for x in 0..WIDE {
            let much = [0, 1].map(|i| { let v = &lights[i][x * bands..][..bands]; v[k] + (v[(k + 1).min(bands - 1)] - v[k]) * t });
            for ch in 0..3 { out.push((6.0 + 3.0 * ch as f32 + 0.92 * (inks[0][ch] * much[0] + inks[1][ch] * much[1])).min(255.0) as u8); }
            out.push(255);
        }
    }
    out
}

/// Who stays in front of whom, by their names: a voice before the drums, a kick before a bass, and everything before a pad.
pub(crate) fn rank(name: &str) -> usize {
    const WORDS: [&[&str]; 8] = [
        &["voc", "vox", "voice", "voce", "voci", "voix", "rap", "sing", "cant", "lead vo"],
        &["kick", "cassa", "bd"],
        &["snare", "rullante", "clap", "rim"],
        &["drum", "batteria", "beat", "perc", "hat", "hihat", "tom", "loop", "crash", "ride"],
        &["lead", "melod", "solo", "hook", "arp", "pluck"],
        &["808", "bass", "basso", "sub"],
        &["piano", "key", "guitar", "chitarra", "chord", "accord", "brass", "string", "archi", "organ", "synth"],
        &["pad", "atmo", "ambien", "fx", "texture", "noise", "choir", "coro", "reverb", "delay"],
    ];
    let words: Vec<String> = name.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect();
    WORDS.iter().position(|group| group.iter().any(|g| words.iter().any(|w| w.starts_with(g)))).unwrap_or(6)
}

/// Where a pitch lies, in a word.
pub(super) fn region(hz: f32) -> &'static str {
    match hz {
        ..90.0 => "Deep lows",
        ..250.0 => "Lows",
        ..600.0 => "Low mids",
        ..2_500.0 => "Mids",
        ..6_000.0 => "High mids",
        _ => "Highs",
    }
}

pub(super) fn hertz(hz: f32) -> String {
    if hz < 1_000.0 { format!("{hz:.0} Hz") } else { format!("{:.1} kHz", hz / 1_000.0) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kick_stays_before_a_bass_and_a_voice_before_everything() {
        let order = ["Lead Vocals", "Kick 2", "Snare", "Trap Drums", "Melody", "808", "Piano", "Warm Pad"];
        assert!(order.windows(2).all(|w| rank(w[0]) < rank(w[1])), "{:?}", order.map(rank));
        // A word inside of another is not that word.
        assert_eq!((rank("Trap"), rank("Bus 3")), (6, 6));
        assert!(rank("Bass Drum") < rank("Bass") && rank("Synth Bass") == rank("Sub"));
    }

    #[test]
    fn what_clashes_is_where_it_is_drawn() {
        let tone = |hz: f32, from: usize, to: usize| -> Vec<f32> { (0..96_000).map(|i| if (from..to).contains(&i) { 0.4 * (std::f32::consts::TAU * hz * i as f32 / 48_000.0).sin() } else { 0.0 }).collect() };
        let heard = Heard::of(48_000, vec![(1, tone(100.0, 0, 96_000)), (2, tone(103.0, 24_000, 48_000)), (3, tone(3_000.0, 0, 96_000))], &[]);
        let who = [1, 2].map(|id| heard.tracks.iter().position(|t| t.id == id).unwrap());
        let shown = Shown::of(&heard, 0, who);
        assert_eq!((shown.spots.len(), shown.ids), (1, [1, 2]));
        let r = Rect::new(10.0, 20.0, 480.0, 216.0);
        let q = shown.places(r, 0).next().unwrap();
        // Half a second of two, from a quarter to the middle, low down.
        assert!((q.x - 130.0).abs() < 12.0 && (q.right() - 250.0).abs() < 16.0 && (q.cy() - Shown::y(r, 101.5)).abs() < 3.0 && q.cy() > r.y + 0.7 * r.h, "{q:?}");
        assert_eq!(shown.nearest(r, 200.0, 60.0), Some(0));
        let px = |x: f32, y: f32| { let (w, h) = Shown::size(); let k = (((y - r.y) / r.h * h as f32) as usize * w + ((x - r.x) / r.w * w as f32) as usize) * 4; &shown.rgba[k..k + 3] };
        let (both, one) = (px(q.cx(), q.cy()), px(440.0, q.cy()));
        assert!(both.iter().all(|v| *v > 150) && one[0] < 120 && one[2] > 150, "{both:?} {one:?}");
        let band = shown.band(&heard).unwrap();
        assert!((band.frequency_hz / 101.5).log2().abs() < 0.1 && (band.source_dbfs + 11.0).abs() < 2.0, "{band:?}");
    }
}
