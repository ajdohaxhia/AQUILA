// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use crate::{app::Action, dialog::DHit};

fn fixture() -> (App, tempfile::TempDir, usize) {
    let dir = tempfile::tempdir().unwrap();
    let audio: Vec<f32> = (0..44100)
        .flat_map(|n| {
            let v = (n as f32 * 440. * std::f32::consts::TAU / 44100.).sin() * 0.1;
            [v, v]
        })
        .collect();
    os_engine::wav::write_f32_stereo(&mut std::fs::File::create(dir.path().join("input.wav")).unwrap(), 44100, &audio).unwrap();
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
    let i = pl::add_audio_clip(&mut app.state, dir.path().join("input.wav").to_str().unwrap(), 8, 384).unwrap();
    pl::clip_ids(&mut app.state);
    (app, dir, i)
}

/// What the work would leave: a file for each of the stems.
fn made(dir: &tempfile::TempDir, stems: &[Stem]) {
    for stem in stems { std::fs::copy(dir.path().join("input.wav"), dir.path().join(format!("{}.wav", stem.name()))).unwrap(); }
}

fn press(app: &mut App, hits: &[Hit]) { for hit in hits { app.dialog_click(DHit::Stems(*hit)); } }

fn options(app: &mut App) -> Options { window::form(app).expect("the window is open").options }

fn at(stem: Stem) -> usize { PARTS.iter().position(|p| p.stem == stem).unwrap() }

/// As if the work had begun.
fn working(app: &mut App, i: usize, options: Options) -> mpsc::Sender<Event> {
    let (original, channel) = source(&app.state, i).unwrap();
    app.show_form(Body::Stems(Box::new(Form::new(i, &channel, options))));
    window::form(app).unwrap().begin();
    let (tx, rx) = mpsc::channel();
    app.stem_job = Some(Job { rx, cancel: Default::default(), original, channel, options, away: None, done: None });
    tx
}

#[test]
fn what_can_be_chosen_always_adds_up_to_the_song() {
    use Stem::*;
    let mut o = Options::default();
    assert_eq!(o.stems(), [Vocals, Drums, Bass, Other]);
    assert_eq!(CHOICES.map(u16::count_ones).to_vec(), [4, 6, 7]);
    o.apply(Hit::Parts(1));
    assert_eq!(o.stems(), [Vocals, Drums, Bass, Guitar, Piano, Other]);
    // The voices one by one, and together again. What is off stays off.
    o.apply(Hit::Open(0));
    assert_eq!(o.stems(), [Lead, Backing, Drums, Bass, Guitar, Piano, Other]);
    assert_eq!(o.shown, CHOICES[2]);
    o.apply(Hit::Part(at(Backing)));
    o.apply(Hit::Open(0));
    assert_eq!(o.stems(), [Vocals, Drums, Bass, Guitar, Piano, Other]);
    o.apply(Hit::Part(at(Vocals)));
    o.apply(Hit::Open(0));
    assert_eq!(o.stems(), [Drums, Bass, Guitar, Piano, Other]);
    o.apply(Hit::Part(at(Vocals)));
    assert_eq!(o.stems(), [Drums, Bass, Guitar, Piano, Other], "a part that is not in the window cannot be taken");
    assert!(o.valid());
    for stem in [Drums, Bass, Guitar, Piano] { o.apply(Hit::Part(at(stem))); }
    assert!(o.stems() == [Other] && !o.valid(), "everything else alone is the song");
}

