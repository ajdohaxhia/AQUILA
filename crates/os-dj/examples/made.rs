// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

//! How a song is made, in words: `made <song.f32> <rate>`, two interleaved channels of 32-bit floats, such as
//! `ffmpeg -i song.flac -f f32le -ac 2 -ar 44100 song.f32` writes.

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(file), Some(rate)) = (args.next(), args.next().and_then(|r| r.parse::<u32>().ok())) else { return eprintln!("made <song.f32> <rate>") };
    let bytes = std::fs::read(&file).expect("the song");
    let all: Vec<f32> = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    let (left, right): (Vec<f32>, Vec<f32>) = all.chunks_exact(2).map(|f| (f[0], f[1])).unzip();
    let begun = std::time::Instant::now();
    let grid = os_dj::analyze::analyze_audio(&left, &right, rate).grid;
    let bar = 240.0 / grid.bpm;
    let from = grid.first / f64::from(rate);
    let made = os_dj::made::listen(&left, &right, rate, from - (from / bar).floor() * bar, bar);
    println!("{:.1} BPM, {} bars, {:.1} s", grid.bpm, made.line.len(), begun.elapsed().as_secs_f32());
    for p in &made.parts {
        let mean = |v: &[f32]| v[p.at..p.at + p.long].iter().sum::<f32>() / p.long as f32;
        println!("{:>4} {:>3}  {}  {:<7} full {:.2}  deep {:.2} beat {:.2} middle {:.2} high {:.2}", p.at + 1, p.long, (b'A' + p.like as u8) as char, format!("{:?}", p.name), mean(&made.line), mean(&made.layers[0]), mean(&made.layers[1]), mean(&made.layers[2]), mean(&made.layers[3]));
    }
}
