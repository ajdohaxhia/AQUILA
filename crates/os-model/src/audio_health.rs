// Copyright (C) 2026 ArtCraft Team and the SoundCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

// Origin: SoundCraft 4d1055b5b12f2ccbf3a59d27b3394f2c2350ae79, engine/src/cmd/health.rs
// Adapted to AQUILA arrangements, tick timing and caller-supplied audio metadata.

//! Read-only checks on loaded audio, including muted clips and alternate arrangements.
use crate::{ChannelKind, Clip, ClipSource, Project};

/// Measured lengths of the decoded channels, in frames per channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioInfo {
    pub sample_rate: u32,
    pub channel_frames: Vec<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Issue {
    MissingAudio,
    EmptyAudio,
    UnevenChannels,
    SourceBounds,
    InvalidClip,
}

#[derive(Debug, PartialEq)]
pub struct ClipReport<'a> {
    pub arrangement_index: usize,
    pub clip: &'a Clip,
    pub issues: Vec<Issue>,
}

/// Pass the live tempo from the editor, including unsaved edits. Playback
/// resamples media at its native rate. Source windows remain in milliseconds.
/// The lookup returns None for unavailable media. Only clips with issues are returned.
pub fn audio_health(project: &Project, tempo: f64, lookup: impl Fn(u16) -> Option<AudioInfo>) -> Vec<ClipReport<'_>> {
    let mut reports = Vec::new();
    for (arrangement_index, arrangement) in project.arrangements.iter().enumerate() {
        let map = crate::timeline::TempoMap::new(project.ppq, project.bar().1, tempo, &arrangement.timeline.tempo);
        for clip in &arrangement.clips {
            let ClipSource::Channel(index) = clip.source else { continue };
            let issues = match project.channel(index) {
                None => vec![Issue::MissingAudio],
                Some(channel) if channel.kind == ChannelKind::AudioClip => {
                    let start = f64::from(clip.position);
                    let duration = map.seconds(start + f64::from(clip.length)) - map.seconds(start);
                    check_clip(clip, lookup(index), duration, project.tick_tempo(tempo))
                }
                Some(_) => continue,
            };
            if !issues.is_empty() {
                reports.push(ClipReport { arrangement_index, clip, issues });
            }
        }
    }
    reports
}

