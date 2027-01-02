// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Playlist audio-to-MIDI. Setup and CPU inference run on a cancellable worker.
use crate::{
    app::{App, State},
    dialog::{Answer, Body, Kind, Msg, Then, spans},
    history::{Snap, Tail},
    midi_extraction_setup::{self as setup, Result},
    playlist as pl,
    model_file::check,
    python_engine::run,
};
use os_engine::{Engine, PlayMode, SampleLibrary};
use os_model::{
    Arrangement, Channel, Clip, ClipSource, MixerTrack, Note, Project,
    timeline::{TempoMap, TempoPoint, Timeline},
};
use std::{
    fs,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

pub(crate) const VISIBILITY: &str = "visible_playlist-extract-midi";
const TITLE: &str = "Extract MIDI";
const PLAYER: &str = "ML Pure Player";

/// Whether a stem lane plays the original audio, its extracted MIDI lanes, or both.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Audition {
    Stem,
    Midi,
    Both,
}

/// First audio clip on a Playlist track (skipping automation clips).
pub(crate) fn first_audio_clip(s: &State, row: u16) -> Option<usize> {
    pl::clips(s).iter().enumerate().find_map(|(i, c)| {
        if c.track != row { return None; }
        let ClipSource::Channel(id) = c.source else { return None };
        s.project.channel(id).is_some_and(|ch| ch.kind.is_sampler()).then_some(i)
    })
}

/// Playlist rows holding pattern clips created by `import` for any audio clip on `stem_row`.
pub(crate) fn derived_rows(s: &State, stem_row: u16) -> Vec<u16> {
    let labels: std::collections::BTreeSet<String> = pl::clips(s)
        .iter()
        .filter(|c| c.track == stem_row && matches!(c.source, ClipSource::Channel(id) if s.project.channel(id).is_some_and(|ch| ch.kind.is_sampler())))
        .map(|c| format!("{} - MIDI", pl::clip_name(s, c)))
        .collect();
    if labels.is_empty() { return Vec::new(); }
    let channel_ids: std::collections::BTreeSet<u16> = s.rack.groups.iter()
        .filter(|g| labels.contains(&g.name))
        .flat_map(|g| g.members.iter().filter_map(|&m| s.project.channels.get(m).map(|ch| ch.index)))
        .collect();
    if channel_ids.is_empty() { return Vec::new(); }
    let mut rows: Vec<u16> = pl::clips(s).iter().filter_map(|c| {
        let ClipSource::Pattern(n) = c.source else { return None };
        let has_note = s.project.pattern(n).is_some_and(|p| p.notes.iter().any(|note| channel_ids.contains(&note.channel)));
        (has_note && c.track != stem_row).then_some(c.track)
    }).collect();
    rows.sort_unstable();
    rows.dedup();
    rows
}

pub(crate) fn audition_mode(s: &State, stem_row: u16) -> Option<Audition> {
    let derived = derived_rows(s, stem_row);
    if derived.is_empty() { return None; }
    let stem_on = pl::track_on(s, stem_row);
    let midi_on = derived.iter().any(|&r| pl::track_on(s, r));
    Some(match (stem_on, midi_on) {
        (true, false) => Audition::Stem,
        (false, true) => Audition::Midi,
        _ => Audition::Both,
    })
}

pub(crate) fn set_audition(s: &mut State, stem_row: u16, mode: Audition) -> Option<String> {
    let derived = derived_rows(s, stem_row);
    if derived.is_empty() { return None; }
    pl::snapshot_as(s, "Switch stem / MIDI");
    let arr = pl::arr_mut(s);
    if let Some(track) = arr.tracks.get_mut(usize::from(stem_row)) {
        track.enabled = matches!(mode, Audition::Stem | Audition::Both);
    }
    for row in derived {
        if let Some(track) = arr.tracks.get_mut(usize::from(row)) {
            track.enabled = matches!(mode, Audition::Midi | Audition::Both);
        }
    }
    Some(match mode {
        Audition::Stem => "Playing stem only",
        Audition::Midi => "Playing extracted MIDI only",
        Audition::Both => "Playing stem and MIDI",
    }.into())
}

#[derive(PartialEq)]
struct Source {
    arrangement: u16,
    project_path: Option<PathBuf>,
    clip: Clip,
    channel: Channel,
    path: PathBuf,
    points: Vec<TempoPoint>,
    bar: Option<(u16, u16)>,
    ppq: u16,
    tempo: f64,
    main_pitch: Option<i16>,
}

