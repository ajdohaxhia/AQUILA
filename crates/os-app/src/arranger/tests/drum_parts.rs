// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use clip_edit::Action as ClipAction;
use drums::{Control, Crashes, Opening, Span, Transition};

fn notes(project: &Project, i: usize) -> Vec<Note> {
    let cfg = read_settings(session_data(project), Some(0)).unwrap();
    let link = cfg.links.iter().find(|l| l.role == 0 && l.section == i).unwrap();
    project.pattern(link.number).unwrap().notes.clone()
}
fn draft(a: &App, i: usize) -> Vec<Note> {
    notes(&generation(a, form(a)).unwrap(), i)
}
fn crashes(notes: &[Note]) -> Vec<u32> {
    notes
        .iter()
        .filter(|n| midi::drum_piece(n.key) == 49)
        .map(|n| n.position)
        .collect()
}
fn choose(a: &mut App, c: Control, index: usize) {
    command(a, Hit::Select(Picker::Drum(c), index));
}
fn verse() -> App {
    let mut a = app();
    a.act(Action::PlArranger);
    command(&mut a, Hit::PackLater);
    command(&mut a, Hit::AddSection);
    command(&mut a, Hit::PlayerTab(PlayerTab::Drums));
    assert_eq!(form(&a).cfg.sections[0].name, "Verse");
    a
}

#[test]
fn copied_verse_builds_into_named_chorus_and_recalculates_on_move() {
    let mut a = verse();
    let bar = form(&a).bar;
    let original = draft(&a, 0);
    command(&mut a, Hit::Selection(ClipAction::Copy));
    command(&mut a, Hit::Selection(ClipAction::Paste));
    assert_eq!(form(&a).section, 1);
    assert_eq!(draft(&a, 0), original);
    assert_eq!(draft(&a, 1), original);
    command(&mut a, Hit::Rename);
    use winit::keyboard::{Key, NamedKey};
    a.dialog_key(&Key::Character("A - CHORUS 2".into()), false, false);
    a.dialog_key(&Key::Named(NamedKey::Enter), false, false);
    assert_eq!(form(&a).cfg.sections[1].name, "A - CHORUS 2");
    let verse = draft(&a, 0);
    assert_ne!(verse, original);
    assert_eq!(crashes(&verse), Vec::<u32>::new());
    let first = |notes: &[Note]| {
        notes
            .iter()
            .filter(|n| n.position < 3 * bar)
            .copied()
            .collect::<Vec<_>>()
    };
    assert_eq!(first(&verse), first(&original));
    assert_eq!(crashes(&draft(&a, 1)), [0]);
    command(&mut a, Hit::HearTransition(true));
    assert_eq!(form(&a).preview_from, Some(2 * bar), "{}", form(&a).message);
    command(&mut a, Hit::Stop);
    choose(&mut a, Control::Lead, Transition::Build as usize);
    let build = draft(&a, 0);
    let roll: Vec<_> = build
        .iter()
        .filter(|n| n.position >= 3 * bar && n.key == 38)
        .collect();
    assert!(roll.len() >= 8 && roll.windows(2).all(|n| n[0].velocity < n[1].velocity));
    choose(&mut a, Control::Lead, Transition::Count as usize);
    let count = draft(&a, 0);
    let last: Vec<_> = count
        .iter()
        .filter(|n| n.position >= 3 * bar)
        .map(|n| (n.position, n.key))
        .collect();
    assert_eq!(
        last,
        (0..4).map(|j| (3 * bar + j * bar / 4, 42)).collect::<Vec<_>>()
    );
    command(&mut a, Hit::UndoSection);
    assert_eq!(draft(&a, 0), build);
    command(&mut a, Hit::RedoSection);
    assert_eq!(draft(&a, 0), count);
    command(&mut a, Hit::DrumPreset(false));
    command(&mut a, Hit::Selection(ClipAction::Duplicate));
    assert_eq!(form(&a).cfg.sections.len(), 3);
    assert_eq!(crashes(&draft(&a, 1)), [0]);
    assert!(crashes(&draft(&a, 2)).is_empty());
    command(&mut a, Hit::SectionType(3));
    let exit = draft(&a, 1);
    assert_ne!(exit, original);
    assert_eq!(crashes(&exit), [0]);
    assert!(crashes(&draft(&a, 2)).is_empty());
    command(&mut a, Hit::MoveTo(1));
    assert_eq!(draft(&a, 0), original);
    assert_eq!(crashes(&draft(&a, 2)), [0]);
    command(&mut a, Hit::MoveTo(2));
    assert_eq!(draft(&a, 1), exit);
    command(&mut a, Hit::Apply);
    assert_eq!(notes(&a.state.project, 1), exit);
    command(&mut a, Hit::Close);
    history::undo(&mut a.state).unwrap();
    assert!(playlist_player(&a.state.project, 0).is_none());
    history::redo(&mut a.state).unwrap();
    let file = output().join("verse-chorus-verse.lmn");
    a.save_to(file.clone());
    let mut b = app();
    b.open(file.clone());
    b.act(Action::PlArranger);
    assert_eq!(draft(&b, 1), exit);
    command(&mut b, Hit::PickSection(1));
    command(&mut b, Hit::SectionType(1));
    for i in 0..3 {
        assert_eq!(draft(&b, i), original, "Stale transition on {i}");
    }
    assert!(render(&file, &file.with_extension("wav"), 24.) > 0.001);
}

