// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use super::*;
use os_ui::Canvas;

fn studio() -> (App, Canvas) {
    let mut app = App::new(None);
    crate::prefs::set_check(&crate::dock::ONE_WINDOW, true);
    app.set_design(os_theme::design::Design::Lemon, false);
    app.plugins = crate::plugins::Plugins::builtins();
    app.start_no_tracks();
    let mut canvas = Canvas::new(1440, 900, 1.0).unwrap();
    app.paint(&mut canvas, None);
    (app, canvas)
}

fn there(app: &App, act: Act) -> Option<Rect> { app.hits.iter().rev().find(|hit| hit.action == Action::Stage(act)).map(|hit| hit.rect) }

/// Four phrases of a singer: (start, seconds, semitone) of every note.
const SUNG: [(f64, f64, f64); 10] = [
    (1.0, 0.5, 60.0), (1.5, 0.5, 62.0), (2.0, 0.9, 64.0), (4.0, 0.5, 67.0), (4.5, 1.1, 65.0),
    (7.0, 0.4, 64.0), (7.4, 0.4, 62.0), (7.8, 0.9, 60.0), (10.0, 0.6, 55.0), (10.6, 1.2, 60.0),
];

fn singer_in(path: &std::path::Path) {
    let rate = 44_100u32;
    let mut turn = 0.0f64;
    let samples: Vec<f32> = (0..rate as usize * 13).map(|n| {
        let t = n as f64 / f64::from(rate);
        let Some((start, long, pitch)) = SUNG.iter().find(|(start, long, _)| (*start..start + long).contains(&t)) else { return 0.0 };
        turn += 440.0 * 2f64.powf((pitch - 69.0) / 12.0) / f64::from(rate);
        let edge = ((t - start) / 0.02).min((start + long - t) / 0.02).clamp(0.0, 1.0);
        ((1..9).map(|k| (std::f64::consts::TAU * turn * f64::from(k)).sin() / f64::from(k)).sum::<f64>() * 0.16 * edge) as f32
    }).collect();
    let sample = tesla::sample::Sample::from_channels(rate, vec![samples], tesla::sample::Format::Float32);
    std::fs::write(path, tesla::wav::write(&sample, tesla::wav::Depth::Own)).unwrap();
}

/// A song at 120 whose singer lies by himself on a track, and the stage over it, once he was listened to.
fn on_stage() -> (App, Canvas, tempfile::TempDir) {
    let (mut app, mut canvas) = studio();
    app.state.tempo = 120.0;
    app.state.project.tempo = Some(120.0);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vocals.wav");
    singer_in(&path);
    pl::drop_audio_clip(&mut app.state, &path.to_string_lossy(), 0, 0).unwrap();
    app.act(Action::Stage(Act::Open));
    let until = Instant::now() + std::time::Duration::from_secs(20);
    while app.state.stage.as_ref().unwrap().notes.is_empty() {
        tick(&mut app);
        assert!(Instant::now() < until, "{:?}", app.state.message);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    app.paint(&mut canvas, None);
    (app, canvas, dir)
}

#[test]
fn a_singer_is_heard_note_by_note_and_breath_by_breath() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vocals.wav");
    singer_in(&path);
    let sample = os_engine::sample::load_shared(&path).unwrap();
    let heard = hear(&sample.left, &sample.right, sample.rate);
    assert_eq!(heard.phrases.len(), 4, "{:?}", heard.phrases);
    for (phrase, (start, end)) in heard.phrases.iter().zip([(1.0, 2.9), (4.0, 5.6), (7.0, 8.7), (10.0, 11.8)]) {
        assert!((phrase.start - start).abs() < 0.03 && (phrase.end - end).abs() < 0.05, "{phrase:?} for {start}..{end}");
    }
    for (start, long, pitch) in SUNG {
        let middle = start + long / 2.0;
        let note = heard.notes.iter().find(|note| (note.0..note.1).contains(&middle)).unwrap_or_else(|| panic!("nothing at {middle}: {:?}", heard.notes));
        assert!((f64::from(note.2) - pitch).abs() < 0.3 && (note.0 - start).abs() < 0.07 && (note.1 - start - long).abs() < 0.07, "{note:?} for {start}, {long}, {pitch}");
    }
}

/// The voices of a song that was taken apart lie on two tracks: the singer goes and the backing voices stay, in this song and in the next.
#[test]
fn the_backing_voices_stay_without_the_singer() {
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, mut canvas) = studio();
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join(".ml-stems-1-voices");
    std::fs::create_dir_all(&folder).unwrap();
    for (row, name) in ["backing", "lead"].into_iter().enumerate() {
        let path = folder.join(format!("{name}.wav"));
        singer_in(&path);
        pl::drop_audio_clip(&mut app.state, &path.to_string_lossy(), row as u16, 0).unwrap();
        app.state.project.channels.last_mut().unwrap().mixer_track = row as u16 + 1;
    }
    let levels = |app: &App| [2, 1].map(|n| crate::mixer::track(&app.state, n).unwrap().volume);
    let before = levels(&app);
    app.act(Action::Stage(Act::Open));
    assert_eq!(app.state.stage.as_ref().unwrap().original.as_ref().map(|(index, _)| *index), app.state.project.channels.last().map(|channel| channel.index), "the lead is the singer");
    assert_eq!(levels(&app), [Some(0.0), Some(0.0)], "both go at first");
    app.act(Action::Stage(Act::Singer(1)));
    assert_eq!(levels(&app), [Some(0.0), Some(0.8)], "only the backing voices");
    assert!(app.stem_job.is_none() && !app.state.stage.as_ref().unwrap().splitting && !app.modal_open(), "there is nothing left to take apart");
    app.paint(&mut canvas, None);
    shot(&canvas, "backing");
    app.act(Action::Stage(Act::Singer(2)));
    assert_eq!(levels(&app), [Some(0.42), Some(0.42)], "both softly");
    app.act(Action::Stage(Act::Singer(1)));
    app.act(Action::Stage(Act::Open));
    assert!(app.state.stage.is_none());
    assert_eq!(levels(&app), before, "nobody sang in his place");
    app.act(Action::Stage(Act::Open));
    assert_eq!((app.state.stage.as_ref().unwrap().singer, levels(&app)), (1, [Some(0.0), Some(0.8)]), "as it was chosen");
    app.act(Action::Stage(Act::Singer(0)));
    assert!(parts() == crate::stem_separation::practice_options(), "the next songs are taken apart as quickly as before");
}

/// Where the voices are still one, choosing the backing voices takes them apart; whoever does not want that hears none of them.
#[test]
fn the_backing_voices_are_taken_out_when_they_are_asked_for() {
    use crate::dialog::{Answer, Reply, Then};
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _, _dir) = on_stage();
    app.act(Action::Stage(Act::Singer(1)));
    let question = app.state.dialogs.last().and_then(|m| match &m.body { crate::dialog::Body::Msg(msg) => Some(msg.then.clone()), _ => None });
    assert_eq!(question, Some(Then::StemDownload(0, crate::stem_separation::voices_options())), "use a clean test profile");
    assert!(app.state.stage.as_ref().unwrap().splitting && parts() == crate::stem_separation::two_voices_options());
    app.answer(Reply::Button(Answer::No));
    tick(&mut app);
    let stage = app.state.stage.as_ref().unwrap();
    assert!(!stage.splitting && stage.singer == 0 && stage.original.is_some(), "{}", stage.singer);
    app.act(Action::Stage(Act::Singer(0)));
}

#[test]
fn an_empty_song_asks_for_one_and_escape_leaves() {
    // The stage takes and gives back the one microphone that other tests listen to.
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, mut canvas) = studio();
    app.act(Action::Stage(Act::Open));
    app.paint(&mut canvas, None);
    assert!(there(&app, Act::Song).is_some() && there(&app, Act::Sing).is_none());
    // Nothing of the program under it can be reached.
    let behind = app.hits.iter().filter(|hit| !matches!(hit.action, Action::Stage(_) | Action::Swallow)).map(|hit| format!("{:?}", hit.action)).collect::<Vec<_>>();
    assert!(behind.is_empty(), "{behind:?}");
    app.key(&winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape), false, false);
    assert!(app.state.stage.is_none());
    assert!(crate::new_tracks::empty(&app.state));
}

