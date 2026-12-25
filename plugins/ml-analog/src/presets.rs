// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! The factory presets of ML Analog, kept as files in `crates/os-session/factory-presets/ML Analog`:
//! `AQUILA_WRITE_PRESETS=1` with these tests writes them.

use aquila_synths::proof::{Key, Presets, demo, presets};

use super::Analog;

pub const PRESETS: Presets = &[
    ("Default", &[]),
    ("Bass/Round", &[("two_level", "0"), ("sub", "60"), ("cutoff", "140 Hz"), ("drive", "35"), ("amount", "45"), ("f_decay", "400 ms"), ("f_sustain", "25"), ("sustain", "85"), ("release", "120 ms"), ("mode", "Legato"), ("chorus", "Off"), ("output", "1")]),
    ("Bass/Rubber", &[("one_wave", "Pulse"), ("one_width", "35"), ("two_level", "0"), ("cutoff", "160 Hz"), ("resonance", "45"), ("amount", "50"), ("f_attack", "3 ms"), ("f_decay", "260 ms"), ("f_sustain", "5"), ("release", "90 ms"), ("mode", "Legato"), ("glide", "45 ms"), ("chorus", "Off"), ("output", "3")]),
    ("Bass/Acid", &[("two_level", "0"), ("one_level", "100"), ("cutoff", "130 Hz"), ("resonance", "82"), ("drive", "55"), ("amount", "58"), ("touch", "70"), ("track", "20"), ("f_decay", "220 ms"), ("f_sustain", "0"), ("sustain", "90"), ("release", "40 ms"), ("mode", "Legato"), ("glide", "60 ms"), ("chorus", "Off"), ("output", "3")]),
    ("Bass/Two against each other", &[("two_fine", "22"), ("two_level", "80"), ("sub", "30"), ("cutoff", "420 Hz"), ("resonance", "5"), ("amount", "0"), ("drive", "50"), ("unison", "2"), ("detune", "45"), ("spread", "30"), ("drift", "50"), ("sustain", "100"), ("release", "150 ms"), ("mode", "Mono"), ("chorus", "Off"), ("output", "2")]),
    ("Bass/Deep sine", &[("one_wave", "Sine"), ("one_level", "100"), ("two_level", "0"), ("cutoff", "1 kHz"), ("amount", "0"), ("drive", "50"), ("sustain", "100"), ("release", "140 ms"), ("mode", "Mono"), ("glide", "50 ms"), ("chorus", "Off"), ("output", "1")]),
    ("Bass/Moving eighths", &[("two_wave", "Pulse"), ("two_width", "30"), ("two_tune", "-12"), ("cutoff", "210 Hz"), ("resonance", "42"), ("amount", "0"), ("drive", "40"), ("lfo", "Saw"), ("beat", "1/8"), ("lfo_filter", "72"), ("sustain", "100"), ("release", "120 ms"), ("mode", "Mono"), ("chorus", "Off"), ("output", "2")]),
    ("Lead/Torn", &[("one_level", "0"), ("two_level", "90"), ("sync", "On"), ("two_tune", "7"), ("sweep", "28"), ("cutoff", "6 kHz"), ("amount", "10"), ("f_decay", "700 ms"), ("f_sustain", "20"), ("sustain", "95"), ("mode", "Legato"), ("glide", "50 ms"), ("release", "200 ms")]),
    ("Lead/Square", &[("one_wave", "Pulse"), ("two_wave", "Pulse"), ("two_tune", "12"), ("two_level", "25"), ("filter", "Low 12"), ("cutoff", "2.2 kHz"), ("amount", "15"), ("lfo", "Sine"), ("rate", "5.5"), ("delay", "500 ms"), ("lfo_pitch", "24"), ("sustain", "95"), ("mode", "Legato"), ("glide", "70 ms"), ("release", "180 ms"), ("chorus", "Off")]),
    ("Lead/Wall", &[("unison", "7"), ("detune", "38"), ("spread", "90"), ("two_tune", "12"), ("two_level", "40"), ("cutoff", "9 kHz"), ("amount", "10"), ("sustain", "95"), ("release", "250 ms"), ("chorus", "Off"), ("output", "1")]),
    ("Lead/Whistle", &[("one_level", "0"), ("two_level", "0"), ("noise", "14"), ("resonance", "100"), ("drive", "0"), ("cutoff", "262 Hz"), ("track", "100"), ("amount", "0"), ("touch", "0"), ("lfo", "Sine"), ("rate", "5.2"), ("delay", "400 ms"), ("lfo_pitch", "26"), ("attack", "40 ms"), ("sustain", "100"), ("release", "220 ms"), ("mode", "Legato"), ("glide", "90 ms"), ("output", "6")]),
    ("Lead/Hollow", &[("one_wave", "Triangle"), ("two_wave", "Pulse"), ("two_width", "20"), ("two_tune", "12"), ("two_level", "30"), ("cutoff", "3 kHz"), ("resonance", "35"), ("amount", "20"), ("f_attack", "40 ms"), ("sustain", "90"), ("mode", "Mono"), ("glide", "60 ms"), ("output", "3")]),
    ("Pad/Warm", &[("unison", "2"), ("detune", "30"), ("drift", "45"), ("cutoff", "700 Hz"), ("amount", "18"), ("f_attack", "1.5 s"), ("f_sustain", "60"), ("attack", "900 ms"), ("sustain", "90"), ("release", "2.2 s"), ("chorus", "II"), ("output", "3")]),
    ("Pad/Breathing width", &[("one_wave", "Pulse"), ("two_wave", "Pulse"), ("two_tune", "-12"), ("lfo", "Triangle"), ("rate", "0.35"), ("lfo_width", "75"), ("cutoff", "1.4 kHz"), ("amount", "12"), ("attack", "600 ms"), ("sustain", "95"), ("release", "1.8 s")]),
    ("Pad/Slow opening", &[("cutoff", "180 Hz"), ("resonance", "32"), ("amount", "52"), ("f_attack", "4 s"), ("f_decay", "3 s"), ("f_sustain", "70"), ("attack", "400 ms"), ("sustain", "100"), ("release", "3 s"), ("f_release", "3 s"), ("two_tune", "-12"), ("chorus", "II"), ("output", "2")]),
    ("Pad/Air", &[("one_wave", "Triangle"), ("two_wave", "Triangle"), ("two_tune", "12"), ("noise", "60"), ("filter", "Band"), ("cutoff", "1.8 kHz"), ("resonance", "25"), ("amount", "0"), ("track", "60"), ("attack", "1.2 s"), ("sustain", "100"), ("release", "2.5 s"), ("chorus", "I+II"), ("output", "7")]),
    ("Pad/Glass", &[("one_wave", "Sine"), ("two_wave", "Sine"), ("two_tune", "19"), ("two_fine", "0"), ("two_level", "35"), ("cross", "22"), ("cutoff", "8 kHz"), ("amount", "0"), ("attack", "300 ms"), ("sustain", "80"), ("release", "3 s"), ("chorus", "II"), ("output", "1")]),
    ("Strings/Machine", &[("two_tune", "12"), ("two_level", "50"), ("filter", "Low 12"), ("cutoff", "5 kHz"), ("resonance", "0"), ("amount", "0"), ("unison", "2"), ("detune", "22"), ("spread", "80"), ("attack", "180 ms"), ("sustain", "100"), ("release", "700 ms"), ("chorus", "II")]),
    ("Strings/Low and slow", &[("one_tune", "-12"), ("two_fine", "11"), ("cutoff", "950 Hz"), ("amount", "15"), ("f_attack", "600 ms"), ("attack", "450 ms"), ("sustain", "95"), ("release", "1.1 s"), ("unison", "2"), ("detune", "26"), ("chorus", "I"), ("output", "3")]),
    ("Brass/Section", &[("two_fine", "9"), ("two_level", "75"), ("cutoff", "380 Hz"), ("resonance", "12"), ("amount", "48"), ("touch", "70"), ("f_attack", "60 ms"), ("f_decay", "500 ms"), ("f_sustain", "55"), ("attack", "25 ms"), ("sustain", "85"), ("release", "180 ms"), ("unison", "2"), ("detune", "18"), ("output", "3")]),
    ("Brass/Soft horn", &[("two_level", "0"), ("cutoff", "300 Hz"), ("amount", "34"), ("f_attack", "120 ms"), ("f_sustain", "60"), ("attack", "60 ms"), ("sustain", "90"), ("release", "220 ms"), ("chorus", "Off"), ("output", "7")]),
    ("Keys/Stab", &[("cutoff", "900 Hz"), ("resonance", "20"), ("amount", "40"), ("f_decay", "250 ms"), ("f_sustain", "0"), ("decay", "400 ms"), ("sustain", "0"), ("release", "200 ms"), ("two_tune", "12"), ("output", "4")]),
    ("Keys/Reed organ", &[("one_wave", "Pulse"), ("two_wave", "Pulse"), ("two_tune", "12"), ("two_fine", "3"), ("two_width", "35"), ("cutoff", "3.5 kHz"), ("amount", "0"), ("velocity", "0"), ("touch", "0"), ("sustain", "100"), ("release", "60 ms"), ("chorus", "II")]),
    ("Keys/Soft electric", &[("one_wave", "Triangle"), ("one_level", "100"), ("two_wave", "Sine"), ("two_tune", "24"), ("two_fine", "4"), ("two_level", "22"), ("cutoff", "2.5 kHz"), ("amount", "25"), ("f_decay", "500 ms"), ("f_sustain", "0"), ("decay", "2.2 s"), ("sustain", "0"), ("release", "300 ms"), ("velocity", "85"), ("output", "5")]),
    ("Pluck/Short", &[("cutoff", "400 Hz"), ("resonance", "25"), ("amount", "55"), ("f_decay", "180 ms"), ("f_sustain", "0"), ("decay", "350 ms"), ("sustain", "0"), ("release", "220 ms"), ("output", "5")]),
    ("Pluck/Wide", &[("unison", "6"), ("detune", "34"), ("spread", "100"), ("cutoff", "600 Hz"), ("amount", "52"), ("f_decay", "280 ms"), ("f_sustain", "0"), ("decay", "500 ms"), ("sustain", "0"), ("release", "400 ms"), ("chorus", "Off"), ("output", "6")]),
    ("Pluck/Small bell", &[("one_wave", "Sine"), ("two_wave", "Sine"), ("two_tune", "19"), ("two_fine", "0"), ("two_level", "20"), ("cross", "45"), ("cutoff", "12 kHz"), ("amount", "0"), ("decay", "1.4 s"), ("sustain", "0"), ("release", "900 ms"), ("chorus", "I"), ("output", "4")]),
    ("Pluck/Muted", &[("one_wave", "Pulse"), ("one_width", "20"), ("two_level", "0"), ("filter", "Low 12"), ("cutoff", "500 Hz"), ("amount", "30"), ("f_decay", "90 ms"), ("f_sustain", "0"), ("decay", "160 ms"), ("sustain", "0"), ("release", "90 ms"), ("chorus", "Off"), ("output", "9")]),
    ("Effects/Steps at random", &[("cutoff", "350 Hz"), ("resonance", "62"), ("amount", "0"), ("lfo", "Random"), ("beat", "1/16"), ("lfo_filter", "82"), ("sustain", "100"), ("release", "300 ms"), ("output", "2")]),
    ("Effects/Wind", &[("one_level", "0"), ("two_level", "0"), ("noise", "100"), ("filter", "Band"), ("cutoff", "600 Hz"), ("resonance", "68"), ("amount", "0"), ("lfo", "Triangle"), ("rate", "0.15"), ("lfo_filter", "55"), ("attack", "1.5 s"), ("sustain", "100"), ("release", "3 s"), ("output", "9")]),
    ("Effects/Siren", &[("one_wave", "Pulse"), ("two_level", "0"), ("lfo", "Triangle"), ("rate", "0.6"), ("lfo_pitch", "88"), ("cutoff", "2 kHz"), ("resonance", "30"), ("amount", "0"), ("sustain", "100"), ("mode", "Mono"), ("release", "400 ms")]),
];