#[test]
fn drum_parts_controls_visibility_repeat_and_audition() {
    use crate::dialog::DHit;
    let mut a = verse();
    let bar = form(&a).bar;
    command(&mut a, Hit::SetBars(9));
    command(&mut a, Hit::PlayerTab(PlayerTab::Instrument));
    let mut surface = os_ui::Canvas::new(1200, 800, 1.).unwrap();
    let mut click = |a: &mut App, h: Hit| {
        a.paint(&mut surface, None);
        let r = a
            .hits
            .iter()
            .rev()
            .find(|v| v.action == Action::Dlg(DHit::Arranger(h)))
            .unwrap_or_else(|| panic!("Missing {h:?}"))
            .rect;
        a.mouse_move(r.cx(), r.cy());
        a.mouse_down();
        a.mouse_up();
    };
    click(&mut a, Hit::PlayerTab(PlayerTab::Drums));
    assert!(form(&a).player_tab == PlayerTab::Drums);
    click(&mut a, Hit::Menu(Some(Picker::Drum(Control::Crashes))));
    click(
        &mut a,
        Hit::Select(Picker::Drum(Control::Crashes), Crashes::Four as usize),
    );
    assert_eq!(crashes(&draft(&a, 0)), [4 * bar, 8 * bar]);
    choose(&mut a, Control::Opening, Opening::Both as usize);
    assert_eq!(crashes(&draft(&a, 0)), [0, 4 * bar, 8 * bar]);
    choose(&mut a, Control::End, Transition::Stop as usize);
    choose(&mut a, Control::Span, Span::Two as usize);
    let take = draft(&a, 0);
    assert!(take.iter().all(|n| n.position + n.length <= 8 * bar + bar / 2));
    command(&mut a, Hit::HearTransition(false));
    assert_eq!(form(&a).preview_from, Some(7 * bar));
    command(&mut a, Hit::Stop);
    command(&mut a, Hit::DrumPreset(true));
    assert!(crashes(&draft(&a, 0)).is_empty());
    command(&mut a, Hit::UndoSection);
    assert_eq!(draft(&a, 0), take);
    crate::settings_file::set_flag(DRUMS_VISIBLE, false);
    a.paint(&mut surface, None);
    assert!(
        !a.hits
            .iter()
            .any(|v| v.action == Action::Dlg(DHit::Arranger(Hit::PlayerTab(PlayerTab::Drums))))
    );
    assert_eq!(draft(&a, 0), take);
    command(&mut a, Hit::Apply);
    assert_eq!(notes(&a.state.project, 0), take);
    crate::settings_file::set_flag(DRUMS_VISIBLE, true);
}

