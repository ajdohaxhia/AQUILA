// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
mod drum_parts;
use crate::app::Action;
use os_model::Note;
use std::path::{Path, PathBuf};

fn app() -> App {
    crate::transport::headless();
    let mut app = App::new(None);
    app.plugins = crate::plugins::Plugins::builtins();
    *app.state.project = crate::app::test_project();
    app.state.project.tempo = Some(120.);
    app.state.tempo = 120.;
    pl::arr_mut(&mut app.state);
    app.state.file = None;
    app.state.path = None;
    app
}
fn form(app: &App) -> &Form {
    match &app.state.dialogs.last().expect("Arranger workspace").body {
        Body::Arranger(f) => f,
        _ => panic!("Wrong workspace"),
    }
}
fn finish_guide(app: &mut App) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(40);
    while form(app).worker.is_some() {
        tick(app);
        assert!(std::time::Instant::now() < deadline, "Guide timed out");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        form(app).analysis_error.is_none(),
        "{:?}",
        form(app).analysis_error
    );
}
fn settings(p: &Project) -> Settings {
    serde_json::from_str(
        p.arrangement()
            .unwrap()
            .timeline
            .arranger
            .as_deref()
            .unwrap(),
    )
    .unwrap()
}
fn output() -> PathBuf {
    let path = os_paths::user_dir().unwrap().join("arranger-verification");
    std::fs::create_dir_all(&path).unwrap();
    path
}
fn render(file: &Path, wav: &Path, seconds: f64) -> f32 {
    crate::render::render(&crate::render::Opts {
        project: file.into(),
        out: wav.into(),
        seconds: Some(seconds),
        rate: 48000,
        hosted: crate::render::Hosted::Builtin,
        from: 0,
    })
    .unwrap();
    let data = std::fs::read(wav).unwrap();
    let offset = data.windows(4).position(|v| v == b"data").unwrap() + 8;
    data[offset..]
        .chunks_exact(4)
        .map(|v| f32::from_le_bytes(v.try_into().unwrap()).abs())
        .fold(0., f32::max)
}
fn guitar(path: &Path) {
    let rate = 16000u32;
    let mut pcm = Vec::new();
    for frame in 0..rate * 8 {
        let t = frame as f64 / f64::from(rate);
        let tones = if t < 1.5 {
            [45., 52., 57., 60.]
        } else if t < 4. {
            [48., 55., 60., 64.]
        } else {
            [43., 50., 55., 59.]
        };
        let env = if t < 0.25 || (3.0..4.0).contains(&t) {
            0.
        } else {
            (-2.4 * (t % 0.5)).exp()
        };
        let sample = tones
            .into_iter()
            .enumerate()
            .map(|(i, key)| {
                let phase = std::f64::consts::TAU
                    * 440.
                    * 2_f64.powf((key - 69.) / 12.)
                    * (t - i as f64 * 0.008).max(0.);
                phase.sin() + 0.23 * (2. * phase).sin()
            })
            .sum::<f64>()
            * 0.13
            * env;
        pcm.extend_from_slice(&((sample * 32767.) as i16).to_le_bytes());
    }
    let mut wav = Vec::from(*b"RIFF");
    wav.extend((36 + pcm.len() as u32).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(rate.to_le_bytes());
    wav.extend((rate * 2).to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend((pcm.len() as u32).to_le_bytes());
    wav.extend(pcm);
    std::fs::write(path, wav).unwrap();
}
#[test]
fn recorded_guide_preview_apply_undo_reopen_and_protect() {
    let dir = output();
    let file = dir.join("guitar-band.lmn");
    let source = dir.join("strummed-guide.wav");
    guitar(&source);
    let mut a = app();
    pl::import_audio_clip(&mut a.state, source.to_str().unwrap(), 0, 0).unwrap();
    let original = pl::clips(&a.state)[0].clone();
    let original_channels = a.state.project.channels.len();
    pl::run(&mut a, pl::Cmd::Arranger(original.track, 3));
    finish_guide(&mut a);
    assert!(!form(&a).guide.chords.is_empty());
    assert!(!form(&a).guide.accents.is_empty());
    assert!(form(&a).guide.rests.len() >= 2, "pickup and band stop");
    command(&mut a, Hit::Preview);
    let draft = form(&a).draft.as_ref().expect("preview project");
    let expected = settings(draft);
    assert_eq!(expected.links.len(), 4);
    assert_eq!(a.state.project.channels.len(), original_channels);
    command(&mut a, Hit::Apply);
    assert!(a.state.dialogs.is_empty());
    assert_eq!(settings(&a.state.project).inputs, expected.inputs);
    assert!(pl::clips(&a.state).contains(&original));
    assert_eq!(a.state.project.channels.len(), original_channels + 2);
    history::undo(&mut a.state).unwrap();
    assert_eq!(pl::clips(&a.state), [original.clone()]);
    assert_eq!(a.state.project.channels.len(), original_channels);
    history::redo(&mut a.state).unwrap();
    assert_eq!(settings(&a.state.project).links.len(), 4);
    a.save_to(file.clone());
    assert!(file.is_file());
    let mut b = app();
    b.open(file.clone());
    b.sync_wrapped();
    let cfg = settings(&b.state.project);
    let bass = &cfg
        .links
        .iter()
        .find(|l| l.section == 0 && l.role == 1)
        .unwrap();
    let drums = &cfg
        .links
        .iter()
        .find(|l| l.section == 1 && l.role == 0)
        .unwrap();
    let edited = b
        .state
        .project
        .patterns
        .iter_mut()
        .find(|p| p.number == drums.number)
        .unwrap();
    edited.notes[0].velocity = 17;
    let untouched = fingerprint(edited);
    open(&mut b, None, 7);
    finish_guide(&mut b);
    command(&mut b, Hit::Sound(1));
    command(&mut b, Hit::Variation(1));
    command(&mut b, Hit::Apply);
    assert!(b.state.dialogs.is_empty());
    let changed = settings(&b.state.project);
    let current = changed
        .links
        .iter()
        .find(|l| l.section == 0 && l.role == 1)
        .unwrap();
    assert_ne!(current.sound, bass.sound, "Reopened bass sound updated");
    assert_eq!(
        fingerprint(b.state.project.pattern(drums.number).unwrap()),
        untouched
    );
    assert!(render(&file, &dir.join("guitar-band.wav"), 2.) > 0.005);
}
#[test]
fn techno_beat_preserves_notes_and_reopens() {
    let mut a = app();
    let len = a.state.project.bar_ticks() * 4;
    let seed = &mut a.state.project.patterns[0];
    seed.length = Some(len);
    seed.notes = vec![
        Note::step(0, 0),
        Note {
            velocity: 61,
            ..Note::step(2, 57)
        },
        Note::step(3, 384),
    ];
    let original = seed.clone();
    pl::arr_mut(&mut a.state).clips.push(Clip::new(
        0,
        len,
        0,
        ClipSource::Pattern(original.number),
    ));
    let old = a.state.project.arrangement().unwrap().number;
    open(&mut a, None, 7);
    command(&mut a, Hit::Mode(1));
    command(&mut a, Hit::Genre(6));
    finish_guide(&mut a);
    command(&mut a, Hit::Preview);
    assert_eq!(a.state.project.arrangements.len(), 1);
    command(&mut a, Hit::Apply);
    assert!(a.state.dialogs.is_empty());
    let cfg = settings(&a.state.project);
    assert!(cfg.exact);
    assert_eq!(
        cfg.sections
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>(),
        ["Intro", "Build", "Drop", "Breakdown"]
    );
    for l in cfg.links.iter().filter(|l| l.role == BEAT) {
        assert_ne!(l.number, original.number);
        assert_eq!(
            a.state.project.pattern(l.number).unwrap().notes,
            original.notes
        )
    }
    assert_eq!(
        a.state
            .project
            .arrangements
            .iter()
            .find(|v| v.number == old)
            .unwrap()
            .clips
            .len(),
        1
    );
    let file = output().join("techno.lmn");
    a.save_to(file.clone());
    let mut b = app();
    b.open(file.clone());
    assert_eq!(settings(&b.state.project).sections.len(), 4);
    assert!(render(&file, &output().join("techno.wav"), 2.) > 0.005);
}
#[test]
fn every_player_sound_exports_offline() {
    let dir = output();
    let mut tested = std::collections::HashSet::new();
    for role in 0..PLAYERS {
        for (idx, &(program, _)) in SOUNDS[role].iter().enumerate() {
            let source = ml_pure_player::catalog::source(role,idx);
            if !tested.insert(source) || source.0.is_empty() && !ml_pure_player::gm_installed() { continue; }
            let studio = studio_selected(role, idx);
            if music::pack_for(role,idx).is_some_and(|i| !packs::PACKS[i].installed()) {
                continue;
            }
            let patch = if studio {
                format!("studio-{role}-{idx}")
            } else {
                format!("preset-{program}")
            };
            let mut a = app();
            a.state.project.channels.clear();
            let ch = program_channel(&a, role, idx, 0, 1).unwrap();
            a.state.project.channels.push(ch);
            a.state.project.patterns[0].notes = vec![Note {
                key: music::pack_for(role,idx).and_then(|i| packs::PACKS[i].key_range)
                    .map_or([38, 40, 64, 64, 47][role], |[lo,hi]| (lo+hi)/2),
                length: 96,
                velocity: 105,
                ..Note::step(0, 0)
            }];
            if source.0.is_empty() && role == 0 {
                a.state.project.patterns[0].notes = (24..=96).map(|key| Note { key, velocity:95, length:4,
                    ..Note::step(0, u32::from(key-24)) }).collect();
            }
            pl::arr_mut(&mut a.state)
                .clips
                .push(Clip::new(0, 384, 0, ClipSource::Pattern(1)));
            let file = dir.join(format!("{patch}.lmn"));
            a.sync_wrapped();
            a.save_to(file.clone());
            drop(a);
            let peak = render(&file, &dir.join(format!("{patch}.wav")), 0.8);
            // Effects such as GM Breath Noise are deliberately quiet at the test velocity.
            let floor = if source.0.is_empty() { 1e-6 } else { 0.001 };
            assert!(peak > floor && peak <= 1.0, "role {role}, bank {}, preset {program}, peak {peak}",source.2);
        }
    }
}

#[test]
fn playable_kits_render_each_articulation_at_three_velocities() {
    for sound in 5..=8 {
        let mut a = app();
        a.state.project.channels = vec![program_channel(&a, 0, sound, 0, 1).unwrap()];
        let ppq = u32::from(a.state.project.ppq);
        let keys = ml_pure_player::drummer::KEYS;
        let mut notes = Vec::new();
        for (i, key) in keys.iter().enumerate() {
            for (layer, vel) in [48, 84, 112].into_iter().enumerate() {
                notes.push(Note {
                    key: u16::from(*key),
                    length: ppq / 2,
                    velocity: vel,
                    ..Note::step(0, (i * 3 + layer) as u32 * ppq * 4)
                });
            }
        }
        let duration = notes.len() as u32 * ppq * 4;
        a.state.project.patterns[0].notes = notes;
        a.state.project.patterns[0].length = Some(duration);
        pl::arr_mut(&mut a.state).clips = vec![Clip::new(0, duration, 0, ClipSource::Pattern(1))];
        a.sync_wrapped();
        let path = output().join(format!("kit-{sound}.lmn"));
        a.save_to(path.clone());
        drop(a);
        let wav = path.with_extension("wav");
        assert!(render(&path, &wav, 54.) < 1.);
        let bytes = std::fs::read(wav).unwrap();
        let at = bytes.windows(4).position(|t| t == b"data").unwrap() + 8;
        let peak = |hit: usize| {
            bytes[at + hit * 96000 * 8..at + (hit * 96000 + 12000) * 8]
                .chunks_exact(4)
                .map(|v| f32::from_le_bytes(v.try_into().unwrap()).abs())
                .fold(0., f32::max)
        };
        let mut medium = Vec::new();
        for (i, key) in keys.iter().enumerate() {
            let levels = [peak(i * 3), peak(i * 3 + 1), peak(i * 3 + 2)];
            assert!(
                levels[0] > 0.001 && levels[1] > levels[0] && levels[2] > levels[1],
                "kit {sound} key {key}: {levels:?}"
            );
            medium.push(levels[1]);
        }
        assert!(
            medium[0] > 0.075 && medium[0] > medium[1] * 0.7 && medium[2] > medium[1] * 0.19,
            "kit {sound} balance {medium:?}"
        );
    }
}

#[test]
fn drummer_library_and_section_editor_roundtrip() {
    let mut a = app();
    open(&mut a, None, 7);
    let mut names = std::collections::HashSet::new();
    let mut grooves = std::collections::HashSet::new();
    for g in 0..8 {
        for i in 0..12 {
            let groove = performance::groove_at(g, i);
            assert!(names.insert(groove.name.clone()), "{}", groove.name);
            assert!(
                grooves.insert(groove.hits()),
                "Duplicate drum notes in {}",
                groove.name
            );
        }
    }
    command(&mut a, Hit::Select(Picker::Form, 5));
    assert_eq!(
        form(&a)
            .cfg
            .sections
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>(),
        ["Verse", "Verse", "Chorus", "Verse", "Chorus", "Bridge"]
    );
    command(&mut a, Hit::PickSection(2));
    command(&mut a, Hit::Rename);
    a.dialog_key(
        &winit::keyboard::Key::Character("Hook".into()),
        false,
        false,
    );
    a.dialog_key(
        &winit::keyboard::Key::Named(winit::keyboard::NamedKey::Enter),
        false,
        false,
    );
    command(&mut a, Hit::SetBars(3));
    command(&mut a, Hit::MoveTo(1));
    command(&mut a, Hit::Select(Picker::Groove, 10));
    command(&mut a, Hit::Stop);
    command(&mut a, Hit::Select(Picker::Activity(0), 2));
    command(&mut a, Hit::Select(Picker::FillGroove, 7));
    command(&mut a, Hit::AddSection);
    command(&mut a, Hit::RemoveSection);
    command(&mut a, Hit::PickSection(1));
    command(&mut a, Hit::PieceMenu(36));
    command(&mut a, Hit::Select(Picker::Piece, 1));
    assert_eq!(
        form(&a).cfg.pieces.get(&36),
        Some(&ml_pure_player::drummer::Piece::Factory(1))
    );
    command(&mut a, Hit::Apply);
    let cfg = settings(&a.state.project);
    assert_eq!(cfg.sections.len(), 6);
    let hook = &cfg.sections[1];
    assert_eq!(
        (
            &*hook.name,
            hook.bars,
            hook.direction.groove(0),
            hook.direction.fill_groove,
            hook.direction.activity
        ),
        ("Hook", 3, 10, Some(7), [1, 0, 0])
    );
    let link = cfg
        .links
        .iter()
        .find(|l| l.section == 1 && l.role == 0)
        .unwrap();
    let id = link.number;
    let pat = a.state.project.pattern(id).unwrap();
    let from = pat
        .notes
        .iter()
        .find(|n| n.position < a.state.project.bar_ticks())
        .unwrap();
    let note = *from;
    let step = (note.position * 16 / a.state.project.bar_ticks()) as u8;
    open(&mut a, None, 7);
    command(&mut a, Hit::MoveNote(0, step, note.key, 0, step, 54));
    command(&mut a, Hit::Apply);
    let notes = &a.state.project.pattern(id).unwrap().notes;
    assert!(notes.iter().any(|n| n.key == 54
        && n.position == note.position
        && n.length == note.length
        && n.velocity == note.velocity));
    assert!(!notes.contains(&note));
    history::undo(&mut a.state).unwrap();
    assert!(a.state.project.pattern(id).unwrap().notes.contains(&note));
    history::redo(&mut a.state).unwrap();
    open(&mut a, None, 7);
    command(&mut a, Hit::PickSection(1));
    command(&mut a, Hit::RemoveSection);
    command(&mut a, Hit::Apply);
    assert!(
        pl::clips(&a.state)
            .iter()
            .all(|c| c.source != ClipSource::Pattern(id))
    );
    assert_eq!(settings(&a.state.project).sections.len(), 5);
}
#[test]
fn audition_modes_and_portable_replacement_use_the_selected_kit() {
    let mut a = app();
    let root = output();
    let wave = root.join("one-shot-transfer.wav");
    guitar(&wave);
    let imported = ml_pure_player::drummer::wave(&wave).unwrap();
    pl::import_audio_clip(&mut a.state, wave.to_str().unwrap(), 0, 0).unwrap();
    let track = pl::clips(&a.state)[0].track;
    pl::run(&mut a, pl::Cmd::Arranger(track, 3));
    finish_guide(&mut a);
    for mode in 0..3 {
        command(&mut a, Hit::Select(Picker::Monitor, mode));
        let f = form(&a);
        let mut p = generation(&a, f).unwrap();
        let cfg = settings(&p);
        monitor_mix(&mut p, f, &cfg);
        let audible: Vec<_> = p
            .arrangement()
            .unwrap()
            .clips
            .iter()
            .filter(|c| !c.muted)
            .collect();
        assert_eq!(audible.iter().any(|c| c.track == track), mode != 0);
        for link in &cfg.links {
            assert_eq!(
                audible
                    .iter()
                    .any(|c| c.source == ClipSource::Pattern(link.number)),
                link.role == 0 || mode == 2
            );
        }
    }
    command(&mut a, Hit::PieceMenu(38));
    if let Body::Arranger(f) = &mut a.state.dialogs.last_mut().unwrap().body {
        f.cfg.pieces.insert(38, imported.clone());
        f.draft = None;
    }
    command(&mut a, Hit::Apply);
    let song = root.join("portable-drum-sample.lmn");
    a.save_to(song.clone());
    drop(a);
    let mut b = app();
    b.open(song.clone());
    let cfg = settings(&b.state.project);
    assert_eq!(cfg.pieces.get(&38), Some(&imported));
    let link = cfg.links.iter().find(|l| l.role == 0).unwrap();
    let id = b.state.project.pattern(link.number).unwrap().notes[0].channel;
    let mut results = Vec::new();
    for (key, label) in [(36, "kick"), (38, "replaced-snare"), (42, "hat")] {
        prepare_kit_hit(&mut b.state.project, id, key);
        let path = root.join(format!("kit-tap-{label}.lmn"));
        b.save_to(path.clone());
        let out = path.with_extension("wav");
        assert!(render(&path, &out, 1.) > 0.001, "{label}");
        let bytes = std::fs::read(out).unwrap();
        let first = bytes.windows(4).position(|v| v == b"data").unwrap() + 8;
        let onset = bytes[first..]
            .chunks_exact(8)
            .position(|v| f32::from_le_bytes(v[..4].try_into().unwrap()).abs() > 0.001)
            .unwrap();
        results.push(onset);
    }
    assert!(
        results[0] < 2400 && results[1] > 11000 && results[2] < 2400,
        "source attacks in frames {results:?}"
    );
}
#[test]
fn internal_drum_sequence_runs_only_in_its_section_clips() {
    use serde_json::Value;
    let mut a = app();
    let row = crate::app::add_plugin_channel(&mut a.state.project, ml_drums::NAME);
    let index = a.plugins.index_of(ml_drums::NAME).unwrap();
    a.plugins.create(row, index).unwrap();
    a.state.hosted_rows = vec![row];
    let blob = a.plugins.state(row).unwrap();
    let mut value: Value = serde_json::from_slice(if blob.starts_with(b"{") {
        &blob
    } else {
        &blob[8..]
    })
    .unwrap();
    let field = &mut value["fields"]["plugin-state"];
    let mut kit: Value = serde_json::from_str(field.as_str().unwrap()).unwrap();
    kit["kit"]["patterns"]["patterns"][0]["lanes"][1]["steps"][4]["enabled"] = true.into();
    *field = kit.to_string().into();
    let data = serde_json::to_vec(&value).unwrap();
    let mut bytes = (data.len() as u64).to_le_bytes().to_vec();
    bytes.extend(data);
    let prepared = a.plugins.prepare_preset(row, &bytes).unwrap();
    a.plugins.install_preset(row, prepared);
    open(&mut a, None, 7);
    command(&mut a, Hit::Mode(1));
    assert!(form(&a).cfg.sequence.is_some());
    command(&mut a, Hit::Player(1));
    command(&mut a, Hit::Player(2));
    finish_guide(&mut a);
    command(&mut a, Hit::Apply);
    assert!(a.state.dialogs.is_empty());
    let p = &a.state.project;
    let cfg = settings(p);
    assert_eq!(cfg.links.iter().filter(|l| l.role == BEAT).count(), 4);
    let file = output().join("ml-drums-sections.lmn");
    a.save_to(file.clone());
    assert!(render(&file, &output().join("ml-drums-sections.wav"), 1.) > 0.01);
    for clip in &mut a.state.project.arrangement_mut().unwrap().clips {
        clip.muted = true
    }
    let muted = output().join("ml-drums-muted.lmn");
    a.save_to(muted.clone());
    assert!(render(&muted, &output().join("ml-drums-muted.wav"), 1.) < 0.001);
}
#[test]
fn chart_edit_affects_one_section_and_hidden_tool_preserves_project() {
    let mut a = app();
    open(&mut a, None, 7);
    command(&mut a, Hit::Apply);
    let arr = a.state.project.arrangement_mut().unwrap();
    let cfg: Settings = serde_json::from_str(arr.timeline.arranger.as_deref().unwrap()).unwrap();
    arr.timeline.chords[1].symbol = "Ebmaj7".into();
    open(&mut a, None, 7);
    let f = form(&a);
    assert!(
        f.message.contains("Intro") && !f.message.contains("Chorus"),
        "{}",
        f.message
    );
    command(&mut a, Hit::Bar);
    command(&mut a, Hit::Lock);
    command(&mut a, Hit::Apply);
    assert!(a.state.dialogs.is_empty());
    let file = output().join("starter.lmn");
    a.save_to(file.clone());
    crate::settings_file::set_flag(VISIBLE, false);
    let mut b = app();
    b.open(file.clone());
    open(&mut b, None, 7);
    let hidden = b.state.dialogs.is_empty();
    let recalled = settings(&b.state.project);
    let peak = render(&file, &output().join("hidden-tool.wav"), 1.);
    crate::settings_file::set_flag(VISIBLE, true);
    assert!(hidden && peak > 0.001);
    assert_eq!(cfg.sections.len(), recalled.sections.len());
}

#[test]
fn style_meter_patterns_and_timebase() {
    let mut a = app();
    open(&mut a, None, 7);
    command(&mut a, Hit::Apply);
    a.state.project.set_ppq(192);
    open(&mut a, None, 7);
    let f = form(&a);
    assert_eq!(f.cfg.ppq, 192);
    assert_eq!(
        f.cfg.links[0].digest,
        fingerprint(a.state.project.pattern(f.cfg.links[0].number).unwrap())
    );
    command(&mut a, Hit::Close);
    let bar = a.state.project.bar_ticks();
    let mut marker = TimeMarker::new(bar, "3/4");
    marker.kind = TimeMarker::SIGNATURE;
    marker.numerator = 3;
    marker.denominator = 4;
    a.state
        .project
        .arrangement_mut()
        .unwrap()
        .markers
        .push(marker);
    let mut seen = std::collections::HashSet::new();
    for genre in 0..8 {
        let mut cfg = settings(&a.state.project);
        cfg.refresh_timebase(&a.state.project);
        cfg.genre = genre;
        let ticks = cfg.grid.lines(0, bar * 3, bar);
        assert_eq!(ticks[1], bar);
        assert_eq!(ticks[2] - ticks[1], 576);
        let chords = [
            Chord {
                tick: 0,
                symbol: "C".into(),
            },
            Chord {
                tick: bar,
                symbol: "Dm7".into(),
            },
        ];
        let p = music::Phrase {
            genre,
            grid: &cfg.grid,
            bar,
            start: 0,
            length: bar * 3,
            channel: 0,
            role: 0,
            chords: &chords,
            accents: &[],
            melody: &[],
            seed: 0,
            follow: 1,
            energy: 1,
        };
        let notes = p.notes();
        assert!(notes.iter().all(|n| n.position + n.length <= bar * 3));
        assert!(seen.insert(serde_json::to_string(&notes).unwrap()));
    }
}

#[test]
fn band_performances_follow_cues_and_export_pedal() {
    let mut unique = std::collections::BTreeSet::new();
    let auditions = std::env::var_os("ML_ARRANGER_AUDITIONS").is_some();
    for genre in 0..8 {
        let mut app = app();
        open(&mut app, None, 7);
        command(&mut app, Hit::Genre(genre));
        finish_guide(&mut app);
        for preset in 0..4 {
            let Some(Body::Arranger(f)) = app.state.dialogs.last_mut().map(|d| &mut d.body) else {
                panic!()
            };
            f.cfg.sound = [0; PLAYERS];
            for s in &mut f.cfg.sections {
                s.direction.performance = preset;
                s.bars = 2;
            }
            f.cfg.sections[0].direction.cues = vec![(0, 8, 2)];
            let draft = generation(&app, form(&app)).unwrap();
            let cfg = settings(&draft);
            let b = draft.bar_ticks();
            let mut phrase = vec![];
            for l in cfg.links.iter().filter(|l| l.section == 0) {
                let p = draft.pattern(l.number).unwrap();
                assert!(
                    p.notes
                        .iter()
                        .all(|n| n.position >= b || n.position + n.length <= b / 2)
                );
                phrase.push(p.notes.clone());
            }
            assert!(unique.insert(serde_json::to_string(&phrase).unwrap()));
            let ch = cfg.links.iter().find(|l| {
                l.role == 2
                    && draft
                        .pattern(l.number)
                        .is_some_and(|p| !p.controls.is_empty())
            });
            if let Some(l) = ch {
                let p = draft.pattern(l.number).unwrap();
                let midi =
                    crate::midi_file::pattern_file(&draft, l.number, p.notes[0].channel, 120.);
                assert!(
                    midi.tracks
                        .iter()
                        .flat_map(|t| &t.events)
                        .any(|e| matches!(e.kind, os_smf::Kind::Controller { number: 64, .. }))
                );
            }
            if auditions {
                let file = output().join(format!("band-{genre}-{preset}.lmn"));
                let original = std::mem::replace(&mut *app.state.project, draft);
                app.save_to(file.clone());
                *app.state.project = original;
                assert!(render(&file, &file.with_extension("wav"), 8.) > 0.005);
            }
        }
    }
}

#[test]
fn varying_one_player_preserves_other_takes_and_locks() {
    let mut a = app();
    open(&mut a, None, 7);
    command(&mut a, Hit::Genre(3));
    finish_guide(&mut a);
    let signatures = |a: &App| {
        let draft = generation(a, form(a)).unwrap();
        let cfg = settings(&draft);
        [0, 1, 2].map(|r| {
            let link = cfg
                .links
                .iter()
                .find(|l| l.role == r && l.section == 0)
                .unwrap();
            fingerprint(draft.pattern(link.number).unwrap())
        })
    };
    let original = signatures(&a);
    command(&mut a, Hit::Role(2));
    command(&mut a, Hit::Keep);
    command(&mut a, Hit::Variation(0));
    let next = signatures(&a);
    assert_eq!(original[1..], next[1..]);
    command(&mut a, Hit::Variation(1));
    let last = signatures(&a);
    assert_eq!(next[0], last[0]);
    assert_eq!(original[2], last[2]);
    let mut draft = generation(&a, form(&a)).unwrap();
    let link = settings(&draft)
        .links
        .into_iter()
        .find(|l| l.section == 0 && l.role == 2)
        .unwrap();
    let order = (0..draft.channels.len()).rev().collect::<Vec<_>>();
    draft.reorder_channels(&order);
    let pattern = draft.pattern(link.number).unwrap();
    let piano = pattern.notes[0].channel;
    assert!(
        pattern
            .controls
            .iter()
            .any(|c| c.param() == os_model::ControlPoint::SUSTAIN)
    );
    assert!(pattern.controls.iter().all(|c| c.channel() == piano));
}

#[test]
fn quick_add_preserves_band_and_clip_reopens_its_section() {
    let mut a = app();
    let guide = Clip::new(
        0,
        a.state.project.bar_ticks() * 8,
        0,
        ClipSource::Pattern(a.state.project.patterns[0].number),
    );
    a.state.project.patterns[0].notes = vec![Note::step(0, 20), Note::step(0, 209)];
    pl::arr_mut(&mut a.state).clips.push(guide.clone());
    open(&mut a, Some(0), 1);
    finish_guide(&mut a);
    tick(&mut a);
    let drum = settings(&a.state.project);
    assert_eq!(drum.mask, 1);
    assert_eq!(form(&a).strength(), 0);
    assert!(form(&a).updating && form(&a).workspace);
    let original = a
        .state
        .project
        .pattern(drum.links[0].number)
        .unwrap()
        .clone();
    let bar = a.state.project.bar_ticks();
    for beginning in (0..4).map(|i| i * bar) {
        assert!(
            original
                .notes
                .iter()
                .any(|n| n.key == 36 && (beginning..beginning + bar).contains(&n.position))
        );
    }
    assert_eq!(form(&a).cfg.player_guide(0), Some(0));
    command(&mut a, Hit::Role(2));
    assert_eq!(form(&a).cfg.mask, 1);
    command(&mut a, Hit::Close);
    open(&mut a, Some(0), 2);
    finish_guide(&mut a);
    tick(&mut a);
    assert_eq!(form(&a).edit_role, 1);
    let band = settings(&a.state.project);
    assert_eq!(band.mask, 3);
    assert_eq!(
        fingerprint(&original),
        fingerprint(a.state.project.pattern(original.number).unwrap())
    );
    command(&mut a, Hit::Close);
    let link = band
        .links
        .iter()
        .find(|l| l.role == 1 && l.section == 1)
        .unwrap();
    let i = pl::clips(&a.state)
        .iter()
        .position(|c| c.source == ClipSource::Pattern(link.number))
        .unwrap();
    pl::run(&mut a, pl::Cmd::EditArranger(i));
    assert_eq!((form(&a).edit_role, form(&a).section), (1, 1));
    command(&mut a, Hit::Close);
    history::undo(&mut a.state).unwrap();
    assert_eq!(settings(&a.state.project).mask, 1);
    history::undo(&mut a.state).unwrap();
    assert_eq!(pl::clips(&a.state), [guide]);
}

#[test]
fn song_forms_solo_players_and_grid_edits_survive_reopen() {
    for role in 0..3 {
        let mut a = app();
        open(&mut a, None, 7);
        assert_eq!(
            form(&a)
                .cfg
                .sections
                .iter()
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>(),
            ["Intro", "Verse", "Chorus", "Verse", "Chorus", "Outro"]
        );
        if role > 0 {
            command(&mut a, Hit::SongForm);
        }
        for other in 0..3 {
            if other != role {
                command(&mut a, Hit::Player(other));
            }
        }
        command(&mut a, Hit::Role(role));
        command(&mut a, Hit::PickSection(1));
        let key = [38, 40, 64][role];
        command(&mut a, Hit::GridCell(0, 5, key, true));
        command(&mut a, Hit::Strength(65));
        command(&mut a, Hit::Apply);
        assert!(a.state.dialogs.is_empty());
        let cfg = settings(&a.state.project);
        assert_eq!(cfg.mask, 1 << role);
        assert_eq!(cfg.sections[1].direction.strength[role], 65);
        assert_eq!(cfg.links.len(), 6);
        let link = cfg.links.iter().find(|l| l.section == 1).unwrap();
        let tick = a.state.project.bar_ticks() * 5 / 16;
        assert!(
            a.state
                .project
                .pattern(link.number)
                .unwrap()
                .notes
                .iter()
                .any(|n| n.key == key && n.position == tick)
        );
        let path = output().join(format!("workspace-{role}.lmn"));
        a.save_to(path.clone());
        let mut b = app();
        b.open(path.clone());
        open(&mut b, None, 7);
        assert_eq!((form(&b).edit_role, form(&b).section), (role, 1));
        assert!(render(&path, &path.with_extension("wav"), 2.) > 0.001);
    }
}

#[test]
fn player_destinations_roundtrip_one_performance_and_protect_playlist_edits() {
    let mut a = app();
    open(&mut a, None, 7);
    command(&mut a, Hit::Player(1));
    command(&mut a, Hit::Player(2));
    command(&mut a, Hit::Apply);
    let cfg = settings(&a.state.project);
    let patterns = cfg.links.iter().map(|l| l.number).collect::<Vec<_>>();
    let root = output();
    let both = root.join("destination-both.lmn");
    a.save_to(both.clone());
    let midi = crate::midi_file::project_file(&a.state.project, true, 1, 120.);
    let linked_notes = os_smf::write(&midi);
    let both_wave = both.with_extension("wav");
    assert!(render(&both, &both_wave, 2.) > 0.001);
    open(&mut a, None, 7);
    command(&mut a, Hit::Select(Picker::Output, 1));
    command(&mut a, Hit::Apply);
    assert!(pl::clips(&a.state).is_empty());
    assert_eq!(
        a.state
            .project
            .arrangement()
            .unwrap()
            .timeline
            .arranger_clips
            .len(),
        patterns.len()
    );
    history::undo(&mut a.state).unwrap();
    assert_eq!(pl::clips(&a.state).len(), patterns.len());
    history::redo(&mut a.state).unwrap();
    let internal = root.join("destination-internal.lmn");
    a.save_to(internal.clone());
    let mut b = app();
    b.open(internal.clone());
    let arr = b.state.project.arrangement().unwrap();
    assert!(arr.clips.is_empty() && arr.timeline.arranger_clips.len() == patterns.len());
    assert_eq!(
        linked_notes,
        os_smf::write(&crate::midi_file::project_file(
            &b.state.project,
            true,
            1,
            120.
        ))
    );
    let hidden_wave = internal.with_extension("wav");
    assert!(render(&internal, &hidden_wave, 2.) > 0.001);
    let (both_wave, hidden_wave) = (std::fs::read(&both_wave).unwrap(), std::fs::read(hidden_wave).unwrap());
    let differ = both_wave.iter().zip(&hidden_wave).position(|(a, b)| a != b);
    assert_eq!((both_wave.len(), differ), (hidden_wave.len(), None), "one performance, whichever way it goes to the Playlist");
    open(&mut b, None, 7);
    command(&mut b, Hit::Select(Picker::Output, 0));
    command(&mut b, Hit::Apply);
    let pat = b
        .state
        .project
        .patterns
        .iter_mut()
        .find(|p| p.number == patterns[0])
        .unwrap();
    pat.notes[0].velocity = 17;
    let original = pat.notes[0];
    open(&mut b, None, 7);
    command(&mut b, Hit::Select(Picker::Brush, 1));
    command(&mut b, Hit::GridCell(0, 7, 37, true));
    command(&mut b, Hit::Apply);
    let pat = b.state.project.pattern(patterns[0]).unwrap();
    assert!(pat.notes.contains(&original));
    assert!(pat.notes.iter().any(|n| n.key == 37 && n.velocity == 48));
    open(&mut b, None, 7);
    command(&mut b, Hit::Select(Picker::Output, 2));
    command(&mut b, Hit::Apply);
    assert!(settings(&b.state.project).links.is_empty());
    assert_eq!(pl::clips(&b.state).len(), patterns.len());
    assert!(
        b.state
            .project
            .arrangement()
            .unwrap()
            .timeline
            .arranger_clips
            .is_empty()
    );
}
#[test]
fn five_players_reopen_with_mixed_destinations_and_rack_instrument() {
    let mut a = app();
    let rack = a.state.project.channels[0].index;
    open(&mut a, None, 7);
    for role in [3, 4] {
        command(&mut a, Hit::Player(role));
    }
    command(&mut a, Hit::Role(3));
    command(
        &mut a,
        Hit::Select(Picker::Instrument, SOUNDS[3].len() + rack as usize),
    );
    command(&mut a, Hit::Select(Picker::Output, 1));
    command(&mut a, Hit::Role(4));
    command(&mut a, Hit::Select(Picker::Technique, 2));
    command(&mut a, Hit::Apply);
    let cfg = settings(&a.state.project);
    assert_eq!(cfg.mask, 31);
    let arr = a.state.project.arrangement().unwrap();
    assert_eq!(arr.timeline.arranger_clips.len(), 6);
    assert_eq!(arr.clips.len(), 24);
    let material = |role| {
        a.state
            .project
            .pattern(
                cfg.links
                    .iter()
                    .find(|l| l.role == role && l.section == 1)
                    .unwrap()
                    .number,
            )
            .unwrap()
    };
    assert!(material(3).notes.iter().all(|n| n.channel == rack));
    assert!(material(4).notes.iter().all(|n| (40..=76).contains(&n.key)));
    assert!(!material(4).notes.is_empty());
    assert!(material(4).controls.is_empty());
    assert!(
        material(4)
            .notes
            .windows(2)
            .any(|n| n[0].position != n[1].position)
    );
    let song = output().join("five-players.lmn");
    a.save_to(song.clone());
    let mut b = app();
    b.open(song.clone());
    open(&mut b, None, 7);
    assert_eq!(form(&b).edit_role, 4);
    assert_eq!(form(&b).cfg.external[3], Some(rack));
    assert_eq!(form(&b).cfg.output[3], Destination::Internal);
    command(&mut b, Hit::Role(3));
    command(&mut b, Hit::Sound(3));
    assert_eq!(form(&b).cfg.external[3], None);
    assert!(render(&song, &song.with_extension("wav"), 4.) > 0.001);
    for role in [3, 4] {
        let mut solo = app();
        open(&mut solo, None, 7);
        for r in [0, 1, 2, role] {
            command(&mut solo, Hit::Player(r));
        }
        command(&mut solo, Hit::Role(role));
        command(&mut solo, Hit::Apply);
        let file = output().join(format!("workspace-{role}.lmn"));
        solo.save_to(file.clone());
        assert!(render(&file, &file.with_extension("wav"), 2.) > 0.001);
    }
}

#[test]
#[ignore = "requires an installed third-party VST3 synth and an isolated test profile"]
fn installed_vst3_rack_instrument_plays_internal_arrangement() {
    use crate::plugin_db::{Cache, Found, Mode, sweep};
    let path =
        PathBuf::from(std::env::var_os("ML_ARRANGER_TEST_VST3").expect("test instrument path"));
    let cache = sweep(
        &[Found {
            path: path.clone(),
            format: os_host::Format::Vst3,
        }],
        &Cache::default(),
        Mode::All,
        false,
        1,
        &crate::plugin_scan::scan_here,
        &|_, _, _| {},
    );
    let mut a = app();
    a.plugins.merge(&cache);
    let i = a
        .plugins
        .available
        .iter()
        .position(|v| v.desc.path == path)
        .expect("external instrument descriptor");
    let name = a.plugins.available[i].desc.name.clone();
    let row = crate::app::add_plugin_channel(&mut a.state.project, &name);
    let channel = a.state.project.channels[row].index;
    a.plugins.create(row, i).unwrap();
    a.state.hosted_rows.push(row);
    {
        let session = &mut a.state.session;
        crate::project_plugins::store_hosted(&mut session.project, &session.plugins).unwrap();
    }
    open(&mut a, None, 7);
    for r in [0, 1, 2, 3] {
        command(&mut a, Hit::Player(r));
    }
    command(&mut a, Hit::Role(3));
    command(
        &mut a,
        Hit::Select(Picker::Instrument, SOUNDS[3].len() + channel as usize),
    );
    command(&mut a, Hit::Select(Picker::Output, 1));
    command(&mut a, Hit::Preview);
    assert!(form(&a).draft.is_some());
    command(&mut a, Hit::Apply);
    let f = output().join("external-synth.lmn");
    a.save_to(f.clone());
    drop(a);
    let wav = f.with_extension("wav");
    // Test builds intentionally ignore the user plugin database. Reopen with the installed
    // binary and a private one-plugin profile so this also exercises production discovery.
    let profile = output().join("external-host-profile");
    std::fs::create_dir_all(&profile).unwrap();
    std::fs::write(
        profile.join("plugin_cache.json"),
        serde_json::to_vec(&cache).unwrap(),
    )
    .unwrap();
    let cli = std::env::var_os("ML_ARRANGER_TEST_APP").expect("production ML Studio binary");
    let result = std::process::Command::new(cli)
        .arg("--render")
        .arg(f)
        .arg(&wav)
        .args(["--seconds", "2", "--rate", "48000"])
        .env("OPENSTUDIO_USER_DIR", &profile)
        .env("GRIDLINE_CONFIG_HOME", &profile)
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&result.stderr);
    assert!(result.status.success(), "{log}");
    assert!(log.lines().any(|line| line.contains(&format!("-> {name}")) && line.to_lowercase().contains("vst")), "{log}");
    let data = std::fs::read(wav).unwrap();
    let start = data.windows(4).position(|s| s == b"data").unwrap() + 8;
    let peak = data[start..]
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes(c.try_into().unwrap()).abs())
        .fold(0., f32::max);
    assert!(peak > 0.001 && peak.is_finite(), "{name} peak {peak}");
}

