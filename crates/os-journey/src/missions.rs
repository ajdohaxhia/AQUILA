// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the exercises, the people who want something, and the record with a song of every month ask of a song. The jobs of
//! the scenes themselves are older and looked at by hand (`story::week` in the program); their lines stand in the texts.

use crate::board::Ask::{self, *};
use crate::story::{EXERCISE, REQUEST, SONG, WEEKS};

/// Ten minutes with one thing.
pub const EXERCISES: [&[Ask]; WEEKS] = [
    &[Starts, Bars(2), Hits(2)], &[Speed, Sounds(2)], &[Bars(4), Same, Change(4)], &[Bars(4), Leave],
    &[Bars(2), Many(8), Forces(2)], &[Sounds(2), Hole], &[Low(4), OneNote], &[Less(5), Sounds(3), Bars(4)],
    &[Black, Notes(5), Long(2)], &[Key, Notes(4), Home], &[Bars(2), Notes(4), Pause], &[Voice],
    &[Bright, Dark], &[Chords(2), Fit], &[Chords(3), Common], &[Low(4), Notes(6), Sounds(2)],
    &[Tapes(2)], &[Takes(2)], &[Tuned], &[Words(4)],
    &[Parts(2)], &[Grow], &[Line, Bars(4)], &[Parts(3), Secs(45, 600)],
    &[Sounds(3), Levels(3)], &[Aside(2)], &[Eq(1), Low(4)], &[Comp],
    &[Room], &[Echo, Notes(3), Rest(2)], &[Older], &[Limit],
    &[Voice], &[Set(2)], &[Played(1)], &[Set(3), Played(2)],
    &[Wav], &[Pieces(2)], &[Less(2), Bars(4), Export(4)], &[Notes(8)],
    &[First], &[Few(6), Bars(4), Long(4)], &[Today], &[Title, Author, Wav],
    &[Notes(8), Again(4)], &[Sounds(4), Less(6)], &[Notes(6), Rest(2)], &[Secs(120, 900)],
];

/// Somebody in Milan who wants a piece of music.
pub const REQUESTS: [&[Ask]; WEEKS] = [
    &[Tempo(60, 85), Less(2)], &[Tempo(92, 100), Beats], &[Tempo(60, 90), Beats, Change(8)], &[Tempo(50, 80), NoDrums, Secs(15, 120)],
    &[Tempo(80, 105), Forces(3), Secs(15, 120)], &[Off(4), Hole, NoVoice], &[Tempo(112, 132), Beats, Low(8)], &[Major, Tempo(80, 112), Secs(20, 150)],
    &[Notes(5), Few(10), Steps], &[Tempo(55, 85), NoDrums, Home], &[Bars(4), Sounds(2), Pause], &[Notes(4), Few(8), Secs(2, 15)],
    &[Chords(4), Minor, Secs(20, 60)], &[Three, Chords(4), Major], &[Tempo(50, 80), NoDrums, Chords(4), Near], &[Thin(4), NoVoice, Secs(15, 60)],
    &[Major, Tempo(55, 85), Thin(5)], &[Voice, Secs(15, 150)], &[Chords(4), Long(4), NoVoice, Secs(60, 240)], &[Tempo(55, 95), Minor, Words(4)],
    &[Parts(3), Secs(60, 240)], &[Turn(10), Secs(18, 60)], &[Line, Turn(10), Secs(11, 40)], &[Three, Major, Secs(60, 240)],
    &[NoDrums, NoVoice, Thin(4), Secs(60, 300)], &[Aside(2), Across, Secs(20, 240)], &[Tempo(100, 130), Sounds(3), NoLow], &[Tempo(120, 134), EveryBeat, Duck, Secs(60, 480)],
    &[Tempo(50, 85), NoDrums, Verb], &[Few(16), Echo, Secs(15, 180)], &[Minor, Secs(6, 25)], &[Secs(3, 12), Sounds(3), Limit],
    &[Voice, Mend, Secs(3, 90)], &[Three, Chords(4), NoVoice], &[EveryBeat, Empty, Secs(20, 240)], &[Secs(8, 60), Major, Home],
    &[NoVoice, Thin(6), Secs(60, 300)], &[Pieces(4), Sounds(3)], &[Major, Tempo(88, 116), Both], &[NoVoice, Thin(5), Secs(120, 480)],
    &[Tempo(92, 100), Beats, Sounds(5)], &[Major, Notes(4), Few(8), Secs(3, 20)], &[Voice, Words(4), Secs(20, 240)], &[Less(5), Sounds(2), Bars(8)],
    &[Minor, Bare(4), Secs(15, 90)], &[Voice, Major, Home], &[Tempo(55, 85), Line, Secs(60, 300)], &[Tempo(60, 85), Less(2)],
];

