// Copyright (C) 2027 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of AQUILA: https://github.com/ajdohaxhia/AQUILA

use super::*;
use os_journey::{board, listen};
use os_model::{Clip, Id, Note, SlotPlugin};

const DAY: u32 = 46_100;

/// Kick, snare, hat, keys, bass and a recording, in a song that was begun a hundred days ago.
fn studio() -> App {
    prefs::set_check(&crate::journey::ON, true);
    crate::project_info::tests::TODAY.set(Some(DAY));
    let mut app = App::new(None);
    let s = &mut app.state;
    s.project.channels = ["Kick", "Snare", "Hat", "Keys", "Bass", "Voice"].iter().zip(0..).map(|(n, k)| crate::app::sampler_channel(k, n, k + 1)).collect();
    s.project.channels[5].kind = ChannelKind::AudioClip;
    s.project.work_time = Some(os_model::WorkTime { started: f64::from(DAY) - 99.5, spent: 0.0 });
    s.project.patterns[0].notes.clear();
    s.tempo = 92.0;
    app
}

/// `(channel, beat, beats, key)` in pattern 1.
fn play(app: &mut App, notes: impl IntoIterator<Item = (u16, f64, f64, u16)>) {
    let beat = f64::from(app.state.project.ppq);
    app.state.project.patterns[0].notes.extend(notes.into_iter().map(|(c, at, len, key)| { let mut n = Note::step(c, (at * beat).round() as u32); n.length = (len * beat).round() as u32; n.key = key; n }));
}

/// A block in the arrangement: beats, and where in its source it begins.
fn place(app: &mut App, source: ClipSource, at: f64, len: f64, from: f64) {
    let beat = f64::from(app.state.project.ppq);
    let mut c = Clip::new((at * beat) as u32, (len * beat) as u32, 0, source);
    if from > 0.0 { c.window = Some((from, from + len * beat)); }
    crate::playlist::arr_mut(&mut app.state).clips.push(c);
}

fn part(app: &mut App, at: f64, name: &str) {
    let beat = f64::from(app.state.project.ppq);
    let m = TimeMarker { color: None, linear_us: None, position: (at * beat) as u32, kind: TimeMarker::PLAIN, name: name.into(), numerator: 4, denominator: 4, root: 0, scale: 0, flag: 0, scale_index: -1, id: Id::NONE };
    crate::playlist::arr_mut(&mut app.state).markers.push(m);
}

fn effect(app: &mut App, strip: u16, name: &str) {
    let m = app.state.project.mixer.iter_mut().find(|m| m.index == strip).unwrap();
    let free = m.slots.iter().position(Option::is_none).unwrap();
    m.slots[free] = Some(SlotPlugin { id: Id::NONE, midi: Default::default(), name: name.into(), state: Vec::new() });
}

fn beat(app: &mut App, bars: usize) {
    play(app, (0..bars).flat_map(|b| { let at = 4.0 * b as f64; [(0, at, 0.1, 60), (0, at + 1.5, 0.1, 60), (0, at + 2.0, 0.1, 60), (1, at + 1.0, 0.1, 60), (1, at + 3.0, 0.1, 60), (2, at + 0.5, 0.1, 60), (2, at + 2.5, 0.1, 60)] }));
}

const ROUND: [[u16; 3]; 4] = [[57, 60, 64], [57, 60, 65], [55, 60, 64], [55, 59, 62]];

fn chords_of(app: &mut App, bars: usize) { play(app, (0..bars).flat_map(|b| ROUND[b % 4].map(|k| (3, 4.0 * b as f64, 3.5, k)))); }

/// A melody on the bass channel's high keys, so that it stands beside the chords.
fn tune(app: &mut App, channel: u16, from: f64, keys: &[u16], step: f64) { play(app, keys.iter().enumerate().map(|(k, key)| (channel, from + step * k as f64, 0.9 * step, *key))); }

fn exports(app: &App, p: &mut Progress, secs: u32) { p.exported(Export { song: song(&app.state), secs, wav: true, mp3: false, day: DAY }); }

