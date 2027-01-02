// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Stem separation: a song of the Playlist is taken apart, and each of its parts lies on a track of its own under it. Here is what can be
//! chosen, the work on a thread of its own and what becomes of it in the project; `window` shows it, and `stem_engine` does it.
mod window;

use crate::{
    app::{App, State},
    dialog::{spans, Answer, Body, Kind, Msg, Then},
    playlist as pl, stem_engine, stem_old_engine,
};
use os_model::{Channel, Clip, ClipSource, PlaylistTrack};
use os_stems::Stem;
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
};

pub(crate) use window::{key, paint, Form, Hit};

type Result<T> = std::result::Result<T, String>;
pub(crate) const VISIBILITY: &str = "visible_playlist-stem-separation";

/// A part of a song, and the colour of its track.
pub(crate) struct Part {
    pub stem: Stem,
    pub label: &'static str,
    ink: u32,
}

const fn part(stem: Stem, label: &'static str, ink: u32) -> Part { Part { stem, label, ink } }

/// What a song can be taken apart into, as the tracks lie under each other. What is not taken out stays in the last one.
pub(crate) const PARTS: [Part; 8] = [
    part(Stem::Vocals, "Vocals", 0x4a86e0),
    part(Stem::Lead, "Lead voice", 0x4a86e0),
    part(Stem::Backing, "Backing voices", 0x62b7e6),
    part(Stem::Drums, "Drums", 0xe08a3a),
    part(Stem::Bass, "Bass", 0x8a63d2),
    part(Stem::Guitar, "Guitar", 0x4fb37a),
    part(Stem::Piano, "Piano", 0xcf5f9f),
    part(Stem::Other, "Everything else", 0x35a5b8),
];

const fn bit(stem: Stem) -> u16 {
    let mut k = 0;
    while PARTS[k].stem as u8 != stem as u8 { k += 1; }
    1 << k
}

const FOUR: u16 = bit(Stem::Vocals) | bit(Stem::Drums) | bit(Stem::Bass) | REST;
const SIX: u16 = FOUR | bit(Stem::Guitar) | bit(Stem::Piano);
/// So many parts, or so many, or so many.
const CHOICES: [u16; 3] = [FOUR, SIX, SIX & !VOICES.0 | VOICES.1];
/// The voices together, and one by one.
const VOICES: (u16, u16) = (bit(Stem::Vocals), bit(Stem::Lead) | bit(Stem::Backing));
/// What can be had in one piece or in several.
const OPENS: [(u16, u16); 1] = [VOICES];
const REST: u16 = bit(Stem::Other);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SourceAction {
    #[default]
    MuteClip,
    MuteTrack,
    Keep,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// The parts to choose from, a bit for each of `PARTS`.
    shown: u16,
    /// And those of them that get a track.
    selected: u16,
    pub source: SourceAction,
    pub grouped: bool,
    pub route: bool,
    pub limit_cpu: bool,
    /// Slower, and cleaner.
    pub best: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self { shown: FOUR, selected: FOUR, source: SourceAction::MuteClip, grouped: false, route: false, limit_cpu: false, best: false }
    }
}

impl Options {
    /// Something has to come out of the song: everything else alone is the song.
    fn valid(self) -> bool { self.selected & !REST != 0 }

    fn count(self) -> usize { self.selected.count_ones() as usize }

    fn parts(self) -> impl Iterator<Item = &'static Part> { PARTS.iter().enumerate().filter(move |(k, _)| self.selected & (1 << k) != 0).map(|(_, p)| p) }

    /// The megabytes that have to come first.
    fn to_download(self) -> u64 { if self.valid() { stem_engine::to_download(&self.stems(), self.best) } else { 0 } }

    fn stems(self) -> Vec<Stem> { self.parts().map(|p| p.stem).collect() }

    fn names(self) -> String { self.parts().map(|p| tr(p.label)).collect::<Vec<_>>().join(", ") }

    fn apply(&mut self, hit: Hit) {
        match hit {
            Hit::Parts(n) => (self.shown, self.selected) = (CHOICES[n], CHOICES[n]),
            Hit::Part(k) => self.selected ^= self.shown & (1 << k),
            Hit::Open(n) => {
                let (whole, pieces) = OPENS[n];
                let (from, to) = if self.shown & whole != 0 { (whole, pieces) } else { (pieces, whole) };
                let on = self.selected & from != 0;
                self.shown = self.shown & !from | to;
                self.selected = self.selected & !from | if on { to } else { 0 };
            }
            Hit::Source(source) => self.source = source,
            Hit::Group => self.grouped = !self.grouped,
            Hit::Route => self.route = !self.route,
            Hit::LimitCpu => self.limit_cpu = !self.limit_cpu,
            Hit::Best => self.best = !self.best,
            Hit::Go | Hit::Stop | Hit::Close => {}
        }
    }
}

