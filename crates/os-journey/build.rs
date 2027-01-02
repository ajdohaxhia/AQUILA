// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The pictures of the story that are there, as tables: `week-NN.jpg`, `plot-NN.jpg` for those who plot in that week, `cover-NN.jpg` with `cover-NN-people.jpg` and its
//! mask `cover-NN-people.png`, `client-NN.jpg`, and `scene-NN-P.jpg` for the other parts of a week. A picture that is missing is `None`, and the page does without it. So are
//! the voices: `voice-NN-P.ogg`, and in `voice-NN-P.txt` where each line of the scene begins and ends, in seconds.

use std::fmt::Write as _;
use std::path::Path;

fn main() {
    let root = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let assets = Path::new(&root).join("assets");
    println!("cargo:rerun-if-changed=assets");
    let one = |name: String| {
        let path = assets.join(&name);
        if path.is_file() { format!("Some(include_bytes!({:?}))", path) } else { "None".into() }
    };
    let mut out = String::new();
    for (table, name, many, end) in [("WEEKS", "week", 49, ".jpg"), ("PLOTS", "plot", 49, ".jpg"), ("COVERS", "cover", 12, ".jpg"), ("PEOPLE", "cover", 12, "-people.jpg"), ("MASKS", "cover", 12, "-people.png"), ("CLIENTS", "client", 12, ".jpg")] {
        let all: Vec<String> = (1..=many).map(|n| one(format!("{name}-{n:02}{end}"))).collect();
        writeln!(out, "pub const {table}: [Option<&[u8]>; {many}] = [{}];", all.join(", ")).unwrap();
    }
    let five = |of: &dyn Fn(usize, usize) -> String| -> String { (1..=49).map(|n| format!("[{}]", (1..=5).map(|p| of(n, p)).collect::<Vec<_>>().join(", "))).collect::<Vec<_>>().join(", ") };
    writeln!(out, "pub const SCENES: [[Option<&[u8]>; 5]; 49] = [{}];", five(&|n, p| one(format!("scene-{n:02}-{p}.jpg")))).unwrap();
    let voices = five(&|n, p| {
        let (sound, lines) = (assets.join(format!("voice-{n:02}-{p}.ogg")), std::fs::read_to_string(assets.join(format!("voice-{n:02}-{p}.txt"))));
        let Some(lines) = lines.ok().filter(|_| sound.is_file()) else { return "None".into() };
        let lines: Vec<String> = lines.lines().filter_map(|l| { let (a, b) = l.split_once(' ')?; Some(format!("({:?}f32, {:?}f32)", a.parse::<f32>().ok()?, b.parse::<f32>().ok()?)) }).collect();
        format!("Some((include_bytes!({sound:?}), &[{}]))", lines.join(", "))
    });
    writeln!(out, "pub const VOICES: [[Option<(&[u8], &[(f32, f32)])>; 5]; 49] = [{voices}];").unwrap();
    // Those of the introduction, by name, with the mask of those that are cut out.
    let mut names: Vec<String> = std::fs::read_dir(&assets).unwrap().filter_map(|f| f.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_suffix(".jpg").map(str::to_owned)).filter(|n| ["pose-", "eyes-", "place-", "thing-"].iter().any(|p| n.starts_with(p))).collect();
    names.sort();
    let all: Vec<String> = names.iter().map(|n| format!("({n:?}, include_bytes!({:?}), {})", assets.join(format!("{n}.jpg")), one(format!("{n}.png")))).collect();
    writeln!(out, "pub const NAMED: &[(&str, &[u8], Option<&[u8]>)] = &[{}];", all.join(", ")).unwrap();
    std::fs::write(Path::new(&std::env::var("OUT_DIR").unwrap()).join("pictures.rs"), out).unwrap();
}
