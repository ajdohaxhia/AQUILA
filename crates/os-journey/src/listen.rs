// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The examples of the lessons, two for each, to hear the difference between them: written as a line of text and played
//! by a few small voices. They are heard in the page and touch nothing in the song.
//!
//! `100 2 | k x...x... | p C4:8 E4+G4:8`: beats per minute, bars, then a track after each bar. A track is a voice, with what
//! is done to it behind an `@`, and its bars, which begin again when they are through. Drums are written in sixteenths (`x`,
//! `X` loud, `o` soft, `.` nothing), notes with their length in sixteenths, `-` for a rest, `x` for the voices without pitch.
//! The pairs of [`crate::ear`] are written in the same way.

pub const RATE: u32 = 44_100;

const DRUMS: &str = "k x.....x.x....... | s ....x.......x... | h x.x.x.x.x.x.x.x.";

/// The week, and its two examples. `#` stands for [`DRUMS`].
pub const EXAMPLES: [(usize, [&str; 2]); 30] = [
    (1, ["100 2 | k x...x...x...x...", "100 2 | k xxxxxxxxxxxxxxxx"]),
    (2, ["96 2 | k x...x...x...x...", "96 2 | k x...x...x...x... | s ....x.......x... | h ..x...x...x...x."]),
    (3, ["118 4 | #", "118 4 | k x.....x.x....... x.....x.x....... x.....x.x....... x.....x.x..x..x. | s ....x.......x... ....x.......x... ....x.......x... ....x..x.x..x.xx | h x.x.x.x.x.x.x.x."]),
    (4, ["100 2 @cut=1 | k x.......x....... | s ....x.......x... | p A3+C4+E4:16 G3+B3+D4:12", "100 3 | k x.......x....... x.......x....... x............... | s ....x.......x... ....x.......x... ................ | p A3+C4+E4:16 G3+B3+D4:16 A2+A3+C4+E4:16"]),
    (5, ["92 2 | k x.......x....... | s ....x.......x... | h xxxxxxxxxxxxxxxx", "92 2 | k x.......x....... | s ....x.......x... | h XoxoXoxoXoxoXoxo"]),
    (6, ["92 2 | k x...x...x...x... | s ....x.......x... | h x.x.x.x.x.x.x.x.", "92 2 | k x.....x...x..... | s ....x.......x..o | h x.x.x.x.x.x.x.x."]),
    (7, ["92 2 | # | b -:2 A1:3 -:4 C2:3 -:4", "92 2 | # | b A1:4 -:2 A1:2 A1:4 G1:2 G1:2"]),
    (9, ["100 2 | p C4:4 F#4:2 B3:2 E4:4 C#4:2 A#4:2 F4:4 D4:2 G#4:2 B4:4 D#4:4", "100 2 | p F#4:4 G#4:2 A#4:2 C#5:4 A#4:2 G#4:2 F#4:4 D#4:2 F#4:2 G#4:4 F#4:4"]),
    (10, ["100 2 | p C4:4 E4:4 G4:4 E4:4 F4:4 E4:4 D4:8", "100 2 | p C4:4 E4:4 G4:4 E4:4 F4:4 D4:4 C4:8"]),
    (11, ["104 2 | p E4:4 G4:4 A4:8 D5:2 B4:2 F4:4 C5:8", "104 2 | p E4:4 G4:4 A4:6 -:2 E4:4 G4:4 C4:6 -:2"]),
    (12, ["88 2 | v A3:4 C4:4 D4:6 C4:2 A3:12 -:4", "88 2 | p A3:4 C4:4 D4:6 C4:2 A3:12 -:4"]),
    (13, ["80 1 | g C4+E4+G4:16", "80 1 | g C4+D#4+G4:16"]),
    (14, ["108 4 | g C4+E4+G4:16 F#3+A#3+C#4:16 G#3+C4+D#4:16 D4+F#4+A4:16", "108 4 | g A3+C4+E4:16 F3+A3+C4:16 C4+E4+G4:16 G3+B3+D4:16"]),
    (15, ["108 4 | p A3+C4+E4:16 F4+A4+C5:16 C3+E3+G3:16 G4+B4+D5:16", "108 4 | p A3+C4+E4:16 A3+C4+F4:16 G3+C4+E4:16 G3+B3+D4:16"]),
    (16, ["96 4 | g A3+C4+E4:16 A3+C4+F4:16 G3+C4+E4:16 G3+B3+D4:16 | p E5:6 D5:2 C5:8 A4:6 C5:2 A4:8 G4:6 E5:2 D5:4 C5:4 D5:16",
        "96 4 | # | g A3+C4+E4:16 A3+C4+F4:16 G3+C4+E4:16 G3+B3+D4:16 | p E5:6 D5:2 C5:8 A4:6 C5:2 A4:8 G4:6 E5:2 D5:4 C5:4 D5:16 | b A1:4 -:2 A1:2 A1:8 F1:4 -:2 F1:2 F1:8 C2:4 -:2 C2:2 C2:8 G1:4 -:2 G1:2 G1:8"]),
    (17, ["88 2 | v@gain=9,clip=1 A3:4 C4:4 E4:8 D4:4 C4:4 A3:8", "88 2 | v A3:4 C4:4 E4:8 D4:4 C4:4 A3:8"]),
    (19, ["88 2 | v@flat=1 A3:4 C4:4 E4:8 D4:4 C4:4 A3:8", "88 2 | v A3:4 C4:4 E4:8 D4:4 C4:4 A3:8"]),
    (22, ["112 4 | # | g A3+C4+E4:16 A3+C4+F4:16 | b A1:4 -:2 A1:2 A1:8 F1:4 -:2 F1:2 F1:8", "112 4 | k ................ ................ x.....x.x....... x.....x.x....... | s ................ ............x.xx ....x.......x... ....x.......x... | h ................ ................ x.x.x.x.x.x.x.x. x.x.x.x.x.x.x.x. | g A3+C4+E4:16 A3+C4+F4:16 | b -:32 A1:4 -:2 A1:2 A1:8 F1:4 -:2 F1:2 F1:8"]),
    (23, ["112 4 | k ................ ................ x...x...x...x... x...x...x...x... | h ................ ................ ..x...x...x...x. ..x...x...x...x. | g A3+C4+E4:32 F3+A3+C4:32", "112 4 | k ................ ................ x...x...x...x... x...x...x...x... | h ................ ................ ..x...x...x...x. ..x...x...x...x. | g A3+C4+E4:30 -:2 F3+A3+C4:32 | r -:8 x:22 -:34"]),
    (25, ["92 2 | k x.......x....... | s@gain=2.2 ....x.......x... | p@gain=0.3 A4:6 C5:2 E5:8 D5:6 C5:2 A4:8", "92 2 | k x.......x....... | s@gain=0.7 ....x.......x... | p A4:6 C5:2 E5:8 D5:6 C5:2 A4:8"]),
    (26, ["96 2 | # | g C4+E4:16 B3+D4:16 | p G4:4 A4:4 C5:8 B4:4 G4:4 D5:8", "96 2 | k x.....x.x....... | s ....x.......x... | h@pan=0.5 x.x.x.x.x.x.x.x. | g@pan=-0.7 C4+E4:16 B3+D4:16 | p@pan=0.6 G4:4 A4:4 C5:8 B4:4 G4:4 D5:8"]),
    (27, ["92 2 | k x.......x....... | g@gain=1.6 A1+A2+E3:16 F1+F2+C3:16 | b A1:8 A1:8 F1:8 F1:8", "92 2 | k x.......x....... | g@gain=1.6,hp=420 A1+A2+E3:16 F1+F2+C3:16 | b A1:8 A1:8 F1:8 F1:8"]),
    (28, ["118 2 | k x...x...x...x... | b A1:16 F1:16 | g A3+C4+E4:16 A3+C4+F4:16", "118 2 | k x...x...x...x... | b@duck=1 A1:16 F1:16 | g@duck=0.7 A3+C4+E4:16 A3+C4+F4:16"]),
    (29, ["92 2 | # | p A4:6 C5:2 E5:8 D5:6 C5:2 A4:8", "92 2 | k@verb=0.03 x.....x.x....... | s@verb=0.25 ....x.......x... | h@verb=0.12 x.x.x.x.x.x.x.x. | p@verb=0.5 A4:6 C5:2 E5:8 D5:6 C5:2 A4:8"]),
    (30, ["96 3 | p@echo=0.7 A4:2 C5:2 E5:4 D5:4 C5:4 A4:4 C5:4 G4:8 -:16", "96 3 | p A4:2 C5:2 E5:4 D5:4 C5:4 A4:4 C5:4 -:8 -:16 | p@echo=0.7 -:24 G4:8 -:16"]),
    (32, ["118 2 @gain=7 | # | g A3+C4+E4:16 A3+C4+F4:16 | b A1:8 A1:8 F1:8 F1:8", "118 2 | # | g A3+C4+E4:16 A3+C4+F4:16 | b A1:8 A1:8 F1:8 F1:8"]),
    (33, ["88 2 | v A3:4 C4:4 E4:8 D4:4 C4:4 A3:8 | n@gain=0.5 x:32", "88 2 | v A3:4 C4:4 E4:8 D4:4 C4:4 A3:8 | n@gain=0.05 x:32"]),
    (40, ["96 2 | # | g A3+C4+E4:16 A3+C4+F4:16 | b A1:8 A1:8 F1:8 F1:8", "96 2 | # | g A3+C4+E4:16 A3+C4+F4:16 | b A1:8 A1:8 F1:8 F1:8 | p E5:6 D5:2 C5:6 -:2 A4:6 C5:2 A4:6 -:2"]),
    (42, ["112 2 | p@verb=0.9 A4:1 C5:1 D5:1 E5:1 D5:1 C5:1 A4:1 G4:1 A4:1 C5:1 E5:1 G5:1 E5:1 D5:1 C5:1 A4:1 | k@verb=0.5 x...x...x...x...", "112 2 | p@verb=0.9 A4:8 E5:8 D5:12 C5:4 | k@verb=0.2 x...x...x...x..."]),
    (47, ["100 4 | # | g A3+C4+E4:16 A3+C4+F4:16 | b A1:8 A1:8 F1:8 F1:8", "100 4 | k x.....x.x....... x.....x.x....... ................ x.....x.x....... | s ....x.......x... ....x.......x... ................ ....x.......x... | h x.x.x.x.x.x.x.x. x.x.x.x.x.x.x.x. ................ x.x.x.x.x.x.x.x. | g A3+C4+E4:16 A3+C4+F4:16 -:16 A3+C4+E4:16 | b A1:8 A1:8 F1:8 F1:8 -:16 A1:16"]),
];

