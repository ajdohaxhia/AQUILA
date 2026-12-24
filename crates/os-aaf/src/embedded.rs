// Copyright (C) 2026 ArtCraft Team and the SoundCraft contributors
// SPDX-License-Identifier: MIT
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

// SoundCraft 4d1055b5b12f2ccbf3a59d27b3394f2c2350ae79, engine/src/aaf/embedded.rs.
// Stream packed PCM into project WAVs and preserve rational edit times for AQUILA.
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn mono_selection_keeps_source_bytes_and_pads_odd_length() {
        let format = Wave::new(1, 48000, 24, 3).unwrap();
        let mut bytes = vec![];
        write_wave(&mut bytes, format, 6, Some(1), |first, count, block| {
            assert_eq!((first, count), (0, 3));
            block.extend_from_slice(&[0, 0, 0, 1, 2, 3, 0, 0, 0, 4, 5, 6, 0, 0, 0, 7, 8, 9]);
            Ok(())
        })
        .unwrap();
        assert_eq!(&bytes[44..], &[1, 2, 3, 4, 5, 6, 7, 8, 9, 0]);
        let info = crate::wav_info(Cursor::new(bytes)).unwrap();
        assert_eq!((info.channels, info.sample_rate, info.frames), (1, 48000, 3));
    }

    #[test]
    fn invalid_lengths_and_rates_fail_before_extraction() {
        assert!(Wave::new(2, 48000, 32, u64::MAX).is_err());
        assert!(Wave::new(1, 0, 8, 3).is_err());
        assert!(Wave::new(1, 48000, 16, 0).is_err());
        assert!(Wave::new(1, 48000, 12, 4).is_err());
    }

    #[test]
    fn truncated_essence_does_not_replace_a_previous_take() {
        let dir = std::env::temp_dir().join(format!("os-aaf-{}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let old = dir.join("aaf-0.wav");
        std::fs::write(&old, b"original").unwrap();
        {
            let mut out = Created::default();
            let (path, mut file) = out.create(&dir, 0).unwrap();
            assert_ne!(path, old);
            assert!(write_wave(&mut file, Wave::new(1, 44100, 16, 5).unwrap(), 2, None, |_, _, _| Ok(())).is_err());
            drop(file);
            drop(out);
            assert!(!path.exists());
        }
        assert_eq!(std::fs::read(&old).unwrap(), b"original");
        std::fs::remove_file(old).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}

use crate::vendor::{
    Report,
    aaf::preview::Preview,
    model::{CClip, CItem, CKind, Document, ticks_to_units},
    time::{Tick, TICKS_PER_SECOND},
};
use crate::{AafOptions, ImportError, Plan, ImportClip, ImportTrack, Media, Rational, TimecodeRate, mob_urn_from_hex};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Read, Seek, Write, BufWriter},
    path::{Path, PathBuf},
};
type Result<T> = std::result::Result<T, ImportError>;
fn bad(e: impl ToString) -> ImportError {
    ImportError(e.to_string())
}
fn separate() -> ImportError {
    bad("Unsupported AAF audio: please export with separate WAV files")
}

/// One RIFF PCM file per source. Reused edits do not duplicate the audio.
#[derive(Clone, Copy)]
struct Wave {
    channels: u16,
    rate: u32,
    bytes: u16,
    frames: u64,
    data: u32,
}

impl Wave {
    fn new(channels: u16, rate: u32, bits: u16, frames: u64) -> Result<Self> {
        if !matches!(channels, 1 | 2) || !matches!(bits, 8 | 16 | 24 | 32) || frames == 0 || rate == 0 {
            return Err(separate());
        }
        let bytes = bits / 8;
        let align = channels * bytes;
        rate.checked_mul(u32::from(align)).ok_or_else(separate)?;
        let data =
            frames.checked_mul(u64::from(align)).filter(|n| *n <= u64::from(u32::MAX) - 37).ok_or_else(separate)?
                as u32;
        Ok(Self { channels, rate, bytes, frames, data })
    }

    fn header(self, mut out: impl Write) -> io::Result<()> {
        let align = self.channels * self.bytes;
        out.write_all(b"RIFF")?;
        out.write_all(&(36 + self.data + self.data % 2).to_le_bytes())?;
        out.write_all(b"WAVEfmt \x10\0\0\0\x01\0")?;
        out.write_all(&self.channels.to_le_bytes())?;
        out.write_all(&self.rate.to_le_bytes())?;
        out.write_all(&(self.rate * u32::from(align)).to_le_bytes())?;
        out.write_all(&align.to_le_bytes())?;
        out.write_all(&(self.bytes * 8).to_le_bytes())?;
        out.write_all(b"data")?;
        out.write_all(&self.data.to_le_bytes())
    }
}

