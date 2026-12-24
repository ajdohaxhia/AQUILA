// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::{Clip, Cmd, EditTarget, PItem, PickKind, Popup, State};

pub(crate) const VISIBILITY: &str = "visible_playlist-gain-point-context-menus";
pub(super) const MIN_DB: f32 = -60.0;
pub(super) const MAX_DB: f32 = 24.0;
const DB_SPAN: f32 = MAX_DB - MIN_DB;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    TypeValue,
    Reset,
    Copy,
    Paste,
}

fn editable(s: &State, index: usize) -> Option<&Clip> {
    super::clips(s).get(index).filter(|clip| {
        !super::track_info(s, clip.track)
            .is_some_and(|track| track.locked || track.frozen.is_some())
    })
}

pub(super) fn popup(s: &State, index: usize, x: f32, y: f32) -> Popup {
    let clip = &super::clips(s)[index];
    let enabled = editable(s, index).is_some();
    let mut items = vec![
        PItem::head(super::handle_hint(clip, super::Handle::Gain)),
        PItem::new("Type in value...", Cmd::ClipGain(index, Command::TypeValue)).dim(!enabled),
        PItem::new("Reset gain", Cmd::ClipGain(index, Command::Reset))
            .dim(!enabled || clip.gain() == 1.0),
        PItem::sep(),
        PItem::new("Copy value", Cmd::ClipGain(index, Command::Copy)),
        PItem::new(super::paste_label(s), Cmd::ClipGain(index, Command::Paste))
            .dim(!enabled || s.value_clip.is_none()),
    ];
    if enabled && super::source_kind(s, clip.source) == PickKind::Audio {
        items.extend([
            PItem::sep(),
            PItem::sub(
                "Normalize audio clips",
                crate::clip_normalize::Mode::ALL
                    .into_iter()
                    .map(|mode| PItem::new(mode.label(), Cmd::Normalize(index, mode)))
                    .collect(),
            ),
        ]);
    }
    Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
        cascade: Vec::new(),
    }
}

pub(super) fn run(s: &mut State, index: usize, command: Command, at: (f32, f32)) {
    match command {
        Command::TypeValue => {
            if editable(s, index).is_some() {
                super::start_edit(s, EditTarget::ClipGain(index), at);
            }
        }
        Command::Reset => set(s, index, 0.0),
        Command::Copy => {
            if let Some(clip) = super::clips(s).get(index) {
                let db = 20.0 * f64::from(clip.gain()).log10();
                s.value_clip =
                    Some(((db - f64::from(MIN_DB)) / f64::from(DB_SPAN)).clamp(0.0, 1.0));
            }
        }
        Command::Paste => {
            if let Some(value) = s.value_clip.filter(|value| value.is_finite()) {
                set(
                    s,
                    index,
                    (value as f32).clamp(0.0, 1.0).mul_add(DB_SPAN, MIN_DB),
                );
            }
        }
    }
}

pub(super) fn value_text(s: &State, index: usize) -> String {
    super::clips(s).get(index).map_or_else(String::new, |clip| {
        format!("{:.3} dB", 20.0 * f64::from(clip.gain()).log10())
    })
}

pub(super) fn commit(s: &mut State, index: usize, text: &str) {
    let text = text.trim();
    if text == value_text(s, index) {
        return;
    }
    let lower = text.to_ascii_lowercase();
    let db = if let Some(percent) = lower.strip_suffix('%') {
        percent
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|value| (0.0..=100.0).contains(value))
            .map(|value| (value / 100.0).mul_add(DB_SPAN, MIN_DB))
    } else {
        lower
            .trim_end_matches("db")
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|value| (MIN_DB..=MAX_DB).contains(value))
    };
    if let Some(db) = db {
        set(s, index, db);
    } else {
        s.message =
            Some("Enter a clip gain from -60 to +24 dB or a percentage from 0 to 100%.".into());
    }
}

fn set(s: &mut State, index: usize, db: f32) {
    let gain = 10f32.powf(db / 20.0);
    if editable(s, index).is_some_and(|clip| clip.gain() != gain) {
        super::snapshot_as(s, "Set clip gain");
        super::arr_mut(s).clips[index].set_gain(gain);
        s.piano.dirty = true;
    }
}