#[test]
fn rhythm_library_plays_from_empty_playlist_and_reopens() {
    let lib = performance::rhythm_library();
    let originals = performance::original_grooves();
    assert_eq!(lib.len(), 1230 + originals.len());
    assert!(originals.iter().all(|groove| lib.iter().any(|g| g.id == groove.id)));
    assert_eq!(lib.iter().map(|g| &g.id).collect::<std::collections::HashSet<_>>().len(), lib.len());
    assert_eq!(lib.iter().filter(|g| g.is_fill).count(),687);
    let mut a = app();
    open(&mut a, None, 7);
    command(&mut a,Hit::PackLater);
    assert!(!sound_setup::first_open());
    command(&mut a,Hit::Select(Picker::Ghosts,1));
    if let Some(Body::Arranger(f)) = a.state.dialogs.last_mut().map(|d| &mut d.body) {
        f.cfg.mask = 1;
        f.cfg.sections.truncate(4);
    }
    command(&mut a,Hit::Apply);
    let cfg = settings(&a.state.project);
    let bar = a.state.project.bar_ticks();
    let link = cfg.links.iter().find(|l| l.role==0 && l.section==0).unwrap();
    let notes = &a.state.project.pattern(link.number).unwrap().notes;
    for i in 0..4 {
        let hits:Vec<_> = notes.iter().filter(|n| n.position/bar==i).collect();
        assert!(hits.iter().any(|n| n.key==36));
        for beat in [1,3] {
            assert!(hits.iter().any(|n| n.key==38 && n.velocity>=64 &&
                (n.position%bar).abs_diff(bar*beat/4)<bar/12), "bar {i} beat {beat}");
        }
        assert!(hits.iter().any(|n| matches!(n.key,42|46|49|51)));
    }
    let file=output().join("four-section-drummer.lmn");
    a.save_to(file.clone());
    let mut reopened=app();
    reopened.open(file.clone());
    assert_eq!(settings(&reopened.state.project).sections[0].direction.rhythm_id,cfg.sections[0].direction.rhythm_id);
    assert!(render(&file,&file.with_extension("wav"),32.)>0.01);
    open(&mut reopened, None, 7);
    let fill=lib.iter().position(|g|g.id=="starter/folk-fill-accent.mid").unwrap();
    command(&mut reopened,Hit::Select(Picker::LibraryClips(true,0),fill));
    command(&mut reopened,Hit::Stop);
    command(&mut reopened,Hit::Apply);
    assert_eq!(settings(&reopened.state.project).sections[0].direction.fill_id.as_deref(),Some("starter/folk-fill-accent.mid"));
}

#[test]
fn arranger_selects_and_reopens_the_installed_shared_versilian_patch() {
    let Some(root) = std::env::var_os("ML_PURE_LIBRARY_DIR") else { return; };
    let id = "ml-arranger:studio-versilian-solo-violin-sustain-v1";
    let pack = packs::PACKS.iter().position(|p| p.id == id).unwrap();
    let sample = &packs::PACKS[pack];
    assert!(sample.installed() && sample.path().starts_with(PathBuf::from(root)));
    let role = 2;
    let slot = (0..SOUNDS[role].len()).find(|&i| music::pack_for(role, i) == Some(pack)).unwrap();
    let mut a = app();
    open(&mut a, None, 7);
    if form(&a).welcome { command(&mut a, Hit::PackLater); }
    command(&mut a, Hit::Role(role));
    command(&mut a, Hit::Select(Picker::Instrument, slot));
    assert_eq!(form(&a).cfg.sound[role], slot);
    command(&mut a, Hit::Apply);
    let path = output().join("shared-strings.lmn");
    a.save_to(path.clone());
    let mut reopened = app();
    reopened.open(path);
    assert_eq!(settings(&reopened.state.project).sound[role], slot);
    assert!(missing_pack(&reopened.state.project).is_none());
    let cello = (0..SOUNDS[role].len()).find(|&i| SOUNDS[role][i].1 == "Cello Section Pizzicato").unwrap();
    open(&mut reopened, None, 7);
    command(&mut reopened, Hit::Role(role));
    command(&mut reopened, Hit::Select(Picker::Instrument, cello));
    command(&mut reopened, Hit::Apply);
    let saved = settings(&reopened.state.project);
    let notes: Vec<_> = saved.links.iter().filter(|link| link.role == role)
        .flat_map(|link| &reopened.state.project.pattern(link.number).unwrap().notes).collect();
    assert!(!notes.is_empty());
    assert!(notes.iter().all(|note| (34..=53).contains(&note.key)));
}