/// The two examples of a week, counted from 1.
pub fn examples(week: usize) -> Option<[&'static str; 2]> { EXAMPLES.iter().find(|e| e.0 == week).map(|e| e.1) }

/// One sound: when (in sixteenths), for how long, how high (MIDI; `None` = it has no pitch), how hard.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Sound { at: f32, len: f32, key: Option<f32>, force: f32 }

#[derive(Debug, Clone, Default)]
struct Track { voice: char, sounds: Vec<Sound>, set: Vec<(String, f32)> }

impl Track { fn set(&self, name: &str) -> f32 { value(&self.set, name) } }

fn value(set: &[(String, f32)], name: &str) -> f32 { set.iter().find(|s| s.0 == name).map_or(if name == "gain" { 1.0 } else { 0.0 }, |s| s.1) }

struct Piece { bpm: f32, bars: usize, set: Vec<(String, f32)>, tracks: Vec<Track> }

fn settings(text: &str) -> Result<Vec<(String, f32)>, String> {
    text.split(',').map(|s| s.split_once('=').and_then(|(k, v)| Some((k.to_owned(), v.parse().ok()?))).ok_or(format!("what is {s}?"))).collect()
}

/// "F#4" as a MIDI key; 69 is A4.
fn pitch(name: &str) -> Option<f32> {
    let step = match name.as_bytes().first()? { b'C' => 0, b'D' => 2, b'E' => 4, b'F' => 5, b'G' => 7, b'A' => 9, b'B' => 11, _ => return None };
    let (sharp, octave) = name[1..].strip_prefix('#').map_or((0, &name[1..]), |o| (1, o));
    Some((12 * (octave.parse::<i32>().ok()? + 1) + step + sharp) as f32)
}

fn read(text: &str) -> Result<Piece, String> {
    let text = text.replace('#', "\u{1}").replace("| \u{1}", &format!("| {DRUMS}")).replace('\u{1}', "#");
    let mut parts = text.split('|').map(str::trim);
    let head: Vec<&str> = parts.next().unwrap_or("").split_whitespace().collect();
    let number = |k: usize| head.get(k).and_then(|t| t.parse::<f32>().ok()).ok_or("no tempo and bars");
    let (bpm, bars) = (number(0)?, number(1)? as usize);
    let set = head.get(2).and_then(|t| t.strip_prefix('@')).map_or(Ok(Vec::new()), settings)?;
    let end = (16 * bars) as f32;
    let mut tracks = Vec::new();
    for part in parts {
        let mut words = part.split_whitespace();
        let (name, set) = words.next().map(|w| w.split_once('@').unwrap_or((w, ""))).ok_or("an empty track")?;
        let mut track = Track { voice: name.chars().next().unwrap_or(' '), sounds: Vec::new(), set: if set.is_empty() { Vec::new() } else { settings(set)? } };
        let words: Vec<&str> = words.collect();
        let mut at = 0.0;
        'all: while !words.is_empty() {
            for w in &words {
                if at >= end { break 'all; }
                if let Some((notes, len)) = w.rsplit_once(':') {
                    let len: f32 = len.parse().map_err(|_| format!("how long is {w}?"))?;
                    for n in notes.split('+').filter(|n| *n != "-") {
                        let key = if n == "x" { None } else { Some(pitch(n).ok_or(format!("which note is {n}?"))?) };
                        track.sounds.push(Sound { at, len: len.min(end - at), key, force: 0.8 });
                    }
                    at += len;
                } else {
                    for c in w.chars() {
                        let force = match c { 'X' => 1.0, 'x' => 0.72, 'o' => 0.34, '.' => 0.0, _ => return Err(format!("what is {c} in {w}?")) };
                        if force > 0.0 { track.sounds.push(Sound { at, len: 1.0, key: None, force }); }
                        at += 1.0;
                    }
                }
            }
        }
        tracks.push(track);
    }
    Ok(Piece { bpm, bars, set, tracks })
}

/// Noise that is the same every time.
struct Noise(u32);
impl Noise { fn next(&mut self) -> f32 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 17; self.0 ^= self.0 << 5; self.0 as f32 / 2_147_483_648.0 - 1.0 } }

