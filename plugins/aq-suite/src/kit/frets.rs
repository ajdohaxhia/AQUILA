// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A guitar's neck: on which string a note lies, how a hand grips a chord, and how the other hand strums it.

/// The open strings, from the lowest.
pub const OPEN: [u8; 6] = [40, 45, 50, 55, 59, 64];
const NOBODY: u8 = u8::MAX;
/// A string that is not played.
pub const MUTED: u8 = 0;

pub const CHORDS: [&str; 9] = ["Off", "Major", "Minor", "7", "Minor 7", "Major 7", "Sus 4", "Add 9", "Power"];
/// Above the root; the third comes second.
const TONES: [&[u8]; 9] = [&[0], &[0, 4, 7], &[0, 3, 7], &[0, 4, 7, 10], &[0, 3, 7, 10], &[0, 4, 7, 11], &[0, 5, 7], &[0, 4, 7, 2], &[0, 7]];

/// The string a single note is played on: where it lies lowest on the neck, above the capo.
pub fn string_of(key: u8, capo: u8) -> usize {
    OPEN.iter().rposition(|open| open + capo <= key).unwrap_or(0)
}

/// The keys of the six strings when a hand grips this chord on this root, as low on the neck as it can.
pub fn grip(root: u8, chord: usize, capo: u8) -> [u8; 6] {
    let (tones, root) = (TONES[chord.min(TONES.len() - 1)], root % 12);
    let open = |s: usize| OPEN[s] + capo;
    // The bass plays the root on one of the three low strings.
    let (bass, at) = (0..3).map(|s| (s, (0..12).find(|f| (open(s) + f) % 12 == root).unwrap_or(0))).min_by_key(|(s, f)| (*f, *s)).expect("three strings");
    // A power chord is its three low strings.
    let tone = |s: usize, fret: u8| if tones.len() == 2 && s > bass + 2 { None } else { tones.iter().position(|t| (open(s) + fret) % 12 == (root + t) % 12) };
    // Close to the nut open strings ring along; elsewhere a finger lies across all of them.
    let near = if tones.len() == 2 { (at, at + 2) } else if at == 0 || at == 3 { (0, 4) } else { (at, at + 3) };
    let mut best = ([NOBODY; 6], f32::INFINITY);
    let mut frets = [0u8; 6];
    frets[bass] = at;
    fn search(s: usize, frets: &mut [u8; 6], has: u32, cost: f32, all: u32, range: (u8, u8), bass: usize, tone: &dyn Fn(usize, u8) -> Option<usize>, best: &mut ([u8; 6], f32)) {
        if s == 6 {
            // The fifth is the one nobody misses.
            let missing = all & !has;
            let cost = cost + 10.0 * (missing & !4).count_ones() as f32 + 5.0 * (missing >> 2 & 1) as f32;
            if cost < best.1 { *best = (*frets, cost); }
            return;
        }
        for fret in range.0..=range.1 {
            let Some(t) = tone(s, fret) else { continue };
            // A third twice, or deep in the bass, makes it thick; a hand would rather stay close.
            let twice = if t == 1 && has >> 1 & 1 == 1 { 0.35 } else { 0.0 };
            let deep = if t == 1 && s == bass + 1 { 0.5 } else { 0.0 };
            frets[s] = fret;
            search(s + 1, frets, has | 1 << t, cost + twice + deep + 0.12 * f32::from(fret - range.0), all, range, bass, tone, best);
        }
        // Or nobody plays it.
        frets[s] = NOBODY;
        search(s + 1, frets, has, cost + 3.0, all, range, bass, tone, best);
    }
    // A hand stretches when a note of the chord is out of its reach.
    for range in [near, (near.0.saturating_sub(1), near.1), (near.0.saturating_sub(1), near.1 + 1)] {
        search(bass + 1, &mut frets, 1, 0.0, (1 << tones.len()) - 1, range, bass, &tone, &mut best);
        if best.1 < 5.0 { break; }
    }
    std::array::from_fn(|s| if s < bass || best.0[s] == NOBODY { MUTED } else { open(s) + best.0[s] })
}

