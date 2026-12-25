// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Opt-in, private stem runtime. Downloads and inference never run on the UI/audio thread.
use crate::{
    app::{App, State},
    dialog::{spans, Answer, Body, Kind, Msg, Then, PERCENT},
    playlist as pl,
    stem_engine, stem_old_engine,
};
use os_model::{Channel, Clip, ClipSource, PlaylistTrack};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, String>;
#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
const REV: &str = "demucs-4.0.1-torch-2.2.2-intel-v1";
#[cfg(not(all(target_os = "macos", target_arch = "x86_64")))]
const REV: &str = "demucs-4.0.1-torch-2.5.1-v1";
pub(crate) const VISIBILITY: &str = "visible_playlist-stem-separation";
pub(crate) const DRUM_VISIBILITY: &str = "visible_playlist-drum-separation";
const DRUM_HOST: &str = "https://github.com/openmirlab/mdxnet-infer/releases/download/weights-drumsep-v1";
const DRUM_STEMS: [&str; 6] = ["kick", "snare", "hihat", "toms", "ride", "crash"];
const DRUM_LABELS: [&str; 6] = ["Kick", "Snare", "Hi-hat", "Toms", "Ride", "Crash"];
const MODEL_HOST: &str = "https://dl.fbaipublicfiles.com/demucs/hybrid_transformer";
const FOUR_STEM_MIRROR: &str = "https://huggingface.co/teamup-tech/Demucs-weights/resolve/e12e76af128e0935a0ad1734cb97974e5d27663d/hybrid_transformer";
const STEMS: [&str; 6] = ["vocals", "drums", "bass", "other", "guitar", "piano"];
pub(crate) const LABELS: [&str; 6] = ["Vocals", "Drums", "Bass", "Instruments", "Guitar", "Piano"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Model {
    #[default]
    Four,
    Six,
    Drums,
    FullMixDrums,
}

impl Model {
    pub(crate) fn mask(self) -> u8 {
        if self == Self::Four { 0b1111 } else { 0b111111 }
    }

    pub(crate) fn drums(self) -> bool {
        matches!(self, Self::Drums | Self::FullMixDrums)
    }

    pub(crate) fn labels(self) -> &'static [&'static str; 6] {
        if self.drums() { &DRUM_LABELS } else { &LABELS }
    }

    fn stems(self) -> &'static [&'static str; 6] {
        if self.drums() { &DRUM_STEMS } else { &STEMS }
    }

    fn required(self) -> &'static [Self] {
        match self {
            Self::Four => &[Self::Four],
            Self::Six => &[Self::Six],
            Self::Drums => &[Self::Drums],
            Self::FullMixDrums => &[Self::Four, Self::Drums],
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Four => "4-stem model (84 MB)",
            Self::Six => "6-stem model (55 MB)",
            Self::Drums | Self::FullMixDrums => "DrumSep model (438 MB)",
        }
    }

    fn asset(self) -> (&'static str, &'static str) {
        match self {
            Self::Drums | Self::FullMixDrums => ("aufr33-jarredou_DrumSep_model_mdx23c_ep_141_sdr_10.8059.ckpt", "d2a4aa53eb584d21eead358a4e66d1882ad182911be018f052b5da73be9096d0"),
            Self::Four => ("955717e8-8726e21a.th", "8726e21a993978c7ba086d3872e7608d7d5bfca646ca4aca459ffda844faa8b4"),
            Self::Six => ("5c90dfd2-34c22ccb.th", "34c22ccb381c6f9fdbf324f04e1e2fe21aaaf293f5ded163a162697ff9a02ddd"),
        }
    }

    fn argument(self) -> &'static str {
        match self {
            Self::Four => "4",
            Self::Six => "6",
            Self::Drums => "drums",
            Self::FullMixDrums => "mix-drums",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SourceAction {
    #[default]
    MuteClip,
    MuteTrack,
    Keep,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    pub model: Model,
    pub selected: u8,
    pub source: SourceAction,
    pub grouped: bool,
    pub route: bool,
    pub limit_cpu: bool,
    pub safe: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            model: Model::Four,
            selected: Model::Four.mask(),
            source: SourceAction::MuteClip,
            grouped: false,
            route: false,
            limit_cpu: false,
            safe: false,
        }
    }
}

impl Options {
    fn valid(self) -> bool {
        self.selected != 0 && self.selected & !self.model.mask() == 0
    }