/// Somebody sings to what another device plays: no song is asked for, the microphone is open with its sound, and what
/// is there to choose is about the voice. A take is as long as its singer wants.
#[test]
fn somebody_sings_without_a_song() {
    // The stage takes and gives back the one microphone that other tests listen to.
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, mut canvas) = studio();
    app.act(Action::Stage(Act::Open));
    app.paint(&mut canvas, None);
    shot(&canvas, "alone-1");
    let rect = there(&app, Act::Alone).expect("beside the song to choose");
    assert!(there(&app, Act::Song).unwrap().bottom() < rect.y);
    app.mouse_move(rect.cx(), rect.cy());
    app.mouse_down();
    app.mouse_up();
    app.paint(&mut canvas, None);
    shot(&canvas, "alone-2");
    assert!(app.on_stage && app.state.stage.as_ref().unwrap().microphone.is_some());
    for act in [Act::Tune(0), Act::Echo(2), Act::Ears(1), Act::Keys, Act::Sing, Act::Microphone] { assert!(there(&app, act).is_some(), "{act:?}"); }
    for act in [Act::Song, Act::Alone, Act::Words, Act::Key(1), Act::Singer(0)] { assert!(there(&app, act).is_none(), "{act:?}"); }
    // The voice keeps to every note until its key is known, and follows it then.
    let sound = |app: &App| { let sound = sound_of(&app.state); (sound.key, sound.scale) };
    assert_eq!(sound(&app), (0, 0));
    app.act(Action::Stage(Act::Keys));
    assert!(app.state.playlist.popup.take().is_some_and(|popup| popup.items.len() >= 3));
    app.state.project.harmony = Some((9, 73, 0));
    tick(&mut app);
    assert_eq!(app.state.stage.as_ref().unwrap().sounds.map(|sound| (sound.key, sound.scale)), Some((9, 2)), "A minor");
    // A take: a track for the voice, and no end by itself.
    app.act(Action::Stage(Act::Sing));
    let until = Instant::now() + std::time::Duration::from_secs(20);
    while app.transport.tick() < 4.0 * f64::from(app.state.project.beat_ticks()) {
        app.tick();
        assert!(Instant::now() < until, "{:?} {:?}", app.transport.state(), app.state.message);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(app.transport.state() == Moves::Playing && app.state.stage.as_ref().unwrap().sings);
    app.paint(&mut canvas, None);
    assert!(there(&app, Act::Sing).is_some());
    {
        let stage = app.state.stage.as_mut().unwrap();
        (stage.note, stage.now.sung, stage.now.level) = (Some(69), 69.1, 0.4);
    }
    app.paint(&mut canvas, None);
    shot(&canvas, "alone-3");
    app.act(Action::Stage(Act::Open));
    let until = Instant::now() + std::time::Duration::from_secs(20);
    while app.state.stage.is_some() {
        app.tick();
        assert!(Instant::now() < until, "still on the stage");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(!app.on_stage);
}

/// With no song to hear, a loudspeaker plays the voice, with care; over the air it would come too late.
#[test]
fn alone_one_hears_oneself() {
    // The stage takes and gives back the one microphone that other tests listen to.
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    let ears_on = |output: &str, before: u8| {
        let (mut app, _) = studio();
        app.act(Action::Stage(Act::Open));
        let stage = app.state.stage.as_mut().unwrap();
        (stage.output.0, stage.ears) = (output.into(), before);
        app.act(Action::Stage(Act::Alone));
        app.state.stage.as_ref().unwrap().ears
    };
    assert_eq!([ears_on("MacBook Air Speakers", 2), ears_on("Headphones", 0)], [1, 0]);
}

/// The question whether to fetch the separation's model, how far the work is and what went wrong stood over the stage
/// unseen: an empty screen for as long as the singer was being taken out.
#[test]
fn what_the_program_asks_is_seen_on_the_stage() {
    // The stage takes and gives back the one microphone that other tests listen to.
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    use crate::dialog::{Answer, DHit, Kind, Msg, Then, spans};
    let (mut app, mut canvas) = studio();
    app.act(Action::Stage(Act::Open));
    app.show_msg(Msg::new(Kind::Question, "Stem separation", spans(&["Download the separation model (166 MB)?"]), &[Answer::Yes, Answer::No], Then::Nothing));
    app.paint(&mut canvas, None);
    let yes = app.hits.iter().rev().find(|hit| hit.action == Action::Dlg(DHit::Button(0))).expect("its buttons").rect;
    app.mouse_move(yes.cx(), yes.cy());
    app.mouse_down();
    app.mouse_up();
    assert!(!app.modal_open());
    app.paint(&mut canvas, None);
    assert!(there(&app, Act::Song).is_some() && !app.hits.iter().any(|hit| matches!(hit.action, Action::Dlg(_))));
    // While the singer is taken out, the key that sings does not stop it. Esc does.
    app.show_msg(Msg::new(Kind::Info, "Stem separation", spans(&["Separating..."]), &[Answer::Cancel], Then::Nothing));
    use winit::keyboard::{Key, NamedKey};
    for key in [Key::Named(NamedKey::Space), Key::Named(NamedKey::Enter), Key::Character("c".into())] {
        app.key(&key, false, false);
        assert!(app.modal_open(), "{key:?}");
    }
    app.key(&Key::Named(NamedKey::Escape), false, false);
    assert!(!app.modal_open());
}

/// The microphone of a wireless headset makes a telephone of its headphones, and what they play comes late.
#[test]
fn a_wireless_headset_neither_listens_nor_plays_ones_voice_unless_asked() {
    let input = |device: &str| crate::capture::Input { device: device.into(), asio: false, first: 0, stereo: false };
    let all: Vec<_> = ["Buds", "Built-in Microphone", "Interface"].map(|name| (name.to_owned(), input(name))).into();
    let air = ["Buds".to_owned()];
    let chosen = |picked, before: Option<&str>| microphone(&all, picked, before.map(input), &air).unwrap().device;
    assert_eq!(chosen(None, None), "Built-in Microphone");
    assert_eq!(chosen(None, Some("Buds")), "Built-in Microphone", "it recorded last, but nobody picked it here");
    assert_eq!(chosen(None, Some("Interface")), "Interface");
    assert_eq!(chosen(None, Some("Unplugged")), "Built-in Microphone");
    assert_eq!(chosen(Some("Buds"), Some("Interface")), "Buds");
    assert_eq!(chosen(Some("Unplugged"), Some("Interface")), "Interface");
    assert_eq!(microphone(&all[..1], None, None, &air).unwrap().device, "Buds", "there is no other");
    assert_eq!(microphone(&[], None, Some(input("Buds")), &air), None);
    assert_eq!([ears("Buds", &air), ears("MacBook Air Speakers", &air), ears("Headphones", &air), ears("Volt 476", &air)], [2, 1, 0, 1]);
}

#[test]
fn the_notes_lie_in_the_song_and_a_voice_that_meets_them_has_points() {
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _, _dir) = on_stage();
    let ppq = f64::from(app.state.project.ppq);
    let stage = app.state.stage.as_mut().unwrap();
    // 120 a minute: two beats in a second.
    for (start, long, pitch) in SUNG {
        let middle = (start + long / 2.0) * 2.0 * ppq;
        let note = stage.notes.iter().find(|note| (note.start..note.end).contains(&middle)).unwrap();
        assert!((f64::from(note.pitch) - pitch).abs() < 0.3 && (note.start / 2.0 / ppq - start).abs() < 0.08, "{note:?}");
    }
    let sung = |stage: &mut Stage, off: f32, octave: f32| {
        stage.trail.clear();
        (stage.asked, stage.met, stage.at, stage.before) = (0.0, 0.0, None, 0.0);
        let start = Instant::now();
        for k in 0..13 * 60 {
            let t = f64::from(k) / 60.0;
            let pitch = SUNG.iter().find(|(start, long, _)| (*start..start + long).contains(&t)).map_or(0.0, |(_, _, pitch)| *pitch as f32 + off + octave);
            stage.follow(t * 2.0 * ppq, Told { sung: pitch, ..Told::default() }, start + std::time::Duration::from_secs_f64(t));
        }
        stage.points().unwrap()
    };
    // In tune, an octave lower, and two semitones off.
    assert!(sung(stage, 0.1, 0.0) > 95 && sung(stage, -0.2, -12.0) > 95);
    assert!(stage.notes.iter().all(|note| note.met > 0.5 * (note.end - note.start)));
    assert!(sung(stage, 2.0, 0.0) < 12);
    app.act(Action::Stage(Act::Open));
    tick(&mut app);
    assert!(app.state.stage.is_none() && !app.state.rec.armed && !live_voice::voice().on());
}

#[test]
fn pasted_words_find_the_singer_and_a_file_brings_its_own_times() {
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, mut canvas, dir) = on_stage();
    assert!(there(&app, Act::Paste).is_some());
    let beat = f64::from(app.state.project.ppq) * 2.0;
    crate::dialog::text::clipboard_set("Volevo te\n\n[Chorus]\nRimani qui\nDomani sera\nIo ti aspetto\n");
    app.act(Action::Stage(Act::Paste));
    let starts: Vec<f64> = words(&app.state).iter().map(|line| f64::from(line.start.unwrap()) / beat).collect();
    for (start, wanted) in starts.iter().zip([1.0, 4.0, 7.0, 10.0]) { assert!((start - wanted).abs() < 0.1, "{starts:?}"); }
    app.paint(&mut canvas, None);
    assert!(there(&app, Act::Paste).is_none());
    // One step back takes them away.
    crate::history::undo(&mut app.state).unwrap();
    assert!(words(&app.state).is_empty());
    let path = dir.path().join("Song.lrc");
    std::fs::write(&path, "[00:02.00]Uno\n[00:05.50]Due\n").unwrap();
    assert!(dropped(&mut app, &path));
    assert_eq!(words(&app.state).iter().map(|line| (line.text.as_str(), (f64::from(line.start.unwrap()) / beat * 100.0).round())).collect::<Vec<_>>(), [("Uno", 200.0), ("Due", 550.0)]);
    let out = dir.path().join("Again");
    save_words(&mut app, out);
    let again = std::fs::read_to_string(dir.path().join("Again.lrc")).unwrap();
    assert!(again.contains("[00:02.00]Uno") && again.contains("[00:05.50]Due"), "{again}");
    // They move with the song.
    let ppq = app.state.project.ppq;
    app.state.project.set_ppq(ppq * 2);
    assert_eq!(words(&app.state)[1].start.unwrap(), (5.5 * beat * 2.0) as u32);
}

