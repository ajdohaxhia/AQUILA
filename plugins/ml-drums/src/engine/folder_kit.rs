// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! A kit from a folder of one's own sounds. The names of the files and of their folders say what each one is; where they say nothing,
//! the sound does. The pads of bank A follow the General MIDI drum map, so that any drum pattern plays on them, and every sound stands
//! at the loudness it has in a finished beat. Only the chosen files are read. Nothing is copied and nothing leaves the computer.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rand::Rng;
use rand::prelude::IndexedRandom;
use walkdir::WalkDir;

use crate::analysis::features;
use crate::engine::kit::{BANK_PADS, DrumPad, SampleCategory, default_note};
use crate::util::audio_file::load_source_sample;

/// What a pad is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    Kick,
    Snare,
    Clap,
    Rim,
    Closed,
    Open,
    Bass,
    Tom,
    Perc,
    Crash,
    Ride,
    Fx,
    Voice,
}

impl Role {
    /// By its name, as the lists of `stock_kits` write it.
    pub fn named(name: &str) -> Option<Role> { [Kick, Snare, Clap, Rim, Closed, Open, Bass, Tom, Perc, Crash, Ride, Fx, Voice].into_iter().find(|r| format!("{r:?}") == name) }
}

use Role::*;

/// The pads from note 36 up.
pub const PADS: [Role; BANK_PADS] = [Kick, Rim, Snare, Clap, Snare, Bass, Closed, Tom, Closed, Tom, Open, Perc, Perc, Crash, Fx, Ride];
/// What makes a folder a kit.
const CORE: [Role; 3] = [Kick, Snare, Closed];

const AUDIO: [&str; 6] = ["wav", "aif", "aiff", "flac", "ogg", "mp3"];
/// A file larger than this is a loop or a song.
const LARGEST: u64 = 12 << 20;
const MOST_FILES: usize = 200_000;
/// How many files without a telling name are listened to.
const LISTENED: usize = 160;

/// Words that name a role, the more telling ones first: an open hat is a hat too.
const WORDS: [(Role, &[&str]); 13] = [
    (Open, &["open", "oh", "ohh", "openhat", "openhh", "opn"]),
    (Rim, &["rim", "rimshot", "sidestick", "stick", "rs"]),
    (Kick, &["kick", "kik", "kck", "bd", "bassdrum"]),
    (Clap, &["clap", "clp", "cp", "snap"]),
    (Snare, &["snare", "snr", "sd", "sn"]),
    (Ride, &["ride"]),
    (Crash, &["crash", "cymbal", "cy", "splash", "china"]),
    (Closed, &["hat", "hihat", "hh", "ch", "chh", "closedhat", "closedhh"]),
    (Tom, &["tom", "lt", "mt", "ht"]),
    (Voice, &["vox", "vocal", "voice", "chant", "adlib", "tag"]),
    (Perc, &["perc", "percussion", "shaker", "tamb", "tambourine", "conga", "bongo", "cowbell", "clave", "block", "woodblock", "triangle", "bell"]),
    (Fx, &["fx", "sfx", "effect", "riser", "impact", "sweep", "transition", "noise", "extra", "hit"]),
    (Bass, &["808", "bass", "sub"]),
];
const NOT_ONE_HIT: [&str; 9] = ["loop", "bpm", "groove", "stem", "melody", "melodie", "beat", "fill", "break"];

/// The kit, ready for the pads.
pub struct FolderKit {
    pub pads: Vec<DrumPad>,
    /// The folder the sounds come from, and how many there are.
    pub name: String,
    pub sounds: usize,
}

/// The words of a file's or a folder's name: lower case, without plurals and numbers at their end.
fn words(name: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut last = ' ';
    for c in name.chars() {
        if !c.is_alphanumeric() {
            last = ' ';
            continue;
        }
        let starts = !last.is_alphanumeric() || c.is_uppercase() && last.is_lowercase() || c.is_numeric() && last.is_alphabetic();
        if starts || out.is_empty() {
            out.push(String::new());
        }
        if let Some(word) = out.last_mut() {
            word.extend(c.to_lowercase());
        }
        last = c;
    }
    for word in &mut out {
        if word.len() > 3 && word.ends_with('s') {
            word.pop();
        }
    }
    out
}

