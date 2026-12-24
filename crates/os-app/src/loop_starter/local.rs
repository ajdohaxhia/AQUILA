// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Personal folders and original two-bar starter grooves.
use super::*;
use std::io::Write;

pub(super) const FOLDERS: &str = "visible_loop-starter-folders";
const SETTING: &str = "loop_starter_personal_folders";

fn folders() -> Vec<PathBuf> {
    crate::settings_file::get(SETTING)
        .and_then(|v| serde_json::from_str(&v).ok())
        .unwrap_or_default()
}

fn save(paths: &[PathBuf]) {
    if let Ok(value) = serde_json::to_string(paths) {
        crate::settings_file::write(SETTING, &value);
    }
}

pub(crate) fn folder_chosen(app: &mut App, path: &Path) {
    if !path.is_dir() {
        return;
    }
    let mut paths = folders();
    if !paths.iter().any(|existing| existing == path) {
        paths.push(path.to_owned());
        save(&paths);
    }
    command(app, Command::FolderMenu);
}

pub(super) fn command(app: &mut App, command: Command) {
    use crate::{
        filedlg::{FileDlg, Mode},
        playlist::{Cmd, PItem, Popup},
        rack::RCmd,
    };
    if !crate::workspace_visibility::shown(FOLDERS) || !ensure_form(app) {
        return;
    }
    let mut paths = folders();
    match command {
        Command::FolderMenu => {
            let item =
                |name: &'static str, cmd| PItem::new(name, Cmd::Rack(RCmd::LoopStarterAction(cmd)));
            let mut items = vec![item("Add loop folder...", Command::AddFolder)];
            for (i, path) in paths.iter().enumerate() {
                items.push(PItem::sub(
                    path.display().to_string(),
                    vec![
                        item("Generate from folder", Command::UseFolder(i)),
                        item("Remove from Loop Starter", Command::ForgetFolder(i)),
                    ],
                ));
            }
            app.state.playlist.popup = Some(Popup {
                x: app.mouse.0,
                y: app.mouse.1,
                items,
                sub: None,
                scroll: [0; 2],
                cascade: Vec::new(),
            });
        }
        Command::AddFolder => app.file_dialog(FileDlg::new(
            Mode::Folder,
            "Choose a personal loop folder",
            "Samples",
            crate::dialog::Then::LoopStarterPersonalFolder,
        )),
        Command::ForgetFolder(i) if i < paths.len() => {
            paths.remove(i);
            save(&paths);
            super::open_genres(app);
        }
        Command::UseFolder(i) if i < paths.len() => {
            let form = app.state.loop_starter.as_mut().unwrap();
            form.folder = Some(paths[i].clone());
            form.genre = None;
            select_genre(app, GENRES.len());
        }
        _ => {}
    }
    app.invalidate();
}

pub(super) fn choose(
    form: &mut Form,
    genre: usize,
    tempo: f64,
) -> Result<Vec<Layer>, &'static str> {
    if genre < GENRES.len() {
        return original(form, genre);
    }
    let root = form
        .folder
        .as_deref()
        .ok_or("Choose a personal loop folder first.")?;
    let mut dirs = vec![root.to_owned()];
    let mut samples = Vec::new();
    while let Some(dir) = dirs.pop() {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_dir() {
                dirs.push(path);
            } else if kind.is_file()
                && path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|ext| {
                        ["wav", "flac", "aif", "aiff", "ogg", "mp3"]
                            .iter()
                            .any(|x| ext.eq_ignore_ascii_case(x))
                    })
            {
                samples.push(path);
            }
        }
    }
    form.roll = form.roll.wrapping_add(1);
    samples.sort_by_cached_key(|p| {
        (
            form.local_layers.iter().any(|l| Path::new(&l.path) == p),
            form.random.hash_one((form.roll, p)),
        )
    });
    let layers: Vec<_> = samples
        .into_iter()
        .filter_map(|path| {
            let (frames, hz) = os_engine::sample::length(&path)?;
            if frames == 0 || hz == 0 {
                return None;
            }
            let name = path.file_stem()?.to_string_lossy().into_owned();
            let words: Vec<_> = name.split(|c: char| !c.is_ascii_alphanumeric()).collect();
            let bpm = words
                .iter()
                .enumerate()
                .find_map(|(i, w)| {
                    let v = w.to_ascii_lowercase();
                    let digits = v.strip_suffix("bpm").or_else(|| {
                        words
                            .get(i + 1)
                            .is_some_and(|s| s.eq_ignore_ascii_case("bpm"))
                            .then_some(*w)
                    })?;
                    digits
                        .parse::<u16>()
                        .ok()
                        .filter(|n| (30..=300).contains(n))
                })
                .map(f64::from)
                .unwrap_or(tempo);
            let beats = ((frames as f64 / f64::from(hz)) * bpm / 60.)
                .round()
                .clamp(1., 256.) as u32;
            Some(Layer {
                path: path.to_string_lossy().into_owned(),
                name,
                beats,
                gain: 0.75,
            })
        })
        .take(4)
        .collect();
    if layers.is_empty() {
        Err("No readable loops found in this folder or its subfolders.")
    } else {
        Ok(layers)
    }
}