#[test]
fn the_stage_leaves_an_ordinary_song_with_a_track_for_the_voice() {
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, mut canvas, _dir) = on_stage();
    // Until somebody sings the song is as it was; the voice is heard all the same.
    assert!(app.state.stage.as_ref().unwrap().insert.is_none() && live_voice::voice().on());
    let before = (pl::track_count(&app.state), crate::mixer::inserts(&app.state));
    app.act(Action::Stage(Act::Open));
    tick(&mut app);
    assert_eq!((pl::track_count(&app.state), crate::mixer::inserts(&app.state)), before);
    app.act(Action::Stage(Act::Open));
    make_track(&mut app);
    let insert = app.state.stage.as_ref().unwrap().insert.expect("a track for the voice");
    assert!(live_voice::voice().on() && app.state.mixer.recording.armed.contains(&insert));
    let effects = |app: &App| crate::mixer::track(&app.state, insert).unwrap().slots.iter().flatten().count();
    assert!(effects(&app) >= 6, "{}", effects(&app));
    // It is heard past the mixer, so the mixer does not send it back a second time.
    assert_eq!(crate::mixer::track(&app.state, insert).unwrap().recording.monitor, os_model::InputMonitoring::Off);
    // Without the tuner one effect less; the key goes to the tuner with the song.
    let before = effects(&app);
    app.act(Action::Stage(Act::Tune(0)));
    assert_eq!(effects(&app), before - 1);
    app.act(Action::Stage(Act::Key(2)));
    assert_eq!((crate::practice::semitones(), sound_of(&app.state).tune), (2, 0.0));
    app.act(Action::Stage(Act::Key(-1)));
    app.act(Action::Stage(Act::Key(-1)));
    // The choices are where they are told to be, and nothing hangs over the edge.
    for size in [(1440, 900), (1100, 700), (1920, 1080)] {
        canvas = Canvas::new(size.0, size.1, 1.0).unwrap();
        app.paint(&mut canvas, None);
        for act in [Act::Open, Act::Words, Act::Microphone, Act::Sing, Act::Tune(2), Act::Echo(1), Act::Singer(0), Act::Ears(0), Act::Key(1), Act::Key(-1)] {
            let r = there(&app, act).unwrap_or_else(|| panic!("{act:?} at {size:?}"));
            assert!(r.x >= 0.0 && r.y >= 0.0 && r.right() <= size.0 as f32 && r.bottom() <= size.1 as f32, "{act:?} at {size:?}: {r:?}");
        }
        let keys: Vec<_> = app.hits.iter().filter(|hit| matches!(hit.action, Action::Stage(_))).collect();
        for (k, a) in keys.iter().enumerate() {
            for b in &keys[k + 1..] {
                let both = a.rect.intersect(&b.rect);
                assert!(both.w <= 0.5 || both.h <= 0.5, "{:?} lies on {:?} at {size:?}", a.action, b.action);
            }
        }
    }
    app.act(Action::Stage(Act::Open));
    tick(&mut app);
    assert!(app.state.stage.is_none() && !app.state.mixer.recording.armed.contains(&insert));
    assert_eq!(crate::mixer::name(&app.state, insert), "Karaoke voice");
    // Back again it finds its track instead of making another.
    let count = crate::mixer::inserts(&app.state);
    app.act(Action::Stage(Act::Open));
    assert_eq!((app.state.stage.as_ref().unwrap().insert, crate::mixer::inserts(&app.state)), (Some(insert), count));
    app.act(Action::Stage(Act::Open));
    tick(&mut app);
}

/// A real song with the real model, from the file to the notes: `AQUILA_KARAOKE_SONG` is the song, `OS_SHOT_DIR` where the
/// pictures of the way there go. The model has to be in the user folder.
#[test]
fn a_real_song_gets_on_the_stage() {
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    let (Some(path), Some(dir)) = (std::env::var_os("AQUILA_KARAOKE_SONG"), std::env::var_os("OS_SHOT_DIR").map(PathBuf::from)) else { return };
    let (mut app, _) = studio();
    let mut canvas = Canvas::new(2880, 1702, 2.0).unwrap();
    app.act(Action::Stage(Act::Open));
    let begun = Instant::now();
    song(&mut app, path.into());
    let (mut frames, mut painting, mut shown) = (0u32, std::time::Duration::ZERO, false);
    let mut why = std::collections::BTreeMap::<String, u32>::new();
    while app.state.stage.as_ref().unwrap().notes.is_empty() {
        app.tick();
        app.plugin_tick();
        if app.has_damage() {
            if let Some(at) = app.last_invalidate.take() { *why.entry(at.to_string()).or_default() += 1; }
            let start = Instant::now();
            app.paint(&mut canvas, None);
            (frames, painting) = (frames + 1, painting + start.elapsed());
        }
        if !shown && begun.elapsed().as_secs() > 8 {
            shown = true;
            assert!(app.hits.iter().any(|hit| matches!(hit.action, Action::Dlg(_))), "how far it is");
            canvas.pixmap.save_png(dir.join("stage-5-separates.png")).unwrap();
        }
        assert!(begun.elapsed().as_secs() < 900 && app.state.stage.is_some(), "{:?}", app.state.message);
        std::thread::sleep(std::time::Duration::from_millis(16));
    }
    app.paint(&mut canvas, None);
    canvas.pixmap.save_png(dir.join("stage-6-ready.png")).unwrap();
    println!("frames by who asked for them: {why:?}");
    println!("ready in {:.0} s; {frames} frames, {:.1} ms each; {:?}", begun.elapsed().as_secs_f64(), painting.as_secs_f64() * 1000.0 / f64::from(frames.max(1)), app.state.message);
    if !heard_words::installed() { return; }
    // Then the words, by ear.
    let (begun, mut first) = (Instant::now(), None);
    while still(&app) {
        app.tick();
        if !texts(&app).is_empty() { first.get_or_insert_with(|| begun.elapsed()); }
        assert!(begun.elapsed().as_secs() < 900, "{:?}", app.state.message);
        std::thread::sleep(std::time::Duration::from_millis(16));
    }
    println!("ready with the first lines after {first:?}, with all after {:?}; {:?}", begun.elapsed(), app.state.message);
    let second = f64::from(app.state.project.beat_ticks()) * app.state.tempo / 60.0;
    for line in words(&app.state) { println!("left {:6.2}-{:6.2} {} ({})", f64::from(line.start.unwrap()) / second, f64::from(line.end.unwrap()) / second, line.text, line.words.len()); }
    app.paint(&mut canvas, None);
    canvas.pixmap.save_png(dir.join("stage-7-words.png")).unwrap();
}

/// What is behind the words: a place for every song, one of them for all, or none.
#[test]
fn the_place_behind_the_words_is_chosen_from_its_menu() {
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _, _dir) = on_stage();
    let mut canvas = Canvas::new(1440, 900, 1.0).unwrap();
    app.paint(&mut canvas, None);
    let button = app.hits.iter().rev().find(|hit| hit.action == Action::Stage(Act::Places)).expect("its button").rect;
    for hit in app.hits.iter().filter(|hit| matches!(hit.action, Action::Stage(_)) && hit.action != Action::Stage(Act::Places)) {
        let r = hit.rect;
        assert!(r.right() <= button.x || button.right() <= r.x || r.bottom() <= button.y || button.bottom() <= r.y, "{:?} lies under it", hit.action);
    }
    app.act(Action::Stage(Act::Places));
    assert_eq!(app.state.playlist.popup.as_ref().map(|menu| menu.items.len()), Some(14), "ten places, one for each song, none, and two lines between them");
    app.state.playlist.popup = None;
    let mut edge = |k: u8| {
        app.act(Action::Stage(Act::Scene(k)));
        app.paint(&mut canvas, None);
        let at = |x, y| { let p = canvas.pixmap.pixel(x, y).unwrap(); [p.red(), p.green(), p.blue()] };
        [at(6, 300), at(20, 500), at(1430, 400), at(1400, 620)]
    };
    let plain = edge(1);
    let seen: Vec<_> = (2..12).map(&mut edge).collect();
    for (k, a) in seen.iter().enumerate() { assert!(*a != plain && seen[k + 1..].iter().all(|b| a != b), "place {k} looks like another"); }
    edge(0);
}

/// Pictures of the stage: `OS_SHOT_DIR=<folder> cargo test -p os-app stage::tests::pictures -- --ignored`.
#[test]
#[ignore = "draws pictures"]
fn pictures() {
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    let Some(dir) = std::env::var_os("OS_SHOT_DIR").map(PathBuf::from) else { return };
    let save = |app: &mut App, name: &str| {
        // As wide to their height as the other pictures of the project's page.
        let mut canvas = Canvas::new(2880, 1702, 2.0).unwrap();
        app.paint(&mut canvas, None);
        canvas.pixmap.save_png(dir.join(name)).unwrap();
    };
    let (mut app, _) = studio();
    save(&mut app, "stage-0-start.png");
    app.act(Action::Stage(Act::Open));
    save(&mut app, "stage-1-empty.png");
    app.act(Action::Stage(Act::Open));
    let (mut app, _, _dir) = on_stage();
    app.state.project.channels[0].name = Some("Tomorrow evening".into());
    if let Some(stage) = app.state.stage.as_mut() && let Some(input) = stage.microphone.as_mut() { input.device = "USB microphone".into(); }
    save(&mut app, "stage-2-no-words.png");
    crate::dialog::text::clipboard_set("I was waiting\nStay a little longer and tell me what you saw tonight\nThe river is singing\nI will be here\n");
    app.act(Action::Stage(Act::Paste));
    let ppq = f64::from(app.state.project.ppq);
    app.transport.pretend_at(5.0 * 2.0 * ppq, true);
    {
        let stage = app.state.stage.as_mut().unwrap();
        stage.sings = true;
        let start = Instant::now();
        for k in 0..5 * 60 {
            let t = f64::from(k) / 60.0;
            let pitch = SUNG.iter().find(|(start, long, _)| (*start..start + long).contains(&t)).map_or(0.0, |(_, _, pitch)| *pitch as f32 + 0.3 * (t as f32 * 34.0).sin());
            stage.follow(t * 2.0 * ppq, Told { sung: pitch, ..Told::default() }, start + std::time::Duration::from_secs_f64(t));
        }
        stage.now = Told { sung: 65.2, tuned: 65.0, level: 0.4, delay: 0.009 };
    }
    app.state.message = None;
    app.tick();
    if let Some(stage) = app.state.stage.as_mut() { stage.now = Told { sung: 65.2, tuned: 65.0, level: 0.4, delay: 0.009 }; }
    save(&mut app, "stage-3-sings.png");
    app.act(Action::Stage(Act::Places));
    save(&mut app, "stage-3-places.png");
    app.state.playlist.popup = None;
    for k in 0..10 {
        app.act(Action::Stage(Act::Scene(k + 2)));
        save(&mut app, &format!("stage-place-{k}.png"));
    }
    app.act(Action::Stage(Act::Scene(0)));
    app.act(Action::Stop);
    app.tick();
    app.tick();
    if let Some(stage) = app.state.stage.as_mut() { (stage.sings, stage.over) = (false, true); }
    save(&mut app, "stage-4-over.png");
}