/// A song in which the job of `week` is done.
fn done(week: usize, app: &mut App, p: &mut Progress) {
    let whole = |app: &mut App, bars: f64| place(app, ClipSource::Pattern(1), 0.0, 4.0 * bars, 0.0);
    let voice = |app: &mut App, at: f64, len: f64| place(app, ClipSource::Channel(5), at, len, 0.0);
    let four = |app: &mut App| for (k, n) in ["Intro", "Verse", "Chorus", "End"].iter().enumerate() { part(app, 16.0 * k as f64, n); };
    match week {
        0 => play(app, (0..4).map(|k| (0, f64::from(k), 0.1, 60))),
        1 => beat(app, 1),
        2 => { beat(app, 8); play(app, [(1, 15.75, 0.1, 60), (0, 31.5, 0.1, 60)]); }
        3 => exports(app, p, 31),
        4 => { beat(app, 1); for (k, n) in app.state.project.patterns[0].notes.iter_mut().filter(|n| n.channel == 0).enumerate() { n.velocity = 60 + 20 * k as u8; } play(app, [(0, 3.5, 0.1, 60)]); app.state.project.patterns[0].notes.last_mut().unwrap().velocity = 33; }
        5 => play(app, [(0, 0.0, 0.1, 60), (0, 1.5, 0.1, 60), (1, 1.0, 0.1, 60), (0, 2.75, 0.1, 60), (1, 3.0, 0.1, 60)]),
        6 => { beat(app, 2); play(app, [(4, 0.0, 0.5, 33), (4, 1.5, 0.5, 33), (4, 4.0, 0.5, 31), (4, 6.0, 0.5, 29)]); }
        7 => for song in [1, 2, 3] { p.exported(Export { song, secs: 20, wav: true, mp3: false, day: DAY }); },
        8 => tune(app, 3, 0.0, &[66, 68, 70, 73, 70, 68, 66, 63, 66, 68, 70, 66], 1.0),
        9 => {
            app.state.project.harmony = Some((0, os_model::chords::FIRST_SCALE as u8, 0));
            tune(app, 3, 0.0, &[60, 64, 67, 65, 62, 60], 1.0);
            let mut other = app.state.project.patterns[0].clone();
            other.number = 2;
            other.notes.pop();
            app.state.project.patterns.push(other);
        }
        10 => { tune(app, 3, 0.0, &[64, 67, 69, 71], 2.0); tune(app, 3, 8.0, &[64, 67, 62, 60], 2.0); }
        11 => { voice(app, 0.0, 8.0); tune(app, 3, 0.0, &[57, 60, 62, 60, 57], 1.0); }
        12 => play(app, [[60u16, 64, 67], [57, 60, 64], [65, 69, 72], [62, 65, 69]].into_iter().enumerate().flat_map(|(b, c)| c.map(|k| (3, 4.0 * b as f64, 3.5, k)))),
        13 | 14 => chords_of(app, 4),
        15 => { beat(app, 16); chords_of(app, 16); play(app, (0..16).map(|b| (4, 4.0 * f64::from(b), 1.0, 33))); whole(app, 16.0); exports(app, p, 40); }
        16 => voice(app, 0.0, 16.0),
        17 | 18 | 44 => voice(app, 0.0, 16.0),
        19 => { voice(app, 0.0, 16.0); crate::playlist::arr_mut(&mut app.state).timeline.lyrics = (0..8).map(|k| os_model::lyrics::Line { text: format!("line {k}"), ..Default::default() }).collect(); }
        20 => four(app),
        21 => { chords_of(app, 4); play(app, (4..8).flat_map(|b| { let at = 4.0 * f64::from(b); [(0, at, 0.1, 60), (1, at + 1.0, 0.1, 60), (2, at + 0.5, 0.1, 60), (3, at, 1.0, 60)] })); whole(app, 8.0); part(app, 0.0, "Verse"); part(app, 16.0, "Chorus"); }
        22 => { app.state.project.channels[2].kind = ChannelKind::Automation; place(app, ClipSource::Channel(2), 8.0, 8.0, 0.0); part(app, 16.0, "Chorus"); }
        23 => { four(app); exports(app, p, 121); }
        24 | 25 => { beat(app, 1); tune(app, 3, 0.0, &[60, 62], 1.0); for (k, c) in app.state.project.channels.iter_mut().enumerate() { c.volume = 0.3 + 0.1 * k as f64; c.pan = [0.0, 0.3, -0.4, 0.5, 0.0, 0.0][k]; } }
        26 => for k in 1..=3 { effect(app, k, "AQ Tilt EQ"); },
        27 => { effect(app, 1, "AQ Tube Comp"); let m = app.state.project.mixer.iter_mut().find(|m| m.index == 2).unwrap(); m.routes.push(3); m.send_levels.push((3, 0.0)); }
        28 => { effect(app, 9, "AQ Plate"); for k in 1..=3 { app.state.project.mixer.iter_mut().find(|m| m.index == k).unwrap().routes.push(9); } }
        29 => { effect(app, 1, "AQ Multi Echo"); done(22, app, p); }
        30 => exports(app, p, 10),
        31 => { effect(app, 0, "AQ Maximizer"); exports(app, p, 60); p.exported(Export { song: song(&app.state), secs: 60, wav: false, mp3: true, day: DAY }); }
        32 => { voice(app, 0.0, 16.0); effect(app, 6, "ML Denoise"); }
        33 => app.state.live.setlist.songs = vec![Default::default(); 3],
        34 => p.set = vec![0, 0],
        35 => { app.state.live.setlist.songs = vec![Default::default(); 3]; p.set = vec![2, 0, 1, 2]; }
        36 => { app.state.project.info.title = Some("Eight bars".into()); app.state.project.info.author = Some("Silvia".into()); }
        37 => for (k, from) in [300.0, 0.0, 900.0, 600.0].into_iter().enumerate() { place(app, ClipSource::Channel(5), 2.0 * k as f64, 2.0, from); },
        38 => { app.state.project.info.author = Some("Ade & Marta".into()); exports(app, p, 60); }
        39 => { voice(app, 0.0, 16.0); crate::playlist::arr_mut(&mut app.state).clips[0].muted = true; tune(app, 3, 0.0, &[57, 60, 62, 60, 57, 55, 57, 60], 1.0); }
        40 => { p.first = song(&app.state); p.day = DAY - 1; exports(app, p, 60); }
        41 => tune(app, 3, 0.0, &[69, 72, 76, 74, 72, 69, 67, 69], 4.0),
        42 => voice(app, 0.0, 16.0),
        43 => { done(36, app, p); p.package = song(&app.state); }
        45 => { beat(app, 16); chords_of(app, 16); play(app, (0..16).map(|b| (4, 4.0 * f64::from(b), 1.0, 33))); tune(app, 2, 0.25, &[60, 61], 1.0); voice(app, 0.0, 16.0); whole(app, 16.0); four(app); effect(app, 1, "AQ Tilt EQ"); effect(app, 2, "AQ Glue VCA"); }
        46 | 47 => { beat(app, 2); play(app, (3..5).flat_map(|b| [(0, 4.0 * f64::from(b), 0.1, 60)])); whole(app, 5.0); exports(app, p, 130); }
        _ => unreachable!(),
    }
}