/// The song of each month that goes on the record: what one has learned by then.
pub const SONGS: [&[Ask]; 12] = [
    &[Title, Sounds(3), Export(30)], &[Title, Low(4), Export(45)], &[Title, Notes(12), Home, Export(60)], &[Title, Sounds(4), Chords(4), Export(60)],
    &[Title, Voice, Words(4), Export(75)], &[Title, Parts(4), Export(120)], &[Title, Levels(3), Eq(2), Export(120)], &[Title, Verb, Limit, Export(120), Wav],
    &[Title, Set(1), Export(120)], &[Title, Author, Export(120)], &[Title, Author, Parts(4), Export(150)], &[Title, Author, Empty, Export(120)],
];

/// What a part of a week (from 0) asks for; nothing where the texts say it.
pub fn asks(week: usize, part: usize) -> &'static [Ask] {
    match part {
        EXERCISE => EXERCISES.get(week).copied().unwrap_or(&[]),
        REQUEST => REQUESTS.get(week).copied().unwrap_or(&[]),
        SONG => SONGS.get(week / 4).copied().unwrap_or(&[]),
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No list asks for what cannot be together.
    #[test]
    fn everything_that_is_asked_for_can_be_in_one_song() {
        let all = EXERCISES.iter().chain(&REQUESTS).chain(&SONGS);
        for (k, list) in all.enumerate() {
            assert!(!list.is_empty() && list.len() <= 5, "list {k}");
            let has = |f: fn(&Ask) -> bool| list.iter().any(f);
            let most = |f: fn(&Ask) -> Option<u32>| list.iter().filter_map(f).max();
            for a in *list { if let Tempo(a, b) | Secs(a, b) = *a { assert!(a < b && b <= 900, "list {k}"); } }
            assert!(!(has(|a| matches!(a, NoDrums)) && has(|a| matches!(a, EveryBeat | Beats | Bare(_) | Forces(_) | Many(_)))), "list {k}: drums");
            assert!(!(has(|a| matches!(a, NoVoice)) && has(|a| matches!(a, Voice | Words(_) | Takes(_) | Tuned | Pieces(_)))), "list {k}: a voice");
            assert!(!(has(|a| matches!(a, NoLow)) && has(|a| matches!(a, Low(_) | OneNote))), "list {k}: low notes");
            assert!(!(has(|a| matches!(a, Major)) && has(|a| matches!(a, Minor))), "list {k}: the key");
            assert!(!(has(|a| matches!(a, Hole)) && has(|a| matches!(a, Beats | EveryBeat))), "list {k}: every beat and a hole");
            if let (Some(most), Some(least)) = (most(|a| match a { Less(n) => Some(*n), _ => None }), most(|a| match a { Sounds(n) => Some(*n), _ => None })) { assert!(least <= most, "list {k}: sounds"); }
            if let (Some(most), Some(least)) = (most(|a| match a { Few(n) => Some(*n), _ => None }), most(|a| match a { Notes(n) => Some(*n), _ => None })) { assert!(least <= most, "list {k}: notes"); }
            if let (Some(at), Some(long)) = (most(|a| match a { Turn(n) => Some(*n), _ => None }), most(|a| match a { Secs(_, n) => Some(*n), _ => None })) { assert!(at < long, "list {k}: the turn"); }
            // Chords have three notes at once.
            if has(|a| matches!(a, Chords(_))) { assert!(most(|a| match a { Thin(n) => Some(*n), _ => None }).is_none_or(|n| n >= 3), "list {k}: thin chords"); }
        }
        // The first and the last who wants something is the same, and wants the same.
        assert_eq!(REQUESTS[0], REQUESTS[WEEKS - 1]);
    }
}
