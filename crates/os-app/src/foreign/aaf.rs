// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Opens an AAF session, the way film and post-production programs hand over their audio: one row per track, each clip
//! at its own time and with its handles. Linked recordings are looked for where the file says and then beside it;
//! recordings kept inside the file are written to a folder next to it.

use super::{Result, Session};
use os_aaf::{read_aaf, read_turnover_from, wav_info, AafOptions, MediaError, MediaInfo, MediaResolver, Plan};
use os_model::{ChannelKind, ClipSource};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};

/// Folders beside the AAF where its recordings usually are.
const FOLDERS: [&str; 5] = ["", "Audio Files", "Media", "Audio", "WAV"];

struct Beside<'a>(&'a Path);

impl MediaResolver for Beside<'_> {
    fn resolve(&mut self, locator: &Path) -> std::result::Result<MediaInfo, MediaError> {
        let name = locator.file_name().ok_or_else(|| MediaError::Invalid("a recording without a name".into()))?;
        let candidates = std::iter::once(locator.to_path_buf()).chain(FOLDERS.iter().map(|folder| self.0.join(folder).join(name)));
        let Some(path) = candidates.into_iter().find(|path| path.is_file()) else {
            // Where it would be: its cuts wait for it there, and Find samples looks for its name.
            return Err(MediaError::Missing(self.0.join(name).to_string_lossy().into_owned()));
        };
        let file = File::open(&path).map_err(|e| MediaError::Invalid(e.to_string()))?;
        let info = wav_info(BufReader::new(file)).map_err(MediaError::Invalid)?;
        let relinked_from = (path != locator).then(|| locator.to_string_lossy().into_owned());
        Ok(MediaInfo {
            path: path.to_string_lossy().into_owned(), relinked_from,
            channels: info.channels, frames: info.frames, sample_rate: info.sample_rate,
        })
    }
}

fn plan(path: &Path, folder: &Path, name: &str) -> Result<Plan> {
    let options = AafOptions { composition: None, base_dir: folder, default_name: name };
    let open = || File::open(path).map(BufReader::new).map_err(|e| e.to_string());
    let audio = folder.join(format!("{name} audio"));
    let made = std::fs::create_dir(&audio).is_ok();
    let inside = if audio.is_dir() { os_aaf::embedded::read_embedded_from(open()?, &options, &audio) } else { Ok(None) };
    if !matches!(inside, Ok(Some(_))) && made {
        // Only ever removes the empty folder made above.
        let _ = std::fs::remove_dir(&audio);
    }
    if let Ok(Some(plan)) = inside {
        return Ok(plan);
    }
    let linked = read_turnover_from(open()?, &options, &mut Beside(folder));
    match linked {
        Ok(plan) => Ok(plan),
        Err(first) => read_aaf(open()?, &options, &mut Beside(folder)).map_err(|_| match inside {
            Err(why) => why.0,
            Ok(_) => first.0,
        }),
    }
}