/// What a job asks for can be done, and a new song has none of it.
#[test]
fn every_job_can_be_done_and_an_empty_song_has_done_none() {
    let dir = tempfile::tempdir().unwrap();
    for week in 0..WEEKS {
        let (mut app, mut p) = (studio(), Progress { done: week, part: JOB, ..Default::default() });
        let asks = lines(week, JOB).len();
        app.state.tempo = START;
        let before = check(&Look::at(&app.state), &p, week, JOB);
        assert_eq!(before.len(), asks, "week {}: as many as it has lines", week + 1);
        // A song that was begun another day needs no work for that.
        assert!(!before.iter().all(|x| *x) && count(&before) <= usize::from(matches!(week, 30 | 42)), "week {}: an empty song has {before:?}", week + 1);
        app.state.tempo = 92.0;
        // A recording that is there, as loud as it should be, of today.
        let path = dir.path().join(format!("voice-{week}.wav"));
        let sound: Vec<f32> = (0..2 * listen::RATE as usize * 9).map(|k| 0.5 * (k as f32 * 0.03).sin()).collect();
        std::fs::write(&path, listen::wav(&sound)).unwrap();
        app.state.project.channels[5].sample_path = Some(path.to_string_lossy().into_owned());
        done(week, &mut app, &mut p);
        if week == 42 { crate::project_info::tests::TODAY.set(None); app.state.project.work_time.as_mut().unwrap().started = 46_000.5; }
        let mut l = Look::at(&app.state);
        // What other parts of the program make is set here as they leave it.
        match week {
            16 => for t in &mut l.tapes { assert!(t.peak.is_none() || t.peak.is_some_and(|p| p < 0.76)); t.peak = Some(0.5); },
            17 => l.takes = (3, 2),
            18 => l.tuned = (4, 9),
            44 => { l.warped = true; beat(&mut app, 2); l.views = Look::at(&app.state).views; }
            _ => {}
        }
        let now = check(&l, &p, week, JOB);
        assert!(now.iter().all(|x| *x), "week {} ({}): {:?}", week + 1, text().weeks[week].title, lines(week, JOB).iter().zip(&now).collect::<Vec<_>>());
    }
    crate::project_info::tests::TODAY.set(None);
}