#[test]
fn the_window_shows_every_part_and_opens_from_the_menu() {
    let (mut app, _dir, i) = fixture();
    assert!(pl::clip_menu(&app.state, i, 0., 0.).items.iter().any(|x| x.label == "Stem separation..." && x.cmd == pl::Cmd::SeparateStems(i)));
    let before = app.state.project.clone();
    for (design, size) in [(true, (1280, 800)), (false, (1280, 800)), (true, (800, 500))] {
        if design { app.set_design(os_theme::design::Design::Lemon, false); }
        app.state.screen = (size.0 as f32, size.1 as f32);
        let mut canvas = os_ui::Canvas::new(size.0, size.1, 1.).unwrap();
        let place = |app: &App, hit: Hit| app.hits.iter().rev().find(|h| h.action == Action::Dlg(DHit::Stems(hit))).map(|h| h.rect);
        pl::run(&mut app, pl::Cmd::SeparateStems(i));
        for n in 0..CHOICES.len() {
            press(&mut app, &[Hit::Parts(n)]);
            app.paint(&mut canvas, None);
            let sheet = app.state.dialogs.last().unwrap().rect.get();
            let parts = (0..PARTS.len()).filter(|k| CHOICES[n] & (1 << k) != 0);
            let rest = [Hit::Open(0), Hit::Source(SourceAction::MuteClip), Hit::Source(SourceAction::MuteTrack), Hit::Source(SourceAction::Keep), Hit::Group, Hit::Route, Hit::LimitCpu, Hit::Best, Hit::Go, Hit::Close];
            let mut rows = Vec::new();
            for hit in parts.map(Hit::Part).chain((0..CHOICES.len()).map(Hit::Parts)).chain(rest) {
                let r = place(&app, hit).unwrap_or_else(|| panic!("{n} without {hit:?}"));
                assert!(r.x >= sheet.x && r.right() <= sheet.right() && r.y >= sheet.y && r.bottom() <= sheet.bottom(), "{hit:?}");
                if matches!(hit, Hit::Part(_)) { rows.push(r); }
            }
            assert_eq!(rows.len() as u32, CHOICES[n].count_ones());
            assert!(rows.windows(2).all(|w| w[0].bottom() <= w[1].y + 0.01), "one under the other");
        }
        // Without anything taken out there is nothing to do.
        let all = options(&mut app).stems();
        for stem in all.iter().filter(|s| **s != Stem::Other) { press(&mut app, &[Hit::Part(at(*stem))]); }
        app.paint(&mut canvas, None);
        assert!(place(&app, Hit::Go).is_none() && place(&app, Hit::Close).is_some());
        press(&mut app, &[Hit::Go]);
        assert!(app.stem_job.is_none());
        press(&mut app, &[Hit::Close]);
        assert!(app.state.dialogs.is_empty());
    }
    assert_eq!(app.state.project, before);
}

#[test]
fn the_wave_opens_as_far_as_the_networks_have_come() {
    use stem_engine::{Progress, FINE};
    let (mut app, _dir, i) = fixture();
    let all = Options { shown: CHOICES[2], selected: CHOICES[2], ..Options::default() };
    let tx = working(&mut app, i, all);
    let mut canvas = os_ui::Canvas::new(1280, 800, 1.).unwrap();
    app.paint(&mut canvas, None);
    assert!(!app.hits.iter().any(|h| matches!(h.action, Action::Dlg(DHit::Stems(Hit::Part(_) | Hit::Parts(_) | Hit::Open(_) | Hit::Go)))), "nothing can be changed now");
    assert!([Hit::Stop, Hit::Close].iter().all(|hit| app.hits.iter().any(|h| h.action == Action::Dlg(DHit::Stems(*hit)))));
    tx.send(Event::At(Progress::Separating(0.1))).unwrap();
    for stem in [Stem::Drums, Stem::Bass, Stem::Vocals, Stem::Other] { tx.send(Event::At(Progress::Heard(0, stem, 0, vec![0.3; FINE / 2]))).unwrap(); }
    tick(&mut app);
    let form = window::form(&mut app).unwrap();
    assert_eq!(form.bar(), (10, crate::dialog::PERCENT));
    let front = |form: &mut Form, stem: Stem| { form.settle(); form.opened(stem) };
    assert!((front(form, Stem::Drums) - 0.5).abs() < 0.01);
    assert_eq!(front(form, Stem::Lead), 0.0, "the voices are not divided yet");
    tx.send(Event::At(Progress::Heard(1, Stem::Lead, 0, vec![0.3; FINE / 4]))).unwrap();
    tick(&mut app);
    assert!((front(window::form(&mut app).unwrap(), Stem::Lead) - 0.25).abs() < 0.01);
    app.paint(&mut canvas, None);
    // Another question over the window, and the work goes on under it.
    app.show_msg(Msg::new(Kind::Question, "Confirm", spans(&["Save the changes?"]), &[Answer::Yes, Answer::No], Then::Nothing));
    tx.send(Event::At(Progress::Separating(0.5))).unwrap();
    tick(&mut app);
    assert_eq!(window::form(&mut app).unwrap().bar().0, 50);
    assert_eq!(app.state.dialogs.len(), 2);
}