/// The roles a name speaks of.
fn roles(name: &str) -> Vec<Role> {
    let words = words(name);
    // «Hi Hat» is two words, and so is «Open Hat».
    let said = |list: &[&str]| words.iter().any(|w| list.contains(&w.as_str()));
    let mut found: Vec<Role> = WORDS.iter().filter(|(_, list)| said(list)).map(|(role, _)| *role).collect();
    if found.contains(&Open) {
        found.retain(|r| *r != Closed);
    }
    found
}

fn loops(name: &str) -> bool {
    words(name).iter().any(|w| NOT_ONE_HIT.contains(&w.as_str()))
}

/// What the file is, by the names of its folders and its own. Nothing when they do not say.
fn role_of(file: &Path, root: &Path) -> Option<Role> {
    let own = roles(&file.file_stem()?.to_string_lossy());
    for folder in file.ancestors().skip(1).take_while(|f| f.starts_with(root)) {
        let said = roles(&folder.file_name()?.to_string_lossy());
        let Some(&first) = said.first() else { continue };
        // The file's own name tells apart what its folder holds together.
        let finer = own.iter().find(|r| {
            said.contains(r) || matches!((first, **r), (Closed, Open) | (Crash, Ride | Open) | (Perc, Rim | Tom) | (Fx, Voice | Crash) | (Snare, Rim | Clap))
        });
        return Some(finer.copied().unwrap_or(first));
    }
    own.first().copied()
}

/// The kit a file belongs to: the nearest folder that is not itself a drawer of one kind of sound.
fn home(file: &Path, root: &Path) -> PathBuf {
    file.ancestors().skip(1).take_while(|f| f.starts_with(root))
        .find(|f| f.file_name().is_none_or(|n| roles(&n.to_string_lossy()).is_empty()))
        .unwrap_or(root).to_path_buf()
}

/// What stands in for a role the folder has nothing for.
fn instead(role: Role) -> &'static [Role] {
    match role {
        Rim => &[Perc, Snare],
        Clap => &[Snare],
        Bass => &[Kick],
        Tom => &[Perc],
        Open => &[Closed],
        Perc => &[Rim, Tom],
        Crash => &[Open],
        Ride => &[Crash, Open],
        Fx => &[Voice, Perc],
        _ => &[],
    }
}

/// How strong a role stands in a finished beat: the loudest twentieth of a second, in decibels of full scale.
pub(crate) fn place(role: Role) -> f32 {
    match role {
        Kick => -10.0,
        Bass => -12.0,
        Snare => -13.0,
        Tom => -14.0,
        Clap => -15.0,
        Rim | Voice => -17.0,
        Perc => -19.0,
        Crash | Fx => -20.0,
        Open => -22.0,
        Closed | Ride => -24.0,
    }
}

fn longest(role: Role) -> f32 {
    if matches!(role, Bass | Crash | Ride | Fx | Voice) { 12.0 } else { 4.0 }
}

pub(crate) fn strength(left: &[f32], right: &[f32], rate: f32) -> f32 {
    let window = ((rate * 0.05) as usize).max(1);
    let most = left.chunks(window).zip(right.chunks(window))
        .map(|(l, r)| l.iter().chain(r).map(|x| x * x).sum::<f32>() / (2 * l.len()).max(1) as f32).fold(0.0f32, f32::max);
    10.0 * most.max(1e-12).log10()
}