fn tr(text: &str) -> &str { crate::prefs::language::Language::current().text(text) }

pub struct Job {
    rx: mpsc::Receiver<Event>,
    cancel: Arc<AtomicBool>,
    original: Clip,
    channel: Channel,
    options: Options,
    /// The window, while somebody works on and the song comes apart by itself.
    away: Option<Box<Form>>,
    /// What came out, until there is a moment to put it into the project.
    done: Option<Result<(tempfile::TempDir, Vec<Stem>)>>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
enum Event {
    At(stem_engine::Progress),
    Done(Result<(tempfile::TempDir, Vec<Stem>)>),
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

pub(crate) fn stem_color(stem: Stem) -> Option<os_model::Rgb> {
    let ink = PARTS.iter().find(|p| p.stem == stem)?.ink;
    Some(os_model::Rgb::new((ink >> 16) as u8, (ink >> 8) as u8, ink as u8))
}

/// Whether what `options` separates with is on this computer.
pub(crate) fn at_hand(options: Options) -> bool { options.to_download() == 0 }

pub(crate) fn practice_options() -> Options { Options { route: true, grouped: true, ..Options::default() } }

/// The same, with the singer and the backing voices each by themselves.
pub(crate) fn two_voices_options() -> Options {
    let mut options = practice_options();
    options.apply(Hit::Open(0));
    options
}

/// A clip in which there are only voices, taken apart into the singer and the backing voices.
pub(crate) fn voices_options() -> Options { Options { shown: VOICES.1, selected: VOICES.1, ..practice_options() } }

/// What a clip was called before it was taken apart.
pub(crate) fn whole_name(name: &str) -> &str {
    PARTS.iter().flat_map(|p| [p.label, tr(p.label)]).find_map(|label| name.strip_suffix(label)?.strip_suffix(" - ")).unwrap_or(name)
}

pub fn request(app: &mut App, i: usize) { choose(app, i, Options::default()); }

pub(crate) fn request_practice(app: &mut App, i: usize) { choose(app, i, practice_options()); }

/// The window where the parts are chosen.
fn choose(app: &mut App, i: usize, options: Options) {
    // A song that is coming apart already: this is its window.
    if let Some(job) = &mut app.stem_job {
        if let Some(form) = job.away.take() { app.show_form(Body::Stems(form)); }
        os_stems::step_aside(false);
        app.state.apart = None;
        return;
    }
    match source(&app.state, i) {
        Ok((_, channel)) => app.show_form(Body::Stems(Box::new(Form::new(i, &channel, options)))),
        Err(e) => error(app, &e),
    }
}

/// Separates without asking what into; only for the download of the network it asks.
pub fn selected(app: &mut App, i: usize, options: Options) {
    let megabytes = options.to_download();
    if megabytes == 0 { return start(app, i, options, false); }
    if let Err(e) = source(&app.state, i) { return error(app, &e); }
    let text = format!("Download the separation model ({megabytes} MB)?");
    app.show_msg(Msg::new(Kind::Question, "Stem separation", spans(&[&text]), &[Answer::Yes, Answer::No], Then::StemDownload(i, options)));
}

/// Begins the work. Missing networks are downloaded only if `download` says so.
pub fn start(app: &mut App, i: usize, options: Options, download: bool) {
    if app.stem_job.is_some() || !options.valid() { return; }
    pl::clip_ids(&mut app.state);
    let (clip, channel) = match source(&app.state, i) {
        Ok(v) => v,
        Err(e) => return error(app, &e),
    };
    if let Err(e) = Placement::new(&app.state, clip.track, options) { return error(app, &e); }
    if window::form(app).is_none() { app.show_form(Body::Stems(Box::new(Form::new(i, &channel, options)))); }
    if let Some(form) = window::form(app) { form.begin(); }
    let input = PathBuf::from(crate::plugins::resolve_sample(channel.sample_path.as_deref().unwrap_or_default()));
    let cancel = Arc::new(AtomicBool::new(false));
    let stop = cancel.clone();
    let (tx, rx) = mpsc::channel();
    os_stems::step_aside(false);
    app.stem_job = Some(Job { rx, cancel, original: clip, channel, options, away: None, done: None });
    std::thread::spawn(move || {
        let threads = threads(options.limit_cpu);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let out = stem_engine::separate(&input, &options.stems(), options.best, threads, download, &stop, |p| { let _ = tx.send(Event::At(p)); })?;
            let parts = stem_engine::tidy(&input, out.path(), &options.stems())?;
            Ok((out, parts))
        }))
        .unwrap_or_else(|_| Err("The separation worker stopped unexpectedly. Please try again.".into()));
        stem_old_engine::look();
        let _ = tx.send(Event::Done(result));
        os_host::wake();
    });
    app.invalidate();
}