#[test]
fn stopping_waits_for_the_work_and_changes_nothing() {
    let (mut app, _dir, i) = fixture();
    let before = app.state.project.clone();
    let tx = working(&mut app, i, Options::default());
    for named in [winit::keyboard::NamedKey::Space, winit::keyboard::NamedKey::Enter] {
        key(&mut app, &winit::keyboard::Key::Named(named));
        assert!(window::form(&mut app).is_some(), "a key that was meant for something else");
    }
    press(&mut app, &[Hit::Stop]);
    assert!(app.stem_job.as_ref().unwrap().cancel.load(Ordering::Relaxed));
    tick(&mut app);
    assert!(window::form(&mut app).is_some(), "until it has stopped nothing else can be opened");
    tx.send(Event::Done(Err("Cancelled".into()))).unwrap();
    tick(&mut app);
    assert!(app.state.dialogs.is_empty() && app.stem_job.is_none());
    assert!(app.state.message.as_ref().is_some_and(|m| m.contains("cancelled")));
    assert_eq!(app.state.project, before);
    // And a work that fails says why.
    let tx = working(&mut app, i, Options::default());
    tx.send(Event::Done(Err("The disk is full".into()))).unwrap();
    tick(&mut app);
    let Body::Msg(m) = &app.state.dialogs.last().unwrap().body else { panic!("a message") };
    assert!(m.plain().starts_with("The disk is full") && app.state.project == before);
}

#[test]
fn a_part_that_is_not_in_the_song_makes_no_track() {
    let (mut app, dir, i) = fixture();
    let all = Options { shown: SIX, selected: SIX, ..Options::default() };
    let tx = working(&mut app, i, all);
    let before = app.state.project.channels.len();
    let out = crate::job_scratch::create(dir.path(), "stems", &[]).unwrap();
    let there = vec![Stem::Vocals, Stem::Drums, Stem::Bass, Stem::Other];
    for stem in &there { std::fs::copy(dir.path().join("input.wav"), out.path().join(format!("{}.wav", stem.name()))).unwrap(); }
    tx.send(Event::Done(Ok((out, there)))).unwrap();
    tick(&mut app);
    assert!(app.state.dialogs.is_empty() && app.stem_job.is_none());
    assert_eq!(app.state.project.channels.len(), before + 4);
    assert_eq!(app.state.message.as_deref(), Some("Stems ready: Vocals, Drums, Bass, Everything else. Not in this song: Guitar, Piano."));
}