pub(crate) fn category(role: Role) -> SampleCategory {
    match role {
        Kick => SampleCategory::Kick,
        Snare => SampleCategory::Snare,
        Clap => SampleCategory::Clap,
        Closed | Open => SampleCategory::Hihat,
        Tom => SampleCategory::Tom,
        Rim | Perc => SampleCategory::Perc,
        Crash | Ride => SampleCategory::Cymbal,
        Bass => SampleCategory::Bass,
        Fx | Voice => SampleCategory::Other,
    }
}

/// The one-hit sounds of a folder and of the folders in it, each with its role and the kit it belongs to.
fn look(root: &Path, rate: f32) -> HashMap<PathBuf, HashMap<Role, Vec<PathBuf>>> {
    let mut kits: HashMap<PathBuf, HashMap<Role, Vec<PathBuf>>> = HashMap::new();
    let mut unnamed = Vec::new();
    let files = WalkDir::new(root).max_depth(16).into_iter().filter_map(Result::ok).take(MOST_FILES).filter(|e| e.file_type().is_file());
    for entry in files {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy();
        let audio = path.extension().is_some_and(|e| AUDIO.contains(&e.to_string_lossy().to_lowercase().as_str()));
        let inside = path.strip_prefix(root).unwrap_or(path);
        if !audio || name.starts_with('.') || inside.iter().any(|part| loops(&part.to_string_lossy())) || entry.metadata().is_ok_and(|m| m.len() > LARGEST) {
            continue;
        }
        match role_of(path, root) {
            Some(role) => kits.entry(home(path, root)).or_default().entry(role).or_default().push(path.to_path_buf()),
            None => unnamed.push(path.to_path_buf()),
        }
    }
    // Only when the names leave the kit without its heart are the other files listened to.
    if !kits.values().any(|kit| CORE.iter().all(|role| kit.contains_key(role))) {
        for path in unnamed.into_iter().take(LISTENED) {
            let Ok((left, _)) = load_source_sample(&path, rate) else { continue };
            if left.len() as f32 > 4.0 * rate {
                continue;
            }
            let heard = features::extract(&left, rate);
            let role = match features::classify(&heard, None) {
                SampleCategory::Kick => Kick,
                SampleCategory::Snare => Snare,
                SampleCategory::Clap => Clap,
                SampleCategory::Hihat => if left.len() as f32 > 0.35 * rate { Open } else { Closed },
                SampleCategory::Tom => Tom,
                SampleCategory::Perc => Perc,
                SampleCategory::Cymbal => Crash,
                SampleCategory::Bass => Bass,
                SampleCategory::Synth | SampleCategory::Other => Fx,
            };
            kits.entry(root.to_path_buf()).or_default().entry(role).or_default().push(path);
        }
    }
    kits
}

/// Gives a pad its loudness, `level` decibels over what its file has, and lets the closed hats stop the open one.
pub(crate) fn stand(pad: &mut DrumPad, role: Role, level: Option<f32>) {
    pad.performance.source_level = true;
    if let Some(db) = level {
        // The layer's own gain lifts what is too quiet in its file, the pad's volume turns down the rest.
        let gain = 10f32.powf(db / 20.0).clamp(0.02, 2.0);
        (pad.primary.gain, pad.volume) = (gain.max(1.0), gain.min(1.0));
    }
    match role {
        Closed => pad.performance.cut = 1,
        Open => pad.performance.cut_by = 1,
        _ => {}
    }
}

