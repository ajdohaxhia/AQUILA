// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The kits that come with the program: sixteen single sounds each, on the pads of the General MIDI drum map, every one at the
//! loudness it has in a finished beat. A pad keeps only the name of its sound (`factory://Trap/Kick`), so a song stays small.
//! `packaging/kits` says what they are made of and how.

use std::sync::Arc;

use crate::engine::folder_kit::{self, FolderKit, Role};
use crate::engine::kit::{BANK_PADS, DrumPad};
use crate::util::audio_file;

/// A kit: its name, a line for each of its sounds (role, decibels beside what the role is given, length in bytes, name), and the
/// sounds themselves, FLAC files one after the other.
const KITS: [(&str, &str, &[u8]); 5] = [
    ("808", include_str!("../../assets/kits/808.txt"), include_bytes!("../../assets/kits/808.flacs")),
    ("Trap", include_str!("../../assets/kits/trap.txt"), include_bytes!("../../assets/kits/trap.flacs")),
    ("Boom Bap", include_str!("../../assets/kits/boom-bap.txt"), include_bytes!("../../assets/kits/boom-bap.flacs")),
    ("Lo-Fi", include_str!("../../assets/kits/lo-fi.txt"), include_bytes!("../../assets/kits/lo-fi.flacs")),
    ("House", include_str!("../../assets/kits/house.txt"), include_bytes!("../../assets/kits/house.flacs")),
];

struct Sound { role: Role, beside: f32, name: &'static str, flac: &'static [u8] }

pub fn names() -> impl Iterator<Item = &'static str> { KITS.iter().map(|kit| kit.0) }

fn sounds(kit: &str) -> Vec<Sound> {
    let Some((_, list, data)) = KITS.iter().find(|k| k.0 == kit) else { return Vec::new() };
    let mut at = 0;
    list.lines().filter_map(|line| {
        let mut part = line.splitn(4, ' ');
        let (role, beside, long, name) = (Role::named(part.next()?)?, part.next()?.parse().ok()?, part.next()?.parse::<usize>().ok()?, part.next()?);
        let flac = data.get(at..at + long)?;
        at += long;
        Some(Sound { role, beside, name, flac })
    }).collect()
}

pub type Channels = (Arc<Vec<f32>>, Option<Arc<Vec<f32>>>);

fn read(sound: &Sound, rate: f32) -> Option<Channels> {
    audio_file::load_from_bytes(sound.flac, "flac", sound.name, rate).ok().map(|(left, right)| (Arc::new(left), right.map(Arc::new)))
}

/// The sound a pad or a layer names.
pub fn sample(id: &str, rate: f32) -> Option<Channels> {
    let (kit, name) = id.strip_prefix("factory://")?.split_once('/')?;
    read(sounds(kit).iter().find(|s| s.name == name)?, rate)
}

/// The sounds of a kit that some keys play, in mono and as loud beside each other as its pads play them: to hear a beat before
/// there is a track for it.
pub fn heard(name: &str, keys: &[u8], rate: f32) -> Vec<Vec<f32>> {
    let pads = make(name, rate).map(|kit| kit.pads).unwrap_or_default();
    keys.iter().map(|key| {
        let Some(pad) = pads.iter().find(|p| p.midi_note == *key) else { return Vec::new() };
        let Some(left) = &pad.sample else { return Vec::new() };
        let right = pad.right.as_ref().unwrap_or(left);
        left.iter().zip(right.iter()).map(|(l, r)| 0.5 * pad.volume * (l + r)).collect()
    }).collect()
}

pub fn make(name: &str, rate: f32) -> Option<FolderKit> {
    let list = sounds(name);
    if list.len() != BANK_PADS { return None; }
    let pads = list.iter().enumerate().map(|(index, sound)| {
        let mut pad = DrumPad::new(index);
        let (left, right) = read(sound, rate)?;
        let strong = folder_kit::strength(&left, right.as_ref().unwrap_or(&left), rate);
        pad.name = sound.name.into();
        pad.sample_path = Some(format!("factory://{name}/{}", sound.name));
        pad.category = folder_kit::category(sound.role);
        folder_kit::stand(&mut pad, sound.role, Some(folder_kit::place(sound.role) + sound.beside - strong));
        (pad.sample, pad.right) = (Some(left), right);
        Some(pad)
    }).collect::<Option<Vec<_>>>()?;
    Some(FolderKit { pads, name: name.into(), sounds: BANK_PADS })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each has its sixteen sounds, a beat's loudness and a hat that stops the open one; a song finds them again at any rate.
    #[test]
    fn every_kit_is_whole_and_balanced() {
        assert_eq!(names().count(), 5);
        for name in names() {
            let kit = make(name, 48_000.0).unwrap_or_else(|| panic!("{name}"));
            let gain = |k: usize| kit.pads[k].volume * kit.pads[k].primary.gain;
            let loud = |k: usize| { let p = &kit.pads[k]; let l = p.sample.as_ref().unwrap(); folder_kit::strength(l, p.right.as_ref().unwrap_or(l), 48_000.0) + 20.0 * gain(k).log10() };
            assert!(loud(0) > loud(2) && loud(2) > loud(6) + 6.0, "{name}: kick {:.1}, snare {:.1}, hat {:.1}", loud(0), loud(2), loud(6));
            assert_eq!((kit.pads[6].performance.cut, kit.pads[10].performance.cut_by, kit.pads[0].midi_note, kit.pads[15].midi_note), (1, 1, 36, 51), "{name}");
            for p in &kit.pads {
                let (left, peak) = (p.sample.as_ref().unwrap(), |v: &[f32]| v.iter().fold(0.0f32, |a, x| a.max(x.abs())));
                // At another rate the points between the samples may stand a little higher.
                assert!((0.5..=1.3).contains(&peak(left)) && left.len() < 48_000 * 4, "{name}, {}: {:.2}, {}", p.name, peak(left), left.len());
                // It starts at once and ends in silence.
                let first = left.iter().position(|x| x.abs() > 0.1 * peak(left)).unwrap();
                assert!(first < 48 * 60 || p.name == "Riser" || p.name == "Maracas", "{name}, {}: {first}", p.name);
                assert!(peak(&left[left.len() - 24..]) < 0.02, "{name}, {}: {}", p.name, peak(&left[left.len() - 24..]));
                let (again, right) = sample(p.sample_path.as_deref().unwrap(), 96_000.0).unwrap();
                assert!((again.len() as f32 / left.len() as f32 - 2.0).abs() < 0.02 && right.is_some() == p.right.is_some());
            }
        }
        assert!(make("Nothing", 48_000.0).is_none() && sample("factory://Trap/Nothing", 48_000.0).is_none());
    }
}
