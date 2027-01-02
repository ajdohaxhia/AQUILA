// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! AQUILA Release: application side of the release preparation workspace. Analysis, loudness/peak measurement,
//! streaming preview estimates, metadata/lyrics/artwork inspection and release package generation live in
//! `os-release`; this module connects them to the open song. Deliverables are rendered from the song through the
//! existing export path (project clones only, so the song is never changed), analysis and package writing run on
//! worker threads, and a package holds only audio that Release rendered from the song.

use crate::covers::{Cover, Look};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::TryRecvError;

use os_model::{Clip, Project};
use os_release::deliverables::{Role, DELIVERABLES};

use crate::app::{Action, App, State};

#[derive(Debug, Clone, PartialEq)]
pub enum RelAct {
    Open,
    Close,
    Tab(usize),
    ReadProject,
    Analyze,
    PickAnalysisFile,
    Profile(usize),
    Normalize(bool),
    Mono,
    Small,
    ToggleDeliverable(usize),
    EditField(String),
    ToggleExplicit,
    RenderSelected,
    CancelRender,
    SetRole(u16, usize),
    CycleRole(u16),
    BuildPackage,
    ChoosePackageDir,
    ExportMetadata(u8),
    ExportLyrics(u8),
    ValidateLyrics,
    FindArtwork,
    /// One of the pictures of `covers`, and how the words stand on the cover.
    Cover(usize),
    CoverLook(crate::covers::Look),
    CycleArtworkSize,
    ArtworkQuality(i8),
    ExportArtwork(u8),
    OpenProjectInfo,
}

/// Configurable square artwork export sizes.
pub const ARTWORK_SIZES: [u32; 5] = [3000, 2048, 1400, 1024, 600];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelTab {
    Overview,
    Analysis,
    Preview,
    Deliverables,
    Metadata,
    Lyrics,
    Artwork,
    Package,
}

pub const TABS: [(&str, RelTab); 8] = [
    ("Overview", RelTab::Overview),
    ("Audio analysis", RelTab::Analysis),
    ("Streaming preview", RelTab::Preview),
    ("Deliverables", RelTab::Deliverables),
    ("Metadata", RelTab::Metadata),
    ("Lyrics", RelTab::Lyrics),
    ("Artwork", RelTab::Artwork),
    ("Export package", RelTab::Package),
];

/// One rendered deliverable file: made from the song by the export path, and the only audio a package may hold.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderedFile {
    pub deliverable: String,
    pub label: String,
    /// Folder inside the release package (`Masters`, `Instrumental`, ...).
    pub folder: &'static str,
    pub name: String,
    pub path: PathBuf,
}

/// One queued Release render: the deliverable and the project copy the export renders.
#[derive(Clone)]
pub struct Task {
    pub id: String,
    pub label: String,
    pub package_folder: &'static str,
    pub job: crate::export::Job,
    pub project: Project,
    pub analyze: bool,
}

/// What a Release worker sends back to the interface.
pub enum Done {
    Analysis { source: String, result: Result<os_release::Analysis, String> },
    Package(Result<PackageDone, String>),
    Artwork { source: String, result: Result<(os_release::ArtworkInfo, Vec<u8>), String> },
    ArtworkExport(Result<String, String>),
}

pub struct PackageDone {
    pub root: PathBuf,
    pub zip: PathBuf,
    pub files: usize,
    pub qc: Vec<String>,
}

/// The Release metadata field being typed in the panel.
pub struct MetaEdit {
    pub key: String,
    pub field: crate::dialog::Field,
}

pub struct ReleaseUi {
    pub open: bool,
    pub tab: usize,
    pub metadata: os_release::Metadata,
    pub editing: Option<MetaEdit>,
    pub analysis: Option<os_release::Analysis>,
    pub analysis_source: String,
    pub analysis_pick: Option<String>,
    pub analysis_pending: bool,
    pub preview: os_release::preview::PreviewSettings,
    pub selected: Vec<String>,
    pub roles: BTreeMap<u16, Role>,
    pub lyrics: os_release::LyricsDoc,
    pub lyrics_loaded: bool,
    pub artwork: Option<os_release::ArtworkInfo>,
    pub artwork_path: Option<String>,
    pub artwork_bytes: Vec<u8>,
    pub artwork_busy: bool,
    pub artwork_size_idx: usize,
    pub artwork_quality: u8,
    pub artwork_exports: Vec<String>,
    pub package_dir: Option<String>,
    pub package_parent: Option<String>,
    pub package_busy: bool,
    pub rendered: Vec<RenderedFile>,
    pub render_dir: Option<String>,
    pub rendering: bool,
    pub queue_len: usize,
    pub progress: f32,
    pub cancel_requested: bool,
    pub qc: Vec<String>,
    pub lyrics_format: os_release::LyricFormat,
}

impl Default for ReleaseUi {
    fn default() -> Self {
        ReleaseUi {
            open: false,
            tab: 0,
            metadata: os_release::Metadata::default(),
            editing: None,
            analysis: None,
            analysis_source: String::new(),
            analysis_pick: None,
            analysis_pending: false,
            preview: os_release::preview::PreviewSettings::default(),
            selected: vec!["distribution_master".into(), "instrumental".into(), "acapella".into(), "stems".into(), "artwork".into(), "lyrics".into(), "metadata".into()],
            roles: BTreeMap::new(),
            lyrics: os_release::LyricsDoc::default(),
            lyrics_loaded: false,
            artwork: None,
            artwork_path: None,
            artwork_bytes: Vec::new(),
            artwork_busy: false,
            artwork_size_idx: 0,
            artwork_quality: 90,
            artwork_exports: Vec::new(),
            package_dir: None,
            package_parent: None,
            package_busy: false,
            rendered: Vec::new(),
            render_dir: None,
            rendering: false,
            queue_len: 0,
            progress: 0.0,
            cancel_requested: false,
            qc: Vec::new(),
            lyrics_format: os_release::LyricFormat::Lrc,
        }
    }
}

pub fn open(app: &mut App) {
    app.state.release.open = !app.state.release.open;
    if app.state.release.open {
        read_project(app);
        load_lyrics(app);
    }
    app.invalidate();
}

/// Release metadata read from the project when none was stored yet: title, artist, genre and tempo. The release date
/// starts empty; the user types it.
fn project_metadata(s: &State) -> os_release::Metadata {
    let mut m = os_release::Metadata::default();
    if let Some(t) = &s.project.info.title {
        m.title = t.clone();
    }
    if let Some(a) = &s.project.info.author {
        m.artist = a.clone();
    }
    if let Some(g) = &s.project.info.genre {
        m.genre = g.clone();
    }
    m.bpm = format!("{:.1}", s.tempo);
    m
}

fn read_project(app: &mut App) {
    let stored = app.state.project.info.release_metadata.as_deref().and_then(os_release::Metadata::from_store);
    let m = stored.unwrap_or_else(|| project_metadata(&app.state));
    app.state.release.metadata = m;
}

fn begin_edit(app: &mut App, key: &str) {
    let cur = app.state.release.metadata.get(key);
    app.state.release.editing = Some(MetaEdit { key: key.to_string(), field: crate::dialog::Field::selected(cur) });
    app.invalidate();
}

/// Writes `m` into the project as one history step (`Region::Settings` snapshots `ProjectInfo`, so undo restores it).
fn write_metadata(app: &mut App, m: os_release::Metadata) {
    app.state.release.editing = None;
    let json = m.to_store();
    crate::control::edit(&mut app.state, "Release metadata", crate::control::command::Region::Settings, |s| {
        if s.project.info.release_metadata.as_deref() != Some(json.as_str()) {
            s.project.info.release_metadata = Some(json.clone());
        }
    });
    app.state.release.metadata = m;
    sync_preview(&app.state);
    app.state.message = Some("Release metadata saved with the song (undo steps back)".into());
    app.invalidate();
}

fn commit_edit(app: &mut App) {
    let Some(e) = app.state.release.editing.take() else { return };
    let value = if e.field.text.contains('\n') { e.field.text.clone() } else { e.field.text.trim().to_string() };
    let mut m = app.state.release.metadata.clone();
    m.set(&e.key, &value);
    write_metadata(app, m);
}

fn toggle_explicit(app: &mut App) {
    let mut m = app.state.release.metadata.clone();
    m.explicit = !m.explicit;
    write_metadata(app, m);
}

fn tps(s: &State) -> f64 {
    crate::score_log_ui::ticks_per_second(s).max(1.0)
}

