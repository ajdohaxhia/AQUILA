// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! A bench for writing effect chains, run by hand: it plays recordings through chains that a JSON file describes, or
//! through the ones that are in the program, and writes what comes out and what every knob reads.
//!
//! `AQUILA_CHAINS` names the JSON file (a list of `{"name", "source", "steps"}`; without it every chain of the program is
//! played), `AQUILA_SOURCES` the folder of the recordings (48 kHz WAVs) and `AQUILA_CHAINS_OUT` the folder for the results.

use super::{Chain, Stage, View, vocals::{self, Band, Echoes, Ratio, Room, Step, Time}};
use crate::{app::App, plugins::{self, Plugins}};
use serde_json::{Value, json};

/// A step as JSON: `{"Gate": -48}`, `{"fet": ["R8", 7, 7, -9.3]}`, `{"Fx": {"effect", "knobs": {name: text}, "mix"}}`.
fn step(v: &Value) -> Result<Step, String> {
    if v == "Robot" { return Ok(Step::Robot); }
    let (kind, v) = v.as_object().and_then(|o| o.iter().next()).ok_or_else(|| format!("not a step: {v}"))?;
    let bad = || format!("{kind}: {v}");
    let one = || v.as_f64().ok_or_else(bad);
    let at = |i: usize| v.get(i).and_then(Value::as_f64).ok_or_else(bad);
    let field = |name: &str| v.get(name).and_then(Value::as_f64).ok_or_else(|| format!("{kind} needs {name}: {v}"));
    let text = |v: &Value| v.as_str().map(|s| -> &'static str { Box::leak(s.to_owned().into_boxed_str()) }).ok_or_else(bad);
    let room = |kind| Ok::<_, String>(Step::Space { kind, seconds: at(0)?, gap: at(1)?, mix: at(2)? });
    Ok(match kind.as_str() {
        "Hush" => Step::Hush(one()?),
        "Shift" => Step::Shift { pitch: field("pitch")? as i32, timbre: field("timbre")? },
        "Tune" => Step::Tune(one()?),
        "Eq" => Step::Eq(Box::leak(v.as_array().ok_or_else(bad)?.iter().map(|b| {
            let (kind, b) = b.as_object().and_then(|o| o.iter().next()).ok_or_else(bad)?;
            let pair = || Some((b.get(0)?.as_f64()?, b.get(1)?.as_f64()?));
            Some(match kind.as_str() {
                "LowCut" => Band::LowCut(b.as_f64().ok_or_else(bad)?),
                "HighCut" => Band::HighCut(b.as_f64().ok_or_else(bad)?),
                "Low" => pair().map(|(db, hz)| Band::Low(db, hz)).ok_or_else(bad)?,
                "Bell" => pair().map(|(db, hz)| Band::Bell(db, hz)).ok_or_else(bad)?,
                "High" => pair().map(|(db, hz)| Band::High(db, hz)).ok_or_else(bad)?,
                _ => return Err(bad()),
            }).ok_or_else(bad)
        }).collect::<Result<Vec<_>, String>>()?.into_boxed_slice())),
        "fet" => Step::Fet {
            ratio: match v.get(0).and_then(Value::as_str) { Some("R4") => Ratio::R4, Some("R8") => Ratio::R8, Some("R12") => Ratio::R12, Some("All") => Ratio::All, _ => return Err(bad()) },
            attack: at(1)?, release: at(2)?, output: at(3)?,
        },
        "opto" => Step::Opto { reduction: at(0)?, gain: at(1)? },
        "level" => Step::Level { threshold: at(0)?, ratio: 4., attack: 3., release: 120., gain: at(1)? },
        "Level" => Step::Level { threshold: field("threshold")?, ratio: field("ratio")?, attack: field("attack")?, release: field("release")?, gain: field("gain")? },
        "DeEss" => Step::DeEss(one()?),
        "Tape" => Step::Tape { hot: field("hot")?, dark: field("dark")? },
        "Drive" => Step::Drive { push: field("push")?, mix: field("mix")? },
        "Excite" => Step::Excite(one()?),
        "double" => Step::Double { cents: at(0)?, mix: at(1)? },
        "echo" => Step::Echo {
            time: match v.get(0).ok_or_else(bad)? {
                Value::String(s) => Time::Beats(match s.as_str() { "QUARTER" => 1., "DOTTED" => 1.5, "EIGHTH" => 0.5, "TRIPLET" => 1. / 3., "SIXTEENTH" => 0.25, _ => return Err(bad()) }),
                t => match (t.get("beats").and_then(Value::as_f64), t.get("ms").and_then(Value::as_f64)) { (Some(b), _) => Time::Beats(b), (_, Some(ms)) => Time::Ms(ms), _ => return Err(bad()) },
            },
            feedback: at(1)?, mix: at(2)?,
            style: match v.get(3).and_then(Value::as_str) { Some("Centre") | None => Echoes::Centre, Some("PingPong") => Echoes::PingPong, Some("Worn") => Echoes::Worn, _ => return Err(bad()) },
        },
        "room" => room(Room::Small)?,
        "plate" => room(Room::Plate)?,
        "chamber" => room(Room::Chamber)?,
        "hall" => room(Room::Hall)?,
        "Fx" => Step::Fx {
            effect: text(v.get("effect").ok_or_else(bad)?)?,
            knobs: Box::leak(v.get("knobs").and_then(Value::as_object).into_iter().flatten().map(|(k, t)| Ok((text(&json!(k))?, text(t)?)))
                .collect::<Result<Vec<_>, String>>()?.into_boxed_slice()),
            mix: v.get("mix").and_then(Value::as_f64).unwrap_or(100.),
        },
        "Preset" => Step::Preset { effect: text(v.get("effect").ok_or_else(bad)?)?, preset: text(v.get("preset").ok_or_else(bad)?)?, mix: v.get("mix").and_then(Value::as_f64).unwrap_or(100.) },
        _ => return Err(format!("no such step: {kind}")),
    })
}

/// The two sides of a 48 kHz WAV of 16, 24 or 32-bit integers or 32-bit floats.
fn read(path: &std::path::Path) -> [Vec<f32>; 2] {
    let b = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let (mut at, mut format, mut data) = (12, (0u16, 0usize, 0u32, 0usize), &b[..0]);
    while at + 8 <= b.len() {
        let len = u32::from_le_bytes(b[at + 4..at + 8].try_into().unwrap()) as usize;
        let body = &b[at + 8..(at + 8 + len).min(b.len())];
        match &b[at..at + 4] {
            b"fmt " => {
                let word = |i: usize| u16::from_le_bytes([body[i], body[i + 1]]);
                let kind = if word(0) == 0xfffe { word(24) } else { word(0) };
                format = (kind, usize::from(word(2)), u32::from_le_bytes(body[4..8].try_into().unwrap()), usize::from(word(14)) / 8);
            }
            b"data" => data = body,
            _ => {}
        }
        at += 8 + len + len % 2;
    }
    let (kind, channels, rate, bytes) = format;
    assert_eq!(rate, 48000, "{}", path.display());
    let value = |s: &[u8]| match (kind, bytes) {
        (3, 4) => f32::from_le_bytes(s.try_into().unwrap()),
        (1, 2) => f32::from(i16::from_le_bytes(s.try_into().unwrap())) / 32768.,
        (1, 3) => (i32::from_le_bytes([0, s[0], s[1], s[2]]) as f64 / 2f64.powi(31)) as f32,
        (1, 4) => (f64::from(i32::from_le_bytes(s.try_into().unwrap())) / 2f64.powi(31)) as f32,
        other => panic!("{}: {other:?}", path.display()),
    };
    let side = |c: usize| data.chunks_exact(bytes * channels).map(|f| value(&f[c * bytes..(c + 1) * bytes])).collect::<Vec<_>>();
    [side(0), side(channels - 1)]
}

fn write(path: &std::path::Path, sound: &[Vec<f32>; 2]) {
    let len = sound[0].len() as u32 * 8;
    let mut b = Vec::with_capacity(len as usize + 44);
    b.extend(b"RIFF"); b.extend((36 + len).to_le_bytes()); b.extend(b"WAVEfmt "); b.extend(16u32.to_le_bytes());
    b.extend(3u16.to_le_bytes()); b.extend(2u16.to_le_bytes()); b.extend(48000u32.to_le_bytes()); b.extend(384_000u32.to_le_bytes());
    b.extend(8u16.to_le_bytes()); b.extend(32u16.to_le_bytes()); b.extend(b"data"); b.extend(len.to_le_bytes());
    for (l, r) in sound[0].iter().zip(&sound[1]) { b.extend(l.to_le_bytes()); b.extend(r.to_le_bytes()); }
    std::fs::write(path, b).unwrap();
}

/// Plays `sound` through a chain as the mixer does, and says of every effect what its knobs read and what it did.
pub(super) fn play(app: &mut App, chain: &Chain, sound: &mut [Vec<f32>; 2]) -> Result<Vec<Value>, String> {
    let level = |s: &[Vec<f32>; 2]| 10. * (s.iter().flatten().map(|v| f64::from(*v).powi(2)).sum::<f64>() / (2 * s[0].len()) as f64).max(1e-20).log10();
    let mut said = Vec::new();
    for stage in &chain.stages {
        super::insert(app, &[Chain { name: "One".into(), group: 1, stages: vec![stage.clone()], favorite: false, words: "" }], 2, Some(0))?;
        let mut plugin = app.plugins.hosted[&plugins::fx_key(2, 0)].plugin.lock().map_err(|_| "busy")?;
        if !plugin.activate(48000) { return Err(format!("{} does not start", stage.name)); }
        let before = sound.clone();
        let [left, right] = &mut *sound;
        for (left, right) in left.chunks_mut(512).zip(right.chunks_mut(512)) { plugin.process_fx(48000, left, right); }
        let late = plugin.latency() as usize;
        for (wet, dry) in sound.iter_mut().zip(&before) {
            for (i, wet) in wet.iter_mut().enumerate() {
                if !wet.is_finite() { return Err(format!("{} gives something that is not a number", stage.name)); }
                let dry = i.checked_sub(late).map_or(0., |i| dry[i]);
                *wet = dry + (*wet - dry) * stage.mix as f32;
            }
        }
        let knobs: serde_json::Map<String, Value> = (0..plugin.param_count()).filter_map(|i| plugin.param_info(i)).filter(|i| !i.hidden && !i.read_only)
            .filter_map(|i| { let v = plugin.param_value(i.id)?; ((v - i.default).abs() > 1e-6).then(|| (i.name.clone(), json!(plugin.param_text(i.id, v).unwrap_or_default()))) }).collect();
        let peak = sound.iter().flatten().fold(0f32, |a, x| a.max(x.abs()));
        let tail = sound.iter().flat_map(|x| &x[x.len() - x.len() / 4..]).fold(0f32, |a, x| a.max(x.abs()));
        let db = |x: f32| 20. * f64::from(x).max(1e-10).log10();
        said.push(json!({ "effect": stage.name, "mix": stage.mix, "late": late, "dB": level(sound) - level(&before), "peak": db(peak), "tail": db(tail), "knobs": knobs }));
        drop(plugin);
        crate::history::undo(&mut app.state);
        app.mixer_tick();
    }
    Ok(said)
}

pub(super) fn app() -> App {
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
    app.plugins = Plugins::builtins();
    app.state.plugdb.rebuild(&app.state.session.plugins);
    app.state.selected_mixer = 2;
    app
}

#[test]
#[ignore = "a bench for writing chains, run by hand"]
fn chains_are_played_for_whoever_writes_them() {
    let folder = |name: &str| std::path::PathBuf::from(std::env::var_os(name).unwrap_or_else(|| panic!("{name} is not set")));
    let (sources, out) = (folder("AQUILA_SOURCES"), folder("AQUILA_CHAINS_OUT"));
    std::fs::create_dir_all(&out).unwrap();
    let mut app = app();
    if std::env::var_os("AQUILA_KNOBS").is_some() {
        // What there is to turn: every effect with its knobs, what they read at both ends and as they come, and its presets.
        let mut list = serde_json::Map::new();
        for index in 0..app.plugins.effects.len() {
            let name = app.plugins.effects[index].desc.name.clone();
            let Ok(hosted) = app.plugins.prepare_effect(index, None, true) else { continue };
            let plugin = hosted.plugin.lock().unwrap();
            let knobs: serde_json::Map<String, Value> = (0..plugin.param_count()).filter_map(|i| plugin.param_info(i)).filter(|i| !i.hidden && !i.read_only).map(|i| {
                let read = |v: f64| plugin.param_text(i.id, v).unwrap_or_default();
                let words = if i.steps > 0 && i.steps <= 40 { json!((0..=i.steps).map(|s| read(f64::from(s) / f64::from(i.steps))).collect::<Vec<_>>()) }
                    else { json!([read(0.), read(0.25), read(0.5), read(0.75), read(1.)]) };
                (i.name.clone(), json!({ "comes": read(i.default), "reads": words }))
            }).collect();
            let presets: Vec<String> = crate::presets::factory(&name).into_iter().map(|p| p.name).collect();
            list.insert(name, json!({ "knobs": knobs, "presets": presets }));
        }
        std::fs::write(out.join("knobs.json"), serde_json::to_vec_pretty(&list).unwrap()).unwrap();
        return;
    }
    let only = std::env::var("AQUILA_ONLY").unwrap_or_default().to_lowercase();
    let chains: Vec<(Chain, String)> = match std::env::var_os("AQUILA_CHAINS") {
        Some(path) => serde_json::from_slice::<Vec<Value>>(&std::fs::read(path).unwrap()).unwrap().iter().map(|c| {
            let name = c["name"].as_str().expect("a name").to_owned();
            let stages = c["steps"].as_array().expect("steps").iter()
                .map(|s| step(s).map(|s| Stage::from(vocals::set(&s))).unwrap_or_else(|e| panic!("{name}: {e}"))).collect();
            (Chain { name, group: 1, stages, favorite: false, words: "" }, c["source"].as_str().expect("a source").to_owned())
        }).collect(),
        None => {
            let source = std::env::var("AQUILA_SOURCE").expect("AQUILA_SOURCE: the recording for the program's own chains");
            View::load().chains.into_iter().map(|c| (c, source.clone())).collect()
        }
    };
    let mut report = Vec::new();
    for (chain, source) in chains.iter().filter(|(c, _)| c.name.to_lowercase().contains(&only)) {
        let mut sound = read(&sources.join(format!("{source}.wav")));
        // Two seconds more, for what rings on.
        for side in &mut sound { side.extend(std::iter::repeat_n(0., 96_000)); }
        let said = play(&mut app, chain, &mut sound);
        let file = format!("{}.wav", chain.name.replace(['/', ':'], "-"));
        if said.is_ok() { write(&out.join(&file), &sound); }
        report.push(match said {
            Ok(said) => json!({ "name": chain.name, "source": source, "file": file, "steps": said }),
            Err(e) => { println!("!! {}: {e}", chain.name); json!({ "name": chain.name, "source": source, "error": e }) }
        });
    }
    std::fs::write(out.join("report.json"), serde_json::to_vec_pretty(&report).unwrap()).unwrap();
}