    fn count(self) -> usize {
        self.selected.count_ones() as usize
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Choice {
    Model(Model),
    Stem(usize),
    All,
    Source(SourceAction),
    Group,
    Route,
    LimitCpu,
    Safe,
}

impl Choice {
    pub(crate) fn apply(self, options: &mut Options) {
        match self {
            Self::Model(model) if model != options.model => {
                let all = options.model.drums() != model.drums()
                    || options.selected == options.model.mask();
                options.model = model;
                options.selected = if all { model.mask() } else { options.selected & model.mask() };
            }
            Self::Model(_) => {}
            Self::Stem(index) if index < options.model.mask().count_ones() as usize => options.selected ^= 1 << index,
            Self::Stem(_) => {}
            Self::All => options.selected = if options.selected == options.model.mask() { 0 } else { options.model.mask() },
            Self::Source(source) => options.source = source,
            Self::Group => options.grouped = !options.grouped,
            Self::Route => options.route = !options.route,
            Self::LimitCpu => options.limit_cpu = !options.limit_cpu,
            Self::Safe => options.safe = !options.safe,
        }
    }
}

fn indices(selected: u8) -> impl Iterator<Item = usize> {
    (0..STEMS.len()).filter(move |n| selected & (1 << n) != 0)
}
fn names(options: Options) -> String {
    indices(options.selected).map(|n| options.model.labels()[n]).collect::<Vec<_>>().join(", ")
}

const RUNNER: &str = include_str!("stem_worker.py");

pub struct Job {
    rx: mpsc::Receiver<Event>,
    cancel: Arc<AtomicBool>,
    clip: usize,
    original: Clip,
    channel: Channel,
    started: Instant,
    phase: String,
    /// How far the phase is, for a bar; `None` if only its words tell.
    bar: Option<(u64, u64)>,
    shown: (String, Option<(u64, u64)>),
    options: Options,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
enum Event {
    Phase(String),
    At(stem_engine::Progress),
    Done(Result<tempfile::TempDir>),
}
fn root() -> Result<PathBuf> {
    Ok(os_paths::user_dir()
        .ok_or("No user data folder")?
        .join("Stem separation")
        .join(REV))
}
pub(crate) fn python(root: &Path) -> PathBuf {
    root.join(if cfg!(windows) {
        "environment/Scripts/python.exe"
    } else {
        "environment/bin/python"
    })
}
fn runtime_ready(root: &Path) -> bool {
    python(root).is_file()
        && fs::read_to_string(root.join("ready.txt")).is_ok_and(|s| s == REV)
}
fn model_path(root: &Path, model: Model) -> PathBuf {
    root.join("models").join(model.asset().0)
}

fn ready(root: &Path, model: Model) -> bool {
    runtime_ready(root) && model.required().iter().all(|&m| model_path(root, m).is_file())
}

fn download_prompt(root: &Path, model: Model) -> String {
    let mut missing = Vec::new();
    if !runtime_ready(root) {
        missing.push("local separation engine (allow several GB of free space)");
    }
    for &m in model.required() {
        if !model_path(root, m).is_file() {
            missing.push(m.description());
        }
    }
    let mut text = format!("Download the {}? Your audio stays on this computer.", missing.join(" and the "));
    if model.drums() && !model_path(root, Model::Drums).is_file() {
        text.push_str("\n\nDrumSep by aufr33 and jarredou is a third-party model. Commercial use terms are unconfirmed.");
    }
    text
}

fn source(s: &State, i: usize) -> Result<(Clip, Channel)> {
    let c = pl::clips(s)
        .get(i)
        .ok_or("The sample is no longer in the playlist")?.clone();
    if pl::source_kind(s, c.source) != pl::PickKind::Audio {
        return Err("Choose an audio clip".into());
    }
    let ClipSource::Channel(n) = c.source else {
        return Err("Choose an audio clip".into());
    };
    let ch = s
        .project
        .channels
        .iter()
        .find(|ch| ch.index == n)
        .ok_or("Sample channel not found")?
        .clone();
    let path = ch.sample_path.as_deref().ok_or("This clip has no sample")?;
    if !Path::new(&crate::plugins::resolve_sample(path)).is_file() {
        return Err("The sample file is missing. Locate it before separating stems.".into());
    }
    Ok((c, ch))
}
pub(crate) fn empty_rows(s: &State, after: u16, count: usize) -> Vec<u16> { (after.saturating_add(1)..pl::TRACKS)
        .chain(0..=after.min(pl::TRACKS - 1))
        .filter(|&r| {
            !pl::clips(s).iter().any(|c| c.track == r)
                && pl::track_info(s, r).is_none_or(|t| {
                    t.enabled
                        && !t.locked
                        && !t.grouped
                        && !t.collapsed
                        && t.comp.is_none()
                        && t.name.is_none()
                })
                && !s.playlist.sampler_rows.values().any(|&v| v == r)
                && !s.project.instrument_lanes.iter().any(|l| l.2 == r)
        })
        .take(count)
        .collect()
}

struct Placement {
    rows: Vec<u16>,
    insert_rows: bool,
    routes: Vec<(u16, bool)>,
}
impl Placement {
    fn new(s: &State, source: u16, options: Options) -> Result<Self> {
        let count = options.count();
        let mut insert_rows = false;
        let blank = |r| {
            pl::track_info(s, r).is_none_or(|t| t == &PlaylistTrack::new(u32::from(r) + 1))
                && !pl::clips(s).iter().any(|clip| clip.track == r)
                && !s.playlist.sampler_rows.values().any(|&row| row == r)
                && !s.project.instrument_lanes.iter().any(|lane| lane.2 == r)
                && !s.project.arrangement().is_some_and(|arr| arr.attached_order.contains(&r))
        };
        let rows: Vec<u16> = if options.grouped {
            let at = (source + 1..pl::TRACKS)
                .find(|&r| !pl::track_info(s, r).is_some_and(|t| t.grouped))
                .unwrap_or(pl::TRACKS);
            let end = at + count as u16;
            if end > pl::TRACKS {
                return Err("There is no room below the source group for all selected stems.".into());
            }
            let rows = at..end;
            insert_rows = !rows.clone().all(blank)
                || pl::track_info(s, end).is_some_and(|t| t.grouped);
            if insert_rows && !(pl::TRACKS - count as u16..pl::TRACKS).all(blank) {
                return Err("Free up Playlist tracks at the bottom, or turn off Group Playlist tracks.".into());
            }
            rows.collect()
        } else {
            empty_rows(s, source, pl::TRACKS as usize)
                .into_iter()
                .filter(|&r| pl::track_info(s, r).is_none_or(|t| {
                    !t.folder && t.frozen.is_none() && t.attached_mixer.is_none()
                        && t.mode == os_model::PlaylistTrackMode::Legacy
                }))
                .take(count).collect()
        };
        if rows.len() != count {
            return Err(format!("{count} empty Playlist tracks are needed for the selected stems."));
        }

        let mut routes = Vec::new();
        if options.route {
            let last = crate::mixer::inserts(s);
            routes = (1..=last).filter(|&n| crate::sample_route::unused(s, n)).map(|n| (n, false))
                .chain((last + 1..=os_model::target::MAX_MIXER_INSERT).map(|n| (n, true)))
                .take(count).collect();
            if routes.len() != count {
                return Err("There are too few unused Mixer inserts. Free up inserts or turn off Mixer assignment.".into());
            }
        }
        Ok(Self { rows, insert_rows, routes })
    }
}

fn error(app: &mut App, text: &str) {
    app.tell(Kind::Error, "Stem separation", spans(&[text]));
    app.invalidate();
}
/// The model that separates inside AQUILA, or `None` if only the Python engine can.
fn network(model: Model) -> Option<stem_engine::Model> {
    match model {
        Model::Four => Some(stem_engine::Model::Four),
        Model::Six => Some(stem_engine::Model::Six),
        Model::Drums | Model::FullMixDrums => None,
    }
}
/// Whether separating needs no download.
fn installed(root: &Path, model: Model) -> bool {
    network(model).map_or_else(|| ready(root, model), |model| model.installed())
}
fn separate(
    root: &Path,
    input: &Path,
    allow_install: bool,
    stop: &AtomicBool,
    tx: &mpsc::Sender<Event>,
    options: Options,
) -> Result<tempfile::TempDir> {
    let Some(model) = network(options.model) else {
        return work(root, input, allow_install, stop, tx, options);
    };
    let stems: Vec<_> = indices(options.selected).map(|n| STEMS[n]).collect();
    let threads = if options.safe { 1 } else if options.limit_cpu { 2 } else { 4 };
    let out = stem_engine::separate(input, model, &stems, threads, allow_install, stop, |p| {
        let _ = tx.send(Event::At(p));
    })?;
    stem_old_engine::look(root);
    Ok(out)
}
pub fn request(app: &mut App, i: usize) {
    if app.stem_job.is_some() {
        return;
    }
    if let Err(e) = source(&app.state, i) {
        return error(app, &e);
    }
    choose(app, i, Options::default());
}
fn choose(app: &mut App, i: usize, options: Options) {
    app.show_msg(
        Msg::new(
            Kind::Question,
            "Stem separation",
            spans(&[
                "Choose a model and the stems you want to keep.",
            ]),
            &[Answer::Ok, Answer::Cancel],
            Then::StemChoose(i, options),
        )
        .labelled(&["Separate", "Cancel"]),
    );
    app.invalidate();
}
pub fn selected(app: &mut App, i: usize, options: Options) {
    if !options.valid() {
        return choose(app, i, options);
    }
    let (clip, _) = match source(&app.state, i) {
        Ok(v) => v,
        Err(e) => return error(app, &e),
    };
    if let Err(e) = Placement::new(&app.state, clip.track, options) {
        return error(app, &e);
    }
    let r = match root() {
        Ok(r) => r,
        Err(e) => return error(app, &e),
    };
    if installed(&r, options.model) {
        start(app, i, false, options);
    } else if let Some(model) = network(options.model) {
        let text = format!("Download the separation model ({} MB)?", model.megabytes());
        app.show_msg(Msg::new(Kind::Question, "Stem separation", spans(&[&text]), &[Answer::Yes, Answer::No], Then::StemDownload(i, options)));
        app.invalidate();
    } else if let Err(e) = uv_asset() {
        error(app, &e);
    } else {
        let text = download_prompt(&r, options.model);
        app.show_msg(Msg::new(
            Kind::Question, "Download stem separation?", spans(&[&text]),
            &[Answer::Yes, Answer::No], Then::StemDownload(i, options),
        ));
        app.invalidate();
    }
}
pub fn start(app: &mut App, i: usize, install: bool, options: Options) {
    if app.stem_job.is_some() {
        return;
    }
    if !options.valid() {
        return choose(app, i, options);
    }
    let (clip, channel) = match source(&app.state, i) {
        Ok(v) => v,
        Err(e) => return error(app, &e),
    };
    let r = match root() {
        Ok(v) => v,
        Err(e) => return error(app, &e),
    };
    let input = PathBuf::from(crate::plugins::resolve_sample(
        channel.sample_path.as_deref().unwrap(),
    ));
    let cancel = Arc::new(AtomicBool::new(false));
    let stop = cancel.clone();
    let (tx, rx) = mpsc::channel();
    app.stem_job = Some(Job {
        rx,
        cancel,
        clip: i,
        original: clip,
        channel,
        started: Instant::now(),
        phase: "Preparing stem separation...".into(),
        bar: network(options.model).map(|_| (0, PERCENT)),
        shown: Default::default(),
        options,
    });
    app.show_msg(Msg::new(
        Kind::Info,
        "Stem separation",
        spans(&["Preparing stem separation..."]),
        &[Answer::Cancel],
        Then::StemCancel,
    ));
    show(app);
    std::thread::spawn(move || {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            separate(&r, &input, install, &stop, &tx, options)
        }))
        .unwrap_or_else(|_| {
            Err("The separation worker stopped unexpectedly. Please try again.".into())
        });
        let _ = tx.send(Event::Done(result));
    });
    app.invalidate();
}
pub fn cancel(app: &mut App) {
    if let Some(job) = &app.stem_job {
        job.cancel.store(true, Ordering::Relaxed);
        // Keep the project protected until the child has stopped; no late import into another project.
        app.show_msg(Msg::new(
            Kind::Info,
            "Stem separation",
            spans(&["Stopping stem separation..."]),
            &[],
            Then::StemCancel,
        ));
    }
    app.invalidate();
}
pub fn tick(app: &mut App) {
    let Some(job) = &mut app.stem_job else { return };
    let mut done = None;
    loop {
        match job.rx.try_recv() {
            Ok(Event::Phase(s)) => (job.phase, job.bar) = (s, None),
            Ok(Event::At(progress)) => {
                let (phase, bar) = progress.told();
                (job.phase, job.bar) = (phase.into(), Some(bar));
            }
            Ok(Event::Done(r)) => {
                done = Some(r);
                break;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                done = Some(Err("The stem worker disconnected".into()));
                break;
            }
            Err(mpsc::TryRecvError::Empty) => break,
        }
    }
    if let Some(result) = done {
        let job = app.stem_job.take().unwrap();
        app.state
            .dialogs
            .retain(|m| !matches!(&m.body,Body::Msg(msg) if msg.then==Then::StemCancel));
        if job.cancel.load(Ordering::Relaxed) {
            app.state.message =
                Some("Stem separation cancelled; the original sample is unchanged".into());
        } else {
            match result.and_then(|out| {
                io(crate::job_scratch::unmark(&out))?;
                import(&mut app.state, job.clip, job.original.clone(), &job.channel, out.path(), job.options)?;
                let _ = out.keep();
                Ok(())
            }) {
            Ok(())=>{
                app.state.message=Some(format!("Stems ready: {}.", names(job.options)));
                stem_old_engine::offer(app);
            }
            Err(e) if network(job.options.model).is_some()=>error(app,&format!("{e}\n\nYour original sample is unchanged.")),
            Err(e)=>error(app,&format!("{e}\n\nYour original sample is unchanged. Choose Stem separation again to retry. Details are in the Stem separation folder's setup.log.")),
        }
        }
        app.modal_changed();
        return;
    }
    show(app);
}
/// Brings the box that waits for the job up to date.
fn show(app: &mut App) {
    let Some(job) = &mut app.stem_job else { return };
    let elapsed = job.started.elapsed().as_secs();
    let now = if job.cancel.load(Ordering::Relaxed) {
        ("Stopping stem separation...".into(), None)
    } else if job.bar.is_some() {
        (job.phase.clone(), job.bar)
    } else {
        (format!("{}\n{}:{:02}", job.phase, elapsed / 60, elapsed % 60), None)
    };
    if job.shown != now {
        job.shown.clone_from(&now);
        // Its own box, wherever it is: another question may stand over it.
        for modal in &mut app.state.dialogs {
            if let Body::Msg(m) = &mut modal.body && m.then == Then::StemCancel {
                m.text = spans(&[&now.0]);
                m.progress = now.1;
            }
        }
        app.invalidate();
    }
}
fn import(
    s: &mut State,
    i: usize,
    original: Clip,
    channel: &Channel,
    out: &Path,
    options: Options,
) -> Result<()> {
    if pl::clips(s).get(i) != Some(&original)
        || s.project.channels.iter().find(|c| c.index == channel.index) != Some(channel)
    {
        return Err("The source clip changed during separation. Start the separation again from the updated clip.".into());
    }
    if !options.valid() {
        return Err("Choose at least one stem".into());
    }
    let count = options.count();
    let placement = Placement::new(s, original.track, options)?;
    let next = s
        .project
        .channels
        .iter()
        .map(|c| c.index)
        .max()
        .unwrap_or(0)
        .checked_add(1)
        .ok_or("No free audio channels")?;
    if next.checked_add((count - 1) as u16).is_none() {
        return Err("No free audio channels".into());
    }
    for n in indices(options.selected) {
        let stem = options.model.stems()[n];
        if !out.join(format!("{stem}.wav")).is_file() {
            return Err("The separator did not produce all selected stems".into());
        }
    }
    let first = s.project.channels.len();
    use crate::history::{Snap, Tail};
    let tail = Snap::Tail(Box::new(Tail::now(s, first)));
    let extra = if options.route {
        Snap::Several(vec![tail, Snap::MixerState(Box::new(crate::mixer_presets::Snapshot::now(s)))])
    } else {
        tail
    };
    pl::snapshot_with(s, "Stem separation", extra);
    if placement.insert_rows {
        for &row in &placement.rows {
            pl::insert_track(s, row);
        }
    }
    match options.source {
        SourceAction::MuteClip => pl::arr_mut(s).clips[i].muted = true,
        SourceAction::MuteTrack => {
            if let Some(track) = pl::arr_mut(s).tracks.get_mut(usize::from(original.track)) {
                track.enabled = false;
            }
        }
        SourceAction::Keep => {}
    }
    for (offset, (n, row)) in indices(options.selected).zip(placement.rows).enumerate() {
        let mut ch = channel.clone();
        ch.index = next + offset as u16;
        ch.kind = os_model::ChannelKind::AudioClip;
        ch.plugin = None;
        ch.plugin_state = None;
        ch.name = Some(format!(
            "{} - {}",
            channel.name.as_deref().unwrap_or("Sample"),
            options.model.labels()[n]
        ));
        ch.sample_path = Some(
            out.join(format!("{}.wav", options.model.stems()[n]))
                .to_string_lossy()
                .into_owned(),
        );
        let mut c = original.clone();
        c.source = ClipSource::Channel(ch.index);
        c.track = row;
        c.muted = false;
        let arr = pl::arr_mut(s);
        let number = u32::from(row) + 1;
        if let Some(t) = arr.tracks.iter_mut().find(|t| t.number == number) {
            t.name = ch.name.clone();
            t.color = ch.color;
            t.grouped = options.grouped;
        } else {
            let mut t = PlaylistTrack::new(number);
            t.name = ch.name.clone();
            t.color = ch.color;
            t.grouped = options.grouped;
            arr.tracks.push(t);
        }
        arr.clips.push(c);
        let name = ch.name.clone();
        s.project.channels.push(ch);
        if let Some(&route) = placement.routes.get(offset) {
            crate::sample_route::assign(s, first + offset, route, name);
        }
    }
    if let Some(row) = pl::clips(s).last().map(|clip| clip.track) {
        pl::reveal_track(s, row);
    }
    s.playlist.sel = (pl::clips(s).len() - count..pl::clips(s).len()).collect();
    s.piano.dirty = true;
    Ok(())
}
pub(crate) fn check(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::Relaxed) {
        Err("Cancelled".into())
    } else {
        Ok(())
    }
}
fn phase(tx: &mpsc::Sender<Event>, s: &str) {
    let _ = tx.send(Event::Phase(s.into()));
}
fn io<T>(r: std::io::Result<T>) -> Result<T> {
    r.map_err(|e| e.to_string())
}
pub(crate) fn command(exe: &Path, root: &Path) -> Command {
    let mut c = Command::new(exe);
    c.current_dir(root)
        .env("UV_PYTHON_INSTALL_DIR", root.join("python"))
        .env("UV_NO_CACHE", "1")
        .env("UV_PYTHON_PREFERENCE", "only-managed")
        .env("UV_NO_CONFIG", "1")
        .env("PYTHONNOUSERSITE", "1")
        .env_remove("PYTHONPATH")
        .env_remove("PYTHONHOME")
        .env("TORCH_HOME", root.join("torch"))
        .env("OMP_NUM_THREADS", "4");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    c
}
pub(crate) fn run(c: Command, root: &Path, stop: &AtomicBool) -> Result<()> {
    run_worker(c, root, stop, None)
}

