// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Tries every plug-in by others that is to come with AQUILA (`packaging/plugins`): `plugin-check <folder>` reads the
//! folder's `packs.json`, which `collect.py` wrote, and leaves `checked.json` beside it: the same packs with what each
//! file holds, as AQUILA lists it, and what went wrong. A file is tried in a process of its own, as a plug-in that
//! crashes must not end the others' trial. Each plug-in in it is made, plays or treats a sound, gives its state and
//! takes it back; one that fails is left out of the list.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use os_host::{Descriptor, Format, Kind, Library};
use serde_json::{Value, json};

/// What a trial prints before each of its results.
const TAG: &str = "PLUGINCHECK ";
/// The longest a file may take, however many plug-ins it holds.
const LONGEST: Duration = Duration::from_secs(240);
const RATE: u32 = 48_000;
const BLOCK: usize = 256;
/// About -100 dB.
const AUDIBLE: f32 = 1e-5;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--one", format, path] => one(format, Path::new(path)),
        [folder] => all(Path::new(folder)),
        _ => { eprintln!("plugin-check <folder with packs.json>"); std::process::exit(2) }
    }
}

fn all(folder: &Path) {
    let packs = std::fs::read_to_string(folder.join("packs.json")).expect("packs.json");
    let mut packs: Vec<Value> = serde_json::from_str(&packs).expect("a list of packs");
    let (mut good, mut bad) = (0, 0);
    for pack in &mut packs {
        let id = pack["id"].as_str().unwrap_or_default().to_owned();
        for bundle in pack["bundles"].as_array_mut().into_iter().flatten() {
            let (path, format) = (folder.join(&id).join(bundle["path"].as_str().unwrap_or_default()), bundle["format"].as_str().unwrap_or("clap").to_owned());
            let started = Instant::now();
            let (plugins, trouble) = tried(&format, &path);
            for wrong in &trouble { println!("  !! {id}: {wrong}"); }
            println!("{id}: {} plug-in{} in {:.1} s", plugins.len(), if plugins.len() == 1 { "" } else { "s" }, started.elapsed().as_secs_f32());
            (good, bad) = (good + plugins.len(), bad + trouble.len());
            (bundle["plugins"], bundle["trouble"]) = (json!(plugins), json!(trouble));
        }
    }
    std::fs::write(folder.join("checked.json"), serde_json::to_string_pretty(&packs).expect("JSON")).expect("checked.json");
    println!("{good} plug-ins work, {bad} do not");
}

/// What a file holds and what is wrong with it.
fn tried(format: &str, path: &Path) -> (Vec<Value>, Vec<String>) {
    let program = std::env::current_exe().expect("this program");
    let mut child = Command::new(program).args(["--one", format]).arg(path).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().expect("a trial");
    let (tx, rx) = mpsc::channel();
    let out = child.stdout.take().expect("its output");
    std::thread::spawn(move || for line in BufReader::new(out).split(b'\n').map_while(Result::ok) {
        if let Some(text) = String::from_utf8_lossy(&line).strip_prefix(TAG) { let _ = tx.send(text.to_owned()); }
    });
    let (mut plugins, mut trouble, mut ended) = (Vec::new(), Vec::new(), false);
    let until = Instant::now() + LONGEST;
    while let Ok(line) = rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        if v["end"] == true { ended = true; break; }
        match v["wrong"].as_str() {
            Some(wrong) => trouble.push(format!("{}: {wrong}", v["name"].as_str().unwrap_or("the file"))),
            None => plugins.push(v),
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    if !ended { trouble.push(if Instant::now() >= until { "it takes too long".into() } else { "it crashed".into() }); }
    (plugins, trouble)
}

fn say(v: &Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "\n{TAG}{v}");
    let _ = out.flush();
}

fn one(format: &str, path: &Path) -> ! {
    os_clap::set_main_thread();
    let library: Result<Arc<dyn Library>, String> = match Format::parse(format) {
        Some(Format::Clap) => os_clap::Library::load(path).map(|l| l as _),
        Some(Format::Vst3) => os_vst3::Module::load(path).map(|l| l as _),
        _ => Err(format!("{format} is none of the formats that are packed")),
    };
    match library {
        Ok(library) => for d in library.plugins().to_vec().iter().filter(|d| d.kind != Kind::Other) {
            // Said first, so that a crash can be laid to it.
            match works(&library, d) {
                Ok(silent) => say(&json!({ "id": d.id, "name": d.name, "vendor": d.vendor, "version": d.version, "features": d.features,
                    "kind": if d.kind == Kind::Instrument { "instrument" } else { "effect" }, "silent": silent })),
                Err(wrong) => say(&json!({ "name": d.name, "wrong": wrong })),
            }
        },
        Err(wrong) => say(&json!({ "wrong": wrong })),
    }
    say(&json!({ "end": true }));
    // Without unloading: some crash only then, which nobody would ever see.
    std::process::exit(0)
}

/// Whether it was silent, which many may be for good reasons.
fn works(library: &Arc<dyn Library>, d: &Descriptor) -> Result<bool, String> {
    let made = library.clone().create(&d.id)?;
    let mut plugin = made.lock().map_err(|_| "its lock broke")?;
    plugin.idle();
    if !plugin.activate(RATE) { return Err("it does not start".into()); }
    let state = plugin.save_state();
    let mut loudest = second(&mut *plugin, d.kind)?;
    // Some instruments work their sound out beside, once they are there: they get a moment for it.
    for _ in 0..40 {
        if loudest >= AUDIBLE || d.kind != Kind::Instrument { break; }
        std::thread::sleep(Duration::from_millis(250));
        plugin.idle();
        loudest = second(&mut *plugin, d.kind)?;
    }
    if loudest > 64.0 { return Err(format!("it is {loudest} times over full scale")); }
    if let Some(state) = state && !plugin.load_state(&state) { return Err("it does not take its own state back".into()); }
    plugin.idle();
    Ok(loudest < AUDIBLE)
}

/// One second of it: a chord, or noise for an effect. How loud it got.
fn second(plugin: &mut dyn os_host::Plugin, kind: Kind) -> Result<f32, String> {
    let (mut loudest, mut x) = (0f32, 1u32);
    for block in 0..(RATE as usize / BLOCK) {
        let (mut l, mut r) = ([0f32; BLOCK], [0f32; BLOCK]);
        if kind == Kind::Instrument {
            for key in [48, 60, 67] { if block == 1 { plugin.note_on(0, key, 0.8); } else if block == 120 { plugin.note_off(0, key); } }
            plugin.process(RATE, &mut l, &mut r);
        } else {
            for v in l.iter_mut().chain(&mut r) { x ^= x << 13; x ^= x >> 17; x ^= x << 5; *v = (x as f32 / u32::MAX as f32 - 0.5) * 0.4; }
            plugin.process_fx(RATE, &mut l, &mut r);
        }
        if l.iter().chain(&r).any(|v| !v.is_finite()) { return Err("it gives values that are no numbers".into()); }
        loudest = l.iter().chain(&r).fold(loudest, |most, v| most.max(v.abs()));
        if block % 16 == 0 { plugin.idle(); }
    }
    Ok(loudest)
}