#[test]
fn drum_sections_respect_midi_sources_gaps_and_muted_parts() {
    let mut a = app();
    a.act(Action::PlArranger);
    command(&mut a, Hit::PackLater);
    let (midi, _) = midi::choices(0, "4/4 verse").next().unwrap();
    command(&mut a, Hit::LoadMidi(midi));
    command(&mut a, Hit::SetBars(4));
    let bar = form(&a).bar;
    command(&mut a, Hit::DrumPreset(false));
    let base = draft(&a, 0);
    command(&mut a, Hit::Selection(ClipAction::Duplicate));
    command(&mut a, Hit::SectionType(5));
    assert_eq!(crashes(&draft(&a, 1)), [0]);
    assert_ne!(draft(&a, 0), base);
    command(&mut a, Hit::Selection(ClipAction::Mute(true)));
    assert_eq!(draft(&a, 0), base);
    command(&mut a, Hit::Selection(ClipAction::Mute(false)));
    command(&mut a, Hit::MoveClip(6 * bar, false));
    assert_eq!(draft(&a, 0), base);
    assert!(crashes(&draft(&a, 1)).is_empty());
    choose(&mut a, Control::Lead, Transition::Count as usize);
    assert_eq!(draft(&a, 0), base);
    assert_eq!(
        draft(&a, 1)
            .iter()
            .filter(|n| n.position < bar && n.key == 42)
            .count(),
        4
    );
    command(&mut a, Hit::DrumPreset(false));
    command(&mut a, Hit::MoveClip(4 * bar, false));
    choose(&mut a, Control::Crashes, Crashes::Off as usize);
    assert!(crashes(&draft(&a, 1)).is_empty());
    command(&mut a, Hit::PickSection(0));
    let fill = performance::rhythm_library()
        .iter()
        .position(|g| g.id == "starter/folk-fill-accent.mid")
        .unwrap();
    command(&mut a, Hit::AskPhrase(Picker::LibraryClips(true, 0), fill));
    command(&mut a, Hit::ApplyPhrase(0));
    command(&mut a, Hit::Stop);
    assert_eq!(
        form(&a).cfg.sections[0].direction.fill_id.as_deref(),
        Some("starter/folk-fill-accent.mid")
    );
    command(&mut a, Hit::Select(Picker::Fills, 1));
    assert_eq!(draft(&a, 0), base);
}

#[test]
fn preview_first_drummer_matches_the_playlist_take_and_splits() {
    let mut direct = band_midi();
    pl::run(&mut direct, pl::Cmd::ArrangerFromClip(0, 1));
    finish_quick(&mut direct);
    let pattern = notes(&direct.state.project, 0);
    let mut a = band_midi();
    crate::settings_file::set_flag(QUICK_VISIBLE, false);
    pl::run(&mut a, pl::Cmd::ArrangerFromClip(0, 1));
    crate::settings_file::set_flag(QUICK_VISIBLE, true);
    finish_guide(&mut a);
    let bar = form(&a).bar;
    assert_eq!(form(&a).cfg.ranges(bar), [(0, 10 * bar)]);
    assert_eq!(draft(&a, 0), pattern);
    assert!(crashes(&pattern).is_empty());
    command(&mut a, Hit::Locate(0, 6));
    command(&mut a, Hit::SplitSection);
    command(&mut a, Hit::SectionType(5));
    assert_eq!(crashes(&draft(&a, 1)), [0]);
    command(&mut a, Hit::PickSection(0));
    command(&mut a, Hit::SectionType(1));
    let verse = draft(&a, 0);
    assert_eq!(crashes(&verse), Vec::<u32>::new());
    assert!(verse.iter().all(|n| n.position + n.length <= 6 * bar));
    command(&mut a, Hit::Apply);
    assert_eq!(notes(&a.state.project, 0), verse);
}

#[test]
fn band_section_labels_and_duplicates_recompute_drum_transitions() {
    use band::{Action as B, Op};
    let mut a = band_midi();
    let bar = a.state.project.bar_ticks();
    pl::run(&mut a, pl::Cmd::ArrangerFromClip(0, 3));
    finish_quick(&mut a);
    let initial = notes(&a.state.project, 0);
    assert_eq!(crashes(&notes(&a.state.project, 1)), [0]);
    a.act(Action::PlArranger);
    command(&mut a, Hit::Role(0));
    finish_guide(&mut a);
    command(&mut a, Hit::PlayerTab(PlayerTab::Overview));
    band_hit(&mut a, B::Open);
    band_hit(&mut a, B::Choose(Op::Duplicate));
    band_hit(
        &mut a,
        B::Span(0, 6 * bar, 7 * bar, 0, 6 * bar, 7 * bar, false, false),
    );
    band_hit(&mut a, B::Apply);
    assert_eq!(crashes(&notes(&a.state.project, 1)), [0]);
    assert!(crashes(&notes(&a.state.project, 2)).is_empty());
    band_hit(&mut a, B::Choose(Op::Label));
    band_hit(&mut a, B::Label);
    band_hit(
        &mut a,
        B::Span(0, 6 * bar, 7 * bar, 0, 6 * bar, 7 * bar, false, false),
    );
    band_hit(&mut a, B::Apply);
    let cfg = playlist_player(&a.state.project, 0).unwrap();
    assert_eq!(cfg.sections[1].name, "Verse 1");
    assert_ne!(initial, notes(&a.state.project, 0));
    assert!(crashes(&notes(&a.state.project, 1)).is_empty());
    assert_eq!(crashes(&notes(&a.state.project, 2)), [0]);
}

