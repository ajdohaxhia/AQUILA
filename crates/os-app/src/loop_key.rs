// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The key of a loop, from its file's name or its sound, and how far it is from the song's.

use crate::{app::State, harmony::ROOTS};

/// `minor` is not known where a name gives a root alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Key {
    pub root: u8,
    pub minor: Option<bool>,
}

impl Key {
    /// The key that the file's name tells: "Am", "F# min", "Bbmaj", and a bare "C" beside a tempo.
    pub fn named(path: &str) -> Option<Key> {
        let stem = std::path::Path::new(path).file_stem()?.to_str()?;
        let words: Vec<&str> = stem.split(|c: char| !c.is_alphanumeric() && !matches!(c, '#' | '♯' | '♭')).filter(|w| !w.is_empty()).collect();
        let mode = |word: &str| match word.to_lowercase().as_str() {
            "min" | "minor" => Some(true),
            "maj" | "major" => Some(false),
            _ => None,
        };
        let tempo = |word: &&str| {
            let digits = word.to_lowercase().trim_end_matches("bpm").parse::<f64>();
            digits.is_ok_and(|bpm| (50.0..=220.0).contains(&bpm)) || word.eq_ignore_ascii_case("bpm")
        };
        let a_loop = words.iter().any(tempo);
        words.iter().enumerate().find_map(|(i, word)| {
            let mut letters = word.chars();
            let natural = match letters.next()? {
                'C' => 0,
                'D' => 2,
                'E' => 4,
                'F' => 5,
                'G' => 7,
                'A' => 9,
                'B' => 11,
                _ => return None,
            };
            let rest = letters.as_str();
            let (bent, rest) = match rest.chars().next() {
                Some('#' | '♯') => (1, &rest[rest.chars().next()?.len_utf8()..]),
                Some('b' | '♭') => (11, &rest[rest.chars().next()?.len_utf8()..]),
                _ => (0, rest),
            };
            let key = |minor| Some(Key { root: (natural + bent) % 12, minor });
            if let Some(minor) = mode(rest) {
                return key(Some(minor));
            }
            // Short forms are words too ("Am I", "A Drum"): only among a loop's other marks.
            match rest {
                "m" if a_loop || i + 1 == words.len() => key(Some(true)),
                "M" if a_loop => key(Some(false)),
                "" => match words.get(i + 1).and_then(|next| mode(next)) {
                    Some(minor) => key(Some(minor)),
                    None if a_loop && (bent != 0 || i.checked_sub(1).and_then(|k| words.get(k)).is_some_and(tempo) || words.get(i + 1).is_some_and(tempo)) => key(None),
                    None => None,
                },
                _ => None,
            }
        })
    }

    /// The key that is heard, where it is plain: drums and single notes have none.
    pub fn heard(sample: &os_engine::Sample) -> Option<Key> {
        let chroma = os_dsp::snaptune::chroma_profile(&sample.left, &sample.right, sample.rate);
        let key = os_dsp::snaptune::estimate_key_with_confidence(chroma);
        Self::from_facts(chroma, key)
    }

    /// The key from an already-computed chroma profile and key estimate, rejecting flat/noisy audio such as drums.
    pub(crate) fn from_facts(chroma: [f64; 12], key: Option<(u8, u8, f64)>) -> Option<Key> {
        let (root, mode, sure) = key?;
        // Of twelve notes a melody or chords leave five nearly silent; noise fills them all alike.
        let mut notes = chroma;
        notes.sort_by(|a, b| b.total_cmp(a));
        let in_key = notes[..7].iter().sum::<f64>() / notes.iter().sum::<f64>().max(f64::MIN_POSITIVE);
        (sure >= 0.6 && in_key >= 0.85).then_some(Key { root, minor: Some(mode == 2) })
    }

    /// The song's, once it has one.
    pub fn of_song(s: &State) -> Option<Key> {
        s.project.harmony?;
        let harmony = &s.piano.harmony;
        let thirds = harmony.interval_mask() & 0b11000;
        (thirds != 0).then_some(Key { root: harmony.root % 12, minor: Some(thirds & 0b1000 != 0) })
    }

    /// The root of the major key with the same notes.
    fn major(self, or_minor: bool) -> u8 {
        (self.root + if self.minor.unwrap_or(or_minor) { 3 } else { 0 }) % 12
    }

    /// The nearest way to the notes of `song`, from 6 semitones down to 5 up.
    pub fn semitones_to(self, song: Key) -> i32 {
        let minor = song.minor.unwrap_or(false);
        let up = (i32::from(song.major(minor)) - i32::from(self.major(minor))).rem_euclid(12);
        if up >= 6 { up - 12 } else { up }
    }

    /// As a musician writes it: "F#m".
    pub fn short(self) -> String {
        format!("{}{}", ROOTS[usize::from(self.root) % 12], if self.minor == Some(true) { "m" } else { "" })
    }

    /// As shown in the bottom status bar: "D# minor", "D# major".
    pub fn long(self) -> String {
        let root = ROOTS[usize::from(self.root) % 12];
        match self.minor {
            Some(true) => format!("{root} minor"),
            Some(false) => format!("{root} major"),
            None => root.to_owned(),
        }
    }