fn run_worker(mut c: Command, root: &Path, stop: &AtomicBool, progress: Option<mpsc::Sender<Event>>) -> Result<()> {
    check(stop)?;
    use std::io::{Read, Write};
    const LOG_LIMIT: u64 = 2 * 1024 * 1024;
    let path = root.join("setup.log");
    if fs::metadata(&path).is_ok_and(|m| m.len() >= LOG_LIMIT / 2) {
        // Keep one bounded previous log. Discard an oversized log from an older build.
        let old = root.join("setup.previous.log");
        let _ = fs::remove_file(&old);
        if fs::metadata(&path).is_ok_and(|m| m.len() <= LOG_LIMIT) {
            io(fs::rename(&path, old))?;
        } else {
            io(fs::remove_file(&path))?;
        }
    }
    let log = io(fs::OpenOptions::new().create(true).append(true).open(path))?;
    let remaining = LOG_LIMIT.saturating_sub(io(log.metadata())?.len());
    let (reader, writer) = io(std::io::pipe())?;
    c.stdout(Stdio::from(io(writer.try_clone())?))
        .stderr(Stdio::from(writer))
        .stdin(Stdio::null());
    if progress.is_some() {
        c.stdout(Stdio::piped());
    }
    let mut child = io(c.spawn())?;
    drop(c); // Close the parent's pipe writers before draining the child.
    // Only the drum worker emits percentages on stdout. Keep errors in setup.log.
    let monitor = child.stdout.take().zip(progress).map(|(stream, tx)| std::thread::spawn(move || {
        use std::io::BufRead;
        for line in std::io::BufReader::new(stream).lines().map_while(|line| line.ok()) {
            if let Some(percent) = line.strip_prefix("drum-percent ").and_then(|n| n.parse::<u8>().ok()) {
                phase(&tx, &format!("Separating drum parts… {}%", percent.min(100)));
            }
        }
    }));
    let output = std::thread::spawn(move || {
        let mut reader = reader.take(remaining);
        let mut log = std::io::BufWriter::new(log);
        let _ = std::io::copy(&mut reader, &mut log);
        let _ = log.flush();
        let _ = std::io::copy(&mut reader.into_inner(), &mut std::io::sink());
    });
    #[cfg(windows)]
    let _guard = ProcessGroup::attach(&child);
    loop {
        if check(stop).is_err() {
            #[cfg(windows)]
            {
                let mut kill = command(Path::new("taskkill.exe"), root);
                let _ = kill
                    .args(["/PID", &child.id().to_string(), "/T", "/F"])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
            #[cfg(unix)]
            {
                let _ = Command::new("kill")
                    .args(["-TERM", "--", &format!("-{}", child.id())])
                    .status();
            }
            let _ = child.kill();
            let _ = child.wait();
            if let Some(thread) = monitor { let _ = thread.join(); }
            let _ = output.join();
            return Err("Cancelled".into());
        }
        if let Some(status) = io(child.try_wait())? {
            if let Some(thread) = monitor { let _ = thread.join(); }
            let _ = output.join();
            return if status.success() {
                Ok(())
            } else {
                Err("The engine could not finish this step. Check setup.log for details.".into())
            };
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
pub(crate) fn uv_asset() -> Result<(&'static str, &'static str)> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Ok((
            "uv-x86_64-pc-windows-msvc.zip",
            "515dc53d7553f1357d0abc1f70acd921fbb9e30230b1d9a08737236daa6ee920",
        )),
        ("linux", "x86_64") => Ok((
            "uv-x86_64-unknown-linux-gnu.tar.gz",
            "2cf10babba653310606f8b49876cfb679928669e7ddaa1fb41fb00ce73e64f66",
        )),
        ("macos", "aarch64") => Ok((
            "uv-aarch64-apple-darwin.tar.gz",
            "dc098ff224d78ed418e121fd374f655949d2c7031a70f6f6604eaf016a130433",
        )),

        ("macos", "x86_64") => Ok((
            "uv-x86_64-apple-darwin.tar.gz",
            "58b1d4a25aa8ff99147c2550b33dcf730207fe7e0f9a0d5d36a1bbf36b845aca",
        )),
        _ => Err("Stem separation is not yet available for this system".into()),
    }
}
fn download(
    url: &str,
    dest: &Path,
    expected: &str,
    stop: &AtomicBool,
    tx: &mpsc::Sender<Event>,
    label: &str,
) -> Result<()> {
    download_asset(url, dest, expected, stop, |count, total| {
        phase(
            tx,
            &format!(
                "{label}: {} MB{}",
                count / 1_000_000,
                total.map(|t| format!(" / {} MB", t.div_ceil(1_000_000))).unwrap_or_default()
            ),
        );
    })
}

pub(crate) fn download_asset(
    url: &str,
    dest: &Path,
    expected: &str,
    stop: &AtomicBool,
    progress: impl Fn(u64, Option<u64>),
) -> Result<()> {
    check(stop)?;
    let response = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(30))
        .timeout_read(Duration::from_secs(30))
        .build()
        .get(url)
        .call()
        .map_err(|e| format!("Download failed: {e}"))?;
    let total = response
        .header("Content-Length")
        .and_then(|n| n.parse::<u64>().ok());
    let mut r = response.into_reader();
    let part = dest.with_extension("download");
    let mut out = io(fs::File::create(&part))?;
    let mut hash = Sha256::new();
    let mut buf = [0u8; 65536];
    let mut count = 0u64;
    let mut last = Instant::now();
    progress(0, total);
    loop {
        check(stop)?;
        let n = io(r.read(&mut buf))?;
        if n == 0 {
            break;
        }
        count += n as u64;
        if count > 512 * 1024 * 1024 {
            return Err("Download exceeded the expected size".into());
        }
        io(out.write_all(&buf[..n]))?;
        hash.update(&buf[..n]);
        if last.elapsed() > Duration::from_millis(250) {
            progress(count, total);
            last = Instant::now();
        }
    }
    let actual = format!("{:x}", hash.finalize());
    if actual != expected {
        return Err("Download verification failed. Please try again.".into());
    }
    io(out.sync_all())?;
    drop(out);
    if dest.exists() {
        io(fs::remove_file(dest))?;
    }
    io(fs::rename(part, dest))?;
    progress(count, Some(count));
    Ok(())
}
pub(crate) fn bootstrap_python(
    root: &Path,
    (asset, hash): (&str, &str),
    stop: &AtomicBool,
    progress: impl Fn(&str, Option<(u64, u64)>),
) -> Result<PathBuf> {
    let archive = root.join(asset);
    let uv = root.join(if cfg!(windows) { "uv.exe" } else { "uv" });
    progress("Downloading the setup tool...", None);
    // Re-verify the bootstrap archive on each repair; never execute an unchecked download.
    download_asset(
        &format!("https://github.com/astral-sh/uv/releases/download/0.9.5/{asset}"),
        &archive,
        hash,
        stop,
        |done, total| progress("Downloading the setup tool...", total.map(|total| (done, total))),
    )?;
    if cfg!(windows) {
        let mut z =
            zip::ZipArchive::new(io(fs::File::open(&archive))?).map_err(|e| e.to_string())?;
        let mut member = z.by_name("uv.exe").map_err(|e| e.to_string())?;
        io(std::io::copy(&mut member, &mut io(fs::File::create(&uv))?))?;
    } else {
        let member = format!("{}/uv", asset.trim_end_matches(".tar.gz"));
        let mut c = command(Path::new("tar"), root);
        c.arg("-xzf")
            .arg(&archive)
            .arg("--strip-components=1")
            .arg(&member);
        run(c, root, stop)?;
    }
    let _ = fs::remove_file(&archive);
    progress("Downloading the private Python runtime...", None);
    let mut c = command(&uv, root);
    let python_version = if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        "cpython-3.11.14-macos-x86_64-none"
    } else {
        "3.11.14"
    };
    c.args(["python", "install", python_version, "--no-bin"]);
    run(c, root, stop)?;
    if !python(root).is_file() {
        let mut c = command(&uv, root);
        c.args(["venv", "--python", python_version])
            .arg(root.join("environment"));
        run(c, root, stop)?;
    }
    Ok(uv)
}