#[test]
fn drum_count_and_kit_controls_follow_meter_and_preserve_grid_edits() {
    use drums::{Feel, Hand, Power, Toms};
    let mut a = app();
    let bar = a.state.project.bar_ticks();
    let mut marker = TimeMarker::new(bar, "6/8");
    marker.kind = TimeMarker::SIGNATURE;
    marker.numerator = 6;
    marker.denominator = 8;
    pl::arr_mut(&mut a.state).markers.push(marker);
    a.act(Action::PlArranger);
    command(&mut a, Hit::PackLater);
    command(&mut a, Hit::AddSection);
    let end = bar + 3 * bar * 3 / 4;
    assert_eq!(form(&a).cfg.ranges(bar), [(0, end)]);
    choose(&mut a, Control::End, Transition::Count as usize);
    let count = draft(&a, 0);
    let last: Vec<_> = count
        .iter()
        .filter(|n| n.position >= end - 3 * bar / 4)
        .map(|n| (n.position, n.key))
        .collect();
    assert_eq!(
        last,
        (0..6)
            .map(|j| (end - 3 * bar / 4 + j * bar / 8, 42))
            .collect::<Vec<_>>()
    );
    choose(&mut a, Control::End, Transition::Straight as usize);
    let base = draft(&a, 0);
    choose(&mut a, Control::Power, Power::Soft as usize);
    let soft = draft(&a, 0);
    assert_eq!(base.len(), soft.len());
    assert!(soft.iter().zip(&base).all(|(s, b)| s.velocity <= b.velocity));
    choose(&mut a, Control::Feel, Feel::Back as usize);
    choose(&mut a, Control::Hand, Hand::Ride as usize);
    choose(&mut a, Control::Toms, Toms::More as usize);
    let shaped = draft(&a, 0);
    assert!(shaped.iter().any(|n| n.key == 51));
    assert!(shaped.iter().any(|n| n.key == 45));
    assert!(
        shaped
            .iter()
            .all(|n| n.position + n.length <= end && !matches!(n.key, 42 | 46))
    );
    choose(&mut a, Control::Crashes, Crashes::Off as usize);
    command(&mut a, Hit::GridCell(0, 2, 49, true));
    assert_eq!(crashes(&draft(&a, 0)), [bar / 8]);
    command(&mut a, Hit::Apply);
    let actual = notes(&a.state.project, 0);
    command(&mut a, Hit::Close);
    let cfg = playlist_player(&a.state.project, 0).unwrap();
    let pattern = a
        .state
        .project
        .patterns
        .iter_mut()
        .find(|p| p.number == cfg.links[0].number)
        .unwrap();
    pattern.notes[0].velocity = 17;
    pattern.notes.retain(|n| n.key != 49);
    let expected = pattern.notes.clone();
    assert_eq!(expected.len() + 1, actual.len());
    a.act(Action::PlArranger);
    let edited = draft(&a, 0);
    assert_eq!(edited[0].velocity, 17);
    assert!(crashes(&edited).is_empty());
    assert!(edited == expected, "Piano Roll take changed on reopen");
}