/// The fast cores of most computers, with some left for everything else.
fn threads(few: bool) -> usize {
    if few { 2 } else { std::thread::available_parallelism().map_or(4, |n| n.get().saturating_sub(2)).clamp(1, 6) }
}

/// The window goes, and the work goes on: the clip shows how far it is. On the karaoke stage there is nothing else to do meanwhile.
fn back(app: &mut App) {
    if app.state.stage.is_some() || app.stem_job.is_none() { return; }
    let Some(at) = app.state.dialogs.iter().rposition(|m| matches!(m.body, Body::Stems(_))) else { return };
    let Body::Stems(form) = app.state.dialogs.remove(at).body else { return };
    if let Some(job) = &mut app.stem_job { job.away = Some(form); }
    os_stems::step_aside(true);
    app.modal_changed();
    app.state.message = Some(tr("It goes on by itself; the tracks appear when they are ready.").into());
}

/// The project is another one: the parts of its song are of no use any more.
pub(crate) fn leave_project(app: &mut App) {
    if app.stem_job.as_ref().is_some_and(|job| job.away.is_some()) { app.stem_job = None; }
    app.state.apart = None;
}

/// The work stops, and then the window closes: until then nothing else can be opened.
pub fn cancel(app: &mut App) {
    if let Some(job) = &app.stem_job { job.cancel.store(true, Ordering::Relaxed); }
    if let Some(form) = window::form(app) { form.stop(); }
    app.invalidate();
}

pub(crate) fn command(app: &mut App, hit: Hit) {
    let Some(form) = window::form(app) else { return };
    let (i, options, at_work) = (form.clip, form.options, form.at_work());
    match hit {
        Hit::Stop if at_work => {
            cancel(app);
            crate::stage::use_as_is_if_splitting(app);
        }
        // Nothing but its own button stops a work of minutes.
        Hit::Close if at_work => back(app),
        Hit::Close => app.answer(crate::dialog::Reply::Button(Answer::Cancel)),
        _ if at_work => {}
        Hit::Go => start(app, i, options, true),
        _ => form.choose(hit),
    }
    app.invalidate();
}

pub fn tick(app: &mut App) {
    window::tick(app);
    let Some(job) = &mut app.stem_job else { return };
    let mut news = Vec::new();
    while job.done.is_none() {
        match job.rx.try_recv() {
            Ok(Event::At(progress)) => news.push(progress),
            Ok(Event::Done(result)) => job.done = Some(result),
            Err(mpsc::TryRecvError::Disconnected) => job.done = Some(Err("The stem worker disconnected".into())),
            Err(mpsc::TryRecvError::Empty) => break,
        }
    }
    if !news.is_empty() {
        let (clip, away) = (job.original.id, job.away.is_some());
        let form = if away { job.away.as_deref_mut() } else { window::form_in(&mut app.state.dialogs) };
        let mut far = 0.0;
        if let Some(form) = form {
            news.into_iter().for_each(|p| form.hear(p));
            far = form.far();
        }
        app.state.apart = away.then_some((clip, far));
        app.invalidate();
    }
    // Who works on is not interrupted: the tracks come when the hands are free.
    let Some(job) = &app.stem_job else { return };
    if job.done.is_none() || job.away.is_some() && !(app.drag.is_none() && !app.modal_open() && app.state.playlist.popup.is_none() && app.audio_rec.is_none()) { return; }
    let Some((mut job, result)) = app.stem_job.take().and_then(|mut job| job.done.take().map(|result| (job, result))) else { return };
    job.away = None;
    app.state.apart = None;
    app.state.dialogs.retain(|m| !matches!(m.body, Body::Stems(_)));
    app.modal_changed();
    if job.cancel.load(Ordering::Relaxed) {
        app.state.message = Some("Stem separation cancelled; the original sample is unchanged".into());
        return;
    }
    let made = result.and_then(|(out, parts)| {
        let there = Options { selected: parts.iter().fold(0, |mask, stem| mask | bit(*stem)), ..job.options };
        crate::model_file::io(crate::job_scratch::unmark(&out))?;
        import(&mut app.state, &job.original, &job.channel, out.path(), there)?;
        let _ = out.keep();
        Ok(there)
    });
    match made {
        Ok(there) => {
            let none = Options { selected: job.options.selected & !there.selected, ..job.options };
            let none = if none.selected > 0 { format!(" {} {}.", tr("Not in this song:"), none.names()) } else { String::new() };
            app.state.message = Some(format!("{} {}.{none}", tr("Stems ready:"), there.names()));
            stem_old_engine::offer(app);
        }
        Err(e) => error(app, &format!("{e}\n\nYour original sample is unchanged.")),
    }
}

