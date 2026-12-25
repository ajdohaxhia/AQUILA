// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use os_model::{AutoPoint, Automation, ChannelKind, Clip, ClipSource, Note, SlotPlugin, target};

fn source_project() -> Project {
    let mut p = crate::app::test_project();
    p.ppq = 192;
    p.tempo = Some(112.);
    p.bar = Some((3, 4));
    p.channels[0].name = Some("Source keys".into());
    p.mixer[1].name = Some("Source strip".into());
    p.mixer[1].routes = vec![0, 2];
    p.mixer[1].send_levels = vec![(2, 0.)];
    p.mixer[1].slots[0] = Some(SlotPlugin { id: os_model::Id::NONE,
        midi: Default::default(),
        name: "Test effect".into(),
        state: vec![1, 2, 3],
    });
    p.patterns[0].notes.push(Note::step(0, 192));
    let mut automation = p.channels[1].clone();
    automation.kind = ChannelKind::Automation;
    automation.name = Some("Keys gain".into());
    automation.mixer_track = 0;
    p.channels[1] = automation;
    p.automations.push(Automation {
        channel: 1,
        targets: vec![
            target::channel(0, target::CHANNEL_VOLUME),
            target::mixer(1, target::MIXER_PAN),
        ],
        points: vec![AutoPoint::new(0., 0.3), AutoPoint::new(1., 0.7)],
        header: Vec::new(),
        tail: Vec::new(),
        lfo: Default::default(),
    });
    let mut arr = os_flp::project::default_arrangement();
    arr.name = Some("Source arrangement".into());
    let mut pattern = Clip::new(192, 768, 0, ClipSource::Pattern(1));
    pattern.set_group(2);
    pattern.set_id(1);
    arr.clips = vec![pattern, Clip::new(192, 768, 1, ClipSource::Channel(1))];
    p.arrangements = vec![arr];
    p.current_arrangement = Some(0);
    p
}

fn destination() -> App {
    let mut app = App::new(None);
    *app.state.project = crate::app::test_project();
    app.state.project.current_arrangement = Some(0);
    let mut arr = os_flp::project::default_arrangement();
    let mut clip = Clip::new(96, 384, 0, ClipSource::Pattern(1));
    clip.set_id(1);
    clip.set_group(2);
    arr.clips.push(clip);
    app.state.project.arrangements.push(arr);
    app.state.tempo = 130.;
    app
}

fn fixture(p: Project, path: PathBuf) -> Source {
    let entries = model::entries(&p);
    Source {
        path,
        project: p,
        entries,
    }
}

fn path(label: &str) -> PathBuf {
    std::env::temp_dir().join(format!("ml-merge-{label}-{}", std::process::id()))
}

#[test]
fn selected_arrangement_preserves_dependencies_settings_and_target_ids() {
    let app = destination();
    let original = app.state.project.clone();
    let source = fixture(source_project(), path("source.lmn"));
    let mut selection = Selection::default();
    selection[Category::Arrangements as usize].insert(0);
    let options = Options {
        effects: true,
        samples: false,
        ..Options::default()
    };
    let selected = model::dependencies(&source.project, &selection, &options);
    assert_eq!(selected[Category::Patterns as usize], [1].into());
    assert_eq!(selected[Category::Channels as usize], [0].into());
    assert_eq!(selected[Category::Automation as usize], [1].into());
    assert_eq!(selected[Category::Mixer as usize], [1, 2].into());
    let plan = model::prepare(&app.state, &source, &selected, &options).unwrap();
    let (merged, _) = model::merge(&app.state, original.clone(), &source, plan, &options).unwrap();
    assert_eq!(merged.tempo, original.tempo);
    assert_eq!(merged.bar, original.bar);
    assert_eq!(
        &merged.channels[..original.channels.len()],
        original.channels.as_slice()
    );
    assert_eq!(merged.mixer[0], original.mixer[0]);
    let clips = &merged.arrangements[0].clips;
    assert_eq!(clips[0], original.arrangements[0].clips[0]);
    let ClipSource::Pattern(number) = clips[1].source else {
        panic!("imported pattern")
    };
    let pattern = merged.pattern(number).unwrap();
    let channel = merged.channel(pattern.notes[0].channel).unwrap();
    assert_ne!(number, 1);
    assert_ne!(channel.index, 0);
    assert_eq!(clips[1].position, 96);
    assert_eq!(clips[1].length, 384);
    assert_eq!(clips[1].track, 1);
    assert_ne!(clips[1].id(), clips[0].id());
    assert_ne!(clips[1].group(), clips[0].group());
    assert_eq!(pattern.notes[0].position, 96);
    let insert = merged
        .mixer
        .iter()
        .find(|m| m.index == channel.mixer_track)
        .unwrap();
    assert_eq!(insert.name.as_deref(), Some("Source strip"));
    assert_eq!(insert.slots[0], source.project.mixer[1].slots[0]);
    assert_eq!(insert.send_levels.len(), 1);
    assert_eq!(insert.send_levels[0].1, 0.);
    assert_ne!(insert.send_levels[0].0, 2);
    assert_eq!(
        merged.automations[0].targets,
        [
            target::channel(channel.index, target::CHANNEL_VOLUME),
            target::mixer(insert.index, target::MIXER_PAN),
        ]
    );
}