fn install(root: &Path, stop: &AtomicBool, tx: &mpsc::Sender<Event>) -> Result<()> {
    let (torch, torchaudio) = if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        ("torch==2.2.2", "torchaudio==2.2.2")
    } else {
        ("torch==2.5.1", "torchaudio==2.5.1")
    };
    let uv = bootstrap_python(root, uv_asset()?, stop, |label, progress| {
        if let Some((done, total)) = progress {
            phase(tx, &format!("{label} {} / {} MB", done / 1048576, total / 1048576));
        } else {
            phase(tx, label);
        }
    })?;
    phase(
        tx,
        "Downloading and installing the audio engine (this can take several minutes)...",
    );
    let mut c = command(&uv, root);
    c.args(["pip", "install", "--python"])
        .arg(python(root))
        .arg("--constraint")
        .arg("constraints.txt")
        .args([
            "--index-url",
            "https://pypi.org/simple",
            torch,
            torchaudio,
        ]);
    if !cfg!(target_os = "macos") {
        c.args(["--torch-backend", "cpu"]);
    }
    run(c, root, stop)?;
    let mut c = command(&uv, root);
    c.args(["pip", "install", "--python"])
        .arg(python(root))
        .arg("--constraint")
        .arg("constraints.txt")
        .args([
            "--index-url",
            "https://pypi.org/simple",
            "demucs==4.0.1",
            "numpy==1.26.4",
            "soundfile==0.13.1",
            torch,
            torchaudio,
        ]);
    run(c, root, stop)?;
    Ok(())
}
fn install_model(root: &Path, model: Model, stop: &AtomicBool, tx: &mpsc::Sender<Event>) -> Result<()> {
    io(fs::create_dir_all(root.join("models")))?;
    let (file, hash) = model.asset();
    let dest = model_path(root, model);
    let host = if model.drums() { DRUM_HOST } else { MODEL_HOST };
    phase(tx, &format!("Downloading the {}...", model.description()));
    download(
        &format!("{host}/{file}"),
        &dest,
        hash,
        stop,
        tx,
        "Downloading AI model",
    )
    .or_else(|primary_error| {
        check(stop)?;
        phase(tx, "Trying the backup AI model download...");
        match download(
            &format!("{}/{file}", match model {
                Model::Drums | Model::FullMixDrums => "https://huggingface.co/Sucial/MSST-WebUI/resolve/90b617b15bd0dc0b784f3d361faca1b51173fe44/All_Models/multi_stem_models",
                Model::Four => FOUR_STEM_MIRROR,
                Model::Six => "https://huggingface.co/musicfy/uvr/resolve/4e789dd9ef80491c0ef451c535df44abb1f4c8a1",
            }),
            &dest,
            hash,
            stop,
            tx,
            "Downloading AI model from backup",
        ) {
            Ok(()) => Ok(()),
            Err(backup_error) => {
                check(stop)?;
                Err(format!(
                    "Both AI model download servers failed.\nPrimary: {primary_error}\nBackup: {backup_error}"
                ))
            }
        }
    })
}
fn prepare(
    root: &Path,
    model: Model,
    allow_install: bool,
    stop: &AtomicBool,
    tx: &mpsc::Sender<Event>,
) -> Result<fs::File> {
    io(fs::create_dir_all(root))?;
    let lock = io(fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join("runtime.lock")))?;
    lock.try_lock().map_err(|_| {
        "Stem separation is already running in another AQUILA window".to_string()
    })?;
    io(fs::write(root.join("separate.py"), RUNNER))?;
    io(fs::write(
        root.join("constraints.txt"),
        include_str!("stem_constraints.txt"),
    ))?;
    if model.drums() {
        io(fs::write(root.join("drumsep.py"), include_str!("drumsep.py")))?;
    }
    for &asset in model.required() {
        let weights = model_path(root, asset);
        if !weights.is_file() { continue; }
        check(stop)?;
        let mut file = io(fs::File::open(&weights))?;
        let mut digest = Sha256::new();
        io(std::io::copy(&mut file, &mut digest))?;
        check(stop)?;
        if format!("{:x}", digest.finalize()) != asset.asset().1 {
            drop(file);
            io(fs::remove_file(&weights))?;
        }
    }
    if !ready(root, model) {
        if !allow_install {
            return Err("Choose Stem separation again to download or repair the selected model.".into());
        }
        let setup_engine = !runtime_ready(root);
        if setup_engine {
            install(root, stop, tx)?;
        }
        for &asset in model.required() {
            if model_path(root, asset).is_file() { continue; }
            if let Err(error) = install_model(root, asset, stop, tx) {
                let _ = fs::remove_file(model_path(root, asset).with_extension("download"));
                return Err(error);
            }
        }
        phase(tx, "Checking the separation engine...");
        let mut c = command(&python(root), root);
        c.arg(root.join("separate.py")).args([model.argument(), "--check"]);
        run(c, root, stop)?;
        check(stop)?;
        if setup_engine {
            io(fs::write(root.join("ready.txt"), REV))?;
        }
    }
    Ok(lock)
}

#[derive(Clone, Debug)]
pub(crate) struct DetectionInput {
    pub(crate) path: String,
    pub(crate) start_ms: f64,
    pub(crate) end_ms: f64,
}

pub(crate) fn detection_ready() -> bool {
    root().is_ok_and(|root| ready(&root, Model::Six))
}

pub(crate) fn detect(
    inputs: &[DetectionInput],
    allow_install: bool,
    stop: &AtomicBool,
    progress: impl FnMut(String) + Send,
) -> Result<Vec<String>> {
    let (tx, rx) = mpsc::channel();
    std::thread::scope(|scope| {
        let handle = scope.spawn(move || {
            let mut progress = progress;
            while let Ok(event) = rx.recv() {
                if let Event::Phase(message) = event {
                    progress(message);
                }
            }
        });
        let result = root().and_then(|root| detect_at(&root, inputs, allow_install, stop, &tx));
        drop(tx);
        let _ = handle.join();
        result
    })
}

