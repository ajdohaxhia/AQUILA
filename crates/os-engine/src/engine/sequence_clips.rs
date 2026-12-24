// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Run a hosted step sequencer only inside its editable Playlist clips.
use super::{PlayMode, TransportInfo, clip_audible};
use os_model::{ClipSource, ControlPoint, Project};
#[derive(Default)]
pub(super) struct Schedule(Vec<Option<Vec<(u32, u32, f64, f64)>>>);
impl Schedule {
    pub fn new(project: &Project, mode: PlayMode) -> Self {
        let Some(arr) = project
            .arrangement()
            .filter(|a| mode == PlayMode::Song && !a.timeline.sequence_channels.is_empty())
        else {
            return Self::default();
        };
        let mut channels = Vec::new();
        for channel in &project.channels {
            if !arr.timeline.sequence_channels.contains(&channel.index) {
                channels.push(None);
                continue;
            }
            let mut spans = vec![];
            for clip in arr.clips.iter().filter(|c| clip_audible(project, c)) {
                let ClipSource::Pattern(number) = clip.source else {
                    continue;
                };
                if project.pattern(number).is_some_and(|p| {
                    p.controls.iter().any(|v| {
                        v.kind
                            == (u32::from(channel.index) << 16
                                | u32::from(ControlPoint::SEQUENCE_GATE))
                    })
                }) {
                    spans.push((
                        clip.position,
                        clip.end(),
                        clip.window.map_or(0., |w| w.0),
                        clip.pattern_rate(),
                    ));
                }
            }
            spans.sort_by_key(|v| v.0);
            channels.push(Some(spans));
        }
        Self(channels)
    }
    pub fn transport(&self, row: usize, song: &TransportInfo, ppq: u16) -> Option<TransportInfo> {
        let clips = self.0.get(row)?.as_ref()?;
        let ppq = f64::from(ppq.max(1));
        let tick = song.beats * ppq;
        let rounded = tick.round().clamp(0., u32::MAX as f64) as u32;
        let active = clips[..clips.partition_point(|c| c.0 <= rounded)]
            .iter()
            .rev()
            .find(|c| rounded < c.1);
        let Some((start, _, offset, rate)) = active else {
            return Some(TransportInfo {
                playing: false,
                ..*song
            });
        };
        let beats = ((tick - f64::from(*start)).max(0.) * rate + offset) / ppq;
        let bar_len = f64::from(song.numerator.max(1)) * 4. / f64::from(song.denominator.max(1));
        let bar = (beats / bar_len).floor();
        Some(TransportInfo {
            beats,
            tempo: song.tempo * rate,
            bar: bar as i32,
            bar_start: bar * bar_len,
            ..*song
        })
    }
}
