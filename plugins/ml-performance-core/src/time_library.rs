// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use crate::time_performance::{Curve, MAX_POINTS, Pattern, PlayMode, Point, SHAPES};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_FILE: u64 = 128 * 1024 * 1024;
const MAX_XML: usize = 96 * 1024;
const FLEX_BEAT_WINDOWS_SHA: &str =
    "324013721d22dcd5632b0c0c0b2717ffa1d69cd8911816f0bccf786530e1cebd";
const FACTORY_MAP: &str = include_str!("time-library/flex-beat-1.1-win-offsets.txt");
pub const CATEGORIES: [&str; 15] = [
    "All categories",
    "Momentary",
    "Patterns",
    "Flanging",
    "Pitch shifter",
    "Stutter",
    "Turntablist",
    "Gates",
    "DJ Patterns",
    "DJ Gates",
    "DJ Scratch",
    "Factory",
    "ML Patterns",
    "Embedded presets",
    "Envelopes",
];

#[derive(Clone)]
pub enum Entry {
    Preset(Pattern),
    Factory { category: usize, pattern: Pattern },
    Envelope { name: String, nodes: Curve },
}

impl Entry {
    pub fn pattern(&self) -> Option<&Pattern> {
        match self {
            Self::Preset(pattern) | Self::Factory { pattern, .. } => Some(pattern),
            Self::Envelope { .. } => None,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Preset(p) | Self::Factory { pattern: p, .. } => &p.name,
            Self::Envelope { name, .. } => name,
        }
    }

    pub fn category(&self) -> usize {
        match self {
            Self::Factory { category, .. } => *category,
            Self::Preset(_) => 12,
            Self::Envelope { .. } => 14,
        }
    }

    pub fn load(&self, pattern: &mut Pattern, time: bool) {
        match self {
            Self::Preset(item) => *pattern = item.clone(),
            Self::Factory { pattern: item, .. } => {
                let mode = pattern.mode;
                *pattern = item.clone();
                pattern.mode = mode;
            }
            Self::Envelope { name, nodes } => {
                let mut curve = nodes.clone();
                if time {
                    for p in &mut curve.0 {
                        p.y = 1. - p.y;
                    }
                    pattern.time = curve;
                } else {
                    pattern.volume = curve;
                }
                pattern.name = name.clone();
            }
        }
    }
}

pub fn read_bounded(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    f.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > limit {
        return Err("File is too large for the preset reader".into());
    }
    Ok(bytes)
}

fn envelope(bytes: &[u8]) -> Option<Curve> {
    let word = |at| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    if word(0)? != 3 || !matches!(word(4)?, 2 | 3) {
        return None;
    }
    let count = word(8)? as usize;
    if !(2..=MAX_POINTS).contains(&count) {
        return None;
    }
    let mut phase = 0.;
    let data = bytes.get(12..12 + count * 24)?;
    let mut points = Vec::with_capacity(count);
    for chunk in data.chunks_exact(24) {
        let num = |at| f64::from_le_bytes(chunk[at..at + 8].try_into().unwrap());
        let delta = num(0);
        let y = num(8);
        let tension = f32::from_le_bytes(chunk[16..20].try_into().unwrap());
        let shape = chunk[20];
        if !(0. ..=4.00001).contains(&delta)
            || !(0. ..=1.).contains(&y)
            || !(-1. ..=1.).contains(&tension)
            || usize::from(shape) >= SHAPES.len()
        {
            return None;
        }
        phase += delta * 0.25;
        points.push(Point {
            x: phase.min(1.),
            y,
            tension,
            shape,
        });
    }
    if (phase - 1.).abs() > 0.00001 {
        return None;
    }
    if points[0].x > 0. {
        if points.len() == MAX_POINTS {
            return None;
        }
        points.insert(0, Point::new(0., points[0].y, 0));
    }
    points.last_mut()?.x = 1.;
    Some(Curve(points))
}

pub fn read_fnv(bytes: &[u8]) -> Result<Curve, String> {
    if bytes.len() > MAX_XML {
        return Err("Envelope file is too large".into());
    }
    (0..bytes.len().min(128))
        .find_map(|i| envelope(&bytes[i..]))
        .ok_or_else(|| "Unsupported envelope version".to_string())
}

pub fn write_fnv(curve: &Curve, time: bool) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(32 + 24 * curve.0.len());
    for value in [3u32, 3, curve.0.len() as u32] {
        bytes.extend(value.to_le_bytes());
    }
    let mut prior = 0.;
    for p in &curve.0 {
        bytes.extend(((p.x - prior) * 4.).to_le_bytes());
        bytes.extend((if time { 1. - p.y } else { p.y }).to_le_bytes());
        bytes.extend(p.tension.to_le_bytes());
        bytes.extend(u32::from(p.shape).to_le_bytes());
        prior = p.x;
    }
    bytes.extend([0; 4]);
    bytes.extend([255; 16]);
    bytes
}