fn check_clip(clip: &Clip, audio: Option<AudioInfo>, duration: f64, bpm: f64) -> Vec<Issue> {
    let Some(audio) = audio else { return vec![Issue::MissingAudio] };
    let mut issues = Vec::new();
    let frames = audio.channel_frames.iter().copied().min().unwrap_or(0);
    if audio.channel_frames.iter().any(|&length| length != frames) {
        issues.push(Issue::UnevenChannels);
    }
    if frames == 0 || audio.sample_rate == 0 {
        issues.push(Issue::EmptyAudio);
        return issues;
    }
    let rate = f64::from(audio.sample_rate);
    let (offset, end) = clip.window.unwrap_or((0., 0.));
    if clip.length == 0
        || duration <= 0.
        || !duration.is_finite()
        || !bpm.is_finite()
        || bpm <= 0.
        || !offset.is_finite()
        || !end.is_finite()
        || clip.window.is_some() && end <= offset
    {
        issues.push(Issue::InvalidClip);
    } else {
        // playlist::fit_clips rounds both ends independently. A trimmed end
        // can overshoot by a tick. A full clip always stops at the file end.
        // Source milliseconds per fitted tick already include pitch and stretch.
        let slack_ms = ((end - offset) / f64::from(clip.length)).max(10.);
        if offset < 0. || offset * rate / 1000. >= frames as f64 || end > frames as f64 * 1000. / rate + slack_ms {
            issues.push(Issue::SourceBounds);
        }
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Arrangement;

    fn media(lengths: &[usize]) -> AudioInfo {
        AudioInfo { sample_rate: 1000, channel_frames: lengths.to_vec() }
    }

    #[test]
    fn missing_channels_across_arrangements_skip_patterns() {
        let project = Project {
            arrangements: vec![
                Arrangement::default(),
                Arrangement {
                    clips: vec![
                        Clip::new(0, 96, 0, ClipSource::Pattern(1)),
                        Clip::new(0, 96, 2, ClipSource::Channel(42)),
                    ],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let report = audio_health(&project, 174., |_| panic!("no channel to load"));
        assert_eq!(report.len(), 1);
        assert_eq!(report[0].arrangement_index, 1);
        assert_eq!(report[0].clip.track, 2);
        assert_eq!(report[0].issues, [Issue::MissingAudio]);
    }

    #[test]
    fn distinguishes_missing_empty_and_mismatched_media() {
        let check = |info| {
            let clip = Clip::new(0, 96, 0, ClipSource::Channel(1));
            check_clip(&clip, info, 0.5, 120.)
        };
        assert!(check(Some(AudioInfo { sample_rate: 44100, channel_frames: vec![22050] })).is_empty());
        assert_eq!(check(Some(AudioInfo { sample_rate: 0, channel_frames: vec![22050] })), [Issue::EmptyAudio]);
        assert_eq!(check(None), [Issue::MissingAudio]);
        assert_eq!(check(Some(media(&[]))), [Issue::EmptyAudio]);
        assert_eq!(check(Some(media(&[0, 1]))), [Issue::UnevenChannels, Issue::EmptyAudio]);
    }

    #[test]
    fn rounded_import_and_left_trim_fit_the_file() {
        let duration = 257. * 60. / (130. * 96.);
        let audio = AudioInfo { sample_rate: 48000, channel_frames: vec![59232] };
        let mut clip = Clip::new(0, 257, 1, ClipSource::Channel(1));
        let check = |c: &Clip| check_clip(c, Some(audio.clone()), duration, 130.);
        assert!(check(&clip).is_empty());
        clip.window = Some((0.3, duration * 1000.));
        assert!(check(&clip).is_empty());
        clip.window = Some((20., duration * 1000. + 20.));
        assert_eq!(check(&clip), [Issue::SourceBounds]);
    }

    #[test]
    fn unsaved_tempo_change_keeps_full_recording_valid() {
        let clip = Clip::new(0, 2784, 1, ClipSource::Channel(1));
        assert!(check_clip(&clip, Some(media(&[10000])), 10., 174.).is_empty());
    }

    #[test]
    fn pitch_changes_playback_length_not_source_window() {
        let mut clip = Clip::new(0, 934, 1, ClipSource::Channel(1));
        let check = |c: &Clip| check_clip(c, Some(media(&[4000])), 4.49, 130.);
        assert!(check(&clip).is_empty());
        clip.window = Some((0., 5000.));
        assert_eq!(check_clip(&clip, Some(media(&[4000])), 2.5, 130.), [Issue::SourceBounds]);
    }

    #[test]
    fn shortest_channel_limits_playback_with_offset_and_stretch() {
        let clip = Clip { window: Some((100., 350.)), ..Clip::new(0, 96, 1, ClipSource::Channel(1)) };
        let check = |frames| check_clip(&clip, Some(media(&[500, frames])), 0.5, 120.);
        assert_eq!(check(350), [Issue::UnevenChannels]);
        assert_eq!(check(340), [Issue::UnevenChannels]);
        assert_eq!(check(339), [Issue::UnevenChannels, Issue::SourceBounds]);
        assert!(check(500).is_empty());
    }

    #[test]
    fn source_bounds_allow_a_minimum_tolerance_of_ten_ms() {
        let clip = Clip { window: Some((0., 359.)), ..Clip::new(0, 96, 1, ClipSource::Channel(1)) };
        let check = |frames| check_clip(&clip, Some(media(&[frames])), 0.5, 120.);
        assert!(check(360).is_empty());
        assert!(check(349).is_empty());
        assert_eq!(check(348), [Issue::SourceBounds]);
    }
}
