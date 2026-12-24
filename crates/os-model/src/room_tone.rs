// Copyright (C) 2026 ArtCraft Team and the SoundCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

// SoundCraft 4d1055b5b12f2ccbf3a59d27b3394f2c2350ae79, engine/src/cmd/room_tone.rs
// Adapted to AQUILA playlist ticks and millisecond source windows without engine state.

use crate::{ChannelKind, Clip, ClipSource, Project};
use std::ops::Range;

const MAX_CLIPS: usize = 20_000;

#[derive(Clone, Copy, Debug)]
pub struct FillOptions {
    pub overlap_ms: f64,
    pub edge_ms: f64,
    pub min_gap_ms: f64,
    /// When targeting another mixer insert, supply a copy of the tone channel
    /// already routed there. None keeps the original insert, regardless of row.
    pub tile_source: Option<ClipSource>,
}

impl Default for FillOptions {
    fn default() -> Self {
        Self { overlap_ms: 10., edge_ms: 2., min_gap_ms: 0., tile_source: None }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillError {
    InvalidRange,
    InvalidTiming,
    InvalidTone,
    TooManyClips,
    NoGap,
}

/// Plan fresh playlist clips for the active arrangement, leaving ID assignment to the caller.
/// Pass the live base tempo. Playlist refitting uses that clock even on a tempo track,
/// so any differing speed inside the requested range needs rendered audio (InvalidTiming).
/// Supply a normal-speed audio clip already trimmed to the recorded selection. The caller
/// checks the decoded file. Source windows and fades use milliseconds.
pub fn fill_gaps(
    project: &Project,
    tone: &Clip,
    clips: &[Clip],
    track: u16,
    range: Range<u32>,
    tempo: f64,
    options: FillOptions,
) -> Result<Vec<Clip>, FillError> {
    if range.is_empty() {
        return Err(FillError::InvalidRange);
    }
    let ms_per_tick = 60_000. / (project.tick_tempo(tempo) * f64::from(project.ppq));
    if !ms_per_tick.is_finite()
        || ms_per_tick <= 0.
        || ![options.overlap_ms, options.edge_ms, options.min_gap_ms].iter().all(|v| v.is_finite() && *v >= 0.)
    {
        return Err(FillError::InvalidTiming);
    }
    if let Some(arrangement) = project.arrangement().filter(|a| !a.timeline.tempo.is_empty()) {
        let map = project.tempo_map(tempo);
        // BPM is linear on each segment. Check both ends, including the left
        // limit before a possible discontinuity at the next point.
        let mut start = range.start;
        for stop in arrangement.timeline.tempo.iter().map(|p| p.tick)
            .filter(|&tick| tick > range.start && tick < range.end)
            .chain(std::iter::once(range.end))
        {
            if stop <= start {
                continue;
            }
            if map.bpm(f64::from(start)) != tempo || map.bpm(f64::from(stop) - 0.5) != tempo {
                return Err(FillError::InvalidTiming);
            }
            start = stop;
        }
    }
    let duration = f64::from(tone.length) * ms_per_tick;
    let (offset, end) = tone.window.unwrap_or((0., duration));
    let source = options.tile_source.unwrap_or(tone.source);
    let ClipSource::Channel(target) = source else {
        return Err(FillError::InvalidTone);
    };
    if !crate::crossfade::is_audio(&project.channels, tone)
        || !project.channel(target).is_some_and(|ch| ch.kind.is_sampler())
        || !offset.is_finite()
        || offset < 0.
        || !end.is_finite()
        || !duration.is_finite()
        || duration < 100.
        || end - offset < 100.
    {
        return Err(FillError::InvalidTone);
    }
    let length = tone.length.min(((end - offset) / ms_per_tick).floor() as u32);
    if length == 0 {
        return Err(FillError::InvalidTone);
    }
    let overlap = ((options.overlap_ms / ms_per_tick).round() as u32).min(length / 2);
    // Use explicit fades: automatic crossfades negate the partner's tension,
    // which would halve the power of uncorrelated room noise at the midpoint.
    let tension = crate::crossfade::tension_for_mid(std::f64::consts::FRAC_1_SQRT_2) as f32;
    let mut occupied: Vec<_> = clips
        .iter()
        .filter(|c| {
            c.track == track
                && !matches!(c.source, ClipSource::Channel(id)
                    if project.channel(id).is_some_and(|ch| ch.kind == ChannelKind::Automation))
                && c.length > 0
                && c.position < range.end
                && c.position.saturating_add(c.length) > range.start
        })
        .map(|c| c.position..c.position.saturating_add(c.length))
        .collect();
    occupied.sort_unstable_by_key(|r| r.start);
    let mut cursor = range.start;
    let mut result = Vec::new();
    for span in occupied.into_iter().chain(std::iter::once(range.end..range.end)) {
        let gap = cursor..span.start;
        cursor = cursor.max(span.end);
        if gap.is_empty() || f64::from(gap.end - gap.start) * ms_per_tick < options.min_gap_ms {
            continue;
        }
        let step = length - overlap;
        let count = 1 + (gap.end - gap.start).saturating_sub(length).div_ceil(step);
        if count as usize > MAX_CLIPS - result.len() {
            return Err(FillError::TooManyClips);
        }
        for index in 0..count {
            let at = gap.start + index * step;
            let size = length.min(gap.end - at);
            let ms = f64::from(size) * ms_per_tick;
            let cross = f64::from(overlap) * ms_per_tick;
            let fade_in = if index == 0 { options.edge_ms.min(ms / 2.) } else { cross };
            let fade_out = if index + 1 == count { options.edge_ms.min(ms - fade_in) } else { cross };
            let mut clip = Clip::new(at, size, track, source);
            clip.window = Some((offset, (offset + ms).min(end)));
            clip.set_gain(tone.gain());
            clip.set_fade_in(Some((fade_in as f32, if index == 0 { 0. } else { tension })));
            clip.set_fade_out(Some((fade_out as f32, if index + 1 == count { 0. } else { tension })));
            result.push(clip);
        }
    }
    if result.is_empty() {
        return Err(FillError::NoGap);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::Channel;

    fn channel(index: u16, kind: ChannelKind) -> Channel {
        Channel {
            id: crate::Id::NONE,
            index,
            kind,
            name: None,
            plugin: None,
            plugin_state: None,
            midi_out_cc_map: None,
            color: None,
            enabled: true,
            volume: 0.78125,
            pan: 0.0,
            pitch_cents: 0,
            mixer_track: 0,
            sample_path: None,
            layer_children: vec![],
            envelopes: Default::default(),
            rack: Default::default(),
            misc: Default::default(),
            sound: Default::default(),
            lemon_icon: None,
        }
    }

    fn project() -> Project {
        Project {
            channels: vec![channel(1, ChannelKind::AudioClip), channel(2, ChannelKind::Automation)],
            ppq: 500,
            ..Default::default()
        }
    }

    #[test]
    fn automation_leaves_the_gap_open_and_solid_audio_reports_no_gap() {
        let clip = |index| Clip::new(0, 100, 2, ClipSource::Channel(index));
        let fill = |index| fill_gaps(&project(), &tone(), &[clip(index)], 2, 0..100, 120., Default::default());
        assert_eq!(fill(2).unwrap()[0].length, 100);
        assert_eq!(fill(1), Err(FillError::NoGap));
    }

    fn tone() -> Clip {
        let mut clip = Clip::new(0, 1000, 0, ClipSource::Channel(1));
        clip.window = Some((500., 1500.));
        clip.set_gain(0.5);
        clip
    }

    #[test]
    fn routed_copy_leaves_original_channel_untouched() {
        let mut p = project();
        let mut copy = channel(3, ChannelKind::AudioClip);
        copy.mixer_track = 5;
        p.channels.push(copy);
        let source = tone();
        let fill = |target| {
            let options = FillOptions { tile_source: Some(target), ..Default::default() };
            fill_gaps(&p, &source, &[], 2, 0..2000, 120., options)
        };
        let clips = fill(ClipSource::Channel(3)).unwrap();
        assert!(clips.iter().all(|c| c.source == ClipSource::Channel(3)));
        assert_eq!(source.source, ClipSource::Channel(1));
        assert_eq!(p.channel(1).unwrap().mixer_track, 0);
        assert_eq!(fill(ClipSource::Channel(2)), Err(FillError::InvalidTone));
        assert_eq!(fill(ClipSource::Channel(99)), Err(FillError::InvalidTone));
    }

    #[test]
    fn trims_last_tile_and_matches_overlap() {
        let clips = fill_gaps(&project(), &tone(), &[], 2, 0..2000, 120., Default::default()).unwrap();
        assert_eq!(
            clips.iter().map(|c| (c.position, c.length)).collect::<Vec<_>>(),
            [(0, 1000), (990, 1000), (1980, 20)]
        );
        assert_eq!(clips[2].window, Some((500., 520.)));
        assert_eq!(clips[0].fade_in().unwrap().0, 2.);
        assert_eq!(clips[2].fade_out().unwrap().0, 2.);
        assert_eq!(clips[0].fade_in_tension(), 0.);
        assert_eq!(clips[2].fade_out_tension(), 0.);
        for pair in clips.windows(2) {
            let a = crate::fade_curve(0.5, f64::from(pair[0].fade_out_tension()));
            let b = crate::fade_curve(0.5, f64::from(pair[1].fade_in_tension()));
            assert!((a * a + b * b - 1.).abs() < 1e-6);
            assert_eq!(pair[0].fade_out().unwrap().0, 10.);
            assert_eq!(pair[1].fade_in().unwrap().0, 10.);
        }
        assert!(clips.iter().all(|c| c.track == 2 && c.gain() == 0.5));
    }

    #[test]
    fn merges_overlaps_and_skips_short_gaps() {
        let occupied = |start, len| Clip::new(start, len, 2, ClipSource::Pattern(1));
        let input = [occupied(30, 10), occupied(0, 20), occupied(15, 10), tone(), occupied(43, 1), occupied(26, 0)];
        let options = FillOptions { min_gap_ms: 4., ..Default::default() };
        let result = fill_gaps(&project(), &tone(), &input, 2, 5..50, 120., options).unwrap();
        assert_eq!(result.iter().map(|c| (c.position, c.length)).collect::<Vec<_>>(), [(25, 5), (44, 6)]);
    }

    #[test]
    fn only_the_live_base_tempo_survives_playlist_refitting() {
        use crate::{Arrangement, timeline::TempoPoint};
        let mut p = Project {
            tempo: Some(130.),
            ppq: 96,
            arrangements: vec![Arrangement::default()],
            ..project()
        };
        let fill = |p: &Project, range| fill_gaps(p, &tone(), &[], 2, range, 120., Default::default());
        let points = vec![
            TempoPoint { tick: 192, bpm: 150., ramp: false, ramp_end: None },
            TempoPoint { tick: 384, bpm: 120., ramp: false, ramp_end: None },
            TempoPoint { tick: 500, bpm: 120., ramp: true, ramp_end: Some(60.) },
            TempoPoint { tick: 600, bpm: 120., ramp: false, ramp_end: None },
        ];
        p.arrangements[0].timeline.tempo = points;
        assert_eq!(fill(&p, 0..192).unwrap()[0].window, Some((500., 1500.)));
        assert_eq!(fill(&p, 192..384), Err(FillError::InvalidTiming));
        assert_eq!(fill(&p, 0..480), Err(FillError::InvalidTiming));
        assert_eq!(fill(&p, 490..610), Err(FillError::InvalidTiming));
        assert!(fill(&p, 600..700).is_ok());
    }

    #[test]
    fn bounds_fades_and_rejects_excessive_or_invalid_fills() {
        let fill = |clip: &Clip, end, tempo| fill_gaps(&project(), clip, &[], 1, 0..end, tempo, Default::default());
        let tiny = fill(&tone(), 1, 240.).unwrap();
        assert_eq!(tiny[0].fade_in().unwrap().0, 0.25);
        assert_eq!(tiny[0].fade_out().unwrap().0, 0.25);
        assert!(fill(&tone(), u32::MAX, 120.).is_err());
        assert!(fill(&tone(), 10, f64::NAN).is_err());
        assert!(fill(&tone(), 0, 120.).is_err());
        let mut short = tone();
        short.window = Some((0., 99.));
        assert!(fill(&short, 100, 120.).is_err());
        assert!(fill(&Clip::new(0, 1000, 1, ClipSource::Pattern(1)), 100, 120.).is_err());
    }
}