fn bytes_from_hex(text: &str) -> Option<Vec<u8>> {
    text.split_ascii_whitespace()
        .map(|s| {
            if s.len() != 2 {
                return None;
            }
            u8::from_str_radix(s, 16).ok()
        })
        .collect()
}

pub fn file_label(path: &Path) -> String {
    clean_label(
        path.file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Imported pattern"),
    )
}

fn clean_label(text: &str) -> String {
    let label: String = text
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(72)
        .collect();
    if label.is_empty() {
        "Imported pattern".into()
    } else {
        label
    }
}

pub fn read_xml(xml: &str) -> Result<Pattern, String> {
    if xml.len() > MAX_XML {
        return Err("Preset XML is too large".into());
    }
    let doc = roxmltree::Document::parse(xml).map_err(|_| "Invalid preset XML")?;
    let root = doc.root_element();
    if !root.has_tag_name("grossBeatPreset") || root.attribute("version") != Some("2000") {
        return Err("Unsupported Flex Beat preset version".into());
    }
    let set = root
        .children()
        .find(|n| n.has_tag_name("envelopes"))
        .ok_or("Preset has no envelopes")?;
    let mut curves = set.children().filter(|n| n.has_tag_name("Env"));
    let read = |node: roxmltree::Node<'_, '_>, time| {
        let bytes = node
            .attribute("data")
            .and_then(bytes_from_hex)
            .ok_or("Invalid envelope bytes")?;
        let mut curve = envelope(&bytes).ok_or("Unsupported envelope data")?;
        if node.attribute("enabled") == Some("0") {
            curve = Curve::flat(if time { 0. } else { 1. });
        } else if time {
            for p in &mut curve.0 {
                p.y = 1. - p.y;
            }
        }
        Ok::<_, String>(curve)
    };
    let time = read(curves.next().ok_or("Time envelope missing")?, true)?;
    let volume = read(curves.next().ok_or("Volume envelope missing")?, false)?;
    if curves.next().is_some() {
        return Err("Preset has more than two envelopes".into());
    }
    Ok(Pattern {
        name: clean_label(root.attribute("name").unwrap_or("")),
        time,
        volume,
        mode: PlayMode::Loop,
    })
}