#[test]
fn single_drummer_keeps_one_snare_attack_per_backbeat() {
    // At 120 bpm this syncopated guide used to pull a ghost stroke onto
    // the same accent as the backbeat, then turn up both strokes.
    let mut a = band_midi();
    let bar = a.state.project.bar_ticks();
    let guide = &mut a.state.project.patterns[0];
    guide.notes.clear();
    for measure in 0..10 {
        for step in [0, 6, 12] {
            for key in [48, 52, 55] {
                guide.notes.push(Note {
                    key,
                    length: bar / 8,
                    velocity: 95,
                    ..Note::step(4, measure * bar + bar * step / 16)
                });
            }
        }
    }
    pl::run(&mut a, pl::Cmd::ArrangerFromClip(0, 1));
    finish_quick(&mut a);
    let cfg = playlist_player(&a.state.project, 0).unwrap();
    let take = notes(&a.state.project, 0);
    let snares: Vec<_> = take
        .iter()
        .filter(|n| midi::drum_piece(n.key) == 38)
        .map(|n| (n.position, n.velocity))
        .collect();
    let first: Vec<_> = snares.iter().take_while(|n| n.0 < bar).collect();
    let spacing = snares.windows(2).map(|p| p[1].0 - p[0].0).min().unwrap();
    eprintln!(
        "Matched {:?}, bar {bar}, snare attacks {first:?}, minimum spacing {spacing}",
        cfg.sections[0].direction.rhythm_id
    );
    assert!(snares.len() >= 10);
    assert!(
        spacing >= bar / 8,
        "Unexpected snare double in the repeated groove"
    );
    for i in 0..10 {
        let backbeat = i * bar + bar * 3 / 4;
        assert_eq!(
            snares
                .iter()
                .filter(|n| n.0.abs_diff(backbeat) < bar / 16)
                .count(),
            1
        );
    }

    // Isolate exactly the generated snare notes for the packaged player check.
    let number = cfg.links[0].number;
    pl::arr_mut(&mut a.state)
        .clips
        .retain(|c| c.source == ClipSource::Pattern(number));
    let pattern = a
        .state
        .project
        .patterns
        .iter_mut()
        .find(|p| p.number == number)
        .unwrap();
    pattern.notes.retain(|n| midi::drum_piece(n.key) == 38);
    a.save_to(output().join("single-snare.lmn"));
}

#[test]
fn steady_snare_spacing_includes_loop_seams_and_compact_kits() {
    // At the seam the loud rimshot beats the soft snare, including a triplet
    // of strokes leading into it. Keep the tom on kits with its own sample.
    let events = [
        [0, 40, 113, 12],
        [0, 36, 102, 12],
        [6, 38, 42, 12],
        [186, 38, 97, 12],
        [195, 45, 80, 12],
        [362, 37, 31, 12],
        [372, 38, 53, 12],
        [380, 39, 38, 12],
        [384, 38, 114, 12],
    ];
    let normal = performance::steady_measure(&events, 0, false);
    assert_eq!(normal, [events[1], events[0], events[3], events[4]]);
    let compact = performance::steady_measure(&events, 0, true);
    assert_eq!(compact, [events[1], events[0], events[3]]);

    let mut bars = 0;
    for groove in performance::rhythm_library().iter().filter(|g| !g.is_fill) {
        let Some(last) = groove.drums.last() else { continue };
        for index in 0..=last[0] / 384 {
            let hits = performance::steady_measure(&groove.drums, index, false);
            let times: Vec<_> = hits
                .iter()
                .filter(|e| matches!(e[1], 37..=40))
                .map(|e| e[0])
                .collect();
            for pair in times.windows(2) {
                assert!(pair[1] - pair[0] >= 64, "{} bar {}", groove.id, index);
            }
            if let (Some(first), Some(last)) = (times.first(), times.last()) {
                assert!(first + 384 - last >= 64, "{} loop {}", groove.id, index);
            }
            bars += 1;
        }
    }
    eprintln!("Checked {bars} source measures including wraparound");
    assert!(bars > 2500);
}

#[test]
fn arranger_keeps_playlist_fades_when_regenerating_drum_notes() {
    let mut a = verse();
    command(&mut a, Hit::Apply);
    command(&mut a, Hit::Close);
    let cfg = playlist_player(&a.state.project, 0).unwrap();
    let number = cfg.links[0].number;
    let clip = pl::arr_mut(&mut a.state)
        .clips
        .iter_mut()
        .find(|c| c.source == ClipSource::Pattern(number))
        .unwrap();
    clip.set_fade_in(Some((325., 0.4)));
    clip.set_fade_out(Some((528., -0.5)));
    clip.set_gain(0.75);
    let original = notes(&a.state.project, 0);
    a.act(Action::PlArranger);
    assert!(!form(&a).cfg.sections[0].direction.keep[0]);
    choose(&mut a, Control::Power, drums::Power::Soft as usize);
    command(&mut a, Hit::Apply);
    let rendered = notes(&a.state.project, 0);
    assert!(
        rendered
            .iter()
            .zip(original)
            .any(|(new, old)| new.velocity < old.velocity)
    );
    let cfg = playlist_player(&a.state.project, 0).unwrap();
    let clip = pl::clips(&a.state)
        .iter()
        .find(|c| c.source == ClipSource::Pattern(cfg.links[0].number))
        .unwrap();
    assert_eq!(clip.fade_in(), Some((325., 0.4)));
    assert_eq!(clip.fade_out(), Some((528., -0.5)));
    assert_eq!(clip.gain(), 0.75);
}