/// A picture of the window for whoever looks at it, in the folder `AQUILA_SHOTS`.
fn shot(canvas: &Canvas, name: &str) {
    let Ok(dir) = std::env::var("AQUILA_SHOTS") else { return };
    canvas.pixmap.save_png(std::path::Path::new(&dir).join(format!("{name}.png"))).unwrap();
}

/// Runs the stage until `done`.
fn until(app: &mut App, done: impl Fn(&App) -> bool) {
    let end = Instant::now() + std::time::Duration::from_secs(20);
    while !done(app) {
        tick(app);
        assert!(Instant::now() < end, "{:?}", app.state.message);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}
fn texts(app: &App) -> Vec<String> { words(&app.state).iter().map(|line| line.text.clone()).collect() }
fn still(app: &App) -> bool { app.state.stage.as_ref().unwrap().writing.is_some() }

#[test]
fn the_words_write_themselves_while_the_song_may_be_sung() {
    heard_words::OTHER.set(Some(heard_words::tests::echo()));
    let (mut app, mut canvas, _dir) = on_stage();
    assert!(still(&app), "as soon as it is known where the singer sings");
    app.paint(&mut canvas, None);
    shot(&canvas, "writing");
    assert!(there(&app, Act::Unwrite).is_some() && there(&app, Act::Paste).is_none());
    // The first lines are there before the last.
    until(&mut app, |app| !texts(app).is_empty());
    let first = texts(&app).len();
    app.paint(&mut canvas, None);
    assert!(there(&app, Act::Unwrite).is_none() && there(&app, Act::Line(0)).is_some());
    until(&mut app, |app| !still(app));
    assert!(first < 4);
    assert_eq!(texts(&app), ["Phrase 1", "Phrase 2", "Phrase 3", "Phrase 4"]);
    // At 120 a second is 2 beats: the singer begins at 1, 4, 7 and 10.
    let beat = f64::from(app.state.project.beat_ticks());
    for (line, start) in words(&app.state).iter().zip([1.0, 4.0, 7.0, 10.0]) {
        assert!((f64::from(line.start.unwrap()) / beat / 2.0 - start).abs() < 0.05 && line.words.len() == 2, "{line:?} for {start}");
    }
    // One step takes them all back.
    assert_eq!(crate::history::undo(&mut app.state).as_deref(), Some("Words"));
    assert!(texts(&app).is_empty());
    crate::history::redo(&mut app.state).unwrap();
    assert_eq!(texts(&app).len(), 4);
}

#[test]
fn words_that_somebody_brings_count_more_than_the_ear() {
    heard_words::OTHER.set(Some(heard_words::tests::echo()));
    let (mut app, _canvas, _dir) = on_stage();
    until(&mut app, |app| !texts(app).is_empty());
    assert!(still(&app));
    take_words(&mut app, "Mine\nand only mine");
    assert!(!still(&app));
    for _ in 0..40 { tick(&mut app); std::thread::sleep(std::time::Duration::from_millis(3)); }
    assert_eq!(texts(&app), ["Mine", "and only mine"]);
    // Asked for, they are written anew in the language that was chosen; stopped, what is there stays.
    act(&mut app, Act::Write(2));
    until(&mut app, |app| texts(app).first().is_some_and(|line| line == "Phrase 1"));
    act(&mut app, Act::Unwrite);
    assert!(!still(&app));
    let left = texts(&app);
    for _ in 0..20 { tick(&mut app); std::thread::sleep(std::time::Duration::from_millis(3)); }
    assert_eq!(texts(&app), left);
}

#[test]
fn nothing_is_downloaded_before_somebody_asks_for_the_words() {
    heard_words::OTHER.set(Some(heard_words::tests::absent()));
    let (mut app, mut canvas, _dir) = on_stage();
    for _ in 0..10 { tick(&mut app); }
    assert!(!still(&app) && app.state.stage.as_ref().unwrap().wanted.is_none());
    app.paint(&mut canvas, None);
    shot(&canvas, "ask");
    let hit = app.hits.iter().find(|hit| hit.action == Action::Stage(Act::Write(0))).expect("the way to have them written");
    assert!(hit.hint.contains("760 MB"), "{}", hit.hint);
    assert!(there(&app, Act::Paste).is_some() && there(&app, Act::WordsFile).is_some());
    // Every language can be chosen, by its own name.
    act(&mut app, Act::Words);
    let popup = app.state.playlist.popup.as_mut().unwrap();
    assert_eq!(popup.items[0].children.len(), heard_words::LANGUAGES.len());
    popup.sub = Some(0);
    app.paint(&mut canvas, None);
    shot(&canvas, "languages");
}

#[test]
fn a_line_is_put_right_by_a_click() {
    heard_words::OTHER.set(Some(heard_words::tests::echo()));
    let (mut app, mut canvas, _dir) = on_stage();
    until(&mut app, |app| !still(app) && !texts(app).is_empty());
    app.paint(&mut canvas, None);
    let line = there(&app, Act::Line(0)).unwrap();
    app.mouse_move(line.cx(), line.cy());
    app.mouse_down();
    app.mouse_up();
    app.paint(&mut canvas, None);
    assert_eq!(app.state.playlist.edit.as_ref().map(|edit| (edit.target, edit.text.clone())), Some((pl::EditTarget::StageWords(0), "Phrase 1".into())));
    shot(&canvas, "correct");
    // Keys go into the box, at the end of the line, and not to the stage.
    for key in ["0", "x"] { app.key(&winit::keyboard::Key::Character(key.into()), false, false); }
    app.key(&winit::keyboard::Key::Named(winit::keyboard::NamedKey::Enter), false, false);
    assert!(app.state.playlist.edit.is_none() && app.state.stage.is_some());
    assert_eq!(texts(&app)[0], "Phrase 10x");
    let before = words(&app.state)[1].clone();
    correct(&mut app.state, 1, "  two words ");
    assert_eq!((words(&app.state)[1].text.as_str(), &words(&app.state)[1].words), ("two words", &before.words), "as many as before: they keep their times");
    correct(&mut app.state, 1, "now there are four");
    let now = &words(&app.state)[1];
    assert_eq!((now.start, now.end, now.words.len()), (before.start, before.end, 4));
    assert!(now.words.windows(2).all(|two| two[0] < two[1]) && now.words[0] == before.start.unwrap() && now.words[3] < before.end.unwrap());
    correct(&mut app.state, 0, "");
    assert_eq!(texts(&app), ["now there are four", "Phrase 3", "Phrase 4"]);
    crate::history::undo(&mut app.state).unwrap();
    assert_eq!(texts(&app).len(), 4);
}

#[test]
fn measure_delay_menu_replaces_estimate_and_expires_when_route_changes() {
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, mut canvas) = studio();
    app.act(Action::Stage(Act::Open));
    app.act(Action::Stage(Act::Alone));
    app.paint(&mut canvas, None);
    let mic = there(&app, Act::Microphone).expect("microphone pill");
    app.mouse_move(mic.cx(), mic.cy());
    app.mouse_down();
    app.mouse_up();
    let popup = app.state.playlist.popup.take().expect("microphone menu");
    assert!(popup.items.iter().any(|item| item.label.as_ref() == "Measure the delay"));
    // Refuses while playing.
    app.transport.pretend_playing();
    app.act(Action::Stage(Act::Measure));
    assert!(app.state.message.as_deref().is_some_and(|m| m.contains("Stop playback")));
    app.act(Action::Stop);
    // When a valid measurement is recorded, it replaces the calculated delay and expires if output changes.
    let key = measure_key(&app.state).expect("measure key");
    if let Some(stage) = stage(&mut app) {
        stage.measured = Some((key.clone(), 0.031));
        stage.now.delay = 0.013;
    }
    live_voice::voice().set_measured_delay(Some(0.031));
    tick(&mut app);
    assert_eq!(app.state.stage.as_ref().unwrap().measured.as_ref().map(|(_, s)| *s), Some(0.031));
    if let Some(stage) = stage(&mut app) { stage.output.0 = "Other Interface".into(); }
    tick(&mut app);
    assert!(app.state.stage.as_ref().unwrap().measured.is_none());
    assert!(live_voice::voice().measured_delay().is_none());
}