/// Puts the parts under the clip, where it is now and as it is now. It may have been moved or cut meanwhile; it has to be the same sound.
fn import(s: &mut State, original: &Clip, channel: &Channel, out: &Path, options: Options) -> Result<()> {
    let gone = "The source clip changed during separation. Start the separation again from the updated clip.";
    let i = pl::clips(s).iter().position(|c| c.id == original.id && c.source == original.source).ok_or(gone)?;
    let channel = s.project.channels.iter().find(|c| (c.index, c.kind, &c.sample_path) == (channel.index, channel.kind, &channel.sample_path)).ok_or(gone)?.clone();
    let original = pl::clips(s)[i].clone();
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
    let file = |part: &Part| out.join(format!("{}.wav", part.stem.name()));
    if !options.parts().all(|part| file(part).is_file()) {
        return Err("The separator did not produce all selected stems".into());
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
    for (offset, (part, row)) in options.parts().zip(placement.rows).enumerate() {
        let mut ch = channel.clone();
        ch.index = next + offset as u16;
        ch.kind = os_model::ChannelKind::AudioClip;
        ch.plugin = None;
        ch.plugin_state = None;
        if s.studio { ch.color = stem_color(part.stem); }
        ch.name = Some(format!("{} - {}", channel.name.as_deref().unwrap_or("Sample"), tr(part.label)));
        ch.sample_path = Some(file(part).to_string_lossy().into_owned());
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
/// Lemon Chop uses the same networks as the Playlist. Called only by the instrument's background worker; never opens hardware or downloads.
pub(crate) fn separate_for_chop(input: &str, stop: &AtomicBool) -> Result<[String; 4]> {
    let options = Options::default();
    if options.to_download() > 0 { return Err("Set up four-stem separation from a Playlist audio clip first, then retry here.".into()); }
    let out = stem_engine::separate(Path::new(input), &options.stems(), options.best, threads(false), false, stop, |_| {})?;
    crate::model_file::io(crate::job_scratch::unmark(&out))?;
    let out = out.keep();
    Ok([Stem::Vocals, Stem::Drums, Stem::Bass, Stem::Other].map(|stem| out.join(format!("{}.wav", stem.name())).to_string_lossy().into_owned()))
}

/// Opens the window from the Playlist command in the installed program, with a disposable profile, and closes it again.
#[cfg(plugin_windows)]
pub(crate) fn verify_packaged() {
    let Some(profile) = std::env::var_os("OPENSTUDIO_USER_DIR") else { return };
    let folder = PathBuf::from(profile);
    std::fs::create_dir_all(&folder).unwrap();
    let scratch = tempfile::tempdir_in(&folder).unwrap();
    let input = scratch.path().join("stem-check.wav");
    let audio: Vec<f32> = (0..8820).flat_map(|i| {
        let v = (i as f32 * std::f32::consts::TAU * 80. / 44100.).sin() * (-i as f32 / 900.).exp() * 0.5;
        [v, v]
    }).collect();
    os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&input).unwrap(), 44100, &audio).unwrap();
    let mut app = App::new(None);
    *app.state.project = crate::app::default_project();
    let i = pl::add_audio_clip(&mut app.state, input.to_str().unwrap(), 8, 384).unwrap();
    let menu = pl::clip_menu(&app.state, i, 0., 0.);
    let command = menu.items.iter().find(|p| matches!(p.cmd, pl::Cmd::SeparateStems(k) if k == i)).expect("Playlist stem separation command");
    let before = app.state.project.clone();
    pl::run(&mut app, command.cmd.clone());
    app.dialog_click(crate::dialog::DHit::Stems(Hit::Parts(CHOICES.len() - 1)));
    assert!(window::form(&mut app).is_some_and(|form| form.options.to_download() > 0));
    app.dialog_click(crate::dialog::DHit::Stems(Hit::Close));
    assert!(app.state.dialogs.is_empty() && app.stem_job.is_none());
    assert_eq!(before, app.state.project);
    println!("Playlist stem separation choices verified");
}

#[cfg(test)]
mod tests;
