// Copyright (C) 2026 ArtCraft Team and the SoundCraft contributors
// SPDX-License-Identifier: MIT
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

// Source: SoundCraft 4d1055b5b12f2ccbf3a59d27b3394f2c2350ae79
// Converted interchange edits to AQUILA clips using the destination tempo map.
pub mod vendor;
pub mod embedded;

mod reader;
pub use reader::*;
use os_model::{Clip, ClipSource, Project};

#[derive(Debug)]
pub struct ImportError(pub String);
#[derive(Debug, Clone, Copy)]
pub struct Rational(pub i64, pub i64);
#[derive(Debug)]
pub enum MediaIdentity {
    Mxf {
        file_package_umid: [u8; 32],
        aaf_source_slot: Option<u32>,
        mxf_track_id: Option<u32>,
        material_package_umid: Option<[u8; 32]>,
    },
}
#[derive(Debug)]
pub struct Plan {
    pub schema_version: u32,
    pub name: String,
    pub sample_rate: u32,
    pub timecode_start: Rational,
    pub frame_rate: Option<TimecodeRate>,
    pub sources: Vec<Media>,
    pub tracks: Vec<ImportTrack>,
    pub warnings: Vec<String>,
}
#[derive(Debug)]
pub struct TimecodeRate {
    pub rate: Rational,
    pub drop: bool,
}
#[derive(Debug)]
pub struct Media {
    /// The file package and source slot of an MXF recording, which is linked and may be offline.
    /// `path` is then only where to look first, and may be empty.
    pub file_reference: Option<MediaIdentity>,
    pub key: String,
    pub name: String,
    pub path: String,
    pub channels: u16,
    pub frames: u64,
    pub sample_rate: u32,
}
#[derive(Debug)]
pub struct ImportTrack {
    pub name: String,
    pub channels: u16,
    pub clips: Vec<ImportClip>,
}
#[derive(Debug)]
pub struct ImportClip {
    pub name: String,
    pub source: String,
    pub start: Rational,
    pub end: Rational,
    pub offset: Rational,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn maps_endpoints_and_source_window() {
        let project = Project { ppq: 96, tempo: Some(120.), ..Default::default() };
        let edit = ImportClip {
            name: "cut".into(),
            source: "A".into(),
            start: Rational(1, 2),
            end: Rational(3, 2),
            offset: Rational(1, 4),
        };
        let media = Media {
            file_reference: None,
            key: "A".into(),
            name: "voice".into(),
            path: "voice.wav".into(),
            channels: 1,
            frames: 60000,
            sample_rate: 48000,
        };
        let mut plan = Plan {
            schema_version: 1,
            name: "session".into(),
            sample_rate: 48000,
            timecode_start: Rational(0, 1),
            frame_rate: None,
            sources: vec![media],
            tracks: vec![ImportTrack { name: "voice".into(), channels: 1, clips: vec![edit] }],
            warnings: vec![],
        };
        let clips = plan.placements(&project, 120., 3, 7).unwrap();
        assert_eq!(
            (clips[0].position, clips[0].length, clips[0].track, clips[0].source, clips[0].window),
            (96, 192, 3, ClipSource::Channel(7), Some((250., 1250.)))
        );
        assert_eq!(plan.placements(&project, 100., 3, 7).unwrap()[0].position, 80);
        plan.tracks[0].clips[0].start = Rational(501, 1000);
        let shifted = plan.placements(&project, 120., 0, 0).unwrap();
        assert_eq!(shifted[0].window, Some((249., 1249.)));
        plan.tracks[0].clips[0].end = Rational(502, 1000);
        let short = &plan.placements(&project, 120., 0, 0).unwrap()[0];
        assert_eq!((short.position, short.length, short.window), (96, 1, Some((250., 251.))));
        plan.tracks[0].clips[0].end = Rational(501, 1000);
        assert!(plan.placements(&project, 120., 0, 0).is_err());
        assert!(Plan { sources: vec![], ..plan }.placements(&project, 120., 0, 0).is_err());
    }

    #[test]
    fn negative_window_start_stays_on_nearest_tick() {
        let project = Project { ppq: 96, tempo: Some(120.), ..Default::default() };
        let media = Media {
            file_reference: None,
            key: "A".into(),
            name: "voice".into(),
            path: "voice.wav".into(),
            channels: 1,
            frames: 48000,
            sample_rate: 48000,
        };
        // 0.5005 s rounds down to tick 96 (0.5 s), so the source position would be -0.5 ms.
        let edit = ImportClip {
            name: "cut".into(),
            source: "A".into(),
            start: Rational(1001, 2000),
            end: Rational(1, 1),
            offset: Rational(0, 1),
        };
        let plan = Plan {
            schema_version: 1,
            name: "session".into(),
            sample_rate: 48000,
            timecode_start: Rational(0, 1),
            frame_rate: None,
            sources: vec![media],
            tracks: vec![ImportTrack { name: "voice".into(), channels: 1, clips: vec![edit] }],
            warnings: vec![],
        };
        let clips = plan.placements(&project, 120., 0, 0).unwrap();
        assert_eq!((clips[0].position, clips[0].length, clips[0].window), (96, 96, Some((0., 500.))));
    }

