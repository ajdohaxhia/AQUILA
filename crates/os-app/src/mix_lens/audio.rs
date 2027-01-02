// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::sync::Arc;

use os_clash::Spectra;
use os_dsp::mix_lens::{BandAnalysis, BandReport};
use os_engine::{Engine, Sample, SharedEffect};

use crate::mix_assistant::{self, Render, RenderRequest};

pub(super) const MAX_SELECTION_SECONDS: usize = 30;
pub(super) const MAX_RENDER_SECONDS: usize = 15 * 60;
/// So many tracks are compared at most: the loudest ones.
const TRACKS: usize = 24;
/// So many pairs at most are worth a look.
const PAIRS: usize = 7;

#[derive(Default)]
pub(crate) struct Request {
    pub span: (u64, u64),
    /// Two inserts whose lows are measured for a proposal, as the control socket asks for it.
    pub pair: Option<[u16; 2]>,
    /// The inserts that are heard one by one, and compared with each other.
    pub listen: Vec<u16>,
    /// Inserts of which one plays into the other: they are the same sound, and no clash.
    pub joined: Vec<(u16, u16)>,
    pub effect: Option<(u16, u8, usize, SharedEffect)>,
}

pub(crate) struct Rendered {
    pub master: Render,
    pub report: Option<BandReport>,
    pub heard: Option<Heard>,
}

/// The tracks of a passage, each on its own, and which of them get in each other's way.
pub(crate) struct Heard {
    pub rate: u32,
    /// The loudest first.
    pub tracks: Vec<Track>,
    /// The worst first.
    pub pairs: Vec<Pair>,
}

pub(crate) struct Track {
    pub id: u16,
    pub mono: Vec<f32>,
    pub seen: Spectra,
    loud: f32,
}

/// Two of the tracks, and how much of the quieter one the other one covers, from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Pair {
    pub a: usize,
    pub b: usize,
    pub much: f32,
}

impl Heard {
    pub(super) fn of(rate: u32, mono: Vec<(u16, Vec<f32>)>, joined: &[(u16, u16)]) -> Self {
        let mut tracks: Vec<Track> = mono
            .into_iter()
            .filter_map(|(id, mono)| {
                let seen = Spectra::of(&mono, rate)?;
                let loud = seen.loudness();
                // What is quieter than -60 dB is not there.
                (loud > 1e-6 * mono.len() as f32 / rate as f32).then_some(Track { id, mono, seen, loud })
            })
            .collect();
        tracks.sort_by(|a, b| b.loud.total_cmp(&a.loud));
        tracks.truncate(TRACKS);
        let mut pairs = Vec::new();
        for (b, y) in tracks.iter().enumerate() {
            for (a, x) in tracks[..b].iter().enumerate() {
                if joined.iter().any(|j| *j == (x.id, y.id) || *j == (y.id, x.id)) {
                    continue;
                }
                let clash = os_clash::weigh(&x.seen, &y.seen);
                let much = (clash / x.loud.min(y.loud)).clamp(0.0, 1.0);
                if much > 0.02 {
                    pairs.push((clash, Pair { a, b, much }));
                }
            }
        }
        pairs.sort_by(|x, y| y.0.total_cmp(&x.0));
        let worst = pairs.first().map_or(0.0, |p| p.0);
        let pairs = pairs.into_iter().filter(|p| p.0 > 0.004 * worst).take(PAIRS).map(|p| p.1).collect();
        Self { rate, tracks, pairs }
    }

    pub(super) fn seconds(&self) -> f64 {
        self.tracks.first().map_or(0.0, |t| t.mono.len() as f64 / f64::from(self.rate))
    }
}

/// Mono audio as the previews play it, as loud as a preview may be.
pub(super) fn sample(mut audio: Vec<f32>, rate: u32) -> Arc<Sample> {
    let peak = audio.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    let gain = (0.5 / peak.max(1e-6)).min(12.0);
    audio.iter_mut().for_each(|x| *x *= gain);
    Arc::new(Sample { rate, left: audio.clone(), right: audio })
}