#[test]
fn super_low_latency_toggles_32_frame_target_and_persists() {
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    set_low_latency_pref(false);
    let (mut app, mut canvas) = studio();
    app.act(Action::Stage(Act::Open));
    app.act(Action::Stage(Act::Alone));
    assert_eq!(crate::audio_cfg::AudioCfg::current().buffer, Some(128));
    app.paint(&mut canvas, None);
    let mic = there(&app, Act::Microphone).expect("microphone pill");
    app.mouse_move(mic.cx(), mic.cy());
    app.mouse_down();
    app.mouse_up();
    let popup = app.state.playlist.popup.take().expect("microphone menu");
    let labels: Vec<&str> = popup.items.iter().map(|item| item.label.as_ref()).collect();
    let low_idx = labels.iter().position(|&l| l == "Super low latency").expect("Super low latency item");
    let meas_idx = labels.iter().position(|&l| l == "Measure the delay").expect("Measure the delay item");
    assert!(low_idx < meas_idx, "Super low latency sits above Measure the delay: {labels:?}");
    app.act(Action::Stage(Act::LowLatency));
    assert!(low_latency_pref());
    assert_eq!(crate::audio_cfg::AudioCfg::current().buffer, Some(32));
    app.act(Action::Stage(Act::LowLatency));
    assert!(!low_latency_pref());
    assert_eq!(crate::audio_cfg::AudioCfg::current().buffer, Some(128));
    app.act(Action::Stage(Act::Open));
    tick(&mut app);
    set_low_latency_pref(false);
}

#[test]
fn three_holes_in_ten_seconds_raise_the_buffer_and_never_drop_back() {
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    set_low_latency_pref(true);
    let mut stage = Stage::default();
    let t0 = Instant::now();
    // Spread across > 10 s: does not step up.
    assert_eq!(stage.watch_holes(1, 24, t0), None);
    assert_eq!(stage.watch_holes(2, 24, t0 + std::time::Duration::from_secs(4)), None);
    assert_eq!(stage.watch_holes(3, 24, t0 + std::time::Duration::from_secs(12)), None);
    assert_eq!(effective_block(Some(&stage)), 32);
    // Three within 10 s (including a silent margin rise): 32 -> 64.
    assert_eq!(stage.watch_holes(4, 24, t0 + std::time::Duration::from_secs(25)), None);
    assert_eq!(stage.watch_holes(5, 24, t0 + std::time::Duration::from_secs(26)), None);
    assert_eq!(stage.watch_holes(5, 40, t0 + std::time::Duration::from_secs(27)), Some(64));
    assert_eq!(effective_block(Some(&stage)), 64);
    // Three more: 64 -> 128, then stays at 128.
    assert_eq!(stage.watch_holes(8, 40, t0 + std::time::Duration::from_secs(28)), Some(128));
    assert_eq!(stage.watch_holes(11, 40, t0 + std::time::Duration::from_secs(29)), None);
    assert_eq!(effective_block(Some(&stage)), 128);
    // Toggling off and back on does not drop back down during the evening.
    set_low_latency_pref(false);
    assert_eq!(effective_block(Some(&stage)), 128);
    set_low_latency_pref(true);
    assert_eq!(effective_block(Some(&stage)), 128);
    set_low_latency_pref(false);
}

#[test]
fn karaoke_keeps_the_screen_awake_until_closed() {
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _) = studio();
    assert!(!crate::keep_awake::source_active(crate::keep_awake::Source::Karaoke));
    app.act(Action::Stage(Act::Open));
    assert!(crate::keep_awake::source_active(crate::keep_awake::Source::Karaoke) && crate::keep_awake::active());
    app.act(Action::Stage(Act::Open));
    tick(&mut app);
    assert!(!crate::keep_awake::source_active(crate::keep_awake::Source::Karaoke));
}

#[test]
fn own_files_backing_and_lrc_never_split_or_transcribe() {
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, mut canvas) = studio();
    app.act(Action::Stage(Act::Open));
    app.paint(&mut canvas, None);
    assert!(there(&app, Act::OwnFiles).is_some());
    assert!(there(&app, Act::Alone).unwrap().bottom() < there(&app, Act::OwnFiles).unwrap().y);
    let dir = tempfile::tempdir().unwrap();
    let wav = dir.path().join("Backing.wav");
    singer_in(&wav);
    let lrc = dir.path().join("Backing.lrc");
    std::fs::write(&lrc, "[00:01.00]First line\n[00:04.00]Second line\n").unwrap();
    assert!(dropped_many(&mut app, &[wav, lrc]));
    assert!(app.stem_job.is_none());
    let stage = app.state.stage.as_ref().unwrap();
    assert!(!stage.splitting && stage.writing.is_none() && stage.wanted.is_none() && stage.own);
    assert_eq!(words(&app.state).iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["First line", "Second line"]);
    // Untimed words without a singer track say so instead of failing silently.
    take_words(&mut app, "Untimed one\nUntimed two");
    assert!(app.state.message.as_deref().is_some_and(|m| m.contains("Time them by hand")));
}

#[test]
fn lead_vox_stem_is_recognized_cached_and_ambiguous_stems_ask_once() {
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, _) = studio();
    let dir = tempfile::tempdir().unwrap();
    let bass = dir.path().join("Bass.wav");
    let drums = dir.path().join("Drums.wav");
    let lead = dir.path().join("Lead Vox.wav");
    for p in [&bass, &drums, &lead] { singer_in(p); }
    app.act(Action::Stage(Act::Open));
    own_files(&mut app, &[bass, drums, lead.clone()]);
    until(&mut app, |app| !app.state.stage.as_ref().unwrap().notes.is_empty());
    let saved = app.state.project.karaoke_vocal.clone().expect("cached vocal notes in project");
    assert!(saved.channel.is_some() && !saved.notes.is_empty() && saved.file_sig.is_some());
    // Reopening stage reuses cached notes synchronously without spawning a listening thread.
    app.act(Action::Stage(Act::Open));
    tick(&mut app);
    app.act(Action::Stage(Act::Open));
    let stage = app.state.stage.as_ref().unwrap();
    assert!(stage.listening.is_none() && !stage.notes.is_empty());
    // Ambiguous stems (two vocal-named files) ask once with None in the choices.
    let (mut app2, _) = studio();
    let v1 = dir.path().join("Lead Vocal.wav");
    let v2 = dir.path().join("Backing Vocals.wav");
    for p in [&v1, &v2] { singer_in(p); }
    app2.act(Action::Stage(Act::Open));
    own_files(&mut app2, &[v1, v2]);
    let popup = app2.state.playlist.popup.take().expect("asks which stem is the singer");
    assert!(popup.items.iter().any(|i| i.label.as_ref() == "None"));
    assert!(app2.state.stage.as_ref().unwrap().original.is_none());
    app2.act(Action::Stage(Act::PickSinger(None)));
    assert_eq!(app2.state.project.karaoke_vocal.as_ref().and_then(|kv| kv.channel), None);
    assert!(app2.state.stage.as_ref().unwrap().original.is_none());
}

#[test]
fn single_backing_song_or_sibling_lrc_skips_separation_and_use_as_is_cancels() {
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let inst = dir.path().join("Evening Instrumental.wav");
    singer_in(&inst);
    let (mut app, _) = studio();
    app.act(Action::Stage(Act::Open));
    song(&mut app, inst);
    assert!(app.stem_job.is_none());
    assert!(app.state.stage.as_ref().unwrap().own && !app.state.stage.as_ref().unwrap().splitting);

    let paired = dir.path().join("Night.wav");
    singer_in(&paired);
    std::fs::write(dir.path().join("Night.lrc"), "[00:01.00]Hello\n").unwrap();
    let (mut app2, _) = studio();
    app2.act(Action::Stage(Act::Open));
    song(&mut app2, paired);
    assert!(app2.stem_job.is_none() && app2.state.stage.as_ref().unwrap().own);
    assert_eq!(words(&app2.state).iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["Hello"]);

    // While splitting, Use it as it is stops splitting and keeps the song without starting transcription.
    let (mut app3, mut canvas) = studio();
    app3.act(Action::Stage(Act::Open));
    let plain = dir.path().join("Plain.wav");
    singer_in(&plain);
    crate::new_tracks::import_song(&mut app3, &plain);
    if let Some(stage) = stage(&mut app3) { stage.splitting = true; stage.wanted = Some(0); }
    app3.paint(&mut canvas, None);
    assert!(there(&app3, Act::UseAsIs).is_some());
    app3.act(Action::Stage(Act::UseAsIs));
    let stage = app3.state.stage.as_ref().unwrap();
    assert!(!stage.splitting && stage.own && stage.wanted.is_none());
}