#[test]
fn menu_file_picker_merge_undo_redo_and_saved_project_reopen() {
    let mut app = destination();
    app.state.project.arrangements[0].clips[0].position = 192;
    app.state.playlist.sel = vec![0];
    let original = app.state.project.clone();
    let src = path("picker").with_extension("flp");
    let saved = path("saved").with_extension("lmn");
    let bytes = os_flp::project::create(&source_project())
        .unwrap()
        .to_bytes()
        .unwrap();
    std::fs::write(&src, &bytes).unwrap();
    let items = crate::views::menus::submenu(0, "Import").unwrap();
    let cmd = items(&app.state)
        .into_iter()
        .find(|i| i.label == "Merge project...")
        .unwrap()
        .cmd;
    crate::playlist::run(&mut app, cmd);
    crate::dialog::fake::answer(Some(src.clone()));
    assert!(
        app.form_click(crate::project_forms::FHit::Merge(Hit::Browse))
            .is_none()
    );
    assert!(top(&mut app).is_some_and(|f| f.ready()));
    let answer = app.form_click(crate::project_forms::FHit::Main).unwrap();
    app.answer(answer);
    assert!(
        !app.modal_open(),
        "{:?}",
        top(&mut app).and_then(|f| f.warning.clone())
    );
    assert_eq!(std::fs::read(&src).unwrap(), bytes);
    let after = app.state.project.clone();
    assert!(after.channels.len() > original.channels.len());
    assert_eq!(app.state.playlist.sel, [0]);
    assert_eq!(
        crate::playlist::clips(&app.state)[0],
        original.arrangements[0].clips[0]
    );
    crate::history::undo(&mut app.state).unwrap();
    assert_eq!(app.state.project, original);
    crate::history::redo(&mut app.state).unwrap();
    assert_eq!(app.state.project, after);
    app.save_to(saved.clone());
    let reopened = Source::open(saved.clone()).unwrap();
    let placements = |project: &Project| {
        let mut clips = project.arrangements[0]
            .clips
            .iter()
            .map(|clip| {
                (
                    clip.source,
                    clip.position,
                    clip.length,
                    clip.track,
                    clip.id(),
                    clip.group(),
                    clip.window,
                )
            })
            .collect::<Vec<_>>();
        clips.sort_by_key(|clip| (clip.3, clip.4));
        clips
    };
    assert_eq!(placements(&reopened.project), placements(&after));
    assert_eq!(
        reopened.project.automations[0].targets,
        after.automations[0].targets
    );
    assert_eq!(reopened.project.channels.len(), after.channels.len());
    std::fs::remove_file(src).unwrap();
    std::fs::remove_file(saved).unwrap();
}