pub(crate) fn render(
    mut engine: Engine,
    rate: u32,
    input: Request,
    cancelled: impl Fn() -> bool,
    progress: impl Fn(u32),
) -> Result<Rendered, String> {
    if input.span.1 > engine.end_tick() {
        return Err("The selected range extends past the end of the song.".into());
    }
    let Request { span, pair, listen, joined, effect } = input;
    if let Some((track, slot, port, effect)) = effect {
        engine.set_effect(usize::from(track), usize::from(slot), effect);
        engine.set_effect_ports(usize::from(track), usize::from(slot), 0, port);
    }
    let mut tracks: Vec<usize> = listen.iter().copied().chain(pair.into_iter().flatten()).map(usize::from).collect();
    tracks.sort_unstable();
    tracks.dedup();
    let request = RenderRequest { report_levels: false, span: Some(span), tracks, excerpt_at: Some(0), effects: Vec::new(), wave: None };
    let mut analysis = pair.map(|_| BandAnalysis::new(rate)).transpose()?;
    let mut mono: Vec<(u16, Vec<f32>)> = listen.iter().map(|id| (*id, Vec::new())).collect();
    let (limit, mut frames) = (rate as usize * MAX_SELECTION_SECONDS, 0);
    let master = mix_assistant::render_observed(
        engine,
        rate,
        request,
        MAX_SELECTION_SECONDS,
        cancelled,
        progress,
        |stems, first, last| {
            let of = |track: u16| mix_assistant::window(stems.get(usize::from(track)).map_or(&[], Vec::as_slice), first, last);
            if let (Some(analysis), Some([source, target])) = (&mut analysis, pair) {
                let (a, b) = (of(source), of(target));
                let len = a.len().min(b.len()) & !1;
                analysis.feed(&a[..len], &b[..len])?;
            }
            let count = ((last - first) / 2).min(limit - frames);
            for (id, out) in &mut mono {
                let samples = of(*id);
                // A track that has said nothing yet takes no room.
                if out.is_empty() && samples.iter().all(|x| x.abs() < 1e-5) {
                    continue;
                }
                out.resize(frames, 0.0);
                out.extend(samples.chunks_exact(2).take(count).map(|f| 0.5 * (f[0] + f[1])));
                out.resize(frames + count, 0.0);
            }
            frames += count;
            Ok(())
        },
    )?;
    let heard = (!listen.is_empty()).then(|| {
        mono.retain(|(_, audio)| !audio.is_empty());
        mono.iter_mut().for_each(|(_, audio)| audio.resize(frames, 0.0));
        Heard::of(rate, mono, &joined)
    });
    Ok(Rendered { master, report: analysis.map(BandAnalysis::finish), heard })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, loud: f32) -> Vec<f32> {
        (0..96_000).map(|i| loud * (std::f32::consts::TAU * hz * i as f32 / 48_000.0).sin()).collect()
    }

    #[test]
    fn the_pairs_that_clash_are_found_and_a_bus_is_not_one() {
        let tracks = vec![(1, tone(60.0, 0.5)), (2, tone(62.0, 0.4)), (3, tone(900.0, 0.2)), (4, tone(930.0, 0.15)), (5, vec![0.0; 96_000]), (6, tone(60.0, 0.5))];
        // The sixth is the bus of the first.
        let heard = Heard::of(48_000, tracks, &[(1, 6)]);
        let ids: Vec<_> = heard.pairs.iter().map(|p| { let mut ids = [heard.tracks[p.a].id, heard.tracks[p.b].id]; ids.sort_unstable(); ids }).collect();
        assert!(ids.contains(&[1, 2]) && ids.contains(&[2, 6]) && ids.contains(&[3, 4]), "{ids:?}");
        assert!(!ids.contains(&[1, 6]) && !ids.iter().flatten().any(|id| *id == 5), "{ids:?}");
        assert!(heard.pairs.iter().all(|p| p.much > 0.1 && p.much <= 1.0), "{:?}", heard.pairs);
        assert!((heard.seconds() - 2.0).abs() < 1e-6);
    }
}