#[test]
fn playlist_clip_gain_menu_edits_one_occurrence_and_preserves_fades() {
    use super::{App, PGeom, PlTool, arr_mut, clips, commit_edit, gain_handle, press_grid, run};
    use os_model::{ChannelKind, ClipSource};

    let mut app = App::new(None);
    *app.state.project = crate::app::test_project();
    app.state.project.channels[0].kind = ChannelKind::AudioClip;
    app.state.playlist_bar_w = 180.0;
    app.state.playlist.row_h = 60.0;
    app.state.playlist.controls.fades = true;
    app.state.playlist.tool = PlTool::Draw;
    crate::settings_file::set_flag(VISIBILITY, true);
    crate::settings_file::set_flag(super::PATTERN_FADES, true);
    let mut first = Clip::new(0, 192, 0, ClipSource::Channel(0));
    first.set_fade_in(Some((250.0, 0.25)));
    let second = Clip::new(0, 192, 1, first.source);
    let midi = Clip::new(0, 192, 2, ClipSource::Pattern(1));
    arr_mut(&mut app.state).clips = vec![first.clone(), second.clone(), midi];
    app.state.playlist.sel = vec![0, 1];
    let grid = app.state.work_rect();

    let open = |app: &mut App, index| {
        let geom = PGeom::new(&app.state, grid);
        let handle = gain_handle(&geom, &clips(&app.state)[index]).unwrap();
        app.mouse = (handle.cx(), handle.cy());
        press_grid(app, grid, true);
        app.state.playlist.popup.take().expect("gain context menu")
    };
    let choose = |app: &mut App, index, command| {
        let menu = open(app, index);
        let item = menu
            .items
            .iter()
            .find(|item| item.cmd == Cmd::ClipGain(index, command))
            .unwrap();
        assert!(run(app, item.cmd.clone()).is_none());
    };

    let menu = open(&mut app, 0);
    assert!(
        menu.items
            .iter()
            .any(|item| item.label == "Normalize audio clips")
    );
    assert_eq!(clips(&app.state)[0], first);
    assert!(app.drag.is_none());

    choose(&mut app, 0, Command::TypeValue);
    app.state.playlist.edit.as_mut().unwrap().text = "-6.25 dB".into();
    commit_edit(&mut app.state);
    let gain = clips(&app.state)[0].gain();
    assert!((20.0 * gain.log10() + 6.25).abs() < 0.0001);
    assert_eq!(
        clips(&app.state)[0].stored_fade_in(),
        first.stored_fade_in()
    );
    assert_eq!(clips(&app.state)[1], second);
    assert_eq!(crate::history::undo(&mut app.state).as_deref(), Some("Set clip gain"));
    assert_eq!(clips(&app.state)[0], first);
    assert_eq!(crate::history::redo(&mut app.state).as_deref(), Some("Set clip gain"));
    assert_eq!(clips(&app.state)[0].gain(), gain);

    choose(&mut app, 0, Command::Copy);
    choose(&mut app, 1, Command::Paste);
    assert!((clips(&app.state)[1].gain() - gain).abs() < 0.0001);
    assert!(
        !open(&mut app, 2)
            .items
            .iter()
            .any(|item| item.label == "Normalize audio clips")
    );
    choose(&mut app, 2, Command::Paste);
    assert!((clips(&app.state)[2].gain() - gain).abs() < 0.0001);
    choose(&mut app, 0, Command::Reset);
    assert_eq!(clips(&app.state)[0].gain(), 1.0);

    choose(&mut app, 1, Command::TypeValue);
    app.state.playlist.edit.as_mut().unwrap().text = "12 dB".into();
    assert!(super::key(
        &mut app,
        &winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape),
        false,
        false
    ));
    assert!((clips(&app.state)[1].gain() - gain).abs() < 0.0001);

    let file = os_flp::project::create(&app.state.project)
        .unwrap()
        .to_bytes()
        .unwrap();
    let loaded = os_flp::project::load(&os_flp::FlpFile::parse(&file).unwrap()).unwrap();
    assert_eq!(
        loaded.arrangement().unwrap().clips[1].gain(),
        clips(&app.state)[1].gain()
    );

    app.state.playlist.tool = PlTool::Select;
    let before_hidden_click = clips(&app.state).to_vec();
    crate::settings_file::set_flag(VISIBILITY, false);
    press_grid(&mut app, grid, true);
    assert!(app.state.playlist.popup.as_ref().is_none_or(|p| !p.items.iter().any(|i| matches!(i.cmd, Cmd::ClipGain(..)))));
    assert_eq!(clips(&app.state), before_hidden_click);
    crate::settings_file::set_flag(VISIBILITY, true);
}