#[test]
fn guitar_drummer_browse_audition_and_apply_porch_pocket() {
    use crate::dialog::DHit;
    use styles::Hit as Style;
    let mut a = app();
    let wav = output().join("guitar.wav");
    guitar(&wav);
    let bar = a.state.project.bar_ticks();
    pl::import_audio_clip(&mut a.state, wav.to_str().unwrap(), 0, bar).unwrap();
    pl::run(&mut a, pl::Cmd::ArrangerFromClip(0, 1));
    finish_quick(&mut a);
    let original = notes(&a.state.project, 0);
    a.act(Action::PlArranger);
    finish_guide(&mut a);
    let mut canvas = os_ui::Canvas::new(1200, 800, 1.).unwrap();
    let mut click = |a: &mut App, label: &str| {
        a.paint(&mut canvas, None);
        let r = a.hits.iter().find(|h| h.hint == label && matches!(h.action,
            Action::Dlg(DHit::Arranger(_)))).unwrap_or_else(|| panic!("Missing {label}")).rect;
        a.mouse_move(r.cx(), r.cy());
        a.mouse_down();
        a.mouse_up();
    };
    for key in [36, 38, 42, 48, 51] {
        command(&mut a, Hit::HitDrum(key));
        assert_eq!(form(&a).focus_pitch[0], Some(key));
        assert!(form(&a).tap_voice.is_none(), "Applied kit replaced the live mixer");
    }
    click(&mut a, "Browse style clips");
    assert_eq!(form(&a).player_tab, PlayerTab::Styles);
    click(&mut a, "Search styles");
    if !a.typing_on() { a.act(Action::Typing); }
    use winit::keyboard::{Key, KeyCode::*, NamedKey};
    for (c, code) in "porch pocket".chars().zip([KeyP, KeyO, KeyR, KeyC, KeyH, Space,
        KeyP, KeyO, KeyC, KeyK, KeyE, KeyT]) {
        let key = if c == ' ' { Key::Named(NamedKey::Space) } else { Key::Character(c.to_string().into()) };
        crate::key_pressed(&mut a, &key, Some(code), false, false);
    }
    assert_eq!(form(&a).rhythm_search.as_str(), "porch pocket");
    click(&mut a, "Porch pocket");
    assert!(form(&a).styles.selected.is_some());
    assert!(form(&a).styles.auditioning);
    assert_eq!(form(&a).preview_from, Some(bar), "{}", form(&a).message);
    command(&mut a, Hit::LoopSection);
    command(&mut a, Hit::Select(Picker::Monitor, 1));
    assert!(form(&a).styles.auditioning);
    assert_eq!(notes(&a.state.project, 0), original);
    assert!(form(&a).cfg.sections[0].midi_phrase.is_none());
    command(&mut a, Hit::Styles(Style::Stop));
    click(&mut a, "Audition style");
    assert!(form(&a).styles.auditioning);
    command(&mut a, Hit::Styles(Style::Use));
    let take = notes(form(&a).draft.as_ref().unwrap(), 0);
    assert_ne!(take, original);
    let snares: Vec<_> = take.iter().filter(|n| midi::drum_piece(n.key) == 38)
        .map(|n| (n.position, n.velocity)).collect();
    eprintln!("Porch pocket snares {snares:?}");
    assert_eq!(snares.len(), 8);
    for (i, &(at, _)) in snares.iter().enumerate() {
        let backbeat = (2 * i as u32 + 1) * bar / 4;
        assert!(at.abs_diff(backbeat) <= bar / 32);
    }
    command(&mut a, Hit::UndoSection);
    assert!(form(&a).cfg.sections[0].midi_phrase.is_none());
    command(&mut a, Hit::RedoSection);
    assert_eq!(draft(&a, 0), take);
    click(&mut a, "Apply changes");
    assert_eq!(notes(&a.state.project, 0), take);
    let file = output().join("porch.lmn");
    a.save_to(file.clone());
    let mut b = app();
    b.open(file);
    assert_eq!(notes(&b.state.project, 0), take);
}