#[test]
fn merging_separate_tabs_and_media_leaves_destination_samples_intact() {
    let mut app = destination();
    let dir = path("media");
    let source_dir = dir.join("source");
    let destination_dir = dir.join("destination");
    std::fs::create_dir_all(&source_dir).unwrap();
    std::fs::create_dir_all(&destination_dir).unwrap();
    let old = destination_dir.join("sample.wav");
    std::fs::write(&old, b"old sample").unwrap();
    let wave = source_dir.join("sample.wav");
    std::fs::write(&wave, b"new sample").unwrap();
    app.state.path = Some(destination_dir.join("Project.lmn"));
    app.state.project.channels[0].sample_path = Some(old.to_string_lossy().into_owned());
    let mut src = source_project();
    src.channels[0].sample_path = Some("sample.wav".into());
    src.channels[2].sample_path = Some("unavailable.wav".into());
    let source = fixture(src, source_dir.join("Vocals.lmn"));
    let mut chosen = Selection::default();
    chosen[Category::Arrangements as usize].insert(0);
    chosen[Category::Channels as usize].insert(2);
    let options = Options {
        append: false,
        timing: true,
        reveal: true,
        ..Options::default()
    };
    let all = model::dependencies(&source.project, &chosen, &options);
    let plan = model::prepare(&app.state, &source, &all, &options).unwrap();
    let (merged, summary) = model::merge(
        &app.state,
        app.state.project.clone(),
        &source,
        plan,
        &options,
    )
    .unwrap();
    assert_eq!(
        merged.arrangements[0].clips,
        app.state.project.arrangements[0].clips
    );
    assert_eq!(merged.arrangements.len(), 2);
    assert_eq!(merged.current_arrangement, Some(1));
    assert_eq!(merged.tempo, Some(112.));
    assert_eq!(merged.bar, Some((3, 4)));
    let copy = PathBuf::from(merged.channels[5].sample_path.as_deref().unwrap());
    assert!(copy.starts_with(destination_dir.join("Samples")));
    assert_eq!(std::fs::read(&copy).unwrap(), b"new sample");
    assert_eq!(std::fs::read(&old).unwrap(), b"old sample");
    assert_eq!(std::fs::read(&wave).unwrap(), b"new sample");
    assert!(summary.contains("1 media file missing"));
    let unavailable = merged
        .channels
        .iter()
        .skip(5)
        .find_map(|c| {
            c.sample_path
                .as_deref()
                .filter(|path| path.ends_with("unavailable.wav"))
        })
        .unwrap();
    assert_eq!(Path::new(unavailable), source_dir.join("unavailable.wav"));
}

#[test]
fn append_preserves_overlapping_destination_video_and_visuals() {
    let mut app = destination();
    let video = os_model::timeline::Video {
        path: "destination.mp4".into(),
        start: 1.,
        duration: 5.,
        fps: 24.,
        source_in: 0.,
        source_duration: None,
        audio: false,
        audio_db: 0,
    };
    let visual = os_model::timeline::VisualScene {
        tick: 0,
        end: 768,
        template: Default::default(),
        title: "Existing visualizer".into(),
        artist: String::new(),
        cover: None,
        automation_id: 0,
        style: Default::default(),
    };
    let timeline = &mut app.state.project.arrangements[0].timeline;
    timeline.videos.push(video.clone());
    timeline.visuals.push(visual.clone());
    let mut src = source_project();
    let timeline = &mut src.arrangements[0].timeline;
    timeline.videos.push(os_model::timeline::Video {
        path: "source.mp4".into(),
        start: 2.,
        ..video.clone()
    });
    timeline.visuals.push(os_model::timeline::VisualScene {
        tick: 192,
        title: "Imported visualizer".into(),
        ..visual.clone()
    });
    let source = fixture(src, path("visuals.lmn"));
    let mut chosen = Selection::default();
    chosen[Category::Arrangements as usize].insert(0);
    for append in [true, false] {
        let options = Options {
            append,
            samples: false,
            ..Options::default()
        };
        let all = model::dependencies(&source.project, &chosen, &options);
        let plan = model::prepare(&app.state, &source, &all, &options).unwrap();
        let (merged, summary) = model::merge(
            &app.state,
            app.state.project.clone(),
            &source,
            plan,
            &options,
        )
        .unwrap();
        assert_eq!(merged.arrangements[0].timeline.videos, [video.clone()]);
        assert_eq!(merged.arrangements[0].timeline.visuals, [visual.clone()]);
        if append {
            assert!(summary.contains("Overlapping video or visual clips"));
        } else {
            assert_eq!(merged.arrangements[1].timeline.videos.len(), 1);
            assert_eq!(merged.arrangements[1].timeline.visuals[0].tick, 96);
        }
    }
}