#[test]
fn the_texts_have_the_same_lines_in_every_language() {
    use os_journey::{missions, story::{parts, TUTORIALS}};
    let all = [include_str!("../../../../docs/story.md"), include_str!("../../../../docs/story-it.md"), include_str!("../../../../docs/story-fr.md")].map(|t| Story::read(t).unwrap());
    for s in &all {
        assert_eq!((s.months.len(), s.weeks.len(), s.board.1.len()), (12, WEEKS, board::CLIENTS));
        assert!(!s.after.1.is_empty() && s.board.1.iter().all(|c| !c.wish.is_empty() && !c.thanks.is_empty()));
        // What is asked for can be said, with as many numbers as it has.
        let said = |a: Ask| { let (name, numbers) = a.name(); let words = s.word(name); assert!(!words.is_empty(), "{name}"); assert_eq!(words.matches("{}").count(), numbers.iter().filter(|n| **n > 0).count(), "{name}: {words}"); };
        for (k, w) in s.weeks.iter().enumerate() {
            assert_eq!(w.hear.is_some(), listen::examples(k + 1).is_some(), "the examples of week {}", k + 1);
            assert!(w.hear.is_none_or(|h| !h[1].is_empty()) && w.parts.len() == parts(k));
            for (j, part) in w.parts.iter().enumerate() {
                let first = &all[0].weeks[k].parts[j];
                assert_eq!((part.asks.len(), part.scene.len()), (first.asks.len(), first.scene.len()), "week {}, {j}: {}", k + 1, w.title);
                assert!(part.scene.iter().zip(&first.scene).all(|(a, b)| a.starts_with("~ ") == b.starts_with("~ ")), "week {}, {j}: who plots", k + 1);
                missions::asks(k, j).iter().for_each(|a| said(*a));
            }
            for id in TUTORIALS[k] { assert!(crate::help::tour::find(id).is_some(), "{id}"); }
        }
        for n in 0..600 { board::job(n).asks.into_iter().for_each(said); }
        for w in ["any", "story", "album", "take", "on", "keep", "this", "no", "sell", "another", "gone", "tab_ear", "tab_exercise", "tab_job", "tab_request", "tab_song"] { assert!(!s.word(w).is_empty(), "{w}"); }
    }
}

/// Both pieces heard, and the right one chosen, as often as it takes.
fn hear_right(app: &mut App) {
    for _ in 0..os_journey::ear::ROW {
        act(app, Do::Play(0));
        act(app, Do::Play(1));
        let ear = app.state.story.ear;
        act(app, Do::Say(os_journey::ear::pair(ear.week, ear.seed).1));
    }
}