/// A filter with two poles that lets through what is around `hz` (Chamberlin): low, band and high.
#[derive(Default)]
struct Sieve { low: f32, band: f32 }
impl Sieve {
    fn run(&mut self, x: f32, hz: f32, damp: f32) -> (f32, f32, f32) {
        let f = 2.0 * (std::f32::consts::PI * hz.min(RATE as f32 / 6.5) / RATE as f32).sin();
        self.low += f * self.band;
        let high = x - self.low - damp * self.band;
        self.band += f * high;
        (self.low, self.band, high)
    }
}

const TAU: f32 = std::f32::consts::TAU;
fn hertz(key: f32) -> f32 { 440.0 * ((key - 69.0) / 12.0).exp2() }
fn saw(phase: f32, step: f32) -> f32 {
    // A corner that is rounded off where it would fold back.
    let t = phase.fract();
    let bend = if t < step { let x = t / step; 2.0 * x - x * x - 1.0 } else if t > 1.0 - step { let x = (t - 1.0) / step; x * x + 2.0 * x + 1.0 } else { 0.0 };
    2.0 * t - 1.0 - bend
}

/// Plays `track` into `out`, one channel; `step` is a sixteenth in samples.
fn play(track: &Track, out: &mut [f32], step: f32) {
    let rate = RATE as f32;
    let mut noise = Noise(0x1234_5678 ^ track.voice as u32);
    let (late, bent) = ((track.set("late") * 0.001 * rate) as usize, (track.set("cents") / 1_200.0).exp2());
    let mut last = None;
    for s in &track.sounds {
        let (from, len) = ((s.at * step) as usize + late, s.len * step / rate);
        let hz = hertz(s.key.unwrap_or(60.0)) * bent;
        let long = match track.voice { 'k' => 0.45, 's' => 0.30, 'h' => 0.10, 'b' => len + 0.06, 'p' => 1.9, 'g' => len + 0.45, 'v' => len + 0.05, 'c' => 0.02, _ => len };
        let (mut a, mut b, mut c) = (Sieve::default(), Sieve::default(), Sieve::default());
        let mut phase = [0.0f32, 0.31, 0.67];
        // A voice comes to its note from the one before, unless it was ironed flat.
        let flat = track.set("flat") > 0.0;
        let comes = if track.voice == 'v' && !flat { last.unwrap_or(hz * 0.94) } else { hz };
        last = Some(hz);
        for (k, o) in out.iter_mut().skip(from).take((long * rate) as usize).enumerate() {
            let t = k as f32 / rate;
            let held = |attack: f32, release: f32| (t / attack).min(1.0) * (1.0 - (t - len) / release).clamp(0.0, 1.0);
            let x = match track.voice {
                'k' => { let p = 48.0 * t + 118.0 * 0.034 * (1.0 - (-t / 0.034).exp()); (TAU * p).sin() * (-t / 0.15).exp() * 0.95 + noise.next() * 0.25 * (-t / 0.003).exp() }
                's' => { let n = a.run(noise.next(), 1_900.0, 0.9).2; n * 0.42 * (-t / 0.085).exp() + (TAU * 192.0 * t).sin() * 0.5 * (-t / 0.055).exp() }
                'h' => a.run(noise.next(), 7_000.0, 1.1).2 * 0.30 * (-t / 0.026).exp(),
                'b' => { phase[0] += hz / rate; let x = saw(phase[0], hz / rate) * 0.35 + (TAU * phase[0]).sin() * 0.55; a.run(x, 240.0 + 900.0 * (-t / 0.09).exp(), 1.2).0 * held(0.004, 0.05) * 0.62 }
                'p' => { let ring = (-t * (0.9 + hz / 700.0)).exp() * if t > len + 0.1 { (-(t - len - 0.1) / 0.16).exp() } else { 1.0 }; let n = |k: f32, g: f32, d: f32| (TAU * hz * k * t).sin() * g * (-t * d).exp(); (n(1.0, 0.55, 0.0) + n(2.0, 0.26, 1.6) + n(3.0, 0.13, 3.0) + n(4.01, 0.07, 5.0) + n(7.02, 0.05, 18.0)) * ring * (t / 0.002).min(1.0) * 0.46 }
                'g' => { let mut x = 0.0; for (p, d) in phase.iter_mut().zip([0.996, 1.0, 1.0042]) { let w = hz * d / rate; *p += w; x += saw(*p, w); } a.run(x / 3.0, 1_500.0, 1.0).0 * held(0.06, 0.4) * 0.34 }
                'v' => {
                    let sway = if flat { 1.0 } else { 1.0 + 0.011 * (TAU * 5.3 * t).sin() * ((t - 0.18) / 0.3).clamp(0.0, 1.0) };
                    let w = (hz + (comes - hz) * (-t / 0.045).exp()) * sway / rate;
                    phase[0] += w;
                    let x = saw(phase[0], w) + noise.next() * 0.03;
                    (a.run(x, 730.0, 0.14).1 * 0.9 + b.run(x, 1_120.0, 0.11).1 * 0.6 + c.run(x, 2_500.0, 0.08).1 * 0.24) * held(0.05, 0.05) * 0.11
                }
                'c' => a.run(noise.next(), 3_400.0, 0.5).1 * 0.8 * (-t / 0.0022).exp(),
                'n' => a.run(noise.next(), 5_200.0, 1.3).0 * 0.16,
                'r' => { let up = t / len; a.run(noise.next(), 300.0 * (20.0f32).powf(up), 0.5).1 * up * up * 0.34 }
                _ => 0.0,
            };
            *o += x * s.force * if matches!(track.voice, 'k' | 's' | 'h') { 1.0 } else { 1.1 };
        }
    }
}