#[test]
fn cancel_bad_file_and_capacity_failure_keep_the_original_project() {
    let mut app = destination();
    let clip = Clip::new(0, 384, crate::playlist::TRACKS - 1, ClipSource::Pattern(1));
    app.state.project.arrangements[0].clips.push(clip);
    let original = app.state.project.clone();
    open(&mut app);
    file_chosen(&mut app, path("missing.lmn"));
    assert!(top(&mut app).unwrap().warning.is_some());
    app.answer(Reply::Button(Answer::Cancel));
    assert_eq!(app.state.project, original);
    let source = Arc::new(fixture(source_project(), path("capacity.lmn")));
    let mut form = Form::new();
    form.source = Some(source);
    form.selected[Category::Arrangements as usize].insert(0);
    form.refresh();
    accept(&mut app, form, Reply::Button(Answer::Ok));
    assert!(
        top(&mut app)
            .unwrap()
            .warning
            .as_deref()
            .unwrap()
            .contains("out of room")
    );
    assert_eq!(app.state.project, original);
    assert!(crate::history::undo(&mut app.state).is_none());
}

#[test]
fn rendered_picker_lists_scroll_and_visibility_hides_the_menu_entry() {
    let mut app = destination();
    open(&mut app);
    let mut project = source_project();
    project
        .patterns
        .extend((2..=90).map(|number| os_model::Pattern {
            number,
            name: Some(format!("Pattern {number}")),
            ..Default::default()
        }));
    let form = top(&mut app).unwrap();
    form.source = Some(Arc::new(fixture(project, PathBuf::from("Song Mix.flp"))));
    form.selected = [
        BTreeSet::from([1]),
        BTreeSet::from([0]),
        BTreeSet::from([1, 2, 3]),
        BTreeSet::from([0]),
        BTreeSet::from([1]),
    ];
    form.refresh();
    let mut canvas = os_ui::Canvas::new(1280, 800, 1.).unwrap();
    app.paint(&mut canvas, None);
    canvas
        .pixmap
        .save_png(std::env::temp_dir().join("project-merge-preview.png"))
        .unwrap();
    let rail = app
        .hits
        .iter()
        .find_map(|h| match h.action {
            Action::Dlg(DHit::Form(crate::project_forms::FHit::Merge(Hit::Scroll(
                Category::Patterns,
                rail,
                thumb,
                _,
            )))) => Some((rail, thumb)),
            _ => None,
        })
        .unwrap();
    app.mouse_move(rail.1.cx(), rail.1.cy());
    app.mouse_down();
    assert!(matches!(app.drag, Some(Drag::MergeScroll { .. })));
    app.mouse_move(rail.0.cx(), rail.0.bottom() - 3.);
    assert!(top(&mut app).unwrap().scroll[Category::Patterns as usize] > 80);
    app.mouse_up();
    app.answer(Reply::Button(Answer::Cancel));
    let original = app.state.project.clone();
    crate::settings_file::set_flag(VISIBILITY, false);
    assert!(
        !(crate::views::menus::submenu(0, "Import").unwrap())(&app.state)
            .iter()
            .any(|i| i.label == "Merge project...")
    );
    open(&mut app);
    assert!(!app.modal_open());
    assert_eq!(app.state.project, original);
}