/// Makes a kit from the sounds of `root`; every time another one.
pub fn make(root: &Path, rate: f32, rng: &mut impl Rng) -> Result<FolderKit, String> {
    let kits = look(root, rate);
    let sounds = kits.values().flat_map(HashMap::values).map(Vec::len).sum();
    if sounds == 0 {
        return Err("No drum sounds in this folder".into());
    }
    // Sounds made for each other come from one kit; what it lacks comes from the others.
    let whole: Vec<&PathBuf> = kits.iter().filter(|(_, kit)| CORE.iter().all(|role| kit.contains_key(role))).map(|(path, _)| path).collect();
    let chosen = whole.choose(rng).map(|path| (*path).clone());
    let mut used = HashSet::new();
    let mut pads: Vec<DrumPad> = (0..BANK_PADS).map(DrumPad::new).collect();
    let mut levels = [None; BANK_PADS];
    // First every pad gets the sound it is for; only then do the empty ones take what is left of the others.
    for (index, second) in (0..BANK_PADS).map(|k| (k, false)).chain((0..BANK_PADS).map(|k| (k, true))) {
        if pads[index].sample.is_some() {
            continue;
        }
        let own = [PADS[index]];
        let ways = if second { instead(PADS[index]) } else { &own[..] };
        let places = ways.iter().flat_map(|&role| [chosen.as_ref().map(|home| (Some(home), role)), Some((None, role))]).flatten();
        'found: for (from, role) in places {
            let mut files: Vec<&PathBuf> = kits.iter().filter(|(home, _)| from.is_none_or(|f| f == *home))
                .filter_map(|(_, kit)| kit.get(&role)).flatten().filter(|f| !used.contains(*f)).collect();
            files.sort();
            for _ in 0..5 {
                let Some(&file) = files.choose(rng) else { break };
                files.retain(|f| *f != file);
                let Ok((left, right)) = load_source_sample(file, rate) else { continue };
                if left.len() as f32 > longest(role) * rate || strength(&left, &right, rate) < -60.0 {
                    continue;
                }
                used.insert(file.clone());
                levels[index] = Some(place(role) - strength(&left, &right, rate));
                let pad = &mut pads[index];
                pad.name = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                pad.sample_path = Some(file.to_string_lossy().into_owned());
                pad.category = category(role);
                (pad.sample, pad.right) = (Some(Arc::new(left)), Some(Arc::new(right)));
                break 'found;
            }
        }
    }
    if levels.iter().all(Option::is_none) {
        return Err("The sounds in this folder could not be read".into());
    }
    for (index, pad) in pads.iter_mut().enumerate() {
        pad.midi_note = default_note(index);
        stand(pad, PADS[index], levels[index]);
    }
    let from = chosen.as_deref().unwrap_or(root);
    let name = from.file_name().unwrap_or(from.as_os_str()).to_string_lossy().into_owned();
    Ok(FolderKit { pads, name, sounds })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;

    fn role(path: &str) -> Option<Role> {
        role_of(Path::new(path), Path::new("/kits"))
    }

    #[test]
    fn names_say_what_a_sound_is() {
        assert_eq!(role("/kits/Southside/Kicks/808 Mafia - Kick 2.wav"), Some(Kick));
        assert_eq!(role("/kits/Southside/808s/808 (Spinz).wav"), Some(Bass));
        assert_eq!(role("/kits/Southside/Snares/808 Mafia - Snare 1.wav"), Some(Snare));
        assert_eq!(role("/kits/Southside/Open Hats/OpenHat (Metro).wav"), Some(Open));
        assert_eq!(role("/kits/Drums/HiHats/Hat - Open.wav"), Some(Open));
        assert_eq!(role("/kits/Drums/Closed Hats/hat12.wav"), Some(Closed));
        assert_eq!(role("/kits/Drums/Snares + Claps + Rimshots/Clap 04.wav"), Some(Clap));
        assert_eq!(role("/kits/Crashes & Cymbals/Crash 1 (Zaytoven).wav"), Some(Crash));
        assert_eq!(role("/kits/Loose/BD_01.wav"), Some(Kick));
        assert_eq!(role("/kits/Loose/abdomen.wav"), None);
        assert!(loops("Drum Loop 7 - 142 BPM"));
        assert!(!loops("Kick (Loud)"));
        assert_eq!(home(Path::new("/kits/A/Kicks/k.wav"), Path::new("/kits")), Path::new("/kits/A"));
        assert_eq!(home(Path::new("/kits/Kicks/k.wav"), Path::new("/kits")), Path::new("/kits"));
    }

    /// A dying tone, twice as loud on the left.
    fn write(path: &Path, hz: f32, seconds: f32, level: f32) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let data: Vec<u8> = (0..(seconds * 48_000.0) as usize).flat_map(|n| {
            let t = n as f32 / 48_000.0;
            let x = (level * (-6.0 * t / seconds).exp() * (std::f32::consts::TAU * hz * t).sin() * 32_000.0) as i16;
            [x.to_le_bytes(), (x / 2).to_le_bytes()].concat()
        }).collect();
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + data.len() as u32).to_le_bytes());
        wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0\x80\xbb\0\0\0\xee\x02\0\x04\0\x10\0data");
        wav.extend((data.len() as u32).to_le_bytes());
        wav.extend(data);
        std::fs::write(path, wav).unwrap();
    }

    #[test]
    fn a_folder_becomes_a_kit() {
        let root = std::env::temp_dir().join(format!("ml-drums-folder-kit-{}", std::process::id()));
        for kit in ["North", "South"] {
            for (folder, hz, seconds, level) in [("Kicks", 55.0, 0.4, 0.9), ("Snares", 190.0, 0.3, 0.2), ("Closed Hats", 7000.0, 0.08, 0.9), ("Open Hats", 7000.0, 0.5, 0.9), ("808s", 45.0, 2.0, 0.5)] {
                for n in 1..=3 {
                    write(&root.join(kit).join(folder).join(format!("{kit} {n}.wav")), hz + n as f32, seconds, level);
                }
            }
        }
        write(&root.join("North/Drum Loops/Loop 1.wav"), 100.0, 1.0, 0.9);
        let mut rng = rand::rngs::StdRng::seed_from_u64(5);
        let kit = make(&root, 48_000.0, &mut rng).unwrap();
        assert_eq!(kit.sounds, 30);
        assert!(kit.name == "North" || kit.name == "South");
        for (pad, role) in kit.pads.iter().zip(PADS).filter(|(_, role)| [Kick, Snare, Closed, Open, Bass].contains(role)) {
            let path = pad.sample_path.as_deref().unwrap();
            assert!(path.contains(&kit.name) && !path.contains("Loop"), "{role:?}: {path}");
            assert!(pad.right.is_some(), "both channels stay");
            assert!((0.0..=1.0).contains(&pad.volume));
        }
        let paths: HashSet<_> = kit.pads.iter().filter_map(|p| p.sample_path.clone()).collect();
        assert_eq!(paths.len(), kit.pads.iter().filter(|p| p.sample_path.is_some()).count(), "no sound twice");
        // A hat as loud as the kick in its file stands far below it on the pads.
        let gain = |k: usize| kit.pads[k].volume * kit.pads[k].primary.gain;
        assert!(gain(6) < gain(0) * 0.6, "{} {}", gain(6), gain(0));
        assert_eq!((kit.pads[6].performance.cut, kit.pads[10].performance.cut_by), (1, 1));
        let other = make(&root, 48_000.0, &mut rng).unwrap();
        assert_ne!(other.pads.iter().map(|p| p.sample_path.clone()).collect::<Vec<_>>(), kit.pads.iter().map(|p| p.sample_path.clone()).collect::<Vec<_>>());
        std::fs::remove_dir_all(&root).unwrap();
        assert!(make(&root, 48_000.0, &mut rng).is_err());
    }

    /// AQUILA_KIT: a folder on this computer to try it on.
    #[test]
    fn a_real_folder_when_requested() {
        let Ok(folder) = std::env::var("AQUILA_KIT") else { return };
        let started = std::time::Instant::now();
        let kit = make(Path::new(&folder), 48_000.0, &mut rand::rng()).unwrap();
        println!("{} ({} sounds) in {:.1} s", kit.name, kit.sounds, started.elapsed().as_secs_f32());
        for (pad, role) in kit.pads.iter().zip(PADS) {
            println!("{:3} {role:?}: {} x{:.2}", pad.midi_note, pad.name, pad.volume * pad.primary.gain);
        }
    }
}