#[test]
fn setlist_adds_reorders_flags_missing_and_round_trips_to_disk() {
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let p1 = dir.path().join("One.lmn");
    let p2 = dir.path().join("Missing.wav");
    let p3 = dir.path().join("Three.wav");
    std::fs::write(&p1, b"").unwrap();
    std::fs::write(&p3, b"").unwrap();
    std::fs::write(dir.path().join("Three.lrc"), b"[00:01.00]Hi\n").unwrap();

    let (mut app, mut canvas) = studio();
    app.act(Action::Stage(Act::Open));
    app.paint(&mut canvas, None);
    assert!(there(&app, Act::Setlist(crate::stage_setlist::SAct::Toggle)).is_some());
    app.act(Action::Stage(Act::Setlist(crate::stage_setlist::SAct::Toggle)));
    assert!(app.state.stage.as_ref().unwrap().setlist.open);

    crate::stage_setlist::add_paths(&mut app, &[p1.clone()]);
    crate::stage_setlist::add_paths(&mut app, &[p2.clone()]);
    crate::stage_setlist::add_paths(&mut app, &[p3.clone()]);
    crate::stage_setlist::add_paths(&mut app, &[dir.path().join("Archive.zip")]);
    assert!(app.state.message.as_deref().is_some_and(|m| m.contains(".lmn")));

    let sl = &mut app.state.stage.as_mut().unwrap().setlist;
    assert_eq!(sl.status(0), os_live::karaoke::SongStatus::Ready);
    assert_eq!(sl.status(1), os_live::karaoke::SongStatus::Missing);
    assert_eq!(sl.status(2), os_live::karaoke::SongStatus::Ready);
    assert_eq!(sl.next_playable(), Some(0));
    sl.current = Some(0);
    assert_eq!(sl.next_playable(), Some(2), "skips missing song");
    sl.move_song(2, 0);
    assert_eq!(sl.current, Some(1));
    assert_eq!(sl.list.songs[0].title, "Three");

    let file = dir.path().join("night.aqlset");
    crate::stage_setlist::save_to(&mut app, file.clone());
    app.state.stage.as_mut().unwrap().setlist.list = os_live::Setlist::default();
    crate::stage_setlist::load_from(&mut app, file);
    assert_eq!(app.state.stage.as_ref().unwrap().setlist.list.songs.len(), 3);
    app.paint(&mut canvas, None);
}