/// What the right hand does for a bar of sixteen steps while the keys are down.
pub const RHYTHMS: [&str; 9] = ["Once", "Quarters", "Eighths", "Folk", "Ballad", "Pop", "Reggae", "Arpeggio", "Travis"];

/// Whether string `s` is played on step `k`, how hard, and whether the hand goes up.
pub fn stroke(rhythm: usize, k: u32, s: usize, lowest: usize) -> Option<(f32, bool)> {
    if rhythm == 0 { return (k % 16 == 0).then_some((1.0, false)); }
    let line: &[u8; 16] = match rhythm {
        1 => b"D...d...D...d...",
        2 => b"D.u.d.u.D.u.d.u.",
        3 => b"D...d.u...u.d.u.",
        4 => b"D.......d...d.u.",
        5 => b"D..d..u...d.d.u.",
        // A bass note, and the chord off the beat.
        6 => b"b.U...U.B.U...U.",
        7 => b"b.3.2.1.2.3.2.3.",
        _ => b"p...B.2.b.3.B.1.",
    };
    match line[(k % 16) as usize] {
        b'D' => Some((1.0, false)),
        b'd' => Some((0.72, false)),
        // Going up the hand catches the high strings.
        b'u' if s >= 2 => Some((0.62, true)),
        b'U' if s >= 1 => Some((0.85, true)),
        // The thumb has the two lowest strings of the chord, in turn.
        b'b' => (s == lowest).then_some((1.0, false)),
        b'B' => (s == (lowest + 1).min(3)).then_some((0.85, false)),
        // And sometimes pinches the highest with them.
        b'p' => (s == lowest || s == 5).then_some((0.95, false)),
        d @ b'1'..=b'6' => (s == 6 - usize::from(d - b'0')).then_some((0.72, false)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frets(root: u8, chord: usize, capo: u8) -> String {
        grip(root, chord, capo).iter().zip(OPEN).map(|(k, open)| if *k == MUTED { "x".into() } else { (k - open).to_string() }).collect()
    }

    #[test]
    fn the_first_chords_everybody_learns() {
        for (root, chord, want) in [
            (48, 1, "x32010"), (50, 1, "xx0232"), (40, 1, "022100"), (43, 1, "320003"), (45, 1, "x02220"), (41, 1, "133211"),
            (45, 2, "x02210"), (40, 2, "022000"), (50, 2, "xx0231"), (47, 2, "x24432"), (46, 1, "x13331"), (42, 1, "244322"), (40, 8, "022xxx"), (45, 8, "x022xx"), (43, 8, "355xxx"),
        ] {
            assert_eq!(frets(root, chord, 0), want, "{root} {}", CHORDS[chord]);
        }
        // With a capo on the third fret, E flat is gripped as C.
        assert_eq!(frets(51, 1, 3), "x65343");
    }

    #[test]
    fn every_chord_has_all_its_notes_and_its_root_in_the_bass() {
        for root in 0..12 {
            for chord in 1..CHORDS.len() {
                for capo in 0..8 {
                    let keys = grip(60 + root, chord, capo);
                    let low = keys.iter().find(|k| **k != MUTED).unwrap();
                    assert_eq!(low % 12, root, "{} on {root}, capo {capo}", CHORDS[chord]);
                    for (i, t) in TONES[chord].iter().enumerate() { assert!(i == 2 && TONES[chord].len() > 3 || keys.iter().any(|k| *k != MUTED && k % 12 == (root + t) % 12), "{} on {root}, capo {capo}: {keys:?}", CHORDS[chord]); }
                    assert!(keys.iter().zip(OPEN).all(|(k, open)| *k == MUTED || *k >= open + capo));
                }
            }
        }
    }

    #[test]
    fn each_rhythm_plays_every_string_it_should() {
        for rhythm in 0..RHYTHMS.len() {
            let strokes = (0..16).flat_map(|k| (0..6).filter_map(move |s| stroke(rhythm, k, s, 0))).count();
            assert!(strokes >= 6, "{}: {strokes}", RHYTHMS[rhythm]);
        }
    }
}