/// Part after part, none of them before the one in front of it; each is paid once, and a beat is sold to one client.
#[test]
fn a_week_has_four_parts_and_a_month_ends_with_a_song_on_the_record() {
    let mut app = studio();
    act(&mut app, Do::Take);
    assert_eq!((progress().done, progress().part, progress().cash), (0, EAR, 0), "nothing is done yet");
    // Who did not hear both cannot say which, and a wrong one begins again with the same two.
    act(&mut app, Do::Say(0));
    act(&mut app, Do::Play(0));
    act(&mut app, Do::Say(0));
    assert_eq!(app.state.story.ear.row, 0);
    act(&mut app, Do::Play(1));
    let first = app.state.story.ear;
    act(&mut app, Do::Say(os_journey::ear::pair(0, first.seed).1));
    assert!(app.state.story.ear.row == 1 && app.state.story.ear.heard == [false; 2] && app.state.story.ear.seed != first.seed);
    act(&mut app, Do::Play(0));
    act(&mut app, Do::Play(1));
    let second = app.state.story.ear;
    act(&mut app, Do::Say(1 - os_journey::ear::pair(0, second.seed).1));
    assert!(app.state.story.ear == (Ear { row: 0, wrong: true, ..second }));
    act(&mut app, Do::Take);
    assert_eq!(progress().part, EAR);
    hear_right(&mut app);
    act(&mut app, Do::Take);
    act(&mut app, Do::Take);
    assert_eq!((progress().done, progress().part, progress().cash), (0, 1, 0), "who learns is not paid");
    // One hit at the start of each of two bars.
    play(&mut app, [(0, 0.0, 0.1, 60), (0, 4.0, 0.1, 60)]);
    act(&mut app, Do::Take);
    assert_eq!(progress().part, JOB);
    app.state.project.patterns[0].notes.clear();
    done(0, &mut app, &mut Progress::default());
    act(&mut app, Do::Take);
    assert_eq!((progress().part, progress().cash), (3, 50));
    // The alarm clock has to be slower than 92.
    act(&mut app, Do::Take);
    assert_eq!(progress().done, 0);
    app.state.tempo = 70.0;
    act(&mut app, Do::Take);
    assert_eq!((progress().done, progress().part, app.state.story.at), (1, EAR, None));
    // A part that is done can be read again, one that is not there yet cannot.
    act(&mut app, Do::Part(0, 2));
    assert_eq!(app.state.story.at, Some((0, 2)));
    act(&mut app, Do::Part(1, 1));
    assert_eq!(app.state.story.at, None);
    // The last of July: a song with a name goes on the record.
    keep(&Progress { done: 3, part: SONG, ..progress() });
    app.state.project.patterns[0].notes.clear();
    beat(&mut app, 2);
    let mut p = progress();
    exports(&app, &mut p, 31);
    keep(&p);
    act(&mut app, Do::Take);
    assert_eq!(progress().done, 3, "it has no name yet");
    app.state.project.info.title = Some("  First light ".into());
    act(&mut app, Do::Take);
    assert!(app.state.story.record && progress().done == 4 && progress().record == [(song(&app.state), "First light".to_owned())]);
    // The barber at the board: 75 to 105 beats per minute, 40 to 90 seconds, nobody sings.
    let mut p = progress();
    let number = (0..40).find(|n| board::job(*n).client == 0).unwrap();
    p.board.open[1] = number;
    keep(&p);
    let (cash, Some(Ask::Tempo(slow, _))) = (p.cash, board::job(number).asks.first().copied()) else { panic!() };
    app.state.tempo = f64::from(slow) + 1.0;
    act(&mut app, Do::Sell(1));
    assert_eq!(progress().cash, cash, "nothing is in the arrangement");
    for k in 0..24 { place(&mut app, ClipSource::Pattern(1), 4.0 * f64::from(k), 4.0, 0.0); }
    act(&mut app, Do::Sell(1));
    act(&mut app, Do::Sell(1));
    assert_eq!(progress().cash, cash + board::job(number).pays);
    assert!(progress().board.sold.len() == 1 && progress().board.open[1] != number && app.state.story.thanks == Some((1, 0)));
    crate::project_info::tests::TODAY.set(None);
}