    #[test]
    fn final_slice_shorter_than_a_tick_keeps_its_original_window() {
        let project = Project { ppq: 96, tempo: Some(120.), ..Default::default() };
        let media = Media {
            file_reference: None,
            key: "A".into(),
            name: "voice".into(),
            path: "voice.wav".into(),
            channels: 1,
            frames: 48000,
            sample_rate: 48000,
        };
        let edit = ImportClip {
            name: "tail".into(),
            source: "A".into(),
            start: Rational(499, 500),
            end: Rational(1, 1),
            offset: Rational(0, 1),
        };
        let plan = Plan {
            schema_version: 1,
            name: "session".into(),
            sample_rate: 48000,
            timecode_start: Rational(0, 1),
            frame_rate: None,
            sources: vec![media],
            tracks: vec![ImportTrack { name: "voice".into(), channels: 1, clips: vec![edit] }],
            warnings: vec![],
        };
        let clips = plan.placements(&project, 120., 0, 0).unwrap();
        // Ends exactly at the file end; both ends round to tick 192.
        let (from, to) = clips[0].window.unwrap();
        assert_eq!((clips[0].position, clips[0].length), (192, 1));
        assert!((from - 0.).abs() < 1e-9 && (to - 2.).abs() < 1e-9, "window {from}..{to}");
        // Beyond the file still fails.
        let mut bad = plan;
        bad.tracks[0].clips[0].end = Rational(1001, 1000);
        bad.tracks[0].clips[0].offset = Rational(999, 1000);
        assert!(bad.placements(&project, 120., 0, 0).is_err());
    }
}

impl Rational {
    fn seconds(self) -> Result<f64, ImportError> {
        if self.0 < 0 || self.1 <= 0 {
            return Err(ImportError("Invalid AAF edit time".into()));
        }
        Ok(self.0 as f64 / self.1 as f64)
    }
}

impl Plan {
    /// Reserve one consecutive audio channel per source in source order and one
    /// playlist row per track. The host resolves media and assigns stable IDs.
    /// Edits are relative to the composition start. Keep timecode as metadata.
    pub fn placements(
        &self,
        project: &Project,
        tempo: f64,
        first_track: u16,
        first_channel: u16,
    ) -> Result<Vec<Clip>, ImportError> {
        if project.ppq == 0 || !tempo.is_finite() || tempo <= 0. {
            return Err(ImportError("Invalid project clock".into()));
        }
        let map = project.tempo_map(tempo);
        let tick = |s: f64| {
            let value = map.tick(s).round();
            if !(0.0..=u32::MAX as f64).contains(&value) {
                return Err(ImportError("Edit outside playlist".into()));
            }
            Ok(value as u32)
        };
        let index = |base: u16, i: usize| base.checked_add(u16::try_from(i).ok()?);
        let mut sources = std::collections::HashMap::new();
        for (i, media) in self.sources.iter().enumerate() {
            let channel = index(first_channel, i).ok_or_else(|| ImportError("Too many sources".into()))?;
            if sources.insert(&media.key, (channel, media)).is_some() {
                return Err(ImportError("Duplicate media key".into()));
            }
        }
        let mut clips = Vec::new();
        for (i, track) in self.tracks.iter().enumerate() {
            let row = index(first_track, i).ok_or_else(|| ImportError("Too many tracks".into()))?;
            for edit in &track.clips {
                let &(channel, media) =
                    sources.get(&edit.source).ok_or_else(|| ImportError("Unknown source".into()))?;
                let start = edit.start.seconds()?;
                let end = edit.end.seconds()?;
                let offset = edit.offset.seconds()?;
                let limit = offset + (end - start);
                if end <= start
                    || media.sample_rate == 0
                    || (limit * media.sample_rate as f64).round() > media.frames as f64
                {
                    return Err(ImportError(format!("Invalid edit duration: {}", edit.name)));
                }
                // Stay on the nearest tick even when the window would start before
                // the source: the window is clamped, the clip does not move.
                let position = tick(start)?;
                let earliest = position.checked_add(1).ok_or_else(|| ImportError("Edit outside playlist".into()))?;
                let rounded_finish = tick(end)?;
                let finish = rounded_finish.max(earliest);
                let file_end = media.frames as f64 / media.sample_rate as f64;
                let (from, to) = if rounded_finish <= position {
                    // A cut shorter than one tick keeps its own source window.
                    (offset, limit)
                } else {
                    // Keep source and timeline clocks aligned at both rounded cuts.
                    let origin = offset - start;
                    let from = (origin + map.seconds(f64::from(position))).max(0.);
                    let to = (from + map.seconds(f64::from(finish)) - map.seconds(f64::from(position))).min(file_end);
                    if to <= from {
                        return Err(ImportError("Empty source window".into()));
                    }
                    (from, to)
                };
                let clip = Clip::new(position, finish - position, row, ClipSource::Channel(channel));
                clips.push(Clip {
                    name: Some(edit.name.as_str().into()),
                    window: Some((from * 1000., to * 1000.)),
                    ..clip
                });
            }
        }
        clips.sort_by_key(|clip| clip.position);
        Ok(clips)
    }
}