fn original(form: &mut Form, genre: usize) -> Result<Vec<Layer>, &'static str> {
    let family = match GENRES[genre] {
        "R&B" => "Soul / R&B",
        "Neo Soul" => "Neo soul / R&B",
        x => x,
    };
    let grooves: Vec<_> = crate::arranger::performance::original_grooves()
        .into_iter()
        .filter(|g| g.family == family)
        .collect();
    if grooves.is_empty() {
        return Err("No grooves are available for this genre.");
    }
    let mut index = form.random.hash_one((form.roll, genre)) as usize % grooves.len();
    let dir = form.root.join("Original grooves");
    let file = |i: usize, role: usize| {
        dir.join(format!(
            "{}-{}.wav",
            grooves[i]
                .id
                .trim_start_matches("ml-original/")
                .trim_end_matches(".mid"),
            role
        ))
    };
    if grooves.len() > 1
        && form
            .local_layers
            .first()
            .is_some_and(|l| Path::new(&l.path) == file(index, 0))
    {
        index = (index + 1) % grooves.len();
    }
    form.roll = form.roll.wrapping_add(1);
    std::fs::create_dir_all(&dir).map_err(|_| "Cannot write to the Loop Starter folder.")?;
    (0..4)
        .map(|role| {
            let path = file(index, role);
            if !path.is_file() {
                let mut temp = tempfile::NamedTempFile::new_in(&dir)
                    .map_err(|_| "Cannot create a groove file.")?;
                render_wav(&mut temp, &grooves[index], role)
                    .map_err(|_| "Cannot write the groove file.")?;
                if temp.persist_noclobber(&path).is_err() && !path.is_file() {
                    return Err("Cannot save the groove file.");
                }
            }
            Ok(Layer {
                path: path.to_string_lossy().into_owned(),
                name: ROLE_LABELS[role].into(),
                beats: 8,
                gain: GAINS[role],
            })
        })
        .collect()
}

fn render_wav(
    mut out: impl Write,
    groove: &crate::arranger::performance::Performance,
    role: usize,
) -> std::io::Result<()> {
    let rate = 22050u32;
    let tick = f64::from(rate) * 60. / (f64::from(groove.bpm) * 96.);
    let mut mix = vec![0f32; (768. * tick).round() as usize];
    let mut rng = 601u32;
    for &[position, key, velocity, _] in &groove.drums {
        if role > 0
            && (role == 1 && key != 36
                || role == 2 && key != 42
                || role == 3 && !matches!(key, 37 | 38))
        {
            continue;
        }
        let start = (f64::from(position) * tick).round() as usize;
        let mut last = 0.;
        for (i, frame) in mix
            .iter_mut()
            .skip(start)
            .take((rate / 3) as usize)
            .enumerate()
        {
            let t = i as f32 / rate as f32;
            rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
            let noise = rng as f32 / u32::MAX as f32 * 2. - 1.;
            let high = (noise - last) * 0.5;
            last = noise;
            let hit = match key {
                36 => {
                    (std::f32::consts::TAU * (48. * t + 2. * (1. - (-40. * t).exp()))).sin()
                        * (-19. * t).exp()
                }
                38 => {
                    (0.65 * noise + 0.35 * (std::f32::consts::TAU * 171. * t).sin())
                        * (-32. * t).exp()
                }
                42 => 0.50 * high * (-85. * t).exp(),
                _ => 0.7 * (std::f32::consts::TAU * 720. * t).sin() * (-115. * t).exp(),
            };
            *frame += hit * velocity as f32 / 150.;
        }
    }
    let size = (mix.len() * 2) as u32;
    out.write_all(b"RIFF")?;
    out.write_all(&(36 + size).to_le_bytes())?;
    out.write_all(b"WAVEfmt ")?;
    out.write_all(&16u32.to_le_bytes())?;
    out.write_all(&1u16.to_le_bytes())?;
    out.write_all(&1u16.to_le_bytes())?;
    out.write_all(&rate.to_le_bytes())?;
    out.write_all(&(rate * 2).to_le_bytes())?;
    out.write_all(&2u16.to_le_bytes())?;
    out.write_all(&16u16.to_le_bytes())?;
    out.write_all(b"data")?;
    out.write_all(&size.to_le_bytes())?;
    let pcm: Vec<_> = mix
        .into_iter()
        .flat_map(|x| ((x.clamp(-1., 1.) * 32767.).round() as i16).to_le_bytes())
        .collect();
    out.write_all(&pcm)
}
