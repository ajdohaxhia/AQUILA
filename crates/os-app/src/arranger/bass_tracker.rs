// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use os_model::Note;
use std::path::PathBuf;

pub(super) struct Source {
    pub path: PathBuf,
    pub source_from: f64,
    pub source_to: f64,
    pub start: f64,
    pub stretch: f64,
}

pub(super) fn transcribe(
    sources: Vec<Source>,
    map: os_model::timeline::TempoMap,
    from: u32,
    to: u32,
) -> Result<Pattern, String> {
    let mut notes = Vec::new();
    for source in sources {
        if std::fs::metadata(&source.path)
            .map_err(|e| e.to_string())?
            .len()
            > 256 * 1024 * 1024
        {
            return Err("Choose a shorter audio file (up to 256 MiB).".into());
        }
        let sample = os_engine::sample::load_shared(&source.path).map_err(|e| e.to_string())?;
        let rate = sample.rate as usize;
        let begin = ((source.source_from * rate as f64) as usize).min(sample.frames());
        let end = ((source.source_to * rate as f64) as usize)
            .min(sample.frames())
            .min(begin.saturating_add(rate * 120));
        if end <= begin || rate < 3000 {
            continue;
        }
        let block = (rate / 6000).max(1);
        let down_rate = rate as f64 / block as f64;
        let audio: Vec<_> = sample.left[begin..end]
            .chunks(block)
            .zip(sample.right[begin..end].chunks(block))
            .map(|(l, r)| {
                l.iter()
                    .zip(r)
                    .map(|(&l, &r)| f64::from(l + r) * 0.5)
                    .sum::<f64>()
                    / l.len() as f64
            })
            .collect();
        let hop = (down_rate * 0.010).round() as usize;
        let window = (down_rate * 0.039).round() as usize;
        let span = window + (down_rate / 30.).ceil() as usize;
        let peak = audio.iter().fold(0.0f64, |peak, s| peak.max(s.abs()));
        let gate = (peak * 0.035).max(0.0015);
        let frames: Vec<_> = (0..audio.len().saturating_sub(window))
            .step_by(hop)
            .map(|i| {
                let (hz, confidence) = ml_utility_core::tuner::estimate_window(
                    &audio[i..(i + span).min(audio.len())],
                    window,
                    down_rate,
                    gate,
                );
                let pitch = (69. + 12. * (hz / 440.).log2()).round() as u16;
                (confidence >= 0.64 && (23..=72).contains(&pitch)).then_some(pitch)
            })
            .collect();
        let tick = |frame: usize| {
            let time = (frame * hop + window / 2) as f64 / down_rate;
            let tick = map.tick(source.start + time * source.stretch).round() as u32;
            tick.clamp(from, to) - from
        };
        let mut i = 0;
        while i < frames.len() {
            let start = i;
            let pitch = frames[i];
            i += 1;
            while i < frames.len()
                && (frames[i] == pitch || (i + 1 < frames.len() && frames[i + 1] == pitch))
            {
                i += 1;
            }
            if let Some(key) = pitch.filter(|_| i - start >= 5) {
                let position = tick(start);
                let end = tick(i);
                if end > position {
                    let first_frame = (start * hop).min(audio.len());
                    let last_frame = ((i + 1) * hop).min(audio.len());
                    let level = audio[first_frame..last_frame]
                        .iter()
                        .fold(0.0f64, |v, s| v.max(s.abs()));
                    let velocity = (73. + 43. * (level / peak.max(gate)).min(1.).sqrt()) as u8;
                    notes.push(Note {
                        key,
                        velocity,
                        length: end - position,
                        ..Note::step(0, position)
                    });
                }
            }
        }
    }
    if notes.is_empty() {
        return Err("No stable bass notes found. Try a clean, single-note recording.".into());
    }
    notes.sort_by_key(|n| n.position);
    notes.dedup_by_key(|n| (n.position, n.key));
    for i in 1..notes.len() {
        let distance = notes[i].position - notes[i - 1].position;
        if distance > 0 {
            notes[i - 1].length = notes[i - 1].length.min(distance);
        }
    }
    Ok(Pattern {
        notes,
        length: Some(to - from),
        ..Default::default()
    })
}