#[test]
fn next_keeps_voice_continuous_resets_transpose_and_switches_four_4min_stems_under_2s() {
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    // Helper to write a quick silent/tone WAV of `secs` seconds at 44.1 kHz.
    let make_wav = |path: &std::path::Path, secs: usize| {
        let rate = 44_100u32;
        let frames = rate as usize * secs;
        let data: Vec<f32> = (0..frames).map(|i| if i % 4410 < 200 { 0.05 } else { 0.0 }).collect();
        let sample = tesla::sample::Sample::from_channels(rate, vec![data], tesla::sample::Format::Float32);
        std::fs::write(path, tesla::wav::write(&sample, tesla::wav::Depth::Own)).unwrap();
    };
    let s1 = dir.path().join("Song1.wav");
    make_wav(&s1, 2);
    let stems_dir = dir.path().join("Song2");
    std::fs::create_dir_all(&stems_dir).unwrap();
    let stem_names = ["Bass.wav", "Drums.wav", "Other.wav", "Lead Vox.wav"];
    for name in stem_names {
        make_wav(&stems_dir.join(name), 240); // 4 minutes each!
    }
    std::fs::write(stems_dir.join("Song2.lrc"), "[00:01.00]Line one\n[00:05.00]Line two\n").unwrap();

    let (mut app, mut canvas) = studio();
    app.act(Action::Stage(Act::Open));
    app.act(Action::Stage(Act::Alone));
    app.act(Action::Stage(Act::Ears(0)));
    let opens_before = app.transport.device_opens();
    live_voice::voice().start(&crate::capture::Input { device: "Mic".into(), asio: false, first: 0, stereo: false }, 48_000, live_voice::Sound { tune: 0.0, echo: 0.0, heard: true, ..live_voice::Sound::default() });
    // Feed audio blocks (audible sine wave past the 85 Hz high-pass) to ensure voice is running before Next.
    let mut phase = 0usize;
    for _ in 0..20 {
        live_voice::voice().push(false, 48_000, 128, None, |_, k| ((phase + k) as f32 * 0.05).sin() * 0.3);
        phase += 128;
        let mut stereo = [0.0f32; 256];
        live_voice::voice().add(&mut stereo, None);
    }

    crate::stage_setlist::add_paths(&mut app, &[s1]);
    crate::stage_setlist::add_paths(&mut app, &[stems_dir]);
    app.state.stage.as_mut().unwrap().setlist.list.songs[1].transpose = -1;
    // Select song 1, transpose to +3, wait for background preload of song 2 (four 4-min stems).
    select_setlist_song(&mut app, 0);
    crate::practice::switch().reset();
    crate::practice::step_key(3);
    let wait_until = Instant::now() + std::time::Duration::from_secs(30);
    while app.state.stage.as_ref().unwrap().setlist.prepared.is_none() {
        tick(&mut app);
        assert!(Instant::now() < wait_until, "preload timed out");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    // Keep the live voice warm right before Next (just as real audio callbacks do).
    live_voice::voice().start(&crate::capture::Input { device: "Mic".into(), asio: false, first: 0, stereo: false }, 48_000, live_voice::Sound { tune: 0.0, echo: 0.0, heard: true, ..live_voice::Sound::default() });
    for _ in 0..20 {
        live_voice::voice().push(false, 48_000, 128, None, |_, k| ((phase + k) as f32 * 0.05).sin() * 0.3);
        phase += 128;
        let mut stereo = [0.0f32; 256];
        live_voice::voice().add(&mut stereo, None);
    }

    // Measure Next with live voice staying active throughout!
    let t0 = Instant::now();
    next_setlist_song(&mut app);
    let elapsed = t0.elapsed();
    eprintln!("NEXT_4x4MIN_MS={:.2}", elapsed.as_secs_f64() * 1000.0);

    // Push & pull right after Next: no hole, device never reopened, voice stayed on.
    live_voice::voice().push(false, 48_000, 128, None, |_, k| ((phase + k) as f32 * 0.05).sin() * 0.3);
    let mut stereo = [0.0f32; 256];
    live_voice::voice().add(&mut stereo, None);
    let peak = stereo.iter().fold(0.0f32, |p, &x| p.max(x.abs()));
    assert!(peak > 0.01, "voice output went silent during Next (peak={peak})");
    assert!(live_voice::voice().on());
    assert_eq!(live_voice::voice().holes(), 0);
    std::thread::sleep(std::time::Duration::from_millis(40));
    assert_eq!(app.transport.device_opens(), opens_before, "Next must never reopen the audio device");
    assert!(elapsed.as_secs_f64() < 2.0, "Next took {:.3}s (> 2s)", elapsed.as_secs_f64());

    // Transpose from song 1 (+3) must NOT leak to song 2 (-1); song 1 remembered +3.
    assert_eq!(crate::practice::semitones(), -1);
    assert_eq!(app.state.stage.as_ref().unwrap().setlist.list.songs[0].transpose, 3);
    assert_eq!(words(&app.state).iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["Line one", "Line two"]);
    assert!(app.state.stage.as_ref().unwrap().setlist.prepared.is_none(), "only current + next in memory");
    app.paint(&mut canvas, None);
    crate::practice::switch().reset();
}

#[test]
fn prepare_pauses_while_singing_and_never_overwrites_saved_projects() {
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let out_dir = dir.path().join("prepared");
    std::fs::create_dir_all(&out_dir).unwrap();
    let s1 = dir.path().join("First.wav");
    let s2 = dir.path().join("Second.wav");
    singer_in(&s1);
    singer_in(&s2);

    // Existing saved project must never be overwritten.
    std::fs::write(out_dir.join("Café.lmn"), b"existing").unwrap();
    let unique = crate::stage_setlist::safe_project_path(&out_dir, "Café");
    assert_eq!(unique.file_name().and_then(|n| n.to_str()), Some("Café (2).lmn"));

    let (mut app, _) = studio();
    app.act(Action::Stage(Act::Open));
    crate::stage_setlist::add_paths(&mut app, &[s1]);
    crate::stage_setlist::add_paths(&mut app, &[s2]);
    assert_eq!(app.state.stage.as_ref().unwrap().setlist.status(0), os_live::karaoke::SongStatus::NeedsPrepare);
    assert_eq!(app.state.stage.as_ref().unwrap().setlist.status(1), os_live::karaoke::SongStatus::NeedsPrepare);

    // Selecting an unprepared song says so and never starts separation or transcription.
    select_setlist_song(&mut app, 0);
    assert!(app.stem_job.is_none());
    assert!(app.state.stage.as_ref().unwrap().writing.is_none());
    assert!(app.state.message.as_deref().is_some_and(|m| m.contains("not prepared")));

    // Queuing preparation pauses automatically while singing, and resumes when idle.
    let sl = &mut app.state.stage.as_mut().unwrap().setlist;
    assert_eq!(sl.start_prepare(out_dir.clone()), 2);
    assert_eq!(sl.next_to_prepare(true), None);
    assert!(sl.prepare_paused);
    assert_eq!(sl.next_to_prepare(false), Some(0));
    assert!(!sl.prepare_paused && sl.preparing == Some(0));
    // Re-queueing an interrupted song keeps it at the front.
    sl.requeue_prepare(0);
    assert_eq!(sl.next_to_prepare(false), Some(0));
    // Finishing marks it Ready with a saved .lmn path.
    let saved = out_dir.join("First.lmn");
    std::fs::write(&saved, b"").unwrap();
    sl.finish_prepared(0, saved);
    assert_eq!(sl.status(0), os_live::karaoke::SongStatus::Ready);
    assert_eq!(sl.next_to_prepare(false), Some(1));
}

/// What nobody saved is asked about before the first song of the setlist takes its place; from song to song nothing is.
#[test]
fn the_setlist_asks_before_it_replaces_unsaved_work() {
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = studio();
    app.act(Action::Stage(Act::Open));
    for name in ["One karaoke.wav", "Two karaoke.wav"] {
        let path = dir.path().join(name);
        singer_in(&path);
        crate::stage_setlist::add_paths(&mut app, &[path]);
    }
    app.state.tempo = 99.0;
    assert!(app.unsaved());
    crate::dialog::fake::live(true);
    next_setlist_song(&mut app);
    assert!(app.modal_open() && app.state.tempo == 99.0, "asked, and nothing is gone yet");
    app.dialog_click(crate::dialog::DHit::Button(2));
    assert!(!app.modal_open() && app.state.tempo == 99.0, "Cancel keeps the project");
    next_setlist_song(&mut app);
    app.dialog_click(crate::dialog::DHit::Button(1));
    let current = |app: &App| app.state.stage.as_ref().unwrap().setlist.current;
    assert_eq!(current(&app), Some(0));
    next_setlist_song(&mut app);
    assert!(!app.modal_open() && current(&app) == Some(1), "no question in the middle of a party");
    crate::dialog::fake::live(false);
}

/// Every song that is prepared is saved with nothing of the songs before it.
#[test]
fn every_prepared_song_is_alone_in_its_project() {
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("prepared");
    let (mut app, _) = studio();
    app.act(Action::Stage(Act::Open));
    for name in ["First", "Second"] {
        let path = dir.path().join(format!("{name}.wav"));
        singer_in(&path);
        crate::stage_setlist::add_paths(&mut app, &[path]);
    }
    prepare_setlist_in(&mut app, out.clone());
    let until = Instant::now() + std::time::Duration::from_secs(60);
    while app.state.stage.as_ref().unwrap().setlist.list.songs.iter().any(|song| song.project.is_none()) {
        if app.state.stage.as_ref().unwrap().splitting {
            // The network that separates is not here: the song is its own singer.
            app.state.dialogs.clear();
            let Some(ClipSource::Channel(singer)) = pl::clips(&app.state).last().map(|clip| clip.source) else { panic!("no song") };
            app.state.project.karaoke_vocal = Some(os_model::KaraokeVocal { channel: Some(singer), ..Default::default() });
        }
        tick(&mut app);
        assert!(Instant::now() < until, "never prepared: {:?}", app.state.message);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    for name in ["First", "Second"] {
        let (_, project, _) = os_session::project_io::read(&out.join(format!("{name}.lmn"))).unwrap();
        let songs: Vec<_> = project.channels.iter().filter_map(|channel| channel.sample_path.clone()).collect();
        assert!(songs.len() == 1 && songs[0].contains(name), "{name}: {songs:?}");
        assert!(project.karaoke_vocal.is_some_and(|vocal| !vocal.notes.is_empty()), "{name}: what its singer sings is kept");
    }
}

/// A song without a file is not saved over the one before it, and its own singer keeps quiet.
#[test]
fn the_next_song_has_no_file_and_a_quiet_singer() {
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let saved = dir.path().join("Saved.lmn");
    let whole = dir.path().join("whole.wav");
    singer_in(&whole);
    {
        let (mut app, _) = studio();
        crate::new_tracks::import_song(&mut app, &whole).unwrap();
        app.save_to(saved.clone());
    }
    let before = std::fs::read(&saved).unwrap();
    let stems = dir.path().join("Stems");
    std::fs::create_dir_all(&stems).unwrap();
    for name in ["Bass.wav", "Lead Vox.wav"] { singer_in(&stems.join(name)); }
    let (mut app, _) = studio();
    app.act(Action::Stage(Act::Open));
    crate::stage_setlist::add_paths(&mut app, std::slice::from_ref(&saved));
    crate::stage_setlist::add_paths(&mut app, &[stems]);
    next_setlist_song(&mut app);
    assert_eq!(app.state.session.path.as_deref(), Some(saved.as_path()));
    next_setlist_song(&mut app);
    assert_eq!(app.state.session.path, None, "Save would write this song over the one before");
    assert_eq!(std::fs::read(&saved).unwrap(), before);
    let until = Instant::now() + std::time::Duration::from_secs(30);
    while app.state.stage.as_ref().unwrap().notes.is_empty() {
        tick(&mut app);
        assert!(Instant::now() < until, "nobody listened to the singer");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let (index, _) = app.state.stage.as_ref().unwrap().original.clone().unwrap();
    let insert = app.state.project.channel(index).unwrap().mixer_track;
    assert!(insert > 0 && crate::mixer::track(&app.state, insert).unwrap().volume == Some(SINGERS[0]), "insert {insert}");
    let others = app.state.project.channels.iter().filter(|channel| channel.index != index && channel.mixer_track == insert).count();
    assert_eq!(others, 0, "only the singer is quiet");
}

/// Rows that are moved or taken away while songs are being prepared stay with their own files.
#[test]
fn rows_that_move_keep_what_is_being_prepared() {
    let mut list = crate::stage_setlist::SetlistUi::default();
    let dir = tempfile::tempdir().unwrap();
    for name in ["a", "b", "c", "d"] {
        let path = dir.path().join(format!("{name}.wav"));
        singer_in(&path);
        assert_eq!(list.add_paths(&[path]), None);
    }
    let title = |list: &crate::stage_setlist::SetlistUi, at: Option<usize>| at.map(|at| list.list.songs[at].title.clone());
    assert_eq!(list.start_prepare(dir.path().to_owned()), 4);
    list.next_to_prepare(false);
    assert_eq!(title(&list, list.preparing).as_deref(), Some("a"));
    list.move_song(0, 3);
    assert_eq!(title(&list, list.preparing).as_deref(), Some("a"));
    list.remove_song(0);
    assert_eq!(title(&list, list.preparing).as_deref(), Some("a"));
    list.preparing = None;
    let next = list.next_to_prepare(false);
    assert_eq!(title(&list, next).as_deref(), Some("c"), "b is gone, c is next");
}

/// A long evening's songs are all reached: the wheel scrolls the drawer, and a row beyond it takes no click.
#[test]
fn a_long_setlist_scrolls() {
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, mut canvas) = studio();
    app.act(Action::Stage(Act::Open));
    let setlist = &mut app.state.stage.as_mut().unwrap().setlist;
    setlist.open = true;
    for n in 0..30 { setlist.list.songs.push(os_live::Song { title: format!("Song {n}"), ..Default::default() }); }
    app.paint(&mut canvas, None);
    let row = |app: &App, n: usize| there(app, Act::Setlist(crate::stage_setlist::SAct::Row(n)));
    let first = row(&app, 0).expect("the first row");
    assert!(row(&app, 29).is_none(), "beyond the drawer");
    app.mouse = (first.cx(), first.cy());
    app.wheel(0.0, -100.0, false, false);
    app.paint(&mut canvas, None);
    let last = row(&app, 29).expect("the last row");
    assert!(row(&app, 0).is_none());
    assert_eq!(app.state.stage.as_ref().unwrap().setlist.row_at(last.cx(), last.cy()), Some(29), "dragging finds the row that is seen");
}

#[test]
fn second_microphone_only_offers_same_device_channels_and_survives_next() {
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    let volt1 = crate::capture::Input { device: "Volt 476".into(), asio: false, first: 0, stereo: false };
    let volt2 = crate::capture::Input { device: "Volt 476".into(), asio: false, first: 1, stereo: false };
    let volt12 = crate::capture::Input { device: "Volt 476".into(), asio: false, first: 0, stereo: true };
    let volt_asio = crate::capture::Input { device: "Volt 476".into(), asio: true, first: 1, stereo: false };
    let other = crate::capture::Input { device: "USB Mic".into(), asio: false, first: 0, stereo: false };
    let all = vec![
        ("Volt 476  ·  1".into(), volt1.clone()),
        ("Volt 476  ·  2".into(), volt2.clone()),
        ("Volt 476  ·  1 / 2".into(), volt12),
        ("Volt 476  ·  2 (ASIO)".into(), volt_asio),
        ("USB Mic".into(), other.clone()),
    ];
    let cands = second_candidates(&all, &volt1);
    assert_eq!(cands.len(), 1);
    assert_eq!(cands[0].1, volt2);
    // Persisting another device or the same channel is ignored.
    crate::prefs::set_text(PICKED_SECOND, "USB Mic");
    assert_eq!(saved_second(&all, &volt1), None);
    crate::prefs::set_text(PICKED_SECOND, "Volt 476  ·  2");
    assert_eq!(saved_second(&all, &volt1), Some(volt2.clone()));
    assert_eq!(saved_second(&all, &volt2), None);
    assert_eq!(saved_second(&all, &other), None);
    crate::prefs::set_text(PICKED_SECOND, "");

    // Next keeps both mics open in LiveVoice.
    let dir = tempfile::tempdir().unwrap();
    let s1 = dir.path().join("One.wav");
    let s2 = dir.path().join("Two.wav");
    singer_in(&s1);
    singer_in(&s2);
    let (mut app, _) = studio();
    app.act(Action::Stage(Act::Open));
    app.act(Action::Stage(Act::Alone));
    if let Some(stage) = stage(&mut app) {
        stage.microphone = Some(volt1.clone());
        stage.second_microphone = Some(volt2.clone());
    }
    live_voice::voice().start_duet(&volt1, Some(volt2.first), 48_000, sound_of(&app.state));
    assert!(live_voice::voice().has_second());
    crate::stage_setlist::add_paths(&mut app, &[s1]);
    crate::stage_setlist::add_paths(&mut app, &[s2]);
    let p1 = dir.path().join("One.lmn");
    let p2 = dir.path().join("Two.lmn");
    let before = app.state.session.project.clone();
    os_session::project_io::write_in(&mut app.state.session, &p1, before.clone(), Vec::new(), &mut |_| {}).0.unwrap();
    os_session::project_io::write_in(&mut app.state.session, &p2, before, Vec::new(), &mut |_| {}).0.unwrap();
    if let Some(stage) = stage(&mut app) {
        stage.setlist.list.songs[0].project = Some(p1.to_string_lossy().into_owned());
        stage.setlist.list.songs[1].project = Some(p2.to_string_lossy().into_owned());
    }
    select_setlist_song(&mut app, 0);
    next_setlist_song(&mut app);
    assert!(live_voice::voice().has_second());
    assert_eq!(app.state.stage.as_ref().unwrap().second_microphone, Some(volt2));
    app.act(Action::Stage(Act::Open));
    tick(&mut app);
}

#[test]
fn voice_output_split_toggle_only_shown_on_own_output() {
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    let p1 = voice_out::Place { device: "Volt 476".into(), first: 0 };
    let p2 = voice_out::Place { device: "Volt 476".into(), first: 2 };
    let places = vec![("Volt 476  ·  1 / 2".into(), p1), ("Volt 476  ·  3 / 4".into(), p2.clone())];
    let with_song = voice_output_items(places.clone(), None, false);
    assert!(!with_song.iter().any(|i| i.label.as_ref() == "One voice per side"));
    let own_out = voice_output_items(places, Some(&p2), true);
    assert!(own_out.iter().any(|i| i.label.as_ref() == "One voice per side"));
    set_split_pref(false);
    let (mut app, _) = studio();
    app.act(Action::Stage(Act::Open));
    assert!(!sound_of(&app.state).split);
    app.act(Action::Stage(Act::Split));
    assert!(split_pref());
    // Still false when playing "With the song".
    assert!(!sound_of(&app.state).split);
    set_split_pref(false);
    app.act(Action::Stage(Act::Open));
    tick(&mut app);
}

#[test]
fn duet_records_two_distinct_tracks_and_scores_both_singers() {
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, mut canvas, _dir) = on_stage();
    // Single mic: only one track, empty second trail, single score.
    make_track(&mut app);
    assert!(app.state.stage.as_ref().unwrap().insert.is_some());
    assert!(app.state.stage.as_ref().unwrap().insert2.is_none());
    assert!(app.state.stage.as_ref().unwrap().trail2.is_empty());

    // Add a second channel on the same device and create tracks for both singers.
    let first = app.state.stage.as_ref().unwrap().microphone.clone().unwrap();
    let second = crate::capture::Input { first: first.first + 1, stereo: false, ..first.clone() };
    if let Some(stage) = stage(&mut app) { stage.second_microphone = Some(second.clone()); }
    make_track(&mut app);
    let i1 = app.state.stage.as_ref().unwrap().insert.expect("first track");
    let i2 = app.state.stage.as_ref().unwrap().insert2.expect("second track");
    assert_ne!(i1, i2);
    assert_eq!(crate::mixer::name(&app.state, i1), "Karaoke voice");
    assert_eq!(crate::mixer::name(&app.state, i2), "Karaoke voice 2");
    assert_eq!(app.state.mixer.recording.inputs.get(&i1).map(|i| i.first), Some(first.first));
    assert_eq!(app.state.mixer.recording.inputs.get(&i2).map(|i| i.first), Some(second.first));
    assert!(app.state.mixer.recording.armed.contains(&i1) && app.state.mixer.recording.armed.contains(&i2));
    assert_eq!(crate::mixer::track(&app.state, i1).unwrap().recording.monitor, os_model::InputMonitoring::Off);
    assert_eq!(crate::mixer::track(&app.state, i2).unwrap().recording.monitor, os_model::InputMonitoring::Off);

    // Distinct trails and scores for singer 1 (in tune) and singer 2 (2 semitones off).
    let ppq = f64::from(app.state.project.ppq);
    let stage = stage(&mut app).unwrap();
    stage.notes = vec![Note { start: 0.0, end: 8.0 * ppq, pitch: 60.0, met: 0.0 }];
    stage.low = 50.0;
    stage.high = 70.0;
    stage.asked = 0.0;
    stage.met = 0.0;
    stage.met2 = 0.0;
    stage.at = None;
    stage.before = 0.0;
    let start = Instant::now();
    for k in 0..240 {
        let t = f64::from(k) / 60.0;
        stage.follow_pair(
            t * 2.0 * ppq,
            Told { sung: 60.1, ..Told::default() },
            Some(Told { sung: 62.5, ..Told::default() }),
            start + std::time::Duration::from_secs_f64(t),
        );
    }
    assert!(stage.trail.len() > 200 && stage.trail2.len() > 200);
    assert!(stage.points().unwrap() > 95 && stage.points2().unwrap() < 12);
    stage.over = true;
    app.paint(&mut canvas, None);
    // Leaving disarms both inserts.
    app.act(Action::Stage(Act::Open));
    tick(&mut app);
    assert!(app.state.stage.is_none());
    assert!(!app.state.mixer.recording.armed.contains(&i1));
    assert!(!app.state.mixer.recording.armed.contains(&i2));
}

/// The second singer starts the next song from nothing too, and keeps the microphone.
#[test]
fn the_next_song_forgets_what_the_second_singer_sang() {
    let mut stage = Stage::default();
    (stage.insert2, stage.met2, stage.dressed2) = (Some(7), 3.0, Some((1, 1, 0)));
    let microphone = crate::capture::Input { device: "Volt".into(), asio: false, first: 1, stereo: false };
    stage.second_microphone = Some(microphone.clone());
    stage.trail2.push_back((0.0, 60.0, true));
    clear(&mut stage);
    assert!(stage.insert2.is_none() && stage.dressed2.is_none() && stage.trail2.is_empty() && stage.met2 == 0.0);
    assert_eq!(stage.second_microphone, Some(microphone));
}

/// The music has a menu of outputs too, and what is chosen there is what is marked.
#[test]
fn the_music_goes_where_it_is_told() {
    let devices = vec!["MacBook Air Speakers".to_owned(), "Volt 476".to_owned()];
    let marked = |own: Option<&str>| music_output_items(devices.clone(), own).into_iter()
        .map(|item| (item.label.to_string(), item.mark == crate::playlist::Mark::Radio(true))).filter(|(_, on)| *on).map(|(name, _)| name).collect::<Vec<_>>();
    assert_eq!(marked(None), ["Default device"]);
    assert_eq!(marked(Some("Volt 476")), ["Volt 476"]);
}

/// Settings opened in Karaoke are seen, take the clicks, and Esc closes them and not the stage.
#[test]
fn settings_open_over_the_stage() {
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    let (mut app, mut canvas) = studio();
    app.act(Action::Stage(Act::Open));
    app.act(Action::Stage(Act::Settings));
    app.paint(&mut canvas, None);
    if let Some(out) = std::env::var_os("OS_SHOT_DIR") { canvas.pixmap.save_png(std::path::PathBuf::from(out).join("karaoke-settings.png")).unwrap(); }
    let r = app.hits.iter().rev().find(|hit| matches!(hit.action, Action::Settings(_))).map(|hit| hit.rect).expect("the page is drawn");
    assert!(app.top_hit(r.cx(), r.cy()).is_some_and(|hit| matches!(hit.action, Action::Settings(_))), "nothing of the stage is over it");
    app.key(&winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape), false, false);
    assert!(!app.state.settings.open && app.state.stage.as_ref().is_some_and(|stage| !stage.leaving), "Esc closes Settings alone");
}