// Run against an isolated managed library with one core archive and two optional
// archives missing. Each button drives the same background HTTPS installer as the UI.
#[test]
#[ignore]
fn hosted_library_first_open_and_restore() {
    let core = sound_setup::pending(true);
    let all = sound_setup::pending(false);
    assert_eq!(core.len(),1);
    assert_eq!(all.len(),3);
    let wait = |ids: &[usize]| {
        let limit = std::time::Instant::now()+std::time::Duration::from_secs(240);
        for &i in ids {
            while !packs::PACKS[i].installed() {
                let status = packs::status(i);
                assert!(!status.starts_with("Retry") && std::time::Instant::now()<limit,"{status}");
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
    };
    let mut a = app();
    open(&mut a, None, 7);
    assert!(form(&a).welcome);
    command(&mut a,Hit::PackCore);
    assert!(!form(&a).welcome);
    wait(&core);
    command(&mut a,Hit::SoundsPage);
    let other=sound_setup::pending(false);
    let selected=other[0];
    command(&mut a,Hit::PackCheck(selected));
    command(&mut a,Hit::PackInstall);
    wait(&[selected]);
    command(&mut a,Hit::PackAll);
    assert_eq!(form(&a).checked,vec![other[1]]);
    command(&mut a,Hit::PackInstall);
    wait(&other);
    command(&mut a,Hit::Home);
    let pack=core[0];
    let role=music::pack_role(packs::PACKS[pack].role);
    let slot=(0..SOUNDS[role].len()).find(|&i| music::pack_for(role,i)==Some(pack)).unwrap();
    command(&mut a,Hit::Role(role));
    command(&mut a,Hit::Select(Picker::Instrument,slot));
    command(&mut a,Hit::Apply);
    let path=output().join("hosted-library.lmn");
    a.save_to(path.clone());
    let mut b=app(); b.open(path.clone());
    assert_eq!(settings(&b.state.project).sound[role],slot);
    assert!(missing_pack(&b.state.project).is_none());
    assert!(render(&path,&path.with_extension("wav"),3.)>0.001);
}

#[test]
#[ignore]
fn choose_packs_from_clean_profile_and_replace_guitar() {
    let mut a = app();
    open(&mut a, None, 7);
    assert!(form(&a).welcome);
    command(&mut a,Hit::SoundsPage);
    assert!(form(&a).packs_page && !form(&a).welcome);
    let i = packs::PACKS.iter().position(|p| p.id=="ml-arranger:studio-meta-nylon-string-v1").unwrap();
    assert!(!packs::PACKS[i].installed());
    let sound = (0..SOUNDS[4].len()).find(|&slot| music::pack_for(4,slot)==Some(i)).unwrap();
    let mut missing = a.state.project.clone();
    missing.channels.push(program_channel(&a,4,sound,80,1).unwrap());
    assert_eq!(missing_pack(&missing),Some("Meta Nylon String"));
    command(&mut a,Hit::PackCheck(packs::archive_index(i)));
    command(&mut a,Hit::PackInstall);
    let limit=std::time::Instant::now()+std::time::Duration::from_secs(180);
    while !packs::PACKS[i].installed() {
        let status=packs::status(i);
        assert!(!status.starts_with("Retry") && std::time::Instant::now()<limit,"{status}");
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert!(missing_pack(&missing).is_none());
    command(&mut a,Hit::Home);
    command(&mut a,Hit::Role(4));
    if form(&a).cfg.mask & 16 == 0 { command(&mut a,Hit::Player(4)); }
    command(&mut a,Hit::Apply);
    let old=settings(&a.state.project);
    let old_link=old.links.iter().find(|l| l.role==4).unwrap();
    let old_note=a.state.project.pattern(old_link.number).unwrap().notes[0];
    let old_route=a.state.project.channel(old_note.channel).unwrap().mixer_track;
    open(&mut a, None, 7);
    assert!(!form(&a).welcome);
    command(&mut a,Hit::Role(4));
    command(&mut a,Hit::Select(Picker::Instrument,sound));
    command(&mut a,Hit::Select(Picker::Technique,2));
    command(&mut a,Hit::Apply);
    let path=output().join("hosted-picked-guitar.lmn");
    a.save_to(path.clone());
    let mut b=app(); b.open(path.clone());
    let cfg=settings(&b.state.project);
    assert_eq!(cfg.sound[4],sound);
    let link=cfg.links.iter().find(|l| l.role==4).unwrap();
    let pattern=b.state.project.pattern(link.number).unwrap();
    assert!(pattern.notes.windows(2).any(|pair|pair[0].position<pair[1].position && pair[0].key!=pair[1].key));
    assert_eq!(b.state.project.channel(pattern.notes[0].channel).unwrap().mixer_track,old_route);
    assert!(render(&path,&path.with_extension("wav"),3.)>0.001);
    history::undo(&mut a.state).unwrap();
    assert_eq!(settings(&a.state.project).sound[4],old.sound[4]);
    history::redo(&mut a.state).unwrap();
    assert_eq!(settings(&a.state.project).sound[4],sound);
}

#[test]
fn section_workspace_scope_and_empty_song_roundtrip() {
    let mut a = app();
    open(&mut a, None, 7);
    command(&mut a, Hit::PackLater);
    command(&mut a, Hit::ZoomSong(1));
    command(&mut a, Hit::ScrollSong(1));
    command(&mut a, Hit::Page(true));
    command(&mut a, Hit::PickSection(3));
    command(&mut a, Hit::Locate(3, 1));
    command(&mut a, Hit::Home);
    assert_eq!((form(&a).section, form(&a).bar_index), (3, 1));
    let f = form(&a);
    let before = f.cfg.ranges(f.bar);
    assert!(f.cfg.display_ranges(f.bar, Some((3, 7)))[3].1 > before[3].1);
    assert_eq!(f.cfg.sections[3].bars, 4);
    let mut fitted = f.cfg.clone();
    fitted.mode = 0;
    fitted.length = 12 * f.bar;
    assert_eq!(fitted.bar_counts(f.bar), vec![2; 6]);
    let stretched = fitted.display_ranges(f.bar, Some((1, 4)));
    assert_eq!(stretched[1].1 - stretched[1].0, 4 * f.bar);
    assert_eq!(stretched.last().unwrap().1 - fitted.start, 14 * f.bar);
    command(&mut a, Hit::SectionMenu(3));
    assert_eq!(form(&a).picker, Some(Picker::SongEdit));
    command(&mut a, Hit::SetBars(7));
    command(&mut a, Hit::AddSection);
    command(&mut a, Hit::MoveTo(1));
    command(&mut a, Hit::Genre(3));
    assert_eq!(form(&a).cfg.sections[1].name, "New section");
    let pick = Picker::Presets(false, 2);
    command(&mut a, Hit::AskPhrase(pick, 9));
    assert_eq!(form(&a).picker, Some(Picker::Scope(false)));
    command(&mut a, Hit::Menu(None));
    assert!(form(&a).cfg.sections[1].direction.groove_genres[0].is_none());
    command(&mut a, Hit::AskPhrase(pick, 9));
    command(&mut a, Hit::ApplyPhrase(0));
    assert_eq!(form(&a).cfg.sections[1].direction.groove_genres[0], Some(2));
    assert!(form(&a).cfg.sections[0].direction.groove_genres[0].is_none());
    command(&mut a, Hit::Role(1));
    command(&mut a, Hit::AskPhrase(Picker::Presets(false, 3), 5));
    command(&mut a, Hit::ApplyPhrase(1));
    assert!(
        form(&a)
            .cfg
            .sections
            .iter()
            .all(|s| s.direction.groove(1) == 5)
    );
    command(&mut a, Hit::Role(0));
    let fill = performance::rhythm_library()
        .iter()
        .position(|p| p.id == "starter/funk-fill-accent.mid")
        .unwrap();
    command(&mut a, Hit::AskPhrase(Picker::LibraryClips(true, 0), fill));
    command(&mut a, Hit::ApplyPhrase(0));
    assert!(form(&a).cfg.sections[0].direction.fill_id.is_none());
    command(&mut a, Hit::Apply);
    let file = output().join("section-workspace.lmn");
    a.save_to(file.clone());
    let mut reopened = app();
    reopened.open(file.clone());
    assert!(render(&file, &file.with_extension("wav"), 3.) > 0.001);
    assert_eq!(
        settings(&reopened.state.project).sections[1]
            .direction
            .fill_id
            .as_deref(),
        Some("starter/funk-fill-accent.mid")
    );
    open(&mut reopened, None, 7);
    let count = form(&reopened).cfg.sections.len();
    for _ in 0..count {
        command(&mut reopened, Hit::RemoveSection);
    }
    assert!(form(&reopened).cfg.no_parts);
    command(&mut reopened, Hit::Apply);
    assert!(settings(&reopened.state.project).no_parts);
    assert!(settings(&reopened.state.project).links.is_empty());
    history::undo(&mut reopened.state).unwrap();
    assert_eq!(settings(&reopened.state.project).sections.len(), count);
    history::redo(&mut reopened.state).unwrap();
    open(&mut reopened, None, 7);
    command(&mut reopened, Hit::AddSection);
    assert!(!form(&reopened).cfg.no_parts);
    assert_eq!(form(&reopened).cfg.sections.len(), 1);
    command(&mut reopened, Hit::AskPhrase(Picker::Presets(false, 3), 12));
    command(&mut reopened, Hit::ApplyPhrase(2));
    assert_eq!(
        form(&reopened).cfg.sections[0].direction.groove_genres[..3],
        [Some(3); 3]
    );
    assert_eq!(form(&reopened).cfg.sections[0].direction.groove(1), 4);
    command(&mut reopened, Hit::Apply);
    let funk = output().join("funk-octave-conversation.lmn");
    reopened.save_to(funk.clone());
    assert!(render(&funk, &funk.with_extension("wav"), 8.) > 0.001);
    for genre in 0..GENRES.len() {
        for variant in 0..2 {
            let drummer = performance::groove_at(genre, 12 + variant);
            assert_eq!(
                drummer.name,
                performance::player_preset(genre, 1, 4 + variant).name
            );
            assert!(drummer.hits().iter().any(|e| e[1] == 36 && e[0] >= 1152));
        }
        assert_ne!(
            performance::player_preset(genre, 1, 4).name,
            performance::player_preset(genre, 1, 5).name
        );
    }
}

#[test]
fn locked_chords_follow_section_edits_through_apply_and_reopen() {
    let mut a = app();
    open(&mut a, None, 7);
    command(&mut a, Hit::PackLater);
    let bar = form(&a).bar;
    let user_chord = Chord { tick: 40 * bar, symbol: "F#m7".into() };
    pl::arr_mut(&mut a.state).timeline.chords.push(user_chord.clone());
    command(&mut a, Hit::Locate(1, 1));
    command(&mut a, Hit::ChordRoot);
    let chord = form(&a).cfg.locked[0].1.clone();
    assert_eq!(form(&a).cfg.locked, vec![(5 * bar, chord.clone())]);
    command(&mut a, Hit::Apply);
    open(&mut a, None, 7);
    command(&mut a, Hit::PickSection(1));
    command(&mut a, Hit::MoveTo(0));
    assert_eq!(form(&a).cfg.locked, vec![(bar, chord.clone())]);
    command(&mut a, Hit::Duplicate);
    assert_eq!(form(&a).cfg.locked, vec![(bar, chord.clone()), (5 * bar, chord.clone())]);
    command(&mut a, Hit::SetBars(1));
    assert_eq!(form(&a).cfg.locked, vec![(bar, chord.clone())]);
    command(&mut a, Hit::PickSection(0));
    command(&mut a, Hit::AddSection);
    command(&mut a, Hit::MoveTo(0));
    assert_eq!(form(&a).cfg.locked, vec![(5 * bar, chord.clone())]);
    command(&mut a, Hit::RemoveSection);
    assert_eq!(form(&a).cfg.locked, vec![(bar, chord.clone())]);
    command(&mut a, Hit::Apply);
    let file = output().join("arranger-locked-chords.lmn");
    a.save_to(file.clone());
    let mut b = app();
    b.open(file.clone());
    assert_eq!(settings(&b.state.project).locked, vec![(bar, chord.clone())]);
    let chart = &b.state.project.arrangement().unwrap().timeline.chords;
    assert!(chart.contains(&Chord { tick: bar, symbol: chord.clone() }));
    assert!(chart.contains(&user_chord));
    assert!(render(&file, &file.with_extension("wav"), 4.) > 0.001);
    history::undo(&mut a.state).unwrap();
    assert_eq!(settings(&a.state.project).locked, vec![(5 * bar, chord.clone())]);
    history::redo(&mut a.state).unwrap();
    assert_eq!(settings(&a.state.project).locked, vec![(bar, chord)]);
}

#[test]
fn rhythm_search_and_preview_from_bar_use_workspace_controls() {
    use crate::dialog::DHit;
    use winit::keyboard::{Key, NamedKey};

    let mut a = app();
    open(&mut a, None, 7);
    command(&mut a, Hit::PackLater);
    let mut surface = os_ui::Canvas::new(1000, 750, 1.0).unwrap();
    let click = |a: &mut App, surface: &mut os_ui::Canvas, target: Hit| {
        a.paint(surface, None);
        let rect = a.hits.iter().rev()
            .find(|h| h.action == Action::Dlg(DHit::Arranger(target)))
            .unwrap_or_else(|| panic!("Missing control {target:?}"))
            .rect;
        a.mouse_move(rect.cx(), rect.cy());
        a.mouse_down();
        a.mouse_up();
    };
    click(&mut a, &mut surface, Hit::Menu(Some(Picker::Groove)));
    click(&mut a, &mut surface, Hit::Menu(Some(Picker::RhythmFamilies(false))));
    click(&mut a, &mut surface, Hit::Menu(Some(Picker::LibrarySearch(false))));
    a.dialog_key(&Key::Character("FuNk 4/4 programmed".into()), false, false);
    a.paint(&mut surface, None);
    let result = a.hits.iter().find_map(|h| match h.action {
        Action::Dlg(DHit::Arranger(Hit::AskPhrase(Picker::LibrarySearch(false), i))) => Some(i),
        _ => None,
    }).unwrap();
    let rhythm = &performance::rhythm_library()[result];
    assert_eq!(rhythm.family, "funk");
    assert!(rhythm.id.starts_with("starter/") && !rhythm.is_fill);
    click(&mut a, &mut surface, Hit::AskPhrase(Picker::LibrarySearch(false), result));
    click(&mut a, &mut surface, Hit::ApplyPhrase(0));
    assert_eq!(form(&a).cfg.sections[0].direction.rhythm_id.as_deref(), Some(rhythm.id.as_str()));
    assert_ne!(form(&a).cfg.sections[1].direction.rhythm_id.as_deref(), Some(rhythm.id.as_str()));
    command(&mut a, Hit::Stop);
    command(&mut a, Hit::Locate(2, 1));
    let selected = form(&a).cfg.bar_cursor(2, 1, form(&a).bar);
    click(&mut a, &mut surface, Hit::Menu(Some(Picker::Options)));
    click(&mut a, &mut surface, Hit::PreviewBar);
    assert_eq!(form(&a).preview_from, Some(selected));
    click(&mut a, &mut surface, Hit::Stop);
    assert!(form(&a).preview_from.is_none());
    a.shift = true;
    a.dialog_key(&Key::Named(NamedKey::Enter), false, false);
    a.shift = false;
    assert_eq!(form(&a).preview_from, Some(selected));
    click(&mut a, &mut surface, Hit::Stop);
    a.dialog_key(&Key::Named(NamedKey::Enter), false, false);
    assert_eq!(form(&a).preview_from, Some(form(&a).cfg.start));
    click(&mut a, &mut surface, Hit::Stop);
    assert!(a.state.project.arrangement().unwrap().timeline.arranger.is_none());
}

#[test]
fn section_strip_pointer_feedback_and_popup_targets() {
    use crate::dialog::DHit;
    let mut a = app();
    open(&mut a, None, 7);
    command(&mut a, Hit::PackLater);
    let mut surface = os_ui::Canvas::new(1440, 900, 1.0).unwrap();
    a.paint(&mut surface, None);
    let hit = |a: &App, target: Hit| {
        a.hits
            .iter()
            .rev()
            .find(|h| h.action == Action::Dlg(DHit::Arranger(target)))
            .unwrap_or_else(|| panic!("Missing control {target:?}"))
            .rect
    };
    let (edge, unit) = a
        .hits
        .iter()
        .find_map(|h| match h.action {
            Action::Dlg(DHit::Arranger(Hit::Resize(0, unit))) => Some((h.rect, unit)),
            _ => None,
        })
        .unwrap();
    let before = hit(&a, Hit::PickSection(0));
    a.mouse_move(edge.cx(), edge.cy());
    a.mouse_down();
    a.mouse_move(edge.cx() + 2.0 * f32::from(unit), edge.cy());
    a.paint(&mut surface, None);
    assert_eq!(form(&a).resize_preview, Some((0, 6)));
    assert!(hit(&a, Hit::PickSection(0)).w > before.w);
    assert_eq!(form(&a).cfg.sections[0].bars, 4);
    a.mouse_up();
    assert_eq!(form(&a).cfg.sections[0].bars, 6);
    assert!(form(&a).resize_preview.is_none());
    a.paint(&mut surface, None);
    let verse = hit(&a, Hit::PickSection(1));
    a.mouse_move(verse.cx(), verse.cy());
    a.mouse_down_right();
    a.paint(&mut surface, None);
    assert_eq!(form(&a).section, 1);
    let add = hit(&a, Hit::AddSection);
    a.mouse_move(add.cx(), add.cy());
    a.mouse_down();
    a.mouse_up();
    assert_eq!(form(&a).cfg.sections[2].name, "New section");
    command(&mut a, Hit::Menu(Some(Picker::Groove)));
    a.paint(&mut surface, None);
    let funk = hit(&a, Hit::Menu(Some(Picker::Presets(false, 3))));
    a.mouse_move(funk.cx(), funk.cy());
    a.mouse_down();
    a.mouse_up();
    a.paint(&mut surface, None);
    let choice = hit(&a, Hit::AskPhrase(Picker::Presets(false, 3), 0));
    a.mouse_move(choice.cx(), choice.cy());
    a.mouse_down();
    a.mouse_up();
    a.paint(&mut surface, None);
    assert!(hit(&a, Hit::ApplyPhrase(0)).w > 0.);
    assert!(hit(&a, Hit::ApplyPhrase(1)).w > 0.);
    assert!(hit(&a, Hit::ApplyPhrase(2)).w > 0.);
}

#[test]
fn independent_players_commit_midi_and_reopen_without_changing_other_players() {
    let mut a = app();
    a.act(Action::PlArranger);
    assert!(form(&a).independent);
    assert_eq!((form(&a).edit_role, form(&a).cfg.mask), (0, 1));
    let (drums, _) = midi::choices(0, "4/4 verse").next().unwrap();
    command(&mut a, Hit::LoadMidi(drums));
    assert!(form(&a).cfg.sections[0].midi_phrase.is_some());
    command(&mut a, Hit::Duplicate);
    assert!(form(&a).cfg.sections[1].held[0].is_some());
    command(&mut a, Hit::Role(1));
    assert_eq!((form(&a).edit_role, form(&a).cfg.mask), (1, 2));
    assert_eq!(form(&a).cfg.sections.len(), 1);
    let (bass, _) = midi::choices(1, "4/4").next().unwrap();
    command(&mut a, Hit::LoadMidi(bass));
    command(&mut a, Hit::Role(0));
    assert_eq!(form(&a).cfg.sections.len(), 2);
    command(&mut a, Hit::Apply);
    assert_eq!(a.state.project.arrangements.len(), 1);
    let stored = session_data(&a.state.project);
    let drums = read_settings(stored, Some(0)).unwrap();
    assert_eq!(drums.links.len(), 2);
    let drum_patterns: Vec<_> = drums.links.iter().map(|l| a.state.project.pattern(l.number).unwrap().clone()).collect();
    command(&mut a, Hit::Role(1));
    assert!(form(&a).cfg.sections[0].midi_phrase.is_some());
    command(&mut a, Hit::Select(Picker::Output, 1));
    command(&mut a, Hit::Apply);
    command(&mut a, Hit::Close);
    let arrangement = a.state.project.arrangement().unwrap();
    assert_eq!(arrangement.timeline.arranger_clips.len(), 1);
    assert_eq!(arrangement.clips.len(), 2);
    for drum in &drum_patterns {
        assert_eq!(a.state.project.pattern(drum.number), Some(drum));
    }

    let file = output().join("independent-arranger-players.lmn");
    a.save_to(file.clone());
    let mut b = app();
    b.open(file);
    b.act(Action::PlArranger);
    assert!(form(&b).independent);
    assert_eq!(form(&b).edit_role, 1);
    command(&mut b, Hit::Role(0));
    assert_eq!(form(&b).cfg.sections.len(), 2);
    command(&mut b, Hit::Apply);
    assert_eq!(b.state.project.arrangement().unwrap().timeline.arranger_clips.len(), 1);
    command(&mut a, Hit::Role(0));
    history::undo(&mut a.state).unwrap();
    assert!(read_settings(session_data(&a.state.project), Some(1)).is_none());
    history::redo(&mut a.state).unwrap();
    assert!(read_settings(session_data(&a.state.project), Some(1)).is_some());
}

#[test]
fn independent_midi_catalog_uses_readable_names_and_standard_midi() {
    for (role, count) in [(0, 3133), (1, 1256), (2, 1396), (3, 1396), (4, 1396)] {
        assert_eq!(midi::choices(role, "").count(), count);
        let (index, label) = midi::choices(role, "").next().unwrap();
        let (name, data) = midi::bundled(role, index).unwrap();
        assert_eq!(name, label);
        assert!(name.contains(" - ") && !name.to_ascii_lowercase().contains("toontrack"));
        assert!(os_smf::read(&data).is_ok());
    }
}

#[test]
fn legacy_player_conversion_preserves_clips_notes_and_undo() {
    let mut a = app();
    open(&mut a, None, 7);
    command(&mut a, Hit::Apply);
    a.act(Action::PlArranger);
    assert!(!form(&a).independent);
    let clips = pl::clips(&a.state).to_vec();
    let patterns = a.state.project.patterns.clone();
    command(&mut a, Hit::MigratePlayers);
    assert!(form(&a).independent);
    for role in 0..3 {
        let session = read_settings(session_data(&a.state.project), Some(role)).unwrap();
        assert_eq!(session.mask, 1 << role);
        assert!(session.links.iter().all(|link| link.role == role));
    }
    assert_eq!(a.state.project.patterns, patterns);
    assert_eq!(pl::clips(&a.state), clips);
    command(&mut a, Hit::Close);
    history::undo(&mut a.state).unwrap();
    assert_eq!(settings(&a.state.project).mask, 7);
    assert_eq!(pl::clips(&a.state), clips);
}

#[test]
fn linked_playlist_timings_and_section_clipboard_roundtrip() {
    let mut a = app();
    a.act(Action::PlArranger);
    command(&mut a, Hit::PackLater);
    command(&mut a, Hit::AddSection);
    command(&mut a, Hit::SectionType(2));
    command(&mut a, Hit::CopySection);
    command(&mut a, Hit::PasteSection);
    assert_eq!(form(&a).cfg.sections.len(), 2);
    command(&mut a, Hit::CutSection);
    assert_eq!(form(&a).cfg.sections.len(), 1);
    command(&mut a, Hit::Apply);
    command(&mut a, Hit::Close);
    let arr = a.state.project.arrangement_mut().unwrap();
    let original = arr.clips[0].clone();
    let mut moved = original.clone();
    moved.position += 96;
    moved.length /= 2;
    moved.track += 1;
    let mut copy = moved.clone();
    copy.position = moved.end() + 48;
    copy.name = Some("Verse variation".into());
    arr.clips = vec![moved.clone(), copy.clone()];
    a.act(Action::PlArranger);
    let f = form(&a);
    assert_eq!(
        f.cfg.ranges(f.bar),
        vec![(moved.position, moved.end()), (copy.position, copy.end())]
    );
    assert_eq!(f.cfg.sections[1].name, "Verse variation");
    command(&mut a, Hit::Apply);
    command(&mut a, Hit::Close);
    let clips = &a.state.project.arrangement().unwrap().clips;
    assert_eq!(clips.len(), 2);
    assert_eq!(
        (clips[0].position, clips[0].track, clips[0].length),
        (moved.position, moved.track, moved.length)
    );
    assert_eq!(clips[1].name, copy.name);
    a.state.project.arrangement_mut().unwrap().clips.remove(0);
    a.act(Action::PlArranger);
    assert_eq!(form(&a).cfg.sections.len(), 1);
    command(&mut a, Hit::Select(Picker::Output, 1));
    command(&mut a, Hit::Apply);
    let arr = a.state.project.arrangement().unwrap();
    assert!(arr.clips.is_empty());
    assert_eq!(arr.timeline.arranger_clips.len(), 1);
}

#[test]
fn player_split_and_drum_controls_preserve_the_style_source() {
    let mut a = app();
    a.act(Action::PlArranger);
    command(&mut a, Hit::PackLater);
    let (drums, _) = midi::choices(0,"4/4 verse").next().unwrap();
    command(&mut a,Hit::LoadMidi(drums));
    command(&mut a,Hit::SetBars(4));
    command(&mut a,Hit::Select(Picker::Ghosts,3));
    command(&mut a,Hit::Select(Picker::Activity(1),2));
    command(&mut a,Hit::Select(Picker::Fills,3));
    assert!(form(&a).cfg.sections[0].drum_source.as_ref().is_some_and(|(_,fill)|*fill));
    command(&mut a,Hit::PlayerTab(PlayerTab::Edit));
    command(&mut a,Hit::Locate(0,2));
    let before = form(&a).cfg.ranges(form(&a).bar)[0];
    command(&mut a,Hit::SplitSection);
    let f = form(&a);
    let ranges = f.cfg.ranges(f.bar);
    assert_eq!(ranges.len(),2);
    assert_eq!((ranges[0].0,ranges[0].1,ranges[1].1),(before.0,ranges[1].0,before.1));
    command(&mut a,Hit::UndoSection);
    assert_eq!(form(&a).cfg.sections.len(),1);
    command(&mut a,Hit::RedoSection);
    assert_eq!(form(&a).cfg.sections.len(),2);
    command(&mut a,Hit::Apply);
    assert_eq!(a.state.project.arrangement().unwrap().clips.len(),2);
}

#[test]
fn player_styles_replace_only_the_drop_target_and_follow_song_transport() {
    let mut a = app();
    a.act(Action::PlArranger);
    command(&mut a, Hit::PackLater);
    command(&mut a, Hit::AddSection);
    command(&mut a, Hit::AddSection);
    command(&mut a, Hit::PickSection(0));
    command(&mut a, Hit::PlayerTab(PlayerTab::Styles));
    command(&mut a, Hit::Styles(styles::Hit::Choose(0)));
    command(&mut a, Hit::DropStyle(1));
    let f = form(&a);
    assert_eq!(f.section,1);
    assert!(f.cfg.sections[0].midi_phrase.is_none());
    assert!(f.cfg.sections[1].midi_phrase.is_some());
    command(&mut a, Hit::Select(Picker::Output,1));
    command(&mut a, Hit::Apply);
    let at = form(&a).cfg.ranges(form(&a).bar)[1].0;
    command(&mut a,Hit::PlaylistTransport);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while !a.transport.playing() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    tick(&mut a);
    assert!(a.transport.song() && a.transport.playing());
    assert!(form(&a).host_tick.is_some_and(|tick|tick>=at));
    command(&mut a,Hit::PlaylistTransport);
    assert!(!a.transport.playing());
}

#[test]
fn timeline_thumb_edges_anchor_the_other_end_and_style_drag_shows_feedback() {
    use crate::{app::Cursor, dialog::DHit, playlist::PlTool, playlist_tools};
    let mut a = app();
    a.act(Action::PlArranger);
    command(&mut a, Hit::PackLater);
    command(&mut a, Hit::AddSection);
    command(&mut a, Hit::AddSection);
    command(&mut a, Hit::AddSection);
    command(&mut a, Hit::SongViewport(2, 6));
    let mut surface = os_ui::Canvas::new(1200, 800, 1.0).unwrap();
    let drag_edge = |a: &mut App, surface: &mut os_ui::Canvas, right, bars| {
        a.paint(surface, None);
        let (grip, total, width) = a
            .hits
            .iter()
            .find_map(|h| match h.action {
                Action::Dlg(DHit::Arranger(Hit::SongZoomEdge {
                    right: end,
                    total,
                    width,
                    ..
                })) if end == right => Some((h.rect, total, width)),
                _ => None,
            })
            .unwrap();
        a.mouse_move(grip.cx(), grip.cy());
        assert_eq!(a.cursor(), Cursor::EwResize);
        a.mouse_down();
        a.mouse_move(grip.cx() + bars * width as f32 / total as f32, grip.cy());
        a.mouse_up();
    };
    drag_edge(&mut a, &mut surface, false, 1.);
    assert_eq!((form(&a).view_bar, form(&a).zoom_bars), (3, 5));
    drag_edge(&mut a, &mut surface, true, 2.);
    assert_eq!((form(&a).view_bar, form(&a).zoom_bars), (3, 7));
    command(&mut a, Hit::SongViewport(0, 12));
    drag_edge(&mut a, &mut surface, true, -2.);
    assert_eq!((form(&a).view_bar, form(&a).zoom_bars), (0, 10));

    command(&mut a, Hit::SongViewport(0, 12));
    command(&mut a, Hit::PlayerTab(PlayerTab::Styles));
    a.paint(&mut surface, None);
    let source = a
        .hits
        .iter()
        .find(|h| {
            matches!(
                h.action,
                Action::Dlg(DHit::Arranger(Hit::Styles(styles::Hit::Choose(_))))
            )
        })
        .unwrap()
        .rect;
    let section = a
        .hits
        .iter()
        .find(|h| h.action == Action::Dlg(DHit::Arranger(Hit::PickSection(1))))
        .unwrap()
        .rect;
    a.mouse_move(source.cx(), source.cy());
    assert_eq!(
        a.cursor(),
        Cursor::Playlist(PlTool::Draw, playlist_tools::GRAB)
    );
    a.mouse_down();
    a.mouse_move(section.cx(), section.cy());
    assert_eq!(
        a.cursor(),
        Cursor::Playlist(PlTool::Draw, playlist_tools::COPYING)
    );
    assert!(matches!(form(&a).drag_label, Some(DragLabel::Style(_))));
    assert_eq!(form(&a).move_preview, Some(1));
    a.mouse_up();
    assert!(form(&a).drag_label.is_none());
    assert!(form(&a).cfg.sections[1].midi_phrase.is_some());
}

#[test]
fn empty_player_timeline_zooms_and_accepts_parts_at_playlist_bars() {
    use crate::dialog::DHit;

    let mut a = app();
    a.act(Action::PlArranger);
    command(&mut a, Hit::PackLater);
    for role in 0..PLAYERS {
        command(&mut a, Hit::Role(role));
        tick(&mut a);
        let f = form(&a);
        assert!(f.cfg.no_parts && f.draft.is_none());
        assert!(f.chart.is_empty() && workspace::part(f, &a.state, role, 0).is_none());
    }
    command(&mut a, Hit::Role(0));
    let mut surface = os_ui::Canvas::new(1200, 800, 1.).unwrap();
    let span = |a: &App| {
        a.hits.iter().find_map(|h| match h.action {
            Action::Dlg(DHit::Arranger(Hit::TimelineSpan(start, end))) => Some((h.rect, start, end)),
            _ => None,
        }).unwrap()
    };
    a.paint(&mut surface, None);
    let (lane, start, end) = span(&a);
    let bar = form(&a).bar;
    assert_eq!((start, end), (0, 32 * bar));
    assert!(!a.hits.iter().any(|h| matches!(h.action, Action::Dlg(DHit::Arranger(Hit::PickSection(_))))));
    a.mouse_move(lane.cx(), lane.cy());
    a.wheel(0., -1., false, true);
    a.paint(&mut surface, None);
    assert_eq!(span(&a).2, 64 * bar);

    let pattern = a.state.project.patterns[0].number;
    let existing = Clip::new(700 * bar, bar, 3, ClipSource::Pattern(pattern));
    a.state.project.arrangement_mut().unwrap().clips.push(existing.clone());
    command(&mut a, Hit::FitSong);
    command(&mut a, Hit::PlayerTab(PlayerTab::Styles));
    let drop_at = |a: &mut App, surface: &mut os_ui::Canvas, tick: u32| {
        a.paint(surface, None);
        let source = a.hits.iter().find(|h| {
            matches!(h.action, Action::Dlg(DHit::Arranger(Hit::Styles(styles::Hit::Choose(_)))))
        }).unwrap().rect;
        let (lane, start, end) = span(a);
        assert!((start..end).contains(&tick));
        a.mouse_move(source.cx(), source.cy());
        a.mouse_down();
        a.mouse_move(lane.x + lane.w * (tick - start) as f32 / (end - start) as f32, lane.cy());
        assert!(form(a).style_place_preview.is_some());
        a.mouse_up();
        assert!(form(a).style_place_preview.is_none());
    };
    let late = 640 * bar;
    drop_at(&mut a, &mut surface, late + bar / 2);
    assert_eq!(form(&a).cfg.ranges(bar), vec![(late, late + 4 * bar)]);
    command(&mut a, Hit::UndoSection);
    assert!(form(&a).cfg.no_parts && form(&a).draft.is_none());
    command(&mut a, Hit::RedoSection);
    command(&mut a, Hit::Apply);
    let early = 8 * bar;
    drop_at(&mut a, &mut surface, early + bar / 2);
    let expected = vec![(early, early + 4 * bar), (late, late + 4 * bar)];
    assert_eq!(form(&a).cfg.ranges(bar), expected);
    assert!(form(&a).chart.iter().all(|ch| expected.iter().any(|&(start, end)| (start..end).contains(&ch.tick))));
    command(&mut a, Hit::SetBars(2));
    assert_eq!(form(&a).cfg.ranges(bar), vec![(early, early + 2 * bar), expected[1]]);
    command(&mut a, Hit::UndoSection);
    command(&mut a, Hit::PickSection(1));
    command(&mut a, Hit::SetBars(2));
    assert_eq!(form(&a).cfg.ranges(bar), vec![expected[0], (late, late + 2 * bar)]);
    command(&mut a, Hit::UndoSection);
    command(&mut a, Hit::PickSection(0));
    command(&mut a, Hit::RemoveSection);
    assert_eq!(form(&a).cfg.ranges(bar), vec![expected[1]]);
    command(&mut a, Hit::UndoSection);
    command(&mut a, Hit::Apply);
    command(&mut a, Hit::Close);
    let clips = &a.state.project.arrangement().unwrap().clips;
    assert_eq!(clips.len(), 3);
    assert!(clips.contains(&existing));
    for &(start, end) in &expected {
        assert!(clips.iter().any(|clip| (clip.position, clip.end()) == (start, end)));
    }
    let file = output().join("empty-timeline-gap.lmn");
    a.save_to(file.clone());
    let mut reopened = app();
    reopened.open(file);
    reopened.act(Action::PlArranger);
    assert_eq!(form(&reopened).cfg.ranges(bar), expected);
    command(&mut reopened, Hit::Role(4));
    assert!(form(&reopened).cfg.no_parts);
}

#[test]
fn arranger_clips_move_slice_loop_and_autosave() {
    use crate::dialog::DHit;
    use winit::keyboard::{Key, NamedKey};

    let mut a = app();
    a.act(Action::PlArranger);
    command(&mut a, Hit::PackLater);
    let (midi, _) = midi::choices(0, "4/4 verse").next().unwrap();
    command(&mut a, Hit::LoadMidi(midi));
    command(&mut a, Hit::SetBars(4));
    tick(&mut a);
    let bar = form(&a).bar;
    let original = workspace::part(form(&a), &a.state, 0, 0).unwrap().into_owned();
    command(&mut a, Hit::SetBars(8));
    tick(&mut a);
    let f = form(&a);
    assert_eq!(f.cfg.ranges(bar), vec![(0, 8 * bar)]);
    let looped = workspace::part(f, &a.state, 0, 0).unwrap();
    assert!(looped.notes.iter().any(|note| note.position >= 4 * bar));
    assert!(looped.notes.iter().any(|note| note.position == original.notes[0].position + 4 * bar && note.key == original.notes[0].key));
    command(&mut a, Hit::UndoSection);
    tick(&mut a);

    let mut surface = os_ui::Canvas::new(1200, 800, 1.).unwrap();
    let pointer = |a: &App, index: usize, beat_offset: u32| {
        let section = a.hits.iter().find(|h| h.action == Action::Dlg(DHit::Arranger(Hit::PickSection(index)))).unwrap().rect;
        let (lane, start, end) = a.hits.iter().find_map(|h| match h.action {
            Action::Dlg(DHit::Arranger(Hit::TimelineSpan(start, end))) => Some((h.rect, start, end)),
            _ => None,
        }).unwrap();
        let x = move |tick: u32| lane.x + lane.w * (i64::from(tick) - i64::from(start)) as f32 / (end - start) as f32;
        (x(form(a).clip_start(index) + beat_offset), section.cy(), x)
    };
    a.paint(&mut surface, None);
    let (x, y, time_x) = pointer(&a, 0, bar);
    a.shift = true;
    a.mouse_move(x, y);
    a.mouse_down();
    a.mouse_move(time_x(9 * bar), y);
    assert_eq!(form(&a).clip_move_preview, Some((8 * bar, 12 * bar)));
    a.mouse_up();
    a.shift = false;
    tick(&mut a);
    assert_eq!(form(&a).cfg.ranges(bar), vec![(0, 4 * bar), (8 * bar, 12 * bar)]);

    a.paint(&mut surface, None);
    let (x, y, time_x) = pointer(&a, 0, bar);
    a.mouse_move(x, y);
    a.mouse_down();
    a.mouse_move(time_x(7 * bar), y);
    a.mouse_up();
    tick(&mut a);
    assert_eq!(form(&a).cfg.ranges(bar), vec![(6 * bar, 10 * bar), (10 * bar, 12 * bar)]);

    a.dialog_key(&Key::Character("c".into()), false, false);
    a.paint(&mut surface, None);
    let (x, y, _) = pointer(&a, 0, bar);
    a.mouse_move(x, y);
    a.mouse_down();
    a.mouse_up();
    a.dialog_key(&Key::Character("p".into()), false, false);
    let expected = vec![(6 * bar, 7 * bar), (7 * bar, 10 * bar), (10 * bar, 12 * bar)];
    assert_eq!(form(&a).cfg.ranges(bar), expected);
    assert!(a.state.project.arrangement().unwrap().clips.is_empty());

    command(&mut a, Hit::TogglePlaylistPlayback);
    assert!(drafts::project_for_song(&a).arrangement().unwrap().timeline.arranger_clips.is_empty());
    a.dialog_click(DHit::Close);
    assert!(!a.arranger_open());
    let file = output().join("arranger-draft-clips.lmn");
    a.save_to(file.clone());
    let mut b = app();
    b.open(file);
    assert!(!drafts::playing(&b.state.project));
    b.act(Action::PlArranger);
    assert_eq!(form(&b).cfg.ranges(bar), expected);
    tick(&mut b);
    assert!(!workspace::part(form(&b), &b.state, 0, 0).unwrap().notes.is_empty());
    command(&mut b, Hit::TogglePlaylistPlayback);
    let projected = drafts::project_for_song(&b);
    let timeline = &projected.arrangement().unwrap().timeline;
    assert_eq!(timeline.arranger_clips.len(), 3);
    assert_eq!(timeline.arranger_playback_channels.len(), 1);
    b.play_song_from(6 * bar);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let audible = loop {
        if b.transport.peaks().0.max(b.transport.peaks().1) > 0.0001 { break true; }
        if std::time::Instant::now() >= deadline { break false; }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    b.act(Action::Stop);
    assert!(audible, "Song playback must render the unprinted drum draft");

    command(&mut b, Hit::Apply);
    assert_eq!(b.state.project.arrangement().unwrap().clips.len(), 3);
    command(&mut b, Hit::TogglePlaylistPlayback);
    assert_eq!(drafts::project_for_song(&b).arrangement().unwrap().clips.len(), 3);
    command(&mut b, Hit::ResetArranger(false));
    command(&mut b, Hit::ResetArranger(true));
    assert!(form(&b).cfg.no_parts);
    assert_eq!(b.state.project.arrangement().unwrap().clips.len(), 3);
    history::undo(&mut b.state).unwrap();
    assert!(read_settings(session_data(&b.state.project), Some(0)).is_some());
}

#[test]
fn shared_arranger_chart_aligns_players_and_changes_only_pitched_notes() {
    use crate::dialog::DHit;
    use chord_chart::{Hit as C, Source};

    let mut a = app();
    a.act(Action::PlArranger);
    command(&mut a, Hit::PackLater);
    let bar = form(&a).bar;
    for role in 0..PLAYERS {
        command(&mut a, Hit::Role(role));
        command(&mut a, Hit::AddSection);
        command(&mut a, Hit::SetBars(8));
        let Body::Arranger(f) = &mut a.state.dialogs.last_mut().unwrap().body else { unreachable!() };
        f.cfg.sections[0].midi_phrase = Some(format!("{} style fixture", ROLES[role]));
        f.cfg.sections[0].held[role] = Some(Pattern {
            notes: (0..8).map(|i| Note {
                key: if role == 0 { 36 } else { 60 },
                length: bar / 4,
                ..Note::step(0, i * bar)
            }).collect(),
            length: Some(8 * bar),
            ..Pattern::default()
        });
        f.cfg.sections[0].direction.keep[role] = true;
        command(&mut a, Hit::Apply);
    }

    let mut canvas = os_ui::Canvas::new(1200, 800, 1.).unwrap();
    command(&mut a, Hit::Role(0));
    a.paint(&mut canvas, None);
    assert!(!a.hits.iter().any(|h| matches!(h.action, Action::Dlg(DHit::Arranger(Hit::Chart(C::Span(..)))))));
    assert!(!a.hits.iter().any(|h| h.action == Action::Dlg(DHit::Arranger(Hit::PlayerTab(PlayerTab::Chart)))));
    command(&mut a, Hit::PlayerTab(PlayerTab::Overview));
    a.paint(&mut canvas, None);
    for role in 0..PLAYERS {
        assert!(a.hits.iter().any(|h| h.action == Action::Dlg(DHit::Arranger(Hit::OverviewPart(role, Some(0))))));
    }
    assert!(!a.hits.iter().any(|h| h.action == Action::Dlg(DHit::Arranger(Hit::PlayerTab(PlayerTab::Chart)))));
    command(&mut a, Hit::Role(2));
    a.paint(&mut canvas, None);
    let chart_button = a.hits.iter().find(|h| h.action == Action::Dlg(DHit::Arranger(Hit::PlayerTab(PlayerTab::Chart)))).unwrap().rect;
    a.mouse_move(chart_button.cx(), chart_button.cy());
    a.mouse_down();
    a.mouse_up();
    assert_eq!(form(&a).player_tab, PlayerTab::Chart);
    command(&mut a, Hit::Chart(C::Bars));

    let drop_at = |a: &mut App, canvas: &mut os_ui::Canvas, source, tick: u32| {
        a.paint(canvas, None);
        let origin = a.hits.iter().find(|h| h.action == Action::Dlg(DHit::Arranger(Hit::Chart(C::Source(source))))).unwrap().rect;
        let (bar, start, end) = a.hits.iter().rev().find_map(|h| match h.action {
            Action::Dlg(DHit::Arranger(Hit::Chart(C::Span(start, end)))) => Some((h.rect, start, end)),
            _ => None,
        }).unwrap();
        let x = bar.x + bar.w * (tick - start) as f32 / (end - start) as f32;
        a.mouse_move(origin.cx(), origin.cy());
        a.mouse_down();
        a.mouse_move(x, bar.cy());
        assert!(form(a).chord_editor.drag_at.is_some());
        a.mouse_up();
    };
    drop_at(&mut a, &mut canvas, Source::Progression(0), bar / 2);
    assert_eq!(chord_chart::data(&a.state.project).iter().map(|c| (c.tick, c.length, c.symbol.as_str())).collect::<Vec<_>>(),
        vec![(0, 2 * bar, "C"), (2 * bar, 2 * bar, "G"), (4 * bar, 2 * bar, "Am"), (6 * bar, 2 * bar, "F")]);
    command(&mut a, Hit::Chart(C::Select(8 * bar)));
    command(&mut a, Hit::Chart(C::Add(Source::Progression(1))));
    assert_eq!(chord_chart::data(&a.state.project).len(), 8);
    command(&mut a, Hit::Chart(C::Undo));
    assert_eq!(chord_chart::data(&a.state.project).len(), 4);

    let base = a.state.project.clone();
    let before = crate::rack::play_project(&a.state);
    command(&mut a, Hit::Chart(C::Key(2)));
    command(&mut a, Hit::Chart(C::Quality(1)));
    drop_at(&mut a, &mut canvas, Source::Chord, 4 * bar + bar / 2);
    assert_eq!(chord_chart::data(&a.state.project)[2].symbol, "Dm");
    assert_eq!(a.state.project.arrangement().unwrap().clips, base.arrangement().unwrap().clips);
    assert_eq!(a.state.project.patterns, base.patterns);

    let after = crate::rack::play_project(&a.state);
    for role in 0..PLAYERS {
        let cfg = read_settings(session_data(&base), Some(role)).unwrap();
        assert_eq!(cfg.sections[0].midi_phrase.as_deref(), Some(format!("{} style fixture", ROLES[role]).as_str()));
        let track = cfg.links[0].track;
        let take = |project: &Project| {
            let clip = project.arrangement().unwrap().clips.iter().find(|c| c.track == track).unwrap();
            assert_eq!((clip.position, clip.length), (0, 8 * bar));
            let ClipSource::Pattern(id) = clip.source else { panic!("Missing player pattern") };
            project.pattern(id).unwrap().notes.clone()
        };
        let old = take(&before);
        let new = take(&after);
        for (old, new) in old.iter().zip(new) {
            assert_eq!((old.position, old.length, old.velocity), (new.position, new.length, new.velocity));
            if role == 0 || !(4 * bar..6 * bar).contains(&new.position) {
                assert_eq!(old.key, new.key);
            } else {
                assert_ne!(old.key, new.key);
            }
        }
    }
    let file = output().join("shared-arranger-chords.lmn");
    a.save_to(file.clone());
    let mut b = app();
    b.open(file);
    assert_eq!(chord_chart::data(&b.state.project), chord_chart::data(&a.state.project));
    b.act(Action::PlArranger);
    command(&mut b, Hit::PlayerTab(PlayerTab::Overview));
    assert!(form(&b).chord_editor.parts(&b.state, form(&b)).iter().all(|parts| parts.len() == 1));
}

#[test]
fn arrangement_lane_is_separate_from_chords_and_aligned_across_players() {
    use crate::dialog::DHit;
    use chord_chart::{Hit as C, Source};

    let mut a = app();
    a.act(Action::PlArranger);
    command(&mut a, Hit::PackLater);
    let bar = form(&a).bar;
    for role in 0..PLAYERS {
        command(&mut a, Hit::Role(role));
        command(&mut a, Hit::AddSection);
        command(&mut a, Hit::SetBars(2));
        command(&mut a, Hit::MoveClip(role as u32 * bar, false));
        if role < 2 {
            command(&mut a, Hit::Apply);
        }
    }
    command(&mut a, Hit::PlayerTab(PlayerTab::Chart));
    command(&mut a, Hit::Chart(C::Bars));
    command(&mut a, Hit::Chart(C::Select(0)));
    command(&mut a, Hit::Chart(C::Add(Source::Progression(0))));
    assert_eq!(chord_chart::data(&a.state.project)[0].length, 2 * bar);
    command(&mut a, Hit::PlayerTab(PlayerTab::Instrument));

    let mut canvas = os_ui::Canvas::new(1200, 800, 1.).unwrap();
    for selected in 0..PLAYERS {
        command(&mut a, Hit::Role(selected));
        for (first_bar, bars) in [(0, 8), (1, 4)] {
            command(&mut a, Hit::SongViewport(first_bar, bars));
            a.paint(&mut canvas, None);
            let (lane, start, end) = a.hits.iter().find_map(|h| match h.action {
                Action::Dlg(DHit::Arranger(Hit::TimelineSpan(start, end))) if h.hint.starts_with("Arrangement ·") =>
                    Some((h.rect, start, end)),
                _ => None,
            }).unwrap();
            assert_eq!((start, end), (first_bar * bar, (first_bar + bars) * bar));
            let chords = a.hits.iter().find_map(|h| match h.action {
                Action::Dlg(DHit::Arranger(Hit::Chart(C::Span(from, to)))) => Some((h.rect, from, to)),
                _ => None,
            });
            let sections=a.hits.iter().find(|h|h.action==Action::Dlg(DHit::Arranger(Hit::ClipLane))).unwrap().rect;
            if selected == 0 {
                assert!(chords.is_none());
                assert!(lane.bottom()<sections.y);
            } else {
                let (chords, from, to) = chords.expect("Pitched player chord lane");
                assert!(lane.bottom() < chords.y);
                assert!(chords.bottom() < sections.y);
                assert_eq!((chords.x, chords.w, from, to), (lane.x, lane.w, start, end));
                assert_eq!(a.arranger_chord_tick(chords.cx(), chords.cy()), Some(start + (end - start) / 2));
            }
            assert_eq!(a.arranger_chord_tick(lane.cx(), lane.cy()), None);
            let step = (lane.h - 3.) / PLAYERS as f32;
            for role in 0..PLAYERS {
                let color = workspace::tint(role);
                let y = (lane.y + 1.5 + role as f32 * step).round() as u32;
                for bar_index in first_bar..first_bar + bars {
                    let tick = bar_index * bar + bar / 2;
                    let x = (lane.x + lane.w * (tick - start) as f32 / (end - start) as f32) as u32;
                    let p = canvas.pixmap.pixel(x, y).unwrap();
                    let has_line = (p.red(), p.green(), p.blue()) == (color.r, color.g, color.b);
                    assert_eq!(has_line, (role as u32..role as u32 + 2).contains(&bar_index),
                        "{} line in {} view at bar {}", ROLES[role], ROLES[selected], bar_index + 1);
                }
            }
        }
    }
}

#[test]
fn chord_lane_marquee_and_clip_shortcuts_keep_focus_and_harmony() {
    use crate::dialog::DHit;
    use chord_chart::{Hit as C, Source};
    use winit::keyboard::{Key,NamedKey};

    let mut a=app();
    a.act(Action::PlArranger);
    command(&mut a,Hit::PackLater);
    command(&mut a,Hit::Role(1));
    command(&mut a,Hit::AddSection);
    command(&mut a,Hit::PlayerTab(PlayerTab::Chart));
    command(&mut a,Hit::Chart(C::Select(0)));
    command(&mut a,Hit::Chart(C::Add(Source::Progression(0))));
    command(&mut a,Hit::SongViewport(0,8));
    let original=chord_chart::data(&a.state.project).to_vec();
    let bar=form(&a).bar;
    let sections=form(&a).cfg.ranges(bar);
    let mut canvas=os_ui::Canvas::new(1300,850,1.).unwrap();
    a.paint(&mut canvas,None);
    let rect=|a:&App,hit| a.hits.iter().find(|h|h.action==Action::Dlg(DHit::Arranger(hit))).unwrap().rect;
    let block=|at|Hit::Chart(C::Source(Source::Block(at)));
    let first=rect(&a,block(0));
    let second=rect(&a,block(bar));
    let third=rect(&a,block(2*bar));
    let fourth=rect(&a,block(3*bar));
    let key=|a:&mut App,k:&str,ctrl|a.key(&Key::Character(k.into()),ctrl,false);
    let click=|a:&mut App,x,y|{a.mouse_move(x,y);a.mouse_down();a.mouse_up();};
    let selection=|a:&App|form(a).chord_editor.selection.iter().copied().collect::<Vec<_>>();
    key(&mut a,"e",false);
    assert!(form(&a).select_tool);
    a.mouse_move(first.cx(),first.cy());a.mouse_down();
    a.mouse_move(third.cx(),third.cy());a.mouse_up();
    assert_eq!(selection(&a),vec![0,bar,2*bar]);
    a.shift=true; click(&mut a,second.cx(),second.cy()); a.shift=false;
    assert_eq!(selection(&a),vec![0,2*bar]);

    a.mouse_move(second.cx(),second.cy());a.mouse_down();
    a.mouse_move(fourth.cx(),fourth.cy());a.key(&Key::Named(NamedKey::Escape),false,false);
    a.mouse_up();
    assert_eq!(selection(&a),vec![0,2*bar]);

    key(&mut a,"x",true);
    assert_eq!(chord_chart::data(&a.state.project), &[original[1].clone(),original[3].clone()]);
    key(&mut a,"v",true);
    assert_eq!(chord_chart::data(&a.state.project),original);
    key(&mut a,"b",true);
    assert_eq!(selection(&a),vec![3*bar,5*bar]);
    assert_eq!(chord_chart::data(&a.state.project).last().unwrap().symbol,original[2].symbol);
    key(&mut a,"z",true);
    assert_eq!(chord_chart::data(&a.state.project),original);
    assert_eq!(selection(&a),vec![0,2*bar]);

    key(&mut a,"p",false);
    a.paint(&mut canvas,None);
    a.shift=true;
    a.mouse_move(first.cx(),first.cy());a.mouse_down();
    let stride=second.cx()-first.cx();
    a.mouse_move(first.cx()+4.*stride,first.cy());a.mouse_up();
    a.shift=false;
    assert_eq!(selection(&a),vec![4*bar,6*bar]);
    assert_eq!(&chord_chart::data(&a.state.project)[..4],original);
    let saved=chord_chart::data(&a.state.project).to_vec();
    assert_eq!(form(&a).cfg.ranges(bar),sections);

    a.paint(&mut canvas,None);
    let section=rect(&a,Hit::PickSection(0));
    click(&mut a,section.cx(),section.cy());
    assert_eq!(form(&a).player_tab,PlayerTab::Chart);
    assert!(!form(&a).chord_editor_focused());
    key(&mut a,"d",true);
    assert_eq!(form(&a).clip_selection(),0);
    assert_eq!(selection(&a),vec![4*bar,6*bar]);

    command(&mut a,Hit::PlayerTab(PlayerTab::Styles));
    command(&mut a,Hit::SearchCaret(0));
    assert!(form(&a).styles_open());
    a.paint(&mut canvas,None);
    let lane=rect(&a,block(bar));
    click(&mut a,lane.cx(),lane.cy());
    assert!(!form(&a).styles_open());
    key(&mut a,"a",true);
    assert_eq!(selection(&a).len(),saved.len());

    let path=output().join("shared-chord-selection.lmn");
    a.save_to(path.clone());
    let mut b=app();b.open(path);
    assert_eq!(chord_chart::data(&b.state.project),saved);
}

#[test]
fn missing_legacy_toms_offer_the_matching_sampled_kit() {
    let mut a = app();
    a.act(Action::PlArranger);
    command(&mut a, Hit::PackLater);
    command(&mut a, Hit::Select(Picker::Instrument, 3));
    assert_eq!(form(&a).legacy_drum_kit(), Some(3));
    for note in [41, 45, 48] {
        command(&mut a, Hit::HitDrum(note));
        assert!(form(&a).message.contains("no toms"));
    }
    let mut surface = os_ui::Canvas::new(1200, 800, 1.0).unwrap();
    a.paint(&mut surface, None);
    let switch = a
        .hits
        .iter()
        .find(|h| {
            h.action
                == Action::Dlg(crate::dialog::DHit::Arranger(Hit::Select(
                    Picker::Instrument,
                    8,
                )))
        })
        .unwrap()
        .rect;
    a.mouse_move(switch.cx(), switch.cy());
    a.mouse_down();
    a.mouse_up();
    assert_eq!(form(&a).cfg.sound[0], 8);
    assert_eq!(form(&a).legacy_drum_kit(), None);
}

#[test]
fn multi_bar_note_editor_commits_mouse_edits_and_reopens_both_outputs() {
    use crate::{app::Cursor, dialog::DHit};
    use note_editor::Hit as Notes;
    let mut a = app();
    a.act(Action::PlArranger);
    command(&mut a, Hit::PackLater);
    command(&mut a, Hit::Role(1));
    command(&mut a, Hit::AddSection);
    command(&mut a, Hit::EditSectionNotes(0));
    tick(&mut a);
    command(&mut a,Hit::Notes(Notes::All));
    command(&mut a,Hit::Notes(Notes::Delete));
    let mut surface = os_ui::Canvas::new(1200,800,1.).unwrap();
    let action = |h| Action::Dlg(DHit::Arranger(Hit::Notes(h)));
    a.paint(&mut surface,None);
    let (grid,span) = a.hits.iter().find_map(|h| match h.action {
        Action::Dlg(DHit::Arranger(Hit::Notes(Notes::Grid(0,end,_,_)))) => Some((h.rect,end)),
        _ => None,
    }).unwrap();
    let bar = form(&a).bar;
    assert_eq!(span,4*bar);
    let click = |a:&mut App,x,y| {
        a.mouse_move(x,y);
        let target = a.top_hit(x,y).map(|h| h.action.clone());
        assert!(matches!(target, Some(Action::Dlg(DHit::Arranger(Hit::Notes(Notes::Grid(..)))))), "Note draw at {x}, {y} hit {target:?}");
        a.mouse_down();
        assert!(matches!(a.drag, Some(crate::app::Drag::ArrangerNotes)),
            "Note press did not capture. Menu: {:?}. Draft: {}. Preparing: {}. Status: {}",
            form(a).picker, form(a).draft.is_some(), form(a).needs_score, form(a).message);
        a.mouse_up();
        assert!(workspace::part(form(a), &a.state, 1, 0).is_some_and(|p| !p.notes.is_empty()),
            "Drawn note was not staged. Status: {}", form(a).message);
    };
    click(&mut a,grid.x+grid.w*0.13,grid.cy());
    a.paint(&mut surface,None);
    click(&mut a,grid.x+grid.w*0.63,grid.cy());
    a.paint(&mut surface,None);
    let rect_for = |a: &App, hit| {
        a.hits.iter().find(|region| region.action == action(hit)).unwrap_or_else(|| {
            let f = form(a);
            let notes = workspace::part(f, &a.state, f.edit_role, f.section).map(|p| p.notes.clone());
            panic!("Missing {hit:?} with notes {notes:?}. Status: {}", f.message);
        }).rect
    };
    let note = rect_for(&a,Notes::Note(0,false));
    let moved_by = grid.w / 16.;
    a.dialog_key(&winit::keyboard::Key::Character("a".into()), true, false);
    a.mouse_move(note.x+2.,note.cy());
    a.mouse_down();
    a.mouse_move(note.x+2.+moved_by,note.cy());
    a.mouse_up();
    let notes = |a:&App| workspace::part(form(a),&a.state,1,0).unwrap().notes.clone();
    let moved = notes(&a);
    assert_eq!(moved.len(),2);
    assert!(moved[1].position-moved[0].position == 2*bar);
    assert!(moved[0].position>=bar*3/4);
    a.paint(&mut surface,None);
    let edge = rect_for(&a,Notes::Note(0,true));
    a.mouse_move(edge.cx(),edge.cy());
    assert_eq!(a.cursor(),Cursor::EwResize);
    a.mouse_down();
    a.mouse_move(edge.cx()+moved_by,edge.cy());
    a.mouse_up();
    assert_eq!(notes(&a)[0].length,moved[0].length+bar/4);
    a.paint(&mut surface,None);
    let velocity = rect_for(&a,Notes::Velocity(1));
    a.mouse_move(velocity.cx(),velocity.cy());
    a.mouse_down();
    a.mouse_move(velocity.cx(),velocity.y+velocity.h*0.75);
    a.mouse_up();
    let edited = notes(&a);
    assert!(edited[0].velocity<64 && edited[1].velocity<64);
    command(&mut a,Hit::UndoSection);
    tick(&mut a);
    assert_eq!(notes(&a)[1].velocity,moved[1].velocity);
    command(&mut a,Hit::RedoSection);
    tick(&mut a);
    assert_eq!(notes(&a),edited);
    for output in [1,0] {
        command(&mut a,Hit::Select(Picker::Output,output));
        command(&mut a,Hit::Apply);
        let arr = a.state.project.arrangement().unwrap();
        assert_eq!(arr.timeline.arranger_clips.len(),output);
        assert_eq!(arr.clips.iter().filter(|c|matches!(c.source,ClipSource::Pattern(number) if form(&a).cfg.links.iter().any(|link|link.number==number))).count(),1-output);
        command(&mut a,Hit::Close);
        a.act(Action::PlArranger);
        assert_eq!(notes(&a),edited);
    }
}

#[test]
fn floating_arranger_moves_resizes_and_applies_over_new_playlist_edits() {
    use crate::{app::Cursor, dialog::DHit};
    let mut a = app();
    a.act(Action::PlArranger);
    command(&mut a, Hit::PackLater);
    command(&mut a, Hit::AddSection);
    tick(&mut a);
    assert!(!a.modal_open());
    let mut surface = os_ui::Canvas::new(1500, 1000, 1.).unwrap();
    a.paint(&mut surface, None);
    let at = |a: &App, h| {
        a.hits
            .iter()
            .rev()
            .find(|r| r.action == Action::Dlg(h))
            .unwrap()
            .rect
    };
    let original = a.state.dialogs.last().unwrap().rect.get();
    let caption = at(&a, DHit::Caption);
    a.mouse_move(caption.cx(), caption.cy());
    a.mouse_down();
    a.mouse_move(caption.cx() - 70., caption.cy() + 35.);
    a.mouse_up();
    a.paint(&mut surface, None);
    let moved = a.state.dialogs.last().unwrap().rect.get();
    assert!(moved.x < original.x && moved.y > original.y);
    let grip = at(&a, DHit::ArrangerResize);
    a.mouse_move(grip.cx(), grip.cy());
    assert_eq!(a.cursor(), Cursor::NwseResize);
    a.mouse_down();
    a.mouse_move(grip.cx() - 100., grip.cy() - 90.);
    a.mouse_up();
    a.paint(&mut surface, None);
    let resized = a.state.dialogs.last().unwrap().rect.get();
    assert!(resized.w < moved.w && resized.h < moved.h);
    assert!(
        a.top_hit(12., 12.)
            .is_some_and(|h| !matches!(h.action, Action::Dlg(_) | Action::Swallow))
    );
    a.mouse_move(12., 12.);
    a.mouse_down();
    a.mouse_up();
    assert!(!a.arranger_focused());
    // Simulate a Playlist placement made while the Arranger draft is open.
    let pattern = a.state.project.patterns[0].number;
    let added = Clip::new(384, 384, 13, ClipSource::Pattern(pattern));
    a.state
        .project
        .arrangement_mut()
        .unwrap()
        .clips
        .push(added.clone());
    command(&mut a, Hit::Apply);
    assert!(
        a.state
            .project
            .arrangement()
            .unwrap()
            .clips
            .contains(&added)
    );
}

#[test]
fn note_shortcuts_use_the_piano_clipboard_and_the_selected_bar() {
    use note_editor::Hit as Notes;
    use winit::keyboard::{Key, NamedKey};
    let mut a = app();
    a.act(Action::PlArranger);
    command(&mut a, Hit::PackLater);
    command(&mut a, Hit::AddSection);
    command(&mut a, Hit::EditSectionNotes(0));
    tick(&mut a);
    let count = workspace::part(form(&a), &a.state, 0, 0)
        .unwrap()
        .notes
        .len();
    assert!(count > 0);
    for key in ["a", "c", "x"] {
        a.key(&Key::Character(key.into()), true, false);
    }
    assert_eq!(a.state.piano.clipboard.len(), count);
    assert!(
        workspace::part(form(&a), &a.state, 0, 0)
            .unwrap()
            .notes
            .is_empty()
    );
    a.key(&Key::Character("v".into()), true, false);
    let pasted = workspace::part(form(&a), &a.state, 0, 0)
        .unwrap()
        .notes
        .clone();
    assert_eq!(pasted.len(), count);
    a.shift = true;
    a.key(&Key::Named(NamedKey::ArrowUp), false, false);
    a.shift = false;
    assert_eq!(
        workspace::part(form(&a), &a.state, 0, 0).unwrap().notes[0].key,
        pasted[0].key + 1
    );
    a.key(&Key::Character("z".into()), true, false);
    tick(&mut a);
    assert_eq!(
        workspace::part(form(&a), &a.state, 0, 0).unwrap().notes,
        pasted
    );
    a.key(&Key::Named(NamedKey::PageUp), false, false);
    let mut surface = os_ui::Canvas::new(1200, 800, 1.).unwrap();
    a.paint(&mut surface, None);
    assert!(a.hits.iter().any(|h| matches!(
        h.action,
        Action::Dlg(crate::dialog::DHit::Arranger(Hit::Notes(Notes::Pan(..))))
    )));
}

#[test]
fn player_mix_survives_drafts_preview_and_apply() {
    let mut a = app();
    a.act(Action::PlArranger);
    command(&mut a, Hit::PackLater);
    let mut surface=os_ui::Canvas::new(1200,800,1.).unwrap();
    a.paint(&mut surface,None);
    let hit_rect=|a:&App, hit| a.hits.iter().find(|h| h.action==Action::Dlg(crate::dialog::DHit::Arranger(hit))).unwrap().rect;
    let knob=hit_rect(&a,Hit::VolumeKnob);
    let initial=form(&a).player_volume(&a.state.project);
    a.mouse_move(knob.cx(),knob.cy());
    a.mouse_down();
    a.mouse_move(knob.cx(),knob.cy()-10.);
    a.mouse_up();
    assert_eq!(form(&a).player_volume(&a.state.project),initial+10);
    a.paint(&mut surface,None);
    let mixer=hit_rect(&a,Hit::Menu(Some(Picker::Mixer)));
    a.mouse_move(mixer.cx(),mixer.cy());
    a.mouse_down(); a.mouse_up();
    assert_eq!(form(&a).picker,Some(Picker::Mixer));
    command(&mut a,Hit::Menu(None));
    a.mouse_move(knob.cx(),knob.cy());
    a.wheel(0.,-1.,false,false);
    assert_eq!(form(&a).player_volume(&a.state.project),initial+9);
    a.mouse_move(mixer.cx(),mixer.cy());
    a.wheel(0.,1.,false,false);
    assert_eq!(form(&a).player_route(&a.state.project),Some(1));
    a.state.raise(crate::app::Win::Mixer);
    let modal=a.state.dialogs.last_mut().unwrap();
    modal.arranger_size=Some((700.,550.));
    modal.at=Some((1150.,75.));
    let mut surface=os_ui::Canvas::new(1900,1000,1.).unwrap();
    a.paint(&mut surface,None);
    let mixer=hit_rect(&a,Hit::Menu(Some(Picker::Mixer)));
    let (track,x,y)=a.hits.iter().filter_map(|h| {
        if let Action::Mix(crate::mixer::MHit::Strip(i))=h.action {
            let (x,y)=(h.rect.cx(),h.rect.cy());
            if i>1 && a.top_hit(x,y).is_some_and(|t|t.win==Some(crate::app::Win::Mixer)) {return Some((i,x,y));}
        }
        None
    }).next().expect("visible Mixer strip");
    a.mouse_move(mixer.cx(),mixer.cy());
    a.mouse_down();
    a.mouse_move(x,y); a.mouse_up();
    assert_eq!(form(&a).player_route(&a.state.project),Some(track));
    for role in 0..PLAYERS {
        command(&mut a, Hit::Role(role));
        command(&mut a, Hit::AddSection);
        command(&mut a, Hit::PlayerVolume(32 + role as u8));
        command(&mut a, Hit::Select(Picker::Mixer, role));
        let generated = generation(&a, form(&a)).unwrap();
        let cfg = form(&a).settings_in(&generated).unwrap();
        let id = generated.pattern(cfg.links[0].number).unwrap().notes[0].channel;
        let song = drafts::project_for_song(&a);
        let song_id = playback_channels(&song)[role].expect("song engine player channel");
        assert_eq!(song.channel(song_id).unwrap().volume, f64::from(32 + role as u8) / 100.);
        let expected = (f64::from(32 + role as u8) / 100.,role as u16);
        let ch = generated.channel(id).unwrap();
        assert_eq!((ch.volume, ch.mixer_track), expected);
        command(&mut a, Hit::Apply);
        let ch = a.state.project.channel(id).unwrap();
        assert_eq!((ch.volume,ch.mixer_track), expected);
        let export_player = |a: &App, name: &str| {
            let mut isolated = app();
            *isolated.state.project = a.state.project.clone();
            for ch in &mut isolated.state.project.channels { ch.enabled = ch.index == id; }
            let file = output().join(format!("mix-{name}.lmn"));
            isolated.save_to(file.clone());
            render(&file, &file.with_extension("wav"), 1.)
        };
        if role == 0 { assert!(export_player(&a,"audible") > 1e-4); }
        command(&mut a, Hit::PlayerVolume(0));
        command(&mut a, Hit::Apply);
        assert_eq!(a.state.project.channel(id).unwrap().volume,0.);
        if role == 0 { assert!(export_player(&a,"muted") < 1e-7); }
    }
    let file=output().join("player-mix.lmn");
    a.save_to(file.clone());
    let mut b=app();
    b.open(file); b.act(Action::PlArranger);
    for role in 0..PLAYERS {
        command(&mut b,Hit::Role(role));
        assert_eq!(form(&b).player_volume(&b.state.project),0);
        assert_eq!(form(&b).player_route(&b.state.project),Some(role as u16));
    }
}

#[test]
fn arranger_clip_and_chord_tools_use_contextual_edges_and_body() {
    use crate::{app::Cursor,dialog::DHit,playlist::{PlTool,Snap as GridSnap},snap::EditorSnap};
    use chord_chart::{Hit as C,Source};
    use winit::keyboard::Key;

    let mut a=app();
    a.state.playlist.snap=EditorSnap::Grid(GridSnap::Beat);
    a.act(Action::PlArranger);
    command(&mut a,Hit::PackLater);
    command(&mut a,Hit::Role(1));
    command(&mut a,Hit::AddSection);
    command(&mut a,Hit::SongViewport(0,8));
    let bar=form(&a).bar;
    let initial_sections=form(&a).cfg.ranges(bar);
    command(&mut a,Hit::Chart(C::Select(bar)));
    command(&mut a,Hit::Chart(C::Add(Source::Chord)));
    let mut canvas=os_ui::Canvas::new(1300,850,1.).unwrap();
    let rect=|a:&App,hit|a.hits.iter().find(|h|h.action==Action::Dlg(DHit::Arranger(hit))).expect("timeline hit").rect;
    let key=|a:&mut App,letter:&str|a.key(&Key::Character(letter.into()),false,false);
    let drag=|a:&mut App,x,y,to|{a.mouse_move(x,y);a.mouse_down();a.mouse_move(to,y);a.mouse_up();};
    let click=|a:&mut App,x,y|{a.mouse_move(x,y);a.mouse_down();a.mouse_up();};
    let ranges=|a:&App|chord_chart::data(&a.state.project).iter().map(|c|(c.tick,c.end())).collect::<Vec<_>>();
    let edge=|at,left|Hit::Chart(C::Edge(at,left));
    let grab=||Cursor::Playlist(PlTool::Draw,crate::playlist_tools::GRAB);

    a.paint(&mut canvas,None);
    let lane=rect(&a,Hit::Chart(C::Span(0,8*bar)));
    let px=|t:u32| lane.x+lane.w*t as f32/(8*bar) as f32;
    let half=lane.w/16.;
    key(&mut a,"c");
    let left=rect(&a,edge(bar,true));
    a.mouse_move(left.cx(),left.cy());
    assert_eq!(a.cursor(),Cursor::EwResize);
    drag(&mut a,left.cx(),left.cy(),left.cx()-half);
    assert_eq!(ranges(&a),vec![(bar/2,2*bar)]);

    a.paint(&mut canvas,None);
    let right=rect(&a,edge(bar/2,false));
    key(&mut a,"b");
    drag(&mut a,right.cx(),right.cy(),right.cx()+half);
    assert_eq!(ranges(&a),vec![(bar/2,5*bar/2)]);
    a.paint(&mut canvas,None);
    let right=rect(&a,edge(bar/2,false));
    drag(&mut a,right.cx(),right.cy(),right.cx()-half);
    assert_eq!(ranges(&a),vec![(bar/2,2*bar)]);
    assert_eq!(form(&a).cfg.ranges(bar),initial_sections);

    a.paint(&mut canvas,None);
    let body=rect(&a,Hit::Chart(C::Source(Source::Block(bar/2))));
    key(&mut a,"c");
    a.mouse_move(body.cx(),body.cy());
    assert_eq!(a.cursor(),grab());
    drag(&mut a,body.cx(),body.cy(),body.cx()+half);
    assert_eq!(ranges(&a),vec![(bar,5*bar/2)]);
    a.paint(&mut canvas,None);
    click(&mut a,px(2*bar),lane.cy());
    assert_eq!(ranges(&a),vec![(bar,2*bar),(2*bar,5*bar/2)]);
    assert_eq!(chord_chart::data(&a.state.project)[0].symbol,chord_chart::data(&a.state.project)[1].symbol);
    command(&mut a,Hit::Chart(C::Undo));
    assert_eq!(ranges(&a),vec![(bar,5*bar/2)]);
    command(&mut a,Hit::Chart(C::Redo));

    command(&mut a,Hit::Chart(C::Key(5)));
    a.paint(&mut canvas,None);
    key(&mut a,"b");
    a.mouse_move(px(3*bar),lane.cy());
    assert!(matches!(a.cursor(),Cursor::Playlist(PlTool::Paint,_)));
    drag(&mut a,px(3*bar),lane.cy(),px(5*bar));
    assert_eq!(ranges(&a),vec![(bar,2*bar),(2*bar,5*bar/2),(3*bar,4*bar),(4*bar,5*bar),(5*bar,6*bar)]);
    assert_eq!(form(&a).cfg.ranges(bar),initial_sections);

    a.paint(&mut canvas,None);
    key(&mut a,"e");
    let small=rect(&a,Hit::Chart(C::Source(Source::Block(2*bar))));
    click(&mut a,small.cx(),small.cy());
    a.shift=true;key(&mut a,"z");a.shift=false;
    let (start,end)=form(&a).chord_editor.zoom.unwrap();
    assert!(end-start<bar && start<2*bar && end>5*bar/2);
    a.paint(&mut canvas,None);
    let focused=rect(&a,Hit::Chart(C::Source(Source::Block(2*bar))));
    assert!(focused.w>lane.w/2.);
    a.mouse_move(focused.cx(),focused.cy());a.wheel(0.,1.,false,true);
    let (za,zb)=form(&a).chord_editor.zoom.unwrap();
    assert!(zb-za<end-start);
    command(&mut a,Hit::ScrollSong(1));
    let (pa,pb)=form(&a).chord_editor.zoom.unwrap();
    assert!(pa>za);
    assert_eq!(pb-pa,zb-za);
    command(&mut a,Hit::FitSong);
    assert!(form(&a).chord_editor.zoom.is_none());

    command(&mut a,Hit::SongViewport(0,8));
    a.paint(&mut canvas,None);
    let right=rect(&a,Hit::ClipEdge(0,false));
    a.mouse_move(right.cx(),right.cy());
    assert!(matches!(a.cursor(),Cursor::Playlist(PlTool::Select,_)));
    key(&mut a,"c");
    assert_eq!(a.cursor(),Cursor::EwResize);
    drag(&mut a,right.cx(),right.cy(),right.cx()+half);
    assert_eq!(form(&a).cfg.ranges(bar)[0].1,initial_sections[0].1+bar/2);
    a.paint(&mut canvas,None);
    let left=rect(&a,Hit::ClipEdge(0,true));
    key(&mut a,"b");
    drag(&mut a,left.cx(),left.cy(),left.cx()+half);
    assert_eq!(form(&a).cfg.ranges(bar)[0].0,initial_sections[0].0+bar/2);
    assert_eq!(ranges(&a).len(),5);

    let saved=ranges(&a);
    let path=output().join("arranger-chord-tools.lmn");
    a.save_to(path.clone());
    let mut b=app();b.open(path);
    assert_eq!(ranges(&b),saved);
}

#[test]
fn native_arranger_tool_keys_switch_cursors_with_typing_enabled() {
    use crate::{app::Cursor,dialog::DHit,playlist::PlTool};
    use winit::keyboard::{Key,KeyCode};

    let mut a=app();
    if !a.typing_on() {a.act(Action::Typing);}
    assert!(a.typing_on());
    a.act(Action::PlArranger);
    command(&mut a,Hit::PackLater);
    command(&mut a,Hit::Role(1));
    command(&mut a,Hit::AddSection);
    let key=|a:&mut App,letter:&str,code| crate::key_pressed(a,&Key::Character(letter.into()),Some(code),false,false);
    let mut canvas=os_ui::Canvas::new(1300,850,1.).unwrap();
    let clip=|a:&App|a.hits.iter().find(|h|h.action==Action::Dlg(DHit::Arranger(Hit::PickSection(0)))).unwrap().rect;
    a.paint(&mut canvas,None);
    let at=clip(&a);
    a.mouse_move(at.cx(),at.cy());
    key(&mut a,"e",KeyCode::KeyE);
    assert!(form(&a).select_tool);
    assert!(matches!(a.cursor(),Cursor::Playlist(PlTool::Select,_)));
    key(&mut a,"b",KeyCode::KeyB);
    assert_eq!(form(&a).extra_tool,Some(PlTool::Paint));
    assert!(matches!(a.cursor(),Cursor::Playlist(PlTool::Draw,crate::playlist_tools::GRAB)));
    a.paint(&mut canvas,None);
    assert!(a.hits.iter().any(|h|h.action==Action::Dlg(DHit::Arranger(Hit::TimelineTool(PlTool::Paint))) && h.hint=="Brush (B)"));

    // The Chord Chart and its keyboard focus must not discard clip tool commands.
    command(&mut a,Hit::PlayerTab(PlayerTab::Chart));
    assert!(form(&a).chord_editor_focused());
    key(&mut a,"c",KeyCode::KeyC);
    assert!(form(&a).slicing());
    assert!(matches!(a.cursor(),Cursor::Playlist(PlTool::Draw,crate::playlist_tools::GRAB)));
    key(&mut a,"b",KeyCode::KeyB);
    assert_eq!(form(&a).extra_tool,Some(PlTool::Paint));
    command(&mut a,Hit::Menu(Some(Picker::ClipTools)));
    key(&mut a,"e",KeyCode::KeyE);
    assert!(form(&a).select_tool);
    assert!(!form(&a).menu_open());

    command(&mut a,Hit::PlayerTab(PlayerTab::Styles));
    command(&mut a,Hit::SearchCaret(0));
    key(&mut a,"b",KeyCode::KeyB);
    assert!(form(&a).styles_open());
    assert!(form(&a).select_tool);
    assert!(a.typing_on());
    a.focus_arranger(false);
    key(&mut a,"c",KeyCode::KeyC);
    assert!(form(&a).select_tool);
    a.typing_key(KeyCode::KeyC,false,false,false);
}
#[test]
fn timeline_marquee_and_playlist_clip_shortcuts() {
    use winit::keyboard::{Key,NamedKey};
    use crate::dialog::DHit;
    let mut a=app();
    a.act(Action::PlArranger);
    command(&mut a,Hit::PackLater);
    for _ in 0..3 { command(&mut a,Hit::AddSection); }
    tick(&mut a);
    let mut surface=os_ui::Canvas::new(1500,900,1.).unwrap();
    a.paint(&mut surface,None);
    let rect=|a:&App,h| a.hits.iter().rev().find(|e|e.action==Action::Dlg(DHit::Arranger(h))).unwrap().rect;
    let key=|a:&mut App,k:&str,ctrl:bool|a.key(&Key::Character(k.into()),ctrl,false);
    let tool=rect(&a,Hit::SelectTool);
    a.mouse_move(tool.cx(),tool.cy());a.mouse_down();a.mouse_up();
    assert!(form(&a).select_tool);
    let (first,second)=(rect(&a,Hit::PickSection(0)),rect(&a,Hit::PickSection(1)));
    a.mouse_move(first.cx(),first.cy());a.mouse_down();
    a.mouse_move(second.cx(),second.cy());a.mouse_up();
    assert_eq!(form(&a).clip_selection(),3);
    a.shift=true;key(&mut a,"i",false);a.shift=false;
    assert_eq!(form(&a).clip_selection(),4);
    key(&mut a,"a",true);
    assert_eq!(form(&a).clip_selection(),7);
    key(&mut a,"d",true);
    a.key(&Key::Named(NamedKey::Delete),false,false);
    assert_eq!(form(&a).cfg.sections.len(),3);
    for i in [0,2] {
        a.shift=true;
        let r=rect(&a,Hit::PickSection(i));
        a.mouse_move(r.cx(),r.cy());a.mouse_down();a.mouse_up();
        a.shift=false;
    }
    assert_eq!(form(&a).clip_selection(),5);
    a.shift=true;key(&mut a,"g",false);a.shift=false;
    let group=form(&a).cfg.sections[0].clip_group.unwrap();
    assert_eq!(form(&a).cfg.sections[2].clip_group,Some(group));
    assert_eq!(form(&a).cfg.sections[1].clip_group,None);
    key(&mut a,"b",true);
    let groups:Vec<_>=form(&a).cfg.sections.iter().map(|s|s.clip_group).collect();
    assert_eq!(groups[3],groups[4]);assert_ne!(groups[0],groups[3]);
    key(&mut a,"z",true);
    a.key(&Key::Character("g".into()),false,true);
    assert!(form(&a).cfg.sections.iter().all(|s|s.clip_group.is_none()));
    key(&mut a,"c",true);
    let before=form(&a).cfg.ranges(form(&a).bar);
    key(&mut a,"x",true);
    assert_eq!(form(&a).cfg.ranges(form(&a).bar),vec![before[1]]);
    key(&mut a,"v",true);
    assert_eq!(form(&a).cfg.ranges(form(&a).bar),before);
    assert_eq!(form(&a).clip_selection(),5);
    key(&mut a,"b",true);
    assert_eq!(form(&a).cfg.sections.len(),5);
    assert_eq!(form(&a).clip_selection(),24);
    key(&mut a,"z",true);
    assert_eq!(form(&a).cfg.sections.len(),3);
    assert_eq!(form(&a).clip_selection(),5);
    key(&mut a,"p",false);
    let bar=form(&a).bar;
    a.paint(&mut surface,None);
    let first=rect(&a,Hit::PickSection(0));
    let second=rect(&a,Hit::PickSection(1));
    let dx=(second.x-first.x)*bar as f32/(before[1].0-before[0].0) as f32;
    let drag=|a:&mut App,copy| {
        a.shift=copy;
        a.mouse_move(first.cx(),first.cy());a.mouse_down();
        a.mouse_move(first.cx()+dx,first.cy());a.mouse_up();
        a.shift=false;
    };
    drag(&mut a,true);
    let copied=form(&a).cfg.ranges(bar);
    assert!(copied.iter().any(|r|r.0==before[0].0));
    assert!(copied.iter().any(|r|r.0==before[2].0+bar));
    key(&mut a,"z",true);
    assert_eq!(form(&a).cfg.ranges(bar),before);
    a.paint(&mut surface,None);
    drag(&mut a,false);
    let moved=form(&a).cfg.ranges(bar);
    assert_eq!(moved[0].0,before[0].0+bar);
    assert_eq!(moved.last().unwrap().0,before[2].0+bar);
    key(&mut a,"a",true);
    key(&mut a,"x",true);
    assert!(form(&a).cfg.no_parts);
    key(&mut a,"v",true);
    assert_eq!(form(&a).cfg.ranges(bar),moved);
    let pitch=|a:&App| {
        let f=form(a); let p=generation(a,f).unwrap(); let s=f.settings_in(&p).unwrap();
        let link=s.links.iter().find(|l|l.section==0 && l.role==0).unwrap();
        p.pattern(link.number).unwrap().notes[0].key
    };
    let initial=pitch(&a);
    a.key(&Key::Named(NamedKey::ArrowUp),false,true);
    assert_eq!(pitch(&a),initial+1);
    key(&mut a,"z",true);
    assert_eq!(pitch(&a),initial);
    let file=output().join("timeline-multiselect.lmn");
    a.save_to(file.clone());
    let mut b=app();b.open(file);b.act(Action::PlArranger);
    assert_eq!(form(&b).cfg.ranges(bar),moved);
    key(&mut b,"a",true);
    b.shift=true;key(&mut b,"g",false);b.shift=false;
    let group=form(&b).cfg.sections[0].clip_group.unwrap();
    command(&mut b,Hit::Apply);
    assert!(b.state.project.arrangement().unwrap().clips.iter().all(|c|c.group()==group));
    let applied=output().join("timeline-multiselect-applied.lmn");
    b.save_to(applied.clone());
    assert!(render(&applied,&output().join("timeline-multiselect-applied.wav"),6.)>0.0001);
    key(&mut a,"t",false);
    assert_eq!(form(&a).extra_tool,Some(pl::PlTool::Mute));
    a.paint(&mut surface,None);
    let clip=rect(&a,Hit::PickSection(0));
    a.mouse_move(clip.cx(),clip.cy());a.mouse_down();a.mouse_up();
    assert!(form(&a).cfg.sections[0].clip_muted);
    let preview=generation(&a,form(&a)).unwrap();
    assert!(preview.arrangement().unwrap().clips.iter().any(|c|c.muted && c.position==moved[0].0));
    key(&mut a,"z",true);
    assert!(!form(&a).cfg.sections[0].clip_muted);
    key(&mut a,"d",false);
    a.mouse_move(clip.cx(),clip.cy());a.mouse_down();a.mouse_up();
    assert_eq!(form(&a).cfg.sections.len(),moved.len()-1);
    key(&mut a,"z",true);
    assert_eq!(form(&a).cfg.ranges(bar),moved);
}

fn finish_quick(app: &mut App) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(40);
    while app.state.playlist.arranger_pending.is_some() {
        tick(app);
        assert!(std::time::Instant::now() < deadline, "Clip analysis timed out");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn clip_players_follow_recording_without_opening_and_reopen_for_edits() {
    let mut a = app();
    let dir = output();
    let wav = dir.join("guitar.wav");
    guitar(&wav);
    let offset = a.state.project.bar_ticks() * 2;
    pl::import_audio_clip(&mut a.state, wav.to_str().unwrap(), 0, offset).unwrap();
    let source = pl::clips(&a.state)[0].clone();
    let baseline = a.state.project.channels.len();
    let history = a.state.history.len();
    for role in 0..PLAYERS {
        pl::run(&mut a, pl::Cmd::ArrangerFromClip(0, 1 << role));
        assert!(a.state.dialogs.is_empty());
    }
    finish_quick(&mut a);
    eprintln!("Quick result {:?}", a.state.message);
    assert!(a.state.dialogs.is_empty());
    assert_eq!(a.state.history.len(), history + PLAYERS);
    assert_eq!(a.state.project.channels.len(), baseline + PLAYERS);
    assert!(a.state.project.arrangement().unwrap().timeline.chords.is_empty());
    assert!(pl::clips(&a.state).contains(&source));
    let mut drums = 0;
    for role in 0..PLAYERS {
        let cfg = playlist_player(&a.state.project, role).unwrap();
        assert_eq!(cfg.ranges(a.state.project.bar_ticks()), [(source.position, source.end())]);
        assert_eq!(cfg.links.len(), 1);
        let link = &cfg.links[0];
        let pattern = a.state.project.pattern(link.number).unwrap();
        assert!(!pattern.notes.is_empty());
        assert_eq!(pattern.length, Some(source.length));
        assert!(pattern.notes.iter().all(|n| n.position < source.length));
        assert!(cfg.sections[0].direction.strength[role] > 0);
        let clip = pl::clips(&a.state).iter().find(|c| link.matches(c)).unwrap();
        assert_eq!((clip.position, clip.end()), (source.position, source.end()));
        assert_ne!(clip.track, source.track);
        if role == 0 { drums = link.number; }
        if role == 1 {
            let roots: Vec<_> = pattern.notes.iter().map(|n| (n.position, n.key % 12)).collect();
            eprintln!("Bass pitch classes {roots:?}");
            assert!(roots.iter().any(|&(t, pc)| t < source.length / 5 && pc == 9));
            assert!(roots.iter().any(|&(t, pc)| t >= source.length / 2 && pc == 7));
        }
    }
    history::undo(&mut a.state).unwrap();
    assert!(playlist_player(&a.state.project, 4).is_none());
    assert_eq!(a.state.project.channels.len(), baseline + 4);
    history::redo(&mut a.state).unwrap();
    assert!(playlist_player(&a.state.project, 4).is_some());
    let file = dir.join("quick.lmn");
    a.save_to(file.clone());
    let mut b = app();
    b.open(file.clone());
    b.sync_wrapped();
    b.act(Action::PlArranger);
    assert_eq!(form(&b).edit_role, 4);
    command(&mut b, Hit::Close);
    let index = pl::clips(&b.state).iter().position(|c| c.source == ClipSource::Pattern(drums)).unwrap();
    pl::run(&mut b, pl::Cmd::EditArranger(index));
    finish_guide(&mut b);
    assert_eq!(form(&b).edit_role, 0);
    assert_eq!(form(&b).cfg.links[0].number, drums);
    command(&mut b, Hit::Workbench(workbench::Hit::Open));
    command(&mut b, Hit::Workbench(workbench::Hit::Guide));
    let mut canvas = os_ui::Canvas::new(1200, 820, 1.).unwrap();
    b.paint(&mut canvas, None);
    let target = Action::Dlg(crate::dialog::DHit::Arranger(Hit::Workbench(workbench::Hit::Cell(3, 0))));
    let cell = b.hits.iter().find(|h| h.action == target).unwrap_or_else(|| {
        panic!("Guide cell missing. Welcome {}, packs {}, open {}, hits {}",
            form(&b).welcome, form(&b).packs_page, form(&b).workbench.open, b.hits.len())
    }).rect;
    b.mouse_move(cell.cx(), cell.cy());
    b.mouse_down();
    b.mouse_up();
    command(&mut b, Hit::Workbench(workbench::Hit::Search));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while form(&b).workbench.matches.is_empty() {
        tick(&mut b);
        assert!(std::time::Instant::now() < deadline, "No rhythm matches for guitar");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(form(&b).player_tab == PlayerTab::Styles);
    let best = form(&b).workbench.matches[0].index;
    let (matched, fill) = workbench::matched_pattern(&b, form(&b), best).unwrap();
    assert!(!fill && !matched.notes.is_empty());
    command(&mut b, Hit::Apply);
    assert_eq!(pl::clips(&b.state).len(), PLAYERS + 1);
    assert!(render(&file, &dir.join("quick.wav"), 12.) > 0.001);
}

/// A song without a free mixer insert, such as one started without tracks: every new player gets one of its own, and one
/// step back takes it all away again (GitHub #8).
#[test]
fn players_get_their_own_mixer_insert_when_none_is_free() {
    let dir = output();
    let wav = dir.join("guitar-no-inserts.wav");
    guitar(&wav);
    for (from_clip, mask) in [(true, 8u8), (true, 31), (false, 8)] {
        let mut a = app();
        a.start_no_tracks();
        a.set_design(os_theme::design::Design::Lemon, false);
        let insert = crate::new_tracks::record_track(&mut a, Some("Guitar")).unwrap();
        pl::import_audio_clip(&mut a.state, wav.to_str().unwrap(), 0, 0).unwrap();
        assert_eq!(crate::bounce_route::available_inserts(&a.state).count(), 0);
        let (before, steps, selected) = (a.state.project.clone(), a.state.history.len(), a.state.selected_mixer);
        if from_clip {
            pl::run(&mut a, pl::Cmd::ArrangerFromClip(0, mask));
            finish_quick(&mut a);
        } else {
            pl::run(&mut a, pl::Cmd::Arranger(0, mask));
            assert!(!a.state.dialogs.is_empty(), "the track menu opens the Arranger");
            finish_guide(&mut a);
            command(&mut a, Hit::Apply);
        }
        let players = mask.count_ones() as usize;
        let what = format!("clip {from_clip}, players {mask:05b}: {:?}", a.state.message);
        assert_eq!(a.state.history.len(), steps + 1, "{what}");
        let new: Vec<_> = a.state.project.channels[before.channels.len()..].to_vec();
        assert_eq!(new.len(), players, "{what}");
        let routes: std::collections::BTreeSet<_> = new.iter().map(|c| c.mixer_track).collect();
        assert_eq!(routes.len(), players, "an insert for each: {what}");
        assert!(!routes.contains(&insert) && routes.iter().all(|&n| n > 0 && n <= crate::mixer::inserts(&a.state)), "{routes:?} {what}");
        assert_eq!(crate::mixer::inserts(&a.state), insert + players as u16, "no insert more than needed: {what}");
        assert!(a.state.project.mixer.iter().enumerate().all(|(i, m)| usize::from(m.index) == i));
        assert_eq!(a.state.selected_mixer, selected);
        let rows: std::collections::BTreeSet<_> = pl::clips(&a.state).iter().map(|c| c.track).collect();
        assert_eq!(rows.len(), 1 + players, "{what}");
        assert!(rows.iter().all(|&r| r < pl::track_count(&a.state)), "the new tracks are seen");
        if from_clip {
            let file = dir.join(format!("no-inserts-{mask}.lmn"));
            a.save_to(file.clone());
            assert!(render(&file, &dir.join("no-inserts.wav"), 6.) > 0.001);
        }
        history::undo(&mut a.state).unwrap();
        assert_eq!(a.state.project.mixer, before.mixer, "one step back: {what}");
        assert_eq!((a.state.project.channels.len(), pl::clips(&a.state).len()), (before.channels.len(), 1));
        history::redo(&mut a.state).unwrap();
        assert_eq!(crate::mixer::inserts(&a.state), insert + players as u16);
        assert_eq!(a.state.project.channels[before.channels.len()..].iter().map(|c| c.mixer_track).collect::<std::collections::BTreeSet<_>>(), routes);
    }
}

#[test]
fn single_drummer_matches_one_groove_across_long_guitar_take() {
    let mut a = app();
    let dir = output();
    let wav = dir.join("long-guitar.wav");
    guitar(&wav);
    let mut data = std::fs::read(&wav).unwrap();
    let pcm = data[44..].to_vec();
    for _ in 1..6 { data.extend_from_slice(&pcm); }
    let bytes = data.len() as u32;
    data[4..8].copy_from_slice(&(bytes - 8).to_le_bytes());
    data[40..44].copy_from_slice(&(bytes - 44).to_le_bytes());
    std::fs::write(&wav, data).unwrap();
    let bar = a.state.project.bar_ticks();
    pl::import_audio_clip(&mut a.state, wav.to_str().unwrap(), 0, bar).unwrap();
    let source = pl::clips(&a.state)[0].clone();
    assert_eq!(source.length, 24 * bar);
    pl::arr_mut(&mut a.state).markers.push(TimeMarker::new(8 * bar, "Chorus"));
    pl::run(&mut a, pl::Cmd::ArrangerFromClip(0, 1));
    finish_quick(&mut a);
    let cfg = playlist_player(&a.state.project, 0).expect("drummer");
    assert_eq!(cfg.ranges(bar), [(source.position, source.end())]);
    assert_eq!(cfg.clip_guides.len(),1);
    assert_eq!(cfg.links.len(), 1);
    let id = cfg.sections[0].direction.rhythm_id.as_deref().unwrap();
    assert!(!performance::rhythm(Some(id)).unwrap().is_fill);
    let pattern = a.state.project.pattern(cfg.links[0].number).unwrap().clone();
    assert_eq!(pattern.length, Some(source.length));
    assert!(pattern.notes.iter().any(|n| n.position > 23 * bar));
    let crashes = pattern.notes.iter().filter(|n| matches!(n.key, 49 | 52 | 55 | 57)).count();
    let snares: Vec<_> = pattern.notes.iter()
        .filter(|n| midi::drum_piece(n.key) == 38)
        .map(|n| n.position)
        .collect();
    let spacing = snares.windows(2).map(|p| p[1] - p[0]).min().unwrap();
    assert!(spacing >= bar / 8, "Double snare on the guitar guide");
    eprintln!("Matched {id}, {crashes} crashes over 24 bars, minimum snare spacing {spacing} ticks");
    assert_eq!(crashes, 0);
    let voice = |i| pattern.notes.iter().filter(|n| n.position / bar == i).map(|n| n.key).collect::<Vec<_>>();
    let mut keys = voice(0);
    keys.sort_unstable();
    for i in 1..24 {
        let mut next = voice(i);
        next.sort_unstable();
        assert_eq!(next, keys, "Unexpected variation in bar {}", i + 1);
    }
    assert!(pattern.notes.iter().all(|n| n.position + n.length <= source.length));
    assert_eq!(pl::clips(&a.state).len(), 2);
    history::undo(&mut a.state).unwrap();
    assert_eq!(pl::clips(&a.state), std::slice::from_ref(&source));
    history::redo(&mut a.state).unwrap();
    let file = dir.join("one-drummer.lmn");
    a.save_to(file.clone());
    let mut b = app();
    b.open(file);
    let saved = playlist_player(&b.state.project, 0).unwrap();
    assert_eq!(saved.links.len(), 1);
    assert_eq!(saved.sections[0].direction.rhythm_id.as_deref(), Some(id));
    assert_eq!(b.state.project.pattern(saved.links[0].number), Some(&pattern));
    assert_eq!(b.state.project.arrangement().unwrap().markers[0].name, "Chorus");
}

#[test]
fn drummer_repeating_midi_accents_are_not_section_changes() {
    let mut a = app();
    a.act(Action::PlArranger);
    command(&mut a, Hit::PackLater);
    command(&mut a, Hit::AddSection);
    let id = "gmd/drummer3/session1/43_rock_120_beat_4-4.mid";
    assert!(performance::rhythm(Some(id)).unwrap().hits().iter().any(|e| e[1] == 55));
    let Body::Arranger(f) = &mut a.state.dialogs.last_mut().unwrap().body else { panic!() };
    f.cfg.sections[0].bars = 8;
    f.cfg.sections[0].name = "Drums".into();
    f.cfg.sections[0].direction.rhythm_id = Some(id.into());
    let p = generation(&a, form(&a)).unwrap();
    let cfg = playlist_player(&p, 0).unwrap();
    let notes = &p.pattern(cfg.links[0].number).unwrap().notes;
    let bar = p.bar_ticks();
    let crashes = notes.iter().filter(|n| matches!(n.key, 49 | 52 | 55 | 57)).count();
    assert_eq!(p.pattern(cfg.links[0].number).unwrap().length, Some(8 * bar));
    eprintln!("Repeated {id}, {crashes} crash notes in 8 bars");
    assert_eq!(crashes, 0);
    for i in 0..8 {
        assert!(notes.iter().any(|n| n.position / bar == i && n.key == 36));
    }
}

#[test]
fn single_drummer_reacts_to_rhythm_not_section_count() {
    let a = band_midi();
    let bar = a.state.project.bar_ticks();
    let clip = &pl::clips(&a.state)[0];
    let select = |steps: &[u32]| {
        let mut g = guide::Guide::default();
        for i in 0..10 {
            for &step in steps {
                g.accents.push(i * bar + bar * step / 16);
            }
        }
        g.by_track.insert(clip.track, g.accents.clone());
        let plan = band_plan::drummer(&a.state, clip, &g, 0, 1).unwrap();
        assert_eq!(plan.len(), 1);
        plan[0].groove.clone().unwrap()
    };
    assert_ne!(select(&[0, 4, 8, 12]), select(&[0, 3, 6, 10, 12, 14]));
}

#[test]
fn quick_clip_checks_changes_and_keeps_disjoint_placements() {
    let mut a = app();
    let wav = output().join("guide.wav");
    guitar(&wav);
    pl::import_audio_clip(&mut a.state, wav.to_str().unwrap(), 0, 0).unwrap();
    pl::run(&mut a, pl::Cmd::ArrangerFromClip(0, 1));
    pl::arr_mut(&mut a.state).clips[0].position += 32;
    finish_quick(&mut a);
    assert_eq!(pl::clips(&a.state).len(), 1);
    let bar = a.state.project.bar_ticks();
    let mut later = pl::clips(&a.state)[0].clone();
    later.position += bar * 10;
    pl::arr_mut(&mut a.state).clips.push(later);
    pl::run(&mut a, pl::Cmd::ArrangerFromClip(1, 1));
    finish_quick(&mut a);
    let first = playlist_player(&a.state.project, 0).unwrap();
    let old = a.state.project.pattern(first.links[0].number).unwrap().clone();
    pl::run(&mut a, pl::Cmd::ArrangerFromClip(0, 1));
    finish_quick(&mut a);
    let cfg = playlist_player(&a.state.project, 0).unwrap();
    assert_eq!(cfg.links.len(), 2);
    assert_eq!(a.state.project.pattern(old.number), Some(&old));
    assert_eq!(cfg.ranges(bar)[1].0, 32 + 10 * bar);
    pl::run(&mut a, pl::Cmd::ArrangerFromClip(0, 1));
    finish_quick(&mut a);
    assert_eq!(pl::clips(&a.state).len(), 4);
    a.act(Action::PlArranger);
    assert_eq!(form(&a).edit_role, 0);
    assert_eq!(form(&a).cfg.links.len(), 2);
}

#[test]
fn quick_midi_follows_clicked_chords_through_partial_last_bar_and_visibility() {
    let mut a = app();
    let bar = a.state.project.bar_ticks();
    let len = 19 * bar + bar / 2;
    let start = 2 * bar;
    let guides = [(1u16, 49u16), (2, 55)];
    for (number, root) in guides {
        let mut pattern = Pattern { number, length: Some(len), ..Pattern::default() };
        for time in (0..len).step_by((bar / 2) as usize) {
            for interval in [0, 4, 7] {
                pattern.notes.push(Note {
                    key: root + interval,
                    velocity: 100,
                    length: bar / 2,
                    ..Note::step(4, time)
                });
            }
        }
        if number == 1 { a.state.project.patterns[0] = pattern; }
        else { a.state.project.patterns.push(pattern); }
        pl::arr_mut(&mut a.state).clips.push(Clip::new(start, len, 0, ClipSource::Pattern(number)));
    }
    pl::run(&mut a, pl::Cmd::ArrangerFromClip(0, 2));
    assert!(a.state.dialogs.is_empty());
    a.act(Action::PlArranger);
    finish_quick(&mut a);
    finish_guide(&mut a);
    assert!(!form(&a).welcome);
    assert_eq!(form(&a).edit_role, 1);
    let cfg = &form(&a).cfg;
    let ranges = cfg.ranges(bar);
    assert_eq!(ranges.len(), 3);
    assert_eq!(ranges[0].0, start);
    assert_eq!(ranges.last().unwrap().1, start + len);
    assert!(ranges.windows(2).all(|pair| pair[0].1 == pair[1].0));
    assert_eq!(cfg.links.len(), 3);
    assert_eq!(form(&a).guide.chords.iter().find_map(|c| music::pitch(&c.symbol)).unwrap().0, 1);
    for link in &cfg.links {
        let p = a.state.project.pattern(link.number).unwrap();
        assert_eq!(p.notes[0].key % 12, 1);
    }
    command(&mut a, Hit::Close);
    let before = pl::clips(&a.state).to_vec();
    crate::settings_file::set_flag(QUICK_VISIBLE, false);
    pl::run(&mut a, pl::Cmd::ArrangerFromClip(0, 1));
    crate::settings_file::set_flag(QUICK_VISIBLE, true);
    assert!(a.arranger_open());
    assert_eq!(pl::clips(&a.state), before);
}

fn band_hit(a: &mut App, action: band::Action) {
    command(a, Hit::Band(action));
    if a.arranger_open()
        && let Some(view) = &form(a).band
        && !view.message.is_empty()
    {
        eprintln!("{action:?} {}", view.message);
    }
}
fn band_midi() -> App {
    let mut a = app();
    let bar = a.state.project.bar_ticks();
    let mut pattern = Pattern {
        number: 1,
        length: Some(bar * 10),
        ..Default::default()
    };
    for time in (0..bar * 10).step_by((bar / 2) as usize) {
        for key in [48, 52, 55] {
            pattern.notes.push(Note {
                key,
                length: bar / 2,
                velocity: 95,
                ..Note::step(4, time)
            });
        }
    }
    a.state.project.patterns[0] = pattern;
    let arr = pl::arr_mut(&mut a.state);
    arr.clips
        .push(Clip::new(0, bar * 10, 0, ClipSource::Pattern(1)));
    arr.markers.push(TimeMarker::new(0, "Verse"));
    arr.markers.push(TimeMarker::new(bar * 6, "Chorus"));
    a
}
#[test]
fn band_playlist_atomic_markers_preview_locks_and_reopen() {
    use band::{Action as B, Op};
    let mut a = band_midi();
    let bar = a.state.project.bar_ticks();
    let history = a.state.history.done();
    let guide = a.state.project.patterns[0].clone();
    pl::run(&mut a, pl::Cmd::ArrangerFromClip(0, 31));
    finish_quick(&mut a);
    eprintln!("Band result {:?}", a.state.message);
    assert!(!a.arranger_open());
    assert_eq!(a.state.history.done(), history + 1);
    let get = |a: &App, r| playlist_player(&a.state.project, r).unwrap();
    let take = |a: &App, r, i: usize| {
        a.state
            .project
            .pattern(get(a, r).links[i].number)
            .unwrap()
            .clone()
    };
    let mut routes = std::collections::BTreeSet::new();
    for r in 0..5 {
        let cfg = get(&a, r);
        assert_eq!(cfg.ranges(bar), vec![(0, bar * 6), (bar * 6, bar * 10)]);
        assert_eq!(cfg.sections[1].name, "Chorus");
        let p = take(&a, r, 0);
        routes.insert(
            a.state
                .project
                .channel(p.notes.first().unwrap().channel)
                .unwrap()
                .mixer_track,
        );
    }
    assert_eq!(routes.len(), 5);
    assert_eq!(a.state.playlist.sel.len(), 10);
    history::undo(&mut a.state).unwrap();
    assert_eq!(pl::clips(&a.state).len(), 1);
    history::redo(&mut a.state).unwrap();
    assert_eq!(pl::clips(&a.state).len(), 11);
    let snapshot = a.state.project.patterns.clone();
    pl::run(&mut a, pl::Cmd::ArrangerFromClip(0, 3));
    finish_quick(&mut a);
    assert_eq!(snapshot, a.state.project.patterns);
    assert_eq!(history + 1, a.state.history.done());
    a.act(Action::PlArranger);
    finish_guide(&mut a);
    command(&mut a, Hit::PlayerTab(PlayerTab::Overview));
    let mut canvas = os_ui::Canvas::new(1200, 820, 1.).unwrap();
    let click = |a: &mut App, canvas: &mut os_ui::Canvas, h| {
        a.paint(canvas, None);
        let hit = Action::Dlg(crate::dialog::DHit::Arranger(Hit::Band(h)));
        let rect = a
            .hits
            .iter()
            .find(|h| h.action == hit)
            .expect("band control")
            .rect;
        a.mouse_move(rect.cx(), rect.cy());
        a.mouse_down();
        a.mouse_up();
    };
    click(&mut a, &mut canvas, B::Open);
    let original = take(&a, 0, 0);
    let bass = take(&a, 1, 0);
    click(&mut a, &mut canvas, B::Choose(Op::Fill));
    let start = 5 * bar + bar / 2;
    band_hit(
        &mut a,
        B::Span(
            0,
            start,
            start + bar / 4,
            0,
            start + bar / 4,
            6 * bar,
            true,
            false,
        ),
    );
    band_hit(&mut a, B::Preview(1));
    assert_eq!(snapshot, a.state.project.patterns);
    band_hit(&mut a, B::Apply);
    let edited = take(&a, 0, 0);
    assert_ne!(original, edited);
    assert_eq!(bass, take(&a, 1, 0));
    let before = |p: &Pattern| {
        p.notes
            .iter()
            .filter(|n| n.position < start)
            .copied()
            .collect::<Vec<_>>()
    };
    assert_eq!(before(&original), before(&edited));
    band_hit(&mut a, B::Undo(false));
    assert_eq!(original, take(&a, 0, 0));
    band_hit(&mut a, B::Undo(true));
    assert_eq!(edited, take(&a, 0, 0));
    band_hit(&mut a, B::Choose(Op::Lock));
    band_hit(&mut a, B::Apply);
    assert_eq!(
        get(&a, 0).sections[0].direction.protected,
        [(start, 6 * bar)]
    );
    band_hit(&mut a, B::Choose(Op::Stop));
    band_hit(&mut a, B::Apply);
    assert_eq!(edited, take(&a, 0, 0));
    band_hit(&mut a, B::Choose(Op::Split));
    band_hit(
        &mut a,
        B::Span(0, bar, bar * 2, 0, bar, bar * 2, false, false),
    );
    band_hit(&mut a, B::Apply);
    for role in 0..5 {
        assert_eq!(get(&a, role).links.len(), 3);
    }
    assert_eq!(
        get(&a, 0).sections[1].direction.protected,
        [(start - bar, 5 * bar)]
    );
    band_hit(&mut a, B::Choose(Op::Duplicate));
    band_hit(
        &mut a,
        B::Span(0, bar * 6, bar * 7, 0, bar * 6, bar * 7, false, false),
    );
    band_hit(&mut a, B::Apply);
    for role in 0..5 {
        assert_eq!(get(&a, role).ranges(bar)[3], (bar * 10, bar * 14));
    }
    assert_eq!(a.state.project.pattern(1).unwrap(), &guide);
    band_hit(&mut a, B::Back);
    command(&mut a, Hit::Close);
    let file = output().join("band.lmn");
    a.save_to(file.clone());
    let mut b = app();
    b.open(file.clone());
    b.sync_wrapped();
    assert_eq!(
        get(&b, 0).sections[1].direction.protected,
        [(start - bar, 5 * bar)]
    );
    assert_eq!(get(&b, 4).links.len(), 4);
    assert!(render(&file, &output().join("band.wav"), 4.) > 0.001);
}
#[test]
fn band_custom_preset_audio_and_atomic_failure() {
    use band::Action as B;
    let mut a = app();
    let wav = output().join("guitar.wav");
    guitar(&wav);
    pl::import_audio_clip(&mut a.state, wav.to_str().unwrap(), 0, 0).unwrap();
    pl::run(&mut a, pl::Cmd::ArrangerBand(0, None));
    assert!(form(&a).band.as_ref().unwrap().setup);
    for r in [2, 3, 4] {
        band_hit(&mut a, B::Toggle(r));
    }
    band_hit(&mut a, B::Option(1, 0));
    band_hit(&mut a, B::Save);
    band_hit(&mut a, B::Back);
    assert!(!a.arranger_open());
    assert_eq!(pl::clips(&a.state).len(), 1);
    assert_eq!(band::names()[0].1, "My band");
    pl::run(&mut a, pl::Cmd::ArrangerBand(0, Some(0)));
    finish_quick(&mut a);
    eprintln!("Custom band {:?}", a.state.message);
    let bass = playlist_player(&a.state.project, 1).unwrap();
    assert_eq!(bass.sections[0].direction.techniques[1], 1);
    assert!(playlist_player(&a.state.project, 2).is_none());
    let mut b = band_midi();
    pl::run(&mut b, pl::Cmd::ArrangerFromClip(0, 2));
    finish_quick(&mut b);
    let prior = b.state.project.patterns.clone();
    pl::run(&mut b, pl::Cmd::ArrangerFromClip(0, 31));
    finish_quick(&mut b);
    assert!(playlist_player(&b.state.project, 0).is_none());
    assert_eq!(prior, b.state.project.patterns);
}

#[test]
fn band_template_picker_preserves_mixer_and_profile_visibility() {
    use band::Action as B;
    let mut a = app();
    *a.state.project = crate::app::mix_template_project();
    let wav = output().join("acoustic.wav");
    guitar(&wav);
    pl::import_audio_clip(&mut a.state, wav.to_str().unwrap(), 0, 0).unwrap();
    let mixer = a.state.project.mixer.clone();
    let track = |name: &str| {
        mixer
            .iter()
            .find(|t| t.name.as_deref() == Some(name))
            .unwrap()
            .index
    };
    let index = pl::clips(&a.state)
        .iter()
        .position(|c| matches!(c.source, ClipSource::Channel(_)))
        .unwrap();
    pl::run(&mut a, pl::Cmd::ArrangerBand(index, None));
    band_hit(&mut a, B::Option(3, 6));
    let dest = track("Main Vox");
    let Body::RoutePicker(p) = &mut a.state.dialogs.last_mut().unwrap().body else {
        panic!("missing mixer picker")
    };
    p.search.set("Main Vox");
    p.filter();
    assert!(p.shown.iter().any(|&i| p.tracks[i].index == dest));
    a.dialog_click(crate::dialog::DHit::RoutePick(dest));
    band_hit(&mut a, B::Option(3, 6));
    a.dialog_click(crate::dialog::DHit::Cancel);
    assert_eq!(format!("{:?}", a.state.project.mixer), format!("{mixer:?}"));
    band_hit(&mut a, B::Add);
    finish_quick(&mut a);
    eprintln!("Template result {:?}", a.state.message);
    for (r, name) in [
        (1, "Bass 1"),
        (2, "Keys/Piano"),
        (3, "Main Vox"),
        (4, "Acoustic Git"),
    ] {
        let cfg = playlist_player(&a.state.project, r).unwrap();
        let id = a.state.project.pattern(cfg.links[0].number).unwrap().notes[0].channel;
        assert_eq!(
            a.state.project.channel(id).unwrap().mixer_track,
            track(name),
            "{name}"
        );
    }
    assert_eq!(format!("{mixer:?}"), format!("{:?}", a.state.project.mixer));
    let clips = pl::clips(&a.state).to_vec();
    crate::settings_file::set_flag(BAND_VISIBLE, false);
    pl::run(&mut a, pl::Cmd::ArrangerFromClip(index, 31));
    assert!(a.state.playlist.arranger_pending.is_none());
    assert_eq!(pl::clips(&a.state), clips);
    crate::settings_file::set_flag(BAND_VISIBLE, true);
}

#[test]
fn band_harmony_energy_gestures_manual_edits_and_relocation() {
    use band::{Action as B, Op};
    let mut a = band_midi();
    let bar = a.state.project.bar_ticks();
    pl::run(&mut a, pl::Cmd::ArrangerFromClip(0, 31));
    finish_quick(&mut a);
    a.act(Action::PlArranger);
    finish_guide(&mut a);
    command(&mut a, Hit::PlayerTab(PlayerTab::Overview));
    band_hit(&mut a, B::Open);
    let pattern = |a: &App, r| {
        a.state
            .project
            .pattern(playlist_player(&a.state.project, r).unwrap().links[0].number)
            .unwrap()
            .clone()
    };
    let drums = pattern(&a, 0);
    band_hit(&mut a, B::ChordAt(0, bar));
    band_hit(&mut a, B::Suggest(1));
    band_hit(&mut a, B::Apply);
    assert_eq!(chord_chart::data(&a.state.project)[0].length, bar);
    assert_eq!(pattern(&a, 0), drums);
    let mut canvas = os_ui::Canvas::new(1200, 820, 1.).unwrap();
    a.paint(&mut canvas, None);
    let cell = |r, t| {
        a.hits
            .iter()
            .find(|h| {
                h.action
                    == Action::Dlg(crate::dialog::DHit::Arranger(Hit::Band(B::Point(
                        r,
                        t,
                        t + bar,
                    ))))
            })
            .unwrap()
            .rect
    };
    let (begin, end) = (cell(0, bar), cell(1, bar * 2));
    a.mouse_move(begin.cx(), begin.cy());
    a.mouse_down();
    a.mouse_move(end.cx(), end.cy());
    a.mouse_up();
    assert_eq!(form(&a).band.as_ref().unwrap().from, bar);
    let keys = pattern(&a, 2);
    band_hit(&mut a, B::Energy(bar, 20));
    band_hit(&mut a, B::Energy(2 * bar, -20));
    band_hit(&mut a, B::Apply);
    assert_ne!(drums, pattern(&a, 0));
    assert_eq!(keys, pattern(&a, 2));
    band_hit(&mut a, B::Choose(Op::Move));
    band_hit(
        &mut a,
        B::Span(0, bar * 6, bar * 7, 0, bar * 11, bar * 12, true, false),
    );
    band_hit(&mut a, B::Apply);
    assert_eq!(
        playlist_player(&a.state.project, 0).unwrap().ranges(bar)[1],
        (bar * 11, bar * 15)
    );
    band_hit(&mut a, B::Choose(Op::Resize));
    band_hit(
        &mut a,
        B::Span(0, bar * 11, bar * 12, 0, bar * 13, bar * 14, true, false),
    );
    band_hit(&mut a, B::Apply);
    assert_eq!(
        playlist_player(&a.state.project, 1).unwrap().ranges(bar)[1],
        (bar * 11, bar * 14)
    );
    let bass = pattern(&a, 1).number;
    a.state
        .project
        .patterns
        .iter_mut()
        .find(|p| p.number == bass)
        .unwrap()
        .notes[0]
        .velocity = 1;
    let original = a.state.project.patterns.clone();
    band_hit(&mut a, B::AllTime);
    band_hit(&mut a, B::Choose(Op::Lift));
    band_hit(&mut a, B::Apply);
    assert_eq!(original, a.state.project.patterns);
    assert!(
        form(&a)
            .band
            .as_ref()
            .unwrap()
            .message
            .contains("Piano Roll")
    );
}

#[test]
fn band_detects_level_change_and_respects_secondary_track() {
    let mut a = band_midi();
    pl::arr_mut(&mut a.state).markers.clear();
    let mut g = guide::Guide::default();
    let bar = a.state.project.bar_ticks();
    let clip = &pl::clips(&a.state)[0];
    for i in 0..10 {
        g.accents.push(i * bar);
        g.envelope.entry(0).or_default().push((
            i * bar,
            (i + 1) * bar,
            if i < 6 { 0.12 } else { 0.95 },
        ));
    }
    let parts = band_plan::plan(&a.state, clip, &g, 0, 64, true).unwrap();
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[1].lines[0], 6 * bar);
    assert_eq!(parts[1].name, "Chorus");
    assert!(parts[1].groove.is_some());
    let mut p = band::Player::new(1);
    p.listen = Some(7);
    p.space = 80;
    p.kick = 100;
    g.by_track.insert(7, vec![0]);
    let mut notes = vec![
        Note {
            velocity: 100,
            ..Note::step(0, 3)
        },
        Note {
            velocity: 100,
            ..Note::step(0, bar)
        },
    ];
    band::perform(&mut notes, p, &g, &[0], 0, bar * 2, a.state.project.ppq, 0);
    assert_eq!(notes[0].position, 0);
    assert!(notes[0].velocity < notes[1].velocity);
}

#[test]
fn band_musicians_use_harmony_timing_and_safe_ranges() {
    let chords = vec![
        Chord {
            tick: 0,
            symbol: "C".into(),
        },
        Chord {
            tick: 384,
            symbol: "Dm".into(),
        },
    ];
    let mut walking = vec![Note {
        key: 36,
        velocity: 90,
        ..Note::step(0, 0)
    }];
    band::personality(&mut walking, 1, 5, &chords, 0, 768, 96);
    assert_eq!(walking.len(), 8);
    assert_eq!(walking[0].key % 12, 0);
    assert_eq!(walking[4].key % 12, 2);
    let mut drums = vec![Note {
        key: 36,
        velocity: 99,
        ..Note::step(0, 0)
    }];
    band::personality(&mut drums, 0, 4, &chords, 0, 768, 96);
    let mut guide = guide::Guide::default();
    guide.rests.push((384, 700));
    band::perform(&mut drums, band::Player::new(0), &guide, &[], 0, 768, 96, 0);
    assert!(drums.iter().any(|n| n.key == 38));
    assert!(
        drums
            .iter()
            .all(|n| !(384..700).contains(&n.position) && n.position + n.length <= 768)
    );
}

#[test]
fn band_context_regenerates_only_unlocked_range() {
    use band::{Action as B, Op};
    let mut a = band_midi();
    let bar = a.state.project.bar_ticks();
    pl::run(&mut a, pl::Cmd::ArrangerFromClip(0, 3));
    finish_quick(&mut a);
    a.act(Action::PlArranger);
    finish_guide(&mut a);
    command(&mut a, Hit::PlayerTab(PlayerTab::Overview));
    band_hit(&mut a, B::Open);
    let take = |a: &App, r| {
        a.state
            .project
            .pattern(playlist_player(&a.state.project, r).unwrap().links[0].number)
            .unwrap()
            .notes
            .clone()
    };
    let orig = take(&a, 0);
    band_hit(
        &mut a,
        B::Span(0, bar * 2, bar * 3, 0, bar * 2, bar * 3, true, false),
    );
    band_hit(&mut a, B::Choose(Op::Lock));
    band_hit(&mut a, B::Apply);
    band_hit(
        &mut a,
        B::Span(0, bar, bar * 2, 1, bar * 3, bar * 4, true, false),
    );
    let mut canvas = os_ui::Canvas::new(1200, 820, 1.).unwrap();
    a.paint(&mut canvas, None);
    let rect = a
        .hits
        .iter()
        .find(|h| {
            h.action
                == Action::Dlg(crate::dialog::DHit::Arranger(Hit::Band(B::Point(
                    0,
                    bar,
                    2 * bar,
                ))))
        })
        .unwrap()
        .rect;
    a.mouse_move(rect.cx(), rect.cy());
    a.mouse_down_right();
    a.paint(&mut canvas, None);
    let choices: Vec<_> = a
        .hits
        .iter()
        .filter(|h| {
            h.action
                == Action::Dlg(crate::dialog::DHit::Arranger(Hit::Band(B::Choose(
                    Op::Regenerate,
                ))))
        })
        .collect();
    assert_eq!(choices.len(), 2);
    let button = choices.last().unwrap().rect;
    a.mouse_move(button.cx(), button.cy());
    a.mouse_down();
    a.mouse_up();
    band_hit(&mut a, B::Preview(0));
    assert_eq!(orig, take(&a, 0));
    band_hit(&mut a, B::Apply);
    let after = take(&a, 0);
    assert_ne!(orig, after);
    let fixed = |notes: &[Note]| {
        notes
            .iter()
            .filter(|n| {
                n.position < bar
                    || n.position >= 4 * bar
                    || (2 * bar..3 * bar).contains(&n.position)
            })
            .copied()
            .collect::<Vec<_>>()
    };
    assert_eq!(fixed(&orig), fixed(&after));
    band_hit(&mut a, B::Undo(false));
    band_hit(&mut a, B::Preview(1));
    band_hit(&mut a, B::Apply);
    assert_ne!(take(&a, 0), after);
}

fn harmony_midi(a: &mut App, track: u16, number: u16, roots: &[u16]) {
    let bar = a.state.project.bar_ticks();
    let len = 4 * bar * roots.len() as u32;
    let mut pattern = Pattern { number, length: Some(len), ..Pattern::default() };
    for (i, &root) in roots.iter().enumerate() {
        for interval in [0, 4, 7] {
            pattern.notes.push(Note {key: root + interval, velocity: 100, length: 4 * bar,
                ..Note::step(4, i as u32 * 4 * bar)});
        }
    }
    a.state.project.patterns.retain(|p| p.number != number);
    a.state.project.patterns.push(pattern);
    pl::arr_mut(&mut a.state).clips.push(Clip::new(bar, len, track, ClipSource::Pattern(number)));
}

fn first_pitch(a: &App, role: usize) -> u16 {
    let p = generation(a,form(a)).unwrap();
    let cfg = read_settings(session_data(&p), Some(role)).unwrap();
    p.pattern(cfg.links[0].number).unwrap().notes.iter().min_by_key(|n| n.position).unwrap().key % 12
}

#[test]
fn playlist_harmony_drop_move_refresh_undo_and_reopen() {
    let mut a = app();
    let bar = a.state.project.bar_ticks();
    harmony_midi(&mut a, 2, 1, &[49, 56, 54]);
    a.act(Action::PlArranger);
    command(&mut a, Hit::PackLater);
    command(&mut a, Hit::Role(1));
    command(&mut a, Hit::PlayerTab(PlayerTab::Styles));
    command(&mut a, Hit::Styles(styles::Hit::Choose(0)));
    command(&mut a, Hit::DropStyleAt(3*bar));
    finish_guide(&mut a);
    assert_eq!(form(&a).cfg.ranges(bar), vec![(3*bar,7*bar)]);
    assert_eq!(first_pitch(&a,1),1);
    assert_eq!(music::pitch(voicing::chord(form(&a),5*bar)).unwrap().0,8);
    command(&mut a,Hit::MoveClip(9*bar,false));
    assert_eq!(first_pitch(&a,1),6);
    command(&mut a,Hit::UndoSection);
    assert_eq!(first_pitch(&a,1),1);
    command(&mut a,Hit::RedoSection);
    assert_eq!(first_pitch(&a,1),6);
    for n in &mut a.state.project.patterns.iter_mut().find(|p| p.number==1).unwrap().notes {
        n.key += 1;
    }
    command(&mut a,Hit::Apply);
    finish_guide(&mut a);
    assert_eq!(first_pitch(&a,1),7);
    command(&mut a,Hit::Close);
    let path=output().join("playlist-harmony.lmn");
    a.save_to(path.clone());
    let mut b=app();
    b.open(path);
    b.act(Action::PlArranger);
    finish_guide(&mut b);
    assert_eq!(first_pitch(&b,1),7);
    assert_eq!(timeline::rows(&b.state).into_iter().collect::<Vec<_>>(),vec![2]);
}

#[test]
fn playlist_harmony_new_audio_keys_and_manual_override() {
    let mut a=app();
    let bar=a.state.project.bar_ticks();
    a.act(Action::PlArranger);
    command(&mut a,Hit::PackLater);
    command(&mut a,Hit::Role(2));
    let source=output().join("new-guitar.wav");
    guitar(&source);
    pl::import_audio_clip(&mut a.state, source.to_str().unwrap(),0,6*bar).unwrap();
    let clip=pl::clips(&a.state)[0].clone();
    command(&mut a,Hit::PlayerTab(PlayerTab::Styles));
    command(&mut a,Hit::Styles(styles::Hit::Choose(0)));
    command(&mut a,Hit::DropStyleAt(6*bar));
    finish_guide(&mut a);
    let f=form(&a);
    assert_eq!(f.cfg.ranges(bar)[0].0,clip.position);
    assert_eq!(music::pitch(voicing::chord(f,clip.position+3*bar)).unwrap().0,7);
    let p=generation(&a,f).unwrap();
    let cfg=read_settings(session_data(&p), Some(2)).unwrap();
    let notes=&p.pattern(cfg.links[0].number).unwrap().notes;
    assert!(notes.iter().any(|n| n.position >= 3*bar && [7,11,2].contains(&(n.key%12))));
    let before=f.cfg.ranges(bar);
    command(&mut a,Hit::Select(Picker::Scale(4),1));
    assert!(form(&a).guide.chords.is_empty());
    assert_eq!(form(&a).cfg.ranges(bar),before);
    command(&mut a,Hit::UndoSection);
    finish_guide(&mut a);
    assert_eq!(music::pitch(voicing::chord(form(&a),clip.position+3*bar)).unwrap().0,7);
}

#[test]
fn playlist_harmony_track_choice_cursor_and_stock_bass() {
    let mut a=app();
    let bar=a.state.project.bar_ticks();
    harmony_midi(&mut a,1,1,&[50,50]);
    harmony_midi(&mut a,3,2,&[56,56]);
    a.act(Action::PlArranger);
    command(&mut a,Hit::PackLater);
    command(&mut a,Hit::Role(1));
    finish_guide(&mut a);
    command(&mut a,Hit::PlayerTab(PlayerTab::Styles));
    command(&mut a,Hit::Styles(styles::Hit::Choose(0)));
    if let Body::Arranger(f)=&mut a.state.dialogs.last_mut().unwrap().body {
        f.select_clips(0,Some(2*bar));
    }
    command(&mut a,Hit::Styles(styles::Hit::Use));
    assert_eq!(form(&a).cfg.ranges(bar)[0].0,2*bar);
    assert_eq!(first_pitch(&a,1),2);
    command(&mut a,Hit::Select(Picker::Harmony,5));
    finish_guide(&mut a);
    let (bass,_)=midi::choices(1,"4/4").next().unwrap();
    command(&mut a,Hit::LoadMidi(bass));
    assert_eq!(first_pitch(&a,1),8);
    command(&mut a,Hit::Select(Picker::Harmony,0));
    finish_guide(&mut a);
    assert_eq!(first_pitch(&a,1),2);
    pl::arr_mut(&mut a.state).clips[0].muted=true;
    command(&mut a,Hit::PreviewBar);
    finish_guide(&mut a);
    assert_eq!(first_pitch(&a,1),8);
}

#[test]
fn empty_song_key_and_scale_menu_guitar_keys_bass_and_reopen() {
    use crate::dialog::DHit;
    let mut a=app();
    a.act(Action::PlArranger);
    command(&mut a,Hit::PackLater);
    let mut canvas=os_ui::Canvas::new(1200,800,1.).unwrap();
    let visible=|a:&App,hit:Hit| a.hits.iter().any(|h|h.action==Action::Dlg(DHit::Arranger(hit)));
    let bar=form(&a).bar;
    for hit in [Hit::Menu(Some(Picker::Harmony)),Hit::Menu(Some(Picker::Tonic)),
        Hit::Menu(Some(Picker::Scale(7))),Hit::Select(Picker::Scale(7),1)] {
        a.paint(&mut canvas,None);
        assert!(visible(&a,hit),"missing menu action {hit:?}");
        command(&mut a,hit);
    }
    assert_eq!(form(&a).cfg.scale,Some(1));
    command(&mut a,Hit::UndoSection);
    assert_eq!(form(&a).cfg.scale,None);
    command(&mut a,Hit::RedoSection);
    for (role,start) in [(4,0),(2,0),(1,2*bar)] {
        command(&mut a,Hit::Role(role));
        assert_eq!((form(&a).cfg.key,form(&a).cfg.scale),(7,Some(1)));
        command(&mut a,Hit::PlayerTab(PlayerTab::Styles));
        command(&mut a,Hit::Styles(styles::Hit::Choose(0)));
        command(&mut a,Hit::DropStyleAt(start));
        let f=form(&a);
        assert_eq!(voicing::chord(f,2*bar),"Bb");
        let p=generation(&a,f).unwrap();
        let cfg=read_settings(session_data(&p), Some(role)).unwrap();
        let notes=&p.pattern(cfg.links[0].number).unwrap().notes;
        assert!(!notes.is_empty());
        assert!(notes.iter().all(|n| [7,9,10,0,2,3,5].contains(&(n.key%12))));
        if role==1 { assert_eq!(first_pitch(&a,1),10); }
        command(&mut a,Hit::Apply);
    }
    crate::settings_file::set_flag(HARMONY_VISIBLE,false);
    a.paint(&mut canvas,None);
    assert!(!visible(&a,Hit::Menu(Some(Picker::Harmony))));
    assert_eq!(first_pitch(&a,1),10);
    crate::settings_file::set_flag(HARMONY_VISIBLE,true);
    command(&mut a,Hit::Close);
    let file=output().join("g-minor-song.lmn");
    a.save_to(file.clone());
    let mut b=app();
    b.open(file);
    b.act(Action::PlArranger);
    assert_eq!((form(&b).cfg.key,form(&b).cfg.scale),(7,Some(1)));
    assert_eq!(first_pitch(&b,1),10);
    command(&mut b,Hit::Role(3));
    assert_eq!((form(&b).cfg.key,form(&b).cfg.scale),(7,Some(1)));
    harmony_midi(&mut b,6,40,&[49,49]);
    command(&mut b,Hit::Select(Picker::Harmony,0));
    finish_guide(&mut b);
    assert_eq!(music::pitch(voicing::chord(form(&b),bar)).unwrap().0,1);
}

#[test]
fn every_arranger_key_scale_and_progression_is_diatonic() {
    for (scale,(id,name)) in music::SCALES.into_iter().enumerate() {
        for key in 0..12 {
            let allowed=os_model::chords::classes(id,key as u8);
            assert_eq!(allowed.iter().filter(|v|**v).count(),7);
            for variant in 0..4 {
                for chord in music::progression_in(key,variant,Some(scale)) {
                    let (_,notes)=music::harmony(&chord).unwrap();
                    assert!(notes.iter().all(|n|allowed[n.rem_euclid(12) as usize]),"{name} {key} {chord}");
                }
            }
        }
    }
}