pub fn write_xml(pattern: &Pattern) -> String {
    let name = pattern
        .name
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");
    let line = |curve, time| {
        write_fnv(curve, time)
            .into_iter()
            .map(|b| format!("{b:02x}"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    format!(
        "<grossBeatPreset version=\"2000\" name=\"{name}\"><envelopes><Env enabled=\"1\" visible=\"1\" data=\"{}\"/><Env enabled=\"1\" visible=\"1\" data=\"{}\"/></envelopes></grossBeatPreset>",
        line(&pattern.time, true),
        line(&pattern.volume, false)
    )
}

fn ranges<'a>(bytes: &'a [u8], needle: &'a [u8]) -> impl Iterator<Item = usize> + 'a {
    bytes
        .windows(needle.len())
        .enumerate()
        .filter_map(move |(i, w)| (w == needle).then_some(i))
}

pub fn read_installed(path: &Path) -> Result<Vec<Entry>, String> {
    let bytes = read_bounded(path, MAX_FILE)?;
    if format!("{:x}", Sha256::digest(&bytes)) == FLEX_BEAT_WINDOWS_SHA {
        return read_named_factory(&bytes)
            .ok_or("Could not read the mapped Flex Beat factory library".into());
    }
    if ranges(&bytes, b"Flex Beat").next().is_none() || ranges(&bytes, b".fnv").next().is_none() {
        return Err("Choose the Flex Beat plug-in binary".into());
    }
    let end = b"</grossBeatPreset>";
    let mut presets = Vec::new();
    for from in ranges(&bytes, b"<grossBeatPreset ") {
        let candidate = &bytes[from..(from + MAX_XML).min(bytes.len())];
        if let Some(to) = ranges(candidate, end).next()
            && let Ok(xml) = std::str::from_utf8(&candidate[..to + end.len()])
            && let Ok(mut pattern) = read_xml(xml)
        {
            // Some embedded assets share a donor name. The ordinal distinguishes every variant.
            pattern.name = format!("{} {:02}", pattern.name, presets.len() + 1);
            presets.push(Entry::Factory {
                category: 13,
                pattern,
            });
        }
    }
    let mut shapes = Vec::new();
    for at in ranges(&bytes, &[3, 0, 0, 0]) {
        if let Some(nodes) = envelope(&bytes[at..]) {
            shapes.push(Entry::Envelope {
                name: format!("Envelope {:03}", shapes.len() + 1),
                nodes,
            });
        }
    }
    if presets.is_empty() && shapes.is_empty() {
        return Err("This Flex Beat build has no supported embedded presets".into());
    }
    presets.extend(shapes);
    Ok(presets)
}

fn read_named_factory(bytes: &[u8]) -> Option<Vec<Entry>> {
    let slice = |offset: &str| {
        usize::from_str_radix(offset, 16)
            .ok()
            .and_then(|i| bytes.get(i..))
    };
    FACTORY_MAP
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|line| {
            let mut row = line.split_ascii_whitespace();
            let id = row.next()?.parse::<usize>().ok()?;
            let name = slice(row.next()?)?;
            let time = row.next()?;
            let volume = row.next()?;
            let xml = row.next()?;
            let mut pattern = if let Some(source) = slice(xml) {
                let end = b"</grossBeatPreset>";
                let n = ranges(&source[..source.len().min(MAX_XML)], end).next()?;
                read_xml(std::str::from_utf8(source.get(..n + end.len())?).ok()?).ok()?
            } else {
                let mut time = envelope(slice(time)?)?;
                for p in &mut time.0 {
                    p.y = 1. - p.y;
                }
                Pattern {
                    name: String::new(),
                    mode: PlayMode::Loop,
                    time,
                    volume: envelope(slice(volume)?)?,
                }
            };
            let len = name.iter().take(100).position(|b| *b == 0)?;
            pattern.name = clean_label(std::str::from_utf8(name.get(..len)?).ok()?);
            let category = id / 100;
            if !pattern.valid() || !(1..=11).contains(&category) {
                return None;
            }
            Some(Entry::Factory { category, pattern })
        })
        .collect()
}

pub fn installed_path() -> Option<PathBuf> {
    let candidates: &[&str] = if cfg!(windows) {
        &[
            "C:/Program Files/Common Files/VST3/AKAI Professional/Flex Beat.vst3",
            "C:/Program Files/Common Files/VST3/AKAI Professional/Flex Beat.vst3/Contents/x86_64-win/Flex Beat.vst3",
        ]
    } else {
        &[
            "/Library/Audio/Plug-Ins/VST3/Flex Beat.vst3/Contents/MacOS/Flex Beat",
            "/Library/Audio/Plug-Ins/Components/Flex Beat.component/Contents/MacOS/Flex Beat",
        ]
    };
    candidates.iter().map(PathBuf::from).find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_discontinuous_points_and_rejects_bad_envelopes() {
        let mut p = Pattern::empty();
        p.name = "Tape \"&\" Volume".into();
        p.time.0.insert(1, Point::new(0.25, 0.3, 1));
        p.time.0.insert(2, Point::new(0.25, 0.02, 6));
        p.volume.0.insert(1, Point::new(0.5, 0.25, 10));
        let decoded = read_xml(&write_xml(&p)).unwrap();
        assert_eq!(decoded.name, p.name);
        assert_eq!(decoded.time.0[1].x, decoded.time.0[2].x);
        assert!((decoded.time.value(0.25) - 0.02).abs() < 1e-12);
        assert_eq!(decoded.volume, p.volume);
        let bytes = write_fnv(&p.volume, false);
        assert!(read_fnv(&bytes[..22]).is_err());
        assert_eq!(read_fnv(&bytes).unwrap(), p.volume);
    }

    #[test]
    fn installed_flex_beat_library() {
        let Some(path) = std::env::var_os("ML_FLEX_BEAT_REFERENCE") else {
            return;
        };
        let entries = read_installed(Path::new(&path)).unwrap();
        assert_eq!(entries.len(), 351);
        let mut counts = [0usize; 12];
        for item in &entries {
            counts[item.category()] += 1;
        }
        assert_eq!(counts, [0, 36, 36, 8, 36, 29, 36, 36, 36, 36, 29, 33]);
        assert!(
            entries
                .iter()
                .any(|e| e.name() == "Drum Loop" && e.category() == 7)
        );
        for item in entries {
            for time in [true, false] {
                let mut pattern = Pattern::empty();
                item.load(&mut pattern, time);
                assert!(pattern.valid(), "invalid {}", item.name());
            }
        }
        println!("Read 351 named factory presets across 11 categories.");
    }
}