#[test]
fn mixer_only_copies_master_as_an_insert_without_replacing_the_destination() {
    let app = destination();
    let original = app.state.project.clone();
    let mut p = source_project();
    p.mixer[0].volume = Some(0.39);
    let source = fixture(p, path("mixer-only.lmn"));
    let mut selection = Selection::default();
    selection[Category::Mixer as usize].insert(0);
    let options = Options::default();
    let plan = model::prepare(&app.state, &source, &selection, &options).unwrap();
    let (merged, _) = model::merge(&app.state, original.clone(), &source, plan, &options).unwrap();
    assert_eq!(merged.mixer[0], original.mixer[0]);
    let insert = merged
        .mixer
        .iter()
        .find(|m| m.name.as_deref() == Some("Imported Master"))
        .unwrap();
    assert_ne!(insert.index, 0);
    assert_eq!(insert.routes, [0]);
    assert_eq!(insert.volume, Some(0.39));
    assert_eq!(merged.channels, original.channels);
    assert_eq!(merged.patterns, original.patterns);
    assert_eq!(merged.arrangements, original.arrangements);
}

#[test]
fn bad_media_destination_aborts_without_changing_the_project() {
    let mut app = destination();
    let dir = path("media-failure");
    let source_dir = dir.join("source");
    let destination_dir = dir.join("destination");
    std::fs::create_dir_all(&source_dir).unwrap();
    std::fs::create_dir_all(&destination_dir).unwrap();
    let blocked = destination_dir.join("Samples");
    std::fs::write(&blocked, b"preserve me").unwrap();
    std::fs::write(source_dir.join("kick.wav"), b"sample").unwrap();
    app.state.path = Some(destination_dir.join("Project.lmn"));
    let original = app.state.project.clone();
    let mut src = source_project();
    src.channels[0].sample_path = Some("kick.wav".into());
    let mut form = Form::new();
    form.source = Some(Arc::new(fixture(src, source_dir.join("Kick.lmn"))));
    form.selected[Category::Channels as usize].insert(0);
    form.refresh();
    accept(&mut app, form, Reply::Button(Answer::Ok));
    assert!(
        top(&mut app)
            .unwrap()
            .warning
            .as_deref()
            .unwrap()
            .contains("Could not copy")
    );
    assert_eq!(app.state.project, original);
    assert_eq!(std::fs::read(blocked).unwrap(), b"preserve me");
    assert!(crate::history::undo(&mut app.state).is_none());
}

#[test]
fn imported_modulation_follows_new_channel_and_effect_identities(){
    use os_model::modulation::{Plugin,Owner,Source as ModSource,Route};
    let app=destination();let mut project=source_project();
    for owner in [Owner::Channel(0),Owner::Effect(1,0)] {project.plugin_modulation.push(Plugin{owner,sources:vec![ModSource::default()],routes:vec![Route{source:0,parameter:0,base:0.4,amount:0.25}],..Plugin::default()});}
    let source=fixture(project,path("modulation.lmn"));let mut selection=Selection::default();selection[Category::Channels as usize].insert(0);selection[Category::Mixer as usize].insert(1);
    let options=Options{effects:true,reuse:true,samples:false,..Options::default()};let selected=model::dependencies(&source.project,&selection,&options);let plan=model::prepare(&app.state,&source,&selected,&options).unwrap();
    let (merged,_)=model::merge(&app.state,app.state.project.clone(),&source,plan,&options).unwrap();
    let channel=merged.channels.iter().find(|c|c.name.as_deref()==Some("Source keys")).unwrap();let fx=merged.mixer.iter().find(|m|m.name.as_deref()==Some("Source strip")).unwrap();
    assert_ne!(channel.index,0);assert_ne!(fx.index,1);assert!(merged.plugin_modulation.iter().any(|p|p.owner==Owner::Channel(channel.index)));assert!(merged.plugin_modulation.iter().any(|p|p.owner==Owner::Effect(fx.index,0)));assert!(merged.plugin_modulation.iter().all(|p|p.owner.exists(&merged)));
}