    /// The number on the wheel that DJs mix by: neighbours go together.
    pub fn wheel(self) -> String {
        let minor = self.minor.unwrap_or(false);
        format!("{}{}", (u16::from(self.major(minor)) * 7 + 7) % 12 + 1, if minor { 'A' } else { 'B' })
    }

    /// The song's harmony in this key.
    pub fn harmony(self) -> (u8, u8, u8) {
        (self.root, if self.minor == Some(true) { 73 } else { 67 }, 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(root: u8, minor: bool) -> Key {
        Key { root, minor: Some(minor) }
    }

    #[test]
    fn names_tell_keys_and_plain_words_do_not() {
        for (name, found) in [
            ("Pad_120bpm_Am.wav", Some(key(9, true))),
            ("CYM - 140 BPM F# Min.wav", Some(key(6, true))),
            ("Keys Bbmaj 92.wav", Some(key(10, false))),
            ("lead C#minor.wav", Some(key(1, true))),
            ("Guitar E Major.wav", Some(key(4, false))),
            ("Bass_G♭m_128.wav", Some(key(6, true))),
            ("Pluck 124 D.wav", Some(Key { root: 2, minor: None })),
            ("Synth_Eb_100.wav", Some(Key { root: 3, minor: None })),
            ("Loop Em.wav", Some(key(4, true))),
            ("Am I Dreaming.wav", None),
            ("A Drum Loop.wav", None),
            ("Break 90 BPM.wav", None),
            ("Drums B 2.wav", None),
        ] {
            assert_eq!(Key::named(name), found, "{name}");
        }
    }

    #[test]
    fn keys_go_the_nearest_way_and_relatives_stay() {
        assert_eq!(key(9, true).semitones_to(key(0, false)), 0, "A minor has the notes of C major");
        assert_eq!(key(9, true).semitones_to(key(2, true)), 5);
        assert_eq!(key(0, false).semitones_to(key(11, false)), -1);
        assert_eq!(key(0, false).semitones_to(key(6, false)), -6);
        assert_eq!(Key { root: 9, minor: None }.semitones_to(key(0, true)), 3, "a bare root goes to the song's root");
        for (from, to) in (0..24).flat_map(|a| (0..24).map(move |b| (a, b))) {
            let (from, to) = (key(from % 12, from > 11), key(to % 12, to > 11));
            let by = from.semitones_to(to);
            assert!((-6..=5).contains(&by));
            let moved = Key { root: (i32::from(from.root) + by).rem_euclid(12) as u8, ..from };
            assert_eq!(moved.semitones_to(to), 0);
        }
        assert_eq!([key(0, false), key(9, true), key(11, false), key(6, true)].map(Key::wheel), ["8B", "8A", "1B", "11A"]);
        assert_eq!(key(6, true).short(), "F#m");
        assert_eq!(key(3, true).long(), "D# minor");
        assert_eq!(key(3, false).long(), "D# major");
        assert_eq!(Key::named("92 D#m Chick Fila.wav"), Some(key(3, true)));
        assert_eq!(Key::named("86 BPM D# Maj.wav"), Some(key(3, false)));
        assert_eq!(Key::named("90bpm_Cmin.wav"), Some(key(0, true)));
    }

    /// Four chords of each key, as a pad or an organ gives them, and drums.
    #[test]
    fn chords_are_heard_in_their_key_and_drums_in_none() {
        let rate = 44_100;
        let play = |chords: &[[i32; 3]]| {
            let mut out = Vec::new();
            for chord in chords {
                for i in 0..rate {
                    let t = i as f32 / rate as f32;
                    let note = |key: i32, partial: i32| (std::f32::consts::TAU * 440.0 * 2f32.powf((key - 69) as f32 / 12.0) * partial as f32 * t).sin() / (partial * partial) as f32;
                    out.push(chord.iter().map(|k| (1..5).map(|p| note(*k, p)).sum::<f32>()).sum::<f32>() * 0.1);
                }
            }
            out
        };
        let sample = |x: Vec<f32>| os_engine::Sample { left: x.clone(), right: x, rate };
        for root in 0..12 {
            let at = |steps: [i32; 3]| steps.map(|k| 48 + root + k);
            let major = play(&[at([0, 4, 7]), at([9, 12, 16]), at([5, 9, 12]), at([7, 11, 14])]);
            assert_eq!(Key::heard(&sample(major)).map(|k| k.semitones_to(key(root as u8, false))), Some(0), "major {root}");
            let minor = play(&[at([0, 3, 7]), at([8, 12, 15]), at([5, 8, 12]), at([10, 14, 17])]);
            assert_eq!(Key::heard(&sample(minor)).map(|k| k.semitones_to(key(root as u8, true))), Some(0), "minor {root}");
        }
        let mut seed = 7u32;
        let drums = (0..rate * 4).map(|i| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let (beat, noise) = (i % (rate / 2), (seed >> 8) as f32 / 8_388_608.0 - 1.0);
            let t = beat as f32 / rate as f32;
            (std::f32::consts::TAU * (50.0 * t + 8.0 * (1.0 - (-30.0 * t).exp()))).sin() * (-9.0 * t).exp() * 0.6 + noise * (-25.0 * t).exp() * 0.3
        });
        assert_eq!(Key::heard(&sample(drums.collect())), None);
    }
}