/// Keep each copy below 64 KiB, selecting one channel only for split-mono sources.
fn write_wave(
    mut out: impl Write,
    wave: Wave,
    block: u16,
    channel: Option<u32>,
    mut copy: impl FnMut(u64, u64, &mut Vec<u8>) -> Result<()>,
) -> Result<()> {
    let output = wave.bytes * wave.channels;
    let lane = channel.unwrap_or(0);
    if block == 0
        || !block.is_multiple_of(wave.bytes)
        || (channel.is_none() && block != output)
        || (channel.is_some() && (wave.channels != 1 || lane >= u32::from(block / wave.bytes)))
    {
        return Err(separate());
    }
    let from = lane as usize * usize::from(wave.bytes);
    let mut buffer = Vec::with_capacity(65536);
    wave.header(&mut out).map_err(bad)?;
    let mut first = 0;
    while first < wave.frames {
        let count = (wave.frames - first).min(65536 / u64::from(block));
        buffer.clear();
        copy(first, count, &mut buffer)?;
        if buffer.len() != count as usize * usize::from(block) {
            return Err(bad("Truncated embedded PCM"));
        }
        if channel.is_some() {
            for frame in buffer.chunks_exact(usize::from(block)) {
                out.write_all(&frame[from..from + usize::from(wave.bytes)]).map_err(bad)?;
            }
        } else {
            out.write_all(&buffer).map_err(bad)?;
        }
        first += count;
    }
    if wave.data % 2 != 0 {
        out.write_all(&[0]).map_err(bad)?;
    }
    out.flush().map_err(bad)
}