#[test]
fn the_factory_presets_are_the_ones_written_here() { presets::<Analog>(PRESETS); }

fn of(name: &str) -> &'static [(&'static str, &'static str)] { PRESETS.iter().find(|(n, _)| *n == name).map_or(&[], |(_, set)| set) }

/// Four short pieces.
#[test]
fn pieces() {
    // A bar of sixteenths, accents and slides, four times over.
    let line: [(u8, f32, f32); 16] = [(33, 1.0, 0.9), (33, 0.4, 0.5), (45, 0.5, 0.95), (33, 0.4, 0.5), (36, 1.1, 0.8), (33, 0.4, 0.5), (33, 0.4, 0.6), (48, 1.1, 1.0), (45, 0.5, 0.7), (33, 0.4, 0.5), (31, 1.1, 0.9), (33, 0.4, 0.5), (33, 0.4, 0.95), (40, 0.5, 0.6), (43, 1.1, 0.9), (31, 0.4, 0.6)];
    let acid: Vec<Key> = (0..4).flat_map(|bar| line.iter().enumerate().map(move |(k, (key, long, hard))| (bar as f32 * 4.0 + k as f32 * 0.25, long * 0.25, *key, *hard))).collect();
    demo::<Analog>("analog-acid", of("Bass/Acid"), 126.0, &acid, 0.6);
    let chords = [[45, 60, 64, 69, 71], [41, 60, 65, 69, 72], [48, 60, 64, 67, 74], [43, 59, 62, 67, 71]];
    let pad: Vec<Key> = chords.iter().enumerate().flat_map(|(k, chord)| chord.iter().map(move |key| (k as f32 * 4.0, 3.9, *key, 0.7))).collect();
    demo::<Analog>("analog-pad", of("Pad/Warm"), 84.0, &pad, 3.0);
    let hits = [(0.0, 0.7), (1.0, 0.35), (1.75, 1.0), (3.5, 0.4), (4.0, 0.7), (5.0, 0.35), (5.75, 1.6)];
    let brass: Vec<Key> = hits.iter().enumerate().flat_map(|(k, (at, long))| { let chord: [u8; 4] = [[50, 62, 66, 69], [50, 64, 67, 71], [50, 62, 67, 71], [48, 64, 67, 72], [50, 62, 66, 69], [45, 61, 64, 69], [50, 62, 66, 74]][k]; chord.map(|key| (*at, *long, key, 0.9)) }).collect();
    demo::<Analog>("analog-brass", of("Brass/Section"), 112.0, &brass, 1.0);
    let song = [(0.0, 1.5, 69), (1.5, 0.5, 72), (2.0, 1.0, 76), (3.0, 1.0, 74), (4.0, 1.5, 72), (5.5, 0.5, 71), (6.0, 2.0, 69), (8.0, 1.0, 77), (9.0, 0.5, 76), (9.5, 0.5, 74), (10.0, 1.0, 76), (11.0, 1.0, 72), (12.0, 3.5, 69)];
    demo::<Analog>("analog-lead", of("Lead/Torn"), 104.0, &song.map(|(at, long, key)| (at, long * 1.02, key, 0.85)), 1.0);
}
