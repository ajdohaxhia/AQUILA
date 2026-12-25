// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use std::sync::Arc;

use os_dsp::mix_lens::{BandAnalysis, BandOverlap, BandReport};
use os_engine::{Engine, Sample, SharedEffect};

use crate::mix_assistant::{self, Render, RenderRequest};

pub(super) const MAX_SELECTION_SECONDS: usize = 30;
pub(super) const MAX_RENDER_SECONDS: usize = 15 * 60;

pub(crate) struct Request {
    pub span: (u64, u64),
    pub pair: Option<[u16; 2]>,
    pub effect: Option<(u16, u8, usize, SharedEffect)>,
}

pub(crate) struct Rendered {
    pub master: Render,
    pub tracks: Option<Tracks>,
}

pub(crate) struct Tracks {
    pub report: BandReport,
    excerpt: [Vec<f32>; 2],
    rate: u32,
}

impl Tracks {
    pub(super) fn audition(&self, band: BandOverlap) -> [Arc<Sample>; 2] {
        self.excerpt.each_ref().map(|audio| band_sample(audio, self.rate, band))
    }
}

fn band_sample(audio: &[f32], rate: u32, band: BandOverlap) -> Arc<Sample> {
    let w = std::f64::consts::TAU * f64::from(band.frequency_hz) / f64::from(rate);
    let half_band = 2.0_f64.powf(f64::from(band.width_octaves) / 2.0);
    let alpha = w.sin() * (half_band - 1.0 / half_band) / 2.0;
    let b = alpha / (1.0 + alpha);
    let a1 = -2.0 * w.cos() / (1.0 + alpha);
    let a2 = (1.0 - alpha) / (1.0 + alpha);
    let mut delay = [[0.0; 2]; 2];
    let frames = audio.len() / 2;
    let (left, right) = audio
        .chunks_exact(2)
        .enumerate()
        .map(|(i, frame)| {
            let fade = i.min(frames - 1 - i).min(128) as f64 / 128.0;
            let mut out = [0.0; 2];
            for ch in 0..2 {
                let x = f64::from(frame[ch]);
                let y = b * x + delay[ch][0];
                delay[ch] = [delay[ch][1] - a1 * y, -b * x - a2 * y];
                out[ch] = (y * fade) as f32;
            }
            (out[0], out[1])
        })
        .unzip();
    Arc::new(Sample { rate, left, right })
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
    if let Some((track, slot, port, effect)) = input.effect {
        engine.set_effect(usize::from(track), usize::from(slot), effect);
        engine.set_effect_ports(usize::from(track), usize::from(slot), 0, port);
    }
    let tracks = input.pair.map_or_else(Vec::new, |pair| pair.map(usize::from).into());
    let request = RenderRequest { report_levels: false, span: Some(input.span), tracks, excerpt_at: Some(0), effects: Vec::new(), wave: None };
    let Some(pair) = input.pair else {
        let master = mix_assistant::render_observed(
            engine,
            rate,
            request,
            MAX_SELECTION_SECONDS,
            cancelled,
            progress,
            |_, _, _| Ok(()),
        )?;
        return Ok(Rendered { master, tracks: None });
    };
    let [source, target] = pair.map(usize::from);
    let mut analysis = BandAnalysis::new(rate)?;
    let mut excerpt = [Vec::new(), Vec::new()];
    let limit = rate as usize * 2 * MAX_SELECTION_SECONDS;
    let master = mix_assistant::render_observed(
        engine,
        rate,
        request,
        MAX_SELECTION_SECONDS,
        cancelled,
        progress,
        |stems, first, last| {
            let audio = [source, target]
                .map(|track| mix_assistant::window(stems.get(track).map_or(&[], Vec::as_slice), first, last));
            let len = (audio[0].len().min(audio[1].len())) & !1;
            analysis.feed(&audio[0][..len], &audio[1][..len])?;
            for (excerpt, samples) in excerpt.iter_mut().zip(audio) {
                excerpt.extend_from_slice(&samples[..len.min(limit - excerpt.len())]);
            }
            Ok(())
        },
    )?;
    let tracks = Tracks { report: analysis.finish(), excerpt, rate };
    Ok(Rendered { master, tracks: Some(tracks) })
}