/// The voice has a slider in its microphone's place: it is dragged, heard at once, and stands there again next time.
#[test]
fn the_voice_has_a_slider() {
    let _lock = crate::capture::TEST_RECORDING.lock().unwrap_or_else(|e| e.into_inner());
    assert!((loudness(EVEN) - 0.8).abs() < 1e-6 && loudness(0.0) == 0.0 && loudness(1.0) > 1.3);
    let (mut app, mut canvas) = studio();
    app.act(Action::Stage(Act::Open));
    app.act(Action::Stage(Act::Alone));
    let stage = app.state.stage.as_mut().unwrap();
    (stage.microphone, stage.ears) = (Some(crate::capture::Input { device: "Volt 476".into(), asio: false, first: 0, stereo: false }), 1);
    app.paint(&mut canvas, None);
    if let Some(out) = std::env::var_os("OS_SHOT_DIR") { canvas.pixmap.save_png(std::path::PathBuf::from(out).join("karaoke-voice.png")).unwrap(); }
    let r = there(&app, Act::Voice).expect("a slider beside the microphone");
    let places = [r.right() - 8.0, r.x + 8.0 + (r.w - 16.0) * (EVEN + 0.02), r.x + 8.0 + (r.w - 16.0) * 0.4];
    let mut stood = Vec::new();
    app.mouse_move(places[0], r.cy());
    app.mouse_down();
    for x in places { app.mouse_move(x, r.cy()); stood.push(sound_of(&app.state).level); }
    app.mouse_up();
    assert!(stood[0] > 1.3 && (stood[1] - 0.8).abs() < 1e-6 && stood[2] < 0.5, "{stood:?}");
    app.mouse_move(places[0], r.cy());
    assert_eq!(sound_of(&app.state).level, stood[2], "let go, it stays");
    app.act(Action::Stage(Act::Open));
    tick(&mut app);
    app.act(Action::Stage(Act::Open));
    assert!((app.state.stage.as_ref().unwrap().voice - 0.4).abs() < 0.01, "as it was left");
    crate::prefs::set_text(LOUD, "");
}