fn detect_at(
    root: &Path,
    inputs: &[DetectionInput],
    allow_install: bool,
    stop: &AtomicBool,
    tx: &mpsc::Sender<Event>,
) -> Result<Vec<String>> {
    let _lock = prepare(root, Model::Six, allow_install, stop, tx)?;
    let dir = io(tempfile::Builder::new().prefix("mix-prep-").tempdir_in(root))?;
    let mut manifest = Vec::<Vec<PathBuf>>::with_capacity(inputs.len());
    for (i, input) in inputs.iter().enumerate() {
        check(stop)?;
        let mut excerpts = Vec::new();
        if let Ok(sample) = os_engine::sample::load_shared(Path::new(&input.path)) {
            let frame = |ms: f64| ((ms / 1000.) * f64::from(sample.rate)) as usize;
            let start = frame(input.start_ms).min(sample.frames());
            let end = frame(input.end_ms).min(sample.frames());
            let chunk = sample.rate as usize * 4;
            if end > start && chunk > 0 {
                // Pick the strongest four-second window in each half of a long stem.
                // Quiet leading bars should not mask the material that occurs later.
                let middle = if end - start >= 2 * chunk { start + (end - start) / 2 } else { end };
                for (j, (a, b)) in [(start, middle), (middle, end)].into_iter().enumerate() {
                    let mut loudest = (0., a, a);
                    for lo in (a..b).step_by(chunk / 2) {
                        check(stop)?;
                        let hi = (lo + chunk).min(b);
                        if hi - lo < (chunk / 4).min(b - a) {
                            continue;
                        }
                        let energy = (lo..hi).step_by(16).map(|k| {
                            sample.left[k].powi(2) + sample.right[k].powi(2)
                        }).sum::<f32>() * 16. / (hi - lo) as f32;
                        if energy > loudest.0 {
                            loudest = (energy, lo, hi);
                        }
                    }
                    let (energy, lo, hi) = loudest;
                    if energy < 1e-8 {
                        continue;
                    }
                    let wav = dir.path().join(format!("{i}-{j}.wav"));
                    let mut out = std::io::BufWriter::new(io(fs::File::create(&wav))?);
                    io(os_engine::wav::write_f32_stereo_header(&mut out, sample.rate, (hi - lo) as u64))?;
                    for k in lo..hi {
                        io(out.write_all(&sample.left[k].to_le_bytes()))?;
                        io(out.write_all(&sample.right[k].to_le_bytes()))?;
                    }
                    io(out.flush())?;
                    excerpts.push(wav);
                }
            }
        }
        manifest.push(excerpts);
    }
    let input = dir.path().join("input.json");
    let output = dir.path().join("result.json");
    let json = serde_json::to_vec(&manifest).map_err(|e| e.to_string())?;
    io(fs::write(&input, json))?;
    phase(tx, &format!("Detecting instruments in {} clips locally...", inputs.len()));
    let mut c = command(&python(root), root);
    c.arg(root.join("separate.py")).args(["6", "--classify"])
        .arg(&input).arg(&output).arg("--limit-cpu");
    run(c, root, stop)?;
    let result: Vec<String> = serde_json::from_slice(&io(fs::read(output))?)
        .map_err(|e| e.to_string())?;
    if result.len() != inputs.len() {
        return Err("The detector did not return every result".into());
    }
    Ok(result)
}

fn work(
    root: &Path,
    input: &Path,
    allow_install: bool,
    stop: &AtomicBool,
    tx: &mpsc::Sender<Event>,
    options: Options,
) -> Result<tempfile::TempDir> {
    check(stop)?;
    if !options.valid() {
        return Err("Choose at least one valid stem".into());
    }
    let _lock = prepare(root, options.model, allow_install, stop, tx)?;
    check(stop)?;
    phase(tx, "Preparing the sample...");
    let sample = os_engine::sample::load_shared(input)
        .map_err(|e| format!("Could not decode the sample: {e}"))?;
    if sample.frames() == 0 {
        return Err("The sample is empty".into());
    }
    let separated = root.join("Separated");
    io(fs::create_dir_all(&separated))?;
    let staging = io(crate::job_scratch::create(
        &separated, "stems", &["source.wav", "vocals.wav", "drums.wav", "bass.wav", "other.wav", "guitar.wav", "piano.wav",
            "kick.wav", "snare.wav", "hihat.wav", "toms.wav", "ride.wav", "crash.wav"],
    ))?;
    let out = staging.path();
    let wav = out.join("source.wav");
    let mut f = std::io::BufWriter::new(io(fs::File::create(&wav))?);
    io(os_engine::wav::write_f32_stereo_header(
        &mut f,
        sample.rate,
        sample.frames() as u64,
    ))?;
    for (n, (&l, &r)) in sample.left.iter().zip(sample.right.iter()).enumerate() {
        if n % 65536 == 0 {
            check(stop)?;
        }
        io(f.write_all(&l.to_le_bytes()))?;
        io(f.write_all(&r.to_le_bytes()))?;
    }
    io(f.flush())?;
    drop(f);
    drop(sample);
    if options.model == Model::FullMixDrums {
        phase(tx, "Isolating drums from the full mix...");
    } else {
        phase(tx, &format!("Separating {}...", names(options)));
    }
    let mut c = command(&python(root), root);
    c.arg(root.join("separate.py"))
        .arg(options.model.argument()).arg(&wav).arg(out).arg(
        indices(options.selected)
            .map(|n| options.model.stems()[n])
            .collect::<Vec<_>>()
            .join(","),
    );
    if options.limit_cpu { c.arg("--limit-cpu"); }
    if options.safe { c.arg("--safe"); }
    let result = run_worker(c, root, stop, options.model.drums().then(|| tx.clone()));
    let _ = fs::remove_file(wav);
    if result.is_err() && !options.model.drums() && !stop.load(Ordering::Relaxed) {
        let _ = fs::remove_file(root.join("ready.txt"));
    }
    result?;
    check(stop)?;
    // Never import a partial/corrupt run. Each output must have exactly the source duration.
    let reference = os_engine::sample::load_shared(input).map_err(|e| e.to_string())?;
    for n in indices(options.selected) {
        let stem = options.model.stems()[n];
        let s = os_engine::sample::load_shared(&out.join(format!("{stem}.wav")))
            .map_err(|e| e.to_string())?;
        if s.frames() != reference.frames()
            || s.rate != reference.rate
            || s.left.iter().chain(s.right.iter()).any(|v| !v.is_finite())
        {
            return Err("The separated audio failed validation".into());
        }
    }
    Ok(staging)
}