/// A room: four combs and two all-passes to each side (Schroeder).
fn room(dry: &[f32], side: usize) -> Vec<f32> {
    let mut wet = vec![0.0; dry.len()];
    for (len, back) in [(1_557usize, 0.805f32), (1_617, 0.79), (1_491, 0.815), (1_422, 0.82)] {
        let (mut line, mut at, mut soft) = (vec![0.0f32; len + 23 * side], 0, 0.0);
        for (x, o) in dry.iter().zip(&mut wet) {
            let y = line[at];
            soft += 0.62 * (y - soft);
            line[at] = x + soft * back;
            at = (at + 1) % line.len();
            *o += y * 0.25;
        }
    }
    for len in [225usize, 556] {
        let (mut line, mut at) = (vec![0.0f32; len + 23 * side], 0);
        for o in &mut wet { let y = line[at]; line[at] = *o + 0.5 * y; *o = y - 0.5 * line[at]; at = (at + 1) % line.len(); }
    }
    wet
}

/// Whether `text` can be read.
pub fn check(text: &str) -> Result<(), String> { read(text).map(|_| ()) }

/// The example as sound: left and right one after the other, at [`RATE`].
pub fn render(text: &str) -> Result<Vec<f32>, String> {
    let piece = read(text)?;
    let step = RATE as f32 * 15.0 / piece.bpm;
    let cut = value(&piece.set, "cut") > 0.0;
    let end = (step * 16.0 * piece.bars as f32) as usize;
    let long = if cut { end - (2.0 * step) as usize } else { end + RATE as usize * 11 / 10 };
    let mut mix = [vec![0.0f32; long], vec![0.0f32; long]];
    let (mut to_room, mut kicks) = (vec![0.0f32; long], Vec::new());
    for t in piece.tracks.iter().filter(|t| t.voice == 'k') { kicks.extend(t.sounds.iter().map(|s| (s.at * step) as usize)); }
    for t in &piece.tracks {
        let mut one = vec![0.0; long];
        play(t, &mut one, step);
        let (hp, gain) = (t.set("hp"), t.set("gain"));
        if t.set("open") > 0.0 { let (mut a, mut b) = (Sieve::default(), Sieve::default()); for (k, x) in one.iter_mut().enumerate() { let hz = 190.0 * 32f32.powf((k as f32 / end as f32).min(1.0)); *x = b.run(a.run(*x, hz, 1.1).0, hz, 0.9).0; } }
        if hp > 0.0 { let (mut a, mut b) = (Sieve::default(), Sieve::default()); for x in &mut one { *x = b.run(a.run(*x, hp, 1.2).2, hp, 1.2).2; } }
        let duck = t.set("duck");
        if duck > 0.0 { for &k in &kicks { for (j, x) in one.iter_mut().skip(k).take((0.26 * RATE as f32) as usize).enumerate() { let t = j as f32 / RATE as f32 / 0.26; *x *= 1.0 - duck * (1.0 - t * t); } } }
        for x in &mut one { *x *= gain; }
        if t.set("clip") > 0.0 { for x in &mut one { *x = x.clamp(-0.5, 0.5); } }
        let echo = t.set("echo");
        if echo > 0.0 { let far = (3.0 * step) as usize; for k in far..long { one[k] += one[k - far] * echo * 0.62; } }
        let verb = t.set("verb");
        if verb > 0.0 { for (r, x) in to_room.iter_mut().zip(&one) { *r += x * verb; } }
        let a = (t.set("pan").clamp(-1.0, 1.0) + 1.0) * std::f32::consts::FRAC_PI_4;
        for (side, g) in [a.cos(), a.sin()].into_iter().enumerate() { for (m, x) in mix[side].iter_mut().zip(&one) { *m += x * g; } }
    }
    if to_room.iter().any(|x| *x != 0.0) { for (side, m) in mix.iter_mut().enumerate() { for (m, x) in m.iter_mut().zip(room(&to_room, side)) { *m += x; } } }
    let push = value(&piece.set, "gain");
    let fade = if cut { 64.0 } else { 0.35 * RATE as f32 };
    Ok((0..long).flat_map(|k| { let down = ((long - k) as f32 / fade).min(1.0); [mix[0][k], mix[1][k]].map(|x| (x * push).clamp(-0.92, 0.92) * down * if push > 1.0 { 0.6 } else { 0.85 }) }).collect())
}