/// Everything a mission can ask for is found where it is, and not where it is not.
#[test]
fn what_is_asked_for_is_heard_where_it_is() {
    use Ask::*;
    let look = |make: &dyn Fn(&mut App, &mut Progress), yes: &[Ask], no: &[Ask]| {
        let (mut app, mut p) = (studio(), Progress::default());
        make(&mut app, &mut p);
        let l = Look::at(&app.state);
        let none = Vec::new();
        let any = |a: Ask| l.views.iter().chain([&none]).any(|v| has(&l, &p, v, a));
        for a in yes { assert!(any(*a), "{a:?} is there"); }
        for a in no { assert!(!any(*a), "{a:?} is not there"); }
    };
    let scale = |app: &mut App, root: u8, minor: bool| app.state.project.harmony = Some((root, os_model::chords::FIRST_SCALE as u8 + if minor { 6 } else { 0 }, 0));
    look(&|app, _| beat(app, 4), &[Bars(4), Same, Sounds(3), Less(5), Many(8), Off(4), Beats, Starts, EveryBeat, NoVoice, NoLow, Speed, Tempo(90, 95), Secs(9, 12)],
        &[Bars(5), Change(4), Hole, Hits(2), NoDrums, Forces(2), Leave, Grow, Notes(4), Chords(1), Title, Author, Both, Export(1), Wav, Voice, Tapes(1), Parts(1), Line, Room, Verb, Echo, Comp, Duck, Limit, Mend, Eq(1), Set(1), Played(1), First, Minor, Major, Key, Empty, Low(1), OneNote, Three]);
    look(&|app, _| { beat(app, 3); play(app, [(0, 12.0, 0.1, 60)]); }, &[Leave, Change(4), Hits(22)], &[Beats]);
    look(&|app, _| play(app, [(0, 0.0, 0.1, 60), (0, 4.0, 0.1, 60)]), &[Starts, Bars(2), Hits(2), Hole, Less(1)], &[Beats, Sounds(2), Off(1)]);
    look(&|app, _| { scale(app, 0, false); tune(app, 3, 0.0, &[60, 62, 64, 65, 67, 65, 62, 60], 1.0); play(app, [(3, 12.0, 4.0, 60)]); }, &[Notes(9), Few(9), Steps, Home, Key, Major, Long(4), Pause, Rest(3), Again(3), NoDrums], &[Few(8), Black, Minor, Long(5), Rest(5), Again(4), Chords(1)]);
    look(&|app, _| tune(app, 3, 0.0, &[66, 73, 68, 63, 70, 66], 1.0), &[Black, Notes(6)], &[Steps, Home, Key, Pause]);
    look(&|app, _| chords_of(app, 4), &[Chords(4), Fit, Common, Near, Bright, Dark, Long(3), Thin(3), Minor], &[Chords(5), Thin(2), Long(4)]);
    look(&|app, _| play(app, [[60u16, 64, 67], [66, 70, 73]].into_iter().enumerate().flat_map(|(b, c)| c.map(|k| (3, 4.0 * b as f64, 3.5, k)))), &[Chords(2), Bright], &[Fit, Common, Near, Dark]);
    look(&|app, _| play(app, (0..8).map(|k| (4, f64::from(k), 0.5, 33))), &[Low(8), OneNote], &[NoLow, Low(9)]);
    look(&|app, _| { beat(app, 1); let n = &mut app.state.project.patterns[0].notes; for (k, n) in n.iter_mut().filter(|n| n.channel == 0).enumerate() { n.velocity = 60 + 20 * k as u8; } }, &[Forces(3)], &[Forces(4)]);
    // The second half has two sounds more, and they come at ten seconds.
    look(&|app, _| { app.state.tempo = 96.0; play(app, (0..32).step_by(4).map(|q| (0, f64::from(q), 0.1, 60))); play(app, (16..32).flat_map(|q| [(1, f64::from(q), 0.1, 60), (2, f64::from(q) + 0.5, 0.1, 60)])); place(app, ClipSource::Pattern(1), 0.0, 32.0, 0.0); }, &[Grow, Turn(10), Secs(18, 22)], &[Leave, Turn(5), Empty]);
    look(&|app, p| { done(46, app, p); app.state.project.info.title = Some("A".into()); app.state.project.info.author = Some("Ade & Marta".into()); p.first = song(&app.state); p.set = vec![0, 2, 0]; app.state.live.setlist.songs = vec![Default::default(); 3]; app.state.project.bar = None; },
        &[Empty, Title, Author, Both, Export(130), Wav, First, Older, Set(3), Played(2)], &[Export(131), Set(4), Played(3)]);
    look(&|app, _| {
        for (k, from) in [300.0, 0.0, 900.0, 600.0].into_iter().enumerate() { place(app, ClipSource::Channel(5), 2.0 * k as f64, 2.0, from); }
        for (k, n) in ["Intro", "Verse", "End"].iter().enumerate() { part(app, 4.0 * k as f64, n); }
        crate::playlist::arr_mut(&mut app.state).timeline.lyrics = (0..4).map(|k| os_model::lyrics::Line { text: format!("line {k}"), ..Default::default() }).collect();
        for (k, name) in ["AQ Tilt EQ", "AQ Tube Comp", "AQ Multi Echo", "ML Denoise"].iter().enumerate() { effect(app, 1 + k as u16, name); }
        effect(app, 2, "AQ Tilt EQ");
        effect(app, 9, "AQ Plate");
        effect(app, 0, "AQ Maximizer");
        app.state.project.mixer.iter_mut().find(|m| m.index == 1).unwrap().routes.push(9);
    }, &[Voice, Tapes(4), Pieces(4), Parts(3), Words(4), Eq(2), Comp, Echo, Mend, Verb, Room, Limit], &[NoVoice, Pieces(5), Parts(4), Words(5), Eq(3), Tuned, Takes(1)]);
    look(&|app, p| { done(25, app, p); done(22, app, p); effect(app, 1, "AQ Auto Pan"); }, &[Aside(2), Levels(3), Line, Across], &[Aside(4)]);
    crate::project_info::tests::TODAY.set(None);
}