#[test]
fn one_works_on_while_the_song_comes_apart() {
    use stem_engine::{Progress, FINE};
    let (mut app, dir, i) = fixture();
    let tx = working(&mut app, i, Options::default());
    key(&mut app, &winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape));
    assert!(app.state.dialogs.is_empty() && app.stem_job.is_some(), "the window goes, the work does not");
    let id = pl::clips(&app.state)[i].id;
    for news in [Progress::Separating(0.0), Progress::Heard(0, Stem::Drums, 0, vec![0.3; FINE / 2]), Progress::Separating(0.4)] { tx.send(Event::At(news)).unwrap(); }
    tick(&mut app);
    assert_eq!(app.state.apart, Some((id, 0.4)), "the clip shows how far it is");
    let mut canvas = os_ui::Canvas::new(1280, 800, 1.).unwrap();
    app.paint(&mut canvas, None);
    // The same command brings its window back, as far as it is.
    request(&mut app, i);
    let form = window::form(&mut app).unwrap();
    form.settle();
    assert!(form.bar().0 == 40 && (form.opened(Stem::Drums) - 0.5).abs() < 0.01 && app.state.apart.is_none());
    press(&mut app, &[Hit::Close]);
    // Meanwhile the clip is moved and cut, its channel gets another volume, and a window is open when the work ends.
    let clip = &mut pl::arr_mut(&mut app.state).clips[i];
    (clip.position, clip.length, clip.window) = (960, 200, Some((100., 300.)));
    let os_model::ClipSource::Channel(index) = clip.source else { panic!() };
    app.state.project.channels.iter_mut().find(|c| c.index == index).unwrap().name = Some("Song".into());
    app.show_msg(Msg::new(Kind::Question, "Confirm", spans(&["Save the changes?"]), &[Answer::Yes, Answer::No], Then::Nothing));
    let before = pl::clips(&app.state).len();
    let out = crate::job_scratch::create(dir.path(), "stems", &[]).unwrap();
    for stem in Options::default().stems() { std::fs::copy(dir.path().join("input.wav"), out.path().join(format!("{}.wav", stem.name()))).unwrap(); }
    tx.send(Event::Done(Ok((out, Options::default().stems())))).unwrap();
    tick(&mut app);
    assert!(pl::clips(&app.state).len() == before && app.state.dialogs.len() == 1, "not under somebody's hands");
    app.dialog_click(DHit::Button(1));
    tick(&mut app);
    assert!(app.stem_job.is_none() && app.state.apart.is_none() && app.state.dialogs.is_empty());
    let new = &pl::clips(&app.state)[before..];
    assert_eq!(new.len(), 4);
    assert!(new.iter().all(|c| (c.position, c.length, c.window) == (960, 200, Some((100., 300.)))), "where the clip is now");
    assert!(app.state.project.channels.last().unwrap().name.as_ref().unwrap().starts_with("Song - "));
}

#[test]
fn another_project_ends_a_work_that_is_out_of_sight() {
    let (mut app, _dir, i) = fixture();
    let _tx = working(&mut app, i, Options::default());
    press(&mut app, &[Hit::Close]);
    let cancel = app.stem_job.as_ref().unwrap().cancel.clone();
    app.empty_project();
    assert!(app.stem_job.is_none() && app.state.apart.is_none() && cancel.load(Ordering::Relaxed));
}

#[test]
fn nothing_is_downloaded_before_somebody_says_so() {
    let (mut app, _dir, i) = fixture();
    let before = app.state.project.clone();
    assert!(!at_hand(practice_options()), "use a clean test profile");
    selected(&mut app, i, practice_options());
    let Body::Msg(msg) = &app.state.dialogs.last().unwrap().body else { panic!("a question") };
    assert!(msg.plain().contains("166 MB") && msg.then == Then::StemDownload(i, practice_options()), "{}", msg.plain());
    app.dialog_click(DHit::Button(1));
    assert!(app.state.dialogs.is_empty() && app.stem_job.is_none());
    assert_eq!(app.state.project, before);
}

#[test]
fn the_parts_lie_under_the_song_and_can_be_undone() {
    let (mut app, dir, i) = fixture();
    let mut original = pl::clips(&app.state)[i].clone();
    original.window = Some((125., 750.));
    original.length = 120;
    pl::arr_mut(&mut app.state).clips[i] = original.clone();
    let (_, channel) = source(&app.state, i).unwrap();
    let before = app.state.project.clone();
    let options = Options::default();
    assert!(import(&mut app.state, &original, &channel, dir.path(), options).is_err(), "there are no files yet");
    assert_eq!(app.state.project, before);
    made(&dir, &options.stems());
    import(&mut app.state, &original, &channel, dir.path(), options).unwrap();
    assert!(pl::clips(&app.state)[i].muted);
    for clip in pl::clips(&app.state).iter().rev().take(4) {
        assert_eq!((clip.position, clip.length, clip.window, clip.muted), (384, 120, original.window, false));
        assert_ne!(clip.track, original.track);
    }
    let after = app.state.project.clone();
    assert_eq!(after.channels.len(), before.channels.len() + 4);
    crate::history::undo(&mut app.state);
    assert_eq!((&before.channels, &before.arrangements), (&app.state.project.channels, &app.state.project.arrangements));
    crate::history::redo(&mut app.state);
    assert_eq!((&after.channels, &after.arrangements), (&app.state.project.channels, &app.state.project.arrangements));
    pl::arr_mut(&mut app.state).clips.remove(i);
    assert!(import(&mut app.state, &original, &channel, dir.path(), options).is_err(), "the clip is gone");
}