/// `sound` as a WAV file with 16 bits.
pub fn wav(sound: &[f32]) -> Vec<u8> {
    let bytes = 2 * sound.len() as u32;
    let mut out = Vec::with_capacity(44 + bytes as usize);
    for part in [b"RIFF".as_slice(), &(36 + bytes).to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes(), &1u16.to_le_bytes(), &2u16.to_le_bytes(), &RATE.to_le_bytes(), &(4 * RATE).to_le_bytes(), &4u16.to_le_bytes(), &16u16.to_le_bytes(), b"data", &bytes.to_le_bytes()] { out.extend_from_slice(part); }
    for x in sound { out.extend_from_slice(&((x * 32_767.0) as i16).to_le_bytes()); }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loud(x: &[f32]) -> f32 { (x.iter().map(|x| x * x).sum::<f32>() / x.len().max(1) as f32).sqrt() }

    /// `AQUILA_SOUNDS=<dir>` writes them all, to listen to.
    #[test]
    fn every_pair_sounds_and_the_two_are_not_the_same() {
        let dir = std::env::var_os("AQUILA_SOUNDS").map(std::path::PathBuf::from);
        for (week, pair) in EXAMPLES {
            let two = pair.map(|t| render(t).unwrap_or_else(|e| panic!("week {week}: {e}")));
            for (k, x) in two.iter().enumerate() {
                let (secs, peak) = (x.len() as f32 / 2.0 / RATE as f32, x.iter().fold(0.0f32, |p, x| p.max(x.abs())));
                assert!((2.0..13.0).contains(&secs), "week {week}, {k}: {secs:.1} s");
                assert!(x.iter().all(|x| x.is_finite()) && peak <= 0.8 && peak > 0.12 && loud(x) > 0.012, "week {week}, {k}: peak {peak:.2}, {:.3}", loud(x));
                if let Some(dir) = &dir { std::fs::write(dir.join(format!("{week:02}-{}.wav", ["a", "b"][k])), wav(x)).unwrap(); }
            }
            let n = two[0].len().min(two[1].len());
            let apart: Vec<f32> = two[0][..n].iter().zip(&two[1][..n]).map(|(a, b)| a - b).collect();
            assert!(loud(&apart) > 0.006, "week {week}: one hears no difference ({:.4})", loud(&apart));
        }
    }

    #[test]
    fn notes_are_read_and_are_in_tune() {
        assert_eq!([pitch("A4"), pitch("C4"), pitch("F#3"), pitch("H4")], [Some(69.0), Some(60.0), Some(54.0), None]);
        for bad in ["", "x y", "100 1 | k xz..", "100 1 | p C4:x", "100 1 | p Q4:4", "100 1 | p@gain C4:4"] { assert!(read(bad).is_err(), "{bad}"); }
        // How often the wave comes up through zero in a second in the middle of the note.
        for voice in ["p", "b", "g"] {
            let x = render(&format!("60 1 | {voice} A3:16")).unwrap();
            let one: Vec<f32> = x.iter().step_by(2).copied().skip(RATE as usize / 2).take(RATE as usize / 2).collect();
            let best = (150..260).max_by(|a, b| { let c = |lag: usize| one.iter().zip(&one[lag..]).map(|(x, y)| x * y).sum::<f32>(); c(*a).total_cmp(&c(*b)) }).unwrap();
            let hz = RATE as f32 / best as f32;
            assert!((hz - 220.0).abs() < 3.0, "{voice}: {hz}");
        }
    }

    #[test]
    fn a_bow_to_the_kick_a_room_and_a_side() {
        let side = |text: &str| { let x = render(text).unwrap(); let of = |s: usize| loud(&x.iter().skip(s).step_by(2).copied().collect::<Vec<_>>()); (of(0), of(1)) };
        let (l, r) = side("100 1 | p@pan=-0.8 C4:16");
        assert!(l > 4.0 * r);
        // The dry hit is over after three tenths of a second.
        let tail = |text: &str| { let x = render(text).unwrap(); loud(&x[2 * (0.4 * RATE as f32) as usize..2 * (0.6 * RATE as f32) as usize]) };
        let (wet, dry) = (tail("100 1 | s@verb=0.9 x..............."), tail("100 1 | s x..............."));
        assert!(wet > 0.002 && dry < 1e-6, "{wet} {dry}");
        let after = |text: &str| { let x = render(text).unwrap(); loud(&x[2 * (0.12 * RATE as f32) as usize..2 * (0.2 * RATE as f32) as usize]) };
        assert!(after("60 1 | k@gain=0 x............... | g@duck=1 A3:16") < 0.7 * after("60 1 | k@gain=0 x............... | g A3:16"));
        assert_eq!(&wav(&[0.0, 0.5])[..4], b"RIFF");
    }
}