/// What the other clients ask for, one thing at a time.
#[test]
fn clients_hear_what_they_asked_for() {
    let song = |make: &dyn Fn(&mut App)| { let mut app = studio(); make(&mut app); let l = Look::at(&app.state); l };
    let yes = |l: &Look, a: Ask| assert!(asked(l, a), "{a:?}");
    let no = |l: &Look, a: Ask| assert!(!asked(l, a), "{a:?}");
    let all = |app: &mut App, bars: f64| place(app, ClipSource::Pattern(1), 0.0, 4.0 * bars, 0.0);
    // Chords first, drums from the third bar on, at 92: the change is at five seconds.
    let l = song(&|app| { chords_of(app, 8); play(app, (2..8).flat_map(|b| (0..4).map(move |q| (0, 4.0 * f64::from(b) + f64::from(q), 0.1, 60)))); all(app, 8.0); });
    for a in [Ask::Bare(2), Ask::Minor, Ask::Thin(4), Ask::NoVoice, Ask::Secs(18, 24), Ask::Turn(5), Ask::Sounds(2), Ask::EveryBeat] { yes(&l, a); }
    for a in [Ask::Bare(4), Ask::Three, Ask::Thin(2), Ask::Secs(30, 60), Ask::Turn(12), Ask::Sounds(5), Ask::Home, Ask::Across, Ask::Tempo(95, 110)] { no(&l, a); }
    let l = song(&|app| { app.state.project.harmony = Some((9, 73, 0)); app.state.project.bar = Some((3, 4)); tune(app, 3, 0.0, &[64, 60, 57], 1.0); all(app, 1.0); });
    for a in [Ask::Minor, Ask::Home, Ask::Three] { yes(&l, a); }
    no(&l, Ask::Major);
    let l = song(&|_| {});
    no(&l, Ask::NoVoice);
    crate::project_info::tests::TODAY.set(None);
}

