// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use crate::{
    app::{Action, Win},
    history, playlist as pl,
};
use winit::keyboard::{Key, NamedKey};

fn setup() -> App {
    let mut app = App::new(None);
    *app.state.project = crate::app::test_project();
    app.state.project.tempo = Some(120.);
    app.state.tempo = 120.;
    app.state.playlist_bar_w = 384.;
    app.state.z = vec![Win::Playlist];
    app.state.startup_layout_pending = false;
    app.state.show_browser = false;
    app.state.wins[Win::Playlist.slot().unwrap()].maxed = true;
    app.state.playlist.snap = EditorSnap::Grid(Snap::Step);
    arr_mut(&mut app.state);
    app
}
fn add(app: &mut App, a: u32, b: u32, title: &str) {
    app.state.project.playlist_loop = Some((a, b));
    let menu = pl::options_menu(&app.state, 0., 0.);
    let cmd = menu
        .items
        .iter()
        .find(|p| p.label == "Regions")
        .unwrap()
        .children[0]
        .cmd
        .clone();
    pl::run(app, cmd);
    app.key(&Key::Character(title.into()), false, false);
    app.key(&Key::Named(NamedKey::Enter), false, false);
    assert_eq!(
        all(&app.state).iter().find(|r| r.start == a).unwrap().name,
        title
    );
}
#[test]
fn region_drag_history_and_native_reopen() {
    let mut app = setup();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("live.lmn");
    let s = &mut app.state;
    let arr = arr_mut(s);
    arr.clips.push(Clip::new(0, 480, 0, ClipSource::Pattern(1)));
    arr.clips
        .push(Clip::new(120, 72, 1, ClipSource::Pattern(1)));
    arr.markers.push(TimeMarker::new(120, "Cue"));
    add(&mut app, 96, 192, "Intro");
    add(&mut app, 192, 384, "Verse");
    let mut canvas = os_ui::Canvas::new(1280, 800, 1.).unwrap();
    app.invalidate();
    app.paint(&mut canvas, None);
    let lane = app
        .hits
        .iter()
        .find(|h| h.action == Action::PlRegions)
        .unwrap()
        .rect;
    let grid = app.pl_grid().unwrap();
    let g = PGeom::new(&app.state, grid);
    assert!(lane.bottom() <= grid.y);
    let original = app.state.project.arrangement().unwrap().clone();
    for cancel in [true, false] {
        app.mouse_move(g.x_of(144.), lane.cy());
        app.mouse_down();
        assert!(
            matches!(app.drag, Some(Drag::Pl(PlDrag::Region(_)))),
            "{:?}",
            app.hover
        );
        app.mouse_move(g.x_of(384.), lane.cy());
        assert!(matches!(
            app.state.playlist.overlay,
            Some(Overlay::Region(288, 384, 384))
        ));
        assert_eq!(&original, app.state.project.arrangement().unwrap());
        if cancel {
            app.key(&Key::Named(NamedKey::Escape), false, false);
            assert!(app.drag.is_none() && app.state.playlist.overlay.is_none());
            app.paint(&mut canvas, None);
            assert_eq!(&original, app.state.project.arrangement().unwrap());
        } else {
            app.mouse_up();
        }
    }
    let edited = app.state.project.arrangement().unwrap().clone();
    assert_eq!(edited.clips.len(), 5);
    assert_eq!(edited.markers[0].position, 312);
    assert_eq!(
        edited.clips.iter().find(|c| c.track == 1).unwrap().position,
        312
    );
    assert_eq!(
        edited
            .clips
            .iter()
            .find(|c| c.position == 288)
            .unwrap()
            .window,
        Some((96., 192.))
    );
    assert_eq!(edited.timeline.regions[1].name, "Intro");
    assert_eq!(app.state.project.playlist_loop, Some((288, 384)));
    assert_eq!(history::undo(&mut app.state).as_deref(), Some("Move playlist region"));
    assert_eq!(app.state.project.arrangement(), Some(&original));
    assert_eq!(app.state.project.playlist_loop, Some((192, 384)));
    history::redo(&mut app.state);
    assert_eq!(app.state.project.arrangement(), Some(&edited));
    app.save_to(path.clone());
    assert!(path.exists(), "{:?}", app.state.message);
    app.open(path);
    assert_eq!(all(&app.state), edited.timeline.regions);
    app.state.project.set_ppq(192);
    assert_eq!(all(&app.state)[1].start, 576);
}
#[test]
fn region_audio_boundaries_locks_and_resize() {
    let mut app = setup();
    let dir = tempfile::tempdir().unwrap();
    let wav = dir.path().join("show.wav");
    os_engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &vec![0.1; 240000],
    )
    .unwrap();
    pl::add_audio_clip(&mut app.state, &wav.to_string_lossy(), 0, 0).unwrap();
    add(&mut app, 192, 288, "Solo");
    let s = &mut app.state;
    let g = PGeom::new(s, Rect::new(0., 0., 1024., 600.));
    Gesture {
        index: 0,
        x: 288.,
        part: Part::End,
    }
    .finish(s, &g, 336., false);
    assert_eq!(all(s)[0].end, 336);
    history::undo(s);
    arr_mut(s).tracks[0].locked = true;
    let before = s.project.clone();
    assert!(rotate(s, 192, 288, 96).is_err());
    assert_eq!(s.project, before);
    arr_mut(s).tracks[0].locked = false;
    for enabled in [true, false] {
        crate::settings_file::set_flag(FADES, enabled);
        rotate(s, 192, 288, 96).unwrap();
        assert_eq!(clips(s).len(), 4);
        let solo = &clips(s)[1];
        assert!((solo.window.unwrap().0 - 1000.).abs() < 0.01);
        assert_eq!(solo.stored_fade_out().map(|f| f.0), enabled.then_some(5.));
        assert_eq!(solo.stored_fade_in().map(|f| f.0), enabled.then_some(5.));
        history::undo(s);
        assert_eq!(clips(s).len(), 1);
    }
}
#[test]
fn region_ripple_edits_and_ramped_tempo() {
    let mut app = setup();
    add(&mut app, 0, 96, "A");
    add(&mut app, 96, 288, "B");
    let s = &mut app.state;
    s.project.playlist_loop = Some((96, 192));
    pl::insert_space(s);
    assert_eq!(all(s)[0].end, 96);
    assert_eq!(all(s)[1].start, 192);
    history::undo(s);
    assert_eq!(all(s)[1].start, 96);
    pl::delete_space(s);
    assert_eq!(all(s)[1].end, 192);
    history::undo(s);
    let arr = arr_mut(s);
    arr.timeline.tempo = vec![
        TempoPoint {
            tick: 0,
            bpm: 100.,
            ramp: true,
            ramp_end: None,
        },
        TempoPoint {
            tick: 384,
            bpm: 170.,
            ramp: false,
            ramp_end: None,
        },
    ];
    let old = s.project.tempo_map(s.tempo);
    rotate(s, 0, 96, 288).unwrap();
    let new = s.project.tempo_map(s.tempo);
    for t in 0..400 {
        let source = if t < 192 {
            t + 96
        } else if t < 288 {
            t - 192
        } else {
            t
        };
        assert!((old.bpm(source as f64) - new.bpm(t as f64)).abs() < 0.00001);
    }
    assert!((old.seconds(384.) - new.seconds(384.)).abs() < 0.00001);
}

#[test]
fn region_menu_edits_visibility_and_conflicts() {
    let mut app = setup();
    add(&mut app, 0, 192, "One");
    app.state.project.playlist_loop = Some((100, 200));
    assert!(pl::run(&mut app, Cmd::Region(Command::Add)).is_some());
    pl::run(&mut app, Cmd::Region(Command::Rename(0)));
    app.key(&Key::Character("Live".into()), false, false);
    app.key(&Key::Named(NamedKey::Enter), false, false);
    pl::run(&mut app, Cmd::Region(Command::Color(0, 0x29716e)));
    let before = app.state.project.clone();
    assert_eq!(all(&app.state)[0].name, "Live");
    crate::workspace_visibility::toggle(VISIBILITY);
    assert_eq!(height(&app.state), 0.);
    assert!(
        !pl::options_menu(&app.state, 0., 0.)
            .items
            .iter()
            .any(|i| i.label == "Regions")
    );
    assert_eq!(app.state.project, before);
    crate::workspace_visibility::toggle(VISIBILITY);
    pl::run(&mut app, Cmd::Region(Command::Remove(0)));
    assert!(all(&app.state).is_empty());
    history::undo(&mut app.state);
    assert_eq!(app.state.project, before);
}