// Never derive a filesystem name from AAF metadata or overwrite a previous import.
#[derive(Default)]
struct Created(Vec<PathBuf>);
impl Created {
    fn create(&mut self, dir: &Path, index: usize) -> Result<(PathBuf, File)> {
        for suffix in 0..1024 {
            let path =
                dir.join(if suffix == 0 { format!("aaf-{index}.wav") } else { format!("aaf-{index}-{suffix}.wav") });
            match File::create_new(&path) {
                Ok(file) => {
                    self.0.push(path.clone());
                    return Ok((path, file));
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(bad(e)),
            }
        }
        Err(bad("No free WAV filename in the project audio directory"))
    }
}
impl Drop for Created {
    fn drop(&mut self) {
        for path in &self.0 {
            if let Err(e) = fs::remove_file(path) {
                eprintln!("Failed to clean up partial AAF extraction: {e}");
            }
        }
    }
}

fn leaf(doc: &Document, outer: &CClip) -> Result<(usize, i64, bool)> {
    let mut clip = outer;
    let mut offset = 0i64;
    let mut gain = false;
    for _ in 0..=16 {
        gain |= clip.gain.is_some();
        offset = offset.checked_add(clip.start.0).ok_or_else(separate)?;
        let src = doc.sources.get(clip.source).ok_or_else(separate)?;
        let Some(n) = src.nested else { return Ok((clip.source, offset, gain)) };
        let composition = doc.nested.get(n).ok_or_else(separate)?;
        let [track] = composition.tracks.as_slice() else { return Err(separate()) };
        let [CItem::Clip(inner)] = track.items.as_slice() else { return Err(separate()) };
        if track.kind != CKind::Sound || offset < 0 || offset.checked_add(outer.len.0).is_none_or(|t| t > inner.len.0) {
            return Err(separate());
        }
        clip = inner;
    }
    Err(separate())
}

fn source(preview: &Preview, index: usize) -> Result<(Media, Wave)> {
    let src = preview.document().sources.get(index).ok_or_else(separate)?;
    let pcm = preview.pcm(index).ok_or_else(separate)?;
    let channels = u16::try_from(src.channels).map_err(bad)?;
    let wave = Wave::new(channels, src.sample_rate, src.bits, pcm.frames)?;
    if src.file_channels.checked_mul(u32::from(wave.bytes)) != Some(u32::from(pcm.block_align))
        || src.channel.is_some_and(|lane| lane >= src.file_channels || channels != 1)
        || src.channel.is_none() && src.channels != src.file_channels
    {
        return Err(separate());
    }
    let media = Media {
        file_reference: None,
        key: index.to_string(),
        name: src.name.clone(),
        path: String::new(),
        channels,
        frames: pcm.frames,
        sample_rate: src.sample_rate,
    };
    Ok((media, wave))
}

fn extract(preview: &Preview, indices: &[(usize, Wave)], plan: &mut Plan, dir: &Path) -> Result<()> {
    let mut created = Created::default();
    for (&(index, wave), media) in indices.iter().zip(&mut plan.sources) {
        let pcm = preview.pcm(index).ok_or_else(separate)?;
        let (path, file) = created.create(dir, index)?;
        media.path = path.to_str().ok_or_else(|| bad("Invalid WAV output path"))?.to_owned();
        write_wave(
            BufWriter::new(file),
            wave,
            pcm.block_align,
            preview.document().sources[index].channel,
            |first, count, bytes| preview.copy_pcm(index, first, count, bytes).map_err(bad),
        )?;
    }
    created.0.clear();
    Ok(())
}

/// Read a selected composition with embedded PCM. Pass an existing trusted project
/// directory. If this returns None, reopen the input with the external media reader.
/// Composition IDs may be hexadecimal or SMPTE URNs. No locator is opened.
/// Only packed, uncompressed PCM is supported. Import at most 4 GiB across all WAVs.
pub fn read_embedded_from(
    file: impl Read + Seek + Send + 'static,
    options: &AafOptions,
    audio_dir: &Path,
) -> Result<Option<Plan>> {
    let mut report = Report::default();
    let preview = Preview::open(file, &Default::default(), &mut report).map_err(bad)?;
    let doc = preview.document();
    if !(0..doc.sources.len()).any(|i| preview.is_embedded(i)) {
        return Ok(None);
    }
    let c = match (options.composition, doc.compositions.as_slice()) {
        (None, [only]) => only,
        (Some(id), comps) => comps
            .iter()
            .find(|c| {
                c.aaf_mob_id.as_deref().is_some_and(|hex| hex == id || mob_urn_from_hex(hex).as_deref() == Some(id))
            })
            .ok_or_else(|| bad("Unknown AAF composition"))?,
        _ => return Err(bad("Select one embedded AAF composition by MobID")),
    };
    let sound = || c.tracks.iter().filter(|t| t.kind == CKind::Sound);
    if !sound()
        .flat_map(|t| &t.items)
        .any(|item| matches!(item,CItem::Clip(clip) if leaf(doc,clip).is_ok_and(|(i,_,_)| preview.is_embedded(i))))
    {
        return Ok(None);
    }
    let rate = c.rate;
    if rate.num <= 0 || rate.den <= 0 {
        return Err(bad("Invalid composition rate"));
    }
    let mut plan = Plan {
        schema_version: 1,
        name: if c.name.is_empty() { options.default_name.to_owned() } else { c.name.clone() },
        sample_rate: c.sample_rate,
        timecode_start: Rational(c.start_tc.checked_mul(rate.den).ok_or_else(separate)?, rate.num),
        frame_rate: (c.start_tc != 0
            || i128::from(rate.num) != i128::from(rate.den) * i128::from(c.sample_rate)
            || c.tracks.iter().any(|t| t.kind == CKind::Picture))
        .then_some(TimecodeRate { rate: Rational(rate.num, rate.den), drop: c.drop }),
        sources: vec![],
        tracks: vec![],
        warnings: report.entries.into_iter().map(|e| format!("{} ({} occurrences)", e.message, e.count)).collect(),
    };
    let mut sources = HashMap::new();
    let mut indices = Vec::new();
    let mut total = 0u64;
    let mut bypass = false;
    let seconds = |n| Rational(n, TICKS_PER_SECOND);
    for track in sound() {
        let mut row = ImportTrack { name: track.name.clone(), channels: 1, clips: vec![] };
        let mut start = 0i64;
        for item in &track.items {
            let len = item.len().0;
            if len < 0 {
                return Err(bad("Negative AAF item length"));
            }
            let delta = if matches!(item, CItem::Transition(_)) {
                bypass = true;
                -len
            } else {
                len
            };
            let stop = start.checked_add(delta).filter(|t| *t >= 0).ok_or_else(separate)?;
            if let CItem::Clip(clip) = item {
                let (index, offset, gain) = leaf(doc, clip)?;
                bypass |= gain;
                if let std::collections::hash_map::Entry::Vacant(entry) = sources.entry(index) {
                    let (media, wave) = source(&preview, index)?;
                    total += u64::from(wave.data) + 45;
                    if total > 1 << 32 || indices.len() >= 65536 {
                        return Err(bad("Embedded WAV export exceeds project limits"));
                    }
                    entry.insert(plan.sources.len());
                    plan.sources.push(media);
                    indices.push((index, wave));
                }
                let media = &plan.sources[sources[&index]];
                let end = offset.checked_add(len).ok_or_else(separate)?;
                if len == 0
                    || offset < 0
                    || ticks_to_units(Tick(end), i64::from(media.sample_rate), 1).0 > media.frames as i64
                {
                    return Err(bad("Edit outside embedded PCM"));
                }
                row.channels = row.channels.max(media.channels);
                row.clips.push(ImportClip {
                    name: clip.name.clone(),
                    source: media.key.clone(),
                    start: seconds(start),
                    end: seconds(stop),
                    offset: seconds(offset),
                });
            }
            start = stop;
        }
        plan.tracks.push(row);
    }
    if bypass {
        plan.warnings.push("Clip gain and transition envelopes bypassed; overlaps retained".into());
    }
    if !c.markers.is_empty() || c.tracks.iter().any(|t| t.kind == CKind::Picture) {
        plan.warnings.push("Markers and video are not imported".into());
    }
    extract(&preview, &indices, &mut plan, audio_dir)?;
    Ok(Some(plan))
}