/// `AQUILA_SHOTS=<dir>` saves the pages.
#[test]
fn the_page_shows_every_part_the_board_the_record_and_the_end() {
    let mut app = studio();
    // The look the program starts with: a test has the other one by itself.
    prefs::set_check(&crate::dock::ONE_WINDOW, true);
    app.set_design(os_theme::design::Design::Lemon, false);
    let shots = std::env::var_os("AQUILA_SHOTS").map(std::path::PathBuf::from);
    let mut canvas = os_ui::Canvas::new(1440, 900, 1.0).unwrap();
    app.state.screen = (1440.0, 900.0);
    let has = |app: &App, what: Do| app.hits.iter().any(|h| h.action == crate::help::hit(crate::help::Hit::Story(what)));
    let mut save = |app: &mut App, name: &str, down: f32| {
        app.state.guide.scroll = 0.0;
        if down > 0.0 { app.paint(&mut canvas, None); app.state.guide.scroll_by(down, crate::help::body(&app.state).h); }
        app.paint(&mut canvas, None);
        if let Some(dir) = &shots { canvas.pixmap.save_png(dir.join(format!("story-{name}.png"))).unwrap(); }
    };
    crate::help::open_story(&mut app);
    save(&mut app, "01", 0.0);
    save(&mut app, "01-ear", 900.0);
    assert!(has(&app, Do::Hear(0, 0)) && has(&app, Do::Hear(0, 1)) && has(&app, Do::Play(0)) && has(&app, Do::Play(1)) && !has(&app, Do::Say(0)) && !has(&app, Do::Take) && !has(&app, Do::Board));
    act(&mut app, Do::Play(0));
    act(&mut app, Do::Play(1));
    save(&mut app, "01-heard", 900.0);
    assert!(has(&app, Do::Say(0)) && has(&app, Do::Say(1)));
    hear_right(&mut app);
    hear_right(&mut app);
    save(&mut app, "01-right", 900.0);
    assert!(has(&app, Do::Take) && !has(&app, Do::Play(0)));
    act(&mut app, Do::Take);
    play(&mut app, [(0, 0.0, 0.1, 60), (0, 4.0, 0.1, 60)]);
    save(&mut app, "01-exercise", 0.0);
    assert!(has(&app, Do::Part(0, EAR)) && !has(&app, Do::Part(0, JOB)));
    save(&mut app, "01-exercise-below", 900.0);
    assert!(has(&app, Do::Take) && has(&app, Do::Tutorial("first-beat")));
    // A week in which others plot, its job half done, and somebody who pays.
    let names = ["Uovo", "Un basso d'agosto", "Va be'", "Milano sale e scende", "22.51"];
    let record: Vec<(u32, String)> = names.iter().enumerate().map(|(k, n)| (k as u32 + 1, (*n).to_owned())).collect();
    keep(&Progress { done: 21, part: JOB, cash: 3_840, record, ..Default::default() });
    act(&mut app, Do::Here);
    save(&mut app, "22-job", 560.0);
    keep(&Progress { part: 3, ..progress() });
    save(&mut app, "22-request", 0.0);
    save(&mut app, "22-request-below", 900.0);
    assert!(has(&app, Do::Board) && has(&app, Do::Record) && !has(&app, Do::Take));
    crate::help::act(&mut app, crate::help::Hit::Story(Do::Record));
    save(&mut app, "record", 0.0);
    assert!(has(&app, Do::Here));
    crate::help::act(&mut app, crate::help::Hit::Story(Do::Board));
    save(&mut app, "board", 0.0);
    assert!(has(&app, Do::Another(0)) && has(&app, Do::Here));
    keep(&Progress { done: WEEKS, part: 0, day: 1, ..progress() });
    crate::help::act(&mut app, crate::help::Hit::Story(Do::Here));
    save(&mut app, "end", 0.0);
    assert!(!has(&app, Do::Take));
    crate::help::open_tours(&mut app);
    save(&mut app, "tutorials", 0.0);
    assert!(has(&app, Do::Here));
    crate::project_info::tests::TODAY.set(None);
}