#[test]
fn only_the_chosen_parts_are_needed() {
    for stems in [&[Stem::Vocals][..], &[Stem::Bass, Stem::Other], &[Stem::Lead, Stem::Backing, Stem::Other], &[Stem::Guitar, Stem::Piano]] {
        let (mut app, dir, i) = fixture();
        let before = app.state.project.clone();
        request(&mut app, i);
        press(&mut app, &[Hit::Parts(if stems.contains(&Stem::Lead) { 2 } else { 1 })]);
        for stem in options(&mut app).stems() { if !stems.contains(&stem) { press(&mut app, &[Hit::Part(at(stem))]); } }
        let options = options(&mut app);
        assert_eq!(options.stems(), stems);
        press(&mut app, &[Hit::Close]);
        let (original, channel) = source(&app.state, i).unwrap();
        made(&dir, stems);
        import(&mut app.state, &original, &channel, dir.path(), options).unwrap();
        let added = &app.state.project.channels[before.channels.len()..];
        assert_eq!(added.len(), stems.len());
        for (channel, stem) in added.iter().zip(stems) { assert!(channel.sample_path.as_ref().unwrap().ends_with(&format!("{}.wav", stem.name()))); }
    }
}

#[test]
fn the_parts_need_as_many_free_tracks() {
    let (mut app, dir, i) = fixture();
    let (original, channel) = source(&app.state, i).unwrap();
    let one = Options { selected: bit(Stem::Vocals), ..Options::default() };
    let tracks = &mut pl::arr_mut(&mut app.state).tracks;
    for t in tracks.iter_mut() { t.name = Some("Reserved".into()); }
    tracks[20].name = None;
    assert_eq!(Placement::new(&app.state, original.track, one).unwrap().rows, [20]);
    assert!(Placement::new(&app.state, original.track, Options::default()).is_err());
    made(&dir, &[Stem::Vocals]);
    import(&mut app.state, &original, &channel, dir.path(), one).unwrap();
    assert_eq!(pl::clips(&app.state).last().unwrap().track, 20);
}

#[test]
fn groups_mixer_tracks_and_the_source_are_undoable() {
    for action in [SourceAction::MuteClip, SourceAction::MuteTrack, SourceAction::Keep] {
        let (mut app, dir, i) = fixture();
        let audio = dir.path().join("input.wav");
        let (original, channel) = source(&app.state, i).unwrap();
        let occupied = pl::add_audio_clip(&mut app.state, audio.to_str().unwrap(), original.track + 1, 960).unwrap();
        let original_route = app.state.project.channels[0].mixer_track;
        request(&mut app, i);
        let off = [Stem::Vocals, Stem::Drums, Stem::Bass, Stem::Other].map(|s| Hit::Part(at(s)));
        press(&mut app, &[Hit::Parts(1)]);
        press(&mut app, &off);
        press(&mut app, &[Hit::Source(action), Hit::Group, Hit::Route, Hit::LimitCpu]);
        let options = options(&mut app);
        let stems = [Stem::Guitar, Stem::Piano];
        assert_eq!(options.stems(), stems);
        assert_eq!((options.source, options.grouped, options.route, options.limit_cpu), (action, true, true, true));
        press(&mut app, &[Hit::Close]);
        let before = app.state.project.clone();
        made(&dir, &stems);
        import(&mut app.state, &original, &channel, dir.path(), options).unwrap();
        assert_eq!(pl::clips(&app.state)[i].muted, action == SourceAction::MuteClip);
        assert_eq!(pl::track_on(&app.state, original.track), action != SourceAction::MuteTrack);
        assert_eq!(pl::clips(&app.state)[occupied].track, original.track + 3);
        let added = &app.state.project.channels[before.channels.len()..];
        assert_eq!(added.len(), 2);
        assert_ne!(added[0].mixer_track, added[1].mixer_track);
        for (offset, (channel, stem)) in added.iter().zip(stems).enumerate() {
            let row = original.track + 1 + offset as u16;
            assert_eq!(pl::group_track(&app.state, row), Some(original.track));
            assert!(channel.sample_path.as_deref().unwrap().ends_with(&format!("{}.wav", stem.name())));
            assert!(channel.mixer_track != 0 && channel.mixer_track != original_route);
            assert_eq!(crate::mixer::track(&app.state, channel.mixer_track).unwrap().name, channel.name);
        }
        let after = app.state.project.clone();
        let saved = os_flp::project::create(&after).unwrap().to_bytes().unwrap();
        let file = os_flp::FlpFile::parse(&saved).unwrap();
        let (reopened, _) = os_flp::project::load_for_open(&file).unwrap();
        let arrangement = reopened.arrangement().unwrap();
        assert_eq!(arrangement.tracks[usize::from(original.track)].enabled, action != SourceAction::MuteTrack);
        for (offset, channel) in added.iter().enumerate() {
            let row = original.track + 1 + offset as u16;
            assert!(arrangement.tracks[usize::from(row)].grouped);
            assert_eq!(reopened.channel(channel.index).unwrap().mixer_track, channel.mixer_track);
            assert!(arrangement.clips.iter().any(|clip| clip.track == row && clip.source == ClipSource::Channel(channel.index)));
        }
        crate::history::undo(&mut app.state);
        assert_eq!((&app.state.project.channels, &app.state.project.arrangements, &app.state.project.mixer), (&before.channels, &before.arrangements, &before.mixer));
        crate::history::redo(&mut app.state);
        assert_eq!((&app.state.project.channels, &app.state.project.arrangements, &app.state.project.mixer), (&after.channels, &after.arrangements, &after.mixer));
    }
}