fn load_lyrics(app: &mut App) {
    let s = &app.state;
    let lines = s
        .project
        .arrangement()
        .map(|arr| {
            let t = tps(s);
            arr.timeline
                .lyrics
                .iter()
                .filter(|l| !l.text.trim().is_empty())
                .map(|l| os_release::LyricLine { text: l.text.clone(), start: l.start.map(|x| f64::from(x) / t), end: l.end.map(|x| f64::from(x) / t), ..Default::default() })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let title = app.state.release.metadata.title.clone();
    app.state.release.lyrics = os_release::LyricsDoc { title: Some(title).filter(|t| !t.is_empty()), lines, ..Default::default() };
    app.state.release.lyrics_loaded = true;
}

fn base_dir(s: &State) -> PathBuf {
    let dir = crate::data_folder::folder(s).unwrap_or_else(|| crate::track_rec::folder(s)).join("Releases");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn artist_title(s: &State) -> (String, String) {
    let r = &s.release;
    let artist = if r.metadata.artist.trim().is_empty() { "Unknown Artist".to_string() } else { r.metadata.artist.trim().to_string() };
    let title = if r.metadata.title.trim().is_empty() { "Untitled".to_string() } else { r.metadata.title.trim().to_string() };
    (artist, title)
}

fn render_root(s: &State) -> PathBuf {
    let (artist, title) = artist_title(s);
    base_dir(s).join("Rendered").join(crate::playlist::file_safe(&format!("{artist} - {title}")))
}

/// Length of the open song in ticks: the end of its last unmuted clip. `None` when the song has no clips.
pub fn song_end(s: &State) -> Option<u32> {
    let arr = s.project.arrangement()?;
    arr.clips.iter().filter(|c| !c.muted).map(Clip::end).max().filter(|e| *e > 0)
}

fn track_label(s: &State, t: u16) -> String {
    s.project
        .mixer
        .get(usize::from(t))
        .and_then(|m| m.name.clone())
        .filter(|n| !n.trim().is_empty())
        .or_else(|| s.project.channels.iter().find(|c| c.mixer_track == t).and_then(|c| c.name.clone()))
        .unwrap_or_else(|| format!("Track {t}"))
}

fn is_vocal(r: Role) -> bool {
    matches!(r, Role::LeadVocal | Role::BackgroundVocals | Role::AdLibs)
}

fn default_role(s: &State, t: u16) -> Role {
    let name = track_label(s, t).to_ascii_lowercase();
    if name.contains("adlib") || name.contains("ad-lib") {
        Role::AdLibs
    } else if name.contains("backing") || name.contains("bgv") || name.contains("harmon") {
        Role::BackgroundVocals
    } else if name.contains("vocal") || name.contains("vox") || name.contains("lead") || name.contains("voice") {
        Role::LeadVocal
    } else if name.contains("drum") || name.contains("kick") || name.contains("snare") || name.contains("clap") || name.contains("hat") || name.contains("perc") || name.contains("cymbal") {
        Role::Drums
    } else if name.contains("bass") || name.contains("sub") {
        Role::Bass
    } else if name.contains("fx") || name.contains("effect") || name.contains("riser") || name.contains("sweep") {
        Role::Effects
    } else {
        Role::Instruments
    }
}

pub fn role_of(s: &State, t: u16) -> Role {
    s.release.roles.get(&t).copied().unwrap_or_else(|| default_role(s, t))
}

fn set_role(app: &mut App, track: u16, role: Role) {
    app.state.release.roles.insert(track, role);
    app.state.message = Some(format!("Role of {}: {}", track_label(&app.state, track), role.label()));
    app.invalidate();
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    NoLead,
    NoVocals,
    VocalsOnly,
    RoleGroup(&'static str),
    Track(u16),
}

fn apply_filter(p: &mut Project, s: &State, filter: Filter) {
    let roles: Vec<Role> = (0..p.mixer.len()).map(|i| role_of(s, i as u16)).collect();
    let keep: Vec<bool> = (0..p.mixer.len())
        .map(|i| {
            if i == 0 {
                return true;
            }
            let r = roles[i];
            match filter {
                Filter::All => true,
                Filter::NoLead => r != Role::LeadVocal,
                Filter::NoVocals => !is_vocal(r),
                Filter::VocalsOnly => is_vocal(r),
                Filter::RoleGroup(g) => r.folder() == g,
                Filter::Track(t) => i == usize::from(t),
            }
        })
        .collect();
    for (i, m) in p.mixer.iter_mut().enumerate() {
        if i > 0 {
            m.enabled = m.enabled && keep[i];
        }
    }
}

fn deliverable_job(s: &State, d: &os_release::deliverables::Deliverable, id: &str, dir: &Path, name: &str, end: u32) -> crate::export::Job {
    let mut o = crate::export::Options {
        formats: [false, false, false, false],
        wav_depth: if d.bit_depth == Some(16) { 0 } else { 1 },
        dither: d.dither,
        rate: d.sample_rate.unwrap_or(0),
        tail: crate::export::Tail::Cut,
        hq: true,
        split: false,
        playlist_solo: false,
        insert_fx: true,
        master_fx: true,
        markers: false,
        loops: false,
        note_markers: false,
        tempo: false,
        reveal: false,
        channels: 0,
        ..crate::export::Options::default()
    };
    let mut span = end;
    match d.format {
        "mp3" => {
            o.formats = [false, false, true, false];
            o.mp3_kbps = 192;
            o.rate = 44_100;
            let preview_ticks = (tps(s) * 30.0).round().max(1.0) as u32;
            span = end.min(preview_ticks.max(1));
        }
        _ => o.formats = [true, false, false, false],
    }
    let mut j = crate::pattern_render::job(s, dir, name);
    j.options = o;
    j.name = name.to_string();
    j.folder = dir.to_path_buf();
    j.span = Some((0, u64::from(span)));
    j.tempo = (s.project.tick_tempo(s.tempo), f64::from(span) / f64::from(s.project.ppq.max(1)));
    j.markers.clear();
    j.loop_frames = None;
    j.regions.clear();
    j.playlist_solos.clear();
    j.mute_track = None;
    j.practice = None;
    j.capture_tracks = None;
    j.immersive = None;
    j.primary_track = None;
    j.tracks.clear();
    j.stems.clear();
    j.auto_number = false;
    let targets = j.targets();
    j.approved_replacements = targets;
    let _ = id;
    j
}

fn push_task(tasks: &mut Vec<Task>, s: &State, base: &Project, d: &os_release::deliverables::Deliverable, filter: Filter, label: String, package_folder: &'static str, stem: String, end: u32, root: &Path) {
    let mut project = base.clone();
    apply_filter(&mut project, s, filter);
    let job = deliverable_job(s, d, d.id, root, &stem, end);
    tasks.push(Task { id: d.id.to_string(), label, package_folder, job, project, analyze: false });
}

fn filename_stem(s: &State, deliverable: &str) -> String {
    let (artist, title) = artist_title(s);
    let m = &s.release.metadata;
    os_release::deliverables::filename("{artist} - {title} - {deliverable}", &artist, &title, &m.version, deliverable, &m.release_date, "")
}

fn build_tasks(app: &mut App) -> Result<Vec<Task>, String> {
    let s = &app.state;
    let Some(end) = song_end(s) else { return Err("Release: the song has no unmuted clips to render".into()) };
    let root = render_root(s);
    std::fs::create_dir_all(&root).map_err(|e| format!("{}: {e}", root.display()))?;
    let base = crate::rack::play_project(s);
    let mut tasks: Vec<Task> = Vec::new();
    for id in &s.release.selected {
        let Some(d) = os_release::deliverables::find(id) else { continue };
        match d.id {
            "stems" => {
                for role in Role::ALL {
                    let folder = role.folder();
                    let present = (1..base.mixer.len()).any(|t| base.mixer[t].enabled && role_of(s, t as u16).folder() == folder);
                    if present {
                        let label = format!("Stems - {folder}");
                        let stem = filename_stem(s, &label);
                        push_task(&mut tasks, s, &base, d, Filter::RoleGroup(folder), label, "Stems", stem, end, &root);
                    }
                }
            }
            "tracks" => {
                for t in 1..base.mixer.len() {
                    if !base.mixer[t].enabled {
                        continue;
                    }
                    if !s.project.channels.iter().any(|c| usize::from(c.mixer_track) == t && c.enabled) {
                        continue;
                    }
                    let label = format!("Track {:02} {}", t, track_label(s, t as u16));
                    let stem = filename_stem(s, &label);
                    push_task(&mut tasks, s, &base, d, Filter::Track(t as u16), label, "Stems", stem, end, &root);
                }
            }
            _ => {
                let filter = match d.id {
                    "instrumental" | "performance" => Filter::NoVocals,
                    "acapella" => Filter::VocalsOnly,
                    "tv_mix" => Filter::NoLead,
                    _ => Filter::All,
                };
                let stem = filename_stem(s, d.name);
                push_task(&mut tasks, s, &base, d, filter, d.name.to_string(), d.folder, stem, end, &root);
            }
        }
    }
    app.state.release.render_dir = Some(root.display().to_string());
    if tasks.is_empty() {
        return Err("Release: select at least one deliverable to render".into());
    }
    Ok(tasks)
}

fn next_task(app: &mut App) {
    let Some(task) = app.release_queue.pop() else {
        app.state.release.rendering = false;
        app.state.release.queue_len = 0;
        app.state.release.progress = 0.0;
        app.release_active = None;
        if !app.state.release.analysis_pending {
            app.state.message = Some(format!("Release render finished: {} file(s) ready", app.state.release.rendered.len()));
        }
        app.invalidate();
        return;
    };
    app.release_active = Some(task.clone());
    app.state.release.rendering = true;
    app.state.release.queue_len = app.release_queue.len() + 1;
    app.state.release.progress = 0.0;
    app.state.message = Some(if task.analyze { "Rendering the song for analysis...".into() } else { format!("Rendering {}...", task.label) });
    app.start_export_of(task.job.clone(), task.project.clone(), true);
    if app.export.is_none() && app.state.playlist.vocal.pending_output.is_none() {
        app.release_active = None;
        app.release_queue.clear();
        app.state.release.rendering = false;
        app.state.release.queue_len = 0;
        app.state.message = Some("Release: the render could not start (another export is running)".into());
    }
    app.invalidate();
}

fn render_selected(app: &mut App) {
    if app.export.is_some() || app.release_active.is_some() || app.state.release.rendering {
        app.state.message = Some("Release: another render is running".into());
        app.invalidate();
        return;
    }
    match build_tasks(app) {
        Ok(mut tasks) => {
            if tasks.is_empty() {
                app.invalidate();
                return;
            }
            tasks.reverse();
            app.release_queue = tasks;
            app.state.release.rendering = true;
            app.state.release.cancel_requested = false;
            app.state.release.queue_len = app.release_queue.len();
            app.state.release.progress = 0.0;
            next_task(app);
        }
        Err(e) => {
            app.state.message = Some(e);
            app.invalidate();
        }
    }
}

fn cancel_render(app: &mut App) {
    app.release_queue.clear();
    app.state.release.cancel_requested = true;
    if app.export.is_some() {
        app.export_cancel.store(true, std::sync::atomic::Ordering::Release);
        app.state.message = Some("Cancelling the Release render...".into());
    } else {
        app.release_active = None;
        app.state.release.rendering = false;
        app.state.release.queue_len = 0;
        app.state.release.progress = 0.0;
        app.state.release.cancel_requested = false;
        app.state.message = Some("Release render cancelled; the song was not changed".into());
    }
    app.invalidate();
}

fn spawn_worker(app: &mut App, f: impl FnOnce() -> Done + Send + 'static, on_panic: impl FnOnce() -> Done + Send + 'static) {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_else(|_| on_panic());
        let _ = tx.send(done);
    });
    app.release_workers.push(rx);
}

fn start_analysis_worker(app: &mut App, path: PathBuf) {
    let source = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string());
    let fallback_source = source.clone();
    app.state.release.analysis_pending = true;
    app.state.message = Some(format!("Analysing {}...", source));
    spawn_worker(
        app,
        move || {
            let result = match std::fs::read(&path) {
                Ok(bytes) => match os_release::analysis::read_wav(&bytes) {
                    Ok(audio) => Ok(os_release::analyze(&audio)),
                    Err(e) => Err(format!("{}: {e}", path.display())),
                },
                Err(e) => Err(format!("Could not read {}: {e}", path.display())),
            };
            Done::Analysis { source, result }
        },
        move || Done::Analysis { source: fallback_source, result: Err("Analysis worker failed".into()) },
    );
    app.invalidate();
}

/// Analyse a file the user picked (`RelAct::PickAnalysisFile`), on a worker thread.
pub fn analyze_file(app: &mut App, path: PathBuf) {
    start_analysis_worker(app, path);
}

fn analyze(app: &mut App) {
    if app.state.release.analysis_pending {
        app.state.message = Some("Release: an analysis is already running".into());
        app.invalidate();
        return;
    }
    if let Some(pick) = app.state.release.analysis_pick.clone() {
        analyze_file(app, PathBuf::from(pick));
        return;
    }
    if app.export.is_some() || app.release_active.is_some() || app.state.release.rendering {
        app.state.message = Some("Release: another render is running".into());
        app.invalidate();
        return;
    }
    let s = &app.state;
    let Some(end) = song_end(s) else {
        app.state.message = Some("Release analysis: the song has no unmuted clips to render (or choose a file to analyse)".into());
        app.invalidate();
        return;
    };
    let Some(d) = os_release::deliverables::find("distribution_master") else { return };
    let root = render_root(s).join("Analysis");
    if let Err(e) = std::fs::create_dir_all(&root) {
        app.state.message = Some(format!("Release analysis: {}: {e}", root.display()));
        app.invalidate();
        return;
    }
    let base = crate::rack::play_project(s);
    let job = deliverable_job(s, d, d.id, &root, "Song master", end);
    let task = Task { id: "analysis".into(), label: "Analysis master".into(), package_folder: "Masters", job, project: base, analyze: true };
    app.release_queue.clear();
    app.release_queue.push(task);
    app.state.release.rendering = true;
    app.state.release.cancel_requested = false;
    app.state.release.queue_len = 1;
    next_task(app);
}

fn pick_analysis_file(app: &mut App) {
    use crate::filedlg::{FileDlg, Mode};
    let start = crate::data_folder::folder(&app.state).unwrap_or_else(|| crate::track_rec::folder(&app.state));
    let dlg = FileDlg::new(Mode::Open, "Choose a master audio file to analyse", "release", crate::dialog::Then::ReleaseAnalysisFile)
        .filter("WAV audio", &["wav"])
        .start((start.is_dir()).then_some(start).as_deref());
    app.file_dialog(dlg);
}

pub fn set_package_parent(app: &mut App, dir: PathBuf) {
    app.state.release.package_parent = Some(dir.display().to_string());
    app.state.message = Some(format!("Release package destination: {}", dir.display()));
    app.invalidate();
}

fn choose_package_dir(app: &mut App) {
    use crate::filedlg::{FileDlg, Mode};
    let start = crate::data_folder::folder(&app.state).unwrap_or_else(|| crate::track_rec::folder(&app.state));
    let dlg = FileDlg::new(Mode::Folder, "Choose where the release package goes", "release-package", crate::dialog::Then::ReleasePackageDir)
        .start((start.is_dir()).then_some(start).as_deref());
    app.file_dialog(dlg);
}

fn find_artwork(app: &mut App) {
    use crate::filedlg::{FileDlg, Mode};
    let start = crate::data_folder::folder(&app.state).unwrap_or_else(|| crate::track_rec::folder(&app.state));
    let dlg = FileDlg::new(Mode::Open, "Choose artwork (PNG or JPEG)", "release-artwork", crate::dialog::Then::ReleaseArtwork)
        .filter("PNG or JPEG image", &["png", "jpg", "jpeg"])
        .start((start.is_dir()).then_some(start).as_deref());
    app.file_dialog(dlg);
}

/// The artwork file the user picked (`Then::ReleaseArtwork`): read and inspect it on a worker thread.
pub fn artwork_chosen(app: &mut App, path: PathBuf) {
    if app.state.release.artwork_busy {
        app.state.message = Some("Release: an artwork job is already running".into());
        app.invalidate();
        return;
    }
    let source = path.display().to_string();
    let fallback_source = source.clone();
    app.state.release.artwork_busy = true;
    app.state.message = Some(format!("Reading artwork {source}..."));
    spawn_worker(
        app,
        move || {
            let result = match std::fs::read(&path) {
                Ok(bytes) => match os_release::inspect_artwork(&bytes) {
                    Ok(info) => Ok((info, bytes)),
                    Err(e) => Err(format!("{}: {e}", path.display())),
                },
                Err(e) => Err(format!("Could not read {}: {e}", path.display())),
            };
            Done::Artwork { source, result }
        },
        move || Done::Artwork { source: fallback_source, result: Err("Artwork worker failed".into()) },
    );
    app.invalidate();
}

/// The cover of the song: a picture of AQUILA's, or the file that was chosen.
pub(crate) fn cover(s: &State) -> Option<Cover> {
    let own = !s.release.artwork_bytes.is_empty();
    match Cover::read(&s.release.metadata.cover) {
        Some(Cover { picture: None, .. }) if !own => None,
        None if own => Some(Cover { picture: None, look: Look::Bare }),
        said => said,
    }
}

/// It stays with the song, as its title does.
fn set_cover(app: &mut App, cover: Cover) {
    let said = app.state.message.take();
    let m = os_release::Metadata { cover: cover.write(), ..app.state.release.metadata.clone() };
    let editing = app.state.release.editing.take();
    write_metadata(app, m);
    (app.state.message, app.state.release.editing) = (said, editing);
}

/// What a cover is made of, for a thread that has the time.
struct ToMake { cover: Cover, own: Vec<u8>, title: String, artist: String }

impl ToMake {
    fn of(s: &State) -> Option<ToMake> {
        let r = &s.release;
        cover(s).map(|cover| ToMake { cover, own: if cover.picture.is_none() { r.artwork_bytes.clone() } else { Vec::new() }, title: r.metadata.title.clone(), artist: r.metadata.artist.clone() })
    }

    fn square(&self, size: u32) -> Option<tiny_skia::Pixmap> {
        let photo = self.cover.picture.map_or(self.own.as_slice(), |k| crate::covers::PHOTOS[k]);
        Some(crate::covers::make(crate::covers::square(photo, size)?, (&self.title, 1.0), (&self.artist, 1.0), self.cover.look).px)
    }

    fn jpeg(&self, size: u32, quality: u8) -> Result<Vec<u8>, String> {
        let px = self.square(size).ok_or("Artwork could not be decoded (PNG or JPEG)")?;
        let rgb: Vec<u8> = px.data().as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
        os_release::artwork::encode_jpeg(size, size, &rgb, quality)
    }
}

fn cycle_artwork_size(app: &mut App) {
    let r = &mut app.state.release;
    r.artwork_size_idx = (r.artwork_size_idx + 1) % ARTWORK_SIZES.len();
    app.state.message = Some(format!("Artwork export size: {s}x{s} (square crop, centre)", s = ARTWORK_SIZES[r.artwork_size_idx]));
    app.invalidate();
}

fn artwork_quality(app: &mut App, delta: i8) {
    let r = &mut app.state.release;
    r.artwork_quality = (i16::from(r.artwork_quality) + i16::from(delta) * 5).clamp(20, 100) as u8;
    app.state.message = Some(format!("Artwork JPEG quality: {}", r.artwork_quality));
    app.invalidate();
}

fn export_artwork(app: &mut App, format: u8) {
    if app.state.release.artwork_busy {
        app.state.message = Some("Release: an artwork job is already running".into());
        app.invalidate();
        return;
    }
    let Some(made) = ToMake::of(&app.state) else {
        app.state.message = Some("Release: choose a cover first".into());
        app.invalidate();
        return;
    };
    let s = &app.state;
    let size = ARTWORK_SIZES[s.release.artwork_size_idx.min(ARTWORK_SIZES.len() - 1)];
    let quality = s.release.artwork_quality;
    let stem = match made.cover.picture {
        None => s.release.artwork_path.as_ref().and_then(|p| Path::new(p).file_stem()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "cover".into()),
        Some(_) => { let words: Vec<&str> = [made.artist.trim(), made.title.trim()].into_iter().filter(|w| !w.is_empty()).collect(); if words.is_empty() { "cover".into() } else { words.join(" - ") } }
    };
    let dir = base_dir(s).join("Artwork");
    let ext = if format == 1 { "jpg" } else { "png" };
    let safe = crate::playlist::file_safe(&stem);
    let path = dir.join(format!("{safe} - {size}.{ext}"));
    let label = if format == 1 { "JPEG" } else { "PNG" };
    app.state.release.artwork_busy = true;
    app.state.message = Some(format!("Exporting artwork {label} {size}×{size} on a worker thread..."));
    spawn_worker(
        app,
        move || {
            let result = (|| -> Result<String, String> {
                std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
                let file = if format == 1 {
                    made.jpeg(size, quality)?
                } else {
                    made.square(size).ok_or("Artwork could not be decoded (PNG or JPEG)")?.encode_png().map_err(|e| format!("PNG encode: {e}"))?
                };
                std::fs::write(&path, file).map_err(|e| format!("{}: {e}", path.display()))?;
                Ok(path.display().to_string())
            })();
            Done::ArtworkExport(result)
        },
        || Done::ArtworkExport(Err("Artwork export worker failed".into())),
    );
    app.invalidate();
}

struct PackageInput {
    parent: PathBuf,
    metadata: os_release::Metadata,
    lyrics: os_release::LyricsDoc,
    artwork_bytes: Vec<u8>,
    artwork_name: String,
    analysis: Option<os_release::Analysis>,
    analysis_source: String,
    rendered: Vec<RenderedFile>,
    notes: Vec<String>,
}

fn audio_lines(input: &PackageInput) -> Vec<String> {
    input
        .analysis
        .as_ref()
        .map(|a| {
            vec![
                format!("Source: {}", input.analysis_source),
                format!("Integrated loudness: {:.2} LUFS", a.integrated_lufs),
                format!("Short-term loudness max: {:.2} LUFS, min: {:.2} LUFS", a.short_term_max_lufs, a.short_term_min_lufs),
                format!("Momentary loudness max: {:.2} LUFS", a.momentary_max_lufs),
                format!("Loudness range: {:.2} LU", a.loudness_range_lu),
                format!("True peak: {:.2} dBTP, sample peak: {:.2} dBFS", a.true_peak_db, a.sample_peak_db),
                format!("RMS: {:.2} dBFS, crest: {:.2} dB", a.rms_db, a.crest_db),
                format!("Stereo correlation: {:.2}, balance: {:.2}, mono loss: {:.2} dB", a.stereo_correlation, a.stereo_balance, a.mono_loss_db),
                format!("Sample rate: {} Hz, bit depth: {}-bit", a.sample_rate, a.bit_depth),
                format!("Warnings: {}", if a.warnings.is_empty() { "none".to_string() } else { a.warnings.iter().map(|w| w.text.clone()).collect::<Vec<_>>().join("; ") }),
            ]
        })
        .unwrap_or_default()
}

fn build_package(app: &mut App) {
    let Some(parent) = app.state.release.package_parent.clone().map(PathBuf::from) else {
        app.state.message = Some("Release: choose the destination folder for the package first".into());
        app.invalidate();
        return;
    };
    if app.state.release.package_busy {
        app.state.message = Some("Release: the package is being written".into());
        app.invalidate();
        return;
    }
    let s = &app.state;
    let (artist, title) = artist_title(s);
    // A file as it was chosen goes into the package as it is; a cover with words on it is made there.
    let made = ToMake::of(s).filter(|made| made.cover.picture.is_some() || made.cover.look != Look::Bare);
    let artwork_name = if made.is_some() { "cover.jpg".into() } else {
        s.release.artwork_path.as_ref().and_then(|p| Path::new(p).file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_else(|| "cover.png".into())
    };
    let input = PackageInput {
        parent,
        metadata: s.release.metadata.clone(),
        lyrics: s.release.lyrics.clone(),
        artwork_bytes: s.release.artwork_bytes.clone(),
        artwork_name,
        analysis: s.release.analysis.clone(),
        analysis_source: s.release.analysis_source.clone(),
        rendered: s.release.rendered.clone(),
        notes: s.release.qc.clone(),
    };
    let _ = (artist, title);
    app.state.release.package_busy = true;
    app.state.message = Some("Writing the release package on a worker thread...".into());
    spawn_worker(
        app,
        move || {
            let mut input = input;
            if let Some(made) = made {
                match made.jpeg(ARTWORK_SIZES[0], 92) { Ok(file) => input.artwork_bytes = file, Err(e) => return Done::Package(Err(e)) }
            }
            Done::Package(package_worker(input))
        },
        || Done::Package(Err("Release package worker failed".into())),
    );
    app.invalidate();
}

fn package_worker(input: PackageInput) -> Result<PackageDone, String> {
    let artist = if input.metadata.artist.trim().is_empty() { "Unknown Artist".to_string() } else { input.metadata.artist.clone() };
    let title = if input.metadata.title.trim().is_empty() { "Untitled".to_string() } else { input.metadata.title.clone() };
    let mut pkg = os_release::ReleasePackage::new(&artist, &title);
    let mut missing_rendered: Vec<String> = Vec::new();
    // Only audio that Release rendered from the song. Raw channel samples are never put in a package.
    for f in &input.rendered {
        match std::fs::read(&f.path) {
            Ok(bytes) => pkg.add(f.folder, &f.name, bytes),
            Err(e) => missing_rendered.push(format!("Missing rendered file {} ({}): {e}", f.path.display(), f.label)),
        }
    }
    for n in &input.notes {
        pkg.report_lines.push(n.clone());
    }
    if input.rendered.is_empty() {
        pkg.report_lines.push("Missing media: no deliverables were rendered from the song; render deliverables before packaging".into());
    }
    for n in &missing_rendered {
        pkg.report_lines.push(n.clone());
    }
    let lines = audio_lines(&input);
    pkg.add_text("Lyrics", "lyrics.lrc", &input.lyrics.export(os_release::LyricFormat::Lrc));
    pkg.add_text("Lyrics", "lyrics.ttml", &input.lyrics.export(os_release::LyricFormat::Ttml));
    pkg.add_text("Lyrics", "lyrics.txt", &input.lyrics.export(os_release::LyricFormat::Txt));
    pkg.add_text("Metadata", "metadata.json", &input.metadata.to_json());
    pkg.add_text("Metadata", "metadata.csv", &input.metadata.to_csv());
    pkg.add_text("Metadata", "metadata.txt", &input.metadata.to_text());
    if !input.artwork_bytes.is_empty() {
        pkg.add("Artwork", &input.artwork_name, input.artwork_bytes.clone());
    }
    let mut qc = pkg.qc(&["Masters", "Lyrics", "Metadata", "Reports", "Checksums"]);
    if input.rendered.is_empty() {
        qc.push("Missing media: no deliverables were rendered from the song; render deliverables before packaging".into());
    }
    qc.extend(missing_rendered);
    for m in input.metadata.validate() {
        qc.push(format!("Metadata: {m}"));
    }
    for m in input.lyrics.validate() {
        qc.push(format!("Lyrics: {m}"));
    }
    if let Some(a) = &input.analysis {
        for w in &a.warnings {
            let at = w.at_secs.map(|t| format!(" at {t:.2} s")).unwrap_or_default();
            qc.push(format!("Audio warning{at}: {}", w.text));
        }
    }
    let info = os_release::inspect_artwork(&input.artwork_bytes).ok();
    if let Some(art) = &info {
        for w in art.warnings() {
            qc.push(format!("Artwork: {w}"));
        }
    } else {
        qc.push("Artwork: no artwork loaded".into());
    }
    for l in &qc {
        pkg.report_lines.push(l.clone());
    }
    let (root, zip_path) = pkg.write_with_zip(&input.parent, &lines)?;
    let files = pkg.files.len();
    Ok(PackageDone { root, zip: zip_path, files, qc })
}

fn write_unique(dir: &Path, name: &str, text: &str) -> std::io::Result<PathBuf> {
    use std::io::Write;
    let (stem, ext) = match name.split_once('.') {
        Some((s, e)) => (s, format!(".{e}")),
        None => (name, String::new()),
    };
    for n in 1u32.. {
        let candidate = if n == 1 {
            dir.join(name)
        } else {
            dir.join(format!("{stem} ({n}){ext}"))
        };
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&candidate) {
            Ok(mut f) => {
                f.write_all(text.as_bytes())?;
                f.flush()?;
                return Ok(candidate);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

fn export_metadata(app: &mut App, kind: u8) {
    let dir = base_dir(&app.state);
    let m = app.state.release.metadata.clone();
    let (name, text) = match kind { 0 => ("metadata.json", m.to_json()), 1 => ("metadata.csv", m.to_csv()), _ => ("metadata.txt", m.to_text()) };
    match write_unique(&dir, name, &text) {
        Ok(path) => app.state.message = Some(format!("Wrote {}", path.display())),
        Err(e) => app.state.message = Some(format!("Could not write {}: {e}", dir.join(name).display())),
    }
    app.invalidate();
}

fn export_lyrics(app: &mut App, kind: u8) {
    let dir = base_dir(&app.state);
    let d = app.state.release.lyrics.clone();
    let formats = [
        (os_release::LyricFormat::Txt, "lyrics.txt"),
        (os_release::LyricFormat::Lrc, "lyrics.lrc"),
        (os_release::LyricFormat::EnhancedLrc, "lyrics.enhanced.lrc"),
        (os_release::LyricFormat::Srt, "lyrics.srt"),
        (os_release::LyricFormat::Vtt, "lyrics.vtt"),
        (os_release::LyricFormat::Ttml, "lyrics.ttml"),
    ];
    let (fmt, name) = formats[(kind as usize).min(formats.len() - 1)];
    match write_unique(&dir, name, &d.export(fmt)) {
        Ok(path) => app.state.message = Some(format!("Wrote {}", path.display())),
        Err(e) => app.state.message = Some(format!("Could not write {}: {e}", dir.join(name).display())),
    }
    app.invalidate();
}

pub fn act(app: &mut App, a: RelAct) {
    match a {
        RelAct::Open => open(app),
        RelAct::Close => {
            app.state.release.open = false;
            app.invalidate();
        }
        RelAct::Tab(i) => {
            app.state.release.tab = i.min(TABS.len() - 1);
            app.invalidate();
        }
        RelAct::ReadProject => {
            read_project(app);
            app.state.message = Some("Release metadata read from the project".into());
            app.invalidate();
        }
        RelAct::Analyze => analyze(app),
        RelAct::PickAnalysisFile => pick_analysis_file(app),
        RelAct::Profile(i) => {
            let p = os_release::preview::PROFILES.get(i).cloned().unwrap_or_else(|| os_release::preview::PROFILES[0].clone());
            app.state.release.preview.target_lufs = p.target_lufs;
            app.state.release.preview.ceiling_dbtp = p.ceiling_dbtp;
            app.state.message = Some(format!("{}: {}", p.name, p.note));
            app.invalidate();
        }
        RelAct::Normalize(on) => {
            app.state.release.preview.normalized = on;
            app.state.message = Some(if on { "Streaming preview: normalized monitoring (estimated, non-destructive)".into() } else { "Streaming preview: original".into() });
            app.invalidate();
        }
        RelAct::Mono => {
            app.state.release.preview.mono = !app.state.release.preview.mono;
            app.invalidate();
        }
        RelAct::Small => {
            app.state.release.preview.small_speaker = !app.state.release.preview.small_speaker;
            app.invalidate();
        }
        RelAct::ToggleDeliverable(i) => {
            if let Some(d) = DELIVERABLES.get(i) {
                let id = d.id.to_string();
                if let Some(pos) = app.state.release.selected.iter().position(|x| *x == id) {
                    app.state.release.selected.remove(pos);
                } else {
                    app.state.release.selected.push(id);
                }
            }
            app.invalidate();
        }
        RelAct::EditField(key) => begin_edit(app, &key),
        RelAct::ToggleExplicit => toggle_explicit(app),
        RelAct::RenderSelected => render_selected(app),
        RelAct::CancelRender => cancel_render(app),
        RelAct::SetRole(track, idx) => {
            let role = Role::ALL[idx.min(Role::ALL.len() - 1)];
            set_role(app, track, role);
        }
        RelAct::CycleRole(track) => {
            let cur = role_of(&app.state, track);
            let pos = Role::ALL.iter().position(|r| *r == cur).unwrap_or(0);
            let next = Role::ALL[(pos + 1) % Role::ALL.len()];
            set_role(app, track, next);
        }
        RelAct::BuildPackage => build_package(app),
        RelAct::ChoosePackageDir => choose_package_dir(app),
        RelAct::ExportMetadata(kind) => export_metadata(app, kind),
        RelAct::ExportLyrics(kind) => export_lyrics(app, kind),
        RelAct::ValidateLyrics => {
            let v = app.state.release.lyrics.validate();
            app.state.message = Some(if v.is_empty() { "Lyrics: no timing problems found".into() } else { format!("Lyrics: {}", v.join("; ")) });
            app.invalidate();
        }
        RelAct::FindArtwork => find_artwork(app),
        RelAct::Cover(k) => {
            let look = cover(&app.state).map_or(Look::Big, |c| c.look);
            set_cover(app, Cover { picture: Some(k), look: if look == Look::Bare { Look::Big } else { look } });
        }
        RelAct::CoverLook(look) => if let Some(now) = cover(&app.state) { set_cover(app, Cover { look, ..now }); },
        RelAct::CycleArtworkSize => cycle_artwork_size(app),
        RelAct::ArtworkQuality(delta) => artwork_quality(app, delta),
        RelAct::ExportArtwork(format) => export_artwork(app, format),
        RelAct::OpenProjectInfo => {
            app.state.release.open = false;
            app.act(Action::Settings(crate::views::settings::SAct::Number("release")));
            app.invalidate();
        }
    }
    sync_preview(&app.state);
}

/// Estimated preview gain for the analysed audio under the current preview settings.
pub fn estimate(s: &State) -> Option<os_release::preview::PreviewEstimate> {
    let a = s.release.analysis.as_ref()?;
    Some(os_release::preview::estimate(a.integrated_lufs, a.true_peak_db, s.release.preview.target_lufs, s.release.preview.ceiling_dbtp))
}

/// The one live-preview switch every playback engine reads (`transport` sets it on its engines).
pub fn preview_switch() -> std::sync::Arc<os_engine::release_preview::Switch> {
    static SWITCH: std::sync::OnceLock<std::sync::Arc<os_engine::release_preview::Switch>> = std::sync::OnceLock::new();
    SWITCH.get_or_init(|| std::sync::Arc::new(os_engine::release_preview::Switch::default())).clone()
}

/// Pushes the Release preview settings into the live switch: normalized gain (estimate) and ceiling only when
/// Normalized is on, mono and small speaker whenever they are on. The song and the export path are never changed.
pub fn sync_preview(s: &State) {
    let p = &s.release.preview;
    let (gain, ceiling) = if p.normalized {
        match estimate(s) {
            Some(e) => (e.effective_gain_db as f32, p.ceiling_dbtp as f32),
            None => (0.0, 0.0),
        }
    } else {
        (0.0, 0.0)
    };
    preview_switch().set(gain, ceiling, p.mono, p.small_speaker);
}

/// Follows Release's background workers (analysis and package writing). Called from `App::tick`.
pub fn tick(app: &mut App) {
    // Closed and idle: return at once.
    if !app.state.release.open
        && app.release_workers.is_empty()
        && app.export.is_none()
        && !app.state.release.rendering
        && !app.state.release.analysis_pending
        && !app.state.release.package_busy
        && !app.state.release.artwork_busy
    {
        return;
    }
    let mut finished: Vec<Done> = Vec::new();
    let mut i = 0;
    while i < app.release_workers.len() {
        match app.release_workers[i].try_recv() {
            Ok(done) => {
                finished.push(done);
                app.release_workers.swap_remove(i);
            }
            Err(TryRecvError::Empty) => i += 1,
            Err(TryRecvError::Disconnected) => {
                app.release_workers.swap_remove(i);
            }
        }
    }
    for done in finished {
        match done {
            Done::Analysis { source, result } => {
                app.state.release.analysis_pending = false;
                match result {
                    Ok(a) => {
                        app.state.release.analysis_source = source.clone();
                        app.state.message = Some(format!("Analysed {} ({:.1} s): {:.1} LUFS, {:.1} dBTP", source, a.duration_secs, a.integrated_lufs, a.true_peak_db));
                        app.state.release.analysis = Some(a);
                    }
                    Err(e) => app.state.message = Some(format!("Analysis failed: {e}")),
                }
                sync_preview(&app.state);
                app.invalidate();
            }
            Done::Artwork { source, result } => {
                app.state.release.artwork_busy = false;
                match result {
                    Ok((info, bytes)) => {
                        let msg = format!("Artwork {}×{} ({}){}", info.width, info.height, info.color_space, if info.is_square() { "" } else { " — not square; square crop on export" });
                        app.state.release.artwork = Some(info);
                        app.state.release.artwork_path = Some(source);
                        app.state.release.artwork_bytes = bytes;
                        set_cover(app, Cover { picture: None, look: Look::Bare });
                        app.state.message = Some(msg);
                    }
                    Err(e) => app.state.message = Some(e),
                }
                app.invalidate();
            }
            Done::ArtworkExport(result) => {
                app.state.release.artwork_busy = false;
                match result {
                    Ok(path) => {
                        if !app.state.release.artwork_exports.contains(&path) {
                            app.state.release.artwork_exports.push(path.clone());
                        }
                        app.state.message = Some(format!("Artwork exported: {path}"));
                    }
                    Err(e) => app.state.message = Some(format!("Artwork export failed: {e}")),
                }
                app.invalidate();
            }
            Done::Package(result) => {
                app.state.release.package_busy = false;
                match result {
                    Ok(done) => {
                        if crate::journey::on() { crate::story::packaged(&app.state); }
                        app.state.release.package_dir = Some(done.root.display().to_string());
                        app.state.release.qc = done.qc;
                        app.state.message = Some(format!(
                            "Release package written: {} ({} files, QC notes: {}, zip: {})",
                            done.root.display(),
                            done.files,
                            app.state.release.qc.len(),
                            done.zip.file_name().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default()
                        ));
                    }
                    Err(e) => app.state.message = Some(format!("Could not write release package: {e}")),
                }
                app.invalidate();
            }
        }
    }
    // Keep the panel in step with undo/redo of the project's release metadata.
    if app.state.release.editing.is_none() {
        let base = app.state.project.info.release_metadata.as_deref().and_then(os_release::Metadata::from_store).unwrap_or_else(|| project_metadata(&app.state));
        if base != app.state.release.metadata {
            app.state.release.metadata = base;
            app.invalidate();
        }
    }
    // Mirror the running export's progress for the Release panel.
    let progress = app.export.as_ref().map(|(_, p)| *p).unwrap_or(0.0);
    if app.state.release.rendering && (app.state.release.progress - progress).abs() > 0.001 {
        app.state.release.progress = progress;
        app.invalidate();
    }
}

impl App {
    /// Keys while a Release metadata field is being edited: Enter accepts into the project, Escape cancels, every
    /// other key goes to the text field.
    pub(crate) fn release_key(&mut self, key: &winit::keyboard::Key, ctrl: bool, alt: bool) -> bool {
        use winit::keyboard::{Key, NamedKey};
        if self.state.release.editing.is_none() {
            return false;
        }
        if !self.state.release.open {
            self.state.release.editing = None;
            return false;
        }
        match key {
            Key::Named(NamedKey::Escape) => {
                self.state.release.editing = None;
                self.invalidate();
                return true;
            }
            Key::Named(NamedKey::Enter) => {
                commit_edit(self);
                return true;
            }
            _ => {}
        }
        if let Some(e) = self.state.release.editing.as_mut() {
            e.field.key_mod(key, ctrl, alt, self.shift);
        }
        self.invalidate();
        true
    }

    /// A Release render's export has finished (`App::export_tick`): record its files, or analyse the rendered
    /// master, then start the next task. The song itself is never changed.
    pub(crate) fn release_render_done(&mut self, task: Task, r: Result<(f64, Vec<PathBuf>), String>) {
        let cancelled = self.state.release.cancel_requested;
        let aborted = matches!(&r, Err(e) if e.starts_with(crate::export::ABORTED));
        self.release_active = None;
        if cancelled || aborted {
            self.release_queue.clear();
            self.state.release.rendering = false;
            self.state.release.cancel_requested = false;
            self.state.release.queue_len = 0;
            self.state.release.progress = 0.0;
            self.state.release.analysis_pending = false;
            self.state.message = Some("Release render cancelled; the song was not changed".into());
            self.invalidate();
            return;
        }
        match r {
            Ok((_, files)) => {
                if task.analyze {
                    if let Some(f) = files.iter().find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav"))).or_else(|| files.first()) {
                        start_analysis_worker(self, f.clone());
                    }
                    next_task(self);
                } else {
                    for path in files {
                        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        self.state.release.rendered.retain(|x| x.path != path);
                        self.state.release.rendered.push(RenderedFile {
                            deliverable: task.id.clone(),
                            label: task.label.clone(),
                            folder: task.package_folder,
                            name,
                            path,
                        });
                    }
                    next_task(self);
                }
            }
            Err(e) => {
                self.release_queue.clear();
                self.state.release.rendering = false;
                self.state.release.queue_len = 0;
                self.state.release.progress = 0.0;
                self.state.release.analysis_pending = false;
                self.state.message = Some(format!("Release render failed ({}): {e}", task.label));
                self.invalidate();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use os_model::ClipSource;

    fn test_app() -> App {
        let mut app = App::new(None);
        app.plugins.effects = crate::plugins::builtin_effects();
        let _ = crate::settings_file::write("release_test", "");
        app
    }

    /// An app with a rendered song: one audio-clip channel on insert 1 playing a tone, a clip in the playlist.
    fn song_app(tag: &str) -> (App, PathBuf) {
        let mut app = App::new(None);
        app.plugins.effects = crate::plugins::builtin_effects();
        app.state.session.project = crate::locked::Locked::new(crate::app::test_project());
        app.state.tempo = 120.0;
        app.state.song_mode = true;
        let dir = std::env::temp_dir().join(format!("aquila-release-song-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let wav = dir.join("RawSample.wav");
        let audio: Vec<_> = (0..22050).flat_map(|i| {
            let v = (i as f32 * 0.05).sin() * 0.15;
            [v, v * 0.7]
        }).collect();
        os_engine::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 44100, &audio).unwrap();
        app.state.project.data_folder = Some(os_model::DataFolder { choice: os_model::DataFolder::SPECIFIED, folder: crate::data_folder::folder_text(&dir) });
        let ch = &mut app.state.project.channels[0];
        ch.kind = os_model::ChannelKind::AudioClip;
        ch.sample_path = Some(wav.to_string_lossy().into_owned());
        ch.mixer_track = 1;
        ch.sound.sampler_flags = Some(os_model::ChannelSound::AUDIO_CLIP_FLAGS);
        app.state.project.mixer[1].name = Some("Lead Vox".into());
        crate::playlist::arr_mut(&mut app.state).clips.push(Clip::new(0, 96, 0, ClipSource::Channel(0)));
        let _ = crate::settings_file::write("release_test", "");
        (app, dir)
    }

    fn finish_release(app: &mut App) {
        let t0 = std::time::Instant::now();
        while app.export.is_some() || app.state.release.rendering || app.state.release.analysis_pending || app.state.release.package_busy || app.state.release.artwork_busy || !app.release_workers.is_empty() {
            assert!(t0.elapsed().as_secs() < 120, "Release render did not finish: {:?}", app.state.message);
            app.export_tick();
            tick(app);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn release_panel_opens_syncs_metadata_and_has_eight_tabs() {
        let mut app = test_app();
        app.state.project.info.title = Some("My Song".into());
        app.state.project.info.author = Some("My Artist".into());
        open(&mut app);
        assert!(app.state.release.open);
        assert_eq!(app.state.release.metadata.title, "My Song");
        assert_eq!(app.state.release.metadata.artist, "My Artist");
        assert!(app.state.release.metadata.release_date.is_empty(), "release date starts empty");
        assert_eq!(TABS.len(), 8);
        assert!(app.state.release.metadata.validate().is_empty());
        for i in 0..TABS.len() {
            act(&mut app, RelAct::Tab(i));
            assert_eq!(app.state.release.tab, i);
        }
        act(&mut app, RelAct::Close);
        assert!(!app.state.release.open);
    }

    struct Tone { l: f32, r: f32 }
    impl os_engine::engine::MixerInput for Tone {
        fn render(&mut self, _: u32, tracks: &mut [Vec<f32>]) {
            for i in (0..tracks[1].len()).step_by(2) {
                tracks[1][i] = self.l;
                tracks[1][i + 1] = self.r;
            }
        }
    }

    fn play_buffers(switch: Option<&std::sync::Arc<os_engine::release_preview::Switch>>, frames: usize) -> Vec<f32> {
        let mut p = crate::app::test_project();
        p.channels.clear();
        let mut lib = os_engine::SampleLibrary::default();
        let mut e = os_engine::Engine::new(&p, &mut lib, 48_000, os_engine::PlayMode::Song);
        if let Some(sw) = switch { e.set_release_preview(sw.clone()); }
        e.clear_schedule();
        e.set_awake(true);
        e.set_mixer_input(Box::new(Tone { l: 0.2, r: 0.05 }));
        let mut out = vec![0.0f32; frames * 2];
        e.process(&mut out);
        out
    }

    #[test]
    fn preview_is_heard_on_playback_and_exports_stay_as_the_master() {
        use os_engine::release_preview::Switch;
        let plain = play_buffers(None, 4096);
        assert!(plain.chunks_exact(2).any(|f| f[0].abs() > 0.01), "the test tone is heard");
        // Mono fold-down: left and right become equal in playback.
        let mono = std::sync::Arc::new(Switch::default());
        mono.set(0.0, 0.0, true, false);
        let heard = play_buffers(Some(&mono), 4096);
        for (a, b) in heard.chunks_exact(2).zip(plain.chunks_exact(2)) {
            assert!((a[0] - a[1]).abs() < 1e-5, "mono playback is equal in both channels");
            assert!((a[0] - 0.5 * (b[0] + b[1])).abs() < 1e-4, "mono is the fold-down of the master");
        }
        // Normalized gain: +6.02 dB doubles the playback level.
        let gain = std::sync::Arc::new(Switch::default());
        gain.set(6.0206, 0.0, false, false);
        let loud = play_buffers(Some(&gain), 4096);
        let (i, a) = plain.iter().enumerate().skip(200).find(|(_, v)| v.abs() > 0.01).unwrap();
        assert!((loud[i] / a - 2.0).abs() < 0.05, "preview gain is heard: {} vs {a}", loud[i]);
        // Small speaker filters the playback signal.
        let small = std::sync::Arc::new(Switch::default());
        small.set(0.0, 0.0, false, true);
        let filtered = play_buffers(Some(&small), 4096);
        let diff: f32 = filtered.iter().zip(&plain).map(|(x, y)| (x - y).abs()).sum();
        assert!(diff > 1.0, "small speaker changes what is heard");

        // The export path ignores the switch: render_ticks sets exporting, so the rendered master is identical.
        let make = |sw: Option<&std::sync::Arc<Switch>>| {
            let mut p = crate::app::test_project();
            p.channels.clear();
            p.patterns[0].notes.clear();
            if p.arrangements.is_empty() {
                p.arrangements.push(os_flp::project::default_arrangement());
            }
            p.arrangements[0].clips.push(Clip::new(0, 96, 0, ClipSource::Pattern(1)));
            let before = p.clone();
            let mut lib = os_engine::SampleLibrary::default();
            let mut e = os_engine::Engine::new(&p, &mut lib, 48_000, os_engine::PlayMode::Song);
            if let Some(sw) = sw { e.set_release_preview(sw.clone()); }
            e.set_mixer_input(Box::new(Tone { l: 0.2, r: 0.05 }));
            let mut out = Vec::new();
            e.render_ticks(1, &mut out);
            assert_eq!(p, before, "rendering does not change the project");
            out
        };
        let all_on = std::sync::Arc::new(Switch::default());
        all_on.set(-6.0, -3.0, true, true);
        let exported = make(None);
        let with_switch = make(Some(&all_on));
        assert!(!exported.is_empty());
        assert_eq!(exported, with_switch, "the export is the master, unchanged by preview");

        // The Release actions drive the live switch; never the project.
        let mut app = test_app();
        let project = app.state.project.clone();
        act(&mut app, RelAct::Normalize(true));
        act(&mut app, RelAct::Mono);
        act(&mut app, RelAct::Small);
        assert!(preview_switch().mono() && preview_switch().small_speaker());
        assert_eq!(app.state.project, project, "preview settings never change the master");
        act(&mut app, RelAct::Normalize(false));
        act(&mut app, RelAct::Mono);
        act(&mut app, RelAct::Small);
        assert!(preview_switch().is_neutral(), "all previews off leaves playback untouched");
    }

    fn typed(app: &mut App, text: &str) {
        use winit::keyboard::{Key, NamedKey};
        for c in text.chars() {
            let key = if c == ' ' { Key::Named(NamedKey::Space) } else { Key::Character(c.to_string().into()) };
            app.key(&key, false, false);
        }
    }

    #[test]
    fn every_metadata_field_is_editable_saved_with_the_song_and_undoable() {
        use winit::keyboard::{Key, NamedKey};
        let mut app = test_app();
        app.state.project.info.title = Some("Song".into());
        app.state.project.info.author = Some("Artist".into());
        open(&mut app);
        let before = app.state.project.info.clone();
        // Edit every field through the panel's key path.
        for (i, (key, _)) in os_release::metadata::FIELDS.iter().enumerate() {
            act(&mut app, RelAct::EditField((*key).to_string()));
            assert!(app.state.release.editing.is_some());
            typed(&mut app, &format!("val{i}"));
            app.key(&Key::Named(NamedKey::Enter), false, false);
            assert!(app.state.release.editing.is_none());
            assert!(!app.state.release.metadata.get(key).is_empty(), "{key} edited");
            assert!(app.state.project.info.release_metadata.is_some(), "{key} saved in the project");
        }
        act(&mut app, RelAct::ToggleExplicit);
        assert!(app.state.release.metadata.explicit);
        let stored = app.state.project.info.release_metadata.clone().expect("metadata stored");
        let parsed = os_release::Metadata::from_store(&stored).unwrap();
        assert_eq!(parsed, app.state.release.metadata, "the project holds every stored field");
        assert_ne!(app.state.project.info, before);
        // Escape cancels without touching the project.
        let held = app.state.project.info.release_metadata.clone();
        act(&mut app, RelAct::EditField("label".into()));
        typed(&mut app, "zzz");
        app.key(&Key::Named(NamedKey::Escape), false, false);
        assert_eq!(app.state.project.info.release_metadata, held);
        // Save and reopen through the FLP file: the metadata is saved with the song.
        let file = os_flp::project::create(&app.state.project).unwrap();
        let reopened = os_flp::project::load(&os_flp::FlpFile::parse(&file.to_bytes().unwrap()).unwrap()).unwrap();
        assert_eq!(reopened.info.release_metadata.as_deref(), Some(stored.as_str()));
        assert_eq!(os_release::Metadata::from_store(reopened.info.release_metadata.as_deref().unwrap()).unwrap(), parsed);
        // Undo steps the metadata back in the project and in the panel.
        let mut undo_count = 0;
        while crate::history::undo(&mut app.state).as_deref() == Some("Release metadata") {
            undo_count += 1;
            if undo_count > 100 { break; }
        }
        assert!(undo_count >= 2, "metadata edits are undo steps");
        assert_eq!(app.state.project.info.release_metadata, None, "all edits undone back to before");
        tick(&mut app);
        assert_eq!(app.state.release.metadata.get("label"), "", "the panel shows the undone metadata");
        assert_eq!(app.state.project.info.clone(), before, "the project info is back as it was");
        let _ = crate::history::redo(&mut app.state);
        tick(&mut app);
        assert_eq!(app.state.release.metadata.get("artist"), "val0", "redo returns the metadata");
    }

    /// One of the pictures becomes the cover: the words are written on it, it stays with the song and goes out as a file.
    /// `AQUILA_SHOTS=<dir>` saves the page.
    #[test]
    fn a_cover_is_chosen_written_on_kept_with_the_song_and_saved() {
        use winit::keyboard::{Key, NamedKey};
        let mut app = test_app();
        let paint = |app: &mut App, name: &str| {
            let mut c = os_ui::Canvas::new(1920, 1400, 2.0).unwrap();
            app.paint(&mut c, None);
            if let Some(dir) = std::env::var_os("AQUILA_SHOTS") { c.pixmap.save_png(PathBuf::from(dir).join(name)).unwrap(); }
        };
        let place = |app: &App, what: RelAct| app.hits.iter().rev().find(|h| h.action == Action::Release(what.clone())).map(|h| h.rect);
        act(&mut app, RelAct::Open);
        act(&mut app, RelAct::Tab(TABS.iter().position(|t| t.1 == RelTab::Artwork).unwrap()));
        paint(&mut app, "cover-0.png");
        assert!(cover(&app.state).is_none() && place(&app, RelAct::ExportArtwork(0)).is_none(), "there is nothing to save yet");
        let all: Vec<_> = (0..crate::covers::PHOTOS.len()).map(|k| place(&app, RelAct::Cover(k)).expect("every picture can be chosen")).collect();
        assert!(all.iter().enumerate().all(|(k, a)| all[k + 1..].iter().all(|b| a.right() <= b.x || b.right() <= a.x || a.bottom() <= b.y || b.bottom() <= a.y)), "two of them overlap");
        act(&mut app, RelAct::Cover(11));
        for (key, text) in [("title", "Otto battute"), ("artist", "Ade")] {
            paint(&mut app, "cover-1.png");
            assert!(place(&app, RelAct::EditField(key.into())).is_some(), "the {key} can be written where it stands");
            act(&mut app, RelAct::EditField(key.into()));
            typed(&mut app, text);
            paint(&mut app, "cover-2.png");
            app.key(&Key::Named(NamedKey::Enter), false, false);
        }
        for (look, name, _) in crate::covers::LOOKS {
            act(&mut app, RelAct::CoverLook(look));
            paint(&mut app, &format!("cover-{name}.png"));
        }
        act(&mut app, RelAct::Cover(3));
        assert_eq!(cover(&app.state), Some(Cover { picture: Some(3), look: Look::Big }), "a picture that is chosen has words again");
        act(&mut app, RelAct::CoverLook(Look::Film));
        paint(&mut app, "cover-film-2.png");
        // With the song, as its title is: it is there when the song is opened again.
        let kept = os_release::Metadata::from_store(app.state.project.info.release_metadata.as_deref().unwrap()).unwrap();
        assert_eq!((kept.cover.as_str(), kept.title.as_str(), kept.artist.as_str()), ("04 film", "Otto battute", "Ade"));
        app.state.release.metadata = os_release::Metadata::default();
        read_project(&mut app);
        assert_eq!(cover(&app.state), Some(Cover { picture: Some(3), look: Look::Film }));
        assert!(!app.state.release.metadata.to_json().contains("film"), "how the cover is made is nobody's business outside");
        while ARTWORK_SIZES[app.state.release.artwork_size_idx] != 600 { act(&mut app, RelAct::CycleArtworkSize); }
        act(&mut app, RelAct::ExportArtwork(1));
        finish_release(&mut app);
        let file = PathBuf::from(app.state.release.artwork_exports.last().cloned().expect("the cover is saved"));
        assert_eq!(file.file_name().unwrap().to_string_lossy(), "Ade - Otto battute - 600.jpg");
        let bytes = std::fs::read(&file).unwrap();
        let info = os_release::inspect_artwork(&bytes).unwrap();
        assert_eq!((info.format.as_str(), info.width, info.height), ("JPEG", 600, 600));
        let bare = ToMake { cover: Cover { picture: Some(3), look: Look::Bare }, ..ToMake::of(&app.state).unwrap() }.jpeg(600, 90).unwrap();
        assert_ne!(crate::wallpaper::decode(&bytes).unwrap().2, crate::wallpaper::decode(&bare).unwrap().2, "the words are on it");
        let _ = std::fs::remove_dir_all(base_dir(&app.state));
    }

    #[test]
    fn artwork_is_picked_square_cropped_and_exported_as_png_and_jpeg() {
        let mut app = test_app();
        let dir = std::env::temp_dir().join(format!("aquila-release-art-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut pm = tiny_skia::Pixmap::new(200, 100).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(20, 180, 40, 255));
        let src = dir.join("cover.png");
        std::fs::write(&src, pm.encode_png().unwrap()).unwrap();
        app.dialog_done(crate::dialog::Then::ReleaseArtwork, crate::dialog::Reply::File(Some(src.clone())));
        finish_release(&mut app);
        let info = app.state.release.artwork.clone().expect("artwork loaded on worker");
        assert_eq!((info.width, info.height, info.is_square()), (200, 100, false));
        while ARTWORK_SIZES[app.state.release.artwork_size_idx] != 600 {
            act(&mut app, RelAct::CycleArtworkSize);
        }
        act(&mut app, RelAct::ExportArtwork(0));
        finish_release(&mut app);
        let png = PathBuf::from(app.state.release.artwork_exports.last().cloned().expect("png exported"));
        let pi = os_release::inspect_artwork(&std::fs::read(&png).unwrap()).unwrap();
        assert_eq!((pi.format.as_str(), pi.width, pi.height), ("PNG", 600, 600));
        let (w, h, px) = crate::wallpaper::decode(&std::fs::read(&png).unwrap()).unwrap();
        assert_eq!((w, h), (600, 600));
        let c = px[300 * 600 + 300];
        assert!(((c >> 16) & 255) as i32 - 20 < 8 && (((c >> 8) & 255) as i32 - 180).abs() < 8 && (c & 255) as i32 - 40 < 8, "cropped pixels keep the artwork colour");
        act(&mut app, RelAct::ExportArtwork(1));
        finish_release(&mut app);
        let jpg = PathBuf::from(app.state.release.artwork_exports.last().cloned().expect("jpeg exported"));
        let high_bytes = std::fs::read(&jpg).unwrap();
        let ji = os_release::inspect_artwork(&high_bytes).unwrap();
        assert_eq!((ji.format.as_str(), ji.width, ji.height), ("JPEG", 600, 600));
        let (w, h, _) = crate::wallpaper::decode(&high_bytes).expect("JPEG decodes");
        assert_eq!((w, h), (600, 600));
        // Lower JPEG quality makes a smaller file.
        for _ in 0..14 {
            act(&mut app, RelAct::ArtworkQuality(-1));
        }
        assert_eq!(app.state.release.artwork_quality, 20);
        act(&mut app, RelAct::ExportArtwork(1));
        finish_release(&mut app);
        let low_bytes = std::fs::read(&jpg).unwrap();
        assert!(low_bytes.len() < high_bytes.len(), "quality setting changes the JPEG: {} vs {}", low_bytes.len(), high_bytes.len());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(base_dir(&app.state));
    }

    #[test]
    fn analysis_renders_the_song_and_measures_it_on_a_worker() {
        let (mut app, dir) = song_app("analysis");
        let before = app.state.project.clone();
        let wav = dir.join("RawSample.wav");
        app.state.project.channels[0].sample_path = Some(wav.display().to_string());
        act(&mut app, RelAct::Analyze);
        finish_release(&mut app);
        let a = app.state.release.analysis.clone().expect("analysis ran on the rendered song");
        assert!(a.duration_secs > 0.0, "the song was rendered and measured");
        assert_eq!(a.sample_rate, 48_000, "distribution master rate");
        assert_eq!(a.bit_depth, 24);
        assert!(a.integrated_lufs.is_finite() && a.integrated_lufs < -10.0 && a.integrated_lufs > -40.0, "{}", a.integrated_lufs);
        assert!(a.true_peak_db.is_finite());
        assert!(app.state.release.analysis_source.contains("Song master"), "{}", app.state.release.analysis_source);
        assert_eq!(app.state.project, before, "the open song is unchanged by analysis");
        let est = estimate(&app.state).unwrap();
        assert!(est.note.contains("gain"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn deliverables_render_from_the_song_and_package_holds_only_rendered_files() {
        let (mut app, dir) = song_app("deliverables");
        app.state.project.info.title = Some("Song".into());
        app.state.project.info.author = Some("Artist".into());
        app.state.release.metadata.title = "Song".into();
        app.state.release.metadata.artist = "Artist".into();
        app.state.release.roles.insert(1, Role::LeadVocal);
        app.state.release.selected = vec!["distribution_master".into(), "instrumental".into(), "acapella".into(), "stems".into()];
        let before = app.state.project.clone();
        act(&mut app, RelAct::RenderSelected);
        finish_release(&mut app);
        assert!(app.state.release.rendered.len() >= 3, "deliverables rendered: {:?} {:?}", app.state.release.rendered, app.state.message);
        assert_eq!(app.state.project, before, "the song is exactly as before after rendering");
        for r in &app.state.release.rendered {
            assert!(r.path.is_file(), "{} exists", r.path.display());
            let bytes = std::fs::read(&r.path).unwrap();
            let audio = os_release::analysis::read_wav(&bytes).unwrap();
            assert!(!audio.frames.is_empty(), "{} holds audio", r.name);
        }
        let dist_name = app.state.release.rendered.iter().find(|r| r.deliverable == "distribution_master").unwrap().name.clone();
        let dist_path = app.state.release.rendered.iter().find(|r| r.deliverable == "distribution_master").unwrap().path.clone();
        let bytes = std::fs::read(&dist_path).unwrap();
        let audio = os_release::analysis::read_wav(&bytes).unwrap();
        assert_eq!((audio.rate, audio.bit_depth), (48_000, 24));
        assert!(audio.frames.iter().any(|f| f[0].abs() > 0.001), "the rendered master is not silent");
        let inst_name = app.state.release.rendered.iter().find(|r| r.deliverable == "instrumental").unwrap().name.clone();
        let inst_path = app.state.release.rendered.iter().find(|r| r.deliverable == "instrumental").unwrap().path.clone();
        let inst_audio = os_release::analysis::read_wav(&std::fs::read(&inst_path).unwrap()).unwrap();
        assert!(inst_audio.frames.iter().all(|f| f[0].abs() < 0.0001), "instrumental leaves out the lead vocal track");
        let acap_path = app.state.release.rendered.iter().find(|r| r.deliverable == "acapella").unwrap().path.clone();
        let acap_audio = os_release::analysis::read_wav(&std::fs::read(&acap_path).unwrap()).unwrap();
        assert!(acap_audio.frames.iter().any(|f| f[0].abs() > 0.001), "acapella keeps the vocal track");

        // Package destination is chosen by the user; the package holds only rendered files, never the raw sample.
        let pkg_parent = dir.join("Packages");
        app.dialog_done(crate::dialog::Then::ReleasePackageDir, crate::dialog::Reply::File(Some(pkg_parent.clone())));
        assert_eq!(app.state.release.package_parent.as_deref(), Some(pkg_parent.to_string_lossy().as_ref()));
        act(&mut app, RelAct::BuildPackage);
        finish_release(&mut app);
        let root = PathBuf::from(app.state.release.package_dir.clone().expect("package written"));
        assert!(root.starts_with(&pkg_parent));
        assert!(root.join("Masters").join(&dist_name).is_file());
        assert!(root.join("Instrumental").join(&inst_name).is_file());
        let raw = std::fs::read(&dir.join("RawSample.wav")).unwrap();
        for folder in ["Masters", "Instrumental", "Acapella", "Stems"] {
            for e in std::fs::read_dir(root.join(folder)).unwrap().flatten() {
                let b = std::fs::read(e.path()).unwrap();
                assert_ne!(b, raw, "raw channel sample must not be packaged");
            }
        }
        // Raw sample is not in the package under any name.
        let mut found_raw = false;
        for e in std::fs::read_dir(&root).unwrap().flatten() {
            if e.path().is_dir() {
                for f in std::fs::read_dir(e.path()).unwrap().flatten() {
                    if std::fs::read(f.path()).ok().as_deref() == Some(raw.as_slice()) { found_raw = true; }
                }
            }
        }
        assert!(!found_raw, "no raw sample bytes anywhere in the package");
        assert!(root.join("Metadata").join("metadata.json").exists());
        assert!(root.join("Lyrics").join("lyrics.lrc").exists());
        assert!(root.join("Reports").join("quality-control.txt").exists());
        assert!(root.join("Checksums").join("SHA256SUMS.txt").exists());
        assert!(root.with_extension("zip").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rendering_can_be_cancelled_and_the_song_stays_as_before() {
        let (mut app, dir) = song_app("cancel");
        app.state.release.selected = vec!["distribution_master".into(), "hi_res_master".into()];
        let before = app.state.project.clone();
        act(&mut app, RelAct::RenderSelected);
        act(&mut app, RelAct::CancelRender);
        finish_release(&mut app);
        assert!(!app.state.release.rendering);
        assert_eq!(app.state.project, before, "cancel leaves the song exactly as before");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn package_without_renders_reports_missing_media_and_never_overwrites() {
        let mut app = test_app();
        app.state.project.info.title = Some("Song".into());
        app.state.project.info.author = Some("Artist".into());
        open(&mut app);
        let dir = std::env::temp_dir().join(format!("aquila-release-pkg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        app.dialog_done(crate::dialog::Then::ReleasePackageDir, crate::dialog::Reply::File(Some(dir.clone())));
        act(&mut app, RelAct::BuildPackage);
        finish_release(&mut app);
        let root = PathBuf::from(app.state.release.package_dir.clone().expect("package written"));
        assert!(root.join("Metadata").join("metadata.json").exists());
        assert!(root.join("Lyrics").join("lyrics.lrc").exists());
        assert!(root.join("Reports").join("quality-control.txt").exists());
        assert!(root.join("Checksums").join("SHA256SUMS.txt").exists());
        assert!(root.with_extension("zip").exists());
        assert!(app.state.release.qc.iter().any(|q| q.contains("Missing media")), "missing audio is reported: {:?}", app.state.release.qc);
        // A second package goes into a new folder; the first is not written over.
        act(&mut app, RelAct::BuildPackage);
        finish_release(&mut app);
        let root2 = PathBuf::from(app.state.release.package_dir.clone().unwrap());
        assert_ne!(root, root2, "an existing package is not overwritten");
        assert!(root.join("Metadata").join("metadata.json").exists());
        for kind in 0..3 {
            act(&mut app, RelAct::ExportMetadata(kind));
        }
        for kind in 0..6 {
            act(&mut app, RelAct::ExportLyrics(kind));
        }
        let base = base_dir(&app.state);
        assert!(base.join("metadata.csv").exists());
        assert!(base.join("lyrics.ttml").exists());
        // Exporting metadata again keeps the first file's bytes and writes a numbered copy.
        let first_json = std::fs::read(base.join("metadata.json")).unwrap();
        app.state.release.metadata.title = "Second".into();
        act(&mut app, RelAct::ExportMetadata(0));
        assert_eq!(std::fs::read(base.join("metadata.json")).unwrap(), first_json);
        assert!(base.join("metadata (2).json").exists());
        // Render error is always shown even when a prior status message is present.
        app.state.message = Some("Previous note".into());
        act(&mut app, RelAct::RenderSelected);
        assert!(app.state.message.as_deref().unwrap().starts_with("Release:"), "{:?}", app.state.message);
        act(&mut app, RelAct::ValidateLyrics);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(base.join("Releases"));
    }
}