/// Exercise the Playlist command from the installer with a disposable profile.
#[cfg(plugin_windows)]
pub(crate) fn verify_packaged() {
    let Some(profile) = std::env::var_os("OPENSTUDIO_USER_DIR") else { return };
    let folder = PathBuf::from(profile);
    fs::create_dir_all(&folder).unwrap();
    let scratch = tempfile::tempdir_in(&folder).unwrap();
    let input = scratch.path().join("drum-check.wav");
    let audio: Vec<f32> = (0..8820).flat_map(|i| {
        let v = (i as f32 * std::f32::consts::TAU * 80. / 44100.).sin()
            * (-i as f32 / 900.).exp() * 0.5;
        [v, v]
    }).collect();
    os_engine::wav::write_f32_stereo(&mut fs::File::create(&input).unwrap(), 44100, &audio).unwrap();
    let mut app = App::new(None);
    *app.state.project = crate::app::default_project();
    let i = pl::add_audio_clip(&mut app.state, input.to_str().unwrap(), 8, 384).unwrap();
    let menu = pl::clip_menu(&app.state, i, 0., 0.);
    let command = menu.items.iter()
        .find(|p| matches!(p.cmd, pl::Cmd::SeparateStems(k) if k == i))
        .expect("Playlist stem separation command");
    let before = app.state.project.clone();
    pl::run(&mut app, command.cmd.clone());
    app.dialog_click(crate::dialog::DHit::StemOption(Choice::Model(Model::Drums)));
    app.dialog_click(crate::dialog::DHit::Button(0));
    let Body::Msg(msg) = &app.state.dialogs.last().expect("download confirmation").body else {
        panic!("Expected a download confirmation");
    };
    assert!(matches!(msg.then, Then::StemDownload(k, Options { model: Model::Drums, .. }) if k == i));
    app.dialog_click(crate::dialog::DHit::Button(1));
    assert!(app.state.dialogs.is_empty() && app.stem_job.is_none());
    assert_eq!(before, app.state.project);
    assert!(!root().unwrap().exists());
    println!("Playlist drum separation download choice verified");
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (App, PathBuf, usize) {
        let dir = std::env::temp_dir().join(format!(
            "lemon-stem-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let wav = dir.join("input.wav");
        let audio: Vec<f32> = (0..44100)
            .flat_map(|n| {
                let v = (n as f32 * 440. * std::f32::consts::TAU / 44100.).sin() * 0.1;
                [v, v]
            })
            .collect();
        os_engine::wav::write_f32_stereo(&mut fs::File::create(&wav).unwrap(), 44100, &audio)
            .unwrap();
        let mut a = App::new(None);
        a.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        let i = pl::add_audio_clip(&mut a.state, wav.to_str().unwrap(), 8, 384).unwrap();
        (a, dir, i)
    }
    #[test]
    fn stems_menu_decline_import_alignment_and_undo_redo() {
        let (mut a, dir, i) = fixture();
        assert!(pl::clip_menu(&a.state, i, 0., 0.)
            .items
            .iter()
            .any(|x| x.label == "Stem separation..." && x.cmd == pl::Cmd::SeparateStems(i)));
        let before = a.state.project.clone();
        a.dialog_done(
            Then::StemDownload(i, Options::default()),
            crate::dialog::Reply::Button(Answer::No),
        );
        assert!(a.stem_job.is_none());
        assert_eq!(before, a.state.project);
        let mut original = pl::clips(&a.state)[i].clone();
        original.window = Some((125., 750.));
        original.length = 120;
        pl::arr_mut(&mut a.state).clips[i] = original.clone();
        let (_, ch) = source(&a.state, i).unwrap();
        let before = a.state.project.clone();
        for stem in &STEMS[..4] {
            fs::copy(dir.join("input.wav"), dir.join(format!("{stem}.wav"))).unwrap();
        }
        import(&mut a.state, i, original.clone(), &ch, &dir, Options::default()).unwrap();
        assert!(pl::clips(&a.state)[i].muted);
        for c in pl::clips(&a.state).iter().rev().take(4) {
            assert_eq!(c.position, 384);
            assert_eq!(c.length, 120);
            assert_eq!(c.window, original.window);
            assert!(!c.muted);
            assert_ne!(c.track, original.track);
        }
        let after = a.state.project.clone();
        assert_eq!(after.channels.len(), before.channels.len() + 4);
        crate::history::undo(&mut a.state);
        assert_eq!(before.channels, a.state.project.channels);
        assert_eq!(before.arrangements, a.state.project.arrangements);
        crate::history::redo(&mut a.state);
        assert_eq!(after.channels, a.state.project.channels);
        assert_eq!(after.arrangements, a.state.project.arrangements);
        let changed = Clip {
            position: 999,
            ..original
        };
        assert!(import(&mut a.state, i, changed, &ch, &dir, Options::default()).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn cancellation_and_incomplete_runtime_never_mark_ready() {
        let (mut a, dir, i) = fixture();
        fs::write(dir.join("ready.txt"), REV).unwrap();
        assert!(!ready(&dir, Model::Four));
        let stop = AtomicBool::new(true);
        let (tx, _) = mpsc::channel();
        assert!(work(&dir, &dir.join("input.wav"), false, &stop, &tx, Options::default()).is_err());
        assert_eq!(separate(&dir, &dir.join("input.wav"), false, &stop, &tx, Options::default()).unwrap_err(), "Cancelled");
        let (original, ch) = source(&a.state, i).unwrap();
        let before = a.state.project.clone();
        assert!(import(&mut a.state, i, original, &ch, &dir, Options::default()).is_err());
        assert_eq!(before, a.state.project);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn drum_download_is_optional_and_independent() {
        let (mut app, dir, i) = fixture();
        let before = app.state.project.clone();
        let root = root().unwrap();
        assert!(!root.exists(), "Use a clean test profile");
        pl::run(&mut app, pl::Cmd::SeparateStems(i));
        for change in [
            Choice::Stem(0), Choice::Model(Model::Drums), Choice::All,
            Choice::Stem(0), Choice::Stem(1), Choice::Stem(2),
            Choice::Model(Model::FullMixDrums), Choice::Model(Model::Drums),
        ] {
            app.dialog_click(crate::dialog::DHit::StemOption(change));
        }
        let options = Options { model: Model::Drums, selected: 7, ..Options::default() };
        assert_eq!(names(options), "Kick, Snare, Hi-hat");
        assert!(!root.exists());
        app.dialog_click(crate::dialog::DHit::Button(0));
        let Body::Msg(msg) = &app.state.dialogs.last().unwrap().body else { panic!() };
        assert_eq!(msg.then, Then::StemDownload(i, options));
        app.dialog_click(crate::dialog::DHit::Button(1));
        assert!(app.state.dialogs.is_empty() && app.stem_job.is_none());
        assert!(!root.exists());
        assert_eq!(before, app.state.project);
        assert!(download_prompt(&dir, Model::Drums).contains("engine"));
        assert!(!download_prompt(&dir, Model::Drums).contains("4-stem"));
        assert!(!download_prompt(&dir, Model::Six).contains("DrumSep"));
        fs::create_dir_all(python(&dir).parent().unwrap()).unwrap();
        fs::write(python(&dir), []).unwrap();
        fs::write(dir.join("ready.txt"), REV).unwrap();
        fs::create_dir_all(dir.join("models")).unwrap();
        fs::write(model_path(&dir, Model::Four), []).unwrap();
        assert!(ready(&dir, Model::Four));
        assert!(!ready(&dir, Model::FullMixDrums));
        let prompt = download_prompt(&dir, Model::FullMixDrums);
        assert!(prompt.contains("438 MB") && !prompt.contains("engine") && !prompt.contains("4-stem"));
        fs::write(model_path(&dir, Model::Drums), b"corrupt").unwrap();
        assert!(ready(&dir, Model::FullMixDrums));
        let (tx, _) = mpsc::channel();
        assert!(prepare(&dir, Model::Drums, false, &AtomicBool::new(false), &tx).is_err());
        assert!(!ready(&dir, Model::Drums) && ready(&dir, Model::Four));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn drum_outputs_follow_clip_and_history() {
        let (mut app, dir, i) = fixture();
        let options = Options { model: Model::FullMixDrums, selected: 7, grouped: true,
            route: true, ..Options::default() };
        let mut reset = options;
        Choice::Model(Model::Six).apply(&mut reset);
        assert_eq!(reset.selected, Model::Six.mask());
        pl::arr_mut(&mut app.state).clips[i].window = Some((125., 750.));
        let (original, channel) = source(&app.state, i).unwrap();
        let before = app.state.project.clone();
        for stem in ["kick", "snare", "hihat"] {
            fs::copy(dir.join("input.wav"), dir.join(format!("{stem}.wav"))).unwrap();
        }
        import(&mut app.state, i, original.clone(), &channel, &dir, options).unwrap();
        let after = app.state.project.clone();
        let bytes = os_flp::project::create(&after).unwrap().to_bytes().unwrap();
        let file = os_flp::FlpFile::parse(&bytes).unwrap();
        let (reopened, _) = os_flp::project::load_for_open(&file).unwrap();
        let added = &after.channels[before.channels.len()..];
        assert_eq!(added.len(), 3);
        for (n, ch) in added.iter().enumerate() {
            assert!(ch.name.as_ref().unwrap().ends_with(DRUM_LABELS[n]));
            assert!(ch.sample_path.as_ref().unwrap().ends_with(&format!("{}.wav", DRUM_STEMS[n])));
            assert_ne!(ch.mixer_track, 0);
            assert_eq!(reopened.channel(ch.index).unwrap().mixer_track, ch.mixer_track);
            let clip = pl::clips(&app.state).iter().find(|c| c.source == ClipSource::Channel(ch.index)).unwrap();
            assert_eq!((clip.position, clip.window), (original.position, original.window));
            assert_eq!(pl::group_track(&app.state, clip.track), Some(original.track));
        }
        crate::workspace_visibility::toggle(DRUM_VISIBILITY);
        assert!(!crate::workspace_visibility::shown(DRUM_VISIBILITY));
        assert_eq!(after, app.state.project);
        crate::workspace_visibility::toggle(DRUM_VISIBILITY);
        crate::history::undo(&mut app.state);
        assert_eq!(before.channels, app.state.project.channels);
        assert_eq!(before.arrangements, app.state.project.arrangements);
        crate::history::redo(&mut app.state);
        assert_eq!(after.channels, app.state.project.channels);
        assert_eq!(after.arrangements, app.state.project.arrangements);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore = "Downloads the engine and drum model in a disposable profile"]
    fn real_drum_download_and_import() {
        let (mut app, dir, _) = fixture();
        let input = std::env::var("ML_TEST_DRUM_LOOP").unwrap();
        let i = pl::add_audio_clip(&mut app.state, &input, 18, 576).unwrap();
        let root = root().unwrap();
        assert!(root.starts_with(std::env::temp_dir()));
        let initial = app.state.project.channels.len();
        pl::run(&mut app, pl::Cmd::SeparateStems(i));
        app.dialog_click(crate::dialog::DHit::StemOption(Choice::Model(Model::Drums)));
        app.dialog_click(crate::dialog::DHit::Button(0));
        if !ready(&root, Model::Drums) {
            assert!(app.stem_job.is_none());
            app.dialog_click(crate::dialog::DHit::Button(0));
        }
        assert!(app.stem_job.is_some());
        let mut phase = String::new();
        while app.stem_job.is_some() {
            tick(&mut app);
            if let Some(job) = &app.stem_job {
                if phase != job.phase {
                    phase.clone_from(&job.phase);
                    eprintln!("{phase}");
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(app.state.project.channels.len(), initial + 6, "{:?}", app.state.message);
        assert!(ready(&root, Model::Drums));
        assert!(!ready(&root, Model::Four) && !ready(&root, Model::Six));
        assert!(pl::clips(&app.state)[i].muted);
        for (n, ch) in app.state.project.channels[initial..].iter().enumerate() {
            let path = ch.sample_path.as_ref().unwrap();
            assert!(path.ends_with(&format!("{}.wav", DRUM_STEMS[n])));
            let audio = os_engine::sample::load_shared(Path::new(path)).unwrap();
            assert!(audio.left.iter().any(|s| s.abs() > 0.00001));
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore = "Uses a dedicated drum runtime and downloads the optional four-stem model"]
    fn real_full_mix_drums_and_cancel() {
        let (mut app, dir, i) = fixture();
        let root = root().unwrap();
        assert!(root.starts_with(std::env::temp_dir()) && ready(&root, Model::Drums));
        let input = PathBuf::from(std::env::var_os("ML_TEST_DRUM_MIX").unwrap());
        let before = app.state.project.clone();
        let options = Options { model: Model::Drums, selected: 7, ..Options::default() };
        selected(&mut app, i, options);
        assert!(app.stem_job.is_some());
        cancel(&mut app);
        while app.stem_job.is_some() {
            tick(&mut app);
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(before, app.state.project);
        let options = Options { model: Model::FullMixDrums, ..options };
        let (tx, rx) = mpsc::channel();
        let out = work(&root, &input, true, &AtomicBool::new(false), &tx, options).unwrap();
        assert!(ready(&root, Model::FullMixDrums));
        assert!(rx.try_iter().any(|e| matches!(e, Event::Phase(s) if s.ends_with("100%"))));
        for (n, stem) in DRUM_STEMS.iter().enumerate() {
            let path = out.path().join(format!("{stem}.wav"));
            assert_eq!(path.is_file(), n < 3);
            if n < 3 {
                fs::copy(path, std::env::temp_dir().join(format!("{stem}.wav"))).unwrap();
            }
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_studio_sheet_offers_all_that_a_model_has() {
        use crate::{app::Action, dialog::DHit};
        let (mut app, dir, i) = fixture();
        app.set_design(os_theme::design::Design::Lemon, false);
        let mut canvas = os_ui::Canvas::new(1280, 800, 1.).unwrap();
        let place = |app: &App, hit: DHit| app.hits.iter().rev().find(|h| h.action == Action::Dlg(hit)).map(|h| h.rect);
        request(&mut app, i);
        let mut top = None;
        for model in [Model::Four, Model::Six, Model::Drums, Model::FullMixDrums] {
            app.dialog_click(DHit::StemOption(Choice::Model(model)));
            app.paint(&mut canvas, None);
            let sheet = app.state.dialogs.last().unwrap().rect.get();
            assert_eq!(*top.get_or_insert(sheet.y), sheet.y, "the sheet stays in its place");
            let count = model.mask().count_ones() as usize;
            let stems = (0..count).map(Choice::Stem);
            let source = [SourceAction::MuteClip, SourceAction::MuteTrack, SourceAction::Keep].map(Choice::Source);
            for choice in stems.chain(source).chain([Choice::All, Choice::Group, Choice::Route, Choice::LimitCpu, Choice::Safe]) {
                let r = place(&app, DHit::StemOption(choice)).unwrap_or_else(|| panic!("{model:?} without {choice:?}"));
                assert!(r.x >= sheet.x && r.right() <= sheet.right() && r.y >= sheet.y && r.bottom() <= sheet.bottom(), "{choice:?}");
            }
            assert!(place(&app, DHit::StemOption(Choice::Stem(count))).is_none());
            assert!(place(&app, DHit::Button(0)).is_some());
        }
        app.dialog_click(DHit::StemOption(Choice::All));
        app.paint(&mut canvas, None);
        assert!(place(&app, DHit::Button(0)).is_none(), "nothing to separate");
        assert!(place(&app, DHit::Button(1)).is_some());
        fs::remove_dir_all(dir).unwrap();
    }
    /// What the separation says goes into its own box, not into a question that opened over it.
    #[test]
    fn a_question_over_the_box_keeps_its_words() {
        let (mut a, dir, i) = fixture();
        let (tx, rx) = mpsc::channel();
        let clip = pl::clips(&a.state)[i].clone();
        let os_model::ClipSource::Channel(ch) = clip.source else { panic!() };
        let channel = a.state.project.channel(ch).unwrap().clone();
        a.stem_job = Some(Job {
            rx, cancel: Arc::new(AtomicBool::new(false)), clip: i, original: clip, channel, started: Instant::now(),
            phase: String::new(), bar: None, shown: Default::default(), options: Options::default(),
        });
        a.show_msg(Msg::new(Kind::Info, "Stem separation", spans(&["Working..."]), &[Answer::Cancel], Then::StemCancel));
        a.show_msg(Msg::new(Kind::Question, "Confirm", spans(&["Save the changes?"]), &[Answer::Yes, Answer::No], Then::Nothing));
        tx.send(Event::At(stem_engine::Progress::Separating(0.5))).unwrap();
        tick(&mut a);
        let said = |a: &App, k: usize| match &a.state.dialogs[k].body { Body::Msg(m) => (m.plain(), m.progress.is_some()), _ => panic!() };
        assert_eq!(said(&a, 1), ("Save the changes?".into(), false));
        assert!(said(&a, 0).1, "{:?}", said(&a, 0));
        a.stem_job = None;
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_box_shows_how_far_the_separation_is() {
        let (mut app, dir, i) = fixture();
        let (original, channel) = source(&app.state, i).unwrap();
        let (tx, rx) = mpsc::channel();
        app.stem_job = Some(Job {
            rx, cancel: Default::default(), clip: i, original, channel, started: Instant::now(), phase: String::new(),
            bar: None, shown: Default::default(), options: Options::default(),
        });
        app.show_msg(Msg::new(Kind::Info, "Stem separation", spans(&["-"]), &[Answer::Cancel], Then::StemCancel));
        let mut told = |event| {
            tx.send(event).unwrap();
            tick(&mut app);
            let Body::Msg(m) = &app.state.dialogs.last().unwrap().body else { panic!("a message") };
            (m.text[0].0.clone(), m.progress)
        };
        let half = told(Event::At(stem_engine::Progress::Separating(0.5)));
        assert_eq!(half, ("Separating...".into(), Some((50, PERCENT))));
        // The Python engine tells its phases in words alone: the clock shows that it works.
        let (text, bar) = told(Event::Phase("Isolating drums".into()));
        assert!(text.starts_with("Isolating drums\n0:0") && bar.is_none(), "{text}");
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn selected_stems_dialog_and_import() {
        for mask in [1u8, 2, 4, 8, 5, 10, 15] {
            let (mut app, dir, i) = fixture();
            let before = app.state.project.clone();
            request(&mut app, i);
            assert!(
                matches!(&app.state.dialogs.last().unwrap().body,Body::Msg(m) if m.then==Then::StemChoose(i, Options::default()))
            );
            app.dialog_click(crate::dialog::DHit::StemOption(Choice::All));
            assert!(
                matches!(&app.state.dialogs.last().unwrap().body,Body::Msg(m) if m.then==Then::StemChoose(i, Options { selected: 0, ..Options::default() }))
            );
            app.dialog_click(crate::dialog::DHit::Button(0));
            assert!(app.stem_job.is_none());
            assert_eq!(app.state.project, before);
            for n in indices(mask) {
                app.dialog_click(crate::dialog::DHit::StemOption(Choice::Stem(n)));
            }
            assert!(
                matches!(&app.state.dialogs.last().unwrap().body,Body::Msg(m) if m.then==Then::StemChoose(i, Options { selected: mask, ..Options::default() }))
            );
            app.dialog_click(crate::dialog::DHit::Button(1));
            assert!(app.state.dialogs.is_empty());
            assert!(app.stem_job.is_none());
            let (original, ch) = source(&app.state, i).unwrap();
            // Only selected output files exist: importing must not require the others.
            for n in indices(mask) {
                fs::copy(dir.join("input.wav"), dir.join(format!("{}.wav", STEMS[n]))).unwrap();
            }
            import(&mut app.state, i, original, &ch, &dir, Options { selected: mask, ..Options::default() }).unwrap();
            let added = &app.state.project.channels[before.channels.len()..];
            assert_eq!(added.len(), mask.count_ones() as usize);
            for (channel, n) in added.iter().zip(indices(mask)) {
                assert!(channel
                    .sample_path
                    .as_ref()
                    .unwrap()
                    .ends_with(&format!("{}.wav", STEMS[n])));
            }
            let after = app.state.project.clone();
            crate::history::undo(&mut app.state);
            assert_eq!(app.state.project.channels, before.channels);
            assert_eq!(app.state.project.arrangements, before.arrangements);
            crate::history::redo(&mut app.state);
            assert_eq!(app.state.project.channels, after.channels);
            assert_eq!(app.state.project.arrangements, after.arrangements);
            fs::remove_dir_all(dir).unwrap();
        }
        let (mut app, dir, i) = fixture();
        let (original, ch) = source(&app.state, i).unwrap();
        let tracks=&mut pl::arr_mut(&mut app.state).tracks;
        for t in tracks.iter_mut() {t.name=Some("Reserved".into());}
        tracks[20].name=None;
        assert_eq!(
            Placement::new(&app.state, original.track, Options { selected: 1, ..Options::default() }).unwrap().rows,
            vec![20]
        );
        assert!(Placement::new(&app.state, original.track, Options::default()).is_err());
        fs::copy(dir.join("input.wav"), dir.join("vocals.wav")).unwrap();
        import(&mut app.state, i, original, &ch, &dir, Options { selected: 1, ..Options::default() }).unwrap();
        assert_eq!(pl::clips(&app.state).last().unwrap().track, 20);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn six_stems_group_route_and_source_actions_are_undoable() {
        for source_action in [SourceAction::MuteClip, SourceAction::MuteTrack, SourceAction::Keep] {
            let (mut app, dir, i) = fixture();
            let audio = dir.join("input.wav");
            let (original, channel) = source(&app.state, i).unwrap();
            let occupied = pl::add_audio_clip(&mut app.state, audio.to_str().unwrap(), original.track + 1, 960).unwrap();
            let original_route = app.state.project.channels[0].mixer_track;
            request(&mut app, i);
            for choice in [
                Choice::Model(Model::Six), Choice::All, Choice::Stem(4), Choice::Stem(5),
                Choice::Source(source_action), Choice::Group, Choice::Route, Choice::LimitCpu, Choice::Safe,
            ] {
                app.dialog_click(crate::dialog::DHit::StemOption(choice));
            }
            let Body::Msg(msg) = &app.state.dialogs.last().unwrap().body else { panic!("Expected stem dialog") };
            let Then::StemChoose(_, options) = msg.then else { panic!("Expected stem options") };
            assert_eq!(options, Options {
                model: Model::Six, selected: 0b110000, source: source_action,
                grouped: true, route: true, limit_cpu: true, safe: true,
            });
            app.dialog_click(crate::dialog::DHit::Button(1));
            let before = app.state.project.clone();
            for stem in ["guitar", "piano"] {
                fs::copy(&audio, dir.join(format!("{stem}.wav"))).unwrap();
            }
            import(&mut app.state, i, original.clone(), &channel, &dir, options).unwrap();
            assert_eq!(pl::clips(&app.state)[i].muted, source_action == SourceAction::MuteClip);
            assert_eq!(pl::track_on(&app.state, original.track), source_action != SourceAction::MuteTrack);
            assert_eq!(pl::clips(&app.state)[occupied].track, original.track + 3);
            let added = &app.state.project.channels[before.channels.len()..];
            assert_eq!(added.len(), 2);
            assert_ne!(added[0].mixer_track, added[1].mixer_track);
            for (offset, (channel, stem)) in added.iter().zip(["guitar", "piano"]).enumerate() {
                let row = original.track + 1 + offset as u16;
                assert_eq!(pl::group_track(&app.state, row), Some(original.track));
                assert!(channel.sample_path.as_deref().unwrap().ends_with(&format!("{stem}.wav")));
                assert_ne!(channel.mixer_track, 0);
                assert_ne!(channel.mixer_track, original_route);
                assert_eq!(crate::mixer::track(&app.state, channel.mixer_track).unwrap().name, channel.name);
            }
            let after = app.state.project.clone();
            let saved = os_flp::project::create(&after).unwrap().to_bytes().unwrap();
            let file = os_flp::FlpFile::parse(&saved).unwrap();
            let (reopened, _) = os_flp::project::load_for_open(&file).unwrap();
            let arrangement = reopened.arrangement().unwrap();
            assert_eq!(arrangement.tracks[usize::from(original.track)].enabled, source_action != SourceAction::MuteTrack);
            for (offset, channel) in added.iter().enumerate() {
                let row = original.track + 1 + offset as u16;
                assert!(arrangement.tracks[usize::from(row)].grouped);
                assert_eq!(reopened.channel(channel.index).unwrap().mixer_track, channel.mixer_track);
                assert!(arrangement.clips.iter().any(|clip| clip.track == row && clip.source == ClipSource::Channel(channel.index)));
            }
            crate::history::undo(&mut app.state);
            assert_eq!(app.state.project.channels, before.channels);
            assert_eq!(app.state.project.arrangements, before.arrangements);
            assert_eq!(app.state.project.mixer, before.mixer);
            crate::history::redo(&mut app.state);
            assert_eq!(app.state.project.channels, after.channels);
            assert_eq!(app.state.project.arrangements, after.arrangements);
            assert_eq!(app.state.project.mixer, after.mixer);
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    #[ignore]
    fn mix_prep_recognizes_unlabeled_audio_from_samples() {
        let root = PathBuf::from(std::env::var_os("LEMON_STEM_TEST_ROOT").unwrap());
        let samples = PathBuf::from(std::env::var_os("ML_MIX_PREP_FIXTURES").unwrap());
        let stop = AtomicBool::new(false);
        let (tx, _) = mpsc::channel();
        let inputs = (1..=5).map(|i| DetectionInput {
            path: samples.join(format!("take-{i}.wav")).to_string_lossy().into(),
            start_ms: 0.,
            end_ms: 4_000.,
        }).collect::<Vec<_>>();
        let detected = detect_at(&root, &inputs, false, &stop, &tx).unwrap();
        assert_eq!(detected, ["drums", "guitar", "vocals", "", ""]);
    }

    #[test]
    #[ignore]
    fn real_six_stem_worker() {
        let root = PathBuf::from(std::env::var_os("LEMON_STEM_TEST_ROOT").unwrap());
        let (mut app, dir, i) = fixture();
        let stop = AtomicBool::new(false);
        let (tx, _) = mpsc::channel();
        let options = Options {
            model: Model::Six, selected: Model::Six.mask(), limit_cpu: true, ..Options::default()
        };
        let out = work(&root, &dir.join("input.wav"), true, &stop, &tx, options).unwrap();
        let (original, channel) = source(&app.state, i).unwrap();
        import(&mut app.state, i, original, &channel, out.path(), options).unwrap();
        assert_eq!(app.state.playlist.sel.len(), 6);
        for stem in STEMS {
            let audio = os_engine::sample::load_shared(&out.path().join(format!("{stem}.wav"))).unwrap();
            assert_eq!(audio.frames(), 44100);
            assert!(audio.left.iter().any(|sample| sample.abs() > 0.00001));
        }
        let options = Options { selected: 0b110000, safe: true, ..options };
        let out = work(&root, &dir.join("input.wav"), false, &stop, &tx, options).unwrap();
        assert!(out.path().join("guitar.wav").is_file());
        assert!(out.path().join("piano.wav").is_file());
        assert!(!out.path().join("vocals.wav").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore]
    fn real_selected_outputs_only() {
        let root = PathBuf::from(
            std::env::var_os("LEMON_STEM_TEST_ROOT").expect("existing scratch runtime"),
        );
        assert!(ready(&root, Model::Four));
        let (_app, dir, _i) = fixture();
        let stop = AtomicBool::new(false);
        let (tx, _) = mpsc::channel();
        for mask in [1u8, 2, 9] {
            let scratch = work(&root, &dir.join("input.wav"), false, &stop, &tx, Options { selected: mask, ..Options::default() }).unwrap();
            let out = scratch.path();
            for (n, stem) in STEMS.iter().enumerate() {
                assert_eq!(
                    out.join(format!("{stem}.wav")).exists(),
                    mask & (1 << n) != 0
                );
            }
        }
        fs::remove_dir_all(dir).unwrap();
    }

    /// Explicit opt-in network/inference check; never runs with the ordinary unit suite.
    #[test]
    #[ignore]
    fn fresh_download_and_real_cpu_separation() {
        let root = PathBuf::from(
            std::env::var_os("LEMON_STEM_TEST_ROOT").expect("dedicated scratch runtime"),
        );
        let (mut app, dir, i) = fixture();
        let stop = AtomicBool::new(false);
        let (tx, rx) = mpsc::channel();
        let progress = std::thread::spawn(move || {
            while let Ok(e) = rx.recv() {
                if let Event::Phase(s) = e {
                    eprintln!("{s}");
                }
            }
        });
        let result = work(&root, &dir.join("input.wav"), true, &stop, &tx, Options::default());
        drop(tx);
        progress.join().unwrap();
        let scratch = result.unwrap();
        let out = scratch.path();
        assert!(ready(&root, Model::Four));
        let first = fs::metadata(root.join("ready.txt"))
            .unwrap()
            .modified()
            .unwrap();
        let (tx, _) = mpsc::channel();
        work(&root, &dir.join("input.wav"), false, &stop, &tx, Options::default()).unwrap();
        assert_eq!(
            first,
            fs::metadata(root.join("ready.txt"))
                .unwrap()
                .modified()
                .unwrap(),
            "second use must not reinstall"
        );
        let mut energy = 0.;
        for stem in &STEMS[..4] {
            let s = os_engine::sample::load_shared(&out.join(format!("{stem}.wav"))).unwrap();
            assert_eq!(s.frames(), 44100);
            energy += s.left.iter().map(|v| v.abs() as f64).sum::<f64>();
        }
        assert!(energy > 0.1);
        let (original, ch) = source(&app.state, i).unwrap();
        import(&mut app.state, i, original, &ch, &out, Options::default()).unwrap();
        assert!(pl::clips(&app.state)[i].muted);
        // A real subprocess must stop promptly, including its descendants.
        let stopped = Arc::new(AtomicBool::new(false));
        let flag = stopped.clone();
        let trigger = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(600));
            flag.store(true, Ordering::Relaxed);
        });
        let mut c = command(&python(&root), &root);
        c.args(["-c", "import time; time.sleep(60)"]);
        let began = Instant::now();
        assert!(run(c, &root, &stopped).is_err());
        trigger.join().unwrap();
        assert!(
            began.elapsed() < Duration::from_secs(8),
            "Cancel must stop the child promptly"
        );
        assert!(
            ready(&root, Model::Four),
            "cancelling does not invalidate a healthy installation"
        );
        fs::remove_dir_all(dir).unwrap();
    }
}

/// Kill only this worker and its descendants if Lemon exits during setup/inference.
#[cfg(windows)]
struct ProcessGroup(windows_sys::Win32::Foundation::HANDLE);
#[cfg(windows)]
impl ProcessGroup {
    fn attach(child: &std::process::Child) -> Option<Self> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::{Foundation::CloseHandle, System::JobObjects::*};
        unsafe {
            let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if h.is_null() {
                return None;
            }
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                h,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                std::mem::size_of_val(&info) as u32,
            ) == 0
                || AssignProcessToJobObject(h, child.as_raw_handle()) == 0
            {
                CloseHandle(h);
                return None;
            }
            Some(Self(h))
        }
    }
}
#[cfg(windows)]
impl Drop for ProcessGroup {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

/// Lemon Chop uses the same installed runtime and validation as playlist separation.
/// Called only by the instrument's background worker; never opens hardware or downloads.
pub(crate) fn separate_for_chop(input: &str, stop: &AtomicBool) -> Result<[String; 4]> {
    let root = root()?;
    if !installed(&root, Model::Four) { return Err("Set up four-stem separation from a Playlist audio clip first, then retry here.".into()); }
    let (tx, _rx) = mpsc::channel();
    let out = separate(&root, Path::new(input), false, stop, &tx, Options::default())?;
    io(crate::job_scratch::unmark(&out))?;
    let out = out.keep();
    Ok(std::array::from_fn(|n| out.join(format!("{}.wav", STEMS[n])).to_string_lossy().into_owned()))
}
