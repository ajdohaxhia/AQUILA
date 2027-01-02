// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Runs one of the networks on a sound and tells how long it takes:
//! `cargo run -p os-stems --example divide -- four|six|voices|best <model file> <sound.f32> <folder> [threads]`. Sounds are stereo at 44.1 kHz,
//! numbers of 32 bits, left and right in turns. The folder gets a `.f32` for each part.

use os_stems::{Audio, Stem, fission, open, separate, voices};
use std::{fs, io::Write, path::Path, sync::atomic::AtomicBool, time::Instant};

const FOUR: &[Stem] = &[Stem::Drums, Stem::Bass, Stem::Other, Stem::Vocals];
const SIX: &[Stem] = &[Stem::Drums, Stem::Bass, Stem::Other, Stem::Vocals, Stem::Guitar, Stem::Piano];

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let threads = a.get(5).and_then(|v| v.parse().ok()).unwrap_or(6);
    let sound: Vec<f32> = fs::read(&a[3]).unwrap().chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    let (left, right): (Vec<f32>, Vec<f32>) = sound.chunks_exact(2).map(|f| (f[0], f[1])).unzip();
    let begun = Instant::now();
    let mut network = match a[1].as_str() {
        "four" => open(fs::read(&a[2]).unwrap(), FOUR, threads),
        "six" => open(fs::read(&a[2]).unwrap(), SIX, threads),
        "voices" => voices::open(Path::new(&a[2]), threads),
        // The two files of it are in one folder.
        _ => fission::open(&Path::new(&a[2]).join("stem-fission-v1-Small-encoder-da2aaa09.pt"), &Path::new(&a[2]).join("stem-fission-v1-Small-separator-967e9642.pt"), threads),
    }.unwrap();
    println!("opened in {:.1} s", begun.elapsed().as_secs_f32());
    let begun = Instant::now();
    fs::create_dir_all(&a[4]).unwrap();
    let mut files: Vec<_> = network.stems().iter().map(|s| (*s, std::io::BufWriter::new(fs::File::create(Path::new(&a[4]).join(format!("{}.f32", s.name()))).unwrap()))).collect();
    separate(Audio { rate: 44_100, left: &left, right: &right }, &mut *network, &AtomicBool::new(false), |_| {}, |stem, audio| {
        let (_, file) = files.iter_mut().find(|f| f.0 == stem).unwrap();
        audio.iter().try_for_each(|v| file.write_all(&v.to_le_bytes()))
    }).unwrap();
    let (long, took) = (left.len() as f32 / 44_100.0, begun.elapsed().as_secs_f32());
    println!("{} with {threads} threads: {long:.1} s of music in {took:.1} s, {:.2} each", a[1], took / long);
}