impl Source {
    fn new(state: &State, index: usize) -> Result<Self> {
        let arrangement = state
            .project
            .arrangement()
            .ok_or("The Playlist is empty.")?;
        let clip = arrangement
            .clips
            .get(index)
            .ok_or("This clip is no longer in the Playlist.")?;
        let ClipSource::Channel(id) = clip.source else {
            return Err("Choose an audio clip.".into());
        };
        let channel = state
            .project
            .channels
            .iter()
            .find(|ch| ch.index == id && ch.kind.is_sampler())
            .ok_or("Choose an audio clip.")?;
        if crate::ara::is(channel) {
            return Err(
                "Bounce this ARA clip to audio before extracting MIDI from the edited sound."
                    .into(),
            );
        }
        let path = PathBuf::from(crate::plugins::resolve_sample(
            channel
                .sample_path
                .as_deref()
                .ok_or("This clip has no sample.")?,
        ));
        if !path.is_file() {
            return Err("Locate the clip's audio file before extracting MIDI.".into());
        }
        if clip.length == 0 || clip.position.checked_add(clip.length).is_none() {
            return Err("This clip has no valid playback range.".into());
        }
        Ok(Self {
            arrangement: arrangement.number,
            project_path: state.path.clone(),
            clip: clip.clone(),
            channel: channel.clone(),
            path,
            points: arrangement.timeline.tempo.clone(),
            bar: state.project.bar,
            ppq: state.project.ppq,
            tempo: state.tempo,
            main_pitch: state.project.main_pitch,
        })
    }

    fn tempo_map(&self) -> TempoMap {
        TempoMap::new(
            self.ppq,
            self.bar.unwrap_or((4, 4)).1,
            self.tempo,
            &self.points,
        )
    }

    fn dry_project(&self) -> Project {
        let mut channel = self.channel.clone();
        channel.mixer_track = 0;
        channel.enabled = true;
        channel.sample_path = Some(self.path.to_string_lossy().into_owned());
        let mut clip = self.clip.clone();
        clip.muted = false;
        clip.track = 0;
        let mut master = MixerTrack::new(0);
        master.strip_bypassed = true;
        master.slots_enabled = false;
        let arrangement = Arrangement {
            clips: vec![clip],
            timeline: Timeline {
                tempo: self.points.clone(),
                ..Default::default()
            },
            ..os_flp::project::default_arrangement()
        };
        Project {
            channels: vec![channel],
            mixer: vec![master],
            arrangements: vec![arrangement],
            ppq: self.ppq,
            tempo: Some(self.tempo),
            bar: self.bar,
            main_pitch: self.main_pitch,
            ..Default::default()
        }
    }
}

#[derive(serde::Deserialize)]
struct Part {
    name: String,
    program: i16,
    drums: bool,
    notes: Vec<(f64, f64, u16, u8)>,
}
type Progress = (String, Option<(u64, u64)>);

enum Event {
    Progress(Progress),
    Done(Result<Vec<Part>>),
}