#[test]
fn empty_arranger_browses_and_resets_filtered_and_legacy_kits() {
    use crate::dialog::DHit;
    use styles::Hit as Style;
    let mut a = app();
    a.act(Action::PlArranger);
    command(&mut a, Hit::PackLater);
    let mut canvas = os_ui::Canvas::new(1024, 720, 1.).unwrap();
    let mut click = |a: &mut App, label: &str| {
        a.paint(&mut canvas, None);
        let r = a.hits.iter().find(|h| h.hint == label && matches!(h.action,
            Action::Dlg(DHit::Arranger(_)))).unwrap_or_else(|| panic!("Missing {label}")).rect;
        a.mouse_move(r.cx(), r.cy());
        a.mouse_down();
        a.mouse_up();
    };
    for kit in [5, 3] {
        command(&mut a, Hit::PlayerTab(PlayerTab::Instrument));
        command(&mut a, Hit::Select(Picker::Instrument, kit));
        click(&mut a, "Browse style clips");
        click(&mut a, "Porch pocket");
        a.wheel(0., -1., false, false);
        assert!(form(&a).styles.page > 0);
        command(&mut a, Hit::Styles(Style::Genre(6)));
        command(&mut a, Hit::Styles(Style::Part(9)));
        click(&mut a, "Reset");
        click(&mut a, "Porch pocket");
        assert!(form(&a).styles.auditioning);
        assert_eq!(form(&a).preview_from, Some(form(&a).cfg.start));
        assert!(form(&a).cfg.no_parts);
        command(&mut a, Hit::Styles(Style::Stop));
    }
    let f = form(&a);
    let add = format!("Add at bar {}", f.cfg.grid.number(f.cfg.start, f.bar));
    click(&mut a, &add);
    assert!(!form(&a).cfg.no_parts);
    assert!(!draft(&a, 0).is_empty());
}

#[test]
fn style_click_switches_the_sounding_take_after_playlist_cuts() {
    use crate::dialog::DHit;
    use styles::Hit as Style;
    let mut a = app();
    let wav = output().join("guitar.wav");
    guitar(&wav);
    let bar = a.state.project.bar_ticks();
    let start = bar + bar / 2;
    pl::import_audio_clip(&mut a.state, wav.to_str().unwrap(), 1, start).unwrap();
    pl::run(&mut a, pl::Cmd::ArrangerFromClip(0, 1));
    finish_quick(&mut a);
    a.act(Action::PlArranger);
    finish_guide(&mut a);
    command(&mut a, Hit::Select(Picker::Instrument, 6));
    let num = form(&a).cfg.links[0].number;
    let clips = &mut pl::arr_mut(&mut a.state).clips;
    let first = clips.iter_mut().find(|c| c.source == ClipSource::Pattern(num)).unwrap();
    let mut second = first.clone();
    first.length = bar;
    first.window = Some((0., f64::from(bar)));
    second.position += bar * 2;
    second.length -= bar * 2;
    second.window = Some((f64::from(bar * 2), f64::from(bar * 2 + second.length)));
    clips.push(second);
    let original = notes(&a.state.project, 0);
    let placements = pl::clips(&a.state).to_vec();
    let read = a.transport.intercept_arranger();
    let mut canvas = os_ui::Canvas::new(1200, 800, 1.).unwrap();
    let mut click = |a: &mut App, label: &str| {
        a.paint(&mut canvas, None);
        let r = a.hits.iter().find(|h| h.hint == label &&
            matches!(h.action, Action::Dlg(DHit::Arranger(_)))).unwrap_or_else(|| panic!("Missing {label}")).rect;
        a.mouse_move(r.cx(), r.cy());
        a.mouse_down();
        a.mouse_up();
    };
    click(&mut a, "Browse style clips");
    let mut takes = Vec::new();
    let mut sound = Vec::new();
    for label in ["Porch pocket", "Broken-chord ballad", "Country walk", "Indie strum", "Soft soul"] {
        click(&mut a, label);
        assert!(form(&a).styles.auditioning, "{label}");
        let (p, at, audio) = read();
        assert_eq!(at, start);
        assert!(audio.iter().any(|v| v.abs() > 0.001), "{label} was silent");
        assert!(!sound.contains(&audio));
        sound.push(audio);
        let take = notes(&p, 0);
        let kit = p.channel(take[0].channel).unwrap();
        assert!(kit.name.as_deref().unwrap().ends_with(SOUNDS[0][6].1));
        assert_eq!(kit.mixer_track, a.state.project.channel(original[0].channel).unwrap().mixer_track);
        assert_eq!(p.arrangement().unwrap().clips.iter().filter(|c| !c.muted).count(), 1);
        assert_ne!(take, original);
        assert!(!takes.contains(&take));
        assert_no_doubles(&take, p.ppq);
        if label == "Porch pocket" {
            let hits = take.iter().filter(|n| n.key == 38 && n.position < bar / 2).count();
            assert_eq!(hits, 1, "A half-bar pickup must not run at double speed");
        }
        takes.push(take);
        assert_eq!(notes(&a.state.project, 0), original);
        assert_eq!(pl::clips(&a.state), placements);
    }
    command(&mut a, Hit::Styles(Style::Use));
    assert_eq!(notes(form(&a).draft.as_ref().unwrap(), 0), *takes.last().unwrap());
    command(&mut a, Hit::Apply);
    assert_eq!(notes(&a.state.project, 0), *takes.last().unwrap());
    assert_eq!(pl::clips(&a.state), placements);
    history::undo(&mut a.state).unwrap();
    assert_eq!(notes(&a.state.project, 0), original);
    history::redo(&mut a.state).unwrap();
    assert_eq!(notes(&a.state.project, 0), *takes.last().unwrap());
    let file = output().join("slices.lmn");
    a.save_to(file.clone());
    let mut b = app();
    b.open(file);
    assert_eq!(notes(&b.state.project, 0), *takes.last().unwrap());
    assert_eq!(pl::clips(&b.state).iter().filter(|c| c.source == ClipSource::Pattern(num)).count(), 2);
}

