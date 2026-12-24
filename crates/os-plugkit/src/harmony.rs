// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Voicings shared by ML Wave and ML Vocoder.
const SCALES: [[i16; 7]; 5] = [
    [0, 2, 4, 5, 7, 9, 11],
    [0, 2, 3, 5, 7, 8, 10],
    [0, 2, 3, 5, 7, 9, 10],
    [0, 2, 4, 5, 7, 9, 10],
    [0, 2, 3, 5, 7, 8, 11],
];
const SHAPES: [&[i16]; 15] = [
    &[0, 4, 7],
    &[0, 3, 7],
    &[0, 3, 6],
    &[0, 4, 8],
    &[0, 2, 7],
    &[0, 5, 7],
    &[0, 4, 7, 11],
    &[0, 3, 7, 10],
    &[0, 4, 7, 10],
    &[0, 3, 6, 10],
    &[0, 4, 7, 14],
    &[0, 3, 7, 14],
    &[0, 4, 7, 11, 14],
    &[0, 3, 7, 10, 14],
    &[0, 7],
];
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Harmony {
    pub on: bool,
    pub key: i16,
    pub scale: usize,
    pub shape: usize,
    pub inversion: usize,
}
impl Harmony {
    pub fn tones(self, note: u8) -> ([u8; 5], usize) {
        let mut notes = [0; 5];
        if !self.on {
            notes[0] = note;
            return (notes, 1);
        }
        let scale = SCALES[self.scale.min(SCALES.len() - 1)];
        let relative = note as i16 - self.key;
        let degree = scale
            .iter()
            .rposition(|&step| step <= relative.rem_euclid(12))
            .unwrap();
        let octave = self.key + 12 * relative.div_euclid(12);
        let mut pitches = [0i16; 5];
        let count = if self.shape < 2 {
            let count = 3 + self.shape;
            for (i, pitch) in pitches[..count].iter_mut().enumerate() {
                let d = degree + 2 * i;
                *pitch = octave + scale[d % 7] + 12 * (d / 7) as i16;
            }
            count
        } else {
            let offsets = SHAPES[(self.shape - 2).min(SHAPES.len() - 1)];
            for (pitch, interval) in pitches.iter_mut().zip(offsets) {
                *pitch = octave + scale[degree] + interval;
            }
            offsets.len()
        };
        for _ in 0..self.inversion.min(count - 1) {
            pitches[..count].rotate_left(1);
            while pitches[count - 1] <= pitches[count - 2] {
                pitches[count - 1] += 12;
            }
        }
        // Keep the whole voicing inside MIDI's limits at either end of the keyboard.
        while pitches[count - 1] > 127 {
            for pitch in &mut pitches[..count] {
                *pitch -= 12;
            }
        }
        while pitches[0] < 0 {
            for pitch in &mut pitches[..count] {
                *pitch += 12;
            }
        }
        for (out, pitch) in notes.iter_mut().zip(pitches) {
            *out = pitch as u8;
        }
        (notes, count)
    }
}