pub(crate) struct Job {
    index: usize,
    source: Source,
    receiver: mpsc::Receiver<Event>,
    stop: Arc<AtomicBool>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn fail(app: &mut App, error: &str) {
    app.tell(Kind::Error, TITLE, spans(&[error]));
}

pub(crate) fn request(app: &mut App, index: usize) {
    if app.midi_extraction.is_some() {
        return;
    }
    if let Err(error) = Source::new(&app.state, index) {
        return fail(app, &error);
    }
    match setup::root() {
        Ok(root) if setup::ready(&root) => start(app, index, false),
        Ok(_) => app.show_msg(Msg::new(
            Kind::Question, "Download MIDI extraction?",
            spans(&["Install Dettato and its models to extract notes and drums from audio clips.\n\nThis one-time setup needs internet and up to 3 GB of free disk space. Extraction runs on this computer and adds editable MIDI tracks below the source clip."]),
            &[Answer::Yes, Answer::No], Then::ExtractMidiDownload(index),
        ).labelled(&["Download & install", "Cancel"])),
        Err(error) => fail(app, &error),
    }
}

pub(crate) fn start(app: &mut App, index: usize, install: bool) {
    if app.midi_extraction.is_some() {
        return;
    }
    let (source, root) =
        match Source::new(&app.state, index).and_then(|source| Ok((source, setup::root()?))) {
            Ok(input) => input,
            Err(error) => return fail(app, &error),
        };
    let project = source.dry_project();
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    let (sender, receiver) = mpsc::channel();
    app.midi_extraction = Some(Job {
        index,
        source,
        receiver,
        stop,
    });
    app.show_msg(Msg::new(
        Kind::Info,
        TITLE,
        spans(&["Preparing MIDI extraction..."]),
        &[Answer::Cancel],
        Then::ExtractMidiCancel,
    ));
    std::thread::spawn(move || {
        let progress = |label: &str, bytes| {
            let _ = sender.send(Event::Progress((label.into(), bytes)));
        };
        let result = work(&root, &project, install, &flag, &progress);
        let _ = sender.send(Event::Done(result));
    });
}

pub(crate) fn cancel(app: &mut App) {
    if let Some(job) = &app.midi_extraction {
        job.stop.store(true, Ordering::Relaxed);
        app.show_msg(Msg::new(
            Kind::Info,
            TITLE,
            spans(&["Stopping MIDI extraction..."]),
            &[],
            Then::ExtractMidiCancel,
        ));
    }
}

pub(crate) fn tick(app: &mut App) {
    let Some(job) = &app.midi_extraction else {
        return;
    };
    let mut progress = None;
    let result = loop {
        match job.receiver.try_recv() {
            Ok(Event::Progress(event)) => progress = Some(event),
            Ok(Event::Done(result)) => break Some(result),
            Err(mpsc::TryRecvError::Empty) => break None,
            Err(mpsc::TryRecvError::Disconnected) => {
                break Some(Err("The MIDI extraction worker stopped.".into()));
            }
        }
    };
    if let Some(result) = result {
        let job = app.midi_extraction.take().unwrap();
        app.state.dialogs.retain(
            |modal| !matches!(&modal.body, Body::Msg(msg) if msg.then == Then::ExtractMidiCancel),
        );
        if job.stop.load(Ordering::Relaxed) {
            app.state.message = Some("MIDI extraction cancelled.".into());
        } else {
            match result.and_then(|parts| import(app, &job, parts)) {
                Ok(Some(parts)) => {
                    app.state.message = Some(format!(
                        "Extracted {parts} editable MIDI tracks. Undo removes the extraction."
                    ))
                }
                Ok(None) => app.tell(
                    Kind::Info,
                    TITLE,
                    spans(&["Dettato found no MIDI notes in this clip."]),
                ),
                Err(error) => fail(app, &error),
            }
        }
        app.modal_changed();
        app.invalidate();
    } else if !job.stop.load(Ordering::Relaxed)
        && let Some((label, bytes)) = progress
        && let Some(msg) =
            app.state
                .dialogs
                .iter_mut()
                .rev()
                .find_map(|modal| match &mut modal.body {
                    Body::Msg(msg) if msg.then == Then::ExtractMidiCancel => Some(msg),
                    _ => None,
                })
    {
        msg.text = spans(&[&label, "\n\nYour audio stays on this computer."]);
        msg.progress = bytes;
        app.invalidate();
    }
}

fn write_input(project: &Project, destination: &Path, stop: &AtomicBool) -> Result<()> {
    let clip = &project.arrangements[0].clips[0];
    let path = Path::new(project.channels[0].sample_path.as_deref().unwrap());
    let sample = os_engine::sample::load_shared(path)
        .map_err(|e| format!("Could not read the audio clip: {e}"))?;
    if sample.frames() == 0 {
        return Err("The audio file is empty.".into());
    }
    let rate = sample.rate.min(48_000);
    drop(sample);
    let tempo = project.tempo_map(project.tempo.unwrap_or(120.0));
    let frames = tempo
        .frame(clip.end().into(), rate)
        .saturating_sub(tempo.frame(clip.position.into(), rate));
    if frames == 0 || frames > (u64::from(u32::MAX) - 128) / 8 {
        return Err(
            "This clip exceeds the supported WAV duration. Shorten the clip and try again.".into(),
        );
    }
    let mut engine = Engine::new(project, &mut SampleLibrary::new(None), rate, PlayMode::Song);
    engine.set_looping(false);
    engine.set_interpolation(512);
    engine.seek_tick(clip.position.into());
    let mut wav = BufWriter::new(fs::File::create(destination).map_err(setup::error)?);
    os_engine::wav::write_f32_stereo_header(&mut wav, rate, frames).map_err(setup::error)?;
    let mut output = Vec::new();
    let mut bytes = Vec::new();
    let mut remaining = frames as usize * 2;
    let mut ticks = clip.length as usize;
    while ticks > 0 && remaining > 0 {
        check(stop)?;
        let block = ticks.min(32);
        output.clear();
        let finished = engine.render_ticks(block, &mut output);
        bytes.clear();
        for &value in output.iter().take(remaining) {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        wav.write_all(&bytes).map_err(setup::error)?;
        remaining -= bytes.len() / 4;
        ticks -= block;
        if finished {
            break;
        }
    }
    let silence = [0u8; 8192];
    while remaining > 0 {
        check(stop)?;
        let n = (remaining * 4).min(silence.len());
        wav.write_all(&silence[..n]).map_err(setup::error)?;
        remaining -= n / 4;
    }
    wav.flush().map_err(setup::error)
}

fn work(
    root: &Path,
    project: &Project,
    install: bool,
    stop: &AtomicBool,
    progress: &impl Fn(&str, Option<(u64, u64)>),
) -> Result<Vec<Part>> {
    let _lock = setup::prepare(root, install, stop, progress)?;
    let scratch = crate::job_scratch::create(root, "midi-extract", &["source.wav", "notes.json"])
        .map_err(setup::error)?;
    let wave = scratch.path().join("source.wav");
    let result = scratch.path().join("notes.json");
    progress("Preparing the selected Playlist clip...", None);
    write_input(project, &wave, stop)?;
    progress(
        "Detecting notes, instruments and drums. Longer clips take more time...",
        None,
    );
    let mut worker = setup::worker(root);
    worker.arg(wave).arg(&result);
    if let Err(error) = run(worker, root, stop) {
        if !stop.load(Ordering::Relaxed) {
            // Leave verified assets available for repair.
            let _ = fs::remove_file(root.join("ready.txt"));
        }
        return Err(format!("{error}\n{}", root.join("setup.log").display()));
    }
    check(stop)?;
    if fs::metadata(&result).map_err(setup::error)?.len() > 64 * 1024 * 1024 {
        return Err("This clip produced too many notes. Extract a shorter section.".into());
    }
    serde_json::from_reader(fs::File::open(result).map_err(setup::error)?)
        .map_err(|e| format!("Could not read Dettato's note data: {e}"))
}

fn import(app: &mut App, job: &Job, parts: Vec<Part>) -> Result<Option<usize>> {
    let s = &mut app.state;
    let source = &job.source;
    if Source::new(s, job.index).as_ref() != Ok(source) {
        return Err(
            "The source clip or project timing changed. Run Extract MIDI on the updated clip."
                .into(),
        );
    }
    let map = source.tempo_map();
    let start = source.clip.position;
    let length = source.clip.length;
    let seconds = map.seconds(f64::from(start));
    let last = map.seconds(f64::from(source.clip.end())) - seconds;
    let to_tick = |t: f64| {
        (map.tick(seconds + t).round() as u32)
            .saturating_sub(start)
            .min(length)
    };
    let tracks: Vec<_> = parts
        .into_iter()
        .filter_map(|part| {
            let mut notes: Vec<_> = part
                .notes
                .into_iter()
                .filter_map(|(on, off, key, velocity)| {
                    if !on.is_finite()
                        || !off.is_finite()
                        || on >= last
                        || off <= on
                        || off <= 0.0
                        || key > 127
                    {
                        return None;
                    }
                    let position = to_tick(on.max(0.0));
                    let end = to_tick(off.min(last)).max(position + 1).min(length);
                    (end > position).then(|| Note {
                        key,
                        velocity: velocity.clamp(1, 127),
                        length: end - position,
                        ..Note::step(0, position)
                    })
                })
                .collect();
            notes.sort_by_key(|note| note.position);
            (!notes.is_empty()).then_some((
                part.name,
                part.program.clamp(0, 127) as u8,
                part.drums,
                notes,
            ))
        })
        .collect();
    let count = tracks.len();
    if count == 0 {
        return Ok(None);
    }
    let rows = crate::stem_separation::empty_rows(s, source.clip.track, count);
    if rows.len() != count {
        return Err(format!(
            "MIDI extraction needs {count} empty Playlist tracks."
        ));
    }
    let occupied: std::collections::BTreeSet<_> = s
        .project
        .patterns
        .iter()
        .map(|p| p.number)
        .chain(
            s.project
                .arrangements
                .iter()
                .flat_map(|a| &a.clips)
                .filter_map(|clip| match clip.source {
                    ClipSource::Pattern(n) => Some(n),
                    ClipSource::Channel(_) => None,
                }),
        )
        .collect();
    let patterns: Vec<_> = (1..=crate::patterns::MAX)
        .filter(|n| !occupied.contains(n))
        .take(count)
        .collect();
    if patterns.len() != count {
        return Err(format!("MIDI extraction needs {count} free patterns."));
    }
    let max_channel = usize::from(
        s.project
            .channels
            .iter()
            .map(|c| c.index)
            .max()
            .unwrap_or(0),
    );
    if max_channel + count > usize::from(u16::MAX) {
        return Err("MIDI extraction needs additional Channel Rack slots.".into());
    }
    let player = s
        .plugins
        .available
        .iter()
        .find(|p| p.desc.name == PLAYER && crate::project_plugins::is_builtin(&p.desc))
        .map(|p| p.desc.clone())
        .ok_or("ML Pure Player is unavailable.")?;
    let clip_name = pl::clip_name(s, &source.clip).into_owned();
    let first = s.project.channels.len();
    let previous_clips = pl::clips(s).len();
    pl::snapshot_with(
        s,
        TITLE,
        Snap::Several(vec![
            Snap::Patterns {
                patterns: s.project.patterns.clone(),
                current: s.pattern,
            },
            Snap::Tail(Box::new(Tail::now(s, first))),
        ]),
    );
    for ((row, number), (name, program, drums, mut notes)) in
        rows.into_iter().zip(patterns.iter().copied()).zip(tracks)
    {
        let name: String = if name.trim().is_empty() {
            if drums {
                "Drums".into()
            } else {
                "Instrument".into()
            }
        } else {
            name.chars().filter(|c| !c.is_control()).take(80).collect()
        };
        let channel_row = crate::app::add_plugin_channel(&mut s.project, PLAYER);
        let channel = &mut s.project.channels[channel_row];
        crate::midi_file::assign_gm_patch(
            channel,
            &player,
            if drums { 128 } else { 0 },
            program,
        );
        channel.name = Some(name.clone());
        channel.mixer_track = 0;
        for note in &mut notes {
            note.channel = channel.index;
        }
        let pattern = crate::patterns::pat_mut(s, number);
        pattern.name = Some(name.clone());
        pattern.notes = notes;
        let arrangement = pl::arr_mut(s);
        arrangement.tracks[usize::from(row)].name = Some(name);
        arrangement
            .clips
            .push(Clip::new(start, length, row, ClipSource::Pattern(number)));
        pl::reveal_track(s, row);
    }
    s.rack.groups.insert(
        0,
        crate::rack::Group {
            name: format!("{clip_name} - MIDI"),
            members: (first..first + count).collect(),
        },
    );
    s.rack.unsorted_at = None;
    s.rack.filter = crate::rack::Filter::Group(0);
    s.selected_channel = first;
    s.rack.select_only(first);
    crate::rack::autosize(s);
    crate::patterns::select(s, patterns[0]);
    s.playlist.sel = (previous_clips..previous_clips + count).collect();
    s.piano.dirty = true;
    Ok(Some(count))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialog::Reply;

    fn fixture() -> (App, tempfile::TempDir, usize) {
        crate::transport::headless();
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("source.wav");
        let data: Vec<f32> = (0..144_000)
            .flat_map(|frame| {
                let time = f64::from(frame) / 48_000.0;
                let (pitch, gain) = match time {
                    t if (0.5..1.4).contains(&t) => (261.626, 0.23),
                    t if (1.5..2.4).contains(&t) => (329.628, 0.23),
                    _ => (0., 0.),
                };
                let phase = time * pitch * std::f64::consts::TAU;
                let value = (gain * (phase.sin() + 0.3 * (phase * 2.).sin())) as f32;
                [value, value]
            })
            .collect();
        os_engine::wav::write_f32_stereo(&mut fs::File::create(&wav).unwrap(), 48_000, &data)
            .unwrap();
        let mut app = App::new(None);
        app.plugins = crate::plugins::Plugins::builtins();
        *app.state.project = crate::app::test_project();
        app.state.project.ppq = 96;
        app.state.tempo = 120.0;
        let i = pl::add_audio_clip(&mut app.state, wav.to_str().unwrap(), 8, 384).unwrap();
        let clip = &mut pl::arr_mut(&mut app.state).clips[i];
        clip.window = Some((500.0, 2500.0));
        clip.length = 384;
        (app, dir, i)
    }

    #[test]
    fn workflow_extract_midi_menu_trim_import_and_history() {
        let (mut app, dir, i) = fixture();
        let before = app.state.project.clone();
        let source = Source::new(&app.state, i).unwrap();
        assert!(
            pl::clip_menu(&app.state, i, 0., 0.)
                .items
                .iter()
                .flat_map(|item| item.children.iter())
                .any(|item| item.cmd == pl::Cmd::ExtractMidi(i))
        );
        assert!(
            pl::track_menu(&app.state, 8, 0., 0.)
                .items
                .iter()
                .any(|item| item.cmd == pl::Cmd::ExtractMidi(i))
        );
        assert!(derived_rows(&app.state, 8).is_empty());
        assert_eq!(audition_mode(&app.state, 8), None);
        app.dialog_done(Then::ExtractMidiDownload(i), Reply::Button(Answer::No));
        assert!(app.midi_extraction.is_none());
        assert_eq!(app.state.project, before);
        let dry = dir.path().join("dry.wav");
        write_input(&source.dry_project(), &dry, &AtomicBool::new(false)).unwrap();
        let sound = os_engine::sample::load_shared(&dry).unwrap();
        assert_eq!(sound.frames(), 96_000);
        assert!(sound.left[2000..10_000].iter().any(|v| v.abs() > 0.05));

        let (_, receiver) = mpsc::channel();
        let job = Job {
            index: i,
            source,
            receiver,
            stop: Arc::new(AtomicBool::new(false)),
        };
        let parts = || {
            vec![
                Part {
                    name: "Piano".into(),
                    program: 0,
                    drums: false,
                    notes: vec![(0.5, 1.0, 64, 92), (2.5, 3.0, 60, 100)],
                },
                Part {
                    name: "Drums".into(),
                    program: 0,
                    drums: true,
                    notes: vec![(0.0, 0.25, 36, 100)],
                },
            ]
        };
        assert_eq!(import(&mut app, &job, parts()).unwrap(), Some(2));
        assert_eq!(derived_rows(&app.state, 8), vec![9, 10]);
        assert_eq!(audition_mode(&app.state, 8), Some(Audition::Both));
        pl::run(&mut app, pl::Cmd::StemMidiMode(8, Audition::Midi));
        assert!(!pl::track_on(&app.state, 8) && pl::track_on(&app.state, 9) && pl::track_on(&app.state, 10));
        assert_eq!(audition_mode(&app.state, 8), Some(Audition::Midi));
        pl::run(&mut app, pl::Cmd::StemMidiMode(8, Audition::Stem));
        assert!(pl::track_on(&app.state, 8) && !pl::track_on(&app.state, 9) && !pl::track_on(&app.state, 10));
        assert_eq!(audition_mode(&app.state, 8), Some(Audition::Stem));
        pl::run(&mut app, pl::Cmd::StemMidiMode(8, Audition::Both));
        assert!(pl::track_on(&app.state, 8) && pl::track_on(&app.state, 9) && pl::track_on(&app.state, 10));
        // Undo the 3 audition toggles so the history assertions below test the Extract MIDI step itself.
        for _ in 0..3 { crate::history::undo(&mut app.state); }
        assert_eq!(
            pl::clips(&app.state)[i],
            before.arrangement().unwrap().clips[i]
        );
        let added = &pl::clips(&app.state)[before.arrangement().unwrap().clips.len()..];
        assert_eq!(
            added
                .iter()
                .map(|c| (c.position, c.length, c.track))
                .collect::<Vec<_>>(),
            [(384, 384, 9), (384, 384, 10)]
        );
        let ClipSource::Pattern(n) = added[0].source else {
            panic!("expected MIDI pattern")
        };
        let [note] = app.state.project.pattern(n).unwrap().notes.as_slice() else {
            panic!("expected one note")
        };
        assert_eq!(
            (note.position, note.length, note.key, note.velocity),
            (96, 96, 64, 92)
        );
        let instrument =
            crate::project_plugins::wrapped_channel(app.state.project.channels.last().unwrap())
                .unwrap();
        let state: serde_json::Value = serde_json::from_slice(&instrument.state[8..]).unwrap();
        assert_eq!(state["params"]["bank"]["i32"], 128);
        let after = app.state.project.clone();
        assert_eq!(crate::history::undo(&mut app.state).as_deref(), Some(TITLE));
        assert_eq!(app.state.project.channels, before.channels);
        assert_eq!(app.state.project.arrangements, before.arrangements);
        assert_eq!(app.state.project.patterns, before.patterns);
        assert_eq!(crate::history::redo(&mut app.state).as_deref(), Some(TITLE));
        assert_eq!(app.state.project.channels, after.channels);
        assert_eq!(app.state.project.arrangements, after.arrangements);
        assert_eq!(app.state.project.patterns, after.patterns);
        let mut file = os_flp::project::create(&app.state.project).unwrap();
        os_flp::project::apply(&app.state.project, &mut file).unwrap();
        let reopened = os_flp::project::load(&file).unwrap();
        assert_eq!(reopened.pattern(n).unwrap().notes[0].position, 96);
        assert_eq!(
            reopened
                .arrangement()
                .unwrap()
                .clips
                .iter()
                .find(|c| c.source == ClipSource::Pattern(n))
                .unwrap()
                .position,
            384
        );
        pl::arr_mut(&mut app.state).clips[i].position += 12;
        assert!(import(&mut app, &job, parts()).is_err());
    }

    #[test]
    #[ignore = "downloads the verified optional Dettato runtime and weights into OPENSTUDIO_USER_DIR"]
    fn workflow_extract_midi_real_first_run_and_repeat() {
        assert!(
            std::env::var_os("OPENSTUDIO_USER_DIR").is_some(),
            "set a disposable test profile"
        );
        let (mut app, _dir, i) = fixture();
        let root = setup::root().unwrap();
        assert!(!setup::ready(&root), "use a clean test profile");
        pl::run(&mut app, pl::Cmd::ExtractMidi(i));
        assert!(
            matches!(&app.state.dialogs.last().unwrap().body, Body::Msg(m) if m.then == Then::ExtractMidiDownload(i))
        );
        assert!(!root.exists());
        app.state.dialogs.pop();
        app.dialog_done(Then::ExtractMidiDownload(i), Reply::Button(Answer::Yes));
        let mut download_progress = false;
        let wait = |app: &mut App, download_progress: &mut bool| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(600);
            let mut last = String::new();
            while app.midi_extraction.is_some() {
                assert!(std::time::Instant::now() < deadline, "Dettato timed out");
                tick(app);
                if let Some(Body::Msg(msg)) = app.state.dialogs.last().map(|modal| &modal.body) {
                    *download_progress |= msg.progress.is_some_and(|(done, _)| done > 0);
                    let label: String = msg.text.iter().map(|span| span.0.as_str()).collect();
                    if label != last {
                        eprintln!("{label}");
                        last = label;
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            assert!(
                app.state
                    .message
                    .as_deref()
                    .is_some_and(|msg| msg.starts_with("Extracted ")),
                "{} | {:?}",
                last,
                app.state.message
            );
        };
        wait(&mut app, &mut download_progress);
        assert!(download_progress);
        assert!(setup::ready(&root));
        let notes: Vec<_> = app
            .state
            .project
            .patterns
            .iter()
            .flat_map(|p| &p.notes)
            .map(|n| n.key)
            .collect();
        assert!(
            notes.iter().any(|&n| n == 60 || n == 64),
            "detected MIDI keys: {notes:?}"
        );
        let count = pl::clips(&app.state).len();
        pl::run(&mut app, pl::Cmd::ExtractMidi(i));
        assert!(
            matches!(&app.state.dialogs.last().unwrap().body, Body::Msg(m) if m.then == Then::ExtractMidiCancel)
        );
        let mut repeated_download = false;
        wait(&mut app, &mut repeated_download);
        assert!(!repeated_download);
        assert!(pl::clips(&app.state).len() > count);
    }
}