/// The window as it is seen, before the work and during it, for whoever wants to look: `AQUILA_SHOTS` is the folder.
#[test]
fn pictures() {
    let Some(folder) = std::env::var_os("AQUILA_SHOTS").map(PathBuf::from) else { return };
    std::fs::create_dir_all(&folder).unwrap();
    crate::prefs::set_choice(&crate::prefs::INTERFACE_LANGUAGE, 5);
    let mut canvas = os_ui::Canvas::new(2880, 1800, 2.).unwrap();
    for (n, name) in ["quattro", "sei", "sette"].into_iter().enumerate() {
        let mut app = crate::stem_separation::tests::song();
        press(&mut app, &[Hit::Parts(n)]);
        window::form(&mut app).unwrap().settle();
        app.paint(&mut canvas, None);
        canvas.pixmap.save_png(folder.join(format!("parti-{name}.png"))).unwrap();
    }
    let mut app = song();
    press(&mut app, &[Hit::Parts(2)]);
    let form = window::form(&mut app).unwrap();
    form.begin();
    form.example(0.72, 0.4, 0.0);
    app.paint(&mut canvas, None);
    canvas.pixmap.save_png(folder.join("parti-al-lavoro.png")).unwrap();
    app.state.dialogs.clear();
    app.state.hide(crate::app::Win::ChannelRack);
    let clip = &mut pl::arr_mut(&mut app.state).clips[0];
    (clip.position, clip.length, clip.track) = (0, 384 * 12, 1);
    app.state.apart = Some((pl::clips(&app.state)[0].id, 0.43));
    app.paint(&mut canvas, None);
    canvas.pixmap.save_png(folder.join("parti-intanto.png")).unwrap();
    crate::prefs::set_choice(&crate::prefs::INTERFACE_LANGUAGE, 0);
}

/// A song in the Playlist, with the window over it.
fn song() -> App {
    let (mut app, _dir, i) = fixture();
    app.set_design(os_theme::design::Design::Lemon, false);
    app.state.screen = (1440.0, 900.0);
    let ClipSource::Channel(index) = pl::clips(&app.state)[i].source else { panic!("an audio clip") };
    app.state.project.channels.iter_mut().find(|c| c.index == index).unwrap().name = Some("Le tre di notte".into());
    request(&mut app, i);
    window::form(&mut app).unwrap().example(0.0, 0.0, 0.0);
    app
}