fn assert_no_doubles(notes: &[Note], ppq: u16) {
    let mut last = std::collections::HashMap::new();
    for n in notes.iter().filter(|n| !n.muted()) {
        if let Some(tick) = last.insert(n.key, n.position) {
            assert!(n.position - tick >= u32::from(ppq) / 8,
                "Repeated key {} at {tick} and {}", n.key, n.position);
        }
    }
}

#[test]
fn drummer_repeats_keep_a_single_downbeat_and_explicit_rolls() {
    let mut a = verse();
    let Body::Arranger(f) = &mut a.state.dialogs.last_mut().unwrap().body else { panic!() };
    let section = &mut f.cfg.sections[0];
    section.direction.rhythm_id = Some("gmd/drummer7/session3/129_rock_93_beat_4-4.mid".into());
    section.direction.drums.get_or_insert_default().steady_bar = Some(0);
    let pattern = draft(&a, 0);
    assert_no_doubles(&pattern, a.state.project.ppq);
    let bar = a.state.project.bar_ticks();
    for at in [bar, 2 * bar, 3 * bar] {
        assert_eq!(pattern.iter().filter(|n| n.key == 36 && n.position.abs_diff(at) < bar / 32).count(), 1);
    }
    choose(&mut a, Control::End, Transition::Build as usize);
    assert!(draft(&a, 0).iter().filter(|n| n.key == 38 && n.position >= bar * 3).count() >= 8);
}

#[test]
fn pending_guide_plays_only_the_last_style_and_seeks_to_fills() {
    use styles::Hit as Style;
    let mut a = verse();
    command(&mut a, Hit::Styles(Style::Open));
    let (tx, rx) = mpsc::channel();
    let Body::Arranger(f) = &mut a.state.dialogs.last_mut().unwrap().body else { panic!() };
    f.worker = Some(rx);
    let read = a.transport.intercept_arranger();
    for index in [0, 1] {
        command(&mut a, Hit::Styles(Style::Choose(index)));
        command(&mut a, Hit::Styles(Style::Preview));
        assert!(form(&a).preview_from.is_none());
    }
    tx.send(Ok(Default::default())).unwrap();
    finish_guide(&mut a);
    let (p, _, _) = read();
    let cfg = read_settings(session_data(&p), Some(0)).unwrap();
    assert_eq!(cfg.sections[0].midi_phrase.as_deref(), styles::title(0, 1));
    let fill = (0..256).find(|&i| styles::title(0, i).is_some_and(|s| s.contains("Fill Light"))).unwrap();
    command(&mut a, Hit::Styles(Style::Choose(fill)));
    command(&mut a, Hit::Styles(Style::Preview));
    let (p, from, _) = read();
    assert_eq!(from, 3 * p.bar_ticks());
}