pub(super) fn read(path: &Path) -> Result<Session> {
    let name = path.file_stem().map_or_else(|| "Session".into(), |name| name.to_string_lossy().into_owned());
    let folder = path.parent().map(Path::to_path_buf).unwrap_or_else(PathBuf::new);
    let plan = plan(path, &folder, &name)?;
    let mut session = Session::new(120.);
    for (row, track) in plan.tracks.iter().enumerate() {
        session.track(row, &track.name)?;
    }
    let clips = plan.placements(&session.project, 120., 0, 0).map_err(|e| e.0)?;
    // A recording used on two tracks needs a channel on each: the mixer insert goes with the channel.
    let mut channels = BTreeMap::new();
    for mut clip in clips {
        let ClipSource::Channel(source) = clip.source else { continue };
        let media = &plan.sources[usize::from(source)];
        let id = match channels.get(&(clip.track, source)) {
            Some(&id) => id,
            None => {
                let i = session.channel(clip.track, &media.name)?;
                let channel = &mut session.project.channels[i];
                channel.kind = ChannelKind::AudioClip;
                channel.sound.sampler_flags = Some(os_model::ChannelSound::AUDIO_CLIP_FLAGS);
                channel.sample_path = (!media.path.is_empty()).then(|| media.path.clone());
                channels.insert((clip.track, source), channel.index);
                channel.index
            }
        };
        clip.source = ClipSource::Channel(id);
        session.project.arrangements[0].clips.push(clip);
    }
    session.report.push("Imported the audio clips at their original times. An AAF holds no tempo: the project is at 120 BPM. Compare fades, volume and effects with the original session.".into());
    session.report.extend(plan.warnings);
    Ok(session)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SoundCraft's own sample (MIT OR Apache-2.0): two tracks, three edits with handles, two linked recordings.
    const SAMPLE: &[u8] = include_bytes!("../../../os-aaf/tests/two-tracks.aaf");

    #[test]
    fn an_aaf_opens_with_its_tracks_times_and_handles() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Film à 25.aaf");
        std::fs::write(&path, SAMPLE).unwrap();
        for (name, folder, channels) in [("Diálogo á #1.wav", "", 1u16), ("Ambiente estéreo.wav", "Audio Files", 2)] {
            let folder = dir.path().join(folder);
            std::fs::create_dir_all(&folder).unwrap();
            let bytes = 384_000 * u32::from(channels) * 2;
            let mut wav = Vec::new();
            wav.extend_from_slice(b"RIFF");
            wav.extend_from_slice(&(36 + bytes).to_le_bytes());
            wav.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0");
            wav.extend_from_slice(&channels.to_le_bytes());
            wav.extend_from_slice(&48_000u32.to_le_bytes());
            wav.extend_from_slice(&(48_000 * u32::from(channels) * 2).to_le_bytes());
            wav.extend_from_slice(&(channels * 2).to_le_bytes());
            wav.extend_from_slice(b"\x10\0data");
            wav.extend_from_slice(&bytes.to_le_bytes());
            wav.resize(44 + bytes as usize, 7);
            std::fs::write(folder.join(name), wav).unwrap();
        }
        let mut app = crate::app::App::new(None);
        app.open(path.clone());
        let p = &app.state.project;
        let arrangement = p.arrangement().unwrap();
        let names: Vec<_> = arrangement.tracks[..2].iter().map(|t| t.name.as_deref().unwrap()).collect();
        assert_eq!(names, ["01 Diálogo", "02 Ambiente estéreo"], "{:?}", app.state.message);
        // One second is 192 ticks at 120 BPM.
        let clips: Vec<_> = arrangement.clips.iter().map(|c| (c.track, c.position, c.length, c.window.map(|(a, b)| (a.round(), b.round())))).collect();
        assert_eq!(clips, [(1, 0, 960, Some((1500., 6500.))), (0, 192, 384, Some((1000., 3000.))), (0, 768, 192, Some((3500., 4500.)))]);
        assert_eq!(p.channels.iter().filter(|c| c.kind == ChannelKind::AudioClip).count(), 2, "a recording used twice on a track is one channel");
        assert!(crate::missing::missing_samples(&app.state).is_empty());
        assert_eq!(app.import_report.source.as_ref(), Some(&path));
        assert!(!dir.path().join("Film à 25 audio").exists(), "nothing was inside the file");
        assert_eq!(std::fs::read(&path).unwrap(), SAMPLE);
    }

    /// Without its recordings the cuts are all there, and each file that is not found is asked for once.
    #[test]
    fn an_aaf_without_its_recordings_waits_for_them() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Film.aaf");
        std::fs::write(&path, SAMPLE).unwrap();
        let mut app = crate::app::App::new(None);
        app.open(path);
        let clips: Vec<_> = app.state.project.arrangement().unwrap().clips.iter().map(|c| (c.track, c.position, c.length)).collect();
        assert_eq!(clips, [(1, 0, 960), (0, 192, 384), (0, 768, 192)], "{:?}", app.state.message);
        let mut missing: Vec<_> = crate::missing::missing_samples(&app.state).into_iter().map(|(_, path)| path).collect();
        missing.sort();
        assert_eq!(missing, ["Ambiente estéreo.wav", "Diálogo á #1.wav"].map(|name| dir.path().join(name).to_string_lossy().into_owned()));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1, "no folder left behind");
    }

    #[test]
    fn a_damaged_aaf_is_refused_with_a_reason() {
        let dir = tempfile::tempdir().unwrap();
        for (name, bytes) in [("cut.aaf", &SAMPLE[..9000]), ("text.aaf", &b"not an aaf"[..])] {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            let why = read(&path).err().unwrap_or_else(|| panic!("{name} was accepted"));
            assert!(!why.is_empty());
        }
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2, "no folder left behind");
    }
}
